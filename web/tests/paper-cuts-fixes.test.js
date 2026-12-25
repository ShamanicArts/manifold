import test from 'node:test';
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import {
  createEffect,
  createInstrument,
  controlValue,
  limiter,
  modMatrix,
  modulatedGain,
  oscillator,
  adsr,
  GraphContractError,
} from '../../packages/manifold/index.js';
import { lowerDevice } from '../../packages/manifold/graph.js';
import { NODE_RESOURCE } from '../../packages/manifold/wasm-bridge.js';
import {
  analyzeAudio,
  decodeWav,
  encodeWav,
  generateTestInput,
  renderDevice,
} from '../../packages/manifold/headless.js';
import { inspectDeviceUi } from '../../packages/manifold/ui-perception.js';
import { mountKeyboard } from '../../packages/manifold/ui/keyboard.js';

test('PC-001: preview.js maps @shamanicarts/manifold/ui to /__manifold/ui/ so ../ imports resolve', async () => {
  const src = await readFile(
    new URL('../../packages/manifold/cli/preview.js', import.meta.url),
    'utf8',
  );
  assert.match(src, /'@shamanicarts\/manifold\/ui':\s*'\/__manifold\/ui\/index\.js'/);
  assert.match(src, /href="\/__manifold\/ui\/project-view\.css"/);
});

test('PC-002: mountKeyboard sends integer velocity 1..127 and supports octave shifting', () => {
  const sent = [];
  const fakeDoc = (() => {
    const mk = (tag) => {
      const classes = new Set();
      const listeners = new Map();
      const children = [];
      const el = {
        tagName: tag.toUpperCase(),
        className: '',
        textContent: '',
        style: {},
        dataset: {},
        children,
        tabIndex: 0,
        parentElement: null,
        classList: {
          add: (...c) => c.forEach((x) => classes.add(x)),
          remove: (...c) => c.forEach((x) => classes.delete(x)),
          toggle: (c, on) => (on ? classes.add(c) : classes.delete(c)),
          contains: (c) => classes.has(c),
        },
        setAttribute() {},
        focus() {},
        setPointerCapture() {},
        addEventListener(ev, fn) {
          listeners.set(ev, fn);
        },
        removeEventListener() {},
        append(...nodes) {
          for (const n of nodes) {
            n.parentElement = el;
            children.push(n);
          }
        },
        replaceChildren(...nodes) {
          children.length = 0;
          el.append(...nodes);
        },
        remove() {},
        _trigger(ev, payload = {}) {
          listeners.get(ev)?.(payload);
        },
      };
      return el;
    };
    return { createElement: mk };
  })();
  const prevDoc = globalThis.document;
  const prevWin = globalThis.window;
  globalThis.document = fakeDoc;
  globalThis.window = { addEventListener() {}, removeEventListener() {} };
  try {
    const parent = fakeDoc.createElement('div');
    const hostEl = fakeDoc.createElement('div');
    parent.append(hostEl);
    const kb = mountKeyboard(
      hostEl,
      { firstNote: 48, noteCount: 25, globalKeys: false },
      { sendMidi: (_input, ev) => sent.push(ev) },
    );
    const firstKey = hostEl.children[0];
    firstKey.onpointerdown?.({
      pointerId: 1,
      button: 0,
      preventDefault() {},
      currentTarget: firstKey,
    });
    assert.equal(sent.length, 1);
    assert.equal(sent[0].type, 'noteOn');
    assert.equal(sent[0].note, 48);
    assert.equal(Number.isInteger(sent[0].velocity), true);
    assert.ok(sent[0].velocity >= 1 && sent[0].velocity <= 127);

    assert.equal(kb.shiftOctave(1), 60);
    assert.equal(kb.getFirstNote(), 60);
    kb.sync([64]);
    const e4Key = hostEl.children.find((k) => Number(k.dataset.note) === 64);
    assert.equal(e4Key.classList.contains('active'), true);
    assert.equal(e4Key.classList.contains('is-external'), true);
    kb.destroy();
  } finally {
    globalThis.document = prevDoc;
    globalThis.window = prevWin;
  }
});

test('PC-003: limiter accepts boolean truePeak in constructor config', () => {
  const fx = createEffect({ id: 'lim-bool', name: 'Limiter Bool' });
  const lim = fx.add('lim', limiter, { config: { lookaheadMs: 2, truePeak: true } });
  fx.chain(fx.inputs.audio, lim, fx.outputs.audio);
  const project = JSON.parse(fx.toProjectJson());
  const node = project.signal.nodes.find((n) => n.type === 'limiter');
  assert.equal(node.b, 1);
});

