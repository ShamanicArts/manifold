// @ts-self-types="./generative-widgets.d.ts"
// Generative, Harmonic & Signal-Flow Strip Widgets for Manifold UI Web:
// - mountHarmonicEditor : Swipe-draw 1..32/64 additive partial drawbars + live waveform strip
// - mountEuclidean      : Concentric Bjorklund polyrhythmic ring sequencer with polygon chords
// - mountHarmonicGrid   : Playable isomorphic Tonnetz / 4ths lattice with scale highlighting
// - mountChainRack      : Horizontal drag-reorder signal-flow module strip with inter-stage meters
// Zero external dependencies. Theme-reactive via resolveTheme() / onThemeChange().

import { mixHex, onThemeChange, resolveTheme, withAlpha, finishMount } from './theme.js';
import { enableTouchSurface } from './touch-drag.js';

const clamp = (v, lo, hi) => Math.max(lo, Math.min(hi, v));
const NOTE_NAMES = ['C', 'C#', 'D', 'D#', 'E', 'F', 'F#', 'G', 'G#', 'A', 'A#', 'B'];

function noteLabel(midi) {
  const n = ((midi % 12) + 12) % 12;
  return `${NOTE_NAMES[n]}${Math.floor(midi / 12) - 1}`;
}

function setupCanvas(element, widthHint, heightHint) {
  if (!element.style.height) element.style.height = `${heightHint}px`;
  enableTouchSurface(element);
  const canvas = document.createElement('canvas');
  canvas.style.display = 'block';
  canvas.style.width = '100%';
  canvas.style.height = '100%';
  enableTouchSurface(canvas);
  element.replaceChildren(canvas);
  const measure = () => {
    const rect = canvas.getBoundingClientRect?.() ?? { width: 0, height: 0 };
    return {
      width: Math.max(140, Math.round(rect.width || element.clientWidth || widthHint)),
      height: Math.max(90, Math.round(rect.height || element.clientHeight || heightHint)),
    };
  };
  return { canvas, measure };
}

function observeResize(element, fn) {
  if (typeof ResizeObserver === 'undefined') return () => {};
  const ro = new ResizeObserver(fn);
  ro.observe(element);
  return () => ro.disconnect();
}

function resolvePalette(theme, key, fallback) {
  if (!key) return fallback;
  if (key.startsWith('#') || key.startsWith('rgb')) return key;
  return theme.palette?.[key]?.colour ?? fallback;
}

// ── 1. Additive Harmonic Partial Editor (Swipe Drawbars + Cycle Preview) ─────

function harmonicPreset(count, kind) {
  const arr = new Float32Array(count);
  for (let i = 0; i < count; i++) {
    const h = i + 1;
    if (kind === 'saw') arr[i] = 1 / h;
    else if (kind === 'odd') arr[i] = h % 2 === 1 ? 1 / h : 0;
    else if (kind === 'even') arr[i] = h === 1 ? 0.9 : h % 2 === 0 ? 0.75 / h : 0;
    else if (kind === 'organ') arr[i] = [1, 0.72, 0.55, 0.42, 0.2, 0.35, 0.1, 0.28][i] ?? 0;
    else arr[i] = Math.exp(-i * 0.14) * (i % 2 === 0 ? 1 : 0.45);
  }
  return arr;
}

