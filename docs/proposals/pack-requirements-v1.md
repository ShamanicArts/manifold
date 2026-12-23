# Proposal: Required Pack & Node Version Manifest (`manifold.pack-requirements` v1)

**Status:** Proposed companion manifest (strict `manifold.package` v1 readers unchanged)  
**Downstream reference:** `mojomast/rizzdaw#52`

## Problem
`manifold.package` v1 enforces exact top-level keys (`format`, `schemaVersion`, `packageId`, `packageVersion`, `control`, `state`, optional `presentation`). Hosts need to know which DSP packs and custom node versions a device requires — and diagnose missing, conflicting, or unsupported pack/node versions — **before** instantiating the graph, without breaking strict v1 readers.

## Proposed Companion Format (`manifold.pack-requirements` v1)
Ship a sidecar JSON document alongside `*.manifold.json` bound to the package via `packageId`, `packageVersion`, and `packageSha256`:

```json
{
  "format": "manifold.pack-requirements",
  "schemaVersion": 1,
  "packageId": "arts.shamanic.manifold.koto-harp",
  "packageVersion": "1.0.0",
  "packageSha256": "<64-hex sha256 of canonical v1 package>",
  "engineRange": "^0.2.46",
  "packs": [
    {
      "packId": "manifold-synth",
      "versionRange": "^0.2.46",
      "nodes": [
        { "typeId": "manifold/plucked-string", "versionRange": "^0.1.0" }
      ]
    },
    {
      "packId": "manifold-fx",
      "versionRange": "^0.2.46",
      "nodes": [
        { "typeId": "manifold/modal-bank", "versionRange": "^0.1.0" }
      ]
    }
  ]
}
```

## Version Range Semantics
Comma-separated conjunctions of semver comparators:
- Exact: `=X.Y.Z` (or bare `X.Y.Z`)
- Compatible (caret): `^X.Y.Z` (`0.Y.Z` allows patch updates in `0.Y.*`; `X.Y.Z` with `X > 0` allows minor/patch in `X.*`)
- Patch-compatible (tilde): `~X.Y.Z`
- Bounded ranges: `>=X.Y.Z, <A.B.C` (also `>`, `<=`)

## Structured Diagnostics
`PackRequirementsManifest::verify_against` resolves offline against the host's installed pack map, `NodeRegistry`, and engine version, returning structured diagnostics without side effects:
- `incompatible_engine`
- `conflicting_pack_constraints`
- `missing_pack`
- `incompatible_pack_version`
- `missing_node`
- `incompatible_node_version`

Unsupported `schemaVersion != 1` is rejected explicitly at parse time (`UnsupportedSchemaVersion`).

## Compatibility & Migration
- Strict `manifold.package` v1 readers (Rust `ProjectPackage::parse_with_registry` and JS `readProjectPackage`) remain **100% unchanged**.
- Any future `manifold.package` v2 envelope can embed this structure directly under a reviewed shared contract change; until then, sidecar verification keeps v1 interchange lossless.
