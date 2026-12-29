// @ts-self-types="./mod-session.d.ts"
// Headless DOM-agnostic modulation patching & interaction state machine for @shamanicarts/manifold/ui.
// Coordinates drag-to-patch thresholds, live hover audition with headroom-aware depth,
// mid-drag wheel scrubbing & Alt bipolar preview, click-lock source focus, pie scrubbing,
// hover-bridge grace timers, aux-modulation drops, tab auto-switching, and Escape cancel.

const clamp = (v, lo, hi) => Math.max(lo, Math.min(hi, v));

function rectContains(rect, x, y, pad = 0) {
  return (
    rect &&
    rect.width > 0 &&
    rect.height > 0 &&
    x >= rect.left - pad &&
    x <= rect.right + pad &&
    y >= rect.top - pad &&
    y <= rect.bottom + pad
  );
}

function isInsidePieDial(target) {
  if (!target) return false;
  if (typeof target.closest === 'function') {
    return Boolean(target.closest('.mf-pie-dial'));
  }
  let cur = target;
  while (cur) {
    if (cur.classList?.contains?.('mf-pie-dial')) return true;
    cur = cur.parentElement ?? cur.parentNode ?? null;
  }
  return false;
}

function isInsideModUi(target) {
  if (!target) return false;
  if (typeof target.closest === 'function') {
    return Boolean(
      target.closest('[data-mod-source]') ||
        target.closest('.mf-pie-dial') ||
        target.closest('.mf-ctx-menu') ||
        target.closest('[data-mod-target]'),
    );
  }
  let cur = target;
  while (cur) {
    if (
      cur.dataset?.modSource ||
      cur.dataset?.modTarget ||
      cur.classList?.contains?.('mf-pie-dial') ||
      cur.classList?.contains?.('mf-ctx-menu')
    ) {
      return true;
    }
    cur = cur.parentElement ?? cur.parentNode ?? null;
  }
  return false;
}

/**
 * Create a headless modulation patching session.
 * Accepts either an adapter object directly or `{ adapter, dragThreshold?, hoverCloseDelayMs?, window? }`.
 */
