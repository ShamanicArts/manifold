//! Dynamic shared-library loader for Blood-compiled `manifold-node-v1` packs
//! (`blood build ... --emit cdylib`).
//!
//! Uses direct POSIX `dlopen`/`dlsym`/`dlclose` on Unix targets so `manifold-blood`
//! introduces zero extra third-party crates.

use std::path::Path;
use std::sync::Arc;

use crate::abi::{BloodLoadError, BloodNodeManifestEntry, BloodNodeVtable};

/// Loaded Blood shared library (`.so` / `.dylib`) pinned in memory by `Arc`.
///
/// Every [`crate::BloodNodeFactory`] and live [`crate::BloodNodeAdapter`] created
/// from this pack retains an `Arc<BloodLibraryHandle>` so the shared object can
/// never be unloaded while DSP instances are alive.
pub struct BloodLibraryHandle {
    #[cfg(unix)]
    raw: *mut std::ffi::c_void,
}

unsafe impl Send for BloodLibraryHandle {}
unsafe impl Sync for BloodLibraryHandle {}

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

        let library = Arc::new(BloodLibraryHandle { raw });
        let vtable = unsafe { resolve_vtable(raw)? };
        let entries = unsafe { vtable.read_manifest()? };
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

    pub fn vtable(&self) -> BloodNodeVtable {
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

    unsafe extern "C" {
        pub fn dlopen(filename: *const c_char, flags: c_int) -> *mut c_void;
        pub fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
        pub fn dlclose(handle: *mut c_void) -> c_int;
        pub fn dlerror() -> *const c_char;
    }
}
