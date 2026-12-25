# Implementation follow-up

This is a working index for the 154 [research decisions](capability-atlas/decisions.md). It preserves the original classification and acceptance condition. The main baseline here is [b18066c8](https://github.com/ShamanicArts/manifold/commit/b18066c8). The research branches are independent proposals. A review link does not imply a merge or a released binary.

## How to read the evidence

“On main” identifies a relevant source change. It does not imply that the full instrument experiment was repeated. “Baseline” retains an original keep or recheck with the recorded snapshot as evidence. An open study can still require a measurement before it warrants a new API. “In progress” and “Partial” are unfinished.

**Baseline** 38 | **In review** 43 | **On main** 42 | **Open** 17 | **Patch tested** 11 | **Study run** 3

## Integration

[#53](https://github.com/ShamanicArts/manifold/pull/53) connects the component proposals to stock device authoring and dynamic packs. At 1b086bee all 251 web tests passed locally. The sequence adapter replays three takes through paired, signed impulses after a project round trip. Ownership transfer and sequence snapshots are separate from saving live PCM. The VST3 smoke host tested native loading, sound, controls and state at 44.1, 48 and 96 kHz, with detailed control sweeps at 48 kHz. Editor interaction and Apple host verification remain separate.

## Runtime and hosts

| ID | Original | State | Evidence or next action | Acceptance |
|---|---|---|---|---|
| R01 | Repair | On main | [A recorded take collapses a dropped interval](capability-atlas/hosts.md) · [`2b77c8b8`](https://github.com/ShamanicArts/manifold/commit/2b77c8b8) · Recording spans, cache leases and delayed bounce tails. | Reopen a forced 8 + lost 4 + 4 take on a 16-frame timeline |
| R02 | Repair | On main | [One freeze deletes another's cache](capability-atlas/hosts.md) · [`2b77c8b8`](https://github.com/ShamanicArts/manifold/commit/2b77c8b8) · Recording spans, cache leases and delayed bounce tails. | Delete A while B streams the same content, reopen B |
| R03 | Rechecked | Baseline | [Retrospective copy can include overwritten data](capability-atlas/performance.md) · Original F check retained. Revisit if the relevant path changes. | Copy at full ring while recording and compare sequence numbers |
| R04 | Rechecked | Baseline | [Serial tails truncate later echoes](capability-atlas/hosts.md) · Original D check retained. Revisit if the relevant path changes. | PlanTail retains all three taps at 0, 64 and 128 |
| R05 | Repair | On main | [Quiet early gap hides future feedback](capability-atlas/hosts.md) · [`2b77c8b8`](https://github.com/ShamanicArts/manifold/commit/2b77c8b8) · Recording spans, cache leases and delayed bounce tails. | A quiet gap before a known return must not erase it |
| R06 | Rechecked | Baseline | [Explicit VST3 stereo bypass can mute input](capability-atlas/hosts.md) · Original D check retained. Revisit if the relevant path changes. | Fifth bypass block matches both channels after the fade |
| R07 | Extend | In review | [Two output channels can carry different delay](capability-atlas/hosts.md) · [#63](https://github.com/ShamanicArts/manifold/pull/63) · Explicit output paths with unequal graph latency. Compare compensated impulses. | Align a 37-frame split on paired channels without changing artistic delays |
| R08 | Study | In review | [Render allocation test includes unrelated activity](capability-atlas/hosts.md) · [#95](https://github.com/ShamanicArts/manifold/pull/95) · 540 independent runs × 200 CLAP callbacks. Process traffic in 166 runs, zero heap operations on the calling thread or in callbacks. Serial mock only. | Report independent count distributions under repeated launches |
| R09 | Keep | Baseline | [Real CLAP self-hosting](capability-atlas/hosts.md) · Original D check retained. Revisit if the relevant path changes. | Measure nonzero output and restore plugin state |
| R10 | Extend | In review | [Ramped automation crossing a plug-in boundary](capability-atlas/hosts.md) · [#67](https://github.com/ShamanicArts/manifold/pull/67) · Duration and indexed ramps across AUv3 callbacks. Rust ABI tested. Apple SDK and live host still needed. | Compare a ramp spanning two unequal callbacks against the reference trace |
| R11 | Study | Open | [Live input and device clock divergence](capability-atlas/hosts.md) · Estimate offset and drift independently. | Sweep 100 ppm drift and timestamp cadence, plot residual frames |
| R12 | Extend | In review | [Instance ranges shorter than catalog ranges](capability-atlas/verification.md) · [#84](https://github.com/ShamanicArts/manifold/pull/84) · Enlarged 2 s comb and allpass taps landed within two frames at 48 kHz. Reject controls that exceed prepared storage. Relay uses the reported limits. | Round-trip 2 s delay on both default and enlarged storage |
| R13 | Keep | Baseline | [DSP pack shape and target readback](capability-atlas/verification.md) · Original A/E check retained. Revisit if the relevant path changes. | Explain all exceptions by ID, instance state or prepare class |
| R14 | Keep | Baseline | [Stock engine and DSL construction](capability-atlas/verification.md) · Original A/E check retained. Revisit if the relevant path changes. | Distinguish independent pass-through from audible node output |

## Modulation and interaction

| ID | Original | State | Evidence or next action | Acceptance |
|---|---|---|---|---|
| M01 | Rechecked | Baseline | [Mixed modulation ranges depend on insertion order](capability-atlas/runtime.md) · Original C check retained. Revisit if the relevant path changes. | Both permutations settle at 2.25 |
| M02 | Rechecked | Baseline | [Unrelated automation changes modulation timing](capability-atlas/runtime.md) · Original C check retained. Revisit if the relevant path changes. | No sample differs for a same-value event at 31 |
| M03 | Rechecked | Baseline | [Shared memory meter and tap layout](capability-atlas/runtime.md) · Original B check retained. Revisit if the relevant path changes. | 64 simultaneous meters and tap 900 survive reset |
| M04 | Rechecked | Baseline | [Readback based on wrong cabled base](capability-atlas/interaction.md) · Original D/E check retained. Revisit if the relevant path changes. | Actual and reported 1.25, 2.25, 1.25 |
| M05 | Rechecked | Baseline | [Worklet resource envelope loses success](capability-atlas/interaction.md) · Original E check retained. Revisit if the relevant path changes. | Async worklet returns matching active targets |
| M06 | Rechecked | Baseline | [Live route and saved route disagree](capability-atlas/interaction.md) · Original E check retained. Revisit if the relevant path changes. | Save while previewing .25 keeps .125 |
| M07 | Rechecked | Baseline | [Reused element retains a dead knob](capability-atlas/interaction.md) · Original E check retained. Revisit if the relevant path changes. | One new and zero stale callbacks |
| M08 | Extend | On main | [Two touches share one edit origin](capability-atlas/interaction.md) · [`78756fd8`](https://github.com/ShamanicArts/manifold/commit/78756fd8) · Touch origins, log stepping, modulation capacity, spatial distance and frame alignment. | First release does not accidentally commit both |
| M09 | Extend | On main | [Keyboard jumps fivefold on log frequency control](capability-atlas/interaction.md) · [`78756fd8`](https://github.com/ShamanicArts/manifold/commit/78756fd8) · Touch origins, log stepping, modulation capacity, spatial distance and frame alignment. | Start at 100 Hz, verify documented increment and reset |
| M10 | Extend | On main | [Polyphonic route allocation exhausts slots](capability-atlas/runtime.md) · [`78756fd8`](https://github.com/ShamanicArts/manifold/commit/78756fd8) · Touch origins, log stepping, modulation capacity, spatial distance and frame alignment. | Fail the last voice allocation without changing previous patch |
| M11 | Extend | In review | [First voice does not describe a chord](capability-atlas/interaction.md) · [#88](https://github.com/ShamanicArts/manifold/pull/88) · Arcflash transfers chord focus on a quiet fourth attack stealing the first of three lanes. Lane-index comparison went from identical to 0.0309 RMS difference. Focus uses a generation counter. | Steal a voice and retire the stale indicator |
| M12 | Extend | In review | [Latest lane and latest note can diverge](capability-atlas/runtime.md) · [#88](https://github.com/ShamanicArts/manifold/pull/88) · Arcflash transfers chord focus on a quiet fourth attack stealing the first of three lanes. Lane-index comparison went from identical to 0.0309 RMS difference. Focus uses a generation counter. | Oscillator zero crossing does not transfer ownership |
| M13 | Rechecked | Baseline | [Removing stereo modulation interrupts right filter](capability-atlas/stereo.md) · Original F check retained. Revisit if the relevant path changes. | Silent modulator, differential stereo then equal amount, no imbalance |
| M14 | Patch | Patch tested | [Variation recall with protected controls](capability-atlas/interaction.md) · Causeway recalls and undoes variations in both worklet engines while protecting live gain under held keys. | Recall leaves live gain untouched, undo restores previous state |
| M15 | Extend | In review | [Compound editors depend on dragging](capability-atlas/interaction.md) · [#89](https://github.com/ShamanicArts/manifold/pull/89) · Optional numeric envelope editing and explicit cable endpoints. 22 widget tests and 59 UI parity checks. Browser only. | Complete a cable and point edit with keyboard and single taps |

## Notes and musical time

| ID | Original | State | Evidence or next action | Acceptance |
|---|---|---|---|---|
| N01 | Rechecked | Baseline | [Same-key release cancels both occurrences](capability-atlas/performance.md) · Original D check retained. Revisit if the relevant path changes. | Releasing 101 leaves 102 active |
| N02 | Rechecked | Baseline | [Typed note onset leaves two instruments silent](capability-atlas/physical.md) · Original F check retained. Revisit if the relevant path changes. | Typed and legacy onsets sound in the graph at 13, then test offset 0 separately |
| N03 | Rechecked | Baseline | [Seventeenth chord generates unowned notes](capability-atlas/performance.md) · Original F check retained. Revisit if the relevant path changes. | Every emitted voice has exactly one release |
| N04 | Rechecked | Baseline | [Microtonal velocity-zero release uses wrong key](capability-atlas/performance.md) · Original F check retained. Revisit if the relevant path changes. | 24-EDO input 81 releases emitted 75 |
| N05 | Rechecked | Baseline | [Dense clip leaves an unmatched release](capability-atlas/performance.md) · Original F check retained. Revisit if the relevant path changes. | 49 simultaneous notes return to zero active voices |
| N06 | Extend | In review | [Performance expression falls through transformations](capability-atlas/performance.md) · [#57](https://github.com/ShamanicArts/manifold/pull/57) · Occurrence-scoped expression across native and browser hosts. Check individual receiving nodes before assuming per-note support. | Overlap same note twice and modulate just one |
| N07 | Extend | In review | [Tuning is more than one scalar reference](capability-atlas/performance.md) · [#58](https://github.com/ShamanicArts/manifold/pull/58) · Non-octave keyboard maps and morph. Native 42-point test below 0.015 cent worst error. Gate sampling needs a new rising edge. | Round-trip a non-octave period and held-note retune |
| N08 | Repair | On main | [A seek replays a skipped past attack](capability-atlas/performance.md) · [`f210d093`](https://github.com/ShamanicArts/manifold/commit/f210d093) · Composition and transport regression tests. | Jump past a short note without firing it |
| N09 | Repair | On main | [A stepped value arrives one sample late](capability-atlas/performance.md) · [`f210d093`](https://github.com/ShamanicArts/manifold/commit/f210d093) · Composition and transport regression tests. | Compare exactly at step minus one, step, step plus one |
| N10 | Rechecked | Baseline | [Punch changes an untouched S-curve](capability-atlas/performance.md) · Original F check retained. Revisit if the relevant path changes. | Compare every pre-punch sample against original |
| N11 | Repair | In review | [Ratchet setting leaves one attack](capability-atlas/performance.md) · [#55](https://github.com/ShamanicArts/manifold/pull/55) · Separate retrigger lane and 1–4 swung subdivisions. Oversized event batches remain bounded. | Count one and four onsets at the two settings |
| N12 | Rechecked | Baseline | [Clip row fires twice at a floating boundary](capability-atlas/composition.md) · Original F check retained. Revisit if the relevant path changes. | Sweep 256 block sizes, one attack at frame 6000 |
| N13 | Repair | On main | [Adjacent notes reverse under swing](capability-atlas/composition.md) · [`f210d093`](https://github.com/ShamanicArts/manifold/commit/f210d093) · Composition and transport regression tests. | Compare 0.549 and 0.551 beats before and after |
| N14 | Extend | In review | [Overlapping gates conceal retriggers](capability-atlas/composition.md) · [#55](https://github.com/ShamanicArts/manifold/pull/55) · Separate retrigger lane and 1–4 swung subdivisions. Oversized event batches remain bounded. | 16 MIDI attacks yield 16 trigger edges |
| N15 | Repair | On main | [Quantized launch differs on a fresh node](capability-atlas/composition.md) · [`f210d093`](https://github.com/ShamanicArts/manifold/commit/f210d093) · Composition and transport regression tests. | Cold and primed nodes launch on same chosen bar |
| N16 | Repair | On main | [Clip tail sentinel disappears beyond capacity](capability-atlas/composition.md) · [`c644aa36`](https://github.com/ShamanicArts/manifold/commit/c644aa36) · Pack and resource regression fixes. | Test 204/205 and 1024/1025 across Wasm and native |
| N17 | Patch | Patch tested | [Euclidean orientation differs by convention](capability-atlas/composition.md) · Causeway compared every fill and rotation for sizes through 32. All 11,968 masks and 290,224 gate bits agreed after orientation conversion. | Compare every mask including fills 0 and N |
| N18 | Extend | In review | [Chance decisions change on replay](capability-atlas/composition.md) · [#61](https://github.com/ShamanicArts/manifold/pull/61) · Seeded replay and short-register pitch policies. Legacy pitch remains the default. | Render with varied block boundaries and after seek |
| N19 | Extend | In review | [Short shift registers can collapse pitch variety](capability-atlas/composition.md) · [#61](https://github.com/ShamanicArts/manifold/pull/61) · Seeded replay and short-register pitch policies. Legacy pitch remains the default. | Each length spans the intended weighted degrees |
| N20 | Repair | On main | [Closest chord degree across the octave](capability-atlas/composition.md) · [`f210d093`](https://github.com/ShamanicArts/manifold/commit/f210d093) · Composition and transport regression tests. | 71 can choose allowed 72 over 68 |
| N21 | Extend | In review | [Tracker effects and instrument memory](capability-atlas/composition.md) · [#68](https://github.com/ShamanicArts/manifold/pull/68) · Independent tracker columns, prepared slots and quantized launch. #69 carries offsets through Wasm. #70 fixes constant tempo clip offsets. | Jump into a row and compare restored state |
| N22 | Extend | In review | [Live pattern replacement](capability-atlas/composition.md) · [#68](https://github.com/ShamanicArts/manifold/pull/68) · Independent tracker columns, prepared slots and quantized launch. #69 carries offsets through Wasm. #70 fixes constant tempo clip offsets. | Swap before a downbeat under sustain and verify no duplicate offs |
| N23 | Repair | On main | [Stopped host still emits a Markov attack](capability-atlas/performance.md) · [`f210d093`](https://github.com/ShamanicArts/manifold/commit/f210d093) · Composition and transport regression tests. | Stopped host produces no events in follow mode |
| N24 | Repair | On main | [Mid-block tempo jump shifts beat crossing](capability-atlas/performance.md) · [`f210d093`](https://github.com/ShamanicArts/manifold/commit/f210d093) · Composition and transport regression tests. | 60 to 180 BPM step crosses halfway through each test span |

## Oscillators and physical models

| ID | Original | State | Evidence or next action | Acceptance |
|---|---|---|---|---|
| O01 | Repair | On main | [Unison hard sync depends on prehistory](capability-atlas/synthesis.md) · [`3ee02762`](https://github.com/ShamanicArts/manifold/commit/3ee02762) · Model tuning, excitation and oversampled filter fixes. | Two incoming phases converge after the edge at 1,2,4,8 voices |
| O02 | Rechecked | Baseline | [Zero PM input still causes an index-dependent jump](capability-atlas/synthesis.md) · Original F check retained. Revisit if the relevant path changes. | Vary index with a silent cable and compare continuity |
| O03 | Rechecked | Baseline | [Imported harmonic 1000 reappears as 24](capability-atlas/synthesis.md) · Original F check retained. Revisit if the relevant path changes. | Project each mip onto unwanted alias bins |
| O04 | Extend | In review | [Stereo PM can implicitly sum to mono](capability-atlas/synthesis.md) · [#64](https://github.com/ShamanicArts/manifold/pull/64) · Signed stereo FM, independent and mid PM plus sync and AM. Undertow uses the new node. Existing wavetable inputs keep the original downmix. | Invert R modulator and measure L invariance |
| O05 | Patch | Patch tested | [Configurable operator algorithms](capability-atlas/synthesis.md) · Dual FM topologies on six voices. Native 3-rate stress and control restoration. No new scheduler required for this case. | Compare two topologies at equal perceived level and modulation index |
| O06 | Extend | In review | [Through-zero FM, PM, hard sync and audio rate gain](capability-atlas/synthesis.md) · [#64](https://github.com/ShamanicArts/manifold/pull/64) · Signed stereo FM, independent and mid PM plus sync and AM. Undertow uses the new node. Existing wavetable inputs keep the original downmix. | Negative increments reverse direction continuously, no hidden rectification |
| O07 | Extend | In review | [Table authoring and interpolation](capability-atlas/synthesis.md) · [#71](https://github.com/ShamanicArts/manifold/pull/71) · Author 256 frames and bake phase-aware transitions. Umbra compares rotating and cancelling paths. Main also adds spectral controls at 8629e88b. | Morph opposing phases without unintended midpoint cancellation |
| O08 | Extend | In review | [Stable partial identity](capability-atlas/synthesis.md) · [#82](https://github.com/ShamanicArts/manifold/pull/82) · Timing from a source-local sample clock. Follow-up to #73 and #78. Explicit track IDs survive crossings, silent gaps and revised observations. | Cross amplitudes without exchanging trajectories |
| O09 | Repair | On main | [Long modal decay contracts at high rates](capability-atlas/synthesis.md) · [`3ee02762`](https://github.com/ShamanicArts/manifold/commit/3ee02762) · Modal decay. A 15 s target measured 15.000325 s at 44.1, 48 and 96 kHz in the follow-up. | One and fifteen second fits at 44.1, 48 and 96 kHz |
| O10 | Rechecked | Baseline | [Two low bowed notes share a strongest spectral line](capability-atlas/synthesis.md) · Original F check retained. Revisit if the relevant path changes. | Track fundamentals and cent errors at fixed pitch across rates |
| O11 | Repair | On main | [Zero pluck stiffness retunes by about 21 Hz at 1 kHz](capability-atlas/physical.md) · [`3ee02762`](https://github.com/ShamanicArts/manifold/commit/3ee02762) · Model tuning, excitation and oversampled filter fixes. | Sweep through the cutoff for enabling dispersion |
| O12 | Repair | On main | [Previous loud pluck colours a quiet pluck after silence](capability-atlas/physical.md) · [`3ee02762`](https://github.com/ShamanicArts/manifold/commit/3ee02762) · Model tuning, excitation and oversampled filter fixes. | Match quiet impulses after long silent gaps |
| O13 | Repair | In review | [Drum decay and second hit vary by rate or callback size](capability-atlas/physical.md) · [#60](https://github.com/ShamanicArts/manifold/pull/60) · Rate-dependent strike gain remained after decay repair. Measured −40.16 dBFS across 44.1, 48 and 96 kHz after calibration. | Compare 16 and 127 frame renders with a second hit after five seconds |
| O14 | Repair | On main | [A ringing pluck reports zero tail](capability-atlas/physical.md) · [`c644aa36`](https://github.com/ShamanicArts/manifold/commit/c644aa36) · Pack and resource regression fixes. | One-second continuation survives a plan-driven export |
| O15 | Study | Open | [Velocity-dependent hammer contact](capability-atlas/physical.md) · Keep the eight-mode energy reference offline. | Compare finite-contact model and impulse at centre and off-axis |
| O16 | Extend | In review | [Piano pedal, re-strike and sympathetic ringing](capability-atlas/physical.md) · [#81](https://github.com/ShamanicArts/manifold/pull/81) · Soundboard exercises repeated keys, pedal capture and sympathetic octave coupling. Silent held key has zero tail when decoupled. | Lift pedal across overlapping re-strikes without losing held energy |
| O17 | Study | Open | [Wind instruments with vents and valve motion](capability-atlas/physical.md) · Couple a reusable exciter to a scattering junction. | Compare register transitions under a pressure ramp with fixed pitch input |
| O18 | Study | Open | [Membrane or plate as a distributed system](capability-atlas/physical.md) · Compare sparse modes against a spatial grid. | Move strike and pickup independently under equal cost |

## Filters and nonlinear circuits

| ID | Original | State | Evidence or next action | Acceptance |
|---|---|---|---|---|
| F01 | Repair | On main | [Oversampled filter dry latency differs from wet](capability-atlas/circuits.md) · [`3ee02762`](https://github.com/ShamanicArts/manifold/commit/3ee02762) · Model tuning, excitation and oversampled filter fixes. | Measure at 2,4,8× and during crossfade |
| F02 | Repair | On main | [FM side input arrives at a different internal phase](capability-atlas/circuits.md) · [`3ee02762`](https://github.com/ShamanicArts/manifold/commit/3ee02762) · Model tuning, excitation and oversampled filter fixes. | Scan pulse offset against the zero-FM reference |
| F03 | Rechecked | Baseline | [Inactive ladder state returns after a silent topology change](capability-atlas/circuits.md) · Original F check retained. Revisit if the relevant path changes. | Switch through SEM in silence and measure residual |
| F04 | Repair | On main | [Sustained oscillation outlives reported tail](capability-atlas/circuits.md) · [`3ee02762`](https://github.com/ShamanicArts/manifold/commit/3ee02762) · Model tuning, excitation and oversampled filter fixes. | Compare quiet threshold, hard cap and declared tail |
| F05 | Study | Open | [Nonlinear aliasing depends on signal and history](capability-atlas/circuits.md) · Use coherent projections and high-rate references. | Sweep drive, bias, two tones, fold and feedback with latency matched |
| F06 | Study | Open | [Diode stage convergence](capability-atlas/circuits.md) · Compare bounded solver to scalar reference. | Report worst residual and iteration ceiling for abrupt drive |
| F07 | Patch | Open | [Amp and cabinet](capability-atlas/circuits.md) · Split preamp, power behaviour and loaded response. | Bypass stages separately and measure harmonic transfer |
| F08 | Study | In review | [Tape motion, hysteresis and history](capability-atlas/circuits.md) · [#97](https://github.com/ShamanicArts/manifold/pull/97) · Capstan acceleration and braking time constants now follow sample rate. Keep 48 kHz unchanged. Magnetic history and warmup tested independently. | Repeat ramps after opposite magnetic and speed histories |

## Spectral and sample playback

| ID | Original | State | Evidence or next action | Acceptance |
|---|---|---|---|---|
| S01 | Repair | On main | [First and last temporal analysis frame disagree with playback](capability-atlas/sampling.md) · [`c644aa36`](https://github.com/ShamanicArts/manifold/commit/c644aa36) · Pack and resource regression fixes. | Load two distinct partial sets and inspect both ends |
| S02 | Rechecked | Baseline | [Interpolation leaks across a loop boundary](capability-atlas/sampling.md) · Original F check retained. Revisit if the relevant path changes. | Put an outlier just beyond the loop and listen for leakage |
| S03 | Repair | On main | [Granulator preload aliases on rate conversion](capability-atlas/sampling.md) · [`3465ea4e`](https://github.com/ShamanicArts/manifold/commit/3465ea4e) · Spectral, analysis, true-peak and reverb regressions. | An out-of-band sine should not reappear at the folded frequency |
| S04 | Repair | On main | [Neutral spectral mix creates separated transients](capability-atlas/sampling.md) · [`3465ea4e`](https://github.com/ShamanicArts/manifold/commit/3465ea4e) · Spectral, analysis, true-peak and reverb regressions. | Compare the two impulse arrival times at 50 percent |
| S05 | Extend | In review | [Layered sampler articulation](capability-atlas/sampling.md) · [#56](https://github.com/ShamanicArts/manifold/pull/56) · Attack and release ownership across articulation edits. See #53 for graph and one-shot playback. | Overlapping zones trigger correct layer count and note-off samples |
| S06 | Extend | In review | [Round robin with phase-coherent microphones](capability-atlas/sampling.md) · [#59](https://github.com/ShamanicArts/manifold/pull/59) · Cursor snapshot and mask oracle. #53 adds linked mic playback, transfer, ownership and save/reopen checks. PCM residency remains separate. | Save and replay with stable sequence across voice stealing |
| S07 | Extend | In review | [Large instruments without a full resident bank](capability-atlas/sampling.md) · [#75](https://github.com/ShamanicArts/manifold/pull/75) · Paged Rust readers and reverse cursors with bounded memory and explicit dropout counts. Device embedding still requires offline preparation. | Inject worker stalls during dense chords and inspect fallback |
| S08 | Extend | In review | [Reverse and variable-rate streamed playback](capability-atlas/sampling.md) · [#75](https://github.com/ShamanicArts/manifold/pull/75) · Paged Rust readers and reverse cursors with bounded memory and explicit dropout counts. Device embedding still requires offline preparation. | Reverse at loop boundaries with a cold cache |
| S09 | Extend | In review | [Warp markers separate pitch and musical time](capability-atlas/sampling.md) · [#79](https://github.com/ShamanicArts/manifold/pull/79) · Resident and paged WSOLA and Hermite outputs matched over 108,000 frames each. Boundary shifts up to 610 frames under WSOLA need transient tests. | Move one transient without changing its neighbouring pitch |
| S10 | Patch | In review | [Playable grain cloud](capability-atlas/sampling.md) · [#90](https://github.com/ShamanicArts/manifold/pull/90) · Cirrus reload and same-seed differences were zero. Advancing the seed by one changed the 48 kHz render by 0.2421 RMS. JS and Rust preserve omitted legacy arguments. | Recall the same seed, then test a deliberately different one |
| S11 | Study | In review | [Percussive versus sustained stretching](capability-atlas/sampling.md) · [#85](https://github.com/ShamanicArts/manifold/pull/85) · Dovetail reduced median peak displacement from 371 to 54 frames at 24 kHz. Twelve of thirteen improved. The VST plays prepared files. Check doubled attacks separately. | Score doubled attacks and interchannel phase drift |
| S12 | Study | Open | [Partial resynthesis with noisy residual](capability-atlas/sampling.md) · Separate tracked sinusoidal energy and stochastic envelope. | Mute each path and quantify reconstruction error |

## Analysis

| ID | Original | State | Evidence or next action | Acceptance |
|---|---|---|---|---|
| A01 | Patch | Patch tested | [Detect an attack at the exact input sample](capability-atlas/analysis.md) · [Impulse trace](studies/analysis.txt). Edge detector delivered exactly one frame at 4111 and 8317. Block comparator missed the first. | Two impulses cause two one-sample events at 4111 and 8317 |
| A02 | Extend | On main | [Schmitt trigger and refractory interval](capability-atlas/analysis.md) · [`86295a9b`](https://github.com/ShamanicArts/manifold/commit/86295a9b) · Sample-rate Schmitt node with refractory period. Check exact blanking boundary separately. | Reject chatter while resolving two sufficiently spaced transients |
| A03 | Repair | On main | [Low pitch disappears at high sample rates](capability-atlas/analysis.md) · [`3465ea4e`](https://github.com/ShamanicArts/manifold/commit/3465ea4e) · Spectral, analysis, true-peak and reverb regressions. | 55 and 82.4 Hz received correctly or explicitly marked outside range |
| A04 | Extend | In review | [Stereo cancellation changes analysis result](capability-atlas/analysis.md) · [#74](https://github.com/ShamanicArts/manifold/pull/74) · Channel-selected monophonic evidence, repeated attacks and supplied onset boundaries. The condensed summary stays compatible. | Compare mono, hard-left, opposite polarity and independent tones |
| A05 | Repair | On main | [Temporal frame start disagrees with implied hop](capability-atlas/analysis.md) · [`78756fd8`](https://github.com/ShamanicArts/manifold/commit/78756fd8) · Touch origins, log stepping, modulation capacity, spatial distance and frame alignment. | Map frame seven and last frame to original PCM |
| A06 | Extend | In review | [Consecutive notes share a pitch](capability-atlas/analysis.md) · [#74](https://github.com/ShamanicArts/manifold/pull/74) · Channel-selected monophonic evidence, repeated attacks and supplied onset boundaries. The condensed summary stays compatible. | Two separated attacks at one frequency become two owned notes |
| A07 | Patch | Open | [Spectral features drive a device](capability-atlas/analysis.md) · Calibrate units and smooth a mapped control. | Level-match two different spectra and test response |
| A08 | Extend | In review | [Editable slicing and beat analysis](capability-atlas/analysis.md) · [#77](https://github.com/ShamanicArts/manifold/pull/77) · Editable source-bound candidates, rejections and downbeat anchors. No tempo inference. | Re-analyze without losing a corrected downbeat or slice |
| A09 | Study | Open | [Vocal pitch versus formant motion](capability-atlas/analysis.md) · Compare source-filter and pitch-synchronous approaches. | Hold vowel identity through a pitch sweep and leave fricatives unvoiced |

## Dynamics and space

| ID | Original | State | Evidence or next action | Acceptance |
|---|---|---|---|---|
| D01 | Rechecked | Baseline | [Compressor 5 s release becomes 208 ms at 48 kHz](capability-atlas/effects.md) · Original F check retained. Revisit if the relevant path changes. | Measure one-e-fold time across four sample rates |
| D02 | Rechecked | Baseline | [Noise gate 120 ms default collapses at high rates](capability-atlas/effects.md) · Original F check retained. Revisit if the relevant path changes. | Test distance above floor independently of hold |
| D03 | Repair | On main | [Integrated loudness depends on section order](capability-atlas/effects.md) · [`c644aa36`](https://github.com/ShamanicArts/manifold/commit/c644aa36) · Pack and resource regression fixes. | Match both reconstructed gate results within declared tolerance |
| D04 | Repair | On main | [Meter understates a known intersample peak](capability-atlas/effects.md) · [`3465ea4e`](https://github.com/ShamanicArts/manifold/commit/3465ea4e) · Spectral, analysis, true-peak and reverb regressions. | Quarter-rate sinusoid plus independent phase sweep |
| D05 | Keep | Baseline | [True-peak limiting improves the steady tone](capability-atlas/effects.md) · Original A check retained. Revisit if the relevant path changes. | Inspect final peaks after rate conversion and bypass |
| D06 | Patch | Open | [De-ess or duck by external key](capability-atlas/effects.md) · Filter the key and enable sidechain. | Mute the key, then resume from a silent programme |
| D07 | Extend | On main | [Shared calibrated detector and gain computer](capability-atlas/effects.md) · [`c48fc8bc`](https://github.com/ShamanicArts/manifold/commit/c48fc8bc) · Gain-computer floor ramp and decibel output. Exercise the full sidechain separately. | Compare matched time constants at four rates with two-channel input |
| D08 | Extend | On main | [Dynamic EQ per band](capability-atlas/effects.md) · [`771fefa0`](https://github.com/ShamanicArts/manifold/commit/771fefa0) · Declarative dynamic EQ engine on main. Check attack and recombination in an instrument. | Isolated resonance moves one bell without excess gain elsewhere |
| D09 | Study | Open | [Selective spectral masking](capability-atlas/effects.md) · Prototype a dual-input STFT ratio mask. | Suppress one of two nearby tones and null a unity mask |
| D10 | Keep | Baseline | [True stereo convolution works at partition edges](capability-atlas/effects.md) · Original A check retained. Revisit if the relevant path changes. | Cross-channel ratios 2 and 4/3 at all four taps |
| D11 | Repair | On main | [IR upload silently drops a late reflection](capability-atlas/effects.md) · [`c644aa36`](https://github.com/ShamanicArts/manifold/commit/c644aa36) · Pack and resource regression fixes. | Frame 65536 cannot disappear behind unqualified success |
| D12 | Study | Open | [Long IRs with bounded peak CPU](capability-atlas/effects.md) · Stagger late tiers and share immutable spectra. | Profile tier collisions and live IR replacement |
| D13 | Repair | On main | [Small diffused room overshoots requested decay](capability-atlas/effects.md) · [`3465ea4e`](https://github.com/ShamanicArts/manifold/commit/3465ea4e) · Spectral, analysis, true-peak and reverb regressions. | Fit all three matrices across size and diffusion |
| D14 | Patch | Patch tested | [Hybrid room, plate and pitched tails](capability-atlas/effects.md) · Causeway keeps the return alive across a send change. Early arrivals 528 and 816 frames. Freezing raises late RMS from 0.00000113 to 0.000825. | Match first arrival and compare freeze, mute and mono sum |

## Spatial playback

| ID | Original | State | Evidence or next action | Acceptance |
|---|---|---|---|---|
| W01 | Keep | Baseline | [World field and listener yaw](capability-atlas/spatial.md) · Original A check retained. Revisit if the relevant path changes. | Five bearings at positive and negative yaw |
| W02 | Rechecked | Baseline | [Front and rear binaural responses nearly cancel](capability-atlas/spatial.md) · Original F check retained. Revisit if the relevant path changes. | Both pairs separate without breaking lateral symmetry |
| W03 | Extend | On main | [Distance saturates at 50 m](capability-atlas/spatial.md) · [`78756fd8`](https://github.com/ShamanicArts/manifold/commit/78756fd8) · Touch origins, log stepping, modulation capacity, spatial distance and frame alignment. | 80 m differs from 50 m without double delay |
| W04 | Extend | On main | [5.1 speaker angles yield four feeds](capability-atlas/spatial.md) · [`86727e48`](https://github.com/ShamanicArts/manifold/commit/86727e48) · 5.1 centre and LFE wiring. Verify non-default routing in a host separately. | One impulse per negotiated channel at export |
| W05 | Study | In review | [Measured binaural impulse responses](capability-atlas/spatial.md) · [#96](https://github.com/ShamanicArts/manifold/pull/96) · 710 measured directions. Five-fold held-out first order residual −0.525 dB vs nearest −5.852 dB. Peak-lag error 17.04 vs 3.38 frames. Retain offline, no moving-listener panel. | Compare held-out directions and moving human listeners |
| W06 | Study | In review | [Higher-order sound fields](capability-atlas/spatial.md) · [#94](https://github.com/ShamanicArts/manifold/pull/94) · Validate 16 planes. Explicit first-order fallback reports 12 drops. V1 host transport unchanged. | Order 3 negotiates 16 planes or explicit fallback |
| W07 | Extend | In review | [Many emitters, few rendered voices](capability-atlas/spatial.md) · [#91](https://github.com/ShamanicArts/manifold/pull/91) · Starling bakes 512 emitters into 12 slots, then rotates the field live. Median 123.2 µs for 10,000 moving sources with 64 active in the separate scheduler probe. | Bound callbacks during promotions, door changes and teleportation |

## Learning

| ID | Original | State | Evidence or next action | Acceptance |
|---|---|---|---|---|
| L01 | Keep | Baseline | [Two editable matrix layers implement a nonlinear map](capability-atlas/learning.md) · Original A check retained. Revisit if the relevant path changes. | Evaluate absolute difference including exact ties |
| L02 | Patch | Study run | [Nearest prototype without a new backend](capability-atlas/learning.md) · [Reload and fitting](studies/learning.txt). Eight labelled decisions matched. Four samples of target error invalidated the fitted cutoff at equal budget. | Compare all labelled synthetic decisions before and after reload |
| L03 | Patch | Study run | [Match a filter to a reference](capability-atlas/learning.md) · [Reload and fitting](studies/learning.txt). Eight labelled decisions matched. Four samples of target error invalidated the fitted cutoff at equal budget. | Compare aligned and four-frame shifted fits with equal budgets |
| L04 | Study | Open | [Small-sample gesture classification](capability-atlas/learning.md) · Split by performer and session before training. | Beat simple prototypes on held-out sessions and reject unknowns |
| L05 | Study | Open | [Differentiable parameter proposal](capability-atlas/learning.md) · Verify every candidate with actual Manifold rendering. | Reject proxy-only gains that vanish on real output |
| L06 | Study | Open | [Streaming neural effects](capability-atlas/learning.md) · Pick stateful kernels or bounded buffered inference deliberately. | Include state reset, deadline miss and bypass recovery |

## Performance

| ID | Original | State | Evidence or next action | Acceptance |
|---|---|---|---|---|
| B01 | Patch | Patch tested | [Wide pitch range through bipolar sample-and-hold](capability-atlas/hardware.md) · [Pitch trace](studies/hardware.txt). Mode 0 with factor 6 reached all 128 notes within 0.00077 cents. Factor 1 missed 103. | All 128 MIDI pitches survive the saved graph |
| B02 | Extend | In review | [Drum sound survives pattern changes](capability-atlas/hardware.md) · [#86](https://github.com/ShamanicArts/manifold/pull/86) · Rookery on 48c19997 combines #60 and #86. A held pad survives a kit checkpoint, pattern change, sound recall and undo in two Wasm engines. The native preset stores both groups. | Change pattern while a fill plays, restore only requested values |
| B03 | Patch | Patch tested | [Scene fader leaves old echoes sounding](capability-atlas/hardware.md) · Causeway keeps the return alive across a send change. Early arrivals 528 and 816 frames. Freezing raises late RMS from 0.00000113 to 0.000825. | Move to opposite scene with feedback ringing |
| B04 | Extend | In review | [Independent pressure, pitch and retrigger](capability-atlas/hardware.md) · [#57](https://github.com/ShamanicArts/manifold/pull/57) · Quill detuned three same-key notes to 220, 440 and 880 Hz, with two independent pressure crossings. Native pressure probe retriggered. Hosts must supply identity to address repeated keys. | Three fingers hold, bend and retrigger independently |
| B05 | Extend | In review | [Edits and splices generate clock events](capability-atlas/hardware.md) · [#92](https://github.com/ShamanicArts/manifold/pull/92) · Spindle tested both directions and loop counts. Muting the opposite bell produced zero delta. The active bell changed audio only after a boundary. #93 fixes confined PCM authoring. | Reverse across a splice at non-unit speed and check event count |

## Gate logic

| ID | Original | State | Evidence or next action | Acceptance |
|---|---|---|---|---|
| G01 | Patch | On main | [A two-threshold state at sample cadence](capability-atlas/logic.md) · [`86295a9b`](https://github.com/ShamanicArts/manifold/commit/86295a9b) · Sample-rate Schmitt node with refractory period. Check exact blanking boundary separately. | 0 errors on 4,113 samples including adjacent reversals |
| G02 | Patch | Patch tested | [Exact half-level and merged trigger pulses](capability-atlas/logic.md) · [Half-level trace](studies/logic.txt). Normalize once at an inclusive edge and use zero extension for six hits. Direct half-level stayed low. Stretching lost two. | Half-level fires consistently downstream and all six short pulses arrive |
| G03 | Patch | Patch tested | [Boolean gate combinations](capability-atlas/logic.md) · [Logic render](studies/logic.txt) after JSON. Boolean rows exact. Floor indexing gave 8192 visits per lane. Falling-edge copy followed by rising publication recovered 0, 0.25, 0.75. | Four truth rows survive project JSON and rendering |
| G04 | Patch | Patch tested | [Equal time on eight inputs](capability-atlas/logic.md) · [Logic render](studies/logic.txt) after JSON. Boolean rows exact. Floor indexing gave 8192 visits per lane. Falling-edge copy followed by rising publication recovered 0, 0.25, 0.75. | 8,192 visits per input in a 65,536-sample scan |
| G05 | Patch | Patch tested | [Remember a previous event](capability-atlas/logic.md) · [Logic render](studies/logic.txt) after JSON. Boolean rows exact. Floor indexing gave 8192 visits per lane. Falling-edge copy followed by rising publication recovered 0, 0.25, 0.75. | Three strikes expose initial zero and both previous values |
| G06 | Extend | In review | [Count irregular events independently of block size](capability-atlas/logic-panel.md) · [#54](https://github.com/ShamanicArts/manifold/pull/54) · Edge history, wrap and reset. Clock division exercised by the integration graph. | Dividing the same 16 triggers by two is invariant to all five render partitions |
| G07 | Rechecked | Baseline | [Ten-minute ramp stalls before done](capability-atlas/checkpoint-g.md) · Original G check retained. Revisit if the relevant path changes. | One done at the declared boundary at all four rates |
| G08 | Rechecked | Baseline | [Large slide divisor leaves pitch flat](capability-atlas/checkpoint-g.md) · Original G check retained. Revisit if the relevant path changes. | Meet the requested residual on both channels and reverse without a step |
| G09 | Rechecked | Baseline | [Free-running ramps lose fractional periods](capability-atlas/checkpoint-g.md) · Original H check retained. Revisit if the relevant path changes. | Each of six periods produces the expected total frame count after 10,000 wraps |

## Organ and drawbars

| ID | Original | State | Evidence or next action | Acceptance |
|---|---|---|---|---|
| J01 | Repair | On main | [Adding an overtone steps the running fundamental](capability-atlas/organ.md) · [`5e5404c6`](https://github.com/ShamanicArts/manifold/commit/5e5404c6) · Split clock ticks, continuous harmonic gain and vocoder state and tails. | Crest edit under 0.005 first-sample deviation from steady control with settled gain preserved |
| J02 | Rechecked | Baseline | [First chorus split drops a channel](capability-atlas/checkpoint-g.md) · Original G check retained. Revisit if the relevant path changes. | Zero-depth split across 16, 127 and 128 frames stays matched within 1e-6 |
| J03 | Extend | In review | [Tonewheel and divider contacts share continuously running sources](capability-atlas/organ.md) · [#62](https://github.com/ShamanicArts/manifold/pull/62) · Shared terminals, foldback and key lift. Paired unison contact measured +6.02 dB. | Duplicate terminal adds 6.02 dB at equal gain then returns on release |
| J04 | Study | Open | [Rotating cabinet and ensemble](capability-atlas/organ.md) · Compare coupled moving taps with independent rotor inertia. | Phase offsets, speed ramps and sidebands match declared geometry |

## Vocoder

| ID | Original | State | Evidence or next action | Acceptance |
|---|---|---|---|---|
| V01 | Repair | On main | [Vocoder restores stale energy after dry interval](capability-atlas/vocoder.md) · [`5e5404c6`](https://github.com/ShamanicArts/manifold/commit/5e5404c6) · Split clock ticks, continuous harmonic gain and vocoder state and tails. | Two seconds of silent modulation agree on return across block splits |
| V02 | Extend | On main | [Consonant feed can bypass level](capability-atlas/vocoder.md) · [`c644aa36`](https://github.com/ShamanicArts/manifold/commit/c644aa36) · Muted master produced zero on both channels at 8 kHz including the high-pass path. [Rerun](studies/vocoder.txt). | Zero explicit master gives silence including high-frequency feed |
| V03 | Study | Study run | [Band coverage depends on carrier and analysis](capability-atlas/vocoder.md) · [Matched and offset grid](studies/vocoder.txt). Relative midpoints −42.74, −23.82 and −1.96 dB at width 0.3, 1 and 2.5. Phase-sensitive prediction explains the valley. | Resolve midpoint valleys separately from carrier spectral tilt |
| V04 | Repair | On main | [Vocoder declares zero tail while ringing](capability-atlas/vocoder.md) · [`5e5404c6`](https://github.com/ShamanicArts/manifold/commit/5e5404c6) · Split clock ticks, continuous harmonic gain and vocoder state and tails. | Retain at least the measured 16,710-frame offset for the narrow test |

## Synchronisation

| ID | Original | State | Evidence or next action | Acceptance |
|---|---|---|---|---|
| T01 | Repair | On main | [LinkClock pulse count changes with host slices](capability-atlas/sync.md) · [`5e5404c6`](https://github.com/ShamanicArts/manifold/commit/5e5404c6) · Split clock ticks, continuous harmonic gain and vocoder state and tails. | Eight beats, two bars across every tested partition and redundant event |
| T02 | Repair | In review | [Clock authority and meter conversion](capability-atlas/sync.md) · [#65](https://github.com/ShamanicArts/manifold/pull/65) · 7/8 quantum and explicit source release. #66 separately fixes absolute loop position. | 7/8 bar is 84,000 frames at 48 kHz and 120 quarter notes per minute |
| T03 | Extend | In review | [Late beat updates and clock drift](capability-atlas/sync.md) · [#72](https://github.com/ShamanicArts/manifold/pull/72) · Capture and presentation offsets, clock drift and stale observation handling. | Under one sample peak after acquisition with exact reference times and known rate |
| T04 | Extend | In review | [MIDI transport and OSC bundle timing](capability-atlas/sync.md) · [#76](https://github.com/ShamanicArts/manifold/pull/76) · MIDI timing lane, song position and bounded follower. #80 adds OSC grouping and timetags on the control worker. Hardware timing remains unverified. | Clock, start, stop, continue and song position survive alongside note timing |
| T05 | Rechecked | Baseline | [Typed CLAP zero-velocity attack treated as release](capability-atlas/checkpoint-g.md) · Original G check retained. Revisit if the relevant path changes. | Native note ID 102 remains a zero attack while raw 0x90 velocity 0 releases |
