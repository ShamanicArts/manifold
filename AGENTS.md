# AGENTS.md — Contributing to Manifold

This file is for contributors working **on** the Manifold library (`ShamanicArts/manifold`).
If you are building an instrument, effect, website, or plug-in **with** Manifold as a downstream dependency, read [`skills/manifold/SKILL.md`](skills/manifold/SKILL.md) (also installed via `npx skills add ShamanicArts/manifold` or bundled at `@shamanicarts/manifold/SKILL.md`).

---

## 1. Scope & License Boundaries

Manifold is an **MIT-licensed audio engine and plug-in framework**.

- **Library only:** Downstream products, commercial apps, bespoke instruments, and studio workspaces belong in separate repositories — never here.
- **MIT-clean dependency graph:** Never introduce GPL, LGPL, or AGPL dependencies (for example `rusty_link`) anywhere in `Cargo.toml` or `Cargo.lock`.
- **No vendored third-party dumps or prebuilt bundles:** Do not commit vendored upstream crates under `vendor/` or prebuilt `.bundle.js` files. CI rejects both.

---

## 2. Non-Negotiable Architectural Invariants

1. **Real-time audio thread discipline:**
   - Code running inside audio `process()` callbacks must **never** acquire locks, allocate or free heap memory, perform file/network I/O, or call into JS/PsychoScript.
   - Graph compilation, resource allocation, FFT/table setup, and sample preparation happen **off the audio thread** (`ExecutionPlan`, `NativeProcessor`, `PreparedRuntime`) and swap in atomically across lock-free rings/mailboxes.
   - Do not bypass the SPSC/lock-free boundary from UI callbacks, host services, or script threads.
2. **Explicit typed ports and multi-port routing:**
   - Never hardcode port index `0` for MIDI or audio routing. Match inputs and outputs by their declared port kinds and labels (`output_port_label`, multi-port MIDI routing in `crates/manifold-core/src/graph/execute.rs`).
3. **Pure Ports & Adapters (`manifold-node-v1`) + zero bespoke core backdoors:**
   - Official packs and external user Rust nodes cross the **exact same `manifold-node-v1` port** (`CustomNode` + `CustomNodeFactory` + `NodeRegistry`: `process`, `set_parameter`, `parameter_target`, `send_event`, `meter`, `reset`, `receive_resource`, `export_resource`, `apply_command`, `transfer_state_from`, `always_active`, and typed `audio` / `control` / `midi` / `partials` wires). See [`docs/custom-nodes.md`](docs/custom-nodes.md).
   - Never add subsystem-specific exports (like `manifold_tape_*`, `manifold_sample_*`, `manifold_capture_*`, `manifold_main_*`, `manifold_analysis_*`) back into `manifold-web`. Core `manifold.wasm` keeps only generic graph/bus/event/meter/resource/command/dynamic-module exports (39 total), and `cargo check -p manifold-core --no-default-features` must always build with zero pack crates linked.
   - Any pack crate that another pack crate depends on as an `rlib` must gate `export_node_module!` behind `default = ["module"]` and be depended on with `default-features = false` so `cdylib` Wasm builds never collide on `manifold_node_*` symbols.
   - The `NodeRegistry` must travel with `NativeProject`, `PreparedNativeProject`, `GraphWorkspace`, `ProjectJsRuntime`, `GraphHost`, and the CLAP/VST3/Wasm hosts so live graph edits, sample replacement, save/reopen, and native JS packaging all resolve packs and custom nodes consistently.
4. **Single source of truth for node catalogs and skills:**
   - Rust node/port definitions in `manifold-core` drive the generated JS/TS catalog (`./scripts/check-port-catalog.sh`).
   - `skills/manifold/SKILL.md` and `skills/manifold/references/*` must stay byte-identical to `packages/manifold/SKILL.md` and `packages/manifold/references/*` (`diff -ru skills/manifold packages/manifold` on those files). Whenever you change public JS/TS APIs, entrypoints, packs, or primitives, update both.

---

## 3. Repository Map

