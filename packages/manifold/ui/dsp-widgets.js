// @ts-self-types="./dsp-widgets.d.ts"
// Reusable DSP visualizers and playable musical surfaces ported & generalized
// DSP visual widgets: ADSR envelope editor, multi-band parametric EQ, and live LFO scope.
// Zero dependencies, bound cleanly to any Manifold Device, and live-reactive to ThemeTokens.
import { fillRoundedRect, strokeRoundedRect } from './compact-slider.js';
import { enableTouchSurface } from './touch-drag.js';
import { getSharedAnnouncer } from './a11y.js';
import {
  observeResize,
  onThemeChange,
  resolvePalettePair,
  resolveTheme,
  withAlpha,
  finishMount,
} from './theme.js';

const clamp = (v, lo, hi) => Math.max(lo, Math.min(hi, v));

function setupCanvas(element, className, paintFn) {
  element.classList?.add?.('mf-widget', className);
  enableTouchSurface(element);
  const canvas = document.createElement('canvas');
  canvas.style.display = 'block';
  canvas.style.width = '100%';
  canvas.style.height = '100%';
  enableTouchSurface(canvas);
  element.replaceChildren(canvas);

  let disposed = false;
  const paint = () => {
    if (!disposed) paintFn(canvas);
  };
  const stopResize = observeResize(element, paint);
  const unsubTheme = onThemeChange(() => paint());
  let initRafId = null;
  if (typeof globalThis.requestAnimationFrame === 'function') {
    initRafId = globalThis.requestAnimationFrame(() => {
      initRafId = null;
      paint();
    });
  }
  return {
    canvas,
    paint,
    cleanup() {
      disposed = true;
      if (initRafId !== null && typeof globalThis.cancelAnimationFrame === 'function') {
        globalThis.cancelAnimationFrame(initRafId);
        initRafId = null;
      }
      unsubTheme();
      stopResize();
      element.replaceChildren();
    },
  };
}

function getCtx(canvas, element, fallbackW, fallbackH) {
  const w = element.clientWidth || fallbackW;
  const h = element.clientHeight || fallbackH;
  const rect = element.getBoundingClientRect?.();
  const scale = rect && element.clientWidth ? rect.width / Math.max(1, element.clientWidth) : 1;
  const ratio = Math.min((globalThis.devicePixelRatio || 1) * scale, 3);
  const pw = Math.max(1, Math.round(w * ratio));
  const ph = Math.max(1, Math.round(h * ratio));
  if (canvas.width !== pw || canvas.height !== ph) {
    canvas.width = pw;
    canvas.height = ph;
  }
  const ctx = canvas.getContext('2d');
  ctx.setTransform(ratio, 0, 0, ratio, 0, 0);
  ctx.clearRect(0, 0, w, h);
  return { ctx, w, h };
}

// ── ADSR Envelope Editor ───────────────────────────────────────────────────