export function mountHarmonicEditor(element, spec = {}) {
  const { canvas, measure } = setupCanvas(element, spec.width ?? 520, spec.height ?? 192);
  const count = clamp(Math.round(spec.partials?.length ?? spec.count ?? 32), 8, 64);
  let partials = Float32Array.from(spec.partials ?? harmonicPreset(count, 'saw'));
  const title = spec.title ?? 'ADDITIVE HARMONICS · 32 PARTIALS';
  const onChange = typeof spec.onChange === 'function' ? spec.onChange : () => {};

  let dragging = false;
  let hoverBar = -1;

  function emit() {
    onChange(Float32Array.from(partials));
  }

  function layout(w, h) {
    const padX = 8;
    const headerH = 20;
    const waveH = 38;
    const barsY = headerH + waveH + 8;
    const barsH = Math.max(50, h - barsY - 18);
    const usableW = Math.max(80, w - padX * 2);
    return { w, h, padX, headerH, waveH, barsY, barsH, usableW };
  }

  function draw() {
    const theme = resolveTheme(element);
    const { width: w, height: h } = measure();
    const dpr = window.devicePixelRatio || 1;
    if (canvas.width !== Math.round(w * dpr) || canvas.height !== Math.round(h * dpr)) {
      canvas.width = Math.round(w * dpr);
      canvas.height = Math.round(h * dpr);
    }
    const ctx = canvas.getContext('2d');
    if (!ctx) return;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);

    const lay = layout(w, h);
    const isLight = theme.mode === 'light';
    const colMain = resolvePalette(theme, spec.palette ?? 'cyan', theme.accent);
    const colOdd = resolvePalette(theme, 'violet', theme.accentAlt);

    ctx.fillStyle = theme.surfaces.well;
    ctx.fillRect(0, 0, w, h);

    // Header
    ctx.font = `700 9.5px ${theme.typography.mono}`;
    ctx.textBaseline = 'middle';
    ctx.fillStyle = colMain;
    ctx.fillText(title, lay.padX, 11);
    ctx.textAlign = 'right';
    ctx.fillStyle = theme.ink.dim;
    ctx.fillText(
      hoverBar >= 0
        ? `H${hoverBar + 1} · ${Math.round(partials[hoverBar] * 100)}%`
        : 'SWIPE TO DRAW PARTIALS',
      w - lay.padX,
      11,
    );
    ctx.textAlign = 'left';

    // Top mini synthesized single-cycle waveform preview strip
    const wy = lay.headerH + 2;
    ctx.fillStyle = isLight ? mixHex(theme.surfaces.well, '#000000', 0.05) : '#070a0f';
    ctx.fillRect(lay.padX, wy, lay.usableW, lay.waveH);
    ctx.strokeStyle = theme.surfaces.border;
    ctx.strokeRect(lay.padX + 0.5, wy + 0.5, lay.usableW - 1, lay.waveH - 1);

    const waveSamples = 140;
    const raw = new Float32Array(waveSamples);
    let maxAbs = 0.01;
    for (let s = 0; s < waveSamples; s++) {
      const ph = (s / waveSamples) * Math.PI * 2;
      let acc = 0;
      for (let k = 0; k < partials.length; k++) {
        if (partials[k] > 0.002) acc += partials[k] * Math.sin(ph * (k + 1));
      }
      raw[s] = acc;
      maxAbs = Math.max(maxAbs, Math.abs(acc));
    }
    ctx.beginPath();
    for (let s = 0; s < waveSamples; s++) {
      const x = lay.padX + 2 + (s / (waveSamples - 1)) * (lay.usableW - 4);
      const y = wy + lay.waveH * 0.5 - (raw[s] / maxAbs) * (lay.waveH * 0.4);
      if (s === 0) ctx.moveTo(x, y);
      else ctx.lineTo(x, y);
    }
    ctx.strokeStyle = colMain;
    ctx.lineWidth = 1.6;
    ctx.stroke();

    // Drawbar grid & partial bars
    const barStep = lay.usableW / partials.length;
    const barW = Math.max(2, barStep - 2);
    for (let g = 0; g <= 4; g++) {
      const gy = Math.round(lay.barsY + (g / 4) * lay.barsH) + 0.5;
      ctx.strokeStyle = withAlpha(theme.surfaces.grid, 0.7);
      ctx.lineWidth = 1;
      ctx.beginPath();
      ctx.moveTo(lay.padX, gy);
      ctx.lineTo(lay.padX + lay.usableW, gy);
      ctx.stroke();
    }

    for (let i = 0; i < partials.length; i++) {
      const bx = lay.padX + i * barStep + 1;
      const val = clamp(partials[i], 0, 1);
      const bh = Math.round(val * lay.barsH);
      const by = lay.barsY + lay.barsH - bh;
      const isOctave = ((i + 1) & i) === 0; // 1, 2, 4, 8, 16, 32
      const barCol = i % 2 === 0 ? colMain : colOdd;

      // Track background
      ctx.fillStyle = withAlpha(theme.surfaces.control, isLight ? 0.5 : 0.45);
      ctx.fillRect(bx, lay.barsY, barW, lay.barsH);

      if (bh > 0) {
        ctx.fillStyle = i === hoverBar ? mixHex(barCol, '#ffffff', isLight ? 0 : 0.25) : barCol;
        ctx.fillRect(bx, by, barW, bh);
      }

      if (isOctave || i === partials.length - 1) {
        ctx.fillStyle = theme.ink.dim;
        ctx.font = `600 7.5px ${theme.typography.mono}`;
        ctx.textAlign = 'center';
        ctx.fillText(String(i + 1), bx + barW / 2, lay.barsY + lay.barsH + 10);
      }
    }
    ctx.textAlign = 'left';

    ctx.strokeStyle = theme.surfaces.border;
    ctx.lineWidth = 1;
    ctx.strokeRect(0.5, 0.5, w - 1, h - 1);
  }

  function paintFromPointer(e) {
    const rect = canvas.getBoundingClientRect();
    const px = e.clientX - rect.left;
    const py = e.clientY - rect.top;
    const { width: w, height: h } = measure();
    const lay = layout(w, h);
    const idx = clamp(
      Math.floor(((px - lay.padX) / lay.usableW) * partials.length),
      0,
      partials.length - 1,
    );
    const amp = clamp(1 - (py - lay.barsY) / lay.barsH, 0, 1);
    hoverBar = idx;
    partials[idx] = amp < 0.03 ? 0 : Math.round(amp * 100) / 100;
    draw();
    emit();
  }

  let harmPointerId = null;
  canvas.addEventListener('pointerdown', (e) => {
    if (e.isPrimary === false) return;
    if (e.pointerType === 'mouse' && e.button !== undefined && e.button !== 0) return;
    e.preventDefault();
    dragging = true;
    harmPointerId = e.pointerId;
    try {
      canvas.setPointerCapture?.(e.pointerId);
    } catch {}
    paintFromPointer(e);
  });
  canvas.addEventListener('pointermove', (e) => {
    const rect = canvas.getBoundingClientRect();
    const px = e.clientX - rect.left;
    const { width: w, height: h } = measure();
    const lay = layout(w, h);
    const idx = clamp(
      Math.floor(((px - lay.padX) / lay.usableW) * partials.length),
      0,
      partials.length - 1,
    );
    if (dragging) {
      if (harmPointerId !== null && e.pointerId !== harmPointerId) return;
      e.preventDefault();
      paintFromPointer(e);
    } else if (idx !== hoverBar) {
      hoverBar = idx;
      draw();
    }
  });
  for (const ev of ['pointerup', 'pointercancel', 'lostpointercapture']) {
    canvas.addEventListener(ev, (e) => {
      if (harmPointerId !== null && e.pointerId !== harmPointerId) return;
      dragging = false;
      harmPointerId = null;
    });
  }
  canvas.addEventListener('pointerleave', () => {
    if (!dragging) {
      hoverBar = -1;
      draw();
    }
  });

  const unsub = onThemeChange(draw);
  const stopResize = observeResize(element, draw);
  draw();

  return finishMount(
    {
      setPartials(next) {
        partials = Float32Array.from(next ?? partials);
        draw();
      },
      getPartials: () => Float32Array.from(partials),
      applyPreset(kind) {
        partials = harmonicPreset(partials.length, kind);
        draw();
        emit();
      },
      paint: draw,
      destroy() {
        unsub();
        stopResize();
      },
    },
    spec,
  );
}

