// @ts-self-types="./device-state-v1.d.ts"

/**
 * Layer 1 (`device-and-state-v1`) portable device container, state snapshot,
 * and content-addressed asset contract.
 *
 * Pure zero-dependency ESM: works in Node.js and browsers. SHA-256 uses
 * WebCrypto (`globalThis.crypto.subtle.digest('SHA-256', ...)`).
 */

const MAX_ENTRIES = 4096;
const MAX_PATH_BYTES = 256;
const MAX_MANIFEST_BYTES = 1024 * 1024;
const MAX_GRAPH_BYTES = 8 * 1024 * 1024;
const MAX_ASSET_BYTES = 256 * 1024 * 1024;
const MAX_CONTAINER_BYTES = 512 * 1024 * 1024;
const MAX_MFR1_META = 256;
const MAX_RESOURCE_STAGING_FLOATS = 57_601_024;
const MAX_U32 = 0xffffffff;

const UTF8_ENCODER = new TextEncoder();
const UTF8_DECODER = new TextDecoder('utf-8', { fatal: true });

const SHA256_HEX_RE = /^[0-9a-f]{64}$/;
const ASSET_ENTRY_RE = /^assets\/sha256-([0-9a-f]{64})\.mfr1$/;

const ZIP_LOCAL_SIG = 0x04034b50;
const ZIP_CENTRAL_SIG = 0x02014b50;
const ZIP_EOCD_SIG = 0x06054b50;
const ZIP_ENCRYPTED_FLAG = 0x0001;

// ---------------------------------------------------------------------------
// Typed errors
// ---------------------------------------------------------------------------

/** Typed error carrying one of the canonical `device-and-state-v1` error codes. */
export class DeviceStateError extends Error {
  constructor(code, message, details) {
    super(message);
    this.name = 'DeviceStateError';
    this.code = code;
    if (details !== undefined) this.details = details;
  }
}

function fail(code, message, details) {
  throw new DeviceStateError(code, message, details);
}

// ---------------------------------------------------------------------------
// Primitive helpers
// ---------------------------------------------------------------------------

function isPlainObject(value) {
  return Boolean(value) && typeof value === 'object' && !Array.isArray(value);
}

function hasOwn(obj, key) {
  return Object.prototype.hasOwnProperty.call(obj, key);
}

function ownProp(obj, key) {
  return hasOwn(obj, key) ? obj[key] : undefined;
}

function defineProp(obj, key, value) {
  Object.defineProperty(obj, key, {
    value,
    enumerable: true,
    writable: true,
    configurable: true,
  });
}

function utf8Encode(text) {
  return UTF8_ENCODER.encode(text);
}

function utf8Decode(bytes) {
  return UTF8_DECODER.decode(bytes);
}

function copyBytes(view) {
  return new Uint8Array(view);
}

function toUint8Array(input, label = 'bytes') {
  if (input instanceof Uint8Array) {
    return new Uint8Array(input.buffer, input.byteOffset, input.byteLength);
  }
  if (input instanceof ArrayBuffer) {
    return new Uint8Array(input);
  }
  if (ArrayBuffer.isView(input)) {
    return new Uint8Array(input.buffer, input.byteOffset, input.byteLength);
  }
  throw new DeviceStateError(
    'INVALID_FORMAT',
    `${label} must be a Uint8Array, ArrayBuffer, or view`,
  );
}

function compareBytes(a, b) {
  const len = Math.min(a.length, b.length);
  for (let i = 0; i < len; i++) {
    if (a[i] !== b[i]) return a[i] - b[i];
  }
  return a.length - b.length;
}

function compareUtf8Strings(a, b) {
  return compareBytes(utf8Encode(a), utf8Encode(b));
}

function bytesToHex(bytes) {
  let out = '';
  for (let i = 0; i < bytes.length; i++) {
    out += bytes[i].toString(16).padStart(2, '0');
  }
  return out;
}

async function sha256Bytes(bytes) {
  const subtle = globalThis.crypto && globalThis.crypto.subtle;
  if (!subtle) {
    throw new DeviceStateError('INVALID_FORMAT', 'WebCrypto subtle.digest is unavailable');
  }
  const digest = await subtle.digest('SHA-256', toUint8Array(bytes));
  return new Uint8Array(digest);
}

async function sha256Hex(bytes) {
  return bytesToHex(await sha256Bytes(bytes));
}

function readU32(value, label) {
  if (typeof value !== 'number' || !Number.isInteger(value) || value < 0 || value > MAX_U32) {
    fail('INVALID_FORMAT', `${label} must be a u32 integer`);
  }
  return value;
}

function readOptionalU32(obj, key, context) {
  const value = ownProp(obj, key);
  if (value === undefined || value === null) return 0;
  return readU32(value, `${context}.${key}`);
}

function readU64Safe(value, label) {
  if (
    typeof value !== 'number' ||
    !Number.isInteger(value) ||
    value < 0 ||
    value > Number.MAX_SAFE_INTEGER
  ) {
    fail('INVALID_FORMAT', `${label} must be a non-negative safe integer`);
  }
  return value;
}

function readOptionalString(obj, key, context) {
  const value = ownProp(obj, key);
  if (value === undefined || value === null) return undefined;
  if (typeof value !== 'string') {
    fail('INVALID_FORMAT', `${context}.${key} must be a string`);
  }
  return value;
}

// ---------------------------------------------------------------------------
// Canonical JSON serialization (recursive UTF-8 sorted keys, ECMAScript numbers)
// ---------------------------------------------------------------------------

function writeCanonicalJson(value, indent, out) {
  if (value === null) {
    out.push('null');
    return;
  }
  if (typeof value === 'boolean') {
    out.push(value ? 'true' : 'false');
    return;
  }
  if (typeof value === 'number') {
    if (!Number.isFinite(value)) {
      fail('NON_FINITE_DATA', 'Cannot serialize non-finite JSON number');
    }
    const normalized = Object.is(value, -0) ? 0 : value;
    out.push(String(normalized));
    return;
  }
  if (typeof value === 'string') {
    out.push(JSON.stringify(value));
    return;
  }
  if (Array.isArray(value)) {
    if (value.length === 0) {
      out.push('[]');
      return;
    }
    out.push('[\n');
    const childIndent = indent + 2;
    const pad = ' '.repeat(childIndent);
    for (let i = 0; i < value.length; i++) {
      if (i > 0) out.push(',\n');
      out.push(pad);
      writeCanonicalJson(value[i], childIndent, out);
    }
    out.push('\n', ' '.repeat(indent), ']');
    return;
  }
  if (isPlainObject(value)) {
    const keys = Object.keys(value).filter((k) => value[k] !== undefined);
    if (keys.length === 0) {
      out.push('{}');
      return;
    }
    keys.sort(compareUtf8Strings);
    out.push('{\n');
    const childIndent = indent + 2;
    const pad = ' '.repeat(childIndent);
    for (let i = 0; i < keys.length; i++) {
      if (i > 0) out.push(',\n');
      const key = keys[i];
      out.push(pad, JSON.stringify(key), ': ');
      writeCanonicalJson(value[key], childIndent, out);
    }
    out.push('\n', ' '.repeat(indent), '}');
    return;
  }
  fail('INVALID_FORMAT', 'Unsupported value in canonical JSON serialization');
}

function stringifyCanonicalJson(value) {
  const out = [];
  writeCanonicalJson(value, 0, out);
  out.push('\n');
  return out.join('');
}

// ---------------------------------------------------------------------------
// Strict RFC 4648 Base64 (standard alphabet, no whitespace, canonical padding)
// ---------------------------------------------------------------------------

const BASE64_ALPHABET = 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/';
const BASE64_LOOKUP = new Int16Array(128).fill(-1);
for (let i = 0; i < BASE64_ALPHABET.length; i++) {
  BASE64_LOOKUP[BASE64_ALPHABET.charCodeAt(i)] = i;
}

