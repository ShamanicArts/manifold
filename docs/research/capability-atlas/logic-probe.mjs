// Run from the pinned repository root. The DC witness is numerical, never monitor it.
import assert from 'node:assert/strict';
import { pathToFileURL } from 'node:url';
const m = await import(pathToFileURL('packages/manifold/index.js'));
const { renderDevice } = await import(pathToFileURL('packages/manifold/headless.js'));

async function trace(build, seq = [], frames = 512, rate = 48000) {
  const d = m.createInstrument({ id: 'logic-probe', name: 'Logic probe' });
  let id = 0;
  function add(kind, params = {}, ports = {}) {
    const n = d.add('u' + id++, m[kind]).configure(params);
    for (const [key, wire] of Object.entries(ports)) d.connect(wire, n.inputs[key]);
    return n;
  }
  const cv = (value) => add('controlValue', { value }).outputs.out;
  const op = (operation, a, b, constant = 0) =>
    add('cvMath', { operation, constant }, b ? { a, b } : { a }).outputs.out;
  const input = (name) => {
    const n = add('controlValue');
    d.control(name, n.parameters.value, { min: -8, max: 8 });
    return n.outputs.out;
  };
  const probe = build({ add, cv, op, input, link: (from, to) => d.connect(from, to) });
  const dc = add('constant', { value: 1 }).outputs.out;
  const output = add('modulatedGain', { base: 1, depth: 0.5 }, { audio: dc, cv: probe });
  d.connect(output.outputs.out, d.outputs.audio);
  const automation = seq.map(([frame, control, value]) => ({ time: frame / rate, control, value }));
  const {
    outputs: [y],
  } = await renderDevice(JSON.parse(d.toProjectJson()), {
    seconds: frames / rate,
    sampleRate: rate,
    input: 'silence',
    notes: [],
    automation,
  });
  assert.ok(y.every(Number.isFinite));
  return y.map((v) => 2 * (v - 1));
}

const gates = [
  [0, 0],
  [0, 1],
  [1, 0],
  [1, 1],
];
const levels = gates.flatMap(([x, y], i) => [
  [97 * i, 'x', x],
  [97 * i, 'y', y],
]);
const indices = gates.map((_, i) => i * 97 + 41);
for (const [name, want] of Object.entries({
  AND: '0001',
  OR: '0111',
  XOR: '0110',
  NAND: '1110',
  SEL: '0101',
})) {
  const row = await trace(({ cv, op, input, add }) => {
    const a = input('x'),
      b = input('y');
    if (name === 'AND') return op(4, a, b);
    if (name === 'OR') return op(5, a, b);
    if (name === 'XOR') return op(1, op(5, a, b), op(4, a, b));
    if (name === 'NAND') return op(1, cv(1), op(2, a, b));
    return add('cvSelect', {}, { 'in-1': cv(0), 'in-2': cv(1), select: b }).outputs.out;
  }, levels);
  const got = indices.map((i) => row[i]).join('');
  console.log(name, got);
  assert.equal(got, want);
}
const spikes = [23, 47, 123, 129, 254, 382];
const pulses = spikes.flatMap((f) => [
  [f, 'g', 1],
  [f + 1, 'g', 0],
]);
const highs = (data) => Array.from(data, (v, i) => (v > 0.5 ? i : -1)).filter((i) => i >= 0);
for (const holdMs of [0, 1]) {
  const row = await trace(({ add, input }) => {
    const edge = add('edgeDetector', { holdMs }, { cv: input('g') });
    return add('edgeDetector', { holdMs: 0 }, { cv: edge.outputs.rise }).outputs.rise;
  }, pulses);
  console.log('doubled edge', holdMs, highs(row));
  if (holdMs === 0) assert.deepEqual(highs(row), spikes);
}
for (const v of [0.499, 0.5, 0.501]) {
  for (const kind of ['direct', 'shaped', 'edge', 'ramp']) {
    const y = await trace(
      ({ add, input, cv }) => {
        const g = input('g');
        if (kind === 'direct') return add('sampleHold', {}, { cv: cv(1), trigger: g }).outputs.out;
        if (kind === 'ramp') return add('ramp', { durationMs: 10 }, { trigger: g }).outputs.done;
        const e = add('edgeDetector', { threshold: 0.5 }, { cv: g }).outputs.rise;
        if (kind === 'edge') return e;
        return add('sampleHold', {}, { cv: cv(1), trigger: e }).outputs.out;
      },
      [
        [127, 'g', v],
        [128, 'g', 0],
      ],
      720,
    );
    console.log(
      'threshold',
      v,
      kind,
      y.findIndex((s) => s > 0.5),
    );
  }
}

for (const rate of [44100, 48000, 96000, 192000]) {
  const done = await trace(
    ({ add, cv }) => add('ramp', { durationMs: 1000 }, { trigger: cv(1) }).outputs.done,
    [],
    rate + 1024,
    rate,
  );
  console.log('one second', rate, highs(done));
}

const samples = [0, 1 / 16, 0.125, 0.25, 0.5, 0.75, 0.875, 0.9375, 0.9999, 1];
for (const offset of [0, -0.5 + 2 ** -20]) {
  const y = await trace(
    ({ add, input, op, cv }) => {
      const port = op(0, op(2, input('x'), null, 8), null, offset);
      const ports = { select: port };
      for (let i = 0; i < 8; i++) ports['in-' + (i + 1)] = cv(i / 8);
      return add('cvSelect', {}, ports).outputs.out;
    },
    samples.map((x, i) => [17 * i, 'x', x]),
  );
  console.log(
    'index',
    offset,
    samples.map((_, i) => 8 * y[i * 17 + 9]),
  );
}

