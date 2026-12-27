#[allow(dead_code)]
mod product {
    use std::sync::OnceLock;

    use manifold_plugin_host::product::{CompileTimeProduct, RuntimeProduct};

    mod compiled {
        include!(concat!(env!("OUT_DIR"), "/plugin-export.rs"));
    }

    static RUNTIME: OnceLock<RuntimeProduct> = OnceLock::new();

    pub fn runtime() -> &'static RuntimeProduct {
        RUNTIME.get_or_init(|| {
            RuntimeProduct::resolve(
                None,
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

    pub const COMPILED_PROCESSOR: [u32; 4] = compiled::PROCESSOR;
    pub const COMPILED_CONTROLLER: [u32; 4] = compiled::CONTROLLER;
    pub const COMPILED_DEFAULT_GRAPH: &[u8] = compiled::DEFAULT_GRAPH;

    pub fn exported() -> bool {
        runtime().exported
    }
    pub fn name() -> &'static str {
        &runtime().name
    }
    pub fn id() -> &'static str {
        &runtime().id
    }
    pub fn vendor() -> &'static str {
        &runtime().vendor
    }
    pub fn version() -> &'static str {
        &runtime().version
    }
    pub fn category() -> &'static str {
        &runtime().category
    }
    pub fn processor() -> [u32; 4] {
        runtime().processor
    }
    pub fn controller() -> [u32; 4] {
        runtime().controller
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
// VST3 host adapter for an authored Manifold graph product.
// The browser Wasm and native host paths both execute manifold-core DSP.

mod graph_contract;
mod graph_controller;
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
mod graph_editor;
mod graph_processor;
mod preset;
mod util;

pub use preset::export_graph_preset;

use std::ffi::c_void;

use util::copy_cstring;
use vst3::{Class, ComWrapper, Steinberg::*};

struct Factory;

impl Class for Factory {
    type Interfaces = (IPluginFactory2,);
}

/// Class index 0 is the audio component, 1 its edit controller.
fn class_cid(index: i32) -> Option<TUID> {
    match index {
        0 => Some(graph_processor::GraphProcessor::cid()),
        1 => Some(graph_controller::GraphController::cid()),
        _ => None,
    }
}

fn fill_class_info(index: i32, info: &mut PClassInfo) -> tresult {
    let Some(cid) = class_cid(index) else {
        return kInvalidArgument;
    };
    info.cid = cid;
    info.cardinality = PClassInfo_::ClassCardinality_::kManyInstances as i32;
    copy_cstring(
        if index == 0 {
            "Audio Module Class"
        } else {
            "Component Controller Class"
        },
        &mut info.category,
    );
    copy_cstring(product::name(), &mut info.name);
    kResultOk
}

/// Zero-allocation panic containment guard for VST3 C-ABI / COM entrypoints.
#[inline]
pub(crate) fn ffi_guard<T>(fallback: T, f: impl FnOnce() -> T) -> T {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).unwrap_or(fallback)
}

impl IPluginFactoryTrait for Factory {
    unsafe fn getFactoryInfo(&self, info: *mut PFactoryInfo) -> tresult {
        ffi_guard(kResultFalse, || {
            if info.is_null() {
                return kInvalidArgument;
            }
            let info = unsafe { &mut *info };
            copy_cstring(product::vendor(), &mut info.vendor);
            copy_cstring("https://github.com/ShamanicArts/manifold", &mut info.url);
            copy_cstring("", &mut info.email);
            info.flags = PFactoryInfo_::FactoryFlags_::kUnicode as i32;
            kResultOk
        })
    }

    unsafe fn countClasses(&self) -> i32 {
        ffi_guard(0, || 2)
    }

    unsafe fn getClassInfo(&self, index: i32, info: *mut PClassInfo) -> tresult {
        ffi_guard(kResultFalse, || {
            if info.is_null() {
                return kInvalidArgument;
            }
            fill_class_info(index, unsafe { &mut *info })
        })
    }

    unsafe fn createInstance(
        &self,
        cid: FIDString,
        iid: FIDString,
        obj: *mut *mut c_void,
    ) -> tresult {
        ffi_guard(kResultFalse, || {
            if cid.is_null() || iid.is_null() || obj.is_null() {
                return kInvalidArgument;
            }
            let cid = unsafe { *(cid as *const TUID) };
            let instance = if cid == graph_processor::GraphProcessor::cid() {
                ComWrapper::new(graph_processor::GraphProcessor::new())
                    .to_com_ptr::<FUnknown>()
                    .unwrap()
            } else if cid == graph_controller::GraphController::cid() {
                ComWrapper::new(graph_controller::GraphController::new())
                    .to_com_ptr::<FUnknown>()
                    .unwrap()
            } else {
                return kInvalidArgument;
            };
            let pointer = instance.as_ptr();
            unsafe { ((*(*pointer).vtbl).queryInterface)(pointer, iid as *mut TUID, obj) }
        })
    }
}

