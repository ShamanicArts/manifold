# RFC: Manifold Device Container, State Snapshot & Asset Contract (`device-and-state-v1`)

> **Status:** Accepted — **Signed off by Lucas (2026-12-27).**  
> **Scope:** Layer 1 (Core Engine & Persistence Contract). Do **not** adopt downstream or ship as a stable wire contract until implementation and cross-runtime JS ↔ Rust conformance fixtures (§7) are landed and green in a stable `v0.2.x` release.  
> **Supersedes:** Experimental `PresetV2` / `resourcePool` prototypes (`@experimental` in `v0.2.64`–`v0.2.68-nightly.*`).

---

## 1. Motivation & Design Boundaries

Manifold serves four distinct audiences simultaneously:
1. **Commercial plug-in developers** shipping standalone CLAP/VST3/AU instruments and effects.
2. **DAW and host integrators** (e.g., RizzDAW) embedding Manifold graphs, managing project recall, live replacement, and shared asset libraries.
3. **Web & creative coders** authoring instruments/effects in the JS/TS Device DSL and sharing patches.
4. **AI agents** generating, inspecting, and validating Manifold devices programmatically.

Mixing **device definition** (what DSP topology, source code, and static tables define the instrument), **runtime instance state** (where the knobs, modulation routes, and user samples are right now), **preset curation** (tags, author metadata, banks, favorites), and **application workflows** (DAW browser, cloud sync, licensing) into one ad-hoc JSON blob breaks every audience at once.

This specification enforces a clean **four-layer boundary**:

| Layer | Responsibility | Stability & Ownership |
|---|---|---|
| **Layer 0 — Real-Time Engine (`manifold-core` / `manifold-node-v1`)** | Audio-thread `ExecutionPlan`, typed ports (`audio`/`control`/`midi`/`partials`/`ambisonics`), `CustomNode` resource/command slots, zero locks/allocs. | Frozen ABI (`manifold-node-v1`). |
| **Layer 1 — Device Container, State Snapshot & Asset Contract (THIS RFC)** | Portable on-disk/in-memory contract for **Devices**, **State Snapshots**, **Content-Addressed Assets (`MFR1`)**, **Asset Resolution (`AssetResolver`)**, and **Live Replacement / Rollback**. | **Canonical cross-runtime contract** (JS ↔ Rust bit-identical fixtures). |
| **Layer 2 — Curation & Library Conventions (Optional Helpers)** | Preset banks, tags, categories, morph pads, search indexes, user folders. Built *on top of* Layer 1 `StateSnapshot`s. | Happy defaults, never mandatory. Hosts may bring their own DB/library. |
| **Layer 3 — Product / DAW UX** | Preset browsers, cloud stores, drag-and-drop, collaborative sync, authorization. | 100% downstream product owned. |

**Core principle:** Manifold defines **Layer 1** strictly and provides **zero-opinion, rock-solid defaults** for Layer 2 so DAWs and plug-in developers can either adopt Manifold's defaults out of the box or plug in their own preset database without fighting the engine.

### 1.1 Package-Root Import-Graph Boundary (`@shamanicarts/manifold`)
To ensure downstream consumers and AI agents cannot accidentally import unsettled experiments as Core, the JS/TS package surface aligns directly with the layer boundaries:
- **`@shamanicarts/manifold` (root):** Stable Layer 1 Core DSL, graph/device contract, and canonical state/asset primitives only.
- **Explicit subpaths (`/browser`, `/ui`, `/morph`, `/analysis`, future `/client`):** Opt-in Layer 2/3 Happy Defaults (browser players, 28-theme UI kit, Voronoi/patch morph helpers, offline analysis workers).
- **`@shamanicarts/manifold/experimental/*`:** Unsettled/incubating prototypes (such as legacy `preset-v2` prior to `device-and-state-v1` graduation). Experimental exports are kept out of root `index.js` and carry explicit `@experimental` notices until promoted with a signed-off spec and migration note.

---

## 2. Container Format — Option A: Store-Only Canonical ZIP (`method 0`)

### Pick: Store-Only Canonical ZIP (`compression_method = 0`)
A portable **Manifold Device Container** (`.mfdevice`) and an optional bundled **State Archive** (`.mfstate`) use standard ZIP archives with the following canonical rules:

