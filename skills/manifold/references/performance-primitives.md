# Playing and routing individual notes

## Trigger a new attack while the gate stays open

Use `stepSequencerV2` from `@shamanicarts/manifold` with the compose pack. The original `stepSequencer` keeps its original ports and timing. V2 retains `midi`, `pitchCv` and `gate`, and adds a one-frame `trigger` output. Feed the gate to a sustaining envelope. Feed the trigger to a separate transient, filter contour, or event counter. The two signals can differ on consecutive strikes.

```js
const seq = device.add('line', stepSequencerV2, {
  tempo: 120, division: '1/16', swing: 0.75,
});
seq.resource({
  kind: 10, slot: 0, meta: [1],
  data: [72, 96, 0.95, 1, 4],
});
const everyThird = device.add('third', eventCounter, { length: 3, step: 1 });
device.connect(seq.outputs.trigger, everyThird.inputs.clock);
```

The opaque-state resource stores 1–16 rows of five numbers each. Each row supplies note, velocity, gate fraction, probability and ratchet count (1–4). Draw probability once per cell. Ratchets subdivide the swung duration of the accepted cell. The example plays four attacks per cell. Saving the device persists this resource. See `web/tests/step-trigger.test.js` for a rendered round trip.

`eventCounter` takes rising edges on `clock` and `reset` at 0.5. A simultaneous reset wins. A held clock counts once. Both `length` and `step` accept 1–65,536. `index` holds the value after each advance, starting at zero. With unit step and length three, successive edges yield 1, 2, 0. `wrap` pulses for one frame on the third edge. Two high samples in a row are one high level. Use `EventCounter::advance` in Rust to count discrete events directly.

In Rust, `manifold_pack_compose::AttackGate` separates `attack()` and `release()` from `tick()`. An attack followed by release at the same sample produces `(true, false)`. Multiple attacks at that sample on the same lane produce one pulse. Use separate lanes to preserve simultaneous voices.

## Bend one of two fingers on the same key

Send events through the declared MIDI input on a running `BrowserDeviceHost`. A nonnegative 31-bit `noteId` identifies one strike for its entire lifetime. Preserve the input channel and key even if a later node transposes the note.

```js
const a = { channel: 3, note: 60, noteId: 16777219 };
const b = { ...a, noteId: 16777475 };
host.sendMidi('midi', { type: 'noteOnId', ...a, velocity: 0.8 });
host.sendMidi('midi', { type: 'noteOnId', ...b, velocity: 0.6 });
// On a subsequent gesture while both notes are held
host.sendMidi('midi', {
  type: 'noteExpressionId', ...b, expression: 'tuning', value: 12,
});
// Release each finger individually
host.sendMidi('midi', { type: 'noteOffId', ...a });
host.sendMidi('midi', { type: 'noteOffId', ...b });
```

`pressure` and `brightness` accept 0–1. `tuning` accepts −120 to +120 semitones. Typed velocity is normalized, including zero as an attack. Plain MIDI uses its separate byte convention. Keep IDs unique across merged sources and wait until old events have drained before reuse. The host cannot recover lost identities for anonymous overlaps. Check `supportsNoteOccurrenceId` and `supportsNoteExpressionId` through the route. Treat chord and arpeggiator expansions as new ownership problems.

## Choose attack and release samples together

Use `regionSelector` from the sampler pack. Its MIDI input routes to eight named MIDI outputs. The first lane defaults to Attack and the others to Off. To silence the first lane while using other lanes, set `trigger1: 'Off'`.

```js
const zones = device.add('zones', regionSelector, {
  articulation: 4,
  trigger1: 'Attack', keyMin1: 48, keyMax1: 72, velMin1: 64, articulation1: 4,
  trigger8: 'Release', keyMin8: 48, keyMax8: 72, velMin8: 64, articulation8: 4,
});
const body = device.add('body', sampleRegion, { oneShot: 1 });
const damper = device.add('damper', sampleRegion, { oneShot: 1 });
// Supply each player with .sample(...) and route the audio into a mixer.
device.connect(device.inputs.midi, zones.inputs.midi);
device.connect(zones.outputs.region1, body.inputs.midi);
device.connect(zones.outputs.region8, damper.inputs.midi);
```

Each lane has inclusive `keyMin`, `keyMax`, `velMin`, `velMax` bounds and an `articulation` filter (−1 matches any). Append the lane number to each name. `gainN` scales outgoing velocity, with zero muting the lane. `sampleRegion` ignores velocity. Use a velocity-sensitive destination for dynamics.

Selection captures the attack key, velocity and articulation. Moving a control while holding the key leaves its pending release intact. The release destination receives an on/off pair at the same frame, so choose one-shot playback. A group stop suppresses release layers. Meter bands 0, 1 and 2 report held notes, rejected strikes and overflow. See `web/tests/region-selector.test.js` for the complete graph.

The standalone Rust selector accepts up to 512 configured regions, eight matches per phase and 64 simultaneous note IDs. It selects layers. The caller owns sample storage, playback, cancellation on steals and voice allocation. The graph adapter has eight physical outputs.
