import '@fontsource/ibm-plex-mono/400.css';
import '@fontsource/ibm-plex-mono/600.css';
import '@fontsource-variable/ibm-plex-sans';
import '@fontsource-variable/space-grotesk';
import '@shamanicarts/manifold-ui-web/project-view.css';

import { EditorView, basicSetup } from 'codemirror';
import { Compartment, EditorState, Prec, StateEffect, StateField } from '@codemirror/state';
import { Decoration, keymap } from '@codemirror/view';
import { indentWithTab } from '@codemirror/commands';
import { javascript } from '@codemirror/lang-javascript';
import { HighlightStyle, syntaxHighlighting } from '@codemirror/language';
import { tags as t } from '@lezer/highlight';
import { autocompletion } from '@codemirror/autocomplete';

import * as manifoldApi from '@shamanicarts/manifold';
import { LiveProjectRuntime } from '@shamanicarts/manifold/live-project';
import { BrowserGraphHost } from '@shamanicarts/manifold/browser';
import { mountProjectView } from '@shamanicarts/manifold-ui-web/project-view';

import manifoldSkillMd from '../../skills/manifold/SKILL.md?raw';
import reactiveToneSource from '../../packages/manifold/examples/reactive-tone.js?raw';

// 100% source of truth across ALL 6 presets: every processor, control, group,
// hex accent, live readout, curve, and keyboard rendered on the right-hand
// Device Face is explicitly declared in the script on the left.
const DUB_ARP_SOURCE = `import {
  createInstrument, midiArpeggiator, voiceSynth,
  lowPassFilter, stereoDelay, reverb,
} from '@shamanicarts/manifold';

const synth = createInstrument({ id: 'dub-echo-arp', name: 'Dub Echo Arp' });
const arp = synth.add('arp', midiArpeggiator);
const voice = synth.add('voice', voiceSynth);
const filter = synth.add('filter', lowPassFilter);
const delay = synth.add('delay', stereoDelay);
const space = synth.add('space', reverb);

// Sample-accurate Rust arpeggiator (0 Up, 1 Down, 2 UpDown, 3 Random; hold: 1 latches)
arp.configure({ rateHz: 5.5, direction: 2, octaves: 2, gate: 0.55, hold: 1 });
voice.configure({ waveform: 1, attack: 0.008, decay: 0.22, sustain: 0.32, release: 0.38, level: 0.22 });
filter.configure({ cutoff: 2100, resonance: 0.55 });
delay.configure({ leftTimeMs: 254, rightTimeMs: 381, feedback: 0.46, cutoffHz: 3200, mix: 0.36, pingPong: 1 });
space.configure({ roomSize: 0.68, damping: 0.45, wet: 0.24, dry: 0.92 });

const arpRate = synth.control('arpRate', arp.parameters.rateHz,
  { label: 'Arp Rate', min: 1, max: 16, default: 5.5 });
const arpGate = synth.control('arpGate', arp.parameters.gate,
  { label: 'Arp Gate', min: 0.1, max: 0.95, default: 0.55 });
const brightness = synth.control('brightness', filter.parameters.cutoff,
  { label: 'Brightness', min: 140, max: 8500, default: 2100 });
const resonance = synth.control('resonance', filter.parameters.resonance,
  { label: 'Resonance', min: 0.1, max: 0.92, default: 0.55 });
const echoMix = synth.control('echoMix', delay.parameters.mix,
  { label: 'Echo Mix', min: 0, max: 0.85, default: 0.36 });
const wet = synth.control('space', space.parameters.wet,
  { label: 'Reverb Wet', min: 0, max: 0.8, default: 0.24 });

synth.connect(synth.inputs.midi, arp.inputs.midi);
synth.connect(arp.outputs.out, voice.inputs.midi);
synth.connect(voice.outputs.out, filter.inputs.audio);
synth.connect(filter.outputs.out, delay.inputs.audio);
synth.connect(delay.outputs.out, space.inputs.audio);
synth.connect(space.outputs.out, synth.outputs.audio);

synth.present((ui, live) => {
  const hz = Math.round(live.value(brightness));
  const rate = live.value(arpRate).toFixed(1);
  ui.control(arpRate, { group: 'Arpeggiator', style: { accent: '#f7768e', background: '#222638' } });
  ui.control(arpGate, { group: 'Arpeggiator', style: { accent: '#7dcfff', background: '#222638' } });
  ui.control(brightness, { group: 'Filter', style: { accent: '#7aa2f7', background: '#222638' } });
  ui.control(resonance, { group: 'Filter', style: { accent: '#ff9e64', background: '#222638' } });
  ui.control(echoMix, { group: 'Delay & Space', style: { accent: '#bb9af7', background: '#222638' } });
  ui.control(wet, { group: 'Delay & Space', style: { accent: '#9ece6a', background: '#222638' } });
  ui.label(\`Arp \${rate} Hz · Cutoff \${hz} Hz · Click keys (hold: 1 latches)\`, { id: 'readout', group: 'Play' });
  ui.keyboard({ id: 'keyboard', firstNote: 48, noteCount: 25, group: 'Play' });
});

export default synth;
`;

const INSTRUMENT_SOURCE = `import { createInstrument, voiceSynth, lowPassFilter } from '@shamanicarts/manifold';

const instrument = createInstrument({ id: 'soft-keys', name: 'Soft Keys' });
const voice = instrument.add('voice', voiceSynth);
const filter = instrument.add('filter', lowPassFilter);

voice.configure({ attack: 0.012, decay: 0.18, sustain: 0.65, release: 0.35, level: 0.16 });
filter.configure({ resonance: 0.6 });

const brightness = instrument.control('brightness', filter.parameters.cutoff, {
  label: 'Brightness', min: 100, max: 8000, default: 1800, unit: 'Hz',
});
const release = instrument.control('release', voice.parameters.release, {
  label: 'Release', min: 0.02, max: 2, default: 0.35, unit: 's',
});

instrument.connect(instrument.inputs.midi, voice.inputs.midi);
instrument.connect(voice.outputs.out, filter.inputs.audio);
instrument.connect(filter.outputs.out, instrument.outputs.audio);

instrument.present((ui, live) => {
  ui.control(brightness, { group: 'Voice', style: { accent: '#7aa2f7', background: '#222638' } });
  ui.control(release, { group: 'Voice', style: { accent: '#bb9af7', background: '#222638' } });
  ui.label(\`Cutoff \${Math.round(live.value(brightness))} Hz · Release \${live.value(release).toFixed(2)} s\`, {
    id: 'readout', group: 'Play',
  });
  ui.keyboard({ id: 'keyboard', firstNote: 48, noteCount: 25, group: 'Play' });
});

export default instrument;
`;

