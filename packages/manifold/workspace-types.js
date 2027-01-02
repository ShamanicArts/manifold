// @ts-self-types="./workspace-types.d.ts"
// Browser display labels and choices; numeric contracts are generated from Rust.
import { PORT_CATALOG } from './catalog.generated.js';
import { NODE_METADATA } from './node-metadata.js';
import { ADDITIONAL_NODES } from './additional-nodes.js';
import { PARAMETER_NAMES } from './parameter-names.js';
export const VISUAL_NAMES = [
  'CHORUS',
  'PHASER',
  'WAVESHAPER',
  'COMPRESSOR',
  'STEREO WIDENER',
  'FILTER',
  'SVF FILTER',
  'REVERB',
  'STEREO DELAY',
  'MULTITAP',
  'PITCH SHIFT',
  'GRANULATOR',
  'RING MOD',
  'FORMANT',
  'EQ',
  'LIMITER',
  'TRANSIENT',
  'BITCRUSHER',
  'SHIMMER',
  'REVERSE DELAY',
  'STUTTER',
];
const EQ_CURVES = [
  'Bell',
  'Low shelf',
  'High shelf',
  'Low pass',
  'High pass',
  'Notch',
  'Band pass',
  'Tilt shelf',
];
const EQ_PLACEMENTS = ['Stereo', 'Left', 'Right', 'Mid', 'Side'];
const EQ_SLOPES = ['12 dB/oct', '24 dB/oct', '48 dB/oct'];
const EQ_PARAMETERS = Array.from({ length: 8 }, (_, band) => [
  { id: band * 5, label: `Band ${band + 1} on`, choices: ['Off', 'On'] },
  { id: band * 5 + 1, label: `Band ${band + 1} curve`, choices: EQ_CURVES },
  { id: band * 5 + 2, label: `Band ${band + 1} Hz` },
  { id: band * 5 + 3, label: `Band ${band + 1} dB` },
  { id: band * 5 + 4, label: `Band ${band + 1} Q` },
])
  .flat()
  .concat([
    { id: 40, label: 'Output dB' },
    { id: 41, label: 'Mix' },
    ...Array.from({ length: 8 }, (_, band) => ({
      id: 42 + band,
      label: `Band ${band + 1} placement`,
      choices: EQ_PLACEMENTS,
    })),
    ...Array.from({ length: 8 }, (_, band) => ({
      id: 50 + band,
      label: `Band ${band + 1} slope`,
      choices: EQ_SLOPES,
    })),
  ]);
