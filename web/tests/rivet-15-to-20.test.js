import test from 'node:test';
import assert from 'node:assert/strict';

import {
  createEffect,
  createInstrument,
  formantFilter,
  midiClip,
  voiceSynth,
  voiceAllocator,
  sineOscillator,
  modulatedGain,
  cvMix,
  attenuverterBias,
  controlValue,
  stutter,
  describePrimitive,
} from '../../packages/manifold/index.js';
import { renderDevice } from '../../packages/manifold/headless.js';
import {
  note,
  toMidiClipAB,
  toMidiClipBankV3,
  toAutomationLaneAB,
} from '../../packages/manifold/pattern.js';
import { inspectDeviceSource } from '../../packages/manifold/source-lint.js';

test('RIVET-15: pattern bank builders include kind: 10 so clip.resource(...) works directly', async () => {
  const patA = note('c3 e3 g3 c4');
  const patB = note('f3 a3 c4 f4');
  const ab = toMidiClipAB(patA, patB);
  const v3 = toMidiClipBankV3([patA, patB, patA]);
  const overlay = patA.toMidiClipBank().resourceOverlay(0);
  const lanes = patA.lock('cutoff', '0.2 0.8').toAutomationLanes();
  const autoAb = toAutomationLaneAB(lanes[0], lanes[0]);

  assert.equal(ab.kind, 10);
  assert.equal(v3.kind, 10);
  assert.equal(overlay.kind, 10);
  assert.equal(autoAb.kind, 10);

  // Direct `.resource(toMidiClipBankV3(...))` without manual `{ ...bank, kind: 10 }` wrapping!
  const inst = createInstrument({ id: 'direct-v3-clip', name: 'DirectV3Clip' });
  const clip = inst.add('clip', midiClip, {
    play: 1,
    tempo: 120,
    patternSlot: 0,
    config: { slots: 3 },
  });
  clip.resource(v3);
  const vs = inst.add('vs', voiceSynth);
  inst.connect(clip.outputs.midi, vs.inputs.midi);
  inst.connect(vs.outputs.out, inst.outputs.audio);

  const res = await renderDevice(inst, { seconds: 0.4, notes: [] });
  assert.equal(res.stats.nanCount, 0);
  assert.equal(res.stats.silent, false);
});

test('GAP-10: formantFilter subBypassHz preserves 55 Hz sub weight in Wasm', async () => {
  const sr = 48_000;
  const n = Math.round(sr * 0.4);
  const sub = new Float32Array(n);
  for (let i = 0; i < n; i += 1) {
    sub[i] = 0.5 * Math.sin((2 * Math.PI * 55 * i) / sr);
  }

  const runWith = async (subBypassHz) => {
    const fx = createEffect({ id: `ff-${subBypassHz}`, name: 'FF' });
    const ff = fx.add('ff', formantFilter, {
      vowel: 0,
      resonance: 8,
      drive: 1,
      mix: 1,
      subBypassHz,
    });
    fx.connect(fx.inputs.audio, ff.inputs.audio);
    fx.connect(ff.outputs.out, fx.outputs.audio);
    const res = await renderDevice(fx, { sampleRate: sr, seconds: 0.4, input: [sub, sub] });
    let sumSq = 0;
    for (let i = Math.floor(n / 2); i < n; i += 1) {
      sumSq += res.outputs[0][i] * res.outputs[0][i];
    }
    return Math.sqrt(sumSq / (n - Math.floor(n / 2)));
  };

  const legacyRms = await runWith(0);
  const subRms = await runWith(140);
  const inRms = 0.5 / Math.SQRT2;
  const legacyDb = 20 * Math.log10(legacyRms / inRms);
  const subDb = 20 * Math.log10(subRms / inRms);
  assert.ok(legacyDb < -8, `expected legacy formant filter to attenuate 55 Hz, got ${legacyDb} dB`);
  assert.ok(Math.abs(subDb) < 1.0, `subBypassHz=140 must preserve 55 Hz sub, got ${subDb} dB`);
});

