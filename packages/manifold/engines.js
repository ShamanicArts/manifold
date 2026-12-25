// @ts-self-types="./engines.d.ts"
/**
 * Composable Space & Time Engines built purely from Manifold's core and FX
 * primitives (`earlyReflections`, `diffuser`, `fdnTank`, `modDelay`,
 * `feedbackSend`, `feedbackReturn`, `device.feedbackLoop`).
 *
 * Every engine returns a normal `Device` — inspectable, nestable, automatable,
 * and exportable directly to CLAP, VST3, standalone, or browser AudioWorklet
 * with zero audio-thread JS.
 */

import { createEffect } from './device.js';
import {
  diffuser,
  earlyReflections,
  fdnTank,
  feedbackReturn,
  feedbackSend,
  linearBlend,
  modDelay,
  pitchShifter,
  svf,
  waveShaper,
} from './device-primitives.js';

export const REVERB_PRESETS = Object.freeze({
  hall: Object.freeze({
    label: 'Concert Hall',
    room: 'Hall',
    topology: 'Hadamard',
    decaySec: 3.0,
    size: 1.15,
    preDelayMs: 22,
    highDampHz: 5200,
    highMult: 0.42,
    lowCrossHz: 200,
    bassMult: 1.2,
    modRateHz: 0.45,
    modDepth: 0.35,
    diffusion: 0.85,
    stages: 4,
    erDampHz: 6000,
    erWidth: 1.0,
    erTankBalance: 0.72,
    insertMix: 0.0,
    mix: 0.35,
  }),
  plate: Object.freeze({
    label: 'EMT Plate',
    room: 'Plate',
    topology: 'Plate',
    decaySec: 1.9,
    size: 0.85,
    preDelayMs: 6,
    highDampHz: 7800,
    highMult: 0.6,
    lowCrossHz: 180,
    bassMult: 0.9,
    modRateHz: 0.7,
    modDepth: 0.4,
    diffusion: 0.92,
    stages: 4,
    erDampHz: 9000,
    erWidth: 0.95,
    erTankBalance: 0.82,
    insertMix: 0.0,
    mix: 0.32,
  }),
  room: Object.freeze({
    label: 'Live Room',
    room: 'Room',
    topology: 'Householder',
    decaySec: 0.85,
    size: 0.65,
    preDelayMs: 8,
    highDampHz: 4800,
    highMult: 0.48,
    lowCrossHz: 220,
    bassMult: 1.05,
    modRateHz: 0.35,
    modDepth: 0.2,
    diffusion: 0.65,
    stages: 3,
    erDampHz: 5500,
    erWidth: 0.85,
    erTankBalance: 0.55,
    insertMix: 0.0,
    mix: 0.28,
  }),
  chamber: Object.freeze({
    label: 'Echo Chamber',
    room: 'Chamber',
    topology: 'Householder',
    decaySec: 1.6,
    size: 0.9,
    preDelayMs: 14,
    highDampHz: 5600,
    highMult: 0.45,
    lowCrossHz: 200,
    bassMult: 1.15,
    modRateHz: 0.5,
    modDepth: 0.3,
    diffusion: 0.8,
    stages: 4,
    erDampHz: 6200,
    erWidth: 0.9,
    erTankBalance: 0.65,
    insertMix: 0.0,
    mix: 0.34,
  }),
  cathedral: Object.freeze({
    label: 'Cathedral',
    room: 'Cathedral',
    topology: 'Hadamard',
    decaySec: 7.5,
    size: 1.85,
    preDelayMs: 38,
    highDampHz: 3600,
    highMult: 0.32,
    lowCrossHz: 240,
    bassMult: 1.45,
    modRateHz: 0.3,
    modDepth: 0.45,
    diffusion: 0.95,
    stages: 6,
    erDampHz: 4200,
    erWidth: 1.0,
    erTankBalance: 0.78,
    insertMix: 0.0,
    mix: 0.42,
  }),
  cloud: Object.freeze({
    label: 'Massive Cloud',
    room: 'Hall',
    topology: 'Hadamard',
    decaySec: 12.0,
    size: 2.2,
    preDelayMs: 45,
    highDampHz: 6200,
    highMult: 0.55,
    lowCrossHz: 180,
    bassMult: 1.1,
    modRateHz: 0.55,
    modDepth: 0.65,
    diffusion: 1.0,
    stages: 8,
    erDampHz: 7000,
    erWidth: 1.0,
    erTankBalance: 0.9,
    insertMix: 0.0,
    mix: 0.48,
  }),
  shimmer: Object.freeze({
    label: 'Octave Shimmer',
    room: 'Hall',
    topology: 'Hadamard',
    decaySec: 6.5,
    size: 1.4,
    preDelayMs: 24,
    highDampHz: 8500,
    highMult: 0.65,
    lowCrossHz: 180,
    bassMult: 1.0,
    modRateHz: 0.5,
    modDepth: 0.48,
    diffusion: 0.95,
    stages: 6,
    erDampHz: 7500,
    erWidth: 1.0,
    erTankBalance: 0.88,
    insertMix: 0.38,
    mix: 0.45,
  }),
});

