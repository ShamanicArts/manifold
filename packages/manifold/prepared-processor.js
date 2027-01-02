const nowMs =
  typeof performance !== 'undefined' && typeof performance.now === 'function'
    ? () => performance.now()
    : () => Date.now();

function _readUleb128(bytes, pos) {
  let val = 0;
  let shift = 0;
  let i = pos;
  while (i < bytes.length) {
    const b = bytes[i++];
    val |= (b & 0x7f) << shift;
    if ((b & 0x80) === 0) break;
    shift += 7;
  }
  return [val >>> 0, i];
}

function _decodeAsciiUtf8(bytes) {
  let out = '';
  for (let i = 0; i < bytes.length; i++) out += String.fromCharCode(bytes[i]);
  return out;
}

function _patchKernelMemoryUnshared(bytes) {
  if (bytes.length < 8 || bytes[0] !== 0x00 || bytes[1] !== 0x61) return bytes;
  const out = bytes.slice();
  let pos = 8;
  while (pos < out.length) {
    const secId = out[pos++];
    const [secLen, secStart] = _readUleb128(out, pos);
    const secEnd = secStart + secLen;
    if (secId === 2) {
      let p = secStart;
      const [count, afterCount] = _readUleb128(out, p);
      p = afterCount;
      for (let i = 0; i < count && p < secEnd; i++) {
        const [modLen, pMod] = _readUleb128(out, p);
        const modName = _decodeAsciiUtf8(out.subarray(pMod, pMod + modLen));
        p = pMod + modLen;
        const [fieldLen, pField] = _readUleb128(out, p);
        const fieldName = _decodeAsciiUtf8(out.subarray(pField, pField + fieldLen));
        p = pField + fieldLen;
        const kind = out[p++];
        if (kind === 0x00) {
          [, p] = _readUleb128(out, p);
        } else if (kind === 0x01) {
          p += 1;
          const flags = out[p++];
          [, p] = _readUleb128(out, p);
          if (flags & 0x01) [, p] = _readUleb128(out, p);
        } else if (kind === 0x02) {
          const flagsPos = p;
          const flags = out[p++];
          [, p] = _readUleb128(out, p);
          if (flags & 0x01) [, p] = _readUleb128(out, p);
          if (modName === 'env' && fieldName === 'memory' && (flags & 0x02) !== 0) {
            out[flagsPos] = flags & ~0x02;
          }
        } else if (kind === 0x03) {
          p += 2;
        }
      }
      break;
    }
    pos = secEnd;
  }
  return out;
}

async function instantiateWorkletNodeModule(mod) {
  const declared = mod instanceof WebAssembly.Module ? WebAssembly.Module.imports(mod) : [];
  if (declared.length === 0) return WebAssembly.instantiate(mod, {});
  let exportsRef = null;
  const freeSlots = [];
  const needed = new Set(declared.map((e) => e.module));
  const importObj = {};
  if (needed.has('wasi_snapshot_preview1')) {
    const EBADF = 8;
    const ENOSYS = 52;
    const dv = () => new DataView(exportsRef.memory.buffer);
    const u8 = () => new Uint8Array(exportsRef.memory.buffer);
    importObj.wasi_snapshot_preview1 = {
      args_sizes_get(a, b) {
        const v = dv();
        v.setUint32(a, 0, true);
        v.setUint32(b, 0, true);
        return 0;
      },
      args_get: () => 0,
      environ_sizes_get(a, b) {
        const v = dv();
        v.setUint32(a, 0, true);
        v.setUint32(b, 0, true);
        return 0;
      },
      environ_get: () => 0,
      clock_res_get(_id, ptr) {
        dv().setBigUint64(ptr, 1_000_000n, true);
        return 0;
      },
      clock_time_get(_id, _p, ptr) {
        dv().setBigUint64(ptr, BigInt(Math.max(0, Math.round(nowMs() * 1_000_000))), true);
        return 0;
      },
      random_get(ptr, len) {
        const s = u8().subarray(ptr, ptr + len);
        for (let i = 0; i < s.length; i++) s[i] = (Math.random() * 256) | 0;
        return 0;
      },
      fd_close: () => 0,
      fd_fdstat_get: () => EBADF,
      fd_fdstat_set_flags: () => EBADF,
      fd_prestat_get: () => EBADF,
      fd_prestat_dir_name: () => EBADF,
      fd_read(_fd, _i, _l, n) {
        dv().setUint32(n, 0, true);
        return EBADF;
      },
      fd_seek: () => EBADF,
      fd_write(_fd, iovs, len, n) {
        const v = dv();
        let w = 0;
        for (let i = 0; i < len; i++) w += v.getUint32(iovs + i * 8 + 4, true);
        v.setUint32(n, w, true);
        return 0;
      },
      fd_filestat_get: () => EBADF,
      fd_readdir: () => EBADF,
      path_filestat_get: () => ENOSYS,
      path_open: () => ENOSYS,
      path_create_directory: () => ENOSYS,
      path_remove_directory: () => ENOSYS,
      path_unlink_file: () => ENOSYS,
      path_rename: () => ENOSYS,
      path_readlink: () => ENOSYS,
      path_symlink: () => ENOSYS,
      poll_oneoff: () => ENOSYS,
      sched_yield: () => 0,
      proc_exit(c) {
        throw new Error(`WASI exit ${c}`);
      },
    };
  }
  if (needed.has('manifold_jit')) {
    importObj.manifold_jit = {
      register_kernel(bytesPtr, bytesLen, envTablePtr, errPtr, errCap) {
        try {
          const memory = exportsRef.memory;
          const table = exportsRef.__indirect_function_table;
          const u8 = new Uint8Array(memory.buffer);
          const u32 = new Uint32Array(memory.buffer);
          const raw = u8.subarray(bytesPtr, bytesPtr + bytesLen);
          const isShared =
            typeof SharedArrayBuffer !== 'undefined' && memory.buffer instanceof SharedArrayBuffer;
          const bytes = isShared ? raw.slice() : _patchKernelMemoryUnshared(raw);
          const env = { memory };
          for (let i = envTablePtr >>> 2; u32[i] !== 0; i += 2) {
            let end = u32[i];
            while (end < u8.length && u8[end] !== 0) end++;
            env[_decodeAsciiUtf8(u8.subarray(u32[i], end))] = table.get(u32[i + 1]);
          }
          const kInst = new WebAssembly.Instance(new WebAssembly.Module(bytes), { env });
          const fn = kInst.exports.ydsp_kernel;
          if (typeof fn !== 'function') throw new Error('Missing ydsp_kernel export');
          const slot = freeSlots.length > 0 ? freeSlots.pop() : table.grow(1);
          table.set(slot, fn);
          return slot;
        } catch (err) {
          if (exportsRef?.memory && errPtr && errCap) {
            const msg = String(err?.message ?? err);
            const u8 = new Uint8Array(exportsRef.memory.buffer);
            const n = Math.min(errCap - 1, msg.length);
            for (let i = 0; i < n; i++) u8[errPtr + i] = msg.charCodeAt(i) & 0x7f;
            u8[errPtr + n] = 0;
          }
          return -1;
        }
      },
      free_kernel(slot) {
        const table = exportsRef?.__indirect_function_table;
        if (table && slot > 0 && slot < table.length) {
          table.set(slot, null);
          freeSlots.push(slot);
        }
      },
    };
  }
  const inst = await WebAssembly.instantiate(mod, importObj);
  exportsRef = inst.exports;
  if (typeof exportsRef._initialize === 'function') exportsRef._initialize();
  return inst;
}

// Audio-thread ownership of explicitly prepared Rust engines. No live graph
// construction or retirement here; node-module instantiation and resource
// allocation happen only in port.onmessage, never inside process().
const CAPACITY = 2048;

// This standalone worklet has no module imports. The host validates musical
// ranges too. Reject lossy conversions before queueing integer ABI words.
function validWirePayload({ kind, channel, note, velocity, value = 0 }) {
  if (!Number.isFinite(Math.fround(value)) || velocity < 0 || velocity > 0x7fffffff || channel < 0)
    return false;
  if (kind === 12)
    return (
      channel <= 0x7f0f &&
      (channel & 255) <= 15 &&
      [2, 5, 6].includes(note) &&
      (note === 2 ? Math.abs(value) <= 120 : value >= 0 && value <= 1)
    );
  if (channel > 15 || note < 0 || note > 127) return false;
  return (
    kind === 10 ||
    (kind === 9 && value >= 0 && value <= 1) ||
    (kind >= 0 && kind <= 5 && velocity <= 127)
  );
}

// Lock-free SAB telemetry layout (must match packages/manifold/sab-telemetry.js)
const TELEMETRY_HEADER_WORDS = 4;
const METER_SLOT_COUNT = 64;
const METER_MAX_BANDS = 32;
const METER_SLOT_HEADER_WORDS = 4;
const METER_SLOT_WORDS = METER_SLOT_HEADER_WORDS + METER_MAX_BANDS * 2;
const TAP_SLOT_COUNT = 4;
const TAP_MAX_FRAMES = 1024;
const TAP_META_FLOATS = 8;
const TAP_HALF_FLOATS = TAP_META_FLOATS + TAP_MAX_FRAMES * 2;
const TAP_SLOT_HEADER_WORDS = 4;
const TAP_SLOT_WORDS = TAP_SLOT_HEADER_WORDS + TAP_HALF_FLOATS * 2;
const MOD_MAX_SOURCES = 128;
const MOD_MAX_TARGETS = 256;
const MOD_HEADER_WORDS = 4;
const MOD_META_FLOATS = 4;
const MOD_HALF_FLOATS = MOD_META_FLOATS + MOD_MAX_SOURCES + MOD_MAX_TARGETS * 4;
const METER_BASE_WORD = TELEMETRY_HEADER_WORDS;
const TAP_BASE_WORD = METER_BASE_WORD + METER_SLOT_COUNT * METER_SLOT_WORDS;
const MOD_BASE_WORD = TAP_BASE_WORD + TAP_SLOT_COUNT * TAP_SLOT_WORDS;
const TELEMETRY_ACTIVE_WINDOW_BLOCKS = 180;
const TELEMETRY_PUBLISH_STRIDE = 4;

// PC-061: Rolling-window CPU telemetry, hysteresis overload controller, and output sanitizer.
const CPU_WINDOW_SIZE = 32;
const OVERLOAD_TIER1_LOAD = 0.85;
const OVERLOAD_TIER2_LOAD = 0.98;
const OVERLOAD_RECOVERY_LOAD = 0.6;
const OVERLOAD_TIER1_BLOCKS = 8;
const OVERLOAD_TIER2_BLOCKS = 6;
const OVERLOAD_RECOVERY_MS = 750;
const OUTPUT_SANITIZE_LIMIT = 16.0;

// PC-064: QualityMode (0=auto, 1=studio, 2=live, 3=eco) and QualityTier (0=studio, 1=live, 2=eco).
const QUALITY_MODE_AUTO = 0;
const QUALITY_MODE_STUDIO = 1;
const QUALITY_MODE_LIVE = 2;
const QUALITY_MODE_ECO = 3;
const QUALITY_MODE_NAMES = ['auto', 'studio', 'live', 'eco'];

function normalizeQualityMode(mode) {
  if (typeof mode === 'number') {
    if (Number.isInteger(mode) && mode >= 0 && mode <= 3) return mode;
    throw new RangeError(`Invalid quality mode: ${mode}`);
  }
  if (typeof mode === 'string') {
    const idx = QUALITY_MODE_NAMES.indexOf(mode.trim().toLowerCase());
    if (idx >= 0) return idx;
  }
  throw new RangeError(`Invalid quality mode: ${mode}`);
}

/** Zero non-finite samples (NaN / ±Infinity) and clamp extreme finite runaways to ±16.0. */
function sanitizeOutputSample(sample) {
  if (sample >= -OUTPUT_SANITIZE_LIMIT && sample <= OUTPUT_SANITIZE_LIMIT) return sample;
  if (sample > OUTPUT_SANITIZE_LIMIT && sample !== Infinity) return OUTPUT_SANITIZE_LIMIT;
  if (sample < -OUTPUT_SANITIZE_LIMIT && sample !== -Infinity) return -OUTPUT_SANITIZE_LIMIT;
  return 0.0;
}

