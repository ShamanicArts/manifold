// O17. Pressure ramp, vent motion, slur history, closure and recovery.
import assert from 'node:assert/strict';
import { ReedBore } from './reed.mjs';
import { ac, compare, save } from './audio.mjs';
const rate = 48000;
const hz = rate / (4 * (66 + 0.5 / (Math.exp((2 * Math.PI * 4000) / rate) - 1)));
function render({
  vent = 0,
  reset = false,
  pressure = 0.46,
  ventAt = 22,
  post = false,
  closed = false,
} = {}) {
  const b = new ReedBore({ ventAt });
  let seed = 123,
    shut = 0;
  const x = new Float64Array(rate * 2);
  const mouth = new Float64Array(x.length);
  for (let i = 0; i < x.length; i++) {
    const t = i / rate;
    if (reset && i === 0.6 * rate) b.reset();
    seed = (Math.imul(1664525, seed) + 1013904223) >>> 0;
    const noise = 1e-5 * (seed / 2147483648 - 1);
    const shunt = vent * Math.max(0, Math.min(1, (t - 0.6) * 35, (1.23 - t) * 35));
    const tongue = closed && t >= 0.65 && t < 1;
    const blow =
      closed && t >= 0.65 && t < 1.16
        ? 1.38
        : pressure * Math.max(0, Math.min(1, t * 3, (2 - t) * 3));
    mouth[i] = blow;
    x[i] = b.tick(blow + (post ? 0 : noise), tongue ? 0 : 0.56, shunt) + (post ? noise : 0);
    if (i >= rate && i < Math.round(rate * 1.16) && b.closed) shut++;
    assert.ok(Number.isFinite(x[i]) && Math.abs(x[i]) < 3);
  }
  const band = (a, z, frequency) => {
    const first = Math.round(a * rate),
      n = Math.round((z - a) * rate);
    let real = 0,
      imag = 0;
    for (let i = 0; i < n; i++) {
      const m = x[first + i] * (1 - Math.cos((2 * Math.PI * i) / n));
      const w = (2 * Math.PI * i * frequency) / rate;
      real += m * Math.cos(w);
      imag -= m * Math.sin(w);
    }
    return (2 * Math.hypot(real, imag)) / n;
  };
  function window(a, z) {
    const v = ac(x, Math.round(a * rate), Math.round(z * rate));
    const f1 = band(a, z, hz),
      f3 = band(a, z, 3 * hz);
    return { ac: v, f1, f3 };
  }
  const attacks = [];
  for (let i = 0; i + 960 <= x.length; i += 240) {
    if (ac(x, i, i + 960) > 0.05) attacks.push(i + 480);
  }
  const onset = attacks[0],
    end = attacks.at(-1);
  const metrics = {
    pre: window(0.46, 0.58),
    during: window(0.88, 1.13),
    after: window(1.36, 1.6),
    shutWindow: window(1.01, 1.15),
    closedFraction: shut / Math.round(rate * 0.16),
    onsetSeconds: onset === undefined ? null : onset / rate,
    upPressure: mouth[onset] ?? null,
    downPressure: mouth[end] ?? null,
    flowResidual: b.residual,
    ventPowerError: b.powerError,
  };
  assert.ok(b.residual < 1e-7 && b.powerError < 1e-12);
  return { x, metrics };
}
const report = { nominalHz: hz };
const tests = {
  straight: {},
  open: { vent: 0.6 },
  offset: { vent: 0.6, ventAt: 14 },
  restarted: { vent: 0.6, reset: true },
  closure: { closed: true },
  postNoise: { post: true },
  soft: { pressure: 0.24 },
  hard: { pressure: 0.69, vent: 0.6 },
};
const audio = {};
for (const [key, options] of Object.entries(tests)) {
  const { x, metrics } = render(options);
  report[key] = metrics;
  audio[key] = x;
  console.log(
    key,
    metrics.pre.f1,
    metrics.during.f1,
    metrics.during.f3,
    metrics.after.f3,
    metrics.upPressure,
    metrics.downPressure,
    metrics.closedFraction,
    metrics.shutWindow.ac,
  );
}
assert.deepEqual(audio.open, render(tests.open).x);
assert.ok(report.straight.during.f1 > 0.35 && report.open.pre.f1 > 0.35);
assert.ok(report.open.during.f3 > 0.35 && report.open.during.f1 < 0.01);
assert.ok(report.open.after.f3 > 0.35);
assert.ok(report.closure.shutWindow.ac < 0.001 && report.closure.closedFraction === 1);
assert.ok(report.closure.after.ac > 0.2);
assert.equal(report.soft.onsetSeconds, null);
assert.ok(report.open.upPressure > report.open.downPressure);
const residual = audio.open.map((v, i) => v - audio.restarted[i]);
report.restartAC = ac(residual, 0.6 * rate, 0.64 * rate);
assert.ok(report.restartAC > 0.02);
compare('reed-vent', rate, audio.straight, audio.open);
compare('reed-restart', rate, audio.open, audio.restarted);
compare('reed-closure', rate, audio.straight, audio.closure);
save('wind', report);
console.log('PASS');
