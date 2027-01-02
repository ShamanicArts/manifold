# O14 · When the export ends before the bow

A bounded-tail plan can truncate the release even with silence detection enabled. For the standalone MIDI bow the plan kept the original 89,040 frames (1.855 seconds at 48 kHz). A velocity change after compilation did not repair that estimate. The 12-second reference exposed the missing decay, whose largest lost sample measured 0.000586.

[#114](https://github.com/ShamanicArts/manifold/pull/114) uses the existing unknown-tail contract. VST3 exposes its unbounded marker. Offline export can stop on measured silence or a caller's explicit cap. With 100 ms of silence required at −100 dBFS, [the rerun](bounce-final.txt) kept 6.579 seconds and the remaining peak was 9.194e−6. A fixed ten-second cut would still leave a measurable signal in 10 of 48 settings. The correction leaves the pluck and membrane bounds in place.

## Reproduce

Run from the repository root with STUDY set to the directory containing this file. Comparing the tail change independently of the pitch change isolates the metadata effect. The sampled sweeps cover 8, 48 and 96 kHz with four notes and four playing conditions. Input is synthesized for the test. The script hashes the rendered blocks across the release.

```sh
for rev in 5e4130ae 941609e5
do
  git show "$rev:packages/manifold/runtime/packs/manifold-synth.wasm" > "$rev.wasm"
  node "$STUDY/bowed-tail.mjs" "$rev.wasm" > "$rev.txt"
done
diff -u "$STUDY/old.txt" 5e4130ae.txt
diff -u "$STUDY/new.txt" 941609e5.txt
python3 "$STUDY/verify.py"
# In each corresponding checkout, compare the measured native stopping points.
sh "$STUDY/bowed-tail-bounce.sh"
```

The 48 waveform digests match between these two pack revisions. Only the advertised duration changes. The [combined run](combined.txt) also includes [#113](https://github.com/ShamanicArts/manifold/pull/113). It intentionally changes bass pitch, so its audio digests need not equal the uncorrected pitch baseline.

Keel includes a separate reference oscillator and already reports an unbounded whole-device tail at all three plug-in rates. To reproduce the failure, use the isolated bow. The Keel source bundle also includes the full and reduced graph experiments.
