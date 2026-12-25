# Seventh and eighth checkpoints · what changed after the patch experiments

This page follows the [eighth checkpoint](https://github.com/ShamanicArts/manifold/commit/fa690a95f720b4ce5bdb41b4105da676d93f9667) after comparing [F, a1fb059](latest.md) with [G, b699b01](https://github.com/ShamanicArts/manifold/commit/b699b01432f8dc74bb2249a2bbb22853bfd8e859). Start here if deciding which failures to reproduce. The [earlier checkpoints](verification.md) and original chapters stay intact. G is a tested commit on main. The research branch still has the tagged runtime underneath the research folder. Running its runtime without specifying a revision will reproduce A.

## What to prioritize

**First preserve a take.** [H3, H5 and H2](hosts.md) still lose recorded time, invalidate the other freeze handle, and stop before late echoes respectively. G wrote 12 frames from 16 after the forced overrun. Deleting the first identical freeze left the second without a valid file. A silence-based bounce wrote nine frames, with just the first tap. Fixed-length and declared-tail bounces retained positions 0, 64 and 128. Save an explicit gap at capture, give each live freeze a valid ownership lease and keep silence detection subordinate to known future contributions.

**Then preserve event identity.** In [the clock study](sync.md), 6/8 pulses at 128 frames become 4/8 with redundant events splitting the graph. That entire diagnostic is byte-identical across F and G. The [sequencer](composition.md) C6 test still reports no duplicate and no missed onset over 256 callback choices, a different contract. At G the command with 1,025 rows is still accepted on the native path but does not play the final row. In the Wasm command test, 204 rows succeed and 205 fail. Distinguish preflight rejection from silent truncation.

**Protect existing sounds when controls move.** [J01](organ.md) still reveals a discontinuity from partial normalization. [V01 and V04](vocoder.md) still reproduce the return of stale envelope state after a dry interval and a zero tail despite measurable ringing. The vocoder output log changed only in the core Wasm digest. The first stereo chorus split is now clean on the directly exercised pack path.

## Rechecks with measured boundaries

| Witness | F | G | Limit |
|---|---|---|---|
| G07 · One-shot sweep | At 96 and 192 kHz, 600 s ended the nominal test still stuck at 0.5 and 0.25 | All 36 one-shots finished, with done at rounded duration in frames minus one | The nearest-frame test contains only one non-integral duration, 44.1 samples. Do not extrapolate to all fractional periods |
| G08 · Legacy slide | A unit step with divisor 96,000 stopped at 0.997139 | Reached a displayed 1.0 within 20 time constants. First output at or above the f32 0.999 threshold on update 663,140 | Applies to constant settings. This remains a one-pole slide |
| J02 · First stereo split | The right chorus path stayed silent for 576 frames after a rate split | Both first samples 0.199079 and zero displayed channel difference at 16, 127 and 128 frame chunks | Zero depth and no feedback isolate continuity. Separate topology changes need separate tests |
| T05 · Typed CLAP attack and note ID | A zero-velocity native attack emerged as a release and explicit IDs disappeared | Zero remained an attack with ID 102. Raw MIDI 1.0 velocity zero still released | A five-event plug-in echo checks adapter identity. Instrument-specific expression is separate |

See [the G ramp](https://github.com/ShamanicArts/manifold/blob/b699b01432f8dc74bb2249a2bbb22853bfd8e859/crates/manifold-core/src/control_math.rs#L460-L482), [slide](https://github.com/ShamanicArts/manifold/blob/b699b01432f8dc74bb2249a2bbb22853bfd8e859/crates/manifold-core/src/slew_limiter.rs#L63-L82), [chorus history transfer](https://github.com/ShamanicArts/manifold/blob/b699b01432f8dc74bb2249a2bbb22853bfd8e859/crates/manifold-pack-fx/src/pack/modulation.rs#L50-L68) and [typed note test](https://github.com/ShamanicArts/manifold/blob/b699b01432f8dc74bb2249a2bbb22853bfd8e859/crates/manifold-clap/src/graph_tests.rs#L2925-L3068). These are changes on main by the implementation team. The [F](lab.json) and [G](lab-g.json) logs contain outputs and probe digests. The original [logic](logic.md) and [organ](organ.md) chapters measure F.

### Did the full ten minutes run?

Yes. The Rust witness drives the public core once per sample with no jump ahead. At 192 kHz the final done is at 115,199,999. The value output rounds to 1.0 at 115,199,997. A consumer should use the explicit completion pulse. Checking a published float for exact equality can fire early. On the earlier build the loop continues for 100 frames past the nominal end before reporting the persistent plateau. The independent one-second Wasm witnesses now emit done at frames 44,099, 47,999, 95,999 and 191,999 for the four rates.

### G09 · A different result for a continuously wrapping ramp

Use free-run mode 2 at 48 kHz. Count from frame zero through the 10,000th done inclusive. The target is 10,000 times the period in samples. Every chosen period has an integral total and comes from a duration exactly representable in binary32. For example, 1.00390625 ms gives 48.1875 frames. Each column shows elapsed frames minus target, so a negative value means pulse 10,000 was early.

| Period in samples | F | G | G with residual carried |
|---:|---:|---:|---:|
| 48 | +1 | 0 | 0 |
| 48.1875 | +1 | −1,875 | 0 |
| 48.375 | 0 | −416 | 0 |
| 48.75 | 0 | −833 | 0 |
| 480 | −30 | 0 | 0 |
| 480.1875 | −13 | −1,875 | 0 |

[The new comparison](https://github.com/ShamanicArts/manifold/blob/b699b01432f8dc74bb2249a2bbb22853bfd8e859/crates/manifold-core/src/control_math.rs#L468-L479) accepts a crossing up to a quarter step early. When phase is still below one, subtracting one leaves a small negative residual. Clamping that internal residual to zero drops the fraction on each cycle. For a 48.1875-frame period the cycle then lasts 48 frames and the total error is −39.0625 ms. The [isolated experiment](period-ab.sh) preserves the signed residual on wrap and confines the clamp to public output. All 36 one-shot traces and five slide traces were unchanged. The six totals above became exact.

This isolates a cause under constant durations. It leaves open how to expose phase near zero, how a duration edit should treat residual time, and whether the quarter-step tolerance is appropriate. For promotion, vary the period every cycle, including just above and below the quarter-step boundary, compare elapsed time against independently integrated frequency and check consecutive done events. Measure phase error within a cycle as well as total wraps. The trial modifies only temporary copies.

### T05 · Why note identity needs a real plug-in test

[The comparison](note-replay.sh) installs the same G adapter test into two temporary archives. It prints the captured events before the first assertion. On F that assertion fails on missing ID 101. The trace also records the wrong event kind for ID 102. The corresponding G run passes. This is a deliberately failing historical case in a successful differential test.

| Input frame | Interpretation at F | Interpretation at G |
|---:|---|---|
| 0 | Attack, anonymous, 0.80315 | Attack, ID 101, 0.8 |
| 16 | Release, anonymous | Attack, ID 102, 0 |
| 32 | Attack, anonymous, 0.007874 | Attack, anonymous, 0.001 |
| 48 | Release, anonymous | Release, ID 101 |
| 64 | Release, anonymous | Release, anonymous |

The first four inputs came through native CLAP events. The last was a raw MIDI message. See [the earlier adapter analysis](recheck-time.md) and [the specification](https://github.com/free-audio/clap/blob/main/include/clap/events.h). A new rate of velocity quantization would not repair a change of event identity. Release accounting must survive ordinary, tiny, zero and anonymous events independently.

## H · The loop correction reached the packaged engine

[fa690a9](https://github.com/ShamanicArts/manifold/commit/fa690a95f720b4ce5bdb41b4105da676d93f9667) separates [one-shot and loop tolerances](https://github.com/ShamanicArts/manifold/blob/fa690a95f720b4ce5bdb41b4105da676d93f9667/crates/manifold-core/src/control_math.rs#L465-L485), carries a signed remainder and adds [four period fixtures](https://github.com/ShamanicArts/manifold/blob/fa690a95f720b4ce5bdb41b4105da676d93f9667/crates/manifold-core/src/control_math.rs#L830-L854). That differs from the disposable experiment. I repeated the six periods in [Rust](logic-probe.rs) and through a separate [JSON-to-Wasm graph](period-wasm.mjs). Both methods produced the correct total in all six cases on H. G09 is now Rechecked.

| Period, frames | 10,000 wraps, H | Earliest and latest error over all 10,000 Wasm edges, samples |
|---:|---:|---:|
| 48 | 480,000 | 0 … 0 |
| 48.1875 | 481,875 | 0 … +0.9375 |
| 48.375 | 483,750 | 0 … +0.875 |
| 48.75 | 487,500 | 0 … +0.75 |
| 480 | 4,800,000 | 0 … 0 |
| 480.1875 | 4,801,875 | 0 … +0.9375 |

The Wasm measurement reads the one-sample done pulse through a gain stage on constant data. Compare frame index plus one to ordinal times period. This distinguishes a correct total obtained through irregularly spaced pulses from a clean sweep of boundaries. [Lab H](lab-h.json) matches G for all one-shot and glide log lines. The [organ](organ.md) and [sync](sync.md) logs match G exactly, including the unresolved partial and clock cases. The [vocoder](vocoder.md) trace differs only by the core digest. A statement about correction is limited to the tested fixture.

## Reproduction and scope

Run from the research checkout with all three commits present. The lab makes disposable source archives. Prerequisites are Node 24 with npm, Rust 1.99.1, Git, Python 3, tar, a POSIX shell and the repository's dependencies. Install the same locked JS dependencies in both project directories and the matching Playwright Chromium for the browser replay. Populate Cargo's local cache for the tested Linux target including CLAP development dependencies before using offline mode. Running the locked library test commands in the respective source checkouts without `--offline` will fetch those dependencies. The isolated [period trial](period-ab.sh) resolves its small temporary manifest from the local cache.

```sh
d="$PWD/docs/research/capability-atlas"
npm ci --prefix packages/manifold --ignore-scripts
npm ci --prefix web --ignore-scripts
t=$(mktemp -d)
for rev in F G H; do
  python3 "$d/lab.py" --checkpoint "$rev" > "$t/$rev.json"
done
sh "$d/note-replay.sh"
sh "$d/period-ab.sh"
for rev in b699b01 fa690a9; do
  python3 "$d/replay.py" "$rev" "$t/$rev" --browser --native
  git worktree add --detach "$t/tree-$rev" "$rev"
  (cd "$t/tree-$rev" && node "$d/period-wasm.mjs")
  ATLAS_ROOT="$t/tree-$rev" node "$d/delivery.mjs"
  ATLAS_ROOT="$t/tree-$rev" node "$d/stress.mjs" > "$t/stress-$rev.json"
done
```

The [supplementary driver](lab.py) records binary and input digests and stdout. It substitutes the selected snapshot in a temporary copy of the F clock script. [The CLAP experiment](note-replay.sh) changes only the test file in each temporary archive and expects the historical F failure. [G evidence](checkpoint-g.json) and [H evidence](checkpoint-h.json) preserve the supporting logs, selected summaries, commands' input hashes and success counts. Output digests that include elapsed time, compilation paths or worker scheduling can vary. Compare event and sample values first.

For the ordinary suites, run `node --test tests/*.test.js` from web after installing dependencies. For the comparable Rust counts run `cargo test --locked --lib --no-fail-fast` with `-p` for each of manifold-core, manifold-stream, manifold-io, manifold-native and the synth, fx, spatial, daw, compose, sampler, spectral and looper packs. For the separate G plug-in run use `cargo test --locked --lib -p manifold-clap --no-default-features --features all-packs,scripting,export-symbols`. Some library targets include zero unit tests. They remain in the target count. Native interaction probes are separate.

On Linux x86-64 with Node 24.24.0 and Rust 1.99.1, **G and H each passed 230 web tests and 608 Rust library tests across the same 12 targets**. G separately passed 30 CLAP adapter tests with the above features. The adapter suite was counted once. These were run in isolated source archives. Each revision completed all 29 replay commands including compiler and version invocations, with 186 Device construction and render fixtures, the browser modes and Linux plug-in probes. Both traversed 534 rate/factory combinations and 56,644,608 output scalars with no nonfinite values in this test. Both retain the 12 skipped spectral configuration changes described in [F](latest.md). No claim about all combinations or the other operating systems follows.

The [register](decisions.md) now marks 31 cases Rechecked. Ten were verified through E, sixteen more at F, four at G and one at H. The separate matrix in [the overview](README.md) addresses whether other environments provide the relevant behaviour. Those peer references are not pass or fail counts for this engine.