// ── 2. Concentric Euclidean Polyrhythmic Sequencer ───────────────────────────

export function computeEuclidean(steps, pulses, rotation = 0) {
  const n = Math.max(1, Math.round(steps));
  const k = clamp(Math.round(pulses), 0, n);
  const out = new Array(n).fill(false);
  if (k === 0) return out;
  for (let i = 0; i < n; i++) {
    const hit = Math.floor((i * k) / n) !== Math.floor(((i - 1) * k) / n);
    out[(((i + rotation) % n) + n) % n] = hit;
  }
  return out;
}

const DEFAULT_RINGS = [
  { id: 'kick', label: 'KICK', steps: 16, pulses: 5, rotation: 0, palette: 'red' },
  { id: 'snare', label: 'SNARE', steps: 16, pulses: 4, rotation: 4, palette: 'cyan' },
  { id: 'hat', label: 'HAT', steps: 16, pulses: 11, rotation: 0, palette: 'amber' },
  { id: 'perc', label: 'PERC', steps: 12, pulses: 7, rotation: 2, palette: 'violet' },
];

export function mountEuclidean(element, spec = {}) {
  const { canvas, measure } = setupCanvas(element, spec.width ?? 270, spec.height ?? 270);
  let rings = (spec.rings ?? DEFAULT_RINGS).map((r, i) => ({
    id: r.id ?? `ring-${i}`,
    label: r.label ?? `R${i + 1}`,
    steps: clamp(Math.round(r.steps ?? 16), 2, 32),
    pulses: clamp(Math.round(r.pulses ?? 4), 0, clamp(Math.round(r.steps ?? 16), 2, 32)),
    rotation: Math.round(r.rotation ?? 0),
    palette: r.palette ?? ['red', 'cyan', 'amber', 'violet'][i % 4],
  }));
  let playheadPhase = Number(spec.playhead ?? 0.18);
  let selectedRing = 0;
  const onChange = typeof spec.onChange === 'function' ? spec.onChange : () => {};

  function emit() {
    onChange(
      rings.map((r) => ({ ...r, pattern: computeEuclidean(r.steps, r.pulses, r.rotation) })),
    );
  }

  function draw() {
    const theme = resolveTheme(element);
    const { width: w, height: h } = measure();
    const dpr = window.devicePixelRatio || 1;
    if (canvas.width !== Math.round(w * dpr) || canvas.height !== Math.round(h * dpr)) {
      canvas.width = Math.round(w * dpr);
      canvas.height = Math.round(h * dpr);
    }
    const ctx = canvas.getContext('2d');
    if (!ctx) return;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);

    const isLight = theme.mode === 'light';
    ctx.fillStyle = theme.surfaces.well;
    ctx.fillRect(0, 0, w, h);

    const cx = w * 0.5;
    const cy = h * 0.53;
    const maxR = Math.max(40, Math.min(w, h - 22) * 0.42);
    const minR = maxR * 0.34;

    // Header
    ctx.font = `700 9.5px ${theme.typography.mono}`;
    ctx.textBaseline = 'middle';
    ctx.fillStyle = theme.accent;
    ctx.fillText('EUCLIDEAN RINGS', 8, 12);
    const sel = rings[selectedRing] ?? rings[0];
    ctx.textAlign = 'right';
    ctx.fillStyle = theme.ink.muted;
    ctx.fillText(`${sel.label} E(${sel.pulses},${sel.steps}) +${sel.rotation}`, w - 8, 12);
    ctx.textAlign = 'left';

    // Playhead spoke
    const spokeAng = -Math.PI / 2 + playheadPhase * Math.PI * 2;
    ctx.strokeStyle = withAlpha(theme.status.warn, 0.72);
    ctx.lineWidth = 1.4;
    ctx.beginPath();
    ctx.moveTo(cx, cy);
    ctx.lineTo(cx + Math.cos(spokeAng) * (maxR + 10), cy + Math.sin(spokeAng) * (maxR + 10));
    ctx.stroke();

    rings.forEach((ring, rIdx) => {
      const t = rings.length > 1 ? rIdx / (rings.length - 1) : 1;
      const radius = maxR - t * (maxR - minR);
      const col = resolvePalette(theme, ring.palette, theme.accent);
      const pat = computeEuclidean(ring.steps, ring.pulses, ring.rotation);
      const isSel = rIdx === selectedRing;

      // Track circle
      ctx.strokeStyle = isSel ? withAlpha(col, 0.45) : withAlpha(theme.surfaces.border, 0.75);
      ctx.lineWidth = isSel ? 1.5 : 1;
      ctx.beginPath();
      ctx.arc(cx, cy, radius, 0, Math.PI * 2);
      ctx.stroke();

      // Polygon chord connecting active beats
      const activePts = [];
      for (let s = 0; s < ring.steps; s++) {
        if (!pat[s]) continue;
        const a = -Math.PI / 2 + (s / ring.steps) * Math.PI * 2;
        activePts.push({ x: cx + Math.cos(a) * radius, y: cy + Math.sin(a) * radius });
      }
      if (activePts.length >= 2) {
        ctx.beginPath();
        activePts.forEach((p, i) => (i === 0 ? ctx.moveTo(p.x, p.y) : ctx.lineTo(p.x, p.y)));
        ctx.closePath();
        ctx.fillStyle = withAlpha(col, isSel ? 0.14 : 0.06);
        ctx.fill();
        ctx.strokeStyle = withAlpha(col, isSel ? 0.78 : 0.42);
        ctx.lineWidth = 1.25;
        ctx.stroke();
      }

      // Step dots around ring
      const curStep = Math.floor(playheadPhase * ring.steps) % ring.steps;
      for (let s = 0; s < ring.steps; s++) {
        const a = -Math.PI / 2 + (s / ring.steps) * Math.PI * 2;
        const px = cx + Math.cos(a) * radius;
        const py = cy + Math.sin(a) * radius;
        const on = pat[s];
        const firing = on && s === curStep;
        ctx.beginPath();
        ctx.arc(px, py, firing ? 5.2 : on ? 3.8 : 2, 0, Math.PI * 2);
        ctx.fillStyle = firing
          ? isLight
            ? '#111827'
            : '#ffffff'
          : on
            ? col
            : withAlpha(theme.surfaces.borderStrong, 0.75);
        ctx.fill();
      }
    });

    // Center hub badge
    ctx.fillStyle = theme.surfaces.panel;
    ctx.beginPath();
    ctx.arc(cx, cy, minR * 0.56, 0, Math.PI * 2);
    ctx.fill();
    ctx.strokeStyle = theme.surfaces.borderStrong;
    ctx.lineWidth = 1;
    ctx.stroke();
    ctx.fillStyle = theme.ink.text;
    ctx.font = `700 9px ${theme.typography.mono}`;
    ctx.textAlign = 'center';
    ctx.fillText(`${sel.pulses}/${sel.steps}`, cx, cy);
    ctx.textAlign = 'left';

    ctx.strokeStyle = theme.surfaces.border;
    ctx.strokeRect(0.5, 0.5, w - 1, h - 1);
  }

  canvas.addEventListener('pointerdown', (e) => {
    if (e.pointerType === 'mouse' && e.button !== undefined && e.button !== 0) return;
    e.preventDefault();
    const rect = canvas.getBoundingClientRect();
    const { width: w, height: h } = measure();
    const cx = w * 0.5;
    const cy = h * 0.53;
    const maxR = Math.max(40, Math.min(w, h - 22) * 0.42);
    const minR = maxR * 0.34;
    const dist = Math.hypot(e.clientX - rect.left - cx, e.clientY - rect.top - cy);
    let best = 0;
    let bestErr = Infinity;
    rings.forEach((_, idx) => {
      const t = rings.length > 1 ? idx / (rings.length - 1) : 1;
      const r = maxR - t * (maxR - minR);
      const err = Math.abs(dist - r);
      if (err < bestErr) {
        bestErr = err;
        best = idx;
      }
    });
    selectedRing = best;
    const ring = rings[selectedRing];
    ring.rotation = (ring.rotation + 1) % ring.steps;
    draw();
    emit();
  });

  canvas.addEventListener(
    'wheel',
    (e) => {
      e.preventDefault();
      const ring = rings[selectedRing];
      if (!ring) return;
      ring.pulses = clamp(ring.pulses + (e.deltaY > 0 ? -1 : 1), 0, ring.steps);
      draw();
      emit();
    },
    { passive: false },
  );

  const unsub = onThemeChange(draw);
  const stopResize = observeResize(element, draw);
  draw();

  return finishMount(
    {
      setRings(next) {
        rings = (next ?? []).map((r, i) => ({
          id: r.id ?? `ring-${i}`,
          label: r.label ?? `R${i + 1}`,
          steps: clamp(Math.round(r.steps ?? 16), 2, 32),
          pulses: clamp(Math.round(r.pulses ?? 4), 0, clamp(Math.round(r.steps ?? 16), 2, 32)),
          rotation: Math.round(r.rotation ?? 0),
          palette: r.palette ?? ['red', 'cyan', 'amber', 'violet'][i % 4],
        }));
        draw();
      },
      getRings: () =>
        rings.map((r) => ({ ...r, pattern: computeEuclidean(r.steps, r.pulses, r.rotation) })),
      setPlayhead(phase) {
        playheadPhase = ((Number(phase) % 1) + 1) % 1;
        draw();
      },
      paint: draw,
      destroy() {
        unsub();
        stopResize();
      },
    },
    spec,
  );
}

