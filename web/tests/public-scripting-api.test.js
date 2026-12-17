import test from 'node:test';
import assert from 'node:assert/strict';
import {
  createDevice,
  createEffect,
  createInstrument,
  audio,
  defineCustomNode,
  describePrimitive,
  distortion,
  lowPassFilter,
  stereoDelay,
  voiceSynth,
  midiArpeggiator,
  crossfader,
  bitCrusher,
  oscillator,
  lfo,
  mixer,
  GraphContractError,
} from '@shamanicarts/manifold';
import { lowerDevice, GraphWorkspace } from '@shamanicarts/manifold/graph';
import { startEffect, startInstrument } from '@shamanicarts/manifold/browser';
import { mountDeviceView } from '@shamanicarts/manifold-ui-web';
import { withIframeAudioWorklet, rms } from './support/iframe-worklet.js';

// The accepted initial value of a processor parameter in the lowered graph.
function initial(device, key, name) {
  const { graph, project } = lowerDevice(device);
  const node = graph.findInstance(`/device/${device.id}/processors/${key}`);
  const { id } = graph.describeNode(node).parameters.find((p) => p.name === name);
  return project.signal.initialParameters.find((p) => p.nodeId === node.id && p.id === id).value;
}
const contract = (pattern) => (error) => error instanceof GraphContractError && pattern.test(error.message);

test('chain builds the same graph as explicit port connections, through processors, nested Devices and boundaries', () => {
  const build = (wire) => {
    const fx = createEffect({ id: 'chain-fx', name: 'Chain FX' });
    const drive = fx.add('drive', distortion);
    const filter = fx.add('filter', lowPassFilter);
    const delay = fx.add('delay', stereoDelay);
    wire(fx, drive, filter, delay);
    return fx.toProjectJson();
  };
  const explicit = build((fx, drive, filter, delay) => {
    fx.connect(fx.inputs.audio, drive.inputs.audio);
    fx.connect(drive.outputs.out, filter.inputs.audio);
    fx.connect(filter.outputs.out, delay.inputs.audio);
    fx.connect(delay.outputs.out, fx.outputs.audio);
  });
  assert.equal(build((fx, drive, filter, delay) => fx.chain(fx.inputs.audio, drive, filter, delay, fx.outputs.audio)), explicit);
  assert.equal(build((fx, drive, filter, delay) => {
    fx.connect(fx.inputs.audio, drive);
    fx.connect(drive, filter);
    fx.connect(filter, delay.inputs.audio);
    fx.connect(delay, fx.outputs.audio);
  }), explicit);

  const synthGraph = (wire) => {
    const synth = createInstrument({ id: 'chain-synth', name: 'Chain synth' });
    const arp = synth.add('arp', midiArpeggiator);
    const voice = synth.add('voice', voiceSynth);
    const filter = synth.add('filter', lowPassFilter);
    wire(synth, arp, voice, filter);
    return synth.toProjectJson();
  };
  assert.equal(
    synthGraph((s, arp, voice, filter) => s.chain(s.inputs.midi, arp, voice, filter, s.outputs.audio)),
    synthGraph((s, arp, voice, filter) => {
      s.connect(s.inputs.midi, arp.inputs.midi);
      s.connect(arp.outputs.out, voice.inputs.midi);
      s.connect(voice.outputs.out, filter.inputs.audio);
      s.connect(filter.outputs.out, s.outputs.audio);
    }),
  );

  // A nested Device is a stage like any processor.
  const warm = createEffect({ id: 'warm', name: 'Warm' });
  warm.chain(warm.inputs.audio, warm.add('sat', distortion), warm.outputs.audio);
  const rack = (wire) => {
    const outer = createEffect({ id: 'rack', name: 'Rack' });
    wire(outer, outer.add('stage', warm), outer.add('tone', lowPassFilter));
    return outer.toProjectJson();
  };
  assert.equal(
    rack((o, stage, tone) => o.chain(o.inputs.audio, stage, tone, o.outputs.audio)),
    rack((o, stage, tone) => {
      o.connect(o.inputs.audio, stage.inputs.audio);
      o.connect(stage.outputs.audio, tone.inputs.audio);
      o.connect(tone.outputs.out, o.outputs.audio);
    }),
  );
});