function encodeBase64(bytes) {
  const len = bytes.length;
  if (len === 0) return '';
  const chunks = [];
  const chunkSize = 3 * 4096;
  for (let start = 0; start < len; start += chunkSize) {
    const end = Math.min(len, start + chunkSize);
    let out = '';
    for (let i = start; i < end; i += 3) {
      const b0 = bytes[i];
      const hasB1 = i + 1 < end;
      const hasB2 = i + 2 < end;
      const b1 = hasB1 ? bytes[i + 1] : 0;
      const b2 = hasB2 ? bytes[i + 2] : 0;
      const triplet = (b0 << 16) | (b1 << 8) | b2;
      out += BASE64_ALPHABET[(triplet >>> 18) & 0x3f];
      out += BASE64_ALPHABET[(triplet >>> 12) & 0x3f];
      out += hasB1 ? BASE64_ALPHABET[(triplet >>> 6) & 0x3f] : '=';
      out += hasB2 ? BASE64_ALPHABET[triplet & 0x3f] : '=';
    }
    chunks.push(out);
  }
  return chunks.join('');
}

function decodeBase64(base64) {
  if (typeof base64 !== 'string') {
    fail('INVALID_FORMAT', 'Base64 payload must be a string');
  }
  const len = base64.length;
  if (len === 0) return new Uint8Array(0);
  if (len % 4 !== 0) {
    fail('INVALID_FORMAT', 'Invalid base64 length');
  }
  let padding = 0;
  if (base64.charCodeAt(len - 1) === 61) {
    padding = 1;
    if (base64.charCodeAt(len - 2) === 61) {
      padding = 2;
    }
  }
  const outLen = (len / 4) * 3 - padding;
  const out = new Uint8Array(outLen);
  let outIdx = 0;
  const lastGroup = len - 4;
  for (let i = 0; i < len; i += 4) {
    const isLast = i === lastGroup;
    const c0 = base64.charCodeAt(i);
    const c1 = base64.charCodeAt(i + 1);
    const c2 = base64.charCodeAt(i + 2);
    const c3 = base64.charCodeAt(i + 3);
    const v0 = c0 < 128 ? BASE64_LOOKUP[c0] : -1;
    const v1 = c1 < 128 ? BASE64_LOOKUP[c1] : -1;
    if (v0 < 0 || v1 < 0) {
      fail('INVALID_FORMAT', 'Invalid base64 character');
    }
    if (isLast && padding === 2) {
      if (c2 !== 61 || c3 !== 61) {
        fail('INVALID_FORMAT', 'Invalid base64 padding');
      }
      if ((v1 & 0x0f) !== 0) {
        fail('INVALID_FORMAT', 'Non-zero trailing bits in base64');
      }
      out[outIdx++] = ((v0 << 2) | (v1 >>> 4)) & 0xff;
      continue;
    }
    const v2 = c2 < 128 ? BASE64_LOOKUP[c2] : -1;
    if (v2 < 0) {
      fail('INVALID_FORMAT', 'Invalid base64 character');
    }
    if (isLast && padding === 1) {
      if (c3 !== 61) {
        fail('INVALID_FORMAT', 'Invalid base64 padding');
      }
      if ((v2 & 0x03) !== 0) {
        fail('INVALID_FORMAT', 'Non-zero trailing bits in base64');
      }
      const triplet = (v0 << 18) | (v1 << 12) | (v2 << 6);
      out[outIdx++] = (triplet >>> 16) & 0xff;
      out[outIdx++] = (triplet >>> 8) & 0xff;
      continue;
    }
    const v3 = c3 < 128 ? BASE64_LOOKUP[c3] : -1;
    if (v3 < 0) {
      fail('INVALID_FORMAT', 'Invalid base64 character');
    }
    const triplet = (v0 << 18) | (v1 << 12) | (v2 << 6) | v3;
    out[outIdx++] = (triplet >>> 16) & 0xff;
    out[outIdx++] = (triplet >>> 8) & 0xff;
    out[outIdx++] = triplet & 0xff;
  }
  return out;
}

// ---------------------------------------------------------------------------
// Store-only canonical ZIP (method 0)
// ---------------------------------------------------------------------------

const CRC_TABLE = new Uint32Array(256);
for (let i = 0; i < 256; i++) {
  let c = i;
  for (let k = 0; k < 8; k++) {
    c = (c & 1) !== 0 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
  }
  CRC_TABLE[i] = c >>> 0;
}

function crc32(bytes) {
  let c = 0xffffffff;
  for (let i = 0; i < bytes.length; i++) {
    c = CRC_TABLE[(c ^ bytes[i]) & 0xff] ^ (c >>> 8);
  }
  return (c ^ 0xffffffff) >>> 0;
}

function validateEntryPath(name, byteLength) {
  if (typeof name !== 'string' || name.length === 0) {
    fail('INVALID_ENTRY_PATH', 'ZIP entry path must be a non-empty string');
  }
  if (byteLength > MAX_PATH_BYTES) {
    fail('INVALID_ENTRY_PATH', `ZIP entry path exceeds ${MAX_PATH_BYTES} UTF-8 bytes: ${name}`);
  }
  if (name.includes('\0') || name.includes('\\')) {
    fail('INVALID_ENTRY_PATH', `ZIP entry path contains forbidden byte: ${name}`);
  }
  if (name.startsWith('/')) {
    fail('INVALID_ENTRY_PATH', `ZIP entry path must not start with '/': ${name}`);
  }
  if (/^[A-Za-z]:/.test(name)) {
    fail('INVALID_ENTRY_PATH', `ZIP entry path must not have a Windows drive prefix: ${name}`);
  }
  const segments = name.split('/');
  for (const segment of segments) {
    if (segment === '' || segment === '.' || segment === '..') {
      fail('INVALID_ENTRY_PATH', `ZIP entry path has an unsafe segment: ${name}`);
    }
  }
}

function entryDataToBytes(data) {
  if (typeof data === 'string') return utf8Encode(data);
  if (data instanceof Uint8Array) return data;
  if (data instanceof ArrayBuffer) return new Uint8Array(data);
  if (ArrayBuffer.isView(data)) {
    return new Uint8Array(data.buffer, data.byteOffset, data.byteLength);
  }
  fail('INVALID_FORMAT', 'ZIP entry data must be a string or binary buffer');
}

/**
 * Encode entries as a canonical Store-only ZIP (`method 0`, UTF-8 flag `0x0800`,
 * deterministic timestamp, Central Directory sorted by UTF-8 byte order).
 */
