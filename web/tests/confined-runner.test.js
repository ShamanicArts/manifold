import test from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { renderDevice } from '@shamanicarts/manifold/headless';
import {
  createConfinedControllerSession,
  restoreConfinedControllerSession,
  runConfinedDevice,
} from '@shamanicarts/manifold/confined';

const CLI = fileURLToPath(new URL('../../packages/manifold/cli.js', import.meta.url));
const TEST_DIR = dirname(fileURLToPath(import.meta.url));

// A six-voice poly synth using poly(), expose(), macro() and preset(), written exactly as a
// normal module. The TypeScript twin adds an interface, annotations and an `as` cast.
const POLY_JS = `import { createInstrument, extendedOscillator, modulatedSvf, adsr, reverb } from '@shamanicarts/manifold';

const synth = createInstrument({ id: 'confined-poly', name: 'Confined Poly' });
const voices = synth.poly(6, (voice) => {
  const osc = voice.add(extendedOscillator, { waveform: 'supersaw', unisonVoices: 3, detuneCents: 12, level: 0.75 });
  const filt = voice.add(modulatedSvf, { mode: 'lowpass', cutoff: 2200, resonance: 0.3 });
  const amp = voice.add(adsr, { attack: 0.01, decay: 0.2, sustain: 0.7, release: 0.3 });
  voice.connect(voice.inputs.pitch, osc.inputs.frequency);
  voice.connect(voice.inputs.gate, amp.inputs.gate);
  voice.level(amp.outputs.level);
  voice.chain(osc, filt, amp, voice.outputs.audio);
  voice.expose('Voice', { cutoff: filt.parameters.cutoff });
});
const space = synth.add(reverb, { mix: 0.2 });
synth.chain(synth.inputs.midi, voices, space, synth.outputs.audio);
synth.expose('Synth', { cutoff: voices.controls.cutoff });
synth.macro('bloom', [[voices.controls.cutoff, 300, 9000]], { label: 'Bloom', default: 0.3 });
synth.preset('Dark', { bloom: 0 });

export default synth;
`;

const POLY_TS = `import { createInstrument, extendedOscillator, modulatedSvf, adsr, reverb } from '@shamanicarts/manifold';

interface VoiceTone {
  waveform: string;
  cutoff: number;
}
const tone: VoiceTone = { waveform: 'supersaw', cutoff: 2200 };
const voiceCount: number = 6;

const synth = createInstrument({ id: 'confined-poly', name: 'Confined Poly' });
const voices = synth.poly(voiceCount, (voice) => {
  const osc = voice.add(extendedOscillator, { waveform: tone.waveform as string, unisonVoices: 3, detuneCents: 12, level: 0.75 });
  const filt = voice.add(modulatedSvf, { mode: 'lowpass', cutoff: tone.cutoff, resonance: 0.3 });
  const amp = voice.add(adsr, { attack: 0.01, decay: 0.2, sustain: 0.7, release: 0.3 });
  voice.connect(voice.inputs.pitch, osc.inputs.frequency);
  voice.connect(voice.inputs.gate, amp.inputs.gate);
  voice.level(amp.outputs.level);
  voice.chain(osc, filt, amp, voice.outputs.audio);
  voice.expose('Voice', { cutoff: filt.parameters.cutoff });
});
const space = synth.add(reverb, { mix: 0.2 });
synth.chain(synth.inputs.midi, voices, space, synth.outputs.audio);
synth.expose('Synth', { cutoff: voices.controls.cutoff });
synth.macro('bloom', [[voices.controls.cutoff, 300, 9000]], { label: 'Bloom', default: 0.3 });
synth.preset('Dark', { bloom: 0 });

export default synth;
`;

function withScratch(run) {
  const scratch = mkdtempSync(join(TEST_DIR, '.tmp-confined-'));
  return Promise.resolve(run(scratch)).finally(() =>
    rmSync(scratch, { recursive: true, force: true }),
  );
}

async function nativeProject(scratch, name, source) {
  const file = join(scratch, name);
  writeFileSync(file, source);
  const module = await import(pathToFileURL(file).href);
  return JSON.parse(module.default.toProjectJson());
}

test('confined JS and erasable TS poly devices lower to the native project and render audio', () =>
  withScratch(async (scratch) => {
    for (const [name, source, typescript] of [
      ['poly.js', POLY_JS, false],
      ['poly.ts', POLY_TS, true],
    ]) {
      const confined = await runConfinedDevice(source, { typescript });
      assert.equal(confined.ok, true, JSON.stringify(confined.error));
      assert.equal(confined.valid, true);
      assert.deepEqual(confined.identity, { id: 'confined-poly', name: 'Confined Poly' });
      assert.deepEqual(confined.presets, [{ name: 'Dark', values: { '/bloom': 0 } }]);

      const native = await nativeProject(scratch, name, source);
      assert.deepEqual(confined.project, native, name);

      const bright = await renderDevice(confined.project, { seconds: 0.5 });
      const dark = await renderDevice(confined.project, { seconds: 0.5, preset: 'Dark' });
      for (const take of [bright, dark]) {
        assert.equal(take.stats.nanCount, 0);
        assert.equal(take.stats.infCount, 0);
        assert.equal(take.stats.silent, false);
      }
      assert.ok(bright.stats.zeroCrossingHz > dark.stats.zeroCrossingHz, 'preset darkens the tone');
    }
  }));

