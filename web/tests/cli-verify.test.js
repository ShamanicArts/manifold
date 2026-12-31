import test from 'node:test';
import assert from 'node:assert/strict';
import { execFile } from 'node:child_process';
import { promisify } from 'node:util';
import { fileURLToPath } from 'node:url';
import {
  createEffect,
  createInstrument,
  adsr,
  gain,
  linearBlend,
  modDelay,
  oscillator,
  svf,
} from '../../packages/manifold/index.js';
import {
  formatReplayToken,
  parseReplayToken,
  verifyDevice,
} from '../../packages/manifold/cli/verify.js';

const execFileAsync = promisify(execFile);
const CLI_PATH = fileURLToPath(new URL('../../packages/manifold/cli.js', import.meta.url));
const EXAMPLE_EFFECT = fileURLToPath(
  new URL('../../packages/manifold/examples/filter-instrument.js', import.meta.url),
);

test('parseReplayToken / formatReplayToken round-trips cleanly and rejects garbage', () => {
  const token = formatReplayToken(4242, 7);
  assert.equal(token, 'v1:4242:7');
  assert.deepEqual(parseReplayToken(token), { seed: 4242, trial: 7 });
  assert.equal(parseReplayToken('bad-token'), null);
});

test('verifyDevice passes cleanly on a healthy polyphonic instrument with presets', async () => {
  const synth = createInstrument({ id: 'clean-synth', name: 'Clean Synth' });
  const voices = synth.poly(4, (v) => {
    const osc = v.add('osc', oscillator, { waveform: 'saw', level: 0.45 });
    const env = v.add('env', adsr, { attack: 0.01, decay: 0.15, sustain: 0.5, release: 0.1 });
    v.connect(v.inputs.pitch, osc.inputs.frequency);
    v.connect(v.inputs.gate, env.inputs.gate);
    v.chain(osc, env, v.outputs.audio);
    v.level(env.outputs.level);
  });
  const filt = synth.add('filt', svf, { cutoff: 1800, resonance: 0.4 });
  const master = synth.add('master', gain, { level: 0.6 });
  synth.control('cutoff', filt.parameters.cutoff, {
    min: 150,
    max: 8000,
    default: 1800,
    unit: 'Hz',
  });
  synth.control('level', master.parameters.level, { min: 0.1, max: 0.9, default: 0.6 });
  synth.chain(synth.inputs.midi, voices, filt, master, synth.outputs.audio);
  synth.preset('Warm', { cutoff: 900, level: 0.55 });
  synth.preset('Bright', { cutoff: 4800, level: 0.5 });

  const report = await verifyDevice(synth, { seed: 99, trials: 4, seconds: 1.2 });
  assert.equal(report.ok, true, JSON.stringify(report.diagnostics));
  assert.equal(report.schemaVersion, 1);
  assert.equal(report.kind, 'instrument');
  assert.equal(report.summary.presetsChecked, 3);
  assert.equal(report.summary.fuzzTrialsPassed, 4);
  assert.equal(report.checks.find((c) => c.id === 'state-roundtrip')?.ok, true);
  assert.equal(report.checks.find((c) => c.id === 'cpu')?.ok, true);
});

test('verifyDevice catches runaway non-decaying tail and silent presets', async () => {
  // 1. Runaway/non-decaying feedback-style effect (continues ringing loudly after input stops).
  const runawayFx = createEffect({ id: 'runaway-fx', name: 'Runaway FX' });
  const hum = runawayFx.add('hum', oscillator, { waveform: 'sine', frequency: 440, level: 0.6 });
  const blend = runawayFx.add('blend', linearBlend, { mix: 0.5 });
  runawayFx.connect(runawayFx.inputs.audio, blend.inputs.a);
  runawayFx.connect(hum, blend.inputs.b);
  runawayFx.connect(blend, runawayFx.outputs.audio);

  const runawayReport = await verifyDevice(runawayFx, { trials: 1, seconds: 1.2 });
  assert.equal(runawayReport.ok, false);
  assert.equal(runawayReport.kind, 'effect');
  assert.ok(
    runawayReport.diagnostics.some((d) => d.code === 'audio.runaway_tail'),
    `Expected audio.runaway_tail, got ${JSON.stringify(runawayReport.diagnostics)}`,
  );

  // 2. Silent effect fails audio.silent unless allowSilent is set.
  const silentFx = createEffect({ id: 'silent-fx', name: 'Silent FX' });
  const zero = silentFx.add('zero', gain, { gain: 0 });
  silentFx.chain(silentFx.inputs.audio, zero, silentFx.outputs.audio);
  const silentReport = await verifyDevice(silentFx, { trials: 1, seconds: 1.0 });
  assert.equal(silentReport.ok, false);
  assert.ok(silentReport.diagnostics.some((d) => d.code === 'audio.silent'));
});

