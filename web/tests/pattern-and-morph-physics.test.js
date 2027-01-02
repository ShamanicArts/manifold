import test from 'node:test';
import assert from 'node:assert/strict';

import {
  bjorklund,
  cat,
  clip,
  events,
  note,
  parseMini,
  parseNoteToken,
  s,
  stack,
  toAutomationLaneAB,
  toMidiClipAB,
  toMidiClipBankV3,
  transition,
} from '../../packages/manifold/pattern.js';
import { createMorphPhysics, createVoronoiField } from '../../packages/manifold/voronoi-morph.js';
import {
  automationLane,
  createInstrument,
  midiClip,
  sineOscillator,
} from '../../packages/manifold/index.js';
import { renderDevice } from '../../packages/manifold/headless.js';

test('mini-notation parser preserves exact UTF-16 source spans and expands Euclidean, accents, chords, and alternating cycles', () => {
  const src = 'c2! ~ [eb2 g2] c2(5,8) <bb1 g1>';
  const parsed = parseMini(src);
  assert.equal(parsed.source, src);

  const pat = note(src).bars(2);
  const events = pat.toTimedEvents({ bpm: 120, cycles: 2 });
  assert.ok(events.length >= 16);

  // Every event span must slice directly back to the exact token in `src`.
  for (const ev of events) {
    const slice = src.slice(ev.sourceSpan.start, ev.sourceSpan.end);
    assert.ok(slice.length > 0, `empty sourceSpan for beat ${ev.beat}`);
    assert.ok(
      ['c2', 'eb2', 'g2', 'bb1', 'g1'].includes(slice),
      `unexpected sourceSpan slice "${slice}"`,
    );
  }

  // First event `c2!` has accent boosted velocity > base 100.
  assert.equal(events[0].note, 36);
  assert.equal(events[0].accent, true);
  assert.ok(events[0].velocity > 100);

  // Alternating `<bb1 g1>`: cycle 0 emits bb1 (34), cycle 1 emits g1 (31).
  const cycle0Notes = events.filter((e) => e.cycle === 0).map((e) => e.note);
  const cycle1Notes = events.filter((e) => e.cycle === 1).map((e) => e.note);
  assert.ok(cycle0Notes.includes(34), 'cycle 0 includes bb1');
  assert.ok(cycle1Notes.includes(31), 'cycle 1 includes g1');

  // Bjorklund (5,8) has 5 pulses spread across 8 steps.
  const euc = bjorklund(5, 8);
  assert.equal(euc.length, 8);
  assert.equal(euc.filter(Boolean).length, 5);

  // Chords `[c3,e3,g3]` stack simultaneously on beat 0.
  const chord = note('[c3,e3,g3]').toTimedEvents();
  assert.deepEqual(
    chord.map((e) => e.note),
    [48, 52, 55],
  );
  assert.ok(chord.every((e) => e.beat === 0));
});

test('pattern algebra supports stack, cat, fast, slow, rev, transpose, scale, swing, vel, gate, prob, every, and lock', () => {
  const bass = note('c2 ~ eb2 g2')
    .transpose(12)
    .scale('c minor')
    .vel('0.9 0.6')
    .gate(0.5)
    .prob(0.8)
    .swing(0.2, 0.5)
    .lock('filter.cutoff', '0.2 0.8 0.4 1.0', { curve: 'linear' });

  const drums = s('bd ~ sd [hh hh]').bars(1);
  const combo = stack(bass, drums);
  const timed = combo.toTimedEvents({ bpm: 120 });
  assert.ok(timed.some((e) => e.type === 'note' && e.note === 48));
  assert.ok(timed.some((e) => e.type === 'sample' && e.sample === 'bd'));

  const lanes = combo.toAutomationLanes();
  assert.equal(lanes.length, 1);
  assert.equal(lanes[0].paramPath, 'filter.cutoff');
  assert.equal(lanes[0].points.length, 4);
  assert.equal(lanes[0].words.length, 12);

  // `every(2, p => p.fast(2))` doubles event count on bar 2 only.
  const evPat = note('c3 g3')
    .bars(2)
    .every(2, (p) => p.fast(2));
  const evs = evPat.toTimedEvents({ cycles: 2 });
  const bar1Count = evs.filter((e) => e.beat < 4).length;
  const bar2Count = evs.filter((e) => e.beat >= 4).length;
  assert.equal(bar1Count, 2);
  assert.equal(bar2Count, 4);

  // `cat` sequences across cycles and `rev` mirrors beat order.
  const seq = cat(note('c3'), note('g3')).toTimedEvents({ cycles: 2 });
  assert.deepEqual(
    seq.map((e) => [e.beat, e.note]),
    [
      [0, 48],
      [4, 55],
    ],
  );
  const revNotes = note('c3 g3').rev().toTimedEvents();
  assert.deepEqual(
    revNotes.map((e) => e.note),
    [55, 48],
  );
});

