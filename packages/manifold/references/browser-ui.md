# Manifold Browser Hosting, Iframes & UI Reference

## 1. Quickest Browser Hosting (`startInstrument` & `startEffect`)

Call `startInstrument` or `startEffect` inside a **trusted user gesture** (`click` or `pointerdown`). If `AudioContext.resume()` is blocked by browser autoplay policy (e.g., synthetic `.click()`), both helpers reject clearly instead of hanging.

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
1. Serve `.wasm` files with `Content-Type: application/wasm` — `npx manifold preview .` serves `index.html` and `node_modules/` directly with the right MIME types and an automatic free port.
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
    "@shamanicarts/manifold-ui-web/widgets": "/node_modules/@shamanicarts/manifold-ui-web/widgets.js",
    "@shamanicarts/manifold-ui-web/slider": "/node_modules/@shamanicarts/manifold-ui-web/compact-slider.js",
    "@shamanicarts/manifold-ui-web/dropdown": "/node_modules/@shamanicarts/manifold-ui-web/dropdown.js"
  }
}
</script>
<link rel="stylesheet" href="/node_modules/@shamanicarts/manifold-ui-web/project-view.css">
```

Importing `@shamanicarts/manifold-ui-web` or `@shamanicarts/manifold-ui-web/widgets` requires **zero** extra bundler or `acorn` mapping (`acorn` is only loaded when you explicitly import `@shamanicarts/manifold/live-project` or `@shamanicarts/manifold/presentation` for live script editing).

If self-hosting runtime assets elsewhere (or via Blob URLs), pass `{ workletUrl, wasmUrl }` pointing to `worklet-processor.js` and `manifold.wasm`.

## 4. Building Your UI — UI-Agnostic Core, Batteries-Included Manifold House UI Kit

**Manifold is UI-agnostic.** The only architectural boundary Manifold forces is the lock-free Rust/WASM audio graph and monotonic parameter sync (`player.setControl`, `player.onControl`, `player.values`). If the user gives you a visual brief, brand identity, or asks for bespoke hardware/WebGL/React/Solid UI, follow their creative direction completely.

**When the user does NOT specify a custom visual style**, default to the **Manifold House UI Kit** (`@shamanicarts/manifold-ui-web/project-view.css` + `@shamanicarts/manifold-ui-web`) for **every control on the page** — both DSP parameters AND app-level settings (MIDI devices, sync clock, tempo, brightness, channel numbers, toggles, actions). See `references/house-reference.png` for the canonical Manifold visual language.

### Manifold House Style Grammar (`manifold-ui.css` + `widgets.js`)

- **Slate-navy studio cards & crisp canvas widgets:** deep navy canvas `#0b1120`, module cards `#14182b` with `1px solid #35435e` border (`radius: 6px`), dark graph/XY wells `#0d1420` with `#1a1a3a` grid, control bodies `#1e293b`, crisp `4px` widget corners (`2px` on sliders, `3px` on meters), clean `system-ui` typography with tabular numeric readouts.
- **Paired bright-fill / dark-tinted-track palette (`MANIFOLD_PALETTE`):** give each functional group or fader its own color pair so controls scan immediately:
  - `green`:  `{ colour: '#4ade80', bg: '#102317' }`
  - `cyan`:   `{ colour: '#22d3ee', bg: '#08212a' }`
  - `blue`:   `{ colour: '#38bdf8', bg: '#0b1c2e' }`
  - `violet`: `{ colour: '#a78bfa', bg: '#1e1b33' }`
  - `pink`:   `{ colour: '#f472b6', bg: '#2b1020' }`
  - `amber`:  `{ colour: '#fbbf24', bg: '#2b2008' }`
  - `rose`:   `{ colour: '#fda4af', bg: '#2b141b' }`

### Control-to-Primitive Mapping (Never Fall Back to Raw HTML Inputs)

Every primitive below matches Manifold's native `crates/manifold-ui` Rust `egui` renderer 1:1:

