import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs/promises';
import {
  SAB_CMD,
  attachSharedControlRing,
  createSharedControlRing,
} from '../../packages/manifold/sab-ring.js';
import { PORT_CATALOG } from '../../packages/manifold/catalog.generated.js';

test('SharedArrayBuffer SPSC ring delivers 50k zero-alloc param, MIDI, and meter updates cleanly', () => {
  const ring = createSharedControlRing(512);
  assert.ok(ring && ring.buffer instanceof SharedArrayBuffer);
  const reader = attachSharedControlRing(ring.buffer);

  let paramsSeen = 0;
  let notesSeen = 0;
  let lastParamVal = 0;
  const totalBatches = 200;
  const perBatch = 250; // 50,000 messages total

  for (let b = 0; b < totalBatches; b++) {
    for (let i = 0; i < perBatch; i++) {
      if (i % 5 === 0) {
        assert.equal(ring.noteOn(4, 1, 60 + (i % 12), 110), true);
      } else {
        assert.equal(ring.setParameter(6, 1, (b * perBatch + i) * 0.001), true);
      }
    }
    const drained = reader.drain((cmd, _node, _a1, a2) => {
      if (cmd === SAB_CMD.SET_PARAM) {
        paramsSeen++;
        lastParamVal = a2;
      } else if (cmd === SAB_CMD.NOTE_ON) {
        notesSeen++;
      }
    });
    assert.equal(drained, perBatch);
  }

  reader.writeMeters(0.25, 0.75, 276);
  const meters = ring.readMeters();
  assert.equal(paramsSeen + notesSeen, totalBatches * perBatch);
  assert.equal(meters.processedCount, totalBatches * perBatch);
  assert.equal(meters.droppedCount, 0);
  assert.ok(Math.abs(lastParamVal - 49.999) < 1e-3);
  assert.ok(Math.abs(meters.rms - 0.25) < 1e-6);
  assert.ok(Math.abs(meters.peak - 0.75) < 1e-6);
  assert.equal(meters.latencySamples, 276);
});

test('SharedArrayBuffer SPSC ring handles signed 32-bit index wrap cleanly', () => {
  const ring = createSharedControlRing(16);
  const words = new Int32Array(ring.buffer);
  // Park write & read pointers right before INT32_MAX to force signed wraparound.
  Atomics.store(words, 0, 0x7ffffffd);
  Atomics.store(words, 1, 0x7ffffffd);
  const reader = attachSharedControlRing(ring.buffer);

  for (let i = 0; i < 8; i++) {
    assert.equal(ring.noteOn(1, 0, 60 + i, 100), true);
  }
  const notes = [];
  const drained = reader.drain((cmd, _node, arg1) => {
    assert.equal(cmd, SAB_CMD.NOTE_ON);
    notes.push(arg1 & 0x7f);
  });
  assert.equal(drained, 8);
  assert.deepEqual(notes, [60, 61, 62, 63, 64, 65, 66, 67]);
});

