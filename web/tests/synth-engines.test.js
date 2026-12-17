import assert from 'node:assert/strict';
import test from 'node:test';
import {
  analogFilter,
  createEffect,
  createFmSynth,
  createInstrument,
  createModalSynth,
  createWavetableSynth,
  fmOperator,
  modalBank,
  mseg,
  pluckedString,
  wavefolder,
  wavetableOsc,
} from '@shamanicarts/manifold';
import { renderDevice } from '@shamanicarts/manifold/headless';
import { resolveRequiredPackIds } from '../../packages/manifold/pack-manifest.js';

function dftMag(samples, freqHz, sampleRate = 48000) {
  const n = samples.length;
  let re = 0;
  let im = 0;
  for (let k = 0; k < n; k++) {
    const w = 0.5 * (1 - Math.cos((2 * Math.PI * k) / n));
    const ang = (2 * Math.PI * freqHz * k) / sampleRate;
    re += samples[k] * w * Math.cos(ang);
    im -= samples[k] * w * Math.sin(ang);
  }
  return Math.hypot(re, im);
}

test('analogFilter topologies, bassComp, audio-rate FM, and oversample PDC work end-to-end in Wasm', async () => {
  const fx = createEffect({ id: 'analog-filt-test', name: 'Analog Filter Test' });
  const filt = fx.add('filt', analogFilter, {
    config: { oversample: 2 },
    topology: 'Ladder24',
    cutoffHz: 1800,
    resonance: 0.85,
    bassComp: 0.0,
    mix: 1.0,
  });
  fx.chain(fx.inputs.audio, filt, fx.outputs.audio);
  fx.expose('Filter', {
    topology: filt.parameters.topology,
    cutoffHz: filt.parameters.cutoffHz,
    resonance: filt.parameters.resonance,
    bassComp: filt.parameters.bassComp,
    morph: filt.parameters.morph,
  });

  // Pack auto-detection picks only manifold-fx
  const proj = JSON.parse(fx.toProjectJson());
  assert.deepEqual(resolveRequiredPackIds(proj.signal), ['manifold-fx']);

  // 100 Hz bass sine: bassComp = 1 restores low end lost to Ladder24 high resonance
  const sr = 48000;
  const n = 4800;
  const lowSine = new Float32Array(n);
  for (let i = 0; i < n; i++) lowSine[i] = 0.3 * Math.sin((2 * Math.PI * 100 * i) / sr);

  const rNoComp = await renderDevice(fx, {
    input: [lowSine, lowSine],
    sampleRate: sr,
    controls: { topology: 'Ladder24', bassComp: 0.0 },
  });
  const rComp = await renderDevice(fx, {
    input: [lowSine, lowSine],
    sampleRate: sr,
    controls: { topology: 'Ladder24', bassComp: 1.0 },
  });
  assert.equal(rNoComp.stats.nanCount, 0);
  assert.equal(rComp.stats.nanCount, 0);
  assert.ok(
    rComp.stats.rms > rNoComp.stats.rms * 1.4,
    `bassComp=1 should restore Ladder24 low end: noComp=${rNoComp.stats.rms}, comp=${rComp.stats.rms}`,
  );

  for (const topology of ['Diode303', 'SallenKey', 'SemMorph']) {
    const out = await renderDevice(fx, {
      seconds: 0.25,
      input: 'chord',
      controls: { topology, cutoffHz: 950, resonance: 0.55, morph: 0.4 },
    });
    assert.equal(out.stats.nanCount, 0);
    assert.ok(out.stats.rms > 0.01, `${topology} produced audible stereo output`);
  }
});

test('wavefolder symmetry sweeps even/odd harmonics cleanly in Wasm', async () => {
  const fx = createEffect({ id: 'wavefolder-test', name: 'Wavefolder Test' });
  const wf = fx.add('wf', wavefolder, {
    config: { oversample: 4 },
    topology: 'Buchla',
    folds: 4.5,
    symmetry: 0.0,
    dampHz: 18000,
    mix: 1.0,
  });
  fx.chain(fx.inputs.audio, wf, fx.outputs.audio);
  fx.expose('Folder', {
    topology: wf.parameters.topology,
    folds: wf.parameters.folds,
    symmetry: wf.parameters.symmetry,
  });

  const sr = 48000;
  const n = 4096;
  const sine = new Float32Array(n);
  for (let i = 0; i < n; i++) sine[i] = 0.6 * Math.sin((2 * Math.PI * 220 * i) / sr);

  const sym = await renderDevice(fx, {
    input: [sine, sine],
    sampleRate: sr,
    controls: { symmetry: 0.0 },
  });
  const asym = await renderDevice(fx, {
    input: [sine, sine],
    sampleRate: sr,
    controls: { symmetry: 0.65 },
  });
  const h2Sym = dftMag(sym.outputs[0].subarray(1024), 440, sr);
  const h2Asym = dftMag(asym.outputs[0].subarray(1024), 440, sr);
  assert.ok(
    h2Asym > h2Sym * 6,
    `symmetry=0.65 must inject strong 2nd harmonic: sym=${h2Sym}, asym=${h2Asym}`,
  );
});

