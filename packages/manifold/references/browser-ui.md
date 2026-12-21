# Manifold Browser Hosting, Iframes & UI Reference

## 1. Quickest Browser Hosting (`startInstrument` & `startEffect`)

Call `startInstrument`, `startEffect`, or `createAudioSession().unlock()` inside a **trusted activation gesture** (`click`, `touchend`, or `keydown` — avoid touch `pointerdown`, which Chrome Android does not treat as a user activation). On mobile, call `preloadDevice(device)` on page load so `.wasm` packs compile before the user taps Play, pass `onBeforePlay` to `mountAuditionBar`, and wrap any custom drag canvas with `bindContinuousDrag(el, ...)` / `enableTouchSurface(el)` from `@shamanicarts/manifold-ui-web` so touch drags never get hijacked by page scroll. If `AudioContext.resume()` is blocked by browser autoplay policy (e.g., synthetic `.click()`), `startInstrument` and `startEffect` reject clearly instead of hanging.

```js
import { startInstrument, startEffect } from '@shamanicarts/manifold/browser';
import synth, { cutoff } from './instrument.js';
import fx, { drive } from './effect.js';

// Instrument — standalone (auto-creates AudioContext; player.close() closes that self-created context)
// Returns: { context, values, controls, setControl, setControls, getControl, onControl,
//            noteOn(note, vel?, ch?), noteOff(note, ch?), allNotesOff(ch?), controlChange(cc, value, ch?), pitchBend(0..16383, ch?), close() }
const player = await startInstrument(synth);
await player.setControl(cutoff, 3200);          // a control reference, a name ('cutoff') or a path ('/cutoff')
await player.setControl('mode', 'highpass');    // choice names and true/false for discrete controls
await player.setControls({ cutoff: 1800, resonance: 0.6, waveform: 'saw' }); // one acknowledged batch, returns player.values
player.getControl('cutoff');                    // current accepted value, synchronous
const stop = player.onControl(({ name, value, values }) => render(values)); // returns unsubscribe
await player.noteOn(60, 104);
setTimeout(() => player.noteOff(60), 220);

// Instrument routed through a custom AnalyserNode (options object is 2nd arg; connect analyser -> destination yourself)
const ctx = new AudioContext();
const analyser = ctx.createAnalyser();
analyser.connect(ctx.destination);
const scoped = await startInstrument(synth, { context: ctx, output: analyser });
// When you supply { context }, scoped.close() tears down the worklet host and leaves ctx open — close ctx yourself on Stop.

// Effect — input already owns an AudioContext, so fxPlayer.close() tears down the host and leaves ctx open
// Returns: { context, values, controls, setControl, setControls, getControl, onControl, close() }
const fxPlayer = await startEffect(fx, { input: sourceNode, output: analyser, modules: ['./my_node.wasm'] /* optional dynamic manifold-node-v1 modules */ });
await fxPlayer.setControl(drive, 6.0);
```

`player.values` is a frozen `{ [controlName]: number }` that keeps its identity until a control changes, so it plugs straight into React's `useSyncExternalStore(player.onControl, () => player.values)`, a Solid signal, or a Canvas render loop. `player.controls` holds each control's `{ id, path, label, min, max, default, unit, group, discrete, choices }`; nested Device controls are named by path (`'voice/cutoff'`).

**The device's own face, live, in one call:**

```js
import '@shamanicarts/manifold-ui-web/project-view.css';
import { mountDeviceView } from '@shamanicarts/manifold-ui-web';

const view = mountDeviceView(panelEl, synth, player); // synth.present(ui, live) or its controls by group, + keyboard
// view.update() repaints; view.dispose() unmounts
```

### A desk with several inputs

For a Device with an audio output named `audio`, route by declared input key. Here the third source opens a send. All sources and the optional output share one context. Omitted buses get silence. Use either `input` for the standard audio bus or `inputs` for a map.

```js
const mix = await startEffect(desk, { inputs: { riff, bass, throw: pad }, output: analyser });
```

### Keep a live edit

```js
await player.setControl('cutoff', 3200);
const json = player.toProjectJson();
```

This saves the accepted portable graph including embedded samples, presets and edited targets. Await any pending writes first. A running delay tail, external audio connections and browser callbacks stay with the current host. The same method works on a prepared `BrowserDeviceHost`. Calling it on the authored Device saves the original declaration. To package a player directly, use `createDevicePackage(player, { packageId: 'org.example.keys' })` from `@shamanicarts/manifold/package`.

### Load a sample before the first gesture

