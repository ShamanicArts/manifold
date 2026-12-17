// Authentic browser ports of Manifold's original widget primitives
// (my-plugin-experiment/manifold/ui/widgets/*.lua), refined to crisp 4px
// studio radii and zero external dependencies.
import {
  brighten,
  darken,
  drawText,
  fillRoundedRect,
  mountCompactSlider,
  rgba,
  strokeRoundedRect,
} from './compact-slider.js';
import { mountDropdown } from './dropdown.js';

export { mountCompactSlider, mountDropdown };

/** Signed-off Manifold paired bright-fill / dark-tinted-track palette
 *  (from Main/ui/components/fx_slot.ui.lua and envelope.lua). */
export const MANIFOLD_PALETTE = Object.freeze({
  green: Object.freeze({ colour: '#4ade80', bg: '#102317' }),
  cyan: Object.freeze({ colour: '#22d3ee', bg: '#08212a' }),
  blue: Object.freeze({ colour: '#38bdf8', bg: '#0b1c2e' }),
  violet: Object.freeze({ colour: '#a78bfa', bg: '#1e1b33' }),
  pink: Object.freeze({ colour: '#f472b6', bg: '#2b1020' }),
  amber: Object.freeze({ colour: '#fbbf24', bg: '#2b2008' }),
  rose: Object.freeze({ colour: '#fda4af', bg: '#2b141b' }),
});

const clamp = (value, low, high) => Math.max(low, Math.min(high, value));
const snapToStep = (value, step) => (step > 0 ? Math.round(value / step) * step : value);

function contextFor(canvas, width, height) {
  const ratio = Math.min(globalThis.devicePixelRatio || 1, 3);
  const pixelWidth = Math.max(1, Math.round(width * ratio));
  const pixelHeight = Math.max(1, Math.round(height * ratio));
  if (canvas.width !== pixelWidth || canvas.height !== pixelHeight) {
    canvas.width = pixelWidth;
    canvas.height = pixelHeight;
  }
  const ctx = canvas.getContext('2d');
  ctx.setTransform(ratio, 0, 0, ratio, 0, 0);
  ctx.clearRect(0, 0, width, height);
  return ctx;
}

function observeResize(element, paint) {
  if (typeof globalThis.ResizeObserver !== 'function') return null;
  const obs = new globalThis.ResizeObserver(() => paint());
  obs.observe(element);
  return obs;
}

function normalizeOptions(options = []) {
  return options.map((opt, index) =>
    typeof opt === 'string' || typeof opt === 'number'
      ? { label: String(opt), value: index, disabled: false }
      : {
          label: String(opt.label ?? opt.value ?? index),
          value: opt.value ?? index,
          disabled: Boolean(opt.disabled),
        },
  );
}

/** Port of manifold/ui/widgets/toggle.lua: full-fill rounded button (radius 4),
 *  brighten(bg, 40) border, hover +25 / press -20, centered label + 1px drop shadow. */
export function mountToggle(element, spec = {}) {
  element.classList?.add?.('mf-toggle');
  const canvas = document.createElement('canvas');
  canvas.style.display = 'block';
  canvas.style.width = '100%';
  canvas.style.height = '100%';
  element.replaceChildren(canvas);
  element.tabIndex = 0;
  element.setAttribute('role', 'switch');

  let value = Boolean(spec.value);
  let label = spec.label ?? '';
  let onLabel = spec.onLabel ?? label;
  let offLabel = spec.offLabel ?? label;
  let onColour = spec.onColour ?? spec.colour ?? '#0ea5e9';
  let offColour = spec.offColour ?? '#334155';
  let textColour = spec.textColour ?? '#f1f5f9';
  const fontSize = spec.fontSize ?? 11.5;
  const radius = spec.radius ?? 4;
  let disabled = Boolean(spec.disabled);
  let hovered = false;
  let pressed = false;
  let onChange = typeof spec.onChange === 'function' ? spec.onChange : () => {};

  function currentLabel() {
    return value ? onLabel || label : offLabel || label;
  }

  function paint() {
    const w = element.clientWidth || 120;
    const h = element.clientHeight || 28;
    const ctx = contextFor(canvas, w, h);
    let bg = value ? onColour : offColour;
    if (disabled) bg = darken(bg, 40);
    else if (pressed) bg = darken(bg, 20);
    else if (hovered) bg = brighten(bg, 22);

    fillRoundedRect(ctx, 0.5, 0.5, w - 1, h - 1, radius, bg);
    strokeRoundedRect(ctx, 0.5, 0.5, w - 1, h - 1, radius, brighten(bg, 38), 1);

    const text = currentLabel();
    drawText(ctx, text, 1, 1, w, h, 0xb0000000, 'center', fontSize);
    drawText(ctx, text, 0, 0, w, h, textColour, 'center', fontSize);
  }

  function syncAria() {
    element.setAttribute('aria-checked', String(value));
    element.setAttribute('aria-label', currentLabel() || 'Toggle');
    element.dataset.value = value ? '1' : '0';
  }

  function setValue(next, emit = false) {
    const bool = Boolean(next);
    if (bool === value) {
      paint();
      return;
    }
    value = bool;
    syncAria();
    paint();
    if (emit) onChange(value);
  }

  element.addEventListener('pointerenter', () => {
    hovered = true;
    paint();
  });
  element.addEventListener('pointerleave', () => {
    hovered = false;
    pressed = false;
    paint();
  });
  element.addEventListener('pointerdown', () => {
    if (disabled) return;
    pressed = true;
    paint();
  });
  element.addEventListener('pointerup', () => {
    pressed = false;
    paint();
  });
  element.addEventListener('click', () => {
    if (disabled) return;
    setValue(!value, true);
  });
  element.addEventListener('keydown', (e) => {
    if (disabled) return;
    if (e.key === ' ' || e.key === 'Enter') {
      e.preventDefault();
      setValue(!value, true);
    }
  });

  const obs = observeResize(element, paint);
  syncAria();
  paint();

  return {
    element,
    paint,
    getValue: () => value,
    setValue,
    setLabel(next) {
      const s = String(next ?? '');
      if (onLabel === label) onLabel = s;
      if (offLabel === label) offLabel = s;
      label = s;
      syncAria();
      paint();
    },
    setStyle(next = {}) {
      if (next.onColour) onColour = next.onColour;
      if (next.offColour) offColour = next.offColour;
      if (next.textColour) textColour = next.textColour;
      paint();
    },
    setDisabled(next) {
      disabled = Boolean(next);
      paint();
    },
    onChange(cb) {
      onChange = typeof cb === 'function' ? cb : () => {};
    },
    destroy() {
      obs?.disconnect();
      element.replaceChildren();
    },
  };
}

