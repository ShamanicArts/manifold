// @ts-self-types="./spectral-engines.d.ts"
/**
 * Declarative Spectral, Filterbank & Pitch-Tracked Engines composed purely from
 * Manifold's atomic DSP primitives (`biquad`, `envelopeControl`, `modulatedGain`,
 * `mixer`, `pitchDetector`, `cvMath`, `hilbertTransform`, `quadratureOsc`,
 * `ringModulator`, `fixedGain`, `sum2`, `linearBlend`).
 *
 * Every builder returns a normal `Device` — inspectable, nestable, automatable,
 * with per-band insert hooks and zero audio-thread JS.
 */

import { audio, createDevice, createEffect } from './device.js';
import {
  biquad,
  controlValue,
  cvMath,
  envelopeControl,
  fixedGain,
  hilbertTransform,
  linearBlend,
  mixer,
  modulatedGain,
  pitchDetector,
  pitchSyncMangler,
  slewControl,
  quadratureOsc,
  ringModulator,
  sum2,
} from './device-primitives.js';

export const VOCODER_PRESETS = Object.freeze({
  classic8: Object.freeze({
    label: 'Classic 8-Band',
    bands: 8,
    lowHz: 140,
    highHz: 6400,
    q: 4.5,
    attackMs: 8,
    releaseMs: 45,
    sensitivity: 4.5,
    sibilanceHz: 5500,
    sibilanceLevel: 0.2,
    mix: 1,
  }),
  crisp12: Object.freeze({
    label: 'Crisp 12-Band',
    bands: 12,
    lowHz: 120,
    highHz: 8200,
    q: 6.0,
    attackMs: 5,
    releaseMs: 35,
    sensitivity: 5.5,
    sibilanceHz: 6000,
    sibilanceLevel: 0.25,
    mix: 1,
  }),
  warm6: Object.freeze({
    label: 'Warm 6-Band',
    bands: 6,
    lowHz: 180,
    highHz: 4800,
    q: 3.2,
    attackMs: 14,
    releaseMs: 75,
    sensitivity: 3.5,
    sibilanceHz: 5000,
    sibilanceLevel: 0.1,
    mix: 1,
  }),
});

export const FILTER_BANK_PRESETS = Object.freeze({
  harmonic: Object.freeze({
    label: 'Harmonic Resonator',
    frequencies: Object.freeze([220, 440, 660, 880, 1320, 1760, 2640, 3520]),
    q: 8.0,
    stereoSpread: 0.65,
    mix: 0.85,
  }),
  vowelAh: Object.freeze({
    label: 'Vowel Formant',
    frequencies: Object.freeze([730, 1090, 2440, 3300]),
    q: 7.5,
    stereoSpread: 0.35,
    mix: 0.9,
  }),
  octaveBank: Object.freeze({
    label: 'Octave Filterbank',
    frequencies: Object.freeze([110, 220, 440, 880, 1760, 3520, 7040]),
    q: 5.0,
    stereoSpread: 0.8,
    mix: 0.8,
  }),
  metallic: Object.freeze({
    label: 'Inharmonic Metallic',
    frequencies: Object.freeze([310, 587, 941, 1483, 2111, 3191, 4637, 6823]),
    q: 14.0,
    stereoSpread: 0.9,
    mix: 0.75,
  }),
});

export const HARMONIC_SHIFTER_PRESETS = Object.freeze({
  octaveUp: Object.freeze({
    label: 'Octave Harmonic Shift',
    ratio: 1.0,
    sideband: 1.0,
    phaseDeg: 0,
    mix: 0.65,
  }),
  fifthUp: Object.freeze({
    label: 'Fifth Harmonic Shift',
    ratio: 0.5,
    sideband: 1.0,
    phaseDeg: 0,
    mix: 0.6,
  }),
  subHarmonic: Object.freeze({
    label: 'Sub-Harmonic Mirror',
    ratio: 0.5,
    sideband: 0.0,
    phaseDeg: 0,
    mix: 0.6,
  }),
  dualOvertone: Object.freeze({
    label: 'Dual Overtone Ring',
    ratio: 1.0,
    sideband: 0.5,
    phaseDeg: 0,
    mix: 0.55,
  }),
});

function logSpacedFrequencies(count, lowHz, highHz) {
  const freqs = [];
  const lo = Math.max(40, lowHz);
  const hi = Math.max(lo * 1.2, highHz);
  for (let i = 0; i < count; i += 1) {
    const t = count <= 1 ? 0.5 : i / (count - 1);
    freqs.push(lo * Math.pow(hi / lo, t));
  }
  return freqs;
}

/**
 * Create a declarative N-band stereo Vocoder composed purely from atomic
 * `biquad` (Bandpass + Highpass sibilance), `envelopeControl`, `modulatedGain`,
 * `mixer`, and `linearBlend`, with optional per-band `bandInsert(index, out, dev)`.
 */
