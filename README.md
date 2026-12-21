# Manifold

**An MIT-licensed Rust audio engine and plug-in framework — authored in JavaScript/TypeScript or Rust — for building instruments, effects, web audio widgets, and plug-ins that make plug-ins.**

![Manifold Live Audio Workbench](docs/workbench-preview.png)

If you build audio software, you run into two walls fast:

1. **The licensing wall.** JUCE 8 is AGPLv3 or paid commercial per-seat with revenue tiers. PlugData is GPLv3. Cmajor is GPLv3 or commercial. RNBO is a closed paid ecosystem. That's already annoying if you're shipping one commercial plug-in — and it becomes a legal minefield the moment you want to build **a studio, creative tool, or plug-in that lets users author and export their own plug-ins**.
2. **The web / DAW split.** Traditional C++ plug-in frameworks are built around a compile-and-reload desktop loop, so putting the same instrument inside a website, a Three.js scene, a live-coding tool, or an interactive widget means rewriting it. Build in raw Web Audio or Tone.js instead and you hit a DSP ceiling fast, and your instrument can never leave the browser to become a native CLAP or VST3.

**Manifold exists so you don't have to pick between those worlds.**

It is also a different philosophy for how audio plug-ins and instruments are put together:
- **Pure MIT-licensed Rust at the core** (`crates/manifold-core` — zero pack dependencies!), with a lean `~429 KiB` core (`manifold.wasm`, 66 core primitives, 39 generic exports) plus **11 modular `.wasm` DSP packs** (`fx`, `synth`, `spatial`, `daw`, `compose`, `spectral`, `main`, `sampler`, `looper`, `tape`, `analysis`) running through one unified `manifold-node-v1` port across Wasm, native Rust, CLAP, VST3, AUv2, and AUv3 — **151 real-time-safe DSP primitives** total (First-Order Ambisonics 3D spatialization over single-wire `SignalKind::Ambisonics`, DAW channel strips / bus mixer / MIDI clips / automation / EBU R128 loudness, true stereo partitioned convolution reverb, OTT multiband dynamics, 20-band vocoder, bowed-string / membrane-drum / chaotic attractor synths, Euclidean / Turing Machine / chord-engine / Markov / microtonal Scala composition nodes, analog filters, thru-zero FM, wavefolders, 8-channel Jot FDN reverb tanks, phase vocoders, granulators, and varispeed tape/loopers).
- **[Custom DSP nodes](docs/custom-nodes.md) & opt-in [`manifold-faust`](crates/manifold-faust/README.md):** implement `CustomNode` against the lightweight `manifold-node` crate, compile a standalone dynamic `.wasm` module with stable Rust (`export_node_module!`), or bridge Faust-compiled Rust DSP (`faust -lang rust`) via the pure-MIT `manifold-faust` adapter crate — zero GPL/LGPL dependencies in Manifold core — and load it straight into stock `manifold.wasm`, `manifold-prepared.wasm`, headless Node (`node ./node_modules/@shamanicarts/manifold/cli.js render --module`), or native CLAP/VST3/AUv3 hosts.
- **High-level JS/TS when you want speed, Rust when you want raw performance.** Declare graphs, controls, MPE polyphony (`poly`), modular racks (`createRack`), and UI faces in plain JS/TS (or directly in Rust). Every graph is compiled and allocated **off** the audio thread and swapped atomically across a lock-free boundary, with a SharedArrayBuffer SPSC ring for sub-millisecond AudioWorklet MIDI/parameter delivery, 64-sample sub-block modulation, single-sample `feedbackZone` loops, and exact PDC latency reporting.
- **Built to embed and talk to everything else.** The exact same engine runs in a browser `AudioWorklet` (WebAssembly), inside inline HTML widgets, wired up to Three.js or WebGL, inside live-coding tools, in standalone desktop apps, and in native **CLAP** (MIT), **VST3**, **AUv2**, and **macOS AUv3** (`auval`-validated, App Sandbox–compliant) plug-ins — with a **zero-WebView native egui GUI** (`manifold-ui` + `manifold-native-gui` with native OS AccessKit screen-reader support for VoiceOver, NVDA, Narrator, and Orca) alongside the zero-dependency 28-theme browser House UI kit (`@shamanicarts/manifold/ui`).