let multiMemModuleUnshared = undefined;
let multiMemModuleShared = undefined;
function makeMultiMemCopier(coreMem, modMem) {
  if (!coreMem || !modMem) return null;
  const isShared =
    typeof SharedArrayBuffer !== 'undefined' && coreMem.buffer instanceof SharedArrayBuffer;
  let mod = isShared ? multiMemModuleShared : multiMemModuleUnshared;
  if (mod === undefined) {
    try {
      // m0 is core memory (shared: flags=0x03 min=1 max=65536; unshared: flags=0x00 min=1),
      // m1 is the dynamic manifold-node-v1 pack memory (unshared: flags=0x00 min=1).
      const bytes = isShared
        ? new Uint8Array([
            0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00, 0x01, 0x07, 0x01, 0x60, 0x03, 0x7f,
            0x7f, 0x7f, 0x00, 0x02, 0x18, 0x02, 0x03, 0x65, 0x6e, 0x76, 0x02, 0x6d, 0x30, 0x02,
            0x03, 0x01, 0x80, 0x80, 0x04, 0x03, 0x65, 0x6e, 0x76, 0x02, 0x6d, 0x31, 0x02, 0x00,
            0x01, 0x03, 0x03, 0x02, 0x00, 0x00, 0x07, 0x0d, 0x02, 0x03, 0x63, 0x30, 0x31, 0x00,
            0x00, 0x03, 0x63, 0x31, 0x30, 0x00, 0x01, 0x0a, 0x1b, 0x02, 0x0c, 0x00, 0x20, 0x00,
            0x20, 0x01, 0x20, 0x02, 0xfc, 0x0a, 0x01, 0x00, 0x0b, 0x0c, 0x00, 0x20, 0x00, 0x20,
            0x01, 0x20, 0x02, 0xfc, 0x0a, 0x00, 0x01, 0x0b,
          ])
        : new Uint8Array([
            0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00, 0x01, 0x07, 0x01, 0x60, 0x03, 0x7f,
            0x7f, 0x7f, 0x00, 0x02, 0x15, 0x02, 0x03, 0x65, 0x6e, 0x76, 0x02, 0x6d, 0x30, 0x02,
            0x00, 0x01, 0x03, 0x65, 0x6e, 0x76, 0x02, 0x6d, 0x31, 0x02, 0x00, 0x01, 0x03, 0x03,
            0x02, 0x00, 0x00, 0x07, 0x0d, 0x02, 0x03, 0x63, 0x30, 0x31, 0x00, 0x00, 0x03, 0x63,
            0x31, 0x30, 0x00, 0x01, 0x0a, 0x1b, 0x02, 0x0c, 0x00, 0x20, 0x00, 0x20, 0x01, 0x20,
            0x02, 0xfc, 0x0a, 0x01, 0x00, 0x0b, 0x0c, 0x00, 0x20, 0x00, 0x20, 0x01, 0x20, 0x02,
            0xfc, 0x0a, 0x00, 0x01, 0x0b,
          ]);
      mod = new WebAssembly.Module(bytes);
    } catch {
      mod = null;
    }
    if (isShared) multiMemModuleShared = mod;
    else multiMemModuleUnshared = mod;
  }
  if (!mod) return null;
  try {
    return new WebAssembly.Instance(mod, { env: { m0: coreMem, m1: modMem } }).exports;
  } catch {
    return null;
  }
}

