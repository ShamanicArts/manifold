// @ts-self-types="./reflection.d.ts"
// Authoritative versioned reflection snapshot for Manifold primitives, config-dependent
// arity/bounds resolution, Device/poly host I/O contracts, and present() UI widget contracts.
// Pure ESM with zero Node-only dependencies (works in Node, browsers, and PsychoScript).
import {
  GraphWorkspace,
  getPrimitive,
  listPrimitives as listAllPrimitives,
} from './graph-workspace.js';
import { listCustomNodes } from './custom-nodes.js';
import { PARAMETER_ALIASES } from './device-instances.js';

export const REFLECTION_SCHEMA_VERSION = 1;

const BOUNDARY_TYPES = new Set(['input.raw', 'input.sidechain', 'midi-input', 'output']);
const toExportName = (type) => type.replace(/[.-]([a-z])/g, (_, letter) => letter.toUpperCase());

export const PRIMITIVE_ALIASES = Object.freeze({
  lowPassFilter: 'svf',
  sawOscillator: 'oscillator',
  sineOscillator: 'oscillator',
});

/** Verified `meter(band)` telemetry contracts across core and official pack nodes. */
export const NODE_METERS = Object.freeze({
  'audio-tap': Object.freeze([
    '0: rmsL (linear)',
    '1: rmsR (linear)',
    '2: peakL (linear)',
    '3: peakR (linear)',
    '4: correlation (-1..+1)',
  ]),
  compressor: Object.freeze(['0: gainReductionDb (dB, <= 0)']),
  limiter: Object.freeze(['0: gainReductionDb (dB, <= 0)']),
  'noise-gate': Object.freeze(['0: gainReductionDb (dB, <= 0)']),
  'transient-shaper': Object.freeze(['0: envelopeDelta (-1..+1)']),
  'stereo-widener': Object.freeze(['0: correlation (-1..+1)']),
  'multiband-dynamics': Object.freeze(['0: lowGrDb (dB)', '1: midGrDb (dB)', '2: highGrDb (dB)']),
  mseg: Object.freeze(['0: phase (0..1)', '1: out (0..1 or -1..+1 when bipolar)']),
  'mod-matrix': Object.freeze([
    '0..7: effSrc[0..7] (post-xmod source)',
    '8..23: out[0..15] (final target output)',
  ]),
  'channel-strip': Object.freeze([
    '0: peakL',
    '1: peakR',
    '2: rmsL',
    '3: rmsR',
    '4: clipped (0|1)',
  ]),
  'bus-mixer': Object.freeze(['0: peakL', '1: peakR', '2: rmsL', '3: rmsR']),
  'loudness-meter': Object.freeze([
    '0: momentaryLufs',
    '1: shortTermLufs',
    '2: integratedLufs',
    '3: truePeakDbtp',
    '4: correlation (-1..+1)',
    '5: peakL',
    '6: peakR',
    '7: crestDb',
  ]),
  'clip-player': Object.freeze(['0: playheadNorm (0..1)', '1: playing (0|1)', '2: peak']),
  'sample-region': Object.freeze(['0: playheadNorm (0..1)', '1: playing (0|1)']),
  'sample-instrument': Object.freeze(['0: activeVoices', '1..N: voicePlayheadNorm (-1 when idle)']),
  'sample-slicer': Object.freeze([
    '0: playheadNorm (0..1)',
    '1: activeSlice (-1 when idle)',
    '2: activeVoices',
    '3: peak',
  ]),
  'loop-layer': Object.freeze([
    '0: positionSamples',
    '1: bars',
    '2: playing (0|1)',
    '3: lengthSamples',
    '4: pending',
  ]),
  'fft-spectrum': Object.freeze(['0..63: bandMagnitude (log-spaced)', '64: peakHz']),
  'spectrum-analyzer': Object.freeze(['0..N: bandMagnitude (dB/norm)']),
  eq8: Object.freeze(['0..63: magnitudeResponseDb (20 Hz..20 kHz log-spaced)']),
  'pitch-detector': Object.freeze([
    '0: freqHz',
    '1: midiNote',
    '2: confidence (0..1)',
    '3: voicedGate (0|1)',
  ]),
  'stream-player': Object.freeze(['0: peak', '1: playheadNorm (0..1)', '2: underruns']),
  'stream-recorder': Object.freeze(['0: peak', '1: recording (0|1)', '2: overruns']),
});

