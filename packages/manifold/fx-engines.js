// @ts-self-types="./fx-engines.d.ts"
/**
 * Composable Studio FX Meta-Primitives built purely from Manifold's atomic
 * DSP primitives (`biquad`, `envelopeControl`, `gainComputer`, `modulatedGain`,
 * `multibandSplit`, `mixer`, `threeBandEq`, `panner`, `hilbertTransform`,
 * `quadratureOsc`, `ringModulator`, `fixedGain`, `sum2`, `cvMath`, `linearBlend`).
 *
 * Every builder returns a normal `Device` — inspectable, nestable, automatable,
 * and exportable directly to CLAP, VST3, standalone, or browser AudioWorklet
 * with zero audio-thread JS.
 */

import { audio, createDevice, createEffect } from './device.js';
import {
  biquad,
  controlValue,
  cvMath,
  envelopeControl,
  fixedGain,
  gain,
  gainComputer,
  hilbertTransform,
  linearBlend,
  mixer,
  modulatedGain,
  multibandSplit,
  panner,
  quadratureOsc,
  ringModulator,
  sum2,
  threeBandEq,
} from './device-primitives.js';

export const DYNAMICS_PRESETS = Object.freeze({
  compressor: Object.freeze({
    label: 'Bus Compressor',
    mode: 'DownwardComp',
    thresholdDb: -18,
    ratio: 4,
    kneeDb: 6,
    hysteresisDb: 0,
    rangeDb: 48,
    makeupDb: 3,
    attackMs: 10,
    releaseMs: 120,
    detectorMode: 'RMS',
    sidechainHz: 60,
    sensitivity: 1,
    mix: 1,
  }),
  busGlue: Object.freeze({
    label: 'Parallel Glue',
    mode: 'DownwardComp',
    thresholdDb: -22,
    ratio: 6,
    kneeDb: 8,
    hysteresisDb: 0,
    rangeDb: 48,
    makeupDb: 6,
    attackMs: 20,
    releaseMs: 160,
    detectorMode: 'RMS',
    sidechainHz: 90,
    sensitivity: 1,
    mix: 0.45,
  }),
  upward: Object.freeze({
    label: 'Upward Lift',
    mode: 'UpwardComp',
    thresholdDb: -24,
    ratio: 3,
    kneeDb: 8,
    hysteresisDb: 0,
    rangeDb: 24,
    makeupDb: 0,
    attackMs: 8,
    releaseMs: 140,
    detectorMode: 'RMS',
    sidechainHz: 40,
    sensitivity: 1,
    mix: 0.65,
  }),
  gate: Object.freeze({
    label: 'Hysteretic Gate',
    mode: 'Gate',
    thresholdDb: -34,
    ratio: 10,
    kneeDb: 2,
    hysteresisDb: 4,
    rangeDb: 48,
    makeupDb: 0,
    attackMs: 1.5,
    releaseMs: 90,
    detectorMode: 'Peak',
    sidechainHz: 80,
    sensitivity: 1,
    mix: 1,
  }),
  limiter: Object.freeze({
    label: 'Clean Limiter',
    mode: 'Limiter',
    thresholdDb: -3,
    ratio: 20,
    kneeDb: 1,
    hysteresisDb: 0,
    rangeDb: 48,
    makeupDb: 0,
    attackMs: 0.5,
    releaseMs: 60,
    detectorMode: 'Peak',
    sidechainHz: 20,
    sensitivity: 1,
    mix: 1,
  }),
});

export const MULTIBAND_DYNAMICS_PRESETS = Object.freeze({
  balanced: Object.freeze({
    label: 'Balanced 3-Band',
    lowHz: 180,
    highHz: 3200,
    lowMode: 'DownwardComp',
    lowThresholdDb: -18,
    lowRatio: 3.5,
    lowMakeupDb: 2,
    lowAttackMs: 18,
    lowReleaseMs: 140,
    midMode: 'DownwardComp',
    midThresholdDb: -18,
    midRatio: 3,
    midMakeupDb: 1.5,
    midAttackMs: 10,
    midReleaseMs: 110,
    highMode: 'DownwardComp',
    highThresholdDb: -20,
    highRatio: 3.5,
    highMakeupDb: 2,
    highAttackMs: 4,
    highReleaseMs: 80,
    mix: 1,
  }),
  upwardLift: Object.freeze({
    label: 'Upward Presence',
    lowHz: 160,
    highHz: 3600,
    lowMode: 'DownwardComp',
    lowThresholdDb: -16,
    lowRatio: 4,
    lowMakeupDb: 1.5,
    lowAttackMs: 16,
    lowReleaseMs: 130,
    midMode: 'UpwardComp',
    midThresholdDb: -24,
    midRatio: 2.8,
    midMakeupDb: 0,
    midAttackMs: 8,
    midReleaseMs: 100,
    highMode: 'UpwardComp',
    highThresholdDb: -26,
    highRatio: 3,
    highMakeupDb: 0,
    highAttackMs: 5,
    highReleaseMs: 90,
    mix: 0.6,
  }),
  masterGlue: Object.freeze({
    label: 'Master Glue',
    lowHz: 140,
    highHz: 4200,
    lowMode: 'DownwardComp',
    lowThresholdDb: -14,
    lowRatio: 2.2,
    lowMakeupDb: 1,
    lowAttackMs: 25,
    lowReleaseMs: 180,
    midMode: 'DownwardComp',
    midThresholdDb: -15,
    midRatio: 2,
    midMakeupDb: 1,
    midAttackMs: 16,
    midReleaseMs: 140,
    highMode: 'DownwardComp',
    highThresholdDb: -16,
    highRatio: 2.5,
    highMakeupDb: 1,
    highAttackMs: 8,
    highReleaseMs: 100,
    mix: 0.85,
  }),
  deEss: Object.freeze({
    label: 'High-Band De-Ess',
    lowHz: 200,
    highHz: 5200,
    lowMode: 'DownwardComp',
    lowThresholdDb: 0,
    lowRatio: 1,
    lowMakeupDb: 0,
    lowAttackMs: 15,
    lowReleaseMs: 120,
    midMode: 'DownwardComp',
    midThresholdDb: 0,
    midRatio: 1,
    midMakeupDb: 0,
    midAttackMs: 10,
    midReleaseMs: 100,
    highMode: 'DownwardComp',
    highThresholdDb: -24,
    highRatio: 6,
    highMakeupDb: 0,
    highAttackMs: 1,
    highReleaseMs: 45,
    mix: 1,
  }),
  bassControl: Object.freeze({
    label: 'Tight Sub Control',
    lowHz: 150,
    highHz: 3000,
    lowMode: 'DownwardComp',
    lowThresholdDb: -20,
    lowRatio: 5,
    lowMakeupDb: 2.5,
    lowAttackMs: 12,
    lowReleaseMs: 110,
    midMode: 'DownwardComp',
    midThresholdDb: -12,
    midRatio: 1.5,
    midMakeupDb: 0,
    midAttackMs: 12,
    midReleaseMs: 120,
    highMode: 'DownwardComp',
    highThresholdDb: -12,
    highRatio: 1.5,
    highMakeupDb: 0,
    highAttackMs: 6,
    highReleaseMs: 90,
    mix: 1,
  }),
});

