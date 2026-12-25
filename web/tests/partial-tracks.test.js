import assert from 'node:assert/strict';
import test from 'node:test';
import {
  controlValue,
  createInstrument,
  preparePartialTracks,
  sineBank,
  temporalResynth,
} from '../../packages/manifold/index.js';
import { renderDevice } from '../../packages/manifold/headless.js';

const fundamental = 220;
const point = (id, frequency, amplitude = 1) => ({ id, frequency, amplitude });
const crossing = [
  [point('up', 220), point('down', 880, 0.35)],
  [point('down', 220, 0.35), point('up', 880)],
];

test('a crossing in frequency and amplitude leaves trajectories in stable slots', () => {
  const frames = [
    [point(2, 220), point(1, 880, 0.1)],
    [point(1, 440, 0.4), point(2, 440, 0.8)],
    [point(2, 880, 0.1), point(1, 220)],
  ];
  const prepared = preparePartialTracks(frames, { fundamental });
  assert.deepEqual(prepared.ids, [1, 2]);
  assert.deepEqual(
    prepared.targets.map(({ values }) => values.slice(0, 2)),
    [
      [880, 0.1],
      [440, 0.4],
      [220, 1],
    ],
  );
  assert.deepEqual(
    prepared,
    preparePartialTracks(
      frames.map((frame) => frame.slice().reverse()),
      { fundamental },
    ),
  );
});

test('gaps occupy silent slots with log-frequency bridges and explicit pitch reference', () => {
  const { ids, targets } = preparePartialTracks(
    [[point('x', 220)], [], [point('x', 880), point(1, 700)], []],
    { fundamental: 110 },
  );
  assert.deepEqual(ids, [1, 'x']);
  assert.equal(targets[0].fundamental, 110);
  assert.deepEqual(targets[0].values.slice(0, 2), [700, 0]);
  assert.ok(Math.abs(targets[1].values[4] - 440) < 0.001);
  assert.equal(targets[1].values[5], 0);
  assert.deepEqual(targets[3].values, [700, 0, 0, 0, 880, 0, 0, 0]);
});

test('capacity is measured across the full table, including silent IDs', () => {
  const table = Array.from({ length: 32 }, (_, i) => [point(i, i + 220)]);
  assert.equal(preparePartialTracks(table, { fundamental }).ids.length, 32);
  const prepare = (frames) => preparePartialTracks(frames, { fundamental });
  assert.throws(() => prepare([...table, [point(32, 780)]]), /32/);
  assert.throws(() => prepare(Array(129).fill(table[0])), /128/);
  assert.throws(() => prepare([[point(1, 440), point(1, 880)]]), /Duplicate/);
  assert.throws(() => prepare([[point('', 440)]]), /track ID/);
  assert.throws(() => prepare([[point('x', Infinity)]]), /frequency/);
  assert.throws(() => prepare([[point('x', 440, -0.5)]]), /amplitude/);
  assert.throws(() => preparePartialTracks(table, { fundamental: 0 }), /fundamental/);
});

async function render(frames) {
  const d = createInstrument({ id: 'crossing', name: 'Crossing' });
  const scan = d.add('scan', controlValue, { value: 0.5 });
  const table = d.add('table', temporalResynth, { smooth: 1, contrast: 1, speed: 1 });
  for (const target of preparePartialTracks(frames, { fundamental }).targets)
    table.partials(target);
  const bank = d.add('bank', sineBank, { frequency: 220, amplitude: 0.6 });
  d.connect(scan.outputs.out, table.inputs.position);
  d.connect(table.outputs.out, bank.inputs.partials);
  d.connect(bank, d.outputs.audio);
  const project = JSON.parse(d.toProjectJson());
  const result = await renderDevice(project, { sampleRate: 48000, seconds: 0.4 });
  assert.equal(result.stats.infCount + result.stats.nanCount, 0);
  return result.outputs[0].subarray(9600);
}

function magnitude(x, hz) {
  let re = 0,
    im = 0;
  for (let i = 0; i < x.length; i++) {
    const angle = (2 * Math.PI * hz * i) / 48000;
    re += x[i] * Math.cos(angle);
    im += x[i] * Math.sin(angle);
  }
  return (2 * Math.hypot(re, im)) / x.length;
}

test('Wasm resynthesis follows crossing IDs through the geometric midpoint after reload', async () => {
  const tracked = await render(crossing);
  const reversed = await render(crossing.map((frame) => frame.slice().reverse()));
  assert.deepEqual(tracked, reversed);
  assert.ok(magnitude(tracked, 440) > 0.2);
  assert.ok(magnitude(tracked, 220) < 0.001);
  assert.ok(magnitude(tracked, 880) < 0.001);
});
