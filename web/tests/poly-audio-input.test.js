import test from 'node:test';
import assert from 'node:assert/strict';
import { createDevice, audio, midi, gain, partialSet, sineBank } from 'manifold';

test('device.poly accepts audio.stereo and audio output port external inputs', () => {
  const dev = createDevice({ id: 'poly-harmonizer-test', name: 'Poly Harmonizer Test' });
  dev.input('midi', midi.events);
  dev.input('audio', audio.stereo);
  dev.output('audio', audio.stereo);

  const voices = dev.poly(
    'voices',
    4,
    (voice) => {
      const vca = voice.add('vca', gain, { level: 0 });
      voice.connect(voice.inputs.audio, vca.inputs.audio);
      voice.connect(voice.inputs.gate, vca.inputs.level);
      voice.connect(vca.outputs.out, voice.outputs.audio);
    },
    { inputs: { audio: audio.stereo } },
  );
  dev.connect(dev.inputs.midi, voices.inputs.midi);
  dev.connect(dev.inputs.audio, voices.inputs.audio);
  dev.connect(voices.outputs.audio, dev.outputs.audio);

  const project = dev.toProject();
  const inputIds = new Set(
    project.signal.nodes.filter((n) => n.type === 'input.raw').map((n) => n.id),
  );
  const gainNodes = project.signal.nodes.filter((n) => n.type === 'gain');
  assert.equal(gainNodes.length, 4, 'expected 4 voice gain nodes');
  const audioInputEdges = project.signal.connections.filter(
    (e) => inputIds.has(e.from) && gainNodes.some((g) => g.id === e.to && e.inputPort === 0),
  );
  assert.equal(audioInputEdges.length, 4, 'external stereo audio must fan into all 4 voices');

  // Auto-connected audio output port form: `{ inputs: { audio: dev2.inputs.audio } }`
  const dev2 = createDevice({ id: 'poly-auto-audio-test', name: 'Poly Auto Audio Test' });
  dev2.input('midi', midi.events);
  dev2.input('audio', audio.stereo);
  dev2.output('audio', audio.stereo);
  const autoVoices = dev2.poly(
    2,
    (voice) => {
      const vca = voice.add('vca', gain, { level: 0 });
      voice.connect(voice.inputs.audio, vca.inputs.audio);
      voice.connect(voice.inputs.gate, vca.inputs.level);
      voice.connect(vca.outputs.out, voice.outputs.audio);
    },
    { inputs: { audio: dev2.inputs.audio } },
  );
  dev2.connect(dev2.inputs.midi, autoVoices.inputs.midi);
  dev2.connect(autoVoices.outputs.audio, dev2.outputs.audio);

  const project2 = dev2.toProject();
  const inputIds2 = new Set(
    project2.signal.nodes.filter((n) => n.type === 'input.raw').map((n) => n.id),
  );
  const gainNodes2 = project2.signal.nodes.filter((n) => n.type === 'gain');
  assert.equal(gainNodes2.length, 2);
  const audioInputEdges2 = project2.signal.connections.filter(
    (e) => inputIds2.has(e.from) && gainNodes2.some((g) => g.id === e.to && e.inputPort === 0),
  );
  assert.equal(audioInputEdges2.length, 2, 'auto-connected audio port must fan into all 2 voices');
});

test('device.poly accepts partials literal and partials output port external inputs', () => {
  const dev = createDevice({ id: 'poly-partials-test', name: 'Poly Partials Test' });
  dev.input('midi', midi.events);
  dev.output('audio', audio.stereo);
  const srcPartials = dev.add('globalPartials', partialSet);
  const partialsOut = Object.values(srcPartials.outputs).find((p) => p.signal === 'partials');
  assert.ok(partialsOut, 'partialSet must expose a partials output port');

  const voices = dev.poly(
    'voices',
    3,
    (voice) => {
      const bank = voice.add('bank', sineBank);
      const bankPartialsIn = Object.values(bank.inputs).find((p) => p.signal === 'partials');
      const vca = voice.add('vca', gain, { level: 0 });
      voice.connect(voice.inputs.partialBus, bankPartialsIn);
      voice.connect(bank.outputs.out, vca.inputs.audio);
      voice.connect(voice.inputs.gate, vca.inputs.level);
      voice.connect(vca.outputs.out, voice.outputs.audio);
    },
    { inputs: { partialBus: partialsOut } },
  );
  dev.connect(dev.inputs.midi, voices.inputs.midi);
  dev.connect(voices.outputs.audio, dev.outputs.audio);

  const project = dev.toProject();
  const partialNodes = project.signal.nodes.filter((n) => n.type === 'partial-set');
  const sineBanks = project.signal.nodes.filter((n) => n.type === 'sine-bank');
  assert.equal(partialNodes.length, 1, 'global partial-set must stay shared (not duplicated per voice)');
  assert.equal(sineBanks.length, 3, 'expected 3 per-voice sine-bank consumers');
  const partialEdges = project.signal.connections.filter(
    (e) => e.from === partialNodes[0].id && sineBanks.some((b) => b.id === e.to),
  );
  assert.equal(partialEdges.length, 3, 'global partials output must fan into all 3 voices');

  // Explicit literal `'partials'` form: `{ inputs: { partialBus: 'partials' } }`
  const dev2 = createDevice({ id: 'poly-partials-lit-test', name: 'Poly Partials Literal Test' });
  dev2.input('midi', midi.events);
  dev2.output('audio', audio.stereo);
  const src2 = dev2.add('globalPartials', partialSet);
  const out2 = Object.values(src2.outputs).find((p) => p.signal === 'partials');
  const voices2 = dev2.poly(
    'voices',
    2,
    (voice) => {
      const bank = voice.add('bank', sineBank);
      const bankIn = Object.values(bank.inputs).find((p) => p.signal === 'partials');
      voice.connect(voice.inputs.partialBus, bankIn);
      voice.connect(bank.outputs.out, voice.outputs.audio);
    },
    { inputs: { partialBus: 'partials' } },
  );
  dev2.connect(dev2.inputs.midi, voices2.inputs.midi);
  dev2.connect(out2, voices2.inputs.partialBus);
  dev2.connect(voices2.outputs.audio, dev2.outputs.audio);
  const project2 = dev2.toProject();
  const partialNodes2 = project2.signal.nodes.filter((n) => n.type === 'partial-set');
  const sineBanks2 = project2.signal.nodes.filter((n) => n.type === 'sine-bank');
  assert.equal(partialNodes2.length, 1);
  assert.equal(
    project2.signal.connections.filter(
      (e) => e.from === partialNodes2[0].id && sineBanks2.some((b) => b.id === e.to),
    ).length,
    2,
  );
});
