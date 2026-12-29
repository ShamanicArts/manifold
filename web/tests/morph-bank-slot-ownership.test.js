import test from 'node:test';
import assert from 'node:assert/strict';
import {
  createInstrument,
  adsr,
  analogFilter,
  constant,
  controlValue,
  gain,
  wavetableOsc,
  compileMorphBank,
  createMorphCompileContextFromSnapshot,
  MORPH_BANK_SLOT_OWNER,
  preflightMorphBankRouteSlots,
  resolveMorphSiteIndex,
} from '../../packages/manifold/index.js';
import { lowerDevice } from '../../packages/manifold/graph.js';
import { BrowserDeviceHost } from '../../packages/manifold/device-browser.js';
import { pluginRuntime } from '../src/plugin-runtime.js';
import { withIframeAudioWorklet } from './support/iframe-worklet.js';

function buildPolyMorphSynth() {
  const synth = createInstrument({ id: 'poly-morph-slot-check', name: 'PolyMorphSlotCheck' });
  const morphX = synth.add('morphX', controlValue, { value: 0 });
  const morphY = synth.add('morphY', controlValue, { value: 0.5 });
  const permGain = synth.add('permGain', gain, { level: 0.2 });
  const globGain = synth.add('globGain', gain, { level: 0.1 });
  const modSrc = synth.add('modSrc', constant, { value: 1.0 });

  const voices = synth.poly('voices', 3, (v) => {
    const osc = v.add('osc', wavetableOsc, { level: 0.4, unison: 1 });
    const env = v.add('env', adsr, { attack: 0.002, decay: 0.05, sustain: 1, release: 0.05 });
    const filt = v.add('filt', analogFilter, { cutoffHz: 1200, resonance: 0.2, mix: 1 });
    const vca = v.add('vca', gain, { level: 1 });
    const layer = v.add('layer', gain, { level: 0.5 });
    v.connect(v.inputs.pitch, osc.inputs.freqHz);
    v.connect(v.inputs.gate, env.inputs.gate);
    v.connect(env.outputs.level, vca.inputs.level);
    v.chain(osc, filt, vca, layer, v.outputs.audio);
    v.level(env.outputs.level);
    v.control('cutoff', filt.parameters.cutoffHz, { scale: 'log' });
    v.control('resonance', filt.parameters.resonance);
    v.control('filterMode', filt.parameters.topology);
    v.control('layerGain', layer.parameters.level);
  });

  synth.connect(synth.inputs.midi, voices.inputs.midi);
  synth.chain(voices, permGain, globGain, synth.outputs.audio);

  synth.control('morphX', morphX.parameters.value, { min: 0, max: 1, default: 0 });
  synth.control('morphY', morphY.parameters.value, { min: 0, max: 1, default: 0.5 });
  synth.control('permTarget', permGain.parameters.level, { min: 0, max: 1, default: 0.2 });
  synth.control('globalTarget', globGain.parameters.level, { min: 0, max: 1, default: 0.1 });
  synth.control('cutoff', voices.controls.cutoff, { scale: 'log' });
  synth.control('resonance', voices.controls.resonance);
  synth.control('filterMode', voices.controls.filterMode);
  synth.control('layerGain', voices.controls.layerGain);

  synth.modSource('lfo1', modSrc.outputs.out, { bipolar: false, label: 'Const 1' });
  // Permanent routes occupying 4 concrete slots (0..2 poly resonance + 3 global permTarget).
  synth.modRoute('lfo1', voices.controls.resonance, { id: 'perm:lfo->res', amount: 0.25 });
  synth.modRoute('lfo1', permGain.parameters.level, {
    id: 'perm:lfo->perm',
    amount: 0.3,
    min: 0,
    max: 1,
  });

  return synth;
}

