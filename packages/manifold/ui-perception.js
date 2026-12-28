// @ts-self-types="./ui-perception.d.ts"
// Zero-browser deterministic UI layout solver, compact semantic SVG wireframe
// generator, and non-blocking advisory faceplate linter for Manifold Devices
// (`device.present` / auto-grouped faces) and standalone `index.html` apps.
//
// Advisory only: never blocks creative freedom or restricts users who
// intentionally put long text, lore, or custom web chrome on their instrument.
import { createViewCollector } from './device-live.js';
import { THEME_SPEC, UI_METRICS } from './ui/ui-spec.generated.js';

const DEFAULT_METRICS = Object.freeze({
  gutter: THEME_SPEC?.['manifold-slate']?.spacing?.gutter ?? 8,
  cardPad: THEME_SPEC?.['manifold-slate']?.spacing?.cardPad ?? 10,
  controlGap: THEME_SPEC?.['manifold-slate']?.spacing?.controlGap ?? 6,
  controlHeight: THEME_SPEC?.['manifold-slate']?.spacing?.controlHeight ?? 24,
  cardHeaderHeight: 22,
  headerHeight: 42,
  presetBarHeight: 34,
  twoColumnBreakpoint: UI_METRICS?.twoColumnBreakpoint ?? 560,
  knobSize: UI_METRICS?.knobSize ?? 52,
  knobCellWidth: UI_METRICS?.knobCellWidth ?? 72,
  faderHeight: UI_METRICS?.faderHeight ?? 148,
  donutSize: UI_METRICS?.donutSize ?? 56,
  scopeHeight: UI_METRICS?.scopeHeight ?? 124,
  spectrumHeight: UI_METRICS?.spectrumHeight ?? 124,
  vectorscopeHeight: UI_METRICS?.vectorscopeHeight ?? 136,
  loudnessHeight: UI_METRICS?.loudnessHeight ?? 124,
  adsrHeight: UI_METRICS?.adsrHeight ?? 132,
  eqHeight: UI_METRICS?.eqHeight ?? 168,
  spatialPannerHeight: UI_METRICS?.spatialPannerHeight ?? 176,
  stepGridHeight: UI_METRICS?.stepGridHeight ?? 144,
  keyboardHeight: UI_METRICS?.keyboardHeight ?? 86,
  xypadHeight: UI_METRICS?.xypadHeight ?? 132,
  buttonHeight: UI_METRICS?.buttonHeight ?? 26,
  tabHeight: UI_METRICS?.tabHeight ?? 26,
  wavetableHeight: UI_METRICS?.wavetableHeight ?? 136,
  timelineHeight: UI_METRICS?.timelineHeight ?? 180,
  waveformHeight: UI_METRICS?.waveformHeight ?? 96,
  euclideanHeight: UI_METRICS?.euclideanHeight ?? 148,
  granularHeight: UI_METRICS?.granularHeight ?? 124,
  dynamicsHistoryHeight: UI_METRICS?.dynamicsHistoryHeight ?? 116,
});

const VISUALIZER_TYPES = new Set([
  'scope',
  'spectrum',
  'vectorscope',
  'loudness',
  'meter',
  'curve',
  'filter-response',
  'waveform',
  'dynamics-history',
]);

const INTERACTIVE_DSP_TYPES = new Set([
  'adsr',
  'eq',
  'spatial-panner',
  'step-grid',
  'xypad',
  'wavetable',
  'timeline',
  'euclidean',
  'granular',
]);

const DECK_TYPES = new Set(['keyboard']);

function escXml(str) {
  return String(str ?? '')
    .replaceAll('&', '&amp;')
    .replaceAll('<', '&lt;')
    .replaceAll('>', '&gt;')
    .replaceAll('"', '&quot;');
}

function round1(n) {
  return Math.round(n * 10) / 10;
}

function wordCount(text) {
  const s = String(text ?? '').trim();
  return s ? s.split(/\s+/).length : 0;
}

function estimateTextHeight(text, width, fontSize = 11) {
  const s = String(text ?? '').trim();
  if (!s) return 0;
  const charsPerLine = Math.max(12, Math.floor(width / (fontSize * 0.56)));
  const lines = s
    .split('\n')
    .reduce((acc, para) => acc + Math.max(1, Math.ceil(para.length / charsPerLine)), 0);
  return Math.max(16, lines * Math.round(fontSize * 1.45));
}

function styleNumber(node, key, fallback) {
  const v = node?.style?.[key] ?? node?.[key];
  return typeof v === 'number' && Number.isFinite(v) && v > 0 ? v : fallback;
}

/**
 * Group a run of flat items (no layout containers) into titled cards in a
 * 1–3 column grid, mirroring how `mountDeviceView` and native `egui` lay out
 * grouped flat controls (both at top level and inside `ui.tabs()` panels).
 */
function groupFlatItems(items, metrics, idPrefix = 'auto') {
  const grouped = new Map();
  const decks = [];
  for (const item of items) {
    if (!item) continue;
    if (item.type === 'keyboard') {
      decks.push(item);
      continue;
    }
    const groupName = item.group || 'Controls';
    let list = grouped.get(groupName);
    if (!list) {
      list = [];
      grouped.set(groupName, list);
    }
    list.push(item);
  }

  const cards = [];
  for (const [title, children] of grouped.entries()) {
    cards.push({
      id: `${idPrefix}-group-${title.toLowerCase().replace(/[^a-z0-9]+/g, '-')}`,
      type: 'group',
      title,
      children,
    });
  }

  const root = [];
  if (cards.length > 1) {
    const cols = Math.min(3, cards.length);
    root.push({
      id: `${idPrefix}-grid`,
      type: 'grid',
      columns: cols,
      gap: metrics.gutter,
      children: cards,
    });
  } else if (cards.length === 1) {
    root.push(cards[0]);
  }
  for (const deck of decks) {
    root.push({
      id: `${idPrefix}-deck`,
      type: 'group',
      title: 'Play',
      span: 'full',
      children: [deck],
    });
  }
  return root;
}

const CONTAINER_TYPES = new Set(['group', 'row', 'column', 'grid', 'tabs']);

/**
 * Normalize a view tree into grouped cards mirroring how `mountDeviceView` and
 * native `egui` lay it out — including flat grouped children inside `ui.tabs()`
 * panels and any trailing unplaced controls appended after top-level containers.
 */
function normalizeViewTree(view, metrics, idPrefix = 'auto') {
  const items = Array.isArray(view) ? view : [];
  const hasContainers = items.some((n) => CONTAINER_TYPES.has(n?.type));
  if (!hasContainers) return groupFlatItems(items, metrics, idPrefix);

  const out = [];
  let flatRun = [];
  let runIdx = 0;
  const flushFlat = () => {
    if (!flatRun.length) return;
    // Preserve lone keyboards/standalone decks without wrapping if it's just one deck item,
    // otherwise group flat parameters/controls by their `group` into cards/grid.
    const onlyDecks = flatRun.every((n) => n?.type === 'keyboard');
    if (onlyDecks) {
      out.push(...flatRun);
    } else {
      out.push(...groupFlatItems(flatRun, metrics, `${idPrefix}-r${runIdx++}`));
    }
    flatRun = [];
  };

  for (const item of items) {
    if (!item) continue;
    if (CONTAINER_TYPES.has(item.type)) {
      flushFlat();
      if (item.type === 'tabs') {
        out.push({
          ...item,
          tabs: (item.tabs ?? []).map((tab, tIdx) => ({
            ...tab,
            children: normalizeViewTree(
              tab.children ?? [],
              metrics,
              `${idPrefix}-tab-${tab.id ?? tIdx}`,
            ),
          })),
        });
      } else if (Array.isArray(item.children)) {
        out.push({
          ...item,
          children: item.children.map((ch, cIdx) =>
            ch?.type === 'tabs' ? normalizeViewTree([ch], metrics, `${idPrefix}-c${cIdx}`)[0] : ch,
          ),
        });
      } else {
        out.push(item);
      }
    } else {
      flatRun.push(item);
    }
  }
  flushFlat();
  return out;
}

