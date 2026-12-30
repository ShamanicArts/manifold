# Manifold

**An MIT-licensed Rust audio engine and plug-in framework — authored in JavaScript/TypeScript or Rust — for building instruments, effects, web audio widgets, and plug-ins that make plug-ins.**

## Quick Start

```sh
# Install the Manifold CLI (macOS / Linux — zero npmjs.org)
curl -fsSL https://raw.githubusercontent.com/ShamanicArts/manifold/main/install.sh | sh

# Create a synth, play it live in your browser, export it as a native CLAP + VST3 plug-in (zero Rust toolchain required)
manifold init my-synth --instrument --web
manifold preview my-synth
manifold export my-synth/instrument.js
```

`manifold` is self-contained (Rust/WASM core + all 11 DSP packs + 28-theme House UI kit + bundled WebView editor assets) — no monorepo clone and no `pnpm install` required to scaffold, preview, render, or export. Run `manifold upgrade` anytime to update the CLI to the latest release.

**Zero-Rust 3-OS plug-in export (`--prebuilt`):** `manifold export` stamps prebuilt native CLAP + VST3 shells for **Linux (`x86_64`)**, **Windows (`x86_64`)**, and **macOS (`arm64`)** from GitHub Releases in under a second with **no `rustc` or `cargo` required** (automatically selected when `rustc` is absent, or pass `--prebuilt` / `--target <triple>`). Need custom Rust nodes or a trimmed static binary? Pass `--compile` to compile from source via `manifold-clap` / `manifold-vst3` on crates.io. See [docs/plugin-export.md](docs/plugin-export.md).

### Other Ways to Install

Manifold is **not published to npmjs.org — by design.**

- **CLI on Windows / macOS / Linux (no npmjs.org):**
  ```sh
  npm i -g https://github.com/ShamanicArts/manifold/releases/latest/download/manifold.tgz
  ```
  *(Works one-off with `npx` or `pnpm dlx` on that same URL too; run `manifold upgrade` to update.)*
- **CLI via Deno (straight from JSR):**
  ```sh
  deno install -gA -n manifold jsr:@shamanicarts/manifold/cli
  ```
