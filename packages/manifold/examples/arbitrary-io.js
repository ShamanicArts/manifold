import { createDevice, audio, gain } from '@shamanicarts/manifold';

// A Device with buses of any width. Three channels and an optional mono input
// come in; four independent channels and a mono send go out. Every channel is
// routed by name: select picks channels of a bus or processor, join puts
// channels of several sources together.
const device = createDevice({ id: 'arbitrary-io', name: 'Arbitrary I/O' });
const main = device.input('main', audio.channels(3), { name: 'Three-channel input' });
const aux = device.input('aux', audio.mono, { name: 'Optional mono input', optional: true });
const stems = device.output('stems', audio.channels(4), { name: 'Independent channels' });
const send = device.output('mono', audio.mono, { name: 'Mono send' });

const level = device.add('level', gain);

device.control('level', level.parameters.level, {
  label: 'Send level',
  min: 0,
  max: 1,
  default: 0.5,
});

// The first two input channels pass through and feed the send.
device.connect(main.select(0, 1), stems.select(0, 1));
device.connect(main.select(0, 1), level.inputs.audio);
// The third input channel and the optional input pass through as their own pair.
device.connect(audio.join(main.select(2), aux), stems.select(2, 3));
// The send plays the left channel of the level.
device.connect(level.outputs.out.select(0), send);

export default device;
