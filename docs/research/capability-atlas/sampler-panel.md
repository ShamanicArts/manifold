# How often do samplers implement the same performance behaviour?

**Start with region selection and take ownership.** All six selected samplers document switching source material by velocity. Four explicitly describe an ordered cycle of alternate samples. Three document starting a sample on key release inside the sample mapping or pad settings. A fourth supplies a dedicated release event to a nested instrument. Each of those operations needs to know *which performance the player triggered*. The same information can tell a streaming worker which attacks and releases to keep ready.

## Scope and denominator

This is a purposive panel of **six documented instruments** from six manufacturers, reviewed 25 December 2026. The selection covers three stock DAW multisamplers, one dedicated software instrument and two standalone sampling workstations with different approaches to pads and keys. Candidates had to support pitched multisampling, accept user material and have manufacturer documentation inspectable online. Single-shot-only players, clip launchers, sample formats, libraries and bespoke scripts were outside this comparison. Selecting for multisampling favours region logic. These counts measure documented support in this panel only. They cannot estimate market share, user adoption, implementation quality or prevalence across all electronic instruments.

The unit is the named software device or the hardware's onboard sample engine. An MPC drum track and its keygroup track share one vote, as do the Blackbox track types. The ledger identifies when a different playback mode provides a behaviour. A separate instrument in the same DAW, a surrounding rack, or a third-party script earns no credit. The hardware scope is broader. Separate software and hardware counts below make that visible. Editions are fixed to the cited manual or guide snapshot. Older, reproducibly identified manuals are intentional. This is a documentary comparison with no listening, timing or reliability measurements.

### Seven tests

| Test | What qualifies | What needs separate evidence |
|---|---|---|
| V · Velocity switch | At one pitch, two strike velocities can select different recordings | Scaling the gain of a single recording |
| X · Velocity fade | Two regions can overlap and trade gain over an authored velocity interval | A loop seam fade, a hard velocity split, or simply layering two recordings |
| O · Ordered alternates | Repeat one pitch at constant velocity and cycle through separate takes in sequence | Random selection, variation of pitch or a moving slice within one file |
| R · Release start | A sample can be assigned a fresh playback start on key or pad release in the device itself | Continuing into the tail of an existing voice, an amplitude release or an event sent to another processor |
| C · Choke group | A hit cuts an already sounding *different* pad, voice group or region in an assigned subset, leaving unrelated hits alone | Global monophony, same-key retrigger or a manual solo button |
| D · Storage playback | Sample playback can continue from storage without keeping all its PCM in RAM | Saving to a card, recording to disk, USB audio or a RAM switch without evidence of storage reads |
| T · Independent time | An onboard playback mode explicitly supports changing duration or playback speed at constant pitch, or changing pitch at constant duration | Ordinary varispeed, start quantization or independent-looking knobs with no documented relation |

**Y** qualifies. **P** documents a related operation or leaves one specific requirement unresolved. **?** means the relevant controls were inspected and the behaviour remains unknown. **E** identifies an explicit exclusion of the named facility. Even an E is limited to what the text excludes. Only Y enters the numerator. Every denominator includes all panel members, retaining uncertainty instead of trimming it away. Numbers and letters following each result identify the evidence ledger below.

| Instrument and edition | V | X | O | R | C | D | T |
|---|---|---|---|---|---|---|---|
| Native Instruments Kontakt 6.2 | Y K1 | Y K1 | Y K2 | Y K3 | Y K2 | Y K3 | Y K4 |
| Apple Logic Pro for Mac Sampler | Y L1 | Y L1 | Y L2 | Y L1 | Y L1 | Y L3 | Y L4 |
| Ableton Live 12 Sampler | Y A1 | Y A1 | Y A2 | P A3 | ? A4 | Y A5 | E A6 |
| Bitwig Studio Sampler, guide `bws44-504` | Y B1 | Y B1 | P B1 | P B2 | ? B2 | P B3 | Y B3 |
| Akai MPC Standalone OS 3.4 | Y M1 | ? M1 | Y M2 | Y M2 | Y M2 | Y M3 | Y M4 |
| 1010music Blackbox 2 firmware 1.1 | Y H1 | ? H1 | P H2 | ? H3 | Y H4 | Y H5 | P H6 |

