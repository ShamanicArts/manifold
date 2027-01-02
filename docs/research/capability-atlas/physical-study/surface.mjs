// O18. Same square membrane, two spatial representations, moving contacts.
// Every interior pressure update and pickup sum runs at 48 kHz.
import assert from 'node:assert/strict';
import { compare, power, save } from './audio.mjs';
const rate = 48000,
  frames = 24000;
const coarse = 12,
  fine = 47,
  fundamental = 196,
  speed = fundamental * Math.SQRT2;
const damping = Math.log(1000) / 0.83 / rate;
const budget = 10 * coarse * coarse,
  retained = budget / 5;
function setup(n) {
  const h = 1 / (n + 1),
    lambda = speed / (rate * h);
  assert.ok(lambda < Math.SQRT1_2);
  return {
    h,
    lambda,
    center: (2 - 4 * lambda ** 2) / (1 + damping),
    adjacent: lambda ** 2 / (1 + damping),
    back: (1 - damping) / (1 + damping),
  };
}
function weights(n, center, sigma) {
  const v = Float64Array.from({ length: n }, (_, j) =>
    Math.exp(-0.5 * (((j + 1) / (n + 1) - center) / sigma) ** 2),
  );
  const sum = v.reduce((a, b) => a + b);
  return v.map((a) => a / sum);
}
const footprint = (n, [x, y, w]) => [weights(n, x, w), weights(n, y, w)];
function grid(n, strike, pickup) {
  const { h, center, adjacent, back } = setup(n);
  const [sx, sy] = footprint(n, strike),
    [px, py] = footprint(n, pickup);
  const stride = n + 2;
  let now = new Float64Array(stride * stride),
    old = new Float64Array(now.length);
  const observe = new Float64Array(now.length);
  for (let j = 0; j < n; j++)
    for (let i = 0; i < n; i++) {
      const k = (j + 1) * stride + i + 1;
      old[k] = (-sx[i] * sy[j]) / (h * h * rate);
      observe[k] = px[i] * py[j];
    }
  let last = 0;
  return function advance(audio, start, end) {
    for (let t = start; t < end; t++) {
      let y = 0;
      for (let j = 1; j <= n; j++) {
        const begin = j * stride + 1;
        for (let k = begin; k < begin + n; k++) {
          // 3 additions, 3 multiplications, addition and subtraction, 2 pickup operations.
          const sum = now[k - 1] + now[k + 1] + now[k - stride] + now[k + stride];
          old[k] = center * now[k] + adjacent * sum - back * old[k];
          y += observe[k] * old[k];
        }
      }
      const temp = old;
      old = now;
      now = temp;
      audio[t] = rate * (y - last);
      last = y;
    }
  };
}
function basis(n) {
  const { lambda } = setup(n),
    e = [];
  const angle = Math.PI / (n + 1);
  for (let p = 1; p <= n; p++)
    for (let q = 1; q <= n; q++) {
      const k = Math.sin(0.5 * angle * p) ** 2 + Math.sin(0.5 * angle * q) ** 2;
      // Diagonalize the same discrete spatial operator as the grid.
      e.push({ p, q, coef: (2 - 4 * lambda ** 2 * k) / (1 + damping) });
    }
  return e.sort((a, b) => b.coef - a.coef || a.p - b.p || a.q - b.q);
}
function modes(n, count, strike, pickup, continuum = false) {
  const { h, back } = setup(n);
  const selected = basis(n);
  if (continuum)
    selected.sort((a, b) => a.p * a.p + a.q * a.q - (b.p * b.p + b.q * b.q) || a.p - b.p);
  selected.length = count;
  const initial = footprint(n, strike),
    observer = footprint(n, pickup);
  const project = (v, p) => v.reduce((s, x, i) => s + x * Math.sin((i + 1) * Math.PI * p * h), 0);
  const gain = ([x, y], { p, q }) => 2 * h * project(x, p) * project(y, q);
  const coeff = Float64Array.from(selected, (m) => m.coef);
  const observe = Float64Array.from(selected, (m) => gain(observer, m));
  let old = Float64Array.from(selected, (m) => -gain(initial, m) / (h * h * rate));
  // Independent ideal-membrane comparison. Gaussian integrals use full-line
  // tails, with every contact at least 4.6 standard deviations from an edge.
  if (continuum) {
    const gain = ([x, y, w], { p, q }) =>
      2 *
      Math.sin(p * Math.PI * x) *
      Math.sin(q * Math.PI * y) *
      Math.exp(-0.5 * (Math.PI * w) ** 2 * (p * p + q * q));
    for (let k = 0; k < count; k++) {
      const mode = selected[k];
      const omega = (Math.PI * speed * Math.hypot(mode.p, mode.q)) / rate;
      const phase = Math.sqrt(omega * omega - damping * damping);
      coeff[k] = 2 * Math.exp(-damping) * Math.cos(phase);
      old[k] = (-gain(strike, mode) * Math.exp(damping) * Math.sin(phase)) / (phase * rate);
      observe[k] = gain(pickup, mode);
    }
  }
  const decay = continuum ? Math.exp(-2 * damping) : back;
  let now = new Float64Array(count),
    last = 0;
  return function advance(audio, start, end) {
    for (let t = start; t < end; t++) {
      let y = 0;
      for (let k = 0; k < count; k++) {
        // Two products and subtraction. Pickup adds one product and addition.
        old[k] = coeff[k] * now[k] - decay * old[k];
        y += observe[k] * old[k];
      }
      const temp = old;
      old = now;
      now = temp;
      audio[t] = rate * (y - last);
      last = y;
    }
  };
}
function render(fn, n = frames) {
  const audio = new Float64Array(n);
  fn(audio, 0, n);
  assert.ok(audio.every(Number.isFinite));
  return audio;
}
function error(test, target) {
  const loss = power(test.map((v, i) => v - target[i])) / power(target);
  return Math.sqrt(loss);
}
const center = [0.5, 0.5, 0.05],
  edge = [0.23, 0.38, 0.05],
  bridge = [0.71, 0.55, 0.04],
  alternate = [0.55, 0.25, 0.04];
