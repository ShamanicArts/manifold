#[allow(dead_code)]
mod product {
    use std::ffi::CStr;
    use std::path::Path;
    use std::sync::OnceLock;

    use manifold_plugin_host::product::{CompileTimeProduct, RuntimeProduct};

    mod compiled {
        include!(concat!(env!("OUT_DIR"), "/plugin-export.rs"));
    }

    static RUNTIME: OnceLock<RuntimeProduct> = OnceLock::new();

    pub fn init(module_path: Option<&Path>) -> &'static RuntimeProduct {
        RUNTIME.get_or_init(|| {
            RuntimeProduct::resolve(
                module_path,
                CompileTimeProduct {
                    exported: compiled::EXPORTED,
                    name: compiled::NAME,
                    id: compiled::CLAP_ID
                        .to_str()
                        .unwrap_or("arts.shamanic.manifold.graph"),
                    vendor: compiled::VENDOR,
                    version: compiled::VERSION,
                    category: compiled::CATEGORY,
                    instrument: compiled::INSTRUMENT,
                    processor: compiled::PROCESSOR,
                    controller: compiled::CONTROLLER,
                    editor_backend: compiled::EDITOR_BACKEND,
                    editor: compiled::EDITOR,
                    default_graph: compiled::DEFAULT_GRAPH,
                    default_package: compiled::DEFAULT_PACKAGE,
                },
            )
        })
    }

    pub fn runtime() -> &'static RuntimeProduct {
        init(crate::PLUGIN_PATH.get().map(|p| p.as_path()))
    }

    pub fn exported() -> bool {
        runtime().exported
    }
    pub fn name() -> &'static str {
        &runtime().name
    }
    pub fn name_c() -> &'static CStr {
        runtime().name_c()
    }
    pub fn clap_id() -> &'static CStr {
        runtime().id_c()
    }
    pub fn id() -> &'static str {
        &runtime().id
    }
    pub fn vendor_c() -> &'static CStr {
        runtime().vendor_c()
    }
    pub fn version_c() -> &'static CStr {
        runtime().version_c()
    }
    pub fn instrument() -> bool {
        runtime().instrument
    }
    pub fn editor_backend() -> &'static str {
        &runtime().editor_backend
    }
    pub fn editor() -> &'static [u8] {
        &runtime().editor
    }
    pub fn default_graph() -> &'static [u8] {
        &runtime().default_graph
    }
    pub fn default_package() -> &'static [u8] {
        &runtime().default_package
    }
}
// Loadable CLAP adapter for an authored Manifold graph product.

mod graph;
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
mod graph_gui;

use std::ffi::{CStr, CString, c_char, c_void};
use std::path::PathBuf;
use std::ptr::{null, null_mut};
use std::sync::OnceLock;

use clap_sys::entry::clap_plugin_entry;
use clap_sys::factory::plugin_factory::{CLAP_PLUGIN_FACTORY_ID, clap_plugin_factory};
use clap_sys::factory::preset_discovery::{
    CLAP_PRESET_DISCOVERY_FACTORY_ID, CLAP_PRESET_DISCOVERY_FACTORY_ID_COMPAT,
    CLAP_PRESET_DISCOVERY_IS_FACTORY_CONTENT, CLAP_PRESET_DISCOVERY_LOCATION_PLUGIN,
    clap_preset_discovery_factory, clap_preset_discovery_indexer, clap_preset_discovery_location,
    clap_preset_discovery_location_kind, clap_preset_discovery_metadata_receiver,
    clap_preset_discovery_provider, clap_preset_discovery_provider_descriptor,
};
use clap_sys::host::clap_host;
use clap_sys::plugin::{clap_plugin, clap_plugin_descriptor};
use clap_sys::plugin_features::{
    CLAP_PLUGIN_FEATURE_AUDIO_EFFECT, CLAP_PLUGIN_FEATURE_INSTRUMENT, CLAP_PLUGIN_FEATURE_STEREO,
};
use clap_sys::universal_plugin_id::clap_universal_plugin_id;
use clap_sys::version::{CLAP_VERSION, clap_version_is_compatible};

/// Path of the loaded `.clap` module, recorded by `clap_entry.init` so the
/// editor can locate the sibling `manifold-editor` binary and assets.
pub(crate) static PLUGIN_PATH: OnceLock<PathBuf> = OnceLock::new();

struct Features([*const c_char; 3]);
unsafe impl Send for Features {}
unsafe impl Sync for Features {}

struct Descriptor(clap_plugin_descriptor);
unsafe impl Send for Descriptor {}
unsafe impl Sync for Descriptor {}

