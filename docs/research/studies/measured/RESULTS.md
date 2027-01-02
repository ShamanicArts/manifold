# Measured headphone decoder baseline

**Dataset attribution.** Bill Gardner and Keith Martin, MIT Media Laboratory, Machine Listening Group, 1994. MIT KEMAR normal pinna measurements. This experiment reads the locally installed MIT_KEMAR_normal_pinna.sofa through libmysofa.so.1. The local package notice in /usr/share/doc/libmysofa1/copyright permits use with author citation. Only source code and aggregate metrics are included here. No measurement files, extracted filters, or derived audio are distributed.

## Reproduce

Use a checked-out Manifold tree containing commit 0df88f32, a Rust toolchain with 2024 edition support, Python 3, and a Debian-compatible installation of libmysofa1 with the MIT KEMAR normal pinna set in /usr/share/libmysofa. Run from this directory.

```sh
bash measure.sh /path/to/manifold
```

The extractor checks the exact geometry, units, sample rate, receiver ordering, listener axes, matrix dimensions, additional delays and common 1.4 m radius. It feeds the 710 raw 512-sample pairs at 44.1 kHz straight into the evaluator over a pipe. The Manifold helper accepts caller-provided HRIR pairs. It has no SOFA parser, external dependency or hardcoded dataset. The extraction script is specific to this installed resource, using the [libmysofa C API](https://github.com/hoene/libmysofa/blob/main/src/hrtf/mysofa.h).

## Held-out directions

Assign original measurement row i to fold i modulo 5. Train on the other 568 rows, evaluate the 142 omitted rows, then repeat for all five folds. Every direction contributes equally. The nearest direction baseline copies the training HRIR with largest direction dot product. The linear FOA decoder fits four coefficients independently per ear and time sample, with W, Y, Z, X as input. Each measured pair already contains its timing. No realignment, gain matching, or onset trimming is applied.

| Holdout method | Residual, dB | Smoothed residual, dB | Mean absolute level difference error, dB | Mean absolute peak-lag error, samples |
|---|---:|---:|---:|---:|
| Nearest training direction | −5.852 | −10.894 | 1.068 | 3.383 |
| Measured linear FOA | −0.525 | −1.557 | 3.701 | 17.041 |

Residual is 10 log10 of total squared prediction error divided by total measured energy across both ears and all held-out directions. A more negative residual is better. The smoothed column applies a causal 24-point moving average before scoring. The level measure compares left/right energy ratios in dB. Peak lag is the signed difference in positions of the strongest absolute right and left samples. This simple metric can jump between nearby peaks. It does not measure a listener’s perceived interaural delay.

## Front and rear separation

Subtract front and rear stereo impulse responses on the horizontal axis. Normalize the squared difference to the front energy over the first 512 samples. In this separate comparison, more negative values indicate closer cancellation. The measured decoder was fitted on all directions. The analytic decoder uses the same ACN/SN3D impulse vectors and its default settings.

| Pair | Difference, dB |
|---|---:|
| Original measurement pair | −0.378 |
| Measured FOA, full fit | −2.363 |
| Manifold analytic FOA | −13.726 |

The measured fit preserves a stronger front/rear difference. Its held-out fidelity is considerably worse than the simple object-based nearest direction baseline. The two renderers have different costs and inputs. Nearest direction requires the original source direction per object. First-order decoding works on a mixed four-channel field. The results motivate comparing delay-aligned interpolation and frequency-dependent fitting before considering a default decoder change.

The impulse through the reference FIR exactly matched the projected front taps. That validates the implementation path, independently of the model’s fit error. These checks cover one mannequin and one sample rate. They do not establish localization, head-motion performance, real-time cost, or generalization to other listeners.
