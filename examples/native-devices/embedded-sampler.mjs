// Original embedded-PCM sampler instrument using 100% deterministic generated PCM (`#54`).
// Emits:
//   - `embedded-sampler.manifold.json`: self-contained `manifold.package` v1 sampler
//   - `embedded-sampler.asset-provenance.json`: companion `manifold.asset-provenance` v1 manifest
//   - `embedded-sampler-damaged-refusal.manifold.json`: truncated/corrupt PCM refusal fixture

import { createHash } from 'node:crypto';
import { writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import {
  createInstrument,
  gain,
  sampleInstrument,
  svf,
} from '../../packages/manifold/creative.js';
import { createDevicePackage } from '../../packages/manifold/package.js';

const SOURCE_RATE = 48_000;
const SOURCE_FRAMES = 8_192; // 170.7 ms @ 48 kHz = 65,536 bytes stereo f32le

/** Deterministic original generated stereo bell-pluck PCM (no third-party libraries). */
export function generateSamplerPcm() {
  const interleaved = new Float32Array(SOURCE_FRAMES * 2);
  const f0 = 261.625565; // C4 (MIDI 60)
  for (let i = 0; i < SOURCE_FRAMES; i++) {
    const t = i / SOURCE_RATE;
    const attack = Math.min(1.0, i / 32.0);
    const decay = Math.exp(-t * 14.0);
    const l =
      0.5 * Math.sin(2 * Math.PI * f0 * t) +
      0.24 * Math.sin(2 * Math.PI * f0 * 2.0 * t) +
      0.14 * Math.sin(2 * Math.PI * f0 * 3.01 * t);
    const r =
      0.5 * Math.sin(2 * Math.PI * f0 * t + 0.08) +
      0.24 * Math.sin(2 * Math.PI * f0 * 2.0 * t + 0.14) +
      0.14 * Math.sin(2 * Math.PI * f0 * 3.01 * t + 0.21);
    interleaved[i * 2] = attack * decay * l;
    interleaved[i * 2 + 1] = attack * decay * r;
  }
  return interleaved;
}

export function createEmbeddedSampler() {
  const synth = createInstrument({ id: 'embedded-sampler', name: 'Embedded Bell Sampler' });
  const sampler = synth.add('sampler', sampleInstrument, {
    rootNote: 60,
    keyTracking: 1.0,
    level: 0.42,
    speed: 1.0,
    reverse: 0,
    oneShot: 1,
    playStart: 0.0,
    loopStart: 0.0,
    loopEnd: 1.0,
    crossfade: 0.05,
    release: 0.08,
    unison: 1,
    detune: 0.0,
    spread: 0.0,
  });
  const tone = synth.add('tone', svf, {
    mode: 'lowpass',
    cutoff: 9600,
    resonance: 0.15,
  });
  const master = synth.add('master', gain, { level: 0.9 });

  synth.connect(synth.inputs.midi, sampler.inputs.midi);
  synth.chain(sampler, tone, master, synth.outputs.audio);

  const controls = synth.expose('Sampler', {
    rootNote: [sampler.parameters.rootNote, { label: 'Root Note', min: 36, max: 84 }],
    speed: [sampler.parameters.speed, { label: 'Playback Speed', min: 0.25, max: 2.0 }],
    release: [sampler.parameters.release, { label: 'Release', min: 0.005, max: 0.2, unit: 's' }],
    toneCutoff: [
      tone.parameters.cutoff,
      { label: 'Tone Cutoff', min: 300, max: 16000, unit: 'Hz', scale: 'log' },
    ],
    outputLevel: [master.parameters.level, { label: 'Output Level', min: 0.0, max: 1.5 }],
  });

  synth.preset('Pure Generated Bell', {
    rootNote: 60,
    speed: 1.0,
    release: 0.08,
    toneCutoff: 9600,
    outputLevel: 0.9,
  });

  synth.present((ui) => {
    for (const c of Object.values(controls)) ui.control(c, { group: 'Sampler' });
    ui.keyboard({ id: 'keyboard', group: 'Play' });
  });

  return synth;
}

if (import.meta.url === `file://${process.argv[1]}`) {
  const pkg = await createDevicePackage(createEmbeddedSampler(), {
    packageId: 'arts.shamanic.manifold.embedded-sampler',
    packageVersion: '1.0.0',
  });
  const samplerNode = pkg.state.signal.nodes.find((n) => n.type === 'sample-instrument');
  if (!samplerNode) throw new Error('sample-instrument node missing');

  const pcm = generateSamplerPcm();
  const pcmBytes = Buffer.from(pcm.buffer, pcm.byteOffset, pcm.byteLength);
  const pcmSha256 = createHash('sha256').update(pcmBytes).digest('hex');

  pkg.state.assets = [
    {
      nodeId: samplerNode.id,
      sourceRate: SOURCE_RATE,
      frames: SOURCE_FRAMES,
      label: 'Generated C4 Bell Pluck',
      pcmF32Base64: pcmBytes.toString('base64'),
    },
  ];

  const pkgText = `${JSON.stringify(pkg, null, 2)}\n`;
  const pkgSha256 = createHash('sha256').update(pkgText).digest('hex');
  const pkgOut = resolve('crates/manifold-project-js/tests/fixtures/embedded-sampler.manifold.json');
  writeFileSync(pkgOut, pkgText, 'utf8');
  console.log('embedded-sampler.manifold.json sha256=', pkgSha256);

  const provenance = {
    format: 'manifold.asset-provenance',
    schemaVersion: 1,
    packageId: pkg.packageId,
    packageVersion: pkg.packageVersion,
    packageSha256: pkgSha256,
    assets: [
      {
        nodeId: samplerNode.id,
        label: 'Generated C4 Bell Pluck',
        format: 'pcm_f32le',
        channels: 2,
        sourceRate: SOURCE_RATE,
        frames: SOURCE_FRAMES,
        byteLength: pcmBytes.byteLength,
        pcmSha256,
        origin: 'generated',
        licenseSpdx: 'MIT',
        rightsHolder: 'ShamanicArts (original deterministic synthesis)',
        attribution: 'Generated procedurally by examples/native-devices/embedded-sampler.mjs',
      },
    ],
  };
  const provText = `${JSON.stringify(provenance, null, 2)}\n`;
  const provOut = resolve(
    'crates/manifold-project-js/tests/fixtures/embedded-sampler.asset-provenance.json',
  );
  writeFileSync(provOut, provText, 'utf8');
  console.log(
    'embedded-sampler.asset-provenance.json sha256=',
    createHash('sha256').update(provText).digest('hex'),
  );

  // Versioned damaged-sample refusal fixture: truncated PCM base64 payload.
  const damaged = structuredClone(pkg);
  damaged.packageId = 'arts.shamanic.manifold.embedded-sampler-damaged';
  damaged.state.assets[0].pcmF32Base64 = pcmBytes.subarray(0, 128).toString('base64');
  const damagedText = `${JSON.stringify(damaged, null, 2)}\n`;
  const damagedOut = resolve(
    'crates/manifold-project-js/tests/fixtures/embedded-sampler-damaged-refusal.manifold.json',
  );
  writeFileSync(damagedOut, damagedText, 'utf8');
  console.log(
    'embedded-sampler-damaged-refusal.manifold.json sha256=',
    createHash('sha256').update(damagedText).digest('hex'),
  );
}

export default createEmbeddedSampler();