1. **Store-only (`method 0`):** Every entry MUST use `compression_method = 0` (uncompressed).
   - **Zero zip-bomb risk:** Decompressed size always equals compressed size; readers verify bounds in O(1) from the Central Directory before reading a single payload byte.
   - **Zero compression dependencies:** Pure MIT, tiny reader/writer in both Rust (`manifold-core`/`manifold-native`) and dependency-free JS ESM (`@shamanicarts/manifold`).
   - **Direct `mmap` / random-access streaming:** Large PCM samples and wavetables can be slice-read or memory-mapped directly by byte offset without decompressing the archive.
2. **Canonical path hygiene (mandatory refusal on violation):**
   - UTF-8 POSIX forward-slash paths only (`/`), no leading `/`, no `..` segments, no NUL bytes, no duplicate entry names, no Windows drive prefixes (`C:`), max path length `256` bytes.
   - Entry order in Central Directory MUST be lexicographically sorted by UTF-8 byte order for deterministic hashing and reproducible builds.
3. **Strict size & entry-count caps:**
   - Default reader limits (configurable by host): `MAX_ENTRIES = 4096`, `MAX_MANIFEST_BYTES = 1 MiB`, `MAX_GRAPH_BYTES = 8 MiB`, `MAX_ASSET_BYTES = 256 MiB` (aligned with `MAX_RESOURCE_STAGING_FLOATS` in §4), `MAX_CONTAINER_BYTES = 512 MiB`.
   - Readers MUST validate sizes before allocating and allocate lazily (`<= 64 KiB` initial capacity on streaming reads). Long-form multi-track audio beyond `MAX_RESOURCE_STAGING_FLOATS` SHOULD use streamed WAV/PCM24 entries inside the `method 0` container rather than a single monolithic `MFR1` frame.

### Why Not Deflate / Zstd / Tar / Custom Binary?
- **Deflate/Zstd ZIP:** Adds zip-bomb DoS surface, prevents direct byte-offset `mmap` for streamed PCM, and adds compression crates/JS polyfills. (PCM and float32 wavetables compress poorly anyway; compressed audio assets like FLAC/Opus can live inside a `method 0` entry if a host wants audio compression.)
- **Tar:** No central directory index — cannot inspect manifest or seek to one asset without scanning the whole file.
- **Custom binary container:** Loses universal inspectability (`unzip -l`, OS file tools, standard tooling).

---

## 3. Core Object Model (Separation of Device vs State)

### 3.1 `DeviceContainer` (`manifest.json` + `graph.json` + optional `source/` + `assets/`)

A `DeviceContainer` defines an **immutable device definition** (analogous to a compiled instrument/effect class).

```text
my-synth.mfdevice (Store-only ZIP, method 0)
├── manifest.json          # Required: identity, kind, schemaVersion, source provenance, pack deps
├── graph.json             # Required: lowered Layer 0 GraphDescription (always runnable without JS)
├── presentation.json      # Optional: portable UI layout / theme defaults
├── source/                # Optional: editable original authoring source
│   ├── device.js          #   e.g. Device DSL entrypoint
│   └── ...                #   imported local modules / Blood `.blood` sources
└── assets/                # Optional: content-addressed binary assets (MFR1)
    └── sha256-<hex>.mfr1
```

#### `manifest.json` Schema (`schemaVersion: 1`)
```json
{
  "format": "manifold.device",
  "schemaVersion": 1,
  "deviceId": "arts.shamanic.example.polysynth",
  "deviceVersion": "1.2.0",
  "kind": "instrument",
  "name": "Example Poly",
  "vendor": "Shamanic Arts",
  "io": {
    "audioInputs": 0,
    "audioOutputs": 2,
    "midiInputs": 1,
    "midiOutputs": 0
  },
  "requiredPacks": [
    { "id": "manifold/synth", "minAbi": 1 },
    { "id": "manifold/fx", "minAbi": 1 }
  ],
  "graphSha256": "<64-hex>",
  "source": {
    "entry": "source/device.js",
    "sourceSha256": "<64-hex>",
    "graphDerivedFromSourceSha256": "<64-hex>"
  },
  "extensions": {}
}
```