test('chain and connect refuse ambiguous stages loudly and leave no partial links', () => {
  const fx = createEffect({ id: 'ambiguous', name: 'Ambiguous' });
  const drive = fx.add('drive', distortion);
  const blend = fx.add('blend', crossfader);
  assert.throws(() => fx.chain(fx.inputs.audio, drive, blend, fx.outputs.audio), contract(/blend has 2 audio inputs \(a, b\)/));
  // The first link was rolled back: the same connection is still free.
  fx.connect(fx.inputs.audio, drive.inputs.audio);
  fx.connect(drive, blend.inputs.a);

  // Several ports of one signal resolve to the conventionally named main port.
  const crush = fx.add('crush', bitCrusher);
  fx.connect(blend, crush);
  const { project } = lowerDevice(fx);
  const ids = Object.fromEntries(project.instances.map((i) => [i.path.split('/').at(-1), i.nodeId]));
  const edge = project.signal.connections.find((e) => e.from === ids.blend && e.to === ids.crush);
  assert.equal(describePrimitive('bit-crusher').inputs[edge.inputPort].name, 'audio');

  // Control wiring always names a port: every parameter has a control input.
  const mod = fx.add('mod', lfo);
  const tone = fx.add('tone', lowPassFilter);
  assert.throws(() => fx.connect(mod, tone), contract(/no matching audio, MIDI or partials ports/));
  assert.throws(() => fx.connect(mod.outputs.out, tone), contract(/tone has \d+ control inputs/));
  fx.connect(mod.outputs.out, tone.inputs.cutoff);
  assert.throws(() => fx.chain(drive), contract(/at least two stages/));
  assert.throws(() => fx.connect(tone.inputs.audio, drive), contract(/is an input/));
});

test('choice names and booleans set discrete parameters; invalid names list the choices', () => {
  const fx = createEffect({ id: 'choices', name: 'Choices' });
  const filter = fx.add('filter', lowPassFilter, { mode: 'highpass' });
  const delay = fx.add('delay', stereoDelay).configure({ pingPong: true, freeze: false, leftDivision: 'dotted 1/8' });
  const arp = fx.add('arp', midiArpeggiator, { octaves: '3', direction: 'Ping-Pong', hold: true });
  assert.equal(initial(fx, 'filter', 'mode'), 2);
  assert.equal(initial(fx, 'delay', 'pingPong'), 1);
  assert.equal(initial(fx, 'delay', 'freeze'), 0);
  assert.equal(initial(fx, 'delay', 'leftDivision'), 6);
  assert.equal(initial(fx, 'arp', 'octaves'), 3, 'a choice resolves to its declared value, not its index');
  assert.equal(initial(fx, 'arp', 'direction'), 2);
  filter.configure({ mode: 'Band pass' });
  assert.equal(initial(fx, 'filter', 'mode'), 1);

  assert.throws(() => filter.configure({ mode: 'bogus' }), contract(/Unknown filter\.mode choice "bogus"\. Choices: "Low pass", "Band pass", "High pass", "Notch"/));
  assert.throws(() => filter.configure({ cutoff: true }), contract(/not an on\/off parameter/));
  assert.throws(() => delay.configure({ mix: 'wet' }), contract(/has no named choices/));

  const mode = fx.control('mode', filter.parameters.mode, { default: 'notch' });
  assert.equal(mode.default, 3);
  assert.equal(mode.discrete, true);
  assert.deepEqual(mode.choices, ['Low pass', 'Band pass', 'High pass', 'Notch']);
  assert.equal(fx.control('cutoff', filter.parameters.cutoff).discrete, false);
  const described = describePrimitive('svf').parameters.find((p) => p.name === 'mode');
  assert.deepEqual([described.discrete, described.choices.length], [true, 4]);

  // A nested Device's controls take the same readable values.
  const outer = createEffect({ id: 'outer', name: 'Outer' });
  const inner = outer.add('inner', fx, { mode: 'lowpass' });
  outer.chain(outer.inputs.audio, inner, outer.outputs.audio);
  assert.throws(() => inner.configure({ mode: 'sideways' }), contract(/Choices/));
});

