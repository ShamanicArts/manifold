---
name: manifold
description: Build audio engines, websites, self-contained HTML / T3 / BB audio widgets, and native CLAP/VST3 plug-ins powered by Manifold (`manifold`, `manifold/browser`, `manifold/live-project`, `@shamanicarts/manifold-ui-web`). Use whenever installing Manifold as a library, embedding Rust/WASM audio in a website or T3/BB widget, authoring live DSP graphs, or exporting native VST3/CLAP plug-ins.
---

# Manifold — Agent Skill

Manifold (`ShamanicArts/manifold`, MIT) is an importable Rust/WASM + JavaScript audio library. You do **not** need to run Manifold's own dev server or clone the studio workbench to build with it — install the packages directly and embed them in your own website, T3/BB inline HTML widget, Electron/Tauri app, or native CLAP/VST3 plug-in.

## 1. Install

```bash
# Rust (Cargo — works right now directly from GitHub):
cargo add --git https://github.com/ShamanicArts/manifold --tag v0.1.0 manifold-core

# JavaScript / TypeScript — directly from the v0.1.0 GitHub Release (no npm wait):
bun add https://github.com/ShamanicArts/manifold/releases/download/v0.1.0/shamanicarts-manifold-0.1.0.tgz
bun add https://github.com/ShamanicArts/manifold/releases/download/v0.1.0/shamanicarts-manifold-ui-web-0.1.0.tgz

# Once published to npm under @shamanicarts:
# bun add @shamanicarts/manifold @shamanicarts/manifold-ui-web
# pnpm add @shamanicarts/manifold @shamanicarts/manifold-ui-web
# npm install @shamanicarts/manifold @shamanicarts/manifold-ui-web
```

| Entrypoint | Purpose |
|---|---|
| `'@shamanicarts/manifold'` | Primary creative API: `createDevice`, `createEffect`, `createInstrument`, `audio`, `midi`, and 110 Rust/WASM DSP primitives |
| `'@shamanicarts/manifold/browser'` | `BrowserDeviceHost` and `BrowserGraphHost` — runs `manifold_filter.wasm` on the `AudioWorklet` thread |
| `'@shamanicarts/manifold/live-project'` | `LiveProjectRuntime` — live ES module compilation, rollback on syntax error, parameter retention, AST `nodeSources` |
| `'@shamanicarts/manifold/graph'` | Expert `createGraphWorkspace`, `parameterValue`, deterministic `.manifold.json` serialization |
| `'@shamanicarts/manifold-ui-web/project-view'` | `mountProjectView` — renders a Device's full declared face (`group`, `style.accent`, `label`, `curve`, `keyboard`) using the exact same model as native `egui` |
| `'@shamanicarts/manifold-ui-web/slider'` | `mountCompactSlider` — standalone retained-canvas flat parameter bar (call `.paint()` after mount & resize) |

## 2. Core Rules

1. **Author through `manifold`.** Use `createDevice`, `createEffect`, or `createInstrument`. Only drop to `manifold/graph` for low-level graph surgery.
2. **Audio stays lock-free in Rust/WASM.** Never process audio on the main thread with `ScriptProcessorNode`. All DSP runs in `manifold_filter.wasm` inside an `AudioWorklet`.
3. **Host owns `AudioContext` lifetime.** Create/resume `AudioContext` inside a user gesture (`click` / `pointerdown`), then call `await host.prepare(...)`.
4. **Parameters vs structure.** Moving a slider or sending MIDI is a real-time performance message (`setControl` / `setParameter` / `sendMidi` / `sendEvent`) — never tear down the `AudioContext`. Structural graph edits hot-swap via `host.replaceGraph(project)`.
5. **Know the two browser execution modes:**
   - **`execution: 'prepared'` (`BrowserDeviceHost` or `BrowserGraphHost(ctx, { execution: 'prepared' })`):** uses `SharedArrayBuffer` + named buses (`connectInput('audio', src)`, `connectOutput('audio', dst)`). Requires `Cross-Origin-Opener-Policy: same-origin` and `Cross-Origin-Embedder-Policy: require-corp` headers.
   - **`execution: 'worklet'` (default `new BrowserGraphHost(ctx)`):** runs `manifold_filter.wasm` directly in the AudioWorklet with **zero special HTTP headers** — ideal for ordinary static sites and **T3 / BB inline HTML widgets** where `window.crossOriginIsolated` is `false`.

