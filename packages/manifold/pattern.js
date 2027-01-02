// @ts-self-types="./pattern.d.ts"

/**
 * Compositional Pattern & Structural Drop DSL (`@shamanicarts/manifold/pattern`).
 *
 * Pure zero-dependency ESM, off-audio, PsychoScript-safe, 100% headless.
 * Compiles Strudel/TidalCycles-grade mini-notation, fluent pattern algebra,
 * and content-agnostic Structural Drop / Bar-Deadline Transitions directly into
 * Manifold's RT `manifold/midi-clip` A/B banks, `manifold/automation-lane` banks
 * & bar-deadline commands, and timed event schedules for headless `renderDevice`.
 */

import {
  SAMPLE_NOTE_MAP,
  bjorklund,
  evaluateMiniAst,
  parseMini,
  parseNoteToken,
} from './pattern-parser.js';

export { SAMPLE_NOTE_MAP, bjorklund, evaluateMiniAst, parseMini, parseNoteToken };

const CURVE_CODES = Object.freeze({
  linear: 0,
  glide: 0,
  exp: 1,
  scurve: 2,
  's-curve': 2,
  smooth: 2,
  step: 3,
  atStart: 3,
  atEnd: 4,
});

const SCALE_INTERVALS = Object.freeze({
  major: [0, 2, 4, 5, 7, 9, 11],
  ionian: [0, 2, 4, 5, 7, 9, 11],
  minor: [0, 2, 3, 5, 7, 8, 10],
  aeolian: [0, 2, 3, 5, 7, 8, 10],
  dorian: [0, 2, 3, 5, 7, 9, 10],
  phrygian: [0, 1, 3, 5, 7, 8, 10],
  lydian: [0, 2, 4, 6, 7, 9, 11],
  mixolydian: [0, 2, 4, 5, 7, 9, 10],
  locrian: [0, 1, 3, 5, 6, 8, 10],
  harmonicminor: [0, 2, 3, 5, 7, 8, 11],
  melodicminor: [0, 2, 3, 5, 7, 9, 11],
  pentatonic: [0, 2, 4, 7, 9],
  majorpentatonic: [0, 2, 4, 7, 9],
  minorpentatonic: [0, 3, 5, 7, 10],
  blues: [0, 3, 5, 6, 7, 10],
  wholetone: [0, 2, 4, 6, 8, 10],
  chromatic: [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11],
});

const ROOT_OFFSETS = Object.freeze({
  c: 0,
  'c#': 1,
  db: 1,
  d: 2,
  'd#': 3,
  eb: 3,
  e: 4,
  f: 5,
  'f#': 6,
  gb: 6,
  g: 7,
  'g#': 8,
  ab: 8,
  a: 9,
  'a#': 10,
  bb: 10,
  b: 11,
});

function clamp(v, min, max) {
  return v < min ? min : v > max ? max : v;
}

function resolveCurveCode(curve, fallback = 0) {
  if (typeof curve === 'number' && Number.isFinite(curve)) {
    return clamp(Math.round(curve), 0, 4);
  }
  if (typeof curve === 'string') {
    const key = curve.trim();
    if (key in CURVE_CODES) return CURVE_CODES[key];
    const lower = key.toLowerCase();
    if (lower in CURVE_CODES) return CURVE_CODES[lower];
  }
  return fallback;
}

function parseScaleSpec(scaleSpec, modeArg) {
  if (Array.isArray(scaleSpec)) {
    return { root: 0, intervals: scaleSpec.map((n) => ((Math.round(n) % 12) + 12) % 12) };
  }
  const raw = String(scaleSpec ?? 'c minor').trim();
  const parts = modeArg ? [raw, String(modeArg).trim()] : raw.split(/\s+/);
  let root = 0;
  let modeName = 'minor';
  if (parts.length >= 2 && parts[0].toLowerCase() in ROOT_OFFSETS) {
    root = ROOT_OFFSETS[parts[0].toLowerCase()];
    modeName = parts
      .slice(1)
      .join('')
      .toLowerCase()
      .replace(/[-_\s]/g, '');
  } else {
    const compact = raw.toLowerCase().replace(/[-_\s]/g, '');
    if (compact in SCALE_INTERVALS) {
      modeName = compact;
    } else if (parts[0].toLowerCase() in ROOT_OFFSETS) {
      root = ROOT_OFFSETS[parts[0].toLowerCase()];
      modeName = 'major';
    }
  }
  const intervals = SCALE_INTERVALS[modeName] ?? SCALE_INTERVALS.minor;
  return { root, intervals };
}

