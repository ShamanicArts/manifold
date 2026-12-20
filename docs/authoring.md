# Authoring Plug-ins & Instruments with Manifold

This guide is for developers building audio instruments, effects, web audio tools, or native DAW plug-ins (**CLAP, VST3, AUv2, AUv3**) on top of Manifold.

Everything in Manifold centers on one idea: **author a `Device` once** — its lock-free Rust DSP graph, typed controls, factory presets, and semantic UI presentation — and run that exact same module in browsers, headless tests, and native DAWs without rewriting your audio engine.

---

## 1. The Mental Model

A Manifold `Device` is an ordinary ES module (`.js` or `.ts`) made of four parts:

1. **Signal graph:** Typed audio, MIDI, control (CV), partial, and Ambisonics buses connecting Rust DSP primitives (from the lean core + 11 on-demand `.wasm` packs or your own custom Rust `.wasm` nodes). All DSP executes lock-free off the JS main thread.
2. **Controls:** Named parameters bound to internal DSP nodes with explicit `min`, `max`, `default`, `unit`, `scale`, `discrete`, and `choices`. Every control becomes a first-class DAW host parameter (CLAP/VST3/AUv3) as well as a browser/UI binding.
3. **Presets:** Validated snapshots of control values (and optional resources) available everywhere via `player.loadPreset()`, `mountDeviceView()`, native plug-in menus, and headless CLI renders.
4. **Presentation (`device.present(ui)`):** An optional declarative UI tree (`group`, `row`, `column`, `tabs`, `knob`, `slider`, `dropdown`, `toggle`, `adsr`, `scope`, `keyboard`, …) that renders 1:1 in both the browser (`@shamanicarts/manifold-ui-web`) and zero-WebView native Rust `egui` plug-in windows — or you can attach a completely custom Web UI (`device.webView(...)` or your own frontend).

---

## 2. Quick Start: Your First Instrument

Install the packages (or scaffold a runnable project with `npx manifold init my-synth --instrument --web`):

