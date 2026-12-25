// @ts-self-types="./tuning.d.ts"
import {
  controlValue,
  cvConvert,
  cvMath,
  cvSelect,
  midiNoteFilter,
  sampleHold,
  slewControl,
} from './primitives.js';

const prepared = new WeakSet();

function integer(value, min, max, label) {
  if (!Number.isInteger(value) || value < min || value > max)
    throw new RangeError(label + ' must be an integer from ' + min + ' to ' + max);
  return value;
}

function cents(interval, index) {
  if (typeof interval === 'number' && Number.isFinite(interval)) return interval;
  if (typeof interval === 'string' && /^[1-9]\d*\/[1-9]\d*$/.test(interval)) {
    const [n, d] = interval.split('/').map(Number);
    if (Number.isSafeInteger(n) && Number.isSafeInteger(d)) return 1200 * Math.log2(n / d);
  }
  throw new TypeError('intervals[' + index + '] must be finite cents or a positive integer ratio');
}

function position({ source, degrees, periodCents }, key) {
  const { keyboard, rootKey } = source;
  const offset = key - rootKey;
  const cycle = Math.floor(offset / keyboard.length);
  const degree = keyboard[offset - cycle * keyboard.length];
  return degree === null ? null : cycle * periodCents + degrees[degree];
}

/** Compile an editable scale and a repeating keyboard map into a frozen table. */
export function prepareKeyboardTuning({
  version = 1,
  intervals,
  keyboard,
  rootKey = 60,
  referenceKey = 69,
  referenceHz = 440,
  firstKey = 0,
  lastKey = 127,
}) {
  if (version !== 1) throw new RangeError('unsupported tuning version');
  if (!Array.isArray(intervals) || !intervals.length || intervals.length > 64)
    throw new RangeError('expected 1 to 64 intervals including the period');
  const degrees = [0];
  for (const [i, interval] of intervals.entries()) {
    const value = cents(interval, i);
    if (value <= degrees[i])
      throw new RangeError('intervals must strictly increase above the implicit unison');
    degrees.push(value);
  }
  const periodCents = degrees.pop();
  if (keyboard === undefined) keyboard = degrees.map((_, i) => i);
  if (!Array.isArray(keyboard) || !keyboard.length || keyboard.length > 64)
    throw new RangeError('keyboard must contain 1 to 64 keys per period');
  for (const degree of keyboard)
    if (degree !== null) integer(degree, 0, degrees.length - 1, 'keyboard degree');
  integer(rootKey, 0, 127, 'rootKey');
  integer(firstKey, 0, 127, 'firstKey');
  integer(lastKey, firstKey, 127, 'lastKey');
  integer(referenceKey, firstKey, lastKey, 'referenceKey');
  if (!Number.isFinite(referenceHz) || referenceHz <= 0)
    throw new RangeError('referenceHz must be finite and positive');
  const source = Object.freeze({
    version,
    intervals: Object.freeze([...intervals]),
    keyboard: Object.freeze([...keyboard]),
    rootKey,
    referenceKey,
    referenceHz,
    firstKey,
    lastKey,
  });
  const table = { source, periodCents, degrees: Object.freeze(degrees) };
  const reference = position(table, referenceKey);
  if (reference === null) throw new RangeError('referenceKey is unmapped');
  table.frequencies = Object.freeze(
    Array.from({ length: 128 }, (_, key) => {
      if (key < firstKey || key > lastKey) return null;
      const value = position(table, key);
      if (value === null) return null;
      const hz = referenceHz * 2 ** ((value - reference) / 1200);
      if (!(hz > 0 && Number.isFinite(hz))) throw new RangeError('invalid frequency at key ' + key);
      return hz;
    }),
  );
  prepared.add(table);
  return Object.freeze(table);
}

// Keep the existing allocator's bend, note expression and release identities.
// The correction in semitones is a linear slope plus one repeating residual
// per keyboard slot. An equal division needs no selector nodes.
function correction(table) {
  if (!prepared.has(table)) throw new TypeError('expected a prepared keyboard tuning');
  const {
    source: { rootKey, keyboard, referenceHz, referenceKey },
    degrees,
    periodCents,
  } = table;
  const step = periodCents / (100 * keyboard.length);
  const offset =
    69 - rootKey + 12 * Math.log2(referenceHz / 440) - position(table, referenceKey) / 100;
  const residuals = keyboard.map((degree, i) =>
    degree === null ? 0 : degrees[degree] / 100 - i * step,
  );
  for (const [key, hz] of table.frequencies.entries()) {
    if (hz !== null && Math.abs(69 - key + 12 * Math.log2(hz / 440)) > 240)
      throw new RangeError('pitch correction exceeds 240 semitones at key ' + key);
  }
  return { rootKey, slope: step - 1, offset, residuals };
}