export const DELAY_PRESETS = Object.freeze({
  tape: Object.freeze({
    label: 'Tape Echo',
    mode: 'Tape',
    timeLeftMs: 320,
    timeRightMs: 480,
    feedback: 0.52,
    pingPong: 0.15,
    modRateHz: 0.55,
    modDepthMs: 1.6,
    lowCutHz: 110,
    highCutHz: 4200,
    saturation: 0.42,
    sync: 'Free',
    divLeft: '1/8',
    divRight: '1/8D',
    mix: 0.38,
  }),
  bbd: Object.freeze({
    label: 'BBD Analog',
    mode: 'Tape',
    timeLeftMs: 240,
    timeRightMs: 255,
    feedback: 0.48,
    pingPong: 0.1,
    modRateHz: 1.1,
    modDepthMs: 2.2,
    lowCutHz: 140,
    highCutHz: 2800,
    saturation: 0.55,
    sync: 'Free',
    divLeft: '1/8',
    divRight: '1/8',
    mix: 0.36,
  }),
  digital: Object.freeze({
    label: 'Digital Stereo',
    mode: 'Crossfade',
    timeLeftMs: 250,
    timeRightMs: 375,
    feedback: 0.42,
    pingPong: 0.0,
    modRateHz: 0.3,
    modDepthMs: 0.15,
    lowCutHz: 40,
    highCutHz: 18000,
    saturation: 0.0,
    sync: 'Free',
    divLeft: '1/8',
    divRight: '1/8D',
    mix: 0.34,
  }),
  pingpong: Object.freeze({
    label: 'Ping-Pong Sync',
    mode: 'Crossfade',
    timeLeftMs: 250,
    timeRightMs: 375,
    feedback: 0.5,
    pingPong: 0.95,
    modRateHz: 0.4,
    modDepthMs: 0.35,
    lowCutHz: 120,
    highCutHz: 7500,
    saturation: 0.12,
    sync: 'Tempo',
    divLeft: '1/8',
    divRight: '1/8D',
    mix: 0.38,
  }),
  dub: Object.freeze({
    label: 'Dub Tape Loop',
    delayMs: 360,
    feedback: 0.65,
    drive: 0.35,
    filterHz: 1800,
    resonance: 0.35,
    mix: 0.45,
  }),
  diffused: Object.freeze({
    label: 'Diffused Cloud',
    mode: 'Tape',
    timeLeftMs: 420,
    timeRightMs: 560,
    feedback: 0.62,
    pingPong: 0.5,
    modRateHz: 0.5,
    modDepthMs: 1.2,
    lowCutHz: 100,
    highCutHz: 6000,
    saturation: 0.2,
    sync: 'Free',
    divLeft: '1/4',
    divRight: '1/4D',
    diffuse: true,
    mix: 0.45,
  }),
});

/**
 * Create a complete, composable stereo Reverb Engine `Device` built from
 * `earlyReflections` -> `diffuser` -> `fdnTank` (+ optional custom `insert`
 * wired into the tank's open feedback loop via `feedbackSend`/`feedbackReturn`).
 */
