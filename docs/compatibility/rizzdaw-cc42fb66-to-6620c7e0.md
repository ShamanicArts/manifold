# RizzDAW × Manifold Compatibility Report (`cc42fb66` → `6620c7e0`)

Source-verified upstream compatibility queue (**M1 / M2 / M3**) requested in `mojomast/rizzdaw#14#issuecomment-8053214653`.

## Verified Live References

| Repo | Role | Exact Commit / Tag | Notes |
|---|---|---|---|
| `ShamanicArts/manifold` | Downstream pin (baseline) | `cc42fb663b94811eea403b369a63cc8c53659d03` (`v0.2.38`) | Workspace MSRV `1.88` |
| `ShamanicArts/manifold` | Upstream target (base) | `6620c7e0a7e858408fcda05e55473b58c943c65e` (`v0.2.49`) | Workspace MSRV `1.99.1` |
| `mojomast/rizzdaw` | Downstream reference (read-only) | `20b76f8704822207e0a4276d7fc3236daa9903df` | Rust `1.100.1` (`docs/rune/s1-register.md`), root `Cargo.toml` `rust-version = "1.95"`; pins Manifold at `cc42fb66` across `experimental/manifold-instrument`, `experimental/rune`, `experimental/workspace-ui-preview`, and `experimental/rune/check_studio.py` |

---

## M1 — Surface-by-Surface Diff Audit (`cc42fb66` → `6620c7e0`)

All findings below are verified directly against `git diff cc42fb663b94811eea403b369a63cc8c53659d03..6620c7e0a7e858408fcda05e55473b58c943c65e` and read-only inspection of `mojomast/rizzdaw@20b76f87`.

### 1. `manifold.package` v1 Envelope
- **Files:** `packages/manifold/package.js`, `crates/manifold-project-js/src/package.rs`
- **Diff status:** **Zero lines changed.**
- **Compatibility:** **100% wire-compatible.** Strict v1 key validation (`format: "manifold.package"`, `schemaVersion: 1`, `packageId`, `packageVersion`, `control`, `state`, optional `presentation`), `PORTABLE_CONTROLLER_BUNDLE` content and SHA-256 verification, and fail-closed rejection on unknown keys or non-v1 `schemaVersion` are unchanged.

### 2. `manifold.graph-workspace` v1 Project State
- **Files:** `crates/manifold-native/src/project/{parse,prepare,save}.rs`
- **Diff status:**
  - `parse.rs`: **Zero lines changed.**
  - `save.rs`: **Zero lines changed.**
  - `prepare.rs`: **44 lines changed** — `decoded_asset_bytes` accounting now installs the stereo asset first and queries actual stored float count via `export_node_resource(node, 0, STEREO_PCM, 0, &mut [], &mut [])`, falling back to `raw_floats.max(resampled_frames * 2)` when a custom node omits `export_resource` and `source_rate != sample_rate`.
- **Compatibility:** **Wire-compatible.** Saved `manifold.project` / `manifold.graph-workspace` v1 JSON documents parse and save identically. Hosts applying strict `ResourceLimits` (`ResourceLedger`) on upsampled PCM assets (e.g. `granulator` loading 44.1 kHz into 48/96 kHz) will now see accurate post-resample byte charges rather than raw input byte counts.

### 3. `presentation.view` & Portable Widget Extensions
- **Files:** `packages/manifold/ui-spec.json`, `packages/manifold/ui/project-view.js`, `crates/manifold-ui/src/{lib,spec_generated,widgets_extended,widgets_pro}.rs` (introduced in `ebd33d2a`)
- **Diff status:** Added 6 portable extended component types to `portableComponentTypes` (now 29 total):
  - `wavetable`, `timeline`, `waveform`, `euclidean`, `granular`, `dynamics-history`
  - Added machine-checked `widgets` catalog in `ui-spec.json` and `scripts/check-ui-parity.sh` for 1:1 JS ↔ native `manifold-ui` parity.
- **Compatibility:** **Additive.** `ProjectPackage::parse_with_registry` and `readProjectPackage` validate `presentation` shape (`view` array, optional `theme`, optional `webView`) without rejecting new component type names. Older `cc42fb66` UI renderers that only dispatch the original 23 component types will ignore/fallback-render the 6 new types if a package authors them; packages sticking to the baseline component set render identically across both versions.

