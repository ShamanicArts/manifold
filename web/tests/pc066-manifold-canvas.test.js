import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import {
  applyTheme,
  createCanvasBuilder,
  createTheme,
  isLightColor,
  mountManifoldCanvas,
  mountProjectView,
  renderManifoldCanvas,
  resolveCanvasColor,
  THEME_PRESETS,
} from '../../packages/manifold/ui/index.js';
import { createInstrument, gain, oscillator, svf } from '../../packages/manifold/index.js';
import { lowerDevice } from '../../packages/manifold/graph.js';

function createRecordingCtx(width = 320, height = 160) {
  const ops = [];
  const ctx = {
    canvas: { width, height },
    fillStyle: '',
    strokeStyle: '',
    lineWidth: 1,
    font: '',
    textAlign: 'left',
    textBaseline: 'top',
    globalAlpha: 1,
    ops,
    save() {
      ops.push({ fn: 'save' });
    },
    restore() {
      ops.push({ fn: 'restore' });
    },
    setTransform(...args) {
      ops.push({ fn: 'setTransform', args });
    },
    beginPath() {
      ops.push({ fn: 'beginPath' });
    },
    closePath() {
      ops.push({ fn: 'closePath' });
    },
    rect(x, y, w, h) {
      ops.push({ fn: 'rect', x, y, w, h });
    },
    roundRect(x, y, w, h, r) {
      ops.push({ fn: 'roundRect', x, y, w, h, r });
    },
    arc(cx, cy, r, a0, a1) {
      ops.push({ fn: 'arc', cx, cy, r, a0, a1 });
    },
    moveTo(x, y) {
      ops.push({ fn: 'moveTo', x, y });
    },
    lineTo(x, y) {
      ops.push({ fn: 'lineTo', x, y });
    },
    quadraticCurveTo(cpx, cpy, x, y) {
      ops.push({ fn: 'quadraticCurveTo', cpx, cpy, x, y });
    },
    bezierCurveTo(cp1x, cp1y, cp2x, cp2y, x, y) {
      ops.push({ fn: 'bezierCurveTo', cp1x, cp1y, cp2x, cp2y, x, y });
    },
    fill() {
      ops.push({ fn: 'fill', fillStyle: ctx.fillStyle, alpha: ctx.globalAlpha });
    },
    stroke() {
      ops.push({ fn: 'stroke', strokeStyle: ctx.strokeStyle, lineWidth: ctx.lineWidth });
    },
    fillRect(x, y, w, h) {
      ops.push({ fn: 'fillRect', x, y, w, h, fillStyle: ctx.fillStyle });
    },
    clearRect(x, y, w, h) {
      ops.push({ fn: 'clearRect', x, y, w, h });
    },
    setLineDash(dash) {
      ops.push({ fn: 'setLineDash', dash });
    },
    strokeRect(x, y, w, h) {
      ops.push({ fn: 'strokeRect', x, y, w, h, strokeStyle: ctx.strokeStyle });
    },
    clip() {
      ops.push({ fn: 'clip' });
    },
    measureText(text) {
      return { width: String(text).length * 6.2 };
    },
    fillText(text, x, y) {
      ops.push({
        fn: 'fillText',
        text,
        x,
        y,
        fillStyle: ctx.fillStyle,
        font: ctx.font,
        align: ctx.textAlign,
        baseline: ctx.textBaseline,
      });
    },
  };
  return ctx;
}