function math(voice, operation, a, b) {
  const scalar = typeof b === 'number';
  const node = voice.add(cvMath, { operation, constant: scalar ? b : 0 });
  voice.connect(a, node.inputs.a);
  if (!scalar) voice.connect(b, node.inputs.b);
  return node.outputs.out;
}

function select(voice, slot, values) {
  const node = voice.add(cvSelect);
  voice.connect(slot, node.inputs.select);
  values.forEach((value, i) => {
    if (value === 0) return;
    const port = typeof value === 'number' ? voice.add(controlValue, { value }).outputs.out : value;
    voice.connect(port, node.inputs['in-' + (i + 1)]);
  });
  return node.outputs.out;
}

function semitones(voice, { rootKey, slope, offset, residuals }) {
  const key = math(voice, 'Subtract', voice.inputs.note, rootKey);
  let result = math(voice, 'Multiply', key, slope);
  if (residuals.some((v) => Math.abs(v) > 1e-10)) {
    const slot = math(voice, 'Modulo', key, residuals.length);
    if (residuals.length <= 8) result = math(voice, 'Add', result, select(voice, slot, residuals));
    else {
      const column = math(voice, 'Modulo', slot, 8);
      const row = math(voice, 'Divide', math(voice, 'Subtract', slot, column), 8);
      const rows = [];
      for (let i = 0; i < residuals.length; i += 8)
        rows.push(select(voice, column, residuals.slice(i, i + 8)));
      result = math(voice, 'Add', result, select(voice, row, rows));
    }
  }
  return math(voice, 'Add', result, offset);
}

// A muted oscillator still consumes an allocator lane. Drop holes upstream.
function filterKeys(device, midi, frequencies) {
  for (let key = 0; key < frequencies.length; key++) {
    if (frequencies[key] !== null) continue;
    const lowNote = key;
    while (frequencies[key + 1] === null) key++;
    const filter = device.add(midiNoteFilter, { lowNote, highNote: key, rangeMode: 'Outside' });
    device.connect(midi, filter.inputs.midi);
    midi = filter.outputs.out;
  }
  return midi;
}

/** Build a normal poly() subdevice and wire its MIDI input from the keyboard. */
export function tunedPoly(
  device,
  name,
  count,
  tuning,
  buildVoice,
  { alternate, held = 'freeze', glideSamples = 960, midi = device.inputs.midi, ...options } = {},
) {
  const base = correction(tuning);
  const target = alternate === undefined ? null : correction(alternate);
  if (
    target &&
    tuning.frequencies.some((hz, key) => (hz === null) !== (alternate.frequencies[key] === null))
  )
    throw new RangeError('alternate tuning must enable the same physical keys');
  if (held !== 'freeze' && held !== 'glide') throw new RangeError('held must be freeze or glide');
  integer(glideSamples, 1, 96000, 'glideSamples');
  const voices = device.poly(
    name,
    count,
    (voice) => {
      let shift = semitones(voice, base);
      if (target) {
        const amount = voice.add(controlValue, { value: 0 });
        voice.control('tuning', amount.parameters.value, { label: 'Tuning', min: 0, max: 1 });
        const policy =
          held === 'freeze'
            ? voice.add(sampleHold, { mode: 'Sample' })
            : voice.add(slewControl, { riseSamples: glideSamples, fallSamples: glideSamples });
        voice.connect(amount.outputs.out, policy.inputs.cv);
        if (held === 'freeze') voice.connect(voice.inputs.gate, policy.inputs.trigger);
        const delta = math(voice, 'Subtract', semitones(voice, target), shift);
        shift = math(voice, 'Add', shift, math(voice, 'Multiply', delta, policy.outputs.out));
      }
      const ratio = voice.add(cvConvert, { mode: 'Semitones to ratio' });
      voice.connect(shift, ratio.inputs.cv);
      buildVoice(voice, math(voice, 'Multiply', voice.inputs.pitch, ratio.outputs.out));
    },
    options,
  );
  device.connect(filterKeys(device, midi, tuning.frequencies), voices.inputs.midi);
  return voices;
}
