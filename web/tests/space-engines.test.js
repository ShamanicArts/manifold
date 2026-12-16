import test from 'node:test';
import assert from 'node:assert/strict';
import { createEffect, createReverbEngine, createDelayEngine, svf } from '@shamanicarts/manifold';
import { compareAudio, renderDevice } from '@shamanicarts/manifold/headless';

test('createReverbEngine lowers cleanly across presets and renders real FDN + Shimmer insert audio', async () => {
  const hall = createReverbEngine({ preset: 'hall' });
  const checkHall = hall.validate();
  assert.equal(checkHall.valid, true, checkHall.error);
  assert.equal(checkHall.warnings.length, 0, JSON.stringify(checkHall.warnings));

  const hallTake = await renderDevice(hall, { seconds: 1.0, input: 'impulse' });
  const plateTake = await renderDevice(hall, {
    seconds: 1.0,
    input: 'impulse',
    preset: 'EMT Plate',
  });
  assert.ok(hallTake.stats.rms > 1e-4, `hall should emit audible tail: ${hallTake.stats.rms}`);
  assert.ok(plateTake.stats.rms > 1e-4, `plate should emit audible tail: ${plateTake.stats.rms}`);
  assert.equal(
    compareAudio(hallTake.outputs, plateTake.outputs).audibleDifference,
    true,
    'Hall and EMT Plate presets must render acoustically distinct tails',
  );

  // Shimmer preset injects pitchShifter(+12) inside FdnTank's open feedback loop.
  const shimmer = createReverbEngine({ preset: 'shimmer' });
  const checkShim = shimmer.validate();
  assert.equal(checkShim.valid, true, checkShim.error);
  assert.equal(checkShim.warnings.length, 0, JSON.stringify(checkShim.warnings));

  const dryTank = await renderDevice(shimmer, {
    seconds: 0.9,
    input: 'chord',
    controls: { insertMix: 0, mix: 1 },
  });
  const shimTank = await renderDevice(shimmer, {
    seconds: 0.9,
    input: 'chord',
    controls: { insertMix: 0.5, mix: 1 },
  });
  assert.ok(shimTank.stats.peak < 4.5, `shimmer tail must stay bounded: ${shimTank.stats.peak}`);
  assert.equal(
    compareAudio(dryTank.outputs, shimTank.outputs).audibleDifference,
    true,
    'FDN tank insertMix > 0 with pitchShifter must audibly transform the reverb tail',
  );
});

test('createDelayEngine (Tape, Dub feedbackLoop, Diffused) and device.feedbackLoop render clean repeats', async () => {
  const tape = createDelayEngine({ preset: 'tape' });
  assert.equal(tape.validate().valid, true);
  const tapeTake = await renderDevice(tape, { seconds: 1.0, input: 'impulse' });
  assert.ok(tapeTake.stats.rms > 1e-4, `tape delay should emit repeats: ${tapeTake.stats.rms}`);

  const dub = createDelayEngine({ preset: 'dub' });
  const dubCheck = dub.validate();
  assert.equal(dubCheck.valid, true, dubCheck.error);
  assert.equal(dubCheck.warnings.length, 0, JSON.stringify(dubCheck.warnings));
  const dubTake = await renderDevice(dub, { seconds: 1.2, input: 'chord' });
  assert.ok(dubTake.stats.rms > 1e-3 && dubTake.stats.peak < 4.0);

  // Direct device.feedbackLoop: feedback=0 still emits 1st filtered slapback echo,
  // and feedback=0.65 sustains multiple decaying repeats.
  const customLoop = createEffect({ id: 'test-custom-loop', name: 'Custom Loop' });
  const loop = customLoop.feedbackLoop(
    customLoop.inputs.audio,
    { delayMs: 120, feedback: 0.0, drive: 0.15, mix: 1.0 },
    (loopIn) => {
      const lp = customLoop.add('lp', svf, { mode: 'lowpass', cutoff: 2500 });
      customLoop.connect(loopIn, lp);
      return lp;
    },
  );
  customLoop.connect(loop.output, customLoop.outputs.audio);
  customLoop.control('feedback', loop.parameters.feedback);
  const slap = await renderDevice(customLoop, {
    seconds: 0.6,
    input: 'impulse',
    controls: { feedback: 0.0 },
  });
  const multi = await renderDevice(customLoop, {
    seconds: 0.6,
    input: 'impulse',
    controls: { feedback: 0.65 },
  });
  assert.ok(slap.stats.rms > 1e-4, 'feedback=0 must still emit the first delayed echo');
  assert.ok(
    multi.stats.rms > slap.stats.rms * 1.15,
    `feedback=0.65 (${multi.stats.rms}) must carry more echo energy than slapback (${slap.stats.rms})`,
  );
});

test('nested Devices with independent feedback buses get distinct scoped busIds during lowering', () => {
  const dub = createDelayEngine({ id: 'nested-dub', preset: 'dub' });
  const shim = createReverbEngine({ id: 'nested-shimmer', preset: 'shimmer' });
  const chain = createEffect({ id: 'test-nested-space', name: 'Nested Space' });
  const d = chain.add('dub', dub);
  const r = chain.add('shimmer', shim);
  chain.chain(chain.inputs.audio, d, r, chain.outputs.audio);
  const check = chain.validate();
  assert.equal(check.valid, true, check.error);
  const project = JSON.parse(chain.toProjectJson());
  const busIds = new Set(
    project.signal.nodes.filter((n) => n.type === 'feedback-send').map((n) => Math.round(n.a ?? 0)),
  );
  assert.equal(
    busIds.size,
    2,
    `expected 2 isolated feedback bus IDs for nested dub + shimmer, got ${[...busIds]}`,
  );
});
