# Custom DSP nodes

A **Device** is an authored graph with controls and a face. A **custom node**
is a Rust processor compiled against the lightweight `manifold-node` crate.
Official DSP packs (`fx`, `spectral`, `main`, `sampler`, `looper`, `tape`,
`analysis`) and third-party custom nodes cross the **exact same
`manifold-node-v1` port**.

Compile your node to a standalone dynamic `.wasm` module with **stable Rust**
(`export_node_module!`) and load it directly into stock `manifold.wasm`,
`manifold-prepared.wasm`, headless Node (`manifold render --module`), or
browsers/iframes — **no rebuilding `manifold.wasm`, no Rust nightly, and no
COOP/COEP headers required**. Link the exact same Rust factory into native
hosts and CLAP/VST3 plug-ins through `NodeRegistry`.

## 1. Write an external Rust library

Start a library crate named `acme-clip` depending only on `manifold-node` (fast
builds, tiny `.wasm`). Put this in `Cargo.toml` and `src/lib.rs`:

```toml
[lib]
crate-type = ["cdylib", "rlib"]

[dependencies]
manifold-node = "0.2" # from crates.io (or `{ path = "../manifold/crates/manifold-node" }` in a local checkout)
```

```rust
use manifold_node::{
    CustomNode, CustomNodeConfig, CustomNodeFactory, CustomNodeSpec,
    CustomParamSpec, CustomPortSpec, CustomProcessCtx, GraphError, NodeRegistry,
};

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

pub fn register(registry: &mut NodeRegistry) -> Result<(), GraphError> {
    registry.register(factory())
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

// Export as a dynamically loadable `manifold-node-v1` Wasm module (gated to wasm32 automatically):
manifold_node::export_node_module!(factory);
```

The factory owns allocation. Process only `ctx.frames()`. Keep `process`,
`set_parameter`, `parameter_target`, `send_event`, `meter`, `reset`, and
`transfer_state_from` completely free of allocations, locks, logging, and I/O.
A reset clears processing history while preserving accepted parameter targets.

### Full `manifold-node-v1` port capabilities

In addition to audio/control/MIDI I/O, parameters, and meters, `CustomNode` and
`CustomNodeFactory` expose the same generic ports used by all official DSP packs:

- **Typed wire signals (`SignalKind`):** `CustomPortSpec::audio`, `control`, `midi`, and `partials` (`PARTIALS_BLOCK_FLOATS = 131` block-rate additive partial frames via `ctx.input_partials` / `ctx.output_partials`).
- **Off-callback typed resources (`receive_resource` / `export_resource`):** upload PCM, wavetables, or partial tables (`uploadNodeResource`) and read back captured rings or metadata (`exportNodeResource`) through generic `manifold_resource_*` exports — never bespoke per-feature Wasm exports.
- **Bounded commands (`apply_command`):** arm/clear/seek/stage between process blocks via `sendNodeCommand` (`manifold_command*`).
- **Atomic hot-swap continuity (`transfer_state_from` + `as_any_mut`):** zero-allocation audio-thread handoff of ring buffers or playback state between consecutive prepared graph instances.
  Declare which handoff a node takes part in with `CustomNodeFactory::capabilities`: `transfers_state` for owned assets/rings/voices paired by the host's prepared resource or loop table, `transfers_live_state` for bounded processing history (filter/delay memories, transport state) offered to every identity-matched survivor of a live edit.
- **Zero-copy resource sharing (`share_resource_with`):** bind another node to an already prepared resource (e.g. sample regions sharing one PCM allocation, `supports_sample_sharing`) on the control thread.
- **Processing roots (`CustomNodeFactory::always_active`):** return `true` for capture/recording nodes that must remain active even when their audio output is disconnected downstream.

### Signed Note Occurrences (`NoteOnId`/`NoteOffId`), `Panic`, and Capability Negotiation

Manifold separates **occurrence-addressed polyphonic events** and **hard-silence panic** from legacy 7-bit MIDI:

