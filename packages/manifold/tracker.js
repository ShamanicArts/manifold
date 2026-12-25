// @ts-self-types="./tracker.d.ts"
import { NODE_RESOURCE } from './wasm-bridge.js';

// Integer ticks throughout preparation. Convert absolute positions to beats
// only at the clip boundary, so repeated fractional delays cannot drift.
const LIMIT = 8192;
function check(condition, message) {
  if (!condition) throw new RangeError(message);
}

function integer(value, low, high, name) {
  check(Number.isInteger(value) && value >= low && value <= high, 'invalid ' + name);
  return value;
}

function identifier(value) {
  check(typeof value === 'string' && value.length > 0 && value.length <= 128, 'invalid identifier');
  return value;
}

function append(list, item) {
  check(list.length < LIMIT, 'too many tracker operations');
  list.push(item);
}

function lowerBound(events, tick) {
  let lo = 0,
    hi = events.length;
  while (lo < hi) {
    const mid = (lo + hi) >>> 1;
    if (events[mid].tick < tick) lo = mid + 1;
    else hi = mid;
  }
  return lo;
}

function compileControls(automation, locks, events, endTick) {
  // At coincident boundaries evaluate all starts, expiries and automation
  // before publishing a single value per target.
  for (const [target, lane] of Object.entries(automation)) {
    identifier(target);
    check(
      Array.isArray(lane) && lane.length > 0 && lane[0].tick === 0,
      'automation must start at zero',
    );
    const changes = new Map();
    const at = (tick) => {
      if (!changes.has(tick)) changes.set(tick, { starts: [], ends: [] });
      return changes.get(tick);
    };
    let previous = -1;
    for (const { tick, value } of lane) {
      previous = integer(tick, previous + 1, endTick, 'automation tick');
      check(Number.isFinite(value), 'invalid automation value');
      at(tick).value = value;
      check(changes.size <= LIMIT, 'too many automation steps');
    }
    for (const lock of locks)
      if (lock.target === target) {
        at(lock.tick).starts.push(lock);
        at(lock.endTick).ends.push(lock);
      }
    let base, current, owner;
    const active = new Set();
    for (const tick of [...changes.keys()].sort((a, b) => a - b)) {
      const change = changes.get(tick);
      if (change.value !== undefined) base = change.value;
      for (const lock of change.ends) active.delete(lock);
      for (const lock of change.starts) active.add(lock);
      check(active.size <= 32, 'too many concurrent locks');
      let winner;
      for (const lock of active) if (!winner || lock.priority >= winner.priority) winner = lock;
      const value = winner?.value ?? base;
      const nextOwner = winner?.id ?? null;
      if (value !== current || owner !== nextOwner) {
        append(events, { type: 'control', tick, target, value, owner: nextOwner });
        current = value;
        owner = nextOwner;
      }
    }
  }
}

