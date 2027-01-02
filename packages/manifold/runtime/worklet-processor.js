/** Audio callback adapter only. The prepared Rust/Wasm graph owns DSP. */
const OUTPUT_SANITIZE_LIMIT = 4.0;
function sanitizeOutputSample(sample) {
  if (!Number.isFinite(sample)) return 0.0;
  if (sample > OUTPUT_SANITIZE_LIMIT) return OUTPUT_SANITIZE_LIMIT;
  if (sample < -OUTPUT_SANITIZE_LIMIT) return -OUTPUT_SANITIZE_LIMIT;
  return sample;
}
const _te = typeof TextEncoder === 'function' ? new TextEncoder() : null;
const _td = typeof TextDecoder === 'function' ? new TextDecoder() : null;
function _encodeUtf8(str) {
  if (_te) return _te.encode(str);
  const out = [];
  for (let i = 0; i < str.length; i++) {
    let c = str.charCodeAt(i);
    if (c < 0x80) out.push(c);
    else if (c < 0x800) out.push(0xc0 | (c >> 6), 0x80 | (c & 0x3f));
    else out.push(0xe0 | (c >> 12), 0x80 | ((c >> 6) & 0x3f), 0x80 | (c & 0x3f));
  }
  return new Uint8Array(out);
}
function _decodeUtf8(bytes) {
  if (_td) return _td.decode(bytes);
  let s = '';
  for (let i = 0; i < bytes.length; i++) s += String.fromCharCode(bytes[i]);
  return s;
}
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
        const modName = _decodeUtf8(out.subarray(pMod, pMod + modLen));
        p = pMod + modLen;
        const [fieldLen, pField] = _readUleb128(out, p);
        const fieldName = _decodeUtf8(out.subarray(pField, pField + fieldLen));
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
    const nowNs = () => BigInt(Math.max(0, Math.round(Date.now() * 1_000_000)));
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
        dv().setBigUint64(ptr, nowNs(), true);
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
            env[_decodeUtf8(u8.subarray(u32[i], end))] = table.get(u32[i + 1]);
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

let _multiMemModule = undefined;
function makeMultiMemCopier(coreMem, modMem) {
  if (_multiMemModule === undefined) {
    try {
      _multiMemModule = new WebAssembly.Module(
        new Uint8Array([
          0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00, 0x01, 0x07, 0x01, 0x60, 0x03, 0x7f, 0x7f,
          0x7f, 0x00, 0x02, 0x15, 0x02, 0x03, 0x65, 0x6e, 0x76, 0x02, 0x6d, 0x30, 0x02, 0x00, 0x01,
          0x03, 0x65, 0x6e, 0x76, 0x02, 0x6d, 0x31, 0x02, 0x00, 0x01, 0x03, 0x03, 0x02, 0x00, 0x00,
          0x07, 0x0d, 0x02, 0x03, 0x63, 0x30, 0x31, 0x00, 0x00, 0x03, 0x63, 0x31, 0x30, 0x00, 0x01,
          0x0a, 0x1b, 0x02, 0x0c, 0x00, 0x20, 0x00, 0x20, 0x01, 0x20, 0x02, 0xfc, 0x0a, 0x01, 0x00,
          0x0b, 0x0c, 0x00, 0x20, 0x00, 0x20, 0x01, 0x20, 0x02, 0xfc, 0x0a, 0x00, 0x01, 0x0b,
        ]),
      );
    } catch {
      _multiMemModule = null;
    }
  }
  if (!_multiMemModule || !coreMem || !modMem) return null;
  try {
    return new WebAssembly.Instance(_multiMemModule, { env: { m0: coreMem, m1: modMem } }).exports;
  } catch {
    return null;
  }
}

