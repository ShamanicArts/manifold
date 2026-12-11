import { createDevice, audio, oscillator } from '@shamanicarts/manifold';

// A sine whose face is drawn from its own sound: pitch and level shape the
// drawing, the readout and the colors on every frame.
const device = createDevice({ id: 'reactive-tone', name: 'Reactive tone' });
device.output('audio', audio.stereo);

const voice = device.add('voice', oscillator);
voice.configure({ waveform: 0 });

const pitch = device.control('pitch', voice.parameters.frequency, {
  label: 'Pitch',
  min: 55,
  max: 880,
  default: 220,
  unit: 'Hz',
});
const level = device.control('level', voice.parameters.level, {
  label: 'Level',
  min: 0,
  max: 0.3,
  default: 0.12,
});

device.connect(voice.outputs.out, device.outputs.audio);

// The drawing shows a 10 ms window of the wave; it illustrates, it is not a scope.
const windowSeconds = 0.01;

device.present((ui, live) => {
  const hz = live.value(pitch);
  const loudness = live.value(level);
  const hot = loudness > 0.2;
  const style = {
    accent: hot ? '#fb7185' : '#34d399',
    background: '#102b29',
    text: '#ecfdf5',
  };
  const points = Array.from({ length: 257 }, (_, index) => {
    const x = index / 256;
    const wave = Math.sin(2 * Math.PI * hz * windowSeconds * x);
    return [x, 0.5 - wave * (loudness / level.max) * 0.42];
  });
  ui.curve({ id: 'wave', label: 'Sine · 10 ms', group: 'Drawing', points, height: 160, style });
  ui.label(`${Math.round(hz)} Hz · ${loudness.toFixed(2)}`, {
    id: 'readout',
    group: 'Play',
    fontSize: 22,
    style,
  });
  ui.control(pitch, { group: 'Play', style });
  ui.control(level, { group: 'Play', style });
  // Conditional layout: this appears only while the tone is loud.
  if (hot) ui.label('Hot', { id: 'hot', group: 'Play', style: { text: '#fb7185' } });
});

export default device;
