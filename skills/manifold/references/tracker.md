# Tracker rows and effect memory

```js
import { compileTracker } from '@shamanicarts/manifold/tracker';

const phrase = compileTracker({
  instruments: ['reed'],
  automation: { cutoff: [{ tick: 0, value: 900 }, { tick: 144, value: 450 }] },
  rows: [
    [{ id: 'a', kind: 'attack', instrument: 'reed', note: 60, velocity: 110, retrigger: 2 }],
    [{ id: 'b', kind: 'attack', note: 67, retrigger: 0, offset: -12, cut: 180 }],
    [{ id: 'c', kind: 'control', locks: [{ target: 'cutoff', value: 2200, duration: 128 }] }],
    [{ id: 'd', kind: 'rest' }],
  ],
});
const words = phrase.midiNotes('reed');
```

Prepare up to 1,024 rows and 16 columns on the control side. Columns remember note, instrument and velocity independently. Each nonempty cell needs a unique ID. The default grid uses 256 ticks per row and four rows per beat. A signed `offset` moves a cell within one row of its logical position. Crossed operations in a single column and pickups before the pattern start are rejected.

- Use `null` or an absent column to preserve the current voice. A rest or release cuts that column. A tie extends its current voice through the row. An attack owns its note through a cut, replacement, release or the end of the pattern.
- A positive `retrigger` splits the remaining row or shorter cut into 1–16 attacks. Zero recalls the last count. Omission plays one attack. `enabled: false` skips the cell, including its memory updates.
- A control-only cell can write a lock without a note. Use absolute parameter units and step automation starting at tick zero. At most 32 locks may overlap per target. Higher priority wins, then the latest start, then the later column. Expiry reveals the current automation or next visible lock.
- `stateAt(tick)` restores column memory, sounding notes and effective controls after a tick. It starts at a row checkpoint. `eventsBetween(start, stop)` returns a half-open window, with releases before memory, controls and attacks. Include `endTick + 1` as the final stop for terminal releases.

Send `words` to MIDI Clip command 1 for immediate note replacement. Each tuple contains beat, duration in beats, note, velocity and probability. Set the clip length to `phrase.lengthBeats`. Control events are separate. Schedule them in the host if the performance uses parameter locks. MIDI Clip export rejects same-pitch overlap within one instrument, more than 1,024 notes and durations outside 0.02–256 beats. Split independent owners across clips when needed.

## Quantized pattern replacement

Prepare both note patterns before playback. They can have different loop lengths. For example, with two phrases using the instrument ID `reed` and a four-beat launch grid, the following Device exposes the requested slot to its host.

```js
import { midiClip } from '@shamanicarts/manifold';
import { trackerBank, trackerSlot } from '@shamanicarts/manifold/tracker';

const clip = synth.add('phrase', midiClip, { preset: 'Custom' });
clip.resource(trackerBank(phraseA, phraseB, { instrument: 'reed', quantum: 4 }));
synth.expose({ launch: clip.parameters.patternSlot });
synth.connect(clip.outputs.midi, voice.inputs.midi);
```

The initial slot is A. A request for B takes effect on the first sample crossing the next multiple of `quantum` quarter-note beats from PPQ zero. An exact boundary counts. A cold start or seek in the middle of the grid waits. Selecting the playing slot before launch cancels the request. The outgoing note owners release before the incoming attacks, even when pitches coincide. Phase restarts from the launch grid. Stopping releases the playing notes. Processing reset returns to A and preserves the requested control. Native Rust callers use `process_block_with_span` and may pass `TransportSpan::inactive()` for a free-running clock. Older dynamic Wasm hosts that drain untimed MIDI can move output events to the start of the containing block.

The prepared bank owns both loop lengths. Each slot accepts up to 512 notes and 0.5–1,024 beats. The grid accepts 0.125–1,024 beats. MIDI Clip command 1 and selecting a built-in preset leave bank mode. Meter 0 reports playing slot 0 or 1. Meter 1 reports a pending request. These guarantees apply to one MIDI Clip instance.

On hosts supporting in-place resource upload, await a successful upload before arming the desired slot.

```js
const patch = trackerSlot(edited, { instrument: 'reed', slot: 'B' });
if (await player.uploadResource('phrase', patch)) await player.setControl('launch', 'B');
```

The active slot rejects replacement during playback. The initial bank uses opaque resource slot 0. Separate overlays in resource slots 1 and 2 preserve it when saving a project. Hosts that restore a whole project during resource upload can restart playback. Use the prepared A/B selector for uninterrupted switching there.