## 3. Embed in a Website (`BrowserDeviceHost`)

```js
import { createInstrument, voiceSynth, lowPassFilter, stereoDelay, reverb } from '@shamanicarts/manifold';
import { BrowserDeviceHost } from '@shamanicarts/manifold/browser';
import { mountCompactSlider } from '@shamanicarts/manifold-ui-web/slider';

const synth = createInstrument({ id: 'web-synth', name: 'Web Synth' });
const voice = synth.add('voice', voiceSynth);
const filter = synth.add('filter', lowPassFilter);
const delay = synth.add('delay', stereoDelay);
const space = synth.add('space', reverb);

voice.configure({ waveform: 1, attack: 0.008, decay: 0.22, sustain: 0.35, release: 0.38, level: 0.22 });
filter.configure({ cutoff: 2100, resonance: 0.55 });
delay.configure({ leftTimeMs: 254, rightTimeMs: 381, feedback: 0.45, cutoffHz: 3200, mix: 0.34, pingPong: 1 });
space.configure({ roomSize: 0.68, damping: 0.45, wet: 0.24, dry: 0.92 });

const brightness = synth.control('brightness', filter.parameters.cutoff, {
  label: 'Brightness', min: 140, max: 8500, default: 2100, unit: 'Hz',
});

synth.connect(synth.inputs.midi, voice.inputs.midi);
synth.connect(voice.outputs.out, filter.inputs.audio);
synth.connect(filter.outputs.out, delay.inputs.audio);
synth.connect(delay.outputs.out, space.inputs.audio);
synth.connect(space.outputs.out, synth.outputs.audio);

let ctx, host;
async function startAudio() {
  if (host?.ready) return;
  ctx = new AudioContext({ latencyHint: 'interactive' });
  host = new BrowserDeviceHost(ctx);
  await host.prepare(synth);
  const analyser = ctx.createAnalyser();
  host.connectOutput('audio', analyser);
  analyser.connect(ctx.destination);
}

// Drive controls lock-free
const slider = mountCompactSlider(document.getElementById('cutoffSlot'), {
  label: 'BRIGHTNESS', min: 140, max: 8500, step: 1, value: 2100,
  format: (v) => `${Math.round(v)} Hz`,
  style: { colour: '#6e9cd2', bg: '#1b1f26' },
});
slider.onChange((v) => host?.setControl(brightness, v));
slider.paint(); // Always call .paint() after mount and on resize

// Play MIDI notes (camelCase type: 'noteOn' | 'noteOff' | 'allNotesOff' | 'controlChange' | 'pitchBend')
function triggerNote(midi = 60, ms = 220) {
  host?.sendMidi('midi', { type: 'noteOn', channel: 0, note: midi, velocity: 104 });
  setTimeout(() => host?.sendMidi('midi', { type: 'noteOff', channel: 0, note: midi, velocity: 0 }), ms);
}
```

### Routing Existing Web Audio Sources Into a Manifold Effect

```js
import { createEffect, distortion, stereoDelay, lowPassFilter } from '@shamanicarts/manifold';
import { BrowserDeviceHost } from '@shamanicarts/manifold/browser';

const fx = createEffect({ id: 'tape-fx', name: 'Tape FX' });
const drive = fx.add('drive', distortion);
const delay = fx.add('delay', stereoDelay);
const tone = fx.add('tone', lowPassFilter);

fx.connect(fx.inputs.audio, drive.inputs.audio);
fx.connect(drive.outputs.out, delay.inputs.audio);
fx.connect(delay.outputs.out, tone.inputs.audio);
fx.connect(tone.outputs.out, fx.outputs.audio);

const host = new BrowserDeviceHost(ctx);
await host.prepare(fx);
host.connectInput('audio', myAudioSourceNode);
host.connectOutput('audio', ctx.destination);
```