#[cfg(test)]
pub(crate) fn graph_id() -> &'static CStr {
    product::clap_id()
}

static GRAPH_FEATURES: OnceLock<Features> = OnceLock::new();
static GRAPH_DESCRIPTOR: OnceLock<Descriptor> = OnceLock::new();

fn graph_features() -> &'static Features {
    GRAPH_FEATURES.get_or_init(|| {
        // Graph accepts audio inputs as well as notes. REAPER routes track audio
        // around a class advertised solely as an instrument, producing a dry mix.
        Features([
            if product::instrument() {
                CLAP_PLUGIN_FEATURE_INSTRUMENT.as_ptr()
            } else {
                CLAP_PLUGIN_FEATURE_AUDIO_EFFECT.as_ptr()
            },
            CLAP_PLUGIN_FEATURE_STEREO.as_ptr(),
            null(),
        ])
    })
}

pub(crate) fn graph_descriptor() -> &'static clap_plugin_descriptor {
    &GRAPH_DESCRIPTOR
        .get_or_init(|| {
            Descriptor(clap_plugin_descriptor {
                clap_version: CLAP_VERSION,
                id: product::clap_id().as_ptr(),
                name: product::name_c().as_ptr(),
                vendor: product::vendor_c().as_ptr(),
                url: c"https://github.com/ShamanicArts/manifold".as_ptr(),
                manual_url: c"https://github.com/ShamanicArts/manifold".as_ptr(),
                support_url: c"https://github.com/ShamanicArts/manifold/issues".as_ptr(),
                version: product::version_c().as_ptr(),
                description: c"Portable authored graph with Rust audio engine".as_ptr(),
                features: graph_features().0.as_ptr(),
            })
        })
        .0
}

/// Zero-allocation panic containment guard for real-time audio callbacks.
#[inline]
pub(crate) fn ffi_guard_rt<T>(fallback: T, f: impl FnOnce() -> T) -> T {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).unwrap_or(fallback)
}

fn panic_payload_message(payload: &(dyn std::any::Any + Send)) -> String {
    if let Some(s) = payload.downcast_ref::<&str>() {
        (*s).to_owned()
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else {
        "non-string panic payload".to_owned()
    }
}

/// Panic containment guard for non-audio CLAP C-ABI entrypoints.
#[inline]
pub(crate) fn ffi_guard<T>(fallback: T, f: impl FnOnce() -> T) -> T {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)) {
        Ok(value) => value,
        Err(payload) => {
            let msg = panic_payload_message(payload.as_ref());
            let _ = manifold_plugin_host::diagnostics::report_fault(
                manifold_plugin_host::diagnostics::HostFault {
                    fault_kind: "host.ffi_panic".into(),
                    category: "crash".into(),
                    severity: "blocker".into(),
                    surface: "clap".into(),
                    device_name: product::name().to_owned(),
                    summary: format!("Recovered panic in CLAP FFI entrypoint: {msg}"),
                    details: msg,
                    ..Default::default()
                },
                None,
                PLUGIN_PATH.get().map(PathBuf::as_path),
            );
            fallback
        }
    }
}

#[inline]
pub(crate) fn ffi_guard_void(f: impl FnOnce()) {
    if let Err(payload) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)) {
        let msg = panic_payload_message(payload.as_ref());
        let _ = manifold_plugin_host::diagnostics::report_fault(
            manifold_plugin_host::diagnostics::HostFault {
                fault_kind: "host.ffi_panic".into(),
                category: "crash".into(),
                severity: "blocker".into(),
                surface: "clap".into(),
                device_name: product::name().to_owned(),
                summary: format!("Recovered panic in CLAP FFI entrypoint: {msg}"),
                details: msg,
                ..Default::default()
            },
            None,
            PLUGIN_PATH.get().map(PathBuf::as_path),
        );
    }
}

unsafe extern "C" fn factory_count(_factory: *const clap_plugin_factory) -> u32 {
    1
}
unsafe extern "C" fn factory_descriptor(
    _factory: *const clap_plugin_factory,
    index: u32,
) -> *const clap_plugin_descriptor {
    ffi_guard(null(), || {
        if index == 0 {
            graph_descriptor()
        } else {
            null()
        }
    })
}
unsafe extern "C" fn factory_create(
    _factory: *const clap_plugin_factory,
    host: *const clap_host,
    id: *const c_char,
) -> *const clap_plugin {
    ffi_guard(null(), || {
        if host.is_null()
            || id.is_null()
            || !clap_version_is_compatible(unsafe { (*host).clap_version })
            || unsafe { CStr::from_ptr(id) } != product::clap_id()
        {
            return null();
        }
        let instance = Box::into_raw(graph::Instance::new(host, graph_descriptor()));
        unsafe { &(*instance).plugin }
    })
}

