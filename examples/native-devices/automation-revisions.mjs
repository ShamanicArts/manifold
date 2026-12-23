// Authoring source for `#47` automation identity before/after fixtures.
// Exercises Manifold's existing `createDevicePackage(device, { previous })` /
// `lowerDevice(device, { previous })` host-slot reservation across:
//   - v1 (`1.0.0`): baseline 5-control stereo insert
//   - v2 (`1.1.0`): reordered controls, renamed display labels, semantic rename
//     (`decaySec` -> `reverbDecaySec`), deleted `resonance` (reserved orphan slot),
//     and newly added `driveDb` (fresh slot)
//   - v3 (`2.0.0`): incompatible re-addition of `resonance` (discrete + unit `mode`)
//     and unit change on `cutoffHz` (`Hz` -> `semitones`)

import { createHash } from 'node:crypto';
import { writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import {
  analogFilter,
  createEffect,
  fdnTank,
  gain,
  linearBlend,
} from '../../packages/manifold/creative.js';
import { createDevicePackage } from '../../packages/manifold/package.js';

function buildBaseGraph() {
  const fx = createEffect({ id: 'automation-chamber', name: 'Automation Chamber' });
  const tone = fx.add('tone', analogFilter, {
    config: { oversample: 2 },
    topology: 'Ladder24',
    cutoffHz: 4200,
    resonance: 0.25,
    driveDb: 3.0,
    bassComp: 0.5,
    morph: 0.0,
  });
  const tank = fx.add('tank', fdnTank, {
    topology: 'Householder',
    decaySec: 1.5,
    size: 0.85,
    highDampHz: 5000,
    highMult: 0.45,
    lowCrossHz: 200,
    bassMult: 1.1,
    modRateHz: 0.35,
    modDepth: 0.25,
    preDelayMs: 10,
    insertMix: 0.0,
    freeze: 0,
    mix: 1.0,
    warp: 0.0,
    tankDiffuse: 0.0,
    drift: 0.15,
    width: 1.0,
    ducking: 0.0,
  });
  const wetDry = fx.add('wet_dry', linearBlend, { mix: 0.4 });
  const master = fx.add('master', gain, { level: 1.0 });

  fx.connect(fx.inputs.audio, wetDry.inputs.a);
  fx.chain(fx.inputs.audio, tone, tank, wetDry.inputs.b);
  fx.chain(wetDry, master, fx.outputs.audio);
  return { fx, tone, tank, wetDry, master };
}

export function createRevisionV1() {
  const { fx, tone, tank, wetDry, master } = buildBaseGraph();
  const controls = fx.expose('Main', {
    cutoffHz: [tone.parameters.cutoffHz, { label: 'Cutoff', unit: 'Hz', scale: 'log' }],
    resonance: [tone.parameters.resonance, { label: 'Resonance' }],
    decaySec: [tank.parameters.decaySec, { label: 'Decay', unit: 's', scale: 'log' }],
    wetMix: [wetDry.parameters.mix, { label: 'Wet / Dry' }],
    outputLevel: [master.parameters.level, { label: 'Output Level', min: 0.0, max: 1.5 }],
  });
  fx.present((ui) => {
    for (const c of Object.values(controls)) ui.control(c, { group: 'Main' });
  });
  return fx;
}

export function createRevisionV2() {
  const { fx, tone, tank, wetDry, master } = buildBaseGraph();
  // Reordered, display-renamed, semantically renamed (`decaySec` -> `reverbDecaySec`),
  // deleted `resonance`, and newly added `driveDb`.
  const controls = fx.expose('Main', {
    outputLevel: [master.parameters.level, { label: 'Master Gain', min: 0.0, max: 1.5 }],
    wetMix: [wetDry.parameters.mix, { label: 'Chamber Mix' }],
    cutoffHz: [tone.parameters.cutoffHz, { label: 'Filter Frequency', unit: 'Hz', scale: 'log' }],
    reverbDecaySec: [tank.parameters.decaySec, { label: 'Chamber Decay', unit: 's', scale: 'log' }],
    driveDb: [tone.parameters.driveDb, { label: 'Input Drive', unit: 'dB' }],
  });
  fx.present((ui) => {
    for (const c of Object.values(controls)) ui.control(c, { group: 'Main' });
  });
  return fx;
}

export function createRevisionV3Incompatible() {
  const { fx, tone, tank, wetDry, master } = buildBaseGraph();
  // Re-adds `resonance` with incompatible discrete/unit semantics (`mode`), and
  // mutates `cutoffHz` unit from `Hz` to `semitones`.
  const controls = fx.expose('Main', {
    outputLevel: [master.parameters.level, { label: 'Master Gain', min: 0.0, max: 1.5 }],
    wetMix: [wetDry.parameters.mix, { label: 'Chamber Mix' }],
    cutoffHz: [
      tone.parameters.cutoffHz,
      { label: 'Filter Pitch', unit: 'semitones', scale: 'log' },
    ],
    reverbDecaySec: [tank.parameters.decaySec, { label: 'Chamber Decay', unit: 's', scale: 'log' }],
    driveDb: [tone.parameters.driveDb, { label: 'Input Drive', unit: 'dB' }],
    resonance: [
      tank.parameters.freeze,
      { label: 'Freeze Mode', unit: 'mode' },
    ],
  });
  fx.present((ui) => {
    for (const c of Object.values(controls)) ui.control(c, { group: 'Main' });
  });
  return fx;
}

export async function buildAutomationFixtures() {
  const packageId = 'arts.shamanic.manifold.automation-chamber';
  const v1 = await createDevicePackage(createRevisionV1(), {
    packageId,
    packageVersion: '1.0.0',
  });
  const v2 = await createDevicePackage(createRevisionV2(), {
    packageId,
    packageVersion: '1.1.0',
    previous: v1.state,
  });
  const v3 = await createDevicePackage(createRevisionV3Incompatible(), {
    packageId,
    packageVersion: '2.0.0',
    previous: v2.state,
  });
  return { v1, v2, v3 };
}

if (import.meta.url === `file://${process.argv[1]}`) {
  const dir = resolve('crates/manifold-project-js/tests/fixtures');
  const { v1, v2, v3 } = await buildAutomationFixtures();
  for (const [name, doc] of [
    ['automation-identity-v1.manifold.json', v1],
    ['automation-identity-v2.manifold.json', v2],
    ['automation-identity-v3-incompatible.manifold.json', v3],
  ]) {
    const text = `${JSON.stringify(doc, null, 2)}\n`;
    const out = resolve(dir, name);
    writeFileSync(out, text, 'utf8');
    const sha = createHash('sha256').update(text).digest('hex');
    console.log(
      name,
      `sha256=${sha}`,
      'hostBindings=',
      JSON.stringify(doc.state.hostBindings),
      'hostAssignments=',
      JSON.stringify(doc.state.hostAssignments),
    );
  }
}
