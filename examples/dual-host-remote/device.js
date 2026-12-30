import { createInstrument, lowPassFilter, stereoDelay, voiceSynth } from '@shamanicarts/manifold';

export function buildDevice() {
  const synth = createInstrument({ id: 'dual-host-remote', name: 'Dual-Host Remote Synth' });
  const voice = synth.add('voice', voiceSynth, {
    waveform: 'saw',
    attack: 0.01,
    decay: 0.22,
    sustain: 0.45,
    release: 0.35,
    level: 0.28,
  });
  const filter = synth.add('filter', lowPassFilter, { cutoff: 1800, resonance: 0.4 });
  const delay = synth.add('delay', stereoDelay, {
    leftTimeMs: 220,
    rightTimeMs: 330,
    feedback: 0.4,
    mix: 0.28,
    pingPong: true,
  });

  synth.chain(synth.inputs.midi, voice, filter, delay, synth.outputs.audio);
  synth.control('cutoff', filter.parameters.cutoff, {
    label: 'Cutoff',
    min: 100,
    max: 12000,
    default: 1800,
    unit: 'Hz',
  });
  synth.control('resonance', filter.parameters.resonance, {
    label: 'Resonance',
    min: 0.1,
    max: 0.95,
    default: 0.4,
  });
  synth.control('delayMix', delay.parameters.mix, {
    label: 'Delay Mix',
    min: 0,
    max: 1,
    default: 0.28,
  });

  return synth;
}

export default buildDevice();
