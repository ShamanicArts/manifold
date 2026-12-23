// Original physical-modeling bowed-string + sympathetic modal-chamber instrument (`#63`).
// Pairs `manifold/bowed-string` (2x-oversampled Helmholtz stick-slip waveguide with
// Julius Smith Friedlander bow-hair friction and 3-mode body formants) with
// `manifold/modal-bank` (sympathetic glass/string acoustic chamber) and a safe-range
// tone filter (`manifold/analog-filter`) + output stage.

import { createHash } from 'node:crypto';
import { writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import {
  analogFilter,
  bowedString,
  createInstrument,
  gain,
  modalBank,
} from '../../packages/manifold/creative.js';
import { createDevicePackage } from '../../packages/manifold/package.js';

export function createGlassViola() {
  const synth = createInstrument({ id: 'glass-viola', name: 'Glass Viola' });

  const bow = synth.add('bow', bowedString, {
    freqHz: 220,
    bowForce: 3.2,
    bowVelocity: 0.58,
    bowPosition: 0.15,
    brightness: 0.64,
    bodyResonance: 0.55,
    vibratoRate: 5.2,
    vibratoDepth: 0.16,
    level: 0.72,
  });

  const chamber = synth.add('chamber', modalBank, {
    geometry: 'Plate',
    structure: 0.12,
    brightness: 0.62,
    dampingSec: 1.1,
    position: 0.28,
    stereoSpread: 0.7,
    mix: 0.24,
  });

  const tone = synth.add('tone', analogFilter, {
    config: { oversample: 1 },
    topology: 'Ladder24',
    cutoffHz: 5400,
    resonance: 0.14,
    driveDb: 1.5,
    bassComp: 0.5,
    morph: 0.0,
  });

  const master = synth.add('master', gain, { level: 0.85 });

  synth.connect(synth.inputs.midi, bow.inputs.midi);
  synth.chain(bow, chamber, tone, master, synth.outputs.audio);

  const bowControls = synth.expose('Bow Excitation', {
    bowForce: [bow.parameters.bowForce, { label: 'Bow Force', min: 0.8, max: 6.5 }],
    bowVelocity: [bow.parameters.bowVelocity, { label: 'Bow Velocity', min: 0.05, max: 0.95 }],
    bowPosition: [bow.parameters.bowPosition, { label: 'Bow Position', min: 0.06, max: 0.42 }],
    vibratoRate: [
      bow.parameters.vibratoRate,
      { label: 'Vibrato Rate', min: 1.0, max: 8.5, unit: 'Hz' },
    ],
    vibratoDepth: [bow.parameters.vibratoDepth, { label: 'Vibrato Depth', min: 0.0, max: 0.65 }],
  });

  const bodyControls = synth.expose('Damping & Body', {
    brightness: [bow.parameters.brightness, { label: 'String Brightness', min: 0.05, max: 0.95 }],
    bodyResonance: [bow.parameters.bodyResonance, { label: 'Body Resonance', min: 0.0, max: 1.0 }],
    chamberGeometry: [chamber.parameters.geometry, { label: 'Chamber Material' }],
    chamberDamping: [
      chamber.parameters.dampingSec,
      { label: 'Chamber Damping', min: 0.15, max: 3.5, unit: 's' },
    ],
    chamberMix: [chamber.parameters.mix, { label: 'Chamber Mix', min: 0.0, max: 0.75 }],
    toneCutoff: [
      tone.parameters.cutoffHz,
      { label: 'Tone Cutoff', min: 350, max: 14000, unit: 'Hz', scale: 'log' },
    ],
    outputLevel: [master.parameters.level, { label: 'Output Level', min: 0.0, max: 1.25 }],
  });

  synth.preset('Concert Glass Viola', {
    bowForce: 3.2,
    bowVelocity: 0.58,
    bowPosition: 0.15,
    vibratoRate: 5.2,
    vibratoDepth: 0.16,
    brightness: 0.64,
    bodyResonance: 0.55,
    chamberGeometry: 'Plate',
    chamberDamping: 1.1,
    chamberMix: 0.24,
    toneCutoff: 5400,
    outputLevel: 0.85,
  });

  synth.preset('Sul Ponticello Cello', {
    bowForce: 5.2,
    bowVelocity: 0.76,
    bowPosition: 0.08,
    vibratoRate: 4.4,
    vibratoDepth: 0.34,
    brightness: 0.84,
    bodyResonance: 0.78,
    chamberGeometry: 'String',
    chamberDamping: 2.2,
    chamberMix: 0.42,
    toneCutoff: 7800,
    outputLevel: 0.78,
  });

  synth.present((ui) => {
    for (const c of Object.values(bowControls)) ui.control(c, { group: 'Bow Excitation' });
    for (const c of Object.values(bodyControls)) ui.control(c, { group: 'Damping & Body' });
    ui.keyboard({ id: 'keyboard', group: 'Play' });
  });

  return synth;
}

if (import.meta.url === `file://${process.argv[1]}`) {
  const pkg = await createDevicePackage(createGlassViola(), {
    packageId: 'arts.shamanic.manifold.glass-viola',
    packageVersion: '1.0.0',
  });
  const text = `${JSON.stringify(pkg, null, 2)}\n`;
  const out = resolve('crates/manifold-project-js/tests/fixtures/glass-viola.manifold.json');
  writeFileSync(out, text, 'utf8');
  const sha = createHash('sha256').update(text).digest('hex');
  console.log('glass-viola.manifold.json sha256=', sha);

  // Versioned failure fixture: corrupts `bowForce` outside its declared physical bounds
  // (`bowForce = 999.0`, max is `8.0`) so strict package/project validation fails closed.
  const bad = structuredClone(pkg);
  bad.packageId = 'arts.shamanic.manifold.glass-viola-unsafe-refusal';
  const bowNode = bad.state.signal.nodes.find((n) => n.type === 'bowed-string');
  const forceParam = bad.state.signal.initialParameters.find(
    (p) => p.nodeId === bowNode.id && p.id === 1,
  );
  forceParam.value = 999.0;
  const badText = `${JSON.stringify(bad, null, 2)}\n`;
  const badOut = resolve(
    'crates/manifold-project-js/tests/fixtures/glass-viola-unsafe-refusal.manifold.json',
  );
  writeFileSync(badOut, badText, 'utf8');
  const badSha = createHash('sha256').update(badText).digest('hex');
  console.log('glass-viola-unsafe-refusal.manifold.json sha256=', badSha);
}

export default createGlassViola();