function classifyRole(node) {
  const t = node?.type ?? 'unknown';
  if (VISUALIZER_TYPES.has(t)) return 'visualizer';
  if (DECK_TYPES.has(t)) return 'deck';
  if (t === 'label') return 'text';
  if (t === 'button' && Array.isArray(node.notes) && node.notes.length > 0) return 'deck';
  if (t === 'parameter' || t === 'control' || t === 'button' || INTERACTIVE_DSP_TYPES.has(t)) {
    return 'control';
  }
  if (t === 'group' && Array.isArray(node.children) && node.children.length > 0) {
    const roles = new Set(node.children.map(classifyRole));
    if (roles.size === 1) return [...roles][0];
    if (roles.has('deck') && !roles.has('control')) return 'deck';
    if (roles.has('visualizer') && !roles.has('control') && !roles.has('deck')) return 'visualizer';
  }
  return 'container';
}

function measureLeafHeight(node, width, metrics) {
  const explicit = styleNumber(node, 'height', 0);
  if (explicit > 0) return explicit;
  switch (node.type) {
    case 'parameter':
    case 'control': {
      const w = node.widget ?? 'slider';
      if (w === 'knob' || w === 'encoder') return metrics.knobSize + 24;
      if (w === 'fader') return metrics.faderHeight + 24;
      return metrics.controlHeight;
    }
    case 'button':
      return Array.isArray(node.notes) && node.notes.length ? 64 : metrics.buttonHeight;
    case 'label':
      return estimateTextHeight(
        node.label ?? node.text ?? '',
        width,
        styleNumber(node, 'fontSize', 11),
      );
    case 'scope':
      return metrics.scopeHeight;
    case 'spectrum':
      return metrics.spectrumHeight;
    case 'vectorscope':
      return metrics.vectorscopeHeight;
    case 'loudness':
      return metrics.loudnessHeight;
    case 'meter':
      return 18;
    case 'adsr':
      return metrics.adsrHeight;
    case 'eq':
      return metrics.eqHeight;
    case 'spatial-panner':
      return metrics.spatialPannerHeight;
    case 'step-grid':
      return metrics.stepGridHeight;
    case 'xypad':
      return metrics.xypadHeight;
    case 'keyboard':
      return metrics.keyboardHeight;
    case 'curve':
    case 'filter-response':
      return 112;
    case 'wavetable':
      return metrics.wavetableHeight;
    case 'timeline':
      return metrics.timelineHeight;
    case 'waveform':
      return metrics.waveformHeight;
    case 'euclidean':
      return metrics.euclideanHeight;
    case 'granular':
      return metrics.granularHeight;
    case 'dynamics-history':
      return metrics.dynamicsHistoryHeight;
    default:
      return metrics.controlHeight;
  }
}

function measureNode(node, width, metrics) {
  const pad = styleNumber(node, 'padding', metrics.cardPad);
  const gap = styleNumber(node, 'gap', metrics.controlGap);
  const t = node.type;

  if (t === 'group') {
    const innerW = Math.max(80, width - pad * 2);
    const children = node.children ?? [];
    const cols = Math.max(1, Number(node.columns ?? 1));
    const headH = node.title || node.label ? metrics.cardHeaderHeight : 0;
    let bodyH = 0;
    if (cols > 1 && children.length > 1) {
      const colW = (innerW - gap * (cols - 1)) / cols;
      for (let i = 0; i < children.length; i += cols) {
        let rowH = 0;
        for (let c = 0; c < cols && i + c < children.length; c++) {
          rowH = Math.max(rowH, measureNode(children[i + c], colW, metrics));
        }
        bodyH += rowH + (i > 0 ? gap : 0);
      }
    } else {
      for (let i = 0; i < children.length; i++) {
        bodyH += measureNode(children[i], innerW, metrics) + (i > 0 ? gap : 0);
      }
    }
    const natural = pad * 2 + headH + (headH && bodyH ? gap : 0) + bodyH;
    return Math.max(natural, styleNumber(node, 'height', 0));
  }

  if (t === 'column') {
    const children = node.children ?? [];
    let h = 0;
    for (let i = 0; i < children.length; i++) {
      h += measureNode(children[i], width, metrics) + (i > 0 ? gap : 0);
    }
    return Math.max(h, styleNumber(node, 'height', 0));
  }

  if (t === 'row') {
    const children = node.children ?? [];
    if (!children.length) return 0;
    const weights =
      Array.isArray(node.weights) && node.weights.length === children.length
        ? node.weights
        : children.map(() => 1);
    const totalW = weights.reduce((a, b) => a + (Number(b) > 0 ? Number(b) : 1), 0);
    const availW = Math.max(80, width - gap * (children.length - 1));
    let maxH = 0;
    for (let i = 0; i < children.length; i++) {
      const cw = availW * ((Number(weights[i]) > 0 ? Number(weights[i]) : 1) / totalW);
      maxH = Math.max(maxH, measureNode(children[i], cw, metrics));
    }
    return Math.max(maxH, styleNumber(node, 'height', 0));
  }

  if (t === 'grid') {
    const children = node.children ?? [];
    const cols = Math.max(1, Number(node.columns ?? 2));
    const colW = Math.max(80, (width - gap * (cols - 1)) / cols);
    let totalH = 0;
    let col = 0;
    let rowH = 0;
    let rowCount = 0;
    for (const child of children) {
      const spanFull = child?.span === 'full';
      if (spanFull) {
        if (col > 0) {
          totalH += rowH + (rowCount > 0 ? gap : 0);
          rowCount++;
          col = 0;
          rowH = 0;
        }
        const h = measureNode(child, width, metrics);
        totalH += h + (rowCount > 0 ? gap : 0);
        rowCount++;
      } else {
        const h = measureNode(child, colW, metrics);
        rowH = Math.max(rowH, h);
        col++;
        if (col >= cols) {
          totalH += rowH + (rowCount > 0 ? gap : 0);
          rowCount++;
          col = 0;
          rowH = 0;
        }
      }
    }
    if (col > 0) {
      totalH += rowH + (rowCount > 0 ? gap : 0);
    }
    return Math.max(totalH, styleNumber(node, 'height', 0));
  }

  if (t === 'tabs') {
    const tabs = node.tabs ?? [];
    const active = tabs[0];
    const bodyH = active
      ? measureNode({ type: 'column', children: active.children ?? [], gap }, width, metrics)
      : 0;
    return metrics.tabHeight + (bodyH ? gap + bodyH : 0);
  }

  return measureLeafHeight(node, width, metrics);
}

