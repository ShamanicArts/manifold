import test from 'node:test';
import assert from 'node:assert/strict';
import { createExternalNodeBridge } from '../../packages/manifold/wasm-bridge.js';

function makeMockCore() {
  const memory = new WebAssembly.Memory({ initial: 4 });
  return { memory };
}

function makeMockPack({ abiStyle = 'rust', hasResourceBuffer = true } = {}) {
  const memory = new WebAssembly.Memory({ initial: 4 });
  const manifest = new TextEncoder().encode(
    JSON.stringify({
      abiVersion: 1,
      nodes: [
        {
          typeId: `test/${abiStyle}-${hasResourceBuffer ? 'buf' : 'nobuf'}`,
          inputs: [{ label: 'in', signal: 'audio' }],
          outputs: [{ label: 'out', signal: 'audio' }],
          parameters: [],
        },
      ],
    }),
  );
  const calls = { receive: [], command: [] };
  const mod = {
    memory,
    manifold_node_abi_version: () => 1,
    manifold_node_manifest_len: () => manifest.length,
    manifold_node_manifest_copy: (ptr, cap) => {
      const n = Math.min(manifest.length, cap);
      new Uint8Array(memory.buffer).set(manifest.subarray(0, n), ptr);
      return n;
    },
    manifold_node_buffer: (len) => (len > 65536 ? 0 : 1024),
    manifold_node_create: () => 42,
    manifold_node_destroy: () => {},
    manifold_node_input_ptr: (_h, _p, ch) => 4096 + ch * 512,
    manifold_node_output_ptr: (_h, _p, ch) => 8192 + ch * 512,
    manifold_node_process: () => 1,
    manifold_node_set_parameter: () => 1,
    manifold_node_parameter_target: () => 0,
    manifold_node_reset: () => {},
  };
  if (hasResourceBuffer) {
    mod.manifold_node_resource_buffer = (len) => (len > 16384 ? 0 : 16384);
  }
  if (abiStyle === 'blood') {
    // 7-arg Blood C ABI receive_resource & 4-arg apply_command
    mod.manifold_node_receive_resource = (h, slot, kind, metaPtr, metaLen, dataPtr, dataLen) => {
      const f32 = new Float32Array(memory.buffer);
      const meta = Array.from(f32.subarray(metaPtr >>> 2, (metaPtr >>> 2) + metaLen));
      const data = Array.from(f32.subarray(dataPtr >>> 2, (dataPtr >>> 2) + dataLen));
      calls.receive.push({ h, slot, kind, meta, data });
      return 1;
    };
    mod.manifold_node_apply_command = (h, opcode, argsPtr, argsLen) => {
      const f32 = new Float32Array(memory.buffer);
      const args = Array.from(f32.subarray(argsPtr >>> 2, (argsPtr >>> 2) + argsLen));
      calls.command.push({ h, opcode, args });
      return 1;
    };
  } else {
    // 5-arg Rust Wasm staged ABI & 3-arg apply_command
    mod.manifold_node_receive_resource = (h, slot, kind, metaLen, dataLen) => {
      const f32 = new Float32Array(memory.buffer);
      const base = 16384 >>> 2;
      const meta = Array.from(f32.subarray(base, base + metaLen));
      const data = Array.from(f32.subarray(base + metaLen, base + metaLen + dataLen));
      calls.receive.push({ h, slot, kind, meta, data });
      return 1;
    };
    mod.manifold_node_apply_command = (h, opcode, argsLen) => {
      const f32 = new Float32Array(memory.buffer);
      const base = 16384 >>> 2;
      const args = Array.from(f32.subarray(base, base + argsLen));
      calls.command.push({ h, opcode, args });
      return 1;
    };
  }
  return { mod, calls };
}

test('wasm-bridge handles 7-arg Blood receive_resource/apply_command and missing resource_buffer cleanly', () => {
  const bridge = createExternalNodeBridge();
  const core = makeMockCore();
  bridge.attachCore(core);

  const blood = makeMockPack({ abiStyle: 'blood', hasResourceBuffer: true });
  const rust = makeMockPack({ abiStyle: 'rust', hasResourceBuffer: true });
  const legacy = makeMockPack({ abiStyle: 'blood', hasResourceBuffer: false });

  bridge.registerExports(blood.mod);
  bridge.registerExports(rust.mod);
  bridge.registerExports(legacy.mod);

  const coreU8 = new Uint8Array(core.memory.buffer);
  const coreF32 = new Float32Array(core.memory.buffer);
  const enc = new TextEncoder();

  function createHandle(typeId) {
    const tb = enc.encode(typeId);
    const cb = enc.encode('{}');
    coreU8.set(tb, 256);
    coreU8.set(cb, 512);
    return bridge.imports.manifold_ext.ext_create(256, tb.length, 512, cb.length, 48000, 128);
  }

  const hBlood = createHandle('test/blood-buf');
  const hRust = createHandle('test/rust-buf');
  const hLegacy = createHandle('test/blood-nobuf');
  assert.ok(hBlood > 0 && hRust > 0 && hLegacy > 0);

  // Stage meta=[48000, 2] at offset 2048 and data=[0.25, -0.5, 0.75] at offset 2080
  coreF32.set([48000, 2], 2048 >>> 2);
  coreF32.set([0.25, -0.5, 0.75], 2080 >>> 2);

  assert.equal(bridge.imports.manifold_ext.ext_receive_resource(hBlood, 0, 7, 2048, 2, 2080, 3), 1);
  assert.deepEqual(blood.calls.receive[0], {
    h: 42,
    slot: 0,
    kind: 7,
    meta: [48000, 2],
    data: [0.25, -0.5, 0.75],
  });

  assert.equal(bridge.imports.manifold_ext.ext_apply_command(hBlood, 9, 2080, 3), 1);
  assert.deepEqual(blood.calls.command[0], {
    h: 42,
    opcode: 9,
    args: [0.25, -0.5, 0.75],
  });

  // Rust 5-arg / 3-arg still works identically
  assert.equal(bridge.imports.manifold_ext.ext_receive_resource(hRust, 1, 1, 2048, 2, 2080, 3), 1);
  assert.deepEqual(rust.calls.receive[0].data, [0.25, -0.5, 0.75]);

  // Legacy module missing manifold_node_resource_buffer must return 0, never throw TypeError
  assert.doesNotThrow(() => {
    assert.equal(bridge.imports.manifold_ext.ext_receive_resource(hLegacy, 0, 7, 2048, 2, 2080, 3), 0);
    assert.equal(bridge.imports.manifold_ext.ext_apply_command(hLegacy, 9, 2080, 3), 0);
  });
});
