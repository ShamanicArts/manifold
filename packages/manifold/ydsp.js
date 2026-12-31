// @ts-self-types="./ydsp.d.ts"
// First-class JS/TS adapter for the opt-in `manifold/ydsp` live-JIT pack
// (YUP `yup_dsp_jit`, ISC-licensed, crossing `manifold-node-v1`).
import { defineCustomNode } from './custom-nodes.js';

export const YDSP_TYPE_ID = 'manifold/ydsp';
export const YDSP_PARAM_SLOTS = 16;
export const MAX_YDSP_SOURCE_BYTES = 256 * 1024;

/** Resource kind for pushing UTF-8 `.ydsp` source (1 byte per f32) to `manifold/ydsp`. */
export const RESOURCE_YDSP_SOURCE = 0x5944;

/** Resource kind for reading UTF-8 JSON compile status/params/meters/errors from `manifold/ydsp`. */
export const RESOURCE_YDSP_STATUS = 0x5945;

/** Node command opcodes accepted by `manifold/ydsp`. */
export const YDSP_CMD = Object.freeze({
  RESET: 1,
  SET_FAST_MATH: 2,
});

/**
 * Canonical `manifold-node-v1` specification for `manifold/ydsp`.
 * Matches `crates/manifold-ydsp::official_ydsp_spec()` byte-for-byte.
 */
export function ydspNodeSpec() {
  const parameters = [];
  for (let i = 0; i < YDSP_PARAM_SLOTS; i++) {
    parameters.push(
      Object.freeze({
        id: i,
        name: `p${i}`,
        label: `Param ${i + 1}`,
        unit: '',
        min: 0,
        max: 1,
        default: 0.5,
        discrete: false,
      }),
    );
  }
  return Object.freeze({
    schemaVersion: 1,
    typeId: YDSP_TYPE_ID,
    displayName: 'YDSP Live JIT',
    version: '0.2.69',
    inputs: Object.freeze([
      Object.freeze({ name: 'audio', signal: 'audio' }),
      Object.freeze({ name: 'midi', signal: 'midi' }),
    ]),
    outputs: Object.freeze([Object.freeze({ name: 'audio', signal: 'audio' })]),
    parameters: Object.freeze(parameters),
  });
}

/**
 * First-class `manifold/ydsp` node definition usable directly in `device.add('jit', ydsp)`.
 *
 * Native hosts compiled with `pack-ydsp` (including official 3-OS prebuilt CLAP/VST3
 * shells) execute `.ydsp` source via YUP's native AsmJit + SLEEF live-JIT compiler.
 */
export const ydsp = defineCustomNode(ydspNodeSpec());

const textEncoder = new TextEncoder();
const textDecoder = new TextDecoder('utf-8', { fatal: false });

/** Encode UTF-8 `.ydsp` source text into the `Float32Array` payload expected by `RESOURCE_YDSP_SOURCE`. */
export function encodeYdspSource(source) {
  if (typeof source !== 'string') {
    throw new TypeError('YDSP source must be a UTF-8 string');
  }
  const bytes = textEncoder.encode(source);
  if (bytes.byteLength > MAX_YDSP_SOURCE_BYTES) {
    throw new RangeError(
      `YDSP source (${bytes.byteLength} bytes) exceeds ${MAX_YDSP_SOURCE_BYTES}-byte limit`,
    );
  }
  const floats = new Float32Array(bytes.byteLength);
  for (let i = 0; i < bytes.byteLength; i++) {
    floats[i] = bytes[i];
  }
  return floats;
}

/** Decode the UTF-8 JSON status buffer returned by `export_resource(0, RESOURCE_YDSP_STATUS)`. */
export function decodeYdspStatus(data) {
  if (!data || !data.length) return null;
  const bytes = new Uint8Array(data.length);
  for (let i = 0; i < data.length; i++) {
    bytes[i] = Number(data[i]) & 0xff;
  }
  try {
    return JSON.parse(textDecoder.decode(bytes));
  } catch {
    return null;
  }
}

function resolveTarget(nodeOrKey) {
  if (typeof nodeOrKey === 'string' && nodeOrKey.trim().length > 0) {
    return nodeOrKey.trim();
  }
  if (typeof nodeOrKey === 'number' && Number.isInteger(nodeOrKey) && nodeOrKey > 0) {
    return nodeOrKey;
  }
  if (nodeOrKey && typeof nodeOrKey === 'object') {
    if (Number.isInteger(nodeOrKey.id) && nodeOrKey.id > 0) return nodeOrKey.id;
    if (typeof nodeOrKey.key === 'string' && nodeOrKey.key.length > 0) return nodeOrKey;
  }
  throw new TypeError('Expected a node key, processor handle, or positive integer nodeId');
}

function resolveNumericNodeId(nodeOrId) {
  if (typeof nodeOrId === 'number' && Number.isInteger(nodeOrId) && nodeOrId > 0) {
    return nodeOrId;
  }
  if (nodeOrId && typeof nodeOrId === 'object' && Number.isInteger(nodeOrId.id)) {
    return nodeOrId.id;
  }
  throw new TypeError('Host request() requires a positive integer nodeId or { id }');
}

