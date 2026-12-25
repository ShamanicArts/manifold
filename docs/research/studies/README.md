# Repeatable follow-up runs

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

The instrument studies and native host replays are packaged downstream. They contain the Device sources, lowered graphs, test programs, observed outputs and checksums. No instrument or third-party impulse payload is required by the library.
