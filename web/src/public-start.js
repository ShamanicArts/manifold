import '@fontsource/ibm-plex-mono/400.css';
import '@fontsource/ibm-plex-mono/600.css';
import '@fontsource-variable/ibm-plex-sans';
import '@fontsource-variable/space-grotesk';
import '@shamanicarts/manifold/ui/project-view.css';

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
import { decodeMidiControl } from '../../packages/manifold/midi-control.js';
import { inspectDeviceSource } from '../../packages/manifold/source-lint.js';
import { mountProjectView } from '@shamanicarts/manifold/ui/project-view';

import manifoldSkillMd from '../../skills/manifold/SKILL.md?raw';
import { WORKBENCH_PRESETS } from './workbench-presets.js';

const PRESETS = WORKBENCH_PRESETS;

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
const btnLint = document.getElementById('btnLint');
const btnAuto = document.getElementById('btnAuto');
const btnReset = document.getElementById('btnReset');
const btnCopy = document.getElementById('btnCopy');
const btnExport = document.getElementById('btnExport');
const btnApply = document.getElementById('btnApply');
const btnMidi = document.getElementById('btnMidi');
const midiSelect = document.getElementById('midiSelect');
const midiActivity = document.getElementById('midiActivity');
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

// --- Hardware Web MIDI Input (All ports or selected port, live hot-plug) ---
let midiAccess = null;
let midiSelectedId = '__all__';
const midiBoundPorts = new Set();
let midiPulseTimer = null;

function pulseMidiLed() {
  btnMidi?.classList.add('midi-pulse');
  clearTimeout(midiPulseTimer);
  midiPulseTimer = setTimeout(() => btnMidi?.classList.remove('midi-pulse'), 90);
}

function showMidiActivity(text, live = true) {
  if (!midiActivity) return;
  midiActivity.textContent = text;
  midiActivity.classList.toggle('live', live);
}

let audioStartPromise = null;
let midiWaitingForAudioGesture = false;

function armOneShotAudioUnlock() {
  if (midiWaitingForAudioGesture) return;
  midiWaitingForAudioGesture = true;
  const unlock = () => {
    midiWaitingForAudioGesture = false;
    window.removeEventListener('pointerdown', unlock, true);
    window.removeEventListener('keydown', unlock, true);
    if (!host?.ready) {
      void startAudio();
    } else if (audioCtx?.state === 'suspended') {
      void audioCtx.resume().catch(() => {});
    }
  };
  window.addEventListener('pointerdown', unlock, true);
  window.addEventListener('keydown', unlock, true);
}

function handleHardwareMidiMessage(port, msg) {
  const event = decodeMidiControl(msg.data, 'midi:' + port.id);
  if (!event) return;
  pulseMidiLed();
  const label =
    event.type === 'note-on'
      ? `${midiName(event.note)} v${event.velocity}`
      : event.type === 'note-off'
        ? `${midiName(event.note)} off`
        : event.type === 'control-change'
          ? `CC${event.controller} ${event.value}`
          : event.type;
  if (!hasMidiInput()) {
    showMidiActivity(`${label} (FX has no MIDI in)`, false);
    return;
  }
  const dispatch = async () => {
    if (!host?.ready) {
      if (event.type !== 'note-on') return;
      const started = await startAudio({ timeoutMs: 250 });
      if (!started) {
        showMidiActivity(`${label} — click page or ▶ PLAY for audio`, false);
        armOneShotAudioUnlock();
        return;
      }
    }
    if (audioCtx?.state === 'suspended') {
      const resumed = await Promise.race([
        audioCtx
          .resume()
          .then(() => audioCtx.state === 'running')
          .catch(() => false),
        new Promise((resolve) => setTimeout(() => resolve(false), 150)),
      ]);
      if (!resumed) {
        showMidiActivity(`${label} — click page or ▶ PLAY for audio`, false);
        armOneShotAudioUnlock();
        return;
      }
    }
    showMidiActivity(label, true);
    await runtime?.request({ operation: 'event.send', event, origin: 'midi' });
  };
  void dispatch().catch((err) => {
    logLine(`MIDI send failed: ${err?.message || err}`, { tag: 'MIDI', cls: 'err' });
  });
}

function unbindMidiPorts() {
  for (const port of midiBoundPorts) {
    port.onmidimessage = null;
  }
  midiBoundPorts.clear();
}

