// Run from the root of a Manifold checkout at 0a35ebd4.
import { pathToFileURL } from 'node:url';
const { createEffect, controlValue, formantFilter, pitchSyncMangler } = await import(
  pathToFileURL('packages/manifold/index.js')
);
const { renderDevice } = await import(pathToFileURL('packages/manifold/headless.js'));
import assert from 'node:assert/strict';
import { writeFileSync } from 'node:fs';
const sr = 48000,
  n = sr / 2,
  N = sr / 4;
const rms = (x) => Math.sqrt(x.reduce((s, v) => s + v * v, 0) / x.length);
const db = (x) => 20 * Math.log10(Math.max(x, 1e-12));
async function run(d, input) {
  const { outputs, stats } = await renderDevice(d, {
    input: [input, input],
    seconds: n / sr,
    sampleRate: sr,
    notes: [],
  });
  assert.equal(stats.nanCount + stats.infCount + stats.clippingSamples, 0);
  return outputs[0];
}
function source(vowel) {
  const d = createEffect({ id: 'formant', name: 'Formant' });
  const f = d.add('filter', formantFilter, {
    vowel,
    resonance: 6,
    drive: 1,
    mix: 1,
  });
  d.chain(d.inputs.audio, f, d.outputs.audio);
  return d;
}
function excitation(hz) {
  // Band-limit the saw below 8 kHz. Pitch and formant targets are independent.
  const x = new Float32Array(n);
  for (let k = 1; hz * k < 8000; k++)
    for (let i = 0; i < n; i++) x[i] += (0.17 * Math.sin((2 * Math.PI * i * hz * k) / sr)) / k;
  return x;
}
function shift(hz, sourceHz) {
  const d = createEffect({ id: 'psola', name: 'Pitch test' });
  const m = d.add('grains', pitchSyncMangler, {
    pitchSemitones: 12 * Math.log2(hz / 120),
    formantShift: 0,
    mix: 1,
  });
  if (sourceHz > 0) {
    const c = d.add('pitch', controlValue, { value: sourceHz });
    d.connect(c.outputs.out, m.inputs.detectedHz);
  }
  d.chain(d.inputs.audio, m, d.outputs.audio);
  return d;
}
function vector(input, hz) {
  const x = input.slice(-N);
  const energy = x.reduce((s, v) => s + v * v, 0);
  const powers = [];
  for (let k = 1; hz * k <= 4000; k++) {
    let c = 0,
      s = 0;
    for (let i = 0; i < x.length; i++) {
      const ph = (2 * Math.PI * hz * k * i) / sr;
      c += x[i] * Math.cos(ph);
      s += x[i] * Math.sin(ph);
    }
    powers.push(((s * s + c * c) * 2) / N / energy);
  }
  const lag = Math.round(sr / hz);
  let corr = 0;
  for (let i = lag; i < x.length; i++) corr += x[i] * x[i - lag];
  return {
    harmonics: powers.reduce((a, b) => a + b, 0),
    correlation: ((corr / energy) * N) / (N - lag),
    powers,
  };
}
const similarity = (a, b) =>
  a.powers.reduce((sum, p, i) => sum + Math.sqrt(p * b.powers[i]), 0) /
  Math.sqrt(a.harmonics * b.harmonics);
const rows = [];
for (const hz of [80, 100, 120, 140, 160, 180, 200, 220, 240]) {
  const direct = await Promise.all(
    [0, 2].map(async (v) => vector(await run(source(v), excitation(hz)), hz)),
  );
  for (const [index, vowel] of [0, 2].entries()) {
    const start = await run(source(vowel), excitation(120));
    const voice = vector(await run(shift(hz, 120), start), hz);
    const own = similarity(voice, direct[index]),
      other = similarity(voice, direct[1 - index]);
    assert(Number.isFinite(own + other));
    rows.push({
      hz,
      vowel,
      direct: direct[index].correlation,
      shifted: voice.correlation,
      onGrid: voice.harmonics,
      own,
      other,
      correct: own > other,
    });
  }
}
// Zero detected pitch requests a 160 Hz fallback inside the pitch shifter.
// Test what that actually does to a noise-only window. Use an explicit
// unvoiced route to preserve noise rather than promising automatic detection.
let state = 91,
  last = 0;
const air = Float32Array.from({ length: n }, () => {
  state = (Math.imul(state, 1664525) + 1013904223) >>> 0;
  const x = state / 2147483648 - 1,
    y = 0.12 * (x - last);
  last = x;
  return y;
});
const wet = await run(shift(180, 0), air);
const delta = db(rms(air.map((x, i) => x - wet[i])) / rms(air));
const report = {
  rows,
  correct: rows.filter((x) => x.correct).length,
  noiseChangeDb: delta,
  noiseLag: {
    dry: vector(air, 240).correlation,
    shifted: vector(wet, 240).correlation,
  },
};
writeFileSync(new URL('vowel-study.json', import.meta.url), JSON.stringify(report, null, 2) + '\n');
console.log(report.correct, 'of', rows.length, delta, report.noiseLag);