test('P0.1: MorphBank shares slot allocator with permanent and live global routes without collision or truncation', async () => {
  await withIframeAudioWorklet(async ({ ctx, renderBlocks }) => {
    const dev = buildPolyMorphSynth();
    const host = new BrowserDeviceHost(ctx, { execution: 'worklet', maxModRoutes: 12 });
    await host.prepare(dev);
    try {
      // Permanent routes occupy slots 0..3 (3 poly voice slots + 1 global slot).
      assert.equal(host.modRoutes.length, 2);

      // Add a live global route -> takes slot 4.
      await host.setModRoute({
        id: 'global:lfo->glob',
        src: 'lfo1',
        dst: 'globalTarget',
        amount: 0.4,
      });
      assert.equal(host.modRoutes.length, 3);

      const bankSpec = {
        mode: 'voronoi',
        axes: { x: 'morphX', y: 'morphY' },
        smoothingMs: 0,
        prewarm: false,
        gateMap: { filterMode: 'layerGain' },
        editorMeta: { fieldName: 'Neon Canopy', siteIds: ['neon', 'void'] },
        sites: [
          {
            id: 'neon',
            x: 0,
            y: 0.5,
            values: { cutoff: 400, layerGain: 0.0 },
            switches: { filterMode: 0 },
            modRoutes: [{ src: 'lfo1', dst: 'cutoff', amount: 0.1, scale: 'log' }],
          },
          {
            id: 'void',
            x: 1,
            y: 0.5,
            values: { cutoff: 4000, layerGain: 1.0 },
            switches: { filterMode: 2 },
            modRoutes: [{ src: 'lfo1', dst: 'cutoff', amount: 0.5, scale: 'log' }],
          },
        ],
      };

      const ok = await host.setMorphBank(bankSpec);
      assert.equal(ok, true);

      // Permanent + live routes are STILL intact (3 logical routes), AND bank reserved 3 poly slots (5, 6, 7)!
      assert.equal(host.modRoutes.length, 3);
      assert.deepEqual([...host.morphBankSlots], [5, 6, 7]);
      assert.deepEqual(host.getMorphEditorMeta(), {
        fieldName: 'Neon Canopy',
        siteIds: ['neon', 'void'],
      });

      // Adding ANOTHER live global route AFTER setMorphBank must allocate slots 8..10 — NEVER slot 0 or 5..7!
      await host.setModRoute({
        id: 'global:lfo->layer',
        src: 'lfo1',
        dst: 'layerGain',
        amount: 0.2,
      });
      assert.equal(host.modRoutes.length, 4);
      assert.deepEqual([...host.morphBankSlots], [5, 6, 7]);

      // Render audio blocks at morphX = 1.0 and verify permanent + global routes still produce modulation!
      await host.setControl('morphX', 1.0);
      await host.setModTelemetryActive(true);
      renderBlocks(8);
      const tel = await host.exportModTelemetry();
      const permEff = tel.targetEffective('permTarget');
      const globEff = tel.targetEffective('globalTarget');
      assert.ok(permEff && Math.abs(permEff[0] - 0.5) < 0.02, `permTarget lost: ${permEff}`);
      assert.ok(globEff && Math.abs(globEff[0] - 0.5) < 0.02, `globalTarget lost: ${globEff}`);

      // Overflow rejection: cap is 12 slots; 8 slots occupied by non-bank routes (0..4, 8..10).
      // Requesting a bank needing 6 concrete slots (2 distinct poly destinations = 6 slots > 4 available)
      // MUST throw BEFORE mutating slot owners or clobbering the active bank!
      const overflowSpec = {
        ...bankSpec,
        sites: [
          {
            id: 'neon',
            x: 0,
            y: 0.5,
            modRoutes: [
              { src: 'lfo1', dst: 'cutoff', amount: 0.2 },
              { src: 'lfo1', dst: 'resonance', amount: 0.2 },
            ],
          },
          {
            id: 'void',
            x: 1,
            y: 0.5,
            modRoutes: [
              { src: 'lfo1', dst: 'cutoff', amount: 0.6 },
              { src: 'lfo1', dst: 'resonance', amount: 0.6 },
            ],
          },
        ],
      };
      await assert.rejects(
        () => host.setMorphBank(overflowSpec),
        /Exceeded the 12 active modulation/,
      );
      // Previous bank slots and editorMeta must remain completely untouched after overflow rejection!
      assert.deepEqual([...host.morphBankSlots], [5, 6, 7]);
      assert.equal(host.getMorphEditorMeta().fieldName, 'Neon Canopy');

      // ClearMorphBank must free ONLY bank slots [5, 6, 7], keeping all 4 permanent/global routes intact!
      assert.equal(await host.clearMorphBank(), true);
      assert.deepEqual([...host.morphBankSlots], []);
      assert.equal(host.getMorphEditorMeta(), null);
      assert.equal(host.modRoutes.length, 4);
      renderBlocks(8);
      const telAfterClear = await host.exportModTelemetry();
      assert.ok(Math.abs(telAfterClear.targetEffective('permTarget')[0] - 0.5) < 0.02);
      assert.ok(Math.abs(telAfterClear.targetEffective('globalTarget')[0] - 0.5) < 0.02);
    } finally {
      await host.close();
    }
  });
});

