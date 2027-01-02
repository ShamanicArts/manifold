/**
 * Strudel/TidalCycles-compatible mini-notation parser with exact UTF-16 `{ start, end }`
 * source spans on every AST node and expanded event.
 *
 * Pure zero-dependency ESM, PsychoScript-safe, 100% headless.
 *
 * Supported syntax:
 * - Rests: `~` or `-`
 * - Atoms: note names (`c2`, `eb2`, `f#3`, `bb1`), MIDI numbers (`60`), numeric values (`0.5`),
 *   or sound/sample identifiers (`bd`, `sd`, `hh`, `cp`)
 * - Subdivisions: `[a b c]` (arbitrary nesting)
 * - Chords / polyphony: `[c3,e3,g3]` or `{c3,e3,g3}`
 * - Alternating cycles: `<bb1 g1 eb2>` (advances one element per cycle)
 * - Modifiers on any atom or group:
 *   - `*N` repeat/speed up (`hh*4`, `[c2 g2]*2`)
 *   - `/N` slow down across N cycles (`c2/2`)
 *   - `(k,n)` / `(k,n,r)` Bjorklund Euclidean rhythm (`c2(5,8)`, `sd(3,8,1)`)
 *   - `!` single-step accent (`vel * 1.25`) or `!N` replicate `N` times (`c2!3`)
 *   - `?` (`0.5`) or `?P` (`0..1`) probability
 *   - `@N` relative duration elongation weight (`c2@3 g2`)
 */

const NOTE_BASE = Object.freeze({
  c: 0,
  d: 2,
  e: 4,
  f: 5,
  g: 7,
  a: 9,
  b: 11,
});

/** Standard GM-inspired drum/sample name to default MIDI note fallback. */
export const SAMPLE_NOTE_MAP = Object.freeze({
  bd: 36,
  kick: 36,
  rim: 37,
  sd: 38,
  snare: 38,
  cp: 39,
  clap: 39,
  lt: 41,
  ch: 42,
  hh: 42,
  mt: 45,
  oh: 46,
  ht: 48,
  cr: 49,
  crash: 49,
  rd: 51,
  ride: 51,
  cb: 56,
  perc: 60,
});

