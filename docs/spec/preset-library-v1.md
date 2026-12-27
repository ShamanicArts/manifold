# RFC: Manifold Preset Library, Bank Archive & White-Labeling Contract (`preset-library-v1`)

> **Status:** Accepted — **Signed off by Lucas (2026-12-27).**  
> **Scope:** Layer 2 (Opt-In Curation, Preset Banks & Library Defaults). Built strictly **on top of** Layer 1 ([`device-and-state-v1.md`](device-and-state-v1.md)).  
> **Core Principle:** **Happy defaults that get out of your way.** Layer 0 (`manifold-core`) and Layer 1 (`DeviceContainer` / `StateSnapshot` / `MFR1`) have **zero dependency** on Layer 2. Commercial plug-in authors and DAWs can adopt Layer 2 out of the box, white-label every file extension and vendor namespace, or bypass Layer 2 completely and feed Manifold raw Layer 1 `StateSnapshot` bytes from their own database.

---

## 1. Layer Boundary & Audience Fit

| Audience | How they use Layer 2 |
|---|---|
| **Commercial plug-in developers** | Bake factory presets directly into `.mfdevice`, ship expansion `.mfbank` packs under their own white-labeled extensions (e.g. `.acme-bank`), expose CLAP `preset-discovery` automatically, and store user saves + favorites with zero custom boilerplate. |
| **DAW & host integrators** (e.g. RizzDAW) | Either adopt Manifold's `PresetLibrary` scanner with their own `FileBranding` / search roots, OR skip Layer 2 entirely and store Layer 1 `StateSnapshot`s in their own project/library database while still importing user-dropped `.mfbank` / `.mfstate` files. |
| **Web & creative coders** | Drop a single `.mfstate.json` or `.mfbank` onto a browser instrument; share single patches as plain diffable JSON or bundled ZIPs. |
| **AI agents** | Read `manifest.json` of any `.mfbank` in O(1) without parsing audio blobs; generate, tag, and validate presets against strict deterministic fixtures. |

### Package Surface Rule
Layer 2 helpers live strictly on an explicit opt-in subpath (e.g. `@shamanicarts/manifold/presets` and `manifold_native::preset_library` / optional feature) — never forced into the Layer 0 audio engine or required by Layer 1 `StateSnapshot` parsing.

---

## 2. White-Labeling & Content-Sniffed Readers (Mandatory)

Downstream plug-in vendors and DAWs MUST be able to ship Manifold-powered presets under their own product branding without forking Manifold or breaking cross-tool compatibility.

### 2.1 Readers Never Gate on File Extension
Every Layer 1 and Layer 2 reader (`DeviceContainer`, `StateSnapshot`, `PresetBank`) MUST identify container type strictly by **content sniffing**, never by filename suffix:
1. If bytes start with ZIP local file header magic `PK\x03\x04` (`50 4B 03 04`): validate canonical Store-only ZIP rules (Layer 1 §2), read `manifest.json`, and dispatch on `"format"`:
   - `"manifold.device"` → `DeviceContainer`
   - `"manifold.state"` → bundled `StateSnapshot`
   - `"manifold.bank"` → `PresetBank`
2. Otherwise, if bytes (ignoring optional leading UTF-8 whitespace) begin with `{`: parse JSON and dispatch on `"format"`:
   - `"manifold.state"` → loose JSON `StateSnapshot`
   - `"manifold.preset.annotations"` → `UserAnnotations`

A `.rizzpreset`, `.vortex`, `.m01bank`, `.mfstate`, or `.mfbank` file with valid canonical bytes MUST open identically in any Manifold host.

### 2.2 Configurable `FileBranding`
All writers, file pickers, directory scanners, and CLAP `preset-discovery` providers accept an optional `FileBranding` struct/object:

```json
{
  "deviceExt": ".mfdevice",
  "stateExt": ".mfstate",
  "stateJsonExt": ".mfstate.json",
  "bankExt": ".mfbank",
  "vendorNamespace": "arts.shamanic"
}
```

- **Default branding:** `.mfdevice`, `.mfstate`, `.mfstate.json`, `.mfbank`.
- **Custom branding:** A vendor shipping a DAW or plug-in configures e.g. `{ "stateExt": ".acme", "bankExt": ".acmebank", "vendorNamespace": "com.acme" }`.
- Scanners accept **both** the configured `FileBranding` extensions and (optionally, default `true`) canonical `.mf*` extensions, always verifying by content sniffing.

---

## 3. Storage Formats — Loose Presets & `.mfbank` Packs

Layer 2 supports **both** single-patch files and multi-preset bank archives so single-patch workflows stay lightweight while large factory/expansion collections stay fast and deduplicated.