#### Instrument vs Effect Container Boundary (W094-R1 #5)
`manifest.kind` MUST be explicitly `"instrument"`, `"effect"`, or `"utility"`:
- **`"instrument"`:** Declares `midiInputs >= 1` (or trigger/control inputs) and `audioOutputs >= 1`; `audioInputs` MAY be `0` (or optional sidechain). Reject loading an `"instrument"` container into an effect-only host slot unless the host explicitly requests `"allowKindMismatch": true`.
- **`"effect"`:** Declares `audioInputs >= 1` and `audioOutputs >= 1`. Must never claim instrument-only MIDI note routing as a substitute for audio I/O.
- **`"utility"`:** Control/MIDI/analysis processor (`audioOutputs == 0` allowed when `midiOutputs >= 1` or control/meter endpoints exist).
- Exported standalone plug-ins bind `deviceId` into their state contract so a DAW preset saved from Device A is refused by Device B.

#### Editable Source vs Runtime Artifact Precedence (W094-R1 #4)
`DeviceContainer` preserves **both** the lowered runtime artifact (`graph.json`) AND optional editable source (`source/`):
1. **Runtime playback ALWAYS loads `graph.json` directly** (zero JS/PsychoScript execution required to open a project or render audio!).
2. **`source/` is preserved verbatim** alongside `graph.json` so studios, DAWs, and future authors can inspect, diff, and re-author the device.
3. **Provenance check (`sourceSha256`):**
   - `source.sourceSha256` is the SHA-256 over the canonical sorted file list + byte contents of `source/**`.
   - `source.graphDerivedFromSourceSha256` records which `sourceSha256` produced `graph.json`.
   - If `sourceSha256 == graphDerivedFromSourceSha256`, the source and compiled graph are **in sync**.
   - If they differ (e.g. a user edited `source/device.js` externally), a studio editor flags `"sourceModified": true` and prompts/recompiles `graph.json` off-audio; headless/DAW playback STILL runs `graph.json` deterministically unless the host explicitly opts into `recompileOnLoad`.

---

### 3.2 `StateSnapshot` (Lightweight Instance Recall / Presets)

A `StateSnapshot` captures **only the mutable runtime state** of a `DeviceContainer` — small enough to embed inside DAW project state (`CLAP`/`VST3`/`AU`), save as a single JSON preset file (`.mfstate.json`), or bundle with local user assets (`.mfstate` Store-only ZIP).

```json
{
  "format": "manifold.state",
  "schemaVersion": 1,
  "deviceId": "arts.shamanic.example.polysynth",
  "deviceVersion": "1.2.0",
  "name": "Warm Brass Lead",
  "parameters": {
    "/osc/detune": 0.18,
    "/filter/cutoff": 1450.0
  },
  "switches": {
    "/voices/mode": "legato"
  },
  "modRoutes": [
    {
      "id": "lfo1->cutoff",
      "source": "/mod/lfo1",
      "target": "/filter/cutoff",
      "amount": 0.35,
      "bipolar": true
    }
  ],
  "resources": [
    {
      "target": { "nodeKey": "osc1", "slot": 0 },
      "asset": {
        "scheme": "sha256",
        "digest": "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
        "kind": 7,
        "byteLength": 16448,
        "hint": "factory/wavetables/analog-saw.mfr1"
      }
    },
    {
      "target": { "scope": "graph", "slot": 0 },
      "asset": {
        "scheme": "sha256",
        "digest": "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
        "kind": 13,
        "byteLength": 4120,
        "hint": "session/morph-bank.mfr1"
      }
    }
  ],
  "retainedAssets": [
    {
      "scheme": "sha256",
      "digest": "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210",
      "kind": 1,
      "byteLength": 384028,
      "hint": "session/takes/unmounted-site-take.mfr1"
    }
  ],
  "extensions": {}
}
```

#### Key Rules for `StateSnapshot`
1. **Strict target addressing (eliminating `#` vs `:` drift):**
   - Resource targets MUST be structured objects:
     - `{ "nodeKey": "<string>", "slot": <u32> }` for named graph nodes,
     - `{ "nodeId": <u32>, "slot": <u32> }` for numeric graphs,
     - `{ "scope": "graph", "slot": <u32> }` (mapping to graph-level `NodeId(0)`) for graph-wide resources such as `MORPH_BANK` (`kind: 13`), keeping morph/site persistence cleanly inside the generic `resources` array without leaking `"morphSites"` into Layer 1,
     - `{ "controlGroup": "<prefix>", "slot": <u32> }` for explicit voice-clone fan-out rather than implicit prefix guessing.
   - NEVER use ad-hoc string concatenation like `osc:3` vs `osc#3`. Exact `nodeKey` match is required by default.