export function createVocoderEngine(options = {}) {
  const presetKey = options.preset ?? 'classic8';
  const preset = VOCODER_PRESETS[presetKey];
  if (!preset) {
    throw new RangeError(
      `Unknown vocoder preset "${presetKey}". Available presets: ${Object.keys(VOCODER_PRESETS).join(', ')}`,
    );
  }
  const bandCount = Math.max(2, Math.min(16, Math.round(options.bands ?? preset.bands)));
  const lowHz = options.lowHz ?? preset.lowHz;
  const highHz = options.highHz ?? preset.highHz;
  const freqs = logSpacedFrequencies(bandCount, lowHz, highHz);
  const q = options.q ?? preset.q;
  const attackMs = options.attackMs ?? preset.attackMs;
  const releaseMs = options.releaseMs ?? preset.releaseMs;
  const sensitivity = options.sensitivity ?? preset.sensitivity;

  const dev = createDevice({
    id: options.id ?? `manifold-vocoder-${presetKey}`,
    name: options.name ?? `Manifold ${preset.label}`,
  });
  dev.input('carrier', audio.stereo);
  dev.input('modulator', audio.stereo);
  dev.output('audio', audio.stereo);

  const sumInit = { masterLevel: 1 };
  for (let i = 0; i < bandCount; i += 1) {
    sumInit[`input${i + 1}Gain`] = 1;
  }
  sumInit[`input${bandCount + 1}Gain`] = options.sibilanceLevel ?? preset.sibilanceLevel;
  const sum = dev.add('band_sum', mixer, sumInit);
  const wetDry = dev.add('wet_dry', linearBlend, { mix: options.mix ?? preset.mix });

  // One published value per bank parameter. Drive every lane in physical
  // units so a saved control change is equivalent to the constructor option.
  const attack = dev.add('bank_attack', controlValue, { value: attackMs });
  const release = dev.add('bank_release', controlValue, { value: releaseMs });
  const sense = dev.add('bank_sensitivity', controlValue, { value: sensitivity });
  const width = dev.add('bank_q', controlValue, { value: q });
  const controls = {};
  function link(name, source, target, label, unit) {
    dev.connect(source.outputs.out, target.inputs[name]);
    const { min, max } = target.parameters[name];
    return [source.parameters.value, { label, min, max, ...(unit ? { unit, scale: 'log' } : {}) }];
  }
  for (let i = 0; i < bandCount; i += 1) {
    const hz = freqs[i];
    const modBp = dev.add(`mod_bp_${i + 1}`, biquad, {
      mode: 'Bandpass',
      freqHz: hz,
      q,
      mix: 1,
    });
    const det = dev.add(`mod_env_${i + 1}`, envelopeControl, {
      attackMs,
      releaseMs,
      sensitivity,
      highpassHz: 15,
      mode: 'RMS',
    });
    const carBp = dev.add(`car_bp_${i + 1}`, biquad, {
      mode: 'Bandpass',
      freqHz: hz,
      q,
      mix: 1,
    });
    const vca = dev.add(`band_vca_${i + 1}`, modulatedGain, { base: 0, depth: 1 });

    dev.connect(dev.inputs.modulator, modBp.inputs.audio);
    dev.connect(modBp.outputs.out, det.inputs.audio);
    dev.connect(dev.inputs.carrier, carBp.inputs.audio);
    dev.connect(carBp.outputs.out, vca.inputs.audio);
    dev.connect(det.outputs.out, vca.inputs.cv);

    let stage = vca;
    if (options.bandInsert) {
      const inserted = options.bandInsert(i, vca.outputs.out, dev);
      if (inserted) stage = inserted;
    }
    dev.connect(stage, sum.inputs[`in-${i + 1}`]);
    controls.attackMs = link('attackMs', attack, det, 'Attack', 'ms');
    controls.releaseMs = link('releaseMs', release, det, 'Release', 'ms');
    controls.sensitivity = link('sensitivity', sense, det, 'Sensitivity');
    controls.bandQ = link('q', width, carBp, 'Band Q');
    dev.connect(width.outputs.out, modBp.inputs.q);
  }

  // Unvoiced sibilance highpass feed from modulator.
  const sibHpf = dev.add('sib_hpf', biquad, {
    mode: 'Highpass',
    freqHz: options.sibilanceHz ?? preset.sibilanceHz,
    q: 0.707,
    mix: 1,
  });
  dev.connect(dev.inputs.modulator, sibHpf.inputs.audio);
  dev.connect(sibHpf.outputs.out, sum.inputs[`in-${bandCount + 1}`]);

  dev.connect(dev.inputs.carrier, wetDry.inputs.a);
  dev.connect(sum.outputs.out, wetDry.inputs.b);
  dev.connect(wetDry.outputs.out, dev.outputs.audio);

  dev.expose('Vocoder', {
    ...controls,
    sibilanceHz: [sibHpf.parameters.freqHz, { label: 'Sibilance Hz', unit: 'Hz', scale: 'log' }],
    sibilanceLevel: [sum.parameters[`input${bandCount + 1}Gain`], { label: 'Sibilance' }],
    mix: [wetDry.parameters.mix, { label: 'Mix' }],
  });

  return dev;
}

