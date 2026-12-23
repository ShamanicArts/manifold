// Original spectral resynthesis instrument built from a deterministic generated stereo source (`#64`).
// Uses `manifold/main-voice-bank` in Additive Self-Resynthesis mode (`blendMode = 4`)
// with an embedded generated 220 Hz harmonic-chime stereo PCM source and a `temporal`
// analysis recipe so `NativeProject::prepare_patchable_with_state` executes
// `analyze_temporal_stereo` strictly OFF the audio thread during preparation.

import { createHash } from 'node:crypto';
import { writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import {
  createInstrument,
  gain,
  mainVoiceBank,
  svf,
} from '../../packages/manifold/creative.js';
import { createDevicePackage } from '../../packages/manifold/package.js';

const SOURCE_RATE = 48_000;
const SOURCE_FRAMES = 16_384; // ~341.3 ms @ 48 kHz (131,072 bytes stereo f32)
const SOURCE_F0_HZ = 220.0; // A3

/** Generate an original deterministic stereo harmonic-chime source with a crisp
 *  percussive attack burst followed by a pitched 220 Hz harmonic sustain. */
export function generateSpectralSourcePcm() {
  const interleaved = new Float32Array(SOURCE_FRAMES * 2);
  const harmonics = [
    [1, 1.0, 2.5],
    [2, 0.55, 3.8],
    [3, 0.35, 5.2],
    [4, 0.22, 6.5],
    [5, 0.14, 8.0],
    [6, 0.08, 9.5],
  ];
  for (let i = 0; i < SOURCE_FRAMES; i++) {
    const t = i / SOURCE_RATE;
    // Crisp 4 ms percussive attack transient + smooth harmonic body.
    const attackEnv = Math.min(1.0, i / 48.0);
    const transientPing =
      Math.exp(-t / 0.006) *
      0.45 *
      (Math.sin(2 * Math.PI * SOURCE_F0_HZ * 3.0 * t) +
        0.5 * Math.sin(2 * Math.PI * SOURCE_F0_HZ * 5.0 * t));
    let bodyL = 0.0;
    let bodyR = 0.0;
    for (const [k, amp, decayRate] of harmonics) {
      const env = Math.exp(-t * decayRate);
      const phase = 2 * Math.PI * SOURCE_F0_HZ * k * t;
      bodyL += amp * env * Math.sin(phase);
      bodyR += amp * env * Math.sin(phase + k * 0.04);
    }
    const scale = 0.32 * attackEnv;
    interleaved[i * 2] = Math.max(-0.98, Math.min(0.98, scale * (bodyL + transientPing)));
    interleaved[i * 2 + 1] = Math.max(-0.98, Math.min(0.98, scale * (bodyR + transientPing * 0.92)));
  }
  return interleaved;
}

export function createSpectralResynth() {
  const synth = createInstrument({ id: 'spectral-resynth', name: 'Spectral Chime Resynth' });

  const bank = synth.add('resynth', mainVoiceBank, {
    waveShape: 0,
    waveSample: 1.0,
    sampleRoot: 57, // A3 = 220 Hz matching generated source fundamental
    keytrack: 2,
    samplePitch: 0.0,
    pitchEngine: 0,
    blendMode: 4, // Additive Self-Resynthesis from off-thread temporal partial analysis
    directionDepth: 0.5,
    waveToSample: 0.5,
    sampleToWave: 0.0,
    syncRetrigger: 1,
    attack: 0.004,
    decay: 0.18,
    sustain: 0.85,
    release: 0.22,
    output: 1.0,
    vocoderTime: 1.0,
    phraseContour: 0.0,
    phraseReference: 0.2,
    addWaveSource: 0,
  });

  const tone = synth.add('tone', svf, {
    mode: 'lowpass',
    cutoff: 8800,
    resonance: 0.12,
  });

  const master = synth.add('master', gain, { level: 0.85 });

  synth.connect(synth.inputs.midi, bank.inputs.midi);
  synth.chain(bank, tone, master, synth.outputs.audio);

  const resynthControls = synth.expose('Resynthesis', {
    waveSample: [bank.parameters.waveSample, { label: 'Wave / Resynth', min: -1.0, max: 1.0 }],
    sampleRoot: [bank.parameters.sampleRoot, { label: 'Source Root', min: 36, max: 84 }],
    samplePitch: [
      bank.parameters.samplePitch,
      { label: 'Transpose', min: -24, max: 24, unit: 'st' },
    ],
    attack: [bank.parameters.attack, { label: 'Attack', min: 0.001, max: 0.5, unit: 's' }],
    decay: [bank.parameters.decay, { label: 'Decay', min: 0.001, max: 1.0, unit: 's' }],
    sustain: [bank.parameters.sustain, { label: 'Sustain', min: 0.0, max: 1.0 }],
    release: [bank.parameters.release, { label: 'Release', min: 0.001, max: 2.0, unit: 's' }],
  });

  const toneControls = synth.expose('Tone & Output', {
    toneCutoff: [
      tone.parameters.cutoff,
      { label: 'Tone Cutoff', min: 300, max: 16000, unit: 'Hz', scale: 'log' },
    ],
    toneResonance: [tone.parameters.resonance, { label: 'Tone Resonance', min: 0.1, max: 0.7 }],
    outputLevel: [master.parameters.level, { label: 'Output Level', min: 0.0, max: 1.5 }],
  });

  synth.preset('Harmonic Chime', {
    waveSample: 1.0,
    sampleRoot: 57,
    samplePitch: 0.0,
    attack: 0.004,
    decay: 0.18,
    sustain: 0.85,
    release: 0.22,
    toneCutoff: 8800,
    toneResonance: 0.12,
    outputLevel: 0.85,
  });

  synth.preset('Warm Sub Pad', {
    waveSample: 0.75,
    sampleRoot: 57,
    samplePitch: -12.0,
    attack: 0.06,
    decay: 0.45,
    sustain: 0.9,
    release: 0.55,
    toneCutoff: 2400,
    toneResonance: 0.24,
    outputLevel: 0.92,
  });

  synth.present((ui) => {
    for (const c of Object.values(resynthControls)) ui.control(c, { group: 'Resynthesis' });
    for (const c of Object.values(toneControls)) ui.control(c, { group: 'Tone & Output' });
    ui.keyboard({ id: 'keyboard', group: 'Play' });
  });

  return synth;
}

export async function buildSpectralResynthPackage() {
  const pkg = await createDevicePackage(createSpectralResynth(), {
    packageId: 'arts.shamanic.manifold.spectral-resynth',
    packageVersion: '1.0.0',
  });
  const bankNode = pkg.state.signal.nodes.find((n) => n.type === 'main-voice-bank');
  if (!bankNode) throw new Error('main-voice-bank node missing');

  const pcm = generateSpectralSourcePcm();
  const pcmBase64 = Buffer.from(pcm.buffer, pcm.byteOffset, pcm.byteLength).toString('base64');

  // Attach embedded generated stereo source, canonical partial targets (wave + source),
  // and temporal analysis recipe (analyzed off-audio during NativeProject::prepare).
  pkg.state.targets = [
    {
      nodeId: bankNode.id,
      target: 0,
      fundamental: 1,
      values: [1, 1.0, 0, 0, 2, 0.55, 0, 0, 3, 0.35, 0, 0, 4, 0.22, 0, 0],
    },
    {
      nodeId: bankNode.id,
      target: 1,
      fundamental: 1,
      values: [1, 1.0, 0, 0, 2, 0.5, 0, 0, 3, 0.3, 0, 0, 4, 0.18, 0, 0],
    },
  ];
  pkg.state.assets = [
    {
      nodeId: bankNode.id,
      sourceRate: SOURCE_RATE,
      frames: SOURCE_FRAMES,
      label: 'Generated Harmonic Chime 220Hz',
      pcmF32Base64: pcmBase64,
    },
  ];
  pkg.state.temporal = [
    {
      nodeId: bankNode.id,
      mode: 1,
      speed: 1.0,
      smooth: 0.15,
      contrast: 1.0,
      recipe: [0, 8, 0, 0, 0.5, 0, 0, 0.7, 2, 0, 0],
    },
  ];
  return pkg;
}

if (import.meta.url === `file://${process.argv[1]}`) {
  const pkg = await buildSpectralResynthPackage();
  const text = `${JSON.stringify(pkg, null, 2)}\n`;
  const out = resolve('crates/manifold-project-js/tests/fixtures/spectral-resynth.manifold.json');
  writeFileSync(out, text, 'utf8');
  console.log(
    'spectral-resynth.manifold.json sha256=',
    createHash('sha256').update(text).digest('hex'),
  );

  // Versioned failure fixture: temporal recipe without its required embedded PCM source.
  const missingSource = structuredClone(pkg);
  missingSource.packageId = 'arts.shamanic.manifold.spectral-resynth-missing-source';
  delete missingSource.state.assets;
  const badText = `${JSON.stringify(missingSource, null, 2)}\n`;
  const badOut = resolve(
    'crates/manifold-project-js/tests/fixtures/spectral-resynth-missing-source-refusal.manifold.json',
  );
  writeFileSync(badOut, badText, 'utf8');
  console.log(
    'spectral-resynth-missing-source-refusal.manifold.json sha256=',
    createHash('sha256').update(badText).digest('hex'),
  );
}

export default createSpectralResynth();
