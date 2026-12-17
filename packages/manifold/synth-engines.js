/**
 * Composable Modern Synthesis Engines built purely from Manifold's core, FX,
 * and Synth pack primitives (`wavetableOsc`, `fmOperator`, `analogFilter`,
 * `wavefolder`, `modalBank`, `fdnTank`, `adsr`, `adEnvelope`, `lfo`).
 *
 * Every engine returns a normal `Device` — inspectable, nestable, automatable,
 * and exportable directly to CLAP, VST3, standalone, or browser AudioWorklet
 * with zero audio-thread JS.
 */

import { createInstrument } from './device.js';
import {
  adEnvelope,
  adsr,
  analogFilter,
  attenuverterBias,
  cvMath,
  fdnTank,
  fixedGain,
  fmOperator,
  lfo,
  modalBank,
  noise,
  sum2,
  svf,
  wavefolder,
  wavetableOsc,
} from './device-primitives.js';

export const WAVETABLE_SYNTH_PRESETS = Object.freeze({
  pad: Object.freeze({
    label: 'Lush Formant Pad',
    table: 'FormantVowel',
    tablePos: 0.35,
    warpMode: 'Bend',
    warp: 0.25,
    unison: 5,
    detuneCents: 22,
    spread: 0.9,
    lfoRateHz: 0.35,
    lfoDepth: 0.28,
    foldTopology: 'Buchla',
    folds: 1.4,
    foldSymmetry: 0.0,
    foldMix: 0.0,
    filterTopology: 'SemMorph',
    cutoffHz: 1100,
    envAmountHz: 1800,
    resonance: 0.32,
    driveDb: 3.0,
    bassComp: 0.6,
    filterMorph: 0.0,
    filtAttack: 0.28,
    filtDecay: 1.6,
    attack: 0.22,
    decay: 0.6,
    sustain: 0.82,
    release: 0.9,
    reverbMix: 0.35,
  }),
  acid: Object.freeze({
    label: 'Acid 303 Squelch',
    table: 'AcidPWM',
    tablePos: 0.65,
    warpMode: 'PWM',
    warp: 0.35,
    unison: 1,
    detuneCents: 0,
    spread: 0.0,
    lfoRateHz: 0.6,
    lfoDepth: 0.08,
    foldTopology: 'Serge',
    folds: 2.0,
    foldSymmetry: 0.15,
    foldMix: 0.15,
    filterTopology: 'Diode303',
    cutoffHz: 320,
    envAmountHz: 4200,
    resonance: 0.78,
    driveDb: 9.0,
    bassComp: 0.45,
    filterMorph: 0.0,
    filtAttack: 0.004,
    filtDecay: 0.22,
    attack: 0.003,
    decay: 0.26,
    sustain: 0.2,
    release: 0.12,
    reverbMix: 0.12,
  }),
  westcoast: Object.freeze({
    label: 'Buchla Fold Pluck',
    table: 'BasicShapes',
    tablePos: 0.0,
    warpMode: 'Fold',
    warp: 0.22,
    unison: 2,
    detuneCents: 8,
    spread: 0.55,
    lfoRateHz: 1.2,
    lfoDepth: 0.0,
    foldTopology: 'Buchla',
    folds: 4.8,
    foldSymmetry: 0.28,
    foldMix: 0.85,
    filterTopology: 'Ladder24',
    cutoffHz: 650,
    envAmountHz: 4800,
    resonance: 0.25,
    driveDb: 2.0,
    bassComp: 0.7,
    filterMorph: 0.4,
    filtAttack: 0.002,
    filtDecay: 0.35,
    attack: 0.002,
    decay: 0.42,
    sustain: 0.08,
    release: 0.35,
    reverbMix: 0.24,
  }),
  bass: Object.freeze({
    label: 'Moog Sub Growl',
    table: 'SubGrowl',
    tablePos: 0.52,
    warpMode: 'Sync',
    warp: 0.2,
    unison: 3,
    detuneCents: 14,
    spread: 0.35,
    lfoRateHz: 0.9,
    lfoDepth: 0.18,
    foldTopology: 'Chebyshev',
    folds: 2.4,
    foldSymmetry: 0.1,
    foldMix: 0.2,
    filterTopology: 'Ladder24',
    cutoffHz: 280,
    envAmountHz: 2400,
    resonance: 0.48,
    driveDb: 8.0,
    bassComp: 0.95,
    filterMorph: 0.0,
    filtAttack: 0.005,
    filtDecay: 0.28,
    attack: 0.004,
    decay: 0.3,
    sustain: 0.65,
    release: 0.16,
    reverbMix: 0.06,
  }),
  glass: Object.freeze({
    label: 'PPG Hollow Glass',
    table: 'HollowGlass',
    tablePos: 0.6,
    warpMode: 'Quantize',
    warp: 0.18,
    unison: 4,
    detuneCents: 16,
    spread: 0.85,
    lfoRateHz: 0.55,
    lfoDepth: 0.22,
    foldTopology: 'Buchla',
    folds: 1.5,
    foldSymmetry: 0.0,
    foldMix: 0.0,
    filterTopology: 'SallenKey',
    cutoffHz: 2400,
    envAmountHz: 3200,
    resonance: 0.3,
    driveDb: 1.5,
    bassComp: 0.5,
    filterMorph: 0.0,
    filtAttack: 0.01,
    filtDecay: 0.55,
    attack: 0.015,
    decay: 0.45,
    sustain: 0.55,
    release: 0.65,
    reverbMix: 0.32,
  }),
});

