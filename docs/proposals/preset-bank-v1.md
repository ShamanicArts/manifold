# Proposal: Portable Preset Bank Schema (`manifold.preset-bank` v1)

**Status:** Proposed companion bank exchange schema (strict `manifold.package` v1 readers unchanged; aligns with `#47` semantic control identities and `#51` interchange)  
**Downstream reference:** `mojomast/rizzdaw#53`

## Problem
Inline `state.presets` inside `manifold.package` v1 stores bare `{ name, values }` maps tied to one document snapshot. Moving named variations across sessions and device revisions requires:
1. Explicit semantic control identities (`/decay`, `/wetMix`, …), units (`Hz`, `s`, `dB`, `null`), bounds (`min`, `max`), and discreteness.
2. Explicit schema migration rules (`rename` and `tombstone`) aligned with `#47` so renamed controls resolve cleanly and removed controls are never silently misrouted or dropped.
3. Per-entry fault isolation so one bad or duplicate preset in a bank never blocks valid presets from loading.

## Proposed Companion Format (`manifold.preset-bank` v1)
```json
{
  "format": "manifold.preset-bank",
  "schemaVersion": 1,
  "bankId": "arts.shamanic.manifold.koto-harp.factory",
  "bankVersion": "1.0.0",
  "deviceId": "arts.shamanic.manifold.koto-harp",
  "deviceVersionRange": "^1.0.0",
  "controls": [
    { "id": "/decay", "min": 0.05, "max": 20.0, "unit": "s", "discrete": false }
  ],
  "migrations": [
    { "kind": "rename", "from": "/stringDecay", "to": "/decay" },
    { "kind": "tombstone", "id": "/legacyWarmth" }
  ],
  "presets": [
    {
      "id": "silk-koto",
      "name": "Silk Koto",
      "values": {
        "/decay": { "value": 1.6, "unit": "s" }
      }
    }
  ]
}
```

## Fault Isolation & Validation Diagnostics
`PresetBank::validate_against_package` checks each preset independently against the target `manifold.package` v1's live `endpoints`, admitting valid entries (with applied rename migrations recorded) and isolating bad entries with structured diagnostics:
- `duplicate_preset_id` / `duplicate_preset_name`
- `unknown_endpoint`
- `tombstoned_control`
- `non_finite_value`
- `out_of_range`
- `unit_mismatch`

Unsupported `schemaVersion != 1` is rejected explicitly at parse time without mutating original bytes.

## Compatibility & Review Note
- Strict `manifold.package` v1 readers remain **100% unchanged**.
- Final adoption into Studio requires `#47` semantic-ID / tombstone sign-off and downstream review.