## 4. Build T3 Code & BB Inline HTML Audio Widgets

T3 Code inline HTML visualizations, BB inline HTML widgets (`::inline-vis`), and embedded webviews render self-contained HTML inside fluid-width, content-height iframes that usually do **not** have COOP/COEP headers (`window.crossOriginIsolated === false`).

1. **Use `BrowserGraphHost(ctx)` (default `execution: 'worklet'`)** so `manifold_filter.wasm` runs directly in the `AudioWorklet` without requiring `SharedArrayBuffer`:
   ```js
   import { createGraphWorkspace, voiceSynth, lowPassFilter } from '@shamanicarts/manifold/graph';
   import { BrowserGraphHost } from '@shamanicarts/manifold/browser';

   const graph = createGraphWorkspace();
   const midiIn = graph.add('midi-input');
   const voice = graph.add(voiceSynth.type, { waveform: 1, attack: 0.01, decay: 0.2, sustain: 0.4, release: 0.35, level: 0.22 });
   const filter = graph.add(lowPassFilter.type, { cutoff: 1800, resonance: 0.55 });
   graph.connect(midiIn, voice, 0);
   graph.connect(voice, filter, 0);
   graph.connect(filter, graph.output, 0);

   // Point workletUrl & wasmUrl at your hosted/local copy of packages/manifold/runtime/
   // (or Blob URLs created from inlined filter-processor.js + base64 manifold_filter.wasm):
   const host = new BrowserGraphHost(ctx, {
     workletUrl: '/manifold/filter-processor.js',
     wasmUrl: '/manifold/manifold_filter.wasm',
   });
   await host.prepare(graph.toProject('inline-widget'));
   host.node.connect(ctx.destination);

   // Low-level sendEvent uses numeric kind: 0 = noteOn, 1 = noteOff, 2 = allNotesOff
   host.sendEvent({ nodeId: midiIn.id, offset: 0, kind: 0, channel: 0, note: 60, velocity: 104, value: 0 });
   // Update parameters lock-free:
   await host.setParameter({ nodeId: filter.id, id: 1, value: 2800 });
   ```
2. **Inline widget layout rules (T3 Code / BB):** fluid width (`width: 100%`), content-driven height (avoid `100vh`), follow host theme CSS variables, no decorative outer card banner, and gate `AudioContext` boot on a single unmistakable `Play / Stop` click.
3. **Interactive live-scripting widgets:** pair `LiveProjectRuntime` (`@shamanicarts/manifold/live-project`) with `BrowserGraphHost`:
   - Read auto-generated slider specs from `runtime.presentation().parameters`.
   - Drive parameters with `runtime.request({ operation: ctrl.operation || 'parameter.set', path: ctrl.path, value })`.
   - Jump from compiled node IDs to source offsets via `runtime.snapshot().nodeSources[nodeId]`.

## 5. Export Native Desktop, CLAP & VST3 Plug-ins

The exact same Rust DSP crate (`crates/manifold-core`) compiles to WebAssembly (`crates/manifold-web`) and native plug-in formats (`crates/manifold-clap`, `crates/manifold-vst3`, `crates/manifold-native`):

```bash
# Run core Rust DSP tests
cargo test -p manifold-core

# Build WebAssembly runtime (packages/manifold/runtime/manifold_filter.wasm)
./scripts/build-wasm.sh

# Export Linux x86_64 CLAP bundle -> target/clap/ManifoldFX.clap
./scripts/build-clap.sh

# Export Linux x86_64 VST3 bundle -> target/vst3/ManifoldFX.vst3
./scripts/build-vst3.sh
```

