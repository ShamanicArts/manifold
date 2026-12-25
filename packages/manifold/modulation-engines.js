// @ts-self-types="./modulation-engines.d.ts"
/**
 * Declarative Modulation & Time-Scrub Meta-Primitives composed purely from
 * Manifold's atomic DSP primitives (`biquad` Allpass, `delayTap`, `microLooper`,
 * `spectralFreeze`, `lfo`, `fixedGain`, `linearBlend`, `device.feedbackLoop`).
 *
 * Every builder returns a normal `Device` — inspectable, nestable, automatable,
 * and exportable directly to CLAP, VST3, standalone, or browser AudioWorklet
 * with zero audio-thread JS.
 */

import { createEffect } from './device.js';
import {
  biquad,
  cvMix,
  delayTap,
  fixedGain,
  gain,
  lfo,
  linearBlend,
  microLooper,
  modulatedGain,
  slewControl,
  spectralFreeze,
  stereoWidener,
} from './device-primitives.js';

export const PHASER_PRESETS = Object.freeze({
  classic4: Object.freeze({
    label: 'Classic 4-Stage',
    stages: 4,
    rateHz: 0.45,
    centerHz: 850,
    depth: 0.65,
    q: 0.75,
    feedback: 0.45,
    mix: 0.5,
  }),
  deep6: Object.freeze({
    label: 'Deep 6-Stage',
    stages: 6,
    rateHz: 0.3,
    centerHz: 680,
    depth: 0.75,
    q: 0.9,
    feedback: 0.6,
    mix: 0.55,
  }),
  stereoJet: Object.freeze({
    label: 'Stereo Wide Phaser',
    stages: 4,
    rateHz: 0.6,
    centerHz: 1100,
    depth: 0.7,
    q: 0.85,
    feedback: 0.55,
    stereo: true,
    mix: 0.55,
  }),
  subtleWarm: Object.freeze({
    label: 'Subtle Sweep',
    stages: 4,
    rateHz: 0.2,
    centerHz: 600,
    depth: 0.35,
    q: 0.65,
    feedback: 0.25,
    mix: 0.4,
  }),
});

export const CHORUS_PRESETS = Object.freeze({
  ensemble: Object.freeze({
    label: 'Stereo Ensemble',
    delayMs: 14,
    rateHz: 0.65,
    depthMs: 4.5,
    toneHz: 9500,
    mix: 0.5,
  }),
  dimension: Object.freeze({
    label: 'Wide Dimension',
    delayMs: 11,
    rateHz: 0.35,
    depthMs: 3.2,
    toneHz: 11000,
    mix: 0.45,
  }),
  lushDetune: Object.freeze({
    label: 'Lush Detune',
    delayMs: 19,
    rateHz: 0.9,
    depthMs: 6.5,
    toneHz: 7200,
    mix: 0.6,
  }),
  subtleWide: Object.freeze({
    label: 'Subtle Polish',
    delayMs: 9,
    rateHz: 0.4,
    depthMs: 2.0,
    toneHz: 14000,
    mix: 0.32,
  }),
});

export const FLANGER_PRESETS = Object.freeze({
  jet: Object.freeze({
    label: 'Jet Sweep',
    delayMs: 3.2,
    rateHz: 0.28,
    depthMs: 2.4,
    feedback: 0.68,
    invertFeedback: false,
    mix: 0.5,
  }),
  hollow: Object.freeze({
    label: 'Hollow Negative',
    delayMs: 2.6,
    rateHz: 0.38,
    depthMs: 2.0,
    feedback: 0.62,
    invertFeedback: true,
    mix: 0.5,
  }),
  metallic: Object.freeze({
    label: 'Metallic Comb',
    delayMs: 4.8,
    rateHz: 0.16,
    depthMs: 1.5,
    feedback: 0.78,
    invertFeedback: false,
    mix: 0.55,
  }),
  subtle: Object.freeze({
    label: 'Subtle Ribbon',
    delayMs: 2.0,
    rateHz: 0.45,
    depthMs: 1.2,
    feedback: 0.35,
    invertFeedback: false,
    mix: 0.35,
  }),
});