### 4. `manifold-project-js` Session Build Identity
- **Files:** `crates/manifold-project-js/src/{lib,psychoscript_adapter}.rs`, `crates/manifold-project-js/build.rs`
- **Diff status:**
  - Removed fields from `SessionBuildIdentity`: `psychoscript_identity`, `vm_identity_verified`, `vcs_rev`.
  - Removed function: `session_build_identity_verified()`.
  - `build.rs` no longer reads `../../Cargo.lock` or `.git/HEAD`; `session_build_fingerprint()` hashes strictly crate-local inputs (`MFJSSES2\0`, `CARGO_PKG_NAME`, `CARGO_PKG_VERSION`, `rustc_version`, `target`, `profile`, `features`, `source_sha256`, pointer width, endianness) so workspace builds, crates.io tarballs, git/path deps, and custom `CARGO_HOME` layouts behave identically.
  - Added `host_build_identity_from_cargo_lock(host_label: &str, cargo_lock: &str) -> Result<[u8; 32], ScriptError>` (domain `MFJSHOSTLOCK1\0`, combined with `MFJSSES2-HOST\0` via `session_build_fingerprint_with_host_identity`) for downstream hosts that want to bind their own outer app version and locked `psychoscript` resolution into saved session blobs.
  - `save_session_state()` / `load_with_session_state()` no longer refuse external consumers by default.
- **Compatibility:** **API break for callers reading removed `SessionBuildIdentity` fields; deterministic snapshot invalidation on upgrade.** Persisted `MFJSSES2` PsychoScript session blobs saved under `cc42fb66` (`0.2.38`) will deterministically fail closed (`ScriptError::InvalidSession`) when loaded under `6620c7e0` (`0.2.49`) because both the crate version/source hash and the hashed fingerprint inputs changed. Portable `state` JSON inside `manifold.package` v1 is unaffected and re-hydrates cleanly.

### 5. `manifold-node` / `CustomNode` / `NodeCapabilities`
- **Files:** `crates/manifold-node/src/{lib,custom_node,events,param_scale,presentation,tempo_map,timeline}.rs`
- **Diff status:**
  - `NodeCapabilities` gained 5 `bool` fields (all `false` in `NodeCapabilities::NONE`):
    1. `supports_note_occurrence_id`
    2. `supports_panic`
    3. `supports_note_expression`
    4. `supports_poly_pressure`
    5. `supports_atomic_parameter_commit`
  - Added `EventNegotiation` (`Native`, `LegacyDowngradeRequired`, `Unsupported`) and `NodeCapabilities::intersect_event_capabilities`.
  - Added zero-alloc `TempoMap`, `TransportSpan`, and `timeline` slicing/fade/loop/punch primitives; wired `CustomProcessCtx::transport_span()`.
  - Added `resource::OPAQUE_STATE` encoding/decoding helpers (`encode_opaque_meta`, `decode_opaque_meta`, `opaque_state_float_len`, `encode_opaque_bytes_at`, `decode_opaque_bytes`).
  - Added `DevicePresentationSpec` v1 (`PRESENTATION_SCHEMA_VERSION_V1`, `parse_presentation_json`, optional default-`None` `CustomNodeFactory::presentation_spec()` on non-`wasm32`) and `ParamScale`.
- **Compatibility:** **Mostly additive; struct-literal break on `NodeCapabilities`.** Existing `CustomNode` and `CustomNodeFactory` trait impls remain source-compatible (all new trait methods have defaults). Any downstream `NodeCapabilities { ... }` struct literal that omits `..NodeCapabilities::NONE` will fail to compile until updated.