/** Parse a note name (`c2`, `eb2`, `f#3`, `fs3`, `bb1`) or MIDI integer (`0..127`) into MIDI note number. */
export function parseNoteToken(token) {
  if (typeof token === 'number' && Number.isFinite(token)) {
    return Math.max(0, Math.min(127, Math.round(token)));
  }
  const raw = String(token ?? '').trim();
  if (!raw) return null;
  if (/^-?\d+(\.\d+)?$/.test(raw)) {
    const n = Number(raw);
    if (Number.isFinite(n)) return Math.max(0, Math.min(127, Math.round(n)));
  }
  const m = /^([a-gA-G])([#bsS]?)(-?\d)$/.exec(raw);
  if (!m) return null;
  const letter = m[1].toLowerCase();
  const accidental = m[2] === '#' || m[2] === 's' || m[2] === 'S' ? 1 : m[2] === 'b' ? -1 : 0;
  const octave = Number(m[3]);
  const midi = (octave + 1) * 12 + NOTE_BASE[letter] + accidental;
  return Math.max(0, Math.min(127, midi));
}

/** Bjorklund algorithm generating a balanced Euclidean pulse pattern of `pulses` across `steps`. */
export function bjorklund(pulses, steps, rotation = 0) {
  const n = Math.max(1, Math.min(256, Math.trunc(steps)));
  const k = Math.max(0, Math.min(n, Math.trunc(pulses)));
  if (k === 0) return new Array(n).fill(false);
  if (k === n) return new Array(n).fill(true);

  let counts = [];
  let remainders = [];
  let divisor = n - k;
  remainders.push(k);
  let level = 0;
  while (true) {
    counts.push(Math.floor(divisor / remainders[level]));
    remainders.push(divisor % remainders[level]);
    divisor = remainders[level];
    level += 1;
    if (remainders[level] <= 1) break;
  }
  counts.push(divisor);

  const pattern = [];
  function build(lvl) {
    if (lvl === -1) {
      pattern.push(false);
    } else if (lvl === -2) {
      pattern.push(true);
    } else {
      for (let i = 0; i < counts[lvl]; i++) build(lvl - 1);
      if (remainders[lvl] !== 0) build(lvl - 2);
    }
  }
  build(level);

  // Rotate so pulse 0 starts on step 0, then apply user rotation.
  const firstPulse = pattern.indexOf(true);
  const baseShift = firstPulse >= 0 ? firstPulse : 0;
  const rot = Math.trunc(rotation);
  const out = new Array(n);
  for (let i = 0; i < n; i++) {
    const src = (((i + baseShift - rot) % n) + n) % n;
    out[i] = pattern[src];
  }
  return out;
}

function isWhitespace(ch) {
  return ch === ' ' || ch === '\t' || ch === '\n' || ch === '\r';
}

function isDelimiter(ch) {
  return (
    isWhitespace(ch) ||
    ch === '[' ||
    ch === ']' ||
    ch === '<' ||
    ch === '>' ||
    ch === '{' ||
    ch === '}' ||
    ch === ',' ||
    ch === '*' ||
    ch === '/' ||
    ch === '(' ||
    ch === ')' ||
    ch === '!' ||
    ch === '?' ||
    ch === '@'
  );
}

/**
 * Parse a mini-notation string into an immutable AST preserving exact `{ start, end }` spans.
 */
export function parseMini(source) {
  const input = String(source ?? '');
  const len = input.length;
  let pos = 0;

  function skipWs() {
    while (pos < len && isWhitespace(input[pos])) pos += 1;
  }

  function readNumber() {
    const start = pos;
    if (pos < len && input[pos] === '-') pos += 1;
    let sawDigit = false;
    while (pos < len && input[pos] >= '0' && input[pos] <= '9') {
      sawDigit = true;
      pos += 1;
    }
    if (pos < len && input[pos] === '.') {
      pos += 1;
      while (pos < len && input[pos] >= '0' && input[pos] <= '9') {
        sawDigit = true;
        pos += 1;
      }
    }
    if (!sawDigit) {
      pos = start;
      return null;
    }
    return Number(input.slice(start, pos));
  }

  function parseModifiers(node) {
    let cur = node;
    while (pos < len) {
      const ch = input[pos];
      if (ch === '*') {
        pos += 1;
        const factor = readNumber();
        if (factor !== null && factor > 0) {
          cur = {
            kind: 'fast',
            node: cur,
            factor,
            start: cur.start,
            end: pos,
          };
          continue;
        }
        break;
      }
      if (ch === '/') {
        pos += 1;
        const factor = readNumber();
        if (factor !== null && factor > 0) {
          cur = {
            kind: 'slow',
            node: cur,
            factor,
            start: cur.start,
            end: pos,
          };
          continue;
        }
        break;
      }
      if (ch === '(') {
        const saved = pos;
        pos += 1;
        skipWs();
        const pulses = readNumber();
        skipWs();
        if (pulses === null || input[pos] !== ',') {
          pos = saved;
          break;
        }
        pos += 1;
        skipWs();
        const steps = readNumber();
        skipWs();
        let rotation = 0;
        if (input[pos] === ',') {
          pos += 1;
          skipWs();
          const r = readNumber();
          if (r !== null) rotation = r;
          skipWs();
        }
        if (steps === null || input[pos] !== ')') {
          pos = saved;
          break;
        }
        pos += 1;
        cur = {
          kind: 'euclid',
          node: cur,
          pulses: Math.trunc(pulses),
          steps: Math.max(1, Math.trunc(steps)),
          rotation: Math.trunc(rotation),
          start: cur.start,
          end: pos,
        };
        continue;
      }
      if (ch === '!') {
        pos += 1;
        const rep = readNumber();
        if (rep !== null && rep >= 2) {
          cur = {
            kind: 'replicate',
            node: cur,
            count: Math.min(64, Math.trunc(rep)),
            start: cur.start,
            end: pos,
          };
        } else {
          cur = {
            kind: 'accent',
            node: cur,
            boost: 1.25,
            start: cur.start,
            end: pos,
          };
        }
        continue;
      }
      if (ch === '?') {
        pos += 1;
        const p = readNumber();
        const prob = p !== null ? Math.max(0, Math.min(1, p)) : 0.5;
        cur = {
          kind: 'prob',
          node: cur,
          prob,
          start: cur.start,
          end: pos,
        };
        continue;
      }
      if (ch === '@') {
        pos += 1;
        const w = readNumber();
        if (w !== null && w > 0) {
          cur = {
            kind: 'elongate',
            node: cur,
            weight: w,
            start: cur.start,
            end: pos,
          };
          continue;
        }
        break;
      }
      break;
    }
    return cur;
  }

  function parseSequence(stopChar) {
    const start = pos;
    const layers = [];
    let current = [];

    while (pos < len) {
      skipWs();
      if (pos >= len) break;
      const ch = input[pos];
      if (stopChar && ch === stopChar) break;
      if (ch === ',') {
        layers.push({ kind: 'seq', items: current, start, end: pos });
        current = [];
        pos += 1;
        continue;
      }
      const item = parseElement();
      if (item) {
        current.push(item);
      } else {
        pos += 1;
      }
    }

    if (layers.length > 0) {
      layers.push({ kind: 'seq', items: current, start, end: pos });
      return { kind: 'stack', layers, start, end: pos };
    }
    return { kind: 'seq', items: current, start, end: pos };
  }

  function parseElement() {
    skipWs();
    if (pos >= len) return null;
    const start = pos;
    const ch = input[pos];

    if (ch === '[') {
      pos += 1;
      const inner = parseSequence(']');
      if (pos < len && input[pos] === ']') pos += 1;
      const group = { ...inner, start, end: pos };
      return parseModifiers(group);
    }
    if (ch === '{') {
      pos += 1;
      const inner = parseSequence('}');
      if (pos < len && input[pos] === '}') pos += 1;
      const group =
        inner.kind === 'stack'
          ? { ...inner, start, end: pos }
          : { kind: 'stack', layers: [inner], start, end: pos };
      return parseModifiers(group);
    }
    if (ch === '<') {
      pos += 1;
      const items = [];
      while (pos < len) {
        skipWs();
        if (pos >= len || input[pos] === '>') break;
        const el = parseElement();
        if (el) items.push(el);
        else pos += 1;
      }
      if (pos < len && input[pos] === '>') pos += 1;
      const alt = { kind: 'alt', items, start, end: pos };
      return parseModifiers(alt);
    }

    // Atom token
    const tokStart = pos;
    while (pos < len && !isDelimiter(input[pos])) pos += 1;
    const value = input.slice(tokStart, pos);
    if (!value) return null;

    const atom =
      value === '~' || value === '-'
        ? { kind: 'rest', start: tokStart, end: pos }
        : { kind: 'atom', value, start: tokStart, end: pos };
    return parseModifiers(atom);
  }

  const root = parseSequence(null);
  return Object.freeze({ source: input, ast: root });
}

function itemWeight(node) {
  if (node.kind === 'elongate') return node.weight;
  if (node.kind === 'replicate') return node.count;
  return 1;
}

/**
 * Evaluate a parsed mini-notation AST over `cycles` cycles (default `1`), emitting
 * raw events in normalized cycle time (`0..cycles`) with exact `{ start, end }` source spans.
 */
export function evaluateMiniAst(ast, cycles = 1) {
  const numCycles = Math.max(1, Math.trunc(cycles));
  const out = [];

  function emitNode(node, t0, t1, cycleIndex, probMul, accentMul) {
    if (!node || t1 <= t0) return;

    switch (node.kind) {
      case 'rest':
        return;

      case 'atom':
        out.push({
          raw: node.value,
          startCycle: t0,
          durationCycle: t1 - t0,
          prob: probMul,
          velScale: accentMul,
          accent: accentMul > 1.001,
          cycle: cycleIndex,
          sourceSpan: Object.freeze({ start: node.start, end: node.end }),
        });
        return;

      case 'accent':
        emitNode(node.node, t0, t1, cycleIndex, probMul, accentMul * node.boost);
        return;

      case 'prob':
        emitNode(node.node, t0, t1, cycleIndex, probMul * node.prob, accentMul);
        return;

      case 'elongate':
        emitNode(node.node, t0, t1, cycleIndex, probMul, accentMul);
        return;

      case 'replicate': {
        const count = Math.max(1, node.count);
        const step = (t1 - t0) / count;
        for (let i = 0; i < count; i++) {
          emitNode(node.node, t0 + i * step, t0 + (i + 1) * step, cycleIndex, probMul, accentMul);
        }
        return;
      }

      case 'fast': {
        const factor = node.factor;
        const count = Math.max(1, Math.ceil(factor));
        const step = (t1 - t0) / factor;
        for (let i = 0; i < count; i++) {
          const s0 = t0 + i * step;
          const s1 = Math.min(t1, s0 + step);
          if (s1 > s0 + 1e-9) {
            emitNode(node.node, s0, s1, cycleIndex * count + i, probMul, accentMul);
          }
        }
        return;
      }

      case 'slow': {
        const factor = Math.max(1, Math.round(node.factor));
        if (cycleIndex % factor === 0) {
          emitNode(node.node, t0, t1, Math.floor(cycleIndex / factor), probMul, accentMul);
        }
        return;
      }

      case 'euclid': {
        const pattern = bjorklund(node.pulses, node.steps, node.rotation);
        const step = (t1 - t0) / pattern.length;
        for (let i = 0; i < pattern.length; i++) {
          if (pattern[i]) {
            emitNode(node.node, t0 + i * step, t0 + (i + 1) * step, cycleIndex, probMul, accentMul);
          }
        }
        return;
      }

      case 'alt': {
        if (!node.items.length) return;
        const picked = node.items[cycleIndex % node.items.length];
        emitNode(picked, t0, t1, cycleIndex, probMul, accentMul);
        return;
      }

      case 'stack':
        for (let i = 0; i < node.layers.length; i++) {
          emitNode(node.layers[i], t0, t1, cycleIndex, probMul, accentMul);
        }
        return;

      case 'seq': {
        const items = node.items;
        if (!items.length) return;
        let totalWeight = 0;
        for (let i = 0; i < items.length; i++) totalWeight += itemWeight(items[i]);
        if (totalWeight <= 0) return;
        let cursor = t0;
        const span = t1 - t0;
        for (let i = 0; i < items.length; i++) {
          const w = itemWeight(items[i]);
          const next = cursor + (span * w) / totalWeight;
          emitNode(items[i], cursor, next, cycleIndex, probMul, accentMul);
          cursor = next;
        }
        return;
      }

      default:
        return;
    }
  }

  for (let c = 0; c < numCycles; c++) {
    emitNode(ast, c, c + 1, c, 1.0, 1.0);
  }
  return out;
}