const RING_SOURCE = `import { createDevice, audio, oscillator, ringModulator, gain } from '@shamanicarts/manifold';

const device = createDevice({ id: 'sideband-laboratory', name: 'Sideband laboratory' });
const output = device.output('audio', audio.stereo);

const carrier = device.add('carrier', oscillator);
carrier.configure({ level: 0.3 });
const modulator = device.add('modulator', oscillator);
modulator.configure({ level: 0.8 });
const ring = device.add('ring', ringModulator);
const outputLevel = device.add('output-level', gain);
outputLevel.configure({ level: 0.35 });

const carrierHz = device.control('carrier', carrier.parameters.frequency, {
  label: 'Carrier', min: 80, max: 880, default: 220, unit: 'Hz',
});
const modHz = device.control('modulator', modulator.parameters.frequency, {
  label: 'Modulator', min: 20, max: 880, default: 110, unit: 'Hz',
});
const mix = device.control('mix', ring.parameters.wetMix, {
  label: 'Wet mix', min: 0, max: 1, default: 1,
});

device.connect(carrier.outputs.out, ring.inputs.carrier);
device.connect(modulator.outputs.out, ring.inputs.modulator);
device.connect(ring.outputs.out, outputLevel.inputs.audio);
device.connect(outputLevel.outputs.out, output);

device.present((ui, live) => {
  const fc = live.value(carrierHz);
  const fm = live.value(modHz);
  ui.control(carrierHz, { group: 'Oscillators', style: { accent: '#7aa2f7', background: '#222638' } });
  ui.control(modHz, { group: 'Oscillators', style: { accent: '#f7768e', background: '#222638' } });
  ui.control(mix, { group: 'Ring Mod', style: { accent: '#bb9af7', background: '#222638' } });
  ui.label(\`Sidebands: \${Math.round(Math.abs(fc - fm))} Hz & \${Math.round(fc + fm)} Hz\`, {
    id: 'sidebands', group: 'Ring Mod',
  });
});

export default device;
`;

const SPECTRAL_SOURCE = `import { createDevice, audio, sawOscillator, phaseVocoder } from '@shamanicarts/manifold';

const device = createDevice({ id: 'spectral-shift', name: 'Spectral transposition' });
const output = device.output('audio', audio.stereo);
const tone = device.add('tone', sawOscillator);
tone.configure({ frequency: 220, level: 0.12 });
const spectral = device.add('spectral', phaseVocoder);
spectral.configure({ fftOrder: 11 });

const pitch = device.control('pitch', spectral.parameters.pitchSemitones, {
  label: 'Pitch', min: -12, max: 12, default: 7, unit: 'semitones',
});
const mix = device.control('mix', spectral.parameters.wetMix, {
  label: 'Wet mix', min: 0, max: 1, default: 1,
});

device.connect(tone.outputs.out, spectral.inputs.audio);
device.connect(spectral.outputs.out, output);

device.present((ui, live) => {
  const st = live.value(pitch);
  const ratio = Math.pow(2, st / 12).toFixed(3);
  ui.control(pitch, { group: 'Phase Vocoder', style: { accent: '#7dcfff', background: '#222638' } });
  ui.control(mix, { group: 'Phase Vocoder', style: { accent: '#bb9af7', background: '#222638' } });
  ui.label(\`Shift \${st >= 0 ? '+' : ''}\${st.toFixed(1)} st · Ratio \${ratio}x · FFT 2048\`, {
    id: 'ratio', group: 'Phase Vocoder',
  });
});

export default device;
`;

const GAIN_SOURCE = `import { createDevice, audio, sineOscillator, gain } from '@shamanicarts/manifold';

const device = createDevice({ id: 'gain-stage', name: 'Gain stage' });
const output = device.output('audio', audio.stereo);
const tone = device.add('tone', sineOscillator);
tone.configure({ frequency: 220, level: 0.12 });
const level = device.add('level', gain);

export const volume = device.control('level', level.parameters.level, {
  label: 'Gain', min: 0, max: 1, default: 0.65, unit: '×',
});

device.connect(tone.outputs.out, level.inputs.audio);
device.connect(level.outputs.out, output);

device.present((ui, live) => {
  const v = live.value(volume);
  const db = v > 1e-4 ? (20 * Math.log10(v)).toFixed(1) + ' dB' : '-inf dB';
  ui.control(volume, { group: 'Output', style: { accent: '#9ece6a', background: '#222638' } });
  ui.label(\`220 Hz sine · \${v.toFixed(2)}× (\${db})\`, { id: 'readout', group: 'Output' });
});

export default device;
`;

const PRESETS = [
  {
    id: 'dub-echo-arp',
    file: 'dub-echo-arp.mjs',
    label: 'Dub Echo Arp',
    source: DUB_ARP_SOURCE,
    midi: true,
  },
  {
    id: 'reactive-tone',
    file: 'reactive-tone.js',
    label: 'Reactive Tone',
    source: reactiveToneSource,
  },
  {
    id: 'instrument',
    file: 'instrument.mjs',
    label: 'Playable Synth',
    source: INSTRUMENT_SOURCE,
    midi: true,
  },
  { id: 'ring', file: 'ring.mjs', label: 'Ring Mod', source: RING_SOURCE },
  { id: 'spectral', file: 'spectral.mjs', label: 'Spectral Pitch', source: SPECTRAL_SOURCE },
  { id: 'gain', file: 'gain.mjs', label: 'Gain Stage', source: GAIN_SOURCE },
];

const THEMES = [
  { id: 'tokyo', label: 'Tokyo' },
  { id: 'slate', label: 'Slate' },
  { id: 'paper', label: 'Paper' },
];

const NOTE_NAMES = ['C', 'C#', 'D', 'D#', 'E', 'F', 'F#', 'G', 'G#', 'A', 'A#', 'B'];
const midiName = (m) => `${NOTE_NAMES[m % 12]}${Math.floor(m / 12) - 1}`;

// One-shot MIDI test chord (C minor 9) — zero JS timers; the Rust midiArpeggiator does all timing inside WASM!
const TEST_CHORD = [48, 55, 60, 63, 67];

const presetBar = document.getElementById('presetBar');
const fileNameEl = document.getElementById('fileName');
const editorHost = document.getElementById('codeEditorHost');
const syncDot = document.getElementById('syncDot');
const btnCopySkill = document.getElementById('btnCopySkill');
const btnTheme = document.getElementById('btnTheme');
const btnAuto = document.getElementById('btnAuto');
const btnReset = document.getElementById('btnReset');
const btnCopy = document.getElementById('btnCopy');
const btnExport = document.getElementById('btnExport');
const btnApply = document.getElementById('btnApply');
const btnAudio = document.getElementById('btnAudio');
const statusBar = document.getElementById('statusBar');
const statusText = document.getElementById('statusText');
const cursorPosEl = document.getElementById('cursorPos');
const metaText = document.getElementById('metaText');
const scopeCanvas = document.getElementById('scopeCanvas');
const scopeBadge = document.getElementById('scopeBadge');
const meterFill = document.getElementById('meterFill');
const dbReadout = document.getElementById('dbReadout');
const faceMount = document.getElementById('deviceFaceMount');
const faceMeta = document.getElementById('faceMeta');
const consoleLog = document.getElementById('consoleLog');
const consoleForm = document.getElementById('consoleForm');
const consoleInput = document.getElementById('consoleInput');
const btnHelpCmd = document.getElementById('btnHelpCmd');
const btnClearCmd = document.getElementById('btnClearCmd');
const mcpBadge = document.getElementById('mcpBadge');

