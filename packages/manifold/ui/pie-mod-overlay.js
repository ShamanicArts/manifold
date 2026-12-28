// @ts-self-types="./pie-mod-overlay.d.ts"
// Opt-in circular pie modulation presenter for @shamanicarts/manifold/ui.
// Wires createModulationSession + mountPieDial + openContextMenu/attachContextMenu +
// native setModulationRange/setModulation across mountKnob, mountCompactSlider, and mountFader.
// Zero hardcoded hex colours: all chrome uses pure `.mf-*` classes and `--mf-*` theme tokens.

import { attachContextMenu, openContextMenu } from './context-menu.js';
import { createModulationSession } from './mod-session.js';
import { mountPieDial } from './pie-dial.js';

const clamp = (v, lo, hi) => Math.max(lo, Math.min(hi, v));
const PIE_MOD_STYLE_ID = 'mf-pie-mod-overlay-style';

const PIE_MOD_CSS = `
.mf-mod-overflow-badge {
  position: fixed;
  pointer-events: auto;
  appearance: none;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  min-width: 18px;
  height: 15px;
  padding: 0 4px;
  border-radius: 999px;
  border: 1px solid var(--mf-border-strong);
  background: var(--mf-surface-elevated, var(--mf-surface));
  color: var(--mf-text);
  font-family: var(--mf-mono);
  font-size: 9px;
  font-weight: 700;
  line-height: 1;
  cursor: pointer;
  box-shadow: 0 2px 6px var(--mf-shadow);
}
.mf-mod-overflow-badge:hover {
  border-color: var(--mf-accent);
  color: var(--mf-accent-text, var(--mf-accent));
}
:root[data-mf-focus-modality='keyboard'] .mf-mod-overflow-badge:focus-visible {
  outline: 2px solid var(--mf-focus);
  outline-offset: 1px;
}
`;

function ensurePieModStyles(doc) {
  if (!doc || typeof doc.createElement !== 'function') return;
  if (typeof doc.getElementById === 'function' && doc.getElementById(PIE_MOD_STYLE_ID)) return;
  const host = doc.head ?? doc.documentElement ?? doc.body;
  if (!host || typeof host.appendChild !== 'function') return;
  const style = doc.createElement('style');
  style.id = PIE_MOD_STYLE_ID;
  style.textContent = PIE_MOD_CSS;
  host.appendChild(style);
}

function applyDotOffset(dotsEl, cellEl, dotOffset) {
  if (!dotsEl || !dotsEl.style) return;
  if (dotOffset === 'ring-hug') {
    let top = 4;
    let right = 4;
    const dialEl =
      typeof cellEl?.querySelector === 'function'
        ? cellEl.querySelector('[data-mf-dial], svg, canvas')
        : null;
    if (
      dialEl &&
      typeof cellEl.getBoundingClientRect === 'function' &&
      typeof dialEl.getBoundingClientRect === 'function'
    ) {
      const cellRect = cellEl.getBoundingClientRect();
      const canvasRect = dialEl.getBoundingClientRect();
      if (
        cellRect &&
        canvasRect &&
        canvasRect.width > 0 &&
        canvasRect.height > 0 &&
        cellRect.width > 0 &&
        cellRect.height > 0 &&
        canvasRect.left >= cellRect.left &&
        canvasRect.right <= cellRect.right &&
        canvasRect.top >= cellRect.top &&
        canvasRect.bottom <= cellRect.bottom
      ) {
        const radius = Math.min(canvasRect.width, canvasRect.height) / 2;
        const inset = Math.round(radius * 0.18);
        top = Math.max(2, Math.round(canvasRect.top - cellRect.top + inset));
        right = Math.max(2, Math.round(cellRect.right - canvasRect.right + inset));
      }
    }
    dotsEl.style.top = `${top}px`;
    dotsEl.style.right = `${right}px`;
    if (dotsEl.dataset) dotsEl.dataset.dotOffset = 'ring-hug';
    dotsEl.setAttribute?.('data-dot-offset', 'ring-hug');
    return;
  }

  if (dotOffset && typeof dotOffset === 'object') {
    const top = Number.isFinite(dotOffset.top) ? Number(dotOffset.top) : 2;
    const right = Number.isFinite(dotOffset.right) ? Number(dotOffset.right) : 2;
    dotsEl.style.top = `${top}px`;
    dotsEl.style.right = `${right}px`;
    if (dotsEl.dataset) dotsEl.dataset.dotOffset = 'custom';
    dotsEl.setAttribute?.('data-dot-offset', 'custom');
    return;
  }

  dotsEl.style.top = '2px';
  dotsEl.style.right = '2px';
  if (dotsEl.dataset) dotsEl.dataset.dotOffset = 'default';
  dotsEl.setAttribute?.('data-dot-offset', 'default');
}

function fmtDepth(amount, bipolar) {
  const pct = Math.round((Number(amount) || 0) * 100);
  if (bipolar) return `±${Math.abs(pct)}%`;
  return `${pct >= 0 ? '+' : ''}${pct}%`;
}

function getSourceColour(source) {
  return source?.colour ?? source?.color ?? 'var(--mf-mod)';
}

function computeRangeNorms(target, baseVal, amount, bipolar, fallbackNorm = 0.5) {
  let anchorNorm;
  if (target && Number.isFinite(target.min) && Number.isFinite(target.max)) {
    const lo = Math.min(target.min, target.max);
    const hi = Math.max(target.min, target.max);
    if (target.scale === 'log' && lo > 0 && hi > lo) {
      anchorNorm = clamp(Math.log(clamp(baseVal, lo, hi) / lo) / Math.log(hi / lo), 0, 1);
    } else {
      anchorNorm = clamp((baseVal - lo) / Math.max(1e-6, hi - lo), 0, 1);
    }
  } else {
    anchorNorm = clamp(Number(fallbackNorm) || 0.5, 0, 1);
  }
  const deltaNorm = Number(amount) || 0;
  if (bipolar) {
    const half = Math.abs(deltaNorm);
    return {
      anchorNorm,
      minNorm: clamp(anchorNorm - half, 0, 1),
      maxNorm: clamp(anchorNorm + half, 0, 1),
    };
  }
  const endNorm = clamp(anchorNorm + deltaNorm, 0, 1);
  return {
    anchorNorm,
    minNorm: Math.min(anchorNorm, endNorm),
    maxNorm: Math.max(anchorNorm, endNorm),
  };
}