export function encodeStoreZip(entries) {
  if (!Array.isArray(entries)) {
    fail('INVALID_FORMAT', 'encodeStoreZip expects an array of { name, data } entries');
  }
  if (entries.length > MAX_ENTRIES) {
    fail('LIMIT_EXCEEDED', `ZIP contains ${entries.length} entries (max ${MAX_ENTRIES})`);
  }

  const seen = new Set();
  const normalized = [];
  for (const entry of entries) {
    if (!isPlainObject(entry)) {
      fail('INVALID_FORMAT', 'ZIP entry must be an object { name, data }');
    }
    const name = ownProp(entry, 'name');
    const nameBytes = typeof name === 'string' ? utf8Encode(name) : new Uint8Array(0);
    validateEntryPath(name, nameBytes.length);
    if (seen.has(name)) {
      fail('DUPLICATE_ENTRY', `Duplicate ZIP entry: ${name}`);
    }
    seen.add(name);
    const data = entryDataToBytes(ownProp(entry, 'data'));
    if (data.length > MAX_ASSET_BYTES) {
      fail('LIMIT_EXCEEDED', `ZIP entry exceeds ${MAX_ASSET_BYTES} bytes: ${name}`);
    }
    normalized.push({ name, nameBytes, data });
  }

  normalized.sort((a, b) => compareBytes(a.nameBytes, b.nameBytes));

  let localSize = 0;
  let centralSize = 0;
  for (const entry of normalized) {
    localSize += 30 + entry.nameBytes.length + entry.data.length;
    centralSize += 46 + entry.nameBytes.length;
  }
  const totalSize = localSize + centralSize + 22;
  if (totalSize > MAX_CONTAINER_BYTES) {
    fail('LIMIT_EXCEEDED', `ZIP container exceeds ${MAX_CONTAINER_BYTES} bytes`);
  }

  const out = new Uint8Array(totalSize);
  const view = new DataView(out.buffer);
  let offset = 0;
  const centralOffset = localSize;
  let centralCursor = centralOffset;

  for (const entry of normalized) {
    const crc = crc32(entry.data);
    const size = entry.data.length;

    // Local File Header (30 bytes + name)
    view.setUint32(offset, ZIP_LOCAL_SIG, true);
    view.setUint16(offset + 4, 20, true);
    view.setUint16(offset + 6, 0x0800, true);
    view.setUint16(offset + 8, 0, true);
    view.setUint16(offset + 10, 0, true);
    view.setUint16(offset + 12, 0x0021, true);
    view.setUint32(offset + 14, crc, true);
    view.setUint32(offset + 18, size, true);
    view.setUint32(offset + 22, size, true);
    view.setUint16(offset + 26, entry.nameBytes.length, true);
    view.setUint16(offset + 28, 0, true);
    out.set(entry.nameBytes, offset + 30);
    out.set(entry.data, offset + 30 + entry.nameBytes.length);
    const localHeaderOffset = offset;
    offset += 30 + entry.nameBytes.length + size;

    // Central Directory Header (46 bytes + name)
    view.setUint32(centralCursor, ZIP_CENTRAL_SIG, true);
    view.setUint16(centralCursor + 4, 20, true);
    view.setUint16(centralCursor + 6, 20, true);
    view.setUint16(centralCursor + 8, 0x0800, true);
    view.setUint16(centralCursor + 10, 0, true);
    view.setUint16(centralCursor + 12, 0, true);
    view.setUint16(centralCursor + 14, 0x0021, true);
    view.setUint32(centralCursor + 16, crc, true);
    view.setUint32(centralCursor + 20, size, true);
    view.setUint32(centralCursor + 24, size, true);
    view.setUint16(centralCursor + 28, entry.nameBytes.length, true);
    view.setUint16(centralCursor + 30, 0, true);
    view.setUint16(centralCursor + 32, 0, true);
    view.setUint16(centralCursor + 34, 0, true);
    view.setUint16(centralCursor + 36, 0, true);
    view.setUint32(centralCursor + 38, 0, true);
    view.setUint32(centralCursor + 42, localHeaderOffset, true);
    out.set(entry.nameBytes, centralCursor + 46);
    centralCursor += 46 + entry.nameBytes.length;
  }

  // End of Central Directory (22 bytes)
  const eocd = localSize + centralSize;
  view.setUint32(eocd, ZIP_EOCD_SIG, true);
  view.setUint16(eocd + 4, 0, true);
  view.setUint16(eocd + 6, 0, true);
  view.setUint16(eocd + 8, normalized.length, true);
  view.setUint16(eocd + 10, normalized.length, true);
  view.setUint32(eocd + 12, centralSize, true);
  view.setUint32(eocd + 16, centralOffset, true);
  view.setUint16(eocd + 20, 0, true);

  return out;
}

/**
 * Decode a Store-only canonical ZIP. Refuses non-store compression, unsafe or
 * duplicate entry paths, unsorted Central Directory, overlapping/non-contiguous
 * local entries, CRC/size mismatches, and container limit violations.
 */
export function decodeStoreZip(input) {
  const bytes = toUint8Array(input, 'ZIP bytes');
  if (bytes.length > MAX_CONTAINER_BYTES) {
    fail('LIMIT_EXCEEDED', `ZIP container exceeds ${MAX_CONTAINER_BYTES} bytes`);
  }
  if (bytes.length < 22) {
    fail('INVALID_FORMAT', 'ZIP archive is truncated');
  }
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);

  let eocdPos = -1;
  const minEocd = Math.max(0, bytes.length - 22 - 65535);
  for (let i = bytes.length - 22; i >= minEocd; i--) {
    if (view.getUint32(i, true) === ZIP_EOCD_SIG) {
      const commentLen = view.getUint16(i + 20, true);
      if (i + 22 + commentLen === bytes.length) {
        eocdPos = i;
        break;
      }
    }
  }
  if (eocdPos < 0) {
    fail('INVALID_FORMAT', 'ZIP end-of-central-directory record not found');
  }

  const diskNumber = view.getUint16(eocdPos + 4, true);
  const cdDisk = view.getUint16(eocdPos + 6, true);
  const diskEntries = view.getUint16(eocdPos + 8, true);
  const totalEntries = view.getUint16(eocdPos + 10, true);
  const cdSize = view.getUint32(eocdPos + 12, true);
  const cdOffset = view.getUint32(eocdPos + 16, true);
  if (diskNumber !== 0 || cdDisk !== 0 || diskEntries !== totalEntries) {
    fail('INVALID_FORMAT', 'Multi-disk ZIP archives are not supported');
  }
  if (totalEntries > MAX_ENTRIES) {
    fail('LIMIT_EXCEEDED', `ZIP contains ${totalEntries} entries (max ${MAX_ENTRIES})`);
  }
  const cdEnd = cdOffset + cdSize;
  if (cdOffset > eocdPos || cdEnd !== eocdPos) {
    fail('INVALID_FORMAT', 'ZIP central directory does not end at EOCD');
  }

  // Pass 1: validate every Central Directory record in order.
  const central = [];
  const seen = new Set();
  let cursor = cdOffset;
  for (let index = 0; index < totalEntries; index++) {
    if (cursor + 46 > cdEnd) {
      fail('INVALID_FORMAT', 'ZIP central directory entry is truncated');
    }
    if (view.getUint32(cursor, true) !== ZIP_CENTRAL_SIG) {
      fail('INVALID_FORMAT', 'ZIP central directory entry has an invalid signature');
    }
    const flags = view.getUint16(cursor + 8, true);
    const method = view.getUint16(cursor + 10, true);
    const crc = view.getUint32(cursor + 16, true);
    const compSize = view.getUint32(cursor + 20, true);
    const uncompSize = view.getUint32(cursor + 24, true);
    const nameLen = view.getUint16(cursor + 28, true);
    const extraLen = view.getUint16(cursor + 30, true);
    const commentLen = view.getUint16(cursor + 32, true);
    const localOffset = view.getUint32(cursor + 42, true);
    const nextCursor = cursor + 46 + nameLen + extraLen + commentLen;
    if (nextCursor > cdEnd) {
      fail('INVALID_FORMAT', 'ZIP central directory entry extends past bounds');
    }

    const nameBytes = bytes.subarray(cursor + 46, cursor + 46 + nameLen);
    let name;
    try {
      name = utf8Decode(nameBytes);
    } catch {
      fail('INVALID_ENTRY_PATH', 'ZIP entry name is not valid UTF-8');
    }
    if (method !== 0) {
      fail(
        'UNSUPPORTED_COMPRESSION',
        `ZIP entry "${name}" uses compression method ${method}; only method 0 (store) is supported`,
      );
    }
    if ((flags & ZIP_ENCRYPTED_FLAG) !== 0) {
      fail('INVALID_FORMAT', `Encrypted ZIP entry "${name}" is not supported`);
    }
    validateEntryPath(name, nameBytes.length);
    if (seen.has(name)) {
      fail('DUPLICATE_ENTRY', `Duplicate ZIP entry: ${name}`);
    }
    seen.add(name);
    if (compSize !== uncompSize) {
      fail(
        'INVALID_FORMAT',
        `Stored ZIP entry "${name}" has mismatched compressed/uncompressed size`,
      );
    }
    if (compSize > MAX_ASSET_BYTES) {
      fail('LIMIT_EXCEEDED', `ZIP entry "${name}" exceeds ${MAX_ASSET_BYTES} bytes`);
    }
    central.push({ name, nameBytes, crc, compSize, localOffset });
    cursor = nextCursor;
  }
  if (cursor !== cdEnd) {
    fail('INVALID_FORMAT', 'ZIP central directory has trailing bytes');
  }
  for (let i = 1; i < central.length; i++) {
    if (compareBytes(central[i - 1].nameBytes, central[i].nameBytes) > 0) {
      fail('INVALID_FORMAT', 'ZIP central directory is not lexicographically sorted');
    }
  }

  // Pass 2: validate strictly contiguous non-overlapping local entries from 0..cdOffset.
  const entries = [];
  let expectedOffset = 0;
  for (const entry of central) {
    if (entry.localOffset !== expectedOffset) {
      fail(
        'INVALID_FORMAT',
        `ZIP entry "${entry.name}" local offset ${entry.localOffset} is non-contiguous/overlapping (expected ${expectedOffset})`,
      );
    }
    if (entry.localOffset + 30 > cdOffset) {
      fail('INVALID_FORMAT', `ZIP local header for "${entry.name}" is out of bounds`);
    }
    if (view.getUint32(entry.localOffset, true) !== ZIP_LOCAL_SIG) {
      fail('INVALID_FORMAT', `ZIP local header for "${entry.name}" has an invalid signature`);
    }
    const localFlags = view.getUint16(entry.localOffset + 6, true);
    const localMethod = view.getUint16(entry.localOffset + 8, true);
    if (localMethod !== 0) {
      fail(
        'UNSUPPORTED_COMPRESSION',
        `ZIP local entry "${entry.name}" uses compression method ${localMethod}`,
      );
    }
    if ((localFlags & ZIP_ENCRYPTED_FLAG) !== 0) {
      fail('INVALID_FORMAT', `Encrypted ZIP entry "${entry.name}" is not supported`);
    }
    const localCrc = view.getUint32(entry.localOffset + 14, true);
    const localCompSize = view.getUint32(entry.localOffset + 18, true);
    const localUncompSize = view.getUint32(entry.localOffset + 22, true);
    const localNameLen = view.getUint16(entry.localOffset + 26, true);
    const localExtraLen = view.getUint16(entry.localOffset + 28, true);
    if (
      localCrc !== entry.crc ||
      localCompSize !== entry.compSize ||
      localUncompSize !== entry.compSize
    ) {
      fail('INVALID_FORMAT', `ZIP local/central metadata mismatch for "${entry.name}"`);
    }
    const localNameStart = entry.localOffset + 30;
    const localNameEnd = localNameStart + localNameLen;
    const dataStart = localNameEnd + localExtraLen;
    const dataEnd = dataStart + entry.compSize;
    if (dataEnd > cdOffset || dataEnd > bytes.length) {
      fail('INVALID_FORMAT', `ZIP entry "${entry.name}" data is out of bounds`);
    }
    const localName = bytes.subarray(localNameStart, localNameEnd);
    if (compareBytes(localName, entry.nameBytes) !== 0) {
      fail('INVALID_FORMAT', `ZIP local entry name mismatch for "${entry.name}"`);
    }

    const slice = bytes.subarray(dataStart, dataEnd);
    if (crc32(slice) !== entry.crc) {
      fail('DIGEST_MISMATCH', `ZIP CRC-32 mismatch for "${entry.name}"`);
    }
    expectedOffset = dataEnd;
    entries.push({ name: entry.name, data: copyBytes(slice) });
  }
  if (expectedOffset !== cdOffset) {
    fail(
      'INVALID_FORMAT',
      `ZIP local entries end at ${expectedOffset}, expected central directory at ${cdOffset}`,
    );
  }

  return entries;
}