### 6. `manifold-core`, `manifold-pack-*`, and `catalog.generated.js`
- **Files:** `crates/manifold-core/src/**`, `crates/manifold-pack-*/src/**`, `packages/manifold/catalog.generated.js`
- **Diff status:**
  - `bowed-string` (`manifold-pack-synth`): `freqHz` catalog & factory maximum raised from `2000.0` to `4200.0 Hz` (`ee8f0884`), and capability `supportsPanic: true` added.
  - Pack capabilities surfaced in `catalog.generated.js`:
    - `supportsAtomicParameterCommit: true`: `granulator`, `multiband-dynamics`, `plucked-string`, `shimmer`, `wavefolder`
    - `supportsPanic: true`: `bowed-string`, `main-voice-bank`
  - `manifold-core`: added compile-time `ParallelDag`, `ExecutionPlan::process_parallel`, lock-free `AudioWorkerPool`, `TempoMap`/`TransportSpan` propagation, timed custom MIDI drain FIFO ordering & monotonic split-block offsets, transactional live-route rollback, and SVF non-finite recovery.
  - **RizzDAW-linked pack kernels (`20b76f87`):**
    - `manifold-pack-synth::plucked_string::PluckedString`: public Rust API (`PluckedString::new`, `DEFAULTS`, parameter IDs `0..=8`, `set_parameter`, `process_block`) is **unchanged**. Behavioral refinement: denormal flushing (`1e-24`) and waveguide quiet-tail tracking (`quiet_samples == DELAY_SIZE`) now run per sample against pre-level waveguide activity rather than per block against post-level peak, making idle entry bit-identical across block sizes and preserving ringing tails during `level == 0` mute.
    - `manifold-pack-compose::euclidean_seq`: `compute_euclidean` signature and output are **unchanged**; additive `MAX_STEPS`, `compute_euclidean_downbeat`, `drain_midi_output_with_offsets`, `process_block_with_span`.
    - `manifold-pack-spectral::granulator`: `Granulator`, `DEFAULTS`, `PARAM_COUNT`, `set_value` are **unchanged**; additive `SharedStereoSource`, `GranulatorBehavior`, `GrainSnapshot`, `new_source_only*`, `reset_with_seed`, `snapshot_active_grains`, `export_resource(STEREO_PCM)`.

### 7. `manifold-plugin-host`, Workspace Crates, and MSRV
- **Files:** `Cargo.toml`, `crates/manifold-plugin-host/src/lib.rs`, `crates/manifold-{stream,io,host-clap,blood}/`
- **Diff status:**
  - `manifold-plugin-host`: added lock-free `PublishedRuntimeMeta` + `RuntimeMetaSnapshot` (`publish_control`, `publish_audio`, `snapshot`, `latency_samples`, `GraphHost::published_runtime_meta`).
  - Workspace crate version bumped `0.2.38 → 0.2.49`.
  - Workspace MSRV bumped `rust-version = "1.88" → "1.99.1"`.
  - Added 4 opt-in workspace crates: `manifold-stream`, `manifold-io`, `manifold-host-clap`, `manifold-blood`.

---

## Required Host Changes for RizzDAW (`20b76f87`)

RizzDAW at `20b76f87` links Manifold **only** in three experimental sub-crates (never in the root workspace):
- `experimental/manifold-instrument` → `manifold-pack-synth` (`default-features = false`) — uses `PluckedString` + `DEFAULTS`
- `experimental/rune` (`manifold-experimental` feature) → `manifold-pack-compose`, `manifold-pack-spectral` (`default-features = false`) — uses `euclidean_seq::compute_euclidean` and `granulator::{DEFAULTS, Granulator, PARAM_COUNT, set_value}`
- `experimental/workspace-ui-preview` → `manifold-pack-compose` (`default-features = false`) — uses `euclidean_seq::compute_euclidean`

### (a) Zero-Change Drop-In Compatible Surfaces
- All three currently linked pack crates (`manifold-pack-synth`, `manifold-pack-compose`, `manifold-pack-spectral`, `default-features = false`) compile without API changes for every symbol imported by `rizz-manifold-instrument`, `rizzdaw-rune`, and `workspace-ui-preview`.
- `manifold.package` v1 and `manifold.graph-workspace` v1 JSON envelopes and strict v1 parsers are wire-identical.
- **Verification note (not an API break):** Because `PluckedString` switched quiet-entry detection and denormal flushing from per-block to per-sample (pre-level), RizzDAW should re-verify any `blake3` golden audio hashes in `experimental/manifold-instrument` that span a long decay tail into silence or a muted (`level == 0`) segment when evaluating a future repin.

### (b) Additive Opt-In Surfaces (No Action Required Unless Adopted)
- `Granulator` `SharedStereoSource`, `GranulatorBehavior` (`reset_seed`, `immediate_first_grain`), and `snapshot_active_grains` (`GrainSnapshot`) for zero-copy media sharing and UI grain visualization.
- `DevicePresentationSpec` v1 (`CustomNodeFactory::presentation_spec()`), `ParamScale`, and `parse_presentation_json`.
- `TransportSpan` / `TempoMap`, `ParallelDag` / `process_parallel`, `PublishedRuntimeMeta`, `host_build_identity_from_cargo_lock`.
- Opt-in workspace crates (`manifold-stream`, `manifold-io`, `manifold-host-clap`, `manifold-blood`) and 6 new portable UI widgets.

