import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import test from 'node:test';
import {
  constant,
  createInstrument,
  eventCounter,
  modulatedGain,
  stepSequencerV2,
} from '@shamanicarts/manifold';
import { renderDevice } from '@shamanicarts/manifold/headless';
import { resolveRequiredPackIds } from '../../packages/manifold/pack-manifest.js';
import { NODE_RESOURCE } from '../../packages/manifold/wasm-bridge.js';

// Send a known DC level through the CV-controlled gain. Every nonzero sample
// is a real rendered output at the original frame, including frame zero.
function instrument(output, ratchets = 1) {
  const d = createInstrument({ id: 'step-clock', name: 'Step clock' });
  const seq = d.add('seq', stepSequencerV2, {
    tempo: 120,
    division: '1/16',
    swing: 0.75,
  });
  seq.resource({
    kind: NODE_RESOURCE.OPAQUE_STATE,
    slot: 0,
    meta: [1],
    data: [72, 96, 0.95, 1, ratchets],
  });
  let cv = seq.outputs[output];
  if (output === 'wrap' || output === 'index') {
    const divider = d.add('divider', eventCounter, { length: 2, step: 1 });
    d.connect(seq.outputs.trigger, divider.inputs.clock);
    cv = divider.outputs[output];
  }
  const dc = d.add('dc', constant, { value: 0.5 });
  const gain = d.add('gain', modulatedGain, { base: 0, depth: 1 });
  d.connect(cv, gain.inputs.cv);
  d.chain(dc, gain, d.outputs.audio);
  return d;
}

async function readTrack(output, ratchets = 1) {
  const device = instrument(output, ratchets);
  const saved = JSON.parse(device.toProjectJson());
  assert.deepEqual(resolveRequiredPackIds(saved.signal), ['manifold-compose']);
  const settings = { seconds: 2, sampleRate: 48000, notes: [] };
  const live = await renderDevice(device, settings);
  const restored = await renderDevice(saved, settings);
  assert.equal(live.stats.nanCount, 0);
  assert.equal(restored.stats.nanCount, 0);
  assert.equal(live.outputs[0].length, 96_000);
  assert.deepEqual(live.outputs, restored.outputs);
  assert.ok(live.outputs[0].every((v) => v === 0 || v === 0.5));
  return live.outputs[0];
}

function offsets(track, edges = false) {
  const result = [];
  for (let i = 0; i < track.length; i++) {
    if (track[i] && (!edges || !track[i - 1])) result.push(i);
  }
  return result;
}

test('Step V2 and Event Counter retain retriggers, held gates and divider timing through JSON', async () => {
  const attacks = Array.from({ length: 16 }, (_, i) => i * 6000 + (i % 2) * 2025);
  assert.deepEqual(offsets(await readTrack('trigger')), attacks);
  assert.deepEqual(
    offsets(await readTrack('gate'), true),
    attacks.filter((_, i) => i === 0 || i % 2),
  );
  assert.deepEqual(
    offsets(await readTrack('wrap')),
    attacks.filter((_, i) => i % 2),
  );
  const held = await readTrack('index');
  for (let i = 0; i < held.length; i++) assert.equal(held[i], i % 12000 < 8025 ? 0.5 : 0);
  const repeated = offsets(await readTrack('trigger', 4));
  assert.equal(repeated.length, 64);
  assert.deepEqual(repeated.slice(0, 8), [0, 2007, 4013, 6019, 8025, 9019, 10013, 11007]);
});

// Exercise the published module under different hosts and clocks. Headless
// uses 128-frame calls, so the module ABI is needed for this partition sweep.
test('compose Wasm keeps the attack clock across rates, host clocks and block sizes', async () => {
  const url = new URL(
    '../../packages/manifold/runtime/packs/manifold-compose.wasm',
    import.meta.url,
  );
  const {
    instance: { exports: engine },
  } = await WebAssembly.instantiate(await readFile(url));
  const create = (name, sampleRate, block) => {
    const type = Buffer.from('manifold/' + name);
    const ptr = engine.manifold_node_buffer(type.length);
    new Uint8Array(engine.memory.buffer, ptr, type.length).set(type);
    const handle = engine.manifold_node_create(ptr, type.length, 0, 0, sampleRate, block);
    assert.ok(handle);
    return handle;
  };
  const floats = (ptr, n) => new Float32Array(engine.memory.buffer, ptr, n);

  function render(sampleRate, block, ratchets, host) {
    const counter = create('event-counter', sampleRate, block);
    const step = create('step-sequencer-v2', sampleRate, block);
    floats(engine.manifold_node_resource_buffer(5), 5).set([72, 103, 0.95, 1, ratchets]);
    assert.equal(engine.manifold_node_apply_command(step, 1, 5), 1);
    assert.equal(engine.manifold_node_set_parameter(step, 5, 0.75), 1);
    assert.equal(engine.manifold_node_set_parameter(counter, 0, 2), 1);
    const triggerPtr = engine.manifold_node_output_ptr(step, 3, 0);
    const gatePtr = engine.manifold_node_output_ptr(step, 2, 0);
    const clockPtr = engine.manifold_node_input_ptr(counter, 0, 0);
    const wrapPtr = engine.manifold_node_output_ptr(counter, 1, 0);
    const size = engine.memory.buffer.byteLength;
    const events = [],
      wraps = [];
    let rises = 0,
      midi = 0,
      held = 0;
    for (let frame = 0; frame < 2 * sampleRate; frame += block) {
      const n = Math.min(2 * sampleRate - frame, block);
      engine.manifold_node_set_transport(
        Number(host),
        120,
        (2 * frame) / sampleRate,
        0,
        4,
        4,
        Number(host),
      );
      assert.equal(engine.manifold_node_process(step, n), 1);
      const trigger = floats(triggerPtr, n);
      floats(clockPtr, n).set(trigger);
      assert.equal(engine.manifold_node_process(counter, n), 1);
      const wrap = floats(wrapPtr, n),
        gate = floats(gatePtr, n);
      for (let i = 0; i < n; i++) {
        if (trigger[i]) events.push(frame + i);
        if (wrap[i]) wraps.push(frame + i);
        if (gate[i] && !held) rises++;
        held = gate[i];
      }
      // The module's MIDI records carry no timestamps. Compare counts
      // against CV onsets and read exact timing from the CV ports.
      let out;
      do {
        out = engine.manifold_node_drain_midi(step, 32);
        const data = new Uint32Array(
          engine.memory.buffer,
          engine.manifold_node_midi_out_ptr(),
          6 * out,
        );
        for (let j = 0; j < out; j++) if (data[j * 6 + 1] === 0) midi++;
      } while (out === 32);
    }
    assert.equal(size, engine.memory.buffer.byteLength);
    assert.deepEqual(
      wraps,
      events.filter((_, i) => i % 2),
    );
    assert.equal(events.length, 16 * ratchets);
    assert.equal(midi, events.length);
    assert.equal(engine.manifold_node_meter(step, 0), 0);
    if (ratchets === 1) assert.equal(rises, 9);
    engine.manifold_node_destroy(step);
    engine.manifold_node_destroy(counter);
    return events;
  }
  for (const sampleRate of [8000, 44100, 48000, 96000, 192000]) {
    for (const ratchets of [1, 2, 3, 4]) {
      let reference;
      for (const host of [true, false]) {
        for (const block of [97, 128, 4096]) {
          const actual = render(sampleRate, block, ratchets, host);
          reference ??= actual;
          assert.deepEqual(
            actual,
            reference,
            JSON.stringify({ sampleRate, ratchets, host, block }),
          );
        }
      }
    }
  }
});
