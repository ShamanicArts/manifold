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
//! To prevent first-callback TLS allocation on real-time audio threads without
//! exhausting a fixed per-library thread table across short-lived worker threads:
//! 1. Each loaded [`BloodLibraryHandle`] receives a strictly monotonic, never-reused
//!    process-unique `handle_id: u64`.
//! 2. Primed library IDs are tracked **per thread** in thread-local storage (an inline
//!    32-slot `!needs_drop` array plus an off-RT overflow `Vec` for threads loading > 32 packs). When
//!    a short-lived worker thread exits, its thread-local primed set is automatically
//!    reclaimed by the OS — unlimited short-lived compilation workers never exhaust a pack.
//! 3. [`BloodDynamicPack::open`] and [`crate::BloodNodeFactory::prepare`] automatically
//!    prime their calling (off-RT) thread. Any pre-existing audio thread must call
//!    [`BloodDynamicPack::prime_current_thread`] (or the factory/adapter equivalent) off
//!    the real-time deadline before entering `process()`; unprimed threads cleanly emit
//!    silence instead of triggering lazy TLS allocation inside `process()`.

use std::cell::{Cell, RefCell};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::abi::{BloodLoadError, BloodNodeManifestEntry, BloodNodeVtable};
use crate::adapter::BloodNodeFactory;

const FAST_PRIMED_SLOTS: usize = 32;

static NEXT_LIBRARY_ID: AtomicU64 = AtomicU64::new(1);

/// Owns a thread's >32-pack overflow list and clears the `!needs_drop` TLS view
/// before dropping the backing `Vec` on thread exit.
struct OverflowOwner(Vec<u64>);

impl Drop for OverflowOwner {
    fn drop(&mut self) {
        let _ = PRIMED_OVERFLOW_LEN.try_with(|c| c.set(0));
        let _ = PRIMED_OVERFLOW_PTR.try_with(|c| c.set(std::ptr::null()));
    }
}

thread_local! {
    // All RT-read TLS cells are strictly `!needs_drop` const-initialized statics.
    // In Rust's `std::thread::LocalKey`, const-initialized `!needs_drop` statics emit
    // ZERO lazy destructor registration (`__cxa_thread_atexit_impl` / `destructors::register`),
    // ZERO heap allocation, and ZERO locks on every read — including the very first touch
    // on an unprimed pre-existing real-time audio thread.
    static PRIMED_FAST_LEN: Cell<usize> = const { Cell::new(0) };
    static PRIMED_FAST: [Cell<u64>; FAST_PRIMED_SLOTS] =
        const { [const { Cell::new(0) }; FAST_PRIMED_SLOTS] };
    static PRIMED_OVERFLOW_PTR: Cell<*const u64> = const { Cell::new(std::ptr::null()) };
    static PRIMED_OVERFLOW_LEN: Cell<usize> = const { Cell::new(0) };

    // Backing storage for threads priming > 32 packs. Touched ONLY off-RT inside
    // `thread_primed_insert` (never referenced from `thread_primed_contains` / `process`).
    static PRIMED_OVERFLOW: RefCell<OverflowOwner> =
        const { RefCell::new(OverflowOwner(Vec::new())) };
}

const _: () = {
    assert!(!std::mem::needs_drop::<Cell<usize>>());
    assert!(!std::mem::needs_drop::<[Cell<u64>; FAST_PRIMED_SLOTS]>());
    assert!(!std::mem::needs_drop::<Cell<*const u64>>());
};

#[inline]
fn thread_primed_contains(id: u64) -> bool {
    if id == 0 {
        return false;
    }
    let found_fast = PRIMED_FAST_LEN
        .try_with(|len_cell| {
            let len = len_cell.get().min(FAST_PRIMED_SLOTS);
            if len == 0 {
                return false;
            }
            PRIMED_FAST
                .try_with(|slots| {
                    for slot in &slots[..len] {
                        if slot.get() == id {
                            return true;
                        }
                    }
                    false
                })
                .unwrap_or(false)
        })
        .unwrap_or(false);
    if found_fast {
        return true;
    }
    let ov_len = PRIMED_OVERFLOW_LEN.try_with(Cell::get).unwrap_or(0);
    if ov_len == 0 {
        return false;
    }
    let ov_ptr = PRIMED_OVERFLOW_PTR
        .try_with(Cell::get)
        .unwrap_or(std::ptr::null());
    if ov_ptr.is_null() {
        return false;
    }
    // SAFETY: `ov_ptr`/`ov_len` are written solely by this same thread in `thread_primed_insert`
    // and cleared in `OverflowOwner::drop` before the backing `Vec<u64>` is freed. Because this
    // function runs on the same thread and never re-enters `thread_primed_insert`, the slice
    // cannot be mutated or deallocated during this read.
    let slice = unsafe { std::slice::from_raw_parts(ov_ptr, ov_len) };
    slice.binary_search(&id).is_ok()
}