export function mountAdsr(element, spec = {}) {
  let state = {
    attack: clamp(Number(spec.attack ?? 0.02), 0.001, 5),
    decay: clamp(Number(spec.decay ?? 0.22), 0.001, 5),
    sustain: clamp(Number(spec.sustain ?? 0.65), 0, 1),
    release: clamp(Number(spec.release ?? 0.45), 0.001, 10),
  };
  const title = spec.title ?? '';
  const ariaTitle = title || 'Envelope';
  const paletteKey = typeof spec.palette === 'string' ? spec.palette : 'pink';
  const colourOverride = spec.colour ?? null;
  let dragIdx = -1;
  let selectedStage = 0; // 0: Attack, 1: Decay, 2: Sustain, 3: Release
  let onChange = typeof spec.onChange === 'function' ? spec.onChange : () => {};

  if (spec.height) element.style.height = `${spec.height}px`;
  else element.style.height = '110px';
  element.style.touchAction = 'none';
  element.tabIndex = 0;
  element.setAttribute('role', 'application');
  element.setAttribute('aria-roledescription', 'ADSR envelope editor');
  element.setAttribute('aria-label', `${ariaTitle} envelope editor`);

  const fmtMs = (s) => (s < 1 ? `${Math.round(s * 1000)}ms` : `${s.toFixed(2)}s`);
  const stageLabel = () => {
    const names = [
      `Attack ${fmtMs(state.attack)}`,
      `Decay ${fmtMs(state.decay)}`,
      `Sustain ${Math.round(state.sustain * 100)}%`,
      `Release ${fmtMs(state.release)}`,
    ];
    return `${names[selectedStage]} (${names.join(', ')})`;
  };
  const syncAria = (announce = false) => {
    const text = stageLabel();
    element.setAttribute('aria-valuetext', text);
    if (announce) getSharedAnnouncer(element).announce(`${ariaTitle}: ${text}`);
  };
  syncAria(false);

  function computePoints(w, h) {
    const pad = 8;
    const top = 20;
    const bottom = h - 10;
    const hold = 0.45;
    const total = Math.max(0.1, state.attack + state.decay + hold + state.release);
    const gw = Math.max(20, w - pad * 2);
    const ax = pad + (state.attack / total) * gw;
    const dx = ax + (state.decay / total) * gw;
    const sx = dx + (hold / total) * gw;
    const sy = top + (1 - state.sustain) * (bottom - top);
    return {
      pad,
      top,
      bottom,
      gw,
      pts: [
        { x: pad, y: bottom },
        { x: ax, y: top },
        { x: dx, y: sy },
        { x: sx, y: sy },
        { x: w - pad, y: bottom },
      ],
    };
  }

  const { paint, cleanup } = setupCanvas(element, 'mf-adsr', (canvas) => {
    const { ctx, w, h } = getCtx(canvas, element, 220, 110);
    const theme = resolveTheme(element);
    const r = theme.radii.well;
    const colour = colourOverride ?? resolvePalettePair(theme, paletteKey).colour;

    fillRoundedRect(ctx, 0.5, 0.5, w - 1, h - 1, r, theme.surfaces.well);
    ctx.strokeStyle = theme.surfaces.grid;
    ctx.lineWidth = 1;
    for (let i = 1; i < 4; i++) {
      const gx = Math.round((w * i) / 4) + 0.5;
      const gy = Math.round((h * i) / 4) + 0.5;
      ctx.beginPath();
      ctx.moveTo(gx, 1);
      ctx.lineTo(gx, h - 1);
      ctx.moveTo(1, gy);
      ctx.lineTo(w - 1, gy);
      ctx.stroke();
    }

    const { bottom, pts } = computePoints(w, h);
    ctx.fillStyle = withAlpha(colour, theme.mode === 'light' ? 0.16 : 0.18);
    ctx.beginPath();
    ctx.moveTo(pts[0].x, bottom);
    for (let i = 1; i < pts.length; i++) ctx.lineTo(pts[i].x, pts[i].y);
    ctx.lineTo(pts[4].x, bottom);
    ctx.closePath();
    ctx.fill();

    ctx.strokeStyle = colour;
    ctx.lineWidth = 2;
    ctx.beginPath();
    pts.forEach((p, i) => (i ? ctx.lineTo(p.x, p.y) : ctx.moveTo(p.x, p.y)));
    ctx.stroke();

    for (let i = 1; i <= 3; i++) {
      ctx.fillStyle = dragIdx === i ? colour : theme.surfaces.well;
      ctx.strokeStyle = colour;
      ctx.lineWidth = 1.8;
      ctx.beginPath();
      ctx.arc(pts[i].x, pts[i].y, dragIdx === i ? 5 : 4, 0, Math.PI * 2);
      ctx.fill();
      ctx.stroke();
    }

    ctx.font = `600 9.5px ${theme.typography.mono}`;
    ctx.textBaseline = 'top';
    let readout = `A ${fmtMs(state.attack)} · D ${fmtMs(state.decay)} · S ${Math.round(state.sustain * 100)}% · R ${fmtMs(state.release)}`;
    if (ctx.measureText(readout).width + 12 > w) {
      readout = `A${fmtMs(state.attack)} D${fmtMs(state.decay)} S${Math.round(state.sustain * 100)}% R${fmtMs(state.release)}`;
    }
    const showTitle =
      w >= 250 &&
      Boolean(title) &&
      ctx.measureText(title).width + ctx.measureText(readout).width + 20 <= w;
    if (showTitle) {
      ctx.fillStyle = colour;
      ctx.textAlign = 'left';
      ctx.fillText(title, 6, 5);
    }
    ctx.fillStyle = theme.ink.wellMuted ?? theme.ink.muted;
    ctx.textAlign = 'right';
    ctx.fillText(readout, w - 6, 5, Math.max(20, w - 12));
    ctx.textAlign = 'left';

    strokeRoundedRect(
      ctx,
      0.5,
      0.5,
      w - 1,
      h - 1,
      r,
      dragIdx > 0 ? colour : theme.surfaces.border,
      1,
    );
  });

  let adsrPointerId = null;
  element.addEventListener('pointerdown', (e) => {
    if (e.isPrimary === false) return;
    if (e.pointerType === 'mouse' && e.button !== undefined && e.button !== 0) return;
    const rect = element.getBoundingClientRect();
    const x = e.clientX - rect.left;
    const y = e.clientY - rect.top;
    const { pts } = computePoints(rect.width, rect.height);
    const hitR = e.pointerType === 'touch' ? 24 : 13;
    let bestIdx = -1;
    let bestD = hitR;
    for (let i = 1; i <= 3; i++) {
      const d = Math.hypot(x - pts[i].x, y - pts[i].y);
      if (d <= bestD) {
        bestD = d;
        bestIdx = i;
      }
    }
    if (bestIdx >= 1) {
      e.preventDefault();
      dragIdx = bestIdx;
      adsrPointerId = e.pointerId;
      try {
        element.setPointerCapture?.(e.pointerId);
      } catch {}
      paint();
    }
  });
  element.addEventListener('pointermove', (e) => {
    if (dragIdx < 0 || (adsrPointerId !== null && e.pointerId !== adsrPointerId)) return;
    e.preventDefault();
    const rect = element.getBoundingClientRect();
    const x = clamp(e.clientX - rect.left, 8, rect.width - 8);
    const y = clamp(e.clientY - rect.top, 20, rect.height - 10);
    const { pad, top, bottom, gw } = computePoints(rect.width, rect.height);
    const fracX = clamp((x - pad) / gw, 0.01, 0.99);
    const fracY = clamp(1 - (y - top) / Math.max(1, bottom - top), 0, 1);
    if (dragIdx === 1) {
      state = { ...state, attack: clamp(Math.pow(fracX, 2) * 3, 0.001, 5) };
    } else if (dragIdx === 2) {
      state = {
        ...state,
        decay: clamp(Math.pow(fracX, 1.8) * 3, 0.005, 5),
        sustain: fracY,
      };
    } else if (dragIdx === 3) {
      state = {
        ...state,
        sustain: fracY,
        release: clamp(Math.pow(1 - fracX, 1.6) * 5, 0.005, 10),
      };
    }
    paint();
    onChange({ ...state });
  });
  for (const ev of ['pointerup', 'pointercancel', 'lostpointercapture']) {
    element.addEventListener(ev, (e) => {
      if (adsrPointerId !== null && e.pointerId !== adsrPointerId) return;
      if (dragIdx >= 0) {
        dragIdx = -1;
        adsrPointerId = null;
        paint();
        syncAria(false);
      }
    });
  }

  element.addEventListener('keydown', (e) => {
    const fine = e.shiftKey;
    if (e.key === '[' || e.key === ']') {
      e.preventDefault();
      selectedStage = (selectedStage + (e.key === ']' ? 1 : 3)) % 4;
      syncAria(true);
      paint();
      return;
    }
    if (e.key >= '1' && e.key <= '4') {
      e.preventDefault();
      selectedStage = Number(e.key) - 1;
      syncAria(true);
      paint();
      return;
    }
    let dir = 0;
    if (e.key === 'ArrowUp' || e.key === 'ArrowRight') dir = 1;
    else if (e.key === 'ArrowDown' || e.key === 'ArrowLeft') dir = -1;
    else if (e.key === 'PageUp') dir = 4;
    else if (e.key === 'PageDown') dir = -4;
    else if (e.key !== 'Home' && e.key !== 'End') return;

    e.preventDefault();
    const keys = ['attack', 'decay', 'sustain', 'release'];
    const bounds = [
      [0.001, 5],
      [0.001, 5],
      [0, 1],
      [0.001, 10],
    ];
    const k = keys[selectedStage];
    const [lo, hi] = bounds[selectedStage];
    let nextVal = state[k];
    if (e.key === 'Home') nextVal = lo;
    else if (e.key === 'End') nextVal = hi;
    else if (k === 'sustain') nextVal = clamp(nextVal + dir * (fine ? 0.01 : 0.05), lo, hi);
    else {
      const mult = Math.pow(fine ? 1.03 : 1.15, dir);
      nextVal = clamp(nextVal * mult, lo, hi);
    }
    state = { ...state, [k]: nextVal };
    paint();
    syncAria(true);
    onChange({ ...state });
  });

  paint();
  return finishMount(
    {
      element,
      paint,
      getValues: () => ({ ...state }),
      setValues(next) {
        state = {
          attack: clamp(Number(next.attack ?? state.attack), 0.001, 5),
          decay: clamp(Number(next.decay ?? state.decay), 0.001, 5),
          sustain: clamp(Number(next.sustain ?? state.sustain), 0, 1),
          release: clamp(Number(next.release ?? state.release), 0.001, 10),
        };
        paint();
      },
      onChange(cb) {
        onChange = typeof cb === 'function' ? cb : () => {};
      },
      destroy() {
        cleanup();
      },
    },
    spec,
  );
}

// ── Multi-Band Parametric EQ ────────────────────────────────────────────────

