import test from 'node:test';
import assert from 'node:assert/strict';
import {
  createInstrument,
  midiArpeggiator,
  clock,
  controlValue,
  voiceAllocator,
  oscillator,
  adsr,
  modulatedGain,
} from '../../packages/manifold/index.js';
import { lowerDevice } from '../../packages/manifold/device.js';
import { renderDevice } from '../../packages/manifold/headless.js';

test('Device DSL midiArpeggiator exposes orthogonal controls and open trigger/select/phase/step ports in live Wasm', async () => {
  const inst = createInstrument({ id: 'composable-arp-test', name: 'Composable Arp Test' });
  const arp = inst.add('arp', midiArpeggiator, {
    direction: 8, // Chord
    octaves: 2,
    octaveMode: 2, // Stack
    latchMode: 0, // Replace
    sync: 1, // Tempo
    enabled: 1,
    clockSource: 0, // Auto (locks onto clk.outputs.tick when wired)
  });
  const clk = inst.add('clk', clock, { tempo: 240, division: 4 });
  const sel = inst.add('sel', controlValue, { value: 0.75 });
  const voices = inst.add('voices', voiceAllocator, { config: { voices: 4 } });
  const osc = inst.add('osc', oscillator, { waveform: 1, level: 0.4 });
  const env = inst.add('env', adsr, { attack: 0.005, release: 0.05 });
  const amp = inst.add('amp', modulatedGain, { base: 0.1, depth: 0.9 });

  inst.connect(inst.inputs.midi, arp.inputs.midi);
  inst.connect(clk.outputs.tick, arp.inputs.trigger);
  inst.connect(sel.outputs.out, arp.inputs.select);
  inst.connect(arp.outputs.out, voices.inputs.midi);
  inst.connect(voices.outputs['pitch-1'], osc.parameters.frequency);
  inst.connect(osc.outputs.out, env.inputs.audio);
  inst.connect(voices.outputs['gate-1'], env.parameters.gate);
  inst.connect(env.outputs.out, amp.inputs.audio);
  inst.connect(arp.outputs.step, amp.inputs.cv);
  inst.connect(amp.outputs.out, inst.outputs.audio);

  inst.control('arpEnabled', arp.parameters.enabled);
  inst.control('arpMode', arp.parameters.direction);
  inst.control('arpOctaveMode', arp.parameters.octaveMode);
  inst.control('arpLatchMode', arp.parameters.latchMode);
  inst.control('arpClockSource', arp.parameters.clockSource);

  const lowered = lowerDevice(inst);
  const signal = lowered.project.signal;
  const arpNode = signal.nodes.find((n) => n.type === 'midi-arpeggiator');
  assert.ok(arpNode, 'lowered graph must contain midi-arpeggiator');
  assert.ok(
    signal.connections.some((c) => c.to === arpNode.id && c.inputPort === 1),
    'trigger port (inputPort 1) must be connected',
  );
  assert.ok(
    signal.connections.some((c) => c.to === arpNode.id && c.inputPort === 2),
    'select port (inputPort 2) must be connected',
  );
  assert.ok(
    signal.connections.some((c) => c.from === arpNode.id && c.outputPort === 2),
    'step control output (outputPort 2) must be connected',
  );

  // Render real audio through manifold.wasm with external clock -> arp.trigger
  const activeRender = await renderDevice(inst, {
    durationSeconds: 0.35,
    sampleRate: 48_000,
    events: [
      { time: 0.0, type: 'noteOn', note: 60, velocity: 100 },
      { time: 0.0, type: 'noteOn', note: 64, velocity: 100 },
    ],
  });
  assert.ok(
    activeRender.stats.peak > 0.01,
    `externally triggered midiArpeggiator must render audible notes in Wasm (peak=${activeRender.stats.peak})`,
  );

  // Bypass mode (arpEnabled = 0) passes NoteOn straight through to voices cleanly
  const bypassRender = await renderDevice(inst, {
    durationSeconds: 0.2,
    sampleRate: 48_000,
    controls: { arpEnabled: 0 },
    events: [{ time: 0.0, type: 'noteOn', note: 60, velocity: 100 }],
  });
  assert.ok(
    bypassRender.stats.peak > 0.01,
    `bypassed midiArpeggiator must pass notes straight through in Wasm (peak=${bypassRender.stats.peak})`,
  );
});
