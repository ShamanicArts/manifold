// Run from Manifold's repo root with node <path-to-this-file>. Synthetic diagnostics only.
// A deterministic, non-learning baseline for inverse parameter estimation.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { createHash } from 'node:crypto';
import { pathToFileURL } from 'node:url';
const { createEffect, svf } = await import(pathToFileURL('packages/manifold/index.js'));
const { renderDevice } = await import(pathToFileURL('packages/manifold/headless.js'));
console.log(process.version, createHash('sha256')
  .update(readFileSync('packages/manifold/runtime/manifold.wasm')).digest('hex'));
const fx = createEffect({ id: 'match-check', name: 'Match check' });
const low = fx.add('filter', svf).configure({ mode: 0, drive: 0 });
fx.connect(fx.inputs.audio, low.inputs.audio);
fx.connect(low.outputs.out, fx.outputs.audio);
fx.control('cut', low.parameters.cutoff, { min: 200, max: 8000 });
fx.control('res', low.parameters.resonance, { min: 0.1, max: 1 });
const rate = 48000;
const n = 12288;
const skip = 6144;
const noise = (seed, level) => Float32Array.from({ length: n }, () => {
  seed = (Math.imul(1664525, seed) + 1013904223) >>> 0;
  return level * (seed / 2147483648 - 1);
});
const probe = noise(17, 0.3);
const check = noise(758, 0.6);
const targetControls = { cut: 1470, res: 0.63 };
let renders = 0;
async function render(controls, x) {
  const { outputs, appliedControls } = await renderDevice(fx, {
    seconds: n / rate, sampleRate: rate, input: [x, x], controls, notes: [],
  });
  renders++;
  assert.equal(appliedControls['/cut'], controls.cut);
  assert.equal(appliedControls['/res'], controls.res);
  assert.equal(outputs[0].length, n);
  assert.ok(outputs[0].every(Number.isFinite));
  return outputs[0];
}
const target = await render(targetControls, probe);
assert.deepEqual(target, await render(targetControls, probe));
const reference = await render(targetControls, check);
function compare(y, ref, lag = 0) {
  let energy = 0, refEnergy = 0, diff = 0;
  for (let i = skip; i < n; i++) {
    const t = ref[i - lag];
    refEnergy += t * t;
    energy += y[i] * y[i];
    diff += (t - y[i]) ** 2;
  }
  assert.ok(refEnergy > 0 && energy > 0);
  return { esr: diff / refEnergy, deltaDb: 10 * Math.log10(energy / refEnergy) };
}
const candidates = new Map();
async function point(logCut, res) {
  const controls = { cut: 1000 * 2 ** logCut, res };
  const key = [logCut, res].map(x => x.toFixed(7)).join(',');
  if (candidates.has(key)) return candidates.get(key);
  const y = await render(controls, probe);
  const { esr, deltaDb } = compare(y, target);
  const value = { controls, logCut, esr, level: Math.abs(deltaDb),
    misaligned: compare(y, target, 4).esr };
  candidates.set(key, value);
  return value;
}
const best = (points, key) => points.reduce((a, b) => a[key] <= b[key] ? a : b);
const coarse = [];
for (let i = 0; i <= 6; i++)
  for (let j = 0; j <= 6; j++)
    coarse.push(await point(-1 + i / 2, 0.15 + j * 0.125));
async function log(label, candidate) {
  const y = await render(candidate.controls, check);
  const test = compare(y, reference);
  console.log(label, JSON.stringify({ ...candidate.controls, absoluteLevelErrorDb: candidate.level,
    alignedESR: candidate.esr, shiftedESR: candidate.misaligned,
    heldOutAlignedESR: test.esr, heldOutDeltaDb: test.deltaDb }));
}
async function refine(key) {
  let current = best(coarse, key);
  const tried = new Set(coarse);
  await log(key + ' coarse', current);
  for (let pass = 1; pass <= 8; ++pass) {
    const near = [];
    for (const i of [-1, 0, 1]) {
      for (const j of [-1, 0, 1]) {
        const x = current.logCut + i * 0.5 / 2 ** pass;
        const y = current.controls.res + j * 0.125 / 2 ** pass;
        if (x >= -1 && x <= 2 && y >= 0.15 && y <= 0.9) {
          const test = await point(x, y);
          tried.add(test);
          near.push(test);
        }
      }
    }
    current = best(near, key);
  }
  await log(key + ' refined (' + tried.size + ' points)', current);
}
for (const key of ['level', 'misaligned', 'esr']) await refine(key);
console.log({ candidateCount: candidates.size, renders, targetControls });

// Two clamped affine layers using the existing synth pack. These are manually
// chosen coefficients, with no training, imported weights or external runtime.
const { createInstrument, controlValue, modMatrix, modulatedGain, constant } =
  await import(pathToFileURL('packages/manifold/index.js'));
