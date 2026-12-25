import { readFileSync } from 'node:fs';
import test from 'node:test';
import assert from 'node:assert/strict';
import { createInstrument, granulator, gain } from '../../packages/manifold/index.js';
import { renderDevice } from '../../packages/manifold/headless.js';
import { GraphWorkspace } from 'manifold/graph';
function project(resetSeed, immediateFirstGrain) {
  const d = createInstrument({ id: 'drizzle', name: 'Reset cloud' });
  const source = Float32Array.from(
    { length: 24000 },
    (_, i) => 0.52 * Math.sin(0.035 * Math.floor(i / 2)),
  );
  const g = d.add('grains', granulator, {
    config: { resetSeed, immediateFirstGrain },
    density: 25,
    grainSize: 90,
    spray: 0.97,
    wetMix: 1,
  });
  g.sample(source, { rate: 48000, label: 'sine' });
  const level = d.add('level', gain, { level: 0.6 });
  d.chain(g, level, d.outputs.audio);
  return JSON.parse(d.toProjectJson());
}
async function audition(seed, immediate) {
  const saved = project(seed, immediate);
  const n = saved.signal.nodes.find((n) => n.type === 'granulator');
  assert.equal(n.a, seed);
  assert.equal(n.b, Number(immediate));
  const restored = GraphWorkspace.fromProject(saved).toProject();
  const a = await renderDevice(restored, { seconds: 0.5, sampleRate: 48000 });
  assert.equal(a.stats.infCount + a.stats.nanCount, 0);
  return a.outputs[0];
}
test('portable grain resets give repeatable, distinct clouds and explicit first grain timing', async () => {
  const a = await audition(17, true);
  const slow = await audition(17, false);
  assert.deepEqual(a, await audition(17, true));
  assert.notDeepEqual(a, await audition(18, true));
  assert.ok(a.subarray(0, 128).some((x) => Math.abs(x) > 1e-6));
  assert.ok(slow.subarray(0, 1024).every((x) => x === 0));
  assert.ok(slow.some((x) => Math.abs(x) > 1e-4));
});
test('portable grain configuration uses exact seed words and switching flags', () => {
  for (const v of [-1, 1.2, 16777216, Infinity]) assert.throws(() => project(v, true));
  for (const v of [-1, 0.5, 2]) assert.throws(() => project(2, v));
  assert.doesNotThrow(() => project(16777215, true));
});

test('legacy granular resources preserve their file shape until a seed is chosen', () => {
  const old = JSON.parse(
    readFileSync(new URL('../../projects/graph-workspace/granular-source.json', import.meta.url)),
  );
  const g = GraphWorkspace.fromProject(old);
  const node = (doc) => doc.signal.nodes.find((n) => n.type === 'granulator');
  assert.deepEqual(node(g.toProject()), node(old));
  const id = node(old).id;
  g.configure(g.find(id), { resetSeed: 33 });
  assert.deepEqual(node(g.toProject()), { type: 'granulator', id, a: 33, b: 0 });
  const malformed = structuredClone(g.toProject());
  delete node(malformed).b;
  assert.throws(() => GraphWorkspace.fromProject(malformed));
  node(malformed).b = 0.5;
  assert.throws(() => GraphWorkspace.fromProject(malformed));
});
