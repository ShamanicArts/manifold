# Stereo detector

Use `stereoDetector` for a sidechain that has to follow either channel, preserve a hard-panned hit or drive both sides of a stereo pair equally. Send the programme to its audio input for self-keying. Send a separate key instead to decouple the detector from the programme. Zero on the key is silence. There is no automatic switch back to the programme.

```js
import { createEffect, gainComputer, modulatedGain, stereoDetector } from '@shamanicarts/manifold';

const d = createEffect({ id: 'linked', name: 'Linked' });
const key = d.add('key', stereoDetector, {
  mode: 'Peak', attackMs: 5, holdMs: 15, releaseMs: 90,
});
const curve = d.add('curve', gainComputer, {
  mode: 'DownwardComp', thresholdDb: -12, ratio: 4, kneeDb: 0,
});
const level = d.add('level', modulatedGain, { base: 0, depth: 1 });
d.connect(d.inputs.audio, key.inputs.audio);
d.connect(key.outputs.linked, curve.inputs.level);
d.connect(curve.outputs.gain, level.inputs.cv);
d.connect(d.inputs.audio, level.inputs.audio);
d.connect(level.outputs.out, d.outputs.audio);
export default d;
```

## Which quantity is smoothed

There are three simultaneous sample-rate control outputs. All are nonnegative linear amplitudes. A constant with absolute value 1 on both sides settles to 1 (0 dBFS) independent of polarity. Valid input above unity is preserved. Each non-finite input sample contributes zero on that channel.

| Mode | Left and right targets | Linked target | Readout |
|---|---|---|---|
| Peak | Independent absolute sample values | Larger absolute sample value | Smoothed amplitude |
| Power | Independent squared sample values | Mean of both squared values | Square root after smoothing |

Linking precedes smoothing. With one channel silent and the other at unity, the linked value approaches 1 in Peak and 0.707107 in Power. Power uses exponential weighting. It has no rectangular measurement window. Switching mode converts the saved envelope between amplitude and squared amplitude before the next sample.

## Timing and routing

Attack (0–500 ms, default 5) and release (0–5,000 ms, default 80) specify the time to close 63.2% of a constant step in the selected domain. Zero follows the new target immediately. Hold (0–1,000 ms, default 0) freezes each falling trajectory for the nearest whole number of samples after the last equal or rising target. A new rise takes precedence. Shortening hold caps the remaining interval. The node adds no lookahead. A patch that needs advance warning must delay its programme and dry branches explicitly.

For independent compression send `left` and `right` to separate gain computers and apply their gains to the respective channels. For variable stereo linking, blend the independent and shared gains after the curves. Use a separate computer for each lane so hysteresis stays local. The computer's `gainDb` output includes makeup. Configure hysteresis and knee there. The detector itself leaves the programme untouched and has no audio output.

Run `cargo test -p manifold-pack-fx stereo_detector` and `node --test web/tests/stereo-detector.test.js web/tests/prepared-dynamic-packs.test.js` for four-rate calibration, connected silence, output polarity, hold, state, control edges and prepared worklet checks.