function installFakeDom() {
  const prevDoc = globalThis.document;
  const prevWin = globalThis.window;
  const prevRo = globalThis.ResizeObserver;

  const resizeObservers = [];
  class FakeResizeObserver {
    constructor(cb) {
      this.cb = cb;
      this.targets = new Set();
      resizeObservers.push(this);
    }
    observe(el) {
      this.targets.add(el);
    }
    disconnect() {
      this.targets.clear();
    }
    trigger() {
      this.cb([]);
    }
  }

  function makeElement(tag) {
    const attrs = new Map();
    const listeners = new Map();
    const classes = new Set();
    const children = [];
    const customProps = new Map();
    let textContent = '';
    const ctx = String(tag).toLowerCase() === 'canvas' ? createRecordingCtx(320, 160) : null;

    const el = {
      nodeType: 1,
      tagName: String(tag).toUpperCase(),
      ownerDocument: null,
      parentElement: null,
      children,
      dataset: {},
      disabled: false,
      hidden: false,
      tabIndex: 0,
      width: 320,
      height: 160,
      clientWidth: 320,
      clientHeight: 160,
      get lastElementChild() {
        return children[children.length - 1] ?? null;
      },
      get textContent() {
        return textContent;
      },
      set textContent(v) {
        textContent = String(v ?? '');
      },
      get className() {
        return [...classes].join(' ');
      },
      set className(v) {
        classes.clear();
        for (const t of String(v ?? '').split(/\s+/)) if (t) classes.add(t);
      },
      style: {
        setProperty(k, v) {
          customProps.set(k, String(v));
        },
        getPropertyValue(k) {
          return customProps.get(k) ?? '';
        },
        removeProperty(k) {
          customProps.delete(k);
        },
      },
      classList: {
        add(...names) {
          for (const n of names) if (n) classes.add(n);
        },
        remove(...names) {
          for (const n of names) classes.delete(n);
        },
        contains(name) {
          return classes.has(name);
        },
        toggle(name, force) {
          if (force === undefined) {
            if (classes.has(name)) classes.delete(name);
            else classes.add(name);
          } else if (force) classes.add(name);
          else classes.delete(name);
        },
      },
      setAttribute(k, v) {
        attrs.set(k, String(v));
      },
      getAttribute(k) {
        return attrs.get(k) ?? null;
      },
      hasAttribute(k) {
        return attrs.has(k);
      },
      removeAttribute(k) {
        attrs.delete(k);
      },
      append(...nodes) {
        for (const n of nodes) {
          if (!n || typeof n !== 'object') continue;
          n.parentElement = el;
          children.push(n);
        }
      },
      appendChild(node) {
        node.parentElement = el;
        children.push(node);
        return node;
      },
      insertBefore(node, ref) {
        const curIdx = children.indexOf(node);
        if (curIdx >= 0) children.splice(curIdx, 1);
        node.parentElement = el;
        const idx = ref ? children.indexOf(ref) : -1;
        if (idx >= 0) children.splice(idx, 0, node);
        else children.push(node);
        return node;
      },
      replaceChildren(...nodes) {
        children.length = 0;
        for (const n of nodes) {
          if (n && typeof n === 'object') {
            n.parentElement = el;
            children.push(n);
          }
        }
      },
      prepend(...nodes) {
        for (let i = nodes.length - 1; i >= 0; i--) {
          const n = nodes[i];
          if (n && typeof n === 'object') {
            n.parentElement = el;
            children.unshift(n);
          }
        }
      },
      remove() {
        if (!el.parentElement) return;
        const idx = el.parentElement.children.indexOf(el);
        if (idx >= 0) el.parentElement.children.splice(idx, 1);
        el.parentElement = null;
      },
      closest(selector) {
        if (selector === '[data-mf-theme]') {
          let cur = el;
          while (cur) {
            if (cur.hasAttribute('data-mf-theme')) return cur;
            cur = cur.parentElement;
          }
        }
        return null;
      },
      getBoundingClientRect() {
        return {
          left: 10,
          top: 20,
          width: el.clientWidth || 320,
          height: el.clientHeight || 160,
          right: 10 + (el.clientWidth || 320),
          bottom: 20 + (el.clientHeight || 160),
        };
      },
      getContext(kind) {
        return kind === '2d' ? ctx : null;
      },
      addEventListener(type, fn) {
        if (!listeners.has(type)) listeners.set(type, new Set());
        listeners.get(type).add(fn);
      },
      removeEventListener(type, fn) {
        listeners.get(type)?.delete(fn);
      },
      dispatchEvent(ev) {
        for (const fn of [...(listeners.get(ev.type) ?? [])]) fn(ev);
      },
      click() {
        el.dispatchEvent({ type: 'click', preventDefault() {} });
      },
      queryAll(pred, out = []) {
        if (pred(el)) out.push(el);
        for (const c of children) c.queryAll?.(pred, out);
        return out;
      },
    };
    return el;
  }

  const docEl = makeElement('html');
  const body = makeElement('body');
  docEl.append(body);
  const doc = {
    documentElement: docEl,
    body,
    activeElement: null,
    createElement(tag) {
      const el = makeElement(tag);
      el.ownerDocument = doc;
      return el;
    },
    addEventListener() {},
    removeEventListener() {},
  };
  docEl.ownerDocument = doc;
  body.ownerDocument = doc;

  globalThis.document = doc;
  globalThis.window = {
    devicePixelRatio: 2,
    innerWidth: 1280,
    innerHeight: 720,
    addEventListener() {},
    removeEventListener() {},
  };
  globalThis.ResizeObserver = FakeResizeObserver;

  return {
    doc,
    resizeObservers,
    restore() {
      globalThis.document = prevDoc;
      globalThis.window = prevWin;
      globalThis.ResizeObserver = prevRo;
    },
  };
}

