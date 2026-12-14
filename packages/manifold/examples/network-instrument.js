import { createDevice, audio, oscillator, lfo, modulatedGain, gain } from '@shamanicarts/manifold';

// A pulsing tone you can play from TCP, UDP, OSC or a Link session.
const device = createDevice({ id: 'network-services', name: 'Networking and Link' });
device.output('audio', audio.stereo);

const tone = device.add('tone', oscillator);
const pulse = device.add('pulse', lfo);
const movement = device.add('movement', modulatedGain);
const volume = device.add('volume', gain);
const playback = device.add('playback', gain);

// Keep the voice quiet. The unipolar LFO moves its gain from half to full level.
tone.configure({ level: 0.16 });
movement.configure({ base: 0.5, depth: 0.5 });

const pitch = device.control('tone', tone.parameters.frequency, {
  label: 'Tone',
  min: 40,
  max: 2000,
  default: 220,
  unit: 'Hz',
});
const pulseRate = device.control('pulse', pulse.parameters.rate, {
  label: 'Pulse rate',
  min: 0.1,
  max: 20,
  default: 2,
  unit: 'Hz',
});
device.control('volume', volume.parameters.level, {
  label: 'Volume',
  min: 0,
  max: 1,
  default: 0.7,
});
const gate = device.control('play', playback.parameters.level, {
  label: 'Playback gate',
  min: 0,
  max: 1,
  default: 1,
});

device.connect(tone.outputs.out, movement.inputs.audio);
device.connect(pulse.outputs.uni, movement.inputs.cv);
device.connect(movement.outputs.out, volume.inputs.audio);
device.connect(volume.outputs.out, playback.inputs.audio);
device.connect(playback.outputs.out, device.outputs.audio);

// Port zero lets the host choose a free port. Nothing opens until networking
// is connected in the host.
// TCP: one JSON object per line. UDP: one JSON object per packet. Both take
// { "path": "/tone", "value": 440 }. OSC uses the same path and one number.
device.network(
  {
    tcp: '127.0.0.1:0',
    udp: '127.0.0.1:0',
    osc: '127.0.0.1:0',
    oscQuery: '127.0.0.1:0',
    link: { enabled: false, tempo: 120, quantum: 4, startStopSync: false },
  },
  (event, live) => {
    if (event.type === 'link') return followLink(event.state, live);
    const message =
      event.type === 'osc' ? { path: event.path, value: event.args[0] } : event.message;
    const control = live.control(message?.path);
    if (!control || !Number.isFinite(message.value))
      throw new Error('Expected a control path and a finite number');
    return { set: [[control, message.value]], reply: { accepted: true, path: message.path } };
  },
);

// Link: one pulse per beat, and the transport starts and stops the sound.
function followLink(transport, live) {
  const set = [];
  if (transport.tempoSync) {
    const rate = transport.tempo / 60;
    if (Math.abs(live.value(pulseRate) - rate) > 0.0001) set.push([pulseRate, rate]);
  }
  const playing = transport.startStopSync ? Number(transport.playing) : 1;
  if (live.value(gate) !== playing) set.push([gate, playing]);
  return set.length ? { set } : null;
}

export default device;
