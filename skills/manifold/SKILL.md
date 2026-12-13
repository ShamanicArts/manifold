---
name: manifold
description: Build audio engines, websites, embedded HTML/iframe audio widgets, custom Rust DSP nodes, and native CLAP/VST3 plug-ins powered by Manifold (`@shamanicarts/manifold`, `@shamanicarts/manifold/browser`, `@shamanicarts/manifold/live-project`, `@shamanicarts/manifold-ui-web`). Use whenever installing Manifold as a library, embedding Rust/WASM audio in a website or iframe, authoring live DSP graphs or custom Rust nodes, or exporting native VST3/CLAP plug-ins.
---

# Manifold — Agent Skill

Manifold (`ShamanicArts/manifold`, MIT) is an importable Rust/WASM + JavaScript audio library. You do **not** need to run Manifold's own dev server or clone the repo to build with it — install the packages directly and embed them in your own website, iframe/webview, Electron/Tauri app, or native CLAP/VST3 plug-in.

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
| `'@shamanicarts/manifold'` | Primary creative API: `createDevice`, `createEffect`, `createInstrument`, `defineCustomNode`, `audio`, `midi`, and 110 Rust/WASM DSP primitives |
| `'@shamanicarts/manifold/browser'` | `startInstrument`, `startEffect`, `BrowserDeviceHost`, and `BrowserGraphHost` — runs Rust/WASM DSP on the `AudioWorklet` thread |
| `'@shamanicarts/manifold/live-project'` | `LiveProjectRuntime` — live ES module compilation, rollback on syntax error, parameter retention, AST `nodeSources` |
| `'@shamanicarts/manifold-ui-web/project-view'` | `mountProjectView` — renders a Device's full declared face (`group`, `style.accent`, `label`, `curve`, `keyboard`) using the exact same model as native `egui` |
| `'@shamanicarts/manifold-ui-web/slider'` | `mountCompactSlider` — standalone retained-canvas flat parameter bar (call `.paint()` after mount & resize) |

## 2. Core Rules

1. **Always author through `Device` (`createDevice`, `createEffect`, `createInstrument`).** Declare nodes, typed connections, controls, and presentation once; the exact same Device runs across web, iframes, and native CLAP/VST3 hosts. Never drop to internal low-level graph workspace APIs for authoring.
2. **Audio stays lock-free in Rust/WASM.** Never process audio on the main thread with `ScriptProcessorNode`. All DSP runs in Rust/WASM inside an `AudioWorklet`.
3. **Host owns `AudioContext` lifetime.** Call `startInstrument` / `startEffect` or `await host.prepare(...)` inside a user gesture (`click` / `pointerdown`), and clean up with `await player.close()`.
4. **Parameters vs structure.** Moving a slider or sending MIDI is a real-time performance message (`setControl` / `noteOn` / `noteOff` / `sendMidi`) — never tear down the `AudioContext`. Structural graph edits hot-swap via `LiveProjectRuntime` / `replaceGraph`.
5. **Browser execution adapts automatically (COOP/COEP optional):**
   - **Cross-origin isolated pages (`COOP: same-origin` + `COEP: require-corp`):** `startInstrument`, `startEffect`, and `BrowserDeviceHost` automatically run **`prepared` mode** (`manifold_prepared.wasm` + off-thread compiler Worker + `SharedArrayBuffer`) — full zero-alloc off-thread live hot-swap, arbitrary buses, and custom Rust Wasm nodes.
   - **Plain iframes & static pages (no COOP/COEP headers):** the exact same `startInstrument`, `startEffect`, and `BrowserDeviceHost` calls automatically fall back to **`worklet` mode** (`manifold_filter.wasm` inside `AudioWorklet`, with full `signal.io` declared bus support) — zero header requirements, zero API changes. *(Only off-thread live structural hot-swapping and custom Rust Wasm nodes require COOP/COEP.)*

## 3. Embed in a Website (`startInstrument`, `startEffect`, `BrowserDeviceHost`)

```js
import { createInstrument, voiceSynth, lowPassFilter, stereoDelay, reverb } from '@shamanicarts/manifold';
import { startInstrument, BrowserDeviceHost } from '@shamanicarts/manifold/browser';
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
  label: 'Brightness', min: 140, max: 8500, default: 2100, unit: 'Hz', group: 'Tone',
});

// Declare a portable face (groups, controls, live readouts) — works in web & native egui:
synth.present((ui, live) => {
  ui.label('Tone', { group: 'Tone' });
  ui.control(brightness);
  ui.label(`${Math.round(live.value(brightness))} Hz`, { group: 'Tone' });
});
// Inspect declared controls on any Device via synth.controls (e.g. synth.controls.brightness)

synth.connect(synth.inputs.midi, voice.inputs.midi);
synth.connect(voice.outputs.out, filter.inputs.audio);
synth.connect(filter.outputs.out, delay.inputs.audio);
synth.connect(delay.outputs.out, space.inputs.audio);
synth.connect(space.outputs.out, synth.outputs.audio);

// Quickest path — call inside a user click / pointerdown gesture:
const player = await startInstrument(synth); // or { output: analyser }
await player.setControl(brightness, 3200);
await player.noteOn(60, 104);
setTimeout(() => player.noteOff(60), 220);

// Or manage AudioContext & explicit bus routing directly with BrowserDeviceHost:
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
import { startEffect } from '@shamanicarts/manifold/browser';

const fx = createEffect({ id: 'tape-fx', name: 'Tape FX' });
const drive = fx.add('drive', distortion);
const delay = fx.add('delay', stereoDelay);
const tone = fx.add('tone', lowPassFilter);

fx.connect(fx.inputs.audio, drive.inputs.audio);
fx.connect(drive.outputs.out, delay.inputs.audio);
fx.connect(delay.outputs.out, tone.inputs.audio);
fx.connect(tone.outputs.out, fx.outputs.audio);

const fxPlayer = await startEffect(fx, { input: myAudioSourceNode, output: ctx.destination });
```

