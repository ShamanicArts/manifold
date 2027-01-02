# One control at a time

These six A/B pairs came from the original Linux VST3 sets. Each side uses the same five-second input, an independently restored instance and one control at its minimum or maximum. The second render must match the first exactly. The host rechecks every control after loading the state. Fixed block comparisons happen before the fade, level change and FLAC encoding.

| Plug-in | Set | Control | A | B |
|---|---|---|---|---|
| Filament | 01 | stack | Parallel | Serial |
| Belfry | 01 | point | 0.055 | 0.49 |
| Ternion | 01 | tuning | 3∶1 pure ratios | 13 equal steps per octave |
| Kiln | 06 | mix | Dry | Amp and cabinet |
| Lilt | 08 | wet | Dry | Shifted |
| Parallax | 09 | link | Independent | Linked |

## Run

Extract Manifold-Studies-01, 06, 08 and 09 into one parent directory. The host source is in Set 09. Start with a new directory containing these scripts and pair.rs. The script creates a Rust project and overwrites generated outputs in its working directory. Use a trusted Linux x86-64 workstation with Rust 2024 edition support, Python 3 and FFmpeg with ebur128. The optional second argument is the Plugins directory in the separate callback review.

```sh
python3 pair.py /path/to/sets /path/to/Manifold-Callback-Review/Plugins
python3 match.py
python3 callbacks.py . revised > repeated.json
```

Omit the second argument and the final command for just the six original pairs. The pair host uses VST3 directly. It varies callback size between 128 frames and a repeating sequence of 47, 128, 97, 512, 64, 11 and 251 frames. Raw outputs are little-endian float32 stereo at 48 kHz. The last three printed fields for each side are uneven-schedule peak, RMS and maximum absolute difference from fixed scheduling. The comparison is deterministic within one build and host configuration. CPU or codec changes may affect low-order bits.

The player loops the original matched FLACs. Each has one constant gain adjustment and a 200 ms fade at the end. In pairs.json, initial and lufs are integrated LUFS, gain is dB, peak is linear true peak and difference is RMS of the waveform subtraction after matching. The latter includes phase and tuning changes. It does not measure preference or prove equal perceived loudness. The SHA-256 values identify the exact encoded files.

For the two revised plug-ins, callbacks.json measures the original and revised schedules separately. A passing dry Lilt control is silent on subtraction. The other three tests require peak difference below 0.000012, with both peak and RMS less than 0.5% of their former values. See the Manifold research review in PR #52 for interpretation.
