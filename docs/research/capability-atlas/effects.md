# Dynamics, delivery levels and artificial rooms

Treat the control in seconds, the lookahead in frames, the detector domain, and the actual path to the output as separate promises. A compressor, a gate, a spectral ducking effect and a tail estimator all need dependable clocks. In this release a control can accept and return five seconds while the gain trace recovers in 208 ms.

## Bench and counterfactual

These probes exercise the pinned **Rust kernels** at a4fb43f8 in isolation with rustc 1.98.1 and optimization enabled. They bypass the graph, default DAW configuration, transport and device I/O. They require no music, samples or external crates.

```sh
d=docs/research/capability-atlas
t=$(mktemp -d)
for p in meter field decay; do
  rustc --edition 2024 -O "$d/$p.rs" -o "$t/$p" && "$t/$p"
done
sh "$d/decay-ab.sh"
```

[decay.rs](decay.rs) charges the compressor for 256 frames at full scale with a 0.01 ms attack. The default −12 dB threshold and 4:1 ratio give 9 dB of reduction. Drop to 0.01 amplitude and count samples until the absolute reduction in **dB** first crosses 9/e. Gate test uses a constant 1.0 programme and external key, attack 0.1 ms, hold zero, 1,024 opening frames then silence on the key. Here measure the **linear gain** distance from the −60 dB floor to 1/e of its initial distance. The test uses the last opening sample as its baseline. A floor-relative definition matters.

| Rate | Compressor requested 50 ms | 250, 1,000 and 5,000 ms each | Gate requested 120 ms | Gate requested 2,000 ms |
|---|---:|---:|---:|---:|
| 44.1 kHz | 50.000 | 226.712 | untested | untested |
| 48 kHz | 50.021 | 208.292 | 120.042 | 208.312 |
| 96 kHz | 50.000 | 104.146 | 104.156 | 104.156 |
| 192 kHz | 49.990 | 52.073 | 52.078 | 52.078 |