// Test a full 8-way scan at 2^16 phase values using the actual Wasm graph.
// A 65536-sample ramp increment is exactly representable at this chosen rate.
for (const method of ['scaled', 'floor']) {
  const row = await trace(
    ({ add, cv, op }) => {
      const phase = add('ramp', { durationMs: 1000, mode: 2 }).outputs.out;
      const scaled = op(2, phase, null, 8);
      const ports = { select: method === 'floor' ? op(1, scaled, op(7, scaled, null, 1)) : scaled };
      for (let i = 0; i < 8; i++) ports['in-' + (i + 1)] = cv(i / 8);
      return add('cvSelect', {}, ports).outputs.out;
    },
    [],
    65536,
    65536,
  );
  let wrong = 0;
  const bins = Array(8).fill(0);
  for (let i = 0; i < 65536; i++) {
    const index = 8 * row[i];
    if (index !== Math.floor(i / 8192)) wrong++;
    bins[index]++;
  }
  console.log('phase bins', method, bins, 'wrong', wrong);
  if (method === 'floor') assert.equal(wrong, 0);
}

// Will two series holds on the same trigger retain the previous event?
for (const useFall of [false, true]) {
  const row = await trace(
    ({ add, input }) => {
      const v = input('x'),
        g = input('g');
      const first = add('sampleHold', {}, { cv: v, trigger: g });
      const next = useFall ? add('edgeDetector', {}, { cv: g }).outputs.fall : g;
      return add('sampleHold', {}, { cv: first.outputs.out, trigger: next }).outputs.out;
    },
    [0.25, 0.75, 0.5].flatMap((v, i) => [
      [i * 130, 'x', v],
      [i * 130 + 13, 'g', 1],
      [i * 130 + 52, 'g', 0],
    ]),
  );
  console.log(
    'serial holds',
    useFall ? 'fall' : 'same',
    [13, 52, 143, 182, 273, 312].map((i) => row[i]),
  );
}

// Two thresholds and a transparent latch. Equality at the lower threshold retains state.
const chatter = [0, 0.5, 0.6, 0.51, 0.49, 0.52, 0.48, 0.4, 0.39, 1, 0, 1, 0, 0.55, 0.65, 0.5, 0.36];
const tests = [...chatter];
let seed = 9;
for (let i = 0; i < 4096; i++) {
  seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0;
  tests.push((seed % 101) / 100);
}
for (const mode of [0, 1]) {
  const y = await trace(
    ({ add, input, op, cv }) => {
      const x = input('x');
      const above = (t) => add('edgeDetector', { threshold: t }, { cv: x }).outputs.state;
      const yes = above(0.6),
        no = op(1, cv(1), above(0.4));
      const write = op(5, yes, no);
      return add('sampleHold', { mode }, { cv: yes, trigger: write }).outputs.out;
    },
    tests.map((v, i) => [i, 'x', v]),
    tests.length,
  );
  let state = 0,
    errors = 0;
  for (let i = 0; i < tests.length; i++) {
    if (tests[i] >= 0.6) state = 1;
    else if (tests[i] < 0.4) state = 0;
    if (y[i] !== state) errors++;
  }
  console.log('hysteresis', mode, 'errors', errors, 'prefix', y.slice(0, chatter.length).join(''));
  if (mode === 1) assert.equal(errors, 0);
}

// A feedback register in this graph reads the preceding processing block.
// 1ms at 64 kHz is exactly 64 samples. Change only an upstream +0 automation cadence.
for (const stride of [128, 97, 64, 47, 1]) {
  const seq = [];
  for (let frame = 0; frame < 1024; frame += stride) seq.push([frame, 'zero', 0]);
  const row = await trace(
    ({ add, cv, op, input, link }) => {
      const gate = add('ramp', { durationMs: 1, mode: 2 }).outputs.done;
      const delayed = add('cvFeedback');
      const next = op(1, cv(1), delayed.outputs.out);
      const held = add('sampleHold', {}, { cv: next, trigger: gate });
      link(held.outputs.out, delayed.inputs.cv);
      return op(0, held.outputs.out, input('zero'));
    },
    seq,
    1024,
    64000,
  );
  console.log(
    'feedback step',
    stride,
    Array.from({ length: 16 }, (_, i) => row[64 * i + 63]).join(''),
  );
}

const shift = await trace(
  ({ add, input }) => {
    const g = input('g');
    const fall = add('edgeDetector', {}, { cv: g }).outputs.fall;
    const stage = (cv, trigger) => add('sampleHold', {}, { cv, trigger }).outputs.out;
    return stage(stage(stage(input('x'), g), fall), g);
  },
  [0.25, 0.75, 0.5].flatMap((v, i) => [
    [i * 130, 'x', v],
    [i * 130 + 13, 'g', 1],
    [i * 130 + 52, 'g', 0],
  ]),
);
const memory = [13, 52, 143, 182, 273, 312].map((i) => shift[i]);
console.log('registered', memory);
assert.deepEqual(memory, [0, 0, 0.25, 0.25, 0.75, 0.75]);