export const FM_SYNTH_PRESETS = Object.freeze({
  epiano: Object.freeze({
    label: 'DX Electric Piano',
    car1Waveform: 'Sine',
    car1Ratio: 1.0,
    mod1Waveform: 'Sine',
    mod1Ratio: 1.0,
    mod1Index: 2.4,
    mod1Decay: 0.65,
    mod1Feedback: 0.12,
    car2Waveform: 'Sine',
    car2Ratio: 1.0,
    mod2Waveform: 'Sine',
    mod2Ratio: 14.0,
    mod2Index: 1.1,
    mod2Decay: 0.09,
    mod2Feedback: 0.0,
    branch2Level: 0.32,
    attack: 0.003,
    decay: 1.1,
    sustain: 0.28,
    release: 0.45,
    reverbMix: 0.22,
  }),
  bell: Object.freeze({
    label: 'Tubular FM Bell',
    car1Waveform: 'Sine',
    car1Ratio: 1.0,
    mod1Waveform: 'Sine',
    mod1Ratio: 3.5,
    mod1Index: 4.5,
    mod1Decay: 1.4,
    mod1Feedback: 0.08,
    car2Waveform: 'HalfSine',
    car2Ratio: 2.0,
    mod2Waveform: 'Sine',
    mod2Ratio: 5.41,
    mod2Index: 3.2,
    mod2Decay: 0.45,
    mod2Feedback: 0.15,
    branch2Level: 0.45,
    attack: 0.002,
    decay: 2.2,
    sustain: 0.0,
    release: 1.6,
    reverbMix: 0.34,
  }),
  bass: Object.freeze({
    label: 'TX81Z Lately Bass',
    car1Waveform: 'Sine',
    car1Ratio: 1.0,
    mod1Waveform: 'HalfSine',
    mod1Ratio: 1.0,
    mod1Index: 4.2,
    mod1Decay: 0.18,
    mod1Feedback: 0.55,
    car2Waveform: 'LogSaw',
    car2Ratio: 0.5,
    mod2Waveform: 'AbsSine',
    mod2Ratio: 2.0,
    mod2Index: 2.2,
    mod2Decay: 0.08,
    mod2Feedback: 0.25,
    branch2Level: 0.42,
    attack: 0.002,
    decay: 0.32,
    sustain: 0.35,
    release: 0.1,
    reverbMix: 0.06,
  }),
  brass: Object.freeze({
    label: 'FM Poly Brass',
    car1Waveform: 'Sine',
    car1Ratio: 1.0,
    mod1Waveform: 'Sine',
    mod1Ratio: 1.0,
    mod1Index: 3.8,
    mod1Decay: 0.48,
    mod1Feedback: 0.62,
    car2Waveform: 'Sine',
    car2Ratio: 2.0,
    mod2Waveform: 'AltSine',
    mod2Ratio: 1.0,
    mod2Index: 2.0,
    mod2Decay: 0.35,
    mod2Feedback: 0.35,
    branch2Level: 0.35,
    attack: 0.045,
    decay: 0.45,
    sustain: 0.72,
    release: 0.24,
    reverbMix: 0.2,
  }),
});

export const MODAL_SYNTH_PRESETS = Object.freeze({
  string: Object.freeze({
    label: 'Plucked Harp String',
    geometry: 'String',
    structure: 0.0,
    brightness: 0.72,
    dampingSec: 2.8,
    position: 0.22,
    stereoSpread: 0.65,
    exciterDecay: 0.012,
    malletToneHz: 5200,
    reverbMix: 0.26,
  }),
  marimba: Object.freeze({
    label: 'Rosewood Marimba',
    geometry: 'Bar',
    structure: -0.05,
    brightness: 0.55,
    dampingSec: 0.95,
    position: 0.26,
    stereoSpread: 0.5,
    exciterDecay: 0.007,
    malletToneHz: 2400,
    reverbMix: 0.22,
  }),
  bell: Object.freeze({
    label: 'Bronze Temple Bell',
    geometry: 'Bell',
    structure: 0.06,
    brightness: 0.85,
    dampingSec: 4.5,
    position: 0.18,
    stereoSpread: 0.85,
    exciterDecay: 0.005,
    malletToneHz: 8500,
    reverbMix: 0.34,
  }),
  drum: Object.freeze({
    label: 'Tuned Kettle Drum',
    geometry: 'Membrane',
    structure: -0.1,
    brightness: 0.45,
    dampingSec: 0.65,
    position: 0.32,
    stereoSpread: 0.4,
    exciterDecay: 0.015,
    malletToneHz: 1400,
    reverbMix: 0.18,
  }),
});

