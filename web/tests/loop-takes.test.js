import test from 'node:test';
import assert from 'node:assert/strict';
import { LiveProjectRuntime } from 'manifold/live-project';
import { getProgram } from '../../packages/manifold/examples/primitive-library.mjs';
import { encodeSampleAsset } from 'manifold/graph';

const loopId = (project) => project.instances.find((i) => i.path.endsWith('/processors/loop')).nodeId;

test('a loop take captured while playing survives source edits that keep its node', async () => {
  const source = getProgram('loop-capture').source;
  const fresh = new LiveProjectRuntime(null, source);
  const saved = fresh.save();
  const id = loopId(saved.graph);
  const take = new Float32Array(960).map((_, i) => Math.sin(i / 16) * 0.5); // interleaved stereo
  saved.graph = { ...saved.graph, assets: [encodeSampleAsset(id, take, 48000, 'Layer take')] };
  const runtime = new LiveProjectRuntime(null, saved.source, saved);
  await runtime.request({ operation: 'source.apply', source: '// edited\n' + runtime.source });
  assert.equal(runtime.project.assets?.length, 1, 'the take is still there after a source edit');
  assert.equal(runtime.project.assets[0].nodeId, loopId(runtime.project));
  const removed = runtime.source.replace("const loop = device.add('loop', loopCapture);", "const loop = device.add('loop', loopCapture);\nconst spare = device.add('spare', loopCapture);");
  await runtime.request({ operation: 'source.apply', source: removed });
  assert.equal(runtime.project.assets?.length, 1, 'adding a node elsewhere keeps the take on its own node');
});