// ---------------------------------------------------------------------------
// Canonical MFR1 framing
// ---------------------------------------------------------------------------

function toFiniteFloat32(value, label) {
  const raw = Number(value);
  if (!Number.isFinite(raw)) {
    fail('NON_FINITE_DATA', `${label} contains a non-finite value`);
  }
  const f32 = Math.fround(raw);
  if (!Number.isFinite(f32)) {
    fail('NON_FINITE_DATA', `${label} overflows float32`);
  }
  return Object.is(f32, -0) ? 0 : f32;
}

function normalizeFloatInput(input, label) {
  if (input === undefined || input === null) return [];
  if (typeof input === 'string') {
    fail('INVALID_FORMAT', `${label} must be an array-like of numbers`);
  }
  if (Array.isArray(input) || ArrayBuffer.isView(input)) {
    const out = new Array(input.length);
    for (let i = 0; i < input.length; i++) {
      out[i] = toFiniteFloat32(input[i], `${label}[${i}]`);
    }
    return out;
  }
  fail('INVALID_FORMAT', `${label} must be an array-like of numbers`);
}

/**
 * Encode canonical `MFR1` bytes and compute their lowercase SHA-256 digest.
 * Rejects non-finite floats and canonicalizes `-0.0` to `+0.0`.
 */
export async function encodeMfr1(input = {}) {
  if (!isPlainObject(input)) {
    fail('INVALID_FORMAT', 'encodeMfr1 expects { kind, meta, data }');
  }
  const kind = Number(ownProp(input, 'kind'));
  if (!Number.isInteger(kind) || kind < 0 || kind > MAX_U32) {
    fail('INVALID_FORMAT', `MFR1 resource kind must be a u32 (got ${ownProp(input, 'kind')})`);
  }
  const meta = normalizeFloatInput(ownProp(input, 'meta'), 'meta');
  const data = normalizeFloatInput(ownProp(input, 'data'), 'data');
  if (meta.length > MAX_MFR1_META) {
    fail('LIMIT_EXCEEDED', `MFR1 metadata has ${meta.length} floats (max ${MAX_MFR1_META})`);
  }
  if (meta.length + data.length > MAX_RESOURCE_STAGING_FLOATS) {
    fail(
      'LIMIT_EXCEEDED',
      `MFR1 frame has ${meta.length + data.length} floats (max ${MAX_RESOURCE_STAGING_FLOATS})`,
    );
  }

  const totalLength = 24 + 4 * (meta.length + data.length);
  const bytes = new Uint8Array(totalLength);
  const view = new DataView(bytes.buffer);
  bytes[0] = 0x4d;
  bytes[1] = 0x46;
  bytes[2] = 0x52;
  bytes[3] = 0x31;
  view.setUint16(4, 1, true);
  view.setUint16(6, 0, true);
  view.setUint32(8, kind >>> 0, true);
  view.setUint32(12, meta.length >>> 0, true);
  view.setUint32(16, data.length >>> 0, true);
  view.setUint32(20, 0, true);

  let offset = 24;
  for (let i = 0; i < meta.length; i++) {
    view.setFloat32(offset, meta[i], true);
    offset += 4;
  }
  for (let i = 0; i < data.length; i++) {
    view.setFloat32(offset, data[i], true);
    offset += 4;
  }

  return { bytes, digest: await sha256Hex(bytes) };
}

/**
 * Decode a canonical `MFR1` frame, rejecting malformed headers, flags, sizes,
 * trailing bytes, and non-finite floats.
 */
export function decodeMfr1(input) {
  const bytes = toUint8Array(input, 'MFR1 bytes');
  if (bytes.length < 24) {
    fail('INVALID_FORMAT', 'MFR1 frame is shorter than its 24-byte header');
  }
  if (bytes[0] !== 0x4d || bytes[1] !== 0x46 || bytes[2] !== 0x52 || bytes[3] !== 0x31) {
    fail('INVALID_FORMAT', 'MFR1 magic mismatch');
  }
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const version = view.getUint16(4, true);
  const flags = view.getUint16(6, true);
  const kind = view.getUint32(8, true);
  const metaLen = view.getUint32(12, true);
  const dataLen = view.getUint32(16, true);
  const reserved = view.getUint32(20, true);
  if (version !== 1) {
    fail('INVALID_FORMAT', `Unsupported MFR1 version ${version}`);
  }
  if (flags !== 0) {
    fail('INVALID_FORMAT', `Unsupported non-zero MFR1 flags ${flags}`);
  }
  if (reserved !== 0) {
    fail('INVALID_FORMAT', 'MFR1 reserved field must be zero');
  }
  if (metaLen > MAX_MFR1_META) {
    fail('LIMIT_EXCEEDED', `MFR1 metadata has ${metaLen} floats (max ${MAX_MFR1_META})`);
  }
  if (metaLen + dataLen > MAX_RESOURCE_STAGING_FLOATS) {
    fail(
      'LIMIT_EXCEEDED',
      `MFR1 frame has ${metaLen + dataLen} floats (max ${MAX_RESOURCE_STAGING_FLOATS})`,
    );
  }
  const expectedLength = 24 + 4 * (metaLen + dataLen);
  if (bytes.length !== expectedLength) {
    fail(
      'INVALID_FORMAT',
      `MFR1 frame length ${bytes.length} does not match declared length ${expectedLength}`,
    );
  }

  const meta = new Float32Array(metaLen);
  const data = new Float32Array(dataLen);
  let offset = 24;
  for (let i = 0; i < metaLen; i++) {
    const value = view.getFloat32(offset, true);
    if (!Number.isFinite(value)) {
      fail('NON_FINITE_DATA', `MFR1 meta[${i}] is not finite`);
    }
    meta[i] = Object.is(value, -0) ? 0 : value;
    offset += 4;
  }
  for (let i = 0; i < dataLen; i++) {
    const value = view.getFloat32(offset, true);
    if (!Number.isFinite(value)) {
      fail('NON_FINITE_DATA', `MFR1 data[${i}] is not finite`);
    }
    data[i] = Object.is(value, -0) ? 0 : value;
    offset += 4;
  }

  return { version, flags, kind, meta, data };
}

