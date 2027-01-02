# Which modular functions recur?

The practical question is whether the next general control primitive should remember a **value**, count **events**, or impose a **speed**. These are easy to conflate. A slope in volts per second, an exponential approach, a fixed transition duration and an event count all produce moving values. They respond differently to a wider pitch interval or to a drummer changing tempo.

## Fixed comparison

Six environments were chosen to cover two patching instruments, two interactive programming environments and two compiled or opcode-based libraries. The unit is the environment, including its own documented objects. No third-party extensions. The review uses public references and source as indicated, with no execution of peer code. Manifold F is the test subject, excluded from the denominator. Product families and languages differ in scope. These are observations of documented affordances, not market prevalence.

* **Edge** stores an arbitrary incoming scalar on a trigger crossing and holds it even if the trigger stays high.
* **Track** passes changing values throughout an enabled interval and holds the last one when disabled.
* **Count** advances a persistent index, selected connection or repeating pulse cycle from external events. A regular oscillator by itself does not qualify.
* **Band** means a state gate with independent set and reset thresholds, retaining its previous state in between. Fixed pulse length does not count.
* **Lag** is a continuous smoothing operation with a time or pole setting. A documented lag with an unspecified transfer law is partial.
* **Speed** caps the change per time or per sample, separately from lag. A ramp with a fixed duration for every interval does not qualify.

**Y** has direct documentation for the behaviour. **P** needs conversion or has an important unverified detail. **?** means unestablished by the cited material, never a claim of impossibility. Cells refer to the corresponding lettered source note underneath. The pulse treatment for a counter is part of the comparison. Max Gen and Csound accept increments or nonzero triggers at their respective rates. Feed a one-sample or one-control-period event, as appropriate.

| Environment | Edge | Track | Count | Band | Lag | Speed |
|---|:---:|:---:|:---:|:---:|:---:|:---:|
| A · SuperCollider | Y | Y | Y | Y | Y | Y |
| B · Max, MSP and Gen | Y | Y | Y | Y | Y | Y |
| C · Faust standard libraries | Y | Y | Y | ? | Y | ? |
| D · Csound manual | P | Y | Y | ? | Y | ? |
| E · Bitwig Grid | P | ? | Y | ? | P | ? |
| F · VCV Free / Fundamental | Y | Y | Y | P | ? | Y |
| **Direct documentation out of six** | **4** | **5** | **6** | **2** | **4** | **3** |
| [Manifold at a1fb059](logic.md) | Y, bounded | Y, bounded | [Block-sensitive patch](logic.md) | Patch | Y, measured residual | ? |

If one demands a documented **internal** trigger transition detector in the counting primitive itself, the case is narrower. A, C and F demonstrate it in the cited path. B can accumulate on every sample, D responds to a nonzero control value and E's module list describes the task without spelling out an equality rule. Do not turn six observed uses of trigger counting into six identical implementations.

## Evidence by environment