The [compressor factory](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-fx/src/pack/dynamics.rs#L55-L75) and [gate factory](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-fx/src/pack/dynamics.rs#L392-L414) offer long releases. [Compressor timing](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-fx/src/compressor.rs#L50-L106) and [gate timing](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-fx/src/noise_gate.rs#L22-L78) cap the per-sample retention at 0.9999. For retention a, the time constant in seconds is −1/(Fs ln a). That ceiling imposes roughly 10,000 samples independent of rate. The cause also applies to long attacks wherever the same helper is used. A faster offline bounce at a different rate can therefore change the groove of a sidechain patch.

[decay-ab.sh](decay-ab.sh) copies the necessary modules to a temporary tree and changes just those two maxima to 1.0. It removes that tree on exit. The measured 5 s compressor times became 5.0061, 4.9938, 4.9913 and 5.1341 s at ascending rates. The 2 s gate became 1.9939, 2.0053 and 1.9827 s at 48/96/192 kHz. This isolates the main cause. Merely lifting the cap leaves **2.68%** error in one long case and risks rounding the retention to exactly one for even longer times.

A stronger candidate is to calculate `k = −expm1(−1/(Fs·τ))` during preparation or parameter change and use `env += k·(target−env)`. Keep scalar state in double precision if the long-duration error budget warrants it. Explicitly define the instantaneous case and handle finite lower bounds. New acceptance target: within the larger of one sample and 0.5% over all legal values at the four rates, including reprepare and automation. Keep a reference legacy mode or version patches if the old pumping sound matters. Distinguish 1/e, time to 90%, linear amplitude and gain-reduction dB in the UI. See [Giannoulis, Massberg & Reiss](https://aes.org/publications/elibrary-page/?id=16354) for how placement of smoothing changes compressor behaviour.

## Build the detector once

[The actual compressor](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-fx/src/compressor.rs#L113-L211) chooses the maximum absolute channel, computes desired reduction above threshold, smooths it in dB once per frame, then applies linked gain to stereo. Keying needs both the sidechain control and an available input. With silent programme the detector can still follow a key. The [gate](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-fx/src/noise_gate.rs#L107-L158) closes around 0.63 times its opening level, has hold and linear gain smoothing. The [transient shaper](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-fx/src/transient_shaper.rs#L1-L30) uses relative separation of two envelopes. Don't infer a controllable knee from unused internal array slots. Inspect the public factory.

| Task | Existing path to try | Missing or uncertain behaviour | Fixture and negative control |
|---|---|---|---|
| Music under speech | send a separate key through high-pass and band-limit, feed compressor sidechain, explicitly enable it | listen to key without repatching, keep lookahead phase aligned, derive gain from loudness or RMS | sustained low drone and short high burst on key, key mute, then silent programme followed by a step |
| Split de-esser | [LR4 split](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-fx/src/multiband_split.rs#L1-L25), keyed dynamics on high band, sum all three | independently place detector and attenuated band, constrain attenuation, hear removed signal | band-limited noise alternating with matched-level tone, compare recombined bypass and processed side residual |
| Multiband upward lift | [three-band factory](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-fx/src/pack/dynamics.rs#L465-L492) exposes shared timing/ratios and three gain trims | per-band threshold, ratio, range, link and external key require a rack or extension | sweep dB input at fixed frequency then hold dB and sweep frequency across each crossover |
| Dynamic bell | measure an isolated band, map smoothed gain into [EQ8](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-spectral/src/eq8.rs#L1-L30) | stable modulation rate, one detector per band, threshold learning and bounded gain law | fixed resonance plus moving whistle, verify the other bands' gain and phase |
| Frequency-selective unmasking | compare STFT frames from key and programme | bin-wise reduction, cross-bin smoothing, confidence and phase-coherent resynthesis need a dedicated spectral path | two tones inside one wide bell, move one key across them, test reduction at each frequency separately |

A neutral LR4 recombination may preserve magnitude while rotating phase. At intermediate parallel mixes, compare a dry copy carried through matching allpasses to a raw bypass. Inspect [band processing](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-fx/src/multiband_dynamics.rs#L313-L388) and [gain law](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-fx/src/multiband_dynamics.rs#L443-L464). Quantify the first frame of a mix transition and allpass group delay around both corners. A pass at mix=0 alone proves little. [Pro-MB modes](https://www.fabfilter.com/help/pro-mb/using/processingmode) explain why phase, latency and pre-ringing are separate choices. [Pro-C sidechain](https://www.fabfilter.com/help/pro-c/using/sidechainsection) is a target for key filtering, linking and audition. [Pro-Q dynamic EQ](https://www.fabfilter.com/support/help-detail?alias=pro-q&url=using%2Fdynamic-eq) and [spectral dynamics](https://www.fabfilter.com/help/pro-q/using/spectral-dynamics) illustrate the audible distinction between moving a whole filter and suppressing local spectral excess. These manuals describe controls and outcomes. They are insufficient to reconstruct internal algorithms.

**Smallest shared addition.** A detector produces a calibrated scalar or stereo envelope and gain-reduction monitor. Select max, mean-square or independent detectors and blend toward linked gain before applying it. Make the domain, reference level, time convention, hold and hysteresis explicit. Include a silent key connection distinct from no key. A gain computer can implement hard/soft knee, maximum reduction, expansion and upward gain with a floor to avoid lifting numerical noise. Delay only the programme by declared lookahead and test the dry path. Use one reusable rust implementation under an existing combined node if crossing a graph control boundary would decimate the signal.

For a research spectral version, start with a 2,048-sample window and 512 hop at 48 kHz (23.44 Hz bins, 10.67 ms hop). Measure actual end-to-end latency with an impulse. Keep complex phase from the programme, estimate a local floor per bin from neighbouring log power, cap positive excess, smooth gains across time and frequency, apply the same mask to both sides by default. Normalize overlap-add with the actual window product. A unity mask must null against a latency-matched reference before subjective comparisons. Compare a 512-sample path for percussion and report ringing, pumping, stereo coherence, delta RMS and worst-window cost. Use [sampling](sampling.md) for what is already possible inside the existing spectral nodes.

## Loudness and true peak

[meter.rs](meter.rs) processes two 10-second sections of a dual-mono 1 kHz test sinusoid, once in each order. Inside every 100 ms hop it splits into chunks of up to 127, 128 or 4,800 samples. It asserts bit-for-bit pass-through. Read momentary loudness after the first four hops and convert back to proportional energy. For blocks above −70 LUFS find the mean, set a second threshold 10 LU below it, then recompute the mean of qualifying blocks. The K offset cancels in this transformation. See [ITU-R BS.1770-5, Annex 1, equations 4–7](https://www.itu.int/dms_pubrec/itu-r/rec/bs/R-REC-BS.1770-5-202311-I%21%21PDF-E.pdf#page=8).

| Order, peak dBFS | Integrated readback | Recomputed from the same M history | Included | Difference |
|---|---:|---:|---:|---:|
| −40 then −10 | −13.0425 | −10.1022 | 100/197 | −2.9403 LU |
| −10 then −40 | −10.1021 | −10.1021 | 100/197 | ≈0 LU |

All chunk choices reproduced these figures. This isolates **gating**, since [the filters](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-daw/src/loudness_meter.rs#L30-L85) and 400 ms energies are shared. It is not independent validation of the filters or a claim that reversing arbitrary music should preserve every block energy. [The running accumulator](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-daw/src/loudness_meter.rs#L298-L340) gates each arriving block against prior accepted data. It never removes previously quiet blocks after the threshold rises.

For export, keep the 10 Hz block energy trace off the audio thread. At 8 bytes each that is 288,000 bytes per hour plus metadata. Recompute both gates at finalization. A live preview could maintain a fixed histogram of counts and summed energies and label its finite bin error. Test material that straddles a threshold and label short incomplete programmes unavailable. Keep session reset, stop/resume, loop measurement and programme boundaries distinct. Use the [EBU equipment test set](https://tech.ebu.ch/publications/ebu_loudness_test_set) in a separate qualification pass. No certification is inferred here.

[Peak interpolation](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-daw/src/loudness_meter.rs#L230-L284) reads **−1.0721 dBTP** on repeated [a,a,−a,−a] at 48 kHz with a=1/√2. This is the sampled 12 kHz sinusoid at phase π/4 with continuous steady-state peak 1 and sample peak −3.0103 dBFS. Cubic interpolation recovers part of the difference. It disagrees with a second implementation already in this tree.

[field.rs](field.rs) sends the same pattern to [the limiter's interpolator](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-fx/src/limiter.rs#L30-L63), threshold −1 dB, 2 ms lookahead, makeup and clipping off, full wet. Last quarter-second of one second:

| True peak | Reported latency | Sample peak | Steady sinusoidal peak inferred from samples |
|---|---:|---:|---:|
| Off | 96 frames | 0.7071068 | 0.00000 dB |
| On | 102 frames | 0.6303133 | −0.99857 dB |

The last estimate assumes uniform settled scaling of this known phase pattern. Do not use that shortcut on arbitrary output. [The sliding maximum and cap](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-fx/src/limiter.rs#L289-L365) precede makeup, optional softening and parallel mixing. Decide which value is an absolute delivered ceiling, then measure **after** each of those stages and the final sample-rate conversion. A peak detector and oversampling the nonlinearity solve different problems. Compare [Pro-L true peak](https://www.fabfilter.com/help/pro-l/using/truepeaklimiting) and [oversampling](https://www.fabfilter.com/help/pro-l/using/oversampling). Test phase-swept near-Nyquist tones, isolated polarity flips, left-only impulses, nonzero makeup, wet/dry, bypass changes and a second independent reference filter. Document transient padding and the interpolation delay.

## Impulse responses and the actual room limit

The [file header and constants](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-fx/src/convolver.rs#L1-L35) disagree. The implementation has 256 × 256 taps including the direct head, FFT size 512. The [resource adapter](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-fx/src/pack/reverb.rs#L556-L579) uses slot 0 and STEREO_PCM, with the second metadata value rounded to four for true stereo. [Both loaders](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-fx/src/convolver.rs#L524-L594) truncate to capacity, zero non-finites and normalize when summed energy with the 0.5 factor exceeds 4. That rule can introduce a discontinuity in level across IRs with very close energies. Expose the applied normalization gain if calibration matters.

In [field.rs](field.rs), make a stereo IR with one left tap at frame k, excite with a stereo unit impulse, set full wet and inspect the left peak from k onward. Repeat at chunk sizes 128 and 4,096. Every load **returned success**. Results agreed.

| k, zero based | Tail reported | Peak near tap |
|---:|---:|---:|
| 255 | 256 | 0.876855 |
| 256 | 512 | 0.876855 |
| 16,383 | 16,384 | 0.876855 |
| 65,535 | 65,536 | 0.876855 |
| 65,536 | 65,536 | 0 |

The last audible index is 65,535, including the direct head. That allows 1.4861 s at 44.1 kHz, 1.3653 s at 48 kHz, 0.6827 s at 96 kHz. Even a valid file with its only reflection just over the cap can yield accepted silence. The [latency and tail getters](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-fx/src/convolver.rs#L658-L666) answer different questions. Zero initial latency says nothing about the retained duration.

A separate [matrix test](decay.rs) loads [LL,LR,RL,RR]=[0.1,0.2,0.3,0.4] at taps 0, 255, 256 and 513. Excite one input at a time. In every case L excitation produces (0.087686, 0.175371) and R produces (0.263057, 0.350742). R/L ratios 2 and 4/3 establish the route orientation across the [direct and partitioned paths](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-fx/src/convolver.rs#L223-L274). This is a working true-stereo kernel. Check whether a given importer preserves four channels before advertising the same at the UI.

**First useful change.** At prepare, return original rate, converted rate, source and retained frames, channel mapping, gain and truncation status. Offer reject, intentional crop with fade, or a prepared long-tail plan. Keep existing behavior explicit for old patches. Do not simply enlarge every instance's maximum.

**Long convolution experiment.** A six-second 96 kHz four-route IR is 576,000 frames and 9,216,000 bytes as f32 PCM before FFT buffers. At 256 samples that is 2,250 blocks. Start with a direct head, a short 256 tier, then staggered 1,024 and 4,096 tiers whose first taps are far enough in the future to finish before the deadline. Share immutable IR spectra across compatible nodes, retain separate input histories and cursors, account for each channel pair, stage swaps with old-tail draining. Compare CPU spikes as tiers coincide, memory during dual plans, tail correctness after a swap, and latency against a small direct convolution oracle. [Wefers and Vorländer on uniform partition tradeoffs](https://www.dafx.de/paper-archive/details/fWi-8K36aSnULRLT-W7z2A) give a baseline for comparing work and latency. The tier boundaries here are design hypotheses.

## Reverb you can build now and a decay curve you should measure

[Early reflections](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-fx/src/early_reflections.rs#L1-L23) provide custom tap tables, pattern crossfade, shape and wall filtering. [The adapter](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-fx/src/pack/reverb.rs#L375-L386) accepts TAP_TABLE. [The tank](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-fx/src/fdn_tank.rs#L38-L104) combines eight lengths, a pre-diffuser, per-line diffusion, warp, drifting modulation, width, ducking, inserts and freeze. [Scattering](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-fx/src/tank.rs#L112-L174) offers Hadamard, Householder and plate variants. [Shimmer](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-fx/src/shimmer.rs#L1-L18) incorporates aligned pitch feedback. Inspect the higher-level [reverb engine](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/packages/manifold/engines.js#L279-L423) and [dub delay](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/packages/manifold/engines.js#L451-L508) before proposing new monoliths.

The per-line [gain derivation](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-fx/src/fdn_tank.rs#L164-L202) uses 10^(−3d/T) for loop duration d and desired amplitude decay time T. Example: d=50 ms, T=2 s gives 0.841395. Orthogonal scattering preserves energy at that junction. The effective round-trip time can still change. An [internal allpass](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-fx/src/fdn_tank.rs#L460-L467) stores energy and introduces frequency-dependent delay. Base line durations scale with size while the internal allpass lengths are [prepared separately](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-fx/src/fdn_tank.rs#L230-L260). Fixed extra delay matters most in small rooms.

**Measurement.** Six seconds, 48 kHz, 0.01 dual-mono impulse, T=2 s, wet=1, both decay multipliers=1, modulation depth and drift=0, warp=0. Integrate squared stereo output backwards, normalize, least-squares fit the dB slope between −5 and −35 dB and extrapolate to 60 dB. See [decay time terminology](https://www.mathworks.com/help/audio/ref/rt60.html). This broadband test uses the whole wet output including any early energy and coloration. [Existing unit tests](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-fx/src/fdn_tank.rs#L711-L767) use endpoint crossings, including diffusion at size one. Here the interaction between controls is the question.

| Size | Diffusion | Hadamard | Householder | Plate |
|---:|---:|---:|---:|---:|
| 1 | 0 | 1.8817 s | 1.8920 s | 1.8908 s |
| 0.25 | 0 | 1.9009 s | 1.9047 s | 1.8967 s |
| 1 | 1 | 2.1442 s | 2.1706 s | 2.1518 s |
| 0.25 | 1 | 3.1811 s | 3.4351 s | 3.1706 s |

Baseline size 1/diffusion 0 matched at 127 and 128 frames to displayed precision. Worst corner here is +71.8%. This establishes an interaction. To isolate group delay, compare three builds with common delay lengths, fixed allpass lengths, size-scaled allpass lengths and an absorption correction fitted by octave. Measure EDT, late slope, fit residual, normalized echo density, interchannel covariance and a spectrogram. Avoid promising exact T60 for arbitrary nonlinear inserts, feedback above unity, or freeze. A musically valuable long bloom can be an explicit mode.

### Three listening experiments for a later panel

1. **Physical front, designed tail.** Use a short measured or synthetic early IR with the existing convolution head, then a low-level branch into the FDN. Compare serial and parallel at matched direct-to-reverberant energy and matched first reflection. Remove the direct impulse from the IR when mixing dry externally. [Live Hybrid Reverb](https://www.ableton.com/en/packs/hybrid-reverb/) provides the user-level precedent. Keep room routing as a device recipe.
2. **Pitched plate.** Compare pitch in a one-pass wet branch, inside an attenuated feedback insert, and the existing shimmer. Sweep up and down, then mute input. Track octave-spaced buildup, aliasing, early dry delay and tail growth for at least 30 seconds. [Valhalla's notes](https://valhalladsp.com/shimmer/ValhallaShimmerNotes.pdf) describe perceptual controls. Do not presume the same feedback network.
3. **Sparse diffuse tail.** Compare current diffusion to a seeded velvet-noise decorrelator at equal CPU and loudness. [Velvet-noise FDN](https://www.dafx.de/paper-archive/details/5QRu1GCO7Aix-Qn4LMJdrw), [FDNTB](https://www.dafx.de/paper-archive/2020/proceedings/papers/DAFx2020_paper_53.pdf) and [allpass FDN analysis](https://arxiv.org/abs/2007.07337) supply methods and counterexamples. Reject any cheaper configuration with audible isolated repeats or unstable narrow modes. Include a mono fold-down and a dry null. Neither external algorithm was benchmarked here.

The signal chain ends at a recorder or bounce. Read [host tail composition and recording](hosts.md) before setting a tail policy for the device, and [spatial](spatial.md) before assuming independently synthesized left and right reflections produce a head-tracked room.
