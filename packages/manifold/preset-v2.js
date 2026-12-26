// @ts-self-types="./preset-v2.d.ts"

/**
 * @experimental Internal prototype ONLY — NOT a supported or production-ready
 * preset format and NOT for downstream adoption. The wire schema, hashing,
 * resource addressing, and apply semantics are actively under redesign and will
 * change incompatibly once Manifold's canonical preset architecture is signed off.
 *
 * Temporary deduplicated resource pool and PresetV2 prototype used by
 * in-progress plugin experiments.
 */

export const PRESET_SCHEMA_VERSION = 2;

const FNV_OFFSET_BASIS_64 = 0xcbf29ce484222325n;
const FNV_PRIME_64 = 0x100000001b3n;
const FNV_MASK_64 = 0xffffffffffffffffn;

const BASE64_ALPHABET = 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/';
const BASE64_LOOKUP = new Int16Array(128).fill(-1);
for (let i = 0; i < BASE64_ALPHABET.length; i++) {
  BASE64_LOOKUP[BASE64_ALPHABET.charCodeAt(i)] = i;
}

const RESOURCE_POOL_BRAND =
  typeof Symbol === 'function' && typeof Symbol.for === 'function'
    ? Symbol.for('manifold.preset-v2.resource-pool')
    : '__manifold_preset_v2_resource_pool__';

function isPlainObject(value) {
  return Boolean(value) && typeof value === 'object' && !Array.isArray(value);
}

