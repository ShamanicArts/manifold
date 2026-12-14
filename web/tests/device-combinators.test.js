import test from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import {
  adEnvelope,
  adsr,
  clock,
  compressor,
  createEffect,
  createInstrument,
  dcBlocker,
  delay,
  distortion,
  extendedOscillator,
  lfo,
  modulatedSvf,
  noiseGate,
  panner,
  reverb,
  svf,
} from '@shamanicarts/manifold';
import { compareAudio, renderDevice } from '@shamanicarts/manifold/headless';
import { GraphWorkspace } from '@shamanicarts/manifold/graph';

const CLI = fileURLToPath(new URL('../../packages/manifold/cli.js', import.meta.url));

test('device.poly builds a real multi-voice synth with ganged controls, presets, and audible chords', async () => {
  const synth = createInstrument({ id: 'polysaw-test', name: 'PolySaw Test' });
  const voices = synth.poly('voices', 4, (voice) => {
    const osc = voice.add('osc', extendedOscillator, {
      waveform: 'supersaw',
      unisonVoices: 3,
      detuneCents: 15,
      level: 0.8,
    });
    const filt = voice.add('filter', modulatedSvf, {
      mode: 'lowpass',
      cutoff: 2400,
      resonance: 0.35,
      cvDepthHz: 2000,
    });
    const amp = voice.add('amp', adsr, {
      attack: 0.005,
      decay: 0.15,
      sustain: 0.7,
      release: 0.25,
    });
    const fenv = voice.add('fenv', adsr, {
      attack: 0.005,
      decay: 0.25,
      sustain: 0.2,
      release: 0.3,
    });
    voice.connect(voice.inputs.pitch, osc.inputs.frequency);
    voice.connect(voice.inputs.gate, amp.inputs.gate);
    voice.connect(voice.inputs.gate, fenv.inputs.gate);
    voice.connect(fenv.outputs.level, filt.inputs.cv);
    voice.level(amp.outputs.level);
    voice.chain(osc, filt, amp, voice.outputs.audio);
    voice.expose('Synth', {
      waveform: osc.parameters.waveform,
      cutoff: [filt.parameters.cutoff, { unit: 'Hz' }],
      release: [amp.parameters.release, { unit: 's' }],
    });
  });

  const space = synth.add('space', reverb, { wet: 0.25 });
  synth.chain(synth.inputs.midi, voices, space, synth.outputs.audio);
  const exposed = synth.expose('Synth', {
    waveform: voices.controls.waveform,
    cutoff: voices.controls.cutoff,
    release: voices.controls.release,
  });

  // Logarithmic scaling inferred automatically for Hz and s controls.
  assert.equal(exposed.cutoff.scale, 'log');
  assert.equal(exposed.release.scale, 'log');
  assert.equal(exposed.waveform.discrete, true);
  assert.ok(exposed.waveform.choices.includes('Supersaw'));

  synth
    .preset('Bright Saw', { waveform: 'supersaw', cutoff: 6000 })
    .preset('Dark Sine', { waveform: 'sine', cutoff: 400 });

  assert.equal(synth.validate().valid, true);
  assert.deepEqual(synth.validate().warnings, []);

  // Presets round-trip through GraphWorkspace / project.json.
  const project = JSON.parse(synth.toProjectJson());
  assert.equal(project.presets.length, 2);
  const reopened = GraphWorkspace.fromProject(project).toProject();
  assert.deepEqual(reopened.presets, project.presets);

  // Render a 3-note chord under each preset and verify both sound finite & audibly distinct.
  const chord = [
    { note: 60, velocity: 100, start: 0.01, duration: 0.45 },
    { note: 64, velocity: 100, start: 0.01, duration: 0.45 },
    { note: 67, velocity: 100, start: 0.01, duration: 0.45 },
  ];
  const bright = await renderDevice(synth, { seconds: 0.6, notes: chord, preset: 'Bright Saw' });
  const dark = await renderDevice(synth, { seconds: 0.6, notes: chord, preset: 'Dark Sine' });
  assert.equal(bright.stats.silent, false);
  assert.equal(bright.stats.nanCount, 0);
  assert.equal(dark.stats.silent, false);
  assert.equal(compareAudio(bright.outputs, dark.outputs).audibleDifference, true);
});

