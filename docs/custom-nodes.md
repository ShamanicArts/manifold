# Custom DSP nodes

A **Device** is an authored graph with controls and a face. A **custom node**
is a Rust processor that any Device can use. Share the processor's metadata
with JS and link its factory into each engine that will run the graph. A
saved project contains the metadata and settings. It cannot install code.

## 1. Write an external Rust library

Start a library crate named `acme-clip` with a dependency on `manifold-core`.
Use the same Manifold revision for the node, host and Wasm dependencies so
they share the same Rust traits. This entire example goes in `src/lib.rs`.

```rust
use manifold_core::{custom_node::*, graph::GraphError};

struct Clip { drive: f32, scratch: [Vec<f32>; 2] }

impl CustomNode for Clip {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let n = ctx.frames();
        let Some(input) = ctx.input_audio(0) else { return };
        for (tmp, src) in self.scratch.iter_mut().zip(input) {
            tmp[..n].copy_from_slice(src);
        }
        if let Some(output) = ctx.output_audio(0) {
            for (dst, tmp) in output.into_iter().zip(&self.scratch) {
                for (out, x) in dst.iter_mut().zip(tmp) {
                    *out = (self.drive * x).tanh();
                }
            }
        }
    }
    fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if id != 0 || !value.is_finite() { return false }
        self.drive = value.clamp(0.5, 12.0);
        true
    }
    fn parameter_target(&self, id: u32) -> Option<f32> {
        (id == 0).then_some(self.drive)
    }
}

pub struct Factory(CustomNodeSpec);

pub fn factory() -> Factory {
    Factory(CustomNodeSpec {
        type_id: "acme/clip".into(), display_name: "Soft Clip".into(),
        version: "0.1.0".into(),
        inputs: vec![CustomPortSpec::audio("audio")],
        outputs: vec![CustomPortSpec::audio("out")],
        parameters: vec![CustomParamSpec::float(0, "drive", "Drive", 0.5, 12.0, 2.0, "x")],
    })
}

impl CustomNodeFactory for Factory {
    fn spec(&self) -> &CustomNodeSpec { &self.0 }
    fn prepare(&self, config: &CustomNodeConfig, _: f32, frames: usize)
        -> Result<Box<dyn CustomNode>, GraphError>
    {
        let drive = config.get_f32("drive").unwrap_or(self.0.parameters[0].default);
        if !(0.5..=12.0).contains(&drive) { return Err(GraphError::InvalidPreparation) }
        Ok(Box::new(Clip { drive, scratch: std::array::from_fn(|_| vec![0.0; frames]) }))
    }
}

```

The factory owns allocation. The scratch planes let the processor finish
reading the input before borrowing the output mutably. Process only the
current frame count. Keep processing, resets, event handlers, parameter
updates and readback free of allocations, locks, logging and I/O. A reset
clears processing history while preserving accepted parameter targets.

## 2. Register native and plug-in hosts

On the control thread, build one registry before opening the project.
This example uses the project bytes exported in section 4.

```rust
use manifold_core::custom_node::NodeRegistry;
use manifold_native::project::NativeProject;
use std::sync::Arc;

let mut registry = NodeRegistry::new();
registry.register(acme_clip::factory()).unwrap();
std::fs::write("nodes.json", registry.manifest_json().to_string()).unwrap();
let registry = Arc::new(registry);
let project = NativeProject::parse_with_registry(&project_bytes, &registry).unwrap();
let processor = project.prepare(48_000.0, 2048).unwrap();
```

For a hand-built Rust graph, use `NodeKind::Custom` with an `Arc` of the
factory spec and a `CustomNodeConfig`. Call
`graph.compile_with_registry(rate, max_frames, patchable, layout.as_ref(), &registry)`.
Ordinary compilation has an empty registry.