test('P0.2: Shared compileMorphBank from WebView snapshot matches BrowserDeviceHost byte-for-byte', async () => {
  await withIframeAudioWorklet(async ({ ctx }) => {
    const dev = buildPolyMorphSynth();
    const { project, view } = lowerDevice(dev);
    const host = new BrowserDeviceHost(ctx, { execution: 'worklet' });
    await host.prepare(dev);
    try {
      const spec = {
        mode: 'voronoi',
        axes: { x: 'morphX', y: 'morphY' },
        smoothingMs: 12,
        prewarm: true,
        gateMap: { filterMode: 'layerGain' },
        editorMeta: { fieldName: 'Neon Canopy', siteIds: ['neon', 'void'] },
        sites: [
          {
            id: 'neon',
            x: 0.1,
            y: 0.5,
            values: { cutoff: 250, layerGain: 0 },
            switches: { filterMode: 0 },
            modRoutes: [{ src: 'lfo1', dst: 'cutoff', amount: 0.35, scale: 'log' }],
          },
          {
            id: 'void',
            x: 0.9,
            y: 0.5,
            values: { cutoff: 6400, layerGain: 1 },
            switches: { filterMode: 2 },
            modRoutes: [{ src: 'lfo1', dst: 'cutoff', amount: 0.75, scale: 'log' }],
          },
        ],
      };

      const browserCompiled = host.compileMorphBank(spec);
      const snapshot = {
        view,
        graph: {
          endpoints: project.endpoints,
          signal: {
            nodes: project.signal.nodes,
            connections: project.signal.connections,
            initialParameters: project.signal.initialParameters,
          },
        },
        modulation: project.modulation,
        morphBankSlots: [],
      };
      const viewCtx = createMorphCompileContextFromSnapshot(snapshot);
      const viewCompiled = compileMorphBank(spec, viewCtx);

      assert.deepEqual(Array.from(viewCompiled.meta), Array.from(browserCompiled.meta));
      assert.deepEqual(Array.from(viewCompiled.data), Array.from(browserCompiled.data));
      assert.deepEqual(viewCompiled.allocatedSlots, browserCompiled.allocatedSlots);
      // All 3 poly voices of cutoff must be expanded, and slots 0..3 (permanent routes) preserved!
      assert.equal(viewCompiled.modRoutes.length, 3);
      assert.deepEqual(viewCompiled.allocatedSlots, [4, 5, 6]);
      // Base parameter for cutoff must stay on the shared ControlValue endpoint, with log flag set!
      const cutoffParam = viewCompiled.params.find((p) => p.log === true);
      assert.ok(cutoffParam, 'cutoff param must preserve scale: log');
      const ep = project.endpoints.find((e) => e.path === '/cutoff');
      assert.equal(cutoffParam.nodeId, ep.nodeId);
      assert.equal(cutoffParam.paramId, ep.id);
      // Discrete filterMode must resolve gateParamIndex to layerGain!
      const modeParam = viewCompiled.params.find((p) => p.discrete === true);
      assert.ok(Number.isInteger(modeParam?.gateParamIndex));
    } finally {
      await host.close();
    }
  });
});

