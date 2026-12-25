// @ts-self-types="./context-menu.d.ts"
// Theme-token-driven right-click context menu primitive for @shamanicarts/manifold/ui.
// Handles capture-phase binding over canvas controls, Linux-safe outside-click dismissal,
// viewport edge clamping, keyboard navigation, and inline action/toggle/chip/slider rows.

import { applyTheme, resolveTheme } from './theme.js';

const VIEWPORT_MARGIN = 8;

/** @type {WeakMap<Document, { close: () => void, element: HTMLElement }>} */
const activeMenus = new WeakMap();

function clamp(v, lo, hi) {
  return Math.max(lo, Math.min(hi, v));
}

function getDocument(node) {
  return node?.ownerDocument ?? globalThis.document ?? null;
}

function getWindow(doc) {
  return doc?.defaultView ?? globalThis.window ?? globalThis;
}

function clampPosition(menu, x, y, doc) {
  const win = getWindow(doc);
  const vw = Number(win?.innerWidth) || 1280;
  const vh = Number(win?.innerHeight) || 720;
  const rect = menu.getBoundingClientRect?.() ?? { width: 220, height: 180 };
  const w = rect.width || 220;
  const h = rect.height || 180;
  const left = clamp(
    Math.round(x),
    VIEWPORT_MARGIN,
    Math.max(VIEWPORT_MARGIN, vw - w - VIEWPORT_MARGIN),
  );
  const top = clamp(
    Math.round(y),
    VIEWPORT_MARGIN,
    Math.max(VIEWPORT_MARGIN, vh - h - VIEWPORT_MARGIN),
  );
  menu.style.left = `${left}px`;
  menu.style.top = `${top}px`;
}

function syncSubtreeTheme(menu, anchor, doc) {
  if (!anchor || !doc) return;
  const rootTheme = resolveTheme(doc.documentElement);
  const anchorTheme = resolveTheme(anchor);
  if (anchorTheme && rootTheme && anchorTheme.id !== rootTheme.id) {
    applyTheme(menu, anchorTheme);
  }
}

function defaultFormatSlider(value, min, max, bipolar) {
  if (bipolar && min === -1 && max === 1) {
    const pct = Math.round(value * 100);
    return `${pct >= 0 ? '+' : ''}${pct}%`;
  }
  if (min === 0 && max === 1) {
    return `${Math.round(value * 100)}%`;
  }
  const span = Math.abs(max - min);
  if (span >= 100) return String(Math.round(value));
  if (span >= 10) return value.toFixed(1);
  return value.toFixed(2);
}

/**
 * Close any currently open Manifold context menu in the given document.
 */
export function closeContextMenu(doc = globalThis.document) {
  if (!doc) return;
  const active = activeMenus.get(doc);
  if (active) active.close();
}

/**
 * Open a themed floating context menu at `(x, y)` (or anchored to `anchor`).
 * Returns a live handle supporting `update(nextSpec)`, `close()`, and `isOpen()`.
 */