For CLAP and VST3, link the factory into each product binary. In that
binary's startup code, before the first graph host or controller reads the
default registry, install it once with
`manifold_plugin_host::install_node_registry(Arc::clone(&registry))`.
Check the returned boolean. A false result means a registry was already
installed or read. Hosts that manage independent registries can use
`manifold_plugin_host::GraphHost::new_with_registry` instead. Use the same
factory set for project parsing, preparation and state recall. A stock
plug-in binary cannot execute an external crate it never linked.

## 3. Build a prepared Wasm engine

Create another crate, `my-engine`. Its manifest needs a `cdylib` target and
the prepared feature. Adjust these relative paths to your checkout.

```toml
[lib]
crate-type = ["cdylib"]

[dependencies]
acme-clip = { path = "../acme-clip" }
manifold-core = { path = "../manifold/crates/manifold-core" }
manifold-web = { path = "../manifold/crates/manifold-web", features = ["prepared-worklet"] }
```

Export this hook in the engine's `src/lib.rs`. The compiler Worker calls
it once after initializing its own TLS and stack. Return 1 on success.

```rust
#[unsafe(no_mangle)]
pub extern "C" fn manifold_register_custom_nodes() -> u32 {
    u32::from(manifold_web::register_custom_node_factory(acme_clip::factory()).is_ok())
}
```

The registry belongs to the preparing thread. Rust callers can inspect it
with `manifold_web::with_custom_registry(|r| r.manifest_json())`. The
AudioWorklet receives the prepared instances through the existing handle.

Build from the engine directory using nightly with `rust-src` and the same
shared-memory flags as [the prepared build](../scripts/build-prepared-wasm.sh).

```sh
rustup component add rust-src --toolchain nightly
export RUSTFLAGS='-C target-feature=+atomics,+bulk-memory,+mutable-globals -C link-arg=--shared-memory -C link-arg=--import-memory -C link-arg=--export-memory -C link-arg=--initial-memory=16777216 -C link-arg=--max-memory=536870912 -C link-arg=--export=__wasm_init_tls -C link-arg=--export=__tls_size -C link-arg=--export=__tls_align -C link-arg=--export=__stack_pointer'
cargo +nightly build -Z build-std=std,panic_abort --release --target wasm32-unknown-unknown
```

Serve `target/wasm32-unknown-unknown/release/my_engine.wasm` from the site.
The page needs cross-origin isolation for shared memory (COOP
`same-origin` and COEP `require-corp`). Pass the URL as `preparedWasmUrl`.

## 4. Author the Device in JS or TypeScript

Generate the spec from `factory().spec().to_json()` or use the corresponding
entry of `nodes.json`. Here is the full v1 spec as a literal so TypeScript
can infer the port and parameter names.

```js
import { createEffect, defineCustomNode } from '@shamanicarts/manifold';
import { BrowserDeviceHost } from '@shamanicarts/manifold/browser';

const clip = defineCustomNode({
  schemaVersion: 1, typeId: 'acme/clip', displayName: 'Soft Clip', version: '0.1.0',
  inputs: [{ name: 'audio', signal: 'audio' }],
  outputs: [{ name: 'out', signal: 'audio' }],
  parameters: [{ id: 0, name: 'drive', label: 'Drive', unit: 'x',
    min: 0.5, max: 12, default: 2, discrete: false }],
});
const fx = createEffect({ id: 'warm', name: 'Warm' });
const sat = fx.add('sat', clip).configure({ drive: 2.8 });
fx.connect(fx.inputs.audio, sat.inputs.audio);
fx.connect(sat.outputs.out, fx.outputs.audio);
const drive = fx.control('drive', sat.parameters.drive);
fx.present((ui, live) => {
  ui.label(live.value(drive).toFixed(2) + 'x');
  ui.control(drive);
});

const projectJson = fx.toProjectJson();
// In a user gesture, with an AudioContext and a stereo source:
const host = new BrowserDeviceHost(context, { preparedWasmUrl: '/my_engine.wasm' });
await host.prepare(fx);
host.connectInput('audio', source);
host.connectOutput('audio', context.destination);
await host.setControl(drive, 3);
```

