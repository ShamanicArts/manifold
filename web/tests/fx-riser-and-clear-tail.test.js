import test from 'node:test';
import assert from 'node:assert/strict';

import {
  createEffect,
  reverb,
  shimmer,
  fdnTank,
  stutter,
  reverseDelay,
  stereoDelay,
  controlValue,
  FX_CMD,
  CMD_CLEAR_TAIL,
} from '../../packages/manifold/index.js';
import { renderDevice } from '../../packages/manifold/headless.js';

assert.equal(FX_CMD.CLEAR_TAIL, 1);
assert.equal(CMD_CLEAR_TAIL, 1);

function makeToneBurst(sampleRate, totalSeconds, burstSeconds, freqHz = 330, amp = 0.6) {
  const total = Math.round(sampleRate * totalSeconds);
  const burst = Math.round(sampleRate * burstSeconds);
  const left = new Float32Array(total);
  const right = new Float32Array(total);
  for (let i = 0; i < burst; i += 1) {
    const s = amp * Math.sin((2 * Math.PI * freqHz * i) / sampleRate);
    left[i] = s;
    right[i] = s;
  }
  return [left, right];
}

function windowPeak(res, startSec, endSec, sampleRate) {
  const [left, right] = res.outputs;
  const a = Math.max(0, Math.floor(startSec * sampleRate));
  const b = Math.min(left.length, Math.floor(endSec * sampleRate));
  let peak = 0;
  for (let i = a; i < b; i += 1) {
    const m = Math.max(Math.abs(left[i]), Math.abs(right[i]));
    if (m > peak) peak = m;
  }
  return peak;
}

function countZeroCrossings(samples, start, end) {
  let count = 0;
  for (let i = Math.max(1, start); i < Math.min(samples.length, end); i += 1) {
    if (samples[i - 1] <= 0 && samples[i] > 0) count += 1;
  }
  return count;
}

test('CMD_CLEAR_TAIL flushes reverb, shimmer, fdnTank (parallel aux), and stereoDelay in live Wasm within 10 ms', async () => {
  const sampleRate = 48_000;
  const input = makeToneBurst(sampleRate, 0.8, 0.15, 330, 0.65);

  const cases = [
    {
      name: 'reverb',
      build: () => {
        const fx = createEffect({ id: 'clear-reverb', name: 'ClearReverb' });
        const rv = fx.add('rv', reverb, { roomSize: 0.95, damping: 0.15, wet: 1.0, dry: 0.0, freeze: 0 });
        fx.connect(fx.inputs.audio, rv.inputs.audio);
        fx.connect(rv.outputs.out, fx.outputs.audio);
        return { fx, nodeName: 'rv' };
      },
    },
    {
      name: 'shimmer',
      build: () => {
        const fx = createEffect({ id: 'clear-shimmer', name: 'ClearShimmer' });
        const sh = fx.add('sh', shimmer, { size: 0.75, pitchSemitones: 12, feedback: 0.96, mix: 1.0, freeze: 0 });
        fx.connect(fx.inputs.audio, sh.inputs.audio);
        fx.connect(sh.outputs.out, fx.outputs.audio);
        return { fx, nodeName: 'sh' };
      },
    },
    {
      name: 'fdnTank-parallel-aux',
      build: () => {
        const fx = createEffect({ id: 'clear-fdn', name: 'ClearFdn' });
        const tank = fx.add('tank', fdnTank, { decaySec: 12.0, mix: 1.0, freeze: 0 });
        fx.connect(fx.inputs.audio, tank.inputs.audio);
        fx.connect(tank.outputs.out, fx.outputs.audio);
        return { fx, nodeName: 'tank' };
      },
    },
    {
      name: 'stereoDelay',
      build: () => {
        const fx = createEffect({ id: 'clear-delay', name: 'ClearDelay' });
        const dl = fx.add('dl', stereoDelay, { leftTimeMs: 80, rightTimeMs: 110, feedback: 0.92, mix: 1.0 });
        fx.connect(fx.inputs.audio, dl.inputs.audio);
        fx.connect(dl.outputs.out, fx.outputs.audio);
        return { fx, nodeName: 'dl' };
      },
    },
  ];

  for (const c of cases) {
    const { fx, nodeName } = c.build();
    const res = await renderDevice(fx, {
      sampleRate,
      seconds: 0.8,
      input,
      commands: [{ time: 0.35, node: nodeName, opcode: CMD_CLEAR_TAIL, args: [] }],
    });
    assert.equal(res.stats.nanCount, 0, `${c.name}: no NaNs`);
    const before = windowPeak(res, 0.2, 0.34, sampleRate);
    const after = windowPeak(res, 0.36, 0.78, sampleRate);
    assert.ok(before > 0.03, `${c.name}: expected live tail before CMD_CLEAR_TAIL, got ${before}`);
    assert.ok(
      after < 1e-5,
      `${c.name}: expected exact silence within 10 ms after CMD_CLEAR_TAIL, got ${after}`,
    );
  }
});