/** Port of manifold/ui/widgets/segmented.lua: multi-segment selector bar
 *  (radius 4, bg #1e293b, selectedBg #38bdf8, brighten(bg, 20) border). */
export function mountSegmented(element, spec = {}) {
  let options = normalizeOptions(spec.options ?? spec.segments ?? []);
  let selected = 0;
  if (spec.value !== undefined) {
    const idx = options.findIndex(
      (o) => o.value === spec.value || String(o.value) === String(spec.value),
    );
    if (idx >= 0) selected = idx;
  } else if (spec.selected !== undefined) {
    selected = clamp(Math.floor(Number(spec.selected)), 0, Math.max(0, options.length - 1));
  }

  let label = spec.label ?? '';
  let bg = spec.bg ?? '#1e293b';
  let selectedBg = spec.selectedBg ?? spec.colour ?? '#38bdf8';
  const textColour = spec.textColour ?? '#e2e8f0';
  const selectedTextColour = spec.selectedTextColour ?? '#081018';
  const radius = spec.radius ?? 4;
  let hoveredIdx = -1;
  let onChange = typeof spec.onChange === 'function' ? spec.onChange : () => {};

  const host = document.createElement('div');
  host.className = label ? 'mf-labeled-row' : '';
  let caption = null;
  if (label) {
    caption = document.createElement('span');
    caption.className = 'mf-labeled-caption';
    caption.textContent = label;
    host.append(caption);
  }

  const slot = document.createElement('div');
  slot.className = 'mf-segmented';
  slot.tabIndex = 0;
  slot.setAttribute('role', 'radiogroup');
  if (label) slot.setAttribute('aria-label', label);
  const canvas = document.createElement('canvas');
  canvas.style.display = 'block';
  canvas.style.width = '100%';
  canvas.style.height = '100%';
  slot.append(canvas);

  if (label) {
    host.append(slot);
    element.replaceChildren(host);
  } else {
    element.replaceChildren(slot);
  }

  function paint() {
    const w = slot.clientWidth || 220;
    const h = slot.clientHeight || 28;
    const ctx = contextFor(canvas, w, h);
    const count = Math.max(1, options.length);

    ctx.save();
    ctx.beginPath();
    ctx.roundRect(0.5, 0.5, w - 1, h - 1, radius);
    ctx.clip();

    for (let i = 0; i < options.length; i++) {
      const x = Math.floor((i * w) / count);
      const nextX = i === count - 1 ? w : Math.floor(((i + 1) * w) / count);
      const cellW = Math.max(0, nextX - x);
      const opt = options[i];
      const isSelected = i === selected;
      let cellBg = isSelected ? selectedBg : bg;
      if (hoveredIdx === i && !isSelected && !opt.disabled) cellBg = brighten(bg, 14);

      ctx.fillStyle = rgba(cellBg);
      ctx.fillRect(x, 0, cellW, h);

      if (i > 0) {
        ctx.fillStyle = rgba(brighten(bg, 22));
        ctx.fillRect(x, 2, 1, h - 4);
      }

      const fg = opt.disabled ? '#475569' : isSelected ? selectedTextColour : textColour;
      drawText(ctx, opt.label, x, 0, cellW, h, fg, 'center', 11.5);
    }
    ctx.restore();

    strokeRoundedRect(ctx, 0.5, 0.5, w - 1, h - 1, radius, brighten(bg, 24), 1);
  }

  function setSelected(index, emit = false) {
    const next = clamp(Math.floor(Number(index)), 0, Math.max(0, options.length - 1));
    if (!options[next] || options[next].disabled) return;
    const changed = next !== selected;
    selected = next;
    slot.dataset.value = String(options[selected].value);
    slot.setAttribute('aria-valuetext', options[selected].label);
    paint();
    if (emit && changed) onChange(options[selected].value, selected);
  }

  function setValue(nextVal, emit = false) {
    const idx = options.findIndex(
      (o) => o.value === nextVal || String(o.value) === String(nextVal),
    );
    if (idx >= 0) setSelected(idx, emit);
  }

  function indexFromEvent(event) {
    const rect = slot.getBoundingClientRect?.() ?? { left: 0, width: slot.clientWidth || 220 };
    const mx = (event.clientX ?? 0) - rect.left;
    return clamp(
      Math.floor((mx / Math.max(1, rect.width)) * options.length),
      0,
      options.length - 1,
    );
  }

  slot.addEventListener('pointerdown', (e) => {
    if (!options.length) return;
    setSelected(indexFromEvent(e), true);
  });
  slot.addEventListener('pointermove', (e) => {
    if (!options.length) return;
    const idx = indexFromEvent(e);
    if (idx !== hoveredIdx) {
      hoveredIdx = idx;
      paint();
    }
  });
  slot.addEventListener('pointerleave', () => {
    hoveredIdx = -1;
    paint();
  });
  slot.addEventListener('keydown', (e) => {
    if (e.key !== 'ArrowRight' && e.key !== 'ArrowLeft') return;
    const dir = e.key === 'ArrowRight' ? 1 : -1;
    for (let step = 1; step <= options.length; step++) {
      const idx = (selected + dir * step + options.length) % options.length;
      if (!options[idx].disabled) {
        e.preventDefault();
        setSelected(idx, true);
        return;
      }
    }
  });

  const obs = observeResize(slot, paint);
  if (options[selected]) {
    slot.dataset.value = String(options[selected].value);
    slot.setAttribute('aria-valuetext', options[selected].label);
  }
  paint();

  return {
    element: slot,
    paint,
    getValue: () => options[selected]?.value,
    getSelected: () => selected,
    setValue,
    setSelected,
    setLabel(next) {
      label = String(next ?? '');
      if (caption) caption.textContent = label;
      if (label) slot.setAttribute('aria-label', label);
    },
    setOptions(next) {
      options = normalizeOptions(next);
      selected = clamp(selected, 0, Math.max(0, options.length - 1));
      paint();
    },
    setStyle(next = {}) {
      if (next.bg) bg = next.bg;
      if (next.selectedBg || next.colour) selectedBg = next.selectedBg ?? next.colour;
      paint();
    },
    onChange(cb) {
      onChange = typeof cb === 'function' ? cb : () => {};
    },
    destroy() {
      obs?.disconnect();
      element.replaceChildren();
    },
  };
}