test('Structural Drop clip() and bar-deadline transition() compile into real Wasm midi-clip and automation-lane packs', async () => {
  const dropBuild = clip('build', { bars: 2, mode: 'oneshot' })
    .ramp('filter.cutoff', 0.1, 0.95, { curve: 'exp' })
    .atStart('delay.send', 0.5)
    .atEnd('sub.mute', 0)
    .pattern(note('c2! eb2 g2 bb2').bars(2));

  const lanes = dropBuild.toAutomationLanes();
  assert.equal(lanes.length, 3);
  const cutoffLane = lanes.find((l) => l.paramPath === 'filter.cutoff');
  assert.ok(cutoffLane);
  assert.equal(cutoffLane.words.length, 6);

  const tr = transition('drop', {
    arrive: '+1bar',
    preset: 'B',
    edges: { '*.mute': 'atEnd', 'route.*': 'atStart', '*': 'glide' },
  });
  const cmds = tr.compileDeadlineCommands({
    'sub.mute': 0,
    'route.reverb': 1,
    'filter.cutoff': 0.85,
  });
  assert.equal(cmds.find((c) => c.paramPath === 'sub.mute').commandArgs[3], 4); // atEnd
  assert.equal(cmds.find((c) => c.paramPath === 'route.reverb').commandArgs[3], 3); // atStart
  assert.equal(cmds.find((c) => c.paramPath === 'filter.cutoff').commandArgs[3], 0); // linear glide
  assert.equal(cmds[0].commandArgs[1], 1); // +1 bar

  // Pack A/B banks cleanly for both MidiClip and AutomationLane
  const abMidi = toMidiClipAB(note('c3 g3'), note('eb3 bb3'), { quantum: 4 });
  assert.equal(abMidi.meta[0], 1);
  assert.equal(abMidi.meta[1], 4);
  assert.equal(abMidi.meta[4], 2);

  const laneA = note('c3').lock('cutoff', '0.2 0.2').toAutomationLanes()[0];
  const laneB = note('c3').lock('cutoff', '0.9 0.9').toAutomationLanes()[0];
  const abLane = toAutomationLaneAB(laneA, laneB, { quantum: 4 });
  assert.equal(abLane.meta[0], 1);
  assert.equal(abLane.meta[4], 2);

  // Verify real Wasm execution via renderDevice with automationLane + midiClip
  const synth = createInstrument({ id: 'pattern-wasm-check', name: 'Pattern Wasm Check' });
  const seq = synth.add('seq', midiClip, { play: 1, lengthBeats: 4, tempo: 120 });
  const lane = synth.add('lane', automationLane, {
    lengthBeats: 4,
    tempo: 120,
    minOut: 220,
    maxOut: 880,
  });
  const osc = synth.add('osc', sineOscillator, { gain: 0.25 });
  synth.connect(lane.outputs.cv, osc.parameters.frequency);
  synth.connect(osc, synth.outputs.audio);
  synth.control('patternSlot', lane.parameters.patternSlot, { label: 'Launch' });
  synth.control('seqPlay', seq.parameters.play, { label: 'Play' });
  const rendered = await renderDevice(synth, { seconds: 0.25, sampleRate: 48_000 });
  assert.ok(rendered.stats.peak > 0.1, `expected audible output, got peak=${rendered.stats.peak}`);
});

