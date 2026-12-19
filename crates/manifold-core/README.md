# `manifold-core`

Pure-MIT, real-time-safe audio graph compiler, preallocated `ExecutionPlan`, and 55 core DSP/MIDI/CV primitives for **[Manifold](https://github.com/ShamanicArts/manifold)** — targeting both native Rust and `wasm32-unknown-unknown`.

Links **zero pack crates**: official DSP packs and third-party Rust nodes plug in through the same [`manifold-node`](https://crates.io/crates/manifold-node) (`manifold-node-v1`) `CustomNode` port.

## Install

```sh
# Lean core only (zero packs)
cargo add manifold-core

# Or install the batteries-included umbrella crate with optional pack features:
cargo add manifold-audio
```

## Highlights

- **Zero heap allocations on the audio thread:** graph compilation, scratch buffers, delay/PDC alignment, and voice state are preallocated in `ExecutionPlan` off-thread; live route edits and parameter changes cross lock-free boundaries.
- **Typed multi-port routing:** explicit `Audio`, `Control`, `Midi`, `Partials`, and `Ambisonics` ports, automatic delay compensation (PDC), feedback buses, and MPE per-note expression lanes.
- **Hardware denormal protection:** RAII FTZ/DAZ guard (MXCSR on x86/x86_64, FPCR on aarch64).
- **Wasm SIMD128 acceleration:** vectorized polyphonic unison oscillators on `wasm32`.

## License

MIT
