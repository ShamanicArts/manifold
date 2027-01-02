# Which synth behaviours recur across seven different instruments?

**The strongest common ground is in note handling.** All seven instruments document an option to suppress a fresh envelope attack on overlapping keys and all seven can detune a stack triggered by one key. Those answers hide three different engineering decisions. Who owns the held notes? Does a fresh attack reset the oscillator? Does a stack spend whole voices or just oscillator lanes? A single “legato” or “unison” switch in an instrument editor cannot specify all three.

## How to read this panel

This is a purposive sample of seven instruments from seven makers or projects. The four hardware choices cover a desktop hybrid, a compact analogue/digital keyboard with an extensible engine, a touch-controlled paraphonic synth and a multitrack FM instrument. The three software choices cover a commercial plug-in, a community-maintained open-source synth and a native DAW instrument. This gives specialist architectures a place alongside more conventional subtractive and wavetable designs. The panel favours instruments with substantial public manuals and multiple sound generators. It could easily overstate support relative to simple monosynths or single-engine devices.

One product gets one vote, even if it contains many engines. Count factory functionality, including a selectable engine or voice mode. No third-party extensions, custom oscillator code, external MIDI processors or extra devices in a rack. A capability available in one mode need not coexist with the other five. The software host exception is reported separately. Manifold is the comparison target and is outside the denominator. This is a documentation review on 25 December 2026. No peer was played, measured or scored for quality. No market-share, usage or historical trend follows from these counts.

| Test | Minimum qualifying behaviour | Near miss excluded |
|---|---|---|
| **L** · Overlap | In a monophonic or stacked mode, hold key A, then depress B. At least one note envelope can skip a second attack by user choice. | Fingered glide alone. A separate check below asks which envelope and where the contour resumes. |
| **R** · Phase reset | Choose a repeatable start phase for an audio oscillator on a fresh note trigger. A fixed reset switch suffices. | LFO retrigger, inter-oscillator hard sync or only a relative alignment of stack members. |
| **U** · Unison | One pitch command starts at least two nominally unison instances with adjustable pitch separation. | Fixed doubling, chord intervals, stereo pan alone or a chorus insert. |
| **F** · Oscillator modulation | Vary the depth of one pitched oscillator or operator modulating another's frequency or phase. A dedicated hidden modulator qualifies. | Ring modulation, fast modulation envelopes, or playing back a table containing FM timbres. |
| **T** · Tuning | Author or import a pitch table or scale capable of assigning pitches to multiple keys outside twelve-tone equal temperament within the instrument. | One reference frequency, a scale quantizer, per-note bends sent by another device. |
| **C** · Controller routing | The player can assign a continuous physical or virtual controller to two distinct parameter destinations responding to the same movement. | A fixed vibrato path, opposing directions of a joystick, note number, or velocity sampled only at onset. Independent amounts are checked separately. |

**Y** indicates direct documentation. **P** indicates a related behaviour with a missing guarantee. **H** indicates an integrated host feature. **?** means unresolved in the cited material, including when the manual documents only a nearby control. Counts are lower bounds over **all seven**, without dropping unknowns. The two-letter keys lead to the exact reference notes below.

| Instrument | L | R | U | F | T | C |
|---|---|---|---|---|---|---|
| Novation Peak | Y PL | Y PR | Y PU | Y PF | Y PT | Y PC |
| Korg minilogue xd | Y KL | ? KR | Y KU | Y KF | Y KT | ? KC |
| Arturia MicroFreak | Y AL | ? AR | Y AU | Y AF | ? AT | Y AC |
| Elektron Digitone II | Y DL | Y DR | Y DU | Y DF | ? DT | Y DC |
| u-he Hive 2 | Y HL | Y HR | Y HU | ? HF | Y HT | Y HC |
| Surge XT | Y SL | Y SR | Y SU | Y SF | Y ST | Y SC |
| Ableton Wavetable | Y WL | P WR | Y WU | Y WF | H WT | Y WC |
| **Direct / all** | **7/7** | **4/7** | **7/7** | **6/7** | **4/7** | **6/7** |
| **Hardware / software direct** | 4/4 · 3/3 | 2/4 · 2/3 | 4/4 · 3/3 | 4/4 · 2/3 | 2/4 · 2/3 | 3/4 · 3/3 |

