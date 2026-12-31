import test from 'node:test';
import assert from 'node:assert/strict';
import {
  applyTheme,
  detectGpuCapabilities,
  getGpuMode,
  mountShaderSurface,
  onGpuModeChange,
  setGpuMode,
  SHADER_PRESETS,
} from '../../packages/manifold/ui/index.js';

function createMockGl(options = {}) {
  const { failFragmentContaining = null } = options;
  let nextId = 1;
  const shaderSourceMap = new Map();
  const uniforms = new Map();
  const calls = {
    drawArrays: 0,
    deleteProgram: 0,
    deleteTexture: 0,
    loseContext: 0,
    texSubImage2D: 0,
  };
  return {
    VERTEX_SHADER: 0x8b31,
    FRAGMENT_SHADER: 0x8b30,
    COMPILE_STATUS: 0x8b81,
    LINK_STATUS: 0x8b82,
    TEXTURE_2D: 0x0de1,
    TEXTURE0: 0x84c0,
    TEXTURE_MIN_FILTER: 0x2801,
    TEXTURE_MAG_FILTER: 0x2800,
    TEXTURE_WRAP_S: 0x2802,
    TEXTURE_WRAP_T: 0x2803,
    LINEAR: 0x2601,
    CLAMP_TO_EDGE: 0x812f,
    RGBA: 0x1908,
    UNSIGNED_BYTE: 0x1401,
    TRIANGLES: 0x0004,
    calls,
    uniforms,
    createShader(type) {
      return { id: nextId++, type, ok: true };
    },
    shaderSource(shader, src) {
      shaderSourceMap.set(shader, src);
    },
    compileShader(shader) {
      const src = shaderSourceMap.get(shader) ?? '';
      if (failFragmentContaining && src.includes(failFragmentContaining)) {
        shader.ok = false;
      }
    },
    getShaderParameter(shader) {
      return Boolean(shader.ok);
    },
    getShaderInfoLog(shader) {
      return shader.ok ? '' : 'Mock GLSL compile error';
    },
    deleteShader() {},
    createProgram() {
      return { id: nextId++ };
    },
    attachShader() {},
    linkProgram() {},
    getProgramParameter() {
      return true;
    },
    getProgramInfoLog() {
      return '';
    },
    deleteProgram() {
      calls.deleteProgram++;
    },
    createTexture() {
      return { id: nextId++ };
    },
    bindTexture() {},
    texParameteri() {},
    texImage2D() {},
    texSubImage2D() {
      calls.texSubImage2D++;
    },
    deleteTexture() {
      calls.deleteTexture++;
    },
    activeTexture() {},
    viewport() {},
    useProgram() {},
    getUniformLocation(_prog, name) {
      return name;
    },
    uniform1i(loc, v) {
      uniforms.set(loc, v);
    },
    uniform1f(loc, v) {
      uniforms.set(loc, v);
    },
    uniform2f(loc, x, y) {
      uniforms.set(loc, [x, y]);
    },
    uniform3f(loc, x, y, z) {
      uniforms.set(loc, [x, y, z]);
    },
    uniform4f(loc, x, y, z, w) {
      uniforms.set(loc, [x, y, z, w]);
    },
    drawArrays() {
      calls.drawArrays++;
    },
    getExtension(name) {
      if (name === 'WEBGL_lose_context') {
        return {
          loseContext() {
            calls.loseContext++;
          },
        };
      }
      return null;
    },
  };
}

function createMock2dCtx() {
  const ops = [];
  return {
    ops,
    fillStyle: '',
    strokeStyle: '',
    lineWidth: 1,
    save() {
      ops.push('save');
    },
    restore() {
      ops.push('restore');
    },
    fillRect() {
      ops.push('fillRect');
    },
    beginPath() {
      ops.push('beginPath');
    },
    moveTo() {},
    lineTo() {},
    stroke() {
      ops.push('stroke');
    },
  };
}