function bandDbAt(band, freq) {
  if (!band.enabled) return 0;
  const f0 = Math.max(20, band.freq);
  const q = Math.max(0.2, band.q ?? 1);
  const g = band.gain ?? 0;
  const ratio = freq / f0;
  const oct = Math.log2(Math.max(1e-4, ratio));
  if (band.type === 'lowshelf') {
    const t = 1 / (1 + Math.exp(oct * 3.2 * q));
    return g * t;
  }
  if (band.type === 'highshelf') {
    const t = 1 / (1 + Math.exp(-oct * 3.2 * q));
    return g * t;
  }
  if (band.type === 'lowpass') {
    return oct > 0 ? -12 * oct * Math.min(2, q) : 0;
  }
  if (band.type === 'highpass') {
    return oct < 0 ? 12 * oct * Math.min(2, q) : 0;
  }
  // Peaking bell
  const bw = 1.15 / q;
  return g * Math.exp(-0.5 * (oct / Math.max(0.08, bw)) ** 2);
}

const DEFAULT_EQ_BANDS = [
  { type: 'lowshelf', freq: 95, gain: 2.5, q: 0.8, enabled: true, palette: 'amber' },
  { type: 'peak', freq: 420, gain: -2.0, q: 1.4, enabled: true, palette: 'cyan' },
  { type: 'peak', freq: 2400, gain: 3.5, q: 1.2, enabled: true, palette: 'blue' },
  { type: 'highshelf', freq: 8200, gain: 2.0, q: 0.75, enabled: true, palette: 'violet' },
];

export function mountEq(element, spec = {}) {
  let bands = (spec.bands ?? DEFAULT_EQ_BANDS).map((b, i) => ({
    type: b.type ?? 'peak',
    freq: clamp(Number(b.freq ?? 1000), 20, 20000),
    gain: clamp(Number(b.gain ?? 0), -18, 18),
    q: clamp(Number(b.q ?? 1), 0.25, 10),
    enabled: b.enabled !== false,
    palette: b.palette ?? ['amber', 'cyan', 'blue', 'violet', 'pink', 'green'][i % 6],
  }));
  const title = spec.title ?? 'EQ';
  let selected = -1;
  let dragging = false;
  let onChange = typeof spec.onChange === 'function' ? spec.onChange : () => {};

  if (spec.height) element.style.height = `${spec.height}px`;
  else element.style.height = '118px';
  element.style.touchAction = 'none';
  element.tabIndex = 0;
  element.setAttribute('role', 'application');
  element.setAttribute('aria-roledescription', 'parametric EQ');
  element.setAttribute('aria-label', `${title} parametric EQ`);

  const describeBand = (idx) => {
    const b = bands[idx];
    if (!b) return `${bands.length} bands`;
    const fTxt = b.freq >= 1000 ? `${(b.freq / 1000).toFixed(2)} kHz` : `${Math.round(b.freq)} Hz`;
    const gTxt = `${b.gain >= 0 ? '+' : ''}${b.gain.toFixed(1)} dB`;
    return `Band ${idx + 1}${b.enabled ? '' : ' muted'}, ${fTxt}, ${gTxt}, Q ${b.q.toFixed(1)}`;
  };
  const syncEqAria = (announce = false) => {
    const idx = selected >= 0 ? selected : 0;
    const text = describeBand(idx);
    element.setAttribute('aria-valuetext', text);
    if (announce) getSharedAnnouncer(element).announce(`${title}: ${text}`);
  };
  syncEqAria(false);

  const freqToX = (f, w) => (Math.log(clamp(f, 20, 20000) / 20) / Math.log(1000)) * (w - 16) + 8;
  const xToFreq = (x, w) => 20 * Math.pow(1000, clamp((x - 8) / Math.max(1, w - 16), 0, 1));
  const dbToY = (db, h) => 18 + ((18 - clamp(db, -18, 18)) / 36) * Math.max(10, h - 28);
  const yToDb = (y, h) => clamp(18 - ((y - 18) / Math.max(10, h - 28)) * 36, -18, 18);

  const { paint, cleanup } = setupCanvas(element, 'mf-eq', (canvas) => {
    const { ctx, w, h } = getCtx(canvas, element, 280, 118);
    const theme = resolveTheme(element);
    const r = theme.radii.well;

    fillRoundedRect(ctx, 0.5, 0.5, w - 1, h - 1, r, theme.surfaces.well);

    // Log frequency grid + dB grid
    ctx.strokeStyle = theme.surfaces.grid;
    ctx.lineWidth = 1;
    for (const f of [50, 100, 250, 500, 1000, 2500, 5000, 10000]) {
      const gx = Math.round(freqToX(f, w)) + 0.5;
      ctx.beginPath();
      ctx.moveTo(gx, 1);
      ctx.lineTo(gx, h - 1);
      ctx.stroke();
    }
    for (const db of [-12, 0, 12]) {
      const gy = Math.round(dbToY(db, h)) + 0.5;
      ctx.strokeStyle = db === 0 ? theme.surfaces.borderStrong : theme.surfaces.grid;
      ctx.beginPath();
      ctx.moveTo(1, gy);
      ctx.lineTo(w - 1, gy);
      ctx.stroke();
    }

    // Combined response curve
    const zeroY = dbToY(0, h);
    const samples = Math.max(48, Math.min(240, Math.round(w / 2)));
    const curve = [];
    for (let i = 0; i <= samples; i++) {
      const x = 8 + (i / samples) * (w - 16);
      const f = xToFreq(x, w);
      let db = 0;
      for (const b of bands) db += bandDbAt(b, f);
      curve.push([x, dbToY(db, h)]);
    }

    ctx.fillStyle = withAlpha(theme.accent, theme.mode === 'light' ? 0.14 : 0.16);
    ctx.beginPath();
    ctx.moveTo(curve[0][0], zeroY);
    for (const [x, y] of curve) ctx.lineTo(x, y);
    ctx.lineTo(curve[curve.length - 1][0], zeroY);
    ctx.closePath();
    ctx.fill();

    ctx.strokeStyle = theme.accent;
    ctx.lineWidth = 1.8;
    ctx.beginPath();
    curve.forEach(([x, y], i) => (i ? ctx.lineTo(x, y) : ctx.moveTo(x, y)));
    ctx.stroke();

    // Band handles
    bands.forEach((b, idx) => {
      const bx = freqToX(b.freq, w);
      const by = dbToY(b.gain, h);
      const col = resolvePalettePair(theme, b.palette).colour;
      const isSel = idx === selected;
      ctx.fillStyle = isSel ? col : theme.surfaces.panel;
      ctx.strokeStyle = col;
      ctx.lineWidth = isSel ? 2 : 1.5;
      ctx.beginPath();
      ctx.arc(bx, by, isSel ? 6.5 : 5, 0, Math.PI * 2);
      ctx.fill();
      ctx.stroke();
      ctx.font = `700 8px ${theme.typography.mono}`;
      ctx.fillStyle = isSel ? theme.ink.accentInk : col;
      ctx.textAlign = 'center';
      ctx.textBaseline = 'middle';
      ctx.fillText(String(idx + 1), bx, by + 0.5);
    });
    ctx.textAlign = 'left';
    ctx.textBaseline = 'top';

    ctx.font = `600 9.5px ${theme.typography.mono}`;
    ctx.fillStyle = theme.ink.wellMuted ?? theme.ink.muted;
    ctx.fillText(title, 6, 4);
    if (selected >= 0 && bands[selected]) {
      const b = bands[selected];
      ctx.textAlign = 'right';
      const fTxt = b.freq >= 1000 ? `${(b.freq / 1000).toFixed(2)}kHz` : `${Math.round(b.freq)}Hz`;
      const gTxt = `${b.gain >= 0 ? '+' : ''}${b.gain.toFixed(1)}dB`;
      ctx.fillStyle = resolvePalettePair(theme, b.palette).colour;
      ctx.fillText(`B${selected + 1} ${fTxt} ${gTxt} Q${b.q.toFixed(1)}`, w - 6, 4);
      ctx.textAlign = 'left';
    }

    strokeRoundedRect(
      ctx,
      0.5,
      0.5,
      w - 1,
      h - 1,
      r,
      dragging ? theme.accent : theme.surfaces.border,
      1,
    );
  });

  let eqPointerId = null;
  element.addEventListener('pointerdown', (e) => {
    if (e.isPrimary === false) return;
    if (e.pointerType === 'mouse' && e.button !== undefined && e.button !== 0) return;
    const rect = element.getBoundingClientRect();
    const x = e.clientX - rect.left;
    const y = e.clientY - rect.top;
    let best = -1;
    let bestD = e.pointerType === 'touch' ? 24 : 16;
    bands.forEach((b, i) => {
      const d = Math.hypot(x - freqToX(b.freq, rect.width), y - dbToY(b.gain, rect.height));
      if (d < bestD) {
        bestD = d;
        best = i;
      }
    });
    if (best >= 0) {
      e.preventDefault();
      selected = best;
      dragging = true;
      eqPointerId = e.pointerId;
      try {
        element.setPointerCapture?.(e.pointerId);
      } catch {}
      paint();
    }
  });
  element.addEventListener('pointermove', (e) => {
    if (!dragging || selected < 0 || (eqPointerId !== null && e.pointerId !== eqPointerId)) return;
    e.preventDefault();
    const rect = element.getBoundingClientRect();
    const b = bands[selected];
    b.freq = xToFreq(e.clientX - rect.left, rect.width);
    b.gain = yToDb(e.clientY - rect.top, rect.height);
    paint();
    onChange(
      selected,
      { ...b },
      bands.map((item) => ({ ...item })),
    );
  });
  for (const ev of ['pointerup', 'pointercancel', 'lostpointercapture']) {
    element.addEventListener(ev, (e) => {
      if (eqPointerId !== null && e.pointerId !== eqPointerId) return;
      if (dragging) {
        dragging = false;
        eqPointerId = null;
        paint();
      }
    });
  }
  element.addEventListener('wheel', (e) => {
    if (selected < 0) return;
    e.preventDefault();
    const b = bands[selected];
    b.q = clamp(b.q * (e.deltaY < 0 ? 1.12 : 0.89), 0.25, 10);
    paint();
    syncEqAria(false);
    onChange(
      selected,
      { ...b },
      bands.map((item) => ({ ...item })),
    );
  });

  element.addEventListener('keydown', (e) => {
    if (!bands.length) return;
    if (selected < 0) selected = 0;
    const fine = e.shiftKey;
    if (e.key === '[' || e.key === ']') {
      e.preventDefault();
      selected = (selected + (e.key === ']' ? 1 : bands.length - 1)) % bands.length;
      paint();
      syncEqAria(true);
      return;
    }
    if (e.key >= '1' && e.key <= '9') {
      const idx = Number(e.key) - 1;
      if (idx < bands.length) {
        e.preventDefault();
        selected = idx;
        paint();
        syncEqAria(true);
      }
      return;
    }
    const b = bands[selected];
    let changed = false;
    if (e.key === 'ArrowRight' || e.key === 'ArrowLeft') {
      const factor = e.key === 'ArrowRight' ? (fine ? 1.01 : 1.06) : fine ? 1 / 1.01 : 1 / 1.06;
      b.freq = clamp(b.freq * factor, 20, 20000);
      changed = true;
    } else if (e.key === 'ArrowUp' || e.key === 'ArrowDown') {
      const step = fine ? 0.25 : 1.0;
      b.gain = clamp(b.gain + (e.key === 'ArrowUp' ? step : -step), -18, 18);
      changed = true;
    } else if (e.key === '+' || e.key === '=' || e.key === 'q') {
      b.q = clamp(b.q * (fine ? 1.04 : 1.15), 0.25, 10);
      changed = true;
    } else if (e.key === '-' || e.key === '_' || e.key === 'Q') {
      b.q = clamp(b.q / (fine ? 1.04 : 1.15), 0.25, 10);
      changed = true;
    } else if (e.key === ' ' || e.key === 'm' || e.key === 'M') {
      b.enabled = !b.enabled;
      changed = true;
    } else if (e.key === '0' || e.key === 'Backspace' || e.key === 'Delete') {
      b.gain = 0;
      changed = true;
    }
    if (!changed) return;
    e.preventDefault();
    paint();
    syncEqAria(true);
    onChange(
      selected,
      { ...b },
      bands.map((item) => ({ ...item })),
    );
  });

  paint();
  return finishMount(
    {
      element,
      paint,
      getBands: () => bands.map((b) => ({ ...b })),
      setBand(idx, patch) {
        if (!bands[idx]) return;
        bands[idx] = { ...bands[idx], ...patch };
        paint();
      },
      setBands(next) {
        if (!Array.isArray(next)) return;
        bands = next.map((b, i) => ({
          type: b.type ?? 'peak',
          freq: clamp(Number(b.freq ?? 1000), 20, 20000),
          gain: clamp(Number(b.gain ?? 0), -18, 18),
          q: clamp(Number(b.q ?? 1), 0.25, 10),
          enabled: b.enabled !== false,
          palette: b.palette ?? ['amber', 'cyan', 'blue', 'violet', 'pink', 'green'][i % 6],
        }));
        paint();
      },
      onChange(cb) {
        onChange = typeof cb === 'function' ? cb : () => {};
      },
      destroy() {
        cleanup();
      },
    },
    spec,
  );
}