/**
 * Composable polyphonic Wavetable + Wavefolder + ZDF Analog Filter synth.
 * Supports custom single-cycle 2D wavetables via `options.wavetable`.
 */
export function createWavetableSynth(options = {}) {
  const presetKey = options.preset ?? 'pad';
  const p = WAVETABLE_SYNTH_PRESETS[presetKey] ?? WAVETABLE_SYNTH_PRESETS.pad;
  const id = options.id ?? `wavetable-synth-${presetKey}`;
  const name = options.name ?? `Wavetable Synth (${p.label})`;
  const voiceCount = options.voices ?? 6;
  const oversample = options.oversample ?? 2;
  const includePresets = options.includePresets ?? true;
  const customFrames = options.wavetable ?? null;

  const synth = createInstrument({ id, name });
  const voices = synth.poly('voices', voiceCount, (voice) => {
    const osc = voice.add('osc', wavetableOsc, {
      table: customFrames ? 'Custom' : (options.table ?? p.table),
      tablePos: options.tablePos ?? p.tablePos,
      warpMode: options.warpMode ?? p.warpMode,
      warp: options.warp ?? p.warp,
      unison: options.unison ?? p.unison,
      detuneCents: options.detuneCents ?? p.detuneCents,
      spread: options.spread ?? p.spread,
      phaseRand: options.phaseRand ?? 0.3,
      level: 0.72,
    });
    if (customFrames) osc.wavetable(customFrames);

    const wtLfo = voice.add('wt_lfo', lfo, {
      waveform: 'sine',
      rate: options.lfoRateHz ?? p.lfoRateHz,
    });
    const wtMod = voice.add('wt_mod', attenuverterBias, {
      amount: options.lfoDepth ?? p.lfoDepth,
      bias: options.tablePos ?? p.tablePos,
    });
    voice.connect(wtLfo.outputs.out, wtMod.inputs.cv);
    voice.connect(wtMod.outputs.out, osc.inputs.tablePos);

    const folder = voice.add('folder', wavefolder, {
      config: { oversample },
      topology: options.foldTopology ?? p.foldTopology,
      folds: options.folds ?? p.folds,
      symmetry: options.foldSymmetry ?? p.foldSymmetry,
      dampHz: options.foldDampHz ?? 14000,
      mix: options.foldMix ?? p.foldMix,
    });

    const filt = voice.add('filter', analogFilter, {
      config: { oversample },
      topology: options.filterTopology ?? p.filterTopology,
      cutoffHz: options.cutoffHz ?? p.cutoffHz,
      resonance: options.resonance ?? p.resonance,
      driveDb: options.driveDb ?? p.driveDb,
      bassComp: options.bassComp ?? p.bassComp,
      morph: options.filterMorph ?? p.filterMorph,
      mix: 1.0,
    });

    const filtEnv = voice.add('filt_env', adEnvelope, {
      attack: options.filtAttack ?? p.filtAttack,
      decay: options.filtDecay ?? p.filtDecay,
      curve: 0.65,
    });
    const envScale = voice.add('env_scale', cvMath, {
      config: { operation: 2, constant: options.envAmountHz ?? p.envAmountHz },
      operation: 2,
      constant: options.envAmountHz ?? p.envAmountHz,
    });
    const cutoffSum = voice.add('cutoff_sum', cvMath, {
      config: { operation: 0, constant: options.cutoffHz ?? p.cutoffHz },
      operation: 0,
      constant: options.cutoffHz ?? p.cutoffHz,
    });

    const amp = voice.add('amp', adsr, {
      attack: options.attack ?? p.attack,
      decay: options.decay ?? p.decay,
      sustain: options.sustain ?? p.sustain,
      release: options.release ?? p.release,
    });

    voice.connect(voice.inputs.pitch, osc.inputs.freqHz);
    voice.connect(voice.inputs.gate, filtEnv.inputs.trigger);
    voice.connect(filtEnv.outputs.level, envScale.inputs.a);
    voice.connect(envScale.outputs.out, cutoffSum.inputs.a);
    voice.connect(cutoffSum.outputs.out, filt.inputs.cutoffHz);
    voice.connect(voice.inputs.gate, amp.inputs.gate);
    voice.level(amp.outputs.level);
    voice.chain(osc, folder, filt, amp, voice.outputs.audio);

    voice.expose('Oscillator', {
      table: osc.parameters.table,
      tablePos: [wtMod.parameters.bias, { min: 0, max: 1, label: 'Table Pos' }],
      warpMode: osc.parameters.warpMode,
      warp: osc.parameters.warp,
      unison: osc.parameters.unison,
      detuneCents: osc.parameters.detuneCents,
      spread: osc.parameters.spread,
      lfoRateHz: wtLfo.parameters.rate,
      lfoDepth: [wtMod.parameters.amount, { min: -0.5, max: 0.5, label: 'LFO Depth' }],
    });
    voice.expose('Wavefolder', {
      foldTopology: folder.parameters.topology,
      folds: folder.parameters.folds,
      foldSymmetry: folder.parameters.symmetry,
      foldMix: folder.parameters.mix,
    });
    voice.expose('Analog Filter', {
      filterTopology: filt.parameters.topology,
      cutoffHz: [
        cutoffSum.parameters.constant,
        { min: 40, max: 16000, scale: 'log', unit: 'Hz', label: 'Cutoff' },
      ],
      envAmountHz: [
        envScale.parameters.constant,
        { min: -6000, max: 12000, unit: 'Hz', label: 'Env Amount' },
      ],
      resonance: filt.parameters.resonance,
      driveDb: filt.parameters.driveDb,
      bassComp: filt.parameters.bassComp,
      filterMorph: filt.parameters.morph,
      filtAttack: filtEnv.parameters.attack,
      filtDecay: filtEnv.parameters.decay,
    });
    voice.expose('Envelope', {
      attack: amp.parameters.attack,
      decay: amp.parameters.decay,
      sustain: amp.parameters.sustain,
      release: amp.parameters.release,
    });
  });

  const space = synth.add('space', fdnTank, {
    topology: 'Hadamard',
    decaySec: 2.6,
    size: 1.05,
    highDampHz: 5600,
    modDepth: 0.35,
    mix: options.reverbMix ?? p.reverbMix,
  });

  synth.chain(synth.inputs.midi, voices, space, synth.outputs.audio);

  const oscC = synth.expose('Oscillator', {
    table: [voices.controls.table, { label: 'Wavetable' }],
    tablePos: [voices.controls.tablePos, { label: 'Table Pos' }],
    warpMode: [voices.controls.warpMode, { label: 'Warp Mode' }],
    warp: [voices.controls.warp, { label: 'Warp' }],
    unison: [voices.controls.unison, { label: 'Unison' }],
    detuneCents: [voices.controls.detuneCents, { label: 'Detune', unit: 'ct' }],
    spread: [voices.controls.spread, { label: 'Spread' }],
    lfoRateHz: [voices.controls.lfoRateHz, { label: 'WT LFO Rate', unit: 'Hz' }],
    lfoDepth: [voices.controls.lfoDepth, { label: 'WT LFO Depth' }],
  });
  const foldC = synth.expose('Wavefolder', {
    foldTopology: [voices.controls.foldTopology, { label: 'Folder' }],
    folds: [voices.controls.folds, { label: 'Folds' }],
    foldSymmetry: [voices.controls.foldSymmetry, { label: 'Symmetry' }],
    foldMix: [voices.controls.foldMix, { label: 'Fold Mix' }],
  });
  const filtC = synth.expose('Analog Filter', {
    filterTopology: [voices.controls.filterTopology, { label: 'Filter' }],
    cutoffHz: [voices.controls.cutoffHz, { label: 'Cutoff', unit: 'Hz', scale: 'log' }],
    envAmountHz: [voices.controls.envAmountHz, { label: 'Env Amt', unit: 'Hz' }],
    resonance: [voices.controls.resonance, { label: 'Resonance' }],
    driveDb: [voices.controls.driveDb, { label: 'Drive', unit: 'dB' }],
    bassComp: [voices.controls.bassComp, { label: 'Bass Comp' }],
    filterMorph: [voices.controls.filterMorph, { label: 'Morph' }],
    filtAttack: [voices.controls.filtAttack, { label: 'Filt Atk', unit: 's' }],
    filtDecay: [voices.controls.filtDecay, { label: 'Filt Dec', unit: 's' }],
  });
  const envC = synth.expose('Envelope & Space', {
    attack: [voices.controls.attack, { label: 'Attack', unit: 's' }],
    decay: [voices.controls.decay, { label: 'Decay', unit: 's' }],
    sustain: [voices.controls.sustain, { label: 'Sustain' }],
    release: [voices.controls.release, { label: 'Release', unit: 's' }],
    reverbMix: [space.parameters.mix, { label: 'Reverb Mix' }],
  });

  const oscStyle = { accent: '#38bdf8', background: '#111b2a', text: '#e0f2fe' };
  const foldStyle = { accent: '#fb923c', background: '#241811', text: '#ffedd5' };
  const filtStyle = { accent: '#f472b6', background: '#261421', text: '#fce7f3' };
  const envStyle = { accent: '#a78bfa', background: '#1b1730', text: '#ede9fe' };

  synth.present((ui, live) => {
    const pos = live.value(oscC.tablePos);
    const warp = live.value(oscC.warp);
    const folds = live.value(foldC.folds);
    const sym = live.value(foldC.foldSymmetry);
    const fMix = live.value(foldC.foldMix);
    const fc = live.value(filtC.cutoffHz);
    const res = live.value(filtC.resonance);
    const morph = live.value(filtC.filterMorph);
    const topo = Math.round(live.value(filtC.filterTopology));

    const wavePts = Array.from({ length: 129 }, (_, i) => {
      const p = i / 128;
      const wp = Math.max(0, Math.min(1, p + 0.25 * warp * Math.sin(2 * Math.PI * p)));
      const sine = Math.sin(2 * Math.PI * wp);
      const saw = 1 - 2 * wp;
      const base = sine * (1 - pos) + saw * pos;
      const folded = Math.sin((base * folds + sym * 0.85) * (Math.PI / 2));
      const y = base * (1 - fMix) + folded * fMix;
      return [p, 0.5 - Math.max(-1, Math.min(1, y)) * 0.42];
    });
    const filtPts = Array.from({ length: 97 }, (_, i) => {
      const x = i / 96;
      const f = 30 * Math.pow(18000 / 30, x);
      const r = f / Math.max(20, fc);
      const q = 0.55 + res * 5.5;
      let mag;
      if (topo === 3) {
        const denom = Math.hypot(1 - r * r, r / q);
        const lp = 1 / denom;
        const hp = (r * r) / denom;
        const bp = r / q / denom;
        mag =
          morph < 0.5
            ? lp * (1 - morph * 2) + (lp + hp) * 0.5 * (morph * 2)
            : (lp + hp) * 0.5 * (2 - morph * 2) + (hp * 0.7 + bp * 0.6) * (morph * 2 - 1);
      } else {
        const poles = topo === 2 ? 1 : 2 - morph * 0.9;
        mag = 1 / Math.pow(Math.hypot(1 - r * r, r / q), poles);
      }
      const db = Math.max(-36, Math.min(14, 20 * Math.log10(Math.max(1e-4, mag))));
      return [x, 1 - (db + 36) / 50];
    });

    ui.curve({
      id: 'wt-wave',
      label: `Waveform · pos ${pos.toFixed(2)} · fold ${folds.toFixed(1)}`,
      group: 'Signal',
      points: wavePts,
      height: 118,
      style: oscStyle,
    });
    ui.curve({
      id: 'wt-filt',
      label: `Analog Filter · ${Math.round(fc)} Hz · res ${res.toFixed(2)}`,
      group: 'Signal',
      points: filtPts,
      height: 118,
      style: filtStyle,
    });

    for (const c of Object.values(oscC)) ui.control(c, { group: 'Oscillator', style: oscStyle });
    for (const c of Object.values(foldC)) ui.control(c, { group: 'Wavefolder', style: foldStyle });
    for (const c of Object.values(filtC))
      ui.control(c, { group: 'Analog Filter', style: filtStyle });
    for (const c of Object.values(envC))
      ui.control(c, { group: 'Envelope & Space', style: envStyle });
    ui.keyboard({ id: 'keyboard', group: 'Play' });
  });

  if (includePresets && !customFrames) {
    for (const preset of Object.values(WAVETABLE_SYNTH_PRESETS)) {
      const { label, ...values } = preset;
      synth.preset(label, values);
    }
  }
  return synth;
}

