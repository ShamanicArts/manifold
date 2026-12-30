import { instantiateManifoldEngine } from '../../packages/manifold/wasm-bridge.js';
import {
  PACK_MANIFEST,
  packNodeConfig,
  resolvePackTypeId,
} from '../../packages/manifold/pack-manifest.js';
import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { PORT_CATALOG } from 'manifold/catalog';
import { LiveProjectRuntime, evaluateProjectSource } from 'manifold/live-project';

// A pitch stage: a test tone through the phase vocoder, dry until mixed in.
const source = (
  fftOrder = 9,
) => `import { createDevice, audio, oscillator, phaseVocoder } from 'manifold';

const device = createDevice({ id: 'pitch-stage', name: 'Pitch stage' });
device.output('audio', audio.stereo);

const tone = device.add('tone', oscillator);
tone.configure({ waveform: 0, frequency: 440, level: 0.4 });
const spectral = device.add('spectral', phaseVocoder);
spectral.configure({ mode: 0, fftOrder: ${fftOrder} });

device.control('pitch', spectral.parameters.pitchSemitones, { label: 'Pitch', min: -24, max: 24, default: 12 });
device.control('mix', spectral.parameters.wetMix, { label: 'Mix', min: 0, max: 1, default: 0 });

device.connect(tone.outputs.out, spectral.inputs.audio);
device.connect(spectral.outputs.out, device.outputs.audio);

export default device;
`;

test('a phase vocoder Device validates its FFT order and changes running Wasm audio', async () => {
  assert.throws(
    () => evaluateProjectSource(source(10.5)),
    (err) =>
      err?.code === 'invalid-parameter' && /phase-vocoder\.fftOrder/.test(err?.message ?? ''),
  );
  const wasm = readFileSync(
    new URL('../../packages/manifold/runtime/manifold.wasm', import.meta.url),
  );
  const spectralPack = readFileSync(PACK_MANIFEST['manifold-spectral'].url);
  const { engine, bridge } = await instantiateManifoldEngine(wasm, [spectralPack]);
  const host = {
    ready: true,
    setParameter: (edit) =>
      engine.manifold_set_node_parameter(edit.nodeId, edit.id, edit.value) === 1,
  };
  const runtime = new LiveProjectRuntime(host, source());
  const { signal } = runtime.project;
  assert.equal(engine.manifold_graph_begin(signal.nodes.length, signal.connections.length), 1);
  for (const node of signal.nodes) {
    const packType = resolvePackTypeId(node.type);
    if (packType) {
      assert.equal(
        bridge.addCustomNode(node.id, packType, packNodeConfig(node, signal.initialParameters)),
        true,
      );
    } else {
      assert.equal(
        engine.manifold_graph_node(node.id, PORT_CATALOG[node.type].code, node.a ?? 0, node.b ?? 0),
        1,
      );
    }
  }
  for (const edge of signal.connections)
    assert.equal(
      engine.manifold_graph_edge_ports(edge.from, edge.outputPort ?? 0, edge.to, edge.inputPort),
      1,
    );
  const postPrepare = [];
  for (const entry of signal.initialParameters) {
    if (engine.manifold_graph_initial_parameter(entry.nodeId, entry.id, entry.value) !== 1)
      postPrepare.push(entry);
  }
  // A Device declares its buses; the output is bound to the processor feeding it.
  const io = new TextEncoder().encode(JSON.stringify(signal.io));
  assert.equal(engine.manifold_graph_io_begin(io.length), 1);
  new Uint8Array(engine.memory.buffer, engine.manifold_graph_io_ptr(), io.length).set(io);
  assert.equal(engine.manifold_graph_io_commit(), 1);
  assert.equal(engine.manifold_prepare(48_000, 128), 1);
  for (const entry of postPrepare)
    assert.equal(engine.manifold_set_node_parameter(entry.nodeId, entry.id, entry.value), 1);
  const process = () => {
    const output = new Float32Array(128 * 16);
    for (let block = 0; block < 64; block++) {
      assert.equal(engine.manifold_process(128), 1);
      if (block >= 48)
        output.set(
          new Float32Array(engine.memory.buffer, engine.manifold_output_ptr(), 128),
          (block - 48) * 128,
        );
    }
    return output;
  };
  const dry = process();
  assert.ok(
    dry.some((sample) => Math.abs(sample) > 0.01),
    'the dry tone sounds',
  );
  await runtime.request({ operation: 'parameter.set', path: '/mix', value: 1 });
  const wet = process();
  assert.ok(wet.every(Number.isFinite));
  assert.ok(wet.some((sample) => Math.abs(sample) > 0.01));
  assert.ok(
    wet.some((sample, index) => Math.abs(sample - dry[index]) > 0.02),
    'mixing in the pitched signal changes the sound',
  );
});
