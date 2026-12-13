# Custom Rust DSP Nodes Reference

Users can author external Rust DSP nodes without editing Manifold core, verify them natively through `NativeProject::parse_with_registry`, link them into native CLAP/VST3 plug-ins, or compile a custom prepared Wasm engine, and wire them directly inside JS/TS `Device` declarations.

> **Important:** `defineCustomNode(spec)` registers **metadata only** on the JS side so `Device` authoring and `npx manifold inspect effect.js` work cleanly. The stock `npx manifold render` Wasm runtime only executes built-in nodes — verify custom Rust DSP audio in Rust via `NativeProject::parse_with_registry` (`cargo test`) or via a custom prepared Wasm build (`preparedWasmUrl`).

---

## 1. Rust Contract (`manifold_core::custom_node`)

### Imports & Limits
```rust
use manifold_core::custom_node::{
    CustomNode, CustomNodeConfig, CustomNodeFactory, CustomNodeSpec,
    CustomParamSpec, CustomPortSpec, CustomProcessCtx, NodeRegistry,
};
use manifold_core::events::EventKind;
use manifold_core::graph::GraphError; // lives in manifold_core::graph, not custom_node
```

- **Hard limits** (violations return `GraphError::InvalidPreparation`): `MAX_CUSTOM_PORTS = 8`, `MAX_CUSTOM_PARAMETERS = 64`, `MAX_CUSTOM_CONFIG_ENTRIES = 32`.
- **Naming rules:** `type_id` is namespaced ASCII (`vendor/node-name`, e.g. `"acme/clip"`); port and parameter names match `[A-Za-z0-9_-]+` (max 64 chars) and must be unique per direction/node.
- **Port indexing:** signal inputs are indexed in declaration order (`0..inputs.len()`). Parameter-modulation inputs are appended automatically after signal inputs (`inputs.len() + param_index`, named `parameter:<id>` in JS).
- **Unconnected declared inputs** are passed as **zero-filled silence slices**, not `None` (`None` only occurs if `port >= input_count` or the signal kind doesn't match).
- **Real-time rules:** allocate all scratch buffers inside `CustomNodeFactory::prepare(...)`. Keep `process`, `set_parameter`, `parameter_target`, `send_event`, `meter`, and `reset` completely lock-free and allocation-free. `reset()` must clear filter/delay/DC state while **preserving** accepted parameter targets.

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
}

pub trait CustomNodeFactory: Send + Sync + 'static {
    fn spec(&self) -> &CustomNodeSpec;
    fn prepare(
        &self,
        config: &CustomNodeConfig,
        sample_rate: f32,
        max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError>;
}
```

Key `CustomProcessCtx<'a>` methods:
- `ctx.frames() -> usize`, `ctx.sample_rate() -> f32`
- `ctx.input_audio(port: usize) -> Option<[&'a [f32]; 2]>` (stereo planar `[left, right]`)
- `ctx.input_control(port: usize) -> Option<&'a [f32]>` (mono sample-rate CV slice)
- `ctx.output_audio(port: usize) -> Option<[&mut [f32]; 2]>`
- `ctx.output_control(port: usize) -> Option<&mut [f32]>`
- `ctx.input_count() / output_count() / input_signal(port) / output_signal(port)`

Key spec constructors:
- `CustomPortSpec::audio("audio")` · `CustomPortSpec::control("cv")` · `CustomPortSpec::midi("midi")`
- `CustomParamSpec::float(id, name, label, min, max, default, unit)` — note argument order (`label` 3rd, `default` before `unit`; set `discrete: true` via struct literal if discrete)
- `spec.to_json() -> serde_json::Value` (add `serde_json = "1"` in `Cargo.toml` to serialize `spec.json`)
- `registry.manifest_json() -> serde_json::Value` (multi-node bundle `{ schemaVersion: 1, nodes: [...] }`)

### Complete Minimal External Node (`src/lib.rs`)
```rust
use manifold_core::custom_node::*;
use manifold_core::graph::GraphError;

pub const DRIVE: u32 = 0;

struct Clip {
    drive: f32,
    peak: f32,
    scratch: [Vec<f32>; 2],
}

impl CustomNode for Clip {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let n = ctx.frames().min(self.scratch[0].len());
        let Some([in_l, in_r]) = ctx.input_audio(0) else { return };
        let cv = ctx.input_control(1); // port 1 = "cv" (silence slice if unconnected)
        self.scratch[0][..n].copy_from_slice(&in_l[..n]);
        self.scratch[1][..n].copy_from_slice(&in_r[..n]);
        let Some([out_l, out_r]) = ctx.output_audio(0) else { return };
        let mut peak = 0.0f32;
        for i in 0..n {
            let d = (self.drive + cv.map_or(0.0, |c| c[i])).clamp(0.5, 12.0);
            out_l[i] = (self.scratch[0][i] * d).tanh();
            out_r[i] = (self.scratch[1][i] * d).tanh();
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
```

---

## 2. JavaScript / TypeScript Device Authoring

Load the exact JSON emitted by `factory().spec().to_json()` (single source of truth):

