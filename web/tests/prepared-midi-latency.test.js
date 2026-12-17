import assert from 'node:assert/strict';
import fs from 'node:fs';
import test from 'node:test';
import vm from 'node:vm';
import { createWavetableSynth } from '../../packages/manifold/index.js';
import {
  PreparedGraphRuntime,
  buildEventLookup,
} from '../../packages/manifold/prepared-runtime.js';
import { createSharedControlRing } from '../../packages/manifold/sab-ring.js';

function makePreparedRuntimeFixture(project) {
  const posted = [];
  const control = new Int32Array(new SharedArrayBuffer(20 * 4));
  const controlRing = createSharedControlRing(512);
  const parameterBank = new SharedArrayBuffer(4 + project.signal.initialParameters.length * 8);
  const parameterControl = new Int32Array(parameterBank, 0, 1);
  const parameterValues = new Float32Array(parameterBank, 4);
  for (let i = 0; i < project.signal.initialParameters.length; i++) {
    parameterValues[i] = project.signal.initialParameters[i].value;
  }

  const runtime = Object.create(PreparedGraphRuntime.prototype);
  runtime.ready = true;
  runtime.closed = false;
  runtime.busy = false;
  runtime.control = control;
  runtime.controlRing = controlRing;
  runtime.commandTail = Promise.resolve();
  runtime.pendingPublication = null;
  runtime.node = {
    port: {
      postMessage(msg) {
        posted.push(msg);
      },
    },
  };
  runtime.send = (_target, payload) => {
    posted.push(payload);
    return Promise.resolve({
      type: 'events-admitted',
      admittedEvents: payload.events?.length ?? 0,
    });
  };

  const eventLookup = buildEventLookup(project);

  Atomics.store(control, 1, 1);
  Atomics.store(control, 14, 128); // renderQuantum
  runtime.current = {
    requestId: 1,
    project,
    parameters: project.signal.initialParameters.map(({ nodeId, id }) => ({ nodeId, id })),
    eventLookup,
    parameterControl,
    parameterValues,
  };

  return { runtime, posted, control, controlRing, parameterBank };
}

function loadPreparedProcessorClass(wasmFactory) {
  const source = fs.readFileSync(
    new URL('../../packages/manifold/prepared-processor.js', import.meta.url),
    'utf8',
  );
  let RegisteredClass = null;
  class AudioWorkletProcessor {
    constructor() {
      this.port = { onmessage: null, postMessage() {} };
    }
  }
  const sandbox = {
    AudioWorkletProcessor,
    registerProcessor(_name, cls) {
      RegisteredClass = cls;
    },
    currentFrame: 0,
    sampleRate: 48000,
    Int32Array,
    Uint32Array,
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
          this.exports = wasmFactory(imports.env.memory);
        }
      },
    },
    console,
  };
  vm.runInNewContext(source, sandbox, { filename: 'prepared-processor.js' });
  assert.ok(RegisteredClass, 'ManifoldPreparedProcessor should register');
  return RegisteredClass;
}

test('PreparedGraphRuntime.sendEventFast uses lock-free SAB ring with sub-millisecond main-thread latency on a 6-voice poly synth', async () => {
  const synth = createWavetableSynth();
  const project = JSON.parse(synth.toProjectJson());
  const midiNode = project.signal.nodes.find((n) => n.type === 'midi-input');
  assert.ok(midiNode, 'wavetable synth should have a midi-input node');

  const { runtime, posted, controlRing } = makePreparedRuntimeFixture(project);

  // Warmup
  await runtime.sendEventFast({
    nodeId: midiNode.id,
    kind: 0,
    channel: 0,
    note: 60,
    velocity: 100,
  });

  // Measure 200 noteOn + noteOff events on a real multi-voice polyphonic graph
  const iterations = 200;
  const start = performance.now();
  for (let i = 0; i < iterations; i++) {
    await runtime.sendEventFast({
      nodeId: midiNode.id,
      kind: i % 2,
      channel: 0,
      note: 48 + (i % 24),
      velocity: i % 2 === 0 ? 110 : 0,
    });
  }
  const elapsedMs = performance.now() - start;
  const perEventMs = elapsedMs / iterations;

  // Previously this took ~17.5 ms PER SINGLE EVENT due to GraphWorkspace.fromProject().
  assert.ok(
    perEventMs < 0.5,
    `Expected < 0.5 ms per event on prepared fast path, got ${perEventMs.toFixed(3)} ms (${elapsedMs.toFixed(2)} ms for ${iterations} events)`,
  );
  // Zero MessagePort traffic for standard offset=0 MIDI events
  assert.equal(posted.length, 0, 'Fast path should not post over MessagePort');

  // Verify ring holds all 1 + 200 queued events
  const words = new Int32Array(controlRing.buffer);
  assert.equal(Atomics.load(words, 0), iterations + 1);

  // Non-zero sample offset must still fall back to sendEventBatch over MessagePort
  await runtime.sendEventFast({
    nodeId: midiNode.id,
    kind: 0,
    channel: 0,
    note: 64,
    velocity: 90,
    offset: 32,
  });
  assert.equal(posted.length, 1);
  assert.equal(posted[0].type, 'events');
  assert.equal(posted[0].events[0].offset, 32);

  // Invalid target nodeId must still reject synchronously
  const audioOutNode = project.signal.nodes.find((n) => n.type === 'output');
  assert.ok(audioOutNode);
  assert.throws(
    () =>
      runtime.sendEventFast({
        nodeId: audioOutNode.id,
        kind: 0,
        channel: 0,
        note: 60,
        velocity: 100,
      }),
    RangeError,
  );
});