**A · SuperCollider.** [Latch](https://doc.sccode.org/Classes/Latch.html) and [Gate](https://doc.sccode.org/Classes/Gate.html) split edge and transparency explicitly. [PulseCount](https://doc.sccode.org/Classes/PulseCount.html) emits a numerical count. [Stepper](https://doc.sccode.org/Classes/Stepper.html) adds a signed step, bounds and reset value. [Schmidt](https://doc.sccode.org/Classes/Schmidt.html) retains its state at equality with either boundary. [Lag](https://doc.sccode.org/Classes/Lag.html) expresses a settling time and [Slew](https://doc.sccode.org/Classes/Slew.html) caps change in units per second. The [implementation comparison](logic.md) links the loops in the 3.14.0 source, including the reset tie-break and smoothing coefficient. Use the coefficient for quantitative conversions.

**B · Max.** [MSP sah~](https://docs.cycling74.com/reference/sah~/) offers rising, falling, equality and phase-aware trigger alternatives, while [Gen latch](https://docs.cycling74.com/reference/gen_dsp_latch/) is transparent on nonzero control. The name latch is therefore a poor interchange identifier. [Gen counter](https://docs.cycling74.com/reference/gen_dsp_counter/) accepts an increment and supplies count, wrap and carry. [Max counter](https://docs.cycling74.com/reference/counter/) counts bang messages, different timing again. [MSP thresh~](https://docs.cycling74.com/reference/thresh~/) has inclusive high and strict low, the exact state convention used in [our two-threshold graph](logic-probe.mjs). [slide~](https://docs.cycling74.com/reference/slide~/) is a close mathematical match for the Manifold divisor. [deltaclip~](https://docs.cycling74.com/reference/deltaclip~/) bounds between-sample differences.

**C · Faust.** In [basics.lib](https://faustlibraries.grame.fr/libs/basics/), read the precise definitions of `ba.latch`, `ba.sAndH` and `ba.counter`. Latch samples a rising edge, sAndH uses the asserted state and counter increments on an edge. [signals.lib](https://faustlibraries.grame.fr/libs/signals/) documents `si.smooth` with either a direct pole or a time-constant helper. [hysteresis.lib](https://faustlibraries.grame.fr/libs/hysteresis/) models magnetization. That library name provides no evidence for the Band column.

**D · Csound.** [samphold](https://csound.com/docs/manual/samphold.html) follows while the gate is nonzero. Pair with [trigger](https://csound.com/docs/manual/trigger.html) at control rate for a sampled edge, hence P in Edge. [trigseq](https://csound.com/docs/manual/trigseq.html) advances a table pointer by a group of values on each nonzero control trigger. A sustained nonzero can advance repeatedly. [port](https://csound.com/docs/manual/port.html) specifies a half-time and a low-pass approach to a step. No equal rate assumption is made between control and audio paths.

**E · Bitwig.** [Grid module reference](https://www.bitwig.com/userguide/latest/grid_modules/) under Phase, Level and Logic. Ø Counter advances phase in discrete steps in response to triggers. Clock Divide emits every Nth pulse. Shift Register has up to eight serial samples. The list labels Sample / Hold a level sampler without specifying the equality and edge contract. Lag is listed without an equation. Both are graded conservatively. Do not count Slopes, a sequenced source, as a bound on an incoming signal.

**F · VCV.** See [Free Modules](https://vcvrack.com/Free) under Process, Gates, Compare and Sample & Hold Analog Shift Register. Process distinguishes two previous samples and provides both hold polarities. Its SLEW is calibrated in ms/V. Gates toggles on successive triggers, and [the switch source](https://github.com/VCVRack/Fundamental/blob/ce3326407eb49ba188509b07912d58772b22e284/src/SequentialSwitch.cpp#L69-L79) increments a wrapped index and uses distinct low and high trigger voltages internally. That fixed trigger conditioning is weaker evidence than user-adjustable thresholds for arbitrary levels. The Compare outputs alone do not establish hysteresis.

## How this changes the work order

1. **Build the edge counter first among new modular primitives.** The closest reusable control needs a step input, explicit reset precedence, a discrete address and a wrap pulse. At F the [clock](https://github.com/ShamanicArts/manifold/blob/a1fb05911a9045396d9eed15ac13f086281a6d28/crates/manifold-core/src/graph/execute.rs#L903-L920) accepts tempo and reset. The [Turing machine](https://github.com/ShamanicArts/manifold/blob/a1fb05911a9045396d9eed15ac13f086281a6d28/crates/manifold-pack-compose/src/turing_machine.rs#L338-L374) steps from beat position. Inspecting the [F catalog](https://github.com/ShamanicArts/manifold/blob/a1fb05911a9045396d9eed15ac13f086281a6d28/packages/manifold/catalog.generated.js) for non-parameter control inputs did not reveal an arbitrary trigger counter with those outputs. A scripted counter on the UI thread would fail the within-block requirement. See the [block-dependent feedback trace](logic.md).
2. **Leave separate edge and transparency modes discoverable.** Five of the six document transparent operation, but different names and polarities make name-matching unreliable. Test a high gate covering changing inputs 0.25, 0.5, 0.75, then drop it. Edge capture holds 0.25. Transparent capture should freeze 0.75. Include equality, initial state and negative gate tests in conversion fixtures.
3. **Expose the curve law with the time.** For a 100 ms knob at 48 kHz, matching the unrounded step error gives legacy divisors of about 6,925.44 for a half-time, 4,800.50 for one time constant, and 695.37 for a residual of one thousandth. These are analytical conversions using the [glide equation](logic.md), not measured peer renders. A speed-limited two-octave move should take twice the one-octave duration at the same speed. The three exponential conversions will instead give equal times to reach the same fraction.
4. **Use the threshold patch before adding a new kernel.** The [measured latch](logic.md) already handles equality and abrupt reversals. Add a compiled helper if the six-node expression makes routing expensive, or if a real instrument requires a refractory period and event reporting. The [legacy comparator](analysis.md) is useful on its own cadence and should remain compatible.