/** Config-dependent port arity and prepared parameter bound rules. */
const CONFIG_RULES = Object.freeze({
  mixer: Object.freeze({
    kind: 'dynamic-arity',
    configKey: 'inputs',
    inputs: 'in-1..in-N (audio)',
    parameters:
      'masterLevel (#0), input1Gain..inputNGain (#1..N), input1Pan..inputNPan (#33..32+N)',
  }),
  'voice-allocator': Object.freeze({
    kind: 'dynamic-arity',
    configKey: 'voices',
    inputs: 'midi (midi), level-1..level-N (control)',
    outputs: 'gate-k, note-k, pitch-k, velocity-k, pressure-k, slide-k (control, k=1..N)',
  }),
  allpass: Object.freeze({
    kind: 'prepared-max-bound',
    configKey: 'maxDelayMs',
    affectedParameters: Object.freeze(['delayMs']),
    minFloor: 0,
  }),
  comb: Object.freeze({
    kind: 'prepared-max-bound',
    configKey: 'maxDelayMs',
    affectedParameters: Object.freeze(['delayMs']),
    minFloor: 0,
  }),
  'delay-tap': Object.freeze({
    kind: 'prepared-max-bound',
    configKey: 'maxDelayMs',
    affectedParameters: Object.freeze(['delayMs']),
    minFloor: 0,
  }),
  'mod-delay': Object.freeze({
    kind: 'prepared-max-bound',
    configKey: 'maxDelayMs',
    affectedParameters: Object.freeze(['timeLeftMs', 'timeRightMs']),
    minFloor: 50,
  }),
});

/** Canonical Device, poly(), and control authoring contracts. */
const DEVICE_CONTRACTS = Object.freeze({
  factories: Object.freeze({
    createDevice: Object.freeze({ inputs: Object.freeze([]), outputs: Object.freeze([]) }),
    createEffect: Object.freeze({
      inputs: Object.freeze([Object.freeze({ name: 'audio', signal: 'audio', channels: 2 })]),
      outputs: Object.freeze([Object.freeze({ name: 'audio', signal: 'audio', channels: 2 })]),
    }),
    createInstrument: Object.freeze({
      inputs: Object.freeze([Object.freeze({ name: 'midi', signal: 'midi' })]),
      outputs: Object.freeze([Object.freeze({ name: 'audio', signal: 'audio', channels: 2 })]),
    }),
  }),
  poly: Object.freeze({
    inputs: Object.freeze([Object.freeze({ name: 'midi', signal: 'midi' })]),
    defaultOutputs: Object.freeze([Object.freeze({ name: 'audio', signal: 'audio', channels: 2 })]),
    voiceInputs: Object.freeze([
      Object.freeze({ name: 'gate', signal: 'control' }),
      Object.freeze({ name: 'note', signal: 'control' }),
      Object.freeze({ name: 'pitch', signal: 'control' }),
      Object.freeze({ name: 'velocity', signal: 'control' }),
      Object.freeze({ name: 'pressure', signal: 'control' }),
      Object.freeze({ name: 'slide', signal: 'control' }),
    ]),
    externalInputSignals: Object.freeze(['control', 'audio', 'partials']),
    voiceCountRange: Object.freeze({ min: 1, max: 16 }),
    outputBusRange: Object.freeze({ min: 1, max: 16 }),
    voiceMethods: Object.freeze([
      'add',
      'connect',
      'chain',
      'mix',
      'wetDry',
      'modulate',
      'level',
      'expose',
      'modSource',
    ]),
    voiceProperties: Object.freeze(['index', 'number', 'voices', 'inputs', 'outputs']),
    options: Object.freeze([
      'gain',
      'bendRange',
      'mpeMode',
      'mpeBendRange',
      'voiceMode',
      'inputs',
      'outputs',
    ]),
  }),
  controlWidgets: Object.freeze([
    'slider',
    'knob',
    'fader',
    'toggle',
    'segmented',
    'numberbox',
    'dropdown',
  ]),
  controlScales: Object.freeze(['linear', 'log', 'exp']),
  controlOptions: Object.freeze([
    'label',
    'description',
    'valueFormatter',
    'min',
    'max',
    'default',
    'unit',
    'group',
    'style',
    'scale',
    'widget',
    'palette',
  ]),
  signals: Object.freeze(['audio', 'control', 'midi', 'partials', 'ambisonics']),
});

const freezeField = (field) =>
  Object.freeze({
    ...field,
    ...(field.itemFields
      ? { itemFields: Object.freeze(field.itemFields.map((sub) => freezeField(sub))) }
      : {}),
  });

const widget = (name, category, signature, args, extra = {}) =>
  Object.freeze({
    name,
    category,
    signature,
    args: Object.freeze(args.map((a) => freezeField(a))),
    ...(extra.overloads
      ? {
          overloads: Object.freeze(
            extra.overloads.map((ov) => Object.freeze(ov.map((a) => freezeField(a)))),
          ),
        }
      : {}),
    ...(extra.optionFields
      ? { optionFields: Object.freeze(extra.optionFields.map((f) => freezeField(f))) }
      : {}),
  });

