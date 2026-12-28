// @ts-self-types="./preset-library-v1.d.ts"

/**
 * Layer 2 (`preset-library-v1`) opt-in preset library, Store-only `.mfbank`
 * bank archives, white-labeling (`FileBranding` + content-sniffed readers),
 * 1:1 CLAP `preset-discovery` metadata, and 3-tier Option C resolution.
 *
 * Built strictly on top of Layer 1 (`./device-state-v1.js`). Zero external deps.
 */

import {
  DeviceStateError,
  OpenPolicy,
  StateSnapshot,
  decodeMfr1,
  decodeStoreZip,
  encodeStoreZip,
} from './device-state-v1.js';

const MAX_MANIFEST_BYTES = 1024 * 1024;
const SHA256_HEX_RE = /^[0-9a-f]{64}$/;
const ASSET_ENTRY_RE = /^assets\/sha256-([0-9a-f]{64})\.mfr1$/;

const UTF8_ENCODER = new TextEncoder();
const UTF8_DECODER = new TextDecoder('utf-8', { fatal: true });

export const INSTRUMENT_CATEGORIES = Object.freeze([
  'Bass',
  'Lead',
  'Pad',
  'Pluck',
  'Keys',
  'Brass',
  'Strings',
  'Woodwind',
  'Organ',
  'Bell / Mallet',
  'Percussion',
  'Drums',
  'Seq / Arp',
  'Vocal / Choir',
  'Atmosphere',
  'SFX',
  'Init',
]);

export const EFFECT_CATEGORIES = Object.freeze([
  'Reverb',
  'Delay',
  'Modulation',
  'Filter',
  'EQ',
  'Dynamics',
  'Distortion',
  'Spectral',
  'Pitch / Time',
  'Spatial',
  'Looper',
  'Utility',
  'Init',
]);

export const CHARACTER_TAGS = Object.freeze([
  'analog',
  'digital',
  'warm',
  'bright',
  'dark',
  'aggressive',
  'soft',
  'evolving',
  'percussive',
  'wide',
  'mono',
  'tempo-sync',
  'mpe',
  'poly',
  'legato',
]);

export const CLAP_FLAG_IS_FACTORY_CONTENT = 1 << 0;
export const CLAP_FLAG_IS_USER_CONTENT = 1 << 1;
export const CLAP_FLAG_IS_DEMO_CONTENT = 1 << 2;
export const CLAP_FLAG_IS_FAVORITE = 1 << 3;

export const PresetTier = Object.freeze({
  EmbeddedFactory: 1,
  ExternalBank: 2,
  UserLibrary: 3,
});

export class PresetLibraryError extends Error {
  constructor(code, message, details) {
    super(message);
    this.name = 'PresetLibraryError';
    this.code = code;
    if (details !== undefined) this.details = details;
  }
}

function fail(code, message, details) {
  throw new PresetLibraryError(code, message, details);
}

function rethrowMapped(err) {
  if (err instanceof PresetLibraryError) throw err;
  if (err instanceof DeviceStateError) {
    throw new PresetLibraryError(err.code, err.message, err.details);
  }
  throw err;
}

function isPlainObject(v) {
  return Boolean(v) && typeof v === 'object' && !Array.isArray(v);
}

function hasOwn(obj, key) {
  return Object.prototype.hasOwnProperty.call(obj, key);
}

function ownProp(obj, key) {
  return hasOwn(obj, key) ? obj[key] : undefined;
}

function toBytes(input, label = 'bytes') {
  if (input instanceof Uint8Array) {
    return new Uint8Array(input.buffer, input.byteOffset, input.byteLength);
  }
  if (input instanceof ArrayBuffer) return new Uint8Array(input);
  if (ArrayBuffer.isView(input)) {
    return new Uint8Array(input.buffer, input.byteOffset, input.byteLength);
  }
  if (typeof input === 'string') return UTF8_ENCODER.encode(input);
  fail('INVALID_FORMAT', `${label} must be a Uint8Array, ArrayBuffer, view, or string`);
}

function compareUtf8(a, b) {
  const ab = UTF8_ENCODER.encode(a);
  const bb = UTF8_ENCODER.encode(b);
  const n = Math.min(ab.length, bb.length);
  for (let i = 0; i < n; i++) {
    if (ab[i] !== bb[i]) return ab[i] - bb[i];
  }
  return ab.length - bb.length;
}

function writeCanonicalJson(value, indent = 0) {
  if (value === null || value === undefined) return 'null';
  if (typeof value === 'boolean') return value ? 'true' : 'false';
  if (typeof value === 'number') {
    if (!Number.isFinite(value)) {
      fail('NON_FINITE_DATA', 'Cannot serialize non-finite JSON number');
    }
    return Object.is(value, -0) || value === 0 ? '0' : String(value);
  }
  if (typeof value === 'string') return JSON.stringify(value);
  if (Array.isArray(value)) {
    if (value.length === 0) return '[]';
    const childIndent = indent + 2;
    const pad = ' '.repeat(childIndent);
    const items = value.map((item) => `${pad}${writeCanonicalJson(item, childIndent)}`);
    return `[\n${items.join(',\n')}\n${' '.repeat(indent)}]`;
  }
  if (isPlainObject(value)) {
    const keys = Object.keys(value).sort(compareUtf8);
    if (keys.length === 0) return '{}';
    const childIndent = indent + 2;
    const pad = ' '.repeat(childIndent);
    const lines = keys.map(
      (k) => `${pad}${JSON.stringify(k)}: ${writeCanonicalJson(value[k], childIndent)}`,
    );
    return `{\n${lines.join(',\n')}\n${' '.repeat(indent)}}`;
  }
  fail('INVALID_FORMAT', `Unsupported JSON value type ${typeof value}`);
}

