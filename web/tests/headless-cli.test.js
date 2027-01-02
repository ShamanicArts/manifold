import test from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import {
  GraphContractError,
  createEffect,
  createInstrument,
  distortion,
  gain,
  limiter,
  lowPassFilter,
  modulatedSvf,
  lfo,
  membraneDrum,
  midiClip,
  midiSwitch,
  midiTranspose,
  voiceSynth,
} from '@shamanicarts/manifold';
import { lowerDevice } from '../../packages/manifold/device.js';
import { inspectDeviceSource } from '@shamanicarts/manifold/ui-perception';
import {
  renderDevice,
  analyzePitches,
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
  assert.throws(
    () => lowerDevice(fx),
    /takes text first.*did you mean ui\.label\("Wrong Arg Order", \{ id: "title" \}\)/,
  );
});

test('headless renderDevice runs real Rust/WASM DSP for effects and instruments with audible A/B delta and WAV roundtrip', async () => {
  const fx = createEffect({ id: 'headless-fx', name: 'Headless FX' });
  const sat = fx.add('sat', distortion).configure({ drive: 3, wetMix: 1, output: 0.8 });
  const filter = fx
    .add('filter', modulatedSvf)
    .configure({ mode: 0, cutoff: 1200, resonance: 0.5, cvDepthHz: 900 });
  const mod = fx.add('mod', lfo).configure({ waveform: 0, rate: 2 });
  fx.control('cutoff', filter.parameters.cutoff, {
    label: 'Cutoff',
    min: 100,
    max: 12000,
    default: 1200,
  });
  fx.connect(fx.inputs.audio, sat.inputs.audio);
  fx.connect(sat.outputs.out, filter.inputs.audio);
  fx.connect(mod.outputs.out, filter.inputs.cv);
  fx.connect(filter.outputs.out, fx.outputs.audio);

  const low = await renderDevice(fx, { seconds: 0.35, input: 'chord', controls: { cutoff: 250 } });
  const high = await renderDevice(fx, {
    seconds: 0.35,
    input: 'chord',
    controls: { cutoff: 9000 },
  });
  assert.equal(low.stats.nanCount, 0);
  assert.equal(low.stats.silent, false);
  assert.equal(high.stats.silent, false);
  const cmp = compareAudio(low.outputs, high.outputs, low.sampleRate);
  assert.equal(cmp.audibleDifference, true);
  assert.ok(
    high.stats.zeroCrossingHz > low.stats.zeroCrossingHz,
    'higher cutoff must sound brighter',
  );

  const wav = encodeWav(high.outputs, high.sampleRate);
  const decoded = decodeWav(wav);
  assert.equal(decoded.sampleRate, 48000);
  assert.equal(decoded.channels.length, 2);
  assert.equal(decoded.channels[0].length, high.frames);

  const synth = createInstrument({ id: 'headless-synth', name: 'Headless Synth' });
  const voice = synth.add('voice', voiceSynth).configure({ waveform: 1, level: 0.3 });
  synth.connect(synth.inputs.midi, voice.inputs.midi);
  synth.connect(voice.outputs.out, synth.outputs.audio);
  const noteTake = await renderDevice(synth, {
    seconds: 0.45,
    notes: [{ note: 69, velocity: 110, start: 0.01, duration: 0.35 }],
  });
  assert.equal(noteTake.stats.nanCount, 0);
  assert.equal(noteTake.stats.silent, false);
  const pitches = analyzePitches(noteTake.outputs, noteTake.sampleRate);
  assert.ok(
    pitches.uniqueMidi.includes(69),
    `expected MIDI 69 (A4), got ${JSON.stringify(pitches.uniqueMidi)}`,
  );

  // Verify midiSwitch selects between two MIDI branches cleanly in real WASM audio
  const swSynth = createInstrument({ id: 'midi-switch-test', name: 'MIDI Switch Test' });
  const up = swSynth.add('up', midiTranspose).configure({ semitones: 12 });
  const sw = swSynth.add('sw', midiSwitch).configure({ select: 0 });
  const swVoice = swSynth.add('voice', voiceSynth).configure({ waveform: 0, level: 0.3 });
  swSynth.control('select', sw.parameters.select);
  swSynth.connect(swSynth.inputs.midi, sw.inputs['in-1']);
  swSynth.connect(swSynth.inputs.midi, up.inputs.midi);
  swSynth.connect(up.outputs.out, sw.inputs['in-2']);
  swSynth.connect(sw.outputs.out, swVoice.inputs.midi);
  swSynth.connect(swVoice.outputs.out, swSynth.outputs.audio);
  const direct = await renderDevice(swSynth, {
    seconds: 0.45,
    controls: { select: 0 },
    notes: [{ note: 60, velocity: 110, start: 0.01, duration: 0.35 }],
  });
  const shifted = await renderDevice(swSynth, {
    seconds: 0.45,
    controls: { select: 1 },
    notes: [{ note: 60, velocity: 110, start: 0.01, duration: 0.35 }],
  });
  assert.ok(analyzePitches(direct.outputs, direct.sampleRate).uniqueMidi.includes(60));
  assert.ok(analyzePitches(shifted.outputs, shifted.sampleRate).uniqueMidi.includes(72));
});