test('P0.2: pluginRuntime chunks editorMeta, honors resource-result ack/reject, and round-trips identity on reopen', async () => {
  const sent = [];
  let runtime;
  runtime = pluginRuntime(
    {
      endpoints: [],
      initialParameters: [],
      resourceAck: true,
      morphEditorMeta: { fieldName: 'Saved Field', siteIds: ['alpha', 'beta'] },
      morphBankSlots: [10, 11],
    },
    (msg) => {
      sent.push(msg);
      if (msg.kind === 'resource-end') {
        const start = sent.findLast((m) => m.kind === 'resource-start');
        if (start.meta[0] === 99) {
          runtime.receiveResourceResult({
            kind: 'resource-result',
            requestId: start.requestId,
            ok: false,
            error: 'processor rejected morph bank',
          });
        } else {
          runtime.receiveResourceResult({
            kind: 'resource-result',
            requestId: start.requestId,
            ok: true,
          });
        }
      }
    },
  );
  runtime.receive({
    controls: [],
    nodes: [],
    connections: [],
    morph: { active: true, mode: 2, siteCount: 2, weights: [1, 0], x: 0, y: 0.5 },
  });

  // Initial reopen state surfaces persisted editorMeta + bank slots!
  assert.deepEqual(runtime.morphEditorMeta(), {
    fieldName: 'Saved Field',
    siteIds: ['alpha', 'beta'],
  });
  assert.deepEqual(runtime.morphBankSlots(), [10, 11]);
  assert.equal(resolveMorphSiteIndex('beta', runtime.morphEditorMeta()), 1);

  // Accepted upload streams chunked editorMeta and resolves true, immediately updating
  // morphEditorMeta(), morphBankSlots(), and snapshot() BEFORE resolving!
  const largeMeta = {
    fieldName: 'Reopened Canopy',
    siteIds: ['beta', 'alpha'],
    notes: 'x'.repeat(5000),
  };
  const ok = await runtime.request({
    operation: 'resource.upload',
    nodeIds: [0],
    slot: 0,
    kind: 13,
    meta: [2, 2, 0, 0, 0, 0, 1, 0, 0, 1, 2, 0, 0, 1],
    data: [0, 0.5, 1, 0.5],
    editorMeta: largeMeta,
  });
  assert.equal(ok, true);
  const metaChunks = sent.filter((m) => m.kind === 'resource-meta-chunk');
  assert.ok(metaChunks.length >= 3, 'large editorMeta must be chunked under MAX_LINE');
  assert.deepEqual(runtime.morphEditorMeta(), largeMeta);
  assert.deepEqual(runtime.morphBankSlots(), []);
  assert.deepEqual(runtime.snapshot().morphEditorMeta, largeMeta);
  assert.deepEqual(runtime.snapshot().morphBankSlots, []);
  assert.deepEqual(runtime.snapshot().morph.editorMeta, largeMeta);

  // Clearing the morph bank immediately clears cached & snapshot metadata, and a follow-up
  // snapshot with explicit null (or omitted field) must NEVER resurrect the cleared bank!
  await runtime.clearMorphBank();
  assert.equal(runtime.morphEditorMeta(), null);
  assert.deepEqual(runtime.morphBankSlots(), []);
  assert.equal(runtime.snapshot().morphEditorMeta, null);
  assert.deepEqual(runtime.snapshot().morphBankSlots, []);
  assert.equal('editorMeta' in runtime.snapshot().morph, false);
  runtime.receive({
    controls: [],
    nodes: [],
    connections: [],
    morphBankSlots: [],
    morphEditorMeta: null,
    morph: { active: false, mode: 0, siteCount: 0, weights: [], x: 0, y: 0 },
  });
  assert.equal(runtime.morphEditorMeta(), null);
  assert.deepEqual(runtime.morphBankSlots(), []);

  // Rejected host upload must reject instead of falsely returning true!
  await assert.rejects(
    () =>
      runtime.request({
        operation: 'resource.upload',
        nodeIds: [0],
        slot: 0,
        kind: 13,
        meta: [99],
        data: [0, 0.5],
      }),
    /processor rejected morph bank/,
  );

  // Unit check for preflightMorphBankRouteSlots reuse + retirement.
  const owners = ['perm-0', 'perm-1', MORPH_BANK_SLOT_OWNER, MORPH_BANK_SLOT_OWNER, null, null];
  const shrunk = preflightMorphBankRouteSlots(owners, 1, 6);
  assert.deepEqual(shrunk.slots, [2]);
  assert.deepEqual(shrunk.retiredSlots, [3]);
});

test('Pass 2 P0.1: Modulating morphX drives Rust MorphBank weights and morphed targets', async () => {
  await withIframeAudioWorklet(async ({ ctx, renderBlocks }) => {
    const dev = buildPolyMorphSynth();
    const host = new BrowserDeviceHost(ctx, { execution: 'worklet' });
    await host.prepare(dev);
    try {
      await host.setControl('morphX', 0);
      await host.setControl('morphY', 0.5);
      await host.setModRoute({
        id: 'mod:lfo->morphX',
        src: 'lfo1',
        dst: 'morphX',
        amount: 0.8,
      });

      const ok = await host.setMorphBank({
        mode: 'voronoi',
        axes: { x: 'morphX', y: 'morphY' },
        smoothingMs: 0,
        prewarm: false,
        sites: [
          { id: 'left', x: 0, y: 0.5, values: { globalTarget: 0.1 } },
          { id: 'right', x: 1, y: 0.5, values: { globalTarget: 0.7 } },
        ],
      });
      assert.equal(ok, true);

      await host.setModTelemetryActive(true);
      renderBlocks(12);

      const weights = await host.readMorphWeights();
      assert.ok(Math.abs(weights.x - 0.8) < 0.01, `expected bank x=0.8, got ${weights.x}`);
      assert.ok(
        Math.abs(weights.weights[0] - 0.2) < 0.02 && Math.abs(weights.weights[1] - 0.8) < 0.02,
        `expected weights [0.2, 0.8], got ${JSON.stringify(weights.weights)}`,
      );
      const tel = await host.exportModTelemetry();
      const xEff = tel.targetEffective('morphX');
      assert.ok(xEff && Math.abs(xEff[0] - 0.8) < 0.01, `expected effective morphX=0.8, got ${xEff}`);
    } finally {
      await host.close();
    }
  });
});

