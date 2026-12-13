import { createEffect, svf } from '@shamanicarts/manifold';

// The standalone filter plug-in: one state-variable filter on the host's audio.
const effect = createEffect({ id: 'standalone-filter', name: 'Filter' });
const filter = effect.add('filter', svf);

const type = effect.control('type', filter.parameters.mode, {
  label: 'Mode',
  min: 0,
  max: 3,
  default: 0,
});
const cutoff = effect.control('cutoff', filter.parameters.cutoff, {
  label: 'Cutoff',
  min: 80,
  max: 16000,
  default: 3200,
  unit: 'Hz',
});
const resonance = effect.control('resonance', filter.parameters.resonance, {
  label: 'Resonance',
  min: 0.1,
  max: 2,
  default: 0.75,
});

effect.connect(effect.inputs.audio, filter.inputs.audio);
effect.connect(filter.outputs.out, effect.outputs.audio);

// The face: the filter's response curve above its three controls.
effect.present((ui) => {
  ui.filterResponse();
  ui.control(type);
  ui.control(cutoff);
  ui.control(resonance);
});

export default effect;