test('reverb and shimmer freeze sustain indefinitely and still flush on CMD_CLEAR_TAIL', async () => {
  const sampleRate = 48_000;
  const input = makeToneBurst(sampleRate, 1.0, 0.12, 440, 0.6);

  for (const [label, factory, baseOpts] of [
    ['reverb', reverb, { roomSize: 0.8, damping: 0.3, wet: 1.0, dry: 0.0, freeze: 0 }],
    ['shimmer', shimmer, { size: 0.6, feedback: 0.85, mix: 1.0, freeze: 0 }],
  ]) {
    const fx = createEffect({ id: `freeze-${label}`, name: `Freeze${label}` });
    const node = fx.add('unit', factory, baseOpts);
    fx.connect(fx.inputs.audio, node.inputs.audio);
    fx.connect(node.outputs.out, fx.outputs.audio);
    fx.control('freeze', node.parameters.freeze, {
      default: 0,
      min: 0,
      max: 1,
    });

    const res = await renderDevice(fx, {
      sampleRate,
      seconds: 1.0,
      input,
      automation: [{ time: 0.1, control: 'freeze', value: 1 }],
      commands: [{ time: 0.6, node: 'unit', opcode: CMD_CLEAR_TAIL, args: [] }],
    });
    const held = windowPeak(res, 0.45, 0.58, sampleRate);
    const afterClear = windowPeak(res, 0.62, 0.98, sampleRate);
    assert.ok(held > 0.02, `${label}: freeze must hold tail through 0.58s, got ${held}`);
    assert.ok(
      afterClear < 1e-5,
      `${label}: CMD_CLEAR_TAIL must flush frozen tank, got ${afterClear}`,
    );
  }
});

test('stutter supports 1/256 audio-rate floor + cumulative upward pitchRampSemitones, and reverseDelay tempoSync works in Wasm', async () => {
  const sampleRate = 48_000;
  const totalSec = 0.7;
  const total = Math.round(sampleRate * totalSec);
  const left = new Float32Array(total);
  const right = new Float32Array(total);
  for (let i = 0; i < total; i += 1) {
    const s = i < 9600 ? 0.6 * Math.sin((2 * Math.PI * 220 * i) / sampleRate) : 0;
    left[i] = s;
    right[i] = s;
  }

  const fx = createEffect({ id: 'stutter-riser', name: 'StutterRiser' });
  const gateCv = fx.add('gateCv', controlValue, { value: 0 });
  const st = fx.add('st', stutter, {
    lengthBeats: 0.125,
    gate: 1.0,
    filterDecay: 0.0,
    pitchDecay: 0.0,
    probability: 1.0,
    pattern: 255,
    tempoBpm: 131,
    mix: 1.0,
    triggerMode: 2,
    holdMode: 1,
    pitchRampSemitones: 2.0,
  });
  fx.connect(fx.inputs.audio, st.inputs.audio);
  fx.connect(gateCv.outputs.out, st.inputs.gate);
  fx.connect(st.outputs.out, fx.outputs.audio);
  fx.control('hold', gateCv.parameters.value, { default: 0, min: 0, max: 1 });
  fx.control('len', st.parameters.lengthBeats, { default: 0.125, min: 0.015625, max: 8.0 });

  const res = await renderDevice(fx, {
    sampleRate,
    seconds: totalSec,
    input: [left, right],
    automation: [
      { time: 0.18, control: 'hold', value: 1 },
      { time: 0.55, control: 'len', value: 0.015625 },
    ],
  });
  const earlyZc = countZeroCrossings(
    res.outputs[0],
    Math.round(0.2 * sampleRate),
    Math.round(0.25 * sampleRate),
  );
  const lateZc = countZeroCrossings(
    res.outputs[0],
    Math.round(0.42 * sampleRate),
    Math.round(0.47 * sampleRate),
  );
  assert.ok(
    lateZc > earlyZc + 4,
    `stutter pitchRampSemitones must ramp upward across repeats: earlyZc=${earlyZc}, lateZc=${lateZc}`,
  );
  const buzzPeak = windowPeak(res, 0.57, 0.68, sampleRate);
  assert.ok(
    buzzPeak > 0.1,
    `stutter 1/256 beat audio-rate floor must output audio: peak=${buzzPeak}`,
  );

  // ReverseDelay tempoSync + CMD_CLEAR_TAIL
  const rfx = createEffect({ id: 'rev-sync', name: 'RevSync' });
  const rev = rfx.add('rev', reverseDelay, {
    timeMs: 1200,
    windowMs: 80,
    feedback: 0.85,
    mix: 1.0,
    tempoSync: 1,
    division: 2, // 1/8 note @ 150 BPM = 200 ms
    tempoBpm: 150,
  });
  rfx.connect(rfx.inputs.audio, rev.inputs.audio);
  rfx.connect(rev.outputs.out, rfx.outputs.audio);
  const rRes = await renderDevice(rfx, {
    sampleRate,
    seconds: 0.8,
    tempoBpm: 150,
    input: makeToneBurst(sampleRate, 0.8, 0.12, 330, 0.65),
    commands: [{ time: 0.45, node: 'rev', opcode: CMD_CLEAR_TAIL, args: [] }],
  });
  const rBefore = windowPeak(rRes, 0.25, 0.44, sampleRate);
  const rAfter = windowPeak(rRes, 0.46, 0.78, sampleRate);
  assert.ok(rBefore > 0.05, `tempo-synced reverseDelay should sound around 200 ms, got ${rBefore}`);
  assert.ok(rAfter < 1e-5, `CMD_CLEAR_TAIL must flush reverseDelay, got ${rAfter}`);
});

