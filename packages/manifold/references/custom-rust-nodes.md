# Custom Rust DSP Nodes Reference

External Rust DSP nodes compile with **stable Rust** to standalone dynamic `.wasm` modules (`manifold-node-v1`) that load directly into stock `manifold.wasm` in browsers (plain HTTP & iframes), Node (`manifold render --module`), and native CLAP/VST3/Rust hosts — **no rebuilding `manifold.wasm`, no Rust nightly, no COOP/COEP required.**

---

## 1. Rust Contract (`manifold-node` / `manifold_core::custom_node`)

Depend ONLY on the lightweight **`manifold-node`** crate (not the full `manifold-core` runtime) for fast builds and small `.wasm` modules (`manifold-core` re-exports all the same types for native hosts):

```toml
[lib]
crate-type = ["cdylib", "rlib"]

[dependencies]
manifold-node = "0.2" # from crates.io (or `{ path = "../manifold/crates/manifold-node" }` in a local checkout)
```

### Imports & Limits
```rust
use manifold_node::{
    CustomNode, CustomNodeConfig, CustomNodeFactory, CustomNodeSpec,
    CustomParamSpec, CustomPortSpec, CustomProcessCtx, EventKind,
    GraphError, NodeRegistry,
};
// (Equivalent when using manifold-core: manifold_core::custom_node::*, manifold_core::events::EventKind, manifold_core::graph::GraphError)
```

- **Hard limits** (violations return `GraphError::InvalidPreparation`): `MAX_CUSTOM_PORTS = 16`, `MAX_CUSTOM_PARAMETERS = 64`, `MAX_CUSTOM_CONFIG_ENTRIES = 32`.
- **Naming rules:** `type_id` is namespaced ASCII (`vendor/node-name`, e.g. `"acme/clip"`); port and parameter names match `[A-Za-z0-9_-]+` (max 64 chars) and must be unique per direction/node.
- **Port indexing & JS modulation ports:**
  - `ctx.input_count()` and `ctx.input_audio(port)` / `ctx.input_control(port)` index **declared signal ports only** (`0..inputs.len()`). Parameter-modulation connections never shift signal port indices.
  - In JS `defineCustomNode(spec)`, parameter-modulation inputs appear on `node.inputs.<paramName>` (e.g. `sat.inputs.drive`), falling back to `node.inputs['parameter:<id>']` only if a parameter name collides with a signal port name.