export const CHANNEL_STRIP_PRESETS = Object.freeze({
  console: Object.freeze({
    label: 'Console Strip',
    inputGain: 1,
    hpfHz: 60,
    hpfMix: 1,
    lowGainDb: 1.5,
    lowHz: 100,
    midGainDb: -1,
    midHz: 650,
    midQ: 1.2,
    highGainDb: 2,
    highHz: 8000,
    compMode: 'DownwardComp',
    thresholdDb: -18,
    ratio: 3,
    kneeDb: 6,
    attackMs: 12,
    releaseMs: 120,
    makeupDb: 2,
    pan: 0,
    fader: 1,
  }),
  vocal: Object.freeze({
    label: 'Vocal Strip',
    inputGain: 1,
    hpfHz: 95,
    hpfMix: 1,
    lowGainDb: -1.5,
    lowHz: 140,
    midGainDb: 1.5,
    midHz: 2800,
    midQ: 1.4,
    highGainDb: 3,
    highHz: 10000,
    compMode: 'DownwardComp',
    thresholdDb: -20,
    ratio: 4,
    kneeDb: 6,
    attackMs: 6,
    releaseMs: 90,
    makeupDb: 3.5,
    pan: 0,
    fader: 1,
  }),
  drumBus: Object.freeze({
    label: 'Drum Bus',
    inputGain: 1,
    hpfHz: 35,
    hpfMix: 1,
    lowGainDb: 2.5,
    lowHz: 80,
    midGainDb: -1.5,
    midHz: 420,
    midQ: 1.5,
    highGainDb: 2.5,
    highHz: 7500,
    compMode: 'DownwardComp',
    thresholdDb: -16,
    ratio: 4.5,
    kneeDb: 4,
    attackMs: 20,
    releaseMs: 110,
    makeupDb: 3,
    pan: 0,
    fader: 1,
  }),
  clean: Object.freeze({
    label: 'Clean Flat',
    inputGain: 1,
    hpfHz: 20,
    hpfMix: 0,
    lowGainDb: 0,
    lowHz: 100,
    midGainDb: 0,
    midHz: 1000,
    midQ: 1,
    highGainDb: 0,
    highHz: 8000,
    compMode: 'DownwardComp',
    thresholdDb: 0,
    ratio: 1,
    kneeDb: 0,
    attackMs: 10,
    releaseMs: 100,
    makeupDb: 0,
    pan: 0,
    fader: 1,
  }),
});

export const FREQUENCY_SHIFTER_PRESETS = Object.freeze({
  upShift: Object.freeze({
    label: 'Upper Sideband',
    shiftHz: 50,
    phase: 0,
    phaseDeg: 0,
    sideband: 1,
    mix: 1,
  }),
  downShift: Object.freeze({
    label: 'Lower Sideband',
    shiftHz: 50,
    phase: 0,
    phaseDeg: 0,
    sideband: 0,
    mix: 1,
  }),
  subtleDetune: Object.freeze({
    label: 'Subtle Detune',
    shiftHz: 2.5,
    phase: 0,
    phaseDeg: 0,
    sideband: 1,
    mix: 0.45,
  }),
  dualSideband: Object.freeze({
    label: 'Dual Sideband Ring',
    shiftHz: 120,
    phase: 0,
    phaseDeg: 0,
    sideband: 0.5,
    mix: 0.75,
  }),
  phaseRotator: Object.freeze({
    label: 'Phase Rotator',
    shiftHz: 0,
    phase: 0,
    phaseDeg: 90,
    sideband: 1,
    mix: 1,
  }),
});

export const TRANSIENT_SHAPER_PRESETS = Object.freeze({
  punch: Object.freeze({
    label: 'Punchy Attack',
    attack: 0.9,
    sustain: 0.0,
    fastAttackMs: 1,
    fastReleaseMs: 32,
    slowAttackMs: 24,
    slowReleaseMs: 200,
    mix: 1,
  }),
  snap: Object.freeze({
    label: 'Tight Snap',
    attack: 1.2,
    sustain: -0.45,
    fastAttackMs: 0.8,
    fastReleaseMs: 24,
    slowAttackMs: 20,
    slowReleaseMs: 180,
    mix: 1,
  }),
  soften: Object.freeze({
    label: 'Soften Transients',
    attack: -0.8,
    sustain: 0.2,
    fastAttackMs: 1,
    fastReleaseMs: 40,
    slowAttackMs: 28,
    slowReleaseMs: 220,
    mix: 1,
  }),
  sustainLift: Object.freeze({
    label: 'Sustain Lift',
    attack: 0.0,
    sustain: 0.75,
    fastAttackMs: 2,
    fastReleaseMs: 45,
    slowAttackMs: 30,
    slowReleaseMs: 260,
    mix: 1,
  }),
});