test('initial parameter values go inline on add, alongside constructor config, exactly as configure does', () => {
  const inline = createEffect({ id: 'inline', name: 'Inline' });
  inline.add('filter', lowPassFilter, { cutoff: 1400, resonance: 0.55 });
  inline.add('mix', mixer, { config: { inputs: 4 }, masterLevel: 0.8 });
  const chained = createEffect({ id: 'inline', name: 'Inline' });
  chained.add('filter', lowPassFilter).configure({ cutoff: 1400, resonance: 0.55 });
  chained.add('mix', mixer, { config: { inputs: 4 } }).configure({ masterLevel: 0.8 });
  assert.equal(inline.toProjectJson(), chained.toProjectJson());
  const { graph } = lowerDevice(inline);
  const mixInputs = graph.describeNode(graph.findInstance('/device/inline/processors/mix')).inputs;
  assert.equal(mixInputs.filter((p) => p.signal === 'audio').length, 4);

  assert.throws(() => inline.add('osc', oscillator, { frequncy: 440 }), contract(/Unknown osc \(oscillator\) parameter "frequncy".*constructor options go in \{ config \}/));
  // A refused add leaves no processor behind.
  inline.add('osc', oscillator, { frequency: 440, waveform: 'saw' });
  assert.equal(initial(inline, 'osc', 'waveform'), 1);
});

test('custom nodes take PCM and partial sets through the same processor methods as built-ins', () => {
  const bank = defineCustomNode({
    schemaVersion: 1,
    typeId: 'test/resource-bank',
    displayName: 'Resource bank',
    version: '1.0.0',
    inputs: [{ name: 'audio', signal: 'audio' }],
    outputs: [{ name: 'out', signal: 'audio' }],
    parameters: [
      { id: 0, name: 'mix', label: 'Mix', unit: '', min: 0, max: 1, default: 0.5, discrete: false },
      { id: 1, name: 'freeze', label: 'Freeze', unit: '', min: 0, max: 1, default: 0, discrete: true },
    ],
  });
  const fx = createEffect({ id: 'custom-resources', name: 'Custom resources' });
  const node = fx
    .add('bank', bank, { freeze: true })
    .sample(new Float32Array([0.1, -0.1, 0.2, -0.2]), { rate: 48000, label: 'hit' })
    .partials({ fundamental: 110, partials: [{ frequency: 110, amplitude: 1 }, [220, 0.5, 0, 0]] })
    .partials({ target: 3, fundamental: 220, values: [220, 1, 0, 0] });
  fx.chain(fx.inputs.audio, node, fx.outputs.audio);
  const { project } = lowerDevice(fx);
  const id = project.instances.find((i) => i.path.endsWith('/bank')).nodeId;
  assert.deepEqual(project.assets.map((a) => [a.nodeId, a.frames, a.label]), [[id, 2, 'hit']]);
  assert.deepEqual(project.targets.map((t) => [t.nodeId, t.target, t.fundamental]), [[id, 0, 110], [id, 3, 220]]);
  assert.equal(initial(fx, 'bank', 'freeze'), 1);
  // A saved project with custom-node resources opens again.
  const reopened = GraphWorkspace.fromProject(JSON.parse(JSON.stringify(project))).toProject();
  assert.deepEqual(reopened.targets, project.targets);
  assert.equal(reopened.assets[0].pcmF32Base64, project.assets[0].pcmF32Base64);
});

function playableSynth() {
  const synth = createInstrument({ id: 'player-synth', name: 'Player synth' });
  const voice = synth.add('voice', voiceSynth, { waveform: 'saw', attack: 0.002, decay: 0.1, sustain: 0.7, release: 0.01, level: 0.4 });
  const filter = synth.add('filter', lowPassFilter, { cutoff: 3500, resonance: 0.3 });
  synth.chain(synth.inputs.midi, voice, filter, synth.outputs.audio);
  synth.control('cutoff', filter.parameters.cutoff, { min: 150, max: 12000, group: 'Tone' });
  synth.control('resonance', filter.parameters.resonance, { group: 'Tone' });
  synth.control('mode', filter.parameters.mode, { group: 'Tone' });
  synth.control('waveform', voice.parameters.waveform, { group: 'Voice' });
  return synth;
}