function toCanonicalJsonBytes(value) {
  return UTF8_ENCODER.encode(`${writeCanonicalJson(value, 0)}\n`);
}

async function sha256Hex(bytes) {
  const digest = await globalThis.crypto.subtle.digest('SHA-256', bytes);
  const view = new Uint8Array(digest);
  let out = '';
  for (let i = 0; i < view.length; i++) {
    out += view[i].toString(16).padStart(2, '0');
  }
  return out;
}

function validatePresetSubpath(path) {
  if (
    typeof path !== 'string' ||
    path.length === 0 ||
    path.length > 256 ||
    path.includes('\0') ||
    path.includes('\\') ||
    path.startsWith('/') ||
    /^[A-Za-z]:/.test(path)
  ) {
    fail('INVALID_ENTRY_PATH', `Invalid preset path ${JSON.stringify(path)}`);
  }
  const segments = path.split('/');
  if (segments.some((seg) => seg === '' || seg === '.' || seg === '..')) {
    fail('INVALID_ENTRY_PATH', `Invalid preset path ${JSON.stringify(path)}`);
  }
  if (!path.startsWith('presets/') || path === 'presets/') {
    fail('INVALID_ENTRY_PATH', `Bank preset path ${JSON.stringify(path)} must be inside presets/`);
  }
}

function optionalStr(obj, key, ctx) {
  const v = ownProp(obj, key);
  if (v === undefined || v === null) return null;
  if (typeof v !== 'string') fail('INVALID_FORMAT', `${ctx} \`${key}\` must be a string`);
  return v;
}

function optionalStrArray(obj, key, ctx) {
  const v = ownProp(obj, key);
  if (v === undefined || v === null) return [];
  if (!Array.isArray(v) || v.some((x) => typeof x !== 'string')) {
    fail('INVALID_FORMAT', `${ctx} \`${key}\` must be an array of strings`);
  }
  return v.slice();
}

const VALID_ORIGINS = new Set(['factory', 'expansion', 'user']);

// ---------------------------------------------------------------------------
// White-labeling (`FileBranding`) & Content-Sniffed Format Detection
// ---------------------------------------------------------------------------

export function createFileBranding(overrides = {}) {
  return Object.freeze({
    deviceExt: overrides.deviceExt ?? '.mfdevice',
    stateExt: overrides.stateExt ?? '.mfstate',
    stateJsonExt: overrides.stateJsonExt ?? '.mfstate.json',
    bankExt: overrides.bankExt ?? '.mfbank',
    vendorNamespace: overrides.vendorNamespace ?? 'arts.shamanic',
  });
}

export const DEFAULT_FILE_BRANDING = createFileBranding();

export function matchesBrandingFilename(
  filename,
  kind,
  branding = DEFAULT_FILE_BRANDING,
  acceptCanonicalMf = true,
) {
  const lower = String(filename).toLowerCase();
  if (kind === 'bank') {
    return (
      lower.endsWith(branding.bankExt.toLowerCase()) ||
      (acceptCanonicalMf && lower.endsWith('.mfbank'))
    );
  }
  if (kind === 'device') {
    return (
      lower.endsWith(branding.deviceExt.toLowerCase()) ||
      (acceptCanonicalMf && lower.endsWith('.mfdevice'))
    );
  }
  if (kind === 'state') {
    return (
      lower.endsWith(branding.stateExt.toLowerCase()) ||
      lower.endsWith(branding.stateJsonExt.toLowerCase()) ||
      (acceptCanonicalMf && (lower.endsWith('.mfstate') || lower.endsWith('.mfstate.json')))
    );
  }
  return false;
}

function decodeZipToMap(bytes) {
  const list = decodeStoreZip(bytes);
  const map = new Map();
  for (const entry of list) {
    map.set(entry.name, entry.data);
  }
  return map;
}

function encodeMapToZip(entries) {
  const list = [];
  for (const [name, data] of entries) {
    list.push({ name, data });
  }
  return encodeStoreZip(list);
}

async function parseStateFromBytes(bytes, expectedDeviceId = null) {
  const text = UTF8_DECODER.decode(bytes);
  const snap = await StateSnapshot.fromJson(text);
  if (expectedDeviceId !== null && expectedDeviceId !== undefined) {
    snap.validateForDevice(expectedDeviceId, { strict: true });
  }
  return snap;
}

function stateToCanonicalBytes(state) {
  return UTF8_ENCODER.encode(state.toJson());
}

/**
 * Identify a Manifold container or document strictly from its bytes, ignoring
 * any filename suffix (enables lossless white-labeling across extensions).
 */
