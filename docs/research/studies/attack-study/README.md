# S11 — Attack timing and stereo phase through paged WSOLA

The 896-frame guard kept a single detectable broadband attack at every target. A 96-frame guard often added a second attack. The cost of the wider guard was a local pitch change on sustained content. Both channels kept their relative phase in the stereo pilot test.

## Measured outcomes

All time units below are frames at 24 kHz. The two counts in each cell are **targets with multiple attacks / targets with none**.

| Processing                                            | Dovetail bodies (13) | Isolated strikes (75) | Mixed strikes (75) | Isolated onset median / worst |
| ----------------------------------------------------- | -------------------: | --------------------: | -----------------: | ----------------------------: |
| Plain WSOLA                                           |                1 / 4 |                 0 / 0 |              3 / 0 |                      92 / 479 |
| Guard, 896 radius + 312 fade                          |                0 / 0 |                 0 / 0 |              0 / 0 |                         0 / 1 |
| Guard, 96 radius + 64 fade                            |                4 / 0 |                20 / 0 |             47 / 0 |                       0 / 479 |
| Hermite varispeed                                     |                0 / 0 |                 0 / 0 |              0 / 0 |                         0 / 1 |
| Guard isolated attacks only, plain WSOLA on known bed |                    — |                     — |              0 / 0 |                             — |

The three source WAVs and six standard processed WAVs from the baseline comparison byte-matched Dovetail's preparation files. The original WAVs are mono. Stereo measurements below use independent two-channel probes.

- Three plain WSOLA misses were leading strikes at frame 0, where the first Hann half-window fades the signal up. The other was the bell at 15,000. The final bell showed two detections at −498 and −7. The 896 guard produced one at +14. Median strongest broadband detection error was 281 frames on the nine detected targets with plain WSOLA, then 17 across all 13 with protection. This differs from picking maximum waveform amplitude.
- Across isolated hits, mean energy during the 10 ms immediately before each mapped attack divided by the source attack's first 10 ms fell from 0.2000 to 0.01544. This includes early displacement and interpolation ringing. A 10 ms window misses many early copies, which is why the count uses a larger neighborhood.
- For the mixed test, constructing the bed separately and protecting only the known hit stem preserved 75 single attacks. Adding the input stems reconstructs the input mix to 1.79e−8 peak error. The bed is the generated chirp plus resonances. Its protected and plain renderings differed by 0.86–1.22 times the plain RMS away from unity. This is a controlled two-stem comparison. It assumes the original stems are available and makes no claim about automatic separation.

### Stereo and local pitch

An 829 Hz pilot has left/right amplitudes 0.48/0.30 and a fixed 0.73 radian phase lead on the right. The same marker positions are enabled with no impulses to isolate the effect on sustained sound. A separate antiphase stereo input cancels exactly in all 20 cases.

| Source advance per output frame | Plain phase RMS (degrees) | 896 guard phase RMS (degrees) | Excluded samples of 20,000 with guard | Guard interior pitch (cents) |
| ------------------------------: | ------------------------: | ----------------------------: | ------------------------------------: | ---------------------------: |
|                            0.67 |                  0.001108 |                      0.003734 |                                     7 |                      −693.35 |
|                            0.90 |                  0.001108 |                      0.003403 |                                     5 |                      −182.51 |
|                            1.00 |                  0.001108 |                      0.001108 |                                     0 |                         0.00 |
|                            1.10 |                  0.001108 |                      0.004204 |                                     0 |                      +165.06 |
|                            1.50 |                  0.001108 |                      0.002213 |                                     2 |                      +701.96 |

Guarded peak phase error stayed below 0.069°. Channel correlation was 0.74505–0.74526 for plain and wide-guard paths. The dry estimator floor is 0.001108° RMS. Adding a one-sample right delay measured 12.435° against a prediction of 12.435°. Median pitch error outside the wide guard stayed within 0.018 cents. The 96 guard reached 2.324° instantaneous phase error in a fast transition. The steady pilot is only one carrier and one stereo relationship. The result supports retaining the shared-channel search. It does not bound arbitrary stereo material.

