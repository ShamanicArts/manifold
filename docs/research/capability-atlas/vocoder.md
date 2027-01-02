# Channel vocoding, intelligibility and cross-synthesis

The same vocoder measurements recur after the core rebuild at G. See [the later checkpoints](checkpoint-g.md).

**A singer can stop, the synth can keep playing and the last sound can return when the mix knob comes back up.** In the measured graph a two-second excursion through fully dry brought back a release 40.43 dB louder than a continuously wet control. When both sources went silent together, a separate test found output 348 ms past a reported tail of zero. These are important performance problems before adding more bands or a new synthesis model.

This chapter examines the channel [`vocoder`](https://github.com/ShamanicArts/manifold/blob/a1fb05911a9045396d9eed15ac13f086281a6d28/packages/manifold/primitives.d.ts#L324-L325) at [F, a1fb059](https://github.com/ShamanicArts/manifold/tree/a1fb05911a9045396d9eed15ac13f086281a6d28). The similarly named [`phaseVocoder`](https://github.com/ShamanicArts/manifold/blob/a1fb05911a9045396d9eed15ac13f086281a6d28/crates/manifold-pack-spectral/src/phase_vocoder.rs#L1-L15) changes time or pitch by processing spectral peaks. [`pitchSyncMangler`](https://github.com/ShamanicArts/manifold/blob/a1fb05911a9045396d9eed15ac13f086281a6d28/packages/manifold/primitives.d.ts#L246-L251) supports pitch-synchronous waveform processing with a detected frequency. The channel vocoder takes two signals. One describes **how energy moves between frequency regions**. The other supplies most of the waveform that will sound. A small direct path also carries some original modulator audio.

**Reproduce.** From the F checkout run `node <path>/vocoder-probe.mjs` using [the probe](./vocoder-probe.mjs). Only Node built-ins and the checked-in Manifold files are required. Measurements used Node v22.23.4, spectral Wasm SHA-256 prefix `5b43c926d36b` and core `9770095eb0de`. The script uses generated numerical inputs. It runs the pack directly and repeats selected cases in public Device graphs. It reports observations and asserts setup and finite values. Exit status alone cannot qualify musical behaviour. The listener study below is a proposal. No speech recordings, hardware tests, listening scores or competitive sound rankings are implied.

## The actual signal path

[Catalog entry 150](https://github.com/ShamanicArts/manifold/blob/a1fb05911a9045396d9eed15ac13f086281a6d28/packages/manifold/catalog.generated.d.ts#L1311-L1318) exposes two stereo inputs, one stereo output and seven controls. [The adapter](https://github.com/ShamanicArts/manifold/blob/a1fb05911a9045396d9eed15ac13f086281a6d28/crates/manifold-pack-spectral/src/pack.rs#L1095-L1152) passes the carrier as input 0, modulator as input 1. The regression probe checks the freshly prepared targets before setting its test values.

| ID and control | Default and range | Behaviour traced in the kernel |
|---|---|---|
| 0 `formantShift` | 0, −12 to +12 semitones | Retunes carrier filters, leaving analysis frequencies fixed |
| 1 `attackMs` | 8, 1 to 80 ms | Rise coefficient when rectified band output exceeds its envelope |
| 2 `releaseMs` | 45, 5 to 400 ms | Fall coefficient otherwise |
| 3 `bandwidth` | 1, 0.3 to 2.5 | Changes Q on both banks and changes makeup gain |
| 4 `sibilance` | 0.25, 0 to 1 | Adds a high-passed mono copy of the modulator to both wet channels |
| 5 `level` | 2.2, 0 to 4 | Scales the carrier bank sum upstream of saturation |
| 6 `mix` | 1, 0 to 1 | Linear blend of unprocessed carrier and wet signal |

**Analysis.** The [inner loop](https://github.com/ShamanicArts/manifold/blob/a1fb05911a9045396d9eed15ac13f086281a6d28/crates/manifold-pack-spectral/src/vocoder.rs#L383-L415) forms `m = (mL + mR)/2`. For each band it takes the absolute value of a filtered sample and updates `e ← e + a × (abs(filtered m) − e)`. The [coefficient](https://github.com/ShamanicArts/manifold/blob/a1fb05911a9045396d9eed15ac13f086281a6d28/crates/manifold-pack-spectral/src/vocoder.rs#L244-L266) is `1 − exp(−1 / max(1, Fs × ms / 1000))` using the appropriate rise or fall time. This is a rectified, asymmetric follower. A sinusoid produces alternating samples above and below the running state. The attack knob therefore need not equal the step time of the complete audio output. No pitch estimate, note decision, voiced classifier, carrier normalization or explicit band gate participates in this calculation.

The [bank design](https://github.com/ShamanicArts/manifold/blob/a1fb05911a9045396d9eed15ac13f086281a6d28/crates/manifold-pack-spectral/src/vocoder.rs#L220-L242) uses 20 analysis centres. For index `k` from 0 to 19 the centre is `90 × (min(10000, 0.42 Fs) / 90)^(k/19)` Hz. At 48 kHz the ratio between centres is 1.28136, about 4.29 semitones. Q per section is `clamp(4.6 / bandwidth, 1.2, 18)`. Each channel uses [two identical cascaded biquads](https://github.com/ShamanicArts/manifold/blob/a1fb05911a9045396d9eed15ac13f086281a6d28/crates/manifold-pack-spectral/src/vocoder.rs#L33-L104) with the constant-peak bandpass form in the [Audio EQ Cookbook](https://www.w3.org/TR/audio-eq-cookbook/). One bank analyses the mono input. Two more independently filter the left and right carrier. That makes 120 second-order bandpass evaluations per active stereo sample, plus one high-pass and the followers. At 48 kHz the bandpass count alone is 5.76 million per second per instance. That counts operations. Actual CPU time remains unmeasured.

**Synthesis.** Multiply each carrier centre by `2^(shift/12)` and clamp to 50 Hz through `0.44 Fs`. Keep each envelope paired with its own band index. Although the file's [introductory comment](https://github.com/ShamanicArts/manifold/blob/a1fb05911a9045396d9eed15ac13f086281a6d28/crates/manifold-pack-spectral/src/vocoder.rs#L1-L9) describes remapping envelopes, the [actual update](https://github.com/ShamanicArts/manifold/blob/a1fb05911a9045396d9eed15ac13f086281a6d28/crates/manifold-pack-spectral/src/vocoder.rs#L233-L241) moves the destination resonances. A fixed filter bank reading a shifted vector of amplitudes is a distinct design. Retuning changes phase, bandwidth in Hz, edge behaviour and the state of ringing filters. A sparse carrier may have very little energy where the shifted bank now listens.

For each channel sum `filteredCarrier[k] × e[k]` and scale by `level × clamp(2.8 / sqrt(bandwidth), 1.8, 4.8)`. Add `0.45 × sibilance × highpass(m)`. The [second-order high-pass](https://github.com/ShamanicArts/manifold/blob/a1fb05911a9045396d9eed15ac13f086281a6d28/crates/manifold-pack-spectral/src/vocoder.rs#L107-L152) is set to 5 kHz, subject to a rate-dependent upper bound. Pass that sum through [`fast_tanh`](https://github.com/ShamanicArts/manifold/blob/a1fb05911a9045396d9eed15ac13f086281a6d28/crates/manifold-node/src/dsp_math.rs#L147-L156), a rational approximation that saturates at ±1 for inputs beyond ±3. The dry signal bypasses this nonlinearity. Applying equal gain to both inputs can nearly square a level change in the small-signal carrier path, while the direct high-pass path scales once. Linear blend position cannot guarantee constant apparent loudness.

**Control timing.** [Reset](https://github.com/ShamanicArts/manifold/blob/a1fb05911a9045396d9eed15ac13f086281a6d28/crates/manifold-pack-spectral/src/vocoder.rs#L282-L296) clears filters and envelopes, copies target controls to running values and redesigns bands. Normal processing uses [a 12 ms smoothing coefficient](https://github.com/ShamanicArts/manifold/blob/a1fb05911a9045396d9eed15ac13f086281a6d28/crates/manifold-pack-spectral/src/vocoder.rs#L184-L216). Mix, level and sibilance advance per sample. [Bandwidth and shift](https://github.com/ShamanicArts/manifold/blob/a1fb05911a9045396d9eed15ac13f086281a6d28/crates/manifold-pack-spectral/src/vocoder.rs#L367-L386) advance over groups of up to 32 samples, beginning afresh each invocation. They can trigger coefficient reconstruction when the cached target differs by over 0.001. Attack and release setters update the detector coefficients directly. The node's zero declared algorithmic latency is compatible with causal sample processing. A resonant filter and follower still take time to respond.

## What can get through without a carrier?

**Measured.** Except where indicated, use 48 kHz and 128-frame calls, freshly configured and reset instances, 0.2-peak 1 kHz tones on both channels, fully wet. Read RMS over the final 4,800 samples of 14,400. A zero in this table is digital silence in the fixture.

| Input and setting | Left RMS | Right RMS | What this distinguishes |
|---|---:|---:|---|
| Active carrier, silent modulator | 0 | 0 | A sustained carrier alone is gated |
| Both inputs identical, sibilance off | 0.059692 | 0.059692 | Reference transfer |
| Left-only modulator, sibilance off | 0.029882 | 0.029882 | One side contributes half before analysis |
| Opposite polarity modulator, default sibilance | 0 | 0 | Complete cancellation before analysis and high-pass |
| Left-only carrier, sibilance off | 0.059692 | 0 | The synthesis channels are independent |
| Opposite polarity carrier, sibilance off | 0.059692 | 0.059692 | Peak L−R was 0.16869, so equal RMS hides polarity |
| Silent carrier, 1 kHz modulator | 0.000593 | 0.000593 | High-pass rejection is finite |
| Silent carrier, 8 kHz modulator | 0.015035 | 0.015035 | Direct high end is audible in principle |
| Active carrier, 8 kHz modulator, level zero | 0.015035 | 0.015035 | Level excludes the bypass |
| Same with sibilance also zero | 0 | 0 | Both contributions closed |
| Mix zero, active carrier and 8 kHz modulator | 0.141421 | 0.141421 | Dry returns the carrier |

A 50 ms burst of first-differenced pseudorandom noise feeding only the modulator gave burst RMS 0, 0.009025 and 0.036071 at sibilance 0, 0.25 and 1. A steady 8 kHz sine also passes. A listener can hear treble from a cymbal, room noise or breath even when no keys are held. No unvoiced decision is necessary to open that path. For a device that promises a hard mute, place a final gain after the complete processor. For a synth-only timbre, set sibilance to zero and try a separate noise excitation. Both choices can be useful.

**An unplugged lead has a specific meaning.** [The Rust function](https://github.com/ShamanicArts/manifold/blob/a1fb05911a9045396d9eed15ac13f086281a6d28/crates/manifold-pack-spectral/src/vocoder.rs#L392-L400) can use the carrier as its own modulator if the optional modulator argument is absent. But [the graph](https://github.com/ShamanicArts/manifold/blob/a1fb05911a9045396d9eed15ac13f086281a6d28/crates/manifold-core/src/graph/execute.rs#L416-L432) supplies silence for an unconnected source and [fills both input planes](https://github.com/ShamanicArts/manifold/blob/a1fb05911a9045396d9eed15ac13f086281a6d28/crates/manifold-core/src/graph/execute.rs#L1271-L1275). [`input_audio`](https://github.com/ShamanicArts/manifold/blob/a1fb05911a9045396d9eed15ac13f086281a6d28/crates/manifold-node/src/custom_node.rs#L793-L801) checks the declared signal kind and port count. It can return present silent buffers. In the headless Device graph a carrier-only connection produced zero RMS, while explicitly connecting the same audio to both ports produced 0.059692. Wire both inputs when designing a self-vocoder.

## Where the sound disappears between bands

The [existing Rust test](https://github.com/ShamanicArts/manifold/blob/a1fb05911a9045396d9eed15ac13f086281a6d28/crates/manifold-pack-spectral/src/vocoder.rs#L459-L494) excites the modulator at 400 Hz and compares carriers at 400 and 3,500 Hz. That checks rejection over a large separation. A practical voice can travel through gaps much smaller than that. The next experiment scans the actual centre frequencies and tests what happens between two of them.

**Measured.** Set sibilance to zero. Use a 0.1-peak sine on the modulator and left carrier, sweeping one centre per render. Put the next higher centre on the right carrier. Measure steady RMS separately. Also move both modulator and carrier together to the geometric midpoint of centres 9 and 10, 948.68 Hz between 838.08 and 1,073.88 Hz. The midpoint column references the output at centre 9. The adjacent column gives the range across all 19 higher neighbours relative to their matching left channels. All 20 synthesis filters are active throughout. These end-to-end ratios reflect the complete bank.

| Bandwidth | Matched RMS at 838.08 Hz | Midpoint change | Adjacent carrier range |
|---:|---:|---:|---:|
| 0.3 | 0.061974 | −42.74 dB | −53.56 to −40.43 dB |
| 1 | 0.034833 | −23.82 dB | −23.30 to −18.12 dB |
| 2.5 | 0.022596 | −1.96 dB | −4.51 to −2.77 dB |

There is a real tradeoff between separation and smooth coverage. Narrow settings yield emphatic pitches that come and go as a sound moves. Wide settings give the carrier more chances to be heard, including energy from neighbouring regions. A single gain correction can equalize levels at chosen centres but cannot repair every dip. The test moves **both** input frequencies together, so a voice singing over an unrelated chord need not show this precise loss.

### Independent calculation of the midpoint

A useful counterfactual is to retain each band's response magnitude but remove its phase. Let `Hk` be the **complex** response of the two cascaded sections in channel k at the test frequency. For a common weak steady sine on both inputs, the settled follower level is approximately proportional to `|Hk|`. Treat it as constant over one carrier cycle and approximate the output saturation as linear. Then the predicted amplitude is proportional to `|sum over k of (|Hk| × Hk)|`. With phase removed the reference becomes `sum over k of |Hk|²`. The probe's `diagonalModel` evaluates both from the centre frequencies and Q without reading the kernel's filter state.

| Bandwidth | Measured midpoint | Complex prediction | Magnitudes alone |
|---:|---:|---:|---:|
| 0.3 | −42.74 dB | −42.75 dB | −41.59 dB |
| 1 | −23.82 dB | −23.82 dB | −8.72 dB |
| 2.5 | −1.96 dB | −1.95 dB | −0.29 dB |

At default width about 15 dB separates the magnitude-only estimate from the complex result. Carrier paths partly cancel. At the narrow setting much of the loss already exists in the magnitudes. This explains why adding makeup gain or widening only the detector fails to address every case. The calculation is a steady small-signal approximation for this fixture. It makes no prediction about intelligibility or phase during fast retuning.

### Formant shift moves the preferred excitation

Keep the modulator at centre 9 and separately supply three possible carrier frequencies. Each entry is output RMS. All signals have 0.1 peak and the direct high-pass is closed.

| Shift | Carrier 419.04 Hz | Carrier 838.08 Hz | Carrier 1,676.16 Hz |
|---:|---:|---:|---:|
| −12 | 0.034759 | 0.000970 | 0.000238 |
| 0 | 0.000967 | 0.034833 | 0.000963 |
| +12 | 0.000239 | 0.000962 | 0.034818 |

The preferred carrier region moves by an octave. This does not demonstrate pitch transposition of the waveform. With a single weak carrier and slowly varying followers the output mostly retains that carrier frequency. With richer sources the retuned filters select **different pre-existing components**. Envelope variation and saturation can add sidebands and harmonics, which is why an exact spectral-support guarantee would be too strong.

At 32 kHz and +12 semitones, centres 18 and 19 both reach the 14,080 Hz synthesis ceiling. Holding the carrier there and moving the modulator from 7,804 to 10,000 Hz produced RMS 0.03806 and 0.03815. At 48 kHz those filters can land at different frequencies and the same trial produced 0.00722 and 0.00100. The lower edge also has a floor. At a requested −12 semitones the first centre seeks 45 Hz and is limited to 50 Hz. Explicit edge choices include suppressing destinations beyond the supported range, merging their gains with a normalization rule, or preserving these clamps for compatibility. Test each with a sweep through the boundary.

## What the player hears when a note ends

**Measured attack and decay.** Start both 0.06-peak tones together, stop the modulator after one second and keep the carrier playing. Use the last 100 ms before cutoff as the RMS reference. Record the start of the first whole-cycle bin reaching 63.2% on attack or falling below 36.8% on release. Bins are 1 ms at 1 kHz and 5 ms at 200 Hz. Sibilance is zero.

| Tone | Attack / release settings | Measured rise / fall |
|---|---|---|
| 1 kHz | 1 / 5 ms | 5 / 8 ms |
| 1 kHz | 8 / 45 ms | 14 / 47 ms |
| 1 kHz | 80 / 400 ms | 118 / 402 ms |
| 200 Hz | 8 / 45 ms | 25 / 60 ms |

The lower band takes longer to build and decay. Both the detector and synthesis filters store energy. For percussive cross-synthesis, compare the consonant and bass attacks separately before shortening every detector. Fast tracking can imprint more of the modulator's fine structure onto the carrier.

**Fully dry freezes history.** Use a 1 kHz carrier and modulator at 0.2 peak, 400 ms release, sibilance off. At 0.25 s turn off the modulator and take mix to zero, at 2.25 s return to fully wet. Keep the modulator silent. Compare the last 250 ms of a 2.75 s render to leaving the mix wet throughout.

| Path | Continuous wet RMS | Return from dry RMS | Excess |
|---|---:|---:|---:|
| Direct Wasm node | 0.00018693 | 0.01963371 | +40.43 dB |
| Public effect, oscillator level 0.2 | 0.00013218 | 0.01388446 | +40.43 dB |

The public graph's oscillator has a different per-channel level. Compare within each row. [Once target and current mix reach the dry threshold](https://github.com/ShamanicArts/manifold/blob/a1fb05911a9045396d9eed15ac13f086281a6d28/crates/manifold-pack-spectral/src/vocoder.rs#L315-L320), the code copies the carrier and returns before advancing envelopes or filter states. This is different from letting the processor run behind an external fader. Changing only direct invocation size from 128 to 127 produced zero sample difference in the steady trial, peak absolute difference 0.000406 for a moving shift and 0.018443 for the dry excursion. The first call to take the shortcut depends on the callback boundary. The measurements isolate the combined result of the branches, without assigning a precise share to any one state variable.

**Silence can skip the mix ramp.** With a silent modulator and live carrier, move wet to dry at sample 4,813 near a crest. The direct node jumped from zero to 0.198289 in one sample. Public graph samples 4,812–4,814 were `[0, 0.1402115, 0.1366026]`. An always-dry reference produced `[0.1414214, 0.1402115, 0.1366026]`. [The silent branch](https://github.com/ShamanicArts/manifold/blob/a1fb05911a9045396d9eed15ac13f086281a6d28/crates/manifold-pack-spectral/src/vocoder.rs#L322-L364) copies the target mix immediately and applies the new dry gain to the whole span. An inaudible modulator does not imply the dry carrier can safely change gain instantaneously.

**Stopping both inputs is a different test.** Feed identical 0.2-peak tones for half a second then zero both input pairs, keep processing for two seconds with sibilance zero. The [adapter](https://github.com/ShamanicArts/manifold/blob/a1fb05911a9045396d9eed15ac13f086281a6d28/crates/manifold-pack-spectral/src/pack.rs#L1095-L1116) inherits [a tail equal to declared latency](https://github.com/ShamanicArts/manifold/blob/a1fb05911a9045396d9eed15ac13f086281a6d28/crates/manifold-node/src/custom_node.rs#L970-L983). The raw Wasm exports returned zero for both. Tail offsets below are relative to the first silent input sample, with offset zero included.

| Tone and bandwidth | First 10 ms of tail RMS | Last absolute sample over 0.0001 | Last over 0.000001 |
|---|---:|---:|---:|
| 90 Hz, 0.3 | 0.24918 | 16,710 | 23,886 |
| 90 Hz, 1 | 0.13649 | 6,040 | 8,762 |
| 1 kHz, 1 | 0.02947 | 750 | 3,294 |

At 48 kHz the first case still exceeds 0.0001 after 348 ms. This matters to any renderer or voice scheduler trusting the tail declaration. Actual truncation depends on the host and whether it continues to process the graph. The finite test cannot establish a universal upper bound.


## Can a carrier distinguish two vowel-like shapes?

**Measured with synthetic sources.** Construct a 100 Hz harmonic series up through 4 kHz with deterministic quadratic phases. Shape the amplitudes with two Gaussians at 500 and 2,300 Hz for A, then 800 and 1,200 Hz for B. Use standard deviations of 95 and 160 Hz and relative peak weights of 1 and 0.8 respectively. Excite the bank with a 500 Hz sine, an equal-amplitude harmonic series, then the same series weighted by inverse harmonic number. Match every input individually to RMS 0.10, turn off sibilance and leave other controls at default.

The final four columns give the level of three harmonics centred on each labelled frequency, relative to total output RMS in dB. The probe projects onto sine and cosine pairs at each centre and ±100 Hz over the last 100 ms of a 300 ms render. It sums powers within each group. Components outside those groups still count toward total level. A and B are convenient labels for contrasts, with no claim that either sounds like any particular vowel.

| Carrier | Shape | Output RMS | 500 Hz | 800 Hz | 1,200 Hz | 2,300 Hz |
|---|---|---:|---:|---:|---:|---:|
| Single | A | 0.03242 | 0.00 | −61.42 | −69.26 | −78.82 |
| Single | B | 0.00392 | 0.00 | −42.06 | −56.90 | −63.60 |
| Flat | A | 0.01539 | −8.33 | −17.30 | −24.98 | −2.65 |
| Flat | B | 0.00978 | −13.19 | −4.81 | −5.85 | −24.72 |
| Tilted | A | 0.00726 | −1.34 | −13.99 | −26.27 | −9.36 |
| Tilted | B | 0.00493 | −8.64 | −3.24 | −7.09 | −32.04 |

The sine mostly communicates the change as an 18.3 dB difference in output level. With equal-amplitude partials the two strongest windows follow the two selected peaks in both cases. The tilted series still transports the contrast, but on A the higher peak goes from dominating by 5.68 dB to trailing by 8.02 dB. Matching broadband input RMS leaves an almost 14 dB change in the balance between these two regions. An audition patch should expose the carrier spectrum and include a bright, dense reference before anyone judges the quality of the analysis.

## How other designs spend their complexity

These are source and manual comparisons. No other manufacturer's DSP ran in the bench above.

### Two implementations with different answers to formant shift

**Mutable Instruments Warps.** Its [20-band definition](https://github.com/pichenettes/eurorack/blob/f4cfa7697095a28d292bff758beb51deb49b5a86/warps/dsp/filter_bank.h#L42-L47) makes it a useful comparison at the same nominal count. The [bank implementation](https://github.com/pichenettes/eurorack/blob/f4cfa7697095a28d292bff758beb51deb49b5a86/warps/dsp/filter_bank.cc#L49-L130) divides work across three rate groups. It uses decimation, delays that account for rate-conversion timing, low-pass and high-pass edges and cascaded state-variable sections through the interior. That design can devote fewer operations per second to low-frequency channels, at the price of conversion filters, buffering and alignment work. A costing comparison needs to include all three.

The [vocoder loop](https://github.com/pichenettes/eurorack/blob/f4cfa7697095a28d292bff758beb51deb49b5a86/warps/dsp/vocoder.cc#L65-L128) varies follower speed with band and rate. It can freeze at the extreme of the release control. Its [follower](https://github.com/pichenettes/eurorack/blob/f4cfa7697095a28d292bff758beb51deb49b5a86/warps/dsp/vocoder.h#L65-L83) maintains peak information separately. The shift path blends local envelope information with interpolated peak information from other channels, handles the upper boundary, ramps gains across a block and limits the result. Moving excitation across a fixed set of synthesis responses invites a different performance gesture. Hold a vowel, sweep which bands receive it, then release back into live input. The cost is that a shifted destination between two bands has to be represented by a mixture. Calibration must include the time alignment of those two bands and what their phases do to the sum.

**Voclib.** The [bank initializer](https://github.com/blastbay/voclib/blob/ffccd73b84e2a41b1f06d85ea703fd481ae8c9bb/voclib.h#L349-L402) offers a related family to Manifold's approach. Its geometric design starts at 80 Hz with a nominal upper edge limited by 12 kHz and sample rate. A multiplier moves the synthesis centres and a configurable cascade depth sets selectivity. [Processing](https://github.com/blastbay/voclib/blob/ffccd73b84e2a41b1f06d85ea703fd481ae8c9bb/voclib.h#L528-L550) shares the analysed envelope across optional stereo synthesis channels. The [rectifier and smoother](https://github.com/blastbay/voclib/blob/ffccd73b84e2a41b1f06d85ea703fd481ae8c9bb/voclib.h#L323-L347) use four smoothing stages and a coefficient derived from `0.01^(1/(T Fs))`. A one-stage exponential that retains 1% after T would retain about 37% at T/4.605. Four stages together have a different step response again. Manifold additionally uses different rates on rising and falling samples. Compare actual 10–90% rise, residual ripple at twice the input frequency and time to −40 dB under equal drive before comparing numerical knob settings.

Both codebases offer design references. Preserve independent implementations and review the licences of the pinned files and any dependencies before adopting code or coefficient tables.

### Features a player can hear and save

| Primary reference | Observable choice | Useful distinction for Manifold |
|---|---|---|
| [Ableton Live 12, Vocoder §30.42](https://www.ableton.com/en/live-manual/12/live-audio-effect-reference/) | Mono, stereo carrier under mono analysis, or independent L/R processing. Options include pitch tracking, enhancement, per-band thresholding and an unvoiced generator with sensitivity and speed controls. | The current shared detector suits a wide synth under a single microphone. Dual analysis could retain a stereo percussion source that cancels on summing. Expose that choice before automatically widening anything. |
| [Logic Pro EVOC 20 PS, unvoiced detection](https://support.apple.com/en-kw/guide/logicpro/lgsifc368933/mac) | The detector can select noise, synth plus noise or the original unvoiced signal. High sensitivity risks treating voiced portions as unvoiced. | Separate the decision from the sound it selects. Let a performer monitor the detector and route only generated noise when the original microphone must stay out of the mix. |
| [Korg microKORG2 Owner’s Manual, vocoder and FILTER BAND](https://cdn.korg.com/us/support/download/files/40ef30f2b33a3cbf732597dac77a5584.pdf?response-content-disposition=inline%3Bfilename%2A%3DUTF-8%27%27microKORG2_OM_En1.pdf&response-content-type=application%2Fpdf%3B#page=40) | Sixteen carrier bands with individual pan and level. An envelope hold can become part of the saved program. | A deliberate snapshot should have an owner, a recall policy and an audible release gesture. Store a calibrated amplitude vector separately from resonator histories. |

### Three meanings of spectral cross-synthesis

[Csound `pvsvoc`](https://csound.com/docs/manual/pvsvoc.html) offers envelope transfer with a cepstral coefficient count, another source's frequencies and a depth control. That creates a distinct knob for how much fine harmonic structure enters the shape. [Csound `pvscross`](https://csound.com/docs/manual/pvscross.html) combines amplitudes from compatible spectral streams with weights while retaining the first stream's frequencies. [SuperCollider `PV_MagMul`](https://doc.sccode.org/Classes/PV_MagMul.html) multiplies magnitudes while retaining the first phase. Where either magnitude vanishes the product vanishes too. Two sources with interleaving spectral lines can almost extinguish each other under multiplication while a broad envelope transfer can keep the carrier audible.

For an FFT experiment, keep carrier phase and estimate a smoothed log-magnitude envelope from each source with an explicit floor. Multiply the carrier by a bounded exponential of the difference between envelopes times depth. Smoothing, floors and gain caps determine how much a nearly empty carrier region is boosted. At zero depth the reference is the delayed carrier reconstructed through the same analysis and synthesis windows. Check impulse delay, overlap normalization, circular frame boundaries, stereo phase and silence before assigning a mix knob. A centred frame also needs future samples. Measure total round-trip latency against [the time-processing experiments](./sampling.md) and align dry audio before comparison. This is a proposed additional mode with distinct latency and state requirements.


## Two instruments worth trying with present ports

**Consonants under keyboard control.** Route the microphone exclusively to the modulator. Start with a dense pitched carrier and mix in [noise](https://github.com/ShamanicArts/manifold/blob/a1fb05911a9045396d9eed15ac13f086281a6d28/packages/manifold/primitives.d.ts#L220-L221) **before** the vocoder. For a hard key-up, use a keyboard envelope on [a final modulated gain](https://github.com/ShamanicArts/manifold/blob/a1fb05911a9045396d9eed15ac13f086281a6d28/packages/manifold/primitives.d.ts#L206-L207) and disable direct sibilance. Give the player separate pitched-carrier level, noise and brightness controls. For an auto-pitch variation, use [`pitchDetector`](https://github.com/ShamanicArts/manifold/blob/a1fb05911a9045396d9eed15ac13f086281a6d28/packages/manifold/primitives.d.ts#L244-L245) on the clean mic, map its frequency to the carrier's tuning units and blend toward noise when confidence falls. A periodicity gate alone cannot tell a consonant from a pause or a noisy room. Add an energy condition and listen to the control in isolation. First compare the exact same input with noise always on, confidence-controlled noise, and direct sibilance. Check whether a cymbal alone opens any branch. This is a patch proposal, distinct from a dedicated voiced detector.

**Four-band vowel memory.** Split a source into four [SVFs](https://github.com/ShamanicArts/manifold/blob/a1fb05911a9045396d9eed15ac13f086281a6d28/packages/manifold/primitives.d.ts#L308-L309) with [bandpass mode 1](https://github.com/ShamanicArts/manifold/blob/a1fb05911a9045396d9eed15ac13f086281a6d28/crates/manifold-core/src/lib.rs#L69-L83), initially at 350, 800, 1,600 and 3,200 Hz. Drive four [envelope controls](https://github.com/ShamanicArts/manifold/blob/a1fb05911a9045396d9eed15ac13f086281a6d28/packages/manifold/primitives.d.ts#L92-L93) with those outputs. Normalize them to 0–1 before [sample and hold](https://github.com/ShamanicArts/manifold/blob/a1fb05911a9045396d9eed15ac13f086281a6d28/crates/manifold-core/src/cv_utilities.rs#L109-L125). Capture all four on one edge. Use [matrix routes](https://github.com/ShamanicArts/manifold/blob/a1fb05911a9045396d9eed15ac13f086281a6d28/crates/manifold-pack-synth/src/mod_matrix.rs#L334-L371) to send them to the gains of four corresponding filtered carrier bands. Start with one-to-one routing. Rotate the high pair only, then crossfade the captured controls back into live ones. This exposes the held shape to editing and keeps the bottom band stable while the articulation moves. The four SVF channels have different responses from the built-in cascaded filters. Save explicit captured values as patch state if recall is required. The existence of runtime hold registers alone gives no persistence guarantee.

## How to test intelligibility separately from character

[Shannon and colleagues](https://pubmed.ncbi.nlm.nih.gov/7569981/) observed substantial sentence recognition with very few channels of amplitude-modulated noise in their task. [The shifted vowel experiment](https://pubmed.ncbi.nlm.nih.gov/10089611/) tested 4, 8 and 16 channels and shows that resolution and frequency displacement both matter. [Stone, Füllgrabe and Moore](https://pubmed.ncbi.nlm.nih.gov/19894794/) studied compression in the presence of competing speech. The effects depended on envelope cues and channel count. Those experiments used specific signals, listeners and tasks. None measures this processor, establishes a universally sufficient band count or predicts a safe artistic range for its shift knob.

A credible device study should keep two scores. One asks whether the listener recovers the intended words. The other asks whether the result is useful as an instrument.

1. Record consenting speakers across ranges and accents using new, unfamiliar short utterances. Include isolated consonant–vowel contrasts, plosive onsets, brief fricatives, steady sustained vowels and phrases mixed with a separately controlled competing voice. Reserve speakers and utterances for a held-out comparison. Keep synthetic fixtures separate.
2. Randomize conditions within listener with counterbalanced lists. Avoid teaching a participant a phrase by replaying it through every algorithm. Include a dry baseline, an unprocessed carrier control and a direct-path-only control. Blind algorithm identity and match playback loudness while retaining pre-match output levels and peaks. Score quiet and competing conditions separately.
3. Compare flat and tilted carriers at equal drive, then vary bandwidth, release and shift one at a time. Compare identical settings with sibilance off, direct and detector-driven. Report exact keyword accuracy, consonant and vowel confusion matrices, false activations during gaps, attack timing and confidence intervals resampling speakers and listeners. Predeclare the smallest useful difference and choose listener count from pilot variability.
4. Ask musicians separately about articulation, tonal continuity and the usefulness of held shapes under live playing. Include rehearsed sweeps and repeated hard mutes. Log round-trip onset, peak processing time, dropouts and level excursions under the same event trace. A design that wins only when recognizable dry speech passes through should be labelled as a hybrid. Preserve the option for an intentionally opaque sound.

## Four decisions and falsifiable tests

* **V01 · Repair the dry transition.** For a transparent mix, keep analysis, filters and smoothing running behind the dry gain. If a cheaper bypass is required, define a separate explicit reset and fade policy. In the silent-modulator crest fixture the first dry contribution should be close to `1 − exp(−1/576)` times the dry reference under a 12 ms ramp at 48 kHz. Compare the dry-return history to a continuously processing instance with the same external fade, targeting maximum absolute sample error below 0.00001. Repeat at 127 and 128 frames with the same switch samples.
* **V02 · Extend excitation and output control.** Preserve the existing level and direct path for old programs. Offer explicit off, direct and generated consonant modes plus a post-blend master. Confirm digital silence after the master mute settles with loud treble on the modulator. In a generated-only mode test an isolated deterministic impulse against the direct high-pass reference with the generator muted. Any surviving direct signal requires explanation. Publish detector false positives and word scores alongside the mode.
* **V03 · Study continuous spectral coverage.** Sweep at least 32 points per interval with carrier and modulator together, then hold one fixed, then try the two harmonic profiles. Compare the present cascade to a phase-compensated bank and a fixed bank with envelope interpolation. A proposed smooth mode should target at most 6 dB loss at midpoints while still attenuating adjacent carriers by 10 dB or more through the central octaves. Publish both curves, additional delay and CPU. A failed tradeoff is useful evidence for keeping separate continuous and selective modes.
* **V04 · Repair the tail declaration.** Stop both inputs after excitation near each edge and at resonance. Vary rate, bandwidth, tuning, release and switch position. Choose a documented quiet threshold and bounded drive, derive a conservative bound from the slowest filter and envelope states or expose a dynamic drain rule. Verify by rendering well past the advertised end with zeros and checking every subsequent sample. Include the 90 Hz narrow case in host export tests. A carrier that is still playing belongs in a separate envelope-decay test.
