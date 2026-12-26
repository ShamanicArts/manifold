// Run from repo root with node <path>/vocoder-probe.mjs. Node built-ins only.
// Diagnostic arrays stay in memory. No speech, music, models or exported audio.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { pathToFileURL } from 'node:url';
import { createHash } from 'node:crypto';
const file = name => readFileSync('packages/manifold/runtime/' + name + '.wasm');
const pack = file('packs/manifold-spectral');
const sha = b => createHash('sha256').update(b).digest('hex');
console.log({ node: process.version, spectral: sha(pack), core: sha(file('manifold')) });
const { instance } = await WebAssembly.instantiate(pack, {});
const m = instance.exports;
const id = new TextEncoder().encode('manifold/vocoder');
const rate = 48000, maxFrames = 256;
const view = (ptr, n) => {
  assert.ok(ptr > 0);
  return new Float32Array(m.memory.buffer, ptr, n);
};
const zeros = () => 0;
const sine = (hz, a = 0.2, sr = rate) => i => a * Math.sin(2 * Math.PI * i * hz / sr);
const bipolar = f => i => -f(i);
const centers = sr => Array.from({ length: 20 }, (_, i) =>
  90 * (Math.min(10000, sr * 0.42) / 90) ** (i / 19));
const db = (x, ref = 1) => 20 * Math.log10(x / ref);
const rms = (x, start = 0, end = x.length) => {
  let e = 0;
  for (let i = start; i < end; ++i) e += x[i] ** 2;
  return Math.sqrt(e / (end - start));
};
const peakDiff = (x, y, from = 0, to = x.length) => {
  let peak = 0;
  for (let i = from; i < to; ++i) peak = Math.max(peak, Math.abs(x[i] - y[i]));
  return peak;
};
const fmt = (...xs) => xs.map(x => Number(x.toPrecision(7)));
const names = ['shift', 'attack', 'release', 'bw', 'sib', 'level', 'mix'];
function render({ carrier = zeros, mod = zeros, sr = rate, frames = 14400,
  block = 128, p = {}, edits = [], report = false } = {}) {
  const ptr = m.manifold_node_buffer(id.length);
  new Uint8Array(m.memory.buffer, ptr, id.length).set(id);
  const h = m.manifold_node_create(ptr, id.length, 0, 0, sr, maxFrames);
  assert.ok(h > 0);
  const set = params => {
    for (const [key, value] of Object.entries(params)) {
      const n = names.indexOf(key);
      assert.ok(n >= 0);
      assert.equal(m.manifold_node_set_parameter(h, n, value), 1);
    }
  };
  if (report) console.log('defaults', fmt(...names.map((_, i) =>
    m.manifold_node_parameter_target(h, i))), 'latency', m.manifold_node_latency(h), 'tail', m.manifold_node_tail(h));
  set(p);
  m.manifold_node_reset(h);
  const out = [new Float32Array(frames), new Float32Array(frames)];
  let event = 0;
  for (let start = 0; start < frames;) {
    while (edits[event]?.[0] === start) set(edits[event++][1]);
    const n = Math.min(block, (edits[event]?.[0] ?? frames) - start);
    assert.ok(n > 0 && n <= maxFrames);
    for (let port = 0; port < 2; port++) {
      const src = port ? mod : carrier;
      for (let ch = 0; ch < 2; ch++) {
        const signal = Array.isArray(src) ? src[ch] : src;
        const input = view(m.manifold_node_input_ptr(h, port, ch), n);
        for (let i = 0; i < n; i++) input[i] = signal(start + i);
      }
    }
    assert.equal(m.manifold_node_process(h, n), 1);
    for (let ch = 0; ch < 2; ch++) {
      out[ch].set(view(m.manifold_node_output_ptr(h, 0, ch), n), start);
    }
    start += n;
  }
  m.manifold_node_destroy(h);
  assert.ok(out.every(x => x.every(Number.isFinite)));
  return out;
}
const tone = sine(1000), high = sine(8000);
for (const [label, carrier, mod, p] of [
  ['carrier only', tone, zeros, {}],
  ['same', tone, tone, { sib: 0 }],
  ['left mod', tone, [tone, zeros], { sib: 0 }],
  ['anti mod', tone, [tone, bipolar(tone)], {}],
  ['left carrier', [tone, zeros], tone, { sib: 0 }],
  ['anti carrier', [tone, bipolar(tone)], tone, { sib: 0 }],
  ['no carrier 1k', zeros, tone, {}],
  ['no carrier 8k', zeros, high, {}],
  ['muted level 8k', tone, high, { level: 0 }],
  ['muted all 8k', tone, high, { level: 0, sib: 0 }],
  ['dry', tone, high, { mix: 0 }],
]) {
  const [l, r] = render({ carrier, mod, p, report: label === 'carrier only' });
  console.log('route', label, 'L R RMS, peak L-R', fmt(rms(l, 9600), rms(r, 9600), peakDiff(l, r, 9600)));
}
// Diagonal and off-diagonal transfer through the whole bank. Left is matching,
// right is the next higher channel. In each run all 20 bands are active.
const g = centers(rate);
console.log('centres', fmt(...g));
for (const bw of [0.3, 1, 2.5]) {
  const diagonal = [], adjacent = [];
  for (let k = 0; k < g.length; k++) {
    const f = g[k], a = sine(f, 0.1);
    const [l, r] = render({ carrier: [a, sine(g[k + 1] ?? f, 0.1)], mod: a, p: { bw, sib: 0 } });
    diagonal.push(rms(l, 9600));
    if (k < 19) adjacent.push(db(rms(r, 9600), rms(l, 9600)));
  }
  const mid = Math.sqrt(g[9] * g[10]);
  const x = sine(mid, 0.1);
  const valley = rms(render({ carrier: x, mod: x, p: { bw, sib: 0 } })[0], 9600);
  console.log('grid', bw, 'min/max diagonal, k9 diagonal, midpoint relative dB',
    fmt(Math.min(...diagonal), Math.max(...diagonal), diagonal[9], db(valley, diagonal[9])),
    'next dB min/max/k9', fmt(Math.min(...adjacent), Math.max(...adjacent), adjacent[9]));
}
for (const shift of [-12, 0, 12]) {
  for (const factor of [0.5, 1, 2]) {
    const f = g[9];
    const [y] = render({ carrier: sine(f * factor, 0.1), mod: sine(f, 0.1), p: { shift, sib: 0 } });
    console.log('shift, carrier ratio, RMS', shift, factor, ...fmt(rms(y, 9600)));
  }
}

