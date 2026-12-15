# Manifold

**An MIT-licensed Rust audio engine and plug-in framework — authored in JavaScript/TypeScript or Rust — for building instruments, effects, web audio widgets, and plug-ins that make plug-ins.**

![Manifold Live Audio Workbench](docs/workbench-preview.png)

If you build audio software, you run into two walls fast:

1. **The licensing wall.** JUCE 8 is AGPLv3 or paid commercial per-seat with revenue tiers. PlugData is GPLv3. Cmajor is GPLv3 or commercial. RNBO is a closed paid ecosystem. That's already annoying if you're shipping one commercial plug-in — and it becomes a legal minefield the moment you want to build **a studio, creative tool, or plug-in that lets users author and export their own plug-ins**.
2. **The web / DAW split.** Traditional C++ plug-in frameworks are built around a compile-and-reload desktop loop, so putting the same instrument inside a website, a Three.js scene, a live-coding tool, or an interactive widget means rewriting it. Build in raw Web Audio or Tone.js instead and you hit a DSP ceiling fast, and your instrument can never leave the browser to become a native CLAP or VST3.

**Manifold exists so you don't have to pick between those worlds.**

It is also a different philosophy for how audio plug-ins and instruments are put together:
- **Pure MIT-licensed Rust at the core** (`crates/manifold-core` — zero pack dependencies!), with a lean `373 KiB` core (`manifold.wasm`, 54 core primitives, 39 generic exports) plus 7 modular `.wasm` DSP packs (`fx`, `spectral`, `main`, `sampler`, `looper`, `tape`, `analysis`) running through one unified `manifold-node-v1` port across Wasm, native Rust, CLAP, and VST3 — 101+ real-time-safe DSP processors total.
- **[Custom DSP nodes](docs/custom-nodes.md)** let you implement `CustomNode` against the lightweight `manifold-node` crate, compile a standalone dynamic `.wasm` module with stable Rust (`export_node_module!`), and load it straight into stock `manifold.wasm`, `manifold-prepared.wasm`, headless Node (`npx manifold render --module`), or native CLAP/VST3 hosts — the exact same `manifold-node-v1` port that official packs use.
- **High-level JS/TS when you want speed, Rust when you want raw performance.** Declare graphs, controls, and UI faces in plain JS/TS (or directly in Rust). Every graph is compiled and allocated **off** the audio thread and swapped atomically across a lock-free boundary, so you can live-edit and hot-swap running audio without clicks.
- **Built to embed and talk to everything else.** The exact same engine runs in a browser `AudioWorklet` (WebAssembly), inside inline HTML widgets, wired up to Three.js or WebGL, inside live-coding tools, in standalone desktop apps, and in native **CLAP** (also MIT) and **VST3** plug-ins.

---

## Who This Is For & What It Enables

- **Plug-in & instrument builders:** Ship commercial or open-source CLAP/VST3 plug-ins under **MIT** — no per-seat fees, no revenue ceilings, no AGPL network clause. Live-edit and hot-swap graphs while audio is running, drop into Rust whenever you need custom sample-level DSP, and share a browser build running the exact same engine as the DAW plug-in.
- **Builders making tools & plug-ins that make plug-ins:** Because both Manifold (`MIT`) and CLAP (`MIT`) are permissive, you can build live patching environments, DAW tools, or user-facing instrument makers (like Manifold Studio) whose users can author, share, and export real plug-ins without inheriting copyleft or commercial SDK traps.
- **Web, creative coding & app developers:** Embed it anywhere Rust or JS runs — websites, portfolios, Three.js / WebGL scenes, live-coding audio rigs, interactive explainers, or desktop apps. You get a lean `368 KiB` (`142 KiB` gzip) Rust/WASM core plus 7 on-demand modular DSP packs (phase vocoders, granulators, shimmer reverb, stereo/reverse/multitap delays, retrospective capture rings, `TapeDeck`, sample-accurate `MidiArpeggiator`), without hand-writing `AudioWorklet` ring buffers or WASM bindings.
- **Agent-first authoring & tooling:** A Manifold Device is one small, typed, declarative ES module (DSP graph + UI face together) with live hot-swap and atomic rollback on syntax errors, paired with [`skills/manifold/SKILL.md`](skills/manifold/SKILL.md) (`npx skills add ShamanicArts/manifold`) and WebMCP. Both humans and coding agents get an explicit, inspectable DSL to write, audition, and iterate on instruments and HTML audio widgets.

---

## How Manifold Compares

