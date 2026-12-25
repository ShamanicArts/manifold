# Native Desktop, CLAP & VST3 Plug-in Builds

The exact same Rust DSP crate (`crates/manifold-core`) compiles to WebAssembly (`crates/manifold-web`) and native plug-in targets (`crates/manifold-native`, `crates/manifold-plugin-host`, `crates/manifold-clap`, `crates/manifold-vst3`).

## 1. Exporting Any `Device` to Native CLAP & VST3

Any `createEffect` or `createInstrument` module can be packaged into a validated `manifold.package` + `manifold.plugin-export` manifest and compiled straight into standalone CLAP and VST3 plug-ins (no manual Rust DSP glue required):

```bash
# 1. Package any Device into a portable manifold.package + export.json manifest (works anywhere, no Rust needed):
manifold package instrument.js --out ./dist-pkg \
  --id arts.example.my-synth --name "My Synth" --vendor "My Studio"

# 2. Compile straight into native CLAP + VST3 bundles (standalone via crates.io — zero repo clone needed; pass --repo only to override with a local checkout):
manifold export instrument.js --out ./dist-plugin
# Optional flags: --format clap,vst3 | --editor auto|native|webview | --no-editor | --target <triple> | --json
```

In JavaScript, you can also build the same validated contracts directly from `@shamanicarts/manifold/package` using `createDevicePackage(device, opts)` and `createPluginExportManifest(opts)`.

**Bowed-string releases.** A low `bowedString` note can ring for more than ten seconds. The node reports an unknown tail (`None` in the graph, `u32::MAX` in the pack ABI). For an offline bounce, send a note-off and use `TailPolicy::PlanTailOrSilence` with a silence threshold and a maximum duration that suit the patch. A fixed duration will cut the render at the requested frame.

## 2. Building from the Manifold Source Checkout

```bash
# Run core Rust DSP tests
cargo test -p manifold-core

# Build WebAssembly runtime (packages/manifold/runtime/manifold.wasm)
./scripts/build-wasm.sh

# Build prepared WebAssembly runtime (packages/manifold/runtime/manifold-prepared.wasm)
./scripts/build-prepared-wasm.sh

# Build default Linux x86_64 CLAP / VST3 bundles -> target/clap/Manifold.clap, target/vst3/Manifold.vst3
./scripts/build-clap.sh
./scripts/build-vst3.sh
```

Portable project JSON documents serialized via `device.toProjectJson()` or `createDevicePackage(device)` load identically across headless Node, browser `AudioWorklet`, and native CLAP/VST3 hosts.
