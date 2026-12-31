// Shared `manifold-node-v1` WebAssembly module instantiator with optional
// `manifold_jit` (`call_indirect` into `__indirect_function_table`) and
// sandboxed `wasi_snapshot_preview1` support for opt-in live-JIT packs
// (such as `manifold-ydsp.wasm`).
//
// Plain zero-import Rust/Blood packs pass `{}` with zero extra overhead.

const _te = typeof TextEncoder === 'function' ? new TextEncoder() : null;
const _td = typeof TextDecoder === 'function' ? new TextDecoder('utf-8', { fatal: false }) : null;

function decodeUtf8(bytes) {
  if (_td) return _td.decode(bytes);
  let out = '';
  for (let i = 0; i < bytes.length; i++) out += String.fromCharCode(bytes[i]);
  return out;
}

function encodeUtf8(str) {
  if (_te) return _te.encode(str);
  const out = new Uint8Array(str.length);
  for (let i = 0; i < str.length; i++) out[i] = str.charCodeAt(i) & 0x7f;
  return out;
}

function readCString(u8, ptr) {
  let end = ptr;
  while (end < u8.length && u8[end] !== 0) end++;
  return decodeUtf8(u8.subarray(ptr, end));
}

function writeCString(u8, ptr, cap, text) {
  if (!ptr || !cap) return;
  const encoded = encodeUtf8(String(text ?? ''));
  const len = Math.min(cap - 1, encoded.length);
  u8.set(encoded.subarray(0, len), ptr);
  u8[ptr + len] = 0;
}