- **`EventKind::NoteOnId { channel, note, note_id: i32, velocity: f32 }` / `NoteOffId { channel, note, note_id: i32 }`**: preserves signed 32-bit occurrence identity (including negative and adjacent IDs such as `-2, -1, 0, 1` or `16777216, 16777217`) and normalized `f32` velocity (`0.0..=1.0`) for overlapping same-pitch polyphonic note isolation.
- **`EventKind::AllNotesOff`** vs **`EventKind::Panic`**: `AllNotesOff` follows sustain-preserving MIDI CC 123 semantics, whereas `Panic` requests immediate hard silence (clearing gates, sustain pedal, expression, and running voices).
- **Explicit capability negotiation (`NodeCapabilities`):** factories opt in via `supports_note_occurrence_id: true` and/or `supports_panic: true` (both default to `false` in `NodeCapabilities::NONE` so legacy nodes never falsely advertise support). Hosts inspect `caps.negotiate_event(event_kind)`:
  - `EventNegotiation::Native`: node handles the event losslessly (core `MidiNoteRouter`-backed transforms — `midi-transpose`, `midi-note-filter`, `midi-scale-quantizer`, `midi-velocity` — declare both flags; `manifold/main-voice-bank` declares `supports_panic: true`; legacy 7-bit sinks like `voice-synth`, `voice-allocator`, and `midi-arpeggiator` keep both `false`).
  - `EventNegotiation::LegacyDowngradeRequired`: node does not declare native support. Hosts requiring exact overlapping-note isolation or guaranteed hard-silence `Panic` should refuse or route through a native polyphonic wrapper rather than silently downgrading; hosts that accept legacy 7-bit behavior may explicitly call `EventKind::into_legacy_midi()` (which quantizes `NoteOnId` velocity to 1..=127, drops `note_id`, and maps `Panic` to MIDI CC 120 `All Sound Off` on channel 0).
- **Migration checklist for legacy `CustomNode`s:**
  1. Match `EventKind::Panic` *before* any `event.into_legacy_midi()` fallback (since `into_legacy_midi()` translates `Panic` to CC 120), clear sustain/gates/voices immediately, and set `supports_panic: true` in `capabilities()`.
  2. Key active voice slots by `(channel, note_id)` (preserving signed `i32` without casting to `u32` or collapsing on `(channel, note)`), match `NoteOffId` by exact `note_id`, preserve `f32` velocity without 7-bit quantization, and set `supports_note_occurrence_id: true` in `capabilities()`.

### Thread-Safety (`Send` without `Sync`) Migration Note

`CustomNode` requires `Send + 'static` without `Sync` so native hosts can wrap `!Sync` processors (such as CLAP, VST3, AU, or C/C++ DSP handles) without audio-thread locks or `unsafe impl Sync`. Because an `ExecutionPlan` owns its prepared `CustomNode` instances exclusively and transfers them across threads by ownership on atomic swap and off-thread retirement, `ExecutionPlan` is `Send` (and intentionally `!Sync`). Downstream consumers or test harnesses that previously placed an `ExecutionPlan` behind `Arc<ExecutionPlan>` or asserted `ExecutionPlan: Sync` should hold ownership directly on the audio thread (moving replacements over an SPSC handoff queue) or wrap it in `Mutex<ExecutionPlan>` strictly on off-audio control/test threads.

*(If another crate links your pack crate as an `rlib`, gate `export_node_module!` behind `#[cfg(feature = "module")]` with `default = ["module"]` and use `default-features = false` on the `rlib` dependency so `cdylib` Wasm builds never collide on `manifold_node_*` symbols.)*

## 2. Build a standalone dynamic `.wasm` module (Stable Rust)

```sh
# 1. Emit spec.json from factory().spec().to_json()
cargo run --example emit_spec

# 2. Build standalone dynamic .wasm module with stable Rust
cargo build --release --target wasm32-unknown-unknown --lib
# Output: target/wasm32-unknown-unknown/release/acme_clip.wasm
```

No custom core engine build, no Rust nightly, and no COOP/COEP headers are needed.
Stock `manifold.wasm` (worklet + headless Node) and `manifold-prepared.wasm`
(cross-origin isolated off-thread compilation) both load dynamic
`manifold-node-v1` modules at runtime through the `manifold_ext` bridge.

## 3. Author the Device in JS or TypeScript

