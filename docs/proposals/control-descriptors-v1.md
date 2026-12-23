# Native Control Descriptor Proposal (`#57`)

**Status:** Companion descriptor contract & versioned fixture for downstream Rune UI (`#57`, built on `#47`; Astra owns Rune UI rendering; strict `manifold.package` v1 readers stay untouched).

## 1. Descriptor Contract (`manifold.control-descriptors` v1)

`crates/manifold-project-js/src/control_descriptors.rs` extracts a deterministic, closed-enum descriptor set directly from a `ProjectPackage`'s `presentation.view`, `state.endpoints`, `#47` `ControlIdentitySnapshot`, and `host_slots(..., HostSurface::Exported)`:

- **Closed control types:** `"continuous" | "discrete-choice" | "toggle" | "keyboard"`. Unknown types (both in sidecar JSON and in `presentation.view[].type`) fail closed with `ControlDescriptorError::UnknownControlType`.
- **Unit, scale, bounds & defaults:** `unit` (`"Hz"`, `"s"`, `"dB"`, or `null`), `scale` (`"linear" | "log"`), `min`, `max`, `default`, `discrete`, `choices`, and `choiceValues`.
- **Stable automation targeting (`#47`):** every parameter control carries its authoritative `hostSlot` and `automationId == HOST_SLOT_BASE + hostSlot` (validated on parse and across package revisions).
- **Bounded parse ceiling:** `MAX_DESCRIPTOR_BYTES` (`16 MiB`) enforced before JSON decoding.

## 2. Versioned Fixtures & Replay

- `crates/manifold-project-js/tests/fixtures/glass-viola.control-descriptors.json`
- `crates/manifold-project-js/tests/fixtures/control-descriptors-unknown-type-refusal.json`

```sh
cargo test -p manifold-project-js --test native_control_descriptors -- --nocapture
```