| Project | License | Where Manifold differs |
|---|---|---|
| **JUCE 8 (C++)** | AGPLv3 / Paid commercial tiers | JUCE is the heavyweight C++ standard, built around a traditional compile-rebuild desktop workflow. It doesn't run in browsers, fights live graph hot-swapping, and its AGPLv3/tiered licensing makes embedding or building **plug-ins that export plug-ins** painful. Manifold is **MIT**, takes a declarative live-hot-swap approach (JS/TS at the high level, Rust underneath), and runs the same engine across WASM and native CLAP/VST3. |
| **PlugData / Pure Data** | GPLv3 (PlugData) / BSD (Pd) | PlugData is great for visual Pd patching inside a DAW, but it's GPLv3 (built on JUCE) and patches are opaque Pd wire lists that are awkward to diff, typecheck, or script programmatically. Manifold is **MIT** and code-first: readable JS/TS modules (with a live declarative face) backed by a modular Rust DSP core and on-demand packs. |
| **Max/MSP + RNBO** | Proprietary (paid) | RNBO exports to web and VST3/CLAP, but locks your workflow inside a paid proprietary environment with black-box compiled output. Manifold is open-source **MIT**, runs directly from readable JS/TS + Rust source, and embeds cleanly into any app, site, or toolchain. |
| **Cmajor / Faust** | GPLv3 or commercial (Cmajor) / LGPL (Faust) | Dedicated sample-level DSP languages for writing math kernels. Manifold sits one layer up: compose studio-ready Rust processors, MIDI routing, and reactive UI faces in normal JS/TS — and implement custom sample processing in your own Rust crate. |
| **Raw Web Audio / Tone.js** | MIT / Browser API | Great for basic browser routing, but hits a ceiling quickly (no phase vocoder, granulator, retrospective loop ring, tape deck, or sample-accurate MIDI arpeggiator) and can never leave the browser to become a native DAW plug-in. Manifold ships a `368 KiB` core plus 7 on-demand Rust packs for both web and native. |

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

Add `synth.present((ui, live) => { ... })` and `@shamanicarts/manifold-ui-web` (`mountDeviceView(el, synth, player)`) renders the full grouped control surface, live readouts, reactive curves, and keyboard directly from the script — or hook `player.values` + `player.onControl` straight into React (`useSyncExternalStore`), Solid, Canvas, or Three.js.

---

### Score a movement offline

Export the Device above as the default export of `synth.js`, leaving browser playback in the page. Play a note for two seconds and open the filter partway through it.

```sh
echo '{"notes":[{"note":60,"duration":2,"velocity":95}],"automation":[{"time":0.573,"control":"cutoff","value":4100}]}' > cues.json
npx manifold render synth.js --score cues.json --seconds 3 --out phrase.wav
```

The same arrays work with `renderDevice(synth, { seconds: 3, notes, automation })` from `@shamanicarts/manifold/headless`. Supplying automation without notes suppresses the default demo chord in both JS and the CLI. Times are seconds rounded to the nearest sample. Changes apply in file order at a shared sample, after initial settings and before MIDI. Each node keeps its smoothing and its ringing tail. Set the render duration to include the decay.

## Install & Ship Targets

You don't need to clone or run Manifold's local dev server to use it as a library. Pick whichever ecosystem you actually work in:

### Rust (Cargo)
```sh
# Directly from GitHub right now (zero registry wait):
cargo add --git https://github.com/ShamanicArts/manifold manifold-core
# Also available in this workspace: manifold-native, manifold-web, manifold-services

# Once published to crates.io:
# cargo add manifold-core
```

### JavaScript / TypeScript (GitHub Release, Bun, pnpm, npm)
```sh
# Directly from the v0.1.0 GitHub Release tarballs (works today with zero registry account):
bun add https://github.com/ShamanicArts/manifold/releases/download/v0.1.0/shamanicarts-manifold-0.1.0.tgz
# or with pnpm / npm:
# pnpm add https://github.com/ShamanicArts/manifold/releases/download/v0.1.0/shamanicarts-manifold-0.1.0.tgz

# Once published to npm under @shamanicarts:
# bun add @shamanicarts/manifold @shamanicarts/manifold-ui-web
# pnpm add @shamanicarts/manifold @shamanicarts/manifold-ui-web
# npm install @shamanicarts/manifold @shamanicarts/manifold-ui-web
```

