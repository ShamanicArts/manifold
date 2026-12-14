import { createEffect, phaseVocoder } from '@shamanicarts/manifold';

const effect = createEffect({ id: 'spectral-shift', name: 'Spectral Shift' });
const spectral = effect.add('spectral', phaseVocoder, { fftOrder: 11 });

effect.control('pitch', spectral.parameters.pitchSemitones, {
  label: 'Pitch',
  min: -12,
  max: 12,
  default: 7,
  unit: 'semitones',
});
effect.control('mix', spectral.parameters.wetMix, {
  label: 'Mix',
  min: 0,
  max: 1,
  default: 1,
});

effect.chain(effect.inputs.audio, spectral, effect.outputs.audio);

export default effect;
