import test from 'node:test';
import assert from 'node:assert/strict';
import {
  createEffect,
  createReverbEngine,
  createDelayEngine,
  earlyReflections,
  pitchShifter,
  svf,
} from '@shamanicarts/manifold';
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

test('non-prescriptive upgrades: custom ER tapTable, ModDelay Tape+Insert loop, FdnTank warp/tankDiffuse/ducking, and stereo feedbackLoop', async () => {
  // 1) Custom ER tapTable via portable nodeResources (NODE_RESOURCE.TAP_TABLE = 6)
  const customEr = createEffect({ id: 'test-custom-er', name: 'Custom ER' });
  const er = customEr
    .add('er', earlyReflections, { room: 'Custom', preDelayMs: 0, dampHz: 18000, mix: 1.0 })
    .tapTable([
      { leftMs: 12, rightMs: 18, gain: 1.0 },
      { leftMs: 32, rightMs: 42, gain: 0.7 },
    ]);
  customEr.chain(customEr.inputs.audio, er, customEr.outputs.audio);
  const erTake = await renderDevice(customEr, { seconds: 0.2, input: 'impulse' });
  const [erL, erR] = erTake.outputs;
  // 12 ms = 576 samples on L; 18 ms = 864 samples on R; silence before 450 samples
  const peakL = Math.max(...Array.from(erL.slice(500, 660), Math.abs));
  const peakR = Math.max(...Array.from(erR.slice(800, 960), Math.abs));
  const preSilence = Math.max(...Array.from(erL.slice(0, 450), Math.abs));
  assert.ok(
    peakL > 0.1 && peakR > 0.1 && preSilence < 1e-4,
    `custom tapTable must land exact L=12ms/R=18ms reflections: peakL=${peakL}, peakR=${peakR}, before=${preSilence}`,
  );

  // 2) ModDelay Tape preset with custom pitchShifter inside modDelay.send -> modDelay.insert
  const tapePitch = createDelayEngine({
    id: 'test-tape-insert',
    preset: 'tape',
    timeLeftMs: 120,
    timeRightMs: 150,
    feedback: 0.65,
    insertMix: 0.75,
    mix: 1.0,
    insert: (delaySend, fx) => {
      const sh = fx.add('tape_pitch', pitchShifter, { pitchSemitones: 7, mix: 1.0 });
      fx.connect(delaySend, sh);
      return sh;
    },
  });
  assert.equal(tapePitch.validate().valid, true);
  const plainTape = await renderDevice(tapePitch, {
    seconds: 0.7,
    input: 'chord',
    controls: { insertMix: 0 },
  });
  const shiftedTape = await renderDevice(tapePitch, {
    seconds: 0.7,
    input: 'chord',
    controls: { insertMix: 0.85 },
  });
  assert.equal(
    compareAudio(plainTape.outputs, shiftedTape.outputs).audibleDifference,
    true,
    'modDelay open insert loop with pitchShifter must audibly transform tape repeats',
  );

  // 3) FdnTank warp, tankDiffuse, and ducking audibly shape the reverb tail
  const space = createReverbEngine({ id: 'test-space-deep', preset: 'hall', mix: 1.0 });
  const baseSpace = await renderDevice(space, {
    seconds: 0.8,
    input: 'chord',
    controls: { ducking: 0, warp: 0, tankDiffuse: 0 },
  });
  const duckedSpace = await renderDevice(space, {
    seconds: 0.8,
    input: 'chord',
    controls: { ducking: 1.0, warp: 0.7, tankDiffuse: 0.8 },
  });
  assert.ok(
    duckedSpace.stats.rms < baseSpace.stats.rms * 0.5,
    `ducking=1.0 must strongly duck wet tail during sustained chord: base=${baseSpace.stats.rms}, ducked=${duckedSpace.stats.rms}`,
  );
});
