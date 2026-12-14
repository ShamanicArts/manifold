import test from 'node:test';
import assert from 'node:assert/strict';
import { createGraphWorkspace, GraphWorkspace, validatePartialTarget } from 'manifold/graph';
import { sineBank, oscillator } from '../../packages/manifold/primitives.js';
import { LiveProjectRuntime } from 'manifold/live-project';
import { getProgram } from '../../packages/manifold/examples/primitive-library.mjs';

const harmonics = {
  fundamental: 220,
  partials: [[220, 1, 0, 0], [440, 0.5, 0, 0], { frequency: 660, amplitude: 0.333 }],
};

test('a sine bank carries its authored partial set through save and recall', () => {
  const graph = createGraphWorkspace();
  const bank = graph.add(sineBank.type, { id: 4 });
  graph.connect(bank.output('out'), graph.output.input('in'));
  graph.partials(bank, harmonics);
  const project = graph.toProject();
  assert.deepEqual(project.targets, [
    { nodeId: 4, target: 0, fundamental: 220, values: [220, 1, 0, 0, 440, 0.5, 0, 0, 660, 0.333, 0, 0] },
  ]);
  assert.deepEqual(GraphWorkspace.fromProject(project).toProject(), project);
  graph.removePartials(bank);
  assert.equal(graph.toProject().targets, undefined);
  const removed = GraphWorkspace.fromProject(project);
  removed.remove(removed.find(4));
  removed.connect(removed.add(oscillator.type, { id: 5 }).output('out'), removed.output.input('in'));
  assert.equal(removed.toProject().targets, undefined);
});

test('partial sets are validated against the node kind and the 32-row limit', () => {
  const graph = createGraphWorkspace();
  const tone = graph.add(oscillator.type, { id: 4 });
  graph.connect(tone.output('out'), graph.output.input('in'));
  assert.throws(() => graph.partials(tone, harmonics), /does not play partial sets/);
  const bank = graph.add(sineBank.type, { id: 5 });
  assert.throws(() => graph.partials(bank, { fundamental: 0, values: [220, 1, 0, 0] }), /fundamental/);
  assert.throws(() => graph.partials(bank, { fundamental: 220, values: [220, 1, 0] }), /rows/);
  assert.throws(() => graph.partials(bank, { fundamental: 220, values: Array(33 * 4).fill(1) }), /rows/);
  assert.throws(() => graph.partials(bank, { fundamental: 220, target: 1, values: [220, 1, 0, 0] }), /target 1/);
  assert.throws(
    () => GraphWorkspace.fromProject({ ...graph.toProject(), targets: [{ nodeId: 4, target: 0, fundamental: 220, values: [1, 1, 0, 0] }] }),
    /does not play partial sets/,
  );
  assert.equal(validatePartialTarget({ id: 1, type: 'main-voice-bank' }, { target: 1, fundamental: 100, values: [100, 1, 0, 0] }).target, 1);
});

test('the sine-bank demo program publishes its partial set and recalls it', () => {
  const runtime = new LiveProjectRuntime(null, getProgram('sine-bank').source);
  const target = runtime.project.targets?.[0];
  assert.ok(target && target.values.length === 32, 'eight harmonics');
  assert.equal(runtime.project.signal.nodes.find((node) => node.id === target.nodeId).type, 'sine-bank');
  const saved = runtime.save();
  const recalled = new LiveProjectRuntime(null, saved.source, saved);
  assert.deepEqual(recalled.project.targets, runtime.project.targets);
});
