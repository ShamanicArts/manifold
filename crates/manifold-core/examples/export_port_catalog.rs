//! Generate the browser's static port/type-code catalog from the Rust graph contract.
//! Run scripts/update-port-catalog.sh after changing a supported node's ports.

use std::collections::BTreeMap;

use manifold_core::custom_node::{NodeRegistry, decimal_f64};
use manifold_core::node_catalog::{WORKSPACE_TYPES, constructor_fields};
use manifold_core::parameter_catalog::workspace_parameters;
use serde_json::{Value, json};

/// Every official pack, so pack-served catalog types resolve to the same
/// `NodeKind::Custom` a native host or the browser prepares.
fn official_registry() -> NodeRegistry {
    let mut registry = NodeRegistry::new();
    manifold_pack_fx::pack::register_all(&mut registry).expect("fx pack");
    manifold_pack_synth::pack::register_all(&mut registry).expect("synth pack");
    manifold_pack_spatial::pack::register_all(&mut registry).expect("spatial pack");
    manifold_pack_daw::pack::register_all(&mut registry).expect("daw pack");
    manifold_pack_compose::pack::register_all(&mut registry).expect("compose pack");
    manifold_pack_spectral::pack::register_all(&mut registry).expect("spectral pack");
    manifold_pack_sampler::pack::register_all(&mut registry).expect("sampler pack");
    manifold_pack_looper::pack::register_all(&mut registry).expect("looper pack");
    manifold_pack_main::register_all(&mut registry).expect("main pack");
    manifold_pack_neural::pack::register_all(&mut registry).expect("neural pack");
    registry
}

fn main() {
    let registry = official_registry();
    let catalog: BTreeMap<_, Value> = WORKSPACE_TYPES
        .into_iter()
        .map(|entry| {
            let manifold_core::node_catalog::WorkspaceType {
                id,
                code,
                a,
                b,
                arg_count,
            } = entry;
            let kind = entry
                .node_kind(a as f32, b as f32, &registry)
                .expect("catalog type code or official pack node");
            assert_eq!(
                kind.workspace_type_id(),
                Some(id),
                "catalog type code {code} has wrong kind"
            );
            let inputs: Vec<_> = (0..kind.input_port_count())
                .map(|port| {
                    let mut entry = json!({
                        "name": kind.input_port_name(port).unwrap(),
                        "signal": kind.input_port_signal(port).unwrap().name(),
                    });
                    // Parameter ports modulate a catalogued parameter at block
                    // rate; authors address them by the parameter's name.
                    if let Some(id) = kind.parameter_port(port) {
                        entry["parameter"] = json!(id);
                    }
                    entry
                })
                .collect();
            let outputs: Vec<_> = (0..kind.output_port_count())
                .map(|port| {
                    json!({
                        "name": kind.output_port_label(port).unwrap(),
                        "signal": kind.output_port_signal(port).unwrap().name(),
                    })
                })
                .collect();
            let parameters: Vec<_> = match &kind {
                manifold_core::graph::NodeKind::Custom { spec, .. } => spec
                    .parameters
                    .iter()
                    .map(|param| {
                        json!({
                            "id": param.id,
                            "min": decimal_f64(param.min),
                            "max": decimal_f64(param.max),
                            "default": decimal_f64(param.default),
                            "discrete": param.discrete,
                        })
                    })
                    .collect(),
                _ => workspace_parameters(id)
                    .iter()
                    .map(|spec| {
                        json!({
                            "id": spec.id, "min": spec.min, "max": spec.max,
                            "default": spec.default, "discrete": spec.discrete,
                        })
                    })
                    .collect(),
            };
            let capabilities = match &kind {
                manifold_core::graph::NodeKind::Custom { spec, .. } => registry
                    .get(&spec.type_id)
                    .map(|factory| factory.capabilities())
                    .filter(|caps| !caps.is_none())
                    .map(|caps| caps.to_json()),
                _ => None,
            };
            let args = match arg_count {
                0 => json!({}),
                1 => json!({ "a": a }),
                2 => json!({ "a": a, "b": b }),
                _ => unreachable!(),
            };
            let configuration: BTreeMap<_, _> = constructor_fields(id).iter().map(|field| {
                let mut value = json!({"argument": (["a", "b"][field.argument]), "min": field.min,
                    "default": ([a,b][field.argument])});
                if let Some(max) = field.max { value["max"] = json!(max); }
                (field.name, value)
            }).collect();
            let mut record = json!({
                "code": code,
                "args": args,
                "inputs": inputs,
                "outputs": outputs,
                "parameters": parameters,
                "configuration": configuration,
            });
            if let Some(caps) = capabilities {
                record["capabilities"] = caps;
            }
            (id, record)
        })
        .collect();
    println!("// @ts-self-types=\"./catalog.generated.d.ts\"");
    println!("// Generated from manifold-core graph metadata. Run scripts/update-port-catalog.sh.");
    println!(
        "export const PORT_CATALOG = {};",
        serde_json::to_string_pretty(&catalog).unwrap()
    );
}
