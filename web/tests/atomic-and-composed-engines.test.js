import assert from 'node:assert/strict';
import test from 'node:test';

import {
  biquad,
  createChannelStripEngine,
  createChorusEngine,
  createDynamicEqEngine,
  createDynamicsEngine,
  createEffect,
  createFilterBankEngine,
  createFlangerEngine,
  createFrequencyShifterEngine,
  createHarmonicShifterEngine,
  createInstrument,
  createMultibandDynamicsEngine,
  createPhaserEngine,
  createTimeScrubEngine,
  createTransientShaperEngine,
  createVocoderEngine,
  delayTap,
  gain,
  gainComputer,
  hilbertTransform,
  lfo,
  microLooper,
  oscillator,
  quadratureOsc,
  schmittTrigger,
  spectralFreeze,
} from '../../packages/manifold/creative.js';
import { renderDevice } from '../../packages/manifold/headless.js';

function rms(buf, start = 0) {
  let sum = 0;
  const n = buf.length - start;
  for (let i = start; i < buf.length; i += 1) {
    sum += buf[i] * buf[i];
  }
  return Math.sqrt(sum / Math.max(1, n));
}

function makeSine(frames, sr, hz, amp = 0.5) {
  const out = new Float32Array(frames);
  for (let i = 0; i < frames; i += 1) {
    out[i] = amp * Math.sin((2 * Math.PI * hz * i) / sr);
  }
  return out;
}

function goertzelMag(buf, sr, targetHz, start = 0) {
  const n = buf.length - start;
  const omega = (2 * Math.PI * targetHz) / sr;
  let re = 0;
  let im = 0;
  for (let i = 0; i < n; i += 1) {
    const x = buf[start + i];
    re += x * Math.cos(omega * i);
    im -= x * Math.sin(omega * i);
  }
  return (2 * Math.hypot(re, im)) / Math.max(1, n);
}

test('atomic primitives (biquad, hilbertTransform, quadratureOsc, schmittTrigger, gainComputer) render through Wasm', async () => {
  const sr = 48000;
  const frames = 4096;

  // 1. biquad Highpass attenuates 80 Hz and passes 2000 Hz.
  const bqDev = createEffect({ id: 'test-biquad', name: 'Biquad Test' });
  const filt = bqDev.add('filt', biquad, { mode: 'Highpass', freqHz: 600, q: 0.707, mix: 1 });
  bqDev.chain(bqDev.inputs.audio, filt, bqDev.outputs.audio);
  const lowRes = await renderDevice(bqDev, {
    sampleRate: sr,
    seconds: frames / sr,
    input: [makeSine(frames, sr, 80, 0.5), makeSine(frames, sr, 80, 0.5)],
  });
  const highRes = await renderDevice(bqDev, {
    sampleRate: sr,
    seconds: frames / sr,
    input: [makeSine(frames, sr, 2000, 0.5), makeSine(frames, sr, 2000, 0.5)],
  });
  assert.ok(rms(lowRes.outputs[0], 1024) < 0.02, 'biquad HPF must strongly attenuate 80 Hz');
  assert.ok(rms(highRes.outputs[0], 1024) > 0.3, 'biquad HPF must pass 2000 Hz');

  // 2. hilbertTransform + quadratureOsc + schmittTrigger smoke through real Wasm packs.
  const hqDev = createEffect({
    id: 'test-hilbert-quad-schmitt',
    name: 'Hilbert Quad Schmitt Test',
  });
  const ht = hqDev.add('ht', hilbertTransform, { phaseDeg: 0 });
  const qo = hqDev.add('qo', quadratureOsc, { freqHz: 250, phase: 0, level: 0.5 });
  const lfoSrc = hqDev.add('lfo', lfo, { rate: 10, waveform: 'Sine' });
  const trig = hqDev.add('trig', schmittTrigger, {
    highThreshold: 0.5,
    lowThreshold: -0.5,
    refractoryMs: 10,
  });
  const gc = hqDev.add('gc', gainComputer, {
    mode: 'DownwardComp',
    thresholdDb: -12,
    ratio: 4,
    makeupDb: 0,
  });
  const g = hqDev.add('g', gain, { level: 1 });
  hqDev.connect(hqDev.inputs.audio, ht.inputs.audio);
  hqDev.connect(lfoSrc.outputs.out, trig.inputs.cv);
  hqDev.connect(trig.outputs.gate, gc.inputs.level);
  hqDev.connect(gc.outputs.gain, g.inputs.level);
  hqDev.connect(qo.outputs.cos, g.inputs.audio);
  hqDev.connect(g.outputs.out, hqDev.outputs.audio);
  const hqRes = await renderDevice(hqDev, {
    sampleRate: sr,
    seconds: frames / sr,
    input: [makeSine(frames, sr, 440, 0.5), makeSine(frames, sr, 440, 0.5)],
  });
  assert.ok(
    rms(hqRes.outputs[0], 512) > 0.1,
    'quadratureOsc + schmittTrigger + gainComputer chain must produce audio',
  );
  for (let i = 0; i < hqRes.outputs[0].length; i += 1) {
    assert.ok(Number.isFinite(hqRes.outputs[0][i]) && Number.isFinite(hqRes.outputs[1][i]));
  }
});

