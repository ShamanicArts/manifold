import test from 'node:test';
import assert from 'node:assert/strict';
import {
  FX_CMD,
  comb,
  createEffect,
  phaser,
  reverseDelay,
} from '../../packages/manifold/index.js';
import { renderDevice } from '../../packages/manifold/headless.js';

function makeBurstInput(sampleRate, totalSec, burstSec, freqHz = 330) {
  const n = Math.round(sampleRate * totalSec);
  const burstN = Math.round(sampleRate * burstSec);
  const buf = new Float32Array(n);
  for (let i = 0; i < burstN; i++) {
    buf[i] = 0.75 * Math.sin((2 * Math.PI * freqHz * i) / sampleRate);
  }
  return buf;
}

test('RIVET-31: FX_CMD.CLEAR_TAIL flushes comb and phaser resonant tails in live WASM', async () => {
  const sr = 48000;
  const burst = makeBurstInput(sr, 0.35, 0.04, 440);

  // 1) Comb with high feedback (0.95)
  const combDev = createEffect({ id: 'comb-flush', name: 'Comb Flush' });
  const cb = combDev.add('cb', comb, { delayMs: 18, gain: 1, feedforward: 0, feedback: 0.95 });
  combDev.connect(combDev.inputs.audio, cb);
  combDev.connect(cb, combDev.outputs.audio);

  const combFlushed = await renderDevice(combDev, {
    sampleRate: sr,
    seconds: 0.35,
    input: [burst, burst],
    commands: [{ time: 0.15, node: 'cb', opcode: FX_CMD.CLEAR_TAIL }],
  });
  const [cL, cR] = combFlushed.outputs;
  const preFrame = Math.round(0.14 * sr);
  const postFrame = Math.round(0.16 * sr);
  let prePeak = 0;
  for (let i = preFrame - 1024; i < preFrame; i++) {
    prePeak = Math.max(prePeak, Math.abs(cL[i]), Math.abs(cR[i]));
  }
  let postPeak = 0;
  for (let i = postFrame; i < cL.length; i++) {
    postPeak = Math.max(postPeak, Math.abs(cL[i]), Math.abs(cR[i]));
  }
  assert.ok(prePeak > 0.05, `expected live comb tail before flush, got ${prePeak}`);
  assert.ok(postPeak < 1e-5, `expected comb tail flushed to silence, got ${postPeak}`);

  // 2) 12-stage resonant Phaser (feedback 0.94)
  const phDev = createEffect({ id: 'phaser-flush', name: 'Phaser Flush' });
  const ph = phDev.add('ph', phaser, {
    rateHz: 0.5,
    depth: 1,
    stages: '12 stages',
    feedback: 0.94,
    spreadDegrees: 90,
  });
  phDev.connect(phDev.inputs.audio, ph);
  phDev.connect(ph, phDev.outputs.audio);

  const phBurst = makeBurstInput(sr, 0.25, 0.02, 640);
  const phFlushed = await renderDevice(phDev, {
    sampleRate: sr,
    seconds: 0.25,
    input: [phBurst, phBurst],
    commands: [{ time: 0.04, node: 'ph', opcode: FX_CMD.CLEAR_TAIL }],
  });
  const [pL, pR] = phFlushed.outputs;
  const phPost = Math.round(0.05 * sr);
  let phPostPeak = 0;
  for (let i = phPost; i < pL.length; i++) {
    phPostPeak = Math.max(phPostPeak, Math.abs(pL[i]), Math.abs(pR[i]));
  }
  assert.ok(phPostPeak < 1e-5, `expected phaser tail flushed to silence, got ${phPostPeak}`);
});

