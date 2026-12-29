import assert from 'node:assert/strict';
import fs from 'node:fs';
import { describe, it } from 'node:test';
import vm from 'node:vm';
import { pluginRuntime } from '../src/plugin-runtime.js';
import { mountCustomView } from '../../packages/manifold/ui/custom-view.js';
import { createBindings } from '../../packages/manifold/ui/bind.js';
import { mountProjectView } from '../../packages/manifold/ui/project-view.js';
import { mountValueCell, mountReadoutField } from '../../packages/manifold/ui/value-controls.js';
import { PreparedGraphRuntime } from '../../packages/manifold/prepared-runtime.js';
import { BrowserDeviceHost } from '../../packages/manifold/device-browser.js';
import {
  createEffect,
  createInstrument,
  gain,
  sineOscillator,
} from '../../packages/manifold/index.js';
import { startEffect, startInstrument } from '../../packages/manifold/browser.js';

const PROCESSOR_SOURCE = fs.readFileSync(
  new URL('../../packages/manifold/prepared-processor.js', import.meta.url),
  'utf8',
);
const CAPACITY = 2048;

function createFakeDom() {
  const winListeners = new Map();
  const docListeners = new Map();

  function createElement(tag) {
    const listeners = new Map();
    const attrs = new Map();
    const classes = new Set();
    const children = [];
    const customProps = new Map();
    let idVal = '';
    let classNameVal = '';
    let textContentVal = '';
    let valueVal = '';
    let rect = { left: 100, top: 80, right: 240, bottom: 108, width: 140, height: 28 };

    const syncClassSet = () => {
      classes.clear();
      for (const token of String(classNameVal).split(/\s+/)) {
        if (token) classes.add(token);
      }
    };

    const el = {
      nodeType: 1,
      tagName: String(tag).toUpperCase(),
      ownerDocument: null,
      parentElement: null,
      children,
      dataset: {},
      tabIndex: 0,
      hidden: false,
      disabled: false,
      type: '',
      isConnected: true,
      clientWidth: 140,
      clientHeight: 60,
      width: 140,
      height: 60,
      get id() {
        return idVal;
      },
      set id(v) {
        idVal = String(v ?? '');
        attrs.set('id', idVal);
      },
      get className() {
        return [...classes].join(' ');
      },
      set className(v) {
        classNameVal = String(v ?? '');
        syncClassSet();
      },
      get textContent() {
        return textContentVal;
      },
      set textContent(v) {
        textContentVal = String(v ?? '');
      },
      get value() {
        return valueVal;
      },
      set value(v) {
        valueVal = String(v ?? '');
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
        if (k === 'id') idVal = String(v);
        attrs.set(k, String(v));
      },
      getAttribute(k) {
        return attrs.get(k) ?? null;
      },
      removeAttribute(k) {
        attrs.delete(k);
      },
      hasAttribute(k) {
        return attrs.has(k);
      },
      appendChild(node) {
        if (!node) return node;
        if (node.parentElement && node.parentElement !== el) node.remove();
        children.push(node);
        node.parentElement = el;
        node.isConnected = true;
        return node;
      },
      removeChild(node) {
        const idx = children.indexOf(node);
        if (idx >= 0) {
          children.splice(idx, 1);
          node.parentElement = null;
          node.isConnected = false;
        }
        return node;
      },
      insertBefore(node, ref) {
        if (!node) return node;
        if (node.parentElement) node.remove();
        const idx = ref ? children.indexOf(ref) : -1;
        if (idx < 0) children.push(node);
        else children.splice(idx, 0, node);
        node.parentElement = el;
        node.isConnected = true;
        return node;
      },
      append(...nodes) {
        for (const n of nodes) el.appendChild(n);
      },
      prepend(...nodes) {
        for (let i = nodes.length - 1; i >= 0; i--) {
          el.insertBefore(nodes[i], children[0] ?? null);
        }
      },
      replaceChildren(...nodes) {
        for (const prev of [...children]) {
          prev.parentElement = null;
          prev.isConnected = false;
        }
        children.length = 0;
        for (const n of nodes) el.appendChild(n);
      },
      get lastElementChild() {
        return children.at(-1) ?? null;
      },
      remove() {
        if (el.parentElement) el.parentElement.removeChild(el);
        el.isConnected = false;
      },
      contains(target) {
        if (!target) return false;
        if (target === el) return true;
        return children.some((ch) => ch.contains?.(target));
      },
      closest() {
        return null;
      },
      getBoundingClientRect() {
        return { ...rect };
      },
      getContext() {
        return {
          setTransform() {},
          clearRect() {},
          fillRect() {},
          strokeRect() {},
          beginPath() {},
          closePath() {},
          moveTo() {},
          lineTo() {},
          arc() {},
          ellipse() {},
          roundRect() {},
          fill() {},
          stroke() {},
          save() {},
          restore() {},
          clip() {},
          rect() {},
          translate() {},
          rotate() {},
          scale() {},
          fillText() {},
          measureText: (t) => ({ width: String(t ?? '').length * 6 }),
          createLinearGradient: () => ({ addColorStop() {} }),
          createRadialGradient: () => ({ addColorStop() {} }),
          setLineDash() {},
        };
      },
      focus() {},
      select() {},
      scrollIntoView() {},
      setPointerCapture() {},
      hasPointerCapture() {
        return false;
      },
      releasePointerCapture() {},
      addEventListener(type, fn) {
        if (!listeners.has(type)) listeners.set(type, new Set());
        listeners.get(type).add(fn);
      },
      removeEventListener(type, fn) {
        listeners.get(type)?.delete(fn);
      },
      dispatch(type, event = {}) {
        const payload = {
          type,
          target: el,
          defaultPrevented: false,
          propagationStopped: false,
          preventDefault() {
            this.defaultPrevented = true;
          },
          stopPropagation() {
            this.propagationStopped = true;
          },
          ...event,
        };
        for (const fn of [...(listeners.get(type) ?? [])]) fn(payload);
        return payload;
      },
    };
    return el;
  }

  function walkFind(root, predicate) {
    if (!root) return null;
    if (predicate(root)) return root;
    for (const ch of root.children ?? []) {
      const hit = walkFind(ch, predicate);
      if (hit) return hit;
    }
    return null;
  }

  const head = createElement('head');
  const body = createElement('body');
  const documentElement = createElement('html');
  documentElement.append(head, body);

  const win = {
    innerWidth: 1280,
    innerHeight: 720,
    devicePixelRatio: 1,
    getComputedStyle: () => ({ getPropertyValue: () => '' }),
    addEventListener(type, fn) {
      if (!winListeners.has(type)) winListeners.set(type, new Set());
      winListeners.get(type).add(fn);
    },
    removeEventListener(type, fn) {
      winListeners.get(type)?.delete(fn);
    },
    dispatch(type, event = {}) {
      const payload = { type, preventDefault() {}, stopPropagation() {}, ...event };
      for (const fn of [...(winListeners.get(type) ?? [])]) fn(payload);
      return payload;
    },
  };

  const doc = {
    head,
    body,
    documentElement,
    defaultView: win,
    hidden: true,
    createElement(tag) {
      const node = createElement(tag);
      node.ownerDocument = doc;
      return node;
    },
    getElementById: (id) => walkFind(documentElement, (n) => n.id === id),
    addEventListener(type, fn) {
      if (!docListeners.has(type)) docListeners.set(type, new Set());
      docListeners.get(type).add(fn);
    },
    removeEventListener(type, fn) {
      docListeners.get(type)?.delete(fn);
    },
  };

  head.ownerDocument = doc;
  body.ownerDocument = doc;
  documentElement.ownerDocument = doc;

  return {
    doc,
    win,
    findByClass: (root, cls) => walkFind(root, (n) => n.classList?.contains(cls)),
  };
}

