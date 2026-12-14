import { createEffect, gain, lowPassFilter } from '@shamanicarts/manifold';

// A reusable sound-shaping Device, with its own input, output and control.
const filterStage = createEffect({ id: 'filter-stage', name: 'Filter Stage' });
const filter = filterStage.add('filter', lowPassFilter);
const level = filterStage.add('level', gain, { level: 0.7 });
filterStage.control('brightness', filter.parameters.cutoff, {
  label: 'Brightness',
  min: 80,
  max: 8000,
  default: 1800,
  unit: 'Hz',
});
filterStage.chain(filterStage.inputs.audio, filter, level, filterStage.outputs.audio);

const effect = createEffect({ id: 'double-filter', name: 'Two Filter Stages' });
const first = effect.add('first', filterStage);
const second = effect.add('second', filterStage, { brightness: 600 });

effect.chain(effect.inputs.audio, first, second, effect.outputs.audio);

export default effect;