test('RIVET-16 & RIVET-19: Unclamped CvMix/AttenuverterBias and VoiceAllocator Legato glideMs work in Wasm', async () => {
  // Unclamped CvMix + AttenuverterBias pass physical Hz CV (440 Hz) directly to oscillator frequency!
  const inst = createInstrument({ id: 'unclamped-cv', name: 'UnclampedCv' });
  const c400 = inst.add('c400', controlValue, { value: 400 });
  const c40 = inst.add('c40', controlValue, { value: 40 });
  const mix = inst.add('mix', cvMix, {
    input1: 1,
    input2: 1,
    offset: 0,
    clampMode: 'Unclamped',
  });
  const att = inst.add('att', attenuverterBias, {
    amount: 1,
    bias: 0,
    clampMode: 'Unclamped',
  });
  const osc = inst.add('osc', sineOscillator, { frequency: 20, level: 0.5 });
  inst.connect(c400.outputs.out, mix.inputs['in-1']);
  inst.connect(c40.outputs.out, mix.inputs['in-2']);
  inst.connect(mix.outputs.out, att.inputs.cv);
  inst.connect(att.outputs.out, osc.parameters.frequency);
  inst.connect(osc.outputs.out, inst.outputs.audio);

  const res = await renderDevice(inst, { sampleRate: 48_000, seconds: 0.25, notes: [] });
  const countZcHz = (buf, aSec, bSec) => {
    const a = Math.floor(aSec * 48_000);
    const b = Math.floor(bSec * 48_000);
    let zc = 0;
    for (let i = a + 1; i < b; i += 1) {
      if (buf[i - 1] <= 0 && buf[i] > 0) zc += 1;
    }
    return zc / (bSec - aSec);
  };
  const steadyHz = countZcHz(res.outputs[0], 0.08, 0.23);
  assert.ok(
    Math.abs(steadyHz - 440) < 10,
    `expected ~440 Hz via unclamped cvMix->attenuverterBias, got ${steadyHz} Hz`,
  );

  // Legato VoiceAllocator with glideMs=80 slides smoothly from A3 (220 Hz) to A4 (440 Hz) on overlap.
  const synth = createInstrument({ id: 'legato-glide', name: 'LegatoGlide' });
  const va = synth.add('va', voiceAllocator, { voiceMode: 'Legato', glideMs: 80 });
  const vOsc = synth.add('vOsc', sineOscillator, { frequency: 220, level: 0.5 });
  const vca = synth.add('vca', modulatedGain, { base: 0, depth: 1 });
  synth.connect(synth.inputs.midi, va.inputs.midi);
  synth.connect(va.outputs['pitch-1'], vOsc.parameters.frequency);
  synth.connect(vOsc.outputs.out, vca.inputs.audio);
  synth.connect(va.outputs['gate-1'], vca.inputs.cv);
  synth.connect(vca.outputs.out, synth.outputs.audio);

  const glideRes = await renderDevice(synth, {
    sampleRate: 48_000,
    seconds: 0.5,
    notes: [
      { note: 57, velocity: 100, start: 0.01, duration: 0.35 },
      { note: 69, velocity: 100, start: 0.15, duration: 0.3 },
    ],
  });
  const midHz = countZcHz(glideRes.outputs[0], 0.16, 0.21);
  const endHz = countZcHz(glideRes.outputs[0], 0.4, 0.45);
  assert.ok(midHz > 235 && midHz < 420, `expected mid-glide pitch between 220 & 440 Hz, got ${midHz}`);
  assert.ok(Math.abs(endHz - 440) < 15, `expected converged pitch ~440 Hz, got ${endHz}`);
});

test('RIVET-17 & RIVET-18: noise polarity docs, limiter/dcBlocker + expose default + bipolar CV lint warnings', () => {
  const noiseInfo = describePrimitive('noise');
  assert.match(noiseInfo.description, /16 kHz/i);
  assert.match(noiseInfo.description, /600 Hz/i);

  const limiterInfo = describePrimitive('limiter');
  assert.match(limiterInfo.description, /dcBlocker BEFORE/i);

  const src = `
    import { createEffect, limiter, dcBlocker, cvMix, svf, reverb } from '@shamanicarts/manifold';
    export default function build() {
      const dev = createEffect({ id: 'lint-check', name: 'LintCheck' });
      const lim = dev.add('lim', limiter, { thresholdDb: -1 });
      const dc = dev.add('dc', dcBlocker);
      const cm = dev.add('cm', cvMix, { input1: 1 });
      const filt = dev.add('filt', svf, { cutoff: 1200 });
      const rv = dev.add('rv', reverb, { wet: 0.4 });
      dev.connect(dev.inputs.audio, lim.inputs.audio);
      dev.connect(lim.outputs.out, dc.inputs.audio);
      dev.connect(cm.outputs.out, filt.parameters.cutoff);
      dev.connect(dc.outputs.out, dev.outputs.audio);
      dev.expose('wet', rv.parameters.wet, { default: 0.8 });
      return dev;
    }
  `;
  const { issues } = inspectDeviceSource(src);
  const codes = new Set(issues.map((i) => i.code));
  assert.ok(codes.has('exposed-default-overrides-node'), `missing exposed-default-overrides-node in ${[...codes]}`);
  assert.ok(codes.has('dc-blocker-after-limiter'), `missing dc-blocker-after-limiter in ${[...codes]}`);
  assert.ok(codes.has('bipolar-cv-clamps-physical-param'), `missing bipolar-cv-clamps-physical-param in ${[...codes]}`);
});

test('RIVET-20: stutter filterMode, stereoSpread, and rateRamp expose cleanly in Wasm', async () => {
  const sr = 48_000;
  const n = Math.round(sr * 0.5);
  const sine = new Float32Array(n);
  for (let i = 0; i < n; i += 1) {
    sine[i] = i < 9600 ? 0.6 * Math.sin((2 * Math.PI * 220 * i) / sr) : 0;
  }
  const fx = createEffect({ id: 'stutter-r20', name: 'StutterR20' });
  const gateCv = fx.add('gateCv', controlValue, { value: 0 });
  const st = fx.add('st', stutter, {
    lengthBeats: 0.25,
    gate: 1.0,
    filterDecay: 0.7,
    pitchDecay: 0,
    probability: 1,
    pattern: 255,
    tempoBpm: 130,
    mix: 1,
    triggerMode: 2,
    holdMode: 1,
    filterMode: 'Highpass',
    stereoSpread: 0.8,
    rateRamp: 0.75,
  });
  fx.connect(fx.inputs.audio, st.inputs.audio);
  fx.connect(gateCv.outputs.out, st.inputs.gate);
  fx.connect(st.outputs.out, fx.outputs.audio);
  fx.control('hold', gateCv.parameters.value, { default: 0, min: 0, max: 1 });

  const res = await renderDevice(fx, {
    sampleRate: sr,
    seconds: 0.5,
    input: [sine, sine],
    automation: [{ time: 0.18, control: 'hold', value: 1 }],
  });
  assert.equal(res.stats.nanCount, 0);
  let maxStereoDiff = 0;
  for (let i = Math.floor(0.22 * sr); i < n; i += 1) {
    maxStereoDiff = Math.max(maxStereoDiff, Math.abs(res.outputs[0][i] - res.outputs[1][i]));
  }
  assert.ok(maxStereoDiff > 0.05, `expected stereoSpread L/R difference, got ${maxStereoDiff}`);
});
