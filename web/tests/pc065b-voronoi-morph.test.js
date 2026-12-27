import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { describe, it } from 'node:test';
import {
  applyQualityPruning,
  computeVoronoiCells,
  createPatchMorpher,
  createVoronoiField,
  MAX_VORONOI_SITES,
  QUALITY_TIER,
  solveVoronoiWeights,
} from '../../packages/manifold/index.js';
import {
  createPresetV2,
  createResourcePool,
  parsePresetBank,
  serializePresetBank,
} from '../../packages/manifold/experimental/preset-v2.js';
import * as voronoiSubpath from '../../packages/manifold/voronoi-morph.js';

function haltonSites(n) {
  function radicalInverse(idx, base) {
    let f = 1;
    let r = 0;
    let k = idx;
    while (k > 0) {
      f /= base;
      r += f * (k % base);
      k = Math.floor(k / base);
    }
    return r;
  }
  const sites = [];
  for (let k = 1; k <= n; k++) {
    sites.push({
      id: `s${k - 1}`,
      x: Math.fround(0.05 + 0.9 * radicalInverse(k, 2)),
      y: Math.fround(0.05 + 0.9 * radicalInverse(k, 3)),
    });
  }
  return sites;
}

function popcount(mask) {
  let n = mask >>> 0;
  let c = 0;
  while (n !== 0) {
    c += n & 1;
    n >>>= 1;
  }
  return c;
}

