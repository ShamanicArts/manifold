# When a DAW changes its buffer size

With the same plug-in and performance, changing the callback schedule produced a different attack on Belfry and a different room on Lilt. These two defects appeared in a five-second control comparison after the original one-second host check. [#117](https://github.com/ShamanicArts/manifold/pull/117) and [#118](https://github.com/ShamanicArts/manifold/pull/118) are separate fixes. Both touch the generated FX pack. Rebuild it when combining the branches.

## What the Linux VST3 host actually measured

For each original bundle and each revision, render the same input from a fresh instance at 48 kHz with 128-frame callbacks. Repeat with callbacks of 47, 128, 97, 512, 64, 11 and 251 frames in rotation. Keep note timing in samples. Compare all 480,000 interleaved channel samples before any gain changes. The peak is the greatest absolute value of the subtraction. RMS is its root mean square. Repeating the uneven schedule produced identical samples. All units below are linear relative to full scale.

| Case | Original peak | Revised peak | Original RMS | Revised RMS |
|---|---:|---:|---:|---:|
| Lilt, dry | 0 | 0 | 0 | 0 |
| Lilt, wet | 0.01302441 | 0.000003994 | 0.00205508 | 0.000000557 |
| Belfry, strike at 0.055 | 0.00517895 | 0.000010349 | 0.00014817 | 0.000000492 |
| Belfry, strike at 0.49 | 0.00531129 | 0.000010036 | 0.00013122 | 0.000000391 |

The decline in peak error ranges from 500× to 3,261× across the three nonzero cases. This compares two schedules within a given binary. A corrected wet render can also sound different from the old one with a fixed buffer size. No listening threshold is assumed.

The [original sets and revisions](../review.md) are the source of the originals. The two revised exports used [d93b0c4d](https://github.com/ShamanicArts/manifold/commit/d93b0c4d92b55b679d19fd8a7771192b9799375f). The [clean pack rebuild](https://github.com/ShamanicArts/manifold/commit/7fd790f72825ce967195e1a7b7da8c11d2b17af3) refreshes only browser pack binaries after a clean rebuild. The Linux plug-ins use the same Rust source. Earlier exports before the Blood follow-up and these two binaries produced byte-identical raw and fixed files for all four cases. With the [full collection rebuilt for program recall](programs.md) at 0177bc2d, the two callback schedules again matched the earlier revised renders byte for byte across all eight files.

## What changed

- **Lilt**. Output taps at the shifter, voice blend, filter and delay still agreed. The first disagreement was in the room. Its tank began moving at frame 2492 or 2816 for an input that first crossed the threshold at 2881. It also took an extra random draw for each partial chunk. The sleep gate now skips the silent prefix. A connected feedback insert can wake a tank before the main input. Wander now draws on a 32-sample clock and carries interpolation across calls. The room and shimmer use double precision for accumulated sway. Replaying the captured input through the corrected room alone gave 0.000003994 peak and 0.000000557 RMS.
- **Belfry**. The MIDI event at sample 17 left 30 frames of a 47-frame block. A 128-frame block let the smoother project 32 frames. The first difference changed the struck transient, peaking at sample 142 in both original cases. A fixed pitch input removed almost all of it. The modal bank now carries its control interval, including across state transfer, and accounts for progress when the target changes. With a note aligned to sample 32 and fixed 128-frame callbacks, both isolated two-second renders stayed identical to the previous version. Fractional-delay interpolation and the oscillator still contribute small differences.
- **Blood**. The first CI run rejected the new gate method. The translator now checks that the input is a full stereo pair, selects the correct insert pointers for both peak and wake, and rejects shortened input views. Its runtime tracks the partial wander interval through reset and transfer. All 39 lowering and adapter tests passed locally. This checks generated source. The external Blood compiler was unavailable on the build machine.

## Six level-matched comparisons

These use the original archived builds. One control was at opposite endpoints and every other value was checked after state recall. Each file received a 200 ms fade at the end and a constant gain adjustment. The decoded 48 kHz stereo FLACs differed by at most 0.003 LU within a pair. Matching integrated level makes the comparison easier but cannot guarantee equal perceived loudness.

| Device | Change | A / B LUFS | RMS of A minus B |
|---|---|---|---:|
| Filament | Parallel to serial FM with carrier index 2.75 | −25.000 / −25.000 | 0.0160719 |
| Belfry | Strike position 0.055 to 0.49 | −24.999 / −25.002 | 0.0163841 |
| Ternion | Pure tritave to 13 equal divisions of the octave, same MIDI key | −25.001 / −25.001 | 0.0520714 |
| Kiln | Dry to amp and cabinet | −25.001 / −25.000 | 0.0335082 |
| Lilt | Dry to voiced harmony | −25.001 / −25.000 | 0.0550994 |
| Parallax | Independent to linked stereo detector | −25.000 / −25.002 | 0.0093612 |

The last column measures changing a control, so a nonzero result is expected. It is sensitive to phase and pitch. Compare it with the first table, where every control is held constant.

## Reproduce

1. In a checkout of the combined revision, run the following checks.

```sh
cargo test -p manifold-pack-fx --test modulation_clock
cargo test -p manifold-pack-fx --lib modal_bank
cargo test -p manifold-blood --lib
```

2. The private review download contains the actual VST3 bundles, host and project sources. The [runner](pairs/README.md) uses the host from set 09. Use the original sets 01, 06, 08 and 09 along with the two replacements, in distinct folders. Their class IDs are identical to their predecessors. Keep only one version of each registered in a DAW.
3. Compare the [raw callback results](pairs/callbacks.json) and [matched recordings manifest](pairs/pairs.json). The separate rate sweep loaded the revisions at 44.1, 48 and 96 kHz. At 48 kHz, all 16 control edits and the parameter values from five factory selections restored. Live deadlines, editor interaction and restoring in-flight delay memory remain outside this test.