const CONTROL_WIDGET_OPTIONS = Object.freeze([
  { name: 'label', kind: 'string', required: false },
  { name: 'min', kind: 'number', required: false },
  { name: 'max', kind: 'number', required: false },
  { name: 'unit', kind: 'string', required: false },
  { name: 'group', kind: 'string', required: false },
  { name: 'scale', kind: 'enum', values: ['linear', 'log', 'exp'], required: false },
  { name: 'palette', kind: 'string', required: false },
  { name: 'style', kind: 'object', required: false },
]);

/** Canonical contract for every method exposed on `present((ui, live) => ...)`'s `ui` surface. */
export const PRESENT_WIDGET_CONTRACTS = Object.freeze([
  // Layout containers
  widget(
    'group',
    'layout',
    'ui.group(label, buildFn, options?)',
    [
      { name: 'label', type: 'string', kind: 'string', required: true },
      { name: 'buildFn', type: '(ui) => void', kind: 'callback', required: true },
      { name: 'options', type: 'object', kind: 'object', required: false },
    ],
    {
      optionFields: [
        { name: 'id', kind: 'string', required: false },
        { name: 'columns', kind: 'number', required: false },
        { name: 'palette', kind: 'string', required: false },
      ],
    },
  ),
  widget(
    'row',
    'layout',
    'ui.row(buildFn, options?)',
    [
      { name: 'buildFn', type: '(ui) => void', kind: 'callback', required: true },
      { name: 'options', type: 'object', kind: 'object', required: false },
    ],
    {
      optionFields: [
        { name: 'id', kind: 'string', required: false },
        { name: 'gap', kind: 'number', required: false },
        { name: 'wrap', kind: 'boolean', required: false },
      ],
    },
  ),
  widget(
    'column',
    'layout',
    'ui.column(buildFn, options?)',
    [
      { name: 'buildFn', type: '(ui) => void', kind: 'callback', required: true },
      { name: 'options', type: 'object', kind: 'object', required: false },
    ],
    {
      optionFields: [
        { name: 'id', kind: 'string', required: false },
        { name: 'gap', kind: 'number', required: false },
      ],
    },
  ),
  widget(
    'grid',
    'layout',
    'ui.grid(buildFn, options?)',
    [
      { name: 'buildFn', type: '(ui) => void', kind: 'callback', required: true },
      { name: 'options', type: 'object', kind: 'object', required: false },
    ],
    {
      optionFields: [
        { name: 'id', kind: 'string', required: false },
        { name: 'columns', kind: 'number', required: false },
        { name: 'gap', kind: 'number', required: false },
      ],
    },
  ),
  widget(
    'tabs',
    'layout',
    'ui.tabs(tabSpecs, options?)',
    [
      {
        name: 'tabSpecs',
        type: 'Array<{ id?, label, build: (ui) => void }>',
        kind: 'array',
        required: true,
        itemFields: [
          { name: 'id', kind: 'string', required: false },
          { name: 'label', kind: 'string', required: true },
          { name: 'build', kind: 'callback', required: true },
        ],
      },
      { name: 'options', type: 'object', kind: 'object', required: false },
    ],
    {
      optionFields: [
        { name: 'id', kind: 'string', required: false },
        { name: 'activeTab', kind: 'string', required: false },
      ],
    },
  ),
  widget(
    'scrollRegion',
    'layout',
    'ui.scrollRegion(buildFn, options?)',
    [
      { name: 'buildFn', type: '(ui) => void', kind: 'callback', required: true },
      { name: 'options', type: 'object', kind: 'object', required: false },
    ],
    {
      optionFields: [
        { name: 'id', kind: 'string', required: false },
        { name: 'maxHeight', kind: 'number', required: false },
      ],
    },
  ),

  // Value controls
  widget(
    'control',
    'control',
    'ui.control(controlRef, options?)',
    [
      { name: 'controlRef', type: 'DeviceControl | string', kind: 'controlRef', required: true },
      { name: 'options', type: 'object', kind: 'object', required: false },
    ],
    { optionFields: CONTROL_WIDGET_OPTIONS },
  ),
  widget(
    'slider',
    'control',
    'ui.slider(controlRef, options?)',
    [
      { name: 'controlRef', type: 'DeviceControl | string', kind: 'controlRef', required: true },
      { name: 'options', type: 'object', kind: 'object', required: false },
    ],
    { optionFields: CONTROL_WIDGET_OPTIONS },
  ),
  widget(
    'knob',
    'control',
    'ui.knob(controlRef, options?)',
    [
      { name: 'controlRef', type: 'DeviceControl | string', kind: 'controlRef', required: true },
      { name: 'options', type: 'object', kind: 'object', required: false },
    ],
    { optionFields: CONTROL_WIDGET_OPTIONS },
  ),
  widget(
    'encoder',
    'control',
    'ui.encoder(controlRef, options?)',
    [
      { name: 'controlRef', type: 'DeviceControl | string', kind: 'controlRef', required: true },
      { name: 'options', type: 'object', kind: 'object', required: false },
    ],
    { optionFields: CONTROL_WIDGET_OPTIONS },
  ),
  widget(
    'fader',
    'control',
    'ui.fader(controlRef, options?)',
    [
      { name: 'controlRef', type: 'DeviceControl | string', kind: 'controlRef', required: true },
      { name: 'options', type: 'object', kind: 'object', required: false },
    ],
    { optionFields: CONTROL_WIDGET_OPTIONS },
  ),
  widget(
    'toggle',
    'control',
    'ui.toggle(controlRef, options?)',
    [
      { name: 'controlRef', type: 'DeviceControl | string', kind: 'controlRef', required: true },
      { name: 'options', type: 'object', kind: 'object', required: false },
    ],
    { optionFields: CONTROL_WIDGET_OPTIONS },
  ),
  widget(
    'segmented',
    'control',
    'ui.segmented(controlRef, options?)',
    [
      { name: 'controlRef', type: 'DeviceControl | string', kind: 'controlRef', required: true },
      { name: 'options', type: 'object', kind: 'object', required: false },
    ],
    { optionFields: CONTROL_WIDGET_OPTIONS },
  ),
  widget(
    'numberbox',
    'control',
    'ui.numberbox(controlRef, options?)',
    [
      { name: 'controlRef', type: 'DeviceControl | string', kind: 'controlRef', required: true },
      { name: 'options', type: 'object', kind: 'object', required: false },
    ],
    { optionFields: CONTROL_WIDGET_OPTIONS },
  ),
  widget(
    'dropdown',
    'control',
    'ui.dropdown(controlRef, options?)',
    [
      { name: 'controlRef', type: 'DeviceControl | string', kind: 'controlRef', required: true },
      { name: 'options', type: 'object', kind: 'object', required: false },
    ],
    { optionFields: CONTROL_WIDGET_OPTIONS },
  ),
  widget(
    'valueCell',
    'control',
    'ui.valueCell(controlRef, options?)',
    [
      { name: 'controlRef', type: 'DeviceControl | string', kind: 'controlRef', required: true },
      { name: 'options', type: 'object', kind: 'object', required: false },
    ],
    { optionFields: CONTROL_WIDGET_OPTIONS },
  ),
  widget(
    'stepSelector',
    'control',
    'ui.stepSelector(controlRef, options?)',
    [
      { name: 'controlRef', type: 'DeviceControl | string', kind: 'controlRef', required: true },
      { name: 'options', type: 'object', kind: 'object', required: false },
    ],
    { optionFields: CONTROL_WIDGET_OPTIONS },
  ),
  widget(
    'readoutField',
    'control',
    'ui.readoutField(controlRef, options?)',
    [
      { name: 'controlRef', type: 'DeviceControl | string', kind: 'controlRef', required: true },
      { name: 'options', type: 'object', kind: 'object', required: false },
    ],
    { optionFields: CONTROL_WIDGET_OPTIONS },
  ),
  widget(
    'xypad',
    'control',
    'ui.xypad(xControl, yControl, options?)',
    [
      { name: 'xControl', type: 'DeviceControl | string', kind: 'controlRef', required: true },
      { name: 'yControl', type: 'DeviceControl | string', kind: 'controlRef', required: true },
      { name: 'options', type: 'object', kind: 'object', required: false },
    ],
    {
      optionFields: [
        { name: 'id', kind: 'string', required: false },
        { name: 'label', kind: 'string', required: false },
        { name: 'xLabel', kind: 'string', required: false },
        { name: 'yLabel', kind: 'string', required: false },
        { name: 'height', kind: 'number', required: false },
      ],
    },
  ),
  widget(
    'button',
    'control',
    'ui.button(options?)',
    [
      {
        name: 'options',
        type: '{ label?, control?, path?, markDrawn? }',
        kind: 'object',
        required: false,
      },
    ],
    {
      optionFields: [
        { name: 'id', kind: 'string', required: false },
        { name: 'label', kind: 'string', required: false },
        { name: 'control', kind: 'controlRef', required: false },
        { name: 'path', kind: 'string', required: false },
        { name: 'markDrawn', kind: 'boolean', required: false },
      ],
    },
  ),
  widget(
    'label',
    'control',
    'ui.label(text, options?)',
    [
      { name: 'text', type: 'string', kind: 'string', required: true },
      {
        name: 'options',
        type: '{ id?, group?, fontSize?, style? }',
        kind: 'object',
        required: false,
      },
    ],
    {
      optionFields: [
        { name: 'id', kind: 'string', required: false },
        { name: 'group', kind: 'string', required: false },
        { name: 'fontSize', kind: 'number', required: false },
        { name: 'style', kind: 'object', required: false },
      ],
    },
  ),

  // DSP / playable / telemetry widgets
  widget(
    'adsr',
    'dsp',
    'ui.adsr(attackOrOpts, decay?, sustain?, release?, options?)',
    [
      {
        name: 'attackOrOpts',
        type: 'DeviceControl | { attack, decay, sustain, release, ... }',
        kind: 'controlRef|object',
        required: true,
      },
      { name: 'decay', type: 'DeviceControl | string', kind: 'controlRef', required: false },
      { name: 'sustain', type: 'DeviceControl | string', kind: 'controlRef', required: false },
      { name: 'release', type: 'DeviceControl | string', kind: 'controlRef', required: false },
      { name: 'options', type: 'object', kind: 'object', required: false },
    ],
    {
      overloads: [
        [
          { name: 'attack', kind: 'controlRef', required: true },
          { name: 'decay', kind: 'controlRef', required: true },
          { name: 'sustain', kind: 'controlRef', required: true },
          { name: 'release', kind: 'controlRef', required: true },
          { name: 'options', kind: 'object', required: false },
        ],
        [{ name: 'options', kind: 'object', required: true }],
      ],
      optionFields: [
        { name: 'attack', kind: 'controlRef', required: false },
        { name: 'decay', kind: 'controlRef', required: false },
        { name: 'sustain', kind: 'controlRef', required: false },
        { name: 'release', kind: 'controlRef', required: false },
        { name: 'label', kind: 'string', required: false },
        { name: 'height', kind: 'number', required: false },
      ],
    },
  ),
  widget(
    'eq',
    'dsp',
    'ui.eq(options?)',
    [
      {
        name: 'options',
        type: '{ bands: Array<{ id?, label?, bandType?, freq, gain?, q?, type?, enabled? }> }',
        kind: 'object',
        required: false,
      },
    ],
    {
      optionFields: [
        {
          name: 'bands',
          kind: 'array',
          required: true,
          itemFields: [
            { name: 'id', kind: 'string', required: false },
            { name: 'label', kind: 'string', required: false },
            { name: 'bandType', kind: 'string', required: false },
            { name: 'palette', kind: 'string', required: false },
            { name: 'freq', kind: 'controlRef', required: true },
            { name: 'gain', kind: 'controlRef', required: false },
            { name: 'q', kind: 'controlRef', required: false },
            { name: 'type', kind: 'controlRef', required: false },
            { name: 'enabled', kind: 'controlRef', required: false },
          ],
        },
        { name: 'height', kind: 'number', required: false },
      ],
    },
  ),
  widget(
    'spatialPanner',
    'dsp',
    'ui.spatialPanner(options?)',
    [
      {
        name: 'options',
        type: '{ azimuth?, elevation?, distance?, spread? }',
        kind: 'object',
        required: false,
      },
    ],
    {
      optionFields: [
        { name: 'azimuth', kind: 'controlRef', required: false },
        { name: 'elevation', kind: 'controlRef', required: false },
        { name: 'distance', kind: 'controlRef', required: false },
        { name: 'spread', kind: 'controlRef', required: false },
      ],
    },
  ),
  widget(
    'stepGrid',
    'dsp',
    'ui.stepGrid(options?)',
    [{ name: 'options', type: '{ controls?, steps?, ... }', kind: 'object', required: false }],
    {
      optionFields: [
        { name: 'controls', kind: 'array', required: false },
        { name: 'steps', kind: 'number', required: false },
        { name: 'label', kind: 'string', required: false },
      ],
    },
  ),
  widget(
    'curve',
    'dsp',
    'ui.curve(options?)',
    [
      {
        name: 'options',
        type: '{ drive?, symmetry?, markDrawn?, ... }',
        kind: 'object',
        required: false,
      },
    ],
    {
      optionFields: [
        { name: 'drive', kind: 'controlRef', required: false },
        { name: 'symmetry', kind: 'controlRef', required: false },
        { name: 'markDrawn', kind: 'boolean', required: false },
      ],
    },
  ),
  widget(
    'canvas',
    'dsp',
    'ui.canvas(options?)',
    [
      {
        name: 'options',
        type: '{ commands, width?, height?, ... }',
        kind: 'object',
        required: false,
      },
    ],
    {
      optionFields: [
        { name: 'commands', kind: 'array', required: true },
        { name: 'width', kind: 'number', required: false },
        { name: 'height', kind: 'number', required: false },
      ],
    },
  ),
  widget('webSlot', 'dsp', 'ui.webSlot(options?)', [
    { name: 'options', type: 'object', kind: 'object', required: false },
  ]),
  widget(
    'keyboard',
    'dsp',
    'ui.keyboard(options?)',
    [
      {
        name: 'options',
        type: '{ octaves?, startOctave?, scale?, ... }',
        kind: 'object',
        required: false,
      },
    ],
    {
      optionFields: [
        { name: 'octaves', kind: 'number', required: false },
        { name: 'startOctave', kind: 'number', required: false },
        { name: 'scale', kind: 'string', required: false },
      ],
    },
  ),
  widget('filterResponse', 'dsp', 'ui.filterResponse(id?)', [
    { name: 'id', type: 'string', kind: 'string', required: false },
  ]),
  widget(
    'wavetable',
    'dsp',
    'ui.wavetable(options?)',
    [
      {
        name: 'options',
        type: '{ morph?, table?, warp?, markDrawn?, ... }',
        kind: 'object',
        required: false,
      },
    ],
    {
      optionFields: [
        { name: 'morph', kind: 'controlRef', required: false },
        { name: 'table', kind: 'controlRef', required: false },
        { name: 'warp', kind: 'controlRef', required: false },
        { name: 'markDrawn', kind: 'boolean', required: false },
      ],
    },
  ),
  widget(
    'timeline',
    'dsp',
    'ui.timeline(options?)',
    [{ name: 'options', type: '{ seek?, tracks?, ... }', kind: 'object', required: false }],
    {
      optionFields: [
        { name: 'seek', kind: 'controlRef', required: false },
        {
          name: 'tracks',
          kind: 'array',
          required: false,
          itemFields: [
            { name: 'name', kind: 'string', required: false },
            { name: 'mute', kind: 'controlRef', required: false },
            { name: 'arm', kind: 'controlRef', required: false },
          ],
        },
      ],
    },
  ),
  widget(
    'waveform',
    'dsp',
    'ui.waveform(options?)',
    [{ name: 'options', type: '{ seek?, ... }', kind: 'object', required: false }],
    {
      optionFields: [{ name: 'seek', kind: 'controlRef', required: false }],
    },
  ),
  widget(
    'euclidean',
    'dsp',
    'ui.euclidean(options?)',
    [
      {
        name: 'options',
        type: '{ steps?, pulses?, rotation?, markDrawn?, ... }',
        kind: 'object',
        required: false,
      },
    ],
    {
      optionFields: [
        { name: 'steps', kind: 'controlRef|number', required: false },
        { name: 'pulses', kind: 'controlRef|number', required: false },
        { name: 'rotation', kind: 'controlRef|number', required: false },
        { name: 'markDrawn', kind: 'boolean', required: false },
      ],
    },
  ),
  widget(
    'granular',
    'dsp',
    'ui.granular(options?)',
    [
      {
        name: 'options',
        type: '{ position?, spray?, size?, regionStart?, regionEnd?, markDrawn?, ... }',
        kind: 'object',
        required: false,
      },
    ],
    {
      optionFields: [
        { name: 'position', kind: 'controlRef', required: false },
        { name: 'spray', kind: 'controlRef', required: false },
        { name: 'size', kind: 'controlRef', required: false },
        { name: 'regionStart', kind: 'controlRef', required: false },
        { name: 'regionEnd', kind: 'controlRef', required: false },
        { name: 'markDrawn', kind: 'boolean', required: false },
      ],
    },
  ),
  widget(
    'dynamicsHistory',
    'dsp',
    'ui.dynamicsHistory(options?)',
    [
      {
        name: 'options',
        type: '{ threshold?, ratio?, makeup?, ... }',
        kind: 'object',
        required: false,
      },
    ],
    {
      optionFields: [
        { name: 'threshold', kind: 'controlRef', required: false },
        { name: 'ratio', kind: 'controlRef', required: false },
        { name: 'makeup', kind: 'controlRef', required: false },
      ],
    },
  ),

  // Telemetry widgets
  widget('scope', 'telemetry', 'ui.scope(options?)', [
    { name: 'options', type: 'object', kind: 'object', required: false },
  ]),
  widget('spectrum', 'telemetry', 'ui.spectrum(options?)', [
    { name: 'options', type: 'object', kind: 'object', required: false },
  ]),
  widget('vectorscope', 'telemetry', 'ui.vectorscope(options?)', [
    { name: 'options', type: 'object', kind: 'object', required: false },
  ]),
  widget('loudness', 'telemetry', 'ui.loudness(options?)', [
    { name: 'options', type: 'object', kind: 'object', required: false },
  ]),
  widget(
    'meter',
    'telemetry',
    'ui.meter(options?)',
    [{ name: 'options', type: '{ control?, path?, ... }', kind: 'object', required: false }],
    {
      optionFields: [
        { name: 'control', kind: 'controlRef', required: false },
        { name: 'path', kind: 'string', required: false },
        { name: 'label', kind: 'string', required: false },
      ],
    },
  ),
  widget('qualityBadge', 'telemetry', 'ui.qualityBadge(options?)', [
    { name: 'options', type: 'object', kind: 'object', required: false },
  ]),
  widget('networkStatus', 'telemetry', 'ui.networkStatus(options?)', [
    { name: 'options', type: 'object', kind: 'object', required: false },
  ]),

  // Composed House widgets
  widget('chordPads', 'composed', 'ui.chordPads(options?)', [
    { name: 'options', type: 'object', kind: 'object', required: false },
  ]),
  widget('performanceDeck', 'composed', 'ui.performanceDeck(options?)', [
    { name: 'options', type: 'object', kind: 'object', required: false },
  ]),
  widget('channelStrip', 'composed', 'ui.channelStrip(options?)', [
    { name: 'options', type: 'object', kind: 'object', required: false },
  ]),
  widget('transportBar', 'composed', 'ui.transportBar(options?)', [
    { name: 'options', type: 'object', kind: 'object', required: false },
  ]),
  widget('macroBar', 'composed', 'ui.macroBar(controls, options?)', [
    {
      name: 'controls',
      type: 'readonly (DeviceControl | string)[]',
      kind: 'array',
      required: true,
    },
    { name: 'options', type: 'object', kind: 'object', required: false },
  ]),
  widget('drumPads', 'composed', 'ui.drumPads(pads, options?)', [
    { name: 'pads', type: 'readonly object[]', kind: 'array', required: true },
    { name: 'options', type: 'object', kind: 'object', required: false },
  ]),
  widget('lfoView', 'composed', 'ui.lfoView(options?)', [
    { name: 'options', type: 'object', kind: 'object', required: false },
  ]),
  widget('transferPlot', 'composed', 'ui.transferPlot(options?)', [
    { name: 'options', type: 'object', kind: 'object', required: false },
  ]),
  widget('modMatrix', 'composed', 'ui.modMatrix(rows, options?)', [
    { name: 'rows', type: 'readonly object[]', kind: 'array', required: true },
    { name: 'options', type: 'object', kind: 'object', required: false },
  ]),
  widget('clipLauncher', 'composed', 'ui.clipLauncher(options?)', [
    { name: 'options', type: 'object', kind: 'object', required: false },
  ]),
  widget('harmonicGrid', 'composed', 'ui.harmonicGrid(options?)', [
    { name: 'options', type: 'object', kind: 'object', required: false },
  ]),
  widget('chainRack', 'composed', 'ui.chainRack(modules, options?)', [
    { name: 'modules', type: 'readonly object[]', kind: 'array', required: true },
    { name: 'options', type: 'object', kind: 'object', required: false },
  ]),
  widget('automationCurve', 'composed', 'ui.automationCurve(options?)', [
    { name: 'options', type: 'object', kind: 'object', required: false },
  ]),
]);

