import test from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import {
  REFLECTION_SCHEMA_VERSION,
  PRESENT_WIDGET_CONTRACTS,
  createEffect,
  describeConfiguredPrimitive,
  getReflectionSnapshot,
  listPrimitives,
  svf,
} from '@shamanicarts/manifold';
import { presenter, createViewCollector } from '../../packages/manifold/device-live.js';
import { runConfinedDevice } from '@shamanicarts/manifold/confined';

const CLI = fileURLToPath(new URL('../../packages/manifold/cli.js', import.meta.url));

test('getReflectionSnapshot returns a deterministic versioned full contract snapshot', () => {
  const snapA = getReflectionSnapshot();
  const snapB = getReflectionSnapshot();
  assert.equal(snapA.schemaVersion, REFLECTION_SCHEMA_VERSION);
  assert.equal(snapA.schemaVersion, 1);
  assert.match(snapA.schemaHash, /^[0-9a-f]{32}$/);
  assert.equal(snapA.schemaHash, snapB.schemaHash);

  const allPrims = listPrimitives();
  assert.equal(snapA.primitives.length, allPrims.length);

  // Every primitive includes all typed inputs/outputs (no truncation) and parameter bounds.
  const eq8 = snapA.primitives.find((p) => p.type === 'eq8');
  assert.ok(eq8, 'eq8 present in reflection snapshot');
  assert.ok(eq8.inputs.length > 6, 'all eq8 inputs preserved without truncation');
  assert.ok(eq8.inputs.every((i) => typeof i.name === 'string' && typeof i.signal === 'string'));
  const band8 = eq8.parameters.find((p) => p.id === 37);
  assert.equal(band8?.name, 'band8Frequency');
  assert.equal(band8?.min, 20);
  assert.equal(band8?.max, 20000);
  assert.ok(eq8.meters.length > 0);

  // Device & poly contracts present.
  assert.equal(snapA.deviceContracts.factories.createInstrument.inputs[0].signal, 'midi');
  assert.deepEqual(
    snapA.deviceContracts.poly.voiceInputs.map((i) => i.name),
    ['gate', 'note', 'pitch', 'velocity', 'pressure', 'slide'],
  );
  assert.ok(snapA.deviceContracts.poly.voiceMethods.includes('expose'));
  assert.ok(snapA.parameterAliases.cutoff.includes('cutoffHz'));
});

test('PRESENT_WIDGET_CONTRACTS matches every method on the live present() ui surface 1:1', () => {
  const fx = createEffect({ id: 'reflect-ui', name: 'Reflect UI' });
  const filt = fx.add('filt', svf, { cutoff: 1200 });
  fx.chain(fx.inputs.audio, filt, fx.outputs.audio);
  fx.expose('Filter', { cutoff: filt.parameters.cutoff });

  let surfaceKeys = [];
  const project = fx.toProject();
  const out = [];
  const runPaint = presenter(
    fx,
    (ui) => {
      surfaceKeys = Object.keys(ui);
    },
    [],
  );
  runPaint(createViewCollector(out), { graph: project });

  const contractNames = new Set(PRESENT_WIDGET_CONTRACTS.map((w) => w.name));
  const liveNames = new Set(surfaceKeys);
  const missingFromContract = [...liveNames].filter((k) => !contractNames.has(k));
  const extraInContract = [...contractNames].filter((k) => !liveNames.has(k));
  assert.deepEqual(missingFromContract, [], 'every present() ui method must be reflected');
  assert.deepEqual(extraInContract, [], 'no stale widget contracts may drift from device-live.js');

  // Verify machine-readable optionFields / overloads are populated for complex widgets.
  const adsrWidget = PRESENT_WIDGET_CONTRACTS.find((w) => w.name === 'adsr');
  assert.equal(adsrWidget?.overloads?.length, 2);
  assert.ok(adsrWidget?.optionFields?.some((f) => f.name === 'attack' && f.kind === 'controlRef'));
  const tabsWidget = PRESENT_WIDGET_CONTRACTS.find((w) => w.name === 'tabs');
  assert.ok(
    tabsWidget?.args[0]?.itemFields?.some((f) => f.name === 'build' && f.kind === 'callback'),
  );
  const eqWidget = PRESENT_WIDGET_CONTRACTS.find((w) => w.name === 'eq');
  assert.ok(eqWidget?.optionFields?.some((f) => f.name === 'bands' && Array.isArray(f.itemFields)));
});

test('describeConfiguredPrimitive resolves config-dependent arity and prepared bounds', () => {
  const mix6 = describeConfiguredPrimitive('mixer', { inputs: 6 });
  assert.equal(mix6.type, 'mixer');
  const mixAudioIns = mix6.inputs.filter((p) => p.signal === 'audio');
  assert.equal(mixAudioIns.length, 6);
  assert.deepEqual(
    mixAudioIns.map((p) => p.name),
    ['in-1', 'in-2', 'in-3', 'in-4', 'in-5', 'in-6'],
  );
  assert.ok(mix6.parameters.some((p) => p.name === 'input6Gain'));
  assert.ok(mix6.parameters.some((p) => p.name === 'input6Pan'));
  assert.equal(mix6.configRule?.kind, 'dynamic-arity');

  const alloc8 = describeConfiguredPrimitive('voiceAllocator', { voices: 8 });
  assert.equal(alloc8.inputs.filter((p) => p.name.startsWith('level-')).length, 8);
  assert.equal(alloc8.outputs.length, 48);

  const delay = describeConfiguredPrimitive('mod-delay', { maxDelayMs: 500 });
  const timeLeft = delay.parameters.find((p) => p.name === 'timeLeftMs');
  const timeRight = delay.parameters.find((p) => p.name === 'timeRightMs');
  assert.equal(timeLeft?.prepared?.max, 500);
  assert.equal(timeRight?.prepared?.max, 500);
});

test('CLI manifold describe --snapshot emits the exact reflection snapshot and hash', () => {
  const raw = execFileSync(process.execPath, [CLI, 'describe', '--snapshot'], {
    encoding: 'utf8',
    maxBuffer: 16 * 1024 * 1024,
  });
  const parsed = JSON.parse(raw);
  const local = getReflectionSnapshot();
  assert.equal(parsed.schemaVersion, local.schemaVersion);
  assert.equal(parsed.schemaHash, local.schemaHash);
  assert.equal(parsed.primitives.length, local.primitives.length);
  assert.equal(parsed.uiWidgets.length, local.uiWidgets.length);
});

test('getReflectionSnapshot is accessible and hash-identical inside the confined runner', async () => {
  const expectedHash = getReflectionSnapshot().schemaHash;
  const res =
    await runConfinedDevice(`import { createEffect, svf, getReflectionSnapshot } from '@shamanicarts/manifold';
const snap = getReflectionSnapshot();
if (snap.schemaHash !== ${JSON.stringify(expectedHash)}) {
  throw new Error('schemaHash mismatch: ' + snap.schemaHash);
}
const fx = createEffect({ id: 'reflect-confined', name: 'Reflect Confined' });
const f = fx.add('f', svf, { cutoff: 1000 });
fx.chain(fx.inputs.audio, f, fx.outputs.audio);
export default fx;`);
  assert.equal(res.ok, true, JSON.stringify(res.error));
});
