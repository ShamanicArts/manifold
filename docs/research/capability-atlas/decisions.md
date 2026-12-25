# Capability and experiment register

Read a row as a decision about one behaviour. The chapter link carries the source, peer and reproducibility context. Search the literal IDs in the offline reader or use them in an issue. These are proposed priorities. No row implies adoption of a peer's code or that a named device is cloned.

* **Keep** marks a demonstrated or inspected capability. **Patch** means combine existing pieces. **Repair** denotes an observed discrepancy in the named snapshot. **Extend** adds a contract or primitive not found in the inspected path. **Study** needs an experiment before making a feature commitment. **Rechecked** marks a specific witness corrected on a later snapshot.
* **0** protects recorded material, release behaviour or silent failures. **1** improves common instrument behaviour. **2** is a device experiment. **3** is exploratory. Order within a tier is flexible.
* **A** is v0.2.50. **B–H** are later commits. See [changes through E](verification.md), [F](latest.md) and [G and H](checkpoint-g.md) before opening any issue. A row about A is not a claim about every later build. On rechecked rows, the musical behaviour describes the original discrepancy. Scope identifies a passing replay. In particular, R03 sampled three frames, N10 checked a single exterior point, and N02 combines a direct onset test and an offset graph test. A label on a proposed experiment is its baseline. The final column describes a falsifiable test, including tests still to run.