/** Port of manifold/ui/widgets/numberbox.lua: rounded box with flanking −/+ buttons,
 *  vertical dividers, top 9px label + 13px colored value, vertical drag + double-click edit/reset. */
export function mountNumberBox(element, spec = {}) {
  element.classList?.add?.('mf-numberbox');
  const canvas = document.createElement('canvas');
  canvas.style.display = 'block';
  canvas.style.width = '100%';
  canvas.style.height = '100%';
  element.replaceChildren(canvas);
  element.tabIndex = 0;
  element.setAttribute('role', 'spinbutton');

  const min = spec.min ?? 0;
  const max = spec.max ?? 999;
  const step = spec.step ?? 1;
  const defaultValue = clamp(Number(spec.defaultValue ?? spec.value ?? min), min, max);
  let value = clamp(Number(spec.value ?? defaultValue), min, max);
  let label = spec.label ?? '';
  const suffix = spec.suffix ?? (spec.unit ? ` ${spec.unit}` : '');
  let colour = spec.colour ?? '#38bdf8';
  let bg = spec.bg ?? '#1e293b';
  const radius = spec.radius ?? 4;
  let hoveredZone = null; // 'minus' | 'plus' | 'value' | null
  let dragging = false;
  let editing = false;
  let startY = 0;
  let startValue = value;
  let onChange = typeof spec.onChange === 'function' ? spec.onChange : () => {};

  if (Number.isFinite(min)) element.setAttribute('aria-valuemin', String(min));
  if (Number.isFinite(max)) element.setAttribute('aria-valuemax', String(max));

  function formatVal(v) {
    if (typeof spec.format === 'function') return spec.format(v);
    const digits = step >= 1 ? 0 : Math.min(3, Math.ceil(-Math.log10(step)));
    return `${v.toFixed(digits)}${suffix}`;
  }

  function btnWidthOf(w) {
    return Math.min(24, Math.max(18, Math.floor(w * 0.2)));
  }

  function paint() {
    const w = element.clientWidth || 130;
    const h = element.clientHeight || 34;
    const ctx = contextFor(canvas, w, h);
    const btnW = btnWidthOf(w);

    fillRoundedRect(ctx, 0.5, 0.5, w - 1, h - 1, radius, bg);

    // Minus button
    if (hoveredZone === 'minus') {
      fillRoundedRect(ctx, 1, 1, btnW - 1, h - 2, radius - 1, brighten(bg, 16));
    }
    drawText(
      ctx,
      '−',
      0,
      0,
      btnW,
      h,
      hoveredZone === 'minus' ? 0xfff8fafc : 0xff94a3b8,
      'center',
      14,
    );

    // Plus button
    if (hoveredZone === 'plus') {
      fillRoundedRect(ctx, w - btnW, 1, btnW - 1, h - 2, radius - 1, brighten(bg, 16));
    }
    drawText(
      ctx,
      '+',
      w - btnW,
      0,
      btnW,
      h,
      hoveredZone === 'plus' ? 0xfff8fafc : 0xff94a3b8,
      'center',
      14,
    );

    // Separator lines (brighten(bg, 30) from numberbox.lua)
    ctx.fillStyle = rgba(brighten(bg, 30));
    ctx.fillRect(btnW, 3, 1, h - 6);
    ctx.fillRect(w - btnW - 1, 3, 1, h - 6);

    // Label + value
    const innerX = btnW + 2;
    const innerW = Math.max(0, w - btnW * 2 - 4);
    if (label) {
      drawText(ctx, label, innerX, 1, innerW, Math.floor(h * 0.4), 0xff94a3b8, 'center', 9.5);
    }
    const valY = label ? Math.floor(h * 0.34) : 0;
    const valH = label ? Math.floor(h * 0.66) : h;
    const valCol = dragging ? brighten(colour, 28) : colour;
    drawText(ctx, formatVal(value), innerX, valY, innerW, valH, valCol, 'center', 12.5);

    strokeRoundedRect(ctx, 0.5, 0.5, w - 1, h - 1, radius, dragging ? colour : brighten(bg, 22), 1);
  }

  function syncAria() {
    element.setAttribute('aria-valuenow', String(value));
    element.setAttribute('aria-valuetext', formatVal(value));
    if (label) element.setAttribute('aria-label', label);
    element.dataset.value = String(value);
  }

  function setValue(next, emit = false) {
    const snapped = clamp(snapToStep(Number(next), step), min, max);
    if (!Number.isFinite(snapped)) return;
    const changed = snapped !== value;
    value = snapped;
    syncAria();
    paint();
    if (emit && changed) onChange(value);
  }

  function zoneAt(event) {
    const rect = element.getBoundingClientRect?.() ?? {
      left: 0,
      width: element.clientWidth || 130,
    };
    const mx = (event.clientX ?? 0) - rect.left;
    const btnW = btnWidthOf(rect.width);
    if (mx < btnW) return 'minus';
    if (mx > rect.width - btnW) return 'plus';
    return 'value';
  }

  function startInlineEdit() {
    if (editing) return;
    editing = true;
    const input = document.createElement('input');
    input.type = 'text';
    input.className = 'mf-numberbox-input';
    input.value = String(value);
    element.append(input);
    input.focus();
    input.select?.();
    const commit = (apply) => {
      if (!editing) return;
      editing = false;
      const parsed = Number.parseFloat(input.value);
      input.remove();
      if (apply && Number.isFinite(parsed)) setValue(parsed, true);
      else paint();
    };
    input.addEventListener('blur', () => commit(true));
    input.addEventListener('keydown', (e) => {
      if (e.key === 'Enter') {
        e.preventDefault();
        commit(true);
      } else if (e.key === 'Escape') {
        e.preventDefault();
        commit(false);
      }
    });
  }

  element.addEventListener('pointerdown', (e) => {
    if (editing) return;
    const zone = zoneAt(e);
    if (zone === 'minus') {
      setValue(value - step * (e.shiftKey ? 10 : 1), true);
      return;
    }
    if (zone === 'plus') {
      setValue(value + step * (e.shiftKey ? 10 : 1), true);
      return;
    }
    dragging = true;
    startY = e.clientY ?? 0;
    startValue = value;
    element.setPointerCapture?.(e.pointerId);
    paint();
  });

  element.addEventListener('pointermove', (e) => {
    if (dragging) {
      const dy = startY - (e.clientY ?? startY);
      const pxPerStep = e.shiftKey ? 20 : 6;
      const deltaSteps = Math.round(dy / pxPerStep);
      setValue(startValue + deltaSteps * step, true);
      return;
    }
    const z = zoneAt(e);
    if (z !== hoveredZone) {
      hoveredZone = z;
      paint();
    }
  });

  const endDrag = () => {
    if (!dragging) return;
    dragging = false;
    paint();
  };
  element.addEventListener('pointerup', endDrag);
  element.addEventListener('pointercancel', endDrag);
  element.addEventListener('pointerleave', () => {
    hoveredZone = null;
    if (!dragging) paint();
  });
  element.addEventListener('dblclick', (e) => {
    if (zoneAt(e) === 'value') startInlineEdit();
  });
  element.addEventListener('keydown', (e) => {
    if (editing) return;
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
    } else if (e.key === 'Enter') {
      e.preventDefault();
      startInlineEdit();
    }
  });

  const obs = observeResize(element, paint);
  syncAria();
  paint();

  return {
    element,
    paint,
    getValue: () => value,
    setValue,
    setLabel(next) {
      label = String(next ?? '');
      syncAria();
      paint();
    },
    setStyle(next = {}) {
      if (next.colour) colour = next.colour;
      if (next.bg) bg = next.bg;
      paint();
    },
    onChange(cb) {
      onChange = typeof cb === 'function' ? cb : () => {};
    },
    destroy() {
      obs?.disconnect();
      element.replaceChildren();
    },
  };
}