function createExternalNodeBridge() {
  let core = null,
    coreBuf = null,
    coreU8 = null,
    coreU32 = null,
    coreF32 = null;
  const factories = new Map();
  const slots = [null];
  function syncCore() {
    const buf = core.memory.buffer;
    if (buf !== coreBuf) {
      coreBuf = buf;
      coreU8 = new Uint8Array(buf);
      coreU32 = new Uint32Array(buf);
      coreF32 = new Float32Array(buf);
    }
  }
  function syncModF32(slot) {
    const buf = slot.modMem.buffer;
    if (buf !== slot.modBuf) {
      slot.modBuf = buf;
      slot.modF32 = new Float32Array(buf);
      slot.modU32 = new Uint32Array(buf);
    }
    return slot.modF32;
  }
  function processSlot(slot, frames, inPtrsAddr, inPorts, outPtrsAddr, outPorts) {
    const inBase = inPtrsAddr >>> 2;
    const outBase = outPtrsAddr >>> 2;
    const copier = slot.copier;
    if (copier && slot.fastStereo && inPorts >= 1 && outPorts >= 1) {
      const bytes = frames << 2;
      const s0 = coreU32[inBase];
      const s1 = coreU32[inBase + 1];
      const inMask = s0 || s1 ? 1 : 0;
      if (slot.fnSetInputMask && inMask !== slot.lastInMask) {
        slot.fnSetInputMask(slot.modHandle, inMask);
        slot.lastInMask = inMask;
      }
      if (s0) copier.c01(slot.inB0, s0, bytes);
      if (s1) copier.c01(slot.inB1, s1, bytes);
      slot.fnProcess(slot.modHandle, frames);
      syncCore();
      const d0 = coreU32[outBase];
      const d1 = coreU32[outBase + 1];
      if (d0) copier.c10(d0, slot.outB0, bytes);
      if (d1) copier.c10(d1, slot.outB1, bytes);
      return;
    }
    const inCount = inPorts < slot.inPorts ? inPorts : slot.inPorts;
    const outCount = outPorts < slot.outPorts ? outPorts : slot.outPorts;
    let inMask = 0;
    if (copier) {
      for (let p = 0; p < inCount; p++) {
        const kind = slot.inKind[p];
        const bytes0 = (kind === 1 ? 131 : kind === 2 ? frames << 2 : frames) << 2;
        const k0 = p * 2,
          src0 = coreU32[inBase + k0],
          dst0 = slot.inIdx[k0];
        if (src0) {
          inMask |= 1 << p;
          if (dst0 >= 0) copier.c01(dst0 << 2, src0, bytes0);
        }
        if (kind === 0) {
          const k1 = k0 + 1,
            src1 = coreU32[inBase + k1],
            dst1 = slot.inIdx[k1];
          if (src1) {
            inMask |= 1 << p;
            if (dst1 >= 0) copier.c01(dst1 << 2, src1, frames << 2);
          }
        }
      }
      if (slot.fnSetInputMask && inMask !== slot.lastInMask) {
        slot.fnSetInputMask(slot.modHandle, inMask);
        slot.lastInMask = inMask;
      }
      slot.fnProcess(slot.modHandle, frames);
      syncCore();
      for (let p = 0; p < outCount; p++) {
        const kind = slot.outKind[p];
        const bytes0 = (kind === 1 ? 131 : kind === 2 ? frames << 2 : frames) << 2;
        const k0 = p * 2,
          dst0 = coreU32[outBase + k0],
          src0 = slot.outIdx[k0];
        if (dst0 && src0 >= 0) copier.c10(dst0, src0 << 2, bytes0);
        if (kind === 0) {
          const k1 = k0 + 1,
            dst1 = coreU32[outBase + k1],
            src1 = slot.outIdx[k1];
          if (dst1 && src1 >= 0) copier.c10(dst1, src1 << 2, frames << 2);
        }
      }
      return;
    }
    const modF32 = syncModF32(slot);
    for (let p = 0; p < inCount; p++) {
      const kind = slot.inKind[p];
      const len = kind === 1 ? 131 : kind === 2 ? frames << 2 : frames;
      const k0 = p * 2,
        src0 = coreU32[inBase + k0] >>> 2,
        dst0 = slot.inIdx[k0];
      if (src0) {
        inMask |= 1 << p;
        if (dst0 >= 0) modF32.set(coreF32.subarray(src0, src0 + len), dst0);
      }
      if (kind === 0) {
        const k1 = k0 + 1,
          src1 = coreU32[inBase + k1] >>> 2,
          dst1 = slot.inIdx[k1];
        if (src1) {
          inMask |= 1 << p;
          if (dst1 >= 0) modF32.set(coreF32.subarray(src1, src1 + frames), dst1);
        }
      }
    }
    if (slot.fnSetInputMask && inMask !== slot.lastInMask) {
      slot.fnSetInputMask(slot.modHandle, inMask);
      slot.lastInMask = inMask;
    }
    slot.fnProcess(slot.modHandle, frames);
    const modOutF32 = syncModF32(slot);
    syncCore();
    for (let p = 0; p < outCount; p++) {
      const kind = slot.outKind[p];
      const len = kind === 1 ? 131 : kind === 2 ? frames << 2 : frames;
      const k0 = p * 2,
        dst0 = coreU32[outBase + k0] >>> 2,
        src0 = slot.outIdx[k0];
      if (dst0 && src0 >= 0) coreF32.set(modOutF32.subarray(src0, src0 + len), dst0);
      if (kind === 0) {
        const k1 = k0 + 1,
          dst1 = coreU32[outBase + k1] >>> 2,
          src1 = slot.outIdx[k1];
        if (dst1 && src1 >= 0) coreF32.set(modOutF32.subarray(src1, src1 + frames), dst1);
      }
    }
  }
  const imports = {
    manifold_ext: {
      ext_create(typePtr, typeLen, cfgPtr, cfgLen, sampleRate, maxFrames) {
        if (!core) return 0;
        syncCore();
        const typeId = _decodeUtf8(coreU8.subarray(typePtr, typePtr + typeLen));
        const entry = factories.get(typeId);
        if (!entry) return 0;
        const { mod, spec } = entry;
        const typeBytes = _encodeUtf8(typeId);
        const cfgBytes = coreU8.subarray(cfgPtr, cfgPtr + cfgLen);
        const modPtr = mod.manifold_node_buffer(typeBytes.length + cfgBytes.length);
        if (!modPtr) return 0;
        const modU8 = new Uint8Array(mod.memory.buffer);
        modU8.set(typeBytes, modPtr);
        modU8.set(cfgBytes, modPtr + typeBytes.length);
        const modHandle = mod.manifold_node_create(
          modPtr,
          typeBytes.length,
          modPtr + typeBytes.length,
          cfgBytes.length,
          sampleRate,
          maxFrames,
        );
        if (!modHandle) return 0;
        const inPorts = spec.inputs.length,
          outPorts = spec.outputs.length;
        const inIdx = new Int32Array(inPorts * 2),
          outIdx = new Int32Array(outPorts * 2);
        const inKind = new Uint8Array(inPorts),
          outKind = new Uint8Array(outPorts);
        const fnInPtr = mod.manifold_node_input_ptr;
        const fnOutPtr = mod.manifold_node_output_ptr;
        for (let p = 0; p < inPorts; p++) {
          const sig = spec.inputs[p].signal;
          inKind[p] = sig === 'partials' ? 1 : sig === 'ambisonics' ? 2 : 0;
          const p0 = fnInPtr(modHandle, p, 0);
          inIdx[p * 2] = p0 ? p0 >>> 2 : -1;
          const p1 = sig === 'audio' ? fnInPtr(modHandle, p, 1) : 0;
          inIdx[p * 2 + 1] = p1 ? p1 >>> 2 : -1;
        }
        for (let p = 0; p < outPorts; p++) {
          const sig = spec.outputs[p].signal;
          outKind[p] = sig === 'partials' ? 1 : sig === 'ambisonics' ? 2 : 0;
          const p0 = fnOutPtr(modHandle, p, 0);
          outIdx[p * 2] = p0 ? p0 >>> 2 : -1;
          const p1 = sig === 'audio' ? fnOutPtr(modHandle, p, 1) : 0;
          outIdx[p * 2 + 1] = p1 ? p1 >>> 2 : -1;
        }
        const fastStereo =
          inPorts === 1 &&
          outPorts === 1 &&
          inKind[0] === 0 &&
          outKind[0] === 0 &&
          inIdx[0] >= 0 &&
          inIdx[1] >= 0 &&
          outIdx[0] >= 0 &&
          outIdx[1] >= 0;
        const slot = {
          mod,
          modMem: mod.memory,
          modHandle,
          copier: makeMultiMemCopier(core?.memory, mod.memory),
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
            typeof mod.manifold_node_drain_midi === 'function'
              ? mod.manifold_node_drain_midi
              : null,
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
          fnLatency:
            typeof mod.manifold_node_latency === 'function' ? mod.manifold_node_latency : null,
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
          modBuf: mod.memory.buffer,
          modF32: new Float32Array(mod.memory.buffer),
          modU32: new Uint32Array(mod.memory.buffer),
          inIdx,
          outIdx,
          inKind,
          outKind,
          inPorts,
          outPorts,
          fastStereo,
          inB0: fastStereo ? inIdx[0] << 2 : 0,
          inB1: fastStereo ? inIdx[1] << 2 : 0,
          outB0: fastStereo ? outIdx[0] << 2 : 0,
          outB1: fastStereo ? outIdx[1] << 2 : 0,
        };
        for (let i = 1; i < slots.length; i++) {
          if (slots[i] === null) {
            slots[i] = slot;
            return i;
          }
        }
        slots.push(slot);
        return slots.length - 1;
      },
      ext_destroy(handle) {
        const slot = slots[handle];
        if (!slot) return;
        slot.mod.manifold_node_destroy(slot.modHandle);
        slots[handle] = null;
      },
      ext_process(handle, frames, inPtrsAddr, inPorts, outPtrsAddr, outPorts) {
        const slot = slots[handle];
        if (!slot || !core) return;
        syncCore();
        processSlot(slot, frames, inPtrsAddr, inPorts, outPtrsAddr, outPorts);
      },
      ext_process_with_params(
        handle,
        frames,
        inPtrsAddr,
        inPorts,
        outPtrsAddr,
        outPorts,
        paramBufPtr,
        paramCount,
      ) {
        const slot = slots[handle];
        if (!slot || !core) return;
        syncCore();
        if (paramCount > 0 && paramBufPtr) {
          const base = paramBufPtr >>> 2;
          const modHandle = slot.modHandle;
          const fnMono = slot.fnSetParam;
          const fnStereo = slot.fnSetParamStereo;
          for (let i = 0; i < paramCount; i++) {
            const off = base + (i << 2);
            const id = coreU32[off];
            const flags = coreU32[off + 1];
            const left = coreF32[off + 2];
            if (flags === 1) {
              const right = coreF32[off + 3];
              if (fnStereo) fnStereo(modHandle, id, left, right);
              else fnMono(modHandle, id, 0.5 * (left + right));
            } else {
              fnMono(modHandle, id, left);
            }
          }
        }
        processSlot(slot, frames, inPtrsAddr, inPorts, outPtrsAddr, outPorts);
      },
      ext_set_parameter(handle, id, value) {
        const s = slots[handle];
        return s ? s.fnSetParam(s.modHandle, id, value) : 0;
      },
      ext_set_parameter_stereo(handle, id, left, right) {
        const s = slots[handle];
        if (!s) return 0;
        if (s.fnSetParamStereo) {
          return s.fnSetParamStereo(s.modHandle, id, left, right);
        }
        return s.fnSetParam(s.modHandle, id, 0.5 * (left + right));
      },
      ext_parameter_target(handle, id) {
        const s = slots[handle];
        return s ? s.fnParamTarget(s.modHandle, id) : Number.NaN;
      },
      ext_send_event(handle, kind, a, b, c, value) {
        const s = slots[handle];
        if (s) s.fnSendEvent(s.modHandle, kind, a, b, c, value);
      },
      ext_drain_midi(handle, outPtr, maxEvents, offsetsPtr) {
        const s = slots[handle];
        if (!s || !core || !s.fnDrainMidi) return 0;
        const count = s.fnDrainMidi(s.modHandle, maxEvents) >>> 0;
        if (!count || count > maxEvents) return 0;
        syncCore();
        syncModF32(s);
        const modU32 = s.modU32;
        const src = s.fnMidiOutPtr() >>> 2;
        const dst = outPtr >>> 2;
        const words = count * 6;
        for (let i = 0; i < words; i++) coreU32[dst + i] = modU32[src + i];
        if (offsetsPtr && s.fnMidiOutOffsetsPtr) {
          const times = s.fnMidiOutOffsetsPtr() >>> 2;
          const offsets = offsetsPtr >>> 2;
          if (times && times + count <= modU32.length) {
            for (let i = 0; i < count; i++) coreU32[offsets + i] = modU32[times + i];
          }
        }
        return count;
      },
      ext_reset(handle) {
        const s = slots[handle];
        if (s) s.fnReset(s.modHandle);
      },
      ext_meter(handle, band) {
        const s = slots[handle];
        return s ? s.fnMeter(s.modHandle, band) : Number.NaN;
      },
      ext_latency(handle) {
        const s = slots[handle];
        return s && s.fnLatency ? s.fnLatency(s.modHandle) >>> 0 : 0;
      },
      ext_tail(handle) {
        const s = slots[handle];
        if (!s) return 0;
        if (s.fnTail) return s.fnTail(s.modHandle) >>> 0;
        return s.fnLatency ? s.fnLatency(s.modHandle) >>> 0 : 0;
      },
      ext_set_quality_tier(handle, tier) {
        const s = slots[handle];
        if (s && s.fnSetQualityTier) {
          s.fnSetQualityTier(tier >>> 0);
        }
      },
      ext_set_transport(handle, playing, tempoBpm, ppq, barStart, tsigNum, tsigDen, valid) {
        const s = slots[handle];
        if (s && s.fnSetTransport) {
          s.fnSetTransport(playing, tempoBpm, ppq, barStart, tsigNum, tsigDen, valid);
        }
      },
      // Typed resource/command port: only reached between process blocks (sample uploads, commands).
      ext_receive_resource(handle, resourceSlot, kind, metaPtr, metaLen, dataPtr, dataLen) {
        const s = slots[handle];
        if (
          !s ||
          !core ||
          typeof s.mod.manifold_node_receive_resource !== 'function' ||
          typeof s.mod.manifold_node_resource_buffer !== 'function'
        )
          return 0;
        const dst = s.mod.manifold_node_resource_buffer(metaLen + dataLen);
        const total = metaLen + dataLen;
        if (total > 0 && !dst) return 0;
        syncCore();
        if (total > 0) {
          const modF32 = new Float32Array(s.mod.memory.buffer);
          modF32.set(coreF32.subarray(metaPtr >>> 2, (metaPtr >>> 2) + metaLen), dst >>> 2);
          modF32.set(
            coreF32.subarray(dataPtr >>> 2, (dataPtr >>> 2) + dataLen),
            (dst >>> 2) + metaLen,
          );
        }
        if (s.mod.manifold_node_receive_resource.length === 7) {
          return s.mod.manifold_node_receive_resource(
            s.modHandle,
            resourceSlot,
            kind,
            dst,
            metaLen,
            dst + metaLen * 4,
            dataLen,
          );
        }
        return s.mod.manifold_node_receive_resource(
          s.modHandle,
          resourceSlot,
          kind,
          metaLen,
          dataLen,
        );
      },
      ext_apply_command(handle, opcode, argsPtr, argsLen) {
        const s = slots[handle];
        if (
          !s ||
          !core ||
          typeof s.mod.manifold_node_apply_command !== 'function' ||
          typeof s.mod.manifold_node_resource_buffer !== 'function'
        )
          return 0;
        const dst = s.mod.manifold_node_resource_buffer(argsLen);
        if (argsLen > 0 && !dst) return 0;
        syncCore();
        if (argsLen > 0) {
          new Float32Array(s.mod.memory.buffer).set(
            coreF32.subarray(argsPtr >>> 2, (argsPtr >>> 2) + argsLen),
            dst >>> 2,
          );
        }
        if (s.mod.manifold_node_apply_command.length === 4) {
          return s.mod.manifold_node_apply_command(s.modHandle, opcode, dst, argsLen);
        }
        return s.mod.manifold_node_apply_command(s.modHandle, opcode, argsLen);
      },
      ext_export_resource(
        handle,
        resourceSlot,
        kind,
        offset,
        metaPtr,
        metaCap,
        dataPtr,
        dataCap,
        outLensPtr,
      ) {
        const s = slots[handle];
        if (!s || !core || typeof s.mod.manifold_node_export_resource !== 'function') return 0;
        if (
          s.mod.manifold_node_export_resource(
            s.modHandle,
            resourceSlot,
            kind,
            offset,
            metaCap,
            dataCap,
          ) !== 1
        )
          return 0;
        const metaLen = s.mod.manifold_node_export_meta_len();
        const dataLen = s.mod.manifold_node_export_data_len();
        syncCore();
        const srcBase = s.mod.manifold_node_export_ptr() >>> 2;
        const modF32 = new Float32Array(s.mod.memory.buffer);
        if (metaCap > 0 && metaLen > 0) {
          coreF32.set(
            modF32.subarray(srcBase, srcBase + Math.min(metaLen, metaCap)),
            metaPtr >>> 2,
          );
        }
        if (dataCap > 0 && dataLen > 0) {
          coreF32.set(
            modF32.subarray(srcBase + metaLen, srcBase + metaLen + Math.min(dataLen, dataCap)),
            dataPtr >>> 2,
          );
        }
        coreU32[outLensPtr >>> 2] = metaLen >>> 0;
        coreU32[(outLensPtr >>> 2) + 1] = dataLen >>> 0;
        return 1;
      },
      ext_transfer_state(nextHandle, prevHandle, metaPtr, metaLen) {
        const nextSlot = slots[nextHandle],
          prevSlot = slots[prevHandle];
        if (
          !nextSlot ||
          !prevSlot ||
          nextSlot.mod !== prevSlot.mod ||
          typeof nextSlot.mod.manifold_node_transfer_state !== 'function'
        )
          return 0;
        if (metaLen > 0) {
          syncCore();
          const dst = nextSlot.mod.manifold_node_transfer_meta_ptr();
          if (!dst) return 0;
          const modF32 = syncModF32(nextSlot);
          const srcBase = metaPtr >>> 2,
            dstBase = dst >>> 2;
          for (let i = 0; i < metaLen; i++) modF32[dstBase + i] = coreF32[srcBase + i];
        }
        return nextSlot.mod.manifold_node_transfer_state(
          nextSlot.modHandle,
          prevSlot.modHandle,
          metaLen,
        );
      },
    },
  };
  imports['./manifold_ext'] = imports.manifold_ext;
  return {
    imports,
    bindCore(engine) {
      core = engine;
      coreBuf = null;
    },
    async loadModule(wasmBytes) {
      const moduleRef = wasmBytes instanceof WebAssembly.Module ? wasmBytes : null;
      const rawBytes = moduleRef
        ? null
        : wasmBytes instanceof Uint8Array
          ? wasmBytes.slice()
          : new Uint8Array(wasmBytes).slice();
      const modModule = moduleRef ?? (await WebAssembly.compile(rawBytes));
      const instance = await instantiateWorkletNodeModule(modModule);
      const mod = instance.exports;
      if (mod.manifold_node_abi_version?.() !== 1)
        throw new Error('Incompatible Manifold node module ABI');
      const len = mod.manifold_node_manifest_len();
      if (!len) throw new Error('Empty node module manifest');
      const ptr = mod.manifold_node_buffer(len);
      if (!ptr) throw new Error('Node module manifest exceeds staging limit');
      if (mod.manifold_node_manifest_copy(ptr, len) !== len)
        throw new Error('Failed to copy node module manifest');
      const manifestBytes = new Uint8Array(mod.memory.buffer, ptr, len).slice();
      const manifest = JSON.parse(_decodeUtf8(manifestBytes));
      const specs = manifest.nodes ?? [];
      for (const spec of specs) {
        const existing = factories.get(spec.typeId);
        if (existing) {
          const sameRef = moduleRef && existing.moduleRef && existing.moduleRef === moduleRef;
          let sameBytes = false;
          if (rawBytes && existing.bytes && rawBytes.length === existing.bytes.length) {
            sameBytes = true;
            for (let i = 0; i < rawBytes.length; i++) {
              if (rawBytes[i] !== existing.bytes[i]) {
                sameBytes = false;
                break;
              }
            }
          }
          if (!sameRef && !sameBytes) {
            throw new Error(
              `Cannot override already-registered custom node typeId "${spec.typeId}"`,
            );
          }
        }
      }
      const corePtr = core.manifold_custom_buffer(manifestBytes.length);
      new Uint8Array(core.memory.buffer, corePtr, manifestBytes.length).set(manifestBytes);
      if (core.manifold_register_external_node(corePtr, manifestBytes.length) !== 1)
        throw new Error('External node manifest rejected');
      for (const spec of specs) {
        factories.set(spec.typeId, { mod, spec, moduleRef, bytes: rawBytes });
      }
      return manifest;
    },
    hasExternalType(typeId) {
      return factories.has(typeId);
    },
    addCustomNode(nodeId, typeId, config = {}) {
      const tb = _encodeUtf8(typeId),
        cb = _encodeUtf8(JSON.stringify(config ?? {}));
      const ptr = core.manifold_custom_buffer(tb.length + cb.length);
      const u8 = new Uint8Array(core.memory.buffer);
      u8.set(tb, ptr);
      u8.set(cb, ptr + tb.length);
      return (
        core.manifold_graph_custom_node(nodeId, ptr, tb.length, ptr + tb.length, cb.length) === 1
      );
    },
    destroyAll() {
      for (let i = 1; i < slots.length; i++) {
        if (slots[i]) {
          slots[i].mod.manifold_node_destroy(slots[i].modHandle);
          slots[i] = null;
        }
      }
    },
  };
}

