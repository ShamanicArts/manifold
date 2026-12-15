import test from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import {
  createEffect,
  createInstrument,
  gain,
  midiTranspose,
  voiceSynth,
} from '@shamanicarts/manifold';
import { decodeWav, renderDevice } from '@shamanicarts/manifold/headless';

test('timed controls split blocks, hold between changes and retain the running envelope', async () => {
  const fx = createEffect({ id: 'dimmer', name: 'Dimmer' });
  const amp = fx.add('amp', gain).configure({ level: 0 });
  fx.control('level', amp.parameters.level, { default: 0 });
  fx.chain(fx.inputs.audio, amp, fx.outputs.audio);
  const opts = { seconds: 0.1, input: [new Float32Array(4800).fill(0.25)] };
  const at = (i, value) => ({ time: i / 48000, control: '/level', value });
  const result = await renderDevice(fx, {
    ...opts,
    automation: [at(150, 0), at(145, 0.3), at(145, 1), at(4800, 2)],
  });
  const reference = await renderDevice(fx, { ...opts, automation: [at(145, 1)] });
  const samples = result.outputs[0];
  assert.equal(
    samples.findIndex((x) => x > 0),
    145,
  );
  assert.deepEqual(samples.slice(0, 150), reference.outputs[0].slice(0, 150));
  assert.ok(samples[150] > 0 && samples[150] < samples[149]);
  assert.equal(result.appliedControls['/level'], 0);
  await assert.rejects(renderDevice(fx, { ...opts, automation: [at(-1, 1)] }), /time/);
  await assert.rejects(renderDevice(fx, { ...opts, automation: [at(100, 100)] }), /outside|range/i);
});

test('a change at the MIDI onset reaches a note that falls between block boundaries', async () => {
  const s = createInstrument({ id: 'octave', name: 'Octave' });
  const up = s.add('up', midiTranspose);
  const v = s.add('voice', voiceSynth).configure({ waveform: 'Sine', level: 0.3 });
  s.control('octave', up.parameters.semitones);
  s.connect(s.inputs.midi, up.inputs.midi);
  s.connect(up.outputs.out, v.inputs.midi);
  s.connect(v.outputs.out, s.outputs.audio);
  const onlyControls = await renderDevice(s, {
    seconds: 0.3,
    automation: [{ time: 0, control: 'octave', value: 12 }],
  });
  assert.ok(onlyControls.stats.silent, 'A control-only take should not play the demo chord');
  const start = 0.101;
  const opts = { seconds: 0.43, notes: [{ note: 57, start, duration: 0.3 }] };
  const a = await renderDevice(s, opts);
  const b = await renderDevice(s, {
    ...opts,
    automation: [{ time: start, control: 'octave', value: 12 }],
  });
  assert.ok(b.stats.zeroCrossingHz > 1.85 * a.stats.zeroCrossingHz);
});

test('FFmpeg-style extensible PCM24 preserves stereo sign and rejects a foreign subtype', () => {
  const b = Buffer.from(
    '524946464200000057415645666d742028000000feff020080bb0000006504000600180016001800030000000100000000001000800000aa00389b7164617461060000000000400000c0',
    'hex',
  );
  const wav = decodeWav(b);
  assert.deepEqual(
    wav.channels.map((c) => c[0]),
    [0.5, -0.5],
  );
  b[59] ^= 1;
  assert.throws(() => decodeWav(b), /subtype/);
});

test('CLI render runs a JSON performance and uses it for both control comparisons', () => {
  const cli = fileURLToPath(new URL('../../packages/manifold/cli.js', import.meta.url));
  const tone = fileURLToPath(new URL('../../packages/manifold/examples/tone.js', import.meta.url));
  const dir = mkdtempSync(join(tmpdir(), 'score-'));
  try {
    const path = join(dir, 'score.json');
    writeFileSync(
      path,
      JSON.stringify({ automation: [{ time: 0, control: 'cutoff', value: 700 }] }),
    );
    const result = JSON.parse(
      execFileSync(
        process.execPath,
        [
          cli,
          'render',
          tone,
          '--score',
          path,
          '--seconds',
          '0.15',
          '--compare',
          'cutoff=100:4000',
          '--json',
        ],
        { encoding: 'utf8' },
      ),
    );
    assert.equal(result.appliedControls['/cutoff'], 700);
    assert.equal(result.compare.audibleDifference, false);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