let themeIdx = 0;
let theme = THEMES[0].id;
let activePreset = PRESETS[0];
let runtime = null;
let projectView = null;
let audioCtx = null;
let host = null;
let analyser = null;
let scopeBuf = new Float32Array(2048);
let fftBuf = new Float32Array(1024);
let autoApply = true;
let autoTimer = null;
let lastAppliedSource = '';
const cmdHistory = [];
let cmdHistoryIdx = -1;

// --- Console Output Helpers ---
function logLine(text, { tag = '', cls = '' } = {}) {
  const row = document.createElement('div');
  row.className = `c-line ${cls}`.trim();
  if (tag) {
    const tEl = document.createElement('span');
    tEl.className = `c-tag ${tag.toLowerCase()}`;
    tEl.textContent = tag;
    row.append(tEl, document.createTextNode(' ' + text));
  } else {
    row.textContent = text;
  }
  consoleLog.appendChild(row);
  while (consoleLog.children.length > 120) consoleLog.firstElementChild.remove();
  consoleLog.scrollTop = consoleLog.scrollHeight;
}

// --- Rich Syntax Highlighting per Theme ---
const tokyoSyntax = HighlightStyle.define([
  { tag: [t.keyword, t.controlKeyword, t.moduleKeyword], color: '#bb9af7' },
  { tag: [t.string, t.special(t.string)], color: '#9ece6a' },
  { tag: [t.number, t.bool, t.null], color: '#ff9e64' },
  { tag: [t.comment], color: '#565f89', fontStyle: 'italic' },
  { tag: [t.function(t.variableName), t.function(t.propertyName)], color: '#7aa2f7' },
  { tag: [t.propertyName], color: '#73daca' },
  { tag: [t.definition(t.variableName), t.variableName], color: '#c0caf5' },
  { tag: [t.operator], color: '#89ddff' },
  { tag: [t.punctuation, t.bracket], color: '#7882a6' },
]);

const slateSyntax = HighlightStyle.define([
  { tag: [t.keyword, t.controlKeyword, t.moduleKeyword], color: '#b49bf5' },
  { tag: [t.string, t.special(t.string)], color: '#8cd4a4' },
  { tag: [t.number, t.bool, t.null], color: '#ebad6a' },
  { tag: [t.comment], color: '#6b7785', fontStyle: 'italic' },
  { tag: [t.function(t.variableName), t.function(t.propertyName)], color: '#80b3f8' },
  { tag: [t.propertyName], color: '#77d1c8' },
  { tag: [t.variableName], color: '#e4e8ee' },
  { tag: [t.operator, t.punctuation], color: '#8491a0' },
]);

const paperSyntax = HighlightStyle.define([
  { tag: [t.keyword, t.controlKeyword, t.moduleKeyword], color: '#6a3ec4' },
  { tag: [t.string, t.special(t.string)], color: '#247347' },
  { tag: [t.number, t.bool, t.null], color: '#b85c12' },
  { tag: [t.comment], color: '#7c8796', fontStyle: 'italic' },
  { tag: [t.function(t.variableName), t.function(t.propertyName)], color: '#255bb3' },
  { tag: [t.propertyName], color: '#1b7385' },
  { tag: [t.variableName], color: '#202634' },
  { tag: [t.operator, t.punctuation], color: '#647082' },
]);

const themeCompartment = new Compartment();

function cmThemeExt(mode) {
  const isLight = mode === 'paper';
  const syntax = mode === 'tokyo' ? tokyoSyntax : mode === 'slate' ? slateSyntax : paperSyntax;
  return [
    syntaxHighlighting(syntax),
    EditorView.theme(
      {
        '&': { height: '100%', backgroundColor: 'var(--paper)', color: 'var(--ink)' },
        '.cm-content': { padding: '10px 0', caretColor: 'var(--accent)' },
        '.cm-line': { padding: '0 14px' },
        '.cm-selectionBackground, ::selection': {
          backgroundColor:
            mode === 'tokyo'
              ? 'rgba(122, 162, 247, 0.25) !important'
              : isLight
                ? 'rgba(99, 71, 199, 0.16) !important'
                : 'rgba(122, 165, 224, 0.24) !important',
        },
        '&.cm-focused .cm-cursor': { borderLeftColor: 'var(--accent)', borderLeftWidth: '1.5px' },
      },
      { dark: !isLight },
    ),
  ];
}

// --- Manifold-aware Autocomplete ---
const MANIFOLD_EXPORTS = Object.entries(manifoldApi)
  .filter(([name]) => !name.startsWith('_'))
  .map(([name, val]) => {
    let type = 'variable';
    let detail = 'manifold';
    if (typeof val === 'function') {
      type = 'function';
      detail = 'fn';
    } else if (val && typeof val === 'object' && typeof val.type === 'string') {
      type = 'class';
      detail = val.type;
    }
    return { label: name, type, detail, raw: val };
  });

const MEMBER_COMPLETIONS = [
  { label: 'add', type: 'method', detail: 'device.add(name, primitive)', apply: 'add(' },
  { label: 'configure', type: 'method', detail: 'node.configure({ ... })', apply: 'configure({ ' },
  {
    label: 'control',
    type: 'method',
    detail: 'device.control(id, param, spec)',
    apply: 'control(',
  },
  { label: 'label', type: 'method', detail: 'device.label(id, text, opts)', apply: 'label(' },
  {
    label: 'present',
    type: 'method',
    detail: 'device.present((ui, live) => ...)',
    apply: 'present((ui, live) => {\n  \n})',
  },
  { label: 'connect', type: 'method', detail: 'device.connect(from, to)', apply: 'connect(' },
  { label: 'input', type: 'method', detail: 'device.input(name, format)', apply: 'input(' },
  { label: 'output', type: 'method', detail: 'device.output(name, format)', apply: 'output(' },
  { label: 'inputs', type: 'property', detail: 'port map' },
  { label: 'outputs', type: 'property', detail: 'port map' },
  { label: 'parameters', type: 'property', detail: 'parameter refs' },
  { label: 'stereo', type: 'property', detail: 'audio.stereo' },
  { label: 'mono', type: 'property', detail: 'audio.mono' },
];

function manifoldCompletionSource(context) {
  const member = context.matchBefore(/\.[A-Za-z0-9_]*$/);
  if (member) {
    return { from: member.from + 1, options: MEMBER_COMPLETIONS, validFor: /^[A-Za-z0-9_]*$/ };
  }
  const word = context.matchBefore(/[A-Za-z_][A-Za-z0-9_]*/);
  if (!word || (word.from === word.to && !context.explicit)) return null;
  return { from: word.from, options: MANIFOLD_EXPORTS, validFor: /^[A-Za-z0-9_]*$/ };
}