2. **Authoritative asset liveness root (`retainedAssets`):**
   - `resources[].asset` binds assets that are actively loaded into live graph/node slots.
   - Optional top-level `retainedAssets: [AssetRef]` declares additional assets referenced inside plugin-private `extensions` (e.g., unmounted Voronoi Field sites, alternate takes, or unused material layers).
   - DAW Collect & Save, portable archive bundlers, and asset garbage collectors MUST treat the union `resources[].asset ∪ retainedAssets[]` as the **authoritative liveness root**, keeping extension-owned assets alive and relocatable without ever parsing plugin-private `extensions`.
3. **Forward-compatibility & unknown-key preservation:**
   - Every schema object carries an explicit `"extensions": { "<reverse-dns-namespace>": ... }` bag for host/DAW/tool metadata (Layer 2 tags, DAW color, favorite star, morph coordinates).
   - Readers MUST preserve unknown `"extensions"` keys losslessly on round-trip and MUST NOT reject higher minor metadata fields inside `"extensions"`.
   - Breaking structural changes increment `schemaVersion` (integer). Unknown top-level keys outside `"extensions"` produce a structured diagnostic warning (in lenient studio mode) or explicit typed refusal error with key path (in strict validation mode) — never an opaque `Invalid("keys")`.
4. **Atomic validation before mutation:**
   - A `StateSnapshot` is parsed, schema-validated, finite-checked (rejecting `NaN`/`Infinity`), and have all required `AssetRef`s resolved **completely off the audio thread** before staging a swap.

---

## 4. Portable Resource Identity & Binary Wire Format (`MFR1`) (W094-R1 #2)

To eliminate JS ↔ Rust dialect drift (`FNV-1a` vs `SHA-256`, `dataF32Base64` vs `encoding: "f32le-base64"`, endianness, `-0.0`), **one single canonical binary format** defines both on-disk assets and content hashing across JS and Rust:

### `MFR1` Binary Framing (Little-Endian)
| Offset | Size | Field | Rule |
|---|---|---|---|
| `0` | `4` | `magic` | ASCII `b"MFR1"` (`0x4D 0x46 0x52 0x31`) |
| `4` | `2` | `version` | `u16 LE = 1` |
| `6` | `2` | `flags` | `u16 LE = 0` (reserved; non-zero refused in v1) |
| `8` | `4` | `resource_kind` | `u32 LE` (`manifold_node::resource::*`: `1 = STEREO_PCM`, `2 = PARTIAL_SET`, `3 = TEMPORAL_FRAMES`, `4 = TEMPORAL_RAW_FRAMES`, `5 = PEAKS`, `6 = TAP_TABLE`, `7 = WAVETABLE`, `8 = MODAL_TABLE`, `9 = MSEG_POINTS`, `10 = OPAQUE_STATE`, `13 = MORPH_BANK`) |
| `12` | `4` | `meta_len` | `u32 LE` count of `f32` metadata entries (`<= 256`) |
| `16` | `4` | `data_len` | `u32 LE` count of `f32` payload samples (`meta_len + data_len <= MAX_RESOURCE_STAGING_FLOATS = 57_601_024`, i.e. 10 min 48 kHz stereo + 1024 metadata floats; longer audio uses streamed WAV/PCM24 entries inside the `method 0` container) |
| `20` | `4` | `reserved` | `u32 LE = 0` |
| `24` | `4 * meta_len` | `meta` | IEEE-754 `f32 LE`, all finite, **`-0.0` canonicalized to `+0.0`** (`0x00000000`) |
| `24 + 4*meta_len` | `4 * data_len` | `data` | IEEE-754 `f32 LE`, all finite, **`-0.0` canonicalized to `+0.0`** |

### Canonical Content Digest (`sha256`)
- **Hash input:** Exact bytes of the canonical `MFR1` frame from offset `0` through `24 + 4*(meta_len + data_len)`.
- **Digest algorithm:** Lowercase 64-character hex **SHA-256** (`sha2` in Rust; WebCrypto `crypto.subtle.digest('SHA-256', ...)` / `node:crypto` in JS — zero FNV-1a).
- **Deduplication:** Two resources with identical `(resource_kind, meta, data)` produce the **exact same `MFR1` byte stream and exact same `sha256` digest** across JS, Wasm, and Native Rust.
- **Inline JSON transport (optional for small standalone `.mfstate.json`):** When a single JSON snapshot carries an embedded resource pool without a ZIP wrapper, each pool entry is keyed by its 64-hex `sha256` digest and carries `{ "format": "mfr1-base64", "bytes": "<standard-base64-of-MFR1>" }`. Readers verify `sha256(decode(bytes)) == key` and refuse any digest mismatch or dangling reference!

