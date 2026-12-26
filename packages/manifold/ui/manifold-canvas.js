// @ts-self-types="./manifold-canvas.d.ts"
// Portable imperative 2D draw-command surface (`manifold-canvas-v1`) shared 1:1
// between HTML5 Canvas2D in browsers and `egui::Painter` in `crates/manifold-ui`.

import {
  contrastInk,
  drawCanvasTag,
  finishMount,
  observeResize,
  onThemeChange,
  resolvePalettePair,
  resolveSurfaceInk,
  resolveTheme,
  THEME_PRESETS,
  withAlpha,
} from './theme.js';

function parseHexToCss(raw) {
  const clean = raw.slice(1);
  if (clean.length === 3 || clean.length === 6) return raw;
  if (clean.length === 4) {
    const r = Number.parseInt(clean[0] + clean[0], 16);
    const g = Number.parseInt(clean[1] + clean[1], 16);
    const b = Number.parseInt(clean[2] + clean[2], 16);
    const a = Number.parseInt(clean[3] + clean[3], 16) / 255;
    if ([r, g, b, a].every(Number.isFinite)) {
      return `rgba(${r},${g},${b},${Number(a.toFixed(4))})`;
    }
  }
  if (clean.length === 8) {
    const r = Number.parseInt(clean.slice(0, 2), 16);
    const g = Number.parseInt(clean.slice(2, 4), 16);
    const b = Number.parseInt(clean.slice(4, 6), 16);
    const a = Number.parseInt(clean.slice(6, 8), 16) / 255;
    if ([r, g, b, a].every(Number.isFinite)) {
      return `rgba(${r},${g},${b},${Number(a.toFixed(4))})`;
    }
  }
  return raw;
}

/**
 * Resolve a semantic Manifold theme color token (`"accent"`, `"well"`, `"wellText"`,
 * `"palette:cyan"`, `"palette:amber:wellText"`, ...) or hex string (`#rgb`/`#rrggbb`/`#rrggbbaa`)
 * against the active theme, matching `crates/manifold-ui/src/canvas.rs::resolve_canvas_color` 1:1.
 */