test('confined typed PCM matches native project bytes across the first encoding chunk', () =>
  withScratch(async (scratch) => {
    const source = `import { createInstrument, sampleSlicer } from '@shamanicarts/manifold';
const d = createInstrument({ id: 'pcm', name: 'PCM' });
const pcm = new Float32Array(2048);
for (let i = 0; i < pcm.length; i++) pcm[i] = ((i % 59) - 29) / 32;
const slicer = d.add('bank', sampleSlicer, { sliceCount: 1 })
  .sample(pcm, { rate: 12000, label: 'Typed stereo' });
d.chain(d.inputs.midi, slicer, d.outputs.audio);
export default d;`;
    const confined = await runConfinedDevice(source, { typescript: false, timeoutMs: 10000 });
    assert.equal(confined.ok, true, JSON.stringify(confined.error));
    const native = await nativeProject(scratch, 'pcm.js', source);
    assert.equal(confined.project.assets[0].frames, 1024);
    assert.deepEqual(confined.project.assets, native.assets);
    const take = await renderDevice(confined.project, {
      seconds: 0.1,
      notes: [{ note: 60, velocity: 99, start: 0, duration: 0.08 }],
    });
    assert.ok(take.stats.peak > 0.1);
  }));

test('a top-level return works as well as export default, and console output comes back', async () => {
  const result = await runConfinedDevice(
    `import { createEffect, svf } from '@shamanicarts/manifold';
const fx = createEffect({ id: 'plain', name: 'Plain' });
const filter = fx.add('filter', svf, { cutoff: 900 });
fx.chain(fx.inputs.audio, filter, fx.outputs.audio);
console.log('nodes', 1);
return fx;`,
    { typescript: false },
  );
  assert.equal(result.ok, true, JSON.stringify(result.error));
  assert.deepEqual(result.logs, ['nodes 1']);
  const take = await renderDevice(result.project, { seconds: 0.3, input: 'saw' });
  assert.equal(take.stats.silent, false);
});

test('sandbox probes fail cleanly with structured diagnostics instead of escaping', async () => {
  const probes = {
    process: ['process.exit(1)', 'ReferenceError'],
    fetch: ["await fetch('https://example.com')", 'ReferenceError'],
    eval: ["eval('1+1')", 'ReferenceError'],
    proxy: ['new Proxy({}, {})', 'ReferenceError'],
    window: ['window.document.cookie', 'ReferenceError'],
    timers: ['setTimeout(() => {}, 1)', 'ReferenceError'],
    fs: ["import { readFileSync } from 'node:fs';\nexport default readFileSync('/etc/passwd');", 'UnsupportedImport'],
  };
  for (const [name, [source, kind]] of Object.entries(probes)) {
    const result = await runConfinedDevice(source);
    assert.equal(result.ok, false, name);
    assert.equal(result.valid, false, name);
    assert.equal(result.error.kind, kind, `${name}: ${result.error.message}`);
    assert.equal(typeof result.error.message, 'string');
    assert.equal(result.error.location.line, 1, name);
  }

  const started = performance.now();
  const loop = await runConfinedDevice('while (true) {}', { timeoutMs: 250 });
  assert.equal(loop.ok, false);
  assert.equal(loop.error.kind, 'TimeoutExceeded');
  assert.ok(performance.now() - started < 5000, 'an infinite loop is cut off');

  const syntax = await runConfinedDevice('const fx = createEffect({ id: "x" };\nexport default fx;');
  assert.equal(syntax.ok, false);
  assert.match(syntax.error.kind, /ParseError|SyntaxError/);
  assert.deepEqual(syntax.error.location, { line: 1, column: 36 });
  assert.match(syntax.error.message, /\n {4}\| {36}\^/, 'message carries the source caret');

  const notDevice = await runConfinedDevice('export default 42;');
  assert.equal(notDevice.ok, false);
  assert.equal(notDevice.error.kind, 'NoDevice');
});

test('a misspelled parameter returns Manifold suggestions at the author line', async () => {
  const result = await runConfinedDevice(POLY_TS.replace('cutoff: tone.cutoff', 'cutof: 1200'));
  assert.equal(result.ok, false);
  assert.equal(result.error.kind, 'GraphContractError');
  assert.deepEqual(result.error.suggestions, ['cutoff']);
  assert.match(result.error.message, /Did you mean "cutoff"/);
  assert.deepEqual(result.error.location, { line: 13, column: 16 });
});

