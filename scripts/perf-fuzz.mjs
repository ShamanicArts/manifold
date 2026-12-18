#!/usr/bin/env node
// Stress-fuzz WASM DSP performance suite across Manifold core & packs.
// Run: node scripts/perf-fuzz.mjs
import {
  createInstrument,
  createEffect,
  extendedOscillator,
  modulatedSvf,
  adsr,
  chorus,
  distortion,
  stereoDelay,
  fdnTank,
  gain,
  limiter,
  multibandDynamics,
  earlyReflections,
  diffuser,
  modDelay,
  shimmer,
  analogFilter,
  wavefolder,
  wavetableOsc,
  fmOperator,
  membraneDrum,
  bowedString,
  chaosOsc,
  foaEncoder,
  foaRotator,
  foaReverb,
  foaBinaural,
  eq8,
  granulator,
  phaseVocoder,
  loudnessMeter,
} from '../packages/manifold/index.js';
import { renderDevice } from '../packages/manifold/headless.js';
import { analyzePerformanceHints } from '../packages/manifold/cli/inspect-render.js';
import { lowerDevice } from '../packages/manifold/device.js';

function buildDubEcho() {
  const synth = createInstrument({ id: 'fuzz-dub-echo', name: 'Dub Echo Chords' });
  const voices = synth.poly('voices', 6, (voice) => {
    const osc = voice.add('osc', extendedOscillator, {
      waveform: 'supersaw',
      unisonVoices: 5,
      detuneCents: 14,
      stereoSpread: 0.8,
      level: 0.9,
    });
    const filt = voice.add('filter', modulatedSvf, {
      mode: 'lowpass',
      cutoff: 480,
      resonance: 0.55,
      cvDepthHz: 2400,
      drive: 1.5,
    });
    const amp = voice.add('amp', adsr, { attack: 0.008, decay: 0.5, sustain: 0.58, release: 0.9 });
    const fenv = voice.add('fenv', adsr, { attack: 0.012, decay: 0.85, sustain: 0.12, release: 0.7 });
    voice.connect(voice.inputs.pitch, osc.inputs.frequency);
    voice.connect(voice.inputs.gate, amp.inputs.gate);
    voice.connect(voice.inputs.gate, fenv.inputs.gate);
    voice.connect(fenv.outputs.level, filt.inputs.cv);
    voice.level(amp.outputs.level);
    voice.chain(osc, filt, amp, voice.outputs.audio);
  });
  const ensemble = synth.add('ensemble', chorus, { rateHz: 0.32, depth: 0.38, voices: 3, spread: 0.85, feedback: 0.08, mix: 0.3 });
  const tape = synth.add('tape', distortion, { config: { oversample: 2 }, drive: 2.0, wetMix: 0.4, output: 0.92 });
  const echo = synth.add('echo', stereoDelay, { tempoSync: 1, tempoBpm: 126, leftDivision: 6, rightDivision: 2, feedback: 0.6, crossfeed: 0.25, lowpassEnabled: 1, cutoffHz: 2200, pingPong: 1, width: 1, ducking: 0.18, mix: 0.48 });
  const hall = synth.add('hall', fdnTank, { topology: 'Hadamard', decaySec: 4.5, size: 1.15, highDampHz: 4200, highMult: 0.4, preDelayMs: 18, modDepth: 0.35, ducking: 0.3, mix: 0.28 });
  const makeup = synth.add('makeup', gain, { level: 7.0 });
  const master = synth.add('master', gain, { level: 0.9 });
  const lim = synth.add('limiter', limiter, { thresholdDb: -1.5, releaseMs: 140, softClip: 0 });
  synth.chain(synth.inputs.midi, voices, ensemble, tape, echo, hall, makeup, master, lim, synth.outputs.audio);
  return synth;
}

