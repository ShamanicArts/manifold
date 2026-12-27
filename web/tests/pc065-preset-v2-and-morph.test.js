import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import {
  analogFilter,
  createEffect,
  createInstrument,
  createPatchMorpher,
  createSpectralPatchMorph,
  lfo,
  mseg,
  oscillator,
  partialSet,
  preparePartialTracks,
  wavetableOsc,
} from '../../packages/manifold/index.js';
import {
  createPresetV2,
  createResourcePool,
  decodeFloat32Base64,
  encodeFloat32Base64,
  hashResource,
  parsePresetBank,
  PRESET_SCHEMA_VERSION,
  serializePresetBank,
} from '../../packages/manifold/experimental/preset-v2.js';
import { BrowserDeviceHost, startInstrument } from '../../packages/manifold/browser.js';
import { analyzeAudio, compareAudio, renderDevice } from '../../packages/manifold/headless.js';
import { NODE_RESOURCE } from '../../packages/manifold/wasm-bridge.js';
import { withIframeAudioWorklet } from './support/iframe-worklet.js';

function makeSineTable(length = 64, harmonic = 1) {
  const arr = new Float32Array(length);
  for (let i = 0; i < length; i++) {
    arr[i] = Math.sin((2 * Math.PI * harmonic * i) / length);
  }
  return arr;
}

function dftMagnitude(samples, hz, sampleRate = 48000) {
  let re = 0;
  let im = 0;
  for (let i = 0; i < samples.length; i++) {
    const angle = (2 * Math.PI * hz * i) / sampleRate;
    re += samples[i] * Math.cos(angle);
    im += samples[i] * Math.sin(angle);
  }
  return (2 * Math.hypot(re, im)) / Math.max(1, samples.length);
}

