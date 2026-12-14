// Inspectable authoring programs. Each published source contains its complete
// graph and UI declaration and is independent of this library after saving.
import { source as networkSource } from './network-services.mjs';
import { WORKSPACE_TYPES } from '../workspace-types.js';
import { PORT_CATALOG } from '@shamanicarts/manifold/catalog';
import { source as orbitSource } from './ui-orbit-source.generated.mjs';
import { source as threeToneSource } from './ui-three-tone-source.generated.mjs';
import { source as styledToneSource } from './ui-styled-tone-source.generated.mjs';
import { source as reactiveToneSource } from './ui-reactive-tone-source.generated.mjs';
import { source as layeredLooperSource } from './layered-looper-source.generated.mjs';
import { source as arbitraryIoSource } from './arbitrary-io-source.generated.mjs';

// JavaScript literals as a person would write them: bare keys, single quotes.
function literal(value, indent = '', room = 72) {
  if (typeof value === 'string') return `'${value.replace(/\\/g, '\\\\').replace(/'/g, "\\'")}'`;
  if (Array.isArray(value)) return `[${value.map((item) => literal(item, indent)).join(', ')}]`;
  if (value && typeof value === 'object') {
    const entries = Object.entries(value).map(
      ([key, item]) =>
        `${/^[A-Za-z_$][\w$]*$/.test(key) ? key : literal(key)}: ${literal(item, indent + '  ')}`,
    );
    const line = `{ ${entries.join(', ')} }`;
    if (!entries.length) return '{}';
    return line.length + indent.length <= room
      ? line
      : `{\n${entries.map((e) => `${indent}  ${e},`).join('\n')}\n${indent}}`;
  }
  return String(value);
}
// Comment text wrapped at a readable width.
function comment(text) {
  const lines = [];
  let line = '//';
  for (const word of text.split(/\s+/)) {
    if (line.length + word.length + 1 > 80 && line !== '//') {
      lines.push(line);
      line = '//';
    }
    line += ' ' + word;
  }
  return [...lines, line];
}

function program(
  id,
  label,
  description,
  nodes,
  connections,
  { reference = null, network = null } = {},
) {
  const camel = (type) => type.replace(/[.-]([a-z])/g, (_, letter) => letter.toUpperCase());
  const access = (base, key) =>
    /^[A-Za-z_$][\w$]*$/.test(key) ? `${base}.${key}` : `${base}[${JSON.stringify(key)}]`;
  const midiInput = nodes.find((spec) => spec.type === 'midi-input');
  const processors = nodes.filter((spec) => spec !== midiInput);
  const audioIn = connections.some(([from]) => from === 1);
  // The factory states what the device is: effects take audio in, instruments
  // take MIDI in, and anything else declares its own boundaries.
  const kind = audioIn && !midiInput ? 'effect' : midiInput && !audioIn ? 'instrument' : 'device';
  const factory = {
    effect: 'createEffect',
    instrument: 'createInstrument',
    device: 'createDevice',
  }[kind];
  const definitions = [...new Set(processors.map((spec) => camel(spec.type)))];
  const variable = (spec) => camel(spec.name === 'node' ? spec.type : spec.name);
  for (const spec of processors)
    if (definitions.includes(variable(spec)) || ['audio', kind].includes(variable(spec)))
      throw new Error(`${id}: processor name ${spec.name} hides an import; give it its own name`);
  const keyOf = (spec) => (spec.name === 'node' ? spec.type : spec.name);
  const names = new Map(processors.map((spec) => [spec.id, variable(spec)]));
  const parameterNames = processors.flatMap((spec) =>
    (WORKSPACE_TYPES[spec.type].parameters ?? []).map((p) => p.name),
  );
  const lines = [];
  const controls = [];
  let tone = false;
  for (const spec of processors) {
    const name = names.get(spec.id);
    const contract = WORKSPACE_TYPES[spec.type];
    const configuration = Object.fromEntries(
      Object.entries(PORT_CATALOG[spec.type].configuration)
        .filter(([, field]) => spec.args?.[field.argument] !== undefined)
        .map(([key, field]) => [key, PORT_CATALOG[spec.type].args[field.argument]]),
    );
    const config = { ...configuration, ...spec.config };
    lines.push(
      `const ${name} = ${kind}.add('${keyOf(spec)}', ${camel(spec.type)}${Object.keys(config).length ? `, ${literal({ config })}` : ''});`,
    );
    const initial = {};
    for (const parameter of contract.parameters ?? []) {
      const value = spec.values?.[parameter.id] ?? parameter.default;
      const expose =
        (!spec.expose || spec.expose.includes(parameter.id)) &&
        !(spec.type === 'phase-vocoder' && parameter.id === 4);
      if (expose) {
        const range = spec.ranges?.[parameter.id] ?? {};
        const unique = parameterNames.filter((n) => n === parameter.name).length === 1;
        const key = unique ? parameter.name : `${keyOf(spec)}-${parameter.name}`;
        const options = {
          label: range.label ?? parameter.label,
          min: range.min ?? parameter.min,
          max: range.max ?? parameter.max,
          default: value,
          ...(processors.length > 1
            ? { group: spec.parameterGroups?.[parameter.id] ?? spec.label ?? contract.label }
            : {}),
        };
        const call = `${kind}.control('${key}', ${access(name + '.parameters', parameter.name)}, `;
        controls.push(`${call}${literal(options, '', 98 - call.length)});`);
      } else if (
        spec.values?.[parameter.id] !== undefined ||
        (spec.type === 'wave-shaper' && parameter.id === 7)
      ) {
        initial[parameter.name] = value;
      }
    }
    if (Object.keys(initial).length) lines.push(`${name}.configure(${literal(initial)});`);
    for (const set of [...(spec.partials ? [spec.partials] : []), ...(spec.targets ?? [])])
      lines.push(`${name}.partials(${literal(set)});`);
    if (spec.sample) {
      const { seconds = 0.6, frequency = 220 } = spec.sample;
      tone = true;
      lines.push(
        `${name}.sample(decayingTone(${seconds}, ${frequency}), { rate: 48000, label: 'generated tone' });`,
      );
    }
  }
  const port = (from, portName, direction) => {
    if (from === 1) return `${kind}.inputs.audio`;
    if (from === 3) return `${kind}.outputs.audio`;
    if (from === midiInput?.id) return `${kind}.inputs.midi`;
    return access(`${names.get(from)}.${direction}`, portName);
  };
  const wiring = connections.map(
    ([from, output, to, input]) =>
      `${kind}.connect(${port(from, output, 'outputs')}, ${port(to, input, 'inputs')});`,
  );
  const imports = [
    factory,
    ...(kind === 'device' ? ['audio', ...(midiInput ? ['midi'] : [])] : []),
    ...definitions,
  ];
  const boundaries =
    kind === 'device'
      ? [
          ...(audioIn ? ["device.input('audio', audio.stereo);"] : []),
          ...(midiInput ? ["device.input('midi', midi.events);"] : []),
          "device.output('audio', audio.stereo);",
        ]
      : [];
  const source = [
    ...comment(`${label}: ${description}`),
    ...(reference ? comment(`Based on ${reference}.`) : []),
    `import { ${imports.join(', ')} } from '@shamanicarts/manifold';`,
    '',
    `const ${kind} = ${factory}(${literal({ id, name: label })});`,
    ...boundaries,
    ...(network ? [`${kind}.network(${literal(network)});`] : []),
    '',
    ...lines,
    ...(controls.length ? ['', ...controls] : []),
    '',
    ...wiring,
    ...(tone
      ? [
          '',
          '// A short decaying tone, generated here so the example needs no sample file.',
          'function decayingTone(seconds, frequency, rate = 48000) {',
          '  const frames = Math.round(rate * seconds), pcm = new Float32Array(frames * 2);',
          '  for (let i = 0; i < frames; i++) {',
          '    const t = i / rate, v = 0.5 * Math.sin(2 * Math.PI * frequency * t) * Math.exp(-4 * t);',
          '    pcm[2 * i] = v;',
          '    pcm[2 * i + 1] = v;',
          '  }',
          '  return pcm;',
          '}',
        ]
      : []),
    '',
    `export default ${kind};`,
    '',
  ].join('\n');
  return Object.freeze({ id, label, description, reference, source });
}
const node = (type, values = {}, extra = {}) => ({
  id: 4,
  type,
  name: 'node',
  values,
  ...extra,
});
const serial = [
  [1, 'out', 4, 'audio'],
  [4, 'out', 3, 'in'],
];
const tone = (type = 'oscillator', extra = {}) =>
  node(type, { 1: 220, 2: 0.16 }, { name: 'tone', ...extra });
