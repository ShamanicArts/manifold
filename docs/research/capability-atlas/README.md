# Manifold instrument and DSP atlas

**Which sounds can we build today, where does a real patch fall apart, and what new primitives are worth their cost?**

Start with [five playable hardware experiments](hardware.md), the [132 decisions](decisions.md), or [the latest replay](latest.md). This is a research branch based on v0.2.50, with separate checks through [a1fb059](https://github.com/ShamanicArts/manifold/commit/a1fb05911a9045396d9eed15ac13f086281a6d28). Later snapshots give different results. **26 specific cases now pass** across six checkpoints, including 16 in the latest rebuild. The research branch adds documentation and diagnostics. Engine changes mentioned in the ledger landed separately.

## The short answer

A substantial part of the missing instrument behaviour sits between nodes. A trigger, a held pitch, a release, a queued sample, a meter reading and an automation point each need an owner and a time. Several useful new instruments can be built by getting that contract right across existing components.

**The most useful three experiments to start with**

1. **A clock that steals pitch from another pattern.** Directly holding the sequencer's octave-scaled pitch in a bipolar sample-and-hold flattens 103 of 128 notes into the wrong pitch. Scale by 1/6 before the hold and by 6 after. All 128 survive the saved graph within 0.00077 cent in the tested rising-edge mode. [Build and measure it](hardware.md). This is the case for unit-aware patching. A second pitch generator would leave the clipping intact.
2. **A drum that becomes the clock.** Subtract a slow envelope from a fast one and take a rising edge. Both test impulses produce one-sample events at the input frame. A superficially similar compare output misses one and reports the other 125 samples early for a whole block. [Test both](analysis.md). Use the sample edge for attack timing. Add hysteresis, a refractory period and a timestamped slice candidate only where the musical material demands them.
3. **A programmable gesture classifier.** Existing modulation matrices implement a two-layer absolute-difference map, and a small prototype classifier survives JSON replay. A separate 222-render experiment shows how four samples of alignment error can dominate inverse filter fitting. [Inspect the fitting and deployment evidence](learning.md). Start with a transparent mapping and real-render check before committing a new inference runtime.

**The highest-cost failures are quieter.** The [recording and bounce tests](hosts.md) show where a take loses time, an apparently valid freeze disappears, or a later echo is cut. The [note ownership tests](performance.md) expose stuck and wrongly released notes. [The instrument replay](recheck-physics.md) shows where a typed onset now works and where note identity still matters. Use [the earlier ledger](verification.md) and [the latest results](latest.md) together.

## Choose a route through the evidence

| You want to make or inspect | Chapters | First experiment |
|---|---|---|
| A performance instrument with memory | [Hardware](hardware.md) · [Composition](composition.md) · [Performance](performance.md) | Play two clocks against one another, change patterns while holding a note, then rewind |
| A modern hybrid synthesizer | [Synthesis](synthesis.md) · [Modulation](runtime.md) · [Controls](interaction.md) | Sweep unison sync, enable phase modulation with a silent cable, then preview a stereo route |
| A physically expressive instrument | [Playing and acoustics](physical.md) · [Filters and circuits](circuits.md) | Compare the energy-balanced hammer model, a short impulse and the current string and drum responses |
| A sampler, a spectral instrument or an audio-driven sequencer | [Sampling](sampling.md) · [Analysis](analysis.md) · [Learning](learning.md) | Trace a transient through detection, a slice edit, a fractional loop and resynthesis |
| An amplifier, pedal, channel strip or mastering processor | [Circuits](circuits.md) · [Stereo state](stereo.md) · [Effects](effects.md) | Remove a stereo route, measure actual compressor recovery, then reverse the loudness test sections |
| A room or moving sound field | [Convolution and FDN](effects.md) · [Spatial audio](spatial.md) | Place one reflection on either side of the IR limit and compare front/back with above/below |
| A native plug-in, browser rack or recorder | [Hosts](hosts.md) · [Interactions](interaction.md) · [Verification](verification.md) | Repeat live edit → preview → save → revert → remove and compare both rendered audio and stored routes |
| A new node or authoring tool | [Declared ports](inventory.md) · [Runtime](runtime.md) · [Decision register](decisions.md) | Compare declared parameter bounds with a prepared instance, then prove the consumer sees the value |

## Evidence for the latest main build

[Snapshot F results](latest.md) include the public renderer, the shipped oscillator pack, and 534 rate and factory combinations. Find the follow-up for [synthesis and circuits](recheck-physics.md), [sampling and analysis](recheck-sampling.md), or [time, recording and hosts](recheck-time.md). [Raw measurements](measurements.json) and [the replay driver](replay.py) are available for comparisons. For the precise coverage of the 605 Rust library tests and 228 web tests, see [test scope](latest.md#what-ran-and-what-is-preserved).

## What to build, in order

This is an engineering recommendation, not a release schedule. Prefer the smallest change that survives a cross-instrument test.

| Order | Deliverable | Why it pays back | Exit test |
|---|---|---|---|
| 1 | Integrity fixtures for note lifetimes, capture, clip commands and bounce | These can damage a performance without a failed API call | Account for every attack and every recorded frame. Make any truncation explicit. Compare the fixed and automatic tails |
| 2 | A shared representation for signal units, time and ownership | The same range and sample-boundary mistakes recur in CV, events, automation and display | Pitch hold, onset, double-trigger, overlaid gesture and typed voice cases pass with varied block splits |
| 3 | Reusable instrument policy above the DSP graph | Articulation, variations, macro exclusions, scene changes and tracking a stolen note are decisions about a performance | One drum rack and one pitched instrument survive save, edit, recall, steal and release |
| 4 | Prepared resource descriptions and tail policy | Sampler regions, IRs, wavetables, tuning and measured ear filters all need identity, limits and swap behaviour | A controlled swap never silently loses a tail, changes calibrated gain or reads the next region |
| 5 | A calibrated detector and validated clock helpers | Metering, dynamics, attack detection, resonators and envelopes all expose time or level in user-facing units | Measure at 44.1, 48, 96 and 192 kHz with explicit error bounds and an offline reference |
| 6 | Targeted new algorithms | Exciter contact, dynamic spectral masking, measured binaural filters and learned controls have very different costs | Compare each candidate to the existing patch at fixed latency and signal level before growing the ABI |

### Four boundaries to keep explicit

* **Authoring and preparation** own immutable maps, patch transactions, region choice rules, IDs, capacity checks and expensive transformations. Build snapshots here.
* **Execution** owns the exact event offset, effective control value, voice state and DSP history. Keep the audio callback bounded. Cross-domain data needs a named interpolation or reduction rule.
* **Observation** exposes sample time, epoch, lane identity, scope and units. A renderer can drop a display frame. It must not become the authority on a release event, a captured interval or the output gain.
* **Interchange** persists logical intent and asset identity. Native handles, preparation slots, UI frame counts and process-local pointers are poor persistent IDs.

One example joins all four. A region rule chooses one take shared by every microphone. The audio thread assigns an occurrence ID, starts the selected readers at the same timestamp and retains release ownership. A meter can show the selected take without retriggering it. Saving the instrument preserves the rules and reproducibility policy. A recording saves the actual chosen take and event when exact replay matters. See [sampling](sampling.md), [time](performance.md), [hardware](hardware.md) and [host boundaries](hosts.md).

## Use the packet offline

The Markdown files are the canonical research. The offline reader includes full-text search, a filterable decision register, internal chapter navigation and the diagnostic sources. The separate port explorer filters by signal type and exposes the generated catalog, widget records and Wasm module identities. Neither requires a server after generation. From this branch's repository root with Node 24 and the web project's locked dependencies installed:

```sh
d=docs/research/capability-atlas
node "$d/reader.mjs" > /tmp/Manifold.html
node "$d/inventory.mjs" --html > /tmp/Manifold-ports.html
node "$d/inventory.mjs" > /tmp/Manifold-ports.json
python3 "$d/check.py"
```

[Verification](verification.md) gives dependency, revision, compiler and replay details. For a fresh checkout install the repository's existing dependencies with `npm ci --prefix web --ignore-scripts` for the reader. [reader.mjs](reader.mjs) uses the repository's existing markdown-it. [inventory.mjs](inventory.mjs) is dependency-free. Generated reading copies can be rebuilt and should stay outside the source tree.

## How to interpret a finding

The register distinguishes things to keep, patches made of existing parts, failures to repair, extensions worth designing, experiments and later rechecks. The 132 rows are **decisions**, not 132 missing nodes. Negative findings apply to a particular inspected path. They do not rule out a custom node, downstream wrapper, fork or newer revision. Catalog metadata, isolated Rust, real factory, graph, packaged Wasm, browser AudioContext and native host tests each answer a different question.

Peer manuals establish documented behaviour. Public peer code establishes a mechanism at the cited revision where pinned. Papers support techniques and experiments. None proves a private implementation, permits copying source or samples, or establishes audible superiority. All original diagnostic stimuli are synthetic. No commercial hardware measurements, vendor product shootout, training run, formal loudness certification or claims of perceptual equivalence are included.