// --- Inline error-line highlight ---
const setErrorLineEffect = StateEffect.define();
const errorLineDeco = Decoration.line({ class: 'cm-error-line' });
const errorLineField = StateField.define({
  create: () => Decoration.none,
  update(decos, tr) {
    decos = decos.map(tr.changes);
    for (const e of tr.effects) {
      if (e.is(setErrorLineEffect)) {
        if (e.value == null) return Decoration.none;
        const lineNum = Math.max(1, Math.min(tr.state.doc.lines, e.value));
        const line = tr.state.doc.line(lineNum);
        return Decoration.set([errorLineDeco.range(line.from)]);
      }
    }
    return decos;
  },
  provide: (f) => EditorView.decorations.from(f),
});

function setErrorLine(lineNum) {
  cmView.dispatch({ effects: setErrorLineEffect.of(lineNum) });
}

function parseErrorLine(err) {
  if (Number.isInteger(err?.loc?.line)) return err.loc.line;
  const msg = String(err?.message || err || '');
  const m = msg.match(/\((\d+):(\d+)\)/) || msg.match(/line\s+(\d+)/i);
  return m ? Number(m[1]) : null;
}

function setStatus(msg, isError = false) {
  statusText.textContent = msg;
  statusBar.classList.toggle('err', isError);
  syncDot.classList.toggle('err', isError);
  if (isError) syncDot.classList.remove('dirty');
}

function getSource() {
  return cmView.state.doc.toString();
}

function setSource(text) {
  cmView.dispatch({
    changes: { from: 0, to: cmView.state.doc.length, insert: text },
    effects: setErrorLineEffect.of(null),
  });
}

function focusSourceRange(from, to) {
  const len = cmView.state.doc.length;
  const a = Math.max(0, Math.min(len, from));
  const b = Math.max(a, Math.min(len, to ?? a));
  cmView.dispatch({
    selection: { anchor: a, head: b },
    effects: EditorView.scrollIntoView(a, { y: 'center' }),
  });
  cmView.focus();
}

const cmView = new EditorView({
  state: EditorState.create({
    doc: activePreset.source,
    extensions: [
      basicSetup,
      javascript(),
      themeCompartment.of(cmThemeExt(theme)),
      errorLineField,
      autocompletion({ override: [manifoldCompletionSource], activateOnTyping: true }),
      keymap.of([indentWithTab]),
      Prec.highest(
        keymap.of([
          {
            key: 'Mod-Enter',
            run: () => {
              void applySource(getSource());
              return true;
            },
          },
          {
            key: 'Mod-s',
            run: () => {
              void applySource(getSource());
              return true;
            },
          },
        ]),
      ),
      EditorView.updateListener.of((update) => {
        if (update.selectionSet || update.docChanged) {
          const pos = update.state.selection.main.head;
          const line = update.state.doc.lineAt(pos);
          cursorPosEl.textContent = `Ln ${line.number}, Col ${pos - line.from + 1}`;
        }
        if (update.docChanged) {
          const text = update.state.doc.toString();
          const dirty = text !== lastAppliedSource;
          syncDot.classList.toggle('dirty', dirty);
          if (autoApply && dirty) {
            clearTimeout(autoTimer);
            autoTimer = setTimeout(() => {
              void applySource(getSource(), { quiet: true });
            }, 360);
          }
        }
      }),
    ],
  }),
  parent: editorHost,
});

function hasMidiInput() {
  return Boolean(runtime?.project?.signal?.nodes?.some((n) => n.type === 'midi-input'));
}

// --- Real Manifold Device Face via @shamanicarts/manifold-ui-web/project-view ---
function remountDeviceFace() {
  projectView?.destroy?.();
  projectView = null;
  faceMount.innerHTML = '';
  if (!runtime) return;

  const snap = runtime.snapshot();
  const comps = runtime.presentation().components ?? [];
  const groups = new Set(comps.map((c) => c.group).filter(Boolean));
  faceMeta.textContent = `${comps.length} items${groups.size ? ` · ${groups.size} groups` : ''}`;

  projectView = mountProjectView(faceMount, runtime, {
    request: async (command) => {
      if (command.operation === 'event.send' && !host?.ready) {
        await startAudio();
      }
      const res = await runtime.request(command);
      if (command.operation === 'parameter.set' || command.operation === 'control.set') {
        const val =
          typeof command.value === 'number' ? Number(command.value.toFixed(2)) : command.value;
        logLine(`${command.path} -> ${val}`, { tag: 'CTRL', cls: 'dim' });
      } else if (
        (command.operation === 'parameter.batch' || command.operation === 'control.batch') &&
        !command.undoable &&
        Array.isArray(command.edits)
      ) {
        const summary = command.edits
          .map(
            (e) =>
              `${e.path} -> ${typeof e.value === 'number' ? Number(e.value.toFixed(2)) : e.value}`,
          )
          .join(', ');
        if (summary) logLine(summary, { tag: 'CTRL', cls: 'dim' });
      }
      return res;
    },
    onError: (err) => setStatus(err?.message || String(err), true),
  });

  // Paint canvases cleanly after layout
  requestAnimationFrame(() => projectView?.paint?.());

  // Update footer node/edge count
  const nodes = snap.graph.signal.nodes.length;
  const edges = snap.graph.signal.connections.length;
  metaText.textContent = `${nodes} nodes · ${edges} edges`;
}

// Send a single MIDI chord (C3 G3 C4 Eb4 G4) into the Device's MIDI input.
// When the Device wires midiArpeggiator with hold: 1, Rust latches & arpeggiates it sample-accurately.
async function sendTestChord(notes = TEST_CHORD) {
  if (!hasMidiInput()) return;
  if (!host?.ready) await startAudio();
  const owner = 'host-chord:' + Date.now();
  for (const note of notes) {
    await runtime.request({
      operation: 'event.send',
      event: { type: 'note-on', note, velocity: 100, owner },
      origin: 'host',
    });
  }
  logLine(`Sent MIDI chord ${notes.map(midiName).join(' ')} into Device input`, { tag: 'MIDI' });
  // Release after 180ms — if midiArpeggiator has hold: 1, the Rust node latches and keeps arpeggiating!
  setTimeout(() => {
    if (!host?.ready) return;
    for (const note of notes) {
      void runtime
        ?.request({
          operation: 'event.send',
          event: { type: 'note-off', note, owner },
          origin: 'host',
        })
        .catch(() => {});
    }
  }, 180);
}

function createRuntimeFromSource(source) {
  return new LiveProjectRuntime(
    {
      get ready() {
        return host?.ready ?? false;
      },
      setParameter: (edit) => host.setParameter(edit),
      replaceGraph: (project) => host.replaceGraph(project),
      sendEvent: (event) => host.sendEvent(event),
    },
    source,
  );
}

