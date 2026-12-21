// @ts-self-types="./sampler-widgets.d.ts"
// Sampling, Slicing & Drum Crate Widgets for Manifold UI Web:
// - mountSampleSlicer : Transient beat slicer with draggable chop markers & slice triggers
// - mountKeyzoneMap   : 2D Pitch x Velocity multisample zone editor with root keys & edges
// - mountDrumRack     : 4x4 drum pad bank with mini waveforms, M/S, choke tags & hit flash
// Zero external dependencies. Theme-reactive via resolveTheme() / onThemeChange().

import { mixHex, onThemeChange, resolveTheme, withAlpha, finishMount } from './theme.js';
import { getSharedAnnouncer } from './a11y.js';
import { enableTouchSurface } from './touch-drag.js';

const clamp = (v, lo, hi) => Math.max(lo, Math.min(hi, v));
const NOTE_NAMES = ['C', 'C#', 'D', 'D#', 'E', 'F', 'F#', 'G', 'G#', 'A', 'A#', 'B'];
const IS_BLACK = [false, true, false, true, false, false, true, false, true, false, true, false];

function noteName(midi) {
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

function synthBreakbeatSamples(len = 256) {
  const hits = [0.0, 0.125, 0.25, 0.375, 0.5, 0.625, 0.75, 0.875];
  const freqs = [55, 190, 120, 260, 62, 180, 140, 310];
  const out = new Float32Array(len);
  for (let i = 0; i < len; i++) {
    const t = i / len;
    let v = 0;
    for (let h = 0; h < hits.length; h++) {
      const dt = t - hits[h];
      if (dt >= 0 && dt < 0.14) {
        const env = Math.exp(-dt * (h % 2 === 0 ? 32 : 44));
        const body = Math.sin(dt * freqs[h] * 28) * 0.72;
        const grit = Math.sin(dt * 1170 + h * 3.1) * 0.28;
        v += (body + grit) * env;
      }
    }
    out[i] = clamp(v, -0.96, 0.96);
  }
  return out;
}

// ── 1. Transient Beat Slicer ─────────────────────────────────────────────────

const SLICE_PALETTES = ['cyan', 'amber', 'violet', 'green', 'pink', 'blue', 'red'];

export function mountSampleSlicer(element, spec = {}) {
  const { canvas, measure } = setupCanvas(element, spec.width ?? 540, spec.height ?? 196);
  let samples = spec.samples ?? synthBreakbeatSamples(256);
  let markers = [...(spec.markers ?? [0, 0.125, 0.25, 0.375, 0.5, 0.625, 0.75, 0.875])].sort(
    (a, b) => a - b,
  );
  if (markers[0] > 0.001) markers.unshift(0);
  let selectedSlice = clamp(
    Math.round(spec.selectedSlice ?? 0),
    0,
    Math.max(0, markers.length - 1),
  );
  let playhead = Number(spec.playhead ?? -1);
  let baseNote = Number(spec.baseNote ?? 36);
  const title = spec.title ?? 'BEAT SLICER · TRANSIENT CHOPS';
  const onChange = typeof spec.onChange === 'function' ? spec.onChange : () => {};
  const onTriggerSlice = typeof spec.onTriggerSlice === 'function' ? spec.onTriggerSlice : () => {};

  const HEADER_H = 22;
  const BADGE_H = 18;
  let dragIdx = -1;
  let hoverIdx = -1;

  canvas.tabIndex = 0;
  canvas.setAttribute('role', 'application');
  canvas.setAttribute('aria-roledescription', 'beat slicer');
  canvas.setAttribute('aria-label', `${title} beat slicer`);

  function syncSliceAria(announce = false) {
    const start = markers[selectedSlice] ?? 0;
    const end = selectedSlice + 1 < markers.length ? markers[selectedSlice + 1] : 1;
    const text = `Slice ${selectedSlice + 1} of ${markers.length}, ${noteName(baseNote + selectedSlice)}, ${Math.round(start * 100)}% to ${Math.round(end * 100)}%`;
    canvas.setAttribute('aria-valuetext', text);
    if (announce) getSharedAnnouncer(element).announce(text);
  }
  syncSliceAria(false);

  function emit() {
    onChange({
      markers: [...markers],
      selectedSlice,
    });
  }

  function layout(w, h) {
    const padX = 8;
    const waveX = padX;
    const waveW = Math.max(60, w - padX * 2);
    const badgeY = HEADER_H;
    const waveY = HEADER_H + BADGE_H + 2;
    const waveH = Math.max(50, h - waveY - 8);
    return { w, h, waveX, waveY, waveW, waveH, badgeY };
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

    ctx.fillStyle = theme.surfaces.well;
    ctx.fillRect(0, 0, w, h);

    // Top bar
    ctx.font = `700 9.5px ${theme.typography.mono}`;
    ctx.textBaseline = 'middle';
    ctx.fillStyle = theme.accent;
    ctx.fillText(title, lay.waveX, HEADER_H / 2 + 1);
    ctx.fillStyle = theme.ink.dim;
    ctx.textAlign = 'right';
    ctx.fillText(
      `${markers.length} SLICES · SEL S${selectedSlice + 1} (${noteName(baseNote + selectedSlice)})`,
      w - lay.waveX,
      HEADER_H / 2 + 1,
    );
    ctx.textAlign = 'left';

    // Slice tinted lanes + top trigger badges
    for (let i = 0; i < markers.length; i++) {
      const s0 = markers[i];
      const s1 = i + 1 < markers.length ? markers[i + 1] : 1;
      const x0 = lay.waveX + s0 * lay.waveW;
      const x1 = lay.waveX + s1 * lay.waveW;
      const sw = Math.max(2, x1 - x0);
      const col = resolvePalette(theme, SLICE_PALETTES[i % SLICE_PALETTES.length], theme.accent);
      const isSel = i === selectedSlice;

      // Lane tint
      ctx.fillStyle = withAlpha(col, isSel ? (isLight ? 0.18 : 0.2) : i % 2 === 0 ? 0.06 : 0.025);
      ctx.fillRect(x0, lay.waveY, sw, lay.waveH);

      // Slice trigger badge header
      ctx.fillStyle = isSel ? col : withAlpha(col, isLight ? 0.2 : 0.24);
      ctx.beginPath();
      ctx.roundRect(x0 + 1, lay.badgeY, Math.max(6, sw - 2), BADGE_H - 2, 2);
      ctx.fill();
      if (sw >= 26) {
        ctx.fillStyle = isSel ? theme.ink.accentInk : isLight ? theme.ink.text : '#e6edf6';
        ctx.font = `700 8.5px ${theme.typography.mono}`;
        ctx.fillText(`S${i + 1}`, x0 + 5, lay.badgeY + BADGE_H / 2);
      }
      if (sw >= 54) {
        ctx.fillStyle = isSel
          ? withAlpha(theme.ink.accentInk, 0.78)
          : withAlpha(theme.ink.muted, 0.9);
        ctx.textAlign = 'right';
        ctx.fillText(noteName(baseNote + i), x1 - 5, lay.badgeY + BADGE_H / 2);
        ctx.textAlign = 'left';
      }
    }

    // Center axis
    const midY = lay.waveY + lay.waveH / 2;
    ctx.strokeStyle = withAlpha(theme.surfaces.border, 0.7);
    ctx.lineWidth = 1;
    ctx.beginPath();
    ctx.moveTo(lay.waveX, midY);
    ctx.lineTo(lay.waveX + lay.waveW, midY);
    ctx.stroke();

    // Filled symmetric waveform envelope per slice colour
    const n = samples.length;
    for (let i = 0; i < markers.length; i++) {
      const s0 = markers[i];
      const s1 = i + 1 < markers.length ? markers[i + 1] : 1;
      const col = resolvePalette(theme, SLICE_PALETTES[i % SLICE_PALETTES.length], theme.accent);
      const i0 = Math.max(0, Math.floor(s0 * n));
      const i1 = Math.min(n - 1, Math.ceil(s1 * n));
      const isSel = i === selectedSlice;

      ctx.beginPath();
      for (let k = i0; k <= i1; k++) {
        const x = lay.waveX + (k / Math.max(1, n - 1)) * lay.waveW;
        const amp = Math.abs(samples[k]) * (lay.waveH * 0.44);
        if (k === i0) ctx.moveTo(x, midY - amp);
        else ctx.lineTo(x, midY - amp);
      }
      for (let k = i1; k >= i0; k--) {
        const x = lay.waveX + (k / Math.max(1, n - 1)) * lay.waveW;
        const amp = Math.abs(samples[k]) * (lay.waveH * 0.44);
        ctx.lineTo(x, midY + amp);
      }
      ctx.closePath();
      ctx.fillStyle = withAlpha(col, isSel ? 0.52 : 0.3);
      ctx.fill();

      // Waveform centerline trace
      ctx.beginPath();
      for (let k = i0; k <= i1; k++) {
        const x = lay.waveX + (k / Math.max(1, n - 1)) * lay.waveW;
        const y = midY - samples[k] * (lay.waveH * 0.44);
        if (k === i0) ctx.moveTo(x, y);
        else ctx.lineTo(x, y);
      }
      ctx.strokeStyle = isSel ? mixHex(col, '#ffffff', isLight ? 0 : 0.25) : col;
      ctx.lineWidth = isSel ? 1.5 : 1.1;
      ctx.stroke();
    }

    // Slice marker handles (vertical lines + flag diamond)
    for (let i = 1; i < markers.length; i++) {
      const x = Math.round(lay.waveX + markers[i] * lay.waveW) + 0.5;
      const active = i === dragIdx || i === hoverIdx;
      const col = resolvePalette(theme, SLICE_PALETTES[i % SLICE_PALETTES.length], theme.accent);
      ctx.strokeStyle = active ? (isLight ? '#111827' : '#ffffff') : col;
      ctx.lineWidth = active ? 2 : 1.25;
      ctx.beginPath();
      ctx.moveTo(x, lay.waveY);
      ctx.lineTo(x, lay.waveY + lay.waveH);
      ctx.stroke();

      // Top grab diamond
      ctx.fillStyle = active ? (isLight ? '#111827' : '#ffffff') : col;
      ctx.beginPath();
      ctx.moveTo(x, lay.waveY);
      ctx.lineTo(x + 4, lay.waveY + 5);
      ctx.lineTo(x, lay.waveY + 10);
      ctx.lineTo(x - 4, lay.waveY + 5);
      ctx.closePath();
      ctx.fill();
    }

    // Playhead
    if (playhead >= 0 && playhead <= 1) {
      const px = lay.waveX + playhead * lay.waveW;
      ctx.strokeStyle = isLight ? '#111827' : '#ffffff';
      ctx.lineWidth = 1.6;
      ctx.beginPath();
      ctx.moveTo(px, lay.waveY);
      ctx.lineTo(px, lay.waveY + lay.waveH);
      ctx.stroke();
    }

    ctx.strokeStyle = theme.surfaces.border;
    ctx.lineWidth = 1;
    ctx.strokeRect(0.5, 0.5, w - 1, h - 1);
  }

  function pointerCoords(e) {
    const rect = canvas.getBoundingClientRect();
    return { x: e.clientX - rect.left, y: e.clientY - rect.top };
  }

  function findMarkerAt(x, lay, tolerance = 7) {
    for (let i = 1; i < markers.length; i++) {
      const mx = lay.waveX + markers[i] * lay.waveW;
      if (Math.abs(x - mx) <= tolerance) return i;
    }
    return -1;
  }

  function sliceAtNorm(t) {
    for (let i = markers.length - 1; i >= 0; i--) {
      if (t >= markers[i]) return i;
    }
    return 0;
  }

  let slicerPointerId = null;
  canvas.addEventListener('pointerdown', (e) => {
    if (e.isPrimary === false) return;
    if (e.pointerType === 'mouse' && e.button !== undefined && e.button !== 0) return;
    e.preventDefault();
    const { width: w, height: h } = measure();
    const lay = layout(w, h);
    const p = pointerCoords(e);
    const tol = e.pointerType === 'touch' ? 18 : 7;
    const hitM = p.y >= lay.waveY ? findMarkerAt(p.x, lay, tol) : -1;
    if (hitM >= 1) {
      dragIdx = hitM;
      slicerPointerId = e.pointerId;
      try {
        canvas.setPointerCapture?.(e.pointerId);
      } catch {}
      draw();
      return;
    }
    const t = clamp((p.x - lay.waveX) / lay.waveW, 0, 0.999);
    selectedSlice = sliceAtNorm(t);
    const start = markers[selectedSlice];
    const end = selectedSlice + 1 < markers.length ? markers[selectedSlice + 1] : 1;
    playhead = start;
    onTriggerSlice({
      index: selectedSlice,
      note: baseNote + selectedSlice,
      start,
      end,
    });
    draw();
    emit();
  });

  canvas.addEventListener('pointermove', (e) => {
    const { width: w, height: h } = measure();
    const lay = layout(w, h);
    const p = pointerCoords(e);
    if (dragIdx >= 1) {
      if (slicerPointerId !== null && e.pointerId !== slicerPointerId) return;
      e.preventDefault();
      const lo = markers[dragIdx - 1] + 0.025;
      const hi = (dragIdx + 1 < markers.length ? markers[dragIdx + 1] : 1) - 0.025;
      markers[dragIdx] = clamp((p.x - lay.waveX) / lay.waveW, lo, hi);
      draw();
      emit();
      return;
    }
    const nextHover = p.y >= lay.waveY ? findMarkerAt(p.x, lay) : -1;
    canvas.style.cursor = nextHover >= 1 ? 'ew-resize' : 'pointer';
    if (nextHover !== hoverIdx) {
      hoverIdx = nextHover;
      draw();
    }
  });

  for (const ev of ['pointerup', 'pointercancel', 'lostpointercapture']) {
    canvas.addEventListener(ev, (e) => {
      if (slicerPointerId !== null && e.pointerId !== slicerPointerId) return;
      if (dragIdx >= 1) {
        dragIdx = -1;
        slicerPointerId = null;
        draw();
      }
    });
  }

  canvas.addEventListener('dblclick', (e) => {
    const { width: w, height: h } = measure();
    const lay = layout(w, h);
    const p = pointerCoords(e);
    const hitM = findMarkerAt(p.x, lay);
    if (hitM >= 1) {
      markers.splice(hitM, 1);
      selectedSlice = clamp(selectedSlice, 0, markers.length - 1);
    } else if (p.y >= lay.waveY) {
      const t = clamp((p.x - lay.waveX) / lay.waveW, 0.03, 0.97);
      if (markers.every((m) => Math.abs(m - t) > 0.025)) {
        markers.push(t);
        markers.sort((a, b) => a - b);
      }
    }
    draw();
    syncSliceAria(false);
    emit();
  });

  canvas.addEventListener('keydown', (e) => {
    if (!markers.length) return;
    if ((e.key === 'ArrowLeft' || e.key === 'ArrowRight') && !e.shiftKey) {
      e.preventDefault();
      selectedSlice = clamp(
        selectedSlice + (e.key === 'ArrowRight' ? 1 : -1),
        0,
        markers.length - 1,
      );
      draw();
      syncSliceAria(true);
      emit();
      return;
    }
    if ((e.key === 'ArrowLeft' || e.key === 'ArrowRight') && e.shiftKey && selectedSlice >= 1) {
      e.preventDefault();
      const lo = markers[selectedSlice - 1] + 0.025;
      const hi = (selectedSlice + 1 < markers.length ? markers[selectedSlice + 1] : 1) - 0.025;
      markers[selectedSlice] = clamp(
        markers[selectedSlice] + (e.key === 'ArrowRight' ? 0.005 : -0.005),
        lo,
        hi,
      );
      draw();
      syncSliceAria(true);
      emit();
      return;
    }
    if (e.key === 'Enter' || e.key === ' ') {
      e.preventDefault();
      const start = markers[selectedSlice];
      const end = selectedSlice + 1 < markers.length ? markers[selectedSlice + 1] : 1;
      playhead = start;
      onTriggerSlice({
        index: selectedSlice,
        note: baseNote + selectedSlice,
        start,
        end,
      });
      draw();
      syncSliceAria(true);
    }
  });

  const unsub = onThemeChange(draw);
  const stopResize = observeResize(element, draw);
  draw();

  return finishMount(
    {
      setSamples(next) {
        samples = next ?? synthBreakbeatSamples(256);
        draw();
      },
      setMarkers(next) {
        markers = [...(next ?? [0])].sort((a, b) => a - b);
        if (!markers.length || markers[0] > 0.001) markers.unshift(0);
        selectedSlice = clamp(selectedSlice, 0, markers.length - 1);
        draw();
      },
      getMarkers: () => [...markers],
      setPlayhead(t) {
        playhead = Number(t);
        draw();
      },
      setSelectedSlice(idx) {
        selectedSlice = clamp(Math.round(idx), 0, Math.max(0, markers.length - 1));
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

// ── 2. 2D Pitch × Velocity Multisample Keyzone Map ───────────────────────────

const DEFAULT_ZONES = [
  {
    id: 'z1',
    name: 'Sub Bass C2',
    lowKey: 36,
    highKey: 47,
    rootKey: 36,
    lowVel: 0,
    highVel: 127,
    palette: 'red',
  },
  {
    id: 'z2',
    name: 'Warm Felt p',
    lowKey: 48,
    highKey: 59,
    rootKey: 52,
    lowVel: 0,
    highVel: 72,
    palette: 'blue',
  },
  {
    id: 'z3',
    name: 'Warm Felt f',
    lowKey: 48,
    highKey: 59,
    rootKey: 52,
    lowVel: 64,
    highVel: 127,
    palette: 'cyan',
  },
  {
    id: 'z4',
    name: 'Glass Pluck mf',
    lowKey: 60,
    highKey: 71,
    rootKey: 64,
    lowVel: 0,
    highVel: 88,
    palette: 'violet',
  },
  {
    id: 'z5',
    name: 'Glass Pluck ff',
    lowKey: 60,
    highKey: 71,
    rootKey: 64,
    lowVel: 76,
    highVel: 127,
    palette: 'pink',
  },
  {
    id: 'z6',
    name: 'Bell Air C5',
    lowKey: 72,
    highKey: 84,
    rootKey: 76,
    lowVel: 0,
    highVel: 127,
    palette: 'amber',
  },
];

export function mountKeyzoneMap(element, spec = {}) {
  const { canvas, measure } = setupCanvas(element, spec.width ?? 540, spec.height ?? 198);
  const lowKey = clamp(Math.round(spec.lowKey ?? 36), 0, 108);
  const highKey = clamp(Math.round(spec.highKey ?? 84), lowKey + 12, 127);
  const keySpan = highKey - lowKey + 1;
  let zones = (spec.zones ?? DEFAULT_ZONES).map((z, i) => ({
    id: z.id ?? `zone-${i + 1}`,
    name: z.name ?? `Zone ${i + 1}`,
    lowKey: clamp(Math.round(z.lowKey), lowKey, highKey),
    highKey: clamp(Math.round(z.highKey), lowKey, highKey),
    rootKey: clamp(Math.round(z.rootKey ?? z.lowKey), lowKey, highKey),
    lowVel: clamp(Math.round(z.lowVel ?? 0), 0, 127),
    highVel: clamp(Math.round(z.highVel ?? 127), 0, 127),
    palette: z.palette ?? SLICE_PALETTES[i % SLICE_PALETTES.length],
  }));
  let selectedId = spec.selectedId ?? zones[2]?.id ?? zones[0]?.id ?? null;
  let activeHit = null;
  const title = spec.title ?? 'MULTISAMPLE KEYZONE MAP';
  const onChange = typeof spec.onChange === 'function' ? spec.onChange : () => {};
  const onSelect = typeof spec.onSelect === 'function' ? spec.onSelect : () => {};

  const HEADER_H = 20;
  const AXIS_W = 30;
  const KEYS_H = 24;
  let drag = null;

  function emit() {
    onChange(zones.map((z) => ({ ...z })));
  }

  function layout(w, h) {
    const gridX = AXIS_W;
    const gridY = HEADER_H;
    const gridW = Math.max(80, w - AXIS_W - 6);
    const gridH = Math.max(60, h - HEADER_H - KEYS_H - 6);
    const keyW = gridW / keySpan;
    const keysY = gridY + gridH + 2;
    return { w, h, gridX, gridY, gridW, gridH, keyW, keysY };
  }

  function zoneRect(z, lay) {
    const x0 = lay.gridX + (z.lowKey - lowKey) * lay.keyW;
    const x1 = lay.gridX + (z.highKey - lowKey + 1) * lay.keyW;
    const y0 = lay.gridY + (1 - z.highVel / 127) * lay.gridH;
    const y1 = lay.gridY + (1 - z.lowVel / 127) * lay.gridH;
    return { x: x0, y: y0, w: Math.max(6, x1 - x0), h: Math.max(8, y1 - y0) };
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
    ctx.fillStyle = theme.surfaces.well;
    ctx.fillRect(0, 0, w, h);

    // Header
    const selZone = zones.find((z) => z.id === selectedId);
    ctx.font = `700 9.5px ${theme.typography.mono}`;
    ctx.textBaseline = 'middle';
    ctx.fillStyle = theme.accent;
    ctx.fillText(title, 8, HEADER_H / 2 + 0.5);
    if (selZone) {
      ctx.fillStyle = theme.ink.muted;
      ctx.textAlign = 'right';
      ctx.fillText(
        `${selZone.name} · ${noteName(selZone.lowKey)}–${noteName(selZone.highKey)} · VEL ${selZone.lowVel}–${selZone.highVel}`,
        w - 8,
        HEADER_H / 2 + 0.5,
      );
      ctx.textAlign = 'left';
    }

    // Velocity gridlines & left labels
    for (const vel of [0, 32, 64, 96, 127]) {
      const y = Math.round(lay.gridY + (1 - vel / 127) * lay.gridH) + 0.5;
      ctx.strokeStyle = withAlpha(theme.surfaces.grid, 0.85);
      ctx.lineWidth = 1;
      ctx.beginPath();
      ctx.moveTo(lay.gridX, y);
      ctx.lineTo(lay.gridX + lay.gridW, y);
      ctx.stroke();

      ctx.fillStyle = theme.ink.dim;
      ctx.font = `600 8px ${theme.typography.mono}`;
      ctx.textAlign = 'right';
      ctx.fillText(String(vel), AXIS_W - 4, clamp(y, lay.gridY + 5, lay.gridY + lay.gridH - 4));
      ctx.textAlign = 'left';
    }

    // Vertical octave lines + mini piano strip along bottom
    for (let k = lowKey; k <= highKey; k++) {
      const x = lay.gridX + (k - lowKey) * lay.keyW;
      const isBlack = IS_BLACK[((k % 12) + 12) % 12];
      const isC = k % 12 === 0;

      if (isC) {
        ctx.strokeStyle = withAlpha(theme.surfaces.borderStrong, 0.75);
        ctx.beginPath();
        ctx.moveTo(Math.round(x) + 0.5, lay.gridY);
        ctx.lineTo(Math.round(x) + 0.5, lay.gridY + lay.gridH);
        ctx.stroke();
      }

      // Bottom piano cell
      ctx.fillStyle = isBlack ? (isLight ? '#262b33' : '#0a0d13') : isLight ? '#f3efe8' : '#252e3f';
      ctx.fillRect(x, lay.keysY, Math.max(1, lay.keyW - 0.6), isBlack ? KEYS_H * 0.62 : KEYS_H);
      if (isC) {
        ctx.fillStyle = isLight ? '#22262e' : '#cbd5e1';
        ctx.font = `700 7.5px ${theme.typography.mono}`;
        ctx.fillText(noteName(k), x + 2, lay.keysY + KEYS_H - 5);
      }
    }

    // Draw sample zones (selected last so it renders on top)
    const ordered = [...zones].sort((a, b) =>
      a.id === selectedId ? 1 : b.id === selectedId ? -1 : 0,
    );
    for (const z of ordered) {
      const r = zoneRect(z, lay);
      const col = resolvePalette(theme, z.palette, theme.accent);
      const isSel = z.id === selectedId;

      ctx.fillStyle = withAlpha(col, isSel ? (isLight ? 0.36 : 0.34) : isLight ? 0.22 : 0.2);
      ctx.beginPath();
      ctx.roundRect(r.x + 1, r.y + 1, Math.max(4, r.w - 2), Math.max(4, r.h - 2), 2);
      ctx.fill();

      ctx.strokeStyle = isSel ? (isLight ? '#14171f' : '#ffffff') : col;
      ctx.lineWidth = isSel ? 1.5 : 1;
      ctx.stroke();

      // Root key pin on bottom keyboard strip
      const rx = lay.gridX + (z.rootKey - lowKey + 0.5) * lay.keyW;
      ctx.fillStyle = col;
      ctx.beginPath();
      ctx.arc(rx, lay.keysY + 4, isSel ? 3.5 : 2.4, 0, Math.PI * 2);
      ctx.fill();

      if (r.w >= 44 && r.h >= 16) {
        ctx.fillStyle = isLight ? theme.ink.text : '#f1f5f9';
        ctx.font = `700 8.5px ${theme.typography.mono}`;
        ctx.save();
        ctx.beginPath();
        ctx.rect(r.x + 3, r.y + 2, r.w - 6, r.h - 4);
        ctx.clip();
        ctx.fillText(z.name, r.x + 5, r.y + 10);
        ctx.restore();
      }
    }

    // Live MIDI note × velocity hit crosshair
    if (activeHit) {
      const hx = lay.gridX + (clamp(activeHit.note, lowKey, highKey) - lowKey + 0.5) * lay.keyW;
      const hy = lay.gridY + (1 - clamp(activeHit.velocity, 0, 127) / 127) * lay.gridH;
      ctx.fillStyle = theme.status.warn;
      ctx.beginPath();
      ctx.arc(hx, hy, 4.5, 0, Math.PI * 2);
      ctx.fill();
      ctx.strokeStyle = '#ffffff';
      ctx.lineWidth = 1.2;
      ctx.stroke();
    }

    ctx.strokeStyle = theme.surfaces.border;
    ctx.lineWidth = 1;
    ctx.strokeRect(0.5, 0.5, w - 1, h - 1);
  }

  function pointerCoords(e) {
    const rect = canvas.getBoundingClientRect();
    return { x: e.clientX - rect.left, y: e.clientY - rect.top };
  }

  function hitZone(px, py, lay) {
    for (let i = zones.length - 1; i >= 0; i--) {
      const z = zones[i];
      const r = zoneRect(z, lay);
      if (px >= r.x && px <= r.x + r.w && py >= r.y && py <= r.y + r.h) {
        if (px <= r.x + 7) return { zone: z, mode: 'left' };
        if (px >= r.x + r.w - 7) return { zone: z, mode: 'right' };
        if (py <= r.y + 7) return { zone: z, mode: 'top' };
        if (py >= r.y + r.h - 7) return { zone: z, mode: 'bottom' };
        return { zone: z, mode: 'move' };
      }
    }
    return null;
  }

  let kzPointerId = null;
  canvas.addEventListener('pointerdown', (e) => {
    if (e.isPrimary === false) return;
    if (e.pointerType === 'mouse' && e.button !== undefined && e.button !== 0) return;
    const { width: w, height: h } = measure();
    const lay = layout(w, h);
    const p = pointerCoords(e);
    const hit = hitZone(p.x, p.y, lay);
    if (!hit) return;
    e.preventDefault();
    selectedId = hit.zone.id;
    onSelect({ ...hit.zone });
    kzPointerId = e.pointerId;
    try {
      canvas.setPointerCapture?.(e.pointerId);
    } catch {}
    drag = {
      zone: hit.zone,
      mode: hit.mode,
      startX: p.x,
      startY: p.y,
      orig: { ...hit.zone },
    };
    draw();
  });

  canvas.addEventListener('pointermove', (e) => {
    const { width: w, height: h } = measure();
    const lay = layout(w, h);
    const p = pointerCoords(e);
    if (!drag) {
      const hit = hitZone(p.x, p.y, lay);
      canvas.style.cursor = !hit
        ? 'default'
        : hit.mode === 'left' || hit.mode === 'right'
          ? 'ew-resize'
          : hit.mode === 'top' || hit.mode === 'bottom'
            ? 'ns-resize'
            : 'grab';
      return;
    }
    if (kzPointerId !== null && e.pointerId !== kzPointerId) return;
    e.preventDefault();
    const dKeys = Math.round((p.x - drag.startX) / lay.keyW);
    const dVel = Math.round(-((p.y - drag.startY) / lay.gridH) * 127);
    const z = drag.zone;
    if (drag.mode === 'move') {
      const span = drag.orig.highKey - drag.orig.lowKey;
      const vSpan = drag.orig.highVel - drag.orig.lowVel;
      z.lowKey = clamp(drag.orig.lowKey + dKeys, lowKey, highKey - span);
      z.highKey = z.lowKey + span;
      z.rootKey = clamp(drag.orig.rootKey + (z.lowKey - drag.orig.lowKey), z.lowKey, z.highKey);
      z.lowVel = clamp(drag.orig.lowVel + dVel, 0, 127 - vSpan);
      z.highVel = z.lowVel + vSpan;
    } else if (drag.mode === 'left') {
      z.lowKey = clamp(drag.orig.lowKey + dKeys, lowKey, z.highKey);
    } else if (drag.mode === 'right') {
      z.highKey = clamp(drag.orig.highKey + dKeys, z.lowKey, highKey);
    } else if (drag.mode === 'top') {
      z.highVel = clamp(drag.orig.highVel + dVel, z.lowVel + 8, 127);
    } else if (drag.mode === 'bottom') {
      z.lowVel = clamp(drag.orig.lowVel + dVel, 0, z.highVel - 8);
    }
    draw();
    emit();
  });

  for (const ev of ['pointerup', 'pointercancel', 'lostpointercapture']) {
    canvas.addEventListener(ev, (e) => {
      if (kzPointerId !== null && e.pointerId !== kzPointerId) return;
      drag = null;
      kzPointerId = null;
    });
  }

  const unsub = onThemeChange(draw);
  const stopResize = observeResize(element, draw);
  draw();

  return finishMount(
    {
      setZones(next) {
        zones = (next ?? []).map((z, i) => ({ ...z, id: z.id ?? `zone-${i + 1}` }));
        draw();
      },
      getZones: () => zones.map((z) => ({ ...z })),
      setActiveHit(hit) {
        activeHit = hit;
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

// ── 3. 4×4 Drum Machine Pad Rack ─────────────────────────────────────────────

const DEFAULT_DRUM_PADS = [
  { id: 'p12', name: 'CRASH', note: 49, palette: 'pink', choke: 'C2' },
  { id: 'p13', name: 'RIDE', note: 51, palette: 'pink', choke: 'C2' },
  { id: 'p14', name: 'RIM', note: 37, palette: 'violet' },
  { id: 'p15', name: 'ZAP', note: 56, palette: 'cyan' },
  { id: 'p8', name: 'HI TOM', note: 50, palette: 'blue' },
  { id: 'p9', name: 'MID TOM', note: 47, palette: 'blue' },
  { id: 'p10', name: 'LO TOM', note: 43, palette: 'blue' },
  { id: 'p11', name: 'PERC', note: 48, palette: 'violet' },
  { id: 'p4', name: 'CHH', note: 42, palette: 'amber', choke: 'C1' },
  { id: 'p5', name: 'OHH', note: 46, palette: 'amber', choke: 'C1' },
  { id: 'p6', name: 'SHAKER', note: 54, palette: 'green' },
  { id: 'p7', name: 'TAMB', note: 55, palette: 'green' },
  { id: 'p0', name: 'KICK', note: 36, palette: 'red' },
  { id: 'p1', name: 'SUB 808', note: 35, palette: 'red' },
  { id: 'p2', name: 'SNARE', note: 38, palette: 'cyan' },
  { id: 'p3', name: 'CLAP', note: 39, palette: 'cyan' },
];

export function mountDrumRack(element, spec = {}) {
  const { canvas, measure } = setupCanvas(element, spec.width ?? 420, spec.height ?? 290);
  const cols = Math.max(2, Number(spec.cols ?? 4));
  const rows = Math.max(2, Number(spec.rows ?? 4));
  const pads = (spec.pads ?? DEFAULT_DRUM_PADS).slice(0, cols * rows).map((p, i) => ({
    id: p.id ?? `pad-${i}`,
    name: p.name ?? `PAD ${i + 1}`,
    note: p.note ?? 36 + i,
    palette: p.palette ?? SLICE_PALETTES[i % SLICE_PALETTES.length],
    choke: p.choke ?? '',
    muted: Boolean(p.muted),
    solo: Boolean(p.solo),
    hit: 0,
    seed: (i + 1) * 1.73,
  }));
  let selectedIdx = clamp(Math.round(spec.selected ?? 12), 0, Math.max(0, pads.length - 1));
  const onTrigger = typeof spec.onTrigger === 'function' ? spec.onTrigger : () => {};
  const onChange = typeof spec.onChange === 'function' ? spec.onChange : () => {};
  let destroyed = false;
  const timers = new Set();

  function scheduleDecay(pad) {
    const id = setTimeout(() => {
      timers.delete(id);
      if (destroyed) return;
      pad.hit = 0;
      draw();
    }, 140);
    timers.add(id);
  }

  function padRect(idx, w, h) {
    const gap = 6;
    const padX = 6;
    const padY = 6;
    const cellW = (w - padX * 2 - gap * (cols - 1)) / cols;
    const cellH = (h - padY * 2 - gap * (rows - 1)) / rows;
    const c = idx % cols;
    const r = Math.floor(idx / cols);
    return {
      x: padX + c * (cellW + gap),
      y: padY + r * (cellH + gap),
      w: cellW,
      h: cellH,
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
    ctx.fillStyle = theme.surfaces.well;
    ctx.fillRect(0, 0, w, h);

    const anySolo = pads.some((p) => p.solo);

    pads.forEach((pad, idx) => {
      const r = padRect(idx, w, h);
      const col = resolvePalette(theme, pad.palette, theme.accent);
      const isSel = idx === selectedIdx;
      const silenced = pad.muted || (anySolo && !pad.solo);
      const hitGlow = clamp(pad.hit, 0, 1);

      // Pad body
      ctx.fillStyle = silenced
        ? theme.surfaces.panelAlt
        : hitGlow > 0.05
          ? mixHex(theme.surfaces.control, col, 0.45 + hitGlow * 0.45)
          : mixHex(theme.surfaces.panel, col, isSel ? 0.18 : 0.08);
      ctx.beginPath();
      ctx.roundRect(r.x, r.y, r.w, r.h, theme.radii.control);
      ctx.fill();

      // Top color accent bar
      ctx.fillStyle = silenced ? theme.surfaces.border : col;
      ctx.fillRect(r.x + 1, r.y + 1, r.w - 2, 2.5);

      // Border
      ctx.strokeStyle = isSel ? col : hitGlow > 0.1 ? col : theme.surfaces.borderStrong;
      ctx.lineWidth = isSel || hitGlow > 0.1 ? 1.5 : 1;
      ctx.beginPath();
      ctx.roundRect(r.x + 0.5, r.y + 0.5, r.w - 1, r.h - 1, theme.radii.control);
      ctx.stroke();

      // Miniature transient waveform silhouette inside pad
      const waveY = r.y + r.h * 0.56;
      const waveH = r.h * 0.24;
      ctx.beginPath();
      const steps = 22;
      for (let s = 0; s <= steps; s++) {
        const u = s / steps;
        const x = r.x + 6 + u * (r.w - 12);
        const env = Math.exp(-u * (2.6 + (pad.seed % 2.5)));
        const y = waveY - Math.sin(u * 18 + pad.seed * 4) * env * waveH;
        if (s === 0) ctx.moveTo(x, y);
        else ctx.lineTo(x, y);
      }
      ctx.strokeStyle = silenced ? withAlpha(theme.ink.dim, 0.35) : withAlpha(col, 0.72);
      ctx.lineWidth = 1.25;
      ctx.stroke();

      // Pad name & MIDI note badge
      ctx.font = `700 9.5px ${theme.typography.mono}`;
      ctx.textBaseline = 'top';
      ctx.fillStyle = silenced ? theme.ink.dim : theme.ink.text;
      ctx.fillText(pad.name, r.x + 6, r.y + 7);

      ctx.font = `600 8px ${theme.typography.mono}`;
      ctx.textAlign = 'right';
      ctx.fillStyle = theme.ink.dim;
      ctx.fillText(noteName(pad.note), r.x + r.w - 5, r.y + 7);
      ctx.textAlign = 'left';

      // Bottom row: Choke tag + M / S micro pills
      const pillY = r.y + r.h - 15;
      if (pad.choke) {
        ctx.fillStyle = withAlpha(col, 0.2);
        ctx.fillRect(r.x + 6, pillY, 18, 11);
        ctx.fillStyle = isLight ? theme.ink.text : col;
        ctx.font = `700 7.5px ${theme.typography.mono}`;
        ctx.fillText(pad.choke, r.x + 8, pillY + 2);
      }

      // Mute & Solo pills (right bottom corner)
      const drawPill = (px, label, active, activeBg) => {
        ctx.fillStyle = active ? activeBg : withAlpha(theme.surfaces.control, 0.85);
        ctx.fillRect(px, pillY, 13, 11);
        ctx.strokeStyle = active ? activeBg : theme.surfaces.border;
        ctx.lineWidth = 0.8;
        ctx.strokeRect(px + 0.5, pillY + 0.5, 12, 10);
        ctx.fillStyle = active ? '#0b0e14' : theme.ink.dim;
        ctx.font = `700 7.5px ${theme.typography.mono}`;
        ctx.textAlign = 'center';
        ctx.fillText(label, px + 6.5, pillY + 2);
        ctx.textAlign = 'left';
      };
      drawPill(r.x + r.w - 32, 'M', pad.muted, theme.status.err);
      drawPill(r.x + r.w - 17, 'S', pad.solo, theme.status.warn);
    });

    ctx.strokeStyle = theme.surfaces.border;
    ctx.lineWidth = 1;
    ctx.strokeRect(0.5, 0.5, w - 1, h - 1);
  }

  canvas.addEventListener('pointerdown', (e) => {
    if (e.pointerType === 'mouse' && e.button !== undefined && e.button !== 0) return;
    e.preventDefault();
    const rect = canvas.getBoundingClientRect();
    const px = e.clientX - rect.left;
    const py = e.clientY - rect.top;
    const { width: w, height: h } = measure();

    for (let i = 0; i < pads.length; i++) {
      const r = padRect(i, w, h);
      if (px >= r.x && px <= r.x + r.w && py >= r.y && py <= r.y + r.h) {
        const pad = pads[i];
        const pillY = r.y + r.h - 16;
        // Check M/S micro pills
        if (py >= pillY && px >= r.x + r.w - 33 && px <= r.x + r.w - 18) {
          pad.muted = !pad.muted;
          onChange(pads.map((p) => ({ ...p })));
          draw();
          return;
        }
        if (py >= pillY && px >= r.x + r.w - 18) {
          pad.solo = !pad.solo;
          onChange(pads.map((p) => ({ ...p })));
          draw();
          return;
        }

        selectedIdx = i;
        // Velocity mapped from vertical hit position inside pad (top = hard, bottom = soft)
        const vel = clamp(1 - ((py - r.y) / Math.max(1, r.h)) * 0.65, 0.35, 1);
        pad.hit = vel;
        onTrigger({ index: i, pad: { ...pad }, note: pad.note, velocity: vel });
        draw();
        scheduleDecay(pad);
        return;
      }
    }
  });

  const unsub = onThemeChange(draw);
  const stopResize = observeResize(element, draw);
  draw();

  return finishMount(
    {
      triggerPad(index, velocity = 0.9) {
        const pad = pads[index];
        if (!pad || destroyed) return;
        pad.hit = clamp(velocity, 0, 1);
        draw();
        scheduleDecay(pad);
      },
      getPads: () => pads.map((p) => ({ ...p })),
      paint: draw,
      destroy() {
        destroyed = true;
        for (const id of timers) clearTimeout(id);
        timers.clear();
        unsub();
        stopResize();
      },
    },
    spec,
  );
}
