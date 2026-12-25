# Offline note analysis

Import `analyzeNoteEvents` from `@shamanicarts/manifold/headless`. Supply equal-length Float32Array channels and a sample rate. The function returns frame-indexed, monophonic observations and separate note occurrences. The legacy `analyzePitches` summary still condenses repeated pitches.

```js
const track = analyzeNoteEvents([left, right], 48000, {
  channel: 'strongest',
  minimumMs: 20,
  releaseMs: 12,
  onsetFrames: [24000],
});
```

The default chooses the channel with the most power per observation, breaking ties in input order. A numeric channel isolates a source. Mid averages all channels. Side takes half the stereo difference. For two independent pitches, analyze channels separately. This is not chord recognition.

Energy opens the gate on a 2 ms grid. A drop of 6 dB below the opening threshold for the release interval separates attacks. A supplied onset is a hard boundary even without silence. Confidence comes from normalized autocorrelation. The first confirming window supplies the event pitch and clarity. Inspect all windows for movement. End frames are exclusive. Short fragments below the minimum are suppressed. Frame positions refer to source PCM, not a prospective live delivery time. Low fundamentals require longer windows. Keep this offline work off the audio thread.
