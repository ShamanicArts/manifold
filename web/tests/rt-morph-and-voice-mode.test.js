import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import test from 'node:test';
import { fileURLToPath } from 'node:url';

import { createInstrument, adsr, oscillator } from '../../packages/manifold/index.js';
import { lowerDevice } from '../../packages/manifold/device.js';
import { PORT_CATALOG } from '../../packages/manifold/catalog.generated.js';
import {
  GRAPH_CMD,
  NODE_RESOURCE,
  decodeMorphMeters,
  encodeMorphBankPayload,
  instantiateManifoldEngine,
  sendNodeCommand,
  uploadNodeResource,
} from '../../packages/manifold/wasm-bridge.js';

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../..');
const CORE_WASM = path.join(ROOT, 'packages/manifold/runtime/manifold.wasm');

test('device.poly forwards voiceMode ("Poly" | "Mono" | "Legato") to voice-allocator', () => {
  const synth = createInstrument({ id: 'mono-legato-synth', name: 'MonoLegatoSynth' });
  const voices = synth.poly(
    4,
    (v) => {
      const osc = v.add('osc', oscillator, { waveform: 'Saw' });
      const env = v.add('env', adsr, { attack: 0.01, decay: 0.1, sustain: 0.7, release: 0.2 });
      v.connect(v.inputs.pitch, osc.inputs.frequency);
      v.connect(v.inputs.gate, env.inputs.gate);
      v.connect(osc, env, v.outputs.audio);
      v.level(env.outputs.level);
    },
    { voiceMode: 'Legato' },
  );
  synth.connect(synth.inputs.midi, voices.inputs.midi);
  synth.connect(voices.outputs.audio, synth.outputs.audio);

  assert.ok(voices.controls.voiceMode, 'expected voices.controls.voiceMode to be exposed');
  synth.control('voiceMode', voices.controls.voiceMode);

  const lowered = lowerDevice(synth);
  const allocNode = lowered.project.signal.nodes.find((n) => n.type === 'voice-allocator');
  assert.ok(allocNode, 'expected voice-allocator node');
  const voiceModeParam = lowered.project.signal.initialParameters.find(
    (p) => p.nodeId === allocNode.id && p.id === 3,
  );
  assert.ok(voiceModeParam, 'expected voiceMode parameter id 3');
  assert.equal(voiceModeParam.value, 2, 'Legato maps to voiceMode = 2');
  const voiceModeEndpoint = lowered.project.endpoints.find((ep) => ep.path === '/voiceMode');
  assert.ok(voiceModeEndpoint, 'expected /voiceMode host endpoint');
  assert.equal(voiceModeEndpoint.nodeId, allocNode.id);
  assert.equal(voiceModeEndpoint.id, 3);
});