export function sniffFormat(input) {
  const bytes = toBytes(input, 'input');
  if (
    bytes.length >= 4 &&
    bytes[0] === 0x50 &&
    bytes[1] === 0x4b &&
    bytes[2] === 0x03 &&
    bytes[3] === 0x04
  ) {
    let entries;
    try {
      entries = decodeZipToMap(bytes);
    } catch (err) {
      rethrowMapped(err);
    }
    const manifestBytes = entries.get('manifest.json');
    if (manifestBytes) {
      let parsed;
      try {
        parsed = JSON.parse(UTF8_DECODER.decode(manifestBytes));
      } catch (err) {
        fail('INVALID_FORMAT', `Invalid manifest.json: ${err.message}`);
      }
      const fmt = isPlainObject(parsed) ? ownProp(parsed, 'format') : null;
      if (fmt === 'manifold.device') return 'device-container';
      if (fmt === 'manifold.bank') return 'preset-bank';
      if (fmt === 'manifold.state') return 'state-archive';
      fail('INVALID_FORMAT', `Unrecognized archive manifest format ${JSON.stringify(fmt)}`);
    }
    const stateBytes = entries.get('state.json');
    if (stateBytes) {
      let parsed;
      try {
        parsed = JSON.parse(UTF8_DECODER.decode(stateBytes));
      } catch (err) {
        fail('INVALID_FORMAT', `Invalid state.json: ${err.message}`);
      }
      if (isPlainObject(parsed) && ownProp(parsed, 'format') === 'manifold.state') {
        return 'state-archive';
      }
    }
    fail('INVALID_FORMAT', 'ZIP container has neither recognized manifest.json nor state.json');
  }

  let start = 0;
  while (start < bytes.length && bytes[start] <= 0x20) start++;
  if (start < bytes.length && bytes[start] === 0x7b) {
    let parsed;
    try {
      parsed = JSON.parse(UTF8_DECODER.decode(bytes.subarray(start)));
    } catch (err) {
      fail('INVALID_FORMAT', `Invalid JSON document: ${err.message}`);
    }
    const fmt = isPlainObject(parsed) ? ownProp(parsed, 'format') : null;
    if (fmt === 'manifold.state') return 'state-json';
    if (fmt === 'manifold.preset.annotations') return 'user-annotations';
    fail('INVALID_FORMAT', `Unrecognized JSON document format ${JSON.stringify(fmt)}`);
  }

  fail('INVALID_FORMAT', 'Unrecognized binary header (expected Store-only ZIP or JSON)');
}

// ---------------------------------------------------------------------------
// Preset Metadata & CLAP `preset-discovery` 1:1 Projection
// ---------------------------------------------------------------------------

export function parsePresetMeta(raw, context = 'meta') {
  if (!isPlainObject(raw)) fail('INVALID_FORMAT', `${context} must be a JSON object`);
  const origin = optionalStr(raw, 'origin', context);
  if (origin !== null && !VALID_ORIGINS.has(origin)) {
    fail('INVALID_FORMAT', `${context} invalid origin ${JSON.stringify(origin)}`);
  }
  let derivedFrom = null;
  const rawDerived = ownProp(raw, 'derivedFrom');
  if (rawDerived !== undefined && rawDerived !== null) {
    if (!isPlainObject(rawDerived)) {
      fail('INVALID_FORMAT', `${context}.derivedFrom must be an object`);
    }
    const presetId = optionalStr(rawDerived, 'presetId', `${context}.derivedFrom`);
    if (!presetId) fail('INVALID_FORMAT', `${context}.derivedFrom missing string \`presetId\``);
    derivedFrom = {
      presetId,
      bankId: optionalStr(rawDerived, 'bankId', `${context}.derivedFrom`),
    };
  }
  const rawExt = ownProp(raw, 'extensions');
  if (rawExt !== undefined && rawExt !== null && !isPlainObject(rawExt)) {
    fail('INVALID_FORMAT', `${context}.extensions must be an object`);
  }
  return {
    presetId: optionalStr(raw, 'presetId', context),
    name: optionalStr(raw, 'name', context) ?? '',
    creators: optionalStrArray(raw, 'creators', context),
    description: optionalStr(raw, 'description', context),
    category: optionalStr(raw, 'category', context),
    subCategory: optionalStr(raw, 'subCategory', context),
    tags: optionalStrArray(raw, 'tags', context),
    soundpackId: optionalStr(raw, 'soundpackId', context),
    origin,
    flags: optionalStrArray(raw, 'flags', context),
    createdAt: optionalStr(raw, 'createdAt', context),
    modifiedAt: optionalStr(raw, 'modifiedAt', context),
    derivedFrom,
    extensions: rawExt ? structuredClone(rawExt) : {},
  };
}

export function serializePresetMeta(meta) {
  const out = {};
  if (meta.presetId) out.presetId = meta.presetId;
  out.name = meta.name ?? '';
  if (meta.creators && meta.creators.length > 0) out.creators = meta.creators.slice();
  if (meta.description) out.description = meta.description;
  if (meta.category) out.category = meta.category;
  if (meta.subCategory) out.subCategory = meta.subCategory;
  if (meta.tags && meta.tags.length > 0) out.tags = meta.tags.slice();
  if (meta.soundpackId) out.soundpackId = meta.soundpackId;
  if (meta.origin) out.origin = meta.origin;
  if (meta.flags && meta.flags.length > 0) out.flags = meta.flags.slice();
  if (meta.createdAt) out.createdAt = meta.createdAt;
  if (meta.modifiedAt) out.modifiedAt = meta.modifiedAt;
  if (meta.derivedFrom) {
    const prov = { presetId: meta.derivedFrom.presetId };
    if (meta.derivedFrom.bankId) prov.bankId = meta.derivedFrom.bankId;
    out.derivedFrom = prov;
  }
  if (meta.extensions && Object.keys(meta.extensions).length > 0) {
    out.extensions = structuredClone(meta.extensions);
  }
  return out;
}