## 4. Plain Iframes, Reusable Sub-Devices & Live Scripting

1. **Embedding in a plain iframe or static page (no COOP/COEP, no bundler):**
   Use the exact same `startInstrument`, `startEffect`, or `BrowserDeviceHost` with your `Device` — they automatically select `worklet` mode when `window.crossOriginIsolated` is `false`. Without a bundler, map bare specifiers with an `<script type="importmap">` and serve `.wasm` files with `Content-Type: application/wasm` (runtime assets resolve via `import.meta.url` from `node_modules/@shamanicarts/manifold/runtime/`):
   ```html
   <script type="importmap">
   { "imports": {
     "@shamanicarts/manifold": "/node_modules/@shamanicarts/manifold/index.js",
     "@shamanicarts/manifold/browser": "/node_modules/@shamanicarts/manifold/browser.js",
     "@shamanicarts/manifold-ui-web/slider": "/node_modules/@shamanicarts/manifold-ui-web/compact-slider.js"
   } }
   </script>
   ```
   If self-hosting runtime assets elsewhere (or inlining via Blob URLs), pass `{ workletUrl, wasmUrl }` pointing at `filter-processor.js` and `manifold_filter.wasm`. Note that `player.close()` tears down Manifold's host but leaves a caller-owned `AudioContext` running.
2. **Reusable nested sub-devices:**
   Wrap any sub-graph in `createEffect` / `createDevice` and instantiate it inside a parent Device with `const stage = parent.add('stage', subDevice)`. A sub-device instance exposes its **declared boundary names** (`stage.inputs.audio`, `stage.outputs.audio`, `stage.controls.<name>`), whereas built-in DSP primitives expose `outputs.out`. Forward inner controls with `parent.control('drive', stage.controls.drive)` (or merge partial overrides like `{ label: 'Warmth', group: 'Tone' }`).
3. **Export portable `.manifold.json`:**
   Call `device.toProjectJson()` on any `Device` (returns a JSON **string**; for the lowered `{ graph, project, view }` object, import `lowerDevice` from `@shamanicarts/manifold/graph`) to produce a portable `.manifold.json` document that loads identically across browser and native Rust hosts.
4. **Interactive live-scripting surfaces:** pair `LiveProjectRuntime` (`@shamanicarts/manifold/live-project`) with `BrowserGraphHost` (with COOP/COEP for off-thread hot-swap):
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

## 6. Discovering Exact Port Names, Parameters & Primitives (110 Rust/WASM Nodes)

**Never guess port names, parameter keys, or ranges** — the package is self-describing at both runtime and compile time:
- **Runtime inspection (works in Node or browser):**
  ```js
  import { describePrimitive, listPrimitives } from '@shamanicarts/manifold';
  console.log(describePrimitive('modulated-svf')); // exact inputs, outputs, parameters [min, max, default, choices]
  console.log(listPrimitives().map(p => `${p.exportName} (${p.type})`));
  ```
- **Exact parameter names, `[min..max]` & defaults in TypeScript:** `node_modules/@shamanicarts/manifold/parameter-names.generated.d.ts`
- **Exact ports & signal types:** `node_modules/@shamanicarts/manifold/catalog.generated.d.ts` (and runtime `PORT_CATALOG` from `@shamanicarts/manifold/catalog`)
- **Device & browser API types:** `node_modules/@shamanicarts/manifold/device.d.ts`, `browser.d.ts`, `primitives.d.ts`

Common conventions worth knowing upfront:
- **`device.control(name, param, opts?)`:** omitting `opts` (or omitting `label`/`min`/`max`/`default`) inherits the target parameter's native label, `[min, max]`, and default automatically. Custom `min`/`max` must stay within the native Rust parameter range (control values are in the native domain, not remapped).
- **CV modulation:** wire `lfo.outputs.uni` (0..1) or `lfo.outputs.out` (-1..+1) into `modulatedSvf.inputs.cv` or `modulatedGain.inputs.cv`.
- **Dry/wet blending:** `crossfader` takes `inputs.a` and `inputs.b` and blends via `parameters.position` in **`-1..+1`** (`-1` = A/dry, `0` = equal, `+1` = B/wet). Use `linearBlend` if you want a `0..1` blend parameter.
- **Primitive outputs vs. sub-devices:** built-in DSP nodes use `outputs.out`; nested `createEffect`/`createDevice` instances use their declared boundary names (`sub.inputs.audio`, `sub.outputs.audio`).

Available primitives exported from `@shamanicarts/manifold`:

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

- Architecture & real-time boundaries: [`docs/architecture.md`](https://github.com/ShamanicArts/manifold/blob/main/docs/architecture.md)
- Custom Rust DSP nodes & packaging: [`docs/custom-nodes.md`](https://github.com/ShamanicArts/manifold/blob/main/docs/custom-nodes.md) and [`examples/custom-tape-saturator/`](https://github.com/ShamanicArts/manifold/tree/main/examples/custom-tape-saturator)
- Contributor guide (working inside the Manifold repo): [`AGENTS.md`](https://github.com/ShamanicArts/manifold/blob/main/AGENTS.md)
