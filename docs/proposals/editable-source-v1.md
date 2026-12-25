# Editable Source Preservation Proposal (`#55`)

**Status:** Companion shared-contract proposal (flagged for downstream review alongside `#52`, `#53`, and `#54`; strict `manifold.package` v1 readers stay untouched and Studio remains pinned to `cc42fb663`).

## 1. Separate Identities for Editable Original vs Generated Runnable Device

Manifold's canonical `manifold.package` v1 stores the runnable compiled controller bundle (`control.bundle` + `control.sha256`) and lowered DSP graph (`state`). Editable authored source (`*.mjs` / `*.ts` / `*.blood`) belongs in a companion `manifold.editable-source` v1 sidecar (`crates/manifold-project-js/src/editable_source.rs`) with strictly separate identity:

- **Distinct identity:** `sourceId` (e.g. `arts.shamanic.manifold.koto-harp:source`) MUST NOT equal `buildRelationship.generatedPackageId` (`arts.shamanic.manifold.koto-harp`); `sourceSha256` hashes the exact UTF-8 original bytes independently from `generatedPackageSha256` and `generatedBundleSha256`.
- **Explicit dialect, revision & build status:** `dialect` (`"manifold-js-esm" | "manifold-ts-esm" | "manifold-blood"`), `sourceRevision`, `encoding: "utf-8"`, and `buildStatus` (`"built" | "unbuildable-draft"`).
- **Zero execution & bounded size on open:** `EditableSourceEnvelope::parse` (delegating to `parse_with_max_bytes(..., MAX_SOURCE_BYTES)` with a `16 MiB` default cap) enforces size limits before JSON decoding or hashing and verifies exact schema keys, UTF-8 text integrity (`sourceSha256`), and identity separation strictly as inert bytes — never executing, parsing, or compiling `sourceText`.
- **Lossless preservation of drafts:** comments, multi-script Unicode, CRLF/LF formatting, and intentionally unbuildable syntax-error drafts round-trip byte-for-byte while the last-known-good generated `manifold.package` v1 continues producing bit-identical audio.

## 2. Versioned Fixtures & Replay

- `crates/manifold-project-js/tests/fixtures/koto-harp.editable-source.json` (`built` original paired to `koto-harp.manifold.json`)
- `crates/manifold-project-js/tests/fixtures/koto-harp-unbuildable-draft.editable-source.json` (`unbuildable-draft` with comments, Unicode, broken syntax, and an infinite-loop trap proving zero execution on open)
- `crates/manifold-project-js/tests/fixtures/editable-source-corrupt-hash-refusal.json` (tampered `sourceSha256` refusal fixture)

```sh
cargo test -p manifold-project-js --test editable_source_preservation -- --nocapture
```
