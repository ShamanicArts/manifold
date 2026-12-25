# Embedded Assets & Provenance Proposal (`#54`)

**Status:** Companion shared-contract proposal (flagged for downstream review alongside `#52` and `#53`; strict `manifold.package` v1 readers stay untouched and Studio remains pinned to `cc42fb663`).

## 1. Self-Contained Embedded PCM & Relocation

Manifold's existing `manifold.package` v1 `state.assets` embeds stereo 32-bit little-endian IEEE 754 PCM (`pcmF32Base64`) directly inside the portable package, allowing sampled instruments to reopen after arbitrary directory/machine relocation with zero external sample-library paths.

## 2. Companion Provenance, Rights & Bounded Decode (`manifold.asset-provenance` v1)

`crates/manifold-project-js/src/asset_provenance.rs` adds a strict companion sidecar (`*.asset-provenance.json`) covering:
- **Package binding:** `packageId`, `packageVersion`, and exact `packageSha256`.
- **Format & geometry verification:** `format: "pcm_f32le"`, `channels: 2`, `sourceRate` (`8_000..=384_000 Hz`), `frames > 0`, `byteLength == frames * 8`, bijective coverage of every embedded asset node (refuses both missing and undocumented assets).
- **Cryptographic digest & finite bounds:** SHA-256 of decoded PCM bytes (`pcmSha256`) and finite-check over every decoded `f32` sample.
- **Provenance & rights metadata:** `origin` (`"generated" | "recorded" | "licensed"`), non-empty `licenseSpdx`, `rightsHolder`, and `attribution`.
- **Bounded pre-parse decode gate:** `AssetProvenanceManifest::verify_package_bytes(package_bytes, max_total_decode_bytes)` verifies `packageSha256`, `packageId`/`packageVersion`, duplicate `nodeId` / array shape, and estimates upper-bound decoded bytes from base64 length and declared `byteLength` against `max_total_decode_bytes` **before** calling `base64::decode` or `ProjectPackage::parse_with_registry`. Exact integer `sourceRate` matching accepts both integer (`48000`) and Rust-serialized whole-number float (`48000.0`) JSON representations.

## 3. Versioned Fixtures & Replay

Generated with 100% original deterministic PCM by `examples/native-devices/embedded-sampler.mjs`:
- `crates/manifold-project-js/tests/fixtures/embedded-sampler.manifold.json`
- `crates/manifold-project-js/tests/fixtures/embedded-sampler.asset-provenance.json`
- `crates/manifold-project-js/tests/fixtures/embedded-sampler-damaged-refusal.manifold.json`

```sh
cargo test -p manifold-project-js --test embedded_assets_provenance -- --nocapture
```