// ---------------------------------------------------------------------------
// Canonical source provenance digest
// ---------------------------------------------------------------------------

/**
 * Compute the canonical `sourceSha256` over sorted `path + NUL + u64LE(len) + bytes`.
 */
export async function computeSourceSha256(sourceEntries) {
  if (!Array.isArray(sourceEntries)) {
    fail('INVALID_FORMAT', 'computeSourceSha256 expects an array of { path, data } entries');
  }
  const normalized = sourceEntries.map((item) => {
    if (!isPlainObject(item) || typeof ownProp(item, 'path') !== 'string') {
      fail('INVALID_FORMAT', 'Source entry must be { path: string, data: bytes }');
    }
    const pathBytes = utf8Encode(ownProp(item, 'path'));
    const data = entryDataToBytes(ownProp(item, 'data'));
    return { pathBytes, data };
  });
  normalized.sort((a, b) => compareBytes(a.pathBytes, b.pathBytes));

  let total = 0;
  for (const item of normalized) {
    total += item.pathBytes.length + 1 + 8 + item.data.length;
  }
  const combined = new Uint8Array(total);
  const view = new DataView(combined.buffer);
  let offset = 0;
  for (const item of normalized) {
    combined.set(item.pathBytes, offset);
    offset += item.pathBytes.length;
    combined[offset++] = 0;
    const len = item.data.length;
    view.setUint32(offset, len >>> 0, true);
    view.setUint32(offset + 4, Math.floor(len / 0x100000000) >>> 0, true);
    offset += 8;
    combined.set(item.data, offset);
    offset += len;
  }
  return sha256Hex(combined);
}

// ---------------------------------------------------------------------------
// DeviceContainer
// ---------------------------------------------------------------------------

function parseJsonBytes(bytes, label) {
  let text;
  try {
    text = utf8Decode(bytes);
  } catch {
    fail('INVALID_FORMAT', `${label} is not valid UTF-8`);
  }
  try {
    return JSON.parse(text);
  } catch (err) {
    fail('INVALID_FORMAT', `${label} is not valid JSON: ${err.message}`);
  }
}

function validateDeviceManifest(manifest) {
  if (!isPlainObject(manifest)) {
    fail('INVALID_FORMAT', 'manifest.json must be a JSON object');
  }
  if (ownProp(manifest, 'format') !== 'manifold.device') {
    fail('INVALID_FORMAT', `Unexpected manifest.format: ${ownProp(manifest, 'format')}`);
  }
  if (ownProp(manifest, 'schemaVersion') !== 1) {
    fail(
      'INVALID_FORMAT',
      `Unsupported manifest.schemaVersion: ${ownProp(manifest, 'schemaVersion')}`,
    );
  }
  const deviceId = ownProp(manifest, 'deviceId');
  if (typeof deviceId !== 'string' || deviceId.trim().length === 0) {
    fail('INVALID_FORMAT', 'manifest.json requires a non-empty string deviceId');
  }
  const kind = ownProp(manifest, 'kind');
  if (kind !== 'instrument' && kind !== 'effect' && kind !== 'utility') {
    fail('INVALID_FORMAT', `Invalid manifest.kind: ${kind}`);
  }
  const graphSha256 = ownProp(manifest, 'graphSha256');
  if (typeof graphSha256 !== 'string' || !SHA256_HEX_RE.test(graphSha256)) {
    fail('INVALID_FORMAT', 'manifest.graphSha256 must be 64 lowercase hex characters');
  }

  readOptionalString(manifest, 'deviceVersion', 'manifest');
  readOptionalString(manifest, 'name', 'manifest');
  readOptionalString(manifest, 'vendor', 'manifest');

  const rawIo = ownProp(manifest, 'io');
  let io = { audioInputs: 0, audioOutputs: 0, midiInputs: 0, midiOutputs: 0 };
  if (rawIo !== undefined && rawIo !== null) {
    if (!isPlainObject(rawIo)) {
      fail('INVALID_FORMAT', 'manifest.io must be an object');
    }
    io = {
      audioInputs: readOptionalU32(rawIo, 'audioInputs', 'manifest.io'),
      audioOutputs: readOptionalU32(rawIo, 'audioOutputs', 'manifest.io'),
      midiInputs: readOptionalU32(rawIo, 'midiInputs', 'manifest.io'),
      midiOutputs: readOptionalU32(rawIo, 'midiOutputs', 'manifest.io'),
    };
  }
  if (kind === 'effect' && (io.audioInputs < 1 || io.audioOutputs < 1)) {
    fail(
      'INVALID_FORMAT',
      'effect manifest.io must declare audioInputs >= 1 and audioOutputs >= 1',
    );
  }
  if (kind === 'instrument' && io.audioOutputs < 1) {
    fail('INVALID_FORMAT', 'instrument manifest.io must declare audioOutputs >= 1');
  }

  const rawPacks = ownProp(manifest, 'requiredPacks');
  if (rawPacks !== undefined && rawPacks !== null) {
    if (!Array.isArray(rawPacks)) {
      fail('INVALID_FORMAT', 'manifest.requiredPacks must be an array');
    }
    for (let i = 0; i < rawPacks.length; i++) {
      const pack = rawPacks[i];
      if (!isPlainObject(pack)) {
        fail('INVALID_FORMAT', `manifest.requiredPacks[${i}] must be an object`);
      }
      const id = ownProp(pack, 'id');
      if (typeof id !== 'string' || id.trim().length === 0) {
        fail('INVALID_FORMAT', `manifest.requiredPacks[${i}].id must be a non-empty string`);
      }
      readOptionalU32(pack, 'minAbi', `manifest.requiredPacks[${i}]`);
    }
  }

  const rawSource = ownProp(manifest, 'source');
  if (rawSource !== undefined && rawSource !== null) {
    if (!isPlainObject(rawSource)) {
      fail('INVALID_FORMAT', 'manifest.source must be an object');
    }
    readOptionalString(rawSource, 'entry', 'manifest.source');
    readOptionalString(rawSource, 'sourceSha256', 'manifest.source');
    readOptionalString(rawSource, 'graphDerivedFromSourceSha256', 'manifest.source');
  }

  const rawExtensions = ownProp(manifest, 'extensions');
  if (rawExtensions !== undefined && rawExtensions !== null && !isPlainObject(rawExtensions)) {
    fail('INVALID_FORMAT', 'manifest.extensions must be an object');
  }
}

/**
 * Immutable Manifold Device Container (`manifest.json` + `graph.json` +
 * optional `source/` and content-addressed `assets/`).
 */
export class DeviceContainer {
  constructor(init) {
    this.manifest = init.manifest;
    this.manifestBytes = init.manifestBytes;
    this.graph = init.graph;
    this.graphBytes = init.graphBytes;
    this.sourceInSync = init.sourceInSync;
    this.sourceSha256 = init.sourceSha256;
    this.entries = init.entries;
    this.assets = init.assets;
  }

