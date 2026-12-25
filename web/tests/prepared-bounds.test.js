import test from 'node:test';
import assert from 'node:assert/strict';
import { createGraphWorkspace, GraphWorkspace } from 'manifold/graph';
import { createEffect, comb, allpass } from '../../packages/manifold/index.js';
import { renderDevice } from '../../packages/manifold/headless.js';

test('R12 original catalog contracts and prepared capacity remain distinguishable across reload', () => {
  for (const [type, actual] of [
    ['allpass', 10],
    ['comb', 50],
  ]) {
    const g = createGraphWorkspace();
    const n = g.add(type, { id: 4 });
    g.connect(n.output('out'), g.output.input('in'));
    const p = n.parameter('delayMs');
    assert.equal(p.description.max, 2000);
    assert.deepEqual(p.description.prepared, {
      min: 0,
      max: actual,
      default: 2,
      parameterUpdate: 'live',
      capacityUpdate: 'reprepare',
      capacityField: 'maxDelayMs',
    });
    p.setPrepared(actual);
    const before = g.toProject();
    assert.throws(() => p.setPrepared(2000), /maxDelayMs/);
    assert.deepEqual(g.toProject(), before);
    const restored = GraphWorkspace.fromProject(before);
    assert.equal(restored.find(4).parameter('delayMs').description.prepared.max, actual);
    // Existing projects can still carry an over-capacity request.
    p.set(2000);
    const legacy = g.toProject();
    assert.deepEqual(GraphWorkspace.fromProject(legacy).toProject(), legacy);
    g.configure(n, { maxDelayMs: 2000 });
    assert.equal(p.description.prepared.max, 2000);
    p.setPrepared(2000);
    const after = GraphWorkspace.fromProject(g.toProject());
    assert.equal(after.find(4).parameter('delayMs').description.prepared.max, 2000);
    assert.equal(
      after.toProject().signal.initialParameters.find((x) => x.nodeId === 4 && x.id === 0).value,
      2000,
    );
  }
});
test('the mod-delay floor affects both lanes and tap padding is not a stable UI range', () => {
  const g = createGraphWorkspace();
  const n = g.add('mod-delay', { id: 4, config: { maxDelayMs: 10 } });
  for (const name of ['timeLeftMs', 'timeRightMs'])
    assert.equal(n.parameter(name).description.prepared.max, 50);
  assert.equal(n.parameter('feedback').description.prepared, undefined);
  assert.throws(() => n.parameter('feedback').setPrepared(0.5));
  const m = g.add('delay-tap', { id: 5, config: { maxDelayMs: 8000 } });
  assert.equal(m.parameter('delayMs').description.prepared.max, 4000);
  g.configure(m, { maxDelayMs: 123 });
  assert.equal(m.parameter('delayMs').description.prepared.max, 123);
});
test('Wasm delay readback agrees with the audible impulse at short and enlarged capacities', async () => {
  for (const [primitive, short] of [
    [comb, 50],
    [allpass, 10],
  ]) {
    for (const cap of [short, 2000]) {
      const d = createEffect({ id: 'bounds', name: 'Capacity' });
      const n = d.add('echo', primitive, {
        config: cap === short ? {} : { maxDelayMs: cap },
        delayMs: cap,
        feedback: 0,
        ...(primitive === comb ? { gain: 0, feedforward: 1 } : {}),
      });
      assert.equal(n.parameters.delayMs.prepared.max, cap);
      d.chain(d.inputs.audio, n, d.outputs.audio);
      const pcm = new Float32Array(115200);
      pcm[9600] = 0.5;
      const result = await renderDevice(d, { input: [pcm, pcm], sampleRate: 48000, seconds: 2.4 });
      const y = result.outputs[0];
      let peak = 0;
      for (let i = 1; i < y.length; i++) if (Math.abs(y[i]) > Math.abs(y[peak])) peak = i;
      assert.ok(
        Math.abs(peak - (9600 + cap * 48)) <= 2,
        primitive.type + ' ' + cap + ' peak frame ' + peak,
      );
      assert.ok(Math.abs(y[peak]) > 0.2);
    }
  }
});