async function applySource(source, { quiet = false } = {}) {
  clearTimeout(autoTimer);
  try {
    const t0 = performance.now();
    const next = createRuntimeFromSource(source);
    runtime = next;
    lastAppliedSource = source;
    setErrorLine(null);
    syncDot.classList.remove('dirty', 'err');
    remountDeviceFace();
    const ms = Math.max(0.1, performance.now() - t0).toFixed(1);
    const nCount = runtime.project.signal?.nodes?.length ?? 0;
    if (host?.ready) {
      try {
        await host.replaceGraph(runtime.project);
      } catch {
        await host.close();
        host = null;
        await mountHost();
      }
      logLine(`${nCount} nodes swapped live (${ms} ms)`, { tag: 'SWAP', cls: 'dim' });
      setStatus(
        quiet
          ? `Swapped live into manifold.wasm (${audioCtx.sampleRate} Hz)`
          : `Graph hot-swapped into manifold.wasm (${audioCtx.sampleRate} Hz)`,
      );
    } else {
      setStatus('Compiled cleanly — press ▶ PLAY to boot manifold.wasm');
    }
    return { ok: true, nodes: nCount, ms: Number(ms) };
  } catch (err) {
    setErrorLine(parseErrorLine(err));
    const msg = err?.message || String(err);
    setStatus(msg, true);
    return { ok: false, error: msg };
  }
}

async function mountHost() {
  if (!audioCtx) {
    const AudioCtx = window.AudioContext || window.webkitAudioContext;
    audioCtx = new AudioCtx({ latencyHint: 'interactive' });
    analyser = audioCtx.createAnalyser();
    analyser.fftSize = 2048;
    analyser.smoothingTimeConstant = 0.78;
    fftBuf = new Float32Array(analyser.frequencyBinCount);
  }
  if (audioCtx.state === 'suspended') await audioCtx.resume();
  host = new BrowserGraphHost(audioCtx, { execution: 'prepared' });
  await host.prepare(runtime.project);
  host.connectOutput('audio', analyser);
  analyser.connect(audioCtx.destination);
  btnAudio.textContent = '■ STOP';
  btnAudio.classList.add('live');
  scopeBadge.textContent = `${(audioCtx.sampleRate / 1000).toFixed(0)} kHz`;
}

async function startAudio() {
  try {
    await mountHost();
    logLine(`manifold.wasm active @ ${audioCtx.sampleRate} Hz`, { tag: 'WASM' });
    setStatus(`Running inside manifold.wasm (${audioCtx.sampleRate} Hz)`);
  } catch (err) {
    setStatus(err?.message || String(err), true);
  }
}

async function stopAudio() {
  if (host) {
    await host.close();
    host = null;
  }
  btnAudio.textContent = '▶ PLAY';
  btnAudio.classList.remove('live');
  scopeBadge.textContent = 'STANDBY';
  meterFill.style.width = '0%';
  dbReadout.textContent = '-inf dB';
  logLine('AudioWorklet halted', { tag: 'WASM', cls: 'dim' });
  setStatus('Audio stopped.');
}

// =========================================================================
// SHARED TOOL REGISTRY — Drives BOTH the Interactive Console AND WebMCP!
// =========================================================================
function listPrimitives(query = '') {
  const q = query.trim().toLowerCase();
  const matches = MANIFOLD_EXPORTS.filter((e) => e.type === 'class').filter(
    (e) => !q || e.label.toLowerCase().includes(q) || e.detail.toLowerCase().includes(q),
  );
  return matches.map((m) => ({ name: m.label, type: m.detail }));
}

function getGraphSummary() {
  const snap = runtime?.snapshot();
  if (!snap) return null;
  const nodes = snap.graph.signal.nodes.map((n) => ({
    id: n.id,
    type: n.type,
    loc: snap.nodeSources?.[n.id]?.[0]?.from ?? null,
  }));
  const routes = snap.graph.signal.connections.map(
    (c) => `${c.from}->${c.to}[${c.inputPort ?? 0}]`,
  );
  return {
    preset: activePreset.file,
    nodes,
    routes,
    parameters: runtime.presentation().parameters.map((p) => ({
      path: p.path,
      value: p.value,
      min: p.min,
      max: p.max,
    })),
  };
}

const TOOL_DEFS = [
  {
    name: 'manifold_get_source',
    description:
      'Read the active Manifold ES module Device source code and active preset metadata.',
    inputSchema: { type: 'object', properties: {} },
    annotations: { readOnlyHint: true },
    execute: () => JSON.stringify({ file: activePreset.file, source: getSource() }),
  },
  {
    name: 'manifold_apply_source',
    description:
      'Replace the editor source with a Manifold ES module and hot-swap it into manifold.wasm.',
    inputSchema: {
      type: 'object',
      properties: {
        source: {
          type: 'string',
          description: 'Complete Manifold ES module source exporting a Device.',
        },
      },
      required: ['source'],
    },
    execute: async ({ source }) => {
      setSource(source);
      const res = await applySource(source);
      return JSON.stringify(res);
    },
  },
  {
    name: 'manifold_list_primitives',
    description:
      'Search the 110 Rust/WASM DSP primitives exported by manifold (e.g. delay, filter, reverb, synth).',
    inputSchema: {
      type: 'object',
      properties: { query: { type: 'string', description: 'Optional substring filter.' } },
    },
    annotations: { readOnlyHint: true },
    execute: ({ query = '' } = {}) => JSON.stringify(listPrimitives(query)),
  },
  {
    name: 'manifold_get_graph',
    description: 'Inspect the compiled execution graph nodes, routes, and live parameter values.',
    inputSchema: { type: 'object', properties: {} },
    annotations: { readOnlyHint: true },
    execute: () => JSON.stringify(getGraphSummary()),
  },
  {
    name: 'manifold_set_parameter',
    description: 'Set a declared Device parameter lock-free by path (e.g. /brightness).',
    inputSchema: {
      type: 'object',
      properties: {
        path: { type: 'string', description: 'Parameter path starting with /' },
        value: { type: 'number', description: 'Numeric value within control min..max' },
      },
      required: ['path', 'value'],
    },
    execute: async ({ path, value }) => {
      const p = path.startsWith('/') ? path : `/${path}`;
      await runtime.request({ operation: 'parameter.set', path: p, value: Number(value) });
      return JSON.stringify({ ok: true, path: p, value: Number(value) });
    },
  },
  {
    name: 'manifold_send_note',
    description: 'Trigger a timed MIDI note into the active Manifold instrument.',
    inputSchema: {
      type: 'object',
      properties: {
        note: { type: 'number', description: 'MIDI note number 0-127 (60 = C4)' },
        durationMs: { type: 'number', description: 'Note length in milliseconds (default 280)' },
      },
      required: ['note'],
    },
    execute: async ({ note, durationMs = 280 }) => {
      if (!host?.ready) await startAudio();
      const owner = 'webmcp:' + Date.now();
      await runtime.request({
        operation: 'event.send',
        event: { type: 'note-on', note, velocity: 104, owner },
        origin: 'agent',
      });
      setTimeout(
        () => {
          void runtime
            ?.request({
              operation: 'event.send',
              event: { type: 'note-off', note, owner },
              origin: 'agent',
            })
            .catch(() => {});
        },
        Math.max(40, durationMs),
      );
      return JSON.stringify({ ok: true, note, name: midiName(note), durationMs });
    },
  },
  {
    name: 'manifold_get_skill',
    description:
      'Return the complete Manifold Agent Skill (SKILL.md) covering installation, Device authoring, browser/iframe hosting, custom Rust nodes, and CLAP/VST3 export.',
    inputSchema: { type: 'object', properties: {} },
    annotations: { readOnlyHint: true },
    execute: () => manifoldSkillMd,
  },
];