### Rust workspace (`crates/`)
| Crate | Responsibility |
|---|---|
| `crates/manifold-node` | Lightweight zero-bloat node contract (`CustomNode`, `CustomNodeFactory`, `CustomProcessCtx`, `NodeRegistry`, `EventKind`, `SignalKind::{Audio, Control, Midi, Partials, Ambisonics}`, `drain_midi_output`, `receive_resource` / `export_resource` / `apply_command` / `transfer_state_from` / `always_active`) and `manifold-node-v1` dynamic `.wasm` module ABI (`export_node_module!`). |
| `crates/manifold-faust` | Pure-MIT opt-in adapter bridging Faust-compiled Rust DSP (`faust -lang rust`) into `CustomNode` / `CustomNodeFactory` (zero GPL/LGPL dependencies; never linked by `manifold-core` or `manifold-native`). |
| `crates/manifold-pack-fx` | Modular FX DSP pack (32 effects: reverb, shimmer, FDN tank, diffuser, early reflections, convolver, OTT multiband dynamics, delays, chorus, phaser, analog filter, wavefolder, modal bank, dynamics, saturation) — dynamic `runtime/packs/manifold-fx.wasm` or optional `rlib`. |
| `crates/manifold-pack-synth` | Synthesis & physical modeling pack (7 nodes: `wavetable-osc`, `fm-operator`, `plucked-string`, `mseg`, `bowed-string`, `membrane-drum`, `chaos-osc`) — dynamic `runtime/packs/manifold-synth.wasm` or optional `rlib`. |
| `crates/manifold-pack-spatial` | First-Order Ambisonics (ACN/SN3D) & 3D spatialization pack (7 nodes: `foa-encoder`, `foa-rotator`, `foa-binaural`, `foa-decoder`, `foa-mixer`, `foa-reverb`, `spatial-panner`) — dynamic `runtime/packs/manifold-spatial.wasm` or optional `rlib`. |
| `crates/manifold-pack-daw` | DAW mixing, timeline & metering pack (7 nodes: `channel-strip`, `bus-mixer`, `clip-player`, `midi-clip`, `automation-lane`, `loudness-meter` EBU R128, `crossfade-router`) — dynamic `runtime/packs/manifold-daw.wasm` or optional `rlib`. |
| `crates/manifold-pack-compose` | Algorithmic, generative & microtonal composition pack (6 nodes: `euclidean-seq`, `step-sequencer`, `turing-machine`, `chord-engine`, `markov-melody`, `microtonal-mapper`) — dynamic `runtime/packs/manifold-compose.wasm` or optional `rlib`. |
| `crates/manifold-pack-spectral` | Spectral/EQ/granular/additive pack (13 nodes: `eq8`, `three-band-eq`, `vocoder`, `granulator`, `spectrum-analyzer`, `fft-spectrum`, `phase-vocoder`, `partial-set`, `partial-shape`, `partial-drive`, `partial-morph`, `temporal-resynth`, `sine-bank`) — dynamic `runtime/packs/manifold-spectral.wasm` or optional `rlib`. |
| `crates/manifold-pack-main` | Multi-voice additive/spectral voice bank pack (`voice_bank/` + `main-voice-bank`) — dynamic `runtime/packs/manifold-main.wasm`, consumed by native hosts through the same `CustomNode` port. |
| `crates/manifold-pack-sampler` | Sample playback pack (`sample-region`, `sample-instrument`, sample analysis) — dynamic `runtime/packs/manifold-sampler.wasm`, or linked as an `rlib` by native hosts (`manifold-native`) and registered as `manifold/*` custom nodes. |
| `crates/manifold-pack-looper` | Looping & retrospective capture pack (10 nodes: `loop-capture`, `retrospective-capture`, `loop-layer`, `playback-gate`, `transport-state`, `record-state`, `record-mode-policy`, `musical-quantizer`, `tempo-inference`, `forward-commit-scheduler`) — dynamic `runtime/packs/manifold-looper.wasm`, or linked as an `rlib` by native hosts (`manifold-native`) and registered as `manifold/*` custom nodes. |
| `crates/manifold-pack-tape` | M-201 varispeed tape deck + Beat Shuffle (`tape_deck`, `manifold/tape-deck`, and standalone `manifold_tape_*` Wasm ABI) — dynamic `runtime/packs/manifold-tape.wasm`, or linked as an `rlib` by native hosts (`manifold-native`) and registered as `manifold/*` custom nodes. |
| `crates/manifold-pack-analysis` | Standalone off-thread sample/pitch/spectral analysis worker Wasm module (`runtime/packs/manifold-analysis.wasm`). |
| `crates/manifold-core` | Pure MIT, real-time-safe graph compiler, `ExecutionPlan`, 55 core DSP/MIDI/CV primitives, and portable graph execution (`native` + `wasm32-unknown-unknown`). Builds with zero packs under `--no-default-features`. |
| `crates/manifold-web` | Thin `wasm32` ABI for browser `AudioWorklet` (`manifold.wasm` 39 generic exports, `manifold-prepared.wasm`), both loading dynamic `manifold-node-v1` packs & user custom `.wasm` nodes on demand. |
| `crates/manifold-native` | Native project parsing, off-thread preparation, state handoff, sample/loop publication, and Rust `GraphWorkspace`. |
| `crates/manifold-project-js` | Pure-Rust PsychoScript control-thread runtime (`psychoscript`, zero C deps), bounded CPU/heap budgets, precompiled bytecode cache, resumable sessions, and packaged JS/TS project host (strictly off the audio thread). |
| `crates/manifold-services` | Native host services (OSC, TCP/UDP, clock/Link adapters) — strictly off the audio thread, zero GPL. |
| `crates/manifold-plugin-host` | Shared lock-free native plug-in runtime (`GraphHost`) bridging format adapters and live edits. |
| `crates/manifold-clap` | Thin MIT CLAP plug-in adapter (`Manifold.clap`, Graph class only). |
| `crates/manifold-vst3` | Thin VST3 plug-in adapter (`Manifold.vst3`, Graph pair only). |
| `crates/manifold-editor` | WebView editor host (`manifold-editor`) for authored web faces, creator mode and the Studio graph editor. |
| `crates/manifold-ui` | Presentation-only `egui` client (`ProjectView`). The eframe app shell is the default `app` feature; hosts that draw it themselves use `default-features = false`. |
| `crates/manifold-native-gui` | Zero-WebView native plug-in editor: `ProjectView` drawn into the DAW's window (Linux X11, macOS `NSView`, Windows Win32 `HWND`) with a CPU rasterizer, speaking the shared editor protocol (`PluginFace` = Rust twin of `web/src/plugin-runtime.js`). |