/** Port of manifold/ui/widgets/button.lua: rounded studio button (radius 4),
 *  brighten(bg, 40) border, hover +25 / press -20, centered text + 1px shadow. */
export function mountButton(element, spec = {}) {
  element.classList?.add?.('mf-button');
  const canvas = document.createElement('canvas');
  canvas.style.display = 'block';
  canvas.style.width = '100%';
  canvas.style.height = '100%';
  element.replaceChildren(canvas);
  element.tabIndex = 0;
  element.setAttribute('role', 'button');

  const VARIANT_BG = {
    default: '#334155',
    primary: '#0284c7',
    accent: '#7c3aed',
    run: '#0f766e',
    danger: '#b91c1c',
  };
  let label = spec.label ?? '';
  let bg = spec.bg ?? VARIANT_BG[spec.variant ?? 'default'] ?? '#334155';
  let textColour = spec.textColour ?? '#f8fafc';
  const fontSize = spec.fontSize ?? 12;
  const radius = spec.radius ?? 4;
  let disabled = Boolean(spec.disabled);
  let active = Boolean(spec.active);
  let hovered = false;
  let pressed = false;
  let onClick = typeof spec.onClick === 'function' ? spec.onClick : () => {};

  function paint() {
    const w = element.clientWidth || 120;
    const h = element.clientHeight || 28;
    const ctx = contextFor(canvas, w, h);
    let fill = active ? brighten(bg, 22) : bg;
    if (disabled) fill = darken(fill, 40);
    else if (pressed) fill = darken(fill, 20);
    else if (hovered) fill = brighten(fill, 22);

    fillRoundedRect(ctx, 0.5, 0.5, w - 1, h - 1, radius, fill);
    strokeRoundedRect(ctx, 0.5, 0.5, w - 1, h - 1, radius, brighten(fill, 38), 1);

    drawText(ctx, label, 1, 1, w, h, 0xb0000000, 'center', fontSize);
    drawText(ctx, label, 0, 0, w, h, disabled ? '#94a3b8' : textColour, 'center', fontSize);
  }

  element.setAttribute('aria-label', label || 'Button');
  element.addEventListener('pointerenter', () => {
    hovered = true;
    paint();
  });
  element.addEventListener('pointerleave', () => {
    hovered = false;
    pressed = false;
    paint();
  });
  element.addEventListener('pointerdown', () => {
    if (disabled) return;
    pressed = true;
    paint();
  });
  element.addEventListener('pointerup', () => {
    pressed = false;
    paint();
  });
  element.addEventListener('click', (event) => {
    if (!disabled) onClick(event);
  });
  element.addEventListener('keydown', (e) => {
    if (!disabled && (e.key === 'Enter' || e.key === ' ')) {
      e.preventDefault();
      onClick(e);
    }
  });

  const obs = observeResize(element, paint);
  paint();

  return {
    element,
    paint,
    setLabel(next) {
      label = String(next ?? '');
      element.setAttribute('aria-label', label || 'Button');
      paint();
    },
    setActive(next) {
      active = Boolean(next);
      paint();
    },
    setDisabled(next) {
      disabled = Boolean(next);
      paint();
    },
    setBg(next) {
      bg = next;
      paint();
    },
    onClick(cb) {
      onClick = typeof cb === 'function' ? cb : () => {};
    },
    destroy() {
      obs?.disconnect();
      element.replaceChildren();
    },
  };
}

