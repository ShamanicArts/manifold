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

## Explicit output latency

When two lanes of the same output bus have different processing latencies, the compiler delays the earlier lane to match the later one. For example, a direct lane and a processor reporting 37 frames now deliver the same source impulse at frame 37. Intentional echo time does not count as processing latency. Each named output bus has an independent reference by default. The plan still reports the greatest latency to the host.

Use `GraphDescription::compile_with_output_groups` to change that policy during preparation. Supply one entry per output bus in layout order. For a main pair, a stem and a direct monitor, `&[Some(0), Some(0), None]` synchronizes the first two buses and leaves all monitor lanes raw. Silent bindings stay silent. This option is applied during Rust compilation of a graph and does not change the version 1 I/O document.

Rings are charged to the same `CompileLimits::max_pdc_bytes` budget as internal parallel paths. Live edits that exceed prepared capacity return `GraphError::RouteChangeUnavailable` without changing the plan. Prepare and swap a new plan for those edits. Aligned tails include the residual delays.