function quantizeMidiToScale(midi, root, intervals) {
  const rel = midi - root;
  const octave = Math.floor(rel / 12);
  const pc = ((rel % 12) + 12) % 12;
  let best = intervals[0];
  let bestDist = Infinity;
  for (let i = 0; i < intervals.length; i++) {
    const iv = intervals[i];
    const d = Math.min(Math.abs(iv - pc), 12 - Math.abs(iv - pc));
    if (d < bestDist) {
      bestDist = d;
      best = iv;
    }
  }
  return clamp(root + octave * 12 + best, 0, 127);
}

function globMatch(pattern, text) {
  if (pattern === '*') return true;
  const escaped = pattern.replace(/[.+^${}()|[\]\\]/g, '\\$&').replace(/\*/g, '.*');
  return new RegExp(`^${escaped}$`).test(text);
}

function compileLockLane(lock, totalBeats) {
  const parsed = parseMini(lock.mini);
  const raw = evaluateMiniAst(parsed.ast, lock.cycles ?? 1);
  const beatsPerCycle = totalBeats / Math.max(1, lock.cycles ?? 1);
  const curve = resolveCurveCode(lock.curve ?? 'step', 3);
  const min = Number.isFinite(lock.min) ? lock.min : 0;
  const max = Number.isFinite(lock.max) ? lock.max : 1;
  const span = Math.max(1e-9, max - min);
  const points = [];

  for (let i = 0; i < raw.length; i++) {
    const ev = raw[i];
    const val = Number(ev.raw);
    if (!Number.isFinite(val)) continue;
    const norm = clamp((val - min) / span, 0, 1);
    const beat = clamp(ev.startCycle * beatsPerCycle, 0, totalBeats);
    points.push({
      beat,
      value: norm,
      curve: Math.min(3, curve),
      sourceSpan: ev.sourceSpan,
    });
  }
  points.sort((a, b) => a.beat - b.beat);
  // Deduplicate exact-beat collisions keeping the latest value cleanly.
  const dedup = [];
  for (let i = 0; i < points.length; i++) {
    const pt = points[i];
    if (dedup.length > 0 && Math.abs(dedup[dedup.length - 1].beat - pt.beat) < 1e-6) {
      dedup[dedup.length - 1] = pt;
    } else {
      dedup.push(pt);
    }
  }
  const words = new Float32Array(dedup.length * 3);
  for (let i = 0; i < dedup.length; i++) {
    words[i * 3] = dedup[i].beat;
    words[i * 3 + 1] = dedup[i].value;
    words[i * 3 + 2] = dedup[i].curve;
  }
  return {
    paramPath: lock.paramPath,
    lengthBeats: totalBeats,
    points: dedup,
    words,
    commandOpcode: 1,
    commandArgs: words,
  };
}