/** Port of manifold/ui/widgets/knob.lua: -135°..+135° rotary arc dial with pointer,
 *  vertical drag + Shift fine + double-click reset. */
export function mountKnob(element, spec = {}) {
  element.classList?.add?.('mf-knob');
  const canvas = document.createElement('canvas');
  canvas.style.display = 'block';
  canvas.style.width = '100%';
  canvas.style.height = '100%';
  element.replaceChildren(canvas);
  element.tabIndex = 0;
  element.setAttribute('role', 'slider');

  const min = spec.min ?? 0;
  const max = spec.max ?? 1;
  const step = spec.step ?? 0;
  const defaultValue = clamp(Number(spec.defaultValue ?? spec.value ?? min), min, max);
  let value = clamp(Number(spec.value ?? defaultValue), min, max);
  let label = spec.label ?? '';
  const suffix = spec.suffix ?? '';
  let colour = spec.colour ?? '#22d3ee';
  let bg = spec.bg ?? '#1e293b';
  let dragging = false;
  let hovered = false;
  let startY = 0;
  let startValue = value;
  let onChange = typeof spec.onChange === 'function' ? spec.onChange : () => {};

  const START_RAD = ((-135 - 90) * Math.PI) / 180;
  const END_RAD = ((135 - 90) * Math.PI) / 180;

  function formatVal(v) {
    if (typeof spec.format === 'function') return spec.format(v);
    if (step >= 1) return `${Math.round(v)}${suffix}`;
    return `${v.toFixed(2)}${suffix}`;
  }

  function paint() {
    const w = element.clientWidth || 68;
    const h = element.clientHeight || 76;
    const ctx = contextFor(canvas, w, h);
    const cx = w / 2;
    const cy = h * 0.4;
    const r = Math.max(10, Math.min(w, h) * 0.32);
    const t = clamp((value - min) / Math.max(1e-9, max - min), 0, 1);
    const angle = START_RAD + t * (END_RAD - START_RAD);

    // Dial body
    ctx.fillStyle = rgba(hovered ? brighten(bg, 10) : bg);
    ctx.beginPath();
    ctx.arc(cx, cy, r - 3, 0, Math.PI * 2);
    ctx.fill();
    ctx.strokeStyle = rgba(brighten(bg, 28));
    ctx.lineWidth = 1;
    ctx.stroke();

    // Background track arc
    ctx.strokeStyle = rgba(brighten(bg, 24));
    ctx.lineWidth = 3;
    ctx.lineCap = 'round';
    ctx.beginPath();
    ctx.arc(cx, cy, r, START_RAD, END_RAD);
    ctx.stroke();

    // Active value arc
    const activeCol = dragging ? brighten(colour, 22) : colour;
    if (t > 0.002) {
      ctx.strokeStyle = rgba(activeCol);
      ctx.lineWidth = 3;
      ctx.beginPath();
      ctx.arc(cx, cy, r, START_RAD, angle);
      ctx.stroke();
    }

    // Pointer line
    ctx.strokeStyle = '#f8fafc';
    ctx.lineWidth = 2;
    ctx.beginPath();
    ctx.moveTo(cx + Math.cos(angle) * (r * 0.25), cy + Math.sin(angle) * (r * 0.25));
    ctx.lineTo(cx + Math.cos(angle) * (r * 0.78), cy + Math.sin(angle) * (r * 0.78));
    ctx.stroke();

    // Value + label
    drawText(ctx, formatVal(value), 0, Math.floor(h * 0.66), w, 14, 0xffe2e8f0, 'center', 10.5);
    if (label) {
      drawText(ctx, label, 0, Math.floor(h * 0.82), w, 13, 0xff94a3b8, 'center', 9.5);
    }
  }

  function setValue(next, emit = false) {
    const snapped = clamp(snapToStep(Number(next), step), min, max);
    if (!Number.isFinite(snapped)) return;
    const changed = snapped !== value;
    value = snapped;
    element.setAttribute('aria-valuenow', String(value));
    element.setAttribute('aria-valuetext', formatVal(value));
    paint();
    if (emit && changed) onChange(value);
  }

  element.addEventListener('pointerenter', () => {
    hovered = true;
    paint();
  });
  element.addEventListener('pointerleave', () => {
    hovered = false;
    paint();
  });
  element.addEventListener('pointerdown', (e) => {
    dragging = true;
    startY = e.clientY ?? 0;
    startValue = value;
    element.setPointerCapture?.(e.pointerId);
    paint();
  });
  element.addEventListener('pointermove', (e) => {
    if (!dragging) return;
    const dy = startY - (e.clientY ?? startY);
    const scale = e.shiftKey ? 500 : 150;
    setValue(startValue + (dy / scale) * (max - min), true);
  });
  const endDrag = () => {
    if (!dragging) return;
    dragging = false;
    paint();
  };
  element.addEventListener('pointerup', endDrag);
  element.addEventListener('pointercancel', endDrag);
  element.addEventListener('dblclick', () => setValue(defaultValue, true));

  const obs = observeResize(element, paint);
  element.setAttribute('aria-valuemin', String(min));
  element.setAttribute('aria-valuemax', String(max));
  if (label) element.setAttribute('aria-label', label);
  paint();

  return {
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
      obs?.disconnect();
      element.replaceChildren();
    },
  };
}