  static async fromZipBytes(input, options = {}) {
    const { expectedKind } = options || {};
    const entries = decodeStoreZip(input);
    const entryMap = new Map();
    for (const entry of entries) {
      entryMap.set(entry.name, entry.data);
    }

    const manifestBytes = entryMap.get('manifest.json');
    const graphBytes = entryMap.get('graph.json');
    if (!manifestBytes || !graphBytes) {
      fail('INVALID_FORMAT', 'Device container requires manifest.json and graph.json');
    }
    if (manifestBytes.length > MAX_MANIFEST_BYTES) {
      fail('LIMIT_EXCEEDED', `manifest.json exceeds ${MAX_MANIFEST_BYTES} bytes`);
    }
    if (graphBytes.length > MAX_GRAPH_BYTES) {
      fail('LIMIT_EXCEEDED', `graph.json exceeds ${MAX_GRAPH_BYTES} bytes`);
    }

    const manifest = cloneJsonValue(parseJsonBytes(manifestBytes, 'manifest.json'), 'manifest');
    validateDeviceManifest(manifest);
    if (expectedKind !== undefined && expectedKind !== null && manifest.kind !== expectedKind) {
      fail(
        'KIND_MISMATCH',
        `Device "${manifest.deviceId}" has kind "${manifest.kind}", expected "${expectedKind}"`,
      );
    }

    const graph = parseJsonBytes(graphBytes, 'graph.json');
    const actualGraphSha = await sha256Hex(graphBytes);
    if (manifest.graphSha256 !== actualGraphSha) {
      fail(
        'DIGEST_MISMATCH',
        `graph.json SHA-256 mismatch: declared ${manifest.graphSha256}, actual ${actualGraphSha}`,
      );
    }

    const assets = new Map();
    for (const [name, data] of entryMap) {
      if (!name.startsWith('assets/')) continue;
      const match = ASSET_ENTRY_RE.exec(name);
      if (!match) {
        fail('INVALID_ENTRY_PATH', `Asset entry has non-canonical path: ${name}`);
      }
      if (data.length > MAX_ASSET_BYTES) {
        fail('LIMIT_EXCEEDED', `Asset "${name}" exceeds ${MAX_ASSET_BYTES} bytes`);
      }
      const digest = match[1];
      const actualDigest = await sha256Hex(data);
      if (actualDigest !== digest) {
        fail('DIGEST_MISMATCH', `Embedded asset "${name}" digest mismatch: actual ${actualDigest}`);
      }
      decodeMfr1(data);
      assets.set(digest, data);
    }

    const sourceEntries = [];
    for (const [name, data] of entryMap) {
      if (name.startsWith('source/')) {
        sourceEntries.push({ path: name, data });
      }
    }
    const sourceSha256 = await computeSourceSha256(sourceEntries);
    const source = isPlainObject(ownProp(manifest, 'source')) ? ownProp(manifest, 'source') : null;
    const sourceInSync = source
      ? ownProp(source, 'sourceSha256') === sourceSha256 &&
        ownProp(source, 'graphDerivedFromSourceSha256') === sourceSha256
      : sourceEntries.length === 0;

    return new DeviceContainer({
      manifest,
      manifestBytes,
      graph,
      graphBytes,
      sourceInSync,
      sourceSha256,
      entries: entryMap,
      assets,
    });
  }

  embeddedAsset(digest) {
    return this.assets.get(digest);
  }

  async toZipBytes() {
    const entries = [];
    for (const [name, data] of this.entries) {
      entries.push({ name, data });
    }
    return encodeStoreZip(entries);
  }
}

// ---------------------------------------------------------------------------
// Asset resolvers & StateSnapshot
// ---------------------------------------------------------------------------

/** Missing-asset open policy. */
export const OpenPolicy = Object.freeze({
  Strict: 'strict',
  Recoverable: 'recoverable',
});

/**
 * In-memory content-addressed asset resolver keyed by lowercase SHA-256 digest.
 */
export class MemoryAssetResolver {
  constructor() {
    this._assets = new Map();
  }

  get size() {
    return this._assets.size;
  }

  has(digest) {
    return this._assets.has(digest);
  }

  get(digest) {
    return this._assets.get(digest);
  }

  set(digest, bytes) {
    this._assets.set(digest, copyBytes(toUint8Array(bytes)));
  }

  clear() {
    this._assets.clear();
  }

  digests() {
    return [...this._assets.keys()];
  }

  async insertMfr1Bytes(input) {
    const bytes = toUint8Array(input, 'MFR1 bytes');
    decodeMfr1(bytes);
    const digest = await sha256Hex(bytes);
    this._assets.set(digest, copyBytes(bytes));
    return digest;
  }

  async resolve(digest) {
    return this.get(digest);
  }
}

function extractResolverBytes(value) {
  if (value === undefined || value === null) return undefined;
  if (value instanceof Uint8Array) return value;
  if (value instanceof ArrayBuffer) return new Uint8Array(value);
  if (ArrayBuffer.isView(value)) {
    return new Uint8Array(value.buffer, value.byteOffset, value.byteLength);
  }
  if (isPlainObject(value) && ownProp(value, 'bytes') !== undefined) {
    return extractResolverBytes(ownProp(value, 'bytes'));
  }
  return undefined;
}

async function fetchFromResolver(resolver, digest) {
  if (!resolver) return undefined;
  if (typeof resolver.get === 'function') {
    const value = extractResolverBytes(await resolver.get(digest));
    if (value) return value;
  }
  if (typeof resolver.resolve === 'function') {
    const value = extractResolverBytes(await resolver.resolve(digest));
    if (value) return value;
  }
  if (typeof resolver.fetch === 'function') {
    const value = extractResolverBytes(await resolver.fetch(digest));
    if (value) return value;
  }
  return undefined;
}

function cloneJsonValue(value, path = '$') {
  if (value === null || typeof value === 'boolean' || typeof value === 'string') {
    return value;
  }
  if (typeof value === 'number') {
    if (!Number.isFinite(value)) {
      fail('NON_FINITE_DATA', `Non-finite number at ${path}`);
    }
    return Object.is(value, -0) ? 0 : value;
  }
  if (Array.isArray(value)) {
    const out = new Array(value.length);
    for (let i = 0; i < value.length; i++) {
      out[i] = cloneJsonValue(value[i], `${path}[${i}]`);
    }
    return out;
  }
  if (isPlainObject(value)) {
    const out = {};
    for (const key of Object.keys(value)) {
      const child = value[key];
      if (child === undefined) continue;
      defineProp(out, key, cloneJsonValue(child, `${path}.${key}`));
    }
    return out;
  }
  fail('INVALID_FORMAT', `Unsupported JSON value at ${path}`);
}

function validateAssetRef(ref, path) {
  if (!isPlainObject(ref)) {
    fail('INVALID_FORMAT', `${path} must be an asset reference object`);
  }
  if (ownProp(ref, 'scheme') !== 'sha256') {
    fail('INVALID_FORMAT', `${path}.scheme must be "sha256"`);
  }
  const digest = ownProp(ref, 'digest');
  if (typeof digest !== 'string' || !SHA256_HEX_RE.test(digest)) {
    fail('INVALID_FORMAT', `${path}.digest must be 64 lowercase hex characters`);
  }
  readU32(ownProp(ref, 'kind'), `${path}.kind`);
  readU64Safe(ownProp(ref, 'byteLength'), `${path}.byteLength`);
  const hint = ownProp(ref, 'hint');
  if (hint !== undefined && hint !== null && typeof hint !== 'string') {
    fail('INVALID_FORMAT', `${path}.hint must be a string`);
  }
  const cloned = cloneJsonValue(ref, path);
  if (ownProp(cloned, 'hint') === null) {
    delete cloned.hint;
  }
  return cloned;
}

function validateResourceTarget(target, path) {
  if (!isPlainObject(target)) {
    fail('INVALID_FORMAT', `${path} must be a target object`);
  }
  readU32(ownProp(target, 'slot'), `${path}.slot`);

  let selectorCount = 0;
  if (hasOwn(target, 'nodeKey')) {
    const nodeKey = target.nodeKey;
    if (typeof nodeKey !== 'string' || nodeKey.trim().length === 0) {
      fail('INVALID_FORMAT', `${path}.nodeKey must be a non-empty string`);
    }
    selectorCount++;
  }
  if (hasOwn(target, 'nodeId')) {
    readU32(target.nodeId, `${path}.nodeId`);
    selectorCount++;
  }
  if (hasOwn(target, 'scope')) {
    if (target.scope !== 'graph') {
      fail('INVALID_FORMAT', `${path}.scope must be "graph"`);
    }
    selectorCount++;
  }
  if (hasOwn(target, 'controlGroup')) {
    const group = target.controlGroup;
    if (typeof group !== 'string' || group.trim().length === 0) {
      fail('INVALID_FORMAT', `${path}.controlGroup must be a non-empty string`);
    }
    selectorCount++;
  }
  if (selectorCount === 0) {
    fail('INVALID_FORMAT', `${path} does not identify a canonical resource target`);
  }
  if (selectorCount > 1) {
    fail('INVALID_FORMAT', `${path} has multiple target selectors`);
  }
  return cloneJsonValue(target, path);
}

