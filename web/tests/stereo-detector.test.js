import assert from 'node:assert/strict';
import test from 'node:test';
import {
  createEffect,
  constant,
  modulatedGain,
  stereoDetector,
  schmittTrigger,
  gainComputer,
} from '@shamanicarts/manifold';
import { renderDevice } from '@shamanicarts/manifold/headless';
import { WORKSPACE_TYPES } from '../../packages/manifold/graph.js';
import { startEffect } from '@shamanicarts/manifold/browser';
import { withIframeAudioWorklet } from './support/iframe-worklet.js';

function probe(port, params = {}, downstream) {
  const d = createEffect({ id: 'stereo-probe', name: 'Stereo probe' });
  const listen = d.add('detector', stereoDetector, { attackMs: 0, releaseMs: 0, ...params });
  d.connect(d.inputs.audio, listen.inputs.audio);
  const dc = d.add('dc', constant, { value: 0.5 });
  const gain = d.add('show', modulatedGain, { base: 0, depth: 1 });
  const level = listen.outputs[port];
  d.connect(downstream ? downstream(d, level) : level, gain.inputs.cv);
  d.chain(dc, gain, d.outputs.audio);
  return d;
}
async function trace(device, sampleRate, input) {
  const rendered = await renderDevice(device, {
    sampleRate,
    seconds: input[0].length / sampleRate,
    input,
  });
  assert.equal(rendered.stats.nanCount + rendered.stats.infCount, 0);
  return rendered.outputs[0];
}
const impulse = (n, i, x) => {
  const a = new Float32Array(n);
  a[i] = x;
  return a;
};
test('stereo detector measures both sides before smoothing and the saved patch preserves hold', async () => {
  assert.equal(WORKSPACE_TYPES['stereo-detector'].code, 196);
  const n = 4608;
  const input = [impulse(n, 127, 0.25), impulse(n, 128, -0.75)];
  for (const [port, first, second] of [
    ['left', 0.25, 0],
    ['right', 0, 0.75],
    ['linked', 0.25, 0.75],
  ]) {
    const out = await trace(probe(port), 48000, input);
    assert.equal(out[127], first / 2);
    assert.equal(out[128], second / 2);
    assert.equal(out[129], 0);
  }
  const device = probe('linked', { mode: 'Power', holdMs: 1 });
  const out = await trace(device, 48000, input);
  assert.deepEqual(await trace(JSON.parse(device.toProjectJson()), 48000, input), out);
  assert.ok(Math.abs(out[128] - 0.375 * Math.SQRT1_2) < 1e-6);
  assert.equal(out[128], out[176]);
  assert.equal(out[177], 0);
  await withIframeAudioWorklet(async ({ ctx, makeSource, renderBlocks }) => {
    const host = await startEffect(device, { input: makeSource(), output: ctx.destination });
    try {
      const { outL } = renderBlocks(n / 128, (left, right, i) => {
        left.set(input[0].subarray(i, i + 128));
        right.set(input[1].subarray(i, i + 128));
      });
      assert.deepEqual(outL, out);
    } finally {
      await host.close();
    }
  });
});

test('linked stereo power is polarity invariant and an explicit silent key leaves the programme alone', async () => {
  const n = 4096,
    tone = Float32Array.from({ length: n }, (_, i) => (i < 200 ? 0 : i % 2 ? 1 : -1));
  const comp = (d, level) => {
    const g = d.add('gainCurve', gainComputer, {
      mode: 'DownwardComp',
      thresholdDb: -12,
      kneeDb: 0,
      ratio: 4,
    });
    d.connect(level, g.inputs.level);
    return g.outputs.gain;
  };
  for (const rate of [32000, 44100, 48000, 96000]) {
    const device = probe('linked', { mode: 'Power' }, comp);
    const stereo = await trace(device, rate, [tone, tone.map((x) => -x)]);
    const mono = await trace(device, rate, [tone, tone]);
    assert.deepEqual(stereo, mono);
    assert.equal(stereo[199], 0.5);
    assert.ok(Math.abs(stereo[200] - 0.5 * 10 ** (-9 / 20)) < 1e-6);
  }
});

test('Schmitt edges at 4113 consecutive samples and the exact refractory boundary', async () => {
  const shutter = (output, blank) => (d, level) => {
    const trigger = d.add('trigger', schmittTrigger, {
      highThreshold: 0.75,
      lowThreshold: 0.25,
      refractoryMs: blank,
    });
    d.connect(level, trigger.inputs.cv);
    return trigger.outputs[output];
  };
  const n = 4113,
    input = Float32Array.from(
      { length: n },
      (_, i) => [0.75, 0.25, 0.5, 0.125, 1, 0, 0.6, 0][i % 8],
    );
  const expected = { gate: [], rise: [], fall: [] };
  let on = false;
  for (const x of input) {
    const prev = on;
    on = on ? x >= 0.25 : x >= 0.75;
    expected.gate.push(on ? 0.5 : 0);
    expected.rise.push(on && !prev ? 0.5 : 0);
    expected.fall.push(!on && prev ? 0.5 : 0);
  }
  for (const output of Object.keys(expected)) {
    const result = await trace(probe('linked', {}, shutter(output, 0)), 48000, [input, input]);
    assert.equal(result.length, n);
    for (let i = 0; i < n; i++) assert.equal(result[i], expected[output][i], output + ' ' + i);
  }
  for (const rate of [32000, 44100, 48000, 96000]) {
    const high = impulse(n, 127, 1),
      end = 127 + Math.round(rate * 0.005);
    high[end] = 1;
    high[end + 1] = 1;
    const result = await trace(probe('right', {}, shutter('rise', 5)), rate, [
      new Float32Array(n),
      high,
    ]);
    assert.deepEqual(
      Array.from(result.keys()).filter((i) => result[i] !== 0),
      [127, end + 1],
    );
  }
});