/** Port of manifold/ui/widgets/xypad.lua: #0d1420 pad, #1a1a3a 4x4 grid,
 *  crosshair, translucent quadrant fill, white/accent drag handle. */
export function mountXYPad(element, spec = {}) {
  element.classList?.add?.('mf-xypad');
  const canvas = document.createElement('canvas');
  canvas.style.display = 'block';
  canvas.style.width = '100%';
  canvas.style.height = '100%';
  element.replaceChildren(canvas);
  element.tabIndex = 0;

  let x = clamp(Number(spec.x ?? 0.5), 0, 1);
  let y = clamp(Number(spec.y ?? 0.5), 0, 1);
  const title = spec.title ?? '';
  const xLabel = spec.xLabel ?? 'X';
  const yLabel = spec.yLabel ?? 'Y';
  const handleColour = spec.handleColour ?? spec.colour ?? '#22d3ee';
  const bgColour = spec.bgColour ?? '#0d1420';
  const gridColour = spec.gridColour ?? '#1a1a3a';
  const radius = spec.radius ?? 4;
  let dragging = false;
  let onChange = typeof spec.onChange === 'function' ? spec.onChange : () => {};

  function paint() {
    const w = element.clientWidth || 226;
    const h = element.clientHeight || 188;
    const ctx = contextFor(canvas, w, h);

    fillRoundedRect(ctx, 0, 0, w, h, radius, bgColour);

    ctx.strokeStyle = rgba(gridColour);
    ctx.lineWidth = 1;
    for (let i = 1; i < 4; i++) {
      const gx = Math.round((w * i) / 4) + 0.5;
      const gy = Math.round((h * i) / 4) + 0.5;
      ctx.beginPath();
      ctx.moveTo(gx, 0);
      ctx.lineTo(gx, h);
      ctx.moveTo(0, gy);
      ctx.lineTo(w, gy);
      ctx.stroke();
    }

    const px = x * w;
    const py = (1 - y) * h;

    // Translucent quadrant fill
    ctx.fillStyle = `${handleColour}22`;
    ctx.fillRect(0, py, px, h - py);

    // Active crosshair
    ctx.strokeStyle = `${handleColour}88`;
    ctx.beginPath();
    ctx.moveTo(px, 0);
    ctx.lineTo(px, h);
    ctx.moveTo(0, py);
    ctx.lineTo(w, py);
    ctx.stroke();

    // Labels
    if (title) drawText(ctx, title, 4, 4, w * 0.5, 14, handleColour, 'left', 11);
    drawText(
      ctx,
      `${yLabel}: ${Math.round(y * 100)}%`,
      w * 0.45,
      4,
      w * 0.55 - 4,
      14,
      `${handleColour}bb`,
      'right',
      9.5,
    );
    drawText(
      ctx,
      `${xLabel}: ${Math.round(x * 100)}%`,
      4,
      h - 16,
      w * 0.6,
      14,
      `${handleColour}bb`,
      'left',
      9.5,
    );

    // Handle dot
    ctx.fillStyle = dragging ? handleColour : '#ffffff';
    ctx.beginPath();
    ctx.arc(px, py, dragging ? 7 : 5.5, 0, Math.PI * 2);
    ctx.fill();

    strokeRoundedRect(ctx, 0.5, 0.5, w - 1, h - 1, radius, '#26314a', 1);
  }

  function updateFromEvent(event) {
    const rect = element.getBoundingClientRect?.() ?? { left: 0, top: 0, width: 226, height: 188 };
    const nx = clamp(((event.clientX ?? 0) - rect.left) / Math.max(1, rect.width), 0, 1);
    const ny = clamp(1 - ((event.clientY ?? 0) - rect.top) / Math.max(1, rect.height), 0, 1);
    if (nx === x && ny === y) return;
    x = nx;
    y = ny;
    paint();
    onChange(x, y);
  }

  element.addEventListener('pointerdown', (e) => {
    dragging = true;
    element.setPointerCapture?.(e.pointerId);
    updateFromEvent(e);
  });
  element.addEventListener('pointermove', (e) => {
    if (dragging) updateFromEvent(e);
  });
  const endDrag = () => {
    if (!dragging) return;
    dragging = false;
    paint();
  };
  element.addEventListener('pointerup', endDrag);
  element.addEventListener('pointercancel', endDrag);

  const obs = observeResize(element, paint);
  paint();

  return {
    element,
    paint,
    getValues: () => ({ x, y }),
    setValues(nx, ny, emit = false) {
      x = clamp(Number(nx), 0, 1);
      y = clamp(Number(ny), 0, 1);
      paint();
      if (emit) onChange(x, y);
    },
    onChange(cb) {
      onChange = typeof cb === 'function' ? cb : () => {};
    },
    destroy() {
      obs?.disconnect();
      element.replaceChildren();
    },
  };
}

