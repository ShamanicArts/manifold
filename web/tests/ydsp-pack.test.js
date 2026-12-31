import test from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { createInstrument } from '../../packages/manifold/index.js';
import { PORT_CATALOG } from '../../packages/manifold/catalog.generated.js';
import { renderDevice } from '../../packages/manifold/headless.js';
import {
  instantiateManifoldEngine,
  uploadNodeResource,
  exportNodeResource,
} from '../../packages/manifold/wasm-bridge.js';
import { patchKernelMemoryUnshared } from '../../packages/manifold/wasm-module-imports.js';
import {
  ydsp,
  ydspNodeSpec,
  ydspWasmUrl,
  YDSP_TYPE_ID,
  RESOURCE_YDSP_SOURCE,
  RESOURCE_YDSP_STATUS,
  YDSP_CMD,
  encodeYdspSource,
  decodeYdspStatus,
  compileYdsp,
  readYdspStatus,
  resetYdsp,
  setYdspFastMath,
} from '../../packages/manifold/ydsp.js';
import { lowerDevice } from '../../packages/manifold/graph.js';
import { resolveRequiredPackIds } from '../../packages/manifold/pack-manifest.js';

const REPO_ROOT = fileURLToPath(new URL('../..', import.meta.url));
const CLI_PATH = join(REPO_ROOT, 'packages/manifold/cli.js');

test('ydsp node lowers cleanly inside createInstrument and maps to manifold-ydsp native pack', () => {
  const synth = createInstrument({ id: 'ydsp-test', name: 'YDSP Test' });
  const kernel = synth.add('kernel', ydsp);
  synth.control('p0', kernel.parameters.p0, { label: 'Freq', min: 0, max: 1, default: 0.5 });
  synth.connect(synth.inputs.midi, kernel.inputs.midi);
  synth.connect(kernel, synth.outputs.audio);

  const lowered = lowerDevice(synth);
  const customNode = lowered.project.signal.nodes.find(
    (n) => n.typeId === YDSP_TYPE_ID || n.type === YDSP_TYPE_ID,
  );
  assert.ok(customNode, 'lowered graph contains manifold/ydsp node');
  assert.deepEqual(resolveRequiredPackIds(lowered.project.signal), ['manifold-ydsp']);

  const spec = ydspNodeSpec();
  assert.equal(spec.typeId, 'manifold/ydsp');
  assert.equal(spec.parameters.length, 16);
  assert.deepEqual(
    spec.inputs.map((p) => `${p.name}:${p.signal}`),
    ['audio:audio', 'midi:midi'],
  );
  assert.deepEqual(
    spec.outputs.map((p) => `${p.name}:${p.signal}`),
    ['audio:audio'],
  );
});

test('encodeYdspSource, decodeYdspStatus, and host helpers use the canonical manifold-node-v1 protocol', async () => {
  const src = 'processor P { output stream y; process { y = 0.0; } }';
  const encoded = encodeYdspSource(src);
  assert.equal(encoded.length, src.length);
  assert.equal(encoded[0], 'p'.charCodeAt(0));
  assert.throws(() => encodeYdspSource('a'.repeat(300_000)), /limit/);

  const calls = [];
  const statusJson = JSON.stringify({
    schemaVersion: 1,
    backend: 'yup-dsp-jit',
    generation: 2,
    compileAttempts: 2,
    params: [{ id: 0, name: 'freq', min: 40, max: 2000, default: 440 }],
    meters: [{ index: 0, name: 'level' }],
    lastError: null,
  });
  const statusFloats = Float32Array.from(new TextEncoder().encode(statusJson));

  const mockHost = {
    async uploadResource(target, { slot, kind, data }) {
      calls.push({ op: 'upload', target, slot, kind, len: data.length });
      return true;
    },
    async exportResource(target, { slot, kind, offset }) {
      calls.push({ op: 'export', target, slot, kind, offset });
      return { data: statusFloats };
    },
    async sendCommand(target, op, args) {
      calls.push({ op: 'cmd', target, code: op, args });
      return true;
    },
  };

  await compileYdsp(mockHost, 'kernel', src);
  const status = await readYdspStatus(mockHost, { id: 7 });
  await setYdspFastMath(mockHost, 'kernel', false);
  await resetYdsp(mockHost, 7);

  assert.equal(calls[0].target, 'kernel');
  assert.equal(calls[0].kind, RESOURCE_YDSP_SOURCE);
  assert.equal(calls[1].kind, RESOURCE_YDSP_STATUS);
  assert.equal(status?.generation, 2);
  assert.equal(status?.params[0].name, 'freq');
  assert.deepEqual(calls[2], {
    op: 'cmd',
    target: 'kernel',
    code: YDSP_CMD.SET_FAST_MATH,
    args: [0],
  });
  assert.deepEqual(calls[3], { op: 'cmd', target: 7, code: YDSP_CMD.RESET, args: [] });
  assert.equal(decodeYdspStatus(statusFloats)?.backend, 'yup-dsp-jit');
});