- **Unconnected declared inputs** are passed as **zero-filled silence slices**, not `None` (`None` only occurs if `port >= input_count` or the signal kind doesn't match).
- **Borrow rule in `process`:** `ctx.output_audio(&mut self, ...)` borrows `ctx` mutably. Always read `ctx.frames()`, `ctx.input_audio(...)`, and `ctx.input_control(...)` **before** calling `ctx.output_audio(...)` (their returned slices carry `'a` and stay live while writing outputs, or copy into pre-allocated scratch buffers).
- **Real-time rules:** allocate all scratch buffers inside `CustomNodeFactory::prepare(...)`. Keep `process`, `set_parameter`, `parameter_target`, `send_event`, `meter`, `reset`, and `transfer_state_from` completely lock-free and allocation-free. `reset()` must clear filter/delay/DC state while **preserving** accepted parameter targets. For example, a processing reset on `manifold/tape-deck` rewinds the loaded reel, clears flywheel and capture history, and cancels scrubbing and uncommitted takes. It keeps the reel, shuffle matrix, playback selection (playing or paused), routing and controls.

### Trait & Context Signatures
```rust
pub trait CustomNode: Send + Sync + 'static {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>);
    /// Return `true` if accepted; return `false` for NaN/Inf/out-of-range/unknown id (leaving old target intact).
    fn set_parameter(&mut self, id: u32, value: f32) -> bool;
    fn parameter_target(&self, id: u32) -> Option<f32>;

    // Optional overrides (defaulted):
    fn send_event(&mut self, _event: EventKind) {}
    fn meter(&self, _band: usize) -> Option<f32> { None }
    fn reset(&mut self) {}
    /// Typed resource upload between process blocks (never from `process`; may allocate).
    /// `kind` is a `manifold_node::resource` constant, e.g. `STEREO_PCM`
    /// (`data` = interleaved `[l0, r0, l1, r1, ...]`, `meta[0]` = source rate).
    fn receive_resource(&mut self, _slot: u32, _kind: u32, _meta: &[f32], _data: &[f32]) -> bool { false }
    /// Bounded node-defined command between process blocks (arm, clear, seek, ...).
    fn apply_command(&mut self, _opcode: u32, _args: &[f32]) -> bool { false }
    /// Off-callback typed resource readback (e.g., captured PCM or loaded sample frames).
    /// Empty `meta_out` & `data_out` act as a size probe returning `Some((total_meta, total_data))`.
    fn export_resource(&self, _slot: u32, _kind: u32, _offset: u32, _meta_out: &mut [f32], _data_out: &mut [f32]) -> Option<(usize, usize)> { None }
    /// Audio-thread safe, zero-allocation state handoff during atomic live-graph hot-swaps.
    fn transfer_state_from(&mut self, _previous: &mut dyn CustomNode, _meta: &[f32]) -> bool { false }
    /// Off-callback sharing of an owned immutable resource buffer (e.g. decoded PCM) with another node.
    fn share_resource_with(&self, _target: &mut dyn CustomNode) -> bool { false }
    fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> { None }
}

pub trait CustomNodeFactory: Send + Sync + 'static {
    fn spec(&self) -> &CustomNodeSpec;
    fn prepare(
        &self,
        config: &CustomNodeConfig,
        sample_rate: f32,
        max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError>;
    /// Return `true` for capture/recording roots that must stay active even when disconnected downstream.
    fn always_active(&self) -> bool { false }
    /// Declare portable asset / state capabilities (e.g. `accepts_pcm_asset: true`, `partial_target_slots: 1`,
    /// `capture_ring`, `loop_layer`, `transfers_state`, `transfers_live_state`, `supports_sample_sharing`)
    /// so hosts admit portable assets and hot-swap continuity for third-party nodes on equal footing with packs.
    fn capabilities(&self) -> NodeCapabilities { NodeCapabilities::default() }
}
```

Key `CustomProcessCtx<'a>` methods:
- `ctx.frames() -> usize`, `ctx.sample_rate() -> f32`
- `ctx.input_audio(port: usize) -> Option<[&'a [f32]; 2]>` (stereo planar `[left, right]`)
- `ctx.input_control(port: usize) -> Option<&'a [f32]>` (mono sample-rate CV slice)
- `ctx.input_partials(port: usize) -> Option<&'a [f32]>` (block-rate `PARTIALS_BLOCK_FLOATS = 131` additive partial frame)
- `ctx.output_audio(port: usize) -> Option<[&mut [f32]; 2]>`
- `ctx.output_control(port: usize) -> Option<&mut [f32]>`
- `ctx.output_partials(port: usize) -> Option<&mut [f32]>`
- `ctx.input_count() / output_count() / input_signal(port) / output_signal(port)`

Stateful nodes (samplers, loopers, tables) exchange data strictly through the generic resource/command port — never custom Wasm exports. From JS call `uploadNodeResource(engine, nodeId, { slot, kind: NODE_RESOURCE.STEREO_PCM, meta, data })`, `exportNodeResource(engine, nodeId, { slot, kind, offset, metaCap, dataCap })`, and `sendNodeCommand(engine, nodeId, opcode, args)` from `@shamanicarts/manifold/wasm-bridge`, or attach portable assets directly on the Device processor with `node.sample(pcm, { rate })` / `node.partials(set)`. Declare `capabilities()` on your `CustomNodeFactory` (e.g. `accepts_pcm_asset: true`) so native hosts (`NativeProject`) and CLAP/VST3 admit portable assets for your custom node identically to official packs (`manifold-sampler`, `manifold-looper`, `manifold-spectral`, `manifold-tape`, `manifold-main`, `manifold-fx`).

The optional `manifold/tape-deck` pack uses a zero-based track slot, planar stereo PCM at the engine rate and `meta: [sampleRate, bars, gain]`. Send command 3 with `[bpm, 1]` to finish loading and start playback. Meter 4 reports transport velocity including wow. Acceleration, braking and scrubbing preserve the original 48 kHz inertia in elapsed time across 8–192 kHz. At other rates, renders during speed changes can differ from earlier builds.

Key spec & config constructors:
- `CustomPortSpec::audio("audio")` · `CustomPortSpec::control("cv")` · `CustomPortSpec::midi("midi")` · `CustomPortSpec::partials("partials")`
- `CustomParamSpec::float(id, name, label, min, max, default, unit)` — argument order: `label` 3rd, `default` before `unit`; set `discrete: true` if discrete.
- `CustomNodeConfig::new().with("drive", 4.0)` — builder for constructor config & direct unit tests (`config.get_f32("drive")`, `config.get("drive")`).
- `spec.to_json() -> serde_json::Value` and `registry.manifest_json() -> serde_json::Value`.

### Complete Minimal External Node (`src/lib.rs`)
```rust
use manifold_node::{
    CustomNode, CustomNodeConfig, CustomNodeFactory, CustomNodeSpec,
    CustomParamSpec, CustomPortSpec, CustomProcessCtx, GraphError, NodeRegistry,
};

pub const DRIVE: u32 = 0;

struct Clip {
    drive: f32,
    peak: f32,
    scratch: [Vec<f32>; 2],
}

impl CustomNode for Clip {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        // Read frames and inputs BEFORE taking &mut output slices from ctx:
        let n = ctx.frames().min(self.scratch[0].len());
        let Some([in_l, in_r]) = ctx.input_audio(0) else { return };
        let cv = ctx.input_control(1); // port 1 = "cv" (silence slice if unconnected)
        let Some([out_l, out_r]) = ctx.output_audio(0) else { return };
        let mut peak = 0.0f32;
        for i in 0..n {
            let d = (self.drive + cv.map_or(0.0, |c| c[i])).clamp(0.5, 12.0);
            out_l[i] = (in_l[i] * d).tanh();
            out_r[i] = (in_r[i] * d).tanh();
            peak = peak.max(out_l[i].abs()).max(out_r[i].abs());
        }
        self.peak = peak;
    }
    fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if id != DRIVE || !value.is_finite() || !(0.5..=12.0).contains(&value) { return false; }
        self.drive = value;
        true
    }
    fn parameter_target(&self, id: u32) -> Option<f32> { (id == DRIVE).then_some(self.drive) }
    fn meter(&self, band: usize) -> Option<f32> { (band == 0).then_some(self.peak) }
    fn reset(&mut self) { self.peak = 0.0; }
}

pub struct Factory(CustomNodeSpec);

pub fn factory() -> Factory {
    Factory(CustomNodeSpec {
        type_id: "acme/clip".into(),
        display_name: "Soft Clip".into(),
        version: "0.1.0".into(),
        inputs: vec![CustomPortSpec::audio("audio"), CustomPortSpec::control("cv")],
        outputs: vec![CustomPortSpec::audio("out")],
        parameters: vec![CustomParamSpec::float(DRIVE, "drive", "Drive", 0.5, 12.0, 2.0, "x")],
    })
}

pub fn register(registry: &mut NodeRegistry) -> Result<(), GraphError> {
    registry.register(factory())
}

impl CustomNodeFactory for Factory {
    fn spec(&self) -> &CustomNodeSpec { &self.0 }
    fn prepare(&self, config: &CustomNodeConfig, sr: f32, max_frames: usize)
        -> Result<Box<dyn CustomNode>, GraphError>
    {
        if !sr.is_finite() || sr <= 0.0 { return Err(GraphError::InvalidPreparation); }
        let drive = config.get_f32("drive").unwrap_or(self.0.parameters[0].default);
        if !(0.5..=12.0).contains(&drive) { return Err(GraphError::InvalidPreparation); }
        Ok(Box::new(Clip {
            drive,
            peak: 0.0,
            scratch: [vec![0.0; max_frames], vec![0.0; max_frames]],
        }))
    }
}

// Export as a dynamically loadable `manifold-node-v1` Wasm module (gated to wasm32 automatically,
// so native static linking never collides across multiple crates/packs):
manifold_node::export_node_module!(factory);
```

### Emit `spec.json` & Compile Standalone `.wasm` (Stable Rust)
```rust
// examples/emit_spec.rs — remember to import CustomNodeFactory for .spec()
use manifold_node::CustomNodeFactory;
fn main() {
    std::fs::write("spec.json", serde_json::to_string_pretty(&acme_clip::factory().spec().to_json()).unwrap()).unwrap();
}
```
```bash
# 1. Emit spec.json (run before `manifold inspect effect.js`)
cargo run --example emit_spec

# 2. Build standalone dynamic .wasm module with STABLE Rust (no nightly, no COOP/COEP!)
cargo build --release --target wasm32-unknown-unknown --lib
# Output: target/wasm32-unknown-unknown/release/acme_clip.wasm
```

---

## 2. JavaScript / TypeScript Device Authoring & Dynamic Wasm Loading

```js
import { readFileSync } from 'node:fs';
import { createEffect, defineCustomNode, lfo } from '@shamanicarts/manifold';

const spec = JSON.parse(readFileSync(new URL('./spec.json', import.meta.url), 'utf8'));
const clip = defineCustomNode(spec);

const fx = createEffect({ id: 'warm', name: 'Warm' });
const sat = fx.add('sat', clip).configure({ drive: 2.8 });
const mod = fx.add('lfo', lfo).configure({ waveform: 0, rate: 1.5 });

fx.connect(fx.inputs.audio, sat.inputs.audio);
fx.connect(mod.outputs.out, sat.inputs.cv);
fx.connect(sat.outputs.out, fx.outputs.audio);

export const drive = fx.control('drive', sat.parameters.drive);
fx.present((ui) => ui.control(drive));

export default fx;
```

### Headless CLI Render & Browser Hosting (Zero Runtime Rebuild)
```bash
# Validate topology & control ranges:
manifold inspect effect.js

# Render real audio headlessly through stock manifold.wasm + your dynamic .wasm module:
manifold render effect.js --module ./acme_clip.wasm --input sine --compare drive=1:10
```

In the browser (plain HTTP, iframes, or Studio — no COOP/COEP needed):
```js
import { startEffect } from '@shamanicarts/manifold/browser';
const player = await startEffect(fx, { input: source, modules: ['./acme_clip.wasm'] });
```

---

## 3. Native Host & End-to-End Rust Testing (`manifold_native`)

**Critical gotchas:**
1. Any JS `createEffect` / `createInstrument` project declares named `signal.io` buses — always use **`process_io(&inputs, &mut outputs, frames, &[] as &[TimedEvent])`** or **`process_io_planar`** (not `process(AudioBlock)`).
2. `project.endpoint(...)` and `project.instance(...)` **borrow `project`**. Copy `(u64::from(ep.node), ep.id)` into owned local values **before** `project.prepare(...)` consumes `project` and returns `manifold_native::NativeProcessor`.
3. `NativeProcessor::set_parameter` pre-validates against descriptor ranges before reaching your node. To unit-test your node's own `set_parameter` / `parameter_target` / `reset` validation directly, construct the node via `factory().prepare(&CustomNodeConfig::new().with("drive", 4.0), 48_000.0, 256)`.
4. To inspect host-level parameter targets on a prepared `NativeProcessor`, use `proc.host_parameters()` (`HostParameter { id, node, local_id, min, max, discrete, initial }`) index-aligned with `proc.current_parameter_values()`.

```rust
use std::sync::Arc;
use manifold_core::custom_node::NodeRegistry;
use manifold_core::events::TimedEvent;
use manifold_core::io::{InputBus, OutputBus};
use manifold_native::NativeProcessor;
use manifold_native::project::NativeProject;

let mut registry = NodeRegistry::new();
acme_clip::register(&mut registry).unwrap();
let registry = Arc::new(registry);

let bytes = std::fs::read("project.json").unwrap();
let project = NativeProject::parse_with_registry(&bytes, &registry).unwrap();

// Copy owned IDs before consuming project in prepare():
let (drive_node, drive_id) = {
    let ep = project.endpoint("/drive").unwrap();
    (u64::from(ep.node), ep.id)
};
let sat_node_id = u64::from(project.instance("/device/warm/processors/sat").unwrap().node);

let mut proc: NativeProcessor = project.prepare(48_000.0, 256).unwrap();

let in_l = vec![0.25f32; 256];
let in_r = vec![0.25f32; 256];
let mut out_l = vec![0.0f32; 256];
let mut out_r = vec![0.0f32; 256];
let in_channels: [&[f32]; 2] = [&in_l, &in_r];
let mut out_channels: [&mut [f32]; 2] = [&mut out_l, &mut out_r];
let inputs = [InputBus { channels: &in_channels }];
let mut outputs = [OutputBus { channels: &mut out_channels }];
let no_events: &[TimedEvent] = &[];

proc.process_io(&inputs, &mut outputs, 256, no_events).unwrap();

assert!(proc.set_parameter(drive_node, drive_id, 6.0));
let peak = proc.node_meter(sat_node_id, 0);
proc.reset_processing();
```

For **CLAP / VST3 binaries**, link your node crate into the plug-in binary and call `manifold_plugin_host::install_node_registry(Arc::clone(&registry))` once at startup before any host reads the default registry.