export function toClapDiscoveryMetadata(meta, deviceId, favoriteOverride = null) {
  let flags = 0;
  for (const f of meta.flags ?? []) {
    if (f === 'factory') flags |= CLAP_FLAG_IS_FACTORY_CONTENT;
    else if (f === 'user') flags |= CLAP_FLAG_IS_USER_CONTENT;
    else if (f === 'demo') flags |= CLAP_FLAG_IS_DEMO_CONTENT;
    else if (f === 'favorite') flags |= CLAP_FLAG_IS_FAVORITE;
  }
  if (meta.origin === 'factory' || meta.origin === 'expansion') {
    flags |= CLAP_FLAG_IS_FACTORY_CONTENT;
  } else if (meta.origin === 'user') {
    flags |= CLAP_FLAG_IS_USER_CONTENT;
  }
  if (typeof favoriteOverride === 'boolean') {
    flags = favoriteOverride ? flags | CLAP_FLAG_IS_FAVORITE : flags & ~CLAP_FLAG_IS_FAVORITE;
  }
  const features = [];
  if (meta.category) features.push(meta.category);
  if (meta.subCategory && !features.includes(meta.subCategory)) features.push(meta.subCategory);
  for (const tag of meta.tags ?? []) {
    if (!features.includes(tag)) features.push(tag);
  }
  const extraInfo = {};
  if (isPlainObject(meta.extensions)) {
    for (const key of Object.keys(meta.extensions).sort(compareUtf8)) {
      const v = meta.extensions[key];
      extraInfo[key] = typeof v === 'string' ? v : JSON.stringify(v);
    }
  }
  return {
    pluginAbi: 'clap',
    pluginId: deviceId,
    name: meta.name ?? '',
    soundpackId: meta.soundpackId ?? null,
    flags,
    creators: (meta.creators ?? []).slice(),
    description: meta.description ?? null,
    features,
    extraInfo,
  };
}

// ---------------------------------------------------------------------------
// User Annotations Overlay (`annotations.json`)
// ---------------------------------------------------------------------------

export class UserAnnotations {
  constructor(init = {}) {
    this.format = 'manifold.preset.annotations';
    this.schemaVersion = 1;
    this.entries = new Map();
    if (init.entries instanceof Map) {
      for (const [k, v] of init.entries) this.entries.set(k, structuredClone(v));
    } else if (isPlainObject(init.entries)) {
      for (const k of Object.keys(init.entries)) {
        this.entries.set(k, structuredClone(init.entries[k]));
      }
    }
    this.extensions = isPlainObject(init.extensions) ? structuredClone(init.extensions) : {};
  }

  static key(deviceId, presetId) {
    return `${deviceId}::${presetId}`;
  }

  static fromJSONBytes(input) {
    const bytes = toBytes(input, 'annotations');
    let parsed;
    try {
      parsed = JSON.parse(UTF8_DECODER.decode(bytes));
    } catch (err) {
      fail('INVALID_FORMAT', `Invalid annotations JSON: ${err.message}`);
    }
    if (!isPlainObject(parsed)) fail('INVALID_FORMAT', 'Annotations root must be a JSON object');
    if (ownProp(parsed, 'format') !== 'manifold.preset.annotations') {
      fail(
        'INVALID_FORMAT',
        `Annotations format must be manifold.preset.annotations, got ${JSON.stringify(ownProp(parsed, 'format'))}`,
      );
    }
    if (ownProp(parsed, 'schemaVersion') !== 1) {
      fail(
        'INVALID_FORMAT',
        `Unsupported annotations schemaVersion ${ownProp(parsed, 'schemaVersion')}`,
      );
    }
    const entries = new Map();
    const rawEntries = ownProp(parsed, 'entries');
    if (rawEntries !== undefined && rawEntries !== null) {
      if (!isPlainObject(rawEntries)) {
        fail('INVALID_FORMAT', 'Annotations `entries` must be an object');
      }
      for (const k of Object.keys(rawEntries)) {
        const e = rawEntries[k];
        if (!isPlainObject(e)) fail('INVALID_FORMAT', `Annotation entry ${k} must be an object`);
        const fav = ownProp(e, 'favorite');
        if (fav !== undefined && fav !== null && typeof fav !== 'boolean') {
          fail('INVALID_FORMAT', `Annotation ${k} \`favorite\` must be boolean`);
        }
        const rating = ownProp(e, 'rating');
        if (rating !== undefined && rating !== null) {
          if (!Number.isInteger(rating) || rating < 0 || rating > 5) {
            fail('INVALID_FORMAT', `Annotation ${k} \`rating\` must be integer 0..5`);
          }
        }
        entries.set(k, {
          favorite: Boolean(fav),
          userTags: optionalStrArray(e, 'userTags', `annotation ${k}`),
          rating: rating ?? null,
          color: optionalStr(e, 'color', `annotation ${k}`),
          lastUsedAt: optionalStr(e, 'lastUsedAt', `annotation ${k}`),
        });
      }
    }
    const ext = ownProp(parsed, 'extensions');
    if (ext !== undefined && ext !== null && !isPlainObject(ext)) {
      fail('INVALID_FORMAT', 'Annotations `extensions` must be an object');
    }
    return new UserAnnotations({ entries, extensions: ext ?? {} });
  }

