import { createInstrument, oscillator, lowPassFilter } from '@shamanicarts/manifold';

const instrument = createInstrument({ id: 'filtered-tone', name: 'Filtered Tone' });
const voice = instrument.add('voice', oscillator, { frequency: 220, level: 0.12 });
const filter = instrument.add('filter', lowPassFilter);

instrument.control('cutoff', filter.parameters.cutoff, {
  label: 'Brightness',
  min: 80,
  max: 8000,
  default: 1200,
  unit: 'Hz',
});

instrument.chain(voice, filter, instrument.outputs.audio);

export default instrument;