/**
 * Create a declarative parallel resonant Filter Bank Engine composed from
 * N `biquad` (Bandpass) bands with stereo alternating pan across `mixer`
 * and optional per-band `bandInsert(index, out, fx)`.
 */
export function createFilterBankEngine(options = {}) {
  const presetKey = options.preset ?? 'harmonic';
  const preset = FILTER_BANK_PRESETS[presetKey];
  if (!preset) {
    throw new RangeError(
      `Unknown filter bank preset "${presetKey}". Available presets: ${Object.keys(FILTER_BANK_PRESETS).join(', ')}`,
    );
  }
  const freqs = (options.frequencies ?? preset.frequencies).slice(0, 16);
  if (!freqs.length) {
    throw new RangeError('createFilterBankEngine requires at least one band frequency');
  }
  const q = options.q ?? preset.q;
  const spread = options.stereoSpread ?? preset.stereoSpread;

  const fx = createEffect({
    id: options.id ?? `manifold-filterbank-${presetKey}`,
    name: options.name ?? `Manifold ${preset.label}`,
  });

  const sumInit = { masterLevel: 1 };
  for (let i = 0; i < freqs.length; i += 1) {
    const sign = i % 2 === 0 ? -1 : 1;
    const t = freqs.length <= 1 ? 0 : (i / (freqs.length - 1)) * 0.5 + 0.5;
    sumInit[`input${i + 1}Gain`] = 1 / Math.sqrt(freqs.length);
    sumInit[`input${i + 1}Pan`] = Math.max(-1, Math.min(1, sign * spread * t));
  }
  const sum = fx.add('bank_mix', mixer, sumInit);
  const wetDry = fx.add('wet_dry', linearBlend, { mix: options.mix ?? preset.mix });

  const bandNodes = [];
  for (let i = 0; i < freqs.length; i += 1) {
    const bp = fx.add(`band_${i + 1}`, biquad, {
      mode: 'Bandpass',
      freqHz: freqs[i],
      q,
      mix: 1,
    });
    fx.connect(fx.inputs.audio, bp.inputs.audio);
    let stage = bp;
    if (options.bandInsert) {
      const inserted = options.bandInsert(i, bp.outputs.out, fx);
      if (inserted) stage = inserted;
    }
    fx.connect(stage, sum.inputs[`in-${i + 1}`]);
    bandNodes.push(bp);
  }

  fx.connect(fx.inputs.audio, wetDry.inputs.a);
  fx.connect(sum.outputs.out, wetDry.inputs.b);
  fx.connect(wetDry.outputs.out, fx.outputs.audio);

  const controls = {
    mix: [wetDry.parameters.mix, { label: 'Mix' }],
    masterLevel: [sum.parameters.masterLevel, { label: 'Output' }],
  };
  for (let i = 0; i < bandNodes.length; i += 1) {
    controls[`band${i + 1}Hz`] = [
      bandNodes[i].parameters.freqHz,
      { label: `Band ${i + 1} Hz`, unit: 'Hz', scale: 'log' },
    ];
    controls[`band${i + 1}Level`] = [
      sum.parameters[`input${i + 1}Gain`],
      { label: `Band ${i + 1}` },
    ];
  }
  fx.expose('Filter Bank', controls);

  return fx;
}

/**
 * Create a declarative pitch-tracked Harmonic Ratio Shifter composed purely from
 * `pitchDetector` -> `cvMath(Multiply)` -> `quadratureOsc` + `hilbertTransform` +
 * 2× `ringModulator` + `fixedGain(-1)` + `sum2` + `linearBlend`.
 */