test('macro, mix, wetDry, modulate, and validate lower cleanly and audibly shape audio', async () => {
  const fx = createEffect({ id: 'combo-fx', name: 'Combo FX' });
  const sat = fx.add('sat', distortion, { drive: 2, wetMix: 1 });
  const filter = fx.add('filter', modulatedSvf, { mode: 'lowpass', cutoff: 4000, resonance: 0.4 });
  const mod = fx.add('mod', lfo, { waveform: 'sine', rate: 3 });

  fx.modulate('lfoAmt', mod.outputs.out, filter.inputs.cv, { amount: 0.5, bias: 0 });
  const wet = fx.wetDry('wetDry', fx.inputs.audio, [sat, filter], { mix: 0.8 });
  const bus = fx.mix('bus', [[fx.inputs.audio, 0.2], [wet, 0.9]], { masterLevel: 0.9 });
  fx.connect(bus, fx.outputs.audio);

  // One macro sweeps filter cutoff DOWN (8000 -> 500) while sweeping drive UP (1 -> 18).
  const character = fx.macro(
    'character',
    [
      [filter.parameters.cutoff, 8000, 500],
      [sat.parameters.drive, 1, 18],
    ],
    { label: 'Character', default: 0.2, group: 'Macro' },
  );
  assert.equal(character.path, '/character');
  assert.equal(fx.validate().valid, true);
  assert.deepEqual(fx.validate().warnings, []);

  const low = await renderDevice(fx, { seconds: 0.4, input: 'chord', controls: { character: 0 } });
  const high = await renderDevice(fx, { seconds: 0.4, input: 'chord', controls: { character: 1 } });
  assert.equal(low.stats.nanCount, 0);
  assert.equal(high.stats.nanCount, 0);
  assert.equal(compareAudio(low.outputs, high.outputs).audibleDifference, true);

  // Disconnected node surfaces as a structured warning in validate().
  const orphan = fx.add('orphan', svf);
  fx.control('deadKnob', orphan.parameters.cutoff);
  const check = fx.validate();
  assert.equal(check.valid, true);
  assert.ok(check.warnings.some((w) => w.code === 'disconnected-node'));
  assert.ok(check.warnings.some((w) => w.code === 'disconnected-control'));
});

test('manifold guide CLI outputs self-describing topics in text and JSON', () => {
  const overview = execFileSync(process.execPath, [CLI, 'guide'], { encoding: 'utf8' });
  assert.match(overview, /device\.poly/);
  const polyJson = JSON.parse(
    execFileSync(process.execPath, [CLI, 'guide', 'poly', '--json'], { encoding: 'utf8' }),
  );
  assert.equal(polyJson.topic, 'poly');
  assert.match(polyJson.content, /voiceAllocator/);
});

test('new core & FX primitives (dcBlocker, panner, delay, adEnvelope, noiseGate, synced lfo, sidechain compressor) render cleanly in Wasm', async () => {
  const fx = createEffect({ id: 'phase3-primitives', name: 'Phase 3 Primitives' });
  const dc = fx.add('dc', dcBlocker, { cutoffHz: 25 });
  const pan = fx.add('pan', panner, { pan: -0.8, law: 'equal power' });
  const dly = fx.add('dly', delay, { config: { maxDelayMs: 250 }, timeMs: 12, feedback: 0.4, mix: 0.5, cvDepthMs: 4 });
  const mod = fx.add('lfo', lfo, { waveform: 'sine', sync: true, division: '1/8', tempo: 128 });
  const clk = fx.add('clk', clock, { tempo: 128, division: 'Quarter' });
  const env = fx.add('env', adEnvelope, { attack: 0.004, decay: 0.12, curve: 2.0 });
  const gate = fx.add('gate', noiseGate, { thresholdDb: -45, rangeDb: -60 });
  const comp = fx.add('comp', compressor, { thresholdDb: -18, ratio: 4, sidechain: false });

  fx.connect(mod.outputs.out, dly.inputs.cv);
  fx.connect(clk.outputs.tick, env.inputs.trigger);
  fx.chain(fx.inputs.audio, dc, pan, dly, env, gate, comp, fx.outputs.audio);
  fx.expose('Test', { pan: pan.parameters.pan, threshold: gate.parameters.thresholdDb });

  const leftPanned = await renderDevice(fx, { seconds: 0.5, input: 'chord', controls: { pan: -1 } });
  const rightPanned = await renderDevice(fx, { seconds: 0.5, input: 'chord', controls: { pan: 1 } });
  assert.equal(leftPanned.stats.nanCount, 0);
  assert.equal(leftPanned.stats.silent, false);
  assert.ok(leftPanned.stats.perChannel[0].rms > leftPanned.stats.perChannel[1].rms * 5);
  assert.ok(rightPanned.stats.perChannel[1].rms > rightPanned.stats.perChannel[0].rms * 5);
  assert.equal(compareAudio(leftPanned.outputs, rightPanned.outputs).audibleDifference, true);
});