  toCanonicalJSONBytes() {
    const entriesObj = {};
    for (const k of [...this.entries.keys()].sort(compareUtf8)) {
      const ann = this.entries.get(k);
      const item = { favorite: Boolean(ann.favorite) };
      if (ann.userTags && ann.userTags.length > 0) item.userTags = ann.userTags.slice();
      if (ann.rating !== null && ann.rating !== undefined) item.rating = ann.rating;
      if (ann.color) item.color = ann.color;
      if (ann.lastUsedAt) item.lastUsedAt = ann.lastUsedAt;
      entriesObj[k] = item;
    }
    return toCanonicalJsonBytes({
      format: this.format,
      schemaVersion: this.schemaVersion,
      entries: entriesObj,
      extensions: this.extensions,
    });
  }
}

// ---------------------------------------------------------------------------
// Preset Bank Archive (`.mfbank`, Store-only Canonical ZIP)
// ---------------------------------------------------------------------------

function parseBankManifest(manifestBytes) {
  if (manifestBytes.byteLength > MAX_MANIFEST_BYTES) {
    fail('LIMIT_EXCEEDED', `Bank manifest.json exceeds ${MAX_MANIFEST_BYTES} bytes`);
  }
  let parsed;
  try {
    parsed = JSON.parse(UTF8_DECODER.decode(manifestBytes));
  } catch (err) {
    fail('INVALID_FORMAT', `Invalid bank manifest.json: ${err.message}`);
  }
  if (!isPlainObject(parsed)) fail('INVALID_FORMAT', 'Bank manifest.json must be a JSON object');
  if (ownProp(parsed, 'format') !== 'manifold.bank') {
    fail('INVALID_FORMAT', `Bank manifest format must be manifold.bank`);
  }
  if (ownProp(parsed, 'schemaVersion') !== 1) {
    fail('INVALID_FORMAT', `Unsupported bank schemaVersion ${ownProp(parsed, 'schemaVersion')}`);
  }
  const bankId = optionalStr(parsed, 'bankId', 'bank manifest');
  if (!bankId || !bankId.trim()) fail('INVALID_FORMAT', 'Bank manifest missing non-empty `bankId`');
  const targetDeviceIds = optionalStrArray(parsed, 'targetDeviceIds', 'bank manifest');
  if (targetDeviceIds.length === 0) {
    fail('INVALID_FORMAT', 'Bank manifest `targetDeviceIds` must list at least one deviceId');
  }
  const origin = optionalStr(parsed, 'origin', 'bank manifest') ?? 'factory';
  if (!VALID_ORIGINS.has(origin)) {
    fail('INVALID_FORMAT', `Bank manifest invalid origin ${JSON.stringify(origin)}`);
  }

  const rawPresets = ownProp(parsed, 'presets');
  if (!Array.isArray(rawPresets)) fail('INVALID_FORMAT', 'Bank manifest missing array `presets`');
  const seenIds = new Set();
  const presets = [];
  for (let i = 0; i < rawPresets.length; i++) {
    const ctx = `bank manifest presets[${i}]`;
    const item = rawPresets[i];
    if (!isPlainObject(item)) fail('INVALID_FORMAT', `${ctx} must be an object`);
    const presetId = optionalStr(item, 'presetId', ctx);
    if (!presetId || !presetId.trim()) fail('INVALID_FORMAT', `${ctx} missing non-empty presetId`);
    if (seenIds.has(presetId)) {
      fail(
        'DUPLICATE_PRESET_ID',
        `Duplicate presetId ${JSON.stringify(presetId)} in bank ${bankId}`,
      );
    }
    seenIds.add(presetId);
    const path = optionalStr(item, 'path', ctx);
    validatePresetSubpath(path);
    const deviceId = optionalStr(item, 'deviceId', ctx);
    if (!deviceId || !deviceId.trim()) fail('INVALID_FORMAT', `${ctx} missing non-empty deviceId`);
    if (!targetDeviceIds.includes(deviceId)) {
      fail(
        'DEVICE_ID_MISMATCH',
        `Preset ${presetId} deviceId ${deviceId} not in bank targetDeviceIds`,
      );
    }
    const meta = parsePresetMeta(ownProp(item, 'meta'), `${ctx}.meta`);
    if (!meta.presetId) meta.presetId = presetId;
    if (!meta.soundpackId) meta.soundpackId = bankId;
    if (!meta.origin) meta.origin = origin;
    presets.push({ presetId, path, deviceId, meta });
  }
  const ext = ownProp(parsed, 'extensions');
  if (ext !== undefined && ext !== null && !isPlainObject(ext)) {
    fail('INVALID_FORMAT', 'Bank manifest `extensions` must be an object');
  }
  return {
    format: 'manifold.bank',
    schemaVersion: 1,
    bankId,
    bankVersion: optionalStr(parsed, 'bankVersion', 'bank manifest') ?? '',
    name: optionalStr(parsed, 'name', 'bank manifest') ?? '',
    vendor: optionalStr(parsed, 'vendor', 'bank manifest') ?? '',
    description: optionalStr(parsed, 'description', 'bank manifest'),
    targetDeviceIds,
    origin,
    presets,
    extensions: ext ? structuredClone(ext) : {},
  };
}

export class PresetBank {
  constructor(manifest, entries) {
    this.manifest = manifest;
    this.entries = entries;
  }