/**
 * Create a declarative stereo Dynamics Engine composed from atomic primitives:
 * `biquad` (sidechain HPF) -> `envelopeControl` -> `gainComputer` -> `modulatedGain` -> `linearBlend`.
 */
export function createDynamicsEngine(options = {}) {
  const presetKey = options.preset ?? 'compressor';
  const preset = DYNAMICS_PRESETS[presetKey];
  if (!preset) {
    throw new RangeError(
      `Unknown dynamics preset "${presetKey}". Available presets: ${Object.keys(DYNAMICS_PRESETS).join(', ')}`,
    );
  }
  const fx = createEffect({
    id: options.id ?? `manifold-dynamics-${presetKey}`,
    name: options.name ?? `Manifold ${preset.label}`,
  });

  const scFilter = fx.add('sc_filter', biquad, {
    mode: 'Highpass',
    freqHz: options.sidechainHz ?? preset.sidechainHz,
    q: 0.707,
    mix: 1,
  });
  const detector = fx.add('detector', envelopeControl, {
    attackMs: options.attackMs ?? preset.attackMs,
    releaseMs: options.releaseMs ?? preset.releaseMs,
    sensitivity: options.sensitivity ?? preset.sensitivity,
    highpassHz: 15,
    mode: options.detectorMode ?? preset.detectorMode,
  });
  const computer = fx.add('computer', gainComputer, {
    mode: options.mode ?? preset.mode,
    thresholdDb: options.thresholdDb ?? preset.thresholdDb,
    ratio: options.ratio ?? preset.ratio,
    kneeDb: options.kneeDb ?? preset.kneeDb,
    hysteresisDb: options.hysteresisDb ?? preset.hysteresisDb,
    rangeDb: options.rangeDb ?? preset.rangeDb,
    makeupDb: options.makeupDb ?? preset.makeupDb,
  });
  const vca = fx.add('vca', modulatedGain, { base: 0, depth: 1 });
  const wetDry = fx.add('wet_dry', linearBlend, { mix: options.mix ?? preset.mix });

  fx.chain(fx.inputs.audio, scFilter, detector);
  fx.connect(detector.outputs.out, computer.inputs.level);
  fx.connect(fx.inputs.audio, vca.inputs.audio);
  fx.connect(computer.outputs.gain, vca.inputs.cv);

  let wetStage = vca;
  if (options.insert) {
    wetStage = options.insert(vca.outputs.out, fx);
    if (!wetStage) {
      throw new TypeError('createDynamicsEngine insert(vcaOut, fx) must return an audio stage');
    }
  }
  fx.connect(fx.inputs.audio, wetDry.inputs.a);
  fx.connect(wetStage, wetDry.inputs.b);
  fx.connect(wetDry.outputs.out, fx.outputs.audio);

  fx.expose('Dynamics', {
    mode: [computer.parameters.mode, { label: 'Mode' }],
    thresholdDb: [computer.parameters.thresholdDb, { label: 'Threshold', unit: 'dB' }],
    ratio: [computer.parameters.ratio, { label: 'Ratio', scale: 'log' }],
    kneeDb: [computer.parameters.kneeDb, { label: 'Knee', unit: 'dB' }],
    hysteresisDb: [computer.parameters.hysteresisDb, { label: 'Hysteresis', unit: 'dB' }],
    rangeDb: [computer.parameters.rangeDb, { label: 'Range', unit: 'dB' }],
    makeupDb: [computer.parameters.makeupDb, { label: 'Makeup', unit: 'dB' }],
    mix: [wetDry.parameters.mix, { label: 'Mix' }],
  });
  fx.expose('Detector', {
    attackMs: [detector.parameters.attackMs, { label: 'Attack', unit: 'ms', scale: 'log' }],
    releaseMs: [detector.parameters.releaseMs, { label: 'Release', unit: 'ms', scale: 'log' }],
    detectorMode: [detector.parameters.mode, { label: 'Detector' }],
    sidechainHz: [scFilter.parameters.freqHz, { label: 'SC HPF', unit: 'Hz', scale: 'log' }],
    sensitivity: [detector.parameters.sensitivity, { label: 'Sensitivity' }],
  });

  if (options.includePresets ?? true) {
    for (const p of Object.values(DYNAMICS_PRESETS)) {
      fx.preset(p.label, {
        mode: p.mode,
        thresholdDb: p.thresholdDb,
        ratio: p.ratio,
        kneeDb: p.kneeDb,
        hysteresisDb: p.hysteresisDb,
        rangeDb: p.rangeDb,
        makeupDb: p.makeupDb,
        attackMs: p.attackMs,
        releaseMs: p.releaseMs,
        detectorMode: p.detectorMode,
        sidechainHz: p.sidechainHz,
        sensitivity: p.sensitivity,
        mix: p.mix,
      });
    }
  }
  return fx;
}

/**
 * Create a declarative 3-band Multiband Dynamics Engine composed from
 * `multibandSplit` + 3 parallel `envelopeControl` -> `gainComputer` -> `modulatedGain`
 * chains (with optional per-band `bandInsert`) summed into `mixer` -> `linearBlend`.
 */
