// @ts-self-types="./synth-widgets.d.ts"
// Deep sound-design & modulation widgets for Manifold synthesizers and samplers:
// Mod Matrix, MSEG (multi-segment curved envelope/LFO), 3D Stacked Wavetable Viewer,
// and Granular / Multi-Slice Grain Cloud Waveform.
// Zero dependencies, live-reactive to Manifold ThemeTokens.
import { fillRoundedRect, mountCompactSlider, strokeRoundedRect } from './compact-slider.js';
import { enableTouchSurface } from './touch-drag.js';
import { getSharedAnnouncer } from './a11y.js';
import { widgetEditor } from './widget-editor.js';
import { mountDropdown } from './dropdown.js';
import { mountButton, mountToggle } from './widgets.js';
import {
  mixHex,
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

// ── 1. Modulation Matrix (Source → Bipolar Amount → Destination + Mute) ──────

const DEFAULT_SOURCES = [
  'LFO 1',
  'LFO 2',
  'MSEG 1',
  'Amp Env',
  'Velocity',
  'Mod Wheel',
  'Aftertouch',
  'Random',
];
const DEFAULT_TARGETS = [
  'Cutoff',
  'Resonance',
  'WT Morph',
  'WT Warp',
  'Pitch',
  'Detune',
  'Drive',
  'Pan',
  'Space Mix',
];
const DEFAULT_MOD_ROWS = [
  { source: 'LFO 1', target: 'Cutoff', amount: 0.48, enabled: true, palette: 'violet' },
  { source: 'MSEG 1', target: 'WT Morph', amount: 0.72, enabled: true, palette: 'cyan' },
  { source: 'Velocity', target: 'Drive', amount: 0.35, enabled: true, palette: 'amber' },
  { source: 'LFO 2', target: 'Pan', amount: -0.42, enabled: true, palette: 'green' },
  { source: 'Aftertouch', target: 'Resonance', amount: 0.28, enabled: false, palette: 'pink' },
];

export function mountModMatrix(element, spec = {}) {
  const sources = [...(spec.sources ?? DEFAULT_SOURCES)];
  const targets = [...(spec.targets ?? DEFAULT_TARGETS)];
  let rows = (spec.rows ?? DEFAULT_MOD_ROWS).map((r, i) => ({
    source: r.source ?? sources[0],
    target: r.target ?? targets[0],
    amount: clamp(Number(r.amount ?? 0), -1, 1),
    enabled: r.enabled !== false,
    palette: r.palette ?? ['violet', 'cyan', 'amber', 'green', 'pink', 'blue'][i % 6],
  }));
  let onChange = typeof spec.onChange === 'function' ? spec.onChange : () => {};

  const wrap = document.createElement('div');
  wrap.className = 'mf-stack';
  wrap.style.gap = '4px';

  let mounted = [];

  function emit() {
    onChange(rows.map((r) => ({ ...r })));
  }

  function render() {
    for (const h of mounted) h.destroy?.();
    mounted = [];

    const head = document.createElement('div');
    head.style.display = 'grid';
    head.style.gridTemplateColumns =
      '26px minmax(92px,1fr) minmax(110px,1.3fr) minmax(92px,1fr) 24px';
    head.style.gap = '4px';
    head.style.fontSize = '9.5px';
    head.style.fontWeight = '700';
    head.style.letterSpacing = '0.06em';
    head.style.textTransform = 'uppercase';
    head.style.color = 'var(--mf-text-dim)';
    head.style.padding = '0 2px';
    for (const text of ['ON', 'SOURCE', 'AMOUNT', 'TARGET', '']) {
      const span = document.createElement('span');
      span.textContent = text;
      head.append(span);
    }

    const list = document.createElement('div');
    list.className = 'mf-stack';
    list.style.gap = '4px';

    rows.forEach((row, idx) => {
      const line = document.createElement('div');
      line.style.display = 'grid';
      line.style.gridTemplateColumns =
        '26px minmax(92px,1fr) minmax(110px,1.3fr) minmax(92px,1fr) 24px';
      line.style.gap = '4px';
      line.style.alignItems = 'center';

      const onSlot = document.createElement('div');
      const srcSlot = document.createElement('div');
      const amtSlot = document.createElement('div');
      amtSlot.className = 'mf-slider';
      const dstSlot = document.createElement('div');
      const delSlot = document.createElement('div');
      line.append(onSlot, srcSlot, amtSlot, dstSlot, delSlot);
      list.append(line);

      const tog = mountToggle(onSlot, {
        label: '',
        value: row.enabled,
        toggleStyle: 'fill',
        onChange: (v) => {
          row.enabled = v;
          emit();
        },
      });
      const srcDrop = mountDropdown(srcSlot, {
        options: sources.map((s) => ({ label: s, value: s })),
        value: row.source,
        onChange: (v) => {
          row.source = String(v);
          emit();
        },
      });
      const amtSlider = mountCompactSlider(amtSlot, {
        min: -1,
        max: 1,
        value: row.amount,
        bidirectional: true,
        palette: row.palette,
        format: (v) => `${v >= 0 ? '+' : ''}${Math.round(v * 100)}%`,
        onChange: (v) => {
          row.amount = v;
          emit();
        },
      });
      const dstDrop = mountDropdown(dstSlot, {
        options: targets.map((t) => ({ label: t, value: t })),
        value: row.target,
        onChange: (v) => {
          row.target = String(v);
          emit();
        },
      });
      const delBtn = mountButton(delSlot, {
        label: '×',
        onClick: () => {
          rows.splice(idx, 1);
          render();
          emit();
        },
      });
      mounted.push(tog, srcDrop, amtSlider, dstDrop, delBtn);
    });

    const footer = document.createElement('div');
    footer.style.display = 'flex';
    footer.style.justifyContent = 'space-between';
    footer.style.alignItems = 'center';
    footer.style.marginTop = '2px';
    const countSpan = document.createElement('span');
    countSpan.className = 'mf-card-meta';
    countSpan.textContent = `${rows.filter((r) => r.enabled).length} / ${rows.length} active routes`;
    const addSlot = document.createElement('div');
    addSlot.style.width = '84px';
    footer.append(countSpan, addSlot);
    const addBtn = mountButton(addSlot, {
      label: '+ Route',
      onClick: () => {
        if (rows.length >= 12) return;
        rows.push({
          source: sources[rows.length % sources.length],
          target: targets[rows.length % targets.length],
          amount: 0.35,
          enabled: true,
          palette: ['violet', 'cyan', 'amber', 'green', 'pink', 'blue'][rows.length % 6],
        });
        render();
        emit();
      },
    });
    mounted.push(addBtn);

    wrap.replaceChildren(head, list, footer);
  }

  element.replaceChildren(wrap);
  render();

  return finishMount(
    {
      element: wrap,
      paint() {
        for (const h of mounted) h.paint?.();
      },
      getRows: () => rows.map((r) => ({ ...r })),
      setRows(next) {
        rows = (next ?? []).map((r, i) => ({
          source: r.source ?? sources[0],
          target: r.target ?? targets[0],
          amount: clamp(Number(r.amount ?? 0), -1, 1),
          enabled: r.enabled !== false,
          palette: r.palette ?? ['violet', 'cyan', 'amber', 'green', 'pink', 'blue'][i % 6],
        }));
        render();
      },
      onChange(cb) {
        onChange = typeof cb === 'function' ? cb : () => {};
      },
      destroy() {
        for (const h of mounted) h.destroy?.();
        mounted = [];
        wrap.remove();
      },
    },
    spec,
  );
}

// ── 2. MSEG — Multi-Segment Editable Envelope / Custom LFO Editor ────────────

function evalSegment(y0, y1, u, tension) {
  const k = clamp(tension, -1, 1);
  const pow = Math.pow(2.8, -k);
  return y0 + (y1 - y0) * Math.pow(clamp(u, 0, 1), pow);
}

const DEFAULT_MSEG_POINTS = [
  { x: 0, y: 0, curve: 0 },
  { x: 0.14, y: 1, curve: -0.35 },
  { x: 0.36, y: 0.42, curve: 0.45 },
  { x: 0.62, y: 0.82, curve: -0.2 },
  { x: 0.84, y: 0.25, curve: 0.5 },
  { x: 1, y: 0, curve: 0.25 },
];

export function mountMseg(element, spec = {}) {
  let points = (spec.points ?? DEFAULT_MSEG_POINTS).map((p) => ({
    x: clamp(Number(p.x), 0, 1),
    y: clamp(Number(p.y), 0, 1),
    curve: clamp(Number(p.curve ?? 0), -1, 1),
  }));
  let gridDivs = Math.max(4, Math.min(32, Math.floor(spec.grid ?? 8)));
  let snap = Boolean(spec.snap ?? false);
  let loopStart = Number.isInteger(spec.loopStart) ? spec.loopStart : 1;
  let loopEnd = Number.isInteger(spec.loopEnd) ? spec.loopEnd : Math.min(4, points.length - 1);
  const title = spec.title ?? 'MSEG 1';
  const editor = widgetEditor(element, spec.editor, `${title} points`);
  let syncEditor = () => {};
  const paletteKey = typeof spec.palette === 'string' ? spec.palette : 'violet';
  let waveform = null; // Float32Array / number[] of live scrolling audio samples (-1..1)
  let playhead = -1; // 0..1 live playhead phase (<0 hides cursor)
  let dragMode = ''; // 'point' | 'curve'
  let dragIdx = -1;
  let selectedIdx = 0;
  let onChange = typeof spec.onChange === 'function' ? spec.onChange : () => {};

  if (spec.height) element.style.height = `${spec.height}px`;
  else element.style.height = '178px';
  element.style.touchAction = 'none';
  element.tabIndex = 0;
  element.setAttribute('role', 'application');
  element.setAttribute('aria-roledescription', 'multi-segment envelope');
  element.setAttribute('aria-label', `${title} multi-segment envelope`);

  const syncMsegAria = (announce = false) => {
    selectedIdx = clamp(selectedIdx, 0, Math.max(0, points.length - 1));
    const p = points[selectedIdx];
    const text = p
      ? `Point ${selectedIdx + 1} of ${points.length}, time ${Math.round(p.x * 100)}%, level ${Math.round(p.y * 100)}%, curve ${p.curve.toFixed(2)}`
      : `${points.length} points`;
    element.setAttribute('aria-valuetext', text);
    syncEditor();
    if (announce) getSharedAnnouncer(element).announce(`${title}: ${text}`);
  };
  syncMsegAria(false);

  const padL = 8;
  const padR = 8;
  const padT = 20;
  const padB = 14;
  const ptToPx = (p, w, h) => ({
    px: padL + p.x * Math.max(10, w - padL - padR),
    py: padT + (1 - p.y) * Math.max(10, h - padT - padB),
  });

  const { paint, cleanup } = setupCanvas(element, 'mf-mseg', (canvas) => {
    const { ctx, w, h } = getCtx(canvas, element, 360, 178);
    const theme = resolveTheme(element);
    const r = theme.radii.well;
    const col = resolvePalettePair(theme, paletteKey).colour;
    const loopCol = resolvePalettePair(theme, 'cyan').colour;
    const gw = Math.max(10, w - padL - padR);
    const gh = Math.max(10, h - padT - padB);
    const bottomY = padT + gh;

    fillRoundedRect(ctx, 0.5, 0.5, w - 1, h - 1, r, theme.surfaces.well);

    // Beat grid
    ctx.strokeStyle = theme.surfaces.grid;
    ctx.lineWidth = 1;
    for (let i = 1; i < gridDivs; i++) {
      const gx = Math.round(padL + (i / gridDivs) * gw) + 0.5;
      ctx.beginPath();
      ctx.moveTo(gx, padT);
      ctx.lineTo(gx, bottomY);
      ctx.stroke();
    }
    for (let j = 1; j < 4; j++) {
      const gy = Math.round(padT + (j / 4) * gh) + 0.5;
      ctx.beginPath();
      ctx.moveTo(padL, gy);
      ctx.lineTo(padL + gw, gy);
      ctx.stroke();
    }

    // Optional live scrolling audio waveform behind the curve
    if (waveform && waveform.length > 1) {
      const midY = padT + gh * 0.5;
      const amp = gh * 0.44;
      const n = waveform.length;
      ctx.beginPath();
      for (let i = 0; i < n; i++) {
        const wx = padL + (i / (n - 1)) * gw;
        const wy = midY - clamp(waveform[i], -1, 1) * amp;
        if (i === 0) ctx.moveTo(wx, wy);
        else ctx.lineTo(wx, wy);
      }
      ctx.strokeStyle = withAlpha(
        theme.ink.wellMuted ?? theme.ink.muted,
        theme.mode === 'light' ? 0.32 : 0.28,
      );
      ctx.lineWidth = 1.15;
      ctx.stroke();

      // Mirrored subtle RMS envelope fill
      ctx.beginPath();
      ctx.moveTo(padL, midY);
      for (let i = 0; i < n; i++) {
        const wx = padL + (i / (n - 1)) * gw;
        const mag = Math.min(1, Math.abs(waveform[i]));
        ctx.lineTo(wx, midY - mag * amp);
      }
      for (let i = n - 1; i >= 0; i--) {
        const wx = padL + (i / (n - 1)) * gw;
        const mag = Math.min(1, Math.abs(waveform[i]));
        ctx.lineTo(wx, midY + mag * amp);
      }
      ctx.closePath();
      ctx.fillStyle = withAlpha(
        theme.ink.wellText ?? theme.ink.text,
        theme.mode === 'light' ? 0.08 : 0.09,
      );
      ctx.fill();
    }

    // Optional Loop Region bracket
    if (loopStart >= 0 && loopEnd > loopStart && loopEnd < points.length) {
      const lx0 = ptToPx(points[loopStart], w, h).px;
      const lx1 = ptToPx(points[loopEnd], w, h).px;
      ctx.fillStyle = withAlpha(loopCol, theme.mode === 'light' ? 0.1 : 0.08);
      ctx.fillRect(lx0, padT, Math.max(0, lx1 - lx0), gh);
      ctx.strokeStyle = withAlpha(loopCol, 0.5);
      ctx.setLineDash([2, 2]);
      ctx.beginPath();
      ctx.moveTo(lx0, padT);
      ctx.lineTo(lx0, bottomY);
      ctx.moveTo(lx1, padT);
      ctx.lineTo(lx1, bottomY);
      ctx.stroke();
      ctx.setLineDash([]);
    }

    // Filled curved envelope body + stroke
    ctx.beginPath();
    const first = ptToPx(points[0], w, h);
    ctx.moveTo(first.px, bottomY);
    ctx.lineTo(first.px, first.py);
    for (let i = 0; i < points.length - 1; i++) {
      const p0 = points[i];
      const p1 = points[i + 1];
      const steps = 20;
      for (let s = 1; s <= steps; s++) {
        const u = s / steps;
        const x = p0.x + (p1.x - p0.x) * u;
        const y = evalSegment(p0.y, p1.y, u, p1.curve);
        const pos = ptToPx({ x, y }, w, h);
        ctx.lineTo(pos.px, pos.py);
      }
    }
    const last = ptToPx(points[points.length - 1], w, h);
    ctx.lineTo(last.px, bottomY);
    ctx.closePath();
    ctx.fillStyle = withAlpha(col, theme.mode === 'light' ? 0.18 : 0.2);
    ctx.fill();

    ctx.strokeStyle = col;
    ctx.lineWidth = 2;
    ctx.beginPath();
    ctx.moveTo(first.px, first.py);
    for (let i = 0; i < points.length - 1; i++) {
      const p0 = points[i];
      const p1 = points[i + 1];
      for (let s = 1; s <= 20; s++) {
        const u = s / 20;
        const pos = ptToPx(
          { x: p0.x + (p1.x - p0.x) * u, y: evalSegment(p0.y, p1.y, u, p1.curve) },
          w,
          h,
        );
        ctx.lineTo(pos.px, pos.py);
      }
    }
    ctx.stroke();

    // Curve tension diamond midpoints
    for (let i = 0; i < points.length - 1; i++) {
      const p0 = points[i];
      const p1 = points[i + 1];
      const mx = (p0.x + p1.x) * 0.5;
      const my = evalSegment(p0.y, p1.y, 0.5, p1.curve);
      const mp = ptToPx({ x: mx, y: my }, w, h);
      const active = dragMode === 'curve' && dragIdx === i + 1;
      ctx.fillStyle = active ? col : theme.surfaces.panel;
      ctx.strokeStyle = withAlpha(col, 0.85);
      ctx.lineWidth = 1.2;
      ctx.beginPath();
      ctx.moveTo(mp.px, mp.py - 3.5);
      ctx.lineTo(mp.px + 3.5, mp.py);
      ctx.lineTo(mp.px, mp.py + 3.5);
      ctx.lineTo(mp.px - 3.5, mp.py);
      ctx.closePath();
      ctx.fill();
      ctx.stroke();
    }

    // Optional beat-locked live playhead cursor
    if (playhead >= 0 && playhead <= 1) {
      const px = padL + playhead * gw;
      ctx.strokeStyle = withAlpha(theme.ink.wellText ?? theme.ink.text, 0.85);
      ctx.lineWidth = 1.25;
      ctx.beginPath();
      ctx.moveTo(px, padT);
      ctx.lineTo(px, bottomY);
      ctx.stroke();

      // Highlight glowing dot at exact live curve evaluation
      let evalY = points[0].y;
      for (let i = 0; i < points.length - 1; i++) {
        const p0 = points[i];
        const p1 = points[i + 1];
        if (playhead >= p0.x && playhead <= p1.x) {
          const span = Math.max(1e-5, p1.x - p0.x);
          evalY = evalSegment(p0.y, p1.y, clamp((playhead - p0.x) / span, 0, 1), p1.curve);
          break;
        }
      }
      const py = padT + (1 - evalY) * gh;
      ctx.fillStyle = col;
      ctx.beginPath();
      ctx.arc(px, py, 4, 0, Math.PI * 2);
      ctx.fill();
      ctx.strokeStyle = theme.ink.wellText ?? theme.ink.text;
      ctx.lineWidth = 1.2;
      ctx.stroke();
    }

    // Breakpoint nodes
    points.forEach((p, i) => {
      const pos = ptToPx(p, w, h);
      const active = (dragMode === 'point' && dragIdx === i) || i === selectedIdx;
      ctx.fillStyle = active ? col : theme.surfaces.well;
      ctx.strokeStyle = i === loopStart || i === loopEnd ? loopCol : col;
      ctx.lineWidth = 1.8;
      ctx.beginPath();
      ctx.arc(pos.px, pos.py, active ? 5.5 : 4.2, 0, Math.PI * 2);
      ctx.fill();
      ctx.stroke();
    });

    // Header
    ctx.font = `600 9.5px ${theme.typography.mono}`;
    ctx.fillStyle = col;
    ctx.textBaseline = 'top';
    ctx.fillText(`${title} · ${points.length} PTS`, 6, 4);
    ctx.textAlign = 'right';
    ctx.fillStyle = theme.ink.wellMuted ?? theme.ink.muted;
    ctx.fillText(`Grid 1/${gridDivs}${snap ? ' · SNAP' : ''} · Dbl-click add/del`, w - 6, 4);
    ctx.textAlign = 'left';

    strokeRoundedRect(
      ctx,
      0.5,
      0.5,
      w - 1,
      h - 1,
      r,
      dragIdx >= 0 ? col : theme.surfaces.border,
      1,
    );
  });

  // A breakpoint owns the incoming curve. Keep both loop anchors attached
  // to the same points when inserting or deleting an earlier neighbour.
  function insertPoint(index, x, y) {
    if (
      points.length >= 16 ||
      index <= 0 ||
      index >= points.length ||
      x < points[index - 1].x + 0.015 ||
      x > points[index].x - 0.015
    )
      return false;
    points.splice(index, 0, { x, y, curve: 0 });
    if (loopStart >= index) loopStart++;
    if (loopEnd >= index) loopEnd++;
    selectedIdx = index;
    return true;
  }
  function insertMidpoint() {
    if (points.length < 2) return false;
    const index = Math.min(points.length - 1, selectedIdx + 1);
    const a = points[index - 1];
    const b = points[index];
    const mid = (a.x + b.x) * 0.5;
    const x = snap ? Math.round(mid * gridDivs) / gridDivs : mid;
    return insertPoint(index, x, (a.y + b.y) * 0.5);
  }
  function removePoint(index) {
    if (index <= 0 || index >= points.length - 1) return false;
    points.splice(index, 1);
    if (loopStart > index) loopStart--;
    if (loopEnd > index) loopEnd--;
    selectedIdx = index;
    return true;
  }
  function commitPoint() {
    paint();
    syncMsegAria(true);
    onChange(points.map((p) => ({ ...p })));
  }
  if (spec.editor) {
    const picker = editor.field('select', 'Point');
    const time = editor.field('input', 'Time');
    const level = editor.field('input', 'Level');
    const curve = editor.field('input', 'Incoming curve');
    level.min = '0';
    level.max = '1';
    curve.min = '-1';
    curve.max = '1';
    const apply = editor.button('Apply point', applyPoint);
    const add = editor.button('Add point', () => {
      if (insertMidpoint()) commitPoint();
      else
        editor.status.textContent =
          'No space between these points. Select a wider segment or turn off snap.';
    });
    const remove = editor.button('Remove point', () => {
      if (removePoint(selectedIdx)) commitPoint();
    });
    let optionCount = -1;
    syncEditor = () => {
      const p = points[selectedIdx];
      const interior = selectedIdx > 0 && selectedIdx < points.length - 1;
      if (optionCount !== points.length) {
        editor.options(
          picker,
          points.map((_, i) => [i, `Point ${i + 1}`]),
        );
        optionCount = points.length;
      }
      picker.value = String(selectedIdx);
      time.value = String(p?.x ?? '');
      time.min = String(interior ? points[selectedIdx - 1].x + 0.015 : (p?.x ?? 0));
      time.max = String(interior ? points[selectedIdx + 1].x - 0.015 : (p?.x ?? 1));
      time.disabled = !interior;
      level.value = String(p?.y ?? '');
      level.disabled = !p;
      curve.value = String(p?.curve ?? '');
      curve.disabled = !selectedIdx;
      apply.disabled = !p;
      const active = document.activeElement;
      add.disabled = points.length < 2 || points.length >= 16;
      remove.disabled = !interior;
      if ((active === add && add.disabled) || (active === remove && remove.disabled))
        picker.focus();
      editor.status.textContent = '';
    };
    function applyPoint() {
      const p = points[selectedIdx];
      if (!p) return;
      const x = time.disabled ? p.x : Number(time.value);
      const y = Number(level.value);
      const c = curve.disabled ? p.curve : Number(curve.value);
      if (
        [time, level, curve].some((f) => !f.disabled && !f.value.trim()) ||
        ![x, y, c].every(Number.isFinite) ||
        y < 0 ||
        y > 1 ||
        c < -1 ||
        c > 1
      ) {
        editor.status.textContent = 'Enter numeric time, level from 0 to 1 and curve from −1 to 1.';
        return;
      }
      const at = snap && x !== p.x ? Math.round(x * gridDivs) / gridDivs : x;
      if (x < 0 || x > 1 || (at !== p.x && (at < Number(time.min) || at > Number(time.max)))) {
        editor.status.textContent = `Time must stay between ${time.min} and ${time.max} after snapping.`;
        return;
      }
      if (at === p.x && y === p.y && c === p.curve) {
        syncEditor();
        return;
      }
      points[selectedIdx] = { x: at, y, curve: c };
      commitPoint();
    }
    editor.listen(picker, 'change', () => {
      selectedIdx = Number(picker.value);
      syncMsegAria(true);
      paint();
    });
    for (const field of [time, level, curve]) {
      editor.listen(field, 'keydown', (e) => {
        if (e.key !== 'Enter' && e.key !== 'Escape') return;
        e.preventDefault();
        e.stopPropagation?.();
        if (e.key === 'Enter') applyPoint();
        else syncEditor();
      });
    }
    syncEditor();
  }

  let msegPointerId = null;
  editor.listen(element, 'pointerdown', (e) => {
    if (msegPointerId !== null && msegPointerId !== e.pointerId) return;
    if (e.pointerType === 'mouse' && e.button !== undefined && e.button !== 0) return;
    const rect = element.getBoundingClientRect();
    const mx = e.clientX - rect.left;
    const my = e.clientY - rect.top;
    const hitR = e.pointerType === 'touch' ? 20 : 10;
    for (let i = 0; i < points.length; i++) {
      const pos = ptToPx(points[i], rect.width, rect.height);
      if (Math.hypot(mx - pos.px, my - pos.py) <= hitR) {
        e.preventDefault();
        dragMode = 'point';
        dragIdx = i;
        selectedIdx = dragIdx;
        syncMsegAria(false);
        msegPointerId = e.pointerId;
        try {
          element.setPointerCapture?.(e.pointerId);
        } catch {}
        paint();
        return;
      }
    }
    for (let i = 0; i < points.length - 1; i++) {
      const p0 = points[i];
      const p1 = points[i + 1];
      const pos = ptToPx(
        { x: (p0.x + p1.x) * 0.5, y: evalSegment(p0.y, p1.y, 0.5, p1.curve) },
        rect.width,
        rect.height,
      );
      if (Math.hypot(mx - pos.px, my - pos.py) <= hitR) {
        e.preventDefault();
        dragMode = 'curve';
        dragIdx = i + 1;
        selectedIdx = dragIdx;
        syncMsegAria(false);
        msegPointerId = e.pointerId;
        try {
          element.setPointerCapture?.(e.pointerId);
        } catch {}
        paint();
        return;
      }
    }
  });
  editor.listen(element, 'pointermove', (e) => {
    if (dragIdx < 0 || (msegPointerId !== null && e.pointerId !== msegPointerId)) return;
    e.preventDefault();
    const rect = element.getBoundingClientRect();
    const gw = Math.max(10, rect.width - padL - padR);
    const gh = Math.max(10, rect.height - padT - padB);
    if (dragMode === 'point') {
      let nx = clamp((e.clientX - rect.left - padL) / gw, 0, 1);
      const ny = clamp(1 - (e.clientY - rect.top - padT) / gh, 0, 1);
      if (snap) nx = Math.round(nx * gridDivs) / gridDivs;
      if (dragIdx === 0) nx = 0;
      else if (dragIdx === points.length - 1) nx = 1;
      else nx = clamp(nx, points[dragIdx - 1].x + 0.015, points[dragIdx + 1].x - 0.015);
      points[dragIdx].x = nx;
      points[dragIdx].y = ny;
    } else if (dragMode === 'curve') {
      const ny = clamp(1 - (e.clientY - rect.top - padT) / gh, 0, 1);
      const p0 = points[dragIdx - 1];
      const p1 = points[dragIdx];
      const midY = (p0.y + p1.y) * 0.5;
      const dir = p1.y >= p0.y ? 1 : -1;
      points[dragIdx].curve = clamp(((ny - midY) / 0.35) * dir, -1, 1);
    }
    paint();
    syncMsegAria(false);
    onChange(points.map((p) => ({ ...p })));
  });
  for (const ev of ['pointerup', 'pointercancel', 'lostpointercapture']) {
    editor.listen(element, ev, (e) => {
      if (msegPointerId !== null && e.pointerId !== msegPointerId) return;
      if (dragIdx >= 0) {
        dragIdx = -1;
        dragMode = '';
        msegPointerId = null;
        paint();
      }
    });
  }
  editor.listen(element, 'dblclick', (e) => {
    const rect = element.getBoundingClientRect();
    const mx = e.clientX - rect.left;
    const my = e.clientY - rect.top;
    // Double-click interior point removes it
    for (let i = 1; i < points.length - 1; i++) {
      const pos = ptToPx(points[i], rect.width, rect.height);
      if (Math.hypot(mx - pos.px, my - pos.py) <= 10) {
        if (removePoint(i)) commitPoint();
        return;
      }
    }
    // Otherwise insert a new breakpoint sorted by x
    const gw = Math.max(10, rect.width - padL - padR);
    const gh = Math.max(10, rect.height - padT - padB);
    let nx = clamp((mx - padL) / gw, 0.02, 0.98);
    if (snap) nx = Math.round(nx * gridDivs) / gridDivs;
    const ny = clamp(1 - (my - padT) / gh, 0, 1);
    const index = points.findIndex((p) => p.x >= nx);
    if (insertPoint(index, nx, ny)) commitPoint();
  });

  editor.listen(element, 'keydown', (e) => {
    if (!points.length) return;
    selectedIdx = clamp(selectedIdx, 0, points.length - 1);
    const fine = e.shiftKey;
    if (e.key === '[' || e.key === ']') {
      e.preventDefault();
      selectedIdx = (selectedIdx + (e.key === ']' ? 1 : points.length - 1)) % points.length;
      paint();
      syncMsegAria(true);
      return;
    }
    const p = points[selectedIdx];
    let changed = false;
    if (e.key === 'ArrowUp' || e.key === 'ArrowDown') {
      const step = fine ? 0.01 : 0.05;
      p.y = clamp(p.y + (e.key === 'ArrowUp' ? step : -step), 0, 1);
      changed = true;
    } else if (
      (e.key === 'ArrowLeft' || e.key === 'ArrowRight') &&
      selectedIdx > 0 &&
      selectedIdx < points.length - 1
    ) {
      const step = snap ? 1 / gridDivs : fine ? 0.01 : 0.04;
      const lo = points[selectedIdx - 1].x + 0.015;
      const hi = points[selectedIdx + 1].x - 0.015;
      let nx = p.x + (e.key === 'ArrowRight' ? step : -step);
      if (snap) nx = Math.round(nx * gridDivs) / gridDivs;
      p.x = clamp(nx, lo, hi);
      changed = true;
    } else if (e.key === '+' || e.key === '=' || e.key === '-' || e.key === '_') {
      const step = fine ? 0.02 : 0.1;
      const dir = e.key === '+' || e.key === '=' ? 1 : -1;
      p.curve = clamp(p.curve + dir * step, -1, 1);
      changed = true;
    } else if (e.key === 'Insert' && points.length < 16) {
      changed = insertMidpoint();
    } else if (e.key === 'Delete' || e.key === 'Backspace') {
      changed = removePoint(selectedIdx);
    }
    if (!changed) return;
    e.preventDefault();
    commitPoint();
  });

  paint();
  return finishMount(
    {
      element,
      paint,
      getPoints: () => points.map((p) => ({ ...p })),
      /** Pack breakpoints directly for Rust `mseg` `NODE_RESOURCE.MSEG_POINTS` (remapping segment curve index & sign). */
      toResourceData() {
        const count = Math.min(16, points.length);
        const data = new Float32Array(count * 3);
        for (let i = 0; i < count; i++) {
          data[i * 3] = points[i].x;
          data[i * 3 + 1] = points[i].y;
          // mountMseg stores segment i->i+1 tension on points[i+1].curve (negative = concave);
          // Rust mseg.rs reads segment i->i+1 curve from points[i].curve (positive = concave).
          const segCurve = i + 1 < count ? -(points[i + 1].curve ?? 0) : 0;
          data[i * 3 + 2] = clamp(segCurve, -1, 1);
        }
        const sustainIdx = Math.max(0, Math.min(count - 1, loopEnd));
        return {
          slot: 0,
          kind: 9,
          meta: new Float32Array([
            sustainIdx,
            Math.max(0, Math.min(count - 1, loopStart)),
            sustainIdx,
          ]),
          data,
        };
      },
      setPoints(next) {
        if (!Array.isArray(next) || next.length < 2) return;
        points = next.map((p) => ({
          x: clamp(Number(p.x), 0, 1),
          y: clamp(Number(p.y), 0, 1),
          curve: clamp(Number(p.curve ?? 0), -1, 1),
        }));
        syncMsegAria(false);
        paint();
      },
      setSnap(next) {
        snap = Boolean(next);
        paint();
      },
      setGrid(divs) {
        gridDivs = Math.max(4, Math.min(32, Math.floor(divs)));
        paint();
      },
      setWaveform(samples) {
        waveform = samples && samples.length ? samples : null;
        paint();
      },
      setPlayhead(phase01) {
        playhead = Number.isFinite(phase01) ? clamp(phase01, 0, 1) : -1;
        paint();
      },
      flipHorizontal() {
        points = points
          .map((p) => ({ x: clamp(1 - p.x, 0, 1), y: p.y, curve: -p.curve }))
          .sort((a, b) => a.x - b.x);
        points[0].x = 0;
        points[points.length - 1].x = 1;
        commitPoint();
      },
      flipVertical() {
        points = points.map((p) => ({ x: p.x, y: clamp(1 - p.y, 0, 1), curve: -p.curve }));
        commitPoint();
      },
      onChange(cb) {
        onChange = typeof cb === 'function' ? cb : () => {};
      },
      destroy() {
        editor.destroy();
        cleanup();
      },
    },
    spec,
  );
}

// ── 3. 3D Stacked-Ribbon Wavetable Frame Viewer & Morph Scrubber ─────────────

function makeDemoWavetable(frameCount = 20, samplesPerFrame = 64) {
  const frames = [];
  for (let f = 0; f < frameCount; f++) {
    const m = f / Math.max(1, frameCount - 1);
    const arr = new Float32Array(samplesPerFrame);
    for (let i = 0; i < samplesPerFrame; i++) {
      const ph = (i / (samplesPerFrame - 1)) * Math.PI * 2;
      const sine = Math.sin(ph);
      const fm = Math.sin(ph + Math.sin(ph * 2) * (1.4 * m) + Math.sin(ph * 3) * (0.8 * m));
      const fold = Math.tanh((sine * (1 + m * 3.2) + 0.35 * Math.sin(ph * 5) * m) * 1.3);
      arr[i] = clamp(sine * (1 - m) + (fm * 0.55 + fold * 0.45) * m, -1, 1);
    }
    frames.push(arr);
  }
  return frames;
}

export function mountWavetableView(element, spec = {}) {
  let frames =
    Array.isArray(spec.frames) && spec.frames.length ? spec.frames : makeDemoWavetable(20, 64);
  let morph = clamp(Number(spec.morph ?? 0.44), 0, 1);
  const title = spec.title ?? 'WAVETABLE · MORPH 3D';
  const paletteKey = typeof spec.palette === 'string' ? spec.palette : 'cyan';
  let dragging = false;
  let onChange = typeof spec.onChange === 'function' ? spec.onChange : () => {};

  if (spec.height) element.style.height = `${spec.height}px`;
  else element.style.height = '188px';
  element.style.touchAction = 'none';
  element.tabIndex = 0;
  element.setAttribute('role', 'slider');
  element.setAttribute('aria-label', `${title} morph position`);

  const { paint, cleanup } = setupCanvas(element, 'mf-wavetable', (canvas) => {
    const { ctx, w, h } = getCtx(canvas, element, 340, 188);
    const theme = resolveTheme(element);
    const r = theme.radii.well;
    const primary = resolvePalettePair(theme, paletteKey).colour;
    const warm = resolvePalettePair(theme, 'amber').colour;

    fillRoundedRect(ctx, 0.5, 0.5, w - 1, h - 1, r, theme.surfaces.well);

    const n = frames.length;
    const activeIndex = Math.round(morph * Math.max(0, n - 1));
    const padX = 16;
    const depthX = Math.min(48, w * 0.14);
    const depthY = Math.min(72, h * 0.42);
    const ribbonW = Math.max(40, w - padX * 2 - depthX);
    const amp = Math.max(12, h * 0.19);
    const baseY = h - 28;

    // Back-to-front painter's order stacked ribbons
    for (let f = n - 1; f >= 0; f--) {
      const z = f / Math.max(1, n - 1); // 0 = front, 1 = back
      const ox = padX + z * depthX;
      const oy = baseY - z * depthY;
      const arr = frames[f];
      const isActive = f === activeIndex;
      const dist = Math.abs(f - activeIndex) / Math.max(1, n - 1);

      // Occluding fill under each ribbon so front frames cleanly mask rear frames
      ctx.beginPath();
      ctx.moveTo(ox, oy + amp * 0.55);
      for (let i = 0; i < arr.length; i++) {
        const x = ox + (i / Math.max(1, arr.length - 1)) * ribbonW;
        const y = oy - arr[i] * amp;
        ctx.lineTo(x, y);
      }
      ctx.lineTo(ox + ribbonW, oy + amp * 0.55);
      ctx.closePath();
      ctx.fillStyle = isActive
        ? withAlpha(primary, theme.mode === 'light' ? 0.25 : 0.22)
        : withAlpha(theme.surfaces.well, 0.86);
      ctx.fill();

      ctx.strokeStyle = isActive
        ? primary
        : withAlpha(
            mixHex(primary, theme.ink.wellMuted ?? theme.ink.dim, clamp(dist * 1.4, 0, 0.85)),
            isActive ? 1 : 0.48 - z * 0.18,
          );
      ctx.lineWidth = isActive ? 2.2 : 1;
      ctx.beginPath();
      for (let i = 0; i < arr.length; i++) {
        const x = ox + (i / Math.max(1, arr.length - 1)) * ribbonW;
        const y = oy - arr[i] * amp;
        if (i === 0) ctx.moveTo(x, y);
        else ctx.lineTo(x, y);
      }
      ctx.stroke();
    }

    // Morph position indicator rail on left
    const railX = 7;
    const railTop = baseY - depthY;
    ctx.strokeStyle = theme.surfaces.border;
    ctx.lineWidth = 2;
    ctx.beginPath();
    ctx.moveTo(railX, railTop);
    ctx.lineTo(railX, baseY);
    ctx.stroke();
    const my = baseY - morph * depthY;
    ctx.fillStyle = warm;
    ctx.beginPath();
    ctx.arc(railX, my, 3.5, 0, Math.PI * 2);
    ctx.fill();

    ctx.font = `600 9.5px ${theme.typography.mono}`;
    ctx.textBaseline = 'top';
    ctx.fillStyle = primary;
    ctx.fillText(title, 6, 4);
    ctx.textAlign = 'right';
    ctx.fillStyle = theme.ink.wellMuted ?? theme.ink.muted;
    ctx.fillText(`FRAME ${activeIndex + 1}/${n} · MORPH ${Math.round(morph * 100)}%`, w - 6, 4);
    ctx.textAlign = 'left';

    strokeRoundedRect(
      ctx,
      0.5,
      0.5,
      w - 1,
      h - 1,
      r,
      dragging ? primary : theme.surfaces.border,
      1,
    );
  });

  const scrub = (e) => {
    const rect = element.getBoundingClientRect();
    morph = clamp(1 - (e.clientY - rect.top - 16) / Math.max(20, rect.height - 32), 0, 1);
    paint();
    onChange(morph);
  };
  let wtPointerId = null;
  element.addEventListener('pointerdown', (e) => {
    if (wtPointerId !== null && wtPointerId !== e.pointerId) return;
    if (e.pointerType === 'mouse' && e.button !== undefined && e.button !== 0) return;
    e.preventDefault();
    dragging = true;
    wtPointerId = e.pointerId;
    try {
      element.setPointerCapture?.(e.pointerId);
    } catch {}
    scrub(e);
  });
  element.addEventListener('pointermove', (e) => {
    if (!dragging || (wtPointerId !== null && e.pointerId !== wtPointerId)) return;
    e.preventDefault();
    scrub(e);
  });
  for (const ev of ['pointerup', 'pointercancel', 'lostpointercapture']) {
    element.addEventListener(ev, (e) => {
      if (wtPointerId !== null && e.pointerId !== wtPointerId) return;
      if (dragging) {
        dragging = false;
        wtPointerId = null;
        paint();
      }
    });
  }

  paint();
  return finishMount(
    {
      element,
      paint,
      getMorph: () => morph,
      setMorph(next, emit = false) {
        morph = clamp(Number(next) || 0, 0, 1);
        paint();
        if (emit) onChange(morph);
      },
      setFrames(next) {
        if (Array.isArray(next) && next.length) {
          frames = next;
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

// ── 4. Granular Grain Cloud & Multi-Slice Sample View ────────────────────────

export function mountGranularView(element, spec = {}) {
  let samples =
    spec.samples ??
    Float32Array.from({ length: 180 }, (_, i) => {
      const t = i / 180;
      const burst =
        Math.exp(-((t - 0.24) ** 2) / 0.015) + 0.85 * Math.exp(-((t - 0.62) ** 2) / 0.025);
      return Math.sin(t * Math.PI * 36) * (0.22 + 0.72 * burst);
    });
  let position = clamp(Number(spec.position ?? 0.42), 0, 1);
  let spray = clamp(Number(spec.spray ?? 0.18), 0.02, 0.5);
  let loopStart = clamp(Number(spec.loopStart ?? 0.14), 0, 0.92);
  let loopEnd = clamp(Number(spec.loopEnd ?? 0.84), loopStart + 0.05, 1);
  let slices = spec.slices ?? [0.14, 0.28, 0.48, 0.64, 0.84];
  let grains = spec.grains ?? [
    { pos: 0.36, amp: 0.9, pan: -0.4 },
    { pos: 0.41, amp: 0.72, pan: 0.15 },
    { pos: 0.46, amp: 0.95, pan: 0.55 },
    { pos: 0.5, amp: 0.55, pan: -0.2 },
    { pos: 0.38, amp: 0.64, pan: 0.75 },
  ];
  const title = spec.title ?? 'GRANULAR CLOUD';
  const paletteKey = typeof spec.palette === 'string' ? spec.palette : 'green';
  let dragTarget = ''; // 'start' | 'end' | 'pos'
  let onChange = typeof spec.onChange === 'function' ? spec.onChange : () => {};

  if (spec.height) element.style.height = `${spec.height}px`;
  else element.style.height = '142px';
  element.style.touchAction = 'none';
  element.tabIndex = 0;

  const pad = 8;

  const { paint, cleanup } = setupCanvas(element, 'mf-granular', (canvas) => {
    const { ctx, w, h } = getCtx(canvas, element, 360, 142);
    const theme = resolveTheme(element);
    const r = theme.radii.well;
    const col = resolvePalettePair(theme, paletteKey).colour;
    const grainCol = resolvePalettePair(theme, 'amber').colour;
    const gw = Math.max(20, w - pad * 2);
    const top = 18;
    const bottom = h - 10;
    const midY = (top + bottom) / 2;
    const amp = (bottom - top) * 0.42;

    fillRoundedRect(ctx, 0.5, 0.5, w - 1, h - 1, r, theme.surfaces.well);

    // Loop region shading
    const lx0 = pad + loopStart * gw;
    const lx1 = pad + loopEnd * gw;
    ctx.fillStyle = withAlpha(col, theme.mode === 'light' ? 0.1 : 0.08);
    ctx.fillRect(lx0, top, Math.max(0, lx1 - lx0), bottom - top);

    // Spray window around active grain position
    const sx0 = pad + clamp(position - spray * 0.5, 0, 1) * gw;
    const sx1 = pad + clamp(position + spray * 0.5, 0, 1) * gw;
    ctx.fillStyle = withAlpha(grainCol, theme.mode === 'light' ? 0.16 : 0.14);
    ctx.fillRect(sx0, top, Math.max(2, sx1 - sx0), bottom - top);

    // Slice markers
    ctx.strokeStyle = withAlpha(theme.ink.wellMuted ?? theme.ink.dim, 0.55);
    ctx.lineWidth = 1;
    ctx.setLineDash([2, 2]);
    for (const sl of slices) {
      const x = Math.round(pad + clamp(sl, 0, 1) * gw) + 0.5;
      ctx.beginPath();
      ctx.moveTo(x, top);
      ctx.lineTo(x, bottom);
      ctx.stroke();
    }
    ctx.setLineDash([]);

    // Waveform envelope
    ctx.strokeStyle = col;
    ctx.lineWidth = 1.4;
    ctx.beginPath();
    for (let i = 0; i < samples.length; i++) {
      const x = pad + (i / Math.max(1, samples.length - 1)) * gw;
      const y = midY - clamp(samples[i], -1, 1) * amp;
      if (i === 0) ctx.moveTo(x, y);
      else ctx.lineTo(x, y);
    }
    ctx.stroke();

    // Active grain playheads (vertical stem + pan-offset luminous dot)
    for (const g of grains) {
      const gx = pad + clamp(g.pos, 0, 1) * gw;
      const gy = midY - clamp(g.pan ?? 0, -1, 1) * amp * 0.72;
      const a = clamp(g.amp ?? 0.8, 0.1, 1);
      ctx.strokeStyle = withAlpha(grainCol, a * 0.7);
      ctx.lineWidth = 1.2;
      ctx.beginPath();
      ctx.moveTo(gx, top + 4);
      ctx.lineTo(gx, bottom - 4);
      ctx.stroke();
      ctx.fillStyle = withAlpha(grainCol, a);
      ctx.beginPath();
      ctx.arc(gx, gy, 2.5 + a * 2.5, 0, Math.PI * 2);
      ctx.fill();
    }

    // Draggable Loop Start & End handles + main Position cursor
    for (const [bx, flag] of [
      [lx0, 'L'],
      [lx1, 'R'],
    ]) {
      ctx.strokeStyle = col;
      ctx.lineWidth = 1.5;
      ctx.beginPath();
      ctx.moveTo(bx, top);
      ctx.lineTo(bx, bottom);
      ctx.stroke();
      fillRoundedRect(ctx, bx - 6, top, 12, 11, 1, col);
      ctx.font = `700 7.5px ${theme.typography.mono}`;
      ctx.fillStyle = theme.ink.accentInk;
      ctx.textAlign = 'center';
      ctx.textBaseline = 'middle';
      ctx.fillText(flag, bx, top + 5.5);
    }
    const posX = pad + position * gw;
    ctx.strokeStyle = theme.ink.wellText ?? theme.ink.text;
    ctx.lineWidth = 1.6;
    ctx.beginPath();
    ctx.moveTo(posX, top);
    ctx.lineTo(posX, bottom);
    ctx.stroke();

    // Header
    ctx.font = `600 9.5px ${theme.typography.mono}`;
    ctx.textAlign = 'left';
    ctx.textBaseline = 'top';
    ctx.fillStyle = col;
    ctx.fillText(title, 6, 4);
    ctx.textAlign = 'right';
    ctx.fillStyle = theme.ink.wellMuted ?? theme.ink.muted;
    ctx.fillText(
      `POS ${Math.round(position * 100)}% · SPRAY ${Math.round(spray * 100)}% · ${grains.length} GRAINS`,
      w - 6,
      4,
    );
    ctx.textAlign = 'left';

    strokeRoundedRect(ctx, 0.5, 0.5, w - 1, h - 1, r, dragTarget ? col : theme.surfaces.border, 1);
  });

  function applyDrag(e) {
    const rect = element.getBoundingClientRect();
    const u = clamp((e.clientX - rect.left - pad) / Math.max(10, rect.width - pad * 2), 0, 1);
    if (dragTarget === 'start') loopStart = clamp(u, 0, loopEnd - 0.05);
    else if (dragTarget === 'end') loopEnd = clamp(u, loopStart + 0.05, 1);
    else position = u;
    paint();
    onChange({ position, spray, loopStart, loopEnd });
  }

  let granPointerId = null;
  element.addEventListener('pointerdown', (e) => {
    if (granPointerId !== null && granPointerId !== e.pointerId) return;
    if (e.pointerType === 'mouse' && e.button !== undefined && e.button !== 0) return;
    e.preventDefault();
    const rect = element.getBoundingClientRect();
    const mx = e.clientX - rect.left;
    const gw = Math.max(10, rect.width - pad * 2);
    const lx0 = pad + loopStart * gw;
    const lx1 = pad + loopEnd * gw;
    const hitR = e.pointerType === 'touch' ? 20 : 10;
    if (Math.abs(mx - lx0) <= hitR) dragTarget = 'start';
    else if (Math.abs(mx - lx1) <= hitR) dragTarget = 'end';
    else dragTarget = 'pos';
    granPointerId = e.pointerId;
    try {
      element.setPointerCapture?.(e.pointerId);
    } catch {}
    applyDrag(e);
  });
  element.addEventListener('pointermove', (e) => {
    if (!dragTarget || (granPointerId !== null && e.pointerId !== granPointerId)) return;
    e.preventDefault();
    applyDrag(e);
  });
  for (const ev of ['pointerup', 'pointercancel', 'lostpointercapture']) {
    element.addEventListener(ev, (e) => {
      if (granPointerId !== null && e.pointerId !== granPointerId) return;
      if (dragTarget) {
        dragTarget = '';
        granPointerId = null;
        paint();
      }
    });
  }

  paint();
  return finishMount(
    {
      element,
      paint,
      getState: () => ({ position, spray, loopStart, loopEnd }),
      setState(patch = {}) {
        if (patch.position !== undefined) position = clamp(Number(patch.position), 0, 1);
        if (patch.spray !== undefined) spray = clamp(Number(patch.spray), 0.02, 0.5);
        if (patch.loopStart !== undefined)
          loopStart = clamp(Number(patch.loopStart), 0, loopEnd - 0.05);
        if (patch.loopEnd !== undefined)
          loopEnd = clamp(Number(patch.loopEnd), loopStart + 0.05, 1);
        paint();
      },
      setGrains(next) {
        if (Array.isArray(next)) {
          grains = next;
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
