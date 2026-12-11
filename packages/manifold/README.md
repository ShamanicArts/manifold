# @shamanicarts/manifold

MIT-licensed Rust/WASM audio DSP engine, Device authoring DSL, and browser/native host runtime.

- **110 real-time-safe Rust DSP processors** compiled to WebAssembly (`manifold_filter.wasm` and `manifold_prepared.wasm` bundled in `runtime/`).
- **One declarative JS/TS Device file** describes DSP graph, parameters, controls, and reactive UI face (`device.present(...)`), with lock-free hot-swapping and atomic rollback on syntax errors.
- **Same Rust engine across browser & DAW:** run in a website, Three.js scene, inline HTML widget, standalone Rust app, or native MIT CLAP / VST3 plug-in.
- **Agent-ready:** ships with [`SKILL.md`](SKILL.md) bundled directly inside the package (`@shamanicarts/manifold/SKILL.md`).

Full documentation, Rust crates (`manifold-core`, `manifold-web`, `manifold-native`, `manifold-services`), and plug-in export scripts live at [github.com/ShamanicArts/manifold](https://github.com/ShamanicArts/manifold).

## Quick Example

```js
import {
  createEffect,
  phaseVocoder,
} from '@shamanicarts/manifold';
import { BrowserDeviceHost } from '@shamanicarts/manifold/browser';

const effect = createEffect({ id: 'spectral-shift', name: 'Spectral Shift' });
const spectral = effect.add('spectral', phaseVocoder);
spectral.configure({ fftOrder: 11 });

export const pitch = effect.control('pitch', spectral.parameters.pitchSemitones, {
  label: 'Pitch',
  min: -12,
  max: 12,
  default: 7,
  unit: 'semitones',
});

effect.connect(effect.inputs.audio, spectral.inputs.audio);
effect.connect(spectral.outputs.out, effect.outputs.audio);
export default effect;

// Mount inside a user gesture:
const ctx = new AudioContext({ latencyHint: 'interactive' });
const host = new BrowserDeviceHost(ctx);
await host.prepare(effect);
host.connectOutput('audio', ctx.destination);
await host.setControl(pitch, 3);
```

## Main Entrypoints

| Import | Purpose |
| --- | --- |
| `@shamanicarts/manifold` | `createDevice`, `createEffect`, `createInstrument`, and all 110 DSP processor definitions |
| `@shamanicarts/manifold/browser` | `BrowserDeviceHost` (cross-origin isolated `SharedArrayBuffer` ring) and `BrowserGraphHost` (`worklet` mode works without COOP/COEP) |
| `@shamanicarts/manifold/live-project` | Live source evaluation, accepted edits, rollback, and portable live-project runtime |
| `@shamanicarts/manifold/graph` | Low-level graph inspection, transformations, and detached Device lowering |
| `@shamanicarts/manifold/analysis` | Offline/worker spectral & waveform analysis utilities |

## Hosting Modes

- **COOP/COEP web apps:** `new BrowserDeviceHost(ctx)` runs the lock-free `SharedArrayBuffer` prepared engine (`manifold_prepared.wasm`) with named stereo audio buses (`connectInput`, `connectOutput`) and `sendMidi('midi', { type: 'noteOn', channel: 0, note: 60, velocity: 104 })`.
- **No COOP/COEP (inline HTML / embedded widgets):** `new BrowserGraphHost(ctx)` (default `execution: 'worklet'`) runs `manifold_filter.wasm` inside an `AudioWorklet` with zero special HTTP headers. See [`SKILL.md`](SKILL.md) for the complete recipe.

## Companion UI Kit

Pair with `@shamanicarts/manifold-ui-web` (`mountProjectView`, `mountCompactSlider`, `mountKeyboard`, `mountControlPanel`) to render the live control surface declared by `device.present((ui, live) => ...)`.

## License

MIT — see [LICENSE](LICENSE).