export function createMultibandDynamicsEngine(options = {}) {
  const presetKey = options.preset ?? 'balanced';
  const preset = MULTIBAND_DYNAMICS_PRESETS[presetKey];
  if (!preset) {
    throw new RangeError(
      `Unknown multiband dynamics preset "${presetKey}". Available presets: ${Object.keys(MULTIBAND_DYNAMICS_PRESETS).join(', ')}`,
    );
  }
  const fx = createEffect({
    id: options.id ?? `manifold-multiband-${presetKey}`,
    name: options.name ?? `Manifold ${preset.label}`,
  });

  const split = fx.add('split', multibandSplit, {
    lowHz: options.lowHz ?? preset.lowHz,
    highHz: options.highHz ?? preset.highHz,
  });
  const sum = fx.add('band_mix', mixer, {
    masterLevel: 1,
    input1Gain: options.lowLevel ?? 1,
    input2Gain: options.midLevel ?? 1,
    input3Gain: options.highLevel ?? 1,
  });
  const wetDry = fx.add('wet_dry', linearBlend, { mix: options.mix ?? preset.mix });

  fx.connect(fx.inputs.audio, split.inputs.audio);

  const bandMeta = [
    ['low', 'in-1', 'Low Band'],
    ['mid', 'in-2', 'Mid Band'],
    ['high', 'in-3', 'High Band'],
  ];
  const bands = {};
  for (const [key, mixPort] of bandMeta) {
    const det = fx.add(`${key}_det`, envelopeControl, {
      attackMs: options[`${key}AttackMs`] ?? preset[`${key}AttackMs`],
      releaseMs: options[`${key}ReleaseMs`] ?? preset[`${key}ReleaseMs`],
      sensitivity: 1,
      highpassHz: 15,
      mode: 'RMS',
    });
    const comp = fx.add(`${key}_comp`, gainComputer, {
      mode: options[`${key}Mode`] ?? preset[`${key}Mode`],
      thresholdDb: options[`${key}ThresholdDb`] ?? preset[`${key}ThresholdDb`],
      ratio: options[`${key}Ratio`] ?? preset[`${key}Ratio`],
      kneeDb: options[`${key}KneeDb`] ?? 6,
      hysteresisDb: 0,
      rangeDb: 48,
      makeupDb: options[`${key}MakeupDb`] ?? preset[`${key}MakeupDb`],
    });
    const vca = fx.add(`${key}_vca`, modulatedGain, { base: 0, depth: 1 });
    fx.connect(split.outputs[key], det.inputs.audio);
    fx.connect(det.outputs.out, comp.inputs.level);
    fx.connect(split.outputs[key], vca.inputs.audio);
    fx.connect(comp.outputs.gain, vca.inputs.cv);
    let stage = vca;
    if (options.bandInsert) {
      const inserted = options.bandInsert(key, vca.outputs.out, fx);
      if (inserted) stage = inserted;
    }
    fx.connect(stage, sum.inputs[mixPort]);
    bands[key] = { det, comp, vca };
  }

  fx.connect(fx.inputs.audio, wetDry.inputs.a);
  fx.connect(sum.outputs.out, wetDry.inputs.b);
  fx.connect(wetDry.outputs.out, fx.outputs.audio);

  fx.expose('Crossover', {
    lowHz: [split.parameters.lowHz, { label: 'Low Split', unit: 'Hz', scale: 'log' }],
    highHz: [split.parameters.highHz, { label: 'High Split', unit: 'Hz', scale: 'log' }],
    mix: [wetDry.parameters.mix, { label: 'Mix' }],
  });
  for (const [key, idx, groupLabel] of [
    ['low', '1', 'Low Band'],
    ['mid', '2', 'Mid Band'],
    ['high', '3', 'High Band'],
  ]) {
    const { det, comp } = bands[key];
    fx.expose(groupLabel, {
      [`${key}Mode`]: [comp.parameters.mode, { label: 'Mode' }],
      [`${key}ThresholdDb`]: [comp.parameters.thresholdDb, { label: 'Threshold', unit: 'dB' }],
      [`${key}Ratio`]: [comp.parameters.ratio, { label: 'Ratio', scale: 'log' }],
      [`${key}MakeupDb`]: [comp.parameters.makeupDb, { label: 'Makeup', unit: 'dB' }],
      [`${key}AttackMs`]: [det.parameters.attackMs, { label: 'Attack', unit: 'ms', scale: 'log' }],
      [`${key}ReleaseMs`]: [
        det.parameters.releaseMs,
        { label: 'Release', unit: 'ms', scale: 'log' },
      ],
      [`${key}Level`]: [sum.parameters[`input${idx}Gain`], { label: 'Level' }],
    });
  }

  if (options.includePresets ?? true) {
    for (const p of Object.values(MULTIBAND_DYNAMICS_PRESETS)) {
      const values = { lowHz: p.lowHz, highHz: p.highHz, mix: p.mix };
      for (const key of ['low', 'mid', 'high']) {
        values[`${key}Mode`] = p[`${key}Mode`];
        values[`${key}ThresholdDb`] = p[`${key}ThresholdDb`];
        values[`${key}Ratio`] = p[`${key}Ratio`];
        values[`${key}MakeupDb`] = p[`${key}MakeupDb`];
        values[`${key}AttackMs`] = p[`${key}AttackMs`];
        values[`${key}ReleaseMs`] = p[`${key}ReleaseMs`];
      }
      fx.preset(p.label, values);
    }
  }
  return fx;
}

/**
 * Create a declarative Channel Strip Engine composed from
 * `gain` (trim) -> `biquad` (HPF) -> `threeBandEq` -> `envelopeControl`+`gainComputer`+`modulatedGain`
 * (+ optional `insert`) -> `panner` -> `gain` (fader).
 */
