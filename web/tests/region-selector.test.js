import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import test from 'node:test';
import { createInstrument, regionSelector, sampleRegion, sum2 } from '@shamanicarts/manifold';
import { renderDevice } from '@shamanicarts/manifold/headless';
import { resolveRequiredPackIds } from '../../packages/manifold/pack-manifest.js';

test('Device selects named regions on attack and uses the original release after editing articulation', async () => {
  const sampleRate = 48000;
  const device = createInstrument({ id: 'articulation-test', name: 'Articulation Test' });
  const router = device.add('zones', regionSelector, {
    articulation: 4,
    trigger1: 'Off',
    trigger3: 'Attack',
    keyMin3: 54,
    keyMax3: 54,
    velMin3: 64,
    articulation3: 4,
    trigger8: 'Release',
    keyMin8: 54,
    keyMax8: 54,
    velMin8: 64,
    articulation8: 4,
  });
  const oneShot = (name, level) =>
    device
      .add(name, sampleRegion, { oneShot: 1 })
      .sample(new Float32Array(2 * 16).fill(level), { rate: sampleRate, label: name });
  const body = oneShot('body', 0.5);
  const release = oneShot('release', -0.25);
  const mix = device.add('mix', sum2);
  device.connect(device.inputs.midi, router.inputs.midi);
  device.connect(router.outputs.region3, body.inputs.midi);
  device.connect(router.outputs.region8, release.inputs.midi);
  device.connect(body.outputs.out, mix.inputs.a);
  device.connect(release.outputs.out, mix.inputs.b);
  device.connect(mix.outputs.out, device.outputs.audio);
  device.control('articulation', router.parameters.articulation, { min: 0, max: 127, default: 4 });
  const saved = JSON.parse(device.toProjectJson());
  assert.deepEqual(resolveRequiredPackIds(saved.signal), ['manifold-sampler']);
  assert.deepEqual(resolveRequiredPackIds({ nodes: [{ type: 'region-selector' }] }), [
    'manifold-sampler',
  ]);
  const note = (key, velocity, frame, duration) => ({
    note: key,
    velocity,
    start: frame / sampleRate,
    duration: duration / sampleRate,
  });
  const options = {
    sampleRate,
    seconds: 512 / sampleRate,
    automation: [{ time: 180 / sampleRate, control: 'articulation', value: 5 }],
    notes: [
      note(53, 64, 1, 23),
      note(54, 63, 50, 23), // excluded key and velocity
      note(54, 64, 111, 160), // eligible at attack, release at frame 271
      note(54, 64, 349, 39), // excluded by articulation
    ],
  };
  for (const source of [device, saved]) {
    const { outputs, stats } = await renderDevice(source, options);
    assert.equal(stats.nanCount, 0);
    assert.equal(outputs.length, 2);
    for (const samples of outputs) {
      assert.equal(samples.length, 512);
      assert.ok(samples.slice(0, 111).every((v) => v === 0));
      assert.ok(samples.slice(111, 127).every((v) => v > 0.1));
      assert.ok(samples.slice(127, 271).every((v) => v === 0));
      assert.ok(samples.slice(271, 287).every((v) => v < -0.05));
      assert.ok(samples.slice(287).every((v) => v === 0));
    }
  }
});