struct Factory(clap_plugin_factory);
unsafe impl Sync for Factory {}
static FACTORY: Factory = Factory(clap_plugin_factory {
    get_plugin_count: Some(factory_count),
    get_plugin_descriptor: Some(factory_descriptor),
    create_plugin: Some(factory_create),
});

static FACTORY_PRESET_NAMES: OnceLock<Vec<CString>> = OnceLock::new();

fn factory_preset_names() -> &'static [CString] {
    FACTORY_PRESET_NAMES.get_or_init(|| {
        let Ok(doc) = serde_json::from_slice::<serde_json::Value>(product::default_graph()) else {
            return Vec::new();
        };
        let Some(items) = doc["presets"].as_array() else {
            return Vec::new();
        };
        items
            .iter()
            .filter_map(|p| p["name"].as_str())
            .filter_map(|name| CString::new(name).ok())
            .collect()
    })
}

struct PresetProviderDesc(clap_preset_discovery_provider_descriptor);
unsafe impl Send for PresetProviderDesc {}
unsafe impl Sync for PresetProviderDesc {}
static PRESET_PROVIDER_DESC: OnceLock<PresetProviderDesc> = OnceLock::new();

fn preset_provider_desc() -> &'static clap_preset_discovery_provider_descriptor {
    &PRESET_PROVIDER_DESC
        .get_or_init(|| {
            PresetProviderDesc(clap_preset_discovery_provider_descriptor {
                clap_version: CLAP_VERSION,
                id: product::clap_id().as_ptr(),
                name: product::name_c().as_ptr(),
                vendor: product::vendor_c().as_ptr(),
            })
        })
        .0
}

struct PresetProviderState {
    provider: clap_preset_discovery_provider,
    indexer: *const clap_preset_discovery_indexer,
}

unsafe extern "C" fn preset_provider_init(provider: *const clap_preset_discovery_provider) -> bool {
    ffi_guard(false, || {
        if provider.is_null() {
            return false;
        }
        let state = unsafe { &*((*provider).provider_data as *const PresetProviderState) };
        if state.indexer.is_null() {
            return false;
        }
        let Some(declare_location) = (unsafe { (*state.indexer).declare_location }) else {
            return false;
        };
        let loc = clap_preset_discovery_location {
            flags: CLAP_PRESET_DISCOVERY_IS_FACTORY_CONTENT,
            name: c"Factory Presets".as_ptr(),
            kind: CLAP_PRESET_DISCOVERY_LOCATION_PLUGIN,
            location: null(),
        };
        unsafe { declare_location(state.indexer, &loc) }
    })
}

unsafe extern "C" fn preset_provider_destroy(provider: *const clap_preset_discovery_provider) {
    ffi_guard_void(|| {
        if provider.is_null() {
            return;
        }
        let data = unsafe { (*provider).provider_data as *mut PresetProviderState };
        if !data.is_null() {
            unsafe { drop(Box::from_raw(data)) };
        }
    });
}

unsafe extern "C" fn preset_provider_get_metadata(
    provider: *const clap_preset_discovery_provider,
    location_kind: clap_preset_discovery_location_kind,
    _location: *const c_char,
    receiver: *const clap_preset_discovery_metadata_receiver,
) -> bool {
    ffi_guard(false, || {
        if provider.is_null()
            || receiver.is_null()
            || location_kind != CLAP_PRESET_DISCOVERY_LOCATION_PLUGIN
        {
            return false;
        }
        let Some(begin_preset) = (unsafe { (*receiver).begin_preset }) else {
            return false;
        };
        let add_plugin_id = unsafe { (*receiver).add_plugin_id };
        let set_flags = unsafe { (*receiver).set_flags };
        let plugin_id = clap_universal_plugin_id {
            abi: c"clap".as_ptr(),
            id: product::clap_id().as_ptr(),
        };
        for name in factory_preset_names() {
            if !unsafe { begin_preset(receiver, name.as_ptr(), name.as_ptr()) } {
                continue;
            }
            if let Some(add_id) = add_plugin_id {
                unsafe { add_id(receiver, &plugin_id) };
            }
            if let Some(flags) = set_flags {
                unsafe { flags(receiver, CLAP_PRESET_DISCOVERY_IS_FACTORY_CONTENT) };
            }
        }
        true
    })
}