const PACK_CONSTRUCTOR_ARGS = {
  allpass: ['maxDelayMs'],
  comb: ['maxDelayMs'],
  granulator: ['resetSeed', 'immediateFirstGrain'],
  'loop-capture': ['capacitySeconds', 'mix'],
  'loop-layer': ['capacitySeconds'],
  'main-voice-bank': ['fftOrder'],
  'retrospective-capture': ['capacitySeconds'],
  'spectrum-analyzer': ['sensitivity', 'smoothing'],
  'fft-spectrum': ['smoothing', 'floorDb'],
};

const NODE_RESOURCE = {
  STEREO_PCM: 1,
  PARTIAL_SET: 2,
  TEMPORAL_FRAMES: 3,
  TEMPORAL_RAW_FRAMES: 4,
  PEAKS: 5,
};

function freeFramesFromOffsets(start, end, capacity) {
  if (
    !Number.isInteger(start) ||
    !Number.isInteger(end) ||
    !Number.isInteger(capacity) ||
    capacity <= 0 ||
    start < 0 ||
    end < 0 ||
    start >= capacity ||
    end >= capacity
  )
    return 0;
  let duration = end - start;
  if (duration < 0) duration += capacity;
  return Math.max(1, duration);
}

function meterFrames(sr, tempoBpm, numerator, denominator, bars) {
  if (
    !Number.isFinite(sr) ||
    sr <= 0 ||
    !Number.isFinite(tempoBpm) ||
    tempoBpm <= 0 ||
    !Number.isInteger(numerator) ||
    numerator <= 0 ||
    !Number.isInteger(denominator) ||
    denominator <= 0 ||
    !Number.isFinite(bars) ||
    bars <= 0
  )
    return 0;
  const spb = ((sr * 60) / tempoBpm) * ((numerator * 4) / denominator);
  if (!Number.isFinite(spb) || spb <= 0) return 0;
  const frames = Math.max(1, Math.floor(spb * bars + 0.5));
  return frames <= 0xffffffff ? frames : 0;
}