```js
import { createInstrument, sampleInstrument } from '@shamanicarts/manifold';
import { loadSample, startInstrument } from '@shamanicarts/manifold/browser';

const keys = createInstrument({ id: 'silk', name: 'Silk' });
const hit = await loadSample('./stab.wav', { label: 'Stab' });
const voice = keys.add(sampleInstrument).sample(hit);
keys.chain(keys.inputs.midi, voice, keys.outputs.audio);
playButton.onclick = async () => {
  const player = await startInstrument(keys);
  await player.noteOn(60, 100);
  stopButton.onclick = () => player.close();
};
```

`loadSample` takes a URL or an encoded ArrayBuffer. It decodes offline at 48 kHz by default. Set `rate` to choose a different decode rate. Mono is duplicated, stereo is interleaved, and wider audio must be mixed down first. Reuse the returned `{ pcm, rate, label }` with multiple processors. The original `.sample(pcm, { rate, label })` form still works.

### Keep the grouping when shortening code

`keys.control('level', voice.parameters.level, { group: 'Sound' })` inherits the parameter label, range, unit when present, and configured value as default (otherwise the processor default). A direct parameter has no implicit UI group. Forwarding a nested control inherits its declared presentation options, including its group, unless overridden.

## 2. Explicit Context & Multi-Bus Routing (`BrowserDeviceHost`)

```js
import { BrowserDeviceHost } from '@shamanicarts/manifold/browser';

const ctx = new AudioContext({ latencyHint: 'interactive' });
await ctx.resume();
const host = new BrowserDeviceHost(ctx);
await host.prepare(synth);
const analyser = ctx.createAnalyser();
host.connectOutput('audio', analyser);
analyser.connect(ctx.destination);

// MIDI messages use camelCase type: 'noteOn' | 'noteOff' | 'allNotesOff' | 'controlChange' | 'pitchBend'
await host.sendMidi('midi', { type: 'noteOn', channel: 0, note: 60, velocity: 104 });
await host.setControl(synth.controls.cutoff, 2800);
```

## 3. Plain Static HTML & Iframes (No Bundler, No COOP/COEP)

`startInstrument`, `startEffect`, and `BrowserDeviceHost` automatically fall back to `worklet` mode (`manifold.wasm` with full declared `signal.io` buses) when `window.crossOriginIsolated === false`.

When serving plain HTML without a bundler:
1. Serve `.wasm` files with `Content-Type: application/wasm` — `./node_modules/.bin/manifold preview .` serves `index.html` and `node_modules/` directly with the right MIME types and an automatic free port.
2. Map bare package specifiers with an import map:

```html
<script type="importmap">
{
  "imports": {
    "@shamanicarts/manifold": "/node_modules/@shamanicarts/manifold/index.js",
    "@shamanicarts/manifold/browser": "/node_modules/@shamanicarts/manifold/browser.js",
    "@shamanicarts/manifold/graph": "/node_modules/@shamanicarts/manifold/graph.js",
    "@shamanicarts/manifold/catalog": "/node_modules/@shamanicarts/manifold/catalog.generated.js",
    "@shamanicarts/manifold-ui-web": "/node_modules/@shamanicarts/manifold-ui-web/index.js",
    "@shamanicarts/manifold-ui-web/theme": "/node_modules/@shamanicarts/manifold-ui-web/theme.js",
    "@shamanicarts/manifold-ui-web/widgets": "/node_modules/@shamanicarts/manifold-ui-web/widgets.js",
    "@shamanicarts/manifold-ui-web/dsp-widgets": "/node_modules/@shamanicarts/manifold-ui-web/dsp-widgets.js",
    "@shamanicarts/manifold-ui-web/analysis-widgets": "/node_modules/@shamanicarts/manifold-ui-web/analysis-widgets.js",
    "@shamanicarts/manifold-ui-web/mixing-widgets": "/node_modules/@shamanicarts/manifold-ui-web/mixing-widgets.js",
    "@shamanicarts/manifold-ui-web/synth-widgets": "/node_modules/@shamanicarts/manifold-ui-web/synth-widgets.js",
    "@shamanicarts/manifold-ui-web/workflow-widgets": "/node_modules/@shamanicarts/manifold-ui-web/workflow-widgets.js",
    "@shamanicarts/manifold-ui-web/sampler-widgets": "/node_modules/@shamanicarts/manifold-ui-web/sampler-widgets.js",
    "@shamanicarts/manifold-ui-web/scope-widgets": "/node_modules/@shamanicarts/manifold-ui-web/scope-widgets.js",
    "@shamanicarts/manifold-ui-web/generative-widgets": "/node_modules/@shamanicarts/manifold-ui-web/generative-widgets.js",
    "@shamanicarts/manifold-ui-web/bind": "/node_modules/@shamanicarts/manifold-ui-web/bind.js",
    "@shamanicarts/manifold-ui-web/grid": "/node_modules/@shamanicarts/manifold-ui-web/grid.js",
    "@shamanicarts/manifold-ui-web/rack": "/node_modules/@shamanicarts/manifold-ui-web/rack.js",
    "@shamanicarts/manifold-ui-web/slider": "/node_modules/@shamanicarts/manifold-ui-web/compact-slider.js",
    "@shamanicarts/manifold-ui-web/dropdown": "/node_modules/@shamanicarts/manifold-ui-web/dropdown.js",
    "@shamanicarts/manifold-ui-web/diegetic": "/node_modules/@shamanicarts/manifold-ui-web/diegetic.js",
    "@shamanicarts/manifold-ui-web/control-panel": "/node_modules/@shamanicarts/manifold-ui-web/control-panel.js",
    "@shamanicarts/manifold-ui-web/icons": "/node_modules/@shamanicarts/manifold-ui-web/icons.js",
    "@shamanicarts/manifold-ui-web/a11y": "/node_modules/@shamanicarts/manifold-ui-web/a11y.js"
  }
}
</script>
<link rel="stylesheet" href="/node_modules/@shamanicarts/manifold-ui-web/project-view.css">
```

