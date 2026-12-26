import test from 'node:test';
import assert from 'node:assert/strict';
import { performance } from 'node:perf_hooks';
import { GraphWorkspace } from '../../packages/manifold/graph-workspace.js';

test('GraphWorkspace.setParameter uses O(1) spec/endpoint caches, honors unregister/configure/fork, and avoids drag stalls', () => {
  const ws = new GraphWorkspace();
  const gains = [];
  for (let i = 0; i < 120; i++) {
    const g = ws.add('gain', { id: 10 + i });
    ws.registerParameter(`/v${i}/level`, g, 0, { min: 0, max: 1, default: 0.5 });
    gains.push(g);
  }

  // Endpoint range is enforced via O(1) lookup.
  assert.throws(() => ws.setParameter(gains[0], 0, 1.5), /published range/);

  // Forked workspace isolates endpoint unregister cleanly.
  const forked = ws.fork();
  const forkedGain0 = forked.find(gains[0].id);
  forked.unregisterParameter('/v0/level');
  // Unregistering the narrower endpoint allows setting up to the node spec max (2.0) on fork only.
  forked.setParameter(forkedGain0, 0, 1.5);
  assert.equal(forked.parameterValueOf(forkedGain0.id, 0), 1.5);
  assert.throws(() => ws.setParameter(gains[0], 0, 1.5), /published range/);

  // Re-registering after unregister works cleanly.
  forked.setParameter(forkedGain0, 0, 0.5);
  forked.registerParameter('/v0/level', forkedGain0, 0, { min: 0, max: 0.75, default: 0.5 });
  assert.throws(() => forked.setParameter(forkedGain0, 0, 0.9), /published range/);

  // Warmup cache, then run 600 parameter edits (10 morph frames of 60 params each).
  for (let i = 0; i < 60; i++) {
    ws.setParameter(gains[i], 0, 0.25);
  }
  const t0 = performance.now();
  for (let frame = 0; frame < 10; frame++) {
    const val = (frame + 1) * 0.08;
    for (let i = 0; i < 60; i++) {
      ws.setParameter(gains[i], 0, val);
    }
  }
  const elapsedMs = performance.now() - t0;
  assert.ok(
    elapsedMs < 50,
    `600 GraphWorkspace.setParameter calls took ${elapsedMs.toFixed(2)} ms (expected < 50 ms)`,
  );
  assert.equal(ws.parameterValueOf(gains[59].id, 0), 0.8);
});