Two changes of definition move the counts. Accept onset alignment between detuned oscillators without proof of an identical absolute phase on successive strikes and **R becomes 5/7**. Include a host tuning system explicitly documented to support the instrument and **T becomes 5/7**. Restrict L to a claim about the *amplitude* envelope alone and KL needs further evidence. Require separate amounts on both controller routings and five manuals make this particularly clear (PC, AC, HC, SC, WC). DC establishes four targets. The exact depth operation was only partially accessible in the reviewed PDF extracts.

## Reference notes

The web titles link to official online manuals. Section names identify controls inside long HTML pages. PDF page links use the viewer's page numbers. Product names identify the behaviour studied. All descriptions below are paraphrases.

### P · [Novation Peak in detail](https://userguides.novationmusic.com/hc/en-gb/articles/25494693870354-Novation-Peak-in-detail)

* **PL** · Multi-Triggering, MonoTrig. In Mono or MonoLG, Legato skips to sustain for a subsequent held-over key. Re-Trig restarts the contour. Mono2 is excluded. This is stronger evidence about the destination segment than the word “legato” alone.
* **PR** · Key Sync, KeySync. The three generators can run continuously or start their cycles together at key press.
* **PU** · Voice menu, Unison, Voice Detune and Voice panning. Up to eight voices can be used on one note. Four per note leaves two full notes. The same section contrasts the saw-density facility, which preserves note capacity.
* **PF** · The Modulation Matrix, Modulation destination and Modulation depth. One oscillator may frequency-modulate another. Setting both sources to Direct permits the slot depth to act as a fixed amount. Negative depths have destination-specific restrictions.
* **PT** · Tuning table. Sixteen alternative user tables are available in addition to the fixed default. This establishes the feature, leaving the editing workflow unspecified here.
* **PC** · The Modulation Matrix, Modulation Source and Modulation depth. Reuse aftertouch in separate slots with their own amounts. Within a slot two sources can multiply. Across slots contributions can add. The pressure input distinguishes channel and polyphonic events.

### K · [Korg minilogue xd owner's manual](https://cdn.korg.com/us/support/download/files/1362ee55daa0ec780da684b9ad9ad99b.pdf)