/// Off-RT insertion of `id` into the calling thread's primed set.
fn thread_primed_insert(id: u64) -> bool {
    if id == 0 {
        return false;
    }
    if thread_primed_contains(id) {
        return true;
    }
    let inserted_fast = PRIMED_FAST_LEN
        .try_with(|len_cell| {
            let len = len_cell.get();
            if len < FAST_PRIMED_SLOTS {
                PRIMED_FAST
                    .try_with(|slots| {
                        slots[len].set(id);
                        len_cell.set(len + 1);
                        true
                    })
                    .unwrap_or(false)
            } else {
                false
            }
        })
        .unwrap_or(false);
    if inserted_fast {
        return true;
    }
    PRIMED_OVERFLOW
        .try_with(|cell| {
            if let Ok(mut owner) = cell.try_borrow_mut() {
                if let Err(pos) = owner.0.binary_search(&id) {
                    owner.0.insert(pos, id);
                }
                let ptr = owner.0.as_ptr();
                let len = owner.0.len();
                let _ = PRIMED_OVERFLOW_PTR.try_with(|c| c.set(ptr));
                let _ = PRIMED_OVERFLOW_LEN.try_with(|c| c.set(len));
                true
            } else {
                false
            }
        })
        .unwrap_or(false)
}

/// Loaded Blood shared library (`.so` / `.dylib`) pinned in memory by `Arc`.
///
/// Every [`BloodNodeFactory`], live [`crate::BloodNodeAdapter`], and promoted
/// [`crate::BackendDecision`] created from this pack retains an `Arc<BloodLibraryHandle>`
/// so the shared object can never be unloaded or remapped while referenced.
pub struct BloodLibraryHandle {
    #[cfg(any(unix, windows))]
    raw: *mut std::ffi::c_void,
    handle_id: u64,
}

unsafe impl Send for BloodLibraryHandle {}
unsafe impl Sync for BloodLibraryHandle {}

impl BloodLibraryHandle {
    #[cfg(any(unix, windows))]
    fn new(raw: *mut std::ffi::c_void) -> Self {
        Self {
            raw,
            handle_id: NEXT_LIBRARY_ID.fetch_add(1, Ordering::Relaxed),
        }
    }

    /// Strictly monotonic, process-unique identifier for this loaded library instance.
    /// Never reused even if the OS remaps the same virtual address after `dlclose`.
    #[inline]
    pub fn handle_id(&self) -> u64 {
        self.handle_id
    }

    /// Wait-free, zero-allocation check whether the calling thread has materialized
    /// this dynamic library's TLS block.
    #[inline]
    pub(crate) fn is_current_thread_primed(&self) -> bool {
        thread_primed_contains(self.handle_id)
    }