test('PC-004 & PC-006: NODE_RESOURCE includes MSEG_POINTS/OPAQUE_STATE and modMatrix .modMatrix() modulates audio headlessly', async () => {
  assert.equal(NODE_RESOURCE.MSEG_POINTS, 9);
  assert.equal(NODE_RESOURCE.OPAQUE_STATE, 10);

  const fx = createEffect({ id: 'mm-headless', name: 'ModMatrix Headless' });
  const src = fx.add('src', controlValue, { value: 1 });
  const mat = fx
    .add('mat', modMatrix, { smoothMs: 0, base1: 0 })
    .modMatrix({
      targets: [{ dst: 0, span: 1, min: 0, max: 1 }],
      routes: [{ src: 0, dst: 0, depth: 1 }],
    });
  const vca = fx.add('vca', modulatedGain, { base: 0, depth: 1 });
  fx.connect(src.outputs.out, mat.inputs['src-1']);
  fx.connect(mat.outputs['out-1'], vca.inputs.cv);
  fx.chain(fx.inputs.audio, vca, fx.outputs.audio);

  const result = await renderDevice(fx, { input: 'sine', seconds: 0.15 });
  assert.ok(result.stats.rms > 0.2, `expected modMatrix route to open VCA, got rms=${result.stats.rms}`);
});

test('PC-005: poly() supports external CV inputs and voiceKeys()', async () => {
  const synth = createInstrument({ id: 'poly-ext-cv', name: 'Poly Ext CV' });
  const macro = synth.add('macro', controlValue, { value: 0.8 });
  const voices = synth.poly(
    'voices',
    3,
    (v) => {
      const osc = v.add('osc', oscillator, { waveform: 'sine', level: 0.6 });
      const env = v.add('env', adsr, { attack: 0.005, decay: 0.1, sustain: 1, release: 0.05 });
      const vca = v.add('vca', modulatedGain, { base: 0, depth: 1 });
      v.connect(v.inputs.pitch, osc.inputs.frequency);
      v.connect(v.inputs.gate, env.inputs.gate);
      v.connect(v.inputs.macro1, vca.inputs.cv);
      v.chain(osc, env, vca, v.outputs.audio);
      v.level(env.outputs.level);
    },
    { inputs: { macro1: macro.outputs.out } },
  );
  synth.connect(synth.inputs.midi, voices.inputs.midi);
  synth.connect(voices.outputs.audio, synth.outputs.audio);

  assert.equal(voices.voiceCount, 3);
  assert.deepEqual(voices.voiceKeys('osc'), ['voices/v1_osc', 'voices/v2_osc', 'voices/v3_osc']);
  assert.equal(voices.voiceKey(1, 'osc'), 'voices/v2_osc');

  const out = await renderDevice(synth, {
    notes: [{ note: 60, velocity: 100, start: 0, duration: 0.2 }],
    seconds: 0.25,
  });
  assert.ok(out.stats.rms > 0.05, `expected audible poly voice with external CV, rms=${out.stats.rms}`);
});

test('PC-008: graph cycle errors include offending edge and node path', () => {
  const synth = createInstrument({ id: 'cycle-diag', name: 'Cycle Diag' });
  const osc = synth.add('osc', oscillator);
  const env = synth.add('env', adsr);
  synth.connect(osc.outputs.out, env.inputs.audio);
  synth.connect(env.outputs.level, osc.inputs.frequency);
  assert.throws(
    () => lowerDevice(synth),
    (err) => {
      assert.ok(err instanceof GraphContractError);
      assert.equal(err.code, 'cycle');
      assert.match(err.message, /env.*->.*osc/);
      return true;
    },
  );
});

test('PC-009.5: ui-perception renders tab bar and groups flat controls inside ui.tabs()', () => {
  const synth = createInstrument({ id: 'tab-check', name: 'Tab Check' });
  const osc = synth.add('osc', oscillator);
  const c1 = synth.control('freq', osc.parameters.frequency, { label: 'Freq', group: 'OSC A' });
  const c2 = synth.control('lvl', osc.parameters.level, { label: 'Level', group: 'OSC B' });
  synth.connect(osc.outputs.out, synth.outputs.audio);
  synth.present((ui) => {
    ui.tabs([
      {
        id: 'main',
        label: 'Main',
        build: (tab) => {
          tab.knob(c1, { group: 'OSC A' });
          tab.knob(c2, { group: 'OSC B' });
        },
      },
    ]);
  });
  const report = inspectDeviceUi(lowerDevice(synth));
  assert.match(report.svg, /data-label="Tabs: Main"/);
  assert.match(report.svg, /data-label="OSC A \(1\)"/);
  assert.match(report.svg, /data-label="OSC B \(1\)"/);
});

test('PC-011: analyzeAudio accepts decodeWav() object directly', () => {
  const sine = generateTestInput('sine', 4800, 48000);
  const decoded = decodeWav(encodeWav(sine, 48000));
  const stats = analyzeAudio(decoded);
  assert.equal(stats.sampleRate, 48000);
  assert.equal(stats.channels, 2);
  assert.ok(stats.rms > 0.1);
});