export function openContextMenu(spec = {}) {
  const anchor = spec.anchor ?? null;
  const doc = getDocument(spec.mountTarget ?? anchor);
  if (!doc || typeof doc.createElement !== 'function') {
    return {
      element: null,
      update() {},
      close() {},
      isOpen: () => false,
    };
  }

  if (!spec.preserveExisting) {
    closeContextMenu(doc);
  }

  const win = getWindow(doc);
  const previousFocus = anchor ?? doc.activeElement ?? null;
  const mountTarget = spec.mountTarget ?? doc.body ?? doc.documentElement;

  const menu = doc.createElement('div');
  menu.className = 'mf-ctx-menu';
  if (spec.className) menu.classList.add(...String(spec.className).trim().split(/\s+/));
  menu.setAttribute('role', 'menu');
  menu.tabIndex = -1;
  if (spec.title) menu.setAttribute('aria-label', String(spec.title));
  if (Number.isFinite(spec.minWidth)) menu.style.minWidth = `${spec.minWidth}px`;
  if (Number.isFinite(spec.maxWidth)) menu.style.maxWidth = `${spec.maxWidth}px`;

  syncSubtreeTheme(menu, anchor, doc);

  let currentSpec = spec;
  let open = true;
  let anchorX = Number(spec.x);
  let anchorY = Number(spec.y);
  if (!Number.isFinite(anchorX) || !Number.isFinite(anchorY)) {
    const r = anchor?.getBoundingClientRect?.();
    anchorX = r ? r.left : VIEWPORT_MARGIN;
    anchorY = r ? r.bottom + 4 : VIEWPORT_MARGIN;
  }

  const handle = {
    element: menu,
    update(nextSpec) {
      if (!open || !nextSpec) return;
      currentSpec = { ...currentSpec, ...nextSpec };
      if (Number.isFinite(nextSpec.x)) anchorX = Number(nextSpec.x);
      if (Number.isFinite(nextSpec.y)) anchorY = Number(nextSpec.y);
      renderContents(currentSpec);
      clampPosition(menu, anchorX, anchorY, doc);
    },
    close,
    isOpen: () => open,
  };

  function focusableItems() {
    return Array.from(
      menu.querySelectorAll(
        'button:not([disabled]), [role="menuitem"]:not([aria-disabled="true"]), [role="menuitemcheckbox"]:not([aria-disabled="true"]), [role="slider"]',
      ),
    );
  }

  function renderContents(s) {
    menu.replaceChildren();
    if (s.title) {
      menu.setAttribute('aria-label', String(s.title));
      const head = doc.createElement('div');
      head.className = 'mf-ctx-head';
      const titleSpan = doc.createElement('span');
      titleSpan.className = 'mf-ctx-title';
      titleSpan.textContent = String(s.title);
      head.appendChild(titleSpan);
      if (s.subtitle) {
        const subSpan = doc.createElement('span');
        subSpan.className = 'mf-ctx-subtitle';
        subSpan.textContent = String(s.subtitle);
        head.appendChild(subSpan);
      }
      menu.appendChild(head);
    }

    const items = Array.isArray(s.items) ? s.items : [];
    for (const rawItem of items) {
      if (!rawItem) continue;
      const item = rawItem === '-' ? { kind: 'separator' } : rawItem;
      const kind = item.kind ?? 'action';

      if (kind === 'separator') {
        const sep = doc.createElement('div');
        sep.className = 'mf-ctx-sep';
        sep.setAttribute('role', 'separator');
        menu.appendChild(sep);
        continue;
      }

      if (kind === 'section') {
        const sec = doc.createElement('div');
        sec.className = 'mf-ctx-section';
        sec.textContent = String(item.label ?? '');
        menu.appendChild(sec);
        continue;
      }

      if (kind === 'action') {
        const btn = doc.createElement('button');
        btn.type = 'button';
        btn.className = 'mf-ctx-item';
        if (item.danger) btn.classList.add('mf-ctx-item--danger');
        if (item.active) btn.classList.add('mf-ctx-item--active');
        btn.setAttribute('role', 'menuitem');
        if (item.disabled) {
          btn.disabled = true;
          btn.setAttribute('aria-disabled', 'true');
        }
        const labelEl = doc.createElement('span');
        labelEl.className = 'mf-ctx-item-label';
        labelEl.textContent = String(item.label ?? '');
        btn.appendChild(labelEl);
        if (item.shortcut) {
          const kbd = doc.createElement('span');
          kbd.className = 'mf-ctx-shortcut';
          kbd.textContent = String(item.shortcut);
          btn.appendChild(kbd);
        }
        btn.addEventListener('click', (e) => {
          e.stopPropagation();
          if (item.disabled) return;
          const keepOpen = item.keepOpen === true;
          item.onSelect?.(handle, e);
          if (!keepOpen && open) close();
        });
        menu.appendChild(btn);
        continue;
      }

      if (kind === 'toggle') {
        let checked = Boolean(item.checked);
        const btn = doc.createElement('button');
        btn.type = 'button';
        btn.className = 'mf-ctx-item mf-ctx-toggle';
        btn.setAttribute('role', 'menuitemcheckbox');
        btn.setAttribute('aria-checked', String(checked));
        if (checked) btn.classList.add('mf-ctx-item--active');
        if (item.disabled) {
          btn.disabled = true;
          btn.setAttribute('aria-disabled', 'true');
        }

        const labelEl = doc.createElement('span');
        labelEl.className = 'mf-ctx-item-label';
        labelEl.textContent = String(item.label ?? '');

        const pill = doc.createElement('span');
        pill.className = 'mf-ctx-toggle-pill';
        pill.textContent = checked ? (item.onLabel ?? 'On') : (item.offLabel ?? 'Off');

        btn.append(labelEl, pill);
        btn.addEventListener('click', (e) => {
          e.stopPropagation();
          if (item.disabled) return;
          checked = !checked;
          btn.setAttribute('aria-checked', String(checked));
          btn.classList.toggle('mf-ctx-item--active', checked);
          pill.textContent = checked ? (item.onLabel ?? 'On') : (item.offLabel ?? 'Off');
          item.onChange?.(checked, handle, e);
          if (item.keepOpen === false && open) close();
        });
        menu.appendChild(btn);
        continue;
      }

      if (kind === 'chips') {
        const wrap = doc.createElement('div');
        wrap.className = 'mf-ctx-chips-wrap';
        if (item.label) {
          const lbl = doc.createElement('div');
          lbl.className = 'mf-ctx-section';
          lbl.textContent = String(item.label);
          wrap.appendChild(lbl);
        }
        const grid = doc.createElement('div');
        grid.className = 'mf-ctx-chips';
        const chips = Array.isArray(item.chips) ? item.chips : [];
        for (const chipSpec of chips) {
          if (!chipSpec) continue;
          const chip = doc.createElement('button');
          chip.type = 'button';
          chip.className = 'mf-ctx-chip';
          if (chipSpec.active) chip.classList.add('is-active');
          if (chipSpec.disabled) chip.disabled = true;
          const col = chipSpec.colour ?? chipSpec.color;
          if (col) chip.style.setProperty('--chip-accent', String(col));
          if (chipSpec.title) chip.title = String(chipSpec.title);
          chip.textContent = String(chipSpec.label ?? '');
          chip.addEventListener('click', (e) => {
            e.stopPropagation();
            if (chipSpec.disabled) return;
            chipSpec.onClick?.(chipSpec, handle, e);
            if (item.keepOpen === false && open) close();
          });
          grid.appendChild(chip);
        }
        wrap.appendChild(grid);
        menu.appendChild(wrap);
        continue;
      }

      if (kind === 'slider') {
        const min = Number.isFinite(item.min) ? Number(item.min) : -1;
        const max = Number.isFinite(item.max) ? Number(item.max) : 1;
        const step = Number(item.step) > 0 ? Number(item.step) : 0;
        const bipolar = item.bipolar ?? (min < 0 && max > 0);
        const defaultValue = Number.isFinite(item.defaultValue)
          ? clamp(Number(item.defaultValue), min, max)
          : bipolar
            ? clamp(0, min, max)
            : min;
        let val = clamp(Number(item.value ?? defaultValue), min, max);
        const col = item.colour ?? item.color ?? null;
        const fmt =
          typeof item.format === 'function'
            ? item.format
            : (v) => defaultFormatSlider(v, min, max, bipolar);

        const row = doc.createElement('div');
        row.className = 'mf-ctx-slider-row';
        if (item.disabled) row.classList.add('is-disabled');

        const top = doc.createElement('div');
        top.className = 'mf-ctx-slider-top';

        const nameWrap = doc.createElement('span');
        nameWrap.className = 'mf-ctx-slider-label';
        if (col) nameWrap.style.color = String(col);

        const labelSpan = doc.createElement('span');
        labelSpan.textContent = String(item.label ?? '');
        const valueSpan = doc.createElement('span');
        valueSpan.className = 'mf-ctx-slider-value';
        nameWrap.append(labelSpan, valueSpan);
        top.appendChild(nameWrap);

        if (Array.isArray(item.actions) && item.actions.length > 0) {
          const btns = doc.createElement('div');
          btns.className = 'mf-ctx-inline-actions';
          for (const act of item.actions) {
            if (!act) continue;
            const ab = doc.createElement('button');
            ab.type = 'button';
            ab.className = 'mf-ctx-mini-btn';
            if (act.active) ab.classList.add('is-active');
            if (act.danger) ab.classList.add('is-danger');
            if (act.disabled) ab.disabled = true;
            if (act.title) ab.title = String(act.title);
            ab.textContent = String(act.label ?? '');
            ab.addEventListener('click', (e) => {
              e.stopPropagation();
              if (act.disabled) return;
              act.onClick?.(handle, e);
            });
            btns.appendChild(ab);
          }
          top.appendChild(btns);
        }

        const track = doc.createElement('div');
        track.className = 'mf-ctx-slider-track';
        if (bipolar) track.classList.add('is-bipolar');
        track.setAttribute('role', 'slider');
        track.tabIndex = item.disabled ? -1 : 0;
        track.setAttribute('aria-label', String(item.label ?? 'Value'));
        track.setAttribute('aria-valuemin', String(min));
        track.setAttribute('aria-valuemax', String(max));

        if (bipolar) {
          const zero = doc.createElement('div');
          zero.className = 'mf-ctx-slider-zero';
          const zeroPct = clamp(((0 - min) / Math.max(1e-9, max - min)) * 100, 0, 100);
          zero.style.left = `${zeroPct}%`;
          track.appendChild(zero);
        }

        const fill = doc.createElement('div');
        fill.className = 'mf-ctx-slider-fill';
        if (col) fill.style.background = String(col);
        track.appendChild(fill);

        const paintSlider = () => {
          const span = Math.max(1e-9, max - min);
          const norm = clamp((val - min) / span, 0, 1);
          if (bipolar) {
            const zeroNorm = clamp((0 - min) / span, 0, 1);
            const left = Math.min(zeroNorm, norm) * 100;
            const width = Math.abs(norm - zeroNorm) * 100;
            fill.style.left = `${left}%`;
            fill.style.width = `${width}%`;
          } else {
            fill.style.left = '0%';
            fill.style.width = `${norm * 100}%`;
          }
          const formatted = String(fmt(val));
          valueSpan.textContent = formatted;
          track.setAttribute('aria-valuenow', String(val));
          track.setAttribute('aria-valuetext', formatted);
        };

        const applyValue = (nextVal, emit = true) => {
          let v = clamp(Number(nextVal), min, max);
          if (step > 0) {
            v = clamp(Math.round((v - min) / step) * step + min, min, max);
            v = Number(v.toFixed(6));
          } else {
            v = Number(v.toFixed(4));
          }
          if (!Number.isFinite(v) || v === val) return;
          val = v;
          paintSlider();
          if (emit) item.onChange?.(val, handle);
        };

        const valueFromEvent = (ev) => {
          const r = track.getBoundingClientRect?.() ?? { left: 0, width: 160 };
          const t = clamp((ev.clientX - r.left) / Math.max(1, r.width), 0, 1);
          return min + t * (max - min);
        };

        let activePid = null;
        track.addEventListener('pointerdown', (ev) => {
          if (item.disabled) return;
          if (ev.pointerType === 'mouse' && ev.button !== undefined && ev.button !== 0) return;
          ev.preventDefault();
          ev.stopPropagation();
          activePid = ev.pointerId;
          try {
            track.setPointerCapture?.(ev.pointerId);
          } catch {}
          applyValue(valueFromEvent(ev), true);
        });
        track.addEventListener('pointermove', (ev) => {
          if (activePid === null || ev.pointerId !== activePid) return;
          ev.preventDefault();
          applyValue(valueFromEvent(ev), true);
        });
        for (const evName of ['pointerup', 'pointercancel', 'lostpointercapture']) {
          track.addEventListener(evName, (ev) => {
            if (activePid === null || ev.pointerId !== activePid) return;
            activePid = null;
            item.onCommit?.(val, handle);
          });
        }
        track.addEventListener('dblclick', (ev) => {
          if (item.disabled) return;
          ev.stopPropagation();
          applyValue(defaultValue, true);
          item.onCommit?.(val, handle);
        });
        track.addEventListener('keydown', (ev) => {
          if (item.disabled) return;
          const inc = (step > 0 ? step : (max - min) / 40) * (ev.shiftKey ? 0.2 : 1);
          if (ev.key === 'ArrowRight' || ev.key === 'ArrowUp') {
            ev.preventDefault();
            ev.stopPropagation();
            applyValue(val + inc, true);
            item.onCommit?.(val, handle);
          } else if (ev.key === 'ArrowLeft' || ev.key === 'ArrowDown') {
            ev.preventDefault();
            ev.stopPropagation();
            applyValue(val - inc, true);
            item.onCommit?.(val, handle);
          } else if (ev.key === 'Home') {
            ev.preventDefault();
            ev.stopPropagation();
            applyValue(min, true);
            item.onCommit?.(val, handle);
          } else if (ev.key === 'End') {
            ev.preventDefault();
            ev.stopPropagation();
            applyValue(max, true);
            item.onCommit?.(val, handle);
          } else if (ev.key === 'Backspace' || ev.key === 'Delete') {
            ev.preventDefault();
            ev.stopPropagation();
            applyValue(defaultValue, true);
            item.onCommit?.(val, handle);
          }
        });

        paintSlider();
        row.append(top, track);
        menu.appendChild(row);
      }
    }
  }

  // Linux/X11/Wayland safe outside-click dismissal: only dismiss on primary click
  // (`button === 0`) or non-mouse touch, NEVER on the right-click (`button === 2`) that opened us.
  const onWindowPointerDown = (e) => {
    if (!open) return;
    if (e.pointerType === 'mouse' && e.button !== undefined && e.button !== 0) return;
    if (e.button !== undefined && e.button !== 0 && !e.pointerType) return;
    if (menu.contains(e.target)) return;
    close();
  };

  const onWindowKeyDown = (e) => {
    if (!open) return;
    if (e.key === 'Escape') {
      e.preventDefault();
      e.stopPropagation();
      close();
      return;
    }
    if (e.key === 'ArrowDown' || e.key === 'ArrowUp' || e.key === 'Home' || e.key === 'End') {
      // Do not hijack horizontal/slider adjustments when a slider is focused for Home/End
      const activeEl = doc.activeElement;
      if (activeEl?.getAttribute?.('role') === 'slider' && (e.key === 'Home' || e.key === 'End')) {
        return;
      }
      const list = focusableItems();
      if (!list.length) return;
      e.preventDefault();
      const idx = list.indexOf(activeEl);
      let nextIdx = 0;
      if (e.key === 'ArrowDown') nextIdx = idx < 0 ? 0 : (idx + 1) % list.length;
      else if (e.key === 'ArrowUp') nextIdx = idx <= 0 ? list.length - 1 : idx - 1;
      else if (e.key === 'Home') nextIdx = 0;
      else if (e.key === 'End') nextIdx = list.length - 1;
      list[nextIdx]?.focus?.({ preventScroll: true });
    }
  };

  const onWindowResize = () => {
    if (open) clampPosition(menu, anchorX, anchorY, doc);
  };

  const onWindowScroll = (e) => {
    if (!open) return;
    if (e.target && menu.contains(e.target)) return;
    close();
  };

  function close() {
    if (!open) return;
    open = false;
    win?.removeEventListener?.('pointerdown', onWindowPointerDown, true);
    win?.removeEventListener?.('keydown', onWindowKeyDown, true);
    win?.removeEventListener?.('resize', onWindowResize);
    win?.removeEventListener?.('scroll', onWindowScroll, true);
    if (activeMenus.get(doc)?.element === menu) {
      activeMenus.delete(doc);
    }
    menu.remove?.();
    if (previousFocus && typeof previousFocus.focus === 'function' && previousFocus.isConnected) {
      try {
        previousFocus.focus({ preventScroll: true });
      } catch {}
    }
    currentSpec.onClose?.();
  }

  renderContents(currentSpec);
  if (typeof mountTarget?.appendChild === 'function') {
    mountTarget.appendChild(menu);
  }
  clampPosition(menu, anchorX, anchorY, doc);

  win?.addEventListener?.('pointerdown', onWindowPointerDown, true);
  win?.addEventListener?.('keydown', onWindowKeyDown, true);
  win?.addEventListener?.('resize', onWindowResize);
  win?.addEventListener?.('scroll', onWindowScroll, true);

  activeMenus.set(doc, { close, element: menu });
  if (spec.autoFocus !== false) {
    menu.focus?.({ preventScroll: true });
  }

  return handle;
}

/**
 * Bind a capture-phase `contextmenu` listener onto `element` (safe over canvas controls).
 * `buildSpec` may be a static ContextMenuSpec or a function `(event, element) => ContextMenuSpec | null`.
 * Returns a `detach()` cleanup function.
 */
export function attachContextMenu(element, buildSpec, options = {}) {
  if (!element || typeof element.addEventListener !== 'function') {
    return () => {};
  }
  const preventDefault = options.preventDefault ?? 'when-open';
  const onContextMenu = (event) => {
    if (preventDefault === 'always') {
      event.preventDefault();
      event.stopPropagation();
    }
    const spec = typeof buildSpec === 'function' ? buildSpec(event, element) : buildSpec;
    if (!spec || !Array.isArray(spec.items)) return;
    event.preventDefault();
    event.stopPropagation();
    openContextMenu({
      x: event.clientX,
      y: event.clientY,
      anchor: element,
      ...spec,
    });
  };
  element.addEventListener('contextmenu', onContextMenu, true);
  return () => {
    element.removeEventListener('contextmenu', onContextMenu, true);
  };
}
