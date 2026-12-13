# custom-tape-saturator

A custom DSP node for Manifold that lives outside the Manifold workspace and
needs no change to `manifold-core`. It registers `shamanic/tape-saturator`, a
stereo analog tape saturator:

| id | name   | range        | default | |
|----|--------|--------------|---------|-|
| 0  | drive  | 0.5 – 12     | 2.0     | gain into the `tanh` curve |
| 1  | bias   | −0.5 – 0.5   | 0.0     | asymmetry; adds even harmonics |
| 2  | warmth | 0 – 1        | 0.35    | one-pole low-pass, 18 kHz → 300 Hz |
| 3  | mix    | 0 – 1        | 1.0     | dry/wet |

Meter band 0 is the output peak, band 1 how far the last block drove into the
curve (0 linear, 1 fully saturated). `spec.json` is the portable spec; a test
keeps it equal to the factory's.

Register it, then parse and prepare projects with that registry:

```rust
let mut registry = manifold_core::custom_node::NodeRegistry::new();
custom_tape_saturator::register(&mut registry)?;
let registry = std::sync::Arc::new(registry);
let project = manifold_native::project::NativeProject::parse_with_registry(&json, &registry)?;
```

A project node names the type and may seed parameters through `config`:

```json
{ "id": 2, "type": "shamanic/tape-saturator", "config": { "drive": 2.8, "warmth": 0.65 } }
```

A CLAP or VST3 product built on `manifold-plugin-host` calls
`manifold_plugin_host::install_node_registry(registry)` once before its first
instance, or constructs `GraphHost::new_with_registry`.

```sh
cargo test --manifest-path examples/custom-tape-saturator/Cargo.toml
```
