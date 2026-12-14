// A/B benchmark: native Node ESM vs PsychoScript-confined Device authoring.
//
//   node scripts/bench-confined.mjs [--iterations 50]
//
// Cold numbers run each case in a fresh Node process (library imports included); warm numbers
// repeat in one process. Device files are written under web/ so `@shamanicarts/manifold`
// resolves for the native imports, and removed afterwards.
import { execFileSync } from 'node:child_process';
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const RUNNER = new URL('../packages/manifold/confined-runner.js', import.meta.url).href;
const SELF = fileURLToPath(import.meta.url);

const FX_JS = `import { createEffect, svf, distortion } from '@shamanicarts/manifold';
const fx = createEffect({ id: 'bench-fx', name: 'Bench FX' });
const drive = fx.add('drive', distortion, { drive: 4 });
const filter = fx.add('filter', svf, { cutoff: 1800, resonance: 0.4 });
fx.chain(fx.inputs.audio, drive, filter, fx.outputs.audio);
fx.expose('Tone', { drive: drive.parameters.drive, cutoff: filter.parameters.cutoff });
export default fx;
`;

const POLY_JS = `import { createInstrument, extendedOscillator, modulatedSvf, adsr, reverb } from '@shamanicarts/manifold';
const synth = createInstrument({ id: 'bench-poly', name: 'Bench Poly' });
const voices = synth.poly(6, (voice) => {
  const osc = voice.add(extendedOscillator, { waveform: 'supersaw', unisonVoices: 3, level: 0.75 });
  const filt = voice.add(modulatedSvf, { mode: 'lowpass', cutoff: 2200, resonance: 0.3 });
  const amp = voice.add(adsr, { attack: 0.01, decay: 0.2, sustain: 0.7, release: 0.3 });
  voice.connect(voice.inputs.pitch, osc.inputs.frequency);
  voice.connect(voice.inputs.gate, amp.inputs.gate);
  voice.level(amp.outputs.level);
  voice.chain(osc, filt, amp, voice.outputs.audio);
  voice.expose('Voice', { cutoff: filt.parameters.cutoff });
});
synth.chain(synth.inputs.midi, voices, synth.add(reverb, { mix: 0.2 }), synth.outputs.audio);
synth.expose('Synth', { cutoff: voices.controls.cutoff });
synth.macro('bloom', [[voices.controls.cutoff, 300, 9000]], { default: 0.3 });
export default synth;
`;

// Erasable TypeScript twin: an interface, annotations and a cast.
const toTs = (source) =>
  'interface BenchShape { readonly id: string }\nconst shape: BenchShape = { id: "ts" };\n' +
  source.replace(/export default (\w+);/, 'export default ($1 as typeof $1);');

const SEQUENCER = `var ManifoldProject = (() => {
  function makeController(host, initial) {
    const doc = structuredClone(initial);
    const pattern = [220, 440, 330, 880, 550];
    let step = 0;
    const history = [];
    return {
      toProject() { return doc; },
      async step() {
        const value = pattern[step++ % pattern.length] * (1 + history.length / 10);
        history.push(value);
        await host.setParameter({ nodeId: 1, id: 'cutoff', value });
        return value;
      },
    };
  }
  return {
    createProject(host) { return makeController(host, { signal: { nodes: [] } }); },
    restoreProject(host, saved) { return makeController(host, saved); },
  };
})();`;

// ---- child mode: one cold measurement --------------------------------------------------
if (process.argv[2] === '--child') {
  const [, , , mode, file] = process.argv;
  const started = performance.now();
  let nodes;
  if (mode === 'native') {
    const module = await import(pathToFileURL(file).href);
    nodes = JSON.parse(module.default.toProjectJson()).signal.nodes.length;
  } else {
    const { readFileSync } = await import('node:fs');
    const { runConfinedDevice } = await import(RUNNER);
    const result = await runConfinedDevice(readFileSync(file, 'utf8'), {
      typescript: file.endsWith('.ts'),
    });
    if (!result.ok) throw new Error(result.error.message);
    nodes = result.project.signal.nodes.length;
  }
  console.log(JSON.stringify({ ms: performance.now() - started, nodes }));
  process.exit(0);
}

// ---- parent ----------------------------------------------------------------------------
const iterationsFlag = process.argv.indexOf('--iterations');
const ITERATIONS = iterationsFlag > 0 ? Number(process.argv[iterationsFlag + 1]) : 50;
const COLD_REPEATS = 5;

const median = (values) => {
  const sorted = [...values].sort((a, b) => a - b);
  return sorted[Math.floor(sorted.length / 2)];
};
const p95 = (values) => {
  const sorted = [...values].sort((a, b) => a - b);
  return sorted[Math.min(sorted.length - 1, Math.ceil(sorted.length * 0.95) - 1)];
};
const ms = (value) => `${value.toFixed(1)} ms`;

