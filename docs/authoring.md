# Authoring Plug-ins & Instruments with Manifold

Manifold lets you author an audio instrument or effect **once** as an ES module (`.js` / `.ts`) and run that exact same DSP graph across **web browsers (desktop & mobile)**, **headless Node tests**, and **native DAW plug-ins (CLAP, VST3, AUv2, AUv3)**.

All audio executes lock-free inside Rust/WebAssembly — never on the JS main thread. Your JavaScript declares the topology, typed controls, presets, and optional interface.

---

## 0. Install

**Manifold is not published to npmjs.org — by design.** One framework spans both layers:

- **JS/TS Device DSL, Rust/WASM engine, all 11 DSP packs, UI kit (`@shamanicarts/manifold/ui*`), and CLI (`init`, `render`, `preview`, `export`)** — one package on **[JSR](https://jsr.io/@shamanicarts/manifold)**:
  ```sh
  mkdir my-synth && cd my-synth

  # Pick your runtime / package manager (one package):
  pnpm add jsr:@shamanicarts/manifold
  # or Bun:  bunx jsr add --bun @shamanicarts/manifold
  # or Yarn: yarn add jsr:@shamanicarts/manifold
  # or Deno: deno add jsr:@shamanicarts/manifold

  # Scaffold a working instrument or effect starter using the local CLI (never queries npmjs.org):
  node ./node_modules/@shamanicarts/manifold/cli.js init . --instrument --web
  # or for an audio effect:
  node ./node_modules/@shamanicarts/manifold/cli.js init . --effect --web
  ```
- **Direct Rust layer (DSP core, all 10 native packs, custom `CustomNode`s, native AccessKit `egui` UI, embedded WebView editor, and CLAP/VST3 plug-in export)** — one umbrella crate on **[crates.io](https://crates.io/crates/manifold-audio)**:
  ```sh
  cargo add manifold-audio --features native,ui,native-gui,editor,clap,vst3
  ```
  `manifold export` automatically pulls `manifold-clap` / `manifold-vst3` from crates.io to compile native plug-ins from any folder with **zero repo clone** (only `rustc`/`cargo` on PATH). *(Offline `.tgz` tarballs are also attached to [GitHub Releases](https://github.com/ShamanicArts/manifold/releases). Do not run bare `npx manifold`, because Manifold is not on npmjs.org.)*

---

## Core Mental Model

Every Manifold `Device` has four clean boundaries:

1. **DSP Graph** — Typed `audio`, `midi`, `control` (CV), `partials`, and `ambisonics` ports connecting built-in Rust primitives (lean core + 11 on-demand `.wasm` packs) or your own custom Rust nodes.
2. **Controls** — Named parameters with explicit ranges, units, scales (`linear`/`log`/`exp`), discrete choices, and optional accessible descriptions/formatters. Every control exports as a first-class DAW host parameter and browser control automatically.
3. **Presets** — Validated snapshots of control values usable via `player.loadPreset()`, `mountDeviceView()`, native plug-in menus, and CLI renders.
4. **Interface** — Either a portable declarative face (`device.present(ui)`) that renders 1:1 in both the browser and native zero-WebView `egui`, **or** a custom web UI (`@shamanicarts/manifold/ui`, React/Solid/Canvas/WebGL, or `device.webView(...)`).

---

## 1. Building a Device (DSP, Controls & Presets)

Use `createInstrument({ id, name, idleSleep: true })` for MIDI instruments or `createEffect({ id, name, idleSleep: true })` for audio processors (effects can also add an optional `fx.input('midi', midi.events)` for vocoders, harmonizers, or sidechain triggers).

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
  idleSleep: true, // sleeps silent voices & dry FX branches automatically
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
    mode: 'lowpass', // discrete parameters accept case-insensitive choice names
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
    cutoff: [
      filter.parameters.cutoff,
      {
        label: 'Cutoff',
        description: 'Low-pass filter cutoff frequency',
        min: 60,
        max: 14000,
        default: 2200,
        unit: 'Hz',
      },
    ],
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

// 3. Top-level controls (ranges, labels & units inherit automatically)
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

// 4. Factory presets (validated immediately against declared ranges)
synth.preset('Glass Electric', { morph: 0.35, cutoff: 2600, resonance: 0.32, echoMix: 0.25, hallMix: 0.22 });
synth.preset('Warm Felt', { morph: 0.1, cutoff: 1100, resonance: 0.18, attack: 0.04, release: 0.9, hallMix: 0.35 });

export default synth;
```

### Key Composition Patterns

- **Discover available DSP nodes & parameter ranges:**
  ```sh
  node ./node_modules/@shamanicarts/manifold/cli.js packs                  # list lean core + 11 on-demand packs
  node ./node_modules/@shamanicarts/manifold/cli.js describe analog-filter # inspect exact ports, ranges, defaults & choices
  ```
- **Nested devices:** Any `Device` drops inside another via `parent.add('delay', myDelayDevice)` and forwards controls cleanly (`parent.control('feedback', delay.controls.feedback)`).
- **Audio-thread macros:** `device.macro('bloom', [[voices.controls.cutoff, 300, 9500], [hall.controls.mix, 0.1, 0.5]])` compiles straight into Rust CV math with zero JS polling.
- **Idle CPU sleep:** Pass `idleSleep: true` (or toggle at runtime with `player.setIdleSleep(true)`) on multi-slot FX racks, poly synths, and multi-track hosts so silent/dry branches sleep automatically.

---

## 2. Designing the Interface

Manifold supports two interface paths. Start with **Path A** if you want instant browser + native plug-in parity; use **Path B** when building a bespoke studio canvas or web app.

### Path A: Portable Face (`device.present(ui)`)

Declare a layout directly on the `Device`. Both `@shamanicarts/manifold/ui` (`mountDeviceView`) and Manifold's zero-WebView native Rust `egui` renderer draw the exact same tree:

```js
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
```

### Path B: Custom Web UI (`@shamanicarts/manifold/ui` or Any Framework)

The UI kit is completely optional — `player.values` keeps reference identity until a control changes (so it plugs straight into React `useSyncExternalStore`, Solid, Svelte, WebGL, or plain DOM).

If you build on `@shamanicarts/manifold/ui`:
- Load Manifold House CSS either via `import { injectManifoldStyles } from '@shamanicarts/manifold/ui/styles'` (works across JSR, Deno, Bun, Vite, and plain browser ESM — call `injectManifoldStyles()` once at startup) or `import '@shamanicarts/manifold/ui/manifold-ui.css'` in CSS-aware bundlers, and add `class="mf-app"` to your root container to get theme-aware slim scrollbars, `user-select: none` on chrome, and `:focus-visible` keyboard outlines automatically.
- Use `applyTheme(...)` across the 28 built-in `THEME_PRESETS` and functional `palette` props (`cyan`, `amber`, `violet`, `pink`, `green`, `blue`).
- Import crisp monochrome SVG icons from `@shamanicarts/manifold/ui/icons` (`iconSvg`, `createIcon`, or `mountButton({ icon: 'play' })`) instead of Unicode emoji.
- Read live DSP telemetry from the audio thread — never fake playheads or meters with `Date.now()`:
  - **Single node:** `await player.readMeters('meterKey', 4)`
  - **Multi-track / multi-slot batch:** `const meters = await player.readMetersBatch({ master: 6, drums: 4, bass: 4 })` (zero-IPC lock-free SAB reads in `prepared` mode, single MessagePort round-trip in `worklet` mode)
  - **Waveforms & scopes:** `await player.readTap('scopeTap', 512)`
  - **Transport playhead:** `player.getTransport()` (64-bit audio-thread PPQ via SAB seqlock)

---

## 3. Running in the Browser (Desktop & Mobile)

```js
import { createAudioSession } from '@shamanicarts/manifold/browser';
import { injectManifoldStyles, mountDeviceView } from '@shamanicarts/manifold/ui';
import synth from './my-synth.js';

injectManifoldStyles();
const session = createAudioSession();

// Pre-fetch and compile WASM packs before the first user click (snappy mobile boot)
session.preload(synth);

// Always boot audio inside a trusted `click`, `touchend`, or `keydown` handler
// (avoid touch `pointerdown`, which Android Chrome does not treat as user activation).
playButton.addEventListener('click', async () => {
  const player = await session.startInstrument(synth);
  mountDeviceView(document.getElementById('app'), synth, player);
});
```

- **Automatic execution modes:** On cross-origin isolated pages (`Cross-Origin-Opener-Policy: same-origin` + `Cross-Origin-Embedder-Policy: require-corp` or `credentialless`), Manifold automatically uses **`prepared` mode** (off-thread graph compiler Worker + lock-free `SharedArrayBuffer` ring + click-free `player.replaceDevice()`). On plain static hosts or iframes without those headers, it transparently falls back to **`worklet` mode** with the same API.
- **Auditioning effects during development:** Mount `mountAuditionBar` from `@shamanicarts/manifold/ui/audition-bar` (passing `onBeforePlay`) to route drum breaks, chord progressions, vocals, or live mic input through your effect without baking test generators into `device.js`.

---

## 4. Inspecting, Rendering & Previewing (`manifold` CLI)

Validate graphs, check audio output deterministically, and preview live before opening a DAW:

```sh
# 1. Static graph + UI audit (disconnected nodes, CSS token typos, a11y checks)
node ./node_modules/@shamanicarts/manifold/cli.js inspect my-synth.js --ui

# 2. Deterministic offline WAV render & acoustic metrics (RMS, peak, NaN, CPU/block)
node ./node_modules/@shamanicarts/manifold/cli.js render my-synth.js --seconds 3 --out test.wav
node ./node_modules/@shamanicarts/manifold/cli.js render my-synth.js --preset "Warm Felt" --json

# 3. Local browser preview (auto free port, WASM MIME types; --isolated enables SAB)
node ./node_modules/@shamanicarts/manifold/cli.js preview my-synth.js --isolated
```

---

## 5. Exporting Native Plug-ins & Custom Rust DSP

### Native DAW Bundles (CLAP, VST3, AUv2, AUv3)

```sh
# Portable package manifest (hostable in Manifold DAW or re-importable)
node ./node_modules/@shamanicarts/manifold/cli.js package my-synth.js --out ./dist-pkg

# Native DAW plug-in bundles (compiles directly against crates.io — zero repo clone required)
node ./node_modules/@shamanicarts/manifold/cli.js export my-synth.js --format clap,vst3 --out ./dist-plugin
```

- **Native GUI (`--editor native`, default):** Draws `device.present(ui)` directly inside the host's native window (`NSView`, `HWND`, X11) via Manifold's CPU-rasterized Rust `egui` client (`manifold-ui` + `manifold-native-gui`) with zero WebView/Chromium/GTK dependency.
- **Custom WebView Face:** Declare `device.webView({ role: 'instrument', source, dependencies, height })` to bundle a custom HTML/Canvas/WebGL UI inside the native plug-in. See [`docs/plugin-export.md`](plugin-export.md).

### Custom Rust DSP Nodes

When built-in primitives aren't enough, implement `CustomNode` against `manifold-node` (`manifold-node-v1`) and compile it to a dynamic `.wasm` module (`export_node_module!`) or link it natively. Custom nodes run across the exact same port as Manifold's official packs. See [`docs/custom-nodes.md`](custom-nodes.md) and [`examples/custom-tape-saturator/`](../examples/custom-tape-saturator/).

---

## 6. Accessibility & Screen-Reader Support

Because Manifold separates a `Device`'s semantic declaration (`controls` + `present(ui)`) from its pixels, accessibility works across every target without per-platform rewrites:

- **DAW Host Parameters (`manifold-clap`, `manifold-vst3`, `manifold-auv3`):** Every declared control exports as a typed native parameter (name, unit, range, discrete choices), working directly with **REAPER + OSARA**, **Logic Pro + VoiceOver**, and **Ableton Live + NVDA**.
- **Web Faces (`@shamanicarts/manifold/ui`):**
  - Core widgets (`mountKnob`, `mountCompactSlider`, `mountDropdown`, `mountToggle`, `mountButton`, `mountXYPad`) and studio canvases (`mountAdsr`, `mountEq`, `mountMseg`, `mountSampleSlicer`, `mountAutomationCurve`, `mountPianoRoll`, `mountPatchbay`) expose ARIA roles, formatted `aria-valuetext`, keyboard stepping, and shared `aria-live` announcements (`@shamanicarts/manifold/ui/a11y`).
  - `mountDeviceView` wraps `ui.group()` in `role="region"` landmarks, wires WAI-ARIA `tablist`/`tab`/`tabpanel` keyboard navigation on `ui.tabs()`, and honors `description`, `valueFormatter`, and `landmark` options declared on your `Device`.
  - `node ./node_modules/@shamanicarts/manifold/cli.js inspect <file> --ui` checks for unlabeled controls/buttons, unfocusable custom ARIA widgets, and missing document `lang`.
- **Native Plug-in Windows (`manifold-ui` + `manifold-native-gui`):** `manifold-ui` emits semantic `AccessKit` tree metadata and action handlers directly from `ProjectView`, and `manifold-native-gui` wires the native OS AccessKit adapters across all three desktop platforms — **macOS** (`accesskit_macos` / VoiceOver), **Windows** (`accesskit_windows` / NVDA & Narrator), and **Linux** (`accesskit_unix` / Orca AT-SPI2) — with full keyboard focus, arrow stepping, fine `Shift` stepping, `Home`/`End`, `Backspace`/`Delete` default reset, and DAW parameter automation gestures. See [`crates/manifold-ui/README.md`](../crates/manifold-ui/README.md).
