# Native Desktop, CLAP & VST3 Plug-in Builds

The exact same Rust DSP crate (`crates/manifold-core`) compiles to WebAssembly (`crates/manifold-web`) and native plug-in targets (`crates/manifold-native`, `crates/manifold-plugin-host`, `crates/manifold-clap`, `crates/manifold-vst3`).

```bash
# Run core Rust DSP tests
cargo test -p manifold-core

# Build WebAssembly runtime (packages/manifold/runtime/manifold_filter.wasm)
./scripts/build-wasm.sh

# Build prepared WebAssembly runtime (packages/manifold/runtime/manifold_prepared.wasm)
./scripts/build-prepared-wasm.sh

# Export Linux x86_64 CLAP bundle -> target/clap/ManifoldFX.clap
./scripts/build-clap.sh

# Export Linux x86_64 VST3 bundle -> target/vst3/ManifoldFX.vst3
./scripts/build-vst3.sh
```

Portable project JSON documents serialized via `device.toProjectJson()` or `runtime.save()` load identically across headless Node, browser `AudioWorklet`, and native CLAP/VST3 hosts.