```js
import { readFileSync } from 'node:fs';
import { createEffect, defineCustomNode, lfo } from '@shamanicarts/manifold';

const spec = JSON.parse(readFileSync(new URL('./spec.json', import.meta.url), 'utf8'));
const clip = defineCustomNode(spec); // or registerCustomManifest(manifestJson) + getCustomNode('acme/clip')

const fx = createEffect({ id: 'warm', name: 'Warm' });
const sat = fx.add('sat', clip).configure({ drive: 2.8 });
const mod = fx.add('lfo', lfo).configure({ waveform: 0, rate: 1.5 });

fx.connect(fx.inputs.audio, sat.inputs.audio);
fx.connect(mod.outputs.out, sat.inputs.cv);
fx.connect(sat.outputs.out, fx.outputs.audio);

// Controls inherit label, min, max, default, and unit from spec.json automatically:
export const drive = fx.control('drive', sat.parameters.drive);
fx.present((ui) => ui.control(drive));

export default fx;
// Serialize for native Rust / CLAP / VST3 hosts:
// writeFileSync('project.json', fx.toProjectJson());
```

Run `npx manifold inspect effect.js` to validate topology, ports, and control ranges (`0` warnings).

---

## 3. Native Host & End-to-End Rust Testing (`manifold_native`)

**Critical gotcha:** Any JS `createEffect` or `createInstrument` project declares named `signal.io` buses. On a project with declared I/O buses, `NativeProcessor::process(AudioBlock)` returns `Err(NativeError::Io(DeclaredBusesRequired))`. Always use **`process_io`** or **`process_io_planar`**:

```rust
use std::sync::Arc;
use manifold_core::custom_node::NodeRegistry;
use manifold_core::io::{InputBus, OutputBus};
use manifold_native::project::NativeProject;

let mut registry = NodeRegistry::new();
acme_clip::register(&mut registry).unwrap();
let registry = Arc::new(registry); // parse_with_registry takes &Arc<NodeRegistry>

let bytes = std::fs::read("project.json").unwrap();
let project = NativeProject::parse_with_registry(&bytes, &registry).unwrap();

// Look up authored endpoints & node IDs before consuming project in prepare():
// Note: endpoint.node and instance.node are u32; NativeProcessor methods take NodeId (u64).
let drive_ep = project.endpoint("/drive").unwrap();
let sat_node_id = u64::from(project.instance("/device/warm/processors/sat").unwrap().node);

let mut proc = project.prepare(48_000.0, 256).unwrap();

// Process stereo declared-bus audio with process_io:
let in_l = vec![0.25f32; 256];
let in_r = vec![0.25f32; 256];
let mut out_l = vec![0.0f32; 256];
let mut out_r = vec![0.0f32; 256];
let in_channels: [&[f32]; 2] = [&in_l, &in_r];
let mut out_channels: [&mut [f32]; 2] = [&mut out_l, &mut out_r];
let inputs = [InputBus { channels: &in_channels }];
let mut outputs = [OutputBus { channels: &mut out_channels }];

proc.process_io(&inputs, &mut outputs, 256, &[]).unwrap();

// Live parameter changes, metering, and state reset:
assert!(proc.set_parameter(u64::from(drive_ep.node), drive_ep.id, 6.0));
let peak = proc.node_meter(sat_node_id, 0);
proc.reset_processing(); // clears DSP state while retaining accepted parameter targets
```

*(Alternatively, `proc.process_io_planar(&in_buf, &mut out_buf, stride, frames, &[])` takes flat planar slices where channel `c` sits at `[c * stride .. (c + 1) * stride]`.)*

For **CLAP / VST3 binaries**, link your node crate into the plug-in binary and call `manifold_plugin_host::install_node_registry(Arc::clone(&registry))` once at startup before any host reads the default registry.

---

## 4. Custom Prepared Wasm Engine (Browser)

To run custom Rust nodes in the browser, build a thin `cdylib` crate depending on your node crate, `manifold-core`, and `manifold-web` (`features = ["prepared-worklet"]`):

```rust
#[unsafe(no_mangle)]
pub extern "C" fn manifold_register_custom_nodes() -> u32 {
    u32::from(manifold_web::register_custom_node_factory(acme_clip::factory()).is_ok())
}
```

Build with nightly (`rustup component add rust-src --toolchain nightly`):

```bash
export RUSTFLAGS='-C target-feature=+atomics,+bulk-memory,+mutable-globals -C link-arg=--shared-memory -C link-arg=--import-memory -C link-arg=--export-memory -C link-arg=--initial-memory=16777216 -C link-arg=--max-memory=536870912 -C link-arg=--export=__wasm_init_tls -C link-arg=--export=__tls_size -C link-arg=--export=__tls_align -C link-arg=--export=__stack_pointer'
cargo +nightly build -Z build-std=std,panic_abort --release --target wasm32-unknown-unknown
```

Serve the built `.wasm` with COOP (`same-origin`) + COEP (`require-corp`) headers and pass `{ preparedWasmUrl: '/my_engine.wasm' }` to `startEffect`, `startInstrument`, or `BrowserDeviceHost`.
