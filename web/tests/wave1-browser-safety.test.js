import assert from 'node:assert/strict';
import test from 'node:test';
import { readFileSync, readdirSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { createExternalNodeBridge } from '../../packages/manifold/wasm-bridge.js';
import { PORT_CATALOG } from '../../packages/manifold/catalog.generated.js';
import { createEffect, gain } from '../../packages/manifold/index.js';
import { lowerDevice } from '../../packages/manifold/device.js';
import { BrowserGraphHost } from '../../packages/manifold/graph-host.js';
import { PreparedGraphRuntime } from '../../packages/manifold/prepared-runtime.js';

test('UI widgets avoid interpolated innerHTML template literals', () => {
  const uiDir = fileURLToPath(new URL('../../packages/manifold/ui/', import.meta.url));
  const unsafe = /\.innerHTML\s*=\s*`[^`]*\$\{/;
  const offenders = [];
  for (const file of readdirSync(uiDir)) {
    if (!file.endsWith('.js')) continue;
    const source = readFileSync(`${uiDir}/${file}`, 'utf8');
    if (unsafe.test(source)) offenders.push(file);
  }
  assert.deepEqual(offenders, [], 'interpolated innerHTML template literals are unsafe');
});

function createMockNodeModule(typeId, tag) {
  const memory = new WebAssembly.Memory({ initial: 1 });
  const manifestBytes = new TextEncoder().encode(
    JSON.stringify({
      schemaVersion: 1,
      nodes: [
        {
          typeId,
          displayName: tag,
          version: '0.1.0',
          inputs: [],
          outputs: [],
          parameters: [],
        },
      ],
    }),
  );
  const created = [];
  const exports = {
    memory,
    manifold_node_abi_version: () => 1,
    manifold_node_manifest_len: () => manifestBytes.length,
    manifold_node_buffer: () => 64,
    manifold_node_manifest_copy: (ptr, len) => {
      new Uint8Array(memory.buffer, ptr, len).set(manifestBytes);
      return len;
    },
    manifold_node_create: () => {
      created.push(tag);
      return created.length;
    },
    manifold_node_destroy: () => {},
    manifold_node_input_ptr: () => 0,
    manifold_node_output_ptr: () => 0,
    manifold_node_set_parameter: () => 1,
    manifold_node_parameter_target: () => 0,
    manifold_node_send_event: () => {},
    manifold_node_reset: () => {},
    manifold_node_meter: () => 0,
  };
  return { exports, created };
}

test('loading a distinct module cannot override an already-registered custom node typeId', async () => {
  const coreMemory = new WebAssembly.Memory({ initial: 2 });
  let registrations = 0;
  const bridge = createExternalNodeBridge();
  bridge.bindCore({
    memory: coreMemory,
    manifold_custom_buffer: () => 1024,
    manifold_register_external_node: () => {
      registrations++;
      return 1;
    },
    manifold_graph_custom_node: () => 1,
  });

  const original = createMockNodeModule('acme/hijack-target', 'original');
  const hijacker = createMockNodeModule('acme/hijack-target', 'hijacker');
  let active = original;
  const originalInstantiate = WebAssembly.instantiate;
  WebAssembly.instantiate = async () => ({ instance: { exports: active.exports } });
  try {
    await bridge.loadModule(new Uint8Array([0, 97, 115, 109, 1]));
    assert.equal(registrations, 1);

    active = hijacker;
    await assert.rejects(
      () => bridge.loadModule(new Uint8Array([0, 97, 115, 109, 2])),
      /Cannot override already-registered custom node typeId "acme\/hijack-target"/,
    );
    assert.equal(registrations, 1, 'rejected module must not register into core');

    const enc = new TextEncoder();
    const typeBytes = enc.encode('acme/hijack-target');
    const cfgBytes = enc.encode('{}');
    new Uint8Array(coreMemory.buffer, 512, typeBytes.length).set(typeBytes);
    new Uint8Array(coreMemory.buffer, 512 + typeBytes.length, cfgBytes.length).set(cfgBytes);
    const handle = bridge.imports.manifold_ext.ext_create(
      512,
      typeBytes.length,
      512 + typeBytes.length,
      cfgBytes.length,
      48000,
      128,
    );
    assert.equal(handle, 1);
    assert.deepEqual(original.created, ['original']);
    assert.deepEqual(hijacker.created, []);
  } finally {
    WebAssembly.instantiate = originalInstantiate;
  }
});

test('default worklet processor sanitizes NaN, infinities, and runaway output samples', async () => {
  const saved = {
    AudioWorkletProcessor: globalThis.AudioWorkletProcessor,
    registerProcessor: globalThis.registerProcessor,
    sampleRate: globalThis.sampleRate,
    currentFrame: globalThis.currentFrame,
  };
  let ProcessorClass = null;
  globalThis.sampleRate = 48000;
  globalThis.currentFrame = 0;
  globalThis.AudioWorkletProcessor = class {
    constructor() {
      this.port = { onmessage: null, postMessage() {} };
    }
  };
  globalThis.registerProcessor = (_name, ctor) => {
    ProcessorClass = ctor;
  };
  try {
    await import(
      `../../packages/manifold/runtime/worklet-processor.js?wave1-sanitize=${Date.now()}`
    );
    assert.ok(ProcessorClass, 'worklet processor must register');

    const wasmBytes = readFileSync(
      new URL('../../packages/manifold/runtime/manifold.wasm', import.meta.url),
    );
    const processor = new ProcessorClass();
    const messages = [];
    processor.port.postMessage = (message) => messages.push(message);
    await processor.port.onmessage({
      data: {
        type: 'init',
        wasmBytes: wasmBytes.buffer.slice(
          wasmBytes.byteOffset,
          wasmBytes.byteOffset + wasmBytes.byteLength,
        ),
        graph: {
          nodes: [{ id: 1, type: 'output', code: PORT_CATALOG.output.code, a: 0, b: 0 }],
          connections: [],
          initialParameters: [],
        },
        nodeModules: [],
      },
    });
    assert.ok(messages.some((message) => message.type === 'ready'));

    const originalEngine = processor.engine;
    processor.engine = new Proxy(
      {},
      {
        get(_target, property) {
          if (property === 'manifold_process') {
            return () => {
              const out = processor.outputView;
              out[0] = Number.NaN;
              out[1] = Infinity;
              out[2] = -Infinity;
              out[3] = 1e6;
              out[4] = -1e6;
              out[5] = 0.25;
              out[processor.capacity] = Number.NaN;
              out[processor.capacity + 1] = Infinity;
              out[processor.capacity + 2] = -Infinity;
              out[processor.capacity + 3] = 1e6;
              out[processor.capacity + 4] = -1e6;
              out[processor.capacity + 5] = -0.25;
              return 1;
            };
          }
          const value = originalEngine[property];
          return typeof value === 'function' ? value.bind(originalEngine) : value;
        },
      },
    );

    const outL = new Float32Array(128);
    const outR = new Float32Array(128);
    assert.equal(processor.process([], [[outL, outR]]), true);
    assert.deepEqual(Array.from(outL.subarray(0, 6)), [0, 0, 0, 4, -4, 0.25]);
    assert.deepEqual(Array.from(outR.subarray(0, 6)), [0, 0, 0, 4, -4, -0.25]);
  } finally {
    globalThis.AudioWorkletProcessor = saved.AudioWorkletProcessor;
    globalThis.registerProcessor = saved.registerProcessor;
    globalThis.sampleRate = saved.sampleRate;
    globalThis.currentFrame = saved.currentFrame;
  }
});

function browserProject() {
  const fx = createEffect({ id: 'wave1-browser-safety', name: 'Wave 1 Browser Safety' });
  const amp = fx.add('amp', gain);
  fx.chain(fx.inputs.audio, amp, fx.outputs.audio);
  return lowerDevice(fx).project;
}

function installFakeWorkletNode() {
  let instance = null;
  const previous = globalThis.AudioWorkletNode;
  globalThis.AudioWorkletNode = class FakeWorkletNode {
    constructor() {
      instance = this;
      this.messages = [];
      this.port = {
        onmessage: null,
        closed: false,
        postMessage: (message) => {
          this.messages.push(message);
          if (message?.type === 'init') {
            queueMicrotask(() => this.port.onmessage?.({ data: { type: 'ready' } }));
          }
        },
        close: () => {
          this.port.closed = true;
        },
      };
    }
    connect() {}
    disconnect() {}
  };
  return {
    get node() {
      return instance;
    },
    restore() {
      if (previous === undefined) delete globalThis.AudioWorkletNode;
      else globalThis.AudioWorkletNode = previous;
    },
  };
}

test('post-ready worklet processor error rejects pending calls and marks host not ready', async () => {
  const fakeNode = installFakeWorkletNode();
  const previousFetch = globalThis.fetch;
  globalThis.fetch = async () => ({ ok: true, arrayBuffer: async () => new ArrayBuffer(8) });
  const context = {
    sampleRate: 48000,
    currentTime: 0,
    state: 'running',
    destination: {},
    audioWorklet: { addModule: async () => {} },
  };
  const host = new BrowserGraphHost(context, { execution: 'worklet' });
  try {
    await host.prepare(browserProject());
    assert.equal(host.ready, true);
    assert.equal(typeof fakeNode.node.onprocessorerror, 'function');

    const pending = host.readNodeMeters(1, 8);
    const failedNode = fakeNode.node;
    failedNode.onprocessorerror({ error: new Error('dsp exploded'), message: 'dsp exploded' });
    await assert.rejects(pending, /AudioWorklet processor failed: dsp exploded/);
    assert.equal(host.ready, false);
    await assert.rejects(() => host.readNodeMeters(1, 8), /not ready/i);

    // Closing and re-preparing must clear failure state and ignore retired node errors.
    await host.close();
    await host.prepare(browserProject());
    assert.equal(host.ready, true);
    failedNode.onprocessorerror({ error: new Error('stale node'), message: 'stale node' });
    assert.equal(host.ready, true, 'retired node error must not fail the newly prepared host');
  } finally {
    await host.close();
    globalThis.fetch = previousFetch;
    fakeNode.restore();
  }
});

test('PreparedGraphRuntime does not free handles via compiler when audio close times out', async () => {
  const runtimeContext = { sampleRate: 48000, state: 'running', audioWorklet: {} };
  const runtime = new PreparedGraphRuntime(runtimeContext);
  let compilerCloseSent = false;
  let compilerTerminated = false;
  runtime.node = {
    port: {
      // Never reply to { type: 'close' } -> simulates a stalled AudioWorklet.
      postMessage() {},
      close() {},
    },
    disconnect() {},
  };
  runtime.compiler = {
    postMessage(msg) {
      if (msg.type === 'close') compilerCloseSent = true;
    },
    terminate() {
      compilerTerminated = true;
    },
  };
  await runtime.close();
  assert.equal(
    compilerCloseSent,
    false,
    'compiler must NOT receive close/free when AudioWorklet did not acknowledge relinquishment',
  );
  assert.equal(compilerTerminated, true, 'compiler worker must still be terminated cleanly');
});

test('close resolves promptly when the audio context was already closed', async () => {
  const fakeNode = installFakeWorkletNode();
  const previousFetch = globalThis.fetch;
  globalThis.fetch = async () => ({ ok: true, arrayBuffer: async () => new ArrayBuffer(8) });
  const context = {
    sampleRate: 48000,
    currentTime: 0,
    state: 'running',
    destination: {},
    audioWorklet: { addModule: async () => {} },
  };
  const host = new BrowserGraphHost(context, { execution: 'worklet' });
  try {
    await host.prepare(browserProject());
    context.state = 'closed';
    const started = Date.now();
    await host.close();
    assert.ok(Date.now() - started < 100, 'host.close() must not wait on a closed context');
    assert.equal(fakeNode.node.port.closed, true);
  } finally {
    globalThis.fetch = previousFetch;
    fakeNode.restore();
  }

  const runtimeContext = { sampleRate: 48000, state: 'closed', audioWorklet: {} };
  const runtime = new PreparedGraphRuntime(runtimeContext);
  let portClosed = false;
  let compilerTerminated = false;
  const posted = [];
  runtime.node = {
    port: {
      postMessage: (message) => posted.push(message),
      close: () => {
        portClosed = true;
      },
    },
    disconnect() {},
  };
  runtime.compiler = {
    postMessage: (message) => posted.push(message),
    terminate: () => {
      compilerTerminated = true;
    },
  };
  const started = Date.now();
  await runtime.close();
  assert.ok(Date.now() - started < 100, 'PreparedGraphRuntime.close() must resolve promptly');
  assert.equal(portClosed, true);
  assert.equal(compilerTerminated, true, 'compiler worker must be terminated without leaking');
  assert.deepEqual(posted, [], 'closed context must skip worklet/compiler close handshakes');
});