// Register onto native WebMCP (navigator.modelContext) when the visitor's browser supports it
let webMcpRegistered = false;
async function initWebMcp() {
  const mc = navigator.modelContext || document.modelContext;
  if (mc && typeof mc.registerTool === 'function') {
    try {
      for (const tool of TOOL_DEFS) {
        await mc.registerTool(tool);
      }
      webMcpRegistered = true;
      mcpBadge.textContent = `WebMCP · ${TOOL_DEFS.length} tools`;
      return;
    } catch {
      // Fall through cleanly
    }
  }
  mcpBadge.textContent = `${TOOL_DEFS.length} tools`;
}
void initWebMcp();

// --- Interactive Command Console ---
let docsCache = null;
async function getHandbookTopics() {
  if (docsCache) return docsCache;
  try {
    const r = await fetch('/learn/manifest.json');
    if (r.ok) {
      const data = await r.json();
      docsCache = data.pages || data.topics || [];
      return docsCache;
    }
  } catch {
    /* ignore */
  }
  return [];
}

function parseNoteToken(tok) {
  if (/^\d+$/.test(tok)) return Math.max(0, Math.min(127, Number(tok)));
  const m = tok.toUpperCase().match(/^([A-G])(#?)(-?\d)$/);
  if (!m) return null;
  const idx = NOTE_NAMES.indexOf(m[1] + m[2]);
  return idx >= 0 ? (Number(m[3]) + 1) * 12 + idx : null;
}

function selectPreset(p) {
  activePreset = p;
  fileNameEl.textContent = p.file;
  presetBar
    .querySelectorAll('.preset-tab')
    .forEach((x) => x.classList.toggle('on', x.dataset.id === p.id));
  setSource(p.source);
  void applySource(p.source);
}

function setThemeById(id) {
  const idx = THEMES.findIndex((x) => x.id === id);
  if (idx < 0) return false;
  themeIdx = idx;
  theme = THEMES[idx].id;
  document.documentElement.dataset.theme = theme;
  btnTheme.textContent = THEMES[idx].label;
  cmView.dispatch({ effects: themeCompartment.reconfigure(cmThemeExt(theme)) });
  return true;
}

async function runConsoleCommand(raw) {
  const line = raw.trim();
  if (!line) return;
  cmdHistory.unshift(line);
  cmdHistoryIdx = -1;
  logLine(`> ${line}`, { cls: 'cmd' });

  const [cmdRaw, ...rest] = line.split(/\s+/);
  const cmd = cmdRaw.toLowerCase();
  const arg = rest.join(' ');

  if (cmd === 'help' || cmd === '?') {
    logLine('play | stop | chord               Control Rust/WASM audio or send Cm9 MIDI chord', {
      tag: 'HELP',
    });
    logLine('presets | load <name>             Switch Device preset', { tag: 'HELP' });
    logLine('primitives [query]                Search all 110 manifold DSP primitives', {
      tag: 'HELP',
    });
    logLine('params | set <path> <val>         Inspect or set live Device controls', {
      tag: 'HELP',
    });
    logLine('note <C4|60> [ms]                 Send a MIDI note into the Device', { tag: 'HELP' });
    logLine('graph | goto <nodeId>             Inspect compiled graph or jump to code', {
      tag: 'HELP',
    });
    logLine('docs [query] | skill | mcp        Handbook topics, copy SKILL.md, WebMCP tools', {
      tag: 'HELP',
    });
    logLine('theme [tokyo|slate|paper] | clear Switch theme or clear console', { tag: 'HELP' });
    return;
  }
  if (cmd === 'clear') {
    consoleLog.innerHTML = '';
    return;
  }
  if (cmd === 'play' || cmd === 'run') {
    await startAudio();
    return;
  }
  if (cmd === 'stop') {
    await stopAudio();
    return;
  }
  if (cmd === 'chord') {
    if (!hasMidiInput()) {
      logLine('Active Device has no MIDI input.', { cls: 'err' });
      return;
    }
    const parsed = rest.map(parseNoteToken).filter((n) => n != null);
    await sendTestChord(parsed.length ? parsed : TEST_CHORD);
    return;
  }
  if (cmd === 'presets' || cmd === 'ls') {
    logLine(PRESETS.map((p) => `${p.id} (${p.file})`).join(' · '), { tag: 'LIST' });
    return;
  }
  if (cmd === 'load') {
    const p = PRESETS.find(
      (x) => x.id.includes(arg.toLowerCase()) || x.label.toLowerCase().includes(arg.toLowerCase()),
    );
    if (!p) {
      logLine(`Unknown preset "${arg}". Try: ${PRESETS.map((x) => x.id).join(', ')}`, {
        cls: 'err',
      });
      return;
    }
    selectPreset(p);
    logLine(`Loaded ${p.file}`, { tag: 'SWAP' });
    return;
  }
  if (cmd === 'primitives' || cmd === 'prims') {
    const list = listPrimitives(arg);
    if (!list.length) {
      logLine(`No primitives matching "${arg}".`, { cls: 'dim' });
      return;
    }
    const shown = list
      .slice(0, 24)
      .map((p) => p.name)
      .join(', ');
    logLine(
      `${list.length} match${list.length === 1 ? '' : 'es'}: ${shown}${list.length > 24 ? ' …' : ''}`,
      { tag: 'DSP' },
    );
    return;
  }
  if (cmd === 'params') {
    const params = runtime?.presentation().parameters ?? [];
    if (!params.length) {
      logLine('No declared controls on this Device.', { cls: 'dim' });
      return;
    }
    for (const p of params) {
      logLine(`${p.path.padEnd(14)} = ${Number(p.value).toFixed(2)}  [${p.min}..${p.max}]`, {
        tag: 'CTRL',
      });
    }
    return;
  }
  if (cmd === 'set') {
    const [p, v] = rest;
    if (!p || v == null || !Number.isFinite(Number(v))) {
      logLine('Usage: set /brightness 3200', { cls: 'err' });
      return;
    }
    const path = p.startsWith('/') ? p : `/${p}`;
    try {
      await runtime.request({ operation: 'parameter.set', path, value: Number(v) });
      logLine(`${path} -> ${v}`, { tag: 'CTRL' });
    } catch (e) {
      logLine(e.message || String(e), { cls: 'err' });
    }
    return;
  }
  if (cmd === 'note') {
    const n = parseNoteToken(rest[0] || 'C4');
    const ms = Number(rest[1]) || 300;
    if (n == null) {
      logLine('Usage: note C4 [ms] or note 60 [ms]', { cls: 'err' });
      return;
    }
    if (!hasMidiInput()) {
      logLine('Active Device has no MIDI input.', { cls: 'err' });
      return;
    }
    await TOOL_DEFS.find((t) => t.name === 'manifold_send_note').execute({
      note: n,
      durationMs: ms,
    });
    logLine(`Sent ${midiName(n)} (${n}) for ${ms} ms`, { tag: 'MIDI' });
    return;
  }
  if (cmd === 'graph') {
    const g = getGraphSummary();
    if (!g) return;
    logLine(`Nodes: ${g.nodes.map((n) => `${n.type}#${n.id}`).join(', ')}`, { tag: 'GRAPH' });
    logLine(`Routes: ${g.routes.join('  ')}`, { tag: 'GRAPH', cls: 'dim' });
    logLine('Tip: run `goto <id>` (e.g. `goto 5`) to jump straight to a node in source.', {
      cls: 'dim',
    });
    return;
  }
  if (cmd === 'goto') {
    const id = Number(arg);
    const loc = runtime?.snapshot().nodeSources?.[id]?.[0];
    if (!loc || !Number.isInteger(loc.from)) {
      logLine(`No source location for node #${arg}.`, { cls: 'err' });
      return;
    }
    focusSourceRange(loc.from, loc.to);
    logLine(`Jumped to node #${id}: ${loc.excerpt || ''}`, { tag: 'GRAPH' });
    return;
  }
  if (cmd === 'docs') {
    const topics = await getHandbookTopics();
    const q = arg.toLowerCase();
    const matches = topics.filter(
      (t) =>
        !q || (t.title || '').toLowerCase().includes(q) || (t.slug || '').toLowerCase().includes(q),
    );
    if (!matches.length) {
      logLine(
        'Open skills/manifold/SKILL.md or docs/custom-nodes.md in the repository for full documentation.',
        { tag: 'DOCS' },
      );
      return;
    }
    for (const item of matches.slice(0, 6)) {
      const row = document.createElement('div');
      row.className = 'c-line';
      const tag = document.createElement('span');
      tag.className = 'c-tag wasm';
      tag.textContent = 'DOCS';
      const a = document.createElement('a');
      a.className = 'c-link';
      a.href = item.path || `/learn/${item.slug}/`;
      a.textContent = item.title || item.slug;
      row.append(
        tag,
        document.createTextNode(' '),
        a,
        document.createTextNode(item.summary ? ` — ${item.summary}` : ''),
      );
      consoleLog.appendChild(row);
    }
    consoleLog.scrollTop = consoleLog.scrollHeight;
    return;
  }
  if (cmd === 'skill') {
    btnCopySkill.click();
    logLine(
      'Install directly without dev server: npm install @shamanicarts/manifold @shamanicarts/manifold-ui-web',
      { tag: 'SKILL', cls: 'dim' },
    );
    logLine(
      'Web & iframes: startInstrument(device) / startEffect(fx, { input }). Native: ./scripts/build-clap.sh / build-vst3.sh',
      { tag: 'SKILL', cls: 'dim' },
    );
    return;
  }
  if (cmd === 'mcp' || cmd === 'webmcp') {
    logLine(
      `navigator.modelContext: ${webMcpRegistered ? 'ACTIVE (registered)' : 'browser API unavailable — tools active via console'}`,
      { tag: 'MCP' },
    );
    for (const t of TOOL_DEFS) {
      logLine(`${t.name} — ${t.description}`, { tag: 'MCP', cls: 'dim' });
    }
    return;
  }
  if (cmd === 'theme') {
    if (!arg) {
      btnTheme.click();
      logLine(`Theme -> ${theme}`, { tag: 'UI', cls: 'dim' });
    } else if (setThemeById(arg.toLowerCase())) {
      logLine(`Theme -> ${theme}`, { tag: 'UI', cls: 'dim' });
    } else {
      logLine('Themes: tokyo, slate, paper', { cls: 'err' });
    }
    return;
  }
  logLine(`Unknown command "${cmd}". Type \`help\` for commands.`, { cls: 'err' });
}

consoleForm.addEventListener('submit', (e) => {
  e.preventDefault();
  const val = consoleInput.value;
  consoleInput.value = '';
  void runConsoleCommand(val);
});
consoleInput.addEventListener('keydown', (e) => {
  if (e.key === 'ArrowUp' && cmdHistory.length) {
    e.preventDefault();
    cmdHistoryIdx = Math.min(cmdHistory.length - 1, cmdHistoryIdx + 1);
    consoleInput.value = cmdHistory[cmdHistoryIdx];
  } else if (e.key === 'ArrowDown') {
    e.preventDefault();
    cmdHistoryIdx = Math.max(-1, cmdHistoryIdx - 1);
    consoleInput.value = cmdHistoryIdx >= 0 ? cmdHistory[cmdHistoryIdx] : '';
  }
});
btnHelpCmd.addEventListener('click', () => {
  void runConsoleCommand('help');
});
btnClearCmd.addEventListener('click', () => {
  consoleLog.innerHTML = '';
});

// Theme cycler
btnTheme.addEventListener('click', () => {
  const next = THEMES[(themeIdx + 1) % THEMES.length];
  setThemeById(next.id);
});

// One-click Copy Agent Skill (`SKILL.md`)
btnCopySkill.addEventListener('click', async () => {
  try {
    await navigator.clipboard.writeText(manifoldSkillMd);
    btnCopySkill.classList.add('copied');
    btnCopySkill.textContent = 'Skill Copied';
    logLine(`Copied SKILL.md (${manifoldSkillMd.length} chars) — paste into your agent`, {
      tag: 'SKILL',
    });
    setStatus(
      'Copied Manifold SKILL.md — paste to your agent or save to .agents/skills/manifold/SKILL.md',
    );
    setTimeout(() => {
      btnCopySkill.classList.remove('copied');
      btnCopySkill.textContent = 'Copy Skill';
    }, 2000);
  } catch {
    setStatus('Clipboard unavailable in this context.', true);
  }
});

btnAudio.addEventListener('click', () => {
  if (host?.ready) void stopAudio();
  else void startAudio();
});

btnApply.addEventListener('click', () => {
  void applySource(getSource());
});

btnAuto.addEventListener('click', () => {
  autoApply = !autoApply;
  btnAuto.classList.toggle('active', autoApply);
  if (autoApply && getSource() !== lastAppliedSource) {
    void applySource(getSource(), { quiet: true });
  }
});

btnReset.addEventListener('click', () => {
  setSource(activePreset.source);
  void applySource(activePreset.source);
});

btnCopy.addEventListener('click', async () => {
  try {
    await navigator.clipboard.writeText(getSource());
    const prev = btnCopy.textContent;
    btnCopy.textContent = 'Copied';
    setTimeout(() => {
      btnCopy.textContent = prev;
    }, 1200);
  } catch {
    setStatus('Clipboard unavailable in this context.', true);
  }
});

btnExport.addEventListener('click', () => {
  if (!runtime) return;
  const json = JSON.stringify(runtime.save(), null, 2);
  const blob = new Blob([json], { type: 'application/json' });
  const url = URL.createObjectURL(blob);
  const a = document.createElement('a');
  a.href = url;
  a.download = `${activePreset.id}.manifold.json`;
  a.click();
  URL.revokeObjectURL(url);
});

// Preset tabs
PRESETS.forEach((p, idx) => {
  const b = document.createElement('button');
  b.type = 'button';
  b.role = 'tab';
  b.dataset.id = p.id;
  b.className = `preset-tab${idx === 0 ? ' on' : ''}`;
  b.textContent = p.label;
  b.addEventListener('click', () => selectPreset(p));
  presetBar.appendChild(b);
});

// Boot initial preset + concise welcome line
logLine(
  'Manifold experiment bench ready. Device Face above is rendered live from the ES module via @shamanicarts/manifold-ui-web/project-view.',
  { tag: 'INFO', cls: 'dim' },
);
logLine(
  'Type `help` for interactive commands, `primitives delay` to browse 110 DSP nodes, `skill` for agent setup, or `mcp` for WebMCP tools.',
  { cls: 'dim' },
);
void applySource(activePreset.source);

// Calibrated Dual Oscilloscope + Log-FFT Spectrum
function drawScope() {
  const dpr = Math.min(window.devicePixelRatio || 1, 2);
  const w = scopeCanvas.clientWidth || 360;
  const h = scopeCanvas.clientHeight || 112;
  if (scopeCanvas.width !== Math.round(w * dpr) || scopeCanvas.height !== Math.round(h * dpr)) {
    scopeCanvas.width = Math.round(w * dpr);
    scopeCanvas.height = Math.round(h * dpr);
  }
  const ctx = scopeCanvas.getContext('2d');
  ctx.setTransform(dpr, 0, 0, dpr, 0, 0);

  const isLight = theme === 'paper';
  const isTokyo = theme === 'tokyo';
  ctx.fillStyle = isLight ? '#fbfcfd' : isTokyo ? '#11121a' : '#111419';
  ctx.fillRect(0, 0, w, h);

  ctx.strokeStyle = isLight
    ? 'rgba(20, 30, 45, 0.08)'
    : isTokyo
      ? 'rgba(122, 162, 247, 0.09)'
      : 'rgba(215, 225, 240, 0.08)';
  ctx.lineWidth = 1;
  ctx.beginPath();
  for (const frac of [0.25, 0.5, 0.75]) {
    const y = Math.round(h * frac) + 0.5;
    ctx.moveTo(0, y);
    ctx.lineTo(w, y);
  }
  for (let i = 1; i < 8; i++) {
    const x = Math.round((w / 8) * i) + 0.5;
    ctx.moveTo(x, 0);
    ctx.lineTo(x, h);
  }
  ctx.stroke();

  ctx.font = '10px "IBM Plex Mono", monospace';
  ctx.fillStyle = isLight
    ? 'rgba(40, 52, 68, 0.42)'
    : isTokyo
      ? 'rgba(134, 146, 196, 0.44)'
      : 'rgba(180, 195, 212, 0.34)';
  ctx.fillText('0 dB', 6, 12);
  ctx.fillText('-24', 6, h * 0.5 - 3);
  ctx.fillText('-48', 6, h - 5);

  if (analyser && host?.ready) {
    analyser.getFloatFrequencyData(fftBuf);
    const bars = 64;
    const barW = w / bars;
    ctx.fillStyle = isLight
      ? 'rgba(99, 71, 199, 0.17)'
      : isTokyo
        ? 'rgba(187, 154, 247, 0.25)'
        : 'rgba(143, 174, 255, 0.20)';
    for (let i = 0; i < bars; i++) {
      const bin = Math.min(
        fftBuf.length - 1,
        Math.floor(Math.pow(i / bars, 2.2) * (fftBuf.length * 0.65)) + 1,
      );
      const norm = Math.max(0, Math.min(1, (fftBuf[bin] + 96) / 76));
      const bh = norm * (h * 0.84);
      if (bh > 1) ctx.fillRect(i * barW, h - bh, Math.max(1, barW - 1), bh);
    }

    analyser.getFloatTimeDomainData(scopeBuf);
    let peak = 0;
    for (let i = 0; i < scopeBuf.length; i++) {
      const a = Math.abs(scopeBuf[i]);
      if (a > peak) peak = a;
    }
    const db = peak > 1e-5 ? 20 * Math.log10(peak) : -Infinity;
    const pct = Number.isFinite(db) ? Math.max(0, Math.min(100, ((db + 60) / 60) * 100)) : 0;
    meterFill.style.width = `${pct.toFixed(0)}%`;
    dbReadout.textContent = Number.isFinite(db) ? `${db.toFixed(1)} dB` : '-inf dB';

    let start = 0;
    for (let i = 1; i < 512; i++) {
      if (scopeBuf[i - 1] <= 0 && scopeBuf[i] > 0) {
        start = i;
        break;
      }
    }
    ctx.strokeStyle = isLight ? '#2b5ea8' : isTokyo ? '#7dcfff' : '#82d9d0';
    ctx.lineWidth = 1.75;
    ctx.beginPath();
    const len = 512;
    for (let i = 0; i < len; i++) {
      const x = (i / (len - 1)) * w;
      const y = h * 0.5 - scopeBuf[start + i] * (h * 0.44);
      if (i === 0) ctx.moveTo(x, y);
      else ctx.lineTo(x, y);
    }
    ctx.stroke();
  } else {
    ctx.strokeStyle = isLight
      ? 'rgba(43, 94, 168, 0.30)'
      : isTokyo
        ? 'rgba(125, 207, 255, 0.30)'
        : 'rgba(130, 217, 208, 0.28)';
    ctx.lineWidth = 1;
    ctx.beginPath();
    ctx.moveTo(0, h * 0.5 + 0.5);
    ctx.lineTo(w, h * 0.5 + 0.5);
    ctx.stroke();
  }
  requestAnimationFrame(drawScope);
}
window.addEventListener('resize', () => {
  projectView?.paint?.();
});
requestAnimationFrame(drawScope);