// ── 3. Isomorphic Harmonic / Tonnetz Playing Lattice ─────────────────────────

const SCALES = {
  minor: new Set([0, 2, 3, 5, 7, 8, 10]),
  major: new Set([0, 2, 4, 5, 7, 9, 11]),
  dorian: new Set([0, 2, 3, 5, 7, 9, 10]),
  pentatonic: new Set([0, 3, 5, 7, 10]),
};

export function mountHarmonicGrid(element, spec = {}) {
  const { canvas, measure } = setupCanvas(element, spec.width ?? 360, spec.height ?? 214);
  const cols = clamp(Math.round(spec.cols ?? 9), 5, 14);
  const rows = clamp(Math.round(spec.rows ?? 5), 3, 8);
  let root = clamp(Math.round(spec.root ?? 7), 0, 11); // G
  let scaleName = spec.scale && SCALES[spec.scale] ? spec.scale : 'minor';
  const baseMidi = clamp(Math.round(spec.baseMidi ?? 43), 24, 72);
  const onNoteOn = typeof spec.onNoteOn === 'function' ? spec.onNoteOn : () => {};
  const onNoteOff = typeof spec.onNoteOff === 'function' ? spec.onNoteOff : () => {};

  const activeNotes = new Set();
  const pointerNotes = new Map();

  function cellMidi(col, row) {
    // Classic 4ths isomorphic lattice (LinnStrument / Push Chromatic 4ths): +1 semitone X, +5 semitones Y
    return baseMidi + col + (rows - 1 - row) * 5;
  }

  function cellRect(col, row, w, h) {
    const padX = 8;
    const padT = 22;
    const padB = 8;
    const gap = 4;
    const cw = (w - padX * 2 - gap * (cols - 1)) / cols;
    const ch = (h - padT - padB - gap * (rows - 1)) / rows;
    return {
      x: padX + col * (cw + gap),
      y: padT + row * (ch + gap),
      w: cw,
      h: ch,
    };
  }

  function draw() {
    const theme = resolveTheme(element);
    const { width: w, height: h } = measure();
    const dpr = window.devicePixelRatio || 1;
    if (canvas.width !== Math.round(w * dpr) || canvas.height !== Math.round(h * dpr)) {
      canvas.width = Math.round(w * dpr);
      canvas.height = Math.round(h * dpr);
    }
    const ctx = canvas.getContext('2d');
    if (!ctx) return;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);

    const isLight = theme.mode === 'light';
    const scaleSet = SCALES[scaleName] ?? SCALES.minor;
    const rootCol = theme.accent;
    const scaleCol = theme.accentAlt;

    ctx.fillStyle = theme.surfaces.well;
    ctx.fillRect(0, 0, w, h);

    ctx.font = `700 9.5px ${theme.typography.mono}`;
    ctx.textBaseline = 'middle';
    ctx.fillStyle = rootCol;
    ctx.fillText('ISOMORPHIC 4THS LATTICE', 8, 12);
    ctx.textAlign = 'right';
    ctx.fillStyle = theme.ink.dim;
    ctx.fillText(`${NOTE_NAMES[root]} ${scaleName.toUpperCase()} · GLIDE TO PLAY`, w - 8, 12);
    ctx.textAlign = 'left';

    for (let r = 0; r < rows; r++) {
      for (let c = 0; c < cols; c++) {
        const midi = cellMidi(c, r);
        const rel = (((midi - root) % 12) + 12) % 12;
        const isRoot = rel === 0;
        const inScale = scaleSet.has(rel);
        const isActive = activeNotes.has(midi);
        const rect = cellRect(c, r, w, h);

        ctx.fillStyle = isActive
          ? theme.status.warn
          : isRoot
            ? withAlpha(rootCol, isLight ? 0.34 : 0.32)
            : inScale
              ? withAlpha(scaleCol, isLight ? 0.16 : 0.18)
              : theme.surfaces.panelAlt;
        ctx.beginPath();
        ctx.roundRect(rect.x, rect.y, rect.w, rect.h, theme.radii.control);
        ctx.fill();

        ctx.strokeStyle = isActive
          ? theme.status.warn
          : isRoot
            ? rootCol
            : inScale
              ? withAlpha(scaleCol, 0.55)
              : theme.surfaces.border;
        ctx.lineWidth = isRoot || isActive ? 1.4 : 1;
        ctx.stroke();

        ctx.fillStyle = isActive
          ? '#09111a'
          : isRoot
            ? isLight
              ? theme.ink.text
              : '#ffffff'
            : inScale
              ? theme.ink.text
              : theme.ink.dim;
        ctx.font = `${isRoot ? 700 : 600} 8.5px ${theme.typography.mono}`;
        ctx.textAlign = 'center';
        ctx.fillText(noteLabel(midi), rect.x + rect.w / 2, rect.y + rect.h / 2 + 0.5);
      }
    }
    ctx.textAlign = 'left';

    ctx.strokeStyle = theme.surfaces.border;
    ctx.strokeRect(0.5, 0.5, w - 1, h - 1);
  }

  function cellAt(e) {
    const rect = canvas.getBoundingClientRect();
    const px = e.clientX - rect.left;
    const py = e.clientY - rect.top;
    const { width: w, height: h } = measure();
    for (let r = 0; r < rows; r++) {
      for (let c = 0; c < cols; c++) {
        const cr = cellRect(c, r, w, h);
        if (px >= cr.x && px <= cr.x + cr.w && py >= cr.y && py <= cr.y + cr.h) {
          return cellMidi(c, r);
        }
      }
    }
    return null;
  }

  function releasePointer(pid) {
    const prev = pointerNotes.get(pid);
    if (prev !== undefined) {
      pointerNotes.delete(pid);
      activeNotes.delete(prev);
      onNoteOff(prev);
      draw();
    }
  }

  canvas.addEventListener('pointerdown', (e) => {
    if (e.pointerType === 'mouse' && e.button !== undefined && e.button !== 0) return;
    e.preventDefault();
    try {
      canvas.setPointerCapture?.(e.pointerId);
    } catch {}
    const midi = cellAt(e);
    if (midi !== null) {
      pointerNotes.set(e.pointerId, midi);
      activeNotes.add(midi);
      onNoteOn(midi, 102);
      draw();
    }
  });
  canvas.addEventListener('pointermove', (e) => {
    if (!pointerNotes.has(e.pointerId)) return;
    e.preventDefault();
    const midi = cellAt(e);
    const prev = pointerNotes.get(e.pointerId);
    if (midi !== null && midi !== prev) {
      activeNotes.delete(prev);
      onNoteOff(prev);
      pointerNotes.set(e.pointerId, midi);
      activeNotes.add(midi);
      onNoteOn(midi, 96);
      draw();
    }
  });
  for (const ev of ['pointerup', 'pointercancel', 'lostpointercapture']) {
    canvas.addEventListener(ev, (e) => releasePointer(e.pointerId));
  }

  const unsub = onThemeChange(draw);
  const stopResize = observeResize(element, draw);
  draw();

  return finishMount(
    {
      setScale(nextRoot, nextScale) {
        if (nextRoot !== undefined) root = ((Math.round(nextRoot) % 12) + 12) % 12;
        if (nextScale && SCALES[nextScale]) scaleName = nextScale;
        draw();
      },
      paint: draw,
      destroy() {
        unsub();
        stopResize();
      },
    },
    spec,
  );
}

