// @ts-self-types="./dropdown.d.ts"
// Pure DOM + inline SVG trigger backed by the shared lazy listbox primitive.
// Styling cascades through `--mf-*` CSS tokens across all Manifold themes.
import { finishMount, onThemeChange } from './theme.js';
import { getSharedAnnouncer } from './a11y.js';
import {
  applyControlPalette,
  createDomListbox,
  ensureDomControlStyles,
  svgEl,
} from './dom-primitives.js';
import { enableTouchSurface } from './touch-drag.js';
import { createWheelController } from './wheel-control.js';

const clamp = (value, low, high) => Math.max(low, Math.min(high, value));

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

function setAttrIfChanged(element, name, value) {
  const next = String(value);
  if (element.getAttribute?.(name) !== next) {
    element.setAttribute?.(name, next);
  }
}

function setDatasetIfChanged(element, key, value) {
  if (!element.dataset) return;
  const next = String(value);
  if (element.dataset[key] !== next) {
    element.dataset[key] = next;
  }
}

/** Port of manifold/ui/widgets/dropdown.lua with pure DOM trigger + lazy listbox. */
export function mountDropdown(element, spec = {}, overlayHost = null) {
  const doc = element.ownerDocument ?? globalThis.document ?? null;
  const host = overlayHost ?? doc?.body ?? element;
  if (doc) ensureDomControlStyles(doc);
  element.classList?.add?.('mf-dropdown');
  enableTouchSurface(element);

  element.tabIndex = 0;
  element.setAttribute('role', 'combobox');
  element.setAttribute('aria-haspopup', 'listbox');
  element.setAttribute('aria-expanded', 'false');
  const accessibleName =
    spec.label || (spec.id ? String(spec.id).replaceAll('_', ' ') : 'Dropdown');
  element.setAttribute('aria-label', accessibleName);

  const listboxId = `mf-dd-${Math.random().toString(36).slice(2, 9)}`;
  element.setAttribute('aria-controls', listboxId);

  const textEl = doc.createElement('span');
  textEl.className = 'mf-dropdown-text';
  const chevronSvg = svgEl(
    'svg',
    {
      class: 'mf-dropdown-chevron',
      viewBox: '0 0 10 10',
      'aria-hidden': 'true',
      focusable: 'false',
    },
    doc,
  );
  const chevronPath = svgEl(
    'path',
    {
      d: 'M 2 3.5 L 5 6.5 L 8 3.5',
      fill: 'none',
      stroke: 'currentColor',
      'stroke-width': '1.5',
      'stroke-linecap': 'round',
      'stroke-linejoin': 'round',
    },
    doc,
  );
  chevronSvg.append?.(chevronPath);
  element.replaceChildren(textEl, chevronSvg);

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
  let opened = false;
  let trackedHovered = selected;
  let onChange = typeof spec.onChange === 'function' ? spec.onChange : () => {};
  const maxRows = spec.maxVisibleRows ?? 10;
  const itemHeight = 24;

  let accentOverride = spec.style?.colour ?? spec.color ?? spec.colour ?? null;
  let backgroundOverride = spec.style?.bg ?? spec.bg ?? null;
  let borderOverride = spec.style?.border ?? spec.border ?? null;
  let explicitRadius = spec.style?.radius ?? spec.radius ?? null;
  let paletteKey = spec.style?.palette ?? spec.palette ?? null;

  function currentDisplayText() {
    return options[selected]?.label ?? (label || '---');
  }

  function applyVisualStyle() {
    if (!element.style) return;
    const style = element.style;
    const setOrRemove = (prop, value, format = String) => {
      if (value !== null && value !== undefined && String(value) !== '') {
        style.setProperty?.(prop, format(value));
      } else {
        style.removeProperty?.(prop);
      }
    };
    setOrRemove('--mc-bg', backgroundOverride);
    setOrRemove('--mc-border', borderOverride);
    if (explicitRadius !== null && explicitRadius !== undefined && String(explicitRadius) !== '') {
      const radiusValue =
        typeof explicitRadius === 'number' ? `${explicitRadius}px` : String(explicitRadius);
      style.setProperty?.('--mf-radius-control', radiusValue);
    } else {
      style.removeProperty?.('--mf-radius-control');
    }
    if (!paletteKey) element.removeAttribute?.('data-mf-palette');
    applyControlPalette(element, { palette: paletteKey, colour: accentOverride });
  }

  applyVisualStyle();

  function paint() {
    if (disposed) return;
    const nextText = currentDisplayText();
    if (textEl.textContent !== nextText) textEl.textContent = nextText;
    setDatasetIfChanged(element, 'value', options[selected]?.value ?? '');
    setDatasetIfChanged(element, 'selectedIndex', selected);
    setDatasetIfChanged(element, 'optionCount', options.length);
    setAttrIfChanged(element, 'aria-valuetext', options[selected]?.label ?? '---');
  }

  const findOverlay = () => {
    try {
      const byId = doc?.getElementById?.(listboxId);
      if (byId) return byId;
    } catch {}
    return host?.querySelector?.(`#${listboxId}`) ?? doc?.querySelector?.(`#${listboxId}`) ?? null;
  };

  const overlayOptionButtons = () => {
    const overlay = findOverlay();
    if (!overlay || typeof overlay.querySelectorAll !== 'function') return null;
    return overlay.querySelectorAll('.mf-dropdown-option');
  };

  function currentHoveredIndex() {
    const buttons = overlayOptionButtons();
    if (buttons) {
      for (let i = 0; i < buttons.length; i++) {
        if (buttons[i].classList?.contains?.('is-hovered')) return i;
      }
    }
    return trackedHovered;
  }

  function syncOverlaySelection() {
    const buttons = overlayOptionButtons();
    if (!buttons) return;
    for (let i = 0; i < buttons.length; i++) {
      const isSelected = i === selected;
      buttons[i].classList?.toggle?.('is-selected', isSelected);
      setAttrIfChanged(buttons[i], 'aria-selected', isSelected ? 'true' : 'false');
    }
  }

  function focusOverlay() {
    const overlay = findOverlay();
    overlay?.focus?.({ preventScroll: true });
  }

  const listbox = createDomListbox({
    doc,
    host,
    anchor: element,
    listboxId,
    ariaLabel: `${accessibleName} options`,
    maxVisibleRows: maxRows,
    itemHeight,
    getOptions: () => options,
    getSelected: () => selected,
    onSelect(index) {
      setSelected(index, true);
    },
    onClose() {
      opened = false;
      trackedHovered = -1;
      element.classList?.remove?.('is-open');
      element.setAttribute('aria-expanded', 'false');
    },
  });

  function close(restoreFocus = false) {
    if (!opened && !listbox.isOpen()) return;
    listbox.close();
    opened = false;
    trackedHovered = -1;
    element.classList?.remove?.('is-open');
    if (restoreFocus) {
      element.focus?.({ preventScroll: true });
    }
  }

  function open() {
    if (disposed || !options.length) return;
    if (opened) return;
    listbox.open();
    if (!listbox.isOpen()) return;
    opened = true;
    trackedHovered = selected;
    element.classList?.add?.('is-open');
    element.setAttribute('aria-expanded', 'true');
    const overlay = findOverlay();
    if (overlay) {
      overlay.setAttribute?.('aria-modal', 'true');
      overlay.focus?.({ preventScroll: true });
    }
  }

  function refreshOpenListbox() {
    if (!opened) return;
    if (!options.length) {
      close();
      return;
    }
    listbox.refresh();
    if (listbox.isOpen()) {
      opened = true;
      trackedHovered = selected;
      element.classList?.add?.('is-open');
      element.setAttribute('aria-expanded', 'true');
      const overlay = findOverlay();
      if (overlay) {
        overlay.setAttribute?.('aria-modal', 'true');
        overlay.focus?.({ preventScroll: true });
      }
    }
  }

  function setSelected(index, emit = false) {
    const numeric = Math.floor(Number(index));
    if (!Number.isFinite(numeric) || !options.length) return;
    const next = clamp(numeric, 0, options.length - 1);
    if (!options[next] || options[next].disabled) return;
    const changed = selected !== next;
    selected = next;
    paint();
    if (opened) {
      trackedHovered = selected;
      syncOverlaySelection();
    }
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

  function firstEnabledIndex() {
    for (let i = 0; i < options.length; i++) {
      if (!options[i].disabled) return i;
    }
    return -1;
  }

  function lastEnabledIndex() {
    for (let i = options.length - 1; i >= 0; i--) {
      if (!options[i].disabled) return i;
    }
    return -1;
  }

  function closedStep(delta) {
    const start = Number.isFinite(selected) ? selected : 0;
    for (let idx = start + delta; idx >= 0 && idx < options.length; idx += delta) {
      if (!options[idx].disabled) {
        setSelected(idx, true);
        return;
      }
    }
  }

  function wrappedEnabledStep(from, delta) {
    if (!options.length) return from;
    const start = clamp(Math.floor(Number(from) || 0), 0, options.length - 1);
    for (let step = 1; step <= options.length; step++) {
      const idx = (start + delta * step + options.length * step) % options.length;
      if (!options[idx].disabled) return idx;
    }
    return start;
  }

  function moveHoverTo(target) {
    if (target < 0 || target >= options.length) return;
    const current = currentHoveredIndex();
    const delta = target - current;
    listbox.moveHover(delta);
    trackedHovered = target;
  }

  element.addEventListener('click', () => {
    if (disposed) return;
    if (opened) close();
    else open();
  });

  const handleKeyNavigation = (event) => {
    if (disposed) return;
    if (event.key === 'Escape') {
      if (opened) {
        event.preventDefault?.();
        event.stopPropagation?.();
        close(true);
      }
      return;
    }
    if (event.key === 'Tab' && opened) {
      event.preventDefault?.();
      focusOverlay();
      return;
    }
    if (event.key === 'Enter' || event.key === ' ') {
      event.preventDefault?.();
      if (opened) {
        listbox.commitHovered();
        if (opened) close();
        element.focus?.({ preventScroll: true });
      } else {
        open();
      }
      return;
    }
    if (event.key === 'ArrowDown' && event.altKey && !opened) {
      event.preventDefault?.();
      open();
      return;
    }

    let handled = false;

    if (event.key === 'Home' || event.key === 'End') {
      const target = event.key === 'Home' ? firstEnabledIndex() : lastEnabledIndex();
      if (target >= 0) {
        if (opened) moveHoverTo(target);
        else setSelected(target, true);
        handled = true;
      }
    } else if (event.key === 'ArrowDown' || (!opened && event.key === 'ArrowRight')) {
      if (opened) {
        const current = currentHoveredIndex();
        listbox.moveHover(1);
        trackedHovered = wrappedEnabledStep(current, 1);
        handled = true;
      } else if (options.length) {
        closedStep(1);
        handled = true;
      }
    } else if (event.key === 'ArrowUp' || (!opened && event.key === 'ArrowLeft')) {
      if (opened) {
        const current = currentHoveredIndex();
        listbox.moveHover(-1);
        trackedHovered = wrappedEnabledStep(current, -1);
        handled = true;
      } else if (options.length) {
        closedStep(-1);
        handled = true;
      }
    } else if (
      opened &&
      !event.ctrlKey &&
      !event.metaKey &&
      !event.altKey &&
      event.key.length === 1 &&
      /\S/.test(event.key) &&
      options.length
    ) {
      const ch = event.key.toLowerCase();
      const base = Math.max(0, currentHoveredIndex());
      let hit = -1;
      for (let off = 1; off <= options.length; off++) {
        const idx = (base + off) % options.length;
        if (!options[idx].disabled && options[idx].label.toLowerCase().startsWith(ch)) {
          hit = idx;
          break;
        }
      }
      if (hit >= 0) {
        moveHoverTo(hit);
        handled = true;
      }
    }

    if (handled) event.preventDefault?.();
  };
  element.addEventListener('keydown', handleKeyNavigation);

  const onDocumentKeyDown = (event) => {
    if (disposed || !opened) return;
    const target = event?.target;
    if (!target || target === element || element.contains?.(target)) return;
    const overlay = findOverlay();
    if (overlay && target !== overlay && !overlay.contains?.(target)) return;
    handleKeyNavigation(event);
  };
  doc?.addEventListener?.('keydown', onDocumentKeyDown);

  const detachWheel = createWheelController(element, {
    mode: spec.wheel ?? 'always',
    discrete: true,
    isDisabled: () => disposed || opened || !options.length,
    onStep: (steps) => {
      closedStep(steps < 0 ? 1 : -1);
    },
  });

  let disposed = false;
  paint();

  const unsubTheme = onThemeChange(() => {
    if (disposed) return;
    paint();
  });

  return finishMount(
    {
      element,
      paint,
      open,
      close,
      getValue: () => options[selected]?.value,
      getSelected: () => selected,
      getSelectedOption: () => options[selected] ?? null,
      setValue,
      setSelected,
      setLabel(next) {
        label = String(next ?? '');
        paint();
      },
      setOptions(next) {
        options = normalizeOptions(next);
        selected = clamp(selected, 0, Math.max(0, options.length - 1));
        paint();
        refreshOpenListbox();
      },
      setStyle(next = {}) {
        if (next.colour !== undefined) accentOverride = next.colour;
        if (next.color !== undefined) accentOverride = next.color;
        if (next.bg !== undefined) backgroundOverride = next.bg;
        if (next.border !== undefined) borderOverride = next.border;
        if (next.radius !== undefined) explicitRadius = next.radius;
        if (next.palette !== undefined) paletteKey = next.palette;
        applyVisualStyle();
        paint();
        if (opened) refreshOpenListbox();
      },
      onChange(cb) {
        onChange = typeof cb === 'function' ? cb : () => {};
      },
      destroy() {
        if (disposed) return;
        disposed = true;
        detachWheel();
        close();
        listbox.destroy();
        unsubTheme();
        doc?.removeEventListener?.('keydown', onDocumentKeyDown);
        element.replaceChildren();
      },
    },
    spec,
  );
}
