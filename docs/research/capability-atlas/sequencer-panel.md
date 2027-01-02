# Seven sequencer behaviours across six instruments

**All six document editable probability, onsets between grid points and independent loop lengths. Five document several attacks from one stored step or event. Four document deterministic cycle selection, three a condition based on a previous outcome, and two a shared probability decision across editable onsets.** The last two use quite different grouping units. These are minimum counts of documented capabilities in this panel.

## Selection and scope

This is a purposive comparison of three software environments and three hardware sequencers, one per manufacturer. The software side covers a DAW piano roll with Session clips, an event editor with playback operators and a dedicated DAW step editor. The hardware side covers a sampling instrument with trig conditions, a multitrack controller and a sample grid with a fixed microstep editor. Each supports editing stored rhythmic patterns and has a manufacturer manual online. The contrast between editing a clip and programming a hardware step is intentional.

The unit of analysis is the named product and editor in the table. Count a behaviour once even when several modes provide it. Check the same seven questions against the built-in editable sequence. Exclude third-party tools, scripts, downstream MIDI effects, manually duplicating a longer phrase and live-only gestures. A documented feature in one named mode suffices, with its limits recorded. The sources below were checked on 25 December 2026. Web guides can change. The Digitakt II reference is explicitly versioned.

A **+** means direct positive documentation. **?** means the specified operation was unresolved in the cited sections. A related operation may still be useful. A question mark contributes zero to the documented count and remains in the denominator. The keys identify the exact evidence or nearest documented behaviour considered for each cell. These are manual checks. They establish neither market share nor the behaviour of untested firmware under load.

## Identical questions

| Key | What counts | What would be insufficient |
| --- | --- | --- |
| C | Set a probability for one stored step or note to sound on playback | Randomly generate a pattern during editing |
| T | Put one onset between adjacent nominal grid points while leaving the rest of the grid alone | Global swing or a track-wide delay |
| R | Retain one parent step or event and store multiple attacks within its span | Split a note into separately stored notes or hold a performance button |
| L | Give concurrent rows, tracks or clips different repeating lengths | Different note durations or a single master pattern length |
| N | Trigger on a chosen repeating pass such as the second of every three | Play on the first pass only, select every third note while editing or set chance to one third |
| P | Make an event conditional on a previous playback or trigger-condition result | Read the preceding pitch or move in a random direction |
| G | A single parent or group probability admits or suppresses at least two separately placeable onsets together | Set two values to 50%, chain previous-result conditions or infer a shared draw from a repeat count |

| Product and editor | C | T | R | L | N | P | G |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Ableton Live 12 MIDI clips | + A1 | + A2 | ? A3 | + A4 | ? A3 | ? A1,A3 | + A1 |
| Bitwig Studio note clips | + B1 | + B2 | + B1 | + B3 | + B1 | + B1 | ? B1 |
| Logic Pro for Mac Step Sequencer | + L1,L3 | + L1 | + L1,L2 | + L1,L2 | + L2 | ? L2 | ? L1,L2 |
| Elektron Digitakt II OS 1.17 | + D1 | + D2 | + D2 | + D3 | + D4 | + D4 | ? D1,D4 |
| OXI ONE MKII step and multitrack editors | + O1 | + O2,O3 | + O2 | + O3 | + O1 | + O1 | ? O1,O2 |
| Novation Circuit Rhythm sample tracks | + V1 | + V2 | + V2 | + V3 | ? V1,V3 | ? V1,V3 | + V1,V2 |
| **Documented / examined** | **6/6** | **6/6** | **5/6** | **6/6** | **4/6** | **3/6** | **2/6** |
| Unresolved | 0 | 0 | 1 | 0 | 2 | 3 | 4 |

**Sensitivity to the question.** If R requires a repeat count or rate, excluding a hand-programmed onset mask, the count becomes **4/6**. If G requires a user-selected group across independent notes outside a single parent step, only Live clearly qualifies, **1/6**. If L requires independent **rows or tracks inside one pattern**, four document that narrower unit. The two clip editors establish independent clip loops, leaving per-row loops inside one clip unresolved here. The denominator stays six throughout.

## Evidence by instrument

### Ableton Live 12

