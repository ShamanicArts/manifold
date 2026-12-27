# @shamanicarts/manifold

MIT-licensed Rust/WASM audio DSP engine, Device authoring DSL, and browser/native host runtime.

- **Lean Rust/WASM core (`manifold.wasm`, 41 generic function exports + memory) + 11 modular dynamic packs (`runtime/packs/manifold-{fx,synth,spatial,daw,compose,spectral,main,sampler,looper,tape,analysis}.wasm`)**: 178 real-time-safe DSP primitives exposed across the JS catalog, built on 55 core Rust kernels (182 generated port-catalog entries including 4 structural graph nodes), loaded automatically on demand via `manifold-node-v1`, plus standalone external custom `.wasm` nodes (`modules: ['./my_node.wasm']`). Run `manifold packs` to inspect every module.
- **One declarative JS/TS Device file** describes DSP graph, parameters, controls, MPE polyphony (`poly`), modular racks (`createRack`), presets, and reactive UI face (`device.present(...)`), with lock-free hot-swapping and atomic rollback on syntax errors.
- **Same Rust engine across browser & DAW:** run in a website, Three.js scene, inline HTML widget, standalone Rust app, or native MIT **CLAP, VST3, AUv2, and macOS AUv3** plug-in.
- **Agent-ready:** ships with [`SKILL.md`](SKILL.md) bundled directly inside the package (`@shamanicarts/manifold/SKILL.md`).
- **Blood (experimental):** Manifold's experimental Blood adapter lives in `crates/manifold-blood` (requires an external `blood` compiler / `BLOOD_BIN`); scaffold a `manifold-node-v1` node with `manifold init <dir> --blood` and build it with `manifold build <dir>`.