export function createChannelStripEngine(options = {}) {
  const presetKey = options.preset ?? 'console';
  const preset = CHANNEL_STRIP_PRESETS[presetKey];
  if (!preset) {
    throw new RangeError(
      `Unknown channel strip preset "${presetKey}". Available presets: ${Object.keys(CHANNEL_STRIP_PRESETS).join(', ')}`,
    );
  }
  const fx = createEffect({
    id: options.id ?? `manifold-strip-${presetKey}`,
    name: options.name ?? `Manifold ${preset.label}`,
  });

  const trim = fx.add('trim', gain, { level: options.inputGain ?? preset.inputGain });
  const hpf = fx.add('hpf', biquad, {
    mode: 'Highpass',
    freqHz: options.hpfHz ?? preset.hpfHz,
    q: 0.707,
    mix: options.hpfMix ?? preset.hpfMix,
  });
  const eq = fx.add('eq', threeBandEq, {
    lowGainDb: options.lowGainDb ?? preset.lowGainDb,
    lowFrequencyHz: options.lowHz ?? preset.lowHz,
    midGainDb: options.midGainDb ?? preset.midGainDb,
    midFrequencyHz: options.midHz ?? preset.midHz,
    midQ: options.midQ ?? preset.midQ,
    highGainDb: options.highGainDb ?? preset.highGainDb,
    highFrequencyHz: options.highHz ?? preset.highHz,
    outputDb: 0,
    mix: 1,
  });
  const det = fx.add('comp_det', envelopeControl, {
    attackMs: options.attackMs ?? preset.attackMs,
    releaseMs: options.releaseMs ?? preset.releaseMs,
    sensitivity: 1,
    highpassHz: 40,
    mode: 'RMS',
  });
  const comp = fx.add('comp', gainComputer, {
    mode: options.compMode ?? preset.compMode,
    thresholdDb: options.thresholdDb ?? preset.thresholdDb,
    ratio: options.ratio ?? preset.ratio,
    kneeDb: options.kneeDb ?? preset.kneeDb,
    hysteresisDb: 0,
    rangeDb: 48,
    makeupDb: options.makeupDb ?? preset.makeupDb,
  });
  const vca = fx.add('comp_vca', modulatedGain, { base: 0, depth: 1 });
  const panNode = fx.add('pan', panner, { pan: options.pan ?? preset.pan, law: 'Equal power' });
  const fader = fx.add('fader', gain, { level: options.fader ?? preset.fader });

  fx.chain(fx.inputs.audio, trim, hpf, eq);
  fx.connect(eq.outputs.out, det.inputs.audio);
  fx.connect(det.outputs.out, comp.inputs.level);
  fx.connect(eq.outputs.out, vca.inputs.audio);
  fx.connect(comp.outputs.gain, vca.inputs.cv);

  let postComp = vca;
  if (options.insert) {
    postComp = options.insert(vca.outputs.out, fx);
    if (!postComp) {
      throw new TypeError(
        'createChannelStripEngine insert(postComp, fx) must return an audio stage',
      );
    }
  }
  fx.chain(postComp, panNode, fader, fx.outputs.audio);

  fx.expose('Input & Filter', {
    inputGain: [trim.parameters.level, { label: 'Input Trim' }],
    hpfHz: [hpf.parameters.freqHz, { label: 'HPF', unit: 'Hz', scale: 'log' }],
    hpfMix: [hpf.parameters.mix, { label: 'HPF Enable' }],
  });
  fx.expose('EQ', {
    lowGainDb: [eq.parameters.lowGainDb, { label: 'Low', unit: 'dB' }],
    lowHz: [eq.parameters.lowFrequencyHz, { label: 'Low Freq', unit: 'Hz', scale: 'log' }],
    midGainDb: [eq.parameters.midGainDb, { label: 'Mid', unit: 'dB' }],
    midHz: [eq.parameters.midFrequencyHz, { label: 'Mid Freq', unit: 'Hz', scale: 'log' }],
    midQ: [eq.parameters.midQ, { label: 'Mid Q' }],
    highGainDb: [eq.parameters.highGainDb, { label: 'High', unit: 'dB' }],
    highHz: [eq.parameters.highFrequencyHz, { label: 'High Freq', unit: 'Hz', scale: 'log' }],
  });
  fx.expose('Dynamics', {
    compMode: [comp.parameters.mode, { label: 'Mode' }],
    thresholdDb: [comp.parameters.thresholdDb, { label: 'Threshold', unit: 'dB' }],
    ratio: [comp.parameters.ratio, { label: 'Ratio', scale: 'log' }],
    kneeDb: [comp.parameters.kneeDb, { label: 'Knee', unit: 'dB' }],
    attackMs: [det.parameters.attackMs, { label: 'Attack', unit: 'ms', scale: 'log' }],
    releaseMs: [det.parameters.releaseMs, { label: 'Release', unit: 'ms', scale: 'log' }],
    makeupDb: [comp.parameters.makeupDb, { label: 'Makeup', unit: 'dB' }],
  });
  fx.expose('Output', {
    pan: [panNode.parameters.pan, { label: 'Pan' }],
    fader: [fader.parameters.level, { label: 'Fader' }],
  });

  if (options.includePresets ?? true) {
    for (const p of Object.values(CHANNEL_STRIP_PRESETS)) {
      fx.preset(p.label, {
        inputGain: p.inputGain,
        hpfHz: p.hpfHz,
        hpfMix: p.hpfMix,
        lowGainDb: p.lowGainDb,
        lowHz: p.lowHz,
        midGainDb: p.midGainDb,
        midHz: p.midHz,
        midQ: p.midQ,
        highGainDb: p.highGainDb,
        highHz: p.highHz,
        compMode: p.compMode,
        thresholdDb: p.thresholdDb,
        ratio: p.ratio,
        kneeDb: p.kneeDb,
        attackMs: p.attackMs,
        releaseMs: p.releaseMs,
        makeupDb: p.makeupDb,
        pan: p.pan,
        fader: p.fader,
      });
    }
  }
  return fx;
}

/**
 * Create a declarative Single-Sideband Frequency Shifter composed purely from
 * `hilbertTransform` + `quadratureOsc` + 2× `ringModulator` + `fixedGain(-1)` +
 * `sum2` (upper & lower sidebands) + `linearBlend` (continuous sideband morph & mix).
 */
