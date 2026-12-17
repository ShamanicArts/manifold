import { BrowserDeviceHost } from './device-browser.js';
import { isDevice } from './device.js';

export * from './graph-host.js';
export * from './sab-ring.js';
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
    // Guard against silent hangs when called outside a trusted user gesture (e.g. synthetic .click()).
    if (audio.state !== 'running') {
      let timer;
      await Promise.race([
        audio.resume(),
        new Promise((_, reject) => {
          timer = setTimeout(() => {
            reject(
              new Error(
                'AudioContext.resume() did not complete; call startInstrument/startEffect inside a trusted user gesture (click or pointerdown)',
              ),
            );
          }, 2_500);
        }),
      ]).finally(() => clearTimeout(timer));
    }
    await host.prepare(device);
    if (input) host.connectInput('audio', input);
    host.connectOutput('audio', output ?? audio.destination);
    return { context: audio, host, close };
  } catch (error) {
    await close();
    throw error;
  }
}

// The control surface both players share: framework-agnostic reads, writes and
// one subscription. `values` keeps its identity until a control changes, so it
// works directly as a useSyncExternalStore snapshot.
function player(context, host, close, extra = {}) {
  return Object.freeze({
    context,
    get values() {
      return host.values;
    },
    get controls() {
      return host.controls;
    },
    get presets() {
      return host.presets;
    },
    get diagnostics() {
      return host.diagnostics;
    },
    setControl: (control, value) => host.setControl(control, value),
    setControls: (values) => host.setControls(values),
    loadPreset: (name) => host.loadPreset(name),
    getControl: (control) => host.getControl(control),
    onControl: (listener) => host.onControl(listener),
    readMeters: (processorOrKey, count) => host.readMeters(processorOrKey, count),
    ...extra,
    close,
  });
}

export async function startInstrument(instrument, options = {}) {
  if (
    !isDevice(instrument) ||
    instrument.inputs.midi?.signal !== 'midi' ||
    instrument.outputs.audio?.signal !== 'audio'
  )
    throw new TypeError(
      'Expected an instrument with a MIDI input named "midi" and an output named "audio"',
    );
  const { context, host, close } = await start(instrument, options);
  const midi = (event) => host.sendMidi('midi', event);
  return player(context, host, close, {
    noteOn: (note, velocity, channel = 0) => midi({ type: 'noteOn', note, velocity, channel }),
    noteOff: (note, channel = 0) => midi({ type: 'noteOff', note, channel }),
    allNotesOff: (channel = 0) => midi({ type: 'allNotesOff', channel }),
    controlChange: (controller, value, channel = 0) =>
      midi({ type: 'controlChange', controller, value, channel }),
    pitchBend: (value, channel = 0) => midi({ type: 'pitchBend', value, channel }),
    replaceDevice: async (next) => {
      if (
        !isDevice(next) ||
        next.inputs.midi?.signal !== 'midi' ||
        next.outputs.audio?.signal !== 'audio'
      )
        throw new TypeError(
          'Expected an instrument with a MIDI input named "midi" and an output named "audio"',
        );
      await host.replaceDevice(next);
    },
  });
}

export async function startEffect(effect, { input, ...options } = {}) {
  if (
    !isDevice(effect) ||
    effect.inputs.audio?.signal !== 'audio' ||
    effect.outputs.audio?.signal !== 'audio'
  )
    throw new TypeError('Expected an effect with an input and output named "audio"');
  if (!input?.context || typeof input.connect !== 'function')
    throw new TypeError('Pass a Web Audio source to startEffect(effect, { input })');
  const { context, host, close } = await start(effect, options, input);
  return player(context, host, close, {
    replaceDevice: async (next) => {
      if (
        !isDevice(next) ||
        next.inputs.audio?.signal !== 'audio' ||
        next.outputs.audio?.signal !== 'audio'
      )
        throw new TypeError('Expected an effect with an input and output named "audio"');
      await host.replaceDevice(next);
    },
  });
}
