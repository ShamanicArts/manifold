# Circuit models, nonlinear filters and drive

**A filter can bring back sound after a second of complete silence.** In a native Manifold graph, switching a four-pole filter to SEM and back produced a peak of 0.498 from a silent input. Oversampled bypass also moved an impulse by up to 38 samples while continuing to report the same latency. These two failures matter even to an instrument that never adds another filter model.

The most valuable new capability here would be a bounded solver for nonlinear elements interacting with stored energy. A diode in an amplifier's feedback path changes how its capacitors charge. A speaker affects the electrical load seen by its amplifier. A magnetic medium can retain information about earlier excitation. Manifold already does good work on instantaneous shaping, oversampling, time-varying filters and linear cabinet colour. The next step is to decide which interactions require a model with memory and to establish how those states behave during performance.

## What ran

[Source baseline](https://github.com/ShamanicArts/manifold/tree/a4fb43f8a12717906d6989b78d689845373996e7) is v0.2.50. The participating crate sources matched this revision when tested. [The diagnostic](circuit-probe.rs) calls official FX factories with the native custom-node context, then independently compiles an `InputRaw → manifold/analog-filter → Output` graph with the FX registry. Graph tests are specifically identified. The final scalar circuit experiment is original reference mathematics, independent of the Manifold implementation. No commercial plug-in was benchmarked. Claims about other products come from their documentation or the linked implementation snapshots.

Run from this directory with the baseline crate sources available. The temporary Cargo project leaves workspace sources and manifests untouched. It uses local paths and a cached Cargo registry. This run used Rust 1.98.1 and serde_json 1.0.151. If using an empty cache, allow Cargo to resolve the project's usual dependencies first. For cross-machine comparisons retain the temporary lockfile and compiler details with the results.

```sh
(
set -eu
root=$(git rev-parse --show-toplevel)
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
mkdir "$work/src"
cat >"$work/Cargo.toml" <<END
[package]
name = "circuit-checks"
version = "0.1.0"
edition = "2024"
[dependencies]
manifold-core = { path = "$root/crates/manifold-core" }
manifold-node = { path = "$root/crates/manifold-node" }
manifold-pack-fx = { path = "$root/crates/manifold-pack-fx", default-features = false }
END
cp circuit-probe.rs "$work/src/main.rs"
cd "$work"
cargo run --release --offline
)
```

All measurements below used 48 kHz and at most 128 host frames per call. Numbers are from release-mode native Rust. Signals were identical on both channels and measurements use the left channel. The program checks successful configuration and finite outputs, then prints results. It leaves room for a corrected implementation to change the numbers. Neither Wasm execution nor host plug-in behaviour was measured. Output peak and RMS are in linear float units. Keep monitoring muted for stress tests.

## Four filter failures to test separately

### CKT-1 • Fixed latency versus the bypass fast path

An isolated impulse at host frame zero is enough. Prepare a fresh graph, set mix, reset processing to settle the targets, and locate the largest absolute output sample. This tests two settled states without confounding automation or smoothing.

| Factor | Reported frames | Peak at mix 0 | Peak at mix 0.0001 | Difference at 48 kHz |
|---|---:|---:|---:|---:|
| 1× | 0 | 0 | 0 | 0 |
| 2× | 29 | 0 | 29 | 0.604 ms |
| 4× | 36 | 0 | 36 | 0.750 ms |
| 8× | 38 | 0 | 38 | 0.792 ms |

**Measured in both the factory and the graph.** The [adapter](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-fx/src/pack/filters.rs#L134-L169) returns a direct copy whenever the mix has settled near zero. Its [latency query](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-fx/src/pack/filters.rs#L209-L217) always returns the oversampling delay. The [node contract](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-node/src/custom_node.rs#L956-L969) uses this value for host compensation and aligning internal branches. The discrepancy is deterministic. Summing that bypassed copy with an equal-gain parallel path delayed by 36 samples would put the first ideal cancellation at `48000 / (2 × 36) ≈ 667 Hz`. This is a prediction for that routing, independent of whether a particular host compensates it.

**Repair experiment.** At factors above one, run a unity round trip through the same oversampler when dry. This preserves history and the FIR response. A separate delayed copy could save CPU, but it would preserve only nominal delay. At 4× the factory test at mix 0.0001 returned a peak of 0.239810 for a 0.25 impulse. An ideal delayed copy returns 0.25. The difference illustrates why delay matching alone is insufficient for a seamless null. If using a cheap path, match its bandwidth, prime the incoming path and crossfade on a common timeline. Test mix descending through the bypass threshold and returning, including a pulse in the previous FIR tail. Require stable peak position, a verified phase response and no reappearance of stale history. Preserve a true zero-cost direct copy at 1×.

### CKT-2 • Align modulation at the point of interaction

[The adapter](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-fx/src/pack/filters.rs#L154-L201) inserts the main signal through a sequence of interpolation filters. It repeats each incoming FM sample two, four or eight times. The [signal interpolator](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-node/src/oversample.rs#L206-L222) uses history. The control pulse can therefore act on an earlier portion of the waveform than the nominally simultaneous input. Output delay compensation cannot fix the interaction after the fact.

**Factory test.** Send one 0.1 impulse at frame 16. Use the ladder at 1 kHz, zero resonance and bass compensation, FM depth 1. Subtract a reference with a connected all-zero FM input. Repeat with a single +1 FM sample at successive offsets 0 through 40 relative to the input, resetting each time. Record the peak absolute output difference over the complete block.

| Factor | Synchronous FM effect | Strongest offset in frames | Effect at that offset |
|---|---:|---:|---:|
| 1× | 0.060310714 | 0 | 0.0603107 |
| 2× | 0.000000063 | 14 | 0.0369268 |
| 4× | 0.000000000 | 18 | 0.0368023 |
| 8× | 0.000000000 | 19 | 0.0322065 |

Zeros are rounded. The maximum response offset includes the dynamics of the ladder. It is a useful witness for timing errors. Interpolation delay itself requires a separate measurement. Derive alignment from sample indices in [the 2×](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-node/src/oversample.rs#L319-L324), [4×](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-node/src/oversample.rs#L398-L405) and [8×](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-node/src/oversample.rs#L500-L505) paths. Account for alignment samples and decimation phase separately. An identical upsampling stage for an audio-rate FM port provides a straightforward reference. Stepped gates may instead need time-aligned held semantics. Give those two ports different interpolation contracts.

Also test the choice of interpolation domain. [The kernel](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-fx/src/analog_filter.rs#L375-L415) multiplies the input by four times depth, after clamping the signal to ±2, then exponentiates. With unit depth and a ±1 input, the two frequencies can be 1/16 and 16 times nominal before cutoff clamping. Interpolating the octave command through the midpoint yields nominal frequency. Averaging the endpoint frequencies yields 8.03125 times nominal. For control-depth automation, decide whether to interpolate the voltage, the mapped frequency or the prewarped coefficient. Record this in the node spec.

### CKT-3 • The inactive half of a four-pole state

**Both factory and graph.** Feed 0.5 for 2,048 frames through the ladder at 1 kHz and zero resonance. Switch to SEM, feed zero for 48,000 frames and switch back with zero input. The next block peaks at **0.4981585**. At 12,032 quiet frames the graph also peaks at 0.4981585. The direct factory reproduces the result using Sallen–Key as the intervening mode. A ladder left unchanged returns zero. The diode ladder as the intervening mode returns about 0.0000047.

The [four state entries per channel](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-fx/src/analog_filter.rs#L76-L96) are shared across topologies. [Ladder](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-fx/src/analog_filter.rs#L244-L255) and [diode](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-fx/src/analog_filter.rs#L297-L308) update all four. [Sallen–Key](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-fx/src/analog_filter.rs#L332-L344) and [SEM](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-fx/src/analog_filter.rs#L348-L372) update only the first two. Residual entries survive. [Silence detection](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-fx/src/analog_filter.rs#L180-L193) considers all four entries while state transfer checks sample rate alone. The active controls can therefore describe a silent two-pole filter while the stored state still contains a large output from the old four-pole filter. This also illustrates why silencing a meter is a weak criterion for safe state retirement.

Clear unused states on entry to a different recurrence at minimum. A more general implementation preallocates two short-lived engines, initializes the incoming topology consistently, then crossfades while the outgoing engine drains. Bound the total cost of repeated switches during an active fade. Define a last-target policy with no allocation or unbounded spawning. Reject state transfer between incompatible topologies even at equal sample rates unless a validated coordinate transform exists. Test all 16 ordered pairs, rapid A→B→A, one-channel excitation, panic, plan replacement, and state revisits after ten seconds. Require a resumed peak below `1e−6` for the measured ladder/SEM witness after silence and zero resonance. For self-oscillators the specification must explicitly decide which energy persists.

### CKT-4 • The reported tail can expire during sustained oscillation

**Factory.** Excite a fully wet 1 kHz filter with a single 0.1 impulse. All four variants return a [half-second tail bound](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-fx/src/pack/filters.rs#L243-L256), or 24,000 samples. At 0.75–1.00 seconds the output RMS was

| Topology | Resonance 0.8 | Resonance 1.05 |
|---|---:|---:|
| Ladder | 0 within precision | 0.23211679 |
| Diode ladder | 0.00000032 | 0.04708630 |
| Sallen–Key | 0.00000494 | 0.60076917 |
| SEM | 0 within precision | 0 within precision |

**Graph.** The ladder at resonance 1.05 reproduced 0.23211679 with `Some(24000)` still reported. [Graph execution](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-core/src/graph/execute.rs#L145-L173) checks output silence too. The graph continued rendering in this test. An external host or offline renderer using the advertised upper bound can stop earlier. A [custom tail of None](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-core/src/graph/compile.rs#L294-L342) affects graph scheduling as well as [tail accumulation](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-core/src/graph/compile.rs#L810-L837). Prototype a conservative infinite-tail declaration for any mode that can enter self-oscillation through automation. Profile large idle racks before adopting it. A finite alternative requires a defined release or explicit termination policy. Never truncate solely because the source stopped.


## Virtual analogue filters under modulation

[The filter catalog](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-fx/src/pack/filters.rs#L260-L278) already offers four topologies, audio-rate FM, drive, bass compensation, morph and wet mix. There is little value in a generic request to “add a ZDF ladder”. The question to ask is which unknowns are solved at the current sample, which ones are estimated from prior states, and where the saturation enters the feedback equation. These decisions affect the self-oscillation threshold and the response to a loud note after a quiet one.

| Implementation | Observation from the code | Discriminating test |
|---|---|---|
| [Four-pole transistor ladder](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-fx/src/analog_filter.rs#L195-L256) | Forms conductance estimates from stored states, reduces a cascade to gain plus history, predicts the input, revises its secant gain, then updates the four states. Morph mixes stage four and stage two while feedback retains stage four. | At fixed resonance, compare the build-up time and pitch of self-oscillation at both morph limits. Output roll-off may change while the internal pole loop stays intact. |
| [Diode ladder](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-fx/src/analog_filter.rs#L258-L309) | Eliminates the coupled linear stages backwards with state-dependent coefficients, computes feedback, applies an offset saturation to the solved input, then propagates forwards. No morph argument. | Repeat a bright, loud, bass-compensated sweep at morph 0 and 1. They should null. Hide or explain this inactive control. Compare against a numerical solution with saturation inside the scalar loop. |
| [Sallen–Key](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-fx/src/analog_filter.rs#L311-L345) | Predicts bandpass response from a linear denominator, saturates its feedback and then computes the lowpass and optional highpass mixture. | Measure asymmetric clipping, DC from rest, impulse decay and movement of the resonant peak as drive rises. Test the effect of evaluating the feedback relation again using the updated state. |
| [SEM](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-fx/src/analog_filter.rs#L347-L372) | Uses a state-variable formulation, saturating the bandpass value and morphing among lowpass, notch, highpass and bandpass taps. Resonance is limited internally to 0.995. | Compare 0.995 and 1.05 from rest. Test the notch null at low amplitude and residual under increasing drive. Crossing a morph boundary should retain the same integrators. |
| [Formant filter](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-fx/src/formant_filter.rs#L162-L184) | Interpolates vowel frequencies, applies a common pitch ratio and Q, estimates makeup gain and bounds level correction. | Compare fixed excitation against the analogue filters at matched loudness. A bank of moving peaks and automatic level correction serves a different purpose from modeling a resonant feedback network. |

[Surge's diode ladder](https://github.com/surge-synthesizer/sst-filters/blob/83ca02c12b21e66032d8e83a072a2f3258279ee8/include/sst/filters/DiodeLadder.h#L185-L217) exposes several stage taps, including 6 and 18 dB/octave, with different gains. The [coefficient construction](https://github.com/surge-synthesizer/sst-filters/blob/83ca02c12b21e66032d8e83a072a2f3258279ee8/include/sst/filters/DiodeLadder.h#L86-L118) is separate from its SIMD processing. The reusable idea here is to offer calibrated responses from internal taps the engine already evaluates. Do not equate nominal resonance settings across implementations. At a given small-signal gain, measure each output's actual cutoff, peak width and phase relative to the input. A single set of states with optional tap outputs also avoids drift from multiple separately modulated instances. Compare the cost of extra output buffers with the cost of redundant filters.

[u-he's Diva](https://u-he.com/products/diva/) and its [discussion of iterative filter design](https://www.u-he.com/downloads/UrsBlog/RePro_Filters_Unveiled.pdf) illustrate why a musician might pay extra CPU for a filter solution. In a scalar model let `u` be the feedback-summed input, `F` a saturator, `G` a frozen cascade gain, `S` a history term and `k` the feedback coefficient. One candidate equation is

```text
u + k × (G × F(u) + S) = x
```

Replacing `F(u)` by `u` in that equation and then applying `F` produces a zero-explicit-delay approximation. With strong drive, the resulting residual need not be small. To test the significance, compute the residual in double precision and divide its absolute value by a physically meaningful input scale. Compare one pass, a corrected pass and a high-accuracy bounded solve. Report residual percentiles by pitch and drive. Separate integration error from solver error using a second comparison at a higher sample rate. This is a proposed surrogate test for a frozen linear part. It cannot certify agreement with a particular hardware circuit.

### Stability needs its own test

The [existing hot-drive check](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-fx/src/analog_filter.rs#L649-L671) tests two topologies at a particular excitation, cutoff, FM rate, drive and resonance. Our additional factory sweep sends a 0.8-peak sine at 7001.953125 Hz, FM at `891 × 48000 / 8192` Hz, depth 0 or 1, cutoff 200, 3000, 10000 or 20000 Hz, resonance 1.05, drive 24 dB, and 1× processing. Over 8192 samples per condition all tested outputs were finite. Maximum absolute sample across those conditions was 7.1063 for ladder, 2.4164 for diode, **20.2254** for Sallen–Key and 16.0835 for SEM. The Sallen–Key maximum occurred at 10 kHz cutoff with modulation enabled. The driven input itself peaks near 12.68 before filtering. These levels justify testing gain staging and indicator ranges. The test cannot establish unbounded growth.

[McClellan, DAFx 2026](https://dafx26.mit.edu/assets/papers/DAFx26_paper_28.pdf) uses common quadratic Lyapunov functions to reason about time-varying analogue filter discretizations and discusses the same four broad families. A fixed-parameter pole sweep can miss amplification from switching between individually stable recurrences. For a linearized state transition `A(p)`, seek a common positive definite `P` for the admissible range, with `A(p)ᵀ P A(p) − P` negative definite under an appropriate strict margin. A finite grid checks candidate points only. Check state coordinates, continuous-to-discrete mapping, parameter bounds and nonlinear hypotheses before using any published guarantee. Self-oscillation modes need a separate bounded-energy criterion.

An implementable test alternates the cutoff every sample between a low value and a near-Nyquist value, then randomizes dwell lengths with a fixed seed. Compare FM via the audio port with target smoothing. Follow with zero input for ten seconds, measure state norms before any output limiter and verify recovery after panic. Repeat with a nested, slowed modulation trajectory and with multiple block partitions. Track the largest finite intermediate, non-finite count, denormal flushing and time to recover. At high resonance a bounded oscillation may be intentional. Growth without limit, a stuck non-finite state or a failure to reset should fail every mode.

## Antialiasing as a measured contract

[The shaping pack](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-fx/src/pack/mod.rs#L15-L51) defaults distortion, wave shaper and wavefolder to 2× oversampling. The analogue filter defaults to 1×. Explicit factors include 4× and 8×. Multiple stages address different alias mechanisms.

- [The seven curves](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-fx/src/adaa.rs#L31-L122) include asymmetric “tube” and “diode” options defined by different saturation ceilings. [Integration](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-fx/src/adaa.rs#L124-L151) uses an algebraic simplification, short-step quadrature or a cached antiderivative difference depending on curve and input spacing. The [fold path](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-fx/src/adaa.rs#L267-L300) integrates two neighbouring ramps, and [curve selection](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-fx/src/adaa.rs#L336-L353) invalidates cached integrals on a change.
- [WaveShaper](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-fx/src/waveshaper.rs#L120-L193) places a one-pole filter before and after the shaper, subtracts the biased curve's rest level and blocks DC. Frequencies at or below 20 Hz disable these filters. With an automated pre-filter rising from off, watch for a sudden coefficient change from zero to nearly unity and stale state. Test a sustained low-amplitude tone as the filter crosses this threshold in both directions.
- [Wavefolder](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-fx/src/wavefolder.rs#L441-L448) dispatches one topology to a [two-stage aligned fold](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-fx/src/wavefolder.rs#L305-L314) and others to [one to eight midpoint evaluations](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-fx/src/wavefolder.rs#L211-L234). [The static preview](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-fx/src/wavefolder.rs#L157-L170) explicitly omits history and filtering. Preserve this honest distinction for circuit previews.
- [Distortion](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-fx/src/distortion.rs#L101-L120) blocks input DC, applies the asymmetric curve, blends, scales and limits the combined result. At mix zero the final soft ceiling remains. A factory test at 1× with output gain one returned 0.250000, 0.938530 and 0.966667 for isolated samples of 0.25, 0.95 and 1.0. A dry mix can intentionally retain a safety ceiling. Provide a separate latency-preserving bypass where identity is required.

### A single alias bin tells the wrong story

**Factory test.** Drive `manifold/wave-shaper` hard clip at 18 dB, output 0 dB, wet mix one, no pre/post tone filters. The coherent sine has amplitude 0.8 and frequency `1195 × 48000 / 8192` Hz. Render two periods of the entire 8192-sample test sequence. Analyze only the second with direct sine/cosine projections. The fundamental amplitude can exceed one for a waveform bounded in the sample domain. All other columns are dB relative to that fundamental.

| Factor | Fundamental | H3 in band | Folded H5 | Folded H7 | Folded H11 | Folded H13 | Folded H25 |
|---|---:|---:|---:|---:|---:|---:|---:|
| 1× | 1.22188 | −12.65 | −25.30 | −40.87 | −38.65 | −56.90 | −65.48 |
| 2× | 1.25695 | −10.82 | −132.77 | −132.17 | **−38.95** | −59.08 | −63.41 |
| 4× | 1.26528 | −10.35 | −131.16 | −132.17 | −126.75 | −129.07 | **−63.05** |
| 8× | 1.26731 | −10.23 | −130.88 | −131.81 | −127.10 | −130.30 | −145.10 |

The fifth harmonic is around 35.01 kHz and can be rejected by the downsampler at 2×. The eleventh is about 77.02 kHz. At 96 kHz internal rate it folds near 18.98 kHz **before** the downsampler. At 192 kHz the 25th harmonic near 175.05 kHz can do the same around 16.95 kHz. Bins are labelled by their expected folded order. A projection measures everything in that bin, including collisions with higher orders and roundoff. Values near −130 dBc are numerical observations of this fixture only.

A release test should integrate energy across all non-target bins, compare against a converged high-rate render and penalize loss in intended harmonics. Include two non-harmonically related tones to expose intermodulation. Vary drive through the clipping threshold, sweep pitch from the bass range to 15 kHz, and repeat with biased clipping. Separate deterministic products, modulator sidebands, loop oscillation and transients. Evaluate the quality/cost tradeoff at a fixed loudness and include the worst modulation case, since the folder work per sample depends on slope.

### Why history matters even below clipping

For an identity transfer `f(x)=x` the mean over the segment from the previous to the current input is `(x[n−1]+x[n])/2`. The low-frequency delay of that operation is half a sample. The current [pre-emphasis recurrence](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-fx/src/adaa.rs#L153-L172) has transfer `1.3 / (1 + 0.3 z⁻¹)`. Combining the two gives a low-frequency group delay near `0.5 − 0.3/1.3 = 0.2692` internal samples, excluding DC blocking, tone and the oversampler. This is a local small-signal calculation. The shaping node's reported integer FIR latency can still be correct. Test phase of a quiet sinusoid in a parallel path separately from impulse timing. In a feedback loop a fractional shift can change tuning and damping.

The following research targets lead to different experiments.

| Primary work | Specific question for Manifold |
|---|---|
| [Continuous-time convolution, DAFx 2016](https://dafx.de/paper-archive/2016/dafxpapers/20-DAFx-16_paper_41-PN.pdf) | Does the numerical straight-line average agree with high-precision quadrature over both a corner and a nearly constant segment? |
| [Stateful antiderivative antialiasing, 2019](https://www.dafx.de/paper-archive/2019/DAFx2019_paper_4.pdf) and [wave digital formulation, 2020](https://re.public.polimi.it/handle/11311/1156987) | Can one nonlinear element in a reactive circuit be antialiased while preserving the intended state equation? Test a one-element case before attempting grouped elements. |
| [Arbitrary-order IIR antialiasing, 2021](https://www.dafx.de/paper-archive/details/85iuBri_h9LD-5i19PmqPQ) | How much alias energy can a different averaging kernel remove at matched useful bandwidth and acceptable phase error? |
| [Piecewise polynomial waveshapers, 2023](https://www.dafx.de/paper-archive/2023/DAFx23_paper_61.pdf) | Can an editor compile integrated segments once, retaining value and primitive continuity at every join? Compare rounded versus sharp knees. |
| [Lookup integration, 2025](https://dafx.de/paper-archive/2025/DAFx25_paper_30.pdf) | For a measured curve, how large must a prepared table be to bound interpolation and cancellation errors? Include the nonuniform knees in the test grid. |
| [PolyADAA, 2026](https://dafx26.mit.edu/assets/papers/DAFx26_paper_47.pdf) | Does higher-order interpolation of the input and polynomial approximation of the nonlinearity improve rejection enough to reduce oversampling? Check overshoot, transient latency and precision near the approximation boundary. |

For an initial editable piecewise-linear curve, sort unique breakpoints during preparation, specify saturation or continuation outside the domain and reject unbounded extrapolation. For a segment starting at `x₀` with value `y₀` and slope `m`, accumulate a continuous primitive `F(x₀+t)=F(x₀)+y₀t+mt²/2`. Store successive integration constants for higher orders. On crossing a corner, compare a divided difference to independently split segment areas. When both inputs are very close, a midpoint avoids cancellation only if it stays on the same smooth segment. Explicitly test pairs straddling a breakpoint by a few floating-point units, exact equality, slope reversal and a huge step traversing every breakpoint. Validate the rendering at 1× first. Oversampling can hide a bad primitive.


## A diode stage with real electrical state

The current [diode and tube curves](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-fx/src/adaa.rs#L43-L84) can be useful sonic approximations. Their shapes alone cannot describe a changing load, leakage, charge recovery or interaction with an amplifier. [Physically informed pedal models](https://dafx.de/paper-archive/details/mIq7vlQKu6pUlF467vvhgw) and [numerical treatment of the diode limiter](https://www.dafx.de/paper-archive/details.php?id=pjj7lul37xFyy74-VjhoYw) motivate the smallest informative extension. Couple one storage element directly to the clipping law.

### An independent executable reference

The `solver_comparison` experiment in [the probe](circuit-probe.rs) drives a 4.7 kΩ series resistor into a 4.7 nF capacitor and a symmetric pair of opposed diodes, all shunt elements sharing voltage `v`. Choose an illustrative saturation current of 2 nA per diode, effective thermal scale 45 mV, source peak 4 V, and zero initial capacitor voltage. Those are test choices. No commercial component fit is implied.

Let `g = 1/R`, `h = C × sampleRate`, `d = g+h`, `s = 2Is`, `q = g x[n] + h v[n−1]` and `T` denote the effective thermal scale in volts. Backward Euler yields a scalar current residual

```text
r(v)  = d v + s sinh(v/T) − q
r′(v) = d + (s/T) cosh(v/T)
```

The derivative is strictly positive. The unique root shares the sign of `q`. Both linear and nonlinear currents have that same sign at the root. Each current's magnitude is bounded by `abs(q)`. Thus the magnitude of the solution is at most

```text
min(abs(q)/d, T asinh(abs(q)/s))
```

This bound is a practical initialization strategy. The first tested method starts with the exact previous voltage clipped to the interval between zero and the linear-only limit. The second starts at the signed outer endpoint of the tighter interval above. Both use Newton steps inside the maintained bracket, midpoint fallback for a step leaving it, and early exit at an absolute current residual below 10⁻¹⁴ A. A separate 56-step bisection supplies a reference for each sample. Feeding the same reference state into each solve isolates **local** solver error.

| Sinusoid | Initialization | Maximum error after one step | After four | After sixteen | Four-step errors above 10 µV out of 8192 |
|---|---|---:|---:|---:|---:|
| 181.64 Hz | Previous, linear bracket | 12.47 mV | 0.124 nV | 0.023 nV | 0 |
| 181.64 Hz | Tighter endpoint | 41.50 mV | 7.33 µV | 0.023 nV | 0 |
| 7001.95 Hz | Previous, linear bracket | 1.323 V | 1.188 V | 0.648 V | 3708 |
| 7001.95 Hz | Tighter endpoint | 41.47 mV | 7.32 µV | 0.021 nV | 0 |

This shows a genuine tradeoff. Previous-state initialization can be excellent at low frequency. During a large step across zero the starting voltage can clamp to zero, allowing the first correction deep into the exponential region. There the Newton decrement approaches one thermal scale per iteration. Doubling the iteration limit can leave a large error. The bound costs an inverse hyperbolic sine and helped substantially at high frequency. A hybrid can first test the old state's residual and use the analytic endpoint only when needed.

This experiment solves the discretized equation. It says nothing by itself about discretization error, accumulated bias or resemblance to hardware. For a prototype, close the loop on each candidate's own state. Compare against a refined continuous-time reference at successive rates until the comparison converges. Backward Euler is deliberately dissipative. Compare a trapezoidal step under the same input reconstruction. Report gain, phase, odd and even products, peak residual, solver effort distribution and number of fallback samples. For the positive derivative above the mean value theorem gives `voltage error ≤ abs(r)/d`. This provides a cheap conservative stopping test in physical units.

Production guards should bound source volts, thermal scale, resistance and capacitance before evaluation. The simple `sinh` calls in the diagnostic assume its chosen finite domain. Implement a stable high-argument form for expanded ranges. Limit iteration count, retain a valid bracket and define a conservative last-resort update. Never publish an invalid capacitor state. Measure recovery after extreme gain automation and interrupted graph swaps. A diagnostic counter can report fallback incidence outside the callback. It cannot repair a model that regularly exceeds its convergence budget.

### Choosing a circuit representation

| Circuit feature | Candidate implementation | Reason to choose it and limit to test |
|---|---|---|
| Biased static transfer from an authorized measurement | Prepared piecewise-polynomial curve with antiderivatives | Cheap to sweep. Check if a second amplitude trajectory yields the same transfer after linear filtering. A clear dependence on history argues for a dynamic model. |
| One diode pair loading an RC section | Scalar implicit solve above, or a one-port wave digital element | Gives a numerical reference and a physical cost boundary. Repeat with different source impedances and diode mismatch. |
| Fixed linear network with a small nonlinear cluster | Reduce the linear part off-thread and solve only the nonlinear ports per sample | Cost depends on coupled unknowns. Check Jacobian conditioning near cutoff and supply limits. |
| Interacting multi-terminal device | Multi-port model with explicit current directions and a bounded coupled solve | Retains loading between terminals. Independent scalar clippers lose that interaction. Test reverse and cutoff regions as well as nominal gain. |
| Complete overdrive with several user controls | Precompiled fixed topology with a small number of replaceable components | A useful pedal can ship without a general schematic editor. Test all parameter extremes and automation while keeping state coordinates meaningful. |

In a simple resistive-port wave digital convention, `a=v+Ri` and `b=v−Ri`, with positive reference resistance `R` and current into the element. Then `v=(a+b)/2` and power is `(a²−b²)/(4R)`. A passive memoryless one-port consumes nonnegative power. The reflected magnitude cannot exceed the incident magnitude in this convention. For a monotone resistor law `i=f(v)` the local reflection slope is `(1−Rf′)/(1+Rf′)`. Check this bound over all prepared lookup segments. Reactive elements can release previously stored energy, so a per-sample amplitude test alone does not certify the full network.

A trapezoidal capacitor can use `Rport = 1/(2 Fs C)` and an inductor `Rport = 2 Fs L`. A change in sample rate or component value changes the mapping from waves to physical volts and amps. Preserve chosen physical state upon reconfiguration and recompute the port data, including all dependent adaptors. For a time-varying capacitance, explicitly choose what happens to charge and work done by the control. Arbitrary coefficient smoothing can inject energy. An active op-amp also draws energy from a supply. Keep its stability and rail tests distinct from the passive one-port tests.

### Implementations to inspect before adding a pedal pack

- [BYOD's overdrive](https://github.com/Chowdhury-DSP/BYOD) uses [smoothed component changes and incident/reflected processing](https://github.com/Chowdhury-DSP/BYOD/blob/1cf22b6ac802b9dc33cfc9f8dd6af5b3c3e40bc9/src/processors/drive/tube_screamer/TubeScreamerWDF.h#L21-L66). [Its circuit](https://github.com/Chowdhury-DSP/BYOD/blob/1cf22b6ac802b9dc33cfc9f8dd6af5b3c3e40bc9/src/processors/drive/tube_screamer/TubeScreamerWDF.h#L75-L116) includes an op-amp scattering junction and a capacitor in parallel with the gain resistor network. This is a concrete example of a gain control that also changes the frequency response. Exercise component automation without allocating a new network per sample.
- [The chowdsp_wdf diode pair](https://github.com/Chowdhury-DSP/chowdsp_wdf/blob/1df5843aef2c8ba85ef2f8022bdc463c0cb0f1f1/include/chowdsp_wdf/wdft/wdft_nonlinearities.h#L16-L101) provides multiple approximation choices for the reflected-wave equation. Compare each candidate against a slow monotone solver on the same physical model. Audit the response around zero, the largest argument, temperature changes and polarity symmetry. A special-function approximation with tiny relative error can still be inaccurate after subtraction of nearly equal terms.
- [Grouped nonlinearities in wave digital filters](https://www.dafx.de/paper-archive/2016/dafxpapers/39-DAFx-16_paper_14-PN.pdf) and [a vector treatment of a transistor](https://www.dafx.de/paper-archive/details/VK0R8_uEvY1PPzpgRKScgA) illustrate when a scalar root ceases to describe the problem. A feedback transistor network may need simultaneous constraints. Count coupled unknowns, record residual norms and verify the terminal current balance independently.
- [Giampiccolo et al., DAFx 2026](https://dafx26.mit.edu/assets/papers/DAFx26_paper_24.pdf) show that a particular asymmetric clipping network can be grouped into one equivalent characteristic and approximated by a canonical piecewise-linear law. This is a promising reduction when the electrical topology justifies it. Preserve the original multi-terminal reference for controls that invalidate the reduction.
- [Cytomic's The Scream](https://cytomic.com/product/scream/) documents input/output transistor buffers, modeled op-amps and configurable clipping diodes. A peer-level user task is to move the clipping knee and alter the loading while preserving control over gain. It does not require copying circuit values, branding, presets or the product's interface.

## The minimum credible amp and cabinet experiment

A reusable instrument chain should preserve the distinction between the guitar source, preamp gain, tone stack, power stage, load and microphone. Build an original reference chain in stages and measure the audible consequence of each interaction before committing to extra nonlinear solvers.

1. **Source loading.** Use an ideal voltage source followed by winding resistance and inductance, cable capacitance, volume control and the next stage's input impedance. Compare fixed high impedance against a low-input-impedance fuzz model. The same recorded DI cannot recover every pickup configuration. Offer a direct buffered source mode to avoid double-counting pickup colour. Sweep cable capacitance and check for the predicted shift of the resonance.
2. **Clipping topology.** Put the nonlinear pair after a gain stage, then move it into the feedback branch of an amplifier. Match output peak and low-level gain. Measure the change in closed-loop bandwidth and intermodulation on loud attacks. Set unequal diode parameters and reverse the pair. Even-order asymmetry should track orientation. [An alternative CMOS circuit study](https://www.dafx.de/paper-archive/2020/proceedings/papers/DAFx2020_paper_21.pdf) motivates a separate inverter model when level-dependent bias and loading are required.
3. **Triode and coupling.** Start with an authorized or analytically defined static plate-current surface versus grid-to-cathode and plate-to-cathode voltage. Solve the load line and add cathode bypass, coupling capacitance and grid conduction one at a time. A loud burst followed by a low-level reference tone tests bias shift and recovery. Reverse burst polarity. The [tube power amplifier study](https://www.dafx.de/paper-archive/2010/DAFx10/CohenHelie_DAFx10_P45.pdf) considers grid current, parasitic capacitances and transformer behaviour. A static asymmetric curve alone has no grid capacitor to retain this history.
4. **Tone stack.** [A symbolic tone-stack discretization](https://www.dafx.de/paper-archive/details/bbvGpyU59H2nHvV3Iamezg) demonstrates a useful intermediate target. Derive a passive three-control network from an original schematic, keeping source and load impedances explicit. Evaluate all 27 combinations of minimum, midpoint and maximum controls plus randomized interior points. Compare insertion loss, phase, notch locations and partial derivatives with respect to each control. A post-EQ fitted at noon can match that one response while missing interactions at other positions. Test rapid automation for coefficient interpolation artefacts.
5. **Power stage.** Separate preamp gain and master level. Add a supply state driven by estimated current draw with a positive minimum rail. For a first reduced model use an RC recovery and test a loud burst followed by identical quiet probes at progressively longer intervals. Measure recovery time and modulation sidebands. A shared stereo supply can cause deliberate cross-channel interaction. Make the choice explicit. [Line 6's amp controls](https://manuals.line6.com/helix-stadium-native/v1.3/amp-and-preamp-blocks) provide a behavioural comparison for bias, master and power-stage controls. They are no evidence for a particular hidden solver.
6. **Load and cabinet.** [Manifold's built-in cabinet response](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-fx/src/convolver.rs#L385-L399) synthesizes decaying components at 125, 430, 1850 and 3550 Hz, short noise and a direct term. This is an immediate baseline for cabinet colour. A fixed impulse cannot send current back to a finite-output-impedance power stage. Model a voice-coil resistance and inductance in series with a motional load, or fit a passive rational driving-point impedance to an authorized measurement. Check its real part and energy behaviour before feeding it into the power stage. Keep the acoustic pickup and microphone response separate.
7. **Dynamic speaker.** [A guitar loudspeaker cabinet study](https://dafx.de/paper-archive/2008/papers/dafx08_17.pdf) investigates nonlinear loudspeaker behaviour. [Celestion](https://www.celestionplus.com/dsr-overview/) documents a nonlinear alternative to a static speaker response. Compare a small-signal IR, a level-dependent residual and a coupled load. An isolated speaker test renders `x` and `2x` from reset. The difference `y(2x)−2y(x)` should vanish for a linear response up to numerical error. Distinguish electrical loading by measuring amplifier output directly with the acoustic path muted. Moving a microphone should leave the simulated plate current unchanged.

For a reduced-cost prototype, use one oversampled region for interacting gain stages, keep the passive tone network at that rate when its phase affects feedback, and perform the acoustic response at host rate. Compare with independently oversampled stages. Intermediate low-pass filtering changes which out-of-band products are available to mix down later. Two stage arrangements with equal reported delay can sound different for that reason. Test with a quiet two-tone signal, a loud two-tone signal, a short bandlimited pulse and an authorized dry performance. Normalize listening trials after capture. Preserve the original engineering levels in the measurements.


## Tape has three different kinds of memory

Manifold's [tape deck](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-tape/src/tape_deck.rs#L1-L18) provides shared recording storage and playback behaviour. [Velocity smoothing, scrub and wow](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-tape/src/tape_deck.rs#L577-L614) affect transport. The [custom saturator example](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/examples/custom-tape-saturator/src/lib.rs#L175-L204) smooths drive and mix, applies a shifted hyperbolic tangent, then DC and warmth filters. These are useful existing ingredients. Audio stored on a reel, a moving transport, and magnetic remanence are independent state variables. I found no magnetic hysteresis equation in these two paths.

There is also a small transport question worth testing before adding more controls. The wow phase increment is scaled by the host rate. The normal acceleration coefficient of 0.0045 is per sample. During a constant-target start from zero, the time constant `−1 / (Fs log(1−0.0045))` is approximately 4.62 ms at 48 kHz and 2.31 ms at 96 kHz before other conditions. A slower deceleration coefficient of 0.0022 also scales with sample rate. If the control is intended to represent inertia in seconds, compare measured velocity traces at several rates and convert the coefficient from a declared reference rate. Check previously saved performance gestures before changing it.

[Chowdhury's tape paper](https://dafx.de/paper-archive/2019/DAFx2019_paper_3.pdf) models magnetic behaviour using a Jiles–Atherton formulation and considers physical record and playback parameters. The [CHOW Tape processor](https://github.com/jatinchowdhury18/AnalogTapeModel/blob/604372e4ffd9690c3e283362e4598cb43edbb475/Plugin/Source/Processors/Hysteresis/HysteresisProcessor.cpp#L193-L230) explicitly treats oversampling, solver selection and preconditioning. Its [dispatch](https://github.com/jatinchowdhury18/AnalogTapeModel/blob/604372e4ffd9690c3e283362e4598cb43edbb475/Plugin/Source/Processors/Hysteresis/HysteresisProcessor.cpp#L270-L305) includes Runge–Kutta and iterative solver variants as well as a state transition network. This is a useful reminder that the differential model, its numerical method and the surrounding signal chain can be varied independently.

### A staged implementation with falsifiable controls

1. **Transport only.** Render a steady pilot tone, measure instantaneous frequency and its sidebands, and compare shared versus independent wow across channels. Independent noise can add width, while independent speed modulation alters stereo phase. Define the relationship deliberately. Measure start, stop and reversal without numerical singularities near zero velocity.
2. **Linear record/playback response.** With magnetic saturation disabled, make the conversion between spatial wavelength and temporal frequency explicit. At speed `v`, a sinusoid at frequency `f` has wavelength `v/f`. In an ideal rectangular gap model of width `w`, averaging gives a sinc response with first null at `f=v/w` for positive speed. Double the speed while recording and playing at the same new speed. The predicted gap null doubles. Playing an already-recorded reel at another speed also changes pitch, which is a different experiment. Specify how spacing loss, head response and playback equalization change when the speed crosses zero.
3. **Magnetic memory.** Test the magnetization state directly under a slow symmetrical triangle field and nested minor loops. Compare magnetization at zero field after positive versus negative saturation. Measure remanence, field at zero crossing, return-point error and cycle area with consistent sign conventions. Repeat across a decade of field sweep rates with other filters removed. A slow linear filter also makes input/output loops through phase lag. A loop on a phase-shifted audio plot alone cannot establish magnetic hysteresis.
4. **Bias and solver.** If modeling a high-frequency AC bias explicitly, include its frequency in the internal bandwidth budget. A hypothetical 100 kHz bias already exceeds Nyquist at 4×48 kHz and produces nonlinear sidebands even at 8×. Compare an explicit high-rate reference with an averaged effective model. A DC offset on a static transfer is a different operation. Near zero effective field, replace cancellation-prone special functions with a verified local series where appropriate. Clamp model parameters to the validated region, guard direction changes, bound all internal states and test silence immediately after a large pulse.
5. **Recording semantics.** Choose whether the recorded resource contains the driven recording, an abstract magnetization field or clean PCM. If it already includes magnetic drive, playing the reel normally should not reprint it through the recording model. Overdubbing should explicitly choose the generation, erase model and cumulative loss. For a first experiment keep the processing as separate record and playback nodes around the existing deck. This avoids changing portable reel storage.

A compact control experiment uses independent left and right signals, identical pilot tones, and alternating hot and quiet segments. Disable wow, noise, dropout and automatic makeup while comparing magnetic solvers. Reintroduce each separately. Keep seeds and ramp start positions deterministic. Compare a fixed-speed playback loop across graph edits and rate changes. A true transport seek may need a controlled state reset or pre-roll. Restoring magnetization blindly after a different reel is loaded can print a previous performance into the new one.

## Integration and cost gates

| Workload | Scale at 48 kHz | Required evidence |
|---|---:|---|
| Sixteen stereo voices, one filter each, 4× | 6.144 million channel updates/s | Maximum and high-percentile callback cost for simultaneous resonance sweeps. Include a topology change in every voice and the possible doubled cost of short overlap. |
| One stereo diode pair, 4×, four Newton steps | Up to 1.536 million iterations/s | Count residual, derivative, bracket and fallback work. Record transcendentals separately. The tighter initializer in the diagnostic also evaluates an inverse hyperbolic function. |
| One stereo magnetic model, 8×, four derivative stages | 3.072 million derivative evaluations/s | Include interpolation, history copying, smoothing, DC handling and filters. A derivative evaluation may involve several nonlinear functions. |
| Stereo adaptive folder, 8×, eight quadrature points | Up to 6.144 million raw fold evaluations/s | Compare a quiet low note with near-Nyquist high drive. Measure the maximum work when the adaptive path saturates. |

These rates count operations. Throughput still needs measurement. At 48 kHz a 64-frame buffer has 1.333 ms for the whole graph. At 96 kHz it has 0.667 ms. Record native and Wasm results separately with hardware, build flags, block sizes, warm-up policy, simultaneous active voices and transition frequency. Compare the fraction of the full deadline used by the entire representative patch. A standalone microbenchmark can miss cache pressure, synchronization and voice allocation costs.

**First implementation decisions**

1. Fix the latency, side-input timing, state reuse and tail declaration witnesses independently. Use graph tests before changing filter colour. Mark any audible compatibility choice in patch migration notes.
2. Add an original one-pair reactive clipper as a custom pack experiment. Publish volts per normalized unit, rail and headroom policy, interpolation domain, component ranges, residual target and failure count. Keep the linear and nonlinear calculations in one bounded processor. A feedback route elsewhere in the audio graph cannot enforce same-sample electrical constraints.
3. Validate a component-controlled tone stack and speaker load against independent low-frequency and sweep references. Add a coupled power stage only after demonstrating which interactions a feed-forward chain misses. Develop magnetic processing as a separate experiment.
4. Prepare immutable component tables, factorizations and state conversion plans away from the callback. Use existing generic pack parameters, resources, commands and meters. Maintain stable parameter IDs and resource versions, preallocate all histories and avoid allocation, deallocation, I/O, locks and unbounded iteration while rendering. Document reset, handoff, panic, bypass and tail semantics for every topology.

The linked code and papers are implementation evidence and research references. The diagnostic uses the repository's own crates and independently written arithmetic. Do not transplant external code, generated scattering matrices, nonlinear tables, cabinets, trained models or presets without checking the exact rights and compatibility with Manifold's MIT distribution requirements. The [Surge library](https://github.com/surge-synthesizer/sst-filters) is an especially clear example of why an inspectable implementation and a reusable dependency require separate review.
