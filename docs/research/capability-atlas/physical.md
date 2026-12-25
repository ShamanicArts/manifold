# Acoustic instruments, playing techniques and physical interaction

**A player should be able to predict what a second gesture will do to a sound already in motion.** In the current native graph, adding an occurrence ID to a note can turn an audible bowed note or drum strike into silence. A quiet pluck can recover energy from a previous loud attack after the string has gone silent. These are testable issues in how a performance unfolds. They deserve attention before expanding the number of simulated instruments.

The longer-term opportunity is to expose where a player touches an instrument, what moves there, how long contact lasts, and which resonances remain active after the finger leaves. This chapter follows those actions through strings, keys, air columns and struck surfaces. [Synthesis](synthesis.md) covers basic waveguide ranges, modal tables, pickup geometry and two-port scattering. Here the emphasis is on connected instruments, gesture continuity and measurements that distinguish two plausible models. The [companion experiment](physical-probe.rs) includes both tests of actual Manifold paths and a separate conservative hammer model.

## Reproduction and evidence boundaries

The tested sources are [Manifold v0.2.50](https://github.com/ShamanicArts/manifold/tree/a4fb43f8a12717906d6989b78d689845373996e7). Run in this chapter's directory with that revision's crates. This creates an isolated Cargo project. The recorded run used Rust 1.98.1 with cached dependencies including serde_json 1.0.151. A fresh machine needs its standard Cargo dependencies available before running offline.

```sh
(
set -eu
root=$(git rev-parse --show-toplevel)
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
mkdir "$work/src"
cat >"$work/Cargo.toml" <<END
[package]
name = "physical-checks"
version = "0.1.0"
edition = "2024"
[dependencies]
manifold-core = { path = "$root/crates/manifold-core" }
manifold-node = { path = "$root/crates/manifold-node" }
manifold-pack-synth = { path = "$root/crates/manifold-pack-synth", default-features = false }
END
cp physical-probe.rs "$work/src/main.rs"
cd "$work"
cargo run --release --offline
)
```

**Graph** means native `manifold-core` compiled a graph with the official synthesis factory. **Kernel** means the probe invoked the Rust synthesis class directly. **Independent model** means an original mathematical reference executed in the diagnostic. It is separate from both production code and peer implementations. Numerical observations concern the tested signals, sample rates, history and revision. Wasm and plug-in transports still need their own checks. Proposed thresholds and recipes are research targets, with no claims of equivalence to an acoustic instrument or a peer binary.

## Instrument behaviour already available

| User action | Existing Manifold route | Present limit or question |
|---|---|---|
| Change the striking material or move the strike | [createModalSynth](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/packages/manifold/synth-engines.js#L788-L835) shapes noise with a short attack/decay envelope and a low-pass filter before a per-voice modal bank. A custom mode table is supported. | The hammer cannot rebound differently because of the body's instantaneous velocity. The mallet filter sets spectral colour. |
| Bow, pluck or play an object through a string | [plucked-string](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-synth/src/pack.rs#L181-L255) accepts stereo excitation and a control gate. It has both pick-position shaping and continuous bow pressure. | A host audio input can excite a string. A negotiated force and velocity at a contact point would need a local interaction model. |
| Play one bowed note under continuous pressure | [bowed-string](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-synth/src/pack.rs#L344-L410) accepts MIDI, provides force, velocity, position, brightness, body and vibrato controls, and declares panic support. | The bow speed control is nonnegative. It does not directly encode a reversal. Note ownership is limited, as tested below. |
| Play a kick, tom or pitched resonant hit | [membrane-drum](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-synth/src/pack.rs#L415-L475) accepts MIDI or a trigger, with strike position, hardness, pitch trajectory, inharmonicity and buzz. | MIDI changes pitch. A parameter trigger can preserve the chosen pitch. No external pressure, second head or independently moving wire is exposed by that node. |
| Hold a resonant body open while changing notes | [modal-bank](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-fx/src/pack/filters.rs#L336-L353) accepts any audio and can be shared after a voice mix. | The per-voice release gate used by the stock instrument can attenuate a ringing body. Use an additional shared bank when the body must outlive a note. |
| Use independent velocity, pressure and lateral controls | [The polyphonic builder](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/packages/manifold/device-combinators.js#L545-L595) exposes gate, note, pitch, velocity, pressure and slide and accepts level feedback. | The receiving primitive must implement the relevant control or consume an envelope derived from it. Port availability and a functioning instrumental mapping are separate evidence. |

In the shipped modal builder the [tail envelope](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/packages/manifold/synth-engines.js#L821-L848) has a construction-time release based on the initial damping, floored at 0.8 seconds. Voice level feedback comes from that envelope. Noise, transient envelope, low-pass, body, 4× fixed gain and tail gate are chained. The [space block](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/packages/manifold/synth-engines.js#L851-L860) follows the polyphonic group. The snippet exposes damping and mallet settings but does not visibly map `voice.inputs.velocity` into the strike chain. Test two otherwise equal notes with different velocities, then edit damping during a held note and measure both the physical tail and the allocator level. Do this before assuming that either tracks a moving performance control.

## What the diagnostic found

### PHY-1 • Note identity can suppress a sound

In a native graph connecting the instrument directly to Output, send a timed event at offset 13 of a 128-frame block. Use key 60, channel zero, reset processing between runs and record the peak absolute left sample across 8192 frames. Both event calls returned success.

| Graph node | `NoteOn` with velocity 127 | `NoteOnId` with ID 83 and velocity 1.0 |
|---|---:|---:|
| Bowed string | 0.414413 | 0.000000 |
| Membrane drum | 0.244087 | 0.000000 |

[The event types](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-node/src/events.rs#L23-L82) distinguish normalized velocities and occurrence IDs from legacy note events. [The kernel](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-core/src/graph/kernel.rs#L729-L757) and [custom MIDI path](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-core/src/graph/execute.rs#L1500-L1514) pass events to custom nodes. [The bow handler](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-synth/src/bowed_string.rs#L218-L256) matches legacy notes, controllers and panic. [The drum handler](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-synth/src/membrane_drum.rs#L149-L157) strikes on a positive legacy note-on. Neither match includes the typed onset. This demonstrates a native route failure. A host doing its own conversion might mask it.

**Decision.** Preserve the ID and float velocity through onset. For the monophonic bow, define whether the most recent occurrence owns the string and whether a released key returns to an earlier held occurrence. Retain channel and ID so a stale release cannot end the new note. A one-shot drum can consume velocity without holding a release gate. Decide whether a zero-velocity typed onset is a silent gesture or a note-off according to the API, and test it explicitly. The ordinary note-off and ID-bearing note-off structures here omit release velocity. Key-lift speed therefore needs a separate control or an explicit compatible extension. Never invent it from a constant attack velocity.

Require nonzero audible output for the two positive cases, matching pitch and first-event timing. Include overlapping equal-pitch notes on two channels, a held note with a new owner, ID-specific releases in both orders, sustain while re-striking and panic during bow contact. Send the sequence through the host, the graph and the node independently. A working MIDI keyboard demo alone would miss the second column.

### PHY-2 • Turning stiffness all the way down retunes a pluck

**Kernel.** Use a 0.001 stereo impulse into `exciter` from rest, ten-second decay, brightness one, no width and no internal pluck. Project one second of output onto integer-Hz sinusoids from target minus 5 to target plus 30. The largest bin in this deliberately narrow range was

| Sample rate and requested pitch | Stiffness 0 | 0.0001 | 0.0002 | 0.12 |
|---|---:|---:|---:|---:|
| 48 kHz, 440 Hz | 444 | 444 | 440 | 440 |
| 48 kHz, 1000 Hz | 1021 | 1021 | 1000 | 1000 |
| 96 kHz, 1000 Hz | 1011 | 1011 | 1000 | 1000 |

[Delay compensation](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-synth/src/plucked_string.rs#L303-L326) computes `c=0.72 × stiffness`. Below the small-coefficient threshold, the estimated allpass phase delay is `(1−c)/(1+c)`, approaching one sample. [The actual allpass](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-synth/src/plucked_string.rs#L378-L386) is bypassed when `c ≤ 0.0001`. The tuning computation subtracts nearly one sample for a stage contributing no delay. At zero stiffness, a 48-sample nominal period becomes about 47 samples. The prediction `48000/47 ≈ 1021.28 Hz` agrees with the coarse measurement.

Either bypass both the delay correction and the allpass, or retain the allpass at zero coefficient, where it becomes a unit delay. The latter gives continuous state evolution as stiffness crosses zero. Evaluate transfer cost, prior-state reuse and pitch while automating across the threshold. Track the fundamental and relative partial spacing separately. Suggested static test tolerance is under one cent on supported reference notes after refining the estimator well below one cent. The integer bins above cannot establish that precision. Sweep brightness and stiffness together, since low-pass phase correction also changes the total.

### PHY-3 • A second quiet pluck depends on the previous attack

**Kernel.** Use 110 Hz, 48 kHz, 0.1 s decay. Excite internally at velocity 0.05 or 1.0, render two seconds and require the last 1000 samples below 10⁻⁷. Then pluck at 0.05 in both cases. Peak absolute values over the next 384 samples were

| Pick position | Quiet after quiet | Quiet after loud | Peak difference between waveforms |
|---|---:|---:|---:|
| 0.05 | 0.090094 | 0.090087 | 0.022046 |
| 0.50 | 0.060856 | 0.687316 | 0.638824 |
| 0.95 | 0.090005 | 0.692276 | 0.655081 |

[The excitation burst](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-synth/src/plucked_string.rs#L190-L208) is at most 384 samples. The [comb offset](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-synth/src/plucked_string.rs#L322-L326) can reach 510 samples. [The comb advances only during the burst](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-synth/src/plucked_string.rs#L337-L351). The [quiet cleanup](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-synth/src/plucked_string.rs#L415-L425) clears the waveguide and several filters but leaves the pick buffer and write head in place. At position 0.95, `round(48000/110 × 0.95)=415`. A fresh attack has no current delayed term within that 384-sample window. On the next attack the ring can return samples from the first. The two runs advance their random generators equally, controlling for different noise sequences.

A real still-vibrating string should influence a new stroke. Here a stopped exciter retains an old velocity after the audible string has decayed. Make the intended contact duration explicit. One correction gates delayed reads until enough samples of this attack exist, then emits the delayed comb tail after the burst. Another continuously shifts zeros through the comb until the last relevant sample exits. A per-event age counter avoids clearing an entire buffer on every strike. Test deliberate overlaps separately. Preserve energy still in the string and avoid accidentally erasing the first pick's delayed tail on a rapid second stroke.

### PHY-4 • Membrane decay and repeatability

**Kernel.** Set pitch 250 Hz, pitch drop zero, hardness one and buzz zero. Project onto the fundamental over 40 ms windows starting at 50 and 150 ms. Each window contains ten nominal cycles. Estimate time to a 60 dB amplitude drop by dividing six by the measured positive dB drop over 0.1 seconds. This is an early free-decay estimate. Other modes and numerical limits can affect it.

| Requested seconds | 48 kHz estimate | 96 kHz estimate |
|---:|---:|---:|
| 0.15 | 0.150078 | 0.150118 |
| 0.45 | 0.451135 | 0.240262 |
| 1.00 | 0.480384 | 0.240564 |
| 4.00 | 0.480642 | 0.240574 |

This confirms the [radius limit](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-synth/src/membrane_drum.rs#L220-L226) predicted analytically in the synthesis chapter. Changing the limit alone also changes the excitation gain proportional to `1−r`. Test initial loudness, sustained energy and numerical sensitivity of the lowest mode at each rate. Alternatively, present an effective decay range if a short ring is deliberate.

**A second result affects offline repeatability.** Trigger at frame zero and exactly five seconds later with identical parameter settings. Render one instance in 16-frame chunks and another in 127-frame chunks, both split precisely at the strike. First-hit waveform differences round to zero. The second hit differs by a peak of **0.2147621**. [Noise generation](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-synth/src/membrane_drum.rs#L169-L196) and [sleep accounting](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-synth/src/membrane_drum.rs#L281-L311) explain how silent processing can advance the random stream to different points. The number of draws can depend on which block crosses the sleep threshold. Separate the impact random stream from snare noise, and derive repeatable streams from a patch seed, voice identity and strike index. A deliberately varying humanization mode can still reproduce identical event histories.

A [reset](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-synth/src/membrane_drum.rs#L159-L167) clears resonator and exciter states but retains trigger history and RNG state. Sending a high trigger, rendering 2048 samples, resetting and sending another high produced silence on the second attempt, with trigger readback still 1. A low-to-high transition restored a peak of 0.608090. This can be intentional held-gate semantics. Distinguish a transport reset from clearing an active body's energy, and specify whether either operation should restore the seed or re-arm the edge detector.

### PHY-5 • A pluck survives its declared graph tail

A native `InputRaw → plucked-string → Output` graph excited by a 0.1 impulse at 220 Hz and 2.5 s decay reports `Some(0)` tail. The peak in the first block is 0.084650 and the RMS from 0.75 to 1 s is 0.000067359. [The adapter](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-synth/src/pack.rs#L181-L206) has no tail override and inherits [the node default](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-node/src/custom_node.rs#L963-L969). Continuous bow-pressure drive makes a simple delay-derived bound unsafe as well. Verify the end of an offline region, an idle input track and host latency/tail metadata separately. The graph continued to produce a tail in the measured case. A host using the reported upper bound can truncate it.


## The smallest physical interaction worth sharing

[IRCAM Modalys accesses](https://support.ircam.fr/docs/Modalys/current/Accesses/index.html) identify both a location on an object and an axis of motion. [Its connections](https://support.ircam.fr/docs/Modalys/current/Connections/index.html) relate moving points through different laws. A useful primitive for Manifold would be a contact inside a physical processor. Pressing, scraping, damping and striking could all interrogate the same point state. This is a design proposal for the pack, with no requirement for new whole-graph signal kinds.

A contact needs an object ID, a coordinate convention and an axis. An interaction reads motion at one or more contact points, computes forces and returns those forces to the bodies. A pickup observes motion without applying force. Distinguish those roles even where the same interpolation code is used. If a point velocity is `vₚ = bᵀ v`, then applying a force `F` as generalized forces `b F` gives `vᵀ (b F) = F vₚ`. This equality is a simple power test for the spreading and observation weights. Include quadrature weights and mass normalization consistently when moving between grid points and modes. Merely keeping both weights in the range 0–1 does not enforce energy consistency.

A normalized location can be relative to an active string length, or fixed in physical space while the player stops the string at different places. [String Studio's geometry and exciter controls](https://www.applied-acoustics.com/string-studio-vs-3/manual/) demonstrate the practical distinction. An electric guitar pickup sits under a particular part of the instrument. Moving a finger changes its fractional position relative to the vibrating length. A virtual pluck always at one fifth of the active length instead retains a characteristic family of spectral nulls. Offer both conventions. For a moving contact, account for the work done by the moving constraint. In `d(bᵀq)/dt` there is also a `(db/dt)ᵀq` term. A stationary energy proof cannot certify a moving finger.

### Executable hammer against eight modes

The independent `impact` function in [physical-probe.rs](physical-probe.rs) tests a physical property absent from an ordinary envelope-triggered noise source. A hammer has its own motion, and striking a moving set of modes changes the subsequent force. The experiment uses an 8 g mass, eight harmonic oscillators with modal mass 5 g each, nominal fundamental 110 Hz and a quadratic unilateral contact. It omits air, felt losses, bridge, damping, gravity and action mechanics. The constants are illustrative. [Numerical modeling of musical collisions](https://www.research.ed.ac.uk/en/publications/numerical-modeling-of-collisions-in-musical-instruments/) provides context for energy-balanced treatment of contact.

Let hammer coordinate `y` increase toward the string, `qᵢ` be modal displacement, `bᵢ=sin(i π x)` for normalized strike location `x`, and compression `d=y−Σ bᵢ qᵢ`. The potential is `V(d)=K max(d,0)³/3` with `K=2×10⁸ N/m²`. Force on the hammer is negative, and generalized force on each mode is `bᵢ F`. Use a midpoint update for the free linear motion of each mode. For timestep `h`, the updated position is affine in the contact force.

```text
Aᵢ          = 1 / (1 + h² ωᵢ² / 4)
qᵢ_free     = qᵢ + h Aᵢ (vᵢ − h ωᵢ² qᵢ / 2)
βᵢ          = h² bᵢ Aᵢ / (2 mᵢ)
qᵢ_next     = qᵢ_free + βᵢ F
α           = h² / (2 m_hammer) + Σ bᵢ βᵢ
d_next      = d_free − α F
F           = (V(d_next) − V(d)) / (d_next − d)
```

Here `d_free` includes both the free hammer and string motion. At equal positive endpoints the divided difference tends to `K d²`. The implementation uses the cancellation-free cubic factorization whenever both endpoints are nonnegative. For separated contact the force is zero. Since `α` is positive and the potential convex, increasing the trial force decreases or preserves the predicted contact force. The only nonlinear unknown is scalar, irrespective of the number of modes. The upper bracket `K max(d,d_free,0)²` follows from the largest possible derivative on that interval. The reference uses 48 bisection steps on contact to make numerical error easy to distinguish from model error.

The energy identity follows directly. The work on the hammer and string together is `−F(d_next−d)`. With the divided difference this equals the negative change in contact potential. The midpoint linear update preserves the corresponding work identity for the quadratic kinetic and modal energies. Test the sum of all three terms, including the stored contact potential **during** impact. Checking only the energy in the rendered pickup misses both the hammer and unobserved modes.

**Independent measurements at 48 kHz.** The diagnostic runs 50 ms from initial touch. Duration counts the first consecutive run of steps with positive contact force. Peak is the largest average force over a step in the simulation. Transfer is total modal energy at 50 ms divided by starting hammer energy, including the effects of any later contacts.

| Position | Speed m/s | First contact ms | Peak N | Transfer | Sixth mode share of initial energy |
|---:|---:|---:|---:|---:|---:|
| 0.50 | 0.1 | 7.5417 | 0.7336 | 32.85% | below 10⁻²⁹ |
| 0.50 | 1.0 | 1.4792 | 11.7778 | 47.01% | below 10⁻²⁹ |
| 0.50 | 3.0 | 0.4375 | 48.8321 | 51.83% | below 10⁻²⁹ |
| 0.22 | 0.1 | 6.1667 | 0.4241 | 67.87% | 0.563% |
| 0.22 | 1.0 | 1.3750 | 9.1824 | 70.02% | 0.272% |
| 0.22 | 3.0 | 0.4167 | 42.2041 | 76.34% | 2.688% |

Maximum relative energy drift stayed below `6×10⁻¹⁵` across all twelve position, speed and sample-rate combinations, including 96 kHz. At 96 kHz, position 0.22 and 1 m/s, first contact was 1.375 ms, peak force 9.2360 N and transfer 70.09%. Agreement on energy alone does not prove agreement on force, tuning or timbre. Changing the integration rate alters time resolution and the numerical modal frequencies. Increase mode count independently of integration rate. A short contact can excite substantial energy above the eight-mode cutoff. Introducing a finite hammer width provides a physical high-frequency spatial filter.

This small model demonstrates why simply scaling one excitation by velocity cannot reproduce every trajectory. Duration and modal energy distribution changed. The sixth mode vanished at the centre and varied non-monotonically at the off-centre point. A production experiment should compare against scaled impulses at fixed loudness. Reduce the iteration count, measure force and energy residuals, add passive contact losses and test simultaneous contacts. With several points the scalar `α` becomes a matrix of mutual driving-point compliances. Two independent sequential solvers can introduce artificial order dependence. Swap their evaluation order and compare net work.

## Building a playable string family

### Plucked, muted and prepared strings

**Available recipe.** Start with `pluckedString` per allocated voice. Connect pitch to `freqHz` and use a single clean gate edge for the internal pluck. The [gate branch](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-synth/src/plucked_string.rs#L328-L355) triggers only above 0.5 and clamps burst velocity. A plain binary gate therefore supplies a full-strength pluck. The separate [trigger parameter](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-synth/src/plucked_string.rs#L122-L127) has an inclusive threshold and no velocity argument. A fading gate is a poor encoding for a quiet stroke. For an independent velocity curve, route a short envelope-controlled audio burst into `exciter` and keep the internal gate low. The [stereo input](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-synth/src/plucked_string.rs#L352-L356) is averaged to mono. Add a parallel contact-noise send outside the string if width needs to survive.

Test three independent controls. Change the spectral tilt of the initial burst while keeping loop brightness fixed. Change loop brightness without modifying the burst. Then vary a damper only after onset. Measure the change in attack centroid and the decay slopes of at least five partials. The first two controls ought to affect different time intervals. Reducing a final VCA can approximate muting, but it leaves mechanical energy available when the VCA opens again. A hand damper removes energy locally, so a subsequent stroke meets a different string.

**Extensions.** [Faust's open-string and pickup building blocks](https://github.com/grame-cncm/faustlibraries/blob/ed5bc32ef5f6eae360805c9bf92357457cb77a52/physmodels.lib#L964-L1073) separate waveguide length, excitation location and observation. [Research on plectrum interaction](https://www.dafx.de/paper-archive/details/_B8kl7InKAjA221WjmV8Eg) models a flexible pick through contact and release. A first compact plectrum could store transverse displacement, spring stiffness, damping and a release boundary. A downstroke and upstroke can have opposite sign. Check whether reversing direction reverses the expected initial displacement and whether the release force depends on approach speed. Avoid retriggering the same burst every time the gesture crosses a MIDI threshold.

[Preparation 2](https://physicalaudio.co.uk/products/preparation-2/) documents pairs of strings, fret contact, bowed and external excitation. [String–fret modeling](https://www.dafx.de/paper-archive/details/V4Cf7-bGBHWqxAXcEo5eEQ) motivates retaining the direction of motion at a contact. For a prepared-string patch, begin with two slightly detuned waveguides and a mass constrained between two unilateral contacts. A rattle should begin only after motion exceeds the clearance. Record impacts per second, total contact work, spectral change and decay after lowering the input. With large clearance there should be no impacts. With zero initial energy the attachment must remain still. With the attachment removed, the two strings should agree with their independent references.

For a **natural harmonic**, place a localized velocity damper at a fraction of the speaking length, excite the string elsewhere, then release the damper. A point damper at one third of the length ideally preserves modes with nodes there. A finite finger pad weakens that cancellation predictably. Compare this with filtering a recorded pluck. Only the physical state should retain altered energy when the finger lifts. For a **hammer-on**, introduce a moving stopping contact with finite rise time and retain the existing waves. For a **pull-off**, add a controlled sideways displacement before release. For a **slide**, vary the effective contact position while tracking the moving boundary's work. Validate pitch path, residual vibration behind the stop and collisions against frets.

### Bow changes and finger pressure

[The native bow implementation](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-synth/src/bowed_string.rs#L319-L376) splits propagation into nut and bridge paths, computes relative velocity, applies friction and advances both delay lines at twice the host rate. [The body constants](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-synth/src/bowed_string.rs#L150-L180) include resonances at 280, 510 and 1450 Hz. The body is observed after the bridge signal has been computed. Compare [STK's bowed string](https://github.com/thestk/stk/blob/6aacd357d76250bb7da2b1ddf675651828784bbc/include/Bowed.h#L104-L125), which also uses the velocity difference between bow and returning string waves, and [Faust's bowed-string composition](https://github.com/grame-cncm/faustlibraries/blob/ed5bc32ef5f6eae360805c9bf92357457cb77a52/physmodels.lib#L2088-L2155). These are useful inspectable control paths. Their similarity establishes a modeling family without establishing equivalent calibration.

**Available recipe.** Disable vibrato and minimize body level while calibrating sustained motion at several pitches. Start the gate once, hold it, then map pressure to a bounded path through the bow-force and speed parameters. Trace the onset delay, stable fundamental, period-to-period variation and noisy intervals. Change bow position in a separate pass. The [force coefficient](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-synth/src/bowed_string.rs#L278-L285) changes the slope of a relative-velocity curve. A larger number is not guaranteed to make a proportionally louder note. Build a two-dimensional response map before choosing an expressive mapping.

**Extension.** Model signed bow speed and normal force independently. [Modalys bow connections](https://support.ircam.fr/docs/Modalys/3.8.0/Connections/connection_bow.html) use separate axes. [Two-polarisation bowed-string research](https://www.research.ed.ac.uk/en/publications/two-polarisation-finite-difference-model-of-bowed-strings-with-no/) includes normal contact, fingerboard and nonlinear friction. [Zheng, Darabundit and Scavone's yehu work, DAFx 2026](https://dafx26.mit.edu/assets/papers/DAFx26_paper_43.pdf) combines two stiff strings, bridge coupling, bow-hair elasticity and a stopping finger. This suggests treating a second sounding string as a recipient of bridge motion even when the bow touches only one.

Use four performance tests. Reverse bow speed through zero without releasing the note. Lift the bow and let residual string energy decay. Move a lightly touching finger to a harmonic node, then press into a firm stop. Finally cross between strings without restarting both bodies. Compare the bridge energy, contact state, audible onset and pitch continuity to a note-off/note-on control. For the friction element alone measure power against relative motion with a declared sign convention. The friction law should dissipate relative motion while the player supplies energy through the moving bow. A requirement that the entire instrument's energy always decrease would reject legitimate sustain.


## Keyboards need an action as well as a resonator

[The Pianoteq manual](https://www.modartt.com/user_manual?product=pianoteq) documents progressive pedals, timbral effects of the soft pedal and separate action and damper sounds. [Roland's pedal examples](https://cdn.roland.com/assets/media/pdf/Digital_Piano_2010_Sales_Manual.pdf) provide another practical reference for partial damping. In Manifold, [the allocator](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-core/src/voice_allocator.rs#L288-L317) interprets CC64 as down at values of 64 and above. This is appropriate for a binary sustain gate. It loses the continuous damper depth needed for some acoustic behaviours. Retain the raw controller value alongside that gate for a physical keyboard.

### Allocate keys, hammer strikes and bodies separately

A proposed acoustic keyboard has three lifetimes. A **key** stores travel, down state, damper lift, sostenuto capture and whether the mechanism can re-arm. A **strike** owns an occurrence ID, hammer position, incoming velocity and contact state. A **resonating group** can include several nearly tuned strings, one or more polarizations, and shared soundboard modes. A repeated note changes the energy of a group already in motion. Stealing the previous event's voice must not necessarily erase its strings.

Begin with an inexpensive approximation. Split each note into a short contact sound, a pitched string or modal voice and a send into a shared body. Use velocity for both impact energy and duration. The first part can be a filtered noise pulse or an authorized excitation recording. Use the per-voice envelope as a deliberate allocation signal. Keep the shared body after the voice bus. During a held pedal, compare the summed body resonance to [parallel second-order sustain simulation](https://dafx.de/paper-archive/2008/papers/dafx08_37.pdf). This approximation can create a resonant cloud. Test the more specific case of silently raising just one damper and listening for that note alone. Achieving that selectively requires per-key damper state or an equivalent controlled resonant bank.

A deeper implementation replaces the noise pulse with the hammer experiment, then adds a damped soundboard and directional bridge contact. Measure one-string and three-string cases at equal total starting energy. Close detunings should create audible beating. Coupling at the bridge changes how fast energy moves between the strings and board. Compare the decay of the sum and difference of two string velocities. A common bridge driven by their sum can leave an opposing motion relatively weakly coupled. A generic stereo detune and reverb can sound wide without reproducing this decay structure.

| Performance test | State transition to preserve | Diagnostic |
|---|---|---|
| Slow silent depression followed by an adjacent hard strike | Damper raised while hammer has insufficient speed to launch | No initial impact. Later sympathetic motion is greater than with the damper closed. |
| Release and quickly repeat the same pitch | Key re-arms, previous string displacement remains | Compare the second onset at several phases of the first decay. Preserve event ownership when a late first release arrives. |
| Half-pedal sweep | Continuous felt contact changes modal losses | Sweep CC64 from 0 to 127 in single steps. Measure post-release band decay and ensure the physical damping curve has no unintended jump at 64. |
| Repedal after release | Remaining vibration is caught only to the extent it survives | Shorter gaps retain more energy on average. Fully decayed strings cannot be revived by restoring a stale state. |
| Sostenuto | Capture the eligible keys at pedal onset, track later notes separately | Subsequent staccato notes should damp while captured notes continue. Test interaction with the ordinary sustain pedal. |
| Una corda or soft action | Change strike distribution, contact and hammer colour | Compare loudness-matched spectra and coupled beating. A gain-only implementation should be described as a simplified control. |
| Key lift and damper noise | Separate the mechanical action from string sound | Vary a supplied release-speed control. Keep the noise path outside the latched sustaining voice so it can fire even after voice reuse. |

For an electric piano, [a port-Hamiltonian example](https://www.dafx.de/paper-archive/details/-yZbry8ifMSIfcYcvZTpfA) treats hammer, cantilever and pickup as distinct components. A useful novel instrument would couple the same hammer contact to a tine and a lightly detuned resonating bar. Change the gap of a nonlinear observation function to alter the pickup's harmonic content. If that pickup is declared passive observation only, the tine's state must stay unchanged when the gap moves. Injecting the observation back into the structure would instead require a physical force law and an energy budget. That distinction carries over to prepared electric strings and electromagnetic sustain.

## Reeds, brass and air jets

[SWAM Saxophones](https://audiomodeling.com/products/swam-saxophones) makes independent fingering and dynamics a central part of performance. The [expression guidance](https://kb.audiomodeling.com/support/solutions/articles/206000050973) is particularly instructive. A note-on can initiate an attack while continuing breath controls the subsequent phrase. Manifold can prototype this mapping now. Derive a breath lane from a controller, use note gate only to initialize tongue motion, send filtered noise to a pitched body, and let pressure vary both injected level and spectral tilt. Use a separate release for the breath return. This creates an expressive wind-like sound. It cannot establish a self-excited reed threshold or a lip-controlled register change.

### Shared control surface and model-specific laws

| Family | Primary implementation | Minimal interaction | Distinguishing gesture |
|---|---|---|---|
| Single reed | [STK BlowHole](https://github.com/thestk/stk/blob/6aacd357d76250bb7da2b1ddf675651828784bbc/include/BlowHole.h#L121-L153) and [Faust clarinet mouthpiece](https://github.com/grame-cncm/faustlibraries/blob/ed5bc32ef5f6eae360805c9bf92357457cb77a52/physmodels.lib#L2516-L2560) | Differential pressure, nonlinear reed opening and return wave. A register vent and tonehole are separate junctions in the STK implementation. | Hold fingering, sweep pressure through onset and closure, then open a vent without resetting the pressure history. |
| Lip reed | [STK Brass](https://github.com/thestk/stk/blob/6aacd357d76250bb7da2b1ddf675651828784bbc/include/Brass.h#L99-L118) and [Faust brass](https://github.com/grame-cncm/faustlibraries/blob/ed5bc32ef5f6eae360805c9bf92357457cb77a52/physmodels.lib#L2909-L2940) | Lip resonance driven by pressure difference, aperture mapping and bore feedback. | Change lip tension and breath while holding valve state. A different bore resonance can become dominant. |
| Air jet | [STK Flute](https://github.com/thestk/stk/blob/6aacd357d76250bb7da2b1ddf675651828784bbc/include/Flute.h#L116-L136) and [Faust flute](https://github.com/grame-cncm/faustlibraries/blob/ed5bc32ef5f6eae360805c9bf92357457cb77a52/physmodels.lib#L3054-L3082) | Jet travel delay, nonlinear jet deflection and bore reflections. | Change jet time at fixed bore length, then change embouchure location. Track oscillation threshold, register and noisy attack. |

The Faust brass and flute sources document pitch corrections tied to the entire loop, including lip or jet interaction and termination filters. This is a useful caution for calibrating a new pack. Solving a bare tube's length from the nominal note gives a starting condition. The playing frequency may move under breath pressure and articulation. Measure the actual loop with the default technique. Expose an optional performance-tuning correction independently of the physical lengths.

### Reed prototype

Use the existing custom node interface to prepare short bidirectional propagation paths. Work in one sign convention throughout. With pressure-wave components `p⁺,p⁻` and characteristic impedance `Z`, total pressure is `p⁺+p⁻` and volume velocity is `(p⁺−p⁻)/Z`. Let the mouth pressure minus bore pressure be `Δp`. A simplified inward-striking reed has an opening `a=max(0,a₀−cΔp)` and an idealized flow proportional to `a sign(Δp) sqrt(abs(Δp))`. This is a candidate quasistatic law, omitting reed inertia, viscous corrections and leakage. Specify SI units or document normalization. [The wave digital reed](https://www.dafx.de/paper-archive/2003/pdfs/dafx38.pdf) is a useful numerical reference for handling the resulting implicit relation.

When the incoming wave is known, the outgoing wave appears in both bore pressure and volume velocity. Solve the boundary relation locally. Near closure, detect the closed branch explicitly. The open branch can be non-monotone, so the monotone uniqueness argument for the [diode circuit](circuits.md) does not transfer automatically. Find physically valid candidate branches, reject negative openings, define continuity across pressure changes, and test a slow ramp in both directions. Add a dynamic reed only after the algebraic model's onset and closure are understood. A model with reed inertia may need a bounded collision solve at the lay.

Separate thermal or viscous bore loss, open-end radiation and vent junctions. A simple stepped cylinder can start with several fixed lengths and frequency-dependent reflection. Use valid passive reflection magnitudes for fixed, normalized wave variables. For a tonehole, conserve pressure at the junction and sum outward volume velocities to zero before adding a shunt termination. [Guillemain and Terroir](https://www.dafx.de/paper-archive/2006/papers/p_083.pdf) study nonlinear losses at the open hole. Measure whether a level-independent shunt is adequate across soft and forceful articulations. A register vent need not act like cutting the tube to a new length. Its location and impedance selectively affect resonances.

**Performance probes.** Tongue by briefly reducing incoming flow while the tube continues ringing. Finger quietly before the breath arrives. Slur between fingerings while sustaining pressure and then reverse the order. Compare a complete reset against preserving travelling waves. Add breath noise before the mouthpiece and compare it against a parallel post-output noise bed. At equal noise level the first can seed oscillation and interact with the tube. For a growl texture, modulate the driving pressure or an upstream tract, then compare its sidebands and onset to a post-filter tremolo. Distinguish a playable approximation from a validated acoustic mechanism.

### Brass and flute extensions

For brass, start with one resonant lip oscillator and a bounded aperture, coupled to a measured or designed bore impedance. Test a lip-frequency sweep at fixed tubing, then hold lip resonance and move the tuning slide. The musical test is a lip slur without a MIDI retrigger. A more complete instrument includes valve transitions. [A finite-difference valved brass environment](https://www.dafx.de/paper-archive/2015/DAFx-15_submission_55.pdf) separates instrument geometry from lip frequency, pressure and valve openings. With a partially moving valve, preserve what happens to pressure stored in the temporarily bypassed branch. A crossfade between two static pitches gives a different transient. Measure short half-valve gestures, reopening a branch and a sustained mute change. Only add amplitude-dependent wave steepening after quantifying harmonic growth along the bore and the required internal sample rate.

For flute, a separate jet delay makes mouth motion a first-class performance parameter. Use two bore sections returning to an embouchure junction. Compare lip-to-edge delay against total bore delay in a sweep while recording the dominant regime and pitch. Keep a noise source under deterministic seed control. A jet that transitions from noisy air to stable oscillation should be tested over a continuous breath ramp. A sampled attack blended into an oscillator remains useful for a cheaper approximation. Treat key clicks, breath turbulence and radiated tone as distinct observation paths so that a microphone-position control can balance them without altering the solved excitation.


## Percussion, extended techniques and spatially distributed models

### The current drum can answer several useful questions

[The membrane table](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-synth/src/membrane_drum.rs#L12-L32) stores twelve ratios and a radial/other distinction. [Strike weighting](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-synth/src/membrane_drum.rs#L193-L227) changes with position, and hardness changes both the burst and spectral weights. The pitch trajectory affects the [instantaneous mode frequencies](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-synth/src/membrane_drum.rs#L233-L269). A [second noise process](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-synth/src/membrane_drum.rs#L271-L286) supplies the snare sound. The excitation is launched by the strike. It does not detect a wire colliding with a moving bottom head. The radial switch is useful for a simple gesture, while an arbitrary two-dimensional strike would need richer spatial information.

Build a dry reference with pitch drop off, hardness fixed, inharmonicity one and no buzz. Sweep the strike position while recording each mode's first 50 ms. Then turn on the drop and repeat at three velocities. [The strike initialization](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-synth/src/membrane_drum.rs#L100-L106) sets pitch envelope and exciter from the same velocity. The pitch excursion is therefore velocity dependent. Separate that effect from the level change before fitting a drum. Finally compare buzz-only changes with otherwise repeated deterministic hits. A shared noise stream can alter the mallet noise sequence when buzz draws additional samples. For a clean comparison, use independent random streams for contact and wire.

**Two-head snare.** Start with two modal surfaces and a low-frequency cavity degree of freedom. Couple the surfaces to cavity pressure with consistent signs for their opposing normals. Verify a low mode that changes the enclosed volume and a motion that largely preserves it. Add one wire with a unilateral gap to the lower head. Drive the upper head while damping the bottom head, then repeat with the wire disengaged. A wire should respond to a resonant disturbance arriving after the initial strike. [Bilbao's snare study](https://www.research.ed.ac.uk/en/publications/time-domain-simulation-and-sound-synthesis-for-the-snare-drum/) models a distributed system including air. [The energy-conserving collision work](https://www.research.ed.ac.uk/en/publications/an-energy-conserving-finite-difference-scheme-for-the-simulation-/) treats mallet and wire interactions. A reduced two-surface model is a testable stepping stone. Measure head-to-head transfer, number of impacts, buzz onset, decay and energy loss when the wires touch.

**Cymbal, gong and bowed plate.** [Physical Audio Modus](https://physicalaudio.co.uk/products/modus/) documents connected strings and plates with nonlinear springs or rattles. [Mutable Instruments Elements](https://github.com/pichenettes/eurorack/blob/f4cfa7697095a28d292bff758beb51deb49b5a86/elements/dsp/voice.cc#L122-L169) exposes independent excitation paths. [Its resonator](https://github.com/pichenettes/eurorack/blob/f4cfa7697095a28d292bff758beb51deb49b5a86/elements/dsp/resonator.cc#L141-L185) mixes modal observations with a smaller bowed subsystem using delayed band-pass responses. A Manifold patch can already combine impulses, noise and external audio into independent modal banks. For a physically interactive version, use a plate mode basis and a contact travelling along the rim. A sustained friction element should act on returning plate velocity. Add a second surface via a bounded nonlinear spring. Compare against a static inharmonic modal bank at equal initial spectrum. Excite one low mode and test whether energy reaches initially silent modes **before** output saturation. This distinguishes structural coupling from extra harmonics added by a final limiter.

**Brush, scrape and roll.** A brush can begin as a bounded set of weak, short contacts distributed along a moving path. Map travel speed to encounter rate, normal force to available contact work, and footprint width to spatial smoothing. Avoid adding energy twice by multiplying both the number and strength of collisions by the same pressure value. Verify quiet behaviour at zero velocity on a stationary body. A rough bow or scrape on a moving object can still exchange energy at zero player velocity. For a roll, compare a repeating trigger train to a bouncing mallet whose next contact depends on rebound velocity and surface phase. Inspect inter-impact timing, stroke strength and the transition to continuous contact. Cap the number of collision events per step and define a sustained-contact fallback.

### Choose a basis by the interaction it must preserve

| Representation | Best first use | What can go wrong |
|---|---|---|
| Independent damped modes | Struck bars, measured resonant bodies, low-cost sympathetic beds | Missing signs and modal masses prevent physically meaningful force return. High-frequency truncation biases short impacts. |
| Delay lines with scattering and losses | Nearly one-dimensional strings and air columns | Phase from fractional delay, losses, dispersion and junctions detunes notes. Moving lengths can inject work. |
| Connected modal bodies | Prepared strings, plate-to-plate interactions and electric tines | A small number of modes can misrepresent point compliance. Multiple contacts share a coupled solve. |
| Finite differences in one or two dimensions | Moving boundaries, distributed wires and scrape paths | Grid dispersion, numerical stability, interpolation and boundary conditions constrain the playable range. |
| Offline field simulation with a reduced runtime body | Complex shell or soundboard with a few known contact positions | A model identified from one output can miss spatial variation and the force-to-motion relation at its input. |

A simple cost boundary is worth calculating. For the ideal two-dimensional lossless wave equation on a square grid using the standard explicit centred five-point scheme, the Courant number `c Δt / Δx` must be at most `1/√2`. This follows by substituting Fourier modes into the second-difference update. The largest sum of the two squared half-angle sines is two. With an illustrative membrane wave speed of 80 m/s and a 48 kHz update rate, spacing must be at least about 2.36 mm for this scheme. A 0.30 m square divided into 120 intervals uses 2.5 mm spacing, just inside that bound. Its 119² interior nodes require about **680 million grid updates per second**, before contacts, damping or boundary work. A circular mask lowers the active count. A stiff plate introduces fourth-order spatial terms and needs a different bound. A 3D air enclosure adds another dimension of state.

For comparison, 16 voices with 32 modal coordinates at 48 kHz imply 24.576 million scalar mode updates per second. Updating every pair of modes naively would multiply that by 32. An attachment at a single point only needs a weighted sum and a force distribution if the contact equations reduce as in the hammer experiment. This is a strong reason to start with a few contacts. Count simultaneous point interactions separately from the number of retained modes. The operation counts are illustrative, and a grid update and a modal update cost different amounts.

[Hybrid finite-difference and modal body research](https://www.dafx.de/paper-archive/details/nzBPNEmLadPzxDRTB88Xlw) supports separating an evolving string from a scalable resonant body. [Diaz and Sandler, DAFx 2025](https://www.dafx.de/paper-archive/2025/DAFx25_paper_35.pdf) describe differentiable accelerated modal simulation and inverse modeling. A good use here is offline fitting. Measure authorized or synthetic responses at several strike and pickup positions. Fit frequencies, losses and signed spatial weights. Hold out at least one position, one dynamic range and one gesture. Score frequency error, decay error, transfer polarity and contact force. A single response can fit well even if physical parameters are unidentifiable. Report parameter ambiguity and keep a reference response set.

### Proposed portable resource

Prepare a versioned description of the body with a coordinate system, physical scale, stable mode IDs, natural frequencies, damping units, modal mass or normalization convention, signed force and pickup weights, observation type, contact widths, maximum simultaneous interactions and provenance. Keep rate-dependent coefficients separate from the portable values. Validate finite values and physically sensible signs. Positive damping and modal masses are necessary for this passive reference family. A custom active instrument can declare a distinct policy. The [current mode-table helper](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/packages/manifold/device-instances.js#L232-L249) accepts ratios, decay and amplitude. Preserve that path for today's artistic tables. A richer format requires its own documented representation and compatibility checks.

The audio processor owns the evolving displacements, velocities, wave histories, moving attachments, damping states and random streams. The host owns construction and preparation. Keep same-sample physical interactions local to a bounded custom pack node. Route external excitation, expressive controls and observation signals over the existing typed graph. Build resources off-thread and release replaced memory away from rendering. State migration must know which body and which coordinate convention the stored values belong to. Blindly copying mode index 7 after reordering or retuning can create energy. Use a validated projection or a short overlap when the basis changes.

## Delivery order and acceptance

1. **Make a repeated performance trustworthy.** Resolve the five measured behaviours first. Record the exact source revision, deterministic seed, gesture timestamps, graph route, rate and block partition. Test every fix against the original fixture and a case that ought to remain unchanged. Preserve audible compatibility deliberately for patches built around earlier behaviour.
2. **Build one measured struck body.** Use the independent contact fixture as a numerical reference. Add controllable passive loss and finite force width. Verify nodal cancellation, monotone total energy loss without external work and repeatability at 44.1, 48 and 96 kHz. Keep the energy diagnostic before output conditioning. Compare one controllable hammer against a bank of scaled impulse responses.
3. **Add a contact that stays active.** Use a damper or finger stop first, followed by signed bow motion. Demonstrate lifting a finger during a sustained note and moving a stop without reinitializing the instrument. Test retained energy across note stealing, a missed release and panic.
4. **Prototype one closed-loop wind family.** A reed, a vent and a lossy tube provide three distinct behaviours to prove. Require a repeatable pressure-dependent onset, a fingertip transition that preserves bore state and a verified finite recovery after reed closure. Keep the cheaper expressive patch available as a control.
5. **Spend the spatial budget where it is audible.** Promote a grid or a more expensive multi-contact body only if a held-out gesture exposes a deficiency in the reduced model. Report worst callback times for simultaneous strikes, rapid control changes and overlapping transitions. Include stressed mobile and browser execution separately from native desktop results.

All instrument recipes here are proposals. The diagnostic bundles no peer code, samples, mode tables or fitted product parameters. Check each source file's license and any measurement or preset rights independently before reusing implementation material. Reproduce the physical behaviours with original assets and tests that fit the repository's distribution terms.