// Fast deterministic 128-bit digest (4 independent 32-bit FNV-1a/Murmur-mixed lanes)
// over UTF-16 code units so schemaHash is identical and fast across Node, browsers,
// WebWorkers, and PsychoScript with zero dependencies.
function digest128Hex(str) {
  let h0 = 0x811c9dc5;
  let h1 = 0x9e3779b1;
  let h2 = 0x85ebca77;
  let h3 = 0xc2b2ae3d;
  for (let i = 0; i < str.length; i++) {
    const c = str.charCodeAt(i);
    h0 = Math.imul(h0 ^ c, 0x01000193);
    h1 = Math.imul(h1 ^ (c + i), 0x85ebca6b);
    h2 = Math.imul(h2 ^ ((c << 7) ^ (c >>> 3)), 0xc2b2ae35);
    h3 = Math.imul(h3 ^ (c ^ (h0 >>> 16)), 0x27d4eb2f);
  }
  const fmix = (h) => {
    h ^= h >>> 16;
    h = Math.imul(h, 0x85ebca6b);
    h ^= h >>> 13;
    h = Math.imul(h, 0xc2b2ae35);
    h ^= h >>> 16;
    return h >>> 0;
  };
  return [fmix(h0 ^ h2), fmix(h1 ^ h3), fmix(h2 ^ h1), fmix(h3 ^ h0)]
    .map((v) => v.toString(16).padStart(8, '0'))
    .join('');
}

