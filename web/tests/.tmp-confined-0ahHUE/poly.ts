import { createInstrument, extendedOscillator, modulatedSvf, adsr, reverb } from '@shamanicarts/manifold';

interface VoiceTone {
  waveform: string;
  cutoff: number;
}
const tone: VoiceTone = { waveform: 'supersaw', cutoff: 2200 };
const voiceCount: number = 6;

const synth = createInstrument({ id: 'confined-poly', name: 'Confined Poly' });
const voices = synth.poly(voiceCount, (voice) => {
  const osc = voice.add(extendedOscillator, { waveform: tone.waveform as string, unisonVoices: 3, detuneCents: 12, level: 0.75 });
  const filt = voice.add(modulatedSvf, { mode: 'lowpass', cutoff: tone.cutoff, resonance: 0.3 });
  const amp = voice.add(adsr, { attack: 0.01, decay: 0.2, sustain: 0.7, release: 0.3 });
  voice.connect(voice.inputs.pitch, osc.inputs.frequency);
  voice.connect(voice.inputs.gate, amp.inputs.gate);
  voice.level(amp.outputs.level);
  voice.chain(osc, filt, amp, voice.outputs.audio);
  voice.expose('Voice', { cutoff: filt.parameters.cutoff });
});
const space = synth.add(reverb, { mix: 0.2 });
synth.chain(synth.inputs.midi, voices, space, synth.outputs.audio);
synth.expose('Synth', { cutoff: voices.controls.cutoff });
synth.macro('bloom', [[voices.controls.cutoff, 300, 9000]], { label: 'Bloom', default: 0.3 });
synth.preset('Dark', { bloom: 0 });

export default synth;
