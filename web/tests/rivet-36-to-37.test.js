import test from 'node:test';
import assert from 'node:assert/strict';

import {
  FX_CMD,
  chorus,
  createEffect,
  createInstrument,
  describePrimitive,
  earlyReflections,
  midiClip,
  pitchShifter,
  sampleSlicer,
  sum2,
} from '../../packages/manifold/index.js';
import { lintDevice } from '../../packages/manifold/cli/lint.js';
import { renderDevice } from '../../packages/manifold/headless.js';

function peakAbsRange(left, right, start, end) {
  let peak = 0;
  for (let i = start; i < end; i++) {
    const a = Math.abs(left[i]);
    const b = Math.abs(right[i]);
    if (a > peak) peak = a;
    if (b > peak) peak = b;
  }
  return peak;
}

function burstInput(sampleRate, totalSeconds, burstSeconds) {
  const frames = Math.round(sampleRate * totalSeconds);
  const burstFrames = Math.round(sampleRate * burstSeconds);
  const left = new Float32Array(frames);
  const right = new Float32Array(frames);
  for (let i = 0; i < burstFrames; i++) {
    const env = i < 96 ? i / 96 : i > burstFrames - 96 ? (burstFrames - i) / 96 : 1;
    const s = 0.65 * env * Math.sin((2 * Math.PI * 220 * i) / sampleRate);
    left[i] = s;
    right[i] = s;
  }
  return [left, right];
}

test('RIVET-36: sampleSlicer docs and lint surface 2 * sliceCount reverse-slice MIDI footprint', () => {
  const desc = describePrimitive('sample-slicer');
  assert.ok(desc, 'sample-slicer primitive should exist');
  assert.match(desc.description, /2 \* sliceCount/i);
  assert.match(desc.description, /reverse slices/i);

  const sliceCountParam = desc.parameters.find((p) => p.name === 'sliceCount');
  const baseNoteParam = desc.parameters.find((p) => p.name === 'baseNote');
  assert.match(sliceCountParam?.description ?? '', /2 \* N/i);
  assert.match(baseNoteParam?.description ?? '', /reverse slices/i);

  // Two slicers sharing a MIDI bus with baseNote 36 & 52 (sliceCount 16):
  // forward banks 36..51 and 52..67 look disjoint, but slicer A's reverse bank
  // occupies 52..67 and collides directly with slicer B's forward bank!
  const colliding = createInstrument({ id: 'colliding-slicers', name: 'Colliding Slicers' });
  {
    const s1 = colliding.add('s1', sampleSlicer, { sliceCount: 16, baseNote: 36 });
    const s2 = colliding.add('s2', sampleSlicer, { sliceCount: 16, baseNote: 52 });
    const bus = colliding.add('bus', sum2);
    colliding.connect(colliding.inputs.midi, s1);
    colliding.connect(colliding.inputs.midi, s2);
    colliding.connect(s1, bus.inputs.a);
    colliding.connect(s2, bus.inputs.b);
    colliding.connect(bus, colliding.outputs.audio);
  }
  const collisionReport = lintDevice(colliding);
  const overlapDiags = collisionReport.diagnostics.filter(
    (d) => d.code === 'dsp.sample-slicer-midi-overlap',
  );
  assert.equal(overlapDiags.length, 1, 'should flag reverse-slice MIDI bank overlap');
  assert.match(overlapDiags[0].message, /reverse-slice/i);

  // Properly spaced by 2 * sliceCount (36..67 and 68..99) -> zero overlap warnings.
  const spaced = createInstrument({ id: 'spaced-slicers', name: 'Spaced Slicers' });
  {
    const s1 = spaced.add('s1', sampleSlicer, { sliceCount: 16, baseNote: 36 });
    const s2 = spaced.add('s2', sampleSlicer, { sliceCount: 16, baseNote: 68 });
    const bus = spaced.add('bus', sum2);
    spaced.connect(spaced.inputs.midi, s1);
    spaced.connect(spaced.inputs.midi, s2);
    spaced.connect(s1, bus.inputs.a);
    spaced.connect(s2, bus.inputs.b);
    spaced.connect(bus, spaced.outputs.audio);
  }
  const spacedReport = lintDevice(spaced);
  assert.equal(
    spacedReport.diagnostics.filter((d) => d.code === 'dsp.sample-slicer-midi-overlap').length,
    0,
    'slicers spaced by >= 2 * sliceCount should pass cleanly',
  );

  // Separate MIDI sources with identical baseNote -> zero overlap warnings.
  const separateBuses = createInstrument({ id: 'separate-bus-slicers', name: 'Separate Buses' });
  {
    const c1 = separateBuses.add('c1', midiClip, { lengthBeats: 4 });
    const c2 = separateBuses.add('c2', midiClip, { lengthBeats: 4 });
    const s1 = separateBuses.add('s1', sampleSlicer, { sliceCount: 16, baseNote: 60 });
    const s2 = separateBuses.add('s2', sampleSlicer, { sliceCount: 16, baseNote: 60 });
    const bus = separateBuses.add('bus', sum2);
    separateBuses.connect(c1, s1);
    separateBuses.connect(c2, s2);
    separateBuses.connect(s1, bus.inputs.a);
    separateBuses.connect(s2, bus.inputs.b);
    separateBuses.connect(bus, separateBuses.outputs.audio);
  }
  const separateReport = lintDevice(separateBuses);
  assert.equal(
    separateReport.diagnostics.filter((d) => d.code === 'dsp.sample-slicer-midi-overlap').length,
    0,
    'slicers on distinct MIDI buses should not warn',
  );
});