function resolveColumn(
  { rows, column, ticksPerRow, endTick, instruments, automation },
  notes,
  events,
  locks,
  ids,
) {
  let memory = { velocity: 100, retrigger: 1 };
  let active;
  let lastTick = -1;
  for (const [row, cells] of rows.entries()) {
    const cell = cells[column];
    if (cell == null) continue;
    const { kind, id } = cell;
    identifier(id);
    check(!ids.has(id), 'duplicate cell ID ' + id);
    ids.add(id);
    check(['attack', 'tie', 'release', 'rest', 'control'].includes(kind), 'invalid cell kind');
    check(cell.enabled === undefined || typeof cell.enabled === 'boolean', 'invalid enabled flag');
    const tick =
      row * ticksPerRow + integer(cell.offset ?? 0, 1 - ticksPerRow, ticksPerRow - 1, 'offset');
    check(tick >= 0 && tick > lastTick, 'pickup precedes the pattern or crosses a prior cell');
    lastTick = tick;
    if (cell.enabled === false) continue;
    if (active && active.endTick < tick) active = undefined;

    const instrument = cell.instrument ?? memory.instrument;
    if (instrument !== undefined)
      check(instruments.has(instrument), 'unknown instrument ' + instrument);
    const note = cell.note ?? memory.note;
    if (note !== undefined) integer(note, 0, 127, 'note');
    const velocity = integer(cell.velocity ?? memory.velocity, 1, 127, 'velocity');
    const retrigger = integer(
      cell.retrigger === 0 ? memory.retrigger : (cell.retrigger ?? 1),
      1,
      16,
      'retrigger',
    );
    memory = Object.freeze({
      instrument,
      note,
      velocity,
      retrigger: cell.retrigger === undefined ? memory.retrigger : retrigger,
    });
    append(events, { type: 'memory', tick, column, id, memory });
    check(Array.isArray(cell.locks ?? []), 'expected lock list');
    for (const { target, value, duration, priority = 0 } of cell.locks ?? []) {
      check(
        Object.hasOwn(automation, target) && Number.isFinite(value),
        'invalid lock target or value',
      );
      integer(priority, -128, 127, 'priority');
      integer(duration, 1, endTick - tick, 'lock duration');
      append(
        locks,
        Object.freeze({ id, column, tick, endTick: tick + duration, target, value, priority }),
      );
    }
    if (kind === 'control') continue;
    if (kind === 'tie') {
      check(active, 'tie without a sounding owner');
      active.endTick = Math.max(active.endTick, (row + 1) * ticksPerRow);
      continue;
    }
    if (active) active.endTick = Math.min(active.endTick, tick);
    active = undefined;
    if (kind !== 'attack') continue;
    check(
      note !== undefined && instrument !== undefined,
      'attack needs note and instrument memory',
    );
    const stop =
      cell.cut === undefined ? endTick : tick + integer(cell.cut, 1, endTick - tick, 'cut');
    const span = Math.min(stop, (row + 1) * ticksPerRow) - tick;
    check(span >= retrigger, 'not enough ticks for retriggers');
    for (let i = 0; i < retrigger; i++) {
      const start = tick + Math.floor((span * i) / retrigger);
      const finish = i + 1 === retrigger ? stop : tick + Math.floor((span * (i + 1)) / retrigger);
      active = {
        id,
        column,
        row,
        repeat: i,
        instrument,
        note,
        velocity,
        tick: start,
        endTick: finish,
      };
      append(notes, active);
    }
    lastTick = active.tick;
  }
}

