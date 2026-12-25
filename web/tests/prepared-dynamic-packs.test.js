// Prepared execution (shared-memory manifold-prepared.wasm) loads manifold-node-v1
// packs dynamically. Runs the real BrowserDeviceHost -> PreparedGraphRuntime ->
// prepared-compiler.js -> prepared-processor.js chain; only the browser shells
// (Worker, AudioWorkletNode, audioWorklet.addModule, file fetch) are stand-ins.
import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { createEffect, createFmSynth, createModalSynth, chorus, reverb, limiter, defineCustomNode } from '../../packages/manifold/index.js';
import { BrowserDeviceHost } from '../../packages/manifold/device-browser.js';

const registered = new Map();
const processors = [];
let compilerImports = 0;
// Module-level: the cached processor class extends the first shim installed.
let nextPort = null;

function installBrowserShells() {
  globalThis.crossOriginIsolated = true;
  globalThis.currentFrame = 0;
  globalThis.AudioWorkletProcessor = class { constructor() { this.port = nextPort; } };
  globalThis.registerProcessor = (name, Ctor) => registered.set(name, Ctor);
  globalThis.AudioWorkletNode = class {
    constructor(context, name, options) {
      const { port1, port2 } = new MessageChannel();
      const Processor = registered.get(name);
      // The real processor posts from its constructor; give it its port first.
      nextPort = port2;
      const processor = new Processor(options);
      processors.push(processor);
      this.port = port1; this.processor = processor;
    }
    connect() {}
    disconnect() {}
  };
  // In-thread compiler Worker: the real module, with its global scope shimmed.
  globalThis.Worker = class {
    constructor(url) {
      this.onmessage = null; this.onerror = null;
      this.loaded = (async () => {
        globalThis.self = { close() {} };
        globalThis.postMessage = data => setImmediate(() => this.onmessage?.({ data }));
        await import(`${url}?worker=${compilerImports++}`);
        this.handler = globalThis.self.onmessage;
      })();
    }
    postMessage(data) { this.loaded.then(() => this.handler({ data })); }
    terminate() {}
  };
  const realFetch = globalThis.fetch;
  globalThis.fetch = async (url, ...rest) => {
    const href = String(url);
    if (!href.startsWith('file:')) return realFetch(url, ...rest);
    const bytes = readFileSync(fileURLToPath(href));
    return { ok: true, status: 200, arrayBuffer: async () => bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.byteLength) };
  };
}

function fakeAudioNode() {
  return { offset: { value: 0 }, connect() {}, disconnect() {}, start() {}, stop() {} };
}

function fakeContext() {
  return {
    sampleRate: 48000, state: 'suspended', destination: {},
    createConstantSource: fakeAudioNode, createGain: fakeAudioNode,
    audioWorklet: { addModule: async url => { await import(String(url)); } },
  };
}

function render(processor, blocks, phase = 0) {
  const frames = 128, left = [], right = [];
  for (let block = 0; block < blocks; block++) {
    const inL = new Float32Array(frames), inR = new Float32Array(frames);
    for (let i = 0; i < frames; i++) {
      const t = (phase + block * frames + i) / 48000;
      inL[i] = 0.5 * Math.sin(2 * Math.PI * 220 * t) * (block % 8 < 2 ? 1 : 0);
      inR[i] = 0.5 * Math.sin(2 * Math.PI * 330 * t) * (block % 8 < 2 ? 1 : 0);
    }
    const outputs = [[new Float32Array(frames), new Float32Array(frames)]];
    assert.equal(processor.process([[inL, inR], []], outputs), true);
    left.push(...outputs[0][0]); right.push(...outputs[0][1]);
  }
  return { left: Float32Array.from(left), right: Float32Array.from(right) };
}

const energy = samples => samples.reduce((sum, s) => sum + s * s, 0);
const difference = (a, b) => a.reduce((sum, s, i) => sum + (s - b[i]) ** 2, 0);