export const TIME_SCRUB_PRESETS = Object.freeze({
  wobble: Object.freeze({
    label: 'Tape Wobble',
    delayMs: 18,
    scrubMode: 'Varispeed',
    scrubRateHz: 1.4,
    scrubDepth: 0.35,
    loopMs: 45,
    loopSpeed: 1,
    loopFreeze: 'Off',
    spectralFreeze: 'Off',
    spectralDecay: 0.4,
    spectralTiltDb: 0,
    loopMix: 0,
    spectralMix: 0,
    mix: 0.85,
  }),
  stutterFreeze: Object.freeze({
    label: 'Micro-Loop Freeze',
    delayMs: 10,
    scrubMode: 'Crossfade',
    scrubRateHz: 0.5,
    scrubDepth: 0,
    loopMs: 32,
    loopSpeed: 1,
    loopFreeze: 'On',
    spectralFreeze: 'Off',
    spectralDecay: 0.6,
    spectralTiltDb: 0,
    loopMix: 1,
    spectralMix: 0.25,
    mix: 1,
  }),
  spectralHold: Object.freeze({
    label: 'Spectral Pad Smear',
    delayMs: 12,
    scrubMode: 'Varispeed',
    scrubRateHz: 0.25,
    scrubDepth: 0.1,
    loopMs: 60,
    loopSpeed: 0.5,
    loopFreeze: 'Off',
    spectralFreeze: 'Off',
    spectralDecay: 0.92,
    spectralTiltDb: 2.5,
    loopMix: 0.2,
    spectralMix: 1,
    mix: 0.75,
  }),
  reverseGlitch: Object.freeze({
    label: 'Reverse Micro-Grain',
    delayMs: 24,
    scrubMode: 'Crossfade',
    scrubRateHz: 2.0,
    scrubDepth: 0.15,
    loopMs: 55,
    loopSpeed: -1,
    loopFreeze: 'Off',
    spectralFreeze: 'Off',
    spectralDecay: 0.7,
    spectralTiltDb: -1.5,
    loopMix: 0.85,
    spectralMix: 0.35,
    mix: 0.85,
  }),
});

/**
 * Create a declarative stereo Phaser Engine composed from cascaded `biquad`
 * Allpass stages, `lfo` via core `ModulationTable` (`scale: 'log'`, optional
 * `stereo: true` L/R counter-sweep), optional feedback via `feedbackLoop`,
 * and `linearBlend`.
 */
export function createPhaserEngine(options = {}) {
  const presetKey = options.preset ?? 'classic4';
  const preset = PHASER_PRESETS[presetKey];
  if (!preset) {
    throw new RangeError(
      `Unknown phaser preset "${presetKey}". Available presets: ${Object.keys(PHASER_PRESETS).join(', ')}`,
    );
  }
  const stagesCount = Math.max(2, Math.min(8, Math.round(options.stages ?? preset.stages ?? 4)));
  const useStereo = Boolean(options.stereo ?? preset.stereo);
  const fx = createEffect({
    id: options.id ?? `manifold-phaser-${presetKey}`,
    name: options.name ?? `Manifold ${preset.label}`,
  });

  const modLfo = fx.add('mod_lfo', lfo, {
    waveform: 'Sine',
    rate: options.rateHz ?? preset.rateHz,
  });
  fx.modSource('lfo', modLfo.outputs.out, { bipolar: true, label: 'LFO' });

  const centerHz = options.centerHz ?? preset.centerHz;
  const q = options.q ?? preset.q;
  const depth = options.depth ?? preset.depth;
  const stageNodes = [];

  const loop = fx.feedbackLoop(
    'phaser_loop',
    fx.inputs.audio,
    {
      delayMs: 1.0,
      maxDelayMs: 50,
      feedback: options.feedback ?? preset.feedback,
      mix: options.mix ?? preset.mix,
    },
    (loopIn, dev) => {
      let prev = loopIn;
      for (let i = 0; i < stagesCount; i += 1) {
        const st = dev.add(`ap_${i + 1}`, biquad, {
          mode: 'Allpass',
          freqHz: centerHz,
          q,
          mix: 1,
        });
        dev.connect(prev, st.inputs.audio);
        stageNodes.push(st);
        prev = st.outputs.out;
      }
      return prev;
    },
  );
  fx.connect(loop.output, fx.outputs.audio);

  for (let i = 0; i < stageNodes.length; i += 1) {
    fx.modRoute('lfo', stageNodes[i].parameters.freqHz, {
      amount: depth,
      bipolar: true,
      stereo: useStereo,
      scale: 'log',
    });
  }
  fx.expose('Phaser', {
    rateHz: [modLfo.parameters.rate, { label: 'Rate', unit: 'Hz', scale: 'log' }],
    centerHz: [stageNodes[0].parameters.freqHz, { label: 'Center', unit: 'Hz', scale: 'log' }],
    q: [stageNodes[0].parameters.q, { label: 'Resonance' }],
    feedback: [loop.parameters.feedback, { label: 'Feedback', max: 0.92 }],
    mix: [loop.parameters.mix, { label: 'Mix' }],
  });

  if (options.includePresets ?? true) {
    for (const p of Object.values(PHASER_PRESETS)) {
      fx.preset(p.label, {
        rateHz: p.rateHz,
        centerHz: p.centerHz,
        q: p.q,
        feedback: p.feedback,
        mix: p.mix,
      });
    }
  }
  return fx;
}

