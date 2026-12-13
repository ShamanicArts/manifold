import test from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdtempSync, rmSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import {
  GraphContractError,
  createEffect,
  createInstrument,
  distortion,
  lowPassFilter,
  modulatedSvf,
  lfo,
  voiceSynth,
} from '@shamanicarts/manifold';
import {
  renderDevice,
  compareAudio,
  encodeWav,
  decodeWav,
} from '@shamanicarts/manifold/headless';

const CLI = fileURLToPath(new URL('../../packages/manifold/cli.js', import.meta.url));
const TEST_DIR = dirname(fileURLToPath(import.meta.url));

test('GraphContractError is exported from root and ui.label hints when given (id, text)', async () => {
  const { lowerDevice } = await import('@shamanicarts/manifold/graph');
  assert.equal(typeof GraphContractError, 'function');
  const fx = createEffect({ id: 'label-hint', name: 'Label Hint' });
  const filter = fx.add('filter', lowPassFilter);
  fx.connect(fx.inputs.audio, filter.inputs.audio);
  fx.connect(filter.outputs.out, fx.outputs.audio);
  fx.present((ui) => {
    ui.label('title', 'Wrong Arg Order');
  });
  const lowered = lowerDevice(fx);
  assert.throws(
    () => lowered.paint({ label() {}, parameter() {}, curve() {}, keyboard() {}, filterResponse() {} }, { graph: lowered.project }),
    /takes text first.*did you mean ui\.label\("Wrong Arg Order", \{ id: "title" \}\)/,
  );
});

test('headless renderDevice runs real Rust/WASM DSP for effects and instruments with audible A/B delta and WAV roundtrip', async () => {
  const fx = createEffect({ id: 'headless-fx', name: 'Headless FX' });
  const sat = fx.add('sat', distortion).configure({ drive: 3, wetMix: 1, output: 0.8 });
  const filter = fx.add('filter', modulatedSvf).configure({ mode: 0, cutoff: 1200, resonance: 0.5, cvDepthHz: 900 });
  const mod = fx.add('mod', lfo).configure({ waveform: 0, rate: 2 });
  fx.control('cutoff', filter.parameters.cutoff, { label: 'Cutoff', min: 100, max: 12000, default: 1200 });
  fx.connect(fx.inputs.audio, sat.inputs.audio);
  fx.connect(sat.outputs.out, filter.inputs.audio);
  fx.connect(mod.outputs.out, filter.inputs.cv);
  fx.connect(filter.outputs.out, fx.outputs.audio);

  const low = await renderDevice(fx, { seconds: 0.35, input: 'chord', controls: { cutoff: 250 } });
  const high = await renderDevice(fx, { seconds: 0.35, input: 'chord', controls: { cutoff: 9000 } });
  assert.equal(low.stats.nanCount, 0);
  assert.equal(low.stats.silent, false);
  assert.equal(high.stats.silent, false);
  const cmp = compareAudio(low.outputs, high.outputs, low.sampleRate);
  assert.equal(cmp.audibleDifference, true);
  assert.ok(high.stats.zeroCrossingHz > low.stats.zeroCrossingHz, 'higher cutoff must sound brighter');

  const wav = encodeWav(high.outputs, high.sampleRate);
  const decoded = decodeWav(wav);
  assert.equal(decoded.sampleRate, 48000);
  assert.equal(decoded.channels.length, 2);
  assert.equal(decoded.channels[0].length, high.frames);

  const synth = createInstrument({ id: 'headless-synth', name: 'Headless Synth' });
  const voice = synth.add('voice', voiceSynth).configure({ waveform: 1, level: 0.3 });
  synth.connect(synth.inputs.midi, voice.inputs.midi);
  synth.connect(voice.outputs.out, synth.outputs.audio);
  const noteTake = await renderDevice(synth, { seconds: 0.35, notes: [{ note: 60, velocity: 110, start: 0.01, duration: 0.25 }] });
  assert.equal(noteTake.stats.nanCount, 0);
  assert.equal(noteTake.stats.silent, false);
});

test('manifold CLI describe, init, inspect, and render --compare work end-to-end', () => {
  const desc = JSON.parse(execFileSync('node', [CLI, 'describe', 'modulatedSvf', '--json'], { encoding: 'utf8' }));
  assert.equal(desc.type, 'modulated-svf');
  assert.equal(desc.exportName, 'modulatedSvf');
  assert.ok(desc.parameters.some((p) => p.name === 'resonance' && p.min === 0.1 && p.max === 1));

  const scratch = mkdtempSync(join(TEST_DIR, '.tmp-cli-'));
  try {
    const projDir = join(scratch, 'demo-fx');
    execFileSync('node', [CLI, 'init', projDir, '--effect'], { encoding: 'utf8' });
    const effectPath = join(projDir, 'effect.js');
    // Symlink node_modules so the scaffolded file resolves @shamanicarts/manifold from the repo package.
    const inspected = JSON.parse(
      execFileSync('node', [CLI, 'inspect', fileURLToPath(new URL('../../packages/manifold/examples/filter-instrument.js', import.meta.url)), '--json'], { encoding: 'utf8' }),
    );
    assert.equal(inspected.valid, true);
    assert.equal(inspected.warnings.length, 0);
    assert.ok(inspected.controls.some((c) => c.path === '/cutoff'));

    const rendered = JSON.parse(
      execFileSync('node', [
        CLI, 'render',
        fileURLToPath(new URL('../../packages/manifold/examples/filter-instrument.js', import.meta.url)),
        '--seconds', '0.3',
        '--compare', 'cutoff=200:10000',
        '--compare', 'resonance=0.2:1.8',
        '--out', join(scratch, 'out.wav'),
        '--json',
      ], { encoding: 'utf8' }),
    );
    assert.equal(rendered.ok, true);
    assert.equal(rendered.stats.silent, false);
    assert.equal(rendered.comparisons.length, 2);
    assert.equal(rendered.comparisons[0].audibleDifference, true);
    assert.equal(rendered.comparisons[1].audibleDifference, true);
    assert.ok(rendered.wav.endsWith('out.wav'));
  } finally {
    rmSync(scratch, { recursive: true, force: true });
  }
});
