// @ts-self-types="./grid.d.ts"
// Reusable Euro Grid / Free Layout Surface for Manifold UI Web (`mountGridSurface`).
// Place Rack modules OR any raw Manifold widget directly on a snap-to-cell grid,
// drag titles to reposition, drag bottom-right corner handles to stretch colSpan x rowSpan.
// Supports both `packing: 'push'` (sliding push-down) and `packing: 'strict'` (Eurorack rail,
// never shoves other bolted modules out of the way). Zero external dependencies.

import { finishMount, onThemeChange, resolveTheme, withAlpha } from './theme.js';
import { enableTouchSurface } from './touch-drag.js';

const clamp = (v, lo, hi) => Math.max(lo, Math.min(hi, v));

function overlaps(a, b) {
  return (
    a.col < b.col + b.colSpan &&
    a.col + a.colSpan > b.col &&
    a.row < b.row + b.rowSpan &&
    a.row + a.rowSpan > b.row
  );
}

/** Resolve collisions by pushing colliding tiles downward and compacting vacated rows upward. */
export function resolvePushLayout(items, anchorId, cols) {
  const next = items.map((it) => ({
    ...it,
    colSpan: clamp(Math.round(it.colSpan), 1, cols),
    rowSpan: Math.max(1, Math.round(it.rowSpan)),
    col: clamp(Math.round(it.col), 0, Math.max(0, cols - clamp(Math.round(it.colSpan), 1, cols))),
    row: Math.max(0, Math.round(it.row)),
  }));
  const fixed = new Set(anchorId ? [anchorId] : []);
  // 1. Push overlapping non-fixed tiles down below the colliding tile
  for (let pass = 0; pass < next.length * 4 + 4; pass++) {
    let moved = false;
    for (let i = 0; i < next.length; i++) {
      for (let j = 0; j < next.length; j++) {
        if (i === j) continue;
        const a = next[i];
        const b = next[j];
        if (!overlaps(a, b)) continue;
        const target = fixed.has(a.id) ? b : fixed.has(b.id) ? a : b.row >= a.row ? b : a;
        const pusher = target === b ? a : b;
        const nextRow = pusher.row + pusher.rowSpan;
        if (target.row < nextRow) {
          target.row = nextRow;
          moved = true;
        }
      }
    }
    if (!moved) break;
  }
  // 2. Compact non-fixed tiles upward into vacated space (no runaway cascade)
  const order = [...next].sort((a, b) => a.row - b.row || a.col - b.col);
  for (const tile of order) {
    if (fixed.has(tile.id)) continue;
    while (tile.row > 0) {
      const test = { ...tile, row: tile.row - 1 };
      if (next.some((other) => other.id !== tile.id && overlaps(test, other))) break;
      tile.row -= 1;
    }
  }
  return next;
}

/** Check if dropping candidate onto a single overlapping tile in Strict mode allows a clean 1-for-1 swap. */
function findStrictSwap(items, candidate, orig, cols) {
  if (
    candidate.col < 0 ||
    candidate.row < 0 ||
    candidate.colSpan < 1 ||
    candidate.rowSpan < 1 ||
    candidate.col + candidate.colSpan > cols
  ) {
    return null;
  }
  const hits = items.filter((other) => other.id !== candidate.id && overlaps(candidate, other));
  if (hits.length !== 1) return null;
  const target = hits[0];
  // Candidate takes target's top-left (clamped to cols); target takes candidate's original top-left (clamped to cols)
  const candPlaced = {
    ...candidate,
    col: clamp(target.col, 0, cols - candidate.colSpan),
    row: target.row,
  };
  const targetPlaced = {
    ...target,
    col: clamp(orig.col, 0, cols - target.colSpan),
    row: orig.row,
  };
  if (overlaps(candPlaced, targetPlaced)) return null;
  for (const other of items) {
    if (other.id === candidate.id || other.id === target.id) continue;
    if (overlaps(candPlaced, other) || overlaps(targetPlaced, other)) return null;
  }
  return { candPlaced, targetId: target.id, targetPlaced };
}

/** Strict Eurorack rail check: returns true only if candidate collides with zero other tiles. */
export function canPlaceStrict(items, candidate, cols) {
  if (
    candidate.col < 0 ||
    candidate.row < 0 ||
    candidate.colSpan < 1 ||
    candidate.rowSpan < 1 ||
    candidate.col + candidate.colSpan > cols
  ) {
    return false;
  }
  for (const other of items) {
    if (other.id === candidate.id) continue;
    if (overlaps(candidate, other)) return false;
  }
  return true;
}