/**
 * Attach the stock circular pie modulation presenter to a `ModulationSession` (or options with `{ session }` / `{ adapter }`).
 */
export function attachPieModOverlay(sessionOrOptions, maybeOpts = {}) {
  if (
    sessionOrOptions &&
    typeof sessionOrOptions === 'object' &&
    (typeof sessionOrOptions.nodeType === 'number' ||
      (typeof Element !== 'undefined' && sessionOrOptions instanceof Element))
  ) {
    throw new TypeError(
      'attachPieModOverlay(session, options) expects a ModulationSession or options object as argument 1, not a DOM Element (pass { mountTarget: el } in options)',
    );
  }
  let session;
  let ownsSession = false;
  let opts;

  if (sessionOrOptions && typeof sessionOrOptions.subscribe === 'function') {
    session = sessionOrOptions;
    opts = maybeOpts ?? {};
  } else {
    opts = sessionOrOptions ?? {};
    if (opts.session && typeof opts.session.subscribe === 'function') {
      session = opts.session;
    } else {
      session = createModulationSession(opts.adapter ?? opts);
      ownsSession = true;
    }
  }

  const adapter = session.adapter;
  const doc = opts.document ?? opts.mountTarget?.ownerDocument ?? globalThis.document;
  const win = opts.window ?? doc?.defaultView ?? globalThis.window ?? globalThis;
  const mountRoot = opts.mountTarget ?? doc.body ?? doc.documentElement;
  const pieSize = Math.max(12, Math.round(Number(opts.pieSize) || 22));
  const miniPieSize = Math.max(12, Math.round(Number(opts.miniPieSize) || 15));
  const maxInlinePies = Number.isFinite(opts.maxInlinePies)
    ? Math.max(1, Math.round(Number(opts.maxInlinePies)))
    : 1;
  const maxEmbeddedPies = Math.max(1, Math.round(Number(opts.maxEmbeddedPies) || 4));
  const defaultDotOffset = opts.dotOffset ?? null;

  ensurePieModStyles(doc);

  /** @type {Map<string, { cellEl: HTMLElement, controlHandle: any, dotsEl: HTMLElement, dotOffset: any, detachCtx: () => void, detachSession: (() => void) | null }>} */
  const targetVisuals = new Map();
  /** @type {Map<string, { container: HTMLElement, pies: Array<{ handle: any, detachAux: () => void }> }>} */
  const embeddedStrips = new Map();

  // Fixed overlay layer for floating circular pie dials (zero layout shift)
  const overlayLayer = doc.createElement('div');
  overlayLayer.className = 'mf-mod-pie-layer';
  mountRoot.appendChild(overlayLayer);

  // Live-pulsing drag cursor ring
  const cursorRing = doc.createElement('div');
  cursorRing.className = 'mf-mod-cursor-ring';
  const cursorPulse = doc.createElement('div');
  cursorPulse.className = 'mf-mod-cursor-pulse';
  const cursorReadout = doc.createElement('span');
  cursorReadout.className = 'mf-mod-cursor-readout';
  cursorRing.append(cursorPulse, cursorReadout);
  mountRoot.appendChild(cursorRing);

  // Floating % readout HUD shown only while actively scrubbing a pie dial
  const scrubHud = doc.createElement('div');
  scrubHud.className = 'mf-mod-scrub-hud';
  mountRoot.appendChild(scrubHud);

  let floatingPies = [];
  let lastFloatingKey = '';
  let lastEmbeddedSig = '';
  let lastSourceLevels = new Map();
  let destroyed = false;

  function sourceMeta(sourceId) {
    return (adapter.getSources?.() ?? []).find((s) => s.id === sourceId) ?? null;
  }

  function targetMeta(targetId) {
    return (adapter.getTargets?.() ?? []).find((t) => t.id === targetId) ?? null;
  }

  function readSourceLevel(sourceId) {
    if (!lastSourceLevels) return 0.35;
    if (typeof lastSourceLevels.get === 'function') {
      return Number(lastSourceLevels.get(sourceId) ?? 0.35);
    }
    return Number(lastSourceLevels[sourceId] ?? 0.35);
  }

  function buildPieContextMenu(route) {
    return () => {
      const s = sourceMeta(route.sourceId);
      const t = targetMeta(route.targetId);
      const liveRoute =
        (adapter.getRoutes?.() ?? []).find(
          (r) => r.sourceId === route.sourceId && r.targetId === route.targetId,
        ) ?? route;
      const isBypassed = liveRoute.enabled === false;
      const isBi = Boolean(liveRoute.bipolar);
      const isStereo = Boolean(liveRoute.stereo);
      const canStereo = Boolean(t?.stereo);
      const powerVal = Number(liveRoute.power) || 0;
      const allSources = adapter.getSources?.() ?? [];
      const auxCandidates = allSources.filter((cand) => cand.id !== route.sourceId);
      const activeAuxId = liveRoute.aux ?? null;
      const auxAmt = Number(liveRoute.auxAmount ?? 1);
      const sourceCol = getSourceColour(s);

      const items = [
        {
          kind: 'slider',
          label: 'Depth',
          min: -1,
          max: 1,
          value: Number(liveRoute.amount) || 0,
          defaultValue: 0,
          bipolar: true,
          colour: sourceCol,
          format: (v) => fmtDepth(v, isBi),
          onChange: (v) => adapter.setRouteDepth?.(route.sourceId, route.targetId, v),
          actions: [
            {
              label: '±',
              title: 'Invert polarity',
              onClick: (menu) => {
                const cur =
                  (adapter.getRoutes?.() ?? []).find(
                    (r) => r.sourceId === route.sourceId && r.targetId === route.targetId,
                  )?.amount ?? 0;
                adapter.setRouteDepth?.(route.sourceId, route.targetId, -cur);
                menu.update(buildPieContextMenu(route)());
              },
            },
          ],
        },
        {
          kind: 'toggle',
          label: 'Bipolar (↔)',
          checked: isBi,
          keepOpen: true,
          onChange: (checked, menu) => {
            adapter.updateRoute?.(route.sourceId, route.targetId, { bipolar: checked });
            menu.update(buildPieContextMenu(route)());
          },
        },
        {
          kind: 'toggle',
          label: canStereo ? 'Stereo L/R Split (⇔)' : 'Stereo L/R (mono target)',
          checked: isStereo,
          disabled: !canStereo,
          keepOpen: true,
          onChange: (checked, menu) => {
            if (!canStereo) return;
            adapter.updateRoute?.(route.sourceId, route.targetId, { stereo: checked });
            menu.update(buildPieContextMenu(route)());
          },
        },
        {
          kind: 'slider',
          label: 'Curve Power',
          min: -4,
          max: 4,
          value: powerVal,
          defaultValue: 0,
          bipolar: true,
          colour: sourceCol,
          format: (v) => (Math.abs(v) < 0.05 ? 'Lin' : `${v > 0 ? '+' : ''}${v.toFixed(1)}`),
          onChange: (v) => adapter.updateRoute?.(route.sourceId, route.targetId, { power: v }),
        },
        {
          kind: 'toggle',
          label: 'Bypass Route',
          checked: isBypassed,
          keepOpen: true,
          onChange: (_checked, menu) => {
            adapter.toggleRouteBypass?.(route.sourceId, route.targetId);
            menu.update(buildPieContextMenu(route)());
          },
        },
      ];

      if (auxCandidates.length > 0) {
        items.push(
          { kind: 'separator' },
          { kind: 'section', label: 'Aux Scale Source (Per-Route)' },
          {
            kind: 'chips',
            keepOpen: true,
            chips: auxCandidates.map((cand) => ({
              label:
                activeAuxId === cand.id ? `✓ ${cand.short ?? cand.id}` : (cand.short ?? cand.id),
              colour: getSourceColour(cand),
              active: activeAuxId === cand.id,
              title: `Scale ${s?.label ?? route.sourceId} depth with ${cand.label ?? cand.id}`,
              onClick: (_chip, menu) => {
                if (activeAuxId === cand.id) {
                  adapter.clearAux?.(route.sourceId, route.targetId);
                } else {
                  adapter.connectAux?.(cand.id, liveRoute);
                }
                menu.update(buildPieContextMenu(route)());
              },
            })),
          },
        );
        if (activeAuxId) {
          const activeAux = sourceMeta(activeAuxId);
          items.push({
            kind: 'slider',
            label: `Aux (${activeAux?.short ?? activeAuxId}) Amt`,
            min: -2,
            max: 2,
            value: auxAmt,
            defaultValue: 1,
            bipolar: true,
            colour: activeAux?.colour ?? activeAux?.color ?? 'var(--mf-amber)',
            format: (v) => `${Math.round(v * 100)}%`,
            onChange: (v) =>
              adapter.updateRoute?.(route.sourceId, route.targetId, { auxAmount: v }),
          });
        }
      }

      items.push(
        { kind: 'separator' },
        {
          kind: 'action',
          label: 'Disconnect',
          danger: true,
          onSelect: () => adapter.removeRoute?.(route.sourceId, route.targetId),
        },
      );

      const flags = [
        fmtDepth(liveRoute.amount, isBi),
        isStereo ? 'L/R' : null,
        isBypassed ? 'bypassed' : null,
      ]
        .filter(Boolean)
        .join(' · ');

      return {
        title: `${s?.label ?? route.sourceId} → ${t?.label ?? route.targetId}`,
        subtitle: flags,
        items,
      };
    };
  }

  function buildTargetContextMenu(targetId) {
    return () => {
      const t = targetMeta(targetId);
      const routes = (adapter.getRoutes?.() ?? []).filter((r) => r.targetId === targetId);
      const validSources = (adapter.getSources?.() ?? []).filter((s) =>
        adapter.canConnect ? adapter.canConnect(s.id, targetId) : true,
      );

      const items = [
        { kind: 'section', label: 'Toggle Mod Source' },
        {
          kind: 'chips',
          keepOpen: true,
          chips: validSources.map((s) => {
            const exists = routes.some((r) => r.sourceId === s.id);
            return {
              label: exists ? `✓ ${s.short ?? s.id}` : (s.short ?? s.id),
              colour: getSourceColour(s),
              active: exists,
              title: exists
                ? `Remove ${s.label ?? s.id} from ${t?.label ?? targetId}`
                : `Connect ${s.label ?? s.id} to ${t?.label ?? targetId}`,
              onClick: (_chip, menu) => {
                if (exists) {
                  adapter.removeRoute?.(s.id, targetId);
                } else {
                  const norm = adapter.getTargetNorm?.(targetId) ?? 0.5;
                  const amt = norm < 0.78 ? clamp(1 - norm, 0.25, 0.55) : -clamp(norm, 0.25, 0.55);
                  adapter.commitPreview?.({
                    sourceId: s.id,
                    targetId,
                    amount: amt,
                    bipolar: Boolean(adapter.isSourceBipolar?.(s.id)),
                  });
                }
                menu.update(buildTargetContextMenu(targetId)());
              },
            };
          }),
        },
      ];

      if (routes.length > 0) {
        items.push({ kind: 'separator' }, { kind: 'section', label: 'Active Modulations' });
        for (const r of routes) {
          const s = sourceMeta(r.sourceId);
          const isBi = Boolean(r.bipolar);
          const actions = [
            {
              label: isBi ? '↔' : '→',
              active: isBi,
              title: 'Toggle unipolar / bipolar',
              onClick: (menu) => {
                adapter.updateRoute?.(r.sourceId, targetId, { bipolar: !isBi });
                menu.update(buildTargetContextMenu(targetId)());
              },
            },
          ];
          if (t?.stereo) {
            actions.push({
              label: 'L/R',
              active: Boolean(r.stereo),
              title: 'Toggle Stereo L/R modulation',
              onClick: (menu) => {
                adapter.updateRoute?.(r.sourceId, targetId, { stereo: !r.stereo });
                menu.update(buildTargetContextMenu(targetId)());
              },
            });
          }
          actions.push(
            {
              label: r.enabled === false ? 'Off' : 'On',
              active: r.enabled !== false,
              title: 'Bypass / enable',
              onClick: (menu) => {
                adapter.toggleRouteBypass?.(r.sourceId, targetId);
                menu.update(buildTargetContextMenu(targetId)());
              },
            },
            {
              label: '×',
              danger: true,
              title: 'Disconnect',
              onClick: (menu) => {
                adapter.removeRoute?.(r.sourceId, targetId);
                menu.update(buildTargetContextMenu(targetId)());
              },
            },
          );
          items.push({
            kind: 'slider',
            label: s?.label ?? r.sourceId,
            min: -1,
            max: 1,
            value: Number(r.amount) || 0,
            defaultValue: 0,
            bipolar: true,
            disabled: r.enabled === false,
            colour: getSourceColour(s),
            format: (v) => fmtDepth(v, isBi),
            onChange: (v) => adapter.setRouteDepth?.(r.sourceId, targetId, v),
            actions,
          });
        }
        items.push({
          kind: 'action',
          label: 'Clear All Modulations',
          danger: true,
          onSelect: () => adapter.clearTarget?.(targetId),
        });
      }

      items.push(
        { kind: 'separator' },
        {
          kind: 'action',
          label: 'Reset Control to Default',
          onSelect: () => adapter.resetControl?.(targetId),
        },
      );

      const capTag = t?.stereo ? ' · stereo-ready' : '';
      return {
        title: t?.label ?? targetId,
        subtitle: routes.length
          ? `${routes.length} mod route${routes.length > 1 ? 's' : ''}${capTag}`
          : `Unmodulated${capTag}`,
        items,
      };
    };
  }

  function unregisterTarget(targetId) {
    const existing = targetVisuals.get(targetId);
    if (!existing) return;
    existing.controlHandle?.setModulationRange?.(null);
    existing.cellEl.classList?.remove?.('mf-mod-target', 'mf-mod-eligible', 'mf-mod-hover-target');
    existing.cellEl.style?.removeProperty?.('--mod-halo');
    existing.dotsEl.remove?.();
    existing.detachCtx?.();
    existing.detachSession?.();
    targetVisuals.delete(targetId);
  }

  function registerTarget(targetId, cellEl, controlHandle = null, meta = {}) {
    if (typeof targetId !== 'string' || !targetId.trim()) {
      throw new TypeError(
        `registerTarget(targetId, cellEl) requires a non-empty string targetId as argument 1 (got ${typeof targetId === 'object' ? JSON.stringify(targetId) : typeof targetId})`,
      );
    }
    if (!cellEl || typeof cellEl !== 'object') {
      throw new TypeError('registerTarget(targetId, cellEl) expects a DOM Element as argument 2');
    }
    if (targetVisuals.has(targetId)) {
      unregisterTarget(targetId);
    }
    let detachSession = null;
    if (!session.getTargetEntry(targetId)) {
      detachSession = session.attachTarget(cellEl, targetId, meta);
    }
    cellEl.classList?.add?.('mf-mod-target');

    const dotsEl = doc.createElement('div');
    dotsEl.className = 'mf-mod-presence-dots';
    const targetDotOffset = meta?.dotOffset ?? defaultDotOffset;
    applyDotOffset(dotsEl, cellEl, targetDotOffset);
    cellEl.appendChild(dotsEl);

    const detachCtx = attachContextMenu(cellEl, buildTargetContextMenu(targetId));
    targetVisuals.set(targetId, {
      cellEl,
      controlHandle,
      dotsEl,
      dotOffset: targetDotOffset,
      detachCtx,
      lastRange: null,
      detachSession,
    });
    render(session.getSnapshot());
    return () => unregisterTarget(targetId);
  }

  function registerEmbeddedStrip(sourceId, containerEl) {
    const existing = embeddedStrips.get(sourceId);
    if (existing) {
      for (const p of existing.pies) {
        p.detachAux?.();
        p.handle.destroy();
      }
    }
    embeddedStrips.set(sourceId, { container: containerEl, pies: [] });
    lastEmbeddedSig = '';
    syncEmbeddedIfNeeded();
    return () => {
      const strip = embeddedStrips.get(sourceId);
      if (!strip || strip.container !== containerEl) return;
      for (const p of strip.pies) {
        p.detachAux?.();
        p.handle.destroy();
      }
      strip.pies = [];
      strip.container.replaceChildren();
      embeddedStrips.delete(sourceId);
    };
  }

  function clearFloatingPies() {
    for (const p of floatingPies) {
      p.detachAux?.();
      p.handle.destroy();
    }
    floatingPies = [];
    overlayLayer.replaceChildren();
    lastFloatingKey = '';
  }

  function mountOneFloatingPie(route, x, y, emphasis = false) {
    const s = sourceMeta(route.sourceId);
    const t = targetMeta(route.targetId);
    const auxId = route.aux ?? null;
    const auxCol = auxId
      ? getSourceColour(sourceMeta(auxId))
      : route.stereo
        ? 'var(--mf-mod-stereo)'
        : null;
    const isBi = Boolean(route.bipolar);
    const vw = Number(win?.innerWidth) || 1280;
    const vh = Number(win?.innerHeight) || 720;

    const host = doc.createElement('div');
    host.className = `mf-mod-floating-pie${route.stereo ? ' is-stereo' : ''}`;
    host.style.left = `${Math.round(clamp(x, 6, Math.max(6, vw - pieSize - 6)))}px`;
    host.style.top = `${Math.round(clamp(y, 6, Math.max(6, vh - pieSize - 6)))}px`;
    if (host.dataset) {
      host.dataset.modPieSource = route.sourceId;
      host.dataset.modPieTarget = route.targetId;
    }
    host.title = `${s?.label ?? route.sourceId} → ${t?.label ?? route.targetId} (${fmtDepth(route.amount, isBi)}${route.stereo ? ' · STEREO L/R' : ''}) · Drag = depth · Dbl-click = remove · Mid-click = bypass · Right-click = menu`;
    overlayLayer.appendChild(host);

    const handle = mountPieDial(host, {
      size: pieSize,
      value: Number(route.amount) || 0,
      bipolar: isBi,
      bypassed: route.enabled === false,
      stereo: Boolean(route.stereo),
      colour: getSourceColour(s),
      auxColour: auxCol,
      selected: emphasis,
      ariaLabel: `${s?.label ?? route.sourceId} to ${t?.label ?? route.targetId} depth`,
      contextMenu: buildPieContextMenu(route),
      onHoverStart: () => {
        session.keepHoverOpen();
        session.setHoveredPie({ sourceId: route.sourceId, targetId: route.targetId });
      },
      onHoverEnd: () => {
        session.setHoveredPie(null);
        session.releaseHover();
      },
      onDragStart: (v, e) => {
        session.keepHoverOpen();
        session.setScrubbingRoute({
          sourceId: route.sourceId,
          targetId: route.targetId,
          amount: v,
          clientX: e.clientX,
          clientY: e.clientY,
        });
      },
      onChange: (v, meta) => {
        adapter.setRouteDepth?.(route.sourceId, route.targetId, v);
        if (meta?.dragging) {
          session.setScrubbingRoute({
            sourceId: route.sourceId,
            targetId: route.targetId,
            amount: v,
            clientX: meta.clientX,
            clientY: meta.clientY,
          });
        }
      },
      onDragEnd: () => {
        session.setScrubbingRoute(null);
      },
      onRemove: () => adapter.removeRoute?.(route.sourceId, route.targetId),
      onToggleBypass: () => adapter.toggleRouteBypass?.(route.sourceId, route.targetId),
    });

    const detachAux = session.attachAuxTarget(host, route);
    floatingPies.push({ host, route, handle, detachAux });
  }

  function mountOverflowBadge(targetId, count, x, y) {
    const vw = Number(win?.innerWidth) || 1280;
    const vh = Number(win?.innerHeight) || 720;
    const badge = doc.createElement('button');
    badge.type = 'button';
    badge.className = 'mf-mod-overflow-badge';
    badge.style.left = `${Math.round(clamp(x, 6, Math.max(6, vw - 28)))}px`;
    badge.style.top = `${Math.round(clamp(y, 6, Math.max(6, vh - 20)))}px`;
    badge.textContent = `+${count}`;
    if (badge.dataset) {
      badge.dataset.modOverflowTarget = targetId;
      badge.dataset.modOverflowCount = String(count);
    }
    badge.setAttribute('data-mod-overflow-target', targetId);
    badge.setAttribute('data-mod-overflow-count', String(count));
    badge.setAttribute('aria-label', `${count} more modulation route${count > 1 ? 's' : ''}`);
    badge.title = `${count} more modulation route${count > 1 ? 's' : ''} — click to inspect all routes`;
    badge.addEventListener('pointerenter', () => session.keepHoverOpen());
    badge.addEventListener('pointerleave', () => session.releaseHover());
    badge.addEventListener('pointerdown', (event) => event.stopPropagation?.());
    badge.addEventListener('click', (event) => {
      event.preventDefault?.();
      event.stopPropagation?.();
      const vis = targetVisuals.get(targetId);
      openContextMenu({
        anchor: vis?.cellEl ?? null,
        mountTarget: mountRoot,
        x: Math.round(x),
        y: Math.round(y),
        ...buildTargetContextMenu(targetId)(),
      });
    });
    overlayLayer.appendChild(badge);
  }

  function renderEmbeddedStrips(routes) {
    for (const [sourceId, strip] of embeddedStrips.entries()) {
      for (const p of strip.pies) {
        p.detachAux?.();
        p.handle.destroy();
      }
      strip.pies = [];
      strip.container.replaceChildren();

      const mine = routes.filter((r) => r.sourceId === sourceId);
      const shown = mine.slice(0, maxEmbeddedPies);
      const s = sourceMeta(sourceId);

      for (const r of shown) {
        const t = targetMeta(r.targetId);
        const auxId = r.aux ?? null;
        const auxCol = auxId
          ? getSourceColour(sourceMeta(auxId))
          : r.stereo
            ? 'var(--mf-mod-stereo)'
            : null;
        const isBi = Boolean(r.bipolar);
        const slot = doc.createElement('div');
        slot.className = 'mf-mod-mini-pie';
        slot.title = `${s?.label ?? sourceId} → ${t?.label ?? r.targetId} (${fmtDepth(r.amount, isBi)}${r.stereo ? ' · L/R' : ''})`;
        strip.container.appendChild(slot);

        const handle = mountPieDial(slot, {
          size: miniPieSize,
          value: Number(r.amount) || 0,
          bipolar: isBi,
          bypassed: r.enabled === false,
          stereo: Boolean(r.stereo),
          colour: getSourceColour(s),
          auxColour: auxCol,
          focusable: false,
          contextMenu: buildPieContextMenu(r),
          onHoverStart: () => session.setHoveredPie({ sourceId: r.sourceId, targetId: r.targetId }),
          onHoverEnd: () => session.setHoveredPie(null),
          onDragStart: (v, e) => {
            session.setScrubbingRoute({
              sourceId: r.sourceId,
              targetId: r.targetId,
              amount: v,
              clientX: e.clientX,
              clientY: e.clientY,
            });
          },
          onChange: (v, meta) => {
            adapter.setRouteDepth?.(r.sourceId, r.targetId, v);
            if (meta?.dragging) {
              session.setScrubbingRoute({
                sourceId: r.sourceId,
                targetId: r.targetId,
                amount: v,
                clientX: meta.clientX,
                clientY: meta.clientY,
              });
            }
          },
          onDragEnd: () => session.setScrubbingRoute(null),
          onRemove: () => adapter.removeRoute?.(r.sourceId, r.targetId),
          onToggleBypass: () => adapter.toggleRouteBypass?.(r.sourceId, r.targetId),
        });
        const detachAux = session.attachAuxTarget(slot, r);
        strip.pies.push({ handle, detachAux });
      }
      if (mine.length > maxEmbeddedPies) {
        const more = doc.createElement('span');
        more.className = 'mf-mod-mini-more';
        more.textContent = `+${mine.length - maxEmbeddedPies}`;
        strip.container.appendChild(more);
      }
    }
  }

  function renderPresenceDots(routes) {
    const byTarget = new Map();
    for (const r of routes) {
      if (!byTarget.has(r.targetId)) byTarget.set(r.targetId, []);
      byTarget.get(r.targetId).push(r);
    }
    for (const [targetId, vis] of targetVisuals.entries()) {
      if (vis.dotOffset === 'ring-hug') {
        applyDotOffset(vis.dotsEl, vis.cellEl, vis.dotOffset);
      }
      const list = byTarget.get(targetId) ?? [];
      vis.dotsEl.replaceChildren();
      const shown = list.slice(0, 3);
      for (const r of shown) {
        const dot = doc.createElement('span');
        dot.className = 'mf-mod-dot';
        if (r.enabled === false) dot.classList.add('is-bypassed');
        if (r.stereo) dot.classList.add('is-stereo');
        dot.style.background = getSourceColour(sourceMeta(r.sourceId));
        vis.dotsEl.appendChild(dot);
      }
    }
  }

  function render(snap) {
    if (destroyed) return;
    const routes = adapter.getRoutes?.() ?? [];
    const { drag, selectedSourceId, hoveredTargetId, hoveredPieRoute, scrubbingRoute } = snap;
    const vw = Number(win?.innerWidth) || 1280;
    const vh = Number(win?.innerHeight) || 720;

    // 1. Source element active/dragging classes
    for (const s of adapter.getSources?.() ?? []) {
      for (const el of session.getSourceElements(s.id)) {
        el.classList?.toggle?.('is-mod-selected', selectedSourceId === s.id);
        el.classList?.toggle?.('is-mod-dragging', drag?.sourceId === s.id);
      }
    }

    // 2. Presence dots on target controls
    renderPresenceDots(routes);

    // 3. Drag-eligible target halos + native setModulationRange across knob/slider/fader
    const dragSrc = drag ? sourceMeta(drag.sourceId) : null;
    const dragSrcCol = dragSrc ? getSourceColour(dragSrc) : null;
    for (const entry of session.getAllTargets()) {
      const vis = targetVisuals.get(entry.targetId);
      if (!vis) continue;
      const t = targetMeta(entry.targetId);
      const el = entry.el;

      // Visibility-aware guard: skip off-screen/hidden-tab controls (while staying active
      // in synthetic Node/mini-DOM harnesses where `getBoundingClientRect` is absent).
      let isHidden = false;
      if (el) {
        if (el.isConnected === false || el.hidden === true || el.style?.display === 'none') {
          isHidden = true;
        } else if (typeof el.getBoundingClientRect === 'function' && 'offsetParent' in el) {
          const r = el.getBoundingClientRect();
          if (r && r.width === 0 && r.height === 0 && el.offsetParent === null) {
            isHidden = true;
          }
        }
      }
      if (isHidden) continue;

      const eligible = Boolean(
        drag && (!adapter.canConnect || adapter.canConnect(drag.sourceId, entry.targetId)),
      );
      const isHoverDrag = Boolean(drag && drag.hoverTargetId === entry.targetId);
      el.classList?.toggle?.('mf-mod-eligible', eligible);
      el.classList?.toggle?.('mf-mod-hover-target', isHoverDrag);
      if (eligible && dragSrcCol) {
        el.style?.setProperty?.('--mod-halo', dragSrcCol);
      } else {
        el.style?.removeProperty?.('--mod-halo');
      }

      let arcRoute = null;
      if (drag?.preview && drag.preview.targetId === entry.targetId) {
        arcRoute = {
          sourceId: drag.sourceId,
          amount: drag.preview.amount,
          bipolar: drag.preview.bipolar,
        };
      } else if (scrubbingRoute && scrubbingRoute.targetId === entry.targetId) {
        const found = routes.find(
          (r) => r.sourceId === scrubbingRoute.sourceId && r.targetId === entry.targetId,
        );
        arcRoute = {
          sourceId: scrubbingRoute.sourceId,
          amount: scrubbingRoute.amount,
          bipolar: Boolean(found?.bipolar ?? adapter.isSourceBipolar?.(scrubbingRoute.sourceId)),
        };
      } else if (hoveredPieRoute && hoveredPieRoute.targetId === entry.targetId) {
        const found = routes.find(
          (r) => r.sourceId === hoveredPieRoute.sourceId && r.targetId === entry.targetId,
        );
        if (found) {
          arcRoute = {
            sourceId: found.sourceId,
            amount: found.amount,
            bipolar: Boolean(found.bipolar),
          };
        }
      } else if (selectedSourceId) {
        const found = routes.find(
          (r) =>
            r.sourceId === selectedSourceId && r.targetId === entry.targetId && r.enabled !== false,
        );
        if (found) {
          arcRoute = {
            sourceId: found.sourceId,
            amount: found.amount,
            bipolar: Boolean(found.bipolar),
          };
        }
      }

      if (arcRoute) {
        const fallbackDef = t?.def ?? t?.defaultValue ?? 0.5;
        const baseVal = Number(adapter.getTargetValue?.(entry.targetId) ?? fallbackDef);
        const fallbackNorm = adapter.getTargetNorm?.(entry.targetId) ?? 0.5;
        const { minNorm, maxNorm } = computeRangeNorms(
          t,
          baseVal,
          arcRoute.amount,
          arcRoute.bipolar,
          fallbackNorm,
        );
        const col = getSourceColour(sourceMeta(arcRoute.sourceId));
        const prev = vis.lastRange;
        if (
          !prev ||
          Math.abs(prev.minNorm - minNorm) >= 1e-4 ||
          Math.abs(prev.maxNorm - maxNorm) >= 1e-4 ||
          prev.col !== col
        ) {
          vis.lastRange = { minNorm, maxNorm, col };
          vis.controlHandle?.setModulationRange?.(minNorm, maxNorm, col);
        }
      } else if (vis.lastRange !== null) {
        vis.lastRange = null;
        vis.controlHandle?.setModulationRange?.(null);
      }
    }

    // 4. Pulsing drag cursor ring
    if (drag && dragSrc) {
      const col = getSourceColour(dragSrc);
      cursorRing.style.display = 'flex';
      cursorRing.style.left = `${drag.x}px`;
      cursorRing.style.top = `${drag.y}px`;
      cursorRing.style.setProperty('--ring-color', col);
      cursorRing.classList.toggle('is-locked', Boolean(drag.hoverTargetId || drag.hoverAuxRoute));

      const lvl = clamp(Math.abs(readSourceLevel(drag.sourceId)), 0.12, 1);
      cursorPulse.style.transform = `scale(${(0.45 + lvl * 0.65).toFixed(3)})`;

      if (drag.hoverAuxRoute) {
        const srcA = sourceMeta(drag.sourceId)?.short ?? drag.sourceId;
        const srcB = sourceMeta(drag.hoverAuxRoute.sourceId)?.short ?? drag.hoverAuxRoute.sourceId;
        cursorReadout.textContent = `AUX ${srcA} × ${srcB}`;
        cursorReadout.style.display = 'inline-block';
      } else if (drag.preview) {
        cursorReadout.textContent = fmtDepth(drag.preview.amount, drag.preview.bipolar);
        cursorReadout.style.display = 'inline-block';
      } else {
        cursorReadout.style.display = 'none';
      }
    } else {
      cursorRing.style.display = 'none';
    }

    // 5. Floating % scrub HUD (visible only while actively scrubbing a pie)
    if (scrubbingRoute) {
      const s = sourceMeta(scrubbingRoute.sourceId);
      const col = getSourceColour(s);
      const found = routes.find(
        (r) => r.sourceId === scrubbingRoute.sourceId && r.targetId === scrubbingRoute.targetId,
      );
      const isBi = Boolean(found?.bipolar);
      scrubHud.style.display = 'block';
      scrubHud.style.borderColor = col;
      scrubHud.style.color = col;
      scrubHud.textContent = `${s?.short ?? scrubbingRoute.sourceId} ${fmtDepth(scrubbingRoute.amount, isBi)}`;
      scrubHud.style.left = `${Math.round(clamp((scrubbingRoute.clientX ?? 200) + 18, 8, Math.max(8, vw - 110)))}px`;
      scrubHud.style.top = `${Math.round(clamp((scrubbingRoute.clientY ?? 200) - 24, 8, Math.max(8, vh - 30)))}px`;
    } else {
      scrubHud.style.display = 'none';
    }

    // 6. Floating circular pie clusters
    if (scrubbingRoute) {
      for (const p of floatingPies) {
        if (
          p.route.sourceId === scrubbingRoute.sourceId &&
          p.route.targetId === scrubbingRoute.targetId
        ) {
          p.handle.setValue(scrubbingRoute.amount, false);
        }
      }
      return;
    }

    if (drag) {
      for (const p of floatingPies) {
        const hit =
          drag.hoverAuxRoute &&
          drag.hoverAuxRoute.sourceId === p.route.sourceId &&
          drag.hoverAuxRoute.targetId === p.route.targetId;
        p.handle.setDropHighlight(Boolean(hit));
      }
      return;
    }

    const desired = [];
    const overflowBadges = [];
    const shownCountByTarget = new Map();

    if (selectedSourceId) {
      for (const r of routes) {
        if (r.sourceId !== selectedSourceId) continue;
        const entry = session.getTargetEntry(r.targetId);
        if (!entry || entry.el.isConnected === false) continue;
        const rect = entry.el.getBoundingClientRect?.();
        if (!rect || rect.width <= 0 || rect.height <= 0) continue;
        desired.push({
          route: r,
          x: rect.right - pieSize * 0.65,
          y: rect.top - 4,
          emphasis: true,
        });
        shownCountByTarget.set(r.targetId, (shownCountByTarget.get(r.targetId) ?? 0) + 1);
      }
    }

    if (hoveredTargetId) {
      const entry = session.getTargetEntry(hoveredTargetId);
      if (entry && entry.el.isConnected !== false) {
        const rect = entry.el.getBoundingClientRect?.();
        if (rect && rect.width > 0 && rect.height > 0) {
          const alreadyShown = shownCountByTarget.get(hoveredTargetId) ?? 0;
          const tRoutes = routes.filter(
            (r) => r.targetId === hoveredTargetId && r.sourceId !== selectedSourceId,
          );
          const remainingSlots = Math.max(0, maxInlinePies - alreadyShown);
          const shownExtra = tRoutes.slice(0, remainingSlots);
          const overflowCount = Math.max(0, tRoutes.length - shownExtra.length);
          const stepY = pieSize + 3;
          const baseY = alreadyShown > 0 ? rect.top - 4 + alreadyShown * stepY : rect.top - 4;
          const pieX = rect.right - pieSize * 0.65;
          shownExtra.forEach((r, idx) => {
            desired.push({
              route: r,
              x: pieX,
              y: baseY + idx * stepY,
              emphasis: false,
            });
          });
          if (overflowCount > 0) {
            const totalShown = alreadyShown + shownExtra.length;
            overflowBadges.push({
              targetId: hoveredTargetId,
              count: overflowCount,
              x: pieX,
              y: rect.top - 4 + totalShown * stepY,
            });
          }
        }
      }
    }

    const nextKey = [
      ...desired.map(
        (d) =>
          `${d.route.sourceId}:${d.route.targetId}:${Math.round(d.x)}:${Math.round(d.y)}:${d.route.enabled !== false}:${(Number(d.route.amount) || 0).toFixed(2)}:${d.route.aux ?? ''}:${Boolean(d.route.bipolar)}:${Boolean(d.route.stereo)}`,
      ),
      ...overflowBadges.map(
        (b) => `ov:${b.targetId}:${b.count}:${Math.round(b.x)}:${Math.round(b.y)}`,
      ),
    ].join('|');

    if (nextKey !== lastFloatingKey) {
      clearFloatingPies();
      for (const d of desired) {
        mountOneFloatingPie(d.route, d.x, d.y, d.emphasis);
      }
      for (const b of overflowBadges) {
        mountOverflowBadge(b.targetId, b.count, b.x, b.y);
      }
      lastFloatingKey = nextKey;
    }
  }

  function syncEmbeddedIfNeeded() {
    if (destroyed) return;
    const routes = adapter.getRoutes?.() ?? [];
    const sig = routes
      .map(
        (r) =>
          `${r.sourceId}:${r.targetId}:${(Number(r.amount) || 0).toFixed(2)}:${r.enabled !== false}:${r.aux ?? ''}:${Boolean(r.bipolar)}:${Boolean(r.stereo)}`,
      )
      .join('|');
    if (sig !== lastEmbeddedSig) {
      lastEmbeddedSig = sig;
      renderEmbeddedStrips(routes);
    }
  }

  const unsub = session.subscribe((snap) => {
    syncEmbeddedIfNeeded();
    render(snap);
  });

  const onViewportChange = () => {
    if (floatingPies.length > 0) {
      lastFloatingKey = '';
      render(session.getSnapshot());
    }
  };
  win?.addEventListener?.('scroll', onViewportChange, true);
  win?.addEventListener?.('resize', onViewportChange);

  return {
    session,
    registerTarget,
    registerTargetVisual: registerTarget,
    registerEmbeddedStrip,
    setSourceLevels(levelMap) {
      lastSourceLevels = levelMap ?? new Map();
      const snap = session.getSnapshot();
      if (snap.drag) {
        const lvl = clamp(Math.abs(readSourceLevel(snap.drag.sourceId)), 0.12, 1);
        cursorPulse.style.transform = `scale(${(0.45 + lvl * 0.65).toFixed(3)})`;
      }
    },
    setTargetModulation(targetId, input, colour) {
      const vis = targetVisuals.get(targetId);
      vis?.controlHandle?.setModulation?.(input, colour);
    },
    openTargetContextMenu(targetId, coords = {}) {
      const vis = targetVisuals.get(targetId);
      return openContextMenu({
        anchor: vis?.cellEl ?? null,
        mountTarget: mountRoot,
        ...coords,
        ...buildTargetContextMenu(targetId)(),
      });
    },
    openRouteContextMenu(route, coords = {}) {
      return openContextMenu({
        mountTarget: mountRoot,
        ...coords,
        ...buildPieContextMenu(route)(),
      });
    },
    refresh() {
      lastFloatingKey = '';
      lastEmbeddedSig = '';
      syncEmbeddedIfNeeded();
      render(session.getSnapshot());
    },
    destroy() {
      if (destroyed) return;
      destroyed = true;
      unsub();
      clearFloatingPies();
      win?.removeEventListener?.('scroll', onViewportChange, true);
      win?.removeEventListener?.('resize', onViewportChange);
      for (const targetId of [...targetVisuals.keys()]) {
        const vis = targetVisuals.get(targetId);
        vis?.controlHandle?.setModulation?.(null);
        unregisterTarget(targetId);
      }
      for (const strip of embeddedStrips.values()) {
        for (const p of strip.pies) {
          p.detachAux?.();
          p.handle.destroy();
        }
        strip.pies = [];
        strip.container.replaceChildren();
      }
      embeddedStrips.clear();
      overlayLayer.remove?.();
      cursorRing.remove?.();
      scrubHud.remove?.();
      if (ownsSession) {
        session.destroy();
      }
    },
  };
}