  /** O(1) index scan: parses only `manifest.json` without reading presets or assets. */
  static readManifestOnly(input) {
    let entries;
    try {
      entries = decodeZipToMap(toBytes(input, 'bank'));
    } catch (err) {
      rethrowMapped(err);
    }
    const manifestBytes = entries.get('manifest.json');
    if (!manifestBytes) fail('INVALID_FORMAT', 'Preset bank missing manifest.json');
    const manifest = parseBankManifest(manifestBytes);
    for (const entry of manifest.presets) {
      if (!entries.has(entry.path)) {
        fail(
          'MISSING_PRESET_ENTRY',
          `Bank ${manifest.bankId} manifest references missing entry ${entry.path}`,
        );
      }
    }
    return manifest;
  }

  static async fromZipBytes(input) {
    let entries;
    try {
      entries = decodeZipToMap(toBytes(input, 'bank'));
    } catch (err) {
      rethrowMapped(err);
    }
    const manifestBytes = entries.get('manifest.json');
    if (!manifestBytes) fail('INVALID_FORMAT', 'Preset bank missing manifest.json');
    const manifest = parseBankManifest(manifestBytes);

    for (const entry of manifest.presets) {
      const raw = entries.get(entry.path);
      if (!raw) {
        fail(
          'MISSING_PRESET_ENTRY',
          `Bank ${manifest.bankId} manifest references missing entry ${entry.path}`,
        );
      }
      try {
        const snap = await parseStateFromBytes(raw, entry.deviceId);
        if (!manifest.targetDeviceIds.includes(snap.deviceId)) {
          fail(
            'DEVICE_ID_MISMATCH',
            `Preset ${entry.presetId} deviceId ${snap.deviceId} not allowed by bank`,
          );
        }
      } catch (err) {
        rethrowMapped(err);
      }
    }

    for (const [name, assetBytes] of entries) {
      if (!name.startsWith('assets/')) continue;
      const m = ASSET_ENTRY_RE.exec(name);
      if (!m) {
        fail(
          'INVALID_ENTRY_PATH',
          `Bank asset entry ${name} must match assets/sha256-<64-lower-hex>.mfr1`,
        );
      }
      const actual = await sha256Hex(assetBytes);
      if (actual !== m[1]) {
        fail('DIGEST_MISMATCH', `Bank asset ${name} digest ${actual} does not match filename`);
      }
      try {
        decodeMfr1(assetBytes);
      } catch (err) {
        rethrowMapped(err);
      }
    }

    return new PresetBank(manifest, entries);
  }

  static async build(manifest, presetSnapshots, assetsByDigest = new Map()) {
    const entries = new Map();
    const seenIds = new Set();
    const presetsJson = [];
    for (const entry of manifest.presets) {
      if (seenIds.has(entry.presetId)) {
        fail('DUPLICATE_PRESET_ID', `Duplicate presetId ${entry.presetId}`);
      }
      seenIds.add(entry.presetId);
      validatePresetSubpath(entry.path);
      if (!manifest.targetDeviceIds.includes(entry.deviceId)) {
        fail('DEVICE_ID_MISMATCH', `Preset ${entry.presetId} deviceId mismatch`);
      }
      const snap =
        presetSnapshots instanceof Map
          ? presetSnapshots.get(entry.path)
          : ownProp(presetSnapshots, entry.path);
      if (!snap) fail('MISSING_PRESET_ENTRY', `Missing snapshot for ${entry.path}`);
      if (snap.deviceId !== entry.deviceId) {
        fail('DEVICE_ID_MISMATCH', `Snapshot deviceId ${snap.deviceId} != ${entry.deviceId}`);
      }
      entries.set(entry.path, stateToCanonicalBytes(snap));
      presetsJson.push({
        presetId: entry.presetId,
        path: entry.path,
        deviceId: entry.deviceId,
        meta: serializePresetMeta(entry.meta),
      });
    }

    const assetMap =
      assetsByDigest instanceof Map ? assetsByDigest : new Map(Object.entries(assetsByDigest));
    for (const [digest, raw] of assetMap) {
      if (!SHA256_HEX_RE.test(digest)) {
        fail('INVALID_ENTRY_PATH', `Invalid asset digest ${digest}`);
      }
      const bytes = toBytes(raw, `asset ${digest}`);
      try {
        decodeMfr1(bytes);
      } catch (err) {
        rethrowMapped(err);
      }
      const actual = await sha256Hex(bytes);
      if (actual !== digest) {
        fail('DIGEST_MISMATCH', `Asset digest mismatch: expected ${digest}, got ${actual}`);
      }
      entries.set(`assets/sha256-${digest}.mfr1`, bytes);
    }

    const manifestObj = {
      format: 'manifold.bank',
      schemaVersion: 1,
      bankId: manifest.bankId,
      bankVersion: manifest.bankVersion ?? '',
      name: manifest.name ?? '',
      vendor: manifest.vendor ?? '',
      targetDeviceIds: manifest.targetDeviceIds.slice(),
      origin: manifest.origin ?? 'factory',
      presets: presetsJson,
      extensions: manifest.extensions ?? {},
    };
    if (manifest.description) manifestObj.description = manifest.description;
    entries.set('manifest.json', toCanonicalJsonBytes(manifestObj));
    return new PresetBank(manifest, entries);
  }

