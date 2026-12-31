// @ts-self-types="./shader-surface.d.ts"
// First-class GPU visualization surface primitive (`mountShaderSurface`) plus
// plugin-wide GPU acceleration toggle (`getGpuMode` / `setGpuMode`).
//
// Architectural split:
// - Standard controls (knobs, sliders, dropdowns, toggles) remain pure DOM+SVG
//   for crisp scaling, zero VRAM bloat, and 100% OS screen-reader accessibility.
// - High-FPS audio visualizers (3D wavetables, phosphor scopes, spectral fields,
//   Voronoi shaders) opt into GPU acceleration with one toggle (`auto`|`on`|`off`),
//   automatic WebGPU -> WebGL2 -> Canvas2D fallback, built-in AudioTap/theme
//   uniforms, maxFps throttling, visibility auto-pause, context-loss recovery,
//   and a clean escape hatch (`onFrame` + `getContext`) to raw WebGPU/WebGL2.

import { finishMount, onThemeChange, resolveTheme } from './theme.js';

const VALID_GPU_MODES = new Set(['auto', 'on', 'off']);
const gpuModeListeners = new Set();
let globalGpuMode = 'auto';

function normalizeGpuMode(mode) {
  const s = String(mode ?? 'auto')
    .trim()
    .toLowerCase();
  return VALID_GPU_MODES.has(s) ? s : 'auto';
}

/** Read the current plugin-wide GPU UI acceleration mode (`'auto' | 'on' | 'off'`). */
export function getGpuMode() {
  const docMode = globalThis.document?.documentElement?.dataset?.mfGpu;
  if (docMode && VALID_GPU_MODES.has(docMode)) {
    return docMode;
  }
  return globalGpuMode;
}

/**
 * Set the plugin-wide GPU UI acceleration mode (`'auto' | 'on' | 'off'`).
 * All mounted `mountShaderSurface` instances react live without reloading.
 */
export function setGpuMode(mode) {
  const next = normalizeGpuMode(mode);
  const prev = getGpuMode();
  globalGpuMode = next;
  if (globalThis.document?.documentElement?.dataset) {
    globalThis.document.documentElement.dataset.mfGpu = next;
  }
  if (next !== prev) {
    for (const listener of [...gpuModeListeners]) {
      try {
        listener(next);
      } catch {}
    }
  }
  return next;
}

/** Subscribe to plugin-wide GPU mode changes (`'auto' | 'on' | 'off'`). */
export function onGpuModeChange(listener) {
  if (typeof listener !== 'function') return () => {};
  gpuModeListeners.add(listener);
  return () => gpuModeListeners.delete(listener);
}

/** Probe available browser/WebView GPU rendering capabilities without allocating a persistent context. */
export function detectGpuCapabilities() {
  const webgpu = Boolean(
    typeof globalThis.navigator !== 'undefined' &&
      globalThis.navigator?.gpu &&
      typeof globalThis.navigator.gpu.requestAdapter === 'function',
  );
  let webgl2 = false;
  if (typeof globalThis.WebGL2RenderingContext !== 'undefined') {
    webgl2 = true;
  }
  const preferred = webgpu ? 'webgpu' : webgl2 ? 'webgl2' : '2d';
  return { webgpu, webgl2, preferred };
}

function hexToRgbaVec4(hex, fallback = [0.06, 0.07, 0.1, 1]) {
  if (typeof hex !== 'string') return fallback;
  const s = hex.trim();
  const m3 = /^#([0-9a-f]{3})$/i.exec(s);
  if (m3) {
    const [r, g, b] = m3[1].split('').map((c) => parseInt(c + c, 16) / 255);
    return [r, g, b, 1];
  }
  const m6 = /^#([0-9a-f]{6})([0-9a-f]{2})?$/i.exec(s);
  if (m6) {
    const r = parseInt(m6[1].slice(0, 2), 16) / 255;
    const g = parseInt(m6[1].slice(2, 4), 16) / 255;
    const b = parseInt(m6[1].slice(4, 6), 16) / 255;
    const a = m6[2] ? parseInt(m6[2], 16) / 255 : 1;
    return [r, g, b, a];
  }
  const rgb = /^rgba?\(\s*([\d.]+)\s*,\s*([\d.]+)\s*,\s*([\d.]+)(?:\s*,\s*([\d.]+))?\s*\)$/i.exec(
    s,
  );
  if (rgb) {
    return [
      Number(rgb[1]) / 255,
      Number(rgb[2]) / 255,
      Number(rgb[3]) / 255,
      rgb[4] !== undefined ? Number(rgb[4]) : 1,
    ];
  }
  return fallback;
}

