import test from 'node:test';
import assert from 'node:assert/strict';
import { createInstrument, oscillator, adsr } from '@shamanicarts/manifold';
import { renderDevice } from '@shamanicarts/manifold/headless';
import { prepareKeyboardTuning, tunedPoly } from '@shamanicarts/manifold/tuning';
import { DeviceMidiInput } from '../../packages/manifold/device-midi.js';

const tritave = prepareKeyboardTuning({
  intervals: ['9/8', '4/3', '3/2', '5/3', 1200, '9/4', '3/1'],
  keyboard: [0, 1, null, 2, 3, 4, 5, 6],
  referenceKey: 64,
  referenceHz: 330,
  firstKey: 36,
  lastKey: 90,
});

function close(actual, expected, tolerance = 1e-9) {
  assert.ok(
    Math.abs(actual - expected) < tolerance,
    'expected ' + expected + ', received ' + actual,
  );
}

test('a non-root reference, negative cycles, keyboard holes and independent source data', () => {
  const { frequencies, degrees, source } = tritave;
  assert.equal(frequencies.length, 128);
  assert.equal(degrees[0], 0);
  assert.equal(degrees.length, 7);
  close(frequencies[64], 330);
  close(frequencies[60], 220);
  close(frequencies[59], 165);
  close(frequencies[52], 220 / 3);
  close(frequencies[68], 660);
  close(frequencies[66], 440);
  for (const key of [35, 54, 62, 70, 91]) assert.equal(frequencies[key], null);
  const edit = JSON.parse(JSON.stringify(source));
  const copy = prepareKeyboardTuning(edit);
  edit.intervals[0] = 100;
  edit.keyboard[1] = null;
  assert.deepEqual(copy, tritave);
  assert.throws(() => {
    copy.source.keyboard[0] = 2;
  }, TypeError);
  assert.throws(() => {
    copy.frequencies[64] = 440;
  }, TypeError);
});

test('the default map repeats every degree, including the last of 64', () => {
  const division = prepareKeyboardTuning({
    intervals: Array.from({ length: 64 }, (_, i) => (i + 1) * 18.75),
  });
  close(division.frequencies[69], 440);
  close(division.frequencies[5], 220);
  close(division.frequencies[123], 440 * 2 ** (54 / 64));
});

test('reject ambiguous interval syntax, sparse arrays, overlong maps and bad anchors', () => {
  for (const intervals of [
    [],
    Array(1),
    [0, 1200],
    ['1/1'],
    [100, 100],
    [500, 300],
    [Infinity],
    [NaN],
    ['1/0'],
    ['4/3junk'],
    ['700'],
    ['9999999999999999999/2'],
    Array.from({ length: 65 }, (_, i) => i + 1),
  ]) {
    assert.throws(() => prepareKeyboardTuning({ intervals }), /interval/);
  }
  for (const patch of [
    { keyboard: [0, 7] },
    { keyboard: [] },
    { keyboard: Array(65).fill(0) },
    { keyboard: [,] },
    { rootKey: -1 },
    { referenceKey: 62 },
    { referenceKey: 127 },
    { referenceHz: NaN },
    { referenceHz: 0 },
    { version: 2 },
    { firstKey: 72, lastKey: 20 },
    { referenceHz: Number.MAX_VALUE },
  ])
    assert.throws(() => prepareKeyboardTuning({ ...tritave.source, ...patch }), RangeError);
});

function instrument(table, options = {}, voices = 1) {
  const device = createInstrument({ id: 'tuning-test', name: 'Tuning test' });
  const keys = tunedPoly(
    device,
    'keys',
    voices,
    table,
    (voice, pitch) => {
      const osc = voice.add(oscillator, { waveform: 'sine', level: 0.35 });
      const env = voice.add(adsr, { attack: 0.002, decay: 0.03, sustain: 0.9, release: 0.02 });
      voice.connect(pitch, osc.inputs.frequency);
      voice.connect(voice.inputs.gate, env.inputs.gate);
      voice.chain(osc, env, voice.outputs.audio);
    },
    options,
  );
  if (options.alternate) device.expose({ tuning: keys.controls.tuning });
  device.connect(keys.outputs.audio, device.outputs.audio);
  assert.deepEqual(device.validate(), { valid: true, warnings: [] });
  return device;
}