describe('PC-066 ManifoldCanvas (JS Canvas2D + semantic themes + ProjectView)', () => {
  it('createCanvasBuilder emits valid JSON-serializable manifold-canvas-v1 commands', () => {
    const cmds = createCanvasBuilder()
      .clear('well')
      .grid(8, 8, 280, 120, 4, 4, { stroke: 'grid', strokeWidth: 1 })
      .rect(10, 10, 80, 40, { fill: 'panel', stroke: 'border', radius: 4, strokeWidth: 1.5 })
      .circle(150, 70, 22, { fill: 'palette:cyan', stroke: '#ffffffaa', strokeWidth: 1 })
      .line(10, 120, 290, 120, 'accent', 2)
      .polyline(
        [
          [12, 100],
          [80, 45],
          [160, 88],
          [260, 30],
        ],
        { stroke: 'palette:amber', strokeWidth: 2, fill: '#fbbf2433', closed: true },
      )
      .path(
        (p) =>
          p
            .moveTo(20, 100)
            .lineTo(60, 80)
            .quadTo(120, 20, 180, 70)
            .cubicTo(200, 90, 240, 20, 270, 60)
            .close(),
        { stroke: 'accent', fill: '#38bdf822', strokeWidth: 1.75 },
      )
      .clip(16, 16, 200, 100)
      .text(24, 24, 'RESONANCE', { color: 'wellText', size: 11, mono: true, align: 'left' })
      .tag(280, 16, '-6.0 dB', { bg: 'well', color: 'palette:cyan', border: 'wellBorder', align: 'right' })
      .unclip()
      .build();

    const roundTrip = JSON.parse(JSON.stringify(cmds));
    assert.equal(roundTrip.length, 11);
    assert.deepEqual(
      roundTrip.map((c) => c.op),
      ['clear', 'grid', 'rect', 'circle', 'line', 'polyline', 'path', 'clip', 'text', 'tag', 'unclip'],
    );
    assert.equal(roundTrip[6].cmds.length, 5);
    assert.deepEqual(
      roundTrip[6].cmds.map((s) => s.t),
      ['M', 'L', 'Q', 'C', 'Z'],
    );
  });

  it('resolveCanvasColor & renderManifoldCanvas honor dark and light-panel/dark-well themes', () => {
    for (const themeId of ['manifold-slate', 'mpc-cream', 'arrakis-sand']) {
      const theme = THEME_PRESETS[themeId];
      assert.equal(resolveCanvasColor('well', theme), theme.surfaces.well);
      assert.equal(resolveCanvasColor('wellText', theme), theme.ink.wellText);
      assert.equal(resolveCanvasColor('palette:cyan', theme), theme.palette.cyan.colour);
      assert.equal(resolveCanvasColor('#38bdf880', theme), 'rgba(56,189,248,0.502)');
      // Light-panel / dark-well themes keep dark well + light wellText
      if (themeId === 'mpc-cream' || themeId === 'arrakis-sand') {
        assert.equal(isLightColor(resolveCanvasColor('panel', theme)), true);
        assert.equal(isLightColor(resolveCanvasColor('well', theme)), false);
        assert.equal(isLightColor(resolveCanvasColor('wellText', theme)), true);
      }

      const ctx = createRecordingCtx(300, 150);
      const cmds = createCanvasBuilder()
        .clear('well')
        .grid(0, 0, 300, 150, 4, 2)
        .rect(8, 8, 40, 20, { fill: 'wellControl', stroke: 'wellBorder', radius: 3 })
        .circle(90, 40, 12, { fill: 'palette:amber', stroke: 'wellText' })
        .line(0, 75, 300, 75, 'accent', 1.5)
        .polyline(
          [
            [10, 110],
            [150, 40],
            [290, 110],
          ],
          { stroke: 'palette:cyan', fill: '#22d3ee40', closed: true },
        )
        .path((p) => p.moveTo(10, 20).quadTo(150, 120, 290, 20).cubicTo(240, 10, 60, 10, 10, 20).close(), {
          stroke: 'wellAccent',
          fill: '#ffffff18',
        })
        .clip(10, 10, 280, 130)
        .text(20, 24, 'FILTER', { color: 'wellText', mono: true })
        .tag(280, 20, '1.2 kHz', { align: 'right' })
        .unclip()
        .build();

      renderManifoldCanvas(ctx, cmds, { width: 300, height: 150, theme });

      const fns = ctx.ops.map((o) => o.fn);
      assert.ok(fns.includes('fillRect'), `${themeId} drew clear`);
      assert.ok(fns.includes('roundRect'), `${themeId} drew rounded rect / tag`);
      assert.ok(fns.includes('arc'), `${themeId} drew circle`);
      assert.ok(fns.includes('quadraticCurveTo'), `${themeId} drew quadratic curve`);
      assert.ok(fns.includes('bezierCurveTo'), `${themeId} drew cubic curve`);
      assert.ok(fns.includes('clip'), `${themeId} applied clip`);
      assert.ok(fns.includes('fillText'), `${themeId} drew text and tag`);
      const saves = fns.filter((f) => f === 'save').length;
      const restores = fns.filter((f) => f === 'restore').length;
      assert.equal(saves, restores, `${themeId} balanced save/restore calls`);
    }
  });

  it('mountManifoldCanvas repaints on setCommands, ResizeObserver, theme changes, and fires pointer callbacks', () => {
    const env = installFakeDom();
    try {
      const host = env.doc.createElement('div');
      env.doc.body.append(host);
      applyTheme(host, 'mpc-cream');

      const pointerLog = [];
      const handle = mountManifoldCanvas(host, {
        height: 120,
        palette: 'cyan',
        commands: createCanvasBuilder().clear('well').text(8, 8, 'INIT', { color: 'wellText' }),
        onPointerDown: (info) => pointerLog.push(['down', info.nx, info.ny]),
        onHover: (info) => pointerLog.push(['hover', info.x, info.y]),
      });

      const ctx = handle.canvas.getContext('2d');
      assert.ok(ctx.ops.some((o) => o.fn === 'fillText' && o.text === 'INIT'));

      const countBeforeUpdate = ctx.ops.length;
      handle.setCommands(createCanvasBuilder().clear('well').tag(12, 12, 'LIVE'));
      assert.ok(ctx.ops.length > countBeforeUpdate);
      assert.ok(ctx.ops.some((o) => o.fn === 'fillText' && o.text === 'LIVE'));

      // Theme switch triggers automatic repaint
      const countBeforeTheme = ctx.ops.length;
      applyTheme(host, createTheme('arrakis-sand'));
      assert.ok(ctx.ops.length > countBeforeTheme, 'theme change triggers repaint');

      // ResizeObserver triggers automatic repaint
      const countBeforeResize = ctx.ops.length;
      for (const ro of env.resizeObservers) ro.trigger();
      assert.ok(ctx.ops.length > countBeforeResize, 'ResizeObserver triggers repaint');

      // Pointer callbacks normalize coordinates cleanly
      handle.canvas.dispatchEvent({ type: 'pointerdown', clientX: 170, clientY: 100 });
      handle.canvas.dispatchEvent({ type: 'pointermove', clientX: 90, clientY: 60 });
      assert.equal(pointerLog.length, 2);
      assert.equal(pointerLog[0][0], 'down');
      assert.ok(pointerLog[0][1] > 0.4 && pointerLog[0][1] < 0.6);

      handle.destroy();
      assert.equal(host.children.length, 0);
    } finally {
      env.restore();
    }
  });

  it('device.present() + mountProjectView lower and render canvas, web-slot, quality-badge, network-status, and modern controls', async () => {
    const env = installFakeDom();
    try {
      const dev = createInstrument({ id: 'pc066-test', name: 'PC-066 Test' });
      const osc = dev.add('osc', oscillator);
      const flt = dev.add('flt', svf);
      const out = dev.add('out', gain);
      dev.chain(osc, flt, out, dev.outputs.audio);

      const cutoff = dev.control('cutoff', flt.parameters.cutoff, {
        label: 'Cutoff',
        min: 60,
        max: 16000,
        default: 1200,
        unit: 'Hz',
        scale: 'log',
      });
      const mode = dev.control('mode', flt.parameters.mode, {
        label: 'Mode',
        min: 0,
        max: 2,
        default: 0,
      });
      const level = dev.control('level', out.parameters.level, {
        label: 'Level',
        min: 0,
        max: 1,
        default: 0.75,
      });

      dev.present((ui) => {
        ui.group('Canvas & Controls', (g) => {
          g.canvas({
            id: 'custom-graph',
            label: 'Custom Plot',
            height: 110,
            palette: 'cyan',
            commands: createCanvasBuilder()
              .clear('well')
              .grid(0, 0, 240, 110, 4, 2)
              .tag(12, 12, 'READY', { color: 'wellText' }),
          });
          g.webSlot({
            id: 'shader-leaf',
            url: 'https://example.local/viz',
            height: 160,
            fallbackLabel: '3D Viz Slot',
          });
          g.qualityBadge({ id: 'q-pill', label: 'DSP' });
          g.networkStatus({ id: 'net-pill' });
          g.valueCell(cutoff, { label: 'CUTOFF' });
          g.stepSelector(mode, { label: 'MODE', choices: ['LP', 'BP', 'HP'] });
          g.readoutField(level, { label: 'OUT' });
          g.encoder(level, { label: 'ENC', detents: 16, wrap: true });
        });
      });

      const lowered = lowerDevice(dev);
      const group = lowered.view[0];
      assert.equal(group.type, 'group');
      const types = group.children.map((c) => c.type);
      assert.ok(types.includes('canvas'));
      assert.ok(types.includes('web-slot'));
      assert.ok(types.includes('quality-badge'));
      assert.ok(types.includes('network-status'));

      const host = env.doc.createElement('div');
      env.doc.body.append(host);
      applyTheme(host, 'mpc-cream');

      const sent = [];
      let state = {
        view: lowered.view,
        graph: lowered.project,
        quality: { mode: 'auto', effectiveTier: 'studio', offline: false },
        network: { active: true, oscPort: 9000, linkPeers: 2 },
      };
      const listeners = new Set();
      const runtime = {
        snapshot: () => state,
        subscribe: (fn) => {
          listeners.add(fn);
          return () => listeners.delete(fn);
        },
        request: async (cmd) => {
          sent.push(cmd);
        },
      };

      const pv = mountProjectView(host, runtime);

      const canvases = host.queryAll((el) => el.classList.contains('mf-manifold-canvas'));
      assert.equal(canvases.length, 1, 'mounted ManifoldCanvas inside project-view');
      assert.ok(
        canvases[0].getContext('2d').ops.some((o) => o.fn === 'fillText' && o.text === 'READY'),
      );

      const slots = host.queryAll((el) => el.classList.contains('manifold-web-slot'));
      assert.equal(slots.length, 1);
      assert.equal(slots[0].dataset.webSlotId, 'shader-leaf');
      assert.equal(slots[0].dataset.webSlotUrl, 'https://example.local/viz');

      const qBadges = host.queryAll((el) => el.classList.contains('manifold-quality-badge'));
      assert.equal(qBadges.length, 1);
      assert.equal(qBadges[0].textContent, 'DSP AUTO · STUDIO');
      qBadges[0].click();
      assert.ok(
        sent.some((c) => c.operation === 'quality.setMode' && c.mode === 'studio'),
        'clicking quality-badge emits quality.setMode',
      );

      const netPills = host.queryAll((el) => el.classList.contains('manifold-network-status'));
      assert.equal(netPills.length, 1);
      assert.equal(netPills[0].textContent, 'OSC :9000 · LINK 2');

      pv.destroy();
    } finally {
      env.restore();
    }
  });
});