| Need | Use this Manifold Widget | Never fall back to |
|---|---|---|
| Continuous or stepped parameter (DSP or app, e.g. Brightness) | `mountCompactSlider` (`.mf-slider`, 24px filled bar + tinted track) | `<input type="range">` |
| Long or dynamic list (MIDI Input/Output, Scale, FX type) | `mountDropdown` (`.mf-dropdown`, 28px canvas dropdown + dark overlay) | Unstyled `<select>` |
| Exclusive mode (2–4 options, e.g. Standalone / MIDI Clock / Link) | `mountSegmented` (`.mf-segmented`, multi-button bar) | `<input type="radio">` |
| Boolean switch (e.g. Overdub, Send MIDI clock, Freeze) | `mountToggle` (`.mf-toggle`, full-fill state button + shadow) | `<input type="checkbox">` |
| Integer / numeric field (Tempo BPM, MIDI ch, First CC, Octave) | `mountNumberBox` (`.mf-numberbox`, flanking `−`/`+` + drag + dblclick type) | `<input type="number">` |
| Command / action button (`default` / `primary` / `accent` / `run` / `danger`) | `mountButton` (`.mf-button`) | Unstyled `<button>` |
| Rotary parameter dial | `mountKnob` (`.mf-knob`, `-135°..+135°` arc + pointer) | Hand-rolled SVG dial |
| 2D morph / filter / modulation surface | `mountXYPad` (`.mf-xypad`, `#0d1420` 4×4 grid + crosshair) | Raw `<canvas>` |
| Live signal level / gain reduction readout | `mountMeter` (`.mf-meter`, peak hold tick) | CSS width div |
| App-level settings card (MIDI, sync, routing, show config) | `mountSettingsPanel` (`.mf-card` composing all widgets above) | Hand-rolled `<form>` |
| Device DSP parameters, presets & keyboard | `mountDeviceView` (`project-view.css`) | Rebuilding sync by hand |

### App-Level Settings + Live Device Face Together

```js
import '@shamanicarts/manifold-ui-web/project-view.css'; // imports manifold-ui.css automatically
import {
  MANIFOLD_PALETTE,
  mountDeviceView,
  mountSettingsPanel,
} from '@shamanicarts/manifold-ui-web';

// 1. App-level settings (MIDI, sync, brightness) using the real Manifold widgets:
const syncPanel = mountSettingsPanel(document.getElementById('sync'), {
  title: 'Sync',
  meta: 'Standalone master',
  accent: MANIFOLD_PALETTE.cyan.colour,
  columns: 2,
  items: [
    { key: 'source', type: 'segmented', label: 'Clock', options: ['Standalone', 'MIDI Clock', 'Link'], value: 0, span: 'full' },
    { key: 'bpm', type: 'number', label: 'Tempo', value: 120, min: 30, max: 300, step: 1, unit: 'BPM' },
    { key: 'sendClock', type: 'toggle', label: 'Send MIDI clock', value: false },
    { key: 'brightness', type: 'slider', label: 'Brightness', min: 0, max: 100, step: 1, value: 85, palette: 'amber', format: (v) => `${Math.round(v)}%`, span: 'full' },
  ],
});
syncPanel.onChange(({ key, value }) => console.log(key, value));

// 2. Device DSP face (presets, grouped sliders/selects/toggles, keyboard, zero-snapback sync):
const view = mountDeviceView(document.getElementById('sound'), synth, player);
```

### Visual Verification Checklist (Before Handing Off a UI)

When building a browser UI in Manifold House Style, open or screenshot the rendered page and compare against `references/house-reference.png`:
1. Zero unstyled native browser controls (`<input type="range">`, raw radios, blue checkboxes, raw number spinners) anywhere on the page.
2. Filled sliders use paired bright fill + dark tinted track colors (`MANIFOLD_PALETTE`).
3. No layout jumps when values change (fixed widget heights, tabular numerals).
4. App-level settings cards match the `#14182b` / `#35435e` Manifold card chrome.

## 5. Interactive Live-Scripting Surfaces (`LiveProjectRuntime`)

Pair `LiveProjectRuntime` (`@shamanicarts/manifold/live-project`) with `BrowserGraphHost` (`execution: 'prepared'`, requires COOP/COEP headers) for off-thread hot-swapping of structural graph edits:
- Read auto-generated slider specs from `runtime.presentation().parameters`.
- Drive parameters with `runtime.request({ operation: ctrl.operation || 'parameter.set', path: ctrl.path, value })`.
- Jump from compiled node IDs to source offsets via `runtime.snapshot().nodeSources[nodeId]`.
- Save portable `.manifold.json` with `runtime.save()`.
