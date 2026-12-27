import test from 'node:test';
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { readFileSync, readdirSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import * as rootPkg from '../../packages/manifold/index.js';
import {
  DeviceContainer,
  StateSnapshot,
  MemoryAssetResolver,
  OpenPolicy,
  decodeStoreZip,
  encodeStoreZip,
  decodeMfr1,
  encodeMfr1,
  collectLivenessDigests,
} from '../../packages/manifold/device-state-v1.js';

const FIXTURES_DIR = fileURLToPath(
  new URL('../../tests/fixtures/device-and-state-v1/', import.meta.url),
);

function loadIndex() {
  return JSON.parse(readFileSync(join(FIXTURES_DIR, 'index.json'), 'utf8'));
}

async function loadTier3Resolver() {
  const resolver = new MemoryAssetResolver();
  const dir = join(FIXTURES_DIR, 'tier3-library');
  for (const name of readdirSync(dir)) {
    if (name.endsWith('.mfr1')) {
      await resolver.insertMfr1Bytes(readFileSync(join(dir, name)));
    }
  }
  return resolver;
}

test('Layer 1 positive fixtures and SHA-256 digests match index.json identically', async () => {
  const index = loadIndex();
  const { digests } = index;

  // 1. minimal-effect.mfdevice + minimal-effect.mfstate.json (byte-exact canonical JSON & ZIP)
  const effBytes = readFileSync(join(FIXTURES_DIR, 'positive/minimal-effect.mfdevice'));
  const eff = await DeviceContainer.fromZipBytes(effBytes, { expectedKind: 'effect' });
  assert.equal(eff.manifest.deviceId, 'arts.shamanic.fixture.minimal-effect');
  assert.equal(eff.manifest.kind, 'effect');
  assert.equal(eff.manifest.graphSha256, digests.effectGraphSha256);
  assert.equal(eff.sourceInSync, true);

  const rtBytes = await eff.toZipBytes();
  assert.equal(Buffer.compare(Buffer.from(rtBytes), effBytes), 0);

  const effStateRaw = readFileSync(join(FIXTURES_DIR, 'positive/minimal-effect.mfstate.json'), 'utf8');
  const effState = await StateSnapshot.fromJson(effStateRaw);
  effState.validateForDevice(eff.manifest.deviceId, { strict: true });
  assert.equal(effState.parameters['/gain/gain'], 0.5);
  assert.equal(effState.toJson(), effStateRaw);

  // 2. poly-instrument-with-wavetable.mfdevice + MFR1 -0.0 -> +0.0 canonicalization
  const polyBytes = readFileSync(
    join(FIXTURES_DIR, 'positive/poly-instrument-with-wavetable.mfdevice'),
  );
  const poly = await DeviceContainer.fromZipBytes(polyBytes, { expectedKind: 'instrument' });
  assert.equal(poly.manifest.kind, 'instrument');
  assert.equal(poly.sourceInSync, true);

  const wtBytes = poly.embeddedAsset(digests.wavetableMfr1);
  assert.ok(wtBytes, 'wavetable asset must be embedded in archive');
  const wt = decodeMfr1(wtBytes);
  assert.equal(wt.kind, 7);
  assert.deepEqual(Array.from(wt.meta), [1, 8]);
  assert.equal(wt.data.length, 8);

  const encodedNegZero = await encodeMfr1({
    kind: 7,
    meta: [1, 8],
    data: [-0.0, 0.5, 1.0, 0.5, 0.0, -0.5, -1.0, -0.5],
  });
  assert.equal(encodedNegZero.digest, digests.wavetableMfr1);

  // 3. shared-asset-dedup.mfstate
  const dedupBytes = readFileSync(join(FIXTURES_DIR, 'positive/shared-asset-dedup.mfstate'));
  const { state: dedupState, assets: dedupAssets } = await StateSnapshot.fromZipBytes(dedupBytes);
  assert.equal(dedupState.resources.length, 2);
  assert.equal(dedupAssets.size, 1, 'shared digest stored once in archive');
  const dedupResolved = await dedupState.resolveAssets({
    policy: OpenPolicy.Strict,
    resolvers: [dedupAssets],
  });
  assert.equal(dedupResolved.resolved.length, 2);
  assert.equal(dedupResolved.missing.length, 0);
  assert.equal(
    dedupResolved.resolved[0].bytes,
    dedupResolved.resolved[1].bytes,
    'duplicate references to same digest must share one Uint8Array',
  );

  // 4. extensions-roundtrip.mfstate.json (byte-exact canonical JSON)
  const extRaw = readFileSync(join(FIXTURES_DIR, 'positive/extensions-roundtrip.mfstate.json'), 'utf8');
  const extState = await StateSnapshot.fromJson(extRaw);
  assert.equal(extState.toJson(), extRaw);

  // 5. relocatable-tier3-asset.mfstate.json
  const t3Raw = readFileSync(
    join(FIXTURES_DIR, 'positive/relocatable-tier3-asset.mfstate.json'),
    'utf8',
  );
  const t3State = await StateSnapshot.fromJson(t3Raw);
  assert.equal(t3State.toJson(), t3Raw);
  const tier3 = await loadTier3Resolver();
  const t3Res = await t3State.resolveAssets({
    policy: OpenPolicy.Strict,
    resolvers: [tier3],
  });
  assert.equal(t3Res.resolved.length, 1);
  assert.equal(t3Res.resolved[0].digest, digests.tier3PcmMfr1);

  // 6. retained-extension-assets.mfstate (open -> toZipBytes -> reopen Strict byte-exact)
  const retBytes = readFileSync(
    join(FIXTURES_DIR, 'positive/retained-extension-assets.mfstate'),
  );
  const { state: retState, assets: retAssets } = await StateSnapshot.fromZipBytes(retBytes);
  const liveness = collectLivenessDigests(retState);
  assert.ok(liveness.has(digests.morphBankMfr1));
  assert.ok(liveness.has(digests.retainedTakeMfr1));
  assert.equal(liveness.size, 2);

  const rebundled = await retState.toZipBytes({ resolvers: [retAssets] });
  assert.equal(
    Buffer.compare(Buffer.from(rebundled), retBytes),
    0,
    'open -> toZipBytes must preserve every liveness-root asset byte-for-byte',
  );
  const { state: reopenedState, assets: reopenedAssets } = await StateSnapshot.fromZipBytes(
    rebundled,
  );
  const retRes = await reopenedState.resolveAssets({
    policy: OpenPolicy.Strict,
    resolvers: [reopenedAssets],
  });
  assert.equal(retRes.missing.length, 0);
  assert.equal(retRes.resolved.length, 2);

  // Direct store-only ZIP encode/decode round-trip check
  const sampleZip = encodeStoreZip([
    { name: 'b.txt', data: new TextEncoder().encode('two') },
    { name: 'a.txt', data: new TextEncoder().encode('one') },
  ]);
  const entries = decodeStoreZip(sampleZip);
  assert.deepEqual(
    entries.map((e) => e.name),
    ['a.txt', 'b.txt'],
    'Central Directory must be lexicographically sorted',
  );
});

test('Layer 1 refusal fixtures reject with exact canonical error codes matching index.json', async () => {
  const { refusals } = loadIndex();

  const assertCode = async (fixturePath, fn) => {
    const expected = refusals[fixturePath];
    let caught = null;
    try {
      await fn();
    } catch (err) {
      caught = err;
    }
    assert.ok(caught, `${fixturePath}: expected rejection with code ${expected}`);
    assert.equal(
      caught.code,
      expected,
      `${fixturePath}: expected code ${expected}, got ${caught.code} (${caught.message})`,
    );
  };

  await assertCode('refusal/bad-zip-deflate.mfdevice', () =>
    decodeStoreZip(readFileSync(join(FIXTURES_DIR, 'refusal/bad-zip-deflate.mfdevice'))),
  );
  await assertCode('refusal/bad-zip-traversal.mfdevice', () =>
    decodeStoreZip(readFileSync(join(FIXTURES_DIR, 'refusal/bad-zip-traversal.mfdevice'))),
  );
  await assertCode('refusal/bad-zip-duplicate.mfdevice', () =>
    decodeStoreZip(readFileSync(join(FIXTURES_DIR, 'refusal/bad-zip-duplicate.mfdevice'))),
  );
  await assertCode('refusal/bad-mfr1-digest-mismatch.mfstate.json', () =>
    StateSnapshot.fromJson(
      readFileSync(join(FIXTURES_DIR, 'refusal/bad-mfr1-digest-mismatch.mfstate.json'), 'utf8'),
    ),
  );
  await assertCode('refusal/bad-mfr1-nonfinite.mfr1', () =>
    decodeMfr1(readFileSync(join(FIXTURES_DIR, 'refusal/bad-mfr1-nonfinite.mfr1'))),
  );

  const dangling = await StateSnapshot.fromJson(
    readFileSync(join(FIXTURES_DIR, 'refusal/bad-dangling-asset-ref.mfstate.json'), 'utf8'),
  );
  const empty = new MemoryAssetResolver();
  await assertCode('refusal/bad-dangling-asset-ref.mfstate.json', () =>
    dangling.resolveAssets({ policy: OpenPolicy.Strict, resolvers: [empty] }),
  );
  const recovered = await dangling.resolveAssets({
    policy: OpenPolicy.Recoverable,
    resolvers: [empty],
  });
  assert.equal(recovered.missing.length, 1);
  assert.equal(recovered.missing[0].hint, 'missing/never-existed.mfr1');

  const wrongId = await StateSnapshot.fromJson(
    readFileSync(join(FIXTURES_DIR, 'refusal/bad-device-id-mismatch.mfstate.json'), 'utf8'),
  );
  await assertCode('refusal/bad-device-id-mismatch.mfstate.json', () =>
    wrongId.validateForDevice('arts.shamanic.fixture.minimal-effect', { strict: true }),
  );
  wrongId.validateForDevice('arts.shamanic.fixture.minimal-effect', { strict: false });

  await assertCode('refusal/bad-kind-mismatch.mfdevice', () =>
    DeviceContainer.fromZipBytes(
      readFileSync(join(FIXTURES_DIR, 'refusal/bad-kind-mismatch.mfdevice')),
      { expectedKind: 'effect' },
    ),
  );
});

test('Layer 1 adversarial hardening: overlapping ZIP, __proto__, strict base64, schema & resolver fallback', async () => {
  // H1: Overlapping ZIP entry bomb refused
  const zip = encodeStoreZip([
    { name: 'a.txt', data: new TextEncoder().encode('hello-world') },
    { name: 'b.txt', data: new TextEncoder().encode('second-entry') },
  ]);
  const view = new DataView(zip.buffer, zip.byteOffset, zip.byteLength);
  const eocdPos = zip.length - 22;
  const cdOffset = view.getUint32(eocdPos + 16, true);
  const secondCd = cdOffset + 46 + 'a.txt'.length;
  view.setUint32(secondCd + 42, 0, true);
  assert.throws(() => decodeStoreZip(zip), (err) => err.code === 'INVALID_FORMAT');

  // M1: CRC mismatch returns DIGEST_MISMATCH
  const badCrc = encodeStoreZip([{ name: 'a.txt', data: new TextEncoder().encode('hello') }]);
  badCrc[30 + 'a.txt'.length] ^= 0xff;
  assert.throws(() => decodeStoreZip(badCrc), (err) => err.code === 'DIGEST_MISMATCH');

  // H3: __proto__ cannot inject deviceId and extensions.__proto__ survives verbatim
  const protoAttack = '{"format":"manifold.state","schemaVersion":1,"__proto__":{"deviceId":"inherited.id"}}';
  await assert.rejects(
    () => StateSnapshot.fromJson(protoAttack),
    (err) => err.code === 'INVALID_FORMAT',
  );
  const protoExtJson =
    '{"format":"manifold.state","schemaVersion":1,"deviceId":"arts.shamanic.test","extensions":{"__proto__":{"keep":true}},"futureTopLevel":{"b":2,"a":1}}';
  await assert.rejects(
    () => StateSnapshot.fromJson(protoExtJson, { strictUnknownKeys: true }),
    (err) => err.code === 'INVALID_FORMAT' && err.message.includes('$.futureTopLevel'),
  );
  const protoState = await StateSnapshot.fromJson(protoExtJson);
  assert.deepEqual(protoState.warnings, ['unknown top-level key $.futureTopLevel']);
  const protoOut = protoState.toJson();
  assert.ok(protoOut.includes('"__proto__"'));
  assert.ok(protoOut.includes('"futureTopLevel"'));

  // M2: Multiple selectors and missing AssetRef.kind refused
  await assert.rejects(
    () =>
      StateSnapshot.fromJson({
        format: 'manifold.state',
        schemaVersion: 1,
        deviceId: 'arts.shamanic.test',
        resources: [
          {
            target: { nodeKey: 'a', nodeId: 1, slot: 0 },
            asset: {
              scheme: 'sha256',
              digest: '0'.repeat(64),
              kind: 7,
              byteLength: 24,
            },
          },
        ],
      }),
    (err) => err.code === 'INVALID_FORMAT',
  );

  // M3: Base64 with newline or non-zero trailing bits refused
  const wt = await encodeMfr1({ kind: 7, meta: [1, 4], data: [0, 0.5, -0.5, 0] });
  const wrappedB64 = `${Buffer.from(wt.bytes).toString('base64').slice(0, 8)}\n${Buffer.from(wt.bytes).toString('base64').slice(8)}`;
  await assert.rejects(
    () =>
      StateSnapshot.fromJson({
        format: 'manifold.state',
        schemaVersion: 1,
        deviceId: 'arts.shamanic.test',
        inlineAssets: {
          [wt.digest]: { format: 'mfr1-base64', bytes: wrappedB64 },
        },
      }),
    (err) => err.code === 'INVALID_FORMAT',
  );

  // M4 + M6: Device without source has sourceInSync=true; effect with audioInputs=0 rejected
  const graphBytes = new TextEncoder().encode('{"nodes":[],"edges":[]}');
  const graphSha = createHash('sha256').update(graphBytes).digest('hex');
  const noSrcZip = encodeStoreZip([
    { name: 'graph.json', data: graphBytes },
    {
      name: 'manifest.json',
      data: JSON.stringify({
        format: 'manifold.device',
        schemaVersion: 1,
        deviceId: 'arts.shamanic.nosrc',
        kind: 'effect',
        io: { audioInputs: 2, audioOutputs: 2 },
        graphSha256: graphSha,
      }),
    },
  ]);
  const noSrcDev = await DeviceContainer.fromZipBytes(noSrcZip, { expectedKind: 'effect' });
  assert.equal(noSrcDev.sourceInSync, true);

  const badIoZip = encodeStoreZip([
    { name: 'graph.json', data: graphBytes },
    {
      name: 'manifest.json',
      data: JSON.stringify({
        format: 'manifold.device',
        schemaVersion: 1,
        deviceId: 'arts.shamanic.badio',
        kind: 'effect',
        io: { audioInputs: 0, audioOutputs: 2 },
        graphSha256: graphSha,
      }),
    },
  ]);
  await assert.rejects(
    () => DeviceContainer.fromZipBytes(badIoZip, { expectedKind: 'effect' }),
    (err) => err.code === 'INVALID_FORMAT',
  );

  // M5: Corrupted Tier 1 falls back cleanly to valid Tier 2
  const st = await StateSnapshot.fromJson({
    format: 'manifold.state',
    schemaVersion: 1,
    deviceId: 'arts.shamanic.test',
    resources: [
      {
        target: { nodeKey: 'osc1', slot: 0 },
        asset: { scheme: 'sha256', digest: wt.digest, kind: 7, byteLength: wt.bytes.length },
      },
    ],
  });
  const badTier1 = new MemoryAssetResolver();
  badTier1.set(wt.digest, new TextEncoder().encode('corrupted-bytes'));
  const goodTier2 = new MemoryAssetResolver();
  await goodTier2.insertMfr1Bytes(wt.bytes);
  const res = await st.resolveAssets({
    policy: OpenPolicy.Strict,
    resolvers: [badTier1, goodTier2],
  });
  assert.equal(res.resolved.length, 1);
  assert.equal(Buffer.compare(Buffer.from(res.resolved[0].bytes), Buffer.from(wt.bytes)), 0);
});

test('§1.1 package-root boundary exposes Layer 1 device-state-v1 and excludes experimental preset-v2 from root', async () => {
  assert.equal(typeof rootPkg.DeviceContainer, 'function');
  assert.equal(typeof rootPkg.StateSnapshot, 'function');
  assert.equal(typeof rootPkg.encodeMfr1, 'function');
  assert.equal(typeof rootPkg.decodeMfr1, 'function');
  assert.equal(
    'createPresetV2' in rootPkg,
    false,
    'experimental preset-v2 must not be exported from root @shamanicarts/manifold index.js',
  );
  const exp = await import('../../packages/manifold/experimental/preset-v2.js');
  assert.equal(typeof exp.createPresetV2, 'function');
});