// Audio-owner side of dynamic `manifold-node-v1` modules. Module instances and
// node instances are created only in port.onmessage (load-modules / publish),
// from records the compiler Worker prepared. ext_process copies planar blocks
// with plain index loops over cached views: no closures, views or Rust heap.
class PreparedNodeModules {
  constructor() {
    this.core = null;
    this.coreBuffer = null;
    this.coreU32 = null;
    this.coreF32 = null;
    this.modules = [];
    // Dense 1-based flat slot table (index 0 unused): zero Map hashing on hot audio path.
    this.slotArray = [null];
    this.slotCount = 0;
    const self = this;
    this.slots = {
      get size() {
        return self.slotCount;
      },
      get(handle) {
        const s = self.slotArray[handle];
        return s ?? undefined;
      },
      has(handle) {
        return Boolean(self.slotArray[handle]);
      },
      *keys() {
        for (let i = 1; i < self.slotArray.length; i++) {
          if (self.slotArray[i]) yield i;
        }
      },
      *values() {
        for (let i = 1; i < self.slotArray.length; i++) {
          if (self.slotArray[i]) yield self.slotArray[i];
        }
      },
      *entries() {
        for (let i = 1; i < self.slotArray.length; i++) {
          if (self.slotArray[i]) yield [i, self.slotArray[i]];
        }
      },
      [Symbol.iterator]() {
        return this.entries();
      },
    };
  }
  bind(memory) {
    this.memory = memory;
  }
  syncCore() {
    const buffer = this.memory.buffer;
    if (buffer !== this.coreBuffer) {
      this.coreBuffer = buffer;
      this.coreU32 = new Uint32Array(buffer);
      this.coreF32 = new Float32Array(buffer);
    }
  }
  async load(index, { module, bytes }) {
    if (this.modules[index]) return;
    const mod = module ?? (await WebAssembly.compile(bytes));
    const inst = await instantiateWorkletNodeModule(mod);
    const exports = (inst.instance ?? inst).exports;
    if (exports.manifold_node_abi_version?.() !== 1)
      throw new Error('Incompatible Manifold node module ABI (expected manifold-node-v1)');
    this.modules[index] = { exports, buffer: null, f32: null, u8: null, u32: null };
  }
  views(entry) {
    const buffer = entry.exports.memory.buffer;
    if (buffer !== entry.buffer) {
      entry.buffer = buffer;
      entry.f32 = new Float32Array(buffer);
      entry.u8 = new Uint8Array(buffer);
      entry.u32 = new Uint32Array(buffer);
    }
    return entry;
  }
  /** Replay one compiler record into a fresh audio-owned node (off callback). */
  create(record) {
    const handle = record.handle >>> 0;
    if (!handle) throw new Error(`Invalid node module handle ${record.handle}`);
    if (handle < this.slotArray.length && this.slotArray[handle] !== null)
      throw new Error(`Duplicate node module handle ${handle}`);
    const entry = this.modules[record.module];
    if (!entry) throw new Error(`Node module ${record.module} is not loaded on the audio owner`);
    // Bytes were encoded by the compiler: worklet scopes need not expose TextEncoder.
    const mod = entry.exports;
    const typeBytes = record.typeBytes;
    const cfgBytes = record.configBytes;
    const ptr = mod.manifold_node_buffer(typeBytes.length + cfgBytes.length);
    if (!ptr) throw new Error('Node module buffer allocation failed');
    const { u8 } = this.views(entry);
    u8.set(typeBytes, ptr);
    u8.set(cfgBytes, ptr + typeBytes.length);
    const local = mod.manifold_node_create(
      ptr,
      typeBytes.length,
      ptr + typeBytes.length,
      cfgBytes.length,
      record.sampleRate,
      record.maxFrames,
    );
    if (!local) throw new Error(`Node module refused ${record.typeId}`);
    for (const op of record.ops) {
      if (op[0] === 0) mod.manifold_node_set_parameter(local, op[1], op[2]);
      else if (op[0] === 1) mod.manifold_node_reset(local);
      else if (op[0] === 2) mod.manifold_node_send_event(local, op[1], op[2], op[3], op[4], op[5]);
      else if (
        op[0] === 3 &&
        typeof mod.manifold_node_receive_resource === 'function' &&
        typeof mod.manifold_node_resource_buffer === 'function'
      ) {
        const [, slot, kind, meta, data] = op;
        const total = meta.length + data.length;
        const dst = mod.manifold_node_resource_buffer(total);
        if (total === 0 || dst) {
          if (total > 0) {
            const rf32 = new Float32Array(mod.memory.buffer, dst, total);
            if (meta.length) rf32.set(meta, 0);
            if (data.length) rf32.set(data, meta.length);
          }
          if (mod.manifold_node_receive_resource.length === 7) {
            mod.manifold_node_receive_resource(
              local,
              slot,
              kind,
              dst,
              meta.length,
              dst + meta.length * 4,
              data.length,
            );
          } else {
            mod.manifold_node_receive_resource(local, slot, kind, meta.length, data.length);
          }
        }
      } else if (
        op[0] === 4 &&
        typeof mod.manifold_node_apply_command === 'function' &&
        typeof mod.manifold_node_resource_buffer === 'function'
      ) {
        const [, opcode, args] = op;
        const dst = mod.manifold_node_resource_buffer(args.length);
        if (args.length === 0 || dst) {
          if (args.length) new Float32Array(mod.memory.buffer, dst, args.length).set(args);
          if (mod.manifold_node_apply_command.length === 4) {
            mod.manifold_node_apply_command(local, opcode, dst, args.length);
          } else {
            mod.manifold_node_apply_command(local, opcode, args.length);
          }
        }
      } else if (op[0] === 5) {
        if (typeof mod.manifold_node_set_parameter_stereo === 'function') {
          mod.manifold_node_set_parameter_stereo(local, op[1], op[2], op[3]);
        } else {
          mod.manifold_node_set_parameter(local, op[1], 0.5 * (op[2] + op[3]));
        }
      }
    }
    // Audio ports stage two planes; control ports stage one (same as wasm-bridge.js).
    const fnInPtr = mod.manifold_node_input_ptr;
    const fnOutPtr = mod.manifold_node_output_ptr;
    const ports = (signals, pointer) => {
      const indices = new Int32Array(signals.length * 2);
      for (let port = 0; port < signals.length; port++)
        for (let channel = 0; channel < 2; channel++) {
          const address =
            channel === 0 || signals[port] === 'audio' ? pointer(local, port, channel) : 0;
          indices[port * 2 + channel] = address ? address >>> 2 : -1;
        }
      return indices;
    };
    const signalKind = (signals) =>
      Uint8Array.from(signals, (s) => (s === 'partials' ? 1 : s === 'ambisonics' ? 2 : 0));
    const inIdx = ports(record.inputs, fnInPtr);
    const outIdx = ports(record.outputs, fnOutPtr);
    const inKind = signalKind(record.inputs);
    const outKind = signalKind(record.outputs);
    const fastStereo =
      record.inputs.length === 1 &&
      record.outputs.length === 1 &&
      inKind[0] === 0 &&
      outKind[0] === 0 &&
      inIdx[0] >= 0 &&
      inIdx[1] >= 0 &&
      outIdx[0] >= 0 &&
      outIdx[1] >= 0;
    while (this.slotArray.length <= handle) this.slotArray.push(null);
    this.slotArray[handle] = {
      entry,
      mod,
      modMem: mod.memory,
      local,
      copier: makeMultiMemCopier(this.memory, mod.memory),
      fnProcess: mod.manifold_node_process,
      fnSetInputMask:
        typeof mod.manifold_node_set_input_mask === 'function'
          ? mod.manifold_node_set_input_mask
          : null,
      lastInMask: -1,
      fnSetParam: mod.manifold_node_set_parameter,
      fnSetParamStereo:
        typeof mod.manifold_node_set_parameter_stereo === 'function'
          ? mod.manifold_node_set_parameter_stereo
          : null,
      fnParamTarget: mod.manifold_node_parameter_target,
      fnSendEvent: mod.manifold_node_send_event,
      fnDrainMidi:
        typeof mod.manifold_node_drain_midi === 'function' ? mod.manifold_node_drain_midi : null,
      fnMidiOutPtr:
        typeof mod.manifold_node_midi_out_ptr === 'function'
          ? mod.manifold_node_midi_out_ptr
          : null,
      fnMidiOutOffsetsPtr:
        typeof mod.manifold_node_midi_out_offsets_ptr === 'function'
          ? mod.manifold_node_midi_out_offsets_ptr
          : null,
      fnReset: mod.manifold_node_reset,
      fnMeter: mod.manifold_node_meter,
      fnLatency: typeof mod.manifold_node_latency === 'function' ? mod.manifold_node_latency : null,
      fnTail: typeof mod.manifold_node_tail === 'function' ? mod.manifold_node_tail : null,
      fnSetQualityTier:
        typeof mod.manifold_node_set_quality_tier === 'function'
          ? mod.manifold_node_set_quality_tier
          : null,
      fnSetTransport:
        typeof mod.manifold_node_set_transport === 'function'
          ? mod.manifold_node_set_transport
          : null,
      fnInPtr,
      fnOutPtr,
      inputs: record.inputs.length,
      outputs: record.outputs.length,
      inIdx,
      outIdx,
      inKind,
      outKind,
      fastStereo,
      inB0: fastStereo ? inIdx[0] << 2 : 0,
      inB1: fastStereo ? inIdx[1] << 2 : 0,
      outB0: fastStereo ? outIdx[0] << 2 : 0,
      outB1: fastStereo ? outIdx[1] << 2 : 0,
    };
    this.slotCount += 1;
  }
  release(handle) {
    const slot = this.slotArray[handle];
    if (!slot) return;
    slot.mod.manifold_node_destroy(slot.local);
    this.slotArray[handle] = null;
    this.slotCount = Math.max(0, this.slotCount - 1);
  }
  processSlot(slot, frames, inPtrs, inPorts, outPtrs, outPorts) {
    const addresses = this.coreU32;
    const inBase = inPtrs >>> 2;
    const outBase = outPtrs >>> 2;
    const copier = slot.copier;
    if (copier && slot.fastStereo && inPorts >= 1 && outPorts >= 1) {
      const bytes = frames << 2;
      const s0 = addresses[inBase];
      const s1 = addresses[inBase + 1];
      const inMask = s0 || s1 ? 1 : 0;
      if (slot.fnSetInputMask && inMask !== slot.lastInMask) {
        slot.fnSetInputMask(slot.local, inMask);
        slot.lastInMask = inMask;
      }
      if (s0) copier.c01(slot.inB0, s0, bytes);
      if (s1) copier.c01(slot.inB1, s1, bytes);
      slot.fnProcess(slot.local, frames);
      this.syncCore();
      const outAddresses = this.coreU32;
      const d0 = outAddresses[outBase];
      const d1 = outAddresses[outBase + 1];
      if (d0) copier.c10(d0, slot.outB0, bytes);
      if (d1) copier.c10(d1, slot.outB1, bytes);
      return;
    }
    const inCount = inPorts < slot.inputs ? inPorts : slot.inputs;
    const outCount = outPorts < slot.outputs ? outPorts : slot.outputs;
    let inMask = 0;
    if (copier) {
      for (let index = 0; index < inCount * 2; index++) {
        const source = addresses[inBase + index];
        const target = slot.inIdx[index];
        const kind = (index & 1) === 0 ? slot.inKind[index >> 1] : 0;
        const len = kind === 1 ? 131 : kind === 2 ? frames << 2 : frames;
        if (source) {
          inMask |= 1 << (index >> 1);
          if (target >= 0) copier.c01(target << 2, source, len << 2);
        }
      }
      if (slot.fnSetInputMask && inMask !== slot.lastInMask) {
        slot.fnSetInputMask(slot.local, inMask);
        slot.lastInMask = inMask;
      }
      slot.fnProcess(slot.local, frames);
      this.syncCore();
      const outAddresses = this.coreU32;
      for (let index = 0; index < outCount * 2; index++) {
        const target = outAddresses[outBase + index];
        const source = slot.outIdx[index];
        const kind = (index & 1) === 0 ? slot.outKind[index >> 1] : 0;
        const len = kind === 1 ? 131 : kind === 2 ? frames << 2 : frames;
        if (target && source >= 0) copier.c10(target, source << 2, len << 2);
      }
      return;
    }
    const entry = this.views(slot.entry);
    const core = this.coreF32;
    const local = entry.f32;
    for (let index = 0; index < inCount * 2; index++) {
      const source = addresses[inBase + index] >>> 2;
      const target = slot.inIdx[index];
      const kind = (index & 1) === 0 ? slot.inKind[index >> 1] : 0;
      const len = kind === 1 ? 131 : kind === 2 ? frames << 2 : frames;
      if (source) {
        inMask |= 1 << (index >> 1);
        if (target >= 0)
          for (let frame = 0; frame < len; frame++) local[target + frame] = core[source + frame];
      }
    }
    if (slot.fnSetInputMask && inMask !== slot.lastInMask) {
      slot.fnSetInputMask(slot.local, inMask);
      slot.lastInMask = inMask;
    }
    slot.fnProcess(slot.local, frames);
    this.syncCore();
    const afterCore = this.coreF32;
    const afterAddresses = this.coreU32;
    const after = this.views(slot.entry).f32;
    for (let index = 0; index < outCount * 2; index++) {
      const target = afterAddresses[outBase + index] >>> 2;
      const source = slot.outIdx[index];
      const kind = (index & 1) === 0 ? slot.outKind[index >> 1] : 0;
      const len = kind === 1 ? 131 : kind === 2 ? frames << 2 : frames;
      if (target && source >= 0)
        for (let frame = 0; frame < len; frame++) afterCore[target + frame] = after[source + frame];
    }
  }
  imports() {
    return {
      ext_create: () => 0, // Graph construction belongs to the compiler Worker.
      ext_destroy: () => {}, // Retirement belongs to the compiler Worker.
      ext_process: (handle, frames, inPtrs, inPorts, outPtrs, outPorts) => {
        const slot = this.slotArray[handle];
        if (!slot) return;
        this.syncCore();
        this.processSlot(slot, frames, inPtrs, inPorts, outPtrs, outPorts);
      },
      ext_process_with_params: (
        handle,
        frames,
        inPtrs,
        inPorts,
        outPtrs,
        outPorts,
        paramBufPtr,
        paramCount,
      ) => {
        const slot = this.slotArray[handle];
        if (!slot) return;
        this.syncCore();
        if (paramCount > 0 && paramBufPtr) {
          const u32 = this.coreU32;
          const f32 = this.coreF32;
          const base = paramBufPtr >>> 2;
          const local = slot.local;
          const fnMono = slot.fnSetParam;
          const fnStereo = slot.fnSetParamStereo;
          for (let i = 0; i < paramCount; i++) {
            const off = base + (i << 2);
            const id = u32[off];
            const flags = u32[off + 1];
            const left = f32[off + 2];
            if (flags === 1) {
              const right = f32[off + 3];
              if (fnStereo) fnStereo(local, id, left, right);
              else fnMono(local, id, 0.5 * (left + right));
            } else {
              fnMono(local, id, left);
            }
          }
        }
        this.processSlot(slot, frames, inPtrs, inPorts, outPtrs, outPorts);
      },
      ext_set_parameter: (handle, id, value) => {
        const slot = this.slotArray[handle];
        return slot ? slot.fnSetParam(slot.local, id, value) : 0;
      },
      ext_set_parameter_stereo: (handle, id, left, right) => {
        const slot = this.slotArray[handle];
        if (!slot) return 0;
        if (slot.fnSetParamStereo) {
          return slot.fnSetParamStereo(slot.local, id, left, right);
        }
        return slot.fnSetParam(slot.local, id, 0.5 * (left + right));
      },
      ext_parameter_target: (handle, id) => {
        const slot = this.slotArray[handle];
        return slot ? slot.fnParamTarget(slot.local, id) : Number.NaN;
      },
      ext_send_event: (handle, kind, a, b, c, value) => {
        const slot = this.slotArray[handle];
        if (slot) slot.fnSendEvent(slot.local, kind, a, b, c, value);
      },
      ext_drain_midi: (handle, outPtr, maxEvents, offsetsPtr) => {
        const slot = this.slotArray[handle];
        if (!slot || !slot.fnDrainMidi) return 0;
        const count = slot.fnDrainMidi(slot.local, maxEvents) >>> 0;
        if (!count || count > maxEvents) return 0;
        this.syncCore();
        const modU32 = this.views(slot.entry).u32;
        const src = slot.fnMidiOutPtr() >>> 2;
        const dst = outPtr >>> 2;
        const words = count * 6;
        for (let i = 0; i < words; i++) this.coreU32[dst + i] = modU32[src + i];
        if (offsetsPtr && slot.fnMidiOutOffsetsPtr) {
          const times = slot.fnMidiOutOffsetsPtr() >>> 2;
          const offsets = offsetsPtr >>> 2;
          if (times && times + count <= modU32.length) {
            for (let i = 0; i < count; i++) this.coreU32[offsets + i] = modU32[times + i];
          }
        }
        return count;
      },
      ext_reset: (handle) => {
        const slot = this.slotArray[handle];
        if (slot) slot.fnReset(slot.local);
      },
      ext_meter: (handle, band) => {
        const slot = this.slotArray[handle];
        return slot ? slot.fnMeter(slot.local, band) : Number.NaN;
      },
      ext_latency: (handle) => {
        const slot = this.slotArray[handle];
        return slot && slot.fnLatency ? slot.fnLatency(slot.local) >>> 0 : 0;
      },
      ext_tail: (handle) => {
        const slot = this.slotArray[handle];
        if (!slot) return 0;
        if (slot.fnTail) return slot.fnTail(slot.local) >>> 0;
        return slot.fnLatency ? slot.fnLatency(slot.local) >>> 0 : 0;
      },
      ext_set_quality_tier: (handle, tier) => {
        const slot = this.slotArray[handle];
        if (slot && slot.fnSetQualityTier) {
          slot.fnSetQualityTier(tier >>> 0);
        }
      },
      ext_set_transport: (handle, playing, tempoBpm, ppq, barStart, tsigNum, tsigDen, valid) => {
        const slot = this.slotArray[handle];
        if (slot && slot.fnSetTransport) {
          slot.fnSetTransport(playing, tempoBpm, ppq, barStart, tsigNum, tsigDen, valid);
        }
      },
      ext_receive_resource: (handle, slotId, kind, metaPtr, metaLen, dataPtr, dataLen) => {
        const slot = this.slotArray[handle];
        if (
          !slot ||
          typeof slot.mod.manifold_node_receive_resource !== 'function' ||
          typeof slot.mod.manifold_node_resource_buffer !== 'function'
        )
          return 0;
        const dst = slot.mod.manifold_node_resource_buffer(metaLen + dataLen);
        const total = metaLen + dataLen;
        if (total > 0 && !dst) return 0;
        this.syncCore();
        if (total > 0) {
          const modF32 = new Float32Array(slot.modMem.buffer, dst, total);
          const mBase = metaPtr >>> 2;
          const dBase = dataPtr >>> 2;
          for (let i = 0; i < metaLen; i++) modF32[i] = this.coreF32[mBase + i];
          for (let i = 0; i < dataLen; i++) modF32[metaLen + i] = this.coreF32[dBase + i];
        }
        if (slot.mod.manifold_node_receive_resource.length === 7) {
          return slot.mod.manifold_node_receive_resource(
            slot.local,
            slotId,
            kind,
            dst,
            metaLen,
            dst + metaLen * 4,
            dataLen,
          );
        }
        return slot.mod.manifold_node_receive_resource(slot.local, slotId, kind, metaLen, dataLen);
      },
      ext_apply_command: (handle, opcode, argsPtr, argsLen) => {
        const slot = this.slotArray[handle];
        if (
          !slot ||
          typeof slot.mod.manifold_node_apply_command !== 'function' ||
          typeof slot.mod.manifold_node_resource_buffer !== 'function'
        )
          return 0;
        const dst = slot.mod.manifold_node_resource_buffer(argsLen);
        if (argsLen > 0 && !dst) return 0;
        this.syncCore();
        if (argsLen > 0) {
          const modF32 = new Float32Array(slot.modMem.buffer, dst, argsLen);
          const aBase = argsPtr >>> 2;
          for (let i = 0; i < argsLen; i++) modF32[i] = this.coreF32[aBase + i];
        }
        if (slot.mod.manifold_node_apply_command.length === 4) {
          return slot.mod.manifold_node_apply_command(slot.local, opcode, dst, argsLen);
        }
        return slot.mod.manifold_node_apply_command(slot.local, opcode, argsLen);
      },
      ext_export_resource: (
        handle,
        slotId,
        kind,
        offset,
        metaPtr,
        metaCap,
        dataPtr,
        dataCap,
        outLensPtr,
      ) => {
        const slot = this.slotArray[handle];
        if (!slot || typeof slot.mod.manifold_node_export_resource !== 'function') return 0;
        if (
          slot.mod.manifold_node_export_resource(
            slot.local,
            slotId,
            kind,
            offset,
            metaCap,
            dataCap,
          ) !== 1
        )
          return 0;
        const metaLen = slot.mod.manifold_node_export_meta_len();
        const dataLen = slot.mod.manifold_node_export_data_len();
        this.syncCore();
        const srcBase = slot.mod.manifold_node_export_ptr() >>> 2;
        const modF32 = this.views(slot.entry).f32;
        if (metaCap > 0 && metaLen > 0) {
          const mBase = metaPtr >>> 2;
          const n = metaLen < metaCap ? metaLen : metaCap;
          for (let i = 0; i < n; i++) this.coreF32[mBase + i] = modF32[srcBase + i];
        }
        if (dataCap > 0 && dataLen > 0) {
          const dBase = dataPtr >>> 2;
          const n = dataLen < dataCap ? dataLen : dataCap;
          for (let i = 0; i < n; i++) this.coreF32[dBase + i] = modF32[srcBase + metaLen + i];
        }
        this.coreU32[outLensPtr >>> 2] = metaLen >>> 0;
        this.coreU32[(outLensPtr >>> 2) + 1] = dataLen >>> 0;
        return 1;
      },
      ext_transfer_state: (nextHandle, prevHandle, metaPtr, metaLen) => {
        const nextSlot = this.slotArray[nextHandle];
        const prevSlot = this.slotArray[prevHandle];
        if (
          !nextSlot ||
          !prevSlot ||
          nextSlot.mod !== prevSlot.mod ||
          typeof nextSlot.mod.manifold_node_transfer_state !== 'function'
        )
          return 0;
        if (metaLen > 0) {
          this.syncCore();
          const dst = nextSlot.mod.manifold_node_transfer_meta_ptr();
          if (!dst) return 0;
          const modF32 = this.views(nextSlot.entry).f32;
          const srcBase = metaPtr >>> 2;
          const dstBase = dst >>> 2;
          for (let i = 0; i < metaLen; i++) modF32[dstBase + i] = this.coreF32[srcBase + i];
        }
        return nextSlot.mod.manifold_node_transfer_state(nextSlot.local, prevSlot.local, metaLen);
      },
    };
  }
  close() {
    for (let handle = 1; handle < this.slotArray.length; handle++) {
      if (this.slotArray[handle]) this.release(handle);
    }
    this.slotArray.length = 1;
    this.modules = [];
  }
}

