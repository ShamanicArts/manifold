import test from 'node:test';
import assert from 'node:assert/strict';

import { createInstrument, neuralSampler } from '../../packages/manifold/index.js';
import { NODE_RESOURCE } from '../../packages/manifold/wasm-bridge.js';
import { renderDevice } from '../../packages/manifold/headless.js';

function encodeOpaqueState(bytes) {
  const len = bytes.length >>> 0;
  const meta = new Float32Array([len & 0xffff, (len >>> 16) & 0xffff]);
  const data = new Float32Array(Math.ceil(len / 2));
  for (let i = 0; i < data.length; i++) {
    const b0 = bytes[i * 2] ?? 0;
    const b1 = bytes[i * 2 + 1] ?? 0;
    data[i] = b0 | (b1 << 8);
  }
  return { meta, data };
}

function buildPcm16StereoWavWithDfrm(sampleRate, frames, freqHz, recipeJson) {
  const dataBytes = frames * 2 * 2;
  const dfrmBytes = new TextEncoder().encode(recipeJson);
  const dfrmPad = dfrmBytes.length & 1;
  const riffSize = 4 + (8 + 16) + (8 + dataBytes) + (8 + dfrmBytes.length + dfrmPad);
  const buf = new ArrayBuffer(8 + riffSize);
  const view = new DataView(buf);
  const out = new Uint8Array(buf);
  const writeTag = (off, tag) => {
    for (let i = 0; i < 4; i++) out[off + i] = tag.charCodeAt(i);
  };
  let pos = 0;
  writeTag(pos, 'RIFF');
  view.setUint32(pos + 4, riffSize, true);
  writeTag(pos + 8, 'WAVE');
  pos += 12;

  writeTag(pos, 'fmt ');
  view.setUint32(pos + 4, 16, true);
  view.setUint16(pos + 8, 1, true); // PCM
  view.setUint16(pos + 10, 2, true); // stereo
  view.setUint32(pos + 12, sampleRate, true);
  view.setUint32(pos + 16, sampleRate * 4, true);
  view.setUint16(pos + 20, 4, true);
  view.setUint16(pos + 22, 16, true);
  pos += 24;

  writeTag(pos, 'data');
  view.setUint32(pos + 4, dataBytes, true);
  pos += 8;
  for (let i = 0; i < frames; i++) {
    const env = Math.exp((-6 * i) / frames);
    const s = 0.8 * env * Math.sin((2 * Math.PI * freqHz * i) / sampleRate);
    const q = Math.max(-32767, Math.min(32767, Math.round(s * 32767)));
    view.setInt16(pos, q, true);
    view.setInt16(pos + 2, q, true);
    pos += 4;
  }

  writeTag(pos, 'DFRM');
  view.setUint32(pos + 4, dfrmBytes.length, true);
  out.set(dfrmBytes, pos + 8);
  return out;
}

test('neuralSampler loads raw DFRM WAV on slot 2 in manifold-neural.wasm and triggers audibly on MIDI NoteOn', async () => {
  const sampleRate = 48_000;
  const wav = buildPcm16StereoWavWithDfrm(
    sampleRate,
    4096,
    180,
    JSON.stringify({ instrument: 'kick', prompt: 'tight punchy 909 kick', seed: 1090 }),
  );
  const { meta, data } = encodeOpaqueState(wav);

  const dev = createInstrument({
    id: 'neural-sampler-wasm-test',
    name: 'Neural Sampler WASM Test',
  });
  const sampler = dev.add('sampler', neuralSampler, {
    gain: 1.0,
    tuneSemitones: 0.0,
    toneBassDb: 2.0,
    toneAirDb: 0.0,
    width: 1.0,
  });
  sampler.resource({ slot: 2, kind: NODE_RESOURCE.OPAQUE_STATE, meta, data });
  dev.connect(dev.inputs.midi, sampler.inputs.midi);
  dev.connect(sampler.outputs.out, dev.outputs.audio);

  const res = await renderDevice(dev, {
    sampleRate,
    seconds: 0.25,
    notes: [{ note: 36, velocity: 112, start: 0.02, duration: 0.1 }],
    velocityMode: 'midi',
  });

  let peak = 0;
  for (let i = 0; i < res.outputs[0].length; i++) {
    assert.ok(Number.isFinite(res.outputs[0][i]));
    peak = Math.max(peak, Math.abs(res.outputs[0][i]), Math.abs(res.outputs[1][i]));
  }
  assert.ok(peak > 0.2, `expected audible drum hit from neuralSampler, got peak=${peak}`);
});