| ID | Tier | Decision | Scope | Musical behaviour and evidence | Smallest action | Acceptance witness |
|---|---:|---|---|---|---|---|
| R01 | 0 | Repair | A/D | [A recorded take collapses a dropped interval](hosts.md) | Carry absolute frame spans and gap markers | Reopen a forced 8 + lost 4 + 4 take on a 16-frame timeline |
| R02 | 0 | Repair | A/D | [One freeze deletes another's cache](hosts.md) | Track ownership or use per-render handles | Delete A while B streams the same content, reopen B |
| R03 | 0 | Rechecked | F | [Retrospective copy can include overwritten data](performance.md) | Pin selected pages or retain pre-overwrite contents | Copy at full ring while recording and compare sequence numbers |
| R04 | 0 | Rechecked | D | [Serial tails truncate later echoes](hosts.md) | Keep cumulative downstream tail test | PlanTail retains all three taps at 0, 64 and 128 |
| R05 | 0 | Repair | D | [Quiet early gap hides future feedback](hosts.md) | Guard silence policy with pending delayed energy | A quiet gap before a known return must not erase it |
| R06 | 0 | Rechecked | D | [Explicit VST3 stereo bypass can mute input](hosts.md) | Test explicit and inferred layouts together | Fifth bypass block matches both channels after the fade |
| R07 | 1 | Extend | D | [Two output channels can carry different delay](hosts.md) | Declare compensated bus groups and independent stems | Align a 37-frame split on paired channels without changing artistic delays |
| R08 | 1 | Study | A | [Render allocation test includes unrelated activity](hosts.md) | Use callback and calling-thread counters | Report independent count distributions under repeated launches |
| R09 | 1 | Keep | D | [Real CLAP self-hosting](hosts.md) | Require actual binary in this CI case | Measure nonzero output and restore plugin state |
| R10 | 1 | Extend | A | [Ramped automation crossing a plug-in boundary](hosts.md) | Represent interval duration and endpoint ownership | Compare a ramp spanning two unequal callbacks against the reference trace |
| R11 | 1 | Study | A | [Live input and device clock divergence](hosts.md) | Estimate offset and drift independently | Sweep 100 ppm drift and timestamp cadence, plot residual frames |
| R12 | 1 | Extend | A | [Instance ranges shorter than catalog ranges](verification.md) | Expose prepared bounds and update class | Round-trip 2 s delay on both default and enlarged storage |
| R13 | 1 | Keep | A/E | [DSP pack shape and target readback](verification.md) | Retain manifest and finite-output sweeps | Explain all exceptions by ID, instance state or prepare class |
| R14 | 1 | Keep | A/E | [Stock engine and DSL construction](verification.md) | Add asset and event fixtures to surface sweep | Distinguish independent pass-through from audible node output |
| M01 | 0 | Rechecked | C | [Mixed modulation ranges depend on insertion order](runtime.md) | Retain permutation test | Both permutations settle at 2.25 |
| M02 | 1 | Rechecked | C | [Unrelated automation changes modulation timing](runtime.md) | Assert latch cadence over callback splits | No sample differs for a same-value event at 31 |
| M03 | 0 | Rechecked | B | [Shared memory meter and tap layout](runtime.md) | Generate offsets from one schema | 64 simultaneous meters and tap 900 survive reset |
| M04 | 0 | Rechecked | D/E | [Readback based on wrong cabled base](interaction.md) | Observe the effective target at the consumer | Actual and reported 1.25, 2.25, 1.25 |
| M05 | 1 | Rechecked | E | [Worklet resource envelope loses success](interaction.md) | Test accepted and rejected resources on both paths | Async worklet returns matching active targets |
| M06 | 0 | Rechecked | E | [Live route and saved route disagree](interaction.md) | Persist the committed logical route only | Save while previewing .25 keeps .125 |
| M07 | 1 | Rechecked | E | [Reused element retains a dead knob](interaction.md) | Own all event listeners by mount | One new and zero stale callbacks |
| M08 | 1 | Extend | E | [Two touches share one edit origin](interaction.md) | Track pointer or gesture group identity | First release does not accidentally commit both |
| M09 | 1 | Extend | E | [Keyboard jumps fivefold on log frequency control](interaction.md) | Use an explicit normalized or musical step policy | Start at 100 Hz, verify documented increment and reset |
| M10 | 1 | Extend | B | [Polyphonic route allocation exhausts slots](runtime.md) | Preflight expanded route budget and stage atomically | Fail the last voice allocation without changing previous patch |
| M11 | 1 | Extend | B | [First voice does not describe a chord](interaction.md) | Expose note focus and range with generation | Steal a voice and retire the stale indicator |
| M12 | 1 | Extend | B | [Latest lane and latest note can diverge](runtime.md) | Track onset generation independent of current value | Oscillator zero crossing does not transfer ownership |
| M13 | 1 | Rechecked | F | [Removing stereo modulation interrupts right filter](stereo.md) | Retain both histories through convergence | Silent modulator, differential stereo then equal amount, no imbalance |
| M14 | 2 | Patch | A | [Variation recall with protected controls](interaction.md) | Snapshot committed paths with exclusion set | Recall leaves live gain untouched, undo restores previous state |
| M15 | 1 | Extend | A | [Compound editors depend on dragging](interaction.md) | Offer numeric points and source/target pickers | Complete a cable and point edit with keyboard and single taps |
| N01 | 0 | Rechecked | D | [Same-key release cancels both occurrences](performance.md) | Retain lane-specific ID test | Releasing 101 leaves 102 active |
| N02 | 0 | Rechecked | F | [Typed note onset leaves two instruments silent](physical.md) | Handle ID-bearing events through each consumer | Typed and legacy onsets sound in the graph at 13, then test offset 0 separately |
| N03 | 0 | Rechecked | F | [Seventeenth chord generates unowned notes](performance.md) | Reserve output capacity before attacking | Every emitted voice has exactly one release |
| N04 | 0 | Rechecked | F | [Microtonal velocity-zero release uses wrong key](performance.md) | Remember emitted channel, note and bend allocation | 24-EDO input 81 releases emitted 75 |
| N05 | 0 | Rechecked | F | [Dense clip leaves an unmatched release](performance.md) | Reserve end events and handle overflow | 49 simultaneous notes return to zero active voices |
| N06 | 1 | Extend | A | [Performance expression falls through transformations](performance.md) | Retain note-scoped pitch, pressure, timbre and release | Overlap same note twice and modulate just one |
| N07 | 1 | Extend | A | [Tuning is more than one scalar reference](performance.md) | Prepare scale, keyboard map and unmapped-key policy | Round-trip a non-octave period and held-note retune |
| N08 | 1 | Repair | A | [A seek replays a skipped past attack](performance.md) | Distinguish discontinuity, catch-up and chase | Jump past a short note without firing it |
| N09 | 1 | Repair | A | [A stepped value arrives one sample late](performance.md) | Unify the boundary rule for interior and final points | Compare exactly at step minus one, step, step plus one |
| N10 | 0 | Rechecked | F | [Punch changes an untouched S-curve](performance.md) | Preserve outside interpolation and derivatives | Compare every pre-punch sample against original |
| N11 | 1 | Repair | A/D | [Ratchet setting leaves one attack](performance.md) | Implement the advertised subdivision or mark unavailable | Count one and four onsets at the two settings |
| N12 | 1 | Rechecked | F | [Clip row fires twice at a floating boundary](composition.md) | Assign each occurrence one integer frame owner | Sweep 256 block sizes, one attack at frame 6000 |
| N13 | 1 | Repair | A | [Adjacent notes reverse under swing](composition.md) | Use a monotone time transform where order is required | Compare 0.549 and 0.551 beats before and after |
| N14 | 1 | Extend | A | [Overlapping gates conceal retriggers](composition.md) | Offer trigger and sustained gate separately | 16 MIDI attacks yield 16 trigger edges |
| N15 | 1 | Repair | A | [Quantized launch differs on a fresh node](composition.md) | Initialize from current transport before first trigger | Cold and primed nodes launch on same chosen bar |
| N16 | 0 | Repair | A | [Clip tail sentinel disappears beyond capacity](composition.md) | Negotiate row count and explicit truncation policy | Test 204/205 and 1024/1025 across Wasm and native |
| N17 | 2 | Patch | A | [Euclidean orientation differs by convention](composition.md) | Translate phase at import | Compare every mask including fills 0 and N |
| N18 | 1 | Extend | A | [Chance decisions change on replay](composition.md) | Bind seed and reset to a defined occurrence policy | Render with varied block boundaries and after seek |
| N19 | 1 | Extend | A | [Short shift registers can collapse pitch variety](composition.md) | Separate bit length and degree mapping | Each length spans the intended weighted degrees |
| N20 | 1 | Repair | A | [Closest chord degree across the octave](composition.md) | Search adjacent periods before voicing | 71 can choose allowed 72 over 68 |
| N21 | 2 | Extend | A | [Tracker effects and instrument memory](composition.md) | Compile explicit row state into timed operations | Jump into a row and compare restored state |
| N22 | 2 | Extend | A | [Live pattern replacement](composition.md) | Schedule region swaps with releasing owners intact | Swap before a downbeat under sustain and verify no duplicate offs |
| N23 | 1 | Repair | A | [Stopped host still emits a Markov attack](performance.md) | Distinguish host follow from free run | Stopped host produces no events in follow mode |
| N24 | 1 | Repair | A | [Mid-block tempo jump shifts beat crossing](performance.md) | Integrate tempo segments instead of interpolating endpoints | 60 to 180 BPM step crosses halfway through each test span |
| O01 | 1 | Repair | A | [Unison hard sync depends on prehistory](synthesis.md) | Define phase reset for each lane | Two incoming phases converge after the edge at 1,2,4,8 voices |
| O02 | 1 | Rechecked | F | [Zero PM input still causes an index-dependent jump](synthesis.md) | Keep latency and phase stable through mode change | Vary index with a silent cable and compare continuity |
| O03 | 1 | Rechecked | F | [Imported harmonic 1000 reappears as 24](synthesis.md) | Band-limit before decimating the source cycle | Project each mip onto unwanted alias bins |
| O04 | 1 | Extend | A | [Stereo PM can implicitly sum to mono](synthesis.md) | Name downmix and independent-channel policies | Invert R modulator and measure L invariance |
| O05 | 2 | Patch | A | [Configurable operator algorithms](synthesis.md) | Compile routes and operator ratios to explicit operators | Compare two topologies at equal perceived level and modulation index |
| O06 | 2 | Extend | A | [Through-zero FM, PM, hard sync and audio rate gain](synthesis.md) | Expose separate typed inputs with rate contract | Negative increments reverse direction continuously, no hidden rectification |
| O07 | 2 | Extend | A | [Table authoring and interpolation](synthesis.md) | Prepare phase-aware frame sets separate from playback mips | Morph opposing phases without unintended midpoint cancellation |
| O08 | 2 | Extend | A | [Stable partial identity](synthesis.md) | Keep track IDs and continuity through sorting | Cross amplitudes without exchanging trajectories |
| O09 | 1 | Repair | A | [Long modal decay contracts at high rates](synthesis.md) | Re-evaluate radius bounds in time units | One and fifteen second fits at 44.1, 48 and 96 kHz |
| O10 | 1 | Rechecked | F | [Two low bowed notes share a strongest spectral line](synthesis.md) | Audit delay capacity and loop dispersion | Track fundamentals and cent errors at fixed pitch across rates |
| O11 | 1 | Repair | E | [Zero pluck stiffness retunes by about 21 Hz at 1 kHz](physical.md) | Unify dispersion bypass and delay compensation | Sweep through the cutoff for enabling dispersion |
| O12 | 1 | Repair | E | [Previous loud pluck colours a quiet pluck after silence](physical.md) | Manage comb history explicitly at excitation | Match quiet impulses after long silent gaps |
| O13 | 1 | Repair | E | [Drum decay and second hit vary by rate or callback size](physical.md) | Tie decay and pseudo-random advancement to physical time | Compare 16 and 127 frame renders with a second hit after five seconds |
| O14 | 0 | Repair | E | [A ringing pluck reports zero tail](physical.md) | Declare an audible bound or indefinite tail | One-second continuation survives a plan-driven export |
| O15 | 2 | Study | A | [Velocity-dependent hammer contact](physical.md) | Keep the eight-mode energy reference offline | Compare finite-contact model and impulse at centre and off-axis |
| O16 | 2 | Extend | A | [Piano pedal, re-strike and sympathetic ringing](physical.md) | Separate hammer, key, damper and body lifetimes | Lift pedal across overlapping re-strikes without losing held energy |
| O17 | 3 | Study | A | [Wind instruments with vents and valve motion](physical.md) | Couple a reusable exciter to a scattering junction | Compare register transitions under a pressure ramp with fixed pitch input |
| O18 | 3 | Study | A | [Membrane or plate as a distributed system](physical.md) | Compare sparse modes against a spatial grid | Move strike and pickup independently under equal cost |
| F01 | 1 | Repair | E | [Oversampled filter dry latency differs from wet](circuits.md) | Maintain a matched dry path | Measure at 2,4,8× and during crossfade |
| F02 | 1 | Repair | E | [FM side input arrives at a different internal phase](circuits.md) | Align modulation with the signal entering the nonlinear stage | Scan pulse offset against the zero-FM reference |
| F03 | 1 | Rechecked | F | [Inactive ladder state returns after a silent topology change](circuits.md) | Clear, crossfade or explicitly retain | Switch through SEM in silence and measure residual |
| F04 | 1 | Repair | E | [Sustained oscillation outlives reported tail](circuits.md) | Treat driven self-oscillation as an unbounded source | Compare quiet threshold, hard cap and declared tail |
| F05 | 2 | Study | A | [Nonlinear aliasing depends on signal and history](circuits.md) | Use coherent projections and high-rate references | Sweep drive, bias, two tones, fold and feedback with latency matched |
| F06 | 2 | Study | A | [Diode stage convergence](circuits.md) | Compare bounded solver to scalar reference | Report worst residual and iteration ceiling for abrupt drive |
| F07 | 2 | Patch | A | [Amp and cabinet](circuits.md) | Split preamp, power behaviour and loaded response | Bypass stages separately and measure harmonic transfer |
| F08 | 2 | Study | A | [Tape motion, hysteresis and history](circuits.md) | Ablate transport, magnetization and electronics | Repeat ramps after opposite magnetic and speed histories |
| S01 | 1 | Repair | A | [First and last temporal analysis frame disagree with playback](sampling.md) | Define frame identity and edge policy | Load two distinct partial sets and inspect both ends |
| S02 | 0 | Rechecked | F | [Interpolation leaks across a loop boundary](sampling.md) | Wrap every interpolation tap in the playable domain | Put an outlier just beyond the loop and listen for leakage |
| S03 | 1 | Repair | A | [Granulator preload aliases on rate conversion](sampling.md) | Filter before downsampling | An out-of-band sine should not reappear at the folded frequency |
| S04 | 1 | Repair | A | [Neutral spectral mix creates separated transients](sampling.md) | Delay the dry signal or define intentional bypass | Compare the two impulse arrival times at 50 percent |
| S05 | 1 | Extend | A | [Layered sampler articulation](sampling.md) | Choose immutable region IDs by key, velocity, articulation and release | Overlapping zones trigger correct layer count and note-off samples |
| S06 | 1 | Extend | A | [Round robin with phase-coherent microphones](sampling.md) | Choose a take once per strike across all mic views | Save and replay with stable sequence across voice stealing |
| S07 | 1 | Extend | A | [Large instruments without a full resident bank](sampling.md) | Pin attacks, prefetch pages, specify starvation | Inject worker stalls during dense chords and inspect fallback |
| S08 | 1 | Extend | A | [Reverse and variable-rate streamed playback](sampling.md) | Infer page demand from source-time trajectories | Reverse at loop boundaries with a cold cache |
| S09 | 2 | Extend | A | [Warp markers separate pitch and musical time](sampling.md) | Prepare a monotone beat-to-frame map | Move one transient without changing its neighbouring pitch |
| S10 | 2 | Patch | A | [Playable grain cloud](sampling.md) | Coordinate position, density, window and seeded spread | Recall the same seed, then test a deliberately different one |
| S11 | 2 | Study | A | [Percussive versus sustained stretching](sampling.md) | Compare transient resets and phase locking under equal delay | Score doubled attacks and interchannel phase drift |
| S12 | 2 | Study | A | [Partial resynthesis with noisy residual](sampling.md) | Separate tracked sinusoidal energy and stochastic envelope | Mute each path and quantify reconstruction error |
| A01 | 1 | Patch | A | [Detect an attack at the exact input sample](analysis.md) | Subtract fast and slow envelopes then use edge-detector | Two impulses cause two one-sample events at 4111 and 8317 |
| A02 | 1 | Extend | A | [Schmitt trigger and refractory interval](analysis.md) | Keep legacy block compare, add explicit per-sample state | Reject chatter while resolving two sufficiently spaced transients |
| A03 | 1 | Repair | A | [Low pitch disappears at high sample rates](analysis.md) | Declare frequency support from lag and rate | 55 and 82.4 Hz received correctly or explicitly marked outside range |
| A04 | 1 | Extend | A | [Stereo cancellation changes analysis result](analysis.md) | Attach channel and weighting policy to feature stream | Compare mono, hard-left, opposite polarity and independent tones |
| A05 | 1 | Repair | A | [Temporal frame start disagrees with implied hop](analysis.md) | Persist actual source-frame coordinates | Map frame seven and last frame to original PCM |
| A06 | 1 | Extend | A | [Consecutive notes share a pitch](analysis.md) | Combine pitch confidence, onsets and releases | Two separated attacks at one frequency become two owned notes |
| A07 | 2 | Patch | A | [Spectral features drive a device](analysis.md) | Calibrate units and smooth a mapped control | Level-match two different spectra and test response |
| A08 | 2 | Extend | A | [Editable slicing and beat analysis](analysis.md) | Retain candidate score, time, algorithm and manual edits | Re-analyze without losing a corrected downbeat or slice |
| A09 | 3 | Study | A | [Vocal pitch versus formant motion](analysis.md) | Compare source-filter and pitch-synchronous approaches | Hold vowel identity through a pitch sweep and leave fricatives unvoiced |
| D01 | 1 | Rechecked | F | [Compressor 5 s release becomes 208 ms at 48 kHz](effects.md) | Use stable time constants and adequate state precision | Measure one-e-fold time across four sample rates |
| D02 | 1 | Rechecked | F | [Noise gate 120 ms default collapses at high rates](effects.md) | Share the calibrated timing primitive | Test distance above floor independently of hold |
| D03 | 0 | Repair | A | [Integrated loudness depends on section order](effects.md) | Use two-stage programme gating for export | Match both reconstructed gate results within declared tolerance |
| D04 | 1 | Repair | A | [Meter understates a known intersample peak](effects.md) | Unify reference interpolation and document delay | Quarter-rate sinusoid plus independent phase sweep |
| D05 | 1 | Keep | A | [True-peak limiting improves the steady tone](effects.md) | Qualify the final signal after makeup and mix | Inspect final peaks after rate conversion and bypass |
| D06 | 1 | Patch | A | [De-ess or duck by external key](effects.md) | Filter the key and enable sidechain | Mute the key, then resume from a silent programme |
| D07 | 1 | Extend | A | [Shared calibrated detector and gain computer](effects.md) | Add RMS, peak, hold, hysteresis, domain and gain limits | Compare matched time constants at four rates with two-channel input |
| D08 | 2 | Extend | A | [Dynamic EQ per band](effects.md) | Use bounded detector-driven gain before changing filter topology | Isolated resonance moves one bell without excess gain elsewhere |
| D09 | 3 | Study | A | [Selective spectral masking](effects.md) | Prototype a dual-input STFT ratio mask | Suppress one of two nearby tones and null a unity mask |
| D10 | 1 | Keep | A | [True stereo convolution works at partition edges](effects.md) | Keep independent left and right impulse tests | Cross-channel ratios 2 and 4/3 at all four taps |
| D11 | 0 | Repair | A | [IR upload silently drops a late reflection](effects.md) | Expose retained length and crop policy | Frame 65536 cannot disappear behind unqualified success |
| D12 | 2 | Study | A | [Long IRs with bounded peak CPU](effects.md) | Stagger late tiers and share immutable spectra | Profile tier collisions and live IR replacement |
| D13 | 1 | Repair | A | [Small diffused room overshoots requested decay](effects.md) | Calibrate group delay or name the coupled mode | Fit all three matrices across size and diffusion |
| D14 | 2 | Patch | A | [Hybrid room, plate and pitched tails](effects.md) | Combine early IR, FDN and attenuated insert | Match first arrival and compare freeze, mute and mono sum |
| W01 | 1 | Keep | A | [World field and listener yaw](spatial.md) | Define axes and invert listener motion once | Five bearings at positive and negative yaw |
| W02 | 1 | Rechecked | F | [Front and rear binaural responses nearly cancel](spatial.md) | Enable independent horizontal and vertical coloration | Both pairs separate without breaking lateral symmetry |
| W03 | 1 | Extend | A | [Distance saturates at 50 m](spatial.md) | Schedule long flight time and outer attenuation separately | 80 m differs from 50 m without double delay |
| W04 | 1 | Extend | A | [5.1 speaker angles yield four feeds](spatial.md) | Label buses and define center and LFE explicitly | One impulse per negotiated channel at export |
| W05 | 2 | Study | A | [Measured binaural impulse responses](spatial.md) | Prepare licensed SOFA decoder offline | Compare held-out directions and moving human listeners |
| W06 | 3 | Study | A | [Higher-order sound fields](spatial.md) | Version the signal descriptor before expanding strides | Order 3 negotiates 16 planes or explicit fallback |
| W07 | 2 | Extend | A | [Many emitters, few rendered voices](spatial.md) | Virtualize playheads and share world-space room sends | Bound callbacks during promotions, door changes and teleportation |
| L01 | 2 | Keep | A | [Two editable matrix layers implement a nonlinear map](learning.md) | Retain the public JSON round-trip test | Evaluate absolute difference including exact ties |
| L02 | 2 | Patch | A | [Nearest prototype without a new backend](learning.md) | Compile a fixed affine discrimination and threshold | Compare all labelled synthetic decisions before and after reload |
| L03 | 2 | Patch | A | [Match a filter to a reference](learning.md) | Align, search using real renders, validate on held-out input | Compare aligned and four-frame shifted fits with equal budgets |
| L04 | 2 | Study | A | [Small-sample gesture classification](learning.md) | Split by performer and session before training | Beat simple prototypes on held-out sessions and reject unknowns |
| L05 | 3 | Study | A | [Differentiable parameter proposal](learning.md) | Verify every candidate with actual Manifold rendering | Reject proxy-only gains that vanish on real output |
| L06 | 3 | Study | A | [Streaming neural effects](learning.md) | Pick stateful kernels or bounded buffered inference deliberately | Include state reset, deadline miss and bypass recovery |
| B01 | 1 | Patch | A | [Wide pitch range through bipolar sample-and-hold](hardware.md) | Scale by one sixth then six around the hold | All 128 MIDI pitches survive the saved graph |
| B02 | 2 | Extend | A | [Drum sound survives pattern changes](hardware.md) | Define per-step, pattern and performance ownership | Change pattern while a fill plays, restore only requested values |
| B03 | 2 | Patch | A | [Scene fader leaves old echoes sounding](hardware.md) | Control send level and keep returns alive | Move to opposite scene with feedback ringing |
| B04 | 2 | Extend | A | [Independent pressure, pitch and retrigger](hardware.md) | Map gestures to voice-scoped intent | Three fingers hold, bend and retrigger independently |
| B05 | 2 | Extend | A | [Edits and splices generate clock events](hardware.md) | Emit sample-stamped boundary events with direction | Reverse across a splice at non-unit speed and check event count |
| G01 | 1 | Patch | F | [A two-threshold state at sample cadence](logic.md) | Feed track-and-hold with high state and an outside-band enable | 0 errors on 4,113 samples including adjacent reversals |
| G02 | 1 | Patch | F | [Exact half-level and merged trigger pulses](logic.md) | Normalize edges once and stretch only where required | Half-level fires consistently downstream and all six short pulses arrive |
| G03 | 2 | Patch | F | [Boolean gate combinations](logic.md) | Use min, max, subtraction and product on normalized states | Four truth rows survive project JSON and rendering |
| G04 | 2 | Patch | F | [Equal time on eight inputs](logic.md) | Subtract positive unit remainder before rounding selection | 8,192 visits per input in a 65,536-sample scan |
| G05 | 2 | Patch | F | [Remember a previous event](logic.md) | Capture on rise, copy on fall and publish the copy on the next rise | Three strikes expose initial zero and both previous values |
| G06 | 1 | Extend | F | [Count irregular events independently of block size](logic-panel.md) | Add a bounded step index and wrap pulse with reset priority | Dividing the same 16 triggers by two is invariant to all five render partitions |
| G07 | 0 | Rechecked | G | [Ten-minute ramp stalls before done](checkpoint-g.md) | Keep the wider accumulator and verify the completion event | One done at the declared boundary at all four rates |
| G08 | 1 | Rechecked | G | [Large slide divisor leaves pitch flat](checkpoint-g.md) | Widen internal state and name the curve law | Meet the requested residual on both channels and reverse without a step |
| G09 | 1 | Rechecked | H | [Free-running ramps lose fractional periods](checkpoint-g.md) | Keep the signed phase residual and test off-grid periods | Each of six periods produces the expected total frame count after 10,000 wraps |
| J01 | 1 | Repair | F | [Adding an overtone steps the running fundamental](organ.md) | Derive normalization from smoothed state | Crest edit under 0.005 first-sample deviation from steady control with settled gain preserved |
| J02 | 1 | Rechecked | G | [First chorus split drops a channel](checkpoint-g.md) | Preserve warm history on both sides | Zero-depth split across 16, 127 and 128 frames stays matched within 1e-6 |
| J03 | 1 | Extend | F | [Tonewheel and divider contacts share continuously running sources](organ.md) | Prepare a shared source map and bounded contact updates | Duplicate terminal adds 6.02 dB at equal gain then returns on release |
| J04 | 2 | Study | F | [Rotating cabinet and ensemble](organ.md) | Compare coupled moving taps with independent rotor inertia | Phase offsets, speed ramps and sidebands match declared geometry |
| V01 | 1 | Repair | F | [Vocoder restores stale energy after dry interval](vocoder.md) | Preserve history behind dry or define a reset policy | Two seconds of silent modulation agree on return across block splits |
| V02 | 1 | Extend | F | [Consonant feed can bypass level](vocoder.md) | Separate excitation path and post-blend gain | Zero explicit master gives silence including high-frequency feed |
| V03 | 2 | Study | F | [Band coverage depends on carrier and analysis](vocoder.md) | Measure side-by-side sweeps before widening filters | Resolve midpoint valleys separately from carrier spectral tilt |
| V04 | 0 | Repair | F | [Vocoder declares zero tail while ringing](vocoder.md) | Bound residuals with both inputs stopped | Retain at least the measured 16,710-frame offset for the narrow test |
| T01 | 0 | Repair | F | [LinkClock pulse count changes with host slices](sync.md) | Preserve interval crossings under phase updates | Eight beats, two bars across every tested partition and redundant event |
| T02 | 1 | Repair | F | [Clock authority and meter conversion](sync.md) | Keep fractional quantum and explicit source ownership | 7/8 bar is 84,000 frames at 48 kHz and 120 quarter notes per minute |
| T03 | 1 | Extend | F | [Late beat updates and clock drift](sync.md) | Carry capture timestamp and clock-rate estimate to presentation | Under one sample peak after acquisition with exact reference times and known rate |
| T04 | 1 | Extend | F | [MIDI transport and OSC bundle timing](sync.md) | Separate system timing from note stream and preserve bundle time | Clock, start, stop, continue and song position survive alongside note timing |
| T05 | 0 | Rechecked | G | [Typed CLAP zero-velocity attack treated as release](checkpoint-g.md) | Preserve the distinction from MIDI 1.0 | Native note ID 102 remains a zero attack while raw 0x90 velocity 0 releases |