function encodeBytesBase64(bytes) {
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

function decodeBytesBase64(base64) {
  if (typeof base64 !== 'string') {
    throw new TypeError('Expected a base64 string');
  }
  const clean = base64.replace(/\s+/g, '');
  if (clean.length === 0) return new Uint8Array(0);
  if (clean.length % 4 !== 0) {
    throw new RangeError('Invalid base64 length');
  }
  let padding = 0;
  if (clean.endsWith('==')) padding = 2;
  else if (clean.endsWith('=')) padding = 1;
  const outLen = (clean.length / 4) * 3 - padding;
  const out = new Uint8Array(outLen);
  let outIdx = 0;
  for (let i = 0; i < clean.length; i += 4) {
    const c0 = clean.charCodeAt(i);
    const c1 = clean.charCodeAt(i + 1);
    const c2 = clean.charCodeAt(i + 2);
    const c3 = clean.charCodeAt(i + 3);
    const v0 = c0 < 128 ? BASE64_LOOKUP[c0] : -1;
    const v1 = c1 < 128 ? BASE64_LOOKUP[c1] : -1;
    const v2 = c2 === 61 ? 0 : c2 < 128 ? BASE64_LOOKUP[c2] : -1;
    const v3 = c3 === 61 ? 0 : c3 < 128 ? BASE64_LOOKUP[c3] : -1;
    if (v0 < 0 || v1 < 0 || v2 < 0 || v3 < 0) {
      throw new RangeError('Invalid base64 character');
    }
    const triplet = (v0 << 18) | (v1 << 12) | (v2 << 6) | v3;
    if (outIdx < outLen) out[outIdx++] = (triplet >>> 16) & 0xff;
    if (outIdx < outLen) out[outIdx++] = (triplet >>> 8) & 0xff;
    if (outIdx < outLen) out[outIdx++] = triplet & 0xff;
  }
  return out;
}

/** Encode a Float32 array/iterable as little-endian IEEE-754 float32 base64. */
export function encodeFloat32Base64(data) {
  const f32 = toFloat32Array(data, 'data');
  if (f32.length === 0) return '';
  const bytes = new Uint8Array(f32.length * 4);
  const view = new DataView(bytes.buffer);
  for (let i = 0; i < f32.length; i++) {
    const v = f32[i];
    view.setFloat32(i * 4, v === 0 ? 0 : v, true);
  }
  return encodeBytesBase64(bytes);
}

/** Decode little-endian IEEE-754 float32 base64 into a Float32Array. */
export function decodeFloat32Base64(base64) {
  const bytes = decodeBytesBase64(base64);
  if (bytes.byteLength % 4 !== 0) {
    throw new RangeError(
      `Float32 base64 payload byte length (${bytes.byteLength}) is not a multiple of 4`,
    );
  }
  const count = bytes.byteLength / 4;
  const out = new Float32Array(count);
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  for (let i = 0; i < count; i++) {
    out[i] = view.getFloat32(i * 4, true);
  }
  return out;
}

function toFloat32Array(input, label) {
  if (input === undefined || input === null) return new Float32Array(0);
  if (typeof input === 'string') {
    return decodeFloat32Base64(input);
  }
  if (input instanceof Float32Array) {
    const copy = new Float32Array(input.length);
    for (let i = 0; i < input.length; i++) {
      const v = input[i];
      if (!Number.isFinite(v)) {
        throw new RangeError(`Resource ${label}[${i}] must be a finite number`);
      }
      copy[i] = v === 0 ? 0 : v;
    }
    return copy;
  }
  if (Array.isArray(input) || ArrayBuffer.isView(input)) {
    const copy = new Float32Array(input.length);
    for (let i = 0; i < input.length; i++) {
      const v = Number(input[i]);
      if (!Number.isFinite(v)) {
        throw new RangeError(`Resource ${label}[${i}] must be a finite number`);
      }
      copy[i] = v === 0 ? 0 : v;
    }
    return copy;
  }
  throw new TypeError(`Resource ${label} must be a Float32Array, number[], or base64 string`);
}

/** Validate and normalize a resource payload to canonical `{ kind, slot, meta, data }`. */
export function normalizeResourceEntry(entry) {
  if (!isPlainObject(entry)) {
    throw new TypeError('Resource entry must be an object { kind, slot?, meta?, data }');
  }
  const kind = Number(entry.kind);
  if (!Number.isInteger(kind) || kind <= 0) {
    throw new RangeError(`Resource kind must be a positive integer (got ${entry.kind})`);
  }
  const slot = entry.slot === undefined ? 0 : Number(entry.slot);
  if (!Number.isInteger(slot) || slot < 0) {
    throw new RangeError(`Resource slot must be a non-negative integer (got ${entry.slot})`);
  }
  const metaSource = entry.metaBase64 ?? entry.meta ?? [];
  const dataSource = entry.dataBase64 ?? entry.data ?? [];
  const meta = toFloat32Array(metaSource, 'meta');
  const data = toFloat32Array(dataSource, 'data');
  return { kind, slot, meta, data };
}

function fnv1a64Update(hash, bytes) {
  let h = hash;
  for (let i = 0; i < bytes.length; i++) {
    h ^= BigInt(bytes[i]);
    h = (h * FNV_PRIME_64) & FNV_MASK_64;
  }
  return h;
}

/**
 * Compute a deterministic 64-bit FNV-1a lowercase hex digest over
 * `(kind: u32le, slot: u32le, metaLen: u32le, meta: f32le[], dataLen: u32le, data: f32le[])`.
 */
export function hashResource(entry) {
  const { kind, slot, meta, data } = normalizeResourceEntry(entry);
  const header = new Uint8Array(12);
  const headerView = new DataView(header.buffer);
  headerView.setUint32(0, kind >>> 0, true);
  headerView.setUint32(4, slot >>> 0, true);
  headerView.setUint32(8, meta.length >>> 0, true);

  let hash = fnv1a64Update(FNV_OFFSET_BASIS_64, header);

  const scratch = new Uint8Array(4);
  const scratchView = new DataView(scratch.buffer);
  for (let i = 0; i < meta.length; i++) {
    const v = meta[i];
    scratchView.setFloat32(0, v === 0 ? 0 : v, true);
    hash = fnv1a64Update(hash, scratch);
  }

  scratchView.setUint32(0, data.length >>> 0, true);
  hash = fnv1a64Update(hash, scratch);

  for (let i = 0; i < data.length; i++) {
    const v = data[i];
    scratchView.setFloat32(0, v === 0 ? 0 : v, true);
    hash = fnv1a64Update(hash, scratch);
  }

  return hash.toString(16).padStart(16, '0');
}

/** Split `"processorKey:slot"` into `{ processorKey, slot }`. */
export function parseResourceTargetKey(targetKey, fallbackSlot = 0) {
  if (typeof targetKey !== 'string' || !targetKey.trim()) {
    throw new TypeError('Resource target key must be a non-empty string');
  }
  const trimmed = targetKey.trim();
  const colonIdx = trimmed.lastIndexOf(':');
  if (colonIdx > 0) {
    const suffix = trimmed.slice(colonIdx + 1);
    if (/^\d+$/.test(suffix)) {
      return {
        processorKey: trimmed.slice(0, colonIdx),
        slot: Number(suffix),
      };
    }
  }
  return { processorKey: trimmed, slot: fallbackSlot };
}

/** True when `value` is a ResourcePool created by `createResourcePool()`. */
export function isResourcePool(value) {
  return Boolean(value && typeof value === 'object' && value[RESOURCE_POOL_BRAND] === true);
}

function freezeResourceRecord(digest, record) {
  return Object.freeze({
    digest,
    kind: record.kind,
    slot: record.slot,
    meta: new Float32Array(record.meta),
    data: new Float32Array(record.data),
  });
}

/**
 * Create a content-addressed, deduplicated resource pool keyed by deterministic
 * 64-bit FNV-1a digest. Identical wavetables, MSEG tables, PCM samples, and IRs
 * referenced across many presets are stored once.
 */
export function createResourcePool(initial) {
  const store = new Map();

  function add(entry) {
    const normalized = normalizeResourceEntry(entry);
    const digest = hashResource(normalized);
    if (!store.has(digest)) {
      store.set(digest, normalized);
    }
    return digest;
  }

  function merge(other) {
    if (!other) return pool;
    if (isResourcePool(other)) {
      for (const [, entry] of other.entries()) {
        add(entry);
      }
      return pool;
    }
    if (other instanceof Map) {
      for (const [, entry] of other.entries()) {
        add(entry);
      }
      return pool;
    }
    if (Array.isArray(other)) {
      for (const entry of other) {
        add(entry);
      }
      return pool;
    }
    if (isPlainObject(other)) {
      for (const [key, entry] of Object.entries(other)) {
        const normalized = normalizeResourceEntry(entry);
        const computed = hashResource(normalized);
        // Preserve content-addressed key; if a caller supplied an explicit alias
        // key matching an existing digest or custom key, store under computed digest
        // (and under the supplied key only if it differs and is a valid digest).
        if (!store.has(computed)) {
          store.set(computed, normalized);
        }
        if (key !== computed && typeof key === 'string' && key && !store.has(key)) {
          store.set(key, normalized);
        }
      }
      return pool;
    }
    throw new TypeError('ResourcePool initial/merge source must be a pool, Map, array, or object');
  }

  const pool = Object.freeze({
    [RESOURCE_POOL_BRAND]: true,
    get size() {
      return store.size;
    },
    add,
    get(digest) {
      const record = store.get(digest);
      return record ? freezeResourceRecord(digest, record) : undefined;
    },
    has(digest) {
      return store.has(digest);
    },
    delete(digest) {
      return store.delete(digest);
    },
    clear() {
      store.clear();
    },
    digests() {
      return [...store.keys()];
    },
    entries() {
      return [...store.entries()].map(([digest, record]) => [
        digest,
        freezeResourceRecord(digest, record),
      ]);
    },
    merge,
    toJSON({ encoding = 'base64' } = {}) {
      const out = {};
      const keys = [...store.keys()].sort();
      for (const digest of keys) {
        const record = store.get(digest);
        if (encoding === 'array') {
          out[digest] = {
            kind: record.kind,
            slot: record.slot,
            meta: Array.from(record.meta),
            data: Array.from(record.data),
          };
        } else {
          out[digest] = {
            kind: record.kind,
            slot: record.slot,
            meta: Array.from(record.meta),
            data: encodeFloat32Base64(record.data),
            encoding: 'f32le-base64',
          };
        }
      }
      return out;
    },
    [Symbol.iterator]() {
      return this.entries()[Symbol.iterator]();
    },
  });

  if (initial !== undefined && initial !== null) {
    merge(initial);
  }

  return pool;
}

function normalizeTags(tags) {
  if (tags === undefined || tags === null) return undefined;
  if (!Array.isArray(tags)) {
    throw new TypeError('PresetV2 tags must be an array of strings');
  }
  const seen = new Set();
  const out = [];
  for (const tag of tags) {
    if (typeof tag !== 'string' || !tag.trim()) {
      throw new TypeError('Each PresetV2 tag must be a non-empty string');
    }
    const clean = tag.trim();
    if (!seen.has(clean)) {
      seen.add(clean);
      out.push(clean);
    }
  }
  return Object.freeze(out);
}

function normalizeValuesMap(values, label) {
  if (!isPlainObject(values)) {
    throw new TypeError(`${label} must be a plain object`);
  }
  const out = {};
  for (const [key, raw] of Object.entries(values)) {
    if (typeof raw !== 'number' || !Number.isFinite(raw)) {
      throw new RangeError(`${label}.${key} must be a finite number (got ${raw})`);
    }
    out[key] = raw;
  }
  return Object.freeze(out);
}

function normalizeSwitchesMap(switches) {
  if (switches === undefined || switches === null) return undefined;
  if (!isPlainObject(switches)) {
    throw new TypeError('PresetV2 switches must be a plain object');
  }
  const out = {};
  for (const [key, raw] of Object.entries(switches)) {
    if (typeof raw === 'boolean') {
      out[key] = raw ? 1 : 0;
    } else if (typeof raw === 'number' && Number.isFinite(raw)) {
      out[key] = raw;
    } else if (typeof raw === 'string' && raw.trim()) {
      out[key] = raw;
    } else {
      throw new RangeError(`PresetV2 switches.${key} must be a finite number, boolean, or string`);
    }
  }
  return Object.freeze(out);
}

function cloneModRoutes(modRoutes) {
  if (modRoutes === undefined || modRoutes === null) return undefined;
  if (!Array.isArray(modRoutes)) {
    throw new TypeError('PresetV2 modRoutes must be an array');
  }
  return Object.freeze(
    modRoutes.map((route, idx) => {
      if (!isPlainObject(route)) {
        throw new TypeError(`PresetV2 modRoutes[${idx}] must be an object`);
      }
      return Object.freeze({ ...route });
    }),
  );
}

const MAX_PERSISTED_VORONOI_SITES = 16;

function normalizeMorphSites(sites, label = 'PresetV2 sites') {
  if (sites === undefined || sites === null) return undefined;
  if (!Array.isArray(sites)) {
    throw new TypeError(`${label} must be an array of { id, x, y, presetName }`);
  }
  if (sites.length === 0) return undefined;
  if (sites.length > MAX_PERSISTED_VORONOI_SITES) {
    throw new RangeError(`${label} supports at most ${MAX_PERSISTED_VORONOI_SITES} sites`);
  }
  const seen = new Set();
  const out = [];
  for (let i = 0; i < sites.length; i++) {
    const raw = sites[i];
    if (!isPlainObject(raw)) {
      throw new TypeError(`${label}[${i}] must be an object { id, x, y, presetName }`);
    }
    if (typeof raw.id !== 'string' || !raw.id.trim()) {
      throw new TypeError(`${label}[${i}].id must be a non-empty string`);
    }
    const id = raw.id.trim();
    if (seen.has(id)) {
      throw new RangeError(`Duplicate site id "${id}" in ${label}`);
    }
    seen.add(id);
    const x = Number(raw.x);
    const y = Number(raw.y);
    if (!Number.isFinite(x) || x < 0 || x > 1 || !Number.isFinite(y) || y < 0 || y > 1) {
      throw new RangeError(`${label}[${i}] coordinates must be finite numbers in [0, 1]`);
    }
    const rawPresetName = raw.presetName ?? raw.preset_name;
    if (typeof rawPresetName !== 'string' || !rawPresetName.trim()) {
      throw new TypeError(`${label}[${i}].presetName must be a non-empty string`);
    }
    out.push(
      Object.freeze({
        id,
        x,
        y,
        presetName: rawPresetName.trim(),
      }),
    );
  }
  return Object.freeze(out);
}

/** True when `value` is a `schemaVersion: 2` PresetV2 record. */
export function isPresetV2(value) {
  return (
    isPlainObject(value) &&
    value.schemaVersion === PRESET_SCHEMA_VERSION &&
    typeof value.name === 'string' &&
    value.name.trim().length > 0 &&
    isPlainObject(value.values)
  );
}

/**
 * Build a `schemaVersion: 2` PresetV2 record.
 * Inline resource payloads in `resources` are inserted into `pool` (when supplied)
 * and replaced with deterministic content-addressed digest refs `{ [keyOrKeySlot]: digest }`.
 * When `pool` is omitted and inline payloads are supplied, a self-contained `resourcePool`
 * is attached to the returned record so standalone `loadPreset(presetV2)` resolves cleanly.
 */
export function createPresetV2(input, pool = null) {
  if (!isPlainObject(input)) {
    throw new TypeError('createPresetV2 expects { name, values, ... }');
  }
  if (pool !== null && pool !== undefined && !isResourcePool(pool)) {
    throw new TypeError('createPresetV2 pool must be created by createResourcePool()');
  }
  if (typeof input.name !== 'string' || !input.name.trim()) {
    throw new TypeError('PresetV2 requires a non-empty name');
  }
  const name = input.name.trim();
  if (input.category !== undefined && input.category !== null) {
    if (typeof input.category !== 'string' || !input.category.trim()) {
      throw new TypeError('PresetV2 category must be a non-empty string');
    }
  }
  const category =
    typeof input.category === 'string' && input.category.trim() ? input.category.trim() : undefined;
  const tags = normalizeTags(input.tags);
  const values = normalizeValuesMap(input.values ?? {}, `Preset "${name}" values`);
  const switches = normalizeSwitchesMap(input.switches);
  const modRoutes = cloneModRoutes(input.modRoutes);
  const sites = normalizeMorphSites(input.sites ?? input.morphSites, `Preset "${name}" sites`);

  let localPool = null;
  const targetPool =
    pool ??
    (() => {
      localPool ??= createResourcePool();
      return localPool;
    });

  if (input.resourcePool !== undefined && input.resourcePool !== null) {
    const dest = typeof targetPool === 'function' ? targetPool() : targetPool;
    dest.merge(input.resourcePool);
  }

  let resources;
  if (input.resources !== undefined && input.resources !== null) {
    if (!isPlainObject(input.resources)) {
      throw new TypeError('PresetV2 resources must be a plain object');
    }
    const refs = {};
    for (const [targetKey, payloadOrDigest] of Object.entries(input.resources)) {
      const { processorKey, slot: keySlot } = parseResourceTargetKey(targetKey);
      if (!processorKey) {
        throw new TypeError(`Invalid resource target key "${targetKey}"`);
      }
      if (typeof payloadOrDigest === 'string') {
        const digest = payloadOrDigest.trim();
        if (!digest) {
          throw new TypeError(`Resource digest for "${targetKey}" must be a non-empty string`);
        }
        refs[targetKey] = digest;
      } else if (isPlainObject(payloadOrDigest)) {
        const entry =
          payloadOrDigest.slot === undefined && targetKey.includes(':')
            ? { ...payloadOrDigest, slot: keySlot }
            : payloadOrDigest;
        const dest = typeof targetPool === 'function' ? targetPool() : targetPool;
        refs[targetKey] = dest.add(entry);
      } else {
        throw new TypeError(
          `Resource "${targetKey}" must be a digest string or { kind, slot?, meta?, data }`,
        );
      }
    }
    if (Object.keys(refs).length > 0) {
      resources = Object.freeze(refs);
    }
  }

  const record = {
    schemaVersion: PRESET_SCHEMA_VERSION,
    name,
    ...(category !== undefined ? { category } : {}),
    ...(tags !== undefined ? { tags } : {}),
    values,
    ...(switches !== undefined ? { switches } : {}),
    ...(modRoutes !== undefined ? { modRoutes } : {}),
    ...(resources !== undefined ? { resources } : {}),
    ...(sites !== undefined ? { sites } : {}),
    ...(!pool && localPool && localPool.size > 0
      ? { resourcePool: Object.freeze(localPool.toJSON()) }
      : {}),
  };
  return Object.freeze(record);
}

function normalizeBankInputPresets(presetsInput) {
  if (Array.isArray(presetsInput)) {
    return presetsInput;
  }
  if (isPlainObject(presetsInput)) {
    return Object.entries(presetsInput).map(([name, entry]) => {
      if (
        isPlainObject(entry) &&
        (entry.schemaVersion === PRESET_SCHEMA_VERSION || isPlainObject(entry.values))
      ) {
        return { name, ...entry };
      }
      if (isPlainObject(entry)) {
        return { name, values: entry };
      }
      throw new TypeError(`Preset map entry "${name}" must be an object`);
    });
  }
  throw new TypeError('Expected presets as an array or { [name]: values | preset } map');
}

/**
 * Serialize a preset collection and its deduplicated resource pool to a PresetV2
 * bank JSON string `{ schemaVersion: 2, resourcePool, presets }`.
 */
export function serializePresetBank(presets, pool = null, options = {}) {
  const mergedPool = createResourcePool();
  if (pool !== null && pool !== undefined) {
    mergedPool.merge(pool);
  }
  const rawList = normalizeBankInputPresets(presets);
  const normalizedPresets = rawList.map((entry) => {
    const preset = createPresetV2(entry, mergedPool);
    // Bank-level resourcePool owns all payloads; never duplicate per-preset pools.
    const { resourcePool: _drop, ...clean } = preset;
    return clean;
  });
  const bankSites = normalizeMorphSites(options.sites ?? options.morphSites, 'Preset bank sites');
  const bank = {
    schemaVersion: PRESET_SCHEMA_VERSION,
    resourcePool: mergedPool.toJSON({ encoding: options.encoding ?? 'base64' }),
    presets: normalizedPresets,
    ...(bankSites !== undefined ? { sites: bankSites } : {}),
  };
  return options.pretty ? JSON.stringify(bank, null, 2) : JSON.stringify(bank);
}

/**
 * Parse a PresetV2 bank (JSON string or object), a legacy v1 preset array,
 * or a legacy v1 `{ [name]: values }` map into `{ schemaVersion: 2, pool, resourcePool, presets, sites? }`.
 */
export function parsePresetBank(jsonOrObject) {
  const parsed = typeof jsonOrObject === 'string' ? JSON.parse(jsonOrObject) : jsonOrObject;
  const pool = createResourcePool();

  // Case 1: PresetV2 bank `{ schemaVersion: 2, resourcePool?, presets: [...], sites? }`
  if (isPlainObject(parsed) && parsed.schemaVersion === PRESET_SCHEMA_VERSION) {
    if (parsed.resourcePool !== undefined && parsed.resourcePool !== null) {
      pool.merge(parsed.resourcePool);
    }
    const rawList = Array.isArray(parsed.presets)
      ? parsed.presets
      : isPlainObject(parsed.presets)
        ? normalizeBankInputPresets(parsed.presets)
        : isPresetV2(parsed)
          ? [parsed]
          : null;
    if (!rawList) {
      throw new TypeError('PresetV2 bank must include a presets array or map');
    }
    const presets = Object.freeze(rawList.map((entry) => createPresetV2(entry, pool)));
    const sites = !isPresetV2(parsed)
      ? normalizeMorphSites(parsed.sites ?? parsed.morphSites, 'Preset bank sites')
      : undefined;
    return Object.freeze({
      schemaVersion: PRESET_SCHEMA_VERSION,
      pool,
      resourcePool: Object.freeze(pool.toJSON()),
      presets,
      ...(sites !== undefined ? { sites } : {}),
    });
  }

  // Case 2: Legacy v1 wrapper `{ presets: [...] }` without schemaVersion
  if (
    isPlainObject(parsed) &&
    Array.isArray(parsed.presets) &&
    !isPlainObject(parsed.values) &&
    typeof parsed.name !== 'string'
  ) {
    if (parsed.resourcePool !== undefined && parsed.resourcePool !== null) {
      pool.merge(parsed.resourcePool);
    }
    const presets = Object.freeze(parsed.presets.map((entry) => createPresetV2(entry, pool)));
    const sites = normalizeMorphSites(parsed.sites ?? parsed.morphSites, 'Preset bank sites');
    return Object.freeze({
      schemaVersion: PRESET_SCHEMA_VERSION,
      pool,
      resourcePool: Object.freeze(pool.toJSON()),
      presets,
      ...(sites !== undefined ? { sites } : {}),
    });
  }

  // Case 3: Legacy v1 array `[{ name, values, modRoutes? }, ...]`
  // or legacy v1 map `{ [name]: { ...values } | { values, modRoutes? } }`
  const rawList = normalizeBankInputPresets(parsed);
  const presets = Object.freeze(rawList.map((entry) => createPresetV2(entry, pool)));
  return Object.freeze({
    schemaVersion: PRESET_SCHEMA_VERSION,
    pool,
    resourcePool: Object.freeze(pool.toJSON()),
    presets,
  });
}
