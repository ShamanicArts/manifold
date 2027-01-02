import test from 'node:test';
import assert from 'node:assert/strict';
import {
  createEffect,
  createInstrument,
  ddspVoice,
  membraneDrum,
  neuralAmp,
  neuralClassifier,
  neuralMlp,
  sineBank,
  sum2,
} from '@shamanicarts/manifold';
import { renderDevice } from '@shamanicarts/manifold/headless';

test('manifold-neural.wasm: neuralAmp and neuralMlp render harmonic starter audio headlessly', async () => {
  const ampFx = createEffect({ id: 'neural-amp-smoke', name: 'NeuralAmpSmoke' });
  const amp = ampFx.add('amp', neuralAmp, { inputDb: 6, outputDb: 0, mix: 1 });
  ampFx.connect(ampFx.inputs.audio, amp.inputs.audio);
  ampFx.connect(amp.outputs.out, ampFx.outputs.audio);

  const ampRes = await renderDevice(ampFx, { sampleRate: 48000, seconds: 0.2, input: 'sine' });
  assert.equal(ampRes.stats.nanCount, 0);
  assert.equal(ampRes.stats.infCount, 0);
  assert.equal(ampRes.stats.silent, false);
  assert.ok(ampRes.stats.rms > 0.05, `expected audible neuralAmp output, got rms=${ampRes.stats.rms}`);

  const mlpFx = createEffect({ id: 'neural-mlp-smoke', name: 'NeuralMlpSmoke' });
  const shaper = mlpFx.add('shaper', neuralMlp, {
    mode: 'AudioShaper',
    drive: 3.0,
    mix: 1.0,
    preset: 'SirenWavefolder',
  });
  mlpFx.connect(mlpFx.inputs.audio, shaper.inputs.audio);
  mlpFx.connect(shaper.outputs.out, mlpFx.outputs.audio);

  const mlpRes = await renderDevice(mlpFx, { sampleRate: 48000, seconds: 0.2, input: 'sine' });
  assert.equal(mlpRes.stats.nanCount, 0);
  assert.equal(mlpRes.stats.infCount, 0);
  assert.equal(mlpRes.stats.silent, false);
  assert.ok(mlpRes.stats.rms > 0.05, `expected audible neuralMlp output, got rms=${mlpRes.stats.rms}`);
});

test('manifold-neural.wasm: ddspVoice emits SignalKind::Partials into sineBank plus OLA noise', async () => {
  const synth = createInstrument({ id: 'ddsp-voice-smoke', name: 'DdspVoiceSmoke' });
  const ddsp = synth.add('ddsp', ddspVoice, {
    inputMode: 'MidiOrControl',
    harmonicGain: 1.0,
    noiseGain: 0.4,
    preset: 'BowedString',
  });
  const bank = synth.add('bank', sineBank);
  const mix = synth.add('mix', sum2);
  synth.connect(synth.inputs.midi, ddsp.inputs.midi);
  synth.connect(ddsp.outputs.partials, bank.inputs.partials);
  synth.connect(bank.outputs.out, mix.inputs.a);
  synth.connect(ddsp.outputs.noise, mix.inputs.b);
  synth.connect(mix.outputs.out, synth.outputs.audio);

  const res = await renderDevice(synth, {
    sampleRate: 48000,
    seconds: 0.35,
    notes: [{ note: 60, velocity: 110, start: 0.02, duration: 0.25 }],
  });
  assert.equal(res.stats.nanCount, 0);
  assert.equal(res.stats.infCount, 0);
  assert.equal(res.stats.silent, false);
  assert.ok(res.stats.rms > 0.01, `expected audible ddspVoice + sineBank output, got rms=${res.stats.rms}`);
});

test('manifold-neural.wasm: neuralClassifier triggers percussion MIDI from synthetic kick onset', async () => {
  const fx = createEffect({ id: 'neural-cls-smoke', name: 'NeuralClsSmoke' });
  const cls = fx.add('cls', neuralClassifier, {
    onThresholdDb: 6.0,
    noiseFloorDb: -55.0,
    minConfidence: 0.3,
  });
  const drum = fx.add('drum', membraneDrum, { pitchHz: 140, decayS: 0.12 });
  fx.connect(fx.inputs.audio, cls.inputs.audio);
  fx.connect(cls.outputs.midi, drum.inputs.midi);
  fx.connect(drum.outputs.out, fx.outputs.audio);

  const sr = 48000;
  const total = Math.round(sr * 0.25);
  const kickIn = new Float32Array(total);
  const onset = Math.round(sr * 0.03);
  for (let i = 0; i < Math.round(sr * 0.06); i++) {
    const t = i / sr;
    const env = Math.exp(-t * 45);
    const freq = 140 * Math.exp(-t * 25) + 55;
    kickIn[onset + i] = Math.sin(2 * Math.PI * freq * t) * env * 0.9;
  }

  const res = await renderDevice(fx, {
    sampleRate: sr,
    seconds: 0.25,
    input: [kickIn, kickIn],
  });
  assert.equal(res.stats.nanCount, 0);
  assert.equal(res.stats.infCount, 0);
  assert.equal(res.stats.silent, false);
  assert.ok(res.stats.peak > 0.05, `expected neuralClassifier to trigger drum, got peak=${res.stats.peak}`);
});