impl IPluginFactory2Trait for Factory {
    unsafe fn getClassInfo2(&self, index: i32, info: *mut PClassInfo2) -> tresult {
        ffi_guard(kResultFalse, || {
            if info.is_null() {
                return kInvalidArgument;
            }
            let info = unsafe { &mut *info };
            let Some(cid) = class_cid(index) else {
                return kInvalidArgument;
            };
            info.cid = cid;
            info.cardinality = PClassInfo_::ClassCardinality_::kManyInstances as i32;
            copy_cstring(
                if index == 0 {
                    "Audio Module Class"
                } else {
                    "Component Controller Class"
                },
                &mut info.category,
            );
            copy_cstring(product::name(), &mut info.name);
            info.classFlags = 0;
            copy_cstring(
                if index != 0 {
                    ""
                } else if product::exported() {
                    product::category()
                } else {
                    "Fx"
                },
                &mut info.subCategories,
            );
            copy_cstring(product::vendor(), &mut info.vendor);
            copy_cstring(product::version(), &mut info.version);
            copy_cstring("VST 3.8.0", &mut info.sdkVersion);
            kResultOk
        })
    }
}

/// Create the VST3 `IPluginFactory` COM pointer for this build's configured Manifold product.
pub fn create_plugin_factory() -> *mut c_void {
    ffi_guard(std::ptr::null_mut(), || {
        ComWrapper::new(Factory)
            .to_com_ptr::<IPluginFactory>()
            .map(|p| p.into_raw().cast())
            .unwrap_or(std::ptr::null_mut())
    })
}

#[cfg(all(feature = "export-symbols", target_os = "linux"))]
#[unsafe(no_mangle)]
pub extern "system" fn ModuleEntry(_library_handle: *mut c_void) -> bool {
    true
}

#[cfg(all(feature = "export-symbols", target_os = "linux"))]
#[unsafe(no_mangle)]
pub extern "system" fn ModuleExit() -> bool {
    true
}

#[cfg(all(feature = "export-symbols", target_os = "windows"))]
#[unsafe(no_mangle)]
pub extern "system" fn InitDll() -> bool {
    true
}

#[cfg(all(feature = "export-symbols", target_os = "windows"))]
#[unsafe(no_mangle)]
pub extern "system" fn ExitDll() -> bool {
    true
}

#[cfg(all(feature = "export-symbols", target_os = "macos"))]
#[unsafe(no_mangle)]
pub extern "system" fn bundleEntry(_bundle: *mut c_void) -> bool {
    true
}

#[cfg(all(feature = "export-symbols", target_os = "macos"))]
#[unsafe(no_mangle)]
pub extern "system" fn bundleExit() -> bool {
    true
}

#[cfg(feature = "export-symbols")]
#[unsafe(no_mangle)]
pub extern "system" fn GetPluginFactory() -> *mut IPluginFactory {
    create_plugin_factory().cast()
}

