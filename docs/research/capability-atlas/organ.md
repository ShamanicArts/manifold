# Building an organ from shared oscillators, key contacts and moving speakers

The G recheck clears the first stereo chorus split. The sine-bank level step remains. See [the later checkpoints](checkpoint-g.md).

**A useful first experiment needs just one oscillator, two keys and two switches.** Route the 4′ contact of one key and the 8′ contact an octave above to the same sine source. Strike the second key half a cycle after the first. With equal linear gains and both switches closed the component should double. Release either key and it should return to its original amplitude without changing phase. Resetting an oscillator on each strike can instead cancel the component. This tiny test distinguishes two different instrument architectures before anyone builds a drawbar panel.

Manifold already supplies a convincing starting spectrum, additive synthesis, control-rate and audio-rate building blocks, and several ways to make a signal move. The main opportunity on [snapshot F](https://github.com/ShamanicArts/manifold/tree/a1fb05911a9045396d9eed15ac13f086281a6d28) is to separate the lifetime of a sound source from the lifetimes of all the keys and buses that tap it. The test also exposes two problems worth addressing independently of any instrument project. A partial edit can halve a sustained signal in one sample. Splitting a running chorus into separate left and right parameter sets can discard the right delay history.

This study concerns reusable library behaviour. The measurements below use synthetic signals in the three packaged Wasm modules. Descriptions of other instruments come from primary documentation or pinned implementations. The proposed maps, thresholds, workloads and algorithms are engineering examples. No commercial recording, preset bank, physical measurement or listening result is assumed.

## What ran on F

[organ-probe.mjs](organ-probe.mjs) requires Node and a source checkout with packaged Wasm. From this directory run the following against the F checkout, substituting its location. Omit the argument if these docs sit in the checkout being tested.

```sh
node organ-probe.mjs /path/to/manifold-at-a1fb059
```

Node 22.23.4 produced identical 48-line stdout on two launches. The SHA-256 of stdout was `5339b6d52aa8c00f29a48a86c0f56c4bf51d8d935f89c37ed510286e025ebafb`. The script resolves parameter IDs and signal ports from each module's own manifest. It calls the [public node ABI](https://github.com/ShamanicArts/manifold/blob/a1fb05911a9045396d9eed15ac13f086281a6d28/crates/manifold-node/src/node_abi.rs#L924-L951) directly. A successful exit checks the fixtures and finite samples. Compare the printed values below to judge behaviour. Host automation, live graph routing, speakers and browser scheduling remain separate tests.

### A registration sweep already exists

The [built-in oscillator's table 3](https://github.com/ShamanicArts/manifold/blob/a1fb05911a9045396d9eed15ac13f086281a6d28/crates/manifold-pack-synth/src/wavetable_osc.rs#L406-L423) uses nine sine components and eight frames. It progressively adds upper harmonics along one control axis. A one-voice, unwarped signal with the oscillator at **125 Hz** gives the following absolute sinusoidal amplitudes on the left, projected over the last 50 complete periods of one second at 48 kHz.

| Position | H1 | H2 | H3 | H4 | H6 | H8 | H10 | H12 | H16 |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 0 | .9032 | .2309 | .0000 | .0000 | .0000 | .0000 | .0000 | .0000 | .0000 |
| 0.5 | .3428 | .3068 | .2772 | .2372 | .1864 | .1251 | .0663 | .0269 | .0052 |
| 1 | .2638 | .2361 | .2133 | .1945 | .1788 | .1653 | .1538 | .1438 | .1349 |

The table's first harmonic corresponds to **16′**. If the desired 8′ pitch is 250 Hz, set this oscillator to 125 Hz. Treat 8′ as the ordinary keyboard reference. Labelling the second control 5⅓′ simply because it corresponds to the second harmonic would transpose the player's intended registration. A position sweep also changes the fundamental. It cannot independently remove, for example, just 4′ at a fixed 8′ level.

| Drawbar order | 16′ | 5⅓′ | 8′ | 4′ | 2⅔′ | 2′ | 1⅗′ | 1⅓′ | 1′ |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| Harmonic relative to 16′ | 1 | 3 | 2 | 4 | 6 | 8 | 10 | 12 | 16 |
| Semitone address relative to 8′ | −12 | +7 | 0 | +12 | +19 | +24 | +28 | +31 | +36 |

These two rows do different jobs. A harmonic oscillator can give 1,250 Hz exactly for the fifth harmonic of a 250 Hz reference. A keyboard tapped 28 equal-tempered semitones above it gives 1,259.921 Hz, about 13.69 cents sharp of that harmonic. A +19 tap gives 749.154 Hz versus 750. A wheel system with a gear-based tuning table gives a third result. The distinction affects beating against an independently held key. Keep the destination address and the tuning of its source separate. [setBfree's tuning routine](https://github.com/pantherb/setBfree/blob/39a2106444ed253912ccae10ee0e2ec1476f5863/src/tonegen.c#L1387-L1458) explicitly distinguishes gear and alternative tuning.

### Partial edits alter a sustained component immediately

A natural next attempt is `manifold/sine-bank`. It accepts [32 frequency, amplitude, phase and decay tuples](https://github.com/ShamanicArts/manifold/blob/a1fb05911a9045396d9eed15ac13f086281a6d28/crates/manifold-node/src/protocol.rs#L109-L155). Both the [partials wire and resource setter](https://github.com/ShamanicArts/manifold/blob/a1fb05911a9045396d9eed15ac13f086281a6d28/crates/manifold-pack-spectral/src/pack.rs#L649-L690) reach the same bank. Test two fixed entries at 125 and 250 Hz. Set their amplitudes to 1 and 0, global amplitude to 1 and drive to zero. After 250 ms the first component is at its positive crest. Change only the second entry to 1. Controls repeat the identical pair with a new revision.

| Rate and nominal block | Last L | First L after change | Step | Unchanged control step | Settled 125 Hz, 250 Hz |
|---|---:|---:|---:|---:|---:|
| 48 kHz, 128 | .707007 | .353495 | −.353512 | +.000095 | .353551, .353551 |
| 96 kHz, 128 | .706967 | .353493 | −.353474 | +.000018 | .353537, .353537 |

The same step occurred through both input methods at block sizes 16, 127 and 128 with a shortened final block where required. Across all 12 edited trials the absolute step ranged from .353474 to .353512. Because the count, order, frequencies, first amplitude and phase fields stay fixed, a newly allocated partial or sorting ambiguity cannot explain the effect.

[Partial gain smoothing](https://github.com/ShamanicArts/manifold/blob/a1fb05911a9045396d9eed15ac13f086281a6d28/crates/manifold-pack-spectral/src/sine_bank.rs#L46-L64) has a 5 ms time constant. [The normalization factor](https://github.com/ShamanicArts/manifold/blob/a1fb05911a9045396d9eed15ac13f086281a6d28/crates/manifold-pack-spectral/src/sine_bank.rs#L182-L191) uses the target sum at the start of a block, while the [sample loop](https://github.com/ShamanicArts/manifold/blob/a1fb05911a9045396d9eed15ac13f086281a6d28/crates/manifold-pack-spectral/src/sine_bank.rs#L364-L412) fades the individual amplitudes. The divisor jumps from one to two before the second component has built up.

**Proposed compatibility repair.** Preserve the existing settled gain for nonempty sets. Smooth the common normalization change in step with the amplitude trajectory. A candidate implementation can track the sum of smoothed gains once per sample outside the unison loop, with a separately specified fade to or from silence. Blindly dividing by that sum on the first attack cancels the attack envelope. Handle the zero-to-nonzero case explicitly, along with the last partial's release, tiny nonzero sets and out-of-band entries. Compare against the unchanged control at the crest. A first-sample residual below 0.005 and the original settled magnitudes within 0.001 are useful initial gates for this case. Sweep arbitrary edit phases and downward changes too.

**A separate mode for registration.** Give fixed gain a declared headroom budget. With a fixed linear bus and bypassed drive, adding another frequency should leave the already sounding component within 0.1 dB after settling. Preserve the old normalization on existing patches. Until such a mode exists, separate fixed oscillators with external gains give a more predictable reference. Adding compensation after a clipped or normalized bank cannot in general recover the internal waveform.

### Silence has three different meanings

Disable the same single audible 125 Hz component after 12,000 samples at 48 kHz, then enable it again. The period is 384 samples. The ideal column describes the uninterrupted 125 Hz reference with the bank's centre pan.

| Disabled frames | First L on re-enable | Uninterrupted ideal |
|---:|---:|---:|
| 0 | .707102 | .707107 |
| 96 | .707102 | 0 |
| 192 | .707102 | −.707107 |
| 384 | .707102 | .707107 |

The [disabled path](https://github.com/ShamanicArts/manifold/blob/a1fb05911a9045396d9eed15ac13f086281a6d28/crates/manifold-pack-spectral/src/sine_bank.rs#L148-L168) returns without moving the phases. A paused generator is reasonable for a general bank. A silent but rotating wheel requires phase advance. Removing an entry and adding it back can instead [initialize the phase from its record](https://github.com/ShamanicArts/manifold/blob/a1fb05911a9045396d9eed15ac13f086281a6d28/crates/manifold-pack-spectral/src/sine_bank.rs#L84-L107). Even keeping a slot at zero gain can encounter [phase skipping](https://github.com/ShamanicArts/manifold/blob/a1fb05911a9045396d9eed15ac13f086281a6d28/crates/manifold-pack-spectral/src/sine_bank.rs#L261-L291). For a reference patch, keep the oscillator audible internally and switch its downstream gain. Confirm the host still evaluates that graph while the key is up.

## How to wire a tonewheel instrument

### Prepare a contact map

Hammond's [XK-5 manual, pp. 74 and 92](https://hammondorganco.com/wp-content/uploads/2022/09/Xk5-rev3-1.pdf#page=74) describes low and high foldback, different wheel counts and contact behaviour. [The manufacturer's mechanism description](https://hammondorganco.com/products/portables/xk-5) explains why a single keyboard gesture can activate different stops at different instants. Foldback puts otherwise unavailable pitches back into an available octave. It is independent of the digital Nyquist limit. Both constraints must hold.

For a concrete test choose the 61-key profile represented by [setBfree's 91-wheel mapping with 12 low terminals excluded from the manual](https://github.com/pantherb/setBfree/blob/39a2106444ed253912ccae10ee0e2ec1476f5863/src/tonegen.c#L626-L693). Number playing keys 0 through 60. Add 13 and the corresponding semitone offset in the table above. Add or subtract octaves until the result lies in 13 through 91 inclusive. The final lines of the probe independently enumerate this test profile.

* Key 0 addresses `13,20,13,25,32,37,41,44,49`. The first and third drawbars share a source.
* Key 60 addresses `61,80,73,85,80,85,89,80,85`. Nine contacts reach five distinct terminals.
* Of 549 contacts, 60 fold. Thirty keys have repeated destinations within the key. There are 50 additional paths beyond the distinct key/terminal pairs and at most 14 paths to one terminal across the manual. Only 79 terminals are reachable by this manual alone.

Use a separate mapping for the pedals. For a different organ, allow explicit wiring per contact, disconnected terminals, different fold bounds and separate low or high tap gains. Fold during preparation. At runtime a held contact points to a stable source and bus. Changing an octave or profile with held notes needs an explicit rule to keep the old destination until release or crossfade to the new mapping. Never use the newly selected profile alone to infer which old contribution to release.

**Do not collapse duplicate contacts into one Boolean.** Accumulate signed, weighted contributions by source and destination. For each terminal `j`, define its free-running pickup signal `s[j,n]`. For contact `c`, store the terminal address `j(c)`, bus `b(c)`, wiring gain `a[c]` and contact trajectory `g[c,n]`. A linear reference is

```text
W[j,b,n] = sum over c routed to j,b of a[c] * g[c,n]
bus[b,n] = sum over j of W[j,b,n] * s[j,n]
manual[n] = sum over b of drawbarGain[b,n] * bus[b,n]
```

[setBfree accumulates references per wheel and bus](https://github.com/pantherb/setBfree/blob/39a2106444ed253912ccae10ee0e2ec1476f5863/src/tonegen.c#L3109-L3153) and [updates several mix destinations](https://github.com/pantherb/setBfree/blob/39a2106444ed253912ccae10ee0e2ec1476f5863/src/tonegen.c#L3238-L3302). The free-running requirement above is a proposed invariant. Reference counts alone say nothing about phase during complete inactivity.

Use an explicit nine-position gain table with a true zero. A provisional listening fixture can assign −3 dB per step below position 8 with position 0 forced off. Calibrate taper by key and terminal separately. Add optional bus loading only after the linear doubling and release tests pass. A conductance-based load can reduce the voltage as more contacts close. Validate that model against measurements before claiming physical accuracy. Smoothing the drawbars should not smear a key's contact order.

### Let the player open and close contacts

A key owns its contact states and a list of current note occurrences. A wheel owns its phase. The upper manual owns the percussion envelope. A sustained-effects chain owns the remaining delay history. These four lifetimes result in separate reset and transfer requirements.

[Timed events](https://github.com/ShamanicArts/manifold/blob/a1fb05911a9045396d9eed15ac13f086281a6d28/crates/manifold-node/src/events.rs#L23-L98) include signed note IDs, velocity, pressure, expression, all-notes-off and panic. They do not provide nine physical switch times per key. Choose between a velocity-derived contact spread, explicitly supplied individual switch edges or a calibrated travel signal from a controller. Label inferred motion in the interface. Velocity can control the spread of the attack with little effect on settled level. Pressure and travel are distinct sensor readings.

A useful deterministic trial spreads nine closures over 0, 1 or 6 ms. At 48 kHz the latter spans 288 frames, longer than two 128-frame callbacks. Keep the pending offsets on an absolute sample timeline. A key released at frame 80 must cancel future closures and open only contacts that closed. A second press supersedes the old generation. A bounded per-contact state machine can hold the next transition deadline, direction, remaining bounce count and opening fraction. Derive the bounce sequence from the instrument seed, physical key, contact ordinal and strike generation. Repartitioning a render must leave those times unchanged.

The oversimplified test for key click is a noise burst after each note. A switched source has a jump proportional to its instantaneous phase and the change in conductance. Closing at a sine peak and at a zero crossing gives very different excitation. Model the finite rise and termination through the pickup and downstream filters. For discontinuous changes, compare a short band-limited transition correction against a high-rate reference. Preserve the attack instead of smoothing the whole manual to remove one click. Give release an independently adjustable trajectory. [Pekonen, Pihlajamäki and Välimäki](https://www.dafx.de/paper-archive/2011/Papers/49_e.pdf) offer a useful inexpensive comparison using an extra enveloped harmonic. Test the difference at equal RMS with one stop, with several and with every stop at zero. Leakage, mechanical noise and electrical click should be individually defeatable.

Prepare separate optional matrices for pickup leakage between nearby physical wheels and coupling between contact buses. Mechanical neighbours need not be adjacent on a pitch-sorted array. A leakage model upstream of an open contact cannot generate idle sound through that path. A separate supply noise or always-connected path can. Test all keys up, all drawbars in, one terminal driven and one bus muted before mixing in the room or cabinet.

### Trigger percussion at the manual

The [XK-5 percussion section, pp. 52 and 84](https://hammondorganco.com/wp-content/uploads/2022/09/Xk5-rev3-1.pdf#page=84) distinguishes single-trigger and retrigger behaviour, harmonic choice, level, decay, the optional 1′ cancellation and main-bus attenuation. [setBfree tracks upper keys](https://github.com/pantherb/setBfree/blob/39a2106444ed253912ccae10ee0e2ec1476f5863/src/tonegen.c#L2944-L3006) and [applies a shared gain to a percussion mix](https://github.com/pantherb/setBfree/blob/39a2106444ed253912ccae10ee0e2ec1476f5863/src/tonegen.c#L3501-L3544). An organ percussion tap takes its pitch from the held keys. It need not be a drum generator.

Use upper-key occupancy before sustain extension as the initial trigger source. Trigger on the transition from no depressed upper keys to one or more. Route the selected second or third harmonic independently of the drawbar gain for that harmonic. While a key stays held, a new key contributes at the current percussion envelope level. An alternative retrigger mode can renew the envelope. Mute the 1′ contribution when that model is selected while retaining its saved drawbar value. If recovery time matters, distinguish “all keys released” from “envelope fully recharged”.

| Frame | Event | Expected new attacks in single-trigger mode |
|---:|---|---:|
| 0 | Lower manual press | 0 |
| 13 | Upper A, occurrence 101 | 1 |
| 61 | Upper B while A remains down | 0 |
| 97 | Another upper A, occurrence 102 | 0 |
| 128 | Release 101 | 0, A stays held by 102 |
| 177 | Release B | 0 |
| 205 | Release 102 | 0, upper rearmed under the immediate policy |
| 298 | New upper press | 1 |

Test a release and new press with the same timestamp under both event orders. A deterministic policy can sample occupancy after processing the whole timestamp, treating zero-duration gaps as legato. Document the choice and test it across callbacks. Legacy note events without IDs need their own bounded overlap policy. Handle velocity-zero releases before envelope generation. A panic must invalidate pending contact changes, including future rebounds. Muting a manual must not accidentally rearm its percussion when the physical keys remain down.

## Divide-down organs and string ensembles

A divider instrument can use the same keys, contacts and routing table. Change what produces the signal behind each terminal. The [VOX Continental V manual, pp. 9 and 40–41](https://dl.arturia.net/products/vox-continental-v/manual/VOX_Continental_V_Manual_2_0_0_EN.pdf#page=40) describes octave-divider tuning, distinct contact wear and tone colour. The historical engineering references distinguish [twelve master oscillators](https://patents.google.com/patent/US3809787A/en) from [a top-octave synthesizer feeding binary dividers](https://patents.google.com/patent/US4319508A/en). These architectures share octave relationships but can have different tuning and drift correlations across pitch classes.

**Construct an octave family.** Give pitch class `p` a phase accumulator `u[p]` in cycles at its lowest used frequency. For octave `o`, derive the phase `frac(2^o × u[p] + offset[p,o])`. Derive all increments from a single master frequency per family. Set consistent initial offsets to represent the binary counter's state. A more literal circuit reference advances a top source and increments a counter for every rising edge. Each lower flip-flop toggles at the appropriate transition. The analytic version avoids generating a potentially ultrasonic master square wave at the audio rate.

Use one of two tuning policies. Twelve independently tunable masters can drift relative to one another while retaining octave lock. One master clock with integer divisors creates fixed interval errors and common drift. Record the clock, divisors and any post-divider pitch conversion in the prepared profile. Adjusting one chromatic tuning control must move all of its octaves. An independent bend on one key requires another source family or explicit decoupling. Expose the loss of phase lock when selecting that behaviour.

Use a common polarity convention, then compare waveforms **after** band-limiting. [Plaits' string oscillator](https://github.com/pichenettes/eurorack/blob/f4cfa7697095a28d292bff758beb51deb49b5a86/plaits/dsp/oscillator/string_synth_oscillator.h#L27-L37) derives octave-related saw and square mixtures from one counter and [corrects combined discontinuities at segment changes](https://github.com/pichenettes/eurorack/blob/f4cfa7697095a28d292bff758beb51deb49b5a86/plaits/dsp/oscillator/string_synth_oscillator.h#L113-L163). Its [chord engine](https://github.com/pichenettes/eurorack/blob/f4cfa7697095a28d292bff758beb51deb49b5a86/plaits/dsp/engine/chord_engine.cc#L59-L81) interpolates registrations. This is a useful per-voice kernel. Giving it the right cross-key lifetime is a separate task. [Manifold's oscillator](https://github.com/ShamanicArts/manifold/blob/a1fb05911a9045396d9eed15ac13f086281a6d28/crates/manifold-core/src/oscillator.rs#L827-L866) already has polynomial edge correction for saw, square and variable-width pulse. Its [public oscillator inputs](https://github.com/ShamanicArts/manifold/blob/a1fb05911a9045396d9eed15ac13f086281a6d28/crates/manifold-core/src/graph/mod.rs#L398-L407) expose sync. Sync alone cannot express the persistent state of a whole divider chain.

A conservative trial masks partials approaching Nyquist, schedules simultaneous edges once and compares against a high-rate filtered reference. For a 125 Hz master and a 250 Hz derived oscillator, increment pitch through one semitone and return over 317 samples. At every sample compare `wrap(phase250 − 2 × phase125)` against its initial value, allowing an absolute circular error below 0.00001 cycles. Repeat after a 31-second gate closure, mode edits and buffer boundaries of 1, 31, 127 and 512. The contact ramp may change amplitude but must not change that difference. Repeat the collision test on a square bus, then compare its harmonic spectrum and edge residuals after matched filtering. An octave that crosses Nyquist must be suppressed or deliberately folded according to the profile. Accidental digital aliasing is a different phenomenon.

Route the divided signal to independently weighted stop buses. The same pitch family can feed a soft filtered waveform, a narrow pulse and a brighter register. Run contact envelopes before shared tone-shaping filters for one version. For the other, give each key its own attack and release followed by a common articulation filter. A held low key while a high one is pressed reveals whether the filter envelope is global. Check a falling key under a sustained chord and verify whether the release affects only that key or the group's envelope. Measure and label those articulation choices before adding the ensemble.

## Three effects with different mechanisms

| Mechanism | What changes with time | Simplest useful Manifold experiment | Decisive extra observation |
|---|---|---|---|
| Scanner vibrato and chorus | Which taps of a dispersive electrical network feed the output | CV-controlled delay mixed with an optional direct bus | Phase and magnitude across several test frequencies at fixed scanner positions |
| String ensemble | Several short delays with coupled modulation phase | Three delay branches, synchronized slow and fast modulation | The three delay deviations sum to zero before filtering in the symmetric test |
| Rotating loudspeaker | Propagation time, radiation angle and spectral response of two moving systems | Separate modulated audio paths and gains for low and high ranges | Different speed trajectories, opposite microphone shifts, independent stationary leakage |

### Scanner vibrato

A scanner takes successive views of the same audio. [Werner, Dunkel and Germain](https://www.dafx.de/paper-archive/details/nd_rFZKONvryB6uA-7xKrg) model a tapped LC ladder and the scanner separately. A [variable-delay implementation in setBfree](https://github.com/pantherb/setBfree/blob/39a2106444ed253912ccae10ee0e2ec1476f5863/src/vibrato.c#L336-L383) offers a useful inexpensive comparator. In a first Manifold patch, route an unsynced [LFO](https://github.com/ShamanicArts/manifold/blob/a1fb05911a9045396d9eed15ac13f086281a6d28/crates/manifold-core/src/lfo.rs#L19-L52) to the named `cv` input on [core delay](https://github.com/ShamanicArts/manifold/blob/a1fb05911a9045396d9eed15ac13f086281a6d28/crates/manifold-core/src/short_delay.rs#L79-L126). Try 1 ms mean, 0.2 ms excursion at 6 Hz, feedback zero, wet only. The approximate peak frequency deviation is `2π × 6 × 0.0002 = 0.00754` of the carrier. Blend dry to hear the associated moving notches. Select the upper and lower manual sends separately, keeping a bypassable percussion branch.

For the next test replace the single delay with a prepared set of tap responses. Hold an index fixed and measure group delay at 250 Hz, 1 kHz and 5 kHz. Then sweep between adjacent taps with complementary weights. The complex response half way between two equal-amplitude paths drops in magnitude by `abs(cos(Δphase / 2))`. A phase difference near π can remove an entire band at that position. A simple time-varying delay with flat magnitude misses this behaviour. Keep one common input history for all taps. Validate stability and interpolation before considering the more expensive circuit formulation in [the circuit chapter](circuits.md).

### Ensemble and a second measured transition problem

[Manifold chorus](https://github.com/ShamanicArts/manifold/blob/a1fb05911a9045396d9eed15ac13f086281a6d28/crates/manifold-pack-fx/src/chorus.rs#L160-L234) has one modulation rate, up to four reads per side, filtered input and output, compression and feedback. In continuous operation its [starting phases](https://github.com/ShamanicArts/manifold/blob/a1fb05911a9045396d9eed15ac13f086281a6d28/crates/manifold-pack-fx/src/chorus.rs#L40-L46) differ by 0.23 cycles per voice and a quarter cycle between channels. The delay calculation adds 0.12 cycles per voice and another quarter-cycle times spread on the right. Three voices therefore start 126° apart modulo one turn. Spread zero retains the initial 90° channel offset.

The probe drives both inputs with the same 0.125 impulse at 48 kHz, one voice, 0.05 Hz sinusoidal modulation, no feedback and wet mix. These are measured peak frames including filtering.

| Depth | Spread | L peak frame | R peak frame | Peak absolute L−R |
|---:|---:|---:|---:|---:|
| 0 | 0 or 1 | 578 | 578 | 0 |
| 1 | 0 | 1,061 | 1,538 | 0.058325 |
| 1 | 1 | 1,061 | 1,055 | 0.055924 |

The static offset is a parameter interpretation. For mono monitoring sum the returns explicitly and check cancellation. A separate issue is the **first stereo split**. Run the chorus with depth, spread and feedback all zero, one voice, wet only, rate 0.5 Hz and both inputs at 0.2. After 4,096 frames change only left/right rate to 0.5 and 0.9 Hz. With zero depth the instantaneous delay cannot depend on rate.

| Rate edit timing | First L and R after warm-up | First right sample above 0.000001 | Peak absolute L−R |
|---|---|---:|---:|
| Equal rates throughout | .199079, .199079 | 0 | 0 |
| Unequal before warm-up | .199079, .199079 | 0 | 0 |
| First unequal assignment after warm-up | .199079, .000000 | 576 | .199079 |

All three rows repeated at block sizes 16, 127 and 128. At 48 kHz the missing 576 frames equal the minimum delay of 12 ms. [The wrapper](https://github.com/ShamanicArts/manifold/blob/a1fb05911a9045396d9eed15ac13f086281a6d28/crates/manifold-pack-fx/src/pack/modulation.rs#L17-L74) starts reading a separate right processor that has never processed the preceding input. This occurs on entering split mode. [The successful F filter recheck](recheck-physics.md) concerned leaving split modulation. Keep both tests. A fix can preserve the history per physical channel across parameter changes, including interpolation phase, filters, feedback and clock. A continuously running second processor is a costlier reference. Require peak L−R below 0.000001 for the zero-depth fixture, then compare modulated cases with a continuously running independent-right reference. Never allocate a delay line in the callback.

For a dedicated ensemble compare two implementations. [JPC String Machine](https://github.com/jpcima/string-machine/blob/7050cb1516fbaf5aaaa2c6cc9999fe5ac100d746/sources/dsp/LFO3PhaseDual.dsp#L3-L39) supplies two synchronized three-phase rows and [three fractional delays](https://github.com/jpcima/string-machine/blob/7050cb1516fbaf5aaaa2c6cc9999fe5ac100d746/sources/dsp/Delay3PhaseDigital.dsp#L6-L19). [JPC Ensemble Chorus](https://github.com/jpcima/ensemble-chorus/blob/59baeb86b8851f521bc8162e22e3f15061662cc3/sources/core/chorus.cc#L148-L201) instead combines slow and fast modulation for stage clocks. Its [bucket-brigade processing](https://github.com/jpcima/ensemble-chorus/blob/59baeb86b8851f521bc8162e22e3f15061662cc3/sources/core/bbd.cc#L146-L195) includes a clocked memory update, filtering and nonlinear transfer.

For a symmetric digital prototype use three taps indexed 0, 1, 2. Try the following delay in milliseconds with phases in turns.

```text
D[i] = 6 + 0.8 sin(2π (slow + i/3)) + 0.25 sin(2π (fast + i/3))
slow advances at 0.6 Hz
fast advances at 6 Hz
```

All delays stay within 4.95–7.05 ms. Their sum is 18 ms at every sample and the maximum absolute delay slope is bounded by 0.01245 seconds per second. At 48 kHz check that their sum differs from 864 samples by less than 0.001 sample. This is a control invariant. Summing the three **audio** signals still produces frequency-dependent cancellation. Test mono equal weights, then equal-power stereo positions and wet/dry blends. A one-rate chorus with three reads cannot independently tune both modulations.

A clocked bucket-brigade version should track accumulated clock ticks between the input and output of each stage chain. Instantaneously setting delay to stage count divided by current tick rate is exact only at constant speed under that tick convention. Compare after a clock step while an impulse is still travelling. Specify whether a tick advances one or two stages, bound the maximum advances per audio sample and plan anti-alias filtering for the slowest clock. [Raffel and Smith](https://www.dafx.de/paper-archive/2010/DAFx10/RaffelSmith_DAFx10_P42.pdf) and [Holters and Parker](https://www.dafx.de/paper-archive/2018/papers/DAFx2018_paper_12.pdf) give distinct reference models for the filtering, nonlinearity and rate conversions. Only add that complexity if the simpler model loses a useful audible property under matched gain and modulation.

### Rotating loudspeaker

[Hammond's cabinet controls](https://hammondorganco.com/wp-content/uploads/2022/09/Xk5-rev3-1.pdf#page=88) separate slow and fast speeds, delay before acceleration, rise, fall and braking for horn and drum, microphone spacing, offset, distance and a stationary low component. [setBfree](https://github.com/pantherb/setBfree/blob/39a2106444ed253912ccae10ee0e2ec1476f5863/b_whirl/whirl.c#L53-L120) has independent rotor state. Inspect its [geometric delay preparation](https://github.com/pantherb/setBfree/blob/39a2106444ed253912ccae10ee0e2ec1476f5863/b_whirl/whirl.c#L544-L621), [braking and speed changes](https://github.com/pantherb/setBfree/blob/39a2106444ed253912ccae10ee0e2ec1476f5863/b_whirl/whirl.c#L1174-L1295) and [direct and reflected signal paths](https://github.com/pantherb/setBfree/blob/39a2106444ed253912ccae10ee0e2ec1476f5863/b_whirl/whirl.c#L1433-L1508) separately. [Smith, Serafin, Abel and Berners](https://www.dafx.de/paper-archive/2002/DAFX02_Smith_Serafin_Abel_Berners_doppler_leslie.pdf) measured angle-dependent horn responses and separated travel time from filtering. This gives a way to falsify a model that pans a static sound without changing its spectrum.

A buildable first reference has four moving paths, two bands by two microphones.

1. **Prepare the bands.** Split a mono cabinet feed with a complementary pair. A fourth-order Linkwitz–Riley crossover around 800 Hz is a proposed starting point. Verify the complex sum against its corresponding all-pass response before applying motion. Check mono summation with the dry bus. Put an optional nonlinearity before the split to test intermodulation between held keys. A separate drive on each key will give different intermodulation products. Keep stationary low leakage independently mutable.
2. **Integrate two motors.** Keep signed angular velocity and unwrapped phase in double precision. For each motor and direction of change choose a target speed, command delay and time constant. With constant target `wT`, initial velocity `w0`, elapsed time `h` and time constant `t`, the exact angular advance is `wT h + (w0 − wT) t (1 − exp(−h/t))`. A stated 90% rise time maps to `t = T90 / ln(10)`. Test reversing the command halfway through acceleration, stopping, restart from the stopped angle and a second command during the delay. A brake with a chosen stop position needs explicit capture dynamics. Never jump the angle of a live path to its final value.
3. **Compute travel time.** For a circular source at radius `r`, microphone radius `R`, vertical offset `z` and relative angle `θ`, distance is `sqrt(R² + r² − 2Rr cos θ + z²)`. Delay in seconds is distance divided by sound speed. A receiving-time delay lookup is an approximation. A reference can solve `t_arrive = t_emit + distance(t_emit)/c` with a bounded interpolation search in a history of emission times. For subsonic motion the arrival mapping is monotonic. Use a consistent angle for both directivity and travel time, with causal interpolation margin and a minimum source-to-mic distance.
4. **Apply directional colour.** Start with an angle-dependent band gain and high shelf per path. Opposite microphones see opposite radial velocities in the far-field approximation. Add a short stationary cabinet response, a small number of reflections, then a measured response only if licensed. Time-align directional measurements before interpolating their residual filters. Otherwise their changing arrival times can be counted twice. Test the upper and lower bands in isolation before recombining them.

For an illustrative radius 0.19 m, speed 7 rotations/s and `c = 343 m/s`, the far-field variable delay amplitude is 26.59 samples at 48 kHz. Its maximum slope is approximately 0.02436. A 1 kHz probe should swing about ±24.36 Hz to first order with spectral components spaced by 7 Hz. At 0.7 rotations/s the delay excursion is unchanged and the peak frequency deviation falls to about 2.44 Hz. Amplitude modulation alone also produces sidebands. Isolate the delay branch with unity directivity and inspect unwrapped analytic phase. Then freeze delay and enable directivity to isolate colour and level. On the rotation axis the geometric delay should stop varying. With coincident identical microphones the two channels must null. If radii are zero while the beams rotate, directivity may still vary.

Manifold's [FOA rotator](https://github.com/ShamanicArts/manifold/blob/a1fb05911a9045396d9eed15ac13f086281a6d28/crates/manifold-pack-spatial/src/foa_rotator.rs#L1-L24) rotates a sound field. Its [encoder](https://github.com/ShamanicArts/manifold/blob/a1fb05911a9045396d9eed15ac13f086281a6d28/crates/manifold-pack-spatial/src/foa_encoder.rs#L157-L184) already has distance-dependent propagation and cubic interpolation. Both are useful downstream of a cabinet or for a separate moving-source experiment. Using the encoder's changing distance in addition to the same motion in cabinet delays would double the effect. For a quick approximation, use four [delay branches with named audio and CV inputs](https://github.com/ShamanicArts/manifold/blob/a1fb05911a9045396d9eed15ac13f086281a6d28/crates/manifold-core/src/graph/mod.rs#L343-L353) and coordinated gain controls. Account for linear interpolation's high-frequency loss and the 0.1 ms lower bound. For the full model, sharing the motor trajectory and ring writes across taps is the higher-value extension.

## Budget and integration order

| Prepared case | Arithmetic or storage bound | Pressure test |
|---|---|---|
| 91 single-component generators | 4.368 million source updates/s at 48 kHz, 17.472 million at 192 kHz | Change common tuning with every key held. Measure phase and maximum callback duration. |
| Two 61-key manuals | 1,098 contact paths. Direct per-sample mixing takes up to 52.704 million path contributions/s at 48 kHz. A 16-byte contact record uses 17,568 bytes for these paths alone. | Press all keys together. Reverse direction halfway through their pending transitions, then panic. |
| Three ensemble taps from one mono ring | At 192 kHz a 10 ms history plus four guard samples costs 7,696 bytes of float storage. Three cubic reads at 48 kHz touch 576,000 scalar neighbours/s. | Change both rates, collapse to mono and compare a block of one against the reference. |
| Four moving cabinet paths | Two 25 ms mono histories plus four guards each at 192 kHz use 38,432 bytes. Four cubic reads at 48 kHz touch 768,000 scalar neighbours/s before reflections. | Repeated stop/fast reversals, microphone repositioning and simultaneous parameter recalls at 32-frame blocks. |

These counts establish workloads. Runtime still needs measuring. Bound the microphone geometry and reflection times during preparation or enlarge storage there. Avoid a dense wheel-by-bus multiplication on every sample when the routing is static. Rebuild summed wheel gains on contact and drawbar changes, plus a small active set for transitions. Keep a direct, deterministic summation reference for collision tests. Stress every path moving simultaneously. A callback of 32 samples at 192 kHz allows roughly 167 microseconds for the **whole graph**.

Start with the two packaged module regressions and a simple two-key test. Then add an optional shared-source node using [the standard custom-node interface](https://github.com/ShamanicArts/manifold/blob/a1fb05911a9045396d9eed15ac13f086281a6d28/crates/manifold-node/src/custom_node.rs#L916-L1064). Accept named MIDI input and expose manual, pedal and percussion audio taps. Prepare map and tuning arrays off the audio thread. Transfer phase, occupancy, pending contact generations and envelope states on compatible graph replacement. Keep a policy for an incompatible map, generator restart, transport stop, offline preroll, instrument panic and lingering cabinet energy. Declare a free-running source tail appropriately and distinguish artistic delay from algorithmic latency. Add a separate modulated delay component after confirming which motion controls really need to be shared.

The comparisons above use source as evidence only. [setBfree's GPL terms](https://github.com/pantherb/setBfree/blob/39a2106444ed253912ccae10ee0e2ec1476f5863/src/tonegen.c#L1-L18) and [Manifold's contribution rules](https://github.com/ShamanicArts/manifold/blob/a1fb05911a9045396d9eed15ac13f086281a6d28/AGENTS.md#L7-L23) preclude importing that implementation into this library. Keep peer control tables, asset data, branding, code and third-party dependencies out of the experiment. The measurements here require none of them.