### 3.1 Loose Single Presets (`.mfstate.json` / `.mfstate`)
- **`.mfstate.json`:** Plain Layer 1 `StateSnapshot` JSON (with optional inline `mfr1-base64` asset pool for tiny wavetables/tables). Ideal for user saves, Git diffs, and pasting patches.
- **`.mfstate`:** Store-only Canonical ZIP (`method 0`) bundling `state.json` + local `assets/sha256-<hex>.mfr1`. Ideal for sharing a single self-contained user patch with recorded PCM samples.
- Layer 2 metadata lives inside Layer 1's `StateSnapshot.extensions["manifold.preset"]` (§4), so every loose preset is 100% valid Layer 1 with zero schema fork.

### 3.2 Preset Bank Archive (`.mfbank`)
A `.mfbank` is a **Store-only Canonical ZIP (`method 0`)** reusing the exact security, sorting, and non-overlapping layout rules of Layer 1 §2 (zero compression deps, zero zip-bomb surface, direct byte-offset reads):

```text
analog-factory-vol1.mfbank (Store-only ZIP, method 0)
├── manifest.json                 # Required: bank identity, target deviceIds, O(1) preset metadata index
├── presets/                      # Required: one Layer 1 StateSnapshot JSON per preset
│   ├── 001-warm-brass.mfstate.json
│   └── 002-sub-bass.mfstate.json
└── assets/                       # Optional: bank-wide SHA-256 deduplicated MFR1 assets
    └── sha256-<hex>.mfr1
```

#### Bank `manifest.json` Schema (`schemaVersion: 1`)
```json
{
  "format": "manifold.bank",
  "schemaVersion": 1,
  "bankId": "arts.shamanic.example.factory-vol1",
  "bankVersion": "1.0.0",
  "name": "Factory Vol. 1",
  "vendor": "Shamanic Arts",
  "description": "Core analog and hybrid factory patches.",
  "targetDeviceIds": ["arts.shamanic.example.polysynth"],
  "origin": "factory",
  "presets": [
    {
      "presetId": "arts.shamanic.example.factory-vol1/warm-brass",
      "path": "presets/001-warm-brass.mfstate.json",
      "deviceId": "arts.shamanic.example.polysynth",
      "meta": {
        "name": "Warm Brass Lead",
        "creators": ["Lucas Shamanic"],
        "description": "Detuned dual-saw brass with velocity filter bite.",
        "category": "Brass",
        "subCategory": "Lead",
        "tags": ["analog", "warm", "expressive"],
        "flags": ["factory"],
        "createdAt": "2026-12-27T00:00:00Z",
        "modifiedAt": "2026-12-27T00:00:00Z"
      }
    }
  ],
  "extensions": {}
}
```

#### Key Bank Rules
1. **O(1) library indexing:** Preset browsers and CLAP `preset-discovery` providers read **only `manifest.json`** to populate the full browser tree — zero parsing of individual `presets/*.mfstate.json` or `assets/*.mfr1` until a preset is actually loaded.
2. **Bank-wide asset deduplication:** All presets inside a `.mfbank` reference shared `MFR1` assets by `sha256` digest. When loading a preset from a `.mfbank`, the bank's `assets/` directory is automatically mounted at **Tier 2** of the Layer 1 `AssetResolver` alongside the target `.mfdevice`'s `assets/`.
3. **Strict integrity:** Every `presets[].path` MUST exist in the ZIP under `presets/`, every `presetId` MUST be unique within the bank, and every `AssetRef` referenced by any preset in a self-contained bank MUST resolve (either inside the bank's `assets/`, the target `.mfdevice`'s `assets/`, or an explicit Tier 3 library under `OpenPolicy::Recoverable`).

---

## 4. Metadata Schema — 1:1 CLAP `preset-discovery` Alignment

Preset metadata lives inside `StateSnapshot.extensions["manifold.preset"]` (and is indexed identically in `.mfbank` `manifest.json` `presets[].meta` and `.mfdevice` `presets/index.json`):

```json
{
  "presetId": "arts.shamanic.example.factory-vol1/warm-brass",
  "name": "Warm Brass Lead",
  "creators": ["Lucas Shamanic"],
  "description": "Detuned dual-saw brass with velocity filter bite.",
  "category": "Brass",
  "subCategory": "Lead",
  "tags": ["analog", "warm", "expressive"],
  "soundpackId": "arts.shamanic.example.factory-vol1",
  "origin": "factory",
  "flags": ["factory"],
  "createdAt": "2026-12-27T00:00:00Z",
  "modifiedAt": "2026-12-27T00:00:00Z",
  "derivedFrom": null,
  "extensions": {}
}
```

### 4.1 Direct CLAP `preset-discovery` Mapping
Every field maps 1:1 to `clap_preset_discovery_metadata_receiver_t` with zero lossy translation:

