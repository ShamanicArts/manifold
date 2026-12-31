import { test } from 'node:test';
import assert from 'node:assert/strict';
import { mountCustomView } from '@shamanicarts/manifold/ui/custom-view';
import { pluginRuntime } from '../src/plugin-runtime.js';

function decodeBase64ToBytes(b64) {
  const binary = atob(b64);
  const out = new Uint8Array(binary.length);
  for (let i = 0; i < binary.length; i++) out[i] = binary.charCodeAt(i);
  return out;
}

test('pluginRuntime supports modulation.*, preset.apply, chunked resource.upload, node.command, and analysis()', async () => {
  const sent = [];
  const device = {
    name: 'Test Synth',
    endpoints: [{ path: '/gain', nodeId: 4, id: 0 }],
    initialParameters: [{ nodeId: 4, id: 0, value: 0.25 }],
    presets: [
      { name: 'Dry', values: { '/gain': 0.25 } },
      { name: 'Modulated', values: { '/gain': 0.5 } },
    ],
    modulation: {
      sources: [{ slot: 0, key: 'lfo1' }],
      routes: [],
    },
  };
  const runtime = pluginRuntime(device, (msg) => sent.push(msg));

  runtime.receive({
    nodes: [{ id: 4, type: 'gain' }],
    connections: [],
    controls: [{ id: 91, nodeId: 4, parameterId: 0, min: 0, max: 2, normalized: 0.125 }],
    modulation: {
      sources: [{ slot: 0, key: 'lfo1' }],
      routes: [{ slot: 0, srcSlot: 0, dstNodeId: 4, dstParamId: 0, amount: 0.5 }],
    },
    modTelemetry: {
      version: 1,
      sourceCount: 1,
      targetCount: 1,
      activeRoutes: 1,
      sourceValues: [0.8],
      targetData: [4, 0, 1.25, 1.25],
    },
    analysis: { rms: 0.42, peak: 0.9, bands: [0.1, 0.2], waveform: [0, 0.5] },
  });

  const snap = runtime.snapshot();
  assert.equal(snap.presets.length, 2);
  assert.equal(snap.presets[1].name, 'Modulated');
  assert.equal(snap.modulation.routes.length, 1);
  assert.equal(snap.modTelemetry.activeRoutes, 1);
  assert.deepEqual(snap.modTelemetry.sourceValues, [0.8]);
  assert.equal(runtime.analysis().rms, 0.42);

  // Verify mountCustomView receives live analysis() through api.analysis().
  const el = { style: {}, replaceChildren() {} };
  let seenRms = null;
  const mounted = await mountCustomView(
    el,
    {
      version: 1,
      role: 'instrument',
      source: `export default function view() {
        return {
          mount(el, api) {
            el.readAnalysis = () => api.analysis();
            return { update() {}, dispose() {} };
          }
        };
      }`,
    },
    runtime,
    { analysis: () => runtime.analysis() },
  );
  seenRms = el.readAnalysis().rms;
  assert.equal(seenRms, 0.42);
  mounted.dispose();

  // 1. Live modulation operations.
  await runtime.request({
    operation: 'modulation.setRoute',
    slot: 1,
    srcSlot: 0,
    dstNodeId: 4,
    dstParamId: 0,
    amount: 0.75,
    bipolar: true,
    stereo: true,
    scale: 'log',
    min: 20,
    max: 20000,
    id: 'lfo1->cutoff',
  });
  await runtime.request({ operation: 'modulation.removeRoute', slot: 1 });
  await runtime.request({ operation: 'modulation.clearRoutes' });
  assert.equal(sent[0].kind, 'mod-set-route');
  assert.equal(sent[0].slot, 1);
  assert.equal(sent[0].scale, 'log');
  assert.equal(sent[0].stereo, true);
  assert.deepEqual(sent[1], { kind: 'mod-remove-route', slot: 1 });
  assert.deepEqual(sent[2], { kind: 'mod-clear-routes' });

  // 2. Factory preset apply.
  sent.length = 0;
  await runtime.request({ operation: 'preset.apply', name: 'Modulated' });
  await runtime.request({ operation: 'preset.apply', index: 0 });
  assert.deepEqual(sent, [
    { kind: 'preset-apply', name: 'Modulated' },
    { kind: 'preset-apply', index: 0 },
  ]);
  await assert.rejects(runtime.request({ operation: 'preset.apply' }));

  // 3. Chunked custom node resource upload (stays under MAX_LINE = 4096 per frame and round-trips exact floats).
  sent.length = 0;
  const wavetable = new Float32Array(2048);
  for (let i = 0; i < wavetable.length; i++) wavetable[i] = Math.sin((i / 2048) * Math.PI * 2);
  await runtime.request({
    operation: 'resource.upload',
    nodeIds: [10, 11],
    slot: 0,
    kind: 1,
    meta: [1, 2048],
    data: wavetable,
  });
  assert.equal(sent[0].kind, 'resource-start');
  assert.deepEqual(sent[0].nodeIds, [10, 11]);
  assert.equal(sent[0].resourceKind, 1);
  assert.equal(sent[0].size, wavetable.byteLength);
  assert.equal(sent[sent.length - 1].kind, 'resource-end');
  const chunks = sent.slice(1, -1);
  assert.ok(chunks.length >= 4, '8192 bytes must split into >= 4 chunks');
  const reassembled = new Uint8Array(wavetable.byteLength);
  let offset = 0;
  for (const frame of sent) {
    const wire = JSON.stringify({ version: 1, ...frame });
    assert.ok(wire.length <= 4096, `IPC line exceeded MAX_LINE: ${wire.length}`);
  }
  for (const chunk of chunks) {
    assert.equal(chunk.kind, 'resource-chunk');
    const bytes = decodeBase64ToBytes(chunk.data);
    reassembled.set(bytes, offset);
    offset += bytes.length;
  }
  assert.equal(offset, wavetable.byteLength);
  const decodedFloats = new Float32Array(reassembled.buffer);
  for (let i = 0; i < wavetable.length; i++) {
    assert.equal(decodedFloats[i], wavetable[i]);
  }

  // Reject non-finite data.
  await assert.rejects(
    runtime.request({
      operation: 'resource.upload',
      nodeIds: [10],
      slot: 0,
      kind: 9,
      meta: [],
      data: [0, Number.NaN],
    }),
  );

  // 4. Generic node command.
  sent.length = 0;
  await runtime.request({
    operation: 'node.command',
    nodeIds: [6, 7],
    op: 2,
    args: [0, 1, 0.5],
  });
  assert.deepEqual(sent, [{ kind: 'node-command', nodeIds: [6, 7], op: 2, args: [0, 1, 0.5] }]);
  await assert.rejects(
    runtime.request({ operation: 'node.command', nodeIds: [], op: 2, args: [] }),
  );
});

