import test from 'node:test';
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { join, dirname } from 'node:path';
import { readProjectPackage, saveProjectPackage } from '../../packages/manifold/package.js';
import { GraphWorkspace, parameterValue } from '../../packages/manifold/graph-workspace.js';
import { instantiateManifoldEngine } from '../../packages/manifold/wasm-bridge.js';
import { PACK_MANIFEST } from '../../packages/manifold/pack-manifest.js';
import { PORT_CATALOG } from '../../packages/manifold/catalog.generated.js';

const HERE = dirname(fileURLToPath(import.meta.url));
const FIXTURES_DIR = join(
  HERE,
  '..',
  '..',
  'crates',
  'manifold-project-js',
  'tests',
  'fixtures',
  'compat-m1-m3',
);

function readFixture(name) {
  const path = join(FIXTURES_DIR, name);
  const bytes = readFileSync(path);
  const sha = createHash('sha256').update(bytes).digest('hex');
  return { text: bytes.toString('utf8'), sha };
}

function assertFixtureUnchanged(name, expectedSha) {
  const { sha } = readFixture(name);
  assert.equal(sha, expectedSha, `fixture ${name} must remain untouched`);
}

function parameterValuesByKey(project) {
  return Object.fromEntries(
    project.signal.initialParameters
      .map((entry) => [`${entry.nodeId}:${entry.id}`, entry.value])
      .sort(([a], [b]) => a.localeCompare(b)),
  );
}

test('reordered package preserves canonical slot identity, controls, and round-trip parity in JS', async () => {
  const a = readFixture('param-identity-v1-a.manifold.json');
  const b = readFixture('param-identity-v1-b-reordered.manifold.json');

  const pkgA = await readProjectPackage(a.text);
  const pkgB = await readProjectPackage(b.text);
  assert.equal(pkgA.packageId, pkgB.packageId);
  assert.equal(pkgA.packageVersion, pkgB.packageVersion);
  assert.equal(pkgA.control.sha256, pkgB.control.sha256);

  const wsA = GraphWorkspace.fromProject(pkgA.state);
  const wsB = GraphWorkspace.fromProject(pkgB.state);

  assert.equal(wsA.hostSlotForPath('/tone/cutoff'), 0);
  assert.equal(wsA.hostSlotForPath('/tone/resonance'), 1);
  assert.equal(wsA.hostSlotForPath('/output/level'), 2);
  assert.equal(wsB.hostSlotForPath('/tone/cutoff'), 0);
  assert.equal(wsB.hostSlotForPath('/tone/resonance'), 1);
  assert.equal(wsB.hostSlotForPath('/output/level'), 2);

  assert.deepEqual(wsA.listHostBindings(), wsB.listHostBindings());
  assert.deepEqual(wsA.listHostAssignments(), wsB.listHostAssignments());
  assert.deepEqual(wsA.listParameters(), wsB.listParameters());
  assert.deepEqual(wsA.listControls(), wsB.listControls());

  const projectA = wsA.toProject();
  const projectB = wsB.toProject();
  assert.deepEqual(parameterValuesByKey(projectA), parameterValuesByKey(projectB));

  // Apply non-default values by stable endpoint path to both workspaces before save.
  const editedValues = {
    '/tone/cutoff': 640,
    '/tone/resonance': 0.25,
    '/output/level': 0.45,
  };
  for (const [path, value] of Object.entries(editedValues)) {
    const epA = wsA.findParameter(path);
    const epB = wsB.findParameter(path);
    assert.ok(epA && epB, `expected endpoint ${path}`);
    wsA.setParameter(wsA.find(epA.nodeId), epA.id, value);
    wsB.setParameter(wsB.find(epB.nodeId), epB.id, value);
  }
  const editedProjectA = wsA.toProject();
  const editedProjectB = wsB.toProject();
  assert.deepEqual(parameterValuesByKey(editedProjectA), parameterValuesByKey(editedProjectB));

  // Save -> re-parse round-trip via saveProjectPackage + readProjectPackage preserves
  // canonical slot bindings AND exact non-default parameter readback by stable key.
  const resavedA = saveProjectPackage(pkgA, editedProjectA);
  const reopenedA = await readProjectPackage(JSON.stringify(resavedA));
  const reopenedWsA = GraphWorkspace.fromProject(reopenedA.state);
  assert.deepEqual(reopenedWsA.listHostBindings(), wsA.listHostBindings());
  assert.deepEqual(reopenedWsA.listHostAssignments(), wsA.listHostAssignments());
  assert.deepEqual(parameterValuesByKey(reopenedA.state), parameterValuesByKey(editedProjectA));
  for (const [path, value] of Object.entries(editedValues)) {
    assert.equal(parameterValue(reopenedA.state, path), value);
  }

  const resavedB = saveProjectPackage(pkgB, editedProjectB);
  const reopenedB = await readProjectPackage(JSON.stringify(resavedB));
  const reopenedWsB = GraphWorkspace.fromProject(reopenedB.state);
  assert.deepEqual(reopenedWsB.listHostBindings(), wsA.listHostBindings());
  assert.deepEqual(reopenedWsB.listHostAssignments(), wsA.listHostAssignments());
  assert.deepEqual(parameterValuesByKey(reopenedB.state), parameterValuesByKey(editedProjectB));
  for (const [path, value] of Object.entries(editedValues)) {
    assert.equal(parameterValue(reopenedB.state, path), value);
  }

  assertFixtureUnchanged('param-identity-v1-a.manifold.json', a.sha);
  assertFixtureUnchanged('param-identity-v1-b-reordered.manifold.json', b.sha);
});