| Manifold Field | CLAP `preset-discovery` Receiver Call |
|---|---|
| `deviceId` (from `StateSnapshot` / bank entry) | `add_plugin_id(abi = "clap", id = deviceId)` |
| `soundpackId` (or `bankId`) | `set_soundpack_id(...)` |
| `flags` (`"factory"`, `"user"`, `"demo"`, `"favorite"`) | `set_flags(CLAP_PRESET_DISCOVERY_IS_FACTORY_CONTENT \| ...)` |
| `creators[]` | `add_creator(...)` (one call per creator) |
| `description` | `set_description(...)` |
| `createdAt`, `modifiedAt` (ISO-8601 UTC → Unix seconds) | `set_timestamps(creation_time, modification_time)` |
| `category`, `subCategory`, `tags[]` | `add_feature(...)` |
| `extensions` (stringifiable vendor entries) | `add_extra_info(key, value)` |

### 4.2 Recommended (Non-Locking) Vocabulary
Manifold publishes a standard recommended vocabulary so browsers and cross-plugin search work cleanly out of the box, while **never rejecting custom vendor categories or tags**:

- **Instrument categories:** `Bass`, `Lead`, `Pad`, `Pluck`, `Keys`, `Brass`, `Strings`, `Woodwind`, `Organ`, `Bell / Mallet`, `Percussion`, `Drums`, `Seq / Arp`, `Vocal / Choir`, `Atmosphere`, `SFX`, `Init`
- **Effect categories:** `Reverb`, `Delay`, `Modulation`, `Filter`, `EQ`, `Dynamics`, `Distortion`, `Spectral`, `Pitch / Time`, `Spatial`, `Looper`, `Utility`, `Init`
- **Character tags (examples):** `analog`, `digital`, `warm`, `bright`, `dark`, `aggressive`, `soft`, `evolving`, `percussive`, `wide`, `mono`, `tempo-sync`, `mpe`, `poly`, `legato`

---

## 5. Factory vs. User Lifecycle (Read-Only Factory, Fork on Edit, Separate Annotations)

1. **Factory & Expansion presets are strictly read-only:**
   - Presets coming from Tier 1 (embedded `.mfdevice`) or Tier 2 (`.mfbank` packs) MUST NEVER be modified in place.
   - Manifold does **not** use "override-by-ID" shadowing: a user saving a tweaked factory patch never silently hides or replaces the factory patch under the same `presetId`.
2. **Fork / Save-As to User on edit:**
   - Editing a factory or expansion preset marks the live instance dirty (`modified = true`).
   - Saving creates a new loose preset file in Tier 3 (writable User directory) with a fresh `presetId`, `origin: "user"`, `flags: ["user"]`, and optional provenance:
     ```json
     "derivedFrom": {
       "presetId": "arts.shamanic.example.factory-vol1/warm-brass",
       "bankId": "arts.shamanic.example.factory-vol1"
     }
     ```
   - Users can always revert to or compare against the untouched original factory patch.
3. **Separate User Annotations Overlay (`annotations.json`):**
   - Personal user curation — `★ favorite`, personal `userTags[]`, `color`, `rating` (`0..=5`), and `lastUsedAt` — is stored in a small writable sidecar (`annotations.json`) outside read-only archives:
     ```json
     {
       "format": "manifold.preset.annotations",
       "schemaVersion": 1,
       "entries": {
         "arts.shamanic.example.polysynth::arts.shamanic.example.factory-vol1/warm-brass": {
           "favorite": true,
           "userTags": ["live-set", "opener"],
           "rating": 5,
           "lastUsedAt": "2026-12-27T23:00:00Z"
         }
       },
       "extensions": {}
     }
     ```
   - Lookup key is `<deviceId>::<presetId>` (or `<deviceId>::sha256:<canonical-state-sha256>` fallback for loose files that omit `presetId`).
   - Annotations merge non-destructively onto all three tiers at query time.

---

## 6. Three-Tier Preset Discovery & Resolution (Option C — Signed Off)

Hosts adopting Manifold's `PresetLibrary` resolve presets by merging three ordered tiers (every tier is independently optional):

| Tier | Source | Mutability | Purpose |
|---|---|---|---|
| **Tier 1 — Embedded Factory** | Optional `presets/` inside `.mfdevice` (`presets/index.json` + `presets/*.mfstate.json`) | Read-only | Single-file portability: a standalone `.mfdevice` ships working factory presets with zero companion files, deduplicating assets against the `.mfdevice`'s own `assets/` pool. |
| **Tier 2 — External Expansion Packs** | Installed `.mfbank` archives (or white-labeled `FileBranding.bankExt`) in host search paths or mounted explicitly | Read-only | Modular soundpacks, third-party artist banks, and factory bank updates without touching or replacing the `.mfdevice`. |
| **Tier 3 — User Library & Annotations** | Writable user directory of loose `.mfstate` / `.mfstate.json` files (or white-labeled extensions) + `annotations.json` | Read-write | User saves, forked factory tweaks, single-patch sharing, and personal favorites/tags overlaid across Tiers 1–3. |