class ManifoldProjectProcessor extends AudioWorkletProcessor {
  constructor() {
    super();
    this.engine = null;
    this.externalBridge = null;
    this.captureCommit = null;
    this.sampleReplace = null;
    this.freeCapture = null;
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
    this.inputView = null;
    this.outputView = null;
    this.io = null;
    this.inputChannels = 4;
    this.outputChannels = 2;
    this.capacity = 2048;
    this.eventCapacity = 256;
    this.pendingCount = 0;
    this.pendingFrame = new Float64Array(this.eventCapacity);
    this.pendingNode = new Uint32Array(this.eventCapacity);
    this.pendingKind = new Uint8Array(this.eventCapacity);
    this.pendingChannel = new Uint16Array(this.eventCapacity);
    this.pendingNote = new Uint8Array(this.eventCapacity);
    this.pendingVelocity = new Uint32Array(this.eventCapacity);
    this.pendingValue = new Float32Array(this.eventCapacity);
    this.pendingValueBits = new Int32Array(this.pendingValue.buffer);
    this.eqResponse = new Float32Array(64);
    this.sabWords = null;
    this.sabMask = 0;
    this.sabF32 = new Float32Array(1);
    this.sabI32 = new Int32Array(this.sabF32.buffer);
    this.parameterValues = new Map();
    this.nodeTypes = new Map();
    this.batchOldValues = null;
    this.port.onmessage = async ({ data }) => {
      try {
        if (data.type === 'init') {
          this.pendingCount = 0;
          this.captureCommit = null;
          this.sampleReplace = null;
          this.freeCapture = null;
          this.externalBridge?.destroyAll();
          const bridge = createExternalNodeBridge();
          const module = await WebAssembly.compile(data.wasmBytes);
          const instance = await WebAssembly.instantiate(module, bridge.imports);
          const engine = instance.exports;
          if (engine.manifold_version() !== 5) throw new Error('Incompatible graph module');
          bridge.bindCore(engine);
          for (const modBytes of data.nodeModules ?? []) {
            await bridge.loadModule(modBytes);
          }
          this.externalBridge = bridge;
          // Built-in nodes carry their Rust kind code from the generated catalog
          // (graph-host.js workletGraph); custom and pack nodes resolve by type.
          const graph = data.graph;
          this.nodeTypes = new Map((graph.nodes ?? []).map((n) => [n.id, n.type]));
          this.batchOldValues = new Float64Array(graph.initialParameters.length);
          this.parameterValues.clear();
          for (const parameter of graph.initialParameters ?? []) {
            let values = this.parameterValues.get(parameter.nodeId);
            if (!values) {
              values = new Map();
              this.parameterValues.set(parameter.nodeId, values);
            }
            values.set(parameter.id, parameter.value);
          }
          const postPrepareParameters = [];
          const reachable = new Set(
            graph.nodes
              .filter((node) => node.type === 'output' || node.type === 'retrospective-capture')
              .map((node) => node.id),
          );
          if (!graph.patchable) {
            let changed;
            do {
              changed = false;
              for (const edge of graph.connections) {
                if (reachable.has(edge.to) && !reachable.has(edge.from)) {
                  reachable.add(edge.from);
                  changed = true;
                }
              }
            } while (changed);
          }
          if (engine.manifold_graph_begin(graph.nodes.length, graph.connections.length) !== 1)
            throw new Error('Graph too large');
          if (graph.patchable && engine.manifold_graph_patchable(1) !== 1)
            throw new Error('Patchable graph unavailable');
          for (const node of graph.nodes) {
            const packType = `manifold/${node.type}`;
            if (node.customSpec || (node.code === undefined && bridge.hasExternalType(node.type))) {
              if (!bridge.addCustomNode(node.id, node.type, node.config ?? {})) {
                throw new Error(
                  `Custom node "${node.type}" is not loaded; pass its .wasm module in { modules: [...] }`,
                );
              }
            } else if (bridge.hasExternalType(packType)) {
              // Mirrors PACK_CONSTRUCTOR_ARGS in packages/manifold/pack-manifest.js
              // (the worklet is a standalone script and cannot import it).
              const cfg = { ...(node.config ?? {}) };
              const argNames = PACK_CONSTRUCTOR_ARGS[node.type];
              if (argNames)
                [node.a, node.b].forEach((value, i) => {
                  if (argNames[i] && Number.isFinite(value) && !(argNames[i] in cfg))
                    cfg[argNames[i]] = value;
                });
              if (node.type === 'phase-vocoder' && !('fftOrder' in cfg)) {
                const order = (graph.initialParameters ?? []).find(
                  (p) => p.nodeId === node.id && p.id === 4,
                );
                if (order && Number.isFinite(order.value)) cfg.fftOrder = order.value;
              }
              if (!bridge.addCustomNode(node.id, packType, cfg)) {
                throw new Error(`Failed to instantiate pack node: ${node.id} (${packType})`);
              }
            } else if (
              !Number.isInteger(node.code) ||
              engine.manifold_graph_node(node.id, node.code, node.a ?? 0, node.b ?? 0) !== 1
            ) {
              throw new Error(`Invalid graph node: ${node.id}`);
            }
          }
          for (const edge of graph.connections) {
            if (
              engine.manifold_graph_edge_ports(
                edge.from,
                edge.outputPort ?? 0,
                edge.to,
                edge.inputPort,
              ) !== 1
            ) {
              throw new Error('Invalid graph connection');
            }
          }
          this.io = graph.io ?? null;
          this.inputChannels = this.io
            ? this.io.inputs.reduce((sum, bus) => sum + bus.channels, 0)
            : 4;
          this.outputChannels = this.io
            ? Math.max(
                2,
                this.io.outputs.reduce((sum, bus) => sum + bus.channels, 0),
              )
            : 2;
          if (data.ioBytes) {
            const bytes =
              data.ioBytes instanceof Uint8Array ? data.ioBytes : new Uint8Array(data.ioBytes);
            if (engine.manifold_graph_io_begin(bytes.length) !== 1)
              throw new Error('Invalid graph I/O layout');
            const ioPtr = engine.manifold_graph_io_ptr();
            if (!ioPtr) throw new Error('Graph I/O storage unavailable');
            new Uint8Array(engine.memory.buffer, ioPtr, bytes.length).set(bytes);
            if (engine.manifold_graph_io_commit() !== 1)
              throw new Error('Invalid graph I/O layout');
          }
          for (const parameter of graph.initialParameters ?? []) {
            if (!Number.isFinite(parameter.value))
              throw new Error(`Invalid initial parameter: ${parameter.nodeId}/${parameter.id}`);
            if (
              engine.manifold_graph_initial_parameter(
                parameter.nodeId,
                parameter.id,
                parameter.value,
              ) !== 1
            )
              postPrepareParameters.push(parameter);
          }
          if (data.modulation && typeof data.modulation === 'object') {
            const sendPreCmd = (opcode, args) => {
              const ptr = engine.manifold_command_args(args.length);
              if (!ptr) return false;
              if (args.length) new Float32Array(engine.memory.buffer, ptr, args.length).set(args);
              return engine.manifold_command(0, opcode, args.length) === 1;
            };
            const mod = data.modulation;
            if (mod.telemetryActive !== undefined) {
              sendPreCmd(6, [mod.telemetryActive ? 1 : 0]);
            }
            const redMap = {
              first: 0,
              last: 1,
              newest: 6,
              maxAbs: 2,
              'max-abs': 2,
              average: 3,
              avg: 3,
              max: 4,
              min: 5,
            };
            for (let i = 0; i < (mod.sources?.length ?? 0); i++) {
              const src = mod.sources[i];
              const slot = Number.isInteger(src.slot) ? src.slot : i;
              const red =
                typeof src.reduction === 'string'
                  ? (redMap[src.reduction] ?? 0)
                  : (src.reduction ?? 0);
              const lanes = Array.isArray(src.lanes)
                ? src.lanes
                : Number.isInteger(src.nodeId)
                  ? [{ nodeId: src.nodeId, outputPort: src.outputPort ?? 0 }]
                  : [];
              const args = [slot, red, src.bipolar ? 1 : 0];
              for (const lane of lanes) args.push(lane.nodeId, lane.outputPort ?? 0);
              if (!sendPreCmd(1, args)) throw new Error(`Modulation source rejected: ${slot}`);
            }
            for (let i = 0; i < (mod.routes?.length ?? 0); i++) {
              const r = mod.routes[i];
              const slot = Number.isInteger(r.slot) ? r.slot : i;
              let flags = r.active === false ? 0 : 1;
              if (r.bypass) flags |= 2;
              if (r.bipolar) flags |= 4;
              if (r.stereo) flags |= 8;
              const hasAux = Number.isInteger(r.auxSrcSlot) && r.auxSrcSlot >= 0;
              if (hasAux) flags |= 16;
              const scale = r.scale === 'log' || r.scale === 1 ? 1 : 0;
              const args = [
                slot,
                flags,
                r.srcSlot,
                r.dstNodeId,
                r.dstParamId,
                r.amount ?? 0,
                r.power ?? 0,
                scale,
                r.min ?? 0,
                r.max ?? 1,
              ];
              if (hasAux) args.push(r.auxSrcSlot, r.auxAmount ?? 1);
              if (!sendPreCmd(2, args)) throw new Error(`Modulation route rejected: ${slot}`);
            }
          }
          if (engine.manifold_prepare(sampleRate, this.capacity) !== 1)
            throw new Error('Graph preparation failed');
          if (graph.idleSleep && typeof engine.manifold_set_idle_sleep === 'function') {
            engine.manifold_set_idle_sleep(1);
          }
          this.engine = engine;
          for (const node of graph.nodes) {
            if (
              !['loop-capture', 'retrospective-capture'].includes(node.type) ||
              (!graph.patchable && !reachable.has(node.id))
            )
              continue;
            const frames = this.captureCapacity(node.id);
            if (!this.sendCommand(node.id, 1, [frames])) {
              throw new Error(`Capture staging preparation failed: ${node.id}`);
            }
          }
          for (const parameter of postPrepareParameters) {
            if (!graph.patchable && !reachable.has(parameter.nodeId)) continue;
            if (
              engine.manifold_set_node_parameter(
                parameter.nodeId,
                parameter.id,
                parameter.value,
              ) !== 1
            ) {
              throw new Error(`Invalid initial parameter: ${parameter.nodeId}/${parameter.id}`);
            }
          }
          if (engine.manifold_graph_reset_processing() !== 1)
            throw new Error('Initial graph state reset failed');
          for (const { nodeId, sourceRate, stereo } of data.samples ??
            (data.sample ? [data.sample] : [])) {
            if (!this.uploadResource(nodeId, 0, NODE_RESOURCE.STEREO_PCM, [sourceRate], stereo)) {
              throw new Error('Sample loading failed');
            }
          }
          const restoredLoopIds = new Set(
            (data.samples ?? [])
              .map((asset) => asset.nodeId)
              .filter((id) =>
                graph.nodes.some((node) => node.id === id && node.type === 'loop-capture'),
              ),
          );
          for (const parameter of graph.initialParameters ?? []) {
            if (
              restoredLoopIds.has(parameter.nodeId) &&
              engine.manifold_set_node_parameter(
                parameter.nodeId,
                parameter.id,
                parameter.value,
              ) !== 1
            ) {
              throw new Error('Loop control restoration failed');
            }
          }
          for (const { sourceNodeId, nodeId } of data.sampleBindings ?? []) {
            if (!this.shareSample(sourceNodeId, nodeId)) {
              throw new Error('Sample binding failed');
            }
          }
          this.refreshViews();
          for (const partials of data.partials == null
            ? []
            : Array.isArray(data.partials)
              ? data.partials
              : [data.partials]) {
            if (!this.uploadPartials(partials)) throw new Error('Invalid initial partial set');
          }
          for (const res of data.nodeResources ?? []) {
            if (
              !this.uploadResource(
                res.nodeId,
                res.slot ?? 0,
                res.kind,
                res.meta ?? [],
                res.data ?? [],
              )
            ) {
              throw new Error('Invalid initial node resource');
            }
          }
          for (const temporal of data.temporals ?? []) {
            if (
              !this.uploadTemporalFrames({
                nodeId: temporal.nodeId,
                frames: temporal.frames,
                packed: temporal.rawFrames,
                recipe: temporal.rawRecipe,
              }) ||
              !this.sendCommand(temporal.nodeId, 2, [temporal.speed])
            ) {
              throw new Error('Invalid initial Main source motion');
            }
          }
          this.port.postMessage({ type: 'ready' });
        } else if (data.type === 'attach-sab') {
          if (
            typeof SharedArrayBuffer !== 'undefined' &&
            data.buffer instanceof SharedArrayBuffer
          ) {
            const words = new Int32Array(data.buffer);
            const slots = words[2];
            if (slots > 0 && (slots & (slots - 1)) === 0) {
              this.sabWords = words;
              this.sabMask = slots - 1;
            }
          }
        } else if (data.type === 'parameter-request' && this.engine) {
          const accepted =
            Number.isInteger(data.nodeId) &&
            Number.isInteger(data.id) &&
            Number.isFinite(data.value) &&
            this.engine.manifold_set_node_parameter(data.nodeId, data.id, data.value) === 1;
          if (accepted) this.parameterValues.get(data.nodeId)?.set(data.id, data.value);
          this.port.postMessage({ type: 'parameter-applied', requestId: data.requestId, accepted });
        } else if (data.type === 'parameter-batch-request' && this.engine) {
          const updates = data.updates;
          let accepted =
            Array.isArray(updates) &&
            updates.length > 0 &&
            updates.length <= this.batchOldValues.length;
          if (accepted) {
            for (let index = 0; index < updates.length; index++) {
              const update = updates[index];
              const values = this.parameterValues.get(update.nodeId);
              if (
                !Number.isInteger(update.nodeId) ||
                !Number.isInteger(update.id) ||
                !Number.isFinite(update.value) ||
                !values?.has(update.id)
              ) {
                accepted = false;
                break;
              }
              for (let earlier = 0; earlier < index; earlier++) {
                if (updates[earlier].nodeId === update.nodeId && updates[earlier].id === update.id)
                  accepted = false;
              }
              if (!accepted) break;
              this.batchOldValues[index] = values.get(update.id);
            }
          }
          if (accepted) {
            let applied = 0;
            for (const update of updates) {
              if (
                this.engine.manifold_set_node_parameter(update.nodeId, update.id, update.value) !==
                1
              ) {
                accepted = false;
                break;
              }
              applied++;
            }
            if (!accepted) {
              for (let index = applied - 1; index >= 0; index--) {
                const edit = updates[index];
                if (
                  this.engine.manifold_set_node_parameter(
                    edit.nodeId,
                    edit.id,
                    this.batchOldValues[index],
                  ) !== 1
                )
                  throw new Error('Graph parameter rollback failed');
              }
            } else {
              for (const edit of updates)
                this.parameterValues.get(edit.nodeId).set(edit.id, edit.value);
            }
          }
          this.port.postMessage({
            type: 'parameter-batch-applied',
            requestId: data.requestId,
            accepted,
          });
        } else if (data.type === 'parameter' && this.engine) {
          if (this.engine.manifold_set_node_parameter(data.nodeId, data.id, data.value) === 1)
            this.parameterValues.get(data.nodeId)?.set(data.id, data.value);
        } else if (data.type === 'parameter-batch' && this.engine) {
          if (!Array.isArray(data.updates) || data.updates.length > this.batchOldValues.length)
            throw new Error('Invalid parameter batch');
          for (const update of data.updates) {
            if (
              !Number.isInteger(update.nodeId) ||
              !Number.isInteger(update.id) ||
              !Number.isFinite(update.value)
            ) {
              throw new Error('Invalid parameter update');
            }
          }
          for (const update of data.updates) {
            if (
              this.engine.manifold_set_node_parameter(update.nodeId, update.id, update.value) === 1
            )
              this.parameterValues.get(update.nodeId)?.set(update.id, update.value);
          }
        } else if (data.type === 'partials' && this.engine) {
          const accepted = this.uploadPartials(data);
          this.port.postMessage({ type: 'partials-applied', requestId: data.requestId, accepted });
        } else if (data.type === 'temporal-targets' && this.engine) {
          const accepted = this.uploadTemporalTargets(data);
          this.port.postMessage({ type: 'temporal-applied', requestId: data.requestId, accepted });
        } else if (data.type === 'temporal-frames' && this.engine) {
          const accepted = this.uploadTemporalFrames(data);
          this.port.postMessage({ type: 'temporal-applied', requestId: data.requestId, accepted });
        } else if (data.type === 'temporal-clear' && this.engine) {
          const accepted = this.sendCommand(data.nodeId, 1, []);
          this.port.postMessage({ type: 'temporal-applied', requestId: data.requestId, accepted });
        } else if (data.type === 'temporal-speed' && this.engine) {
          if (!this.sendCommand(data.nodeId, 2, [data.speed])) {
            throw new Error('Temporal speed rejected');
          }
        } else if (data.type === 'route') {
          const accepted =
            this.engine?.manifold_set_route_from(
              data.to,
              data.port,
              data.from ?? 0,
              data.outputPort ?? 0,
            ) === 1;
          this.port.postMessage({ type: 'route-applied', requestId: data.requestId, accepted });
        } else if (data.type === 'event' && this.engine) {
          this.queueEvent(data);
        } else if (data.type === 'meter-request' && this.engine) {
          const count = Math.min(33, Math.max(1, data.count ?? 8));
          const values = Array.from({ length: count }, (_, band) =>
            this.engine.manifold_get_node_meter(data.nodeId, band),
          );
          const active = this.engine.manifold_node_active(data.nodeId) === 1;
          this.port.postMessage({ type: 'meters', nodeId: data.nodeId, values, active });
        } else if (data.type === 'midi-trace-request' && this.engine) {
          const count = this.engine.manifold_midi_trace_count();
          const events = Array.from({ length: count }, (_, index) => {
            const fields = Array.from({ length: 8 }, (_, field) =>
              this.engine.manifold_midi_trace_field(index, field),
            );
            return {
              sequence: fields[0],
              nodeId: fields[1],
              offset: fields[2],
              kind: fields[3],
              channel: fields[4],
              note: fields[5],
              velocity: fields[6],
              emitted: fields[7] === 1,
            };
          });
          this.port.postMessage({ type: 'midi-trace', events });
        } else if (data.type === 'eq8-response-request' && this.engine) {
          for (let bin = 0; bin < this.eqResponse.length; bin++) {
            this.eqResponse[bin] = this.engine.manifold_get_node_meter(data.nodeId, bin);
          }
          this.port.postMessage({
            type: 'eq8-response',
            nodeId: data.nodeId,
            values: this.eqResponse,
          });
        } else if (data.type === 'sample-replace-begin' && this.engine) {
          const bindingTargets = data.bindingTargets ?? [];
          const sourceType = this.nodeTypes.get(data.nodeId);
          const accepted =
            !this.sampleReplace &&
            Number.isInteger(data.requestId) &&
            data.stereo instanceof Float32Array &&
            data.stereo.length >= 2 &&
            data.stereo.length % 2 === 0 &&
            (sourceType === 'sample-region' ||
              sourceType === 'sample-instrument' ||
              sourceType === 'sample-slicer') &&
            Array.isArray(bindingTargets) &&
            bindingTargets.length <= 127 &&
            bindingTargets.every(
              (nodeId) => Number.isInteger(nodeId) && nodeId > 0 && nodeId !== data.nodeId,
            ) &&
            new Set(bindingTargets).size === bindingTargets.length &&
            (bindingTargets.length === 0 ||
              ((sourceType === 'sample-region' || sourceType === 'sample-slicer') &&
                bindingTargets.every((nodeId) => this.nodeTypes.get(nodeId) === sourceType))) &&
            this.sendCommand(data.nodeId, 1, [data.stereo.length / 2, data.sourceRate]);
          if (accepted) {
            this.sampleReplace = {
              requestId: data.requestId,
              nodeId: data.nodeId,
              bindingTargets,
              stereo: data.stereo,
              offset: 0,
            };
            this.refreshViews();
          }
          this.port.postMessage({
            type: accepted ? 'sample-replace-started' : 'sample-replaced',
            requestId: data.requestId,
            ...(accepted ? {} : { accepted: false, message: 'Sample replacement unavailable.' }),
          });
        } else if (data.type === 'sample-replace-step' && this.engine) {
          const job = this.sampleReplace;
          if (!job || job.requestId !== data.requestId || job.offset >= job.stereo.length / 2) {
            throw new Error('Sample replacement step is unavailable.');
          }
          const count = Math.min(4096, job.stereo.length / 2 - job.offset);
          const chunk = job.stereo.subarray(job.offset * 2, (job.offset + count) * 2);
          if (!this.uploadResource(job.nodeId, 2, NODE_RESOURCE.STEREO_PCM, [job.offset], chunk)) {
            throw new Error('Decoded sample contains invalid PCM.');
          }
          job.offset += count;
          this.port.postMessage({
            type: 'sample-replace-progress',
            requestId: data.requestId,
            done: job.offset === job.stereo.length / 2,
          });
        } else if (data.type === 'sample-replace-commit' && this.engine) {
          const job = this.sampleReplace;
          if (!job || job.requestId !== data.requestId || job.offset !== job.stereo.length / 2) {
            throw new Error('Sample replacement has not finished copying.');
          }
          let accepted = this.sendCommand(job.nodeId, 2, []);
          if (accepted)
            for (const target of job.bindingTargets) {
              accepted = this.shareSample(job.nodeId, target) && accepted;
            }
          this.sampleReplace = null;
          this.port.postMessage({
            type: 'sample-replaced',
            requestId: data.requestId,
            accepted,
            ...(accepted ? {} : { message: 'Rust rejected the decoded sample.' }),
          });
        } else if (data.type === 'sample-replace-cancel' && this.engine) {
          if (this.sampleReplace?.requestId === data.requestId) {
            const nodeId = this.sampleReplace.nodeId;
            this.sampleReplace = null;
            this.sendCommand(nodeId, 3, []);
          }
        } else if (data.type === 'capture-request' && this.engine) {
          const frames = this.captureLength(data.nodeId);
          if (!frames) {
            this.port.postMessage({
              type: 'capture-error',
              message: 'Stop recording a take before sending it to the sampler.',
            });
            return;
          }
          const stereo = this.exportCaptureBuffer(data.nodeId, 0, 0, frames);
          if (!stereo) throw new Error('Captured take changed during export');
          this.port.postMessage(
            { type: 'capture', nodeId: data.nodeId, sourceRate: sampleRate, stereo },
            [stereo.buffer],
          );
        } else if (data.type === 'capture-publish' && this.engine) {
          const frames = this.captureLength(data.captureId);
          const stereo =
            data.captureId !== data.instrumentId &&
            frames > 0 &&
            this.nodeTypes.get(data.instrumentId) === 'sample-instrument'
              ? this.exportCaptureBuffer(data.captureId, 0, 0, frames)
              : null;
          const accepted =
            stereo != null &&
            this.uploadResource(
              data.instrumentId,
              1,
              NODE_RESOURCE.STEREO_PCM,
              [sampleRate],
              stereo,
            );
          this.refreshViews();
          this.port.postMessage({ type: 'capture-published', requestId: data.requestId, accepted });
        } else if (data.type === 'capture-cursor-request' && this.engine) {
          const startOffset = this.captureWriteOffset(data.captureId);
          const capacity = this.captureCapacity(data.captureId);
          this.port.postMessage({
            type: 'capture-cursor',
            requestId: data.requestId,
            accepted: capacity > 0 && startOffset < capacity,
            startOffset,
            capacity,
          });
        } else if (data.type === 'capture-free-arm' && this.engine) {
          const startOffset = this.captureWriteOffset(data.captureId);
          const capacity = this.captureCapacity(data.captureId);
          const accepted = capacity > 0 && startOffset < capacity;
          if (accepted) this.freeCapture = { captureId: data.captureId, startOffset, capacity };
          this.port.postMessage({
            type: 'capture-free-armed',
            requestId: data.requestId,
            accepted,
            startOffset,
            capacity,
          });
        } else if (data.type === 'capture-free-cancel') {
          this.freeCapture = null;
        } else if (data.type === 'loop-snapshot-start' && this.engine) {
          const frames = this.captureLength(data.captureId);
          if (frames === 0) {
            this.port.postMessage({ type: 'loop-snapshot-empty', requestId: data.requestId });
            return;
          }
          const accepted = frames > 0 && this.sendCommand(data.captureId, 2, [frames]);
          this.port.postMessage({
            type: 'capture-stage-started',
            requestId: data.requestId,
            accepted,
          });
        } else if (data.type === 'capture-publish-live' && this.engine) {
          const free = data.freeStop ? this.freeCapture : null;
          const endOffset =
            free?.captureId === data.captureId ? this.captureWriteOffset(data.captureId) : 0;
          const freeFrames =
            free && endOffset < free.capacity
              ? freeFramesFromOffsets(free.startOffset, endOffset, free.capacity)
              : 0;
          const manualOffset = data.manualStartOffsetFrames;
          const manualFree = Number.isSafeInteger(manualOffset) && manualOffset !== 0;
          const manualCapacity = manualFree ? this.captureCapacity(data.captureId) : 0;
          const manualEnd =
            manualFree && manualCapacity > 0 ? this.captureWriteOffset(data.captureId) : 0;
          const manualFrames =
            manualFree && manualOffset < 0
              ? -manualOffset
              : manualFree && manualOffset < manualCapacity && manualEnd < manualCapacity
                ? freeFramesFromOffsets(manualOffset, manualEnd, manualCapacity)
                : 0;
          const barsRequested = data.windowBars !== undefined;
          const numerator = data.meterNumerator ?? 4;
          const denominator = data.meterDenominator ?? 4;
          const requestedFrames = data.freeStop
            ? freeFrames
            : manualFree
              ? manualFrames
              : barsRequested
                ? meterFrames(sampleRate, data.tempoBpm, numerator, denominator, data.windowBars)
                : Number.isFinite(data.windowSeconds) && data.windowSeconds > 0
                  ? Math.round(data.windowSeconds * sampleRate)
                  : 0;
          const cap = this.captureCapacity(data.captureId);
          const validWindow = data.freeStop
            ? freeFrames > 0
            : manualFree
              ? manualFrames > 0 && manualFrames <= manualCapacity
              : !barsRequested ||
                (Number.isFinite(data.tempoBpm) &&
                  data.tempoBpm >= 20 &&
                  data.tempoBpm <= 300 &&
                  Number.isFinite(data.windowBars) &&
                  data.windowBars > 0 &&
                  Number.isInteger(numerator) &&
                  numerator >= 1 &&
                  numerator <= 128 &&
                  Number.isInteger(denominator) &&
                  denominator >= 1 &&
                  denominator <= 128 &&
                  requestedFrames > 0 &&
                  requestedFrames <= cap);
          const accepted =
            validWindow &&
            Number.isSafeInteger(requestedFrames) &&
            requestedFrames > 0 &&
            requestedFrames <= cap &&
            this.sendCommand(data.captureId, 2, [requestedFrames]);
          if (accepted && data.freeStop) this.freeCapture = null;
          this.refreshViews();
          this.port.postMessage({
            type: 'capture-stage-started',
            requestId: data.requestId,
            accepted,
            freeWindow:
              accepted && data.freeStop
                ? {
                    startOffset: free.startOffset,
                    endOffset,
                    capacity: free.capacity,
                    frames: requestedFrames,
                  }
                : undefined,
          });
        } else if (data.type === 'capture-stage-status' && this.engine) {
          const state = this.captureStageStatus(data.captureId);
          const frames = state === 2 ? this.captureStagedLength(data.captureId) : 0;
          this.port.postMessage({
            type: 'capture-stage-status',
            requestId: data.requestId,
            state,
            frames,
          });
        } else if (data.type === 'capture-stage-chunk' && this.engine) {
          const length = this.captureStagedLength(data.captureId);
          if (
            !Number.isInteger(data.offset) ||
            !Number.isInteger(data.frames) ||
            data.offset < 0 ||
            data.frames < 1 ||
            data.frames > this.capacity * 8 ||
            data.offset + data.frames > length
          ) {
            throw new Error('Invalid staged capture chunk');
          }
          const stereo = this.exportCaptureBuffer(data.captureId, 1, data.offset, data.frames);
          if (!stereo) throw new Error('Staged capture changed during export');
          this.port.postMessage(
            { type: 'capture-stage-chunk', requestId: data.requestId, offset: data.offset, stereo },
            [stereo.buffer],
          );
        } else if (data.type === 'capture-stage-commit' && this.engine) {
          const frames = !this.captureCommit ? this.captureStagedLength(data.captureId) : 0;
          const stereo =
            data.captureId !== data.instrumentId &&
            frames > 0 &&
            this.nodeTypes.get(data.instrumentId) === 'sample-instrument'
              ? this.exportCaptureBuffer(data.captureId, 1, 0, frames)
              : null;
          const accepted =
            stereo != null &&
            this.uploadResource(
              data.instrumentId,
              1,
              NODE_RESOURCE.STEREO_PCM,
              [sampleRate],
              stereo,
            );
          if (accepted) this.sendCommand(data.captureId, 4, []);
          this.refreshViews();
          this.port.postMessage({
            type: 'capture-published',
            requestId: data.requestId,
            accepted,
            sourceRate: sampleRate,
          });
        } else if (data.type === 'capture-stage-commit-bounded' && this.engine) {
          const frames = this.captureStagedLength(data.captureId);
          const accepted =
            !this.captureCommit &&
            frames > 0 &&
            data.captureId !== data.instrumentId &&
            this.nodeTypes.get(data.instrumentId) === 'sample-instrument';
          if (accepted) {
            this.captureCommit = {
              requestId: data.requestId,
              captureId: data.captureId,
              instrumentId: data.instrumentId,
              sourceRate: sampleRate,
              frames,
              copied: 0,
              stereo: new Float32Array(frames * 2),
              phase: 'copying',
            };
            this.port.postMessage({
              type: 'capture-stage-commit-started',
              requestId: data.requestId,
            });
          } else {
            this.port.postMessage({
              type: 'capture-published',
              requestId: data.requestId,
              accepted: false,
            });
          }
        } else if (data.type === 'capture-stage-commit-status' && this.engine) {
          const phase =
            this.captureCommit?.requestId === data.requestId ? this.captureCommit.phase : null;
          if (phase === 'failed') {
            this.port.postMessage({
              type: 'capture-published',
              requestId: data.requestId,
              accepted: false,
              message: 'Recording window changed during source preparation.',
            });
          } else {
            this.port.postMessage({
              type: 'capture-stage-commit-status',
              requestId: data.requestId,
              state: phase === 'copying' ? 1 : phase === 'ready' ? 2 : 0,
            });
          }
        } else if (data.type === 'capture-stage-commit-final' && this.engine) {
          const job = this.captureCommit;
          const ready = job?.requestId === data.requestId && job.phase === 'ready';
          if (!ready) {
            this.port.postMessage({
              type: 'capture-published',
              requestId: data.requestId,
              accepted: false,
              message: 'Recording window has not finished source preparation.',
            });
            return;
          }
          const accepted = this.uploadResource(
            job.instrumentId,
            1,
            NODE_RESOURCE.STEREO_PCM,
            [job.sourceRate],
            job.stereo,
          );
          this.sendCommand(job.captureId, 4, []);
          this.captureCommit = null;
          this.refreshViews();
          this.port.postMessage({
            type: 'capture-published',
            requestId: data.requestId,
            accepted,
            sourceRate: sampleRate,
          });
        } else if (data.type === 'capture-stage-cancel' && this.engine) {
          this.sendCommand(data.captureId, 4, []);
          if (this.captureCommit?.captureId === data.captureId) this.captureCommit = null;
        } else if (data.type === 'node-command' && this.engine) {
          const accepted = this.sendCommand(data.nodeId, data.opcode, data.args ?? []);
          this.port.postMessage({
            type: 'node-command-result',
            requestId: data.requestId,
            accepted,
          });
        } else if (data.type === 'node-resource-upload' && this.engine) {
          const accepted = this.uploadResource(
            data.nodeId,
            data.slot ?? 0,
            data.kind,
            data.meta ?? [],
            data.data ?? [],
          );
          this.port.postMessage({
            type: 'node-resource-uploaded',
            requestId: data.requestId,
            accepted,
          });
        } else if (data.type === 'node-resource-export' && this.engine) {
          const maxMeta = data.maxMeta ?? 0;
          const maxData = data.maxData ?? 0;
          const ok =
            this.engine.manifold_resource_export(
              data.nodeId,
              data.slot ?? 0,
              data.kind,
              data.offset ?? 0,
              maxMeta,
              maxData,
            ) === 1;
          if (!ok) {
            this.port.postMessage({
              type: 'node-resource-exported',
              requestId: data.requestId,
              accepted: false,
            });
            return;
          }
          const metaLen = this.engine.manifold_resource_export_meta_len();
          const dataLen = this.engine.manifold_resource_export_data_len();
          const ptr = this.engine.manifold_resource_export_ptr();
          const metaCopyLen = Math.min(metaLen, maxMeta);
          const dataCopyLen = Math.min(dataLen, maxData);
          const meta = new Float32Array(metaCopyLen);
          const payload = new Float32Array(dataCopyLen);
          if (ptr && (metaCopyLen > 0 || dataCopyLen > 0)) {
            const view = new Float32Array(
              this.engine.memory.buffer,
              ptr,
              metaCopyLen + dataCopyLen,
            );
            if (metaCopyLen > 0) meta.set(view.subarray(0, metaCopyLen));
            if (dataCopyLen > 0) payload.set(view.subarray(metaCopyLen, metaCopyLen + dataCopyLen));
          }
          this.port.postMessage(
            {
              type: 'node-resource-exported',
              requestId: data.requestId,
              accepted: true,
              meta,
              data: payload,
              metaLen,
              dataLen,
            },
            [meta.buffer, payload.buffer],
          );
        } else if (data.type === 'node-meters' && this.engine) {
          const count = Math.max(0, Math.min(64, Math.floor(data.count ?? 8)));
          const meters = new Float32Array(count);
          for (let band = 0; band < count; band++) {
            meters[band] = this.engine.manifold_get_node_meter(data.nodeId, band);
          }
          this.port.postMessage(
            {
              type: 'node-meters-result',
              requestId: data.requestId,
              accepted: true,
              meters,
            },
            [meters.buffer],
          );
        } else if (data.type === 'node-meters-batch' && this.engine) {
          const entries = Array.isArray(data.entries) ? data.entries : [];
          const counts = new Uint16Array(entries.length);
          let total = 0;
          for (let i = 0; i < entries.length; i++) {
            const count = Math.max(0, Math.min(64, Math.floor(entries[i]?.count ?? 8)));
            counts[i] = count;
            total += count;
          }
          const packed = new Float32Array(total);
          let offset = 0;
          for (let i = 0; i < entries.length; i++) {
            const nodeId = entries[i]?.nodeId | 0;
            const count = counts[i];
            for (let band = 0; band < count; band++) {
              packed[offset + band] = this.engine.manifold_get_node_meter(nodeId, band);
            }
            offset += count;
          }
          this.port.postMessage(
            {
              type: 'node-meters-batch-result',
              requestId: data.requestId,
              accepted: true,
              counts,
              packed,
            },
            [counts.buffer, packed.buffer],
          );
        } else if (data.type === 'set-idle-sleep' && this.engine) {
          if (typeof this.engine.manifold_set_idle_sleep === 'function') {
            this.engine.manifold_set_idle_sleep(data.enabled ? 1 : 0);
          }
          this.port.postMessage({
            type: 'idle-sleep-updated',
            requestId: data.requestId,
            accepted: true,
          });
        } else if (data.type === 'set-transport' && this.engine) {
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
          this.port.postMessage({
            type: 'transport-updated',
            requestId: data.requestId,
            accepted: true,
          });
        }
      } catch (error) {
        if (data.type?.startsWith('sample-replace-')) {
          if (this.sampleReplace?.requestId === data.requestId) {
            const nodeId = this.sampleReplace.nodeId;
            this.sampleReplace = null;
            if (this.engine) this.sendCommand(nodeId, 3, []);
          }
          this.port.postMessage({
            type: 'sample-replaced',
            requestId: data.requestId,
            accepted: false,
            message: String(error),
          });
        } else if (data.type === 'capture-free-arm') {
          this.port.postMessage({
            type: 'capture-free-armed',
            requestId: data.requestId,
            accepted: false,
          });
        } else if (
          data.type === 'loop-snapshot-start' ||
          data.type === 'capture-publish-live' ||
          data.type === 'capture-publish' ||
          data.type === 'capture-stage-status' ||
          data.type === 'capture-stage-chunk' ||
          data.type === 'capture-stage-commit' ||
          data.type === 'capture-stage-commit-bounded' ||
          data.type === 'capture-stage-commit-status' ||
          data.type === 'capture-stage-commit-final'
        ) {
          this.port.postMessage({
            type: 'capture-published',
            requestId: data.requestId,
            accepted: false,
            message: String(error),
          });
        } else {
          this.port.postMessage({
            type: data.type === 'capture-request' ? 'capture-error' : 'error',
            message: String(error),
          });
        }
      }
    };
  }