| Behaviour | Software | Hardware | Confirmed across panel | Remaining cells |
|---|---:|---:|---:|---|
| Velocity switch | 4/4 | 2/2 | **6/6** | None |
| Velocity fade | 4/4 | 0/2 | **4/6** | 2 unknown |
| Ordered alternates | 3/4 | 1/2 | **4/6** | 2 partial |
| Release start | 2/4 | 1/2 | **3/6** | 2 partial, 1 unknown |
| Choke group | 2/4 | 2/2 | **4/6** | 2 unknown |
| Storage playback | 3/4 | 2/2 | **5/6** | 1 partial |
| Independent time | 3/4 | 1/2 | **4/6** | 1 partial, 1 explicit Warp exclusion |

Zero confirmations in two hardware manuals do not establish absence of velocity fades. Nor do two positive cells in one row prove that those operations can run together. In particular, Kontakt's DFD and Time Machine are separate source modes. An instrument designer who needs stretching **while** streaming should ask that as a new question.

## Evidence ledger

PDF links use viewer page positions. Named controls and section headings disambiguate printed pagination. HTML guide links use the cited headings. Vendor support notes and feature tables supplement manuals where the manual alone leaves a detail unresolved.

### Kontakt 6.2

* **K1.** The [Mapping Editor, adding samples](https://www.native-instruments.com/fileadmin/ni_media/downloads/manuals/kontakt/KONTAKT_6.2_Manual_English.pdf#page=104) can split multiple samples on one key by velocity. Its [zone crossfade commands](https://www.native-instruments.com/fileadmin/ni_media/downloads/manuals/kontakt/KONTAKT_6.2_Manual_English.pdf#page=113) create fades for overlapping velocity ranges.
* **K2.** The [Group Editor, Voice Groups and Group Start Options](https://www.native-instruments.com/fileadmin/ni_media/downloads/manuals/kontakt/KONTAKT_6.2_Manual_English.pdf#page=101) permits one voice group to silence another assigned to the same exclusive group. The [cycle choices](https://www.native-instruments.com/fileadmin/ni_media/downloads/manuals/kontakt/KONTAKT_6.2_Manual_English.pdf#page=102) explicitly distinguish sequential from random triggering.
* **K3.** [The Source Module, Sampler and DFD](https://www.native-instruments.com/fileadmin/ni_media/downloads/manuals/kontakt/KONTAKT_6.2_Manual_English.pdf#page=144) has group-level release starts and controls for how repeated notes affect them. [DFD](https://www.native-instruments.com/fileadmin/ni_media/downloads/manuals/kontakt/KONTAKT_6.2_Manual_English.pdf#page=145) keeps a starting portion ready and reads the remainder while the sample plays.
* **K4.** [§21.5, Time Machine](https://www.native-instruments.com/fileadmin/ni_media/downloads/manuals/kontakt/KONTAKT_6.2_Manual_English.pdf#page=148) separates speed and pitch using grains. The test does not require a map of user-drawn warp markers.

### Logic Pro for Mac

* **L1.** [Sampler Group view parameters](https://support.apple.com/en-vn/guide/logicpro/lgcp420be8ac/mac) cover Velocity Range, XFade and Release Trigger. Under Playback the hi-hat example combines an exclusive class with a voice limit of one. A separate release group can start its own recording when the key is released.
* **L2.** [Advanced Sampler group selection, Set up a round robin](https://support.apple.com/guide/logicpro/make-advanced-group-selections-lgsifc8629e9/mac) describes ordered traversal of groups on repeated strikes and return to the beginning.
* **L3.** [Sampler settings, Virtual Memory, Active](https://support.apple.com/guide/logicpro/lgcpe384fe15/mac) distinguishes preloaded attacks and real-time disk reads from operating-system swapping.
* **L4.** [Use Flex to synchronize audio in the Sampler Zone pane](https://support.apple.com/guide/logicpro/lgcpc32086a6/mac) demonstrates fixed playback speed across transposed notes. This route requires tempo information. Follow Tempo is an additional choice.

### Live 12

All A sections are in the [Live Instrument Reference](https://www.ableton.com/en/live-manual/12/live-instrument-reference/).

* **A1.** §§32.10.5.3–4 document fades at both zone edges and expressly carry the same editing behaviour from key zones to velocity zones. X rests on this cross-reference.
* **A2.** §32.10.5.1 has forward and backward traversal, two random policies and a configurable interval for restarting the cycle. This is richer than a single next-take counter.
* **A3.** §32.10.6, Sustain Mode and Release Mode, describes leaving or repeating a section of the current recording. A separate release-sample start remains unverified.
* **A4.** §32.10.8.2, Voices and Retrigger, covers instance polyphony and repeated notes. Neither establishes mutually exclusive subsets inside Sampler.
* **A5.** §32.10.6 describes global RAM mode. The [manufacturer's multisample size support note](https://help.ableton.com/hc/en-us/articles/360000001690-The-multisample-exceeds-the-maximum-of-1024-MB) explicitly confirms disk streaming. The count uses that behaviour without assuming its stated size limit applies to every Live build.
* **A6.** §32.11.7, converting Simpler presets to Sampler, explicitly excludes Simpler's warping facility in Sampler. This row cannot inherit Simpler's Warp result. Other ways of synthesizing a related sound in Live remain outside the test.


### Bitwig Studio

The cited [Sampler guide edition](https://www.bitwig.com/userguide/bws44-504/synth/) identifies the device by its Repitch, Cycles and Textures modes. This is an archived guide. The [6.1 announcement](https://www.bitwig.com/stories/bws-6-1-458/) documents an expanded instrument. Do not silently transplant controls between the two editions.

* **B1.** In the multisample editor, Velocity has lower and upper limits plus fade widths. Zone logic explicitly offers a round-robin choice that selects one matching zone. The cited guide gives no traversal example distinguishing an ordered cycle from other single-winner policies. This earns P under the strict order requirement. A looser count of instruments with **named round robin or explicit sample cycling** would be 5/6.
* **B2.** Nested Device Chains, Release, can turn a note-off into a note-on and choose which event supplies velocity. This supports a release instrument downstream. It leaves a dedicated release region within the mapping unconfirmed. The same guide's Zone logic and chains do not establish selective choking between groups of sounding zones.
* **B3.** In the play-mode controls, Cycles and Textures separate speed from pitch. The RAM switch controls residency and access to modulation of playback points. This supports a memory tradeoff, while the evidence falls short of an explicit description of playback from disk.

### MPC Standalone OS 3.4

* **M1.** [Keygroup Samples, Velocity tab](https://cdn.inmusicbrands.com/akai/MPC3-NI/MPC%20Standalone%20OS%20-%20User%20Guide%20-%20v3.4.pdf#page=212) assigns velocity boundaries to layers. No independently adjustable overlap gains over velocity were established from those controls.
* **M2.** [Keygroup Global, Mute Group, Layer Play and Sample Play](https://cdn.inmusicbrands.com/akai/MPC3-NI/MPC%20Standalone%20OS%20-%20User%20Guide%20-%20v3.4.pdf#page=206) describes selective cancellation within the track, cycling in layer order and a whole sample beginning on release. This last finding establishes a trigger mode. It does not establish automatic pairing of an attack take with a matching release take.
* **M3.** [Project, Memory and Streaming](https://cdn.inmusicbrands.com/akai/MPC3-NI/MPC%20Standalone%20OS%20-%20User%20Guide%20-%20v3.4.pdf#page=55) enables disk playback per sample with the global setting enabled. The manual warns about concurrent triggers and fast repetitions in Drum and Keygroup tracks. This is a particularly relevant constraint for a large instrument.
* **M4.** [Drum Samples, Warp and Stretch](https://cdn.inmusicbrands.com/akai/MPC3-NI/MPC%20Standalone%20OS%20-%20User%20Guide%20-%20v3.4.pdf#page=191) documents duration adjustment at fixed pitch. The evidence is for the Drum playback path. No assumption here about simultaneous Keygroup streaming, Warp and note-off layers.

### Blackbox 2 firmware 1.1

* **H1.** [Multisample Recording Wizard, Velocity and MIDI Out](https://1010music.com/wp-content/uploads/2026/10/blackbox-2-v-1.1-User-Manual-2026-10-10.pdf#page=96) creates velocity layers per note. The manufacturer's [comparison table, Blackbox 2 column, Multisampling](https://1010music.com/sampler-comparison-chart) additionally documents playback, reading velocity metadata and 16 velocity layers. This supports velocity mapping. Adjustable fades between the layers remain unknown.
* **H2.** [Slicer, Using the Seq Parameter](https://1010music.com/wp-content/uploads/2026/10/blackbox-2-v-1.1-User-Manual-2026-10-10.pdf#page=105) advances a running offset with each trigger. Repeating a key can therefore cycle through slices. Other keys change that same sequence position. The source is a sliced WAV, so this is partial for cycling independent takes in a multisample.
* **H3.** [Multisample Setup, Launch](https://1010music.com/wp-content/uploads/2026/10/blackbox-2-v-1.1-User-Manual-2026-10-10.pdf#page=92) offers trigger, gate or toggle. The [recording wizard's Release](https://1010music.com/wp-content/uploads/2026/10/blackbox-2-v-1.1-User-Manual-2026-10-10.pdf#page=96) controls recorded tail length. Neither establishes an independent key-up trigger.
* **H4.** [One-shot Setup, Choke Grp](https://1010music.com/wp-content/uploads/2026/10/blackbox-2-v-1.1-User-Manual-2026-10-10.pdf#page=66) gives pads within an assigned group the required cancellation behaviour. This evidence belongs to one-shot pads.
* **H5.** [The Multisample Track](https://1010music.com/wp-content/uploads/2026/10/blackbox-2-v-1.1-User-Manual-2026-10-10.pdf#page=86) defines its collection of mapped WAVs. The [manufacturer's Blackbox 2 feature list](https://1010music.com/product/blackbox-2) explicitly identifies microSD playback of long files and multisampled instruments. The guide's USB streaming references would have been insufficient on their own.
* **H6.** [Loop track](https://1010music.com/wp-content/uploads/2026/10/blackbox-2-v-1.1-User-Manual-2026-10-10.pdf#page=72) describes timing adaptation, with a [pitch control](https://1010music.com/wp-content/uploads/2026/10/blackbox-2-v-1.1-User-Manual-2026-10-10.pdf#page=80) and [quantization and synchronization requirements](https://1010music.com/wp-content/uploads/2026/10/blackbox-2-v-1.1-User-Manual-2026-10-10.pdf#page=82). These strongly suggest a useful independent-time workflow. The cited passages leave the pitch behaviour during a tempo change implicit, so this is P under the strict test.

## How this changes the Manifold build order

The [sampling source audit](./sampling.md) covers the A snapshot. [The E-to-F recheck](./recheck-sampling.md) updates the behavioural regressions. The following comparisons use the audited architecture and are proposals for the [decision register](./decisions.md).

1. **S05, then S06.** Compile the [editable key and velocity ranges](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/packages/manifold/ui/sampler-widgets.js#L471-L565) into region decisions at note-on. The [sample instrument event path](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-sampler/src/sample_instrument.rs#L281-L401) already chooses a voice and releases it. Add the identities of the selected recordings before expanding polyphony. Start with hard splits, explicit crossfade widths and ordered alternates. Use one take index per strike shared across microphones. This last requirement is an engineering proposal, outside the prevalence count.
2. **Treat release and choke as separate events.** A closed hi-hat should be able to stop an open one without starting a second open-hat release when its physical key later comes up. Reuse the [slicer's group vocabulary](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-sampler/src/sample_slicer.rs#L16-L77). Exercise normal release, pedal release, choke, steal and panic on the same recorded strike. Count exactly which starts occur and which stop reasons suppress release samples.
3. **S07 before assuming S08.** The [streaming worker](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-stream/src/worker.rs#L394-L466) has seek and read handling. Confirm a polyphonic instrument can keep attacks and releases available through a burst of simultaneous triggers. Then test reverse and rapidly changing source demand. Five documented storage paths give no evidence that five instruments support arbitrary backward reads during play.
4. **Keep S09 distinct from S11.** Four explicit independent-time paths support an experiment with speed and pitch decoupled. None of these seven questions tests per-transient anchors. Require a separate demonstration of marker editing, bounded lookahead and stereo coherence before treating the [existing marker renderer](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-stream/src/warp.rs#L426-L475) as equivalent to an integrated streamed instrument.

The shortest useful follow-up is an instrument with two velocity ranges, two overlapping layers in the transition, three alternates, two microphones and a release per take. Play the same soft note twice, strike at the overlap, mute an unrelated pad, then cross a bar boundary under sustain. Compare global, per-key and per-articulation cycle counters. Make visible which takes and levels were chosen, which samples remain pinned and whether pedal-up uses the original release. This one fixture asks the interaction questions that a row of positive manual entries cannot answer.