const NODE_PRESENTATION = {
  ...ADDITIONAL_NODES,
  adsr: {
    label: 'ADSR',
    parameters: [
      { id: 0, label: 'Attack' },
      { id: 1, label: 'Decay' },
      { id: 2, label: 'Sustain' },
      { id: 3, label: 'Release' },
      { id: 4, label: 'Gate', choices: ['Off', 'On'] },
      { id: 5, label: 'Retrigger sequence', discrete: true },
    ],
  },
  'input.raw': { label: 'Live input', fixedId: 1 },
  'input.sidechain': { label: 'Sidechain input' },
  output: { label: 'Output', fixedId: 3 },
  gain: { label: 'Gain', parameters: [{ id: 0, name: 'level', label: 'Level' }] },
  'fixed-gain': { label: 'Fixed gain ×4' },
  distortion: {
    label: 'Distortion',
    parameters: [
      { id: 0, label: 'Drive' },
      { id: 1, label: 'Wet mix' },
      { id: 2, label: 'Output' },
    ],
  },
  svf: {
    label: 'SVF filter',
    parameters: [
      { id: 0, label: 'Mode', choices: ['Low pass', 'Band pass', 'High pass', 'Notch'] },
      { id: 1, label: 'Cutoff' },
      { id: 2, label: 'Resonance' },
      { id: 3, label: 'Drive' },
    ],
  },
  'modulated-svf': {
    label: 'CV filter',
    parameters: [
      { id: 0, label: 'Mode', choices: ['Low pass', 'Band pass', 'High pass', 'Notch'] },
      { id: 1, label: 'Cutoff' },
      { id: 2, label: 'Resonance' },
      { id: 3, label: 'CV depth Hz' },
      { id: 4, label: 'Drive' },
    ],
  },
  eq8: { label: 'Eight-band EQ', parameters: EQ_PARAMETERS },
  'wave-shaper': {
    label: 'WaveShaper',
    parameters: [
      {
        id: 0,
        label: 'Curve',
        choices: ['Tanh', 'Asymmetric', 'Arctangent', 'Hard clip', 'Fold', 'Soft clip', 'Diode'],
      },
      { id: 1, label: 'Drive dB' },
      { id: 2, label: 'Output dB' },
      { id: 3, label: 'Pre-filter Hz (0 disables)' },
      { id: 4, label: 'Post-filter Hz (0 disables)' },
      { id: 5, label: 'Bias' },
      { id: 6, label: 'Wet mix' },
    ],
  },
  sum2: { label: 'Audio sum' },
  mixer: {
    label: 'Mixer',
    parameters: [
      { id: 0, label: 'Master level' },
      ...Array.from({ length: 32 }, (_, index) => ({
        id: index + 1,
        label: `Input ${index + 1} gain`,
      })),
      ...Array.from({ length: 32 }, (_, index) => ({
        id: index + 33,
        label: `Input ${index + 1} pan`,
      })),
    ],
  },
  'phase-vocoder': {
    label: 'Phase vocoder',
    parameters: [
      { id: 0, label: 'Mode', choices: ['Bin mapping', 'Stretch then resample'] },
      { id: 1, label: 'Pitch semitones' },
      { id: 2, label: 'Time stretch' },
      { id: 3, label: 'Wet mix' },
      {
        id: 4,
        label: 'FFT order (prepare only)',
        choices: ['512', '1024', '2048', '4096'],
        choiceValues: [9, 10, 11, 12],
      },
      { id: 5, label: 'Formant preserve' },
    ],
  },
  crossfader: {
    label: 'Equal-power crossfader',
    parameters: [
      { id: 0, label: 'Position' },
      { id: 1, label: 'Curve' },
      { id: 2, label: 'Wet mix' },
    ],
  },
  'ring-modulator': {
    label: 'Ring modulator',
    parameters: [
      { id: 0, label: 'Carrier Hz' },
      { id: 1, label: 'Depth' },
      { id: 2, label: 'Wet mix' },
      {
        id: 3,
        label: 'Spread',
        unit: 'deg',
        description: 'Stereo carrier phase offset in degrees (0..180 deg, not normalized 0..1).',
      },
      {
        id: 4,
        label: 'Enabled',
        choices: ['Off', 'On'],
        description:
          'Hard output gate (Off mutes output to 0.0; automate wetMix = 0 for dry bypass).',
      },
    ],
  },
  'audio-fm': {
    label: 'Audio FM',
    parameters: [
      { id: 0, label: 'Amount' },
      { id: 1, label: 'Wet mix' },
    ],
  },
  'audio-sync': {
    label: 'Audio sync',
    parameters: [
      { id: 0, label: 'Hardness' },
      { id: 1, label: 'Wet mix' },
    ],
  },
  'loop-capture': {
    label: 'Loop capture',
    parameters: [
      { id: 0, label: 'Record', choices: ['Stopped', 'Recording'] },
      { id: 1, label: 'Play', choices: ['Off', 'On'] },
      { id: 2, label: 'Overdub', choices: ['Off', 'On'] },
      { id: 3, label: 'Speed' },
      { id: 4, label: 'Reverse', choices: ['Forward', 'Reverse'] },
      { id: 5, label: 'Loop mix' },
      { id: 6, label: 'Overdub level' },
    ],
  },
  'retrospective-capture': { label: 'Retrospective capture' },
  'loop-layer': {
    label: 'Loop layer',
    parameters: [
      { id: 0, label: 'Tempo' },
      { id: 1, label: 'Overdub', choices: ['Off', 'On'] },
      { id: 2, label: 'Overdub length', choices: ['Longer wins', 'Take wins'] },
      { id: 3, label: 'Volume' },
      { id: 4, label: 'Speed' },
      { id: 5, label: 'Direction', choices: ['Forward', 'Reverse'] },
      { id: 6, label: 'Mute', choices: ['Off', 'On'] },
      { id: 7, label: 'Seek' },
      { id: 8, label: 'Overdub feedback' },
      { id: 9, label: 'Launch quantize' },
      { id: 10, label: 'Stretch mode', choices: ['Tape', 'Beats', 'WSOLA'] },
    ],
  },
  'playback-gate': {
    label: 'Playback gate',
    parameters: [{ id: 0, label: 'Mute', choices: ['Off', 'On'] }],
  },
  'transport-state': { label: 'Transport state' },
  'record-state': { label: 'Record state' },
  'record-mode-policy': {
    label: 'Record mode',
    parameters: [
      { id: 0, label: 'Mode', choices: ['First loop', 'Free', 'Traditional', 'Retrospective'] },
    ],
  },
  'musical-quantizer': {
    label: 'Musical quantizer',
    parameters: [
      { id: 0, label: 'Divisions', discrete: true },
      { id: 1, label: 'Tempo' },
    ],
  },
  'tempo-inference': { label: 'Tempo inference', parameters: [{ id: 0, label: 'Target tempo' }] },
  'forward-commit-scheduler': { label: 'Forward commit', parameters: [{ id: 0, label: 'Tempo' }] },
  'control-value': { label: 'Control value', parameters: [{ id: 0, label: 'Value' }] },
  'mid-side': {
    label: 'Mid/side',
    parameters: [
      { id: 0, label: 'Mode', choices: ['Encode', 'Decode'] },
      { id: 1, label: 'Width' },
    ],
  },
  'cv-math': {
    label: 'CV math',
    parameters: [
      {
        id: 0,
        label: 'Operation',
        choices: [
          'Add',
          'Subtract',
          'Multiply',
          'Divide',
          'Minimum',
          'Maximum',
          'Average',
          'Modulo',
        ],
      },
      { id: 1, label: 'Constant' },
    ],
  },
  'cv-curve': {
    label: 'CV curve',
    parameters: [
      {
        id: 0,
        label: 'Shape',
        choices: ['Linear', 'Exponential', 'Logarithmic', 'S-curve', 'Inverted'],
      },
      { id: 1, label: 'Amount' },
    ],
  },
  'cv-select': {
    label: 'CV select',
    parameters: [
      {
        id: 0,
        label: 'Select',
        choices: ['In 1', 'In 2', 'In 3', 'In 4', 'In 5', 'In 6', 'In 7', 'In 8'],
      },
    ],
  },
  'audio-switch': {
    label: 'Audio switch',
    parameters: [{ id: 0, label: 'Select', choices: ['In 1', 'In 2'] }],
  },
  'midi-switch': {
    label: 'MIDI switch',
    parameters: [{ id: 0, label: 'Select', choices: ['In 1', 'In 2'] }],
  },
  'midi-output': {
    label: 'MIDI output',
    parameters: [],
  },
  'midi-merge': {
    label: 'MIDI merge',
    parameters: [],
  },
  'midi-channel-split': {
    label: 'MIDI channel split',
    parameters: [{ id: 0, label: 'Channel', discrete: true }],
  },
  'midi-note-split': {
    label: 'MIDI note split',
    parameters: [{ id: 0, label: 'Split note', discrete: true }],
  },
  'feedback-zone': {
    label: 'Feedback zone',
    parameters: [
      { id: 0, label: 'Delay samples' },
      { id: 1, label: 'Feedback' },
      { id: 2, label: 'Damping Hz' },
      { id: 3, label: 'Drive' },
      { id: 4, label: 'Mix' },
      { id: 5, label: 'Invert', choices: ['Normal', 'Inverted'] },
    ],
  },
  'cv-convert': {
    label: 'CV convert',
    parameters: [
      {
        id: 0,
        label: 'Mode',
        choices: [
          'dB to linear',
          'Linear to dB',
          'MIDI note to Hz',
          'Hz to MIDI note',
          'Semitones to ratio',
          'Ratio to semitones',
          'ms to Hz',
          'Hz to ms',
          'Bipolar to unipolar',
          'Unipolar to bipolar',
        ],
      },
    ],
  },
  clock: {
    label: 'Clock',
    parameters: [
      { id: 0, label: 'Tempo' },
      {
        id: 1,
        label: 'Division',
        choices: [
          'Bar',
          'Half',
          'Quarter',
          'Eighth',
          'Sixteenth',
          'Thirty-second',
          'Quarter triplet',
          'Eighth triplet',
          'Sixteenth triplet',
          'Dotted eighth',
        ],
      },
      { id: 2, label: 'Run', choices: ['Stopped', 'Running'] },
      { id: 3, label: 'Pulse width' },
      { id: 4, label: 'Swing' },
      { id: 5, label: 'Host sync', choices: ['Free', 'Host'] },
    ],
  },
  ramp: {
    label: 'Ramp',
    parameters: [
      { id: 0, label: 'Duration' },
      { id: 1, label: 'Mode', choices: ['One-shot', 'Loop', 'Free-running'] },
    ],
  },
  'edge-detector': {
    label: 'Edge detector',
    parameters: [
      { id: 0, label: 'Threshold' },
      { id: 1, label: 'Hold' },
    ],
  },
  'signal-analysis': {
    label: 'Signal analysis',
    parameters: [
      { id: 0, label: 'RMS window' },
      { id: 1, label: 'Peak release' },
      { id: 2, label: 'Min pitch' },
      { id: 3, label: 'Max pitch' },
    ],
  },
  comb: {
    label: 'Comb',
    parameters: [
      { id: 0, label: 'Delay' },
      { id: 1, label: 'Gain' },
      { id: 2, label: 'Feedforward' },
      { id: 3, label: 'Feedback' },
    ],
  },
  allpass: {
    label: 'Allpass',
    parameters: [
      { id: 0, label: 'Delay' },
      { id: 1, label: 'Feedback' },
    ],
  },
  'frequency-shift': {
    label: 'Frequency shift',
    parameters: [
      { id: 0, label: 'Shift' },
      { id: 1, label: 'Mix' },
    ],
  },
  'voice-allocator': {
    label: 'Voice allocator',
    parameters: [
      { id: 0, label: 'Bend range (semitones)' },
      { id: 1, label: 'MPE mode', choices: ['Off', 'Lower Zone', 'Upper Zone'] },
      { id: 2, label: 'MPE bend range (semitones)' },
      { id: 3, label: 'Voice mode', choices: ['Poly', 'Mono', 'Legato'] },
      { id: 4, label: 'Glide (ms)' },
    ],
  },
  'cv-feedback': { label: 'CV feedback' },
  'partial-set': { label: 'Partial set' },
  'partial-shape': {
    label: 'Partial shape',
    parameters: [
      { id: 0, label: 'Stretch' },
      { id: 1, label: 'Tilt', choices: ['Neutral', 'Brighter', 'Darker'] },
      { id: 2, label: 'Normalize', choices: ['Off', 'On'] },
    ],
  },
  'partial-drive': {
    label: 'Partial drive',
    parameters: [
      {
        id: 0,
        label: 'Waveform',
        choices: [
          'Fundamental',
          'Saw',
          'Square',
          'Triangle',
          'Soft',
          'Bright',
          'Pulse',
          'Textured',
        ],
      },
      { id: 1, label: 'Pulse width' },
    ],
  },
  'partial-morph': {
    label: 'Partial morph',
    parameters: [
      { id: 0, label: 'Position' },
      { id: 1, label: 'Depth' },
      { id: 2, label: 'Curve', choices: ['Linear', 'Eased', 'Equal power'] },
    ],
  },
  'temporal-resynth': {
    label: 'Temporal resynth',
    parameters: [
      { id: 0, label: 'Smooth' },
      { id: 1, label: 'Contrast' },
      { id: 2, label: 'Speed' },
    ],
  },
  keytrack: {
    label: 'Keytrack',
    parameters: [
      { id: 0, label: 'Root note' },
      { id: 1, label: 'Semitones' },
      { id: 2, label: 'Mode', choices: ['Wave', 'Sample', 'Both'] },
    ],
  },
  'midi-cc': {
    label: 'MIDI CC',
    parameters: [
      { id: 0, label: 'Controller', discrete: true },
      { id: 1, label: 'Channel (16 = any)', discrete: true },
      { id: 2, label: 'Smooth (ms)' },
    ],
  },
  'midi-bend': {
    label: 'MIDI bend',
    parameters: [
      { id: 0, label: 'Channel (16 = any)', discrete: true },
      { id: 1, label: 'Smooth (ms)' },
    ],
  },
  'control-input': {
    label: 'Control input',
    parameters: [
      { id: 0, label: 'Value' },
      { id: 1, label: 'Smooth (ms)' },
    ],
  },
  'link-clock': {
    label: 'Link clock',
    parameters: [{ id: 0, label: 'Quantum (beats)' }],
  },
  'pitch-motion': {
    label: 'Pitch motion',
    parameters: [
      { id: 0, label: 'Mode', choices: ['Off', 'FM', 'Sync'] },
      { id: 1, label: 'Depth' },
      { id: 2, label: 'Wave to sample' },
      { id: 3, label: 'Sample to wave' },
      { id: 4, label: 'Retrigger', choices: ['Off', 'On'] },
      { id: 5, label: 'Blend position' },
    ],
  },
  'scanned-bank': {
    label: 'Scanned bank',
    parameters: [
      { id: 0, label: 'Frequency' },
      { id: 1, label: 'Amplitude' },
      { id: 2, label: 'Enabled', choices: ['Off', 'On'] },
      { id: 3, label: 'Stereo spread' },
      { id: 4, label: 'Unison', discrete: true },
      { id: 5, label: 'Detune (cents)' },
      { id: 6, label: 'Drive' },
      { id: 7, label: 'Drive shape', choices: ['Soft', 'Hard', 'Clip', 'Fold'] },
      { id: 8, label: 'Drive bias' },
      { id: 9, label: 'Drive mix' },
      { id: 10, label: 'Sync', choices: ['Off', 'On'] },
      { id: 11, label: 'Smooth' },
      { id: 12, label: 'Contrast' },
      { id: 13, label: 'Speed' },
    ],
  },
  'sine-bank': {
    label: 'Sine bank',
    parameters: [
      { id: 0, label: 'Frequency' },
      { id: 1, label: 'Amplitude' },
      { id: 2, label: 'Enabled', choices: ['Off', 'On'] },
      { id: 3, label: 'Stereo spread' },
      { id: 4, label: 'Unison', discrete: true },
      { id: 5, label: 'Detune (cents)' },
      { id: 6, label: 'Drive' },
      { id: 7, label: 'Drive shape', choices: ['Soft', 'Hard', 'Clip', 'Fold'] },
      { id: 8, label: 'Drive bias' },
      { id: 9, label: 'Drive mix' },
      { id: 10, label: 'Sync', choices: ['Off', 'On'] },
    ],
  },
  oscillator: {
    label: 'Oscillator',
    parameters: [
      {
        id: 0,
        name: 'waveform',
        label: 'Waveform',
        choices: ['Sine', 'Saw', 'Square', 'Triangle', 'Blend'],
      },
      { id: 1, name: 'frequency', label: 'Frequency' },
      { id: 2, name: 'level', label: 'Level' },
    ],
  },
  'extended-oscillator': {
    label: 'Extended oscillator',
    parameters: [
      {
        id: 0,
        label: 'Waveform',
        choices: ['Sine', 'Saw', 'Square', 'Triangle', 'Blend', 'Noise', 'Pulse', 'Supersaw'],
      },
      { id: 1, label: 'Frequency' },
      { id: 2, label: 'Level' },
      { id: 3, label: 'Sync enabled', choices: ['Free', 'Sync'] },
      { id: 4, label: 'Pulse width' },
      { id: 5, label: 'Drive' },
      { id: 6, label: 'Drive shape', choices: ['Tanh', 'Atan', 'Clip', 'Fold'] },
      { id: 7, label: 'Drive bias' },
      { id: 8, label: 'Drive mix' },
      { id: 9, label: 'Retrigger on level rise', choices: ['Off', 'On'] },
      { id: 10, label: 'Unison voices' },
      { id: 11, label: 'Detune cents' },
      { id: 12, label: 'Stereo spread' },
      { id: 13, label: 'Render mode', choices: ['Standard', 'Additive'] },
      { id: 14, label: 'Additive partials' },
      { id: 15, label: 'Additive tilt' },
      { id: 16, label: 'Additive drift' },
    ],
  },
  'pulse-oscillator': {
    label: 'Pulse oscillator',
    parameters: [
      { id: 1, label: 'Frequency' },
      { id: 2, label: 'Level' },
      { id: 4, label: 'Pulse width' },
    ],
  },
  noise: {
    label: 'Noise',
    parameters: [
      { id: 0, label: 'Level' },
      {
        id: 1,
        label: 'Color',
        description: '0.0 = bright white (16 kHz lowpass), 1.0 = dark filtered (600 Hz lowpass).',
      },
      {
        id: 2,
        label: 'Stereo spread',
        description: '0.0 = bit-exact mono (L == R), 1.0 = independent stereo noise.',
      },
    ],
  },
  lfo: {
    label: 'LFO',
    parameters: [
      {
        id: 0,
        name: 'waveform',
        label: 'Waveform',
        choices: ['Sine', 'Triangle', 'Square', 'Saw Up', 'Saw Down', 'S&H'],
      },
      { id: 1, name: 'rate', label: 'Rate', unit: 'Hz' },
      { id: 2, name: 'sync', label: 'Tempo sync', choices: ['Free', 'Sync'] },
      {
        id: 3,
        name: 'division',
        label: 'Division',
        choices: ['4/1', '2/1', '1/1', '1/2', '1/4', '1/8', '1/8d', '1/16', '1/16t'],
      },
      { id: 4, name: 'tempo', label: 'Tempo', unit: 'BPM' },
      { id: 5, name: 'reset', label: 'Reset', choices: ['Off', 'On'] },
      { id: 6, name: 'phaseOffset', label: 'Phase offset' },
    ],
  },
  'modulated-gain': {
    label: 'CV gain',
    parameters: [
      { id: 0, name: 'base', label: 'Base' },
      { id: 1, name: 'depth', label: 'Depth' },
    ],
  },
  'slew-control': {
    label: 'CV slew',
    parameters: [
      { id: 0, label: 'Rise' },
      { id: 1, label: 'Fall' },
      { id: 2, label: 'Time mode', choices: ['Samples', 'Ms'] },
    ],
  },
  'attenuverter-bias': {
    label: 'Attenuverter / bias',
    parameters: [
      { id: 0, label: 'Amount' },
      { id: 1, label: 'Bias' },
      { id: 2, label: 'Clamp mode', choices: ['Bipolar', 'Unclamped'] },
    ],
  },
  'sample-hold': {
    label: 'Sample / hold',
    parameters: [{ id: 0, label: 'Mode', choices: ['Sample', 'Track', '12-step'] }],
  },
  'cv-mix': {
    label: 'CV mixer',
    parameters: [
      { id: 0, label: 'Input 1' },
      { id: 1, label: 'Input 2' },
      { id: 2, label: 'Input 3' },
      { id: 3, label: 'Input 4' },
      { id: 4, label: 'Offset' },
      { id: 5, label: 'Clamp mode', choices: ['Bipolar', 'Unclamped'] },
    ],
  },
  'cv-compare': {
    label: 'CV compare',
    parameters: [
      { id: 0, label: 'Direction', choices: ['Rise', 'Fall', 'Both'] },
      { id: 1, label: 'Threshold' },
      { id: 2, label: 'Hysteresis' },
    ],
  },
  'cv-range': {
    label: 'CV range',
    parameters: [
      { id: 0, label: 'Minimum' },
      { id: 1, label: 'Maximum' },
      { id: 2, label: 'Mode', choices: ['Clamp', 'Remap'] },
    ],
  },
  'stereo-widener': {
    label: 'Stereo widener',
    parameters: [
      { id: 0, label: 'Width' },
      { id: 1, label: 'Mono low cutoff' },
      { id: 2, label: 'Mono low', choices: ['Off', 'On'] },
    ],
  },
  'midi-input': { label: 'MIDI input' },
  'midi-transpose': { label: 'MIDI transpose', parameters: [{ id: 0, label: 'Semitones' }] },
  'voice-synth': {
    label: 'Voice synth',
    parameters: [
      { id: 0, label: 'Waveform', choices: ['Sine', 'Saw', 'Square', 'Triangle'] },
      { id: 1, label: 'Attack' },
      { id: 2, label: 'Decay' },
      { id: 3, label: 'Sustain' },
      { id: 4, label: 'Release' },
      { id: 5, label: 'Level' },
    ],
  },
  'sample-instrument': {
    label: 'Sample instrument',
    parameters: [
      { id: 0, label: 'Root note' },
      { id: 1, label: 'Key tracking' },
      { id: 2, label: 'Level' },
      { id: 3, label: 'Speed' },
      { id: 4, label: 'Reverse', choices: ['Forward', 'Reverse'] },
      { id: 5, label: 'One shot', choices: ['Loop', 'One shot'] },
      { id: 6, label: 'Play start' },
      { id: 7, label: 'Loop start' },
      { id: 8, label: 'Loop end' },
      { id: 9, label: 'Crossfade' },
      { id: 10, label: 'Release' },
      { id: 11, label: 'Unison' },
      { id: 12, label: 'Detune' },
      { id: 13, label: 'Spread' },
      { id: 14, label: 'Ping-Pong', choices: ['Off', 'Ping-Pong'] },
    ],
  },
  'sample-region': {
    label: 'Sample region',
    parameters: [
      { id: 0, label: 'Speed' },
      { id: 1, label: 'Reverse', choices: ['Forward', 'Reverse'] },
      { id: 2, label: 'One shot', choices: ['Loop', 'One shot'] },
      { id: 3, label: 'Play start' },
      { id: 4, label: 'Loop start' },
      { id: 5, label: 'Loop end' },
      { id: 8, label: 'Crossfade' },
      {
        id: 9,
        label: 'Unison',
        choices: ['1', '2', '3', '4', '5', '6', '7', '8'],
        choiceValues: [1, 2, 3, 4, 5, 6, 7, 8],
      },
      { id: 10, label: 'Detune' },
      { id: 11, label: 'Spread' },
      { id: 12, label: 'Ping-pong', choices: ['Off', 'On'] },
    ],
  },
  'sample-slicer': {
    label: 'Sample slicer',
    parameters: [
      { id: 0, label: 'Speed', unit: 'x' },
      { id: 1, label: 'Pitch', unit: 'st' },
      { id: 2, label: 'Reverse', choices: ['Forward', 'Reverse'] },
      { id: 3, label: 'Choke', choices: ['Poly', 'Mono'] },
      { id: 4, label: 'One shot', choices: ['Gate', 'One shot'] },
      {
        id: 5,
        label: 'Slices',
        discrete: true,
        description:
          'Active slice count N (1..32). Total MIDI note footprint is 2 * N: [baseNote .. baseNote + N - 1] play forward and [baseNote + N .. baseNote + 2*N - 1] play reverse.',
      },
      {
        id: 6,
        label: 'Base note',
        discrete: true,
        description:
          'Starting MIDI note for slice 0. Forward slices use [baseNote .. baseNote + sliceCount - 1] and reverse slices use [baseNote + sliceCount .. baseNote + 2 * sliceCount - 1].',
      },
      { id: 7, label: 'Attack', unit: 'ms' },
      { id: 8, label: 'Release', unit: 'ms' },
      { id: 9, label: 'Gain' },
      { id: 10, label: 'Loop slice', choices: ['Off', 'Loop'] },
      { id: 11, label: 'Play start' },
      { id: 12, label: 'Scratch velocity', unit: 'x' },
      { id: 13, label: 'Scratch engage', choices: ['Off', 'Scratch'] },
      { id: 14, label: 'Stretch', unit: 'x' },
      { id: 15, label: 'Stretch mode', choices: ['Akai', 'Beats', 'WSOLA', 'Texture', 'Tape'] },
    ],
  },
  granulator: {
    label: 'Granulator',
    parameters: [
      { id: 0, label: 'Grain size' },
      { id: 1, label: 'Density' },
      { id: 2, label: 'Position' },
      { id: 3, label: 'Pitch' },
      { id: 4, label: 'Spray' },
      { id: 5, label: 'Wet mix' },
      { id: 6, label: 'Freeze', choices: ['Capture', 'Freeze'] },
      { id: 7, label: 'Envelope', choices: ['Hann', 'Triangle', 'Blackman', 'Tukey', 'Rectangle'] },
      { id: 8, label: 'Enabled', choices: ['Off', 'On'] },
      { id: 9, label: 'Region start' },
      { id: 10, label: 'Region end' },
      { id: 11, label: 'Trigger mode', choices: ['Auto', 'Density', 'External', 'Both'] },
    ],
  },
  'main-voice-bank': {
    label: 'Main voice bank',
    parameters: [
      { id: 0, label: 'Wave shape', choices: ['Sine', 'Saw', 'Square', 'Triangle', 'Sine + saw'] },
      { id: 1, label: 'Wave / sample' },
      { id: 2, label: 'Sample root' },
      { id: 3, label: 'Keytrack', choices: ['Wave', 'Sample', 'Both'] },
      { id: 4, label: 'Sample pitch' },
      { id: 5, label: 'Pitch engine', choices: ['Classic', 'Vocoder', 'Vocoder HQ'] },
      { id: 6, label: 'Blend mode', choices: ['Normal', 'Ring', 'FM', 'Sync', 'Add', 'Morph'] },
      { id: 7, label: 'Direction depth' },
      { id: 8, label: 'Wave to sample' },
      { id: 9, label: 'Sample to wave' },
      { id: 10, label: 'Sync retrigger', choices: ['Off', 'On'] },
      { id: 11, label: 'Attack' },
      { id: 12, label: 'Decay' },
      { id: 13, label: 'Sustain' },
      { id: 14, label: 'Release' },
      { id: 15, label: 'Output' },
      { id: 16, label: 'Vocoder time' },
      { id: 17, label: 'Phrase contour' },
      { id: 18, label: 'Phrase reference' },
      { id: 19, label: 'Add wave source', choices: ['Prepared partials', 'Original additive'] },
    ],
  },
  'audio-tap': {
    label: 'Audio tap',
    parameters: [],
  },
};