const a = (id, type, name, values = {}, extra = {}) => ({
  id,
  type,
  name,
  values,
  ...extra,
});
const pair = [
  a(4, 'oscillator', 'low', { 1: 110, 2: 0.16 }),
  a(5, 'oscillator', 'high', { 0: 1, 1: 330, 2: 0.16 }),
];
export const programs = Object.freeze([
  Object.freeze({
    id: 'ui-orbit',
    label: 'Orbit · Authored plugin face',
    description:
      'An eight-voice spectral drone with its own playable face, live inspector and editable control layout.',
    reference: 'Authored instrument presentation over public Rust primitives',
    source: orbitSource,
  }),
  Object.freeze({
    id: 'layered-looper',
    label: 'Layered looper',
    description:
      'Four loop layers record the input; each records, plays, overdubs, changes speed and reverses on its own.',
    reference: 'Hand-written effect over the public loop capture primitive',
    source: layeredLooperSource,
  }),
  Object.freeze({
    id: 'arbitrary-io',
    label: 'Arbitrary I/O',
    description:
      'Buses of any width: a three-channel and an optional mono input, four independent channels and a mono send, routed channel by channel.',
    reference: 'Hand-written Device over the public bus contract',
    source: arbitraryIoSource,
  }),
  Object.freeze({
    id: 'ui-three-tone',
    label: 'UI · Three.js instrument',
    description:
      'Drag the 3D tone to change pitch and cutoff; edit its scene module alongside the sounding graph.',
    reference: 'Custom web view over public graph bindings',
    source: threeToneSource,
  }),
  Object.freeze({
    id: 'ui-styled-tone',
    label: 'UI · Styled instrument',
    description:
      'Compose colored groups, labels, sliders and choices in JS and egui; edit the palette live.',
    reference: 'Portable presentation example',
    source: styledToneSource,
  }),
  Object.freeze({
    id: 'ui-reactive-tone',
    label: 'UI · Reactive drawing',
    description:
      'Accepted pitch and level drive a custom drawing, live text, color and conditional layout.',
    reference: 'Immediate presentation example',
    source: reactiveToneSource,
  }),
  Object.freeze({
    id: 'network-services',
    label: 'Networking and Link',
    description:
      'TCP/UDP and OSC control a sounding graph; OSCQuery discovers accepted controls; Link tempo sets the Rust LFO rate.',
    reference: 'Public host-service integration example',
    source: networkSource,
  }),
  program(
    'gain',
    'Gain',
    'Scale the incoming audio.',
    [node('gain', { 0: 1 }, { name: 'level' })],
    serial,
  ),
  program(
    'fixed-gain',
    'Fixed gain',
    'Constant ×4 gain; edit config.gain to change it.',
    [node('fixed-gain', {}, { name: 'fixed', args: { a: 4 } })],
    serial,
  ),
  program(
    'width',
    'Stereo widener',
    'Mid/side width with low-frequency mono protection; use stereo noise or a stereo file.',
    [node('stereo-widener', { 0: 1.6, 1: 160, 2: 1 }, { name: 'widener' })],
    serial,
  ),
  program(
    'distortion',
    'Distortion',
    'Drive, wet mix and output level. This is the Distortion primitive, distinct from legacy WaveShaper.',
    [node('distortion', { 0: 4, 1: 1, 2: 0.5 }, { name: 'drive' })],
    serial,
  ),
  program(
    'svf',
    'SVF filter',
    'Four modes, cutoff and resonance.',
    [node('svf', {}, { name: 'filter' })],
    serial,
  ),
  program(
    'oscillator',
    'Oscillator',
    'Five waveforms with frequency and level.',
    [tone()],
    [[4, 'out', 3, 'in']],
  ),
  program(
    'extended-oscillator',
    'Extended oscillator',
    'Eight waveforms, drive, unison and additive rendering.',
    [tone('extended-oscillator')],
    [[4, 'out', 3, 'in']],
  ),
  program(
    'pulse',
    'Pulse oscillator',
    'Frequency, level and pulse width.',
    [tone('pulse-oscillator', { values: { 1: 220, 2: 0.16, 4: 0.25 } })],
    [[4, 'out', 3, 'in']],
  ),
  program(
    'adsr',
    'ADSR envelope',
    'Gate a constant tone through the core audio-rate envelope. Switch Gate on and off to hear attack and release.',
    [tone(), a(5, 'adsr', 'envelope', { 4: 0 }, { expose: [0, 1, 2, 3, 4] })],
    [
      [4, 'out', 5, 'audio'],
      [5, 'out', 3, 'in'],
    ],
  ),
  program(
    'lfo-gain',
    'LFO → CV gain',
    'A typed control cable modulates input level. Rate, waveform, base and depth remain live.',
    [a(4, 'lfo', 'modulator'), a(5, 'modulated-gain', 'gain')],
    [
      [1, 'out', 5, 'audio'],
      [4, 'uni', 5, 'cv'],
      [5, 'out', 3, 'in'],
    ],
  ),
  program(
    'crossfader',
    'Crossfader',
    'Blend a low sine and a higher saw using the core crossfader.',
    [...pair, a(6, 'crossfader', 'blend')],
    [
      [4, 'out', 6, 'a'],
      [5, 'out', 6, 'b'],
      [6, 'out', 3, 'in'],
    ],
  ),
  program(
    'sum',
    'Audio sum',
    'Sum two independent tones; each input has its own editable level.',
    [...pair, a(6, 'sum2', 'sum')],
    [
      [4, 'out', 6, 'a'],
      [5, 'out', 6, 'b'],
      [6, 'out', 3, 'in'],
    ],
  ),
  program(
    'mixer',
    'Stereo mixer',
    'Two active inputs with separate gain and pan, plus master level.',
    [...pair, a(6, 'mixer', 'mix', {}, { args: { a: 2, b: 1 }, expose: [0, 1, 2, 33, 34] })],
    [
      [4, 'out', 6, 'in-1'],
      [5, 'out', 6, 'in-2'],
      [6, 'out', 3, 'in'],
    ],
  ),
  program(
    'phase-vocoder',
    'Phase vocoder',
    'Pitch, time and wet mix. FFT order is prepared from source, not changed in the audio callback.',
    [node('phase-vocoder', { 1: 7, 3: 1, 4: 11 }, { name: 'spectral' })],
    serial,
  ),
  program(
    'noise',
    'Noise generator',
    'The core deterministic stereo noise source, with live level and color.',
    [node('noise', { 0: 0.16 }, { name: 'hiss' })],
    [[4, 'out', 3, 'in']],
  ),
  program(
    'cv-slew',
    'CV slew',
    'Asymmetric rise and fall applied to a square LFO before it controls audio gain.',
    [
      tone(),
      a(5, 'lfo', 'modulator', { 0: 2 }),
      a(6, 'slew-control', 'slew', { 0: 800, 1: 400 }),
      a(7, 'modulated-gain', 'gain', { 0: 0.5, 1: 0.4 }),
    ],
    [
      [4, 'out', 7, 'audio'],
      [5, 'out', 6, 'cv'],
      [6, 'out', 7, 'cv'],
      [7, 'out', 3, 'in'],
    ],
  ),
  program(
    'attenuverter',
    'Attenuverter and bias',
    'Invert, scale and offset a typed control signal before it controls audio gain.',
    [
      tone(),
      a(5, 'lfo', 'modulator'),
      a(6, 'attenuverter-bias', 'amount', { 0: -0.8, 1: 0.2 }),
      a(7, 'modulated-gain', 'gain'),
    ],
    [
      [4, 'out', 7, 'audio'],
      [5, 'out', 6, 'cv'],
      [6, 'out', 7, 'cv'],
      [7, 'out', 3, 'in'],
    ],
  ),
  program(
    'sample-hold',
    'Sample and hold',
    'Sample, track or quantize one LFO using a separate trigger LFO. The stored value survives compatible source edits.',
    [
      tone(),
      a(5, 'lfo', 'source', { 1: 2 }),
      a(6, 'lfo', 'clock', { 0: 2, 1: 7 }),
      a(7, 'sample-hold', 'hold'),
      a(8, 'modulated-gain', 'gain'),
    ],
    [
      [4, 'out', 8, 'audio'],
      [5, 'out', 7, 'cv'],
      [6, 'uni', 7, 'trigger'],
      [7, 'out', 8, 'cv'],
      [8, 'out', 3, 'in'],
    ],
  ),
  program(
    'cv-mix',
    'CV mixer',
    'Combine four typed control inputs and an offset; two LFO outputs are connected here.',
    [
      tone(),
      a(5, 'lfo', 'modulator'),
      a(6, 'cv-mix', 'mix', { 0: 0.8, 1: 0.2 }),
      a(7, 'modulated-gain', 'gain'),
    ],
    [
      [4, 'out', 7, 'audio'],
      [5, 'out', 6, 'in-1'],
      [5, 'inv', 6, 'in-2'],
      [6, 'out', 7, 'cv'],
      [7, 'out', 3, 'in'],
    ],
  ),
  program(
    'compare',
    'CV comparator',
    'Hysteresis converts a continuous LFO to a gate that modulates audio. Gate and trigger are distinct output ports.',
    [
      tone(),
      a(5, 'lfo', 'modulator'),
      a(6, 'cv-compare', 'compare', { 0: 2, 1: 0.2 }),
      a(7, 'modulated-gain', 'gain', { 0: 0.1, 1: 0.8 }),
    ],
    [
      [4, 'out', 7, 'audio'],
      [5, 'out', 6, 'cv'],
      [6, 'gate', 7, 'cv'],
      [7, 'out', 3, 'in'],
    ],
    { reference: 'Main/ui/behaviors/compare_runtime.lua' },
  ),
  program(
    'range',
    'CV range',
    'Clamp or remap the unipolar LFO into an authored range before it controls audio.',
    [
      tone(),
      a(5, 'lfo', 'modulator'),
      a(6, 'cv-range', 'range', { 0: 0.2, 1: 0.8, 2: 1 }),
      a(7, 'modulated-gain', 'gain'),
    ],
    [
      [4, 'out', 7, 'audio'],
      [5, 'uni', 6, 'cv'],
      [6, 'out', 7, 'cv'],
      [7, 'out', 3, 'in'],
    ],
    { reference: 'Main/ui/behaviors/range_mapper_runtime.lua' },
  ),
  program(
    'cv-chain',
    'CV chain',
    'One LFO shaped by attenuverter, slew and sample-and-hold, mixed with its inverse, sets the level of a tone.',
    [
      a(4, 'oscillator', 'tone'),
      a(5, 'lfo', 'modulator', { 1: 5 }),
      a(6, 'attenuverter-bias', 'amount', { 0: -0.8, 1: 0.2 }),
      a(7, 'slew-control', 'slew', { 0: 24, 1: 80 }),
      a(8, 'sample-hold', 'hold'),
      a(9, 'cv-mix', 'mix', { 1: 0.3 }),
      a(10, 'modulated-gain', 'gain'),
    ],
    [
      [5, 'out', 6, 'cv'],
      [6, 'out', 7, 'cv'],
      [7, 'out', 8, 'cv'],
      [5, 'uni', 8, 'trigger'],
      [8, 'out', 9, 'in-1'],
      [5, 'inv', 9, 'in-2'],
      [9, 'out', 10, 'cv'],
      [4, 'out', 10, 'audio'],
      [10, 'out', 3, 'in'],
    ],
  ),
  program(
    'cv-decisions',
    'CV decisions',
    'A comparator turns a fast LFO into a gate and a trigger; the ranged gate and the trigger pulses are mixed into the level of a tone.',
    [
      a(4, 'oscillator', 'tone'),
      a(5, 'lfo', 'modulator', { 1: 20 }),
      a(6, 'cv-compare', 'compare', { 0: 2, 1: 0.2 }),
      a(7, 'cv-range', 'range', { 0: 0.1, 1: 0.8, 2: 1 }),
      a(8, 'cv-mix', 'mix', { 0: 0.5, 1: 0.5 }),
      a(9, 'modulated-gain', 'gain'),
    ],
    [
      [5, 'out', 6, 'cv'],
      [6, 'gate', 7, 'cv'],
      [7, 'out', 8, 'in-1'],
      [6, 'trig', 8, 'in-2'],
      [8, 'out', 9, 'cv'],
      [4, 'out', 9, 'audio'],
      [9, 'out', 3, 'in'],
    ],
  ),
  program(
    'cv-filter',
    'CV filter',
    'An LFO controls cutoff through a typed CV cable; base cutoff, resonance and depth stay live.',
    [a(4, 'lfo', 'modulator', { 1: 1 }), a(5, 'modulated-svf', 'filter', { 1: 2000, 3: 5000 })],
    [
      [1, 'out', 5, 'audio'],
      [4, 'uni', 5, 'cv'],
      [5, 'out', 3, 'in'],
    ],
  ),
  program(
    'ring',
    'Ring modulator',
    'Two actual oscillator primitives feed the carrier and modulator audio ports.',
    [...pair, a(6, 'ring-modulator', 'ring')],
    [
      [4, 'out', 6, 'carrier'],
      [5, 'out', 6, 'modulator'],
      [6, 'out', 3, 'in'],
    ],
  ),
  program(
    'eq8',
    'Eight-band EQ',
    'Eight independent bands with seven filter shapes, output gain and wet mix. Band 4 starts as an audible low-pass.',
    [
      node(
        'eq8',
        { 15: 1, 16: 3, 17: 500 },
        {
          name: 'eq',
          parameterGroups: Object.fromEntries(
            Array.from({ length: 42 }, (_, id) => [
              id,
              id < 40 ? 'Band ' + (Math.floor(id / 5) + 1) : 'Output',
            ]),
          ),
        },
      ),
    ],
    serial,
    { reference: 'dsp/core/nodes/EQ8Node.h' },
  ),
  program(
    'wave-shaper',
    'WaveShaper',
    'Seven curves, drive/output dB, one-pole pre/post tone filters, bias and wet mix.',
    [
      node(
        'wave-shaper',
        { 1: 12, 2: -6, 3: 2000, 4: 4000 },
        { name: 'shaper', expose: [0, 1, 2, 3, 4, 5, 6] },
      ),
    ],
    serial,
    { reference: 'dsp/core/nodes/WaveShaperNode.cpp' },
  ),
  program(
    'looper',
    'Quantized looper',
    'A chopped tone recorded into a loop layer. Record arms and ends a take, the take length snaps to the nearest musical division at the tempo, the finished take starts the transport, and the transport gates playback with pause, stop, overdub, speed, direction and seek.',
    [
      tone('oscillator', { label: 'Tone' }),
      a(5, 'lfo', 'pattern', { 0: 2, 1: 2 }, { label: 'Pattern' }),
      a(6, 'modulated-gain', 'chop', { 0: 0.0, 1: 1.0 }, { label: 'Chop' }),
      a(
        7,
        'control-value',
        'record',
        { 0: 0 },
        {
          label: 'Looper',
          ranges: { 0: { min: 0, max: 1, label: 'Record', choices: ['Idle', 'Recording'] } },
        },
      ),
      a(8, 'record-state', 'take'),
      a(9, 'musical-quantizer', 'quantize', { 0: 31, 1: 120 }, { label: 'Quantize' }),
      a(10, 'loop-layer', 'loop', { 0: 120 }, { label: 'Loop', args: [30] }),
      a(
        11,
        'control-value',
        'play',
        { 0: 0 },
        {
          label: 'Looper',
          ranges: { 0: { min: 0, max: 1, label: 'Play', choices: ['Paused', 'Playing'] } },
        },
      ),
      a(
        12,
        'control-value',
        'stop',
        { 0: 0 },
        {
          label: 'Looper',
          ranges: { 0: { min: 0, max: 1, label: 'Stop', choices: ['Idle', 'Stop'] } },
        },
      ),
      a(13, 'transport-state', 'transport'),
      a(
        16,
        'control-value',
        'pause',
        { 0: 0 },
        {
          label: 'Looper',
          ranges: { 0: { min: 0, max: 1, label: 'Pause', choices: ['Idle', 'Pause'] } },
        },
      ),
      a(
        14,
        'control-value',
        'clear',
        { 0: 0 },
        {
          label: 'Looper',
          ranges: { 0: { min: 0, max: 1, label: 'Clear', choices: ['Idle', 'Clear'] } },
        },
      ),
      a(15, 'sum2', 'mix', { 0: 1, 1: 1 }, { label: 'Mix' }),
      a(17, 'cv-mix', 'start', { 0: 1, 1: 1, 2: 0, 3: 0 }, { label: 'Start', expose: [] }),
      a(18, 'playback-gate', 'gate', { 0: 0 }, { label: 'Gate', expose: [] }),
    ],
    [
      [4, 'out', 6, 'audio'],
      [5, 'uni', 6, 'cv'],
      [6, 'out', 10, 'audio'],
      [7, 'out', 8, 'record'],
      [8, 'take', 9, 'frames'],
      [9, 'bars', 10, 'commit'],
      // A finished take starts the transport, as does the Play control.
      [11, 'out', 17, 'in-1'],
      [9, 'frames', 17, 'in-2'],
      [17, 'out', 13, 'play'],
      [16, 'out', 13, 'pause'],
      [12, 'out', 13, 'stop'],
      [13, 'playing', 10, 'play'],
      [13, 'reset', 10, 'stop'],
      [14, 'out', 10, 'clear'],
      [10, 'out', 18, 'audio'],
      [13, 'playing', 18, 'playing'],
      [6, 'out', 15, 'a'],
      [18, 'out', 15, 'b'],
      [15, 'out', 3, 'in'],
    ],
    { reference: 'manifold/dsp/looper_primitives_dsp.lua' },
  ),
  program(
    'mid-side',
    'Mid/side width',
    'Two tones panned hard left and right are encoded to mid/side, widened or narrowed, and decoded back to stereo.',
    [
      a(4, 'oscillator', 'left', { 1: 110, 2: 0.16 }, { label: 'Left tone' }),
      a(5, 'oscillator', 'right', { 0: 1, 1: 330, 2: 0.16 }, { label: 'Right tone' }),
      a(6, 'mixer', 'pan', { 33: -1, 34: 1 }, { args: { a: 2, b: 1 }, expose: [], label: 'Pan' }),
      a(7, 'mid-side', 'encode', { 0: 0, 1: 1 }, { label: 'Encoder', expose: [1] }),
      a(8, 'mid-side', 'decode', { 0: 1 }, { label: 'Decoder', expose: [] }),
    ],
    [
      [4, 'out', 6, 'in-1'],
      [5, 'out', 6, 'in-2'],
      [6, 'out', 7, 'audio'],
      [7, 'out', 8, 'audio'],
      [8, 'out', 3, 'in'],
    ],
    { reference: 'dsp/core/nodes/MSEncoderNode.cpp, MSDecoderNode.cpp' },
  ),
  program(
    'comb',
    'Comb filter',
    'A saw tone through a comb filter with feedforward and feedback delay paths.',
    [
      a(4, 'oscillator', 'tone', { 0: 1, 1: 110, 2: 0.12 }, { label: 'Tone' }),
      a(5, 'comb', 'combs', { 0: 2, 1: 1, 2: 0.8, 3: 0.5 }, { label: 'Comb', args: [50] }),
    ],
    [
      [4, 'out', 5, 'audio'],
      [5, 'out', 3, 'in'],
    ],
    { reference: 'dsp/core/nodes/CombNode.cpp' },
  ),
  program(
    'allpass',
    'Allpass',
    'A chopped tone through a Schroeder allpass: the level is preserved while the transients are smeared.',
    [
      tone('oscillator', { label: 'Tone' }),
      a(5, 'lfo', 'pattern', { 0: 2, 1: 4 }, { label: 'Pattern' }),
      a(6, 'modulated-gain', 'chop', { 0: 0, 1: 1 }, { label: 'Chop', expose: [] }),
      a(7, 'allpass', 'diffuser', { 0: 20, 1: 0.9 }, { label: 'Allpass', args: [50] }),
    ],
    [
      [4, 'out', 6, 'audio'],
      [5, 'uni', 6, 'cv'],
      [6, 'out', 7, 'audio'],
      [7, 'out', 3, 'in'],
    ],
    { reference: 'dsp/core/nodes/AllpassNode.cpp' },
  ),
  program(
    'frequency-shift',
    'Frequency shifter',
    'A tone shifted by a fixed number of hertz through a Hilbert single-sideband shifter.',
    [
      tone('oscillator', { label: 'Tone' }),
      a(5, 'frequency-shift', 'shift', { 0: 50, 1: 1 }, { label: 'Shifter' }),
    ],
    [
      [4, 'out', 5, 'audio'],
      [5, 'out', 3, 'in'],
    ],
    { reference: 'dsp/core/nodes/FrequencyShiftNode.cpp' },
  ),
  program(
    'switch',
    'Clocked audio switch',
    'A clock gate alternates two tones through a click-free audio switch every eighth note.',
    [
      ...pair,
      a(6, 'clock', 'beat', { 0: 120, 1: 3 }, { label: 'Clock' }),
      a(7, 'audio-switch', 'selector', { 0: 0 }, { label: 'Switch' }),
    ],
    [
      [4, 'out', 7, 'in-1'],
      [5, 'out', 7, 'in-2'],
      [6, 'gate', 7, 'select'],
      [7, 'out', 3, 'in'],
    ],
  ),
  program(
    'clock',
    'Tempo-synced decay',
    'Clock ticks pass through an edge detector into a ramp; an inverted curve turns each ramp into a decay that shapes the tone level every quarter note.',
    [
      tone('oscillator', { label: 'Tone' }),
      a(5, 'clock', 'beat', { 0: 120, 1: 2 }, { label: 'Clock' }),
      a(6, 'edge-detector', 'edge', { 0: 0.5, 1: 0 }, { label: 'Edge', expose: [] }),
      a(7, 'ramp', 'sweep', { 0: 400, 1: 0 }, { label: 'Ramp' }),
      a(8, 'cv-curve', 'curve', { 0: 4, 1: 1 }, { label: 'Curve' }),
      a(9, 'modulated-gain', 'level', { 0: 0, 1: 1 }, { label: 'Level', expose: [] }),
    ],
    [
      [5, 'tick', 6, 'cv'],
      [6, 'rise', 7, 'trigger'],
      [7, 'out', 8, 'cv'],
      [8, 'out', 9, 'cv'],
      [4, 'out', 9, 'audio'],
      [9, 'out', 3, 'in'],
    ],
  ),
  program(
    'cv-math',
    'CV math',
    'An LFO combined with a constant through a chosen operation drives the tone level.',
    [
      tone('oscillator', { label: 'Tone' }),
      a(5, 'lfo', 'modulator', { 0: 0, 1: 1 }, { label: 'LFO' }),
      a(
        6,
        'control-value',
        'depth',
        { 0: 0.5 },
        { label: 'Depth', ranges: { 0: { min: -1, max: 1, label: 'Depth' } } },
      ),
      a(7, 'cv-math', 'math', { 0: 2, 1: 0 }, { label: 'Math' }),
      a(8, 'modulated-gain', 'level', { 0: 0.5, 1: 0.5 }, { label: 'Level', expose: [] }),
    ],
    [
      [5, 'out', 7, 'a'],
      [6, 'out', 7, 'b'],
      [7, 'out', 8, 'cv'],
      [4, 'out', 8, 'audio'],
      [8, 'out', 3, 'in'],
    ],
  ),
  program(
    'cv-select',
    'CV select',
    'Four preset levels; the selector picks which one drives the tone level.',
    [
      tone('oscillator', { label: 'Tone' }),
      a(
        5,
        'control-value',
        'quiet',
        { 0: 0.1 },
        { label: 'Presets', ranges: { 0: { min: 0, max: 1, label: 'Preset 1' } } },
      ),
      a(
        6,
        'control-value',
        'soft',
        { 0: 0.4 },
        { label: 'Presets', ranges: { 0: { min: 0, max: 1, label: 'Preset 2' } } },
      ),
      a(
        7,
        'control-value',
        'loud',
        { 0: 0.7 },
        { label: 'Presets', ranges: { 0: { min: 0, max: 1, label: 'Preset 3' } } },
      ),
      a(
        8,
        'control-value',
        'full',
        { 0: 1 },
        { label: 'Presets', ranges: { 0: { min: 0, max: 1, label: 'Preset 4' } } },
      ),
      a(9, 'cv-select', 'select', { 0: 0 }, { label: 'Select' }),
      a(10, 'modulated-gain', 'level', { 0: 0, 1: 1 }, { label: 'Level', expose: [] }),
    ],
    [
      [5, 'out', 9, 'in-1'],
      [6, 'out', 9, 'in-2'],
      [7, 'out', 9, 'in-3'],
      [8, 'out', 9, 'in-4'],
      [9, 'out', 10, 'cv'],
      [4, 'out', 10, 'audio'],
      [10, 'out', 3, 'in'],
    ],
  ),
  program(
    'cv-convert',
    'CV convert',
    'A level in decibels converted to a linear gain for the tone.',
    [
      tone('oscillator', { label: 'Tone' }),
      a(
        5,
        'control-value',
        'level',
        { 0: -12 },
        { label: 'Level', ranges: { 0: { min: -60, max: 0, label: 'Level dB' } } },
      ),
      a(6, 'cv-convert', 'convert', { 0: 0 }, { label: 'Convert' }),
      a(7, 'modulated-gain', 'gain', { 0: 0, 1: 1 }, { label: 'Gain', expose: [] }),
    ],
    [
      [5, 'out', 6, 'cv'],
      [6, 'out', 7, 'cv'],
      [4, 'out', 7, 'audio'],
      [7, 'out', 3, 'in'],
    ],
  ),
  program(
    'analysis',
    'Signal analysis',
    'A tone measured for RMS, peak and pitch; the pitch is converted to a MIDI note number, which scaled by 1/127 sets the tone level.',
    [
      tone('oscillator', { label: 'Tone' }),
      a(5, 'signal-analysis', 'analysis', {}, { label: 'Analysis' }),
      a(6, 'cv-convert', 'note', { 0: 3 }, { label: 'Note', expose: [] }),
      a(7, 'cv-math', 'scale', { 0: 2, 1: 1 / 127 }, { label: 'Scale', expose: [] }),
      a(8, 'modulated-gain', 'level', { 0: 0, 1: 1 }, { label: 'Level', expose: [] }),
    ],
    [
      [4, 'out', 5, 'audio'],
      [5, 'pitch', 6, 'cv'],
      [6, 'out', 7, 'a'],
      [7, 'out', 8, 'cv'],
      [4, 'out', 8, 'audio'],
      [8, 'out', 3, 'in'],
    ],
  ),
  program(
    'edge',
    'Edge-gated tone',
    'A free-running ramp crosses an adjustable threshold; the edge detector state gates the tone, so the threshold sets the duty cycle.',
    [
      tone('oscillator', { label: 'Tone' }),
      a(5, 'ramp', 'sweep', { 0: 500, 1: 2 }, { label: 'Ramp' }),
      a(6, 'edge-detector', 'edge', { 0: 0.5, 1: 0 }, { label: 'Edge' }),
      a(7, 'playback-gate', 'gate', { 0: 0 }, { label: 'Gate', expose: [] }),
    ],
    [
      [5, 'out', 6, 'cv'],
      [6, 'state', 7, 'playing'],
      [4, 'out', 7, 'audio'],
      [7, 'out', 3, 'in'],
    ],
  ),
  // Every remaining audio processor in the catalog, each on a generated source
  // so it sounds in Studio without an input device.
  ...[
    [
      'compressor',
      'Compressor',
      'A chopped tone through the compressor.',
      { 0: -24, 1: 4 },
      'chop',
    ],
    ['limiter', 'Limiter', 'A hot tone through the limiter.', { 0: -12 }, 'hot'],
    [
      'stereo-delay',
      'Stereo delay',
      'A chopped tone through the stereo delay.',
      { 0: 250, 1: 375, 2: 0.4, 7: 0.5 },
      'chop',
    ],
    ['phaser', 'Phaser', 'A saw tone through the phaser.', { 0: 0.4, 1: 0.8 }, 'saw'],
    ['chorus', 'Chorus', 'A saw tone through the chorus.', {}, 'saw'],
    ['reverb', 'Reverb', 'A chopped tone through the reverb.', { 0: 0.8, 2: 0.5 }, 'chop'],
    [
      'multitap-delay',
      'Multitap delay',
      'A chopped tone through the eight-tap delay.',
      { 0: 4, 2: 0.5 },
      'chop',
    ],
    [
      'transient-shaper',
      'Transient shaper',
      'A chopped tone through the transient shaper.',
      { 0: 0.8 },
      'chop',
    ],
    ['bit-crusher', 'Bit crusher', 'A tone crushed to few bits.', { 0: 4, 1: 8 }, 'saw'],
    [
      'three-band-eq',
      'Three-band EQ',
      'A saw tone through the three-band EQ.',
      { 0: 6, 5: -6 },
      'saw',
    ],
    ['formant-filter', 'Formant filter', 'A saw tone through vowel formants.', { 0: 0.5 }, 'saw'],
    ['resonator', 'Resonator', 'Noise through the resonator.', { 1: 440, 2: 40 }, 'noise'],
    [
      'reverse-delay',
      'Reverse delay',
      'A chopped tone through the reverse delay.',
      { 3: 0.6 },
      'chop',
    ],
    ['stutter', 'Stutter', 'A tone through the stutter.', { 4: 1 }, 'saw'],
    ['pitch-shifter', 'Pitch shifter', 'A tone shifted up a fifth.', { 0: 7 }, 'tone'],
    ['shimmer', 'Shimmer', 'A chopped tone through the shimmer.', { 3: 0.5 }, 'chop'],
    [
      'spectrum-analyzer',
      'Spectrum analyzer',
      'A saw tone through the eight-band spectrum analyzer.',
      {},
      'saw',
    ],
    ['fft-spectrum', 'FFT spectrum', 'A saw tone through the FFT spectrum.', {}, 'saw'],
    [
      'envelope-follower',
      'Envelope follower',
      'A chopped tone through the audio envelope follower.',
      {},
      'chop',
    ],
    ['slew-audio', 'Audio slew', 'A saw tone slewed into a softer shape.', { 0: 40, 1: 40 }, 'saw'],
  ].map(([type, label, description, values, src]) => {
    const sources = {
      tone: [tone('oscillator', { label: 'Tone' })],
      saw: [a(4, 'oscillator', 'tone', { 0: 1, 1: 110, 2: 0.16 }, { label: 'Tone' })],
      hot: [a(4, 'oscillator', 'tone', { 0: 1, 1: 110, 2: 0.9 }, { label: 'Tone' })],
      noise: [a(4, 'noise', 'hiss', { 0: 0.3 }, { label: 'Noise' })],
      chop: [
        tone('oscillator', { label: 'Tone' }),
        a(5, 'lfo', 'pattern', { 0: 2, 1: 3 }, { label: 'Pattern' }),
        a(6, 'modulated-gain', 'chop', { 0: 0, 1: 1 }, { label: 'Chop', expose: [] }),
      ],
    };
    const nodes = sources[src];
    const last = src === 'chop' ? 6 : 4;
    const wiring =
      src === 'chop'
        ? [
            [4, 'out', 6, 'audio'],
            [5, 'uni', 6, 'cv'],
          ]
        : [];
    return program(
      type,
      label,
      description,
      [...nodes, a(7, type, 'fx', values, { label })],
      [...wiring, [last, 'out', 7, 'audio'], [7, 'out', 3, 'in']],
    );
  }),
  program(
    'envelope-control',
    'Envelope control',
    'The envelope of a chopped tone, as a control signal, ducks a second steady tone.',
    [
      tone('oscillator', { label: 'Tone' }),
      a(5, 'lfo', 'pattern', { 0: 2, 1: 3 }, { label: 'Pattern' }),
      a(6, 'modulated-gain', 'chop', { 0: 0, 1: 1 }, { label: 'Chop', expose: [] }),
      a(7, 'envelope-control', 'envelope', {}, { label: 'Envelope' }),
      a(8, 'oscillator', 'pad', { 1: 330, 2: 0.16 }, { label: 'Pad' }),
      a(9, 'attenuverter-bias', 'invert', { 0: -1, 1: 1 }, { label: 'Invert', expose: [] }),
      a(10, 'modulated-gain', 'duck', { 0: 0, 1: 1 }, { label: 'Duck', expose: [] }),
      a(11, 'sum2', 'mix', { 0: 1, 1: 1 }, { label: 'Mix' }),
    ],
    [
      [4, 'out', 6, 'audio'],
      [5, 'uni', 6, 'cv'],
      [6, 'out', 7, 'audio'],
      [7, 'out', 9, 'cv'],
      [9, 'out', 10, 'cv'],
      [8, 'out', 10, 'audio'],
      [6, 'out', 11, 'a'],
      [10, 'out', 11, 'b'],
      [11, 'out', 3, 'in'],
    ],
  ),
  program(
    'constant',
    'Constant and linear blend',
    'A constant audio signal blended against a tone.',
    [
      tone('oscillator', { label: 'Tone' }),
      a(5, 'constant', 'offset', { 0: 0.1 }, { label: 'Constant' }),
      a(6, 'linear-blend', 'blend', { 0: 0.5 }, { label: 'Blend' }),
    ],
    [
      [4, 'out', 6, 'a'],
      [5, 'out', 6, 'b'],
      [6, 'out', 3, 'in'],
    ],
  ),
  program(
    'phrase-gain',
    'Phrase gain',
    'A chopped tone gained by a control phrase from an LFO.',
    [
      tone('oscillator', { label: 'Tone' }),
      a(5, 'lfo', 'modulator', { 0: 0, 1: 0.5 }, { label: 'LFO' }),
      a(6, 'phrase-gain', 'phrase', { 0: 1, 1: 0.2 }, { label: 'Phrase gain' }),
    ],
    [
      [4, 'out', 6, 'audio'],
      [5, 'uni', 6, 'cv'],
      [6, 'out', 3, 'in'],
    ],
  ),
  program(
    'audio-fm',
    'Audio FM',
    'A modulator tone frequency-modulates a carrier.',
    [
      a(4, 'oscillator', 'carrier', { 1: 220, 2: 0.16 }, { label: 'Carrier' }),
      a(5, 'oscillator', 'modulator', { 1: 55, 2: 1 }, { label: 'Modulator' }),
      a(6, 'audio-fm', 'fm', { 0: 0.5, 1: 1 }, { label: 'FM' }),
    ],
    [
      [4, 'out', 6, 'carrier'],
      [5, 'out', 6, 'modulator'],
      [6, 'out', 3, 'in'],
    ],
  ),
  program(
    'audio-sync',
    'Audio sync',
    'A modulator tone hard-syncs a carrier.',
    [
      a(4, 'oscillator', 'carrier', { 0: 1, 1: 330, 2: 0.16 }, { label: 'Carrier' }),
      a(5, 'oscillator', 'modulator', { 1: 110, 2: 1 }, { label: 'Modulator' }),
      a(6, 'audio-sync', 'sync', { 0: 1, 1: 1 }, { label: 'Sync' }),
    ],
    [
      [4, 'out', 6, 'carrier'],
      [5, 'out', 6, 'modulator'],
      [6, 'out', 3, 'in'],
    ],
  ),
  program(
    'loop-capture',
    'Loop capture',
    'The monolithic loop capture node on a chopped tone: record, play, overdub, speed and direction.',
    [
      tone('oscillator', { label: 'Tone' }),
      a(5, 'lfo', 'pattern', { 0: 2, 1: 3 }, { label: 'Pattern' }),
      a(6, 'modulated-gain', 'chop', { 0: 0, 1: 1 }, { label: 'Chop', expose: [] }),
      a(7, 'loop-capture', 'loop', { 5: 1 }, { label: 'Loop', args: [8] }),
    ],
    [
      [4, 'out', 6, 'audio'],
      [5, 'uni', 6, 'cv'],
      [6, 'out', 7, 'audio'],
      [7, 'out', 3, 'in'],
    ],
  ),
  program(
    'retrospective-capture',
    'Retrospective capture',
    'A retrospective capture ring keeps the last eight seconds of a chopped tone for the host to lift out.',
    [
      tone('oscillator', { label: 'Tone' }),
      a(5, 'lfo', 'pattern', { 0: 2, 1: 3 }, { label: 'Pattern' }),
      a(6, 'modulated-gain', 'chop', { 0: 0, 1: 1 }, { label: 'Chop', expose: [] }),
      a(7, 'retrospective-capture', 'capture', {}, { label: 'Capture', args: [8] }),
    ],
    [
      [4, 'out', 6, 'audio'],
      [5, 'uni', 6, 'cv'],
      [6, 'out', 7, 'audio'],
      [7, 'out', 3, 'in'],
    ],
  ),
  program(
    'granulator',
    'Granulator',
    'A tone through the granulator with grain size, density, position, pitch and spray.',
    [
      tone('oscillator', { label: 'Tone' }),
      a(5, 'granulator', 'grains', { 2: 0.05, 5: 1, 8: 1 }, { label: 'Granulator' }),
    ],
    [
      [4, 'out', 5, 'audio'],
      [5, 'out', 3, 'in'],
    ],
  ),
  program(
    'partial-shape',
    'Partial shape',
    "A flat eight-partial set driven by a waveform's harmonic series, then stretched, tilted or normalised, into a sine bank: partial sets as a signal between nodes.",
    [
      a(
        4,
        'partial-set',
        'set',
        {},
        {
          label: 'Flat set',
          partials: {
            fundamental: 220,
            values: [
              220, 1, 0, 0, 440, 1, 0, 0, 660, 1, 0, 0, 880, 1, 0, 0, 1100, 1, 0, 0, 1320, 1, 0, 0,
              1540, 1, 0, 0, 1760, 1, 0, 0,
            ],
          },
        },
      ),
      a(5, 'partial-drive', 'drive', { 0: 1 }, { label: 'Drive' }),
      a(6, 'partial-shape', 'shape', { 0: 0, 1: 1, 2: 0 }, { label: 'Shape' }),
      a(7, 'sine-bank', 'bank', { 0: 220, 1: 0.5 }, { label: 'Sine bank', expose: [0, 1] }),
    ],
    [
      [4, 'out', 5, 'partials'],
      [5, 'out', 6, 'partials'],
      [6, 'out', 7, 'partials'],
      [7, 'out', 3, 'in'],
    ],
  ),
  program(
    'partial-morph',
    'Partial morph',
    "Two authored partial sets, a buzzy four-harmonic saw and a single partial a twelfth up, morphed by position into one sine bank; Main's wave-to-sample morph as a node.",
    [
      a(
        4,
        'partial-set',
        'saw',
        {},
        {
          label: 'Saw set',
          partials: {
            fundamental: 220,
            values: [220, 1, 0, 0, 440, 0.5, 0, 0, 660, 0.333, 0, 0, 880, 0.25, 0, 0],
          },
        },
      ),
      a(
        5,
        'partial-set',
        'pure',
        {},
        { label: 'Pure set', partials: { fundamental: 220, values: [660, 1, 0, 0] } },
      ),
      a(6, 'partial-morph', 'morph', { 0: 0, 1: 1, 2: 0 }, { label: 'Morph' }),
      a(7, 'sine-bank', 'bank', { 0: 220, 1: 0.5 }, { label: 'Sine bank', expose: [0] }),
    ],
    [
      [4, 'out', 6, 'a'],
      [5, 'out', 6, 'b'],
      [6, 'out', 7, 'partials'],
      [7, 'out', 3, 'in'],
    ],
  ),
  program(
    'temporal-resynth',
    'Temporal resynthesis',
    "A key plays a one-shot sample region whose playhead sweeps a four-frame partial table into a sine bank, gated by the region's playing output: Main's temporal resynthesis from Lego blocks, with the sample itself silent.",
    [
      a(4, 'midi-input', 'keys', {}, { label: 'Keys' }),
      a(
        5,
        'sample-region',
        'region',
        { 0: 0.5, 2: 1 },
        { label: 'Region', sample: { seconds: 0.6, frequency: 220 }, expose: [0, 1, 2] },
      ),
      a(
        6,
        'temporal-resynth',
        'table',
        { 0: 0.5, 1: 1, 2: 1 },
        {
          label: 'Temporal table',
          // Four frames rising A3, D4, G4, C5, each with a quieter octave; the
          // table glides between them on a log scale as the playhead moves.
          targets: [
            { target: 0, fundamental: 220, values: [220, 1, 0, 0, 440, 0.35, 0, 0] },
            { target: 1, fundamental: 220, values: [294, 1, 0, 0, 588, 0.35, 0, 0] },
            { target: 2, fundamental: 220, values: [392, 1, 0, 0, 784, 0.35, 0, 0] },
            { target: 3, fundamental: 220, values: [523, 1, 0, 0, 1046, 0.35, 0, 0] },
          ],
        },
      ),
      a(7, 'sine-bank', 'bank', { 0: 220, 1: 0.5 }, { label: 'Sine bank', expose: [0] }),
      a(8, 'modulated-gain', 'gate', { 0: 0, 1: 1 }, { label: 'Playing gate', expose: [] }),
    ],
    [
      [4, 'out', 5, 'midi'],
      [5, 'position', 6, 'position'],
      [6, 'out', 7, 'partials'],
      [5, 'playing', 8, 'cv'],
      [7, 'out', 8, 'audio'],
      [8, 'out', 3, 'in'],
    ],
  ),
  program(
    'osc-control',
    'OSC and UDP as CV',
    'Two control inputs, each addressed by its instance path: /device/osc-control/processors/level opens a gain and /device/osc-control/processors/pitch sets a sine frequency, from OSC floats or JSON datagrams. Connect networking, then send to the shown ports.',
    [
      a(4, 'control-input', 'level', { 0: 0, 1: 20 }, { label: 'Level (remote)' }),
      a(
        5,
        'control-input',
        'pitch',
        { 0: 220, 1: 20 },
        { label: 'Pitch (remote)', ranges: { 0: { min: 20, max: 2000 } } },
      ),
      a(6, 'oscillator', 'sine', { 0: 0, 1: 220, 2: 0.5 }, { label: 'Sine', expose: [0, 2] }),
      a(7, 'modulated-gain', 'gate', { 0: 0, 1: 1 }, { label: 'Remote gain', expose: [] }),
    ],
    [
      [5, 'out', 6, 'frequency'],
      [6, 'out', 7, 'audio'],
      [4, 'out', 7, 'cv'],
      [7, 'out', 3, 'in'],
    ],
    { network: { osc: '127.0.0.1:0', udp: '127.0.0.1:0' } },
  ),
  program(
    'link-clock',
    'Link clock as CV',
    'The host Link session drives the graph: the clock gate pulses a sine on every beat and its bar phase sweeps the pitch, at whatever tempo the session runs. Connect networking to join Link.',
    [
      a(4, 'link-clock', 'clock', { 0: 4 }, { label: 'Link clock' }),
      a(5, 'cv-math', 'scale', { 0: 2, 1: 440 }, { label: 'Phase × 440 Hz', expose: [] }),
      a(6, 'cv-math', 'offset', { 0: 0, 1: 220 }, { label: '+ 220 Hz', expose: [] }),
      a(7, 'oscillator', 'sine', { 0: 0, 1: 220, 2: 0.5 }, { label: 'Sine', expose: [0, 2] }),
      a(8, 'modulated-gain', 'gate', { 0: 0, 1: 1 }, { label: 'Beat gate', expose: [] }),
    ],
    [
      [4, 'phase', 5, 'a'],
      [5, 'out', 6, 'a'],
      [6, 'out', 7, 'frequency'],
      [7, 'out', 8, 'audio'],
      [4, 'gate', 8, 'cv'],
      [8, 'out', 3, 'in'],
    ],
    { network: { link: { enabled: true, tempo: 120, quantum: 4 } } },
  ),
  program(
    'midi-cv',
    'MIDI CC and bend as CV',
    'The mod wheel (CC 1) opens a gain on a sine and the pitch wheel moves its frequency ±110 Hz, both through control cables and parameter ports: MIDI continuous control as ordinary CV.',
    [
      a(4, 'midi-input', 'keys', {}, { label: 'MIDI' }),
      a(5, 'midi-cc', 'wheel', { 0: 1 }, { label: 'Mod wheel' }),
      a(6, 'midi-bend', 'bend', {}, { label: 'Pitch wheel' }),
      a(7, 'oscillator', 'sine', { 0: 0, 1: 220, 2: 0.5 }, { label: 'Sine', expose: [0, 2] }),
      a(8, 'cv-math', 'scale', { 0: 2, 1: 110 }, { label: 'Bend × 110 Hz', expose: [] }),
      a(9, 'cv-math', 'offset', { 0: 0, 1: 220 }, { label: '+ 220 Hz', expose: [] }),
      a(10, 'modulated-gain', 'gate', { 0: 0, 1: 1 }, { label: 'Wheel gain', expose: [] }),
    ],
    [
      [4, 'out', 5, 'midi'],
      [4, 'out', 6, 'midi'],
      [6, 'out', 8, 'a'],
      [8, 'out', 9, 'a'],
      [9, 'out', 7, 'frequency'],
      [7, 'out', 10, 'audio'],
      [5, 'out', 10, 'cv'],
      [10, 'out', 3, 'in'],
    ],
    // No keyboard: this graph reads only CC 1 and the pitch wheel. Play it from a
    // MIDI device chosen in Settings → MIDI input.
    {},
  ),
  program(
    'keytrack',
    'Keytrack',
    "A key's pitch, through the voice allocator and a keytrack node in sample mode, sets a one-shot sample region's speed through its parameter port: the 220 Hz tone plays at the key's ratio to the root.",
    [
      a(4, 'midi-input', 'keys', {}, { label: 'Keys' }),
      a(5, 'voice-allocator', 'voice', {}, { label: 'Voice', config: { voices: 1 } }),
      a(6, 'keytrack', 'track', { 0: 60, 1: 0, 2: 1 }, { label: 'Keytrack' }),
      a(
        7,
        'sample-region',
        'region',
        { 2: 1 },
        { label: 'Region', sample: { seconds: 1.6, frequency: 220 }, expose: [0, 1, 2] },
      ),
    ],
    [
      [4, 'out', 5, 'midi'],
      [5, 'pitch-1', 6, 'pitch'],
      [6, 'ratio', 7, 'speed'],
      [4, 'out', 7, 'midi'],
      [7, 'out', 3, 'in'],
    ],
  ),
  program(
    'pitch-motion',
    'Pitch motion',
    "Main's FM/Sync motion from Lego blocks: a key's pitch and gate drive a pitch-motion node whose speed output and retrigger pulses play a one-shot sample region; in Sync mode the region retriggers at the key's frequency, in FM mode its speed wobbles at that rate.",
    [
      a(4, 'midi-input', 'keys', {}, { label: 'Keys' }),
      a(5, 'voice-allocator', 'voice', {}, { label: 'Voice', config: { voices: 1 } }),
      a(6, 'keytrack', 'track', { 0: 60, 1: 0, 2: 1 }, { label: 'Keytrack', expose: [] }),
      a(7, 'pitch-motion', 'motion', { 0: 0, 1: 0.5, 2: 0.5 }, { label: 'Motion' }),
      a(
        8,
        'sample-region',
        'region',
        { 2: 1 },
        { label: 'Region', sample: { seconds: 1.6, frequency: 220 }, expose: [1] },
      ),
      a(9, 'cv-feedback', 'playhead', {}, { label: 'Playhead (previous block)' }),
    ],
    [
      [4, 'out', 5, 'midi'],
      [5, 'pitch-1', 6, 'pitch'],
      [5, 'gate-1', 7, 'gate'],
      [6, 'frequency', 7, 'frequency'],
      [6, 'ratio', 7, 'speed'],
      // Main read the previous block's playhead; cv-feedback is that read.
      [8, 'position', 9, 'cv'],
      [9, 'out', 7, 'position'],
      [7, 'speed', 8, 'speed'],
      [7, 'retrigger', 8, 'trigger'],
      [4, 'out', 8, 'midi'],
      [8, 'out', 3, 'in'],
    ],
  ),
  program(
    'sine-bank',
    'Sine bank',
    'An authored eight-partial harmonic set played by the sine bank, with frequency, unison, detune, spread and drive.',
    [
      a(
        4,
        'sine-bank',
        'bank',
        { 0: 220, 1: 0.5 },
        {
          label: 'Sine bank',
          partials: {
            fundamental: 220,
            values: [
              220, 1, 0, 0, 440, 0.5, 0, 0, 660, 0.333, 0, 0, 880, 0.25, 0, 0, 1100, 0.2, 0, 0,
              1320, 0.167, 0, 0, 1540, 0.143, 0, 0, 1760, 0.125, 0, 0,
            ],
          },
        },
      ),
    ],
    [[4, 'out', 3, 'in']],
    { reference: 'dsp/core/nodes/SineBankNode.cpp' },
  ),
  // MIDI processors: the on-screen keyboard plays the midi-input node.
  ...[
    [
      'midi-transpose',
      'MIDI transpose',
      'Keyboard notes transposed by semitones into a synth voice.',
      'midi-transpose',
      { 0: 7 },
    ],
    [
      'midi-note-filter',
      'MIDI note filter',
      'Only keyboard notes inside the range reach the synth voice.',
      'midi-note-filter',
      { 0: 55, 1: 67 },
    ],
    [
      'midi-scale-quantizer',
      'MIDI scale quantizer',
      'Keyboard notes snapped to a scale before the synth voice.',
      'midi-scale-quantizer',
      { 0: 0, 1: 1 },
    ],
    [
      'midi-velocity-mapper',
      'MIDI velocity mapper',
      'Keyboard velocity curved and offset before the synth voice.',
      'midi-velocity-mapper',
      { 0: 1, 2: 0.2 },
    ],
    [
      'midi-arpeggiator',
      'MIDI arpeggiator',
      'Held keyboard notes arpeggiated into the synth voice; Hold keeps them playing.',
      'midi-arpeggiator',
      { 0: 6, 4: 1 },
    ],
  ].map(([id, label, description, type, values]) =>
    program(
      id,
      label,
      description,
      [
        a(4, 'midi-input', 'keys', {}, { label: 'Keys' }),
        a(5, type, 'fx', values, { label }),
        a(6, 'voice-synth', 'voice', { 0: 1, 5: 0.5 }, { label: 'Voice' }),
      ],
      [
        [4, 'out', 5, 'midi'],
        [5, 'out', 6, 'midi'],
        [6, 'out', 3, 'in'],
      ],
    ),
  ),
  program(
    'main-voice',
    'Main voice from blocks',
    'One Main voice rebuilt from the harvested primitives instead of the main-voice-bank kernel: a key drives keytrack (both layers), pitch-motion (FM/Sync between the sample speed and the wave frequency), a looping sample region, a driven partial set in a sine bank, an ADSR on the mix and a velocity gain.',
    [
      a(4, 'midi-input', 'keys', {}, { label: 'Keys' }),
      a(5, 'voice-allocator', 'voice', {}, { label: 'Voice', config: { voices: 1 } }),
      a(6, 'keytrack', 'track', { 0: 60, 1: 0, 2: 2 }, { label: 'Keytrack', expose: [0, 1, 2] }),
      a(
        7,
        'pitch-motion',
        'motion',
        { 0: 1, 1: 0.3, 2: 0.5, 3: 0.2 },
        { label: 'Motion', expose: [0, 1, 2, 3] },
      ),
      a(
        8,
        'sample-region',
        'region',
        { 2: 0 },
        { label: 'Sample layer', sample: { seconds: 1.0, frequency: 220 }, expose: [1] },
      ),
      a(9, 'cv-feedback', 'playhead', {}, { label: 'Playhead (previous block)' }),
      a(
        10,
        'partial-set',
        'set',
        {},
        {
          label: 'Partials',
          partials: {
            fundamental: 220,
            values: [
              220, 1, 0, 0, 440, 1, 0, 0, 660, 1, 0, 0, 880, 1, 0, 0, 1100, 1, 0, 0, 1320, 1, 0, 0,
              1540, 1, 0, 0, 1760, 1, 0, 0,
            ],
          },
        },
      ),
      a(11, 'partial-drive', 'drive', { 0: 1 }, { label: 'Wave drive' }),
      a(12, 'sine-bank', 'wave', { 0: 220, 1: 0.35 }, { label: 'Wave layer', expose: [1] }),
      a(
        13,
        'mixer',
        'layers',
        { 0: 0.8 },
        { label: 'Layers', config: { inputs: 2 }, expose: [0, 1, 2] },
      ),
      a(
        14,
        'adsr',
        'env',
        { 0: 0.01, 1: 0.3, 2: 0.7, 3: 0.4 },
        { label: 'Envelope', expose: [0, 1, 2, 3] },
      ),
      a(15, 'modulated-gain', 'vel', { 0: 0, 1: 1 }, { label: 'Velocity', expose: [] }),
    ],
    [
      [4, 'out', 5, 'midi'],
      [5, 'pitch-1', 6, 'pitch'],
      [5, 'gate-1', 7, 'gate'],
      [6, 'frequency', 7, 'frequency'],
      [6, 'ratio', 7, 'speed'],
      [8, 'position', 9, 'cv'],
      [9, 'out', 7, 'position'],
      [7, 'speed', 8, 'speed'],
      [7, 'retrigger', 8, 'trigger'],
      [4, 'out', 8, 'midi'],
      [7, 'frequency', 12, 'frequency'],
      [10, 'out', 11, 'partials'],
      [11, 'out', 12, 'partials'],
      [8, 'out', 13, 'in-1'],
      [12, 'out', 13, 'in-2'],
      [13, 'out', 14, 'audio'],
      [5, 'gate-1', 14, 'gate'],
      [14, 'out', 15, 'audio'],
      [5, 'velocity-1', 15, 'cv'],
      [15, 'out', 3, 'in'],
    ],
    {
      reference:
        'my-plugin Main voice (sample_synth.lua + MainVoiceBank), composed from public primitives',
    },
  ),
  program(
    'poly',
    'Polyphonic voices',
    'A 4-voice synth composed from Lego blocks: a voice allocator hands each note a gate, pitch and velocity lane; each lane drives an oscillator frequency and an ADSR gate through parameter ports; the envelope level feeds back so releasing voices are stolen last.',
    [
      a(4, 'midi-input', 'keys', {}, { label: 'Keys' }),
      a(5, 'voice-allocator', 'voices', {}, { label: 'Voices', config: { voices: 4 } }),
      a(11, 'oscillator', 'osc1', { 0: 1, 2: 0.2 }, { label: 'Osc 1', expose: [0] }),
      a(
        21,
        'adsr',
        'env1',
        { 0: 0.01, 1: 0.2, 2: 0.6, 3: 0.4 },
        { label: 'Env 1', expose: [0, 1, 2, 3] },
      ),
      a(31, 'modulated-gain', 'vel1', { 0: 0, 1: 1 }, { label: 'Vel 1', expose: [] }),
      a(51, 'cv-feedback', 'fb1', {}, { label: 'Level 1' }),
      a(12, 'oscillator', 'osc2', { 0: 1, 2: 0.2 }, { label: 'Osc 2', expose: [0] }),
      a(
        22,
        'adsr',
        'env2',
        { 0: 0.01, 1: 0.2, 2: 0.6, 3: 0.4 },
        { label: 'Env 2', expose: [0, 1, 2, 3] },
      ),
      a(32, 'modulated-gain', 'vel2', { 0: 0, 1: 1 }, { label: 'Vel 2', expose: [] }),
      a(52, 'cv-feedback', 'fb2', {}, { label: 'Level 2' }),
      a(13, 'oscillator', 'osc3', { 0: 1, 2: 0.2 }, { label: 'Osc 3', expose: [0] }),
      a(
        23,
        'adsr',
        'env3',
        { 0: 0.01, 1: 0.2, 2: 0.6, 3: 0.4 },
        { label: 'Env 3', expose: [0, 1, 2, 3] },
      ),
      a(33, 'modulated-gain', 'vel3', { 0: 0, 1: 1 }, { label: 'Vel 3', expose: [] }),
      a(53, 'cv-feedback', 'fb3', {}, { label: 'Level 3' }),
      a(14, 'oscillator', 'osc4', { 0: 1, 2: 0.2 }, { label: 'Osc 4', expose: [0] }),
      a(
        24,
        'adsr',
        'env4',
        { 0: 0.01, 1: 0.2, 2: 0.6, 3: 0.4 },
        { label: 'Env 4', expose: [0, 1, 2, 3] },
      ),
      a(34, 'modulated-gain', 'vel4', { 0: 0, 1: 1 }, { label: 'Vel 4', expose: [] }),
      a(54, 'cv-feedback', 'fb4', {}, { label: 'Level 4' }),
      a(40, 'mixer', 'mix', { 0: 0.7 }, { label: 'Mix', config: { inputs: 4 }, expose: [0] }),
    ],
    [
      [4, 'out', 5, 'midi'],
      [5, 'pitch-1', 11, 'frequency'],
      [5, 'gate-1', 21, 'gate'],
      [11, 'out', 21, 'audio'],
      [21, 'out', 31, 'audio'],
      [5, 'velocity-1', 31, 'cv'],
      [21, 'level', 51, 'cv'],
      [51, 'out', 5, 'level-1'],
      [31, 'out', 40, 'in-1'],
      [5, 'pitch-2', 12, 'frequency'],
      [5, 'gate-2', 22, 'gate'],
      [12, 'out', 22, 'audio'],
      [22, 'out', 32, 'audio'],
      [5, 'velocity-2', 32, 'cv'],
      [22, 'level', 52, 'cv'],
      [52, 'out', 5, 'level-2'],
      [32, 'out', 40, 'in-2'],
      [5, 'pitch-3', 13, 'frequency'],
      [5, 'gate-3', 23, 'gate'],
      [13, 'out', 23, 'audio'],
      [23, 'out', 33, 'audio'],
      [5, 'velocity-3', 33, 'cv'],
      [23, 'level', 53, 'cv'],
      [53, 'out', 5, 'level-3'],
      [33, 'out', 40, 'in-3'],
      [5, 'pitch-4', 14, 'frequency'],
      [5, 'gate-4', 24, 'gate'],
      [14, 'out', 24, 'audio'],
      [24, 'out', 34, 'audio'],
      [5, 'velocity-4', 34, 'cv'],
      [24, 'level', 54, 'cv'],
      [54, 'out', 5, 'level-4'],
      [34, 'out', 40, 'in-4'],
      [40, 'out', 3, 'in'],
    ],
  ),
  program(
    'voice-synth',
    'Voice synth',
    'A polyphonic synth voice played from the on-screen keyboard.',
    [
      a(4, 'midi-input', 'keys', {}, { label: 'Keys' }),
      a(5, 'voice-synth', 'voice', { 0: 1, 5: 0.5 }, { label: 'Voice' }),
    ],
    [
      [4, 'out', 5, 'midi'],
      [5, 'out', 3, 'in'],
    ],
  ),
  program(
    'sample-region',
    'Sample region',
    "A generated tone as PCM, played once per key at half speed; the region's playhead position sweeps a sine from 200 to 800 Hz and its playing gate opens that sine only while the sample runs.",
    [
      a(4, 'midi-input', 'keys', {}, { label: 'Keys' }),
      a(
        5,
        'sample-region',
        'region',
        { 0: 0.5, 2: 1 },
        { label: 'Region', sample: { seconds: 0.6, frequency: 220 } },
      ),
      a(6, 'cv-math', 'scale', { 0: 2, 1: 600 }, { label: 'Position × 600' }),
      a(7, 'cv-math', 'offset', { 0: 0, 1: 200 }, { label: '+ 200 Hz' }),
      a(8, 'oscillator', 'sine', { 0: 0, 1: 200, 2: 0.4 }, { label: 'Swept sine' }),
      a(9, 'modulated-gain', 'gate', { 0: 0, 1: 1 }, { label: 'Playing gate' }),
      a(10, 'mixer', 'mix', { 0: 0.8 }, { label: 'Mix', config: { inputs: 2 }, expose: [0] }),
    ],
    [
      [4, 'out', 5, 'midi'],
      [5, 'position', 6, 'a'],
      [6, 'out', 7, 'a'],
      [7, 'out', 8, 'frequency'],
      [5, 'playing', 9, 'cv'],
      [8, 'out', 9, 'audio'],
      [5, 'out', 10, 'in-1'],
      [9, 'out', 10, 'in-2'],
      [10, 'out', 3, 'in'],
    ],
  ),
  program(
    'sample-instrument',
    'Sample instrument',
    'A generated tone as PCM, played as a key-tracked sample instrument from the keyboard.',
    [
      a(4, 'midi-input', 'keys', {}, { label: 'Keys' }),
      a(
        5,
        'sample-instrument',
        'sampler',
        { 0: 57 },
        { label: 'Instrument', sample: { seconds: 0.6, frequency: 220 } },
      ),
    ],
    [
      [4, 'out', 5, 'midi'],
      [5, 'out', 3, 'in'],
    ],
  ),
  program(
    'forward-commit',
    'Forward commit scheduler',
    'Arm commits a bar count at the tempo; when the time elapses the scheduler fires a commit into a loop layer. Record mode and tempo inference sit alongside.',
    [
      tone('oscillator', { label: 'Tone' }),
      a(5, 'lfo', 'pattern', { 0: 2, 1: 2 }, { label: 'Pattern' }),
      a(6, 'modulated-gain', 'chop', { 0: 0, 1: 1 }, { label: 'Chop', expose: [] }),
      a(
        7,
        'control-value',
        'arm',
        { 0: 0 },
        { label: 'Scheduler', ranges: { 0: { min: 0, max: 8, label: 'Arm bars' } } },
      ),
      a(
        8,
        'control-value',
        'clear',
        { 0: 0 },
        {
          label: 'Scheduler',
          ranges: { 0: { min: 0, max: 1, label: 'Clear', choices: ['Idle', 'Clear'] } },
        },
      ),
      a(9, 'forward-commit-scheduler', 'scheduler', { 0: 120 }, { label: 'Scheduler' }),
      a(10, 'loop-layer', 'loop', { 0: 120 }, { label: 'Loop', args: [30] }),
      a(11, 'record-mode-policy', 'mode', { 0: 0 }, { label: 'Record mode' }),
      a(12, 'tempo-inference', 'tempo', { 0: 120 }, { label: 'Tempo inference' }),
      a(13, 'sum2', 'mix', { 0: 1, 1: 1 }, { label: 'Mix' }),
    ],
    [
      [4, 'out', 6, 'audio'],
      [5, 'uni', 6, 'cv'],
      [6, 'out', 10, 'audio'],
      [7, 'out', 9, 'arm'],
      [8, 'out', 9, 'clear'],
      [9, 'fire', 10, 'commit'],
      [9, 'fire', 12, 'take'],
      [11, 'tempo', 10, 'play'],
      [6, 'out', 13, 'a'],
      [10, 'out', 13, 'b'],
      [13, 'out', 3, 'in'],
    ],
  ),
]);
export function getProgram(id) {
  const value = programs.find((entry) => entry.id === id);
  if (!value) throw Error(`Unknown live primitive program: ${id}`);
  return value;
}