function makePattern(spec) {
  const { evalEvents, bars = 1, beatsPerBar = 4, locks = [], timeScale = 1 } = spec;

  function derive(overrides) {
    return makePattern({
      evalEvents,
      bars,
      beatsPerBar,
      locks,
      timeScale,
      ...overrides,
    });
  }

  function resolveCycles(cycles) {
    const n = Math.max(1, Math.trunc(cycles ?? bars));
    return evalEvents(n);
  }

  function withBars(n) {
    const nextBars = Math.max(0.25, Number(n) || 1);
    return derive({ bars: nextBars });
  }

  function fast(factor) {
    const f = Number(factor);
    if (!Number.isFinite(f) || f <= 0) return pattern;
    return derive({
      timeScale: timeScale / f,
      evalEvents: (cycles) => {
        const innerCycles = Math.max(1, Math.ceil(cycles * f));
        const inner = evalEvents(innerCycles);
        const out = [];
        for (let i = 0; i < inner.length; i++) {
          const ev = inner[i];
          const startCycle = ev.startCycle / f;
          if (startCycle >= cycles - 1e-9) continue;
          const durationCycle = Math.min(ev.durationCycle / f, cycles - startCycle);
          out.push({ ...ev, startCycle, durationCycle });
        }
        return out;
      },
    });
  }

  function slow(factor) {
    const f = Number(factor);
    if (!Number.isFinite(f) || f <= 0) return pattern;
    return derive({
      timeScale: timeScale * f,
      evalEvents: (cycles) => {
        const innerCycles = Math.max(1, Math.ceil(cycles / f));
        const inner = evalEvents(innerCycles);
        const out = [];
        for (let i = 0; i < inner.length; i++) {
          const ev = inner[i];
          const startCycle = ev.startCycle * f;
          if (startCycle >= cycles - 1e-9) continue;
          const durationCycle = Math.min(ev.durationCycle * f, cycles - startCycle);
          out.push({ ...ev, startCycle, durationCycle });
        }
        return out;
      },
    });
  }

  function rev() {
    return derive({
      evalEvents: (cycles) => {
        const inner = evalEvents(cycles);
        return inner.map((ev) => {
          const cyc = Math.floor(ev.startCycle);
          const localStart = ev.startCycle - cyc;
          const mirrored = Math.max(0, 1 - (localStart + ev.durationCycle));
          return { ...ev, startCycle: cyc + mirrored };
        });
      },
    });
  }

  function transpose(semitones) {
    const delta = Math.round(Number(semitones) || 0);
    return derive({
      evalEvents: (cycles) =>
        evalEvents(cycles).map((ev) =>
          ev.note !== null ? { ...ev, note: clamp(ev.note + delta, 0, 127) } : ev,
        ),
    });
  }

  function scale(scaleSpec, modeArg) {
    const { root, intervals } = parseScaleSpec(scaleSpec, modeArg);
    return derive({
      evalEvents: (cycles) =>
        evalEvents(cycles).map((ev) =>
          ev.note !== null ? { ...ev, note: quantizeMidiToScale(ev.note, root, intervals) } : ev,
        ),
    });
  }

  function swing(amount = 0.2, gridBeats = 0.5) {
    const amt = clamp(Number(amount) || 0, 0, 0.75);
    const grid = Math.max(0.0625, Number(gridBeats) || 0.5);
    return derive({
      evalEvents: (cycles) =>
        evalEvents(cycles).map((ev) => {
          const beat = ev.startCycle * beatsPerBar;
          const stepIndex = Math.round(beat / grid);
          if (stepIndex % 2 === 1 && Math.abs(beat - stepIndex * grid) < grid * 0.25) {
            const delayCycles = (grid * amt) / beatsPerBar;
            return { ...ev, startCycle: ev.startCycle + delayCycles };
          }
          return ev;
        }),
    });
  }

  function sampleMiniValue(parsed, cycles, startCycle) {
    const scale = timeScale > 0 && Number.isFinite(timeScale) ? timeScale : 1;
    const innerCycles = Math.max(1, Math.ceil(cycles / scale));
    const miniEvents = evaluateMiniAst(parsed.ast, innerCycles);
    const q = startCycle / scale;
    for (let i = 0; i < miniEvents.length; i++) {
      const me = miniEvents[i];
      if (q >= me.startCycle - 1e-6 && q < me.startCycle + me.durationCycle - 1e-6) {
        const n = Number(me.raw);
        return Number.isFinite(n) ? n : null;
      }
    }
    return null;
  }

  function vel(valueOrMini) {
    if (typeof valueOrMini === 'string') {
      const parsed = parseMini(valueOrMini);
      return derive({
        evalEvents: (cycles) =>
          evalEvents(cycles).map((ev) => {
            const n = sampleMiniValue(parsed, cycles, ev.startCycle);
            if (n === null) return ev;
            const v =
              n <= 1 && n >= 0 ? Math.round(clamp(n, 0.01, 1) * 127) : clamp(Math.round(n), 1, 127);
            return { ...ev, velocity: v };
          }),
      });
    }
    const n = Number(valueOrMini);
    if (!Number.isFinite(n)) return pattern;
    return derive({
      evalEvents: (cycles) =>
        evalEvents(cycles).map((ev) => {
          const next =
            n <= 1.0 && n >= 0 ? Math.round(clamp(n, 0.01, 1) * 127) : clamp(Math.round(n), 1, 127);
          return { ...ev, velocity: next };
        }),
    });
  }

  function gate(ratioOrMini) {
    if (typeof ratioOrMini === 'string') {
      const parsed = parseMini(ratioOrMini);
      return derive({
        evalEvents: (cycles) =>
          evalEvents(cycles).map((ev) => {
            const n = sampleMiniValue(parsed, cycles, ev.startCycle);
            const g = n === null ? 1 : clamp(n, 0.05, 4.0);
            return {
              ...ev,
              durationCycle: Math.max(0.005, ev.durationCycle * g),
            };
          }),
      });
    }
    const g = clamp(Number(ratioOrMini) || 1, 0.05, 4.0);
    return derive({
      evalEvents: (cycles) =>
        evalEvents(cycles).map((ev) => ({
          ...ev,
          durationCycle: Math.max(0.005, ev.durationCycle * g),
        })),
    });
  }

  function prob(p) {
    const mul = clamp(Number(p), 0, 1);
    return derive({
      evalEvents: (cycles) =>
        evalEvents(cycles).map((ev) => ({
          ...ev,
          prob: clamp(ev.prob * mul, 0, 1),
        })),
    });
  }

  function every(n, transformFn) {
    const period = Math.max(1, Math.trunc(n));
    if (typeof transformFn !== 'function') return pattern;
    const transformed = transformFn(pattern);
    return derive({
      evalEvents: (cycles) => {
        const base = evalEvents(cycles);
        const alt = transformed._eval(cycles);
        const out = [];
        for (let i = 0; i < base.length; i++) {
          const cyc = Math.floor(base[i].startCycle);
          if ((cyc + 1) % period !== 0) out.push(base[i]);
        }
        for (let i = 0; i < alt.length; i++) {
          const cyc = Math.floor(alt[i].startCycle);
          if ((cyc + 1) % period === 0) out.push(alt[i]);
        }
        return out;
      },
    });
  }

  function lock(paramPath, miniStr, opts = {}) {
    return derive({
      locks: [
        ...locks,
        {
          paramPath: String(paramPath),
          mini: String(miniStr),
          curve: opts.curve ?? 'step',
          min: opts.min,
          max: opts.max,
          cycles: opts.cycles,
        },
      ],
    });
  }

  function toTimedEvents(opts = {}) {
    const bpm = Number.isFinite(opts.bpm) && opts.bpm > 0 ? Number(opts.bpm) : 120;
    const bpb = Number.isFinite(opts.beatsPerBar) ? Number(opts.beatsPerBar) : beatsPerBar;
    const cycles = Math.max(1, Math.trunc(opts.cycles ?? Math.ceil(bars)));
    const totalBeats = bars * bpb;
    const secPerBeat = 60 / bpm;
    const raw = resolveCycles(cycles);
    const events = [];

    for (let i = 0; i < raw.length; i++) {
      const ev = raw[i];
      const beat = ev.startCycle * bpb;
      if (beat >= totalBeats - 1e-6) continue;
      const durationBeats = Math.max(0.02, Math.min(ev.durationCycle * bpb, totalBeats - beat));
      const velocity = clamp(Math.round(ev.velocity * (ev.velScale ?? 1)), 1, 127);
      events.push({
        type: ev.kind,
        beat,
        timeSeconds: beat * secPerBeat,
        durationBeats,
        durationSeconds: durationBeats * secPerBeat,
        note: ev.note,
        sample: ev.sample ?? null,
        velocity,
        prob: clamp(ev.prob, 0, 1),
        accent: Boolean(ev.accent),
        cycle: ev.cycle,
        sourceSpan: ev.sourceSpan,
      });
    }
    events.sort((a, b) => a.beat - b.beat || (a.note ?? 0) - (b.note ?? 0));
    return events;
  }

  function toMidiClipBank(opts = {}) {
    const bpb = Number.isFinite(opts.beatsPerBar) ? Number(opts.beatsPerBar) : beatsPerBar;
    const lengthBeats = clamp(bars * bpb, 0.5, 1024);
    const quantum = clamp(Number(opts.quantum ?? bpb), 0.125, 1024);
    const timed = toTimedEvents({ ...opts, beatsPerBar: bpb });
    const notes = timed.filter((e) => e.note !== null && e.beat >= 0 && e.beat < lengthBeats);
    const words = new Float32Array(notes.length * 5);
    for (let i = 0; i < notes.length; i++) {
      const n = notes[i];
      words[i * 5] = n.beat;
      words[i * 5 + 1] = clamp(n.durationBeats, 0.02, 256);
      words[i * 5 + 2] = n.note;
      words[i * 5 + 3] = n.velocity;
      words[i * 5 + 4] = n.prob;
    }
    return {
      lengthBeats,
      quantum,
      notes,
      words,
      commandOpcode: 1,
      commandArgs: words,
      resourceOverlay(slot) {
        const idx = slot ? 1 : 0;
        return {
          slot: idx === 0 ? 1 : 2,
          kind: 10,
          meta: new Float32Array([2, idx, lengthBeats]),
          data: words,
        };
      },
    };
  }

  function toAutomationLanes(opts = {}) {
    const bpb = Number.isFinite(opts.beatsPerBar) ? Number(opts.beatsPerBar) : beatsPerBar;
    const totalBeats = clamp(bars * bpb, 0.5, 1024);
    return locks.map((l) => compileLockLane(l, totalBeats));
  }

  const pattern = Object.freeze({
    kind: 'pattern',
    lengthBars: bars,
    beatsPerBar,
    _eval: evalEvents,
    _locks: locks,
    bars: withBars,
    fast,
    slow,
    rev,
    transpose,
    scale,
    swing,
    vel,
    gate,
    prob,
    every,
    lock,
    toTimedEvents,
    toMidiClipBank,
    toAutomationLanes,
  });

  return pattern;
}