export function resolveCanvasColor(token, theme, palette) {
  if (typeof token !== 'string') return null;
  const raw = token.trim();
  if (!raw) return null;
  if (raw.startsWith('#')) return parseHexToCss(raw);

  const t = theme ?? THEME_PRESETS['manifold-slate'];
  const lower = raw.toLowerCase();

  if (lower === 'transparent' || lower === 'none') return 'transparent';
  if (lower === 'scope' || lower === 'palette') {
    return palette ? resolvePalettePair(t, palette, 'well').colour : t.accent;
  }
  if (lower === 'scopetext' || lower === 'scope-text') {
    return palette ? resolvePalettePair(t, palette, 'well').text : (t.ink?.wellAccent ?? t.accent);
  }
  if (lower.startsWith('palette:')) {
    const [, key = '', sub = ''] = lower.split(':');
    const pair = resolvePalettePair(
      t,
      key,
      sub === 'welltext' || sub === 'well-text' ? 'well' : 'panel',
    );
    if (sub === 'bg') return pair.bg;
    if (sub === 'ink') return pair.ink ?? contrastInk(pair.colour, t);
    if (sub === 'text' || sub === 'welltext' || sub === 'well-text') return pair.text;
    return pair.colour;
  }

  const wellInk = resolveSurfaceInk(null, t);
  const wellCtx = {
    control: t.surfaces?.wellControl ?? wellInk.cap,
    border: t.surfaces?.wellBorder ?? t.surfaces?.border,
    text: t.ink?.wellText ?? t.ink?.text,
    muted: t.ink?.wellMuted ?? t.ink?.muted,
    dim: t.ink?.wellDim ?? t.ink?.dim,
    disabled: t.ink?.wellDisabled ?? t.ink?.disabled,
  };

  switch (lower) {
    case 'accent':
      return t.accent;
    case 'accentalt':
    case 'accent-alt':
      return t.accentAlt;
    case 'accentink':
    case 'accent-ink':
      return t.ink?.accentInk ?? contrastInk(t.accent, t);
    case 'accenttext':
    case 'accent-text':
      return t.ink?.accentText ?? t.accent;
    case 'wellaccent':
    case 'well-accent':
      return t.ink?.wellAccent ?? t.accent;
    case 'text':
    case 'ink':
      return t.ink?.text;
    case 'muted':
    case 'textmuted':
    case 'text-muted':
      return t.ink?.muted;
    case 'dim':
    case 'textdim':
    case 'text-dim':
      return t.ink?.dim;
    case 'disabled':
    case 'inkdisabled':
    case 'ink-disabled':
      return t.ink?.disabled ?? t.ink?.dim;
    case 'inverse':
    case 'inkinverse':
    case 'ink-inverse':
      return t.ink?.inverse ?? '#ffffff';
    case 'well':
      return t.surfaces?.well;
    case 'wellcontrol':
    case 'well-control':
      return wellCtx.control;
    case 'wellborder':
    case 'well-border':
      return wellCtx.border;
    case 'welltext':
    case 'well-text':
      return wellCtx.text;
    case 'wellmuted':
    case 'well-muted':
    case 'welltextmuted':
    case 'well-text-muted':
      return wellCtx.muted;
    case 'welldim':
    case 'well-dim':
      return wellCtx.dim;
    case 'welldisabled':
    case 'well-disabled':
    case 'wellinkdisabled':
    case 'well-ink-disabled':
      return wellCtx.disabled;
    case 'canvas':
    case 'bg':
      return t.surfaces?.canvas;
    case 'panel':
    case 'surface':
      return t.surfaces?.panel;
    case 'panelalt':
    case 'panel-alt':
      return t.surfaces?.panelAlt;
    case 'elevated':
    case 'raised':
      return t.surfaces?.elevated ?? t.surfaces?.panel;
    case 'control':
      return t.surfaces?.control;
    case 'controlhover':
    case 'control-hover':
      return t.surfaces?.controlHover;
    case 'controlactive':
    case 'control-active':
      return t.surfaces?.controlActive;
    case 'surfacedisabled':
    case 'surface-disabled':
      return t.surfaces?.disabled ?? t.surfaces?.panel;
    case 'border':
      return t.surfaces?.border;
    case 'bordersubtle':
    case 'border-subtle':
      return t.surfaces?.borderSubtle ?? t.surfaces?.border;
    case 'borderstrong':
    case 'border-strong':
      return t.surfaces?.borderStrong;
    case 'grid':
      return t.surfaces?.grid;
    case 'live':
    case 'ok':
    case 'green':
      return t.status?.live;
    case 'warn':
    case 'amber':
      return t.status?.warn;
    case 'err':
    case 'error':
    case 'red':
      return t.status?.err;
    case 'meterlow':
    case 'meter-low':
      return t.meter?.low ?? t.status?.live;
    case 'metermid':
    case 'meter-mid':
      return t.meter?.mid ?? t.status?.warn;
    case 'meterhot':
    case 'meter-hot':
      return t.meter?.hot ?? t.status?.err;
    case 'bandlow':
    case 'band-low':
      return t.bands?.low ?? t.status?.err;
    case 'bandmid':
    case 'band-mid':
      return t.bands?.mid ?? t.status?.live;
    case 'bandhigh':
    case 'band-high':
      return t.bands?.high ?? t.accent;
    default:
      if (/^(rgb|rgba|hsl|hsla|oklch)\(/i.test(raw)) return raw;
      return null;
  }
}

function createPathBuilder() {
  const cmds = [];
  const builder = {
    moveTo(x, y) {
      cmds.push({ t: 'M', x: Number(x) || 0, y: Number(y) || 0 });
      return builder;
    },
    lineTo(x, y) {
      cmds.push({ t: 'L', x: Number(x) || 0, y: Number(y) || 0 });
      return builder;
    },
    quadTo(cpx, cpy, x, y) {
      cmds.push({
        t: 'Q',
        cpx: Number(cpx) || 0,
        cpy: Number(cpy) || 0,
        x: Number(x) || 0,
        y: Number(y) || 0,
      });
      return builder;
    },
    cubicTo(cp1x, cp1y, cp2x, cp2y, x, y) {
      cmds.push({
        t: 'C',
        cp1x: Number(cp1x) || 0,
        cp1y: Number(cp1y) || 0,
        cp2x: Number(cp2x) || 0,
        cp2y: Number(cp2y) || 0,
        x: Number(x) || 0,
        y: Number(y) || 0,
      });
      return builder;
    },
    close() {
      cmds.push({ t: 'Z' });
      return builder;
    },
    build() {
      return cmds.slice();
    },
  };
  return builder;
}

/**
 * Fluent builder producing JSON-serializable `manifold-canvas-v1` draw command arrays
 * consumed identically by HTML5 Canvas2D (`renderManifoldCanvas`) and native `egui::Painter`.
 */
export function createCanvasBuilder() {
  const commands = [];

  const builder = {
    clear(color = 'well') {
      commands.push({ op: 'clear', ...(color ? { color } : {}) });
      return builder;
    },
    rect(x, y, w, h, opts = {}) {
      const cmd = {
        op: 'rect',
        x: Number(x) || 0,
        y: Number(y) || 0,
        w: Number(w) || 0,
        h: Number(h) || 0,
      };
      if (opts.fill !== undefined) cmd.fill = opts.fill;
      if (opts.stroke !== undefined) cmd.stroke = opts.stroke;
      if (Number.isFinite(opts.strokeWidth)) cmd.strokeWidth = opts.strokeWidth;
      if (Number.isFinite(opts.radius)) cmd.radius = opts.radius;
      commands.push(cmd);
      return builder;
    },
    circle(cx, cy, r, opts = {}) {
      const cmd = {
        op: 'circle',
        cx: Number(cx) || 0,
        cy: Number(cy) || 0,
        r: Math.max(0, Number(r) || 0),
      };
      if (opts.fill !== undefined) cmd.fill = opts.fill;
      if (opts.stroke !== undefined) cmd.stroke = opts.stroke;
      if (Number.isFinite(opts.strokeWidth)) cmd.strokeWidth = opts.strokeWidth;
      commands.push(cmd);
      return builder;
    },
    line(x1, y1, x2, y2, stroke = 'accent', strokeWidth) {
      const cmd = {
        op: 'line',
        x1: Number(x1) || 0,
        y1: Number(y1) || 0,
        x2: Number(x2) || 0,
        y2: Number(y2) || 0,
        stroke: String(stroke ?? 'accent'),
      };
      if (Number.isFinite(strokeWidth)) cmd.strokeWidth = strokeWidth;
      commands.push(cmd);
      return builder;
    },
    polyline(points, opts = {}) {
      const normalized = Array.isArray(points)
        ? points.map((pt) => [Number(pt?.[0]) || 0, Number(pt?.[1]) || 0])
        : [];
      const cmd = { op: 'polyline', points: normalized };
      if (opts.stroke !== undefined) cmd.stroke = opts.stroke;
      if (Number.isFinite(opts.strokeWidth)) cmd.strokeWidth = opts.strokeWidth;
      if (opts.fill !== undefined) cmd.fill = opts.fill;
      if (opts.closed !== undefined) cmd.closed = Boolean(opts.closed);
      commands.push(cmd);
      return builder;
    },
    path(cmdsOrFn, opts = {}) {
      let cmds;
      if (typeof cmdsOrFn === 'function') {
        const pb = createPathBuilder();
        cmdsOrFn(pb);
        cmds = pb.build();
      } else {
        cmds = Array.isArray(cmdsOrFn) ? cmdsOrFn.map((c) => ({ ...c })) : [];
      }
      const cmd = { op: 'path', cmds };
      if (opts.fill !== undefined) cmd.fill = opts.fill;
      if (opts.stroke !== undefined) cmd.stroke = opts.stroke;
      if (Number.isFinite(opts.strokeWidth)) cmd.strokeWidth = opts.strokeWidth;
      commands.push(cmd);
      return builder;
    },
    grid(x, y, w, h, cols, rows, opts = {}) {
      const cmd = {
        op: 'grid',
        x: Number(x) || 0,
        y: Number(y) || 0,
        w: Number(w) || 0,
        h: Number(h) || 0,
        cols: Math.max(0, Math.floor(Number(cols) || 0)),
        rows: Math.max(0, Math.floor(Number(rows) || 0)),
      };
      if (opts.stroke !== undefined) cmd.stroke = opts.stroke;
      if (Number.isFinite(opts.strokeWidth)) cmd.strokeWidth = opts.strokeWidth;
      commands.push(cmd);
      return builder;
    },
    text(x, y, text, opts = {}) {
      const cmd = {
        op: 'text',
        x: Number(x) || 0,
        y: Number(y) || 0,
        text: String(text ?? ''),
      };
      if (opts.color !== undefined) cmd.color = opts.color;
      if (Number.isFinite(opts.size)) cmd.size = opts.size;
      if (opts.align !== undefined) cmd.align = opts.align;
      if (opts.baseline !== undefined) cmd.baseline = opts.baseline;
      if (opts.mono !== undefined) cmd.mono = Boolean(opts.mono);
      commands.push(cmd);
      return builder;
    },
    tag(x, y, text, opts = {}) {
      const cmd = {
        op: 'tag',
        x: Number(x) || 0,
        y: Number(y) || 0,
        text: String(text ?? ''),
      };
      if (opts.bg !== undefined) cmd.bg = opts.bg;
      if (opts.color !== undefined) cmd.color = opts.color;
      if (opts.border !== undefined) cmd.border = opts.border;
      if (opts.align !== undefined) cmd.align = opts.align;
      commands.push(cmd);
      return builder;
    },
    clip(x, y, w, h) {
      commands.push({
        op: 'clip',
        x: Number(x) || 0,
        y: Number(y) || 0,
        w: Math.max(0, Number(w) || 0),
        h: Math.max(0, Number(h) || 0),
      });
      return builder;
    },
    unclip() {
      commands.push({ op: 'unclip' });
      return builder;
    },
    push(cmd) {
      if (cmd && typeof cmd === 'object' && typeof cmd.op === 'string') {
        commands.push({ ...cmd });
      }
      return builder;
    },
    reset() {
      commands.length = 0;
      return builder;
    },
    get length() {
      return commands.length;
    },
    build() {
      return commands.slice();
    },
    toCommands() {
      return commands.slice();
    },
    toJSON() {
      return commands.slice();
    },
  };

  return builder;
}

function traceRoundedRect(ctx, x, y, w, h, radius) {
  const rad = Math.max(0, Math.min(Number(radius) || 0, w / 2, h / 2));
  ctx.beginPath?.();
  if (rad <= 0) {
    if (typeof ctx.rect === 'function') {
      ctx.rect(x, y, w, h);
      return true;
    }
    return false;
  }
  if (typeof ctx.roundRect === 'function') {
    ctx.roundRect(x, y, w, h, rad);
    return true;
  }
  if (
    typeof ctx.moveTo === 'function' &&
    typeof ctx.lineTo === 'function' &&
    typeof ctx.quadraticCurveTo === 'function'
  ) {
    ctx.moveTo(x + rad, y);
    ctx.lineTo(x + w - rad, y);
    ctx.quadraticCurveTo(x + w, y, x + w, y + rad);
    ctx.lineTo(x + w, y + h - rad);
    ctx.quadraticCurveTo(x + w, y + h, x + w - rad, y + h);
    ctx.lineTo(x + rad, y + h);
    ctx.quadraticCurveTo(x, y + h, x, y + h - rad);
    ctx.lineTo(x, y + rad);
    ctx.quadraticCurveTo(x, y, x + rad, y);
    ctx.closePath?.();
    return true;
  }
  return false;
}

function normalizeCommandList(input, info) {
  if (!input) return [];
  if (typeof input === 'function') {
    const b = createCanvasBuilder();
    const res = input({ ...info, builder: b });
    if (Array.isArray(res)) return res;
    if (res && typeof res.build === 'function') return res.build();
    return b.build();
  }
  if (Array.isArray(input)) return input;
  if (typeof input.build === 'function') return input.build();
  if (typeof input.toCommands === 'function') return input.toCommands();
  return [];
}

/**
 * Execute a `manifold-canvas-v1` command list onto an HTML5 Canvas2D context.
 */
export function renderManifoldCanvas(ctx, commands, options = {}) {
  if (!ctx) return;
  const width = Number.isFinite(options.width) ? options.width : (ctx.canvas?.width ?? 240);
  const height = Number.isFinite(options.height) ? options.height : (ctx.canvas?.height ?? 140);
  const theme = options.theme ?? THEME_PRESETS['manifold-slate'];
  const palette = options.palette ?? null;
  const list = normalizeCommandList(commands, { width, height, theme, palette });

  const resolve = (tok, fallback = null) => resolveCanvasColor(tok, theme, palette) ?? fallback;

  let clipDepth = 0;

  for (const cmd of list) {
    if (!cmd || typeof cmd !== 'object') continue;
    switch (cmd.op) {
      case 'clear': {
        const col = resolve(cmd.color, theme.surfaces.well);
        ctx.fillStyle = col;
        ctx.fillRect?.(0, 0, width, height);
        break;
      }
      case 'rect': {
        const x = Number(cmd.x) || 0;
        const y = Number(cmd.y) || 0;
        const w = Math.max(0, Number(cmd.w) || 0);
        const h = Math.max(0, Number(cmd.h) || 0);
        const radius = Number(cmd.radius) || 0;
        const fill = resolve(cmd.fill);
        const stroke = resolve(cmd.stroke);
        const traced = traceRoundedRect(ctx, x, y, w, h, radius);
        if (fill && fill !== 'transparent') {
          ctx.fillStyle = fill;
          if (traced && typeof ctx.fill === 'function') ctx.fill();
          else ctx.fillRect?.(x, y, w, h);
        }
        if (stroke && stroke !== 'transparent') {
          ctx.strokeStyle = stroke;
          ctx.lineWidth = Number.isFinite(cmd.strokeWidth) ? Math.max(0.1, cmd.strokeWidth) : 1;
          if (traced && typeof ctx.stroke === 'function') ctx.stroke();
          else ctx.strokeRect?.(x, y, w, h);
        }
        break;
      }
      case 'circle': {
        const cx = Number(cmd.cx) || 0;
        const cy = Number(cmd.cy) || 0;
        const r = Math.max(0, Number(cmd.r) || 0);
        const fill = resolve(cmd.fill);
        const stroke = resolve(cmd.stroke);
        ctx.beginPath?.();
        ctx.arc?.(cx, cy, r, 0, Math.PI * 2);
        if (fill && fill !== 'transparent') {
          ctx.fillStyle = fill;
          ctx.fill?.();
        }
        if (stroke && stroke !== 'transparent') {
          ctx.strokeStyle = stroke;
          ctx.lineWidth = Number.isFinite(cmd.strokeWidth) ? Math.max(0.1, cmd.strokeWidth) : 1;
          ctx.stroke?.();
        }
        break;
      }
      case 'line': {
        const stroke = resolve(cmd.stroke, theme.accent);
        if (!stroke || stroke === 'transparent') break;
        ctx.strokeStyle = stroke;
        ctx.lineWidth = Number.isFinite(cmd.strokeWidth) ? Math.max(0.1, cmd.strokeWidth) : 1;
        ctx.beginPath?.();
        ctx.moveTo?.(Number(cmd.x1) || 0, Number(cmd.y1) || 0);
        ctx.lineTo?.(Number(cmd.x2) || 0, Number(cmd.y2) || 0);
        ctx.stroke?.();
        break;
      }
      case 'polyline': {
        const pts = Array.isArray(cmd.points) ? cmd.points : [];
        if (!pts.length) break;
        const fill = resolve(cmd.fill);
        const stroke = resolve(cmd.stroke);
        ctx.beginPath?.();
        for (let i = 0; i < pts.length; i++) {
          const px = Number(pts[i]?.[0]) || 0;
          const py = Number(pts[i]?.[1]) || 0;
          if (i === 0) ctx.moveTo?.(px, py);
          else ctx.lineTo?.(px, py);
        }
        if (cmd.closed) ctx.closePath?.();
        if (fill && fill !== 'transparent') {
          ctx.fillStyle = fill;
          ctx.fill?.();
        }
        if (stroke && stroke !== 'transparent') {
          ctx.strokeStyle = stroke;
          ctx.lineWidth = Number.isFinite(cmd.strokeWidth) ? Math.max(0.1, cmd.strokeWidth) : 1.5;
          ctx.stroke?.();
        }
        break;
      }
      case 'path': {
        const cmds = Array.isArray(cmd.cmds) ? cmd.cmds : [];
        if (!cmds.length) break;
        const fill = resolve(cmd.fill);
        const stroke = resolve(cmd.stroke);
        ctx.beginPath?.();
        for (const seg of cmds) {
          if (!seg || typeof seg !== 'object') continue;
          switch (seg.t) {
            case 'M':
              ctx.moveTo?.(Number(seg.x) || 0, Number(seg.y) || 0);
              break;
            case 'L':
              ctx.lineTo?.(Number(seg.x) || 0, Number(seg.y) || 0);
              break;
            case 'Q':
              ctx.quadraticCurveTo?.(
                Number(seg.cpx ?? seg.cx) || 0,
                Number(seg.cpy ?? seg.cy) || 0,
                Number(seg.x) || 0,
                Number(seg.y) || 0,
              );
              break;
            case 'C':
              ctx.bezierCurveTo?.(
                Number(seg.cp1x ?? seg.x1) || 0,
                Number(seg.cp1y ?? seg.y1) || 0,
                Number(seg.cp2x ?? seg.x2) || 0,
                Number(seg.cp2y ?? seg.y2) || 0,
                Number(seg.x) || 0,
                Number(seg.y) || 0,
              );
              break;
            case 'Z':
              ctx.closePath?.();
              break;
            default:
              break;
          }
        }
        if (fill && fill !== 'transparent') {
          ctx.fillStyle = fill;
          ctx.fill?.();
        }
        if (stroke && stroke !== 'transparent') {
          ctx.strokeStyle = stroke;
          ctx.lineWidth = Number.isFinite(cmd.strokeWidth) ? Math.max(0.1, cmd.strokeWidth) : 1.5;
          ctx.stroke?.();
        }
        break;
      }
      case 'grid': {
        const gx = Number(cmd.x) || 0;
        const gy = Number(cmd.y) || 0;
        const gw = Math.max(0, Number(cmd.w) || 0);
        const gh = Math.max(0, Number(cmd.h) || 0);
        const cols = Math.max(0, Math.floor(Number(cmd.cols) || 0));
        const rows = Math.max(0, Math.floor(Number(cmd.rows) || 0));
        const stroke = resolve(cmd.stroke, theme.surfaces.grid);
        if (!stroke || stroke === 'transparent') break;
        ctx.strokeStyle = stroke;
        ctx.lineWidth = Number.isFinite(cmd.strokeWidth) ? Math.max(0.1, cmd.strokeWidth) : 1;
        ctx.beginPath?.();
        for (let c = 1; c < cols; c++) {
          const lx = gx + (gw * c) / cols;
          ctx.moveTo?.(lx, gy);
          ctx.lineTo?.(lx, gy + gh);
        }
        for (let r = 1; r < rows; r++) {
          const ly = gy + (gh * r) / rows;
          ctx.moveTo?.(gx, ly);
          ctx.lineTo?.(gx + gw, ly);
        }
        ctx.stroke?.();
        break;
      }
      case 'text': {
        const text = String(cmd.text ?? '');
        if (!text) break;
        const col = resolve(cmd.color, theme.ink.wellText ?? theme.ink.text);
        const px = Number.isFinite(cmd.size) ? Math.max(7, Math.min(64, cmd.size)) : 10.5;
        const family = cmd.mono ? theme.typography.mono : theme.typography.ui;
        ctx.font = `500 ${px}px ${family}`;
        ctx.fillStyle = col;
        const rawAlign = String(cmd.align ?? 'left').toLowerCase();
        ctx.textAlign =
          rawAlign === 'center' || rawAlign === 'middle'
            ? 'center'
            : rawAlign === 'right' || rawAlign === 'end'
              ? 'right'
              : 'left';
        const rawBase = String(cmd.baseline ?? 'top').toLowerCase();
        ctx.textBaseline =
          rawBase === 'middle' || rawBase === 'center'
            ? 'middle'
            : rawBase === 'bottom'
              ? 'bottom'
              : rawBase === 'alphabetic'
                ? 'alphabetic'
                : 'top';
        ctx.fillText?.(text, Number(cmd.x) || 0, Number(cmd.y) || 0);
        break;
      }
      case 'tag': {
        const text = String(cmd.text ?? '');
        if (!text) break;
        drawCanvasTag(ctx, text, Number(cmd.x) || 0, Number(cmd.y) || 0, {
          theme,
          bg: resolve(cmd.bg, withAlpha(theme.surfaces.well, 0.92)),
          color: resolve(cmd.color, theme.ink.wellText ?? theme.ink.text),
          border: resolve(cmd.border, theme.surfaces.wellBorder ?? theme.surfaces.border),
          align: cmd.align ?? 'left',
          baseline: 'top',
          font: `600 10px ${theme.typography.mono}`,
        });
        break;
      }
      case 'clip': {
        ctx.save?.();
        ctx.beginPath?.();
        ctx.rect?.(
          Number(cmd.x) || 0,
          Number(cmd.y) || 0,
          Math.max(0, Number(cmd.w) || 0),
          Math.max(0, Number(cmd.h) || 0),
        );
        ctx.clip?.();
        clipDepth += 1;
        break;
      }
      case 'unclip': {
        if (clipDepth > 0) {
          ctx.restore?.();
          clipDepth -= 1;
        }
        break;
      }
      default:
        break;
    }
  }

  while (clipDepth > 0) {
    ctx.restore?.();
    clipDepth -= 1;
  }
}

/**
 * Mount a portable `ManifoldCanvas` HTML5 Canvas2D surface inside `element`.
 * Repaints automatically on theme changes and ResizeObserver events, and supports
 * optional pointer/hover callbacks.
 */
export function mountManifoldCanvas(element, spec = {}) {
  if (!element) throw new TypeError('mountManifoldCanvas requires a target element');

  let currentCommands = spec.commands ?? [];
  let palette = spec.palette ?? null;
  let explicitTheme = spec.theme ?? null;
  const fixedWidth = Number.isFinite(spec.width) ? Math.max(32, spec.width) : null;
  const height = Number.isFinite(spec.height) ? Math.max(24, spec.height) : 140;

  element.classList?.add('mf-manifold-canvas-host');
  if (element.style) {
    element.style.display = 'block';
    element.style.height = `${height}px`;
    if (fixedWidth !== null) element.style.width = `${fixedWidth}px`;
  }

  const canvas = (element.ownerDocument ?? globalThis.document).createElement('canvas');
  canvas.className = 'mf-manifold-canvas';
  canvas.setAttribute?.('role', 'img');
  canvas.setAttribute?.('aria-label', spec.label ?? 'Canvas');
  if (canvas.style) {
    canvas.style.display = 'block';
    canvas.style.width = '100%';
    canvas.style.height = '100%';
  }
  element.replaceChildren?.(canvas);
  if (!element.replaceChildren && element.appendChild) {
    element.appendChild(canvas);
  }

  let disposed = false;

  const getLogicalSize = () => {
    const rect =
      typeof element.getBoundingClientRect === 'function' ? element.getBoundingClientRect() : null;
    const w = fixedWidth ?? Math.max(32, Math.round(rect?.width || element.clientWidth || 240));
    const h = Math.max(24, Math.round(rect?.height || element.clientHeight || height));
    return { width: w, height: h };
  };

  const redraw = () => {
    if (disposed) return;
    const ctx = canvas.getContext?.('2d');
    if (!ctx) return;
    const theme = explicitTheme ?? resolveTheme(element);
    const { width, height: h } = getLogicalSize();
    const dpr = Math.max(1, Number(globalThis.window?.devicePixelRatio) || 1);
    canvas.width = Math.max(1, Math.round(width * dpr));
    canvas.height = Math.max(1, Math.round(h * dpr));
    ctx.setTransform?.(dpr, 0, 0, dpr, 0, 0);

    // Default themed well backdrop + border matching crates/manifold-ui/src/canvas.rs
    const wellBg = resolveCanvasColor(spec.background, theme, palette) ?? theme.surfaces.well;
    ctx.fillStyle = wellBg;
    ctx.fillRect?.(0, 0, width, h);

    renderManifoldCanvas(ctx, currentCommands, {
      width,
      height: h,
      theme,
      palette,
    });

    const borderCol =
      resolveCanvasColor(spec.border, theme, palette) ??
      theme.surfaces.wellBorder ??
      theme.surfaces.border;
    if (borderCol && borderCol !== 'transparent') {
      ctx.strokeStyle = borderCol;
      ctx.lineWidth = 1;
      ctx.strokeRect?.(0.5, 0.5, Math.max(0, width - 1), Math.max(0, h - 1));
    }
  };

  const pointerCoords = (e) => {
    const rect =
      typeof canvas.getBoundingClientRect === 'function'
        ? canvas.getBoundingClientRect()
        : { left: 0, top: 0, width: fixedWidth ?? 240, height };
    const x = (Number(e?.clientX) || 0) - (Number(rect.left) || 0);
    const y = (Number(e?.clientY) || 0) - (Number(rect.top) || 0);
    const w = Math.max(1, Number(rect.width) || fixedWidth || 240);
    const h = Math.max(1, Number(rect.height) || height);
    return {
      x,
      y,
      nx: Math.max(0, Math.min(1, x / w)),
      ny: Math.max(0, Math.min(1, y / h)),
      width: w,
      height: h,
      event: e,
    };
  };

  const onPointerDown = (e) => spec.onPointerDown?.(pointerCoords(e));
  const onPointerMove = (e) => {
    const coords = pointerCoords(e);
    spec.onPointerMove?.(coords);
    spec.onHover?.(coords);
  };
  const onPointerUp = (e) => spec.onPointerUp?.(pointerCoords(e));
  const onPointerLeave = (e) => spec.onLeave?.(pointerCoords(e));

  const hasPointer = Boolean(
    spec.onPointerDown || spec.onPointerMove || spec.onPointerUp || spec.onHover || spec.onLeave,
  );
  if (hasPointer && typeof canvas.addEventListener === 'function') {
    if (spec.onPointerDown) canvas.addEventListener('pointerdown', onPointerDown);
    if (spec.onPointerMove || spec.onHover) canvas.addEventListener('pointermove', onPointerMove);
    if (spec.onPointerUp) canvas.addEventListener('pointerup', onPointerUp);
    if (spec.onLeave) canvas.addEventListener('pointerleave', onPointerLeave);
  }

  const stopTheme = onThemeChange(redraw);
  const stopResize = observeResize(element, redraw);

  redraw();

  const handle = {
    element,
    canvas,
    setCommands(cmds) {
      currentCommands = cmds ?? [];
      redraw();
    },
    setPalette(nextPalette) {
      palette = nextPalette ?? null;
      redraw();
    },
    setTheme(nextTheme) {
      explicitTheme = nextTheme ?? null;
      redraw();
    },
    getCommands() {
      const { width, height: h } = getLogicalSize();
      return normalizeCommandList(currentCommands, {
        width,
        height: h,
        theme: explicitTheme ?? resolveTheme(element),
        palette,
      });
    },
    redraw,
    paint: redraw,
    destroy() {
      if (disposed) return;
      disposed = true;
      stopTheme();
      stopResize();
      if (hasPointer && typeof canvas.removeEventListener === 'function') {
        if (spec.onPointerDown) canvas.removeEventListener('pointerdown', onPointerDown);
        if (spec.onPointerMove || spec.onHover)
          canvas.removeEventListener('pointermove', onPointerMove);
        if (spec.onPointerUp) canvas.removeEventListener('pointerup', onPointerUp);
        if (spec.onLeave) canvas.removeEventListener('pointerleave', onPointerLeave);
      }
      element.replaceChildren?.();
    },
  };

  return finishMount(handle, spec);
}
