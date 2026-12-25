// @ts-self-types="./widgets.d.ts"
// Core Manifold browser UI widgets — ported from manifold/ui/widgets/*.lua
// and driven live by Manifold ThemeTokens + optional skin renderer hooks.
import {
  drawText,
  fillRoundedRect,
  mountCompactSlider,
  strokeRoundedRect,
} from './compact-slider.js';
import { mountDropdown } from './dropdown.js';
import { attachContextMenu } from './context-menu.js';
import { enableTouchSurface } from './touch-drag.js';
import { drawIcon } from './icons.js';
import {
  drawKnobModulation,
  parseModulationInput,
  parseModulationRange,
  resolveLiveModulation,
  resolveModColour,
} from './modulation-visuals.js';
import {
  getControlStyle,
  normalizeKnobRing2,
  resolveControlTypography,
  resolveKnobDiameter,
  resolveWidgetAccentColour,
  resolveWidgetScopeAccent,
  resolveWidgetSurfaceInk,
} from './control-styles.js';
import {
  THEME_PRESETS,
  contrastInk,
  mixHex,
  observeResize,
  onThemeChange,
  resolvePalettePair,
  resolveTheme,
  withAlpha,
  finishMount,
} from './theme.js';

export { mountCompactSlider } from './compact-slider.js';
export { mountDropdown } from './dropdown.js';

export const MANIFOLD_PALETTE = THEME_PRESETS['manifold-slate'].palette;

const clamp = (v, lo, hi) => Math.max(lo, Math.min(hi, v));

/**
 * Shared unit-aware value formatter mirrored 1:1 in Rust `crates/manifold-ui/src/widgets.rs::format_value`.
 */
export function formatControlValue(value, { min = 0, max = 1, discrete = false, unit = '' } = {}) {
  if (!Number.isFinite(value)) return '—';
  const u = String(unit ?? '').trim();
  if (u === 'Hz') {
    if (Math.abs(value) >= 1000) return `${(value / 1000).toFixed(2)} kHz`;
    if (Math.abs(value) >= 100) return `${Math.round(value)} Hz`;
    return `${value.toFixed(1)} Hz`;
  }
  if (u === 's') {
    if (Math.abs(value) < 1) {
      const ms = value * 1000;
      return ms >= 10 ? `${Math.round(ms)} ms` : `${ms.toFixed(1)} ms`;
    }
    return `${value.toFixed(2)} s`;
  }
  if (u === 'BPM') {
    return Math.abs(value - Math.round(value)) < 0.05
      ? `${Math.round(value)} BPM`
      : `${value.toFixed(1)} BPM`;
  }
  if (u === 'ct') {
    return Math.abs(value - Math.round(value)) < 0.05
      ? `${Math.round(value)} ct`
      : `${value.toFixed(1)} ct`;
  }
  if (u === 'm') {
    return Math.abs(value) >= 100 ? `${Math.round(value)} m` : `${value.toFixed(1)} m`;
  }
  if (u === '%' || u === 'dB') {
    const num = discrete ? String(Math.round(value)) : value.toFixed(1);
    return u === '%' ? `${num}%` : `${num} dB`;
  }
  const span = Math.abs(max - min);
  let num;
  if (discrete) num = String(Math.round(value));
  else if (span >= 100 || Math.abs(value) >= 100) num = String(Math.round(value));
  else if (Math.abs(value) > 0 && Math.abs(value) < 0.1) num = value.toFixed(3);
  else num = value.toFixed(2);
  return u ? `${num} ${u}` : num;
}