function resolvePalette(theme, key) {
  if (!key) return theme.accent;
  if (key.startsWith('#') || key.startsWith('rgb')) return key;
  return theme.palette?.[key]?.colour ?? theme.accent;
}

export function mountGridSurface(element, spec = {}) {
  const cols = clamp(Math.round(spec.cols ?? 12), 2, 24);
  const rowHeight = Math.max(36, Math.round(spec.rowHeight ?? 62));
  const gap = Math.max(4, Math.round(spec.gap ?? 8));
  let packing = spec.packing === 'strict' ? 'strict' : 'push';
  const editable = spec.editable !== false;
  const onLayoutChange = typeof spec.onLayoutChange === 'function' ? spec.onLayoutChange : () => {};

  const items = (spec.items ?? []).map((it, i) => ({
    id: it.id ?? `tile-${i + 1}`,
    title: it.title ?? it.id ?? `Tile ${i + 1}`,
    subtitle: it.subtitle ?? '',
    palette: it.palette ?? '',
    col: Math.max(0, Math.round(it.col ?? 0)),
    row: Math.max(0, Math.round(it.row ?? 0)),
    colSpan: clamp(Math.round(it.colSpan ?? 4), 1, cols),
    rowSpan: Math.max(1, Math.round(it.rowSpan ?? 2)),
    minColSpan: clamp(Math.round(it.minColSpan ?? 2), 1, cols),
    minRowSpan: Math.max(1, Math.round(it.minRowSpan ?? 1)),
    render: it.render,
    headerActions: it.headerActions,
  }));

  if (packing === 'push') {
    const normalized = resolvePushLayout(items, null, cols);
    for (let i = 0; i < items.length; i++) Object.assign(items[i], normalized[i]);
  }

  const surface = document.createElement('div');
  surface.className = 'mf-euro-grid';
  surface.style.position = 'relative';
  surface.style.display = 'grid';
  surface.style.gridTemplateColumns = `repeat(${cols}, minmax(0, 1fr))`;
  surface.style.gridAutoRows = `${rowHeight}px`;
  surface.style.gap = `${gap}px`;
  surface.style.padding = `${gap}px`;
  surface.style.borderRadius = 'var(--mf-radius-card, 3px)';
  surface.style.border = '1px solid var(--mf-border)';
  surface.style.background = 'var(--mf-surface-well)';
  surface.style.boxSizing = 'border-box';
  surface.style.userSelect = 'none';
  element.replaceChildren(surface);

  // Subtle drop preview ghost
  const ghost = document.createElement('div');
  ghost.style.display = 'none';
  ghost.style.pointerEvents = 'none';
  ghost.style.borderRadius = 'var(--mf-radius-card, 3px)';
  ghost.style.zIndex = '5';
  surface.append(ghost);

  const tiles = new Map(); // id -> { card, body, head, accentBar, cleanup }
  let activeDrag = null;

  function applyBackgroundRails() {
    const theme = resolveTheme(element);
    const cellColor = withAlpha(theme.surfaces.grid, theme.mode === 'light' ? 0.6 : 0.45);
    surface.style.backgroundImage = `linear-gradient(to right, ${cellColor} 1px, transparent 1px), linear-gradient(to bottom, ${cellColor} 1px, transparent 1px)`;
    surface.style.backgroundSize = `calc((100% - ${gap}px) / ${cols}) ${rowHeight + gap}px`;
    surface.style.backgroundPosition = `${gap}px ${gap}px`;
    for (const item of items) {
      const entry = tiles.get(item.id);
      if (entry?.accentBar) {
        entry.accentBar.style.background = resolvePalette(theme, item.palette);
      }
    }
  }

  function applyPositions() {
    for (const item of items) {
      const entry = tiles.get(item.id);
      if (!entry) continue;
      entry.card.style.gridColumn = `${item.col + 1} / span ${item.colSpan}`;
      entry.card.style.gridRow = `${item.row + 1} / span ${item.rowSpan}`;
    }
  }

  function snapshotLayout() {
    return items.map(({ id, col, row, colSpan, rowSpan }) => ({ id, col, row, colSpan, rowSpan }));
  }

  function cellMetrics() {
    const rect = surface.getBoundingClientRect();
    const innerW = Math.max(120, rect.width - gap * 2);
    const colW = (innerW - gap * (cols - 1)) / cols;
    return { rect, colStep: colW + gap, rowStep: rowHeight + gap };
  }

  function buildTile(item) {
    const card = document.createElement('section');
    card.className = 'mf-card mf-grid-tile';
    card.dataset.tileId = item.id;
    card.style.position = 'relative';
    card.style.display = 'flex';
    card.style.flexDirection = 'column';
    card.style.minWidth = '0';
    card.style.minHeight = '0';
    card.style.overflow = 'hidden';
    card.style.padding = '0';
    card.style.zIndex = '2';

    const accentBar = document.createElement('div');
    accentBar.style.height = '2.5px';
    accentBar.style.flex = 'none';
    accentBar.style.background = resolvePalette(resolveTheme(element), item.palette);

    const head = document.createElement('div');
    head.style.display = 'flex';
    head.style.alignItems = 'center';
    head.style.justifyContent = 'space-between';
    head.style.gap = '6px';
    head.style.padding = '5px 8px';
    head.style.borderBottom = '1px solid var(--mf-border)';
    head.style.background = 'var(--mf-surface-alt)';
    head.style.cursor = editable ? 'grab' : 'default';
    head.style.flex = 'none';

    const titleWrap = document.createElement('div');
    titleWrap.style.display = 'flex';
    titleWrap.style.alignItems = 'center';
    titleWrap.style.gap = '6px';
    titleWrap.style.minWidth = '0';

    if (editable) {
      const grip = document.createElement('span');
      grip.textContent = '⋮⋮';
      grip.style.color = 'var(--mf-text-dim)';
      grip.style.fontSize = '10px';
      grip.style.letterSpacing = '-1px';
      titleWrap.append(grip);
    }

    const titleEl = document.createElement('strong');
    titleEl.textContent = item.title;
    titleEl.style.fontSize = '10.5px';
    titleEl.style.fontWeight = '700';
    titleEl.style.letterSpacing = '0.05em';
    titleEl.style.textTransform = 'uppercase';
    titleEl.style.color = 'var(--mf-text)';
    titleEl.style.whiteSpace = 'nowrap';
    titleEl.style.overflow = 'hidden';
    titleEl.style.textOverflow = 'ellipsis';
    titleWrap.append(titleEl);

    if (item.subtitle) {
      const sub = document.createElement('span');
      sub.textContent = item.subtitle;
      sub.style.fontSize = '9.5px';
      sub.style.color = 'var(--mf-text-dim)';
      sub.style.fontFamily = 'var(--mf-mono)';
      titleWrap.append(sub);
    }

    const actions = document.createElement('div');
    actions.style.display = 'inline-flex';
    actions.style.alignItems = 'center';
    actions.style.gap = '4px';
    if (typeof item.headerActions === 'function') item.headerActions(actions);
    head.append(titleWrap, actions);

    const body = document.createElement('div');
    body.className = 'mf-grid-tile-body';
    body.style.flex = '1 1 auto';
    body.style.minHeight = '0';
    body.style.padding = '8px';
    body.style.overflow = 'auto';
    body.style.display = 'flex';
    body.style.flexDirection = 'column';
    body.style.gap = '6px';

    card.append(accentBar, head, body);

    if (editable) {
      const resizeHandle = document.createElement('div');
      resizeHandle.title = 'Drag to resize tile';
      resizeHandle.style.position = 'absolute';
      resizeHandle.style.right = '0';
      resizeHandle.style.bottom = '0';
      resizeHandle.style.width = '14px';
      resizeHandle.style.height = '14px';
      resizeHandle.style.cursor = 'nwse-resize';
      resizeHandle.style.zIndex = '4';
      resizeHandle.style.background =
        'linear-gradient(135deg, transparent 48%, var(--mf-border-strong) 50%, transparent 56%, var(--mf-border-strong) 72%)';
      card.append(resizeHandle);

      const startDrag = (mode, e) => {
        if (activeDrag && activeDrag.pointerId !== e.pointerId) return;
        if (e.pointerType === 'mouse' && e.button !== undefined && e.button !== 0) return;
        if (mode === 'move' && e.target.closest?.('button, input, select, canvas, .mf-dropdown'))
          return;
        e.preventDefault();
        try {
          e.currentTarget?.setPointerCapture?.(e.pointerId);
        } catch {}
        activeDrag = {
          mode,
          pointerId: e.pointerId,
          item,
          startX: e.clientX,
          startY: e.clientY,
          orig: { col: item.col, row: item.row, colSpan: item.colSpan, rowSpan: item.rowSpan },
          baseLayout: items.map((it) => ({
            id: it.id,
            col: it.col,
            row: it.row,
            colSpan: it.colSpan,
            rowSpan: it.rowSpan,
          })),
          candidate: { ...item },
          swap: null,
          valid: true,
        };
        card.style.zIndex = '10';
        card.style.opacity = '0.92';
        updateGhost(activeDrag.candidate, true);
      };

      enableTouchSurface(head);
      enableTouchSurface(resizeHandle);
      head.addEventListener('pointerdown', (e) => startDrag('move', e));
      resizeHandle.addEventListener('pointerdown', (e) => startDrag('resize', e));
      head.addEventListener('lostpointercapture', () => finishDrag(false));
      resizeHandle.addEventListener('lostpointercapture', () => finishDrag(false));
    }

    surface.append(card);
    const cleanup = typeof item.render === 'function' ? item.render(body, item) : null;
    tiles.set(item.id, { card, body, head, accentBar, cleanup });
  }

  function updateGhost(cand, valid) {
    const theme = resolveTheme(element);
    ghost.style.display = 'block';
    ghost.style.gridColumn = `${cand.col + 1} / span ${cand.colSpan}`;
    ghost.style.gridRow = `${cand.row + 1} / span ${cand.rowSpan}`;
    const col = valid ? theme.accent : theme.status.err;
    ghost.style.background = withAlpha(col, 0.16);
    ghost.style.border = `1.5px dashed ${col}`;
  }

  const onPointerMove = (e) => {
    if (!activeDrag || (activeDrag.pointerId !== undefined && e.pointerId !== activeDrag.pointerId))
      return;
    e.preventDefault();
    const { colStep, rowStep } = cellMetrics();
    const dCol = Math.round((e.clientX - activeDrag.startX) / colStep);
    const dRow = Math.round((e.clientY - activeDrag.startY) / rowStep);
    const it = activeDrag.item;
    const cand = { ...activeDrag.orig, id: it.id };
    if (activeDrag.mode === 'move') {
      cand.col = clamp(activeDrag.orig.col + dCol, 0, cols - cand.colSpan);
      cand.row = Math.max(0, activeDrag.orig.row + dRow);
    } else {
      cand.colSpan = clamp(activeDrag.orig.colSpan + dCol, it.minColSpan, cols - cand.col);
      cand.rowSpan = Math.max(it.minRowSpan, activeDrag.orig.rowSpan + dRow);
    }
    activeDrag.candidate = cand;
    activeDrag.swap = null;

    if (packing === 'push') {
      activeDrag.valid = true;
      updateGhost(cand, true);
      // Always recompute from pre-drag baseLayout so dragging back restores displaced tiles cleanly!
      const fresh = activeDrag.baseLayout.map((b) =>
        b.id === it.id ? { ...b, ...cand } : { ...b },
      );
      const resolved = resolvePushLayout(fresh, it.id, cols);
      for (let i = 0; i < items.length; i++) Object.assign(items[i], resolved[i]);
      applyPositions();
    } else {
      const fitsDirect = canPlaceStrict(items, cand, cols);
      if (fitsDirect) {
        activeDrag.valid = true;
        updateGhost(cand, true);
      } else if (activeDrag.mode === 'move') {
        const swap = findStrictSwap(items, cand, activeDrag.orig, cols);
        activeDrag.swap = swap;
        activeDrag.valid = Boolean(swap);
        updateGhost(swap ? swap.candPlaced : cand, activeDrag.valid);
      } else {
        activeDrag.valid = false;
        updateGhost(cand, false);
      }
    }
  };

  const finishDrag = (commit) => {
    if (!activeDrag) return;
    const { item, candidate, valid, swap, baseLayout } = activeDrag;
    const entry = tiles.get(item.id);
    if (entry) {
      entry.card.style.zIndex = '2';
      entry.card.style.opacity = '1';
    }
    ghost.style.display = 'none';
    if (commit && valid) {
      if (packing === 'push') {
        const fresh = baseLayout.map((b) => (b.id === item.id ? { ...b, ...candidate } : { ...b }));
        const resolved = resolvePushLayout(fresh, item.id, cols);
        for (let i = 0; i < items.length; i++) Object.assign(items[i], resolved[i]);
      } else if (swap) {
        Object.assign(item, swap.candPlaced);
        const other = items.find((x) => x.id === swap.targetId);
        if (other) Object.assign(other, swap.targetPlaced);
      } else {
        Object.assign(item, candidate);
      }
      applyPositions();
      onLayoutChange(snapshotLayout());
    } else {
      // Restore pre-drag layout cleanly on cancel or invalid drop
      for (let i = 0; i < items.length; i++) Object.assign(items[i], baseLayout[i]);
      applyPositions();
    }
    activeDrag = null;
  };

  const onPointerUp = () => finishDrag(true);
  const onPointerCancel = () => finishDrag(false);

  window.addEventListener?.('pointermove', onPointerMove);
  window.addEventListener?.('pointerup', onPointerUp);
  window.addEventListener?.('pointercancel', onPointerCancel);
  window.addEventListener?.('blur', onPointerCancel);

  for (const item of items) buildTile(item);
  applyPositions();
  applyBackgroundRails();
  const unsubTheme = onThemeChange(applyBackgroundRails);

  return finishMount(
    {
      getLayout: snapshotLayout,
      setLayout(rects) {
        const byId = new Map((rects ?? []).map((r) => [r.id, r]));
        for (const it of items) {
          const r = byId.get(it.id);
          if (!r) continue;
          if (r.col !== undefined) it.col = clamp(Math.round(r.col), 0, cols - 1);
          if (r.row !== undefined) it.row = Math.max(0, Math.round(r.row));
          if (r.colSpan !== undefined)
            it.colSpan = clamp(Math.round(r.colSpan), it.minColSpan, cols - it.col);
          if (r.rowSpan !== undefined) it.rowSpan = Math.max(it.minRowSpan, Math.round(r.rowSpan));
        }
        if (packing === 'push') {
          const resolved = resolvePushLayout(items, null, cols);
          for (let i = 0; i < items.length; i++) Object.assign(items[i], resolved[i]);
        }
        applyPositions();
      },
      setPacking(next) {
        packing = next === 'strict' ? 'strict' : 'push';
      },
      getPacking: () => packing,
      getBody(id) {
        return tiles.get(id)?.body ?? null;
      },
      addItem(next) {
        const it = {
          id: next.id ?? `tile-${items.length + 1}`,
          title: next.title ?? next.id ?? 'Tile',
          subtitle: next.subtitle ?? '',
          palette: next.palette ?? '',
          col: Math.max(0, Math.round(next.col ?? 0)),
          row: Math.max(0, Math.round(next.row ?? 0)),
          colSpan: clamp(Math.round(next.colSpan ?? 4), 1, cols),
          rowSpan: Math.max(1, Math.round(next.rowSpan ?? 2)),
          minColSpan: clamp(Math.round(next.minColSpan ?? 2), 1, cols),
          minRowSpan: Math.max(1, Math.round(next.minRowSpan ?? 1)),
          render: next.render,
          headerActions: next.headerActions,
        };
        items.push(it);
        const resolved = resolvePushLayout(items, it.id, cols);
        for (let i = 0; i < items.length; i++) Object.assign(items[i], resolved[i]);
        buildTile(it);
        applyPositions();
        onLayoutChange(snapshotLayout());
      },
      removeItem(id) {
        const idx = items.findIndex((i) => i.id === id);
        if (idx < 0) return;
        items.splice(idx, 1);
        const entry = tiles.get(id);
        if (entry) {
          if (typeof entry.cleanup === 'function') entry.cleanup();
          else entry.cleanup?.destroy?.();
          entry.card.remove();
          tiles.delete(id);
        }
        onLayoutChange(snapshotLayout());
      },
      destroy() {
        window.removeEventListener?.('pointermove', onPointerMove);
        window.removeEventListener?.('pointerup', onPointerUp);
        window.removeEventListener?.('pointercancel', onPointerCancel);
        window.removeEventListener?.('blur', onPointerCancel);
        unsubTheme();
        for (const entry of tiles.values()) {
          if (typeof entry.cleanup === 'function') entry.cleanup();
          else entry.cleanup?.destroy?.();
        }
        tiles.clear();
      },
    },
    spec,
  );
}