/**
 * Composable polyphonic 4-operator Thru-Zero / TX81Z FM synthesizer
 * (`(mod1 -> car1) + (mod2 -> car2)` dual-stack topology with per-modulator AD envelopes).
 */
export function createFmSynth(options = {}) {
  const presetKey = options.preset ?? 'epiano';
  const p = FM_SYNTH_PRESETS[presetKey] ?? FM_SYNTH_PRESETS.epiano;
  const id = options.id ?? `fm-synth-${presetKey}`;
  const name = options.name ?? `FM Synth (${p.label})`;
  const voiceCount = options.voices ?? 6;
  const includePresets = options.includePresets ?? true;

  const synth = createInstrument({ id, name });
  const voices = synth.poly('voices', voiceCount, (voice) => {
    const mod1 = voice.add('mod1', fmOperator, {
      waveform: options.mod1Waveform ?? p.mod1Waveform,
      ratio: options.mod1Ratio ?? p.mod1Ratio,
      level: 1.0,
      feedback: options.mod1Feedback ?? p.mod1Feedback,
    });
    const mod1Env = voice.add('mod1_env', adEnvelope, {
      attack: 0.002,
      decay: options.mod1Decay ?? p.mod1Decay,
      curve: 0.7,
    });
    const car1 = voice.add('car1', fmOperator, {
      waveform: options.car1Waveform ?? p.car1Waveform,
      ratio: options.car1Ratio ?? p.car1Ratio,
      level: 0.65,
      pmIndex: options.mod1Index ?? p.mod1Index,
    });

    const mod2 = voice.add('mod2', fmOperator, {
      waveform: options.mod2Waveform ?? p.mod2Waveform,
      ratio: options.mod2Ratio ?? p.mod2Ratio,
      level: 1.0,
      feedback: options.mod2Feedback ?? p.mod2Feedback,
    });
    const mod2Env = voice.add('mod2_env', adEnvelope, {
      attack: 0.001,
      decay: options.mod2Decay ?? p.mod2Decay,
      curve: 0.75,
    });
    const car2 = voice.add('car2', fmOperator, {
      waveform: options.car2Waveform ?? p.car2Waveform,
      ratio: options.car2Ratio ?? p.car2Ratio,
      level: options.branch2Level ?? p.branch2Level,
      pmIndex: options.mod2Index ?? p.mod2Index,
    });

    const bus = voice.add('bus', sum2);
    const amp = voice.add('amp', adsr, {
      attack: options.attack ?? p.attack,
      decay: options.decay ?? p.decay,
      sustain: options.sustain ?? p.sustain,
      release: options.release ?? p.release,
    });

    for (const op of [mod1, car1, mod2, car2]) {
      voice.connect(voice.inputs.pitch, op.inputs.freqHz);
    }
    voice.connect(voice.inputs.gate, mod1Env.inputs.trigger);
    voice.connect(voice.inputs.gate, mod2Env.inputs.trigger);
    voice.connect(voice.inputs.gate, amp.inputs.gate);

    voice.connect(mod1.outputs.out, mod1Env.inputs.audio);
    voice.connect(mod1Env.outputs.out, car1.inputs.pm);
    voice.connect(mod2.outputs.out, mod2Env.inputs.audio);
    voice.connect(mod2Env.outputs.out, car2.inputs.pm);

    voice.connect(car1.outputs.out, bus.inputs.a);
    voice.connect(car2.outputs.out, bus.inputs.b);
    voice.level(amp.outputs.level);
    voice.chain(bus, amp, voice.outputs.audio);

    voice.expose('Stack A', {
      car1Waveform: car1.parameters.waveform,
      car1Ratio: car1.parameters.ratio,
      mod1Waveform: mod1.parameters.waveform,
      mod1Ratio: mod1.parameters.ratio,
      mod1Index: car1.parameters.pmIndex,
      mod1Decay: mod1Env.parameters.decay,
      mod1Feedback: mod1.parameters.feedback,
    });
    voice.expose('Stack B', {
      car2Waveform: car2.parameters.waveform,
      car2Ratio: car2.parameters.ratio,
      mod2Waveform: mod2.parameters.waveform,
      mod2Ratio: mod2.parameters.ratio,
      mod2Index: car2.parameters.pmIndex,
      mod2Decay: mod2Env.parameters.decay,
      mod2Feedback: mod2.parameters.feedback,
      branch2Level: car2.parameters.level,
    });
    voice.expose('Envelope', {
      attack: amp.parameters.attack,
      decay: amp.parameters.decay,
      sustain: amp.parameters.sustain,
      release: amp.parameters.release,
    });
  });

  const space = synth.add('space', fdnTank, {
    topology: 'Plate',
    decaySec: 2.1,
    size: 0.9,
    highDampHz: 6800,
    modDepth: 0.3,
    mix: options.reverbMix ?? p.reverbMix,
  });

  synth.chain(synth.inputs.midi, voices, space, synth.outputs.audio);

  const stackA = synth.expose('Stack A', {
    car1Waveform: [voices.controls.car1Waveform, { label: 'Car 1 Wave' }],
    car1Ratio: [voices.controls.car1Ratio, { label: 'Car 1 Ratio' }],
    mod1Waveform: [voices.controls.mod1Waveform, { label: 'Mod 1 Wave' }],
    mod1Ratio: [voices.controls.mod1Ratio, { label: 'Mod 1 Ratio' }],
    mod1Index: [voices.controls.mod1Index, { label: 'Mod 1 Index' }],
    mod1Decay: [voices.controls.mod1Decay, { label: 'Mod 1 Decay', unit: 's' }],
    mod1Feedback: [voices.controls.mod1Feedback, { label: 'Mod 1 FB' }],
  });
  const stackB = synth.expose('Stack B', {
    car2Waveform: [voices.controls.car2Waveform, { label: 'Car 2 Wave' }],
    car2Ratio: [voices.controls.car2Ratio, { label: 'Car 2 Ratio' }],
    mod2Waveform: [voices.controls.mod2Waveform, { label: 'Mod 2 Wave' }],
    mod2Ratio: [voices.controls.mod2Ratio, { label: 'Mod 2 Ratio' }],
    mod2Index: [voices.controls.mod2Index, { label: 'Mod 2 Index' }],
    mod2Decay: [voices.controls.mod2Decay, { label: 'Mod 2 Decay', unit: 's' }],
    mod2Feedback: [voices.controls.mod2Feedback, { label: 'Mod 2 FB' }],
    branch2Level: [voices.controls.branch2Level, { label: 'Stack B Level' }],
  });
  const fmEnv = synth.expose('Envelope & Space', {
    attack: [voices.controls.attack, { label: 'Attack', unit: 's' }],
    decay: [voices.controls.decay, { label: 'Decay', unit: 's' }],
    sustain: [voices.controls.sustain, { label: 'Sustain' }],
    release: [voices.controls.release, { label: 'Release', unit: 's' }],
    reverbMix: [space.parameters.mix, { label: 'Reverb Mix' }],
  });

  const aStyle = { accent: '#a78bfa', background: '#1b1730', text: '#ede9fe' };
  const bStyle = { accent: '#38bdf8', background: '#111b2a', text: '#e0f2fe' };
  const eStyle = { accent: '#34d399', background: '#10261e', text: '#d1fae5' };

  synth.present((ui, live) => {
    const c1 = live.value(stackA.car1Ratio);
    const m1 = live.value(stackA.mod1Ratio);
    const i1 = live.value(stackA.mod1Index);
    const fb1 = live.value(stackA.mod1Feedback);
    const c2 = live.value(stackB.car2Ratio);
    const m2 = live.value(stackB.mod2Ratio);
    const i2 = live.value(stackB.mod2Index);
    const l2 = live.value(stackB.branch2Level);

    let prev = 0;
    const pts = Array.from({ length: 161 }, (_, i) => {
      const p = i / 160;
      const mod1 = Math.sin(2 * Math.PI * m1 * p + fb1 * 1.4 * prev);
      prev = mod1;
      const y1 = Math.sin(2 * Math.PI * c1 * p + i1 * 0.65 * mod1);
      const mod2 = Math.sin(2 * Math.PI * m2 * p);
      const y2 = Math.sin(2 * Math.PI * c2 * p + i2 * 0.65 * mod2);
      const y = (y1 * 0.65 + y2 * l2) / Math.max(1, 0.65 + l2);
      return [p, 0.5 - y * 0.42];
    });
    ui.curve({
      id: 'fm-wave',
      label: `4-Op FM · A ${c1.toFixed(1)}:${m1.toFixed(1)} (idx ${i1.toFixed(1)}) + B ${c2.toFixed(1)}:${m2.toFixed(1)}`,
      group: 'Signal',
      points: pts,
      height: 118,
      style: aStyle,
    });
    for (const c of Object.values(stackA)) ui.control(c, { group: 'Stack A', style: aStyle });
    for (const c of Object.values(stackB)) ui.control(c, { group: 'Stack B', style: bStyle });
    for (const c of Object.values(fmEnv))
      ui.control(c, { group: 'Envelope & Space', style: eStyle });
    ui.keyboard({ id: 'keyboard', group: 'Play' });
  });

  if (includePresets) {
    for (const preset of Object.values(FM_SYNTH_PRESETS)) {
      const { label, ...values } = preset;
      synth.preset(label, values);
    }
  }
  return synth;
}