function resolveThemeUniforms(element) {
  const theme = resolveTheme(element);
  return {
    bg: hexToRgbaVec4(
      theme?.surfaces?.well ?? theme?.surfaces?.canvas ?? theme?.well ?? '#0a0f18',
      [0.04, 0.06, 0.09, 1],
    ),
    surface: hexToRgbaVec4(
      theme?.surfaces?.panel ?? theme?.panel ?? '#141b28',
      [0.08, 0.11, 0.16, 1],
    ),
    accent: hexToRgbaVec4(theme?.accent ?? '#38bdf8', [0.22, 0.74, 0.97, 1]),
    ink: hexToRgbaVec4(theme?.ink?.text ?? theme?.text ?? '#e6edf6', [0.9, 0.93, 0.96, 1]),
    raw: theme,
  };
}

const FULLSCREEN_VERTEX_GLSL = `#version 300 es
precision highp float;
out vec2 vUv;
void main() {
  vec2 pos = vec2((gl_VertexID == 1) ? 3.0 : -1.0, (gl_VertexID == 2) ? 3.0 : -1.0);
  vUv = pos * 0.5 + 0.5;
  gl_Position = vec4(pos, 0.0, 1.0);
}
`;

const FULLSCREEN_VERTEX_WGSL = `struct ManifoldVsOut {
  @builtin(position) pos: vec4<f32>,
  @location(0) uv: vec2<f32>,
};
@vertex
fn vs_main(@builtin(vertex_index) vid: u32) -> ManifoldVsOut {
  var p = vec2<f32>(-1.0, -1.0);
  if (vid == 1u) { p = vec2<f32>(3.0, -1.0); }
  else if (vid == 2u) { p = vec2<f32>(-1.0, 3.0); }
  var out: ManifoldVsOut;
  out.pos = vec4<f32>(p, 0.0, 1.0);
  out.uv = p * 0.5 + vec2<f32>(0.5, 0.5);
  return out;
}
`;

const WEBGPU_UNIFORM_FLOATS = 24; // 96 bytes, 16-byte aligned

function compileWebGpuPipeline(device, format, wgslCode) {
  const hasVertex = /@vertex\b/.test(wgslCode);
  const fullCode = hasVertex ? wgslCode : `${FULLSCREEN_VERTEX_WGSL}\n${wgslCode}`;
  const vertEntry = /@vertex[\s\S]*?fn\s+([A-Za-z0-9_]+)/.exec(fullCode)?.[1] ?? 'vs_main';
  const fragEntry = /@fragment[\s\S]*?fn\s+([A-Za-z0-9_]+)/.exec(fullCode)?.[1] ?? 'main';
  const module = device.createShaderModule({ code: fullCode });
  const pipeline = device.createRenderPipeline({
    layout: 'auto',
    vertex: { module, entryPoint: vertEntry },
    fragment: { module, entryPoint: fragEntry, targets: [{ format }] },
    primitive: { topology: 'triangle-list' },
  });
  let uniformBuffer = null;
  let bindGroup = null;
  try {
    const layout0 = pipeline.getBindGroupLayout?.(0);
    if (
      layout0 &&
      typeof device.createBuffer === 'function' &&
      typeof device.createBindGroup === 'function'
    ) {
      const GPUBufferUsageUniform = globalThis.GPUBufferUsage?.UNIFORM ?? 0x0040;
      const GPUBufferUsageCopyDst = globalThis.GPUBufferUsage?.COPY_DST ?? 0x0008;
      uniformBuffer = device.createBuffer({
        size: WEBGPU_UNIFORM_FLOATS * 4,
        usage: GPUBufferUsageUniform | GPUBufferUsageCopyDst,
      });
      bindGroup = device.createBindGroup({
        layout: layout0,
        entries: [{ binding: 0, resource: { buffer: uniformBuffer } }],
      });
    }
  } catch {
    // Shader has no @group(0) bindings — render without bind group.
  }
  return { pipeline, uniformBuffer, bindGroup, module };
}

/** Built-in theme-reactive GLSL ES 3.00 fragment shaders for instant happy-path visualizers. */
export const SHADER_PRESETS = Object.freeze({
  phosphorScope: `#version 300 es
precision highp float;
in vec2 vUv;
out vec4 fragColor;
uniform vec2 uResolution;
uniform float uTime;
uniform vec4 uThemeBg;
uniform vec4 uThemeSurface;
uniform vec4 uThemeAccent;
uniform vec4 uThemeInk;
uniform float uAudioRms;
uniform sampler2D uAudioTex;

void main() {
  vec2 uv = vUv;
  vec3 col = mix(uThemeBg.rgb, uThemeSurface.rgb, 0.25 * (1.0 - uv.y));
  float grid = smoothstep(0.012, 0.0, abs(uv.y - 0.5));
  col = mix(col, uThemeInk.rgb, grid * 0.08);
  float sampleVal = texture(uAudioTex, vec2(uv.x, 0.25)).r * 2.0 - 1.0;
  float waveY = 0.5 + sampleVal * 0.42;
  float dist = abs(uv.y - waveY);
  float core = smoothstep(0.016, 0.002, dist);
  float glow = exp(-dist * 24.0) * (0.45 + uAudioRms * 0.9);
  col += uThemeAccent.rgb * (core * 1.15 + glow * 0.65);
  fragColor = vec4(col, 1.0);
}
`,
  spectralGlow: `#version 300 es
precision highp float;
in vec2 vUv;
out vec4 fragColor;
uniform vec2 uResolution;
uniform float uTime;
uniform vec4 uThemeBg;
uniform vec4 uThemeSurface;
uniform vec4 uThemeAccent;
uniform vec4 uThemeInk;
uniform float uAudioRms;
uniform sampler2D uAudioTex;

void main() {
  vec2 uv = vUv;
  vec3 col = uThemeBg.rgb;
  float mag = texture(uAudioTex, vec2(uv.x, 0.75)).r;
  float under = smoothstep(mag + 0.012, mag - 0.012, uv.y);
  float crest = exp(-abs(uv.y - mag) * 32.0);
  vec3 fill = mix(uThemeSurface.rgb, uThemeAccent.rgb, clamp(uv.y * 1.2, 0.0, 1.0));
  col = mix(col, fill, under * 0.72);
  col += uThemeAccent.rgb * crest * (0.55 + uAudioRms * 0.75);
  fragColor = vec4(col, 1.0);
}
`,
});