// For equal carrier/mod tones and stationary followers, each complex path
// contributes the product |H| * H, where H is the two-section filter.
function diagonalModel(freq, bw) {
  const w = 2 * Math.PI * freq / rate, q = 4.6 / bw;
  let re = 0, im = 0, magnitudes = 0;
  for (const f of g) {
    const w0 = 2 * Math.PI * f / rate;
    const a = Math.cos(w) - Math.cos(w0);
    const b = Math.sin(w0) * Math.sin(w) / (2 * q);
    const x = b * b / (a * a + b * b), y = a * b / (a * a + b * b);
    const gain = x * x + y * y;
    re += (x * x - y * y) * gain;
    im += 2 * x * y * gain;
    magnitudes += gain * gain;
  }
  return [Math.hypot(re, im), magnitudes];
}
for (const bw of [0.3, 1, 2.5]) {
  const peak = diagonalModel(g[9], bw);
  const valley = diagonalModel(Math.sqrt(g[9] * g[10]), bw);
  console.log('predicted midpoint dB with / without phase', bw,
    fmt(...peak.map((x, i) => db(valley[i], x))));
}
// Step response of the complete wet signal, including filters and detector.
// Report RMS bins (one 1 kHz cycle, or one 200 Hz cycle per 5 ms for the low probe).
for (const [hz, attack, release] of [[1000, 8, 45], [1000, 1, 5], [1000, 80, 400], [200, 8, 45]]) {
  const source = sine(hz, 0.06);
  const srms = hz === 200 ? 5 : 1;
  const carrier = source, mod = i => i < 48000 ? source(i) : 0;
  const [y] = render({ carrier, mod, p: { sib: 0, attack, release }, frames: 96000 });
  const ref = rms(y, 43200, 48000);
  const bins = Array.from({ length: 2000 / srms }, (_, i) =>
    rms(y, i * 48 * srms, (i + 1) * 48 * srms) / ref);
  const first = bins.findIndex(x => x >= 1 - Math.exp(-1));
  const last = bins.slice(1000 / srms).findIndex(x => x <= Math.exp(-1));
  console.log('wet', { hz, attack, release, binMs: srms, t63ms: first * srms, t37ms: last * srms });
}
// Change just the call partition, including over a silent modulator with nonzero carrier.
for (const scenario of ['steady', 'silent wet-to-dry', 'moving shift', 'release under dry']) {
  const config = { carrier: tone, mod: tone, p: { sib: 0 }, frames: 14400 };
  if (scenario === 'silent wet-to-dry') Object.assign(config, { mod: zeros, edits: [[4813, { mix: 0 }]] });
  if (scenario === 'moving shift') config.edits = [[4813, { shift: 12 }]];
  if (scenario === 'release under dry') {
    config.mod = i => i < 12000 ? tone(i) : 0;
    config.edits = [[12000, { mix: 0 }], [108000, { mix: 1 }]];
    config.p.release = 400;
    config.frames = 132000;
  }
  const [a] = render({ ...config, block: 128 });
  const [b] = render({ ...config, block: 127 });
  console.log('block 128 vs 127', scenario, 'peak difference', peakDiff(a, b));
  if (scenario === 'silent wet-to-dry') {
    console.log('transition from', a[4812], 'to', a[4813], 'carrier', tone(4813));
  }
  if (scenario === 'release under dry') {
    const [continuous] = render({ ...config, edits: [] });
    console.log('return from dry / continuously wet RMS',
      fmt(rms(a, 120000), rms(continuous, 120000), db(rms(a, 120000), rms(continuous, 120000))));
  }
}
// Does an unwired modulator use the carrier in the public Device graph?
const { createEffect, vocoder } = await import(pathToFileURL('packages/manifold/index.js'));
const { renderDevice } = await import(pathToFileURL('packages/manifold/headless.js'));
for (const self of [false, true]) {
  const fx = createEffect({ id: 'channel-test', name: 'Channel test' });
  const v = fx.add('v', vocoder).configure({ sibilance: 0 });
  fx.connect(fx.inputs.audio, v.inputs.carrier);
  if (self) fx.connect(fx.inputs.audio, v.inputs.modulator);
  fx.connect(v.outputs.out, fx.outputs.audio);
  const src = Float32Array.from({ length: 14400 }, (_, i) => tone(i));
  const { outputs: [y] } = await renderDevice(fx, {
    sampleRate: rate, input: [src, src], seconds: 0.3, notes: [],
  });
  assert.ok(y.every(Number.isFinite));
  console.log(self ? 'explicit self' : 'unwired mod', ...fmt(rms(y, 9600)));
}