```js
// my-synth.js
import {
  createInstrument,
  wavetableOsc,
  modulatedSvf,
  adsr,
  adEnvelope,
  modDelay,
  createReverbEngine,
} from '@shamanicarts/manifold';

const synth = createInstrument({
  id: 'glass-keys',
  name: 'Glass Keys',
  idleSleep: true, // automatically sleeps silent voices & dry FX branches
});

// 1. Polyphonic voice bank (6 voices, automatic voice stealing via amp level)
const voices = synth.poly('voices', 6, (v) => {
  const osc = v.add('osc', wavetableOsc, {
    table: 1,
    tablePos: 0.35,
    unison: 2,
    detuneCents: 10,
    level: 0.7,
  });
  const filter = v.add('filter', modulatedSvf, {
    mode: 'lowpass',
    cutoff: 2200,
    resonance: 0.35,
    cvDepthHz: 2400,
  });
  const ampEnv = v.add('ampEnv', adsr, {
    attack: 0.008,
    decay: 0.32,
    sustain: 0.55,
    release: 0.45,
  });
  const filtEnv = v.add('filtEnv', adEnvelope, {
    attack: 0.004,
    decay: 0.28,
    curve: 2.2,
  });

  v.connect(v.inputs.pitch, osc.inputs.freqHz);
  v.connect(v.inputs.gate, ampEnv.inputs.gate);
  v.connect(v.inputs.gate, filtEnv.inputs.trigger);
  v.connect(filtEnv.outputs.level, filter.inputs.cv);
  v.chain(osc, filter, ampEnv, v.outputs.audio);
  v.level(ampEnv.outputs.level);

  v.expose('Oscillator', {
    morph: [osc.parameters.tablePos, { label: 'Morph', default: 0.35 }],
    detune: [osc.parameters.detuneCents, { label: 'Detune', unit: 'ct', default: 10 }],
  });
  v.expose('Filter', {
    cutoff: [filter.parameters.cutoff, { label: 'Cutoff', min: 60, max: 14000, default: 2200, unit: 'Hz' }],
    resonance: [filter.parameters.resonance, { label: 'Reso', min: 0.05, max: 0.92, default: 0.35 }],
  });
  v.expose('Envelope', {
    attack: [ampEnv.parameters.attack, { label: 'Attack', min: 0.002, max: 2, default: 0.008, unit: 's' }],
    decay: [ampEnv.parameters.decay, { label: 'Decay', min: 0.02, max: 3, default: 0.32, unit: 's' }],
    sustain: [ampEnv.parameters.sustain, { label: 'Sustain', min: 0, max: 1, default: 0.55 }],
    release: [ampEnv.parameters.release, { label: 'Release', min: 0.02, max: 4, default: 0.45, unit: 's' }],
  });
});

// 2. Stereo post-FX
const echo = synth.add('echo', modDelay, {
  mode: 'Tape',
  timeLeftMs: 280,
  timeRightMs: 420,
  feedback: 0.38,
  mix: 0.25,
});
const hall = synth.add('hall', createReverbEngine({ preset: 'hall', mix: 0.22 }));

synth.chain(synth.inputs.midi, voices, echo, hall, synth.outputs.audio);

// 3. Expose top-level controls (ranges, labels & units inherit automatically)
const morph = synth.control('morph', voices.controls.morph, { palette: 'cyan' });
const detune = synth.control('detune', voices.controls.detune, { palette: 'cyan' });
const cutoff = synth.control('cutoff', voices.controls.cutoff, { palette: 'amber' });
const resonance = synth.control('resonance', voices.controls.resonance, { palette: 'amber' });
const attack = synth.control('attack', voices.controls.attack, { palette: 'violet' });
const decay = synth.control('decay', voices.controls.decay, { palette: 'violet' });
const sustain = synth.control('sustain', voices.controls.sustain, { palette: 'violet' });
const release = synth.control('release', voices.controls.release, { palette: 'violet' });
const echoMix = synth.control('echoMix', echo.parameters.mix, { label: 'Echo', group: 'Space', palette: 'green' });
const hallMix = synth.control('hallMix', hall.controls.mix, { label: 'Hall', group: 'Space', palette: 'green' });

// 4. Factory presets (validated immediately against control ranges)
synth.preset('Glass Electric', { morph: 0.35, cutoff: 2600, resonance: 0.32, echoMix: 0.25, hallMix: 0.22 });
synth.preset('Warm Felt', { morph: 0.1, cutoff: 1100, resonance: 0.18, attack: 0.04, release: 0.9, hallMix: 0.35 });

// 5. Portable face (renders 1:1 in Browser mountDeviceView AND Native egui)
synth.theme('manifold-slate');
synth.present((ui) => {
  ui.row((r) => {
    r.group('Oscillator', (g) => {
      g.knob(morph, { palette: 'cyan' });
      g.knob(detune, { palette: 'cyan' });
    }, { columns: 2, palette: 'cyan' });
    r.group('Filter', (g) => {
      g.knob(cutoff, { palette: 'amber' });
      g.knob(resonance, { palette: 'amber' });
    }, { columns: 2, palette: 'amber' });
    r.group('Envelope', (g) => {
      g.adsr({ attack, decay, sustain, release, palette: 'violet' });
    }, { palette: 'violet' });
    r.group('Space', (g) => {
      g.control(echoMix, { palette: 'green' });
      g.control(hallMix, { palette: 'green' });
    }, { palette: 'green' });
  });
  ui.keyboard({ octaves: 2, span: 'full' });
});

export default synth;
```

For an **audio effect**, use `createEffect({ id, name })` instead of `createInstrument(...)` — it gives you stereo `fx.inputs.audio` and `fx.outputs.audio` (and you can add an optional `fx.input('midi', midi.events)` for MIDI-controlled effects like vocoders or vocal harmonizers).

---

## 3. Useful Building Blocks

- **Discover primitives from the CLI:**
  ```sh
  npx manifold packs                 # list core + 11 modular DSP packs
  npx manifold describe analog-filter # inspect ports, parameters, ranges & choices
  ```