test('RIVET-22: stutter SubdivideLatched expands from 1/32 to 1/8 without stale bleed in Wasm', async () => {
  const sampleRate = 48_000; // 120 BPM => 1 beat = 24,000 samples (0.5 s)
  const totalSec = 1.2;
  const total = Math.round(sampleRate * totalSec);
  const left = new Float32Array(total);
  const right = new Float32Array(total);
  // 0.0..0.4s: negative -0.8 stale history; 0.4..0.5s: +0.6 latched slice; 0.5..1.2s: -0.5 live input.
  for (let i = 0; i < total; i += 1) {
    const t = i / sampleRate;
    const s = t < 0.4 ? -0.8 : t < 0.5 ? 0.6 : -0.5;
    left[i] = s;
    right[i] = s;
  }

  const fx = createEffect({ id: 'stutter-expand', name: 'StutterExpand' });
  const gateCv = fx.add('gateCv', controlValue, { value: 0 });
  const st = fx.add('st', stutter, {
    lengthBeats: 0.125, // 1/32 beat = 62.5 ms (3,000 samples)
    gate: 1.0,
    filterDecay: 0.0,
    pitchDecay: 0.0,
    probability: 1.0,
    pattern: 255,
    tempoBpm: 120,
    mix: 1.0,
    triggerMode: 2,
    holdMode: 1,
  });
  fx.connect(fx.inputs.audio, st.inputs.audio);
  fx.connect(gateCv.outputs.out, st.inputs.gate);
  fx.connect(st.outputs.out, fx.outputs.audio);
  fx.control('hold', gateCv.parameters.value, { default: 0, min: 0, max: 1 });
  fx.control('len', st.parameters.lengthBeats, { default: 0.125, min: 0.015625, max: 8.0 });

  const res = await renderDevice(fx, {
    sampleRate,
    seconds: totalSec,
    input: [left, right],
    automation: [
      { time: 0.5, control: 'hold', value: 1 },
      { time: 0.57, control: 'len', value: 0.5 }, // expand 1/32 -> 1/8 beat (250 ms)
    ],
  });

  // After expansion at 0.57s, must never bleed negative stale/live audio, and must repeat +0.6 cleanly.
  let minAfter = Infinity;
  let maxAfter = -Infinity;
  for (let i = Math.round(0.6 * sampleRate); i < total; i += 1) {
    const v = res.outputs[0][i];
    if (v < minAfter) minAfter = v;
    if (v > maxAfter) maxAfter = v;
  }
  assert.ok(minAfter >= -0.02, `expanded stutter leaked negative stale/live audio: min=${minAfter}`);
  assert.ok(maxAfter > 0.45, `expanded stutter must keep repeating frozen +0.6 grain: max=${maxAfter}`);
  // And the silent gap between expanded 250 ms repeats (at least one 50 ms window) must be quiet!
  let quietWindows = 0;
  for (let t = 0.62; t < 1.1; t += 0.05) {
    if (windowPeak(res, t, t + 0.04, sampleRate) < 0.05) quietWindows += 1;
  }
  assert.ok(quietWindows >= 2, `expected expanded silent gaps between 1/8 repeats, got ${quietWindows}`);
});