function serializePrimitive(spec) {
  const meters = NODE_METERS[spec.type] ?? [];
  const configRule = CONFIG_RULES[spec.type] ?? null;
  return Object.freeze({
    type: spec.type,
    exportName: toExportName(spec.type),
    label: spec.label,
    category: spec.category ?? '',
    description: spec.description ?? '',
    inputs: Object.freeze(
      (spec.inputs ?? []).map((port) =>
        Object.freeze({
          index: port.index,
          name: port.name,
          signal: port.signal,
          ...(port.parameter !== undefined && port.parameter !== null
            ? { parameter: port.parameter }
            : {}),
        }),
      ),
    ),
    outputs: Object.freeze(
      (spec.outputs ?? []).map((port) =>
        Object.freeze({
          index: port.index,
          name: port.name,
          signal: port.signal,
        }),
      ),
    ),
    parameters: Object.freeze(
      (spec.parameters ?? []).map((param) =>
        Object.freeze({
          id: param.id,
          ...(param.name !== undefined ? { name: param.name } : {}),
          ...(param.label !== undefined ? { label: param.label } : {}),
          min: param.min,
          max: param.max,
          default: param.default,
          ...(param.discrete ? { discrete: true } : {}),
          ...(Array.isArray(param.choices) ? { choices: Object.freeze([...param.choices]) } : {}),
          ...(Array.isArray(param.choiceValues)
            ? { choiceValues: Object.freeze([...param.choiceValues]) }
            : {}),
          ...(typeof param.unit === 'string' && param.unit ? { unit: param.unit } : {}),
          ...(param.prepared ? { prepared: Object.freeze({ ...param.prepared }) } : {}),
        }),
      ),
    ),
    configuration: Object.freeze(
      Object.fromEntries(
        Object.entries(spec.configuration ?? {}).map(([k, v]) => [k, Object.freeze({ ...v })]),
      ),
    ),
    ...(configRule ? { configRule } : {}),
    meters,
  });
}

