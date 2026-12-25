# Repeatable Euclidean chance

```js
const lane = synth.add('lane', euclideanSeq, {
  steps: 8, pulses: 5, division: '1/16', probability: 0.6, seed: 27,
});
```

Use a positive integer `seed` from 1 to 65535 to bind a chance roll to an absolute subdivision index. That index includes odd-step swing delay and is evaluated before the pattern wraps. Seeking to the same grid step, looping back to it, or changing earlier rests preserves its roll. Two lanes using the same seed and grid share a roll at a given step. Use different seeds for independent parts. Probability 0 never passes and 1 always passes. Changing the seed affects the next decision.

The default `seed: 0` retains the original sequence of draws. This stream advances on eligible pulses below 0.999 probability and continues across loop wraps. A processing reset now rewinds it, discards stale queued events and releases a note already delivered. Ordinary transport stop and resume do not reseed. The host span path supplies sample offsets. The fallback clock still schedules at block boundaries.

## Choosing a Turing Machine pitch tap

```js
const melody = synth.add('melody', turingMachine, {
  length: 2, lock: 0, rangeOct: 2, scale: 'PentatonicMinor', pitchTap: 'Active width',
});
```

The register length sets memory. `pitchTap` controls the conversion to scale degrees on the next clock. The velocity tap, register, clock and mutation sequence stay unchanged. For the ten degrees in this example, two bits allow four states.

| Pitch tap | Degree indices for 00, 01, 10, 11 | Rule |
| --- | --- | --- |
| Fixed byte | 0, 0, 0, 0 | Original default. Scale the low byte by the number of degrees and divide by 256, rounding down. |
| Active width | 0, 2, 5, 7 | Use the active bits up to eight. Divide by the number of possible states and round down. |
| Endpoints | 0, 3, 6, 9 | Map zero to the first degree and the highest state to the last degree, rounding to nearest. |

At eight bits or more, Active width matches Fixed byte exactly. Endpoints can weight the first and last degrees less heavily. A locked loop may visit only a subset of possible states. Check octave and root choices against MIDI's 0–127 range.
