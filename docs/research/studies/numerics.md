# Measured counterexamples and implementation choices

## Reproduction

Use `OPENBLAS_NUM_THREADS=1 python witnesses.py` for [the numerical references](witnesses.json). This run used Python 3, NumPy 2.3.5 and SciPy 1.17.0. The inputs, labels, weights and gesture trajectories are synthetic. Each experiment contains its own invariants. The waveform scripts generate diagnostics rather than training or listening material.

For the filter search, run `node "$STUDIES/proposal.mjs"` from a Manifold checkout at 0a35ebd4, with STUDIES pointing to this directory. This probe uses actual packaged Wasm. Save stdout for comparison with [the six results](proposal.json). The [clock experiment](drift/R11.md), [convolver runs](convolution/RESULTS.md) and [measured decoder](measured/RESULTS.md) have their own reproduction steps. The underlying comparisons and primary references are in [the decision table](../capability-atlas/decisions.md).

## L04 · small gesture sets

A line gesture could be drawn from either end. Taking its mean trajectory cancelled the distinguishing signal. Ten simulated players each provided three sessions. Six players supplied two sessions for training. Use only their third session to pick a distance cutoff at the 99th percentile. The other four players contributed 504 unseen line gestures and 168 previously unseen circles. Confusion matrices have true classes in rows, responses in columns, and unknown last.

| Representation | Three-way accuracy | Accepted and correct among known | Rejected circles |
|---|---:|---:|---:|
| One mean trajectory per class | 45.6% | 45.6% | 0% |
| Separate direction prototypes | 100% | 94.6% | 100% |
| Two axial covariance features | 100% | 91.9% | 100% |

The more compact axial representation lost 14 additional known gestures after rejection. Keep the two-direction baseline for this distribution. A real instrument needs performer-separated captures and much harder unknown classes, including near misses. Confidence on a novel hand motion cannot be inferred from these scores.

## L05 · differentiable proposals

The generated target is a two-pole Manifold SVF at 1,470 Hz. Fit one continuous cutoff using a deliberately mismatched differentiable one-pole response. The forward sensitivity with respect to log frequency was checked against a centred finite difference. Each of 17 iterations was also evaluated with Wasm. The final comparison uses a second noise seed at double the amplitude, excludes the first 6,144 frames and reports linear error energy divided by reference energy. Lower is better.

| Resonance | Start Hz | Original | Proxy's winner on real engine | Best verified candidate |
|---|---:|---:|---:|---:|
| 0.20 | 440 | 0.716 | 0.590 | 0.590 |
| 0.20 | 1550 | 0.00390 | 0.590 | 0.00390 |
| 0.20 | 4600 | 2.53 | 0.590 | 0.0124 |
| 0.63 | 440 | 0.958 | 0.732 | 0.732 |
| 0.63 | 1550 | 0.00887 | 0.732 | 0.00887 |
| 0.63 | 4600 | 3.53 | 0.732 | 0.0280 |

In both 1,550 Hz trials all 16 improving proxy steps made the true fit worse. Preserve the starting state as a candidate, verify on the target renderer and audition the result. The proposal mechanism can help from far away. The current experiment provides no reason to replace the aligned search in [the original learning chapter](../capability-atlas/learning.md).

## L06 · streamed state

A fixed, untrained eight-state tanh recurrence produces bit-identical output when split into 1, 7, 64, 127 and 1,024 frame slices. The queue simulation fixes latency at 64 frames, forces misses on blocks 29, 30 and 101 and resets at 135. All three late generations are discarded. Bypass outputs the aligned dry block. The next successful block fades in from dry over 64 frames. Subsequent blocks match replay from fresh state, and the final 512 samples agree with the uninterrupted path.

This is a simulation of missed publication, with no real worker deadline or model-quality measurement. A switch to dry can click. The peak consecutive-sample difference of 1.2193 includes random input transitions and cannot quantify clicks in isolation. Do not infer a safe real-time model size from this result.

## F06 · bounded solver

The first sweep solves a monotone saturating feedback surrogate at three frequencies and three drives including a sudden sign reversal. A separate antiparallel Shockley exercise covers ±12 V through 1 kΩ, 2 nA saturation and 46 mV effective thermal scale. Odd symmetry permits a positive branch with an upper bound from the smaller of input voltage and the diode-only solution. Compare bracketed Newton to 64 steps of bisection. Worst absolute voltage error after 12 iterations was below 1e-12 V. This static double-precision result makes no claim about a capacitor state, transistor model, SIMD throughput or convergence in a different topology.

## D09 · linked spectral attenuation

A 2,048-point Hann with hop 512 gives three-bin separation of 70.3125 Hz at 48 kHz. A unity mask round-tripped padded stereo data to 1.12e-15 peak error. With a 31× power key, the target fell 30.10 dB and the adjacent tone stayed within numerical noise. Moving both tones 9.25 Hz off grid gave 29.55 dB suppression and 0.35 dB neighbour loss. The mask is shared across the stereo pair. This Python witness computes its reference power from the left channel. The production experiment uses summed channel powers for both programme and key so anti-phase material cannot cancel.

## S12 · additive lines and noise

The exact residual reconstructs by definition. In the second test two known gliding phases drive sine/cosine least squares. The residual varies in energy and has coloured noise. Removing noise gives −14.02 dB relative RMS error. Removing the tracked lines gives −0.18 dB. A new noise realization with a 16-band time-varying envelope gives −11.03 dB waveform error despite −23.16 dB envelope error. The two scores capture different things. Retain the original residual for a null test and allow a stochastic replacement only as a creative control. This experiment supplies the phase trajectories and does not certify automatic tracking.

## R11 and J04 · analytic controls

The Python drift exercise is an idealized eight-anchor line fit with signed 100 ppm clocks. Compare the [actual MIDI aligner run](drift/R11.md) before drawing conclusions about queue placement. The rotor fixture assumes a 19 cm radius, opposite microphones, 343 m/s propagation, 1 kHz tone and 7 Hz rotation. It checks nine sidebands against the Bessel expansion, alternating polarity and integrated turn count across four block sizes. The downstream Flywheel instrument adds distinct horn and drum speeds. Its old scalar routing was sensitive to 17-frame callback splits. A fixed 32-frame modulation latch removed that dependence on the two isolated tap probes.
