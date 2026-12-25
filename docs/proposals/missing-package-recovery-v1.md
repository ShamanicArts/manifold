# Missing-Package Recovery Proposal (`#56`)

**Status:** Companion shared-contract proposal (built on `#52` `manifold.pack-requirements` v1 and `#47` `AutomationLane`; strict `manifold.package` v1 readers remain untouched and Studio remains pinned downstream).

## 1. Preserving Unavailable Device Slots Losslessly

When a saved project opens on a host where a referenced `manifold.package` is missing or unavailable, the host stores a `manifold.missing-package-record` v1 sidecar (`crates/manifold-project-js/src/missing_package.rs`) containing:

- **Slot & package identity:** `slotId`, `packageId`, `packageVersion`, `packageSha256`, and expected `busLayout` (`inputChannels`, `outputChannels`).
- **Pack requirements (`#52`):** embedded `manifold.pack-requirements` v1 manifest verified via `PackRequirementsManifest::verify_for_package` on relink.
- **Opaque device state:** verbatim `opaqueStateJson` plus cryptographic `opaqueStateSha256`, preserved untouched across save/reopen cycles while unavailable.
- **Routing & automation (`#47`):** exact `routing` edges (`source`, `destination`, `gainDb`) and `automationLanes` (`laneId`, `savedSlot`, `savedPath`, `savedUnit`, `savedDiscrete`, exact `(frame, value)` points).
- **Bounded parse ceiling:** `MAX_MISSING_RECORD_BYTES` (`16 MiB`) enforced prior to JSON decoding or hashing via `parse_with_max_bytes`.

## 2. Zero-Mutation Relink Guard

`MissingPackageSlot::relink` validates candidate identity, bus layout, `#52` pack/node/engine compatibility, opaque state restore (`save_with_state` + `ProjectPackage::parse_with_registry`), and `#47` automation-lane compatibility **before** transitioning out of `Unavailable`. Any mismatch (`PackageIdMismatch`, `BusLayoutMismatch`, `PackIncompatible`, `StateRestoreFailed`, `AutomationIncompatible`, `CandidatePackageInvalid`) leaves opaque state, routing, and automation lanes bit-for-bit untouched.

## 3. Versioned Fixtures & Replay

- `crates/manifold-project-js/tests/fixtures/velvet-chamber.missing-package.json`
- `crates/manifold-project-js/tests/fixtures/velvet-chamber-corrupt-state.missing-package.json`

```sh
cargo test -p manifold-project-js --test missing_package_recovery -- --nocapture
```