### (c) Breaking / Attention Items (Separate Downstream Review Required)
1. **MSRV `1.99.1`:** Manifold's workspace `rust-version` rose from `1.88` to `1.99.1`. RizzDAW's active locked toolchain is already **Rust `1.100.1`** (`docs/rune/s1-register.md`), so active builds satisfy MSRV; however, RizzDAW's root `Cargo.toml` still declares `rust-version = "1.95"`, so any future promotion into the root workspace or CI check under `1.95` will require raising MSRV to `>= 1.99.1`.
2. **Pin guard in `experimental/rune/check_studio.py`:** Line 20 hardcodes `cc42fb663b94811eea403b369a63cc8c53659d03` as the expected Manifold rev (alongside `Cargo.toml` / `Cargo.lock` pins). Keep unchanged until downstream repin approval.
3. **If adopting `manifold-project-js`:**
   - Do not read removed `SessionBuildIdentity` fields (`psychoscript_identity`, `vm_identity_verified`, `vcs_rev`) or call `session_build_identity_verified()`; use `host_build_identity_from_cargo_lock` + `save_session_state_with_host_identity` / `load_with_session_state_with_host_identity` when host-lock binding is desired.
   - Any persisted `MFJSSES2` session snapshots from `cc42fb66` are deterministically refused on `6620c7e0` and must be re-created from portable `state`.
4. **If authoring custom `CustomNodeFactory` impls:** Always spread `..NodeCapabilities::NONE` in `NodeCapabilities` struct literals so the 5 new capability flags default safely.
5. **If upgrading `bowed-string` hosts:** `freqHz` upper bound increased from `2000.0` to `4200.0 Hz`, changing normalized↔physical mapping for `bowed-string` parameter `0`.
6. **Strict v1 contract preserved:** Upstream intentionally did **not** relax `manifold.package` v1 or `manifold.graph-workspace` v1 validation rules, and never executes package scripts automatically on parse.

---

## M2 & M3 — Synthetic Fixture Inventory & Expected Outcomes

All 7 fixtures live in `crates/manifold-project-js/tests/fixtures/compat-m1-m3/`. They are deterministic, minimal, UTF-8 JSON documents using `PORTABLE_CONTROLLER_BUNDLE` (`sha256: 1f961d5342fae9708e6d700d31d9950c7090ba32f415152540e34e4d00125f80`) with zero binary blobs, zero private audio, and zero credentials.

| # | Fixture File | Bytes | SHA-256 | Class |
|---|---|---|---|---|
| 1 | `param-identity-v1-a.manifold.json` | 4899 | `e7dd0f8fd97b4972aba8a250c2426716bc18f53029140ebe77af211940242804` | Valid core `svf`+`gain` baseline (`slot 0 -> /tone/cutoff`, `1 -> /tone/resonance`, `2 -> /output/level`) |
| 2 | `param-identity-v1-b-reordered.manifold.json` | 4899 | `0136b24bee74513dd20e2dddf532e7bcccda3f20506cc1f0c8bd559014c20929` | Same identity/slots/values with reversed `endpoints`, `controls`, `presentation.view`, `initialParameters`, `hostBindings`, `hostAssignments` |
| 3 | `param-identity-duplicate-slot-invalid.manifold.json` | 4899 | `e05007e484d8194377da20c23f0322cbdb067110dcd0c49256929599621de341` | Negative control: two `hostBindings` claim `slot: 0` |
| 4 | `missing-pack-node.manifold.json` | 7475 | `1609f1a14e1e9605c7ffb4421014854e96e10ad098344badf6711c820417d444` | Valid v1 package referencing pack-only type `manifold/plucked-string` with embedded `customSpec` |
| 5 | `unsupported-package-schema-v2.manifold.json` | 4902 | `2268dbb032570b31240382d2edc449b4ae83c42064d56315110d9753da5be852` | Forward envelope refusal (`schemaVersion: 2`) |
| 6 | `unsupported-state-schema-v2.manifold.json` | 4900 | `22891f35b775960bf63c479e63794cf47280779b4120cb45fd396a953b1548c9` | Forward project state refusal (`schemaVersion: 1` envelope, `state.schemaVersion: 2`) |
| 7 | `corrupted-bundle-hash.manifold.json` | 4899 | `4e68162e676ef8133e5b6410cdd18e7aed611471bb21e237f6dd116bdc06390f` | Pre-execution integrity refusal (`control.sha256` final nibble flipped `...f80 -> ...f81`) |

