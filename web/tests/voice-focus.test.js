import { test } from 'node:test';
import assert from 'node:assert/strict';
import {
  createInstrument,
  analogFilter,
  adsr,
  gain,
  wavetableOsc,
} from '../../packages/manifold/index.js';
import { BrowserDeviceHost } from '../../packages/manifold/device-browser.js';
import { withIframeAudioWorklet } from './support/iframe-worklet.js';

function twoVoices() {
  const synth = createInstrument({ id: 'voice-focus', name: 'Voice Focus' });
  const voices = synth.poly('voices', 2, (v) => {
    const osc = v.add('osc', wavetableOsc, { level: 0.4 });
    const env = v.add('env', adsr, { attack: 0.002, release: 0.02 });
    const filter = v.add('filter', analogFilter, { cutoffHz: 500, resonance: 0.1, mix: 1 });
    const vca = v.add('amp', gain, { level: 0 });
    v.connect(v.inputs.pitch, osc.inputs.freqHz);
    v.connect(v.inputs.gate, env.inputs.gate);
    v.connect(env.outputs.level, vca.inputs.level);
    v.chain(osc, filter, vca, v.outputs.audio);
    v.control('cutoff', filter.parameters.cutoffHz);
    v.modSource('hit', v.inputs.velocity, { reduction: 'newest' });
  });
  const master = synth.add('master', gain, { level: 0.3 });
  synth.connect(synth.inputs.midi, voices.inputs.midi);
  synth.chain(voices, master, synth.outputs.audio);
  synth.control('cutoff', voices.controls.cutoff);
  synth.modRoute('voices/hit', 'cutoff', { amount: 0.3 });
  synth.modRoute('voices/hit', master.parameters.level, { amount: 0.1 });
  return synth;
}

test('an allocator snapshot follows steals, retired notes and the newest voice without changing legacy lookups', async () => {
  await withIframeAudioWorklet(async ({ ctx, renderBlocks }) => {
    const host = new BrowserDeviceHost(ctx, { execution: 'worklet' });
    try {
      await host.prepare(twoVoices());
      async function event(type, note, velocity) {
        await host.sendMidi('midi', { type, note, velocity });
        renderBlocks(4);
        return host.exportVoiceTelemetry('voices/allocator');
      }
      const one = await event('noteOn', 60, 30);
      assert.ok(one);
      const selected = one.focus();
      assert.equal(selected.note, 60);
      assert.equal(selected.noteId, null);
      assert.equal(one.targetRange('cutoff').count, 1);
      const pair = await event('noteOn', 64, 100);
      assert.equal(pair.focus().note, 64);
      assert.equal(pair.focus(selected).note, 60);
      const range = pair.targetRange('cutoff');
      assert.equal(range.count, 2);
      assert.deepEqual(range.min, pair.targetEffective('cutoff', selected));
      assert.deepEqual(range.max, pair.targetEffective('/cutoff'));
      assert.ok(range.max[0] > range.min[0]);
      assert.equal(pair.focus({ note: 60, channel: 0 }).index, 0);
      assert.equal(pair.focus({ noteId: 0 }), null);
      const legacy = await host.exportModTelemetry();
      assert.deepEqual(legacy.targetEffective('cutoff'), range.min);
      const stolen = await event('noteOn', 67, 10);
      assert.equal(stolen.focus().index, 0);
      assert.equal(stolen.focus(selected), null);
      assert.equal(stolen.targetEffective('cutoff', selected), null);
      assert.equal(stolen.focus().note, 67);
      const newest = await host.exportModTelemetry();
      assert.ok(Math.abs(newest.sourceValue('voices/hit') - 10 / 127) < 1e-5);
      const remaining = await event('noteOff', 67, 0);
      assert.equal(remaining.focus().note, 64);
      const released = await event('noteOff', 64, 0);
      assert.equal(released.focus(), null);
      assert.deepEqual(released.targetVoices('cutoff'), []);
      assert.equal(released.targetRange('cutoff'), null);
      assert.equal((await host.exportModTelemetry()).sourceValue('voices/hit'), 0);
    } finally {
      await host.close();
    }
  });
});

test('pedal state and stale focus survive repeated pitches and release ordering', async () => {
  await withIframeAudioWorklet(async ({ ctx, renderBlocks }) => {
    const host = new BrowserDeviceHost(ctx, { execution: 'worklet' });
    try {
      await host.prepare(twoVoices());
      async function send(event) {
        await host.sendMidi('midi', event);
        renderBlocks(3);
        return host.exportVoiceTelemetry('voices/allocator');
      }
      const first = await send({ type: 'noteOn', note: 67, channel: 1, velocity: 96 });
      const pinned = first.focus();
      await send({ type: 'controlChange', channel: 1, controller: 64, value: 127 });
      const held = await send({ type: 'noteOff', note: 67, channel: 1 });
      assert.equal(held.focus(pinned).sustained, true);
      const next = await send({ type: 'noteOn', note: 67, channel: 2, velocity: 64 });
      assert.equal(next.focus({ note: 67 }).channel, 2);
      assert.equal(next.focus({ note: 67, channel: 1 }).generation, pinned.generation);
      const retired = await send({ type: 'controlChange', channel: 1, controller: 64, value: 0 });
      assert.equal(retired.focus(pinned), null);
      assert.equal(retired.focus().channel, 2);
      assert.equal(first.focus(pinned).sustained, false);
      assert.equal(retired.targetRange('cutoff').count, 1);
    } finally {
      await host.close();
    }
  });
});
