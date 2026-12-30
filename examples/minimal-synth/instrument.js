import {
  adsr,
  analogFilter,
  createInstrument,
  lfo,
  stereoDelay,
  wavetableOsc,
} from '@shamanicarts/manifold';

const synth = createInstrument({ id: 'minimal-synth', name: 'Minimal Poly Synth' });
const mod = synth.add('lfo', lfo, { waveform: 'sine', rate: 1.4 });

const voices = synth.poly(6, (v) => {
  const osc = v.add('osc', wavetableOsc, {
    table: 'HyperSaw',
    unison: 3,
    detuneCents: 14,
    spread: 0.65,
    level: 0.45,
  });
  const filt = v.add('filter', analogFilter, {
    topology: 'Ladder24',
    cutoffHz: 1800,
    resonance: 0.35,
    driveDb: 4,
  });
  const env = v.add('env', adsr, { attack: 0.008, decay: 0.25, sustain: 0.55, release: 0.35 });

  v.connect(v.inputs.pitch, osc.inputs.freqHz);
  v.connect(v.inputs.gate, env.inputs.gate);
  v.chain(osc, filt, env, v.outputs.audio);
  v.level(env.outputs.level);

  v.expose('Tone', {
    cutoff: [
      filt.parameters.cutoffHz,
      { label: 'Cutoff', min: 80, max: 14000, default: 1800, unit: 'Hz' },
    ],
    resonance: [filt.parameters.resonance, { label: 'Resonance', min: 0, max: 0.95, default: 0.35 }],
    detune: [osc.parameters.detuneCents, { label: 'Detune', min: 0, max: 40, default: 14, unit: 'ct' }],
  });
  v.expose('Envelope', {
    attack: [env.parameters.attack, { label: 'Attack', min: 0.002, max: 2, default: 0.008, unit: 's' }],
    release: [env.parameters.release, { label: 'Release', min: 0.02, max: 3, default: 0.35, unit: 's' }],
  });
});

const delay = synth.add('delay', stereoDelay, {
  leftTimeMs: 240,
  rightTimeMs: 360,
  feedback: 0.38,
  mix: 0.24,
  pingPong: true,
});

synth.chain(synth.inputs.midi, voices, delay, synth.outputs.audio);
synth.modSource('lfo1', mod.outputs.out, { bipolar: true, label: 'LFO 1' });
synth.modRoute('lfo1', voices.controls.cutoff, { id: 'lfo-cutoff', amount: 0.08 });

synth.control('cutoff', voices.controls.cutoff, { group: 'Tone' });
synth.control('resonance', voices.controls.resonance, { group: 'Tone' });
synth.control('detune', voices.controls.detune, { group: 'Tone' });
synth.control('attack', voices.controls.attack, { group: 'Envelope' });
synth.control('release', voices.controls.release, { group: 'Envelope' });
synth.control('delayMix', delay.parameters.mix, { label: 'Delay Mix', group: 'Space' });

synth.preset('Warm Saw', { cutoff: 1800, resonance: 0.35, detune: 14, attack: 0.008, release: 0.35, delayMix: 0.24 });
synth.preset('Glass Pad', { cutoff: 4200, resonance: 0.18, detune: 24, attack: 0.45, release: 1.4, delayMix: 0.45 });

synth.theme('manifold-slate');
synth.present((ui) => {
  ui.scope({ label: 'Output', palette: 'cyan' });
  ui.knob(synth.controls.cutoff, { group: 'Tone', palette: 'cyan' });
  ui.knob(synth.controls.resonance, { group: 'Tone', palette: 'cyan' });
  ui.knob(synth.controls.detune, { group: 'Tone', palette: 'amber' });
  ui.control(synth.controls.attack, { group: 'Envelope', palette: 'violet' });
  ui.control(synth.controls.release, { group: 'Envelope', palette: 'violet' });
  ui.control(synth.controls.delayMix, { group: 'Space', palette: 'green' });
  ui.keyboard({ octaves: 2 });
});

export default synth;