test('RT MorphBank in manifold.wasm morphs via 2 bound floats with silent pre-warm and locks', async () => {
  const wasmBytes = fs.readFileSync(CORE_WASM);
  const { engine } = await instantiateManifoldEngine(wasmBytes);

  // Graph: InputRaw(1) -> Gain(4) -> Output(5);
  //        ControlValue(2 = morphX), ControlValue(3 = morphY), ControlValue(6 = unlocked CV).
  assert.equal(engine.manifold_graph_begin(6, 2), 1);
  assert.equal(engine.manifold_graph_node(1, PORT_CATALOG['input.raw'].code, 0, 0), 1);
  assert.equal(engine.manifold_graph_node(2, PORT_CATALOG['control-value'].code, 0, 0), 1);
  assert.equal(engine.manifold_graph_node(3, PORT_CATALOG['control-value'].code, 0, 0), 1);
  assert.equal(engine.manifold_graph_node(4, PORT_CATALOG.gain.code, 0, 0), 1);
  assert.equal(engine.manifold_graph_node(5, PORT_CATALOG.output.code, 0, 0), 1);
  assert.equal(engine.manifold_graph_node(6, PORT_CATALOG['control-value'].code, 0, 0), 1);

  assert.equal(engine.manifold_graph_edge_ports(1, 0, 4, 0), 1);
  assert.equal(engine.manifold_graph_edge_ports(4, 0, 5, 0), 1);
  assert.equal(engine.manifold_prepare(48_000, 128), 1);

  assert.equal(engine.manifold_set_node_parameter(4, 0, 0), 1);
  assert.equal(engine.manifold_set_node_parameter(6, 0, 0.2), 1);

  const encoded = encodeMorphBankPayload({
    mode: 'voronoi',
    smoothingMs: 0,
    prewarm: true,
    axes: {
      x: { nodeId: 2, paramId: 0, min: 0, max: 1 },
      y: { nodeId: 3, paramId: 0, min: 0, max: 1 },
    },
    sites: [
      { id: 'dry', x: 0, y: 0.5 },
      { id: 'wet', x: 1, y: 0.5 },
    ],
    params: [
      { nodeId: 4, paramId: 0, min: 0, max: 1, initial: 0, siteValues: [0, 1] },
      { nodeId: 6, paramId: 0, min: 0, max: 1, initial: 0.2, siteValues: [0.2, 0.9] },
    ],
  });
  assert.equal(
    uploadNodeResource(engine, 0, {
      slot: 0,
      kind: NODE_RESOURCE.MORPH_BANK,
      meta: encoded.meta,
      data: encoded.data,
    }),
    true,
  );

  // Fill input with DC 1.0 and step morphX to 1.0 (only 2 floats updated!).
  const fillInput = () => {
    const inPtr = engine.manifold_input_ptr();
    new Float32Array(engine.memory.buffer, inPtr, 256).fill(1.0);
  };
  const readOutLast = () => {
    const outPtr = engine.manifold_output_ptr();
    return new Float32Array(engine.memory.buffer, outPtr, 128)[127];
  };

  assert.equal(engine.manifold_set_node_parameter(2, 0, 1.0), 1);
  assert.equal(engine.manifold_set_node_parameter(3, 0, 0.5), 1);

  // Block 1: silent pre-warm wakes Gain at <= 2e-5 (no pop!), while unlocked CV jumps to 0.9.
  fillInput();
  assert.equal(engine.manifold_process(128), 1);
  const out1 = readOutLast();
  assert.ok(out1 > 0 && out1 <= 3e-5, `expected silent pre-warm audio <= 3e-5, got ${out1}`);
  assert.ok(Math.abs(engine.manifold_get_node_meter(6, 0) - 0.9) < 1e-4);

  // Run 50 blocks (~133 ms): Gain fades in cleanly along C² to 1.0.
  for (let i = 0; i < 50; i++) {
    fillInput();
    assert.equal(engine.manifold_process(128), 1);
  }
  const outWet = readOutLast();
  assert.ok(Math.abs(outWet - 1.0) < 0.02, `expected full wet audio ~1.0, got ${outWet}`);

  // NodeId(0) meters expose exact Voronoi weights & active mask.
  const meters = Array.from({ length: 22 }, (_, band) => engine.manifold_get_node_meter(0, band));
  const decoded = decodeMorphMeters(meters, ['dry', 'wet']);
  assert.equal(decoded.active, true);
  assert.equal(decoded.siteCount, 2);
  assert.ok(Math.abs(decoded.weights[1] - 1.0) < 1e-4);

  // Lock gain (node 4), swap site coords in place -> locked gain stays ~1.0 while unlocked CV moves to 0.2!
  assert.equal(sendNodeCommand(engine, 0, GRAPH_CMD.MORPH_SET_LOCK, [4, 0, 1]), true);
  assert.equal(sendNodeCommand(engine, 0, GRAPH_CMD.MORPH_MOVE_SITE, [1, 0, 0.5]), true);
  assert.equal(sendNodeCommand(engine, 0, GRAPH_CMD.MORPH_MOVE_SITE, [0, 1, 0.5]), true);
  for (let i = 0; i < 10; i++) {
    fillInput();
    assert.equal(engine.manifold_process(128), 1);
  }
  assert.ok(Math.abs(readOutLast() - 1.0) < 0.02, 'locked gain stayed ~1.0');
  assert.ok(
    Math.abs(engine.manifold_get_node_meter(6, 0) - 0.2) < 1e-4,
    'unlocked CV moved to site 0 value 0.2',
  );

  // Clear bank -> inactive.
  assert.equal(sendNodeCommand(engine, 0, GRAPH_CMD.MORPH_CLEAR, []), true);
  assert.equal(engine.manifold_get_node_meter(0, 21), 0);
});