Portable graph documents saved via `runtime.save()` or `graph.toProject(...)` (`.manifold.json`) load identically across the browser AudioWorklet and native Rust hosts.

## 6. Available `manifold` Primitives (110 Rust/WASM Nodes)

- **Generators & Instruments:** `sineOscillator`, `sawOscillator`, `pulseOscillator`, `oscillator`, `extendedOscillator`, `noise`, `sineBank`, `voiceSynth`, `mainVoiceBank`, `sampleInstrument`, `sampleRegion`, `granulator`, `temporalResynth`
- **Filters & EQ:** `lowPassFilter` (`svf`), `svf`, `modulatedSvf`, `legacyFilter`, `formantFilter`, `resonator`, `comb`, `allpass`, `threeBandEq`, `eq8`
- **Time, Space & Glitch:** `stereoDelay`, `multitapDelay`, `reverseDelay`, `reverb`, `shimmer`, `chorus`, `phaser`, `stutter`, `pitchShifter`, `phaseVocoder`, `frequencyShift`, `loopCapture`, `loopLayer`, `retrospectiveCapture`
- **Dynamics & Saturation:** `gain`, `fixedGain`, `modulatedGain`, `phraseGain`, `distortion`, `waveShaper`, `bitCrusher`, `compressor`, `limiter`, `transientShaper`, `stereoWidener`, `midSide`, `ringModulator`, `audioFm`
- **Modulation, Clocks & Control:** `lfo`, `adsr`, `envelopeControl`, `envelopeFollower`, `clock`, `linkClock`, `ramp`, `sampleHold`, `slewAudio`, `slewControl`, `attenuverterBias`, `cvMath`, `cvMix`, `cvCurve`, `cvRange`, `cvCompare`, `cvSelect`, `edgeDetector`, `keytrack`
- **MIDI & Harmony:** `midiInput`, `midiArpeggiator`, `midiScaleQuantizer`, `midiTranspose`, `midiVelocityMapper`, `midiNoteFilter`, `midiCc`, `midiBend`, `voiceAllocator`, `musicalQuantizer`
- **Routing & Analysis:** `mixer`, `mixer9`, `sum2`, `crossfader`, `linearBlend`, `audioSwitch`, `fftSpectrum`, `spectrumAnalyzer`, `signalAnalysis`, `tempoInference`

## 7. Custom Rust DSP in a Device

Implement `CustomNode` and `CustomNodeFactory` in an external Rust crate. Allocate
scratch storage in `prepare`. Register the factory with the native `NodeRegistry`
or call `manifold_web::register_custom_node_factory` from the custom prepared
engine's `manifold_register_custom_nodes` export. The compiler Worker discovers
the engine manifest. Supply `preparedWasmUrl` to `BrowserDeviceHost`.

```js
import { createEffect, defineCustomNode } from '@shamanicarts/manifold';
// spec is the JSON object from CustomNodeSpec::to_json().
const fx = createEffect({ id: 'warm', name: 'Warm' });
const sat = fx.add('sat', defineCustomNode(spec)).configure({ drive: 2.8 });
fx.connect(fx.inputs.audio, sat.inputs.audio);
fx.connect(sat.outputs.out, fx.outputs.audio);
const drive = fx.control('drive', sat.parameters.drive);
fx.present(ui => ui.control(drive));
const projectJson = fx.toProjectJson();
```

`registerCustomManifest` accepts `NodeRegistry::manifest_json()` as a parsed
object. Use `getCustomNode(typeId)` or `listCustomNodes()` to reuse definitions.
The project stores metadata and settings. Each host needs the linked DSP
factory. See [custom nodes](https://github.com/ShamanicArts/manifold/blob/main/docs/custom-nodes.md)
for build instructions and the Device and Rust node package conventions.

## 8. Further Docs

- Machine-readable doc index: `/llms.txt` and `/learn/manifest.json`
- Interactive handbook: `/learn/` (audio sources, playable instruments, ring modulation, spectral pitch, browser host lifecycle, reusable devices)