function setupCanvas(element, className, paintFn) {
  if (className) element.classList?.add?.('mf-widget', className);
  enableTouchSurface(element);
  const canvas = document.createElement('canvas');
  canvas.style.display = 'block';
  canvas.style.width = '100%';
  canvas.style.height = '100%';
  enableTouchSurface(canvas);
  element.replaceChildren(canvas);

  let disposed = false;
  const listeners = [];
  const on = (target, type, fn, options) => {
    target.addEventListener(type, fn, options);
    listeners.push([target, type, fn, options]);
  };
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
      for (const [target, type, fn, options] of listeners) {
        target.removeEventListener(type, fn, options);
      }
      listeners.length = 0;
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

// ── Toggle (ported from toggle.lua — distinct LED / switch / fill modes) ─────

export function mountToggle(element, spec = {}) {
  let value = Boolean(spec.value ?? false);
  let label = spec.label ?? '';
  const onLabel = spec.onLabel ?? label;
  const offLabel = spec.offLabel ?? label;
  const paletteKey = typeof spec.palette === 'string' ? spec.palette : null;
  let onColourOverride = spec.onColour ?? spec.accent ?? null;
  const explicitStyle = spec.toggleStyle ?? null;
  let hovered = false;
  let pressed = false;
  let onChange = typeof spec.onChange === 'function' ? spec.onChange : () => {};

  element.tabIndex = 0;
  element.setAttribute('role', 'switch');
  element.setAttribute('aria-checked', String(value));
  element.setAttribute('aria-label', label || 'Toggle');

  const { paint, on, cleanup } = setupCanvas(element, 'mf-toggle', (canvas) => {
    const { ctx, w, h } = getCtx(canvas, element, 140, 24);
    const theme = resolveTheme(element);
    const surfaceInk = resolveWidgetSurfaceInk(element, theme);
    const accent = resolveWidgetAccentColour(element, theme, {
      palette: paletteKey,
      colour: onColourOverride,
      surfaceInk,
    });
    const text = value ? onLabel || label : offLabel || label;

    if (typeof theme.renderers?.toggle === 'function' && explicitStyle !== 'fill') {
      theme.renderers.toggle(ctx, {
        width: w,
        height: h,
        value,
        label: text,
        accent,
        hovered,
        pressed,
        surfaceInk,
        theme,
      });
      return;
    }

    const r = theme.radii.control;
    const mode = explicitStyle ?? theme.toggleStyle ?? 'led';
    const fontSize = Math.min(11.5, Math.max(9.5, Math.floor(h * 0.46)));

    if (mode === 'fill') {
      const bg = value ? accent : hovered ? surfaceInk.capHover : surfaceInk.cap;
      const border = value ? accent : hovered ? theme.surfaces.borderStrong : surfaceInk.border;
      fillRoundedRect(ctx, 0.5, 0.5, w - 1, h - 1, r, bg);
      strokeRoundedRect(ctx, 0.5, 0.5, w - 1, h - 1, r, border, 1);
      drawText(
        ctx,
        text,
        6,
        0,
        Math.max(0, w - 12),
        h,
        value ? contrastInk(accent, theme) : surfaceInk.text,
        'center',
        fontSize,
      );
      return;
    }

    // Recessed matte control body for 'led' and 'switch' (clearly distinct from action buttons)
    const isWellSurface = surfaceInk.surface === 'well';
    const bg = hovered ? surfaceInk.capHover : value ? surfaceInk.cap : theme.surfaces.well;
    const border = value
      ? mixHex(accent, isWellSurface ? surfaceInk.border : theme.surfaces.borderStrong, 0.35)
      : hovered
        ? isWellSurface
          ? surfaceInk.muted
          : theme.surfaces.borderStrong
        : surfaceInk.border;
    const inactiveText = isWellSurface
      ? surfaceInk.muted
      : (theme.ink.wellMuted ?? surfaceInk.muted);
    const activeText = surfaceInk.text;
    fillRoundedRect(ctx, 0.5, 0.5, w - 1, h - 1, r, bg);
    strokeRoundedRect(ctx, 0.5, 0.5, w - 1, h - 1, r, border, 1);

    if (mode === 'switch') {
      const swW = 20;
      const swH = 11;
      const sx = 6;
      const sy = Math.round((h - swH) / 2);
      fillRoundedRect(
        ctx,
        sx,
        sy,
        swW,
        swH,
        swH / 2,
        value ? accent : isWellSurface ? surfaceInk.border : theme.surfaces.borderStrong,
      );
      const knobR = 3.5;
      const kx = value ? sx + swW - knobR - 2 : sx + knobR + 2;
      ctx.fillStyle = value ? contrastInk(accent, theme) : surfaceInk.text;
      ctx.beginPath();
      ctx.arc(kx, sy + swH / 2, knobR, 0, Math.PI * 2);
      ctx.fill();
      drawText(
        ctx,
        text,
        sx + swW + 6,
        0,
        Math.max(0, w - (sx + swW + 10)),
        h,
        value || hovered ? activeText : inactiveText,
        'left',
        fontSize,
      );
      return;
    }

    // 'led' mode: crisp indicator LED on left + left-aligned label
    const ledX = 11;
    const ledY = h / 2;
    if (value) {
      ctx.fillStyle = withAlpha(accent, 0.28);
      ctx.beginPath();
      ctx.arc(ledX, ledY, 6, 0, Math.PI * 2);
      ctx.fill();
    }
    ctx.fillStyle = value
      ? accent
      : isWellSurface
        ? surfaceInk.border
        : theme.surfaces.borderStrong;
    ctx.beginPath();
    ctx.arc(ledX, ledY, 3.2, 0, Math.PI * 2);
    ctx.fill();

    drawText(
      ctx,
      text,
      21,
      0,
      Math.max(0, w - 27),
      h,
      value || hovered ? activeText : inactiveText,
      'left',
      fontSize,
    );
  });

  function setValue(next, emit = false) {
    const b = Boolean(next);
    if (b === value) return;
    value = b;
    element.setAttribute('aria-checked', String(value));
    paint();
    if (emit) onChange(value);
  }

  const toggleNow = () => setValue(!value, true);
  on(element, 'click', toggleNow);
  on(element, 'pointerdown', () => {
    pressed = true;
    paint();
  });
  for (const ev of ['pointerup', 'pointercancel']) {
    on(element, ev, () => {
      pressed = false;
      paint();
    });
  }
  on(element, 'pointerenter', () => {
    hovered = true;
    paint();
  });
  on(element, 'pointerleave', () => {
    hovered = false;
    pressed = false;
    paint();
  });
  on(element, 'keydown', (e) => {
    if (e.key === ' ' || e.key === 'Enter') {
      e.preventDefault();
      toggleNow();
    }
  });

  paint();
  return finishMount(
    {
      element,
      paint,
      getValue: () => value,
      setValue,
      setLabel(next) {
        label = String(next ?? '');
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

// ── Segmented Control (ported from segmented.lua) ────────────────────────────

function normalizeOptions(options = []) {
  return options.map((opt, idx) =>
    typeof opt === 'string' || typeof opt === 'number'
      ? { label: String(opt), value: idx, disabled: false }
      : {
          label: String(opt.label ?? opt.value ?? idx),
          value: opt.value ?? idx,
          disabled: Boolean(opt.disabled),
        },
  );
}

export function mountSegmented(element, spec = {}) {
  let options = normalizeOptions(spec.options ?? []);
  let selected = 0;
  if (spec.value !== undefined) {
    const idx = options.findIndex((o) => o.value === spec.value);
    if (idx >= 0) selected = idx;
  } else if (spec.selected !== undefined) {
    selected = clamp(Math.floor(Number(spec.selected)), 0, Math.max(0, options.length - 1));
  }
  let hoverIdx = -1;
  const selectedBgOverride = spec.selectedBg ?? null;
  const selectedTextOverride = spec.selectedTextColour ?? null;
  let onChange = typeof spec.onChange === 'function' ? spec.onChange : () => {};

  element.tabIndex = 0;
  element.setAttribute('role', 'radiogroup');
  if (spec.label) element.setAttribute('aria-label', spec.label);

  const { paint, on, cleanup } = setupCanvas(element, 'mf-segmented', (canvas) => {
    const { ctx, w, h } = getCtx(canvas, element, 200, 24);
    const theme = resolveTheme(element);
    const n = Math.max(1, options.length);
    const r = theme.radii.control;
    const segW = w / n;
    const fontSize = Math.min(11, Math.max(9.5, Math.floor(h * 0.45)));

    fillRoundedRect(ctx, 0.5, 0.5, w - 1, h - 1, r, theme.surfaces.well);

    for (let i = 0; i < options.length; i++) {
      const opt = options[i];
      const x = Math.round(i * segW);
      const nextX = Math.round((i + 1) * segW);
      const sw = Math.max(1, nextX - x);
      const isSel = i === selected;
      const isHov = i === hoverIdx && !opt.disabled;

      if (isSel) {
        fillRoundedRect(
          ctx,
          x + 1,
          1,
          Math.max(1, sw - 2),
          Math.max(1, h - 2),
          Math.max(0, r - 0.5),
          selectedBgOverride ?? theme.accent,
        );
      } else if (isHov) {
        fillRoundedRect(
          ctx,
          x + 1,
          1,
          Math.max(1, sw - 2),
          Math.max(1, h - 2),
          Math.max(0, r - 0.5),
          theme.surfaces.controlHover,
        );
      }
      if (i > 0) {
        ctx.fillStyle = theme.surfaces.border;
        ctx.fillRect(x, 3, 1, Math.max(1, h - 6));
      }
      const ink = opt.disabled
        ? theme.ink.dim
        : isSel
          ? (selectedTextOverride ?? theme.ink.accentInk)
          : isHov
            ? theme.ink.text
            : (theme.ink.wellMuted ?? theme.ink.muted);
      drawText(ctx, opt.label, x + 2, 0, Math.max(0, sw - 4), h, ink, 'center', fontSize);
    }
    strokeRoundedRect(ctx, 0.5, 0.5, w - 1, h - 1, r, theme.surfaces.border, 1);
  });

  function selectIndex(idx, emit = false) {
    if (idx < 0 || idx >= options.length || options[idx].disabled) return;
    if (idx === selected) return;
    selected = idx;
    paint();
    if (emit) onChange(options[selected].value, selected);
  }

  function setValue(val, emit = false) {
    const idx = options.findIndex((o) => o.value === val || String(o.value) === String(val));
    if (idx >= 0) selectIndex(idx, emit);
  }

  const indexAt = (e) => {
    const rect = element.getBoundingClientRect();
    const rx = (e.clientX - rect.left) / Math.max(1, rect.width);
    return clamp(Math.floor(rx * options.length), 0, Math.max(0, options.length - 1));
  };

  let choicePointerId = null;
  on(element, 'pointerdown', (e) => {
    if (e.isPrimary === false) return;
    if (e.pointerType === 'mouse' && e.button !== undefined && e.button !== 0) return;
    e.preventDefault();
    element.focus({ preventScroll: true });
    choicePointerId = e.pointerId;
    try {
      element.setPointerCapture?.(e.pointerId);
    } catch {}
    selectIndex(indexAt(e), true);
  });
  on(element, 'pointermove', (e) => {
    if (choicePointerId !== null && e.pointerId === choicePointerId) {
      e.preventDefault();
      selectIndex(indexAt(e), true);
      return;
    }
    const idx = indexAt(e);
    if (idx !== hoverIdx) {
      hoverIdx = idx;
      paint();
    }
  });
  for (const ev of ['pointerup', 'pointercancel', 'lostpointercapture']) {
    on(element, ev, (e) => {
      if (choicePointerId !== null && e.pointerId !== choicePointerId) return;
      choicePointerId = null;
    });
  }
  on(element, 'pointerleave', () => {
    hoverIdx = -1;
    paint();
  });
  on(element, 'keydown', (e) => {
    if (e.key === 'ArrowRight' || e.key === 'ArrowDown') {
      e.preventDefault();
      for (let step = 1; step <= options.length; step++) {
        const next = (selected + step) % options.length;
        if (!options[next].disabled) {
          selectIndex(next, true);
          break;
        }
      }
    } else if (e.key === 'ArrowLeft' || e.key === 'ArrowUp') {
      e.preventDefault();
      for (let step = 1; step <= options.length; step++) {
        const prev = (selected - step + options.length) % options.length;
        if (!options[prev].disabled) {
          selectIndex(prev, true);
          break;
        }
      }
    }
  });

  paint();
  return finishMount(
    {
      element,
      paint,
      getValue: () => options[selected]?.value,
      getSelected: () => selected,
      setValue,
      setSelected: selectIndex,
      setOptions(next) {
        options = normalizeOptions(next);
        selected = clamp(selected, 0, Math.max(0, options.length - 1));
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

// ── Radio Group (ported from radio.lua — radio dots + labels) ────────────────

export function mountRadio(element, spec = {}) {
  let options = normalizeOptions(spec.options ?? []);
  let selected = 0;
  if (spec.value !== undefined) {
    const idx = options.findIndex((o) => o.value === spec.value);
    if (idx >= 0) selected = idx;
  } else if (spec.selected !== undefined) {
    selected = clamp(Math.floor(Number(spec.selected)), 0, Math.max(0, options.length - 1));
  }
  let hoverIdx = -1;
  let onChange = typeof spec.onChange === 'function' ? spec.onChange : () => {};

  element.tabIndex = 0;
  element.setAttribute('role', 'radiogroup');
  if (spec.label) element.setAttribute('aria-label', spec.label);

  const { paint, on, cleanup } = setupCanvas(element, 'mf-radio', (canvas) => {
    const { ctx, w, h } = getCtx(canvas, element, 200, 24);
    const theme = resolveTheme(element);
    const n = Math.max(1, options.length);
    const r = theme.radii.control;
    const segW = w / n;
    const fontSize = Math.min(11, Math.max(9.5, Math.floor(h * 0.45)));

    for (let i = 0; i < options.length; i++) {
      const opt = options[i];
      const x = Math.round(i * segW);
      const sw = Math.max(1, Math.round((i + 1) * segW) - x - (i < n - 1 ? 4 : 0));
      const isSel = i === selected;
      const isHov = i === hoverIdx && !opt.disabled;

      fillRoundedRect(
        ctx,
        x + 0.5,
        0.5,
        sw - 1,
        h - 1,
        r,
        isHov ? theme.surfaces.controlHover : isSel ? theme.surfaces.control : theme.surfaces.well,
      );
      strokeRoundedRect(
        ctx,
        x + 0.5,
        0.5,
        sw - 1,
        h - 1,
        r,
        isSel ? theme.accent : theme.surfaces.border,
        1,
      );

      // Radio outer ring + inner filled dot
      const cx = x + 11;
      const cy = h / 2;
      ctx.strokeStyle = isSel ? theme.accent : theme.surfaces.borderStrong;
      ctx.lineWidth = 1.25;
      ctx.beginPath();
      ctx.arc(cx, cy, 4.5, 0, Math.PI * 2);
      ctx.stroke();
      if (isSel) {
        ctx.fillStyle = theme.accent;
        ctx.beginPath();
        ctx.arc(cx, cy, 2.3, 0, Math.PI * 2);
        ctx.fill();
      }
      drawText(
        ctx,
        opt.label,
        x + 20,
        0,
        Math.max(0, sw - 24),
        h,
        opt.disabled
          ? theme.ink.dim
          : isSel || isHov
            ? theme.ink.text
            : (theme.ink.wellMuted ?? theme.ink.muted),
        'left',
        fontSize,
      );
    }
  });

  function selectIndex(idx, emit = false) {
    if (idx < 0 || idx >= options.length || options[idx].disabled || idx === selected) return;
    selected = idx;
    paint();
    if (emit) onChange(options[selected].value, selected);
  }

  const indexAt = (e) => {
    const rect = element.getBoundingClientRect();
    const rx = (e.clientX - rect.left) / Math.max(1, rect.width);
    return clamp(Math.floor(rx * options.length), 0, Math.max(0, options.length - 1));
  };

  let choicePointerId = null;
  on(element, 'pointerdown', (e) => {
    if (e.isPrimary === false) return;
    if (e.pointerType === 'mouse' && e.button !== undefined && e.button !== 0) return;
    e.preventDefault();
    element.focus({ preventScroll: true });
    choicePointerId = e.pointerId;
    try {
      element.setPointerCapture?.(e.pointerId);
    } catch {}
    selectIndex(indexAt(e), true);
  });
  on(element, 'pointermove', (e) => {
    if (choicePointerId !== null && e.pointerId === choicePointerId) {
      e.preventDefault();
      selectIndex(indexAt(e), true);
      return;
    }
    const idx = indexAt(e);
    if (idx !== hoverIdx) {
      hoverIdx = idx;
      paint();
    }
  });
  for (const ev of ['pointerup', 'pointercancel', 'lostpointercapture']) {
    on(element, ev, (e) => {
      if (choicePointerId !== null && e.pointerId !== choicePointerId) return;
      choicePointerId = null;
    });
  }
  on(element, 'pointerleave', () => {
    hoverIdx = -1;
    paint();
  });
  on(element, 'keydown', (e) => {
    if (e.key === 'ArrowRight' || e.key === 'ArrowDown') {
      e.preventDefault();
      selectIndex((selected + 1) % options.length, true);
    } else if (e.key === 'ArrowLeft' || e.key === 'ArrowUp') {
      e.preventDefault();
      selectIndex((selected - 1 + options.length) % options.length, true);
    }
  });

  paint();
  return finishMount(
    {
      element,
      paint,
      getValue: () => options[selected]?.value,
      getSelected: () => selected,
      setValue(val, emit = false) {
        const idx = options.findIndex((o) => o.value === val || String(o.value) === String(val));
        if (idx >= 0) selectIndex(idx, emit);
      },
      setSelected: selectIndex,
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

// ── NumberBox (ported from numberbox.lua — flanking −/+, vertical drag) ──────

export function mountNumberBox(element, spec = {}) {
  const min = spec.min ?? 0;
  const max = spec.max ?? 100;
  const step = spec.step ?? 1;
  const defaultValue = spec.value ?? min;
  const unit = spec.unit ?? '';
  const format = typeof spec.format === 'function' ? spec.format : null;
  let value = clamp(Number(defaultValue), min, max);
  let label = spec.label ?? '';
  let hoveredPart = '';
  let dragging = false;
  let dragStartY = 0;
  let dragStartVal = value;
  let onChange = typeof spec.onChange === 'function' ? spec.onChange : () => {};

  element.tabIndex = 0;
  element.setAttribute('role', 'spinbutton');
  element.setAttribute('aria-valuemin', String(min));
  element.setAttribute('aria-valuemax', String(max));
  element.setAttribute('aria-valuenow', String(value));
  element.setAttribute('aria-label', label || 'Number');
  element.style.touchAction = 'none';

  const fmtVal = () => {
    if (format) return format(value);
    const num = step >= 1 ? String(Math.round(value)) : value.toFixed(step < 0.1 ? 2 : 1);
    return unit ? `${num} ${unit}` : num;
  };

  const { paint, on, cleanup } = setupCanvas(element, 'mf-numberbox', (canvas) => {
    const { ctx, w, h } = getCtx(canvas, element, 128, 24);
    const theme = resolveTheme(element);
    const r = theme.radii.control;
    const btnW = Math.min(22, Math.max(16, Math.round(h * 0.85)));

    fillRoundedRect(ctx, 0.5, 0.5, w - 1, h - 1, r, theme.surfaces.well);

    // Flanking − and + cells
    fillRoundedRect(
      ctx,
      1,
      1,
      btnW - 1,
      h - 2,
      r,
      hoveredPart === 'minus' ? theme.surfaces.controlHover : theme.surfaces.control,
    );
    fillRoundedRect(
      ctx,
      w - btnW,
      1,
      btnW - 1,
      h - 2,
      r,
      hoveredPart === 'plus' ? theme.surfaces.controlHover : theme.surfaces.control,
    );
    ctx.fillStyle = theme.surfaces.border;
    ctx.fillRect(btnW, 1, 1, h - 2);
    ctx.fillRect(w - btnW - 1, 1, 1, h - 2);

    drawText(ctx, '−', 1, 0, btnW - 1, h, theme.ink.muted, 'center', 12);
    drawText(ctx, '+', w - btnW, 0, btnW - 1, h, theme.ink.muted, 'center', 12);

    const wellText = theme.ink.wellText ?? theme.ink.text;
    const wellMuted = theme.ink.wellMuted ?? theme.ink.muted;
    const centerX = btnW + 2;
    const centerW = Math.max(10, w - btnW * 2 - 4);
    if (label && centerW >= 62) {
      drawText(ctx, label, centerX + 2, 0, Math.floor(centerW * 0.48), h, wellMuted, 'left', 10);
      drawText(
        ctx,
        fmtVal(),
        centerX + Math.floor(centerW * 0.46),
        0,
        Math.ceil(centerW * 0.54) - 2,
        h,
        dragging ? theme.accent : wellText,
        'right',
        11,
      );
    } else if (label) {
      drawText(ctx, label, centerX, 1, centerW, Math.floor(h * 0.42), wellMuted, 'center', 8.5);
      drawText(
        ctx,
        fmtVal(),
        centerX,
        Math.floor(h * 0.36),
        centerW,
        Math.ceil(h * 0.62),
        dragging ? theme.accent : wellText,
        'center',
        10.5,
      );
    } else {
      drawText(
        ctx,
        fmtVal(),
        centerX,
        0,
        centerW,
        h,
        dragging ? theme.accent : wellText,
        'center',
        11,
      );
    }

    strokeRoundedRect(
      ctx,
      0.5,
      0.5,
      w - 1,
      h - 1,
      r,
      dragging ? theme.accent : hoveredPart ? theme.surfaces.borderStrong : theme.surfaces.border,
      1,
    );
  });

  function setValue(next, emit = false) {
    const n = Number(next);
    if (!Number.isFinite(n)) return;
    const snapped = step > 0 ? Math.round((n - min) / step) * step + min : n;
    const clamped = clamp(Number(snapped.toFixed(6)), min, max);
    if (clamped === value) return;
    value = clamped;
    element.setAttribute('aria-valuenow', String(value));
    element.setAttribute('aria-valuetext', fmtVal());
    paint();
    if (emit) onChange(value);
  }

  const partAt = (e) => {
    const rect = element.getBoundingClientRect();
    const x = e.clientX - rect.left;
    const w = Math.max(1, rect.width);
    const btnW = Math.min(22, Math.max(16, Math.round(rect.height * 0.85)));
    if (x <= btnW) return 'minus';
    if (x >= w - btnW) return 'plus';
    return 'center';
  };

  let nbPointerId = null;
  on(element, 'pointerdown', (e) => {
    if (e.isPrimary === false) return;
    if (e.pointerType === 'mouse' && e.button !== undefined && e.button !== 0) return;
    e.preventDefault();
    element.focus({ preventScroll: true });
    const part = partAt(e);
    const mult = e.shiftKey ? 10 : 1;
    if (part === 'minus') {
      setValue(value - step * mult, true);
      return;
    }
    if (part === 'plus') {
      setValue(value + step * mult, true);
      return;
    }
    dragging = true;
    nbPointerId = e.pointerId;
    dragStartY = e.clientY;
    dragStartVal = value;
    try {
      element.setPointerCapture?.(e.pointerId);
    } catch {}
    paint();
  });
  on(element, 'pointermove', (e) => {
    if (dragging) {
      if (nbPointerId !== null && e.pointerId !== nbPointerId) return;
      e.preventDefault();
      const dy = dragStartY - e.clientY;
      const scale = e.shiftKey ? 0.25 : 1;
      const deltaSteps = Math.round((dy / 4) * scale);
      setValue(dragStartVal + deltaSteps * step, true);
      return;
    }
    const next = partAt(e);
    if (next !== hoveredPart) {
      hoveredPart = next;
      paint();
    }
  });
  for (const ev of ['pointerup', 'pointercancel', 'lostpointercapture']) {
    on(element, ev, (e) => {
      if (nbPointerId !== null && e.pointerId !== nbPointerId) return;
      if (dragging) {
        dragging = false;
        nbPointerId = null;
        paint();
      }
    });
  }
  on(element, 'pointerleave', () => {
    if (!dragging) {
      hoveredPart = '';
      paint();
    }
  });
  on(element, 'dblclick', () => setValue(defaultValue, true));
  on(element, 'wheel', (e) => {
    e.preventDefault();
    setValue(value + (e.deltaY < 0 ? step : -step) * (e.shiftKey ? 10 : 1), true);
  });
  on(element, 'keydown', (e) => {
    const mult = e.shiftKey ? 10 : 1;
    if (e.key === 'ArrowUp' || e.key === 'ArrowRight') {
      e.preventDefault();
      setValue(value + step * mult, true);
    } else if (e.key === 'ArrowDown' || e.key === 'ArrowLeft') {
      e.preventDefault();
      setValue(value - step * mult, true);
    } else if (e.key === 'Home') {
      e.preventDefault();
      setValue(min, true);
    } else if (e.key === 'End') {
      e.preventDefault();
      setValue(max, true);
    }
  });

  paint();
  return finishMount(
    {
      element,
      paint,
      getValue: () => value,
      setValue,
      setLabel(next) {
        label = String(next ?? '');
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

// ── Button (ported from button.lua — tactile action button) ──────────────────

export function mountButton(element, spec = {}) {
  let label = spec.label ?? (spec.icon ? '' : 'Button');
  let icon = spec.icon ?? null;
  const variant = spec.variant ?? 'default';
  let bgOverride = spec.bg ?? null;
  let hovered = false;
  let pressed = false;
  let onClick = typeof spec.onClick === 'function' ? spec.onClick : () => {};

  element.tabIndex = 0;
  element.setAttribute('role', 'button');
  element.setAttribute('aria-label', spec.ariaLabel ?? (label || icon || 'Button'));

  const syncButtonWidth = () => {
    if (typeof spec.width === 'number' && Number.isFinite(spec.width) && spec.width > 0) {
      element.style.width = `${Math.round(spec.width)}px`;
      element.style.flexShrink = '0';
    } else if (typeof spec.width === 'string' && spec.width.trim()) {
      element.style.width = spec.width;
      element.style.flexShrink = '0';
    } else if (spec.fitContent) {
      const pad = icon && label ? 36 : icon ? 28 : 22;
      const estimated = Math.max(32, Math.ceil(String(label).length * 7.2 + pad));
      element.style.width = `${estimated}px`;
      element.style.flexShrink = '0';
    }
  };
  syncButtonWidth();

  const { paint, on, cleanup } = setupCanvas(element, 'mf-button', (canvas) => {
    const { ctx, w, h } = getCtx(canvas, element, 96, 24);
    const theme = resolveTheme(element);
    const accent = bgOverride ?? (variant === 'danger' ? theme.status.err : theme.accent);

    if (typeof theme.renderers?.button === 'function') {
      theme.renderers.button(ctx, {
        width: w,
        height: h,
        label,
        accent,
        variant,
        hovered,
        pressed,
        theme,
      });
      return;
    }

    const r = theme.radii.control;
    const isAccent = variant === 'accent' || variant === 'primary' || variant === 'danger';
    let bg;
    if (bgOverride) {
      bg = pressed
        ? mixHex(bgOverride, '#000000', 0.2)
        : hovered
          ? mixHex(bgOverride, '#ffffff', 0.1)
          : bgOverride;
    } else if (isAccent) {
      bg = pressed
        ? mixHex(accent, '#000000', 0.18)
        : hovered
          ? mixHex(accent, '#ffffff', 0.12)
          : accent;
    } else {
      bg = pressed
        ? theme.surfaces.controlActive
        : hovered
          ? theme.surfaces.controlHover
          : theme.surfaces.control;
    }
    const border =
      isAccent || bgOverride ? bg : hovered ? theme.surfaces.borderStrong : theme.surfaces.border;
    const ink = isAccent || bgOverride ? theme.ink.accentInk : theme.ink.text;

    fillRoundedRect(ctx, 0.5, 0.5, w - 1, h - 1, r, bg);
    strokeRoundedRect(ctx, 0.5, 0.5, w - 1, h - 1, r, border, 1);
    const fontSize = Math.min(11.5, Math.max(9.5, Math.floor(h * 0.46)));
    const yOff = pressed ? 0.5 : 0;
    if (icon) {
      const iconSize = Math.min(15, Math.max(11, Math.floor(h * 0.56)));
      if (label) {
        const gap = 5;
        ctx.font = `600 ${fontSize}px ${theme.typography.ui}`;
        const textW = Math.min(Math.max(0, w - iconSize - gap - 12), ctx.measureText(label).width);
        const startX = Math.max(6, Math.round((w - (iconSize + gap + textW)) / 2));
        drawIcon(ctx, icon, startX, Math.round((h - iconSize) / 2) + yOff, iconSize, ink);
        drawText(
          ctx,
          label,
          startX + iconSize + gap,
          yOff,
          Math.max(0, w - startX - iconSize - gap - 4),
          h,
          ink,
          'left',
          fontSize,
        );
      } else {
        drawIcon(
          ctx,
          icon,
          Math.round((w - iconSize) / 2),
          Math.round((h - iconSize) / 2) + yOff,
          iconSize,
          ink,
        );
      }
    } else {
      drawText(ctx, label, 6, yOff, Math.max(0, w - 12), h, ink, 'center', fontSize);
    }
  });

  on(element, 'click', () => onClick());
  on(element, 'pointerdown', () => {
    pressed = true;
    paint();
  });
  for (const ev of ['pointerup', 'pointercancel', 'pointerleave']) {
    on(element, ev, () => {
      if (ev === 'pointerleave') hovered = false;
      pressed = false;
      paint();
    });
  }
  on(element, 'pointerenter', () => {
    hovered = true;
    paint();
  });
  on(element, 'keydown', (e) => {
    if (e.key === ' ' || e.key === 'Enter') {
      e.preventDefault();
      onClick();
    }
  });

  paint();
  return finishMount(
    {
      element,
      paint,
      setLabel(next) {
        label = String(next ?? '');
        element.setAttribute('aria-label', label || icon || 'Button');
        paint();
      },
      setIcon(next) {
        icon = next ?? null;
        if (!label && icon) element.setAttribute('aria-label', icon);
        paint();
      },
      setBg(next) {
        bgOverride = next ?? null;
        paint();
      },
      onClick(cb) {
        onClick = typeof cb === 'function' ? cb : () => {};
      },
      destroy() {
        cleanup();
      },
    },
    spec,
  );
}

// ── Knob (270° rotary pot or 360° continuous rotary encoder) ─────────────────

export function mountKnob(element, spec = {}) {
  const min = spec.min ?? 0;
  const max = spec.max ?? 1;
  const step = spec.step ?? 0;
  const defaultValue = spec.value ?? min;
  const unit = spec.unit ?? '';
  const format = typeof spec.format === 'function' ? spec.format : null;
  const paletteKey = typeof spec.palette === 'string' ? spec.palette : null;
  const colourOverride = spec.colour ?? spec.color ?? null;
  let variant =
    typeof spec.variant === 'string' && spec.variant.trim() ? spec.variant.trim() : null;
  let mode = spec.mode === 'encoder' ? 'encoder' : 'pot';
  const wrap = Boolean(spec.wrap ?? false);
  const turns =
    typeof spec.turns === 'number' && Number.isFinite(spec.turns) && spec.turns >= 0.25
      ? spec.turns
      : 1;
  const detents =
    typeof spec.detents === 'number' && Number.isFinite(spec.detents) && spec.detents > 0
      ? Math.round(spec.detents)
      : step > 0 && max > min && Math.round((max - min) / step) <= 48
        ? Math.max(4, Math.round((max - min) / step))
        : 0;
  const onDelta = typeof spec.onDelta === 'function' ? spec.onDelta : null;
  const sizeSpec = spec.size ?? null;
  const diameter = resolveKnobDiameter(sizeSpec);
  const labelPosition =
    spec.labelPosition === 'above' ||
    spec.labelPosition === 'left' ||
    spec.labelPosition === 'none' ||
    spec.labelPosition === 'below'
      ? spec.labelPosition
      : 'below';
  const explicitValuePos =
    spec.valuePosition === 'below' ||
    spec.valuePosition === 'inside' ||
    spec.valuePosition === 'pill' ||
    spec.valuePosition === 'none'
      ? spec.valuePosition
      : null;
  const labelCase = spec.labelCase === 'upper' ? 'upper' : 'none';
  const disabledStyle =
    spec.disabledStyle === 'muted' || spec.disabledStyle === 'outline' ? spec.disabledStyle : 'dim';
  let disabled = Boolean(spec.disabled ?? false);
  let ring2Raw = spec.ring2 ?? null;
  let value = clamp(Number(defaultValue), min, max);
  let label = spec.label ?? '';
  const defaultModColour = spec.modColour ?? spec.modColor ?? null;
  let modState = parseModulationInput(spec.modDepth ?? 0, defaultModColour, defaultModColour);
  let modRange = Array.isArray(spec.modRange)
    ? parseModulationRange(
        spec.modRange[0],
        spec.modRange[1],
        spec.modRangeColour ?? spec.modRangeColor ?? null,
      )
    : null;
  let hovered = false;
  let dragging = false;
  let dragStartY = 0;
  let dragStartNorm = 0;
  let onChange = typeof spec.onChange === 'function' ? spec.onChange : () => {};
  const onGestureStart = typeof spec.onGestureStart === 'function' ? spec.onGestureStart : null;
  const onGestureEnd = typeof spec.onGestureEnd === 'function' ? spec.onGestureEnd : null;

  const syncDisabledAria = () => {
    element.tabIndex = disabled ? -1 : 0;
    if (disabled) element.setAttribute('aria-disabled', 'true');
    else element.removeAttribute?.('aria-disabled');
  };

  element.setAttribute('role', 'slider');
  element.setAttribute('aria-valuemin', String(min));
  element.setAttribute('aria-valuemax', String(max));
  element.setAttribute('aria-valuenow', String(value));
  element.setAttribute('aria-label', label || 'Knob');
  element.style.touchAction = 'none';
  const syncModeAttr = () => {
    if (mode === 'encoder') {
      if (element.dataset) element.dataset.mfKnobMode = 'encoder';
      else element.setAttribute?.('data-mf-knob-mode', 'encoder');
    } else if (element.dataset) {
      delete element.dataset.mfKnobMode;
    } else {
      element.removeAttribute?.('data-mf-knob-mode');
    }
  };
  syncDisabledAria();
  syncModeAttr();

  const scale = spec.scale ?? 'linear';
  const logarithmic = scale === 'log' && min > 0 && max > min;
  const toNorm = (v) =>
    logarithmic
      ? clamp(Math.log(Math.max(v, min) / min) / Math.log(max / min), 0, 1)
      : clamp((v - min) / Math.max(1e-6, max - min), 0, 1);
  const fromNorm = (t) => {
    const k = clamp(t, 0, 1);
    return logarithmic ? min * Math.pow(max / min, k) : min + k * (max - min);
  };
  const wrapNorm = (t) => {
    const m = t % 1;
    return m < 0 ? m + 1 : m;
  };
  const fmtVal = () => {
    if (format) return format(value);
    return formatControlValue(value, { min, max, discrete: step >= 1, unit });
  };
  element.setAttribute('aria-valuetext', fmtVal());

  const getAngles = () =>
    mode === 'encoder'
      ? { startAngle: -Math.PI * 0.5, sweepAngle: Math.PI * 2 }
      : { startAngle: Math.PI * 0.75, sweepAngle: Math.PI * 1.5 };

  const resolveValuePos = (activeVariant) => {
    if (explicitValuePos) return explicitValuePos;
    if (activeVariant === 'arc-pill') return 'pill';
    if (activeVariant === 'mini-arc') return 'none';
    return 'below';
  };

  const { paint, on, cleanup } = setupCanvas(element, 'mf-knob', (canvas) => {
    const activeVariant = variant ?? 'default';
    const valuePosition = resolveValuePos(activeVariant);
    const fallbackW = diameter ? Math.max(diameter + 16, 40) : 66;
    const fallbackH = diameter
      ? diameter + (valuePosition === 'none' ? 12 : 26) + (labelPosition === 'none' ? 0 : 14)
      : 76;
    const { ctx, w, h } = getCtx(canvas, element, fallbackW, fallbackH);
    const theme = resolveTheme(element);
    const surfaceInk = resolveWidgetSurfaceInk(element, theme);
    const scopeAccent = resolveWidgetScopeAccent(element, theme);
    const colour = resolveWidgetAccentColour(element, theme, {
      palette: paletteKey,
      colour: colourOverride,
      surfaceInk,
    });
    const norm = toNorm(value);
    const displayLabel = labelCase === 'upper' ? label.toUpperCase() : label;
    const modLive = resolveLiveModulation(modState, norm);
    const normalizedRing2 = normalizeKnobRing2(
      ring2Raw,
      theme.status?.warn ?? theme.accentAlt ?? colour,
    );
    const typography = resolveControlTypography(element, theme, {
      labelPx: diameter && diameter <= 32 ? 8.5 : 9.5,
      valuePx: diameter && diameter <= 32 ? 8.5 : 9.5,
    });

    const { startAngle, sweepAngle } = getAngles();
    const pointerAngle =
      mode === 'encoder' ? startAngle + norm * turns * Math.PI * 2 : startAngle + norm * sweepAngle;

    if (!variant && mode !== 'encoder' && typeof theme.renderers?.knob === 'function') {
      theme.renderers.knob(ctx, {
        width: w,
        height: h,
        unit: norm,
        value,
        min,
        max,
        colour,
        label: displayLabel,
        valueText: fmtVal(),
        hovered,
        dragging,
        disabled,
        mode,
        wrap,
        detents,
        turns,
        pointerAngle,
        startAngle,
        sweepAngle,
        modDepth: modLive.active ? modLive.deltaL : 0,
        modColour: resolveModColour(element, theme, modState.colour, '--mf-mod'),
        modRange,
        modLive,
        ring2: normalizedRing2,
        surfaceInk,
        scopeAccent,
        typography,
        theme,
      });
      if (modRange || modLive.active) {
        const cx = w / 2;
        const cy = Math.min(w, h - 20) * 0.48 + 3;
        const r = Math.max(12, Math.min(w * 0.34, (h - 24) * 0.42)) + 7.5;
        drawKnobModulation(ctx, {
          element,
          theme,
          cx,
          cy,
          radius: r,
          startAngle,
          sweepAngle,
          norm,
          modRange,
          modState,
        });
      }
      return;
    }

    const drawStyle = getControlStyle('knob', activeVariant) ?? getControlStyle('knob', 'default');
    if (drawStyle) {
      drawStyle(ctx, {
        width: w,
        height: h,
        unit: norm,
        value,
        min,
        max,
        colour,
        color: colour,
        accent: colour,
        label: displayLabel,
        rawLabel: label,
        valueText: fmtVal(),
        hovered,
        dragging,
        disabled,
        disabledStyle,
        variant: activeVariant,
        mode,
        wrap,
        detents,
        turns,
        pointerAngle,
        size: sizeSpec,
        diameter,
        labelPosition,
        valuePosition,
        labelCase,
        startAngle,
        sweepAngle,
        ring2: normalizedRing2,
        modRange,
        modState,
        modLive,
        surfaceInk,
        scopeAccent,
        typography,
        theme,
        element,
      });
    }
  });

  function setValue(next, emit = false, deltaOverride = null) {
    const n = Number(next);
    if (!Number.isFinite(n)) return;
    let resolved = n;
    if (mode === 'encoder' && wrap && max > min) {
      const span = max - min;
      const offset = (((resolved - min) % span) + span) % span;
      resolved = min + offset;
    }
    const snapped = step > 0 ? Math.round((resolved - min) / step) * step + min : resolved;
    const clamped =
      mode === 'encoder' && wrap && max > min
        ? snapped >= max
          ? min
          : clamp(snapped, min, max)
        : clamp(snapped, min, max);
    if (clamped === value && deltaOverride === null) return;
    const prev = value;
    value = clamped;
    element.setAttribute('aria-valuenow', String(value));
    element.setAttribute('aria-valuetext', fmtVal());
    paint();
    if (emit) {
      const delta = deltaOverride !== null ? deltaOverride : value - prev;
      if (delta !== 0) onDelta?.(delta, value);
      if (value !== prev) onChange(value);
    }
  }

  let knobPointerId = null;
  on(element, 'pointerdown', (e) => {
    if (disabled) return;
    if (e.isPrimary === false) return;
    if (e.pointerType === 'mouse' && e.button !== undefined && e.button !== 0) return;
    e.preventDefault();
    element.focus({ preventScroll: true });
    dragging = true;
    knobPointerId = e.pointerId;
    dragStartY = e.clientY;
    dragStartNorm = toNorm(value);
    try {
      element.setPointerCapture?.(e.pointerId);
    } catch {}
    onGestureStart?.(value);
    paint();
  });
  on(element, 'pointermove', (e) => {
    if (disabled || !dragging || (knobPointerId !== null && e.pointerId !== knobPointerId)) return;
    e.preventDefault();
    const dy = dragStartY - e.clientY;
    const baseSens = mode === 'encoder' ? 140 * Math.max(1, turns) : 140;
    const sens = e.shiftKey ? baseSens * 3.5 : baseSens;
    const rawNorm = dragStartNorm + dy / sens;
    const nextNorm = mode === 'encoder' && wrap ? wrapNorm(rawNorm) : clamp(rawNorm, 0, 1);
    setValue(fromNorm(nextNorm), true);
  });
  for (const ev of ['pointerup', 'pointercancel', 'lostpointercapture']) {
    on(element, ev, (e) => {
      if (knobPointerId !== null && e.pointerId !== knobPointerId) return;
      if (dragging) {
        dragging = false;
        knobPointerId = null;
        onGestureEnd?.(value);
        paint();
      }
    });
  }
  on(element, 'pointerenter', () => {
    hovered = true;
    paint();
  });
  on(element, 'pointerleave', () => {
    hovered = false;
    paint();
  });
  on(element, 'dblclick', () => {
    if (disabled) return;
    setValue(defaultValue, true);
  });
  on(element, 'keydown', (e) => {
    if (disabled) return;
    const dir =
      e.key === 'ArrowUp' || e.key === 'ArrowRight'
        ? 1
        : e.key === 'ArrowDown' || e.key === 'ArrowLeft'
          ? -1
          : 0;
    if (dir !== 0) {
      e.preventDefault();
      if (logarithmic) {
        const normStep = e.altKey ? 0.002 : e.shiftKey ? 0.1 : 0.01;
        const rawNext = toNorm(value) + dir * normStep;
        setValue(fromNorm(mode === 'encoder' && wrap ? wrapNorm(rawNext) : rawNext), true);
      } else {
        const inc = (step || (max - min) / 50) * (e.altKey ? 0.2 : e.shiftKey ? 0.2 : 1);
        setValue(value + dir * inc, true, dir * inc);
      }
    } else if (e.key === 'PageUp') {
      e.preventDefault();
      setValue(fromNorm(toNorm(value) + 0.1), true);
    } else if (e.key === 'PageDown') {
      e.preventDefault();
      setValue(fromNorm(toNorm(value) - 0.1), true);
    } else if (e.key === 'Home') {
      e.preventDefault();
      setValue(min, true);
    } else if (e.key === 'End') {
      e.preventDefault();
      setValue(max, true);
    } else if (e.key === 'Backspace' || e.key === 'Delete') {
      e.preventDefault();
      setValue(defaultValue, true);
    }
  });

  paint();
  let detachCtx = null;
  const handle = finishMount(
    {
      element,
      paint,
      getValue: () => value,
      setValue,
      setLabel(next) {
        label = String(next ?? '');
        element.setAttribute('aria-label', label || 'Knob');
        paint();
      },
      setRing2(next) {
        ring2Raw = next ?? null;
        paint();
      },
      setDisabled(next) {
        disabled = Boolean(next);
        if (disabled) {
          dragging = false;
          knobPointerId = null;
        }
        syncDisabledAria();
        paint();
      },
      setVariant(next) {
        variant = typeof next === 'string' && next.trim() ? next.trim() : null;
        paint();
      },
      setMode(next) {
        mode = next === 'encoder' ? 'encoder' : 'pot';
        syncModeAttr();
        paint();
      },
      setModulation(depth, colour) {
        modState = parseModulationInput(depth, colour, defaultModColour);
        paint();
      },
      setModulationRange(minNorm, maxNorm, colour) {
        modRange = parseModulationRange(minNorm, maxNorm, colour);
        paint();
      },
      onChange(cb) {
        onChange = typeof cb === 'function' ? cb : () => {};
      },
      destroy() {
        detachCtx?.();
        detachCtx = null;
        cleanup();
      },
    },
    spec,
  );
  if (spec.contextMenu !== undefined) {
    detachCtx = attachContextMenu(element, (ev) =>
      typeof spec.contextMenu === 'function' ? spec.contextMenu(ev, handle) : spec.contextMenu,
    );
  } else if (typeof spec.onContextMenu === 'function') {
    detachCtx = attachContextMenu(element, (ev) => spec.onContextMenu(ev, handle));
  }
  return handle;
}

// ── Donut (ported from donut.lua — circular looper ring + playhead) ──────────

export function mountDonut(element, spec = {}) {
  let playhead = clamp(Number(spec.playhead ?? 0.28), 0, 1);
  let peaks = Array.isArray(spec.peaks) ? spec.peaks : null;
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
    const colour = paletteKey
      ? resolvePalettePair(theme, paletteKey).colour
      : (colourOverride ?? theme.accent);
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
    ctx.strokeStyle = theme.surfaces.border;
    ctx.lineWidth = 1;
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
    ctx.fillStyle = theme.surfaces.panel;
    ctx.beginPath();
    ctx.arc(cx, cy, innerR - 1, 0, Math.PI * 2);
    ctx.fill();
    ctx.strokeStyle = theme.surfaces.border;
    ctx.lineWidth = 1;
    ctx.stroke();

    // Playhead needle
    const pa = playhead * Math.PI * 2 - Math.PI / 2;
    ctx.strokeStyle = theme.ink.text;
    ctx.lineWidth = 1.8;
    ctx.beginPath();
    ctx.moveTo(cx + Math.cos(pa) * innerR, cy + Math.sin(pa) * innerR);
    ctx.lineTo(cx + Math.cos(pa) * outerR, cy + Math.sin(pa) * outerR);
    ctx.stroke();

    ctx.font = `600 9px ${theme.typography.mono}`;
    ctx.fillStyle = theme.ink.text;
    ctx.textAlign = 'center';
    ctx.textBaseline = 'middle';
    ctx.fillText(label, cx, cy - 4);
    ctx.fillStyle = theme.ink.muted;
    ctx.font = `500 8.5px ${theme.typography.mono}`;
    const readout = valueText ?? (format ? format(playhead) : `${Math.round(playhead * 100)}%`);
    ctx.fillText(readout, cx, cy + 7);
    ctx.textAlign = 'left';
  });

  const syncDonutAria = () => {
    element.setAttribute('aria-valuemin', '0');
    element.setAttribute('aria-valuemax', '100');
    element.setAttribute('aria-valuenow', String(Math.round(playhead * 100)));
    element.setAttribute('aria-valuetext', valueText || `${Math.round(playhead * 100)}%`);
  };

  const seekFromEvent = (e) => {
    const rect = element.getBoundingClientRect();
    const dx = e.clientX - (rect.left + rect.width / 2);
    const dy = e.clientY - (rect.top + rect.height / 2);
    let ang = Math.atan2(dy, dx) + Math.PI / 2;
    if (ang < 0) ang += Math.PI * 2;
    playhead = clamp(ang / (Math.PI * 2), 0, 1);
    syncDonutAria();
    paint();
    onSeek(playhead);
  };

  let donutPointerId = null;
  on(element, 'pointerdown', (e) => {
    if (e.isPrimary === false) return;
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

// ── XY Pad (ported from xypad.lua) ───────────────────────────────────────────

export function mountXYPad(element, spec = {}) {
  let x = clamp(Number(spec.x ?? 0.5), 0, 1);
  let y = clamp(Number(spec.y ?? 0.5), 0, 1);
  const title = spec.title ?? 'XY';
  const xLabel = spec.xLabel ?? 'X';
  const yLabel = spec.yLabel ?? 'Y';
  const handleOverride = spec.handleColour ?? null;
  let dragging = false;
  let onChange = typeof spec.onChange === 'function' ? spec.onChange : () => {};

  if (spec.height) element.style.height = `${spec.height}px`;
  element.tabIndex = 0;
  element.setAttribute('role', 'slider');
  element.setAttribute('aria-label', `${title} ${xLabel}/${yLabel}`);
  element.style.touchAction = 'none';

  const { paint, on, cleanup } = setupCanvas(element, 'mf-xypad', (canvas) => {
    const { ctx, w, h } = getCtx(canvas, element, 180, 132);
    const theme = resolveTheme(element);
    const r = theme.radii.well;
    const accent = handleOverride ?? theme.accent;

    fillRoundedRect(ctx, 0.5, 0.5, w - 1, h - 1, r, theme.surfaces.well);

    // 4×4 precision grid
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

    const px = 6 + x * Math.max(1, w - 12);
    const py = 6 + (1 - y) * Math.max(1, h - 12);

    // Subtle shaded active quadrant + crosshairs
    ctx.fillStyle = withAlpha(accent, theme.mode === 'light' ? 0.14 : 0.12);
    ctx.fillRect(1, py, Math.max(0, px - 1), Math.max(0, h - 1 - py));

    ctx.strokeStyle = withAlpha(accent, 0.6);
    ctx.lineWidth = 1;
    ctx.beginPath();
    ctx.moveTo(px, 1);
    ctx.lineTo(px, h - 1);
    ctx.moveTo(1, py);
    ctx.lineTo(w - 1, py);
    ctx.stroke();

    // Puck
    ctx.fillStyle = withAlpha(accent, 0.25);
    ctx.beginPath();
    ctx.arc(px, py, dragging ? 10 : 8, 0, Math.PI * 2);
    ctx.fill();
    ctx.fillStyle = theme.ink.text;
    ctx.beginPath();
    ctx.arc(px, py, 4, 0, Math.PI * 2);
    ctx.fill();
    ctx.strokeStyle = accent;
    ctx.lineWidth = 1.5;
    ctx.stroke();

    // Corner readouts
    ctx.font = `600 9.5px ${theme.typography.mono}`;
    ctx.fillStyle = accent;
    ctx.textBaseline = 'top';
    ctx.fillText(title, 6, 5);
    ctx.fillStyle = theme.ink.muted;
    ctx.textAlign = 'right';
    ctx.fillText(`${yLabel}: ${Math.round(y * 100)}%`, w - 6, 5);
    ctx.textAlign = 'left';
    ctx.textBaseline = 'bottom';
    ctx.fillText(`${xLabel}: ${Math.round(x * 100)}%`, 6, h - 4);
    ctx.textBaseline = 'top';

    strokeRoundedRect(ctx, 0.5, 0.5, w - 1, h - 1, r, dragging ? accent : theme.surfaces.border, 1);
  });

  const syncXyAria = () => {
    element.setAttribute('aria-valuemin', '0');
    element.setAttribute('aria-valuemax', '100');
    element.setAttribute('aria-valuenow', String(Math.round(x * 100)));
    element.setAttribute(
      'aria-valuetext',
      `${xLabel} ${Math.round(x * 100)}% / ${yLabel} ${Math.round(y * 100)}%`,
    );
  };

  function setValues(nx, ny, emit = false) {
    const cx = clamp(Number(nx), 0, 1);
    const cy = clamp(Number(ny), 0, 1);
    if (cx === x && cy === y) return;
    x = cx;
    y = cy;
    syncXyAria();
    paint();
    if (emit) onChange(x, y);
  }

  const updateFromEvent = (e) => {
    const rect = element.getBoundingClientRect();
    const nx = (e.clientX - rect.left) / Math.max(1, rect.width);
    const ny = 1 - (e.clientY - rect.top) / Math.max(1, rect.height);
    setValues(nx, ny, true);
  };

  let xyPointerId = null;
  on(element, 'pointerdown', (e) => {
    if (e.isPrimary === false) return;
    if (e.pointerType === 'mouse' && e.button !== undefined && e.button !== 0) return;
    e.preventDefault();
    element.focus({ preventScroll: true });
    dragging = true;
    xyPointerId = e.pointerId;
    try {
      element.setPointerCapture?.(e.pointerId);
    } catch {}
    updateFromEvent(e);
  });
  on(element, 'pointermove', (e) => {
    if (!dragging || (xyPointerId !== null && e.pointerId !== xyPointerId)) return;
    e.preventDefault();
    updateFromEvent(e);
  });
  for (const ev of ['pointerup', 'pointercancel', 'lostpointercapture']) {
    on(element, ev, (e) => {
      if (xyPointerId !== null && e.pointerId !== xyPointerId) return;
      if (dragging) {
        dragging = false;
        xyPointerId = null;
        paint();
      }
    });
  }

  syncXyAria();
  paint();
  return finishMount(
    {
      element,
      paint,
      getValues: () => ({ x, y }),
      setValues,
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

// ── Meter (ported from meter.lua — peak-hold LED bar) ────────────────────────

export function mountMeter(element, spec = {}) {
  let value = clamp(Number(spec.value ?? 0), 0, 1);
  let peak = value;
  const orientation = spec.orientation ?? 'horizontal';
  const paletteKey = typeof spec.palette === 'string' ? spec.palette : null;
  const colourOverride = spec.colour ?? spec.color ?? null;
  const showPeak = spec.showPeak !== false;

  const { paint, cleanup } = setupCanvas(element, 'mf-meter', (canvas) => {
    const { ctx, w, h } = getCtx(canvas, element, 100, 12);
    const theme = resolveTheme(element);
    const surfaceInk = resolveWidgetSurfaceInk(element, theme);
    const r = theme.radii.control;
    const fillCol = resolveWidgetAccentColour(element, theme, {
      palette: paletteKey,
      colour: colourOverride,
      fallback: theme.meter?.low ?? theme.status.live,
      surfaceInk,
    });
    const trackBg = surfaceInk.surface === 'well' ? surfaceInk.cap : theme.surfaces.well;

    fillRoundedRect(ctx, 0.5, 0.5, w - 1, h - 1, r, trackBg);
    if (orientation === 'vertical') {
      const fh = Math.round((h - 2) * value);
      if (fh > 0) fillRoundedRect(ctx, 1, h - 1 - fh, w - 2, fh, r, fillCol);
      if (showPeak && peak > 0.02) {
        const py = Math.round(h - 2 - (h - 3) * peak);
        ctx.fillStyle = peak > 0.88 ? theme.status.err : theme.status.warn;
        ctx.fillRect(1, py, w - 2, 2);
      }
    } else {
      const fw = Math.round((w - 2) * value);
      if (fw > 0) {
        const g = ctx.createLinearGradient(1, 0, w - 1, 0);
        g.addColorStop(0, fillCol);
        g.addColorStop(0.75, fillCol);
        g.addColorStop(0.9, theme.status.warn);
        g.addColorStop(1, theme.status.err);
        ctx.fillStyle = g;
        ctx.beginPath();
        ctx.roundRect(1, 1, fw, h - 2, Math.min(r, fw / 2, (h - 2) / 2));
        ctx.fill();
      }
      if (showPeak && peak > 0.02) {
        const px = clamp(Math.round(1 + (w - 3) * peak), 1, w - 3);
        ctx.fillStyle = peak > 0.88 ? theme.status.err : theme.status.warn;
        ctx.fillRect(px, 1, 2, h - 2);
      }
    }
    strokeRoundedRect(ctx, 0.5, 0.5, w - 1, h - 1, r, surfaceInk.border, 1);
  });

  paint();
  return finishMount(
    {
      element,
      paint,
      getValue: () => value,
      setValue(next) {
        value = clamp(Number(next) || 0, 0, 1);
        peak = Math.max(value, peak * (spec.decay ?? 0.96));
        paint();
      },
      destroy() {
        cleanup();
      },
    },
    spec,
  );
}

// ── SettingsPanel (composes all real Manifold widgets) ───────────────────────

export function mountSettingsPanel(element, spec = {}) {
  const { title = '', meta = '', accent = '', columns = 2, bare = false, items = [] } = spec;
  const listeners = new Set();
  const controls = {};
  const values = {};

  const card = document.createElement('section');
  card.className = bare ? 'mf-stack' : 'mf-card';

  let metaEl = null;
  if (!bare && (title || meta)) {
    const head = document.createElement('div');
    head.className = 'mf-card-head';
    const titleEl = document.createElement('h3');
    titleEl.className = 'mf-card-title';
    titleEl.textContent = title;
    if (accent) titleEl.style.color = accent;
    head.append(titleEl);
    metaEl = document.createElement('span');
    metaEl.className = 'mf-card-meta';
    metaEl.textContent = meta;
    head.append(metaEl);
    card.append(head);
  }

  const body = document.createElement('div');
  body.className = columns === 3 ? 'mf-grid-3' : columns === 1 ? 'mf-stack' : 'mf-grid-2';
  card.append(body);

  const emit = (key, val) => {
    values[key] = val;
    const snap = Object.freeze({ ...values });
    for (const fn of [...listeners]) fn({ key, value: val, values: snap });
  };

  for (const item of items) {
    const slot = document.createElement('div');
    if (item.span === 'full') slot.className = 'mf-span-full';
    body.append(slot);
    let handle = null;

    if (item.type === 'slider') {
      slot.classList.add('mf-slider');
      handle = mountCompactSlider(slot, item);
      values[item.key] = handle.getValue();
      handle.onChange((val) => {
        item.onChange?.(val);
        emit(item.key, val);
      });
    } else if (item.type === 'dropdown' || item.type === 'select') {
      handle = mountDropdown(slot, item);
      values[item.key] = handle.getValue();
      handle.onChange((val, idx) => {
        item.onChange?.(val, idx);
        emit(item.key, val);
      });
    } else if (item.type === 'segmented') {
      handle = mountSegmented(slot, item);
      values[item.key] = handle.getValue();
      handle.onChange((val, idx) => {
        item.onChange?.(val, idx);
        emit(item.key, val);
      });
    } else if (item.type === 'radio') {
      handle = mountRadio(slot, item);
      values[item.key] = handle.getValue();
      handle.onChange((val, idx) => {
        item.onChange?.(val, idx);
        emit(item.key, val);
      });
    } else if (item.type === 'toggle') {
      handle = mountToggle(slot, item);
      values[item.key] = handle.getValue();
      handle.onChange((val) => {
        item.onChange?.(val);
        emit(item.key, val);
      });
    } else if (item.type === 'number') {
      handle = mountNumberBox(slot, item);
      values[item.key] = handle.getValue();
      handle.onChange((val) => {
        item.onChange?.(val);
        emit(item.key, val);
      });
    } else if (item.type === 'button') {
      handle = mountButton(slot, item);
    } else if (item.type === 'knob') {
      handle = mountKnob(slot, item);
      values[item.key] = handle.getValue();
      handle.onChange((val) => {
        item.onChange?.(val);
        emit(item.key, val);
      });
    } else if (item.type === 'xypad') {
      handle = mountXYPad(slot, item);
      values[item.key] = handle.getValues();
      handle.onChange((xv, yv) => {
        item.onChange?.(xv, yv);
        emit(item.key, { x: xv, y: yv });
      });
    } else if (item.type === 'meter') {
      handle = mountMeter(slot, item);
      values[item.key] = handle.getValue();
    } else if (item.type === 'status') {
      const st = document.createElement('span');
      st.className = `mf-status ${item.tone ?? ''}`.trim();
      st.textContent = item.text ?? '';
      slot.replaceChildren(st);
      handle = {
        element: st,
        setText(next, tone) {
          st.textContent = String(next ?? '');
          if (tone !== undefined) st.className = `mf-status ${tone}`.trim();
        },
        destroy() {
          st.remove();
        },
      };
    }
    if (item.key && handle) controls[item.key] = handle;
  }

  element.replaceChildren(card);
  const paintAll = () => {
    for (const ctrl of Object.values(controls)) ctrl.paint?.();
  };
  paintAll();
  if (typeof globalThis.requestAnimationFrame === 'function') {
    globalThis.requestAnimationFrame(paintAll);
  }

  return finishMount(
    {
      element: card,
      controls,
      get values() {
        return Object.freeze({ ...values });
      },
      get: (key) => values[key],
      set(key, next) {
        const ctrl = controls[key];
        if (!ctrl?.setValue) return;
        ctrl.setValue(next, false);
        values[key] = ctrl.getValue ? ctrl.getValue() : next;
      },
      setMeta(text) {
        if (metaEl) metaEl.textContent = String(text ?? '');
      },
      paint: paintAll,
      onChange(fn) {
        listeners.add(fn);
        return () => listeners.delete(fn);
      },
      destroy() {
        listeners.clear();
        for (const ctrl of Object.values(controls)) ctrl.destroy?.();
        card.remove();
      },
    },
    spec,
  );
}

// ── Tabs (ported from tabhost.lua — compact bottom-underlined tab strip) ─────

export function mountTabs(element, spec = {}) {
  const tabs = (spec.tabs ?? []).map((tab) => ({
    key: String(tab.key ?? tab.id ?? ''),
    label: tab.label ?? String(tab.key ?? tab.id ?? ''),
  }));
  let activeKey = spec.active ?? spec.value ?? tabs[0]?.key ?? '';
  let onChange = typeof spec.onChange === 'function' ? spec.onChange : () => {};

  const wrap = document.createElement('div');
  wrap.className = 'mf-tabs-wrap';
  const bar = document.createElement('div');
  bar.className = 'mf-tabbar';
  bar.setAttribute('role', 'tablist');
  const panels = new Map();
  const buttons = new Map();

  for (const tab of tabs) {
    const btn = document.createElement('button');
    btn.type = 'button';
    btn.className = 'mf-tab-btn';
    btn.setAttribute('role', 'tab');
    btn.textContent = tab.label;
    btn.addEventListener('click', () => setActive(tab.key, true));
    bar.append(btn);
    buttons.set(tab.key, btn);

    const pane = document.createElement('div');
    pane.className = 'mf-tab-pane';
    pane.setAttribute('role', 'tabpanel');
    panels.set(tab.key, pane);
  }

  wrap.append(bar, ...panels.values());

  function sync() {
    for (const [key, btn] of buttons) {
      const on = key === activeKey;
      btn.classList.toggle('active', on);
      btn.setAttribute('aria-selected', String(on));
    }
    for (const [key, pane] of panels) {
      pane.hidden = key !== activeKey;
    }
  }

  function setActive(key, emit = false) {
    if (!panels.has(key) || key === activeKey) return;
    activeKey = key;
    sync();
    if (emit) onChange(activeKey);
  }

  element.replaceChildren(wrap);
  sync();

  return finishMount(
    {
      element: wrap,
      panels: Object.fromEntries(panels),
      getPanel: (key) => panels.get(key) ?? null,
      getActive: () => activeKey,
      setActive,
      onChange(cb) {
        onChange = typeof cb === 'function' ? cb : () => {};
      },
      destroy() {
        wrap.remove();
      },
    },
    spec,
  );
}
