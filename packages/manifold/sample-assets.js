import { PORT_CATALOG } from './catalog.generated.js';

export const PCM_ASSET_TYPES = new Set(
  Object.entries(PORT_CATALOG)
    .filter(([, entry]) => entry.capabilities?.acceptsPcmAsset)
    .map(([type]) => type),
);
export const SAMPLE_TYPES = new Set(
  Object.entries(PORT_CATALOG)
    .filter(
      ([, entry]) =>
        entry.capabilities?.acceptsPcmAsset &&
        !entry.capabilities?.captureRing &&
        !entry.capabilities?.loopLayer,
    )
    .map(([type]) => type),
);

// Cache successful validation of immutable encoded strings, never decoded
// buffers or caller-owned objects. Bound both entry count and UTF-16 storage;
// large assets still validate normally without being retained here.
const VALIDATED_PAYLOAD_BUDGET = 8 * 1024 * 1024;
const validatedPayloads = new Map();
let validatedPayloadBytes = 0;

function rememberPayload(payload) {
  if (validatedPayloads.has(payload)) return;
  const bytes = payload.length * 2;
  if (bytes > VALIDATED_PAYLOAD_BUDGET) return;
  while (validatedPayloads.size >= 8 || validatedPayloadBytes + bytes > VALIDATED_PAYLOAD_BUDGET) {
    const oldest = validatedPayloads.keys().next().value;
    validatedPayloads.delete(oldest);
    validatedPayloadBytes -= oldest.length * 2;
  }
  validatedPayloads.set(payload, true);
  validatedPayloadBytes += bytes;
}

const BASE64 = 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/';
const IS_LITTLE_ENDIAN = new Uint8Array(new Uint32Array([0x01020304]).buffer)[0] === 4;
// Interpreters can expose the typed-array prototype method without
// implementing it on their views. Exercise a single byte before selecting
// the fast path instead of swallowing errors while encoding real data.
const HAS_UINT8_TO_BASE64 = (() => {
  if (typeof Uint8Array.prototype.toBase64 !== 'function') return false;
  try {
    return new Uint8Array([0]).toBase64() === 'AA==';
  } catch {
    return false;
  }
})();
const HAS_UINT8_FROM_BASE64 = typeof Uint8Array.fromBase64 === 'function';

function encodedBytes(bytes) {
  if (HAS_UINT8_TO_BASE64) return bytes.toBase64();
  const parts = [];
  for (let start = 0; start < bytes.length; start += 8190) {
    const chunk = bytes.subarray(start, start + 8190);
    if (typeof btoa === 'function') {
      let bin = '';
      for (let i = 0; i < chunk.length; i++) bin += String.fromCharCode(chunk[i]);
      parts.push(btoa(bin));
    } else {
      const encoded = new Uint8Array(4 * Math.ceil(chunk.length / 3));
      let position = 0;
      for (let index = 0; index < chunk.length; index += 3) {
        const value =
          (chunk[index] << 16) | ((chunk[index + 1] ?? 0) << 8) | (chunk[index + 2] ?? 0);
        for (const shift of [18, 12])
          encoded[position++] = BASE64.charCodeAt((value >>> shift) & 63);
        encoded[position++] = index + 1 < chunk.length ? BASE64.charCodeAt((value >>> 6) & 63) : 61;
        encoded[position++] = index + 2 < chunk.length ? BASE64.charCodeAt(value & 63) : 61;
      }
      let part = '';
      for (let offset = 0; offset < encoded.length; offset += 8190) {
        part += String.fromCharCode(...encoded.subarray(offset, offset + 8190));
      }
      parts.push(part);
    }
  }
  return parts.join('');
}

function validMetadata({ sourceRate, frames, label }) {
  return (
    Number.isInteger(sourceRate) &&
    sourceRate >= 8000 &&
    sourceRate <= 384000 &&
    Number.isSafeInteger(frames) &&
    frames >= 1 &&
    Number.isSafeInteger(frames * 8) &&
    typeof label === 'string'
  );
}

export function encodePcmBase64(samples) {
  let values;
  if (samples instanceof Float32Array) {
    values = samples;
    for (let index = 0; index < values.length; index++) {
      if (!Number.isFinite(values[index])) {
        throw new TypeError('encodePcmBase64: samples must be finite');
      }
    }
  } else if (Array.isArray(samples)) {
    values = new Float32Array(samples.length);
    for (let index = 0; index < samples.length; index++) {
      const sample = samples[index];
      if (typeof sample !== 'number') {
        throw new TypeError('encodePcmBase64: expected numbers');
      }
      if (!Number.isFinite(sample)) {
        throw new TypeError('encodePcmBase64: samples must be finite');
      }
      values[index] = sample;
    }
  } else {
    throw new TypeError('encodePcmBase64: expected a Float32Array or an array of numbers');
  }
  if (IS_LITTLE_ENDIAN) {
    return encodedBytes(new Uint8Array(values.buffer, values.byteOffset, values.byteLength));
  }
  const bytes = new Uint8Array(values.length * 4);
  const view = new DataView(bytes.buffer);
  for (let index = 0; index < values.length; index++) {
    view.setFloat32(index * 4, values[index], true);
  }
  return encodedBytes(bytes);
}

export function encodeSampleAsset(nodeId, stereo, sourceRate, label) {
  const frames = stereo?.length / 2;
  if (!(stereo instanceof Float32Array) || !validMetadata({ sourceRate, frames, label })) {
    throw new TypeError('Invalid decoded stereo sample');
  }
  return { nodeId, sourceRate, frames, label, pcmF32Base64: encodePcmBase64(stereo) };
}