test('manifold CLI describe, init, inspect, and render --compare work end-to-end', () => {
  const desc = JSON.parse(
    execFileSync('node', [CLI, 'describe', 'modulatedSvf', '--json'], { encoding: 'utf8' }),
  );
  assert.equal(desc.type, 'modulated-svf');
  assert.equal(desc.exportName, 'modulatedSvf');
  assert.ok(desc.parameters.some((p) => p.name === 'resonance' && p.min === 0.1 && p.max === 1));

  // Verify non-zero-based discrete choice values (e.g. midiScaleQuantizer 1..6) and signal/mod input separation
  const quantText = execFileSync('node', [CLI, 'describe', 'midiScaleQuantizer'], {
    encoding: 'utf8',
  });
  assert.match(quantText, /1:Major.*6:Chromatic/);
  assert.match(quantText, /1:Nearest.*3:Down/);
  assert.doesNotMatch(quantText, /0:Major/);
  assert.match(quantText, /Inputs:\s+midi \(midi\)/);
  assert.match(quantText, /Mod in:\s+root, scale, direction/);

  // Verify alias resolution (lowPassFilter -> svf) and exposed drive parameter (default 0)
  const lpfText = execFileSync('node', [CLI, 'describe', 'lowPassFilter'], { encoding: 'utf8' });
  assert.match(lpfText, /type: 'svf'/);
  assert.match(lpfText, /drive\s+\[0\.\.10, def 0\]/);

  // Verify fuzzy suggestion on misspelled primitive names
  assert.throws(
    () =>
      execFileSync('node', [CLI, 'describe', 'attenverterBias'], {
        encoding: 'utf8',
        stdio: 'pipe',
      }),
    (err) => /Did you mean:.*attenuverterBias/.test(String(err.stderr)),
  );

  const instPath = fileURLToPath(
    new URL('../../packages/manifold/examples/filter-instrument.js', import.meta.url),
  );

  const scratch = mkdtempSync(join(TEST_DIR, '.tmp-cli-'));
  try {
    const projDir = join(scratch, 'demo-fx');
    execFileSync('node', [CLI, 'init', projDir, '--effect'], { encoding: 'utf8' });
    const inspected = JSON.parse(
      execFileSync('node', [CLI, 'inspect', instPath, '--json'], { encoding: 'utf8' }),
    );
    assert.equal(inspected.valid, true);
    assert.equal(inspected.warnings.length, 0);
    assert.ok(inspected.controls.some((c) => c.path === '/cutoff'));

    // Verify MIDI-only instrument inspect prints "Inputs:  midi" (not "none + midi")
    const midiFile = join(scratch, 'mini-synth.js');
    writeFileSync(
      midiFile,
      `import { createInstrument, voiceSynth } from '@shamanicarts/manifold';
const s = createInstrument({ id: 'mini', name: 'Mini' });
const v = s.add('v', voiceSynth);
s.connect(s.inputs.midi, v.inputs.midi);
s.connect(v.outputs.out, s.outputs.audio);
export default s;
`,
    );
    const midiInspectText = execFileSync('node', [CLI, 'inspect', midiFile], { encoding: 'utf8' });
    assert.match(midiInspectText, /Inputs:\s+midi\b/);
    assert.doesNotMatch(midiInspectText, /none \+ midi/);

    // Verify manifold package creates a valid manifold.package + manifold.plugin-export manifest
    const pkgOut = join(scratch, 'mini-pkg');
    const pkgSummary = JSON.parse(
      execFileSync(
        'node',
        [CLI, 'package', midiFile, '--out', pkgOut, '--id', 'arts.test.mini', '--json'],
        { encoding: 'utf8' },
      ),
    );
    assert.equal(pkgSummary.manifest.format, 'manifold.plugin-export');
    assert.equal(pkgSummary.manifest.id, 'arts.test.mini');
    assert.equal(pkgSummary.manifest.category, 'Instrument');
    assert.ok(pkgSummary.nodes >= 2);

    const rendered = JSON.parse(
      execFileSync(
        'node',
        [
          CLI,
          'render',
          instPath,
          '--seconds',
          '0.4',
          '--input',
          'sine',
          '--analyze',
          'pitches',
          '--compare',
          'cutoff=200:10000',
          '--compare',
          'resonance=0.2:0.95',
          '--out',
          join(scratch, 'out.wav'),
          '--json',
        ],
        { encoding: 'utf8' },
      ),
    );
    assert.equal(rendered.ok, true);
    assert.equal(rendered.stats.silent, false);
    assert.equal(rendered.comparisons.length, 2);
    assert.equal(rendered.comparisons[0].audibleDifference, true);
    assert.equal(rendered.comparisons[1].audibleDifference, true);
    assert.ok(
      rendered.pitchAnalysis.uniqueMidi.includes(57),
      `expected 220Hz sine = MIDI 57 (A3), got ${JSON.stringify(rendered.pitchAnalysis.uniqueMidi)}`,
    );
    assert.ok(rendered.wav.endsWith('out.wav'));
  } finally {
    rmSync(scratch, { recursive: true, force: true });
  }
});

