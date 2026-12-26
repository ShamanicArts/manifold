import assert from 'node:assert/strict';
import fs from 'node:fs';
import { describe, it } from 'node:test';
import vm from 'node:vm';
import { createExternalNodeBridge } from '../../packages/manifold/wasm-bridge.js';

const PREPARED_PROCESSOR_SRC = fs.readFileSync(
  new URL('../../packages/manifold/prepared-processor.js', import.meta.url),
  'utf8',
);
const PREPARED_COMPILER_SRC = fs.readFileSync(
  new URL('../../packages/manifold/prepared-compiler.js', import.meta.url),
  'utf8',
);
const WORKLET_PROCESSOR_SRC = fs.readFileSync(
  new URL('../../packages/manifold/runtime/worklet-processor.js', import.meta.url),
  'utf8',
);

/**
 * Create an in-memory mock `manifold-node-v1` Wasm pack module that records
 * every call in exact order and scales L/R audio by accumulated param sums.
 */
function createMockPackModule({ withStereo = true } = {}) {
  const memory = new WebAssembly.Memory({ initial: 2 });
  const f32 = new Float32Array(memory.buffer);
  const events = [];
  const instances = new Map();
  let nextLocal = 1;
  const BUF_OFFSET = 256;
  const STRIDE = 4096;

  const mod = {
    memory,
    manifold_node_abi_version: () => 1,
    manifold_node_manifest_len: () => 0,
    manifold_node_manifest_copy: () => 0,
    manifold_node_buffer: () => BUF_OFFSET,
    manifold_node_create: () => {
      const id = nextLocal++;
      const base = 4096 + id * STRIDE;
      instances.set(id, {
        inL: base,
        inR: base + 512,
        outL: base + 1024,
        outR: base + 1536,
        gainsL: new Float32Array(16),
        gainsR: new Float32Array(16),
        destroyed: false,
      });
      events.push(['create', id]);
      return id;
    },
    manifold_node_destroy: (local) => {
      const inst = instances.get(local);
      if (inst) {
        inst.destroyed = true;
        instances.delete(local);
      }
      events.push(['destroy', local]);
    },
    manifold_node_input_ptr: (local, _port, ch) => {
      const inst = instances.get(local);
      return inst ? (ch === 0 ? inst.inL : inst.inR) : 0;
    },
    manifold_node_output_ptr: (local, _port, ch) => {
      const inst = instances.get(local);
      return inst ? (ch === 0 ? inst.outL : inst.outR) : 0;
    },
    manifold_node_set_parameter: (local, id, val) => {
      const inst = instances.get(local);
      if (!inst || id >= 16) return 0;
      inst.gainsL[id] = val;
      inst.gainsR[id] = val;
      events.push(['mono', local, id, Math.fround(val)]);
      return 1;
    },
    manifold_node_parameter_target: (local, id) => {
      const inst = instances.get(local);
      return inst && id < 16 ? inst.gainsL[id] : Number.NaN;
    },
    manifold_node_send_event: (local, kind, a, b, c, val) => {
      events.push(['event', local, kind, a, b, c, val]);
    },
    manifold_node_reset: (local) => {
      events.push(['reset', local]);
    },
    manifold_node_meter: (local, band) => {
      const inst = instances.get(local);
      return inst ? (inst.gainsL[band] ?? 0) : Number.NaN;
    },
    manifold_node_latency: () => 15,
    manifold_node_set_quality_tier: (tier) => {
      events.push(['tier', tier]);
    },
    manifold_node_set_transport: (playing, tempo) => {
      events.push(['transport', playing, tempo]);
    },
    manifold_node_process: (local, frames) => {
      const inst = instances.get(local);
      if (!inst) return;
      events.push(['process', local, frames]);
      let sumL = 0;
      let sumR = 0;
      for (let i = 0; i < 16; i++) {
        sumL += inst.gainsL[i];
        sumR += inst.gainsR[i];
      }
      const inLIdx = inst.inL >>> 2;
      const inRIdx = inst.inR >>> 2;
      const outLIdx = inst.outL >>> 2;
      const outRIdx = inst.outR >>> 2;
      for (let i = 0; i < frames; i++) {
        f32[outLIdx + i] = f32[inLIdx + i] * sumL;
        f32[outRIdx + i] = f32[inRIdx + i] * sumR;
      }
    },
  };

  if (withStereo) {
    mod.manifold_node_set_parameter_stereo = (local, id, left, right) => {
      const inst = instances.get(local);
      if (!inst || id >= 16) return 0;
      inst.gainsL[id] = left;
      inst.gainsR[id] = right;
      events.push(['stereo', local, id, Math.fround(left), Math.fround(right)]);
      return 1;
    };
  }

  return { mod, events, instances };
}