function createMockDom({ webgl2 = true, webgpu = false, failFragmentContaining = null } = {}) {
  const createdCanvases = [];
  const docEl = {
    dataset: {},
    style: { setProperty() {} },
    attributes: new Map(),
    setAttribute(k, v) {
      this.attributes.set(k, v);
    },
    getAttribute(k) {
      return this.attributes.get(k) ?? null;
    },
  };
  const rafQueue = [];
  const win = {
    devicePixelRatio: 2,
    requestAnimationFrame(cb) {
      const id = rafQueue.length + 1;
      rafQueue.push({ id, cb, cancelled: false });
      return id;
    },
    cancelAnimationFrame(id) {
      const entry = rafQueue.find((e) => e.id === id);
      if (entry) entry.cancelled = true;
    },
  };
  const doc = {
    documentElement: docEl,
    defaultView: win,
    hidden: false,
    listeners: new Map(),
    addEventListener(type, fn) {
      if (!this.listeners.has(type)) this.listeners.set(type, new Set());
      this.listeners.get(type).add(fn);
    },
    removeEventListener(type, fn) {
      this.listeners.get(type)?.delete(fn);
    },
    createElement(tag) {
      if (tag !== 'canvas') return { tag, style: {} };
      let boundType = null;
      const gl = webgl2 ? createMockGl({ failFragmentContaining }) : null;
      const ctx2d = createMock2dCtx();
      const canvas = {
        tag: 'canvas',
        width: 0,
        height: 0,
        style: {},
        gl,
        ctx2d,
        listeners: new Map(),
        addEventListener(type, fn) {
          if (!this.listeners.has(type)) this.listeners.set(type, new Set());
          this.listeners.get(type).add(fn);
        },
        removeEventListener(type, fn) {
          this.listeners.get(type)?.delete(fn);
        },
        dispatchEvent(type, ev = { preventDefault() {} }) {
          for (const fn of [...(this.listeners.get(type) ?? [])]) fn(ev);
        },
        remove() {
          this.removed = true;
        },
        getContext(kind) {
          if (boundType && boundType !== kind) {
            throw new Error(`Canvas already bound to ${boundType}, cannot rebind ${kind}`);
          }
          if (kind === 'webgpu') {
            if (!webgpu) return null;
            boundType = 'webgpu';
            return { configure() {} };
          }
          if (kind === 'webgl2') {
            if (!webgl2) return null;
            boundType = 'webgl2';
            return gl;
          }
          if (kind === '2d') {
            boundType = '2d';
            return ctx2d;
          }
          return null;
        },
      };
      createdCanvases.push(canvas);
      return canvas;
    },
  };
  const container = {
    ownerDocument: doc,
    parentElement: null,
    classList: {
      set: new Set(),
      add(...names) {
        for (const n of names) this.set.add(n);
      },
    },
    attributes: new Map(),
    setAttribute(k, v) {
      this.attributes.set(k, v);
    },
    getAttribute(k) {
      return this.attributes.get(k) ?? null;
    },
    children: [],
    replaceChildren(...nodes) {
      this.children = nodes;
    },
    getBoundingClientRect() {
      return { width: 320, height: 140 };
    },
  };
  return { doc, win, container, createdCanvases, rafQueue };
}

function withMockGlobals(mock, fn) {
  const prevDoc = globalThis.document;
  const prevWin = globalThis.window;
  const prevGl2 = globalThis.WebGL2RenderingContext;
  const prevNav = Object.getOwnPropertyDescriptor(globalThis, 'navigator');
  globalThis.document = mock.doc;
  globalThis.window = mock.win;
  globalThis.WebGL2RenderingContext = mock.webgl2 !== false ? function WebGL2() {} : undefined;
  if (mock.navigatorGpu !== undefined) {
    Object.defineProperty(globalThis, 'navigator', {
      configurable: true,
      value: { gpu: mock.navigatorGpu },
    });
  }
  const restore = () => {
    setGpuMode('auto');
    globalThis.document = prevDoc;
    globalThis.window = prevWin;
    globalThis.WebGL2RenderingContext = prevGl2;
    if (prevNav) Object.defineProperty(globalThis, 'navigator', prevNav);
  };
  try {
    const out = fn();
    if (out && typeof out.then === 'function') {
      return out.finally(restore);
    }
    restore();
    return out;
  } catch (err) {
    restore();
    throw err;
  }
}