function pitchAt({ outputs: [left], sampleRate }, start) {
  const crossings = [];
  for (let i = Math.floor(start * sampleRate); i < Math.floor((start + 0.1) * sampleRate); i++) {
    if (left[i] < 0 && left[i + 1] >= 0) crossings.push(i + left[i] / (left[i] - left[i + 1]));
  }
  assert.ok(crossings.length > 3, 'expected a sustained sine');
  return ((crossings.length - 1) * sampleRate) / (crossings.at(-1) - crossings[0]);
}

function checkCents(render, start, expected) {
  close(1200 * Math.log2(pitchAt(render, start) / expected), 0, 0.2);
}

test('graph rejects incompatible retune masks and excessive CV corrections before rendering', () => {
  const other = prepareKeyboardTuning({ ...tritave.source, firstKey: 40 });
  assert.throws(() => instrument(tritave, { alternate: other }), /same physical keys/);
  assert.throws(() => instrument(tritave, { held: 'jump' }), /held/);
  assert.throws(() => instrument(tritave, { glideSamples: 0 }), /glideSamples/);
  assert.throws(() => instrument(tritave.source), /prepared/);
  assert.throws(() => instrument(prepareKeyboardTuning({ intervals: ['3/1'] })), /240 semitones/);
});

test('a hole cannot steal the only lane and the compiled pitch matches the table below the anchor', async () => {
  const keys = instrument(tritave);
  const rendered = await renderDevice(keys, {
    seconds: 0.65,
    notes: [
      { note: 59, start: 0.01, duration: 0.55 },
      { note: 62, start: 0.13, duration: 0.2 },
    ],
  });
  checkCents(rendered, 0.39, tritave.frequencies[59]);
  const blocked = await renderDevice(keys, {
    seconds: 0.25,
    notes: [{ note: 62, start: 0, duration: 0.15 }],
  });
  assert.equal(blocked.stats.silent, true);
});

test('selectors above eight slots and duplicate degrees retain independent releases', async () => {
  const tuning = prepareKeyboardTuning({
    intervals: Array.from({ length: 12 }, (_, i) => (i + 1) * 100),
    keyboard: [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 9, 11],
  });
  const rendered = await renderDevice(instrument(tuning, {}, 2), {
    seconds: 0.8,
    notes: [
      { note: 69, start: 0.01, duration: 0.15 },
      { note: 70, start: 0.08, duration: 0.55 },
    ],
  });
  checkCents(rendered, 0.45, 440);
  assert.ok(rendered.outputs[0].slice(-2048).every((sample) => Math.abs(sample) < 1e-5));
});

for (const held of ['freeze', 'glide'])
  test('retune with sustain down, release, and attack again using ' + held, async () => {
    const alternate = prepareKeyboardTuning({ ...tritave.source, referenceHz: 440 });
    const keys = instrument(tritave, { alternate, held, glideSamples: 960 });
    const keyboard = new DeviceMidiInput();
    const events = [];
    let now;
    const host = { ready: true, sendEvent: (event) => events.push({ ...event, time: now }) };
    const send = (time, event) => {
      now = time;
      return keyboard.send(host, 1, event);
    };
    await send(0.01, { type: 'note-on', note: 64 });
    await send(0.15, { type: 'sustain', down: true });
    await send(0.2, { type: 'note-off', note: 64 });
    assert.equal(events.length, 1);
    await send(0.78, { type: 'sustain', down: false });
    const [on, off] = events;
    assert.equal(off.note, on.note);
    const take = await renderDevice(keys, {
      seconds: 1.5,
      notes: [
        { note: on.note, start: on.time, duration: off.time - on.time },
        { note: 64, start: 0.95, duration: 0.5 },
      ],
      automation: [{ time: 0.33, control: 'tuning', value: 1 }],
    });
    checkCents(take, 0.2, 330);
    checkCents(take, 0.64, held === 'freeze' ? 330 : 440);
    const silence = take.outputs[0].subarray(
      Math.floor(0.87 * take.sampleRate),
      Math.floor(0.93 * take.sampleRate),
    );
    assert.ok(
      silence.every((sample) => Math.abs(sample) < 1e-5),
      'the pedal release must close the voice',
    );
    checkCents(take, 1.3, 440);
  });
