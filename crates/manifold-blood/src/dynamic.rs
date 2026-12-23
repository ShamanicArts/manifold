//! Dynamic shared-library loader for Blood-compiled `manifold-node-v1` packs
//! (`blood build ... --emit cdylib`).
//!
//! Uses direct POSIX `dlopen`/`dlsym`/`dlclose` on Unix targets so `manifold-blood`
//! introduces zero extra third-party crates.
//!
//! ## Real-time TLS discipline for dynamically loaded `.so`/`.dylib` packs
//!
//! Blood `cdylib` modules declare a `PT_TLS` segment for trap-fence state. On Linux
//! `glibc` (and similar ELF dynamic linkers), a thread that already existed before
//! `dlopen()` lazily allocates that `.so`'s dynamic TLS block on its very first call
//! into any Blood `@export` symbol.
//!
//! To prevent first-callback TLS allocation on real-time audio threads:
//! 1. [`BloodDynamicPack::open`] automatically primes the opening thread.
//! 2. Any separate audio thread MUST call [`BloodDynamicPack::prime_current_thread`]
//!    (or [`crate::BloodNodeFactory::prime_current_thread`] /
//!    [`crate::BloodNodeAdapter::prime_current_thread`]) off the real-time deadline
//!    during thread setup or hot-reload activation.
//! 3. [`crate::BloodNodeAdapter::process`] checks the lock-free primed-thread table
//!    in O(1) before entering the `.so`; an unprimed thread never calls into the
//!    dynamic library and cleanly outputs silence instead of triggering lazy TLS
//!    allocation on the audio thread.

use std::cell::Cell;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

use crate::abi::{BloodLoadError, BloodNodeManifestEntry, BloodNodeVtable};
use crate::adapter::BloodNodeFactory;

const MAX_PRIMED_THREADS: usize = 64;

static NEXT_THREAD_TOKEN: AtomicU64 = AtomicU64::new(1);

thread_local! {
    /// Monotonic, never-reused per-thread identifier stored in static executable `.tbss`
    /// (zero heap allocation, zero destructor registration).
    static CURRENT_THREAD_TOKEN: Cell<u64> = const { Cell::new(0) };
}

/// Read the current thread's token without assigning one (zero atomics if unprimed).
#[inline]
pub(crate) fn peek_thread_token() -> u64 {
    CURRENT_THREAD_TOKEN.with(Cell::get)
}

/// Obtain or lazily assign a unique non-zero token for the current thread.
#[inline]
pub(crate) fn current_thread_token() -> u64 {
    CURRENT_THREAD_TOKEN.with(|cell| {
        let cur = cell.get();
        if cur != 0 {
            cur
        } else {
            let id = NEXT_THREAD_TOKEN.fetch_add(1, Ordering::Relaxed);
            cell.set(id);
            id
        }
    })
}

/// Loaded Blood shared library (`.so` / `.dylib`) pinned in memory by `Arc`.
///
/// Every [`BloodNodeFactory`] and live [`crate::BloodNodeAdapter`] created
/// from this pack retains an `Arc<BloodLibraryHandle>` so the shared object can
/// never be unloaded while DSP instances are alive.
pub struct BloodLibraryHandle {
    #[cfg(unix)]
    raw: *mut std::ffi::c_void,
    primed_threads: [AtomicU64; MAX_PRIMED_THREADS],
    primed_count: AtomicUsize,
}

unsafe impl Send for BloodLibraryHandle {}
unsafe impl Sync for BloodLibraryHandle {}

impl BloodLibraryHandle {
    #[cfg(unix)]
    fn new(raw: *mut std::ffi::c_void) -> Self {
        Self {
            raw,
            primed_threads: std::array::from_fn(|_| AtomicU64::new(0)),
            primed_count: AtomicUsize::new(0),
        }
    }