/** Port of manifold/ui/widgets/meter.lua: level meter with peak hold tick. */
export function mountMeter(element, spec = {}) {
  const orientation = spec.orientation === 'vertical' ? 'vertical' : 'horizontal';
  element.classList?.add?.('mf-meter');
  if (orientation === 'vertical') element.classList?.add?.('vertical');
  const canvas = document.createElement('canvas');
  canvas.style.display = 'block';
  canvas.style.width = '100%';
  canvas.style.height = '100%';
  element.replaceChildren(canvas);

  let value = clamp(Number(spec.value ?? 0), 0, 1);
  let peak = value;
  const colour = spec.colour ?? '#22c55e';
  const bg = spec.bg ?? '#1e293b';
  const showPeak = spec.showPeak !== false;
  const decay = spec.decay ?? 0.92;

  function paint() {
    const w = element.clientWidth || (orientation === 'vertical' ? 14 : 180);
    const h = element.clientHeight || (orientation === 'vertical' ? 120 : 12);
    const ctx = contextFor(canvas, w, h);
    fillRoundedRect(ctx, 0, 0, w, h, 3, bg);

    if (orientation === 'vertical') {
      const fillH = Math.round(h * value);
      if (fillH > 0) fillRoundedRect(ctx, 0, h - fillH, w, fillH, 3, colour);
      if (showPeak && peak > 0.01) {
        const py = Math.max(0, Math.round(h * (1 - peak)) - 1);
        ctx.fillStyle = '#ef4444';
        ctx.fillRect(0, py, w, 2);
      }
    } else {
      const fillW = Math.round(w * value);
      if (fillW > 0) fillRoundedRect(ctx, 0, 0, fillW, h, 3, colour);
      if (showPeak && peak > 0.01) {
        const px = Math.max(0, Math.round(w * peak) - 1);
        ctx.fillStyle = '#ef4444';
        ctx.fillRect(px, 0, 2, h);
      }
    }
  }

  const obs = observeResize(element, paint);
  paint();

  return {
    element,
    paint,
    getValue: () => value,
    setValue(next) {
      value = clamp(Number(next), 0, 1);
      peak = value >= peak ? value : Math.max(value, peak * decay);
      paint();
    },
    destroy() {
      obs?.disconnect();
      element.replaceChildren();
    },
  };
}