test('prepared mode loads manifold-fx.wasm dynamically, renders stereo FX with zero callback allocations, and applies live edits', async () => {
  installBrowserShells();
  const fx = createEffect({ id: 'prepared-dyn-fx', name: 'Prepared Dynamic FX' });
  const ch = fx.add('chorus', chorus);
  const rev = fx.add('reverb', reverb);
  const lim = fx.add('limiter', limiter);
  fx.connect(fx.inputs.audio, ch.inputs.audio);
  fx.connect(ch.outputs.out, rev.inputs.audio);
  fx.connect(rev.outputs.out, lim.inputs.audio);
  fx.connect(lim.outputs.out, fx.outputs.audio);
  const wetControl = fx.control('wet', rev.parameters.wet, { label: 'Wet' });

  const context = fakeContext();
  const host = new BrowserDeviceHost(context);
  assert.equal(host.diagnostics.execution, 'prepared', 'cross-origin isolated hosts choose prepared even for pack graphs');
  try {
  await host.prepare(fx);
  const processor = processors.at(-1);
  // Every FX node became a dynamic pack instance owned by the audio thread.
  assert.equal(processor.nodeModules.modules.length, 1);
  assert.equal(processor.nodeModules.slots.size, 3);

  const pack = processor.nodeModules.modules[0].exports.memory;
  const packBytesBefore = pack.buffer.byteLength;
  await host.setControl(wetControl, 0);
  const dry = render(processor, 64);
  await host.setControl(wetControl, 1);
  const wet = render(processor, 64);
  for (const out of [dry, wet]) {
    assert.ok(out.left.every(Number.isFinite) && out.right.every(Number.isFinite));
  }
  assert.ok(energy(wet.left) > 1e-3 && energy(wet.right) > 1e-3, 'stereo pack output is audible');
  assert.notDeepEqual(wet.left, wet.right, 'left and right carry distinct signals');
  assert.ok(difference(dry.left, wet.left) > 1e-3, 'live reverb wet edit changes the rendered output');

  const diagnostics = host.diagnostics;
  assert.equal(diagnostics.rustProcessingFailures, 0);
  assert.ok(diagnostics.rustProcessedBlocks >= 128);
  assert.equal(diagnostics.rustCallbackAllocations, 0, 'no Rust heap allocation inside process()');
  assert.equal(diagnostics.rustCallbackDeallocations, 0);
  assert.equal(pack.buffer.byteLength, packBytesBefore, 'pack linear memory never grows while rendering');

  await host.close();
  assert.equal(processor.nodeModules.slots.size, 0, 'close releases audio-owned pack nodes');
  } finally { await host.close(); }
});

test('prepared graph replacement adds a pack node on the audio owner and retires the old pack instance', async () => {
  installBrowserShells();
  const { BrowserGraphHost } = await import('../../packages/manifold/graph-host.js');
  const { lowerDevice } = await import('../../packages/manifold/device.js');
  const build = withChorus => {
    const fx = createEffect({ id: 'prepared-swap', name: 'Prepared Swap' });
    const rev = fx.add('reverb', reverb);
    if (withChorus) {
      const ch = fx.add('chorus', chorus);
      fx.connect(fx.inputs.audio, ch.inputs.audio);
      fx.connect(ch.outputs.out, rev.inputs.audio);
    } else fx.connect(fx.inputs.audio, rev.inputs.audio);
    fx.connect(rev.outputs.out, fx.outputs.audio);
    return lowerDevice(fx).project;
  };
  const reverbId = project => project.instances.find(entry => entry.path.endsWith('/processors/reverb')).nodeId;
  const host = new BrowserGraphHost(fakeContext(), { execution: 'prepared' });
  try {
    await host.prepare(build(false));
    const processor = processors.at(-1);
    assert.equal(processor.nodeModules.slots.size, 1);
    const [firstHandle] = processor.nodeModules.slots.keys();
    render(processor, 4);

    const second = build(true);
    await host.replaceGraph(second);
    render(processor, 4);
    // The compiler retired the previous engine and forwarded its pack handle.
    assert.equal(processor.nodeModules.slots.size, 2);
    assert.equal(processor.nodeModules.slots.has(firstHandle), false);

    // Live edits reach the new audio-owned reverb instance and read back.
    await host.setParameter({ nodeId: reverbId(second), id: 2, value: 0.9 }); // reverb wet
    const wet = host.readPublishedParameters().find(p => p.nodeId === reverbId(second) && p.id === 2);
    assert.ok(Math.abs(wet.value - 0.9) < 1e-6);
    const out = render(processor, 16);
    assert.ok(out.left.every(Number.isFinite) && energy(out.left) > 1e-4);
    assert.equal(host.diagnostics.rustCallbackAllocations, 0);
  } finally { await host.close(); }
});