function refreshMidiInputs() {
  if (!midiAccess) return;
  unbindMidiPorts();
  const inputs = [...midiAccess.inputs.values()].filter((p) => p.state !== 'disconnected');
  midiSelect.innerHTML = '';
  const allOpt = document.createElement('option');
  allOpt.value = '__all__';
  allOpt.textContent = inputs.length ? `All MIDI (${inputs.length})` : 'No MIDI devices found';
  midiSelect.append(allOpt);
  for (const port of inputs) {
    const opt = document.createElement('option');
    opt.value = port.id;
    opt.textContent = port.name || port.manufacturer || `MIDI ${port.id}`;
    midiSelect.append(opt);
  }
  const offOpt = document.createElement('option');
  offOpt.value = '__off__';
  offOpt.textContent = 'Disconnect MIDI';
  midiSelect.append(offOpt);

  if (midiSelectedId !== '__all__' && midiSelectedId !== '__off__') {
    if (!inputs.some((p) => p.id === midiSelectedId)) {
      midiSelectedId = '__all__';
    }
  }
  midiSelect.value = midiSelectedId;
  midiSelect.disabled = false;

  const activePorts =
    midiSelectedId === '__off__'
      ? []
      : midiSelectedId === '__all__'
        ? inputs
        : inputs.filter((p) => p.id === midiSelectedId);

  for (const port of activePorts) {
    port.onmidimessage = (msg) => handleHardwareMidiMessage(port, msg);
    midiBoundPorts.add(port);
    if (port.connection !== 'open' && typeof port.open === 'function') {
      void port.open().catch((err) => {
        logLine(`Could not open MIDI port "${port.name}": ${err?.message || err}`, {
          tag: 'MIDI',
          cls: 'err',
        });
      });
    }
  }
  const connected = activePorts.length > 0;
  const shortPortLabel =
    activePorts.length === 1
      ? `MIDI: ${(activePorts[0].name || activePorts[0].id).slice(0, 18)}`
      : `MIDI On (${activePorts.length})`;
  btnMidi.classList.toggle('midi-on', connected);
  btnMidi.innerHTML = `<span class="midi-dot" id="midiDot"></span>${connected ? shortPortLabel : 'Connect MIDI'}`;
  btnMidi.title = connected
    ? `MIDI connected: ${activePorts.map((p) => p.name || p.id).join(', ')} (click to re-scan / unlock audio)`
    : inputs.length
      ? 'MIDI disconnected — pick an input or click Connect MIDI'
      : 'Web MIDI active — plug in a USB/virtual MIDI controller';
  showMidiActivity(
    connected
      ? `${activePorts.length} port${activePorts.length === 1 ? '' : 's'} live`
      : midiSelectedId === '__off__'
        ? 'disconnected'
        : 'waiting for device',
    connected,
  );
}

async function connectWebMidi({ silent = false, fromUserGesture = true } = {}) {
  if (typeof navigator === 'undefined' || typeof navigator.requestMIDIAccess !== 'function') {
    if (!silent) {
      setStatus('Web MIDI is not supported in this browser (use Chromium/Chrome/Edge)', true);
      logLine('Web MIDI unavailable (navigator.requestMIDIAccess not supported)', {
        tag: 'MIDI',
        cls: 'err',
      });
    }
    showMidiActivity('unsupported browser', false);
    return;
  }
  if (fromUserGesture) {
    // Clicking Connect MIDI is a user gesture — unlock Web Audio too so hardware keys sound right away!
    if (!host?.ready) {
      void startAudio().catch(() => {});
    } else if (audioCtx?.state === 'suspended') {
      void audioCtx.resume().catch(() => {});
    }
  }
  if (midiAccess) {
    if (midiSelectedId === '__off__') {
      midiSelectedId = '__all__';
    }
    refreshMidiInputs();
    const names = [...midiBoundPorts].map((p) => p.name || p.id);
    if (!silent) {
      logLine(
        names.length
          ? `Hardware MIDI live: ${names.join(', ')}`
          : 'Web MIDI active — no MIDI inputs detected yet',
        { tag: 'MIDI', cls: names.length ? '' : 'dim' },
      );
    }
    return;
  }
  try {
    midiAccess = await navigator.requestMIDIAccess({ sysex: false });
    midiSelectedId = '__all__';
    midiAccess.onstatechange = () => {
      refreshMidiInputs();
    };
    refreshMidiInputs();
    const names = [...midiBoundPorts].map((p) => p.name || p.id);
    if (names.length) {
      logLine(`Web MIDI connected: ${names.join(', ')}`, { tag: 'MIDI' });
      if (!silent)
        setStatus(`MIDI connected (${names.length} input${names.length === 1 ? '' : 's'})`);
    } else if (!silent) {
      logLine('Web MIDI enabled — waiting for a MIDI controller to connect', {
        tag: 'MIDI',
        cls: 'dim',
      });
      setStatus('Web MIDI enabled — plug in a MIDI controller');
    }
  } catch (err) {
    if (!silent) {
      setStatus(`Web MIDI access denied: ${err?.message || err}`, true);
      showMidiActivity('access denied', false);
      logLine(`Web MIDI error: ${err?.message || err}`, { tag: 'MIDI', cls: 'err' });
    }
  }
}