    /// Off-RT helper: materialize this `.so`'s TLS block on the calling thread and
    /// record `self.handle_id` in the calling thread's local primed set.
    pub(crate) fn prime_current_thread_with(
        &self,
        abi_version: unsafe extern "C" fn() -> u32,
    ) -> bool {
        if self.is_current_thread_primed() {
            return true;
        }
        // Executing `manifold_node_abi_version()` touches the module's `R_X86_64_TLSDESC`
        // (dynamic TLS) entry once off the real-time deadline without registering a
        // `pthread_key_create` destructor inside the `.so`.
        let _ = unsafe { abi_version() };
        thread_primed_insert(self.handle_id)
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
        #[cfg(windows)]
        if !self.raw.is_null() {
            unsafe {
                win_dl::FreeLibrary(self.raw);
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
        library.prime_current_thread_with(vtable.abi_version);
        Ok(Self {
            library,
            vtable,
            entries,
        })
    }

    #[cfg(windows)]
    pub unsafe fn open(path: impl AsRef<Path>) -> Result<Self, BloodLoadError> {
        use std::os::windows::ffi::OsStrExt;

        let mut wide: Vec<u16> = path.as_ref().as_os_str().encode_wide().collect();
        if wide.contains(&0) {
            return Err(BloodLoadError::OpenFailed(
                "path contains interior NUL code unit".into(),
            ));
        }
        wide.push(0);
        let raw = unsafe { win_dl::LoadLibraryW(wide.as_ptr()) };
        if raw.is_null() {
            let code = unsafe { win_dl::GetLastError() };
            return Err(BloodLoadError::OpenFailed(format!(
                "LoadLibraryW failed with Win32 error {code}"
            )));
        }

        let library = Arc::new(BloodLibraryHandle::new(raw));
        let vtable = unsafe { resolve_vtable(raw)? };
        let entries = unsafe { vtable.read_manifest()? };
        library.prime_current_thread_with(vtable.abi_version);
        Ok(Self {
            library,
            vtable,
            entries,
        })
    }

    #[cfg(not(any(unix, windows)))]
    pub unsafe fn open(_path: impl AsRef<Path>) -> Result<Self, BloodLoadError> {
        Err(BloodLoadError::UnsupportedPlatform)
    }

    /// Process-unique monotonic identifier of the underlying loaded library handle.
    pub fn library_id(&self) -> u64 {
        self.library.handle_id()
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
            entry.always_active,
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
                    entry.always_active,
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

#[cfg(windows)]
unsafe fn resolve_symbol<T: Copy>(handle: *mut std::ffi::c_void, name: &'static [u8]) -> Option<T> {
    let ptr = unsafe { win_dl::GetProcAddress(handle, name.as_ptr().cast()) };
    if ptr.is_null() {
        None
    } else {
        // SAFETY: Caller specifies exact C function pointer signature matching `manifold-node-v1`.
        Some(unsafe { std::mem::transmute_copy::<*const std::ffi::c_void, T>(&ptr) })
    }
}

#[cfg(any(unix, windows))]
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
        handle_midi_out_ptr: opt!(b"manifold_node_handle_midi_out_ptr\0"),
        reset: req!("manifold_node_reset", b"manifold_node_reset\0"),
        meter: opt!(b"manifold_node_meter\0"),
        latency: opt!(b"manifold_node_latency\0"),
        tail: opt!(b"manifold_node_tail\0"),
        set_transport: opt!(b"manifold_node_set_transport\0"),
        set_handle_transport: opt!(b"manifold_node_set_handle_transport\0"),
        set_port_masks: opt!(b"manifold_node_set_port_masks\0"),
        state_schema: opt!(b"manifold_node_state_schema\0"),
        state_size: opt!(b"manifold_node_state_size\0"),
        export_state: opt!(b"manifold_node_export_state\0"),
        import_state: opt!(b"manifold_node_import_state\0"),
        transfer_state: opt!(b"manifold_node_transfer_state\0"),
        receive_resource: opt!(b"manifold_node_receive_resource\0"),
        apply_command: opt!(b"manifold_node_apply_command\0"),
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

#[cfg(windows)]
mod win_dl {
    use std::ffi::{c_char, c_int, c_void};

    #[link(name = "kernel32")]
    unsafe extern "system" {
        pub fn LoadLibraryW(lp_lib_file_name: *const u16) -> *mut c_void;
        pub fn GetProcAddress(h_module: *mut c_void, lp_proc_name: *const c_char) -> *const c_void;
        pub fn FreeLibrary(h_lib_module: *mut c_void) -> c_int;
        pub fn GetLastError() -> u32;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thread_primed_overflow_handles_more_than_32_ids_and_cleans_up_on_exit() {
        // Run on a dedicated thread so `OverflowOwner::drop` executes cleanly on thread exit.
        let handle = std::thread::spawn(|| {
            for id in 10_000u64..10_048u64 {
                assert!(!thread_primed_contains(id));
                assert!(thread_primed_insert(id));
                assert!(thread_primed_contains(id));
            }
            // Verify all 48 IDs (32 fast inline slots + 16 sorted overflow entries) remain visible.
            for id in 10_000u64..10_048u64 {
                assert!(thread_primed_contains(id), "missing primed id {id}");
            }
            assert!(!thread_primed_contains(0));
            assert!(!thread_primed_contains(9_999));
            assert!(!thread_primed_contains(10_048));
            assert_eq!(PRIMED_FAST_LEN.with(Cell::get), FAST_PRIMED_SLOTS);
            assert_eq!(PRIMED_OVERFLOW_LEN.with(Cell::get), 16);
        });
        handle
            .join()
            .expect("overflow thread passed and exited cleanly");
    }
}
