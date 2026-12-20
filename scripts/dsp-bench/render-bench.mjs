// Renders all 6 DSP acoustic benchmark families + musical audition corpus
// through real @shamanicarts/manifold/headless Wasm DSP.

import fs from 'node:fs';
import path from 'node:path';
import {
  createEffect,
  createInstrument,
  createReverbEngine,
  distortion,
  waveShaper,
  wavefolder,
  analogFilter,
  reverb,
  fdnTank,
  convolver,
  shimmer,
  foaEncoder,
  foaReverb,
  foaBinaural,
  eq8,
  formantFilter,
  resonator,
  multibandSplit,
  sum2,
  compressor,
  limiter,
  multibandDynamics,
  transientShaper,
  noiseGate,
  pitchShifter,
  phaseVocoder,
  pitchDetector,
  pitchSyncMangler,
  spectralSmear,
  vocoder,
  granulator,
  oscillator,
  wavetableOsc,
  fmOperator,
  bowedString,
  pluckedString,
  membraneDrum,
  chaosOsc,
  adsr,
  voiceAllocator,
} from '../../packages/manifold/index.js';
import { renderDevice } from '../../packages/manifold/headless.js';
import {
  SAMPLE_RATE,
  makeLogSweep,
  makePureSine,
  makeSmpteImd,
  makeCcifImd,
  makeImpulse,
  makeLevelLadder,
  makeDynamicsBurst,
  makeVowelPhrase,
  makePolyChordProgression,
  loadOrSynthesizeBreak,
  makeSubBassPhrase,
} from './signals.mjs';

/** Write lossless IEEE 754 32-bit float stereo WAV so >0 dBFS peaks & Gibbs overshoots never clip. */
function writeWav(filePath, channels, sampleRate = SAMPLE_RATE) {
  fs.mkdirSync(path.dirname(filePath), { recursive: true });
  const numCh = channels.length;
  const frames = channels[0].length;
  const dataBytes = frames * numCh * 4;
  const buf = Buffer.allocUnsafe(44 + dataBytes);
  buf.write('RIFF', 0);
  buf.writeUInt32LE(36 + dataBytes, 4);
  buf.write('WAVE', 8);
  buf.write('fmt ', 12);
  buf.writeUInt32LE(16, 16); // fmt chunk size
  buf.writeUInt16LE(3, 20); // IEEE float
  buf.writeUInt16LE(numCh, 22);
  buf.writeUInt32LE(sampleRate, 24);
  buf.writeUInt32LE(sampleRate * numCh * 4, 28);
  buf.writeUInt16LE(numCh * 4, 32);
  buf.writeUInt16LE(32, 34);
  buf.write('data', 36);
  buf.writeUInt32LE(dataBytes, 40);
  let off = 44;
  for (let i = 0; i < frames; i++) {
    for (let c = 0; c < numCh; c++) {
      buf.writeFloatLE(channels[c][i] || 0, off);
      off += 4;
    }
  }
  fs.writeFileSync(filePath, buf);
}

function makeSimpleEffect(id, buildStage) {
  const fx = createEffect({ id, name: id });
  const stage = buildStage(fx);
  fx.chain(fx.inputs.audio, stage, fx.outputs.audio);
  return fx;
}

async function renderAndSave(rawDir, relName, device, options, meta = {}) {
  const opts = { sampleRate: SAMPLE_RATE, ...options };
  if (Array.isArray(opts.input) && opts.seconds === undefined) {
    opts.seconds = opts.input[0].length / SAMPLE_RATE;
  }
  const res = await renderDevice(device, opts);
  const absPath = path.join(rawDir, `${relName}.wav`);
  writeWav(absPath, res.outputs, res.sampleRate);
  return {
    id: relName,
    wav: path.relative(path.dirname(rawDir), absPath),
    sampleRate: res.sampleRate,
    frames: res.frames,
    stats: res.stats,
    perf: res.perf,
    ...meta,
  };
}

