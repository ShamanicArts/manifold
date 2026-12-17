import assert from 'node:assert/strict';
import test from 'node:test';
import {
  createEffect,
  createInstrument,
  foaBinaural,
  foaDecoder,
  foaEncoder,
  foaMixer,
  foaReverb,
  foaRotator,
  oscillator,
  spatialPanner,
} from '@shamanicarts/manifold';
import { renderDevice } from '@shamanicarts/manifold/headless';
import { resolveRequiredPackIds } from '../../packages/manifold/pack-manifest.js';

function rms(buf, start = 0, end = buf.length) {
  let sum = 0;
  for (let i = start; i < end; i++) sum += buf[i] * buf[i];
  return Math.sqrt(sum / Math.max(1, end - start));
}

test('single-wire FOA chain (encoder -> rotator -> reverb -> binaural) renders accurate 3D binaural audio in Wasm', async () => {
  const dev = createInstrument({ id: 'foa-chain-test', name: 'FOA Chain' });
  const osc = dev.add('osc', oscillator, { frequency: 900, waveform: 'sine', level: 0.4 });
  const enc = dev.add('enc', foaEncoder, { azimuth: 90, elevation: 0, distance: 1.0 });
  const rot = dev.add('rot', foaRotator, { yaw: 0, pitch: 0, roll: 0, smoothingMs: 0 });
  const rev = dev.add('rev', foaReverb, { decay: 1.5, mix: 0.0 });
  const bin = dev.add('bin', foaBinaural, { headWidth: 1.0, pinnaDepth: 0.8, mix: 1.0 });

  // Single-wire SignalKind::Ambisonics chaining!
  dev.chain(osc, enc, rot, rev, bin, dev.outputs.audio);
  dev.expose('Spatial', {
    azimuth: enc.parameters.azimuth,
    yaw: rot.parameters.yaw,
    reverbMix: rev.parameters.mix,
  });

  const proj = JSON.parse(dev.toProjectJson());
  assert.deepEqual(resolveRequiredPackIds(proj.signal), ['manifold-spatial']);

  // 1. Source at +90° (Left) -> Left ear substantially louder than Right ear
  const leftRes = await renderDevice(dev, {
    seconds: 0.15,
    controls: { azimuth: 90, yaw: 0, reverbMix: 0 },
  });
  const rmsL_left = rms(leftRes.outputs[0], 1024);
  const rmsR_left = rms(leftRes.outputs[1], 1024);
  assert.ok(
    rmsL_left > rmsR_left * 1.4,
    `expected +90° left (${rmsL_left.toFixed(4)}) > right (${rmsR_left.toFixed(4)})`,
  );

  // 2. Source at -90° (Right) -> mirrors cleanly to Right ear
  const rightRes = await renderDevice(dev, {
    seconds: 0.15,
    controls: { azimuth: -90, yaw: 0, reverbMix: 0 },
  });
  const rmsL_right = rms(rightRes.outputs[0], 1024);
  const rmsR_right = rms(rightRes.outputs[1], 1024);
  assert.ok(
    rmsR_right > rmsL_right * 1.4,
    `expected -90° right (${rmsR_right.toFixed(4)}) > left (${rmsL_right.toFixed(4)})`,
  );

  // 3. Rotating a +90° source by yaw = -90° brings it to dead center (L ≈ R)
  const centerRes = await renderDevice(dev, {
    seconds: 0.15,
    controls: { azimuth: 90, yaw: -90, reverbMix: 0 },
  });
  const rmsL_c = rms(centerRes.outputs[0], 2048);
  const rmsR_c = rms(centerRes.outputs[1], 2048);
  const ratio = rmsL_c / Math.max(1e-6, rmsR_c);
  assert.ok(
    ratio > 0.92 && ratio < 1.08,
    `expected yaw -90° to center L/R ratio near 1.0, got ${ratio.toFixed(4)}`,
  );

  // 4. Enabling FOA reverb adds rich enveloping 3D stereo energy
  const revRes = await renderDevice(dev, {
    seconds: 0.25,
    controls: { azimuth: 90, yaw: 0, reverbMix: 0.85 },
  });
  assert.ok(
    rms(revRes.outputs[1], 4096) > rmsR_left * 0.5,
    'expected 3D FOA reverb tail in both ears',
  );
});