test('players read, write, batch and subscribe to controls by reference, name or path', async () => {
  await withIframeAudioWorklet(async ({ ctx, makeSource, renderBlocks }) => {
    const synth = playableSynth();
    const player = await startInstrument(synth, { context: ctx, output: ctx.destination });
    assert.deepEqual(player.values, { cutoff: 3500, resonance: 0.3, mode: 0, waveform: 1 });
    assert.deepEqual(player.controls.mode.choices, ['Low pass', 'Band pass', 'High pass', 'Notch']);
    assert.deepEqual([player.controls.cutoff.min, player.controls.cutoff.group, player.controls.cutoff.discrete], [150, 'Tone', false]);

    const changes = [];
    const stop = player.onControl((change) => changes.push(change));
    const before = player.values;
    assert.equal(player.values, before, 'the snapshot keeps its identity while nothing changes');
    assert.equal(await player.setControl('cutoff', 900), 900);
    assert.equal(await player.setControl('/resonance', 0.5), 0.5);
    assert.equal(await player.setControl(synth.controls.mode, 'highpass'), 2);
    assert.notEqual(player.values, before);
    assert.equal(player.getControl('mode'), 2);
    assert.deepEqual(changes.map((c) => [c.name, c.path, c.value]), [['cutoff', '/cutoff', 900], ['resonance', '/resonance', 0.5], ['mode', '/mode', 2]]);
    assert.equal(changes[0].control, synth.controls.cutoff);
    assert.equal(changes.at(-1).values, player.values);

    const preset = await player.setControls({ cutoff: 1800, resonance: 0.6, waveform: 'square', mode: 'lowpass' });
    assert.deepEqual(preset, { cutoff: 1800, resonance: 0.6, mode: 0, waveform: 2 });
    assert.ok(Object.isFrozen(preset));
    assert.equal(changes.length, 7);
    stop();
    await player.setControl('cutoff', 2000);
    assert.equal(changes.length, 7, 'an unsubscribed listener hears nothing more');

    await assert.rejects(player.setControl('mode', 'sideways'), contract(/Choices: "Low pass"/));
    await assert.rejects(player.setControl('cutof', 1), contract(/Unknown control "cutof"\. Controls: cutoff, resonance, mode, waveform/));
    await assert.rejects(player.setControls({ cutoff: 1000, resonance: 9 }), /resonance/);
    assert.equal(player.getControl('cutoff'), 2000, 'a refused batch changes nothing');

    await player.noteOn(60, 110);
    await new Promise((r) => setTimeout(r, 10));
    assert.ok(rms(renderBlocks(8).outL) > 0.01, 'the note sounds');
    await player.allNotesOff();
    await new Promise((r) => setTimeout(r, 10));
    renderBlocks(8);
    assert.ok(rms(renderBlocks(8).outL) < 1e-4, 'allNotesOff silences the held note');
    await player.controlChange(1, 64);
    await player.pitchBend(8192);
    await player.close();

    const fx = createEffect({ id: 'player-fx', name: 'Player FX' });
    const delay = fx.add('delay', stereoDelay, { mix: 0.3 });
    fx.chain(fx.inputs.audio, delay, fx.outputs.audio);
    fx.control('pingPong', delay.parameters.pingPong);
    const effect = await startEffect(fx, { input: makeSource(), output: ctx.destination });
    assert.equal(await effect.setControl('pingPong', true), 1);
    assert.deepEqual(effect.values, { pingPong: 1 });
    await effect.close();

    // Direct rapid unawaited setControl calls (e.g. raw React/HTML slider) never snap back.
    const synth2 = playableSynth();
    const player2 = await startInstrument(synth2, { context: ctx, output: ctx.destination });
    const observed = [];
    const unsub = player2.onControl((change) => {
      if (change.name === 'cutoff') observed.push(change.value);
    });
    const pending = [];
    for (let i = 1; i <= 20; i++) {
      const target = 500 + i * 200;
      pending.push(player2.setControl('cutoff', target));
      assert.equal(player2.values.cutoff, target, 'player.values updates immediately for bidirectional UI');
    }
    await Promise.all(pending);
    unsub();
    for (let i = 1; i < observed.length; i++) {
      assert.ok(observed[i] >= observed[i - 1], `player.onControl snapped back: ${observed[i - 1]} -> ${observed[i]}`);
    }
    assert.equal(player2.values.cutoff, 4500);
    await player2.close();
  });
});