export function createFrequencyShifterEngine(options = {}) {
  const presetKey = options.preset ?? 'upShift';
  const preset = FREQUENCY_SHIFTER_PRESETS[presetKey];
  if (!preset) {
    throw new RangeError(
      `Unknown frequency shifter preset "${presetKey}". Available presets: ${Object.keys(FREQUENCY_SHIFTER_PRESETS).join(', ')}`,
    );
  }
  const fx = createEffect({
    id: options.id ?? `manifold-freqshift-${presetKey}`,
    name: options.name ?? `Manifold ${preset.label}`,
  });

  const hilbert = fx.add('hilbert', hilbertTransform, {
    phaseDeg: options.phaseDeg ?? preset.phaseDeg,
  });
  const osc = fx.add('osc', quadratureOsc, {
    freqHz: options.shiftHz ?? preset.shiftHz,
    phase: options.phase ?? preset.phase,
    level: 1,
  });
  const mulI = fx.add('mul_i', ringModulator, {
    carrierHz: 1,
    depth: 1,
    wetMix: 1,
    spread: 0,
    enabled: 'On',
  });
  const mulQ = fx.add('mul_q', ringModulator, {
    carrierHz: 1,
    depth: 1,
    wetMix: 1,
    spread: 0,
    enabled: 'On',
  });
  const invertQ = fx.add('invert_q', fixedGain, { config: { gain: -1 } });
  const upper = fx.add('upper', sum2);
  const lower = fx.add('lower', sum2);
  const sideband = fx.add('sideband', linearBlend, { mix: options.sideband ?? preset.sideband });
  const wetDry = fx.add('wet_dry', linearBlend, { mix: options.mix ?? preset.mix });

  fx.connect(fx.inputs.audio, hilbert.inputs.audio);
  fx.connect(hilbert.outputs.inPhase, mulI.inputs.carrier);
  fx.connect(osc.outputs.cos, mulI.inputs.modulator);
  fx.connect(hilbert.outputs.quadrature, mulQ.inputs.carrier);
  fx.connect(osc.outputs.sin, mulQ.inputs.modulator);

  // Upper sideband = I*cos - Q*sin; Lower sideband = I*cos + Q*sin.
  fx.connect(mulQ.outputs.out, invertQ.inputs.audio);
  fx.connect(mulI.outputs.out, upper.inputs.a);
  fx.connect(invertQ.outputs.out, upper.inputs.b);
  fx.connect(mulI.outputs.out, lower.inputs.a);
  fx.connect(mulQ.outputs.out, lower.inputs.b);

  fx.connect(lower.outputs.out, sideband.inputs.a);
  fx.connect(upper.outputs.out, sideband.inputs.b);
  fx.connect(fx.inputs.audio, wetDry.inputs.a);
  fx.connect(sideband.outputs.out, wetDry.inputs.b);
  fx.connect(wetDry.outputs.out, fx.outputs.audio);

  fx.expose('Shifter', {
    shiftHz: [osc.parameters.freqHz, { label: 'Shift', unit: 'Hz' }],
    phase: [osc.parameters.phase, { label: 'Osc Phase' }],
    phaseDeg: [hilbert.parameters.phaseDeg, { label: 'Phase Rotate', unit: 'deg' }],
    sideband: [sideband.parameters.mix, { label: 'Lower / Upper' }],
    mix: [wetDry.parameters.mix, { label: 'Mix' }],
  });

  if (options.includePresets ?? true) {
    for (const p of Object.values(FREQUENCY_SHIFTER_PRESETS)) {
      fx.preset(p.label, {
        shiftHz: p.shiftHz,
        phase: p.phase,
        phaseDeg: p.phaseDeg,
        sideband: p.sideband,
        mix: p.mix,
      });
    }
  }
  return fx;
}

/**
 * Create a declarative Dual-Envelope Transient Shaper composed from fast + slow
 * `envelopeControl`s, `cvMath(Subtract)`, two `modulatedGain` VCAs, and `linearBlend`.
 */
export function createTransientShaperEngine(options = {}) {
  const presetKey = options.preset ?? 'punch';
  const preset = TRANSIENT_SHAPER_PRESETS[presetKey];
  if (!preset) {
    throw new RangeError(
      `Unknown transient shaper preset "${presetKey}". Available presets: ${Object.keys(TRANSIENT_SHAPER_PRESETS).join(', ')}`,
    );
  }
  const fx = createEffect({
    id: options.id ?? `manifold-transient-${presetKey}`,
    name: options.name ?? `Manifold ${preset.label}`,
  });

  const fastEnv = fx.add('fast_env', envelopeControl, {
    attackMs: options.fastAttackMs ?? preset.fastAttackMs,
    releaseMs: options.fastReleaseMs ?? preset.fastReleaseMs,
    sensitivity: 1,
    highpassHz: 30,
    mode: 'Peak',
  });
  const slowEnv = fx.add('slow_env', envelopeControl, {
    attackMs: options.slowAttackMs ?? preset.slowAttackMs,
    releaseMs: options.slowReleaseMs ?? preset.slowReleaseMs,
    sensitivity: 1,
    highpassHz: 30,
    mode: 'RMS',
  });
  const diff = fx.add('env_diff', cvMath, { operation: 'Subtract' });
  const attackVca = fx.add('attack_vca', modulatedGain, {
    base: 1,
    depth: options.attack ?? preset.attack,
  });
  const sustainVca = fx.add('sustain_vca', modulatedGain, {
    base: 1,
    depth: options.sustain ?? preset.sustain,
  });
  const wetDry = fx.add('wet_dry', linearBlend, { mix: options.mix ?? preset.mix });

  fx.connect(fx.inputs.audio, fastEnv.inputs.audio);
  fx.connect(fx.inputs.audio, slowEnv.inputs.audio);
  fx.connect(fastEnv.outputs.out, diff.inputs.a);
  fx.connect(slowEnv.outputs.out, diff.inputs.b);

  fx.connect(fx.inputs.audio, attackVca.inputs.audio);
  fx.connect(diff.outputs.out, attackVca.inputs.cv);
  fx.connect(attackVca.outputs.out, sustainVca.inputs.audio);
  fx.connect(slowEnv.outputs.out, sustainVca.inputs.cv);

  fx.connect(fx.inputs.audio, wetDry.inputs.a);
  fx.connect(sustainVca.outputs.out, wetDry.inputs.b);
  fx.connect(wetDry.outputs.out, fx.outputs.audio);

  fx.expose('Transient', {
    attack: [attackVca.parameters.depth, { label: 'Attack' }],
    sustain: [sustainVca.parameters.depth, { label: 'Sustain' }],
    fastAttackMs: [fastEnv.parameters.attackMs, { label: 'Fast Atk', unit: 'ms', scale: 'log' }],
    fastReleaseMs: [fastEnv.parameters.releaseMs, { label: 'Fast Rel', unit: 'ms', scale: 'log' }],
    slowAttackMs: [slowEnv.parameters.attackMs, { label: 'Slow Atk', unit: 'ms', scale: 'log' }],
    slowReleaseMs: [slowEnv.parameters.releaseMs, { label: 'Slow Rel', unit: 'ms', scale: 'log' }],
    mix: [wetDry.parameters.mix, { label: 'Mix' }],
  });

  if (options.includePresets ?? true) {
    for (const p of Object.values(TRANSIENT_SHAPER_PRESETS)) {
      fx.preset(p.label, {
        attack: p.attack,
        sustain: p.sustain,
        fastAttackMs: p.fastAttackMs,
        fastReleaseMs: p.fastReleaseMs,
        slowAttackMs: p.slowAttackMs,
        slowReleaseMs: p.slowReleaseMs,
        mix: p.mix,
      });
    }
  }
  return fx;
}