Importing `@shamanicarts/manifold-ui-web`, `/theme`, `/widgets`, `/dsp-widgets`, `/analysis-widgets`, `/mixing-widgets`, `/synth-widgets`, `/workflow-widgets`, `/sampler-widgets`, `/scope-widgets`, `/generative-widgets`, `/bind`, `/grid`, `/rack`, `/diegetic`, or `/control-panel` requires **zero** extra bundler or `acorn` mapping (`acorn` is only loaded when you explicitly import `@shamanicarts/manifold/live-project` or `@shamanicarts/manifold/presentation` for live script editing).

If self-hosting runtime assets elsewhere (or via Blob URLs), pass `{ workletUrl, wasmUrl }` pointing to `worklet-processor.js` and `manifold.wasm`.

## 4. Single-View Architecture — Portable House Faces (`device.present`) & Bundled Custom Faces (`device.webView`)

**Manifold is UI-agnostic, AND single-source.** The only architectural boundary Manifold forces is the lock-free Rust/WASM audio graph and monotonic parameter sync (`player.setControl`, `player.onControl`, `player.values`). If the user gives you a visual brief, brand identity, or asks for bespoke hardware/WebGL/React/Solid UI, follow their creative direction completely.

**Always author the primary plug-in face inside `device.js` so Browser AND Native DAW plug-ins (CLAP / VST3 / AUv3) stay 1:1:**

1. **Portable Compositional House UI (`device.theme(idOrOverrides)` + `device.present(ui, live)`):**
   - Renders identically in Browser (`mountDeviceView(el, device, player)`) AND Zero-WebView Native Rust `egui` (`manifold export device.js --editor native`) from **one shared compositional runtime (`ui-compose.js`)** and **one generated token spec (`ui-spec.json` → `ui-spec.generated.js` + `crates/manifold-ui/src/spec_generated.rs`)**.
   - **Theme & per-component styling:** pass a preset name (`'manifold-slate'`, `'studio-charcoal'`, `'eurorack'`, `'daylight-lab'`, `'phosphor'`) OR a custom token override object (`device.theme({ base: 'manifold-slate', canvas: '#...', panel: '#...', accent: '#...', cardRadius: 5, palette: { cyan: '#...' } })`), plus `style: { accent, background, text, border, radius, padding, gap, height, width, fontSize, align }` on any container or leaf primitive — applied 1:1 in both Browser and Rust `egui`.
   - **Compositional layout containers on `ui`:** `ui.group(title, fn, { span: 'full' | 1, columns, gap, palette, style })`, `ui.row(fn, { gap, align, weights, style })`, `ui.column(fn, { gap, style })`, `ui.grid(fn, { columns, gap, style })`, `ui.tabs([{ id, label, build }], { defaultTab, palette, style })`.
   - **Leaf controls & DSP/playable primitives on `ui`:** `ui.control` / `ui.slider`, `ui.knob`, `ui.fader`, `ui.donut`, `ui.toggle`, `ui.segmented`, `ui.dropdown`, `ui.numberbox`, `ui.xypad`, `ui.meter`, `ui.button` (action or MIDI pad via `notes: [...]`, `sublabel`, `badge`, `hint`), `ui.adsr`, `ui.eq`, `ui.spatialPanner`, `ui.stepGrid`, `ui.scope`, `ui.spectrum`, `ui.vectorscope`, `ui.loudness`, `ui.filterResponse`, `ui.curve`, `ui.keyboard`, `ui.label`.
   - **Composed House widgets on `ui` (derived once from the leaf primitives above — zero duplicate Rust monoliths):** `ui.chordPads(...)`, `ui.performanceDeck(...)`, `ui.channelStrip(...)`, `ui.transportBar(...)`, `ui.macroBar(...)`, `ui.drumPads(...)`, `ui.lfoView(...)`, `ui.transferPlot(...)`, `ui.modMatrix(...)`.
   - Both Browser and Native plug-ins support live presets, A/B compare, live theme switching, real-time stereo audio scope/FFT/vectorscope telemetry, and playable MIDI from composed pads and keyboards into the audio thread.