test('pluginRuntime exposes nodeMeters(), readMeter(nodeIdOrPath, slot), snapshot().nodeMeters, and custom-view API', async () => {
  const device = {
    name: 'Meter Test',
    endpoints: [{ path: '/gain', nodeId: 4, id: 0 }],
    instances: [{ path: '/loudness', nodeId: 9 }],
    initialParameters: [{ nodeId: 4, id: 0, value: 0.5 }],
  };
  const runtime = pluginRuntime(device, () => {});

  runtime.receive({
    nodes: [
      { id: 4, type: 'gain' },
      { id: 9, type: 'manifold/loudness-meter' },
    ],
    connections: [],
    controls: [{ id: 91, nodeId: 4, parameterId: 0, min: 0, max: 2, normalized: 0.25 }],
    nodeMeters: {
      9: [-14.2, -13.8, -14.5, -1.1, 0.98, 0.4, 0.4, 8.2],
      7: [-3.5, Number.NaN],
    },
  });

  assert.deepEqual(runtime.nodeMeters()['9'], [-14.2, -13.8, -14.5, -1.1, 0.98, 0.4, 0.4, 8.2]);
  assert.deepEqual(runtime.snapshot().nodeMeters, runtime.nodeMeters());
  assert.equal(runtime.readMeter(9), -14.2);
  assert.equal(runtime.readMeter('9', 2), -14.5);
  assert.equal(runtime.readMeter('/loudness', 0), -14.2);
  assert.equal(runtime.readMeter('loudness', 7), 8.2);
  assert.equal(runtime.readMeter(7, 0), -3.5);
  assert.equal(runtime.readMeter(7, 1), null);
  assert.equal(runtime.readMeter(999, 0), null);
  assert.equal(runtime.readMeter('/missing', 0), null);

  // Verify custom-view mount api exposes nodeMeters() and readMeter().
  const el = { style: {}, replaceChildren() {} };
  const mounted = await mountCustomView(
    el,
    {
      version: 1,
      role: 'instrument',
      source: `export default function view() {
        return {
          mount(el, api) {
            el.meters = () => api.nodeMeters();
            el.read = (target, slot) => api.readMeter(target, slot);
            return { update() {}, dispose() {} };
          }
        };
      }`,
    },
    runtime,
  );
  assert.equal(el.read('/loudness', 3), -1.1);
  assert.equal(el.read(7, 0), -3.5);
  assert.equal(el.meters()['9'].length, 8);

  // Verify subsequent snapshot updates nodeMeters and document.instances lookup.
  runtime.receive({
    nodes: [
      { id: 4, type: 'gain' },
      { id: 12, type: 'manifold/limiter' },
    ],
    instances: [{ path: '/master/limiter', nodeId: 12 }],
    connections: [],
    controls: [{ id: 91, nodeId: 4, parameterId: 0, min: 0, max: 2, normalized: 0.25 }],
    nodeMeters: {
      12: [-6.25],
    },
  });
  assert.equal(runtime.readMeter('/master/limiter', 0), -6.25);
  assert.equal(runtime.readMeter('limiter', 0), -6.25);
  assert.equal(runtime.readMeter(9, 0), null);
  assert.equal(el.read('limiter', 0), -6.25);
  assert.deepEqual(runtime.snapshot().nodeMeters, { 12: [-6.25] });
  mounted.dispose();
});