export function createReverbEngine(options = {}) {
  const presetKey = options.preset ?? 'hall';
  const preset = REVERB_PRESETS[presetKey];
  if (!preset) {
    throw new RangeError(
      `Unknown reverb preset "${presetKey}". Available presets: ${Object.keys(REVERB_PRESETS).join(', ')}`,
    );
  }
  const id = options.id ?? `manifold-reverb-${presetKey}`;
  const name = options.name ?? `Manifold ${preset.label}`;
  const includePresets = options.includePresets ?? true;
  const insertBuilder =
    options.insert ??
    (presetKey === 'shimmer'
      ? (tankSend, fx) => {
          const shifter = fx.add('shimmer_shift', pitchShifter, {
            pitchSemitones: options.shimmerSemitones ?? 12,
            mix: 1.0,
          });
          fx.connect(tankSend, shifter);
          return shifter;
        }
      : null);

  const fx = createEffect({ id, name });
  const er = fx.add('er', earlyReflections, {
    room: options.erTaps ? 'Custom' : (options.room ?? preset.room),
    size: options.size ?? preset.size,
    preDelayMs: options.preDelayMs ?? preset.preDelayMs,
    dampHz: options.erDampHz ?? preset.erDampHz,
    lowCutHz: options.lowCutHz ?? 90,
    width: options.erWidth ?? preset.erWidth,
    shape: options.erShape ?? preset.erShape ?? 0.0,
    mix: 1.0,
  });
  if (options.erTaps) er.tapTable(options.erTaps);
  const diff = fx.add('diffuser', diffuser, {
    size: Math.min(2.5, (options.size ?? preset.size) * 0.85),
    diffusion: options.diffusion ?? preset.diffusion,
    stages: options.stages ?? preset.stages,
    modRateHz: options.modRateHz ?? preset.modRateHz,
    modDepth: options.modDepth ?? preset.modDepth,
    warp: options.warp ?? preset.warp ?? 0.0,
    drift: options.drift ?? preset.drift ?? 0.15,
    width: 1.0,
    mix: 1.0,
  });
  const tank = fx.add('tank', fdnTank, {
    topology: options.topology ?? preset.topology,
    decaySec: options.decaySec ?? preset.decaySec,
    size: options.size ?? preset.size,
    highDampHz: options.highDampHz ?? preset.highDampHz,
    highMult: options.highMult ?? preset.highMult,
    lowCrossHz: options.lowCrossHz ?? preset.lowCrossHz,
    bassMult: options.bassMult ?? preset.bassMult,
    modRateHz: options.modRateHz ?? preset.modRateHz,
    modDepth: options.modDepth ?? preset.modDepth,
    preDelayMs: options.preDelayMs ?? preset.preDelayMs,
    insertMix: options.insertMix ?? (insertBuilder ? Math.max(0.35, preset.insertMix) : 0.0),
    freeze: 0,
    mix: 1.0,
    warp: options.warp ?? preset.warp ?? 0.0,
    tankDiffuse: options.tankDiffuse ?? preset.tankDiffuse ?? 0.0,
    drift: options.drift ?? preset.drift ?? 0.2,
    width: options.width ?? preset.width ?? 1.0,
    ducking: options.ducking ?? preset.ducking ?? 0.0,
  });

  const erTank = fx.add('er_tank', linearBlend, {
    mix: options.erTankBalance ?? preset.erTankBalance,
  });
  const wetDry = fx.add('wet_dry', linearBlend, {
    mix: options.mix ?? preset.mix,
  });

  // Signal flow:
  //   audio -> er (100% wet) -----------------------> erTank.a
  //   audio -> diffuser -> tank.audio -> tank.out --> erTank.b
  //   audio -> wetDry.a, erTank -> wetDry.b -> audio
  fx.connect(fx.inputs.audio, er);
  fx.chain(fx.inputs.audio, diff, tank.inputs.audio);
  fx.connect(er.outputs.out, erTank.inputs.a);
  fx.connect(tank.outputs.out, erTank.inputs.b);
  fx.connect(fx.inputs.audio, wetDry.inputs.a);
  fx.connect(erTank.outputs.out, wetDry.inputs.b);
  fx.connect(wetDry.outputs.out, fx.outputs.audio);

  // Optional open feedback insert inside the FDN tank!
  if (insertBuilder) {
    const insertOut = insertBuilder(tank.outputs.send, fx);
    if (!insertOut) {
      throw new TypeError('createReverbEngine insert(tankSend, fx) must return an audio stage');
    }
    const sendBus = fx.add('tank_insert_send', feedbackSend, {
      config: { busId: 0, maxDelayMs: 250 },
      gain: 1.0,
      drive: options.insertDrive ?? 0.0,
      freeze: 0,
    });
    const retBus = fx.add('tank_insert_ret', feedbackReturn, {
      config: { busId: 0, maxDelayMs: 250 },
      delayMs: options.insertDelayMs ?? 2.0,
      gain: 1.0,
    });
    fx.connect(insertOut, sendBus);
    fx.connect(retBus.outputs.out, tank.inputs.insert);
  }

  fx.expose('Space', {
    topology: [tank.parameters.topology, { label: 'Topology' }],
    decaySec: [tank.parameters.decaySec, { label: 'Decay', unit: 's', scale: 'log' }],
    size: [tank.parameters.size, { label: 'Size' }],
    warp: [tank.parameters.warp, { label: 'Warp' }],
    preDelayMs: [tank.parameters.preDelayMs, { label: 'Pre-Delay', unit: 'ms' }],
    erTankBalance: [erTank.parameters.mix, { label: 'ER / Tank' }],
    width: [tank.parameters.width, { label: 'Width' }],
    ducking: [tank.parameters.ducking, { label: 'Ducking' }],
    mix: [wetDry.parameters.mix, { label: 'Mix' }],
    freeze: [tank.parameters.freeze, { label: 'Freeze' }],
  });
  fx.expose('Tone & Diffusion', {
    highDampHz: [tank.parameters.highDampHz, { label: 'High Damp', unit: 'Hz', scale: 'log' }],
    highMult: [tank.parameters.highMult, { label: 'High Mult' }],
    lowCrossHz: [tank.parameters.lowCrossHz, { label: 'Low Cross', unit: 'Hz', scale: 'log' }],
    bassMult: [tank.parameters.bassMult, { label: 'Bass Mult' }],
    diffusion: [diff.parameters.diffusion, { label: 'Pre-Diffuse' }],
    tankDiffuse: [tank.parameters.tankDiffuse, { label: 'Tank Diffuse' }],
    stages: [diff.parameters.stages, { label: 'Diff Stages' }],
    modRateHz: [tank.parameters.modRateHz, { label: 'Mod Rate', unit: 'Hz' }],
    modDepth: [tank.parameters.modDepth, { label: 'Mod Depth' }],
    drift: [tank.parameters.drift, { label: 'Mod Drift' }],
    erRoom: [er.parameters.room, { label: 'ER Room' }],
    erShape: [er.parameters.shape, { label: 'ER Shape' }],
    erDampHz: [er.parameters.dampHz, { label: 'ER Damp', unit: 'Hz', scale: 'log' }],
    erWidth: [er.parameters.width, { label: 'ER Width' }],
    ...(insertBuilder ? { insertMix: [tank.parameters.insertMix, { label: 'Insert Mix' }] } : {}),
  });

  if (includePresets) {
    for (const [key, p] of Object.entries(REVERB_PRESETS)) {
      if (key === 'shimmer' && !insertBuilder) continue;
      fx.preset(p.label, {
        topology: p.topology,
        decaySec: p.decaySec,
        size: p.size,
        preDelayMs: p.preDelayMs,
        erTankBalance: p.erTankBalance,
        mix: p.mix,
        highDampHz: p.highDampHz,
        highMult: p.highMult,
        lowCrossHz: p.lowCrossHz,
        bassMult: p.bassMult,
        diffusion: p.diffusion,
        stages: p.stages,
        modRateHz: p.modRateHz,
        modDepth: p.modDepth,
        erRoom: p.room,
        erDampHz: p.erDampHz,
        erWidth: p.erWidth,
        ...(insertBuilder ? { insertMix: p.insertMix } : {}),
      });
    }
  }
  return fx;
}