export function createHarmonicShifterEngine(options = {}) {
  const presetKey = options.preset ?? 'octaveUp';
  const preset = HARMONIC_SHIFTER_PRESETS[presetKey];
  if (!preset) {
    throw new RangeError(
      `Unknown harmonic shifter preset "${presetKey}". Available presets: ${Object.keys(HARMONIC_SHIFTER_PRESETS).join(', ')}`,
    );
  }
  const fx = createEffect({
    id: options.id ?? `manifold-harmonic-shifter-${presetKey}`,
    name: options.name ?? `Manifold ${preset.label}`,
  });

  const tracker = fx.add('pitch', pitchDetector, {
    minHz: options.minHz ?? 60,
    maxHz: options.maxHz ?? 1600,
    threshold: 0.35,
  });
  const ratioScale = fx.add('ratio_scale', cvMath, {
    operation: 'Multiply',
    constant: options.ratio ?? preset.ratio,
  });
  const hilbert = fx.add('hilbert', hilbertTransform, {
    phaseDeg: options.phaseDeg ?? preset.phaseDeg,
  });
  const osc = fx.add('osc', quadratureOsc, { freqHz: 0, phase: 0, level: 1 });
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

  fx.connect(fx.inputs.audio, tracker.inputs.audio);
  fx.connect(tracker.outputs.freqHz, ratioScale.inputs.a);
  fx.connect(ratioScale.outputs.out, osc.inputs.freqHz);

  fx.connect(fx.inputs.audio, hilbert.inputs.audio);
  fx.connect(hilbert.outputs.inPhase, mulI.inputs.carrier);
  fx.connect(osc.outputs.cos, mulI.inputs.modulator);
  fx.connect(hilbert.outputs.quadrature, mulQ.inputs.carrier);
  fx.connect(osc.outputs.sin, mulQ.inputs.modulator);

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

  fx.expose('Harmonic Shifter', {
    ratio: [ratioScale.parameters.constant, { label: 'Shift Ratio', min: -4, max: 4 }],
    sideband: [sideband.parameters.mix, { label: 'Lower / Upper' }],
    phaseDeg: [hilbert.parameters.phaseDeg, { label: 'Phase Rotate', unit: 'deg' }],
    mix: [wetDry.parameters.mix, { label: 'Mix' }],
  });

  if (options.includePresets ?? true) {
    for (const p of Object.values(HARMONIC_SHIFTER_PRESETS)) {
      fx.preset(p.label, {
        ratio: p.ratio,
        sideband: p.sideband,
        phaseDeg: p.phaseDeg,
        mix: p.mix,
      });
    }
  }
  return fx;
}

/**
 * Predict a single fundamental and fade the pitch-shifted branch in only
 * while the detector considers it voiced. Keep the direct branch available
 * for attacks, fricatives and uncertain pitch. Both paths run continuously.
 */
export function createVoicedShiftEngine(options = {}) {
  const fx = createEffect({
    id: options.id ?? 'manifold-voiced-shift',
    name: options.name ?? 'Voiced Shift',
  });
  const tracker = fx.add('tracker', pitchDetector, {
    minHz: options.minHz ?? 70,
    maxHz: options.maxHz ?? 900,
    threshold: options.threshold ?? 0.15,
    glideMs: options.glideMs ?? 8,
  });
  const shifter = fx.add('shift', pitchSyncMangler, {
    pitchSemitones: options.pitchSemitones ?? 7,
    formantShift: options.formantShift ?? 0,
    smoothGrains: options.smoothGrains ?? 0.25,
    mix: 1,
  });
  const envelope = fx.add('transition', slewControl, {
    riseSamples: options.riseSamples ?? 240,
    fallSamples: options.fallSamples ?? 96,
  });
  // Audio-rate CV keeps the transition independent of host block splits.
  // A scalar blend parameter would sample only the start of each span.
  const direct = fx.add('direct', modulatedGain, { base: 1, depth: -1 });
  const shifted = fx.add('voiced', modulatedGain, { base: 0, depth: 1 });
  const blend = fx.add('blend', sum2);
  fx.connect(fx.inputs.audio, tracker.inputs.audio);
  fx.connect(fx.inputs.audio, shifter.inputs.audio);
  fx.connect(tracker.outputs.freqHz, shifter.inputs.detectedHz);
  fx.connect(tracker.outputs.gate, envelope.inputs.cv);
  fx.connect(envelope.outputs.out, direct.inputs.cv);
  fx.connect(envelope.outputs.out, shifted.inputs.cv);
  fx.connect(fx.inputs.audio, direct.inputs.audio);
  fx.connect(shifter.outputs.out, shifted.inputs.audio);
  fx.connect(direct.outputs.out, blend.inputs.a);
  fx.connect(shifted.outputs.out, blend.inputs.b);
  fx.connect(blend.outputs.out, fx.outputs.audio);
  fx.expose('Voiced', {
    pitchSemitones: [shifter.parameters.pitchSemitones, { label: 'Pitch', unit: 'st' }],
    formantShift: [shifter.parameters.formantShift, { label: 'Formant', unit: 'st' }],
    smoothGrains: [shifter.parameters.smoothGrains, { label: 'Smooth' }],
    threshold: [tracker.parameters.threshold, { label: 'Pitch threshold' }],
  });
  return fx;
}
