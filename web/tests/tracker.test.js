import assert from 'node:assert/strict';
import test from 'node:test';
import { compileTracker } from '@shamanicarts/manifold/tracker';

const lock = (value, duration, priority = 0) => ({ target: 'filter', value, duration, priority });
function pattern(enabled = true) {
  return compileTracker({
    instruments: ['reed', 'bell'],
    automation: {
      filter: [
        { tick: 0, value: 100 },
        { tick: 150, value: 600 },
      ],
    },
    rows: [
      [
        {
          id: 'low',
          kind: 'attack',
          instrument: 'reed',
          velocity: 91,
          note: 40,
          enabled,
          locks: [lock(900, 128)],
        },
        {
          id: 'high',
          kind: 'attack',
          instrument: 'bell',
          velocity: 107,
          note: 64,
          offset: 96,
          locks: [lock(1400, 384, 1)],
        },
      ],
      [
        { id: 'cut', kind: 'release', offset: -128 },
        { id: 'tied', kind: 'tie' },
      ],
      [null, { id: 'end', kind: 'release', offset: 24 }],
    ],
  });
}

test('seek through overlapping locks and a pickup agrees with linear replay', () => {
  const p = pattern();
  const controls = {},
    memory = {},
    active = new Map();
  const windows = [];
  for (let tick = 0; tick <= p.endTick; tick++) {
    for (const event of p.eventsBetween(tick, tick + 1)) {
      windows.push(event);
      if (event.type === 'attack') active.set(event.note.column, event.note);
      if (event.type === 'release') active.delete(event.note.column);
      if (event.type === 'memory') memory[event.column] = event.memory;
      if (event.type === 'control') controls[event.target] = event;
    }
    assert.deepEqual(p.stateAt(tick), { memory, active: [...active.values()], controls });
  }
  assert.deepEqual(windows, p.events);
  assert.deepEqual(
    p.stateAt(100).active.map((n) => n.id),
    ['low', 'high'],
  );
  assert.equal(p.stateAt(128).controls.filter.owner, 'high');
  assert.equal(p.stateAt(479).controls.filter.value, 1400);
  assert.equal(p.stateAt(480).controls.filter.value, 600);
  assert.equal(p.stateAt(480).controls.filter.owner, null);
  assert.equal(p.stateAt(536).active.length, 0);
  assert.equal(p.stateAt(536).memory[1].instrument, 'bell');
  assert.deepEqual(p.midiNotes('reed'), [0, 0.125, 40, 91, 1]);
  assert.deepEqual(pattern(false).midiNotes('reed'), []);
  assert.deepEqual(pattern(false).midiNotes('bell'), p.midiNotes('bell'));
  assert.deepEqual(pattern().events, p.events);
});

test('retrigger memory, control-only cells and same-tick ordering', () => {
  const p = compileTracker({
    instruments: ['reed'],
    automation: { filter: [{ tick: 0, value: 100 }] },
    rows: [
      [{ id: 'first', kind: 'attack', instrument: 'reed', note: 60, retrigger: 3, velocity: 90 }],
      [{ id: 'second', kind: 'attack', note: 61, retrigger: 0, cut: 192, locks: [lock(20, 96)] }],
      [{ id: 'control', kind: 'control', locks: [lock(8, 30)] }],
      [{ id: 'last', kind: 'attack', offset: 255 }],
    ],
  });
  assert.deepEqual(
    p.notes.map((n) => n.tick),
    [0, 85, 170, 256, 320, 384, 1023],
  );
  assert.deepEqual(
    p.eventsBetween(256, 257).map((x) => x.type),
    ['release', 'memory', 'control', 'attack'],
  );
  assert.equal(p.stateAt(448).active.length, 0);
  assert.equal(p.stateAt(515).controls.filter.value, 8);
  assert.equal(p.stateAt(515).active.length, 0);
  assert.equal(p.stateAt(1023).active[0].velocity, 90);
  assert.equal(p.stateAt(1023).active[0].note, 61);
  assert.equal((p.notes.at(-1).tick / p.ticksPerBeat) * 24000, 23976.5625);
  assert.throws(() => p.midiNotes('reed'), /duration/);
});

test('tie at the exact cut extends the owner without retriggering, then a rest ends it', () => {
  const p = compileTracker({
    instruments: ['a'],
    rows: [
      [{ id: 'on', kind: 'attack', instrument: 'a', note: 60, cut: 256 }],
      [{ id: 'tie', kind: 'tie' }],
      [{ id: 'rest', kind: 'rest' }],
    ],
  });
  assert.deepEqual(p.midiNotes('a'), [0, 0.5, 60, 100, 1]);
  assert.equal(p.stateAt(511).active[0].id, 'on');
  assert.equal(p.stateAt(512).active.length, 0);
});

test('reject unknown resources, duplicate IDs, bad offsets, dangling ties and lossy pitches', () => {
  const a = { id: 'a', kind: 'attack', instrument: 'reed', note: 51 };
  const compile = (rows) => compileTracker({ instruments: ['reed'], rows });
  for (const rows of [
    [[a], [a]],
    [[{ ...a, instrument: 'missing' }]],
    [[{ ...a, offset: -1 }]],
    [[{ ...a, note: NaN }]],
    [[{ ...a, locks: [lock(1, 17)] }]],
    [[{ id: 'x', kind: 'tie' }]],
    [[{ ...a, retrigger: 17 }]],
    [[{ ...a, offset: 250 }], [{ id: 'b', kind: 'rest', offset: -22 }]],
  ])
    assert.throws(() => compile(rows), RangeError);
  const p = compile([[a, { ...a, id: 'b' }]]);
  assert.throws(() => p.midiNotes('reed'), /overlapping/);
  assert.throws(() => p.stateAt(-1), RangeError);
  assert.throws(() => p.eventsBetween(0, 99999), RangeError);
});
