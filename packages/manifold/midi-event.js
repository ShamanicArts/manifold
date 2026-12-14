// Named performance events become the existing engine event contract here.
export function encodeMidiEvent(nodeId, event) {
  const kind = {
    noteOn: 0,
    noteOff: 1,
    allNotesOff: 2,
    pitchBend: 3,
    controlChange: 4,
    control: 5,
  }[event?.type];
  if (!Number.isInteger(nodeId) || nodeId < 1 || kind === undefined)
    throw new Error('Use a declared MIDI input and a named MIDI event');
  let { channel = 0, note = 0, velocity = event.type === 'noteOn' ? 100 : 0, offset = 0 } = event;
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
  )
    throw new Error('MIDI needs channel 0–15, note and velocity 0–127, and frame offset 0–4096');
  return { nodeId, kind, channel, note, velocity, offset, value };
}
