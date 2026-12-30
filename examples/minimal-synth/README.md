# Minimal Poly Synth

A 6-voice polyphonic wavetable + ZDF analog-filter synth with presets and a portable House UI face that runs identically in the browser, headless Node, and native CLAP/VST3 plug-ins.

```sh
manifold inspect examples/minimal-synth/instrument.js
manifold render examples/minimal-synth/instrument.js --note 60,64,67 --out synth.wav
manifold preview examples/minimal-synth/instrument.js
manifold export examples/minimal-synth/instrument.js --prebuilt --out ./dist-synth
```
