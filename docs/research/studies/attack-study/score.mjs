// Measure the same physical sources used to build Dovetail plus controlled carriers.
// No audio dependency. The input is Manifold's IEEE float32 WAV, 24 kHz.
import assert from 'node:assert/strict';
import { readFileSync, writeFileSync } from 'node:fs';
const dir = process.argv[2],
  rate = 24000;
const settings = ['stretch', 'locked', 'narrow', 'mapped'];
const speeds = [67, 90, 100, 110, 150];
const fixtures = readFileSync(dir + '/fixtures.txt', 'utf8')
  .trim()
  .split('\n')
  .map((row) => {
    const [label, total, scale, ...points] = row.split(' ');
    const [kind, speed] = label.split('-');
    return {
      label,
      kind,
      speed: +speed || null,
      marks: points.map((s) => s.split(',').map(Number)),
      scale: +scale,
      total: +total,
    };
  });
assert.equal(fixtures.length, 59);
function read(name, frames = rate) {
  const bin = readFileSync(dir + '/' + name + '.wav');
  const count = bin.readUInt16LE(22);
  assert.equal(bin.readUInt16LE(20), 3);
  assert.equal(bin.readUInt16LE(34), 32);
  assert.equal(bin.readUInt32LE(24), rate);
  assert.equal(bin.length, 44 + 4 * count * frames);
  return Array.from({ length: count }, (_, c) =>
    Float64Array.from({ length: frames }, (_, n) => {
      const x = bin.readFloatLE(44 + 4 * (count * n + c));
      assert.ok(Number.isFinite(x));
      return x;
    }),
  );
}
const sq = (x) => x * x;
const mean = (x) => x.reduce((a, b) => a + b, 0) / x.length;
const rms = (x) => Math.sqrt(mean(x.map(sq)));
const abs = (x) => x.map(Math.abs);
function median(x) {
  if (!x.length) return null;
  const y = x.toSorted((a, b) => a - b);
  return (y[(x.length - 1) >> 1] + y[x.length >> 1]) / 2;
}
const p95 = (x) => x.toSorted((a, b) => a - b)[Math.ceil(0.95 * x.length) - 1] ?? null;
const peak = (x) => (x.length ? x.reduce((a, b) => Math.max(a, Math.abs(b)), 0) : null);
// Fourth finite difference suppresses smooth ringing. A centered 25-frame
// short-time norm pools closely spaced peaks within a broadband attack.
function novelty(x) {
  const sum = new Float64Array(x.length + 1);
  for (let i = 0; i < x.length; i++) {
    const d =
      (x[i - 2] ?? 0) - 4 * (x[i - 1] ?? 0) + 6 * x[i] - 4 * (x[i + 1] ?? 0) + (x[i + 2] ?? 0);
    sum[i + 1] = sum[i] + d * d;
  }
  return Float64Array.from(x, (_, i) =>
    Math.sqrt(Math.max(0, sum[Math.min(x.length, i + 13)] - sum[Math.max(0, i - 12)])),
  );
}
function detect(novel, target, threshold, radius = 1200) {
  const start = Math.max(0, target - radius),
    end = Math.min(novel.length - 4, target + radius);
  const found = [];
  let previous = -Infinity;
  for (let i = start; i < end; i++) {
    if (novel[i] < threshold) continue;
    // An 8ms quiet interval must separate two detections.
    if (i - previous > 192) found.push({ at: i, level: novel[i] });
    else if (novel[i] > found.at(-1).level) found[found.length - 1] = { at: i, level: novel[i] };
    previous = i;
  }
  return found.sort((a, b) => b.level - a.level);
}
function calibration() {
  const trial = (amp, lag) => {
    const x = new Float64Array(6000);
    x[3000] = 0.65;
    x[3000 + lag] = 0.65 * amp;
    const e = novelty(x);
    return detect(e, 3000, 0.2 * peak(e)).length;
  };
  assert.equal(trial(0, 360), 1);
  assert.equal(trial(0.5, 360), 2);
  assert.equal(trial(0.1, 360), 1);
  assert.equal(trial(0.5, 120), 1);
}
calibration();
function energy(x, a, b) {
  let e = 0;
  for (let i = a; i < b; i++) e += x[i] * x[i];
  return e;
}
const events = [];
const splitSources = [];
function splitMix(label, total, source) {
  const bed = label.replace('mix-', 'bed-'),
    hit = label.replace('mix-', 'hit-');
  const [bedIn] = read(bed, total),
    [hitIn] = read(hit, total);
  const maxReconstruction = peak(source.map((v, i) => v - bedIn[i] - 0.74 * hitIn[i]));
  assert.ok(maxReconstruction < 1e-6);
  const [body] = read(bed + '-stretch'),
    [guarded] = read(bed + '-locked');
  const [attack] = read(hit + '-locked');
  const result = body.map((x, i) => x + 0.74 * attack[i]);
  assert.ok(peak(result) < 1);
  const bytes = readFileSync(dir + '/' + label + '-stretch.wav');
  for (let i = 0; i < result.length; i++) bytes.writeFloatLE(result[i], 44 + i * 4);
  writeFileSync(dir + '/' + label + '-split.wav', bytes);
  splitSources.push({
    label,
    maxReconstruction,
    bedRelativeChange: rms(body.map((x, i) => x - guarded[i])) / rms(body),
  });
  return read(label + '-split')[0];
}
for (const { label, kind, speed, total, marks, scale } of fixtures) {
  if (['pilot', 'null', 'bed', 'edge'].includes(kind)) continue;
  const [source] = read(label, total);
  const reference = novelty(source);
  const audio = Object.fromEntries(settings.map((mode) => [mode, read(label + '-' + mode)[0]]));
  if (kind === 'mix') audio.split = splitMix(label, total, source);
  const scores = Object.fromEntries(Object.keys(audio).map((mode) => [mode, novelty(audio[mode])]));
  for (const [original, target] of marks) {
    const clean = peak(reference.slice(Math.max(0, original - 100), original + 200));
    const mapped = peak(scores.mapped.slice(Math.max(0, target - 100), target + 250));
    // Use the weaker of the dry source and its mapped-rate control so the
    // common threshold survives both expansion and compression.
    const strength = Math.min(scale * clean, mapped);
    const dryCount = detect(reference, original, 0.2 * clean).length;
    assert.equal(dryCount, 1, label + ' input ' + original);
    for (const mode of Object.keys(audio)) {
      const detections = [0.12, 0.2, 0.3].map((f) => detect(scores[mode], target, f * strength));
      const found = detections[1];
      const before =
        kind === 'hit'
          ? energy(audio[mode], target - 240, target) / energy(source, original, original + 240)
          : null;
      events.push({
        label,
        kind,
        speed,
        target,
        mode,
        offsets: found.map((d) => d.at - target),
        counts: detections.map((d) => d.length),
        before,
      });
    }
  }
}
const summary = (filter) => {
  const rows = events.filter(filter);
  const errors = abs(rows.flatMap((r) => r.offsets.slice(0, 1)));
  const off = rows.filter((r) => r.before !== null).map((r) => r.before);
  const countStats = (i) => ({
    doubled: rows.filter((r) => r.counts[i] > 1).length,
    missed: rows.filter((r) => r.counts[i] === 0).length,
  });
  return {
    targets: rows.length,
    ...countStats(1),
    at12: countStats(0),
    at30: countStats(2),
    medianFrames: median(errors),
    worstFrames: peak(errors),
    ...(off.length ? { meanPreEnergy: mean(off), worstPreEnergy: peak(off) } : {}),
  };
};
const attacks = {};
for (const cat of ['bodies', 'hit', 'mix']) {
  const select = (r) => (cat === 'bodies' ? !r.speed : r.kind === cat);
  const variants = cat === 'mix' ? [...settings, 'split'] : settings;
  attacks[cat] = Object.fromEntries(
    variants.map((mode) => [mode, summary((r) => select(r) && r.mode === mode)]),
  );
  if (cat !== 'bodies')
    for (const speed of speeds)
      attacks[cat][speed] = Object.fromEntries(
        variants.map((mode) => [
          mode,
          summary((r) => select(r) && r.speed === speed && r.mode === mode),
        ]),
      );
}
const bodyOffsets = events
  .filter((r) => !r.speed)
  .map(({ label, target, mode, offsets }) => ({ label, target, mode, offsets }));

