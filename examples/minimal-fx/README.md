# Minimal Stereo FX

A stereo drive -> SEM analog filter -> shimmer effect wired with `wetDry()`, presets, and a portable face.

```sh
manifold inspect examples/minimal-fx/effect.js
manifold render examples/minimal-fx/effect.js --input chord --compare mix=0:1 --out fx.wav
manifold preview examples/minimal-fx/effect.js
manifold export examples/minimal-fx/effect.js --prebuilt --out ./dist-fx
```