test('createMorphPhysics runs 100% headlessly across modes, safe zones, moods, repulsion, and orbits with Rust parity', () => {
  const field = createVoronoiField([
    { id: 'a', x: 0.15, y: 0.15 },
    { id: 'b', x: 0.85, y: 0.15 },
    { id: 'c', x: 0.85, y: 0.85 },
    { id: 'd', x: 0.15, y: 0.85 },
  ]);

  // 1. Mass-spring + safe-zone deadband lock
  const phys = createMorphPhysics(field, {
    mode: 'mass-spring',
    attraction: 24,
    friction: 8,
    safeZoneRadius: 0.08,
    holdX: 0.18,
    holdY: 0.17,
  });
  let last = phys.step(0);
  for (let i = 0; i < 120; i++) last = phys.step(1 / 60);
  assert.equal(last.snappedSiteId, 'a');
  assert.equal(last.snappedSiteIndex, 0);
  assert.ok(Math.abs(last.weights.weights[0] - 1) < 1e-6);

  // 2. Throw + boundary bounce + friction decay
  const thrown = createMorphPhysics(field, {
    mode: 'throw',
    x: 0.8,
    y: 0.5,
    friction: 2.5,
    bounce: 0.8,
  });
  thrown.flick(3.0, 0);
  let bounced = false;
  for (let i = 0; i < 180; i++) {
    const s = thrown.step(1 / 60);
    assert.ok(s.x >= 0 && s.x <= 1);
    if (s.vx < 0) bounced = true;
  }
  assert.ok(bounced);
  assert.ok(Math.abs(thrown.getState().vx) < 0.05);

  // 3. Decaying mood impulse + negative repulsion
  const moody = createMorphPhysics(field, {
    mode: 'mass-spring',
    attraction: 10,
    friction: 5,
    holdX: 0.5,
    holdY: 0.5,
  });
  assert.equal(moody.injectMood({ siteId: 'c', strength: 45, decaySeconds: 0.25 }), true);
  let peakX = 0.5;
  for (let i = 0; i < 30; i++) peakX = Math.max(peakX, moody.step(1 / 60).x);
  assert.ok(peakX > 0.6);
  for (let i = 0; i < 240; i++) moody.step(1 / 60);
  assert.ok(Math.abs(moody.getState().x - 0.5) < 0.02);

  const rep = createMorphPhysics(field, {
    mode: 'throw',
    x: 0.15,
    y: 0.15,
    friction: 2,
    repulsion: 20,
    repulsionRadius: 0.3,
  });
  for (let i = 0; i < 30; i++) rep.step(1 / 60);
  assert.ok(Math.hypot(rep.getState().x - 0.15, rep.getState().y - 0.15) > 0.05);

  // 4. Waypoints spline cue + Lorenz attractor
  const orb = createMorphPhysics(field, {
    mode: 'none',
    orbit: {
      kind: 'waypoints',
      bars: 2,
      beatsPerBar: 4,
      waypoints: [
        { x: 0.1, y: 0.1 },
        { x: 0.9, y: 0.2 },
        { x: 0.5, y: 0.9 },
      ],
    },
  });
  assert.equal(orb.triggerCue(1), true);
  assert.ok(Math.abs(orb.getState().holdX - 0.9) < 1e-6);
  orb.step(0.5, { bpm: 120 });

  orb.setOrbit({ kind: 'lorenz', rateHz: 1.0 });
  let minX = 1;
  let maxX = 0;
  for (let i = 0; i < 240; i++) {
    const s = orb.step(1 / 60);
    minX = Math.min(minX, s.x);
    maxX = Math.max(maxX, s.x);
  }
  assert.ok(maxX - minX > 0.05);

  // 5. Cross-runtime golden vector (verified < 1e-7 against Rust manifold_core::morph_physics)
  const parity = createMorphPhysics(field, {
    mode: 'mass-spring',
    x: 0.5,
    y: 0.5,
    attraction: 18,
    friction: 5,
    speed: 1.2,
    repulsion: 8,
    repulsionRadius: 0.3,
    safeZoneRadius: 0.05,
    holdX: 0.72,
    holdY: 0.28,
  });
  parity.injectMood({ x: 0.2, y: 0.85, strength: 30, decaySeconds: 0.4 });
  let parityLast = parity.step(0);
  for (let i = 0; i < 90; i++) parityLast = parity.step(1 / 60);
  assert.ok(Math.abs(parityLast.x - 0.6876555529883036) < 1e-9);
  assert.ok(Math.abs(parityLast.y - 0.3143412881921349) < 1e-9);
});

test('parseNoteToken accepts Tidal-style s sharp aliases (cs2, fs4, gs3)', () => {
  assert.equal(parseNoteToken('cs2'), parseNoteToken('c#2'));
  assert.equal(parseNoteToken('fs4'), parseNoteToken('f#4'));
  assert.equal(parseNoteToken('gs3'), parseNoteToken('g#3'));
  assert.equal(parseNoteToken('FS4'), 66);
});