test('manifold packs reports core + every on-demand pack, and drills into one pack', async () => {
  const { listPrimitives } = await import('@shamanicarts/manifold');
  const { PACK_MANIFEST } = await import('../../packages/manifold/pack-manifest.js');
  const { statSync } = await import('node:fs');
  const summary = JSON.parse(execFileSync('node', [CLI, 'packs', '--json'], { encoding: 'utf8' }));
  assert.deepEqual(
    summary.map((entry) => entry.id),
    ['core', ...Object.keys(PACK_MANIFEST)],
  );
  // Core and packs partition the public primitive set: nothing lost, nothing doubled.
  const detailed = summary.map((entry) =>
    JSON.parse(execFileSync('node', [CLI, 'packs', entry.id, '--json'], { encoding: 'utf8' })),
  );
  const core = detailed.find((entry) => entry.id === 'core');
  const fx = detailed.find((entry) => entry.id === 'manifold-fx');
  const listed = detailed
    .flatMap((entry) => entry.primitives)
    .map((p) => p.exportName)
    .sort();
  assert.deepEqual(
    listed,
    listPrimitives()
      .map((p) => p.exportName)
      .sort(),
  );
  assert.equal(summary[0].primitiveCount, core.primitives.length);
  // Sizes are the real artifacts the browser/headless hosts fetch.
  const packUrl = new URL('../../packages/manifold/' + fx.wasm, import.meta.url);
  assert.equal(fx.bytes, statSync(packUrl).size);
  assert.deepEqual(
    Object.fromEntries(fx.primitives.map((p) => [p.type, p.typeId])),
    PACK_MANIFEST['manifold-fx'].types,
  );
  const reverb = fx.primitives.find((p) => p.exportName === 'reverb');
  assert.deepEqual(reverb.inputs, [{ name: 'audio', signal: 'audio' }]);
  assert.ok(reverb.parameterCount > 0);

  const text = execFileSync('node', [CLI, 'packs'], { encoding: 'utf8' });
  assert.match(text, /manifold-fx/);
  assert.match(text, /reverb/);
  assert.throws(
    () => execFileSync('node', [CLI, 'packs', 'no-such-pack'], { stdio: 'pipe' }),
    /Unknown pack/,
  );
});