Import the emitted `spec.json` (or pass the v1 spec literal) to `defineCustomNode`:

```js
import { createEffect, defineCustomNode } from '@shamanicarts/manifold';
import { startEffect } from '@shamanicarts/manifold/browser';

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

// Test headlessly in Node (after installing the GitHub Release tarball):
//   manifold inspect effect.js
//   manifold render effect.js --module ./acme_clip.wasm --input sine --compare drive=1:10

// Run in any browser page or iframe (works in both worklet and prepared modes):
const player = await startEffect(fx, {
  input: source,
  output: context.destination,
  modules: ['./acme_clip.wasm'],
});
await player.setControl(drive, 3);
```

`defineCustomNode(spec)` and `registerCustomNode(spec)` return the same
immutable definition. Use `registerCustomManifest(JSON.parse(text))` for
a registry export shaped like `{ schemaVersion: 1, nodes: [spec, ...] }`.
Look up definitions with `getCustomNode(typeId)` or `listCustomNodes()`.
Signal kinds are `audio`, `control`, `midi`, and `partials`. Modulation inputs
follow the declared signal inputs in parameter order; a name collision uses
`parameter:<id>` for the modulation input.

`fx.toProjectJson()` serializes the portable graph. Keep the Device source
for the presentation callback. Each custom entry in `signal.nodes` has
`id`, `type`, `config`, and `customSpec`. Use `fx.add('sat', clip,
{ config: { warmth: 0.65 } })` for numeric constructor settings understood
by your factory. Live changes use parameter IDs and leave constructor settings intact.

## 4. Register native and plug-in hosts

On the control thread, build one `NodeRegistry` before opening the project:

```rust
use manifold_core::custom_node::NodeRegistry;
use manifold_native::project::NativeProject;
use std::sync::Arc;

let mut registry = NodeRegistry::new();
acme_clip::register(&mut registry).unwrap();
std::fs::write("nodes.json", registry.manifest_json().to_string()).unwrap();
let registry = Arc::new(registry);
let project = NativeProject::parse_with_registry(&project_bytes, &registry).unwrap();
let processor = project.prepare(48_000.0, 2048).unwrap();
```

For a hand-built Rust graph, use `NodeKind::Custom` with an `Arc` of the
factory spec and a `CustomNodeConfig`, and call
`graph.compile_with_registry(rate, max_frames, patchable, layout.as_ref(), &registry)`.

For CLAP and VST3 binaries, link your node crate into the plug-in binary and
install the registry once at startup before any graph host or controller reads
the default registry:
`manifold_plugin_host::install_node_registry(Arc::clone(&registry))`.
Hosts managing independent registries can use
`manifold_plugin_host::GraphHost::new_with_registry`.

## 5. Package manifests (`manifold-device.json` / `manifold-node.json`)

These v1 packaging conventions describe dependencies for distributors:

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

### Rust custom node registry · `manifold-node.json`

```json
{
  "schemaVersion": 1,
  "typeId": "acme/clip",
  "version": "0.1.0",
  "spec": "./spec.json",
  "rust": { "crate": "acme-clip", "factory": "acme_clip::factory" },
  "wasmModule": "./acme_clip.wasm"
}
```

`wasmModule` points to the compiled `manifold-node-v1` `.wasm` binary loaded via
`modules: [...]` (browsers) or `--module` (`manifold render`).

## Timed MIDI from dynamic nodes

Implement `drain_midi_output_timed` to emit (port, frame offset, event) in order for the current process span. Offsets are relative to the first frame of that span. Use the declared MIDI output port. Existing nodes implementing only `drain_midi_output` have offset zero.

The version 1 node module still drains at most 32 events into the original six-word records. When available, `manifold_node_midi_out_offsets_ptr()` points to one parallel u32 per event in that same drain. Read both before the next drain. Existing hosts can ignore the extra export. Older packs have no offset array. Their events retain block-start delivery.

The standard, worklet and prepared JS bridges accept an optional fourth argument on the core-side `ext_drain_midi` import, a pointer to a zero-initialized offset array. An older JS bridge ignores the extra argument. A custom strongly typed Wasm embedder must update its core import signature when updating the core binary. No new subsystem-specific core export is needed.