if (Object.keys(NODE_PRESENTATION).length !== Object.keys(PORT_CATALOG).length) {
  throw new Error('Presentation and Rust primitive catalogs differ');
}

export const WORKSPACE_TYPES = Object.fromEntries(
  Object.entries(NODE_PRESENTATION).map(([id, spec]) => {
    const ports = PORT_CATALOG[id];
    if (!ports) throw new Error(`Missing Rust port metadata for ${id}`);
    const labels = new Map((spec.parameters ?? []).map((parameter) => [parameter.id, parameter]));
    if (labels.size !== ports.parameters.length)
      throw new Error(`Parameter count differs for ${id}`);
    const parameters = ports.parameters.map((contract) => {
      const display = labels.get(contract.id);
      const choiceValues = display?.choices?.map(
        (_, index) => display.choiceValues?.[index] ?? index,
      );
      if (
        !display ||
        Boolean(display.choices || display.discrete) !== contract.discrete ||
        (choiceValues &&
          (choiceValues.length !== display.choices.length ||
            choiceValues[0] !== contract.min ||
            choiceValues.at(-1) !== contract.max ||
            choiceValues.some(
              (value, index) =>
                !Number.isInteger(value) ||
                value < contract.min ||
                value > contract.max ||
                (index > 0 && value <= choiceValues[index - 1]),
            )))
      ) {
        throw new Error(`Parameter contract differs for ${id}:${contract.id}`);
      }
      const name = PARAMETER_NAMES[id]?.[contract.id];
      if (!name) throw new Error(`Missing author parameter name for ${id}:${contract.id}`);
      return { ...contract, ...display, name };
    });
    if (!NODE_METADATA[id]) throw new Error(`Missing node description for ${id}`);
    const signalInputNames = new Set(
      ports.inputs.filter((port) => port.parameter === undefined).map((port) => port.name),
    );
    return [
      id,
      {
        ...NODE_METADATA[id],
        label: spec.label,
        ...(spec.fixedId === undefined ? {} : { fixedId: spec.fixedId }),
        ...(parameters.length ? { parameters } : {}),
        code: ports.code,
        args: ports.args,
        configuration: ports.configuration,
        inputs: ports.inputs.map((port) => port.signal),
        // Parameter ports carry the author name of the parameter they modulate.
        // If a signal port already owns that name (e.g. compressor.sidechain,
        // noise-gate.sidechain, sine-bank.sync), keep the signal port addressable
        // by name and address the parameter modulation port via `parameter:<id>`.
        inputNames: ports.inputs.map((port) => {
          if (port.parameter === undefined) return port.name;
          const paramName = PARAMETER_NAMES[id][port.parameter];
          return signalInputNames.has(paramName) ? `parameter:${port.parameter}` : paramName;
        }),
        inputParameters: ports.inputs.map((port) => port.parameter ?? null),
        output: ports.outputs[0]?.signal ?? null,
        outputs: ports.outputs.map((port) => port.signal),
        outputNames: ports.outputs.map((port) => port.name),
      },
    ];
  }),
);

