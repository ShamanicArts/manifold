# Manifold DSP Acoustic & Psychoacoustic Bench

Reusable offline sound-quality audit harness for Manifold's Rust/WASM DSP primitives across all 6 families:

1. **Nonlinear / Saturation** (`distortion`, `waveShaper`, `wavefolder`, `analogFilter` drive): 4s log-sweep aliasing waterfalls, SMPTE (`60 Hz + 7 kHz` 4:1) & CCIF (`19 kHz + 20 kHz` 1:1) IMD, 1 kHz H2–H5 harmonic profile.
2. **Reverbs & Spaces** (`reverb`, `fdnTank`, `createReverbEngine` Hall/Plate/Room, `shimmer`, `foaReverb`): 3.5s IR Schroeder EDC, octave-band RT60/EDT (`pyroomacoustics`), Abel & Huang (2006) echo density buildup, band-split stereo decorrelation, and modal comb-ringing tail spectrograms.
3. **Filters, EQs & Crossovers** (`analogFilter` 4 topologies at 1x & 4x OS, `eq8`, `formantFilter`, `resonator`, `multibandSplit`): impulse Bode magnitude/phase/group-delay, explicit Nyquist cramping error at 10 kHz & 14 kHz, crossover sum flatness, and rapid cutoff modulation sweep spectrograms.
4. **Dynamics** (`compressor`, `limiter` default vs 5 ms lookahead + True Peak, `multibandDynamics` OTT, `transientShaper`, `noiseGate`): static I/O transfer curves (`-48..0 dBFS`), stepped-burst attack/release envelopes, 1 ms attack HF click check, and `+3 dBTP` inter-sample peak (ISP) stress test cross-checked with `ffmpeg ebur128=peak=true`.
5. **Pitch / Time / Spectral** (`pitchShifter`, `phaseVocoder`, `pitchSyncMangler`, `spectralSmear`, `vocoder`, `granulator`): neutral transparency (`zimtohrli` perceptual MOS), polyphonic Cm9 chord HNR, drum-break transient crest-factor retention, and multi-formant vocal envelope preservation.
6. **Synths & Physical Models** (`wavetableOsc`, `fmOperator`, `bowedString`, `pluckedString`, `membraneDrum`, `chaosOsc`): 5-octave (C2–C7) aliasing spectrograms and per-note intonation accuracy in cents.

## Requirements

Zero dependencies are added to `package.json` or `Cargo.toml`. The bench uses external CLI tools already installed on your workstation:

- **Node.js** (runs `@shamanicarts/manifold/headless` against real Wasm)
- **`uv`** (ephemerally resolves MIT/BSD/Apache Python packages: `scipy`, `soundfile`, `pyloudnorm`, `pyroomacoustics`, `matplotlib`, `zimtohrli`)
- **`ffmpeg`** (ITU-R BS.1770-4 `ebur128=peak=true` true-peak cross-check)

## Usage

```bash
# Run full 6-family audit and emit a standalone browser report
node scripts/dsp-bench/run.mjs --out ./dsp-bench-out

# Run a subset of families
node scripts/dsp-bench/run.mjs --out ./dsp-bench-out --only nonlinear,reverb,dynamics

# Supply a custom drum break WAV instead of the built-in deterministic break
node scripts/dsp-bench/run.mjs --out ./dsp-bench-out --break-wav /path/to/amen.wav

# Optional: include head-to-head external VST3 reference plugins (uses ephemeral uv pedalboard)
node scripts/dsp-bench/run.mjs --out ./dsp-bench-out --ref-plugins /path/to/vst3-dir
```

Open `<outDir>/index.html` in any browser (or serve `<outDir>` with any static HTTP server) to inspect every diagnostic PNG plot side-by-side with LUFS-matched (`-16.0 LUFS`, ITU-R BS.1770-4) Dry/Wet audio players.