---

## Who This Is For & What It Enables

- **Plug-in & instrument builders:** Ship commercial or open-source **CLAP, VST3, AUv2, and macOS AUv3** plug-ins under **MIT** — no per-seat fees, no revenue ceilings, no AGPL network clause. Live-edit and hot-swap graphs while audio is running, drop into Rust whenever you need custom sample-level DSP, ship zero-WebView native egui faces or authored web faces, and share a browser build running the exact same engine as the DAW plug-in.
- **Builders making tools & plug-ins that make plug-ins:** Because both Manifold (`MIT`) and CLAP (`MIT`) are permissive, you can build live patching environments, DAW tools, or user-facing instrument makers whose users can author, share, and export real plug-ins without inheriting copyleft or commercial SDK traps.
- **Web, creative coding & app developers:** Embed it anywhere Rust or JS runs — websites, portfolios, Three.js / WebGL scenes, live-coding audio rigs, interactive explainers, or desktop apps. You get a lean Rust/WASM core plus 11 on-demand modular DSP packs (First-Order Ambisonics binaural/3D halls, DAW channel strips & R128 loudness, convolution reverb, OTT multiband dynamics, vocoder, waveguide bowed/plucked strings & membrane drums, Euclidean/Markov/microtonal sequencers, thru-zero FM, analog filters, 8-channel Jot FDN reverb tanks, phase vocoders, granulators, retrospective capture rings, `TapeDeck`, host-PPQ-synced `MidiArpeggiator`), without hand-writing `AudioWorklet` ring buffers or WASM bindings.
- **Agent-first authoring & tooling:** A Manifold Device is one small, typed, declarative ES module (DSP graph + controls + presets + UI face together) with live hot-swap, confined PsychoScript execution (`@shamanicarts/manifold/confined`), and atomic rollback on syntax errors, paired with [`skills/manifold/SKILL.md`](skills/manifold/SKILL.md) (`npx skills add ShamanicArts/manifold`) and WebMCP. Both humans and coding agents get an explicit, inspectable DSL to write, audition, verify acoustically via `node ./node_modules/@shamanicarts/manifold/cli.js render`, and iterate on instruments and HTML audio widgets.

---

## How Manifold Compares

| Project | License | Where Manifold differs |
|---|---|---|
| **JUCE 8 (C++)** | AGPLv3 / Paid commercial tiers | JUCE is the heavyweight C++ standard, built around a traditional compile-rebuild desktop workflow. It doesn't run in browsers, fights live graph hot-swapping, and its AGPLv3/tiered licensing makes embedding or building **plug-ins that export plug-ins** painful. Manifold is **MIT**, takes a declarative live-hot-swap approach (JS/TS at the high level, Rust underneath), and runs the same engine across WASM and native CLAP/VST3. |
| **PlugData / Pure Data** | GPLv3 (PlugData) / BSD (Pd) | PlugData is great for visual Pd patching inside a DAW, but it's GPLv3 (built on JUCE) and patches are opaque Pd wire lists that are awkward to diff, typecheck, or script programmatically. Manifold is **MIT** and code-first: readable JS/TS modules (with a live declarative face) backed by a modular Rust DSP core and on-demand packs. |
| **Max/MSP + RNBO** | Proprietary (paid) | RNBO exports to web and VST3/CLAP, but locks your workflow inside a paid proprietary environment with black-box compiled output. Manifold is open-source **MIT**, runs directly from readable JS/TS + Rust source, and embeds cleanly into any app, site, or toolchain. |
| **Cmajor / Faust** | GPLv3 or commercial (Cmajor) / LGPL (Faust) | Dedicated sample-level DSP languages for writing math kernels. Manifold sits one layer up: compose studio-ready Rust processors, MIDI routing, and reactive UI faces in normal JS/TS — implement custom sample processing in your own Rust crate, or bridge `faust -lang rust` DSP directly through the pure-MIT opt-in `manifold-faust` adapter crate. |
| **Raw Web Audio / Tone.js** | MIT / Browser API | Great for basic browser routing, but hits a ceiling quickly (no Ambisonics binaural/3D reverb, DAW strips/R128, OTT, vocoder, waveguide synths, Jot FDN tanks, phase vocoder, granulator, generative/microtonal sequencers, or MPE/PPQ-synced arpeggiator) and can never leave the browser to become a native DAW plug-in. Manifold ships a lean core plus 11 on-demand Rust packs for both web and native CLAP/VST3/AUv2/AUv3. |