function layoutNode(node, x, y, width, forcedHeight, metrics, ctx) {
  const naturalH = measureNode(node, width, metrics);
  const h = forcedHeight !== null ? Math.max(naturalH, forcedHeight) : naturalH;
  const voidH = Math.max(0, h - naturalH);
  const t = node.type;
  const pad = styleNumber(node, 'padding', metrics.cardPad);
  const gap = styleNumber(node, 'gap', metrics.controlGap);
  const box = {
    id: node.id ?? `${t}-${ctx.boxes.length}`,
    type: t,
    role: classifyRole(node),
    label: node.title ?? node.label ?? node.path ?? '',
    x: round1(x),
    y: round1(y),
    w: round1(width),
    h: round1(h),
    naturalH: round1(naturalH),
    voidH: round1(voidH),
    children: [],
  };

  if (t === 'group') {
    const innerW = Math.max(80, width - pad * 2);
    const headH = node.title || node.label ? metrics.cardHeaderHeight : 0;
    let cy = y + pad + (headH ? headH + gap : 0);
    const children = node.children ?? [];
    const cols = Math.max(1, Number(node.columns ?? 1));
    if (cols > 1 && children.length > 1) {
      const colW = (innerW - gap * (cols - 1)) / cols;
      for (let i = 0; i < children.length; i += cols) {
        let rowH = 0;
        const rowChildren = children.slice(i, i + cols);
        for (const ch of rowChildren) rowH = Math.max(rowH, measureNode(ch, colW, metrics));
        rowChildren.forEach((ch, idx) => {
          box.children.push(
            layoutNode(ch, x + pad + idx * (colW + gap), cy, colW, rowH, metrics, ctx),
          );
        });
        cy += rowH + gap;
      }
    } else {
      for (const ch of children) {
        const chBox = layoutNode(ch, x + pad, cy, innerW, null, metrics, ctx);
        box.children.push(chBox);
        cy += chBox.h + gap;
      }
    }
    ctx.cards.push(box);
  } else if (t === 'column') {
    let cy = y;
    for (const ch of node.children ?? []) {
      const chBox = layoutNode(ch, x, cy, width, null, metrics, ctx);
      box.children.push(chBox);
      cy += chBox.h + gap;
    }
  } else if (t === 'row') {
    const children = node.children ?? [];
    const weights =
      Array.isArray(node.weights) && node.weights.length === children.length
        ? node.weights
        : children.map(() => 1);
    const totalW = weights.reduce((a, b) => a + (Number(b) > 0 ? Number(b) : 1), 0);
    const availW = Math.max(80, width - gap * Math.max(0, children.length - 1));
    const naturalHeights = [];
    let cx = x;
    for (let i = 0; i < children.length; i++) {
      const cw = availW * ((Number(weights[i]) > 0 ? Number(weights[i]) : 1) / totalW);
      naturalHeights.push(measureNode(children[i], cw, metrics));
    }
    const rowH = naturalHeights.length ? Math.max(...naturalHeights) : 0;
    if (naturalHeights.length >= 2) {
      const minH = Math.max(1, Math.min(...naturalHeights));
      const maxH = Math.max(...naturalHeights);
      ctx.rowImbalances.push({
        id: box.id,
        ratio: round1(maxH / minH),
        minH: round1(minH),
        maxH: round1(maxH),
      });
    }
    for (let i = 0; i < children.length; i++) {
      const cw = availW * ((Number(weights[i]) > 0 ? Number(weights[i]) : 1) / totalW);
      box.children.push(layoutNode(children[i], cx, y, cw, rowH, metrics, ctx));
      cx += cw + gap;
    }
  } else if (t === 'grid') {
    const children = node.children ?? [];
    const cols = Math.max(1, Number(node.columns ?? 2));
    const colW = Math.max(80, (width - gap * (cols - 1)) / cols);
    let cy = y;
    let pending = [];
    const flushRow = () => {
      if (!pending.length) return;
      const hs = pending.map((ch) => measureNode(ch, colW, metrics));
      const rowH = Math.max(...hs);
      if (hs.length >= 2) {
        const minH = Math.max(1, Math.min(...hs));
        const maxH = Math.max(...hs);
        ctx.rowImbalances.push({
          id: `${box.id}-row-${ctx.rowImbalances.length}`,
          ratio: round1(maxH / minH),
          minH: round1(minH),
          maxH: round1(maxH),
        });
      }
      pending.forEach((ch, idx) => {
        box.children.push(layoutNode(ch, x + idx * (colW + gap), cy, colW, rowH, metrics, ctx));
      });
      cy += rowH + gap;
      pending = [];
    };
    for (const ch of children) {
      if (ch?.span === 'full') {
        flushRow();
        const chBox = layoutNode(ch, x, cy, width, null, metrics, ctx);
        box.children.push(chBox);
        cy += chBox.h + gap;
      } else {
        pending.push(ch);
        if (pending.length >= cols) flushRow();
      }
    }
    flushRow();
  } else if (t === 'tabs') {
    const tabs = node.tabs ?? [];
    ctx.tabBars.push({
      id: box.id,
      labels: tabs.map((tab, idx) => tab.label || tab.id || `Tab ${idx + 1}`),
      x: round1(x),
      y: round1(y),
      w: round1(width),
      h: metrics.tabHeight,
    });
    const active = tabs[0];
    if (active) {
      const colBox = layoutNode(
        {
          id: `${box.id}-tab-${active.id ?? 0}`,
          type: 'column',
          children: active.children ?? [],
          gap,
        },
        x,
        y + metrics.tabHeight + gap,
        width,
        null,
        metrics,
        ctx,
      );
      box.children.push(colBox);
    }
  } else {
    ctx.leaves.push(box);
  }

  ctx.boxes.push(box);
  return box;
}

function renderCompactSvg(width, height, title, sections) {
  const colors = {
    header: ['#162032', '#38bdf8'],
    presets: ['#162032', '#60a5fa'],
    visualizer: ['#102536', '#22d3ee'],
    control: ['#172230', '#4ade80'],
    deck: ['#1e1b33', '#a78bfa'],
    text: ['#2d2415', '#fbbf24'],
    void: ['#331418', '#f87171'],
    footer: ['#2e1d16', '#fb923c'],
    container: ['#141b28', '#334155'],
  };
  const lines = [
    `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${Math.round(width)} ${Math.round(height)}" data-title="${escXml(title)}">`,
    `<rect x="0" y="0" width="${Math.round(width)}" height="${Math.round(height)}" fill="#0d121c"/>`,
  ];
  for (const s of sections) {
    const [fill, stroke] = colors[s.kind] ?? colors.container;
    const dash = s.kind === 'void' ? ' stroke-dasharray="4 3"' : '';
    const extra = [
      s.controls != null ? ` data-controls="${s.controls}"` : '',
      s.words != null ? ` data-words="${s.words}"` : '',
      s.voidPct != null && s.voidPct > 0 ? ` data-void-pct="${s.voidPct}"` : '',
    ].join('');
    lines.push(
      `<rect x="${Math.round(s.x)}" y="${Math.round(s.y)}" width="${Math.max(1, Math.round(s.w))}" height="${Math.max(1, Math.round(s.h))}" fill="${fill}" stroke="${stroke}"${dash} data-kind="${escXml(s.kind)}" data-label="${escXml(s.label)}"${extra}/>`,
    );
    if (s.label && s.h >= 16 && s.w >= 48) {
      const cap = s.label.length > 36 ? `${s.label.slice(0, 35)}…` : s.label;
      lines.push(
        `<text x="${Math.round(s.x + 6)}" y="${Math.round(s.y + 13)}" fill="${stroke}" font-family="monospace" font-size="10">${escXml(cap)}</text>`,
      );
    }
  }
  lines.push('</svg>');
  return lines.join('\n');
}

