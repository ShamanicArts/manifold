import test from 'node:test';
import assert from 'node:assert/strict';

import { createEffect, neuralAmp } from '../../packages/manifold/index.js';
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

function sampleNamWaveNetJson(headScale) {
  const weights = [
    1.5, -1.2, 0.2, 0.5, 1.4, -0.1, 0.3, 0.6, -0.2, 0.4, 1.3, 0.15, -0.25, 0.8, 0.25, -0.2, 1.1,
    -0.9, 0.4, -0.2, 0.2, 0.4, 0.05, -0.05, 0.8, -0.7, 0.0, headScale,
  ];
  return JSON.stringify({
    version: '0.5.4',
    architecture: 'WaveNet',
    metadata: {
      name: 'WASM Test NAM WaveNet',
      gear_type: 'amp',
      input_level_dbu: 18.0,
      loudness: -12.0,
    },
    sample_rate: 48000.0,
    config: {
      layers: [
        {
          input_size: 1,
          condition_size: 1,
          head_size: 1,
          channels: 2,
          kernel_size: 3,
          dilations: [1],
          activation: 'Tanh',
          gated: false,
          head_bias: true,
        },
      ],
      head: null,
      head_scale: headScale,
    },
    weights,
  });
}

function rms(buf, start, end) {
  let sum = 0;
  const n = Math.max(1, end - start);
  for (let i = start; i < end && i < buf.length; i++) {
    sum += buf[i] * buf[i];
  }
  return Math.sqrt(sum / n);
}

test('manifold-neural.wasm accepts raw .nam JSON directly via OPAQUE_STATE resource upload', async () => {
  const sampleRate = 48_000;
  const seconds = 0.25;
  const totalFrames = Math.round(sampleRate * seconds);
  const input = new Float32Array(totalFrames);
  for (let i = 0; i < totalFrames; i++) {
    input[i] = 0.35 * Math.sin((2 * Math.PI * 220 * i) / sampleRate);
  }

  const baseDev = createEffect({ id: 'neural-nam-base', name: 'Neural Base' });
  const baseAmp = baseDev.add('amp', neuralAmp, { mix: 1.0, calibrate: 0.0 });
  baseDev.connect(baseDev.inputs.audio, baseAmp.inputs.audio);
  baseDev.connect(baseAmp.outputs.out, baseDev.outputs.audio);
  const baseRes = await renderDevice(baseDev, { sampleRate, seconds, input: [input, input] });

  const namBytes = new TextEncoder().encode(sampleNamWaveNetJson(0.65));
  const { meta, data } = encodeOpaqueState(namBytes);
  const namDev = createEffect({ id: 'neural-nam-json', name: 'Neural NAM JSON' });
  const namAmp = namDev.add('amp', neuralAmp, { mix: 1.0, calibrate: 0.0 });
  namAmp.resource({ slot: 0, kind: NODE_RESOURCE.OPAQUE_STATE, meta, data });
  namDev.connect(namDev.inputs.audio, namAmp.inputs.audio);
  namDev.connect(namAmp.outputs.out, namDev.outputs.audio);
  const namRes = await renderDevice(namDev, { sampleRate, seconds, input: [input, input] });

  const start = 4096;
  const end = totalFrames - 512;
  const namRms = rms(namRes.outputs[0], start, end);
  assert.ok(namRms > 0.01, `expected audible output from uploaded .nam WaveNet, got rms=${namRms}`);

  let maxDiff = 0;
  for (let i = start; i < end; i++) {
    assert.ok(Number.isFinite(namRes.outputs[0][i]), `non-finite output at sample ${i}`);
    const d = Math.abs(namRes.outputs[0][i] - baseRes.outputs[0][i]);
    if (d > maxDiff) maxDiff = d;
  }
  assert.ok(
    maxDiff > 0.01,
    `expected uploaded .nam WaveNet to differ from default WarmTubeGru starter, maxDiff=${maxDiff}`,
  );
});