test('manifold verify CLI emits structured --json and supports deterministic --replay', async () => {
  const { stdout } = await execFileAsync(process.execPath, [
    CLI_PATH,
    'verify',
    EXAMPLE_EFFECT,
    '--seed',
    '777',
    '--trials',
    '3',
    '--seconds',
    '1.1',
    '--json',
  ]);
  const parsed = JSON.parse(stdout);
  assert.equal(parsed.ok, true, stdout);
  assert.equal(parsed.kind, 'effect');
  assert.equal(parsed.seed, 777);
  assert.equal(parsed.trials, 3);
  assert.ok(parsed.checks.some((c) => c.id === 'fuzz' && c.passed === 3));

  // Replay one exact trial deterministically.
  const replayOut = await execFileAsync(process.execPath, [
    CLI_PATH,
    'verify',
    EXAMPLE_EFFECT,
    '--replay',
    'v1:777:2',
    '--json',
  ]);
  const replayed = JSON.parse(replayOut.stdout);
  assert.equal(replayed.ok, true);
  assert.equal(replayed.seed, 777);
  assert.equal(replayed.trials, 1);

  // Confined mode must accept the PsychoScript-lowered project cleanly (Feeler P1 #4).
  const confinedOut = await execFileAsync(process.execPath, [
    CLI_PATH,
    'verify',
    EXAMPLE_EFFECT,
    '--confined',
    '--trials',
    '1',
    '--seconds',
    '1.0',
    '--json',
  ]);
  const confined = JSON.parse(confinedOut.stdout);
  assert.equal(confined.ok, true, confinedOut.stdout);
  assert.equal(confined.kind, 'effect');
});

test('verifyDevice does not falsely flag a healthy 1200ms feedback-free delay as runaway_tail', async () => {
  const longDelay = createEffect({ id: 'clean-long-delay', name: 'Clean Long Delay' });
  const dly = longDelay.add('dly', modDelay, {
    config: { maxDelayMs: 1500 },
    timeLeftMs: 1200,
    timeRightMs: 1200,
    feedback: 0,
    mix: 1,
  });
  longDelay.chain(longDelay.inputs.audio, dly, longDelay.outputs.audio);

  const report = await verifyDevice(longDelay, { trials: 1, seconds: 1.6 });
  assert.equal(report.ok, true, JSON.stringify(report.diagnostics));
  assert.equal(
    report.diagnostics.some((d) => d.code === 'audio.runaway_tail'),
    false,
  );
});

test('verifyDevice classifies zero-input free-running generators as generator rather than effect', async () => {
  const { createDevice, audio, oscillator } = await import('../../packages/manifold/index.js');
  const drone = createDevice({ id: 'drone-gen', name: 'Drone Gen' });
  drone.output('audio', audio.stereo);
  const osc = drone.add('osc', oscillator, { frequency: 220, level: 0.25 });
  drone.control('freq', osc.parameters.frequency, {
    default: 220,
    min: 80,
    max: 880,
    label: 'Freq',
  });
  drone.chain(osc, drone.outputs.audio);

  const report = await verifyDevice(drone, { trials: 1, seconds: 1.0 });
  assert.equal(report.kind, 'generator');
  assert.equal(report.ok, true, JSON.stringify(report.diagnostics));
});