// Synthetic source-filter contrasts, not recordings. All carriers and modulators
// here are deterministic and RMS-matched. This tests transfer, not word scores.
function normalized(f, target) {
  const cycle = Float32Array.from({ length: 480 }, (_, i) => f(i));
  const scale = target / rms(cycle);
  return i => cycle[i % cycle.length] * scale;
}
function comb(gain, target = 0.10) {
  return normalized(i => {
    let sum = 0;
    for (let k = 1; k <= 40; k++) {
      sum += gain(k * 100) * Math.sin(2 * Math.PI * k * i / 480 + Math.PI * k * (k - 1) / 40);
    }
    return sum;
  }, target);
}
const twoPeaks = (a, b) => comb(f =>
  Math.exp(-0.5 * ((f - a) / 95) ** 2) + 0.8 * Math.exp(-0.5 * ((f - b) / 160) ** 2));
function component(x, f) {
  let c = 0, s = 0;
  for (let i = 9600; i < 14400; ++i) {
    c += x[i] * Math.cos(2 * Math.PI * f * i / rate);
    s += x[i] * Math.sin(2 * Math.PI * f * i / rate);
  }
  return (c * c + s * s) * 2 / 4800 ** 2;
}
for (const [kind, carrier] of [
  ['single', normalized(sine(500), 0.10)], ['flat', comb(() => 1)], ['tilted', comb(f => 100 / f)],
]) {
  for (const centers of [[500, 2300], [800, 1200]]) {
    const mod = twoPeaks(...centers);
    const [y] = render({ carrier, mod, p: { sib: 0 } });
    const bins = [500, 800, 1200, 2300].map(f => {
      let e = 0;
      for (const df of [-100, 0, 100]) e += component(y, f + df);
      return Math.sqrt(e);
    });
    console.log('profile', kind, centers, 'output rms, window levels dB re total',
      fmt(rms(y, 9600), ...bins.map(b => db(b, rms(y, 9600)))));
  }
}
// Burst with a high-frequency tilt from first-differenced uniform noise.
let seed = 771;
const random = Float32Array.from({ length: 14401 }, () => {
  seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0;
  return seed / 2147483648 - 1;
});
const hiss = i => i >= 9600 && i < 12000 ? 0.10 * (random[i + 1] - random[i]) : 0;
for (const sib of [0, 0.25, 1]) {
  const [y] = render({ carrier: zeros, mod: hiss, p: { sib } });
  console.log('noise-only burst', sib, fmt(rms(y, 9600, 12000)));
}
// Compare carrier retuning near the synthesis-bank ceiling. At 32 kHz, k=18,19
// both target 14,080 Hz at +12. At 48 kHz they remain separate.
for (const sr of [32000, 48000]) {
  for (const k of [18, 19]) {
    const f = centers(sr)[k];
    const [y] = render({ carrier: sine(14080, 0.1, sr), mod: sine(f, 0.1, sr),
      p: { shift: 12, sib: 0 }, sr, frames: sr / 2 });
    console.log('ceiling', sr, k, ...fmt(f, rms(y, 0.4 * sr)));
  }
}
// Repeat dry-return history using the public effect. The carrier is a generated
// sine oscillator, so the external modulator can stop while the carrier continues.
const { sineOscillator } = await import(pathToFileURL('packages/manifold/index.js'));
for (const dry of [false, true]) {
  const fx = createEffect({ id: 'history-test', name: 'History test' });
  const v = fx.add('v', vocoder).configure({ releaseMs: 400, sibilance: 0, mix: 1 });
  const osc = fx.add('carrier', sineOscillator).configure({ frequency: 1000, level: 0.2 });
  fx.connect(osc.outputs.out, v.inputs.carrier);
  fx.connect(fx.inputs.audio, v.inputs.modulator);
  fx.connect(v.outputs.out, fx.outputs.audio);
  fx.control('wet', v.parameters.mix, { min: 0, max: 1 });
  const src = Float32Array.from({ length: 132000 }, (_, i) => i < 12000 ? tone(i) : 0);
  const { outputs: [y] } = await renderDevice(fx, {
    sampleRate: rate, input: [src, src], seconds: 2.75, notes: [],
    automation: [{ time: 0.25, control: 'wet', value: dry ? 0 : 1 },
                 { time: 2.25, control: 'wet', value: 1 }],
  });
  assert.ok(y.every(Number.isFinite));
  console.log('graph history', dry ? 'dry-return' : 'control', ...fmt(rms(y, 120000)));
}