/** Construct a melodic/pitch pattern from mini-notation (`"c2! ~ [eb2 g2] c2(5,8) <bb1 g1>"`). */
export function note(miniStr, opts = {}) {
  const parsed = parseMini(miniStr);
  const defaultVel = clamp(Math.round(opts.velocity ?? 100), 1, 127);
  return makePattern({
    bars: opts.bars ?? 1,
    beatsPerBar: opts.beatsPerBar ?? 4,
    evalEvents: (cycles) =>
      evaluateMiniAst(parsed.ast, cycles)
        .map((ev) => {
          const midi = parseNoteToken(ev.raw);
          if (midi === null) return null;
          return {
            kind: 'note',
            note: midi,
            sample: null,
            velocity: defaultVel,
            velScale: ev.velScale,
            prob: ev.prob,
            accent: ev.accent,
            startCycle: ev.startCycle,
            durationCycle: ev.durationCycle,
            cycle: ev.cycle,
            sourceSpan: ev.sourceSpan,
          };
        })
        .filter(Boolean),
  });
}

/** Construct a drum/sample pattern from mini-notation (`"bd ~ sd [hh hh]"`). */
export function s(miniStr, opts = {}) {
  const parsed = parseMini(miniStr);
  const defaultVel = clamp(Math.round(opts.velocity ?? 104), 1, 127);
  const noteMap = { ...SAMPLE_NOTE_MAP, ...(opts.noteMap ?? {}) };
  return makePattern({
    bars: opts.bars ?? 1,
    beatsPerBar: opts.beatsPerBar ?? 4,
    evalEvents: (cycles) =>
      evaluateMiniAst(parsed.ast, cycles).map((ev) => {
        const lower = ev.raw.toLowerCase();
        const mapped = lower in noteMap ? noteMap[lower] : (parseNoteToken(ev.raw) ?? 60);
        return {
          kind: 'sample',
          note: mapped,
          sample: ev.raw,
          velocity: defaultVel,
          velScale: ev.velScale,
          prob: ev.prob,
          accent: ev.accent,
          startCycle: ev.startCycle,
          durationCycle: ev.durationCycle,
          cycle: ev.cycle,
          sourceSpan: ev.sourceSpan,
        };
      }),
  });
}