* **KL** · [Program Edit, EG Legato, p.35](https://cdn.korg.com/us/support/download/files/1362ee55daa0ec780da684b9ad9ad99b.pdf#page=35). In Unison or Chord one can suppress EG retrigger. [p.22](https://cdn.korg.com/us/support/download/files/1362ee55daa0ec780da684b9ad9ad99b.pdf#page=22) labels AMP EG and EG separately. A promise about both would require a stricter test.
* **KR** · [Sync, p.17](https://cdn.korg.com/us/support/download/files/1362ee55daa0ec780da684b9ad9ad99b.pdf#page=17) locks one oscillator to another. [LFO Key Sync, p.34](https://cdn.korg.com/us/support/download/files/1362ee55daa0ec780da684b9ad9ad99b.pdf#page=34) concerns the low-frequency source. Neither settles the audio oscillator's phase on a key event.
* **KU** · [Voice Mode Depth, p.15](https://cdn.korg.com/us/support/download/files/1362ee55daa0ec780da684b9ad9ad99b.pdf#page=15). Four voices form a monophonic stack with a 0–50 cent detune setting.
* **KF** · [Cross Mod Depth, p.17](https://cdn.korg.com/us/support/download/files/1362ee55daa0ec780da684b9ad9ad99b.pdf#page=17). VCO1 varies VCO2 pitch. [VPM, p.19](https://cdn.korg.com/us/support/download/files/1362ee55daa0ec780da684b9ad9ad99b.pdf#page=19) is a second route to this category via carrier/modulator phase synthesis.
* **KT** · [Global Edit, User Scale and User Octave, p.43](https://cdn.korg.com/us/support/download/files/1362ee55daa0ec780da684b9ad9ad99b.pdf#page=43). Six tables covering the keyboard and six repeating octave definitions support per-key tuning. The editing page also describes receiving SysEx.
* **KC** · [Program Edit, Joystick, p.32](https://cdn.korg.com/us/support/download/files/1362ee55daa0ec780da684b9ad9ad99b.pdf#page=32). Positive and negative Y have assignments and ranges. Two opposite movements do not establish simultaneous control of two selected parameters.

### A · [Arturia MicroFreak manual 5.0.1](https://dl.arturia.net/products/microfreak/manual/microfreak_Manual_5_0_1_EN.pdf)

* **AL** · §9.6.3. Monophonic legato lets subsequent keys follow the first contour. This differs from the explicit jump to sustain described in PL.
* **AR** · §8.2.1 covers LFO retrigger. §6.3.8 covers oscillator phase modulation. Neither establishes key-triggered choice of audio phase.
* **AU** · §§16.1–16.3. The instrument normally stacks four oscillators in this mode, allows a count change and exposes detune spread as a modulation target.
* **AF** · §6.3.8. The two-operator engine exposes ratio, modulation index and feedback. The manual explicitly describes modulation of phase.
* **AT** · §§14.1.1 and 15.1, plus the Utility tables on [PDF p.102](https://dl.arturia.net/products/microfreak/manual/microfreak_Manual_5_0_1_EN.pdf#page=102). A scale selector and tuning offset do not establish a custom pitch map.
* **AC** · §§5.2.1–5.2.2 and [matrix editing, PDF pp.36–37](https://dl.arturia.net/products/microfreak/manual/microfreak_Manual_5_0_1_EN.pdf#page=36). Select pressure mode on the pressure row. Its intersections with Wave and cutoff have separately editable amounts.

### D · [Elektron Digitone II manual, OS 1.12](https://www.elektron.se/media/2026/10/Digitone-2-User-Manual_ENG_OS1.12_261008.pdf)

* **DL** · [§9.6, Play Mode and Mono Note Prio, p.37](https://www.elektron.se/media/2026/10/Digitone-2-User-Manual_ENG_OS1.12_261008.pdf#page=37). Mono Leg lets keys overlap without another envelope attack. Latest, lowest or highest held key can win. The two choices are separate.
* **DR** · [Appendix A, FM Tone, PHRT, p.92](https://www.elektron.se/media/2026/10/Digitone-2-User-Manual_ENG_OS1.12_261008.pdf#page=92). Reset none, all or selected operators to zero. The [FM Drum carrier, p.95](https://www.elektron.se/media/2026/10/Digitone-2-User-Manual_ENG_OS1.12_261008.pdf#page=95) also has an adjustable starting angle.
* **DU** · [§10.7, Voice Setup, p.47](https://www.elektron.se/media/2026/10/Digitone-2-User-Manual_ENG_OS1.12_261008.pdf#page=47). Count and combined pitch/pan spread interact with voice allocation and track reservations.
* **DF** · [Appendix A.2.2, FM Drum, p.94](https://www.elektron.se/media/2026/10/Digitone-2-User-Manual_ENG_OS1.12_261008.pdf#page=94). The algorithm sets operator connections and the A modulation setting adjusts the amount.
* **DT** · Keyboard Scale, p.26 and Keyboard Scales, p.119. Scale and root choices leave custom retuning unestablished.
* **DC** · §9.6, Modulation Wheel and Key Tracking, pp.38–39. A CC1 movement can control up to four selected parameters. Key tracking separately documents a depth for each. The publisher’s indexed entries supplied the wheel and scale details where direct page retrieval was intermittent.

### H · [u-he Hive guide 2.1.2](https://u-he.com/downloads/manuals/plugins/hive/Hive-user-guide.pdf)

* **HL** · [Voice Mode, p.7](https://u-he.com/downloads/manuals/plugins/hive/Hive-user-guide.pdf#page=7). Mono retriggers, Legato suppresses retrigger. Duo instead assigns the pitch extremes to different oscillators.
* **HR** · [Oscillator Phase, p.25](https://u-he.com/downloads/manuals/plugins/hive/Hive-user-guide.pdf#page=25). Reset, random start and continuation are distinct. The reset angle itself can be modulated.
* **HU** · [Unison and Detune, pp.24–25](https://u-he.com/downloads/manuals/plugins/hive/Hive-user-guide.pdf#page=24). One instance uses a fine-tuning control. Multiple instances detune in opposing directions and gain a width control.
* **HF** · [Phase, p.25](https://u-he.com/downloads/manuals/plugins/hive/Hive-user-guide.pdf#page=25), [Function Generators, p.31](https://u-he.com/downloads/manuals/plugins/hive/Hive-user-guide.pdf#page=31) and [Target Selectors, p.40](https://u-he.com/downloads/manuals/plugins/hive/Hive-user-guide.pdf#page=40). Phase is a destination and cycling functions can reach low audio frequencies. These establish neither a pitched oscillator output as source nor its update rate at the destination.
* **HT** · [Microtuning, p.37](https://u-he.com/downloads/manuals/plugins/hive/Hive-user-guide.pdf#page=37). Load a user TUN table and toggle its activation.
* **HC** · [Modulation Matrix, pp.39–40](https://u-he.com/downloads/manuals/plugins/hive/Hive-user-guide.pdf#page=39). Twelve units each have two separately weighted targets. A wheel can be the primary source or scale both routes as the secondary source.

### S · [Surge XT manual](https://surge-synth-team.org/surge-xt/manual/)

* **SL** · [Scene Controls, Play Mode, Mono Play Modes](https://surge-synth-team.org/surge-xt/manual/scene-controls/). Single Trigger and Fingered Portamento can be chosen separately or combined. The sustain-pedal menu affects what happens when the priority key is released.
* **SR** · [Scene Controls, Oscillators, Retrigger](https://surge-synth-team.org/surge-xt/manual/scene-controls/). For a reproducible absolute-phase example, the [pinned Wavetable initialization](https://github.com/surge-synthesizer/surge/blob/d6ee07b9349ec8daa393afb79bfa502af3abc951/src/common/dsp/oscillators/WavetableOscillator.cpp#L157-L185) zeros both phase state and table position for each stacked lane when retrigger is active.
* **SU** · [Technical Reference, Classic](https://surge-synth-team.org/surge-xt/manual/technical-reference/). Up to sixteen instances per oscillator with adjustable detune. The reference explicitly distinguishes the CPU costs of different oscillator algorithms.
* **SF** · [Scene Controls, Oscillator FM Routing](https://surge-synth-team.org/surge-xt/manual/scene-controls/). Select a pair, chain or two modulators converging on one oscillator and adjust depth.
* **ST** · [Microtuning, Scala SCL/KBM Mode](https://surge-synth-team.org/surge-xt/manual/microtuning/). The scale and keyboard assignment are separately loadable. The page also describes an internal editor and MTS-ESP.
* **SC** · [Modulation/Routing, Routing, Modulation List and Macros](https://surge-synth-team.org/surge-xt/manual/modulation-routing/). A global macro can steer destinations in both scenes. The routing list exposes separate modulation amounts and muting.

### W · [Ableton Live 12, Wavetable](https://www.ableton.com/en/live-manual/12/live-instrument-reference/#wavetable)

* **WL** · §32.13.8. Mono specifies legato envelopes. Glide has its own control. The segment behaviour during an unfinished attack remains unspecified.
* **WR** · §32.13.8. Phase Sync aligns the stack at onset. Absolute starting phase repeated across successive strikes is unresolved. The §32.13.6 retrigger control applies to an LFO.
* **WU** · §32.13.8. Classic distributes detuning and alternates pan. Voices and Amount vary the stack. Other modes can spread table position or jitter pitch.
* **WF** · §32.13.2. The FM effect has a dedicated modulation oscillator with tuning and intensity controls. This establishes the two-generator operation without proving arbitrary routing between the two visible oscillators.
* **WT** · [Live 12, chapter 16 and §16.1](https://www.ableton.com/en/live-manual/12/using-tuning-systems/). The host accepts user SCL or ASCL and explicitly supports all built-in instruments. It stores the selection with the Set.
* **WC** · §§32.13.5 and 32.13.7. The MIDI matrix lets the same wheel or pressure signal reach multiple target rows. Amounts belong to source/target intersections.

## How the evidence changes Manifold priorities

These are proposed acceptance checks for [the register](decisions.md). They are independent of the count of peers. A feature seen six times may already work in Manifold. A fault measured once in Manifold needs no popularity vote.

1. **Give note selection and envelope retrigger separate controls.** Build on the occurrence identity work in N01/N02 and the expression semantics of [N06](performance.md). Retain the first key, overlap a higher one during a 100 ms attack at 20 ms, release the higher at 40 ms and the original at 150 ms. With a linear rise from zero to one and sustain at 0.6, continuing the original attack, jumping to sustain and restarting from zero predict first values near 0.2, 0.6 and 0 respectively at the second key. Log the selected occurrence, gate, envelope stage and oscillator reset independently. Repeat with lower-key priority, pedal and two occurrences of one pitch. This distinguishes a changed pitch from a new physical attack even when a portamento path smooths both.
2. **Keep per-note oscillator lanes distinct from reservations of whole voices.** On F the [wavetable lane ratios and panning](https://github.com/ShamanicArts/manifold/blob/a1fb05911a9045396d9eed15ac13f086281a6d28/crates/manifold-pack-synth/src/wavetable_osc.rs#L996-L1019) already separate cents from width. At a settled 12-cent setting and four lanes the offsets are −12, −4, +4 and +12 cents. The end-to-end distance is 24 cents. [Initial scatter](https://github.com/ShamanicArts/manifold/blob/a1fb05911a9045396d9eed15ac13f086281a6d28/crates/manifold-pack-synth/src/wavetable_osc.rs#L641-L652) always starts lane zero at zero and derives the others deterministically. That is different from drawing a new value on every strike. Keep [O01's measured hard-sync dependence](recheck-physics.md) separate from R. Apply identical sync edges to different phase histories, then test successive note starts with and without explicit resets. Adding detuned lanes should leave the number of held-note owners unchanged unless a whole-voice stack was deliberately requested.
3. **Start FM work with a pair and a routing editor.** The F column demonstrates a common control surface, leaving units, through-zero direction, alias protection and stereo semantics open. Prioritize [O04 and O05](synthesis.md) with one ratio, one amount and a visible modulator path. Test left/right sign inversion and the same topology with its modulator muted. Keep the [passing O02 zero-input transition](recheck-physics.md) as a separate regression. A through-zero deviation input in Hz under O06 needs its own evidence.
4. **Price controller routing after polyphonic expansion.** For [M10](runtime.md) compare one global wheel feeding two global targets with the same wheel feeding two controls in each of sixteen independently rendered voices. The latter may require 32 effective destination updates per sample or control tick. This is a workload count, independent of whether storage uses 32 slots or broadcasts a compact descriptor. Exhaust capacity at the last destination. Every earlier route should retain its previous value and mapping if the edit fails. Check N06 again with one occurrence receiving pressure and another held at the same pitch.
5. **Reconcile keyboard maps and preset ownership.** [N07](performance.md) should support a repeated octave, a per-key table and a scale with explicit unmapped keys before adding another list of scale names. Compare KT, ST and WT. Restore a patch under a different project tuning. Show which table owns the result, retain the original key for release and test a held key across the switch. Import format and live retuning policy are separate decisions.

A useful follow-up for every question mark is a small falsification test. Look for a key-phase control in KR and AR, then compare isolated fresh attacks with deliberately varied silent gaps. For KC record two assigned destination traces during a single upward joystick sweep. For HF identify a pitched source selector and test whether carrier sidebands track its pitch. For AT and DT try to offset one key by 17 cents while leaving both neighbours unchanged and persisting the result. A failed search remains an unknown until a documented exclusion or a constrained implementation settles it.