test('prepared spectral mask keeps the dry path aligned across a dynamic pack boundary', async () => {
  installBrowserShells();
  const { spectralMask, linearBlend } = await import('../../packages/manifold/index.js');
  const fx = createEffect({ id: 'prepared-mask', name: 'Prepared spectral mask' });
  const mask = fx.add('mask', spectralMask);
  const mix = fx.add('mix', linearBlend, { mix: 0.5 });
  fx.connect(fx.inputs.audio, mask.inputs.audio);
  fx.connect(fx.inputs.audio, mix.inputs.a);
  fx.connect(mask.outputs.out, mix.inputs.b);
  fx.connect(mix.outputs.out, fx.outputs.audio);
  const host = new BrowserDeviceHost(fakeContext());
  try {
    await host.prepare(fx);
    const processor = processors.at(-1);
    const memory = processor.nodeModules.modules[0].exports.memory;
    const bytes = memory.buffer.byteLength;
    const input = new Float32Array(128);
    const output = [[new Float32Array(128), new Float32Array(128)]];
    for (let block = 0; block < 36; block++) {
      input[73] = block === 4 ? 0.75 : 0;
      assert.equal(processor.process([[input, input], []], output), true);
      for (const channel of output[0]) {
        for (let i = 0; i < channel.length; i++) {
          const delayed = block === 20 && i === 73 ? 0.75 : 0;
          assert(Math.abs(channel[i] - delayed) < 1e-5, `frame ${block * 128 + i}`);
        }
      }
    }
    assert.equal(host.diagnostics.rustProcessingFailures, 0);
    assert.equal(host.diagnostics.rustCallbackAllocations, 0);
    assert.equal(host.diagnostics.rustCallbackDeallocations, 0);
    assert.equal(memory.buffer.byteLength, bytes);
  } finally {
    await host.close();
  }
});

test('BrowserDeviceHost runs caller `modules` (manifold-node-v1) in prepared mode', async () => {
  installBrowserShells();
  const bytes = readFileSync(new URL('../../packages/manifold/runtime/packs/manifold-fx.wasm', import.meta.url));
  // Read the module's own manifest, exactly as an author would ship spec.json.
  const mod = new WebAssembly.Instance(new WebAssembly.Module(bytes), {}).exports;
  const length = mod.manifold_node_manifest_len(), ptr = mod.manifold_node_buffer(length);
  mod.manifold_node_manifest_copy(ptr, length);
  const manifest = JSON.parse(new TextDecoder().decode(new Uint8Array(mod.memory.buffer, ptr, length)));
  const shaper = defineCustomNode(manifest.nodes.find(spec => spec.typeId === 'manifold/wave-shaper'));

  const fx = createEffect({ id: 'prepared-user-module', name: 'Prepared User Module' });
  const node = fx.add('shape', shaper);
  fx.connect(fx.inputs.audio, node.inputs[Object.keys(node.inputs)[0]]);
  fx.connect(node.outputs[Object.keys(node.outputs)[0]], fx.outputs.audio);

  const host = new BrowserDeviceHost(fakeContext(), { modules: [bytes] });
  try {
    assert.equal(host.diagnostics.execution, 'prepared', '`modules` no longer forces worklet execution');
    await host.prepare(fx);
    const processor = processors.at(-1);
    assert.equal(processor.nodeModules.slots.size, 1);
    const out = render(processor, 16);
    assert.ok(out.left.every(Number.isFinite) && energy(out.left) > 1e-3 && energy(out.right) > 1e-3);
    assert.equal(host.diagnostics.rustProcessingFailures, 0);
    assert.equal(host.diagnostics.rustCallbackAllocations, 0);
  } finally { await host.close(); }
});