class ManifoldPreparedProcessor extends AudioWorkletProcessor {
  constructor(options) {
    super();
    this.closed = false;
    this.active = null;
    this.pending = null;
    this.inProcess = false;
    this.processAllocations = 0;
    this.processDeallocations = 0;
    this.memory = options.processorOptions.memory;
    this.memBuffer = null;
    this.memF32 = null;
    this.control = new Int32Array(options.processorOptions.control);
    const ringBuf = options.processorOptions.controlRing;
    this.ringWords = ringBuf ? new Int32Array(ringBuf) : null;
    this.ringMask = this.ringWords ? (this.ringWords[2] | 0) - 1 : 0;
    this.ringChangedScratch = new Int32Array(
      Math.max(16, this.ringWords ? this.ringWords[2] | 0 : 1024),
    );
    const telBuf = options.processorOptions.telemetry;
    this.telemetryI32 = telBuf ? new Int32Array(telBuf) : null;
    this.telemetryF32 = telBuf ? new Float32Array(telBuf) : null;
    this.telemetryTick = 0;
    this.ringScratchF32 = new Float32Array(1);
    this.ringScratchI32 = new Int32Array(this.ringScratchF32.buffer);
    this.transportF64 = new Float64Array(1);
    this.transportI32 = new Int32Array(this.transportF64.buffer);
    this.transport = {
      playing: false,
      tempoBpm: 120,
      ppq: 0,
      timeSigNum: 4,
      timeSigDen: 4,
      loopStart: 0,
      loopEnd: 16,
      loopEnabled: false,
      valid: false,
    };
    this.eventCapacity = 256;
    this.eventCount = 0;
    this.renderQuantum = 128;
    this.eventNodes = new Array(this.eventCapacity).fill(null);
    this.eventOffsets = new Uint32Array(this.eventCapacity);
    this.eventKinds = new Uint8Array(this.eventCapacity);
    this.eventChannels = new Uint16Array(this.eventCapacity);
    this.eventNotes = new Uint8Array(this.eventCapacity);
    this.eventVelocities = new Uint32Array(this.eventCapacity);
    this.eventValues = new Float32Array(this.eventCapacity);
    this.eventValueBits = new Int32Array(this.eventValues.buffer);
    this.swapMaxChannels = 64;
    this.lastOut = new Float32Array(this.swapMaxChannels);
    this.deglitchDelta = new Float32Array(this.swapMaxChannels);
    this.deglitchLen = 256;
    this.deglitchPos = 0;
    this.deglitchArmed = false;
    this.deglitchRamp = new Float32Array(this.deglitchLen);
    for (let i = 0; i < this.deglitchLen; i++) {
      this.deglitchRamp[i] = 0.5 * (1 + Math.cos((Math.PI * (i + 1)) / (this.deglitchLen + 1)));
    }
    this.cpuWindowMs = new Float64Array(CPU_WINDOW_SIZE);
    this.cpuWindowIndex = 0;
    this.cpuWindowCount = 0;
    this.overloadLevel = 0;
    this.overloadEvents = 0;
    this.overloadTier1Streak = 0;
    this.overloadTier2Streak = 0;
    this.overloadRecoveryStreak = 0;
    this.overloadManualTier = -1;
    this.qualityMode = QUALITY_MODE_AUTO;
    this.effectiveQualityTier = 0;
    this.nodeModules = new PreparedNodeModules();
    this.nodeModules.bind(this.memory);
    this.wasm = null;
    const initFromModule = (mod) => {
      const envImports = {
        memory: this.memory,
        manifold_allocation_probe: (kind) => {
          if (this.inProcess) {
            if (kind === 1) this.processAllocations++;
            else this.processDeallocations++;
          }
        },
      };
      const extImports = this.nodeModules.imports();
      this.wasm = new WebAssembly.Instance(mod, {
        env: envImports,
        './env': envImports,
        manifold_ext: extImports,
        './manifold_ext': extImports,
      }).exports;
      if (
        this.wasm.memory !== this.memory ||
        this.wasm.manifold_version?.() !== 5 ||
        this.wasm.manifold_prepared_version?.() !== 5
      )
        throw new Error('Incompatible shared prepared graph module');
      const tls = this.wasm.manifold_prepared_allocate(
        this.wasm.__tls_size.value,
        this.wasm.__tls_align.value,
      );
      if (!tls) throw new Error('Audio TLS allocation failed');
      this.wasm.__wasm_init_tls(tls);
      const stack = this.wasm.manifold_prepared_allocate(1048576, 16);
      if (!stack) throw new Error('Audio stack allocation failed');
      this.wasm.__stack_pointer.value = stack + 1048576;
    };
    const coreModule = options.processorOptions.module;
    const coreBytes = options.processorOptions.bytes;
    if (coreModule) {
      initFromModule(coreModule);
    }
    this.port.onmessage = async ({ data }) => {
      try {
        if (this.closed && data.type !== 'close') throw new Error('Prepared audio owner is closed');
        if (data.type === 'load-modules') {
          await Promise.all(data.modules.map((entry) => this.nodeModules.load(entry.index, entry)));
          this.port.postMessage({ type: 'modules-loaded', requestId: data.requestId });
        } else if (data.type === 'set-transport') {
          const t = this.transport;
          if (typeof data.playing === 'boolean') t.playing = data.playing;
          if (Number.isFinite(data.tempoBpm) && data.tempoBpm > 0) t.tempoBpm = data.tempoBpm;
          if (Number.isFinite(data.ppq)) t.ppq = Math.max(0, data.ppq);
          if (Number.isInteger(data.timeSigNum) && data.timeSigNum >= 1)
            t.timeSigNum = data.timeSigNum;
          if (Number.isInteger(data.timeSigDen) && data.timeSigDen >= 1)
            t.timeSigDen = data.timeSigDen;
          if (Number.isFinite(data.loopStart)) t.loopStart = Math.max(0, data.loopStart);
          if (Number.isFinite(data.loopEnd)) t.loopEnd = Math.max(0, data.loopEnd);
          if (typeof data.loopEnabled === 'boolean') t.loopEnabled = data.loopEnabled;
          t.valid = data.valid === undefined ? true : Boolean(data.valid);
          this.publishTransportTelemetry();
          if (data.requestId !== undefined) {
            this.port.postMessage({ type: 'transport-updated', requestId: data.requestId });
          }
        } else if (data.type === 'set-idle-sleep') {
          const on = data.enabled ? 1 : 0;
          if (this.active && typeof this.wasm.manifold_prepared_set_idle_sleep === 'function') {
            this.wasm.manifold_prepared_set_idle_sleep(this.active.handle, on);
          }
          if (this.pending && typeof this.wasm.manifold_prepared_set_idle_sleep === 'function') {
            this.wasm.manifold_prepared_set_idle_sleep(this.pending.handle, on);
          }
          if (data.requestId !== undefined) {
            this.port.postMessage({ type: 'idle-sleep-updated', requestId: data.requestId });
          }
        } else if (data.type === 'reset-cpu-telemetry') {
          this.resetCpuTelemetry();
          if (data.requestId !== undefined) {
            this.port.postMessage({ type: 'cpu-telemetry-reset', requestId: data.requestId });
          }
        } else if (data.type === 'set-overload-tier') {
          this.setOverloadTier(data.tier);
          if (data.requestId !== undefined) {
            this.port.postMessage({
              type: 'overload-tier-updated',
              requestId: data.requestId,
              tier: this.overloadLevel,
              manual: this.overloadManualTier >= 0,
            });
          }
        } else if (data.type === 'set-quality-mode') {
          const qualityState = this.setQualityMode(data.mode);
          if (data.requestId !== undefined) {
            this.port.postMessage({
              type: 'quality-mode-updated',
              requestId: data.requestId,
              ...qualityState,
            });
          }
        } else if (data.type === 'release-nodes') {
          for (const handle of data.handles) this.nodeModules.release(handle);
          this.port.postMessage({ type: 'nodes-released', requestId: data.requestId });
        } else if (data.type === 'publish') {
          if (this.pending) throw new Error('Another publication is pending');
          // Build this candidate's audio-owned node instances before it can be claimed.
          const created = [];
          try {
            for (const record of data.nodeInstances ?? []) {
              this.nodeModules.create(record);
              created.push(record.handle);
            }
          } catch (error) {
            for (const handle of created) this.nodeModules.release(handle);
            throw error;
          }
          const nodeByPathAndKind = new Map();
          const nodeByIdAndKind = new Map();
          for (let i = 0; i < data.nodes.length; i++) {
            const node = data.nodes[i];
            if (node.path !== null) {
              const key = `${node.type}\0${node.path}`;
              if (!nodeByPathAndKind.has(key)) nodeByPathAndKind.set(key, node);
            } else {
              const key = `${node.type}\0${node.id}`;
              if (!nodeByIdAndKind.has(key)) nodeByIdAndKind.set(key, node);
            }
          }
          const endpointByNodeParam = new Map();
          for (let i = 0; i < data.endpoints.length; i++) {
            const entry = data.endpoints[i];
            const key = entry.nodeId * 65536 + (entry.id & 0xffff);
            if (!endpointByNodeParam.has(key)) endpointByNodeParam.set(key, entry);
          }
          const paramIndexByNodeParam = new Map();
          for (let i = 0; i < data.parameters.length; i++) {
            const param = data.parameters[i];
            const key = param.nodeId * 65536 + (param.id & 0xffff);
            if (!paramIndexByNodeParam.has(key)) paramIndexByNodeParam.set(key, i);
          }
          this.pending = {
            ...data,
            nodeByPathAndKind,
            nodeByIdAndKind,
            endpointByNodeParam,
            paramIndexByNodeParam,
            input: new Float32Array(
              this.memory.buffer,
              data.inputPtr,
              CAPACITY * (data.io ? data.io.inputs.reduce((n, b) => n + b.channels, 0) : 4),
            ),
            output: new Float32Array(
              this.memory.buffer,
              data.outputPtr,
              CAPACITY *
                (data.io
                  ? Math.max(
                      2,
                      data.io.outputs.reduce((n, b) => n + b.channels, 0),
                    )
                  : 2),
            ),
            parameterControl: new Int32Array(data.parameterBank, 0, 1),
            parameterValues: new Float32Array(data.parameterBank, 4),
          };
          // Port handling is serialized with process(). A suspended host has
          // no callback to claim its candidate, so publish between calls here.
          if (data.allowIdle) this.publishPending();
        } else if (data.type === 'cancel-publication') {
          const cancelled = this.pending?.requestId === data.publicationId;
          if (cancelled) this.pending = null;
          this.port.postMessage({
            type: 'cancelled',
            requestId: data.requestId,
            cancelled,
            published: this.active?.requestId === data.publicationId,
          });
        } else if (data.type === 'parameter-batch') {
          const active = this.active;
          if (!active) throw new Error('Graph host is not ready');
          if (!Array.isArray(data.updates) || !data.updates.length)
            throw new Error('Invalid parameter batch');
          if (
            !(data.rollback instanceof SharedArrayBuffer) ||
            data.rollback.byteLength !== data.updates.length * Float32Array.BYTES_PER_ELEMENT
          )
            throw new Error('Invalid parameter rollback storage');
          const oldValues = new Float32Array(data.rollback);
          const resolved = new Array(data.updates.length);
          const seenKeys = new Set();
          const changedIndices = new Int32Array(data.updates.length);
          let changedIndexCount = 0;
          for (let index = 0; index < data.updates.length; index++) {
            const update = data.updates[index];
            const node = active.nodeByPathAndKind
              ? update.path !== null
                ? active.nodeByPathAndKind.get(`${update.kind}\0${update.path}`)
                : active.nodeByIdAndKind.get(`${update.kind}\0${update.nodeId}`)
              : active.nodes.find(
                  (n) =>
                    n.type === update.kind &&
                    (update.path !== null
                      ? n.path === update.path
                      : n.path === null && n.id === update.nodeId),
                );
            if (!node) throw new Error('Parameter instance no longer exists');
            const paramKey = node.id * 65536 + (update.id & 0xffff);
            const endpoint = active.endpointByNodeParam
              ? active.endpointByNodeParam.get(paramKey)
              : active.endpoints.find(
                  (entry) => entry.nodeId === node.id && entry.id === update.id,
                );
            let nextValue = update.value;
            if (endpoint && Number.isFinite(nextValue)) {
              const lowTol = Math.max(1e-6, Math.abs(endpoint.min) * 1e-6);
              const highTol = Math.max(1e-6, Math.abs(endpoint.max) * 1e-6);
              if (nextValue < endpoint.min && endpoint.min - nextValue <= lowTol)
                nextValue = endpoint.min;
              if (nextValue > endpoint.max && nextValue - endpoint.max <= highTol)
                nextValue = endpoint.max;
            }
            if (endpoint && (nextValue < endpoint.min || nextValue > endpoint.max))
              throw new Error('Value exceeds published parameter range');
            if (!Number.isFinite(nextValue) || seenKeys.has(paramKey))
              throw new Error('Invalid or duplicate parameter');
            seenKeys.add(paramKey);
            const old = this.wasm.manifold_prepared_parameter_target(
              active.handle,
              node.id,
              update.id,
            );
            if (!Number.isFinite(old)) throw new Error('Parameter target unavailable');
            oldValues[index] = old;
            resolved[index] = { ...update, value: nextValue, nodeId: node.id };
            const paramIdx = active.paramIndexByNodeParam?.get(paramKey);
            if (paramIdx !== undefined) {
              changedIndices[changedIndexCount++] = paramIdx;
            }
          }
          let changed = 0;
          for (let index = 0; index < resolved.length; index++) {
            const update = resolved[index];
            if (
              this.wasm.manifold_prepared_parameter(
                active.handle,
                update.nodeId,
                update.id,
                update.value,
              ) !== 1
            ) {
              for (let undo = 0; undo < changed; undo++) {
                const old = resolved[undo];
                this.wasm.manifold_prepared_parameter(
                  active.handle,
                  old.nodeId,
                  old.id,
                  oldValues[undo],
                );
              }
              throw new Error('Rust rejected parameter batch');
            }
            changed++;
          }
          if (changedIndexCount > 0 && changedIndexCount < active.parameters.length) {
            this.publishParametersIncremental(active, changedIndices, changedIndexCount);
          } else {
            this.publishParameters(active);
          }
          this.port.postMessage({ type: 'parameters-applied', requestId: data.requestId });
        } else if (data.type === 'events') {
          try {
            if (
              !this.active ||
              !Array.isArray(data.events) ||
              !data.events.length ||
              data.events.length > this.eventCapacity
            )
              throw new Error('Invalid event batch');
            const resolved = data.events.map((event) => {
              if (
                ![
                  event.nodeId,
                  event.kind,
                  event.channel,
                  event.note,
                  event.velocity,
                  event.offset,
                ].every(Number.isInteger) ||
                !Number.isFinite(event.value ?? 0) ||
                !validWirePayload(event) ||
                event.offset < 0 ||
                event.offset >= this.renderQuantum
              )
                throw new Error('Invalid next-block event');
              const node = this.resolveEventNode(event);
              if (
                !node ||
                this.wasm.manifold_prepared_accepts_events(this.active.handle, node.id) !== 1
              )
                throw new Error('Event instance no longer exists');
              return { ...event, node };
            });
            const stops = resolved.filter((event) => event.kind === 2);
            const cancelled = this.eventNodes
              .slice(0, this.eventCount)
              .filter((node) => stops.some((stop) => this.sameEventNode(node, stop.node))).length;
            if (this.eventCount - cancelled + resolved.length > this.eventCapacity)
              throw new Error('Prepared event queue is full');
            // Stop clears previously admitted future events for this instance.
            // The new atomic batch can explicitly schedule a subsequent onset.
            let retained = 0;
            for (let index = 0; index < this.eventCount; index++) {
              if (stops.some((stop) => this.sameEventNode(this.eventNodes[index], stop.node)))
                continue;
              this.copyEvent(retained++, index);
            }
            for (let index = retained; index < this.eventCount; index++)
              this.eventNodes[index] = null;
            this.eventCount = retained;
            for (const event of resolved) {
              let index = this.eventCount;
              while (index > 0 && this.eventOffsets[index - 1] > event.offset) {
                this.copyEvent(index, index - 1);
                index--;
              }
              this.eventNodes[index] = event.node;
              this.eventOffsets[index] = event.offset;
              this.eventKinds[index] = event.kind;
              this.eventChannels[index] = event.channel;
              this.eventNotes[index] = event.note;
              this.eventVelocities[index] = event.velocity;
              this.eventValues[index] = event.value ?? 0;
              this.eventCount++;
            }
            Atomics.add(this.control, 11, resolved.length);
            Atomics.add(this.control, 13, cancelled);
            Atomics.store(this.control, 15, this.eventCount);
            this.port.postMessage({
              type: 'events-admitted',
              requestId: data.requestId,
              admittedEvents: resolved.length,
              pendingEvents: this.eventCount,
              publicationId: this.active.requestId,
            });
          } catch (error) {
            Atomics.add(this.control, 14, Array.isArray(data.events) ? data.events.length : 1);
            throw error;
          }
        } else if (data.type === 'capture-start') {
          if (
            !this.active ||
            !Number.isSafeInteger(data.frames) ||
            data.frames < 1 ||
            data.frames > 0xffffffff
          ) {
            throw new Error('Capture window is busy, unavailable or exceeds prepared capacity');
          }
          const argPtr = this.wasm.manifold_prepared_command_args(this.active.handle, 1);
          if (!argPtr)
            throw new Error('Capture window is busy, unavailable or exceeds prepared capacity');
          new Float32Array(this.memory.buffer, argPtr, 1)[0] = data.frames;
          if (this.wasm.manifold_prepared_command(this.active.handle, data.nodeId, 2, 1) !== 1) {
            throw new Error('Capture window is busy, unavailable or exceeds prepared capacity');
          }
          this.port.postMessage({
            type: 'capture-start',
            requestId: data.requestId,
            publicationId: this.active.requestId,
          });
        } else if (['capture-step', 'capture-copy', 'capture-cancel'].includes(data.type)) {
          const active = this.active;
          if (!active || active.requestId !== data.publicationId)
            throw new Error('Graph changed during capture');
          if (data.type === 'capture-step') {
            if (this.wasm.manifold_prepared_command(active.handle, data.nodeId, 3, 0) !== 1) {
              throw new Error('Capture snapshot is unavailable');
            }
            const status = this.wasm.manifold_prepared_node_meter(active.handle, data.nodeId, 15);
            const ready = status === 2;
            const len = ready
              ? this.wasm.manifold_prepared_node_meter(active.handle, data.nodeId, 16)
              : 0;
            this.port.postMessage({
              type: 'capture-step',
              requestId: data.requestId,
              ready,
              frames: Number.isFinite(len) ? Math.round(len) : 0,
            });
          } else if (data.type === 'capture-copy') {
            if (
              !Number.isInteger(data.frames) ||
              data.frames < 1 ||
              data.frames > CAPACITY ||
              !Number.isInteger(data.offset) ||
              data.offset < 0 ||
              this.wasm.manifold_prepared_resource_export(
                active.handle,
                data.nodeId,
                1,
                1,
                data.offset,
                1,
                data.frames * 2,
              ) !== 1 ||
              this.wasm.manifold_prepared_resource_export_data_len(active.handle) !==
                data.frames * 2
            ) {
              throw new Error('Invalid capture snapshot chunk');
            }
            const metaLen = this.wasm.manifold_prepared_resource_export_meta_len(active.handle);
            const base =
              (this.wasm.manifold_prepared_resource_export_ptr(active.handle) >>> 2) + metaLen;
            const stereo = new Float32Array(this.memory.buffer).slice(base, base + data.frames * 2);
            this.port.postMessage({ type: 'capture-copy', requestId: data.requestId, stereo }, [
              stereo.buffer,
            ]);
          } else {
            this.wasm.manifold_prepared_command(active.handle, data.nodeId, 4, 0);
            this.port.postMessage({ type: 'capture-cancel', requestId: data.requestId });
          }
        } else if (data.type === 'capture-cursor') {
          if (!this.active) throw new Error('Graph host is not ready');
          const startOffset = this.wasm.manifold_prepared_node_meter(
            this.active.handle,
            data.nodeId,
            14,
          );
          const capacity = this.wasm.manifold_prepared_node_meter(
            this.active.handle,
            data.nodeId,
            13,
          );
          if (!Number.isFinite(startOffset) || !Number.isFinite(capacity) || capacity <= 0) {
            throw new Error('Target is not a retrospective capture');
          }
          this.port.postMessage({
            type: 'capture-cursor',
            requestId: data.requestId,
            startOffset: Math.round(startOffset),
            capacity: Math.round(capacity),
          });
        } else if (data.type === 'loop-info') {
          if (!this.active) throw new Error('Graph host is not ready');
          const frames = this.wasm.manifold_prepared_node_meter(
            this.active.handle,
            data.nodeId,
            11,
          );
          if (!Number.isFinite(frames))
            throw new Error('Stop recording and overdub before saving a loop');
          const revision = this.wasm.manifold_prepared_node_meter(
            this.active.handle,
            data.nodeId,
            12,
          );
          this.port.postMessage({
            type: 'loop-info',
            requestId: data.requestId,
            publicationId: this.active.requestId,
            frames: Math.round(frames),
            revision: Math.round(revision),
          });
        } else if (data.type === 'loop-copy') {
          const active = this.active;
          const rev = active
            ? this.wasm.manifold_prepared_node_meter(active.handle, data.nodeId, 12)
            : Number.NaN;
          const stable = active
            ? this.wasm.manifold_prepared_node_meter(active.handle, data.nodeId, 11)
            : Number.NaN;
          if (
            !active ||
            active.requestId !== data.publicationId ||
            Math.round(rev) !== data.revision ||
            !Number.isFinite(stable)
          ) {
            throw new Error('Loop changed during snapshot');
          }
          if (
            !Number.isInteger(data.frames) ||
            data.frames < 1 ||
            data.frames > CAPACITY ||
            !Number.isInteger(data.offset) ||
            data.offset < 0 ||
            this.wasm.manifold_prepared_resource_export(
              active.handle,
              data.nodeId,
              0,
              1,
              data.offset,
              1,
              data.frames * 2,
            ) !== 1 ||
            this.wasm.manifold_prepared_resource_export_data_len(active.handle) !== data.frames * 2
          ) {
            throw new Error('Invalid loop snapshot chunk');
          }
          const metaLen = this.wasm.manifold_prepared_resource_export_meta_len(active.handle);
          const base =
            (this.wasm.manifold_prepared_resource_export_ptr(active.handle) >>> 2) + metaLen;
          const stereo = new Float32Array(this.memory.buffer).slice(base, base + data.frames * 2);
          this.port.postMessage({ type: 'loop-copy', requestId: data.requestId, stereo }, [
            stereo.buffer,
          ]);
        } else if (data.type === 'node-meters') {
          if (!this.active) throw new Error('Graph host is not ready');
          const count = Math.min(Math.max(1, data.count | 0), 32);
          const values = Array.from({ length: count }, (_, band) =>
            this.wasm.manifold_prepared_node_meter(this.active.handle, data.nodeId, band),
          );
          this.port.postMessage({
            type: 'node-meters',
            requestId: data.requestId,
            publicationId: this.active.requestId,
            nodeId: data.nodeId,
            values,
          });
        } else if (data.type === 'node-meters-batch') {
          if (!this.active) throw new Error('Graph host is not ready');
          const entries = Array.isArray(data.entries) ? data.entries : [];
          const counts = new Uint16Array(entries.length);
          let total = 0;
          for (let i = 0; i < entries.length; i++) {
            const count = Math.min(Math.max(0, (entries[i]?.count ?? 8) | 0), 32);
            counts[i] = count;
            total += count;
          }
          const packed = new Float32Array(total);
          let offset = 0;
          for (let i = 0; i < entries.length; i++) {
            const nodeId = entries[i]?.nodeId | 0;
            const count = counts[i];
            for (let band = 0; band < count; band++) {
              packed[offset + band] = this.wasm.manifold_prepared_node_meter(
                this.active.handle,
                nodeId,
                band,
              );
            }
            offset += count;
          }
          this.port.postMessage(
            {
              type: 'node-meters-batch',
              requestId: data.requestId,
              publicationId: this.active.requestId,
              counts,
              packed,
            },
            [counts.buffer, packed.buffer],
          );
        } else if (data.type === 'node-resource-export') {
          if (!this.active) throw new Error('Graph host is not ready');
          const handle = this.active.handle;
          const ok =
            this.wasm.manifold_prepared_resource_export(
              handle,
              data.nodeId | 0,
              data.slot | 0,
              data.kind | 0,
              Math.max(0, data.offset | 0),
              Math.max(0, data.maxMeta | 0),
              Math.max(0, data.maxData | 0),
            ) === 1;
          if (!ok) {
            this.port.postMessage({
              type: 'node-resource-export',
              requestId: data.requestId,
              ok: false,
              meta: new Float32Array(0),
              data: new Float32Array(0),
            });
          } else {
            const ptr = this.wasm.manifold_prepared_resource_export_ptr(handle) >>> 2;
            const metaLen = this.wasm.manifold_prepared_resource_export_meta_len(handle) >>> 0;
            const dataLen = this.wasm.manifold_prepared_resource_export_data_len(handle) >>> 0;
            const mem = this.syncMem();
            const meta = mem.slice(ptr, ptr + metaLen);
            const out = mem.slice(ptr + metaLen, ptr + metaLen + dataLen);
            this.port.postMessage(
              {
                type: 'node-resource-export',
                requestId: data.requestId,
                ok: true,
                meta,
                data: out,
              },
              [meta.buffer, out.buffer],
            );
          }
        } else if (data.type === 'node-command') {
          if (!this.active) throw new Error('Graph host is not ready');
          const args = Array.isArray(data.args) ? data.args : [];
          let accepted = false;
          if (args.length > 0) {
            const ptr = this.wasm.manifold_prepared_command_args(this.active.handle, args.length);
            if (ptr) {
              const view = new Float32Array(this.memory.buffer, ptr, args.length);
              for (let i = 0; i < args.length; i++) view[i] = Number(args[i]) || 0;
              accepted =
                this.wasm.manifold_prepared_command(
                  this.active.handle,
                  data.nodeId,
                  data.opcode | 0,
                  args.length,
                ) === 1;
            }
          } else {
            accepted =
              this.wasm.manifold_prepared_command(
                this.active.handle,
                data.nodeId,
                data.opcode | 0,
                0,
              ) === 1;
          }
          this.port.postMessage({
            type: 'node-command-result',
            requestId: data.requestId,
            accepted,
          });
        } else if (data.type === 'node-resource-upload') {
          if (!this.active) throw new Error('Graph host is not ready');
          const meta =
            data.meta instanceof Float32Array ? data.meta : Float32Array.from(data.meta ?? []);
          const payload =
            data.data instanceof Float32Array ? data.data : Float32Array.from(data.data ?? []);
          let accepted = false;
          if (
            typeof this.wasm.manifold_prepared_resource_begin === 'function' &&
            typeof this.wasm.manifold_prepared_resource_commit === 'function'
          ) {
            const ptr = this.wasm.manifold_prepared_resource_begin(
              this.active.handle,
              data.nodeId,
              data.slot | 0,
              data.kind | 0,
              meta.length,
              payload.length,
            );
            if (ptr || meta.length + payload.length === 0) {
              if (meta.length + payload.length > 0) {
                const view = new Float32Array(
                  this.memory.buffer,
                  ptr,
                  meta.length + payload.length,
                );
                if (meta.length) view.set(meta, 0);
                if (payload.length) view.set(payload, meta.length);
              }
              accepted = this.wasm.manifold_prepared_resource_commit(this.active.handle) === 1;
            }
          }
          this.port.postMessage({
            type: 'node-resource-uploaded',
            requestId: data.requestId,
            accepted,
          });
        } else if (data.type === 'midi-trace') {
          if (!this.active) throw new Error('Graph host is not ready');
          const count = this.wasm.manifold_prepared_midi_trace_count(this.active.handle);
          const entries = [];
          for (let index = 0; index < count; index++) {
            const fields = Array.from({ length: 8 }, (_, field) =>
              this.wasm.manifold_prepared_midi_trace_field(this.active.handle, index, field),
            );
            entries.push({
              sequence: fields[0],
              nodeId: fields[1],
              offset: fields[2],
              kind: fields[3],
              channel: fields[4],
              note: fields[5],
              velocity: fields[6],
              emitted: fields[7] === 1,
            });
          }
          this.port.postMessage({
            type: 'midi-trace',
            requestId: data.requestId,
            publicationId: this.active.requestId,
            entries,
          });
        } else if (data.type === 'route') {
          if (!this.active || this.active.requestId !== data.revision)
            throw new Error('Graph changed before route command');
          if (
            this.wasm.manifold_prepared_route(
              this.active.handle,
              data.to,
              data.inputPort,
              data.from ?? 0,
              data.outputPort ?? 0,
            ) !== 1
          )
            throw new Error('Rust rejected route');
          this.port.postMessage({ type: 'route-applied', requestId: data.requestId });
        } else if (data.type === 'close') {
          Atomics.add(this.control, 13, this.eventCount);
          Atomics.store(this.control, 15, 0);
          this.eventCount = 0;
          this.eventNodes.fill(null);
          this.active = null;
          this.pending = null;
          this.closed = true;
          this.nodeModules.close();
          this.wasm = null;
          this.memory = null;
          this.port.postMessage({ type: 'closed', requestId: data.requestId });
        }
      } catch (error) {
        this.port.postMessage({ type: 'error', requestId: data.requestId, message: String(error) });
      }
    };
    if (this.wasm) {
      this.port.postMessage({ type: 'initialized' });
    } else if (coreBytes) {
      WebAssembly.compile(coreBytes)
        .then((mod) => {
          if (this.closed) return;
          initFromModule(mod);
          this.port.postMessage({ type: 'initialized' });
        })
        .catch((error) => {
          this.port.postMessage({
            type: 'error',
            requestId: 'audio-init',
            message: String(error),
          });
        });
    } else {
      this.port.postMessage({
        type: 'error',
        requestId: 'audio-init',
        message: 'Missing prepared Wasm module or bytes',
      });
    }
  }
  sameEventNode(a, b) {
    return (
      a.type === b.type && (a.path !== null ? a.path === b.path : b.path === null && a.id === b.id)
    );
  }
  resolveEventNode(event) {
    const nodes = this.active?.nodes;
    if (!nodes) return null;
    for (let index = 0; index < nodes.length; index++) {
      const node = nodes[index];
      if (
        node.type === event.targetType &&
        (event.path !== null
          ? node.path === event.path
          : node.path === null && node.id === event.nodeId)
      )
        return node;
    }
    return null;
  }
  copyEvent(to, from) {
    this.eventNodes[to] = this.eventNodes[from];
    this.eventOffsets[to] = this.eventOffsets[from];
    this.eventKinds[to] = this.eventKinds[from];
    this.eventChannels[to] = this.eventChannels[from];
    this.eventNotes[to] = this.eventNotes[from];
    this.eventVelocities[to] = this.eventVelocities[from];
    this.eventValues[to] = this.eventValues[from];
  }
  syncMem() {
    const buf = this.memory.buffer;
    if (buf !== this.memBuffer) {
      this.memBuffer = buf;
      this.memF32 = new Float32Array(buf);
    }
    return this.memF32;
  }
  publishTelemetry(active, audioBlock) {
    const i32 = this.telemetryI32;
    const f32 = this.telemetryF32;
    if (!i32 || !f32 || !active) return;
    const handle = active.handle;
    const wasm = this.wasm;

    for (let s = 0; s < METER_SLOT_COUNT; s++) {
      const base = METER_BASE_WORD + s * METER_SLOT_WORDS;
      const nodeId = Atomics.load(i32, base);
      if (nodeId <= 0) continue;
      const lastRead = Atomics.load(i32, base + 2);
      if (audioBlock - lastRead > TELEMETRY_ACTIVE_WINDOW_BLOCKS) continue;
      let count = Atomics.load(i32, base + 1);
      if (count < 1) continue;
      if (count > METER_MAX_BANDS) count = METER_MAX_BANDS;
      const nextSeq = ((Atomics.load(i32, base + 3) >>> 0) + 1) >>> 0 || 1;
      const halfOffset = base + METER_SLOT_HEADER_WORDS + (nextSeq & 1) * METER_MAX_BANDS;
      for (let b = 0; b < count; b++) {
        f32[halfOffset + b] = wasm.manifold_prepared_node_meter(handle, nodeId, b);
      }
      Atomics.store(i32, base + 3, nextSeq | 0);
    }

    for (let s = 0; s < TAP_SLOT_COUNT; s++) {
      const base = TAP_BASE_WORD + s * TAP_SLOT_WORDS;
      const nodeId = Atomics.load(i32, base);
      if (nodeId <= 0) continue;
      const lastRead = Atomics.load(i32, base + 2);
      if (audioBlock - lastRead > TELEMETRY_ACTIVE_WINDOW_BLOCKS) continue;
      let reqFrames = Atomics.load(i32, base + 1);
      if (reqFrames < 16) reqFrames = 16;
      if (reqFrames > TAP_MAX_FRAMES) reqFrames = TAP_MAX_FRAMES;
      const offset = TAP_MAX_FRAMES - reqFrames;
      const ok =
        wasm.manifold_prepared_resource_export(handle, nodeId, 0, 1, offset, 3, reqFrames * 2) ===
        1;
      if (!ok) continue;
      const ptr = wasm.manifold_prepared_resource_export_ptr(handle) >>> 2;
      const metaLen = wasm.manifold_prepared_resource_export_meta_len(handle) >>> 0;
      const dataLen = wasm.manifold_prepared_resource_export_data_len(handle) >>> 0;
      const mem = this.syncMem();
      const availFrames = dataLen >>> 1 < reqFrames ? dataLen >>> 1 : reqFrames;
      const nextSeq = ((Atomics.load(i32, base + 3) >>> 0) + 1) >>> 0 || 1;
      const halfBase = base + TAP_SLOT_HEADER_WORDS + (nextSeq & 1) * TAP_HALF_FLOATS;
      f32[halfBase] = metaLen > 0 ? mem[ptr] : 0;
      f32[halfBase + 1] = wasm.manifold_prepared_node_meter(handle, nodeId, 0) || 0;
      f32[halfBase + 2] = wasm.manifold_prepared_node_meter(handle, nodeId, 1) || 0;
      f32[halfBase + 3] = wasm.manifold_prepared_node_meter(handle, nodeId, 2) || 0;
      f32[halfBase + 4] = wasm.manifold_prepared_node_meter(handle, nodeId, 3) || 0;
      f32[halfBase + 5] = wasm.manifold_prepared_node_meter(handle, nodeId, 4) || 0;
      f32[halfBase + 6] = availFrames;
      f32[halfBase + 7] = 0;
      const srcBase = ptr + metaLen;
      const dstBase = halfBase + TAP_META_FLOATS;
      const samples = availFrames * 2;
      for (let i = 0; i < samples; i++) {
        f32[dstBase + i] = mem[srcBase + i];
      }
      Atomics.store(i32, base + 3, nextSeq | 0);
    }

    if (
      Atomics.load(i32, MOD_BASE_WORD) > 0 &&
      audioBlock - Atomics.load(i32, MOD_BASE_WORD + 1) <= TELEMETRY_ACTIVE_WINDOW_BLOCKS
    ) {
      const maxData = MOD_MAX_SOURCES + MOD_MAX_TARGETS * 4;
      const ok =
        wasm.manifold_prepared_resource_export(handle, 0, 0, 11, 0, MOD_META_FLOATS, maxData) === 1;
      if (ok) {
        const ptr = wasm.manifold_prepared_resource_export_ptr(handle) >>> 2;
        const metaLen = wasm.manifold_prepared_resource_export_meta_len(handle) >>> 0;
        const dataLen = wasm.manifold_prepared_resource_export_data_len(handle) >>> 0;
        if (metaLen >= MOD_META_FLOATS && dataLen <= maxData) {
          const mem = this.syncMem();
          const nextSeq = ((Atomics.load(i32, MOD_BASE_WORD + 3) >>> 0) + 1) >>> 0 || 1;
          const halfBase = MOD_BASE_WORD + MOD_HEADER_WORDS + (nextSeq & 1) * MOD_HALF_FLOATS;
          for (let i = 0; i < MOD_META_FLOATS; i++) {
            f32[halfBase + i] = mem[ptr + i];
          }
          const srcDataBase = ptr + metaLen;
          const dstDataBase = halfBase + MOD_META_FLOATS;
          for (let i = 0; i < dataLen; i++) {
            f32[dstDataBase + i] = mem[srcDataBase + i];
          }
          Atomics.store(i32, MOD_BASE_WORD + 3, nextSeq | 0);
        }
      }
    }
  }
  publishParameters(active) {
    const len = active.parameters.length;
    const sequence = (Atomics.load(active.parameterControl, 0) + 1) >>> 0;
    const base = (sequence % 2) * len;
    for (let index = 0; index < len; index++) {
      const parameter = active.parameters[index];
      active.parameterValues[base + index] = this.wasm.manifold_prepared_parameter_target(
        active.handle,
        parameter.nodeId,
        parameter.id,
      );
    }
    Atomics.store(active.parameterControl, 0, sequence);
  }
  publishParametersIncremental(active, changedIndices, count) {
    const len = active.parameters.length;
    if (len === 0 || count <= 0) return;
    const prevSeq = Atomics.load(active.parameterControl, 0) >>> 0;
    if (prevSeq === 0) {
      this.publishParameters(active);
      return;
    }
    const nextSeq = (prevSeq + 1) >>> 0;
    const prevBase = (prevSeq % 2) * len;
    const nextBase = (nextSeq % 2) * len;
    active.parameterValues.copyWithin(nextBase, prevBase, prevBase + len);
    for (let i = 0; i < count; i++) {
      const idx = changedIndices[i];
      if (idx < 0 || idx >= len) continue;
      const parameter = active.parameters[idx];
      active.parameterValues[nextBase + idx] = this.wasm.manifold_prepared_parameter_target(
        active.handle,
        parameter.nodeId,
        parameter.id,
      );
    }
    Atomics.store(active.parameterControl, 0, nextSeq);
  }
  applyOverloadTier(handle, tier) {
    if (
      handle &&
      this.wasm &&
      typeof this.wasm.manifold_prepared_set_overload_tier === 'function'
    ) {
      this.wasm.manifold_prepared_set_overload_tier(handle, tier);
    }
  }
  applyQualityMode(handle, modeNum) {
    if (handle && this.wasm && typeof this.wasm.manifold_prepared_set_quality_mode === 'function') {
      this.wasm.manifold_prepared_set_quality_mode(handle, modeNum);
    }
  }
  resolveEffectiveQualityTier() {
    if (this.qualityMode === QUALITY_MODE_STUDIO) return 0;
    if (this.qualityMode === QUALITY_MODE_LIVE) return 1;
    if (this.qualityMode === QUALITY_MODE_ECO) return 2;
    return this.overloadLevel <= 0 ? 0 : this.overloadLevel >= 2 ? 2 : 1;
  }
  publishQualityState() {
    if (this.control && this.control.length >= 34) {
      Atomics.store(this.control, 32, this.qualityMode);
      Atomics.store(this.control, 33, this.effectiveQualityTier);
    }
  }
  setQualityMode(mode) {
    const modeNum = normalizeQualityMode(mode);
    this.qualityMode = modeNum;
    if (modeNum === QUALITY_MODE_AUTO) {
      this.overloadTier1Streak = 0;
      this.overloadTier2Streak = 0;
      this.overloadRecoveryStreak = 0;
    }
    this.effectiveQualityTier = this.resolveEffectiveQualityTier();
    this.publishQualityState();
    if (this.active) {
      this.applyQualityMode(this.active.handle, modeNum);
      this.applyOverloadTier(this.active.handle, this.effectiveQualityTier);
    }
    if (this.pending) {
      this.applyQualityMode(this.pending.handle, modeNum);
      this.applyOverloadTier(this.pending.handle, this.effectiveQualityTier);
    }
    return {
      mode: modeNum,
      modeName: QUALITY_MODE_NAMES[modeNum],
      effectiveTier: this.effectiveQualityTier,
    };
  }
  resetOverloadState(resetEvents) {
    this.cpuWindowMs.fill(0);
    this.cpuWindowIndex = 0;
    this.cpuWindowCount = 0;
    this.overloadTier1Streak = 0;
    this.overloadTier2Streak = 0;
    this.overloadRecoveryStreak = 0;
    if (resetEvents) {
      this.overloadManualTier = -1;
      this.overloadEvents = 0;
      this.overloadLevel = 0;
    } else if (this.overloadManualTier >= 0) {
      this.overloadLevel = this.overloadManualTier;
    } else {
      this.overloadLevel = 0;
    }
    this.effectiveQualityTier = this.resolveEffectiveQualityTier();
    if (this.control && this.control.length >= 32) {
      Atomics.store(this.control, 28, 0);
      Atomics.store(this.control, 29, 0);
      Atomics.store(this.control, 30, this.overloadLevel);
      if (resetEvents) Atomics.store(this.control, 31, 0);
    }
    this.publishQualityState();
  }
  resetCpuTelemetry() {
    this.resetOverloadState(true);
    if (this.control && this.control.length >= 28) {
      Atomics.store(this.control, 24, 0);
      Atomics.store(this.control, 25, 0);
      Atomics.store(this.control, 26, 0);
    }
    if (this.active) this.applyOverloadTier(this.active.handle, this.effectiveQualityTier);
    if (this.pending) this.applyOverloadTier(this.pending.handle, this.effectiveQualityTier);
  }
  setOverloadTier(tier) {
    if (tier === null || tier === undefined || tier === -1 || tier === 'auto') {
      this.overloadManualTier = -1;
      this.overloadTier1Streak = 0;
      this.overloadTier2Streak = 0;
      this.overloadRecoveryStreak = 0;
      return;
    }
    const clamped = tier <= 0 ? 0 : tier >= 2 ? 2 : 1;
    const prev = this.overloadLevel;
    this.overloadManualTier = clamped;
    this.overloadTier1Streak = 0;
    this.overloadTier2Streak = 0;
    this.overloadRecoveryStreak = 0;
    if (clamped > prev) this.overloadEvents = (this.overloadEvents + 1) | 0;
    this.overloadLevel = clamped;
    this.effectiveQualityTier = this.resolveEffectiveQualityTier();
    if (this.control && this.control.length >= 32) {
      Atomics.store(this.control, 30, clamped);
      Atomics.store(this.control, 31, this.overloadEvents);
    }
    this.publishQualityState();
    if (this.active) this.applyOverloadTier(this.active.handle, this.effectiveQualityTier);
    if (this.pending) this.applyOverloadTier(this.pending.handle, this.effectiveQualityTier);
  }
  updateCpuTelemetry(handle, elapsedMs, sr, frames) {
    const budgetUs = (frames / sr) * 1_000_000;
    const quantumUs = Math.min(0x7fffffff, Math.max(1, Math.round(budgetUs)));
    const elapsedUs = Math.min(0x7fffffff, Math.max(0, Math.round(elapsedMs * 1000)));
    if (this.control && this.control.length >= 28) {
      Atomics.store(this.control, 24, elapsedUs);
      if (elapsedUs > Atomics.load(this.control, 25)) {
        Atomics.store(this.control, 25, elapsedUs);
      }
      if (elapsedUs > quantumUs) {
        Atomics.add(this.control, 26, 1);
      }
      Atomics.store(this.control, 27, quantumUs);
    }

    const win = this.cpuWindowMs;
    win[this.cpuWindowIndex] = elapsedMs;
    this.cpuWindowIndex = (this.cpuWindowIndex + 1) % CPU_WINDOW_SIZE;
    if (this.cpuWindowCount < CPU_WINDOW_SIZE) this.cpuWindowCount++;
    const count = this.cpuWindowCount;
    let sumMs = 0;
    for (let i = 0; i < count; i++) sumMs += win[i];
    const avgBlockUsFloat = (sumMs / count) * 1000;
    const avgBlockUs = Math.min(0x7fffffff, Math.max(0, Math.round(avgBlockUsFloat)));
    const avgCpuLoad = budgetUs > 0 ? avgBlockUsFloat / budgetUs : 0;

    if (this.qualityMode === QUALITY_MODE_AUTO) {
      const prevLevel = this.overloadLevel;
      let nextLevel = prevLevel;
      if (this.overloadManualTier >= 0) {
        nextLevel = this.overloadManualTier;
      } else {
        const recoveryBlocks = Math.max(
          1,
          Math.round((OVERLOAD_RECOVERY_MS / 1000) * (sr / Math.max(1, frames))),
        );
        if (avgCpuLoad > OVERLOAD_TIER2_LOAD) {
          this.overloadTier2Streak++;
          this.overloadTier1Streak++;
          this.overloadRecoveryStreak = 0;
        } else if (avgCpuLoad > OVERLOAD_TIER1_LOAD) {
          this.overloadTier2Streak = 0;
          this.overloadTier1Streak++;
          this.overloadRecoveryStreak = 0;
        } else if (avgCpuLoad < OVERLOAD_RECOVERY_LOAD) {
          this.overloadTier2Streak = 0;
          this.overloadTier1Streak = 0;
          if (prevLevel > 0) this.overloadRecoveryStreak++;
          else this.overloadRecoveryStreak = 0;
        } else {
          this.overloadTier2Streak = 0;
          this.overloadTier1Streak = 0;
          this.overloadRecoveryStreak = 0;
        }

        if (prevLevel === 0) {
          if (this.overloadTier1Streak >= OVERLOAD_TIER1_BLOCKS) {
            nextLevel = 1;
            this.overloadTier1Streak = 0;
            this.overloadTier2Streak = 0;
            this.overloadRecoveryStreak = 0;
          }
        } else if (prevLevel === 1) {
          if (this.overloadTier2Streak >= OVERLOAD_TIER2_BLOCKS) {
            nextLevel = 2;
            this.overloadTier1Streak = 0;
            this.overloadTier2Streak = 0;
            this.overloadRecoveryStreak = 0;
          } else if (this.overloadRecoveryStreak >= recoveryBlocks) {
            nextLevel = 0;
            this.overloadRecoveryStreak = 0;
          }
        } else if (prevLevel >= 2) {
          if (this.overloadRecoveryStreak >= recoveryBlocks) {
            nextLevel = 1;
            this.overloadRecoveryStreak = 0;
          }
        }
      }

      if (nextLevel !== prevLevel) {
        if (nextLevel > prevLevel) this.overloadEvents = (this.overloadEvents + 1) | 0;
        this.overloadLevel = nextLevel;
        this.effectiveQualityTier = this.resolveEffectiveQualityTier();
        this.applyOverloadTier(handle, this.effectiveQualityTier);
      }
    } else {
      this.overloadTier1Streak = 0;
      this.overloadTier2Streak = 0;
      this.overloadRecoveryStreak = 0;
      this.effectiveQualityTier = this.resolveEffectiveQualityTier();
    }

    if (this.control && this.control.length >= 32) {
      const loadMilli = Math.min(0x7fffffff, Math.max(0, Math.round(avgCpuLoad * 10000)));
      Atomics.store(this.control, 28, avgBlockUs);
      Atomics.store(this.control, 29, loadMilli);
      Atomics.store(this.control, 30, this.overloadLevel);
      Atomics.store(this.control, 31, this.overloadEvents);
    }
    this.publishQualityState();
  }
  publishPending() {
    if (!this.pending) return;
    const previous = this.active;
    const next = this.pending;
    const transferred = previous
      ? this.wasm.manifold_prepared_transfer(next.handle, previous.handle)
      : 0;
    this.active = next;
    this.pending = null;
    this.deglitchArmed = Boolean(previous);
    this.deglitchPos = 0;
    this.resetOverloadState(false);
    this.applyQualityMode(next.handle, this.qualityMode);
    this.applyOverloadTier(next.handle, this.effectiveQualityTier);
    this.publishParameters(next);
    Atomics.store(this.control, 2, previous?.handle ?? 0);
    Atomics.store(this.control, 4, transferred);
    Atomics.store(this.control, 9, currentFrame);
    Atomics.add(this.control, 10, 1);
    Atomics.store(this.control, 1, next.requestId);
  }
  process(inputs, outputs) {
    if (this.closed) return false;
    if (!this.wasm) {
      for (let bus = 0; bus < outputs.length; bus++)
        for (let channel = 0; channel < outputs[bus].length; channel++)
          outputs[bus][channel].fill(0);
      return true;
    }
    const output = outputs[0];
    this.inProcess = true;
    this.publishPending();
    const active = this.active;
    const frames = output?.[0]?.length ?? inputs[0]?.[0]?.length ?? 128;
    this.renderQuantum = frames;
    Atomics.store(this.control, 17, frames);
    if (!active || frames > CAPACITY) {
      for (let bus = 0; bus < outputs.length; bus++)
        for (let channel = 0; channel < outputs[bus].length; channel++)
          outputs[bus][channel].fill(0);
    } else {
      let invalidIo = false;
      if (active.io) {
        let offset = 0;
        for (let bus = 0; bus < active.io.inputs.length; bus++) {
          const channels = active.io.inputs[bus].channels;
          const actual = inputs[bus];
          if (actual?.length ? actual.length !== channels : !active.io.inputs[bus].optional)
            invalidIo = true;
          for (let channel = 0; channel < channels; channel++) {
            for (let frame = 0; frame < frames; frame++)
              active.input[offset + frame] = actual?.[channel]?.[frame] ?? 0;
            offset += CAPACITY;
          }
        }
      } else {
        const main = inputs[0];
        const side = inputs[1];
        for (let frame = 0; frame < frames; frame++) {
          active.input[frame] = main?.[0]?.[frame] ?? 0;
          active.input[CAPACITY + frame] = (main?.[1] ?? main?.[0])?.[frame] ?? 0;
          active.input[CAPACITY * 2 + frame] = side?.[0]?.[frame] ?? 0;
          active.input[CAPACITY * 3 + frame] = (side?.[1] ?? side?.[0])?.[frame] ?? 0;
        }
      }
      let admitted = 0;
      let lastOffset = 0;
      if (this.ringWords && !invalidIo) {
        const words = this.ringWords;
        const mask = this.ringMask;
        let r = Atomics.load(words, 1);
        const w = Atomics.load(words, 0);
        let ringProcessed = 0;
        let ringAdmitted = 0;
        let ringParamCount = 0;
        let ringParamOverflow = false;
        const scratch = this.ringChangedScratch;
        const scratchCap = scratch.length;
        while (r !== w) {
          const base = 16 + (r & mask) * 4;
          const cmd = words[base];
          const nodeId = words[base + 1];
          const arg1 = words[base + 2];
          const arg2 = words[base + 3];
          let ok = 0;
          if (cmd === 2) {
            // NOTE_ON
            ok = this.wasm.manifold_prepared_event_push(
              active.handle,
              nodeId,
              0,
              0,
              (arg1 >> 8) & 0x0f,
              arg1 & 0x7f,
              arg2 & 0x7f,
              0,
              frames,
            );
          } else if (cmd === 3) {
            // NOTE_OFF
            ok = this.wasm.manifold_prepared_event_push(
              active.handle,
              nodeId,
              0,
              1,
              (arg1 >> 8) & 0x0f,
              arg1 & 0x7f,
              0,
              0,
              frames,
            );
          } else if (cmd === 4) {
            // CONTROL_CHANGE
            ok = this.wasm.manifold_prepared_event_push(
              active.handle,
              nodeId,
              0,
              4,
              (arg1 >> 8) & 0x0f,
              arg1 & 0x7f,
              arg2 & 0x7f,
              0,
              frames,
            );
          } else if (cmd === 5) {
            // PITCH_BEND
            ok = this.wasm.manifold_prepared_event_push(
              active.handle,
              nodeId,
              0,
              3,
              arg1 & 0x0f,
              arg2 & 0x7f,
              (arg2 >> 7) & 0x7f,
              0,
              frames,
            );
          } else if (cmd === 6) {
            // ALL_NOTES_OFF
            ok = this.wasm.manifold_prepared_event_push(
              active.handle,
              nodeId,
              0,
              2,
              0,
              0,
              0,
              0,
              frames,
            );
          } else if (cmd === 1) {
            // SET_PARAM
            this.ringScratchI32[0] = arg2;
            if (
              this.wasm.manifold_prepared_parameter(
                active.handle,
                nodeId,
                arg1,
                this.ringScratchF32[0],
              ) === 1
            ) {
              const paramIdx = active.paramIndexByNodeParam?.get(nodeId * 65536 + (arg1 & 0xffff));
              if (paramIdx !== undefined) {
                if (ringParamCount < scratchCap) {
                  scratch[ringParamCount++] = paramIdx;
                } else {
                  ringParamOverflow = true;
                }
              } else {
                ringParamOverflow = true;
              }
            }
          }
          if (cmd >= 2 && cmd <= 6) {
            if (ok === 1) {
              admitted++;
              ringAdmitted++;
            } else {
              Atomics.add(this.control, 13, 1);
            }
          }
          r = (r + 1) | 0;
          ringProcessed++;
        }
        if (ringProcessed > 0) {
          Atomics.store(words, 1, r);
          Atomics.add(words, 4, ringProcessed);
          if (ringAdmitted > 0) Atomics.add(this.control, 11, ringAdmitted);
          if (ringParamOverflow) {
            this.publishParameters(active);
          } else if (ringParamCount > 0) {
            this.publishParametersIncremental(active, scratch, ringParamCount);
          }
        }
      }
      for (let index = 0; index < this.eventCount; index++) {
        const identity = this.eventNodes[index];
        let node = null;
        // No closure or transient event object is constructed in process().
        for (let target = 0; target < active.nodes.length; target++) {
          if (this.sameEventNode(identity, active.nodes[target])) {
            node = active.nodes[target];
            break;
          }
        }
        if (
          !invalidIo &&
          node &&
          this.wasm.manifold_prepared_event_push(
            active.handle,
            node.id,
            this.eventOffsets[index],
            this.eventKinds[index],
            this.eventChannels[index],
            this.eventNotes[index],
            this.eventVelocities[index],
            this.eventValueBits[index],
            frames,
          ) === 1
        ) {
          admitted++;
          lastOffset = this.eventOffsets[index];
        } else Atomics.add(this.control, 13, 1);
        this.eventNodes[index] = null;
      }
      this.eventCount = 0;
      Atomics.store(this.control, 15, 0);
      if (
        !invalidIo &&
        this.transport.valid &&
        typeof this.wasm.manifold_prepared_set_transport === 'function'
      ) {
        const t = this.transport;
        const beatsPerBar = Math.max(1, t.timeSigNum * (4 / Math.max(1, t.timeSigDen)));
        const barStart = Math.floor(t.ppq / beatsPerBar) * beatsPerBar;
        this.wasm.manifold_prepared_set_transport(
          active.handle,
          t.playing ? 1 : 0,
          t.tempoBpm,
          t.ppq,
          barStart,
          t.timeSigNum,
          t.timeSigDen,
          1,
        );
      }
      const t0 = nowMs();
      const succeeded =
        !invalidIo && this.wasm.manifold_prepared_process(active.handle, frames) === 1;
      const elapsedMs = Math.max(0, nowMs() - t0);
      const sr = typeof sampleRate === 'number' && sampleRate > 0 ? sampleRate : 48000;
      this.updateCpuTelemetry(active.handle, elapsedMs, sr, frames);
      if (succeeded && this.transport.valid) {
        const t = this.transport;
        if (t.playing) {
          t.ppq += (t.tempoBpm / 60) * (frames / sampleRate);
          if (t.loopEnabled && t.loopEnd > t.loopStart && t.ppq >= t.loopEnd) {
            t.ppq = t.loopStart + ((t.ppq - t.loopStart) % (t.loopEnd - t.loopStart));
          }
        }
        this.publishTransportTelemetry();
      }
      if (!succeeded) {
        Atomics.add(this.control, 3, 1);
        Atomics.add(this.control, 13, admitted);
        for (let bus = 0; bus < outputs.length; bus++)
          for (let channel = 0; channel < outputs[bus].length; channel++)
            outputs[bus][channel].fill(0);
      } else if (admitted) {
        Atomics.add(this.control, 12, admitted);
        Atomics.store(this.control, 16, currentFrame + lastOffset);
      }
      Atomics.add(this.control, 8, 1);
      if (succeeded) {
        this.telemetryTick++;
        if (this.telemetryI32 && this.telemetryTick % TELEMETRY_PUBLISH_STRIDE === 0) {
          this.publishTelemetry(active, Atomics.load(this.control, 0) + 1);
        }
        if (this.deglitchArmed) {
          let offset = 0;
          let flatCh = 0;
          let anyDelta = false;
          for (let bus = 0; bus < outputs.length; bus++) {
            for (let channel = 0; channel < outputs[bus].length; channel++) {
              if (flatCh < this.swapMaxChannels) {
                const first = sanitizeOutputSample(active.output[offset]);
                const delta = this.lastOut[flatCh] - first;
                if (Math.abs(delta) > 1e-4) {
                  this.deglitchDelta[flatCh] = delta;
                  anyDelta = true;
                } else {
                  this.deglitchDelta[flatCh] = 0;
                }
              }
              flatCh++;
              offset += CAPACITY;
            }
          }
          this.deglitchArmed = false;
          this.deglitchPos = anyDelta ? this.deglitchLen : 0;
        }
        let offset = 0;
        let flatCh = 0;
        const rampRemaining = this.deglitchPos;
        const rampStart = this.deglitchLen - rampRemaining;
        for (let bus = 0; bus < outputs.length; bus++)
          for (let channel = 0; channel < outputs[bus].length; channel++) {
            const dst = outputs[bus][channel];
            if (rampRemaining > 0 && flatCh < this.swapMaxChannels) {
              const delta = this.deglitchDelta[flatCh];
              const rampFrames = frames < rampRemaining ? frames : rampRemaining;
              for (let frame = 0; frame < rampFrames; frame++) {
                dst[frame] = sanitizeOutputSample(
                  active.output[offset + frame] + delta * this.deglitchRamp[rampStart + frame],
                );
              }
              for (let frame = rampFrames; frame < frames; frame++) {
                dst[frame] = sanitizeOutputSample(active.output[offset + frame]);
              }
            } else {
              for (let frame = 0; frame < frames; frame++) {
                dst[frame] = sanitizeOutputSample(active.output[offset + frame]);
              }
            }
            if (flatCh < this.swapMaxChannels && frames > 0) {
              this.lastOut[flatCh] = dst[frames - 1];
            }
            flatCh++;
            offset += CAPACITY;
          }
        if (rampRemaining > 0) {
          this.deglitchPos = rampRemaining > frames ? rampRemaining - frames : 0;
        }
      }
    }
    this.inProcess = false;
    Atomics.add(this.control, 0, 1);
    Atomics.store(this.control, 5, this.processAllocations);
    Atomics.store(this.control, 6, this.processDeallocations);
    return true;
  }
  publishTransportTelemetry() {
    if (!this.control || this.control.length < 24) return;
    const t = this.transport;
    this.transportF64[0] = t.ppq;
    const seq = (Atomics.load(this.control, 20) + 1) | 0;
    Atomics.store(this.control, 20, seq); // odd = write in progress
    Atomics.store(this.control, 18, this.transportI32[0]);
    Atomics.store(this.control, 19, this.transportI32[1]);
    Atomics.store(this.control, 21, t.playing ? 1 : 0);
    this.ringScratchF32[0] = t.tempoBpm;
    Atomics.store(this.control, 22, this.ringScratchI32[0]);
    Atomics.store(this.control, 23, t.valid ? 1 : 0);
    Atomics.store(this.control, 20, (seq + 1) | 0); // even = stable snapshot
  }
}
registerProcessor('manifold-prepared-graph', ManifoldPreparedProcessor);