describe('PC-065b: Exact 2D Voronoi / Sibson Natural Neighbor Weight Solver', () => {
  it('re-exports voronoi-morph cleanly and stays PsychoScript-sandbox-safe (no Symbol.for)', () => {
    assert.equal(voronoiSubpath.MAX_VORONOI_SITES, MAX_VORONOI_SITES);
    assert.equal(typeof voronoiSubpath.solveVoronoiWeights, 'function');
    const src = readFileSync(
      new URL('../../packages/manifold/voronoi-morph.js', import.meta.url),
      'utf8',
    );
    assert.equal(src.includes('Symbol.for'), false, 'voronoi-morph.js must never use Symbol.for');
  });

  it('handles N=1 gracefully and guarantees exact site centers & partition of unity across N=2..16', () => {
    const single = solveVoronoiWeights([{ id: 'only', x: 0.3, y: 0.7 }], 0.9, 0.1);
    assert.deepEqual(single.weights, [1]);
    assert.deepEqual(single.siteIds, ['only']);
    assert.equal(single.activeMask, 1);
    assert.equal(single.prunedMask, 0);

    for (const n of [2, 3, 5, 8, 12, 16]) {
      const sites = haltonSites(n);
      const field = createVoronoiField(sites);
      const cells = computeVoronoiCells(sites);
      assert.equal(cells.length, n);

      // Exact 1.0 at every site center.
      for (let i = 0; i < n; i++) {
        const res = field.evaluate(sites[i].x, sites[i].y, QUALITY_TIER.STUDIO);
        assert.equal(res.weights.length, n);
        assert.equal(res.activeMask, 1 << i);
        assert.equal(res.prunedMask, 0);
        for (let j = 0; j < n; j++) {
          const expected = i === j ? 1 : 0;
          assert.ok(
            Math.abs(res.weights[j] - expected) < 1e-6,
            `N=${n} center ${i} w[${j}]=${res.weights[j]}`,
          );
        }
      }

      // Partition of unity across a grid for all quality tiers.
      for (let gx = 0; gx <= 6; gx++) {
        for (let gy = 0; gy <= 6; gy++) {
          const qx = gx / 6;
          const qy = gy / 6;
          for (const tier of [QUALITY_TIER.STUDIO, QUALITY_TIER.LIVE, QUALITY_TIER.ECO]) {
            const res = field.evaluate(qx, qy, tier);
            const sum = res.weights.reduce((a, b) => a + b, 0);
            assert.ok(Math.abs(sum - 1) < 1e-5, `N=${n} tier=${tier} (${qx},${qy}) sum=${sum}`);
            assert.equal(res.activeMask & res.prunedMask, 0);
            if (tier === QUALITY_TIER.ECO) {
              assert.ok(
                popcount(res.activeMask) <= 2,
                `Eco must keep <= 2 active sites (got ${popcount(res.activeMask)})`,
              );
              for (const w of res.weights) {
                assert.ok(w === 0 || w >= 0.08 - 1e-9);
              }
            }
          }
        }
      }
    }
  });

  it('guarantees strict sparsity (non-neighbors strictly 0) and C1 smoothness across Voronoi edges', () => {
    // 4x4 grid (16 sites) -> query at (0.25, 0.25) only activates immediate 4 neighbors.
    const grid = [];
    for (let row = 0; row < 4; row++) {
      for (let col = 0; col < 4; col++) {
        grid.push({
          id: `g_${row}_${col}`,
          x: 0.125 + col * 0.25,
          y: 0.125 + row * 0.25,
        });
      }
    }
    const res = solveVoronoiWeights(grid, 0.25, 0.25, QUALITY_TIER.STUDIO);
    const expectedNeighbors = new Set([0, 1, 4, 5]);
    for (let i = 0; i < 16; i++) {
      if (expectedNeighbors.has(i)) {
        assert.ok(Math.abs(res.weights[i] - 0.25) < 1e-6, `neighbor ${i}: ${res.weights[i]}`);
      } else {
        assert.equal(res.weights[i], 0, `non-neighbor ${i} must be strictly 0`);
      }
    }
    assert.equal(res.activeMask, (1 << 0) | (1 << 1) | (1 << 4) | (1 << 5));

    // C1 smoothness across bisector x = 0.50 between (0.25, 0.37) and (0.75, 0.37).
    const edgeField = createVoronoiField([
      { id: 'left', x: 0.25, y: 0.37 },
      { id: 'right', x: 0.75, y: 0.37 },
      { id: 'bot', x: 0.5, y: 0.1 },
      { id: 'top', x: 0.5, y: 0.9 },
    ]);
    const steps = 200;
    const dx = 0.3 / steps;
    const samples = [];
    for (let k = 0; k <= steps; k++) {
      samples.push(edgeField.evaluate(0.35 + k * dx, 0.37, QUALITY_TIER.STUDIO).weights[0]);
    }
    let maxD1 = 0;
    let maxD2 = 0;
    for (let k = 1; k < samples.length; k++) {
      maxD1 = Math.max(maxD1, Math.abs(samples[k] - samples[k - 1]));
    }
    for (let k = 1; k < samples.length - 1; k++) {
      maxD2 = Math.max(maxD2, Math.abs(samples[k + 1] - 2 * samples[k] + samples[k - 1]));
    }
    assert.ok(maxD1 < 0.01, `expected no jump across Voronoi edge, maxD1=${maxD1}`);
    assert.ok(maxD2 < 1e-4, `expected C1 continuous derivative, maxD2=${maxD2}`);
  });

  it('prunes Live (< 2%) and Eco (top-2 & < 8%) cleanly with exact activeMask / prunedMask', () => {
    const sites = [
      { id: 'a', x: 0.2, y: 0.5 },
      { id: 'b', x: 0.8, y: 0.5 },
      { id: 'c', x: 0.5, y: 0.1 },
      { id: 'd', x: 0.5, y: 0.9 },
    ];
    // Synthetic raw weight distribution verifying exact thresholds.
    const raw = {
      weights: [0.5, 0.42, 0.065, 0.015],
      siteIds: ['a', 'b', 'c', 'd'],
      activeMask: 0b1111,
      prunedMask: 0,
    };

    const live = applyQualityPruning(raw, sites, 0.45, 0.5, QUALITY_TIER.LIVE);
    // Live zeroes 0.015 (< 0.02) and re-normalizes [0.5, 0.42, 0.065] -> sum 0.985.
    assert.equal(live.weights[3], 0);
    assert.ok(Math.abs(live.weights[0] - 0.5 / 0.985) < 1e-9);
    assert.ok(Math.abs(live.weights[1] - 0.42 / 0.985) < 1e-9);
    assert.ok(Math.abs(live.weights[2] - 0.065 / 0.985) < 1e-9);
    assert.equal(live.activeMask, 0b0111);
    assert.equal(live.prunedMask, 0b1000);

    const eco = applyQualityPruning(raw, sites, 0.45, 0.5, QUALITY_TIER.ECO);
    // Eco keeps top-2 ([0.5, 0.42]) and prunes c & d -> re-normalized [0.5/0.92, 0.42/0.92, 0, 0].
    assert.equal(eco.weights[2], 0);
    assert.equal(eco.weights[3], 0);
    assert.ok(Math.abs(eco.weights[0] - 0.5 / 0.92) < 1e-9);
    assert.ok(Math.abs(eco.weights[1] - 0.42 / 0.92) < 1e-9);
    assert.equal(eco.activeMask, 0b0011);
    assert.equal(eco.prunedMask, 0b1100);

    // Eco also prunes the 2nd site if its weight < 0.08!
    const dominantRaw = {
      weights: [0.91, 0.05, 0.04, 0],
      siteIds: ['a', 'b', 'c', 'd'],
      activeMask: 0b0111,
      prunedMask: 0,
    };
    const ecoDom = applyQualityPruning(dominantRaw, sites, 0.21, 0.5, QUALITY_TIER.ECO);
    assert.deepEqual(ecoDom.weights, [1, 0, 0, 0]);
    assert.equal(ecoDom.activeMask, 0b0001);
    assert.equal(ecoDom.prunedMask, 0b0110);
  });

  it('matches Rust solve_sibson_weights bit-for-bit on activeMask/prunedMask and within 1e-6 across N=2..16', () => {
    const golden = [
      { n: 2, tier: 0, activeMask: 3, prunedMask: 0, weights: [0.3540151, 0.6459849] },
      { n: 3, tier: 0, activeMask: 7, prunedMask: 0, weights: [0.2327495, 0.6862399, 0.0810106] },
      { n: 3, tier: 2, activeMask: 3, prunedMask: 4, weights: [0.2532668, 0.7467332, 0] },
      {
        n: 5,
        tier: 0,
        activeMask: 27,
        prunedMask: 0,
        weights: [0.2207105, 0.4805142, 0, 0.0122145, 0.2865608],
      },
      {
        n: 5,
        tier: 1,
        activeMask: 19,
        prunedMask: 8,
        weights: [0.2234397, 0.4864561, 0, 0, 0.2901043],
      },
      { n: 5, tier: 2, activeMask: 18, prunedMask: 9, weights: [0, 0.626424, 0, 0, 0.373576] },
      {
        n: 8,
        tier: 0,
        activeMask: 91,
        prunedMask: 0,
        weights: [0.2206617, 0.4805726, 0, 0.012216, 0.2864835, 0, 0.0000661, 0],
      },
      {
        n: 8,
        tier: 1,
        activeMask: 19,
        prunedMask: 72,
        weights: [0.2234056, 0.4865485, 0, 0, 0.2900459, 0, 0, 0],
      },
      {
        n: 8,
        tier: 2,
        activeMask: 18,
        prunedMask: 73,
        weights: [0, 0.6265155, 0, 0, 0.3734845, 0, 0, 0],
      },
      {
        n: 12,
        tier: 0,
        activeMask: 595,
        prunedMask: 0,
        weights: [0.1592306, 0.4451077, 0, 0, 0.3089103, 0, 0.0000713, 0, 0, 0.08668, 0, 0],
      },
      {
        n: 12,
        tier: 1,
        activeMask: 531,
        prunedMask: 64,
        weights: [0.159242, 0.4451395, 0, 0, 0.3089323, 0, 0, 0, 0, 0.0866862, 0, 0],
      },
      {
        n: 12,
        tier: 2,
        activeMask: 18,
        prunedMask: 577,
        weights: [0, 0.5903145, 0, 0, 0.4096855, 0, 0, 0, 0, 0, 0, 0],
      },
      {
        n: 16,
        tier: 0,
        activeMask: 12819,
        prunedMask: 0,
        weights: [
          0.0928165, 0.3504044, 0, 0, 0.0928852, 0, 0, 0, 0, 0.1163312, 0, 0, 0.1225452, 0.2250174,
          0, 0,
        ],
      },
      {
        n: 16,
        tier: 2,
        activeMask: 8194,
        prunedMask: 4625,
        weights: [0, 0.6089523, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0.3910477, 0, 0],
      },
    ];

    const qx = Math.fround(0.42);
    const qy = Math.fround(0.61);
    for (const row of golden) {
      const res = solveVoronoiWeights(haltonSites(row.n), qx, qy, row.tier);
      assert.equal(res.activeMask, row.activeMask, `N=${row.n} tier=${row.tier} activeMask`);
      assert.equal(res.prunedMask, row.prunedMask, `N=${row.n} tier=${row.tier} prunedMask`);
      for (let i = 0; i < row.n; i++) {
        assert.ok(
          Math.abs(res.weights[i] - row.weights[i]) < 1e-6,
          `N=${row.n} tier=${row.tier} w[${i}]=${res.weights[i]} expected ${row.weights[i]}`,
        );
      }
    }
  });
});