// ── Live LFO Scope ──────────────────────────────────────────────────────────

const LFO_SHAPES = ['Sine', 'Triangle', 'Saw', 'Square', 'S&H', 'Noise'];

function evalLfo(shape, p) {
  const ph = ((p % 1) + 1) % 1;
  if (shape === 0 || shape === 'sine') return Math.sin(ph * Math.PI * 2);
  if (shape === 1 || shape === 'triangle') return 1 - Math.abs(ph * 4 - 2);
  if (shape === 2 || shape === 'saw') return ph * 2 - 1;
  if (shape === 3 || shape === 'square') return ph < 0.5 ? 1 : -1;
  const idx = Math.floor(ph * 8);
  const seed = Math.sin(idx * 12.9898 + 0.5) * 43758.5453;
  return (seed - Math.floor(seed)) * 2 - 1;
}

export function mountLfo(element, spec = {}) {
  let shape = spec.shape ?? 0;
  let rate = Number(spec.rate ?? 1.5);
  let depth = clamp(Number(spec.depth ?? 0.8), 0, 1);
  let phase = clamp(Number(spec.phase ?? 0.22), 0, 1);
  const title = spec.title ?? 'LFO';
  const paletteKey = typeof spec.palette === 'string' ? spec.palette : 'violet';

  if (spec.height) element.style.height = `${spec.height}px`;
  else element.style.height = '82px';

  const { paint, cleanup } = setupCanvas(element, 'mf-lfo', (canvas) => {
    const { ctx, w, h } = getCtx(canvas, element, 180, 82);
    const theme = resolveTheme(element);
    const r = theme.radii.well;
    const colour = resolvePalettePair(theme, paletteKey).colour;

    fillRoundedRect(ctx, 0.5, 0.5, w - 1, h - 1, r, theme.surfaces.well);
    const midY = Math.round(h * 0.55) + 0.5;
    ctx.strokeStyle = theme.surfaces.grid;
    ctx.lineWidth = 1;
    ctx.beginPath();
    ctx.moveTo(1, midY);
    ctx.lineTo(w - 1, midY);
    ctx.stroke();

    const amp = Math.max(8, (h - 28) * 0.46) * depth;
    const pad = 6;
    const gw = Math.max(10, w - pad * 2);
    ctx.strokeStyle = colour;
    ctx.lineWidth = 1.8;
    ctx.beginPath();
    const steps = Math.max(40, Math.round(gw));
    for (let i = 0; i <= steps; i++) {
      const t = i / steps;
      const x = pad + t * gw;
      const y = midY - evalLfo(shape, t) * amp;
      if (i === 0) ctx.moveTo(x, y);
      else ctx.lineTo(x, y);
    }
    ctx.stroke();

    // Phase dot
    const px = pad + phase * gw;
    const py = midY - evalLfo(shape, phase) * amp;
    ctx.fillStyle = withAlpha(colour, 0.3);
    ctx.beginPath();
    ctx.arc(px, py, 6, 0, Math.PI * 2);
    ctx.fill();
    ctx.fillStyle = theme.ink.wellText ?? theme.ink.text;
    ctx.beginPath();
    ctx.arc(px, py, 3, 0, Math.PI * 2);
    ctx.fill();

    const shapeName = typeof shape === 'number' ? (LFO_SHAPES[shape] ?? 'Sine') : String(shape);
    ctx.font = `600 9.5px ${theme.typography.mono}`;
    ctx.fillStyle = colour;
    ctx.textBaseline = 'top';
    ctx.fillText(`${title} · ${shapeName}`, 6, 4);
    ctx.fillStyle = theme.ink.wellMuted ?? theme.ink.muted;
    ctx.textAlign = 'right';
    ctx.fillText(`${rate.toFixed(1)} Hz`, w - 6, 4);
    ctx.textAlign = 'left';

    strokeRoundedRect(ctx, 0.5, 0.5, w - 1, h - 1, r, theme.surfaces.border, 1);
  });

  paint();
  return finishMount(
    {
      element,
      paint,
      setState(next = {}) {
        if (next.shape !== undefined) shape = next.shape;
        if (next.rate !== undefined) rate = Number(next.rate);
        if (next.depth !== undefined) depth = clamp(Number(next.depth), 0, 1);
        if (next.phase !== undefined) phase = ((Number(next.phase) % 1) + 1) % 1;
        paint();
      },
      destroy() {
        cleanup();
      },
    },
    spec,
  );
}

