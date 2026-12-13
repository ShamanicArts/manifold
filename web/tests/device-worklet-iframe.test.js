import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { createEffect, createInstrument, distortion, lowPassFilter, voiceSynth } from '@shamanicarts/manifold';
import { startEffect, startInstrument } from '@shamanicarts/manifold/browser';

// Real AudioWorkletProcessor + real manifold_filter.wasm in a non-isolated (iframe) environment.
async function withIframeAudioWorklet(run) {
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

const rms = (buf) => Math.sqrt(buf.reduce((acc, v) => acc + v * v, 0) / buf.length);

test('startEffect runs a nested createEffect Device cleanly in a non-isolated iframe (no SharedArrayBuffer)', async () => {
  await withIframeAudioWorklet(async ({ ctx, makeSource, renderBlocks }) => {
    const warm = createEffect({ id: 'warm', name: 'Warm' });
    const sat = warm.add('sat', distortion).configure({ drive: 8, wetMix: 1, output: 0.9 });
    const tone = warm.add('tone', lowPassFilter).configure({ cutoff: 2200, resonance: 0.4 });
    const toneCtrl = warm.control('cutoff', tone.parameters.cutoff, { label: 'Cutoff', min: 150, max: 12000, default: 2200 });
    warm.connect(warm.inputs.audio, sat.inputs.audio);
    warm.connect(sat.outputs.out, tone.inputs.audio);
    warm.connect(tone.outputs.out, warm.outputs.audio);

    const fx = createEffect({ id: 'iframe-fx', name: 'Iframe FX' });
    const stage = fx.add('stage', warm);
    const cutoff = fx.control('cutoff', stage.controls.cutoff);
    fx.connect(fx.inputs.audio, stage.inputs.audio);
    fx.connect(stage.outputs.audio, fx.outputs.audio);

    const player = await startEffect(fx, { input: makeSource(), output: ctx.destination });
    const fillSine = (l, r, base) => {
      for (let i = 0; i < l.length; i++) {
        const s = 0.25 * Math.sin((2 * Math.PI * 440 * (base + i)) / 48000);
        l[i] = s;
        r[i] = s;
      }
    };

    const bright = renderBlocks(8, fillSine);
    assert.ok(rms(bright.outL) > 0.05, `Expected audible wet output, got RMS ${rms(bright.outL)}`);

    await player.setControl(cutoff, 200);
    renderBlocks(16, fillSine); // allow SVF cutoff smoothing ramp to settle
    const dark = renderBlocks(8, fillSine);
    assert.ok(rms(dark.outL) < rms(bright.outL) * 0.7, `Lowering cutoff should darken output: bright=${rms(bright.outL)}, dark=${rms(dark.outL)}`);
    await player.close();
  });
});

test('startInstrument runs a createInstrument Device with MIDI cleanly in a non-isolated iframe', async () => {
  await withIframeAudioWorklet(async ({ ctx, renderBlocks }) => {
    const synth = createInstrument({ id: 'iframe-synth', name: 'Iframe Synth' });
    const voice = synth.add('voice', voiceSynth).configure({ waveform: 1, attack: 0.002, decay: 0.2, sustain: 0.6, release: 0.2, level: 0.4 });
    const filter = synth.add('filter', lowPassFilter).configure({ cutoff: 3500, resonance: 0.3 });
    const cutoff = synth.control('cutoff', filter.parameters.cutoff, { label: 'Cutoff', min: 150, max: 12000, default: 3500 });
    synth.connect(synth.inputs.midi, voice.inputs.midi);
    synth.connect(voice.outputs.out, filter.inputs.audio);
    synth.connect(filter.outputs.out, synth.outputs.audio);

    const player = await startInstrument(synth, { context: ctx, output: ctx.destination });
    const silent = renderBlocks(2);
    assert.ok(rms(silent.outL) < 1e-5, 'Instrument should start silent before noteOn');

    await player.noteOn(60, 110);
    // Allow microtask port delivery
    await new Promise((r) => setTimeout(r, 10));
    const playing = renderBlocks(8);
    assert.ok(rms(playing.outL) > 0.02, `Expected audible synth after noteOn, got RMS ${rms(playing.outL)}`);

    await player.setControl(cutoff, 220);
    renderBlocks(16); // allow SVF cutoff smoothing ramp to settle
    const filtered = renderBlocks(8);
    assert.ok(rms(filtered.outL) < rms(playing.outL) * 0.85, `Lowering filter cutoff should attenuate synth output: playing=${rms(playing.outL)}, filtered=${rms(filtered.outL)}`);
    await player.close();
  });
});
