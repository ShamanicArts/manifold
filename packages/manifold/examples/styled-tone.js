import { createDevice, audio, oscillator, svf } from '@shamanicarts/manifold';

// A self-contained tone with a styled face: no audio input, one stereo output.
const device = createDevice({ id: 'styled-tone', name: 'Styled tone' });
device.output('audio', audio.stereo);

const voice = device.add('voice', oscillator);
const filter = device.add('filter', svf);

// The palette: edit these colors, then Apply live. Both renderers use them.
const sound = { accent: '#f59e0b', background: '#302313', text: '#fff7ed' };
const color = { accent: '#38bdf8', background: '#112a36', text: '#e0f2fe' };

device.label('sound-title', 'Make a tone', { group: 'Sound', fontSize: 22, style: sound });
device.control('waveform', voice.parameters.waveform, {
  label: 'Waveform',
  min: 0,
  max: 3,
  default: 1,
  group: 'Sound',
  style: sound,
});
device.control('pitch', voice.parameters.frequency, {
  label: 'Pitch',
  min: 55,
  max: 880,
  default: 220,
  unit: 'Hz',
  group: 'Sound',
  style: sound,
});
device.control('level', voice.parameters.level, {
  label: 'Level',
  min: 0,
  max: 0.3,
  default: 0.12,
  group: 'Sound',
  style: sound,
});

device.label('filter-title', 'Shape its color', { group: 'Filter', fontSize: 22, style: color });
device.control('cutoff', filter.parameters.cutoff, {
  label: 'Cutoff',
  min: 80,
  max: 8000,
  default: 2400,
  unit: 'Hz',
  group: 'Filter',
  style: color,
});
device.control('resonance', filter.parameters.resonance, {
  label: 'Resonance',
  min: 0.1,
  max: 1,
  default: 0.6,
  group: 'Filter',
  style: color,
});

device.connect(voice.outputs.out, filter.inputs.audio);
device.connect(filter.outputs.out, device.outputs.audio);

export default device;