function resolveTypeName(typeOrDefinition) {
  if (
    typeOrDefinition &&
    typeof typeOrDefinition === 'object' &&
    typeof typeOrDefinition.type === 'string'
  ) {
    return typeOrDefinition.type;
  }
  if (typeof typeOrDefinition === 'string') {
    const resolved = PRIMITIVE_ALIASES[typeOrDefinition] ?? typeOrDefinition;
    const all = listAllPrimitives();
    const match = all.find((p) => p.type === resolved || toExportName(p.type) === resolved);
    if (match) return match.type;
    throw new RangeError(`Unknown primitive: ${typeOrDefinition}`);
  }
  throw new TypeError(
    'describeConfiguredPrimitive expects a primitive definition, type id, or export name',
  );
}

/**
 * Resolve exact ports, parameters, and prepared bounds for a primitive under a specific
 * constructor `config` (e.g. `mixer` with `{ inputs: 6 }`, `voice-allocator` with `{ voices: 8 }`,
 * or `mod-delay` with `{ maxDelayMs: 500 }`).
 */
export function describeConfiguredPrimitive(typeOrDefinition, config = {}) {
  const type = resolveTypeName(typeOrDefinition);
  const canonical = getPrimitive(type);
  const ws = new GraphWorkspace();
  const handle = ws.add(canonical.type, { id: 4, config: config ?? {} });
  const described = ws.describeNode(handle);
  return Object.freeze({
    ...serializePrimitive({
      ...canonical,
      inputs: described.inputs,
      outputs: described.outputs,
      parameters: described.parameters,
    }),
    config: Object.freeze({ ...(config ?? {}) }),
  });
}

