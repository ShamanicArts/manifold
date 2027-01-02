// @ts-self-types="./wasm-bridge.d.ts"
/**
 * Host bridge for `manifold-node-v1` dynamic `.wasm` node modules.
 * Zero allocations in `ext_process`: all staging buffers live inside each node
 * module instance (allocated once at `create`) and TypedArray views are cached.
 */

import { instantiateNodeModule } from './wasm-module-imports.js';

const textEncoder = new TextEncoder();
const textDecoder = new TextDecoder();

// 89-byte WebAssembly Multi-Memory bridge: hardware memory.copy between core
// (mem 0) and dynamic node pack (mem 1) with zero JS subarray allocations.
let multiMemModule = undefined;
function makeMultiMemCopier(coreMem, modMem) {
  if (multiMemModule === undefined) {
    try {
      multiMemModule = new WebAssembly.Module(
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
      multiMemModule = null;
    }
  }
  if (!multiMemModule || !coreMem || !modMem) return null;
  try {
    return new WebAssembly.Instance(multiMemModule, { env: { m0: coreMem, m1: modMem } }).exports;
  } catch {
    return null;
  }
}

function toBytes(source) {
  if (source instanceof Uint8Array) return source;
  if (source instanceof ArrayBuffer) return new Uint8Array(source);
  if (ArrayBuffer.isView(source))
    return new Uint8Array(source.buffer, source.byteOffset, source.byteLength);
  throw new TypeError('Expected Uint8Array or ArrayBuffer for Wasm module bytes');
}

export function createExternalNodeBridge() {
  let core = null;
  let coreBuf = null;
  let coreU8 = null;
  let coreU32 = null;
  let coreF32 = null;

  /** @type {Map<string, { mod: any, spec: any, moduleRef: WebAssembly.Module | null, bytes: Uint8Array | null }>} */
  const factories = new Map();
  /** @type {Array<any>} */
  const slots = [null]; // 1-based handles

  function bytesEqual(a, b) {
    if (!a || !b || a.length !== b.length) return false;
    for (let i = 0; i < a.length; i++) {
      if (a[i] !== b[i]) return false;
    }
    return true;
  }

  function sameModuleSource(existing, moduleRef, bytes) {
    if (moduleRef && existing.moduleRef) return existing.moduleRef === moduleRef;
    if (bytes && existing.bytes) return bytesEqual(existing.bytes, bytes);
    return false;
  }

  function syncCoreViews() {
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
      syncCoreViews();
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
        const k0 = p * 2;
        const src0 = coreU32[inBase + k0];
        const dst0 = slot.inIdx[k0];
        if (src0) {
          inMask |= 1 << p;
          if (dst0 >= 0) copier.c01(dst0 << 2, src0, bytes0);
        }
        if (kind === 0) {
          const k1 = k0 + 1;
          const src1 = coreU32[inBase + k1];
          const dst1 = slot.inIdx[k1];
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
      syncCoreViews();
      for (let p = 0; p < outCount; p++) {
        const kind = slot.outKind[p];
        const bytes0 = (kind === 1 ? 131 : kind === 2 ? frames << 2 : frames) << 2;
        const k0 = p * 2;
        const dst0 = coreU32[outBase + k0];
        const src0 = slot.outIdx[k0];
        if (dst0 && src0 >= 0) copier.c10(dst0, src0 << 2, bytes0);
        if (kind === 0) {
          const k1 = k0 + 1;
          const dst1 = coreU32[outBase + k1];
          const src1 = slot.outIdx[k1];
          if (dst1 && src1 >= 0) copier.c10(dst1, src1 << 2, frames << 2);
        }
      }
      return;
    }
    const modF32 = syncModF32(slot);
    for (let p = 0; p < inCount; p++) {
      const kind = slot.inKind[p];
      const len = kind === 1 ? 131 : kind === 2 ? frames << 2 : frames;
      const k0 = p * 2;
      const src0 = coreU32[inBase + k0] >>> 2;
      const dst0 = slot.inIdx[k0];
      if (src0) {
        inMask |= 1 << p;
        if (dst0 >= 0) modF32.set(coreF32.subarray(src0, src0 + len), dst0);
      }
      if (kind === 0) {
        const k1 = k0 + 1;
        const src1 = coreU32[inBase + k1] >>> 2;
        const dst1 = slot.inIdx[k1];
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
    syncCoreViews();
    for (let p = 0; p < outCount; p++) {
      const kind = slot.outKind[p];
      const len = kind === 1 ? 131 : kind === 2 ? frames << 2 : frames;
      const k0 = p * 2;
      const dst0 = coreU32[outBase + k0] >>> 2;
      const src0 = slot.outIdx[k0];
      if (dst0 && src0 >= 0) {
        coreF32.set(modOutF32.subarray(src0, src0 + len), dst0);
      }
      if (kind === 0) {
        const k1 = k0 + 1;
        const dst1 = coreU32[outBase + k1] >>> 2;
        const src1 = slot.outIdx[k1];
        if (dst1 && src1 >= 0) {
          coreF32.set(modOutF32.subarray(src1, src1 + frames), dst1);
        }
      }
    }
  }

  const imports = {
    manifold_ext: {
      ext_create(typePtr, typeLen, cfgPtr, cfgLen, sampleRate, maxFrames) {
        if (!core) return 0;
        syncCoreViews();
        const typeId = textDecoder.decode(coreU8.subarray(typePtr, typePtr + typeLen));
        const entry = factories.get(typeId);
        if (!entry) return 0;

        const { mod, spec } = entry;
        const typeBytes = textEncoder.encode(typeId);
        const cfgBytes = coreU8.subarray(cfgPtr, cfgPtr + cfgLen);
        const total = typeBytes.length + cfgBytes.length;
        const modBufPtr = mod.manifold_node_buffer(total);
        if (!modBufPtr) return 0;
        const modU8 = new Uint8Array(mod.memory.buffer);
        modU8.set(typeBytes, modBufPtr);
        modU8.set(cfgBytes, modBufPtr + typeBytes.length);

        const modHandle = mod.manifold_node_create(
          modBufPtr,
          typeBytes.length,
          modBufPtr + typeBytes.length,
          cfgBytes.length,
          sampleRate,
          maxFrames,
        );
        if (!modHandle) return 0;

        const inPorts = spec.inputs.length;
        const outPorts = spec.outputs.length;
        const inIdx = new Int32Array(inPorts * 2);
        const outIdx = new Int32Array(outPorts * 2);
        const inKind = new Uint8Array(inPorts);
        const outKind = new Uint8Array(outPorts);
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
        syncCoreViews();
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
        syncCoreViews();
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
        const slot = slots[handle];
        return slot ? slot.fnSetParam(slot.modHandle, id, value) : 0;
      },

      ext_set_parameter_stereo(handle, id, left, right) {
        const slot = slots[handle];
        if (!slot) return 0;
        if (slot.fnSetParamStereo) {
          return slot.fnSetParamStereo(slot.modHandle, id, left, right);
        }
        return slot.fnSetParam(slot.modHandle, id, 0.5 * (left + right));
      },

      ext_parameter_target(handle, id) {
        const slot = slots[handle];
        return slot ? slot.fnParamTarget(slot.modHandle, id) : Number.NaN;
      },

      ext_send_event(handle, kind, a, b, c, value) {
        const slot = slots[handle];
        if (slot) slot.fnSendEvent(slot.modHandle, kind, a, b, c, value);
      },

      ext_drain_midi(handle, outPtr, maxEvents, offsetsPtr) {
        const slot = slots[handle];
        if (!slot || !core || !slot.fnDrainMidi) return 0;
        const count = slot.fnDrainMidi(slot.modHandle, maxEvents) >>> 0;
        if (!count || count > maxEvents) return 0;
        syncCoreViews();
        syncModF32(slot);
        const modU32 = slot.modU32;
        const src = slot.fnMidiOutPtr() >>> 2;
        const dst = outPtr >>> 2;
        const words = count * 6;
        for (let i = 0; i < words; i++) coreU32[dst + i] = modU32[src + i];
        if (offsetsPtr && slot.fnMidiOutOffsetsPtr) {
          const times = slot.fnMidiOutOffsetsPtr() >>> 2;
          const offsets = offsetsPtr >>> 2;
          if (times && times + count <= modU32.length) {
            for (let i = 0; i < count; i++) coreU32[offsets + i] = modU32[times + i];
          }
        }
        return count;
      },

      ext_reset(handle) {
        const slot = slots[handle];
        if (slot) slot.fnReset(slot.modHandle);
      },

      ext_meter(handle, band) {
        const slot = slots[handle];
        return slot ? slot.fnMeter(slot.modHandle, band) : Number.NaN;
      },

      ext_latency(handle) {
        const slot = slots[handle];
        return slot && slot.fnLatency ? slot.fnLatency(slot.modHandle) >>> 0 : 0;
      },

      ext_tail(handle) {
        const slot = slots[handle];
        if (!slot) return 0;
        if (slot.fnTail) return slot.fnTail(slot.modHandle) >>> 0;
        return slot.fnLatency ? slot.fnLatency(slot.modHandle) >>> 0 : 0;
      },

      ext_set_quality_tier(handle, tier) {
        const slot = slots[handle];
        if (slot && slot.fnSetQualityTier) {
          slot.fnSetQualityTier(tier >>> 0);
        }
      },

      ext_set_transport(handle, playing, tempoBpm, ppq, barStart, tsigNum, tsigDen, valid) {
        const slot = slots[handle];
        if (slot && slot.fnSetTransport) {
          slot.fnSetTransport(playing, tempoBpm, ppq, barStart, tsigNum, tsigDen, valid);
        }
      },

      // Typed resource port (PCM, tables): called between process blocks only.
      // Modules built before the resource port simply reject uploads.
      ext_receive_resource(handle, resourceSlot, kind, metaPtr, metaLen, dataPtr, dataLen) {
        const slot = slots[handle];
        if (
          !slot ||
          !core ||
          typeof slot.mod.manifold_node_receive_resource !== 'function' ||
          typeof slot.mod.manifold_node_resource_buffer !== 'function'
        )
          return 0;
        const dst = slot.mod.manifold_node_resource_buffer(metaLen + dataLen);
        const total = metaLen + dataLen;
        if (total > 0 && !dst) return 0;
        syncCoreViews();
        if (total > 0) {
          const modF32 = new Float32Array(slot.mod.memory.buffer);
          modF32.set(coreF32.subarray(metaPtr >>> 2, (metaPtr >>> 2) + metaLen), dst >>> 2);
          modF32.set(
            coreF32.subarray(dataPtr >>> 2, (dataPtr >>> 2) + dataLen),
            (dst >>> 2) + metaLen,
          );
        }
        if (slot.mod.manifold_node_receive_resource.length === 7) {
          return slot.mod.manifold_node_receive_resource(
            slot.modHandle,
            resourceSlot,
            kind,
            dst,
            metaLen,
            dst + metaLen * 4,
            dataLen,
          );
        }
        return slot.mod.manifold_node_receive_resource(
          slot.modHandle,
          resourceSlot,
          kind,
          metaLen,
          dataLen,
        );
      },

      ext_apply_command(handle, opcode, argsPtr, argsLen) {
        const slot = slots[handle];
        if (
          !slot ||
          !core ||
          typeof slot.mod.manifold_node_apply_command !== 'function' ||
          typeof slot.mod.manifold_node_resource_buffer !== 'function'
        )
          return 0;
        const dst = slot.mod.manifold_node_resource_buffer(argsLen);
        if (argsLen > 0 && !dst) return 0;
        syncCoreViews();
        if (argsLen > 0) {
          new Float32Array(slot.mod.memory.buffer).set(
            coreF32.subarray(argsPtr >>> 2, (argsPtr >>> 2) + argsLen),
            dst >>> 2,
          );
        }
        if (slot.mod.manifold_node_apply_command.length === 4) {
          return slot.mod.manifold_node_apply_command(slot.modHandle, opcode, dst, argsLen);
        }
        return slot.mod.manifold_node_apply_command(slot.modHandle, opcode, argsLen);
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
        const slot = slots[handle];
        if (!slot || !core || typeof slot.mod.manifold_node_export_resource !== 'function')
          return 0;
        if (
          slot.mod.manifold_node_export_resource(
            slot.modHandle,
            resourceSlot,
            kind,
            offset,
            metaCap,
            dataCap,
          ) !== 1
        )
          return 0;
        const metaLen = slot.mod.manifold_node_export_meta_len();
        const dataLen = slot.mod.manifold_node_export_data_len();
        syncCoreViews();
        const srcBase = slot.mod.manifold_node_export_ptr() >>> 2;
        const modF32 = new Float32Array(slot.mod.memory.buffer);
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
          syncCoreViews();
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
  // JSR's npm-compat Wasm rewriter prefixes bare import module names (`manifold_ext` -> `./manifold_ext`).
  imports['./manifold_ext'] = imports.manifold_ext;

  function bindCore(coreExports) {
    core = coreExports;
    coreBuf = null;
  }

  async function loadModule(wasmBytesOrModule) {
    if (!core) throw new Error('Bind core manifold.wasm before loading node modules');
    const moduleRef = wasmBytesOrModule instanceof WebAssembly.Module ? wasmBytesOrModule : null;
    const rawBytes = moduleRef ? null : toBytes(wasmBytesOrModule).slice();
    const instance = await instantiateNodeModule(moduleRef ?? rawBytes);
    const mod = instance.exports;
    if (mod.manifold_node_abi_version?.() !== 1) {
      throw new Error('Incompatible Manifold node module ABI (expected manifold-node-v1)');
    }
    const len = mod.manifold_node_manifest_len();
    if (!len) throw new Error('Node module exported an empty manifest');
    const modPtr = mod.manifold_node_buffer(len);
    if (!modPtr) throw new Error('Node module manifest exceeds staging limit');
    const copied = mod.manifold_node_manifest_copy(modPtr, len);
    if (copied !== len) throw new Error('Failed to read node module manifest');
    const manifestBytes = new Uint8Array(mod.memory.buffer, modPtr, len).slice();
    const manifest = JSON.parse(textDecoder.decode(manifestBytes));
    const specs = manifest.nodes ?? [];

    for (const spec of specs) {
      const existing = factories.get(spec.typeId);
      if (existing && !sameModuleSource(existing, moduleRef, rawBytes)) {
        throw new Error(`Cannot override already-registered custom node typeId "${spec.typeId}"`);
      }
    }

    const corePtr = core.manifold_custom_buffer(manifestBytes.length);
    new Uint8Array(core.memory.buffer, corePtr, manifestBytes.length).set(manifestBytes);
    if (core.manifold_register_external_node(corePtr, manifestBytes.length) !== 1) {
      throw new Error('manifold.wasm rejected external node module manifest');
    }
    for (const spec of specs) {
      factories.set(spec.typeId, { mod, spec, moduleRef, bytes: rawBytes });
    }
    return manifest;
  }

  function registerExports(mod) {
    if (!mod || mod.manifold_node_abi_version?.() !== 1) {
      throw new Error('Incompatible Manifold node module ABI (expected manifold-node-v1)');
    }
    const len = mod.manifold_node_manifest_len();
    if (!len) throw new Error('Node module exported an empty manifest');
    const modPtr = mod.manifold_node_buffer(len);
    if (!modPtr) throw new Error('Node module manifest exceeds staging limit');
    const copied = mod.manifold_node_manifest_copy(modPtr, len);
    if (copied !== len) throw new Error('Failed to read node module manifest');
    const manifestBytes = new Uint8Array(mod.memory.buffer, modPtr, len).slice();
    const manifest = JSON.parse(textDecoder.decode(manifestBytes));
    const specs = manifest.nodes ?? [];
    for (const spec of specs) {
      const existing = factories.get(spec.typeId);
      if (existing && existing.mod !== mod) {
        throw new Error(`Cannot override already-registered custom node typeId "${spec.typeId}"`);
      }
      factories.set(spec.typeId, { mod, spec, moduleRef: null, bytes: null });
    }
    return manifest;
  }

  function hasExternalType(typeId) {
    return factories.has(typeId);
  }

  function addCustomNode(nodeId, typeId, config = {}) {
    const typeBytes = textEncoder.encode(typeId);
    const cfgBytes = textEncoder.encode(JSON.stringify(config ?? {}));
    const ptr = core.manifold_custom_buffer(typeBytes.length + cfgBytes.length);
    const u8 = new Uint8Array(core.memory.buffer);
    u8.set(typeBytes, ptr);
    u8.set(cfgBytes, ptr + typeBytes.length);
    return (
      core.manifold_graph_custom_node(
        nodeId,
        ptr,
        typeBytes.length,
        ptr + typeBytes.length,
        cfgBytes.length,
      ) === 1
    );
  }

  function destroyAll() {
    for (let i = 1; i < slots.length; i++) {
      const slot = slots[i];
      if (slot) {
        slot.mod.manifold_node_destroy(slot.modHandle);
        slots[i] = null;
      }
    }
  }

  return {
    imports,
    bindCore,
    attachCore: bindCore,
    loadModule,
    registerExports,
    hasExternalType,
    addCustomNode,
    destroyAll,
  };
}

/** Resource kinds understood by `CustomNode::receive_resource` / `export_resource` (manifold_node::resource). */
export const NODE_RESOURCE = Object.freeze({
  /** Interleaved stereo PCM `[L0, R0, L1, R1, ...]`; meta `[sourceRate, ...node-specific]`. */
  STEREO_PCM: 1,
  /** Harmonic partial table; meta `[fundamentalHz, targetIndex]`, data `[ratio, amp, phase, detune, ...]`. */
  PARTIAL_SET: 2,
  /** Prepared temporal partial frames; meta `[frameCount]`, data = packed frames. */
  TEMPORAL_FRAMES: 3,
  /** Raw temporal frames + recipe; meta `[frameCount, recipeLen]`, data `[recipe..., frames...]`. */
  TEMPORAL_RAW_FRAMES: 4,
  /** Peak envelope bins (`0..1`) for waveforms or capture strips. */
  PEAKS: 5,
  /** Custom stereo tap table (`[leftMs, rightMs, gain, ...]`, 3 floats per tap). */
  TAP_TABLE: 6,
  /** Custom 2D wavetable bank: meta `[frameCount, frameSize]`, data = concatenated frames. */
  WAVETABLE: 7,
  /** Custom modal resonator table (`[ratio, decayMult, amp, ...]`, 3 floats per mode). */
  MODAL_TABLE: 8,
  /** MSEG breakpoints (`[x, y, curve, ...]`, 3 floats per point; meta `[sustainIdx, loopStart, loopEnd]`). */
  MSEG_POINTS: 9,
  /** Opaque node-defined state blob serialized as packed `f32` words (e.g., mod-matrix / hosted plugin state). */
  OPAQUE_STATE: 10,
  /** Flat modulation telemetry snapshot exported from graph-level `nodeId = 0`. */
  MOD_TELEMETRY: 11,
  VOICE_TELEMETRY: 12,
  /** Compiled RT patch morph bank installed on graph-level `nodeId = 0, slot = 0`. */
  MORPH_BANK: 13,
  /** Solved RT morph telemetry snapshot exported from graph-level `nodeId = 0, slot = 0`. */
  MORPH_TELEMETRY: 14,
});

/** Graph-level command opcodes addressed to `nodeId = 0` (`manifold_node::graph_cmd`). */
export const GRAPH_CMD = Object.freeze({
  MOD_REGISTER_SOURCE: 1,
  MOD_SET_ROUTE: 2,
  MOD_REMOVE_ROUTE: 3,
  MOD_CLEAR_ROUTES: 4,
  MOD_CLEAR_SOURCES: 5,
  MOD_SET_TELEMETRY_ACTIVE: 6,
  MORPH_BIND_AXES: 10,
  MORPH_MOVE_SITE: 11,
  MORPH_SET_LOCK: 12,
  MORPH_CLEAR_LOCKS: 13,
  MORPH_SET_QUALITY_TIER: 14,
  MORPH_SET_SMOOTHING: 15,
  MORPH_CLEAR: 16,
  TRANSFER_STEREO_PCM_SLICE: 20,
});

/** Canonical `manifold-pack-fx` node command opcodes (`crates/manifold-pack-fx/src/tail.rs`). */
export const CMD_CLEAR_TAIL = 1;
export const FX_CMD = Object.freeze({
  /** Click-free ~3 ms raised-cosine wet fade-out followed by O(1) `clear_history()`. */
  CLEAR_TAIL: CMD_CLEAR_TAIL,
});

export const MORPH_MODE = Object.freeze({
  '1d': 0,
  oned: 0,
  '2d': 1,
  twod: 1,
  voronoi: 2,
});

export const MORPH_PARAM_FLAG = Object.freeze({
  DISCRETE: 1 << 0,
  LOCKED: 1 << 1,
  PROTECTED: 1 << 2,
  PREWARM_AUTO: 0,
  PREWARM_NONE: 1 << 3,
  PREWARM_GAIN: 2 << 3,
  PREWARM_LINEAR_BLEND: 3 << 3,
  LOG: 1 << 5,
  GATE_SHIFT: 6,
  GATE_MASK: 0xfff << 6,
});

export const MOD_FLAG = Object.freeze({
  ACTIVE: 1 << 0,
  BYPASS: 1 << 1,
  BIPOLAR: 1 << 2,
  STEREO: 1 << 3,
  HAS_AUX: 1 << 4,
});

export const MOD_REDUCTION = Object.freeze({
  first: 0,
  last: 1,
  newest: 6,
  maxAbs: 2,
  'max-abs': 2,
  average: 3,
  avg: 3,
  max: 4,
  min: 5,
});

export const MOD_SCALE = Object.freeze({
  linear: 0,
  log: 1,
});

export function encodeModSourceCommand(source, fallbackSlot = 0) {
  const slot = Number.isInteger(source.slot) ? source.slot : fallbackSlot;
  const reduction =
    typeof source.reduction === 'string'
      ? (MOD_REDUCTION[source.reduction] ?? 0)
      : Number.isInteger(source.reduction)
        ? source.reduction
        : 0;
  const bipolar = source.bipolar ? 1 : 0;
  const lanes = Array.isArray(source.lanes)
    ? source.lanes
    : Number.isInteger(source.nodeId)
      ? [{ nodeId: source.nodeId, outputPort: source.outputPort ?? 0 }]
      : [];
  const args = [slot, reduction, bipolar];
  for (const lane of lanes) {
    args.push(lane.nodeId, lane.outputPort ?? 0);
  }
  return args;
}

export function encodeModRouteCommand(route, fallbackSlot = 0) {
  const slot = Number.isInteger(route.slot) ? route.slot : fallbackSlot;
  let flags = route.active === false ? 0 : MOD_FLAG.ACTIVE;
  if (route.bypass) flags |= MOD_FLAG.BYPASS;
  if (route.bipolar) flags |= MOD_FLAG.BIPOLAR;
  if (route.stereo) flags |= MOD_FLAG.STEREO;
  const hasAux = Number.isInteger(route.auxSrcSlot) && route.auxSrcSlot >= 0;
  if (hasAux) flags |= MOD_FLAG.HAS_AUX;
  const scale =
    typeof route.scale === 'string'
      ? (MOD_SCALE[route.scale] ?? 0)
      : Number.isInteger(route.scale)
        ? route.scale
        : 0;
  const args = [
    slot,
    flags,
    route.srcSlot,
    route.dstNodeId,
    route.dstParamId,
    route.amount ?? 0,
    route.power ?? 0,
    scale,
    route.min ?? 0,
    route.max ?? 1,
  ];
  if (hasAux) {
    args.push(route.auxSrcSlot, route.auxAmount ?? 1);
  }
  return args;
}

/** Stage project-level modulation sources/routes onto an active builder or prepared engine. */
export function applyProjectModulation(engine, modulation) {
  if (!modulation || typeof modulation !== 'object') return;
  if (modulation.telemetryActive !== undefined) {
    sendNodeCommand(engine, 0, GRAPH_CMD.MOD_SET_TELEMETRY_ACTIVE, [
      modulation.telemetryActive ? 1 : 0,
    ]);
  }
  for (let i = 0; i < (modulation.sources?.length ?? 0); i++) {
    const args = encodeModSourceCommand(modulation.sources[i], i);
    if (!sendNodeCommand(engine, 0, GRAPH_CMD.MOD_REGISTER_SOURCE, args)) {
      throw new Error(`Rust rejected modulation source slot ${args[0]}`);
    }
  }
  for (let i = 0; i < (modulation.routes?.length ?? 0); i++) {
    const args = encodeModRouteCommand(modulation.routes[i], i);
    if (!sendNodeCommand(engine, 0, GRAPH_CMD.MOD_SET_ROUTE, args)) {
      throw new Error(`Rust rejected modulation route slot ${args[0]}`);
    }
  }
}

/**
 * Upload a typed resource (PCM, tables) to a pack/custom node in a prepared
 * core engine. Call between process blocks only. Returns true when accepted.
 */
export function uploadNodeResource(engine, nodeId, { slot = 0, kind, meta = [], data }) {
  const metaLen = meta.length;
  const dataLen = data.length;
  const ptr = engine.manifold_resource_begin(nodeId, slot, kind, metaLen, dataLen);
  if (!ptr) return false;
  const view = new Float32Array(engine.memory.buffer, ptr, metaLen + dataLen);
  view.set(meta, 0);
  view.set(data, metaLen);
  return engine.manifold_resource_commit() === 1;
}

/** Apply a node-defined command with f32 arguments. Call between process blocks only. */
export function sendNodeCommand(engine, nodeId, opcode, args = []) {
  const ptr = engine.manifold_command_args(args.length);
  if (!ptr) return false;
  if (args.length) new Float32Array(engine.memory.buffer, ptr, args.length).set(args);
  return engine.manifold_command(nodeId, opcode, args.length) === 1;
}

/**
 * Export a typed resource (or probe `{ metaLen, dataLen }` when `maxMeta === 0 && maxData === 0`)
 * from a pack/custom node in a prepared core engine. Call between process blocks only.
 * Returns `{ meta: Float32Array, data: Float32Array, metaLen, dataLen }` or `null`.
 */
export function exportNodeResource(
  engine,
  nodeId,
  { slot = 0, kind, offset = 0, maxMeta = 0, maxData = 0 },
) {
  if (typeof engine.manifold_resource_export !== 'function') return null;
  if (engine.manifold_resource_export(nodeId, slot, kind, offset, maxMeta, maxData) !== 1)
    return null;
  const metaLen = engine.manifold_resource_export_meta_len();
  const dataLen = engine.manifold_resource_export_data_len();
  if (maxMeta === 0 && maxData === 0) {
    return { meta: new Float32Array(0), data: new Float32Array(0), metaLen, dataLen };
  }
  const base = engine.manifold_resource_export_ptr() >>> 2;
  const f32 = new Float32Array(engine.memory.buffer);
  const meta = f32.slice(base, base + metaLen);
  const data = f32.slice(base + metaLen, base + metaLen + dataLen);
  return { meta, data, metaLen, dataLen };
}

/**
 * Encode a compiled RT `MorphBank` descriptor into the flat `(meta, data)` `Float32Array`
 * payload consumed by `ExecutionPlan::load_node_resource(0, 0, NODE_RESOURCE.MORPH_BANK, ...)`.
 */
export function encodeMorphBankPayload(spec) {
  if (!spec || typeof spec !== 'object') {
    throw new TypeError('encodeMorphBankPayload expects a morph bank descriptor');
  }
  const rawMode =
    typeof spec.mode === 'string'
      ? MORPH_MODE[spec.mode.trim().toLowerCase()]
      : Number.isInteger(spec.mode)
        ? spec.mode
        : 2;
  if (rawMode !== 0 && rawMode !== 1 && rawMode !== 2) {
    throw new RangeError(`Invalid morph mode: ${spec.mode}`);
  }
  const sites = Array.isArray(spec.sites) ? spec.sites : [];
  const siteCount = sites.length;
  const expectedSites = rawMode === 0 ? 2 : rawMode === 1 ? 4 : siteCount;
  if (expectedSites <= 0 || expectedSites > 16 || siteCount !== expectedSites) {
    throw new RangeError(`Invalid morph site count ${siteCount} for mode ${rawMode}`);
  }
  const params = Array.isArray(spec.params) ? spec.params : [];
  const modRoutes = Array.isArray(spec.modRoutes) ? spec.modRoutes : [];
  const smoothingMs =
    Number.isFinite(spec.smoothingMs) && spec.smoothingMs >= 0 ? Number(spec.smoothingMs) : 12;
  const prewarm = spec.prewarm === false ? 0 : 1;
  const xAxis = spec.axes?.x ?? null;
  const yAxis = spec.axes?.y ?? null;

  const meta = new Float32Array(14);
  meta[0] = rawMode;
  meta[1] = siteCount;
  meta[2] = params.length;
  meta[3] = modRoutes.length;
  meta[4] = smoothingMs;
  meta[5] = prewarm;
  if (xAxis && Number.isInteger(xAxis.nodeId) && xAxis.nodeId > 0) {
    meta[6] = xAxis.nodeId;
    meta[7] = Number(xAxis.paramId ?? 0);
    meta[8] = Number(xAxis.min ?? 0);
    meta[9] = Number(xAxis.max ?? 1);
  }
  if (yAxis && Number.isInteger(yAxis.nodeId) && yAxis.nodeId > 0) {
    meta[10] = yAxis.nodeId;
    meta[11] = Number(yAxis.paramId ?? 0);
    meta[12] = Number(yAxis.min ?? 0);
    meta[13] = Number(yAxis.max ?? 1);
  }

  const paramStride = 6 + siteCount;
  const routeStride = 13 + siteCount;
  const data = new Float32Array(
    siteCount * 2 + params.length * paramStride + modRoutes.length * routeStride,
  );
  let cursor = 0;
  for (let i = 0; i < siteCount; i++) {
    const s = sites[i] ?? {};
    const x = Number.isFinite(s.x) ? Math.min(1, Math.max(0, Number(s.x))) : 0;
    const y = Number.isFinite(s.y) ? Math.min(1, Math.max(0, Number(s.y))) : 0;
    data[cursor++] = x;
    data[cursor++] = y;
  }
  for (const p of params) {
    let flags = 0;
    if (p.discrete) flags |= MORPH_PARAM_FLAG.DISCRETE;
    if (p.locked) flags |= MORPH_PARAM_FLAG.LOCKED;
    if (p.protected) flags |= MORPH_PARAM_FLAG.PROTECTED;
    if (!p.discrete && (p.log || p.scale === 'log')) flags |= MORPH_PARAM_FLAG.LOG;
    if (Number.isInteger(p.gateParamIndex) && p.gateParamIndex >= 0 && p.gateParamIndex < 0xfff) {
      flags |= ((p.gateParamIndex + 1) & 0xfff) << MORPH_PARAM_FLAG.GATE_SHIFT;
    }
    if (p.prewarm === 'none' || p.prewarm === false) flags |= MORPH_PARAM_FLAG.PREWARM_NONE;
    else if (p.prewarm === 'gain') flags |= MORPH_PARAM_FLAG.PREWARM_GAIN;
    else if (p.prewarm === 'linearBlend' || p.prewarm === 'linear-blend') {
      flags |= MORPH_PARAM_FLAG.PREWARM_LINEAR_BLEND;
    }
    const min = Number.isFinite(p.min) ? Number(p.min) : 0;
    const max = Number.isFinite(p.max) ? Number(p.max) : 1;
    const initial = Number.isFinite(p.initial) ? Number(p.initial) : min;
    data[cursor++] = Number(p.nodeId);
    data[cursor++] = Number(p.paramId ?? p.localId ?? 0);
    data[cursor++] = flags;
    data[cursor++] = min;
    data[cursor++] = max;
    data[cursor++] = initial;
    const values = Array.isArray(p.siteValues) ? p.siteValues : [];
    for (let s = 0; s < siteCount; s++) {
      const v = Number(values[s]);
      data[cursor++] = Number.isFinite(v) ? v : initial;
    }
  }
  for (const r of modRoutes) {
    const baseCmd = Array.isArray(r.baseCmd) ? r.baseCmd : encodeModRouteCommand(r, r.slot ?? 0);
    data[cursor++] = Number(r.slot ?? baseCmd[0] ?? 0);
    for (let k = 0; k < 12; k++) {
      const v = Number(baseCmd[k] ?? 0);
      data[cursor++] = Number.isFinite(v) ? v : 0;
    }
    const depths = Array.isArray(r.siteDepths) ? r.siteDepths : [];
    for (let s = 0; s < siteCount; s++) {
      const d = Number(depths[s] ?? 0);
      data[cursor++] = Number.isFinite(d) ? d : 0;
    }
  }
  return { meta, data };
}

/** Decode `node_meter(0, 0..22)` floats into a structured RT morph weights snapshot. */
export function decodeMorphMeters(meters, siteIds = []) {
  const arr = meters ?? [];
  const siteCount = Math.min(16, Math.max(0, Math.round(Number(arr[16] ?? 0))));
  const weights = new Float32Array(siteCount);
  for (let i = 0; i < siteCount; i++) {
    const w = Number(arr[i] ?? 0);
    weights[i] = Number.isFinite(w) ? w : 0;
  }
  return {
    active: Number(arr[21] ?? 0) >= 0.5,
    siteCount,
    activeMask: Math.round(Number(arr[17] ?? 0)) & 0xffff,
    prunedMask: Math.round(Number(arr[18] ?? 0)) & 0xffff,
    x: Number.isFinite(Number(arr[19])) ? Number(arr[19]) : 0,
    y: Number.isFinite(Number(arr[20])) ? Number(arr[20]) : 0,
    weights,
    siteIds: Array.isArray(siteIds) ? siteIds.slice(0, siteCount) : [],
  };
}

export async function instantiateManifoldEngine(wasmBytesOrModule, moduleSources = []) {
  const bridge = createExternalNodeBridge();
  const instance =
    wasmBytesOrModule instanceof WebAssembly.Module
      ? await WebAssembly.instantiate(wasmBytesOrModule, bridge.imports)
      : (await WebAssembly.instantiate(toBytes(wasmBytesOrModule), bridge.imports)).instance;
  const engine = instance.exports;
  bridge.bindCore(engine);
  const manifests = [];
  for (const modSource of moduleSources) {
    manifests.push(await bridge.loadModule(modSource));
  }
  return { engine, instance, bridge, manifests };
}