/**
 * Create a declarative stereo Chorus Engine composed from `delayTap` (`Varispeed`,
 * stereo L/R counter-modulated via `ModulationTable`), `lfo`, `biquad` high-cut
 * tone shaping, and `linearBlend`.
 */
export function createChorusEngine(options = {}) {
  const presetKey = options.preset ?? 'ensemble';
  const preset = CHORUS_PRESETS[presetKey];
  if (!preset) {
    throw new RangeError(
      `Unknown chorus preset "${presetKey}". Available presets: ${Object.keys(CHORUS_PRESETS).join(', ')}`,
    );
  }
  const fx = createEffect({
    id: options.id ?? `manifold-chorus-${presetKey}`,
    name: options.name ?? `Manifold ${preset.label}`,
  });

  const tap = fx.add('tap', delayTap, {
    config: { maxDelayMs: 120 },
    delayMs: options.delayMs ?? preset.delayMs,
    mode: 'Varispeed',
    smoothMs: 5,
    freeze: 'Off',
    mix: 1,
  });
  const tone = fx.add('tone', biquad, {
    mode: 'Lowpass',
    freqHz: options.toneHz ?? preset.toneHz,
    q: 0.707,
    mix: 1,
  });
  const modLfo = fx.add('mod_lfo', lfo, {
    waveform: 'Sine',
    rate: options.rateHz ?? preset.rateHz,
  });
  const wetDry = fx.add('wet_dry', linearBlend, { mix: options.mix ?? preset.mix });

  fx.chain(fx.inputs.audio, tap, tone);
  fx.connect(fx.inputs.audio, wetDry.inputs.a);
  fx.connect(tone.outputs.out, wetDry.inputs.b);
  fx.connect(wetDry.outputs.out, fx.outputs.audio);

  fx.modSource('lfo', modLfo.outputs.out, { bipolar: true, label: 'Chorus LFO' });
  const depthMs = options.depthMs ?? preset.depthMs;
  fx.modRoute('lfo', tap.parameters.delayMs, {
    amount: Math.min(0.25, depthMs / 4000),
    bipolar: true,
    stereo: true,
  });

  fx.expose('Chorus', {
    rateHz: [modLfo.parameters.rate, { label: 'Rate', unit: 'Hz', scale: 'log' }],
    delayMs: [tap.parameters.delayMs, { label: 'Delay', unit: 'ms' }],
    toneHz: [tone.parameters.freqHz, { label: 'Tone', unit: 'Hz', scale: 'log' }],
    mix: [wetDry.parameters.mix, { label: 'Mix' }],
  });

  if (options.includePresets ?? true) {
    for (const p of Object.values(CHORUS_PRESETS)) {
      fx.preset(p.label, {
        rateHz: p.rateHz,
        delayMs: p.delayMs,
        toneHz: p.toneHz,
        mix: p.mix,
      });
    }
  }
  return fx;
}

/**
 * Create a declarative stereo Flanger Engine composed from `delayTap` (`Varispeed`),
 * `lfo` via `ModulationTable`, `feedbackLoop`, and optional polarity inversion
 * (`fixedGain(-1)`) for hollow negative-feedback flanging.
 */
