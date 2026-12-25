import { describe, it } from 'node:test';
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import {
  createEffect,
  createInstrument,
  analogFilter,
  adsr,
  chorus,
  gain,
  lfo,
  wavetableOsc,
} from '../../packages/manifold/index.js';
import { lowerDevice } from '../../packages/manifold/graph.js';
import { PORT_CATALOG } from '../../packages/manifold/catalog.generated.js';
import { GraphWorkspace } from '../../packages/manifold/graph-workspace.js';
import { renderDevice, analyzeAudio, compareAudio } from '../../packages/manifold/headless.js';
import {
  GRAPH_CMD,
  NODE_RESOURCE,
  applyProjectModulation,
  exportNodeResource,
  instantiateManifoldEngine,
  sendNodeCommand,
} from '../../packages/manifold/wasm-bridge.js';
import {
  METER_SLOT_COUNT,
  METER_BASE_WORD,
  METER_SLOT_WORDS,
  METER_SLOT_HEADER_WORDS,
  METER_MAX_BANDS,
  TAP_BASE_WORD,
  TAP_SLOT_WORDS,
  TAP_SLOT_HEADER_WORDS,
  TAP_HALF_FLOATS,
  MOD_BASE_WORD,
  MOD_HEADER_WORDS,
  MOD_HALF_FLOATS,
  MOD_META_FLOATS,
  createTelemetryBank,
  readMeterSlot,
  readTapSlot,
  readModTelemetrySlot,
  resetTelemetryBank,
} from '../../packages/manifold/sab-telemetry.js';

