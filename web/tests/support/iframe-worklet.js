import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';

// Real AudioWorkletProcessor + real manifold.wasm in a non-isolated (iframe) environment.
export async function withIframeAudioWorklet(run) {
  const registered = new Map();
  let currentFrameVal = 0;
  const prev = {
    crossOriginIsolated: globalThis.crossOriginIsolated,
    AudioWorkletProcessor: globalThis.AudioWorkletProcessor,
    registerProcessor: globalThis.registerProcessor,
    AudioWorkletNode: globalThis.AudioWorkletNode,
    fetch: globalThis.fetch,
    sampleRate: globalThis.sampleRate,
    currentFrame: globalThis.currentFrame,
  };

  const makePortPair = () => {
    const a = { onmessage: null, close() {} };
    const b = { onmessage: null, close() {} };
    a.postMessage = (data) => queueMicrotask(() => b.onmessage?.({ data }));
    b.postMessage = (data) => queueMicrotask(() => a.onmessage?.({ data }));
    return [a, b];
  };

  Object.defineProperty(globalThis, 'crossOriginIsolated', { value: false, configurable: true });
  globalThis.sampleRate = 48000;
  Object.defineProperty(globalThis, 'currentFrame', { get: () => currentFrameVal, configurable: true });
  let nextProcPort = null;
  globalThis.AudioWorkletProcessor = class {
    constructor() {
      this.port = nextProcPort;
    }
  };
  globalThis.registerProcessor = (name, Ctor) => registered.set(name, Ctor);

  let lastProcessor = null;
  globalThis.AudioWorkletNode = class {
    constructor(_ctx, name, options) {
      const Ctor = registered.get(name);
      assert.ok(Ctor, `Worklet processor ${name} must be registered`);
      const [nodePort, procPort] = makePortPair();
      this.port = nodePort;
      this.options = options;
      nextProcPort = procPort;
      try {
        this._processor = new Ctor(options);
      } finally {
        nextProcPort = null;
      }
      lastProcessor = this._processor;
    }
    connect() {}
    disconnect() {}
  };

  globalThis.fetch = async (url) => {
    const path = url instanceof URL ? url : new URL(url, import.meta.url);
    const bytes = readFileSync(path);
    return { ok: true, status: 200, arrayBuffer: async () => bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.byteLength) };
  };

  const makeNode = (ctx) => ({
    context: ctx,
    channelCount: 2,
    channelCountMode: 'explicit',
    channelInterpretation: 'speakers',
    offset: { value: 0 },
    connect() {},
    disconnect() {},
    start() {},
    stop() {},
  });

  const ctx = {
    sampleRate: 48000,
    state: 'running',
    destination: null,
    audioWorklet: {
      async addModule(url) {
        const path = url instanceof URL ? url : new URL(url, import.meta.url);
        await import(`${path.href}?iframe_test=${Math.random()}`);
      },
    },
    async resume() {},
    async close() { this.state = 'closed'; },
    createGain() { return makeNode(ctx); },
    createConstantSource() { return makeNode(ctx); },
  };
  ctx.destination = makeNode(ctx);

  try {
    await run({
      ctx,
      makeSource: () => makeNode(ctx),
      renderBlocks(blocks, fillInput) {
        const proc = lastProcessor;
        assert.ok(proc, 'Processor instance must exist');
        const outL = new Float32Array(blocks * 128);
        const outR = new Float32Array(blocks * 128);
        for (let b = 0; b < blocks; b++) {
          const inL = new Float32Array(128);
          const inR = new Float32Array(128);
          if (fillInput) fillInput(inL, inR, b * 128);
          const oL = new Float32Array(128);
          const oR = new Float32Array(128);
          const inputs = proc.io?.inputs.length ? [[inL, inR]] : [];
          proc.process(inputs, [[oL, oR]]);
          outL.set(oL, b * 128);
          outR.set(oR, b * 128);
          currentFrameVal += 128;
        }
        return { outL, outR };
      },
    });
  } finally {
    Object.defineProperty(globalThis, 'crossOriginIsolated', { value: prev.crossOriginIsolated, configurable: true });
    globalThis.AudioWorkletProcessor = prev.AudioWorkletProcessor;
    globalThis.registerProcessor = prev.registerProcessor;
    globalThis.AudioWorkletNode = prev.AudioWorkletNode;
    globalThis.fetch = prev.fetch;
    globalThis.sampleRate = prev.sampleRate;
    Object.defineProperty(globalThis, 'currentFrame', { value: prev.currentFrame, configurable: true });
  }
}

export const rms = (buf) => Math.sqrt(buf.reduce((acc, v) => acc + v * v, 0) / buf.length);