btnMidi?.addEventListener('click', () => {
  void connectWebMidi({ silent: false, fromUserGesture: true });
});
midiSelect?.addEventListener('change', () => {
  midiSelectedId = midiSelect.value;
  refreshMidiInputs();
  if (midiSelectedId === '__off__') {
    logLine('Hardware MIDI disconnected', { tag: 'MIDI', cls: 'dim' });
  } else {
    const names = [...midiBoundPorts].map((p) => p.name || p.id);
    logLine(`MIDI input: ${names.join(', ') || 'none'}`, { tag: 'MIDI' });
  }
});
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

// --- Inline error & lint warning line highlights ---
const setErrorLineEffect = StateEffect.define();
const setWarnLinesEffect = StateEffect.define();
const errorLineDeco = Decoration.line({ class: 'cm-error-line' });
const warnLineDeco = Decoration.line({ class: 'cm-warn-line' });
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
const warnLinesField = StateField.define({
  create: () => Decoration.none,
  update(decos, tr) {
    decos = decos.map(tr.changes);
    for (const e of tr.effects) {
      if (e.is(setWarnLinesEffect)) {
        const nums = [...new Set(e.value ?? [])]
          .filter((n) => Number.isInteger(n) && n >= 1 && n <= tr.state.doc.lines)
          .sort((a, b) => a - b);
        if (!nums.length) return Decoration.none;
        return Decoration.set(nums.map((n) => warnLineDeco.range(tr.state.doc.line(n).from)));
      }
    }
    return decos;
  },
  provide: (f) => EditorView.decorations.from(f),
});

function setErrorLine(lineNum) {
  cmView.dispatch({ effects: setErrorLineEffect.of(lineNum) });
}
function setWarnLines(lineNums) {
  cmView.dispatch({ effects: setWarnLinesEffect.of(lineNums) });
}
function focusEditorLine(lineNum) {
  const clamped = Math.max(1, Math.min(cmView.state.doc.lines, lineNum));
  const line = cmView.state.doc.line(clamped);
  focusSourceRange(line.from, line.to);
}

let lastLintReport = {
  source: 'device-source',
  score: 100,
  ok: true,
  errorCount: 0,
  warningCount: 0,
  issues: [],
};

function runSourceLint(source, { verbose = false } = {}) {
  const snap = runtime?.snapshot?.();
  lastLintReport = inspectDeviceSource(source, {
    project: runtime?.project ?? null,
    view: snap?.view ?? null,
  });
  const count = lastLintReport.issues.length;
  setWarnLines(lastLintReport.issues.map((i) => i.line));
  if (btnLint) {
    btnLint.textContent = count === 0 ? '0 lints' : `${count} lint${count === 1 ? '' : 's'}`;
    btnLint.classList.toggle('lint-ok', count === 0);
    btnLint.classList.toggle('lint-warn', count > 0 && lastLintReport.errorCount === 0);
    btnLint.classList.toggle('lint-err', lastLintReport.errorCount > 0);
    btnLint.title =
      count === 0
        ? 'Script validator: 100/100 (0 smells)'
        : `Script validator: ${lastLintReport.score}/100 (${count} issue${count === 1 ? '' : 's'}) — click to inspect`;
  }
  if (verbose) printLintReport(lastLintReport);
  return lastLintReport;
}

