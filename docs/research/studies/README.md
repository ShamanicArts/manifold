# Repeatable follow-up runs

The [review index](review.md) maps all native instruments and effects to code revisions and pull requests. See the [render matrix](host-results.md), [class inventory](host-ids.md), [tuning and mapping rechecks](recheck/README.md), [bowed decay](bowed-tail/README.md), [surround export measurements](w04/README.md) and [WSOLA attack scoring](attack-study/README.md).

The [implementation register](../implementation.md) separates the original decisions from current evidence. The six text captures here use Node 24.24.0 on the [prepared-range branch](https://github.com/ShamanicArts/manifold/commit/445fe423), based on b18066c8. The probes load the packaged Wasm from the working directory. They use synthetic inputs, including DC diagnostics. Do not send the buffers to monitors.

From the root of that code checkout, point ATLAS at the absolute path of the research branch’s docs/research/capability-atlas directory. Use a separate checkout so the probes and the code revision can be chosen independently.

```sh
set -eu
for trial in logic hardware learning analysis vocoder organ
do
  node "$ATLAS/$trial-probe.mjs" "$PWD" > "$trial.txt"
done
```

Treat the differences as part of the result. The direct half-level detector stayed low but a normalized gate fired. Simply adding a hold merged two triggers. The uncorrected selector overweights the last bin. Shifting the target four samples invalidates an otherwise good parameter fit. The vocoder grid isolates filter overlap and phase from the additional effect of changing carrier spectra.

The [measured spatial experiment](measured/RESULTS.md) uses a separate Rust branch and local measurement set. Its directional baseline outperforms a first-order fit on the stated metric. It does not measure localization by listeners.

## Further tests

[Analysis and numerical comparisons](numerics.md) cover model fitting, gesture rejection, nonlinear solves, STFT attenuation, noisy residuals, deadline simulation and independent clock references. See the [mechanical studies](../capability-atlas/physical-study/README.md) for contact, wind and equal-budget plate simulations.

For the [vowel experiment](vowel-study.json), run `node "$STUDIES/check-vowels.mjs"` from checkout 0a35ebd4 with STUDIES pointing here. The graph renders vowels 0 and 2 directly with a saw source at nine pitches from 80 to 240 Hz. Compare the normalized square roots of the harmonic powers with the same responses shifted from 120 Hz by the pitch-synchronous engine. Both templates won all nine comparisons apiece. The exercise classifies two synthetic spectra with known frequencies. It cannot establish intelligibility. The unvoiced control is high-passed deterministic noise. With no pitch supplied, the shifter added a 240 Hz lag correlation of 0.301 compared with 0.006 on input. The separate [tracked effect](https://github.com/ShamanicArts/manifold/pull/103) uses the detector gate to restore the direct path.

The instrument studies and native host replays are packaged downstream. They contain the Device sources, lowered graphs, test programs, observed outputs and checksums. No instrument or third-party impulse payload is required by the library.
