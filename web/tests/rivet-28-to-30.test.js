import test from 'node:test';
import assert from 'node:assert/strict';
import {
  createEffect,
  describePrimitive,
  noise,
} from '../../packages/manifold/index.js';
import { PORT_CATALOG } from 'manifold/catalog';
import { renderDevice } from '../../packages/manifold/headless.js';
import { inspectDeviceSource } from '../../packages/manifold/source-lint.js';

test('RIVET-28 & RIVET-29: ringModulator docs, parameter metadata, and lint hints for enabled mute & spread degrees', () => {
  const rm = describePrimitive('ring-modulator');
  assert.match(rm.description, /wetMix = 0.*dry bypass/i);
  assert.match(rm.description, /0\.\.180 deg/i);

  const spread = rm.parameters.find((p) => p.name === 'spread');
  assert.equal(spread?.unit, 'deg');
  assert.match(spread?.description ?? '', /0\.\.180 deg/i);

  const enabled = rm.parameters.find((p) => p.name === 'enabled');
  assert.match(enabled?.description ?? '', /mutes output to 0\.0/i);
  assert.match(enabled?.description ?? '', /wetMix = 0/i);

  const catSpread = PORT_CATALOG['ring-modulator'].parameters.find((p) => p.id === 3);
  assert.equal(catSpread?.unit, 'deg');

  const src = `
    import { createEffect, ringModulator } from '@shamanicarts/manifold';
    const dev = createEffect({ id: 'rm-lint', name: 'RM Lint' });
    const rm = dev.add('rm', ringModulator, { spread: 0.5, enabled: 'Off' });
    dev.connect(dev.inputs.audio, rm.inputs.carrier);
    dev.connect(rm, dev.outputs.audio);
    export default dev;
  `;
  const report = inspectDeviceSource(src);
  assert.ok(
    report.issues.some((i) => i.code === 'ring-modulator-enabled-mutes'),
    `expected ring-modulator-enabled-mutes warning, got ${JSON.stringify(report.issues)}`,
  );
  assert.ok(
    report.issues.some((i) => i.code === 'ring-modulator-spread-degrees'),
    `expected ring-modulator-spread-degrees warning, got ${JSON.stringify(report.issues)}`,
  );

  // Valid degrees (> 1) and enabled: 'On' should emit neither warning.
  const okSrc = `
    import { createEffect, ringModulator } from '@shamanicarts/manifold';
    const dev = createEffect({ id: 'rm-ok', name: 'RM OK' });
    const rm = dev.add('rm', ringModulator, { spread: 90, enabled: 'On', wetMix: 0 });
    dev.connect(dev.inputs.audio, rm.inputs.carrier);
    dev.connect(rm, dev.outputs.audio);
    export default dev;
  `;
  const okReport = inspectDeviceSource(okSrc);
  assert.equal(
    okReport.issues.filter((i) => i.code.startsWith('ring-modulator-')).length,
    0,
    `expected no ring-modulator warnings for valid config, got ${JSON.stringify(okReport.issues)}`,
  );
});

test('RIVET-30: noise stereoSpread=0 renders bit-exact mono from sample 0 while default=1 preserves stereo', async () => {
  const makeNoise = (stereoSpread) => {
    const dev = createEffect({ id: 'noise-spread', name: 'Noise Spread' });
    const n = dev.add('n', noise, {
      level: 0.6,
      color: 0.2,
      ...(stereoSpread === undefined ? {} : { stereoSpread }),
    });
    dev.connect(n, dev.outputs.audio);
    return dev;
  };

  const mono = await renderDevice(makeNoise(0), { sampleRate: 48000, seconds: 0.05 });
  assert.ok(mono.stats.peak > 0.1, 'mono noise should emit audio');
  const [mL, mR] = mono.outputs;
  let maxMonoSide = 0;
  for (let i = 0; i < mL.length; i++) {
    maxMonoSide = Math.max(maxMonoSide, Math.abs(mL[i] - mR[i]));
  }
  assert.equal(
    maxMonoSide,
    0,
    `noise stereoSpread=0 must be bit-exact mono L==R from sample 0, got max diff ${maxMonoSide}`,
  );

  const stereo = await renderDevice(makeNoise(undefined), { sampleRate: 48000, seconds: 0.05 });
  const [sL, sR] = stereo.outputs;
  let maxStereoSide = 0;
  for (let i = 0; i < sL.length; i++) {
    maxStereoSide = Math.max(maxStereoSide, Math.abs(sL[i] - sR[i]));
  }
  assert.ok(
    maxStereoSide > 0.05,
    `default noise stereoSpread=1 must retain independent stereo channels, got ${maxStereoSide}`,
  );
});

test('reverb.dry exposes inline unity parameter description in describePrimitive and PORT_CATALOG', () => {
  const dryParam = describePrimitive('reverb').parameters.find((p) => p.name === 'dry');
  assert.match(dryParam?.description ?? '', /0\.50 = 0 dB unity/i);
  assert.match(dryParam?.description ?? '', /2\.0 \* dry/i);

  const catDry = PORT_CATALOG.reverb.parameters.find((p) => p.id === 3);
  assert.match(catDry?.description ?? '', /0\.50 = 0 dB unity/i);
});
