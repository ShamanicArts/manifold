import test from 'node:test';
import assert from 'node:assert/strict';
import {
  createEffect,
  gain,
  reverseDelay,
  stutter,
  sum2,
} from '../../packages/manifold/index.js';
import { renderDevice } from '../../packages/manifold/headless.js';
import { lowerDevice } from '../../packages/manifold/device-lowering.js';
import { lintDevice } from '../../packages/manifold/cli/lint.js';

function makeToneBurst(sampleRate, totalSec, burstStartSec, burstEndSec, freqHz = 330) {
  const n = Math.round(sampleRate * totalSec);
  const start = Math.round(sampleRate * burstStartSec);
  const end = Math.round(sampleRate * burstEndSec);
  const buf = new Float32Array(n);
  for (let i = start; i < end && i < n; i++) {
    buf[i] = 0.8 * Math.sin((2 * Math.PI * freqHz * i) / sampleRate);
  }
  return buf;
}

test('RIVET-34: keepHistoryWarm keeps reverseDelay and stutter ring buffers warm behind a muted send under idleSleep: true', async () => {
  const sr = 48000;
  // Audio plays during 0.00..0.28 s while sendGain is 0.0; then input goes silent and
  // sendGain snaps open to 1.0 at t=0.28 s so ONLY pre-recorded ring history can sound!
  const burst = makeToneBurst(sr, 0.55, 0.0, 0.28, 330);

  const makeParallelReverse = ({ idleSleep, keepHistoryWarm }) => {
    const dev = createEffect({
      id: 'rev-send',
      name: 'Rev Send',
      idleSleep,
    });
    const rd = dev.add('rd', reverseDelay, {
      ...(keepHistoryWarm ? { config: { keepHistoryWarm: true } } : {}),
      timeMs: 220,
      windowMs: 120,
      feedback: 0.2,
      mix: 1.0,
    });
    const sendGain = dev.add('sendGain', gain, { level: 0.0 });
    dev.connect(dev.inputs.audio, rd);
    dev.connect(rd, sendGain);
    dev.connect(sendGain, dev.outputs.audio);
    dev.expose({ sendLevel: sendGain.parameters.level });
    return dev;
  };

  const renderOpts = {
    sampleRate: sr,
    seconds: 0.55,
    input: [burst, burst],
    automation: [{ time: 0.28, control: 'sendLevel', value: 1.0 }],
  };

  const coldSleep = await renderDevice(
    makeParallelReverse({ idleSleep: true, keepHistoryWarm: false }),
    renderOpts,
  );
  const warmSleep = await renderDevice(
    makeParallelReverse({ idleSleep: true, keepHistoryWarm: true }),
    renderOpts,
  );
  const reference = await renderDevice(
    makeParallelReverse({ idleSleep: false, keepHistoryWarm: false }),
    renderOpts,
  );

  const windowPeak = (arr, t0, t1) => {
    const a = Math.round(t0 * sr);
    const b = Math.round(t1 * sr);
    let pk = 0;
    for (let i = a; i < b && i < arr.length; i++) pk = Math.max(pk, Math.abs(arr[i]));
    return pk;
  };

  // Immediately after send opens (0.30..0.42 s), cold idleSleep is silent while warmSleep matches reference!
  const coldPk = windowPeak(coldSleep.outputs[0], 0.3, 0.42);
  const warmPk = windowPeak(warmSleep.outputs[0], 0.3, 0.42);
  const refPk = windowPeak(reference.outputs[0], 0.3, 0.42);

  assert.ok(coldPk < 1e-5, `expected cold idleSleep reverseDelay to sleep empty, got ${coldPk}`);
  assert.ok(warmPk > 0.2, `expected keepHistoryWarm reverseDelay to sound immediately, got ${warmPk}`);
  assert.ok(
    Math.abs(warmPk - refPk) < 1e-4,
    `expected keepHistoryWarm (${warmPk}) to match idleSleep=false reference (${refPk})`,
  );

  // Also verify stutter with keepHistoryWarm catches live history behind a muted send.
  const makeStutterSend = (keepHistoryWarm) => {
    const dev = createEffect({ id: 'stut-send', name: 'Stutter Send', idleSleep: true });
    const st = dev.add('st', stutter, {
      ...(keepHistoryWarm ? { config: { keepHistoryWarm: true } } : {}),
      lengthBeats: 0.25,
      gate: 0,
      tempoBpm: 120,
      mix: 1.0,
      holdMode: 'SubdivideLatched',
    });
    const sendGain = dev.add('sendGain', gain, { level: 0.0 });
    dev.connect(dev.inputs.audio, st);
    dev.connect(st, sendGain);
    dev.connect(sendGain, dev.outputs.audio);
    dev.expose({
      gate: st.parameters.gate,
      sendLevel: sendGain.parameters.level,
    });
    return dev;
  };

  const warmStut = await renderDevice(makeStutterSend(true), {
    sampleRate: sr,
    seconds: 0.5,
    input: [burst, burst],
    automation: [
      { time: 0.28, control: 'gate', value: 1 },
      { time: 0.28, control: 'sendLevel', value: 1.0 },
    ],
  });
  const stutPk = windowPeak(warmStut.outputs[0], 0.3, 0.44);
  assert.ok(stutPk > 0.2, `expected keepHistoryWarm stutter catch to sound, got ${stutPk}`);
});

test('RIVET-34 lint: flags look-back FX behind zero-level send under idleSleep and clears with keepHistoryWarm', () => {
  const build = (keepHistoryWarm) => {
    const dev = createEffect({ id: 'lint-warm', name: 'Lint Warm', idleSleep: true });
    const rd = dev.add('rd', reverseDelay, {
      ...(keepHistoryWarm ? { config: { keepHistoryWarm: true } } : {}),
      mix: 1.0,
    });
    const send = dev.add('send', gain, { level: 0.0 });
    const mix = dev.add('mix', sum2);
    dev.connect(dev.inputs.audio, rd);
    dev.connect(rd, send);
    dev.connect(dev.inputs.audio, mix.inputs.a);
    dev.connect(send, mix.inputs.b);
    dev.connect(mix, dev.outputs.audio);
    return lowerDevice(dev).project;
  };

  const coldDiags = lintDevice(build(false)).diagnostics;
  assert.ok(
    coldDiags.some((d) => d.code === 'dsp.lookback-fx-gated-idle-sleep'),
    `expected dsp.lookback-fx-gated-idle-sleep warning, got ${JSON.stringify(coldDiags)}`,
  );

  const warmDiags = lintDevice(build(true)).diagnostics;
  assert.equal(
    warmDiags.filter((d) => d.code === 'dsp.lookback-fx-gated-idle-sleep').length,
    0,
    `expected no warning once keepHistoryWarm: true is set, got ${JSON.stringify(warmDiags)}`,
  );
});