/**
 * Create a complete, composable stereo Delay Engine `Device` built from
 * `modDelay` (+ optional `diffuser`) or — when `preset: 'dub'` or an `insert`
 * callback is provided — an open `device.feedbackLoop(...)` running arbitrary
 * Manifold FX inside the feedback path.
 */
export function createDelayEngine(options = {}) {
  const presetKey = options.preset ?? 'tape';
  const preset = DELAY_PRESETS[presetKey];
  if (!preset) {
    throw new RangeError(
      `Unknown delay preset "${presetKey}". Available presets: ${Object.keys(DELAY_PRESETS).join(', ')}`,
    );
  }
  const id = options.id ?? `manifold-delay-${presetKey}`;
  const name = options.name ?? `Manifold ${preset.label}`;
  const useLoop = presetKey === 'dub';

  if (useLoop) {
    const fx = createEffect({ id, name });
    let toneFilter = null;
    const insertBuilder =
      options.insert ??
      ((loopIn, dev) => {
        const sat = dev.add('dub_sat', waveShaper, {
          curve: 'Tanh',
          driveDb: 6.0,
          mix: 0.75,
        });
        toneFilter = dev.add('dub_filter', svf, {
          mode: 'lowpass',
          cutoff: options.filterHz ?? preset.filterHz ?? 1800,
          resonance: options.resonance ?? preset.resonance ?? 0.35,
        });
        const smear = dev.add('dub_diff', diffuser, {
          size: 0.35,
          diffusion: 0.55,
          stages: 2,
          mix: 0.25,
        });
        dev.chain(loopIn, sat, toneFilter, smear);
        return smear;
      });

    const loop = fx.feedbackLoop(
      'delay_loop',
      fx.inputs.audio,
      {
        delayMs: options.delayMs ?? preset.delayMs ?? 320,
        delayRightMs: options.delayRightMs ?? 0,
        cross: options.cross ?? 0.25,
        maxDelayMs: options.maxDelayMs ?? 4000,
        feedback: options.feedback ?? preset.feedback ?? 0.6,
        drive: options.drive ?? preset.drive ?? 0.25,
        mix: options.mix ?? preset.mix ?? 0.42,
      },
      insertBuilder,
    );
    fx.connect(loop.output, fx.outputs.audio);

    fx.expose('Delay Loop', {
      delayMs: [loop.parameters.delayMs, { label: 'Delay L', unit: 'ms' }],
      delayRightMs: [loop.parameters.delayRightMs, { label: 'Delay R', unit: 'ms' }],
      cross: [loop.parameters.cross, { label: 'Ping-Pong' }],
      feedback: [loop.parameters.feedback, { label: 'Feedback', max: 1.1 }],
      drive: [loop.parameters.drive, { label: 'Tape Drive' }],
      freeze: [loop.parameters.freeze, { label: 'Freeze' }],
      mix: [loop.parameters.mix, { label: 'Mix' }],
      ...(toneFilter
        ? {
            filterHz: [toneFilter.parameters.cutoff, { label: 'Tone', unit: 'Hz', scale: 'log' }],
            resonance: [toneFilter.parameters.resonance, { label: 'Resonance' }],
          }
        : {}),
    });
    return fx;
  }

  const withDiffuse = Boolean(options.diffuse ?? preset.diffuse);
  const includePresets = options.includePresets ?? true;
  const delayInsert = options.insert ?? null;

  const fx = createEffect({ id, name });
  const delay = fx.add('delay', modDelay, {
    config: { maxDelayMs: options.maxDelayMs ?? 5000 },
    mode: options.mode ?? preset.mode,
    timeLeftMs: options.timeLeftMs ?? preset.timeLeftMs,
    timeRightMs: options.timeRightMs ?? preset.timeRightMs,
    feedback: options.feedback ?? preset.feedback,
    pingPong: options.pingPong ?? preset.pingPong,
    modRateHz: options.modRateHz ?? preset.modRateHz,
    modDepthMs: options.modDepthMs ?? preset.modDepthMs,
    lowCutHz: options.lowCutHz ?? preset.lowCutHz,
    highCutHz: options.highCutHz ?? preset.highCutHz,
    saturation: options.saturation ?? preset.saturation,
    sync: options.sync ?? preset.sync,
    divLeft: options.divLeft ?? preset.divLeft,
    divRight: options.divRight ?? preset.divRight,
    freeze: 0,
    mix: withDiffuse ? 1.0 : (options.mix ?? preset.mix),
    insertMix: delayInsert ? (options.insertMix ?? 0.65) : 0.0,
    drift: options.drift ?? preset.drift ?? 0.2,
  });

  if (delayInsert) {
    const insertOut = delayInsert(delay.outputs.send, fx);
    if (!insertOut) {
      throw new TypeError('createDelayEngine insert(delaySend, fx) must return an audio stage');
    }
    const sendBus = fx.add('delay_insert_send', feedbackSend, {
      config: { busId: 0, maxDelayMs: 250 },
      gain: 1.0,
      drive: options.insertDrive ?? 0.0,
      freeze: 0,
    });
    const retBus = fx.add('delay_insert_ret', feedbackReturn, {
      config: { busId: 0, maxDelayMs: 250 },
      delayMs: options.insertDelayMs ?? 2.0,
      gain: 1.0,
    });
    fx.connect(insertOut, sendBus);
    fx.connect(retBus.outputs.out, delay.inputs.insert);
  }

  let wetDry = null;
  let diffNode = null;
  if (withDiffuse) {
    diffNode = fx.add('diffuser', diffuser, {
      size: 0.9,
      diffusion: 0.85,
      stages: 4,
      modRateHz: 0.45,
      modDepth: 0.35,
      mix: 0.65,
    });
    wetDry = fx.add('wet_dry', linearBlend, { mix: options.mix ?? preset.mix });
    fx.connect(fx.inputs.audio, delay.inputs.audio);
    fx.chain(delay.outputs.out, diffNode, wetDry.inputs.b);
    fx.connect(fx.inputs.audio, wetDry.inputs.a);
    fx.connect(wetDry.outputs.out, fx.outputs.audio);
  } else {
    fx.connect(fx.inputs.audio, delay.inputs.audio);
    fx.connect(delay.outputs.out, fx.outputs.audio);
  }

  fx.expose('Delay', {
    mode: [delay.parameters.mode, { label: 'Mode' }],
    timeLeftMs: [delay.parameters.timeLeftMs, { label: 'Time L', unit: 'ms' }],
    timeRightMs: [delay.parameters.timeRightMs, { label: 'Time R', unit: 'ms' }],
    feedback: [delay.parameters.feedback, { label: 'Feedback' }],
    pingPong: [delay.parameters.pingPong, { label: 'Ping-Pong' }],
    sync: [delay.parameters.sync, { label: 'Sync' }],
    divLeft: [delay.parameters.divLeft, { label: 'Div L' }],
    divRight: [delay.parameters.divRight, { label: 'Div R' }],
    freeze: [delay.parameters.freeze, { label: 'Freeze' }],
    mix: [wetDry ? wetDry.parameters.mix : delay.parameters.mix, { label: 'Mix' }],
  });
  fx.expose('Character', {
    modRateHz: [delay.parameters.modRateHz, { label: 'Mod Rate', unit: 'Hz' }],
    modDepthMs: [delay.parameters.modDepthMs, { label: 'Mod Depth', unit: 'ms' }],
    drift: [delay.parameters.drift, { label: 'Tape Drift' }],
    lowCutHz: [delay.parameters.lowCutHz, { label: 'Low Cut', unit: 'Hz', scale: 'log' }],
    highCutHz: [delay.parameters.highCutHz, { label: 'High Cut', unit: 'Hz', scale: 'log' }],
    saturation: [delay.parameters.saturation, { label: 'Saturation' }],
    ...(delayInsert ? { insertMix: [delay.parameters.insertMix, { label: 'Insert Mix' }] } : {}),
    ...(diffNode
      ? {
          diffusion: [diffNode.parameters.diffusion, { label: 'Diffusion' }],
          diffuseMix: [diffNode.parameters.mix, { label: 'Smear' }],
        }
      : {}),
  });

  if (includePresets) {
    for (const [key, p] of Object.entries(DELAY_PRESETS)) {
      if (key === 'dub') continue;
      fx.preset(p.label, {
        mode: p.mode,
        timeLeftMs: p.timeLeftMs,
        timeRightMs: p.timeRightMs,
        feedback: p.feedback,
        pingPong: p.pingPong,
        sync: p.sync,
        divLeft: p.divLeft,
        divRight: p.divRight,
        mix: p.mix,
        modRateHz: p.modRateHz,
        modDepthMs: p.modDepthMs,
        lowCutHz: p.lowCutHz,
        highCutHz: p.highCutHz,
        saturation: p.saturation,
      });
    }
  }
  return fx;
}