- **Nested composition:** Any `Device` can be added inside another `Device` (`parent.add('delay', myDelayDevice)`). Child controls forward cleanly via `parent.control('feedback', delay.controls.feedback)`.
- **Rust-side macros:** `device.macro('bloom', [[voices.controls.cutoff, 300, 9500], [hall.controls.mix, 0.1, 0.5]])` compiles directly into real-time CV math in Rust — no JS loop needed.
- **Readable choice values:** Anywhere a discrete parameter is set (`add`, `preset`, `setControl`), you can pass case-insensitive choice names (`mode: 'lowpass'`, `pingPong: true`) instead of raw indices.
- **Idle CPU sleep:** Pass `idleSleep: true` on `createEffect` / `createInstrument` for multi-slot FX chains, multi-track hosts, or heavy poly synths so silent branches sleep automatically on the audio thread.

---

## 4. Running in the Browser (Desktop & Mobile)

```js
import '@shamanicarts/manifold-ui-web/manifold-ui.css';
import '@shamanicarts/manifold-ui-web/project-view.css';
import { startInstrument, preloadDevice } from '@shamanicarts/manifold/browser';
import { mountDeviceView } from '@shamanicarts/manifold-ui-web';
import synth from './my-synth.js';

// Pre-compile WASM packs before the user clicks Play (keeps mobile startup snappy)
preloadDevice(synth);

playButton.addEventListener('click', async () => {
  // Always start audio inside a trusted `click`, `touchend`, or `keydown` gesture
  // (avoid touch `pointerdown`, which Android Chrome does not treat as user activation).
  const player = await startInstrument(synth);
  mountDeviceView(document.getElementById('app'), synth, player);
});
```

- **Execution modes:** On pages with COOP/COEP headers (`Cross-Origin-Opener-Policy: same-origin`, `Cross-Origin-Embedder-Policy: require-corp` or `credentialless`), Manifold automatically uses **`prepared` mode** (off-thread graph compilation + lock-free `SharedArrayBuffer` ring + click-free `player.replaceDevice()` hot-swapping). On plain static pages or iframes without those headers, it automatically falls back to **`worklet` mode** with the exact same API.
- **UI Kit vs. Custom Frontend:** `@shamanicarts/manifold-ui-web` is optional. You can drive `player.values`, `player.onControl(...)`, and `player.setControl(...)` from React (`useSyncExternalStore`), Solid, Svelte, WebGL, or plain DOM. If you do use `@shamanicarts/manifold-ui-web`, put `class="mf-app"` on your root element to automatically get themed slim scrollbars, `user-select: none` on chrome, and `:focus-visible` keyboard outlines, and import monochrome geometric SVG icons from `@shamanicarts/manifold-ui-web/icons`.
- **Effects auditioning:** Use `mountAuditionBar` from `@shamanicarts/manifold-ui-web/audition-bar` during development to feed synthetic drum breaks, chord progressions, vocals, or live mic input through your effect without baking test oscillators into `device.js`.

---

## 5. Inspect, Render & Preview from the CLI

Before opening a DAW, you can validate your graph, check audio output offline, and preview live in the browser:

```sh
# 1. Static graph + UI audit (catches disconnected nodes, dead controls, CSS token typos)
npx manifold inspect my-synth.js --ui

# 2. Offline deterministic WAV render & acoustic metrics (RMS, peak, NaN, CPU/block)
npx manifold render my-synth.js --seconds 3 --out test.wav
npx manifold render my-synth.js --preset "Warm Felt" --json

# 3. Live local browser preview (auto free port, correct application/wasm MIME; add --isolated for SAB)
npx manifold preview my-synth.js --isolated
```

---

## 6. Exporting to Native DAW Plug-ins (CLAP, VST3, AUv2, AUv3)

The same `my-synth.js` exports straight into native plug-in bundles:

```sh
# Portable package manifest (can be hosted by Manifold DAW or re-imported)
npx manifold package my-synth.js --out ./dist-pkg

# Native CLAP / VST3 / AUv2 / macOS AUv3 plug-in bundles
npx manifold export my-synth.js --format clap --out ./dist-plugin --repo /path/to/manifold
npx manifold export my-synth.js --format vst3 --out ./dist-plugin --repo /path/to/manifold
```

