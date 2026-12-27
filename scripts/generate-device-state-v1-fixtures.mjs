#!/usr/bin/env node
/**
 * Deterministic generator for Layer 1 (`device-and-state-v1`) cross-runtime
 * conformance fixtures (`tests/fixtures/device-and-state-v1/`).
 *
 * Produces all 6 positive fixtures and all 8 refusal fixtures defined in
 * `docs/spec/device-and-state-v1.md` §7 using pure Node.js built-ins.
 */
import { createHash } from 'node:crypto';
import { mkdirSync, rmSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';

const OUT_DIR = resolve(process.argv[2] || 'tests/fixtures/device-and-state-v1');

// ---------------------------------------------------------------------------
// CRC-32 (IEEE 802.3, standard ZIP)
// ---------------------------------------------------------------------------
const CRC_TABLE = new Uint32Array(256);
for (let i = 0; i < 256; i++) {
  let c = i;
  for (let k = 0; k < 8; k++) {
    c = (c & 1) !== 0 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
  }
  CRC_TABLE[i] = c >>> 0;
}

function crc32(buf) {
  let c = 0xffffffff;
  for (let i = 0; i < buf.length; i++) {
    c = CRC_TABLE[(c ^ buf[i]) & 0xff] ^ (c >>> 8);
  }
  return (c ^ 0xffffffff) >>> 0;
}

function sha256Hex(buf) {
  return createHash('sha256').update(buf).digest('hex');
}

function utf8(str) {
  return Buffer.from(str, 'utf8');
}

function sortJsonRecursive(value) {
  if (Array.isArray(value)) {
    return value.map(sortJsonRecursive);
  }
  if (value && typeof value === 'object') {
    const out = {};
    const keys = Object.keys(value).sort((a, b) => Buffer.compare(utf8(a), utf8(b)));
    for (const key of keys) {
      if (value[key] === undefined) continue;
      Object.defineProperty(out, key, {
        value: sortJsonRecursive(value[key]),
        enumerable: true,
        writable: true,
        configurable: true,
      });
    }
    return out;
  }
  if (typeof value === 'number' && Object.is(value, -0)) {
    return 0;
  }
  return value;
}

function canonicalJson(obj) {
  return utf8(`${JSON.stringify(sortJsonRecursive(obj), null, 2)}\n`);
}

// ---------------------------------------------------------------------------
// Canonical Store-only ZIP writer (method 0, lexicographically sorted)
// Supports explicit malformed overrides ONLY for §7 refusal fixtures.
// ---------------------------------------------------------------------------
function buildZip(entries, { sort = true, overrideMethod = null } = {}) {
  const ordered = sort
    ? [...entries].sort((a, b) => Buffer.compare(utf8(a.name), utf8(b.name)))
    : [...entries];

  const localChunks = [];
  const centralChunks = [];
  let offset = 0;

  for (const entry of ordered) {
    const nameBuf = utf8(entry.name);
    const dataBuf = Buffer.isBuffer(entry.data) ? entry.data : utf8(entry.data);
    const method = entry.method ?? overrideMethod ?? 0;
    const crc = crc32(dataBuf);
    const compSize = dataBuf.length;
    const uncompSize = entry.uncompressedSize ?? dataBuf.length;

    // Local File Header (30 bytes + name)
    const lfh = Buffer.alloc(30);
    lfh.writeUInt32LE(0x04034b50, 0);
    lfh.writeUInt16LE(20, 4); // version needed 2.0
    lfh.writeUInt16LE(0x0800, 6); // UTF-8 flag
    lfh.writeUInt16LE(method, 8);
    lfh.writeUInt16LE(0, 10); // mod time (fixed deterministic 0)
    lfh.writeUInt16LE(0x0021, 12); // mod date (1980-01-01)
    lfh.writeUInt32LE(crc, 14);
    lfh.writeUInt32LE(compSize, 18);
    lfh.writeUInt32LE(uncompSize, 22);
    lfh.writeUInt16LE(nameBuf.length, 26);
    lfh.writeUInt16LE(0, 28); // extra len

    localChunks.push(lfh, nameBuf, dataBuf);

    // Central Directory Header (46 bytes + name)
    const cdh = Buffer.alloc(46);
    cdh.writeUInt32LE(0x02014b50, 0);
    cdh.writeUInt16LE(20, 4); // version made by
    cdh.writeUInt16LE(20, 6); // version needed
    cdh.writeUInt16LE(0x0800, 8); // UTF-8 flag
    cdh.writeUInt16LE(method, 10);
    cdh.writeUInt16LE(0, 12);
    cdh.writeUInt16LE(0x0021, 14);
    cdh.writeUInt32LE(crc, 16);
    cdh.writeUInt32LE(compSize, 20);
    cdh.writeUInt32LE(uncompSize, 24);
    cdh.writeUInt16LE(nameBuf.length, 28);
    cdh.writeUInt16LE(0, 30); // extra len
    cdh.writeUInt16LE(0, 32); // comment len
    cdh.writeUInt16LE(0, 34); // disk start
    cdh.writeUInt16LE(0, 36); // internal attrs
    cdh.writeUInt32LE(0, 38); // external attrs
    cdh.writeUInt32LE(offset, 42); // local header offset

    centralChunks.push(cdh, nameBuf);
    offset += lfh.length + nameBuf.length + dataBuf.length;
  }

  const centralDir = Buffer.concat(centralChunks);
  const eocd = Buffer.alloc(22);
  eocd.writeUInt32LE(0x06054b50, 0);
  eocd.writeUInt16LE(0, 4);
  eocd.writeUInt16LE(0, 6);
  eocd.writeUInt16LE(ordered.length, 8);
  eocd.writeUInt16LE(ordered.length, 10);
  eocd.writeUInt32LE(centralDir.length, 12);
  eocd.writeUInt32LE(offset, 16);
  eocd.writeUInt16LE(0, 20);

  return Buffer.concat([...localChunks, centralDir, eocd]);
}

// ---------------------------------------------------------------------------
// Canonical MFR1 binary framing (§4)
// ---------------------------------------------------------------------------
function encodeMfr1(kind, meta, data, { allowNonFinite = false, flags = 0 } = {}) {
  const buf = Buffer.alloc(24 + 4 * (meta.length + data.length));
  buf.write('MFR1', 0, 4, 'ascii');
  buf.writeUInt16LE(1, 4); // version = 1
  buf.writeUInt16LE(flags, 6);
  buf.writeUInt32LE(kind >>> 0, 8);
  buf.writeUInt32LE(meta.length >>> 0, 12);
  buf.writeUInt32LE(data.length >>> 0, 16);
  buf.writeUInt32LE(0, 20); // reserved = 0

  let pos = 24;
  for (const arr of [meta, data]) {
    for (let i = 0; i < arr.length; i++) {
      let v = Math.fround(arr[i]);
      if (!allowNonFinite && !Number.isFinite(v)) {
        throw new Error(`Non-finite float at index ${i}`);
      }
      if (Object.is(v, -0)) v = 0;
      buf.writeFloatLE(v, pos);
      pos += 4;
    }
  }
  return buf;
}

function computeSourceSha256(sourceEntries) {
  // Canonical SHA-256 over sorted path + NUL + byteLength (u64 LE) + bytes
  const sorted = [...sourceEntries].sort((a, b) => Buffer.compare(utf8(a.path), utf8(b.path)));
  const hash = createHash('sha256');
  for (const item of sorted) {
    const pathBuf = utf8(item.path);
    const dataBuf = Buffer.isBuffer(item.data) ? item.data : utf8(item.data);
    const lenBuf = Buffer.alloc(8);
    lenBuf.writeBigUInt64LE(BigInt(dataBuf.length), 0);
    hash.update(pathBuf);
    hash.update(Buffer.from([0]));
    hash.update(lenBuf);
    hash.update(dataBuf);
  }
  return hash.digest('hex');
}

function makeAssetRef(kind, mfr1Bytes, hint) {
  return {
    scheme: 'sha256',
    digest: sha256Hex(mfr1Bytes),
    kind,
    byteLength: mfr1Bytes.length,
    hint,
  };
}

// ---------------------------------------------------------------------------
// Generate all fixtures cleanly
// ---------------------------------------------------------------------------
rmSync(OUT_DIR, { recursive: true, force: true });
mkdirSync(join(OUT_DIR, 'positive'), { recursive: true });
mkdirSync(join(OUT_DIR, 'refusal'), { recursive: true });
mkdirSync(join(OUT_DIR, 'tier3-library'), { recursive: true });

// 1. minimal-effect.mfdevice + minimal-effect.mfstate.json
const effectGraph = {
  nodes: [
    { id: 'in', type: 'input', params: {} },
    { id: 'gain', type: 'gain', params: { gain: 0.75 } },
  ],
  edges: [{ from: 'in', fromPort: 'audio', to: 'gain', toPort: 'audio' }],
  output: 'gain',
};
const effectGraphBytes = canonicalJson(effectGraph);
const effectSource = `export default { kind: 'effect', gain: 0.75 };\n`;
const effectSourceSha = computeSourceSha256([{ path: 'source/device.js', data: effectSource }]);
const effectManifest = {
  format: 'manifold.device',
  schemaVersion: 1,
  deviceId: 'arts.shamanic.fixture.minimal-effect',
  deviceVersion: '1.0.0',
  kind: 'effect',
  name: 'Minimal Fixture Effect',
  vendor: 'Shamanic Arts',
  io: { audioInputs: 2, audioOutputs: 2, midiInputs: 0, midiOutputs: 0 },
  requiredPacks: [],
  graphSha256: sha256Hex(effectGraphBytes),
  source: {
    entry: 'source/device.js',
    sourceSha256: effectSourceSha,
    graphDerivedFromSourceSha256: effectSourceSha,
  },
  extensions: {},
};
const minimalEffectZip = buildZip([
  { name: 'manifest.json', data: canonicalJson(effectManifest) },
  { name: 'graph.json', data: effectGraphBytes },
  { name: 'source/device.js', data: effectSource },
]);
writeFileSync(join(OUT_DIR, 'positive/minimal-effect.mfdevice'), minimalEffectZip);

const minimalEffectState = {
  format: 'manifold.state',
  schemaVersion: 1,
  deviceId: 'arts.shamanic.fixture.minimal-effect',
  deviceVersion: '1.0.0',
  name: 'Unity Trim',
  parameters: { '/gain/gain': 0.5 },
  switches: {},
  modRoutes: [],
  resources: [],
  retainedAssets: [],
  extensions: {},
};
writeFileSync(
  join(OUT_DIR, 'positive/minimal-effect.mfstate.json'),
  canonicalJson(minimalEffectState),
);

// 2. poly-instrument-with-wavetable.mfdevice (tests MFR1 kind=7, -0.0 -> +0.0, sourceSha256)
const wtSamples = [-0.0, 0.5, 1.0, 0.5, 0.0, -0.5, -1.0, -0.5];
const wtMfr1 = encodeMfr1(7, [1, 8], wtSamples);
const wtDigest = sha256Hex(wtMfr1);
// Verify -0.0 canonicalization matches +0.0 byte-for-byte
const wtMfr1PosZero = encodeMfr1(7, [1, 8], [0.0, 0.5, 1.0, 0.5, 0.0, -0.5, -1.0, -0.5]);
if (Buffer.compare(wtMfr1, wtMfr1PosZero) !== 0) {
  throw new Error('-0.0 canonicalization mismatch in MFR1');
}
const synthGraph = {
  nodes: [{ id: 'osc1', type: 'manifold/wavetable-osc', params: { frequency: 220 } }],
  edges: [],
  output: 'osc1',
};
const synthGraphBytes = canonicalJson(synthGraph);
const synthSource = `export default { kind: 'instrument', voices: 4 };\n`;
const synthSourceSha = computeSourceSha256([{ path: 'source/device.js', data: synthSource }]);
const synthManifest = {
  format: 'manifold.device',
  schemaVersion: 1,
  deviceId: 'arts.shamanic.fixture.poly-wt',
  deviceVersion: '1.0.0',
  kind: 'instrument',
  name: 'Poly Wavetable Fixture',
  vendor: 'Shamanic Arts',
  io: { audioInputs: 0, audioOutputs: 2, midiInputs: 1, midiOutputs: 0 },
  requiredPacks: [{ id: 'manifold/synth', minAbi: 1 }],
  graphSha256: sha256Hex(synthGraphBytes),
  source: {
    entry: 'source/device.js',
    sourceSha256: synthSourceSha,
    graphDerivedFromSourceSha256: synthSourceSha,
  },
  extensions: {},
};
writeFileSync(
  join(OUT_DIR, 'positive/poly-instrument-with-wavetable.mfdevice'),
  buildZip([
    { name: 'manifest.json', data: canonicalJson(synthManifest) },
    { name: 'graph.json', data: synthGraphBytes },
    { name: 'source/device.js', data: synthSource },
    { name: `assets/sha256-${wtDigest}.mfr1`, data: wtMfr1 },
  ]),
);

// 3. shared-asset-dedup.mfstate (two slots referencing same sha256 stored once)
const wtRef = makeAssetRef(7, wtMfr1, 'factory/wavetables/sine-8.mfr1');
const dedupState = {
  format: 'manifold.state',
  schemaVersion: 1,
  deviceId: 'arts.shamanic.fixture.poly-wt',
  deviceVersion: '1.0.0',
  name: 'Dual Shared Wavetable',
  parameters: { '/osc1/detune': 0.12 },
  switches: { '/voices/mode': 'poly' },
  modRoutes: [],
  resources: [
    { target: { nodeKey: 'osc1', slot: 0 }, asset: wtRef },
    { target: { nodeKey: 'osc2', slot: 0 }, asset: wtRef },
  ],
  retainedAssets: [],
  extensions: {},
};
writeFileSync(
  join(OUT_DIR, 'positive/shared-asset-dedup.mfstate'),
  buildZip([
    { name: 'state.json', data: canonicalJson(dedupState) },
    { name: `assets/sha256-${wtDigest}.mfr1`, data: wtMfr1 },
  ]),
);

// 4. extensions-roundtrip.mfstate.json
const extState = {
  format: 'manifold.state',
  schemaVersion: 1,
  deviceId: 'arts.shamanic.fixture.minimal-effect',
  deviceVersion: '1.0.0',
  name: 'Extensions Roundtrip',
  parameters: { '/gain/gain': 0.8 },
  switches: {},
  modRoutes: [],
  resources: [],
  retainedAssets: [],
  extensions: {
    'com.rizzdaw.browser': {
      color: '#4ecdc4',
      favorite: true,
      tags: ['clean', 'utility'],
      nested: { rank: 3, note: 'preserve-verbatim' },
    },
    'arts.shamanic.custom': { version: 2, flags: [1, 0, 1] },
  },
};
writeFileSync(join(OUT_DIR, 'positive/extensions-roundtrip.mfstate.json'), canonicalJson(extState));

// 5. relocatable-tier3-asset.mfstate.json + tier3-library asset
const tier3Pcm = encodeMfr1(1, [48000], [0.25, -0.25, 0.5, -0.5]);
const tier3Digest = sha256Hex(tier3Pcm);
writeFileSync(join(OUT_DIR, `tier3-library/sha256-${tier3Digest}.mfr1`), tier3Pcm);
const tier3State = {
  format: 'manifold.state',
  schemaVersion: 1,
  deviceId: 'arts.shamanic.fixture.poly-wt',
  deviceVersion: '1.0.0',
  name: 'Tier3 Relocatable Sample',
  parameters: {},
  switches: {},
  modRoutes: [],
  resources: [
    {
      target: { nodeKey: 'sampler1', slot: 0 },
      asset: makeAssetRef(1, tier3Pcm, 'library/perc/click.mfr1'),
    },
  ],
  retainedAssets: [],
  extensions: {},
};
writeFileSync(
  join(OUT_DIR, 'positive/relocatable-tier3-asset.mfstate.json'),
  canonicalJson(tier3State),
);

// 6. retained-extension-assets.mfstate (retainedAssets liveness root + graph-scope MORPH_BANK)
const retainedTake = encodeMfr1(1, [48000], [0.1, 0.1, 0.2, 0.2, -0.1, -0.1]);
const retainedDigest = sha256Hex(retainedTake);
const morphBank = encodeMfr1(13, [2, 2, 0, 0, 14, 1, 0, 0, 0, 1, 0, 0, 0, 1], [0.2, 0.2, 0.8, 0.8]);
const morphDigest = sha256Hex(morphBank);
const retainedState = {
  format: 'manifold.state',
  schemaVersion: 1,
  deviceId: 'arts.shamanic.fixture.poly-wt',
  deviceVersion: '1.0.0',
  name: 'Voronoi Retained Take',
  parameters: {},
  switches: {},
  modRoutes: [],
  resources: [
    {
      target: { scope: 'graph', slot: 0 },
      asset: makeAssetRef(13, morphBank, 'session/morph-bank.mfr1'),
    },
  ],
  retainedAssets: [makeAssetRef(1, retainedTake, 'session/takes/unmounted-site.mfr1')],
  extensions: {
    'arts.shamanic.m01': {
      unmountedSiteDigests: [retainedDigest],
    },
  },
};
writeFileSync(
  join(OUT_DIR, 'positive/retained-extension-assets.mfstate'),
  buildZip([
    { name: 'state.json', data: canonicalJson(retainedState) },
    { name: `assets/sha256-${morphDigest}.mfr1`, data: morphBank },
    { name: `assets/sha256-${retainedDigest}.mfr1`, data: retainedTake },
  ]),
);

// ---------------------------------------------------------------------------
// 8 Refusal Fixtures (§7)
// ---------------------------------------------------------------------------
// R1: bad-zip-deflate.mfdevice -> UNSUPPORTED_COMPRESSION
writeFileSync(
  join(OUT_DIR, 'refusal/bad-zip-deflate.mfdevice'),
  buildZip(
    [
      { name: 'manifest.json', data: canonicalJson(effectManifest), method: 8 },
      { name: 'graph.json', data: effectGraphBytes, method: 0 },
    ],
    { sort: true },
  ),
);

// R2: bad-zip-traversal.mfdevice -> INVALID_ENTRY_PATH
writeFileSync(
  join(OUT_DIR, 'refusal/bad-zip-traversal.mfdevice'),
  buildZip(
    [
      { name: '../escape.json', data: utf8('{}') },
      { name: 'manifest.json', data: canonicalJson(effectManifest) },
      { name: 'graph.json', data: effectGraphBytes },
    ],
    { sort: false },
  ),
);

// R3: bad-zip-duplicate.mfdevice -> DUPLICATE_ENTRY
writeFileSync(
  join(OUT_DIR, 'refusal/bad-zip-duplicate.mfdevice'),
  buildZip(
    [
      { name: 'graph.json', data: effectGraphBytes },
      { name: 'manifest.json', data: canonicalJson(effectManifest) },
      { name: 'manifest.json', data: canonicalJson(effectManifest) },
    ],
    { sort: false },
  ),
);

// R4: bad-mfr1-digest-mismatch.mfstate.json -> DIGEST_MISMATCH
const badDigestKey = 'ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff';
writeFileSync(
  join(OUT_DIR, 'refusal/bad-mfr1-digest-mismatch.mfstate.json'),
  canonicalJson({
    format: 'manifold.state',
    schemaVersion: 1,
    deviceId: 'arts.shamanic.fixture.poly-wt',
    deviceVersion: '1.0.0',
    name: 'Bad Digest',
    parameters: {},
    switches: {},
    modRoutes: [],
    resources: [
      {
        target: { nodeKey: 'osc1', slot: 0 },
        asset: {
          scheme: 'sha256',
          digest: badDigestKey,
          kind: 7,
          byteLength: wtMfr1.length,
          hint: 'tampered.mfr1',
        },
      },
    ],
    retainedAssets: [],
    inlineAssets: {
      [badDigestKey]: {
        format: 'mfr1-base64',
        bytes: wtMfr1.toString('base64'),
      },
    },
    extensions: {},
  }),
);

// R5: bad-mfr1-nonfinite.mfr1 -> NON_FINITE_DATA
writeFileSync(
  join(OUT_DIR, 'refusal/bad-mfr1-nonfinite.mfr1'),
  encodeMfr1(7, [1, 4], [0.0, Number.NaN, 0.5, Number.POSITIVE_INFINITY], {
    allowNonFinite: true,
  }),
);

// R6: bad-dangling-asset-ref.mfstate.json -> MISSING_ASSET
writeFileSync(
  join(OUT_DIR, 'refusal/bad-dangling-asset-ref.mfstate.json'),
  canonicalJson({
    format: 'manifold.state',
    schemaVersion: 1,
    deviceId: 'arts.shamanic.fixture.poly-wt',
    deviceVersion: '1.0.0',
    name: 'Dangling Asset',
    parameters: {},
    switches: {},
    modRoutes: [],
    resources: [
      {
        target: { nodeKey: 'osc1', slot: 0 },
        asset: {
          scheme: 'sha256',
          digest: 'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa',
          kind: 7,
          byteLength: 56,
          hint: 'missing/never-existed.mfr1',
        },
      },
    ],
    retainedAssets: [],
    extensions: {},
  }),
);

// R7: bad-device-id-mismatch.mfstate.json -> DEVICE_ID_MISMATCH
writeFileSync(
  join(OUT_DIR, 'refusal/bad-device-id-mismatch.mfstate.json'),
  canonicalJson({
    format: 'manifold.state',
    schemaVersion: 1,
    deviceId: 'arts.shamanic.fixture.some-other-device',
    deviceVersion: '1.0.0',
    name: 'Wrong Device State',
    parameters: { '/gain/gain': 0.5 },
    switches: {},
    modRoutes: [],
    resources: [],
    retainedAssets: [],
    extensions: {},
  }),
);

// R8: bad-kind-mismatch.mfdevice -> KIND_MISMATCH (instrument loaded into strict effect slot)
writeFileSync(
  join(OUT_DIR, 'refusal/bad-kind-mismatch.mfdevice'),
  buildZip([
    { name: 'manifest.json', data: canonicalJson(synthManifest) },
    { name: 'graph.json', data: synthGraphBytes },
  ]),
);

// Master index with expected digests and refusal error codes for JS & Rust runners
const index = {
  schemaVersion: 1,
  spec: 'docs/spec/device-and-state-v1.md',
  digests: {
    wavetableMfr1: wtDigest,
    tier3PcmMfr1: tier3Digest,
    retainedTakeMfr1: retainedDigest,
    morphBankMfr1: morphDigest,
    effectGraphSha256: effectManifest.graphSha256,
    effectSourceSha256: effectSourceSha,
    synthGraphSha256: synthManifest.graphSha256,
    synthSourceSha256: synthSourceSha,
  },
  refusals: {
    'refusal/bad-zip-deflate.mfdevice': 'UNSUPPORTED_COMPRESSION',
    'refusal/bad-zip-traversal.mfdevice': 'INVALID_ENTRY_PATH',
    'refusal/bad-zip-duplicate.mfdevice': 'DUPLICATE_ENTRY',
    'refusal/bad-mfr1-digest-mismatch.mfstate.json': 'DIGEST_MISMATCH',
    'refusal/bad-mfr1-nonfinite.mfr1': 'NON_FINITE_DATA',
    'refusal/bad-dangling-asset-ref.mfstate.json': 'MISSING_ASSET',
    'refusal/bad-device-id-mismatch.mfstate.json': 'DEVICE_ID_MISMATCH',
    'refusal/bad-kind-mismatch.mfdevice': 'KIND_MISMATCH',
  },
};
writeFileSync(join(OUT_DIR, 'index.json'), canonicalJson(index));
console.log(`Generated device-and-state-v1 conformance fixtures in ${OUT_DIR}`);