2. **Opt-in Custom Web / Canvas / 3D Face (`device.webView({ role, height, dependencies, layout, source })`):**
   - Use ONLY when opting into external web technologies (Three.js, bespoke CSS/SVG/Canvas, diegetic 3D artwork like `packages/manifold/examples/orbit.js`) that should ship inside exported CLAP/VST3/AUv3 plug-ins (`manifold export device.js --editor auto` / `--editor webview`).
   - All `@shamanicarts/manifold-ui-web` subpaths (`/theme`, `/widgets`, `/dsp-widgets`, `/analysis-widgets`, `/mixing-widgets`, `/synth-widgets`, `/workflow-widgets`, `/sampler-widgets`, `/scope-widgets`, `/generative-widgets`, `/daw-widgets`, `/chord-pads`, `/grid`, `/rack`, `/bind`, `/control-panel`, `/diegetic`, `/composition-view`) and `three` are resolved offline through `web/editor-modules.js` and bundled into the plug-in.
3. **Standalone browser apps (`index.html`):**
   - If you are building a standalone browser page that is NOT exported as a native plug-in (or wrapping an app-level MIDI/sync shell around `mountDeviceView`), default to the **Manifold UI Kit** (`@shamanicarts/manifold-ui-web/project-view.css` + `@shamanicarts/manifold-ui-web`) for **every control on the page**. Never mix unstyled browser `<input type="range">`, raw radios/checkboxes, raw `<input type="number">`, or unstyled `<select>` elements alongside Manifold widgets.

### Unified ThemeTokens & Skin Packs (`theme.js` / Rust `manifold_ui::theme`)

Every Manifold widget (CSS chrome AND Canvas renderers, mirrored in Rust `crates/manifold-ui/src/theme.rs`) reads from a live `ManifoldTheme` token layer plus optional per-primitive skin renderer hooks (`theme.renderers`):

- **28 built-in contrast-audited themes** (`THEME_PRESETS`, grouped by `category`: `'studio'`, `'hardware'`, `'editor'`, `'editorial'`, switchable live via `applyTheme(document.documentElement, id)` or scoped to any container):
  - **Studio:** `'manifold-slate'` *(default)*, `'studio-charcoal'`, `'daylight-lab'`, `'phosphor'`.
  - **Hardware:** `'eurorack'` (tactile skeuomorphic pack via `theme.renderers`), `'mpc-cream'` (off-white shell + dark backlit LCD well), `'dub-plate'`, `'neve-console'`, `'vfd-rack'`.
  - **Code Editor:** `'tokyo-night'`, `'synthwave'`, `'dracula'`, `'monokai'`, `'gruvbox'`, `'nord'`, `'cyberpunk'`, `'solarized-dark'`, `'solarized-light'`, `'palenight'`, `'one-dark-pro'`, `'kanagawa'`, `'rose-pine'`, `'ember'`, `'everforest'`.
  - **Editorial / Brand:** `'braun-field'`, `'risograph'`, `'arrakis-sand'`, `'stilltent-night'`.
- **Full general CSS custom properties** emitted automatically by `applyTheme()`:
  - Surfaces & borders: `--mf-bg`, `--mf-surface`, `--mf-surface-alt`, `--mf-surface-elevated`, `--mf-surface-well`, `--mf-control`, `--mf-control-hover`, `--mf-control-active`, `--mf-border`, `--mf-border-subtle`, `--mf-border-strong`, `--mf-grid`.
  - Surface-aware ink: `--mf-text`, `--mf-text-muted`, `--mf-text-dim`, `--mf-well-text`, `--mf-well-text-muted`, `--mf-accent-text`, `--mf-well-accent`, `--mf-ink-inverse`, `--mf-accent-ink`.
  - Interaction & elevation: `--mf-accent`, `--mf-accent-alt`, `--mf-accent-soft`, `--mf-accent-glow`, `--mf-selection`, `--mf-selection-border`, `--mf-focus`, `--mf-shadow`, `--mf-shadow-lg`.
  - Full 7-color semantic palette + track backgrounds: `--mf-blue`, `--mf-cyan`, `--mf-violet`, `--mf-pink`, `--mf-amber`, `--mf-green`, `--mf-red`, `--mf-palette-*`, `--mf-*-bg`, plus status aliases `--mf-live`, `--mf-warn`, `--mf-err`.
  - Audio visualization tokens: `--mf-meter-low`, `--mf-meter-mid`, `--mf-meter-hot`, `--mf-band-low`, `--mf-band-mid`, `--mf-band-high`.