---

## What a Manifold Device Looks Like

The script on the left is the truth — DSP graph, controls, groups, colors, readouts, and playable keyboard live in one ES module:

```js
import {
  createInstrument, midiArpeggiator, voiceSynth,
  lowPassFilter, stereoDelay,
} from '@shamanicarts/manifold';
import { startInstrument } from '@shamanicarts/manifold/browser';

const synth = createInstrument({ id: 'dub-keys', name: 'Dub Keys' });
const arp = synth.add('arp', midiArpeggiator, { rateHz: 5.5, direction: 'up-down', octaves: 2, gate: 0.55, hold: true });
const voice = synth.add('voice', voiceSynth, { waveform: 'saw', attack: 0.008, decay: 0.22, sustain: 0.35, release: 0.38, level: 0.22 });
const filter = synth.add('filter', lowPassFilter, { mode: 'lowpass', cutoff: 2100, resonance: 0.45 });
const delay = synth.add('delay', stereoDelay, { leftTimeMs: 254, rightTimeMs: 381, feedback: 0.46, mix: 0.35, pingPong: true });

const cutoff = synth.control('cutoff', filter.parameters.cutoff, {
  label: 'Brightness', min: 140, max: 8500, default: 2100, unit: 'Hz',
});

synth.chain(synth.inputs.midi, arp, voice, filter, delay, synth.outputs.audio);

// Inside a user gesture (works on plain HTTP, iframes, or COOP/COEP pages)
const player = await startInstrument(synth);
await player.setControl('cutoff', 3200);
await player.noteOn(60, 104);
setTimeout(() => player.noteOff(60), 500);
```