const AUDIO_TEX_WIDTH = 256;

function packAudioTextureRow(outBytes, rowOffset, source, isBipolar) {
  if (!source || !source.length) {
    outBytes.fill(isBipolar ? 128 : 0, rowOffset, rowOffset + AUDIO_TEX_WIDTH * 4);
    return;
  }
  const len = source.length;
  for (let i = 0; i < AUDIO_TEX_WIDTH; i++) {
    const srcIdx = Math.min(len - 1, Math.floor((i / (AUDIO_TEX_WIDTH - 1)) * (len - 1)));
    const raw = Number(source[srcIdx]) || 0;
    const norm = isBipolar
      ? Math.max(0, Math.min(1, raw * 0.5 + 0.5))
      : Math.max(0, Math.min(1, raw));
    const byte = Math.round(norm * 255);
    const p = rowOffset + i * 4;
    outBytes[p] = byte;
    outBytes[p + 1] = byte;
    outBytes[p + 2] = byte;
    outBytes[p + 3] = 255;
  }
}

function compileWebGl2Program(gl, fragmentSource) {
  const vs = gl.createShader(gl.VERTEX_SHADER);
  gl.shaderSource(vs, FULLSCREEN_VERTEX_GLSL);
  gl.compileShader(vs);
  if (!gl.getShaderParameter(vs, gl.COMPILE_STATUS)) {
    const log = gl.getShaderInfoLog(vs) || 'Vertex shader compile failed';
    gl.deleteShader(vs);
    throw new Error(log);
  }
  const fs = gl.createShader(gl.FRAGMENT_SHADER);
  gl.shaderSource(fs, fragmentSource);
  gl.compileShader(fs);
  if (!gl.getShaderParameter(fs, gl.COMPILE_STATUS)) {
    const log = gl.getShaderInfoLog(fs) || 'Fragment shader compile failed';
    gl.deleteShader(vs);
    gl.deleteShader(fs);
    throw new Error(log);
  }
  const program = gl.createProgram();
  gl.attachShader(program, vs);
  gl.attachShader(program, fs);
  gl.linkProgram(program);
  gl.deleteShader(vs);
  gl.deleteShader(fs);
  if (!gl.getProgramParameter(program, gl.LINK_STATUS)) {
    const log = gl.getProgramInfoLog(program) || 'Shader program link failed';
    gl.deleteProgram(program);
    throw new Error(log);
  }
  return program;
}

function applyGlUniform(gl, loc, value) {
  if (loc === null || loc === undefined) return;
  if (typeof value === 'number') {
    gl.uniform1f(loc, value);
    return;
  }
  if (Array.isArray(value) || ArrayBuffer.isView(value)) {
    const len = value.length;
    if (len === 1) gl.uniform1f(loc, Number(value[0]) || 0);
    else if (len === 2) gl.uniform2f(loc, Number(value[0]) || 0, Number(value[1]) || 0);
    else if (len === 3) {
      gl.uniform3f(loc, Number(value[0]) || 0, Number(value[1]) || 0, Number(value[2]) || 0);
    } else if (len >= 4) {
      gl.uniform4f(
        loc,
        Number(value[0]) || 0,
        Number(value[1]) || 0,
        Number(value[2]) || 0,
        Number(value[3]) || 0,
      );
    }
  }
}

function defaultFallback2d(ctx, frame) {
  const { width, height, theme, audio } = frame;
  ctx.save();
  ctx.fillStyle = theme.raw?.surfaces?.well ?? theme.raw?.well ?? '#0a0f18';
  ctx.fillRect(0, 0, width, height);
  ctx.strokeStyle = theme.raw?.accent ?? '#38bdf8';
  ctx.lineWidth = 1.5;
  ctx.beginPath();
  const wf = audio?.waveform;
  if (wf && wf.length > 1) {
    for (let i = 0; i < wf.length; i++) {
      const x = (i / (wf.length - 1)) * width;
      const y = height * (0.5 - (Number(wf[i]) || 0) * 0.42);
      if (i === 0) ctx.moveTo(x, y);
      else ctx.lineTo(x, y);
    }
  } else {
    ctx.moveTo(0, height * 0.5);
    ctx.lineTo(width, height * 0.5);
  }
  ctx.stroke();
  ctx.restore();
}