### Standalone Release Artifacts (`v0.1.0`)
Grab prebuilt tarballs from [GitHub Releases](https://github.com/ShamanicArts/manifold/releases/tag/v0.1.0):
- `shamanicarts-manifold-0.1.0.tgz` — JS/TS engine, `manifold` CLI, lean core `.wasm` runtimes (`manifold.wasm` + `manifold-prepared.wasm`), 7 modular `.wasm` DSP packs, and `SKILL.md`
- `shamanicarts-manifold-ui-web-0.1.0.tgz` — zero-dependency UI kit (`mountProjectView`, sliders, keyboard)
- `Manifold-linux-x86_64.tar.gz` — prebuilt Linux x86_64 `Manifold.clap` and `Manifold.vst3` plug-ins

| Target | How you run or export it |
|---|---|
| **Native Rust hosts** | `manifold-node`, `manifold-core`, `manifold-native`, and `manifold-services` via Cargo |
| **Websites, apps & plain iframes** | `startInstrument(keys)` or `startEffect(fx, { input })` (or `BrowserDeviceHost` for explicit bus routing). Auto-selects `prepared` off-thread execution with COOP/COEP, or `AudioWorklet` execution in plain iframes with zero special headers; loads needed DSP packs and custom `.wasm` modules dynamically. |
| **Native CLAP plug-in (Linux x86_64)** | `./scripts/build-clap.sh` → `target/clap/Manifold.clap` |
| **Native VST3 plug-in (Linux x86_64)** | `./scripts/build-vst3.sh` → `target/vst3/Manifold.vst3` |

---

## For Coding Agents

Don't grep the whole repo — start at the right door:

1. **Building *with* Manifold:** [`skills/manifold/SKILL.md`](skills/manifold/SKILL.md) — install via `npx skills add ShamanicArts/manifold` (also bundled at `node_modules/@shamanicarts/manifold/SKILL.md`). Covers verified imports, the `npx manifold` CLI (`describe`, `packs`, `inspect`, `render`, `preview`, `package`, `export`), all 101 primitives across core + packs, `chain()`, readable choice names/booleans, rich `startInstrument` / `startEffect` players + `mountDeviceView`, custom Rust `.wasm` nodes, and CLAP/VST3 export.
2. **Contributing *to* Manifold:** [`AGENTS.md`](AGENTS.md) — crate ownership, real-time audio invariants, MIT-only dependency boundaries, build/test commands, and commit policy.
3. **WebMCP (`navigator.modelContext`):** the experiment workbench registers 7 live JSON-Schema tools (`manifold_get_source`, `manifold_apply_source`, `manifold_list_primitives`, `manifold_get_graph`, `manifold_set_parameter`, `manifold_send_note`, `manifold_get_skill`) directly onto `navigator.modelContext` and exposes the same registry in its interactive console.

---

## Local Experiment Workbench

Requires Rust (`rustup target add wasm32-unknown-unknown`) and Node 20+:

```sh
./scripts/build-wasm.sh
npm --prefix packages/manifold ci
npm --prefix packages/manifold-ui-web ci
npm --prefix web install
npm --prefix web run dev
```

- **`/`** — Live Device scripting bench: CodeMirror 6 with Manifold autocomplete, `mountProjectView` Device Face driven 100% by the left-hand script, live Rust/WASM oscilloscope + FFT, interactive console + WebMCP (`type help`), Tokyo Night / Slate / Paper themes, and one-click `Copy Skill`.

---

## Architecture at a Glance

The audio-thread guarantee is enforced at the crate boundary:

- **Rust workspace (`crates/`):**
  - `manifold-node` — lightweight `manifold-node-v1` port (`CustomNode`, `CustomNodeFactory`, typed resource/command/state-transfer/partials ports, `export_node_module!`).
  - `manifold-core` — lean real-time-safe graph compiler, `ExecutionPlan`, 54 core DSP/MIDI/CV kernels, and portable graph execution (`native` + `wasm32-unknown-unknown`) with **zero pack dependencies** (`manifold-node` + `serde_json` only).
  - `manifold-pack-{fx,spectral,main,sampler,looper,tape,analysis}` — 7 modular DSP packs built as dynamic `manifold-node-v1` `.wasm` modules (`runtime/packs/manifold-*.wasm`) and run through the exact same `CustomNode` port in `manifold-native`, CLAP, and VST3.
  - `manifold-web` — thin WebAssembly `AudioWorklet` ABI (`manifold.wasm` `373 KiB` / 39 pure generic exports, `manifold-prepared.wasm` `372 KiB` / 71 exports), loading required packs and user `.wasm` modules dynamically.
  - `manifold-native`, `manifold-plugin-host`, `manifold-clap`, `manifold-vst3`, `manifold-editor` — native audio preparation, shared lock-free plug-in host runtime, thin CLAP / VST3 format adapters, and WebView editor host.
  - `manifold-services` — OSC / TCP / UDP / Link clock adapters (strictly off the audio thread).
  - `manifold-ui` — presentation-only `egui` client.
- **JS/TS packages (`packages/`):**
  - `@shamanicarts/manifold` (lean `368 KiB` core `.wasm` + 7 on-demand packs + `npx manifold` CLI + `SKILL.md`) — `createDevice`, `createEffect`, `createInstrument`, `defineCustomNode`, `BrowserDeviceHost`, `BrowserGraphHost`, `LiveProjectRuntime`, `GraphWorkspace`.
  - `@shamanicarts/manifold-ui-web` — optional zero-dependency UI widgets (`mountProjectView`, `mountCompactSlider`, `mountKeyboard`, `composition-view`, `control-panel`).

### Verification

```sh
cargo test -p manifold-core -p manifold-services
./scripts/build-wasm.sh
npm --prefix web test
npm --prefix web run build
```

*Manifold Studio (the 5-view live authoring IDE built on top of Manifold) lives in a separate repository; everything here is the MIT-licensed core engine, browser/widget runtime, and plug-in build framework.*

## License

MIT — see [LICENSE](LICENSE).