const held = [0.317, 0.703, 0.014];
const trials = {
  center: [center, bridge],
  strikeOnly: [edge, bridge],
  pickupOnly: [center, alternate],
  both: [edge, alternate],
  narrowAway: [held, [0.706, 0.345, 0.014]],
  narrowNear: [held, [0.332, 0.726, 0.014]],
};
const report = {
  sampleRate: rate,
  frames,
  fundamental,
  coarse,
  fine,
  lambda: setup(fine).lambda,
  retained,
  budget,
  measurements: {},
};
for (const [key, [strike, pickup]] of Object.entries(trials)) {
  const reference = render(grid(fine, strike, pickup));
  const cheap = render(grid(coarse, strike, pickup));
  const modal = render(modes(fine, retained, strike, pickup));
  const sameState = render(modes(fine, coarse * coarse, strike, pickup));
  const diagonal = render(modes(coarse, coarse * coarse, strike, pickup), 4800);
  const reciprocity = error(
    render(modes(fine, retained, pickup, strike), 4800),
    modal.slice(0, 4800),
  );
  const gridReciprocity = error(render(grid(coarse, pickup, strike), 4800), cheap.slice(0, 4800));
  const consistency = error(diagonal, cheap.slice(0, 4800));
  assert.ok(Math.max(reciprocity, gridReciprocity, consistency) < 1e-9);
  const ideal = render(modes(fine, fine * fine, strike, pickup, true));
  const reducedIdeal = render(modes(fine, retained, strike, pickup, true));
  const analytic = {
    coarse: error(cheap, ideal),
    fine: error(reference, ideal),
    discreteModes: error(modal, ideal),
    continuousModes: error(reducedIdeal, ideal),
  };
  console.log('continuous', key, ...Object.values(analytic));
  const result = {
    strike,
    pickup,
    reciprocity,
    gridReciprocity,
    consistency,
    analytic,
    gridError: error(cheap, reference),
    modalError: error(modal, reference),
    sameStateError: error(sameState, reference),
    referenceRms: Math.sqrt(power(reference)),
    modalRms: Math.sqrt(power(modal)),
  };
  report.measurements[key] = result;
  if (strike[2] >= 0.05)
    assert.ok(result.modalError < 0.02 && result.gridError > result.modalError);
  console.log(key, result.gridError, result.modalError, result.sameStateError);
  if (['center', 'both', 'narrowNear'].includes(key)) {
    compare('membrane-grid-' + key, rate, reference, cheap);
    compare('membrane-modes-' + key, rate, reference, modal);
  }
}
assert.ok(report.measurements.narrowNear.modalError > 0.1);
save('surface', report);
if (process.env.STUDY_BENCH) {
  for (const [label, factory] of [
    ['grid', (...p) => grid(coarse, ...p)],
    ['sparse', (...p) => modes(fine, retained, ...p)],
  ]) {
    const audio = new Float64Array(128);
    const values = [];
    for (let pass = 0; pass < 9; pass++) {
      const voices = Object.values(trials).map((gesture) => factory(...gesture));
      for (let block = 0; block < 160; block++) {
        const start = performance.now();
        for (const voice of voices) voice(audio, 0, 128);
        if (pass > 0) values.push(performance.now() - start);
      }
    }
    values.sort((a, b) => a - b);
    console.log(
      label,
      'six simultaneous 128-frame updates in ms',
      values[640],
      values[1267],
      values.at(-1),
    );
  }
}
console.log('PASS');