For percussion, measure displacement before choosing a guard in source frames. A tight radius may preserve a misplaced WSOLA grain while inserting the intended attack. If a pitched bed must keep its tuning, route only the available attack stem through the wide guard. A full-mixture guard at high marker density spends much of its time playing at mapped rate.

## Terminal playback regression

A 24,000-frame deterministic noise clip at unity exposed a separate bug. The old scheduler clamped terminal grain starts to the last full 1,024-frame window. This replayed earlier content even with no time scaling.

| Plain WSOLA                               |   Before |    After |
| ----------------------------------------- | -------: | -------: |
| First error above 1e−6 in the second half |   23,042 |     none |
| Peak absolute sample error after startup  | 0.581347 |  2.98e−8 |
| Final 512-frame RMS error                 | 0.255898 |  3.82e−9 |
| Initial 512-frame RMS error               | 0.116663 | 0.116663 |

The change permits partial terminal grains with zero padding and skips the similarity search when the cursor reaches EOF. Existing overlap drains. It preserves the startup fade, so mark a leading strike explicitly when its timing matters. All recorded attack counts, onset and stereo measurements matched before and after. This comparison retains the original terminal behavior in before.json.

## Method and limits

- The native probe renders 59 sources through four settings using Manifold's stream worker. The page size is 509 frames, with nine slots and 64 pinned attack frames. Callbacks cycle through 1, 17, 32, 63, 128 and 511 frames. Each transport span prefetches before processing. No read errors, missed grains or starved frames are accepted. All 236 outputs contain exactly 24,000 finite frames, with common transport origin, gain policy and no post-alignment.
- Each synthetic rate has three marker offsets. Each offset carries five impulse/noise bursts, either alone or mixed with a chirp and decaying resonances. Separate controls use full varispeed and shorter guards. The wide and narrow guards use mapped Hermite inside their source-frame radii and fade back to ordinary WSOLA. They leave grain scheduling intact.
- Detect attacks in ±50 ms around each target with a 25-frame norm of the fourth difference. Require 8 ms below threshold to split groups. The threshold is 20% of the lower local broadband peak in the scaled dry and varispeed references, shared by all modes for that strike. Every monitored dry event counted once. A half-level duplicate 15 ms later counts twice, a tenth-level copy or 5 ms separation counts once. The JSON adds 12% and 30% sensitivity checks. Standard protection still has zero doubled or missed mixed targets at both thresholds. The detector is an engineering proxy for separated edges. Isolated onset uses the first absolute sample reaching 0.12, measured separately from each group's peak.
- Phase comes from the wrapped interchannel angle of two analytic signals with a 241-tap Blackman-windowed Hilbert filter. Skip 2,000 frames at each boundary and samples below 5% of either expected amplitude. Compute pitch from the left phase increment over two samples. Interior and exterior masks exclude fades and an extra half-filter on each side. The separate endpoint regression includes the excluded boundaries.
- The processing log times debug-build calls and excludes prefetch waits. It cannot establish real-time CPU cost. There is no blind listening score, phase-vocoder comparator or automatic separator in this focused test.

## Reproduce

Use Node 24, Rust and Cargo. Baseline 63a3e7cd includes paged WSOLA with transient metadata. For the corrected run apply the changes from d3266a2d to that checkout. The latter commit targets main independently, so it needs the paged-warp line for this comparison. Keep the two checkouts separate and use fresh build targets.

```sh
REPORT_PATH=before.json bash run.sh /path/to/baseline
bash run.sh /path/to/corrected
node witness.mjs
```

The optional second argument is a **new** audio directory for the generated WAVs and processing log. Otherwise output audio stays temporary. The script also accepts CARGO_TARGET_DIR. Re-score retained files with `node score.mjs /path/to/audio > results.json`. The witness checks the EOF correction and compares the two reports from the same machine. To inspect the guard failure, audition the stretch, locked, narrow and split versions of mix-67-0 at low volume. The generated test material is deterministic.