- **JS/TS library ([JSR](https://jsr.io/@shamanicarts/manifold) — one package with engine, 11 packs, and `@shamanicarts/manifold/ui*`; regular `npm update` / `pnpm update` / `yarn up` / `bun update` work as normal):**
  ```sh
  npx jsr add @shamanicarts/manifold
  # or pnpm: pnpm add jsr:@shamanicarts/manifold
  # or Bun:  bunx jsr add --bun @shamanicarts/manifold
  # or Yarn: yarn add jsr:@shamanicarts/manifold
  # or Deno: deno add jsr:@shamanicarts/manifold
  ```
- **Rust library ([crates.io](https://crates.io/crates/manifold-audio)):**
  ```sh
  cargo add manifold-audio
  # With native AccessKit egui UI, PsychoScript, and CLAP/VST3 export (add ,editor for WebView or ,auv3 for Apple AUv3):
  cargo add manifold-audio --features full
  # Or lean zero-pack DSP core:
  cargo add manifold-core
  ```

Offline `.tgz` tarballs and native Linux plug-in binaries are also published on [GitHub Releases](https://github.com/ShamanicArts/manifold/releases). Compiling from a git clone? See [Building from Source](#building-from-source).

---

## What a Manifold Device Looks Like

The script is the truth — DSP graph, controls, groups, colors, readouts, and playable keyboard live in one ES module:

```js
import {
  createInstrument, midiArpeggiator, voiceSynth,
  lowPassFilter, stereoDelay,
} from '@shamanicarts/manifold';
import { startInstrument } from '@shamanicarts/manifold/browser';

const synth = createInstrument({ id: 'dub-keys', name: 'Dub Keys' });
const arp = synth.add('arp', midiArpeggiator, { rateHz: 5.5, direction: 'Ping-pong', octaves: 2, gate: 0.55, hold: true });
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

For production websites, pass `{ execution: 'prepared' }` to `startInstrument` or `startEffect`: it is the recommended real-time-safe browser mode and compiles graphs and uploads samples off the AudioWorklet thread (requires cross-origin isolation / `SharedArrayBuffer`). Plain `'worklet'` mode is for quick prototyping.

Add `synth.present((ui, live) => { ... })` and `@shamanicarts/manifold/ui` (`mountDeviceView(el, synth, player)`) renders the full grouped control surface, live readouts, reactive curves, and keyboard directly from the script — or hook `player.values` + `player.onControl` straight into React (`useSyncExternalStore`), Solid, Canvas, or Three.js.

### Score a movement offline

Export the Device above as the default export of `synth.js`, leaving browser playback in the page. Play a note for two seconds and open the filter partway through it:

```sh
echo '{"notes":[{"note":60,"duration":2,"velocity":95}],"automation":[{"time":0.573,"control":"cutoff","value":4100}]}' > cues.json
manifold render synth.js --score cues.json --seconds 3 --out phrase.wav
```

The same arrays work with `renderDevice(synth, { seconds: 3, notes, automation })` from `@shamanicarts/manifold/headless`. Supplying automation without notes suppresses the default demo chord in both JS and the CLI. Times are seconds rounded to the nearest sample. Changes apply in file order at a shared sample, after initial settings and before MIDI. Each node keeps its smoothing and its ringing tail. Set the render duration to include the decay.

---

## Why Manifold

If you build audio software, you run into two walls fast:

1. **The licensing wall.** Legacy C++ plug-in frameworks are often AGPLv3 or paid commercial per-seat with revenue tiers. Visual patching environments are often GPLv3. Some dedicated DSP languages are GPLv3 or commercial, and paid visual exporters keep your project in a closed ecosystem. That's already annoying if you're shipping one commercial plug-in — and it becomes a legal minefield the moment you want to build **a studio, creative tool, or plug-in that lets users author and export their own plug-ins**.
2. **The web / DAW split.** Traditional C++ plug-in frameworks are built around a compile-and-reload desktop loop, so putting the same instrument inside a website, a 3D scene, a live-coding tool, or an interactive widget means rewriting it. Build in raw Web Audio instead and you hit a DSP ceiling fast, and your instrument can never leave the browser to become a native CLAP or VST3.

**Manifold exists so you don't have to pick between those worlds.**

- **Pure MIT-licensed Rust at the core** (`crates/manifold-core` — zero pack dependencies!), with a lean `~798 KiB` core (`manifold.wasm`, 55 core Rust DSP/MIDI/CV kernels exposed through 41 generic function exports + memory) plus **11 modular `.wasm` DSP packs** (`fx`, `synth`, `spatial`, `daw`, `compose`, `spectral`, `main`, `sampler`, `looper`, `tape`, `analysis`) running through one unified `manifold-node-v1` port across Wasm, native Rust, CLAP, VST3, AUv2, and AUv3 — **178 real-time-safe DSP primitives** exposed across the JS catalog in total (182 generated port-catalog entries including 4 structural graph nodes; First-Order Ambisonics 3D spatialization over single-wire `SignalKind::Ambisonics`, DAW channel strips / bus mixer / MIDI clips / automation / EBU R128 loudness, true stereo partitioned convolution reverb, OTT multiband dynamics, 20-band vocoder, bowed-string / membrane-drum / chaotic attractor synths, Euclidean / Turing Machine / chord-engine / Markov / microtonal mapping composition nodes, analog filters, thru-zero FM, wavefolders, 8-channel FDN reverb tanks, phase vocoders, granulators, and varispeed tape/loopers).
- **Blood (experimental DSP adapter):** Manifold's experimental Blood adapter in `crates/manifold-blood` bridges `manifold-node-v1` nodes built with an external `blood` compiler (`BLOOD_BIN`); scaffold with `manifold init <dir> --blood` and build with `manifold build <dir>` via the `manifold` CLI.
- **[Custom DSP nodes](docs/custom-nodes.md) & opt-in [`manifold-faust`](crates/manifold-faust/README.md):** implement `CustomNode` against the lightweight `manifold-node` crate, compile a standalone dynamic `.wasm` module with stable Rust (`export_node_module!`), or bridge Faust-compiled Rust DSP (`faust -lang rust`) via the pure-MIT `manifold-faust` adapter crate — zero GPL/LGPL dependencies in Manifold core — and load it straight into stock `manifold.wasm`, `manifold-prepared.wasm`, headless Node (`manifold render --module`), or native CLAP/VST3/AUv3 hosts.
- **High-level JS/TS when you want speed, Rust when you want raw performance.** Declare graphs, controls, MPE polyphony (`poly`), modular racks (`createRack`), and UI faces in plain JS/TS (or directly in Rust). Every graph is compiled and allocated **off** the audio thread and swapped atomically across a lock-free boundary, with a SharedArrayBuffer SPSC ring for render-quantum MIDI/parameter delivery (~2.7 ms at 48 kHz / 128 frames, lock-free SAB enqueue), 64-sample sub-block modulation, single-sample `feedbackZone` loops, and exact PDC latency reporting.
- **Native DAW substrate (pure MIT, opt-in crates via `manifold-audio --features daw-substrate`):** lock-free multi-core parallel DAG execution (`AudioWorkerPool` + `ExecutionPlan::process_parallel*` / `NativeProcessor::process_parallel*`), piecewise `TempoMap` & per-block `TransportSpan` with sample-accurate timed custom MIDI (`CustomNode::drain_midi_output_timed`), opt-in disk streaming & WSOLA beat-grid warping (`manifold-stream`: dual-ring `LoopedPlaybackStream`, `MultiTrackRecorder`, 4-LOD `StreamingPeakCache`, `manifold/stream-player` & `manifold/stream-recorder`), per-block `TimedAutomationRamp` curves + RT-safe Touch/Latch/Write/Trim capture & Douglas-Peucker thinning, faster-than-RT stem bouncing (`OfflineRenderer`) & track freeze (`FrozenProcessor`/`FrozenTrack`), opt-in hardware duplex audio/MIDI I/O + MLS latency ping (`manifold-io`, with optional `cpal`/`midir` `hardware` / `io-hardware` adapters), and third-party CLAP plug-in hosting (`manifold-host-clap`, crossing the same `manifold-node-v1` port).
- **Built to embed and talk to everything else.** The exact same engine runs in a browser `AudioWorklet` (WebAssembly), inside inline HTML widgets, wired up to Three.js or WebGL, inside live-coding tools, in standalone desktop apps, and in native **CLAP** (MIT), **VST3**, **AUv2**, and **macOS AUv3** (macOS/Apple Silicon adapter, App Sandbox–compliant) plug-ins — with a **zero-WebView native egui GUI** (`manifold-ui` + `manifold-native-gui` with native OS AccessKit screen-reader support for VoiceOver, NVDA, Narrator, and Orca) alongside the zero-dependency 28-theme browser House UI kit (`@shamanicarts/manifold/ui`).

### Who This Is For & What It Enables

- **Plug-in & instrument builders:** Ship commercial or open-source **CLAP, VST3, AUv2, and macOS AUv3** plug-ins under **MIT** — no per-seat fees, no revenue ceilings, no AGPL network clause. Live-edit and hot-swap graphs while audio is running, drop into Rust whenever you need custom sample-level DSP, ship zero-WebView native egui faces or authored web faces, and share a browser build running the exact same engine as the DAW plug-in.
- **Builders making tools & plug-ins that make plug-ins:** Because both Manifold (`MIT`) and CLAP (`MIT`) are permissive, you can build live patching environments, DAW tools, or user-facing instrument makers whose users can author, share, and export real plug-ins without inheriting copyleft or commercial SDK traps.
- **Web, creative coding & app developers:** Embed it anywhere Rust or JS runs — websites, portfolios, Three.js / WebGL scenes, live-coding audio rigs, interactive explainers, or desktop apps. You get a lean Rust/WASM core plus 11 on-demand modular DSP packs without hand-writing `AudioWorklet` ring buffers or WASM bindings.
- **Agent-first authoring & tooling:** A Manifold Device is one small, typed, declarative ES module (DSP graph + controls + presets + UI face together) with live hot-swap, confined PsychoScript execution (`@shamanicarts/manifold/confined`), and atomic rollback on syntax errors, paired with [`skills/manifold/SKILL.md`](skills/manifold/SKILL.md) (`npx skills add ShamanicArts/manifold`) and WebMCP.

### Ship Targets

| Target | How you run or export it |
|---|---|
| **Native Rust hosts** | `manifold-audio` (`--features native,ui,ui-app,native-gui,editor,clap,vst3,services`) from **crates.io** via Cargo |
| **Websites, apps & plain iframes** | `startInstrument(keys)` or `startEffect(fx, { input })` (or `BrowserDeviceHost` for explicit bus routing). Auto-selects `prepared` off-thread execution with lock-free SAB ring on COOP/COEP pages, or `AudioWorklet` execution in plain iframes; loads needed DSP packs and custom `.wasm` modules dynamically. |
| **Native CLAP plug-in** | `manifold export my-synth.js --format clap` (zero-Rust `--prebuilt` stamping for Linux/Windows/macOS, or `--compile` from crates.io) or `manifold_audio::clap::export_clap_plugin!()` |
| **Native VST3 plug-in** | `manifold export my-synth.js --format vst3` (zero-Rust `--prebuilt` stamping for Linux/Windows/macOS, or `--compile` from crates.io) or `manifold_audio::vst3::export_vst3_plugin!()` |
| **macOS AUv2 (`.component`)** | `manifold export my-synth.js --format auv2` (standalone on macOS, zero repo clone) or `./scripts/build-auv2.sh` |
| **macOS AUv3 (`.app` + `.appex`)** | `manifold export my-synth.js --format auv3` (standalone on macOS via crates.io, zero repo clone, zero CMake, zero WebView, macOS/Apple Silicon adapter, App Sandbox–compliant) |

### Minimal Starters (`examples/`)

| Starter | What it demonstrates |
|---|---|
| [`examples/minimal-synth/`](examples/minimal-synth/) | Minimal polyphonic JS synth with `poly()`, presets, and portable `present()` face (`manifold preview` / `manifold render` / `manifold export --prebuilt`) |
| [`examples/minimal-fx/`](examples/minimal-fx/) | Minimal stereo FX chain (`wetDry`, analog filter, shimmer) |
| [`examples/custom-ui-canvas/`](examples/custom-ui-canvas/) | Custom Canvas2D oscilloscope + HTML controls bound directly to `startInstrument`, `readTap`, and `onControl` |
| [`examples/dual-host-remote/`](examples/dual-host-remote/) | Dual-host desktop + zero-lowering phone/tablet Remote Touch client using `createDualHostPlayer`, `createRemoteViewportFit`, and `encodeQrMatrix` |
| [`examples/custom-tape-saturator/`](examples/custom-tape-saturator/) | External Rust `CustomNode` (`manifold-node-v1`) compiled to `.wasm` and loaded into stock Manifold |

---

## How Manifold Compares

| Project | License | Where Manifold differs |
|---|---|---|
| **Legacy C++ plug-in frameworks** | AGPLv3 / paid commercial tiers | Heavyweight C++ standards built around a traditional compile-rebuild desktop workflow. They don't run in browsers, fight live graph hot-swapping, and their AGPLv3 or tiered licensing makes embedding or building **plug-ins that export plug-ins** painful. Manifold is **MIT**, takes a declarative live-hot-swap approach (JS/TS at the high level, Rust underneath), and runs the same engine across WASM and native CLAP/VST3. |
| **Visual patching environments** | GPLv3 / permissive | Great for visual patching inside a DAW, but copyleft licensing and opaque wire-list patches are awkward to diff, typecheck, or script programmatically. Manifold is **MIT** and code-first: readable JS/TS modules (with a live declarative face) backed by a modular Rust DSP core and on-demand packs. |
| **Paid visual DSP exporters** | Proprietary (paid) | They export to web and VST3/CLAP, but lock your workflow inside a paid proprietary environment with black-box compiled output. Manifold is open-source **MIT**, runs directly from readable JS/TS + Rust source, and embeds cleanly into any app, site, or toolchain. |
| **Dedicated DSP languages** | GPLv3 or commercial / LGPL | Dedicated sample-level DSP languages for writing math kernels. Manifold sits one layer up: compose studio-ready Rust processors, MIDI routing, and reactive UI faces in normal JS/TS — implement custom sample processing in your own Rust crate, or bridge Faust-compiled Rust DSP directly through the pure-MIT opt-in `manifold-faust` adapter crate. |
| **Raw Web Audio** | Browser API | Great for basic browser routing, but hits a ceiling quickly (no Ambisonics binaural/3D reverb, DAW strips/R128, OTT, vocoder, waveguide synths, FDN tanks, phase vocoder, granulator, generative/microtonal sequencers, or MPE/PPQ-synced arpeggiator) and can never leave the browser to become a native DAW plug-in. Manifold ships a lean core plus 11 on-demand Rust packs for both web and native CLAP/VST3/AUv2/AUv3. |

---

## Example Interfaces Built with Manifold

Manifold is the audio engine, DSL, and UI kit underneath — not a fixed app. The screenshots below are example plug-in views built with `@shamanicarts/manifold/ui` across three of the 28 built-in themes (all backed by CSS design tokens and extensible with `registerTheme()` or your own custom renderer):

![Example sampler, drum rack, loudness, and scope view built with Manifold in the Eurorack theme](docs/showcase/ui-crate-eurorack.png)

| Synth & House Default Sliders — *Manifold Slate* theme | Mod & Wavetable — *Daylight Lab* theme |
|---|---|
| ![Example synth deck with Manifold house default compact sliders, pad matrix, DSP scopes, and poly sequencer in Manifold Slate theme](docs/showcase/ui-synth-slate.png) | ![Example wavetable, MSEG, granular, and mod matrix view in Daylight Lab theme](docs/showcase/ui-mod-daylight.png) |

---

## Documentation & Guides

- **[Authoring Plug-ins & Instruments](docs/authoring.md)** — Human-focused developer guide covering `Device` authoring, polyphonic synths & effects, browser/mobile hosting, CLI testing, native CLAP/VST3/AUv2/AUv3 export, custom Rust nodes, and screen-reader accessibility.
- **[Custom Rust DSP Nodes](docs/custom-nodes.md)** — Implementing `CustomNode` against `manifold-node-v1` and compiling dynamic `.wasm` modules.
- **[Plug-in Export](docs/plugin-export.md)** — Packaging and exporting native CLAP, VST3, AUv2, and AUv3 bundles.
- **[Architecture](docs/architecture.md)** — Lock-free audio thread invariants, graph compilation, and crate boundaries.

## For Coding Agents

Don't grep the whole repo — start at the right door:

1. **Building *with* Manifold:** [`skills/manifold/SKILL.md`](skills/manifold/SKILL.md) — install via `npx skills add ShamanicArts/manifold` (also bundled at `node_modules/@shamanicarts/manifold/SKILL.md`). Covers verified imports, the `manifold` CLI (`init`, `describe`, `packs`, `inspect`, `render`, `preview`, `package`, `export`), all 178 primitives across core + 11 packs (including Spatial Ambisonics, DAW mixing/clips/R128, Deep Sound Design DSP, and Generative/Microtonal Composition), `chain()`, `poly()` (with MPE), `createRack()`, readable choice names/booleans, rich `startInstrument` / `startEffect` players, the 28-theme Manifold House UI kit + visual reference PNGs, custom Rust `.wasm` nodes + `manifold-faust`, and CLAP/VST3/AUv2/AUv3 export.
2. **Contributing *to* Manifold:** [`AGENTS.md`](AGENTS.md) — crate ownership, real-time audio invariants, MIT-only dependency boundaries, build/test commands, and commit policy.
3. **WebMCP (`navigator.modelContext`):** the experiment workbench registers 7 live JSON-Schema tools (`manifold_get_source`, `manifold_apply_source`, `manifold_list_primitives`, `manifold_get_graph`, `manifold_set_parameter`, `manifold_send_note`, `manifold_get_skill`) directly onto `navigator.modelContext` and exposes the same registry in its interactive console.

---

## Building from Source

Manifold is a cross-platform library and plug-in workspace rather than a single Rust executable: `cargo build --release` builds the Rust engine and plug-in libraries, not a `manifold` CLI binary. The `manifold` CLI itself is a cross-platform Node.js 24+ ES module (`packages/manifold/cli.js`) that runs Device scripts against the compiled Rust/WASM engine and packs.

**Prerequisites:** Rust (`rustup target add wasm32-unknown-unknown`) and Node.js 24+.

### 1. Build the Rust/WASM engine, packs, and `manifold` CLI

```sh
rustup target add wasm32-unknown-unknown

# Compile manifold.wasm, all 11 dynamic DSP packs, and the off-thread prepared runtime
./scripts/build-wasm.sh
./scripts/build-prepared-wasm.sh

# Install JS package dependencies and link the `manifold` CLI onto PATH
npm --prefix packages/manifold ci
npm link ./packages/manifold
# (Or run directly without linking: `node packages/manifold/cli.js --help`)
```

### 2. Build native DAW plug-ins from source

```sh
./scripts/build-clap.sh   # Manifold.clap
./scripts/build-vst3.sh   # Manifold.vst3
# macOS only:
./scripts/build-auv2.sh   # Manifold.component
./scripts/build-auv3.sh   # Manifold AUv3 (.app + .appex)
```

*(Note: workspace-wide `cargo build` also includes the optional desktop GUI clients `manifold-editor` and `manifold-ui`, which need GTK/WebKit dev headers on Linux. To build or run native Rust DSP examples directly without GUI dependencies, target specific crates such as `cargo run --example render_voice -p manifold-core`.)*

### 3. Local Experiment Workbench

```sh
npm --prefix web install
npm --prefix web run dev
```

- **`/`** — Live Device scripting bench: CodeMirror 6 with Manifold autocomplete, `mountProjectView` Device Face driven 100% by the left-hand script, live Rust/WASM oscilloscope + FFT, interactive console + WebMCP (`type help`), 5 House themes, and one-click `Copy Skill`.

---

## Architecture at a Glance

The audio-thread guarantee is enforced at the crate boundary:

- **Rust workspace (`crates/`):**
  - `manifold-node` — lightweight `manifold-node-v1` port (`CustomNode`, `CustomNodeFactory`, typed resource/command/state-transfer/partials ports, `export_node_module!`).
  - `manifold-core` — lean real-time-safe graph compiler, `ExecutionPlan`, L1 buffer-liveness pool allocator, 64-sample sub-block modulation, single-sample `feedbackZone`, FTZ/DAZ denormal guard, 55 core DSP/MIDI/CV/MPE kernels, and portable graph execution (`native` + `wasm32-unknown-unknown`) with **zero pack dependencies** (`manifold-node` + `serde_json` only).
  - `manifold-pack-{fx,synth,spatial,daw,compose,spectral,main,sampler,looper,tape,analysis}` — 11 modular DSP packs built as dynamic `manifold-node-v1` `.wasm` modules (`runtime/packs/manifold-*.wasm`) and run through the exact same `CustomNode` port in `manifold-native`, CLAP, VST3, AUv2, and AUv3.
  - `manifold-web` — thin WebAssembly `AudioWorklet` ABI (`manifold.wasm` 41 pure generic function exports + memory, `manifold-prepared.wasm`), loading required packs and user `.wasm` modules dynamically.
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