function countControlsInBox(box) {
  let n = box.type === 'parameter' || box.type === 'control' ? 1 : 0;
  for (const ch of box.children ?? []) n += countControlsInBox(ch);
  return n;
}

/**
 * Deterministically inspect a lowered Manifold Device's UI face (`device.present`
 * or auto-grouped controls) without a browser.
 */
export function inspectDeviceUi(lowered, options = {}) {
  const width = Math.max(320, Number(options.width ?? 1280));
  const viewportHeight = Math.max(320, Number(options.height ?? 800));
  const metrics = DEFAULT_METRICS;
  let view = lowered?.view ?? [];
  if (typeof lowered?.paint === 'function') {
    const collected = [];
    const collector = createViewCollector(collected);
    const snapshot = {};
    for (const ep of lowered?.project?.endpoints ?? []) snapshot[ep.path] = ep.default;
    try {
      lowered.paint(collector, snapshot);
      if (collected.length) view = collected;
    } catch {
      // Keep the flat lowered view if paint relies on runtime host hooks.
    }
  }
  const hasPresentFace =
    Boolean(lowered?.paint) ||
    view.some((n) => ['group', 'row', 'column', 'grid', 'tabs'].includes(n?.type));
  const presets = lowered?.project?.presets ?? [];
  const hasPresets = presets.length > 0;
  const title = lowered?.identity?.name ?? lowered?.project?.name ?? 'Device';

  const pad = metrics.gutter;
  const innerW = width - pad * 2;
  let cursorY = pad;
  const svgSections = [];

  // Header chrome (matching mountDeviceView / native egui)
  svgSections.push({
    kind: 'header',
    label: `${title} (header)`,
    x: pad,
    y: cursorY,
    w: innerW,
    h: metrics.headerHeight,
  });
  const headerArea = innerW * metrics.headerHeight;
  cursorY += metrics.headerHeight + metrics.gutter;

  if (hasPresets) {
    svgSections.push({
      kind: 'presets',
      label: `Presets (${presets.length})`,
      x: pad,
      y: cursorY,
      w: innerW,
      h: metrics.presetBarHeight,
    });
    cursorY += metrics.presetBarHeight + metrics.gutter;
  }

  const normalized = normalizeViewTree(view, metrics);
  const ctx = { boxes: [], cards: [], leaves: [], rowImbalances: [], tabBars: [] };
  const rootBoxes = [];
  for (const node of normalized) {
    const b = layoutNode(node, pad, cursorY, innerW, null, metrics, ctx);
    rootBoxes.push(b);
    cursorY += b.h + metrics.gutter;
  }

  const contentHeight = Math.max(cursorY, metrics.headerHeight + pad * 2);
  const totalArea = Math.max(1, innerW * (contentHeight - pad * 2));

  let visualizerArea = 0;
  let controlArea = 0;
  let deckArea = 0;
  let textArea = 0;
  let deadVoidArea = 0;
  let proseWordCount = 0;
  let firstControlY = Infinity;
  let firstVisualizerY = Infinity;
  let visualizerHeightAboveControls = 0;

  const hints = [];

  for (const leaf of ctx.leaves) {
    const area = leaf.w * leaf.h;
    if (leaf.role === 'visualizer') {
      visualizerArea += area;
      firstVisualizerY = Math.min(firstVisualizerY, leaf.y);
    } else if (leaf.role === 'deck') {
      deckArea += area;
    } else if (leaf.role === 'text') {
      textArea += area;
      const wc = wordCount(leaf.label);
      proseWordCount += wc;
      if (wc > 10) {
        hints.push({
          code: 'faceplate-prose',
          severity: 'info',
          nodeId: leaf.id,
          message: `Label "${leaf.label.slice(0, 48)}${leaf.label.length > 48 ? '…' : ''}" is ${wc} words — long explanatory prose reads like documentation rather than a hardware faceplate.`,
          suggestion: 'Trim to a short technical label unless intentional.',
        });
      }
    } else if (leaf.role === 'control') {
      controlArea += area;
      firstControlY = Math.min(firstControlY, leaf.y);
    }
  }

  // Emit tab bars so tabbed sections are visible in the wireframe
  for (const bar of ctx.tabBars) {
    svgSections.push({
      kind: 'presets',
      label: `Tabs: ${bar.labels.join(' | ')}`,
      x: bar.x,
      y: bar.y,
      w: bar.w,
      h: bar.h,
    });
  }

  // Emit card-level boxes + explicit void rects into the compact SVG
  for (const card of ctx.cards) {
    const ctrlCount = countControlsInBox(card);
    const voidPct = card.h > 0 ? Math.round((card.voidH / card.h) * 100) : 0;
    const cardKind =
      card.role === 'visualizer' || card.role === 'deck'
        ? card.role
        : ctrlCount > 0
          ? 'control'
          : 'container';
    svgSections.push({
      kind: cardKind,
      label: card.label ? `${card.label}${ctrlCount ? ` (${ctrlCount})` : ''}` : card.id,
      x: card.x,
      y: card.y,
      w: card.w,
      h: card.h,
      controls: ctrlCount,
      voidPct,
    });
    if (card.voidH >= 40 && card.voidH / Math.max(1, card.h) > 0.25) {
      deadVoidArea += card.w * card.voidH;
      svgSections.push({
        kind: 'void',
        label: `VOID ${Math.round(card.voidH)}px (${voidPct}%)`,
        x: card.x + 4,
        y: card.y + card.naturalH,
        w: Math.max(10, card.w - 8),
        h: Math.max(8, card.voidH - 4),
        voidPct,
      });
      hints.push({
        code: 'dead-void',
        severity: 'warn',
        nodeId: card.id,
        message: `Card "${card.label || card.id}" has ${Math.round(card.voidH)}px (${voidPct}%) empty vertical void from sibling stretch.`,
        suggestion: 'Rebalance sibling columns, merge small groups, or pair a compact visualizer.',
      });
    }
    if (cardKind === 'visualizer' && card.y < firstControlY) {
      visualizerHeightAboveControls += card.h;
    }
  }

  // Include top-level standalone leaves (not inside a group) in SVG
  const cardIds = new Set(ctx.cards.map((c) => c.id));
  for (const b of rootBoxes) {
    if (!cardIds.has(b.id) && b.children.length === 0) {
      svgSections.push({
        kind: b.role === 'container' ? 'control' : b.role,
        label: b.label || b.type,
        x: b.x,
        y: b.y,
        w: b.w,
        h: b.h,
      });
    }
  }

  // Advisory hints
  const controlCount = ctx.leaves.filter(
    (l) => l.type === 'parameter' || l.type === 'control',
  ).length;
  const unlabeledControls = ctx.leaves.filter(
    (l) =>
      (l.type === 'parameter' || l.type === 'control' || l.type === 'button') &&
      !String(l.label ?? '').trim(),
  );
  if (unlabeledControls.length > 0) {
    hints.push({
      code: 'a11y-unlabeled-control',
      severity: 'warn',
      nodeId: unlabeledControls[0].id,
      message: `${unlabeledControls.length} control(s) have no accessible label — screen readers and DAW parameter lists will fall back to raw IDs.`,
      suggestion: 'Give every control and button a concise human-readable `label`.',
    });
  }
  if (!hasPresentFace && controlCount >= 4) {
    hints.push({
      code: 'missing-present-face',
      severity: 'info',
      nodeId: 'device',
      message: `Device exposes ${controlCount} controls without device.present(ui, live) — native plug-ins and mountDeviceView fall back to auto-grouped columns.`,
      suggestion:
        'Run `manifold inspect <device.js> --propose-layouts` to generate a balanced device.present() face.',
    });
  }

  const maxImbalance = ctx.rowImbalances.reduce((acc, r) => Math.max(acc, r.ratio), 1);
  for (const imb of ctx.rowImbalances) {
    if (imb.ratio > 1.7) {
      hints.push({
        code: 'column-imbalance',
        severity: 'warn',
        nodeId: imb.id,
        message: `Row "${imb.id}" has ${imb.ratio}x sibling height imbalance (${imb.minH}px vs ${imb.maxH}px).`,
        suggestion:
          'Move 1–2 controls or combine sparse groups so sibling columns land near equal height.',
      });
    }
  }

  if (Number.isFinite(firstControlY) && visualizerHeightAboveControls > viewportHeight * 0.28) {
    hints.push({
      code: 'top-heavy-monitors',
      severity: 'info',
      nodeId: 'layout',
      message: `Passive monitors occupy ${Math.round(visualizerHeightAboveControls)}px above the first controls (y=${Math.round(firstControlY)}px).`,
      suggestion:
        'Dock scopes in a side rail or tighten monitor height so primary controls stay high in the viewport.',
    });
  }

  if (contentHeight > viewportHeight * 1.15) {
    hints.push({
      code: 'vertical-overflow',
      severity: 'warn',
      nodeId: 'layout',
      message: `Faceplate height (${Math.round(contentHeight)}px) exceeds ${viewportHeight}px viewport by ${Math.round(contentHeight - viewportHeight)}px.`,
      suggestion:
        'Use more columns, compact widget heights, or ui.tabs() for secondary parameters.',
    });
  }

  const areaPct = {
    header: round1((headerArea / totalArea) * 100),
    visualizers: round1((visualizerArea / totalArea) * 100),
    controls: round1((controlArea / totalArea) * 100),
    deck: round1((deckArea / totalArea) * 100),
    text: round1((textArea / totalArea) * 100),
    deadVoid: round1((deadVoidArea / totalArea) * 100),
  };

  // Deterministic 0-100 structural balance score (useful for ranking layout proposals)
  let score = 100;
  score -= Math.min(35, Math.round(areaPct.deadVoid * 1.4));
  score -= Math.min(25, Math.round(Math.max(0, maxImbalance - 1.15) * 18));
  if (contentHeight > viewportHeight) {
    score -= Math.min(20, Math.round(((contentHeight - viewportHeight) / viewportHeight) * 40));
  }
  if (visualizerHeightAboveControls > viewportHeight * 0.28) score -= 8;
  score -= Math.min(15, hints.filter((h) => h.code === 'faceplate-prose').length * 5);
  score = Math.max(0, Math.min(100, score));

  const svgHeight = Math.max(240, Math.round(contentHeight));
  const svg = renderCompactSvg(width, svgHeight, title, svgSections);

  return {
    source: 'device-present',
    hasPresentFace,
    score,
    metrics: {
      viewport: { width, height: viewportHeight },
      contentHeight: Math.round(contentHeight),
      fitsViewport: contentHeight <= viewportHeight,
      areaPct,
      columnImbalanceRatio: round1(maxImbalance),
      controlCount,
      groupCount: ctx.cards.length,
      visualizerCount: ctx.leaves.filter((l) => l.role === 'visualizer').length,
      textNodeCount: ctx.leaves.filter((l) => l.role === 'text').length,
      proseWordCount,
      controlsStartY: Number.isFinite(firstControlY) ? Math.round(firstControlY) : null,
    },
    hints,
    svg,
  };
}