/** Zero-boilerplate Manifold card panel for app-level controls (MIDI ports, sync,
 *  tempo, brightness, channels, actions) composed purely from real Manifold widgets. */
export function mountSettingsPanel(element, spec = {}) {
  const { title = '', meta = '', accent = '', columns = 2, items = [] } = spec;
  const listeners = new Set();
  const controls = {};
  const values = {};

  const card = document.createElement('section');
  card.className = 'mf-card';

  let metaEl = null;
  if (title || meta) {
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
    if (item.span === 'full') slot.classList.add('mf-span-full');
    body.append(slot);

    let handle;
    if (item.type === 'slider') {
      slot.classList.add('mf-slider');
      const pair = item.palette ? MANIFOLD_PALETTE[item.palette] : null;
      handle = mountCompactSlider(slot, {
        ...item,
        style: {
          colour: item.colour ?? pair?.colour ?? (accent || MANIFOLD_PALETTE.blue.colour),
          bg: item.bg ?? pair?.bg ?? MANIFOLD_PALETTE.blue.bg,
          ...(item.style ?? {}),
        },
      });
      values[item.key] = handle.getValue();
      handle.onChange((val) => {
        item.onChange?.(val);
        emit(item.key, val);
      });
    } else if (item.type === 'dropdown' || item.type === 'select') {
      handle = mountDropdown(slot, {
        ...item,
        colour: item.colour ?? (accent || '#38bdf8'),
      });
      values[item.key] = handle.getValue();
      handle.onChange((val) => {
        item.onChange?.(val);
        emit(item.key, val);
      });
    } else if (item.type === 'segmented') {
      handle = mountSegmented(slot, {
        ...item,
        selectedBg: item.selectedBg ?? item.colour ?? (accent || '#38bdf8'),
      });
      values[item.key] = handle.getValue();
      handle.onChange((val) => {
        item.onChange?.(val);
        emit(item.key, val);
      });
    } else if (item.type === 'toggle') {
      handle = mountToggle(slot, {
        ...item,
        onColour: item.onColour ?? item.colour ?? (accent || '#0ea5e9'),
      });
      values[item.key] = handle.getValue();
      handle.onChange((val) => {
        item.onChange?.(val);
        emit(item.key, val);
      });
    } else if (item.type === 'number') {
      handle = mountNumberBox(slot, {
        ...item,
        colour: item.colour ?? (accent || '#38bdf8'),
      });
      values[item.key] = handle.getValue();
      handle.onChange((val) => {
        item.onChange?.(val);
        emit(item.key, val);
      });
    } else if (item.type === 'button') {
      handle = mountButton(slot, item);
    } else if (item.type === 'knob') {
      handle = mountKnob(slot, { ...item, colour: item.colour ?? (accent || '#22d3ee') });
      values[item.key] = handle.getValue();
      handle.onChange((val) => {
        item.onChange?.(val);
        emit(item.key, val);
      });
    } else if (item.type === 'xypad') {
      handle = mountXYPad(slot, {
        ...item,
        handleColour: item.handleColour ?? (accent || '#22d3ee'),
      });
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

  return {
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
  };
}