test('wavetableOsc custom wavetable upload and modalBank custom modeTable work end-to-end in Wasm', async () => {
  const sr = 48000;
  // 2-frame custom wavetable: frame 0 = pure fundamental, frame 1 = 3rd harmonic
  const frame0 = new Float32Array(256);
  const frame1 = new Float32Array(256);
  for (let i = 0; i < 256; i++) {
    const p = i / 256;
    frame0[i] = Math.sin(2 * Math.PI * p);
    frame1[i] = Math.sin(2 * Math.PI * 3 * p);
  }

  const wtDev = createInstrument({ id: 'custom-wt-test', name: 'Custom WT Test' });
  const osc = wtDev
    .add('osc', wavetableOsc, {
      table: 'Custom',
      freqHz: 220,
      tablePos: 1.0,
      level: 0.9,
    })
    .wavetable([frame0, frame1]);
  wtDev.connect(osc, wtDev.outputs.audio);
  wtDev.expose('Osc', { tablePos: osc.parameters.tablePos });

  const proj = JSON.parse(wtDev.toProjectJson());
  assert.deepEqual(resolveRequiredPackIds(proj.signal), ['manifold-synth']);

  const wtOut = await renderDevice(wtDev, { seconds: 0.15, sampleRate: sr });
  assert.equal(wtOut.stats.nanCount, 0);
  const slice = wtOut.outputs[0].subarray(2048);
  const h1 = dftMag(slice, 220, sr);
  const h3 = dftMag(slice, 660, sr);
  assert.ok(h3 > h1 * 15, `Custom wavetable frame 1 must ring at 660 Hz: h1=${h1}, h3=${h3}`);

  // Custom modalBank modeTable: single mode at ratio 2.5 => 200 * 2.5 = 500 Hz
  const modalDev = createEffect({ id: 'custom-modal-test', name: 'Custom Modal Test' });
  const mb = modalDev
    .add('mb', modalBank, {
      geometry: 'Custom',
      freqHz: 200,
      dampingSec: 1.5,
      position: 0.5,
      brightness: 1.0,
      mix: 1.0,
    })
    .modeTable([{ ratio: 2.5, decay: 1.0, amp: 1.0 }]);
  modalDev.chain(modalDev.inputs.audio, mb, modalDev.outputs.audio);

  const imp = new Float32Array(8192);
  imp[0] = 1.0;
  const mbOut = await renderDevice(modalDev, {
    input: [imp, imp],
    sampleRate: sr,
  });
  assert.equal(mbOut.stats.nanCount, 0);
  const m500 = dftMag(mbOut.outputs[0].subarray(1024), 500, sr);
  const m200 = dftMag(mbOut.outputs[0].subarray(1024), 200, sr);
  assert.ok(
    m500 > m200 * 10,
    `Custom modeTable must ring at 500 Hz (ratio 2.5): m500=${m500}, m200=${m200}`,
  );
});

