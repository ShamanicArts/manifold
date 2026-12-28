import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

import {
  DeviceContainer,
  OpenPolicy,
  StateSnapshot,
} from '../../packages/manifold/device-state-v1.js';
import {
  CLAP_FLAG_IS_FACTORY_CONTENT,
  CLAP_FLAG_IS_FAVORITE,
  PresetBank,
  PresetLibrary,
  PresetLibraryError,
  PresetTier,
  UserAnnotations,
  createFileBranding,
  forkToUser,
  matchesBrandingFilename,
  sniffFormat,
  toClapDiscoveryMetadata,
} from '../../packages/manifold/preset-library-v1.js';

const __dirname = dirname(fileURLToPath(import.meta.url));
const FIXTURES = resolve(__dirname, '../../tests/fixtures/preset-library-v1');

function readFixture(name) {
  return new Uint8Array(readFileSync(resolve(FIXTURES, name)));
}

test('preset-library-v1 positive fixtures, 3-tier merge, white-labeling, and CLAP mapping', async () => {
  const index = JSON.parse(readFileSync(resolve(FIXTURES, 'index.json'), 'utf8'));
  const deviceId = index.deviceId;
  const bankId = index.bankId;

  // Content sniffing ignores extensions (white-labeled .acme-bank & .acme-patch).
  const deviceBytes = readFixture('embedded-factory.mfdevice');
  const bankBytes = readFixture('expansion-vol1.mfbank');
  const whiteBankBytes = readFixture('white-labeled.acme-bank');
  const whitePatchBytes = readFixture('white-labeled.acme-patch');
  const annotationsBytes = readFixture('annotations-overlay.json');
  const forkBytes = readFixture('factory-fork-save.mfstate.json');

  assert.equal(sniffFormat(deviceBytes), 'device-container');
  assert.equal(sniffFormat(bankBytes), 'preset-bank');
  assert.equal(sniffFormat(whiteBankBytes), 'preset-bank');
  assert.equal(sniffFormat(whitePatchBytes), 'state-json');
  assert.equal(sniffFormat(annotationsBytes), 'user-annotations');
  assert.equal(sniffFormat(forkBytes), 'state-json');

  // Configurable white-label branding matches custom AND canonical .mf* extensions.
  const acmeBranding = createFileBranding({
    bankExt: '.acme-bank',
    stateExt: '.acme-patch',
    vendorNamespace: 'com.acme',
  });
  assert.equal(matchesBrandingFilename('pads.acme-bank', 'bank', acmeBranding, true), true);
  assert.equal(matchesBrandingFilename('pads.mfbank', 'bank', acmeBranding, true), true);
  assert.equal(matchesBrandingFilename('pads.mfbank', 'bank', acmeBranding, false), false);

  // O(1) manifest-only scan matches full validated bank parse + byte-exact ZIP round-trip.
  const manifestOnly = PresetBank.readManifestOnly(whiteBankBytes);
  assert.equal(manifestOnly.presets.length, 3);
  const bank = await PresetBank.fromZipBytes(whiteBankBytes);
  assert.deepEqual(bank.toZipBytes(), bankBytes);

  // Deduplicated MFR1 wavetable stored exactly once across all 3 presets in the bank.
  const assetKeys = [...bank.entries.keys()].filter((k) => k.startsWith('assets/'));
  assert.deepEqual(assetKeys, [`assets/sha256-${index.sharedWavetableDigest}.mfr1`]);

  // Mount Option C 3-tier library: Tier 1 embedded device -> Tier 2 bank -> Tier 3 user fork + annotations.
  const device = await DeviceContainer.fromZipBytes(deviceBytes, { expectedKind: 'instrument' });
  const annotations = UserAnnotations.fromJSONBytes(annotationsBytes);
  assert.deepEqual(annotations.toCanonicalJSONBytes(), annotationsBytes);
  const forkedState = await StateSnapshot.fromJson(new TextDecoder().decode(forkBytes));
  forkedState.validateForDevice(deviceId, { strict: true });

  const library = new PresetLibrary(acmeBranding);
  assert.equal(await library.mountEmbeddedDevice(device), 1);
  library.mountBank(bank);
  library.saveUserPreset('user/warm-brass-live-tweak.acme-patch', forkedState);
  library.setAnnotations(annotations);

  const list = library.listForDevice(deviceId);
  assert.equal(list.length, 5);
  assert.deepEqual(
    list.map((e) => e.tier),
    [
      PresetTier.EmbeddedFactory,
      PresetTier.ExternalBank,
      PresetTier.ExternalBank,
      PresetTier.ExternalBank,
      PresetTier.UserLibrary,
    ],
  );

  // Read-only factory & expansion guard rejects in-place overwrite.
  assert.throws(
    () => library.tryOverwriteEntry(list[0], forkedState),
    (err) => err instanceof PresetLibraryError && err.code === 'READ_ONLY_PRESET',
  );
  assert.throws(
    () => library.tryOverwriteEntry(list[1], forkedState),
    (err) => err instanceof PresetLibraryError && err.code === 'READ_ONLY_PRESET',
  );

  // Annotations overlay attaches ★ favorite & userTags onto read-only Tier 1 & Tier 2 entries.
  assert.equal(list[0].annotation?.favorite, true);
  assert.deepEqual(list[1].annotation?.userTags, ['live-set', 'opener']);

  // CLAP preset-discovery 1:1 projection reflects flags, features, creators, soundpackId.
  const clap = toClapDiscoveryMetadata(list[1].meta, deviceId, list[1].annotation?.favorite);
  assert.equal(clap.pluginAbi, 'clap');
  assert.equal(clap.pluginId, deviceId);
  assert.equal(clap.soundpackId, bankId);
  assert.equal(
    clap.flags & (CLAP_FLAG_IS_FACTORY_CONTENT | CLAP_FLAG_IS_FAVORITE),
    CLAP_FLAG_IS_FACTORY_CONTENT | CLAP_FLAG_IS_FAVORITE,
  );
  assert.deepEqual(clap.features, ['Brass', 'analog', 'warm']);

  // Tier 1 embedded & Tier 2 bank presets resolve their deduplicated MFR1 wavetable strictly.
  for (const entry of list) {
    const { resolution } = await library.loadWithAssets(entry, { policy: OpenPolicy.Strict });
    assert.equal(resolution.missing.length, 0);
    assert.equal(resolution.resolved.length, 1);
    assert.equal(resolution.resolved[0].digest, index.sharedWavetableDigest);
  }

  // Forking from factory produces byte-exact match against the canonical fork fixture.
  const rawWarmBrass = await bank.loadPreset(`${bankId}/warm-brass`);
  const reforked = await forkToUser(rawWarmBrass, {
    sourcePresetId: `${bankId}/warm-brass`,
    sourceBankId: bankId,
    newPresetId: 'user/warm-brass-live-tweak',
    newName: 'Warm Brass (Live Tweak)',
    timestampIso: '2026-12-27T23:40:00Z',
  });
  assert.deepEqual(new TextEncoder().encode(reforked.toJson()), forkBytes);
});

test('preset-library-v1 refusal fixtures fail with exact canonical error codes', async () => {
  const index = JSON.parse(readFileSync(resolve(FIXTURES, 'index.json'), 'utf8'));
  for (const item of index.refusals) {
    const bytes = readFixture(item.file);
    await assert.rejects(
      async () => PresetBank.fromZipBytes(bytes),
      (err) => err instanceof PresetLibraryError && err.code === item.expectedCode,
      `expected ${item.file} to fail with ${item.expectedCode}`,
    );
  }
});