test('ManifoldPreparedProcessor drains SAB ring MIDI and SET_PARAM into Wasm during process()', async () => {
  const synth = createWavetableSynth();
  const project = JSON.parse(synth.toProjectJson());
  const midiNode = project.signal.nodes.find((n) => n.type === 'midi-input');
  const firstParam = project.signal.initialParameters[0];

  const { runtime, control, controlRing, parameterBank } = makePreparedRuntimeFixture(project);

  // Push every supported MIDI command through sendEventFast + one SET_PARAM via ring
  await runtime.sendEventFast({
    nodeId: midiNode.id,
    kind: 0,
    channel: 2,
    note: 60,
    velocity: 108,
  });
  await runtime.sendEventFast({ nodeId: midiNode.id, kind: 1, channel: 2, note: 60, velocity: 0 });
  await runtime.sendEventFast({ nodeId: midiNode.id, kind: 4, channel: 1, note: 74, velocity: 99 });
  // Pitch bend: value14 = 12345 -> note(lsb) = 12345 & 0x7f = 57, velocity(msb) = (12345 >> 7) & 0x7f = 96
  await runtime.sendEventFast({ nodeId: midiNode.id, kind: 3, channel: 3, note: 57, velocity: 96 });
  await runtime.sendEventFast({ nodeId: midiNode.id, kind: 2, channel: 0, note: 0, velocity: 0 });
  assert.equal(controlRing.setParameter(firstParam.nodeId, firstParam.id, 0.42), true);

  const pushedEvents = [];
  const pushedParams = [];
  const Processor = loadPreparedProcessorClass((memory) => ({
    memory,
    manifold_version: () => 5,
    manifold_prepared_version: () => 5,
    manifold_prepared_allocate: () => 64,
    __tls_size: { value: 16 },
    __tls_align: { value: 16 },
    __wasm_init_tls: () => {},
    __stack_pointer: { value: 0 },
    manifold_prepared_event_push(
      handle,
      nodeId,
      offset,
      kind,
      channel,
      note,
      velocity,
      valueBits,
      frames,
    ) {
      pushedEvents.push({
        handle,
        nodeId,
        offset,
        kind,
        channel,
        note,
        velocity,
        valueBits,
        frames,
      });
      return 1;
    },
    manifold_prepared_parameter(handle, nodeId, id, value) {
      pushedParams.push({ handle, nodeId, id, value });
      return 1;
    },
    manifold_prepared_parameter_target(_handle, nodeId, id) {
      const hit = pushedParams.findLast((p) => p.nodeId === nodeId && p.id === id);
      return hit ? hit.value : 0;
    },
    manifold_prepared_process() {
      return 1;
    },
  }));
  const memory = new WebAssembly.Memory({ initial: 4 });
  const proc = new Processor({
    processorOptions: {
      module: {},
      memory,
      control: control.buffer,
      controlRing: controlRing.buffer,
    },
  });
  proc.active = {
    handle: 777,
    requestId: 1,
    input: new Float32Array(256 * 4),
    output: new Float32Array(256 * 2),
    inputBuses: [],
    outputBuses: [{ channels: 2 }],
    nodes: [{ id: midiNode.id, type: 'midi', path: null }],
    parameters: project.signal.initialParameters.map(({ nodeId, id }) => ({ nodeId, id })),
    parameterControl: new Int32Array(parameterBank, 0, 1),
    parameterValues: new Float32Array(parameterBank, 4),
  };

  const outL = new Float32Array(128);
  const outR = new Float32Array(128);
  assert.equal(proc.process([], [[outL, outR]]), true);

  assert.equal(pushedEvents.length, 5);
  assert.deepEqual(pushedEvents[0], {
    handle: 777,
    nodeId: midiNode.id,
    offset: 0,
    kind: 0,
    channel: 2,
    note: 60,
    velocity: 108,
    valueBits: 0,
    frames: 128,
  });
  assert.deepEqual(pushedEvents[1], {
    handle: 777,
    nodeId: midiNode.id,
    offset: 0,
    kind: 1,
    channel: 2,
    note: 60,
    velocity: 0,
    valueBits: 0,
    frames: 128,
  });
  assert.deepEqual(pushedEvents[2], {
    handle: 777,
    nodeId: midiNode.id,
    offset: 0,
    kind: 4,
    channel: 1,
    note: 74,
    velocity: 99,
    valueBits: 0,
    frames: 128,
  });
  assert.deepEqual(pushedEvents[3], {
    handle: 777,
    nodeId: midiNode.id,
    offset: 0,
    kind: 3,
    channel: 3,
    note: 57,
    velocity: 96,
    valueBits: 0,
    frames: 128,
  });
  assert.deepEqual(pushedEvents[4], {
    handle: 777,
    nodeId: midiNode.id,
    offset: 0,
    kind: 2,
    channel: 0,
    note: 0,
    velocity: 0,
    valueBits: 0,
    frames: 128,
  });

  assert.equal(pushedParams.length, 1);
  assert.equal(pushedParams[0].nodeId, firstParam.nodeId);
  assert.equal(pushedParams[0].id, firstParam.id);
  assert.ok(Math.abs(pushedParams[0].value - 0.42) < 1e-5);

  // Ring counters and parameterBank publication must reflect drained items
  assert.equal(controlRing.readMeters().processedCount, 6);
  assert.equal(Atomics.load(control, 11), 5);
  assert.equal(Atomics.load(control, 12), 5);
  assert.equal(Atomics.load(new Int32Array(parameterBank, 0, 1), 0), 1);
});
