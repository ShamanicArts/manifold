// Portable scripted granular instrument (`#62`, built on `#48` & `#54`).
// Uses 100% original deterministic synthetic stereo harmonic-pad PCM embedded
// into `manifold/sample-instrument`, processed through `manifold/granulator`
// with bounded grain density/size/unison/rates, paired with a companion
// `manifold.asset-provenance` v1 manifest and missing-sample refusal fixture.

import { createHash } from 'node:crypto';
import { writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import {
  createInstrument,
  gain,
  granulator,
  sampleInstrument,
  svf,
} from '../../packages/manifold/creative.js';
import { createDevicePackage } from '../../packages/manifold/package.js';

const SOURCE_RATE = 48_000;
const SOURCE_FRAMES = 8_192; // 170.7 ms @ 48 kHz = 65,536 bytes stereo f32le

/** Deterministic original generated stereo harmonic-chime PCM (zero external assets). */
export function generateGranularSourcePcm() {
  const interleaved = new Float32Array(SOURCE_FRAMES * 2);
  const f0 = 220.0; // A3
  for (let i = 0; i < SOURCE_FRAMES; i++) {
    const t = i / SOURCE_RATE;
    const attack = Math.min(1.0, i / 48.0);
    const decay = Math.exp(-t * 5.5);
    const l =
      0.48 * Math.sin(2 * Math.PI * f0 * t) +
      0.26 * Math.sin(2 * Math.PI * f0 * 2.0 * t + 0.15) +
      0.16 * Math.sin(2 * Math.PI * f0 * 3.0 * t + 0.4) +
      0.08 * Math.sin(2 * Math.PI * f0 * 5.0 * t);
    const r =
      0.48 * Math.sin(2 * Math.PI * f0 * t + 0.22) +
      0.26 * Math.sin(2 * Math.PI * f0 * 2.0 * t + 0.5) +
      0.16 * Math.sin(2 * Math.PI * f0 * 3.0 * t + 0.85) +
      0.08 * Math.sin(2 * Math.PI * f0 * 5.0 * t + 0.3);
    interleaved[i * 2] = attack * decay * l;
    interleaved[i * 2 + 1] = attack * decay * r;
  }
  return interleaved;
}

export function createGranularCloud() {
  const synth = createInstrument({ id: 'granular-cloud', name: 'Granular Glass Cloud' });

  const source = synth.add('source', sampleInstrument, {
    rootNote: 57,
    keyTracking: 1.0,
    level: 0.45,
    speed: 1.0,
    reverse: 0,
    oneShot: 0,
    playStart: 0.0,
    loopStart: 0.05,
    loopEnd: 0.95,
    crossfade: 0.08,
    release: 0.12,
    unison: 2, // Bounded voice unison (max exposed 4)
    detune: 6.0,
    spread: 0.45,
  });

  const cloud = synth.add('cloud', granulator, {
    grainSize: 75.0,
    density: 18.0,
    position: 0.35,
    pitch: 0.0,
    spray: 0.0,
    wetMix: 0.65,
    freeze: 0.0,
    envelope: 0,
    enabled: 1,
    regionStart: 0.0,
    regionEnd: 1.0,
  });

  const tone = synth.add('tone', svf, {
    mode: 'lowpass',
    cutoff: 7800,
    resonance: 0.18,
  });

  const master = synth.add('master', gain, { level: 0.85 });

  synth.connect(synth.inputs.midi, source.inputs.midi);
  synth.chain(source, cloud, tone, master, synth.outputs.audio);

  const controls = synth.expose('Granular Engine', {
    grainSize: [
      cloud.parameters.grainSize,
      { label: 'Grain Size', min: 10.0, max: 350.0, unit: 'ms' },
    ],
    density: [cloud.parameters.density, { label: 'Grain Density', min: 2.0, max: 60.0, unit: 'Hz' }],
    position: [cloud.parameters.position, { label: 'Scan Position', min: 0.0, max: 1.0 }],
    pitch: [cloud.parameters.pitch, { label: 'Grain Pitch', min: -12.0, max: 12.0, unit: 'st' }],
    spray: [cloud.parameters.spray, { label: 'Spray', min: 0.0, max: 0.6 }],
    wetMix: [cloud.parameters.wetMix, { label: 'Cloud Mix', min: 0.0, max: 1.0 }],
    freeze: [cloud.parameters.freeze, { label: 'Freeze' }],
    unison: [source.parameters.unison, { label: 'Unison Voices', min: 1, max: 4 }],
    speed: [source.parameters.speed, { label: 'Source Rate', min: 0.5, max: 2.0 }],
    toneCutoff: [
      tone.parameters.cutoff,
      { label: 'Tone Cutoff', min: 350.0, max: 16000.0, unit: 'Hz', scale: 'log' },
    ],
    outputLevel: [master.parameters.level, { label: 'Output Level', min: 0.0, max: 1.2 }],
  });

  synth.preset('Glass Cloud', {
    grainSize: 75.0,
    density: 18.0,
    position: 0.35,
    pitch: 0.0,
    spray: 0.0,
    wetMix: 0.65,
    freeze: 0.0,
    unison: 2,
    speed: 1.0,
    toneCutoff: 7800.0,
    outputLevel: 0.85,
  });

  synth.preset('Octave Shimmer Spray', {
    grainSize: 140.0,
    density: 36.0,
    position: 0.55,
    pitch: 12.0,
    spray: 0.35,
    wetMix: 0.85,
    freeze: 0.0,
    unison: 3,
    speed: 0.75,
    toneCutoff: 11200.0,
    outputLevel: 0.72,
  });

  synth.present((ui) => {
    for (const c of Object.values(controls)) ui.control(c, { group: 'Granular Engine' });
    ui.keyboard({ id: 'keyboard', group: 'Play' });
  });

  return synth;
}

if (import.meta.url === `file://${process.argv[1]}`) {
  const pkg = await createDevicePackage(createGranularCloud(), {
    packageId: 'arts.shamanic.manifold.granular-cloud',
    packageVersion: '1.0.0',
  });
  const sourceNode = pkg.state.signal.nodes.find((n) => n.type === 'sample-instrument');
  if (!sourceNode) throw new Error('sample-instrument node missing');

  const pcm = generateGranularSourcePcm();
  const pcmBytes = Buffer.from(pcm.buffer, pcm.byteOffset, pcm.byteLength);
  const pcmSha256 = createHash('sha256').update(pcmBytes).digest('hex');

  pkg.state.assets = [
    {
      nodeId: sourceNode.id,
      sourceRate: SOURCE_RATE,
      frames: SOURCE_FRAMES,
      label: 'Generated A3 Harmonic Glass Source',
      pcmF32Base64: pcmBytes.toString('base64'),
    },
  ];

  const pkgText = `${JSON.stringify(pkg, null, 2)}\n`;
  const pkgPath = resolve('crates/manifold-project-js/tests/fixtures/granular-cloud.manifold.json');
  writeFileSync(pkgPath, pkgText, 'utf8');
  const pkgSha = createHash('sha256').update(pkgText).digest('hex');
  console.log('granular-cloud.manifold.json sha256=', pkgSha);

  const provenance = {
    format: 'manifold.asset-provenance',
    schemaVersion: 1,
    packageId: pkg.packageId,
    packageVersion: pkg.packageVersion,
    packageSha256: pkgSha,
    assets: [
      {
        nodeId: sourceNode.id,
        label: 'Generated A3 Harmonic Glass Source',
        format: 'pcm_f32le',
        channels: 2,
        sourceRate: SOURCE_RATE,
        frames: SOURCE_FRAMES,
        byteLength: pcmBytes.byteLength,
        pcmSha256,
        origin: 'generated',
        licenseSpdx: 'MIT',
        rightsHolder: 'ShamanicArts',
        attribution: 'Deterministic synthetic A3 harmonic chime generated in granular-cloud.mjs',
      },
    ],
  };
  const provText = `${JSON.stringify(provenance, null, 2)}\n`;
  const provPath = resolve(
    'crates/manifold-project-js/tests/fixtures/granular-cloud.asset-provenance.json',
  );
  writeFileSync(provPath, provText, 'utf8');
  console.log(
    'granular-cloud.asset-provenance.json sha256=',
    createHash('sha256').update(provText).digest('hex'),
  );

  // Versioned missing-sample refusal fixture (stripped `state.assets` while provenance expects it).
  const missing = structuredClone(pkg);
  missing.state.assets = [];
  const missingText = `${JSON.stringify(missing, null, 2)}\n`;
  const missingPath = resolve(
    'crates/manifold-project-js/tests/fixtures/granular-cloud-missing-sample-refusal.manifold.json',
  );
  writeFileSync(missingPath, missingText, 'utf8');
  console.log(
    'granular-cloud-missing-sample-refusal.manifold.json sha256=',
    createHash('sha256').update(missingText).digest('hex'),
  );
}

export default createGranularCloud();