/** Layer multiple patterns simultaneously (polyphonic stack). */
export function stack(...patterns) {
  const list = patterns.flat().filter(Boolean);
  const maxBars = list.reduce((acc, p) => Math.max(acc, p.lengthBars ?? 1), 1);
  const bpb = list[0]?.beatsPerBar ?? 4;
  const locks = list.flatMap((p) => p._locks ?? []);
  return makePattern({
    bars: maxBars,
    beatsPerBar: bpb,
    locks,
    evalEvents: (cycles) => list.flatMap((p) => p._eval(cycles)),
  });
}

/** Concatenate patterns sequentially across cycles. */
export function cat(...patterns) {
  const list = patterns.flat().filter(Boolean);
  if (list.length === 0) return note('~');
  const bpb = list[0]?.beatsPerBar ?? 4;
  const totalBars = list.reduce((acc, p) => acc + (p.lengthBars ?? 1), 0);
  return makePattern({
    bars: totalBars,
    beatsPerBar: bpb,
    evalEvents: (cycles) => {
      const out = [];
      for (let c = 0; c < cycles; c++) {
        const p = list[c % list.length];
        const inner = p._eval(1);
        for (let i = 0; i < inner.length; i++) {
          out.push({
            ...inner[i],
            startCycle: inner[i].startCycle + c,
            cycle: c,
          });
        }
      }
      return out;
    },
  });
}

