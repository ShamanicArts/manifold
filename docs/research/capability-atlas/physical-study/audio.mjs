// Optional stereo comparison exports. Raw measurements always precede level matching.
import { writeFileSync, mkdirSync } from 'node:fs';
import { join } from 'node:path';
export function power(x, lo = 0, hi = x.length) {
  let sum = 0;
  for (let i = lo; i < hi; i++) sum += x[i] * x[i];
  return sum / (hi - lo);
}
export function ac(x, lo = 0, hi = x.length) {
  let mean = 0;
  for (let i = lo; i < hi; i++) mean += x[i];
  mean /= hi - lo;
  return Math.sqrt(Math.max(0, power(x, lo, hi) - mean * mean));
}
export function compare(name, rate, left, right) {
  const dir = process.env.STUDY_AUDIO;
  if (!dir) return;
  mkdirSync(dir, { recursive: true });
  const n = Math.min(left.length, right.length);
  const b = Buffer.alloc(44 + n * 4);
  b.write('RIFF');
  b.writeUInt32LE(b.length - 8, 4);
  b.write('WAVEfmt ', 8);
  b.writeUInt32LE(16, 16);
  b.writeUInt16LE(1, 20);
  b.writeUInt16LE(2, 22);
  b.writeUInt32LE(rate, 24);
  b.writeUInt32LE(rate * 4, 28);
  b.writeUInt16LE(4, 32);
  b.writeUInt16LE(16, 34);
  b.write('data', 36);
  b.writeUInt32LE(n * 4, 40);
  const audio = [left, right].map((x) => {
    const mean = x.reduce((a, v) => a + v, 0) / x.length;
    const y = x.map((v, i) => (v - mean) * Math.min(1, (n - 1 - i) / (0.015 * rate)));
    const rms = Math.sqrt(power(y));
    if (!(rms > 0 && Number.isFinite(rms))) throw Error('invalid comparison');
    return y.map((v) => v / rms);
  });
  const peak = Math.max(...audio.map((x) => x.reduce((p, v) => Math.max(p, Math.abs(v)), 0)));
  const level = Math.min(0.14, 0.9 / peak);
  for (let i = 0; i < n; i++)
    for (let c = 0; c < 2; c++)
      b.writeInt16LE(Math.round(audio[c][i] * level * 32767), 44 + 4 * i + 2 * c);
  writeFileSync(join(dir, name + '.wav'), b);
}
export function save(name, report) {
  writeFileSync(
    name + '.json',
    JSON.stringify(
      report,
      (_, v) => {
        if (typeof v !== 'number') return v;
        if (!Number.isFinite(v)) throw Error('nonfinite measurement');
        return +v.toPrecision(9);
      },
      2,
    ) + '\n',
  );
}
