import assert from 'node:assert/strict';
import test from 'node:test';
import {
  bowedString,
  chaosOsc,
  convolver,
  createEffect,
  createInstrument,
  membraneDrum,
  multibandDynamics,
  oscillator,
  vocoder,
} from '@shamanicarts/manifold';
import { renderDevice } from '@shamanicarts/manifold/headless';

function rms(buf, start = 0, end = buf.length) {
  let sum = 0;
  for (let i = start; i < end; i++) sum += buf[i] * buf[i];
  return Math.sqrt(sum / Math.max(1, end - start));
}

test('convolver built-in IR presets & multibandDynamics OTT work end-to-end in Wasm', async () => {
  const fx = createEffect({ id: 'conv-ott-test', name: 'Convolver + OTT' });
  const conv = fx.add('conv', convolver, { preset: 'ConcertHall', mix: 0.75 });
  const ott = fx.add('ott', multibandDynamics, {
    thresholdDb: -18,
    downRatio: 6,
    upDepth: 0.7,
    mix: 1.0,
  });
  fx.chain(fx.inputs.audio, conv, ott, fx.outputs.audio);
  fx.expose('FX', { preset: conv.parameters.preset });

  const sr = 48000;
  const impulse = new Float32Array(sr * 0.4);
  impulse[0] = 0.9;
  for (const preset of ['ConcertHall', 'StudioPlate', 'SpringTank', 'GuitarCab4x12']) {
    const res = await renderDevice(fx, {
      input: [impulse, impulse],
      controls: { preset },
    });
    assert.equal(res.stats.nanCount, 0);
    assert.ok(rms(res.outputs[0], 512, 6000) > 0.005, `${preset} should produce audible IR tail`);
  }
});

test('20-band vocoder imprints modulator envelope onto carrier in Wasm', async () => {
  const dev = createInstrument({ id: 'vocoder-test', name: 'Vocoder Test' });
  const car = dev.add('car', oscillator, { frequency: 110, waveform: 'saw', level: 0.5 });
  const mod = dev.add('mod', oscillator, { frequency: 800, waveform: 'sine', level: 0.0 });
  const voc = dev.add('voc', vocoder, { formantShift: 0, bandwidth: 1.2, sibilance: 0.2, level: 2.5, mix: 1.0 });
  dev.connect(car, voc.inputs.carrier);
  dev.connect(mod, voc.inputs.modulator);
  dev.connect(voc, dev.outputs.audio);
  dev.expose('Voc', { modLevel: mod.parameters.level });

  const silent = await renderDevice(dev, { seconds: 0.15, controls: { modLevel: 0.0 } });
  const active = await renderDevice(dev, { seconds: 0.15, controls: { modLevel: 0.6 } });
  assert.ok(rms(silent.outputs[0], 1024) < 1e-4, 'silent modulator must keep vocoder silent');
  assert.ok(rms(active.outputs[0], 1024) > 0.04, 'active modulator must open carrier through vocoder');
});

test('physical bowedString, membraneDrum, and chaosOsc render finite musical audio in Wasm', async () => {
  // Bowed string
  const bowDev = createInstrument({ id: 'bow-test', name: 'Bowed Violin' });
  const bow = bowDev.add('bow', bowedString, { bowForce: 3.2, bowVelocity: 0.6, bodyResonance: 0.6 });
  bowDev.chain(bowDev.inputs.midi, bow, bowDev.outputs.audio);
  const bowRes = await renderDevice(bowDev, {
    seconds: 0.35,
    notes: [{ time: 0, duration: 0.3, note: 62, velocity: 110 }],
  });
  assert.equal(bowRes.stats.nanCount, 0);
  assert.ok(rms(bowRes.outputs[0], 4096) > 0.03, 'bowedString should sustain bowed tone');

  // Membrane drum
  const drumDev = createInstrument({ id: 'drum-test', name: 'Membrane Drum' });
  const drum = drumDev.add('drum', membraneDrum, {
    pitchHz: 95,
    decayS: 0.3,
    pitchDrop: 12,
    snareBuzz: 0.45,
  });
  drumDev.chain(drumDev.inputs.midi, drum, drumDev.outputs.audio);
  const drumRes = await renderDevice(drumDev, {
    seconds: 0.35,
    notes: [{ time: 0, duration: 0.1, note: 48, velocity: 120 }],
  });
  assert.equal(drumRes.stats.nanCount, 0);
  assert.ok(rms(drumRes.outputs[0], 0, 2048) > 0.05, 'membraneDrum should produce punchy strike');

  // Chaos oscillator (all 4 modes)
  const chaosDev = createInstrument({ id: 'chaos-test', name: 'Chaos Osc' });
  const osc = chaosDev.add('osc', chaosOsc, { mode: 'Lorenz', rateHz: 180, chaos: 0.75, level: 0.5 });
  chaosDev.chain(osc, chaosDev.outputs.audio);
  chaosDev.expose('Chaos', { mode: osc.parameters.mode });
  for (const mode of ['Lorenz', 'Rossler', 'Chua', 'Rungler']) {
    const res = await renderDevice(chaosDev, { seconds: 0.15, controls: { mode } });
    assert.equal(res.stats.nanCount, 0);
    assert.ok(rms(res.outputs[0], 512) > 0.01, `chaosOsc ${mode} should emit non-silent chaos`);
  }
});