// Silent modulator, sustained oscillator, wet to dry near a carrier crest.
// Reference trial changes at the same frame but is dry throughout.
const traces = [];
for (const wet of [0, 1]) {
  const fx = createEffect({ id: 'transition-test', name: 'Transition test' });
  const v = fx.add('v', vocoder).configure({ sibilance: 0, mix: wet });
  const osc = fx.add('carrier', sineOscillator).configure({ frequency: 1000, level: 0.2 });
  fx.connect(osc.outputs.out, v.inputs.carrier);
  fx.connect(fx.inputs.audio, v.inputs.modulator);
  fx.connect(v.outputs.out, fx.outputs.audio);
  fx.control('wet', v.parameters.mix, { min: 0, max: 1, default: wet });
  const { outputs: [y] } = await renderDevice(fx, {
    sampleRate: rate, input: 'silence', seconds: 0.2, notes: [],
    automation: [{ time: 4813 / rate, control: 'wet', value: 0 }],
  });
  traces.push(y);
}
console.log('graph sample 4812..4814, always dry vs switched',
  traces.map(x => fmt(...x.slice(4812, 4815))));

// Stop BOTH inputs at 0.5 s. A sustained carrier changes the tail question.
for (const [hz, bw] of [[90, 0.3], [90, 1], [1000, 1]]) {
  const x = sine(hz, 0.2), stop = 24000, gate = i => i < stop ? x(i) : 0;
  const [y] = render({ carrier: gate, mod: gate, p: { sib: 0, bw }, frames: 120000 });
  const tail = y.subarray(stop);
  console.log('both off', hz, bw, 'rms first 10 ms', ...fmt(rms(tail, 0, 480)),
    'last tail offsets above 1e-4, 1e-6', [1e-4, 1e-6].map(t => tail.findLastIndex(v => Math.abs(v) > t)));
}