Pass `{ output: analyser }` to use your own Web Audio routing. Call `await player.close()` during teardown. For effects, use `startEffect(effect, { input: source })` from the same browser entry point. See the [browser examples and required headers](packages/manifold/README.md#play-an-instrument-on-a-website).

Add `synth.present((ui, live) => { ... })` and `@shamanicarts/manifold/ui` (`mountDeviceView(el, synth, player)`) renders the full grouped control surface, live readouts, reactive curves, and keyboard directly from the script — or hook `player.values` + `player.onControl` straight into React (`useSyncExternalStore`), Solid, Canvas, or Three.js.

---

### Score a movement offline

Export the Device above as the default export of `synth.js`, leaving browser playback in the page. Play a note for two seconds and open the filter partway through it.

```sh
echo '{"notes":[{"note":60,"duration":2,"velocity":95}],"automation":[{"time":0.573,"control":"cutoff","value":4100}]}' > cues.json
node ./node_modules/@shamanicarts/manifold/cli.js render synth.js --score cues.json --seconds 3 --out phrase.wav
```

The same arrays work with `renderDevice(synth, { seconds: 3, notes, automation })` from `@shamanicarts/manifold/headless`. Supplying automation without notes suppresses the default demo chord in both JS and the CLI. Times are seconds rounded to the nearest sample. Changes apply in file order at a shared sample, after initial settings and before MIDI. Each node keeps its smoothing and its ringing tail. Set the render duration to include the decay.

## Install & Ship Targets

**Distribution policy:** Manifold is **not published to npmjs.org — by design.** One framework, two language package managers working together seamlessly (zero monorepo clone required):
- **JS/TS (`jsr:@shamanicarts/manifold` on [JSR](https://jsr.io/@shamanicarts/manifold)):** One unified package with the Rust/WASM engine, all 11 DSP packs, the Device DSL, the entire accessible UI kit (`@shamanicarts/manifold/ui*`), bundled WebView editor assets, and the CLI (`init`, `render`, `preview`, `export`). Do not run bare `npx manifold`, because Manifold is not on npmjs.org.
- **Rust (`manifold-audio` on [crates.io](https://crates.io/crates/manifold-audio)):** One umbrella crate giving direct access to the DSP core, all 10 native packs, `manifold-node` custom DSP, `manifold-ui` / `manifold-native-gui` (AccessKit), `manifold-editor` (embedded WebView + HTTP web UI assets), and `manifold-clap` / `manifold-vst3` plug-in export. `manifold export` automatically compiles against `manifold-clap` / `manifold-vst3` from crates.io with zero repo clone.

You don't need to clone or run Manifold's local dev server to use or export Manifold plug-ins.

### Rust (Cargo / crates.io)
```sh
# Batteries-included umbrella crate (core graph engine + all 10 official DSP packs):
cargo add manifold-audio

# Enable native accessible egui UI (VoiceOver, NVDA, Narrator, Orca), embedded WebView editor, and CLAP/VST3 export:
cargo add manifold-audio --features native,ui,native-gui,editor,clap,vst3
cargo add manifold-audio --features full

# Or pick specific packs / zero-pack core:
cargo add manifold-audio --no-default-features --features fx,synth,spatial
cargo add manifold-core
```

### Quick Start (JS/TS + Wasm + Browser UI + Native CLAP/VST3 Export)
```sh
mkdir my-synth && cd my-synth

# Install ONE package from JSR (Deno, pnpm, Yarn, or Bun — NOT on npmjs.org):
pnpm add jsr:@shamanicarts/manifold
# or Bun:  bunx jsr add --bun @shamanicarts/manifold
# or Yarn: yarn add jsr:@shamanicarts/manifold
# or Deno: deno add jsr:@shamanicarts/manifold

# 1. Scaffold an instrument + accessible House UI shell:
node ./node_modules/@shamanicarts/manifold/cli.js init . --instrument --web

# 2. Render real Rust/WASM audio offline (~0.1s):
node ./node_modules/@shamanicarts/manifold/cli.js render instrument.js --out take.wav

# 3. Open the live browser UI (COOP/COEP isolated, zero bundler):
node ./node_modules/@shamanicarts/manifold/cli.js preview . --isolated

# 4. Export native CLAP + VST3 DAW plug-ins (compiles from crates.io, zero repo clone):
node ./node_modules/@shamanicarts/manifold/cli.js export instrument.js --format clap,vst3 --out ./dist-plugin
```

### Offline Release Artifacts (GitHub Releases)
Prebuilt `.tgz` tarballs and native Linux plug-in binaries are also published on [GitHub Releases](https://github.com/ShamanicArts/manifold/releases):
- `shamanicarts-manifold-<version>.tgz` — unified JS/TS engine, 28-theme accessible House UI kit (`@shamanicarts/manifold/ui*`), local `manifold` CLI, lean core `.wasm` runtimes (`manifold.wasm` + `manifold-prepared.wasm`), 11 modular `.wasm` DSP packs (151 primitives), bundled WebView editor assets, and `SKILL.md` + visual references

| Target | How you run or export it |
|---|---|
| **Native Rust hosts** | `manifold-audio` (`--features native,ui,ui-app,native-gui,editor,clap,vst3,services`) from **crates.io** via Cargo |
| **Websites, apps & plain iframes** | `startInstrument(keys)` or `startEffect(fx, { input })` (or `BrowserDeviceHost` for explicit bus routing). Auto-selects `prepared` off-thread execution with lock-free SAB ring on COOP/COEP pages, or `AudioWorklet` execution in plain iframes; loads needed DSP packs and custom `.wasm` modules dynamically. |
| **Native CLAP plug-in** | `node ./node_modules/@shamanicarts/manifold/cli.js export my-synth.js --format clap` (standalone via crates.io, zero repo clone) or `manifold_audio::clap::export_clap_plugin!()` |
| **Native VST3 plug-in** | `node ./node_modules/@shamanicarts/manifold/cli.js export my-synth.js --format vst3` (standalone via crates.io, zero repo clone) or `manifold_audio::vst3::export_vst3_plugin!()` |
| **macOS AUv2 (`.component`)** | `node ./node_modules/@shamanicarts/manifold/cli.js export my-synth.js --format auv2` or `./scripts/build-auv2.sh` |
| **macOS AUv3 (`.app` + `.appex`)** | `node ./node_modules/@shamanicarts/manifold/cli.js export my-synth.js --format auv3` or `./scripts/build-auv3.sh --validate` (zero CMake, zero WebView, App Sandbox–compliant, Apple `auval`-validated) |

---

## Documentation & Guides

- **[Authoring Plug-ins & Instruments](docs/authoring.md)** — Human-focused developer guide covering `Device` authoring, polyphonic synths & effects, browser/mobile hosting, CLI testing, native CLAP/VST3/AUv2/AUv3 export, custom Rust nodes, and screen-reader accessibility.
- **[Custom Rust DSP Nodes](docs/custom-nodes.md)** — Implementing `CustomNode` against `manifold-node-v1` and compiling dynamic `.wasm` modules.
- **[Plug-in Export](docs/plugin-export.md)** — Packaging and exporting native CLAP, VST3, AUv2, and AUv3 bundles.
- **[Architecture](docs/architecture.md)** — Lock-free audio thread invariants, graph compilation, and crate boundaries.

## For Coding Agents

Don't grep the whole repo — start at the right door:

1. **Building *with* Manifold:** [`skills/manifold/SKILL.md`](skills/manifold/SKILL.md) — install via `npx skills add ShamanicArts/manifold` (also bundled at `node_modules/@shamanicarts/manifold/SKILL.md`). Covers verified imports, the local `node ./node_modules/@shamanicarts/manifold/cli.js` CLI (`init`, `describe`, `packs`, `inspect`, `render`, `preview`, `package`, `export`), all 151 primitives across core + 11 packs (including Spatial Ambisonics, DAW mixing/clips/R128, Deep Sound Design DSP, and Generative/Microtonal Composition), `chain()`, `poly()` (with MPE), `createRack()`, readable choice names/booleans, rich `startInstrument` / `startEffect` players, the 28-theme Manifold House UI kit + visual reference PNGs, custom Rust `.wasm` nodes + `manifold-faust`, and CLAP/VST3/AUv2/AUv3 export.
2. **Contributing *to* Manifold:** [`AGENTS.md`](AGENTS.md) — crate ownership, real-time audio invariants, MIT-only dependency boundaries, build/test commands, and commit policy.
3. **WebMCP (`navigator.modelContext`):** the experiment workbench registers 7 live JSON-Schema tools (`manifold_get_source`, `manifold_apply_source`, `manifold_list_primitives`, `manifold_get_graph`, `manifold_set_parameter`, `manifold_send_note`, `manifold_get_skill`) directly onto `navigator.modelContext` and exposes the same registry in its interactive console.

---

## Local Experiment Workbench

Requires Rust (`rustup target add wasm32-unknown-unknown`) and Node 24+:

```sh
./scripts/build-wasm.sh
npm --prefix packages/manifold ci
npm --prefix web install
npm --prefix web run dev
```

- **`/`** — Live Device scripting bench: CodeMirror 6 with Manifold autocomplete, `mountProjectView` Device Face driven 100% by the left-hand script, live Rust/WASM oscilloscope + FFT, interactive console + WebMCP (`type help`), 5 House themes, and one-click `Copy Skill`.

---

## Architecture at a Glance

The audio-thread guarantee is enforced at the crate boundary:

- **Rust workspace (`crates/`):**
  - `manifold-node` — lightweight `manifold-node-v1` port (`CustomNode`, `CustomNodeFactory`, typed resource/command/state-transfer/partials ports, `export_node_module!`).
  - `manifold-core` — lean real-time-safe graph compiler, `ExecutionPlan`, L1 buffer-liveness pool allocator, 64-sample sub-block modulation, single-sample `feedbackZone`, FTZ/DAZ denormal guard, 66 core DSP/MIDI/CV/MPE kernels, and portable graph execution (`native` + `wasm32-unknown-unknown`) with **zero pack dependencies** (`manifold-node` + `serde_json` only).
  - `manifold-pack-{fx,synth,spatial,daw,compose,spectral,main,sampler,looper,tape,analysis}` — 11 modular DSP packs built as dynamic `manifold-node-v1` `.wasm` modules (`runtime/packs/manifold-*.wasm`) and run through the exact same `CustomNode` port in `manifold-native`, CLAP, VST3, AUv2, and AUv3.
  - `manifold-web` — thin WebAssembly `AudioWorklet` ABI (`manifold.wasm` 39 pure generic exports, `manifold-prepared.wasm`), loading required packs and user `.wasm` modules dynamically.
  - `manifold-native`, `manifold-plugin-host`, `manifold-clap`, `manifold-vst3`, `manifold-auv3`, `manifold-editor` — native audio preparation, shared lock-free plug-in host runtime, thin CLAP / VST3 / macOS AUv3 format adapters, and WebView editor host.
  - `manifold-ui` & `manifold-native-gui` — presentation-only `egui` client + zero-WebView CPU-rasterized native plug-in view with OS AccessKit screen-reader adapters across all three desktop OSes (X11 + AT-SPI2 on Linux, Retina Cocoa `NSView` + NSAccessibility on macOS CLAP/VST3/AUv3, Win32 `HWND` + UIA on Windows CLAP/VST3; WebView `manifold-editor` is strictly opt-in).
  - `manifold-services` — OSC / TCP / UDP / Link clock adapters (strictly off the audio thread).
- **JS/TS package (`packages/manifold`, published to [JSR](https://jsr.io/@shamanicarts/manifold) — NOT on npmjs.org):**
  - `@shamanicarts/manifold` (lean core `.wasm` + 11 on-demand packs + local `manifold` CLI + `SKILL.md` + built-in 28-theme zero-dependency UI kit under `@shamanicarts/manifold/ui*`) — `createDevice`, `createEffect`, `createInstrument`, `createRack`, `createReverbEngine`, `createDelayEngine`, `defineCustomNode`, `BrowserDeviceHost`, `BrowserGraphHost`, `LiveProjectRuntime`, `GraphWorkspace`, confined PsychoScript runner, and `mountDeviceView`, `mountProjectView`, `mountRack`, `mountGridSurface`, `createBindings`, `injectManifoldStyles`, `mountCompactSlider`, `mountKnob`, `mountOscilloscope`, `mountSpectrum`, `mountVectorscope`, `mountKeyboard`, `/ui/a11y`, `/ui/icons`, and ~30 more studio widgets.

### Verification

```sh
cargo test -p manifold-core -p manifold-services -p manifold-auv3
./scripts/build-wasm.sh
npm --prefix web test
npm --prefix web run build
```

## License

MIT — see [LICENSE](LICENSE).
