// Original stereo insert effect combining 2x-oversampled analog ladder tone shaping
// (`manifold/analog-filter`, introducing real non-zero oversampling latency aligned
// automatically across the dry branch via ExecutionPlan PDC) with a 4-stage allpass
// diffuser (`manifold/diffuser`) and Householder FDN chamber (`manifold/fdn-tank`).

import {
  analogFilter,
  createEffect,
  diffuser,
  fdnTank,
  gain,
  linearBlend,
} from '../../packages/manifold/creative.js';

export function createVelvetChamber() {
  const fx = createEffect({ id: 'velvet-chamber', name: 'Velvet Chamber' });

  const tone = fx.add('tone', analogFilter, {
    config: { oversample: 2 },
    topology: 'Ladder24',
    cutoffHz: 4800,
    resonance: 0.22,
    driveDb: 4.5,
    bassComp: 0.65,
    morph: 0.0,
  });

  const diff = fx.add('diffuser', diffuser, {
    size: 0.85,
    diffusion: 0.82,
    stages: 4,
    modRateHz: 0.4,
    modDepth: 0.25,
    warp: 0.0,
    drift: 0.15,
    width: 1.0,
    mix: 1.0,
  });

  const tank = fx.add('tank', fdnTank, {
    topology: 'Householder',
    decaySec: 1.8,
    size: 0.9,
    highDampHz: 5200,
    highMult: 0.45,
    lowCrossHz: 200,
    bassMult: 1.1,
    modRateHz: 0.35,
    modDepth: 0.28,
    preDelayMs: 12,
    insertMix: 0.0,
    freeze: 0,
    mix: 1.0,
    warp: 0.0,
    tankDiffuse: 0.0,
    drift: 0.15,
    width: 1.0,
    ducking: 0.0,
  });

  const wetDry = fx.add('wet_dry', linearBlend, { mix: 0.38 });
  const master = fx.add('master', gain, { level: 1.0 });

  fx.connect(fx.inputs.audio, wetDry.inputs.a);
  fx.chain(fx.inputs.audio, tone, diff, tank, wetDry.inputs.b);
  fx.chain(wetDry, master, fx.outputs.audio);

  const toneControls = fx.expose('Tone', {
    cutoffHz: [tone.parameters.cutoffHz, { label: 'Cutoff', unit: 'Hz', scale: 'log' }],
    driveDb: [tone.parameters.driveDb, { label: 'Drive', unit: 'dB' }],
    resonance: [tone.parameters.resonance, { label: 'Resonance' }],
  });
  const chamberControls = fx.expose('Chamber', {
    diffusion: [diff.parameters.diffusion, { label: 'Diffusion' }],
    decaySec: [tank.parameters.decaySec, { label: 'Decay', unit: 's', scale: 'log' }],
    size: [tank.parameters.size, { label: 'Size' }],
    highDampHz: [tank.parameters.highDampHz, { label: 'High Damp', unit: 'Hz', scale: 'log' }],
  });
  const mixControls = fx.expose('Mix', {
    wetMix: [wetDry.parameters.mix, { label: 'Wet / Dry' }],
    outputLevel: [master.parameters.level, { label: 'Output Level', min: 0.0, max: 1.5 }],
  });

  fx.preset('Warm Studio Chamber', {
    cutoffHz: 4800,
    driveDb: 4.5,
    resonance: 0.22,
    diffusion: 0.82,
    decaySec: 1.8,
    size: 0.9,
    highDampHz: 5200,
    wetMix: 0.38,
    outputLevel: 1.0,
  });

  fx.preset('Bright Slap Hall', {
    cutoffHz: 11500,
    driveDb: 9.0,
    resonance: 0.35,
    diffusion: 0.6,
    decaySec: 0.65,
    size: 0.55,
    highDampHz: 12000,
    wetMix: 0.58,
    outputLevel: 0.9,
  });

  fx.present((ui) => {
    for (const c of Object.values(toneControls)) ui.control(c, { group: 'Tone' });
    for (const c of Object.values(chamberControls)) ui.control(c, { group: 'Chamber' });
    for (const c of Object.values(mixControls)) ui.control(c, { group: 'Mix' });
  });

  return fx;
}

export default createVelvetChamber();
