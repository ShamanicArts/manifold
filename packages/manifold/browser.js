import { BrowserDeviceHost } from './device-browser.js';
import { isDevice } from './device.js';

export * from './graph-host.js';
export { BrowserDeviceHost };

// An AudioNode already identifies its context. Only a standalone instrument
// needs a new one, and only that instrument may close it.
async function start(device, { context, output, ...options }, input) {
  const shared = context ?? input?.context ?? output?.context;
  if ((input && input.context !== shared) || (output && output.context !== shared))
    throw new TypeError('Use the same AudioContext for the input, output and device');

  const audio = shared ?? new AudioContext();
  let host, closing;
  async function dispose() {
    try {
      await host?.close();
    } finally {
      if (!shared && audio.state !== 'closed') await audio.close();
    }
  }
  const close = () => (closing ??= dispose());

  try {
    host = new BrowserDeviceHost(audio, options);
    // Resume during the gesture, before fetching or compiling the device.
    await audio.resume();
    await host.prepare(device);
    if (input) host.connectInput('audio', input);
    host.connectOutput('audio', output ?? audio.destination);
    return { host, close, setControl: host.setControl.bind(host) };
  } catch (error) {
    await close();
    throw error;
  }
}

export async function startInstrument(instrument, options = {}) {
  if (!isDevice(instrument) || instrument.inputs.midi?.signal !== 'midi' || instrument.outputs.audio?.signal !== 'audio')
    throw new TypeError('Expected an instrument with a MIDI input named "midi" and an output named "audio"');
  const { host, setControl, close } = await start(instrument, options);
  return {
    noteOn: (note, velocity) => host.sendMidi('midi', { type: 'noteOn', note, velocity }),
    noteOff: (note) => host.sendMidi('midi', { type: 'noteOff', note }),
    setControl,
    close,
  };
}

export async function startEffect(effect, { input, ...options } = {}) {
  if (!isDevice(effect) || effect.inputs.audio?.signal !== 'audio' || effect.outputs.audio?.signal !== 'audio')
    throw new TypeError('Expected an effect with an input and output named "audio"');
  if (!input?.context || typeof input.connect !== 'function')
    throw new TypeError('Pass a Web Audio source to startEffect(effect, { input })');
  const { setControl, close } = await start(effect, options, input);
  return { setControl, close };
}
