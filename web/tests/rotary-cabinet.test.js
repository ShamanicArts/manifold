import { describe, it } from 'node:test';
import assert from 'node:assert/strict';
import { createEffect, createRotaryCabinetEngine } from '../../packages/manifold/index.js';
import { renderDevice } from '../../packages/manifold/headless.js';

function tone(rate, seconds, frequency = 1000) {
  return Float32Array.from(
    { length: rate * seconds },
    (_, i) => 0.35 * Math.sin((2 * Math.PI * frequency * i) / rate),
  );
}

function bin(samples, rate, hz) {
  let real = 0,
    imag = 0;
  for (let i = samples.length - rate; i < samples.length; i++) {
    const t = (2 * Math.PI * hz * i) / rate;
    real += samples[i] * Math.cos(t);
    imag -= samples[i] * Math.sin(t);
  }
  return { level: (2 * Math.hypot(real, imag)) / rate, phase: Math.atan2(imag, real) };
}

function delta(a, b, from = 0, to = a.length) {
  let max = 0;
  for (let i = from; i < to; i++) max = Math.max(max, Math.abs(a[i] - b[i]));
  return max;
}

describe('rotary cabinet', () => {
  it('keeps each nested motor and each microphone route in its own namespace', () => {
    const parent = createEffect({ id: 'pair', name: 'Pair' });
    const definition = createRotaryCabinetEngine();
    const a = parent.add('upper', definition),
      b = parent.add('lower', definition);
    parent.chain(parent.inputs.audio, a, b, parent.outputs.audio);
    assert.deepEqual(Object.keys(a.controls).sort(), ['drum', 'horn', 'speed']);
    assert.equal(parent.validate().valid, true);
    const { sources, routes } = JSON.parse(parent.toProjectJson()).modulation;
    assert.equal(sources.length, 8);
    assert.equal(routes.length, 12);
    for (const r of routes) {
      assert.equal(r.srcKey, sources[r.srcSlot].key);
      assert.ok(r.dstPath.startsWith('/' + r.srcKey.split('/')[0] + '/'));
    }
  });

  it('rejects impossible paths, invalid motor rates and out-of-range settings', () => {
    for (const settings of [
      { speed: NaN },
      { crossoverHz: 0 },
      { horn: { slowHz: 5, fastHz: 3 } },
      { drum: { fastHz: 21 } },
      { drum: { radiusM: -1 } },
      { horn: { distanceM: 0.2 } },
      { horn: { distanceM: 3.95 } },
      { drum: { riseSamples: 0 } },
      { horn: { fallSamples: Infinity } },
      { drum: { level: 2 } },
      { horn: { directivity: 1 } },
    ])
      assert.throws(() => createRotaryCabinetEngine(settings), RangeError);
  });

  for (const [band, hz] of [
    ['horn', 7],
    ['drum', 5],
  ]) {
    it(
      'places opposed motion sidebands at the ' + band + ' rate, independent of inert subdivisions',
      async () => {
        const sampleRate = 48000,
          seconds = 1.5;
        const signal = tone(sampleRate, seconds);
        const options = {
          speed: 1,
          [band]: { directivity: 0, riseSamples: 1 },
          [band === 'horn' ? 'drum' : 'horn']: { level: 0 },
        };
        const cabinet = createRotaryCabinetEngine(options);
        const render = (device, automation = []) =>
          renderDevice(device, { sampleRate, seconds, input: [signal, signal], automation });
        const normal = await render(cabinet);
        const subdivided = await render(
          cabinet,
          Array.from({ length: Math.floor(signal.length / 17) }, (_, i) => ({
            time: (i * 17) / sampleRate,
            control: 'speed',
            value: 1,
          })),
        );
        const stationary = await render(
          createRotaryCabinetEngine({ ...options, [band]: { ...options[band], radiusM: 0 } }),
        );
        const [left, right] = normal.outputs;
        for (const f of [1000 - hz, 1000 + hz]) {
          const a = bin(left, sampleRate, f),
            b = bin(right, sampleRate, f);
          assert.ok(a.level > 0.004 && b.level > 0.004, JSON.stringify({ a, b }));
          assert.ok(Math.cos(a.phase - b.phase) < -0.99);
          assert.ok(bin(stationary.outputs[0], sampleRate, f).level < 1e-5);
        }
        for (let ch = 0; ch < 2; ch++) {
          assert.ok(delta(normal.outputs[ch], subdivided.outputs[ch], sampleRate / 2) < 1e-5);
        }
      },
    );
  }

  it('changes a running cabinet only after its speed command and folds stereo to mono', async () => {
    const device = createRotaryCabinetEngine();
    for (const sampleRate of [44100, 96000]) {
      const seconds = 0.6,
        at = Math.floor(sampleRate * 0.13) + 7;
      const signal = tone(sampleRate, seconds, 400);
      const cfg = { sampleRate, seconds, input: [signal, signal] };
      const steady = await renderDevice(device, cfg);
      const step = await renderDevice(device, {
        ...cfg,
        automation: [{ time: at / sampleRate, control: 'speed', value: 1 }],
      });
      assert.ok(delta(steady.outputs[0], step.outputs[0], 0, at) < 1e-5);
      assert.ok(delta(steady.outputs[0], step.outputs[0], at) > 0.01);
      const opposed = await renderDevice(device, {
        ...cfg,
        input: [signal, signal.map((x) => -x)],
      });
      assert.ok(opposed.stats.peak < 1e-6, opposed.stats.peak);
    }
  });
});

// With no radial motion, the left/right difference divided by their sum
// cancels the input waveform, crossover, propagation delay and level.
it('recovers the independent horn and drum spin-up and braking curves from microphone gain', async () => {
  const sampleRate = 48000,
    seconds = 2.5;
  const signal = tone(sampleRate, seconds);
  const at = sampleRate / 4 + 13,
    brake = sampleRate * 1.5 + 23;
  for (const [band, slow, fast, rise, fall] of [
    ['horn', 0.7, 7, 7480, 11760],
    ['drum', 0.51, 5, 23680, 35840],
  ]) {
    const device = createRotaryCabinetEngine({
      [band]: { radiusM: 0, directivity: 0.25 },
      [band === 'drum' ? 'horn' : 'drum']: { level: 0 },
    });
    const {
      outputs: [l, r],
    } = await renderDevice(device, {
      input: [signal, signal],
      sampleRate,
      seconds,
      automation: [
        { time: at / sampleRate, control: 'speed', value: 1 },
        { time: brake / sampleRate, control: 'speed', value: 0 },
      ],
    });
    let phase = 0,
      speed = 0,
      error = 0,
      count = 0;
    for (let i = 0; i < signal.length; i++) {
      if (i >= at && Math.abs(l[i] + r[i]) > 0.025) {
        const measured = (3 * (l[i] - r[i])) / (l[i] + r[i]);
        error += (measured - Math.sin(phase)) ** 2;
        count++;
      }
      const target = i >= at && i < brake ? 1 : 0;
      speed += (target - speed) / (target > speed ? rise : fall);
      phase += (2 * Math.PI * (slow + (fast - slow) * speed)) / sampleRate;
    }
    // Compare to an ideal sample-rate trajectory, allowing control latching.
    assert.ok(count > sampleRate);
    assert.ok(Math.sqrt(error / count) < 0.05, band + ' ' + Math.sqrt(error / count));
  }
});
