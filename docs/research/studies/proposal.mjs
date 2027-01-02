// Run from a Manifold checkout. Requires Node 24 with the checked-in Wasm.
import { pathToFileURL } from 'node:url';
import assert from 'node:assert/strict';
const { createEffect, svf } = await import(pathToFileURL('packages/manifold/index.js'));
const { renderDevice } = await import(pathToFileURL('packages/manifold/headless.js'));
const fx = createEffect({ id: 'proposal', name: 'Proposal probe' });
const stage = fx.add('filter', svf).configure({ mode: 0, drive: 0 });
fx.chain(fx.inputs.audio, stage, fx.outputs.audio);
fx.control('cut', stage.parameters.cutoff, { min: 200, max: 8000 });
fx.control('res', stage.parameters.resonance, { min: 0.1, max: 1 });
const n = 12288,
  rate = 48000,
  skip = 6144;
function noise(seed, level) {
  return Float32Array.from({ length: n }, () => {
    seed = (Math.imul(1664525, seed) + 1013904223) >>> 0;
    return level * (seed / 2147483648 - 1);
  });
}
const train = noise(17, 0.3),
  held = noise(758, 0.6);
async function device(x, cut, res) {
  const a = await renderDevice(fx, {
    seconds: n / rate,
    sampleRate: rate,
    input: [x, x],
    controls: { cut, res },
    notes: [],
  });
  assert(a.outputs[0].every(Number.isFinite));
  return a.outputs[0];
}
function esr(y, t) {
  let s = 0,
    p = 0;
  for (let i = skip; i < n; i++) {
    s += (y[i] - t[i]) ** 2;
    p += t[i] ** 2;
  }
  return s / p;
}
// Deliberately mismatched single-pole proxy. Forward sensitivity in log Hz.
function proxy(x, t, u) {
  const k = (2 * Math.PI * Math.exp(u)) / rate;
  const a = Math.exp(-k);
  let v = 0,
    g = 0,
    loss = 0,
    grad = 0,
    p = 0;
  for (let i = 0; i < n; i++) {
    g = a * g - k * a * (v - x[i]);
    v = a * v + (1 - a) * x[i];
    if (i < skip) continue;
    loss += (v - t[i]) ** 2;
    grad += 2 * (v - t[i]) * g;
    p += t[i] ** 2;
  }
  return { loss: loss / p, grad: grad / p };
}
const rows = [];
for (const res of [0.2, 0.63]) {
  const target = await device(train, 1470, res),
    ref = await device(held, 1470, res);
  for (const seed of [440, 1550, 4600]) {
    let u = Math.log(seed);
    const baseline = await device(train, seed, res);
    let best = esr(baseline, target),
      selected = seed;
    let bestProxy = Infinity,
      proxyWinner;
    const steps = [];
    for (let i = 0; i <= 16; i++) {
      const cut = Math.exp(u),
        { loss, grad } = proxy(train, target, u);
      const eps = 1e-5;
      const finite =
        (proxy(train, target, u + eps).loss - proxy(train, target, u - eps).loss) / (2 * eps);
      assert(Math.abs(finite - grad) < 1e-6);
      const actual = esr(await device(train, cut, res), target);
      const better = actual < best;
      if (better) {
        best = actual;
        selected = cut;
      }
      if (loss < bestProxy) {
        bestProxy = loss;
        proxyWinner = cut;
      }
      steps.push({ cut, loss, grad, actual });
      u = Math.max(
        Math.log(200),
        Math.min(Math.log(8000), u - Math.max(-0.31, Math.min(0.31, grad * 0.56))),
      );
    }
    const score = async (c) => esr(await device(held, c, res), ref);
    const prior = await score(seed),
      proposed = await score(proxyWinner),
      verified = await score(selected);
    rows.push({
      res,
      seed,
      prior,
      proxyWinner,
      proposed,
      selected,
      verified,
      rejected: steps.filter(
        (s, i) => i && s.loss < steps[i - 1].loss && s.actual > steps[i - 1].actual,
      ).length,
    });
  }
}
assert(rows.some((r) => r.proposed > r.prior * 2));
assert(rows.some((r) => r.verified < r.prior * 0.5));
console.log(JSON.stringify(rows, null, 2));