  captureLength(nodeId) {
    const v = this.engine.manifold_get_node_meter(nodeId, 10);
    return Number.isFinite(v) && v >= 0 ? Math.round(v) : 0;
  }

  captureCapacity(nodeId) {
    const v = this.engine.manifold_get_node_meter(nodeId, 13);
    return Number.isFinite(v) && v >= 0 ? Math.round(v) : 0;
  }

  captureWriteOffset(nodeId) {
    const v = this.engine.manifold_get_node_meter(nodeId, 14);
    return Number.isFinite(v) && v >= 0 ? Math.round(v) : 0xffffffff;
  }

  captureStageStatus(nodeId) {
    const v = this.engine.manifold_get_node_meter(nodeId, 15);
    return Number.isFinite(v) ? Math.round(v) : 0;
  }

  captureStagedLength(nodeId) {
    const v = this.engine.manifold_get_node_meter(nodeId, 16);
    return Number.isFinite(v) && v >= 0 ? Math.round(v) : 0;
  }

  exportCaptureBuffer(nodeId, slot, startOffset, frames) {
    const stereo = new Float32Array(frames * 2);
    for (let offset = 0; offset < frames; ) {
      const count = Math.min(this.capacity, frames - offset);
      if (
        this.engine.manifold_resource_export(
          nodeId,
          slot,
          NODE_RESOURCE.STEREO_PCM,
          startOffset + offset,
          1,
          count * 2,
        ) !== 1 ||
        this.engine.manifold_resource_export_data_len() !== count * 2
      ) {
        return null;
      }
      const metaLen = this.engine.manifold_resource_export_meta_len();
      const base = (this.engine.manifold_resource_export_ptr() >>> 2) + metaLen;
      stereo.set(new Float32Array(this.engine.memory.buffer, base * 4, count * 2), offset * 2);
      offset += count;
    }
    return stereo;
  }

