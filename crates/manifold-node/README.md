# `manifold-node`

Lightweight, real-time-safe node contract and `manifold-node-v1` dynamic WebAssembly module ABI for **[Manifold](https://github.com/ShamanicArts/manifold)**.

Use `manifold-node` to author portable Rust DSP nodes (`CustomNode` + `CustomNodeFactory`) that run identically inside native hosts (CLAP, VST3, AUv3, standalone Rust) and browser `AudioWorklet` hosts (`export_node_module!`), without pulling in the graph compiler or any pack crates.

## Install

```sh
cargo add manifold-node
```

## Key Types

- `CustomNode`, `CustomNodeFactory`, `CustomProcessCtx`, `NodeRegistry`
- `SignalKind::{Audio, Control, Midi, Partials, Ambisonics}`
- `EventKind`, `TimedEvent`, `TransportState`, `GraphError`
- `dsp_math` — fast, real-time-safe transcendental approximations (`fast_tanh`, `fast_sin_unit`, `fast_tan`, `fast_exp2`, `fast_log2`, cubic delay interpolation)
- `export_node_module!` — generates the `manifold-node-v1` dynamic `.wasm` ABI exports

See [`docs/custom-nodes.md`](https://github.com/ShamanicArts/manifold/blob/main/docs/custom-nodes.md) for a full walkthrough.

## License

MIT