- **Custom themes & skeuomorphic skins:** derive/register custom themes via `createTheme(base, overrides)` / `registerTheme(id, spec)` or plug in custom `renderers: { slider, knob, toggle, button }` without reimplementing pointer capture, keyboard navigation, accessibility, or monotonic DSP sync. Use `contrastInk(bgHex, theme)` / `isLightColor(hex)` when drawing text on arbitrary colored surfaces.
- **Layout craft:** give the instrument's primary interactive focus (pad surface, sequencer, XY/visualizer, synth deck) the hero footprint; tile panels tightly (`var(--mf-gutter)`) instead of floating rounded boxes in empty voids; tuck low-frequency setup into `mountTabs`.

### Complete Primitive Catalog (Never Fall Back to Raw HTML Inputs)

| Need | Use this Manifold Widget | Never fall back to |
|---|---|---|
| Continuous or stepped parameter (DSP or app) | `mountCompactSlider` (`.mf-slider`, `palette`, optional `modDepth` / `setModulation(depth, colour?)` rim bar) | `<input type="range">` |
| Long or dynamic list (MIDI ports, Scale, Wave, Theme) | `mountDropdown` (`.mf-dropdown`, canvas trigger + scrollable overlay) | Unstyled `<select>` |
| Exclusive compact bar (2–4 modes, pattern banks) | `mountSegmented` (`.mf-segmented`) | `<input type="radio">` |
| Explicit radio group with indicator dots | `mountRadio` (`.mf-radio`) | `<input type="radio">` |
| Boolean switch (Run, Follow, Oversample, Hold) | `mountToggle` (`.mf-toggle`, distinct `led` / `switch` / `fill` indicator) | `<input type="checkbox">` |
| Integer / numeric field (BPM, MIDI ch, Voices, Octave) | `mountNumberBox` (`.mf-numberbox`, flanking `−`/`+` + vertical drag + wheel) | `<input type="number">` |
| Command / action button (`default` / `primary` / `accent` / `danger`) | `mountButton` (`.mf-button`) | Unstyled `<button>` |
| Rotary parameter dial (arc or Eurorack knurled dial) | `mountKnob` (`.mf-knob`, optional wavetable synth `modDepth` / `setModulation(depth, colour?)` outer modulation ring) | Hand-rolled SVG dial |
| Circular / annular looper waveform + scrub playhead | `mountDonut` (`.mf-donut`) | Raw `<canvas>` |
| 2D morph / filter / modulation surface | `mountXYPad` (`.mf-xypad`, 4×4 grid + crosshair) | Raw `<canvas>` |
| Live peak-hold level / gain-reduction meter | `mountMeter` (`.mf-meter`) | CSS width div |
| Compact bottom-underlined settings / tool tabs | `mountTabs` (`.mf-tabs-wrap` + `bare: true` panels) | Hand-rolled tab divs |
| Composed app-level settings panel | `mountSettingsPanel` (composes all controls above) | Hand-rolled `<form>` |
| Interactive ADSR envelope graph | `mountAdsr` (`@shamanicarts/manifold-ui-web/dsp-widgets`) | Static SVG envelope |
| Interactive multi-band parametric EQ curve | `mountEq` / `mountFilterResponse` | Raw `<canvas>` |
| Live LFO waveform / phase visualizer | `mountLfo` (`dsp-widgets`) | Raw `<canvas>` |
| Sample / oscilloscope waveform display + scrub | `mountWaveform` (`dsp-widgets`) | Raw `<canvas>` |
| Waveshaper / saturation / CV transfer curve | `mountCurve` (`dsp-widgets`) | Raw `<canvas>` |
| Playable N×M pad surface (Launchpad / MPC hero) | `mountPadGrid` (`dsp-widgets`, glide/pointer play + mode/side rings) | Hand-rolled grid divs |
| Polyphonic step sequencer grid | `mountStepGrid` (`dsp-widgets`, paint-drag + playhead highlight) | Hand-rolled table |
| Real-time FFT spectrum / spectrogram waterfall | `mountSpectrum` (`analysis-widgets`, `'fft'\|'waterfall'\|'split'`, peak hold, Hz/Note/dB crosshair) | Raw `<canvas>` |
| Stereo phase goniometer + correlation meter | `mountVectorscope` (`analysis-widgets`, Lissajous M/S cloud + `-1..+1` phase bar) | Raw `<canvas>` |
| Scrolling compressor / limiter dynamics history | `mountDynamicsHistory` (`analysis-widgets`, scrolling input + GR trace + draggable threshold) | Raw `<canvas>` |
| Long-throw vertical IEC console fader + stereo meter | `mountFader` (`mixing-widgets`, `-∞..+12 dB` IEC law, `dbToFaderNorm`/`faderNormToDb`, Shift-fine, dbl-click 0 dB) | Rotated `<input type="range">` |
| 2D acoustic room & early-reflection spatial panner | `mountSpatialPanner` (`mixing-widgets`, multi-source drag, wheel spread, first-order wall bounces) | Raw `<canvas>` |
| Modulation routing matrix | `mountModMatrix` (`synth-widgets`, enable/source/bipolar-depth/target rows + add/remove) | Hand-rolled table |
| Multi-segment curve envelope (MSEG) | `mountMseg` (`synth-widgets`, add/delete points, tension diamonds, grid snap, loop brackets) | Raw `<canvas>` |
| 3D isometric wavetable ribbon viewer + morph scrub | `mountWavetableView` (`synth-widgets`, drag to morph active slice, harmonic bank synthesis) | Raw `<canvas>` |
| Granular cloud & multi-slice waveform viewer | `mountGranularView` (`synth-widgets`, draggable L/R loop brackets, spray window, live grain particles) | Raw `<canvas>` |
| Compact interactive MIDI piano roll + velocity lane | `mountPianoRoll` (`workflow-widgets`, click-add, drag move/resize, velocity stems, playhead) | Hand-rolled grid |
| Modular Eurorack jack-cable patchbay | `mountPatchbay` (`workflow-widgets`, Audio/CV/Gate/Clock hex jacks, gravity-draped cubic bezier cables) | Hand-rolled SVG |
| Commercial top preset bar (Prev/Next, Search, A/B, Undo) | `mountPresetBar` (`workflow-widgets`, category search drawer, A/B compare & copy, undo/redo, dirty `*`) | Raw `<select>` |
| Playable 2-octave instrument keyboard (mouse + QWERTY) | `mountKeyboard` (`index.js` + `manifold-ui.css` horizontal layout) | Hand-rolled key divs |
| Transient beat slicer & chop marker editor | `mountSampleSlicer` (`sampler-widgets`, draggable slice diamonds, dbl-click add/remove, click trigger) | Raw `<canvas>` |
| 2D Pitch × Velocity multisample keyzone map | `mountKeyzoneMap` (`sampler-widgets`, draggable zones, edge resize, root-key pins, live hit dot) | Hand-rolled grid |
| 4×4 MPC/TR drum machine pad rack | `mountDrumRack` (`sampler-widgets`, mini transient waveforms, velocity pads, choke tags, M/S micro-pills) | Hand-rolled buttons |
| Zero-crossing pitch-locked triggered oscilloscope | `mountOscilloscope` (`scope-widgets`, A/B ghost trace, trigger marker, wheel zoom, click freeze) | Raw `<canvas>` |
| Broadcast LUFS & True-Peak loudness meter | `mountLoudnessMeter` (`scope-widgets`, ITU-R BS.1770 M/S/I/TP bars, LRA, scrolling target history) | CSS meter bars |
| Log-frequency Bode Magnitude/Phase & FDN RT60 plot | `mountTransferPlot` (`scope-widgets`, dual `'bode'\|'rt60'` modes) | Raw `<canvas>` |
| Swipeable 32/64-partial additive harmonic drawbars | `mountHarmonicEditor` (`generative-widgets`, live single-cycle preview + Saw/Odd/Even/Organ presets) | Raw `<canvas>` |
| Concentric Euclidean polyrhythmic ring sequencer | `mountEuclidean` (`generative-widgets`, Bjorklund `computeEuclidean`, geometric chords, click rotate, wheel pulses) | Raw `<canvas>` |
| Playable isomorphic 4ths / Tonnetz harmonic lattice | `mountHarmonicGrid` (`generative-widgets`, scale highlight + pointer glide play) | Hand-rolled grid |
| Horizontal drag-reorder signal-flow module chain strip | `mountChainRack` (`generative-widgets`, bypass LEDs, wet/dry bars, inter-stage micro-meters + tap probe dots) | Hand-rolled cards |
| Reusable Euro Grid / free snap-to-cell layout surface | `mountGridSurface` (`grid`, drag-move + corner-stretch `colSpan × rowSpan`, `'push'` & `'strict'` packing) | Hand-rolled drag grid |
| Composable multi-module Rack UI (Strip ↔ Euro Grid) | `mountRack` (`rack`, pairs with `createRack`, live Strip/Grid & Push/Strict switch, auto-faces, tap probe) | Hand-rolled rack shell |
| One-line reactive bindings & live audio tap probes | `createBindings(player)` (`bind`: `ui.control`, `ui.adsr`, `ui.xy`, `ui.fader`, `ui.presetBar`, `ui.tap`) | Manual `onControl`/rAF glue |
| Scale-aware keyboard (highlight or fold to scale) | `mountKeyboard` (`root`, `scale`, `scaleMode: 'off'\|'highlight'\|'fold'`, proportional black keys) | Hand-rolled key divs |
| Color-coded scale chord pad grid & Keyboard ↔ Pads deck | `mountChordPads` & `mountPerformanceDeck` (`chord-pads`, Root/Scale/Chord Set, Roman degrees, QWERTY + hold refcounting) | Hardcoded chord buttons |
| Automatic Device face (presets, grouped controls, keyboard) | `mountDeviceView` (`project-view.css`) | Rebuilding sync by hand |