let cachedBuiltinSnapshot = null;

/**
 * Return a deterministic, versioned full reflection snapshot of Manifold's primitives,
 * port/signal/parameter/meter contracts, config-dependent arity rules, Device/poly host I/O
 * contracts, and `present()` UI widget signatures, tagged with a deterministic 128-bit `schemaHash`.
 */
export function getReflectionSnapshot({ includeCustomNodes = true } = {}) {
  const customNodes = includeCustomNodes ? listCustomNodes() : [];
  if (customNodes.length === 0 && cachedBuiltinSnapshot) {
    return cachedBuiltinSnapshot;
  }
  const customTypes = new Set(listCustomNodes().map((n) => n.type));
  const primitives = Object.freeze(
    listAllPrimitives()
      .filter((spec) => !BOUNDARY_TYPES.has(spec.type))
      .filter((spec) => includeCustomNodes || !customTypes.has(spec.type))
      .map(serializePrimitive),
  );
  const payload = {
    schemaVersion: REFLECTION_SCHEMA_VERSION,
    primitives,
    aliases: PRIMITIVE_ALIASES,
    parameterAliases: PARAMETER_ALIASES,
    deviceContracts: DEVICE_CONTRACTS,
    uiWidgets: PRESENT_WIDGET_CONTRACTS,
  };
  const schemaHash = digest128Hex(JSON.stringify(payload));
  const snapshot = Object.freeze({
    schemaVersion: REFLECTION_SCHEMA_VERSION,
    schemaHash,
    primitives,
    aliases: PRIMITIVE_ALIASES,
    parameterAliases: PARAMETER_ALIASES,
    deviceContracts: DEVICE_CONTRACTS,
    uiWidgets: PRESENT_WIDGET_CONTRACTS,
  });
  if (customNodes.length === 0) {
    cachedBuiltinSnapshot = snapshot;
  }
  return snapshot;
}
