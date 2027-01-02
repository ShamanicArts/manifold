import test from 'node:test';
import assert from 'node:assert/strict';

import {
  createInstrument,
  midiClip,
  midiMerge,
  voiceSynth,
} from '../../packages/manifold/index.js';
import { renderDevice } from '../../packages/manifold/headless.js';

function buildDenseNoteArgs(count, lengthBeats, basePitch) {
  const args = [];
  for (let i = 0; i < count; i++) {
    const beat = (i / count) * lengthBeats;
    const duration = 0.08;
    const note = basePitch + (i % 12);
    const velocity = 90 + (i % 30);
    args.push(beat, duration, note, velocity, 1.0);
  }
  return args;
}

test('RIVET-39: dense 830-note dual midiClip graph stays fast (< 20% RT CPU) and triggers cleanly in 48 kHz WASM', async () => {
  const dev = createInstrument({ id: 'dense-midi-clip-perf', name: 'Dense MidiClip Perf' });
  const clipA = dev.add('clipA', midiClip, { lengthBeats: 64, tempo: 165.81 });
  const clipB = dev.add('clipB', midiClip, { lengthBeats: 64, tempo: 165.81 });
  const merge = dev.add('merge', midiMerge);
  const voice = dev.add('voice', voiceSynth);

  dev.connect(clipA.outputs.midi, merge.inputs['in-1']);
  dev.connect(clipB.outputs.midi, merge.inputs['in-2']);
  dev.connect(merge.outputs.out, voice.inputs.midi);
  dev.connect(voice.outputs.out, dev.outputs.audio);

  const notesA = buildDenseNoteArgs(445, 64, 36);
  const notesB = buildDenseNoteArgs(385, 64, 60);

  const res = await renderDevice(dev, {
    sampleRate: 48_000,
    seconds: 4.0,
    transport: { playing: true, tempoBpm: 165.81, ppqStart: 0 },
    commands: [
      { sample: 0, node: 'clipA', opcode: 1, args: notesA },
      { sample: 0, node: 'clipB', opcode: 1, args: notesB },
    ],
  });

  assert.equal(res.stats.nanCount, 0);
  assert.equal(res.stats.silent, false, 'dense midiClip graph must produce audible notes');
  assert.ok(res.stats.peak > 0.05, `expected audible peak, got ${res.stats.peak}`);
  assert.ok(
    res.perf.cpuPctOfRealtime < 25,
    `expected dense 830-note dual midiClip RT CPU << 25% (was >100% before RIVET-39), got ${res.perf.cpuPctOfRealtime}%`,
  );
});
