# Patch logic, memory and long gestures

**A patchable first instrument.** Let a noisy control choose when to listen. Remember what it heard on the previous strike. On the next strike, choose one of eight values for the next gesture. Make the selector drift over a ten-minute set. The first three steps expose some surprisingly capable stock utilities. The last step exposes a failure even in the absence of any modulation. All measurements below are at [F](latest.md), before any subsequent core changes. No song or external sample is required.

[Newer checks](checkpoint-g.md) confirm corrections to the one-shot and slide cases below and a later fix for fractional cycles. See [six modular environments](logic-panel.md) for the peer comparison.

## Build a gate that stays still when the input chatters

Read [control arithmetic](https://github.com/ShamanicArts/manifold/blob/a1fb05911a9045396d9eed15ac13f086281a6d28/crates/manifold-core/src/control_math.rs#L57-L83), [sample and track modes](https://github.com/ShamanicArts/manifold/blob/a1fb05911a9045396d9eed15ac13f086281a6d28/crates/manifold-core/src/cv_utilities.rs#L109-L125), [per-frame thresholds](https://github.com/ShamanicArts/manifold/blob/a1fb05911a9045396d9eed15ac13f086281a6d28/crates/manifold-core/src/control_math.rs#L361-L382) and [graph dispatch](https://github.com/ShamanicArts/manifold/blob/a1fb05911a9045396d9eed15ac13f086281a6d28/crates/manifold-core/src/graph/execute.rs#L922-L948). The two-state trigger proposed in [analysis](analysis.md) can be built from these today. The version below opens at or above 0.6 and closes strictly below 0.4. Use the state ports. The rise ports alone would describe only the opening event, losing the value that should be remembered.

```text
                       ┌─ edgeDetector(threshold=.6).state ────┬─────► cv
input ─────────────────┤                                       │       sampleHold(mode=Track) ──► gate
                       └─ edgeDetector(threshold=.4).state ─┐  │           ▲
                                                           │  │           │
                                           1 minus ◄───────┘  │           │
                                              └────────────► max ──────► trigger
```

The compact form is `hi = (x >= .6)`, `lo = (x >= .4)`, `write = max(hi, 1-lo)`, `output = Track(hi, write)`. Two edge nodes, one constant CV, subtraction, maximum and one track-and-hold supply the state. Only write outside the dead band. Above it write 1, below it write 0. Within it leave the stored value alone. A direct jump across both boundaries can leave write continuously high. A rising-edge sampler cannot register that second value. A transparent latch can.

[The packaged test](logic-probe.mjs) creates each Device, saves to JSON, parses, then uses the public renderer with silent inputs. A DC witness at 1 with modulation depth 0.5 reads the control as twice the difference from one. No DC is played. The 17-sample preamble includes both equalities, chattering and full-width reversals. Then 4,096 deterministic levels in hundredths exercise the latch. Compare every frame to a reference retaining the previous state. Track had **0 errors in 4,113 samples**. Ordinary sample mode had **1,619**. This dense automation gives one-sample render slices due to [the renderer's splitting rule](https://github.com/ShamanicArts/manifold/blob/a1fb05911a9045396d9eed15ac13f086281a6d28/packages/manifold/headless.js#L889-L898). The separate phase and memory tests below also use longer processing spans.

| Input applied for one sample at frame 127 | Direct sample of 1 | Edge rise | Edge into sample | 10 ms ramp done |
|---|---|---|---|---|
| 0.499 | none | none | none | none |
| 0.500 | none | 127 | 127 | 606 |
| 0.501 | 127 | 127 | 127 | 606 |

The [ramp](https://github.com/ShamanicArts/manifold/blob/a1fb05911a9045396d9eed15ac13f086281a6d28/crates/manifold-core/src/control_math.rs#L460-L486) takes the inclusive 0.5 threshold from [high](https://github.com/ShamanicArts/manifold/blob/a1fb05911a9045396d9eed15ac13f086281a6d28/crates/manifold-core/src/control_math.rs#L9-L11). The hold uses a strict comparison. In a new patch, normalize a fractional input once and distribute its binary state or its edge, depending on the destination. Preserve legacy equality behaviour on existing Devices. Distinguish three policies a builder might mean by debounce.

* **Hysteresis** requires a second level to re-arm. [SuperCollider's Schmidt](https://github.com/supercollider/supercollider/blob/d263b8cc9905302bb6cfc26e8e68f22bb43092e9/server/plugins/TriggerUGens.cpp#L1119-L1134) uses strict inequalities in both directions. Matching threshold numbers alone would disagree at the high boundary.
* **Pulse extension** advertises a gate for a minimum time. At 48 kHz, feed strikes 23, 47, 123, 129, 254 and 382 into edge → rise → edge. At hold zero all six survive. At 1 ms, only 23, 123, 254 and 382 survive. The first detector reloads an active 48-frame countdown. A second detector sees a merged level. Rise and fall countdowns can also overlap. Put a pulse stretcher on the hardware output branch only if the rest of the patch needs all events.
* **Refractory time** rejects further arrivals for a duration measured from the accepted event. Decide whether rejected events extend it. A gate that stays high on repeated input is insufficient when the consumer must report each accepted onset. Keep the time of the next eligible sample in a bounded counter. Combine simultaneous events with a declared tie rule.

[VCV Rack voltage guidance](https://vcvrack.com/manual/VoltageStandards) motivates Schmitt thresholds for ringing sources and a 1 ms trigger for interoperability. It also describes a one-sample delay per patch cable and a reset guard. Manifold uses explicit node order within a DAG. Translating voltage numbers, delay or reset rules literally would change the patch. Export a normalized gate and convert level and width at the boundary.

## Route, remember and count

**Boolean logic.** Feed states 00, 01, 10 and 11. Verified outputs through Wasm were `0001` for min, `0111` for max, `0110` for max minus min, and `1110` for one minus product. These implement AND, OR, XOR and NAND on binary gates. A two-way constant selector gave `0101` on the second bit. On continuous CV, XOR becomes absolute difference. This makes a useful deviation detector. It is not parity for arbitrary continuous inputs. Add an edge at an explicit threshold if the consumer expects a bit.

**Scan eight values.** [The selector](https://github.com/ShamanicArts/manifold/blob/a1fb05911a9045396d9eed15ac13f086281a6d28/crates/manifold-core/src/control_math.rs#L197-L202) rounds its port and adds the stored index before clamping. Use index zero, and let p run from zero to just below one. Feeding 8p directly changes channel halfway through the intended first step and spends three times as long on the last input as on the first. Instead form `u = 8p`, `i = u - (u mod 1)` with multiplication, positive remainder and subtraction. Use i for the address. The first selection is zero-based although the port name is in-1. [Eight sources are available per frame](https://github.com/ShamanicArts/manifold/blob/a1fb05911a9045396d9eed15ac13f086281a6d28/crates/manifold-core/src/graph/execute.rs#L873-L900).

At 65,536 Hz, a one-second free-running ramp has an exactly representable step. The 65,536-point sweep is a numerical control for the ramp precision problem below. Input j emits j/8. Direct addressing yielded occupancies 4,096, then six lots of 8,192, then 12,288. **28,672 frames chose the wrong value** against equal-width bins. The remainder patch gave exactly 8,192 for every input with zero mismatches. At p equal to one the index clamps to the last channel. Wrap phase before the scan if a cyclic endpoint is desired. The more tempting minus-half adjustment has a tie at exact zero and a tiny epsilon biases near-boundary inputs. Test all bin boundaries, including equality.

**Remember one previous strike.** Sample a value at the rising edge. A second sample-and-hold on that same edge sees the newly published value in the same frame. Cascading them gives copies. Instead capture the first result in the second hold on the falling edge. Use a third hold at the next rising edge to keep the previous value stable between attacks. With inputs 0.25, 0.75, 0.5 at rises 13, 143 and 273 and falls 39 frames later, the three-hold graph reads 0, 0.25, 0.75 at the rises. The second hold alone changes on the falls. This needs full high and low intervals, binary triggers and bounded data. Pack pitch first as in [the pitch experiment](hardware.md). It cannot represent two events at the same instant. Check an expression source stays owned by its original note before trying the same trick on polyphonic pitch.

**Count irregular arrivals.** A tempting divide-by-two toggles a sampled value between 0 and 1. Feed `1 - cvFeedback(held)` back to the input of the triggered sampler. The [compiler](https://github.com/ShamanicArts/manifold/blob/a1fb05911a9045396d9eed15ac13f086281a6d28/crates/manifold-core/src/graph/compile.rs#L223-L230) explicitly exempts that edge from the ordering constraint, and the [executor](https://github.com/ShamanicArts/manifold/blob/a1fb05911a9045396d9eed15ac13f086281a6d28/crates/manifold-core/src/graph/execute.rs#L269-L292) reads a previous span. This is a different clock from an event register. The separate [feedback zone](https://github.com/ShamanicArts/manifold/blob/a1fb05911a9045396d9eed15ac13f086281a6d28/crates/manifold-core/src/feedback_zone.rs#L54-L65) has an internal audio recurrence, not a general control graph evaluator.

The probe uses a 1 ms free-run ramp at 64 kHz so that done repeats exactly every 64 samples. The control added at the final output is always zero. Scheduling that identical value at different intervals alters only the renderer's slice sizes. Read the holding register at every done pulse.

| Slice length in frames | 16 observed choices in order |
|---:|---|
| 128 | 1100110011001100 |
| 97 | 1100110011001100 |
| 64 | 1010101010101010 |
| 47 | 1010101010101010 |
| 1 | 1010101010101010 |

For this witness the one-block element is doing its job. It makes a poor substitute for last-event state. Keep block feedback available for values with that exact meaning. Existing [sequencers](composition.md) can divide their own regular grids. An external event might be a drum onset followed by a skipped stroke or a burst. Scheduling a slower independent tempo cannot count those.

### A counter small enough to earn its place

Compare four ways to specify the operation.

| Peer | What the source establishes | Useful distinction |
|---|---|---|
| [Doepfer A-160-2](https://www.doepfer.de/a1602.htm) and [jumper diagram](https://doepfer.de/a100_man/A160_2_jumper.pdf) | Gate and trigger behaviours, several sets of divisors and level or edge reset with polarity | Decide if a high reset inhibits future ticks, and if a divided output follows the width of the input |
| [Doepfer A-151](https://doepfer.de/a100_man/a151_anl.pdf) | A clock advances a switched connection. Reset provides a return to a known point | Selecting an address, switching a signal and smoothing a switch are separable |
| [VCV Fundamental Sequential Switch](https://github.com/VCVRack/Fundamental/blob/ce3326407eb49ba188509b07912d58772b22e284/src/SequentialSwitch.cpp#L69-L142) | Clock increments, reset then overwrites it, and switching can smooth the signal | Coincident reset wins. A CV address should stay discrete even when audio crossfades |
| [SuperCollider PulseDivider](https://github.com/supercollider/supercollider/blob/d263b8cc9905302bb6cfc26e8e68f22bb43092e9/server/plugins/TriggerUGens.cpp#L1138-L1173) and [audio Stepper](https://github.com/supercollider/supercollider/blob/d263b8cc9905302bb6cfc26e8e68f22bb43092e9/server/plugins/TriggerUGens.cpp#L1272-L1294) | A rising crossing increments a persistent count, divider can start partway through a count, Stepper gives reset priority and wraps signed steps | Provide an initialization value, step and interval. A pulse at wrap and a held index are different outputs |

A bounded event counter in an ordinary pack node could serve a probabilistic skip gate, alternating percussion articulation, clock division, cyclic modulation, ring of held values or trigger demultiplexer. Use a single writer for each voice. In this proposed minimum, length is a positive integer, initial index zero, step 1, and the input producer delivers distinct binary edges. Read old state, evaluate both edges, then publish once. Reset wins a tie, restores index zero and emits no wrap. Otherwise on a clock edge publish `(old + 1) mod length` and a one-sample wrap iff old was length−1. Copy the held index between events. A length change first reduces the stored index modulo the new length without inventing a wrap. Publish both the index and the wrap to avoid thresholding a ramp to recover an event. Scaling phase and thresholding are reusable outside the node.

For length three with clock edges at 1, 3, 7, 10, 12, 19, 31 and reset edges at 7 and 30, the values on those clocks must be 1, 2, 0, 1, 2, 0, 1. Only frame 19 wraps. Test with a high clock stretched across a boundary, variable block lengths, zero events before a transport seek, an edit while a note rings, and a count restored just before the wrap. Document whether a saved instrument stores the seed, count or both. For same-frame bursts use ordered time-stamped events and a declared overflow rule. CV alone has one scalar per frame. A short pulse can tell a patch something happened but cannot communicate multiplicity.

## When the long gesture stops

[The catalog](https://github.com/ShamanicArts/manifold/blob/a1fb05911a9045396d9eed15ac13f086281a6d28/packages/manifold/catalog.generated.js#L12271-L12312) offers 1 to 600,000 ms. [Ramp](https://github.com/ShamanicArts/manifold/blob/a1fb05911a9045396d9eed15ac13f086281a6d28/crates/manifold-core/src/control_math.rs#L393-L426) accumulates phase in binary32. Its [update](https://github.com/ShamanicArts/manifold/blob/a1fb05911a9045396d9eed15ac13f086281a6d28/crates/manifold-core/src/control_math.rs#L460-L486) emits the old position and sets done when the new position reaches the end. Done is therefore nominally one frame before the first held 1. This convention explains one frame. It cannot explain the following errors.

The [Rust test](logic-probe.rs) requests nine durations at four sample rates in the real core, with a trigger at frame zero and one-shot mode. For stalls it confirms an unchanged value and absence of done through 100 frames after the nominal duration. For completed ramps it checks the next sample is exactly one. The 1 s done frames are independently reproduced on the [packaged Wasm](logic-probe.mjs).

| Hz | 1 s done, frame | 10 s error, frames to held 1 | 60 s actual duration, seconds | 600 s outcome |
|---:|---:|---:|---:|---|
| 44,100 | 44,122 | +470 | 61.431 | 22,921,031 frames, about 520 s |
| 48,000 | 47,969 | −600 | 58.763 | 24,473,945 frames, about 510 s |
| 96,000 | 95,903 | +12,847 | 58.509 | Stalls at 0.5 from frame 24,473,945 |
| 192,000 | 192,324 | −15,085 | 72.945 | Stalls at 0.25 from frame 24,473,945 |

The step at 600 s and 96 kHz is approximately 1.7361 × 10⁻⁸. Immediately above 0.5 the distance between binary32 numbers is 2⁻²⁴. Half that gap is approximately 2.9802 × 10⁻⁸. The increment rounds away. With no other state change the same update repeats. At 192 kHz the step halves and the stall occurs one exponent earlier. At 48 kHz it can cross 0.5, but the effective increment there is now a full spacing rather than the requested increment. There is no safe global correction factor.

[SuperCollider Line](https://github.com/supercollider/supercollider/blob/d263b8cc9905302bb6cfc26e8e68f22bb43092e9/server/plugins/LFUGens.cpp#L87-L91) uses a counter and wider state. Check its [duration conversion](https://github.com/supercollider/supercollider/blob/d263b8cc9905302bb6cfc26e8e68f22bb43092e9/server/plugins/LFUGens.cpp#L1425-L1439) and [block accounting](https://github.com/supercollider/supercollider/blob/d263b8cc9905302bb6cfc26e8e68f22bb43092e9/server/plugins/LFUGens.cpp#L1362-L1386). A Manifold design could keep an integer frame count for constant-duration sweeps, quantize the requested duration once, and derive phase from elapsed frames. At 192 kHz even the longest allowed sweep fits in 115,200,000 frames. For tempo-following or modulation, carry residual phase in higher precision and specify whether a duration edit changes slope or restarts the ramp. Compute completion from the counter or internal phase. Near one the rounded public float can already read 1 before the internal endpoint. Never infer completion from exact equality of the published float.

Retain the existing done convention if compatibility matters. A one-shot of N integral frames then has value zero at the trigger, done at N−1, and held one at N. Test a new trigger at N−1 and N and explicitly choose priority. For loops, compare the total count of wraps to elapsed unrounded phase over many cycles to avoid accumulating per-cycle integer rounding errors. Replay each case with processing slices that divide N and with deliberately awkward primes. Time, done and phase should agree independently.

## Three different kinds of glide

[Slew audio and control share a kernel](https://github.com/ShamanicArts/manifold/blob/a1fb05911a9045396d9eed15ac13f086281a6d28/crates/manifold-core/src/graph/kernel.rs#L463-L465). At steady settings the [update](https://github.com/ShamanicArts/manifold/blob/a1fb05911a9045396d9eed15ac13f086281a6d28/crates/manifold-core/src/slew_limiter.rs#L56-L83) is `y += (x-y)/D`, with independent rise/fall divisors. An edit interpolates the divisor over the current slice. The [expanded range](https://github.com/ShamanicArts/manifold/blob/a1fb05911a9045396d9eed15ac13f086281a6d28/packages/manifold/catalog.generated.js#L13739-L13754) allows 96,000. At 48 kHz this is approximately a two-second **time constant**. It does not specify a two-second move. For D greater than one a step has remaining error `(1-1/D)^n` in exact arithmetic. The number of updates to get within 0.001 is `ceil(log(0.001) / log1p(-1/D))`. D equal to one jumps instantly.

| Divisor | Ideal updates to within 0.001 | First observed update | Final step level | Error on one octave, cents |
|---:|---:|---:|---:|---:|
| 16 | 108 | 108 | 0.9999995 | 0.00057 |
| 480 | 3,313 | 3,313 | 0.9999857 | 0.017 |
| 4,800 | 33,154 | 33,139 | 0.99985695 | 0.172 |
| 48,000 | 331,569 | never | 0.9985695 | 1.717 |
| 96,000 | 663,142 | never | 0.997139 | 3.433 |

Zeros step to one and a half-scale copy in independent channels. Run for at least twenty time constants and identify the last output change under constant drive. At F a repeated binary32 state remains there. The same input, state and divisor make this a fixed point. Left stays twice right exactly throughout. The pitch column assumes linear octave CV with a one-octave step starting at zero. Multiplying error by 1,200 would be inappropriate for a frequency in Hz. The legacy recurrence, UI units and accumulated precision are separate decisions.

* To preserve existing slide behaviour, test a wider accumulator and leave the divisor intact. Measure a change of direction, large positive offset and tiny interval near a high note. For new time controls choose a residual fraction r and seconds T, then `1/D = -expm1(log(r)/(Fs*T))`. [SuperCollider Lag](https://github.com/supercollider/supercollider/blob/d263b8cc9905302bb6cfc26e8e68f22bb43092e9/server/plugins/FilterUGens.cpp#L528-L545) illustrates the coefficient method, including block interpolation when the time changes.
* For a fixed speed, limit the increment to the signed interval from −fall/Fs to rise/Fs. [Slew](https://github.com/supercollider/supercollider/blob/d263b8cc9905302bb6cfc26e8e68f22bb43092e9/server/plugins/FilterUGens.cpp#L1769-L1780) is the relevant comparison. At one octave per second a fifth should take about 7/12 s in equal temperament. To give all intervals the same travel time use a triggered segment between start and target instead.
* For portamento test how a second note interacts with a gliding first note. Define whether it begins at the heard value, the previous destination or its own pitch. The [performance contract](performance.md) owns that choice. An accurate smoother cannot decide which note to follow.

## Reproduction

Run `node /absolute/path/to/logic-probe.mjs` with F as the current working directory. The JS probe uses built-in Node modules and the repository's packaged renderer. The Rust probe can also be installed as an example in a disposable `manifold-core` checkout with default features disabled. Use [the supplementary driver](lab.py) to prepare it and run the set. The raw output is in [the lab record](lab.json). The peer implementations above were read at the linked commits. No peer executable was benchmarked and no peer code is included.
