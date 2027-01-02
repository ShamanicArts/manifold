import test from 'node:test';
import assert from 'node:assert/strict';

import {
  createEffect,
  createInstrument,
  ddspVoice,
  neuralAmp,
  neuralMlp,
  sineBank,
} from '../../packages/manifold/index.js';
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
    1.5,
    -1.2,
    0.2,
    0.5,
    1.4,
    -0.1,
    0.3,
    0.6,
    -0.2,
    0.4,
    1.3,
    0.15,
    -0.25,
    0.8,
    0.25,
    -0.2,
    1.1,
    -0.9,
    0.4,
    -0.2,
    0.2,
    0.4,
    0.05,
    -0.05,
    0.8,
    -0.7,
    0.0,
    headScale,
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

test('manifold-neural.wasm exposes all 8 built-in neuralAmp starters with distinct audio', async () => {
  const sampleRate = 48_000;
  const seconds = 0.12;
  const totalFrames = Math.round(sampleRate * seconds);
  const input = new Float32Array(totalFrames);
  for (let i = 0; i < totalFrames; i++) {
    input[i] =
      0.35 * Math.sin((2 * Math.PI * 196 * i) / sampleRate) +
      0.15 * Math.sin((2 * Math.PI * 392 * i) / sampleRate);
  }

  const renders = [];
  for (let slot = 0; slot < 8; slot++) {
    const dev = createEffect({ id: `neural-amp-starter-${slot}`, name: `Amp ${slot}` });
    const amp = dev.add('amp', neuralAmp, { mix: 1.0, inputDb: 6.0, calibrate: 0.0 });
    dev.connect(dev.inputs.audio, amp.inputs.audio);
    dev.connect(amp.outputs.out, dev.outputs.audio);
    const res = await renderDevice(dev, {
      sampleRate,
      seconds,
      input: [input, input],
      commands: [{ time: 0, node: 'amp', opcode: 2, args: [slot] }],
    });
    const out = res.outputs[0];
    const level = rms(out, 1024, totalFrames - 256);
    assert.ok(
      Number.isFinite(level) && level > 0.01,
      `amp starter ${slot} silent or non-finite: rms=${level}`,
    );
    renders.push(out);
  }

  for (let a = 0; a < renders.length; a++) {
    for (let b = a + 1; b < renders.length; b++) {
      let maxDiff = 0;
      for (let i = 1024; i < totalFrames - 256; i++) {
        const d = Math.abs(renders[a][i] - renders[b][i]);
        if (d > maxDiff) maxDiff = d;
      }
      assert.ok(
        maxDiff > 0.005,
        `amp starters ${a} and ${b} produced identical output (maxDiff=${maxDiff})`,
      );
    }
  }
});

test('manifold-neural.wasm exposes all 6 built-in neuralMlp presets with distinct audio', async () => {
  const sampleRate = 48_000;
  const seconds = 0.08;
  const totalFrames = Math.round(sampleRate * seconds);
  const input = new Float32Array(totalFrames);
  for (let i = 0; i < totalFrames; i++) {
    input[i] = 0.6 * Math.sin((2 * Math.PI * 220 * i) / sampleRate);
  }

  const renders = [];
  for (let preset = 0; preset < 6; preset++) {
    const dev = createEffect({ id: `neural-mlp-preset-${preset}`, name: `MLP ${preset}` });
    const mlp = dev.add('mlp', neuralMlp, { mode: 'AudioShaper', preset, drive: 2.0, mix: 1.0 });
    dev.connect(dev.inputs.audio, mlp.inputs.audio);
    dev.connect(mlp.outputs.out, dev.outputs.audio);
    const res = await renderDevice(dev, { sampleRate, seconds, input: [input, input] });
    const out = res.outputs[0];
    const level = rms(out, 512, totalFrames - 128);
    assert.ok(
      Number.isFinite(level) && level > 0.01,
      `mlp preset ${preset} silent or non-finite: rms=${level}`,
    );
    renders.push(out);
  }

  for (let a = 0; a < renders.length; a++) {
    for (let b = a + 1; b < renders.length; b++) {
      let maxDiff = 0;
      for (let i = 512; i < totalFrames - 128; i++) {
        const d = Math.abs(renders[a][i] - renders[b][i]);
        if (d > maxDiff) maxDiff = d;
      }
      assert.ok(
        maxDiff > 0.005,
        `mlp presets ${a} and ${b} produced identical output (maxDiff=${maxDiff})`,
      );
    }
  }
});

test('manifold-neural.wasm exposes all 8 built-in ddspVoice presets with distinct timbres', async () => {
  const sampleRate = 48_000;
  const seconds = 0.14;
  const totalFrames = Math.round(sampleRate * seconds);

  const renders = [];
  for (let preset = 0; preset < 8; preset++) {
    const dev = createInstrument({ id: `ddsp-preset-${preset}`, name: `DDSP ${preset}` });
    const ddsp = dev.add('ddsp', ddspVoice, {
      preset,
      harmonicGain: 1.0,
      noiseGain: 0.35,
      timbreBias: 0.1,
    });
    const bank = dev.add('bank', sineBank, { amplitude: 0.4 });
    dev.connect(dev.inputs.midi, ddsp.inputs.midi);
    dev.connect(ddsp.outputs.partials, bank.inputs.partials);
    dev.connect(ddsp.outputs.f0Out, bank.inputs.frequency);
    dev.connect(bank.outputs.out, dev.outputs.audio);
    const res = await renderDevice(dev, {
      sampleRate,
      seconds,
      notes: [{ time: 0.005, note: 60, velocity: 110, duration: 0.11 }],
    });
    const out = res.outputs[0];
    const level = rms(out, 1024, totalFrames - 512);
    assert.ok(
      Number.isFinite(level) && level > 0.005,
      `ddsp preset ${preset} silent or non-finite: rms=${level}`,
    );
    renders.push(out);
  }

  for (let a = 0; a < renders.length; a++) {
    for (let b = a + 1; b < renders.length; b++) {
      let maxDiff = 0;
      for (let i = 1024; i < totalFrames - 512; i++) {
        const d = Math.abs(renders[a][i] - renders[b][i]);
        if (d > maxDiff) maxDiff = d;
      }
      assert.ok(
        maxDiff > 0.005,
        `ddsp presets ${a} and ${b} produced identical output (maxDiff=${maxDiff})`,
      );
    }
  }
});
