// Original 4-voice polyphonic physical-modeling plucked-string + modal-body instrument.
// Uses Manifold's existing Device DSL, official Synth + FX packs (`manifold/plucked-string`
// and `manifold/modal-bank`), and lowers to a portable `manifold.package` v1 document.

import {
  adsr,
  createInstrument,
  cvMix,
  gain,
  modalBank,
  modulatedGain,
  modulatedSvf,
  pluckedString,
} from '../../packages/manifold/creative.js';

export function createKotoHarp() {
  const synth = createInstrument({ id: 'koto-harp', name: 'Koto Harp' });

  const voices = synth.poly(
    'voices',
    4,
    (voice) => {
      const string = voice.add('string', pluckedString, {
        decay: 1.6,
        brightness: 0.86,
        pickPosition: 0.16,
        stiffness: 0.08,
        bowPressure: 0.0,
        stereoWidth: 0.4,
        level: 0.95,
      });

      const body = voice.add('body', modalBank, {
        geometry: 'String',
        structure: 0.0,
        brightness: 0.72,
        dampingSec: 0.8,
        position: 0.24,
        stereoSpread: 0.65,
        mix: 0.22,
      });

      // Combine per-note slide (CC 74 / NoteExpression::BRIGHTNESS) and pressure
      // (PolyPressure / ChannelPressure / NoteExpression::PRESSURE) into the
      // modulated lowpass cutoff sweep with zero audio-thread JS.
      const exprMix = voice.add('expr_mix', cvMix, {
        input1: 0.65,
        input2: 0.55,
        offset: 0.0,
      });

      const tone = voice.add('tone', modulatedSvf, {
        mode: 'lowpass',
        cutoff: 2600,
        resonance: 0.18,
        cvDepthHz: 5600,
        drive: 0.0,
      });

      const velGain = voice.add('vel_gain', modulatedGain, {
        base: 0.0,
        depth: 1.0,
      });

      const amp = voice.add('amp', adsr, {
        attack: 0.002,
        decay: 0.25,
        sustain: 0.85,
        release: 0.14,
      });

      voice.connect(voice.inputs.pitch, string.inputs.freqHz);
      voice.connect(voice.inputs.gate, string.inputs.gate);
      voice.connect(voice.inputs.pitch, body.inputs.freqHz);
      voice.connect(voice.inputs.slide, exprMix.inputs['in-1']);
      voice.connect(voice.inputs.pressure, exprMix.inputs['in-2']);
      voice.connect(exprMix.outputs.out, tone.inputs.cv);
      voice.connect(voice.inputs.velocity, velGain.inputs.cv);
      voice.connect(voice.inputs.gate, amp.inputs.gate);
      voice.level(amp.outputs.level);

      voice.chain(string, body, tone, velGain, amp, voice.outputs.audio);

      voice.expose('String', {
        decay: [string.parameters.decay, { label: 'Decay', unit: 's' }],
        brightness: [string.parameters.brightness, { label: 'Brightness' }],
        pickPosition: [string.parameters.pickPosition, { label: 'Pick Position' }],
        stiffness: [string.parameters.stiffness, { label: 'Stiffness' }],
      });
      voice.expose('Resonator', {
        bodyGeometry: [body.parameters.geometry, { label: 'Body Geometry' }],
        bodyStructure: [body.parameters.structure, { label: 'Body Structure' }],
        bodyDamping: [body.parameters.dampingSec, { label: 'Body Damping', unit: 's' }],
        bodyMix: [body.parameters.mix, { label: 'Body Mix' }],
      });
      voice.expose('Tone & Envelope', {
        toneCutoff: [
          tone.parameters.cutoff,
          { label: 'Tone Cutoff', min: 200, max: 14000, unit: 'Hz', scale: 'log' },
        ],
        release: [amp.parameters.release, { label: 'Release', min: 0.01, max: 4.0, unit: 's' }],
      });
    },
    { bendRange: 2.0 },
  );

  const master = synth.add('master', gain, { level: 0.85 });
  synth.chain(synth.inputs.midi, voices, master, synth.outputs.audio);

  const stringControls = synth.expose('String', {
    decay: [voices.controls.decay, { label: 'Decay', unit: 's' }],
    brightness: [voices.controls.brightness, { label: 'Brightness' }],
    pickPosition: [voices.controls.pickPosition, { label: 'Pick Position' }],
    stiffness: [voices.controls.stiffness, { label: 'Stiffness' }],
  });
  const bodyControls = synth.expose('Resonator', {
    bodyGeometry: [voices.controls.bodyGeometry, { label: 'Body Geometry' }],
    bodyStructure: [voices.controls.bodyStructure, { label: 'Body Structure' }],
    bodyDamping: [voices.controls.bodyDamping, { label: 'Body Damping', unit: 's' }],
    bodyMix: [voices.controls.bodyMix, { label: 'Body Mix' }],
  });
  const outControls = synth.expose('Output', {
    toneCutoff: [
      voices.controls.toneCutoff,
      { label: 'Tone Cutoff', min: 200, max: 14000, unit: 'Hz', scale: 'log' },
    ],
    release: [voices.controls.release, { label: 'Release', min: 0.01, max: 4.0, unit: 's' }],
    outputLevel: [master.parameters.level, { label: 'Output Level', min: 0.0, max: 1.5 }],
  });

  synth.preset('Silk Koto', {
    decay: 1.6,
    brightness: 0.86,
    pickPosition: 0.16,
    stiffness: 0.08,
    bodyGeometry: 'String',
    bodyStructure: 0.0,
    bodyDamping: 0.8,
    bodyMix: 0.22,
    toneCutoff: 5200,
    release: 0.14,
    outputLevel: 0.85,
  });

  synth.preset('Bronze Temple Bell', {
    decay: 4.5,
    brightness: 0.34,
    pickPosition: 0.44,
    stiffness: 0.62,
    bodyGeometry: 'Bell',
    bodyStructure: 0.42,
    bodyDamping: 3.2,
    bodyMix: 0.82,
    toneCutoff: 1400,
    release: 0.28,
    outputLevel: 0.72,
  });

  synth.present((ui) => {
    for (const c of Object.values(stringControls)) ui.control(c, { group: 'String' });
    for (const c of Object.values(bodyControls)) ui.control(c, { group: 'Resonator' });
    for (const c of Object.values(outControls)) ui.control(c, { group: 'Output' });
    ui.keyboard({ id: 'keyboard', group: 'Play' });
  });

  return synth;
}

export default createKotoHarp();