function readUleb128(bytes, pos) {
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

/**
 * Patch a Wasm binary's Import Section so an imported `env.memory` with the
 * `shared` limits flag (`0x03`) becomes non-shared (`0x01`) when the host
 * linear memory is a standard `ArrayBuffer` (non-COOP/COEP browser / Node).
 */
export function patchKernelMemoryUnshared(bytes) {
  if (bytes.length < 8 || bytes[0] !== 0x00 || bytes[1] !== 0x61) return bytes;
  const out = bytes.slice();
  let pos = 8;
  while (pos < out.length) {
    const secId = out[pos++];
    const [secLen, secStart] = readUleb128(out, pos);
    const secEnd = secStart + secLen;
    if (secId === 2) {
      let p = secStart;
      const [count, afterCount] = readUleb128(out, p);
      p = afterCount;
      for (let i = 0; i < count && p < secEnd; i++) {
        const [modLen, pMod] = readUleb128(out, p);
        const modName = decodeUtf8(out.subarray(pMod, pMod + modLen));
        p = pMod + modLen;
        const [fieldLen, pField] = readUleb128(out, p);
        const fieldName = decodeUtf8(out.subarray(pField, pField + fieldLen));
        p = pField + fieldLen;
        const kind = out[p++];
        if (kind === 0x00) {
          [, p] = readUleb128(out, p);
        } else if (kind === 0x01) {
          p += 1; // elemtype
          const flags = out[p++];
          [, p] = readUleb128(out, p);
          if (flags & 0x01) [, p] = readUleb128(out, p);
        } else if (kind === 0x02) {
          const flagsPos = p;
          const flags = out[p++];
          [, p] = readUleb128(out, p);
          if (flags & 0x01) [, p] = readUleb128(out, p);
          if (modName === 'env' && fieldName === 'memory' && (flags & 0x02) !== 0) {
            out[flagsPos] = flags & ~0x02;
          }
        } else if (kind === 0x03) {
          p += 2; // valtype + mutability
        }
      }
      break;
    }
    pos = secEnd;
  }
  return out;
}

function createWasiStubs(getMem) {
  const EBADF = 8;
  const ENOSYS = 52;
  const dv = () => new DataView(getMem().buffer);
  const u8 = () => new Uint8Array(getMem().buffer);
  return {
    args_sizes_get(argcPtr, argvBufSizePtr) {
      const v = dv();
      v.setUint32(argcPtr, 0, true);
      v.setUint32(argvBufSizePtr, 0, true);
      return 0;
    },
    args_get() {
      return 0;
    },
    environ_sizes_get(countPtr, bufSizePtr) {
      const v = dv();
      v.setUint32(countPtr, 0, true);
      v.setUint32(bufSizePtr, 0, true);
      return 0;
    },
    environ_get() {
      return 0;
    },
    clock_res_get(_id, resPtr) {
      dv().setBigUint64(resPtr, 1_000_000n, true);
      return 0;
    },
    clock_time_get(_id, _prec, timePtr) {
      const ms = typeof performance !== 'undefined' ? performance.now() : Date.now();
      dv().setBigUint64(timePtr, BigInt(Math.max(0, Math.round(ms * 1_000_000))), true);
      return 0;
    },
    random_get(bufPtr, bufLen) {
      const slice = u8().subarray(bufPtr, bufPtr + bufLen);
      if (typeof crypto !== 'undefined' && typeof crypto.getRandomValues === 'function') {
        crypto.getRandomValues(slice);
      } else {
        for (let i = 0; i < slice.length; i++) slice[i] = (Math.random() * 256) | 0;
      }
      return 0;
    },
    fd_close() {
      return 0;
    },
    fd_fdstat_get() {
      return EBADF;
    },
    fd_fdstat_set_flags() {
      return EBADF;
    },
    fd_prestat_get() {
      return EBADF;
    },
    fd_prestat_dir_name() {
      return EBADF;
    },
    fd_read(_fd, _iovs, _iovsLen, nreadPtr) {
      dv().setUint32(nreadPtr, 0, true);
      return EBADF;
    },
    fd_seek() {
      return EBADF;
    },
    fd_write(_fd, iovsPtr, iovsLen, nwrittenPtr) {
      const v = dv();
      let written = 0;
      for (let i = 0; i < iovsLen; i++) {
        written += v.getUint32(iovsPtr + i * 8 + 4, true);
      }
      v.setUint32(nwrittenPtr, written, true);
      return 0;
    },
    fd_filestat_get() {
      return EBADF;
    },
    fd_readdir() {
      return EBADF;
    },
    path_filestat_get() {
      return ENOSYS;
    },
    path_open() {
      return ENOSYS;
    },
    path_create_directory() {
      return ENOSYS;
    },
    path_remove_directory() {
      return ENOSYS;
    },
    path_unlink_file() {
      return ENOSYS;
    },
    path_rename() {
      return ENOSYS;
    },
    path_readlink() {
      return ENOSYS;
    },
    path_symlink() {
      return ENOSYS;
    },
    poll_oneoff() {
      return ENOSYS;
    },
    sched_yield() {
      return 0;
    },
    proc_exit(code) {
      throw new Error(`WASI module exited with status ${code}`);
    },
  };
}

/**
 * Instantiate a `manifold-node-v1` Wasm module (accepting `WebAssembly.Module`
 * or raw bytes). Zero-import packs instantiate directly with `{}`; live-JIT
 * packs importing `manifold_jit` / `wasi_snapshot_preview1` receive the
 * off-audio `call_indirect` kernel loader and sandboxed WASI stubs.
 */
export async function instantiateNodeModule(wasmModuleOrBytes) {
  let mod = wasmModuleOrBytes;
  if (!(mod instanceof WebAssembly.Module)) {
    const bytes = mod instanceof Uint8Array ? mod : new Uint8Array(mod);
    try {
      const res = await WebAssembly.instantiate(bytes, {});
      return res.instance ?? res;
    } catch (err) {
      if (!(err instanceof WebAssembly.LinkError) && !(err instanceof TypeError)) throw err;
    }
    mod = await WebAssembly.compile(bytes);
  }
  const declaredImports = mod instanceof WebAssembly.Module ? WebAssembly.Module.imports(mod) : [];
  if (declaredImports.length === 0) {
    const res = await WebAssembly.instantiate(mod, {});
    return res.instance ?? res;
  }

  let exportsRef = null;
  const freeSlots = [];
  const getMem = () => exportsRef.memory;
  const importObj = {};

  const neededModules = new Set(declaredImports.map((entry) => entry.module));
  if (neededModules.has('wasi_snapshot_preview1')) {
    importObj.wasi_snapshot_preview1 = createWasiStubs(getMem);
  }
  if (neededModules.has('manifold_jit')) {
    importObj.manifold_jit = {
      register_kernel(bytesPtr, bytesLen, envTablePtr, errPtr, errCap) {
        try {
          const memory = exportsRef.memory;
          const table = exportsRef.__indirect_function_table;
          if (!memory || !table) {
            throw new Error('JIT pack must export memory and __indirect_function_table');
          }
          const u8 = new Uint8Array(memory.buffer);
          const u32 = new Uint32Array(memory.buffer);
          const rawKernel = u8.subarray(bytesPtr, bytesPtr + bytesLen);
          const isShared =
            typeof SharedArrayBuffer !== 'undefined' && memory.buffer instanceof SharedArrayBuffer;
          const kernelBytes = isShared ? rawKernel.slice() : patchKernelMemoryUnshared(rawKernel);

          const env = { memory };
          for (let i = envTablePtr >>> 2; u32[i] !== 0; i += 2) {
            const name = readCString(u8, u32[i]);
            const fnIdx = u32[i + 1];
            env[name] = table.get(fnIdx);
          }

          const kernelMod = new WebAssembly.Module(kernelBytes);
          const kernelInst = new WebAssembly.Instance(kernelMod, { env });
          const kernelFn = kernelInst.exports.ydsp_kernel;
          if (typeof kernelFn !== 'function') {
            throw new Error('Emitted YDSP Wasm module does not export ydsp_kernel');
          }

          const slot = freeSlots.length > 0 ? freeSlots.pop() : table.grow(1);
          table.set(slot, kernelFn);
          return slot;
        } catch (err) {
          if (exportsRef?.memory) {
            writeCString(
              new Uint8Array(exportsRef.memory.buffer),
              errPtr,
              errCap,
              err?.message ?? String(err),
            );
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

  const instance = await WebAssembly.instantiate(mod, importObj);
  exportsRef = instance.exports;
  if (typeof exportsRef._initialize === 'function') {
    exportsRef._initialize();
  }
  return instance;
}
