import assert from 'node:assert/strict';
import test from 'node:test';
import { createInstrument, hammerBank } from '../../packages/manifold/index.js';
import { renderDevice } from '../../packages/manifold/headless.js';

const sampleRate = 48000;
const strike = { note: 48, velocity: 108, start: 0.01, duration: 0.18 };
const silent = { note: 60, velocity: 1, start: 0, duration: 0.98 };

async function play(notes, params = {}, automation = []) {
  const d = createInstrument({ id: 'hammer-test', name: 'Hammer test' });
  const b = d.add('bank', hammerBank, params);
  d.chain(d.inputs.midi, b, d.outputs.audio);
  d.control('pedal', b.parameters.pedal);
  const { outputs, stats } = await renderDevice(JSON.parse(d.toProjectJson()), {
    sampleRate,
    seconds: 1,
    notes,
    automation,
  });
  assert.equal(stats.infCount + stats.nanCount + stats.clippingSamples, 0);
  return outputs[0];
}

function rms(audio, from, to) {
  const x = audio.subarray(sampleRate * from, sampleRate * to);
  return Math.sqrt(x.reduce((a, v) => a + v * v, 0) / x.length);
}

test('silent key carries a transferred octave after the struck key stops', async () => {
  const held = await play([silent, strike]);
  const isolated = await play([silent, strike], { coupling: 0 });
  assert.ok((await play([silent])).every((x) => x === 0));
  assert.deepEqual(isolated, await play([strike]));
  assert.equal(rms(isolated, 0.8, 0.95), 0);
  assert.ok(rms(held, 0.8, 0.95) > 0.004);
});

test('pedal depth and repedalling control decay without triggering another attack', async () => {
  const opts = { coupling: 0 };
  const tail = (x) => rms(x, 0.44, 0.59);
  const closed = tail(await play([strike], opts));
  const half = tail(await play([strike], { ...opts, pedal: 0.5 }));
  const open = tail(await play([strike], { ...opts, pedal: 1 }));
  const catchTail = await play([strike], opts, [
    { time: 0.21, control: 'pedal', value: 1 },
    { time: 0.6, control: 'pedal', value: 0 },
  ]);
  assert.ok(closed < half && half < tail(catchTail) && tail(catchTail) < open);
  assert.ok(rms(catchTail, 0.89, 0.99) < 1e-5);
});

test('pedal lift after first release leaves an overlapping same-pitch key undamped', async () => {
  const repeat = { ...strike, velocity: 89, start: 0.15, duration: 0.47 };
  const raised = await play([strike, repeat], { pedal: 1, coupling: 0 }, [
    { time: 0.25, control: 'pedal', value: 0 },
  ]);
  assert.deepEqual(raised, await play([strike, repeat], { coupling: 0 }));
  assert.ok(rms(raised, 0.45, 0.59) > 0.01);
  assert.ok(rms(raised, 0.9, 0.99) < 1e-5);
});
