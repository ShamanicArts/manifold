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
    "@shamanicarts/manifold/catalog": "/node_modules/@shamanicarts/manifold/catalog.generated.js",
    "@shamanicarts/manifold-ui-web/slider": "/node_modules/@shamanicarts/manifold-ui-web/compact-slider.js"
  }
}
</script>
```

If self-hosting runtime assets elsewhere (or via Blob URLs), pass `{ workletUrl, wasmUrl }` pointing to `worklet-processor.js` and `manifold.wasm`.

## 4. Building Your UI (Any Style Kit + Optional `mountCompactSlider`)

**Manifold is completely UI-agnostic.** Hook `player.setControl(control, value)`, `player.onControl`, `player.noteOn`, and `player.noteOff` into whatever UI technology and visual language fits what the user asked for — bespoke HTML/CSS, SVG rotary knobs, XY pads, animated Canvas scopes, WebGL/Three.js scenes, React/Solid, or minimalist hardware panels. Be creative and let the instrument's identity and the user's brief drive the layout and palette.

`@shamanicarts/manifold-ui-web/slider` (`mountCompactSlider`) is an **optional compact fill-bar widget** when you want quick studio faders. Give different control groups distinct colors when appropriate rather than one monochrome bar everywhere:

```js
import { mountCompactSlider } from '@shamanicarts/manifold-ui-web/slider';

// Give the container element an explicit CSS height (e.g. height: 34px) before mounting.
// style is optional; pass distinct per-section colours to suit your instrument's palette.
const cutoffSlider = mountCompactSlider(document.getElementById('cutoffSlot'), {
  label: 'CUTOFF',
  min: 120,
  max: 12000,
  step: 1,
  value: 1400,
  scale: 'log',
  format: (v) => `${Math.round(v)} Hz`,
  style: { colour: '#a78bfa', bg: '#1b1f26' }, // e.g. lilac for Filter, '#38bdf8' cyan for Mod, '#f59e0b' amber for Arp
});
cutoffSlider.onChange((v) => fxPlayer?.setControl(fx.controls.cutoff, v));
// Handle methods:
//   slider.getValue()              -> current numeric value
//   slider.setValue(v, emit=false) -> update programmatically (pass emit=true to also invoke onChange)
//   slider.setLabel(text) / slider.setStyle({ colour, bg, text? })
//   slider.paint()                 -> call on container resize (initial paint runs automatically on mount)
```

## 5. Interactive Live-Scripting Surfaces (`LiveProjectRuntime`)

Pair `LiveProjectRuntime` (`@shamanicarts/manifold/live-project`) with `BrowserGraphHost` (`execution: 'prepared'`, requires COOP/COEP headers) for off-thread hot-swapping of structural graph edits:
- Read auto-generated slider specs from `runtime.presentation().parameters`.
- Drive parameters with `runtime.request({ operation: ctrl.operation || 'parameter.set', path: ctrl.path, value })`.
- Jump from compiled node IDs to source offsets via `runtime.snapshot().nodeSources[nodeId]`.
- Save portable `.manifold.json` with `runtime.save()`.