// Local u32 parameter identities match manifold-core::parameter_catalog. They
// never depend on the current port count, so grow/shrink preserves automation.
const mixerParameterId = (index, pan) =>
  index < 32 ? index + (pan ? 33 : 1) : 67 + (index - 32) * 2 + Number(pan);
export const validMixerInputs = (inputs) =>
  Number.isInteger(inputs) &&
  inputs >= 1 &&
  Math.fround(inputs) === inputs &&
  mixerParameterId(inputs - 1, true) <= 0xffffffff;

export const VOICE_LANES = ['gate', 'note', 'pitch', 'velocity'];
export const VOICE_EXPRESSION_LANES = ['pressure', 'slide'];
export const validVoiceCount = (voices) =>
  Number.isInteger(voices) && voices >= 1 && Math.fround(voices) === voices;

/** Signal ports followed by one control port per parameter, as the Rust graph orders them. */
const withParameterPorts = (spec, signalInputs, signalNames) => ({
  ...spec,
  inputs: [...signalInputs, ...spec.parameters.map(() => 'control')],
  inputNames: [...signalNames, ...spec.parameters.map((parameter) => parameter.name)],
  inputParameters: [
    ...signalInputs.map(() => null),
    ...spec.parameters.map((parameter) => parameter.id),
  ],
});