export function createFlangerEngine(options = {}) {
  const presetKey = options.preset ?? 'jet';
  const preset = FLANGER_PRESETS[presetKey];
  if (!preset) {
    throw new RangeError(
      `Unknown flanger preset "${presetKey}". Available presets: ${Object.keys(FLANGER_PRESETS).join(', ')}`,
    );
  }
  const invertFeedback = Boolean(options.invertFeedback ?? preset.invertFeedback);
  const fx = createEffect({
    id: options.id ?? `manifold-flanger-${presetKey}`,
    name: options.name ?? `Manifold ${preset.label}`,
  });

  const modLfo = fx.add('mod_lfo', lfo, {
    waveform: 'Triangle',
    rate: options.rateHz ?? preset.rateHz,
  });
  fx.modSource('lfo', modLfo.outputs.out, { bipolar: true, label: 'Flanger LFO' });

  let tap = null;
  const loop = fx.feedbackLoop(
    'flanger_loop',
    fx.inputs.audio,
    {
      delayMs: 1.0,
      maxDelayMs: 50,
      feedback: options.feedback ?? preset.feedback,
      mix: options.mix ?? preset.mix,
    },
    (loopIn, dev) => {
      tap = dev.add('tap', delayTap, {
        config: { maxDelayMs: 40 },
        delayMs: options.delayMs ?? preset.delayMs,
        mode: 'Varispeed',
        smoothMs: 2,
        freeze: 'Off',
        mix: 1,
      });
      dev.connect(loopIn, tap.inputs.audio);
      if (invertFeedback) {
        const inv = dev.add('invert_fb', fixedGain, { config: { gain: -1 } });
        dev.connect(tap.outputs.out, inv.inputs.audio);
        return inv.outputs.out;
      }
      return tap.outputs.out;
    },
  );
  fx.connect(loop.output, fx.outputs.audio);

  const depthMs = options.depthMs ?? preset.depthMs;
  fx.modRoute('lfo', tap.parameters.delayMs, {
    amount: Math.min(0.1, depthMs / 4000),
    bipolar: true,
    stereo: Boolean(options.stereo),
  });

  fx.expose('Flanger', {
    rateHz: [modLfo.parameters.rate, { label: 'Rate', unit: 'Hz', scale: 'log' }],
    delayMs: [tap.parameters.delayMs, { label: 'Delay', unit: 'ms' }],
    feedback: [loop.parameters.feedback, { label: 'Feedback', max: 0.92 }],
    mix: [loop.parameters.mix, { label: 'Mix' }],
  });

  if (options.includePresets ?? true) {
    for (const p of Object.values(FLANGER_PRESETS)) {
      fx.preset(p.label, {
        rateHz: p.rateHz,
        delayMs: p.delayMs,
        feedback: p.feedback,
        mix: p.mix,
      });
    }
  }
  return fx;
}

/**
 * Create a declarative Time-Scrub & Spectral Hold Engine composed from
 * `delayTap` + `microLooper` + `spectralFreeze` + `lfo` + `linearBlend`.
 */