/**
 * Construct a composable Pattern from explicit floating-point note events.
 * Supports `{ beat, duration, note, velocity, prob }` directly without grid quantization.
 */
export function events(noteList, opts = {}) {
  if (!Array.isArray(noteList)) {
    throw new TypeError('events(noteList) expects an array of note event objects');
  }
  const bpb =
    Number.isFinite(opts.beatsPerBar) && opts.beatsPerBar > 0 ? Number(opts.beatsPerBar) : 4;
  const maxEnd = noteList.reduce((acc, ev) => {
    const b = Number(ev?.beat ?? 0);
    const d = Number(ev?.duration ?? ev?.durationBeats ?? 0.25);
    return Number.isFinite(b) && Number.isFinite(d) ? Math.max(acc, b + Math.max(0.02, d)) : acc;
  }, 0);
  const lengthBeats =
    Number.isFinite(opts.lengthBeats) && opts.lengthBeats > 0
      ? Number(opts.lengthBeats)
      : Number.isFinite(opts.bars) && opts.bars > 0
        ? Number(opts.bars) * bpb
        : Math.max(bpb, Math.ceil(maxEnd / bpb) * bpb);
  const bars = lengthBeats / bpb;
  const normalized = [];
  for (let i = 0; i < noteList.length; i++) {
    const raw = noteList[i];
    if (!raw || typeof raw !== 'object') continue;
    const beat = Number(raw.beat ?? 0);
    const durationBeats = Number(raw.duration ?? raw.durationBeats ?? 0.25);
    const midi = parseNoteToken(raw.note);
    if (!Number.isFinite(beat) || beat < 0 || !Number.isFinite(durationBeats) || midi === null) {
      continue;
    }
    const rawVel = Number(raw.velocity ?? 100);
    const velocity = Number.isFinite(rawVel)
      ? rawVel > 0 && rawVel < 1
        ? clamp(Math.round(rawVel * 127), 1, 127)
        : clamp(Math.round(rawVel), 1, 127)
      : 100;
    const prob = clamp(Number(raw.prob ?? 1), 0, 1);
    normalized.push({
      kind: 'note',
      note: midi,
      sample: null,
      velocity,
      velScale: 1,
      prob,
      accent: Boolean(raw.accent),
      startCycle: beat / bpb,
      durationCycle: Math.max(0.02, durationBeats) / bpb,
      cycle: Math.floor(beat / bpb),
      sourceSpan: null,
    });
  }
  return makePattern({
    bars,
    beatsPerBar: bpb,
    evalEvents: (cycles) => {
      const out = [];
      const cycleSpan = Math.max(1e-6, bars);
      for (let c = 0; c < cycles; c += cycleSpan) {
        for (let i = 0; i < normalized.length; i++) {
          const ev = normalized[i];
          const startCycle = ev.startCycle + c;
          if (startCycle >= cycles - 1e-9) continue;
          out.push({
            ...ev,
            startCycle,
            cycle: Math.floor(startCycle),
          });
        }
      }
      return out;
    },
  });
}

/** Pack two patterns into an atomic `manifold/midi-clip` slot-0 A/B resource payload. */
export function toMidiClipAB(patternA, patternB, opts = {}) {
  const bankA = patternA.toMidiClipBank(opts);
  const bankB = patternB.toMidiClipBank(opts);
  const quantum = clamp(Number(opts.quantum ?? bankA.quantum), 0.125, 1024);
  const data = new Float32Array(bankA.words.length + bankB.words.length);
  data.set(bankA.words, 0);
  data.set(bankB.words, bankA.words.length);
  return {
    slot: 0,
    kind: 10,
    meta: new Float32Array([1, quantum, bankA.lengthBeats, bankB.lengthBeats, bankA.notes.length]),
    data,
    bankA,
    bankB,
  };
}

/**
 * Pack 2..16 patterns (or compiled `toMidiClipBank()` banks) into an atomic
 * `manifold/midi-clip` slot-0 v3 multi-slot resource payload.
 */