  shareSample(sourceNodeId, targetNodeId) {
    if (sourceNodeId === targetNodeId) return false;
    if (
      this.engine.manifold_resource_export(sourceNodeId, 0, NODE_RESOURCE.STEREO_PCM, 0, 0, 0) !== 1
    )
      return false;
    const metaLen = this.engine.manifold_resource_export_meta_len();
    const dataLen = this.engine.manifold_resource_export_data_len();
    if (
      !dataLen ||
      this.engine.manifold_resource_export(
        sourceNodeId,
        0,
        NODE_RESOURCE.STEREO_PCM,
        0,
        metaLen,
        dataLen,
      ) !== 1
    ) {
      return false;
    }
    const base = this.engine.manifold_resource_export_ptr() >>> 2;
    const full = new Float32Array(this.engine.memory.buffer).slice(base, base + metaLen + dataLen);
    return this.uploadResource(
      targetNodeId,
      0,
      NODE_RESOURCE.STEREO_PCM,
      full.subarray(0, metaLen),
      full.subarray(metaLen),
    );
  }

  sendCommand(nodeId, opcode, args = []) {
    const ptr = this.engine.manifold_command_args(args.length);
    if (!ptr) return false;
    if (args.length) new Float32Array(this.engine.memory.buffer, ptr, args.length).set(args);
    return this.engine.manifold_command(nodeId, opcode, args.length) === 1;
  }

