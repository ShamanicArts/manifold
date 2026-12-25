# Manifold instrument and DSP atlas

Follow the [implementation and verification register](../implementation.md) for subsequent changes and measured limits. The [review index](../studies/review.md) maps the native instrument sets to source snapshots and individual PRs.

**Which sounds can we build today, where does a real patch fall apart, and what new primitives are worth their cost?**

Start with the [four comparison tables below](#what-recurs-across-instruments), [five hardware experiments](hardware.md), [154 engineering decisions](decisions.md) or [latest rechecks](checkpoint-g.md). This branch starts at v0.2.50 and follows eight snapshots through [fa690a9](https://github.com/ShamanicArts/manifold/commit/fa690a95f720b4ce5bdb41b4105da676d93f9667). **31 specific cases now have successful rechecks.** The implementation team changed the engine on main. This branch adds the research and test harnesses. Use the named revision to reproduce a measurement.

## What recurs across instruments

Each panel asks the same questions of every member. These 162 comparisons count 25 instrument or environment entries across four groups. Several vendors appear in more than one. Read the counts within a row, with the panel's exclusions. They do not estimate market share. An unresolved manual entry is not a negative.

| Documented behaviour | What the selected peer set supports | What to try in Manifold |
|---|---|---|
| [Seven synths × six behaviours](synth-panel.md) | 7/7 suppress an envelope retrigger in at least one overlapping-key mode and offer adjustable unison. 6/7 have oscillator or operator FM or PM | Hold two notes, release the newest and repitch the remaining voice without retriggering the wrong envelope. [Voice and oscillator tests](synthesis.md) |
| [Six samplers × seven behaviours](sampler-panel.md) | 6/6 switch material by velocity, 4/6 explicitly cycle alternate takes, 3/6 start a new sample on release | Prepare a region selector and remember the chosen take across microphones, choke and release. [Sampling](sampling.md) |
| [Six sequencers × seven behaviours](sequencer-panel.md) | 6/6 offer event chance, within-grid timing and independent loop lengths. 5/6 support multiple attacks in one cell under the broad definition | Compare one decision shared by several hits with one decision per hit. Define the previous event before implementing conditional playback. [Composition](composition.md) |
| [Six modular environments × six behaviours](logic-panel.md) | 6/6 advance persistent state from events, with differing pulse requirements. 5/6 document transparent hold | Build a two-threshold gate from six existing nodes. Add a bounded event counter where block feedback changes the pattern. [Logic experiments](logic.md) |

**Next three experiments for instrument builders.** [Tonewheel organs](organ.md) expose why shared sources and key contacts matter even when a sine bank exists. [Channel vocoders](vocoder.md) separate carrier colour, formant shift, consonant routing and release history. [Clock synchronisation](sync.md) compares an ideal transport to dropped, late and drifting updates all the way to a compiled graph.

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

## Evidence by revision

[G and H](checkpoint-g.md) replay the newest changes to fractional loops, stereo history, note identity and glide. [Snapshot F results](latest.md) include the public renderer, the shipped oscillator pack, and 534 rate and factory combinations. Find the follow-up for [synthesis and circuits](recheck-physics.md), [sampling and analysis](recheck-sampling.md), or [time, recording and hosts](recheck-time.md). [Raw measurements](measurements.json) and [the replay driver](replay.py) are available for comparisons. For the 608 Rust library and 230 web tests on each of G and H, plus 30 separate G CLAP adapter tests, see [the latest test scope](checkpoint-g.md#reproduction-and-scope). For the earlier counts, see [F test scope](latest.md#what-ran-and-what-is-preserved).

## What to build, in order

This order is a proposal for engineering review. Prefer the smallest change that survives a cross-instrument test.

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

The register distinguishes things to keep, patches made of existing parts, failures to repair, extensions worth designing, experiments and later rechecks. **154 decisions** break down into 7 capabilities to keep, 18 patch recipes, 35 repair candidates, 43 extensions, 20 studies and 31 successful rechecks. Nine repair candidates carry tier 0. The dates of the observations vary, so check the scope column before filing anything. Negative findings apply to a particular inspected path. They do not rule out a custom node, downstream wrapper, fork or newer revision. Catalog metadata, isolated Rust, real factory, graph, packaged Wasm, browser AudioContext and native host tests each answer a different question.

Peer manuals establish documented behaviour. Public peer code establishes a mechanism at the cited revision where pinned. Papers support techniques and experiments. None proves a private implementation, permits copying source or samples, or establishes audible superiority. All original diagnostic stimuli are synthetic. No commercial hardware measurements, vendor product shootout, training run, formal loudness certification or claims of perceptual equivalence are included.
