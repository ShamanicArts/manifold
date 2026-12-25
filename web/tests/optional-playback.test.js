import assert from 'node:assert/strict';
import test from 'node:test';
import { createGraphWorkspace, GraphWorkspace } from 'manifold/graph';
for (const [type, first] of [
  ['sample-region', 12],
  ['wavetable-osc', 11],
  ['gain-computer', 7],
  ['wavetable-osc', 13],
  ['wavetable-osc', 14],
]) {
  test(
    type + ' reads files before parameter ' + first + ' and still requires original fields',
    () => {
      const graph = createGraphWorkspace();
      const n = graph.add(type, { id: 4 });
      const src = type === 'gain-computer' ? graph.add('oscillator', { id: 5 }) : n;
      graph.connect(src.output('out'), graph.output.input('in'));
      const document = JSON.parse(JSON.stringify(graph.toProject()));
      const all = document.signal.initialParameters;
      assert.ok(all.some((p) => p.nodeId === 4 && p.id === first));
      document.signal.initialParameters = all.filter((p) => p.nodeId !== 4 || p.id < first);
      const restored = GraphWorkspace.fromProject(document);
      assert.deepEqual(restored.toProject(), document);
      const handle = restored.find(4);
      const param = restored.describeNode(handle).parameters.find((p) => p.id === first);
      handle.parameter(param.name).set(param.max);
      assert.ok(
        restored
          .toProject()
          .signal.initialParameters.some(
            (p) => p.nodeId === 4 && p.id === first && p.value === param.max,
          ),
      );
      document.signal.initialParameters = document.signal.initialParameters.filter(
        (p) => p.nodeId !== 4 || p.id !== 0,
      );
      assert.throws(() => GraphWorkspace.fromProject(document), /every initial parameter/);
    },
  );
}