const scratch = mkdtempSync(join(fileURLToPath(new URL('../web/', import.meta.url)), '.tmp-bench-'));
const rows = [];
try {
  const files = {};
  for (const [name, source] of [
    ['fx', FX_JS],
    ['poly', POLY_JS],
  ]) {
    files[`${name}.js`] = join(scratch, `${name}.js`);
    files[`${name}.ts`] = join(scratch, `${name}.ts`);
    writeFileSync(files[`${name}.js`], source);
    writeFileSync(files[`${name}.ts`], toTs(source));
  }

  const { runConfinedDevice, createConfinedControllerSession, restoreConfinedControllerSession } =
    await import(RUNNER);

  // 1. Cold load + lower, fresh process each time.
  for (const device of ['fx', 'poly']) {
    for (const [label, mode, ext] of [
      ['Native ESM (JS)', 'native', 'js'],
      ['Native ESM (TS, Node type stripping)', 'native', 'ts'],
      ['Confined (JS)', 'confined', 'js'],
      ['Confined (erasable TS)', 'confined', 'ts'],
    ]) {
      const samples = [];
      let nodes = 0;
      for (let i = 0; i < COLD_REPEATS; i++) {
        const out = execFileSync(
          process.execPath,
          ['--no-warnings', SELF, '--child', mode, files[`${device}.${ext}`]],
          { encoding: 'utf8' },
        );
        const parsed = JSON.parse(out.trim().split('\n').at(-1));
        samples.push(parsed.ms);
        nodes = parsed.nodes;
      }
      rows.push([`Cold load + lower: ${device} (${nodes} nodes)`, label, ms(median(samples)), '']);
    }
  }

  // 2. Warm repeated compile/run, one process.
  for (const device of ['fx', 'poly']) {
    const nativeSamples = [];
    for (let i = 0; i < ITERATIONS; i++) {
      const started = performance.now();
      const module = await import(`${pathToFileURL(files[`${device}.js`]).href}?warm=${i}`);
      JSON.parse(module.default.toProjectJson());
      nativeSamples.push(performance.now() - started);
    }
    rows.push([
      `Warm compile + lower x${ITERATIONS}: ${device}`,
      'Native ESM (JS)',
      ms(median(nativeSamples)),
      ms(p95(nativeSamples)),
    ]);
    for (const [label, typescript, source] of [
      ['Confined (JS)', false, device === 'fx' ? FX_JS : POLY_JS],
      ['Confined (erasable TS)', true, toTs(device === 'fx' ? FX_JS : POLY_JS)],
    ]) {
      const samples = [];
      for (let i = 0; i < ITERATIONS; i++) {
        const started = performance.now();
        const result = await runConfinedDevice(source, { typescript });
        if (!result.ok) throw new Error(result.error.message);
        samples.push(performance.now() - started);
      }
      rows.push([
        `Warm compile + lower x${ITERATIONS}: ${device}`,
        label,
        ms(median(samples)),
        ms(p95(samples)),
      ]);
    }
  }

  // 3. Stateful controller session: save() + restore().
  const saves = [];
  const restores = [];
  let snapshotBytes = 0;
  for (let i = 0; i < 20; i++) {
    const started = await createConfinedControllerSession(SEQUENCER);
    for (let step = 0; step < 3; step++) await started.session.call('step');
    let t = performance.now();
    const bytes = await started.session.save();
    saves.push(performance.now() - t);
    snapshotBytes = bytes.length;
    t = performance.now();
    const resumed = await restoreConfinedControllerSession(bytes);
    await resumed.session.call('step');
    restores.push(performance.now() - t);
  }
  rows.push(['Controller session save()', 'Confined', ms(median(saves)), ms(p95(saves))]);
  rows.push([
    'Controller session restore() + first call',
    'Confined',
    ms(median(restores)),
    ms(p95(restores)),
  ]);
  rows.push(['Controller snapshot size', 'Confined', `${snapshotBytes} bytes`, '']);

  // 4. Adversarial infinite loop with a 100 ms budget.
  const aborts = [];
  for (let i = 0; i < 5; i++) {
    const started = performance.now();
    const result = await runConfinedDevice('while (true) {}', { timeoutMs: 100 });
    if (result.error?.kind !== 'TimeoutExceeded') throw new Error('loop was not cut off');
    aborts.push(performance.now() - started);
  }
  rows.push([
    'Infinite loop -> TimeoutExceeded (timeoutMs 100, incl. setup)',
    'Confined',
    ms(median(aborts)),
    ms(p95(aborts)),
  ]);
  rows.push(['Infinite loop', 'Native ESM', 'hangs the process (no budget)', '']);
} finally {
  rmSync(scratch, { recursive: true, force: true });
}

console.log(`Node ${process.version}, psychoscript 0.20.0, ${ITERATIONS} warm iterations\n`);
console.log('| Measurement | Runtime | Median | p95 |');
console.log('| --- | --- | --- | --- |');
for (const row of rows) console.log(`| ${row.join(' | ')} |`);