test('AudioWorkletProcessor SAB ring drives real manifold.wasm manifold_event_push and renders note audio', async () => {
  // Load worklet-processor.js in a minimal AudioWorkletGlobalScope harness and drive REAL manifold.wasm.
  const prevAWP = globalThis.AudioWorkletProcessor;
  const prevReg = globalThis.registerProcessor;
  const prevFrame = globalThis.currentFrame;
  const prevRate = globalThis.sampleRate;
  let ProcessorClass = null;
  globalThis.AudioWorkletProcessor = class {
    constructor() {
      this.port = { onmessage: null, postMessage() {} };
    }
  };
  globalThis.registerProcessor = (_name, cls) => {
    ProcessorClass = cls;
  };
  globalThis.currentFrame = 0;
  globalThis.sampleRate = 48000;

  try {
    await import('../../packages/manifold/runtime/worklet-processor.js?sab-real-test');
    assert.ok(ProcessorClass, 'registerProcessor must capture ManifoldProjectProcessor');

    const wasmBytes = await fs.readFile(
      new URL('../../packages/manifold/runtime/manifold.wasm', import.meta.url),
    );
    const proc = new ProcessorClass();
    const replies = [];
    proc.port.postMessage = (msg) => replies.push(msg);

    await proc.port.onmessage({
      data: {
        type: 'init',
        wasmBytes: wasmBytes.buffer.slice(wasmBytes.byteOffset, wasmBytes.byteOffset + wasmBytes.byteLength),
        sampleRate: 48000,
        capacity: 128,
        graph: {
          nodes: [
            { id: 1, type: 'midi-input', code: PORT_CATALOG['midi-input'].code, a: 0, b: 0 },
            { id: 2, type: 'voice-synth', code: PORT_CATALOG['voice-synth'].code, a: 0, b: 0 },
            { id: 3, type: 'output', code: PORT_CATALOG.output.code, a: 0, b: 0 },
          ],
          connections: [
            { from: 1, to: 2, inputPort: 0 },
            { from: 2, to: 3, inputPort: 0 },
          ],
          initialParameters: [{ nodeId: 2, id: 5, value: 0.8 }],
        },
        nodeModules: [],
      },
    });
    assert.ok(
      replies.some((m) => m.type === 'ready'),
      `expected ready message, got: ${JSON.stringify(replies)}`,
    );

    const ring = createSharedControlRing(64);
    proc.port.onmessage({ data: { type: 'attach-sab', buffer: ring.buffer } });

    // Exercise ALL SAB commands against real Wasm exports (including MIDI -> manifold_event_push!).
    assert.equal(ring.setParameter(2, 5, 0.9), true);
    assert.equal(ring.noteOn(1, 0, 69, 120), true);
    assert.equal(ring.controlChange(1, 0, 1, 64), true);
    assert.equal(ring.pitchBend(1, 0, 8192), true);

    const outL = new Float32Array(128);
    const outR = new Float32Array(128);
    proc.process([], [[outL, outR]]);
    globalThis.currentFrame += 128;
    proc.process([], [[outL, outR]]);

    const meters = ring.readMeters();
    assert.equal(meters.processedCount, 4);
    assert.equal(meters.droppedCount, 0);
    assert.ok(meters.peak > 0.05, `expected audible note via SAB manifold_event_push, peak=${meters.peak}`);
    assert.equal(proc.parameterValues.get(2)?.get(5), Math.fround(0.9));

    assert.equal(ring.noteOff(1, 0, 69), true);
    assert.equal(ring.allNotesOff(1), true);
    proc.process([], [[outL, outR]]);
    assert.equal(ring.readMeters().processedCount, 6);

    // Regression: scheduled events across multiple blocks must shift pendingValue in lockstep.
    const pushedValues = [];
    const origEngine = proc.engine;
    const f32 = new Float32Array(1);
    const i32 = new Int32Array(f32.buffer);
    proc.engine = {
      manifold_event_push(nodeId, offset, kind, ch, note, vel, valBits) {
        i32[0] = valBits;
        pushedValues.push({ frame: globalThis.currentFrame + offset, val: f32[0] });
        return origEngine.manifold_event_push(nodeId, offset, kind, ch, note, vel, valBits);
      },
    };
    const baseFrame = globalThis.currentFrame;
    proc.queueEvent({ nodeId: 1, kind: 5, channel: 0, note: 60, frame: baseFrame + 10, value: 0.25 });
    proc.queueEvent({ nodeId: 1, kind: 5, channel: 0, note: 60, frame: baseFrame + 140, value: 0.5 });
    proc.queueEvent({ nodeId: 1, kind: 5, channel: 0, note: 60, frame: baseFrame + 280, value: 0.75 });
    proc.pushDueEvents(128);
    globalThis.currentFrame += 128;
    proc.pushDueEvents(128);
    globalThis.currentFrame += 128;
    proc.pushDueEvents(128);
    proc.engine = origEngine;
    assert.deepEqual(
      pushedValues.map((e) => e.val),
      [0.25, 0.5, 0.75],
    );
  } finally {
    globalThis.AudioWorkletProcessor = prevAWP;
    globalThis.registerProcessor = prevReg;
    globalThis.currentFrame = prevFrame;
    globalThis.sampleRate = prevRate;
  }
});