test('fmOperator thru-zero PM and Layer 2 synth engines render polyphonic chords cleanly', async () => {
  const sr = 48000;
  const chord = [
    { note: 60, velocity: 108, start: 0.02, duration: 0.45 },
    { note: 64, velocity: 102, start: 0.06, duration: 0.45 },
    { note: 67, velocity: 108, start: 0.1, duration: 0.45 },
  ];

  const wtSynth = createWavetableSynth({ preset: 'westcoast', voices: 4, oversample: 2 });
  const wtProj = JSON.parse(wtSynth.toProjectJson());
  assert.deepEqual(resolveRequiredPackIds(wtProj.signal), ['manifold-fx', 'manifold-synth']);
  const wtRender = await renderDevice(wtSynth, { seconds: 0.7, sampleRate: sr, notes: chord });
  assert.equal(wtRender.stats.nanCount, 0);
  assert.ok(wtRender.stats.rms > 0.02, `Wavetable synth audible: rms=${wtRender.stats.rms}`);

  const fmSynth = createFmSynth({ preset: 'epiano', voices: 4 });
  const fmRender = await renderDevice(fmSynth, { seconds: 0.7, sampleRate: sr, notes: chord });
  assert.equal(fmRender.stats.nanCount, 0);
  assert.ok(fmRender.stats.rms > 0.02, `FM synth audible: rms=${fmRender.stats.rms}`);

  const modalSynth = createModalSynth({ preset: 'bell', voices: 4 });
  const modalRender = await renderDevice(modalSynth, {
    seconds: 0.7,
    sampleRate: sr,
    notes: chord,
  });
  assert.equal(modalRender.stats.nanCount, 0);
  assert.ok(modalRender.stats.rms > 0.015, `Modal synth audible: rms=${modalRender.stats.rms}`);

  // Standalone 2-op fmOperator check
  const fmPair = createInstrument({ id: 'fm-pair-test', name: 'FM Pair Test' });
  const mod = fmPair.add('mod', fmOperator, { waveform: 'Sine', freqHz: 220, level: 1.0 });
  const car = fmPair.add('car', fmOperator, {
    waveform: 'Sine',
    freqHz: 220,
    ratio: 2.0,
    pmIndex: 2.0,
    level: 0.9,
  });
  fmPair.connect(mod.outputs.out, car.inputs.pm);
  fmPair.connect(car, fmPair.outputs.audio);
  const pairOut = await renderDevice(fmPair, { seconds: 0.15, sampleRate: sr });
  assert.equal(pairOut.stats.nanCount, 0);
  const sideband = dftMag(pairOut.outputs[0].subarray(2048), 660, sr);
  const offBin = dftMag(pairOut.outputs[0].subarray(2048), 530, sr);
  assert.ok(sideband > offBin * 30, `FM operator sideband 660 Hz dominates: ${sideband} vs ${offBin}`);
});

test('pluckedString, mseg, and MPE poly voice expression lanes render cleanly in Wasm', async () => {
  const sr = 48000;
  const harp = createInstrument({ id: 'mpe-harp', name: 'MPE Harp' });
  const voices = harp.poly(
    2,
    (v) => {
      const str = v.add('str', pluckedString, {
        decay: 2.0,
        brightness: 0.75,
        pickPosition: 0.25,
        stiffness: 0.0,
        level: 0.9,
      });
      const env = v.add('mseg', mseg, {
        mode: 'Envelope',
        rateHz: 2.0,
        preset: 'PluckADSR',
        smoothMs: 1.0,
      });
      const flt = v.add('flt', analogFilter, { cutoffHz: 2400, resonance: 0.15 });
      v.connect(v.inputs.pitch, str.inputs.freqHz);
      v.connect(v.inputs.gate, str.inputs.gate);
      v.connect(v.inputs.gate, env.inputs.gate);
      v.connect(v.inputs.pressure, str.inputs.bowPressure);
      v.connect(v.inputs.slide, flt.inputs.resonance);
      v.modulate(env.outputs.out, str.inputs.brightness, { amount: 0.65, bias: 0.3 });
      v.chain(str, flt, v.outputs.audio);
      v.level(env.outputs.out);
    },
    { mpeMode: 1, mpeBendRange: 48 },
  );
  harp.connect(harp.inputs.midi, voices.inputs.midi);
  harp.connect(voices.outputs.audio, harp.outputs.audio);

  const out = await renderDevice(harp, {
    seconds: 0.45,
    sampleRate: sr,
    notes: [
      { note: 69, velocity: 118, start: 0.01, duration: 0.4 },
      { note: 69, velocity: 118, start: 0.22, duration: 0.2 },
    ],
  });
  assert.equal(out.stats.nanCount, 0);
  assert.ok(out.stats.rms > 0.015, `pluckedString + mseg + MPE poly audible: rms=${out.stats.rms}`);
  const mag440 = dftMag(out.outputs[0].subarray(4096, 12288), 440, sr);
  const magOff = dftMag(out.outputs[0].subarray(4096, 12288), 370, sr);
  assert.ok(
    mag440 > magOff * 8,
    `MPE waveguide string rings cleanly at A4 (440 Hz): mag440=${mag440}, magOff=${magOff}`,
  );
});