test('GPU toggle switches mounted shader surfaces live between webgl2 and 2d without reload', () => {
  const mock = createMockDom({ webgl2: true });
  withMockGlobals(mock, () => {
    const modeEvents = [];
    const offMode = onGpuModeChange((m) => modeEvents.push(m));
    const backendChanges = [];

    const surf = mountShaderSurface(mock.container, {
      fragment: SHADER_PRESETS.phosphorScope,
      audio: () => ({ waveform: new Float32Array([0, 0.5, -0.5, 0]), rms: 0.42, peak: 0.8 }),
      onBackendChange: (b) => backendChanges.push(b),
      autoStart: false,
    });

    assert.equal(getGpuMode(), 'auto');
    assert.equal(surf.getBackend(), 'webgl2');
    assert.equal(mock.container.getAttribute('data-mf-gpu-backend'), 'webgl2');
    const firstGl = mock.createdCanvases[0].gl;
    assert.ok(firstGl.calls.drawArrays >= 1, 'initial WebGL2 draw executes');
    assert.ok(firstGl.calls.texSubImage2D >= 1, 'AudioTap texture uploads');
    assert.equal(firstGl.uniforms.get('uAudioRms'), 0.42);
    assert.deepEqual(firstGl.uniforms.get('uResolution'), [640, 280]);

    // Flip plugin-wide GPU mode OFF -> immediate live switch to 2D fallback
    assert.equal(setGpuMode('off'), 'off');
    assert.deepEqual(modeEvents, ['off']);
    assert.equal(surf.getBackend(), '2d');
    assert.equal(mock.container.getAttribute('data-mf-gpu-backend'), '2d');
    assert.equal(firstGl.calls.deleteProgram, 1, 'WebGL2 program cleaned up on toggle off');
    assert.equal(firstGl.calls.loseContext, 1, 'WebGL2 context released cleanly');
    assert.ok(mock.createdCanvases[1].ctx2d.ops.includes('stroke'), '2D fallback rendered');

    // Flip back ON -> WebGL2 restores live
    assert.equal(setGpuMode('on'), 'on');
    assert.equal(surf.getBackend(), 'webgl2');
    assert.deepEqual(backendChanges, ['webgl2', '2d', 'webgl2']);

    // Local per-surface override ignores global changes until cleared with null
    assert.equal(surf.setGpuMode('off'), '2d');
    setGpuMode('on');
    assert.equal(surf.getBackend(), '2d');
    assert.equal(surf.setGpuMode(null), 'webgl2');

    offMode();
    surf.destroy();
  });
});

test('mountShaderSurface preserves last working GLSL program on hot-reload compile error', () => {
  const mock = createMockDom({ webgl2: true, failFragmentContaining: 'SYNTAX_BOOM' });
  withMockGlobals(mock, () => {
    const errors = [];
    const surf = mountShaderSurface(mock.container, {
      fragment: SHADER_PRESETS.spectralGlow,
      onError: (e) => errors.push(e),
      autoStart: false,
    });

    const beforeCtx = surf.getContext();
    assert.equal(beforeCtx.backend, 'webgl2');
    assert.ok(beforeCtx.program);

    const ok = surf.setFragment('#version 300 es\nSYNTAX_BOOM');
    assert.equal(ok, false);
    assert.equal(errors.length, 1);
    assert.equal(
      surf.getContext().program,
      beforeCtx.program,
      'previous compiled WebGLProgram must remain active after bad hot-reload',
    );

    const recovered = surf.setFragment(SHADER_PRESETS.phosphorScope);
    assert.equal(recovered, true);
    assert.notEqual(surf.getContext().program, beforeCtx.program);
    surf.destroy();
  });
});