### Diegetic Artwork & Projected 3D Panels (Already Built-In)

When an artist wants a **bespoke painted, skeuomorphic, or 3D instrument face** (like the bundled Orbit example), `@shamanicarts/manifold-ui-web` ships the renderer-neutral bridge:
- **`@shamanicarts/manifold-ui-web/diegetic`:** `imagePixelPoint(x, y, imgW, imgH, worldW, worldH)`, `imagePixelRect(...)`, and `followTelemetry(current, target, dt, response)` map painted artwork pixel anchors onto world-space interactive controls bound to graph parameters.
- **`@shamanicarts/manifold-ui-web/control-panel`:** `mountControlPanel` + `placeProjectedPanel(el, corners, { width, height })` project live accessible Manifold controls onto an angled 3D/artwork panel via CSS `matrix3d` homography.

### Quick Example: Theme + Settings + Live Device Face

```js
import '@shamanicarts/manifold-ui-web/project-view.css';
import {
  applyTheme,
  mountDeviceView,
  mountSettingsPanel,
  mountTabs,
} from '@shamanicarts/manifold-ui-web';

// Optional: pick any built-in theme ('manifold-slate' | 'studio-charcoal' | 'eurorack' | 'daylight-lab' | 'phosphor')
applyTheme(document.documentElement, 'studio-charcoal');

const tabs = mountTabs(document.getElementById('settings'), {
  tabs: [{ key: 'sync', label: 'Sync' }, { key: 'midi', label: 'MIDI' }],
  active: 'sync',
});
mountSettingsPanel(tabs.getPanel('sync'), {
  bare: true,
  columns: 2,
  items: [
    { key: 'source', type: 'segmented', options: ['Internal', 'MIDI', 'Link'], value: 0, span: 'full' },
    { key: 'bpm', type: 'number', label: 'BPM', value: 124, min: 40, max: 240, step: 1 },
    { key: 'sendClock', type: 'toggle', label: 'Send clock', value: false },
  ],
});

const view = mountDeviceView(document.getElementById('sound'), synth, player);
```

