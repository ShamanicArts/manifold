import test from 'node:test';
import assert from 'node:assert/strict';
import {
  adEnvelope,
  adsr,
  controlValue,
  createEffect,
  createInstrument,
  describePrimitive,
  membraneDrum,
  modulatedGain,
  sineOscillator,
} from '../../packages/manifold/index.js';
import { lowerDevice } from '../../packages/manifold/device-lowering.js';
import { PORT_CATALOG } from 'manifold/catalog';
import { renderDevice } from '../../packages/manifold/headless.js';
import { inspectDeviceSource } from '../../packages/manifold/source-lint.js';

test('RIVET-23: dev.poly() forwards options.glideMs to voiceAllocator and exposes voices.controls.glideMs', async () => {
  const dev = createInstrument({ id: 'poly-glide', name: 'Poly Glide' });
  const voices = dev.poly(
    2,
    (v) => {
      const osc = v.add('osc', sineOscillator);
      const env = v.add('env', adsr, { attack: 0.005, decay: 0.1, sustain: 0.8, release: 0.05 });
      const vca = v.add('vca', modulatedGain, { base: 0, depth: 1 });
      v.connect(v.inputs.pitch, osc.inputs.frequency);
      v.connect(v.inputs.gate, env.inputs.gate);
      v.connect(osc, vca.inputs.audio);
      v.connect(env.outputs.level, vca.inputs.cv);
      v.connect(vca, v.outputs.audio);
      v.level(env.outputs.level);
    },
    { voiceMode: 'Legato', glideMs: 65 },
  );
  dev.connect(dev.inputs.midi, voices.inputs.midi);
  dev.connect(voices, dev.outputs.audio);
  dev.expose({ glideMs: [voices.controls.glideMs, { label: 'Glide' }] });

  const lowered = lowerDevice(dev);
  const allocNode = lowered.project.signal.nodes.find((n) => n.type === 'voice-allocator');
  assert.ok(allocNode, 'expected lowered voice-allocator node');
  const glideParam = lowered.project.signal.initialParameters.find(
    (p) => p.nodeId === allocNode.id && p.id === 4,
  );
  assert.equal(glideParam?.value, 65, 'allocator glideMs should match options.glideMs');
  const exposedGlide = lowered.project.endpoints.find((e) => e.path === '/glideMs');
  assert.equal(exposedGlide?.default, 65, 'exposed glideMs endpoint should inherit default 65');

  const rendered = await renderDevice(dev, {
    sampleRate: 48000,
    seconds: 0.25,
    notes: [
      { note: 48, velocity: 100, start: 0.01, duration: 0.15 },
      { note: 60, velocity: 100, start: 0.08, duration: 0.12 },
    ],
  });
  assert.ok(rendered.stats.peak > 0.05, 'poly glide device should render audio');
});

test('RIVET-24: membraneDrum stereoSpread=0 renders bit-exact mono while default keeps stereo spread', async () => {
  const makeDrum = (stereoSpread) => {
    const dev = createInstrument({ id: 'md-test', name: 'Membrane Spread' });
    const drum = dev.add('drum', membraneDrum, {
      pitchHz: 110,
      decayS: 0.25,
      snareBuzz: 0,
      ...(stereoSpread === undefined ? {} : { stereoSpread }),
    });
    dev.connect(dev.inputs.midi, drum.inputs.midi);
    dev.connect(drum, dev.outputs.audio);
    return dev;
  };

  const mono = await renderDevice(makeDrum(0), {
    sampleRate: 48000,
    seconds: 0.12,
    notes: [{ note: 48, velocity: 110, start: 0.005, duration: 0.05 }],
  });
  assert.ok(mono.stats.peak > 0.1, 'mono membraneDrum should sound');
  const [monoL, monoR] = mono.outputs;
  let maxMonoSide = 0;
  for (let i = 0; i < monoL.length; i++) {
    maxMonoSide = Math.max(maxMonoSide, Math.abs(monoL[i] - monoR[i]));
  }
  assert.equal(maxMonoSide, 0, `expected exact mono L==R for stereoSpread=0, got ${maxMonoSide}`);

  const wide = await renderDevice(makeDrum(undefined), {
    sampleRate: 48000,
    seconds: 0.12,
    notes: [{ note: 48, velocity: 110, start: 0.005, duration: 0.05 }],
  });
  const [wideL, wideR] = wide.outputs;
  let maxWideSide = 0;
  for (let i = 0; i < wideL.length; i++) {
    maxWideSide = Math.max(maxWideSide, Math.abs(wideL[i] - wideR[i]));
  }
  assert.ok(
    maxWideSide > 1e-3,
    `expected default stereoSpread=0.24 to keep stereo overtone spread, got ${maxWideSide}`,
  );
});