/** Resolve a finite set of columns off the audio thread. */
export function compileTracker({
  rows,
  instruments,
  automation = {},
  ticksPerRow = 256,
  rowsPerBeat = 4,
}) {
  integer(ticksPerRow, 1, 65536, 'ticksPerRow');
  integer(rowsPerBeat, 1, 64, 'rowsPerBeat');
  check(Array.isArray(rows) && rows.length > 0 && rows.length <= 1024, 'expected 1 to 1024 rows');
  check(
    Array.isArray(instruments) && instruments.length > 0 && instruments.length <= 64,
    'expected instrument IDs',
  );
  const available = new Set(instruments.map(identifier));
  check(available.size === instruments.length, 'duplicate instrument');
  check(Object.keys(automation).length <= 64, 'too many automation targets');
  let columns = 0;
  for (const row of rows) {
    check(Array.isArray(row) && row.length <= 16, 'expected up to 16 columns');
    columns = Math.max(columns, row.length);
  }
  const endTick = rows.length * ticksPerRow;
  const ticksPerBeat = rowsPerBeat * ticksPerRow;
  const notes = [],
    events = [],
    locks = [],
    ids = new Set();
  for (let column = 0; column < columns; column++) {
    resolveColumn(
      { rows, column, ticksPerRow, endTick, instruments: available, automation },
      notes,
      events,
      locks,
      ids,
    );
  }
  notes.sort((a, b) => a.tick - b.tick || a.column - b.column);
  for (const note of notes) {
    Object.freeze(note);
    append(events, { type: 'attack', tick: note.tick, note });
    append(events, { type: 'release', tick: note.endTick, note });
  }
  compileControls(automation, locks, events, endTick);
  const order = { release: 0, memory: 1, control: 2, attack: 3 };
  events.sort((a, b) => a.tick - b.tick || order[a.type] - order[b.type]);
  events.forEach(Object.freeze);

  // One checkpoint per row. Seeking replays only the requested row's updates.
  const snapshots = [];
  const memory = new Map(),
    active = new Map(),
    controls = new Map();
  function apply(event, memory, active, controls) {
    if (event.type === 'attack') active.set(event.note.column, event.note);
    if (event.type === 'release') active.delete(event.note.column);
    if (event.type === 'memory') memory.set(event.column, event.memory);
    if (event.type === 'control') controls.set(event.target, event);
  }
  let next = 0;
  for (let tick = 0; tick <= endTick; tick += ticksPerRow) {
    while (next < events.length && events[next].tick < tick)
      apply(events[next++], memory, active, controls);
    snapshots.push({
      memory: new Map(memory),
      active: new Map(active),
      controls: new Map(controls),
      next,
    });
  }
  return Object.freeze({
    ticksPerBeat,
    endTick,
    lengthBeats: endTick / ticksPerBeat,
    notes: Object.freeze(notes),
    events: Object.freeze(events),
    locks: Object.freeze(locks),
    stateAt(tick) {
      integer(tick, 0, endTick, 'seek tick');
      const point = snapshots[Math.floor(tick / ticksPerRow)];
      const memory = new Map(point.memory),
        active = new Map(point.active),
        controls = new Map(point.controls);
      for (let i = point.next; i < events.length && events[i].tick <= tick; i++)
        apply(events[i], memory, active, controls);
      return {
        memory: Object.fromEntries(memory),
        active: [...active.values()],
        controls: Object.fromEntries(controls),
      };
    },
    eventsBetween(start, stop) {
      integer(start, 0, endTick + 1, 'window start');
      integer(stop, start, endTick + 1, 'window end');
      return events.slice(lowerBound(events, start), lowerBound(events, stop));
    },
    midiNotes(instrument) {
      check(available.has(instrument), 'unknown instrument ' + instrument);
      const data = [];
      const ends = new Map();
      for (const note of notes)
        if (note.instrument === instrument) {
          const duration = (note.endTick - note.tick) / ticksPerBeat;
          check(duration >= 0.02 && duration <= 256, 'note duration exceeds MIDI Clip range');
          check(
            (ends.get(note.note) ?? 0) <= note.tick,
            'overlapping same pitch needs a separate MIDI Clip',
          );
          ends.set(note.note, note.endTick);
          check(data.length < 1024 * 5, 'MIDI Clip capacity exceeded');
          data.push(note.tick / ticksPerBeat, duration, note.note, note.velocity, 1);
        }
      return data;
    },
  });
}

function clipWords(pattern, instrument) {
  check(
    pattern.lengthBeats >= 0.5 && pattern.lengthBeats <= 1024,
    'expected a pattern of 0.5 to 1024 beats',
  );
  const data = pattern.midiNotes(instrument);
  check(data.length <= 512 * 5, 'a bank slot holds at most 512 notes');
  for (let i = 0; i < data.length; i += 5)
    check(
      Math.fround(data[i]) < Math.fround(pattern.lengthBeats),
      'note would round past the loop boundary',
    );
  return data;
}

/** Install two patterns at once as the MIDI Clip's initial resource. */
export function trackerBank(a, b, { instrument, quantum = 4 }) {
  check(Number.isFinite(quantum) && quantum >= 0.125 && quantum <= 1024, 'invalid launch quantum');
  const first = clipWords(a, instrument);
  const second = clipWords(b, instrument);
  return {
    slot: 0,
    kind: NODE_RESOURCE.OPAQUE_STATE,
    meta: [1, quantum, a.lengthBeats, b.lengthBeats, first.length / 5],
    data: [...first, ...second],
  };
}

/** For a live resource upload. Only the currently inactive slot accepts a replacement. */
export function trackerSlot(pattern, { instrument, slot }) {
  check(slot === 'A' || slot === 'B', 'select slot A or B');
  return {
    slot: slot === 'A' ? 1 : 2,
    kind: NODE_RESOURCE.OPAQUE_STATE,
    meta: [2, slot === 'A' ? 0 : 1, pattern.lengthBeats],
    data: clipWords(pattern, instrument),
  };
}