// A minimal retained DOM: enough for the kit's selects, sliders and keyboard.
function installDom() {
  const noop = () => {};
  const context2d = new Proxy({}, { get: (_, key) => (key === 'measureText' ? () => ({ width: 0 }) : noop), set: () => true });
  const element = (tag) => {
    const el = {
      tagName: tag.toUpperCase(),
      children: [],
      parentElement: null,
      dataset: {},
      style: {},
      attributes: {},
      textContent: '',
      clientWidth: 200,
      clientHeight: 24,
      classList: { add: noop, remove: noop, toggle: noop, contains: () => false },
      setAttribute(name, value) { this.attributes[name] = String(value); },
      getAttribute(name) { return this.attributes[name]; },
      addEventListener: noop,
      removeEventListener: noop,
      setPointerCapture: noop,
      focus: noop,
      getBoundingClientRect: () => ({ left: 0, top: 0, width: 200, height: 24 }),
      getContext: () => context2d,
      append(...nodes) { for (const node of nodes) this.insertBefore(node, null); },
      insertBefore(node, before) {
        node.parentElement?.children.splice(node.parentElement.children.indexOf(node), 1);
        const index = before ? this.children.indexOf(before) : -1;
        index < 0 ? this.children.push(node) : this.children.splice(index, 0, node);
        node.parentElement = this;
      },
      replaceChildren(...nodes) { for (const child of this.children) child.parentElement = null; this.children = []; this.append(...nodes); },
      remove() { this.parentElement?.children.splice(this.parentElement.children.indexOf(this), 1); this.parentElement = null; },
      get lastElementChild() { return this.children.at(-1); },
      get options() { return this.children.filter((c) => c.tagName === 'OPTION'); },
      get value() { return this._value ?? this.options?.[0]?.value; },
      set value(v) { this._value = String(v); },
    };
    return el;
  };
  const previous = { document: globalThis.document, window: globalThis.window, ResizeObserver: globalThis.ResizeObserver, devicePixelRatio: globalThis.devicePixelRatio };
  globalThis.document = { createElement: element };
  globalThis.devicePixelRatio = 1;
  globalThis.window = { devicePixelRatio: 1, addEventListener: noop, removeEventListener: noop };
  globalThis.ResizeObserver = class { observe() {} disconnect() {} };
  const all = (root) => [root, ...root.children.flatMap(all)];
  return {
    root: element('div'),
    find: (root, test) => all(root).filter(test),
    restore: () => Object.assign(globalThis, previous),
  };
}

test('mountDeviceView shows a started device live: grouped controls, choice names, keyboard and present()', async () => {
  const dom = installDom();
  try {
    await withIframeAudioWorklet(async ({ ctx, renderBlocks }) => {
      const synth = playableSynth();
      const player = await startInstrument(synth, { context: ctx, output: ctx.destination });
      const view = mountDeviceView(dom.root, synth, player);
      const groups = dom.find(dom.root, (el) => el.tagName === 'H3').map((h) => h.textContent);
      assert.deepEqual(groups, ['Tone', 'Voice', 'Play']);
      const select = dom.find(dom.root, (el) => el.tagName === 'SELECT' && el.dataset.parameterPath === '/mode')[0];
      assert.deepEqual(select.options.map((o) => o.textContent), ['Low pass', 'Band pass', 'High pass', 'Notch']);
      assert.equal(dom.find(dom.root, (el) => el.dataset.parameterPath === '/cutoff').length, 1);

      // A gesture goes through the player; an accepted change from anywhere shows.
      select.value = '3';
      await select.onchange();
      assert.equal(player.getControl('mode'), 3);
      await player.setControl('mode', 'bandpass');
      assert.equal(select.value, '1');

      // The instrument's keyboard plays through the player.
      const key = dom.find(dom.root, (el) => el.dataset.note === '60')[0];
      assert.ok(rms(renderBlocks(4).outL) < 1e-5);
      key.onpointerdown({ preventDefault() {}, pointerId: 1 });
      await new Promise((r) => setTimeout(r, 10));
      assert.ok(rms(renderBlocks(8).outL) > 0.01, 'the on-screen key plays the note');
      view.dispose();
      assert.equal(dom.root.children.length, 0);
      await player.close();

      // A device with present() draws its own face from live values.
      const fx = createEffect({ id: 'presented', name: 'Presented' });
      const tone = fx.add('tone', lowPassFilter);
      fx.chain(fx.inputs.audio, tone, fx.outputs.audio);
      const cutoff = fx.control('cutoff', tone.parameters.cutoff);
      fx.present((ui, live) => {
        ui.label(live.value(cutoff) > 5000 ? 'Bright' : 'Dark', { id: 'mood' });
        ui.control(cutoff);
      });
      const effect = await startEffect(fx, { input: { context: ctx, connect() {}, disconnect() {} }, output: ctx.destination });
      const face = mountDeviceView(dom.root, fx, effect);
      const mood = () => dom.find(dom.root, (el) => el.dataset.componentId === 'mood')[0].textContent;
      await effect.setControl('cutoff', 9000);
      assert.equal(mood(), 'Bright');
      await effect.setControl(cutoff, 400);
      assert.equal(mood(), 'Dark');
      face.dispose();
      await effect.close();
    });
  } finally {
    dom.restore();
  }
});