export async function renderBenchSuite({ outDir, families = null, breakWavPath = null } = {}) {
  const rawDir = path.join(outDir, 'raw');
  fs.mkdirSync(rawDir, { recursive: true });

  const enabled = new Set(
    families && families.length
      ? families
      : ['nonlinear', 'reverb', 'filters', 'dynamics', 'spectral', 'synths'],
  );

  // Pre-build shared test stimuli & musical corpus
  const logSweep = makeLogSweep({ seconds: 4.0, f0: 20, f1: 20_000, amp: 0.5 });
  const pure1k = makePureSine({ freq: 1000, seconds: 1.5, amp: 0.5 });
  const smpte = makeSmpteImd({ seconds: 2.0, peak: 0.7 });
  const ccif = makeCcifImd({ seconds: 2.0, peak: 0.7 });
  const impulse35 = makeImpulse({ seconds: 3.5, delaySamples: 64, amp: 0.9 });
  const impulse05 = makeImpulse({ seconds: 0.5, delaySamples: 64, amp: 0.5 });
  const ladder = makeLevelLadder();
  const dynBurst = makeDynamicsBurst();
  const vowelPhrase = makeVowelPhrase();
  const polyChords = makePolyChordProgression();
  const breakAsset = loadOrSynthesizeBreak({ breakWavPath });
  const drumBreak = breakAsset.channels;
  const subBass = makeSubBassPhrase();

  // Save dry reference WAVs
  writeWav(path.join(rawDir, 'ref/dry_chords.wav'), polyChords);
  writeWav(path.join(rawDir, 'ref/dry_break.wav'), drumBreak);
  writeWav(path.join(rawDir, 'ref/dry_vowel.wav'), vowelPhrase);
  writeWav(path.join(rawDir, 'ref/dry_sub.wav'), subBass);
  writeWav(path.join(rawDir, 'ref/stim_sweep.wav'), logSweep);
  writeWav(path.join(rawDir, 'ref/stim_impulse05.wav'), impulse05);
  writeWav(path.join(rawDir, 'ref/stim_ladder.wav'), ladder.channels);
  writeWav(path.join(rawDir, 'ref/stim_dyn_burst.wav'), dynBurst);

  const pkgVersion = JSON.parse(
    fs.readFileSync(new URL('../../packages/manifold/package.json', import.meta.url), 'utf8'),
  ).version;

  const manifest = {
    version: pkgVersion,
    sampleRate: SAMPLE_RATE,
    breakSource: breakAsset.source,
    ladderStepsDb: ladder.stepsDb,
    ladderStepSec: ladder.stepSec,
    ladderLeadInSec: ladder.leadInSec,
    impulse05Amp: 0.5,
    families: {},
    audition: [],
  };

  // Warmup Wasm JIT
  {
    const w = makeSimpleEffect('warmup', (fx) => fx.add('d', distortion, { drive: 2, wetMix: 1 }));
    await renderDevice(w, { seconds: 0.1, input: 'sine' });
  }

  // =========================================================================
  // FAMILY 1: NONLINEAR / SATURATION
  // =========================================================================
  if (enabled.has('nonlinear')) {
    console.log('[1/6] Rendering Nonlinear / Saturation family...');
    const entries = [];
    const cases = [
      {
        key: 'distortion_1x',
        label: 'distortion (1x OS, drive=8)',
        build: () =>
          makeSimpleEffect('f1-dist-1x', (fx) =>
            fx.add('d', distortion, {
              config: { oversample: 1 },
              drive: 8,
              wetMix: 1,
              output: 0.9,
            }),
          ),
      },
      {
        key: 'distortion_2x',
        label: 'distortion (default 2x OS, drive=8)',
        build: () =>
          makeSimpleEffect('f1-dist-2x', (fx) =>
            fx.add('d', distortion, {
              drive: 8,
              wetMix: 1,
              output: 0.9,
            }),
          ),
      },
      {
        key: 'distortion_4x',
        label: 'distortion (4x OS, drive=8)',
        build: () =>
          makeSimpleEffect('f1-dist-4x', (fx) =>
            fx.add('d', distortion, {
              config: { oversample: 4 },
              drive: 8,
              wetMix: 1,
              output: 0.9,
            }),
          ),
      },
      {
        key: 'waveshaper_soft_default',
        label: 'waveShaper Soft clip (default 2x OS, 20 dB)',
        build: () =>
          makeSimpleEffect('f1-ws-soft-2x', (fx) =>
            fx.add('ws', waveShaper, {
              curve: 'Soft clip',
              driveDb: 20,
              wetMix: 1,
            }),
          ),
      },
      {
        key: 'waveshaper_hard_1x',
        label: 'waveShaper Hard clip (1x OS, 20 dB)',
        build: () =>
          makeSimpleEffect('f1-ws-hard-1x', (fx) =>
            fx.add('ws', waveShaper, {
              config: { oversample: 1 },
              curve: 'Hard clip',
              driveDb: 20,
              wetMix: 1,
            }),
          ),
      },
      {
        key: 'waveshaper_hard_4x',
        label: 'waveShaper Hard clip (4x OS, 20 dB)',
        build: () =>
          makeSimpleEffect('f1-ws-hard-4x', (fx) =>
            fx.add('ws', waveShaper, {
              config: { oversample: 4 },
              curve: 'Hard clip',
              driveDb: 20,
              wetMix: 1,
            }),
          ),
      },
      {
        key: 'waveshaper_diode_1x',
        label: 'waveShaper Diode/Tube (1x OS, 20 dB)',
        build: () =>
          makeSimpleEffect('f1-ws-diode-1x', (fx) =>
            fx.add('ws', waveShaper, {
              config: { oversample: 1 },
              curve: 'Diode',
              driveDb: 20,
              wetMix: 1,
            }),
          ),
      },
      {
        key: 'waveshaper_asym_1x',
        label: 'waveShaper Asymmetric (1x OS, 20 dB)',
        build: () =>
          makeSimpleEffect('f1-ws-asym-1x', (fx) =>
            fx.add('ws', waveShaper, {
              config: { oversample: 1 },
              curve: 'Asymmetric',
              driveDb: 20,
              wetMix: 1,
            }),
          ),
      },
      {
        key: 'waveshaper_fold_1x',
        label: 'waveShaper Fold (1x OS, 20 dB)',
        build: () =>
          makeSimpleEffect('f1-ws-fold-1x', (fx) =>
            fx.add('ws', waveShaper, {
              config: { oversample: 1 },
              curve: 'Fold',
              driveDb: 20,
              wetMix: 1,
            }),
          ),
      },
      {
        key: 'waveshaper_fold_4x',
        label: 'waveShaper Fold (4x OS, 20 dB)',
        build: () =>
          makeSimpleEffect('f1-ws-fold-4x', (fx) =>
            fx.add('ws', waveShaper, {
              config: { oversample: 4 },
              curve: 'Fold',
              driveDb: 20,
              wetMix: 1,
            }),
          ),
      },
      {
        key: 'wavefolder_buchla_1x',
        label: 'wavefolder Buchla (1x OS, folds=4.5)',
        build: () =>
          makeSimpleEffect('f1-wf-buchla-1x', (fx) =>
            fx.add('wf', wavefolder, {
              config: { oversample: 1 },
              topology: 'Buchla',
              folds: 4.5,
              symmetry: 0.25,
              dampHz: 18_000,
              mix: 1,
            }),
          ),
      },
      {
        key: 'wavefolder_buchla_default',
        label: 'wavefolder Buchla (default 2x OS, folds=4.5)',
        build: () =>
          makeSimpleEffect('f1-wf-buchla-2x', (fx) =>
            fx.add('wf', wavefolder, {
              topology: 'Buchla',
              folds: 4.5,
              symmetry: 0.25,
              dampHz: 18_000,
              mix: 1,
            }),
          ),
      },
      {
        key: 'wavefolder_buchla_4x',
        label: 'wavefolder Buchla (4x OS, folds=4.5)',
        build: () =>
          makeSimpleEffect('f1-wf-buchla-4x', (fx) =>
            fx.add('wf', wavefolder, {
              config: { oversample: 4 },
              topology: 'Buchla',
              folds: 4.5,
              symmetry: 0.25,
              dampHz: 18_000,
              mix: 1,
            }),
          ),
      },
      {
        key: 'wavefolder_buchla_8x',
        label: 'wavefolder Buchla (8x OS, folds=4.5)',
        build: () =>
          makeSimpleEffect('f1-wf-buchla-8x', (fx) =>
            fx.add('wf', wavefolder, {
              config: { oversample: 8 },
              topology: 'Buchla',
              folds: 4.5,
              symmetry: 0.25,
              dampHz: 18_000,
              mix: 1,
            }),
          ),
      },
      {
        key: 'analog_drive_1x',
        label: 'analogFilter Ladder24 drive=18 dB (1x OS)',
        build: () =>
          makeSimpleEffect('f1-af-drive-1x', (fx) =>
            fx.add('af', analogFilter, {
              config: { oversample: 1 },
              topology: 'Ladder24',
              cutoffHz: 14_000,
              resonance: 0.35,
              driveDb: 18,
              mix: 1,
            }),
          ),
      },
      {
        key: 'analog_drive_4x',
        label: 'analogFilter Ladder24 drive=18 dB (4x OS)',
        build: () =>
          makeSimpleEffect('f1-af-drive-4x', (fx) =>
            fx.add('af', analogFilter, {
              config: { oversample: 4 },
              topology: 'Ladder24',
              cutoffHz: 14_000,
              resonance: 0.35,
              driveDb: 18,
              mix: 1,
            }),
          ),
      },
    ];

    for (const c of cases) {
      const dev = c.build();
      const sweep = await renderAndSave(rawDir, `f1/${c.key}_sweep`, dev, { input: logSweep });
      const sine = await renderAndSave(rawDir, `f1/${c.key}_1k`, dev, { input: pure1k });
      const smpteRes = await renderAndSave(rawDir, `f1/${c.key}_smpte`, dev, { input: smpte });
      const ccifRes = await renderAndSave(rawDir, `f1/${c.key}_ccif`, dev, { input: ccif });
      entries.push({
        key: c.key,
        label: c.label,
        sweep,
        sine,
        smpte: smpteRes,
        ccif: ccifRes,
      });
    }

    // Musical audition takes for Nonlinear
    const audCases = [
      { key: 'distortion_1x', label: 'Distortion 1x OS', stim: 'chords', input: polyChords },
      { key: 'distortion_4x', label: 'Distortion 4x OS', stim: 'chords', input: polyChords },
      { key: 'waveshaper_hard_1x', label: 'WaveShaper Hard 1x', stim: 'break', input: drumBreak },
      { key: 'waveshaper_hard_4x', label: 'WaveShaper Hard 4x', stim: 'break', input: drumBreak },
      {
        key: 'waveshaper_diode_1x',
        label: 'WaveShaper Diode 1x',
        stim: 'chords',
        input: polyChords,
      },
      {
        key: 'wavefolder_buchla_1x',
        label: 'Wavefolder Buchla 1x',
        stim: 'chords',
        input: polyChords,
      },
      {
        key: 'wavefolder_buchla_4x',
        label: 'Wavefolder Buchla 4x',
        stim: 'chords',
        input: polyChords,
      },
      { key: 'analog_drive_1x', label: 'AnalogFilter Drive 1x', stim: 'sub', input: subBass },
      { key: 'analog_drive_4x', label: 'AnalogFilter Drive 4x', stim: 'sub', input: subBass },
    ];
    for (const a of audCases) {
      const def = cases.find((x) => x.key === a.key);
      const rendered = await renderAndSave(rawDir, `aud/f1_${a.key}_${a.stim}`, def.build(), {
        input: a.input,
      });
      manifest.audition.push({
        family: 'nonlinear',
        key: `f1_${a.key}_${a.stim}`,
        label: `${a.label} (${a.stim})`,
        dryRef: `raw/ref/dry_${a.stim}.wav`,
        wetRaw: rendered.wav,
        stimulus: a.stim,
      });
    }

    manifest.families.nonlinear = entries;
  }

  // =========================================================================
  // FAMILY 2: REVERBS & SPACES
  // =========================================================================
  if (enabled.has('reverb')) {
    console.log('[2/6] Rendering Reverbs & Spaces family...');
    const entries = [];
    const cases = [
      {
        key: 'reverb_freeverb',
        label: 'reverb (legacy Freeverb)',
        buildIr: () =>
          makeSimpleEffect('f2-reverb-ir', (fx) =>
            fx.add('r', reverb, { roomSize: 0.82, damping: 0.45, wet: 1.0, dry: 0.0, width: 1.0 }),
          ),
        buildMus: () =>
          makeSimpleEffect('f2-reverb-mus', (fx) =>
            fx.add('r', reverb, { roomSize: 0.82, damping: 0.45, wet: 0.42, dry: 0.7, width: 1.0 }),
          ),
      },
      {
        key: 'fdn_hadamard',
        label: 'fdnTank Hadamard (2.8s)',
        buildIr: () =>
          makeSimpleEffect('f2-fdn-had-ir', (fx) =>
            fx.add('r', fdnTank, {
              topology: 'Hadamard',
              decaySec: 2.8,
              size: 1.0,
              highDampHz: 5500,
              highMult: 0.45,
              lowCrossHz: 200,
              bassMult: 1.15,
              modDepth: 0.35,
              tankDiffuse: 0.5,
              mix: 1.0,
            }),
          ),
        buildMus: () =>
          makeSimpleEffect('f2-fdn-had-mus', (fx) =>
            fx.add('r', fdnTank, {
              topology: 'Hadamard',
              decaySec: 2.8,
              size: 1.0,
              highDampHz: 5500,
              highMult: 0.45,
              lowCrossHz: 200,
              bassMult: 1.15,
              modDepth: 0.35,
              tankDiffuse: 0.5,
              mix: 0.38,
            }),
          ),
      },
      {
        key: 'fdn_plate',
        label: 'fdnTank Plate (2.4s)',
        buildIr: () =>
          makeSimpleEffect('f2-fdn-plate-ir', (fx) =>
            fx.add('r', fdnTank, {
              topology: 'Plate',
              decaySec: 2.4,
              size: 0.9,
              highDampHz: 7500,
              highMult: 0.55,
              modDepth: 0.4,
              tankDiffuse: 0.65,
              mix: 1.0,
            }),
          ),
        buildMus: () =>
          makeSimpleEffect('f2-fdn-plate-mus', (fx) =>
            fx.add('r', fdnTank, {
              topology: 'Plate',
              decaySec: 2.4,
              size: 0.9,
              highDampHz: 7500,
              highMult: 0.55,
              modDepth: 0.4,
              tankDiffuse: 0.65,
              mix: 0.35,
            }),
          ),
      },
      {
        key: 'engine_hall',
        label: 'createReverbEngine (Hall)',
        buildIr: () => createReverbEngine({ id: 'f2-eng-hall-ir', preset: 'hall', mix: 1.0 }),
        buildMus: () => createReverbEngine({ id: 'f2-eng-hall-mus', preset: 'hall', mix: 0.38 }),
      },
      {
        key: 'engine_plate',
        label: 'createReverbEngine (Plate)',
        buildIr: () => createReverbEngine({ id: 'f2-eng-plate-ir', preset: 'plate', mix: 1.0 }),
        buildMus: () => createReverbEngine({ id: 'f2-eng-plate-mus', preset: 'plate', mix: 0.35 }),
      },
      {
        key: 'engine_room',
        label: 'createReverbEngine (Room)',
        buildIr: () => createReverbEngine({ id: 'f2-eng-room-ir', preset: 'room', mix: 1.0 }),
        buildMus: () => createReverbEngine({ id: 'f2-eng-room-mus', preset: 'room', mix: 0.35 }),
      },
      {
        key: 'convolver_hall',
        label: 'convolver (True-Stereo ConcertHall)',
        buildIr: () =>
          makeSimpleEffect('f2-conv-hall-ir', (fx) =>
            fx.add('r', convolver, {
              preset: 1,
              highCutHz: 16000,
              width: 1.0,
              gainDb: 0.0,
              mix: 1.0,
            }),
          ),
        buildMus: () =>
          makeSimpleEffect('f2-conv-hall-mus', (fx) =>
            fx.add('r', convolver, {
              preset: 1,
              highCutHz: 16000,
              width: 1.0,
              gainDb: 0.0,
              mix: 0.42,
            }),
          ),
      },
      {
        key: 'shimmer_macro',
        label: 'shimmer (+12 st macro)',
        buildIr: () =>
          makeSimpleEffect('f2-shimmer-ir', (fx) =>
            fx.add('r', shimmer, {
              size: 0.72,
              pitchSemitones: 12,
              feedback: 0.65,
              mix: 1.0,
              modulation: 0.3,
              cutoffHz: 6000,
            }),
          ),
        buildMus: () =>
          makeSimpleEffect('f2-shimmer-mus', (fx) =>
            fx.add('r', shimmer, {
              size: 0.72,
              pitchSemitones: 12,
              feedback: 0.65,
              mix: 0.42,
              modulation: 0.3,
              cutoffHz: 6000,
            }),
          ),
      },
      {
        key: 'foa_reverb',
        label: 'foaReverb (FOA -> Binaural)',
        buildIr: () => {
          const fx = createEffect({ id: 'f2-foa-ir', name: 'f2-foa-ir' });
          const enc = fx.add('enc', foaEncoder, { azimuth: 0, elevation: 0, distance: 1.2 });
          const rev = fx.add('rev', foaReverb, {
            decay: 2.8,
            size: 1.0,
            damping: 6500,
            diffusion: 0.7,
            earlyLevel: 0.45,
            mix: 1.0,
          });
          const bin = fx.add('bin', foaBinaural, { mix: 1.0 });
          fx.chain(fx.inputs.audio, enc, rev, bin, fx.outputs.audio);
          return fx;
        },
        buildMus: () => {
          const fx = createEffect({ id: 'f2-foa-mus', name: 'f2-foa-mus' });
          const enc = fx.add('enc', foaEncoder, { azimuth: 15, elevation: 5, distance: 1.4 });
          const rev = fx.add('rev', foaReverb, {
            decay: 2.8,
            size: 1.0,
            damping: 6500,
            diffusion: 0.7,
            earlyLevel: 0.45,
            mix: 0.4,
          });
          const bin = fx.add('bin', foaBinaural, { mix: 1.0 });
          fx.chain(fx.inputs.audio, enc, rev, bin, fx.outputs.audio);
          return fx;
        },
      },
    ];

    for (const c of cases) {
      const ir = await renderAndSave(rawDir, `f2/${c.key}_ir`, c.buildIr(), { input: impulse35 });
      entries.push({ key: c.key, label: c.label, ir });

      // Musical audition on drum break (exposes flutter/metallic echo) & chords (tail smoothness)
      const musBreak = await renderAndSave(rawDir, `aud/f2_${c.key}_break`, c.buildMus(), {
        input: drumBreak,
      });
      manifest.audition.push({
        family: 'reverb',
        key: `f2_${c.key}_break`,
        label: `${c.label} (Drum Break)`,
        dryRef: 'raw/ref/dry_break.wav',
        wetRaw: musBreak.wav,
        stimulus: 'break',
      });
      if (['reverb_freeverb', 'engine_hall', 'shimmer_macro', 'foa_reverb'].includes(c.key)) {
        const musChords = await renderAndSave(rawDir, `aud/f2_${c.key}_chords`, c.buildMus(), {
          input: polyChords,
        });
        manifest.audition.push({
          family: 'reverb',
          key: `f2_${c.key}_chords`,
          label: `${c.label} (Poly Chords)`,
          dryRef: 'raw/ref/dry_chords.wav',
          wetRaw: musChords.wav,
          stimulus: 'chords',
        });
      }
    }

    manifest.families.reverb = entries;
  }

  // =========================================================================
  // FAMILY 3: FILTERS, EQS & CROSSOVERS
  // =========================================================================
  if (enabled.has('filters')) {
    console.log('[3/6] Rendering Filters, EQs & Crossovers family...');
    const analogTopos = ['Ladder24', 'Diode303', 'SallenKey', 'SemMorph'];
    const analogEntries = [];
    for (const topo of analogTopos) {
      for (const os of [1, 4]) {
        const key = `af_${topo.toLowerCase()}_${os}x`;
        const buildAt = (cutoffHz, resonance = 0.25) =>
          makeSimpleEffect(`f3-${key}-${cutoffHz}`, (fx) =>
            fx.add('f', analogFilter, {
              config: { oversample: os },
              topology: topo,
              cutoffHz,
              resonance,
              driveDb: 0,
              bassComp: 0.35,
              morph: 0,
              mix: 1,
            }),
          );
        const ir1k = await renderAndSave(rawDir, `f3/${key}_ir1k`, buildAt(1000, 0.25), {
          input: impulse05,
        });
        const ir10k = await renderAndSave(rawDir, `f3/${key}_ir10k`, buildAt(10_000, 0.25), {
          input: impulse05,
        });
        const ir14k = await renderAndSave(rawDir, `f3/${key}_ir14k`, buildAt(14_000, 0.25), {
          input: impulse05,
        });
        const irRes10k = await renderAndSave(rawDir, `f3/${key}_res10k`, buildAt(10_000, 0.78), {
          input: impulse05,
        });

        // Rapid cutoff modulation sweep (80 Hz -> 16 kHz -> 80 Hz in 2s with high res=0.88)
        let sweepMod = null;
        if (os === 1 || topo === 'Ladder24') {
          const sweepDev = createEffect({ id: `f3-sweep-${key}`, name: `f3-sweep-${key}` });
          const f = sweepDev.add('f', analogFilter, {
            config: { oversample: os },
            topology: topo,
            cutoffHz: 80,
            resonance: 0.88,
            driveDb: 3,
            mix: 1,
          });
          sweepDev.chain(sweepDev.inputs.audio, f, sweepDev.outputs.audio);
          sweepDev.control('cutoff', f.parameters.cutoffHz);
          // 120 dense automation steps over 2.0s (80 -> 16000 -> 80 log curve)
          const automation = [];
          const steps = 120;
          for (let i = 0; i <= steps; i++) {
            const frac = i / steps;
            const tri = frac < 0.5 ? frac * 2 : (1 - frac) * 2;
            const hz = 80 * Math.pow(16000 / 80, tri);
            automation.push({ time: +(frac * 2.0).toFixed(4), control: 'cutoff', value: hz });
          }
          // Feed low-level broadband saw/chord burst or pulse train to excite filter during sweep
          const sweepIn = makePolyChordProgression();
          const cutIn = [
            sweepIn[0].slice(0, SAMPLE_RATE * 2),
            sweepIn[1].slice(0, SAMPLE_RATE * 2),
          ];
          sweepMod = await renderAndSave(rawDir, `f3/${key}_modsweep`, sweepDev, {
            input: cutIn,
            seconds: 2.0,
            automation,
          });
        }

        analogEntries.push({
          key,
          topology: topo,
          oversample: os,
          ir1k,
          ir10k,
          ir14k,
          irRes10k,
          sweepMod,
        });
      }
    }

    // EQ8 Nyquist cramping test (+6 dB bell at 1 kHz, 10 kHz, 14 kHz, Q=2.0)
    const eqEntries = [];
    for (const freq of [1000, 10_000, 14_000]) {
      const dev = makeSimpleEffect(`f3-eq8-${freq}`, (fx) =>
        fx.add('eq', eq8, {
          band1Enabled: 1,
          band1Curve: 'Bell',
          band1Frequency: freq,
          band1GainDb: 6.0,
          band1Q: 2.0,
          mix: 1.0,
        }),
      );
      const ir = await renderAndSave(rawDir, `f3/eq8_bell_${freq}`, dev, { input: impulse05 });
      eqEntries.push({ key: `eq8_bell_${freq}`, freqHz: freq, targetGainDb: 6.0, q: 2.0, ir });
    }

    // Formant filter IR (vowel 0 Ah, vowel 2 Ee) + rapid vowel sweep
    const formantAh = await renderAndSave(
      rawDir,
      'f3/formant_ah_ir',
      makeSimpleEffect('f3-fmt-ah', (fx) =>
        fx.add('f', formantFilter, { vowel: 0, resonance: 8, drive: 1.0, mix: 1.0 }),
      ),
      { input: impulse05 },
    );
    const formantEe = await renderAndSave(
      rawDir,
      'f3/formant_ee_ir',
      makeSimpleEffect('f3-fmt-ee', (fx) =>
        fx.add('f', formantFilter, { vowel: 2, resonance: 8, drive: 1.0, mix: 1.0 }),
      ),
      { input: impulse05 },
    );

    // Resonator IR (1 kHz and 10 kHz, Q=20)
    const res1k = await renderAndSave(
      rawDir,
      'f3/resonator_1k_ir',
      makeSimpleEffect('f3-res-1k', (fx) =>
        fx.add('r', resonator, { frequencyHz: 1000, q: 20, gain: 1.0 }),
      ),
      { input: impulse05 },
    );
    const res10k = await renderAndSave(
      rawDir,
      'f3/resonator_10k_ir',
      makeSimpleEffect('f3-res-10k', (fx) =>
        fx.add('r', resonator, { frequencyHz: 10_000, q: 20, gain: 1.0 }),
      ),
      { input: impulse05 },
    );

    // MultibandSplit sum (low + mid + high) via unity-gain sum2 cascade (no mixer pan-law attenuation)
    const splitDev = createEffect({ id: 'f3-mbsplit', name: 'f3-mbsplit' });
    const split = splitDev.add('split', multibandSplit, { lowHz: 220, highHz: 2800 });
    const sumLoMid = splitDev.add('sumLoMid', sum2, {});
    const sumAll = splitDev.add('sumAll', sum2, {});
    splitDev.connect(splitDev.inputs.audio, split.inputs.audio);
    splitDev.connect(split.outputs.low, sumLoMid.inputs.a);
    splitDev.connect(split.outputs.mid, sumLoMid.inputs.b);
    splitDev.connect(sumLoMid.outputs.out, sumAll.inputs.a);
    splitDev.connect(split.outputs.high, sumAll.inputs.b);
    splitDev.connect(sumAll.outputs.out, splitDev.outputs.audio);
    const splitIr = await renderAndSave(rawDir, 'f3/multiband_split_sum_ir', splitDev, {
      input: impulse05,
    });

    // Musical audition for Filters
    const filtAud = [
      {
        key: 'f3_ladder_sweep_1x',
        label: 'AnalogFilter Ladder24 1x Rapid Sweep',
        stim: 'chords',
        raw: analogEntries.find((e) => e.key === 'af_ladder24_1x').sweepMod.wav,
      },
      {
        key: 'f3_ladder_sweep_4x',
        label: 'AnalogFilter Ladder24 4x Rapid Sweep',
        stim: 'chords',
        raw: analogEntries.find((e) => e.key === 'af_ladder24_4x').sweepMod.wav,
      },
      {
        key: 'f3_diode303_sweep_1x',
        label: 'AnalogFilter Diode303 1x Rapid Sweep',
        stim: 'chords',
        raw: analogEntries.find((e) => e.key === 'af_diode303_1x').sweepMod.wav,
      },
    ];
    for (const a of filtAud) {
      manifest.audition.push({
        family: 'filters',
        key: a.key,
        label: a.label,
        dryRef: `raw/ref/dry_${a.stim}.wav`,
        wetRaw: a.raw,
        stimulus: a.stim,
      });
    }

    manifest.families.filters = {
      analog: analogEntries,
      eq8: eqEntries,
      formant: { ah: formantAh, ee: formantEe },
      resonator: { r1k: res1k, r10k: res10k },
      multibandSplit: splitIr,
    };
  }

  // =========================================================================
  // FAMILY 4: DYNAMICS
  // =========================================================================
  if (enabled.has('dynamics')) {
    console.log('[4/6] Rendering Dynamics family...');
    const dynCases = [
      {
        key: 'comp_1ms',
        label: 'compressor (T=-18, 4:1, atk=1ms, rel=100ms)',
        build: () =>
          makeSimpleEffect('f4-comp-1ms', (fx) =>
            fx.add('c', compressor, {
              thresholdDb: -18,
              ratio: 4,
              attackMs: 1,
              releaseMs: 100,
              makeupDb: 0,
              mix: 1,
            }),
          ),
      },
      {
        key: 'comp_10ms',
        label: 'compressor (T=-18, 4:1, atk=10ms, rel=100ms)',
        build: () =>
          makeSimpleEffect('f4-comp-10ms', (fx) =>
            fx.add('c', compressor, {
              thresholdDb: -18,
              ratio: 4,
              attackMs: 10,
              releaseMs: 100,
              makeupDb: 0,
              mix: 1,
            }),
          ),
      },
      {
        key: 'limiter_default',
        label: 'limiter (default 2ms LA, TP=on, ceil=-1 dB)',
        build: () =>
          makeSimpleEffect('f4-lim-def', (fx) =>
            fx.add('l', limiter, {
              thresholdDb: -1.0,
              releaseMs: 60,
              makeupDb: 0,
              softClip: 0.0,
              mix: 1,
            }),
          ),
      },
      {
        key: 'limiter_tp_5ms',
        label: 'limiter (5ms LA, truePeak=on, ceil=-1 dB)',
        build: () =>
          makeSimpleEffect('f4-lim-tp', (fx) =>
            fx.add('l', limiter, {
              config: { lookaheadMs: 5, truePeak: 1 },
              thresholdDb: -1.0,
              releaseMs: 60,
              makeupDb: 0,
              softClip: 0.0,
              mix: 1,
            }),
          ),
      },
      {
        key: 'limiter_tp_softclip',
        label: 'limiter (5ms LA, truePeak=on, softClip=0.25, ceil=-1 dB)',
        build: () =>
          makeSimpleEffect('f4-lim-tpsc', (fx) =>
            fx.add('l', limiter, {
              config: { lookaheadMs: 5, truePeak: 1 },
              thresholdDb: -1.0,
              releaseMs: 60,
              makeupDb: 0,
              softClip: 0.25,
              mix: 1,
            }),
          ),
      },
      {
        key: 'ott_heavy',
        label: 'multibandDynamics OTT (T=-18, down=6:1, up=0.7)',
        build: () =>
          makeSimpleEffect('f4-ott', (fx) =>
            fx.add('m', multibandDynamics, {
              thresholdDb: -18,
              downRatio: 6,
              upDepth: 0.7,
              attackMs: 8,
              releaseMs: 90,
              mix: 1,
            }),
          ),
      },
      {
        key: 'transient_shaper',
        label: 'transientShaper (atk=+0.8, sus=-0.4)',
        build: () =>
          makeSimpleEffect('f4-tshape', (fx) =>
            fx.add('t', transientShaper, { attack: 0.8, sustain: -0.4, sensitivity: 1.0, mix: 1 }),
          ),
      },
      {
        key: 'noise_gate',
        label: 'noiseGate (T=-24, range=-60, atk=1ms, hold=30ms)',
        build: () =>
          makeSimpleEffect('f4-gate', (fx) =>
            fx.add('g', noiseGate, {
              thresholdDb: -24,
              attackMs: 1,
              holdMs: 30,
              releaseMs: 100,
              rangeDb: -60,
              mix: 1,
            }),
          ),
      },
    ];

    const entries = [];
    for (const c of dynCases) {
      const dev = c.build();
      const lad = await renderAndSave(rawDir, `f4/${c.key}_ladder`, dev, {
        input: ladder.channels,
      });
      const bst = await renderAndSave(rawDir, `f4/${c.key}_burst`, dev, { input: dynBurst });
      const brk = await renderAndSave(rawDir, `aud/f4_${c.key}_break`, dev, { input: drumBreak });
      entries.push({ key: c.key, label: c.label, ladder: lad, burst: bst, breakTake: brk });
      manifest.audition.push({
        family: 'dynamics',
        key: `f4_${c.key}_break`,
        label: `${c.label} (Drum Break)`,
        dryRef: 'raw/ref/dry_break.wav',
        wetRaw: brk.wav,
        stimulus: 'break',
      });
    }
    manifest.families.dynamics = entries;
  }

  // =========================================================================
  // FAMILY 5: PITCH / TIME / SPECTRAL
  // =========================================================================
  if (enabled.has('spectral')) {
    console.log('[5/6] Rendering Pitch / Time / Spectral family...');
    const entries = [];

    const buildPitchSync = (pitchSemitones, formantShift = 0) => {
      const fx = createEffect({
        id: `f5-psm-${pitchSemitones}-${formantShift}`,
        name: 'pitch-sync-mangler',
      });
      const det = fx.add('det', pitchDetector, { minHz: 65, maxHz: 800, threshold: 0.18 });
      const psm = fx.add('psm', pitchSyncMangler, {
        pitchSemitones,
        formantShift,
        smoothGrains: 0.3,
        mix: 1.0,
      });
      fx.connect(fx.inputs.audio, det.inputs.audio);
      fx.connect(fx.inputs.audio, psm.inputs.audio);
      fx.connect(det.outputs.freqHz, psm.inputs.detectedHz);
      fx.connect(psm.outputs.out, fx.outputs.audio);
      return fx;
    };

    const specCases = [
      {
        key: 'pitch_shifter',
        label: 'pitchShifter (delay-line granular)',
        neutral: () =>
          makeSimpleEffect('f5-ps-0', (fx) =>
            fx.add('p', pitchShifter, { pitchSemitones: 0, windowMs: 80, feedback: 0, mix: 1 }),
          ),
        up7: () =>
          makeSimpleEffect('f5-ps-7', (fx) =>
            fx.add('p', pitchShifter, { pitchSemitones: 7, windowMs: 80, feedback: 0, mix: 1 }),
          ),
        down12: () =>
          makeSimpleEffect('f5-ps-m12', (fx) =>
            fx.add('p', pitchShifter, { pitchSemitones: -12, windowMs: 80, feedback: 0, mix: 1 }),
          ),
      },
      {
        key: 'phase_vocoder_bin',
        label: 'phaseVocoder (Bin mapping, 2048)',
        neutral: () =>
          makeSimpleEffect('f5-pvb-0', (fx) =>
            fx.add('p', phaseVocoder, {
              mode: 'Bin mapping',
              pitchSemitones: 0,
              timeStretch: 1,
              wetMix: 1,
              fftOrder: 11,
            }),
          ),
        up7: () =>
          makeSimpleEffect('f5-pvb-7', (fx) =>
            fx.add('p', phaseVocoder, {
              mode: 'Bin mapping',
              pitchSemitones: 7,
              timeStretch: 1,
              wetMix: 1,
              fftOrder: 11,
            }),
          ),
        down12: () =>
          makeSimpleEffect('f5-pvb-m12', (fx) =>
            fx.add('p', phaseVocoder, {
              mode: 'Bin mapping',
              pitchSemitones: -12,
              timeStretch: 1,
              wetMix: 1,
              fftOrder: 11,
            }),
          ),
      },
      {
        key: 'phase_vocoder_stretch',
        label: 'phaseVocoder (Stretch then resample, 2048)',
        neutral: () =>
          makeSimpleEffect('f5-pvs-0', (fx) =>
            fx.add('p', phaseVocoder, {
              mode: 'Stretch then resample',
              pitchSemitones: 0,
              timeStretch: 1,
              wetMix: 1,
              fftOrder: 11,
            }),
          ),
        up7: () =>
          makeSimpleEffect('f5-pvs-7', (fx) =>
            fx.add('p', phaseVocoder, {
              mode: 'Stretch then resample',
              pitchSemitones: 7,
              timeStretch: 1,
              wetMix: 1,
              fftOrder: 11,
            }),
          ),
        down12: () =>
          makeSimpleEffect('f5-pvs-m12', (fx) =>
            fx.add('p', phaseVocoder, {
              mode: 'Stretch then resample',
              pitchSemitones: -12,
              timeStretch: 1,
              wetMix: 1,
              fftOrder: 11,
            }),
          ),
      },
      {
        key: 'phase_vocoder_formant',
        label: 'phaseVocoder (Stretch + Formant Preserve, 2048)',
        neutral: () =>
          makeSimpleEffect('f5-pvf-0', (fx) =>
            fx.add('p', phaseVocoder, {
              mode: 'Stretch then resample',
              pitchSemitones: 0,
              timeStretch: 1,
              wetMix: 1,
              fftOrder: 11,
              formantPreserve: 1,
            }),
          ),
        up7: () =>
          makeSimpleEffect('f5-pvf-7', (fx) =>
            fx.add('p', phaseVocoder, {
              mode: 'Stretch then resample',
              pitchSemitones: 7,
              timeStretch: 1,
              wetMix: 1,
              fftOrder: 11,
              formantPreserve: 1,
            }),
          ),
        down12: () =>
          makeSimpleEffect('f5-pvf-m12', (fx) =>
            fx.add('p', phaseVocoder, {
              mode: 'Stretch then resample',
              pitchSemitones: -12,
              timeStretch: 1,
              wetMix: 1,
              fftOrder: 11,
              formantPreserve: 1,
            }),
          ),
      },
      {
        key: 'pitch_sync_mangler',
        label: 'pitchSyncMangler (TD-PSOLA)',
        neutral: () => buildPitchSync(0, 0),
        up7: () => buildPitchSync(7, 0),
        down12: () => buildPitchSync(-12, 0),
      },
      {
        key: 'granulator',
        label: 'granulator (live ring capture, 60ms)',
        neutral: () =>
          makeSimpleEffect('f5-gran-0', (fx) =>
            fx.add('g', granulator, {
              grainSize: 60,
              density: 28,
              position: 0.08,
              pitch: 0,
              spray: 0.02,
              wetMix: 1,
              freeze: 0,
              enabled: 1,
            }),
          ),
        up7: () =>
          makeSimpleEffect('f5-gran-7', (fx) =>
            fx.add('g', granulator, {
              grainSize: 60,
              density: 28,
              position: 0.08,
              pitch: 7,
              spray: 0.02,
              wetMix: 1,
              freeze: 0,
              enabled: 1,
            }),
          ),
        down12: () =>
          makeSimpleEffect('f5-gran-m12', (fx) =>
            fx.add('g', granulator, {
              grainSize: 60,
              density: 28,
              position: 0.08,
              pitch: -12,
              spray: 0.02,
              wetMix: 1,
              freeze: 0,
              enabled: 1,
            }),
          ),
      },
    ];

    for (const c of specCases) {
      const nChords = await renderAndSave(rawDir, `f5/${c.key}_neutral_chords`, c.neutral(), {
        input: polyChords,
      });
      const nBreak = await renderAndSave(rawDir, `f5/${c.key}_neutral_break`, c.neutral(), {
        input: drumBreak,
      });
      const upChords = await renderAndSave(rawDir, `f5/${c.key}_up7_chords`, c.up7(), {
        input: polyChords,
      });
      const upBreak = await renderAndSave(rawDir, `f5/${c.key}_up7_break`, c.up7(), {
        input: drumBreak,
      });
      const upVowel = await renderAndSave(rawDir, `f5/${c.key}_up7_vowel`, c.up7(), {
        input: vowelPhrase,
      });
      const dnVowel = await renderAndSave(rawDir, `f5/${c.key}_dn12_vowel`, c.down12(), {
        input: vowelPhrase,
      });
      entries.push({
        key: c.key,
        label: c.label,
        neutralChords: nChords,
        neutralBreak: nBreak,
        up7Chords: upChords,
        up7Break: upBreak,
        up7Vowel: upVowel,
        dn12Vowel: dnVowel,
      });

      manifest.audition.push(
        {
          family: 'spectral',
          key: `f5_${c.key}_up7_chords`,
          label: `${c.label} +7st (Poly Chords)`,
          dryRef: 'raw/ref/dry_chords.wav',
          wetRaw: upChords.wav,
          stimulus: 'chords',
        },
        {
          family: 'spectral',
          key: `f5_${c.key}_up7_vowel`,
          label: `${c.label} +7st (Vowel Phrase)`,
          dryRef: 'raw/ref/dry_vowel.wav',
          wetRaw: upVowel.wav,
          stimulus: 'vowel',
        },
        {
          family: 'spectral',
          key: `f5_${c.key}_up7_break`,
          label: `${c.label} +7st (Drum Break)`,
          dryRef: 'raw/ref/dry_break.wav',
          wetRaw: upBreak.wav,
          stimulus: 'break',
        },
      );
    }

    // Spectral Smear (neutral vs smear=0.65)
    const smearNeutral = await renderAndSave(
      rawDir,
      'f5/spectral_smear_neutral_chords',
      makeSimpleEffect('f5-smear-0', (fx) =>
        fx.add('s', spectralSmear, { smear: 0, morph: 0, loopMs: 45, decay: 0.85, mix: 1 }),
      ),
      { input: polyChords },
    );
    const smearWetChords = await renderAndSave(
      rawDir,
      'f5/spectral_smear_wet_chords',
      makeSimpleEffect('f5-smear-wet', (fx) =>
        fx.add('s', spectralSmear, { smear: 0.65, morph: 0.35, loopMs: 60, decay: 0.88, mix: 1 }),
      ),
      { input: polyChords },
    );
    const smearWetBreak = await renderAndSave(
      rawDir,
      'f5/spectral_smear_wet_break',
      makeSimpleEffect('f5-smear-brk', (fx) =>
        fx.add('s', spectralSmear, { smear: 0.65, morph: 0.35, loopMs: 60, decay: 0.88, mix: 1 }),
      ),
      { input: drumBreak },
    );
    manifest.audition.push({
      family: 'spectral',
      key: 'f5_spectral_smear_chords',
      label: 'spectralSmear (smear=0.65, Poly Chords)',
      dryRef: 'raw/ref/dry_chords.wav',
      wetRaw: smearWetChords.wav,
      stimulus: 'chords',
    });

    // Vocoder (saw carrier + vowel phrase modulator)
    const buildVocoder = (formantShift) => {
      const fx = createEffect({ id: `f5-voc-${formantShift}`, name: 'vocoder-test' });
      const car = fx.add('car', oscillator, { waveform: 'saw', frequency: 130.81, level: 0.6 });
      const voc = fx.add('voc', vocoder, {
        formantShift,
        attackMs: 6,
        releaseMs: 35,
        bandwidth: 1.0,
        sibilance: 0.25,
        level: 2.5,
        mix: 1.0,
      });
      fx.connect(car.outputs.out, voc.inputs.carrier);
      fx.connect(fx.inputs.audio, voc.inputs.modulator);
      fx.connect(voc.outputs.out, fx.outputs.audio);
      return fx;
    };
    const voc0 = await renderAndSave(rawDir, 'f5/vocoder_0_vowel', buildVocoder(0), {
      input: vowelPhrase,
    });
    const voc5 = await renderAndSave(rawDir, 'f5/vocoder_p5_vowel', buildVocoder(5), {
      input: vowelPhrase,
    });
    manifest.audition.push({
      family: 'spectral',
      key: 'f5_vocoder_0_vowel',
      label: 'vocoder 0st Formant (Vowel Phrase)',
      dryRef: 'raw/ref/dry_vowel.wav',
      wetRaw: voc0.wav,
      stimulus: 'vowel',
    });

    manifest.families.spectral = {
      pitchProcessors: entries,
      spectralSmear: { neutral: smearNeutral, wetChords: smearWetChords, wetBreak: smearWetBreak },
      vocoder: { shift0: voc0, shift5: voc5 },
    };
  }

  // =========================================================================
  // FAMILY 6: SYNTHS & PHYSICAL MODELS
  // =========================================================================
  if (enabled.has('synths')) {
    console.log('[6/6] Rendering Synths & Physical Models family...');
    // 11-note 5-octave sweep from C2 (36) to C7 (96) in fifth/octave steps (0.45s each = 4.95s)
    const sweepMidi = [36, 43, 48, 55, 60, 67, 72, 79, 84, 91, 96];
    const stepSec = 0.45;
    const sweepSec = sweepMidi.length * stepSec + 0.15;
    const sweepNotes = sweepMidi.map((note, idx) => ({
      note,
      velocity: 112,
      start: +(idx * stepSec + 0.01).toFixed(4),
      duration: +(stepSec - 0.06).toFixed(4),
    }));

    const synthEntries = [];

    // 1. wavetableOsc (BasicShapes saw at pos=0.5, no warp)
    const buildWt = (table, tablePos, warpMode = 'None', warp = 0) => {
      const inst = createInstrument({ id: `f6-wt-${table}-${warpMode}`, name: 'wt-sweep' });
      const alloc = inst.add('alloc', voiceAllocator, {});
      const wt = inst.add('wt', wavetableOsc, {
        table,
        tablePos,
        warpMode,
        warp,
        unison: 1,
        level: 0.85,
      });
      const env = inst.add('env', adsr, {
        attack: 0.004,
        decay: 0.05,
        sustain: 0.9,
        release: 0.03,
      });
      inst.connect(inst.inputs.midi, alloc.inputs.midi);
      inst.connect(alloc.outputs['pitch-1'], wt.inputs.freqHz);
      inst.connect(alloc.outputs['gate-1'], env.inputs.gate);
      inst.chain(wt, env, inst.outputs.audio);
      return inst;
    };

    const wtSaw = await renderAndSave(
      rawDir,
      'f6/wavetable_saw_5oct',
      buildWt('BasicShapes', 0.5, 'None', 0),
      { seconds: sweepSec, notes: sweepNotes },
    );
    const wtSync = await renderAndSave(
      rawDir,
      'f6/wavetable_sync_5oct',
      buildWt('BasicShapes', 0.5, 'Sync', 0.7),
      { seconds: sweepSec, notes: sweepNotes },
    );
    const wtFold = await renderAndSave(
      rawDir,
      'f6/wavetable_fold_5oct',
      buildWt('BasicShapes', 0.5, 'Fold', 0.75),
      { seconds: sweepSec, notes: sweepNotes },
    );
    synthEntries.push(
      { key: 'wavetable_saw', label: 'wavetableOsc BasicShapes Saw (C2-C7)', render: wtSaw },
      { key: 'wavetable_sync', label: 'wavetableOsc Warp=Sync 0.7 (C2-C7)', render: wtSync },
      { key: 'wavetable_fold', label: 'wavetableOsc Warp=Fold 0.75 (C2-C7)', render: wtFold },
    );

    // 2. fmOperator (2-op FM ratio=2, pmIndex=4, plus self-feedback=0.65)
    const buildFm = (pmIndex, feedback) => {
      const id = `f6-fm-${pmIndex}-${feedback}`.replace(/[^a-zA-Z0-9_-]/g, '_');
      const inst = createInstrument({ id, name: 'fm-sweep' });
      const alloc = inst.add('alloc', voiceAllocator, {});
      const mod = inst.add('mod', fmOperator, {
        waveform: 'Sine',
        ratio: 2.0,
        level: 0.85,
        feedback,
      });
      const car = inst.add('car', fmOperator, {
        waveform: 'Sine',
        ratio: 1.0,
        pmIndex,
        level: 0.85,
      });
      const env = inst.add('env', adsr, {
        attack: 0.004,
        decay: 0.05,
        sustain: 0.9,
        release: 0.03,
      });
      inst.connect(inst.inputs.midi, alloc.inputs.midi);
      inst.connect(alloc.outputs['pitch-1'], mod.inputs.freqHz);
      inst.connect(alloc.outputs['pitch-1'], car.inputs.freqHz);
      inst.connect(mod.outputs.out, car.inputs.pm);
      inst.connect(alloc.outputs['gate-1'], env.inputs.gate);
      inst.chain(car, env, inst.outputs.audio);
      return inst;
    };
    const fm2op = await renderAndSave(rawDir, 'f6/fm_2op_5oct', buildFm(4.0, 0.0), {
      seconds: sweepSec,
      notes: sweepNotes,
    });
    const fmFb = await renderAndSave(rawDir, 'f6/fm_feedback_5oct', buildFm(3.0, 0.7), {
      seconds: sweepSec,
      notes: sweepNotes,
    });
    synthEntries.push(
      { key: 'fm_2op', label: 'fmOperator 2-op (idx=4.0, C2-C7)', render: fm2op },
      { key: 'fm_feedback', label: 'fmOperator Feedback (fb=0.7, C2-C7)', render: fmFb },
    );

    // 3. bowedString (direct MIDI, vibrato=0 for pure intonation check + musical vibrato audition)
    const buildBowed = (vibratoDepth) => {
      const id = `f6-bowed-${vibratoDepth}`.replace(/[^a-zA-Z0-9_-]/g, '_');
      const inst = createInstrument({ id, name: 'bowed-sweep' });
      const bow = inst.add('bow', bowedString, {
        bowForce: 3.2,
        bowVelocity: 0.6,
        bowPosition: 0.14,
        brightness: 0.68,
        bodyResonance: 0.5,
        vibratoDepth,
        level: 0.75,
      });
      inst.chain(inst.inputs.midi, bow, inst.outputs.audio);
      return inst;
    };
    // Note: bowedString freqHz clamps at [32..2000], so C7 (2093 Hz) will also test clamping!
    const bowedClean = await renderAndSave(rawDir, 'f6/bowed_string_5oct', buildBowed(0.0), {
      seconds: sweepSec,
      notes: sweepNotes,
    });
    const bowedMus = await renderAndSave(rawDir, 'aud/f6_bowed_musical', buildBowed(0.22), {
      seconds: 3.6,
      notes: [
        { note: 57, velocity: 105, start: 0.05, duration: 0.85 },
        { note: 60, velocity: 108, start: 0.92, duration: 0.85 },
        { note: 64, velocity: 112, start: 1.8, duration: 0.85 },
        { note: 69, velocity: 115, start: 2.68, duration: 0.85 },
      ],
    });
    synthEntries.push({
      key: 'bowed_string',
      label: 'bowedString (C2-C7, vib=0)',
      render: bowedClean,
    });

    // 4. pluckedString (voiceAllocator -> freqHz & gate)
    const buildPlucked = (stiffness) => {
      const id = `f6-pluck-${stiffness}`.replace(/[^a-zA-Z0-9_-]/g, '_');
      const inst = createInstrument({ id, name: 'pluck-sweep' });
      const alloc = inst.add('alloc', voiceAllocator, {});
      const pl = inst.add('pl', pluckedString, {
        decay: 1.8,
        brightness: 0.78,
        pickPosition: 0.22,
        stiffness,
        stereoWidth: 0.35,
        level: 0.9,
      });
      inst.connect(inst.inputs.midi, alloc.inputs.midi);
      inst.connect(alloc.outputs['pitch-1'], pl.inputs.freqHz);
      inst.connect(alloc.outputs['gate-1'], pl.inputs.gate);
      inst.connect(pl.outputs.out, inst.outputs.audio);
      return inst;
    };
    const pluckClean = await renderAndSave(rawDir, 'f6/plucked_string_5oct', buildPlucked(0.12), {
      seconds: sweepSec,
      notes: sweepNotes,
    });
    const pluckStiff = await renderAndSave(
      rawDir,
      'f6/plucked_string_stiff_5oct',
      buildPlucked(0.6),
      {
        seconds: sweepSec,
        notes: sweepNotes,
      },
    );
    synthEntries.push(
      { key: 'plucked_string', label: 'pluckedString (stiff=0.12, C2-C7)', render: pluckClean },
      {
        key: 'plucked_string_stiff',
        label: 'pluckedString (stiff=0.60, C2-C7)',
        render: pluckStiff,
      },
    );

    // 5. membraneDrum (MIDI pitch sweep C2..C5)
    const drumInst = createInstrument({ id: 'f6-drum', name: 'drum-sweep' });
    const drum = drumInst.add('drum', membraneDrum, {
      decayS: 0.4,
      pitchDrop: 6,
      pitchDecayMs: 35,
      strikePos: 0.28,
      hardness: 0.7,
      inharmonic: 1.0,
      snareBuzz: 0.3,
      level: 0.85,
    });
    drumInst.chain(drumInst.inputs.midi, drum, drumInst.outputs.audio);
    const drumNotes = [36, 43, 48, 55, 60, 67, 72].map((note, idx) => ({
      note,
      velocity: 118,
      start: +(idx * 0.45 + 0.02).toFixed(4),
      duration: 0.15,
    }));
    const drumSweep = await renderAndSave(rawDir, 'f6/membrane_drum_sweep', drumInst, {
      seconds: 3.4,
      notes: drumNotes,
    });
    synthEntries.push({
      key: 'membrane_drum',
      label: 'membraneDrum (MIDI C2-C5 + snareBuzz)',
      render: drumSweep,
    });

    // 6. chaosOsc (Lorenz, Chua, Rungler rate sweep)
    const chaosInst = createInstrument({ id: 'f6-chaos', name: 'chaos-sweep' });
    const chaos = chaosInst.add('ch', chaosOsc, {
      mode: 'Lorenz',
      rateHz: 80,
      chaos: 0.72,
      stereoSpread: 0.85,
      level: 0.7,
    });
    chaosInst.connect(chaos.outputs.out, chaosInst.outputs.audio);
    chaosInst.control('rate', chaos.parameters.rateHz);
    chaosInst.control('mode', chaos.parameters.mode);
    const chaosAuto = [];
    for (let i = 0; i <= 60; i++) {
      const f = i / 60;
      chaosAuto.push({ time: +(f * 3.0).toFixed(4), control: 'rate', value: 55 * Math.pow(36, f) });
    }
    const chaosLorenz = await renderAndSave(rawDir, 'f6/chaos_lorenz_sweep', chaosInst, {
      seconds: 3.0,
      automation: chaosAuto,
      controls: { mode: 'Lorenz' },
    });
    const chaosRungler = await renderAndSave(rawDir, 'f6/chaos_rungler_sweep', chaosInst, {
      seconds: 3.0,
      automation: chaosAuto,
      controls: { mode: 'Rungler' },
    });
    synthEntries.push(
      { key: 'chaos_lorenz', label: 'chaosOsc Lorenz (55-2000 Hz)', render: chaosLorenz },
      { key: 'chaos_rungler', label: 'chaosOsc Rungler (55-2000 Hz)', render: chaosRungler },
    );

    // Audition entries for Synths (standalone dryRef=null)
    for (const item of [
      { key: 'f6_wt_saw', label: 'wavetableOsc BasicShapes Saw (C2-C7)', raw: wtSaw.wav },
      { key: 'f6_wt_sync', label: 'wavetableOsc Warp=Sync (C2-C7)', raw: wtSync.wav },
      { key: 'f6_fm_2op', label: 'fmOperator 2-op (C2-C7)', raw: fm2op.wav },
      { key: 'f6_bowed_5oct', label: 'bowedString Sweep (C2-C7)', raw: bowedClean.wav },
      { key: 'f6_bowed_mus', label: 'bowedString Musical Phrase (A3-A4)', raw: bowedMus.wav },
      { key: 'f6_plucked_5oct', label: 'pluckedString Sweep (C2-C7)', raw: pluckClean.wav },
      { key: 'f6_membrane_drum', label: 'membraneDrum Pitch Sweep', raw: drumSweep.wav },
      { key: 'f6_chaos_lorenz', label: 'chaosOsc Lorenz Rate Sweep', raw: chaosLorenz.wav },
    ]) {
      manifest.audition.push({
        family: 'synths',
        key: item.key,
        label: item.label,
        dryRef: null,
        wetRaw: item.raw,
        stimulus: 'synth',
      });
    }

    manifest.families.synths = {
      sweepMidi,
      stepSec,
      entries: synthEntries,
    };
  }

  const manifestPath = path.join(outDir, 'render-manifest.json');
  fs.writeFileSync(manifestPath, JSON.stringify(manifest, null, 2));
  console.log(`Rendered manifest written to ${manifestPath}`);
  return manifest;
}

if (import.meta.url === `file://${process.argv[1]}`) {
  const args = process.argv.slice(2);
  let outDir = null;
  let only = null;
  let breakWavPath = null;
  for (let i = 0; i < args.length; i++) {
    if (args[i] === '--out') outDir = args[++i];
    else if (args[i] === '--only') only = args[++i].split(',').map((s) => s.trim());
    else if (args[i] === '--break-wav') breakWavPath = args[++i];
  }
  if (!outDir) {
    console.error(
      'Usage: node scripts/dsp-bench/render-bench.mjs --out <dir> [--only f1,f2] [--break-wav path]',
    );
    process.exit(2);
  }
  await renderBenchSuite({ outDir, families: only, breakWavPath });
}