### Expected Round-Trip & Safe Refusal Matrix

| Fixture | Rust (`ProjectPackage::parse_with_registry` + `NativeProject`) | JS (`readProjectPackage` + `GraphWorkspace.fromProject` + Wasm) | Original Bytes |
|---|---|---|---|
| `param-identity-v1-a` & `param-identity-v1-b-reordered` | Both parse on empty `NodeRegistry`; identical `endpoint_host_slot` (`0 -> /tone/cutoff`, `1 -> /tone/resonance`, `2 -> /output/level`), identical `host_slots(..., HostSurface::Exported)`, identical sorted `parameter_endpoints()` and `controls()`, identical non-default parameter readback by stable path (`/tone/cutoff = 640`, `/tone/resonance = 0.25`, `/output/level = 0.45`) before and after `save_state -> save_with_state -> parse_with_registry -> prepare`, and **bit-exact** stereo audio render (`to_bits()` equal across 4×128 frames at 48 kHz) both A vs B and pre-save edited vs reopened restored audio | Both parse; identical `hostSlotForPath`, `listHostBindings()`, `listHostAssignments()`, `listParameters()`, `listControls()`, identical non-default parameter readback by stable path (`/tone/cutoff = 640`, `/tone/resonance = 0.25`, `/output/level = 0.45`) and `(nodeId, id)` before and after `saveProjectPackage -> readProjectPackage -> GraphWorkspace.fromProject` round-trip | Untouched |
| `param-identity-duplicate-slot-invalid` | Fails closed: `Err(PackageError::Project("Invalid(\"host binding target\")"))` | Fails closed: `GraphWorkspaceError { code: "invalid-host-binding" }` | Untouched |
| `missing-pack-node` | Empty `NodeRegistry`: fails closed with `Err(PackageError::Project("UnsupportedNode(\"manifold/plucked-string\")"))`. With `manifold/plucked-string` factory registered: parses, prepares (`48 kHz`, 64 frames), renders finite audio, and round-trips `save_with_state` (still rejected by empty registry) | `readProjectPackage` + `GraphWorkspace.fromProject` inspects embedded `customSpec` metadata cleanly (`slot 0 -> /string/freq`, `1 -> /string/decay`). Against lean `manifold.wasm`: `hasExternalType === false` and `addCustomNode === false` (fails closed). With `manifold-synth.wasm` loaded: `hasExternalType === true`, `addCustomNode === true`, `manifold_prepare(48000, 128) === 1` | Untouched |
| `unsupported-package-schema-v2` | Fails closed pre-execution: `Err(PackageError::Invalid("package format"))` | Fails closed pre-execution: `TypeError("Invalid Manifold package: manifest")` | Untouched |
| `unsupported-state-schema-v2` | Fails closed pre-execution: `Err(PackageError::Project("Invalid(\"project version\")"))` | Fails closed pre-execution: `GraphWorkspaceError { code: "unsupported-project" }` | Untouched |
| `corrupted-bundle-hash` | Fails closed pre-execution: `Err(PackageError::BundleHash)` | Fails closed pre-execution: `TypeError("Invalid Manifold package: controller hash")` | Untouched |

### Exact Upstream Tests & Verification Commands

- **Rust integration test:** [`crates/manifold-project-js/tests/package_compat_m1_m3.rs`](../../crates/manifold-project-js/tests/package_compat_m1_m3.rs) (4 tests covering all 7 fixtures)
- **JS integration test:** [`web/tests/package-compat-m1-m3.test.js`](../../web/tests/package-compat-m1-m3.test.js) (4 tests cross-reading all 7 fixtures)

```sh
# Rust formatting, clippy, and M1–M3 integration suite (Rust >= 1.99.1)
cargo fmt --all --check
cargo clippy -p manifold-project-js -p manifold-native --all-targets -- -D warnings
cargo test -p manifold-project-js --test package_compat_m1_m3

# JS formatting and M1–M3 cross-read parity suite
npm --prefix web run format:check
node --test web/tests/package-compat-m1-m3.test.js
```