describe('PC-065b: createPatchMorpher Voronoi N-Site Mode, Live Edits & Eco Smoothing', () => {
  it('supports sites initialization, live addSite/moveSite/removeSite, log/linear interp, modRoutes, and switch hysteresis', () => {
    const controls = {
      cutoff: { min: 20, max: 20000, scale: 'log' },
      res: { min: 0, max: 1, scale: 'linear' },
      mode: { min: 0, max: 3, discrete: true },
    };

    const pWarm = createPresetV2({
      name: 'Warm',
      values: { cutoff: 200, res: 0.1 },
      switches: { mode: 0 },
      modRoutes: [{ src: 'lfo1', dst: 'cutoff', amount: 0.1 }],
    });
    const pBright = createPresetV2({
      name: 'Bright',
      values: { cutoff: 2000, res: 0.5 },
      switches: { mode: 1 },
      modRoutes: [{ src: 'lfo1', dst: 'cutoff', amount: 0.5 }],
    });
    const pGlass = createPresetV2({
      name: 'Glass',
      values: { cutoff: 800, res: 0.7 },
      switches: { mode: 2 },
      modRoutes: [{ src: 'lfo1', dst: 'cutoff', amount: 0.3 }],
    });
    const pAcid = createPresetV2({
      name: 'Acid',
      values: { cutoff: 8000, res: 0.9 },
      switches: { mode: 3 },
      modRoutes: [{ src: 'lfo1', dst: 'cutoff', amount: 0.9 }],
    });

    const morpher = createPatchMorpher(null, {
      controls,
      presets: [pWarm, pBright, pGlass, pAcid],
      sites: [
        { id: 'warm', x: 0.2, y: 0.2, preset: 'Warm' },
        { id: 'bright', x: 0.8, y: 0.2, preset: 'Bright' },
        { id: 'glass', x: 0.2, y: 0.8, preset: 'Glass' },
        { id: 'acid', x: 0.8, y: 0.8, preset: 'Acid' },
      ],
    });

    assert.equal(morpher.getPosition().mode, 'voronoi');
    assert.equal(morpher.getSites().length, 4);

    // Exact site center.
    const atWarm = morpher.setMorphXY(0.2, 0.2);
    assert.equal(atWarm.mode, 'voronoi');
    assert.ok(Math.abs(atWarm.values.cutoff - 200) < 1e-6);
    assert.equal(atWarm.switches.mode, 0);
    assert.equal(morpher.getSiteWeights().activeMask, 1 << 0);

    // Symmetric center (0.5, 0.5) -> equal 0.25 weights; log cutoff = (200*2000*800*8000)^(1/4).
    const atCenter = morpher.setMorphXY(0.5, 0.5);
    const expectedLogCutoff = Math.pow(200 * 2000 * 800 * 8000, 0.25);
    assert.ok(Math.abs(atCenter.values.cutoff - expectedLogCutoff) < 1e-5);
    assert.ok(Math.abs(atCenter.values.res - 0.55) < 1e-6);
    assert.ok(Math.abs(atCenter.modRoutes[0].amount - 0.45) < 1e-6);
    // Hysteresis: max weight at center is 0.25 < 0.55 so mode stays latched at 0!
    assert.equal(atCenter.switches.mode, 0);

    // Move to Acid (0.8, 0.8) -> weight 1.0 >= 0.55 -> switches to 3; return to center -> stays latched at 3!
    assert.equal(morpher.setMorphXY(0.8, 0.8).switches.mode, 3);
    assert.equal(morpher.setMorphXY(0.5, 0.5).switches.mode, 3);

    // Live addSite at (0.5, 0.5).
    morpher.addSite({
      id: 'lead',
      x: 0.5,
      y: 0.5,
      preset: { values: { cutoff: 5000, res: 0.85 }, switches: { mode: 2 } },
    });
    assert.equal(morpher.getSites().length, 5);
    assert.ok(Math.abs(morpher.evaluate(0.5, 0.5).values.cutoff - 5000) < 1e-5);

    // Live moveSite("lead", 0.35, 0.35).
    morpher.moveSite('lead', 0.35, 0.35);
    assert.ok(Math.abs(morpher.evaluate(0.35, 0.35).values.cutoff - 5000) < 1e-5);

    // Live removeSite("lead").
    morpher.removeSite('lead');
    assert.equal(morpher.getSites().length, 4);
    assert.ok(Math.abs(morpher.evaluate(0.5, 0.5).values.cutoff - expectedLogCutoff) < 1e-5);
    morpher.dispose();
  });

  it('auto-reads target.getQualityReport().effectiveTier and smoothly ramps weights on Studio <-> Eco switches', () => {
    let reportedTier = QUALITY_TIER.STUDIO;
    const appliedControls = [];
    const mockTarget = {
      ready: true,
      controls: { cutoff: { min: 20, max: 20000, scale: 'linear' } },
      getQualityReport: () => ({ effectiveTier: reportedTier }),
      setControls: (vals) => {
        appliedControls.push(vals);
      },
    };

    const morpher = createPatchMorpher(mockTarget, {
      smoothingMs: 25,
      autoTick: false,
      initialX: 0.48,
      initialY: 0.49,
      sites: [
        { id: 's0', x: 0.2, y: 0.2, preset: { values: { cutoff: 200 } } },
        { id: 's1', x: 0.8, y: 0.2, preset: { values: { cutoff: 1200 } } },
        { id: 's2', x: 0.2, y: 0.8, preset: { values: { cutoff: 2200 } } },
        { id: 's3', x: 0.8, y: 0.8, preset: { values: { cutoff: 4200 } } },
      ],
    });

    // Initially settled in Studio with all 4 sites active.
    assert.equal(popcount(morpher.getSiteWeights().activeMask), 4);

    // Switch host report to Eco (2) without calling setQualityTier explicitly!
    reportedTier = QUALITY_TIER.ECO;
    const firstStep = morpher.step(5);
    // Smooth transition: weights move partially (no instant jump to 2 sites in 5ms).
    assert.equal(firstStep.settled, false);
    assert.ok(popcount(morpher.getSiteWeights().activeMask) > 2);

    // Step until settled: inactive pruned sites converge cleanly to exact 0.0!
    let snap = firstStep;
    for (let i = 0; i < 60; i++) {
      snap = morpher.step(10);
    }
    assert.equal(snap.settled, true);
    const ecoW = morpher.getSiteWeights();
    assert.equal(popcount(ecoW.activeMask), 2);
    assert.equal(popcount(ecoW.prunedMask), 2);
    assert.ok(Math.abs(ecoW.weights.reduce((a, b) => a + b, 0) - 1) < 1e-5);
    assert.ok(appliedControls.length > 10);

    // Explicit setQualityTier('studio') smoothly brings all 4 sites back!
    morpher.setQualityTier('studio');
    for (let i = 0; i < 60; i++) {
      snap = morpher.step(10);
    }
    assert.equal(snap.settled, true);
    assert.equal(popcount(morpher.getSiteWeights().activeMask), 4);
    assert.equal(morpher.getSiteWeights().prunedMask, 0);
    morpher.dispose();
  });
});