    /// Wait-free check whether `token` has already materialized this `.so`'s TLS block.
    #[inline]
    pub(crate) fn is_token_primed(&self, token: u64) -> bool {
        if token == 0 {
            return false;
        }
        let count = self
            .primed_count
            .load(Ordering::Acquire)
            .min(MAX_PRIMED_THREADS);
        for slot in &self.primed_threads[..count] {
            if slot.load(Ordering::Acquire) == token {
                return true;
            }
        }
        false
    }

    /// Wait-free check whether the calling thread is primed for this dynamic library.
    #[inline]
    pub(crate) fn is_current_thread_primed(&self) -> bool {
        self.is_token_primed(peek_thread_token())
    }

    /// Off-RT helper: materialize this `.so`'s TLS block on the calling thread and
    /// register the thread in the lock-free primed table.
    ///
    /// Returns `true` if the thread is now recorded as primed (false only if more than
    /// `MAX_PRIMED_THREADS` distinct threads have already primed this single handle).
    pub(crate) fn prime_current_thread_with(
        &self,
        abi_version: unsafe extern "C" fn() -> u32,
    ) -> bool {
        let token = current_thread_token();
        if self.is_token_primed(token) {
            return true;
        }
        // Executing `manifold_node_abi_version()` touches the module's `R_X86_64_TLSDESC`
        // (dynamic TLS) entry once off the real-time deadline without registering a
        // `pthread_key_create` destructor inside the `.so` (which would become a dangling
        // code pointer after `dlclose()`).
        let _ = unsafe { abi_version() };

        // Lock-free CAS insertion into the first zero slot.
        for (idx, slot) in self.primed_threads.iter().enumerate() {
            match slot.compare_exchange(0, token, Ordering::Release, Ordering::Acquire) {
                Ok(_) => {
                    // Publish high-water mark so readers see `idx + 1`.
                    let want = idx + 1;
                    let mut cur = self.primed_count.load(Ordering::Acquire);
                    while cur < want {
                        match self.primed_count.compare_exchange(
                            cur,
                            want,
                            Ordering::Release,
                            Ordering::Acquire,
                        ) {
                            Ok(_) => break,
                            Err(actual) => cur = actual,
                        }
                    }
                    return true;
                }
                Err(existing) if existing == token => return true,
                Err(_) => continue,
            }
        }
        false
    }

    /// Diagnostic helper on Linux glibc: query `dlinfo(RTLD_DI_TLS_DATA)` to check whether
    /// the OS dynamic linker has materialized this `.so`'s TLS block on the calling thread.
    ///
    /// NEVER call this on a real-time audio thread (`dlinfo` acquires glibc's loader lock).
    #[cfg(target_os = "linux")]
    pub fn current_thread_os_tls_allocated(&self) -> Option<bool> {
        if self.raw.is_null() {
            return None;
        }
        let mut tls_ptr: *mut std::ffi::c_void = std::ptr::null_mut();
        let rc = unsafe {
            unix_dl::dlinfo(
                self.raw,
                unix_dl::RTLD_DI_TLS_DATA,
                (&mut tls_ptr as *mut *mut std::ffi::c_void).cast(),
            )
        };
        if rc == 0 {
            Some(!tls_ptr.is_null())
        } else {
            None
        }
    }
}

impl Drop for BloodLibraryHandle {
    fn drop(&mut self) {
        #[cfg(unix)]
        if !self.raw.is_null() {
            unsafe {
                unix_dl::dlclose(self.raw);
            }
        }
    }
}

/// A dynamically loaded Blood DSP pack and its validated node specifications.
pub struct BloodDynamicPack {
    library: Arc<BloodLibraryHandle>,
    vtable: BloodNodeVtable,
    entries: Vec<BloodNodeManifestEntry>,
}