async function withDom(fn) {
  const prevDoc = globalThis.document;
  const prevWin = globalThis.window;
  const prevGetComputed = globalThis.getComputedStyle;
  const prevDpr = globalThis.devicePixelRatio;
  const env = createFakeDom();
  globalThis.document = env.doc;
  globalThis.window = env.win;
  globalThis.getComputedStyle = env.win.getComputedStyle;
  globalThis.devicePixelRatio = 1;
  try {
    return await fn(env);
  } finally {
    globalThis.document = prevDoc;
    globalThis.window = prevWin;
    globalThis.getComputedStyle = prevGetComputed;
    globalThis.devicePixelRatio = prevDpr;
  }
}

function createProcessorHarness({
  sampleRate = 48000,
  clockNowMs = () => 0,
  onProcess = null,
  includeQualityExport = true,
  includeOverloadExport = true,
  controlWords = 36,
} = {}) {
  let RegisteredClass = null;
  const postedMessages = [];
  const overloadCalls = [];
  const qualityCalls = [];

  class AudioWorkletProcessor {
    constructor() {
      this.port = {
        onmessage: null,
        postMessage(msg) {
          postedMessages.push(msg);
        },
      };
    }
  }

  const sandbox = {
    AudioWorkletProcessor,
    registerProcessor(_name, cls) {
      RegisteredClass = cls;
    },
    currentFrame: 0,
    sampleRate,
    performance: { now: () => clockNowMs() },
    Date: { now: () => Math.floor(clockNowMs()) },
    Int32Array,
    Uint32Array,
    Uint16Array,
    Float32Array,
    Float64Array,
    Uint8Array,
    SharedArrayBuffer,
    ArrayBuffer,
    Atomics,
    Math,
    Number,
    Array,
    Object,
    Map,
    Set,
    Error,
    RangeError,
    TypeError,
    Promise,
    WebAssembly: {
      Memory: WebAssembly.Memory,
      Instance: class FakeInstance {
        constructor(_module, imports) {
          const memory = imports.env.memory;
          const exports = {
            memory,
            __tls_size: { value: 64 },
            __tls_align: { value: 8 },
            __stack_pointer: { value: 0 },
            __wasm_init_tls() {},
            manifold_version: () => 5,
            manifold_prepared_version: () => 5,
            manifold_prepared_allocate: () => 4096,
            manifold_prepared_transfer: () => 0,
            manifold_prepared_parameter_target: () => 0,
            manifold_prepared_process: (handle, frames) => {
              if (onProcess) onProcess(handle, frames, memory);
              return 1;
            },
          };
          if (includeOverloadExport) {
            exports.manifold_prepared_set_overload_tier = (handle, tier) => {
              overloadCalls.push({ handle, tier });
            };
          }
          if (includeQualityExport) {
            exports.manifold_prepared_set_quality_mode = (handle, mode) => {
              qualityCalls.push({ handle, mode });
            };
          }
          this.exports = exports;
        }
      },
    },
    console,
  };

  vm.runInNewContext(PROCESSOR_SOURCE, sandbox, { filename: 'prepared-processor.js' });
  assert.ok(RegisteredClass, 'ManifoldPreparedProcessor must register');

  const memory = new WebAssembly.Memory({ initial: 32, maximum: 64, shared: true });
  const controlSab = new SharedArrayBuffer(controlWords * 4);
  const control = new Int32Array(controlSab);
  const inputPtr = 65536;
  const outputPtr = inputPtr + CAPACITY * 4 * 4;

  const processor = new RegisteredClass({
    processorOptions: {
      module: {},
      memory,
      control: controlSab,
      controlRing: null,
      telemetry: null,
    },
  });

  function publishGraph(handle, requestId = handle, { allowIdle = false } = {}) {
    const parameterBank = new SharedArrayBuffer(4);
    processor.port.onmessage({
      data: {
        type: 'publish',
        handle,
        requestId,
        inputPtr,
        outputPtr,
        parameterBank,
        parameters: [],
        nodes: [],
        io: null,
        endpoints: [],
        allowIdle,
      },
    });
  }

  function runBlock(frames = 128) {
    const outL = new Float32Array(frames);
    const outR = new Float32Array(frames);
    processor.process([], [[outL, outR]]);
    sandbox.currentFrame += frames;
    return [outL, outR];
  }

  return {
    processor,
    control,
    overloadCalls,
    qualityCalls,
    postedMessages,
    publishGraph,
    runBlock,
  };
}