### Hardware Faceplate, Not a Webpage (Strict Craft & Design Opinions)

Unless the user explicitly asks for written documentation, lore, or a tutorial overlay, treat an instrument or effect UI as a **hardware/DAW faceplate**, not a generic web dashboard:
- **Prefer `device.present(ui, live)` first** (and run `./node_modules/.bin/manifold inspect device.js --propose-layouts` to start from a balanced, prose-free chassis that renders 1:1 in Browser and Native `egui`).
- **Use `.mf-app` on the root/body element:** `manifold-ui.css` automatically applies `user-select: none` (while keeping text inputs selectable), themed slim scrollbars (`scrollbar-width: thin` + `::-webkit-scrollbar`), and `:focus-visible` keyboard outlines. Never let dragging near knobs or plugin headers highlight text.
- **Use exact `--mf-*` CSS tokens and functional `palette` props:** Always reference the real token names from `theme.js` (`--mf-bg`, `--mf-surface`, `--mf-surface-alt`, `--mf-surface-elevated`, `--mf-surface-well`, `--mf-control`, `--mf-border`, `--mf-radius-card`, `--mf-radius-control`, `--mf-font`, `--mf-mono` — **never** invent `--mf-surface-panel` or `--mf-radius-panel`, which silently break light/dark theme switching). Color-code functional sections with `palette: 'cyan' | 'amber' | 'violet' | 'pink' | 'green' | 'blue'` instead of making every knob monochrome `--mf-accent`.
- **Never put color emoji in plugin UI, theme labels, or buttons:** Developers do not ship `☀`, `❄`, `🎲`, `🔒`, `✂`, or `🎛` emoji in instruments or theme dropdowns. Use monochrome geometric SVG icons from **`@shamanicarts/manifold-ui-web/icons`** (`iconSvg`, `createIcon`, `drawIcon`, or `mountButton(el, { icon: 'dice' })`) or concise text labels.
- **No `border-radius: 999px` pill/bubble button slop:** Respect `--mf-radius-control` (`2–4px`) and `--mf-radius-card` (`3–6px`). Reserve `border-radius: 50%` strictly for rotary dials and tiny status LEDs. Never squash knobs into `< 36px` slots.
- **Never fake audio-thread playheads or meters with `Date.now()`:** Drive playheads, scopes, and level meters from real Rust/WASM telemetry (`host.getTransport()`, `host.readMeters(...)`, `host.readTap(...)`). Enable `idleSleep: true` on multi-slot FX chains and multi-track hosts.
- **Accessibility is first-class:** `mountKnob`, `mountCompactSlider`, `mountDropdown`, and `mountPresetBar` expose `aria-valuetext`, keyboard shortcuts (`Arrow`, `PageUp/Down`, `Home/End`, `Backspace` reset, `Escape`), modal focus traps, and `aria-live` announcements via `@shamanicarts/manifold-ui-web/a11y` (`createAnnouncer`, `bindDialogFocus`). Add `aria-label` to any custom button/canvas.
- **Keep faceplates prose-free by default:** avoid unsolicited explanatory paragraphs under preset bars or control cards (`"Use the preset drawer to..."`, `"Every voice runs..."`), bulleted `SIGNAL CHAIN` recaps used to pad a short column, and website `<footer>` banners enumerating widgets or specs. Concise technical labels (`CUTOFF`, `480 Hz`, `FDN 4.5s`) carry the faceplate.
- **Balance uneven columns structurally, not with text or `margin-top: auto` voids:** if one group has 2–3 controls next to an 8-control group, pair it with a compact live visualizer (`ui.scope`, `ui.meter`, `ui.adsr`) in the same column or run it as a full-width horizontal control strip (`columns: 3`).
- **Keep controls high in the viewport:** dock passive scopes/FFT in a side rail or keep them compact rather than letting tall monitors push primary controls below the fold.
- **Keep label ink legible across bright track fills** (avoid white text directly over bright amber/yellow slider fills).