// ── Waveform / Oscilloscope (ported from manifold/ui/widgets/waveform.lua) ───

export function mountWaveform(element, spec = {}) {
  let samples =
    spec.samples ??
    Float32Array.from({ length: 128 }, (_, i) => {
      const t = i / 128;
      const env = Math.sin(t * Math.PI);
      return (Math.sin(t * Math.PI * 10) * 0.65 + Math.sin(t * Math.PI * 23) * 0.35) * env;
    });
  let playhead = clamp(Number(spec.playhead ?? 0.34), 0, 1);
  const title = spec.title ?? 'WAVEFORM';
  const paletteKey = typeof spec.palette === 'string' ? spec.palette : 'cyan';
  let dragging = false;
  let onSeek = typeof spec.onSeek === 'function' ? spec.onSeek : () => {};

  if (spec.height) element.style.height = `${spec.height}px`;
  else element.style.height = '82px';
  element.style.touchAction = 'none';

  const { paint, cleanup } = setupCanvas(element, 'mf-waveform', (canvas) => {
    const { ctx, w, h } = getCtx(canvas, element, 200, 82);
    const theme = resolveTheme(element);
    const r = theme.radii.well;
    const colour = resolvePalettePair(theme, paletteKey).colour;

    fillRoundedRect(ctx, 0.5, 0.5, w - 1, h - 1, r, theme.surfaces.well);
    const midY = Math.round(h * 0.55) + 0.5;
    ctx.strokeStyle = theme.surfaces.grid;
    ctx.lineWidth = 1;
    ctx.beginPath();
    ctx.moveTo(1, midY);
    ctx.lineTo(w - 1, midY);
    ctx.stroke();

    const pad = 6;
    const gw = Math.max(10, w - pad * 2);
    const amp = Math.max(8, (h - 24) * 0.45);
    const n = samples.length || 1;

    ctx.fillStyle = withAlpha(colour, theme.mode === 'light' ? 0.16 : 0.18);
    ctx.beginPath();
    ctx.moveTo(pad, midY);
    for (let i = 0; i < n; i++) {
      const x = pad + (i / Math.max(1, n - 1)) * gw;
      ctx.lineTo(x, midY - clamp(samples[i], -1, 1) * amp);
    }
    ctx.lineTo(pad + gw, midY);
    ctx.closePath();
    ctx.fill();

    ctx.strokeStyle = colour;
    ctx.lineWidth = 1.5;
    ctx.beginPath();
    for (let i = 0; i < n; i++) {
      const x = pad + (i / Math.max(1, n - 1)) * gw;
      const y = midY - clamp(samples[i], -1, 1) * amp;
      if (i === 0) ctx.moveTo(x, y);
      else ctx.lineTo(x, y);
    }
    ctx.stroke();

    // Playhead cursor
    const px = pad + playhead * gw;
    ctx.strokeStyle = theme.ink.wellText ?? theme.ink.text;
    ctx.lineWidth = 1.2;
    ctx.beginPath();
    ctx.moveTo(px, 16);
    ctx.lineTo(px, h - 4);
    ctx.stroke();

    ctx.font = `600 9.5px ${theme.typography.mono}`;
    ctx.fillStyle = colour;
    ctx.textBaseline = 'top';
    ctx.fillText(title, 6, 4);

    strokeRoundedRect(ctx, 0.5, 0.5, w - 1, h - 1, r, theme.surfaces.border, 1);
  });

  const seek = (e) => {
    const rect = element.getBoundingClientRect();
    playhead = clamp((e.clientX - rect.left - 6) / Math.max(1, rect.width - 12), 0, 1);
    paint();
    onSeek(playhead);
  };
  let wavePointerId = null;
  element.addEventListener('pointerdown', (e) => {
    if (e.isPrimary === false) return;
    if (e.pointerType === 'mouse' && e.button !== undefined && e.button !== 0) return;
    e.preventDefault();
    dragging = true;
    wavePointerId = e.pointerId;
    try {
      element.setPointerCapture?.(e.pointerId);
    } catch {}
    seek(e);
  });
  element.addEventListener('pointermove', (e) => {
    if (!dragging || (wavePointerId !== null && e.pointerId !== wavePointerId)) return;
    e.preventDefault();
    seek(e);
  });
  for (const ev of ['pointerup', 'pointercancel', 'lostpointercapture']) {
    element.addEventListener(ev, (e) => {
      if (wavePointerId !== null && e.pointerId !== wavePointerId) return;
      dragging = false;
      wavePointerId = null;
    });
  }

  paint();
  return finishMount(
    {
      element,
      paint,
      setSamples(next) {
        samples = next;
        paint();
      },
      setPlayhead(next) {
        playhead = clamp(Number(next) || 0, 0, 1);
        paint();
      },
      onSeek(cb) {
        onSeek = typeof cb === 'function' ? cb : () => {};
      },
      destroy() {
        cleanup();
      },
    },
    spec,
  );
}

