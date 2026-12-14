import { createEffect, gain } from '@shamanicarts/manifold';

const effect = createEffect({ id: 'gentle-gain', name: 'Gentle Gain' });
const level = effect.add('level', gain);

const volume = effect.control('volume', level.parameters.level, {
  label: 'Volume',
  min: 0,
  max: 1,
  default: 0.65,
});

effect.chain(effect.inputs.audio, level, effect.outputs.audio);

export default effect;