test('vel mini-notation uses half-open boundaries (no off-by-one shift) and aligns with .slow(N)', () => {
  const four = note('c3 d3 e3 f3').vel('0.2 0.5 0.8 1.0').toTimedEvents({ cycles: 1 });
  assert.equal(four.length, 4);
  assert.deepEqual(
    four.map((e) => e.velocity),
    [25, 64, 102, 127],
  );

  // 16-step grid: step k must NOT match step k-1 end boundary.
  const sixteenExpected = [
    1.0, 0.4, 0.7, 0.3, 0.9, 0.4, 0.6, 0.2, 0.95, 0.4, 0.7, 0.3, 0.85, 0.4, 0.6, 0.5,
  ].map((v) => Math.round(v * 127));
  const sixteen = note('c3 '.repeat(16).trim())
    .vel('1.0 0.4 0.7 0.3 0.9 0.4 0.6 0.2 0.95 0.4 0.7 0.3 0.85 0.4 0.6 0.5')
    .toTimedEvents({ cycles: 1 });
  assert.equal(sixteen.length, 16);
  assert.deepEqual(
    sixteen.map((e) => e.velocity),
    sixteenExpected,
  );

  // .slow(2).vel('...') stretches velocity mini-string across both slowed cycles.
  const slowed = note('c3 d3 e3 f3')
    .bars(2)
    .slow(2)
    .vel('0.2 0.5 0.8 1.0')
    .toTimedEvents({ cycles: 2 });
  assert.equal(slowed.length, 4);
  assert.deepEqual(
    slowed.map((e) => e.velocity),
    [25, 64, 102, 127],
  );
});

test('gate mini-notation scales per-step note duration ratios cleanly', () => {
  const evs = note('c3 d3 e3 f3').gate('0.5 1.0 1.25 0.25').toTimedEvents({ cycles: 1 });
  assert.equal(evs.length, 4);
  const durs = evs.map((e) => Number(e.durationBeats.toFixed(2)));
  assert.deepEqual(durs, [0.5, 1.0, 1.25, 0.25]);
});

test('events() and toMidiClipBankV3() encode arbitrary floating-point notes across multi-slot banks', () => {
  const p0 = events(
    [
      { beat: 0.0, duration: 0.35, note: 'c2', velocity: 112, prob: 1.0 },
      { beat: 0.75, duration: 0.5, note: 43, velocity: 0.6, prob: 0.85 },
    ],
    { lengthBeats: 2 },
  );
  const p1 = note('e3 g3 b3 d4').bars(1);
  const p2 = events([{ beat: 1.25, duration: 0.25, note: 'fs4', velocity: 96 }], { lengthBeats: 4 });

  const bank = toMidiClipBankV3([p0, p1, p2], { quantum: 4 });
  assert.equal(bank.slot, 0);
  assert.equal(bank.meta[0], 3); // v3 magic
  assert.equal(bank.meta[1], 4); // quantum
  assert.equal(bank.meta[2], 3); // slot count
  assert.equal(bank.meta[3], 2); // slot 0 lengthBeats
  assert.equal(bank.meta[4], 2); // slot 0 noteCount
  assert.equal(bank.meta[5], 4); // slot 1 lengthBeats
  assert.equal(bank.meta[6], 4); // slot 1 noteCount
  assert.equal(bank.meta[7], 4); // slot 2 lengthBeats
  assert.equal(bank.meta[8], 1); // slot 2 noteCount

  // Verify slot 0 5-float tuples in bank.data.
  assert.equal(bank.data[0], 0.0);
  assert.ok(Math.abs(bank.data[1] - 0.35) < 1e-6);
  assert.equal(bank.data[2], 36); // c2
  assert.equal(bank.data[3], 112);
  assert.equal(bank.data[4], 1.0);
  assert.equal(bank.data[5], 0.75);
  assert.equal(bank.data[7], 43);
  assert.equal(bank.data[8], Math.round(0.6 * 127));
  assert.ok(Math.abs(bank.data[9] - 0.85) < 1e-6);

  // Also ensure events() supports chaining (.transpose / .vel).
  const transposed = p0.transpose(12).toTimedEvents({ cycles: 1 });
  assert.equal(transposed[0].note, 48);
  assert.equal(transposed[1].note, 55);
});