export function createTimeScrubEngine(options = {}) {
  const presetKey = options.preset ?? 'wobble';
  const preset = TIME_SCRUB_PRESETS[presetKey];
  if (!preset) {
    throw new RangeError(
      `Unknown time scrub preset "${presetKey}". Available presets: ${Object.keys(TIME_SCRUB_PRESETS).join(', ')}`,
    );
  }
  const fx = createEffect({
    id: options.id ?? `manifold-timescrub-${presetKey}`,
    name: options.name ?? `Manifold ${preset.label}`,
  });

  const scrub = fx.add('scrub', delayTap, {
    config: { maxDelayMs: 2000 },
    delayMs: options.delayMs ?? preset.delayMs,
    mode: options.scrubMode ?? preset.scrubMode,
    smoothMs: 8,
    freeze: 'Off',
    mix: 1,
  });
  const looper = fx.add('looper', microLooper, {
    loopMs: options.loopMs ?? preset.loopMs,
    speed: options.loopSpeed ?? preset.loopSpeed,
    freeze: options.loopFreeze ?? preset.loopFreeze,
    crossfade: 0.2,
    mix: options.loopMix ?? preset.loopMix,
  });
  const freeze = fx.add('freeze', spectralFreeze, {
    freeze: options.spectralFreeze ?? preset.spectralFreeze,
    decay: options.spectralDecay ?? preset.spectralDecay,
    tiltDb: options.spectralTiltDb ?? preset.spectralTiltDb,
    mix: options.spectralMix ?? preset.spectralMix,
  });
  const modLfo = fx.add('scrub_lfo', lfo, {
    waveform: 'Sine',
    rate: options.scrubRateHz ?? preset.scrubRateHz,
  });
  const wetDry = fx.add('wet_dry', linearBlend, { mix: options.mix ?? preset.mix });

  fx.chain(fx.inputs.audio, scrub, looper, freeze);
  fx.connect(fx.inputs.audio, wetDry.inputs.a);
  fx.connect(freeze.outputs.out, wetDry.inputs.b);
  fx.connect(wetDry.outputs.out, fx.outputs.audio);

  fx.modSource('scrubLfo', modLfo.outputs.out, { bipolar: true, label: 'Scrub LFO' });
  const scrubDepth = options.scrubDepth ?? preset.scrubDepth;
  if (scrubDepth > 0) {
    fx.modRoute('scrubLfo', scrub.parameters.delayMs, {
      amount: Math.min(0.1, scrubDepth * 0.01),
      bipolar: true,
    });
  }

  fx.expose('Time Scrub', {
    delayMs: [scrub.parameters.delayMs, { label: 'Delay', unit: 'ms' }],
    scrubMode: [scrub.parameters.mode, { label: 'Scrub Mode' }],
    scrubRateHz: [modLfo.parameters.rate, { label: 'Scrub Rate', unit: 'Hz', scale: 'log' }],
    mix: [wetDry.parameters.mix, { label: 'Mix' }],
  });
  fx.expose('Micro-Loop & Freeze', {
    loopMs: [looper.parameters.loopMs, { label: 'Loop', unit: 'ms' }],
    loopSpeed: [looper.parameters.speed, { label: 'Speed' }],
    loopFreeze: [looper.parameters.freeze, { label: 'Loop Freeze' }],
    loopMix: [looper.parameters.mix, { label: 'Loop Mix' }],
    spectralFreeze: [freeze.parameters.freeze, { label: 'Spec Freeze' }],
    spectralDecay: [freeze.parameters.decay, { label: 'Spec Decay' }],
    spectralTiltDb: [freeze.parameters.tiltDb, { label: 'Spec Tilt', unit: 'dB' }],
    spectralMix: [freeze.parameters.mix, { label: 'Spec Mix' }],
  });

  if (options.includePresets ?? true) {
    for (const p of Object.values(TIME_SCRUB_PRESETS)) {
      fx.preset(p.label, {
        delayMs: p.delayMs,
        scrubMode: p.scrubMode,
        scrubRateHz: p.scrubRateHz,
        loopMs: p.loopMs,
        loopSpeed: p.loopSpeed,
        loopFreeze: p.loopFreeze,
        loopMix: p.loopMix,
        spectralFreeze: p.spectralFreeze,
        spectralDecay: p.spectralDecay,
        spectralTiltDb: p.spectralTiltDb,
        spectralMix: p.spectralMix,
        mix: p.mix,
      });
    }
  }
  return fx;
}

// The route table scales amounts by the destination's full parameter span,
// even when a tap reserves a smaller ring buffer than its 4000 ms maximum.
const LFO_RATE_SPAN_HZ = 20 - 0.05;
const TAP_SPAN_MS = 4000;
const MS_PER_METRE = 1000 / 343;

function bounded(key, value, min, max) {
  if (!Number.isFinite(value) || value < min || value > max) {
    throw new RangeError(`${key} must be between ${min} and ${max}`);
  }
  return value;
}

const hornDefaults = {
  slowHz: 0.7,
  fastHz: 7,
  riseSamples: 7480,
  fallSamples: 11760,
  radiusM: 0.19,
  distanceM: 1.28,
  directivity: 0.23,
  level: 1,
};
const drumDefaults = {
  slowHz: 0.51,
  fastHz: 5,
  riseSamples: 23680,
  fallSamples: 35840,
  radiusM: 0.24,
  distanceM: 1.51,
  directivity: 0.15,
  level: 1,
};

