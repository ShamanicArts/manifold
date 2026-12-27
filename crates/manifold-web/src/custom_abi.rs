//! The compiler owns the registry alongside its thread-local graph builder.
//! Prepared handles own their DSP instances and need no registry on the audio agent.

use manifold_core::custom_node::{CustomNodeConfig, CustomNodeFactory, NodeRegistry};
use manifold_core::graph::{GraphError, NodeKind};
use std::cell::RefCell;

use super::ffi_guard;

fn initial_registry() -> NodeRegistry {
    #[allow(unused_mut)]
    let mut registry = NodeRegistry::new();
    #[cfg(feature = "pack-fx")]
    let _ = manifold_pack_fx::pack::register_all(&mut registry);
    #[cfg(feature = "pack-synth")]
    let _ = manifold_pack_synth::pack::register_all(&mut registry);
    #[cfg(feature = "pack-spatial")]
    let _ = manifold_pack_spatial::pack::register_all(&mut registry);
    #[cfg(feature = "pack-daw")]
    let _ = manifold_pack_daw::pack::register_all(&mut registry);
    #[cfg(feature = "pack-compose")]
    let _ = manifold_pack_compose::pack::register_all(&mut registry);
    #[cfg(feature = "pack-spectral")]
    let _ = manifold_pack_spectral::pack::register_all(&mut registry);
    #[cfg(feature = "pack-main")]
    let _ = manifold_pack_main::register_all(&mut registry);
    #[cfg(feature = "pack-sampler")]
    let _ = manifold_pack_sampler::pack::register_all(&mut registry);
    #[cfg(feature = "pack-looper")]
    let _ = manifold_pack_looper::pack::register_all(&mut registry);
    #[cfg(feature = "pack-tape")]
    let _ = manifold_pack_tape::register_all(&mut registry);
    registry
}

thread_local! {
    static REGISTRY: RefCell<NodeRegistry> = RefCell::new(initial_registry());
    static BUFFER: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
}

/// Register once on the thread that calls `manifold_prepare`. A custom prepared
/// Wasm engine should call this from its `manifold_register_custom_nodes` export.
pub fn register_custom_node_factory(factory: impl CustomNodeFactory) -> Result<(), GraphError> {
    REGISTRY.with_borrow_mut(|registry| registry.register(factory))
}

pub(crate) fn register_custom_node_factory_or_match(
    factory: impl CustomNodeFactory,
) -> Result<(), GraphError> {
    REGISTRY.with_borrow_mut(|registry| registry.register_or_match(factory))
}

/// Inspect the calling compiler's registered factories. Do not register inside the callback.
pub fn with_custom_registry<R>(inspect: impl FnOnce(&NodeRegistry) -> R) -> R {
    REGISTRY.with_borrow(inspect)
}

/// Reusable compiler-side byte storage, valid until the next request on this thread.
#[unsafe(no_mangle)]
pub extern "C" fn manifold_custom_buffer(len: usize) -> *mut u8 {
    ffi_guard(std::ptr::null_mut(), || {
        BUFFER.with_borrow_mut(|buffer| {
            buffer.resize(len, 0);
            buffer.as_mut_ptr()
        })
    })
}

fn manifest() -> String {
    with_custom_registry(|registry| registry.manifest_json().to_string())
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_custom_registry_manifest_len() -> usize {
    ffi_guard(0, || manifest().len())
}

/// Copy UTF-8 bytes without a terminator. Returns zero on insufficient capacity.
///
/// # Safety
/// A non-null `ptr` must be writable for `cap` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn manifold_custom_registry_manifest_copy(ptr: *mut u8, cap: usize) -> usize {
    ffi_guard(0, || {
        let json = manifest();
        if ptr.is_null() || cap < json.len() {
            return 0;
        }
        unsafe { ptr.copy_from_nonoverlapping(json.as_ptr(), json.len()) };
        json.len()
    })
}