/**
 * Mount a GPU-accelerated visualization surface with automatic WebGPU -> WebGL2 -> Canvas2D
 * fallback, live plugin-wide GPU toggle support, AudioTap/theme uniforms, FPS capping,
 * visibility pause, context-loss recovery, and raw GPU escape hatch.
 */
export function mountShaderSurface(element, spec = {}) {
  if (!element || typeof element !== 'object') {
    throw new TypeError('mountShaderSurface(element, spec) expects a DOM Element as argument 1');
  }

  const doc = element.ownerDocument ?? globalThis.document;
  const win = doc?.defaultView ?? globalThis.window ?? globalThis;
  const requestedBackend = spec.backend ?? 'auto';
  const normalizeSurfaceOverride = (mode) => {
    if (mode === null || mode === undefined) return null;
    const norm = normalizeGpuMode(mode);
    return norm === 'auto' ? null : norm;
  };
  let localGpuOverride = normalizeSurfaceOverride(spec.gpu);
  let maxFps = Math.max(1, Math.min(120, Number(spec.maxFps ?? 60) || 60));
  const pauseWhenHidden = spec.pauseWhenHidden !== false;
  const dprSetting = spec.dpr ?? 'auto';
  let fragmentSource =
    typeof spec.fragment === 'string' && spec.fragment.trim()
      ? spec.fragment
      : SHADER_PRESETS.phosphorScope;
  let wgslSource = typeof spec.wgsl === 'string' ? spec.wgsl : null;
  let uniformsSpec = spec.uniforms ?? null;
  const audioFn = typeof spec.audio === 'function' ? spec.audio : null;
  const fallback2dFn = typeof spec.fallback2d === 'function' ? spec.fallback2d : defaultFallback2d;
  const onFrameFn = typeof spec.onFrame === 'function' ? spec.onFrame : null;
  const onErrorFn = typeof spec.onError === 'function' ? spec.onError : null;
  const onBackendChangeFn =
    typeof spec.onBackendChange === 'function' ? spec.onBackendChange : null;

  let disposed = false;
  let paused = false;
  let visible = true;
  let contextLost = false;
  let rafId = null;
  let frameCount = 0;
  let startMs = performance?.now?.() ?? Date.now();
  let lastRenderMs = 0;
  let cssWidth = Math.max(1, Math.round(Number(spec.width ?? 300)));
  let cssHeight = Math.max(1, Math.round(Number(spec.height ?? 140)));
  let dpr = 1;

  let canvas = null;
  let activeBackend = '2d';
  let gl = null;
  let glProgram = null;
  let glAudioTex = null;
  let glUniformLocs = new Map();
  let ctx2d = null;
  let gpuDevice = null;
  let gpuContext = null;
  let gpuFormat = null;
  let gpuPipeline = null;
  let gpuUniformBuffer = null;
  let gpuBindGroup = null;
  let gpuInitEpoch = 0;
  let canvasEpoch = 0;
  let detachCanvasListeners = null;
  const gpuUniformData = new Float32Array(WEBGPU_UNIFORM_FLOATS);
  let themeUniforms = resolveThemeUniforms(element);
  const audioTexBytes = new Uint8Array(AUDIO_TEX_WIDTH * 2 * 4);
  const cleanups = [];

  element.classList?.add?.('mf-widget', 'mf-shader-surface');
  if (spec.ariaLabel) {
    element.setAttribute?.('role', 'img');
    element.setAttribute?.('aria-label', String(spec.ariaLabel));
  }

  function effectiveGpuMode() {
    return localGpuOverride ?? getGpuMode();
  }

  function resolveDesiredBackend() {
    const gpuMode = effectiveGpuMode();
    if (gpuMode === 'off' || requestedBackend === '2d') return '2d';
    if (requestedBackend === 'webgpu') return 'webgpu';
    if (requestedBackend === 'webgl2') return 'webgl2';
    // 'auto' or 'on': prefer WebGPU only when WGSL or raw onFrame is supplied and WebGPU exists;
    // otherwise use WebGL2 for GLSL fragment shaders, falling back cleanly to 2D.
    const caps = detectGpuCapabilities();
    if (wgslSource && caps.webgpu) return 'webgpu';
    if (caps.webgl2) return 'webgl2';
    if (caps.webgpu) return 'webgpu';
    return '2d';
  }

  function resolveDpr() {
    if (typeof dprSetting === 'number' && Number.isFinite(dprSetting) && dprSetting > 0) {
      return Math.min(3, dprSetting);
    }
    const raw = Number(win?.devicePixelRatio ?? 1);
    return Math.max(1, Math.min(2, Number.isFinite(raw) ? raw : 1));
  }

  function updateCanvasMetrics() {
    const rect = element.getBoundingClientRect?.();
    if (rect && rect.width > 0 && rect.height > 0) {
      cssWidth = Math.max(1, Math.round(rect.width));
      cssHeight = Math.max(1, Math.round(rect.height));
    }
    dpr = resolveDpr();
    if (canvas) {
      const targetW = Math.max(1, Math.round(cssWidth * dpr));
      const targetH = Math.max(1, Math.round(cssHeight * dpr));
      if (canvas.width !== targetW) canvas.width = targetW;
      if (canvas.height !== targetH) canvas.height = targetH;
      if (canvas.style) {
        canvas.style.width = '100%';
        canvas.style.height = '100%';
        canvas.style.display = 'block';
      }
    }
  }

  function releaseWebGpuResources() {
    gpuPipeline = null;
    gpuBindGroup = null;
    if (gpuUniformBuffer && typeof gpuUniformBuffer.destroy === 'function') {
      try {
        gpuUniformBuffer.destroy();
      } catch {}
    }
    gpuUniformBuffer = null;
    if (gpuContext && typeof gpuContext.unconfigure === 'function') {
      try {
        gpuContext.unconfigure();
      } catch {}
    }
    gpuContext = null;
    if (gpuDevice && typeof gpuDevice.destroy === 'function') {
      try {
        gpuDevice.destroy();
      } catch {}
    }
    gpuDevice = null;
    gpuFormat = null;
  }

  function teardownContext() {
    gpuInitEpoch++;
    canvasEpoch++;
    if (detachCanvasListeners) {
      try {
        detachCanvasListeners();
      } catch {}
      detachCanvasListeners = null;
    }
    if (gl) {
      try {
        if (glProgram) gl.deleteProgram(glProgram);
        if (glAudioTex) gl.deleteTexture(glAudioTex);
        if (!contextLost) gl.getExtension?.('WEBGL_lose_context')?.loseContext?.();
      } catch {}
    }
    gl = null;
    glProgram = null;
    glAudioTex = null;
    glUniformLocs.clear();
    ctx2d = null;
    releaseWebGpuResources();
    if (canvas) {
      canvas.remove?.();
      canvas = null;
    }
  }

  function initWebGl2(targetCanvas) {
    const context = targetCanvas.getContext?.('webgl2', {
      alpha: Boolean(spec.alpha),
      antialias: Boolean(spec.antialias),
      premultipliedAlpha: true,
      preserveDrawingBuffer: Boolean(spec.preserveDrawingBuffer),
      powerPreference: spec.powerPreference ?? 'default',
    });
    if (!context) return false;
    let compiledProgram = null;
    try {
      compiledProgram = compileWebGl2Program(context, fragmentSource);
    } catch (err) {
      onErrorFn?.(err);
      try {
        context.getExtension?.('WEBGL_lose_context')?.loseContext?.();
      } catch {}
      return false;
    }
    gl = context;
    glProgram = compiledProgram;
    glUniformLocs.clear();
    glAudioTex = gl.createTexture();
    gl.bindTexture(gl.TEXTURE_2D, glAudioTex);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
    gl.texImage2D(
      gl.TEXTURE_2D,
      0,
      gl.RGBA,
      AUDIO_TEX_WIDTH,
      2,
      0,
      gl.RGBA,
      gl.UNSIGNED_BYTE,
      audioTexBytes,
    );
    activeBackend = 'webgl2';
    element.setAttribute?.('data-mf-gpu-backend', 'webgl2');
    return true;
  }

  function init2d(targetCanvas) {
    ctx2d = targetCanvas.getContext?.('2d') ?? null;
    activeBackend = '2d';
    element.setAttribute?.('data-mf-gpu-backend', '2d');
    return true;
  }

  function replaceCanvasElement() {
    if (detachCanvasListeners) {
      try {
        detachCanvasListeners();
      } catch {}
      detachCanvasListeners = null;
    }
    const myCanvasEpoch = ++canvasEpoch;
    const nextCanvas = doc.createElement('canvas');
    nextCanvas.className = 'mf-shader-canvas';
    canvas = nextCanvas;
    element.replaceChildren?.(nextCanvas);
    updateCanvasMetrics();

    const onLost = (e) => {
      if (disposed || myCanvasEpoch !== canvasEpoch) return;
      e?.preventDefault?.();
      contextLost = true;
    };
    const onRestored = () => {
      if (disposed || myCanvasEpoch !== canvasEpoch) return;
      contextLost = false;
      initBackend();
      renderNow();
    };
    nextCanvas.addEventListener?.('webglcontextlost', onLost, false);
    nextCanvas.addEventListener?.('webglcontextrestored', onRestored, false);
    detachCanvasListeners = () => {
      nextCanvas.removeEventListener?.('webglcontextlost', onLost, false);
      nextCanvas.removeEventListener?.('webglcontextrestored', onRestored, false);
    };
    return nextCanvas;
  }

  function fallbackToWebGlOr2d() {
    const freshGlCanvas = replaceCanvasElement();
    if (!initWebGl2(freshGlCanvas)) {
      const fresh2dCanvas = replaceCanvasElement();
      init2d(fresh2dCanvas);
    }
  }

  function fallbackFromWebGpu() {
    releaseWebGpuResources();
    // A canvas bound to 'webgpu' cannot subsequently bind 'webgl2' or '2d' in browsers.
    fallbackToWebGlOr2d();
    onBackendChangeFn?.(activeBackend);
    renderNow();
  }

  function initBackend() {
    if (disposed) return;
    teardownContext();
    contextLost = false;

    const nextCanvas = replaceCanvasElement();
    const prevBackend = activeBackend;
    const desired = resolveDesiredBackend();

    if (desired === 'webgpu' && globalThis.navigator?.gpu?.requestAdapter) {
      const myEpoch = ++gpuInitEpoch;
      const wgpuCtx = nextCanvas.getContext?.('webgpu') ?? null;
      if (wgpuCtx) {
        activeBackend = 'webgpu';
        gpuContext = wgpuCtx;
        element.setAttribute?.('data-mf-gpu-backend', 'webgpu');
        Promise.resolve(globalThis.navigator.gpu.requestAdapter())
          .then((adapter) => (adapter ? adapter.requestDevice() : null))
          .then((device) => {
            if (disposed || myEpoch !== gpuInitEpoch) {
              device?.destroy?.();
              return;
            }
            if (!device) {
              fallbackFromWebGpu();
              return;
            }
            gpuDevice = device;
            gpuFormat = globalThis.navigator.gpu.getPreferredCanvasFormat?.() ?? 'bgra8unorm';
            if (device.lost && typeof device.lost.then === 'function') {
              device.lost.then((info) => {
                if (disposed || myEpoch !== gpuInitEpoch) return;
                if (info?.reason === 'destroyed') return;
                onErrorFn?.(new Error(info?.message || 'WebGPU device lost'));
                fallbackFromWebGpu();
              });
            }
            gpuContext.configure({
              device: gpuDevice,
              format: gpuFormat,
              alphaMode: spec.alpha ? 'premultiplied' : 'opaque',
            });
            if (wgslSource && typeof gpuDevice.createShaderModule === 'function') {
              const compiled = compileWebGpuPipeline(gpuDevice, gpuFormat, wgslSource);
              gpuPipeline = compiled.pipeline;
              gpuUniformBuffer = compiled.uniformBuffer;
              gpuBindGroup = compiled.bindGroup;
            }
            onBackendChangeFn?.('webgpu');
            renderNow();
          })
          .catch((err) => {
            if (disposed || myEpoch !== gpuInitEpoch) return;
            onErrorFn?.(err);
            fallbackFromWebGpu();
          });
        return;
      }
      // WebGPU context unavailable on this canvas — fall through the chain: WebGL2 -> 2D.
      fallbackToWebGlOr2d();
      if (activeBackend !== prevBackend) {
        onBackendChangeFn?.(activeBackend);
      }
      return;
    }

    if (desired === 'webgl2') {
      if (!initWebGl2(nextCanvas)) {
        const fresh2dCanvas = replaceCanvasElement();
        init2d(fresh2dCanvas);
      }
    } else {
      init2d(nextCanvas);
    }
    if (activeBackend !== prevBackend) {
      onBackendChangeFn?.(activeBackend);
    }
  }

  function getUniformLocation(name) {
    if (!gl || !glProgram) return null;
    if (glUniformLocs.has(name)) return glUniformLocs.get(name);
    const loc = gl.getUniformLocation(glProgram, name);
    glUniformLocs.set(name, loc);
    return loc;
  }

  function renderFrame(nowMs) {
    if (disposed || contextLost || !canvas) return;
    const elapsedSec = (nowMs - startMs) / 1000;
    const dtSec = lastRenderMs > 0 ? Math.max(0, (nowMs - lastRenderMs) / 1000) : 0;
    lastRenderMs = nowMs;
    frameCount++;

    const audio = audioFn ? audioFn() : null;
    const frameMeta = {
      backend: activeBackend,
      canvas,
      gl,
      gpuDevice,
      gpuContext,
      gpuFormat,
      ctx2d,
      width: canvas.width || cssWidth,
      height: canvas.height || cssHeight,
      cssWidth,
      cssHeight,
      dpr,
      time: elapsedSec,
      dt: dtSec,
      frame: frameCount,
      theme: themeUniforms,
      audio,
      uniforms: null,
    };

    const userUniforms =
      typeof uniformsSpec === 'function' ? uniformsSpec(frameMeta) : uniformsSpec;
    frameMeta.uniforms = userUniforms;

    if (activeBackend === 'webgl2' && gl) {
      gl.viewport(0, 0, canvas.width, canvas.height);
      if (glProgram) {
        gl.useProgram(glProgram);
        if (glAudioTex) {
          packAudioTextureRow(audioTexBytes, 0, audio?.waveform, true);
          packAudioTextureRow(audioTexBytes, AUDIO_TEX_WIDTH * 4, audio?.spectrum, false);
          gl.activeTexture(gl.TEXTURE0);
          gl.bindTexture(gl.TEXTURE_2D, glAudioTex);
          gl.texSubImage2D(
            gl.TEXTURE_2D,
            0,
            0,
            0,
            AUDIO_TEX_WIDTH,
            2,
            gl.RGBA,
            gl.UNSIGNED_BYTE,
            audioTexBytes,
          );
          const texLoc = getUniformLocation('uAudioTex');
          if (texLoc !== null) gl.uniform1i(texLoc, 0);
        }
        applyGlUniform(gl, getUniformLocation('uResolution'), [canvas.width, canvas.height]);
        applyGlUniform(gl, getUniformLocation('uTime'), elapsedSec);
        applyGlUniform(gl, getUniformLocation('uDt'), dtSec);
        applyGlUniform(gl, getUniformLocation('uFrame'), frameCount);
        applyGlUniform(gl, getUniformLocation('uThemeBg'), themeUniforms.bg);
        applyGlUniform(gl, getUniformLocation('uThemeSurface'), themeUniforms.surface);
        applyGlUniform(gl, getUniformLocation('uThemeAccent'), themeUniforms.accent);
        applyGlUniform(gl, getUniformLocation('uThemeInk'), themeUniforms.ink);
        applyGlUniform(gl, getUniformLocation('uAudioRms'), Number(audio?.rms ?? 0));
        applyGlUniform(gl, getUniformLocation('uAudioPeak'), Number(audio?.peak ?? 0));
        if (userUniforms && typeof userUniforms === 'object') {
          for (const [k, v] of Object.entries(userUniforms)) {
            applyGlUniform(gl, getUniformLocation(k), v);
          }
        }
        gl.drawArrays(gl.TRIANGLES, 0, 3);
      }
      onFrameFn?.(frameMeta);
      return;
    }

    if (activeBackend === 'webgpu') {
      if (gpuDevice && gpuContext) {
        if (
          gpuPipeline &&
          typeof gpuDevice.createCommandEncoder === 'function' &&
          typeof gpuContext.getCurrentTexture === 'function'
        ) {
          if (gpuUniformBuffer && typeof gpuDevice.queue?.writeBuffer === 'function') {
            gpuUniformData[0] = canvas.width || cssWidth;
            gpuUniformData[1] = canvas.height || cssHeight;
            gpuUniformData[2] = elapsedSec;
            gpuUniformData[3] = dtSec;
            gpuUniformData[4] = frameCount;
            gpuUniformData[5] = Number(audio?.rms ?? 0);
            gpuUniformData[6] = Number(audio?.peak ?? 0);
            gpuUniformData[7] = 0;
            gpuUniformData.set(themeUniforms.bg, 8);
            gpuUniformData.set(themeUniforms.surface, 12);
            gpuUniformData.set(themeUniforms.accent, 16);
            gpuUniformData.set(themeUniforms.ink, 20);
            gpuDevice.queue.writeBuffer(gpuUniformBuffer, 0, gpuUniformData);
          }
          const encoder = gpuDevice.createCommandEncoder();
          const view = gpuContext.getCurrentTexture().createView();
          const pass = encoder.beginRenderPass({
            colorAttachments: [
              {
                view,
                clearValue: {
                  r: themeUniforms.bg[0],
                  g: themeUniforms.bg[1],
                  b: themeUniforms.bg[2],
                  a: themeUniforms.bg[3],
                },
                loadOp: 'clear',
                storeOp: 'store',
              },
            ],
          });
          pass.setPipeline(gpuPipeline);
          if (gpuBindGroup) pass.setBindGroup(0, gpuBindGroup);
          pass.draw(3);
          pass.end();
          gpuDevice.queue?.submit?.([encoder.finish()]);
        }
        onFrameFn?.(frameMeta);
      }
      return;
    }

    if (ctx2d) {
      fallback2dFn(ctx2d, frameMeta);
      onFrameFn?.(frameMeta);
    }
  }

  function scheduleLoop() {
    if (disposed || paused || !visible || rafId !== null) return;
    if (typeof win?.requestAnimationFrame !== 'function') return;
    const minIntervalMs = 1000 / maxFps;
    const tick = (now) => {
      rafId = null;
      if (disposed || paused || !visible) return;
      if (lastRenderMs === 0 || now - lastRenderMs >= minIntervalMs - 0.5) {
        renderFrame(now);
      }
      if (!disposed && !paused && visible) {
        rafId = win.requestAnimationFrame(tick);
      }
    };
    rafId = win.requestAnimationFrame(tick);
  }

  function stopLoop() {
    if (rafId !== null && typeof win?.cancelAnimationFrame === 'function') {
      win.cancelAnimationFrame(rafId);
      rafId = null;
    }
  }

  function renderNow() {
    renderFrame(performance?.now?.() ?? Date.now());
  }

  if (typeof win?.ResizeObserver === 'function') {
    const ro = new win.ResizeObserver(() => {
      if (disposed) return;
      updateCanvasMetrics();
      renderNow();
    });
    ro.observe(element);
    cleanups.push(() => ro.disconnect());
  }

  if (pauseWhenHidden && typeof win?.IntersectionObserver === 'function') {
    const io = new win.IntersectionObserver((entries) => {
      const entry = entries[0];
      const nextVisible = Boolean(entry?.isIntersecting ?? true) && doc?.hidden !== true;
      if (nextVisible === visible) return;
      visible = nextVisible;
      if (visible) scheduleLoop();
      else stopLoop();
    });
    io.observe(element);
    cleanups.push(() => io.disconnect());
  }

  if (pauseWhenHidden && typeof doc?.addEventListener === 'function') {
    const onVis = () => {
      const nextVisible = !doc.hidden;
      if (nextVisible === visible) return;
      visible = nextVisible;
      if (visible) scheduleLoop();
      else stopLoop();
    };
    doc.addEventListener('visibilitychange', onVis);
    cleanups.push(() => doc.removeEventListener('visibilitychange', onVis));
  }

  cleanups.push(
    onThemeChange(() => {
      if (disposed) return;
      themeUniforms = resolveThemeUniforms(element);
      renderNow();
    }),
  );

  cleanups.push(
    onGpuModeChange(() => {
      if (disposed || localGpuOverride !== null) return;
      initBackend();
      renderNow();
    }),
  );

  initBackend();
  renderNow();
  if (spec.autoStart !== false) {
    scheduleLoop();
  }

  return finishMount(
    {
      element,
      get canvas() {
        return canvas;
      },
      getBackend: () => activeBackend,
      getGpuMode: () => effectiveGpuMode(),
      setGpuMode(mode) {
        localGpuOverride = normalizeSurfaceOverride(mode);
        initBackend();
        renderNow();
        return activeBackend;
      },
      setFragment(nextGlsl) {
        if (typeof nextGlsl !== 'string' || !nextGlsl.trim()) return false;
        if (activeBackend === 'webgl2' && gl) {
          try {
            const compiled = compileWebGl2Program(gl, nextGlsl);
            if (glProgram) gl.deleteProgram(glProgram);
            glProgram = compiled;
            glUniformLocs.clear();
            fragmentSource = nextGlsl;
            renderNow();
            return true;
          } catch (err) {
            // Keep previous working shader program alive on hot-reload compile error.
            onErrorFn?.(err);
            return false;
          }
        }
        fragmentSource = nextGlsl;
        return true;
      },
      setWgsl(nextWgsl) {
        if (nextWgsl === null || nextWgsl === undefined) {
          wgslSource = null;
          return true;
        }
        if (typeof nextWgsl !== 'string' || !nextWgsl.trim()) return false;
        if (activeBackend === 'webgpu' && gpuDevice && gpuFormat) {
          try {
            const compiled = compileWebGpuPipeline(gpuDevice, gpuFormat, nextWgsl);
            if (gpuUniformBuffer && typeof gpuUniformBuffer.destroy === 'function') {
              try {
                gpuUniformBuffer.destroy();
              } catch {}
            }
            gpuPipeline = compiled.pipeline;
            gpuUniformBuffer = compiled.uniformBuffer;
            gpuBindGroup = compiled.bindGroup;
            wgslSource = nextWgsl;
            renderNow();
            return true;
          } catch (err) {
            // Keep previous working WebGPU pipeline alive on hot-reload compile error.
            onErrorFn?.(err);
            return false;
          }
        }
        wgslSource = nextWgsl;
        if (effectiveGpuMode() !== 'off' && activeBackend !== 'webgpu') {
          initBackend();
        }
        return true;
      },
      setUniforms(next) {
        uniformsSpec = next ?? null;
        renderNow();
      },
      setMaxFps(fps) {
        maxFps = Math.max(1, Math.min(120, Number(fps) || 60));
      },
      pause() {
        paused = true;
        stopLoop();
      },
      resume() {
        paused = false;
        scheduleLoop();
      },
      renderNow,
      getContext() {
        if (activeBackend === 'webgpu')
          return { backend: 'webgpu', device: gpuDevice, context: gpuContext, format: gpuFormat };
        if (activeBackend === 'webgl2') return { backend: 'webgl2', gl, program: glProgram };
        return { backend: '2d', ctx: ctx2d };
      },
      destroy() {
        if (disposed) return;
        disposed = true;
        stopLoop();
        for (const fn of cleanups.splice(0)) {
          try {
            fn();
          } catch {}
        }
        teardownContext();
        element.replaceChildren?.();
      },
    },
    spec,
  );
}
