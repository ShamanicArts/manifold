// @ts-self-types="./tonewheel-engine.d.ts"
import { createInstrument } from './device.js';
import { adsr, gain, midiNoteFilter, oscillator, voiceAllocator } from './device-primitives.js';

const manual = [
  { semitones: -12, label: '16′', gain: 0.68 },
  { semitones: 7, label: '5⅓′', gain: 0.32 },
  { semitones: 0, label: '8′', gain: 1 },
  { semitones: 12, label: '4′', gain: 0.75 },
  { semitones: 19, label: '2⅔′', gain: 0.23 },
  { semitones: 24, label: '2′', gain: 0.36 },
  { semitones: 28, label: '1⅗′', gain: 0.08 },
  { semitones: 31, label: '1⅓′', gain: 0.1 },
  { semitones: 36, label: '1′', gain: 0 },
];

function range(name, value, min, max, integer = false) {
  if (
    !Number.isFinite(value) ||
    (integer && !Number.isInteger(value)) ||
    value < min ||
    value > max
  ) {
    throw new RangeError(`${name} must be ${integer ? 'an integer ' : ''}in ${min}..${max}`);
  }
  return value;
}

/**
 * Resolve each key and stop to a MIDI-numbered source at authoring time.
 * A repeated terminal stays in every bus that addresses it.
 */
export function prepareTonewheelMap({
  lowNote = 36,
  highNote = 96,
  lowWheel = 36,
  highWheel = 114,
  stops = manual,
} = {}) {
  range('lowNote', lowNote, 0, 127, true);
  range('highNote', highNote, lowNote, 127, true);
  range('lowWheel', lowWheel, 0, 116, true);
  range('highWheel', highWheel, lowWheel + 11, 127, true);
  if (!Array.isArray(stops) || stops.length < 1 || stops.length > 9) {
    throw new RangeError('stops must contain 1..9 drawbars');
  }
  const registration = Array.from(stops, (stop, i) => {
    const label = stop?.label ?? `Drawbar ${i + 1}`;
    if (typeof label !== 'string' || !label.trim()) throw new TypeError('Expected a stop label');
    const semitones = range('stop semitones', stop?.semitones, -127, 127, true);
    const level = range('stop gain', stop.gain ?? 1, 0, 1);
    return Object.freeze({ label, semitones, gain: level });
  });
  const keys = [];
  const wheels = new Set();
  for (let note = lowNote; note <= highNote; note++) {
    const terminals = registration.map(({ semitones }) => {
      let terminal = note + semitones;
      while (terminal < lowWheel) terminal += 12;
      while (terminal > highWheel) terminal -= 12;
      wheels.add(terminal);
      return terminal;
    });
    keys.push(Object.freeze({ note, terminals: Object.freeze(terminals) }));
  }
  return Object.freeze({
    stops: Object.freeze(registration),
    keys: Object.freeze(keys),
    wheels: Object.freeze([...wheels].sort((a, b) => a - b)),
  });
}

// Compensate the mixer's centre pan law. Adding another silent key or stop must
// leave the first contact at exactly the same nominal level.
function sum(device, name, sources) {
  return sources.length === 1 ? sources[0] : device.mix(name, sources, { masterLevel: Math.SQRT2 });
}

/**
 * Build a single manual. One continuously running sine per terminal feeds all
 * its key contacts. Incoming MIDI gates the taps without resetting any wheel.
 * Each drawbar has a linear gain target. Live changes use the usual gain smoothing.
 */
export function createTonewheelEngine(options = {}) {
  const { keys, stops, wheels } = prepareTonewheelMap(options);
  const attack = range('attack', options.attack ?? 0.002, 0.001, 5);
  const release = range('release', options.release ?? 0.008, 0.001, 10);
  const level = range('wheelLevel', options.wheelLevel ?? 0.05, 0, 1);
  const device = createInstrument({
    id: options.id ?? 'manifold-tonewheel',
    name: options.name ?? 'Tonewheel',
  });
  const sources = new Map();
  for (const note of wheels) {
    const wheel = device.add(`wheel${note}`, oscillator, {
      waveform: 'Sine',
      frequency: 440 * 2 ** ((note - 69) / 12),
      level,
    });
    sources.set(note, wheel);
  }
  const buses = stops.map(() => []);
  for (const { note, terminals } of keys) {
    const filter = device.add(`filter${note}`, midiNoteFilter, { lowNote: note, highNote: note });
    const key = device.add(`key${note}`, voiceAllocator, { config: { voices: 1 } });
    device.chain(device.inputs.midi, filter, key.inputs.midi);

    // Equal taps within a key share a contact envelope. Each still contributes
    // separately to its own drawbar, including after octave foldback.
    const taps = new Map();
    terminals.forEach((terminal, i) => {
      if (!taps.has(terminal)) {
        const tap = device.add(`tap${note}_${terminal}`, adsr, {
          attack,
          decay: 0.01,
          sustain: 1,
          release,
        });
        device.connect(sources.get(terminal), tap.inputs.audio);
        device.connect(key.outputs['gate-1'], tap.inputs.gate);
        taps.set(terminal, tap);
      }
      buses[i].push(taps.get(terminal));
    });
  }
  const drawbars = stops.map(({ label, gain: level }, i) => {
    const name = `drawbar${i + 1}`;
    const bar = device.add(name, gain, { level });
    device.connect(sum(device, `bus${i + 1}`, buses[i]), bar);
    device.control(name, bar.parameters.level, { group: 'Drawbars', label, min: 0, max: 1 });
    return bar;
  });
  device.connect(sum(device, 'manual', drawbars), device.outputs.audio);
  return device;
}
