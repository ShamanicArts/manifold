// O15. A midpoint discrete gradient contact against eight harmonic modes.
// SI units. Compression is positive. Each mode has a 5 gram effective mass.
import assert from 'node:assert/strict';
import { compare, save } from './audio.mjs';
const m = 0.005,
  M = 0.008,
  K = 2e8,
  count = 8;
const modes = Array.from({ length: count }, (_, i) => i + 1);
const sinc = (x) => (x === 0 ? 1 : Math.sin(x) / x);
const potential = (d) => (K * Math.max(0, d) ** 3) / 3;
function derivative(d, next) {
  if (d <= 0 && next <= 0) return 0;
  if (d >= 0 && next >= 0) return (K * (d * d + d * next + next * next)) / 3;
  return (potential(next) - potential(d)) / (next - d);
}
export function simulateContact({
  rate,
  position,
  speed,
  width = 0,
  damp = false,
  iterations = 48,
  impulse = false,
  seconds = 0.05,
}) {
  const h = 1 / rate;
  const contact = modes.map(
    (i) => Math.sin(i * Math.PI * position) * sinc(0.5 * width * Math.PI * i),
  );
  const pickup = modes.map((i) => Math.sin(i * Math.PI * 0.317));
  const omega = modes.map((i) => (2 * Math.PI * i * 110) ** 2);
  const sigma = modes.map((i) => (damp ? (Math.log(1000) * (1 + 0.042 * i * i)) / 1.6 : 0));
  const free = modes.map(() => 0);
  const A = omega.map((w, i) => 1 / (1 + h * sigma[i] + 0.25 * h * h * w));
  const beta = A.map((a, i) => (0.5 * h * h * contact[i] * a) / m);
  const alpha = contact.reduce((s, b, i) => s + b * beta[i], (0.5 * h * h) / M);
  const initial = 0.5 * M * speed ** 2;
  // Instantaneous excitation distributes equal initial kinetic energy through the same footprint.
  const scale = Math.sqrt((2 * initial) / (m * contact.reduce((e, b) => e + b * b, 0)));
  const v = contact.map((b) => (impulse ? scale * b : 0)),
    q = contact.map(() => 0),
    energies = q.slice();
  let y = 0,
    u = impulse ? 0 : speed,
    lost = 0,
    last = initial,
    peak = 0,
    largestGain = 0,
    balanceError = 0,
    forceError = 0;
  let first = 0,
    finished = false,
    episodes = 0,
    touch = false;
  const samples = new Float64Array(Math.round(seconds * rate));
  const force = new Float64Array(samples.length);
  for (let k = 0; k < samples.length; k++) {
    let d = y,
      unloaded = y + h * u;
    for (let i = 0; i < count; i++) {
      free[i] = q[i] + h * A[i] * (v[i] - 0.5 * h * omega[i] * q[i]);
      d -= contact[i] * q[i];
      unloaded -= contact[i] * free[i];
    }
    let F = 0;
    if (!impulse && Math.max(d, unloaded) > 0) {
      let lo = 0,
        hi = K * Math.max(d, unloaded) ** 2;
      for (let j = 0; j < iterations; j++) {
        const f = (lo + hi) / 2;
        if (f > derivative(d, unloaded - alpha * f)) hi = f;
        else lo = f;
      }
      F = (lo + hi) / 2;
      forceError = Math.max(forceError, Math.abs(F - derivative(d, unloaded - alpha * F)));
    }
    force[k] = F;
    peak = Math.max(peak, F);
    if (F > 0 && !touch) episodes++;
    if (F === 0 && touch) finished = true;
    if (F > 0 && !finished) first++;
    touch = F > 0;
    const nextU = u - (h * F) / M;
    y += 0.5 * h * (u + nextU);
    u = nextU;
    let compression = y,
      energy = 0.5 * M * u * u;
    for (let i = 0; i < count; i++) {
      const next = free[i] + beta[i] * F;
      const meanV = A[i] * (v[i] + 0.5 * h * ((contact[i] * F) / m - omega[i] * q[i]));
      lost += 2 * m * h * sigma[i] * meanV ** 2;
      v[i] += h * ((contact[i] * F) / m - 0.5 * omega[i] * (q[i] + next) - 2 * sigma[i] * meanV);
      q[i] = next;
      compression -= contact[i] * next;
      energies[i] = 0.5 * m * (v[i] ** 2 + omega[i] * next ** 2);
      energy += energies[i];
      samples[k] += pickup[i] * v[i];
    }
    if (!impulse) energy += potential(compression);
    largestGain = Math.max(largestGain, (energy - last) / initial);
    last = energy;
    balanceError = Math.max(balanceError, Math.abs((energy + lost) / initial - 1));
  }
  const modal = energies.reduce((a, b) => a + b);
  return {
    samples,
    force,
    metrics: {
      firstMs: (1000 * first) / rate,
      episodes,
      peakN: peak,
      transfer: modal / initial,
      sixth: energies[5] / initial,
      loss: lost / initial,
      largestGain,
      balanceError,
      forceError,
      shares: energies.map((e) => e / modal),
    },
  };
}
if (import.meta.main) {
  const run = simulateContact;
  const rows = [];
  for (const position of [0.5, 0.22])
    for (const speed of [0.1, 1, 3])
      for (const rate of [44100, 48000, 96000]) {
        const c = { position, speed, rate };
        const point = run(c).metrics;
        const finite = run({ ...c, width: 0.09, damp: true }).metrics;
        const impulse = run({ ...c, width: 0.09, damp: true, impulse: true }).metrics;
        const reduced = run({ ...c, width: 0.09, damp: true, iterations: 12 }).metrics;
        // Distance of unit-energy amplitude vectors, independent of loudness.
        const distance = Math.hypot(
          ...finite.shares.map((s, i) => Math.sqrt(s) - Math.sqrt(impulse.shares[i])),
        );
        assert.ok(point.balanceError < 1e-12 && point.forceError < 1e-9);
        assert.ok(finite.balanceError < 1e-11 && finite.largestGain < 1e-12 && finite.loss > 0);
        assert.ok(distance > 0.08);
        if (position === 0.5) assert.ok(finite.sixth < 1e-25 && impulse.sixth < 1e-25);
        if (rate === 48000) {
          const baseline = position === 0.5 ? [0.3285, 0.4701, 0.5183] : [0.6787, 0.7002, 0.7634];
          assert.ok(Math.abs(baseline[[0.1, 1, 3].indexOf(speed)] - point.transfer) < 0.0001);
          const extended = { ...c, width: 0.09, damp: true, seconds: 0.65 };
          const take = run(extended);
          assert.deepEqual(take.samples, run(extended).samples);
          compare(
            'impact-' + position + '-' + speed,
            rate,
            take.samples,
            run({ ...extended, impulse: true }).samples,
          );
        }
        rows.push({
          ...c,
          point,
          finite,
          impulse,
          shortSolve: { forceError: reduced.forceError, balanceError: reduced.balanceError },
          distance,
        });
      }
  for (const position of [0.5, 0.22]) {
    const at = rows.filter((r) => r.rate === 48000 && r.position === position);
    assert.ok(
      at[0].finite.firstMs > at[1].finite.firstMs && at[1].finite.firstMs > at[2].finite.firstMs,
    );
    assert.ok(Math.abs(at[0].impulse.shares[0] - at[2].impulse.shares[0]) < 1e-12);
    console.table(
      at.map((r) => [
        r.position,
        r.speed,
        r.point.transfer,
        r.finite.firstMs,
        r.finite.peakN,
        r.finite.transfer,
        r.distance,
      ]),
    );
  }
  save('contact', rows);
  console.log('PASS');
}
