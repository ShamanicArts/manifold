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
   - Code running inside audio `process()` callbacks must **never** acquire locks, allocate or free heap memory, perform file/network I/O, or call into JS/QuickJS.
   - Graph compilation, resource allocation, FFT/table setup, and sample preparation happen **off the audio thread** (`ExecutionPlan`, `NativeProcessor`, `PreparedRuntime`) and swap in atomically across lock-free rings/mailboxes.
   - Do not bypass the SPSC/lock-free boundary from UI callbacks, host services, or script threads.
2. **Explicit typed ports and multi-port routing:**
   - Never hardcode port index `0` for MIDI or audio routing. Match inputs and outputs by their declared port kinds and labels (`output_port_label`, multi-port MIDI routing in `crates/manifold-core/src/graph/execute.rs`).
3. **External custom Rust nodes (`CustomNode` + `NodeRegistry`):**
   - External Rust DSP nodes are registered through `NodeRegistry` (see [`docs/custom-nodes.md`](docs/custom-nodes.md)).
   - The registry must travel with `NativeProject`, `PreparedNativeProject`, `GraphWorkspace`, `ProjectJsRuntime`, `GraphHost`, and the CLAP/VST3/Wasm hosts so live graph edits, sample replacement, save/reopen, and native JS packaging all resolve custom nodes consistently.
4. **Single source of truth for node catalogs and skills:**
   - Rust node/port definitions in `manifold-core` drive the generated JS/TS catalog (`./scripts/check-port-catalog.sh`).
   - `skills/manifold/SKILL.md` and `packages/manifold/SKILL.md` must stay byte-identical (`diff -u skills/manifold/SKILL.md packages/manifold/SKILL.md`). Whenever you change public JS/TS APIs, entrypoints, or primitives, update both.

---

## 3. Repository Map

### Rust workspace (`crates/`)
| Crate | Responsibility |
|---|---|
| `crates/manifold-node` | Lightweight zero-bloat node contract (`CustomNode`, `CustomNodeFactory`, `CustomProcessCtx`, `NodeRegistry`, `EventKind`, typed resource/command port) and `manifold-node-v1` dynamic `.wasm` module ABI (`export_node_module!`). |
| `crates/manifold-pack-fx` | Modular FX DSP pack (22 effects: reverb, shimmer, delays, chorus, phaser, dynamics, saturation, filters) — dynamic `runtime/packs/manifold-fx.wasm` or statically linked via `pack-fx`. |
| `crates/manifold-pack-spectral` | Spectral/EQ/granular pack (`eq8`, `three-band-eq`, `legacy-filter`, `granulator`, `spectrum-analyzer`, `fft-spectrum`, `phase_vocoder`, `sine_bank`, `partial_nodes`, `temporal_partials`, `spectral_targets`) — dynamic `runtime/packs/manifold-spectral.wasm` or statically linked via `pack-spectral`. |
| `crates/manifold-pack-tape` | M-201 varispeed tape deck + Beat Shuffle (`tape_deck`, `manifold/tape-deck`, and standalone `manifold_tape_*` Wasm ABI) — dynamic `runtime/packs/manifold-tape.wasm` or statically linked via `pack-tape`. |
| `crates/manifold-pack-sampler` | Sample region, sample instrument, and sample analysis library crate. |
| `crates/manifold-pack-looper` | Loop capture, loop layer, looper control, and capture timing library crate. |
| `crates/manifold-core` | Pure MIT, real-time-safe graph compiler, `ExecutionPlan`, core DSP primitives, `MidiArpeggiator`, and portable graph execution (`native` + `wasm32-unknown-unknown`). |
| `crates/manifold-web` | Thin `wasm32` ABI for browser `AudioWorklet` (`manifold.wasm` and `manifold-prepared.wasm`), both loading dynamic `manifold-node-v1` packs & custom nodes on demand. |
| `crates/manifold-native` | Native project parsing, off-thread preparation, state handoff, sample/loop publication, and Rust `GraphWorkspace`. |
| `crates/manifold-project-js` | Native QuickJS control-thread runtime (`rquickjs`), bounded execution budgets, and packaged JS project host (strictly off the audio thread). |
| `crates/manifold-services` | Native host services (OSC, TCP/UDP, clock/Link adapters) — strictly off the audio thread, zero GPL. |
| `crates/manifold-plugin-host` | Shared lock-free native plug-in runtime (`GraphHost`) bridging format adapters and live edits. |
| `crates/manifold-clap` | Thin MIT CLAP plug-in adapter. |
| `crates/manifold-vst3` | Thin VST3 plug-in adapter. |
| `crates/manifold-editor` | Native WebView editor host binary for plug-in UIs. |
| `crates/manifold-ui` | Presentation-only `egui` client. |
| `projects/fx-slot-swap-rust` | Rust workspace example demonstrating host-driven FX slot swapping. |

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
# Rust core, services, and QuickJS host tests
cargo test -p manifold-core -p manifold-services
cargo test -p manifold-project-js --test custom_nodes --test interrupted_array_search

# WebAssembly runtimes (requires: rustup target add wasm32-unknown-unknown)
./scripts/build-wasm.sh
./scripts/build-prepared-wasm.sh

# JS/TS catalog parity, TypeScript check, Node tests, and workbench build
npm --prefix packages/manifold ci
npm --prefix packages/manifold-ui-web ci
npm --prefix web install
npx --prefix web tsc --project packages/manifold/tsconfig.json
npm --prefix web test
npm --prefix web run build

# Skill parity
diff -u skills/manifold/SKILL.md packages/manifold/SKILL.md

# Native Linux x86_64 plug-in bundles (when touching native/plugin crates)
./scripts/build-clap.sh
./scripts/build-vst3.sh
```

Write tests that verify real behavior someone depends on (audio output, state round-trip, real-time safety, port routing, rejection of invalid edits) — not brittle snapshots of incidental implementation details.

---

## 5. Commit & Attribution Policy

- **Human authorship only:** Commits are authored by the human contributor responsible for the change.
- **No `Co-Authored-By:` trailers and no AI/agent/bot author or committer names/emails.** CI (`commit-attribution`) scans every commit and fails automatically if any `Co-Authored-By:` trailer or AI tool identity appears.