test('mountShaderSurface updates theme uniforms live on applyTheme and passes custom uniforms', () => {
  const mock = createMockDom({ webgl2: true });
  withMockGlobals(mock, () => {
    let customDrive = 0.25;
    const surf = mountShaderSurface(mock.container, {
      fragment: SHADER_PRESETS.phosphorScope,
      uniforms: () => ({ uDrive: customDrive }),
      autoStart: false,
    });

    const gl = mock.createdCanvases[0].gl;
    assert.equal(gl.uniforms.get('uDrive'), 0.25);
    const slateAccent = [...gl.uniforms.get('uThemeAccent')];

    applyTheme(mock.container, 'phosphor');
    const phosphorAccent = [...gl.uniforms.get('uThemeAccent')];
    assert.notDeepEqual(phosphorAccent, slateAccent, 'theme accent uniform updates on applyTheme');

    customDrive = 0.9;
    surf.renderNow();
    assert.equal(gl.uniforms.get('uDrive'), 0.9);
    surf.destroy();
  });
});

test('WebGPU adapter unavailability falls back onto a fresh canvas without rebinding error', async () => {
  const mock = createMockDom({ webgl2: true, webgpu: true });
  mock.navigatorGpu = {
    async requestAdapter() {
      return null;
    },
  };
  await withMockGlobals(mock, async () => {
    const caps = detectGpuCapabilities();
    assert.equal(caps.webgpu, true);
    const errors = [];
    const surf = mountShaderSurface(mock.container, {
      wgsl: '@fragment fn main() -> @location(0) vec4<f32> { return vec4<f32>(1.0); }',
      onError: (e) => errors.push(e),
      autoStart: false,
    });
    assert.equal(surf.getBackend(), 'webgpu');
    // Wait for async adapter promise to resolve to null and trigger fallback.
    await new Promise((r) => setTimeout(r, 10));
    assert.equal(errors.length, 0, 'clean fallback without canvas rebind exception');
    assert.equal(surf.getBackend(), 'webgl2');
    assert.equal(
      mock.createdCanvases.length,
      2,
      'fallback must create a fresh canvas instead of rebinding webgpu canvas',
    );
    surf.destroy();
  });
});

test('retired canvas delayed webglcontextlost never freezes replacement 2D canvas', () => {
  const mock = createMockDom({ webgl2: true });
  withMockGlobals(mock, () => {
    const surf = mountShaderSurface(mock.container, {
      fragment: SHADER_PRESETS.phosphorScope,
      autoStart: false,
    });
    const firstCanvas = mock.createdCanvases[0];
    assert.equal(surf.getBackend(), 'webgl2');

    // Toggle GPU off -> switches to Canvas2D on canvas #2.
    setGpuMode('off');
    assert.equal(surf.getBackend(), '2d');
    const secondCanvas = mock.createdCanvases[1];
    const opsBefore = secondCanvas.ctx2d.ops.length;

    // Simulate a delayed webglcontextlost arriving on the retired first canvas.
    firstCanvas.dispatchEvent('webglcontextlost');
    surf.renderNow();
    assert.ok(
      secondCanvas.ctx2d.ops.length > opsBefore,
      'delayed loss on retired canvas must not freeze replacement 2D surface',
    );
    surf.destroy();
  });
});

test('initial GLSL compile failure falls back cleanly to Canvas2D on a fresh canvas', () => {
  const mock = createMockDom({ webgl2: true, failFragmentContaining: 'BAD_INIT' });
  withMockGlobals(mock, () => {
    const errors = [];
    const surf = mountShaderSurface(mock.container, {
      fragment: '#version 300 es\nBAD_INIT',
      onError: (e) => errors.push(e),
      autoStart: false,
    });
    assert.equal(errors.length, 1);
    assert.equal(surf.getBackend(), '2d');
    assert.equal(mock.createdCanvases.length, 2, 'fallback uses fresh canvas after failed WebGL2');
    assert.ok(mock.createdCanvases[1].ctx2d.ops.includes('stroke'));
    surf.destroy();
  });
});

