# manifold-blood

Pure-MIT opt-in adapter bridging Blood-compiled DSP packs into Manifold's
`manifold-node-v1` (`CustomNode` + `CustomNodeFactory`) port.

A single `.blood` DSP package compiles to:
- **WebAssembly** (`blood build ... --emit cdylib --target wasm32-unknown-unknown`)
  loaded directly by `manifold.wasm` with zero core changes.
- **Native shared library** (`blood build ... --emit cdylib`) loaded at runtime
  via `BloodDynamicPack::open(path)` for rapid iteration and equivalence testing.
- **Native static library** (`blood build ... --emit staticlib --rt-prefix <name>`)
  linked directly into CLAP/VST3/AUv3 plug-ins via `BloodNodeVtable`.