// Custom signal ports come first, then modulation ports in spec order, just as in core.
export function customWorkspaceType(customSpec) {
  const { inputs, outputs, parameters, displayName, typeId, version } = customSpec;
  const result = withParameterPorts(
    {
      customSpec,
      label: displayName,
      category: 'Custom',
      description: `${displayName} (${typeId} ${version})`,
      parameters,
      output: outputs[0]?.signal ?? null,
      outputs: outputs.map((p) => p.signal),
      outputNames: outputs.map((p) => p.name),
      args: {},
      configuration: {},
    },
    inputs.map((p) => p.signal),
    inputs.map((p) => p.name),
  );
  // A signal and a parameter may have the same name. Keep both addressable.
  const names = new Set(inputs.map((p) => p.name));
  parameters.forEach(({ name, id }, i) => {
    if (names.has(name)) result.inputNames[inputs.length + i] = `parameter:${id}`;
  });
  for (const key of [
    'args',
    'configuration',
    'inputs',
    'inputNames',
    'inputParameters',
    'outputs',
    'outputNames',
  ])
    Object.freeze(result[key]);
  return Object.freeze(result);
}

/** Instance metadata follows structural configuration, not the library default. */
export function configuredWorkspaceType(node) {
  const base = WORKSPACE_TYPES[node.type];
  if (node.customSpec && node.customSpec !== base?.customSpec)
    return customWorkspaceType(node.customSpec);
  if (node.type === 'voice-allocator') {
    const voices = node.a ?? base.args.a;
    if (!validVoiceCount(voices))
      throw new Error('Voice allocator voices must be a positive integer');
    const lanes = [
      ...Array.from({ length: voices }, (_, voice) =>
        VOICE_LANES.map((lane) => `${lane}-${voice + 1}`),
      ).flat(),
      ...Array.from({ length: voices }, (_, voice) =>
        VOICE_EXPRESSION_LANES.map((lane) => `${lane}-${voice + 1}`),
      ).flat(),
    ];
    return withParameterPorts(
      { ...base, output: 'control', outputs: lanes.map(() => 'control'), outputNames: lanes },
      ['midi', ...Array.from({ length: voices }, () => 'control')],
      ['midi', ...Array.from({ length: voices }, (_, voice) => `level-${voice + 1}`)],
    );
  }
  // Keep the serialized catalog range compatible with projects made before
  // instance bounds were visible. Editors can use the actual prepared range.
  if (['allpass', 'comb', 'delay-tap', 'mod-delay'].includes(node.type)) {
    const capacity = node.a ?? base.args.a;
    // ModDelay::new clamps its constructor to at least 50 ms. DelayTap
    // internally pads its ring to a power of two. Do not expose that padding
    // as guaranteed storage because the exact capacity depends on rate.
    const limit = node.type === 'mod-delay' ? Math.max(50, capacity) : capacity;
    return {
      ...base,
      parameters: base.parameters.map((p) => {
        if (p.id !== 0 && !(node.type === 'mod-delay' && p.id === 1)) return p;
        const max = Math.min(p.max, limit);
        return {
          ...p,
          prepared: {
            min: p.min,
            max,
            default: Math.min(p.default, max),
            parameterUpdate: 'live',
            capacityUpdate: 'reprepare',
            capacityField: 'maxDelayMs',
          },
        };
      }),
    };
  }
  if (node.type === 'micro-looper') {
    const capacitySec = node.a ?? base.args.a;
    const limitMs = Math.abs(capacitySec - 0.6) < 1e-6 ? 500 : Math.min(4000, capacitySec * 1000);
    return {
      ...base,
      parameters: base.parameters.map((p) => {
        if (p.id !== 0) return p;
        const max = Math.min(p.max, limitMs);
        return {
          ...p,
          prepared: {
            min: p.min,
            max,
            default: Math.min(p.default, max),
            parameterUpdate: 'live',
            capacityUpdate: 'reprepare',
            capacityField: 'maxLoopSeconds',
          },
        };
      }),
    };
  }
  if (node.type !== 'mixer') return base;
  const count = node.a ?? base.args.a;
  if (!validMixerInputs(count))
    throw new Error('Mixer inputs must fit the graph port and parameter representation');
  const inputNames = Array.from({ length: count }, (_, index) => `in-${index + 1}`);
  const parameter = (index, pan) => ({
    ...base.parameters.find((entry) => entry.id === (pan ? 33 : 1)),
    id: mixerParameterId(index, pan),
    name: `input${index + 1}${pan ? 'Pan' : 'Gain'}`,
    label: `Input ${index + 1} ${pan ? 'pan' : 'gain'}`,
  });
  const parameters = [
    base.parameters[0],
    ...Array.from({ length: count }, (_, i) => parameter(i, false)),
    ...Array.from({ length: count }, (_, i) => parameter(i, true)),
  ];
  return withParameterPorts(
    { ...base, parameters },
    inputNames.map(() => 'audio'),
    inputNames,
  );
}
