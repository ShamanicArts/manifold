---
name: manifold
description: Build audio engines, websites, embedded HTML/iframe audio widgets, custom Rust DSP nodes, and native CLAP/VST3 plug-ins powered by Manifold (`@shamanicarts/manifold`, `@shamanicarts/manifold/browser`, `@shamanicarts/manifold/headless`, `@shamanicarts/manifold/live-project`, `@shamanicarts/manifold/ui`, and Rust `manifold-audio` on crates.io). Use whenever installing Manifold as a library, embedding Rust/WASM audio in a website or iframe, authoring or verifying DSP devices headlessly with the local `manifold` CLI, building custom Rust nodes, or exporting native VST3/CLAP plug-ins.
---

# Manifold — Agent Skill

For sample-accurate dynamic MIDI see [Timed pack output](references/timed-pack-output.md).

For fractional meters and independent transport ownership see [Link clock](references/link-clock.md).

For repeated attacks and stereo pitch measurements see [Note analysis](references/note-analysis.md).

For source-aligned, editable onset cuts see [Slice landmarks](references/landmarks.md).

For Rust sample groups with linked microphones see [Choosing a linked take](references/take-sequence.md).

Manifold (`ShamanicArts/manifold`, MIT) is an importable Rust/WASM + JavaScript audio library and CLI. You do **not** need to clone the repo or boot a browser to author and verify DSP — install the packages, use the `manifold` CLI to inspect and render real Rust/WASM audio headlessly in Node, and embed the exact same `Device` in websites, iframes, or native CLAP/VST3 plug-ins.

Read focused references only when you need them:
- Browser embedding, iframes, Manifold UI Kit (`manifold-ui.css`, `theme`, `widgets`, `dsp-widgets`, `analysis-widgets`, `mixing-widgets`, `synth-widgets`, `workflow-widgets`, `sampler-widgets`, `scope-widgets`, `generative-widgets`, `daw-widgets`, `control-panel`, `mountDeviceView`), `LiveProjectRuntime`: `references/browser-ui.md` (visual reference: `references/house-reference.png`)
- External custom Rust DSP nodes (`CustomNode`, `defineCustomNode`): `references/custom-rust-nodes.md`
- Native Rust, CLAP & VST3 plug-in builds: `references/native-plugins.md`
- Preserve retriggers over held gates with [Step V2 and AttackGate](references/step-v2.md) in Rust.

Older projects may omit sample-region pingPong, gain-computer floorDb and wavetable-osc unisonBlend, unisonStack, phaseOffset, spectralMode and spectralAmount. Both readers keep processor defaults for those additions. Always supply required original parameters.

For a moving table of partials use `scannedBank`. Load consecutive `.partials({target,fundamental,values})` slots before starting. Connect a 0–1 control to position. It reads that lane every 16 synth frames and carries the remaining interval across host calls. Smooth, contrast and speed match temporalResynth. Use separate partial ports when transforming sets between processors at graph block rate. Reset keeps the table. Command 1 clears it.

For allpass, comb, mod-delay and delay-tap, inspect `parameter.description.prepared` or the Device parameter's `prepared` field. Use `setPrepared(ms)` on the graph parameter to reject values that need more storage. A 2 s comb needs `config: {maxDelayMs: 2000}` at construction. The default is 50 ms for comb and 10 ms for allpass. Changing capacity requires graph preparation. Existing `set` and serialized parameter ranges preserve catalog semantics. Delay-tap only guarantees the requested milliseconds, even when its padded buffer holds more.

A granulator with `config: {resetSeed: 17, immediateFirstGrain: true}` restarts its random stream on engine reset and schedules a grain immediately. The window may start at zero gain. Seeds 1–16777215 are exact across the portable formats. Omit both options for the existing free-running effect. Zero continues the stream. A MIDI gate downstream does not reset the source.

## 1. Install

