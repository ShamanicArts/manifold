# `manifold-audio`

One-line Rust entry point to **[Manifold](https://github.com/ShamanicArts/manifold)** — an MIT-licensed real-time audio graph engine, plug-in framework, and modular DSP pack ecosystem.

## Install

```sh
# Batteries-included: core graph engine + all 10 official DSP packs
cargo add manifold-audio

# Pick only the packs you want
cargo add manifold-audio --no-default-features --features fx,synth,spatial

# Core engine + Faust adapter + native host runtime + OSC/Link services
cargo add manifold-audio --features full

# Zero-pack minimal core only
cargo add manifold-core
```

## Available Features

| Feature | Crate | Contents |
|---|---|---|
| `all-packs` *(default)* | All 10 packs below | Complete official DSP node suite |
| `fx` | `manifold-pack-fx` | 32 effects (FDN reverb, shimmer, convolver, OTT, delays, chorus, analog filter, wavefolder, limiter) |
| `synth` | `manifold-pack-synth` | Wavetable, FM operator, plucked/bowed string, membrane drum, MSEG, chaos osc |
| `spatial` | `manifold-pack-spatial` | First-Order Ambisonics (ACN/SN3D) encoder, rotator, binaural HRTF, FOA reverb, decoder |
| `daw` | `manifold-pack-daw` | Channel strip, 8-track bus mixer, clip/MIDI clip players, automation lane, EBU R128 meter |
| `compose` | `manifold-pack-compose` | Euclidean/step sequencers, Turing machine, chord engine, Markov melody, microtonal mapper |
| `spectral` | `manifold-pack-spectral` | EQ8, 20-band vocoder, granulator, phase vocoder, FFT/additive partial resynthesis |
| `main` | `manifold-pack-main` | Multi-voice additive/spectral voice bank |
| `sampler` | `manifold-pack-sampler` | Sample region, sample instrument, pitch/onset analysis |
| `looper` | `manifold-pack-looper` | Retrospective capture, quantized multi-layer looper, tempo inference |
| `tape` | `manifold-pack-tape` | Varispeed tape deck + Beat Shuffle |
| `faust` | `manifold-faust` | Pure-MIT adapter for Faust-compiled Rust DSP (`faust -lang rust`) |
| `native` | `manifold-native` | Project parsing, off-thread preparation, atomic state handoff, `GraphWorkspace` |
| `services` | `manifold-services` | Off-thread OSC, TCP/UDP, and clock/Link host services |
| `project-js` | `manifold-project-js` | Pure-Rust PsychoScript control-thread runtime |
| `plugin-host` | `manifold-plugin-host` | Shared lock-free native plug-in runtime (`GraphHost`) |
| `ui` / `ui-app` / `native-gui` | `manifold-ui` / `manifold-native-gui` | Presentation-only `egui` client, standalone `eframe`/Wasm shell (`ui-app`), and zero-WebView native plug-in editor with OS AccessKit |
| `editor` | `manifold-editor` | Cross-platform WebView editor host + embedded standard Manifold web UI assets + local `WebAssetServer` |
| `clap` / `vst3` | `manifold-clap` / `manifold-vst3` | Native CLAP and VST3 plug-in adapters (`export_clap_plugin!()` / `export_vst3_plugin!()`, automatically forwarding enabled packs & GUI features) |
| `full` | — | `all-packs` + `faust` + `native` + `services` |

## Example

```rust
use manifold_audio::{Connection, GraphDescription, NodeKind, NodeSpec};

let registry = manifold_audio::registry()?;
let graph = GraphDescription {
    nodes: vec![
        NodeSpec {
            id: 1,
            kind: NodeKind::Oscillator {
                waveform: 0,
                frequency: 220.0,
                amplitude: 0.25,
            },
        },
        NodeSpec {
            id: 2,
            kind: NodeKind::Output,
        },
    ],
    connections: vec![Connection {
        from: 1,
        output_port: 0,
        to: 2,
        input_port: 0,
    }],
};

let mut plan = graph.compile_with_registry(48_000.0, 128, false, None, &registry)?;
let silence = [0.0f32; 128];
let mut left = [0.0f32; 128];
let mut right = [0.0f32; 128];
plan.process([&silence, &silence], [&mut left, &mut right]);
```

## License

MIT — see [LICENSE](https://github.com/ShamanicArts/manifold/blob/main/LICENSE).