export function toMidiClipBankV3(patterns, opts = {}) {
  if (!Array.isArray(patterns) || patterns.length < 2 || patterns.length > 16) {
    throw new RangeError('toMidiClipBankV3 expects an array of 2 to 16 patterns');
  }
  const banks = patterns.map((p, idx) => {
    if (p && typeof p.toMidiClipBank === 'function') {
      return p.toMidiClipBank(opts);
    }
    if (p && p.words instanceof Float32Array && Number.isFinite(p.lengthBeats)) {
      return p;
    }
    throw new TypeError(`patterns[${idx}] must be a Pattern or compiled MidiClipBank`);
  });
  const quantum = clamp(Number(opts.quantum ?? banks[0].quantum ?? 4), 0.125, 1024);
  const count = banks.length;
  const meta = new Float32Array(3 + count * 2);
  meta[0] = 3;
  meta[1] = quantum;
  meta[2] = count;
  let totalWords = 0;
  for (let i = 0; i < count; i++) {
    const bank = banks[i];
    const noteCount = bank.notes ? bank.notes.length : Math.floor(bank.words.length / 5);
    meta[3 + i * 2] = clamp(Number(bank.lengthBeats), 0.5, 1024);
    meta[3 + i * 2 + 1] = noteCount;
    totalWords += bank.words.length;
  }
  const data = new Float32Array(totalWords);
  let offset = 0;
  for (let i = 0; i < count; i++) {
    data.set(banks[i].words, offset);
    offset += banks[i].words.length;
  }
  return {
    slot: 0,
    kind: 10,
    version: 3,
    quantum,
    slotCount: count,
    meta,
    data,
    banks,
  };
}

/** Pack two compiled automation lanes into an atomic `manifold/automation-lane` slot-0 A/B payload. */
export function toAutomationLaneAB(laneA, laneB, opts = {}) {
  const quantum = clamp(Number(opts.quantum ?? 4), 0.125, 1024);
  const data = new Float32Array(laneA.words.length + laneB.words.length);
  data.set(laneA.words, 0);
  data.set(laneB.words, laneA.words.length);
  return {
    slot: 0,
    kind: 10,
    meta: new Float32Array([1, quantum, laneA.lengthBeats, laneB.lengthBeats, laneA.points.length]),
    data,
  };
}

/**
 * Content-agnostic Structural Drop Clip IR:
 * `clip('build', { bars: 4, mode: 'oneshot' }).ramp('filter.cutoff', 0.2, 0.95, { curve: 'exp' }).atStart('delay.send', 0.6).atEnd('sub.mute', 0)`
 */
export function clip(name, opts = {}) {
  const bars = Math.max(0.25, Number(opts.bars ?? 4));
  const beatsPerBar = Math.max(0.25, Number(opts.beatsPerBar ?? 4));
  const mode = opts.mode ?? 'oneshot';
  const actions = [];
  let attachedPattern = null;

  function ramp(paramPath, from, to, rampOpts = {}) {
    actions.push({
      kind: 'ramp',
      paramPath: String(paramPath),
      from: clamp(Number(from), 0, 1),
      to: clamp(Number(to), 0, 1),
      curve: rampOpts.curve ?? 'linear',
      startBeat: rampOpts.startBeat ?? 0,
      endBeat: rampOpts.endBeat ?? bars * beatsPerBar,
    });
    return builder;
  }

  function atStart(paramPath, value) {
    actions.push({
      kind: 'atStart',
      paramPath: String(paramPath),
      value: clamp(Number(value), 0, 1),
    });
    return builder;
  }

  function atEnd(paramPath, value) {
    actions.push({
      kind: 'atEnd',
      paramPath: String(paramPath),
      value: clamp(Number(value), 0, 1),
    });
    return builder;
  }

  function pattern(pat) {
    attachedPattern = pat;
    return builder;
  }

  function toAutomationLanes() {
    const totalBeats = clamp(bars * beatsPerBar, 0.5, 1024);
    /** @type {Map<string, Array<{ beat: number, value: number, curve: number }>>} */
    const byParam = new Map();
    const pushPoint = (paramPath, beat, value, curve) => {
      if (!byParam.has(paramPath)) byParam.set(paramPath, []);
      byParam.get(paramPath).push({
        beat: clamp(beat, 0, totalBeats),
        value: clamp(value, 0, 1),
        curve: clamp(curve, 0, 3),
      });
    };

    for (let i = 0; i < actions.length; i++) {
      const a = actions[i];
      if (a.kind === 'ramp') {
        const c = Math.min(2, resolveCurveCode(a.curve, 0));
        pushPoint(a.paramPath, a.startBeat, a.from, c);
        pushPoint(a.paramPath, a.endBeat, a.to, 3);
      } else if (a.kind === 'atStart') {
        pushPoint(a.paramPath, 0, a.value, 3);
      } else if (a.kind === 'atEnd') {
        pushPoint(a.paramPath, totalBeats, a.value, 3);
      }
    }

    const lanes = [];
    for (const [paramPath, pts] of byParam.entries()) {
      pts.sort((a, b) => a.beat - b.beat);
      const dedup = [];
      for (let i = 0; i < pts.length; i++) {
        if (dedup.length > 0 && Math.abs(dedup[dedup.length - 1].beat - pts[i].beat) < 1e-6) {
          dedup[dedup.length - 1] = pts[i];
        } else {
          dedup.push(pts[i]);
        }
      }
      const words = new Float32Array(dedup.length * 3);
      for (let i = 0; i < dedup.length; i++) {
        words[i * 3] = dedup[i].beat;
        words[i * 3 + 1] = dedup[i].value;
        words[i * 3 + 2] = dedup[i].curve;
      }
      lanes.push({
        paramPath,
        lengthBeats: totalBeats,
        points: dedup,
        words,
        commandOpcode: 1,
        commandArgs: words,
      });
    }
    return lanes;
  }

  function toMidiClipBank(bankOpts = {}) {
    return attachedPattern ? attachedPattern.toMidiClipBank({ beatsPerBar, ...bankOpts }) : null;
  }

  const builder = Object.freeze({
    kind: 'drop-clip',
    name: String(name ?? 'clip'),
    bars,
    beatsPerBar,
    mode,
    actions,
    ramp,
    atStart,
    atEnd,
    pattern,
    toAutomationLanes,
    toMidiClipBank,
  });

  return builder;
}