/** Write a packed `PendingParam[]` array (16 bytes per entry) into core linear memory. */
function writeParamBatch(memory, byteOffset, entries) {
  const u32 = new Uint32Array(memory.buffer);
  const f32 = new Float32Array(memory.buffer);
  const base = byteOffset >>> 2;
  for (let i = 0; i < entries.length; i++) {
    const { id, stereo = false, left, right = left } = entries[i];
    const off = base + (i << 2);
    u32[off] = id >>> 0;
    u32[off + 1] = stereo ? 1 : 0;
    f32[off + 2] = left;
    f32[off + 3] = right;
  }
  return byteOffset;
}

/** Stage planar stereo in/out buffers and pointer tables in core linear memory. */
function stageCoreAudio(memory, frames, inLVal, inRVal) {
  const u32 = new Uint32Array(memory.buffer);
  const f32 = new Float32Array(memory.buffer);
  const inPtrs = 1024;
  const outPtrs = 1088;
  const inL = 2048;
  const inR = 2048 + frames * 4;
  const outL = 4096;
  const outR = 4096 + frames * 4;
  u32[inPtrs >>> 2] = inL;
  u32[(inPtrs >>> 2) + 1] = inR;
  u32[outPtrs >>> 2] = outL;
  u32[(outPtrs >>> 2) + 1] = outR;
  f32.fill(inLVal, inL >>> 2, (inL >>> 2) + frames);
  f32.fill(inRVal, inR >>> 2, (inR >>> 2) + frames);
  f32.fill(0, outL >>> 2, (outL >>> 2) + frames);
  f32.fill(0, outR >>> 2, (outR >>> 2) + frames);
  return {
    inPtrs,
    outPtrs,
    readOut: () => [
      f32.slice(outL >>> 2, (outL >>> 2) + frames),
      f32.slice(outR >>> 2, (outR >>> 2) + frames),
    ],
  };
}

function loadPreparedNodeModulesClass() {
  const sandbox = {
    AudioWorkletProcessor: class {},
    registerProcessor: () => {},
    WebAssembly,
    SharedArrayBuffer,
    Float32Array,
    Float64Array,
    Int32Array,
    Uint32Array,
    Uint8Array,
    Uint16Array,
    performance,
    Date,
    Atomics,
    Math,
    Number,
    Array,
    Map,
    Set,
    Error,
    RangeError,
  };
  vm.runInNewContext(
    `${PREPARED_PROCESSOR_SRC}\nthis.__PreparedNodeModules = PreparedNodeModules;`,
    sandbox,
  );
  return sandbox.__PreparedNodeModules;
}

function loadWorkletBridgeFactory() {
  const sandbox = {
    AudioWorkletProcessor: class {},
    registerProcessor: () => {},
    TextEncoder,
    TextDecoder,
    WebAssembly,
    Float32Array,
    Float64Array,
    Int32Array,
    Uint32Array,
    Uint8Array,
    Uint16Array,
    Map,
    Set,
    Math,
    Number,
    Array,
    Error,
    Object,
  };
  vm.runInNewContext(
    `${WORKLET_PROCESSOR_SRC}\nthis.__createExternalNodeBridge = createExternalNodeBridge;`,
    sandbox,
  );
  return sandbox.__createExternalNodeBridge;
}