describe('PC-065: PresetV2 & content-addressed ResourcePool', () => {
  it('deduplicates identical Float32 wavetable/MSEG buffers across 50 presets and round-trips JSON byte-accurately', () => {
    const pool = createResourcePool();
    const sharedWave = makeSineTable(128, 3);
    const sharedMseg = new Float32Array([0, 0, 0, 0.25, 1, -0.4, 0.75, 0.4, 0.2, 1, 0, 0]);

    const waveEntry = {
      kind: NODE_RESOURCE.WAVETABLE,
      slot: 0,
      meta: [1, 128],
      data: sharedWave,
    };
    const waveFromArray = {
      kind: NODE_RESOURCE.WAVETABLE,
      slot: 0,
      meta: [1, 128],
      data: Array.from(sharedWave),
    };
    const waveFromBase64 = {
      kind: NODE_RESOURCE.WAVETABLE,
      slot: 0,
      meta: [1, 128],
      data: encodeFloat32Base64(sharedWave),
    };

    const h1 = hashResource(waveEntry);
    const h2 = hashResource(waveFromArray);
    const h3 = hashResource(waveFromBase64);
    assert.equal(h1.length, 16);
    assert.equal(h1, h2, 'Float32Array and number[] payloads must hash identically');
    assert.equal(h1, h3, 'base64-encoded f32 payload must hash identically');

    // Canonicalize -0.0 === +0.0
    const negZero = new Float32Array([-0.0, 0.5, -0.5]);
    const posZero = new Float32Array([+0.0, 0.5, -0.5]);
    assert.equal(
      hashResource({ kind: NODE_RESOURCE.WAVETABLE, slot: 0, meta: [1, 3], data: negZero }),
      hashResource({ kind: NODE_RESOURCE.WAVETABLE, slot: 0, meta: [1, 3], data: posZero }),
    );

    // Insert 50 presets all referencing the same wavetable buffer -> pool.size === 1
    const presets = [];
    for (let i = 0; i < 50; i++) {
      presets.push(
        createPresetV2(
          {
            name: `Pad ${i + 1}`,
            category: 'Pads',
            tags: ['warm', i % 2 === 0 ? 'analog' : 'glass'],
            values: { cutoff: 400 + i * 80, res: 0.2 + (i % 5) * 0.1 },
            switches: { sync: i % 2 },
            resources: {
              osc: {
                kind: NODE_RESOURCE.WAVETABLE,
                slot: 0,
                meta: [1, 128],
                data: new Float32Array(sharedWave),
              },
            },
          },
          pool,
        ),
      );
    }
    assert.equal(
      pool.size,
      1,
      '50 presets sharing an identical wavetable must deduplicate to 1 pool entry',
    );
    assert.equal(presets[0].schemaVersion, PRESET_SCHEMA_VERSION);
    assert.equal(presets[0].resources.osc, h1);
    assert.equal(presets[49].resources.osc, h1);
    assert.equal(
      presets[0].resourcePool,
      undefined,
      'shared pool presets must not duplicate pool payload',
    );

    // Add one preset with an additional MSEG table -> pool.size === 2
    const msegPreset = createPresetV2(
      {
        name: 'MSEG Lead',
        values: { cutoff: 2400 },
        resources: {
          osc: waveEntry,
          env: {
            kind: NODE_RESOURCE.MSEG_POINTS,
            slot: 0,
            meta: [1, 0, 2],
            data: sharedMseg,
          },
        },
      },
      pool,
    );
    assert.equal(pool.size, 2);
    presets.push(msegPreset);

    // Byte-accurate JSON bank round-trip
    const json = serializePresetBank(presets, pool);
    const rawParsed = JSON.parse(json);
    assert.equal(rawParsed.schemaVersion, 2);
    assert.equal(Object.keys(rawParsed.resourcePool).length, 2);
    assert.equal(rawParsed.presets.length, 51);

    const restored = parsePresetBank(json);
    assert.equal(restored.schemaVersion, 2);
    assert.equal(restored.pool.size, 2);
    assert.equal(restored.presets.length, 51);

    const restoredWave = restored.pool.get(h1);
    assert.ok(restoredWave, 'restored pool must contain wavetable digest');
    assert.equal(restoredWave.kind, NODE_RESOURCE.WAVETABLE);
    assert.equal(restoredWave.slot, 0);
    assert.deepEqual(Array.from(restoredWave.meta), [1, 128]);
    assert.deepEqual(
      new Uint8Array(restoredWave.data.buffer),
      new Uint8Array(sharedWave.buffer),
      'Float32 bytes must survive base64 JSON round-trip bit-for-bit',
    );

    const restoredMseg = restored.pool.get(msegPreset.resources.env);
    assert.ok(restoredMseg);
    assert.deepEqual(
      new Uint8Array(restoredMseg.data.buffer),
      new Uint8Array(sharedMseg.buffer),
      'MSEG Float32 bytes must survive JSON round-trip bit-for-bit',
    );

    // Verify encodeFloat32Base64 / decodeFloat32Base64 directly
    const roundTripped = decodeFloat32Base64(encodeFloat32Base64(sharedMseg));
    assert.deepEqual(new Uint8Array(roundTripped.buffer), new Uint8Array(sharedMseg.buffer));
  });

  it('parses legacy v1 preset arrays, v1 maps, and PresetV2 banks without breaking changes', () => {
    const v1Array = [
      { name: 'Init', values: { '/cutoff': 1200, '/res': 0.2 } },
      {
        name: 'Wobble',
        values: { '/cutoff': 600, '/res': 0.7 },
        modRoutes: [{ src: 'lfo1', dst: 'cutoff', amount: 0.4 }],
      },
    ];
    const parsedArr = parsePresetBank(v1Array);
    assert.equal(parsedArr.schemaVersion, 2);
    assert.equal(parsedArr.pool.size, 0);
    assert.equal(parsedArr.presets.length, 2);
    assert.equal(parsedArr.presets[0].name, 'Init');
    assert.equal(parsedArr.presets[0].values['/cutoff'], 1200);
    assert.equal(parsedArr.presets[1].modRoutes?.length, 1);

    const v1Map = {
      'Warm Bass': { cutoff: 320, res: 0.35 },
      'Acid Lead': {
        values: { cutoff: 2800, res: 0.85 },
        modRoutes: [{ src: 'lfo1', dst: 'cutoff', amount: 0.5 }],
      },
    };
    const parsedMap = parsePresetBank(JSON.stringify(v1Map));
    assert.equal(parsedMap.schemaVersion, 2);
    assert.equal(parsedMap.presets.length, 2);
    assert.equal(parsedMap.presets[0].name, 'Warm Bass');
    assert.equal(parsedMap.presets[0].values.cutoff, 320);
    assert.equal(parsedMap.presets[1].name, 'Acid Lead');
    assert.equal(parsedMap.presets[1].values.res, 0.85);
    assert.equal(parsedMap.presets[1].modRoutes?.length, 1);
  });

  it('wires PresetV2 deduplicated resourcePool into device.preset(), device.toProject(), and device.toProjectJson()', () => {
    const dev = createInstrument({ id: 'preset-v2-dev', name: 'PresetV2 Device' });
    const osc = dev.add('osc', wavetableOsc, { level: 0.5, table: 'Custom' });
    const filt = dev.add('filt', analogFilter, { cutoffHz: 1000, resonance: 0.3, mix: 1 });
    const modLfo = dev.add('lfo1', lfo, { waveform: 'sine', rate: 2 });
    dev.chain(osc, filt, dev.outputs.audio);
    dev.control('cutoff', filt.parameters.cutoffHz, { scale: 'log' });
    dev.control('res', filt.parameters.resonance);
    dev.control('table', osc.parameters.table);
    dev.modSource('lfo1', modLfo.outputs.out, { bipolar: true });

    const table = makeSineTable(64, 2);
    const resSpec = {
      kind: NODE_RESOURCE.WAVETABLE,
      slot: 0,
      meta: [1, 64],
      data: table,
    };

    dev.preset('Patch A', {
      category: 'Keys',
      tags: ['glass'],
      values: { cutoff: 1400, res: 0.25 },
      switches: { table: 'Custom' },
      modRoutes: [{ src: 'lfo1', dst: 'cutoff', amount: 0.3, scale: 'log' }],
      resources: { osc: resSpec },
    });
    dev.preset('Patch B', {
      category: 'Keys',
      values: { cutoff: 4200, res: 0.6 },
      switches: { table: 'Custom' },
      modRoutes: [{ src: 'lfo1', dst: 'cutoff', amount: 0.6, scale: 'log' }],
      resources: { osc: { ...resSpec, data: new Float32Array(table) } },
    });

    assert.equal(dev.resourcePool.size, 1, 'identical resource across presets must be pooled once');
    assert.equal(dev.presets.length, 2);
    assert.equal(dev.presets[0].schemaVersion, 2);
    assert.equal(dev.presets[0].resources.osc, dev.presets[1].resources.osc);
    assert.equal(dev.presets[0].switches['/table'], 8);

    const project = dev.toProject();
    assert.ok(project.resourcePool, 'toProject() must embed deduplicated resourcePool');
    assert.equal(Object.keys(project.resourcePool).length, 1);
    assert.equal(project.presets.length, 2);
    assert.equal(project.presets[0].schemaVersion, 2);
    assert.equal(project.presets[0].resources.osc, project.presets[1].resources.osc);

    const reparsed = JSON.parse(dev.toProjectJson());
    assert.deepEqual(reparsed.resourcePool, project.resourcePool);

    // v1-only device must not emit resourcePool (100% backwards-compatible)
    const v1Dev = createEffect({ id: 'v1-only-fx', name: 'V1 Only' });
    const f = v1Dev.add('f', analogFilter, { cutoffHz: 1000, mix: 1 });
    v1Dev.chain(v1Dev.inputs.audio, f, v1Dev.outputs.audio);
    v1Dev.control('cutoff', f.parameters.cutoffHz);
    v1Dev.preset('Bright', { cutoff: 5000 });
    assert.equal(v1Dev.toProject().resourcePool, undefined);
    assert.equal(v1Dev.toProject().presets[0].schemaVersion, undefined);
  });

  it('BrowserDeviceHost.loadPreset uploads pooled resources + applies values, switches & modRoutes, and player.exportPresetV2 round-trips cleanly', async () => {
    const tableA = makeSineTable(64, 1);
    const tableB = makeSineTable(64, 5);
    const msegPoints = new Float32Array([0, 0, 0, 0.3, 1, 0, 1, 0, 0]);

    const buildSynth = () => {
      const synth = createInstrument({ id: 'pc065-live-host', name: 'PC065 Live Host' });
      const osc = synth.add('osc', wavetableOsc, { level: 0.5, table: 'Custom', freqHz: 220 });
      const env = synth.add('env', mseg, { rateHz: 1 });
      const filt = synth.add('filt', analogFilter, { cutoffHz: 1000, resonance: 0.2, mix: 1 });
      const modLfo = synth.add('lfo1', lfo, { waveform: 'sine', rate: 3 });
      synth.chain(osc, filt, synth.outputs.audio);
      synth.control('cutoff', filt.parameters.cutoffHz, { scale: 'log' });
      synth.control('res', filt.parameters.resonance);
      synth.control('table', osc.parameters.table);
      synth.modSource('lfo1', modLfo.outputs.out, { bipolar: true, label: 'LFO 1' });
      synth.modSource('env', env.outputs.out, { bipolar: false, label: 'MSEG' });

      synth.preset('Pure Table', {
        category: 'Synth',
        tags: ['clean'],
        values: { cutoff: 1200, res: 0.2 },
        switches: { table: 'Custom' },
        modRoutes: [{ src: 'lfo1', dst: 'cutoff', amount: 0.25, scale: 'log' }],
        resources: {
          osc: { kind: NODE_RESOURCE.WAVETABLE, slot: 0, meta: [1, 64], data: tableA },
          env: { kind: NODE_RESOURCE.MSEG_POINTS, slot: 0, meta: [1, 0, 2], data: msegPoints },
        },
      });
      synth.preset('Harmonic Table', {
        category: 'Synth',
        tags: ['bright'],
        values: { cutoff: 4800, res: 0.65 },
        switches: { table: 'Custom' },
        modRoutes: [{ src: 'lfo1', dst: 'cutoff', amount: 0.7, bipolar: true, scale: 'log' }],
        resources: {
          osc: { kind: NODE_RESOURCE.WAVETABLE, slot: 0, meta: [1, 64], data: tableB },
          env: { kind: NODE_RESOURCE.MSEG_POINTS, slot: 0, meta: [1, 0, 2], data: msegPoints },
        },
      });
      return synth;
    };

    await withIframeAudioWorklet(async ({ ctx }) => {
      const host = new BrowserDeviceHost(ctx, { execution: 'worklet' });
      const uploadedCalls = [];
      const origUpload = host.uploadResource.bind(host);
      host.uploadResource = async (proc, opts) => {
        uploadedCalls.push({ proc, slot: opts.slot, kind: opts.kind, len: opts.data?.length ?? 0 });
        return origUpload(proc, opts);
      };

      try {
        await host.prepare(buildSynth());
        assert.equal(host.resourcePool.size, 3, 'two distinct wavetables + one shared MSEG');

        // Load declared PresetV2 by name
        await host.loadPreset('Harmonic Table');
        assert.ok(Math.abs(host.getControl('cutoff') - 4800) < 1e-2);
        assert.ok(Math.abs(host.getControl('res') - 0.65) < 1e-3);
        assert.equal(host.getControl('table'), 8);
        assert.equal(host.modRoutes.length, 1);
        assert.ok(Math.abs(host.modRoutes[0].amount - 0.7) < 1e-5);
        assert.equal(
          uploadedCalls.filter((c) => c.proc === 'osc' && c.kind === NODE_RESOURCE.WAVETABLE)
            .length,
          1,
          'loadPreset must upload pooled wavetable resource',
        );
        assert.equal(
          uploadedCalls.filter((c) => c.proc === 'env' && c.kind === NODE_RESOURCE.MSEG_POINTS)
            .length,
          1,
          'loadPreset must upload pooled MSEG resource',
        );

        // Export live state into a fresh pool and reload from external PresetV2
        const exportPool = createResourcePool();
        const exported = host.exportPresetV2('Saved Harmonic', {
          category: 'User',
          tags: ['exported'],
          pool: exportPool,
        });
        assert.equal(exported.schemaVersion, 2);
        assert.equal(exported.category, 'User');
        assert.deepEqual(exported.tags, ['exported']);
        assert.ok(Math.abs(exported.values.cutoff - 4800) < 1e-2);
        assert.equal(exported.switches.table, 8);
        assert.equal(exported.modRoutes.length, 1);
        assert.equal(exportPool.size, 2, 'exported pool must contain osc wavetable + env MSEG');

        // Change state, then load the external PresetV2 object with its pool
        await host.loadPreset('Pure Table');
        assert.ok(Math.abs(host.getControl('cutoff') - 1200) < 1e-2);

        uploadedCalls.length = 0;
        await host.loadPreset(exported, { pool: exportPool });
        assert.ok(Math.abs(host.getControl('cutoff') - 4800) < 1e-2);
        assert.equal(host.modRoutes.length, 1);
        assert.ok(Math.abs(host.modRoutes[0].amount - 0.7) < 1e-5);
        assert.equal(
          uploadedCalls.length,
          2,
          'external PresetV2 loadPreset must upload both pooled resources',
        );
      } finally {
        await host.close();
      }
    });

    // Verify startInstrument player forwards exportPresetV2 cleanly
    await withIframeAudioWorklet(async ({ ctx }) => {
      const player = await startInstrument(buildSynth(), {
        context: ctx,
        execution: 'worklet',
        waitForResume: false,
      });
      try {
        await player.loadPreset('Pure Table');
        const snap = player.exportPresetV2('From Player', { category: 'Live' });
        assert.equal(snap.schemaVersion, 2);
        assert.equal(snap.name, 'From Player');
        assert.equal(snap.category, 'Live');
        assert.ok(Math.abs(snap.values.cutoff - 1200) < 1e-2);
        assert.ok(snap.resourcePool && Object.keys(snap.resourcePool).length >= 2);
      } finally {
        await player.close();
      }
    });
  });
});

