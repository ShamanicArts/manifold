# D04 and D05 · The last sample and the last conversion

There are two different ways to miss the largest excursion. A running meter can stop before its interpolation window reaches a transient. A later conversion can also change the peak even when the displayed sample maximum was accurate.

## D04 · An endpoint regression

Place a single −0.75 sample on either side and stop. The linear meter correctly reads 0.75. The held reading should be at least 20 log₁₀(0.75), or −2.499 dB. The previous meter could show −120 dB instead. In the last few frames the interpolator is still looking at the previous signal.

[PR #116](https://github.com/ShamanicArts/manifold/pull/116) includes the observed sample peaks immediately in the maximum. Future interpolated peaks may raise it further. The change uses the two existing block maxima. It appends no zeros between callbacks and changes no audio. To inspect every fractional point at EOF, still drain the filter with silence once at the actual end.

The [pack probe](terminal-peak.mjs) checks the unmodified stereo samples, per-side levels and held maximum. It covers both channels at 44.1, 48, 96 and 192 kHz, ten block lengths from 1 to 255, and each of the last twelve positions where available. On fd5c911e, 344 of 648 cases understated the hit. At 29ff00f5 and on the combined DAW pack at 00f7284e all 648 passed. The separate native regression also checks the hold after a drain and a hard reset.

## D05 · Delivery after the limiter

The [limiter fixture](delivery.rs) compiles against the selected checkout. It calls the real kernel with a −1 dB threshold, a 60 ms release and 2 ms of lookahead at 48 kHz. Audio latency is 96 samples for sample detection and 102 for true-peak detection. The right input stays silent. Full dry is checked sample for sample against delayed input. The bypass experiment moves the limiter mix to zero and back at source indices 2,400 and 5,800. It does not switch a DAW host's hard-bypass button.

The [driver](delivery.py) runs 69 cases. Seven configurations each see a 12 kHz sine at π/4, a single +1.5 impulse and an adjacent +1.5, −1.5 pair. A further 16 starting phases per frequency in steps of π/16 exercise 19.2, 21.6 and 22.8 kHz. Each case lasts 200 ms. Tones have 10 ms silence at each end with 20 ms raised-cosine ramps. Pulses start at sample 4,000. This padding separates the cases when converting them together.

FFmpeg 6.1.1 with SoXR precision 28 performs an external 48 → 44.1 kHz float conversion. The comparison uses two independent 16× reconstructions at each rate, SoXR and SWR with filter size 128 and cutoff 0.995. FFmpeg drains the converters at EOF. The first six numeric columns of [the CSV](delivery.csv) measure the centre 100 ms of tones and the entire transient windows. Values are dB relative to 1.0. They describe these particular filters and do not certify a standardized meter.

| Input and processing | 48 kHz sample | 48 kHz SoXR | 48 kHz SWR | 44.1 kHz sample |
|---|---:|---:|---:|---:|
| 12 kHz, sample detector | −3.010 | 0.000 | 0.000 | 0.000 |
| 12 kHz, wet, true peak | −4.007 | −0.997 | −0.997 | −0.997 |
| Same, soft amount 0.2 | −4.007 | −0.997 | −0.997 | −0.997 |
| Same wet signal with +3 dB makeup | −1.007 | +2.003 | +2.003 | +2.003 |
| 12 kHz, half dry | −3.495 | −0.484 | −0.484 | −0.484 |
| 12 kHz, moving to dry and back | −3.011 | −0.001 | −0.001 | −0.001 |
| 19.2 kHz at phase zero, wet | −1.000 | −0.564 | −0.564 | −0.566 |
| Adjacent opposite pulses, wet | −1.101 | −0.962 | −0.337 | −2.415 |

The 19.2 kHz line is the useful counterexample. Both reconstructions see an excursion roughly 0.44 dB above the nominal threshold before conversion. The delivered samples then expose it directly. On the short pulses and near Nyquist, the two reconstruction filters can disagree substantially. Even a reconstructed peak can be below a native sample when the reconstruction filters away high frequencies. Keep the native sample maximum in the measurement. Makeup, parallel mix and dry bypass deliberately change the signal after limiting.

The final three CSV columns cover the **whole** 44.1 kHz fixture, including edges. The driver takes the largest of sample and both reconstructed peaks, attenuates the entire fixture once by the excess over −1 dB and repeats all three scans on the scaled float PCM. It applied a trim to 30 of 69 fixtures. All 69 rechecks were at or below −1 dB within 0.0001 dB. The 19.2 kHz case needed −0.43450 dB. This is an offline comparison with an explicit delivery policy. It leaves the artistic controls and the running limiter unchanged. A codec, another conversion or a different reconstruction filter warrants a fresh measurement.

## Reproduction

Set `STUDY` to this directory in the research checkout. Run the commands from the code checkout. The measurements used 00f7284e, Rust 1.99.1, Node 24, Python 3.12 and the FFmpeg build above. Converters are external test tools. The scripts add no runtime dependencies or output audio files.

```sh
node "$STUDY/terminal-peak.mjs"
python3 "$STUDY/delivery.py" > delivery-run.csv
```

On the original fd5c911e checkout use `node "$STUDY/terminal-peak.mjs" --baseline` to report the misses without asserting zero. Compare the CSV numerically when using other resamplers or platforms.