// ── 4. Horizontal Signal-Flow Module Chain Rack Strip ────────────────────────

const DEFAULT_CHAIN = [
  {
    id: 'osc',
    name: 'WT OSC',
    kind: 'SOURCE',
    palette: 'cyan',
    bypassed: false,
    mix: 1,
    level: 0.74,
  },
  {
    id: 'fold',
    name: 'WAVEFOLD',
    kind: 'SHAPER',
    palette: 'amber',
    bypassed: false,
    mix: 0.58,
    level: 0.81,
  },
  {
    id: 'flt',
    name: 'LADDER 24',
    kind: 'FILTER',
    palette: 'blue',
    bypassed: false,
    mix: 1,
    level: 0.68,
  },
  {
    id: 'dly',
    name: 'MOD DELAY',
    kind: 'TIME',
    palette: 'violet',
    bypassed: false,
    mix: 0.34,
    level: 0.64,
  },
  {
    id: 'fdn',
    name: 'JOT FDN',
    kind: 'SPACE',
    palette: 'green',
    bypassed: false,
    mix: 0.42,
    level: 0.62,
  },
  {
    id: 'lim',
    name: 'TP LIMIT',
    kind: 'MASTER',
    palette: 'red',
    bypassed: false,
    mix: 1,
    level: 0.78,
  },
];