describe('PC-018 core ModulationTable, opt-in stereo params, poly() lowering & SAB telemetry', () => {
  it('routes stereo log-Hz modulation onto analogFilter via modSource/modRoute and survives dead-node pruning + idleSleep', async () => {
    const buildFx = (stereo) => {
      const fx = createEffect({ id: 'mod-stereo-fx', name: 'Mod Stereo FX', idleSleep: true });
      const filt = fx.add('filt', analogFilter, { cutoffHz: 900, resonance: 0.4, mix: 1 });
      // Standalone LFO with NO static graph connection — kept alive solely via modSource().
      const modLfo = fx.add('lfo1', lfo, { waveform: 'sine', rate: 3.5 });
      fx.chain(fx.inputs.audio, filt, fx.outputs.audio);
      fx.control('cutoff', filt.parameters.cutoffHz, { scale: 'log' });
      fx.modSource('lfo1', modLfo.outputs.out, { bipolar: true, label: 'LFO 1' });
      fx.modRoute('lfo1', filt.parameters.cutoffHz, {
        amount: 0.45,
        bipolar: true,
        stereo,
        scale: 'log',
      });
      fx.preset('Dry', { cutoff: 900 }, { modRoutes: [] });
      fx.preset(
        'Wide',
        { cutoff: 900 },
        { modRoutes: [{ src: 'lfo1', dst: 'cutoff', amount: 0.45, bipolar: true, stereo: true, scale: 'log' }] },
      );
      return fx;
    };

    const stereoFx = buildFx(true);
    const monoFx = buildFx(false);

    // Validate emits zero disconnected-node warning for the modSource LFO.
    const validation = stereoFx.validate();
    assert.equal(validation.valid, true);
    assert.equal(
      validation.warnings.some((w) => w.code === 'disconnected-node'),
      false,
      `Unexpected disconnected-node warning: ${JSON.stringify(validation.warnings)}`,
    );

    // Render identical mono-symmetric sine/saw input through stereo-modulated vs mono-modulated filter.
    const monoInput = [new Float32Array(24000), new Float32Array(24000)];
    for (let i = 0; i < 24000; i++) {
      const s = (((110 * i) / 48000) % 1) * 2 - 1;
      monoInput[0][i] = s * 0.25;
      monoInput[1][i] = s * 0.25;
    }

    const stereoOut = await renderDevice(stereoFx, { seconds: 0.5, input: monoInput });
    const monoOut = await renderDevice(monoFx, { seconds: 0.5, input: monoInput });
    const dryOut = await renderDevice(stereoFx, { seconds: 0.5, input: monoInput, preset: 'Dry' });

    const stereoChannels = stereoOut.outputs;
    const monoChannels = monoOut.outputs;
    const dryChannels = dryOut.outputs;
    const stereoStats = analyzeAudio(stereoChannels, 48000);
    assert.equal(stereoStats.nanCount, 0);
    assert.equal(stereoStats.infCount, 0);
    assert.ok(stereoStats.rms > 0.01, 'stereo-modulated filter should produce audible audio');

    // Mono route on mono input must keep L == R; stereo route must split L != R!
    let monoLrDiffSq = 0;
    let stereoLrDiffSq = 0;
    const len = stereoChannels[0].length;
    for (let i = 2048; i < len; i++) {
      const dm = monoChannels[0][i] - monoChannels[1][i];
      const ds = stereoChannels[0][i] - stereoChannels[1][i];
      monoLrDiffSq += dm * dm;
      stereoLrDiffSq += ds * ds;
    }
    const monoLrRms = Math.sqrt(monoLrDiffSq / (len - 2048));
    const stereoLrRms = Math.sqrt(stereoLrDiffSq / (len - 2048));
    assert.ok(monoLrRms < 1e-5, `expected L == R on mono route, got diff RMS ${monoLrRms}`);
    assert.ok(
      stereoLrRms > 0.005,
      `expected genuine stereo L/R split on analogFilter, got diff RMS ${stereoLrRms}`,
    );

    // Preset Dry (modRoutes: []) vs default modulated must be audibly distinct.
    const diff = compareAudio(dryChannels, stereoChannels, 48000);
    assert.equal(diff.audibleDifference, true);
  });

  it('lowers poly() voice->voice, global->voice, and voice->FX routes cleanly and round-trips through GraphWorkspace', async () => {
    const synth = createInstrument({ id: 'poly-mod-test', name: 'Poly Mod Test', idleSleep: true });
    const globalLfo = synth.add('lfo1', lfo, { waveform: 'sine', rate: 5 });
    const voices = synth.poly('voices', 4, (v) => {
      const osc = v.add('osc', wavetableOsc, { level: 0.5, unison: 1 });
      const env = v.add('env', adsr, { attack: 0.005, decay: 0.12, sustain: 0.6, release: 0.1 });
      const modEnv = v.add('env2', adsr, { attack: 0.01, decay: 0.15, sustain: 0.2, release: 0.1 });
      const filt = v.add('filt', analogFilter, { cutoffHz: 700, resonance: 0.35, mix: 1 });
      const vca = v.add('vca', gain, { level: 0 });
      v.connect(v.inputs.pitch, osc.inputs.freqHz);
      v.connect(v.inputs.gate, env.inputs.gate);
      v.connect(v.inputs.gate, modEnv.inputs.gate);
      v.connect(env.outputs.level, vca.inputs.level);
      v.chain(osc, filt, vca, v.outputs.audio);
      v.level(env.outputs.level);
      v.control('cutoff', filt.parameters.cutoffHz, { scale: 'log' });
      v.modSource('env2', modEnv.outputs.level, { label: 'ENV 2', reduction: 'maxAbs' });
    });
    const fx = synth.add('chorus', chorus, { depth: 0.25, mix: 0.4 });
    synth.connect(synth.inputs.midi, voices.inputs.midi);
    synth.chain(voices, fx, synth.outputs.audio);
    synth.modSource('lfo1', globalLfo.outputs.out, { bipolar: true, label: 'LFO 1' });

    // 1) voice -> voice (1:1 per voice)
    synth.modRoute('voices/env2', voices.controls.cutoff, {
      id: 'env2->cutoff',
      amount: 0.4,
      scale: 'log',
    });
    // 2) global -> voice (fanout 1:4 with stereo!)
    synth.modRoute('lfo1', voices.controls.cutoff, {
      id: 'lfo1->cutoff',
      amount: 0.2,
      bipolar: true,
      stereo: true,
      scale: 'log',
    });
    // 3) voice -> FX (multi-lane reduced summary source)
    synth.modRoute('voices/env2', fx.parameters.depth, {
      id: 'env2->chorus',
      amount: 0.35,
    });

    const { project } = lowerDevice(synth);
    assert.ok(project.modulation, 'project.modulation must be emitted');

    // Sources: 1 reduced poly summary + 4 per-voice lanes + 1 global LFO = 6 sources.
    assert.equal(project.modulation.sources.length, 6);
    const summarySrc = project.modulation.sources.find((s) => s.key === 'voices/env2');
    assert.equal(summarySrc.voiceScope, 'poly');
    assert.equal(summarySrc.lanes.length, 4);

    // Routes: 4 (voice->voice) + 4 (global->voice) + 1 (voice->FX) = 9 concrete routes.
    assert.equal(project.modulation.routes.length, 9);
    const v2v = project.modulation.routes.filter((r) => r.id === 'env2->cutoff');
    assert.equal(v2v.length, 4);
    assert.equal(
      new Set(v2v.map((r) => r.srcSlot)).size,
      4,
      'voice->voice must pair distinct per-voice source slots 1:1',
    );
    assert.equal(
      new Set(v2v.map((r) => r.dstNodeId)).size,
      4,
      'voice->voice must target 4 distinct voice filters',
    );

    const g2v = project.modulation.routes.filter((r) => r.id === 'lfo1->cutoff');
    assert.equal(g2v.length, 4);
    assert.equal(new Set(g2v.map((r) => r.srcSlot)).size, 1, 'global->voice fans out from 1 slot');

    const v2fx = project.modulation.routes.filter((r) => r.id === 'env2->chorus');
    assert.equal(v2fx.length, 1);
    assert.equal(v2fx[0].srcSlot, summarySrc.slot, 'voice->FX uses reduced poly summary slot');

    // Round-trip through GraphWorkspace.fromProject().toProject() preserves modulation losslessly.
    const roundTripped = GraphWorkspace.fromProject(project).toProject();
    assert.deepEqual(roundTripped.modulation, project.modulation);

    // Renders polyphonic chord cleanly in real manifold.wasm + packs.
    const rendered = await renderDevice(synth, {
      seconds: 0.6,
      notes: [
        { note: 48, velocity: 100, start: 0.02, duration: 0.4 },
        { note: 55, velocity: 95, start: 0.05, duration: 0.35 },
        { note: 63, velocity: 90, start: 0.08, duration: 0.3 },
      ],
    });
    const stats = analyzeAudio(rendered.outputs, 48000);
    assert.equal(stats.nanCount, 0);
    assert.equal(stats.infCount, 0);
    assert.ok(stats.rms > 0.01, `expected audible poly synth output, got RMS ${stats.rms}`);
  });

  it('exports live flat MOD_TELEMETRY via manifold.wasm and restores base parameter on MOD_REMOVE_ROUTE', async () => {
    const coreBytes = await readFile(new URL('../../packages/manifold/runtime/manifold.wasm', import.meta.url));
    const fxBytes = await readFile(new URL('../../packages/manifold/runtime/packs/manifold-fx.wasm', import.meta.url));
    const { engine, bridge } = await instantiateManifoldEngine(coreBytes, [fxBytes]);

    const fx = createEffect({ id: 'telemetry-test', name: 'Telemetry Test' });
    const filt = fx.add('filt', analogFilter, { cutoffHz: 1000, resonance: 0.25, mix: 1 });
    const modLfo = fx.add('lfo1', lfo, { waveform: 'sine', rate: 4.0 });
    fx.chain(fx.inputs.audio, filt, fx.outputs.audio);
    fx.modSource('lfo1', modLfo.outputs.out, { bipolar: true });
    fx.modRoute('lfo1', filt.parameters.cutoffHz, {
      amount: 0.5,
      bipolar: true,
      stereo: true,
      scale: 'log',
    });

    const { project } = lowerDevice(fx);
    const graph = project.signal;
    assert.equal(engine.manifold_graph_begin(graph.nodes.length, graph.connections.length), 1);
    engine.manifold_graph_patchable(1);
    for (const node of graph.nodes) {
      if (node.type === 'analog-filter') {
        assert.equal(bridge.addCustomNode(node.id, 'manifold/analog-filter', node.config ?? {}), true);
      } else {
        const code = PORT_CATALOG[node.type].code;
        assert.equal(engine.manifold_graph_node(node.id, code, node.a ?? 0, node.b ?? 0), 1);
      }
    }
    for (const e of graph.connections) {
      assert.equal(engine.manifold_graph_edge_ports(e.from, e.outputPort ?? 0, e.to, e.inputPort), 1);
    }
    if (graph.io) {
      const ioBytes = new TextEncoder().encode(JSON.stringify(graph.io));
      assert.equal(engine.manifold_graph_io_begin(ioBytes.length), 1);
      new Uint8Array(engine.memory.buffer, engine.manifold_graph_io_ptr(), ioBytes.length).set(ioBytes);
      assert.equal(engine.manifold_graph_io_commit(), 1);
    }
    for (const p of graph.initialParameters) {
      engine.manifold_graph_initial_parameter(p.nodeId, p.id, p.value);
    }
    applyProjectModulation(engine, project.modulation);
    assert.equal(engine.manifold_prepare(48000, 128), 1);
    for (const p of graph.initialParameters) {
      engine.manifold_set_node_parameter(p.nodeId, p.id, p.value);
    }

    // Run 30 blocks (~80 ms) so LFO moves past 0 and modulates cutoffHz in stereo.
    for (let b = 0; b < 30; b++) {
      assert.equal(engine.manifold_process(128), 1);
    }

    const snap = exportNodeResource(engine, 0, {
      slot: 0,
      kind: NODE_RESOURCE.MOD_TELEMETRY,
      maxMeta: 4,
      maxData: 128 + 256 * 4,
    });
    assert.ok(snap, 'MOD_TELEMETRY export must succeed');
    assert.equal(snap.meta[0], 1, 'telemetry version == 1');
    assert.equal(snap.meta[1], 1, 'sourceCount == 1');
    assert.equal(snap.meta[2], 1, 'targetCount == 1');
    assert.equal(snap.meta[3], 1, 'activeRouteCount == 1');
    const srcVal = snap.data[0];
    const effL = snap.data[1 + 2];
    const effR = snap.data[1 + 3];
    assert.ok(Math.abs(srcVal) > 0.1, `expected active LFO CV, got ${srcVal}`);
    assert.ok(Math.abs(effL - effR) > 50, `expected stereo split effL=${effL} vs effR=${effR}`);

    // Remove route -> base parameter target restores and targetCount drops to 0.
    assert.equal(sendNodeCommand(engine, 0, GRAPH_CMD.MOD_REMOVE_ROUTE, [0]), true);
    assert.equal(engine.manifold_process(128), 1);
    const afterRemove = exportNodeResource(engine, 0, {
      slot: 0,
      kind: NODE_RESOURCE.MOD_TELEMETRY,
      maxMeta: 4,
      maxData: 128 + 256 * 4,
    });
    assert.equal(afterRemove.meta[2], 0, 'targetCount drops to 0 after route removal');
    assert.equal(afterRemove.meta[3], 0, 'activeRouteCount drops to 0 after route removal');
  });

  it('SAB modulation telemetry round-trips seqlocked snapshots with zero drift vs prepared-processor layout', async () => {
    const processorSource = await readFile(
      new URL('../../packages/manifold/prepared-processor.js', import.meta.url),
      'utf8',
    );
    const match = processorSource.match(/const METER_SLOT_COUNT = (\d+);/);
    assert.ok(match, 'prepared-processor.js must declare METER_SLOT_COUNT');
    assert.equal(
      Number(match[1]),
      METER_SLOT_COUNT,
      'prepared-processor.js METER_SLOT_COUNT must match sab-telemetry.js',
    );

    const bank = createTelemetryBank();
    assert.ok(bank, 'SharedArrayBuffer telemetry bank must allocate');

    // Initial read claims publishing and returns null before first worklet publish.
    assert.equal(readModTelemetrySlot(bank, 10), null);
    assert.equal(Atomics.load(bank.i32, MOD_BASE_WORD), 1);

    // Simulate worklet publishing a seqlocked snapshot into half 1.
    const seq = 1;
    const halfBase = MOD_BASE_WORD + MOD_HEADER_WORDS + (seq & 1) * MOD_HALF_FLOATS;
    bank.f32[halfBase] = 1; // version
    bank.f32[halfBase + 1] = 2; // sourceCount
    bank.f32[halfBase + 2] = 1; // targetCount
    bank.f32[halfBase + 3] = 2; // activeRouteCount
    bank.f32[halfBase + MOD_META_FLOATS] = 0.75;
    bank.f32[halfBase + MOD_META_FLOATS + 1] = -0.25;
    bank.f32[halfBase + MOD_META_FLOATS + 2] = 7; // nodeId
    bank.f32[halfBase + MOD_META_FLOATS + 3] = 1; // paramId
    bank.f32[halfBase + MOD_META_FLOATS + 4] = 1420; // effL
    bank.f32[halfBase + MOD_META_FLOATS + 5] = 680; // effR
    Atomics.store(bank.i32, MOD_BASE_WORD + 3, seq);

    const reuse = { sourceValues: new Float32Array(128), targetData: new Float32Array(1024) };
    const snap = readModTelemetrySlot(bank, 12, reuse);
    assert.ok(snap);
    assert.equal(snap.version, 1);
    assert.equal(snap.sourceCount, 2);
    assert.equal(snap.targetCount, 1);
    assert.equal(snap.activeRouteCount, 2);
    assert.equal(snap.sourceValues.buffer, reuse.sourceValues.buffer, 'must reuse caller scratch');
    assert.equal(snap.targetData.buffer, reuse.targetData.buffer, 'must reuse caller scratch');
    assert.ok(Math.abs(snap.sourceValues[0] - 0.75) < 1e-6);
    assert.ok(Math.abs(snap.sourceValues[1] - -0.25) < 1e-6);
    assert.equal(snap.targetData[0], 7);
    assert.equal(snap.targetData[2], 1420);
    assert.equal(snap.targetData[3], 680);

    resetTelemetryBank(bank);
    assert.equal(Atomics.load(bank.i32, MOD_BASE_WORD + 3), 0);

    // Verify meter slots 0..63 (specifically 15, 16, 63) and tap 0 never overlap after 64-slot fix.
    for (let s = 0; s < 64; s++) {
      assert.equal(readMeterSlot(bank, 100 + s, 4, 20), null);
    }
    assert.equal(readTapSlot(bank, 999, 64, 20), null);
    for (const slotIdx of [15, 16, 63]) {
      const base = METER_BASE_WORD + slotIdx * METER_SLOT_WORDS;
      assert.equal(Atomics.load(bank.i32, base), 100 + slotIdx);
      const half = base + METER_SLOT_HEADER_WORDS + METER_MAX_BANDS;
      bank.f32[half] = slotIdx + 0.5;
      Atomics.store(bank.i32, base + 3, 1);
    }
    const tapHalf = TAP_BASE_WORD + TAP_SLOT_HEADER_WORDS + TAP_HALF_FLOATS;
    bank.f32[tapHalf] = 48000;
    bank.f32[tapHalf + 1] = 0.42;
    bank.f32[tapHalf + 6] = 64;
    Atomics.store(bank.i32, TAP_BASE_WORD + 3, 1);

    assert.equal(readMeterSlot(bank, 115, 4, 21)[0], 15.5);
    assert.equal(readMeterSlot(bank, 116, 4, 21)[0], 16.5);
    assert.equal(readMeterSlot(bank, 163, 4, 21)[0], 63.5);
    const tap = readTapSlot(bank, 999, 64, 21);
    assert.ok(tap);
    assert.ok(Math.abs(tap.rmsL - 0.42) < 1e-6);
    assert.ok(TAP_BASE_WORD >= METER_BASE_WORD + 64 * METER_SLOT_WORDS);
    assert.ok(MOD_BASE_WORD >= TAP_BASE_WORD + 4 * TAP_SLOT_WORDS);

    // Generation bump clears all meter/tap/mod headers cleanly.
    const genBefore = Atomics.load(bank.i32, 0);
    resetTelemetryBank(bank);
    assert.equal(Atomics.load(bank.i32, 0), genBefore + 1);
    assert.equal(readMeterSlot(bank, 116, 4, 22), null);
    assert.equal(readTapSlot(bank, 999, 64, 22), null);
  });
});
