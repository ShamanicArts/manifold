# Manifold Neural Audio — Training & `MFNN` Export Guide

This directory provides [`export_mfnn.py`](./export_mfnn.py), a zero-dependency Python 3 exporter (with optional `numpy` / `torch` support) that converts neural audio models into Manifold's compact little-endian **`MFNN` v1** binary format (`manifold-neural-rt` + `manifold-pack-neural`).

## Quick Start

Verify the exporter with its built-in self-test (no PyTorch installation required):

```sh
python3 examples/neural-audio/export_mfnn.py --self-test
```

Generate demo `.mfnn` binaries (`MLP`, `MFNN-DDSP`, and `MFNN-TCN`):

```sh
python3 examples/neural-audio/export_mfnn.py --demo --out-dir /tmp/mfnn-demo
```

Convert community `.nam`, `.aidax`, or GuitarML Proteus `.json` models to `MFNN` v1:

```sh
python3 examples/neural-audio/export_mfnn.py convert-json model.nam model.mfnn
python3 examples/neural-audio/export_mfnn.py convert-json model.aidax model.mfnn
python3 examples/neural-audio/export_mfnn.py convert-json proteus.json model.mfnn
```

Export custom DDSP or DS-MicroTCN checkpoints for live hot-swap via `receive_resource(0, resource::OPAQUE_STATE, ...)`:

```sh
python3 examples/neural-audio/export_mfnn.py export-ddsp ddsp_ckpt.json ddsp_voice.mfnn
python3 examples/neural-audio/export_mfnn.py export-tcn tcn_ckpt.json beatbox_tcn.mfnn
```

---

## Supported Architectures & Export Conversions

### 1. Neural Amps & Effects (`MFNN` v1, `MfnnKind` 1–5)
- **NAM v0.5–v0.7 (`WaveNet`, `LSTM`, `Linear`)**: preserves `gating_mode` (`none` / `gated` / `blended`), all 8 optional FiLM hooks, `layer1x1`, `head1x1`, post-`head`, nested `condition_dsp`, and trailing `head_scale`.
- **AIDA-X / RTNeural Keras (`GRU`, `LSTM`, `MLP`)**: transposes Keras `[in, out]` weight matrices to row-major `[out, in]` and preserves dual GRU biases `b_ih` & `b_hh` (`reset_after = true`).
- **GuitarML Proteus (`LSTM`, `GRU`)**: converts PyTorch GRU `(r, z, n)` gate ordering into Manifold's canonical `(z, r, n)` gate ordering while keeping `b_ih` & `b_hh` separate and enabling `residual_skip = true`.

### 2. `manifold/ddsp-voice` (`MFNN-DDSP` v1, `MfnnKind::Ddsp = 6`)
- Splits neural control prediction from synthesis:
  - Emits up to 32 calibrated harmonics over `SignalKind::Partials` (`PARTIALS_BLOCK_FLOATS = 131`, stable `slot k -> harmonic k + 1` mapping, soft Nyquist taper `[0.45*sr .. 0.495*sr]`) to drive Manifold's native `partial-shape -> partial-drive -> partial-morph -> sine-bank` graph.
  - Emits causal 65-band Hann-windowed FIR filtered white noise with **true Overlap-Add tail preservation** and 16 kHz → host sample-rate bin scaling.
- `export_mfnn.py` automatically detects and unaliases IRCAM `ddsp_pytorch`'s `[mlp] * 2` shared-reference bug (`unalias_ircam_ddsp_mlps`), packs parallel `f0` / `loudness` branches into a unified block-diagonal input stack, converts PyTorch GRU `(r, z, n)` gates to canonical `(z, r, n)`, and encodes the explicit `noise_bias` (default `-5.0`).

### 3. `manifold/neural-classifier` (`MFNN-TCN` v1, `MfnnKind::MicroTcn = 7`)
- Exact **`9,367`-parameter `C = 48`** Depthwise-Separable MicroTCN backbone:
  - Input: `28` features/frame (`24` log-Mel bands `log2(1 + 10*E)` + `45–160 Hz` sub-bass biquad RMS + HFC ratio + spectral flatness + positive log-energy flux) at `256`-sample Hann window / `128`-sample hop / `512`-pt FFT (`2.67 ms` hop @ 48 kHz).
  - Stem: `PW(28 -> 48)` (`1,392` params)
  - 3× Residual Blocks (`7,632` params): `Causal DWConv1D(48, k=3, d=1,2,4) + ReLU + PW(48 -> 48) + residual` (`3,264` bytes L1 ring state)
  - Head A (`48 -> 5`, `245` params): `None / Kick / Snare / ClosedHat / OpenHat` committed 2 hops (`5.33 ms`) after 0-frame-delay FluCoMa `AmpSlice` onset gate
  - Head B (`48 -> 2`, `98` params): continuous 2D MorphBank `(x, y)` timbre coordinates smoothed by a 1€ Filter with silence-hold VAD freezing
- `export_mfnn.py` automatically folds `BatchNorm1d` layers into preceding `Conv1d` / `Linear` weights and biases (`< 1e-6` numerical parity) so inference requires zero normalization passes on the audio thread.

---

## Licensing & Verified Clean Training Corpus

- **Built-in Starter Weights (100% Original MIT):** All starter weights shipped inside `crates/manifold-pack-neural` (`BowedString`, `BreathyFlute`, `BrassHorn` for `manifold/ddsp-voice`, and the `9,367`-parameter `DS-MicroTCN` starter for `manifold/neural-classifier`) are 100% original MIT-licensed analytically constructed weights authored directly in Rust.
- **Verified Permissive Corpus for Custom Classifier / Beatbox Training:** When training custom `MFNN-TCN` weights intended for redistribution in commercial or MIT-licensed software, use only permissively licensed audio datasets:
  - **`AVP v4`** (*Amateur Vocal Percussion v4*) — `CC BY 4.0`
  - **`AVP-LVT`** (*Amateur Vocal Percussion — Live Vocal Timbre*) — `CC BY 4.0`
  - **`E-GMD` / `GMD`** (*Magenta Expanded Groove MIDI Dataset / Groove MIDI Dataset*) — `CC BY 4.0`
  - **CC0-filtered `FSD50K`** (*Freesound Dataset 50K*, filtered strictly to `CC0 1.0` clips) — `CC0 1.0`
- **Important:** Do **not** include non-commercial (`NC`) or no-derivatives (`ND`) datasets in training runs if you plan to distribute the resulting `.mfnn` weights under MIT or commercial terms.
