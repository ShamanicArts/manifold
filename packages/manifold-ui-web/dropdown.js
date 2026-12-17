// Direct browser port of manifold/ui/widgets/dropdown.lua's retained main and
// overlay display lists (refined to on-brand 4px corner radius).
import { brighten, drawText, fillRoundedRect, strokeRoundedRect } from './compact-slider.js';

const clamp = (value, low, high) => Math.max(low, Math.min(high, value));

function contextFor(canvas, width, height, visualScale) {
  const ratio = Math.min((globalThis.devicePixelRatio || 1) * visualScale, 3);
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

/** Port of manifold/ui/widgets/dropdown.lua with floating canvas listbox overlay. */
export function mountDropdown(element, spec = {}, overlayHost = null) {
  const host = overlayHost ?? document.body ?? element;
  element.classList?.add?.('mf-dropdown');

  const canvas = document.createElement('canvas');
  canvas.style.display = 'block';
  canvas.style.width = '100%';
  canvas.style.height = '100%';
  element.replaceChildren(canvas);
  element.tabIndex = 0;
  element.setAttribute('role', 'combobox');
  element.setAttribute('aria-haspopup', 'listbox');
  element.setAttribute('aria-expanded', 'false');
  const accessibleName =
    spec.label || (spec.id ? String(spec.id).replaceAll('_', ' ') : 'Dropdown');
  element.setAttribute('aria-label', accessibleName);

  const overlay = document.createElement('div');
  overlay.className = 'mf-dropdown-overlay';
  overlay.hidden = true;
  overlay.setAttribute('role', 'listbox');
  overlay.setAttribute('aria-label', `${accessibleName} options`);
  const overlayCanvas = document.createElement('canvas');
  overlayCanvas.style.display = 'block';
  overlayCanvas.style.width = '100%';
  overlayCanvas.style.height = '100%';
  overlay.append(overlayCanvas);
  host.append(overlay);

  let options = normalizeOptions(spec.options ?? []);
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
  let scrollRow = 0;
  let hoveredRow = -1;
  let opened = false;
  let hovered = false;
  let onChange = typeof spec.onChange === 'function' ? spec.onChange : () => {};
  const radius = spec.radius ?? 4;
  const maxRows = spec.maxVisibleRows ?? 10;
  let accent = spec.style?.colour ?? spec.colour ?? '#38bdf8';
  let background = spec.style?.bg ?? spec.bg ?? '#1e293b';
  let border = spec.style?.border ?? spec.border;
  const borderWidth = spec.style?.borderWidth ?? 1;
  const itemHeight = 26;

  const scaleOf = (target) => {
    const rect = target.getBoundingClientRect?.();
    if (!rect || !target.clientWidth) return 1;
    return rect.width / Math.max(1, target.clientWidth);
  };

  function paint() {
    const width = element.clientWidth || 160;
    const height = element.clientHeight || 28;
    if (!width || !height) return;
    const ctx = contextFor(canvas, width, height, scaleOf(element));
    const bg = hovered ? brighten(background, 12) : background;
    const borderColor = opened ? accent : (border ?? brighten(bg, 26));
    fillRoundedRect(ctx, 0.5, 0.5, width - 1, height - 1, radius, bg);
    strokeRoundedRect(ctx, 0.5, 0.5, width - 1, height - 1, radius, borderColor, borderWidth);

    const fontSize = Math.min(12, Math.max(10, Math.floor(height * 0.44)));
    let textX = 8;
    if (label) {
      ctx.font = `${fontSize}px system-ui, sans-serif`;
      const labelW = Math.min(
        Math.floor(width * 0.42),
        Math.ceil(ctx.measureText(label).width) + 10,
      );
      drawText(ctx, label, textX, 0, labelW, height, 0xff94a3b8, 'left', fontSize);
      textX += labelW;
    }
    const chosenText = options[selected]?.label ?? '---';
    drawText(
      ctx,
      chosenText,
      textX,
      0,
      Math.max(0, Math.floor(width - textX - 24)),
      height,
      0xffe2e8f0,
      'left',
      fontSize,
    );
    drawText(
      ctx,
      opened ? '▲' : '▼',
      Math.floor(width - 22),
      0,
      16,
      height,
      opened ? accent : 0xff94a3b8,
      'center',
      9,
    );
  }

  function paintOverlay() {
    if (!opened) return;
    const width = overlay.clientWidth || 200;
    const height = overlay.clientHeight || itemHeight + 4;
    const visibleRows = Math.max(1, Math.min(options.length, maxRows));
    const ctx = contextFor(overlayCanvas, width, height, scaleOf(overlay));
    fillRoundedRect(ctx, 0, 0, width, height, radius, '#141c2e');
    strokeRoundedRect(ctx, 0.5, 0.5, width - 1, height - 1, radius, border ?? '#475569', 1);

    const hasScroll = options.length > visibleRows;
    const scrollbarWidth = hasScroll ? 12 : 0;
    const textWidth = width - 20 - scrollbarWidth;
    for (let row = 0; row < visibleRows && scrollRow + row < options.length; row++) {
      const index = scrollRow + row;
      const opt = options[index];
      const y = 2 + row * itemHeight;
      const active = index === selected;
      const isHover = index === hoveredRow && !opt.disabled;
      if (active) {
        fillRoundedRect(
          ctx,
          2,
          y,
          Math.max(0, width - 4 - scrollbarWidth),
          itemHeight,
          3,
          '#26344d',
        );
      } else if (isHover) {
        fillRoundedRect(
          ctx,
          2,
          y,
          Math.max(0, width - 4 - scrollbarWidth),
          itemHeight,
          3,
          '#1e293b',
        );
      }
      const textCol = opt.disabled ? 0xff475569 : active ? accent : 0xffe2e8f0;
      drawText(ctx, opt.label, 10, y, Math.max(0, textWidth), itemHeight, textCol, 'left', 12);
    }

    if (hasScroll) {
      const trackX = width - scrollbarWidth - 3;
      const trackY = 3;
      const trackHeight = height - 6;
      const travel = Math.max(1, trackHeight - 4);
      const thumbHeight = Math.max(16, Math.floor((visibleRows / options.length) * travel));
      const maxScroll = Math.max(1, options.length - visibleRows);
      const thumbY = trackY + 2 + Math.floor(((travel - thumbHeight) * scrollRow) / maxScroll);
      fillRoundedRect(ctx, trackX, trackY, scrollbarWidth, trackHeight, 3, '#0f172a');
      fillRoundedRect(
        ctx,
        trackX + 2,
        thumbY,
        Math.max(4, scrollbarWidth - 4),
        thumbHeight,
        2,
        accent,
      );
    }
  }

  function close() {
    if (!opened) return;
    opened = false;
    hoveredRow = -1;
    overlay.hidden = true;
    element.setAttribute('aria-expanded', 'false');
    paint();
  }

  function open() {
    if (!options.length) return;
    opened = true;
    const visibleRows = Math.max(1, Math.min(options.length, maxRows));
    const rect = element.getBoundingClientRect?.() ?? {
      left: 0,
      top: 0,
      bottom: 28,
      width: 200,
    };
    const width = Math.max(180, Math.round(rect.width || element.clientWidth || 200));
    const height = visibleRows * itemHeight + 4;
    const maxScroll = Math.max(0, options.length - visibleRows);
    if (selected < scrollRow) scrollRow = selected;
    if (selected >= scrollRow + visibleRows) scrollRow = selected - visibleRows + 1;
    scrollRow = clamp(scrollRow, 0, maxScroll);

    const vw = globalThis.innerWidth || 1280;
    const vh = globalThis.innerHeight || 800;
    const left = clamp(Math.round(rect.left), 4, Math.max(4, vw - width - 4));
    let top = Math.round(rect.bottom + 2);
    if (top + height > vh - 4) top = Math.max(4, Math.round(rect.top - height - 2));

    Object.assign(overlay.style, {
      position: 'fixed',
      left: `${left}px`,
      top: `${top}px`,
      width: `${width}px`,
      height: `${height}px`,
      zIndex: '9999',
    });
    overlay.hidden = false;
    element.setAttribute('aria-expanded', 'true');
    paint();
    paintOverlay();
  }

  function setSelected(index, emit = false) {
    const next = clamp(Math.floor(Number(index)), 0, Math.max(0, options.length - 1));
    if (!Number.isFinite(next) || !options[next] || options[next].disabled) return;
    const changed = selected !== next;
    selected = next;
    element.dataset.value = String(options[selected].value);
    element.dataset.selectedIndex = String(selected);
    element.setAttribute('aria-valuetext', options[selected].label);
    paint();
    if (opened) paintOverlay();
    if (emit && changed) onChange(options[selected].value, selected);
  }

  function setValue(nextVal, emit = false) {
    const idx = options.findIndex(
      (o) => o.value === nextVal || String(o.value) === String(nextVal),
    );
    if (idx >= 0) setSelected(idx, emit);
  }

  element.addEventListener('click', () => (opened ? close() : open()));
  element.addEventListener('pointerenter', () => {
    hovered = true;
    paint();
  });
  element.addEventListener('pointerleave', () => {
    hovered = false;
    paint();
  });
  overlay.addEventListener('pointermove', (event) => {
    const bounds = overlay.getBoundingClientRect();
    const y = (event.clientY - bounds.top) / scaleOf(overlay);
    const row = Math.floor((y - 2) / itemHeight);
    const idx = row >= 0 && row < Math.min(options.length, maxRows) ? scrollRow + row : -1;
    if (idx !== hoveredRow) {
      hoveredRow = idx;
      paintOverlay();
    }
  });
  overlay.addEventListener('pointerdown', (event) => {
    const bounds = overlay.getBoundingClientRect();
    const y = (event.clientY - bounds.top) / scaleOf(overlay);
    const row = Math.floor((y - 2) / itemHeight);
    if (row >= 0 && row < Math.min(options.length, maxRows)) {
      setSelected(scrollRow + row, true);
    }
    close();
    event.preventDefault();
  });
  overlay.addEventListener(
    'wheel',
    (event) => {
      const rows = Math.max(1, Math.min(options.length, maxRows));
      scrollRow = clamp(scrollRow + Math.sign(event.deltaY), 0, Math.max(0, options.length - rows));
      paintOverlay();
      event.preventDefault();
    },
    { passive: false },
  );
  element.addEventListener('keydown', (event) => {
    if (event.key === 'Escape') close();
    else if (event.key === 'Enter' || event.key === ' ') opened ? close() : open();
    else if (event.key === 'Home') setSelected(0, true);
    else if (event.key === 'End') setSelected(options.length - 1, true);
    else if (event.key === 'ArrowDown') setSelected(selected + 1, true);
    else if (event.key === 'ArrowUp') setSelected(selected - 1, true);
    else return;
    event.preventDefault();
  });

  const closeOnOutsidePointer = (event) => {
    if (opened && !element.contains?.(event.target) && !overlay.contains?.(event.target)) close();
  };
  document.addEventListener?.('pointerdown', closeOnOutsidePointer);

  const resizeObserver =
    typeof globalThis.ResizeObserver === 'function'
      ? new globalThis.ResizeObserver(() => paint())
      : null;
  resizeObserver?.observe(element);

  element.dataset.value = String(options[selected]?.value ?? '');
  element.dataset.selectedIndex = String(selected);
  element.dataset.optionCount = String(options.length);
  element.setAttribute('aria-valuetext', options[selected]?.label ?? '---');
  paint();
  if (typeof globalThis.requestAnimationFrame === 'function') {
    globalThis.requestAnimationFrame(() => paint());
  }

  return {
    element,
    paint,
    getValue: () => options[selected]?.value,
    getSelected: () => selected,
    setValue,
    setSelected,
    setLabel(next) {
      label = String(next ?? '');
      paint();
    },
    setOptions(next) {
      options = normalizeOptions(next);
      selected = clamp(selected, 0, Math.max(0, options.length - 1));
      element.dataset.optionCount = String(options.length);
      paint();
      if (opened) paintOverlay();
    },
    setStyle(next = {}) {
      if (next.colour) accent = next.colour;
      if (next.bg) background = next.bg;
      if (next.border !== undefined) border = next.border;
      paint();
    },
    onChange(cb) {
      onChange = typeof cb === 'function' ? cb : () => {};
    },
    destroy() {
      close();
      resizeObserver?.disconnect();
      document.removeEventListener?.('pointerdown', closeOnOutsidePointer);
      overlay.remove();
      element.replaceChildren();
    },
  };
}