const SEQUENCER_BUNDLE = `var ManifoldProject = (() => {
  function makeController(host, initial: { signal: unknown }) {
    const doc = structuredClone(initial);
    const pattern: number[] = [220, 440, 330, 880, 550];
    let step = 0;
    const history: number[] = [];
    const next = () => pattern[step++ % pattern.length] * (1 + history.length / 10);
    return {
      toProject() { return doc; },
      async step() {
        const value = next();
        history.push(value);
        if (!(await host.setParameter({ nodeId: 1, id: 'cutoff', value }))) throw new Error('rejected');
        return value;
      },
    };
  }
  return {
    createProject(host) { return makeController(host, { signal: { nodes: [] } }); },
    restoreProject(host, saved) { return makeController(host, saved); },
  };
})();`;

test('a confined controller saves its live closures to bytes and resumes identically', async () => {
  const straight = await createConfinedControllerSession(SEQUENCER_BUNDLE);
  assert.equal(straight.ok, true, JSON.stringify(straight.error));
  const expected = [];
  for (let i = 0; i < 6; i++) expected.push((await straight.session.call('step')).value);

  const first = await createConfinedControllerSession(SEQUENCER_BUNDLE);
  const before = [];
  for (let i = 0; i < 3; i++) before.push((await first.session.call('step')).value);
  const bytes = await first.session.save();
  assert.ok(bytes instanceof Uint8Array);

  const resumed = await restoreConfinedControllerSession(bytes);
  assert.equal(resumed.ok, true, JSON.stringify(resumed.error));
  const after = [];
  for (let i = 0; i < 3; i++) after.push((await resumed.session.call('step')).value);

  assert.deepEqual([...before, ...after], expected);
  assert.deepEqual(
    resumed.session.host.commands.map((command) => command.payload.value),
    after,
    'the restored controller drives the new host',
  );
  const missing = await resumed.session.call('noSuchMethod');
  assert.equal(missing.ok, false);
});

test('confined controllers can encode Float32Array and array PCM via host.encodePcmBase64', async () => {
  const bundle = `var ManifoldProject = {
    createProject(host) {
      return {
        toProject() { return { signal: { nodes: [] } }; },
        bake() {
          return {
            typed: host.encodePcmBase64(new Float32Array([0.25, -0.5, 0.75, -1])),
            plain: host.encodePcmBase64([0.25, -0.5, 0.75, -1]),
          };
        },
        bad() { return host.encodePcmBase64(new Float32Array([Number.NaN])); },
      };
    },
  };`;
  const started = await createConfinedControllerSession(bundle);
  assert.equal(started.ok, true, JSON.stringify(started.error));
  const baked = await started.session.call('bake');
  assert.equal(baked.ok, true, JSON.stringify(baked.error));
  assert.equal(baked.value.typed, baked.value.plain);
  const decoded = new Float32Array(
    Buffer.from(baked.value.typed, 'base64').buffer,
    Buffer.from(baked.value.typed, 'base64').byteOffset,
    4,
  );
  assert.deepEqual(Array.from(decoded), [0.25, -0.5, 0.75, -1]);
  const rejected = await started.session.call('bad');
  assert.equal(rejected.ok, false);
});

test('manifold inspect and render --confined validate and render a .ts device end to end', () =>
  withScratch((scratch) => {
    const file = join(scratch, 'poly.ts');
    writeFileSync(file, POLY_TS);
    const inspected = JSON.parse(
      execFileSync('node', [CLI, 'inspect', file, '--confined', '--json'], { encoding: 'utf8' }),
    );
    assert.equal(inspected.ok, true);
    assert.equal(inspected.confined, true);
    assert.deepEqual(
      inspected.controls.map((control) => control.path),
      ['/cutoff', '/bloom'],
    );
    assert.equal(inspected.presets[0].name, 'Dark');

    const rendered = JSON.parse(
      execFileSync('node', [CLI, 'render', file, '--confined', '--input', 'chord', '--json'], {
        encoding: 'utf8',
      }),
    );
    assert.equal(rendered.ok, true);
    assert.equal(rendered.confined, true);
    assert.equal(rendered.stats.silent, false);
    assert.equal(rendered.stats.nanCount, 0);

    const bad = join(scratch, 'bad.ts');
    writeFileSync(bad, POLY_TS.replace('cutoff: tone.cutoff', 'cutof: 1200'));
    let failure;
    try {
      execFileSync('node', [CLI, 'inspect', bad, '--confined', '--json'], { stdio: 'pipe' });
    } catch (error) {
      failure = JSON.parse(error.stdout.toString());
    }
    assert.equal(failure?.ok, false);
    assert.deepEqual(failure.error.suggestions, ['cutoff']);
    assert.deepEqual(failure.error.details.location, { line: 13, column: 16 });
  }));
