// Raw graph lanes on tags 9/10/12 are integer ABI words, not MIDI bytes.
// In particular, never round an occurrence ID through a float parameter.
export function validEventPayload(kind, channel, note, velocity, value) {
  if (!Number.isFinite(Math.fround(value))) return false;
  if (kind === 12)
    return (
      channel >= 0 &&
      channel <= 0x7f0f &&
      (channel & 255) <= 15 &&
      [2, 5, 6].includes(note) &&
      velocity >= 0 &&
      velocity <= 0x7fffffff &&
      (note === 2 ? Math.abs(value) <= 120 : value >= 0 && value <= 1)
    );
  if (channel < 0 || channel > 15 || note < 0 || note > 127 || velocity < 0) return false;
  if (kind === 9 || kind === 10)
    return velocity <= 0x7fffffff && (kind === 10 || (value >= 0 && value <= 1));
  return kind >= 0 && kind <= 5 && velocity <= 127;
}

// Named performance events become the existing engine event contract here.
export function encodeMidiEvent(nodeId, event) {
  const kind = {
    noteOn: 0,
    noteOff: 1,
    allNotesOff: 2,
    pitchBend: 3,
    controlChange: 4,
    control: 5,
    noteOnId: 9,
    noteOffId: 10,
    noteExpressionId: 12,
  }[event?.type];
  if (!Number.isInteger(nodeId) || nodeId < 1 || kind === undefined)
    throw new Error('Use a declared MIDI input and a named MIDI event');
  let { channel = 0, note = 0, velocity = event.type === 'noteOn' ? 100 : 0, offset = 0 } = event;
  if (kind === 9 || kind === 10 || kind === 12) {
    const { noteId, expression } = event;
    if (
      ![noteId, channel, event.note, offset].every(Number.isInteger) ||
      channel < 0 ||
      channel > 15 ||
      note < 0 ||
      note > 127 ||
      offset < 0 ||
      offset > 4096
    )
      throw new RangeError('A scoped note needs an ID, a channel, a key and a frame offset');
    const a = kind === 12 ? channel | (note << 8) : channel;
    const b = kind === 12 ? { tuning: 2, brightness: 5, pressure: 6 }[expression] : note;
    const value = kind === 12 ? event.value : kind === 9 ? event.velocity : 0;
    if (!Number.isFinite(value) || !validEventPayload(kind, a, b, noteId, value))
      throw new RangeError('Invalid scoped expression, note ID or normalized velocity');
    return {
      nodeId,
      kind,
      channel: a,
      note: b,
      velocity: noteId,
      value: Math.fround(value),
      offset,
    };
  }
  // A host-fed control value: `index` selects the target node's lane, `value`
  // is any finite float. It rides the MIDI lanes with the float beside them.
  let value = 0;
  if (event.type === 'control') {
    const { index = 0 } = event;
    if (!Number.isInteger(index) || index < 0 || index > 127 || !Number.isFinite(event.value))
      throw new Error('Control events use a lane index 0–127 and a finite value');
    note = index;
    value = Math.fround(event.value);
  }
  if (event.type === 'pitchBend') {
    if (!Number.isInteger(event.value) || event.value < 0 || event.value > 16383)
      throw new Error('Pitch bend uses a 14-bit value from 0 to 16383; 8192 is the centre');
    note = event.value & 127;
    velocity = event.value >> 7;
  }
  if (event.type === 'controlChange') {
    if (
      !Number.isInteger(event.controller) ||
      event.controller < 0 ||
      event.controller > 127 ||
      !Number.isInteger(event.value) ||
      event.value < 0 ||
      event.value > 127
    )
      throw new Error('Control change uses a controller number and a value from 0 to 127');
    note = event.controller;
    velocity = event.value;
  }
  if (
    !Number.isInteger(channel) ||
    channel < 0 ||
    channel > 15 ||
    !Number.isInteger(note) ||
    note < 0 ||
    note > 127 ||
    !Number.isInteger(velocity) ||
    velocity < 0 ||
    velocity > 127 ||
    !Number.isInteger(offset) ||
    offset < 0 ||
    offset > 4096
  ) {
    throw new RangeError(
      `MIDI needs integer channel 0–15 (got ${channel}), note 0–127 (got ${note}), velocity 0–127 (got ${velocity}), and frame offset 0–4096 (got ${offset})`,
    );
  }
  return { nodeId, kind, channel, note, velocity, offset, value };
}