// ── Transfer / Shaper Curve (ported from manifold/ui/widgets/curve.lua) ──────

export function mountCurve(element, spec = {}) {
  let drive = clamp(Number(spec.drive ?? 0.45), 0, 1);
  let symmetry = clamp(Number(spec.symmetry ?? 0.5), 0, 1);
  const title = spec.title ?? 'SHAPER';
  const paletteKey = typeof spec.palette === 'string' ? spec.palette : 'amber';
  let sampler =
    typeof spec.sampler === 'function'
      ? spec.sampler
      : (x) => Math.tanh((x + (symmetry - 0.5) * 0.6) * (1 + drive * 6)) / Math.tanh(1 + drive * 6);
  let dragging = false;
  let onChange = typeof spec.onChange === 'function' ? spec.onChange : () => {};

  if (spec.height) element.style.height = `${spec.height}px`;
  else element.style.height = '82px';
  element.style.touchAction = 'none';

  const { paint, cleanup } = setupCanvas(element, 'mf-curve', (canvas) => {
    const { ctx, w, h } = getCtx(canvas, element, 140, 82);
    const theme = resolveTheme(element);
    const r = theme.radii.well;
    const colour = resolvePalettePair(theme, paletteKey).colour;

    fillRoundedRect(ctx, 0.5, 0.5, w - 1, h - 1, r, theme.surfaces.well);
    const cx = Math.round(w / 2) + 0.5;
    const cy = Math.round(h / 2) + 0.5;
    ctx.strokeStyle = theme.surfaces.grid;
    ctx.lineWidth = 1;
    ctx.beginPath();
    ctx.moveTo(cx, 1);
    ctx.lineTo(cx, h - 1);
    ctx.moveTo(1, cy);
    ctx.lineTo(w - 1, cy);
    ctx.stroke();

    const pad = 8;
    const gw = Math.max(10, w - pad * 2);
    const gh = Math.max(10, h - 24);
    const top = 16;

    // Linear reference diagonal
    ctx.strokeStyle = theme.surfaces.border;
    ctx.setLineDash([2, 3]);
    ctx.beginPath();
    ctx.moveTo(pad, top + gh);
    ctx.lineTo(pad + gw, top);
    ctx.stroke();
    ctx.setLineDash([]);

    // Transfer curve
    ctx.strokeStyle = colour;
    ctx.lineWidth = 2;
    ctx.beginPath();
    for (let i = 0; i <= 64; i++) {
      const u = i / 64;
      const xIn = u * 2 - 1;
      const yOut = clamp(sampler(xIn, drive, symmetry), -1, 1);
      const px = pad + u * gw;
      const py = top + (1 - yOut) * 0.5 * gh;
      if (i === 0) ctx.moveTo(px, py);
      else ctx.lineTo(px, py);
    }
    ctx.stroke();

    ctx.font = `600 9.5px ${theme.typography.mono}`;
    ctx.fillStyle = colour;
    ctx.textBaseline = 'top';
    ctx.fillText(title, 6, 4);
    ctx.fillStyle = theme.ink.wellMuted ?? theme.ink.muted;
    ctx.textAlign = 'right';
    ctx.fillText(`${Math.round(drive * 100)}%`, w - 6, 4);
    ctx.textAlign = 'left';

    strokeRoundedRect(ctx, 0.5, 0.5, w - 1, h - 1, r, dragging ? colour : theme.surfaces.border, 1);
  });

  const update = (e) => {
    const rect = element.getBoundingClientRect();
    drive = clamp(1 - (e.clientY - rect.top) / Math.max(1, rect.height), 0, 1);
    symmetry = clamp((e.clientX - rect.left) / Math.max(1, rect.width), 0, 1);
    paint();
    onChange({ drive, symmetry });
  };
  let curvePointerId = null;
  element.addEventListener('pointerdown', (e) => {
    if (e.isPrimary === false) return;
    if (e.pointerType === 'mouse' && e.button !== undefined && e.button !== 0) return;
    e.preventDefault();
    dragging = true;
    curvePointerId = e.pointerId;
    try {
      element.setPointerCapture?.(e.pointerId);
    } catch {}
    update(e);
  });
  element.addEventListener('pointermove', (e) => {
    if (!dragging || (curvePointerId !== null && e.pointerId !== curvePointerId)) return;
    e.preventDefault();
    update(e);
  });
  for (const ev of ['pointerup', 'pointercancel', 'lostpointercapture']) {
    element.addEventListener(ev, (e) => {
      if (curvePointerId !== null && e.pointerId !== curvePointerId) return;
      if (dragging) {
        dragging = false;
        curvePointerId = null;
        paint();
      }
    });
  }

  paint();
  return finishMount(
    {
      element,
      paint,
      setDrive(next) {
        drive = clamp(Number(next) || 0, 0, 1);
        paint();
      },
      setSampler(fn) {
        if (typeof fn === 'function') {
          sampler = fn;
          paint();
        }
      },
      onChange(cb) {
        onChange = typeof cb === 'function' ? cb : () => {};
      },
      destroy() {
        cleanup();
      },
    },
    spec,
  );
}

// ── Playable Pad Grid (e.g. 8×8 Mini MK3 / MPC musical hero surface) ─────────

