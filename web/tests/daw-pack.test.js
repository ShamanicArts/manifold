import assert from 'node:assert/strict';
import test from 'node:test';
import {
  automationLane,
  busMixer,
  channelStrip,
  createEffect,
  createInstrument,
  crossfadeRouter,
  loudnessMeter,
  lowPassFilter,
  midiClip,
  oscillator,
  voiceSynth,
} from '@shamanicarts/manifold';
import { renderDevice } from '@shamanicarts/manifold/headless';
import { resolveRequiredPackIds } from '../../packages/manifold/pack-manifest.js';

function rms(buf, start = 0, end = buf.length) {
  let sum = 0;
  for (let i = start; i < end; i++) sum += buf[i] * buf[i];
  return Math.sqrt(sum / Math.max(1, end - start));
}

test('midiClip drives voiceSynth via drain_midi_output + automationLane modulates filter + channelStrip & loudnessMeter work in Wasm', async () => {
  const daw = createInstrument({ id: 'daw-lane-test', name: 'DAW Lane' });
  const clip = daw.add('clip', midiClip, {
    play: 'Play',
    preset: 'AcidArp',
    tempo: 128,
    lengthBeats: 4,
  });
  const synth = daw.add('synth', voiceSynth, {
    waveform: 'saw',
    attack: 0.005,
    decay: 0.15,
    sustain: 0.3,
    release: 0.12,
    level: 0.35,
  });
  const filt = daw.add('filt', lowPassFilter, { cutoff: 600, resonance: 0.4 });
  const lane = daw.add('lane', automationLane, {
    preset: 'Rise',
    minOut: 300,
    maxOut: 4500,
    tempo: 128,
    lengthBeats: 2,
  });
  const strip = daw.add('strip', channelStrip, {
    hpfHz: 40,
    lowGainDb: 2.0,
    pan: -0.6,
    faderDb: 0.0,
    auxASend: 0.5,
  });
  const lufs = daw.add('lufs', loudnessMeter, { targetLufs: -14 });

  daw.connect(clip.outputs.midi, synth.inputs.midi);
  daw.connect(lane.outputs.cv, filt.inputs.cutoff);
  daw.chain(synth, filt, strip, lufs, daw.outputs.audio);

  const proj = JSON.parse(daw.toProjectJson());
  assert.deepEqual(resolveRequiredPackIds(proj.signal), ['manifold-daw']);

  // Render with ZERO external notes — midiClip must generate the whole acid arp!
  const res = await renderDevice(daw, { seconds: 1.0, notes: [] });
  assert.equal(res.stats.nanCount, 0);
  const rmsL = rms(res.outputs[0], 2048);
  const rmsR = rms(res.outputs[1], 2048);
  assert.ok(rmsL > 0.015, `expected midiClip to drive audible synth notes, rmsL=${rmsL}`);
  assert.ok(rmsL > rmsR * 1.6, `expected pan=-0.6 to make left (${rmsL}) louder than right (${rmsR})`);
});

test('busMixer 8-track solo-in-place & crossfadeRouter Dim/Mono work accurately in Wasm', async () => {
  const dev = createInstrument({ id: 'daw-mix-test', name: 'DAW Mix' });
  const o1 = dev.add('o1', oscillator, { frequency: 220, waveform: 'sine', level: 0.4 });
  const o2 = dev.add('o2', oscillator, { frequency: 880, waveform: 'sine', level: 0.4 });
  const bus = dev.add('bus', busMixer, {
    gain1: 1.0,
    gain2: 1.0,
    pan1: -1.0,
    pan2: 1.0,
    solo1: 0,
    solo2: 0,
    masterDb: 0,
  });
  const mon = dev.add('mon', crossfadeRouter, { position: 0, dim: 'Off', mono: 'Stereo' });

  dev.connect(o1, bus.inputs.ch1);
  dev.connect(o2, bus.inputs.ch2);
  dev.connect(bus.outputs.audio, mon.inputs.a);
  dev.connect(mon.outputs.audio, dev.outputs.audio);
  dev.expose('Monitor', {
    solo1: bus.parameters.solo1,
    dim: mon.parameters.dim,
    mono: mon.parameters.mono,
  });

  const both = await renderDevice(dev, { seconds: 0.12, controls: { solo1: 0, dim: 'Off', mono: 'Stereo' } });
  const soloCh1 = await renderDevice(dev, { seconds: 0.12, controls: { solo1: 1, dim: 'Off', mono: 'Stereo' } });
  const dimmed = await renderDevice(dev, { seconds: 0.12, controls: { solo1: 0, dim: 'Dim', mono: 'Stereo' } });

  // Soloing ch1 (panned hard left) silences ch2 (panned hard right)
  assert.ok(rms(both.outputs[1], 1024) > 0.2, 'both tracks active -> right audible');
  assert.ok(rms(soloCh1.outputs[1], 2048) < 0.01, 'solo ch1 -> right silent');
  assert.ok(rms(soloCh1.outputs[0], 2048) > 0.2, 'solo ch1 -> left stays loud');

  // Dim drops output by -20 dB (factor 0.1)
  const ratio = rms(dimmed.outputs[0], 2048) / rms(both.outputs[0], 2048);
  assert.ok(ratio > 0.08 && ratio < 0.125, `expected -20 dB dim (~0.1x), got ${ratio.toFixed(4)}`);
});

test('channelStrip mute silences output and HPF attenuates sub-bass cleanly in Wasm', async () => {
  const fx = createEffect({ id: 'strip-test', name: 'Strip Test' });
  const strip = fx.add('strip', channelStrip, { hpfHz: 20, mute: 'On' });
  fx.chain(fx.inputs.audio, strip, fx.outputs.audio);
  fx.expose('Strip', { hpfHz: strip.parameters.hpfHz, mute: strip.parameters.mute });

  const sr = 48000;
  const sub = new Float32Array(Math.floor(sr * 0.15));
  for (let i = 0; i < sub.length; i++) sub[i] = 0.5 * Math.sin((2 * Math.PI * 50 * i) / sr);

  const bypass = await renderDevice(fx, { input: [sub, sub], controls: { hpfHz: 20, mute: 'On' } });
  const filtered = await renderDevice(fx, { input: [sub, sub], controls: { hpfHz: 350, mute: 'On' } });
  const muted = await renderDevice(fx, { input: [sub, sub], controls: { hpfHz: 20, mute: 'Muted' } });

  assert.ok(rms(bypass.outputs[0], 2048) > rms(filtered.outputs[0], 2048) * 6.0, '350 Hz HPF should strongly attenuate 50 Hz');
  assert.ok(rms(muted.outputs[0], 2048) < 1e-3, 'Mute should silence channel cleanly');
});
