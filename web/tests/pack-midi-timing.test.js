import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { PORT_CATALOG } from '../../packages/manifold/catalog.generated.js';
import { instantiateManifoldEngine, sendNodeCommand } from '../../packages/manifold/wasm-bridge.js';
const lib = new URL('../../packages/manifold/', import.meta.url);
const core = readFileSync(new URL('runtime/manifold.wasm', lib));
const pack = readFileSync(new URL('runtime/packs/manifold-daw.wasm', lib));
const expected = 24000;
async function firstSound(block, module = pack, host = true) {
  const { engine: e, bridge } = await instantiateManifoldEngine(core, [module]);
  assert.equal(e.manifold_graph_begin(4, 2), 1);
  assert.equal(e.manifold_graph_node(1, PORT_CATALOG['input.raw'].code, 0, 0), 1);
  assert.equal(bridge.addCustomNode(2, 'manifold/midi-clip', {}), true);
  assert.equal(e.manifold_graph_node(3, PORT_CATALOG['voice-synth'].code, 0, 0), 1);
  assert.equal(e.manifold_graph_node(4, PORT_CATALOG.output.code, 0, 0), 1);
  const port = (list, name) => {
    const index = list.findIndex((p) => p.name === name);
    assert.ok(index >= 0);
    return index;
  };
  const synth = PORT_CATALOG['voice-synth'];
  assert.equal(
    e.manifold_graph_edge_ports(
      2,
      port(PORT_CATALOG['midi-clip'].outputs, 'midi'),
      3,
      port(synth.inputs, 'midi'),
    ),
    1,
  );
  assert.equal(
    e.manifold_graph_edge_ports(
      3,
      port(synth.outputs, 'out'),
      4,
      port(PORT_CATALOG.output.inputs, 'in'),
    ),
    1,
  );
  assert.equal(e.manifold_prepare(48000, block), 1);
  assert.equal(e.manifold_graph_reset_processing(), 1);
  assert.equal(sendNodeCommand(e, 2, 1, [1, 0.125, 64, 100, 1]), true);
  for (let frame = 0; frame < expected + 512; frame += block) {
    if (host) e.manifold_set_transport(1, 120, frame / 24000, 0, 4, 4, 1);
    assert.equal(e.manifold_process(block), 1);
    const output = new Float32Array(e.memory.buffer, e.manifold_output_ptr(), block);
    const first = output.findIndex((x) => Math.abs(x) > 1e-9);
    if (first >= 0) return frame + first;
  }
  throw new Error('No sound');
}

test('timed MIDI from a dynamic clip produces the same sample across callback widths', async () => {
  for (const block of [96, 113, 128, 256])
    assert.equal(await firstSound(block), expected + 1, 'first sine sample for ' + block);
});

test('an absent host clock also retains the exact generated clip offset', async () => {
  for (const block of [96, 113, 128, 256])
    assert.equal(
      await firstSound(block, pack, false),
      expected + 1,
      'first local sample for ' + block,
    );
});

test('a version 1 module without optional timing retains the six-word block-start path', async () => {
  // Supply the same pack without advertising its optional side buffer.
  // Keep the binary size and the original event records unchanged.
  const legacy = Buffer.from(pack);
  const start = legacy.indexOf('manifold_node_midi_out_offsets_ptr');
  assert.ok(start >= 0);
  legacy[start] = '_'.charCodeAt(0);
  assert.equal(await firstSound(128, legacy), Math.floor(expected / 128) * 128 + 1);
});