test('RT MorphBank Wasm supports log-scale blending and gate-aware discrete pre-switch', async () => {
  const { MORPH_PARAM_FLAG } = await import('../../packages/manifold/wasm-bridge.js');
  const wasmBytes = fs.readFileSync(CORE_WASM);
  const { engine } = await instantiateManifoldEngine(wasmBytes);

  // 1: input-raw, 2: morphX CV, 3: morphY CV, 4: gate Gain, 5: discrete CV, 6: log cutoff CV, 7: output
  assert.equal(engine.manifold_graph_begin(7, 2), 1);
  assert.equal(engine.manifold_graph_node(1, PORT_CATALOG['input.raw'].code, 0, 0), 1);
  assert.equal(engine.manifold_graph_node(2, PORT_CATALOG['control-value'].code, 0, 0), 1);
  assert.equal(engine.manifold_graph_node(3, PORT_CATALOG['control-value'].code, 0, 0), 1);
  assert.equal(engine.manifold_graph_node(4, PORT_CATALOG.gain.code, 0, 0), 1);
  assert.equal(engine.manifold_graph_node(5, PORT_CATALOG['control-value'].code, 0, 0), 1);
  assert.equal(engine.manifold_graph_node(6, PORT_CATALOG['control-value'].code, 0, 0), 1);
  assert.equal(engine.manifold_graph_node(7, PORT_CATALOG.output.code, 0, 0), 1);
  assert.equal(engine.manifold_graph_edge_ports(1, 0, 4, 0), 1);
  assert.equal(engine.manifold_graph_edge_ports(4, 0, 7, 0), 1);
  assert.equal(engine.manifold_prepare(48_000, 128), 1);

  assert.equal(engine.manifold_set_node_parameter(4, 0, 0), 1);
  assert.equal(engine.manifold_set_node_parameter(5, 0, 0), 1);
  assert.equal(engine.manifold_set_node_parameter(6, 0, 100), 1);

  const encoded = encodeMorphBankPayload({
    mode: 'voronoi',
    smoothingMs: 0,
    prewarm: true,
    axes: {
      x: { nodeId: 2, paramId: 0, min: 0, max: 1 },
      y: { nodeId: 3, paramId: 0, min: 0, max: 1 },
    },
    sites: [
      { id: 'low', x: 0, y: 0.5 },
      { id: 'high', x: 1, y: 0.5 },
    ],
    params: [
      { nodeId: 4, paramId: 0, min: 0, max: 1, initial: 0, siteValues: [0, 1] },
      {
        nodeId: 5,
        paramId: 0,
        discrete: true,
        gateParamIndex: 0,
        min: 0,
        max: 4,
        initial: 0,
        siteValues: [0, 3],
      },
      {
        nodeId: 6,
        paramId: 0,
        scale: 'log',
        min: 20,
        max: 20000,
        initial: 100,
        siteValues: [100, 10000],
      },
    ],
  });

  // Confirm encoded flags carry GATE_SHIFT and LOG bits cleanly.
  const discFlags = encoded.data[4 + 8 + 2];
  const logFlags = encoded.data[4 + 16 + 2];
  assert.ok((discFlags & MORPH_PARAM_FLAG.DISCRETE) !== 0);
  assert.equal((discFlags & MORPH_PARAM_FLAG.GATE_MASK) >> MORPH_PARAM_FLAG.GATE_SHIFT, 1);
  assert.ok((logFlags & MORPH_PARAM_FLAG.LOG) !== 0);

  assert.equal(
    uploadNodeResource(engine, 0, {
      slot: 0,
      kind: NODE_RESOURCE.MORPH_BANK,
      meta: encoded.meta,
      data: encoded.data,
    }),
    true,
  );

  // Move to x = 0.51 (below normal 53% ridge): gate wakes at PREWARMING -> discrete pre-switches to 3!
  assert.equal(engine.manifold_set_node_parameter(2, 0, 0.51), 1);
  assert.equal(engine.manifold_process(128), 1);
  assert.equal(engine.manifold_get_node_meter(5, 0), 3);

  // Move to exact midpoint x = 0.50 -> geometric mean sqrt(100 * 10000) = 1000 Hz!
  assert.equal(engine.manifold_set_node_parameter(2, 0, 0.5), 1);
  assert.equal(engine.manifold_process(128), 1);
  const midHz = engine.manifold_get_node_meter(6, 0);
  assert.ok(Math.abs(midHz - 1000) < 15, `expected geometric midpoint ~1000 Hz, got ${midHz}`);
});