/**
 * Composable polyphonic physical-modeling synthesizer:
 * shaped noise mallet/pluck exciter -> 16-mode `modalBank` -> `fdnTank`.
 * Supports custom physical mode tables via `options.modeTable`.
 */
export function createModalSynth(options = {}) {
  const presetKey = options.preset ?? 'string';
  const p = MODAL_SYNTH_PRESETS[presetKey] ?? MODAL_SYNTH_PRESETS.string;
  const id = options.id ?? `modal-synth-${presetKey}`;
  const name = options.name ?? `Modal Synth (${p.label})`;
  const voiceCount = options.voices ?? 6;
  const includePresets = options.includePresets ?? true;
  const customModes = options.modeTable ?? null;

  const synth = createInstrument({ id, name });
  const voices = synth.poly('voices', voiceCount, (voice) => {
    const excNoise = voice.add('exc_noise', noise, { level: 1.0, color: 0.0 });
    const excEnv = voice.add('exc_env', adEnvelope, {
      attack: 0.001,
      decay: options.exciterDecay ?? p.exciterDecay,
      curve: 0.8,
    });
    const mallet = voice.add('mallet', svf, {
      mode: 'lowpass',
      cutoff: options.malletToneHz ?? p.malletToneHz,
      resonance: 0.15,
    });
    const body = voice.add('body', modalBank, {
      geometry: customModes ? 'Custom' : (options.geometry ?? p.geometry),
      structure: options.structure ?? p.structure,
      brightness: options.brightness ?? p.brightness,
      dampingSec: options.dampingSec ?? p.dampingSec,
      position: options.position ?? p.position,
      stereoSpread: options.stereoSpread ?? p.stereoSpread,
      mix: 1.0,
    });
    if (customModes) body.modeTable(customModes);

    // Gentle release envelope tracks the physical body tail for clean voice stealing
    const tailGate = voice.add('tail_gate', adsr, {
      attack: 0.001,
      decay: 0.1,
      sustain: 1.0,
      release: Math.max(0.8, (options.dampingSec ?? p.dampingSec) * 0.9),
    });

    const makeup = voice.add('makeup', fixedGain, { config: { gain: 4.0 } });

    voice.connect(voice.inputs.pitch, body.inputs.freqHz);
    voice.connect(voice.inputs.gate, excEnv.inputs.trigger);
    voice.connect(voice.inputs.gate, tailGate.inputs.gate);
    voice.level(tailGate.outputs.level);
    voice.chain(excNoise, excEnv, mallet, body, makeup, tailGate, voice.outputs.audio);

    voice.expose('Resonator', {
      geometry: body.parameters.geometry,
      structure: body.parameters.structure,
      brightness: body.parameters.brightness,
      dampingSec: body.parameters.dampingSec,
      position: body.parameters.position,
      stereoSpread: body.parameters.stereoSpread,
    });
    voice.expose('Exciter', {
      exciterDecay: excEnv.parameters.decay,
      malletToneHz: mallet.parameters.cutoff,
    });
  });

  const space = synth.add('space', fdnTank, {
    topology: 'Householder',
    decaySec: 1.8,
    size: 0.9,
    highDampHz: 5800,
    modDepth: 0.25,
    mix: options.reverbMix ?? p.reverbMix,
  });

  synth.chain(synth.inputs.midi, voices, space, synth.outputs.audio);

  const resC = synth.expose('Resonator', {
    geometry: [voices.controls.geometry, { label: 'Geometry' }],
    structure: [voices.controls.structure, { label: 'Structure' }],
    brightness: [voices.controls.brightness, { label: 'Brightness' }],
    dampingSec: [voices.controls.dampingSec, { label: 'Damping', unit: 's', scale: 'log' }],
    position: [voices.controls.position, { label: 'Strike Pos' }],
    stereoSpread: [voices.controls.stereoSpread, { label: 'Spread' }],
  });
  const excC = synth.expose('Exciter & Space', {
    exciterDecay: [voices.controls.exciterDecay, { label: 'Mallet Len', unit: 's' }],
    malletToneHz: [
      voices.controls.malletToneHz,
      { label: 'Mallet Tone', unit: 'Hz', scale: 'log' },
    ],
    reverbMix: [space.parameters.mix, { label: 'Reverb Mix' }],
  });

  const resStyle = { accent: '#34d399', background: '#10261e', text: '#d1fae5' };
  const excStyle = { accent: '#fbbf24', background: '#261f0e', text: '#fef3c7' };

  synth.present((ui, live) => {
    const struct = live.value(resC.structure);
    const bright = live.value(resC.brightness);
    const pos = live.value(resC.position);
    const exp = 1 + 0.35 * struct;
    const pts = [];
    const n = 128;
    for (let i = 0; i <= n; i++) {
      const x = i / n;
      const ratio = 0.5 + x * 11.5;
      let mag = 0;
      for (let m = 0; m < 12; m++) {
        const mr = Math.pow(m + 1, exp);
        const nodal = Math.abs(Math.sin(Math.PI * (m + 1) * pos));
        const amp = (nodal * Math.pow(0.12 + 0.88 * bright, (m / 11) * 2.0)) / (1 + m * 0.25);
        mag += amp * Math.exp(-Math.pow((ratio - mr) / 0.16, 2));
      }
      pts.push([x, 0.92 - Math.min(1, mag) * 0.78]);
    }
    ui.curve({
      id: 'modal-modes',
      label: `16-Mode Spectrum · strike pos ${pos.toFixed(2)} · struct ${struct.toFixed(2)}`,
      group: 'Signal',
      points: pts,
      height: 118,
      style: resStyle,
    });
    for (const c of Object.values(resC)) ui.control(c, { group: 'Resonator', style: resStyle });
    for (const c of Object.values(excC))
      ui.control(c, { group: 'Exciter & Space', style: excStyle });
    ui.keyboard({ id: 'keyboard', group: 'Play' });
  });

  if (includePresets && !customModes) {
    for (const preset of Object.values(MODAL_SYNTH_PRESETS)) {
      const { label, ...values } = preset;
      synth.preset(label, values);
    }
  }
  return synth;
}
