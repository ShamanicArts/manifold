// @ts-self-types="./looper-widgets.d.ts"
// Dedicated Looper UI pack widgets (`@shamanicarts/manifold/ui/looper`).
// All looper-specific visual surfaces live here — never in core parameter widgets.
import { fillRoundedRect, strokeRoundedRect } from './compact-slider.js';
import { enableTouchSurface } from './touch-drag.js';
import {
  observeResize,
  onThemeChange,
  resolvePalettePair,
  resolveScopeAccent,
  resolveSurfaceInk,
  resolveTheme,
  withAlpha,
  finishMount,
} from './theme.js';

const clamp = (v, lo, hi) => Math.max(lo, Math.min(hi, v));

const LOOPER_STATES = new Set(['idle', 'armed', 'recording', 'overdubbing', 'playing']);

function normalizeLoopState(value) {
  const s = typeof value === 'string' ? value.trim().toLowerCase() : 'idle';
  return LOOPER_STATES.has(s) ? s : 'idle';
}

function setupCanvas(element, className, paintFn) {
  element.classList?.add?.('mf-widget', className);
  enableTouchSurface(element);
  const canvas = document.createElement('canvas');
  canvas.style.display = 'block';
  canvas.style.width = '100%';
  canvas.style.height = '100%';
  enableTouchSurface(canvas);
  element.replaceChildren(canvas);

  const listeners = [];
  const on = (target, type, fn, opts) => {
    target.addEventListener(type, fn, opts);
    listeners.push(() => target.removeEventListener(type, fn, opts));
  };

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
    on,
    cleanup() {
      disposed = true;
      if (initRafId !== null && typeof globalThis.cancelAnimationFrame === 'function') {
        globalThis.cancelAnimationFrame(initRafId);
        initRafId = null;
      }
      for (const off of listeners) off();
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

// ── Circular Looper Playhead & Waveform Ring (ported from donut.lua) ─────────

export function mountDonut(element, spec = {}) {
  let playhead = clamp(Number(spec.playhead ?? 0.28), 0, 1);
  let peaks = Array.isArray(spec.peaks) ? spec.peaks : null;
  let state = normalizeLoopState(spec.state);
  let label = spec.label ?? 'LOOP';
  let valueText = typeof spec.valueText === 'string' ? spec.valueText : null;
  const format = typeof spec.format === 'function' ? spec.format : null;
  const paletteKey = typeof spec.palette === 'string' ? spec.palette : null;
  const colourOverride = spec.ringColour ?? spec.colour ?? null;
  let dragging = false;
  let onSeek = typeof spec.onSeek === 'function' ? spec.onSeek : () => {};

  if (!peaks) {
    peaks = Array.from({ length: 64 }, (_, i) => {
      const a = (i / 64) * Math.PI * 2;
      return 0.25 + 0.6 * Math.abs(Math.sin(a * 3 + 0.4) * Math.cos(a * 2));
    });
  }

  element.tabIndex = 0;
  element.setAttribute('role', 'slider');
  element.setAttribute('aria-label', label || 'Loop Donut');
  element.style.touchAction = 'none';

  const { paint, on, cleanup } = setupCanvas(element, 'mf-donut', (canvas) => {
    const { ctx, w, h } = getCtx(canvas, element, 82, 82);
    const theme = resolveTheme(element);
    const surfaceInk = resolveSurfaceInk(element, theme);
    const scopeAccent = resolveScopeAccent(element, theme);
    const baseColour = paletteKey
      ? resolvePalettePair(theme, paletteKey).colour
      : (colourOverride ?? scopeAccent.colour ?? theme.accent);
    const colour =
      state === 'recording'
        ? theme.status.err
        : state === 'overdubbing' || state === 'armed'
          ? theme.status.warn
          : state === 'playing'
            ? baseColour
            : baseColour;
    const cx = w / 2;
    const cy = h / 2;
    const outerR = Math.min(w, h) * 0.44;
    const innerR = outerR * 0.56;
    const midR = (outerR + innerR) / 2;

    // Base ring cavity
    ctx.fillStyle = theme.surfaces.well;
    ctx.beginPath();
    ctx.arc(cx, cy, outerR, 0, Math.PI * 2);
    ctx.fill();
    ctx.strokeStyle =
      state === 'recording'
        ? withAlpha(theme.status.err, 0.85)
        : state === 'overdubbing' || state === 'armed'
          ? withAlpha(theme.status.warn, 0.85)
          : (theme.surfaces.wellBorder ?? theme.surfaces.border);
    ctx.lineWidth = state === 'recording' || state === 'overdubbing' ? 1.5 : 1;
    ctx.stroke();

    // Waveform radial bars around ring
    const n = peaks.length;
    for (let i = 0; i < n; i++) {
      const t = i / n;
      const a = t * Math.PI * 2 - Math.PI / 2;
      const amp = clamp(peaks[i], 0.05, 1) * (outerR - innerR) * 0.46;
      const r0 = midR - amp;
      const r1 = midR + amp;
      ctx.strokeStyle = t <= playhead ? colour : withAlpha(colour, 0.35);
      ctx.lineWidth = Math.max(1.2, (Math.PI * 2 * midR) / (n * 1.7));
      ctx.beginPath();
      ctx.moveTo(cx + Math.cos(a) * r0, cy + Math.sin(a) * r0);
      ctx.lineTo(cx + Math.cos(a) * r1, cy + Math.sin(a) * r1);
      ctx.stroke();
    }

    // Center cutout
    ctx.fillStyle = surfaceInk.surface === 'well' ? theme.surfaces.well : theme.surfaces.panel;
    ctx.beginPath();
    ctx.arc(cx, cy, innerR - 1, 0, Math.PI * 2);
    ctx.fill();
    ctx.strokeStyle = surfaceInk.border;
    ctx.lineWidth = 1;
    ctx.stroke();

    // Playhead needle
    const pa = playhead * Math.PI * 2 - Math.PI / 2;
    ctx.strokeStyle = theme.ink.wellText ?? theme.ink.text;
    ctx.lineWidth = 1.8;
    ctx.beginPath();
    ctx.moveTo(cx + Math.cos(pa) * innerR, cy + Math.sin(pa) * innerR);
    ctx.lineTo(cx + Math.cos(pa) * outerR, cy + Math.sin(pa) * outerR);
    ctx.stroke();

    ctx.font = `600 9px ${theme.typography.mono}`;
    ctx.fillStyle = surfaceInk.text;
    ctx.textAlign = 'center';
    ctx.textBaseline = 'middle';
    ctx.fillText(label, cx, cy - 4);
    ctx.fillStyle = surfaceInk.muted;
    ctx.font = `500 8.5px ${theme.typography.mono}`;
    const readout = valueText ?? (format ? format(playhead) : `${Math.round(playhead * 100)}%`);
    ctx.fillText(readout, cx, cy + 7);
    ctx.textAlign = 'left';
  });

  const syncDonutAria = () => {
    element.setAttribute('aria-valuemin', '0');
    element.setAttribute('aria-valuemax', '100');
    element.setAttribute('aria-valuenow', String(Math.round(playhead * 100)));
    const pctText = valueText || `${Math.round(playhead * 100)}%`;
    element.setAttribute('aria-valuetext', state === 'idle' ? pctText : `${state} ${pctText}`);
    if (element.dataset) element.dataset.loopState = state;
    else element.setAttribute('data-loop-state', state);
  };

  const seekTo = (next) => {
    playhead = clamp(Number(next) || 0, 0, 1);
    syncDonutAria();
    paint();
    onSeek(playhead);
  };

  const seekFromEvent = (e) => {
    const rect = element.getBoundingClientRect();
    const dx = e.clientX - (rect.left + rect.width / 2);
    const dy = e.clientY - (rect.top + rect.height / 2);
    let ang = Math.atan2(dy, dx) + Math.PI / 2;
    if (ang < 0) ang += Math.PI * 2;
    seekTo(ang / (Math.PI * 2));
  };

  let donutPointerId = null;
  on(element, 'pointerdown', (e) => {
    if (donutPointerId !== null && donutPointerId !== e.pointerId) return;
    if (e.pointerType === 'mouse' && e.button !== undefined && e.button !== 0) return;
    e.preventDefault();
    dragging = true;
    donutPointerId = e.pointerId;
    try {
      element.setPointerCapture?.(e.pointerId);
    } catch {}
    seekFromEvent(e);
  });
  on(element, 'pointermove', (e) => {
    if (!dragging || (donutPointerId !== null && e.pointerId !== donutPointerId)) return;
    e.preventDefault();
    seekFromEvent(e);
  });
  for (const ev of ['pointerup', 'pointercancel', 'lostpointercapture']) {
    on(element, ev, (e) => {
      if (donutPointerId !== null && e.pointerId !== donutPointerId) return;
      dragging = false;
      donutPointerId = null;
    });
  }
  on(element, 'keydown', (e) => {
    const step = e.shiftKey ? 0.01 : 0.05;
    if (e.key === 'ArrowRight' || e.key === 'ArrowUp') {
      e.preventDefault();
      seekTo((playhead + step) % 1);
    } else if (e.key === 'ArrowLeft' || e.key === 'ArrowDown') {
      e.preventDefault();
      seekTo((playhead - step + 1) % 1);
    } else if (e.key === 'Home') {
      e.preventDefault();
      seekTo(0);
    } else if (e.key === 'End') {
      e.preventDefault();
      seekTo(1);
    }
  });

  syncDonutAria();
  paint();
  return finishMount(
    {
      element,
      paint,
      getPlayhead: () => playhead,
      setPlayhead(next, nextText) {
        playhead = clamp(Number(next) || 0, 0, 1);
        if (nextText !== undefined) valueText = nextText;
        syncDonutAria();
        paint();
      },
      getState: () => state,
      setState(next) {
        state = normalizeLoopState(next);
        syncDonutAria();
        paint();
      },
      setPeaks(next) {
        if (Array.isArray(next)) {
          peaks = next.length ? next : [];
          paint();
        }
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

/** Explicit alias for `mountDonut` in `@shamanicarts/manifold/ui/looper`. */
export const mountLoopDonut = mountDonut;

// ── Loop Buffer / Capture Waveform (ported from manifold/ui/widgets/waveform.lua) ──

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

  const { paint, on, cleanup } = setupCanvas(element, 'mf-waveform', (canvas) => {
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
  on(element, 'pointerdown', (e) => {
    if (wavePointerId !== null && wavePointerId !== e.pointerId) return;
    if (e.pointerType === 'mouse' && e.button !== undefined && e.button !== 0) return;
    e.preventDefault();
    dragging = true;
    wavePointerId = e.pointerId;
    try {
      element.setPointerCapture?.(e.pointerId);
    } catch {}
    seek(e);
  });
  on(element, 'pointermove', (e) => {
    if (!dragging || (wavePointerId !== null && e.pointerId !== wavePointerId)) return;
    e.preventDefault();
    seek(e);
  });
  for (const ev of ['pointerup', 'pointercancel', 'lostpointercapture']) {
    on(element, ev, (e) => {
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
