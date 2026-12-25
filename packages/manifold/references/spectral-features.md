# Spectral features

Use `spectralFeatures` from `@shamanicarts/manifold` for causal stereo analysis.
Connect another copy of the source directly to the audio path if you want
to hear it. The analyser produces nine control signals and no audio output.

```js
import { createEffect, modulatedGain, spectralFeatures } from '@shamanicarts/manifold';

const fx = createEffect({ id: 'texture', name: 'Texture' });
const listen = fx.add('listen', spectralFeatures, {
  minimumRms: 0.0001,
  rolloff: 0.85,
  fluxThreshold: 1,
});
const level = fx.add('level', modulatedGain, { base: 0.2, depth: 0.8 });
fx.connect(fx.inputs.audio, listen.inputs.audio);
fx.connect(listen.outputs.flatness, level.inputs.cv);
fx.chain(fx.inputs.audio, level, fx.outputs.audio);
```

This patch lifts noisy textures relative to narrow tones. Smooth the control
downstream for gradual gain or filter changes. For discrete actions, clock a
sample-and-hold with `tick` or use `novelty` as an attack pulse.

## Timing and interpretation

`WORKSPACE_TYPES['spectral-features'].analysis` from the graph entry point
reports the window, hop, channel policy and timing in **input frames**. A
2,048-frame periodic Hann window produces its first result on frame 2,047
(counting from zero), then every 512 frames regardless of host block size.
The window peaks 1,023 frames before each result. At 48 kHz the first
window takes 42.67 ms to fill, its peak is 21.31 ms old and the hop lasts
10.67 ms. No audio path is delayed. A reset starts a fresh window and
retains parameter settings.

Each channel loses its own frame mean before windowing. Bins 1 through
1,024 include Nyquist, exclude DC and double interior power. Left and right
power are averaged, so opposite polarities give the same measurement as
equal polarities. One active channel contributes half the power of two.
The RMS gate uses the sum of these powers normalized by the FFT length and
window energy. Non-finite input samples count as zero.

| Output | Meaning at a tick |
| --- | --- |
| `centroidHz` | Power-weighted mean frequency in Hz. |
| `spreadHz` | Power-weighted standard deviation in Hz. |
| `rolloffHz` | First bin reaching the `rolloff` fraction of total power, default 0.85, range 0.01–1. |
| `flatness` | Geometric over arithmetic mean power. Each power relative to the mean has a floor of 1e-12. A narrow tone is near zero. |
| `flux` | Sum of positive increases in `ln(1 + 100 * sqrt(binPower))` since the previous valid hop. Zero on the first valid hop after a gap or reset. |
| `valid` | One when window RMS reaches `minimumRms` (default 0.0001, range 0.000001–1). |
| `tick` | One sample at every result, including silence. |
| `crest` | Peak bin power divided by mean bin power, a linear ratio up to 1,024. |
| `novelty` | One sample when flux crosses `fluxThreshold` upward (default 1, range 0.001–4,096). |

All outputs start at zero. Values other than pulses hold until the next tick.
An invalid window clears the descriptors and flux history, leaving only
the clock pulse. Lowering the threshold increases sensitivity to changes in
both timbre and level. The pulse marks when the change is observed, without
backdating it to an acoustic onset.
