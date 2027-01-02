import test from 'node:test';
import assert from 'node:assert/strict';

import {
  adsr,
  createInstrument,
  dcBlocker,
  eq8,
  formantFilter,
  gain,
  limiter,
  modulatedGain,
  noise,
  oscillator,
  stereoWidener,
  sum2,
  svf,
} from '../../packages/manifold/index.js';
import { renderDevice } from '../../packages/manifold/headless.js';

function maxSampleStep(buf, start, end) {
  let maxDx = 0;
  for (let i = Math.max(1, start); i < Math.min(buf.length, end); i++) {
    const dx = Math.abs(buf[i] - buf[i - 1]);
    if (dx > maxDx) maxDx = dx;
  }
  return maxDx;
}

function buildPostVoiceFxSynth({ breakVoiceOwner }) {
  const dev = createInstrument({
    id: breakVoiceOwner ? 'rivet41-ref' : 'rivet41-mono',
    name: breakVoiceOwner ? 'Rivet41 Ref' : 'Rivet41 Mono',
    idleSleep: false,
  });
  const poly = dev.poly('voices', 1, (v) => {
    const osc = v.add('osc', oscillator, { waveform: 'Saw', level: 0.7 });
    const env = v.add('env', adsr, { attack: 0.002, decay: 0.04, sustain: 0.8, release: 0.01 });
    const vca = v.add('vca', modulatedGain, { base: 0.0, depth: 1.0 });
    v.connect(v.inputs.pitch, osc.inputs.frequency);
    v.connect(v.inputs.gate, env.inputs.gate);
    v.connect(osc, vca);
    v.connect(env.outputs.level, vca.inputs.cv);
    v.connect(vca, v.outputs.audio);
    v.level(env.outputs.level);
  });
  dev.connect(dev.inputs.midi, poly.inputs.midi);

  // Reference branch mixes in a muted unowned noise source (gainB: 0) so post-voice FX
  // have voice_owner = None with identical 1.0x gain.
  let postVoiceSrc = poly.outputs.audio;
  if (breakVoiceOwner) {
    const dummy = dev.add('dummy', noise, { color: 0.5 });
    const mute = dev.add('mute', gain, { level: 0.0 });
    const mix = dev.add('mix', sum2);
    dev.connect(poly.outputs.audio, mix.inputs.a);
    dev.connect(dummy, mute);
    dev.connect(mute, mix.inputs.b);
    postVoiceSrc = mix.outputs.out;
  }

  const ff = dev.add('ff', formantFilter, {
    vowel: 0.4,
    shiftSemitones: 0.0,
    resonance: 12.0,
    mix: 1.0,
  });
  const eq = dev.add('eq', eq8, {
    band1Enabled: 'On',
    band1Curve: 'HighPass',
    band1Frequency: 45,
    band1Q: 4.0,
    band2Enabled: 'On',
    band2Curve: 'Bell',
    band2Frequency: 280,
    band2GainDb: 9.0,
    band2Q: 6.0,
  });
  const dc = dev.add('dc', dcBlocker);
  const wid = dev.add('wid', stereoWidener, { width: 1.3, monoLow: 'On', monoLowCutoff: 140 });
  const trim = dev.add('trim', gain, { level: 0.9 });
  const lim = dev.add('lim', limiter, { thresholdDb: -1.0, releaseMs: 60 });

  dev.connect(postVoiceSrc, ff);
  dev.connect(ff, eq);
  dev.connect(eq, dc);
  dev.connect(dc, wid);
  dev.connect(wid, trim);
  dev.connect(trim, lim);
  dev.connect(lim, dev.outputs.audio);
  return dev;
}