  uploadResource(nodeId, slot, kind, meta, data) {
    const metaLen = meta.length;
    const dataLen = data.length;
    const ptr = this.engine.manifold_resource_begin(nodeId, slot, kind, metaLen, dataLen);
    if (!ptr) return false;
    const view = new Float32Array(this.engine.memory.buffer, ptr, metaLen + dataLen);
    if (metaLen) view.set(meta, 0);
    if (dataLen) view.set(data, metaLen);
    const accepted = this.engine.manifold_resource_commit() === 1;
    this.refreshViews();
    return accepted;
  }

  uploadPartials(data) {
    const { nodeId, fundamental, values } = data;
    if (!Array.isArray(values) && !(values instanceof Float32Array)) return false;
    if (
      values.length % 4 !== 0 ||
      values.length > 32 * 4 ||
      !Number.isFinite(fundamental) ||
      fundamental <= 0
    )
      return false;
    return this.uploadResource(
      nodeId,
      data.target ?? 0,
      NODE_RESOURCE.PARTIAL_SET,
      [fundamental],
      values,
    );
  }

  uploadTemporalTargets(data) {
    const { nodeId, frames, values } = data;
    const stride = 2 + 32 * 4;
    if (
      !(values instanceof Float32Array) ||
      !Number.isInteger(frames) ||
      frames < 2 ||
      frames > 256 ||
      values.length !== frames * stride
    )
      return false;
    return this.uploadResource(nodeId, 0, NODE_RESOURCE.TEMPORAL_FRAMES, [frames], values);
  }

  uploadTemporalFrames(data) {
    const { nodeId, frames, packed, recipe } = data;
    if (
      !(packed instanceof Float32Array) ||
      !(recipe instanceof Float32Array) ||
      !Number.isInteger(frames) ||
      frames < 2 ||
      frames > 128 ||
      packed.length !== 1 + frames * 131 ||
      recipe.length !== 10
    )
      return false;
    const meta = new Float32Array(11);
    meta[0] = frames;
    meta.set(recipe, 1);
    return this.uploadResource(nodeId, 0, NODE_RESOURCE.TEMPORAL_RAW_FRAMES, meta, packed);
  }

  queueEvent(data) {
    const offset = Number.isFinite(data.offset) ? Math.max(0, Math.trunc(data.offset)) : 0;
    const frame =
      Number.isSafeInteger(data.frame) && data.frame >= 0 ? data.frame : currentFrame + offset;
    if (data.kind === 2) {
      let kept = 0;
      for (let index = 0; index < this.pendingCount; index++) {
        if (this.pendingNode[index] === data.nodeId && this.pendingFrame[index] >= frame) continue;
        this.pendingFrame[kept] = this.pendingFrame[index];
        this.pendingNode[kept] = this.pendingNode[index];
        this.pendingKind[kept] = this.pendingKind[index];
        this.pendingChannel[kept] = this.pendingChannel[index];
        this.pendingNote[kept] = this.pendingNote[index];
        this.pendingVelocity[kept] = this.pendingVelocity[index];
        this.pendingValue[kept] = this.pendingValue[index];
        kept++;
      }
      this.pendingCount = kept;
      if (this.pendingCount === this.eventCapacity) this.pendingCount--;
    }
    if (this.pendingCount >= this.eventCapacity) throw new Error('MIDI event queue is full');
    let index = this.pendingCount;
    while (index > 0 && this.pendingFrame[index - 1] > frame) {
      this.pendingFrame[index] = this.pendingFrame[index - 1];
      this.pendingNode[index] = this.pendingNode[index - 1];
      this.pendingKind[index] = this.pendingKind[index - 1];
      this.pendingChannel[index] = this.pendingChannel[index - 1];
      this.pendingNote[index] = this.pendingNote[index - 1];
      this.pendingVelocity[index] = this.pendingVelocity[index - 1];
      this.pendingValue[index] = this.pendingValue[index - 1];
      index--;
    }
    this.pendingFrame[index] = frame;
    this.pendingNode[index] = data.nodeId;
    this.pendingKind[index] = data.kind;
    this.pendingChannel[index] = data.channel ?? 0;
    this.pendingNote[index] = data.note ?? 0;
    this.pendingVelocity[index] = data.velocity ?? 0;
    this.pendingValue[index] = Number.isFinite(data.value) ? data.value : 0;
    this.pendingCount++;
  }