test('RIVET-32: renderDevice({ transport/tempoBpm }) and phaser tempoBpm drive phaser tempoSync in WASM', async () => {
  const sr = 48000;
  const tone = makeBurstInput(sr, 0.4, 0.4, 520);

  const makePhaser = (opts) => {
    const dev = createEffect({ id: 'ph-sync', name: 'Phaser Sync' });
    const ph = dev.add('ph', phaser, {
      rateHz: 0.1,
      depth: 1,
      stages: '12 stages',
      feedback: 0.75,
      spreadDegrees: 90,
      ...opts,
    });
    dev.connect(dev.inputs.audio, ph);
    dev.connect(ph, dev.outputs.audio);
    return dev;
  };

  const free = await renderDevice(makePhaser({ tempoSync: 'Free' }), {
    sampleRate: sr,
    seconds: 0.4,
    input: [tone, tone],
  });

  // 1) Host transport passed into renderDevice() drives phaser Sync (1/8 @ 174 BPM -> 5.8 Hz vs 0.1 Hz Free).
  const viaHostTransport = await renderDevice(
    makePhaser({ tempoSync: 'Sync', division: '1/8' }),
    {
      sampleRate: sr,
      seconds: 0.4,
      input: [tone, tone],
      transport: { playing: true, tempoBpm: 174 },
    },
  );

  // 2) Offline tempoBpm fallback param drives phaser Sync even without host transport.
  const viaParamFallback = await renderDevice(
    makePhaser({ tempoSync: 'Sync', division: '1/8', tempoBpm: 174 }),
    {
      sampleRate: sr,
      seconds: 0.4,
      input: [tone, tone],
    },
  );

  const maxDiff = (a, b) => {
    let m = 0;
    for (let i = 0; i < a.length; i++) m = Math.max(m, Math.abs(a[i] - b[i]));
    return m;
  };

  const diffTransport = maxDiff(free.outputs[0], viaHostTransport.outputs[0]);
  const diffFallback = maxDiff(free.outputs[0], viaParamFallback.outputs[0]);
  const diffTransportVsFallback = maxDiff(
    viaHostTransport.outputs[0],
    viaParamFallback.outputs[0],
  );

  assert.ok(
    diffTransport > 0.05,
    `expected renderDevice({ transport }) to drive phaser tempoSync vs Free, got diff ${diffTransport}`,
  );
  assert.ok(
    diffFallback > 0.05,
    `expected phaser tempoBpm fallback to drive tempoSync vs Free, got diff ${diffFallback}`,
  );
  assert.ok(
    diffTransportVsFallback < 1e-5,
    `expected host transport 174 BPM and param tempoBpm 174 to match, got diff ${diffTransportVsFallback}`,
  );
});

test('RIVET-33: reverseDelay stereoSpread widens mono input while default 0 stays bit-exact dual-mono', async () => {
  const sr = 48000;
  const monoIn = makeBurstInput(sr, 0.55, 0.25, 220);

  const makeRev = (stereoSpread) => {
    const dev = createEffect({ id: 'rev-spread', name: 'Reverse Spread' });
    const rd = dev.add('rd', reverseDelay, {
      timeMs: 200,
      windowMs: 120,
      feedback: 0.3,
      mix: 1.0,
      ...(stereoSpread === undefined ? {} : { stereoSpread }),
    });
    dev.connect(dev.inputs.audio, rd);
    dev.connect(rd, dev.outputs.audio);
    return dev;
  };

  const dualMono = await renderDevice(makeRev(undefined), {
    sampleRate: sr,
    seconds: 0.55,
    input: [monoIn, monoIn],
  });
  let maxDualSide = 0;
  for (let i = 0; i < dualMono.outputs[0].length; i++) {
    maxDualSide = Math.max(maxDualSide, Math.abs(dualMono.outputs[0][i] - dualMono.outputs[1][i]));
  }
  assert.equal(maxDualSide, 0, `default stereoSpread=0 must stay bit-exact dual-mono, got ${maxDualSide}`);

  const wide = await renderDevice(makeRev(0.8), {
    sampleRate: sr,
    seconds: 0.55,
    input: [monoIn, monoIn],
  });
  let maxWideSide = 0;
  for (let i = 0; i < wide.outputs[0].length; i++) {
    maxWideSide = Math.max(maxWideSide, Math.abs(wide.outputs[0][i] - wide.outputs[1][i]));
  }
  assert.ok(
    maxWideSide > 0.05,
    `expected stereoSpread=0.8 to widen mono reverseDelay, got maxSide ${maxWideSide}`,
  );
});