function checkAssetMetadata(asset) {
  if (
    !asset ||
    typeof asset !== 'object' ||
    Array.isArray(asset) ||
    Object.keys(asset).length !== 5 ||
    !['nodeId', 'sourceRate', 'frames', 'label', 'pcmF32Base64'].every((key) =>
      Object.hasOwn(asset, key),
    )
  ) {
    throw new TypeError('Invalid portable sample asset');
  }
  // Read caller-owned fields once. Cache decisions and the retained record
  // must describe the same payload even when input properties are accessors.
  const value = {
    nodeId: asset.nodeId,
    sourceRate: asset.sourceRate,
    frames: asset.frames,
    label: asset.label,
    pcmF32Base64: asset.pcmF32Base64,
  };
  if (
    !Number.isInteger(value.nodeId) ||
    value.nodeId < 1 ||
    value.nodeId > 0xffffffff ||
    !validMetadata(value) ||
    typeof value.pcmF32Base64 !== 'string' ||
    value.pcmF32Base64.length !== 4 * Math.ceil((value.frames * 8) / 3)
  ) {
    throw new TypeError('Invalid portable sample asset');
  }
  return value;
}

function hasCanonicalBase64Padding(str) {
  const len = str.length;
  if (len === 0 || (len & 3) !== 0) return false;
  if (str.charCodeAt(len - 1) === 61) {
    if (str.charCodeAt(len - 2) === 61) {
      const idx = BASE64.indexOf(str[len - 3]);
      if (idx < 0 || (idx & 0x0f) !== 0) return false;
    } else {
      const idx = BASE64.indexOf(str[len - 2]);
      if (idx < 0 || (idx & 0x03) !== 0) return false;
    }
  }
  return true;
}

function decodeBytes(asset, knownValid) {
  const b64 = asset.pcmF32Base64;
  const expectedBytes = asset.frames * 8;
  if (!knownValid) {
    if (!/^[A-Za-z0-9+/]*={0,2}$/.test(b64)) {
      throw new TypeError('Invalid portable sample asset');
    }
    if (!hasCanonicalBase64Padding(b64)) {
      throw new TypeError('Noncanonical PCM encoding');
    }
  }
  let bytes;
  if (typeof atob === 'function') {
    const binary = atob(b64);
    if (binary.length !== expectedBytes) throw new TypeError('Invalid PCM byte count');
    bytes = new Uint8Array(binary.length);
    for (let index = 0; index < binary.length; index++) bytes[index] = binary.charCodeAt(index);
  } else if (HAS_UINT8_FROM_BASE64) {
    try {
      bytes = Uint8Array.fromBase64(b64, { lastChunkHandling: 'strict' });
    } catch {
      throw new TypeError('Invalid portable sample asset');
    }
    if (bytes.length !== expectedBytes) throw new TypeError('Invalid PCM byte count');
  } else {
    bytes = new Uint8Array(expectedBytes);
    let position = 0;
    for (let index = 0; index < b64.length; index += 4) {
      const part = b64.slice(index, index + 4);
      const value =
        (BASE64.indexOf(part[0]) << 18) |
        (BASE64.indexOf(part[1]) << 12) |
        ((part[2] === '=' ? 0 : BASE64.indexOf(part[2])) << 6) |
        (part[3] === '=' ? 0 : BASE64.indexOf(part[3]));
      bytes[position++] = value >>> 16;
      if (part[2] !== '=') bytes[position++] = value >>> 8;
      if (part[3] !== '=') bytes[position++] = value;
    }
    if (position !== bytes.length) throw new TypeError('Invalid PCM byte count');
  }
  return bytes;
}

// Internal project validation does not need to materialize a Float32Array.
// Metadata is checked on every call even when the identical payload is known.
export function validateSampleAsset(asset) {
  asset = checkAssetMetadata(asset);
  if (validatedPayloads.has(asset.pcmF32Base64)) return asset;
  const bytes = decodeBytes(asset, false);
  const count = asset.frames * 2;
  if (IS_LITTLE_ENDIAN && (bytes.byteOffset & 3) === 0) {
    const floats = new Float32Array(bytes.buffer, bytes.byteOffset, count);
    for (let index = 0; index < count; index++) {
      if (!Number.isFinite(floats[index])) throw new TypeError('Nonfinite PCM sample');
    }
  } else {
    const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
    for (let index = 0; index < count; index++) {
      if (!Number.isFinite(view.getFloat32(index * 4, true)))
        throw new TypeError('Nonfinite PCM sample');
    }
  }
  rememberPayload(asset.pcmF32Base64);
  return asset;
}

export function decodeSampleAsset(asset) {
  asset = checkAssetMetadata(asset);
  const knownValid = validatedPayloads.has(asset.pcmF32Base64);
  const bytes = decodeBytes(asset, knownValid);
  const count = asset.frames * 2;
  let stereo;
  if (IS_LITTLE_ENDIAN && (bytes.byteOffset & 3) === 0 && bytes.byteLength === count * 4) {
    stereo = new Float32Array(bytes.buffer, bytes.byteOffset, count);
    if (!knownValid) {
      for (let index = 0; index < count; index++) {
        if (!Number.isFinite(stereo[index])) throw new TypeError('Nonfinite PCM sample');
      }
    }
  } else {
    const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
    stereo = new Float32Array(count);
    for (let index = 0; index < count; index++) {
      const value = view.getFloat32(index * 4, true);
      if (!Number.isFinite(value)) throw new TypeError('Nonfinite PCM sample');
      stereo[index] = value;
    }
  }
  rememberPayload(asset.pcmF32Base64);
  return { nodeId: asset.nodeId, sourceRate: asset.sourceRate, stereo };
}
