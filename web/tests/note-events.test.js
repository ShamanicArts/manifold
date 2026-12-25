import test from 'node:test';
import assert from 'node:assert/strict';
import { analyzePitches, analyzeNoteEvents } from '@shamanicarts/manifold/headless';
const tone = (rate, frequency, seconds = 0.2) =>
  Float32Array.from(
    { length: rate * seconds },
    (_, i) => 0.45 * Math.sin((2 * Math.PI * frequency * i) / rate),
  );

test('the original summary and two separately owned repetitions answer different questions', () => {
  for (const rate of [44100, 48000, 96000]) {
    const burst = tone(rate, 330);
    const gap = new Float32Array(burst.length * 3);
    gap.set(burst);
    gap.set(burst, burst.length * 2);
    const take = analyzeNoteEvents([gap], rate);
    assert.deepEqual(
      take.events.map((e) => [e.id, e.midi]),
      [
        [1, 64],
        [2, 64],
      ],
    );
    for (const [i, e] of take.events.entries()) {
      assert.ok(Math.abs(e.startFrame - i * burst.length * 2) <= take.hopFrames);
      assert.ok(Math.abs(e.endFrame - (i * 2 + 1) * burst.length) <= take.hopFrames);
      assert.ok(e.confirmedFrame <= e.endFrame);
    }
    if (rate === 48000) assert.deepEqual(analyzePitches([gap], rate).pitchSequence, [64]);
  }
});

test('the selected channel and timing accompany each window, including opposite polarity', () => {
  const a = tone(48000, 330),
    b = tone(48000, 440);
  const zero = new Float32Array(a.length);
  const opposite = a.map((v) => -v);
  const read = (channels, channel) => analyzeNoteEvents(channels, 48000, { channel });
  for (const [channels, channel, physical, key] of [
    [[a], 'strongest', 0, 64],
    [[a, zero], 'strongest', 0, 64],
    [[zero, a], 'strongest', 1, 64],
    [[a, opposite], 'strongest', 0, 64],
    [[a, opposite], 'side', 'side', 64],
    [[a, b], 0, 0, 64],
    [[a, b], 1, 1, 69],
  ]) {
    const track = read(channels, channel);
    assert.equal(track.channel, channel);
    assert.deepEqual(
      track.events.map((e) => e.midi),
      [key],
    );
    assert.ok(
      track.windows.every(
        (w) => w.channel === physical && w.clarity > 0.8 && w.endFrame > w.startFrame,
      ),
    );
    assert.equal(track.events[0].channel, physical);
  }
  assert.deepEqual(read([a, opposite], 'mid').events, []);
  assert.deepEqual(read([a, a], 'side').events, []);
});

test('same-key onsets split at supplied frames while light vibrato stays one note', () => {
  const rate = 48000;
  let phase = 0;
  const v = Float32Array.from({ length: rate / 2 }, (_, i) => {
    phase +=
      (2 * Math.PI * 440 * 2 ** ((35 * Math.sin((2 * Math.PI * 5 * i) / rate)) / 1200)) / rate;
    return 0.35 * Math.sin(phase);
  });
  assert.deepEqual(
    analyzeNoteEvents([v], rate).events.map((x) => x.midi),
    [69],
  );
  const split = analyzeNoteEvents([v], rate, { onsetFrames: [0, 6317, 13102] }).events;
  assert.deepEqual(
    split.map((e) => [e.startFrame, e.endFrame]),
    [
      [0, 6317],
      [6317, 13102],
      [13102, v.length],
    ],
  );
  const one = tone(rate, 220, 0.16);
  one.fill(0, 2600, 2800);
  assert.equal(analyzeNoteEvents([one], rate).events.length, 1);
});

test('silence, tiny fragments, invalid selectors, bad timing and nonfinite PCM', () => {
  const a = tone(8000, 330);
  assert.deepEqual(analyzeNoteEvents([new Float32Array(2000)], 8000).events, []);
  assert.deepEqual(analyzeNoteEvents([a.slice(0, 30)], 8000).events, []);
  for (const opts of [
    { channel: 1 },
    { channel: 'side' },
    { channel: 'unknown' },
    { windowMs: 0 },
    { releaseMs: NaN },
    { minClarity: 1.1 },
    { onsetFrames: [1, 1] },
    { onsetFrames: [1600] },
    { onsetFrames: [400, 200] },
  ])
    assert.throws(() => analyzeNoteEvents([a], 8000, opts), RangeError);
  assert.throws(() => analyzeNoteEvents([a, a.slice(1)], 8000), TypeError);
  assert.throws(() => analyzeNoteEvents([Float32Array.of(NaN)]), TypeError);
  assert.throws(() => analyzeNoteEvents([], 48000), TypeError);
});
