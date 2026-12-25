# Stable Automation Identities & Revision Reconciliation Proposal (`#47`)

**Status:** Companion shared-contract proposal (flagged for downstream review alongside `#52` and `#53`; strict `manifold.package` v1 readers stay untouched and Studio remains pinned to `cc42fb663`).

## 1. Existing Upstream Host-Slot Contract

Manifold's existing Device lowering pipeline (`createDevicePackage(device, { previous })` -> `lowerDevice(device, { previous })`) and `manifold-native::parameters::{host_slots, host_parameter_displays}` already preserve numeric host slots across device revisions:

- **Control reordering & display-label renames:** `hostAssignments` pins each semantic `path` (e.g. `"/cutoffHz"`, `"/wetMix"`, `"/outputLevel"`) to its original numeric `slot` regardless of UI/declaration order or display-label edits.
- **Deletion & new control addition:** Removing a control drops it from `hostBindings` while keeping `{ slot, path }` reserved in `hostAssignments`. Newly added controls skip all previously assigned/reserved slots so a new parameter never silently hijacks an orphan automation lane's slot.
- **Re-addition by path:** Re-introducing a removed `path` reclaims its reserved slot from `hostAssignments` — which is safe **only** when the control's semantic unit and continuous/discrete domain still match and the ID was not tombstoned.

## 2. Companion Semantic Reconciliation Layer (`automation_identity`)

`crates/manifold-project-js/src/automation_identity.rs` adds the semantic-ID, migration, tombstone, and incompatible-reuse checks needed above raw host slots:

| Revision Transition | Upstream `lowerDevice(..., { previous })` Behavior | Companion `reconcile_automation_lanes` Outcome |
|---|---|---|
| **Reorder controls / rename display labels** (`Cutoff` -> `Filter Frequency`) | Identical numeric `slot` and `graph_parameter` | `LaneResolution::Bound` — saved `TimedAutomation` replays bit-for-bit identically on DSP |
| **Semantic rename with explicit migration** (`/decaySec` -> `/reverbDecaySec`, same unit `s` & continuous) | Old slot stays reserved in `hostAssignments`; new path gets fresh slot `6` | `LaneResolution::Migrated` — lane migrates cleanly to slot `6` and plays bit-for-bit identical audio |
| **Control deleted** (`/resonance`) + **new control added** (`/driveDb`) | Slot `3` stays reserved unbound; `/driveDb` gets fresh slot `5` | `LaneResolution::Orphaned(SlotReservedUnbound)` — lane points preserved losslessly, never silently bound to `/driveDb` |
| **Re-added with incompatible domain** (`/resonance` re-added on slot `3` as discrete `mode`) | `lowerDevice` reclaims slot `3` by path string alone | `LaneResolution::RejectedIncompatibleReuse(DiscretenessChanged)` — lane quarantined with points intact, zero corrupted writes |
| **Unit changed on existing ID** (`/cutoffHz` `Hz` -> `semitones`) | `lowerDevice` retains slot `0` by path string alone | `LaneResolution::RejectedIncompatibleReuse(UnitChanged)` — lane quarantined with points intact |
| **Tombstoned ID re-added or unmigrated slot hijack** | Not checked by v1 schema | `RevisionConflict::{TombstonedIdPresentInRevision, SlotHijacked}` + `LaneResolution::RejectedIncompatibleReuse` |

## 3. Versioned Fixtures & Replay

Generated directly from Manifold's real `createDevicePackage(device, { previous })` in `examples/native-devices/automation-revisions.mjs`:
- `crates/manifold-project-js/tests/fixtures/automation-identity-v1.manifold.json` (`1.0.0`)
- `crates/manifold-project-js/tests/fixtures/automation-identity-v2.manifold.json` (`1.1.0`, reordered + label-renamed + semantic rename + deleted `/resonance` + added `/driveDb`)
- `crates/manifold-project-js/tests/fixtures/automation-identity-v3-incompatible.manifold.json` (`2.0.0`, discrete `/resonance` reuse + `/cutoffHz` unit change)

```sh
cargo test -p manifold-project-js --test automation_identities -- --nocapture
```
