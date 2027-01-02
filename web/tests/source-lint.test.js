import { test } from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import { LiveProjectRuntime } from '../../packages/manifold/live-project.js';
import { inspectDeviceSource } from '../../packages/manifold/source-lint.js';

test('inspectDeviceSource catches magic enum numbers, loops, slices, duplicate groups, narrow caps, crowded rows, and dead regionSelector', () => {
  const smelly = `
import {
  createInstrument, oscillator, spectralMask, regionSelector, createDynamicEqEngine,
} from '@shamanicarts/manifold';

const dev = createInstrument({ id: 'smelly', name: 'Smelly' });
const osc = dev.add('osc', oscillator, { waveform: 1, level: 0.3 });
const mask = dev.add('mask', spectralMask, { amount: 0.8, strength: 0.5 });
const sel = dev.add('sel', regionSelector, { trigger1: 0, trigger2: 0, trigger3: 2 });
const dynEq = dev.add('dynEq', createDynamicEqEngine('resonanceTamer'));
const ctrls = Object.entries(dynEq.controls).slice(0, 4).map(([k, r]) => dev.control(k, r));
const str = dev.control('str', mask.parameters.strength, { label: 'Strength', min: 0, max: 1, default: 0.5 });
const wf = dev.control('wf', osc.parameters.waveform, { label: 'Wave', min: 0, max: 4, default: 2 });

dev.present((ui) => {
  ui.group('Main', (g) => {
    g.row((r) => {
      r.fader(ctrls[0]);
      r.fader(ctrls[1]);
      r.knob(ctrls[2]);
      r.donut(str);
      r.knob(wf);
    }, { id: 'r1' });
  }, { id: 'g1' });
  ui.label('Repeated title', { id: 'lbl', group: 'Main' });
});
export default dev;
`;
  const report = inspectDeviceSource(smelly, {
    project: { signal: { nodes: Array.from({ length: 240 }, (_, i) => ({ id: i })) } },
    view: [
      { type: 'group', id: 'g1' },
      { type: 'parameter', path: '/leaked' },
    ],
  });
  const codes = new Set(report.issues.map((i) => i.code));
  assert.equal(report.ok, false);
  assert.ok(codes.has('magic-choice-number'), 'should catch magic enum numbers');
  assert.ok(
    codes.has('region-selector-all-off'),
    'should catch dead regionSelector with no Attack',
  );
  assert.ok(codes.has('loop-control-declaration'), 'should catch dynamic loop control declaration');
  assert.ok(codes.has('silent-control-slice'), 'should catch .slice() on controls');
  assert.ok(codes.has('narrow-control-range'), 'should catch spectralMask.strength capped at 1');
  assert.ok(codes.has('duplicate-group-title'), 'should catch repeated ui.group title');
  assert.ok(codes.has('crowded-row'), 'should catch 5-control mixed fader/knob row');
  assert.ok(codes.has('graph-node-budget'), 'should catch oversized live graph');
  assert.ok(codes.has('orphaned-controls'), 'should catch orphaned controls outside present()');
  const donutIssue = report.issues.find((i) => i.code === 'donut-as-knob');
  assert.ok(donutIssue, 'should catch loop donut misused as a rotary knob');
  assert.equal(donutIssue.severity, 'error', 'donut-as-knob must be a hard error');
});

test('all 21 workbench presets compile cleanly and pass inspectDeviceSource with zero smells', async () => {
  const src = fs.readFileSync(new URL('../src/workbench-presets.js', import.meta.url), 'utf8');
  const reactive = fs.readFileSync(
    new URL('../../packages/manifold/examples/reactive-tone.js', import.meta.url),
    'utf8',
  );
  const modSrc = src.replace(
    /import reactiveToneSource.*?;\n/,
    `const reactiveToneSource = ${JSON.stringify(reactive)};\n`,
  );
  const dataUrl = `data:text/javascript;base64,${Buffer.from(modSrc, 'utf8').toString('base64')}`;
  const { WORKBENCH_PRESETS } = await import(dataUrl);
  assert.equal(WORKBENCH_PRESETS.length, 21);
  for (const preset of WORKBENCH_PRESETS) {
    const rt = new LiveProjectRuntime({ ready: false }, preset.source);
    const report = inspectDeviceSource(preset.source, {
      project: rt.project,
      view: rt.snapshot().view,
    });
    assert.deepEqual(
      report.issues,
      [],
      `Preset "${preset.id}" should have 0 lint issues, got: ${JSON.stringify(report.issues)}`,
    );
  }
});

test('RIVET-40: graph-node-budget scales with totalVoices across multiple voice-allocators while still catching single-voice bloat', () => {
  const cleanSrc = `
import { createInstrument } from '@shamanicarts/manifold';
export default createInstrument({ id: 'rig', name: 'Rig' });
`;

  // 8 separate mono voice-allocators (e.g. 7 synthesized drums + 1 legato bass = 8 totalVoices)
  // -> effectiveBudget = 8 * 40 + 96 = 416; 244 nodes passes cleanly, 450 nodes still warns.
  const makeRigNodes = (allocatorCount, voicesEach, totalNodes) => [
    ...Array.from({ length: allocatorCount }, (_, i) => ({
      id: i + 1,
      type: 'voice-allocator',
      a: voicesEach,
    })),
    ...Array.from({ length: totalNodes - allocatorCount }, (_, i) => ({
      id: allocatorCount + i + 1,
      type: 'gain',
    })),
  ];

  const multiMonoPass = inspectDeviceSource(cleanSrc, {
    project: { signal: { nodes: makeRigNodes(8, 1, 244) } },
  });
  assert.equal(
    multiMonoPass.issues.filter((i) => i.code === 'graph-node-budget').length,
    0,
    '8 mono voice-allocators at 244 nodes should fit within scaled multi-voice budget (416)',
  );

  const multiMonoOver = inspectDeviceSource(cleanSrc, {
    project: { signal: { nodes: makeRigNodes(8, 1, 450) } },
  });
  const overIssue = multiMonoOver.issues.find((i) => i.code === 'graph-node-budget');
  assert.ok(overIssue, '8 mono voice-allocators at 450 nodes should still trigger budget warning');
  assert.match(overIssue.message, /<= 416/);

  // Single mono voice-allocator with 244 nodes still fails default 180 budget.
  const singleMonoOver = inspectDeviceSource(cleanSrc, {
    project: { signal: { nodes: makeRigNodes(1, 1, 244) } },
  });
  const singleIssue = singleMonoOver.issues.find((i) => i.code === 'graph-node-budget');
  assert.ok(singleIssue, '1 mono voice-allocator at 244 nodes must still warn against <= 180');
  assert.match(singleIssue.message, /<= 180/);
});