/// Export the VST3 C-ABI entry symbols (`GetPluginFactory` and platform module
/// init/exit hooks) from a downstream `cdylib` crate.
///
/// Use with `manifold-vst3 = { version = "...", default-features = false, features = [...] }`
/// (or via `manifold_audio::vst3::export_vst3_plugin!()`).
#[macro_export]
macro_rules! export_vst3_plugin {
    () => {
        #[cfg(target_os = "linux")]
        #[unsafe(no_mangle)]
        pub extern "system" fn ModuleEntry(_library_handle: *mut ::core::ffi::c_void) -> bool {
            true
        }

        #[cfg(target_os = "linux")]
        #[unsafe(no_mangle)]
        pub extern "system" fn ModuleExit() -> bool {
            true
        }

        #[cfg(target_os = "windows")]
        #[unsafe(no_mangle)]
        pub extern "system" fn InitDll() -> bool {
            true
        }

        #[cfg(target_os = "windows")]
        #[unsafe(no_mangle)]
        pub extern "system" fn ExitDll() -> bool {
            true
        }

        #[cfg(target_os = "macos")]
        #[unsafe(no_mangle)]
        pub extern "system" fn bundleEntry(_bundle: *mut ::core::ffi::c_void) -> bool {
            true
        }

        #[cfg(target_os = "macos")]
        #[unsafe(no_mangle)]
        pub extern "system" fn bundleExit() -> bool {
            true
        }

        #[unsafe(no_mangle)]
        pub extern "system" fn GetPluginFactory() -> *mut ::core::ffi::c_void {
            $crate::create_plugin_factory()
        }
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ptr::null_mut;
    use std::sync::{Arc, Mutex};
    use vst3::{
        ComPtr, Interface,
        Steinberg::Vst::{
            AudioBusBuffers, AudioBusBuffers__type0, BusDirections_, IAudioProcessorTrait,
            IComponent, IComponentTrait, IEditController, IEditControllerTrait, MediaTypes_,
            ProcessData, ProcessSetup, SpeakerArr, SymbolicSampleSizes_,
        },
    };

    struct StreamData {
        bytes: Vec<u8>,
        position: usize,
    }
    struct MemoryStream(Arc<Mutex<StreamData>>);

    impl Class for MemoryStream {
        type Interfaces = (IBStream,);
    }
    impl IBStreamTrait for MemoryStream {
        unsafe fn read(&self, buffer: *mut c_void, capacity: i32, count: *mut i32) -> tresult {
            if buffer.is_null() || capacity < 0 || count.is_null() {
                return kInvalidArgument;
            }
            let Ok(mut data) = self.0.lock() else {
                return kResultFalse;
            };
            let read = (data.bytes.len() - data.position).min(capacity as usize);
            unsafe {
                std::ptr::copy_nonoverlapping(
                    data.bytes.as_ptr().add(data.position),
                    buffer.cast(),
                    read,
                );
                *count = read as i32;
            }
            data.position += read;
            kResultOk
        }
        unsafe fn write(&self, buffer: *mut c_void, size: i32, count: *mut i32) -> tresult {
            if buffer.is_null() || size < 0 || count.is_null() {
                return kInvalidArgument;
            }
            let Ok(mut data) = self.0.lock() else {
                return kResultFalse;
            };
            let end = data.position + size as usize;
            if end > data.bytes.len() {
                data.bytes.resize(end, 0);
            }
            unsafe {
                std::ptr::copy_nonoverlapping(
                    buffer.cast::<u8>(),
                    data.bytes.as_mut_ptr().add(data.position),
                    size as usize,
                );
                *count = size;
            }
            data.position = end;
            kResultOk
        }
        unsafe fn seek(&self, _position: i64, _mode: i32, _result: *mut i64) -> tresult {
            kNotImplemented
        }
        unsafe fn tell(&self, _position: *mut i64) -> tresult {
            kNotImplemented
        }
    }

    fn stream(bytes: Vec<u8>) -> (ComPtr<IBStream>, Arc<Mutex<StreamData>>) {
        let data = Arc::new(Mutex::new(StreamData { bytes, position: 0 }));
        let stream = ComWrapper::new(MemoryStream(data.clone()))
            .to_com_ptr::<IBStream>()
            .unwrap();
        (stream, data)
    }

    #[test]
    fn factory_creates_graph_processor_and_controller() {
        let factory = unsafe { ComPtr::from_raw(GetPluginFactory()) }.unwrap();
        assert_eq!(unsafe { factory.countClasses() }, 2);
        for (cid, iid) in [
            (graph_processor::GraphProcessor::CID, IComponent::IID),
            (graph_controller::GraphController::CID, IEditController::IID),
        ] {
            let mut object = null_mut();
            let result = unsafe {
                factory.createInstance(
                    cid.as_ptr() as FIDString,
                    iid.as_ptr() as FIDString,
                    &mut object,
                )
            };
            assert_eq!(result, kResultOk);
            assert!(!object.is_null());
            let unknown = unsafe { ComPtr::<FUnknown>::from_raw(object as *mut FUnknown) }.unwrap();
            drop(unknown);
        }
    }

    #[test]
    fn graph_state_restores_a_sidechain_route_and_controller() {
        let mut document: serde_json::Value =
            serde_json::from_slice(graph_contract::DEFAULT_PROJECT).unwrap();
        document["signal"]["nodes"] = serde_json::json!([
            {"id": 1, "type": "input.raw"},
            {"id": 2, "type": "input.sidechain"},
            {"id": 3, "type": "output"}
        ]);
        document["signal"]["connections"] =
            serde_json::json!([{"from": 2, "to": 3, "inputPort": 0}]);
        document["signal"]["initialParameters"] = serde_json::json!([]);
        let bytes = serde_json::to_vec(&document).unwrap();
        let graph = graph_processor::GraphProcessor::new();
        let (input, _) = stream(bytes);
        assert_eq!(unsafe { graph.setState(input.as_ptr()) }, kResultOk);
        let (output, saved_data) = stream(Vec::new());
        assert_eq!(unsafe { graph.getState(output.as_ptr()) }, kResultOk);
        let saved = saved_data.lock().unwrap().bytes.clone();
        assert!(manifold_native::project::NativeProject::parse(&saved).is_ok());
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&saved).unwrap()["signal"]["connections"]
                [0]["from"],
            2
        );
        let controller = graph_controller::GraphController::new();
        let (controller_input, _) = stream(saved);
        assert_eq!(
            unsafe { controller.setComponentState(controller_input.as_ptr()) },
            kResultOk
        );
        assert_eq!(
            unsafe { controller.getParameterCount() },
            manifold_native::parameters::STUDIO_HOST_SLOT_COUNT as i32
                + 1
                + crate::graph_contract::MIDI_PARAMS_PER_BUS as i32
        );
        let snapshot = controller.shared.snapshot().unwrap();
        assert!(
            snapshot["nodes"]
                .as_array()
                .unwrap()
                .iter()
                .any(|node| node["type"] == "input.sidechain")
        );
        assert!(snapshot["controls"].as_array().unwrap().is_empty());

        let mut setup = ProcessSetup {
            processMode: 0,
            symbolicSampleSize: SymbolicSampleSizes_::kSample32 as i32,
            maxSamplesPerBlock: 32,
            sampleRate: 48_000.,
        };
        assert_eq!(unsafe { graph.setupProcessing(&mut setup) }, kResultOk);
        let mut inputs = [SpeakerArr::kStereo, SpeakerArr::kStereo];
        let mut outputs = [SpeakerArr::kStereo];
        assert_eq!(
            unsafe { graph.setBusArrangements(inputs.as_mut_ptr(), 2, outputs.as_mut_ptr(), 1) },
            kResultOk
        );
        assert_eq!(
            unsafe {
                graph.activateBus(
                    MediaTypes_::kAudio as i32,
                    BusDirections_::kInput as i32,
                    1,
                    1,
                )
            },
            kResultOk
        );
        assert_eq!(unsafe { graph.setActive(1) }, kResultOk);

        let mut main_left = [0.8_f32; 32];
        let mut main_right = [-0.8_f32; 32];
        let mut side_left = [0.2_f32; 32];
        let mut side_right = [-0.3_f32; 32];
        let mut rendered_left = [0_f32; 32];
        let mut rendered_right = [0_f32; 32];
        let mut main_channels = [main_left.as_mut_ptr(), main_right.as_mut_ptr()];
        let mut side_channels = [side_left.as_mut_ptr(), side_right.as_mut_ptr()];
        let mut output_channels = [rendered_left.as_mut_ptr(), rendered_right.as_mut_ptr()];
        let mut buses = [
            AudioBusBuffers {
                numChannels: 2,
                silenceFlags: 0,
                __field0: AudioBusBuffers__type0 {
                    channelBuffers32: main_channels.as_mut_ptr(),
                },
            },
            AudioBusBuffers {
                numChannels: 2,
                silenceFlags: 0,
                __field0: AudioBusBuffers__type0 {
                    channelBuffers32: side_channels.as_mut_ptr(),
                },
            },
        ];
        let mut output_bus = AudioBusBuffers {
            numChannels: 2,
            silenceFlags: 0,
            __field0: AudioBusBuffers__type0 {
                channelBuffers32: output_channels.as_mut_ptr(),
            },
        };
        let mut data = ProcessData {
            processMode: 0,
            symbolicSampleSize: SymbolicSampleSizes_::kSample32 as i32,
            numSamples: 32,
            numInputs: 2,
            numOutputs: 1,
            inputs: buses.as_mut_ptr(),
            outputs: &mut output_bus,
            inputParameterChanges: null_mut(),
            outputParameterChanges: null_mut(),
            inputEvents: null_mut(),
            outputEvents: null_mut(),
            processContext: null_mut(),
        };
        assert_eq!(unsafe { graph.process(&mut data) }, kResultOk);
        assert_eq!(rendered_left, side_left);
        assert_eq!(rendered_right, side_right);
        assert_eq!(unsafe { graph.setActive(0) }, kResultOk);
    }
}
