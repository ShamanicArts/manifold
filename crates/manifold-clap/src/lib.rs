#[allow(dead_code)]
mod product {
    include!(concat!(env!("OUT_DIR"), "/plugin-export.rs"));
}
// Loadable CLAP adapter for an authored Manifold graph product.

mod graph;
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
mod graph_gui;

use std::ffi::{CStr, c_char, c_void};
use std::path::PathBuf;
use std::ptr::null;
use std::sync::OnceLock;

use clap_sys::entry::clap_plugin_entry;
use clap_sys::factory::plugin_factory::{CLAP_PLUGIN_FACTORY_ID, clap_plugin_factory};
use clap_sys::host::clap_host;
use clap_sys::plugin::{clap_plugin, clap_plugin_descriptor};
use clap_sys::plugin_features::{
    CLAP_PLUGIN_FEATURE_AUDIO_EFFECT, CLAP_PLUGIN_FEATURE_INSTRUMENT, CLAP_PLUGIN_FEATURE_STEREO,
};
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
    if unsafe { CStr::from_ptr(id) } == CLAP_PLUGIN_FACTORY_ID {
        &FACTORY.0 as *const _ as *const c_void
    } else {
        null()
    }
}

#[repr(transparent)]
pub struct Entry(clap_plugin_entry);
unsafe impl Sync for Entry {}
#[unsafe(no_mangle)]
pub static clap_entry: Entry = Entry(clap_plugin_entry {
    clap_version: CLAP_VERSION,
    init: Some(entry_init),
    deinit: Some(entry_deinit),
    get_factory: Some(entry_factory),
});
