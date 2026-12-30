import { createInstrument, lowPassFilter, voiceSynth } from '@shamanicarts/manifold';

const synth = createInstrument({ id: 'custom-ui-canvas', name: 'Custom Canvas Synth' });
const voice = synth.add('voice', voiceSynth, {
  waveform: 'saw',
  attack: 0.01,
  decay: 0.25,
  sustain: 0.5,
  release: 0.4,
  level: 0.3,
});
const filter = synth.add('filter', lowPassFilter, {
  mode: 'lowpass',
  cutoff: 1600,
  resonance: 0.45,
});

synth.chain(synth.inputs.midi, voice, filter, synth.outputs.audio);
synth.tap('scope', filter);

synth.control('cutoff', filter.parameters.cutoff, {
  label: 'Cutoff',
  min: 100,
  max: 12000,
  default: 1600,
  unit: 'Hz',
});
synth.control('resonance', filter.parameters.resonance, {
  label: 'Resonance',
  min: 0.1,
  max: 0.95,
  default: 0.45,
});

export default synth;
