# `manifold-faust`

Pure-MIT opt-in adapter bridging **Faust-compiled Rust DSP** (`faust -lang rust`) into Manifold's `manifold-node-v1` (`CustomNode` + `CustomNodeFactory`) port.

## License boundary

- `manifold-faust` is **100% MIT-licensed** and depends **only** on `manifold-node`.
- Manifold ships **zero** GPL, LGPL, or AGPL dependencies in its workspace or `Cargo.lock`.
- `manifold-core`, `manifold-native`, `manifold-web`, and every official pack never depend on `manifold-faust`.
- Downstream authors who compile `.dsp` files with `faust -lang rust` (or link `libfaust` under their chosen license) can plug their generated DSP struct directly into any Manifold graph, dynamic `.wasm` pack, or CLAP / VST3 / AUv3 plug-in without touching core.

## Usage

1. Compile your Faust `.dsp` to Rust with `faust -lang rust my_fx.dsp -o src/my_fx.rs`.
2. Implement `manifold_faust::FaustDsp` for the generated struct (forwarding `get_num_inputs`, `get_num_outputs`, `init`, `instance_clear`, `instance_reset_user_interface`, `build_user_interface`, `get_param`, `set_param`, and `compute`).
3. Wrap it in `FaustNodeFactory::new("my/faust-fx", "My Faust FX", "1.0.0", MyFaustDsp::new)?` and register it into a `manifold_node::NodeRegistry` (or export it as a dynamic `.wasm` pack with `manifold_node::export_node_module!`).

## Features

- **Zero audio-thread allocations:** planar staging buffers are preallocated once in `CustomNodeFactory::prepare` and passed to `FaustDsp::compute` via stack slice views.
- **Automatic UI reflection:** Faust sliders, toggles, buttons, num entries, and `unit` metadata are converted into Manifold `CustomParamSpec` definitions automatically.
- **Automatic Faust MIDI convention:** if a Faust DSP declares `freq`, `gate`, and/or `gain` parameters, `FaustNodeFactory` automatically exposes a typed `midi` input port and maps `NoteOn`, `NoteOff`, `PitchBend`, and `AllNotesOff` directly to those parameters.
- **Channel mapping:** mono Faust inputs receive a stereo-to-mono sum; mono Faust outputs mirror cleanly across stereo L/R; multi-channel Faust DSPs (up to 16 channels) map across stereo audio ports.