function parseArriveSpec(arrive) {
  if (arrive === 'nextBar' || arrive === undefined) {
    return { mode: 0, value: 0, ms: null };
  }
  if (typeof arrive === 'string') {
    const m = /^\+(\d+(?:\.\d+)?)bars?$/i.exec(arrive.trim());
    if (m) return { mode: 0, value: Number(m[1]), ms: null };
  }
  if (arrive && typeof arrive === 'object') {
    if (Number.isFinite(arrive.bar)) return { mode: 1, value: Number(arrive.bar), ms: null };
    if (Number.isFinite(arrive.ppq)) return { mode: 2, value: Number(arrive.ppq), ms: null };
    if (Number.isFinite(arrive.bars)) return { mode: 0, value: Number(arrive.bars), ms: null };
    if (Number.isFinite(arrive.ms))
      return { mode: 0, value: 0, ms: Math.max(0, Number(arrive.ms)) };
  }
  return { mode: 0, value: 0, ms: null };
}

/**
 * LGML-style Bar-Deadline Transition IR:
 * `transition('drop', { arrive: '+1bar', preset: 'B', edges: { '*.mute': 'atEnd', 'route.*': 'atStart', '*': 'glide' } })`
 *
 * Compiles target parameter values directly into `manifold/automation-lane`
 * `CMD_ARM_BAR_DEADLINE` (`opcode = 2`) commands.
 */
export function transition(name, spec = {}) {
  const arrive = parseArriveSpec(spec.arrive);
  const beatsPerBar = Math.max(0.25, Number(spec.beatsPerBar ?? 4));
  const edges = spec.edges ?? { '*': 'glide' };
  const edgeEntries = Object.entries(edges);

  function resolveEdgeFor(paramPath) {
    for (let i = 0; i < edgeEntries.length; i++) {
      const [glob, edgeKind] = edgeEntries[i];
      if (glob !== '*' && globMatch(glob, paramPath)) return edgeKind;
    }
    return edges['*'] ?? 'glide';
  }

  function compileDeadlineCommands(targets = {}) {
    const out = [];
    for (const [paramPath, rawTarget] of Object.entries(targets)) {
      const targetNorm = clamp(Number(rawTarget), 0, 1);
      const edgeKind = resolveEdgeFor(paramPath);
      const curveCode = resolveCurveCode(edgeKind, 0);
      out.push({
        paramPath,
        edge: edgeKind,
        targetNorm,
        commandOpcode: 2,
        commandArgs: new Float32Array([
          arrive.mode,
          arrive.value,
          targetNorm,
          curveCode,
          beatsPerBar,
        ]),
      });
    }
    return out;
  }

  return Object.freeze({
    kind: 'bar-deadline-transition',
    name: String(name ?? 'transition'),
    preset: spec.preset ?? null,
    arrive,
    beatsPerBar,
    edges: Object.freeze({ ...edges }),
    resolveEdgeFor,
    compileDeadlineCommands,
  });
}