test('BrowserDeviceHost.replaceDevice hot-swaps synths across packs with zero callback allocs and click-free deglitch', async () => {
  installBrowserShells();
  const modal = createModalSynth({ voices: 2, preset: 'marimba' });
  const fm = createFmSynth({ voices: 2, preset: 'epiano' });
  const host = new BrowserDeviceHost(fakeContext());
  try {
    await host.prepare(modal);
    const processor = processors.at(-1);
    await host.sendMidi('midi', { type: 'noteOn', note: 60, velocity: 115, channel: 0 });
    const before = render(processor, 4);
    const lastSampleL = before.left.at(-1);
    assert.ok(energy(before.left) > 1e-4, 'initial synth renders audio');

    // Hot-swap to a completely different synth topology (also dynamically loading manifold-synth.wasm).
    await host.replaceDevice(fm);
    assert.ok('mod1Ratio' in host.controls, 'controls updated to FM synth');
    assert.ok(!('strikePos' in host.controls), 'old modal controls retired');
    assert.equal(host.presets[0].name, 'DX Electric Piano');

    // First block after swap must smoothly deglitch from the previous output sample (no step click).
    const boundary = render(processor, 3);
    const firstJumpL = Math.abs(boundary.left[0] - lastSampleL);
    assert.ok(firstJumpL < 0.05, `boundary step should be deglitched smoothly, got jump ${firstJumpL}`);

    // Play a note on the new FM synth on the exact same AudioWorkletProcessor!
    await host.sendMidi('midi', { type: 'noteOn', note: 64, velocity: 110, channel: 0 });
    const after = render(processor, 12);
    assert.ok(after.left.every(Number.isFinite) && energy(after.left) > 1e-4, 'swapped FM synth renders audio');
    assert.equal(host.diagnostics.rustProcessingFailures, 0);
    assert.equal(host.diagnostics.rustCallbackAllocations, 0);
  } finally { await host.close(); }
});

test('BrowserDeviceHost exposes and sets controls nested inside ui.group / ui.row / ui.tabs in device.present()', async () => {
  installBrowserShells();
  const { createInstrument, extendedOscillator, modulatedSvf, gain } = await import(
    '../../packages/manifold/index.js'
  );
  const synth = createInstrument({ id: 'nested-present-host', name: 'Nested Present Host' });
  const osc = synth.add('osc', extendedOscillator, { waveform: 'saw', frequency: 220, level: 0.4 });
  const filt = synth.add('filt', modulatedSvf, { cutoff: 1200, resonance: 0.35 });
  const out = synth.add('out', gain, { level: 0.8 });
  synth.chain(osc, filt, out, synth.outputs.audio);
  synth.control('cutoff', filt.parameters.cutoff, { group: 'Filter', label: 'Cutoff' });
  synth.control('resonance', filt.parameters.resonance, { group: 'Filter', label: 'Resonance' });
  synth.control('level', out.parameters.level, { group: 'Output', label: 'Level' });
  synth.present((ui) => {
    ui.row(() => {
      ui.group('Filter', () => {
        ui.control('cutoff');
        ui.control('resonance');
      });
      ui.tabs([
        {
          id: 'out',
          label: 'Output',
          build: () => {
            ui.group('Master', () => {
              ui.control('level');
            });
          },
        },
      ]);
    });
  });

  const host = new BrowserDeviceHost(fakeContext());
  try {
    await host.prepare(synth);
    assert.deepEqual(Object.keys(host.controls).sort(), ['cutoff', 'level', 'resonance']);
    await host.setControl('cutoff', 3200);
    await host.setControl('level', 0.55);
    assert.equal(host.getControl('cutoff'), 3200);
    assert.ok(Math.abs(host.getControl('level') - 0.55) < 1e-4);
  } finally {
    await host.close();
  }
});