test('RIVET-25: adsr and adEnvelope accept 0.1 ms (0.0001 s) attack in live WASM', async () => {
  const adsrSpec = describePrimitive('adsr');
  const adSpec = describePrimitive('ad-envelope');
  assert.equal(adsrSpec.parameters.find((p) => p.name === 'attack')?.min, 0.0001);
  assert.equal(adSpec.parameters.find((p) => p.name === 'attack')?.min, 0.0001);

  const dcIn = new Float32Array(960).fill(1.0);

  // Measure ADSR directly via createEffect on constant DC=1.0 audio input.
  const fxAdsr = createEffect({ id: 'fx-fast-adsr', name: 'FX Fast ADSR' });
  const fxEnv = fxAdsr.add('env', adsr, {
    attack: 0.0001,
    decay: 0.05,
    sustain: 1.0,
    release: 0.02,
    gate: 'Off',
  });
  fxAdsr.connect(fxAdsr.inputs.audio, fxEnv.inputs.audio);
  fxAdsr.connect(fxEnv, fxAdsr.outputs.audio);
  fxAdsr.expose({ gate: fxEnv.parameters.gate });

  const rendered = await renderDevice(fxAdsr, {
    sampleRate: 48000,
    seconds: 0.02,
    input: [dcIn, dcIn],
    automation: [{ time: 0, control: 'gate', value: 1 }],
  });
  // At 0.1 ms attack (~4.8 samples at 48 kHz), level must reach > 0.9 well before 0.5 ms (24 samples).
  const [adsrL] = rendered.outputs;
  let firstHigh = -1;
  for (let i = 0; i < 48; i++) {
    if (Math.abs(adsrL[i]) >= 0.9) {
      firstHigh = i;
      break;
    }
  }
  assert.ok(
    firstHigh >= 0 && firstHigh <= 12,
    `expected 0.1 ms ADSR attack to cross 0.9 within 12 samples (0.25 ms), got sample ${firstHigh}`,
  );

  // Also verify adEnvelope accepts 0.0001 s attack without clamping to 0.001 s.
  const fxAd = createEffect({ id: 'fx-fast-ad', name: 'FX Fast AD' });
  const trig = fxAd.add('trig', controlValue, { value: 1 });
  const adEnv = fxAd.add('env', adEnvelope, { attack: 0.0001, decay: 0.05, curve: 1.0 });
  fxAd.connect(fxAd.inputs.audio, adEnv.inputs.audio);
  fxAd.connect(trig.outputs.out, adEnv.inputs.trigger);
  fxAd.connect(adEnv, fxAd.outputs.audio);

  const adRendered = await renderDevice(fxAd, {
    sampleRate: 48000,
    seconds: 0.02,
    input: [dcIn, dcIn],
  });
  const [adL] = adRendered.outputs;
  let adPeakIdx = -1;
  for (let i = 0; i < 48; i++) {
    if (Math.abs(adL[i]) >= 0.9) {
      adPeakIdx = i;
      break;
    }
  }
  assert.ok(
    adPeakIdx >= 0 && adPeakIdx <= 12,
    `expected 0.1 ms adEnvelope attack to cross 0.9 within 12 samples, got sample ${adPeakIdx}`,
  );
});

test('RIVET-26 & RIVET-27: reverb dry unity docs and PORT_CATALOG choices parity with linter', () => {
  const revDesc = describePrimitive('reverb');
  assert.match(revDesc.description, /0\.50.*0 dB unity|2\.0 \* dry/);

  const revFreeze = PORT_CATALOG.reverb.parameters.find((p) => p.id === 5);
  assert.deepEqual(revFreeze?.choices, ['Off', 'On']);
  assert.equal(revFreeze?.name, 'freeze');

  const shimFreeze = PORT_CATALOG.shimmer.parameters.find((p) => p.id === 6);
  assert.deepEqual(shimFreeze?.choices, ['Off', 'On']);
  assert.equal(shimFreeze?.name, 'freeze');

  const badSrc = `
    import { createEffect, reverb } from '@shamanicarts/manifold';
    const dev = createEffect('t');
    const rv = dev.add('rv', reverb, { freeze: 0 });
    dev.connect(dev.inputs.audio, rv);
    dev.connect(rv, dev.outputs.audio);
    export default dev;
  `;
  const report = inspectDeviceSource(badSrc);
  const findings = report.issues ?? [];
  assert.ok(
    findings.some(
      (f) => f.code === 'magic-choice-number' && String(f.suggestion).includes("'Off'"),
    ),
    `strict linter and PORT_CATALOG must agree on reverb.freeze choices Off/On, got: ${JSON.stringify(findings)}`,
  );
});