unsafe extern "C" fn preset_provider_get_extension(
    _provider: *const clap_preset_discovery_provider,
    _extension_id: *const c_char,
) -> *const c_void {
    null()
}

unsafe extern "C" fn preset_factory_count(_factory: *const clap_preset_discovery_factory) -> u32 {
    ffi_guard(0, || u32::from(!factory_preset_names().is_empty()))
}

unsafe extern "C" fn preset_factory_descriptor(
    _factory: *const clap_preset_discovery_factory,
    index: u32,
) -> *const clap_preset_discovery_provider_descriptor {
    ffi_guard(null(), || {
        if index == 0 && !factory_preset_names().is_empty() {
            preset_provider_desc()
        } else {
            null()
        }
    })
}

unsafe extern "C" fn preset_factory_create(
    _factory: *const clap_preset_discovery_factory,
    indexer: *const clap_preset_discovery_indexer,
    provider_id: *const c_char,
) -> *const clap_preset_discovery_provider {
    ffi_guard(null(), || {
        if indexer.is_null()
            || provider_id.is_null()
            || factory_preset_names().is_empty()
            || !clap_version_is_compatible(unsafe { (*indexer).clap_version })
            || unsafe { CStr::from_ptr(provider_id) } != product::clap_id()
        {
            return null();
        }
        let state = Box::into_raw(Box::new(PresetProviderState {
            provider: clap_preset_discovery_provider {
                desc: preset_provider_desc(),
                provider_data: null_mut(),
                init: Some(preset_provider_init),
                destroy: Some(preset_provider_destroy),
                get_metadata: Some(preset_provider_get_metadata),
                get_extension: Some(preset_provider_get_extension),
            },
            indexer,
        }));
        unsafe {
            (*state).provider.provider_data = state.cast();
            &(*state).provider
        }
    })
}

struct PresetDiscoveryFactory(clap_preset_discovery_factory);
unsafe impl Sync for PresetDiscoveryFactory {}
static PRESET_DISCOVERY_FACTORY: PresetDiscoveryFactory =
    PresetDiscoveryFactory(clap_preset_discovery_factory {
        count: Some(preset_factory_count),
        get_descriptor: Some(preset_factory_descriptor),
        create: Some(preset_factory_create),
    });

unsafe extern "C" fn entry_init(path: *const c_char) -> bool {
    ffi_guard(false, || {
        if !path.is_null() {
            let path = unsafe { CStr::from_ptr(path) }
                .to_string_lossy()
                .into_owned();
            let path_buf = PathBuf::from(path);
            let _ = PLUGIN_PATH.set(path_buf.clone());
            let _ = product::init(Some(&path_buf));
        } else {
            let _ = product::init(None);
        }
        true
    })
}
unsafe extern "C" fn entry_deinit() {}
unsafe extern "C" fn entry_factory(id: *const c_char) -> *const c_void {
    ffi_guard(null(), || {
        if id.is_null() {
            return null();
        }
        let id = unsafe { CStr::from_ptr(id) };
        if id == CLAP_PLUGIN_FACTORY_ID {
            &FACTORY.0 as *const _ as *const c_void
        } else if (id == CLAP_PRESET_DISCOVERY_FACTORY_ID
            || id == CLAP_PRESET_DISCOVERY_FACTORY_ID_COMPAT)
            && !factory_preset_names().is_empty()
        {
            &PRESET_DISCOVERY_FACTORY.0 as *const _ as *const c_void
        } else {
            null()
        }
    })
}

#[repr(transparent)]
pub struct Entry(clap_plugin_entry);
unsafe impl Sync for Entry {}

/// Static CLAP plugin entry descriptor for this build's configured Manifold product.
pub const CLAP_ENTRY: Entry = Entry(clap_plugin_entry {
    clap_version: CLAP_VERSION,
    init: Some(entry_init),
    deinit: Some(entry_deinit),
    get_factory: Some(entry_factory),
});

#[cfg(feature = "export-symbols")]
#[unsafe(no_mangle)]
pub static clap_entry: Entry = CLAP_ENTRY;

/// Export the CLAP C-ABI `clap_entry` symbol from a downstream `cdylib` crate.
///
/// Use with `manifold-clap = { version = "...", default-features = false, features = [...] }`
/// (or via `manifold_audio::clap::export_clap_plugin!()`).
#[macro_export]
macro_rules! export_clap_plugin {
    () => {
        #[unsafe(no_mangle)]
        pub static clap_entry: $crate::Entry = $crate::CLAP_ENTRY;
    };
}
