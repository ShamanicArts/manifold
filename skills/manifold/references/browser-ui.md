# Manifold Browser Hosting, Iframes & UI Reference

## 1. Quickest Browser Hosting (`startInstrument` & `startEffect`)

Call `startInstrument` or `startEffect` inside a **trusted user gesture** (`click` or `pointerdown`). If `AudioContext.resume()` is blocked by browser autoplay policy (e.g., synthetic `.click()`), both helpers reject clearly instead of hanging.

```js
import { startInstrument, startEffect } from '@shamanicarts/manifold/browser';
import synth, { cutoff } from './instrument.js';
import fx, { drive } from './effect.js';

// Instrument — standalone (auto-creates AudioContext; player.close() closes that self-created context)
// Returns: { context, noteOn(note, vel?), noteOff(note), setControl(controlRef, value), close() }
const player = await startInstrument(synth);
await player.setControl(cutoff, 3200);          // pass the typed control handle (or synth.controls.cutoff), NOT a string path
await player.noteOn(60, 104);
setTimeout(() => player.noteOff(60), 220);

// Instrument routed through a custom AnalyserNode (options object is 2nd arg; connect analyser -> destination yourself)
const ctx = new AudioContext();
const analyser = ctx.createAnalyser();
analyser.connect(ctx.destination);
const scoped = await startInstrument(synth, { context: ctx, output: analyser });
// When you supply { context }, scoped.close() tears down the worklet host and leaves ctx open — close ctx yourself on Stop.

// Effect — input already owns an AudioContext, so fxPlayer.close() tears down the host and leaves ctx open
// Returns: { context, setControl(controlRef, value), close() }
const fxPlayer = await startEffect(fx, { input: sourceNode, output: analyser });
await fxPlayer.setControl(drive, 6.0);
```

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

`startInstrument`, `startEffect`, and `BrowserDeviceHost` automatically fall back to `worklet` mode (`manifold_filter.wasm` with full declared `signal.io` buses) when `window.crossOriginIsolated === false`.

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

If self-hosting runtime assets elsewhere (or via Blob URLs), pass `{ workletUrl, wasmUrl }` pointing to `filter-processor.js` and `manifold_filter.wasm`.

## 4. Building Your UI (Bespoke UI vs. Optional `mountCompactSlider`)

**Manifold is UI-agnostic.** Drive `player.setControl(ref, value)`, `player.noteOn`, and `player.noteOff` from whatever front-end fits the instrument and the user's aesthetic — bespoke HTML/CSS, SVG knobs, Canvas scopes, WebGL/Three.js scenes, or React/Solid.

`@shamanicarts/manifold-ui-web/slider` (`mountCompactSlider`) is an **optional house-style utility** for fast, compact studio fill-bar faders — use it when it fits, or adapt/replace it freely when the user asks for a custom look:

```js
import { mountCompactSlider } from '@shamanicarts/manifold-ui-web/slider';

// Give the container element an explicit CSS height (e.g. height: 34px) before mounting.
// style is optional (defaults to Manifold blue on dark slate); initial paint runs automatically on mount, call .paint() on resize.
const slider = mountCompactSlider(document.getElementById('cutoffSlot'), {
  label: 'CUTOFF',
  min: 120,
  max: 12000,
  step: 1,
  value: 1400,
  scale: 'log',
  format: (v) => `${Math.round(v)} Hz`,
  style: { colour: '#6e9cd2', bg: '#1b1f26' },
});
slider.onChange((v) => fxPlayer?.setControl(fx.controls.cutoff, v));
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