  async loadPreset(presetId) {
    const entry = this.manifest.presets.find((item) => item.presetId === presetId);
    if (!entry) {
      fail(
        'MISSING_PRESET_ENTRY',
        `presetId ${presetId} not found in bank ${this.manifest.bankId}`,
      );
    }
    const raw = this.entries.get(entry.path);
    if (!raw) fail('MISSING_PRESET_ENTRY', `Preset entry ${entry.path} missing from bank archive`);
    try {
      return await parseStateFromBytes(raw, entry.deviceId);
    } catch (err) {
      rethrowMapped(err);
    }
  }

  resolve(digest) {
    return this.entries.get(`assets/sha256-${digest}.mfr1`) ?? undefined;
  }

  toZipBytes() {
    return encodeMapToZip(this.entries);
  }
}

// ---------------------------------------------------------------------------
// Three-Tier Preset Library (Option C) & Read-Only Factory Forking
// ---------------------------------------------------------------------------

function extractStateMeta(state, fallbackPresetId, defaultOrigin) {
  const raw = isPlainObject(state.extensions)
    ? ownProp(state.extensions, 'manifold.preset')
    : undefined;
  if (raw !== undefined && raw !== null) {
    const meta = parsePresetMeta(raw, 'state.extensions["manifold.preset"]');
    if (!meta.presetId) meta.presetId = fallbackPresetId;
    if (!meta.name) meta.name = state.name ?? '';
    if (!meta.origin) meta.origin = defaultOrigin;
    return meta;
  }
  return {
    presetId: fallbackPresetId,
    name: state.name ?? '',
    creators: [],
    description: null,
    category: null,
    subCategory: null,
    tags: [],
    soundpackId: null,
    origin: defaultOrigin,
    flags: [defaultOrigin],
    createdAt: null,
    modifiedAt: null,
    derivedFrom: null,
    extensions: {},
  };
}

export async function forkToUser(source, options) {
  const {
    sourcePresetId,
    sourceBankId = null,
    newPresetId,
    newName,
    timestampIso = null,
  } = options;
  const clonedJson = JSON.parse(source.toJson());
  clonedJson.name = newName;
  const existingRaw =
    isPlainObject(clonedJson.extensions) && ownProp(clonedJson.extensions, 'manifold.preset');
  const existing = existingRaw ? parsePresetMeta(existingRaw, 'manifold.preset') : {};
  const forkedMeta = serializePresetMeta({
    presetId: newPresetId,
    name: newName,
    creators: existing.creators ?? [],
    description: existing.description ?? null,
    category: existing.category ?? null,
    subCategory: existing.subCategory ?? null,
    tags: existing.tags ?? [],
    soundpackId: null,
    origin: 'user',
    flags: ['user'],
    createdAt: timestampIso ?? existing.createdAt ?? null,
    modifiedAt: timestampIso,
    derivedFrom: { presetId: sourcePresetId, bankId: sourceBankId },
    extensions: existing.extensions ?? {},
  });
  if (!isPlainObject(clonedJson.extensions)) clonedJson.extensions = {};
  clonedJson.extensions['manifold.preset'] = forkedMeta;
  return StateSnapshot.fromJson(clonedJson);
}

export class PresetLibrary {
  constructor(branding = DEFAULT_FILE_BRANDING) {
    this.branding = createFileBranding(branding);
    this.embeddedDevices = new Map();
    this.banks = [];
    this.userPresets = new Map();
    this.annotations = new UserAnnotations();
  }

  setAnnotations(annotations) {
    this.annotations = annotations;
  }

  async mountEmbeddedDevice(device) {
    const deviceId = device.manifest.deviceId;
    const records = [];
    const seenIds = new Set();
    const indexBytes = device.entries.get('presets/index.json');
    if (indexBytes) {
      let parsed;
      try {
        parsed = JSON.parse(UTF8_DECODER.decode(indexBytes));
      } catch (err) {
        fail('INVALID_FORMAT', `Invalid embedded presets/index.json: ${err.message}`);
      }
      const list = isPlainObject(parsed) ? ownProp(parsed, 'presets') : null;
      if (!Array.isArray(list)) {
        fail('INVALID_FORMAT', 'Embedded presets/index.json missing array `presets`');
      }
      for (let i = 0; i < list.length; i++) {
        const ctx = `presets/index.json presets[${i}]`;
        const item = list[i];
        if (!isPlainObject(item)) fail('INVALID_FORMAT', `${ctx} must be an object`);
        const presetId = optionalStr(item, 'presetId', ctx);
        if (!presetId || !presetId.trim()) fail('INVALID_FORMAT', `${ctx} missing presetId`);
        if (seenIds.has(presetId)) {
          fail('DUPLICATE_PRESET_ID', `Duplicate embedded presetId ${presetId}`);
        }
        seenIds.add(presetId);
        const path = optionalStr(item, 'path', ctx);
        validatePresetSubpath(path);
        const raw = device.entries.get(path);
        if (!raw) fail('MISSING_PRESET_ENTRY', `Embedded preset ${path} missing from device`);
        let state;
        try {
          state = await parseStateFromBytes(raw, deviceId);
        } catch (err) {
          rethrowMapped(err);
        }
        const meta = ownProp(item, 'meta')
          ? parsePresetMeta(ownProp(item, 'meta'), `${ctx}.meta`)
          : extractStateMeta(state, presetId, 'factory');
        if (!meta.presetId) meta.presetId = presetId;
        if (!meta.origin) meta.origin = 'factory';
        records.push({ presetId, path, deviceId, meta, state });
      }
    } else {
      for (const [path, raw] of device.entries) {
        if (!path.startsWith('presets/') || !path.endsWith('.json')) continue;
        let state;
        try {
          state = await parseStateFromBytes(raw, deviceId);
        } catch (err) {
          rethrowMapped(err);
        }
        const fallbackId = `${deviceId}::${path}`;
        const meta = extractStateMeta(state, fallbackId, 'factory');
        const presetId = meta.presetId ?? fallbackId;
        if (seenIds.has(presetId)) {
          fail('DUPLICATE_PRESET_ID', `Duplicate embedded presetId ${presetId}`);
        }
        seenIds.add(presetId);
        records.push({ presetId, path, deviceId, meta, state });
      }
    }
    this.embeddedDevices.set(deviceId, { device, presets: records });
    return records.length;
  }