test('Pass 2 P0.2: Overlapping setMorphLocks calls serialize cleanly so the last lock request always wins', async () => {
  await withIframeAudioWorklet(async ({ ctx, renderBlocks }) => {
    const dev = buildPolyMorphSynth();
    const host = new BrowserDeviceHost(ctx, { execution: 'worklet' });
    await host.prepare(dev);
    try {
      await host.setControl('morphX', 0);
      await host.setControl('morphY', 0.5);
      await host.setModRoute({
        id: 'mod:const->global',
        src: 'lfo1',
        dst: 'globalTarget',
        amount: 0.1,
      });

      const ok = await host.setMorphBank({
        mode: 'voronoi',
        axes: { x: 'morphX', y: 'morphY' },
        smoothingMs: 0,
        prewarm: false,
        sites: [
          { id: 'left', x: 0, y: 0.5, values: { globalTarget: 0.1 } },
          { id: 'right', x: 1, y: 0.5, values: { globalTarget: 0.7 } },
        ],
      });
      assert.equal(ok, true);
      await host.setModTelemetryActive(true);
      renderBlocks(6);

      // Force multi-chunk MORPH_SET_LOCK (>20 entries) overlapping with a clear-only call.
      const chunkedEntries = [];
      for (let i = 0; i < 25; i++) {
        chunkedEntries.push({ control: 'globalTarget', locked: true });
      }
      const p1 = host.setMorphLocks({ clear: true, entries: chunkedEntries });
      const p2 = host.setMorphLocks({ clear: true });
      await Promise.all([p1, p2]);

      await host.setControl('morphX', 1.0);
      renderBlocks(8);

      const tel = await host.exportModTelemetry();
      const eff = tel.targetEffective('globalTarget');
      assert.ok(
        eff && Math.abs(eff[0] - 0.8) < 0.02,
        `expected unlocked globalTarget 0.7 + 0.1 = 0.8, got ${eff}`,
      );
    } finally {
      await host.close();
    }
  });
});

test('Pass 2 P2: Replacing a MorphBank with fewer routes retires removed slots purely in Rust Wasm', async () => {
  await withIframeAudioWorklet(async ({ ctx, renderBlocks }) => {
    const dev = buildPolyMorphSynth();
    const host = new BrowserDeviceHost(ctx, { execution: 'worklet' });
    await host.prepare(dev);
    try {
      await host.setControl('morphX', 1.0);
      await host.setControl('morphY', 0.5);
      await host.setMorphBank({
        mode: 'voronoi',
        axes: { x: 'morphX', y: 'morphY' },
        smoothingMs: 0,
        prewarm: false,
        sites: [
          {
            id: 'a',
            x: 0,
            y: 0.5,
            values: { globalTarget: 0.2 },
            modRoutes: [{ src: 'lfo1', dst: 'globalTarget', amount: 0.1 }],
          },
          {
            id: 'b',
            x: 1,
            y: 0.5,
            values: { globalTarget: 0.2 },
            modRoutes: [{ src: 'lfo1', dst: 'globalTarget', amount: 0.5 }],
          },
        ],
      });
      assert.deepEqual([...host.morphBankSlots], [4]);
      await host.setModTelemetryActive(true);
      renderBlocks(6);
      let tel = await host.exportModTelemetry();
      assert.ok(Math.abs(tel.targetEffective('globalTarget')[0] - 0.7) < 0.02);

      // Swap to a zero-route bank; Rust replace_morph_bank must retire slot 4 without JS sending MOD_REMOVE_ROUTE.
      await host.setMorphBank({
        mode: 'voronoi',
        axes: { x: 'morphX', y: 'morphY' },
        smoothingMs: 0,
        prewarm: false,
        sites: [
          { id: 'a', x: 0, y: 0.5, values: { globalTarget: 0.2 } },
          { id: 'b', x: 1, y: 0.5, values: { globalTarget: 0.2 } },
        ],
      });
      assert.deepEqual([...host.morphBankSlots], []);
      renderBlocks(6);
      tel = await host.exportModTelemetry();
      assert.equal(
        tel.targetEffective('globalTarget'),
        null,
        'retired bank slot 4 must be removed from active modulation targets by Rust swap',
      );
      // Permanent route on permTarget must remain intact.
      assert.ok(Math.abs(tel.targetEffective('permTarget')[0] - 0.5) < 0.02);
    } finally {
      await host.close();
    }
  });
});
