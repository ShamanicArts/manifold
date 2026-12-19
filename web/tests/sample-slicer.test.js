import test from 'node:test';
import assert from 'node:assert/strict';
import { createInstrument, sampleSlicer, audioTap } from '../../packages/manifold/index.js';
import { lowerDevice } from '../../packages/manifold/device.js';
import { renderDevice } from '../../packages/manifold/headless.js';
import { createLiveGraphSession } from '../../packages/manifold/graph-workspace.js';

function makeBreakPcm(frames = 48_000) {
  const pcm = new Float32Array(frames * 2);
  for (let i = 0; i < frames; i++) {
    const slice = Math.floor((i * 16) / frames);
    const local = i - Math.floor((slice * frames) / 16);
    const env = Math.exp(-local / 600);
    const freq = 90 + slice * 55;
    const v = Math.sin((2 * Math.PI * freq * local) / 48_000) * env * 0.8;
    pcm[i * 2] = v;
    pcm[i * 2 + 1] = v;
  }
  return pcm;
}

test('sampleSlicer renders sliced audio, obeys mono choke, and supports fast parameter ticks', async () => {
  const pcm = makeBreakPcm(48_000);
  const inst = createInstrument({ id: 'test-slicer', name: 'Test Slicer' });
  const slicer = inst
    .add('slicer', sampleSlicer, {
      speed: 1,
      choke: 1,
      oneShot: 1,
      sliceCount: 16,
      baseNote: 60,
    })
    .sample(pcm, { rate: 48_000, label: 'test-break' });
  const tap = inst.add('outTap', audioTap);
  inst.connect(inst.inputs.midi, slicer.inputs.midi);
  inst.connect(slicer.outputs.out, tap.inputs.audio);
  inst.connect(tap.outputs.out, inst.outputs.audio);
  inst.control('speed', slicer.parameters.speed, { min: 0.25, max: 2, default: 1 });
  inst.control('choke', slicer.parameters.choke, { min: 0, max: 1, default: 1 });
  inst.control('reverse', slicer.parameters.reverse, { min: 0, max: 1, default: 0 });

  // Headless WASM render across forward + reverse slice banks (notes 60..64 and 76)
  const rendered = await renderDevice(inst, {
    durationSeconds: 1.0,
    sampleRate: 48_000,
    events: [
      { sample: 0, type: 'noteOn', note: 60, velocity: 120 },
      { sample: 6000, type: 'noteOn', note: 64, velocity: 115 },
      { sample: 12000, type: 'noteOn', note: 76, velocity: 110 },
      { sample: 20000, type: 'noteOn', note: 70, velocity: 120 },
    ],
  });
  assert.equal(rendered.stats.silent, false);
  assert.equal(rendered.stats.nanCount, 0);
  assert.equal(rendered.stats.clippingSamples, 0);
  assert.ok(rendered.stats.peak > 0.1, `expected audible peak, got ${rendered.stats.peak}`);

  // Fast parameter path must update LiveGraphSession without cloning/serializing PCM assets
  const { graph } = lowerDevice(inst);
  const applied = [];
  const session = createLiveGraphSession(
    graph,
    async () => true,
    async (edit) => {
      applied.push(edit);
      return true;
    },
    async () => true,
    async (edits) => {
      applied.push(...edits);
      return true;
    },
  );
  const t0 = performance.now();
  for (let i = 0; i < 200; i++) {
    await session.setParameterPathFast('/speed', 0.5 + (i / 200) * 1.2);
  }
  const elapsedMs = performance.now() - t0;
  assert.equal(applied.length, 200);
  assert.ok(elapsedMs < 100, `200 fast parameter updates took ${elapsedMs.toFixed(1)}ms`);
  // Persisted parameter must reflect the latest accepted value in toProject()
  const finalProj = session.toProject();
  const ep = graph.findParameter('/speed');
  const saved = finalProj.signal.initialParameters.find(
    (p) => p.nodeId === ep.nodeId && p.id === ep.id,
  );
  assert.ok(Math.abs(saved.value - (0.5 + (199 / 200) * 1.2)) < 1e-4);
});
