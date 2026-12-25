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
    globalThis.currentFrame += frames;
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

test('prepared spectral control lanes keep the hop clock and avoid callback allocation', async () => {
  installBrowserShells();
  const { spectralFeatures, modulatedGain, constant } = await import('../../packages/manifold/index.js');
  const fx = createEffect({ id: 'prepared-features', name: 'Prepared spectral features' });
  const analyser = fx.add('listen', spectralFeatures);
  const dc = fx.add('dc', constant, { value: 0.5 });
  const show = fx.add('show', modulatedGain, { base: 0, depth: 1 });
  fx.connect(fx.inputs.audio, analyser.inputs.audio);
  fx.connect(analyser.outputs.tick, show.inputs.cv);
  fx.chain(dc, show, fx.outputs.audio);
  const host = new BrowserDeviceHost(fakeContext());
  try {
    await host.prepare(fx);
    const processor = processors.at(-1);
    const memory = processor.nodeModules.modules[0].exports.memory;
    const bytes = memory.buffer.byteLength;
    const { left, right } = render(processor, 36);
    const ticks = Array.from(left.keys()).filter(i => left[i] !== 0);
    assert.deepEqual(ticks, [2047, 2559, 3071, 3583, 4095, 4607]);
    assert.deepEqual(left, right);
    assert.equal(host.diagnostics.rustProcessingFailures, 0);
    assert.equal(host.diagnostics.rustCallbackAllocations, 0);
    assert.equal(host.diagnostics.rustCallbackDeallocations, 0);
    assert.equal(memory.buffer.byteLength, bytes);
  } finally {
    await host.close();
  }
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
    const pinned = (await host.exportVoiceTelemetry('voices/allocator')).focus();
    assert.equal(pinned.note, 60);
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
    const snapshot = await host.exportVoiceTelemetry('voices/allocator');
    assert.equal(snapshot.focus().note, 64);
    assert.equal(snapshot.focus(pinned), null, 'replaced Device invalidates the old voice token');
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

for (const execution of ['prepared', 'worklet']) {
  test(execution + ' dynamic MIDI keeps an attack halfway through a 128-frame callback', async () => {
    const previous = globalThis.sampleRate;
    globalThis.sampleRate = 48000;
    installBrowserShells();
    const { createInstrument, midiClip, voiceSynth } = await import('../../packages/manifold/index.js');
    const d = createInstrument({ id: 'sample-clock', name: 'Sample clock' });
    const clip = d.add('clip', midiClip, { play: 'Play', preset: 'Custom', tempo: 120 });
    const synth = d.add('synth', voiceSynth, { waveform: 'sine' });
    d.connect(clip.outputs.midi, synth.inputs.midi);
    d.connect(synth.outputs.out, d.outputs.audio);
    const host = new BrowserDeviceHost(fakeContext(), { execution });
    try {
      await host.prepare(d);
      if (execution === 'prepared') assert.equal(host.diagnostics.execution, execution);
      assert.equal(await host.sendCommand(clip, 1, [1, 0.125, 64, 100, 1]), true);
      await host.setTransport({ playing: true, tempoBpm: 120, ppq: 0, valid: true });
      const processor = processors.at(-1);
      const { left } = render(processor, 192);
      assert.equal(left.findIndex(s => Math.abs(s) > 1e-9), 24001);
      if (execution === 'prepared') {
        assert.equal(host.diagnostics.rustCallbackAllocations, 0);
        assert.equal(host.diagnostics.rustCallbackDeallocations, 0);
      }
    } finally {
      await host.close();
      if (previous === undefined) delete globalThis.sampleRate;
      else globalThis.sampleRate = previous;
    }
  });
}

test('prepared BrowserDeviceHost keeps neighboring 32-bit IDs distinct through transpose, gestures and release', () =>
  checkScopedPerformance('prepared'));

test(
  'regular BrowserDeviceHost keeps same-byte IDs distinct across queued blocks',
  { timeout: 10000 },
  () => checkScopedPerformance('worklet'),
);

async function checkScopedPerformance(execution) {
  installBrowserShells();
  globalThis.sampleRate = 48000;
  const { createInstrument, midiTranspose, voiceSynth, regionSelector } = await import(
    '../../packages/manifold/index.js'
  );
  const instrument = createInstrument({ id: 'scoped-performance', name: 'Scoped performance' });
  const transpose = instrument.add('transpose', midiTranspose).configure({ semitones: 9 });
  const voice = instrument.add('voice', voiceSynth).configure({
    waveform: 'Sine',
    attack: 0.001,
    sustain: 1,
    release: 0.001,
    level: 0.3,
  });
  const zones = instrument.add('zones', regionSelector, {
    trigger1: 'Off',
    trigger3: 'Attack',
    keyMin3: 60,
    keyMax3: 60,
  });
  instrument.connect(instrument.inputs.midi, zones.inputs.midi);
  instrument.connect(zones.outputs.region3, transpose.inputs.midi);
  instrument.connect(transpose.outputs.out, voice.inputs.midi);
  instrument.connect(voice.outputs.out, instrument.outputs.audio);
  const host = new BrowserDeviceHost(fakeContext(), { execution });
  const prepared = execution === 'prepared';
  const low = 2 ** 24 + 3;
  // Prepared IDs would collide as f32. Worklet IDs would collide in the old byte queue.
  const high = low + (prepared ? 1 : 256);
  const magnitude = (samples, hz) => {
    let x = 0,
      y = 0;
    // 1,200 frames contain exactly 11 and 22 cycles at 440 and 880 Hz.
    for (const [i, sample] of samples.slice(-1200).entries()) {
      const phase = (2 * Math.PI * i * hz) / 48000;
      x += sample * Math.cos(phase);
      y += sample * Math.sin(phase);
    }
    return Math.hypot(x, y);
  };
  try {
    await host.prepare(instrument);
    const processor = processors.at(-1);
    if (prepared) {
      assert.equal(
        processor.nodeModules.slots.size,
        1,
        'the sampler selector crosses the dynamic ABI',
      );
    }
    const ids = prepared ? processor.eventVelocities : processor.pendingVelocity;
    const addresses = prepared ? processor.eventChannels : processor.pendingChannel;
    const dimensions = prepared ? processor.eventNotes : processor.pendingNote;
    const send = async (type, noteId, params = {}) => {
      await host.sendMidi('midi', { type, channel: 3, note: 60, noteId, ...params });
      // Regular admission posts to a real MessagePort. Wait for this event,
      // ignoring initialization traffic, before looking at the scheduled words.
      if (!prepared) {
        await new Promise((resolve) => {
          function queued({ data }) {
            if (data.type !== 'event') return;
            processor.port.removeEventListener('message', queued);
            resolve();
          }
          processor.port.addEventListener('message', queued);
        });
      }
    };
    for (const malformed of [
      { noteId: -1 },
      { noteId: 0x80000000 },
      { noteId: 1.5 },
      { channel: 16 },
      { note: 128 },
      { offset: 4097 },
      { expression: 'unknown' },
      { expression: 'tuning', value: 121 },
      { expression: 'brightness', value: -0.1 },
      { value: 1.1 },
      { value: NaN },
      { value: Infinity },
      { value: undefined },
    ]) {
      await assert.rejects(
        send('noteExpressionId', low, { expression: 'pressure', value: 0.5, ...malformed }),
        RangeError,
      );
    }
    await send('noteOnId', low, { velocity: 0.75, offset: 13 });
    await send('noteOnId', high, { velocity: 0.75, offset: 13 });
    assert.equal(ids.BYTES_PER_ELEMENT, 4);
    assert.ok(addresses.BYTES_PER_ELEMENT >= 2);
    assert.deepEqual(Array.from(ids.slice(0, 2)), [low, high]);
    const initial = render(processor, 16).left;
    assert.ok(initial.slice(0, 13).every((x) => x === 0));
    assert.ok(magnitude(initial, 440) > 50 && magnitude(initial, 880) < 0.1);
    // Queue out of order to exercise the copy/shift path on every ABI lane.
    await send('noteExpressionId', high, {
      expression: 'pressure',
      value: 0.75,
      offset: prepared ? 87 : 215,
    });
    await send('noteExpressionId', low, { expression: 'tuning', value: 12, offset: 7 });
    assert.deepEqual(Array.from(ids.slice(0, 2)), [low, high]);
    assert.equal(addresses[0], (60 << 8) | 3);
    assert.deepEqual(Array.from(dimensions.slice(0, 2)), [2, 6]);
    if (!prepared) {
      // The pressure gesture must survive compaction after the earlier bend is consumed.
      render(processor, 1);
      assert.equal(processor.pendingCount, 1);
      assert.equal(ids[0], high);
      assert.equal(addresses[0], (60 << 8) | 3);
      assert.equal(dimensions[0], 6);
      assert.equal(processor.pendingFrame[0] - globalThis.currentFrame, 87);
      assert.equal(processor.pendingValue[0], 0.75);
    }
    const split = render(processor, 16).left;
    assert.ok(magnitude(split, 440) > 1.2 * magnitude(split, 880));
    assert.ok(magnitude(split, 880) > 35);
    await send('noteOffId', high);
    await send('noteExpressionId', high, { expression: 'brightness', value: 1, offset: 80 });
    const solo = render(processor, 16).left;
    assert.ok(magnitude(solo, 880) > 60 && magnitude(solo, 440) < 0.1);
    assert.ok(magnitude(solo, 2640) < 0.1, 'stale timbre must not recolor the survivor');
    await send('noteExpressionId', low, { expression: 'brightness', value: 1 });
    const bright = render(processor, 16).left;
    assert.ok(magnitude(bright, 2640) > 5, 'the live owner must gain a third harmonic');
    await send('noteOffId', low);
    assert.ok(energy(render(processor, 3).left.slice(-128)) < 1e-12);
    if (prepared) {
      assert.equal(host.diagnostics.rustProcessingFailures, 0);
      assert.equal(host.diagnostics.rustCallbackAllocations, 0);
    } else {
      assert.equal(processor.pendingCount, 0);
    }
  } finally {
    await host.close();
  }
}

test('prepared stereo detector retains exact per-sample magnitude without growing its pack', async () => {
  installBrowserShells();
  const { stereoDetector, modulatedGain, constant } = await import('../../packages/manifold/index.js');
  const fx = createEffect({ id: 'prepared-detector', name: 'Prepared stereo detector' });
  const detector = fx.add('listen', stereoDetector, {attackMs: 0, releaseMs: 0});
  const dc = fx.add('dc', constant, { value: 0.5 });
  const show = fx.add('show', modulatedGain, { base: 0, depth: 1 });
  fx.connect(fx.inputs.audio, detector.inputs.audio);
  fx.connect(detector.outputs.right, show.inputs.cv);
  fx.chain(dc, show, fx.outputs.audio);
  const host = new BrowserDeviceHost(fakeContext());
  try {
    await host.prepare(fx);
    const processor = processors.at(-1);
    const memory = processor.nodeModules.modules[0].exports.memory;
    const bytes = memory.buffer.byteLength;
    const { left, right } = render(processor, 36);
    for (let i = 0; i < left.length; i++) {
      const t = i / 48000;
      const expected = Math.floor(i / 128) % 8 < 2 ? 0.25 * Math.abs(Math.sin(2 * Math.PI * 330 * t)) : 0;
      assert.ok(Math.abs(left[i] - expected) < 1e-6, String(i));
    }
    assert.deepEqual(left, right);
    assert.equal(host.diagnostics.rustProcessingFailures, 0);
    assert.equal(host.diagnostics.rustCallbackAllocations, 0);
    assert.equal(host.diagnostics.rustCallbackDeallocations, 0);
    assert.equal(memory.buffer.byteLength, bytes);
  } finally {
    await host.close();
  }
});