test('duplicate host slot fixture fails closed in JS with invalid-host-binding', async () => {
  const fixture = readFixture('param-identity-duplicate-slot-invalid.manifold.json');
  await assert.rejects(() => readProjectPackage(fixture.text), {
    code: 'invalid-host-binding',
  });
  assertFixtureUnchanged('param-identity-duplicate-slot-invalid.manifold.json', fixture.sha);
});

test('missing-pack-node supports portable metadata inspection and fails closed in lean Wasm without manifold-synth', async () => {
  const fixture = readFixture('missing-pack-node.manifold.json');

  // Portable inspection works via self-describing customSpec.
  const pkg = await readProjectPackage(fixture.text);
  const ws = GraphWorkspace.fromProject(pkg.state);
  assert.equal(ws.hostSlotForPath('/string/freq'), 0);
  assert.equal(ws.hostSlotForPath('/string/decay'), 1);

  const coreWasm = readFileSync(
    new URL('../../packages/manifold/runtime/manifold.wasm', import.meta.url),
  );
  const synthWasm = readFileSync(PACK_MANIFEST['manifold-synth'].url);

  // Lean core Wasm without manifold-synth.wasm refuses the unregistered pack node.
  const lean = await instantiateManifoldEngine(coreWasm);
  assert.equal(lean.bridge.hasExternalType('manifold/plucked-string'), false);
  assert.equal(lean.engine.manifold_graph_begin(3, 2), 1);
  assert.equal(lean.bridge.addCustomNode(10, 'manifold/plucked-string', {}), false);

  // Loading manifold-synth.wasm registers manifold/plucked-string cleanly and prepares.
  const withSynth = await instantiateManifoldEngine(coreWasm, [synthWasm]);
  assert.equal(withSynth.bridge.hasExternalType('manifold/plucked-string'), true);
  assert.equal(withSynth.engine.manifold_graph_begin(3, 2), 1);
  assert.equal(withSynth.engine.manifold_graph_node(1, PORT_CATALOG['input.raw'].code, 0, 0), 1);
  assert.equal(withSynth.bridge.addCustomNode(10, 'manifold/plucked-string', {}), true);
  assert.equal(withSynth.engine.manifold_graph_node(3, PORT_CATALOG.output.code, 0, 0), 1);
  assert.equal(withSynth.engine.manifold_graph_edge(1, 10, 0), 1);
  assert.equal(withSynth.engine.manifold_graph_edge(10, 3, 0), 1);
  assert.equal(withSynth.engine.manifold_prepare(48000, 128), 1);

  assertFixtureUnchanged('missing-pack-node.manifold.json', fixture.sha);
});

test('unsupported schema versions and corrupted bundle hash fail closed pre-execution in JS', async () => {
  const pkgV2 = readFixture('unsupported-package-schema-v2.manifold.json');
  await assert.rejects(() => readProjectPackage(pkgV2.text), {
    name: 'TypeError',
    message: /Invalid Manifold package: manifest/,
  });
  assertFixtureUnchanged('unsupported-package-schema-v2.manifold.json', pkgV2.sha);

  const stateV2 = readFixture('unsupported-state-schema-v2.manifold.json');
  await assert.rejects(() => readProjectPackage(stateV2.text), {
    code: 'unsupported-project',
  });
  assertFixtureUnchanged('unsupported-state-schema-v2.manifold.json', stateV2.sha);

  const badHash = readFixture('corrupted-bundle-hash.manifold.json');
  await assert.rejects(() => readProjectPackage(badHash.text), {
    name: 'TypeError',
    message: /Invalid Manifold package: controller hash/,
  });
  assertFixtureUnchanged('corrupted-bundle-hash.manifold.json', badHash.sha);
});
