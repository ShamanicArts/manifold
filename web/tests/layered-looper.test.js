import test from 'node:test';
import assert from 'node:assert/strict';
import looper from '../../packages/manifold/examples/layered-looper.js';
import { lowerDevice } from 'manifold/graph';
import { LiveProjectRuntime } from 'manifold/live-project';
import { getProgram } from '../../packages/manifold/examples/primitive-library.mjs';

test('the layered looper is an effect with four independent layers that Studio can edit', async () => {
  const { project, view } = lowerDevice(looper);
  assert.equal(project.signal.nodes.filter((n) => n.type === 'loop-capture').length, 4);
  assert.deepEqual(project.signal.io.inputs.map((b) => b.id), ['audio']);
  assert.deepEqual([...new Set(view.map((c) => c.group))], ['Layer 1', 'Layer 2', 'Layer 3', 'Layer 4']);
  const runtime = new LiveProjectRuntime(null, getProgram('layered-looper').source);
  assert.deepEqual(runtime.project, project, 'the Studio program is this module');
  const id = runtime.project.instances.find((i) => i.path.endsWith('/processors/layer-4')).nodeId;
  await runtime.request({ operation: 'graph.remove', id });
  assert.equal(runtime.project.signal.nodes.filter((n) => n.type === 'loop-capture').length, 3);
  assert.doesNotMatch(runtime.source, /layer-4/);
});