describe('PC-065b: PresetV2 & Bank Serialization of Voronoi Morph Sites', () => {
  it('round-trips optional sites layout on PresetV2 records and preset banks', () => {
    const pool = createResourcePool();
    const layout = [
      { id: 'nw', x: 0.15, y: 0.2, presetName: 'Warm' },
      { id: 'ne', x: 0.85, y: 0.2, presetName: 'Bright' },
      { id: 's', x: 0.5, y: 0.85, presetName: 'Glass' },
    ];

    const p1 = createPresetV2({ name: 'Warm', values: { cutoff: 400 } }, pool);
    const p2 = createPresetV2({ name: 'Bright', values: { cutoff: 4000 } }, pool);
    const pScene = createPresetV2(
      {
        name: 'Morph Scene',
        values: { cutoff: 1200 },
        sites: layout,
      },
      pool,
    );

    assert.equal(p1.sites, undefined, 'presets without sites omit the field');
    assert.deepEqual(pScene.sites, layout);

    const json = serializePresetBank([p1, p2, pScene], pool, { sites: layout });
    const parsed = parsePresetBank(json);
    assert.deepEqual(parsed.sites, layout);
    assert.equal(parsed.presets[0].sites, undefined);
    assert.deepEqual(parsed.presets[2].sites, layout);

    // Rust camelCase alias `morphSites` also parses cleanly into `sites`.
    const rustShaped = createPresetV2({
      name: 'From Rust',
      values: { cutoff: 800 },
      morphSites: layout,
    });
    assert.deepEqual(rustShaped.sites, layout);
  });
});