test('boolean CLI flags (--web, --rack, --standalone) work before positional args and AUv2 script does not shell-expand manifest fields', () => {
  const scratch = mkdtempSync(join(TEST_DIR, '.tmp-flags-'));
  try {
    const webDir = join(scratch, 'web-synth');
    execFileSync('node', [CLI, 'init', '--instrument', '--web', webDir], { encoding: 'utf8' });
    const rackDir = join(scratch, 'my-rack');
    execFileSync('node', [CLI, 'init', '--rack', rackDir], { encoding: 'utf8' });

    const check = JSON.parse(
      execFileSync(
        'node',
        [CLI, 'export', '--standalone', join(webDir, 'instrument.js'), '--check', '--json'],
        { encoding: 'utf8' },
      ),
    );
    assert.equal(check.ok, true);
    assert.equal(check.mode, 'crates.io');

    // Verify build-auv2.sh does not execute $(...) or backticks from manifest strings during eval
    const pwnMarker = join(scratch, 'should-not-exist');
    const evilManifest = join(scratch, 'export.json');
    writeFileSync(
      evilManifest,
      JSON.stringify({
        format: 'manifold.plugin-export',
        version: 1,
        name: `Tape & Echo $(touch ${pwnMarker})`,
        id: 'arts.test.escape',
        vendor: `R&D $(touch ${pwnMarker})`,
        pluginVersion: '0.1.0',
        category: 'Fx',
        package: 'project.package.json',
      }),
    );
    const auv2Script = fileURLToPath(new URL('../../scripts/build-auv2.sh', import.meta.url));
    const auv2Out = join(scratch, 'manifold-auv2');
    const cmake = execFileSync(
      'bash',
      [auv2Script, evilManifest, '--out', auv2Out, '--print-cmake'],
      {
        encoding: 'utf8',
      },
    );
    assert.match(cmake, /OUTPUT_NAME "Tape  Echo touch/);
    assert.match(cmake, /MANUFACTURER_NAME "R&D \$\(touch/);
    assert.throws(() => execFileSync('test', ['-e', pwnMarker]));
  } finally {
    rmSync(scratch, { recursive: true, force: true });
  }
});

test('manifold init --blood and manifold build scaffold, compile, and render a Blood DSP node end-to-end', async () => {
  const { existsSync, readFileSync } = await import('node:fs');
  const { findBloodBinary } = await import('../../packages/manifold/cli/blood.js');
  const repoRoot = fileURLToPath(new URL('../..', import.meta.url));

  // Bundled offline Blood SDK must remain byte-identical to sdk/blood/manifold_node/.
  for (const rel of ['package.blood', 'src/lib.blood', 'c/rt_mem.c']) {
    const canonical = readFileSync(join(repoRoot, 'sdk/blood/manifold_node', rel), 'utf8');
    const bundled = readFileSync(
      join(repoRoot, 'packages/manifold/runtime/blood-sdk', rel),
      'utf8',
    );
    assert.equal(
      bundled,
      canonical,
      `runtime/blood-sdk/${rel} drifted from sdk/blood/manifold_node/${rel}`,
    );
  }

  const buildHelp = execFileSync('node', [CLI, 'build', '--help'], { encoding: 'utf8' });
  assert.match(buildHelp, /Usage: manifold build/);

  const scratch = mkdtempSync(join(TEST_DIR, '.tmp-blood-cli-'));
  try {
    const projDir = join(scratch, 'warm-drive');
    execFileSync('node', [CLI, 'init', '--blood', '--web', projDir], { encoding: 'utf8' });
    assert.equal(existsSync(join(projDir, 'workspace.blood')), true);
    assert.equal(existsSync(join(projDir, 'sdk/manifold_node/src/lib.blood')), true);
    assert.equal(existsSync(join(projDir, 'node/package.blood')), true);
    assert.equal(existsSync(join(projDir, 'node/src/lib.blood')), true);
    assert.equal(existsSync(join(projDir, 'effect.js')), true);
    assert.equal(existsSync(join(projDir, 'index.html')), true);

    const inspected = JSON.parse(
      execFileSync('node', [CLI, 'inspect', join(projDir, 'effect.js'), '--json'], {
        encoding: 'utf8',
      }),
    );
    assert.equal(inspected.valid, true);
    assert.ok(inspected.nodes.some((n) => n.type === 'custom/warm-drive'));
    assert.ok(inspected.controls.some((c) => c.path === '/drive'));

    if (findBloodBinary()) {
      const built = JSON.parse(
        execFileSync('node', [CLI, 'build', projDir, '--wasm', '--json'], { encoding: 'utf8' }),
      );
      assert.equal(built.ok, true);
      assert.equal(built.tested, true);
      assert.equal(built.package, 'warm_drive');
      assert.equal(built.artifacts.length, 1);
      assert.equal(built.artifacts[0].target, 'wasm32-unknown-unknown');
      assert.deepEqual(built.artifacts[0].nodes, ['custom/warm-drive']);

      const rendered = JSON.parse(
        execFileSync(
          'node',
          [
            CLI,
            'render',
            join(projDir, 'effect.js'),
            '--module',
            built.artifacts[0].path,
            '--seconds',
            '0.25',
            '--input',
            'sine',
            '--compare',
            'drive=0.6:10',
            '--json',
          ],
          { encoding: 'utf8' },
        ),
      );
      assert.equal(rendered.ok, true);
      assert.equal(rendered.stats.nanCount, 0);
      assert.equal(rendered.stats.silent, false);
      assert.equal(rendered.compare.audibleDifference, true);
    }
  } finally {
    rmSync(scratch, { recursive: true, force: true });
  }
});

test('renderDevice rejects NaN/Infinity/out-of-range MIDI notes, timings, and numeric controls instead of coercing to 0', async () => {
  const synth = createInstrument({ id: 'nan-guard-synth', name: 'NaN Guard Synth' });
  const voice = synth.add('voice', voiceSynth);
  const filter = synth.add('filter', lowPassFilter, { cutoff: 1200, resonance: 0.3 });
  synth.connect(synth.inputs.midi, voice.inputs.midi);
  synth.connect(voice.outputs.out, filter.inputs.audio);
  synth.connect(filter.outputs.out, synth.outputs.audio);
  synth.control('cutoff', filter.parameters.cutoff, { min: 100, max: 12000, default: 1200 });

  await assert.rejects(
    () =>
      renderDevice(synth, {
        seconds: 0.1,
        notes: [{ note: NaN, velocity: 100, start: 0.01, duration: 0.05 }],
      }),
    RangeError,
  );
  await assert.rejects(
    () =>
      renderDevice(synth, {
        seconds: 0.1,
        notes: [{ note: Infinity, velocity: 100, start: 0.01, duration: 0.05 }],
      }),
    RangeError,
  );
  await assert.rejects(
    () =>
      renderDevice(synth, {
        seconds: 0.1,
        notes: [{ note: 60, velocity: NaN, start: 0.01, duration: 0.05 }],
      }),
    RangeError,
  );
  await assert.rejects(
    () =>
      renderDevice(synth, {
        seconds: 0.1,
        notes: [{ note: 60, velocity: 100, channel: NaN, start: 0.01, duration: 0.05 }],
      }),
    RangeError,
  );
  await assert.rejects(
    () =>
      renderDevice(synth, {
        seconds: 0.1,
        notes: [{ note: 60, velocity: 100, start: NaN, duration: 0.05 }],
      }),
    RangeError,
  );
  await assert.rejects(
    () =>
      renderDevice(synth, {
        seconds: 0.1,
        notes: [{ note: 60, velocity: 100, start: 0.01, duration: NaN }],
      }),
    RangeError,
  );
  await assert.rejects(
    () =>
      renderDevice(synth, {
        seconds: 0.1,
        notes: [{ note: 60, velocity: 100, start: 0.01, duration: 0 }],
      }),
    RangeError,
  );
  await assert.rejects(
    () => renderDevice(synth, { seconds: 0.1, controls: { cutoff: NaN }, notes: [] }),
    RangeError,
  );
  await assert.rejects(
    () => renderDevice(synth, { seconds: 0.1, controls: { cutoff: Infinity }, notes: [] }),
    RangeError,
  );
  await assert.rejects(
    () =>
      renderDevice(synth, {
        seconds: 0.1,
        automation: [{ time: 0.02, control: 'cutoff', value: NaN }],
      }),
    RangeError,
  );
  await assert.rejects(() => renderDevice(synth, { seconds: NaN, notes: [] }), RangeError);
  await assert.rejects(
    () => renderDevice(synth, { sampleRate: NaN, seconds: 0.1, notes: [] }),
    RangeError,
  );
});

test('renderDevice scales normalized (0,1] note velocities and schedules node commands', async () => {
  const synth = createInstrument({ id: 'headless-vel-cmd', name: 'HeadlessVelCmd' });
  const drum = synth.add('drum', membraneDrum, {
    pitchHz: 180,
    decayS: 0.25,
    level: 0.9,
    pitchTrack: 0,
  });
  synth.connect(synth.inputs.midi, drum.inputs.midi);
  synth.connect(drum.outputs.out, synth.outputs.audio);

  // Normalized 0..1 velocity must not silently round to 0 (Note Off).
  const normRender = await renderDevice(synth, {
    seconds: 0.2,
    notes: [{ note: 60, velocity: 0.38, start: 0.01, duration: 0.1 }],
  });
  assert.equal(normRender.stats.silent, false);
  assert.ok(normRender.stats.peak > 0.02);

  // Scheduled graph command executes cleanly at target sample boundary.
  const cmdRender = await renderDevice(synth, {
    seconds: 0.15,
    commands: [{ sample: 128, node: 0, opcode: 4 /* MOD_CLEAR_ROUTES */, args: [] }],
  });
  assert.equal(cmdRender.stats.nanCount, 0);

  await assert.rejects(
    () =>
      renderDevice(synth, {
        seconds: 0.1,
        commands: [{ time: 0.01, node: 'no-such-node', opcode: 1, args: [] }],
      }),
    RangeError,
  );
});

test('renderDevice velocityMode is strictly per-event with no sibling sniffing, and supports latency compensation', async () => {
  const synth = createInstrument({ id: 'vel-mode-synth', name: 'VelModeSynth' });
  const voice = synth.add('voice', voiceSynth);
  synth.connect(synth.inputs.midi, voice.inputs.midi);
  synth.connect(voice.outputs.out, synth.outputs.audio);

  const singleOne = await renderDevice(synth, {
    seconds: 0.15,
    notes: [{ note: 60, velocity: 1, start: 0.01, duration: 0.08 }],
  });
  const mixedOneFrac = await renderDevice(synth, {
    seconds: 0.15,
    notes: [
      { note: 60, velocity: 1, start: 0.01, duration: 0.08 },
      { note: 62, velocity: 0.38, start: 0.12, duration: 0.02 },
    ],
  });
  const mixedOneFracMidi = await renderDevice(synth, {
    seconds: 0.15,
    notes: [
      { note: 60, velocity: 1, start: 0.01, duration: 0.08 },
      { note: 62, velocity: 0.38, start: 0.12, duration: 0.01 },
      { note: 64, velocity: 100, start: 0.135, duration: 0.01 },
    ],
  });
  // First 0.10s (4800 frames) must be identical across all 3 schedules because note 0's velocity=1
  // must NEVER change meaning when sibling notes are added or removed.
  for (let i = 0; i < 4800; i++) {
    assert.equal(singleOne.outputs[0][i], mixedOneFrac.outputs[0][i]);
    assert.equal(singleOne.outputs[0][i], mixedOneFracMidi.outputs[0][i]);
  }

  // Explicit velocityMode: 'normalized' maps 1.0 -> MIDI 127 (much louder than MIDI 1).
  const normOne = await renderDevice(synth, {
    seconds: 0.15,
    velocityMode: 'normalized',
    notes: [{ note: 60, velocity: 1, start: 0.01, duration: 0.08 }],
  });
  assert.ok(normOne.stats.peak > singleOne.stats.peak * 5);
  await assert.rejects(
    () =>
      renderDevice(synth, {
        seconds: 0.1,
        velocityMode: 'normalized',
        notes: [{ note: 60, velocity: 100, start: 0.01, duration: 0.05 }],
      }),
    RangeError,
  );

  // Latency reporting & optional PDC compensation on lookahead limiter.
  const fx = createEffect({ id: 'pdc-limiter', name: 'PdcLimiter' });
  const lim = fx.add('lim', limiter, {
    thresholdDb: 0,
    softClip: 0,
    config: { lookaheadMs: 1, truePeak: 1 },
  });
  fx.connect(fx.inputs.audio, lim.inputs.audio);
  fx.connect(lim.outputs.out, fx.outputs.audio);

  const raw = await renderDevice(fx, { seconds: 0.05, input: 'impulse' });
  const comp = await renderDevice(fx, {
    seconds: 0.05,
    input: 'impulse',
    compensateLatency: true,
  });
  assert.ok(raw.latencySamples > 0, `expected positive PDC latency, got ${raw.latencySamples}`);
  assert.equal(comp.latencySamples, raw.latencySamples);
  const peakIdx = (buf) => {
    let best = 0;
    for (let i = 1; i < buf.length; i++) {
      if (Math.abs(buf[i]) > Math.abs(buf[best])) best = i;
    }
    return best;
  };
  assert.ok(peakIdx(raw.outputs[0]) >= raw.latencySamples - 2);
  assert.ok(peakIdx(comp.outputs[0]) <= 2, `expected aligned peak near 0, got ${peakIdx(comp.outputs[0])}`);

  // Dot Overwatch checks:
  // (1) velocityMode: 'midi' rejects fractional velocities like 0.38 instead of rounding to NoteOff 0.
  await assert.rejects(
    () =>
      renderDevice(synth, {
        seconds: 0.1,
        velocityMode: 'midi',
        notes: [{ note: 60, velocity: 0.38, start: 0.01, duration: 0.05 }],
      }),
    RangeError,
  );
  // (2) velocityMode: 'normalized' with omitted notes keeps default demo chord unit-aware (not clamped to 127).
  const defaultMidi = await renderDevice(synth, { seconds: 0.1, velocityMode: 'midi' });
  const defaultNorm = await renderDevice(synth, { seconds: 0.1, velocityMode: 'normalized' });
  for (let i = 0; i < defaultMidi.outputs[0].length; i++) {
    assert.equal(defaultNorm.outputs[0][i], defaultMidi.outputs[0][i]);
  }
  // (3) compensateLatency: true delivers a near-end impulse cleanly inside [0, totalFrames),
  // ignores exact-end (time === seconds) automation during tail drain, and zero-pads input past totalFrames.
  const fxAuto = createEffect({ id: 'pdc-tail-fx', name: 'PdcTailFx' });
  const gNode = fxAuto.add('g', gain, { level: 1 });
  const lim2 = fxAuto.add('lim', limiter, {
    thresholdDb: 0,
    softClip: 0,
    config: { lookaheadMs: 2, truePeak: 1 },
  });
  fxAuto.control('level', gNode.parameters.level, { min: 0, max: 1, default: 1 });
  fxAuto.connect(fxAuto.inputs.audio, lim2.inputs.audio);
  fxAuto.connect(lim2.outputs.out, gNode.inputs.audio);
  fxAuto.connect(gNode.outputs.out, fxAuto.outputs.audio);

  const sr = 48000;
  const seconds = 0.02;
  const totalFrames = Math.round(sr * seconds); // 960
  const nearEndIdx = totalFrames - 20;
  // Intentionally pass an oversized input buffer with an extra impulse past totalFrames
  // to verify deterministic zero-padding during the PDC drain tail.
  const oversizedIn = new Float32Array(totalFrames + 256);
  oversizedIn[nearEndIdx] = 0.8;
  oversizedIn[totalFrames + 10] = 0.95;

  const tailClean = await renderDevice(fxAuto, {
    sampleRate: sr,
    seconds,
    input: [oversizedIn, oversizedIn],
    compensateLatency: true,
  });
  const tailWithExactEndDrop = await renderDevice(fxAuto, {
    sampleRate: sr,
    seconds,
    input: [oversizedIn, oversizedIn],
    compensateLatency: true,
    automation: [{ time: seconds, control: 'level', value: 0 }],
  });
  assert.ok(
    Math.abs(tailClean.outputs[0][nearEndIdx]) > 0.5,
    `near-end impulse at ${nearEndIdx} must land inside compensated window, got ${tailClean.outputs[0][nearEndIdx]}`,
  );
  // Exact-end automation at t === seconds must NOT fire during the PDC drain tail.
  for (let i = 0; i < totalFrames; i++) {
    assert.equal(tailWithExactEndDrop.outputs[0][i], tailClean.outputs[0][i]);
  }
});

test('legacy midi-clip saved project omitting param 9 recalls 1/8 swing (beat 0.5 -> 0.625) while swingGrid 1/16 keeps 8th offbeats on-grid', async () => {
  const buildClipDevice = (swingGrid) => {
    const dev = createInstrument({ id: 'legacy-swing-recall', name: 'LegacySwing' });
    const params = { play: 1, lengthBeats: 2, tempo: 120, swing: 0.5, preset: 0 };
    if (swingGrid !== undefined) params.swingGrid = swingGrid;
    const clip = dev.add('clip', midiClip, params);
    const drum = dev.add('drum', membraneDrum, { pitchHz: 180, decayS: 0.05 });
    dev.connect(clip.outputs.midi, drum.inputs.midi);
    dev.connect(drum.outputs.out, dev.outputs.audio);
    return dev;
  };

  // Strip param 9 completely from the lowered project JSON to simulate a pre-v0.2.71 saved project.
  const legacyProject = structuredClone(lowerDevice(buildClipDevice()).project);
  const clipNode = legacyProject.signal.nodes.find((n) => n.type === 'midi-clip');
  assert.ok(clipNode);
  if (Array.isArray(legacyProject.signal.parameters)) {
    legacyProject.signal.parameters = legacyProject.signal.parameters.filter(
      (entry) => !(entry.node === clipNode.id && entry.parameter === 9),
    );
  }

  // Single note at beat 0.5 (120 BPM -> 0.25s unswung, 0.3125s swung by 1/8 @ 0.5).
  const loadNote = [{ time: 0, node: 'midi-clip', opcode: 1, args: [0.5, 0.1, 60, 120, 1.0] }];
  const firstOnsetSec = (buf, sr) => {
    for (let i = 0; i < buf.length; i++) {
      if (Math.abs(buf[i]) > 0.02) return i / sr;
    }
    return -1;
  };

  const legacyRender = await renderDevice(legacyProject, {
    sampleRate: 48000,
    seconds: 0.5,
    commands: loadNote,
  });
  const mpcRender = await renderDevice(buildClipDevice('1/16'), {
    sampleRate: 48000,
    seconds: 0.5,
    commands: loadNote,
  });

  const legacyOnset = firstOnsetSec(legacyRender.outputs[0], 48000);
  const mpcOnset = firstOnsetSec(mpcRender.outputs[0], 48000);
  assert.ok(
    Math.abs(legacyOnset - 0.3125) < 0.01,
    `legacy omitted param 9 must swing beat 0.5 -> 0.625 (0.3125s), got ${legacyOnset}s`,
  );
  assert.ok(
    Math.abs(mpcOnset - 0.25) < 0.01,
    `explicit swingGrid='1/16' must keep 8th-note beat 0.5 on-grid (0.25s), got ${mpcOnset}s`,
  );
});

test('inspectDeviceSource accepts executable POSIX shebangs while preserving line numbers', () => {
  const src = `#!/usr/bin/env node
import { createEffect, gain } from '@shamanicarts/manifold';
export default createEffect({ id: 'shebang-fx', name: 'ShebangFX' }, (d) => {
  const g = d.add('g', gain);
  d.connect(d.inputs.audio, g.inputs.audio);
  d.connect(g.outputs.out, d.outputs.audio);
});
`;
  const report = inspectDeviceSource(src);
  assert.equal(
    report.issues.filter((i) => i.code === 'syntax-error').length,
    0,
  );
});