export {
  WAVETABLE_SYNTH_PRESETS,
  FM_SYNTH_PRESETS,
  MODAL_SYNTH_PRESETS,
  createWavetableSynth,
  createFmSynth,
  createModalSynth,
} from './synth-engines.js';

export {
  DYNAMICS_PRESETS,
  MULTIBAND_DYNAMICS_PRESETS,
  CHANNEL_STRIP_PRESETS,
  FREQUENCY_SHIFTER_PRESETS,
  TRANSIENT_SHAPER_PRESETS,
  DYNAMIC_EQ_PRESETS,
  createDynamicsEngine,
  createMultibandDynamicsEngine,
  createChannelStripEngine,
  createFrequencyShifterEngine,
  createTransientShaperEngine,
  createDynamicEqEngine,
} from './fx-engines.js';

export {
  PHASER_PRESETS,
  CHORUS_PRESETS,
  FLANGER_PRESETS,
  TIME_SCRUB_PRESETS,
  createPhaserEngine,
  createChorusEngine,
  createRotaryCabinetEngine,
  createFlangerEngine,
  createTimeScrubEngine,
} from './modulation-engines.js';

export {
  VOCODER_PRESETS,
  FILTER_BANK_PRESETS,
  HARMONIC_SHIFTER_PRESETS,
  createVocoderEngine,
  createFilterBankEngine,
  createVoicedShiftEngine,
  createHarmonicShifterEngine,
} from './spectral-engines.js';

export { createTonewheelEngine, prepareTonewheelMap } from './tonewheel-engine.js';