impl BloodDynamicPack {
    /// Load a Blood `--emit cdylib` shared library and validate its `manifold-node-v1` ABI.
    ///
    /// Automatically primes the calling thread's TLS for this `.so`. Any other thread
    /// (such as a pre-spawned audio worker thread) must call [`Self::prime_current_thread`]
    /// off the real-time deadline before executing [`crate::BloodNodeAdapter::process`].
    ///
    /// # Safety
    /// Loading a native shared library executes its OS module initializers and trusts
    /// that its exported `manifold_node_*` symbols obey the `manifold-node-v1` ABI.
    #[cfg(unix)]
    pub unsafe fn open(path: impl AsRef<Path>) -> Result<Self, BloodLoadError> {
        use std::ffi::{CStr, CString};
        use std::os::unix::ffi::OsStrExt;

        let c_path = CString::new(path.as_ref().as_os_str().as_bytes())
            .map_err(|_| BloodLoadError::OpenFailed("path contains interior NUL byte".into()))?;
        let raw =
            unsafe { unix_dl::dlopen(c_path.as_ptr(), unix_dl::RTLD_NOW | unix_dl::RTLD_LOCAL) };
        if raw.is_null() {
            let err_ptr = unsafe { unix_dl::dlerror() };
            let msg = if err_ptr.is_null() {
                "unknown dlopen error".to_string()
            } else {
                unsafe { CStr::from_ptr(err_ptr) }
                    .to_string_lossy()
                    .into_owned()
            };
            return Err(BloodLoadError::OpenFailed(msg));
        }

        let library = Arc::new(BloodLibraryHandle::new(raw));
        let vtable = unsafe { resolve_vtable(raw)? };
        let entries = unsafe { vtable.read_manifest()? };
        // `read_manifest()` already invoked `abi_version()` on the opening thread;
        // record the opening thread in the primed table.
        library.prime_current_thread_with(vtable.abi_version);
        Ok(Self {
            library,
            vtable,
            entries,
        })
    }

    #[cfg(not(unix))]
    pub unsafe fn open(_path: impl AsRef<Path>) -> Result<Self, BloodLoadError> {
        Err(BloodLoadError::UnsupportedPlatform)
    }

    /// Materialize this shared library's TLS block on the calling thread off the real-time
    /// deadline so subsequent audio `process()` calls perform zero TLS allocations.
    pub fn prime_current_thread(&self) -> bool {
        self.library
            .prime_current_thread_with(self.vtable.abi_version)
    }

    /// True if the calling thread has been primed for real-time calls into this pack.
    pub fn is_current_thread_primed(&self) -> bool {
        self.library.is_current_thread_primed()
    }

    /// Diagnostic helper on Linux glibc returning whether `dlinfo(RTLD_DI_TLS_DATA)`
    /// reports an allocated TLS block on the calling thread (off-RT only).
    #[cfg(target_os = "linux")]
    pub fn current_thread_os_tls_allocated(&self) -> Option<bool> {
        self.library.current_thread_os_tls_allocated()
    }

    /// Safe pack-owned constructor returning a [`BloodNodeFactory`] for `type_id`
    /// that retains an `Arc<BloodLibraryHandle>` keeping the shared library loaded.
    pub fn factory(&self, type_id: &str) -> Option<BloodNodeFactory> {
        let entry = self.entries.iter().find(|e| e.spec.type_id == type_id)?;
        Some(BloodNodeFactory::from_dynamic(
            entry.spec.clone(),
            entry.capabilities,
            self.vtable,
            Arc::clone(&self.library),
        ))
    }

    /// Safe pack-owned constructor returning one [`BloodNodeFactory`] per exported node,
    /// each retaining an `Arc<BloodLibraryHandle>`.
    pub fn factories(&self) -> Vec<BloodNodeFactory> {
        self.entries
            .iter()
            .map(|entry| {
                BloodNodeFactory::from_dynamic(
                    entry.spec.clone(),
                    entry.capabilities,
                    self.vtable,
                    Arc::clone(&self.library),
                )
            })
            .collect()
    }

    pub(crate) fn vtable(&self) -> BloodNodeVtable {
        self.vtable
    }