test('pluginRuntime.openHostParameterMenu and CustomViewAPI forward parameter-context-menu IPC', async () => {
  const HOST_SLOT_ID = 0x0100_0004;
  const sent = [];
  const runtime = pluginRuntime(
    {
      name: 'Menu Synth',
      endpoints: [{ path: '/gain', nodeId: 4, id: 0 }],
      initialParameters: [{ nodeId: 4, id: 0, value: 0.5 }],
    },
    (msg) => sent.push(msg),
  );
  // Host has not advertised context-menu support yet -> returns false cleanly so fallback menu can open.
  runtime.receive({
    nodes: [{ id: 4, type: 'gain' }],
    connections: [],
    hostContextMenu: false,
    controls: [{ id: HOST_SLOT_ID, nodeId: 4, parameterId: 0, min: 0, max: 2, normalized: 0.25 }],
  });
  assert.equal(runtime.openHostParameterMenu('/gain', { x: 10, y: 10 }), false);
  assert.equal(sent.length, 0);

  // Host advertises context-menu support -> forwards real HOST_SLOT_BASE parameter ID.
  runtime.receive({
    nodes: [{ id: 4, type: 'gain' }],
    connections: [],
    hostContextMenu: true,
    controls: [{ id: HOST_SLOT_ID, nodeId: 4, parameterId: 0, min: 0, max: 2, normalized: 0.25 }],
  });

  assert.equal(runtime.openHostParameterMenu('/gain', { x: 142.6, y: 88.2 }), true);
  assert.equal(runtime.openHostParameterMenu('gain', { x: 12, y: 34 }), true);
  assert.equal(runtime.openHostParameterMenu('/unknown', { x: 10, y: 10 }), false);
  assert.deepEqual(sent, [
    { kind: 'parameter-context-menu', id: HOST_SLOT_ID, x: 143, y: 88 },
    { kind: 'parameter-context-menu', id: HOST_SLOT_ID, x: 12, y: 34 },
  ]);

  sent.length = 0;
  const el = { style: {}, replaceChildren() {} };
  const mounted = await mountCustomView(
    el,
    {
      version: 1,
      role: 'instrument',
      source: `export default function view() {
        return {
          mount(el, api) {
            el.pop = (p, coords) => api.openHostParameterMenu(p, coords);
            return { update() {}, dispose() {} };
          }
        };
      }`,
    },
    runtime,
  );
  assert.equal(el.pop('/gain', { x: 50, y: 60 }), true);
  assert.deepEqual(sent, [{ kind: 'parameter-context-menu', id: HOST_SLOT_ID, x: 50, y: 60 }]);
  mounted.dispose();
});