### JavaScript / TypeScript (`packages/`, `web/`, `skills/`)
| Path | Responsibility |
|---|---|
| `packages/manifold` | Published `@shamanicarts/manifold` library: Device DSL (`createDevice`, `createEffect`, `createInstrument`), `defineCustomNode`, `startInstrument` / `startEffect`, `BrowserDeviceHost`, `BrowserGraphHost`, `LiveProjectRuntime`, `GraphWorkspace`, and compiled `.wasm` runtimes. |
| `packages/manifold-ui-web` | Zero-dependency `@shamanicarts/manifold-ui-web` browser UI kit (`mountProjectView`, `mountCompactSlider`, keyboard, control panels). |
| `skills/manifold/SKILL.md` | Consumer-facing Agent Skill (kept byte-identical to `packages/manifold/SKILL.md`). |
| `web/` | Standalone live experiment workbench (`index.html`, `src/public-start.js`) and Node integration test suite (`web/tests/`). |
| `examples/` | Standalone authoring examples, including [`examples/custom-tape-saturator/`](examples/custom-tape-saturator/). |

---

## 4. Build & Verification

Before pushing or opening a PR, run the checks matching what you changed:

```sh
# Rust formatting, lints, and tests (every crate except the GUI clients
# manifold-editor and manifold-ui, which need GTK/WebKit dev headers)
RUST_PACKAGES="-p manifold-node -p manifold-faust -p manifold-core -p manifold-native-gui \
  -p manifold-pack-analysis -p manifold-pack-fx -p manifold-pack-synth \
  -p manifold-pack-spatial -p manifold-pack-daw -p manifold-pack-compose -p manifold-pack-looper \
  -p manifold-pack-main -p manifold-pack-sampler -p manifold-pack-spectral -p manifold-pack-tape \
  -p manifold-web -p manifold-native -p manifold-project-js -p manifold-services \
  -p manifold-plugin-host -p manifold-clap -p manifold-vst3 -p manifold-auv3"
cargo fmt --all --check
cargo clippy $RUST_PACKAGES --all-targets -- -D warnings
cargo test $RUST_PACKAGES

# WebAssembly runtimes (requires: rustup target add wasm32-unknown-unknown)
./scripts/build-wasm.sh
./scripts/build-prepared-wasm.sh

# JS/TS catalog parity, TypeScript check, Node tests, and workbench build
npm --prefix packages/manifold ci
npm --prefix packages/manifold-ui-web ci
npm --prefix web install
npm --prefix web run format:check
npx --prefix web tsc --project packages/manifold/tsconfig.json
npm --prefix web test
npm --prefix web run build

# Skill parity
diff -u skills/manifold/SKILL.md packages/manifold/SKILL.md
diff -ru skills/manifold/references packages/manifold/references

# Lean core (zero pack crates linked)
cargo check -p manifold-core --no-default-features

# Native Linux x86_64 plug-in bundles (when touching native/plugin crates)
./scripts/build-clap.sh
./scripts/build-vst3.sh
```