function validateResourceBinding(binding, path) {
  if (!isPlainObject(binding)) {
    fail('INVALID_FORMAT', `${path} must be a resource binding object`);
  }
  const out = cloneJsonValue(binding, path);
  defineProp(out, 'target', validateResourceTarget(ownProp(binding, 'target'), `${path}.target`));
  defineProp(out, 'asset', validateAssetRef(ownProp(binding, 'asset'), `${path}.asset`));
  return out;
}

function validateModRoute(route, path) {
  if (!isPlainObject(route)) {
    fail('INVALID_FORMAT', `${path} must be a modRoute object`);
  }
  for (const field of ['id', 'source', 'target']) {
    if (typeof ownProp(route, field) !== 'string') {
      fail('INVALID_FORMAT', `${path}.${field} must be a string`);
    }
  }
  const amount = ownProp(route, 'amount');
  if (typeof amount !== 'number') {
    fail('INVALID_FORMAT', `${path}.amount must be a number`);
  }
  if (!Number.isFinite(amount)) {
    fail('NON_FINITE_DATA', `${path}.amount must be finite`);
  }
  const bipolar = ownProp(route, 'bipolar');
  if (bipolar !== undefined && bipolar !== null && typeof bipolar !== 'boolean') {
    fail('INVALID_FORMAT', `${path}.bipolar must be a boolean`);
  }
  const cloned = cloneJsonValue(route, path);
  defineProp(cloned, 'amount', Object.is(amount, -0) ? 0 : amount);
  defineProp(cloned, 'bipolar', bipolar === undefined || bipolar === null ? false : bipolar);
  return cloned;
}

async function validateCandidateBytes(candidate, ref) {
  if (candidate.length !== ref.byteLength) return false;
  if ((await sha256Hex(candidate)) !== ref.digest) return false;
  try {
    const frame = decodeMfr1(candidate);
    return frame.kind === ref.kind;
  } catch {
    return false;
  }
}

const KNOWN_STATE_KEYS = new Set([
  'format',
  'schemaVersion',
  'deviceId',
  'deviceVersion',
  'name',
  'parameters',
  'switches',
  'modRoutes',
  'resources',
  'retainedAssets',
  'inlineAssets',
  'extensions',
]);

/**
 * Mutable runtime state snapshot bound optionally to a deviceId.
 */
export class StateSnapshot {
  constructor(init) {
    this.format = 'manifold.state';
    this.schemaVersion = 1;
    this.deviceId = init.deviceId;
    this.deviceVersion = init.deviceVersion;
    this.name = init.name;
    this.parameters = init.parameters;
    this.switches = init.switches;
    this.modRoutes = init.modRoutes;
    this.resources = init.resources;
    this.retainedAssets = init.retainedAssets;
    this.extensions = init.extensions;
    this.warnings = init.warnings;
    this._unknownFields = init.unknownFields;
    this._inlineAssetsRaw = init.inlineAssetsRaw;
    this._inlineResolver = init.inlineResolver;
  }

  static async fromJson(jsonOrObj, options = {}) {
    const { strictUnknownKeys = false } = options || {};
    let obj;
    if (typeof jsonOrObj === 'string') {
      try {
        obj = JSON.parse(jsonOrObj);
      } catch (err) {
        fail('INVALID_FORMAT', `State snapshot is not valid JSON: ${err.message}`);
      }
    } else if (isPlainObject(jsonOrObj)) {
      obj = jsonOrObj;
    } else {
      fail('INVALID_FORMAT', 'State snapshot must be a JSON string or object');
    }

    if (!isPlainObject(obj)) {
      fail('INVALID_FORMAT', 'State snapshot root must be a JSON object');
    }
    obj = cloneJsonValue(obj);
    if (ownProp(obj, 'format') !== 'manifold.state') {
      fail('INVALID_FORMAT', `Unexpected state format: ${ownProp(obj, 'format')}`);
    }
    if (ownProp(obj, 'schemaVersion') !== 1) {
      fail('INVALID_FORMAT', `Unsupported state schemaVersion: ${ownProp(obj, 'schemaVersion')}`);
    }
    const deviceId = ownProp(obj, 'deviceId');
    if (typeof deviceId !== 'string' || deviceId.trim().length === 0) {
      fail('INVALID_FORMAT', 'State snapshot requires a non-empty deviceId');
    }
    const deviceVersion = readOptionalString(obj, 'deviceVersion', 'state');
    const name = readOptionalString(obj, 'name', 'state');

    const rawParameters = ownProp(obj, 'parameters');
    const parameters = rawParameters === undefined || rawParameters === null ? {} : rawParameters;
    if (!isPlainObject(parameters)) {
      fail('INVALID_FORMAT', 'State snapshot parameters must be an object');
    }
    for (const key of Object.keys(parameters)) {
      const value = parameters[key];
      if (typeof value !== 'number') {
        fail('INVALID_FORMAT', `state.parameters.${key} must be a number`);
      }
      if (!Number.isFinite(value)) {
        fail('NON_FINITE_DATA', `state.parameters.${key} must be a finite number`);
      }
    }

    const rawSwitches = ownProp(obj, 'switches');
    const switches = rawSwitches === undefined || rawSwitches === null ? {} : rawSwitches;
    if (!isPlainObject(switches)) {
      fail('INVALID_FORMAT', 'State snapshot switches must be an object');
    }

    const rawModRoutes = ownProp(obj, 'modRoutes');
    const modRoutesList = rawModRoutes === undefined || rawModRoutes === null ? [] : rawModRoutes;
    if (!Array.isArray(modRoutesList)) {
      fail('INVALID_FORMAT', 'State snapshot modRoutes must be an array');
    }
    const modRoutes = modRoutesList.map((route, index) =>
      validateModRoute(route, `modRoutes[${index}]`),
    );

    const rawResources = ownProp(obj, 'resources');
    const resourcesList = rawResources === undefined || rawResources === null ? [] : rawResources;
    if (!Array.isArray(resourcesList)) {
      fail('INVALID_FORMAT', 'State snapshot resources must be an array');
    }
    const resources = resourcesList.map((binding, index) =>
      validateResourceBinding(binding, `resources[${index}]`),
    );

    const rawRetained = ownProp(obj, 'retainedAssets');
    const retainedList = rawRetained === undefined || rawRetained === null ? [] : rawRetained;
    if (!Array.isArray(retainedList)) {
      fail('INVALID_FORMAT', 'State snapshot retainedAssets must be an array');
    }
    const retainedAssets = retainedList.map((ref, index) =>
      validateAssetRef(ref, `retainedAssets[${index}]`),
    );

    const rawExtensions = ownProp(obj, 'extensions');
    const extensions = rawExtensions === undefined || rawExtensions === null ? {} : rawExtensions;
    if (!isPlainObject(extensions)) {
      fail('INVALID_FORMAT', 'State snapshot extensions must be an object');
    }

    const inlineResolver = new MemoryAssetResolver();
    let inlineAssetsRaw;
    const rawInline = ownProp(obj, 'inlineAssets');
    if (rawInline !== undefined && rawInline !== null) {
      if (!isPlainObject(rawInline)) {
        fail('INVALID_FORMAT', 'State snapshot inlineAssets must be an object');
      }
      const inlineKeys = Object.keys(rawInline);
      if (inlineKeys.length > 0) {
        inlineAssetsRaw = {};
      }
      for (const digest of inlineKeys) {
        if (!SHA256_HEX_RE.test(digest)) {
          fail('INVALID_FORMAT', `inlineAssets key must be 64 lowercase hex characters: ${digest}`);
        }
        const entry = rawInline[digest];
        if (
          !isPlainObject(entry) ||
          ownProp(entry, 'format') !== 'mfr1-base64' ||
          typeof ownProp(entry, 'bytes') !== 'string'
        ) {
          fail(
            'INVALID_FORMAT',
            `inlineAssets["${digest}"] must be { format: "mfr1-base64", bytes }`,
          );
        }
        const bytes = decodeBase64(ownProp(entry, 'bytes'));
        const actual = await sha256Hex(bytes);
        if (actual !== digest) {
          fail('DIGEST_MISMATCH', `inlineAssets["${digest}"] digest mismatch: actual ${actual}`);
        }
        decodeMfr1(bytes);
        inlineResolver.set(digest, bytes);
        defineProp(inlineAssetsRaw, digest, {
          format: 'mfr1-base64',
          bytes: encodeBase64(bytes),
        });
      }
    }

    const unknownFields = {};
    const unknownPaths = [];
    for (const key of Object.keys(obj)) {
      if (!KNOWN_STATE_KEYS.has(key)) {
        defineProp(unknownFields, key, cloneJsonValue(obj[key], `$.${key}`));
        unknownPaths.push(`$.${key}`);
      }
    }
    const warnings = [];
    if (unknownPaths.length > 0) {
      unknownPaths.sort(compareUtf8Strings);
      if (strictUnknownKeys) {
        fail('INVALID_FORMAT', `Unknown top-level state key(s): ${unknownPaths.join(', ')}`);
      }
      for (const path of unknownPaths) {
        warnings.push(`unknown top-level key ${path}`);
      }
    }

    return new StateSnapshot({
      deviceId,
      deviceVersion,
      name,
      parameters: cloneJsonValue(parameters),
      switches: cloneJsonValue(switches),
      modRoutes,
      resources,
      retainedAssets,
      extensions: cloneJsonValue(extensions),
      warnings,
      unknownFields,
      inlineAssetsRaw,
      inlineResolver,
    });
  }