    pub fn entries(&self) -> &[BloodNodeManifestEntry] {
        &self.entries
    }

    pub(crate) fn library(&self) -> Arc<BloodLibraryHandle> {
        Arc::clone(&self.library)
    }
}

#[cfg(unix)]
unsafe fn resolve_symbol<T: Copy>(handle: *mut std::ffi::c_void, name: &'static [u8]) -> Option<T> {
    let ptr = unsafe { unix_dl::dlsym(handle, name.as_ptr().cast()) };
    if ptr.is_null() {
        None
    } else {
        // SAFETY: Caller specifies exact C function pointer signature matching `manifold-node-v1`.
        Some(unsafe { std::mem::transmute_copy::<*mut std::ffi::c_void, T>(&ptr) })
    }
}

#[cfg(unix)]
unsafe fn resolve_vtable(handle: *mut std::ffi::c_void) -> Result<BloodNodeVtable, BloodLoadError> {
    macro_rules! req {
        ($sym:literal, $cstr:literal) => {
            unsafe { resolve_symbol(handle, $cstr) }.ok_or(BloodLoadError::MissingSymbol($sym))?
        };
    }
    macro_rules! opt {
        ($cstr:literal) => {
            unsafe { resolve_symbol(handle, $cstr) }
        };
    }

    Ok(BloodNodeVtable {
        abi_version: req!("manifold_node_abi_version", b"manifold_node_abi_version\0"),
        buffer: opt!(b"manifold_node_buffer\0"),
        manifest_len: req!(
            "manifold_node_manifest_len",
            b"manifold_node_manifest_len\0"
        ),
        manifest_copy: req!(
            "manifold_node_manifest_copy",
            b"manifold_node_manifest_copy\0"
        ),
        create: req!("manifold_node_create", b"manifold_node_create\0"),
        destroy: req!("manifold_node_destroy", b"manifold_node_destroy\0"),
        input_ptr: req!("manifold_node_input_ptr", b"manifold_node_input_ptr\0"),
        output_ptr: req!("manifold_node_output_ptr", b"manifold_node_output_ptr\0"),
        process: req!("manifold_node_process", b"manifold_node_process\0"),
        set_parameter: req!(
            "manifold_node_set_parameter",
            b"manifold_node_set_parameter\0"
        ),
        parameter_target: req!(
            "manifold_node_parameter_target",
            b"manifold_node_parameter_target\0"
        ),
        send_event: opt!(b"manifold_node_send_event\0"),
        drain_midi: opt!(b"manifold_node_drain_midi\0"),
        midi_out_ptr: opt!(b"manifold_node_midi_out_ptr\0"),
        reset: req!("manifold_node_reset", b"manifold_node_reset\0"),
        meter: opt!(b"manifold_node_meter\0"),
        latency: opt!(b"manifold_node_latency\0"),
        tail: opt!(b"manifold_node_tail\0"),
        set_transport: opt!(b"manifold_node_set_transport\0"),
        state_schema: opt!(b"manifold_node_state_schema\0"),
        state_size: opt!(b"manifold_node_state_size\0"),
        export_state: opt!(b"manifold_node_export_state\0"),
        import_state: opt!(b"manifold_node_import_state\0"),
    })
}

#[cfg(unix)]
mod unix_dl {
    use std::ffi::{c_char, c_int, c_void};

    pub const RTLD_NOW: c_int = 0x2;
    pub const RTLD_LOCAL: c_int = 0x0;
    #[cfg(target_os = "linux")]
    pub const RTLD_DI_TLS_DATA: c_int = 10;

    unsafe extern "C" {
        pub fn dlopen(filename: *const c_char, flags: c_int) -> *mut c_void;
        pub fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
        pub fn dlclose(handle: *mut c_void) -> c_int;
        pub fn dlerror() -> *const c_char;
        #[cfg(target_os = "linux")]
        pub fn dlinfo(handle: *mut c_void, request: c_int, info: *mut c_void) -> c_int;
    }
}