- **Zero-WebView Native GUI (`--editor native`, default):** Renders your `device.present(ui)` face directly inside the DAW's plug-in window (`NSView` on macOS, `HWND` on Windows, X11 on Linux) using Manifold's CPU-rasterized Rust `egui` client (`manifold-ui` + `manifold-native-gui`) — no WebView, no Chromium, no GTK dependency.
- **Custom Bundled WebView Face:** If your instrument needs a bespoke HTML/Canvas/WebGL interface inside the DAW, declare `device.webView({ role: 'instrument', source, dependencies, height })` on the Device. See [`docs/plugin-export.md`](plugin-export.md) for details.

---

## 7. Writing Custom Rust DSP Nodes

When built-in primitives aren't enough, implement `CustomNode` against the lightweight `manifold-node` crate (`manifold-node-v1` ABI) and compile it to a standalone `.wasm` module (`export_node_module!`) or link it natively. Custom nodes run through the exact same port as Manifold's official packs.

See [`docs/custom-nodes.md`](custom-nodes.md) and [`examples/custom-tape-saturator/`](../examples/custom-tape-saturator/).

---

## 8. Accessibility & Screen-Reader Architecture

Accessibility in Manifold is anchored to the **shared semantic declaration** inside every `Device` (`controls` + `present(ui)`), rather than bolted onto raw pixels after the fact. Screen-reader access lives across three coordinated layers:

1. **DAW Host Parameter Layer (`manifold-clap`, `manifold-vst3`, `manifold-auv3`):**
   Every declared `Device` control exports as a typed native host parameter with label, unit, min/max range, and discrete choice names. Producers using **REAPER + OSARA**, **Logic Pro + VoiceOver**, or **Ableton Live + NVDA** can inspect, edit, and automate every parameter natively through the host's parameter UI without even opening the plug-in window.
2. **Browser & WebView Faces (`@shamanicarts/manifold-ui-web`):**
   - Core controls (`mountCompactSlider`, `mountKnob`, `mountDropdown`, `mountToggle`, `mountButton`, `mountXYPad`) expose semantic ARIA roles (`slider`, `combobox`, `checkbox`, `button`), formatted `aria-valuetext` (speaking `"2.20 kHz"` or `"-4.5 dB"` rather than raw floats), and keyboard navigation (`Arrow`, `Shift+Arrow` fine step, `PageUp`/`PageDown`, `Home`/`End`, `Backspace`/`Delete` reset to default).
   - `@shamanicarts/manifold-ui-web/a11y` provides `createAnnouncer()` / `getSharedAnnouncer()` (`aria-live` polite & assertive regions for preset switches, bypass toggles, and transport changes) and `bindDialogFocus()` (`role="dialog"`, `aria-modal="true"`, Escape-to-close, Tab trapping, focus restoration) used by `mountPresetBar` and `mountDropdown`.
   - `mountProjectView` / `mountDeviceView` wrap control groups in `role="region"` landmarks labeled by group name.
   - *Active roadmap:* expanding keyboard & screen-reader traversal into complex canvas surfaces (`mountPianoRoll`, `mountMseg`, `mountEq`, `mountSampleSlicer`, `mountTimeline`).
3. **Native Zero-WebView Plug-in Windows (`manifold-ui` + `manifold-native-gui`):**
   - `manifold-ui` emits semantic `AccessKit` tree metadata (`Role::Slider`, `Role::CheckBox`, `Role::Button`, labels, formatted values, numeric bounds, and `Increment`/`Decrement`/`SetValue` actions) directly from `ProjectView`, and `PluginView` exposes `Frame.accesskit_update` + `handle_accesskit_action()`.
   - *Active roadmap:* wiring the OS-level AccessKit adapters (`accesskit_macos` on `NSView`, `accesskit_windows` on `HWND`, `accesskit_unix` on X11) inside `manifold-native-gui` so VoiceOver, NVDA/JAWS, and Orca can read and drive the native plug-in window directly.

If you are building an accessible instrument on Manifold and hit a gap in any of these three layers, open an issue describing your screen reader, DAW/browser, and interaction workflow — fixing it at the framework level benefits every plug-in built on Manifold.