export function createModulationSession(options = {}) {
  if (
    options &&
    typeof options === 'object' &&
    (typeof options.nodeType === 'number' ||
      (typeof Element !== 'undefined' && options instanceof Element))
  ) {
    throw new TypeError(
      'createModulationSession expects an adapter or { adapter } options object, not a DOM Element',
    );
  }
  const adapter =
    options?.adapter && typeof options.adapter === 'object' ? options.adapter : (options ?? {});
  const badKeys = ['sources', 'routes', 'onCommit', 'onPreview', 'onRemove'].filter(
    (k) => k in adapter,
  );
  if (badKeys.length || typeof adapter.getRoutes !== 'function') {
    const hint = badKeys.length
      ? ` Found unrecognized key(s) ${badKeys.map((k) => JSON.stringify(k)).join(', ')} —`
      : '';
    throw new TypeError(
      `createModulationSession requires adapter function getRoutes() (and optional getSources(), setRoute(), removeRoute(), previewRoute(), revertPreview()).${hint}`,
    );
  }
  const win = options?.window ?? globalThis.window ?? globalThis;
  const defaultDragThreshold = Number.isFinite(options?.dragThreshold)
    ? Number(options.dragThreshold)
    : 6;
  const defaultHoverCloseDelayMs = Number.isFinite(options?.hoverCloseDelayMs)
    ? Number(options.hoverCloseDelayMs)
    : 230;

  const listeners = new Set();
  const attachedCleanups = new Set();
  /** @type {Map<string, { el: HTMLElement, targetId: string, meta: any }>} */
  const targets = new Map();
  /** @type {Map<string, Set<HTMLElement>>} */
  const sourceEls = new Map();
  /** @type {Array<{ el: HTMLElement, route: any }>} */
  const auxTargets = [];
  /** @type {Array<{ el: HTMLElement, onActivate: () => void, delayMs: number }>} */
  const tabSwitchers = [];

  let selectedSourceId = null;
  let hoveredTargetId = null;
  let hoveredPieRoute = null;
  let hoverCloseTimer = null;
  let scrubbingRoute = null;

  let drag = null;
  let tabHoverEl = null;
  let tabHoverTimer = null;
  let destroyed = false;

  function getSnapshot() {
    return {
      selectedSourceId,
      hoveredTargetId,
      hoveredPieRoute: hoveredPieRoute ? { ...hoveredPieRoute } : null,
      scrubbingRoute: scrubbingRoute ? { ...scrubbingRoute } : null,
      drag: drag?.active
        ? {
            sourceId: drag.sourceId,
            startX: drag.startX,
            startY: drag.startY,
            x: drag.x,
            y: drag.y,
            active: true,
            hoverTargetId: drag.hoverTargetId,
            hoverAuxRoute: drag.hoverAuxRoute,
            preview: drag.preview ? { ...drag.preview } : null,
          }
        : null,
    };
  }

  function emit() {
    if (destroyed) return;
    const snap = getSnapshot();
    for (const fn of [...listeners]) fn(snap);
  }

  function subscribe(fn) {
    if (typeof fn !== 'function') return () => {};
    listeners.add(fn);
    fn(getSnapshot());
    return () => {
      listeners.delete(fn);
    };
  }

  function computeSmartDepth(sourceId, targetId, bipolar) {
    const norm = clamp(Number(adapter.getTargetNorm?.(targetId) ?? 0.5), 0, 1);
    if (bipolar) {
      const sym = Math.min(norm, 1 - norm) * 2;
      return clamp(Math.max(0.28, sym), 0.25, 0.85);
    }
    const headroom = 1 - norm;
    if (headroom >= 0.22) {
      return clamp(headroom, 0.28, 0.78);
    }
    return -clamp(norm, 0.28, 0.78);
  }

  function canConnect(sourceId, targetId) {
    if (typeof adapter.canConnect === 'function') {
      return Boolean(adapter.canConnect(sourceId, targetId));
    }
    return true;
  }

  function clearTabHover() {
    if (tabHoverTimer !== null) {
      clearTimeout(tabHoverTimer);
      tabHoverTimer = null;
    }
    tabHoverEl = null;
  }

  function checkTabSwitchers(x, y) {
    let hit = null;
    for (const sw of tabSwitchers) {
      if (sw.el.isConnected === false) continue;
      if (rectContains(sw.el.getBoundingClientRect?.(), x, y, 2)) {
        hit = sw;
        break;
      }
    }
    if (!hit) {
      clearTabHover();
      return;
    }
    if (tabHoverEl !== hit.el) {
      clearTabHover();
      tabHoverEl = hit.el;
      tabHoverTimer = setTimeout(() => {
        tabHoverTimer = null;
        tabHoverEl = null;
        hit.onActivate?.();
      }, hit.delayMs);
    }
  }

  function hitTestAux(x, y, sourceId) {
    for (let i = auxTargets.length - 1; i >= 0; i--) {
      const item = auxTargets[i];
      if (item.el.isConnected === false) continue;
      if (item.route.sourceId === sourceId) continue;
      if (rectContains(item.el.getBoundingClientRect?.(), x, y, 4)) {
        return item.route;
      }
    }
    return null;
  }

  function hitTestTarget(x, y, sourceId) {
    for (const entry of targets.values()) {
      if (entry.el.isConnected === false) continue;
      if (!canConnect(sourceId, entry.targetId)) continue;
      const r = entry.el.getBoundingClientRect?.();
      if (rectContains(r, x, y, 2)) return entry.targetId;
    }
    return null;
  }

  function revertActivePreview() {
    if (!drag?.preview) return;
    const prev = drag.preview;
    drag.preview = null;
    adapter.revertPreview?.(drag.sourceId, prev);
  }

  function startPreviewOnTarget(targetId, bipolar) {
    if (!drag) return;
    const routes = adapter.getRoutes?.() ?? [];
    const existing = routes.find((r) => r.sourceId === drag.sourceId && r.targetId === targetId);
    const amount = existing
      ? Number(existing.amount)
      : computeSmartDepth(drag.sourceId, targetId, bipolar);
    const preview = {
      targetId,
      amount,
      bipolar: existing ? Boolean(existing.bipolar ?? bipolar) : bipolar,
      isNew: !existing,
      prevAmount: existing ? Number(existing.amount) : 0,
      prevEnabled: existing ? existing.enabled !== false : false,
    };
    drag.preview = preview;
    adapter.previewRoute?.({
      sourceId: drag.sourceId,
      targetId,
      amount: preview.amount,
      bipolar: preview.bipolar,
    });
  }

  function updateDragHover(x, y, altKey) {
    if (!drag || !drag.active) return;
    drag.x = x;
    drag.y = y;
    checkTabSwitchers(x, y);

    // 1. Check aux-modulation drop targets (route pie dials) before parameter targets
    const auxHit = hitTestAux(x, y, drag.sourceId);
    if (auxHit) {
      if (drag.preview) revertActivePreview();
      drag.hoverTargetId = null;
      drag.hoverAuxRoute = auxHit;
      emit();
      return;
    }
    drag.hoverAuxRoute = null;

    // 2. Check control drop targets
    const targetHit = hitTestTarget(x, y, drag.sourceId);
    if (targetHit !== drag.hoverTargetId) {
      if (drag.preview) revertActivePreview();
      drag.hoverTargetId = targetHit;
      if (targetHit) {
        const defaultBi = Boolean(altKey || adapter.isSourceBipolar?.(drag.sourceId));
        startPreviewOnTarget(targetHit, defaultBi);
      }
    }
    emit();
  }

  function onWindowPointerMove(e) {
    if (!drag) return;
    const dx = e.clientX - drag.startX;
    const dy = e.clientY - drag.startY;
    if (!drag.active) {
      if (Math.hypot(dx, dy) < drag.threshold) return;
      drag.active = true;
      drag.suppressNextClick?.();
      cancelHoverClose();
      hoveredTargetId = null;
      hoveredPieRoute = null;
    }
    updateDragHover(e.clientX, e.clientY, Boolean(e.altKey));
  }

  function finishDrag(cancelled = false, silent = false) {
    if (!drag) return;
    const d = drag;
    clearTabHover();
    win?.removeEventListener?.('pointermove', onWindowPointerMove, true);
    win?.removeEventListener?.('pointerup', onWindowPointerUp, true);
    win?.removeEventListener?.('pointercancel', onWindowPointerCancel, true);
    win?.removeEventListener?.('wheel', onDragWheel, true);
    win?.removeEventListener?.('keydown', onDragKey, true);
    win?.removeEventListener?.('keyup', onDragKey, true);

    if (d.active) {
      if (cancelled) {
        revertActivePreview();
      } else if (d.hoverAuxRoute) {
        revertActivePreview();
        adapter.connectAux?.(d.sourceId, d.hoverAuxRoute);
      } else if (d.hoverTargetId && d.preview) {
        const p = d.preview;
        d.preview = null;
        adapter.commitPreview?.({
          sourceId: d.sourceId,
          targetId: p.targetId,
          amount: p.amount,
          bipolar: p.bipolar,
        });
      } else {
        revertActivePreview();
      }
    }

    drag = null;
    if (!silent) emit();
  }

  function onWindowPointerUp() {
    finishDrag(false);
  }

  function onWindowPointerCancel() {
    finishDrag(true);
  }

  function onDragWheel(e) {
    if (!drag?.active || !drag.preview) return;
    e.preventDefault();
    e.stopPropagation?.();
    const step = e.shiftKey ? 0.01 : 0.05;
    const dir = e.deltaY < 0 ? 1 : -1;
    drag.preview.amount = clamp(drag.preview.amount + dir * step, -1, 1);
    adapter.previewRoute?.({
      sourceId: drag.sourceId,
      targetId: drag.preview.targetId,
      amount: drag.preview.amount,
      bipolar: drag.preview.bipolar,
    });
    emit();
  }

  function onDragKey(e) {
    if (!drag?.active) return;
    if (e.key === 'Escape') {
      e.preventDefault();
      e.stopPropagation?.();
      finishDrag(true);
      return;
    }
    if (e.key === 'Alt' && drag.preview && drag.preview.isNew) {
      const wantBi =
        e.type === 'keydown' ? true : Boolean(adapter.isSourceBipolar?.(drag.sourceId));
      if (wantBi !== drag.preview.bipolar) {
        drag.preview.bipolar = wantBi;
        drag.preview.amount = computeSmartDepth(drag.sourceId, drag.preview.targetId, wantBi);
        adapter.previewRoute?.({
          sourceId: drag.sourceId,
          targetId: drag.preview.targetId,
          amount: drag.preview.amount,
          bipolar: drag.preview.bipolar,
        });
        emit();
      }
    }
  }

  function cancelHoverClose() {
    if (hoverCloseTimer !== null) {
      clearTimeout(hoverCloseTimer);
      hoverCloseTimer = null;
    }
  }

  function scheduleHoverClose(delayMs = defaultHoverCloseDelayMs) {
    cancelHoverClose();
    hoverCloseTimer = setTimeout(() => {
      hoverCloseTimer = null;
      if (scrubbingRoute || destroyed) return;
      hoveredTargetId = null;
      hoveredPieRoute = null;
      emit();
    }, delayMs);
  }

  function registerCleanup(fn) {
    let done = false;
    const detach = () => {
      if (done) return;
      done = true;
      attachedCleanups.delete(detach);
      fn();
    };
    attachedCleanups.add(detach);
    return detach;
  }

  function attachSource(el, sourceId, opts = {}) {
    if (!el || typeof el !== 'object') {
      throw new TypeError('attachSource(el, sourceId) expects a DOM Element as argument 1');
    }
    if (typeof sourceId !== 'string' || !sourceId.trim()) {
      throw new TypeError(
        `attachSource(el, sourceId) requires a non-empty string sourceId (got ${typeof sourceId})`,
      );
    }
    const threshold = Number.isFinite(opts.dragThreshold)
      ? Number(opts.dragThreshold)
      : defaultDragThreshold;
    const toggleSelectOnClick = opts.toggleSelectOnClick !== false;
    const onClick = typeof opts.onClick === 'function' ? opts.onClick : null;

    if (!sourceEls.has(sourceId)) sourceEls.set(sourceId, new Set());
    sourceEls.get(sourceId).add(el);
    if (el.dataset) el.dataset.modSource = sourceId;
    if (el.style) el.style.touchAction = 'none';

    let suppressClick = false;

    const onPointerDown = (e) => {
      if (destroyed) return;
      if (drag && drag.pointerId !== e.pointerId) return;
      if (e.button !== undefined && e.button !== 0) return;
      if (isInsidePieDial(e.target)) return;
      suppressClick = false;
      drag = {
        sourceId,
        startX: e.clientX,
        startY: e.clientY,
        x: e.clientX,
        y: e.clientY,
        threshold,
        active: false,
        hoverTargetId: null,
        hoverAuxRoute: null,
        preview: null,
        suppressNextClick: () => {
          suppressClick = true;
        },
      };
      win?.addEventListener?.('pointermove', onWindowPointerMove, true);
      win?.addEventListener?.('pointerup', onWindowPointerUp, true);
      win?.addEventListener?.('pointercancel', onWindowPointerCancel, true);
      win?.addEventListener?.('wheel', onDragWheel, true);
      win?.addEventListener?.('keydown', onDragKey, true);
      win?.addEventListener?.('keyup', onDragKey, true);
    };

    const onClickCapture = (e) => {
      if (destroyed) return;
      if (suppressClick) {
        suppressClick = false;
        e.preventDefault();
        e.stopPropagation?.();
        return;
      }
      if (isInsidePieDial(e.target)) return;
      const shouldFocus = onClick ? onClick(e) !== false : true;
      if (toggleSelectOnClick && shouldFocus) {
        selectedSourceId = selectedSourceId === sourceId ? null : sourceId;
        hoveredPieRoute = null;
        hoveredTargetId = null;
        emit();
      }
    };

    el.addEventListener('pointerdown', onPointerDown);
    el.addEventListener('click', onClickCapture, true);

    return registerCleanup(() => {
      el.removeEventListener('pointerdown', onPointerDown);
      el.removeEventListener('click', onClickCapture, true);
      sourceEls.get(sourceId)?.delete(el);
    });
  }

  function attachTarget(el, targetId, meta = {}) {
    if (!el || typeof el !== 'object') {
      throw new TypeError('attachTarget(el, targetId) expects a DOM Element as argument 1');
    }
    if (typeof targetId !== 'string' || !targetId.trim()) {
      throw new TypeError(
        `attachTarget(el, targetId) requires a non-empty string targetId (got ${typeof targetId === 'object' ? JSON.stringify(targetId) : typeof targetId})`,
      );
    }
    if (el.dataset) el.dataset.modTarget = targetId;
    targets.set(targetId, { el, targetId, meta });

    const onEnter = () => {
      if (destroyed || drag?.active || scrubbingRoute) return;
      cancelHoverClose();
      if (hoveredTargetId !== targetId) {
        hoveredTargetId = targetId;
        emit();
      }
    };

    const onLeave = () => {
      if (destroyed || drag?.active || scrubbingRoute) return;
      if (hoveredTargetId === targetId) {
        scheduleHoverClose(defaultHoverCloseDelayMs);
      }
    };

    el.addEventListener('pointerenter', onEnter);
    el.addEventListener('pointerleave', onLeave);

    return registerCleanup(() => {
      el.removeEventListener('pointerenter', onEnter);
      el.removeEventListener('pointerleave', onLeave);
      if (targets.get(targetId)?.el === el) {
        targets.delete(targetId);
      }
    });
  }

  function attachAuxTarget(el, route) {
    const entry = { el, route };
    auxTargets.push(entry);
    return registerCleanup(() => {
      const idx = auxTargets.indexOf(entry);
      if (idx >= 0) auxTargets.splice(idx, 1);
    });
  }

  function attachTabSwitch(el, onActivate, delayMs = 180) {
    const entry = { el, onActivate, delayMs };
    tabSwitchers.push(entry);
    return registerCleanup(() => {
      const idx = tabSwitchers.indexOf(entry);
      if (idx >= 0) tabSwitchers.splice(idx, 1);
    });
  }

  const onGlobalKey = (e) => {
    if (destroyed) return;
    if (e.key === 'Escape' && selectedSourceId && !drag?.active) {
      selectedSourceId = null;
      emit();
    }
  };

  const onGlobalDown = (e) => {
    if (destroyed || !selectedSourceId || drag?.active) return;
    if (isInsideModUi(e.target)) return;
    selectedSourceId = null;
    emit();
  };

  win?.addEventListener?.('keydown', onGlobalKey);
  win?.addEventListener?.('pointerdown', onGlobalDown);

  return {
    adapter,
    subscribe,
    getSnapshot,
    attachSource,
    attachTarget,
    attachAuxTarget,
    attachTabSwitch,
    getTargetEntry: (targetId) => targets.get(targetId) ?? null,
    getAllTargets: () => [...targets.values()],
    getSourceElements: (sourceId) => [...(sourceEls.get(sourceId) ?? [])],
    setSelectedSource(sourceId) {
      selectedSourceId = sourceId ?? null;
      hoveredPieRoute = null;
      hoveredTargetId = null;
      emit();
    },
    setHoveredPie(route) {
      hoveredPieRoute = route ?? null;
      if (route) cancelHoverClose();
      emit();
    },
    setScrubbingRoute(info) {
      scrubbingRoute = info ?? null;
      if (info) cancelHoverClose();
      emit();
    },
    keepHoverOpen: cancelHoverClose,
    releaseHover: (delayMs) => scheduleHoverClose(delayMs ?? defaultHoverCloseDelayMs),
    cancelDrag: () => finishDrag(true),
    notifyRoutesChanged: emit,
    destroy() {
      if (destroyed) return;
      finishDrag(true, true);
      destroyed = true;
      cancelHoverClose();
      clearTabHover();
      win?.removeEventListener?.('keydown', onGlobalKey);
      win?.removeEventListener?.('pointerdown', onGlobalDown);
      for (const detach of [...attachedCleanups]) detach();
      attachedCleanups.clear();
      listeners.clear();
      targets.clear();
      sourceEls.clear();
      auxTargets.length = 0;
      tabSwitchers.length = 0;
    },
  };
}