export const DYNAMIC_EQ_PRESETS = Object.freeze({
  resonanceTamer: Object.freeze({
    label: 'Resonance Tamer',
    mix: 1,
    bands: Object.freeze([
      Object.freeze({
        name: 'Low',
        freqHz: 220,
        q: 3.0,
        mode: 'DownwardComp',
        thresholdDb: -22,
        ratio: 4,
        kneeDb: 4,
        rangeDb: 12,
        staticGainDb: 0,
        floorDb: -90,
        attackMs: 6,
        releaseMs: 90,
        detectorMode: 'RMS',
      }),
      Object.freeze({
        name: 'Mid',
        freqHz: 2400,
        q: 4.0,
        mode: 'DownwardComp',
        thresholdDb: -24,
        ratio: 5,
        kneeDb: 4,
        rangeDb: 14,
        staticGainDb: 0,
        floorDb: -90,
        attackMs: 4,
        releaseMs: 70,
        detectorMode: 'RMS',
      }),
      Object.freeze({
        name: 'High',
        freqHz: 6800,
        q: 3.5,
        mode: 'DownwardComp',
        thresholdDb: -24,
        ratio: 5,
        kneeDb: 4,
        rangeDb: 12,
        staticGainDb: 0,
        floorDb: -90,
        attackMs: 2,
        releaseMs: 55,
        detectorMode: 'Peak',
      }),
    ]),
  }),
  deEsser: Object.freeze({
    label: 'Dynamic De-Esser',
    mix: 1,
    bands: Object.freeze([
      Object.freeze({
        name: 'Sibilance',
        freqHz: 6500,
        q: 3.2,
        mode: 'DownwardComp',
        thresholdDb: -24,
        ratio: 6,
        kneeDb: 3,
        rangeDb: 14,
        staticGainDb: 0,
        floorDb: -90,
        attackMs: 1.5,
        releaseMs: 45,
        detectorMode: 'Peak',
      }),
    ]),
  }),
  vocalClarity: Object.freeze({
    label: 'Vocal Clarity',
    mix: 1,
    bands: Object.freeze([
      Object.freeze({
        name: 'Mud',
        freqHz: 280,
        q: 2.2,
        mode: 'DownwardComp',
        thresholdDb: -22,
        ratio: 3.5,
        kneeDb: 6,
        rangeDb: 9,
        staticGainDb: 0,
        floorDb: -90,
        attackMs: 10,
        releaseMs: 120,
        detectorMode: 'RMS',
      }),
      Object.freeze({
        name: 'Presence',
        freqHz: 3500,
        q: 1.8,
        mode: 'UpwardComp',
        thresholdDb: -26,
        ratio: 2.5,
        kneeDb: 6,
        rangeDb: 6,
        staticGainDb: 0,
        floorDb: -60,
        attackMs: 12,
        releaseMs: 140,
        detectorMode: 'RMS',
      }),
    ]),
  }),
  bassTightener: Object.freeze({
    label: 'Bass Tightener',
    mix: 1,
    bands: Object.freeze([
      Object.freeze({
        name: 'Sub',
        freqHz: 75,
        q: 1.8,
        mode: 'DownwardComp',
        thresholdDb: -20,
        ratio: 4,
        kneeDb: 4,
        rangeDb: 10,
        staticGainDb: 0,
        floorDb: -90,
        attackMs: 15,
        releaseMs: 140,
        detectorMode: 'RMS',
      }),
      Object.freeze({
        name: 'LowMid',
        freqHz: 180,
        q: 2.4,
        mode: 'DownwardComp',
        thresholdDb: -22,
        ratio: 3.5,
        kneeDb: 4,
        rangeDb: 8,
        staticGainDb: 0,
        floorDb: -90,
        attackMs: 8,
        releaseMs: 100,
        detectorMode: 'RMS',
      }),
    ]),
  }),
});

/**
 * Create a declarative Multi-Band Dynamic EQ Engine composed purely from atomic primitives:
 * per-band sidechain `biquad(Bandpass)` -> `envelopeControl` -> `gainComputer(gainDb)`
 * wired directly into a series `biquad(Peak)` filter's `gainDb` parameter, plus `linearBlend`.
 *
 * Isolates dynamic attenuation or upward lift to each band's bell without perturbing
 * unaffected frequency bands or introducing monolithic EQ Wasm bloat.
 */