---

## 5. Three-Tier `AssetResolver` VFS & Missing-Resource Recovery (W094-R1 #7)

Neither `DeviceContainer` nor `StateSnapshot` hardcodes OS filesystem paths. Instead, hosts supply an **`AssetResolver`** port trait (Rust) / interface (JS) searched in deterministic order:

1. **Tier 1 — Ephemeral Session Pool (In-Memory):** Live-recorded/imported assets in the current session (e.g., user-dragged wavetable or captured loop before save).
2. **Tier 2 — Embedded Container (`assets/sha256-<hex>.mfr1`):** Self-contained assets bundled inside the `.mfdevice` or `.mfstate` archive.
3. **Tier 3 — Host / User Relocatable Library:** DAW sample library, factory pack directory, or content-addressed cache indexed by `sha256` (with `AssetRef.hint` used only as a human-readable relink suggestion, NEVER as a blind filesystem path!).

### Missing-Resource & Missing-Pack Policy
- **Missing Asset (`AssetRef` not found in Tiers 1–3):**
  - **Strict validation mode** (`OpenPolicy::Strict`, e.g. CI/export/conformance): **Refuse** with structured `MissingAssets(Vec<MissingAssetReport { target, digest, hint }>)`.
  - **Interactive / DAW recovery mode** (`OpenPolicy::Recoverable`): Load the graph with the affected slot silenced/bypassed (zero crash, zero audio NaN), retain the exact `AssetRef` untouched in state so saving doesn't destroy the link, and emit a structured `MissingAssets` diagnostic so the DAW can prompt the user to relocate/relink by `digest` or `hint`!
- **Missing Pack / Unknown Custom Node Type:**
  - **Strict mode:** Refuse with `MissingNodeTypes(Vec<String>)`.
  - **Recoverable mode:** Substitute a zero-latency pass-through `PlaceholderNode` (preserves original node JSON, parameters, and edges untouched so re-saving doesn't destroy the user's patch when opened on a machine lacking one pack!).

---

## 6. Live Replacement, Retirement & Rollback Guarantees (W094-R1 #6)

Every transition (`apply_state`, `replace_device`, `relink_asset`) obeys strict real-time invariants:

1. **Off-Audio Staging:** Parse, digest-verify, compile `ExecutionPlan`, allocate all node buffers, and populate resources strictly **off the audio thread**. If ANY step fails (bad digest, missing strict asset, invalid graph, non-finite parameter), **zero live state is modified** and the running audio graph continues uninterrupted (**atomic rejection**).
2. **State Transfer & Lock-Free Swap:** Transfer live DSP state (`transfer_state_from`) in O(N) via indexed `NodeId`/key mapping, then publish the new `ExecutionPlan` via a single atomic pointer / generation swap on the existing lock-free boundary.
3. **Safe Deferred Retirement:** The superseded `ExecutionPlan` and its owned buffers/resources are pushed to the off-audio retirement ring and freed **only after** the audio thread confirms adoption of the newer generation — never freed on the audio thread.
4. **Click-Free Crossfade & Rollback:**
   - Parameter-only `StateSnapshot` applies update smoothed targets without rebuilding the graph.
   - Structural graph replacements preserve active voices/delays where `transfer_state_from` succeeds or apply a short clickless crossfade/pre-warm.
   - Hosts retain the previous validated `StateSnapshot` handle so an undo/rollback re-applies cleanly with the same atomic guarantee.

---

## 7. Cross-Runtime Conformance Suite & Adoption Criteria (W094-R1 #3 & #8)

Before `device-and-state-v1` graduates from RFC/experimental to **stable**, the repository MUST ship a shared fixture directory `tests/fixtures/device-and-state-v1/` executed by **both** `cargo test` (Rust `manifold-native`) and `npm --prefix web test` (JS `@shamanicarts/manifold`):