/**
 * Push `.ydsp` source to a live `manifold/ydsp` node over the standard
 * `manifold-node-v1` resource channel (works across `BrowserDeviceHost`,
 * `startInstrument`/`startEffect`, `BrowserGraphHost`, native CLAP/VST3
 * WebViews, and `createMockPluginHost`).
 */
export async function compileYdsp(host, nodeOrKey, source, options = {}) {
  const target = resolveTarget(nodeOrKey);
  const slot = Number.isInteger(options.slot) ? options.slot : 0;
  const data = encodeYdspSource(source);
  if (typeof host?.uploadResource === 'function') {
    return host.uploadResource(target, { slot, kind: RESOURCE_YDSP_SOURCE, meta: [], data });
  }
  if (typeof host?.uploadNodeResource === 'function') {
    return host.uploadNodeResource(resolveNumericNodeId(target), {
      slot,
      kind: RESOURCE_YDSP_SOURCE,
      meta: [],
      data,
    });
  }
  if (typeof host?.request === 'function') {
    return host.request({
      operation: 'node.resource',
      nodeId: resolveNumericNodeId(target),
      slot,
      kind: RESOURCE_YDSP_SOURCE,
      meta: [],
      data: Array.from(data),
    });
  }
  throw new TypeError(
    'Host must provide uploadResource(), uploadNodeResource(), or request() to compile YDSP',
  );
}

/**
 * Read back the compiled YDSP status snapshot (generation, discovered parameter
 * metadata, meters, and last compiler diagnostics) via `RESOURCE_YDSP_STATUS`.
 */
export async function readYdspStatus(host, nodeOrKey, options = {}) {
  const target = resolveTarget(nodeOrKey);
  const slot = Number.isInteger(options.slot) ? options.slot : 0;
  let result = null;
  if (typeof host?.exportResource === 'function') {
    result = await host.exportResource(target, {
      slot,
      kind: RESOURCE_YDSP_STATUS,
      offset: 0,
      maxMeta: 4,
      maxData: 65536,
    });
  } else if (typeof host?.exportNodeResource === 'function') {
    result = await host.exportNodeResource(resolveNumericNodeId(target), {
      slot,
      kind: RESOURCE_YDSP_STATUS,
      offset: 0,
      maxMeta: 4,
      maxData: 65536,
    });
  } else if (typeof host?.request === 'function') {
    result = await host.request({
      operation: 'node.exportResource',
      nodeId: resolveNumericNodeId(target),
      slot,
      kind: RESOURCE_YDSP_STATUS,
      offset: 0,
      maxMeta: 4,
      maxData: 65536,
    });
  } else {
    throw new TypeError(
      'Host must provide exportResource(), exportNodeResource(), or request() to read YDSP status',
    );
  }
  const payload = result?.data ?? result;
  return decodeYdspStatus(payload);
}

/** Send `YDSP_CMD.RESET` to reset DSP state on the active compiled YDSP kernel. */
export async function resetYdsp(host, nodeOrKey) {
  const target = resolveTarget(nodeOrKey);
  if (typeof host?.sendCommand === 'function') {
    return host.sendCommand(target, YDSP_CMD.RESET, []);
  }
  if (typeof host?.sendNodeCommand === 'function') {
    return host.sendNodeCommand(resolveNumericNodeId(target), YDSP_CMD.RESET, []);
  }
  if (typeof host?.request === 'function') {
    return host.request({
      operation: 'node.command',
      nodeIds: [resolveNumericNodeId(target)],
      op: YDSP_CMD.RESET,
      args: [],
    });
  }
  throw new TypeError('Host must provide sendCommand(), sendNodeCommand(), or request()');
}

/** Toggle YDSP fast-math for subsequent compilations (`enabled: boolean`). */
export async function setYdspFastMath(host, nodeOrKey, enabled) {
  const target = resolveTarget(nodeOrKey);
  const flag = enabled ? 1 : 0;
  if (typeof host?.sendCommand === 'function') {
    return host.sendCommand(target, YDSP_CMD.SET_FAST_MATH, [flag]);
  }
  if (typeof host?.sendNodeCommand === 'function') {
    return host.sendNodeCommand(resolveNumericNodeId(target), YDSP_CMD.SET_FAST_MATH, [flag]);
  }
  if (typeof host?.request === 'function') {
    return host.request({
      operation: 'node.command',
      nodeIds: [resolveNumericNodeId(target)],
      op: YDSP_CMD.SET_FAST_MATH,
      args: [flag],
    });
  }
  throw new TypeError('Host must provide sendCommand(), sendNodeCommand(), or request()');
}

/**
 * URL for the opt-in standalone `manifold-ydsp.wasm` live-JIT pack
 * (built via `./scripts/build-ydsp-wasm.sh` or downloaded from GitHub Releases).
 * Pass to `startInstrument(..., { modules: [ydspWasmUrl()] })` or `renderDevice(..., { modules: [...] })`.
 */
export function ydspWasmUrl(options = {}) {
  if (typeof options?.releaseTag === 'string' && options.releaseTag.trim()) {
    const tag = options.releaseTag.trim();
    const repo =
      typeof options.repo === 'string' && options.repo.trim()
        ? options.repo.trim()
        : 'ShamanicArts/manifold';
    return new URL(`https://github.com/${repo}/releases/download/${tag}/manifold-ydsp.wasm`);
  }
  return new URL('./runtime/packs/manifold-ydsp.wasm', import.meta.url);
}