export function createDynamicEqEngine(options = {}) {
  const presetKey = options.preset ?? 'resonanceTamer';
  const preset = DYNAMIC_EQ_PRESETS[presetKey];
  if (!preset) {
    throw new RangeError(
      `Unknown dynamic EQ preset "${presetKey}". Available presets: ${Object.keys(DYNAMIC_EQ_PRESETS).join(', ')}`,
    );
  }
  const bands =
    Array.isArray(options.bands) && options.bands.length > 0 ? options.bands : preset.bands;
  if (bands.length > 8) {
    throw new RangeError(`createDynamicEqEngine supports 1..8 bands, received ${bands.length}`);
  }

  if (options.externalKey !== undefined && typeof options.externalKey !== 'boolean') {
    throw new TypeError('externalKey must be a boolean');
  }
  const config = {
    id: options.id ?? `manifold-dynamic-eq-${presetKey}`,
    name: options.name ?? `Manifold ${preset.label}`,
  };
  const fx = options.externalKey ? createDevice(config) : createEffect(config);
  if (options.externalKey) {
    fx.input('audio', audio.stereo);
    fx.input('key', audio.stereo);
    fx.output('audio', audio.stereo);
  }
  const detectorInput = options.externalKey ? fx.inputs.key : fx.inputs.audio;

  const wetDry = fx.add('wet_dry', linearBlend, { mix: options.mix ?? preset.mix });
  let chainNode = fx.inputs.audio;

  bands.forEach((rawBand, idx) => {
    const n = idx + 1;
    const band = {
      name: rawBand.name ?? `Band ${n}`,
      freqHz: rawBand.freqHz ?? 1000,
      q: rawBand.q ?? 3.0,
      detectorQ: rawBand.detectorQ ?? rawBand.q ?? 3.0,
      filterMode: rawBand.filterMode ?? 'Peak',
      mode: rawBand.mode ?? 'DownwardComp',
      thresholdDb: rawBand.thresholdDb ?? -22,
      ratio: rawBand.ratio ?? 4,
      kneeDb: rawBand.kneeDb ?? 4,
      rangeDb: rawBand.rangeDb ?? 12,
      staticGainDb: rawBand.staticGainDb ?? 0,
      floorDb: rawBand.floorDb ?? -90,
      attackMs: rawBand.attackMs ?? 5,
      releaseMs: rawBand.releaseMs ?? 80,
      detectorMode: rawBand.detectorMode ?? 'RMS',
    };

    const scFilter = fx.add(`b${n}_sc`, biquad, {
      mode: 'Bandpass',
      freqHz: rawBand.detectorHz ?? band.freqHz,
      q: band.detectorQ,
      gainDb: 0,
      mix: 1,
    });
    const detector = fx.add(`b${n}_det`, envelopeControl, {
      attackMs: band.attackMs,
      releaseMs: band.releaseMs,
      sensitivity: 1,
      highpassHz: 20,
      mode: band.detectorMode,
    });
    const computer = fx.add(`b${n}_gc`, gainComputer, {
      mode: band.mode,
      thresholdDb: band.thresholdDb,
      ratio: band.ratio,
      kneeDb: band.kneeDb,
      hysteresisDb: 0,
      rangeDb: band.rangeDb,
      makeupDb: band.staticGainDb,
      floorDb: band.floorDb,
    });
    const eqBand = fx.add(`b${n}_eq`, biquad, {
      mode: band.filterMode,
      freqHz: band.freqHz,
      q: band.q,
      gainDb: band.staticGainDb,
      mix: 1,
    });

    // By default a swept band must listen at the same frequency it cuts.
    // A separately tuned key (e.g. bass triggering a presence dip) stays fixed.
    const center = fx.add(`b${n}_center`, controlValue, { value: band.freqHz });
    fx.connect(center.outputs.out, eqBand.inputs.freqHz);
    if (rawBand.detectorHz == null) fx.connect(center.outputs.out, scFilter.inputs.freqHz);
    fx.chain(detectorInput, scFilter, detector);
    fx.connect(detector.outputs.out, computer.inputs.level);
    fx.connect(computer.outputs.gainDb, eqBand.parameters.gainDb);

    fx.connect(chainNode, eqBand.inputs.audio);
    chainNode = eqBand.outputs.out;

    fx.expose(band.name, {
      [`band${n}FreqHz`]: [
        center.parameters.value,
        {
          label: `${band.name} Freq`,
          unit: 'Hz',
          scale: 'log',
          min: eqBand.parameters.freqHz.min,
          max: eqBand.parameters.freqHz.max,
        },
      ],
      [`band${n}Q`]: [eqBand.parameters.q, { label: `${band.name} Q`, scale: 'log' }],
      [`band${n}ThresholdDb`]: [
        computer.parameters.thresholdDb,
        { label: `${band.name} Thresh`, unit: 'dB' },
      ],
      [`band${n}Ratio`]: [computer.parameters.ratio, { label: `${band.name} Ratio`, scale: 'log' }],
      [`band${n}RangeDb`]: [
        computer.parameters.rangeDb,
        { label: `${band.name} Range`, unit: 'dB' },
      ],
      [`band${n}StaticGainDb`]: [
        computer.parameters.makeupDb,
        { label: `${band.name} Gain`, unit: 'dB' },
      ],
      [`band${n}AttackMs`]: [
        detector.parameters.attackMs,
        { label: `${band.name} Atk`, unit: 'ms', scale: 'log' },
      ],
      [`band${n}ReleaseMs`]: [
        detector.parameters.releaseMs,
        { label: `${band.name} Rel`, unit: 'ms', scale: 'log' },
      ],
    });
  });

  fx.connect(fx.inputs.audio, wetDry.inputs.a);
  fx.connect(chainNode, wetDry.inputs.b);
  fx.connect(wetDry.outputs.out, fx.outputs.audio);

  fx.expose('Output', {
    mix: [wetDry.parameters.mix, { label: 'Mix' }],
  });

  return fx;
}