describe('PC-065: Tier 1 Playable Patch Morpher (1D / 2D / ModRoutes / Hysteresis / Smoothing)', () => {
  it('interpolates 1D linear & log-scaled controls, matched & unmatched modRoutes, and enforces switch hysteresis without chatter', () => {
    const controls = {
      cutoff: { min: 20, max: 20000, default: 1000, scale: 'log' },
      res: { min: 0, max: 1, default: 0.2, scale: 'linear' },
      sync: { min: 0, max: 1, default: 0, discrete: true },
    };

    const cornerA = createPresetV2({
      name: 'Corner A',
      values: { cutoff: 100, res: 0.1 },
      switches: { sync: 0 },
      modRoutes: [
        { src: 'lfo1', dst: 'cutoff', amount: 0.2, scale: 'log' },
        { src: 'env1', dst: 'res', amount: 0.8 }, // only in A -> fades to 0
      ],
    });
    const cornerB = createPresetV2({
      name: 'Corner B',
      values: { cutoff: 10000, res: 0.9 },
      switches: { sync: 1 },
      modRoutes: [
        { src: 'lfo1', dst: 'cutoff', amount: 0.8, scale: 'log' },
        { src: 'lfo2', dst: 'res', amount: -0.6 }, // only in B -> fades in from 0
      ],
    });

    const morpher = createPatchMorpher(null, {
      controls,
      corners: { a: cornerA, b: cornerB },
    });

    // Midpoint t = 0.5: log cutoff = sqrt(100 * 10000) = 1000 Hz, linear res = 0.5
    const mid = morpher.evaluate(0.5);
    assert.ok(
      Math.abs(mid.values.cutoff - 1000) < 1e-6,
      `expected log midpoint 1000, got ${mid.values.cutoff}`,
    );
    assert.ok(Math.abs(mid.values.res - 0.5) < 1e-9);

    const rMatched = mid.modRoutes.find((r) => r.src === 'lfo1' && r.dst === 'cutoff');
    const rFadeOut = mid.modRoutes.find((r) => r.src === 'env1' && r.dst === 'res');
    const rFadeIn = mid.modRoutes.find((r) => r.src === 'lfo2' && r.dst === 'res');
    assert.ok(Math.abs(rMatched.amount - 0.5) < 1e-9);
    assert.ok(Math.abs(rFadeOut.amount - 0.4) < 1e-9);
    assert.ok(Math.abs(rFadeIn.amount - -0.3) < 1e-9);

    // At t = 1.0, unmatched A route is faded cleanly to 0
    const end = morpher.evaluate(1.0);
    assert.equal(end.modRoutes.find((r) => r.src === 'env1').amount, 0);
    assert.ok(Math.abs(end.modRoutes.find((r) => r.src === 'lfo2').amount - -0.6) < 1e-9);

    // Discrete switch deadband hysteresis (0.45 / 0.55): zero chatter while scrubbing around 0.5
    assert.equal(morpher.setMorph(0.0).switches.sync, 0);
    for (const pos of [0.3, 0.45, 0.49, 0.5, 0.52, 0.54, 0.48, 0.549]) {
      assert.equal(
        morpher.setMorph(pos).switches.sync,
        0,
        `switch must stay latched at 0 before crossing 0.55 (pos=${pos})`,
      );
    }
    // Cross upper threshold 0.55 -> flips to 1
    assert.equal(morpher.setMorph(0.55).switches.sync, 1);

    // Jitter inside deadband 0.46..0.54 -> must stay latched at 1 (ZERO chatter!)
    let transitions = 0;
    let prev = 1;
    for (let i = 0; i < 40; i++) {
      const pos = i % 2 === 0 ? 0.46 : 0.54;
      const val = morpher.setMorph(pos).switches.sync;
      if (val !== prev) transitions++;
      prev = val;
    }
    assert.equal(transitions, 0, 'scrubbing inside [0.46, 0.54] must produce zero switch chatter');
    assert.equal(prev, 1);

    // Cross lower threshold 0.45 -> flips back to 0
    assert.equal(morpher.setMorph(0.45).switches.sync, 0);
    morpher.dispose();
  });

  it('bilinearly interpolates 2D XY 4-corner patches and steps deterministic exponential smoothing', () => {
    const controls = {
      cutoff: { min: 20, max: 20000, scale: 'linear' },
      drive: { min: 0, max: 1, scale: 'linear' },
    };
    const morpher = createPatchMorpher(null, {
      controls,
      smoothingMs: 50,
      autoTick: false,
      corners: {
        a: { values: { cutoff: 100, drive: 0.0 } }, // (0,0)
        b: { values: { cutoff: 500, drive: 1.0 } }, // (1,0)
        c: { values: { cutoff: 900, drive: 0.0 } }, // (0,1)
        d: { values: { cutoff: 1700, drive: 1.0 } }, // (1,1)
      },
    });

    // Exact 4 corners & bilinear center
    assert.equal(morpher.evaluate(0, 0).values.cutoff, 100);
    assert.equal(morpher.evaluate(1, 0).values.cutoff, 500);
    assert.equal(morpher.evaluate(0, 1).values.cutoff, 900);
    assert.equal(morpher.evaluate(1, 1).values.cutoff, 1700);
    // Center average: (100 + 500 + 900 + 1700) / 4 = 800, drive = 0.5
    const center = morpher.evaluate(0.5, 0.5);
    assert.ok(Math.abs(center.values.cutoff - 800) < 1e-9);
    assert.ok(Math.abs(center.values.drive - 0.5) < 1e-9);

    // Deterministic smoothing via step(dtMs)
    morpher.setMorphXY(1, 1);
    assert.equal(morpher.getPosition().x, 0);
    assert.equal(morpher.getPosition().settled, false);

    // After 1 time constant (50 ms): 1 - exp(-1) ~= 0.63212
    const s1 = morpher.step(50);
    const expectedAfterTau = 1 - Math.exp(-1);
    assert.ok(Math.abs(s1.x - expectedAfterTau) < 1e-5);
    assert.ok(Math.abs(s1.y - expectedAfterTau) < 1e-5);
    assert.equal(s1.settled, false);

    // Step until settled
    let last = s1;
    for (let i = 0; i < 40; i++) {
      last = morpher.step(25);
    }
    assert.equal(last.settled, true);
    assert.equal(morpher.getPosition().x, 1);
    assert.equal(morpher.getPosition().y, 1);
    morpher.dispose();
  });

  it('drives a live BrowserDeviceHost smoothly and removes faded-out unmatched modRoutes', async () => {
    const synth = createInstrument({ id: 'pc065-morph-live', name: 'Live Morphed Synth' });
    const osc = synth.add('osc', wavetableOsc, { level: 0.4, freqHz: 220 });
    const filt = synth.add('filt', analogFilter, { cutoffHz: 400, resonance: 0.2, mix: 1 });
    const lfo1 = synth.add('lfo1', lfo, { waveform: 'sine', rate: 2 });
    const lfo2 = synth.add('lfo2', lfo, { waveform: 'triangle', rate: 4 });
    synth.chain(osc, filt, synth.outputs.audio);
    synth.control('cutoff', filt.parameters.cutoffHz, { scale: 'log' });
    synth.control('res', filt.parameters.resonance);
    synth.modSource('lfo1', lfo1.outputs.out, { bipolar: true });
    synth.modSource('lfo2', lfo2.outputs.out, { bipolar: true });
    synth.preset(
      'Dark',
      { cutoff: 200, res: 0.1 },
      { modRoutes: [{ src: 'lfo1', dst: 'cutoff', amount: 0.5, scale: 'log' }] },
    );
    synth.preset(
      'Bright',
      { cutoff: 8000, res: 0.7 },
      { modRoutes: [{ src: 'lfo2', dst: 'res', amount: 0.4 }] },
    );

    await withIframeAudioWorklet(async ({ ctx }) => {
      const host = new BrowserDeviceHost(ctx, { execution: 'worklet' });
      try {
        await host.prepare(synth);
        const morpher = createPatchMorpher(host, {
          autoApply: false,
          corners: { a: 'Dark', b: 'Bright' },
        });

        morpher.setMorph(0.5);
        await morpher.apply();
        // Log midpoint of 200 and 8000 = sqrt(1_600_000) ~= 1264.91 Hz
        assert.ok(Math.abs(host.getControl('cutoff') - Math.sqrt(200 * 8000)) < 0.5);
        assert.ok(Math.abs(host.getControl('res') - 0.4) < 1e-3);
        assert.equal(host.modRoutes.length, 2);

        // Move to 1.0 -> lfo1->cutoff fades to 0 and is removed cleanly
        morpher.setMorph(1.0);
        await morpher.apply();
        assert.ok(Math.abs(host.getControl('cutoff') - 8000) < 0.5);
        assert.equal(host.modRoutes.length, 1);
        assert.equal(host.modRoutes[0].src, 'lfo2');
        assert.ok(Math.abs(host.modRoutes[0].amount - 0.4) < 1e-4);
        morpher.dispose();
      } finally {
        await host.close();
      }
    });
  });
});