describe('PC-063a: split automation gestures & network/quality IPC in pluginRuntime', () => {
  const baseDevice = {
    name: 'Split Gesture Synth',
    endpoints: [
      { path: '/cutoff', nodeId: 4, id: 0, min: 0, max: 100, default: 50 },
      { path: '/reso', nodeId: 4, id: 1, min: 0, max: 1, default: 0.25 },
    ],
    initialParameters: [
      { nodeId: 4, id: 0, value: 50 },
      { nodeId: 4, id: 1, value: 0.25 },
    ],
  };

  function makeRuntime(sent) {
    const rt = pluginRuntime(baseDevice, (msg) => sent.push(msg));
    rt.receive({
      nodes: [{ id: 4, type: 'svf' }],
      connections: [],
      controls: [
        { id: 1001, nodeId: 4, parameterId: 0, min: 0, max: 100, normalized: 0.5 },
        { id: 1002, nodeId: 4, parameterId: 1, min: 0, max: 1, normalized: 0.25 },
      ],
      network: { oscEnabled: true, oscPort: 9000, linkPeers: 2 },
      quality: { mode: 'auto', effectiveTier: 0, offline: false },
    });
    return rt;
  }

  it('suppresses per-move begin/end during an open gesture and still auto-brackets standalone sets', async () => {
    const sent = [];
    const rt = makeRuntime(sent);

    // 1. Standalone single-shot set still auto-brackets.
    await rt.request({ operation: 'parameter.set', path: '/cutoff', value: 25 });
    assert.deepEqual(sent, [
      { kind: 'gesture-begin', id: 1001 },
      { kind: 'parameter', id: 1001, value: 0.25 },
      { kind: 'gesture-end', id: 1001 },
    ]);

    // 2. Open gesture via api.beginGesture / parameter.beginGesture emits 1 begin, N parameter, 1 end.
    sent.length = 0;
    assert.equal(rt.beginGesture('/cutoff'), true);
    // Duplicate beginGesture is a no-op.
    assert.equal(rt.beginGesture('/cutoff'), false);
    await rt.request({ operation: 'parameter.beginGesture', path: '/cutoff' });

    await rt.request({ operation: 'parameter.set', path: '/cutoff', value: 30 });
    await rt.request({ operation: 'parameter.set', path: '/cutoff', value: 60 });
    await rt.request({
      operation: 'parameter.batch',
      edits: [{ path: '/cutoff', value: 80 }],
    });
    assert.equal(rt.endGesture('/cutoff'), true);
    // Closing an already-closed gesture is a no-op.
    assert.equal(rt.endGesture('/cutoff'), false);
    await rt.request({ operation: 'parameter.endGesture', path: '/cutoff' });

    assert.deepEqual(sent, [
      { kind: 'gesture-begin', id: 1001 },
      { kind: 'parameter', id: 1001, value: 0.3 },
      { kind: 'parameter', id: 1001, value: 0.6 },
      { kind: 'parameter', id: 1001, value: 0.8 },
      { kind: 'gesture-end', id: 1001 },
    ]);

    // 3. Batch mixing one open gesture (/cutoff) and one standalone (/reso) only brackets /reso.
    sent.length = 0;
    await rt.request({ operation: 'parameter.beginGesture', path: '/cutoff' });
    await rt.request({
      operation: 'parameter.batch',
      edits: [
        { path: '/cutoff', value: 40 },
        { path: '/reso', value: 0.5 },
      ],
    });
    await rt.request({ operation: 'parameter.endGesture', path: '/cutoff' });
    assert.deepEqual(sent, [
      { kind: 'gesture-begin', id: 1001 },
      { kind: 'parameter', id: 1001, value: 0.4 },
      { kind: 'gesture-begin', id: 1002 },
      { kind: 'parameter', id: 1002, value: 0.5 },
      { kind: 'gesture-end', id: 1002 },
      { kind: 'gesture-end', id: 1001 },
    ]);

    rt.dispose();
  });

  it('flushes leaked open gestures on dispose() and beforeunload', async () => {
    const sent = [];
    const rt = makeRuntime(sent);
    rt.beginGesture('/cutoff');
    rt.beginGesture('/reso');
    await rt.request({ operation: 'parameter.set', path: '/cutoff', value: 75 });
    sent.length = 0;

    rt.dispose();
    assert.deepEqual(sent, [
      { kind: 'gesture-end', id: 1001 },
      { kind: 'gesture-end', id: 1002 },
    ]);

    // Second dispose does not re-emit gesture-end.
    sent.length = 0;
    rt.dispose();
    assert.deepEqual(sent, []);

    // Verify beforeunload flush as well.
    const listeners = new Map();
    const prevAdd = globalThis.addEventListener;
    const prevRemove = globalThis.removeEventListener;
    globalThis.addEventListener = (type, fn) => listeners.set(type, fn);
    globalThis.removeEventListener = (type, fn) => {
      if (listeners.get(type) === fn) listeners.delete(type);
    };
    try {
      const unloadSent = [];
      const rt2 = makeRuntime(unloadSent);
      rt2.beginGesture('/cutoff');
      unloadSent.length = 0;
      listeners.get('beforeunload')?.();
      assert.deepEqual(unloadSent, [{ kind: 'gesture-end', id: 1001 }]);
      rt2.dispose();
      assert.equal(listeners.has('beforeunload'), false);
    } finally {
      globalThis.addEventListener = prevAdd;
      globalThis.removeEventListener = prevRemove;
    }
  });

  it('exposes network.configure / network.status and quality.setMode / quality() IPC helpers', async () => {
    const sent = [];
    let rt;
    rt = pluginRuntime(
      {
        name: 'Test Synth',
        endpoints: [{ path: '/cutoff', nodeId: 2, id: 0 }],
        network: { oscEnabled: true, oscPort: 9000, linkPeers: 2 },
        quality: { mode: 'auto', effectiveTier: 0, offline: false },
      },
      (msg) => {
        sent.push(msg);
        if (msg.kind === 'network-configure') {
          queueMicrotask(() =>
            rt.receiveNetworkStatus({
              active: true,
              oscEnabled: Boolean(msg.config.oscEnabled),
              oscPort: msg.config.oscPort ?? 0,
              linkPeers: msg.config.linkEnabled ? 1 : 0,
            }),
          );
        } else if (msg.kind === 'quality-set-mode') {
          queueMicrotask(() =>
            rt.receiveQualityStatus({
              mode: msg.mode,
              effectiveTier: msg.mode,
              offline: false,
              avgCpuLoad: 0.12,
              overloadLevel: 0,
              overloadEvents: 0,
            }),
          );
        }
      },
    );

    assert.deepEqual(rt.network(), { oscEnabled: true, oscPort: 9000, linkPeers: 2 });
    assert.deepEqual(await rt.request({ operation: 'network.status' }), {
      oscEnabled: true,
      oscPort: 9000,
      linkPeers: 2,
    });
    assert.deepEqual(rt.quality(), { mode: 'auto', effectiveTier: 0, offline: false });

    const netAfter = await rt.configureNetwork({
      oscEnabled: true,
      oscPort: 9001,
      linkEnabled: true,
    });
    assert.equal(netAfter.oscPort, 9001);
    assert.equal(netAfter.active, true);
    const qLive = await rt.setQualityMode('live');
    assert.equal(qLive.mode, 'live');
    assert.equal(qLive.avgCpuLoad, 0.12);
    const qEco = await rt.request({ operation: 'quality.setMode', mode: 3 });
    assert.equal(qEco.mode, 'eco');

    assert.deepEqual(sent, [
      { kind: 'network-configure', config: { oscEnabled: true, oscPort: 9001, linkEnabled: true } },
      { kind: 'quality-set-mode', mode: 'live' },
      { kind: 'quality-set-mode', mode: 'eco' },
    ]);

    await assert.rejects(rt.setQualityMode('turbo'));
    rt.dispose();
  });
});