test('pack ABI keeps occurrence identity, phase and port through 10,000 overlapping strikes', async () => {
  const url = new URL(
    '../../packages/manifold/runtime/packs/manifold-sampler.wasm',
    import.meta.url,
  );
  const {
    instance: { exports: engine },
  } = await WebAssembly.instantiate(await readFile(url));
  const length = engine.manifold_node_manifest_len();
  const manifestPtr = engine.manifold_node_buffer(length);
  engine.manifold_node_manifest_copy(manifestPtr, length);
  const bytes = new Uint8Array(engine.memory.buffer, manifestPtr, length);
  const { nodes } = JSON.parse(new TextDecoder().decode(bytes));
  const selector = nodes.find((x) => x.typeId === 'manifold/region-selector');
  assert.ok(selector, 'sampler Wasm must register the region selector');
  const player = nodes.find((x) => x.typeId === 'manifold/sample-region');
  const oneShot = player.parameters.find((param) => param.name === 'oneShot');
  assert.equal(oneShot?.id, sampleRegion.parameters.find((param) => param.name === 'oneShot')?.id);
  const name = Buffer.from(selector.typeId);
  const config = Buffer.from('{}');
  const payload = Buffer.concat([name, config]);
  const ptr = engine.manifold_node_buffer(payload.length);
  new Uint8Array(engine.memory.buffer, ptr, payload.length).set(payload);
  const handle = engine.manifold_node_create(
    ptr,
    name.length,
    ptr + name.length,
    config.length,
    48000,
    128,
  );
  assert.ok(handle);
  const set = (key, value) => {
    const param = selector.parameters.find((p) => p.name === key);
    assert.equal(engine.manifold_node_set_parameter(handle, param.id, value), 1);
  };
  set('trigger2', 1);
  set('articulation2', 3);
  set('trigger8', 2);
  set('articulation8', 3);
  set('gain8', 0.5);

  // Each manifold-node-v1 output record contains port, tag, A, B, C and
  // floating-point payload bits. IDs must travel intact in the C word.
  const send = (tag, a, b, id, value, expected) => {
    assert.equal(engine.manifold_node_send_event(handle, tag, a, b, id, value), 1);
    const n = engine.manifold_node_drain_midi(handle, 32);
    assert.equal(n, expected.length);
    const buf = engine.memory.buffer;
    const start = engine.manifold_node_midi_out_ptr();
    const words = new Uint32Array(buf, start, 6 * n);
    const floats = new Float32Array(buf, start, 6 * n);
    for (let i = 0; i < n; i++) {
      const [port, outTag, outValue] = expected[i];
      assert.equal(words[i * 6], port);
      assert.equal(words[i * 6 + 1], outTag);
      assert.equal(words[i * 6 + 4], id);
      assert.equal(floats[i * 6 + 5], Math.fround(outValue));
    }
  };
  const on = 9,
    off = 10,
    expression = 12;
  const before = engine.memory.buffer.byteLength;
  for (let i = 0; i < 10000; i++) {
    const id = 0x1000001 + i * 2; // consecutive integers beyond f32 exact range
    set('articulation', 3);
    send(on, 2, 54, id, 0.875, [
      [0, on, 0.875],
      [1, on, 0.875],
    ]);
    set('articulation', 0);
    send(on, 2, 54, id + 1, 0, [[0, on, 0]]);
    // Pressure targets exactly one occurrence, with wildcard key and channel.
    send(expression, 0xffff, 6, id + 1, 0.71, [[0, expression, 0.71]]);
    send(expression, 0xffff, 6, id, 0.71, [
      [0, expression, 0.71],
      [1, expression, 0.71],
    ]);
    send(off, 2, 54, id, 0, [
      [0, off, 0],
      [1, off, 0],
      [7, on, 0.4375],
      [7, off, 0],
    ]);
    send(expression, 0xffff, 6, id, 0.71, []);
    send(off, 2, 54, id + 1, 0, [[0, off, 0]]);
  }
  const meters = [0, 1, 2].map((band) => engine.manifold_node_meter(handle, band));
  assert.deepEqual(meters, [0, 0, 0]); // held, rejected, queue overflow
  assert.equal(engine.memory.buffer.byteLength, before);
  engine.manifold_node_destroy(handle);
});

test('three linked mic pairs rotate with sample alignment, skip misses and restart after JSON reload', async () => {
  const device = createInstrument({ id: 'take-rotation', name: 'Take Rotation' });
  const params = { takeCount: 3, takeDomain: 'Key' };
  for (let lane = 1; lane <= 3; lane++) {
    params['trigger' + lane] = 'Attack';
    params['velMin' + lane] = 64;
  }
  const router = device.add('takes', regionSelector, params);
  device.connect(device.inputs.midi, router.inputs.midi);
  const signals = [];
  for (let lane = 1; lane <= 3; lane++) {
    for (let mic = 0; mic < 2; mic++) {
      const name = 'mic' + lane + 'x' + mic;
      const pcm = new Float32Array(24);
      pcm[2 * (lane + mic * 4) + mic] = mic ? -0.5 : 0.5;
      const player = device
        .add(name, sampleRegion, { oneShot: 1 })
        .sample(pcm, { rate: 48000, label: name });
      device.connect(router.outputs['region' + lane], player.inputs.midi);
      signals.push(player.outputs.out);
    }
  }
  const out = signals.reduce((a, b, i) => {
    const bus = device.add('bus' + i, sum2);
    device.connect(a, bus.inputs.a);
    device.connect(b, bus.inputs.b);
    return bus.outputs.out;
  });
  device.connect(out, device.outputs.audio);
  const notes = [127, 63, 64, 100, 127].map((velocity, i) => ({
    note: 60,
    velocity,
    start: (17 + i * 63) / 48000,
    duration: 27 / 48000,
  }));
  for (const source of [device, JSON.parse(device.toProjectJson())]) {
    const { outputs, stats } = await renderDevice(source, {
      notes,
      seconds: 384 / 48000,
      sampleRate: 48000,
    });
    assert.equal(stats.nanCount, 0);
    for (const [mic, samples] of outputs.entries()) {
      const hits = [...samples].flatMap((v, i) => (Math.abs(v) > 0.01 ? [i] : []));
      assert.deepEqual(
        hits,
        [18, 145, 209, 270].map((i) => i + 4 * mic),
      );
      for (const hit of hits) assert.equal(Math.sign(samples[hit]), mic ? -1 : 1);
    }
  }
});