- **A1** · [Editing MIDI, sections 11.5.13 and 11.5.13.1](https://www.ableton.com/en/live-manual/12/editing-midi/). Individual notes have 0–100% chance. A selected group can pass together or use a random single member. The former establishes G. Neither control establishes that one note consults a previous note’s result.
- **A2** · [Editing MIDI, sections 11.2.1 and 11.5.4](https://www.ableton.com/en/live-manual/12/editing-midi/). Temporarily bypass snapping and nudge an individual note in time. This stores an onset position. No separate offset field is required by T.
- **A3** · [Editing MIDI, sections 11.5.3 and 11.5.8.2–3](https://www.ableton.com/en/live-manual/12/editing-midi/). Count selects notes during editing. Chop divides the selected notes into parts. Join can combine notes. These operations leave recurrence, previous-result logic and a retained parent repeat setting unresolved.
- **A4** · [Clip View, section 9.2.1](https://www.ableton.com/en/live-manual/12/clip-view/) and [Session View, section 7.2](https://www.ableton.com/en/live-manual/12/session-view/). Each clip carries its own loop region. A scene can launch clips on distinct tracks together.

### Bitwig Studio

- **B1** · [User Guide, chapter 12, Operator Modes, Chance, Repeats, Occurrence and Recurrence](https://www.bitwig.com/userguide/latest/operators/). A single event can use a repeat count following its length or a beat-relative interval. Recurrence permits a mask over up to eight loops. Previous-result tests can follow the previous event, the previous note on one key or the previous note on one channel. These are directed dependencies. The reviewed controls leave a shared probability group unresolved.
- **B2** · [Keyboard Editing with Note Events, Object Navigation with Note Events](https://www.bitwig.com/userguide/latest/precise_editing_notes/). Fine movement is one sixteenth of the current grid interval.
- **B3** · [Arranger clip inspector, Loop and Seed sections](https://www.bitwig.com/userguide/latest/the_inspector_panel_on_arranger_clips/) and [Launcher clips, Sub Scenes and Group Tracks and Launcher Clip Parameters](https://www.bitwig.com/userguide/latest/acquiring_and_working_with_launcher_clips/). A clip has a repeat length, and concurrently launched clips retain these settings. Chance can use a fresh or fixed clip seed. A shared seed does not establish a group decision.

### Logic Pro for Mac

- **L1** · [Use Step Sequencer edit modes, Edit modes for both row types and Edit modes for note rows](https://support.apple.com/guide/logicpro/lgcpf8b9a06c/mac). Rows have loop boundaries. Steps expose chance and a signed timing displacement up to half a step in either direction. Note Repeat ranges from 1 to 16.
- **L2** · [Step Sequencer inspector, Edit row settings and Edit step settings](https://support.apple.com/guide/logicpro/lgcp8efada20/mac). The step inspector’s Condition menu includes recurring pass selection using iteration and cycle count. This is easy to miss in the grid overview alone. Repeat distribution, velocity ramp and curve belong to the step. The listed condition options do not establish a previous-result test or a shared chance group.
- **L3** · [Build grooves, Adjust individual steps](https://support.apple.com/en-gb/102117). Apple describes chance calculation across pattern repeats. The edit-mode text also discusses the active state established when editing. C counts the playback probability control. Seed persistence, when the decisions are generated and whether a transport restart changes them remain open.

### Elektron Digitakt II

- **D1** · [OS 1.17 manual, page 53, TRIG page 1, PROB](https://www.elektron.se/media/2026/10/Digitakt-2-User-Manual_ENG_OS1.17_260930.pdf#page=53). Probability can be locked to a trig. A track default shared by several trigs does not establish a shared random result.
- **D2** · [Page 45, Micro Timing and Retrigs](https://www.elektron.se/media/2026/10/Digitakt-2-User-Manual_ENG_OS1.17_260930.pdf#page=45). Audio and MIDI trigs can move earlier or later. The documented retrigger control is specific to audio tracks. Restricting this panel to externally transmitted MIDI would change the R result.
- **D3** · [Pages 46–47, Per Track Mode](https://www.elektron.se/media/2026/10/Digitakt-2-User-Manual_ENG_OS1.17_260930.pdf#page=46). Track length and rate coexist with pattern reset and change lengths. Different track lengths alone cannot predict the launch point of a queued pattern.
- **D4** · [Page 48, Trig Conditions and Conditional Locks](https://www.elektron.se/media/2026/10/Digitakt-2-User-Manual_ENG_OS1.17_260930.pdf#page=48). A:B counts a shorter track’s cycles where applicable. PRE uses the last eligible condition on that track, skipping PRE and its inverse in that history. NEI looks to a neighbouring track. A chain can correlate results without establishing a selectable probability group.

### OXI ONE MKII

- **O1** · [Sequencer Basics, section 3.11, Trigger Probability](https://docs.oxiinstruments.com/oxi-one-mkii-manual/sequencer-basics/). The step trigger setting includes percentages, A:B cycle selection and PRE based on the prior trigger condition. One condition is chosen per step. Checking several capabilities in the table does not imply simultaneous independent settings.
- **O2** · [Sequencer Basics, section 3.10, Repeat and Retrigger](https://docs.oxiinstruments.com/oxi-one-mkii-manual/sequencer-basics/). The step parameters include a timing displacement of up to 45% of the grid interval in either direction. Repeats have duration, acceleration, velocity ramp and a probability for the repeat action. Whether a step fires and whether the fired step repeats are distinct questions.
- **O3** · [Multitrack Mode, section 6.5, opening description and Step Options](https://docs.oxiinstruments.com/oxi-one-mkii-manual/multitrack-mode/). Eight monophonic tracks can have independent ranges and divisions. The individual step display includes timing offset. Multiple selection for editing cannot establish G by itself.

### Novation Circuit Rhythm

- **V1** · [Sample tracks, Probability](https://userguides.novationmusic.com/hc/en-gb/articles/25494393500562-Using-Circuit-Rhythm-sample-tracks). Eight probability levels run from 12.5% to 100%. The manual treats the microsteps inside a step collectively for chance. This is the smallest shared unit credited in G.
- **V2** · [Sample tracks, Micro step edit](https://userguides.novationmusic.com/hc/en-gb/articles/25494393500562-Using-Circuit-Rhythm-sample-tracks). Six independently selectable positions within one step can store a late note or several hits. A mask can encode uneven subdivisions, whereas a simple repeat count only describes equal divisions.
- **V3** · [Patterns, Pattern settings, Start and end points, Play order and Chaining patterns](https://userguides.novationmusic.com/hc/en-gb/articles/25494352385810-Using-Circuit-Rhythm-s-patterns). Tracks can run different ranges. A longer chain or a change in playback direction cannot establish either per-step recurrence or a previous-result condition.

## What to build and how to falsify it

The following are design inferences for the [decision register](decisions.md). The [F replay](recheck-time.md) establishes which earlier failures still reproduced. The proposed tests here have no new execution claims.

1. **Prioritize N11 and N14 together.** The [P05 fixture](performance.md) still gives one attack at either ratchet setting in F. At 120 BPM and 48 kHz, one quarter lasts 24,000 frames. A four-way subdivision should emit at 0, 6,000, 12,000 and 18,000. A six-position mask with positions 0, 2 and 5 should emit at 0, 8,000 and 20,000. Preserve the attack markers under a legato gate and provide matching releases. The latter mask cannot be represented by a count of three.
2. **Protect N13 and the N12 recheck.** Preserve explicit microtiming separately from the swing transform. With a 6,000-frame step, an offset of −25% advances a hit by 1,500 frames. Schedule a negative offset across the loop boundary exactly once. The F sweep fixed duplicate visits in its tested case. Keep that sweep and extend it to pickups, repeats and unrelated block splits.
3. **Extend N18 with typed decision scope.** For a five-step lane beside seven steps, place a second-of-three condition on the first cell of the five-step lane. Counting its own passes from one produces hits at global step indices 5, 20 and 35 from a zero origin, absent a forced reset. Counting the other lane’s wraps or the scene’s launch produces different answers. Persist the chosen counter and origin across edits, seeks and quantized swaps under N15 and N22.
4. **Test history separately from grouping.** In [C3](composition.md), replay identity already matters. Start with a true result, follow with an inverted previous-result test, then a positive previous-result test. Consulting the last eligible non-PRE condition gives true, false, true. Consulting the immediately preceding event result gives true, false, false. Give both histories explicit names. Separately gate three unequal microsteps together at 50% and check that the only possible attack counts are zero and three. Add an independent per-child mode and a choose-one mode. A deterministic seed makes those distinctions observable across hosts.

The panel supports a small common core of event probability, timing displacement, repeat scheduling and independent periods. More specialized conditional histories and group policies can share that scheduler while keeping their different musical meanings visible.