### Visual Verification Checklist (Before Handing Off a UI)

1. Run **`./node_modules/.bin/manifold inspect <device.js | index.html | dir> --ui`** (pure zero-browser Node, `< 10 ms`) to inspect the compact semantic `<svg>` wireframe, area breakdown, column imbalance ratio, dead voids, and advisory hints (`faceplate-prose`, `bullet-spec-list`, `footer-chrome`, `dead-void`, `column-imbalance`, `raw-html-control`, `unknown-mf-css-token`, `ui-emoji-in-chrome`, `pill-radius-overuse`, `missing-user-select-none`, `touch-pointerdown-audio`, `missing-touch-action`).
2. Zero unstyled native browser controls (`<input type="range">`, raw radios, blue checkboxes, raw number spinners) anywhere on the page.
3. Toggles are visually distinct from momentary action buttons (`led` / `switch` vs push button).
4. Panels form a tight cohesive chassis with deliberate gutters — hero playable/DSP surfaces get hero space, config lives in compact tabs.
5. No layout jumps when values change (fixed widget heights, tabular numerals).

## 5. Interactive Live-Scripting Surfaces (`LiveProjectRuntime`)

Pair `LiveProjectRuntime` (`@shamanicarts/manifold/live-project`) with `BrowserGraphHost` (`execution: 'prepared'`, requires COOP/COEP headers) for off-thread hot-swapping of structural graph edits:
- Read auto-generated slider specs from `runtime.presentation().parameters`.
- Drive parameters with `runtime.request({ operation: ctrl.operation || 'parameter.set', path: ctrl.path, value })`.
- Jump from compiled node IDs to source offsets via `runtime.snapshot().nodeSources[nodeId]`.
- Save portable `.manifold.json` with `runtime.save()`.
