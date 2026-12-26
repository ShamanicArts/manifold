# Rechecking tuning, levels and note identity

See also [terminal peaks and delivery after rate conversion](delivery.md).

## Low bowed notes

Different notes can produce different pitches and still be out of tune. After the delay capacity fix, notes 24, 27 and 32 were about 44 cents sharp. The multiplier that shortened the requested period still reached 0.975. The predicted offset is 1200 log₂(1 / 0.975), or 43.83 cents. [#113](https://github.com/ShamanicArts/manifold/pull/113) removes the empirical low-end adjustment. It keeps the bridge compensation and small delay correction.

From a checkout containing both revisions, set STUDY to this directory and run the following commands. The Rust sweep loads each revision’s source with its own simple driver and the checkout's manifold-node. The JS check compares the two actual packaged Wasm files. No audio files are required.

```sh
for rev in 5e4130ae 484509e5
do
  sh "$STUDY/bowed-sweep.sh" "$rev" sweep > "$rev-sweep.txt"
  sh "$STUDY/bowed-sweep.sh" "$rev" hann > "$rev-hann.txt"
  git show "$rev:packages/manifold/runtime/packs/manifold-synth.wasm" > "$rev.wasm"
done
node "$STUDY/compare-bow.mjs" 5e4130ae.wasm 484509e5.wasm
```

The [original](bow-before.txt) and [corrected](bow-after.txt) runs each have 288 rows covering four rates, 12 notes and six playing conditions. Frequencies are based on the repeating waveform after warmup. The shorter Hann projection is an independent check of the fundamental. Motion of partials and a changing waveform can move the local estimate. Report those measurements separately.

| MIDI note | Before, cents | After, cents |
|---|---:|---:|
| 24 | +43.80 to +43.94 | −0.04 to +0.15 |
| 27 | +43.78 to +43.98 | −0.07 to +0.17 |
| 32 | +43.78 to +43.91 | −0.05 to +0.08 |
| 36 | +21.11 to +21.20 | −0.01 to +0.07 |

The [64 paired Wasm renders](compare-bow.txt) include 24 unchanged A4 and A5 controls. Native MIDI 93 already had a deviation up to 8.86 cents and retained it. This change addresses the systematic bass offset. It does not claim perfect tuning at every bow position or speed.

## Vocoder output

From the combined code tree at 248cb228, run `node "$STUDY/v02.mjs"`. [The results](v02.txt) cover four sample rates, four block lengths (1, 31, 128, 255), carrier present or absent and three modulator routings. An initialized zero level on a fully wet processor gave exact silence in 96 cases including the high-frequency consonant path. With half dry, the greatest residual against half the input was below 3.7e−9. A moving level uses smoothing. After 160 ms the final 128 samples were below 1.12e−7 RMS. Do not use a mid-buffer parameter edit as a test of instantaneous hard mute.

## Receiving note expression

The prepared and worklet hosts took two same-key notes with IDs beyond the exact 24-bit integer range of a float through region selection, MIDI transposition and a voice synth. One received an octave change and the other pressure. Late timbre for the released owner was ignored. Native checks in `scoped_expression.rs` also covered a held note remapped through an intermediate filter. These receivers establish ownership end to end. Individual third-party synths still choose which gestures to implement.

## Logic and sidechains

Use the JS regression in [#112](https://github.com/ShamanicArts/manifold/pull/112) to run a three-output comparison of 4,113 frames against the hysteresis state machine. With a rise at frame 127 and a 5 ms refractory window, the next allowed rise is at 127 + round(0.005 × sample rate) + 1. Equality at the upper threshold starts a gate. Equality at the lower one retains an active gate. The Rust tests measure the attack and release coefficient domains at four rates. A hard right-only signal linked by maximum magnitude, a −12 dB threshold and a 4:1 hard knee yield −9 dB on the paired programme. An explicit zero key restores unity.