function printLintReport(report) {
  if (!report.issues.length) {
    logLine(`Script validator: PASS (100/100, 0 smells)`, { tag: 'LINT' });
    return;
  }
  logLine(
    `Script validator: ${report.score}/100 (${report.errorCount} error${report.errorCount === 1 ? '' : 's'}, ${report.warningCount} warning${report.warningCount === 1 ? '' : 's'})`,
    { tag: 'LINT', cls: report.errorCount ? 'err' : '' },
  );
  for (const iss of report.issues) {
    const row = document.createElement('div');
    row.className = `c-line ${iss.severity === 'error' ? 'err' : ''}`.trim();
    const tag = document.createElement('span');
    tag.className = 'c-tag ctrl';
    tag.textContent = iss.code;
    const link = document.createElement('span');
    link.className = 'c-link';
    link.textContent = `L${iss.line}`;
    link.addEventListener('click', () => focusEditorLine(iss.line));
    row.append(
      tag,
      document.createTextNode(' '),
      link,
      document.createTextNode(` ${iss.message} — ${iss.suggestion}`),
    );
    consoleLog.appendChild(row);
  }
  while (consoleLog.children.length > 120) consoleLog.firstElementChild.remove();
  consoleLog.scrollTop = consoleLog.scrollHeight;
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
      warnLinesField,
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

// --- Real Manifold Device Face via @shamanicarts/manifold/ui/project-view ---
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
      setParameterBatch: (edits) => host.setParameterBatch(edits),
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
    const lintReport = runSourceLint(source);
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
      setStatus(
        lintReport.issues.length
          ? `Compiled with ${lintReport.issues.length} lint warning${lintReport.issues.length === 1 ? '' : 's'} — click lint badge or press ▶ PLAY`
          : 'Compiled cleanly — press ▶ PLAY to boot manifold.wasm',
      );
    }
    return { ok: true, nodes: nCount, ms: Number(ms) };
  } catch (err) {
    setErrorLine(parseErrorLine(err));
    const msg = err?.message || String(err);
    setStatus(msg, true);
    return { ok: false, error: msg };
  }
}

async function mountHost({ timeoutMs = 0 } = {}) {
  if (!audioCtx) {
    const AudioCtx = window.AudioContext || window.webkitAudioContext;
    audioCtx = new AudioCtx({ latencyHint: 'interactive' });
    analyser = audioCtx.createAnalyser();
    analyser.fftSize = 2048;
    analyser.smoothingTimeConstant = 0.78;
    fftBuf = new Float32Array(analyser.frequencyBinCount);
  }
  if (audioCtx.state === 'suspended') {
    if (timeoutMs > 0) {
      const resumed = await Promise.race([
        audioCtx
          .resume()
          .then(() => audioCtx.state === 'running')
          .catch(() => false),
        new Promise((resolve) => setTimeout(() => resolve(false), timeoutMs)),
      ]);
      if (!resumed) return false;
    } else {
      await audioCtx.resume();
    }
  }
  host = new BrowserGraphHost(audioCtx, { execution: 'prepared' });
  await host.prepare(runtime.project);
  host.connectOutput('audio', analyser);
  analyser.connect(audioCtx.destination);
  btnAudio.textContent = '■ STOP';
  btnAudio.classList.add('live');
  scopeBadge.textContent = `${(audioCtx.sampleRate / 1000).toFixed(0)} kHz`;
  return true;
}