  pushDueEvents(frames) {
    const end = currentFrame + frames;
    let due = 0;
    while (due < this.pendingCount && this.pendingFrame[due] < end) {
      const offset = Math.max(0, this.pendingFrame[due] - currentFrame);
      if (
        this.engine.manifold_event_push(
          this.pendingNode[due],
          offset,
          this.pendingKind[due],
          this.pendingChannel[due],
          this.pendingNote[due],
          this.pendingVelocity[due],
          this.pendingValueBits[due],
        ) !== 1
      ) {
        this.port.postMessage({ type: 'error', message: 'Rust rejected a scheduled MIDI event' });
      }
      due++;
    }
    if (due) {
      this.pendingFrame.copyWithin(0, due, this.pendingCount);
      this.pendingNode.copyWithin(0, due, this.pendingCount);
      this.pendingKind.copyWithin(0, due, this.pendingCount);
      this.pendingChannel.copyWithin(0, due, this.pendingCount);
      this.pendingNote.copyWithin(0, due, this.pendingCount);
      this.pendingVelocity.copyWithin(0, due, this.pendingCount);
      this.pendingValue.copyWithin(0, due, this.pendingCount);
      this.pendingCount -= due;
    }
  }

  refreshViews() {
    this.inputView = new Float32Array(
      this.engine.memory.buffer,
      this.engine.manifold_input_ptr(),
      this.capacity * this.inputChannels,
    );
    this.outputView = new Float32Array(
      this.engine.memory.buffer,
      this.engine.manifold_output_ptr(),
      this.capacity * this.outputChannels,
    );
  }

  drainSharedControlRing() {
    const words = this.sabWords;
    if (!words || !this.engine) return;
    let r = Atomics.load(words, 1);
    const w = Atomics.load(words, 0);
    if (r === w) return;
    const mask = this.sabMask;
    let count = 0;
    while (r !== w) {
      const base = 16 + (r & mask) * 4;
      const cmd = words[base];
      const nodeId = words[base + 1] >>> 0;
      const arg1 = words[base + 2];
      const arg2 = words[base + 3];
      if (cmd === 1) {
        this.sabI32[0] = arg2;
        const val = this.sabF32[0];
        if (
          Number.isFinite(val) &&
          this.engine.manifold_set_node_parameter(nodeId, arg1 >>> 0, val) === 1
        ) {
          this.parameterValues.get(nodeId)?.set(arg1 >>> 0, val);
        }
      } else if (cmd === 2) {
        this.engine.manifold_event_push(
          nodeId,
          0,
          0,
          (arg1 >> 8) & 0x0f,
          arg1 & 0x7f,
          arg2 & 0x7f,
          0,
        );
      } else if (cmd === 3) {
        this.engine.manifold_event_push(nodeId, 0, 1, (arg1 >> 8) & 0x0f, arg1 & 0x7f, 0, 0);
      } else if (cmd === 4) {
        this.engine.manifold_event_push(
          nodeId,
          0,
          4,
          (arg1 >> 8) & 0x0f,
          arg1 & 0x7f,
          arg2 & 0x7f,
          0,
        );
      } else if (cmd === 5) {
        this.engine.manifold_event_push(
          nodeId,
          0,
          3,
          arg1 & 0x0f,
          arg2 & 0x7f,
          (arg2 >> 7) & 0x7f,
          0,
        );
      } else if (cmd === 6) {
        this.engine.manifold_event_push(nodeId, 0, 2, 0, 0, 0, 0);
      }
      r = (r + 1) | 0;
      count++;
    }
    Atomics.store(words, 1, r);
    Atomics.add(words, 4, count);
  }

  process(inputs, outputs) {
    const firstOut = outputs[0];
    const frames = firstOut?.[0]?.length ?? inputs[0]?.[0]?.length ?? 128;
    if (!this.engine || frames > this.capacity) {
      for (let bus = 0; bus < outputs.length; bus++) {
        for (let channel = 0; channel < outputs[bus].length; channel++)
          outputs[bus][channel].fill(0);
      }
      return true;
    }
    if (!this.inputView || this.inputView.buffer !== this.engine.memory.buffer) {
      this.refreshViews();
    }
    const buffer = this.inputView;
    let invalidIo = false;
    if (this.io) {
      let offset = 0;
      for (let bus = 0; bus < this.io.inputs.length; bus++) {
        const channels = this.io.inputs[bus].channels;
        const actual = inputs[bus];
        if (actual?.length ? actual.length !== channels : !this.io.inputs[bus].optional)
          invalidIo = true;
        for (let channel = 0; channel < channels; channel++) {
          const src = actual?.[channel];
          for (let frame = 0; frame < frames; frame++)
            buffer[offset + frame] = src ? src[frame] : 0;
          offset += this.capacity;
        }
      }
    } else {
      if (!firstOut || firstOut.length === 0) return true;
      const input = inputs[0] || [];
      const left = input[0];
      const right = input[1] || left;
      const sidechain = inputs[1] || [];
      const sideLeft = sidechain[0];
      const sideRight = sidechain[1] || sideLeft;
      for (let frame = 0; frame < frames; frame++) {
        buffer[frame] = left ? left[frame] : 0;
        buffer[this.capacity + frame] = right ? right[frame] : 0;
        buffer[this.capacity * 2 + frame] = sideLeft ? sideLeft[frame] : 0;
        buffer[this.capacity * 3 + frame] = sideRight ? sideRight[frame] : 0;
      }
    }
    this.drainSharedControlRing();
    this.pushDueEvents(frames);
    if (
      !invalidIo &&
      this.transport.valid &&
      typeof this.engine.manifold_set_transport === 'function'
    ) {
      const t = this.transport;
      const beatsPerBar = Math.max(1, t.timeSigNum * (4 / Math.max(1, t.timeSigDen)));
      const barStart = Math.floor(t.ppq / beatsPerBar) * beatsPerBar;
      this.engine.manifold_set_transport(
        t.playing ? 1 : 0,
        t.tempoBpm,
        t.ppq,
        barStart,
        t.timeSigNum,
        t.timeSigDen,
        1,
      );
    }
    if (invalidIo || this.engine.manifold_process(frames) !== 1) {
      for (let bus = 0; bus < outputs.length; bus++) {
        for (let channel = 0; channel < outputs[bus].length; channel++)
          outputs[bus][channel].fill(0);
      }
      return true;
    }
    if (this.transport.valid) {
      const t = this.transport;
      if (t.playing) {
        t.ppq += (t.tempoBpm / 60) * (frames / sampleRate);
        if (t.loopEnabled && t.loopEnd > t.loopStart && t.ppq >= t.loopEnd) {
          t.ppq = t.loopStart + ((t.ppq - t.loopStart) % (t.loopEnd - t.loopStart));
        }
      }
      this.publishTransportTelemetry();
    }
    if (!this.outputView || this.outputView.buffer !== this.engine.memory.buffer) {
      this.refreshViews();
    }
    const result = this.outputView;
    if (this.sabWords) {
      let sumSq = 0;
      let peak = 0;
      for (let frame = 0; frame < frames; frame++) {
        const l = result[frame];
        const r = this.outputChannels > 1 ? result[this.capacity + frame] : l;
        const al = l < 0 ? -l : l;
        const ar = r < 0 ? -r : r;
        if (al > peak) peak = al;
        if (ar > peak) peak = ar;
        sumSq += l * l + r * r;
      }
      const rms = Math.sqrt(sumSq / Math.max(1, frames * 2));
      this.sabF32[0] = rms;
      Atomics.store(this.sabWords, 5, this.sabI32[0]);
      this.sabF32[0] = peak;
      Atomics.store(this.sabWords, 6, this.sabI32[0]);
      const latency =
        typeof this.engine.manifold_latency === 'function' ? this.engine.manifold_latency() : 0;
      Atomics.store(this.sabWords, 7, latency | 0);
    }
    if (this.io) {
      let offset = 0;
      for (let bus = 0; bus < outputs.length; bus++) {
        for (let channel = 0; channel < outputs[bus].length; channel++) {
          const dst = outputs[bus][channel];
          for (let frame = 0; frame < frames; frame++) {
            dst[frame] = sanitizeOutputSample(result[offset + frame]);
          }
          offset += this.capacity;
        }
      }
    } else {
      for (let frame = 0; frame < frames; frame++) {
        firstOut[0][frame] = sanitizeOutputSample(result[frame]);
        if (firstOut[1]) firstOut[1][frame] = sanitizeOutputSample(result[this.capacity + frame]);
      }
    }
    if (this.captureCommit?.phase === 'copying') {
      const job = this.captureCommit;
      const stagedLen = this.captureStagedLength(job.captureId);
      if (stagedLen !== job.frames) {
        job.phase = 'failed';
      } else {
        const count = Math.min(2048, job.frames - job.copied);
        if (count > 0) {
          if (
            this.engine.manifold_resource_export(
              job.captureId,
              1,
              NODE_RESOURCE.STEREO_PCM,
              job.copied,
              1,
              count * 2,
            ) === 1 &&
            this.engine.manifold_resource_export_data_len() === count * 2
          ) {
            const metaLen = this.engine.manifold_resource_export_meta_len();
            const base = (this.engine.manifold_resource_export_ptr() >>> 2) + metaLen;
            job.stereo.set(
              new Float32Array(this.engine.memory.buffer, base * 4, count * 2),
              job.copied * 2,
            );
            job.copied += count;
          } else {
            job.phase = 'failed';
          }
        }
        if (job.phase === 'copying' && job.copied === job.frames) {
          job.phase = 'ready';
        }
      }
    }
    return true;
  }

  publishTransportTelemetry() {
    if (!this.sabWords || this.sabWords.length < 14) return;
    const t = this.transport;
    this.transportF64[0] = t.ppq;
    const seq = (Atomics.load(this.sabWords, 10) + 1) | 0;
    Atomics.store(this.sabWords, 10, seq);
    Atomics.store(this.sabWords, 8, this.transportI32[0]);
    Atomics.store(this.sabWords, 9, this.transportI32[1]);
    Atomics.store(this.sabWords, 11, t.playing ? 1 : 0);
    this.sabF32[0] = t.tempoBpm;
    Atomics.store(this.sabWords, 12, this.sabI32[0]);
    Atomics.store(this.sabWords, 13, t.valid ? 1 : 0);
    Atomics.store(this.sabWords, 10, (seq + 1) | 0);
  }
}

registerProcessor('manifold-project', ManifoldProjectProcessor);