describe('PC-068: Dense slotArray & batched ext_process_with_params across all JS Wasm bridges', () => {
  it('PreparedNodeModules uses dense flat slotArray with cached fn refs, slot lifecycle, and 1-crossing batched dispatch', () => {
    const PreparedNodeModules = loadPreparedNodeModulesClass();
    const coreMem = new WebAssembly.Memory({ initial: 2 });
    const nm = new PreparedNodeModules();
    nm.bind(coreMem);

    // Must use dense slotArray (NOT Map).
    assert.ok(Array.isArray(nm.slotArray), 'PreparedNodeModules must use dense slotArray');
    assert.ok(
      !(nm.slots instanceof Map),
      'PreparedNodeModules must not keep legacy Map this.slots',
    );

    const { mod, events, instances } = createMockPackModule({ withStereo: true });
    nm.modules[0] = { exports: mod, buffer: null, f32: null, u8: null, u32: null };

    const enc = new TextEncoder();
    const makeRecord = (handle) => ({
      handle,
      module: 0,
      typeId: 'acme/mock',
      typeBytes: enc.encode('acme/mock'),
      configBytes: enc.encode('{}'),
      sampleRate: 48000,
      maxFrames: 128,
      inputs: ['audio'],
      outputs: ['audio'],
      ops: [],
    });

    // Sparse handle creation grows slotArray densely with null holes (never sparse JS holes).
    nm.create(makeRecord(1));
    nm.create(makeRecord(4));
    assert.equal(nm.slotArray.length, 5);
    assert.equal(nm.slotArray[0], null);
    assert.equal(nm.slotArray[2], null);
    assert.equal(nm.slotArray[3], null);
    assert.ok(nm.slotArray[1] && nm.slotArray[4]);

    // Verify cached monomorphic direct function refs on slot objects.
    const slot4 = nm.slotArray[4];
    assert.equal(slot4.fnProcess, mod.manifold_node_process);
    assert.equal(slot4.fnSetParam, mod.manifold_node_set_parameter);
    assert.equal(slot4.fnSetParamStereo, mod.manifold_node_set_parameter_stereo);
    assert.equal(slot4.fnInPtr, mod.manifold_node_input_ptr);
    assert.equal(slot4.fnOutPtr, mod.manifold_node_output_ptr);
    assert.equal(slot4.fnSetTransport, mod.manifold_node_set_transport);
    assert.equal(slot4.fnSetQualityTier, mod.manifold_node_set_quality_tier);
    assert.equal(slot4.modMem, mod.memory);

    // Duplicate handle rejected cleanly.
    assert.throws(() => nm.create(makeRecord(4)), /Duplicate/);

    const imp = nm.imports();
    const frames = 16;
    const audio = stageCoreAudio(coreMem, frames, 1.0, 2.0);
    events.length = 0;

    // Batch 10 param updates (7 mono + 3 stereo) into ONE ext_process_with_params crossing!
    let bridgeCalls = 0;
    const batch = [
      { id: 0, left: 0.5 },
      { id: 1, left: 1.0 },
      { id: 2, left: 1.5 },
      { id: 3, left: 2.0 },
      { id: 4, left: 2.5 },
      { id: 5, left: 3.0 },
      { id: 6, left: 3.5 },
      { id: 7, stereo: true, left: 1.0, right: 2.0 },
      { id: 8, stereo: true, left: 0.5, right: 1.5 },
      { id: 9, stereo: true, left: 2.0, right: 4.0 },
    ];
    const paramPtr = writeParamBatch(coreMem, 8192, batch);
    bridgeCalls++;
    imp.ext_process_with_params(
      4,
      frames,
      audio.inPtrs,
      1,
      audio.outPtrs,
      1,
      paramPtr,
      batch.length,
    );

    assert.equal(bridgeCalls, 1, '10 param writes + process must cross bridge once');
    assert.equal(events.length, 11, '10 param writes + 1 process in exact order');
    assert.deepEqual(events[0], ['mono', slot4.local, 0, 0.5]);
    assert.deepEqual(events[6], ['mono', slot4.local, 6, 3.5]);
    assert.deepEqual(events[7], ['stereo', slot4.local, 7, 1.0, 2.0]);
    assert.deepEqual(events[9], ['stereo', slot4.local, 9, 2.0, 4.0]);
    assert.deepEqual(events[10], ['process', slot4.local, frames]);

    const [outL, outR] = audio.readOut();
    // sumL = 17.5 * inL(1.0) = 17.5, sumR = 21.5 * inR(2.0) = 43.0
    assert.ok(Math.abs(outL[0] - 17.5) < 1e-5, `expected 17.5, got ${outL[0]}`);
    assert.ok(Math.abs(outR[0] - 43.0) < 1e-5, `expected 43.0, got ${outR[0]}`);

    // Release slot 4, verify destroy + slot nulling + clean reuse on re-create + zero leaks on close.
    nm.release(4);
    assert.equal(nm.slotArray[4], null);
    assert.equal(instances.size, 1);
    nm.create(makeRecord(4));
    assert.ok(nm.slotArray[4] !== null);
    assert.equal(instances.size, 2);
    nm.close();
    assert.equal(
      instances.size,
      0,
      'close() must destroy all active node instances with zero leaks',
    );
    assert.equal(nm.slotArray.length, 1);
  });

  it('PreparedNodeModules falls back to mono average in ext_process_with_params for legacy packs without stereo setter', () => {
    const PreparedNodeModules = loadPreparedNodeModulesClass();
    const coreMem = new WebAssembly.Memory({ initial: 2 });
    const nm = new PreparedNodeModules();
    nm.bind(coreMem);

    const { mod, events } = createMockPackModule({ withStereo: false });
    nm.modules[0] = { exports: mod, buffer: null, f32: null, u8: null, u32: null };
    const enc = new TextEncoder();
    nm.create({
      handle: 1,
      module: 0,
      typeId: 'acme/legacy',
      typeBytes: enc.encode('acme/legacy'),
      configBytes: enc.encode('{}'),
      sampleRate: 48000,
      maxFrames: 128,
      inputs: ['audio'],
      outputs: ['audio'],
      ops: [],
    });

    const imp = nm.imports();
    const audio = stageCoreAudio(coreMem, 8, 1.0, 1.0);
    events.length = 0;
    const paramPtr = writeParamBatch(coreMem, 8192, [
      { id: 0, stereo: true, left: 2.0, right: 6.0 },
    ]);
    imp.ext_process_with_params(1, 8, audio.inPtrs, 1, audio.outPtrs, 1, paramPtr, 1);

    assert.deepEqual(events[0], ['mono', 1, 0, 4.0]);
    assert.deepEqual(events[1], ['process', 1, 8]);
    const [outL, outR] = audio.readOut();
    assert.ok(Math.abs(outL[0] - 4.0) < 1e-5);
    assert.ok(Math.abs(outR[0] - 4.0) < 1e-5);
  });

  for (const [label, createBridge] of [
    ['wasm-bridge.js', createExternalNodeBridge],
    ['runtime/worklet-processor.js', loadWorkletBridgeFactory()],
  ]) {
    it(`${label} delivers batched mono & stereo params via ext_process_with_params and reuses destroyed slots cleanly`, async () => {
      const coreMem = new WebAssembly.Memory({ initial: 2 });
      const bridge = createBridge();
      const enc = new TextEncoder();
      const manifest = {
        schemaVersion: 1,
        nodes: [
          {
            typeId: 'acme/mock-bridge',
            displayName: 'Mock',
            version: '0.1.0',
            inputs: [{ label: 'audio', signal: 'audio' }],
            outputs: [{ label: 'out', signal: 'audio' }],
            parameters: [],
          },
        ],
      };
      const manifestBytes = enc.encode(JSON.stringify(manifest));
      const { mod, events, instances } = createMockPackModule({ withStereo: true });
      mod.manifold_node_manifest_len = () => manifestBytes.length;
      mod.manifold_node_manifest_copy = (ptr) => {
        new Uint8Array(mod.memory.buffer, ptr, manifestBytes.length).set(manifestBytes);
        return manifestBytes.length;
      };

      const coreExports = {
        memory: coreMem,
        manifold_custom_buffer: () => 16384,
        manifold_register_external_node: () => 1,
      };
      bridge.bindCore(coreExports);

      // Register the mock pack via WebAssembly.instantiate stub so loadModule populates factories.
      const origInst = WebAssembly.instantiate;
      const origComp = WebAssembly.compile;
      WebAssembly.compile = async () => ({ __mock: true });
      WebAssembly.instantiate = async () => ({ instance: { exports: mod }, exports: mod });
      try {
        await bridge.loadModule(new Uint8Array([0, 97, 115, 109]));
      } finally {
        WebAssembly.instantiate = origInst;
        WebAssembly.compile = origComp;
      }

      const ext = bridge.imports.manifold_ext;
      const typeBytes = enc.encode('acme/mock-bridge');
      const cfgBytes = enc.encode('{}');
      new Uint8Array(coreMem.buffer, 512, typeBytes.length).set(typeBytes);
      new Uint8Array(coreMem.buffer, 512 + typeBytes.length, cfgBytes.length).set(cfgBytes);

      const h1 = ext.ext_create(
        512,
        typeBytes.length,
        512 + typeBytes.length,
        cfgBytes.length,
        48000,
        128,
      );
      const h2 = ext.ext_create(
        512,
        typeBytes.length,
        512 + typeBytes.length,
        cfgBytes.length,
        48000,
        128,
      );
      assert.equal(h1, 1);
      assert.equal(h2, 2);

      // Destroy handle 1 and recreate -> dense slotArray reuses handle 1!
      ext.ext_destroy(h1);
      const h3 = ext.ext_create(
        512,
        typeBytes.length,
        512 + typeBytes.length,
        cfgBytes.length,
        48000,
        128,
      );
      assert.equal(h3, 1, 'destroyed slot must be reused cleanly');

      const audio = stageCoreAudio(coreMem, 16, 1.0, 1.0);
      events.length = 0;
      const paramPtr = writeParamBatch(coreMem, 8192, [
        { id: 0, left: 2.0 },
        { id: 1, stereo: true, left: 1.5, right: 4.5 },
      ]);
      ext.ext_process_with_params(h3, 16, audio.inPtrs, 1, audio.outPtrs, 1, paramPtr, 2);

      const [outL, outR] = audio.readOut();
      assert.ok(Math.abs(outL[0] - 3.5) < 1e-5, `${label}: expected L=3.5 got ${outL[0]}`);
      assert.ok(Math.abs(outR[0] - 6.5) < 1e-5, `${label}: expected R=6.5 got ${outR[0]}`);
      assert.equal(events.length, 3);
      assert.equal(events[0][0], 'mono');
      assert.equal(events[1][0], 'stereo');
      assert.equal(events[2][0], 'process');

      bridge.destroyAll();
      assert.equal(instances.size, 0, `${label}: destroyAll must leak zero instances`);
    });
  }

  it('prepared-compiler.js implements ext_process_with_params and records batched mono/stereo ops in order', () => {
    // Strip ESM imports so we can test extImports directly in a clean VM context.
    const body = PREPARED_COMPILER_SRC.replace(/^import[\s\S]*?;\n/gm, '');
    const coreMem = new WebAssembly.Memory({ initial: 2 });
    const sandbox = {
      self: {},
      postMessage: () => {},
      TextEncoder,
      TextDecoder,
      WebAssembly,
      Float32Array,
      Uint32Array,
      Uint8Array,
      Map,
      Set,
      WeakMap,
      performance,
      Error,
      JSON,
      PORT_CATALOG: {},
      NODE_RESOURCE: {},
      decodeSampleAsset: () => {},
      assertCustomMatch: () => {},
      getCustomNode: () => null,
      registerCustomManifest: () => {},
      validateCustomSpec: (x) => x,
      packNodeConfig: () => ({}),
      applyProjectModulation: () => {},
    };
    vm.runInNewContext(
      `${body}\nthis.__api = { extImports, nodeModules, externalTypes, externalSpecs, extRecords, setWasm: (w) => { wasm = w; } };`,
      sandbox,
    );
    const { extImports, nodeModules, externalTypes, externalSpecs, extRecords, setWasm } =
      sandbox.__api;
    setWasm({ memory: coreMem });

    const { mod, events } = createMockPackModule({ withStereo: true });
    nodeModules[0] = { exports: mod, manifest: { nodes: [] } };
    externalTypes.set('acme/compiler-mock', 0);
    externalSpecs.set('acme/compiler-mock', {
      typeId: 'acme/compiler-mock',
      inputs: [{ signal: 'audio' }],
      outputs: [{ signal: 'audio' }],
    });

    const enc = new TextEncoder();
    const tb = enc.encode('acme/compiler-mock');
    const cb = enc.encode('{}');
    new Uint8Array(coreMem.buffer, 512, tb.length).set(tb);
    new Uint8Array(coreMem.buffer, 512 + tb.length, cb.length).set(cb);
    const h = extImports.ext_create(512, tb.length, 512 + tb.length, cb.length, 48000, 128);
    assert.equal(h, 1);

    events.length = 0;
    const paramPtr = writeParamBatch(coreMem, 8192, [
      { id: 0, left: 1.25 },
      { id: 2, stereo: true, left: 0.5, right: 2.5 },
    ]);
    extImports.ext_process_with_params(h, 16, 0, 0, 0, 0, paramPtr, 2);

    // Compiler never invokes audio process, but DOES apply and record both batched ops!
    assert.deepEqual(events, [
      ['mono', 1, 0, 1.25],
      ['stereo', 1, 2, 0.5, 2.5],
    ]);
    const rec = extRecords.get(h).record;
    assert.deepEqual(
      Array.from(rec.ops, (op) => Array.from(op)),
      [
        [0, 0, 1.25],
        [5, 2, 0.5, 2.5],
      ],
    );
  });
});
