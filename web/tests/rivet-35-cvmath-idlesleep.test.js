import test from 'node:test';
import assert from 'node:assert/strict';
import {
  adsr,
  createInstrument,
  cvMath,
  gain,
  midiClip,
  modulatedGain,
  sineOscillator,
  slewControl,
  voiceSynth,
} from '../../packages/manifold/index.js';
import { events, toMidiClipBankV3 } from '../../packages/manifold/pattern.js';
import { renderDevice } from '../../packages/manifold/headless.js';

test('RIVET-35: idleSleep: true does not deadlock midiClip -> poly(env * slew(velocity)) synth', async () => {
  const sr = 48000;
  // Note fires at beat 1.0 (t = 0.5 s @ 120 BPM) after 0.5 s of initial silence.
  const pat = events([{ beat: 1.0, note: 60, velocity: 110, duration: 0.5 }], { lengthBeats: 4 });
  const bank = toMidiClipBankV3([pat, pat]);

  const makePolyClipSynth = (idleSleep) => {
    const dev = createInstrument({
      id: 'poly-clip-mul',
      name: 'Poly Clip Mul',
      idleSleep,
    });
    const clip = dev.add('clip', midiClip, {
      play: 'Play',
      tempo: 120,
      lengthBeats: 4,
    });
    clip.resource(bank);
    const voices = dev.poly(2, (v) => {
      const osc = v.add('osc', sineOscillator);
      const env = v.add('env', adsr, { attack: 0.005, decay: 0.1, sustain: 0.8, release: 0.05 });
      const velSlew = v.add('velSlew', slewControl, {
        riseSamples: 5,
        fallSamples: 5,
        timeMode: 'Ms',
      });
      const ampCv = v.add('ampCv', cvMath, { operation: 'Multiply', constant: 0 });
      const vca = v.add('vca', modulatedGain, { base: 0, depth: 1 });
      v.connect(v.inputs.pitch, osc.inputs.frequency);
      v.connect(v.inputs.gate, env.inputs.gate);
      v.connect(v.inputs.velocity, velSlew.inputs.cv);
      v.connect(env.outputs.level, ampCv.inputs.a);
      v.connect(velSlew.outputs.out, ampCv.inputs.b);
      v.connect(osc, vca.inputs.audio);
      v.connect(ampCv.outputs.out, vca.inputs.cv);
      v.connect(vca, v.outputs.audio);
      v.level(env.outputs.level);
    });
    dev.connect(clip.outputs.midi, voices.inputs.midi);
    dev.connect(voices, dev.outputs.audio);
    return dev;
  };

  const renderOpts = {
    sampleRate: sr,
    seconds: 0.9,
    notes: [],
    transport: { playing: true, tempoBpm: 120 },
  };
  const sleepOn = await renderDevice(makePolyClipSynth(true), renderOpts);
  const sleepOff = await renderDevice(makePolyClipSynth(false), renderOpts);

  const windowPeak = (arr, t0, t1) => {
    const a = Math.round(t0 * sr);
    const b = Math.round(t1 * sr);
    let pk = 0;
    for (let i = a; i < b && i < arr.length; i++) pk = Math.max(pk, Math.abs(arr[i]));
    return pk;
  };

  // Pre-note silence (0..0.45 s) and post-note sound (0.55..0.75 s) must match idleSleep=false!
  assert.ok(windowPeak(sleepOn.outputs[0], 0.0, 0.45) < 1e-6, 'pre-note should be silent');
  const notePkOn = windowPeak(sleepOn.outputs[0], 0.55, 0.75);
  const notePkOff = windowPeak(sleepOff.outputs[0], 0.55, 0.75);
  assert.ok(notePkOn > 0.08, `expected poly synth to wake and sound at t=0.5s, got ${notePkOn}`);
  assert.ok(
    Math.abs(notePkOn - notePkOff) < 1e-5,
    `idleSleep=true (${notePkOn}) must match idleSleep=false (${notePkOff})`,
  );
});

test('RIVET-35b: midiClip behind an initially muted track gain wakes at host TransportSpan PPQ when gain opens', async () => {
  const sr = 48000;
  // Notes at beat 0.0 (t=0) and beat 2.0 (t=1.0 s @ 120 BPM). Track gain opens at t=0.75 s (beat 1.5).
  const pat = events(
    [
      { beat: 0.0, note: 60, velocity: 100, duration: 0.4 },
      { beat: 2.0, note: 67, velocity: 110, duration: 0.4 },
    ],
    { lengthBeats: 4 },
  );
  const bank = toMidiClipBankV3([pat, pat]);

  const dev = createInstrument({ id: 'muted-clip-wake', name: 'Muted Clip Wake', idleSleep: true });
  const clip = dev.add('clip', midiClip, {
    play: 'Play',
    tempo: 120,
    lengthBeats: 4,
  });
  clip.resource(bank);
  const synth = dev.add('synth', voiceSynth);
  const trackGain = dev.add('trackGain', gain, { level: 0.0 });
  dev.connect(clip.outputs.midi, synth.inputs.midi);
  dev.connect(synth, trackGain);
  dev.connect(trackGain, dev.outputs.audio);
  dev.expose({ trackLevel: trackGain.parameters.level });

  const rendered = await renderDevice(dev, {
    sampleRate: sr,
    seconds: 1.3,
    notes: [],
    transport: { playing: true, tempoBpm: 120 },
    automation: [{ time: 0.75, control: 'trackLevel', value: 1.0 }],
  });

  const windowPeak = (arr, t0, t1) => {
    const a = Math.round(t0 * sr);
    const b = Math.round(t1 * sr);
    let pk = 0;
    for (let i = a; i < b && i < arr.length; i++) pk = Math.max(pk, Math.abs(arr[i]));
    return pk;
  };

  assert.ok(windowPeak(rendered.outputs[0], 0.0, 0.7) < 1e-6, 'muted region should stay silent');
  assert.ok(
    windowPeak(rendered.outputs[0], 1.02, 1.2) > 0.1,
    'beat 2.0 note should fire cleanly at t=1.0s after gain opens at t=0.75s',
  );
});