export function mountChainRack(element, spec = {}) {
  const { canvas, measure } = setupCanvas(element, spec.width ?? 900, spec.height ?? 104);
  let modules = (spec.modules ?? DEFAULT_CHAIN).map((m, i) => ({
    id: m.id ?? `mod-${i}`,
    name: m.name ?? `MOD ${i + 1}`,
    kind: m.kind ?? 'FX',
    palette: m.palette ?? ['cyan', 'amber', 'blue', 'violet', 'green', 'red'][i % 6],
    bypassed: Boolean(m.bypassed),
    mix: clamp(Number(m.mix ?? 1), 0, 1),
    level: clamp(Number(m.level ?? 0.65), 0, 1),
  }));
  let inspectedTap = spec.inspectedTap ?? 2;
  let dragIdx = -1;
  let dragOverIdx = -1;
  const onReorder = typeof spec.onReorder === 'function' ? spec.onReorder : () => {};
  const onToggleBypass = typeof spec.onToggleBypass === 'function' ? spec.onToggleBypass : () => {};
  const onInspectTap = typeof spec.onInspectTap === 'function' ? spec.onInspectTap : () => {};

  function slotMetrics(w, h) {
    const padX = 12;
    const padT = 14;
    const padB = 12;
    const gap = 24; // inter-stage cable + micro-meter + tap dot
    const n = Math.max(1, modules.length);
    const modW = Math.max(82, (w - padX * 2 - gap * (n - 1)) / n);
    const modH = Math.max(54, h - padT - padB);
    return { padX, padT, gap, modW, modH };
  }

  function draw() {
    const theme = resolveTheme(element);
    const { width: w, height: h } = measure();
    const dpr = window.devicePixelRatio || 1;
    if (canvas.width !== Math.round(w * dpr) || canvas.height !== Math.round(h * dpr)) {
      canvas.width = Math.round(w * dpr);
      canvas.height = Math.round(h * dpr);
    }
    const ctx = canvas.getContext('2d');
    if (!ctx) return;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);

    const isLight = theme.mode === 'light';
    ctx.fillStyle = theme.surfaces.well;
    ctx.fillRect(0, 0, w, h);

    const m = slotMetrics(w, h);
    const midY = m.padT + m.modH * 0.5;

    modules.forEach((mod, idx) => {
      const x = m.padX + idx * (m.modW + m.gap);
      const y = m.padT;
      const col = resolvePalette(theme, mod.palette, theme.accent);

      // Inter-stage wire, live micro-meter & clickable tap inspection node
      if (idx < modules.length - 1) {
        const wx0 = x + m.modW;
        const wx1 = wx0 + m.gap;
        const wmid = (wx0 + wx1) * 0.5;
        const isTap = idx === inspectedTap;

        ctx.strokeStyle = isTap ? theme.status.warn : theme.surfaces.borderStrong;
        ctx.lineWidth = isTap ? 2 : 1.5;
        ctx.beginPath();
        ctx.moveTo(wx0, midY);
        ctx.lineTo(wx1, midY);
        ctx.stroke();

        // Vertical micro-meter bar sitting beside wire
        const mH = 22;
        const fillH = Math.round(clamp(mod.bypassed ? 0.12 : mod.level, 0, 1) * mH);
        ctx.fillStyle = theme.surfaces.panelAlt;
        ctx.fillRect(wmid - 2.5, midY - mH - 6, 5, mH);
        ctx.fillStyle = mod.bypassed ? theme.ink.dim : theme.status.live;
        ctx.fillRect(wmid - 2, midY - 6 - fillH, 4, fillH);

        // Clickable tap scope ring
        ctx.beginPath();
        ctx.arc(wmid, midY, isTap ? 5.2 : 3.8, 0, Math.PI * 2);
        ctx.fillStyle = isTap ? theme.status.warn : theme.surfaces.panel;
        ctx.fill();
        ctx.strokeStyle = isTap ? '#ffffff' : col;
        ctx.lineWidth = 1.4;
        ctx.stroke();
      }

      // Module card body
      const isDragged = idx === dragIdx;
      const isDrop = idx === dragOverIdx && dragIdx >= 0 && dragIdx !== dragOverIdx;
      ctx.fillStyle = mod.bypassed
        ? theme.surfaces.panelAlt
        : mixHex(theme.surfaces.panel, col, isDragged ? 0.24 : 0.08);
      ctx.beginPath();
      ctx.roundRect(x, y, m.modW, m.modH, theme.radii.card);
      ctx.fill();

      // Top color rail
      ctx.fillStyle = mod.bypassed ? theme.surfaces.border : col;
      ctx.fillRect(x + 1, y + 1, m.modW - 2, 3);

      ctx.strokeStyle = isDrop ? theme.status.warn : isDragged ? col : theme.surfaces.borderStrong;
      ctx.lineWidth = isDrop || isDragged ? 1.6 : 1;
      ctx.beginPath();
      ctx.roundRect(x + 0.5, y + 0.5, m.modW - 1, m.modH - 1, theme.radii.card);
      ctx.stroke();

      // Bypass LED button top-left
      const ledX = x + 12;
      const ledY = y + 16;
      ctx.beginPath();
      ctx.arc(ledX, ledY, 4.2, 0, Math.PI * 2);
      ctx.fillStyle = mod.bypassed ? theme.surfaces.control : theme.status.live;
      ctx.fill();
      ctx.strokeStyle = theme.surfaces.borderStrong;
      ctx.lineWidth = 1;
      ctx.stroke();

      // Module kind & name
      ctx.font = `700 7.5px ${theme.typography.mono}`;
      ctx.textBaseline = 'middle';
      ctx.fillStyle = theme.ink.dim;
      ctx.fillText(mod.kind, x + 22, y + 16);

      ctx.font = `700 10.5px ${theme.typography.mono}`;
      ctx.fillStyle = mod.bypassed ? theme.ink.dim : theme.ink.text;
      ctx.fillText(mod.name, x + 10, y + 34);

      // Bottom wet/dry mini-bar
      const barX = x + 10;
      const barY = y + m.modH - 14;
      const barW = m.modW - 20;
      ctx.fillStyle = isLight ? mixHex(theme.surfaces.well, '#000000', 0.08) : '#090c12';
      ctx.fillRect(barX, barY, barW, 5);
      ctx.fillStyle = mod.bypassed ? theme.ink.dim : col;
      ctx.fillRect(barX, barY, Math.round(barW * mod.mix), 5);
    });

    ctx.strokeStyle = theme.surfaces.border;
    ctx.lineWidth = 1;
    ctx.strokeRect(0.5, 0.5, w - 1, h - 1);
  }

  let chainPointerId = null;
  canvas.addEventListener('pointerdown', (e) => {
    if (e.isPrimary === false) return;
    if (e.pointerType === 'mouse' && e.button !== undefined && e.button !== 0) return;
    e.preventDefault();
    const rect = canvas.getBoundingClientRect();
    const px = e.clientX - rect.left;
    const py = e.clientY - rect.top;
    const { width: w, height: h } = measure();
    const m = slotMetrics(w, h);
    const midY = m.padT + m.modH * 0.5;

    // Check tap inspection dots between modules
    for (let i = 0; i < modules.length - 1; i++) {
      const wmid = m.padX + i * (m.modW + m.gap) + m.modW + m.gap * 0.5;
      if (Math.hypot(px - wmid, py - midY) <= 12) {
        inspectedTap = i;
        onInspectTap({ index: i, afterModule: modules[i].id });
        draw();
        return;
      }
    }

    // Check module cards
    for (let i = 0; i < modules.length; i++) {
      const x = m.padX + i * (m.modW + m.gap);
      if (px >= x && px <= x + m.modW && py >= m.padT && py <= m.padT + m.modH) {
        // Click bypass LED
        if (Math.hypot(px - (x + 12), py - (m.padT + 16)) <= 10) {
          modules[i].bypassed = !modules[i].bypassed;
          onToggleBypass({ id: modules[i].id, bypassed: modules[i].bypassed });
          draw();
          return;
        }
        dragIdx = i;
        dragOverIdx = i;
        chainPointerId = e.pointerId;
        try {
          canvas.setPointerCapture?.(e.pointerId);
        } catch {}
        draw();
        return;
      }
    }
  });

  canvas.addEventListener('pointermove', (e) => {
    if (dragIdx < 0 || (chainPointerId !== null && e.pointerId !== chainPointerId)) return;
    e.preventDefault();
    const rect = canvas.getBoundingClientRect();
    const px = e.clientX - rect.left;
    const { width: w, height: h } = measure();
    const m = slotMetrics(w, h);
    const idx = clamp(Math.floor((px - m.padX) / (m.modW + m.gap)), 0, modules.length - 1);
    if (idx !== dragOverIdx) {
      dragOverIdx = idx;
      draw();
    }
  });

  const finishChainDrag = (e, commit) => {
    if (chainPointerId !== null && e.pointerId !== chainPointerId) return;
    if (commit && dragIdx >= 0 && dragOverIdx >= 0 && dragIdx !== dragOverIdx) {
      const [moved] = modules.splice(dragIdx, 1);
      modules.splice(dragOverIdx, 0, moved);
      onReorder(modules.map((mod) => ({ ...mod })));
    }
    dragIdx = -1;
    dragOverIdx = -1;
    chainPointerId = null;
    draw();
  };
  canvas.addEventListener('pointerup', (e) => finishChainDrag(e, true));
  canvas.addEventListener('pointercancel', (e) => finishChainDrag(e, false));
  canvas.addEventListener('lostpointercapture', (e) => finishChainDrag(e, false));

  const unsub = onThemeChange(draw);
  const stopResize = observeResize(element, draw);
  draw();

  return finishMount(
    {
      setModules(next) {
        modules = (next ?? []).map((mod, i) => ({ ...mod, id: mod.id ?? `mod-${i}` }));
        draw();
      },
      getModules: () => modules.map((mod) => ({ ...mod })),
      setLevels(map) {
        for (const mod of modules) {
          if (map?.[mod.id] !== undefined) mod.level = clamp(Number(map[mod.id]), 0, 1);
        }
        draw();
      },
      setInspectedTap(idx) {
        inspectedTap = clamp(Math.round(idx), 0, Math.max(0, modules.length - 2));
        draw();
      },
      paint: draw,
      destroy() {
        unsub();
        stopResize();
      },
    },
    spec,
  );
}