test('RIVET-41: 1-voice poly post-voice FX chain (formantFilter -> eq8 -> dcBlocker -> stereoWidener -> gain -> limiter) never hard-chops tails on release', async () => {
  const sampleRate = 48_000;
  const seconds = 0.45;
  const notes = [
    { note: 40, velocity: 115, start: 0.01, duration: 0.08 },
    { note: 43, velocity: 115, start: 0.22, duration: 0.08 },
  ];

  const oneVoice = await renderDevice(buildPostVoiceFxSynth({ breakVoiceOwner: false }), {
    sampleRate,
    seconds,
    notes,
  });
  const reference = await renderDevice(buildPostVoiceFxSynth({ breakVoiceOwner: true }), {
    sampleRate,
    seconds,
    notes,
  });

  // 1-voice chain must be bit-exact with unowned post-voice FX reference across release & re-attack.
  let maxDiff = 0;
  for (let i = 0; i < oneVoice.outputs[0].length; i++) {
    const dL = Math.abs(oneVoice.outputs[0][i] - reference.outputs[0][i]);
    const dR = Math.abs(oneVoice.outputs[1][i] - reference.outputs[1][i]);
    if (dL > maxDiff) maxDiff = dL;
    if (dR > maxDiff) maxDiff = dR;
  }
  assert.ok(
    maxDiff < 1e-6,
    `1-voice post-voice FX diverged from unowned reference (post-release voice sleep chop): maxDiff=${maxDiff}`,
  );

  // Post-release tail (0.105..0.21s, after 10 ms ADSR release finishes) and second note-on
  // (0.215..0.235s) must match the unowned reference with zero step clicks.
  const tailStart = Math.round(0.105 * sampleRate);
  const tailEnd = Math.round(0.21 * sampleRate);
  const releaseDx = maxSampleStep(oneVoice.outputs[0], tailStart, tailEnd);
  const refReleaseDx = maxSampleStep(reference.outputs[0], tailStart, tailEnd);
  assert.ok(
    Math.abs(releaseDx - refReleaseDx) < 1e-6 && releaseDx < 0.03,
    `unexpected post-release discontinuity in 1-voice FX chain: max|dx|=${releaseDx} (ref=${refReleaseDx})`,
  );
});

test('RIVET-41: 1-voice poly post-VCA resonant SVF -> gain stays bit-exact on release', async () => {
  const sampleRate = 48_000;
  const seconds = 0.35;
  const notes = [{ note: 48, velocity: 110, start: 0.01, duration: 0.06 }];

  const make = (breakVoiceOwner) => {
    const dev = createInstrument({
      id: breakVoiceOwner ? 'rivet41-svf-ref' : 'rivet41-svf-mono',
      name: breakVoiceOwner ? 'Rivet41 Svf Ref' : 'Rivet41 Svf Mono',
    });
    const poly = dev.poly('voices', 1, (v) => {
      const osc = v.add('osc', oscillator, { waveform: 'Saw', level: 0.6 });
      const env = v.add('env', adsr, { attack: 0.002, decay: 0.03, sustain: 0.8, release: 0.01 });
      const vca = v.add('vca', modulatedGain, { base: 0.0, depth: 1.0 });
      v.connect(v.inputs.pitch, osc.inputs.frequency);
      v.connect(v.inputs.gate, env.inputs.gate);
      v.connect(osc, vca);
      v.connect(env.outputs.level, vca.inputs.cv);
      v.connect(vca, v.outputs.audio);
      v.level(env.outputs.level);
    });
    dev.connect(dev.inputs.midi, poly.inputs.midi);
    let postSrc = poly.outputs.audio;
    if (breakVoiceOwner) {
      const dummy = dev.add('dummy', noise, { color: 0.5 });
      const mute = dev.add('mute', gain, { level: 0.0 });
      const mix = dev.add('mix', sum2);
      dev.connect(poly.outputs.audio, mix.inputs.a);
      dev.connect(dummy, mute);
      dev.connect(mute, mix.inputs.b);
      postSrc = mix.outputs.out;
    }
    const filt = dev.add('filt', svf, { mode: 'BandPass', cutoffHz: 420, resonance: 0.94 });
    const outGain = dev.add('outGain', gain, { level: 0.8 });
    dev.connect(postSrc, filt);
    dev.connect(filt, outGain);
    dev.connect(outGain, dev.outputs.audio);
    return dev;
  };

  const oneVoice = await renderDevice(make(false), { sampleRate, seconds, notes });
  const reference = await renderDevice(make(true), { sampleRate, seconds, notes });

  let maxDiff = 0;
  for (let i = 0; i < oneVoice.outputs[0].length; i++) {
    const d = Math.abs(oneVoice.outputs[0][i] - reference.outputs[0][i]);
    if (d > maxDiff) maxDiff = d;
  }
  assert.ok(
    maxDiff < 1e-6,
    `1-voice post-VCA SVF -> gain diverged from unowned reference: maxDiff=${maxDiff}`,
  );
});