console.log('synth', createHash('sha256')
  .update(readFileSync('packages/manifold/runtime/packs/manifold-synth.wasm')).digest('hex'));
const net = createInstrument({ id: 'affine-test', name: 'Bounded control comparison' });
const a = net.add('a', controlValue);
const b = net.add('b', controlValue);
const hidden = net.add('hidden', modMatrix).configure({ smoothMs: 0 }).modMatrix({
  targets: [[0, 1, 0, 1, 0], [1, 1, 0, 1, 0]],
  routes: [[0, 0, 1], [1, 0, -1], [0, 1, -1], [1, 1, 1]],
});
const sum = net.add('sum', modMatrix).configure({ smoothMs: 0 }).modMatrix({
  targets: [[0, 1, 0, 1, 0]], routes: [[0, 0, 1], [1, 0, 1]],
});
net.connect(a.outputs.out, hidden.inputs['src-1']);
net.connect(b.outputs.out, hidden.inputs['src-2']);
net.connect(hidden.outputs['out-1'], sum.inputs['src-1']);
net.connect(hidden.outputs['out-2'], sum.inputs['src-2']);
const dc = net.add('read', constant).configure({ value: 1 });
const scale = net.add('scale', modulatedGain).configure({ base: 0, depth: 1 });
net.connect(dc.outputs.out, scale.inputs.audio);
net.connect(sum.outputs['out-1'], scale.inputs.cv);
net.connect(scale.outputs.out, net.outputs.audio);
net.control('x', a.parameters.value, { min: 0, max: 1 });
net.control('y', b.parameters.value, { min: 0, max: 1 });
const saved = JSON.parse(net.toProjectJson());
console.log('resources', saved.nodeResources.map(r => [r.kind, r.meta.length, r.data.length]));
const pairs = [[0, 0], [0, 1], [1, 0], [1, 1], [0.05, 0.43], [0.901, 0.4], [0.75, 0.75], [0.5, 0.5]];
const length = 131;
const automation = pairs.flatMap(([x, y], i) => [
  { time: i * length / rate, control: 'x', value: x },
  { time: i * length / rate, control: 'y', value: y },
]);
const opts = { sampleRate: rate, seconds: length * pairs.length / rate, input: 'silence', automation };
for (const input of [net, saved]) {
  const { outputs: [y] } = await renderDevice(input, opts);
  assert.equal(y.length, length * pairs.length);
  let worst = 0;
  y.forEach((v, i) => {
    const [a, b] = pairs[Math.floor(i / length)];
    worst = Math.max(worst, Math.abs(v - Math.abs(a - b)));
  });
  console.log(input === net ? 'device' : 'project', {
    samples: y.length, values: pairs.map((_, i) => y[i * length]), worst,
  });
  assert.ok(worst < 1e-6);
}

// Compare two manually selected prototype features with squared Euclidean
// distance. The common quadratic term cancels, leaving one affine score.
const { edgeDetector } = await import(pathToFileURL('packages/manifold/index.js'));
const protoA = [0.125, 0.25];
const protoB = [0.875, 0.75];
const d2 = (p, q) => (p[0] - q[0]) ** 2 + (p[1] - q[1]) ** 2;
const bias = d2([0, 0], protoA) - d2([0, 0], protoB);
const clf = createInstrument({ id: 'decision', name: 'Two prototype decision' });
const score = clf.add('score', modMatrix).configure({ smoothMs: 0 }).modMatrix({
  targets: [[0, 1, -4, 4, bias]],
  routes: protoB.map((v, i) => [i, 0, 2 * (v - protoA[i])]),
});
for (const [i, label] of ['x', 'y'].entries()) {
  const input = clf.add(label, controlValue);
  clf.control(label, input.parameters.value, { min: 0, max: 1 });
  clf.connect(input.outputs.out, score.inputs['src-' + (i + 1)]);
}
const vote = clf.add('vote', edgeDetector).configure({ threshold: 0, holdMs: 0 });
const read = clf.add('read', constant).configure({ value: 1 });
const gain = clf.add('gain', modulatedGain).configure({ base: 0, depth: 1 });
clf.connect(score.outputs['out-1'], vote.inputs.cv);
clf.connect(read.outputs.out, gain.inputs.audio);
clf.connect(vote.outputs.state, gain.inputs.cv);
clf.connect(gain.outputs.out, clf.outputs.audio);
const { outputs: [decision] } = await renderDevice(JSON.parse(clf.toProjectJson()), opts);
const expected = pairs.map(p => Number(d2(p, protoB) <= d2(p, protoA)));
console.log('binary, B=1', { expected, observed: pairs.map((_, i) => decision[i * length]) });
assert.equal(decision.length, length * pairs.length);
for (let i = 0; i < decision.length; ++i) assert.equal(decision[i], expected[Math.floor(i / length)]);
