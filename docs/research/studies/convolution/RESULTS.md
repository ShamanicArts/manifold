# D12 convolution timing and live IR replacement

## Decisions

Use frame counts to distinguish an empty slot from a short, silent or cross-only response. Switch at exactly 240 duck frames, even when a callback ends between internal chunks. Both regressions are fixed in review/convolver-recall, commits 70a66758 and a8cab4cd, with the dynamic SIMD module refreshed at 0642f076.

For live changes, prepare an independent second engine off the audio thread. Crossfade its input and drain the previous wet response before retirement. The reference test below demonstrates why the existing resource loader must stay off the audio thread. It clears signal history, so a live replacement through that path cuts old tails.

Keep the production cap at 65,536 frames until a nonuniform implementation can be checked against the direct oracle. Delaying entire tiers alone leaves most of the modeled peak multiplication load. Schedule the older products before each deadline as well.

## Real engine observations

The probe uses manifold-pack-fx at 96 kHz and 128-frame callbacks. Two engines receive the same full-capacity four-route response, with separate histories. The current engine uses a 256-tap direct head and up to 255 uniform FFT tail partitions. Coincident engines finish both transforms in the same callback. In the staggered case the second engine is primed with 128 more input frames. This compares timing, without asserting identical audio histories.

Four release runs on a shared Linux x86-64 machine, two per order. Each pair gets 64 warm-ups and 1,024 measurements. Each single-engine preset comparison gets 128 measurements per condition.

| Real probe | Range of run medians, µs | Range of p99, µs |
|---|---:|---:|
| Two engines, coincident | 120.0–123.5 | 220.1–8,685.1 |
| Two engines, staggered | 118.6–122.0 | 240.9–3,004.8 |
| One engine, steady FFT boundary | 58.8–62.4 | 91.5–168.7 |
| One engine, switch at FFT boundary | 98.6–106.2 | 143.3–5,105.0 |

The worst-phase switch is repeatably more expensive. The previous preset's partial sum is reset at the transition and the full-capacity new response must catch up immediately. The extreme percentiles are unstable and sometimes exceed the 1,333 µs callback budget. These are elapsed wall times under variable VM contention. Staggering by itself is insufficient evidence of real-time safety.

The two prepared engines retained 19,082,576 extra live heap bytes including built-in presets, spectra and histories. This excludes the shared test PCM already allocated and stack storage. The allocation counter observed zero Rust heap allocation or deallocation events during the measured audio calls. Immutable prepared spectra are duplicated by the current API. Future sharing must preserve independent per-listener histories and defer final destruction off-thread.

## Replacement oracle

Three discrete excitations occur before, during and after a switch at frame 1,000. One response has a 3,073-frame echo. The other has a different direct gain and a 513-frame echo. The test splits incoming audio over 240 samples with complementary linear gains, then sums the full wet outputs. It checks every sample against sparse direct convolution plus the same 16 kHz one-pole filter. Maximum absolute error was 0.000000005 over 5,200 frames in uneven 37-frame chunks.

At frame 4,072 the previous room still contributes 0.12981604. Both the oracle and the two prepared engines reproduce it. A resource reload at the same position returns 0. This intentionally demonstrates a state-clearing load versus draining the old room. It is an external experiment. Production host handoff, bounded queueing of repeated replacements and CPU admission during dual rendering remain open.

## Nonuniform design model

A hypothetical six-second, four-route 96 kHz IR has 576,000 frames. The direct head occupies [0, 256). Three tail bands span [256, 4,096), [4,096, 32,768), [32,768, 576,000) with respective hops of 256, 1,024 and 4,096. A repeating period has 32 callbacks. The script counts one packed stereo forward/inverse transform pair per hop and four complex products per positive-frequency bin per partition. Transform butterflies and complex products are counted separately.

| Model | Maximum simultaneous tier completions | Peak butterflies | Peak complex products |
|---|---:|---:|---:|
| Aligned | 3 | 133,632 | 2,309,824 |
| Tier offsets of 0, 128 and 384 frames | 1 | 106,496 | 2,179,604 |
| Same offsets with older products spread over earlier callbacks | 1 | 106,496 | 112,732 |

All schedules count 2,885,524 complex products per period and 18,478,592 bytes of immutable f32 complex spectra, excluding history and scratch. Scheduling assumptions are checked against each band's first tap and the age of required history. These are operation counts only. No six-second runtime or throughput improvement is claimed.

## Reproduce

Run in this directory with a Rust 2024 toolchain, Node and Python 3. Point to the Manifold checkout containing 0642f076.

```sh
export CARGO_PROFILE_RELEASE_LTO=false CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16
bash run.sh /path/to/manifold
./.ir-build/probe --reverse
```

The WebAssembly check directly instantiates the dynamic FX pack via the node ABI. It exercises one-tap stereo and four-route responses, then compares 1-frame and 128-frame callbacks. On b18066c8 four cases remained on a 2,160-frame built-in after selecting the custom IR. The normal stereo case differed by 0.03125. The rebuilt pack reports one frame for every case, zero steady routing error and a maximum callback delta of 0.000000477. The prepared browser runtime loads this pack dynamically.

The archive includes the four timing records, model, evaluator and before/after WebAssembly reports. Re-running on different hardware changes timing.