function stripTags(html) {
  return html
    .replace(/<script\b[^>]*>[\s\S]*?<\/script>/gi, ' ')
    .replace(/<style\b[^>]*>[\s\S]*?<\/style>/gi, ' ')
    .replace(/<[^>]+>/g, ' ')
    .replace(/&[a-z#0-9]+;/gi, ' ')
    .replace(/\s+/g, ' ')
    .trim();
}

/**
 * Zero-browser static audit + schematic SVG wireframe for standalone `index.html`
 * instrument pages (surfaces webpage-vs-faceplate tells like tutorial prose,
 * bulleted spec lists, widget-inventory footers, raw HTML controls, and spacer voids).
 */
export function inspectHtmlUi(htmlSource, options = {}) {
  const html = String(htmlSource ?? '');
  const width = Math.max(320, Number(options.width ?? 1280));
  const titleMatch = html.match(/<title[^>]*>([\s\S]*?)<\/title>/i);
  const title = titleMatch ? stripTags(titleMatch[1]) : 'HTML Faceplate';

  // Split HTML markup vs CSS vs JS so prose checks only scan visible markup
  const cssBlocks = [...html.matchAll(/<style\b[^>]*>([\s\S]*?)<\/style>/gi)].map((m) => m[1]);
  if (typeof options.extraCss === 'string' && options.extraCss) cssBlocks.push(options.extraCss);
  const css = cssBlocks.join('\n');
  const jsBlocks = [...html.matchAll(/<script\b[^>]*>([\s\S]*?)<\/script>/gi)].map((m) => m[1]);
  if (typeof options.extraJs === 'string' && options.extraJs) jsBlocks.push(options.extraJs);
  const js = jsBlocks.join('\n');
  const bodyMatch = html.match(/<body\b[^>]*>([\s\S]*?)<\/body>/i);
  const body = (bodyMatch ? bodyMatch[1] : html)
    .replace(/<script\b[^>]*>[\s\S]*?<\/script>/gi, '')
    .replace(/<style\b[^>]*>[\s\S]*?<\/style>/gi, '');

  const hints = [];
  const proseBlocks = [];

  // 1. Explanatory paragraphs (<p> blocks > 10 words)
  for (const m of body.matchAll(/<p\b([^>]*)>([\s\S]*?)<\/p>/gi)) {
    const text = stripTags(m[2]);
    const wc = wordCount(text);
    if (wc > 10) {
      proseBlocks.push({ tag: 'p', words: wc, snippet: text.slice(0, 72) });
      hints.push({
        code: 'faceplate-prose',
        severity: 'warn',
        nodeId: 'html:p',
        message: `<p> contains ${wc} words ("${text.slice(0, 64)}${text.length > 64 ? '…' : ''}") — reads like a manual/tutorial rather than a hardware faceplate.`,
        suggestion: 'Remove instructional prose from control cards unless explicitly requested.',
      });
    }
  }

  // 2. Bulleted spec / signal-chain lists inside body
  let bulletListCount = 0;
  for (const m of body.matchAll(/<(ul|ol)\b([^>]*)>([\s\S]*?)<\/\1>/gi)) {
    const items = [...m[3].matchAll(/<li\b[^>]*>([\s\S]*?)<\/li>/gi)].map((x) => stripTags(x[1]));
    if (items.length >= 2) {
      bulletListCount++;
      hints.push({
        code: 'bullet-spec-list',
        severity: 'warn',
        nodeId: `html:${m[1]}`,
        message: `Bulleted list with ${items.length} items ("${items[0].slice(0, 48)}…") inside the faceplate.`,
        suggestion:
          'Replace filler spec lists with tighter layout balance or real interactive controls.',
      });
    }
  }

  // 3. Website footer chrome
  const footerMatch = body.match(/<footer\b[^>]*>([\s\S]*?)<\/footer>/i);
  const hasFooter = Boolean(footerMatch);
  if (footerMatch) {
    const text = stripTags(footerMatch[1]);
    hints.push({
      code: 'footer-chrome',
      severity: 'warn',
      nodeId: 'html:footer',
      message: `Website <footer> found ("${text.slice(0, 72)}${text.length > 72 ? '…' : ''}"). Instruments don't need marketing or widget-inventory footers.`,
      suggestion: 'Remove <footer> and put any essential status indicator in the top bar.',
    });
  }

  // 4. Raw native HTML controls instead of Manifold UI Kit widgets
  const rawInputs = [
    ...body.matchAll(/<input\b[^>]*type\s*=\s*["']?(range|checkbox|radio|number)["']?[^>]*>/gi),
  ];
  const rawSelects = [...body.matchAll(/<select\b[^>]*>/gi)];
  if (rawInputs.length > 0 || rawSelects.length > 0) {
    hints.push({
      code: 'raw-html-control',
      severity: 'warn',
      nodeId: 'html:input',
      message: `Found ${rawInputs.length} raw <input> and ${rawSelects.length} raw <select> controls instead of Manifold UI Kit widgets.`,
      suggestion:
        'Use mountCompactSlider, mountToggle, mountSegmented, mountDropdown, or mountNumberBox.',
    });
  }
  if (rawSelects.length > 0) {
    hints.push({
      code: 'raw-select-control',
      severity: 'warn',
      nodeId: 'html:select',
      message: `Found ${rawSelects.length} raw <select> element(s) — native OS popup menus do not match Manifold's 28-theme styling.`,
      suggestion:
        'Use `mountDropdown` or `mountStepSelector` from `@shamanicarts/manifold/ui` for consistent 28-theme styling and zero native OS popup mismatch.',
    });
  }

  // 4b. Static canvas proliferation (> 24 authored <canvas> tags)
  const staticCanvases = [...body.matchAll(/<canvas\b[^>]*>/gi)];
  if (staticCanvases.length > 24) {
    hints.push({
      code: 'canvas-control-proliferation',
      severity: 'warn',
      nodeId: 'html:canvas',
      message: `Authored HTML declares ${staticCanvases.length} static <canvas> tags — excessive Canvas2D surfaces risk GPU/surface exhaustion and scale poorly across themes.`,
      suggestion:
        'Standard controls should use DOM+SVG `mount*` primitives from `@shamanicarts/manifold/ui`; reserve `<canvas>` for signal and geometry displays.',
    });
  }

  // 5. CSS spacer-void pattern (`margin-top: auto` on notes inside stretched cards)
  if (/\.card-note[^{]*\{[^}]*margin-top\s*:\s*auto/i.test(css)) {
    hints.push({
      code: 'spacer-void-css',
      severity: 'warn',
      nodeId: 'css:.card-note',
      message:
        'CSS pushes `.card-note` to the bottom via `margin-top: auto`, creating a dead vertical void inside shorter columns.',
      suggestion:
        'Remove bottom-pinned notes and balance column heights via grid/grouping instead.',
    });
  }

  // 5b. Mobile audio activation anti-pattern (`pointerdown` booting AudioContext / resume)
  if (
    /addEventListener\s*\(\s*['"]pointerdown['"]\s*,[\s\S]{0,260}?(?:AudioContext|\.resume\s*\(|startAudio|ensureAudio|startEffect|startInstrument)/i.test(
      js,
    )
  ) {
    hints.push({
      code: 'touch-pointerdown-audio',
      severity: 'warn',
      nodeId: 'script:pointerdown-audio',
      message:
        'AudioContext boot/resume appears inside a `pointerdown` handler — Android Chrome does not treat touch `pointerdown` as a user activation, which can hang `audioCtx.resume()`.',
      suggestion:
        'Boot audio on `click` (or pass `onBeforePlay` to `mountAuditionBar` / use `createAudioSession()`).',
    });
  }

  // 5c. Custom pointer drag handlers without `touch-action: none`
  const hasCustomPointerDrag =
    /addEventListener\s*\(\s*['"]pointerdown['"]/.test(js) &&
    /addEventListener\s*\(\s*['"]pointermove['"]/.test(js);
  const hasTouchActionNone =
    /touch-action\s*:\s*none/i.test(css) ||
    /touchAction\s*=\s*['"]none['"]/.test(js) ||
    /\b(?:enableTouchSurface|bindContinuousDrag)\s*\(/.test(js);
  if (hasCustomPointerDrag && !hasTouchActionNone) {
    hints.push({
      code: 'missing-touch-action',
      severity: 'warn',
      nodeId: 'script:pointer-drag',
      message:
        'Custom `pointerdown` + `pointermove` drag handler detected without `touch-action: none` — mobile browsers will hijack drags for page scrolling and fire `pointercancel`.',
      suggestion:
        'Use `bindContinuousDrag(el, ...)` or `enableTouchSurface(el)` from `@shamanicarts/manifold/ui`, or set `touch-action: none`.',
    });
  }

  // 5d. Unknown `--mf-*` CSS custom property names (catches typos like `--mf-surface-panel`)
  const VALID_MF_TOKENS = new Set([
    '--mf-bg',
    '--mf-surface',
    '--mf-surface-alt',
    '--mf-surface-elevated',
    '--mf-surface-well',
    '--mf-control',
    '--mf-control-hover',
    '--mf-control-active',
    '--mf-border',
    '--mf-border-subtle',
    '--mf-border-strong',
    '--mf-grid',
    '--mf-text',
    '--mf-text-muted',
    '--mf-text-dim',
    '--mf-well-text',
    '--mf-well-text-muted',
    '--mf-ink-inverse',
    '--mf-accent',
    '--mf-accent-alt',
    '--mf-accent-ink',
    '--mf-accent-text',
    '--mf-well-accent',
    '--mf-accent-soft',
    '--mf-accent-glow',
    '--mf-selection',
    '--mf-selection-border',
    '--mf-focus',
    '--mf-shadow',
    '--mf-shadow-lg',
    '--mf-green',
    '--mf-amber',
    '--mf-red',
    '--mf-live',
    '--mf-warn',
    '--mf-err',
    '--mf-blue',
    '--mf-blue-bg',
    '--mf-cyan',
    '--mf-cyan-bg',
    '--mf-violet',
    '--mf-violet-bg',
    '--mf-pink',
    '--mf-pink-bg',
    '--mf-amber-bg',
    '--mf-green-bg',
    '--mf-red-bg',
    '--mf-palette-blue',
    '--mf-palette-cyan',
    '--mf-palette-violet',
    '--mf-palette-pink',
    '--mf-palette-amber',
    '--mf-palette-green',
    '--mf-palette-red',
    '--mf-meter-low',
    '--mf-meter-mid',
    '--mf-meter-hot',
    '--mf-band-low',
    '--mf-band-mid',
    '--mf-band-high',
    '--mf-radius-card',
    '--mf-radius-control',
    '--mf-radius-well',
    '--mf-gutter',
    '--mf-card-pad',
    '--mf-control-gap',
    '--mf-control-h',
    '--mf-font',
    '--mf-mono',
  ]);
  const definedCustomMf = new Set(
    [...css.matchAll(/(--mf-[a-z0-9-]+)\s*:/gi)].map((m) => m[1].toLowerCase()),
  );
  const unknownMfTokens = new Set();
  for (const m of `${css}\n${js}`.matchAll(/var\(\s*(--mf-[a-z0-9-]+)/gi)) {
    const tok = m[1].toLowerCase();
    if (!VALID_MF_TOKENS.has(tok) && !definedCustomMf.has(tok)) {
      unknownMfTokens.add(tok);
    }
  }
  if (unknownMfTokens.size > 0) {
    const list = [...unknownMfTokens].slice(0, 6);
    const fixes = [];
    if (unknownMfTokens.has('--mf-surface-panel')) fixes.push('--mf-surface-panel -> --mf-surface');
    if (unknownMfTokens.has('--mf-radius-panel'))
      fixes.push('--mf-radius-panel -> --mf-radius-card');
    if (unknownMfTokens.has('--mf-font-sans')) fixes.push('--mf-font-sans -> --mf-font');
    if (unknownMfTokens.has('--mf-font-mono')) fixes.push('--mf-font-mono -> --mf-mono');
    hints.push({
      code: 'unknown-mf-css-token',
      severity: 'warn',
      nodeId: 'css:tokens',
      message: `Unknown Manifold CSS token(s) referenced: ${list.join(', ')} (silently falls back to hardcoded defaults and breaks theme switching).`,
      suggestion: fixes.length
        ? `Fix token names: ${fixes.join('; ')}.`
        : 'Use the exact `--mf-*` tokens exported by `@shamanicarts/manifold/ui/theme` (`--mf-surface`, `--mf-surface-well`, `--mf-radius-card`, `--mf-radius-control`, `--mf-font`, `--mf-mono`).',
    });
  }

  // 5e. Emoji / pictographic icons in plugin UI chrome (ignore comments and console.* logs)
  const jsWithoutCommentsOrLogs = js
    .replace(/\/\*[\s\S]*?\*\//g, ' ')
    .replace(/(^|[^:\\])\/\/[^\n]*/g, '$1 ')
    .replace(/\bconsole\.(?:log|info|warn|error|debug|trace)\s*\([^)]*\)/g, ' ');
  const uiStringSource = `${body}\n${[...jsWithoutCommentsOrLogs.matchAll(/(['"`])((?:\\.|(?!\1)[^\\]){1,160})\1/g)].map((m) => m[2]).join('\n')}`;
  const emojiMatches = [
    ...new Set(
      [
        ...uiStringSource.matchAll(
          /[\p{Extended_Pictographic}\u2600\u2744\u2702\u2699\u26A1\u270E]/gu,
        ),
      ]
        .map((m) => m[0])
        .filter((ch) => !/^[\u2190-\u21FF\u25A0-\u25FF\u2669-\u266F]$/.test(ch)),
    ),
  ];
  if (emojiMatches.length > 0) {
    hints.push({
      code: 'ui-emoji-in-chrome',
      severity: 'warn',
      nodeId: 'ui:emoji',
      message: `Found color emoji / pictographic symbols in UI chrome (${emojiMatches.slice(0, 6).join(' ')}). Studio instruments should not use emoji in buttons, theme labels, or headers.`,
      suggestion:
        'Use monochrome geometric SVG icons from `@shamanicarts/manifold/ui/icons` (`iconSvg`, `createIcon`, or `mountButton({ icon })`) or concise text labels.',
    });
  }

  // 5f. Pill / bubble radius overuse (`border-radius: 999px` on buttons/cards)
  const pillRules = [...css.matchAll(/border-radius\s*:\s*(?:99|999)px\b/gi)];
  if (pillRules.length >= 2) {
    hints.push({
      code: 'pill-radius-overuse',
      severity: 'warn',
      nodeId: 'css:border-radius',
      message: `Found ${pillRules.length} \`border-radius: 999px/99px\` pill rules. Bubble/pill buttons clash with Manifold's industrial hardware tokens and theme radii.`,
      suggestion:
        'Use `var(--mf-radius-control)` on buttons/chips and `var(--mf-radius-card)` on panels/cards (reserve `50%` strictly for tiny LED dots).',
    });
  }

  // 5g. Missing `user-select: none` on custom plugin shells
  const usesMfAppClass = /\bmf-app\b/.test(body);
  const hasUserSelectNone = /user-select\s*:\s*none/i.test(css);
  if (!usesMfAppClass && !hasUserSelectNone && css.trim().length > 0) {
    hints.push({
      code: 'missing-user-select-none',
      severity: 'warn',
      nodeId: 'css:user-select',
      message:
        'Plugin shell neither uses `.mf-app` nor sets `user-select: none` — dragging knobs/cards will accidentally highlight text labels.',
      suggestion:
        'Add class `mf-app` to the root/body element (which applies `user-select: none` and themed scrollbars automatically) or set `user-select: none` on the shell.',
    });
  }

  // 5h. Accessibility audit (unlabeled icon buttons, unlabeled canvases, non-focusable ARIA widgets, document lang)
  let a11yIssueCount = 0;
  const unlabeledButtons = [];
  for (const m of body.matchAll(/<button\b([^>]*)>([\s\S]*?)<\/button>/gi)) {
    const attrs = m[1] ?? '';
    const innerText = stripTags(m[2] ?? '');
    const hasAccessibleName =
      innerText.length > 0 ||
      /\b(?:aria-label|aria-labelledby|title)\s*=\s*["'][^"']+["']/i.test(attrs);
    if (!hasAccessibleName) unlabeledButtons.push(m[0].slice(0, 60));
  }
  if (unlabeledButtons.length > 0) {
    a11yIssueCount += unlabeledButtons.length;
    hints.push({
      code: 'a11y-unlabeled-button',
      severity: 'warn',
      nodeId: 'html:button',
      message: `Found ${unlabeledButtons.length} icon-only <button> without text, aria-label, or title — screen readers announce it as an unlabeled button.`,
      suggestion: 'Add `aria-label="..."` (or pass `label` to `mountButton`) on every icon button.',
    });
  }

  const unlabeledCanvases = [];
  for (const m of body.matchAll(/<canvas\b([^>]*)>/gi)) {
    const attrs = m[1] ?? '';
    const hidden = /\baria-hidden\s*=\s*["']true["']/i.test(attrs);
    const labeled = /\b(?:aria-label|aria-labelledby|role)\s*=\s*["'][^"']+["']/i.test(attrs);
    if (!hidden && !labeled) unlabeledCanvases.push(m[0].slice(0, 60));
  }
  if (unlabeledCanvases.length > 0) {
    a11yIssueCount += unlabeledCanvases.length;
    hints.push({
      code: 'a11y-unlabeled-canvas',
      severity: 'info',
      nodeId: 'html:canvas',
      message: `Found ${unlabeledCanvases.length} standalone <canvas> without aria-label or aria-hidden="true".`,
      suggestion:
        'Add `aria-label="..."` + keyboard handling for interactive canvases, or `aria-hidden="true"` for purely decorative visuals.',
    });
  }

  const unfocusableAria = [
    ...body.matchAll(
      /<(?:div|span)\b(?![^>]*\btabindex\s*=)[^>]*\brole\s*=\s*["'](?:button|slider|tab|switch|checkbox|combobox)["'][^>]*>/gi,
    ),
  ];
  if (unfocusableAria.length > 0) {
    a11yIssueCount += unfocusableAria.length;
    hints.push({
      code: 'a11y-unfocusable-interactive',
      severity: 'warn',
      nodeId: 'html:aria-role',
      message: `Found ${unfocusableAria.length} custom ARIA interactive element(s) without tabindex — keyboard and screen-reader users cannot focus them.`,
      suggestion:
        'Add `tabindex="0"` and keyboard handlers, or use native/Manifold UI Kit controls.',
    });
  }

  const hasHtmlTag = /<html\b([^>]*)>/i.exec(html);
  if (hasHtmlTag && !/\blang\s*=\s*["'][a-z]{2}/i.test(hasHtmlTag[1] ?? '')) {
    a11yIssueCount += 1;
    hints.push({
      code: 'a11y-missing-lang',
      severity: 'info',
      nodeId: 'html:lang',
      message: 'Document <html> element is missing a `lang` attribute (e.g. `lang="en"`).',
      suggestion:
        'Set `<html lang="en">` so screen readers choose the right speech synthesizer voice.',
    });
  }

  // 6. Count Manifold widget mounts in JS
  const mountedWidgets = {};
  for (const m of js.matchAll(/\b(mount[A-Z][A-Za-z0-9]*)\s*\(/g)) {
    mountedWidgets[m[1]] = (mountedWidgets[m[1]] ?? 0) + 1;
  }

  // 7. Build schematic SVG from top-level sections (`header`, `.mf-card`, `footer`)
  const pad = 10;
  const innerW = width - pad * 2;
  let cy = pad;
  const svgSections = [];

  if (/<header\b/i.test(body)) {
    svgSections.push({
      kind: 'header',
      label: `${title} (header)`,
      x: pad,
      y: cy,
      w: innerW,
      h: 42,
    });
    cy += 50;
  }

  // Extract section/card headings in source order
  const cardHeaders = [
    ...body.matchAll(
      /<(?:section|div)\b[^>]*class="[^"]*\bmf-card\b[^"]*"[^>]*>[\s\S]*?<h[1-6][^>]*>([\s\S]*?)<\/h[1-6]>/gi,
    ),
  ].map((m) => stripTags(m[1]));

  const hasVizGrid = /class="[^"]*\bviz-grid\b/i.test(body);
  const hasDeviceGrid = /class="[^"]*\bdevice-grid\b/i.test(body);
  const hasPreset = /mountPresetBar/i.test(js) || /preset-card/i.test(body);
  const hasDeck = /mountKeyboard|mountChordPads|mountPerformanceDeck/i.test(js);

  if (hasVizGrid) {
    const leftW = innerW * 0.54;
    const rightW = innerW - leftW - 8;
    svgSections.push({
      kind: 'visualizer',
      label: 'Scope Monitor',
      x: pad,
      y: cy,
      w: leftW,
      h: 150,
    });
    svgSections.push({
      kind: 'visualizer',
      label: 'FFT Spectrum',
      x: pad + leftW + 8,
      y: cy,
      w: rightW,
      h: 150,
    });
    cy += 158;
    hints.push({
      code: 'top-heavy-monitors',
      severity: 'info',
      nodeId: 'html:.viz-grid',
      message: 'Full-width monitor strip sits above presets and primary controls.',
      suggestion:
        'Consider docking monitors beside controls or tightening monitor height so controls sit higher.',
    });
  }

  if (hasPreset) {
    const presetProse = proseBlocks.find((p) => /preset/i.test(p.snippet));
    svgSections.push({ kind: 'presets', label: 'Presets Bar', x: pad, y: cy, w: innerW, h: 44 });
    if (presetProse) {
      svgSections.push({
        kind: 'text',
        label: `PROSE (${presetProse.words}w): ${presetProse.snippet}`,
        x: pad + 6,
        y: cy + 46,
        w: innerW - 12,
        h: 22,
        words: presetProse.words,
      });
      cy += 76;
    } else {
      cy += 52;
    }
  }

  if (hasDeviceGrid) {
    const cols = 3;
    const colW = (innerW - 8 * (cols - 1)) / cols;
    const rowH = 260;
    const names = cardHeaders.filter((h) => !/monitor|preset|deck/i.test(h)).slice(0, 3);
    for (let i = 0; i < cols; i++) {
      const cx = pad + i * (colW + 8);
      const label = names[i] ?? `Column ${i + 1}`;
      svgSections.push({ kind: 'control', label, x: cx, y: cy, w: colW, h: rowH });
      if (i === 1 && /margin-top\s*:\s*auto/i.test(css)) {
        svgSections.push({
          kind: 'void',
          label: 'SPACER VOID (margin-top:auto)',
          x: cx + 6,
          y: cy + 160,
          w: colW - 12,
          h: 56,
        });
      }
      if (proseBlocks[i + (hasPreset ? 1 : 0)]) {
        const pb = proseBlocks[i + (hasPreset ? 1 : 0)];
        svgSections.push({
          kind: 'text',
          label: `PROSE (${pb.words}w)`,
          x: cx + 6,
          y: cy + rowH - 36,
          w: colW - 12,
          h: 30,
          words: pb.words,
        });
      } else if (i === 2 && bulletListCount > 0) {
        svgSections.push({
          kind: 'text',
          label: 'BULLET SPEC LIST (padding)',
          x: cx + 6,
          y: cy + 145,
          w: colW - 12,
          h: 105,
        });
      }
    }
    cy += rowH + 8;
  }

  if (hasDeck) {
    svgSections.push({
      kind: 'deck',
      label: 'Performance Deck (Keyboard / Chord Pads)',
      x: pad,
      y: cy,
      w: innerW,
      h: 148,
    });
    cy += 156;
  }

  if (hasFooter) {
    svgSections.push({
      kind: 'footer',
      label: 'WEBSITE FOOTER (widget inventory)',
      x: pad,
      y: cy,
      w: innerW,
      h: 28,
    });
    cy += 36;
  }

  const totalProseWords = proseBlocks.reduce((a, b) => a + b.words, 0);
  let score = 100;
  score -= Math.min(35, proseBlocks.length * 10);
  score -= bulletListCount * 12;
  if (hasFooter) score -= 12;
  if (rawInputs.length + rawSelects.length > 0) score -= 15;
  if (/\.card-note[^{]*\{[^}]*margin-top\s*:\s*auto/i.test(css)) score -= 10;
  if (unknownMfTokens.size > 0) score -= 12;
  if (emojiMatches.length > 0) score -= 10;
  if (pillRules.length >= 2) score -= 10;
  if (!usesMfAppClass && !hasUserSelectNone && css.trim().length > 0) score -= 8;
  if (unlabeledButtons.length > 0) score -= Math.min(12, unlabeledButtons.length * 4);
  if (unfocusableAria.length > 0) score -= Math.min(12, unfocusableAria.length * 4);
  score = Math.max(0, Math.min(100, score));

  return {
    source: 'html-static',
    score,
    metrics: {
      viewport: { width, height: Math.max(320, cy + pad) },
      proseBlockCount: proseBlocks.length,
      proseWordCount: totalProseWords,
      bulletListCount,
      hasFooter,
      rawHtmlControlCount: rawInputs.length + rawSelects.length,
      a11yIssueCount,
      mountedWidgets,
    },
    hints,
    svg: renderCompactSvg(width, Math.max(240, cy + pad), title, svgSections),
  };
}

export { inspectDeviceSource } from './source-lint.js';