test('WebGPU compiles WGSL, submits render pass, preserves pipeline on bad setWgsl, and recovers from device loss', async () => {
  const mock = createMockDom({ webgl2: true, webgpu: true });
  let drawCalls = 0;
  let submits = 0;
  let destroyed = false;
  let unconfigured = false;
  let triggerLost;
  const lostPromise = new Promise((r) => {
    triggerLost = r;
  });
  const mockDevice = {
    lost: lostPromise,
    queue: {
      writeBuffer() {},
      submit() {
        submits++;
      },
    },
    createShaderModule({ code }) {
      if (code.includes('BROKEN_WGSL')) throw new Error('WGSL parse error');
      return { code };
    },
    createRenderPipeline({ vertex, fragment }) {
      return {
        vertex,
        fragment,
        getBindGroupLayout() {
          return {};
        },
      };
    },
    createBuffer() {
      return { destroy() {} };
    },
    createBindGroup() {
      return {};
    },
    createCommandEncoder() {
      return {
        beginRenderPass() {
          return {
            setPipeline() {},
            setBindGroup() {},
            draw() {
              drawCalls++;
            },
            end() {},
          };
        },
        finish() {
          return {};
        },
      };
    },
    destroy() {
      destroyed = true;
    },
  };
  mock.navigatorGpu = {
    getPreferredCanvasFormat: () => 'bgra8unorm',
    async requestAdapter() {
      return {
        async requestDevice() {
          return mockDevice;
        },
      };
    },
  };
  // Patch mock webgpu context to provide getCurrentTexture + unconfigure.
  const origCreate = mock.doc.createElement.bind(mock.doc);
  mock.doc.createElement = (tag) => {
    const c = origCreate(tag);
    if (tag === 'canvas') {
      const origGet = c.getContext.bind(c);
      c.getContext = (kind) => {
        if (kind === 'webgpu') {
          const ctx = origGet(kind);
          if (!ctx) return null;
          ctx.getCurrentTexture = () => ({ createView: () => ({}) });
          ctx.unconfigure = () => {
            unconfigured = true;
          };
          return ctx;
        }
        return origGet(kind);
      };
    }
    return c;
  };

  await withMockGlobals(mock, async () => {
    const errors = [];
    const surf = mountShaderSurface(mock.container, {
      wgsl: '@fragment fn main(@location(0) uv: vec2<f32>) -> @location(0) vec4<f32> { return vec4<f32>(uv, 0.0, 1.0); }',
      onError: (e) => errors.push(e),
      autoStart: false,
    });
    await new Promise((r) => setTimeout(r, 15));
    assert.equal(surf.getBackend(), 'webgpu');
    assert.ok(drawCalls >= 1 && submits >= 1, 'WebGPU pipeline executes real render pass');

    // Invalid WGSL hot-reload keeps previous working pipeline alive.
    const drawsBefore = drawCalls;
    assert.equal(surf.setWgsl('BROKEN_WGSL'), false);
    assert.equal(errors.length, 1);
    surf.renderNow();
    assert.equal(drawCalls, drawsBefore + 1, 'previous WebGPU pipeline remains active');

    // Unexpected GPUDevice.lost falls back cleanly to WebGL2 and cleans up.
    triggerLost({ reason: 'unknown', message: 'GPU reset' });
    await new Promise((r) => setTimeout(r, 15));
    assert.equal(unconfigured, true);
    assert.equal(destroyed, true);
    assert.equal(surf.getBackend(), 'webgl2');
    surf.destroy();
  });
});

test('mountShaderSurface with explicit gpu:"auto" follows plugin-wide setGpuMode toggles', async () => {
  const mock = createMockDom({ webgl2: true, webgpu: false });
  await withMockGlobals(mock, async () => {
    const surf = mountShaderSurface(mock.container, {
      gpu: 'auto',
      autoStart: false,
    });
    assert.equal(surf.getBackend(), 'webgl2');
    setGpuMode('off');
    assert.equal(surf.getBackend(), '2d');
    setGpuMode('on');
    assert.equal(surf.getBackend(), 'webgl2');
    // Setting surface back to 'auto' after a local 'off' override re-subscribes to global mode.
    surf.setGpuMode('off');
    assert.equal(surf.getBackend(), '2d');
    surf.setGpuMode('auto');
    assert.equal(surf.getBackend(), 'webgl2');
    setGpuMode('off');
    assert.equal(surf.getBackend(), '2d');
    surf.destroy();
  });
});
