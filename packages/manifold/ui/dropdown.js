// @ts-self-types="./dropdown.d.ts"
// Direct browser port of manifold/ui/widgets/dropdown.lua's retained main and
// overlay display lists, driven live by Manifold ThemeTokens.
import { drawText, fillRoundedRect, strokeRoundedRect } from './compact-slider.js';
import {
  contrastInk,
  finishMount,
  observeResize,
  onThemeChange,
  resolveScopeAccent,
  resolveSurfaceInk,
  resolveTheme,
} from './theme.js';
import { getSharedAnnouncer } from './a11y.js';
import { enableTouchSurface } from './touch-drag.js';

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
  enableTouchSurface(element);

  const canvas = document.createElement('canvas');
  canvas.style.display = 'block';
  canvas.style.width = '100%';
  canvas.style.height = '100%';
  enableTouchSurface(canvas);
  element.replaceChildren(canvas);
  element.tabIndex = 0;
  element.setAttribute('role', 'combobox');
  element.setAttribute('aria-haspopup', 'listbox');
  element.setAttribute('aria-expanded', 'false');
  const accessibleName =
    spec.label || (spec.id ? String(spec.id).replaceAll('_', ' ') : 'Dropdown');
  element.setAttribute('aria-label', accessibleName);

  const listboxId = `mf-dd-${Math.random().toString(36).slice(2, 9)}`;
  element.setAttribute('aria-controls', listboxId);

  const overlay = document.createElement('div');
  overlay.id = listboxId;
  overlay.className = 'mf-dropdown-overlay';
  overlay.hidden = true;
  overlay.tabIndex = -1;
  overlay.setAttribute('role', 'listbox');
  overlay.setAttribute('aria-modal', 'true');
  overlay.setAttribute('aria-label', `${accessibleName} options`);
  enableTouchSurface(overlay);
  const overlayCanvas = document.createElement('canvas');
  overlayCanvas.style.display = 'block';
  overlayCanvas.style.width = '100%';
  overlayCanvas.style.height = '100%';
  enableTouchSurface(overlayCanvas);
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
  const explicitRadius = spec.radius;
  const maxRows = spec.maxVisibleRows ?? 10;
  let accentOverride = spec.style?.colour ?? spec.colour ?? null;
  let backgroundOverride = spec.style?.bg ?? spec.bg ?? null;
  let borderOverride = spec.style?.border ?? spec.border ?? null;
  const borderWidth = spec.style?.borderWidth ?? 1;
  const itemHeight = 24;

  const scaleOf = (target) => {
    const rect = target.getBoundingClientRect?.();
    if (!rect || !target.clientWidth) return 1;
    return rect.width / Math.max(1, target.clientWidth);
  };

  function paint() {
    const width = element.clientWidth || 160;
    const height = element.clientHeight || 24;
    if (!width || !height) return;
    const theme = resolveTheme(element);
    const surfaceInk = resolveSurfaceInk(element, theme);
    const scopeAccent = resolveScopeAccent(element, theme);
    const hasScopedAccent =
      scopeAccent.palette !== null ||
      scopeAccent.colour.toLowerCase() !== String(theme.accent).toLowerCase();
    const radius = explicitRadius ?? theme.radii.control;
    const accent = accentOverride ?? (hasScopedAccent ? scopeAccent.colour : surfaceInk.accent);
    const inWellContext = surfaceInk.surface === 'well';
    const onWell = !backgroundOverride && !hovered && !inWellContext;
    const bg =
      backgroundOverride ??
      (inWellContext
        ? hovered
          ? surfaceInk.capHover
          : surfaceInk.cap
        : hovered
          ? surfaceInk.capHover
          : theme.surfaces.well);
    const inkText = onWell ? (theme.ink.wellText ?? surfaceInk.text) : surfaceInk.text;
    const inkMuted = onWell ? (theme.ink.wellMuted ?? surfaceInk.muted) : surfaceInk.muted;
    const inkAccent =
      accentOverride ??
      (hasScopedAccent
        ? scopeAccent.colour
        : onWell
          ? (theme.ink.wellAccent ?? surfaceInk.accent)
          : surfaceInk.accent);
    const borderColor = opened
      ? accent
      : (borderOverride ??
        (inWellContext
          ? hovered
            ? accent
            : surfaceInk.border
          : hovered
            ? theme.surfaces.borderStrong
            : surfaceInk.border));
    const ctx = contextFor(canvas, width, height, scaleOf(element));
    fillRoundedRect(ctx, 0.5, 0.5, width - 1, height - 1, radius, bg);
    strokeRoundedRect(ctx, 0.5, 0.5, width - 1, height - 1, radius, borderColor, borderWidth);

    const fontSize = Math.min(11.5, Math.max(9.5, Math.floor(height * 0.45)));
    let textX = 7;
    if (label) {
      ctx.font = `${fontSize}px ${theme.typography.ui}`;
      const labelW = Math.min(
        Math.floor(width * 0.44),
        Math.ceil(ctx.measureText(label).width) + 10,
      );
      drawText(ctx, label, textX, 0, labelW, height, inkMuted, 'left', fontSize);
      textX += labelW;
    }
    const chosenText = options[selected]?.label ?? '---';
    drawText(
      ctx,
      chosenText,
      textX,
      0,
      Math.max(0, Math.floor(width - textX - 20)),
      height,
      inkText,
      'left',
      fontSize,
    );
    drawText(
      ctx,
      opened ? '▲' : '▼',
      Math.floor(width - 20),
      0,
      15,
      height,
      opened ? inkAccent : inkMuted,
      'center',
      8.5,
    );
  }

  function scrollbarMetrics(width, height, visibleRows) {
    const hasScroll = options.length > visibleRows;
    const scrollbarWidth = hasScroll ? 10 : 0;
    const trackX = width - scrollbarWidth - 2;
    const trackY = 3;
    const trackHeight = Math.max(1, height - 6);
    const travel = Math.max(1, trackHeight - 4);
    const thumbHeight = hasScroll
      ? Math.max(14, Math.floor((visibleRows / options.length) * travel))
      : 0;
    const maxScroll = Math.max(0, options.length - visibleRows);
    const thumbTravel = Math.max(1, travel - thumbHeight);
    const thumbY =
      trackY + 2 + (maxScroll > 0 ? Math.floor((thumbTravel * scrollRow) / maxScroll) : 0);
    return {
      hasScroll,
      scrollbarWidth,
      trackX,
      trackY,
      trackHeight,
      travel,
      thumbHeight,
      thumbTravel,
      thumbY,
      maxScroll,
    };
  }

  function paintOverlay() {
    if (!opened) return;
    const theme = resolveTheme(element);
    const scopeAccent = resolveScopeAccent(element, theme);
    const hasScopedAccent =
      scopeAccent.palette !== null ||
      scopeAccent.colour.toLowerCase() !== String(theme.accent).toLowerCase();
    const radius = explicitRadius ?? theme.radii.control;
    const accent = accentOverride ?? scopeAccent.colour;
    const activeInk = accentOverride
      ? contrastInk(accent, theme)
      : hasScopedAccent
        ? scopeAccent.ink
        : theme.ink.accentInk;
    const width = overlay.clientWidth || 200;
    const height = overlay.clientHeight || itemHeight + 4;
    const visibleRows = Math.max(1, Math.min(options.length, maxRows));
    const ctx = contextFor(overlayCanvas, width, height, scaleOf(overlay));
    fillRoundedRect(ctx, 0, 0, width, height, radius, theme.surfaces.panel);
    strokeRoundedRect(
      ctx,
      0.5,
      0.5,
      width - 1,
      height - 1,
      radius,
      borderOverride ?? theme.surfaces.borderStrong,
      1,
    );

    const sb = scrollbarMetrics(width, height, visibleRows);
    const textWidth = width - 18 - sb.scrollbarWidth;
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
          Math.max(0, width - 4 - sb.scrollbarWidth),
          itemHeight,
          Math.max(0, radius - 0.5),
          accent,
        );
      } else if (isHover) {
        fillRoundedRect(
          ctx,
          2,
          y,
          Math.max(0, width - 4 - sb.scrollbarWidth),
          itemHeight,
          Math.max(0, radius - 0.5),
          theme.surfaces.controlHover,
        );
      }
      const textCol = opt.disabled ? theme.ink.dim : active ? activeInk : theme.ink.text;
      drawText(ctx, opt.label, 9, y, Math.max(0, textWidth), itemHeight, textCol, 'left', 11.5);
    }

    if (sb.hasScroll) {
      fillRoundedRect(
        ctx,
        sb.trackX,
        sb.trackY,
        sb.scrollbarWidth,
        sb.trackHeight,
        radius,
        theme.surfaces.well,
      );
      fillRoundedRect(
        ctx,
        sb.trackX + 2,
        sb.thumbY,
        Math.max(4, sb.scrollbarWidth - 4),
        sb.thumbHeight,
        radius,
        accent,
      );
    }
  }

  function close(restoreFocus = false) {
    if (!opened) return;
    opened = false;
    hoveredRow = -1;
    overlay.hidden = true;
    element.setAttribute('aria-expanded', 'false');
    paint();
    if (restoreFocus) {
      element.focus?.({ preventScroll: true });
    }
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
    hoveredRow = selected;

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
    overlay.focus?.({ preventScroll: true });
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
    if (emit && changed) {
      getSharedAnnouncer(element).announce(
        `${label ? `${label}: ` : ''}${options[selected].label}`,
      );
      onChange(options[selected].value, selected);
    }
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
  let overlayPointerId = null;
  let overlayPointerType = 'mouse';
  let overlayDownY = 0;
  let overlayStartScroll = 0;
  let overlayDragScrolled = false;
  let overlayScrollbarDrag = false;
  let scrollbarGrabOffset = 0;

  const localOverlayPoint = (clientX, clientY) => {
    const bounds = overlay.getBoundingClientRect();
    const s = scaleOf(overlay);
    return {
      x: (clientX - bounds.left) / s,
      y: (clientY - bounds.top) / s,
    };
  };

  const rowAtClientY = (clientY) => {
    const bounds = overlay.getBoundingClientRect();
    const y = (clientY - bounds.top) / scaleOf(overlay);
    return Math.floor((y - 2) / itemHeight);
  };

  const scrollToThumbY = (localY, sb) => {
    if (sb.maxScroll <= 0) return;
    const trackTop = sb.trackY + 2;
    const rawThumbY = localY - scrollbarGrabOffset;
    const frac = clamp((rawThumbY - trackTop) / sb.thumbTravel, 0, 1);
    scrollRow = clamp(Math.round(frac * sb.maxScroll), 0, sb.maxScroll);
    paintOverlay();
  };

  overlay.addEventListener('pointerdown', (event) => {
    if (event.isPrimary === false) return;
    if (event.pointerType === 'mouse' && event.button !== undefined && event.button !== 0) return;
    event.preventDefault();
    overlayPointerId = event.pointerId;
    overlayPointerType = event.pointerType || 'mouse';
    overlayDownY = event.clientY;
    overlayStartScroll = scrollRow;
    overlayDragScrolled = false;
    overlayScrollbarDrag = false;
    try {
      overlay.setPointerCapture?.(event.pointerId);
    } catch {}
    const width = overlay.clientWidth || 200;
    const height = overlay.clientHeight || itemHeight + 4;
    const visibleRows = Math.max(1, Math.min(options.length, maxRows));
    const sb = scrollbarMetrics(width, height, visibleRows);
    const pt = localOverlayPoint(event.clientX, event.clientY);
    if (sb.hasScroll && pt.x >= sb.trackX - 2) {
      overlayScrollbarDrag = true;
      overlayDragScrolled = true;
      if (pt.y >= sb.thumbY && pt.y <= sb.thumbY + sb.thumbHeight) {
        scrollbarGrabOffset = pt.y - sb.thumbY;
      } else {
        scrollbarGrabOffset = sb.thumbHeight / 2;
        scrollToThumbY(pt.y, sb);
      }
      return;
    }
    const row = Math.floor((pt.y - 2) / itemHeight);
    const idx = row >= 0 && row < visibleRows ? scrollRow + row : -1;
    if (idx !== hoveredRow) {
      hoveredRow = idx;
      paintOverlay();
    }
  });
  overlay.addEventListener('pointermove', (event) => {
    if (overlayPointerId !== null && event.pointerId === overlayPointerId) {
      event.preventDefault();
      const width = overlay.clientWidth || 200;
      const height = overlay.clientHeight || itemHeight + 4;
      const rows = Math.max(1, Math.min(options.length, maxRows));
      if (overlayScrollbarDrag) {
        const sb = scrollbarMetrics(width, height, rows);
        const pt = localOverlayPoint(event.clientX, event.clientY);
        scrollToThumbY(pt.y, sb);
        return;
      }
      const dy = event.clientY - overlayDownY;
      const maxScroll = Math.max(0, options.length - rows);
      // Restrict content drag-scroll to touch/pen so desktop mouse clicks with
      // minor pointer drift still select the hovered option reliably.
      if (overlayPointerType !== 'mouse' && maxScroll > 0 && Math.abs(dy) > 6) {
        overlayDragScrolled = true;
        scrollRow = clamp(overlayStartScroll - Math.round(dy / itemHeight), 0, maxScroll);
        paintOverlay();
        return;
      }
    }
    const row = rowAtClientY(event.clientY);
    const idx = row >= 0 && row < Math.min(options.length, maxRows) ? scrollRow + row : -1;
    if (idx !== hoveredRow) {
      hoveredRow = idx;
      paintOverlay();
    }
  });
  const finishOverlayPointer = (event, cancelled) => {
    if (overlayPointerId === null || event.pointerId !== overlayPointerId) return;
    const wasScroll = overlayDragScrolled || overlayScrollbarDrag;
    overlayPointerId = null;
    overlayDragScrolled = false;
    overlayScrollbarDrag = false;
    try {
      if (overlay.hasPointerCapture?.(event.pointerId)) {
        overlay.releasePointerCapture(event.pointerId);
      }
    } catch {}
    if (cancelled || wasScroll) return;
    const row = rowAtClientY(event.clientY);
    if (row >= 0 && row < Math.min(options.length, maxRows)) {
      setSelected(scrollRow + row, true);
    }
    close(true);
  };
  overlay.addEventListener('pointerup', (event) => finishOverlayPointer(event, false));
  overlay.addEventListener('pointercancel', (event) => finishOverlayPointer(event, true));
  overlay.addEventListener('lostpointercapture', (event) => finishOverlayPointer(event, true));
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

  const handleKeyNavigation = (event) => {
    if (event.key === 'Escape') {
      if (opened) {
        event.preventDefault();
        event.stopPropagation();
        close(true);
      }
      return;
    }
    if (event.key === 'Tab' && opened) {
      // Trap Tab inside the modal listbox overlay while open.
      event.preventDefault();
      overlay.focus?.({ preventScroll: true });
      return;
    }
    if (event.key === 'Enter' || event.key === ' ') {
      event.preventDefault();
      if (opened) {
        if (hoveredRow >= 0 && hoveredRow < options.length) {
          setSelected(hoveredRow, true);
        }
        close(true);
      } else {
        open();
      }
      return;
    }
    const moveTo = (idx) => {
      const next = clamp(idx, 0, Math.max(0, options.length - 1));
      if (opened) {
        hoveredRow = next;
        const rows = Math.max(1, Math.min(options.length, maxRows));
        if (hoveredRow < scrollRow) scrollRow = hoveredRow;
        if (hoveredRow >= scrollRow + rows) scrollRow = hoveredRow - rows + 1;
        setSelected(next, true);
        paintOverlay();
      } else {
        setSelected(next, true);
      }
    };
    if (event.key === 'ArrowDown' && event.altKey && !opened) {
      event.preventDefault();
      open();
      return;
    }
    if (event.key === 'Home') moveTo(0);
    else if (event.key === 'End') moveTo(options.length - 1);
    else if (event.key === 'ArrowDown' || (!opened && event.key === 'ArrowRight'))
      moveTo((opened && hoveredRow >= 0 ? hoveredRow : selected) + 1);
    else if (event.key === 'ArrowUp' || (!opened && event.key === 'ArrowLeft'))
      moveTo((opened && hoveredRow >= 0 ? hoveredRow : selected) - 1);
    else if (
      !event.ctrlKey &&
      !event.metaKey &&
      !event.altKey &&
      event.key.length === 1 &&
      /\S/.test(event.key) &&
      options.length
    ) {
      const ch = event.key.toLowerCase();
      const base = opened && hoveredRow >= 0 ? hoveredRow : selected;
      let hit = -1;
      for (let off = 1; off <= options.length; off++) {
        const idx = (Math.max(0, base) + off) % options.length;
        if (options[idx].label.toLowerCase().startsWith(ch)) {
          hit = idx;
          break;
        }
      }
      if (hit < 0) return;
      moveTo(hit);
    } else return;
    event.preventDefault();
  };
  element.addEventListener('keydown', handleKeyNavigation);
  overlay.addEventListener('keydown', handleKeyNavigation);

  const closeOnOutsidePointer = (event) => {
    if (opened && !element.contains?.(event.target) && !overlay.contains?.(event.target)) close();
  };
  document.addEventListener?.('pointerdown', closeOnOutsidePointer);

  let disposed = false;
  const safePaint = () => {
    if (!disposed) paint();
  };
  const stopResize = observeResize(element, safePaint);

  element.dataset.value = String(options[selected]?.value ?? '');
  element.dataset.selectedIndex = String(selected);
  element.dataset.optionCount = String(options.length);
  element.setAttribute('aria-valuetext', options[selected]?.label ?? '---');
  const unsubTheme = onThemeChange(() => {
    if (disposed) return;
    paint();
    if (opened) paintOverlay();
  });
  paint();
  let initRafId = null;
  if (typeof globalThis.requestAnimationFrame === 'function') {
    initRafId = globalThis.requestAnimationFrame(() => {
      initRafId = null;
      safePaint();
    });
  }

  return finishMount(
    {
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
        if (next.colour !== undefined) accentOverride = next.colour;
        if (next.bg !== undefined) backgroundOverride = next.bg;
        if (next.border !== undefined) borderOverride = next.border;
        paint();
      },
      onChange(cb) {
        onChange = typeof cb === 'function' ? cb : () => {};
      },
      destroy() {
        disposed = true;
        if (initRafId !== null && typeof globalThis.cancelAnimationFrame === 'function') {
          globalThis.cancelAnimationFrame(initRafId);
          initRafId = null;
        }
        close();
        unsubTheme();
        stopResize();
        document.removeEventListener?.('pointerdown', closeOnOutsidePointer);
        overlay.remove();
        element.replaceChildren();
      },
    },
    spec,
  );
}