  mountBank(bank) {
    this.banks.push(bank);
  }

  saveUserPreset(storageKey, state) {
    const meta = extractStateMeta(state, storageKey, 'user');
    const presetId = meta.presetId ?? storageKey;
    this.userPresets.set(storageKey, { key: storageKey, presetId, meta, state });
    return presetId;
  }

  tryOverwriteEntry(entry, updatedState) {
    if (entry.readOnly || entry.tier !== PresetTier.UserLibrary) {
      fail(
        'READ_ONLY_PRESET',
        `Preset ${entry.presetId} in tier ${entry.tier} is read-only; fork to User Library instead`,
      );
    }
    this.saveUserPreset(entry.sourceLabel, updatedState);
  }

  listForDevice(deviceId) {
    const out = [];
    const embedded = this.embeddedDevices.get(deviceId);
    if (embedded) {
      for (const rec of embedded.presets) {
        const key = UserAnnotations.key(deviceId, rec.presetId);
        out.push({
          tier: PresetTier.EmbeddedFactory,
          readOnly: true,
          deviceId: rec.deviceId,
          presetId: rec.presetId,
          bankId: null,
          sourceLabel: rec.path,
          meta: rec.meta,
          annotation: this.annotations.entries.get(key) ?? null,
        });
      }
    }
    for (const bank of this.banks) {
      for (const entry of bank.manifest.presets) {
        if (entry.deviceId !== deviceId) continue;
        const key = UserAnnotations.key(deviceId, entry.presetId);
        out.push({
          tier: PresetTier.ExternalBank,
          readOnly: true,
          deviceId: entry.deviceId,
          presetId: entry.presetId,
          bankId: bank.manifest.bankId,
          sourceLabel: entry.path,
          meta: entry.meta,
          annotation: this.annotations.entries.get(key) ?? null,
        });
      }
    }
    for (const rec of this.userPresets.values()) {
      if (rec.state.deviceId !== deviceId) continue;
      const key = UserAnnotations.key(deviceId, rec.presetId);
      out.push({
        tier: PresetTier.UserLibrary,
        readOnly: false,
        deviceId: rec.state.deviceId,
        presetId: rec.presetId,
        bankId: null,
        sourceLabel: rec.key,
        meta: rec.meta,
        annotation: this.annotations.entries.get(key) ?? null,
      });
    }
    return out;
  }

  async loadWithAssets(entry, options = {}) {
    const { policy = OpenPolicy.Strict, sessionResolver = null, hostResolvers = [] } = options;
    const resolvers = [];
    if (sessionResolver) resolvers.push(sessionResolver);

    const makeDeviceResolver = (dev) => ({
      resolve: (digest) => dev.embeddedAsset(digest),
    });

    let state;
    if (entry.tier === PresetTier.EmbeddedFactory) {
      const slot = this.embeddedDevices.get(entry.deviceId);
      if (!slot) fail('MISSING_PRESET_ENTRY', `Embedded device ${entry.deviceId} not mounted`);
      resolvers.push(makeDeviceResolver(slot.device));
      const rec = slot.presets.find((p) => p.presetId === entry.presetId);
      if (!rec) fail('MISSING_PRESET_ENTRY', `Embedded preset ${entry.presetId} not found`);
      state = rec.state;
    } else if (entry.tier === PresetTier.ExternalBank) {
      const bank = this.banks.find((b) => b.manifest.bankId === entry.bankId);
      if (!bank) fail('MISSING_PRESET_ENTRY', `Bank ${entry.bankId} not mounted`);
      resolvers.push(bank);
      const slot = this.embeddedDevices.get(entry.deviceId);
      if (slot) resolvers.push(makeDeviceResolver(slot.device));
      state = await bank.loadPreset(entry.presetId);
    } else {
      const slot = this.embeddedDevices.get(entry.deviceId);
      if (slot) resolvers.push(makeDeviceResolver(slot.device));
      for (const bank of this.banks) {
        if (bank.manifest.targetDeviceIds.includes(entry.deviceId)) resolvers.push(bank);
      }
      const rec = this.userPresets.get(entry.sourceLabel);
      if (!rec) fail('MISSING_PRESET_ENTRY', `User preset ${entry.sourceLabel} not found`);
      state = rec.state;
    }

    for (const r of hostResolvers) resolvers.push(r);
    try {
      const resolution = await state.resolveAssets({ policy, resolvers });
      return { state, resolution };
    } catch (err) {
      rethrowMapped(err);
    }
  }
}
