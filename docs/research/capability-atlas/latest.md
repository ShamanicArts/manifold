# After the instrument and Wasm fixes

**Historical checkpoint.** Read [G and H](checkpoint-g.md) for later fixes. The sixth checkpoint, [F · a1fb05911a9045396d9eed15ac13f086281a6d28](https://github.com/ShamanicArts/manifold/commit/a1fb05911a9045396d9eed15ac13f086281a6d28), rebuilt the runtime and packs after changes to synthesis, sampling, timing, the control range and stereo state. A–E are described in [the earlier ledger](verification.md). F is a commit tested on main, not the package version shipped at A. The research branch keeps the old engine as a reference. It does not transplant product fixes.

In the [decision register](decisions.md), 10 original observations were rechecked successfully by E, then another 16 at F. That total is a count of successful **specific regression cases**. It is not an issue count or assurance that adjacent controls work. The mainline commits belong to the implementation contributors. The research work collected evidence, compared results and proposed tests.

| What changed in F | Where to see the replay | What still matters |
|---|---|---|
| N02, O02, O03, O10, F03, M13 | [Oscillators, filters, stereo state and acoustic notes](recheck-physics.md) | Low bowed pitches separate again and a typed onset sounds. Same-key expression and release ownership still need qualification. PM timing and table export need different tests |
| R03, S02 | [Sample boundaries and capture](recheck-sampling.md) | Selected history is preserved on the witness. Fractional loops stopped reading adjacent material. A spectral startup improvement does not fix the final frame |
| N03, N04, N05, N10, N12, and the same R03 | [Sequencing, punch, native I/O and CLAP](recheck-time.md) | No duplicate quarter-beat attack across the block sweep. The punch sample is right at the checked beat. The surrounding curve is approximate |
| D01, D02, W02 | [Timing and spatial measurements below](#the-same-patches-through-the-public-renderer) | Release times and directional differences corrected. Meter gating, late IR truncation and the FDN corner remain |

## What I would test next

1. **Keep recorded time intact.** The forced overrun still writes 12 contiguous frames for 16 input frames. Two freezes can still invalidate each other's backing data. Automatic silence detection still stops after nine frames in the delayed-echo fixture. A fixed or cumulative PlanTail bounce contains all three taps. Do not rely on a silence-only bounce as the reference.
2. **Report capacity at the point of authoring.** On the clip tests a command can hit different limits in Wasm and native, and a late native sentinel can vanish after a nominally accepted call. The convolver still accepts an IR whose only energy lies beyond its retained frames. Return the effective capacity, retained count and disposition before committing a patch.
3. **Make time, ownership and units testable across adapters.** Stop, seek, ratchet and the end of a spectral timeline remain distinct defects. Native CLAP and raw MIDI 1.0 require different handling of zero-velocity attacks. Pitch sample-and-hold needs an explicit scaling patch today. These fixes benefit keyboards, drum machines, samplers and generative devices.
4. **Do not infer meter accuracy from a functioning limiter.** F still reads −13.0425 against −10.1022 LUFS for quiet-then-loud, with the same momentary history used by the reference gate. The quarter-rate sine still reads −1.0721 dBTP. The high-diffusion size 0.25 room at nominal 2 s still fits 3.1811, 3.4351 and 3.1706 s across the three matrices. See [the reproducible methods](effects.md).

## The same patches through the public renderer

[delivery.mjs](delivery.mjs) takes a second path beyond direct Rust. It builds Devices with ordinary JS and renders through the packaged headless engine. This checks that the fixes reached the distributable objects. It also loads the synth pack directly for an alias test. Use a detached checkout for F.

```sh
d=docs/research/capability-atlas
git worktree add --detach ../atlas-a1fb059 a1fb05911a9045396d9eed15ac13f086281a6d28
node "$d/delivery.mjs"
ATLAS_ROOT=../atlas-a1fb059 node "$d/delivery.mjs"
```

**Dynamics.** Quarter-second 1.0 plateau, then 0.01. Both requested releases are 1,000 ms. Measure compressor dB reduction versus linear gate gain above the floor. See [the updated compressor](https://github.com/ShamanicArts/manifold/blob/a1fb05911a9045396d9eed15ac13f086281a6d28/crates/manifold-pack-fx/src/compressor.rs#L42-L57), [state update](https://github.com/ShamanicArts/manifold/blob/a1fb05911a9045396d9eed15ac13f086281a6d28/crates/manifold-pack-fx/src/compressor.rs#L175-L196) and [gate](https://github.com/ShamanicArts/manifold/blob/a1fb05911a9045396d9eed15ac13f086281a6d28/crates/manifold-pack-fx/src/noise_gate.rs#L13-L28). F updates a double-precision state by a fraction of its distance to the target. It avoids the single-precision residual that remained in the earlier cap-only experiment.

| Device | 48 kHz A → F, ms | 96 kHz A → F, ms |
|---|---:|---:|
| Compressor | 208.313 → 1000.021 | 104.156 → 1000.021 |
| Noise gate | 208.313 → 1000.021 | 104.156 → 1000.010 |

The direct Rust runs with [decay.rs](decay.rs) also recover the 5,000 ms compressor release across 44.1, 48, 96 and 192 kHz, and the 120 and 2,000 ms gate settings at 48, 96 and 192 kHz to displayed millisecond precision. No conclusion about every time-varying signal follows.

**Direction.** The graph encodes a centred 0.01 impulse at 0.5 s and decodes it to headphones. The test compares the full stereo signal for two directions using relative difference energy as in [the first spatial study](spatial.md). F now has [independent front/back coloration](https://github.com/ShamanicArts/manifold/blob/a1fb05911a9045396d9eed15ac13f086281a6d28/crates/manifold-pack-spatial/src/foa_binaural.rs#L322-L345). An opposite-direction pair should no longer cancel to numerical noise. Both axes must survive.

| Pair | 48 kHz A → F, dB | 96 kHz A → F, dB |
|---|---:|---:|
| Front vs rear | −128.539 → −13.985 | −107.550 → −16.413 |
| Up vs down | −10.519 → −10.620 | −12.187 → −12.333 |
| Left vs right | +3.218 → +3.216 | +3.117 → +3.115 |

**Wavetable.** Upload one 2,048-point cycle comprising equal amplitudes of the fundamental and either harmonic 24 or harmonic 1,000. Use the real synth pack ABI, table slot 8, one voice, 125 Hz, no phase randomization. Run 48,000 samples at 48 kHz and project the last 19,200 onto the fundamental and 3 kHz. That window contains exactly 50 base periods. Report amplitude ratio in dB. Measuring output matters because [the source export changed meaning](recheck-physics.md).

| Input | A, H24 relative to H1 | F, H24 relative to H1 |
|---|---:|---:|
| Intentional H24 | −0.014 dB | +0.014 dB |
| H1000 that can fold to H24 | −0.014 dB | −138.363 dB |

F kept the intentional component while suppressing the folded one on this fixture. This does not characterize the full oscillator, PM spectrum or every mip boundary. A separate [in-tree render and export test](https://github.com/ShamanicArts/manifold/blob/a1fb05911a9045396d9eed15ac13f086281a6d28/crates/manifold-pack-synth/src/wavetable_osc.rs#L1455-L1510) passed in the library suite.

## Finite signal sweep

[stress.mjs](stress.mjs) is an offline numeric diagnostic. Never send its output to a speaker. It runs every pack factory with an audio, control or FOA output (89 of 95) at 22.05, 32, 44.1, 48, 96 and 192 kHz. Per rate each new instance sees a 32-block warmup followed by min, max, default for each parameter in manifest order, 12 blocks per accepted edit, 128 frames per block. Control input is 0.25. Audio and field inputs are deterministic sine plus seeded small noise. State carries across edits, so the first failing step identifies an observation, not necessarily its sole cause. Factory-default instances do not have a sample library or note stream attached.

| Snapshot | Instances | Blocks processed | Output scalar checks | Nonfinite cases |
|---|---:|---:|---:|---:|
| A | 534 | 163,949 | 56,621,100 | 1 |
| F | 534 | 164,040 | 56,644,608 | 0 |

On A, three-band EQ at 22,050 Hz failed at highFrequencyHz/max, zero-based block 264, output 0, left, sample 43. The scan stops that instance on first nonfinite value. F completed the same steps. Both had 12 rejected control changes (phase-vocoder FFT order at min and max across six rates). Finite does not mean level-safe. At maximum compressor makeup, peaks exceeded 11 in both snapshots. Inspect the [specific EQ and DC retests](recheck-sampling.md) before drawing design conclusions. Run `node "$d/stress.mjs"` and repeat with `ATLAS_ROOT=../atlas-a1fb059`. Both commands emit JSON.

## What ran and what is preserved

The [replay driver](replay.py) completed on A, E and F using **Rust and Cargo 1.99.1 and Node 24.24.0**, Linux x86-64. No compiler-floor override was used in this follow-up. There were 26, 29 and 29 successful command exits respectively, including version checks and compiler invocations. These are not test case counts. A lacks the newer modulation API, so it skipped the newer route, stereo and live browser traces. [Measurements](measurements.json) records their stdout lines, digests, and counts or exceptions for large inventories. The two counterfactual source edits remain experiments on A. They are excluded from stock results.

In a disposable archive of F the full web test glob passed **228/228** on Node 24. A separate `cargo test --locked --lib --no-fail-fast` selected manifold-core, manifold-stream, manifold-io, manifold-native and the synth, fx, spatial, daw, compose, sampler, spectral and looper pack crates. **605 tests passed, zero failed or ignored** across those targets. This excludes non-library integration tests from that count. The Linux native host harness built its own CLAP binary and ran the self-host test. The live browser replay used headless Chromium 160.0.8195.19, prepared and worklet paths. The 186 public render fixtures and 95 binary factories ran again on F. Read [the ledger](verification.md) for what these checks actually exercise.

A future comparison should use the precise revision, package hashes, versioned harness and identical inputs. The catalog counts on F still match A, but [PC-019](https://github.com/ShamanicArts/manifold/commit/e933cd77cd935ad26d0484b582c4a168b649b8ab) widened slew-control to 96,000 samples. That is two seconds at 48 kHz and half a second at 192 kHz. This is a useful example of why equal node counts are a poor test of capability parity.