// A second, independently anchored estimator is possible on isolated hits.
// Time the first .12 full-scale crossing, 20% of the known .6 impulse.
const onsets = {};
for (const mode of settings) {
  const errs = [];
  for (const f of fixtures.filter((x) => x.kind === 'hit')) {
    const [x] = read(f.label + '-' + mode);
    for (const [, target] of f.marks) {
      const offset = x.slice(target - 1200, target + 1200).findIndex((v) => Math.abs(v) >= 0.12);
      if (offset >= 0) errs.push(offset - 1200);
    }
  }
  onsets[mode] = {
    detected: errs.length,
    medianFrames: median(abs(errs)),
    worstFrames: peak(errs),
  };
}

// Interchannel phase is an angle, independent of common pitch shift. Use a
// band-limited analytic signal so the reference tracks the moving carrier.
const tau = 2 * Math.PI,
  theta = 0.73,
  half = 120;
const kernel = [];
for (let lag = 1; lag <= half; lag += 2) {
  const a = (lag * Math.PI) / half;
  const weight = 0.42 + 0.5 * Math.cos(a) + 0.08 * Math.cos(2 * a);
  kernel.push((2 * weight) / (Math.PI * lag));
}
function quadrature(x) {
  const y = new Float64Array(x.length);
  for (let i = half; i < x.length - half; i++) {
    let sum = 0;
    for (let j = 0; j < kernel.length; j++) {
      const k = 2 * j + 1;
      sum += kernel[j] * (x[i - k] - x[i + k]);
    }
    y[i] = sum;
  }
  return y;
}
function analyze([l, r], f) {
  const q = quadrature(l),
    s = quadrature(r),
    angles = [],
    cents = [],
    internal = [],
    free = [];
  let skipped = 0,
    xy = 0,
    xx = 0,
    yy = 0,
    sx = 0,
    sy = 0;
  const margin = 2000;
  const end = rate - margin;
  for (let n = margin; n < end; n++) {
    sx += l[n];
    sy += r[n];
    xx += sq(l[n]);
    yy += sq(r[n]);
    xy += l[n] * r[n];
    if (Math.hypot(l[n], q[n]) < 0.05 * 0.48 || Math.hypot(r[n], s[n]) < 0.05 * 0.3) {
      skipped++;
      continue;
    }
    const cross = s[n] * l[n] - q[n] * r[n],
      dot = l[n] * r[n] + q[n] * s[n];
    const phase = Math.atan2(cross, dot) - theta;
    angles.push((Math.atan2(Math.sin(phase), Math.cos(phase)) * 360) / tau);
    const step = Math.atan2(
      q[n + 1] * l[n - 1] - l[n + 1] * q[n - 1],
      l[n + 1] * l[n - 1] + q[n + 1] * q[n - 1],
    );
    const freq = Math.abs((step * rate) / (2 * tau));
    if (freq < 1) continue;
    const cent = 1200 * Math.log2(freq / 829);
    cents.push(cent);
    // Compare identical time masks across all modes. Omit the 312-frame
    // fade and pad the mask by the FIR half-length at the current ratio.
    const space = Math.min(...f.marks.map(([a]) => Math.abs((n * f.speed) / 100 - a)));
    if (space < 896 - (half * f.speed) / 100) internal.push(cent);
    if (space > 1208 + (half * f.speed) / 100) free.push(cent);
  }
  const count = end - margin;
  const correlation =
    (xy - (sx * sy) / count) / Math.sqrt((xx - (sx * sx) / count) * (yy - (sy * sy) / count));
  return {
    skipped,
    count,
    rmsDegrees: rms(angles),
    p95Degrees: p95(abs(angles)),
    worstDegrees: peak(angles),
    correlation,
    medianInsideCents: median(internal),
    medianOutsideCents: median(free),
    above50Cents: abs(cents).filter((c) => c > 50).length / cents.length,
  };
}
const stereo = {};
for (const f of fixtures.filter((x) => x.kind === 'pilot')) {
  const report = (stereo[f.speed] = {});
  for (const mode of settings) {
    const [a, b] = read('null-' + f.speed + '-' + mode);
    const nullPeak = peak(a.map((v, i) => v + b[i]));
    assert.equal(nullPeak, 0);
    assert.ok(peak(a) > 0.25);
    report[mode] = { ...analyze(read(f.label + '-' + mode), f), nullPeak };
  }
}
const calibrationPilot = fixtures.find((x) => x.label === 'pilot-100');
const pair = read('pilot-100');
const dry = analyze(pair, calibrationPilot);
assert.ok(dry.rmsDegrees < 0.01);
const altered = analyze(
  [pair[0], pair[1].map((_, i) => pair[1][Math.max(0, i - 1)])],
  calibrationPilot,
);
const expected = (360 * 829) / rate;
assert.ok(Math.abs(altered.rmsDegrees - expected) < 0.01);
// A random source exposes low fade-in gain and incorrect terminal grain
// picks even at 1:1 where the matched sine can hide both.
const edge = {};
const [noise] = read('edge');
for (const mode of settings) {
  const [out] = read('edge-' + mode);
  const err = out.map((v, i) => v - noise[i]);
  let firstTail = -1,
    lastHead = -1;
  for (let i = 0; i < rate; i++) {
    if (Math.abs(err[i]) < 1e-6) continue;
    if (i < rate / 2) lastHead = i;
    else if (firstTail < 0) firstTail = i;
  }
  edge[mode] = {
    firstSample: out[0],
    lastHead,
    firstTail,
    first512Rms: rms(err.slice(0, 512)),
    afterStartupPeak: peak(err.slice(512)),
    middlePeak: peak(err.slice(1024, rate - 1024)),
    last512Rms: rms(err.slice(-512)),
  };
}
assert.equal(edge.mapped.lastHead, -1);
assert.ok(edge.locked.last512Rms < 1e-6);
assert.equal(attacks.bodies.mapped.missed, 0);
assert.equal(attacks.bodies.mapped.doubled, 0);
assert.equal(attacks.mix.locked.doubled, 0);
assert.equal(attacks.mix.locked.missed, 0);
assert.equal(onsets.locked.detected, 75);
assert.ok(onsets.locked.worstFrames <= 1);
for (const speed of speeds) {
  assert.ok(stereo[speed].locked.rmsDegrees < 0.01);
  assert.ok(stereo[speed].stretch.rmsDegrees < 0.01);
}
const results = {
  attacks,
  onsets,
  bodyOffsets,
  stereo,
  edge,
  splitSources,
  phaseCheck: { dry: dry.rmsDegrees, delayed: altered.rmsDegrees, expected },
};
console.log(JSON.stringify(results, (_, x) => (typeof x === 'number' ? +x.toPrecision(9) : x), 2));