async function startAudio({ timeoutMs = 0 } = {}) {
  if (host?.ready) return true;
  if (audioStartPromise) return audioStartPromise;
  audioStartPromise = (async () => {
    try {
      const ok = await mountHost({ timeoutMs });
      if (!ok) return false;
      logLine(`manifold.wasm active @ ${audioCtx.sampleRate} Hz`, { tag: 'WASM' });
      setStatus(`Running inside manifold.wasm (${audioCtx.sampleRate} Hz)`);
      return true;
    } catch (err) {
      setStatus(err?.message || String(err), true);
      return false;
    } finally {
      audioStartPromise = null;
    }
  })();
  return audioStartPromise;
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
    name: 'manifold_lint_source',
    description:
      'Run the Manifold script validator on the active editor source (catches magic enum integers, dynamic control loops, duplicated group titles, crowded rows, orphaned controls, and oversized graphs).',
    inputSchema: { type: 'object', properties: {} },
    annotations: { readOnlyHint: true },
    execute: () => JSON.stringify(runSourceLint(getSource())),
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

let presetSelectEl = null;
let presetCountEl = null;
let presetSummaryEl = null;

function selectPreset(p) {
  activePreset = p;
  const idx = PRESETS.indexOf(p);
  fileNameEl.textContent = p.file;
  if (presetSelectEl) presetSelectEl.value = p.id;
  if (presetCountEl && idx >= 0) presetCountEl.textContent = `${idx + 1} / ${PRESETS.length}`;
  if (presetSummaryEl) presetSummaryEl.textContent = p.summary ?? '';
  if (typeof window !== 'undefined' && window.history?.replaceState) {
    const url = new URL(window.location.href);
    url.searchParams.set('preset', p.id);
    window.history.replaceState(null, '', url);
  }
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
    logLine(
      'lint                              Validate script for smells (magic ints, loops, layout)',
      {
        tag: 'HELP',
      },
    );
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
  if (cmd === 'lint' || cmd === 'validate') {
    runSourceLint(getSource(), { verbose: true });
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
      'Install directly from JSR: pnpm add jsr:@shamanicarts/manifold (or bunx jsr add --bun @shamanicarts/manifold)',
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

btnLint?.addEventListener('click', () => {
  runSourceLint(getSource(), { verbose: true });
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
  // Auto-connect hardware Web MIDI on startup (matching standalone Manifold VST shells)
  void connectWebMidi({ silent: true, fromUserGesture: false });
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

// Categorized Mini-VST preset picker (prev/next + optgroup dropdown + summary)
const prevBtn = document.createElement('button');
prevBtn.type = 'button';
prevBtn.className = 'preset-nav-btn';
prevBtn.title = 'Previous mini-VST';
prevBtn.textContent = '◀';
prevBtn.addEventListener('click', () => {
  const idx = PRESETS.indexOf(activePreset);
  selectPreset(PRESETS[(idx - 1 + PRESETS.length) % PRESETS.length]);
});

const nextBtn = document.createElement('button');
nextBtn.type = 'button';
nextBtn.className = 'preset-nav-btn';
nextBtn.title = 'Next mini-VST';
nextBtn.textContent = '▶';
nextBtn.addEventListener('click', () => {
  const idx = PRESETS.indexOf(activePreset);
  selectPreset(PRESETS[(idx + 1) % PRESETS.length]);
});

presetSelectEl = document.createElement('select');
presetSelectEl.className = 'preset-select';
presetSelectEl.setAttribute('aria-label', 'Mini-VST preset');
const byCategory = new Map();
for (const p of PRESETS) {
  const cat = p.category ?? 'Devices';
  if (!byCategory.has(cat)) byCategory.set(cat, []);
  byCategory.get(cat).push(p);
}
for (const [cat, list] of byCategory) {
  const grp = document.createElement('optgroup');
  grp.label = cat;
  for (const p of list) {
    const opt = document.createElement('option');
    opt.value = p.id;
    opt.textContent = `${p.label}`;
    grp.appendChild(opt);
  }
  presetSelectEl.appendChild(grp);
}
presetSelectEl.addEventListener('change', () => {
  const found = PRESETS.find((p) => p.id === presetSelectEl.value);
  if (found) selectPreset(found);
});

presetCountEl = document.createElement('span');
presetCountEl.className = 'preset-count';
presetSummaryEl = document.createElement('span');
presetSummaryEl.className = 'preset-summary';
presetBar.append(prevBtn, presetSelectEl, nextBtn, presetCountEl, presetSummaryEl);

const requestedId = new URLSearchParams(window.location.search).get('preset');
const initialPreset = PRESETS.find((p) => p.id === requestedId) ?? PRESETS[0];
activePreset = initialPreset;
fileNameEl.textContent = initialPreset.file;
presetSelectEl.value = initialPreset.id;
presetCountEl.textContent = `${PRESETS.indexOf(initialPreset) + 1} / ${PRESETS.length}`;
presetSummaryEl.textContent = initialPreset.summary ?? '';
setSource(initialPreset.source);

// Boot initial preset + concise welcome line
logLine(
  `Manifold live workbench ready (${PRESETS.length} playable mini-VSTs across UI Kit, New Instruments, FX/Spectral, Atomic DSP & Routing).`,
  { tag: 'INFO', cls: 'dim' },
);
logLine(
  'Use the top dropdown or ◀ / ▶ to step through every new primitive + its live script, or press ▶ PLAY.',
  { cls: 'dim' },
);
void applySource(activePreset.source);
// Auto-connect hardware Web MIDI on startup (matching standalone Manifold VST shells)
void connectWebMidi({ silent: true, fromUserGesture: false });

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