function build16VoicePad() {
  const synth = createInstrument({ id: 'fuzz-16v-pad', name: '16-Voice Supersaw + OTT + FDN' });
  const voices = synth.poly('voices', 16, (voice) => {
    const osc = voice.add('osc', extendedOscillator, {
      waveform: 'saw',
      unisonVoices: 5,
      detuneCents: 18,
      stereoSpread: 0.9,
      level: 0.5,
    });
    const filt = voice.add('filter', modulatedSvf, {
      mode: 'lowpass',
      cutoff: 1200,
      resonance: 0.4,
      cvDepthHz: 1800,
      drive: 0.8,
    });
    const amp = voice.add('amp', adsr, { attack: 0.02, decay: 0.4, sustain: 0.6, release: 0.6 });
    voice.connect(voice.inputs.pitch, osc.inputs.frequency);
    voice.connect(voice.inputs.gate, amp.inputs.gate);
    voice.level(amp.outputs.level);
    voice.chain(osc, filt, amp, voice.outputs.audio);
  });
  const ott = synth.add('ott', multibandDynamics, { mix: 0.65, upDepth: 0.6 });
  const hall = synth.add('hall', fdnTank, { decaySec: 5.0, mix: 0.35 });
  const lim = synth.add('lim', limiter, { thresholdDb: -1.0 });
  synth.chain(synth.inputs.midi, voices, ott, hall, lim, synth.outputs.audio);
  return synth;
}

function buildPhysicalKit() {
  const inst = createInstrument({ id: 'fuzz-physical', name: 'Membrane Drum + Bowed String + ER + Diffuser + ModDelay' });
  const drum = inst.add('drum', membraneDrum, { decayS: 0.8, snareBuzz: 0.35, level: 0.8 });
  const bowed = inst.add('bowed', bowedString, { vibratoDepth: 0.4, bodyResonance: 0.5, level: 0.7 });
  const mix = inst.mix([drum, bowed]);
  const er = inst.add('er', earlyReflections, { mix: 0.4 });
  const diff = inst.add('diff', diffuser, { mix: 0.45 });
  const md = inst.add('md', modDelay, { timeLeftMs: 320, timeRightMs: 240, feedback: 0.45, mix: 0.35 });
  inst.connect(inst.inputs.midi, drum.inputs.midi);
  inst.connect(inst.inputs.midi, bowed.inputs.midi);
  inst.chain(mix, er, diff, md, inst.outputs.audio);
  return inst;
}

function buildFmWavetable() {
  const inst = createInstrument({ id: 'fuzz-fm-wt', name: 'Wavetable 5x + FM + AnalogFilter + Wavefolder 2x' });
  const voices = inst.poly('voices', 6, (voice) => {
    const wt = voice.add('wt', wavetableOsc, { unison: 5, detuneCents: 16, spread: 0.85, level: 0.6 });
    const fm = voice.add('fm', fmOperator, { ratio: 2.0, level: 0.5 });
    const amp = voice.add('amp', adsr, { attack: 0.005, decay: 0.3, sustain: 0.5, release: 0.4 });
    voice.connect(voice.inputs.pitch, wt.inputs.freqHz);
    voice.connect(voice.inputs.pitch, fm.inputs.freqHz);
    voice.connect(fm.outputs.out, wt.inputs.pm);
    voice.connect(voice.inputs.gate, amp.inputs.gate);
    voice.level(amp.outputs.level);
    voice.chain(wt, amp, voice.outputs.audio);
  });
  const af = inst.add('af', analogFilter, { cutoff: 1400, resonance: 0.45 });
  const wf = inst.add('wf', wavefolder, { config: { oversample: 2 }, folds: 3.0, mix: 0.4 });
  inst.chain(inst.inputs.midi, voices, af, wf, inst.outputs.audio);
  return inst;
}

function buildSpatialFoa() {
  const fx = createEffect({ id: 'fuzz-foa', name: '3D FOA Encoder + Rotator + Reverb + Binaural + EQ8 + R128' });
  const enc = fx.add('enc', foaEncoder, {});
  const rot = fx.add('rot', foaRotator, {});
  const rev = fx.add('rev', foaReverb, {});
  const bin = fx.add('bin', foaBinaural, {});
  const eq = fx.add('eq', eq8, {});
  const lufs = fx.add('lufs', loudnessMeter, {});
  fx.chain(fx.inputs.audio, enc, rot, rev, bin, eq, lufs, fx.outputs.audio);
  return fx;
}