test('RIVET-37: FX_CMD.CLEAR_TAIL click-freely flushes chorus and pitchShifter tails in WASM', async () => {
  const sampleRate = 48_000;
  const seconds = 0.6;
  const input = burstInput(sampleRate, seconds, 0.25);

  const chorusDev = createEffect({ id: 'chorus-flush-test', name: 'Chorus Flush Test' });
  const chorusFx = chorusDev.add('fx', chorus, {
    rateHz: 0.8,
    depth: 0.7,
    voices: 4,
    spread: 1.0,
    feedback: 0.92,
    mix: 1.0,
  });
  chorusDev.connect(chorusDev.inputs.audio, chorusFx);
  chorusDev.connect(chorusFx, chorusDev.outputs.audio);

  const chorusUnflushed = await renderDevice(chorusDev, { sampleRate, seconds, input });
  const chorusFlushed = await renderDevice(chorusDev, {
    sampleRate,
    seconds,
    input,
    commands: [{ time: 0.26, node: 'fx', opcode: FX_CMD.CLEAR_TAIL }],
  });

  const checkStart = Math.round(0.27 * sampleRate);
  const checkEnd = Math.round(0.55 * sampleRate);
  const chorusUnflushedPeak = peakAbsRange(
    chorusUnflushed.outputs[0],
    chorusUnflushed.outputs[1],
    checkStart,
    checkEnd,
  );
  const chorusFlushedPeak = peakAbsRange(
    chorusFlushed.outputs[0],
    chorusFlushed.outputs[1],
    checkStart,
    checkEnd,
  );
  assert.ok(
    chorusUnflushedPeak > 0.05,
    `expected loud unflushed chorus tail, got ${chorusUnflushedPeak}`,
  );
  assert.ok(
    chorusFlushedPeak <= 1e-6,
    `expected flushed chorus tail <= 1e-6, got ${chorusFlushedPeak}`,
  );

  const pitchDev = createEffect({ id: 'pitch-shifter-flush-test', name: 'Pitch Shifter Flush' });
  const pitchFx = pitchDev.add('fx', pitchShifter, {
    pitchSemitones: 7,
    windowMs: 80,
    feedback: 0.88,
    mix: 1.0,
  });
  pitchDev.connect(pitchDev.inputs.audio, pitchFx);
  pitchDev.connect(pitchFx, pitchDev.outputs.audio);

  const pitchUnflushed = await renderDevice(pitchDev, { sampleRate, seconds, input });
  const pitchFlushed = await renderDevice(pitchDev, {
    sampleRate,
    seconds,
    input,
    commands: [{ time: 0.26, node: 'fx', opcode: FX_CMD.CLEAR_TAIL }],
  });

  const pitchUnflushedPeak = peakAbsRange(
    pitchUnflushed.outputs[0],
    pitchUnflushed.outputs[1],
    checkStart,
    checkEnd,
  );
  const pitchFlushedPeak = peakAbsRange(
    pitchFlushed.outputs[0],
    pitchFlushed.outputs[1],
    checkStart,
    checkEnd,
  );
  assert.ok(
    pitchUnflushedPeak > 0.05,
    `expected loud unflushed pitchShifter tail, got ${pitchUnflushedPeak}`,
  );
  assert.ok(
    pitchFlushedPeak <= 1e-6,
    `expected flushed pitchShifter tail <= 1e-6, got ${pitchFlushedPeak}`,
  );
});

test('RIVET-38: FX_CMD.CLEAR_TAIL click-freely flushes earlyReflections tails in WASM', async () => {
  const sampleRate = 48_000;
  const seconds = 0.6;
  const input = burstInput(sampleRate, seconds, 0.25);

  const erDev = createEffect({ id: 'er-flush-test', name: 'Early Reflections Flush' });
  const erFx = erDev.add('fx', earlyReflections, {
    room: 'Cathedral',
    size: 2.0,
    preDelayMs: 40,
    mix: 1.0,
  });
  erDev.connect(erDev.inputs.audio, erFx);
  erDev.connect(erFx, erDev.outputs.audio);

  const erUnflushed = await renderDevice(erDev, { sampleRate, seconds, input });
  const erFlushed = await renderDevice(erDev, {
    sampleRate,
    seconds,
    input,
    commands: [{ time: 0.26, node: 'fx', opcode: FX_CMD.CLEAR_TAIL }],
  });

  const checkStart = Math.round(0.27 * sampleRate);
  const checkEnd = Math.round(0.55 * sampleRate);
  const erUnflushedPeak = peakAbsRange(
    erUnflushed.outputs[0],
    erUnflushed.outputs[1],
    checkStart,
    checkEnd,
  );
  const erFlushedPeak = peakAbsRange(
    erFlushed.outputs[0],
    erFlushed.outputs[1],
    checkStart,
    checkEnd,
  );
  assert.ok(
    erUnflushedPeak > 0.05,
    `expected loud unflushed earlyReflections tail, got ${erUnflushedPeak}`,
  );
  assert.ok(
    erFlushedPeak <= 1e-6,
    `expected flushed earlyReflections tail <= 1e-6, got ${erFlushedPeak}`,
  );
});