test('manifold export --compile --check auto-selects pack-ydsp for a ydsp Device', () => {
  const dir = mkdtempSync(join(tmpdir(), 'manifold-ydsp-export-'));
  try {
    const devFile = join(dir, 'ydsp-synth.mjs');
    const indexUrl = new URL('../../packages/manifold/index.js', import.meta.url).href;
    const ydspUrl = new URL('../../packages/manifold/ydsp.js', import.meta.url).href;
    writeFileSync(
      devFile,
      `import { createInstrument } from ${JSON.stringify(indexUrl)};\n` +
        `import { ydsp } from ${JSON.stringify(ydspUrl)};\n` +
        `const synth = createInstrument({ id: 'ydsp-cli-check', name: 'YDSP CLI Check' });\n` +
        `const k = synth.add('kernel', ydsp);\n` +
        `synth.control('p0', k.parameters.p0, { label: 'Freq', min: 0, max: 1, default: 0.5 });\n` +
        `synth.connect(synth.inputs.midi, k.inputs.midi);\n` +
        `synth.connect(k, synth.outputs.audio);\n` +
        `export default synth;\n`,
    );
    const out = execFileSync(
      process.execPath,
      [CLI_PATH, 'export', devFile, '--compile', '--check', '--out', join(dir, 'out'), '--json'],
      { cwd: REPO_ROOT, encoding: 'utf8' },
    );
    const summary = JSON.parse(out);
    assert.equal(summary.ok, true);
    assert.deepEqual(summary.packs, ['pack-ydsp']);
    assert.match(summary.cargoCommand, /pack-ydsp/);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test('patchKernelMemoryUnshared clears only the shared memory import flag without corrupting Wasm', () => {
  // Minimal valid Wasm module importing shared env.memory (min=1, max=65536, flags=0x03).
  const sharedMemMod = new Uint8Array([
    0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00, 0x02, 0x12, 0x01, 0x03, 0x65, 0x6e, 0x76, 0x06,
    0x6d, 0x65, 0x6d, 0x6f, 0x72, 0x79, 0x02, 0x03, 0x01, 0x80, 0x80, 0x04,
  ]);
  const patched = patchKernelMemoryUnshared(sharedMemMod);
  assert.equal(patched[23], 0x01, 'shared bit cleared while preserving hasMax');
  assert.equal(sharedMemMod[23], 0x03, 'original buffer untouched');
  const mod = new WebAssembly.Module(patched);
  const inst = new WebAssembly.Instance(mod, {
    env: { memory: new WebAssembly.Memory({ initial: 1, maximum: 64 }) },
  });
  assert.ok(inst);
  assert.match(ydspWasmUrl().href, /manifold-ydsp\.wasm$/);
  assert.match(
    ydspWasmUrl({ releaseTag: 'v0.2.70' }).href,
    /releases\/download\/v0\.2\.70\/manifold-ydsp\.wasm$/,
  );
});

test('live manifold-ydsp.wasm executes call_indirect YDSP JIT compilation, modulation, and error recovery', async (t) => {
  const ydspPath = fileURLToPath(ydspWasmUrl());
  if (!existsSync(ydspPath)) {
    t.skip('opt-in manifold-ydsp.wasm not built locally (run ./scripts/build-ydsp-wasm.sh)');
    return;
  }

  const KIND_CODES = Object.fromEntries(
    Object.entries(PORT_CATALOG).map(([id, spec]) => [id, spec.code]),
  );
  const estimateHz = (samples, sr) => {
    const xs = [];
    for (let i = 1; i < samples.length; i++) {
      const a = samples[i - 1];
      const b = samples[i];
      if (a <= 0 && b > 0) xs.push(i - 1 + -a / (b - a));
    }
    assert.ok(xs.length >= 4, `expected >=4 rising crossings, got ${xs.length}`);
    return (sr * (xs.length - 1)) / (xs[xs.length - 1] - xs[0]);
  };

  const coreBytes = readFileSync(join(REPO_ROOT, 'packages/manifold/runtime/manifold.wasm'));
  const ydspBytes = readFileSync(ydspPath);
  const { engine, bridge } = await instantiateManifoldEngine(coreBytes, [ydspBytes]);

  const synth = createInstrument({ id: 'ydsp-wasm-test', name: 'YDSP Wasm Test' });
  const k = synth.add('kernel', ydsp);
  synth.control('p0', k.parameters.p0, { label: 'Freq', min: 0, max: 1, default: 0.5 });
  synth.connect(synth.inputs.midi, k.inputs.midi);
  synth.connect(k, synth.outputs.audio);
  const { project } = lowerDevice(synth);
  const graph = project.signal;

  assert.equal(engine.manifold_graph_begin(graph.nodes.length, graph.connections.length, 0), 1);
  for (const n of graph.nodes) {
    if (n.customSpec || bridge.hasExternalType(n.type)) {
      assert.equal(bridge.addCustomNode(n.id, n.type, n.config ?? {}), true);
    } else {
      assert.equal(engine.manifold_graph_node(n.id, KIND_CODES[n.type], n.a ?? 0, n.b ?? 0), 1);
    }
  }
  for (const c of graph.connections) {
    assert.equal(engine.manifold_graph_edge_ports(c.from, c.outputPort ?? 0, c.to, c.inputPort), 1);
  }
  if (graph.io) {
    const ioBytes = new TextEncoder().encode(JSON.stringify(graph.io));
    assert.equal(engine.manifold_graph_io_begin(ioBytes.length), 1);
    new Uint8Array(engine.memory.buffer, engine.manifold_graph_io_ptr(), ioBytes.length).set(
      ioBytes,
    );
    assert.equal(engine.manifold_graph_io_commit(), 1);
  }
  assert.equal(engine.manifold_prepare(48000, 2048), 1);
  const nodeId = graph.nodes.find((n) => n.type === YDSP_TYPE_ID).id;

  const LIVE_OSC = `
processor LiveOsc {
    output stream outL, outR;
    input parameter float freq = 440.0 [[ name: "Freq", min: 200.0, max: 1000.0, unit: "Hz" ]];
    input parameter float gain = 0.5 [[ name: "Gain", min: 0.0, max: 1.0 ]];
    output parameter float level;
    state float phase [[ role: "persistent" ]];

    process {
        float s = sin (phase * 2.0 * pi) * gain;
        outL = s;
        outR = s;
        level = abs (s);
        phase = phase + freq * samplePeriod;
        if (phase >= 1.0) { phase = phase - 1.0; }
    }
}

graph Main {
    output stream outL, outR;
    output parameter float level;
    input parameter float freq = 440.0 [[ name: "Freq", min: 200.0, max: 1000.0, unit: "Hz" ]];
    input parameter float gain = 0.5 [[ name: "Gain", min: 0.0, max: 1.0 ]];

    node osc = LiveOsc;
    connection {
        freq -> osc.freq;
        gain -> osc.gain;
        osc.outL -> outL;
        osc.outR -> outR;
        osc.level -> level;
    }
}
`;

  assert.equal(
    uploadNodeResource(engine, nodeId, {
      slot: 0,
      kind: RESOURCE_YDSP_SOURCE,
      data: encodeYdspSource(LIVE_OSC),
    }),
    true,
  );
  const exp = exportNodeResource(engine, nodeId, {
    slot: 0,
    kind: RESOURCE_YDSP_STATUS,
    maxMeta: 4,
    maxData: 8192,
  });
  const status = decodeYdspStatus(exp?.data);
  assert.equal(status?.backend, 'yup-dsp-jit-wasm');
  assert.equal(status?.generation, 1);
  assert.equal(status?.params[0]?.name, 'freq');
  assert.equal(status?.lastError, null);

  const renderBlocks = (nBlocks) => {
    const out = new Float32Array(nBlocks * 128);
    for (let b = 0; b < nBlocks; b++) {
      engine.manifold_process(128);
      out.set(new Float32Array(engine.memory.buffer, engine.manifold_output_ptr(0), 128), b * 128);
    }
    return out;
  };

  assert.ok(Math.abs(estimateHz(renderBlocks(16), 48000) - 440) < 2);
  assert.equal(engine.manifold_set_node_parameter(nodeId, 0, 0.85), 1);
  assert.ok(Math.abs(estimateHz(renderBlocks(16), 48000) - 880) < 3);

  // Syntax error preserves running 880 Hz kernel and surfaces diagnostic
  uploadNodeResource(engine, nodeId, {
    slot: 0,
    kind: RESOURCE_YDSP_SOURCE,
    data: encodeYdspSource('processor Broken { $$$ }'),
  });
  const errStatus = decodeYdspStatus(
    exportNodeResource(engine, nodeId, {
      slot: 0,
      kind: RESOURCE_YDSP_STATUS,
      maxMeta: 4,
      maxData: 8192,
    })?.data,
  );
  assert.equal(errStatus?.generation, 1);
  assert.ok(errStatus?.lastError && errStatus.lastError.length > 0);
  assert.ok(Math.abs(estimateHz(renderBlocks(16), 48000) - 880) < 3);

  // Headless renderDevice loads manifold-ydsp.wasm directly through { modules: [ydspWasmUrl()] }
  const rendered = await renderDevice(synth, { modules: [ydspWasmUrl()], seconds: 0.1 });
  assert.equal(rendered.channels, 2);
  assert.ok(
    rendered.outputs[0].length > 0 && rendered.outputs[1].length === rendered.outputs[0].length,
  );
});