function buildSpectralChaos() {
  const fx = createEffect({ id: 'fuzz-spectral', name: 'ChaosOsc + Granulator + PhaseVocoder + OTT + Shimmer' });
  const chaos = fx.add('chaos', chaosOsc, {});
  const sum = fx.mix([fx.inputs.audio, chaos]);
  const gran = fx.add('gran', granulator, {});
  const pv = fx.add('pv', phaseVocoder, {});
  const ott = fx.add('ott', multibandDynamics, { mix: 0.6 });
  const shim = fx.add('shim', shimmer, {});
  fx.chain(sum, gran, pv, ott, shim, fx.outputs.audio);
  return fx;
}

const scenarios = [
  { name: 'dub-echo (5-note chord)', build: buildDubEcho, notes: [48, 51, 55, 58, 62] },
  { name: 'dub-echo (IDLE 0 notes)', build: buildDubEcho, notes: [] },
  { name: '16v-pad (4 active / 12 sleep)', build: build16VoicePad, notes: [48, 55, 60, 64] },
  { name: '16v-pad (ALL 16 active)', build: build16VoicePad, notes: Array.from({ length: 16 }, (_, i) => 40 + i * 2) },
  { name: 'physical-kit (drum+bowed+ER+diff+md)', build: buildPhysicalKit, notes: [48, 55] },
  { name: 'fm-wavetable-6v (5 active)', build: buildFmWavetable, notes: [48, 51, 55, 58, 62] },
  { name: '3d-spatial-foa-hall', build: buildSpatialFoa, input: 'chord' },
  { name: 'spectral-granular-chaos', build: buildSpectralChaos, input: 'chord' },
];

// Warmup V8 + WASM JIT
await renderDevice(buildDubEcho(), { seconds: 0.25, notes: [48, 55] });

console.log(
  'SCENARIO'.padEnd(38) +
    'DSP ms'.padStart(8) +
    'RT %'.padStart(8) +
    '~Laptop'.padStart(9) +
    'MaxBlk'.padStart(9) +
    'Peak dB'.padStart(9) +
    '  STATUS',
);
console.log('-'.repeat(96));

let worst = { name: '', rt: 0 };
for (const sc of scenarios) {
  const dev = sc.build();
  const res = await renderDevice(dev, {
    seconds: 2.0,
    ...(sc.notes !== undefined ? { notes: sc.notes } : { input: sc.input ?? 'chord' }),
  });
  const p = res.perf;
  const s = res.stats;
  const hints = analyzePerformanceHints(lowerDevice(dev).project);
  const status =
    s.nanCount > 0 || s.infCount > 0
      ? 'FAIL(NaN)'
      : p.projectedLaptopCpuPct >= 80
        ? 'HOT!'
        : p.projectedLaptopCpuPct >= 50
          ? 'WARM'
          : 'OK';
  if (p.cpuPctOfRealtime > worst.rt) worst = { name: sc.name, rt: p.cpuPctOfRealtime };
  console.log(
    sc.name.padEnd(38) +
      p.dspMs.toFixed(1).padStart(8) +
      `${p.cpuPctOfRealtime.toFixed(1)}%`.padStart(8) +
      `${p.projectedLaptopCpuPct.toFixed(0)}%`.padStart(9) +
      `${p.maxBlockMs.toFixed(2)}ms`.padStart(9) +
      `${Number.isFinite(s.peakDb) ? s.peakDb.toFixed(1) : '-inf'}`.padStart(9) +
      `  ${status}${hints.length ? ` (${hints.length} hint)` : ''}`,
  );
}
console.log('-'.repeat(96));
console.log(`Worst desktop RT: ${worst.name} at ${worst.rt.toFixed(1)}% (~${(worst.rt * 6).toFixed(0)}% projected laptop)`);