test('foaMixer combines independent spatial sources and foaDecoder renders layouts in Wasm', async () => {
  const dev = createInstrument({ id: 'foa-mix-test', name: 'FOA Mix' });
  const oscA = dev.add('oscA', oscillator, { frequency: 440, waveform: 'sine', level: 0.4 });
  const oscB = dev.add('oscB', oscillator, { frequency: 660, waveform: 'sine', level: 0.4 });
  const encA = dev.add('encA', foaEncoder, { azimuth: 90, elevation: 0 });
  const encB = dev.add('encB', foaEncoder, { azimuth: -90, elevation: 0 });
  const mix = dev.add('mix', foaMixer, { gainA: 1.0, gainB: 0.0, master: 1.0 });
  const dec = dev.add('dec', foaDecoder, { layout: 'Cardioid', width: 1.0, maxRe: 0.75 });

  dev.connect(oscA, encA);
  dev.connect(oscB, encB);
  dev.connect(encA.outputs.foa, mix.inputs.a);
  dev.connect(encB.outputs.foa, mix.inputs.b);
  dev.connect(mix.outputs.foa, dec.inputs.foa);
  dev.connect(dec.outputs.audio, dev.outputs.audio);
  dev.expose('Mix', { gainA: mix.parameters.gainA, gainB: mix.parameters.gainB });

  const onlyA = await renderDevice(dev, { seconds: 0.12, controls: { gainA: 1.0, gainB: 0.0 } });
  assert.ok(
    rms(onlyA.outputs[0], 1024) > rms(onlyA.outputs[1], 1024) * 1.5,
    'Bus A (+90°) should decode left-dominant',
  );

  const onlyB = await renderDevice(dev, { seconds: 0.12, controls: { gainA: 0.0, gainB: 1.0 } });
  assert.ok(
    rms(onlyB.outputs[1], 1024) > rms(onlyB.outputs[0], 1024) * 1.5,
    'Bus B (-90°) should decode right-dominant',
  );
});

test('spatialPanner applies distance rolloff and acoustic occlusion accurately in Wasm', async () => {
  const fx = createEffect({ id: 'spatial-panner-test', name: 'Spatial Panner' });
  const pan = fx.add('pan', spatialPanner, {
    azimuth: 60,
    elevation: 15,
    distance: 1.0,
    occlusion: 0.0,
    binaural: 1.0,
  });
  fx.chain(fx.inputs.audio, pan, fx.outputs.audio);
  fx.expose('Space', {
    distance: pan.parameters.distance,
    occlusion: pan.parameters.occlusion,
  });

  const sr = 48000;
  const n = Math.floor(sr * 0.15);
  const hiTone = new Float32Array(n);
  for (let i = 0; i < n; i++) hiTone[i] = 0.5 * Math.sin((2 * Math.PI * 5000 * i) / sr);

  const nearClear = await renderDevice(fx, {
    seconds: 0.15,
    input: [hiTone, hiTone],
    controls: { distance: 1.0, occlusion: 0.0 },
  });
  const farClear = await renderDevice(fx, {
    seconds: 0.15,
    input: [hiTone, hiTone],
    controls: { distance: 8.0, occlusion: 0.0 },
  });
  const nearOccluded = await renderDevice(fx, {
    seconds: 0.15,
    input: [hiTone, hiTone],
    controls: { distance: 1.0, occlusion: 0.9 },
  });

  const eNear = rms(nearClear.outputs[0], 1024);
  const eFar = rms(farClear.outputs[0], 1024);
  const eOcc = rms(nearOccluded.outputs[0], 1024);
  assert.ok(eNear > eFar * 3.0, `distance attenuation failed: near=${eNear}, far=${eFar}`);
  assert.ok(eNear > eOcc * 4.0, `occlusion attenuation failed: clear=${eNear}, occluded=${eOcc}`);
});