**Manifold is NOT published to npmjs.org — by design.** Rust crates publish to **[crates.io](https://crates.io/crates/manifold-audio)** (`cargo add manifold-audio`); JS/TS packages publish to **[JSR](https://jsr.io/@shamanicarts)** (`jsr:@shamanicarts/manifold`, including `@shamanicarts/manifold/ui*`), and the self-contained `manifold` CLI installs from GitHub Releases (`install.sh` / `manifold.tgz`) or Deno JSR — never run bare `npx manifold`.

```bash
# CLI (self-contained, zero npmjs.org; run `manifold upgrade` to update):
curl -fsSL https://raw.githubusercontent.com/ShamanicArts/manifold/main/install.sh | sh
# Cross-platform / Windows: npm i -g https://github.com/ShamanicArts/manifold/releases/latest/download/manifold.tgz
# Deno (straight from JSR): deno install -gA -n manifold jsr:@shamanicarts/manifold/cli

# Rust (Cargo / crates.io):
cargo add manifold-audio
# Or full native UI + editor + CLAP/VST3 export: cargo add manifold-audio --features full

# JavaScript / TypeScript library — from JSR (npm, pnpm, Yarn, Bun, Deno — NOT on npmjs.org):
npx jsr add @shamanicarts/manifold
# or pnpm: pnpm add jsr:@shamanicarts/manifold
# or Bun:  bunx jsr add --bun @shamanicarts/manifold
# or Yarn: yarn add jsr:@shamanicarts/manifold
# or Deno: deno add jsr:@shamanicarts/manifold
```

| Entrypoint | Purpose |
|---|---|
| `'@shamanicarts/manifold'` | Creative front door: `createDevice`, `createEffect`, `createInstrument`, `createRack` (`chain`, `mix`, `wetDry`, `tap`, `modulate`, `expose`, `macro`, `preset`, `poly`, `validate`), `defineCustomNode`, `describePrimitive`, `listPrimitives`, `GraphContractError`, `audio`, `midi`, and 160 DSP primitives (66 core + 94 across 11 on-demand packs: `fx`, `synth`, `spatial`, `daw`, `compose`, `spectral`, `main`, `sampler`, `looper`, `tape`, `analysis`) |
| `'@shamanicarts/manifold/browser'` | `createAudioSession`, `preloadDevice`, `startInstrument`, `startEffect` (players with `toProjectJson`, `toPresentation`, `setControl`, `setControls`, `loadPreset`, `getControl`, `values`, `controls`, `presets`, `onControl`, `readMeters`, `readMetersBatch`, `sendCommand`, `uploadResource`, `replaceSample`, `readTap`, `replaceDevice`, `setTransport`, `getTransport`, `setIdleSleep`), `loadSample`, `createSharedControlRing`, `BrowserDeviceHost`, `BrowserGraphHost` |
| `'@shamanicarts/manifold/headless'` | `renderDevice`, `analyzeAudio`, `analyzePitches`, `compareAudio`, `encodeWav`, `decodeWav` — real `manifold.wasm` DSP in Node |
| `'@shamanicarts/manifold/confined'` | `runConfinedDevice(source, { typescript, timeoutMs })` — run untrusted or AI-generated Device `.js` / erasable `.ts` (written verbatim, `export default device`) inside the PsychoScript sandbox (no `fetch`, `fs`, `process`, timers, `eval`, `Proxy`); returns `{ ok, project, view, presets, warnings, logs }` or `{ ok: false, error: { kind, message, location, suggestions } }`, never throws. `createConfinedControllerSession` / `restoreConfinedControllerSession` save a live controller's JS state to bytes and resume it. Needs the optional peer `psychoscript@^0.20.0` |
| `'@shamanicarts/manifold/rack'` | Multi-module Rack composer (`createRack`) |
| `'@shamanicarts/manifold/ui-perception'` | Zero-browser deterministic UI layout solver, compact semantic `<svg>` wireframe generator, and non-blocking faceplate lints (`inspectDeviceUi`, `inspectHtmlUi`) |
| `'@shamanicarts/manifold/ui-propose'` | Deterministic procedural faceplate proposer (`proposeFaceplates`) generating 3–4 balanced `device.present(ui)` candidates with scores, SVGs, and starter code |
| `'@shamanicarts/manifold/host-services'` | `HostServices` for host-side networking, OSC bundles and Link. See `references/osc-timing.md` for scheduling and late policy. |
| `'@shamanicarts/manifold/live-project'` | `LiveProjectRuntime` — live source compilation, rollback, AST `nodeSources` (uses `acorn` for live script parsing) |
| `'@shamanicarts/manifold/ui'` | **Batteries-included Manifold UI Kit** (zero `acorn` dependency, continuous touch + mouse support): 28 `THEME_PRESETS` + `registerTheme` + full semantic/palette/well/audio CSS tokens + skin renderer hooks, touch drag helpers (`enableTouchSurface`, `bindContinuousDrag`), floating context menus (`openContextMenu`, `attachContextMenu`, `closeContextMenu` supporting `action`, `section`, `separator`, `toggle`, `chips`, and unipolar/bipolar `slider` rows), core controls (`mountCompactSlider` + `setModulation`, `mountDropdown`, `mountToggle`, `mountSegmented`, `mountRadio`, `mountNumberBox`, `mountButton`, `mountKnob` + `setModulation`/`contextMenu`, `mountDonut`, `mountXYPad`, `mountMeter`, `mountTabs`, `mountSettingsPanel`), DSP visualizers (`mountAdsr`, `mountEq`, `mountLfo`, `mountWaveform`, `mountCurve`, `mountPadGrid`, `mountStepGrid`), metering & scopes (`mountSpectrum`, `mountVectorscope`, `mountDynamicsHistory`, `mountOscilloscope`, `mountLoudnessMeter`, `mountTransferPlot`), mixing (`mountFader` + `contextMenu`, `mountSpatialPanner`), modulation (`mountModMatrix`, `mountMseg`, `mountWavetableView`, `mountGranularView`, `mountPieDial`, `createModulationSession`, `attachPieModOverlay`), sampling crates (`mountSampleSlicer`, `mountKeyzoneMap`, `mountDrumRack`), generative & rack (`mountHarmonicEditor`, `mountEuclidean`, `mountHarmonicGrid`, `mountChainRack`), DAW UI (`mountTransportBar`, `mountTimeline`, `mountAutomationCurve`, `mountClipLauncher`, `mountChannelStrip`, `mountBrowser`), performance & workflow (`mountPianoRoll`, `mountPatchbay`, `mountPresetBar`, scale-aware `mountKeyboard` with `'highlight'`/`'fold'`, `mountChordPads`, `mountPerformanceDeck`, dev-only `mountAuditionBar` with `onBeforePlay`), `mountDeviceView`, and projected control panels (`mountControlPanel`, `placeProjectedPanel`). |
| `'@shamanicarts/manifold/ui/widgets'` | Standalone sub-entrypoints (`/theme`, `/widgets`, `/context-menu`, `/pie-dial`, `/mod-session`, `/pie-mod-overlay`, `/dsp-widgets`, `/analysis-widgets`, `/mixing-widgets`, `/synth-widgets`, `/workflow-widgets`, `/sampler-widgets`, `/scope-widgets`, `/generative-widgets`, `/daw-widgets`, `/chord-pads`, `/audition-bar`, `/touch-drag`, `/bind`, `/grid`, `/rack`, `/control-panel`) + `'@shamanicarts/manifold/ui/manifold-ui.css'` |

## 2. The Fast Loop (`manifold` CLI)

**Do not spelunk `node_modules/` or write throwaway Playwright/HTTP harnesses just to verify DSP.** Use the `manifold` CLI (installed via `install.sh`, `npm i -g .../releases/latest/download/manifold.tgz`, or `deno install -gA -n manifold jsr:@shamanicarts/manifold/cli`; never run bare `npx manifold`):

```bash
# 1. Discover idioms, exact ports, parameter names, [min..max], defaults & choices (zero guessing):
manifold guide            # or `guide poly|macros|presets|device|browser|headless`
manifold describe list
manifold describe modulatedSvf --json

# 1b. See which .wasm ships which primitives: core manifold.wasm vs on-demand packs (sizes, ports, param counts).
manifold packs
manifold packs manifold-fx --json   # or `packs core`

# 2. Optional: scaffold a minimal runnable starter (--effect, --instrument, --rack, or --blood; add --web for a Manifold House UI shell):
manifold init my-fx --effect
manifold init my-synth --instrument --web
manifold init my-rack --rack
manifold init my-blood-fx --blood
manifold build my-blood-fx   # runs @budget(max_heap_allocs: 0) blood test + compiles Wasm (ABI-verified) & native cdylib

# 3. Validate graph topology, I/O buses, controls, ranges, and catch unwired/silent nodes (accepts .js or erasable .ts; exits 2 on error):
manifold inspect effect.js --json
#    Zero-browser UI perception: compact semantic SVG wireframe + advisory layout hints (accepts device.js, index.html, or a directory):
manifold inspect instrument.js --ui
manifold inspect . --ui --ui-svg wireframe.svg
#    Generate 3–4 balanced, prose-free device.present() faceplate candidates with layout scores, SVGs, and code:
manifold inspect instrument.js --propose-layouts
#    Untrusted or generated code? Add --confined: the file is never imported by Node, it runs in the
#    PsychoScript sandbox (needs optional peer `psychoscript`); errors keep their line, column and suggestions:
manifold inspect generated.ts --confined --json

# 4. Render real Rust/WASM audio headlessly in Node (~0.2s, zero browser):
#    Checks RMS/peak dBFS, NaN/Inf, clipping, silence, stereo correlation, AND proves controls change the sound:
manifold render effect.js --input chord --compare cutoff=300:8000 --compare drive=1:15 --json
manifold render instrument.js --note 60,64,67 --preset "Glass Arp" --analyze pitches --out take.wav
#    Move a control while a note rings. Times are seconds, velocity is MIDI 0–127.
echo '{"notes":[{"note":60,"duration":2}],"automation":[{"time":0.573,"control":"cutoff","value":4100}]}' > cues.json
manifold render instrument.js --score cues.json --seconds 3 --out phrase.wav
manifold render custom-fx.js --module ./my_node.wasm --input sine --compare fold=1:7
manifold render generated.ts --confined --input chord --json

# 5. Audition live in a browser (auto free port, application/wasm MIME):
#    Passing a bare .js serves an auto-generated slider UI; passing a directory serves its index.html + node_modules/.
manifold preview effect.js
manifold preview . --port 0

# 6. Package & export any Device straight into native CLAP + VST3 plug-in bundles (standalone via crates.io, zero repo clone):
manifold package instrument.js --out ./dist-pkg
manifold export instrument.js --out ./dist-plugin --check
manifold export instrument.js --out ./dist-plugin --scripting auto --install
```

For the same custom face in a plug-in, declare `device.webView({role:'instrument', source, dependencies, height, layout})` on the Device. Export the Device or its package manifest. Use `createDevicePackage(player)` for the face plus accepted browser edits. Raw `toProjectJson()` saves graph state only. The native WebView supports named parameter reads, writes, batches and DAW automation. Keep website-only markup, live `.present()` closures, file access, note injection and analysis outside that promise. Open the exported editor and exercise a control in both directions before claiming parity.

At runtime in JS/Node you can also call `describePrimitive('modulated-svf')` / `listPrimitives()` directly from `@shamanicarts/manifold`, or check `node_modules/@shamanicarts/manifold/parameter-names.generated.d.ts` (includes `[min..max, def]` inline) and `catalog.generated.d.ts`.

## 3. Core Rules

For overlapping strikes on the same key use [scoped note expression](references/scoped-expression.md) to identify each attack, gesture and release.

1. **Always author through `Device` (`createDevice`, `createEffect`, `createInstrument`).** `createEffect` declares stereo `audio` input/output buses by default and `createInstrument` declares a `midi` input + stereo `audio` output (use `createDevice` for custom mono or multi-channel buses). Declare nodes, typed connections, controls, and presentation once; the exact same `Device` runs in headless Node, browsers, plain iframes, and native CLAP/VST3 hosts. Never drop to low-level `createGraphWorkspace` for normal authoring.
2. **Audio stays lock-free in Rust/WASM.** Never use `ScriptProcessorNode`. All DSP runs in Rust/WASM inside an `AudioWorklet` (browser) or `manifold.wasm` (headless Node).
3. **Browser execution adapts automatically (COOP/COEP optional) + modular dynamic packs + lock-free SAB ring:** `startInstrument`, `startEffect`, and `BrowserDeviceHost` run `prepared` mode (`SharedArrayBuffer`, off-thread graph compilation) when cross-origin isolated and `worklet` mode in plain pages and iframes (auto-attaching `createSharedControlRing()` from `@shamanicarts/manifold/browser` when `crossOriginIsolated` for zero-alloc AudioWorklet MIDI/parameter/meter IPC). Both modes load the lean core (`manifold.wasm` / `manifold-prepared.wasm`, 39 generic exports) plus only the needed on-demand `manifold-node-v1` packs (`packs/manifold-fx.wasm`, `packs/manifold-synth.wasm`, `packs/manifold-spatial.wasm`, `packs/manifold-daw.wasm`, `packs/manifold-compose.wasm`, `packs/manifold-spectral.wasm`, `packs/manifold-main.wasm`, `packs/manifold-sampler.wasm`, `packs/manifold-looper.wasm`) and any user `modules: ['./my_node.wasm']` dynamically (`packs/manifold-tape.wasm` and `packs/manifold-analysis.wasm` are standalone packs loaded explicitly by URL), so passing `modules` never changes the mode. Stateful pack/custom nodes take PCM, readbacks, and commands through `uploadNodeResource`, `exportNodeResource`, and `sendNodeCommand` (`NODE_RESOURCE`) from `@shamanicarts/manifold/wasm-bridge` (Rust side: `CustomNode::{receive_resource, export_resource, apply_command, transfer_state_from, drain_midi_output}`). First-Order Ambisonics (ACN/SN3D) travels on a single typed `ambisonics` wire (`foaEncoder -> foaRotator -> foaReverb -> foaBinaural | foaDecoder`).
   - **Mastering & anti-aliasing configs:** `distortion`, `waveShaper`, and `wavefolder` default to `{ config: { oversample: 2 } }` (`1 | 2 | 4 | 8` linear-phase half-band FIR with exact PDC; pass `{ config: { oversample: 1 } }` for zero-latency tracking); `analogFilter` accepts `{ config: { oversample: 1 | 2 | 4 | 8 } }` (default `1`); `limiter` defaults to `{ config: { lookaheadMs: 2, truePeak: true } }` (4× ITU-R BS.1770 ISP detection + O(1) lookahead PDC; pass `{ config: { lookaheadMs: 0, truePeak: 0 } }` for zero-latency tracking).
   - **Native DAW substrate & host contracts (`manifold-audio` / Rust, `--features daw-substrate` or `full`):** `CustomNode` requires `Send` only (no `Sync`, wrapping `!Sync` third-party plugins safely) and supports `drain_midi_output_timed` for sample-accurate in-block MIDI dispatch plus `resource::OPAQUE_STATE` (`10`) for NaN-free binary state export/import; `ExecutionPlan` and `NativeProcessor` expose piecewise `TempoMap`/`TransportSpan`, lock-free multi-core `AudioWorkerPool` (`process_parallel*`), stereo + FOA Ambisonics PDC delay alignment, `apply_command`/`export_resource`, `TimedAutomationRamp` + RT-safe Touch/Latch/Write/Trim capture & Douglas-Peucker thinning, faster-than-RT `OfflineRenderer` stem bouncing, and `FrozenProcessor`/`FrozenTrack` track freeze; opt-in crates `manifold-stream` (`manifold/stream-player`, `manifold/stream-recorder`, dual-ring `LoopedPlaybackStream`, `MultiTrackRecorder`, 4-LOD `StreamingPeakCache`, `WarpMap`/WSOLA), `manifold-io` (`AudioIoBackend`/`LoopbackAudioBackend` + opt-in `CpalAudioBackend`/`MidirMidiBackend` via `io-hardware`, `MidiBlockAligner`, MLS `DuplexLatencyPing::correlation_curve` + `RecordingOffsetCompensator`), and `manifold-host-clap` (`HostedPluginBackend` + multi-bus `HostedPluginNode`/`ClapHostBackend`) all cross the exact same `manifold-node-v1` port; `ParameterTransactionRing` and `NativeProcessor::set_parameter_batch` share sample-accurate atomic parameter batch preflight with reverse-SPSC retirement and generation receipts (multi-edit batches require `NodeCapabilities::supports_atomic_parameter_commit`), MIDI routers negotiate `NoteOnId`/`NoteOffId`/`Panic`/per-note expression/poly-pressure across full downstream paths, `manifold-project-js` adds confined `CommandScopeGuard` + deterministic offline replay (`run_deterministic_offline_replay`), and official pack factories expose native `DevicePresentationSpec` metadata with unified `ParamScale`.
4. **Controls inherit native ranges and validate immediately:**
   - Offer [numeric envelope points and cable pickers](references/compound-editors.md) with the optional `editor` container on `mountMseg` and `mountPatchbay`.
   - Browser shortcuts in [browser-ui.md](references/browser-ui.md) cover `startEffect(desk, { inputs: { riff, bass, throw: pad } })`, `.sample(await loadSample(url))`, `player.toProjectJson()` to save accepted edits after awaiting them, and `await player.replaceDevice(nextDevice)` in `prepared` mode to compile and atomically swap another compatible `Device` off-thread with a click-free 5 ms deglitch and zero audio stop. Calling `device.toProjectJson()` saves the authored declaration.
   - `mountDeviceView`, `mountProjectView`, `presentationControls`, `BrowserDeviceHost`, and `manifold-native-gui` enforce coalesced monotonic parameter gestures by default so dragging controls never snaps back on async acknowledgements.
   - `device.control(name, param, opts?)` inherits `label`, `min`, `max`, and `default` automatically when omitted (or merges partial overrides on both built-in primitives and forwarded nested child controls).
   - Custom `min`/`max` must stay inside the native Rust parameter range (values are in the native domain, not remapped). Invalid ranges or defaults throw immediately with the exact allowed `[min, max]`.
   - Read declared controls back anytime via `device.controls.<name>` (each has `discrete` and, for choice parameters, `choices`).
   - **Readable values everywhere a value goes** (`add`, `configure`, control `default`, `setControl`, `setControls`): numbers, case-insensitive choice names (`mode: 'lowpass'` or `'Low pass'`, `waveform: 'saw'`, `leftDivision: 'dotted 1/8'`) and `true`/`false` for two-state `[0, 1]` parameters (`pingPong: true`, `hold: true`). An unknown name throws `GraphContractError` listing the valid choices.
5. **Reusable nested sub-devices & forwarding controls:** instantiate a sub-Device with `const space = synth.add('space', spaceRack)`. Sub-device instances expose their **declared boundary names** (`space.inputs.audio`, `space.outputs.audio`, `space.controls.<name>`), whereas built-in DSP primitives expose `outputs.out`. Forward any child control onto the parent device directly — ranges, defaults, and labels are inherited automatically (and can be narrowed or re-grouped):
   ```js
   const space = synth.add('space', spaceRack);
   synth.control('fxMix', space.controls.fxMix, { group: 'Space FX' }); // exposed at synth.controls.fxMix
   ```
6. **High-level graph combinators (`chain`, `mix`, `wetDry`, `modulate`, `poly`, `macro`, `expose`, `preset`):**
   - Node keys are optional on `add`, `poly`, `mix`, `wetDry`, and `modulate` (`fx.add(modulatedSvf, { cutoff: 1800 })` auto-derives a deterministic key; pass an explicit string key whenever you want stable hot-reload identity).
   - `fx.chain(fx.inputs.audio, drive, filter, delay, fx.outputs.audio)` connects each stage in series; `device.connect(drive, filter)` takes processors and nested Devices too.
   - `fx.mix([[a, 1], [b, 0.7]])` sums 2+ audio stages; `fx.wetDry(src, [a, b], { mix: 0.5 })` wires parallel dry/wet; `fx.modulate(srcPort, dstPort, { amount: 0.5 })` scales/biases CV.
   - `synth.poly(6, (voice) => { ... })` stamps out an N-voice polyphonic sub-device with `voiceAllocator` (`pitch` in Hz, `gate`, `note`, `velocity`), `voice.level(amp.outputs.level)` (`cvFeedback` quietest-release stealing), and automatically ganged voice controls.
   - `synth.macro('bloom', [[voices.controls.cutoff, 320, 9200], [sat.parameters.drive, 1, 18]])` drives processor parameters and/or ganged `poly()`/nested Device controls purely in Rust (`controlValue` + `cvMath`).
   - `fx.expose('Filter', { cutoff: filter.parameters.cutoff, resonance: [filter.parameters.resonance, { default: 0.4 }] })` batch-declares grouped controls with auto-inferred `scale: 'log'` for Hz/s/ms ranges (overridable via `'linear' | 'log' | 'exp'`).
   - `fx.preset('Dark Pad', { cutoff: 900, waveform: 'supersaw' })` validates and stores factory presets into `project.json`, `player.loadPreset()`, `mountDeviceView()`, and `manifold render --preset`.
   - For [tracker rows, effect memory and quantized launches](references/tracker.md), use `compileTracker` from `@shamanicarts/manifold/tracker`.
   - `fx.validate()` checks for disconnected nodes or dead controls without throwing.
7. **Initial values inline + canonical aliases + fuzzy diagnostics:** `fx.add('filter', lowPassFilter, { cutoff: 1400, mode: 'lowpass' })`; constructor options sit beside them under `config`: `fx.add('mix', mixer, { config: { inputs: 4 }, masterLevel: 0.8 })`. Common cross-primitive aliases (`rate`/`rateHz`, `cutoff`/`cutoffHz`, `mix`/`wet`/`wetMix`, `gain`/`level`, `ceilingDb`/`thresholdDb`, `time`/`timeMs`) resolve automatically without silent shadowing; typos throw `GraphContractError` with `"Did you mean ...?"` suggestions (surfaced in `inspect --json`). Erasable `.ts` device modules work natively in `manifold inspect`, `render`, and `preview`.
8. **UI Philosophy — UI-agnostic core, themeable batteries-included UI Kit:**
   - Manifold is UI-agnostic (the only forced boundary is the lock-free Rust/WASM graph and monotonic parameter sync). When the user specifies an aesthetic direction, brand, or custom framework, honor their vision fully.
   - **When the user does NOT give a custom visual brief, default to the Manifold UI Kit** (`@shamanicarts/manifold/ui/manifold-ui.css` + `project-view.css` + `@shamanicarts/manifold/ui`) with class `.mf-app` on the root (which gives themed slim scrollbars, `user-select: none`, and `:focus-visible` outlines automatically) for **every** control on screen — core controls, studio SVG icons (`@shamanicarts/manifold/ui/icons`: `iconSvg`, `createIcon`, `mountButton({ icon })`), screen-reader announcements & modal focus (`@shamanicarts/manifold/ui/a11y`), DSP visualizers (`mountAdsr`, `mountEq`, `mountLfo`, `mountWaveform`, `mountCurve`, `mountPadGrid`, `mountStepGrid`), real-time metering (`mountSpectrum`, `mountVectorscope`, `mountDynamicsHistory`), mixing & space (`mountFader`, `mountSpatialPanner`), modulation & synthesis (`mountModMatrix`, `mountMseg`, `mountWavetableView`, `mountGranularView`, `mountPieDial`, `createModulationSession`, `attachPieModOverlay`, `setModulation` / `setModulationRange` rings on knobs/sliders/faders), and performance/workflow surfaces (`mountPianoRoll`, `mountPatchbay`, `mountPresetBar`, scale-aware `mountKeyboard`, `mountChordPads`, `mountPerformanceDeck`) — styled via `applyTheme(...)` across 28 built-in `THEME_PRESETS` (Studio, Hardware, Code Editor, and Editorial categories) using functional `palette` props (`cyan`, `amber`, `violet`, `pink`, `green`, `blue`) and exact `--mf-*` tokens (`--mf-surface`, `--mf-radius-card`, `--mf-radius-control`). For projected control panels over custom faces, use `@shamanicarts/manifold/ui/control-panel` (`mountControlPanel`, `placeProjectedPanel`). **Never** put color emoji in plugin chrome/themes, never use `border-radius: 999px` pill/bubble slop on buttons/cards, never fake audio-thread playheads with `Date.now()`, and never fall back to raw browser `<input type="range">`, raw checkboxes/radios, or unstyled `<select>`. See `references/browser-ui.md` §4.
9. **Presentation grouping (`present(ui, live)`):** there is no separate container element — sections are created from each control's `{ group }` option (and optional `ui.label('Section', { group: 'Filter' })` headings/readouts sharing the same `group`).
10. **Common signal conventions:**
   - **Enable/disable & bypass:** a primitive is enabled or disabled by whether it is connected in the graph — toggle or bypass stages in code by routing/blending around them or rewiring the graph, rather than expecting an internal on/off switch on every node.
   - **CV modulation:** wire `lfo.outputs.uni` (`0..1`) or `lfo.outputs.out` (`-1..+1`) into `modulatedSvf.inputs.cv` or `modulatedGain.inputs.cv`.
   - **Dry/wet blending & summing:** `crossfader` blends `inputs.a` and `inputs.b` via `parameters.position` in **`-1..+1`**; `linearBlend` uses **`0..1`**; `sum2` sums two stereo buses cleanly (`mixer` defaults to 32 inputs — pass `{ config: { inputs: 2 } }` if using `mixer` for 2 channels).
   - **Portable JSON:** `device.toProjectJson()` returns a JSON **string** (use `lowerDevice` from `@shamanicarts/manifold/graph` if you need `{ graph, project, view }`).

## 4. Authoring a Device (Quick Example)

For non-octave polyphonic instruments, see [Keyboard tuning](references/keyboard-tuning.md) for scale preparation, key maps and held-note retuning.

For layered native samples and key-up sounds see [sample region selection](references/region-selection.md).

```js
import { createEffect, distortion, modulatedSvf, lfo, crossfader } from '@shamanicarts/manifold';

const fx = createEffect({ id: 'wobble-fx', name: 'Wobble FX' });
const sat = fx.add('sat', distortion, { drive: 3.5, wetMix: 1, output: 0.85 });
const filter = fx.add('filter', modulatedSvf, { mode: 'lowpass', cutoff: 1400, resonance: 0.55, cvDepthHz: 1800 });
const mod = fx.add('lfo', lfo, { waveform: 'sine', rate: 1.5 });
const blend = fx.add('blend', crossfader, { position: 0.6, wetMix: 1 });

export const drive = fx.control('drive', sat.parameters.drive, { label: 'Drive', min: 1, max: 20, default: 3.5, group: 'Tone' });
export const cutoff = fx.control('cutoff', filter.parameters.cutoff, { label: 'Cutoff', min: 120, max: 12000, default: 1400, unit: 'Hz', group: 'Filter' });
export const resonance = fx.control('resonance', filter.parameters.resonance, { label: 'Resonance', min: 0.1, max: 0.95, default: 0.55, group: 'Filter' });
export const wobbleRate = fx.control('wobbleRate', mod.parameters.rate, { label: 'Wobble Rate', group: 'Motion', unit: 'Hz' });
export const mix = fx.control('mix', blend.parameters.position, { label: 'Mix', group: 'Output' });

fx.chain(fx.inputs.audio, sat, filter, blend.inputs.b);
fx.connect(mod.outputs.out, filter.inputs.cv);
fx.connect(fx.inputs.audio, blend.inputs.a);
fx.connect(blend, fx.outputs.audio);

// Single-view portable face (renders 1:1 identically in Browser mountDeviceView
// AND Zero-WebView Native CLAP/VST3/AUv3 plug-ins!):
fx.theme('manifold-slate');
fx.present((ui, live) => {
  ui.scope({ label: 'Output Scope', palette: 'cyan' });
  ui.spectrum({ label: 'Spectrum', palette: 'violet' });
  ui.control(cutoff, { group: 'Filter', palette: 'cyan' });
  ui.control(resonance, { group: 'Filter', palette: 'cyan' });
  ui.knob(drive, { group: 'Drive & Mix', palette: 'amber' });
  ui.knob(wobbleRate, { group: 'Drive & Mix', palette: 'amber' });
  ui.control(mix, { group: 'Drive & Mix', palette: 'green' });
});

export default fx;
```

**Single-View Plug-in UI Rule (CRITICAL — never sidestep `device.js`):**
- **Portable House UI (default):** declare the face **inside `device.js`** using `device.theme(...)` + `device.present(ui, live)` (`ui.scope`, `ui.spectrum`, `ui.loudness`, `ui.dynamicsHistory`, `ui.adsr`, `ui.eq`, `ui.spatialPanner`, `ui.wavetable`, `ui.timeline`, `ui.waveform`, `ui.euclidean`, `ui.granular`, `ui.control` with `{ group, widget, palette }`, `ui.knob`, `ui.fader`, `ui.donut`, `ui.toggle`, `ui.segmented`, `ui.numberbox`, `ui.xypad`, `ui.transportBar`, `ui.chordPads`, `ui.performanceDeck`, `ui.clipLauncher`, `ui.harmonicGrid`, `ui.chainRack`, `ui.automationCurve`, `ui.keyboard`). `mountDeviceView(el, device, player)` in the browser AND Rust `egui` in exported native CLAP/VST3/AUv3 plug-ins render that exact same `presentation.view` 1:1 (authoritative widget metadata lives in `WIDGET_CATALOG` exported from `@shamanicarts/manifold/ui`).
- **Custom Web / 3D / Canvas Face:** declare it **inside `device.js`** via `device.webView({ role, height, dependencies, layout, source })` (all `@shamanicarts/manifold/ui/*` subpaths and `three` are bundled offline by `manifold export --editor auto`).
- **Never** leave the primary plug-in UI in a separate disconnected `index.html` — a standalone `index.html` only runs on the web and is NOT included when exporting a CLAP/VST3/AUv3 plug-in. Keep `index.html` as a thin 5-line shell calling `mountDeviceView(root, device, player)` (or use `manifold preview device.js`).

## 5. Available Primitives

Run `manifold describe <name>` for exact ports, ranges, defaults, choices, and `meter(band)` contracts. **Common wiring rules (zero guessing):**
- **Exposing a UI control:** pass `node.parameters.<paramName>` to `device.control(...)` / `device.expose(...)` / `voice.expose(...)`.
- **CV-modulating a parameter:** connect a control output to **`node.inputs.<paramName>`** (NOT `node.parameters.<paramName>`). Parameters take engineering units (e.g., Hz for cutoff/freq, `0..1` for mix/resonance/pressure); use `device.modulate(src, node.inputs.<param>, { amount, bias })` for static audio-rate/control wiring, OR use the **core additive `ModulationTable`** (`device.modSource(key, outputPort, { bipolar?, reduction?, label?, colour? })` + `device.modRoute(src, dst, { amount, bipolar?, stereo?, bypass?, power?, scale?: 'linear' | 'log', aux?, auxAmount? })`, plus `voice.modSource` / `voice.modRoute` inside `poly()`) for runtime any-to-any modulation with zero proxy nodes, automatic `poly()` voice→voice / global→voice / voice→FX lowering, cycle-free modulator feedback, opt-in stereo L/R parameter splitting (`analogFilter`, `modulatedSvf`, `gain`, `wavetableOsc`, `biquad`, `hilbertTransform`, `quadratureOsc`, `delayTap`, `microLooper`, `distortion`, `waveShaper`, `bitCrusher`, `formantFilter`, `shimmer`, `modalBank`, `chorus`, `phaser`, `stereoDelay`), preset `modRoutes`, live `player.setModRoute` / `previewModRoute` / `revertModPreview` / `removeModRoute` / `clearModRoutes`, and zero-alloc 60 fps `player.readModTelemetry()`.
- **Note focus and modulation range** — `voice.modSource(..., { reduction: 'newest' })` follows actual allocator onset order. Read `player.exportVoiceTelemetry('voices/allocator')` to track notes through voice steals. See `references/voice-focus.md`.
- **Polyphonic & MPE voices:** `device.poly(voices, (v) => { ... }, { mpeMode: 1, mpeBendRange: 48, inputs: { macro1: 'control' } })` exposes `v.inputs.{ gate, note, pitch, velocity, pressure, slide, ...customInputs }`, `v.outputs.audio`, `v.modSource(...)` / `v.modRoute(...)`, and `voices.voiceKeys('oscA')` for broadcasting `player.sendCommand` / `player.uploadResource` across all voices.
- **House UI defaults & visual targets:** author your primary face **inside `device.js`** via `device.theme('manifold-slate' | 'eurorack' | 'daylight-lab' | 'phosphor' | 'studio-charcoal')` + `device.present(ui, live)` (portable 1:1 Browser + Native CLAP/VST3/AUv3) or `device.webView(...)` (offline-bundled custom WebView face for CLAP/VST3/AUv3). For standalone web shells, load `manifold-ui.css` + `project-view.css` and call `mountDeviceView(el, device, player)` (or `createBindings(player)` + House widgets — never fall back to unstyled native `<input type="range">` or `<select>`). Visual reference PNGs live in `references/house-reference.png`, `references/house-eurorack.png`, and `references/house-daylight.png`.

Manifold ships both **atomic building blocks** (bandlimited wavetable & TX81Z FM oscillators, `quadratureOsc`, digital waveguide plucked/bowed string, membrane drum & chaos oscillator, ZDF analog filters, standalone 8-mode stereo `biquad`, wideband 12-pole `hilbertTransform`, calibrated CV `gainComputer`, hysteretic `schmittTrigger`, CV-addressed `delayTap`, zero-crossing `microLooper`, phase-coherent STFT `spectralFreeze`, West-Coast wavefolders, 16-mode physical-modeling resonator banks, 16-point curved MSEG envelope/LFO, 8×16 sparse `modMatrix`, short CV delay, DC blocker, panner, AD envelope, combs, allpasses, single-sample `feedbackZone`, DAG-safe audio feedback buses `feedbackSend`/`feedbackReturn` + `device.feedbackLoop(...)`, modulated stereo delay `modDelay`, Hadamard `diffuser`, geometric `earlyReflections`, 8-channel Jot `fdnTank` with open stereo `send`/`insert` loop, pitch shifters, spectral/additive partial nodes, First-Order Ambisonics spatialization, DAW mixing/timeline nodes, generative sequencers, voice allocators, CV math, switches, multi-MIDI merge/split — compose your own custom polyphonic voices, shimmers, dynamics, channel strips, phasers, choruses, flangers, and FX networks freely!) and **declarative composed engines** (`createReverbEngine`, `createDelayEngine`, `createDynamicsEngine`, `createMultibandDynamicsEngine`, `createChannelStripEngine`, `createFrequencyShifterEngine`, `createTransientShaperEngine`, `createDynamicEqEngine`, `createPhaserEngine`, `createChorusEngine`, `createFlangerEngine`, `createTimeScrubEngine`, `createVocoderEngine`, `createFilterBankEngine`, `createHarmonicShifterEngine`, `createWavetableSynth`, `createFmSynth`, `createModalSynth`) plus **high-level convenience macros** (like `voiceSynth` or `shimmer`).

- **Slice clocks** — `sampleSlicer` exposes `outputs['end-forward']`, `outputs['end-reverse']`, `outputs['wrap-forward']` and `outputs['wrap-reverse']`. Each CV sample counts natural ends or loop wraps in that playback direction, across all voices. Use a sample-rate trigger input such as `adEnvelope.inputs.trigger` for separated pulses. Consecutive nonzero samples can merge at an edge detector. For multiplicity read the numeric count. The cue points are rounded to source frames at launch and the window is half open. A 4,800-frame region at matched rates emits its first crossing at offset 4,800 at unity, or 2,400 at double speed, in either direction. Loop overshoot carries into the next cycle. A natural end starts the release tail. Early key release, choke, voice stealing and scratch motion do not generate these clocks. These outputs carry no voice IDs.
- **Performance kits** — Import `createKitSession` from `@shamanicarts/manifold/browser` after preparing a player. Supply `{ A: { rhythm: { grid: 0 }, kit: { body: 0.2 } }, B: { rhythm: { grid: 1 }, kit: { body: 0.9 } } }` as the second argument. Use disjoint published controls, the same keys per pattern and numeric values. For grouped changes, prefer core macro controls or nodes supporting atomic batches. Route all edits to managed controls through this session. Await `kits.launch('A')`, then `const gesture = await kits.beginMove({ body: 1 })`. `await gesture.move(0.3)` offsets from the accepted start by 30% of its linear range. Zero returns to the start. An intervening edit invalidates the gesture. Save `const take = await kits.checkpoint()`, then `await kits.launch('B', { carryKit: true })`. `await kits.reloadKit()` loads B's kit. `await kits.restore(take)` recovers the captured sound while B continues. Use `section: 'rhythm'` or `'both'` for wider recall. Optional `expectedRevision` rejects stale writes. Checkpoints are temporary and local to the session. Pattern and kit changes control existing graph parameters only. They have no transport quantization, asset loading or persistence.
- **Hammer keyboard** — Feed MIDI straight into one `hammerBank` (Synth pack) and route its stereo output to the master. All channels play the same 88 keys (21–108, A4 = 440). Each key has up to six modes below 45% of sample rate and retains its motion on a new strike. MIDI velocity 1 silently opens a key. Hold it, strike the octave below, then release that lower key to hear sympathetic transfer. `coupling` controls the common bridge and adds loss as more strings open. `ringSec` is the isolated fundamental's time to fall 60 dB. `damperSec` sets the extra closed-damper decay. CC64 lifts the dampers continuously (maximum across channels and `pedal`), CC66 captures the currently held keys on a rising edge and CC67 softens future strikes on its channel (maximum with `soft`). `hardness` and `strikePosition` also apply to future strikes. Use `level` for output trim. Overlapping presses release independently by channel, note and optional signed ID. Up to 256 presses can be held. Additional presses and repeated active IDs are ignored. All-notes-off respects the pedals. Panic silences all strings and clears MIDI controllers. This is a reduced modal model with a shared bridge, fixed tuning and no per-note expression. Full pedal can activate all 88 strings.
- **Signed audio-rate FM** — `throughZeroOsc` has four stereo audio inputs, each clipped to ±1 and held for one host sample. A positive edge on `sync` resets that channel before the read. The sine advances by `freqHz + deviationHz * fm` Hz, bounded to ±45% of the sample rate. `direction: 'Signed'` allows reverse motion and zero hold. `'Forward'` stops at zero. `pmIndex * pm` offsets only the read angle in radians. `pmMode: 'Independent'` preserves stereo and `'Mid'` averages just the PM input. Legacy `wavetableOsc` PM averages L and R, while `fmOperator` PM uses separate lanes. Output gain is `level * (1 + amDepth * am)`. Allow headroom and expect DC during phase hold. Four substeps and FIR decimation add 18 frames of latency. Fast resets and deep modulation can still alias.
- **Atomic Oscillators & Sources:** `wavetableOsc` (octave-mipmapped 2D morphing wavetable osc with 8 built-in banks + up to 256-frame custom `.wavetable(frames)` via `NODE_RESOURCE.WAVETABLE` + readback via `export_resource`, 10 phase/AM warp modes, 16-voice stereo unison with `unisonBlend`, `unisonStack` (`Linear`/`Super`/`Exp`/`Octave`/`Fifth`/`Inv`/`Random`), deterministic `phaseOffset`, audio-rate `pm`/`AM`), `fmOperator` (composable thru-zero linear PM / 8-waveform TX81Z FM operator with DX7 2-sample averaged self-PM feedback and hard `sync`), `quadratureOsc` (signed-frequency `-20000..20000` Hz `sin`/`cos` quadrature oscillator with `0 Hz` phase hold & stereo modulation), `pluckedString`, `bowedString`, `membraneDrum` (impact pressure and noise levels calibrated to 48 kHz, independent snare wires), `chaosOsc`, `sineOscillator`, `sawOscillator`, `pulseOscillator`, `oscillator`, `extendedOscillator`, `noise`, `sineBank`, `sampleRegion`
- **Composable Engines & All-in-One Voice Macros:** `createWavetableSynth`, `createFmSynth`, `createModalSynth`, `createReverbEngine`, `createDelayEngine`, `createDynamicsEngine`, `createMultibandDynamicsEngine`, `createChannelStripEngine`, `createFrequencyShifterEngine`, `createTransientShaperEngine`, `createDynamicEqEngine`, `createPhaserEngine`, `createChorusEngine`, `createFlangerEngine`, `createTimeScrubEngine`, `createVocoderEngine`, `createFilterBankEngine`, `createHarmonicShifterEngine`, `voiceSynth`, `mainVoiceBank`, `sampleInstrument`, `sampleSlicer` (1-node multi-slice break chopper with up to 32 slices, built-in click-free mono/group choke, forward + reverse MIDI note banks `baseNote..+N` / `+N..+2N`, live zero-rebuild cue/auto-slice `sendCommand` opcodes `10..14`, and live playhead/active-slice meters — always prefer 1 `sampleSlicer` over dozens of `sampleRegion` + `midiNoteSplit` nodes!), `granulator`, `temporalResynth`
- **Shared tonewheel contacts** — `createTonewheelEngine({ lowNote: 48, highNote: 72, stops: [{ semitones: 0 }, { semitones: 12, gain: 0.6 }] })` builds a MIDI manual with linear `drawbar1` and `drawbar2` controls. Keys share continuously running sine sources. `prepareTonewheelMap(options)` shows each key’s folded terminals. Defaults use MIDI keys 36–96, wheels 36–114 and nine stops. For lighter graphs shorten the manual or reduce the stops. Each key owns a single gate, so release a repeated key before playing it again. The sum is linear. Leave headroom with `wheelLevel` for dense chords.
- **Wavetable authoring** — Use `osc.wavetable(prepareWavetableMorph(a, b, { frameCount: 65 }))` on a `wavetableOsc` with `table: 'Custom'`. Supply two equal power-of-two cycles with at least eight samples. The default phase mode moves each harmonic along the shortest arc, with `halfTurn: 'positive'` or `'negative'` for exact opposition. Use `mode: 'linear'` for a waveform crossfade. The oscillator peak-normalizes each imported frame, so linear mode defaults to two endpoints and phase mode defaults to 33 frames. Bake once during authoring. Direct `.wavetable(frames)` accepts 1–256 equal-length frames, including non-power-of-two cycles.
- **Filters, Resonators & EQ:** `biquad` (8-mode stereo RBJ `Lowpass`/`Highpass`/`Bandpass`/`Notch`/`Peak`/`LowShelf`/`HighShelf`/`Allpass`, `f64` TDF-II, Nyquist-safe, stereo L/R modulation), `analogFilter` (ZDF nonlinear `Ladder24`, `Diode303`, `SallenKey`, `SemMorph` plus `CombPlus`, `CombMinus`, `Formant`, `RingMod` with `bassComp`, continuous `morph`, audio-rate `fm` port, and optional `{ config: { oversample: 2 | 4 } }`), `modalBank` (16-mode coupled physical-modeling resonator with 6 geometries + custom `.modeTable(modes)` via `NODE_RESOURCE.MODAL_TABLE`, nodal strike `position`, and continuous `structure` stiffness morph), `lowPassFilter` (`svf`), `svf`, `modulatedSvf`, `dcBlocker`, `formantFilter`, `resonator`, `comb`, `allpass`, `feedbackZone` (true 1-sample `z^-1` feedback/waveguide loop), `threeBandEq`, `eq8`
- **Time, Space, Spatial & Pitch:** `delay`, `delayTap` (CV-addressed cubic-Hermite fractional circular delay/scrub buffer with `Varispeed`/`Crossfade` modes, `freeze`, and stereo L/R modulation), `microLooper` (zero-crossing-anchored dual-head stereo micro-loop / pitch-freeze with signed `speed` and stereo L/R modulation), `spectralFreeze` (phase-coherent 512-pt 4× Hann COLA STFT freeze & bin-persistence smear with `tiltDb` and latency-compensated dry/wet), `modDelay` (cubic Hermite, Crossfade/Tape varispeed, tempo sync, ping-pong, wow/flutter drift, freeze, open stereo `send`/`insert` loop), `diffuser` (2–8 stage modulated Hadamard scatter with `warp` & `drift`), `earlyReflections` (6 room geometries + custom `tapTable(...)` via `NODE_RESOURCE.TAP_TABLE`, click-free room crossfade, `shape` dry→gated→reverse bloom), `fdnTank` (8-ch Jot FDN with Hadamard/Householder/Plate topologies, 3-band RT60 damping, `warp`, internal `tankDiffuse`, organic `drift`, `width`, input-triggered `ducking`, freeze, and open stereo `send`/`insert` loop), `convolver` (zero-latency partitioned FFT convolver with true-stereo 4-IR `ConcertHall`/`StudioPlate`/`SpringTank`, `GuitarCab4x12`, and custom 2-ch or 4-ch `[LL, LR, RL, RR]` IR uploads via `NODE_RESOURCE.STEREO_PCM` with `meta[1] = 4`), `feedbackSend` / `feedbackReturn` (independent L/R delay, ping-pong `cross`, toggleable `dcBlock`, `device.feedbackLoop`), `hilbertTransform` (12-pole wideband analytic I/Q splitter + continuous `phaseDeg` rotator, stereo L/R modulation), `stereoDelay`, `multitapDelay`, `reverseDelay`, `timeShaper`, `pitchShifter`, `phaseVocoder` (bin-mapping & stretch-then-resample modes with transient-gated phase propagation and True-Envelope `formantPreserve`), `pitchSyncMangler`, `harmonicFmShifter`, `spectralSmear`, `vocoder`, `frequencyShift`, `chorus`, `phaser`, `stutter`, `foaEncoder`, `foaRotator`, `foaBinaural`, `foaDecoder`, `foaMixer`, `foaReverb`, `spatialPanner`, `loopCapture`, `loopLayer`, `retrospectiveCapture`, `playbackGate`, `transportState`, `recordState`, `recordModePolicy`, `forwardCommitScheduler`, plus legacy macros `reverb`, `shimmer`
- **Dynamics & Saturation:** `gain`, `fixedGain` (`-4..4`, supports polarity invert `-1`), `modulatedGain`, `phraseGain`, `gainComputer` (atomic CV-in `level` -> CV-out `gain` dynamics curve: `DownwardComp`/`UpwardComp`/`Expander`/`Gate` with hysteresis/`Limiter` + GR meter), `wavefolder` (West-Coast `Buchla`, `Serge`, `Chebyshev`, `Asymmetric` multi-stage wavefolder with even/odd `symmetry` tilt, 5 Hz DC blocker, `dampHz`, and optional `{ config: { oversample: 2 | 4 } }`), `distortion` (optional `{ config: { oversample: 2 | 4 } }`), `waveShaper` (optional `{ config: { oversample: 2 | 4 } }`), `bitCrusher`, `compressor` (with sidechain), `noiseGate` (with sidechain), `limiter`, `multibandDynamics` (3-band OTT up/down dynamics), `multibandSplit`, `transientShaper`, `stereoWidener`, `midSide`, `ringModulator`, `audioFm`
- **Modulation, Clocks & Control:** `lfo` (free or DAW-transport PPQ phase-locked tempo sync + phase reset), `mseg` (16-breakpoint curved envelope / loop env / host-PPQ-synced custom curve LFO with 5 presets + runtime `NODE_RESOURCE.MSEG_POINTS` upload), `modMatrix` (8-source × 16-target sparse CV modulation matrix with cross-mod, declarative `config`, `NODE_RESOURCE.OPAQUE_STATE` persistence, and 24 telemetry meters), `adsr`, `adEnvelope`, `envelopeControl`, `envelopeFollower`, `schmittTrigger` (hysteretic CV comparator with `refractoryMs` blanking -> `gate`, `rise`, `fall`), `clock` (tempo clock with MPC odd-step `swing` + DAW host PPQ `sync`), `linkClock` (follows DAW host transport automatically when Link is inactive), `ramp`, `sampleHold`, `slewAudio`, `slewControl`, `attenuverterBias`, `cvMath`, `cvMix`, `cvCurve`, `cvRange`, `cvCompare`, `cvSelect`, `cvQuantizer`, `edgeDetector`, `keytrack`
- **Stable partial tracks** — Call `preparePartialTracks(frames, { fundamental: 220 })` during authoring with up to 128 arrays of `{ id, frequency, amplitude, phase?, decay? }` points. Pass each returned target to `temporal.partials(target)` on a `temporalResynth`, then connect its output to `sineBank.inputs.partials`. Up to 32 distinct IDs retain fixed slots through crossings. Missing points have zero amplitude and interpolate pitch across gaps. The caller supplies IDs and the reference frequency. The running bank preserves slot phase.
- **Spectral & Partial Synthesis:** `partialSet`, `partialShape`, `partialDrive`, `partialMorph`, `sineBank`, `temporalResynth`
- **DAW Mixing & Timeline:** `channelStrip`, `busMixer`, `clipPlayer`, `midiClip`, `automationLane`, `loudnessMeter` (EBU R128), `crossfadeRouter`
- **MIDI, Harmony & Generative (`manifold-compose`):** `euclideanSeq` ([chance, replay and Turing pitch taps](references/sequence-replay.md)), `stepSequencer`, `turingMachine`, `chordEngine`, `markovMelody`, `microtonalMapper`, `midiMerge`, `midiChannelSplit`, `midiNoteSplit`, `midiSwitch`, `midiArpeggiator` (free Hz or host-synced beat divisions + `swing`), `midiScaleQuantizer`, `midiTranspose`, `midiVelocityMapper`, `midiNoteFilter`, `midiCc`, `midiBend`, `voiceAllocator` (polyphonic + MPE Lower/Upper zone with per-voice `gate`, `note`, `pitch`, `velocity`, `pressure`, `slide`), `musicalQuantizer` (declare multiple `midi.events` inputs and outputs on `createDevice`)
- **Routing & Analysis:** `mixer`, `sum2`, `crossfader`, `linearBlend`, `panner`, `audioSwitch`, `audioTap` (zero-latency 1024-frame stereo ring-buffer probe + RMS/peak/correlation meters via `device.tap()` & `player.readTap()`), `fftSpectrum`, `spectrumAnalyzer`, `pitchDetector`, `signalAnalysis`, `tempoInference`

See [performance primitives](references/performance-primitives.md) for the Step V2 trigger, event counter, scoped expression and attack/release routing in JS.

## 6. Further Docs

- Architecture & real-time boundaries: `docs/architecture.md`
- Native plug-in export (zero-WebView `egui`, pack gating, AUv2): `docs/plugin-export.md` & `scripts/build-auv2.sh`
- Custom Rust DSP nodes: `references/custom-rust-nodes.md` & `docs/custom-nodes.md`
- Count irregular clock edges in Rust with [EventCounter](references/event-counter.md).
- Contributor guide (working inside the Manifold repo): `AGENTS.md`