### Conflict & Opt-Out Rules
- **Deterministic tie-breaking:** Entries are keyed by `(tier, bankId_or_path, presetId)`. Duplicate `presetId` across tiers NEVER deletes or overwrites an earlier tier's entry — both remain inspectable with explicit `origin` (`"factory"` / `"expansion"` / `"user"`), and duplicate `presetId` *within* the same `.mfbank` or `presets/index.json` is refused at validation time (`DUPLICATE_PRESET_ID`).
- **Complete opt-out:** A DAW or custom plug-in that wants zero filesystem scanning can instantiate `PresetLibrary` with only in-memory `PresetSource`s, or bypass `PresetLibrary` entirely and call Layer 1 `DeviceContainer` / `StateSnapshot` APIs directly.

---

## 7. Cross-Runtime Conformance & Adoption Criteria

Before `preset-library-v1` graduates to a stable `v0.2.x` release, both Rust (`manifold-native`) and JS (`@shamanicarts/manifold/presets`) MUST pass shared fixtures under `tests/fixtures/preset-library-v1/`:

### Mandatory Positive Fixtures
1. `embedded-factory.mfdevice` — `.mfdevice` with Tier 1 `presets/index.json` + shared `assets/sha256-*.mfr1` loads presets with zero external files.
2. `expansion-vol1.mfbank` — `.mfbank` with 3 presets sharing 1 deduplicated `MFR1` wavetable; O(1) manifest indexing matches full preset parse in JS and Rust.
3. `white-labeled.acme-bank` & `white-labeled.acme-patch` — Identical canonical bytes under custom non-`.mf*` extensions open cleanly via content sniffing in both runtimes.
4. `annotations-overlay.json` — Stars/user tags attach cleanly to read-only Tier 1/Tier 2 presets and survive round-trip.
5. `factory-fork-save.mfstate.json` — Forking a factory preset writes a valid Tier 3 user preset with `derivedFrom` while leaving the factory bank untouched.

### Mandatory Refusal Fixtures
1. `bad-bank-duplicate-preset-id.mfbank` — Duplicate `presetId` inside one bank (`DUPLICATE_PRESET_ID`).
2. `bad-bank-missing-entry.mfbank` — `manifest.json` points to a non-existent `presets/*.mfstate.json` (`MISSING_PRESET_ENTRY`).
3. `bad-bank-deflate.mfbank` — Compressed ZIP entry (`UNSUPPORTED_COMPRESSION`, inherited from Layer 1 §2).
4. `bad-bank-traversal.mfbank` — Path traversal in `presets[].path` (`INVALID_ENTRY_PATH`).
5. `bad-bank-device-mismatch.mfbank` — Preset `deviceId` not listed in `targetDeviceIds` (`DEVICE_ID_MISMATCH`).

### Graduation Gate (Alongside Layer 1 §7)
1. **Lucas sign-off** on this RFC (`Status: Accepted`, 2026-12-27).
2. **100% pass rate** of all Layer 1 and Layer 2 positive & refusal fixtures in Rust + JS CI.
3. **Layer 1 live-host alloc-counting proof** green (zero audio-thread allocations/locks across `.mfdevice` load, `.mfstate` apply, Tier 2/3 relink, and retirement).
4. **Zero core coupling verified:** `cargo check -p manifold-core --no-default-features` remains untouched with zero Layer 2 dependency.

---

## 8. Sign-Off Decisions (Approved by Lucas, 2026-12-27)

1. **White-labeling:** **Approved** — content-sniffed readers (never reject by extension) + configurable `FileBranding` (`deviceExt`, `stateExt`, `stateJsonExt`, `bankExt`, `vendorNamespace`) defaulting to `.mf*`.
2. **Storage formats:** **Approved** — support **both** loose `.mfstate` / `.mfstate.json` (user saves, single-patch sharing) and `.mfbank` Store-only Canonical ZIP packs (deduplicated factory/expansion collections with O(1) manifest index).
3. **Metadata standard:** **Approved** — 1:1 CLAP `preset-discovery` alignment inside `StateSnapshot.extensions["manifold.preset"]`, with a standard recommended-not-locked vocabulary and open `extensions` escape hatch.
4. **Factory vs. User lifecycle:** **Approved** — read-only Factory/Expansion, Fork/Save-As to User on edit (no override-by-ID shadowing), separate `annotations.json` overlay for favorites/user tags.
5. **Discovery & bundling (Option C):** **Approved** — 3-tier merge: optional embedded `presets/` inside `.mfdevice` → external `.mfbank` expansion packs → writable user preset dir (+ annotations), with full host opt-out.