### Release Cycle Checklist (Mandatory on Every `vX.Y.Z` Release)
Manifold distributes **Rust crates on crates.io** and **JS/TS packages on JSR (`jsr:@shamanicarts/manifold`, `jsr:@shamanicarts/manifold-ui-web`)** plus offline GitHub Release `.tgz` tarballs — **never** on npmjs.org. A release is **not** finished until every step below is done:
1. Bump workspace `Cargo.toml`, internal crate dependency versions, `packages/*/package.json`, `packages/*/jsr.json`, and `deno.json` `imports` to `X.Y.Z`.
2. Update release version references across `README.md`, `docs/authoring.md`, `packages/manifold/README.md`, `packages/manifold-ui-web/README.md`, `skills/manifold/SKILL.md`, and `packages/manifold/SKILL.md` (keeping `skills/manifold` and `packages/manifold` byte-identical; never write bare `npx manifold` or imply npmjs.org publication).
3. Run the verification checks above + `bunx jsr publish --dry-run --allow-dirty`, tag `vX.Y.Z`, push to `main` + tag (which automatically triggers `.github/workflows/publish-jsr.yml` via GitHub OIDC), and publish the GitHub Release with offline `.tgz` tarballs + native Linux artifacts.
4. Publish all 21 library crates to crates.io in topological order via `./scripts/publish-crates.sh` and verify `manifold-audio`, `manifold-core`, `manifold-ui`, and `manifold-native-gui` resolve at `X.Y.Z` on crates.io, and verify live `pnpm add jsr:@shamanicarts/manifold jsr:@shamanicarts/manifold-ui-web` resolves and renders audio.

Write tests that verify real behavior someone depends on (audio output, state round-trip, real-time safety, port routing, rejection of invalid edits) — not brittle snapshots of incidental implementation details.

---

## 5. Coding Style & Hygiene

- **Minimal dependencies.** Add a crate or npm package only when it earns its place, and keep it MIT-clean (§1). `manifold-core` depends on no pack crates. The JS packages stay dependency-light: plain ESM with hand-authored `.d.ts` files, usable without a bundler.
- **Readable, breathable code.** Write code for the next reader. No token-golfed multi-statement one-liners, no long chained ternaries, no clever compression that hides control flow. Name things for what they mean in the audio domain.
- **Formatters and lints are enforced in CI:**
  - Rust: `rustfmt.toml` (`edition = "2024"`, `max_width = 100`) — run `cargo fmt --all`.
  - Rust: `cargo clippy --all-targets -- -D warnings` must be clean. Fix lints in code. A narrow `#[allow(clippy::...)]` is acceptable only where the lint is genuinely wrong for the site (for example `too_many_arguments` on a DSP kernel, or `not_unsafe_ptr_arg_deref` on an FFI entry point), with a short comment saying why. Never blanket-allow lints at crate level.
  - JS/TS: Prettier (`.prettierrc.json`) — run `npm --prefix web run format:check`.
- **Focused modules.** Split files by responsibility. When a consumer-facing file grows past roughly 600 lines, it is usually doing more than one job; break it up along those jobs rather than letting it grow.
- **Invariants first.** Style never overrides §2: real-time audio discipline, typed multi-port routing, and the single `manifold-node-v1` port still come first.

---

## 6. Commit & Attribution Policy

- **Human authorship only:** Commits are authored by the human contributor responsible for the change.
- **No `Co-Authored-By:` trailers and no AI/agent/bot author or committer names/emails.** CI (`commit-attribution`) scans every commit and fails automatically if any `Co-Authored-By:` trailer or AI tool identity appears.
