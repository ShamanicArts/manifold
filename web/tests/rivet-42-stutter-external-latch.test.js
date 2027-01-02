import test from 'node:test';
import assert from 'node:assert/strict';

import {
  FX_CMD,
  controlValue,
  createEffect,
  stutter,
} from '../../packages/manifold/index.js';
import { renderDevice } from '../../packages/manifold/headless.js';

function peakAbsRange(left, right, start, end) {
  let peak = 0;
  for (let i = start; i < end && i < left.length; i++) {
    const a = Math.abs(left[i]);
    const b = Math.abs(right[i]);
    if (a > peak) peak = a;
    if (b > peak) peak = b;
  }
  return peak;
}

test('RIVET-42: External + SubdivideLatched stutter latches deterministically after mix==0 idle and CLEAR_TAIL across varying idle durations', async () => {
  const sampleRate = 48_000;

  for (const idleSec of [0.5, 1.9, 5.0, 21.688]) {
    const phraseSec = 0.5;
    const holdSec = 0.8;
    const totalSec = idleSec + phraseSec + holdSec;
    const totalFrames = Math.round(totalSec * sampleRate);
    const phraseStart = Math.round(idleSec * sampleRate);
    const phraseEnd = Math.round((idleSec + phraseSec) * sampleRate);

    const left = new Float32Array(totalFrames);
    const right = new Float32Array(totalFrames);
    for (let i = phraseStart; i < phraseEnd; i++) {
      const s = 0.7 * Math.sin((2 * Math.PI * 330 * (i - phraseStart)) / sampleRate);
      left[i] = s;
      right[i] = s;
    }

    const dev = createEffect({
      id: `rivet42-${String(idleSec).replace('.', '_')}`,
      name: 'Rivet42 Stutter Latch',
      idleSleep: true,
    });
    const gateCtrl = dev.add('gateCtrl', controlValue, { value: 0.0 });
    const st = dev.add('st', stutter, {
      config: { keepHistoryWarm: true },
      triggerMode: 'External',
      holdMode: 'SubdivideLatched',
      lengthBeats: 4.0,
      gate: 1.0,
      filterDecay: 0.0,
      pitchDecay: 0.0,
      probability: 0.5,
      tempoBpm: 120.0,
      mix: 0.0,
    });
    dev.connect(dev.inputs.audio, st.inputs.audio);
    dev.connect(gateCtrl.outputs.out, st.inputs.gate);
    dev.connect(st.outputs.out, dev.outputs.audio);
    dev.expose({
      stGate: gateCtrl.parameters.value,
      stMix: st.parameters.mix,
      stLen: st.parameters.lengthBeats,
    });

    const latchTime = idleSec + phraseSec;
    const res = await renderDevice(dev, {
      sampleRate,
      seconds: totalSec,
      input: [left, right],
      commands: [{ time: 0.05, node: 'st', opcode: FX_CMD.CLEAR_TAIL }],
      automation: [
        { time: latchTime, control: 'stLen', value: 0.25 },
        { time: latchTime, control: 'stGate', value: 1.0 },
        { time: latchTime, control: 'stMix', value: 1.0 },
      ],
    });

    // After input goes silent at `latchTime`, the latched 0.25-beat phrase must loop loudly!
    const checkStart = Math.round((latchTime + 0.05) * sampleRate);
    const checkEnd = Math.round((totalSec - 0.05) * sampleRate);
    const peak = peakAbsRange(res.outputs[0], res.outputs[1], checkStart, checkEnd);
    assert.ok(
      peak > 0.35,
      `External SubdivideLatched stutter failed to latch live phrase after idleSec=${idleSec}s (peak=${peak})`,
    );
  }
});

test('RIVET-42: External stutter latches cleanly when gate rises while mix is still 0 before fading mix up', async () => {
  const sampleRate = 48_000;
  const idleSec = 1.9;
  const phraseSec = 0.5;
  const holdSec = 0.8;
  const totalSec = idleSec + phraseSec + holdSec;
  const totalFrames = Math.round(totalSec * sampleRate);
  const phraseStart = Math.round(idleSec * sampleRate);
  const phraseEnd = Math.round((idleSec + phraseSec) * sampleRate);

  const left = new Float32Array(totalFrames);
  const right = new Float32Array(totalFrames);
  for (let i = phraseStart; i < phraseEnd; i++) {
    const s = 0.7 * Math.sin((2 * Math.PI * 330 * (i - phraseStart)) / sampleRate);
    left[i] = s;
    right[i] = s;
  }

  const dev = createEffect({
    id: 'rivet42-gate-before-mix',
    name: 'Rivet42 Gate Before Mix',
    idleSleep: true,
  });
  const gateCtrl = dev.add('gateCtrl', controlValue, { value: 0.0 });
  const st = dev.add('st', stutter, {
    config: { keepHistoryWarm: true },
    triggerMode: 'External',
    holdMode: 'SubdivideLatched',
    lengthBeats: 0.25,
    gate: 1.0,
    filterDecay: 0.0,
    pitchDecay: 0.0,
    probability: 0.5,
    tempoBpm: 120.0,
    mix: 0.0,
  });
  dev.connect(dev.inputs.audio, st.inputs.audio);
  dev.connect(gateCtrl.outputs.out, st.inputs.gate);
  dev.connect(st.outputs.out, dev.outputs.audio);
  dev.expose({
    stGate: gateCtrl.parameters.value,
    stMix: st.parameters.mix,
  });

  const latchTime = idleSec + phraseSec;
  const res = await renderDevice(dev, {
    sampleRate,
    seconds: totalSec,
    input: [left, right],
    commands: [{ time: 0.05, node: 'st', opcode: FX_CMD.CLEAR_TAIL }],
    automation: [
      // Gate engages at latchTime while mix is still 0; mix opens 200 ms later after input is silent.
      { time: latchTime, control: 'stGate', value: 1.0 },
      { time: latchTime + 0.2, control: 'stMix', value: 1.0 },
    ],
  });

  const checkStart = Math.round((latchTime + 0.25) * sampleRate);
  const checkEnd = Math.round((totalSec - 0.05) * sampleRate);
  const peak = peakAbsRange(res.outputs[0], res.outputs[1], checkStart, checkEnd);
  assert.ok(
    peak > 0.35,
    `External stutter failed to latch when gate rose before mix faded up (peak=${peak})`,
  );
});
