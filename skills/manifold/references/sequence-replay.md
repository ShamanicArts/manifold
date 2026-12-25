# Repeatable Euclidean chance

```js
const lane = synth.add('lane', euclideanSeq, {
  steps: 8, pulses: 5, division: '1/16', probability: 0.6, seed: 27,
});
```

Use a positive integer `seed` from 1 to 65535 to bind a chance roll to an absolute subdivision index. That index includes odd-step swing delay and is evaluated before the pattern wraps. Seeking to the same grid step, looping back to it, or changing earlier rests preserves its roll. Two lanes using the same seed and grid share a roll at a given step. Use different seeds for independent parts. Probability 0 never passes and 1 always passes. Changing the seed affects the next decision.

The default `seed: 0` retains the original sequence of draws. This stream advances on eligible pulses below 0.999 probability and continues across loop wraps. A processing reset now rewinds it, discards stale queued events and releases a note already delivered. Ordinary transport stop and resume do not reseed. The host span path supplies sample offsets. The fallback clock still schedules at block boundaries.