/// Add a registered custom/external node to the active `manifold_graph_begin` builder.
/// Config is a JSON object. No borrowed bytes survive this call.
///
/// # Safety
/// Both non-null pointers must be readable for the corresponding byte lengths.
pub(crate) unsafe fn add_custom_node(
    id: u32,
    type_ptr: *const u8,
    type_len: usize,
    config_ptr: *const u8,
    config_len: usize,
) -> u32 {
    if type_ptr.is_null() || config_ptr.is_null() {
        return 0;
    }
    let type_bytes = unsafe { std::slice::from_raw_parts(type_ptr, type_len) };
    let config_bytes = unsafe { std::slice::from_raw_parts(config_ptr, config_len) };
    let (Ok(type_id), Ok(json)) = (
        std::str::from_utf8(type_bytes),
        std::str::from_utf8(config_bytes),
    ) else {
        return 0;
    };
    let Some(spec) = with_custom_registry(|r| r.get(type_id).map(|f| f.spec().clone())) else {
        return 0;
    };
    let Ok(value) = json.parse() else { return 0 };
    let Ok(config) = CustomNodeConfig::from_json(&value) else {
        return 0;
    };
    super::add_node(
        id,
        NodeKind::Custom {
            spec: spec.into(),
            config,
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        manifold_graph_begin, manifold_graph_edge, manifold_graph_node, manifold_output_ptr,
        manifold_prepare, manifold_process,
    };
    use manifold_core::custom_node::{
        CustomNode, CustomNodeSpec, CustomPortSpec, CustomProcessCtx,
    };

    struct Constant(f32);
    impl CustomNode for Constant {
        fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
            for channel in ctx.output_audio(0).unwrap() {
                channel.fill(self.0);
            }
        }
        fn set_parameter(&mut self, _: u32, _: f32) -> bool {
            false
        }
        fn parameter_target(&self, _: u32) -> Option<f32> {
            None
        }
    }

    struct Factory(CustomNodeSpec);
    impl CustomNodeFactory for Factory {
        fn spec(&self) -> &CustomNodeSpec {
            &self.0
        }
        fn prepare(
            &self,
            config: &CustomNodeConfig,
            _: f32,
            _: usize,
        ) -> Result<Box<dyn CustomNode>, GraphError> {
            Ok(Box::new(Constant(
                config
                    .get_f32("level")
                    .ok_or(GraphError::InvalidPreparation)?,
            )))
        }
    }

    #[test]
    fn discovered_factory_renders_uploaded_config() {
        let type_id = "test/constant";
        register_custom_node_factory(Factory(CustomNodeSpec {
            type_id: type_id.into(),
            display_name: "Niveau 🎵".into(),
            version: "1".into(),
            inputs: vec![],
            outputs: vec![CustomPortSpec::audio("out")],
            parameters: vec![],
        }))
        .unwrap();
        let len = manifold_custom_registry_manifest_len();
        let mut bytes = vec![0; len];
        unsafe {
            assert_eq!(
                manifold_custom_registry_manifest_copy(bytes.as_mut_ptr(), len - 1),
                0
            );
            assert_eq!(
                manifold_custom_registry_manifest_copy(bytes.as_mut_ptr(), len),
                len
            );
        }
        assert_eq!(
            String::from_utf8(bytes).unwrap(),
            with_custom_registry(|r| r.manifest_json().to_string())
        );

        let add = |name: &str, cfg: &str| unsafe {
            crate::external_abi::manifold_graph_custom_node(
                2,
                name.as_ptr(),
                name.len(),
                cfg.as_ptr(),
                cfg.len(),
            )
        };
        assert_eq!(manifold_graph_begin(3, 1), 1);
        assert_eq!(manifold_graph_node(1, 0, 0., 0.), 1);
        assert_eq!(add("test/missing", "{}"), 0);
        assert_eq!(add(type_id, r#"{"level":false}"#), 0);
        assert_eq!(add(type_id, r#"{"level":0.375}"#), 1);
        assert_eq!(manifold_graph_node(3, 7, 0., 0.), 1);
        assert_eq!(manifold_graph_edge(2, 3, 0), 1);
        assert_eq!(manifold_prepare(48000., 128), 1);
        assert_eq!(manifold_process(128), 1);
        let output = unsafe { std::slice::from_raw_parts(manifold_output_ptr(), 256) };
        assert!(output.iter().all(|&sample| sample == 0.375));
    }
}