export function mountPadGrid(element, spec = {}) {
  const rows = Math.max(1, Math.floor(spec.rows ?? 8));
  const cols = Math.max(1, Math.floor(spec.cols ?? 8));
  const topRow = Array.isArray(spec.topRow) ? spec.topRow : null;
  const sideCol = Array.isArray(spec.sideCol) ? spec.sideCol : null;
  const gap = spec.gap ?? 5;
  const padStates = new Map(); // "r,c" -> { palette?, colour?, active?, label? }
  const held = new Set();
  let pointerDown = false;
  let lastCell = null;
  let onPadDown = typeof spec.onPadDown === 'function' ? spec.onPadDown : () => {};
  let onPadUp = typeof spec.onPadUp === 'function' ? spec.onPadUp : () => {};

  if (spec.initialPads) {
    for (const [key, val] of Object.entries(spec.initialPads)) padStates.set(key, { ...val });
  }

  element.style.touchAction = 'none';
  element.tabIndex = 0;
  element.setAttribute('role', 'grid');
  element.setAttribute('aria-label', spec.label ?? `${rows}x${cols} pad grid`);

  const totalCols = cols + (sideCol ? 1 : 0);
  const totalRows = rows + (topRow ? 1 : 0);

  function layout(w, h) {
    const pad = 6;
    const cellW = (w - pad * 2 - gap * (totalCols - 1)) / totalCols;
    const cellH = (h - pad * 2 - gap * (totalRows - 1)) / totalRows;
    const size = Math.max(8, Math.min(cellW, cellH));
    const gridW = size * totalCols + gap * (totalCols - 1);
    const gridH = size * totalRows + gap * (totalRows - 1);
    const ox = Math.floor((w - gridW) / 2);
    const oy = Math.floor((h - gridH) / 2);
    return { size, ox, oy };
  }

  const { paint, cleanup } = setupCanvas(element, 'mf-padgrid', (canvas) => {
    const { ctx, w, h } = getCtx(canvas, element, 420, 420);
    const theme = resolveTheme(element);
    const r = theme.radii.well;
    const pr = theme.radii.control;

    fillRoundedRect(ctx, 0.5, 0.5, w - 1, h - 1, r, theme.surfaces.well);
    strokeRoundedRect(ctx, 0.5, 0.5, w - 1, h - 1, r, theme.surfaces.border, 1);

    const { size, ox, oy } = layout(w, h);
    const isLight = theme.mode === 'light';

    // Optional top mode strip
    if (topRow) {
      for (let c = 0; c < totalCols; c++) {
        const item = topRow[c];
        const x = ox + c * (size + gap);
        const y = oy;
        const cx = x + size / 2;
        const cy = y + size / 2;
        const rad = size * 0.44;
        const activeCol = item?.active
          ? item.palette
            ? resolvePalettePair(theme, item.palette).colour
            : (item.colour ?? theme.accent)
          : null;
        ctx.fillStyle = activeCol
          ? withAlpha(activeCol, isLight ? 0.85 : 0.72)
          : theme.surfaces.control;
        ctx.beginPath();
        ctx.arc(cx, cy, rad, 0, Math.PI * 2);
        ctx.fill();
        ctx.strokeStyle = activeCol ?? theme.surfaces.border;
        ctx.lineWidth = 1;
        ctx.stroke();
        if (item?.label) {
          ctx.font = `700 ${Math.max(7.5, Math.min(9.5, size * 0.21))}px ${theme.typography.ui}`;
          ctx.fillStyle = activeCol
            ? theme.ink.accentInk
            : (theme.ink.wellMuted ?? theme.ink.muted);
          ctx.textAlign = 'center';
          ctx.textBaseline = 'middle';
          ctx.fillText(item.label, cx, cy + 0.5);
        }
      }
    }

    // Main playable N×M pad matrix
    const rowOff = topRow ? 1 : 0;
    for (let row = 0; row < rows; row++) {
      for (let col = 0; col < cols; col++) {
        const key = `${row},${col}`;
        const st = padStates.get(key);
        const isHeld = held.has(key);
        const x = ox + col * (size + gap);
        const y = oy + (row + rowOff) * (size + gap);

        let fill = theme.surfaces.control;
        let stroke = theme.surfaces.border;
        if (isHeld) {
          fill = theme.accent;
          stroke = theme.accent;
        } else if (st?.colour || st?.palette) {
          const base = st.palette ? resolvePalettePair(theme, st.palette).colour : st.colour;
          fill = st.active ? base : withAlpha(base, isLight ? 0.32 : 0.38);
          stroke = withAlpha(base, isLight ? 0.75 : 0.72);
        }

        fillRoundedRect(ctx, x + 0.5, y + 0.5, size - 1, size - 1, pr, fill);
        if (theme.id === 'eurorack' && !isHeld) {
          ctx.fillStyle = 'rgba(255,255,255,0.06)';
          ctx.fillRect(x + 2, y + 1.5, Math.max(0, size - 4), 1);
        }
        strokeRoundedRect(ctx, x + 0.5, y + 0.5, size - 1, size - 1, pr, stroke, 1);

        if (st?.label) {
          ctx.font = `600 ${Math.max(8, size * 0.22)}px ${theme.typography.mono}`;
          ctx.fillStyle = isHeld ? theme.ink.accentInk : (theme.ink.wellText ?? theme.ink.text);
          ctx.textAlign = 'center';
          ctx.textBaseline = 'middle';
          ctx.fillText(st.label, x + size / 2, y + size / 2 + 0.5);
        }
      }

      // Optional right side scene/scale buttons
      if (sideCol) {
        const item = sideCol[row];
        const x = ox + cols * (size + gap);
        const y = oy + (row + rowOff) * (size + gap);
        const cx = x + size / 2;
        const cy = y + size / 2;
        const rad = size * 0.44;
        const activeCol = item?.active
          ? item.palette
            ? resolvePalettePair(theme, item.palette).colour
            : (item.colour ?? theme.accent)
          : null;
        ctx.fillStyle = activeCol ?? theme.surfaces.control;
        ctx.beginPath();
        ctx.arc(cx, cy, rad, 0, Math.PI * 2);
        ctx.fill();
        ctx.strokeStyle = activeCol ?? theme.surfaces.border;
        ctx.lineWidth = 1;
        ctx.stroke();
        if (item?.label) {
          ctx.font = `700 ${Math.max(7.5, Math.min(9.5, size * 0.22))}px ${theme.typography.ui}`;
          ctx.fillStyle = activeCol
            ? theme.ink.accentInk
            : (theme.ink.wellMuted ?? theme.ink.muted);
          ctx.textAlign = 'center';
          ctx.textBaseline = 'middle';
          ctx.fillText(item.label, cx, cy + 0.5);
        }
      }
    }
    ctx.textAlign = 'left';
    ctx.textBaseline = 'top';
  });

  function hitCell(e) {
    const rect = element.getBoundingClientRect();
    const { size, ox, oy } = layout(rect.width, rect.height);
    const x = e.clientX - rect.left - ox;
    const y = e.clientY - rect.top - oy;
    const col = Math.floor(x / (size + gap));
    const rawRow = Math.floor(y / (size + gap));
    const row = rawRow - (topRow ? 1 : 0);
    if (row >= 0 && row < rows && col >= 0 && col < cols) {
      return { row, col, key: `${row},${col}` };
    }
    return null;
  }

  function releaseCell(cell) {
    if (!cell || !held.has(cell.key)) return;
    held.delete(cell.key);
    paint();
    onPadUp(cell.row, cell.col, cell.row * cols + cell.col);
  }

  let padPointerId = null;
  element.addEventListener('pointerdown', (e) => {
    if (e.isPrimary === false) return;
    if (e.pointerType === 'mouse' && e.button !== undefined && e.button !== 0) return;
    e.preventDefault();
    pointerDown = true;
    padPointerId = e.pointerId;
    try {
      element.setPointerCapture?.(e.pointerId);
    } catch {}
    const cell = hitCell(e);
    if (cell) {
      held.add(cell.key);
      lastCell = cell;
      paint();
      onPadDown(cell.row, cell.col, cell.row * cols + cell.col);
    }
  });
  element.addEventListener('pointermove', (e) => {
    if (!pointerDown || (padPointerId !== null && e.pointerId !== padPointerId)) return;
    e.preventDefault();
    const cell = hitCell(e);
    if (cell?.key === lastCell?.key) return;
    releaseCell(lastCell);
    lastCell = cell;
    if (cell) {
      held.add(cell.key);
      paint();
      onPadDown(cell.row, cell.col, cell.row * cols + cell.col);
    }
  });
  for (const ev of ['pointerup', 'pointercancel', 'lostpointercapture']) {
    element.addEventListener(ev, (e) => {
      if (padPointerId !== null && e.pointerId !== padPointerId) return;
      if (!pointerDown) return;
      pointerDown = false;
      padPointerId = null;
      releaseCell(lastCell);
      lastCell = null;
    });
  }

  paint();
  return finishMount(
    {
      element,
      paint,
      setPad(row, col, next) {
        const key = `${row},${col}`;
        if (!next) padStates.delete(key);
        else padStates.set(key, { ...next });
        paint();
      },
      onPadDown(cb) {
        onPadDown = typeof cb === 'function' ? cb : () => {};
      },
      onPadUp(cb) {
        onPadUp = typeof cb === 'function' ? cb : () => {};
      },
      destroy() {
        cleanup();
      },
    },
    spec,
  );
}