  static async fromZipBytes(input) {
    const entries = decodeStoreZip(input);
    const entryMap = new Map();
    for (const entry of entries) {
      entryMap.set(entry.name, entry.data);
    }
    const stateBytes = entryMap.get('state.json');
    if (!stateBytes) {
      fail('INVALID_FORMAT', 'State archive requires state.json');
    }
    let stateText;
    try {
      stateText = utf8Decode(stateBytes);
    } catch {
      fail('INVALID_FORMAT', 'state.json is not valid UTF-8');
    }
    const state = await StateSnapshot.fromJson(stateText);
    const assets = new MemoryAssetResolver();
    for (const [name, data] of entryMap) {
      if (!name.startsWith('assets/')) continue;
      const match = ASSET_ENTRY_RE.exec(name);
      if (!match) {
        fail('INVALID_ENTRY_PATH', `Asset entry has non-canonical path: ${name}`);
      }
      if (data.length > MAX_ASSET_BYTES) {
        fail('LIMIT_EXCEEDED', `Asset "${name}" exceeds ${MAX_ASSET_BYTES} bytes`);
      }
      const digest = match[1];
      const actualDigest = await sha256Hex(data);
      if (actualDigest !== digest) {
        fail('DIGEST_MISMATCH', `Embedded asset "${name}" digest mismatch: actual ${actualDigest}`);
      }
      decodeMfr1(data);
      assets.set(digest, data);
    }
    return { state, assets };
  }

  validateForDevice(expectedDeviceId, options = {}) {
    const { strict = true } = options || {};
    if (strict && expectedDeviceId !== undefined && expectedDeviceId !== null) {
      if (this.deviceId !== expectedDeviceId) {
        fail(
          'DEVICE_ID_MISMATCH',
          `State snapshot targets device "${this.deviceId}", expected "${expectedDeviceId}"`,
        );
      }
    }
    return true;
  }

  toJson() {
    return this._serializeJson(true);
  }

  _serializeJson(includeInlineAssets) {
    const out = {};
    defineProp(out, 'format', this.format);
    defineProp(out, 'schemaVersion', this.schemaVersion);
    defineProp(out, 'deviceId', this.deviceId);
    if (this.deviceVersion !== undefined) defineProp(out, 'deviceVersion', this.deviceVersion);
    if (this.name !== undefined) defineProp(out, 'name', this.name);
    defineProp(out, 'parameters', this.parameters);
    defineProp(out, 'switches', this.switches);
    defineProp(out, 'modRoutes', this.modRoutes);
    defineProp(out, 'resources', this.resources);
    defineProp(out, 'retainedAssets', this.retainedAssets);
    if (
      includeInlineAssets &&
      this._inlineAssetsRaw !== undefined &&
      Object.keys(this._inlineAssetsRaw).length > 0
    ) {
      defineProp(out, 'inlineAssets', this._inlineAssetsRaw);
    }
    defineProp(out, 'extensions', this.extensions);
    if (this._unknownFields) {
      for (const key of Object.keys(this._unknownFields)) {
        if (!hasOwn(out, key)) {
          defineProp(out, key, this._unknownFields[key]);
        }
      }
    }
    return stringifyCanonicalJson(out);
  }

  /**
   * Bundle as a canonical Store-only `.mfstate` ZIP (`state.json` + every
   * deduplicated asset in the liveness root `resources ∪ retainedAssets`).
   */
  async toZipBytes(options = {}) {
    const { resolvers = [] } = options || {};
    const resolution = await this.resolveAssets({
      policy: OpenPolicy.Strict,
      resolvers,
    });
    const entryMap = new Map();
    for (const item of resolution.resolved) {
      const path = `assets/sha256-${item.digest}.mfr1`;
      if (!entryMap.has(path)) {
        entryMap.set(path, item.bytes);
      }
    }
    entryMap.set('state.json', utf8Encode(this._serializeJson(false)));
    const entries = [];
    for (const [name, data] of entryMap) {
      entries.push({ name, data });
    }
    return encodeStoreZip(entries);
  }

  async resolveAssets(options = {}) {
    const { policy = OpenPolicy.Strict, resolvers = [] } = options || {};
    const resolverList = Array.isArray(resolvers) ? [...resolvers] : [resolvers];
    if (this._inlineResolver && this._inlineResolver.size > 0) {
      resolverList.push(this._inlineResolver);
    }

    const entries = [];
    for (const binding of this.resources) {
      entries.push({ target: binding.target, asset: binding.asset });
    }
    for (const asset of this.retainedAssets) {
      entries.push({ target: null, asset });
    }

    const resolved = [];
    const missing = [];
    const verified = new Map();

    for (const item of entries) {
      const ref = item.asset;
      if (!isPlainObject(ref) || typeof ownProp(ref, 'digest') !== 'string') {
        fail('INVALID_FORMAT', 'Resource asset reference is missing a digest');
      }
      const digest = ref.digest;
      const cacheKey = `${digest}:${ref.kind}:${ref.byteLength}`;
      let bytes = verified.get(cacheKey);
      if (!bytes) {
        for (const resolver of resolverList) {
          const candidate = await fetchFromResolver(resolver, digest);
          if (candidate && (await validateCandidateBytes(candidate, ref))) {
            bytes = candidate;
            verified.set(cacheKey, bytes);
            break;
          }
        }
      }
      if (!bytes) {
        missing.push({ target: item.target, digest, hint: ref.hint });
        continue;
      }
      resolved.push({
        target: item.target,
        digest,
        kind: ref.kind,
        byteLength: ref.byteLength,
        hint: ref.hint,
        asset: ref,
        bytes,
      });
    }

    if (policy === OpenPolicy.Strict && missing.length > 0) {
      const summary = missing
        .map((entry) => `${entry.digest}${entry.hint ? ` (${entry.hint})` : ''}`)
        .join(', ');
      fail('MISSING_ASSET', `Missing ${missing.length} required asset(s): ${summary}`, {
        missing,
      });
    }

    return { resolved, missing };
  }
}

/**
 * Authoritative asset liveness root: `resources[].asset.digest ∪ retainedAssets[].digest`.
 */
export function collectLivenessDigests(state) {
  const digests = new Set();
  if (!state || typeof state !== 'object') return digests;
  const resources = Array.isArray(state.resources) ? state.resources : [];
  for (const binding of resources) {
    const digest = binding && binding.asset && binding.asset.digest;
    if (typeof digest === 'string') digests.add(digest);
  }
  const retained = Array.isArray(state.retainedAssets) ? state.retainedAssets : [];
  for (const asset of retained) {
    const digest = asset && asset.digest;
    if (typeof digest === 'string') digests.add(digest);
  }
  return digests;
}
