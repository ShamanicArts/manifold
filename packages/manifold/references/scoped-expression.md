# Scoped note expression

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

## Runtime boundary

Typed attacks and releases use tags 9 and 10. Tag 12 packs channel and key in A, expression selector in B, the integer occurrence ID in C and the expression value in D. Prefer the named browser API. The compact trace omits IDs and expression values. It cannot replay expressive performances.

In Rust, handle the new `EventKind::NoteExpressionId` variant in exhaustive matches. Fill in `supports_note_expression_id` for exhaustive capability literals or add `..NodeCapabilities::NONE`. Only advertise support when the complete path can preserve ownership.