// ── Polyphonic Step Sequencer Grid ───────────────────────────────────────────

export function mountStepGrid(element, spec = {}) {
  const rowLabels = spec.rows ?? ['G5', 'F5', 'D#5', 'D5', 'C5', 'A#4', 'A4', 'G4'];
  const rowPalettes = spec.rowPalettes ?? [
    'blue',
    'blue',
    'cyan',
    'green',
    'green',
    'amber',
    'amber',
    'red',
  ];
  const steps = Math.max(4, Math.floor(spec.steps ?? 16));
  const grid = Array.from({ length: rowLabels.length }, (_, r) =>
    Array.from({ length: steps }, (_, c) => Boolean(spec.initial?.[r]?.[c])),
  );
  let playhead = Number.isInteger(spec.playhead) ? spec.playhead : -1;
  let dragging = false;
  let dragValue = true;
  let onChange = typeof spec.onChange === 'function' ? spec.onChange : () => {};

  if (spec.height) element.style.height = `${spec.height}px`;
  else element.style.height = '176px';
  element.style.touchAction = 'none';
  element.tabIndex = 0;
  element.setAttribute('role', 'grid');
  element.setAttribute('aria-label', spec.label ?? 'Step sequencer');

  const labelW = 30;
  const gap = 3;

  const { paint, cleanup } = setupCanvas(element, 'mf-stepgrid', (canvas) => {
    const { ctx, w, h } = getCtx(canvas, element, 500, 176);
    const theme = resolveTheme(element);
    const r = theme.radii.well;
    const cr = theme.radii.control;

    fillRoundedRect(ctx, 0.5, 0.5, w - 1, h - 1, r, theme.surfaces.well);
    strokeRoundedRect(ctx, 0.5, 0.5, w - 1, h - 1, r, theme.surfaces.border, 1);

    const pad = 5;
    const cellW = (w - labelW - pad * 2 - gap * (steps - 1)) / steps;
    const cellH = (h - pad * 2 - gap * (rowLabels.length - 1)) / rowLabels.length;

    for (let row = 0; row < rowLabels.length; row++) {
      const y = pad + row * (cellH + gap);
      const col = resolvePalettePair(theme, rowPalettes[row % rowPalettes.length]).colour;
      ctx.font = `600 9px ${theme.typography.mono}`;
      ctx.fillStyle = theme.ink.wellMuted ?? theme.ink.muted;
      ctx.textAlign = 'right';
      ctx.textBaseline = 'middle';
      ctx.fillText(rowLabels[row], labelW - 4, y + cellH / 2);

      for (let s = 0; s < steps; s++) {
        const x = labelW + pad + s * (cellW + gap);
        const on = grid[row][s];
        const isPlay = s === playhead;
        const beatAlt = Math.floor(s / 4) % 2 === 1;
        let fill = on
          ? col
          : isPlay
            ? theme.surfaces.controlHover
            : beatAlt
              ? theme.surfaces.panelAlt
              : theme.surfaces.control;
        fillRoundedRect(ctx, x, y, Math.max(2, cellW), Math.max(2, cellH), cr, fill);
        if (isPlay) {
          strokeRoundedRect(
            ctx,
            x + 0.5,
            y + 0.5,
            Math.max(1, cellW - 1),
            Math.max(1, cellH - 1),
            cr,
            theme.accent,
            1,
          );
        }
      }
    }
    ctx.textAlign = 'left';
    ctx.textBaseline = 'top';
  });

  function hitStep(e) {
    const rect = element.getBoundingClientRect();
    const pad = 5;
    const cellW = (rect.width - labelW - pad * 2 - gap * (steps - 1)) / steps;
    const cellH = (rect.height - pad * 2 - gap * (rowLabels.length - 1)) / rowLabels.length;
    const s = Math.floor((e.clientX - rect.left - labelW - pad) / (cellW + gap));
    const row = Math.floor((e.clientY - rect.top - pad) / (cellH + gap));
    if (row >= 0 && row < rowLabels.length && s >= 0 && s < steps) return { row, step: s };
    return null;
  }

  let stepPointerId = null;
  element.addEventListener('pointerdown', (e) => {
    if (e.isPrimary === false) return;
    if (e.pointerType === 'mouse' && e.button !== undefined && e.button !== 0) return;
    const hit = hitStep(e);
    if (!hit) return;
    e.preventDefault();
    dragging = true;
    stepPointerId = e.pointerId;
    dragValue = !grid[hit.row][hit.step];
    grid[hit.row][hit.step] = dragValue;
    try {
      element.setPointerCapture?.(e.pointerId);
    } catch {}
    paint();
    onChange(hit.row, hit.step, dragValue);
  });
  element.addEventListener('pointermove', (e) => {
    if (!dragging || (stepPointerId !== null && e.pointerId !== stepPointerId)) return;
    e.preventDefault();
    const hit = hitStep(e);
    if (!hit || grid[hit.row][hit.step] === dragValue) return;
    grid[hit.row][hit.step] = dragValue;
    paint();
    onChange(hit.row, hit.step, dragValue);
  });
  for (const ev of ['pointerup', 'pointercancel', 'lostpointercapture']) {
    element.addEventListener(ev, (e) => {
      if (stepPointerId !== null && e.pointerId !== stepPointerId) return;
      dragging = false;
      stepPointerId = null;
    });
  }

  paint();
  return finishMount(
    {
      element,
      paint,
      getGrid: () => grid.map((r) => [...r]),
      setStep(row, step, active) {
        if (!grid[row] || step < 0 || step >= steps) return;
        grid[row][step] = Boolean(active);
        paint();
      },
      setPlayhead(step) {
        playhead = Number.isInteger(step) ? step : -1;
        paint();
      },
      clear() {
        for (const r of grid) r.fill(false);
        paint();
      },
      onChange(cb) {
        onChange = typeof cb === 'function' ? cb : () => {};
      },
      destroy() {
        cleanup();
      },
    },
    spec,
  );
}