/**
 * Split the mono input with a fourth-order Linkwitz-Riley crossover. Each
 * rotor drives two opposite virtual microphones. First-order path lengths
 * D ± r sin(θ) approximate far-field motion, with gain highest at the
 * nearer mic. The shared speed command preserves both rotor phases.
 * The two inertia filters use samples. Motor rate and tap delay each use
 * the previous 32-frame CV latch, while amplitude follows the audio-rate sine.
 */
export function createRotaryCabinetEngine(options = {}) {
  const fx = createEffect({
    id: options.id ?? 'manifold-rotary-cabinet',
    name: options.name ?? 'Manifold Rotary Cabinet',
  });
  const freqHz = bounded('crossoverHz', options.crossoverHz ?? 800, 80, 4000);
  const offset = bounded('speed', options.speed ?? 0, 0, 1);
  const command = fx.add('gear', cvMix, { offset });
  const mono = fx.add('mono', stereoWidener, { width: 0, monoLow: 'Off' });
  fx.chain(fx.inputs.audio, mono);
  const paths = [];

  function addRotor(id, mode, defaults) {
    const settings = options[id] ?? {};
    const read = (key, lo, hi) => bounded(`${id}.${key}`, settings[key] ?? defaults[key], lo, hi);
    const slow = read('slowHz', 0.05, 20);
    const fast = read('fastHz', slow, 20);
    const radius = read('radiusM', 0, 1);
    // Leave headroom in the fixed 12 ms ring at both extremes of motion.
    const distance = read('distanceM', radius + 0.1, 4 - radius);
    const depth = read('directivity', 0, 0.5);
    const filter = { mode, freqHz, q: Math.SQRT1_2, mix: 1 };
    const first = fx.add(id + 'Cut1', biquad, filter);
    const second = fx.add(id + 'Cut2', biquad, filter);
    const band = fx.add(id + 'Level', gain, { level: read('level', 0, 1) });
    fx.chain(mono, first, second, band);

    const mass = fx.add(id + 'Mass', slewControl, {
      riseSamples: read('riseSamples', 1, 96000),
      fallSamples: read('fallSamples', 1, 96000),
    });
    fx.connect(command.outputs.out, mass.inputs.cv);
    const motor = fx.add(id + 'Rotor', lfo, { waveform: 'Sine', rate: slow });
    fx.modSource(id + 'Target', mass.outputs.out, { bipolar: false, label: id + ' speed' });
    fx.modRoute(id + 'Target', motor.parameters.rate, {
      amount: (fast - slow) / LFO_RATE_SPAN_HZ,
      bipolar: false,
    });
    fx.modSource(id + 'Angle', motor.outputs.out, { bipolar: true, label: id + ' direction' });
    for (const [side, phase, pan] of [
      ['Left', 'out', -1],
      ['Right', 'inv', 1],
    ]) {
      const mic = fx.add(id + side + 'Mic', delayTap, {
        config: { maxDelayMs: 12 },
        delayMs: distance * MS_PER_METRE,
        mode: 'Varispeed',
        smoothMs: 0.62,
        mix: 1,
      });
      fx.modRoute(id + 'Angle', mic.parameters.delayMs, {
        amount: (pan * radius * MS_PER_METRE) / TAP_SPAN_MS,
        bipolar: true,
      });
      const lobe = fx.add(id + side + 'Lobe', modulatedGain, { base: 1 - depth, depth });
      fx.connect(motor.outputs[phase], lobe.inputs.cv);
      fx.chain(band, mic, lobe);
      paths.push([lobe, 1, pan]);
    }
    return band;
  }

  const horn = addRotor('horn', 'Highpass', hornDefaults);
  const drum = addRotor('drum', 'Lowpass', drumDefaults);
  fx.expose('Cabinet', {
    speed: [command.parameters.offset, { label: 'Motor', min: 0, max: 1 }],
    horn: [horn.parameters.level, { label: 'Horn', min: 0, max: 1 }],
    drum: [drum.parameters.level, { label: 'Drum', min: 0, max: 1 }],
  });
  fx.chain(fx.mix('microphones', paths), fx.outputs.audio);
  return fx;
}
