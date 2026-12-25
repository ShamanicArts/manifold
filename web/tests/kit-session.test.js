import test from 'node:test';
import assert from 'node:assert/strict';
import { createKitSession } from '../../packages/manifold/browser.js';

const f = Math.fround;
function rig() {
  const patterns = {
    A: { rhythm: { grid: 0, fill: 2 }, kit: { body: 0.2, snap: 0.9, anchor: 8 } },
    B: { rhythm: { grid: 1, fill: 6 }, kit: { body: 0.7, snap: 0.8, anchor: 3 } },
  };
  const host = {
    controls: {
      body: { min: 0, max: 1 },
      snap: { min: 0, max: 1 },
      anchor: { min: 0, max: 10 },
      grid: { min: 0, max: 1, discrete: true },
      fill: { min: 0, max: 8, discrete: true },
    },
    values: { unmanaged: 42 },
    edits: [],
    async setControls(patch) {
      const before = this.values;
      this.edits.push(patch);
      this.values = { ...this.values, ...patch };
      try {
        await this.ack?.();
      } catch (err) {
        this.values = before;
        throw err;
      }
      this.values = {
        ...this.values,
        ...Object.fromEntries(Object.entries(patch).map(([k, v]) => [k, f(v)])),
      };
      return this.values;
    },
  };
  return { host, patterns, kits: createKitSession(host, patterns) };
}

test('capture membership and starting distances, carry the sound, recall only requested scopes', async () => {
  const { host, kits, patterns } = rig();
  patterns.A.kit.anchor = 7;
  const a = await kits.launch('A');
  assert.equal(a.kit.anchor, 8);
  const targets = { body: 1, snap: 1 };
  const pending = kits.beginMove(targets);
  targets.anchor = 1;
  const gesture = await pending;
  assert.deepEqual(gesture.targets, { body: 1, snap: 1 });
  assert.deepEqual((await gesture.move(0.3)).kit, { body: 0.5, snap: 1, anchor: 8 });
  assert.deepEqual((await gesture.move(0)).kit, a.kit);
  await gesture.move(0.3);
  const take = await kits.checkpoint();
  const b = await kits.launch('B', { carryKit: true });
  assert.deepEqual(b.rhythm, patterns.B.rhythm);
  assert.deepEqual(b.kit, take.kit);
  assert.deepEqual(Object.keys(host.edits.at(-1)).sort(), ['fill', 'grid']);
  await assert.rejects(gesture.move(0), /stale movement/);
  const saved = await kits.reloadKit();
  assert.equal(saved.kit.body, f(0.7));
  const variation = await kits.restore(take);
  assert.equal(variation.pattern, 'B');
  assert.deepEqual(variation.rhythm, b.rhythm);
  assert.deepEqual(variation.kit, take.kit);
  assert.equal(host.values.unmanaged, 42);
  await kits.editKit({ anchor: 2 });
  const rhythm = await kits.restore(take, { section: 'rhythm' });
  assert.equal(rhythm.pattern, 'A');
  assert.equal(rhythm.kit.anchor, 2);
  const all = await kits.restore(take, { section: 'both' });
  assert.deepEqual(all.kit, take.kit);
  assert.deepEqual(all.rhythm, a.rhythm);
});

test('checkpoint waits for the host even when optimistic publication is already visible', async () => {
  const { host, kits } = rig();
  const a = await kits.launch('A');
  const gate = Promise.withResolvers();
  host.ack = () => gate.promise;
  const edit = kits.editKit({ body: 0.42 });
  let captured = false;
  const queued = kits.checkpoint().then((t) => {
    captured = true;
    return t;
  });
  await new Promise((resolve) => setImmediate(resolve));
  assert.equal(host.values.body, 0.42);
  assert.equal(kits.state, a);
  assert.equal(captured, false);
  gate.resolve();
  assert.equal((await edit).kit.body, f(0.42));
  assert.equal((await queued).kit.body, f(0.42));
  assert.throws(() => {
    kits.state.kit.body = 0;
  }, TypeError);
});

test('a failed group cannot leak into a checkpoint or poison the next launch', async () => {
  const { host, kits } = rig();
  const a = await kits.launch('A');
  host.ack = () => Promise.reject(new Error('rejected'));
  const edit = kits.launch('B');
  const queued = kits.checkpoint();
  await assert.rejects(edit, /rejected/);
  assert.equal(await queued, a);
  host.ack = null;
  await kits.editKit({ body: 0.66 }, { expectedRevision: 1 });
  await assert.rejects(kits.restore(a, { expectedRevision: 1 }), /stale revision/);
  assert.equal((await kits.launch('B')).pattern, 'B');
});

test('reject ambiguous ownership, foreign snapshots, escaped ranges and superseded writes', async () => {
  const { host, kits, patterns } = rig();
  const A = patterns.A;
  assert.throws(() => createKitSession(host, { A: { ...A, kit: { grid: 1 } } }), /disjoint/);
  assert.throws(() => createKitSession(host, { A, B: { ...A, kit: { body: 0 } } }), /same/);
  assert.throws(() => createKitSession(host, { A: { ...A, kit: { body: Infinity } } }), /invalid/);
  await assert.rejects(kits.launch('A', { carryKit: true }), /launch/);
  const a = await kits.launch('A');
  assert.throws(() => kits.beginMove({ fill: 1 }), /continuous/);
  assert.throws(() => kits.editKit({ body: -0.01 }), /invalid/);
  assert.throws(() => kits.editKit({ grid: 1 }), /unknown/);
  await assert.rejects(kits.restore({ ...a }), /unknown checkpoint/);
  const move = await kits.beginMove({ anchor: -0.5 });
  await assert.rejects(move.move(1.5), /offset/);
  assert.equal((await move.move(0.4)).kit.anchor, 6);
  const accepted = kits.state;
  host.ack = () => {
    host.values.body = 0.99;
  };
  await assert.rejects(kits.editKit({ anchor: 3 }), /superseded/);
  assert.equal(kits.state, accepted);
  await assert.rejects(kits.reloadKit(), /externally/);
  host.ack = null;
  assert.deepEqual((await kits.launch('A')).kit, a.kit);
});