test('declarative composed FX engines render cleanly through Wasm with real DSP behavior', async () => {
  const sr = 48000;
  const frames = 8192;
  const tone400 = makeSine(frames, sr, 400, 0.8);

  // 1. createFrequencyShifterEngine: 400 Hz shifted +150 Hz -> 550 Hz dominant, 250 Hz suppressed!
  const shifter = createFrequencyShifterEngine({ preset: 'upShift', shiftHz: 150, mix: 1 });
  const shiftRes = await renderDevice(shifter, {
    sampleRate: sr,
    seconds: frames / sr,
    input: [tone400, tone400],
  });
  const magUpper = goertzelMag(shiftRes.outputs[0], sr, 550, 2048);
  const magLower = goertzelMag(shiftRes.outputs[0], sr, 250, 2048);
  const magCarrier = goertzelMag(shiftRes.outputs[0], sr, 400, 2048);
  assert.ok(
    magUpper > 0.5 && magUpper > magLower * 20 && magUpper > magCarrier * 20,
    `SSB upper sideband must dominate at 550 Hz (upper=${magUpper}, lower=${magLower}, orig=${magCarrier})`,
  );

  // Lower sideband preset shifts 400 Hz -> 250 Hz!
  const downShifter = createFrequencyShifterEngine({ preset: 'downShift', shiftHz: 150, mix: 1 });
  const downRes = await renderDevice(downShifter, {
    sampleRate: sr,
    seconds: frames / sr,
    input: [tone400, tone400],
  });
  const magDown = goertzelMag(downRes.outputs[0], sr, 250, 2048);
  const magUpLeak = goertzelMag(downRes.outputs[0], sr, 550, 2048);
  assert.ok(
    magDown > 0.5 && magDown > magUpLeak * 20,
    `SSB lower sideband must dominate at 250 Hz (down=${magDown}, upLeak=${magUpLeak})`,
  );

  // 2. createDynamicsEngine actually compresses hot audio vs unity input.
  const dyn = createDynamicsEngine({
    preset: 'compressor',
    thresholdDb: -24,
    ratio: 8,
    makeupDb: 0,
    attackMs: 2,
    releaseMs: 50,
    mix: 1,
  });
  const dynRes = await renderDevice(dyn, {
    sampleRate: sr,
    seconds: frames / sr,
    input: [tone400, tone400],
  });
  const inRms = rms(tone400, 2048);
  const outRms = rms(dynRes.outputs[0], 2048);
  assert.ok(
    outRms > 0.02 && outRms < inRms * 0.55,
    `composed compressor must meaningfully reduce loud tone (in=${inRms}, out=${outRms})`,
  );

  // 3. createMultibandDynamicsEngine, createChannelStripEngine, createTransientShaperEngine,
  //    and Wave 2 composed modulation/scrub engines all render finite non-silent audio.
  for (const [label, dev] of [
    ['multiband', createMultibandDynamicsEngine({ preset: 'balanced' })],
    ['channelStrip', createChannelStripEngine({ preset: 'console' })],
    ['transientShaper', createTransientShaperEngine({ preset: 'punch' })],
    ['phaser', createPhaserEngine({ preset: 'stereoJet' })],
    ['chorus', createChorusEngine({ preset: 'ensemble' })],
    ['flanger', createFlangerEngine({ preset: 'hollow' })],
    ['timeScrub', createTimeScrubEngine({ preset: 'spectralHold' })],
    ['filterBank', createFilterBankEngine({ preset: 'harmonic' })],
    ['harmonicShifter', createHarmonicShifterEngine({ preset: 'octaveUp' })],
  ]) {
    const res = await renderDevice(dev, {
      sampleRate: sr,
      seconds: 4096 / sr,
      input: [tone400.subarray(0, 4096), tone400.subarray(0, 4096)],
    });
    const r = rms(res.outputs[0], 1024);
    assert.ok(
      Number.isFinite(r) && r > 0.05,
      `${label} must produce finite non-silent audio (rms=${r})`,
    );
  }

  // 4. Wave 2 atomic primitives (delayTap, microLooper, spectralFreeze) smoke directly through Wasm.
  const wave2Dev = createEffect({ id: 'test-wave2-atomic', name: 'Wave 2 Atomic Test' });
  const dt = wave2Dev.add('dt', delayTap, { delayMs: 5, mode: 'Varispeed', mix: 1 });
  const ml = wave2Dev.add('ml', microLooper, { loopMs: 25, speed: 1, freeze: 'Off', mix: 0.5 });
  const sf = wave2Dev.add('sf', spectralFreeze, { freeze: 'Off', decay: 0.5, tiltDb: 0, mix: 0.5 });
  wave2Dev.chain(wave2Dev.inputs.audio, dt, ml, sf, wave2Dev.outputs.audio);
  const w2Res = await renderDevice(wave2Dev, {
    sampleRate: sr,
    seconds: 4096 / sr,
    input: [tone400.subarray(0, 4096), tone400.subarray(0, 4096)],
  });
  assert.ok(
    rms(w2Res.outputs[0], 1024) > 0.1,
    'delayTap + microLooper + spectralFreeze chain must render',
  );

  // 5. Wave 3 declarative composed vocoder (2 stereo inputs: carrier + modulator) renders cleanly!
  const vocDev = createVocoderEngine({ preset: 'classic8' });
  const modSignal = makeSine(4096, sr, 440, 0.7);
  const carSignal = makeSine(4096, sr, 440, 0.7);
  const vocRes = await renderDevice(vocDev, {
    sampleRate: sr,
    seconds: 4096 / sr,
    input: [carSignal, carSignal, modSignal, modSignal],
  });
  assert.ok(rms(vocRes.outputs[0], 1024) > 0.05, 'declarative composed vocoder must produce audio');

  // 6. Wave 4 D08 declarative dynamic EQ attenuates loud resonance band without suppressing off-band tone.
  const dynEq = createDynamicEqEngine({
    bands: [
      {
        name: 'Resonance',
        freqHz: 2400,
        q: 4.0,
        mode: 'DownwardComp',
        thresholdDb: -24,
        ratio: 8,
        kneeDb: 2,
        rangeDb: 18,
        attackMs: 2,
        releaseMs: 40,
        detectorMode: 'RMS',
      },
    ],
  });
  const loudRes = makeSine(8192, sr, 2400, 0.7);
  const offBand = makeSine(8192, sr, 300, 0.35);
  const loudResOut = await renderDevice(dynEq, {
    sampleRate: sr,
    seconds: 8192 / sr,
    input: [loudRes, loudRes],
  });
  const offBandOut = await renderDevice(dynEq, {
    sampleRate: sr,
    seconds: 8192 / sr,
    input: [offBand, offBand],
  });
  const inLoudRms = rms(loudRes, 4096);
  const outLoudRms = rms(loudResOut.outputs[0], 4096);
  const inOffRms = rms(offBand, 4096);
  const outOffRms = rms(offBandOut.outputs[0], 4096);
  assert.ok(
    outLoudRms < inLoudRms * 0.55,
    `dynamic EQ must attenuate loud 2400 Hz resonance (in=${inLoudRms.toFixed(4)}, out=${outLoudRms.toFixed(4)})`,
  );
  assert.ok(
    Math.abs(outOffRms - inOffRms) / inOffRms < 0.08,
    `dynamic EQ must preserve off-band 300 Hz tone (in=${inOffRms.toFixed(4)}, out=${outOffRms.toFixed(4)})`,
  );
});