Full documentation, Rust crates on **[crates.io](https://crates.io/crates/manifold-audio)** (`manifold-audio`, `manifold-core`, `manifold-ui`, `manifold-native-gui`, `manifold-native`, `manifold-services`), and plug-in export scripts live at [github.com/ShamanicArts/manifold](https://github.com/ShamanicArts/manifold).

## Install (Not on npmjs.org)

Install the `manifold` CLI (self-contained, zero npmjs.org):

```sh
# macOS / Linux:
curl -fsSL https://raw.githubusercontent.com/ShamanicArts/manifold/main/install.sh | sh

# Cross-platform / Windows (zero npmjs.org):
npm i -g https://github.com/ShamanicArts/manifold/releases/latest/download/manifold.tgz

# Deno (straight from JSR):
deno install -gA -n manifold jsr:@shamanicarts/manifold/cli
```

Or add the unified library package to an existing JS/TS project from **[JSR](https://jsr.io/@shamanicarts/manifold)** (includes the Rust/WASM engine, all 11 DSP packs, and the entire UI kit under `@shamanicarts/manifold/ui*`; regular `npm update` / `pnpm update` / `yarn up` / `bun update` work normally):

```sh
npx jsr add @shamanicarts/manifold
# or pnpm: pnpm add jsr:@shamanicarts/manifold
# or Bun:  bunx jsr add --bun @shamanicarts/manifold
# or Yarn: yarn add jsr:@shamanicarts/manifold
# or Deno: deno add jsr:@shamanicarts/manifold
```

## Play an instrument on a website

Export a Device from `keys.js`. The same declaration works in a native host.

```js
import { createInstrument, voiceSynth } from '@shamanicarts/manifold'

const keys = createInstrument({ id: 'keys', name: 'Keys' })
const voice = keys.add('voice', voiceSynth)
keys.connect(keys.inputs.midi, voice.inputs.midi)
keys.connect(voice.outputs.out, keys.outputs.audio)
export default keys
```

On a [cross-origin isolated page](#hosting-modes), call the helper once from a button click. Use the same player for subsequent notes.

```js
import keys from './keys.js'
import { startInstrument } from '@shamanicarts/manifold/browser'

// Inside your start button's click handler
const synth = await startInstrument(keys)
await synth.noteOn(60, 100)
setTimeout(() => synth.noteOff(60), 500)
```

Call `await synth.close()` when removing the instrument. If you supplied an existing context or output node, the context stays open. Otherwise the player closes the context it created. A failed start releases its resources too.

### Use your own graphics

If your page already has an AudioContext, pass an analyser as the output when starting the instrument. Manifold uses its context. Read the samples in your draw loop to animate a canvas, a WebGPU scene or a meter.

```js
const meter = context.createAnalyser()
meter.connect(context.destination)
const synth = await startInstrument(keys, { output: meter })
const samples = new Float32Array(meter.fftSize)

function frame() {
  meter.getFloatTimeDomainData(samples)
  draw(samples)
  requestAnimationFrame(frame)
}
frame()
```

### Run an effect

Pass an existing Web Audio source as `input`. The default output is that source's context destination. You can also pass an `output` in the same context. Your application owns the source and any other routes.

```js
import { startEffect } from '@shamanicarts/manifold/browser'
import shift, { pitch } from './shift.js'

const fx = await startEffect(shift, { input: source })
await fx.setControl(pitch, 3)
```

The effect module `shift.js` exports the same control reference used by the website.

```js
import { createEffect, phaseVocoder } from '@shamanicarts/manifold'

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
```

Both helpers accept `{ modules: ['./my_node.wasm'] }` for dynamic custom Rust `.wasm` nodes, plus optional runtime URL overrides (`wasmUrl`, `workletUrl`, `preparedWasmUrl`). Use `BrowserDeviceHost` directly for custom port names or additional buses. Use `BrowserGraphHost` for live project replacement.

## Bring a Device face into a DAW

Declare an instrument UI on the Device with `device.webView({ role: 'instrument', source, dependencies, height, layout })`. The source is an ES module whose default factory returns `mount(element, api)`. Return a synchronous instance with `dispose()` and optionally `update(state)`. Read `api.value('/pitch')`, write with `api.set('/pitch', hz)` or `api.setBatch(edits)`, and let host updates refresh the view. A visual-only face (`role: 'visual'`, the default) appears alongside generated controls.

```sh
manifold package my-device.js --out ./my-pkg
manifold export ./my-pkg/export.json --out ./my-plugin
```

The CLI also takes the Device module directly. Install the entire output including companion files. The editor runs offline with the packaged view and pinned Three.js and control-panel modules. Unsupported imports fail at export. Only export trusted view code. The plug-in uses the face compiled into the product when loading DAW presets.

Use `createDevicePackage(player)` to carry accepted browser edits and the authored face together. A raw `toProjectJson()` snapshot contains graph state only. Custom website markup and live `.present()` closures are not serialized. This native bridge handles exposed parameters. Browser file requests, keyboard note injection and live analysis need separate host support.

## Main Entrypoints

| Import | Purpose |
| --- | --- |
| `@shamanicarts/manifold` | `createDevice`, `createEffect`, `createInstrument`, `createRack`, `defineCustomNode`, `describePrimitive`, `listPrimitives`, and all 178 DSP processor definitions |
| `@shamanicarts/manifold/browser` | `startInstrument`, `startEffect` (rich players with `toProjectJson`, `setControl`, `setControls`, `loadPreset`, `getControl`, `values`, `controls`, `presets`, `onControl`, `readMeters`, `readTap`, `replaceDevice`, `allNotesOff`), `loadSample`, `createSharedControlRing`, `BrowserDeviceHost` and `BrowserGraphHost` |
| `@shamanicarts/manifold/engines` | High-level `createReverbEngine`, `createDelayEngine`, and Layer-2 synth engine helpers |
| `@shamanicarts/manifold/rack` | `createRack` — modular multi-device strip / Euro-grid / patchbay builder |
| `@shamanicarts/manifold/headless` | `renderDevice`, `analyzeAudio`, `analyzePitches`, `compareAudio`, `encodeWav`, `decodeWav` — real Rust/WASM DSP in Node |
| `@shamanicarts/manifold/confined` | Sandboxed PsychoScript evaluation of untrusted/AI-generated Device `.js` / erasable `.ts` modules |
| `@shamanicarts/manifold/wasm-bridge` | `instantiateManifoldEngine`, `uploadNodeResource`, `exportNodeResource`, `sendNodeCommand`, `NODE_RESOURCE` |
| `@shamanicarts/manifold/pack-manifest` | `PACK_MANIFEST`, `resolveRequiredPackUrls` — inspect or resolve the 11 modular DSP packs |
| `@shamanicarts/manifold/live-project` | Live source evaluation, accepted edits, rollback, and portable live-project runtime |
| `@shamanicarts/manifold/graph` | Low-level graph inspection, transformations, and detached Device lowering |
| `@shamanicarts/manifold/analysis` | Offline/worker spectral & waveform analysis utilities |
| `@shamanicarts/manifold/package` | `createDevicePackage`, `readProjectPackage`, `saveProjectPackage`, `createPluginExportManifest` — portable device packages and plug-in export manifests |
| `@shamanicarts/manifold/catalog` | `PORT_CATALOG` — the generated port/parameter catalog of every Rust primitive |
| `@shamanicarts/manifold/presentation` | Project, file and view helpers a UI host needs (`evaluateProjectModules`, `projectFileDataUrl`, `validateWebView`, `WORKSPACE_TYPES`, …) |
| `@shamanicarts/manifold/ui` | Built-in zero-dependency 28-theme House UI kit (`mountDeviceView`, `mountProjectView`, `injectManifoldStyles`, `applyTheme`, `mountRack`, `mountGridSurface`, `createBindings`, `mountCompactSlider`, `mountKnob`, `mountKeyboard`, plus subpaths `/ui/styles`, `/ui/theme`, `/ui/widgets`, `/ui/a11y`, `/ui/icons`, `/ui/touch-drag`, `/ui/dsp-widgets`, `/ui/daw-widgets`, `/ui/looper`, `/ui/audition-bar`, etc.) |

Only these subpaths (plus `./SKILL.md`) are exported; every other module in the package is internal.

## Hosting Modes

`startInstrument`, `startEffect`, and `BrowserDeviceHost` automatically adapt to the browser environment, and **both modes** dynamically load required DSP packs and user `modules`.

Pass `{ execution: 'prepared' }` explicitly for the recommended real-time-safe browser mode: it compiles graphs and uploads samples off the AudioWorklet thread. Plain `'worklet'` mode is for quick prototyping.

- **Cross-origin isolated pages (`COOP: same-origin` + `COEP: require-corp`):** runs the shared-memory prepared engine (`manifold-prepared.wasm` + off-thread compiler Worker) with zero-alloc live structural hot-swapping and dynamic pack / custom `.wasm` nodes.
- **Plain iframes & static pages (no COOP/COEP):** automatically runs the exact same `Device` inside `AudioWorklet` (`manifold.wasm`) with full declared bus support and dynamic pack / custom `.wasm` nodes — no header requirements and no API changes.

```http
Cross-Origin-Opener-Policy: same-origin
Cross-Origin-Embedder-Policy: require-corp
```

## Built-in UI Kit (`@shamanicarts/manifold/ui`)

Everything ships in this single package — import `injectManifoldStyles` and `mountDeviceView` from `@shamanicarts/manifold/ui` to render a started device's live face declared by `device.present((ui, live) => ...)` (or its controls by group), or use `mountCompactSlider`, `mountKnob`, and `mountControlPanel` for bespoke faces. Players also expose `values`, `controls`, `setControls`, and `onControl` for React, Solid, or Canvas UIs.

## License

MIT — see [LICENSE](LICENSE).