describe('PC-063a: UI gesture forwarding across mountCustomView, createBindings, and mountProjectView', () => {
  it('mountCustomView forwards beginGesture/endGesture, network/configureNetwork, quality/setQualityMode and flushes on dispose', async () => {
    const sent = [];
    const rt = pluginRuntime(
      {
        name: 'Custom Face',
        endpoints: [{ path: '/gain', nodeId: 4, id: 0, min: 0, max: 2, default: 1 }],
        initialParameters: [{ nodeId: 4, id: 0, value: 1 }],
      },
      (msg) => sent.push(msg),
    );
    rt.receive({
      nodes: [{ id: 4, type: 'gain' }],
      connections: [],
      controls: [{ id: 2001, nodeId: 4, parameterId: 0, min: 0, max: 2, normalized: 0.5 }],
      network: { oscPort: 8000 },
      quality: { mode: 'studio', effectiveTier: 0, offline: false },
    });

    const el = { style: {}, replaceChildren() {} };
    const mounted = await mountCustomView(
      el,
      {
        version: 1,
        role: 'instrument',
        source: `export default function view() {
          return {
            mount(el, api) {
              el.api = api;
              return { update() {}, dispose() {} };
            }
          };
        }`,
      },
      rt,
    );

    assert.deepEqual(el.api.network(), { oscPort: 8000 });
    assert.deepEqual(el.api.quality(), { mode: 'studio', effectiveTier: 0, offline: false });

    await el.api.configureNetwork({ oscPort: 8001 });
    await el.api.setQualityMode('eco');
    el.api.beginGesture('/gain');

    // Dispose while /gain gesture is still open -> must flush gesture-end.
    mounted.dispose();
    assert.deepEqual(sent, [
      { kind: 'network-configure', config: { oscPort: 8001 } },
      { kind: 'quality-set-mode', mode: 'eco' },
      { kind: 'gesture-begin', id: 2001 },
      { kind: 'gesture-end', id: 2001 },
    ]);
    rt.dispose();
  });

  it('createBindings wires beginGesture/endGesture for value-controls and no-ops when absent', async () => {
    await withDom(({ doc, findByClass }) => {
      const log = [];
      const player = {
        controls: {
          drive: { id: 'drive', path: '/drive', label: 'Drive', min: 0, max: 100, default: 50 },
          semi: {
            id: 'semi',
            path: '/semi',
            label: 'Semi',
            min: -24,
            max: 24,
            default: 0,
            discrete: true,
          },
        },
        values: { drive: 50, semi: 0 },
        setControl(name, value) {
          this.values[name] = value;
          log.push(['set', name, value]);
          return value;
        },
        beginGesture(path) {
          log.push(['begin', path]);
        },
        endGesture(path) {
          log.push(['end', path]);
        },
      };

      const bindings = createBindings(player);
      const cellEl = doc.createElement('div');
      const readoutEl = doc.createElement('div');
      doc.body.append(cellEl, readoutEl);

      const cell = mountValueCell(cellEl, bindings.control('drive'));
      const readout = mountReadoutField(readoutEl, bindings.control('semi'));

      const box = findByClass(cellEl, 'mf-vc-box');
      box.dispatch('pointerdown', { pointerId: 1, button: 0, pointerType: 'mouse', clientY: 100 });
      box.dispatch('pointermove', { pointerId: 1, clientY: 65 });
      box.dispatch('pointermove', { pointerId: 1, clientY: 40 });
      box.dispatch('pointerup', { pointerId: 1, clientY: 40 });

      const begins = log.filter((e) => e[0] === 'begin');
      const sets = log.filter((e) => e[0] === 'set');
      const ends = log.filter((e) => e[0] === 'end');
      assert.deepEqual(begins, [['begin', '/drive']]);
      assert.ok(sets.length >= 2, 'drag must emit multiple parameter sets');
      assert.deepEqual(ends, [['end', '/drive']]);
      assert.equal(log[0][0], 'begin');
      assert.equal(log.at(-1)[0], 'end');

      // Keyboard gesture on readout field
      log.length = 0;
      const primary = findByClass(readoutEl, 'mf-rf-primary');
      readoutEl.dispatch('keydown', { key: 'ArrowUp' });
      primary.dispatch('keydown', { key: 'ArrowUp' });
      readoutEl.dispatch('keyup', { key: 'ArrowUp' });
      assert.equal(log[0][0], 'begin');
      assert.equal(log[0][1], '/semi');
      assert.equal(log.at(-1)[0], 'end');
      assert.equal(log.at(-1)[1], '/semi');

      cell.destroy();
      readout.destroy();
      bindings.destroy();

      // Player without beginGesture/endGesture works cleanly with zero errors.
      const plainBindings = createBindings({
        controls: { drive: { min: 0, max: 1, default: 0.5 } },
        values: { drive: 0.5 },
        setControl(_n, v) {
          return v;
        },
      });
      const el2 = doc.createElement('div');
      doc.body.append(el2);
      const cell2 = mountValueCell(el2, plainBindings.control('drive'));
      const box2 = findByClass(el2, 'mf-vc-box');
      assert.doesNotThrow(() => {
        box2.dispatch('pointerdown', {
          pointerId: 2,
          button: 0,
          pointerType: 'mouse',
          clientY: 80,
        });
        box2.dispatch('pointermove', { pointerId: 2, clientY: 50 });
        box2.dispatch('pointerup', { pointerId: 2, clientY: 50 });
      });
      cell2.destroy();
      plainBindings.destroy();
    });
  });

  it('mountProjectView emits exactly 1 gesture-begin, N parameters, 1 gesture-end on knob and slider drags', async () => {
    await withDom(async ({ doc, findByClass }) => {
      const sent = [];
      const rt = pluginRuntime(
        {
          name: 'Panel Synth',
          endpoints: [
            { path: '/cutoff', nodeId: 4, id: 0, min: 0, max: 100, default: 50 },
            { path: '/drive', nodeId: 4, id: 1, min: 0, max: 10, default: 2 },
          ],
          initialParameters: [
            { nodeId: 4, id: 0, value: 50 },
            { nodeId: 4, id: 1, value: 2 },
          ],
          presentation: {
            view: [
              {
                id: 'k-cutoff',
                type: 'parameter',
                widget: 'knob',
                label: 'Cutoff',
                path: '/cutoff',
              },
              { id: 's-drive', type: 'parameter', label: 'Drive', path: '/drive' },
            ],
          },
        },
        (msg) => sent.push(msg),
      );
      rt.receive({
        nodes: [{ id: 4, type: 'svf' }],
        connections: [],
        controls: [
          { id: 3001, nodeId: 4, parameterId: 0, min: 0, max: 100, normalized: 0.5 },
          { id: 3002, nodeId: 4, parameterId: 1, min: 0, max: 10, normalized: 0.2 },
        ],
      });

      const root = doc.createElement('div');
      doc.body.append(root);
      const panel = mountProjectView(root, rt, { undo: false });

      // 1. Knob drag -> 1 begin, N parameter, 1 end.
      const knobEl = findByClass(root, 'manifold-knob');
      assert.ok(knobEl, 'knob must mount');
      knobEl.dispatch('pointerdown', {
        pointerId: 1,
        button: 0,
        pointerType: 'mouse',
        clientY: 100,
      });
      knobEl.dispatch('pointermove', { pointerId: 1, clientY: 80 });
      await new Promise((r) => setTimeout(r, 5));
      knobEl.dispatch('pointermove', { pointerId: 1, clientY: 55 });
      await new Promise((r) => setTimeout(r, 5));
      knobEl.dispatch('pointerup', { pointerId: 1, clientY: 55 });
      await new Promise((r) => setTimeout(r, 5));

      const knobBegins = sent.filter((m) => m.kind === 'gesture-begin' && m.id === 3001);
      const knobParams = sent.filter((m) => m.kind === 'parameter' && m.id === 3001);
      const knobEnds = sent.filter((m) => m.kind === 'gesture-end' && m.id === 3001);
      assert.equal(knobBegins.length, 1);
      assert.ok(
        knobParams.length >= 2,
        `expected >= 2 parameter updates, got ${knobParams.length}`,
      );
      assert.equal(knobEnds.length, 1);
      assert.equal(sent[0].kind, 'gesture-begin');
      assert.equal(sent.at(-1).kind, 'gesture-end');

      // 2. Compact slider drag -> 1 begin, N parameter, 1 end.
      sent.length = 0;
      const sliderEl = findByClass(root, 'manifold-slider');
      assert.ok(sliderEl, 'compact slider must mount');
      sliderEl.dispatch('pointerdown', {
        pointerId: 2,
        button: 0,
        pointerType: 'mouse',
        clientX: 140,
      });
      await new Promise((r) => setTimeout(r, 5));
      sliderEl.dispatch('pointermove', { pointerId: 2, clientX: 200 });
      await new Promise((r) => setTimeout(r, 5));
      sliderEl.dispatch('pointerup', { pointerId: 2, clientX: 200 });
      await new Promise((r) => setTimeout(r, 5));

      assert.equal(sent.filter((m) => m.kind === 'gesture-begin' && m.id === 3002).length, 1);
      assert.ok(sent.filter((m) => m.kind === 'parameter' && m.id === 3002).length >= 1);
      assert.equal(sent.filter((m) => m.kind === 'gesture-end' && m.id === 3002).length, 1);
      assert.equal(sent[0].kind, 'gesture-begin');
      assert.equal(sent.at(-1).kind, 'gesture-end');

      panel.destroy();
      rt.dispose();
    });
  });
});

