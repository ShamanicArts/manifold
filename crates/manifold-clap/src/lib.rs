#[allow(dead_code)]
mod product {
    include!(concat!(env!("OUT_DIR"), "/plugin-export.rs"));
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
unsafe impl Sync for Features {}
const GRAPH_ID: &CStr = product::CLAP_ID;
static GRAPH_FEATURES: Features = Features([
    // Graph accepts audio inputs as well as notes. REAPER routes track audio
    // around a class advertised solely as an instrument, producing a dry mix.
    if product::INSTRUMENT {
        CLAP_PLUGIN_FEATURE_INSTRUMENT.as_ptr()
    } else {
        CLAP_PLUGIN_FEATURE_AUDIO_EFFECT.as_ptr()
    },
    CLAP_PLUGIN_FEATURE_STEREO.as_ptr(),
    null(),
]);
static GRAPH_DESCRIPTOR: clap_plugin_descriptor = clap_plugin_descriptor {
    clap_version: CLAP_VERSION,
    id: GRAPH_ID.as_ptr(),
    name: product::NAME_C.as_ptr(),
    vendor: product::VENDOR_C.as_ptr(),
    url: c"https://github.com/ShamanicArts/manifold".as_ptr(),
    manual_url: c"https://github.com/ShamanicArts/manifold".as_ptr(),
    support_url: c"https://github.com/ShamanicArts/manifold/issues".as_ptr(),
    version: product::VERSION_C.as_ptr(),
    description: c"Portable authored graph with Rust audio engine".as_ptr(),
    features: GRAPH_FEATURES.0.as_ptr(),
};

unsafe extern "C" fn factory_count(_factory: *const clap_plugin_factory) -> u32 {
    1
}
unsafe extern "C" fn factory_descriptor(
    _factory: *const clap_plugin_factory,
    index: u32,
) -> *const clap_plugin_descriptor {
    if index == 0 {
        &GRAPH_DESCRIPTOR
    } else {
        null()
    }
}
unsafe extern "C" fn factory_create(
    _factory: *const clap_plugin_factory,
    host: *const clap_host,
    id: *const c_char,
) -> *const clap_plugin {
    if host.is_null()
        || id.is_null()
        || !clap_version_is_compatible(unsafe { (*host).clap_version })
        || unsafe { CStr::from_ptr(id) } != GRAPH_ID
    {
        return null();
    }
    let instance = Box::into_raw(graph::Instance::new(host, &GRAPH_DESCRIPTOR));
    unsafe { &(*instance).plugin }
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
        let Ok(doc) = serde_json::from_slice::<serde_json::Value>(product::DEFAULT_GRAPH) else {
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
unsafe impl Sync for PresetProviderDesc {}
static PRESET_PROVIDER_DESC: PresetProviderDesc =
    PresetProviderDesc(clap_preset_discovery_provider_descriptor {
        clap_version: CLAP_VERSION,
        id: GRAPH_ID.as_ptr(),
        name: product::NAME_C.as_ptr(),
        vendor: product::VENDOR_C.as_ptr(),
    });

struct PresetProviderState {
    provider: clap_preset_discovery_provider,
    indexer: *const clap_preset_discovery_indexer,
}

unsafe extern "C" fn preset_provider_init(provider: *const clap_preset_discovery_provider) -> bool {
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
}

unsafe extern "C" fn preset_provider_destroy(provider: *const clap_preset_discovery_provider) {
    if provider.is_null() {
        return;
    }
    let data = unsafe { (*provider).provider_data as *mut PresetProviderState };
    if !data.is_null() {
        unsafe { drop(Box::from_raw(data)) };
    }
}

unsafe extern "C" fn preset_provider_get_metadata(
    provider: *const clap_preset_discovery_provider,
    location_kind: clap_preset_discovery_location_kind,
    _location: *const c_char,
    receiver: *const clap_preset_discovery_metadata_receiver,
) -> bool {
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
        id: GRAPH_ID.as_ptr(),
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
}

unsafe extern "C" fn preset_provider_get_extension(
    _provider: *const clap_preset_discovery_provider,
    _extension_id: *const c_char,
) -> *const c_void {
    null()
}

unsafe extern "C" fn preset_factory_count(_factory: *const clap_preset_discovery_factory) -> u32 {
    u32::from(!factory_preset_names().is_empty())
}

unsafe extern "C" fn preset_factory_descriptor(
    _factory: *const clap_preset_discovery_factory,
    index: u32,
) -> *const clap_preset_discovery_provider_descriptor {
    if index == 0 && !factory_preset_names().is_empty() {
        &PRESET_PROVIDER_DESC.0
    } else {
        null()
    }
}

unsafe extern "C" fn preset_factory_create(
    _factory: *const clap_preset_discovery_factory,
    indexer: *const clap_preset_discovery_indexer,
    provider_id: *const c_char,
) -> *const clap_preset_discovery_provider {
    if indexer.is_null()
        || provider_id.is_null()
        || factory_preset_names().is_empty()
        || !clap_version_is_compatible(unsafe { (*indexer).clap_version })
        || unsafe { CStr::from_ptr(provider_id) } != GRAPH_ID
    {
        return null();
    }
    let state = Box::into_raw(Box::new(PresetProviderState {
        provider: clap_preset_discovery_provider {
            desc: &PRESET_PROVIDER_DESC.0,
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
    if !path.is_null() {
        let path = unsafe { CStr::from_ptr(path) }
            .to_string_lossy()
            .into_owned();
        let _ = PLUGIN_PATH.set(PathBuf::from(path));
    }
    true
}
unsafe extern "C" fn entry_deinit() {}
unsafe extern "C" fn entry_factory(id: *const c_char) -> *const c_void {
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