describe('PC-065: Tier 2 Structural / Spectral Patch Morph Combinator (headless Wasm audio)', () => {
  it('mode "crossfade" builds an equal-power morphable Device with automatable + modulatable morph control and renders finite non-silent audio', async () => {
    const inst = createInstrument({ id: 'pc065-xfade-morph', name: 'Equal-Power Patch Morph' });
    const oscA = inst.add('oscA', oscillator, { waveform: 'sine', frequency: 220, level: 0.5 });
    const oscB = inst.add('oscB', oscillator, { waveform: 'sine', frequency: 660, level: 0.5 });
    const modLfo = inst.add('lfo1', lfo, { waveform: 'sine', rate: 2 });

    const morphed = createSpectralPatchMorph(inst, {
      mode: 'crossfade',
      audioA: oscA,
      audioB: oscB,
      controlName: 'morph',
      label: 'Patch Morph',
      default: 0,
      connectOutput: true,
    });
    assert.equal(morphed.mode, 'crossfade');
    assert.ok(morphed.control, 'must expose first-class morph control');
    assert.equal(morphed.control.min, 0);
    assert.equal(morphed.control.max, 1);

    // Verify morph control can be wired to modRoute cleanly
    inst.modSource('lfo1', modLfo.outputs.out, { bipolar: true });
    inst.modRoute('lfo1', morphed.control, { amount: 0.0 });
    assert.equal(inst.validate().valid, true);

    const [atA, atMid, atB] = await Promise.all([
      renderDevice(inst, { seconds: 0.25, controls: { morph: 0 } }),
      renderDevice(inst, { seconds: 0.25, controls: { morph: 0.5 } }),
      renderDevice(inst, { seconds: 0.25, controls: { morph: 1 } }),
    ]);

    for (const [label, res] of [
      ['A', atA],
      ['Mid', atMid],
      ['B', atB],
    ]) {
      const stats = analyzeAudio(res.outputs, 48000);
      assert.equal(stats.nanCount + stats.infCount, 0, `${label} must be finite`);
      assert.equal(stats.silent, false, `${label} must be non-silent`);
      assert.ok(stats.rms > 0.15, `${label} expected strong audible signal, got rms=${stats.rms}`);
    }

    const tailA = atA.outputs[0].subarray(2048);
    const tailMid = atMid.outputs[0].subarray(2048);
    const tailB = atB.outputs[0].subarray(2048);

    // At morph=0 -> 220 Hz dominates; at morph=1 -> 660 Hz dominates; at morph=0.5 -> equal-power (~0.7071x each)
    const a220 = dftMagnitude(tailA, 220);
    const a660 = dftMagnitude(tailA, 660);
    const b220 = dftMagnitude(tailB, 220);
    const b660 = dftMagnitude(tailB, 660);
    const mid220 = dftMagnitude(tailMid, 220);
    const mid660 = dftMagnitude(tailMid, 660);

    assert.ok(a220 > 0.3, `expected 220 Hz at morph=0, got ${a220}`);
    assert.ok(a660 < 0.01, `expected negligible 660 Hz at morph=0, got ${a660}`);
    assert.ok(b660 > 0.3, `expected 660 Hz at morph=1, got ${b660}`);
    assert.ok(b220 < 0.01, `expected negligible 220 Hz at morph=1, got ${b220}`);

    const ratioA = mid220 / a220;
    const ratioB = mid660 / b660;
    assert.ok(
      Math.abs(ratioA - Math.SQRT1_2) < 0.03,
      `expected equal-power cos(pi/4) ~= 0.7071 for A at midpoint, got ${ratioA}`,
    );
    assert.ok(
      Math.abs(ratioB - Math.SQRT1_2) < 0.03,
      `expected equal-power sin(pi/4) ~= 0.7071 for B at midpoint, got ${ratioB}`,
    );
    const rmsA = analyzeAudio(atA.outputs, 48000).rms;
    const rmsMid = analyzeAudio(atMid.outputs, 48000).rms;
    const rmsB = analyzeAudio(atB.outputs, 48000).rms;
    assert.ok(
      Math.abs(rmsMid - rmsA) < 0.01 && Math.abs(rmsMid - rmsB) < 0.01,
      `expected constant equal-power RMS across morph (A=${rmsA}, mid=${rmsMid}, B=${rmsB})`,
    );
  });

  it('mode "spectral" cross-synthesizes SignalKind::Partials streams (partialSet & temporalResynth -> partialMorph -> sineBank) in headless Wasm', async () => {
    const inst = createInstrument({ id: 'pc065-spectral-morph', name: 'Spectral Patch Morph' });
    const setA = inst.add('timbreA', partialSet).partials({
      fundamental: 220,
      partials: [
        { frequency: 220, amplitude: 0.9 },
        { frequency: 440, amplitude: 0.15 },
      ],
    });
    const setB = inst.add('timbreB', partialSet).partials({
      fundamental: 220,
      partials: [
        { frequency: 220, amplitude: 0.15 },
        { frequency: 880, amplitude: 0.9 },
      ],
    });

    const spec = createSpectralPatchMorph(inst, {
      mode: 'spectral',
      partialsA: setA,
      partialsB: setB,
      frequency: 220,
      amplitude: 0.7,
      curve: 'Equal power',
      controlName: 'morph',
      connectOutput: true,
    });
    assert.equal(spec.mode, 'spectral');
    assert.ok(spec.control);
    assert.ok(spec.morphNode);
    assert.ok(spec.bank);
    assert.equal(inst.validate().valid, true);

    const [atA, atMid, atB] = await Promise.all([
      renderDevice(inst, { seconds: 0.25, controls: { morph: 0 } }),
      renderDevice(inst, { seconds: 0.25, controls: { morph: 0.5 } }),
      renderDevice(inst, { seconds: 0.25, controls: { morph: 1 } }),
    ]);

    for (const [label, res] of [
      ['spectral A', atA],
      ['spectral Mid', atMid],
      ['spectral B', atB],
    ]) {
      const stats = analyzeAudio(res.outputs, 48000);
      assert.equal(stats.nanCount + stats.infCount, 0, `${label} must be finite`);
      assert.equal(stats.silent, false, `${label} must be non-silent`);
    }

    assert.equal(compareAudio(atA.outputs, atB.outputs, 48000).audibleDifference, true);
    assert.equal(compareAudio(atA.outputs, atMid.outputs, 48000).audibleDifference, true);
    assert.equal(compareAudio(atMid.outputs, atB.outputs, 48000).audibleDifference, true);

    // Also verify temporalResynth framesA/framesB shorthand lowers & renders cleanly
    const temporalInst = createInstrument({
      id: 'pc065-temporal-morph',
      name: 'Temporal Spectral Morph',
    });
    const framesA = preparePartialTracks(
      [
        [{ id: 'p1', frequency: 220, amplitude: 0.8 }],
        [{ id: 'p1', frequency: 330, amplitude: 0.8 }],
      ],
      { fundamental: 220 },
    ).targets;
    const framesB = preparePartialTracks(
      [
        [{ id: 'p1', frequency: 660, amplitude: 0.8 }],
        [{ id: 'p1', frequency: 880, amplitude: 0.8 }],
      ],
      { fundamental: 220 },
    ).targets;

    createSpectralPatchMorph(temporalInst, {
      mode: 'spectral',
      framesA,
      framesB,
      frequency: 220,
      amplitude: 0.6,
      connectOutput: true,
    });
    assert.equal(temporalInst.validate().valid, true);
    const temporalOut = await renderDevice(temporalInst, {
      seconds: 0.25,
      controls: { morph: 0.5 },
    });
    const temporalStats = analyzeAudio(temporalOut.outputs, 48000);
    assert.equal(temporalStats.nanCount + temporalStats.infCount, 0);
    assert.equal(temporalStats.silent, false);
  });
});