`defineCustomNode(spec)` and `registerCustomNode(spec)` return the same
immutable definition. Use `registerCustomManifest(JSON.parse(text))` for
a registry export shaped like `{ schemaVersion: 1, nodes: [spec, ...] }`.
Look up definitions with `getCustomNode(typeId)` or `listCustomNodes()`.
Registering identical metadata is safe. Conflicting definitions for one
type ID are rejected. Use stable namespaced IDs, unique port names per
direction and stable unsigned 32-bit parameter IDs. Signal kinds are
`audio`, `control` and `midi`. Modulation inputs follow the declared
signal inputs in parameter order. A name collision uses `parameter:<id>`
for the modulation input.

`fx.toProjectJson()` serializes the portable graph. Keep the Device source
for the presentation callback. Each custom entry in `signal.nodes` has
`id`, `type`, `config` and `customSpec`. Use `fx.add('sat', clip,
{ config: { warmth: 0.65 } })` for numeric constructor settings understood
by your factory. Device `configure` adds named initial parameter values to
that config. The graph carries accepted targets separately in
`signal.initialParameters` as `{ nodeId, id, value }`. Controls expose stable
paths through `endpoints` and host bindings. Live changes use the parameter
IDs and leave constructor settings intact.

### Prepared ABI and discovery

The compiler reads the registry after the optional hook and sends the
manifest to the host during initialization. Definitions are available
there after preparation. To author before the first host loads, use the
exported metadata as above. A missing factory or mismatched spec fails
preparation. Built-in graphs still work with engines lacking the custom
exports. The engine and prepared versions remain 5 and 4.

| Export | Compiler-side contract |
| --- | --- |
| `manifold_custom_registry_manifest_len()` | UTF-8 byte length of `NodeRegistry::manifest_json()`. |
| `manifold_custom_buffer(len)` | Reusable upload or download storage until the next request on this thread. |
| `manifold_custom_registry_manifest_copy(ptr, cap)` | Bytes copied without a terminator, or zero for insufficient space. |
| `manifold_prepared_add_custom_node(0, id, type_ptr, type_len, config_ptr, config_len)` | Append to the current `manifold_graph_begin` builder. Pass a UTF-8 type ID and UTF-8 JSON config object. Returns 1 on success. |

## 5. Package manifests for the two registries

These v1 **packaging conventions** describe dependencies for distributors.
The current runtime accepts the spec and registry export above. It does
not search a package index or load binaries from these files.

### JS/TS Device registry · `manifold-device.json`

```json
{
  "schemaVersion": 1,
  "id": "acme/warm",
  "version": "1.0.0",
  "displayName": "Warm",
  "entry": "./warm.js",
  "customNodes": [{ "typeId": "acme/clip", "version": "0.1.0" }]
}
```

Key each Device by `id` and `version`. The relative ES module `entry`
default-exports the Device. Compile TypeScript before distribution. List
required node type IDs and exact versions in `customNodes`, using an empty
array for built-in-only Devices. Distributors can match those dependencies
against the target engine's registry export before loading the Device.

### Rust custom node registry · `manifold-node.json`

```json
{
  "schemaVersion": 1,
  "typeId": "acme/clip",
  "version": "0.1.0",
  "spec": "./spec.json",
  "rust": { "crate": "acme-clip", "factory": "acme_clip::factory" },
  "wasmModule": null
}
```

Key each node by `typeId` and `version`. Both must match the referenced
`CustomNodeSpec::to_json()` document. The Rust crate and factory path
identify a build-time dependency. The same factory can be linked into
native products and a prepared browser engine.

`wasmModule` is reserved for Phase 2. Omit it or use `null` today.
A future descriptor could contain a module path, ABI version and integrity
digest. A future host adapter would instantiate that module during
preparation and implement `CustomNode` for the prepared instance. Standalone
dynamic Wasm loading and its ABI are unimplemented. The prepared engine
built in section 3 is a complete host binary.