### Mandatory Positive Fixtures
1. `minimal-effect.mfdevice` + `minimal-effect.mfstate.json` — Effect container + state round-trip (identical canonical JSON & `sha256` in JS and Rust).
2. `poly-instrument-with-wavetable.mfdevice` — Instrument container with `MFR1` wavetable asset, `-0.0` canonicalization test, and `source/` + matching `sourceSha256`.
3. `shared-asset-dedup.mfstate` — Two slots referencing the same `sha256` digest stored once in `assets/`.
4. `extensions-roundtrip.mfstate.json` — Unknown reverse-DNS `extensions` preserved byte-for-byte through Rust load → save → JS load → save.
5. `relocatable-tier3-asset.mfstate.json` — Missing from Tier 2, resolved via Tier 3 `AssetResolver` by `sha256`.
6. `retained-extension-assets.mfstate` — Asset listed only in `retainedAssets` (referenced by plugin-private `extensions`) survives Collect & Save / portable bundle GC intact without the host parsing `extensions`.

### Mandatory Refusal Fixtures (Both JS & Rust MUST Reject With Matching Error Codes)
1. `bad-zip-deflate.mfdevice` — Entry with `compression_method = 8` (refused: `UNSUPPORTED_COMPRESSION`).
2. `bad-zip-traversal.mfdevice` — Entry path `../escape.json` (refused: `INVALID_ENTRY_PATH`).
3. `bad-zip-duplicate.mfdevice` — Duplicate Central Directory entry name (refused: `DUPLICATE_ENTRY`).
4. `bad-mfr1-digest-mismatch.mfstate.json` — Declared `sha256` does not match payload bytes (refused: `DIGEST_MISMATCH`).
5. `bad-mfr1-nonfinite.mfr1` — `NaN` or `Infinity` inside `meta` or `data` (refused: `NON_FINITE_DATA`).
6. `bad-dangling-asset-ref.mfstate.json` — Missing digest in `OpenPolicy::Strict` (refused: `MISSING_ASSET`).
7. `bad-device-id-mismatch.mfstate.json` — State `deviceId` does not match target exported device (refused: `DEVICE_ID_MISMATCH`).
8. `bad-kind-mismatch.mfdevice` — Instrument container loaded into strict Effect slot (refused: `KIND_MISMATCH`).

### Explicit Adoption Criteria (When Downstream Hosts Like RizzDAW May Adopt)
Downstream adoption is gated on **all five** conditions being met:
1. **Lucas sign-off** on this RFC (`Status: Accepted`).
2. **100% pass rate** of all positive and refusal fixtures in both Rust and JS in CI.
3. **Zero RT regressions:** Allocation-counting harness confirms zero audio-thread allocs/locks across load, swap, relink, and retirement.
4. **Published stable release** (`v0.2.x` stable tag, NOT `-nightly.*`) with migration notes from legacy v1 parameter-only presets (v1 presets remain readable throughout `0.2.x`).
5. **Explicit coordination sign-off** on the downstream tracking thread (`mojomast/rizzdaw#14`) with pinned commit SHA and fixture checksums.

---

## 8. Sign-Off Decisions (Approved by Lucas, 2026-12-27)

1. **Container format:** **Approved — Option A (Store-only Canonical ZIP, `method 0`).** Zero compression dependencies, zero zip-bomb surface, direct `mmap`/byte-offset streaming for PCM assets.
2. **State binding strictness:** **Approved — strict `deviceId` rejection** for standalone exported plugins; generic Studio shells continue to allow cross-device inspection.
3. **Missing-pack placeholders:** **Approved — `OpenPolicy::Recoverable` pass-through `PlaceholderNode`** preserving original node JSON, parameters, and edges losslessly when a session opens on a machine missing an optional pack (`OpenPolicy::Strict` continues to refuse).
4. **File extensions:** **Approved — `.mfdevice`** (device container) and **`.mfstate` / `.mfstate.json`** (bundled/JSON state snapshot).
5. **Package-root export layering (§1.1):** **Approved** — root `@shamanicarts/manifold` exposes Layer 1 Core DSL/contract only; Layer 2/3 happy defaults live on explicit subpaths (`/browser`, `/ui`, `/morph`, `/analysis`, etc.); unsettled prototypes live under `@shamanicarts/manifold/experimental/*`.

Downstream host integrators (including RizzDAW on `mojomast/rizzdaw#14`) are invited to flag any integration pain points before the §7 conformance fixtures and implementation freeze.
