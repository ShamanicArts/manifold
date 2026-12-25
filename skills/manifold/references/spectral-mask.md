# Spectral mask

Use `spectralMask` from `@shamanicarts/manifold` to attenuate frequencies
in one signal where a separate stereo key carries energy. For example,
a vocal can make room for itself in a keyboard pad without reducing every
frequency in a wide midrange band.

```js
import { audio, createDevice, spectralMask } from '@shamanicarts/manifold';

const fx = createDevice({ id: 'space', name: 'Space' });
fx.input('audio', audio.stereo);
fx.input('key', audio.stereo);
fx.output('audio', audio.stereo);
const mask = fx.add('mask', spectralMask, {
  amount: 0.8,
  strength: 3,
  floorDb: -12,
});
fx.connect(fx.inputs.audio, mask.inputs.audio);
fx.connect(fx.inputs.key, mask.inputs.key);
fx.connect(mask.outputs.out, fx.outputs.audio);
fx.control('amount', mask.parameters.amount);
```

## Gain and timing

For every bin, `P` is programme power summed across the two channels
and `K` is key power summed the same way. One real gain multiplies
both complex programme channels, preserving their phase relationship.
No samples from the key are mixed into the result. An inverted stereo
key and an in-phase stereo key have equal effect.

1. Compute `P / (P + strength * K)` when key power is present.
2. Clamp the result from below at `10 ** (floorDb / 20)`.
3. Interpolate linearly in gain from unity to this value by `amount`.

| Parameter | Default | Range | Meaning |
| --- | --- | --- | --- |
| `amount` | 1 | 0–1 | Zero leaves the delayed programme at unity. |
| `strength` | 31 | 0–96 | Multiplier on key power. There is no automatic normalization. |
| `floorDb` | −60 | −96 to 0 | Minimum allowed bin gain in amplitude dB before interpolation. |

At equal powers and full amount the default gain is 1/32, about −30.1 dB.
Lower key levels reduce the effect. A disconnected or silent key gives
unity, as do zero strength or a gain floor of 0 dB.

The processor uses 2,048-sample periodic Hann windows on analysis and
synthesis. The 512-sample hop gives four overlapping windows. The gain
is evaluated once per hop. The overlap-add stage normalizes by the sum
of squared windows. Fixed latency is **2,048 samples** (42.67 ms at
48 kHz) at every setting, including zero amount. Allow up to 4,096
samples after the final input for the delay and any ringing to drain.
A reset discards in-flight frames and retains the three controls.
