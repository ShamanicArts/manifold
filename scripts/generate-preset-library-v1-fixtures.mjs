#!/usr/bin/env node
/**
 * Deterministic generator for Layer 2 (`preset-library-v1`) shared cross-runtime
 * conformance fixtures under `tests/fixtures/preset-library-v1/`.
 */
import { createHash } from 'node:crypto';
import { mkdirSync, rmSync, writeFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

import {
  DeviceContainer,
  StateSnapshot,
  encodeMfr1,
  encodeStoreZip,
} from '../packages/manifold/device-state-v1.js';
import {
  PresetBank,
  UserAnnotations,
  forkToUser,
} from '../packages/manifold/preset-library-v1.js';

const __dirname = dirname(fileURLToPath(import.meta.url));
const OUT_DIR = resolve(__dirname, '../tests/fixtures/preset-library-v1');
const DEVICE_ID = 'arts.shamanic.fixture.polysynth';
const BANK_ID = 'arts.shamanic.fixture.expansion-vol1';

function sha256(buf) {
  return createHash('sha256').update(buf).digest('hex');
}

function encodeMapZip(map) {
  return encodeStoreZip([...map.entries()].map(([name, data]) => ({ name, data })));
}

function makeRawStoreZipWithDeflateBit(entries) {
  const zip = new Uint8Array(encodeMapZip(entries));
  // Patch compression method from 0 -> 8 in Local File Header (offset 8..10)
  // and Central Directory Header (scan for PK\x01\x02 signature, method at +10..+12).
  zip[8] = 8;
  zip[9] = 0;
  for (let i = 0; i + 12 < zip.length; i++) {
    if (zip[i] === 0x50 && zip[i + 1] === 0x4b && zip[i + 2] === 0x01 && zip[i + 3] === 0x02) {
      zip[i + 10] = 8;
      zip[i + 11] = 0;
      break;
    }
  }
  return zip;
}

async function main() {
  rmSync(OUT_DIR, { recursive: true, force: true });
  mkdirSync(OUT_DIR, { recursive: true });

  // Shared canonical MFR1 wavetable asset (kind = 7 WAVETABLE, 16 samples).
  const wtSamples = new Float32Array(16);
  for (let i = 0; i < 16; i++) {
    wtSamples[i] = Math.sin((2 * Math.PI * i) / 16) * 0.75;
  }
  const wt = await encodeMfr1({ kind: 7, meta: new Float32Array([16]), data: wtSamples });
  const wtRef = {
    scheme: 'sha256',
    digest: wt.digest,
    kind: 7,
    byteLength: wt.bytes.byteLength,
    hint: 'factory/wavetables/warm-sine.mfr1',
  };

  // Helper to build a Layer 1 StateSnapshot with Layer 2 metadata under extensions["manifold.preset"].
  async function makePresetState({ presetId, name, category, tags, cutoff, origin, soundpackId }) {
    return StateSnapshot.fromJson({
      format: 'manifold.state',
      schemaVersion: 1,
      deviceId: DEVICE_ID,
      deviceVersion: '1.0.0',
      name,
      parameters: { '/filter/cutoff': cutoff, '/osc/detune': 0.12 },
      switches: { '/voices/mode': 'poly' },
      modRoutes: [],
      resources: [
        {
          target: { nodeKey: 'osc1', slot: 0 },
          asset: wtRef,
        },
      ],
      retainedAssets: [],
      extensions: {
        'manifold.preset': {
          presetId,
          name,
          creators: ['Lucas Shamanic'],
          description: `${name} reference patch`,
          category,
          tags,
          ...(soundpackId ? { soundpackId } : {}),
          origin,
          flags: [origin],
          createdAt: '2026-12-27T00:00:00Z',
          modifiedAt: '2026-12-27T00:00:00Z',
        },
      },
    });
  }

  const stateBytes = (s) => new TextEncoder().encode(s.toJson());

  // 1. Positive: `embedded-factory.mfdevice` (Tier 1 embedded presets/ + shared assets/).
  const graphBytes = new TextEncoder().encode(
    `${JSON.stringify({ nodes: [{ id: 1, kind: 'Output' }], connections: [] }, null, 2)}\n`,
  );
  const embeddedPreset1 = await makePresetState({
    presetId: `${DEVICE_ID}/factory-init`,
    name: 'Factory Init',
    category: 'Init',
    tags: ['analog', 'poly'],
    cutoff: 1800,
    origin: 'factory',
    soundpackId: null,
  });
  const embeddedIndexBytes = new TextEncoder().encode(
    `${JSON.stringify(
      {
        presets: [
          {
            presetId: `${DEVICE_ID}/factory-init`,
            path: 'presets/001-factory-init.mfstate.json',
            meta: embeddedPreset1.extensions['manifold.preset'],
          },
        ],
      },
      null,
      2,
    )}\n`,
  );
  const deviceManifestBytes = new TextEncoder().encode(
    `${JSON.stringify(
      {
        format: 'manifold.device',
        schemaVersion: 1,
        deviceId: DEVICE_ID,
        deviceVersion: '1.0.0',
        kind: 'instrument',
        name: 'Fixture Polysynth',
        vendor: 'Shamanic Arts',
        io: { audioInputs: 0, audioOutputs: 2, midiInputs: 1, midiOutputs: 0 },
        requiredPacks: [{ id: 'manifold/synth', minAbi: 1 }],
        graphSha256: sha256(graphBytes),
        extensions: {},
      },
      null,
      2,
    )}\n`,
  );
  const embeddedDeviceBytes = encodeMapZip(
    new Map([
      ['manifest.json', deviceManifestBytes],
      ['graph.json', graphBytes],
      [`assets/sha256-${wt.digest}.mfr1`, wt.bytes],
      ['presets/index.json', embeddedIndexBytes],
      ['presets/001-factory-init.mfstate.json', stateBytes(embeddedPreset1)],
    ]),
  );
  // Sanity-check via Layer 1 DeviceContainer parser.
  await DeviceContainer.fromZipBytes(embeddedDeviceBytes, { expectedKind: 'instrument' });

  // 2. Positive: `expansion-vol1.mfbank` (3 presets sharing 1 deduplicated MFR1 asset).
  const p1 = await makePresetState({
    presetId: `${BANK_ID}/warm-brass`,
    name: 'Warm Brass Lead',
    category: 'Brass',
    tags: ['analog', 'warm'],
    cutoff: 1450,
    origin: 'expansion',
    soundpackId: BANK_ID,
  });
  const p2 = await makePresetState({
    presetId: `${BANK_ID}/deep-sub`,
    name: 'Deep Sub Bass',
    category: 'Bass',
    tags: ['dark', 'mono'],
    cutoff: 240,
    origin: 'expansion',
    soundpackId: BANK_ID,
  });
  const p3 = await makePresetState({
    presetId: `${BANK_ID}/glass-pad`,
    name: 'Glass Pad',
    category: 'Pad',
    tags: ['bright', 'evolving', 'wide'],
    cutoff: 4200,
    origin: 'expansion',
    soundpackId: BANK_ID,
  });
  const bank = await PresetBank.build(
    {
      bankId: BANK_ID,
      bankVersion: '1.0.0',
      name: 'Expansion Vol. 1',
      vendor: 'Shamanic Arts',
      description: 'Three patches sharing one deduplicated wavetable.',
      targetDeviceIds: [DEVICE_ID],
      origin: 'expansion',
      presets: [
        {
          presetId: `${BANK_ID}/warm-brass`,
          path: 'presets/001-warm-brass.mfstate.json',
          deviceId: DEVICE_ID,
          meta: p1.extensions['manifold.preset'],
        },
        {
          presetId: `${BANK_ID}/deep-sub`,
          path: 'presets/002-deep-sub.mfstate.json',
          deviceId: DEVICE_ID,
          meta: p2.extensions['manifold.preset'],
        },
        {
          presetId: `${BANK_ID}/glass-pad`,
          path: 'presets/003-glass-pad.mfstate.json',
          deviceId: DEVICE_ID,
          meta: p3.extensions['manifold.preset'],
        },
      ],
      extensions: {},
    },
    new Map([
      ['presets/001-warm-brass.mfstate.json', p1],
      ['presets/002-deep-sub.mfstate.json', p2],
      ['presets/003-glass-pad.mfstate.json', p3],
    ]),
    new Map([[wt.digest, wt.bytes]]),
  );
  const bankBytes = bank.toZipBytes();

  // 3. Positive: White-labeled `.acme-bank` & `.acme-patch` (identical canonical bytes).
  const whiteLabeledBankBytes = new Uint8Array(bankBytes);
  const whiteLabeledPatchBytes = stateBytes(p1);

  // 4. Positive: `annotations-overlay.json` (UserAnnotations attaching ★ + tags to read-only tiers).
  const annotations = new UserAnnotations({
    entries: {
      [UserAnnotations.key(DEVICE_ID, `${DEVICE_ID}/factory-init`)]: {
        favorite: true,
        userTags: ['starter'],
        rating: 4,
        color: '#f5a623',
        lastUsedAt: '2026-12-27T23:00:00Z',
      },
      [UserAnnotations.key(DEVICE_ID, `${BANK_ID}/warm-brass`)]: {
        favorite: true,
        userTags: ['live-set', 'opener'],
        rating: 5,
        color: null,
        lastUsedAt: '2026-12-27T23:30:00Z',
      },
    },
  });
  const annotationsBytes = annotations.toCanonicalJSONBytes();

  // 5. Positive: `factory-fork-save.mfstate.json` (Tier 3 forked User preset with `derivedFrom`).
  const forked = await forkToUser(p1, {
    sourcePresetId: `${BANK_ID}/warm-brass`,
    sourceBankId: BANK_ID,
    newPresetId: 'user/warm-brass-live-tweak',
    newName: 'Warm Brass (Live Tweak)',
    timestampIso: '2026-12-27T23:40:00Z',
  });
  const forkedBytes = stateBytes(forked);

  // --- Refusal Fixtures ---
  // R1: Duplicate presetId inside one bank -> DUPLICATE_PRESET_ID
  const dupManifestBytes = new TextEncoder().encode(
    `${JSON.stringify(
      {
        format: 'manifold.bank',
        schemaVersion: 1,
        bankId: 'arts.shamanic.bad.dup',
        targetDeviceIds: [DEVICE_ID],
        origin: 'factory',
        presets: [
          {
            presetId: 'dup/one',
            path: 'presets/a.mfstate.json',
            deviceId: DEVICE_ID,
            meta: { name: 'A' },
          },
          {
            presetId: 'dup/one',
            path: 'presets/b.mfstate.json',
            deviceId: DEVICE_ID,
            meta: { name: 'B' },
          },
        ],
        extensions: {},
      },
      null,
      2,
    )}\n`,
  );
  const badDupBank = encodeMapZip(
    new Map([
      ['manifest.json', dupManifestBytes],
      ['presets/a.mfstate.json', stateBytes(p1)],
      ['presets/b.mfstate.json', stateBytes(p2)],
    ]),
  );

  // R2: Manifest references missing preset file -> MISSING_PRESET_ENTRY
  const missingManifestBytes = new TextEncoder().encode(
    `${JSON.stringify(
      {
        format: 'manifold.bank',
        schemaVersion: 1,
        bankId: 'arts.shamanic.bad.missing',
        targetDeviceIds: [DEVICE_ID],
        origin: 'factory',
        presets: [
          {
            presetId: 'missing/one',
            path: 'presets/does-not-exist.mfstate.json',
            deviceId: DEVICE_ID,
            meta: { name: 'Ghost' },
          },
        ],
        extensions: {},
      },
      null,
      2,
    )}\n`,
  );
  const badMissingBank = encodeMapZip(new Map([['manifest.json', missingManifestBytes]]));

  // R3: Compressed ZIP entry (method 8) -> UNSUPPORTED_COMPRESSION
  const badDeflateBank = makeRawStoreZipWithDeflateBit(bank.entries);

  // R4: Traversal path in manifest presets[].path -> INVALID_ENTRY_PATH
  const traversalManifestBytes = new TextEncoder().encode(
    `${JSON.stringify(
      {
        format: 'manifold.bank',
        schemaVersion: 1,
        bankId: 'arts.shamanic.bad.traversal',
        targetDeviceIds: [DEVICE_ID],
        origin: 'factory',
        presets: [
          {
            presetId: 'bad/escape',
            path: 'presets/../escape.mfstate.json',
            deviceId: DEVICE_ID,
            meta: { name: 'Escape' },
          },
        ],
        extensions: {},
      },
      null,
      2,
    )}\n`,
  );
  const badTraversalBank = encodeMapZip(new Map([['manifest.json', traversalManifestBytes]]));

  // R5: Preset deviceId not listed in targetDeviceIds -> DEVICE_ID_MISMATCH
  const mismatchManifestBytes = new TextEncoder().encode(
    `${JSON.stringify(
      {
        format: 'manifold.bank',
        schemaVersion: 1,
        bankId: 'arts.shamanic.bad.mismatch',
        targetDeviceIds: ['arts.shamanic.other.device'],
        origin: 'factory',
        presets: [
          {
            presetId: 'bad/wrong-dev',
            path: 'presets/001.mfstate.json',
            deviceId: DEVICE_ID,
            meta: { name: 'Wrong Device' },
          },
        ],
        extensions: {},
      },
      null,
      2,
    )}\n`,
  );
  const badDeviceMismatchBank = encodeMapZip(
    new Map([
      ['manifest.json', mismatchManifestBytes],
      ['presets/001.mfstate.json', stateBytes(p1)],
    ]),
  );

  const files = [
    ['embedded-factory.mfdevice', embeddedDeviceBytes],
    ['expansion-vol1.mfbank', bankBytes],
    ['white-labeled.acme-bank', whiteLabeledBankBytes],
    ['white-labeled.acme-patch', whiteLabeledPatchBytes],
    ['annotations-overlay.json', annotationsBytes],
    ['factory-fork-save.mfstate.json', forkedBytes],
    ['bad-bank-duplicate-preset-id.mfbank', badDupBank],
    ['bad-bank-missing-entry.mfbank', badMissingBank],
    ['bad-bank-deflate.mfbank', badDeflateBank],
    ['bad-bank-traversal.mfbank', badTraversalBank],
    ['bad-bank-device-mismatch.mfbank', badDeviceMismatchBank],
  ];

  const checksums = {};
  for (const [name, data] of files) {
    writeFileSync(resolve(OUT_DIR, name), data);
    checksums[name] = sha256(data);
  }

  const index = {
    format: 'manifold.preset-library-v1.fixtures',
    schemaVersion: 1,
    deviceId: DEVICE_ID,
    bankId: BANK_ID,
    sharedWavetableDigest: wt.digest,
    positive: [
      'embedded-factory.mfdevice',
      'expansion-vol1.mfbank',
      'white-labeled.acme-bank',
      'white-labeled.acme-patch',
      'annotations-overlay.json',
      'factory-fork-save.mfstate.json',
    ],
    refusals: [
      { file: 'bad-bank-duplicate-preset-id.mfbank', expectedCode: 'DUPLICATE_PRESET_ID' },
      { file: 'bad-bank-missing-entry.mfbank', expectedCode: 'MISSING_PRESET_ENTRY' },
      { file: 'bad-bank-deflate.mfbank', expectedCode: 'UNSUPPORTED_COMPRESSION' },
      { file: 'bad-bank-traversal.mfbank', expectedCode: 'INVALID_ENTRY_PATH' },
      { file: 'bad-bank-device-mismatch.mfbank', expectedCode: 'DEVICE_ID_MISMATCH' },
    ],
    checksums,
  };
  writeFileSync(resolve(OUT_DIR, 'index.json'), `${JSON.stringify(index, null, 2)}\n`);
  console.log(`Generated ${files.length} preset-library-v1 fixtures in ${OUT_DIR}`);
}

main().catch((err) => {
  console.error(err);
  process.exit(1);
});