describe('PC-064: Browser QualityMode wiring across processor, PreparedGraphRuntime, and BrowserDeviceHost', () => {
  it('pins Studio/Live/Eco tiers, keeps Auto hysteresis working, and persists across publishPending()', async () => {
    let clockMs = 0;
    let blockDurationMs = 0.25;
    const harness = createProcessorHarness({
      sampleRate: 48000,
      clockNowMs: () => clockMs,
      onProcess: () => {
        clockMs += blockDurationMs;
      },
      includeQualityExport: true,
      includeOverloadExport: true,
      controlWords: 36,
    });
    harness.publishGraph(5, 1, { allowIdle: true });
    assert.deepEqual(harness.qualityCalls, [{ handle: 5, mode: 0 }]);

    const rt = new PreparedGraphRuntime({ sampleRate: 48000, audioWorklet: {} });
    rt.control = harness.control;
    rt.node = {
      port: {
        postMessage(msg) {
          harness.processor.port.onmessage({ data: msg });
          const last = harness.postedMessages.at(-1);
          if (last && last.requestId === msg.requestId) rt.receive(last);
        },
      },
    };

    // Initial report is Auto / tier 0 / online.
    let report = rt.getQualityReport();
    assert.equal(report.mode, 'auto');
    assert.equal(report.effectiveTier, 0);
    assert.equal(report.offline, false);
    assert.equal(report.overloadLevel, 0);
    assert.equal(report.overloadEvents, 0);

    // Pin Studio (1) -> effectiveTier stays 0 even under sustained 105% CPU load!
    report = await rt.setQualityMode('studio');
    assert.equal(report.mode, 'studio');
    assert.equal(report.effectiveTier, 0);
    assert.deepEqual(harness.qualityCalls.at(-1), { handle: 5, mode: 1 });
    assert.deepEqual(harness.overloadCalls.at(-1), { handle: 5, tier: 0 });

    blockDurationMs = 2.8; // > 100% of 2.667ms budget
    for (let i = 0; i < 45; i++) harness.runBlock(128);
    report = rt.getQualityReport();
    assert.equal(report.mode, 'studio');
    assert.equal(report.effectiveTier, 0, 'Studio mode must keep tier pinned at 0 under high CPU');
    assert.ok(report.avgCpuLoad > 0.9, 'avgCpuLoad telemetry must still update in Studio mode');

    // Pin Live (2) -> effectiveTier 1.
    report = await rt.setQualityMode(2);
    assert.equal(report.mode, 'live');
    assert.equal(report.effectiveTier, 1);
    assert.deepEqual(harness.qualityCalls.at(-1), { handle: 5, mode: 2 });
    assert.deepEqual(harness.overloadCalls.at(-1), { handle: 5, tier: 1 });

    // Pin Eco (3) -> effectiveTier 2, and persists across publishPending() graph swap!
    report = await rt.setQualityMode('eco');
    assert.equal(report.mode, 'eco');
    assert.equal(report.effectiveTier, 2);
    assert.deepEqual(harness.qualityCalls.at(-1), { handle: 5, mode: 3 });
    assert.deepEqual(harness.overloadCalls.at(-1), { handle: 5, tier: 2 });

    harness.publishGraph(6, 2, { allowIdle: true });
    assert.deepEqual(harness.qualityCalls.at(-1), { handle: 6, mode: 3 });
    assert.deepEqual(harness.overloadCalls.at(-1), { handle: 6, tier: 2 });
    assert.equal(rt.getQualityReport().mode, 'eco');
    assert.equal(rt.getQualityReport().effectiveTier, 2);

    // Return to Auto (0) -> PC-061 hysteresis resumes and escalates 0 -> 1 -> 2 under sustained >98% load.
    report = await rt.setQualityMode('auto');
    assert.equal(report.mode, 'auto');
    assert.equal(report.effectiveTier, 0);
    assert.deepEqual(harness.qualityCalls.at(-1), { handle: 6, mode: 0 });

    blockDurationMs = 2.8;
    for (let i = 0; i < 60; i++) harness.runBlock(128);
    report = rt.getQualityReport();
    assert.equal(report.mode, 'auto');
    assert.equal(report.effectiveTier, 2);
    assert.equal(report.overloadLevel, 2);
    assert.ok(report.overloadEvents >= 2);
    // Backwards-compatible with readCpuTelemetry()
    const cpu = rt.readCpuTelemetry();
    assert.equal(cpu.overloadLevel, report.overloadLevel);
    assert.equal(cpu.overloadEvents, report.overloadEvents);
    assert.equal(cpu.avgCpuLoad, report.avgCpuLoad);

    // Invalid quality modes are rejected cleanly.
    await assert.rejects(rt.setQualityMode('ultra'));
    await assert.rejects(rt.setQualityMode(99));
  });

  it('guards missing manifold_prepared_set_quality_mode export and supports BrowserDeviceHost round-trip', async () => {
    const legacy = createProcessorHarness({
      includeQualityExport: false,
      includeOverloadExport: true,
      controlWords: 36,
    });
    legacy.publishGraph(1, 1, { allowIdle: true });
    legacy.processor.port.onmessage({
      data: { type: 'set-quality-mode', mode: 'live', requestId: 7 },
    });
    assert.equal(Atomics.load(legacy.control, 32), 2);
    assert.equal(Atomics.load(legacy.control, 33), 1);
    assert.deepEqual(legacy.overloadCalls.at(-1), { handle: 1, tier: 1 });

    // BrowserDeviceHost round-trip in worklet mode (with mocked AudioWorkletNode).
    const fx = createEffect({ id: 'q-fx', name: 'Quality FX' });
    const amp = fx.add('amp', gain);
    fx.chain(fx.inputs.audio, amp, fx.outputs.audio);
    fx.control('level', amp.parameters.level);

    const prevNode = globalThis.AudioWorkletNode;
    const prevFetch = globalThis.fetch;
    globalThis.AudioWorkletNode = class FakeWorkletNode {
      constructor() {
        this.port = {
          onmessage: null,
          close() {},
          postMessage: (msg) => {
            if (msg.type === 'init') {
              queueMicrotask(() => this.port.onmessage?.({ data: { type: 'ready' } }));
            }
          },
          close() {},
        };
      }
      connect() {}
      disconnect() {}
    };
    globalThis.fetch = async () => ({
      ok: true,
      arrayBuffer: async () => new ArrayBuffer(8),
    });

    try {
      const ctx = {
        sampleRate: 48000,
        currentTime: 0,
        destination: {},
        audioWorklet: { addModule: async () => {} },
        createConstantSource: () => ({
          offset: { value: 0 },
          connect() {},
          disconnect() {},
          start() {},
          stop() {},
        }),
        createGain: () => ({
          connect() {},
          disconnect() {},
        }),
      };
      const host = new BrowserDeviceHost(ctx, { execution: 'worklet' });
      await host.prepare(fx);

      assert.deepEqual(host.getQualityReport(), {
        mode: 'auto',
        effectiveTier: 0,
        offline: false,
        overloadLevel: 0,
        overloadEvents: 0,
        avgCpuLoad: 0,
      });

      for (const [input, expectedMode, expectedTier] of [
        ['studio', 'studio', 0],
        ['live', 'live', 1],
        ['eco', 'eco', 2],
        [0, 'auto', 0],
        [1, 'studio', 0],
        [2, 'live', 1],
        [3, 'eco', 2],
      ]) {
        const rep = await host.setQualityMode(input);
        assert.equal(rep.mode, expectedMode);
        assert.equal(rep.effectiveTier, expectedTier);
        assert.equal(rep.offline, false);
        assert.deepEqual(host.getQualityReport(), rep);
      }

      await assert.rejects(host.setQualityMode('invalid'));
      await host.close();
    } finally {
      globalThis.AudioWorkletNode = prevNode;
      globalThis.fetch = prevFetch;
    }
  });

  it('PC-064b: startInstrument and startEffect forward setQualityMode, getQualityReport, and resetCpuTelemetry', async () => {
    const prevNode = globalThis.AudioWorkletNode;
    const prevFetch = globalThis.fetch;
    const sent = [];

    globalThis.AudioWorkletNode = class FakeWorkletNode {
      constructor() {
        this.port = {
          onmessage: null,
          close() {},
          postMessage: (msg) => {
            sent.push(msg);
            if (msg?.type === 'init') {
              queueMicrotask(() => this.port.onmessage?.({ data: { type: 'ready' } }));
            } else if (msg?.type === 'set-quality-mode') {
              queueMicrotask(() =>
                this.port.onmessage?.({
                  data: {
                    type: 'quality-mode',
                    id: msg.id,
                    mode: msg.mode,
                    effectiveTier: msg.mode === 3 ? 2 : msg.mode === 2 ? 1 : 0,
                  },
                }),
              );
            } else if (msg?.id != null) {
              queueMicrotask(() =>
                this.port.onmessage?.({ data: { type: 'ok', id: msg.id, result: {} } }),
              );
            }
          },
        };
      }
      connect() {}
      disconnect() {}
    };
    globalThis.fetch = async () => ({
      ok: true,
      arrayBuffer: async () => new ArrayBuffer(8),
    });

    const makeCtx = () => {
      const ctx = {
        state: 'running',
        sampleRate: 48000,
        currentTime: 0,
        destination: {},
        resume: async () => {},
        close: async () => {},
        audioWorklet: { addModule: async () => {} },
        createConstantSource: () => ({
          offset: { value: 0 },
          connect() {},
          disconnect() {},
          start() {},
          stop() {},
        }),
        createGain: () => ({
          connect() {},
          disconnect() {},
        }),
      };
      ctx.destination = { context: ctx };
      return ctx;
    };

    try {
      const synth = createInstrument({ id: 'pc064b-synth', name: 'PC064b Synth' });
      const osc = synth.add('osc', sineOscillator, { frequency: 220, level: 0.2 });
      synth.chain(osc, synth.outputs.audio);

      const instPlayer = await startInstrument(synth, {
        context: makeCtx(),
        execution: 'worklet',
      });
      assert.equal(typeof instPlayer.setQualityMode, 'function');
      assert.equal(typeof instPlayer.getQualityReport, 'function');
      assert.equal(typeof instPlayer.resetCpuTelemetry, 'function');
      const instEco = await instPlayer.setQualityMode('eco');
      assert.equal(instEco.mode, 'eco');
      assert.equal(instEco.effectiveTier, 2);
      assert.equal(instPlayer.getQualityReport().effectiveTier, 2);
      instPlayer.resetCpuTelemetry();
      await instPlayer.close();

      const fx = createEffect({ id: 'pc064b-fx', name: 'PC064b FX' });
      const g = fx.add('gain', gain, { level: 1 });
      fx.chain(fx.inputs.audio, g, fx.outputs.audio);
      const fxCtx = makeCtx();
      const inputNode = { context: fxCtx, connect() {}, disconnect() {} };

      const fxPlayer = await startEffect(fx, {
        context: fxCtx,
        input: inputNode,
        execution: 'worklet',
      });
      assert.equal(typeof fxPlayer.setQualityMode, 'function');
      assert.equal(typeof fxPlayer.getQualityReport, 'function');
      assert.equal(typeof fxPlayer.resetCpuTelemetry, 'function');
      const fxEco = await fxPlayer.setQualityMode('eco');
      assert.equal(fxEco.mode, 'eco');
      assert.equal(fxEco.effectiveTier, 2);
      assert.equal(fxPlayer.getQualityReport().effectiveTier, 2);
      fxPlayer.resetCpuTelemetry();
      await fxPlayer.close();
    } finally {
      globalThis.AudioWorkletNode = prevNode;
      globalThis.fetch = prevFetch;
    }
  });
});