test('PC-038: poly({ outputs }) creates independent stereo output busses per named lane', async () => {
  const sr = 48_000;
  const inst = createInstrument({ id: 'test-poly-multibus', name: 'Poly MultiBus' });
  const voices = inst.poly(
    'voices',
    2,
    (v) => {
      const oscA = v.add('osc_a', oscillator, { waveform: 'Sine', frequency: 220, level: 0.6 });
      const oscB = v.add('osc_b', oscillator, { waveform: 'Sine', frequency: 880, level: 0.0 });
      v.connect(v.inputs.pitch, oscA.parameters.frequency);
      v.connect(oscA, v.outputs.lane1);
      v.connect(oscB, v.outputs.lane2);
    },
    { outputs: ['lane1', 'lane2'] },
  );
  assert.ok(voices.outputs.lane1, 'voices.outputs.lane1 must exist');
  assert.ok(voices.outputs.lane2, 'voices.outputs.lane2 must exist');

  // Route only lane1 to output -> loud signal; routing only lane2 -> silent!
  const lane1Gain = inst.add('lane1_gain', gain, { level: 1 });
  const lane2Gain = inst.add('lane2_gain', gain, { level: 0 });
  const sum = inst.mix('bus', [lane1Gain, lane2Gain]);
  inst.connect(inst.inputs.midi, voices.inputs.midi);
  inst.connect(voices.outputs.lane1, lane1Gain);
  inst.connect(voices.outputs.lane2, lane2Gain);
  inst.connect(sum, inst.outputs.audio);
  inst.control('lane1Level', lane1Gain.parameters.level);
  inst.control('lane2Level', lane2Gain.parameters.level);

  const notes = [{ time: 0, note: 60, velocity: 100, duration: 0.1 }];
  const resLane1 = await renderDevice(inst, {
    sampleRate: sr,
    seconds: 0.1,
    notes,
    controls: { lane1Level: 1, lane2Level: 0 },
  });
  const resLane2 = await renderDevice(inst, {
    sampleRate: sr,
    seconds: 0.1,
    notes,
    controls: { lane1Level: 0, lane2Level: 1 },
  });
  assert.ok(rms(resLane1.outputs[0], 3072) > 0.1, 'lane1 must carry audible signal');
  assert.ok(rms(resLane2.outputs[0], 3072) < 1e-3, 'lane2 must stay isolated and silent');
});
