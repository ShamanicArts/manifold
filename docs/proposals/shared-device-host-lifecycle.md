# Shared Programmable Device Host Lifecycle & Pin Capability Map (`#45`)

**Status:** Upstream architecture review & executable proof (Studio remains pinned to `cc42fb663`; no Studio dependency change or shared-contract adoption implied).

## 1. Existing Upstream Lifecycle Mapping

Both pilot devices — **Koto Harp** (`arts.shamanic.manifold.koto-harp`, 0-in / 2-out MIDI instrument) and **Velvet Chamber** (`arts.shamanic.manifold.velvet-chamber`, 2-in / 2-out oversampled stereo insert) — map directly onto Manifold's existing off-audio control + lock-free audio handoff interfaces without introducing a second host container:

| Lifecycle Phase | Thread | Authoritative Upstream API | Real-Time / Safety Guarantee |
|---|---|---|---|
| **1. Parse & Trust Check** | Control (off-audio) | `ProjectPackage::parse_with_registry(bytes, &registry)` (`manifold-project-js`) | Enforces exact `manifold.package` v1 keys, verifies controller bundle SHA-256 before VM compilation, validates `state` graph against explicit `NodeRegistry`. **Zero JS execution on parse.** |
| **2. Preparation** | Control (off-audio) | `ProjectPackage::prepare_native(sample_rate, max_frames)` -> `(NativeScriptControl, NativeScriptAudio)` (or `prepare_native_script_with_registry`) | Compiles controller in confined pure-Rust `psychoscript` VM (`CompiledBundle` cache, zero C deps, zero ambient I/O, `64 MiB` reachable heap cap, `2000 ms` `Clock::ThreadCpu` budget), compiles `ExecutionPlan`, allocates all DSP/PDC/scratch buffers off-audio. |
| **3. Resource Admission** | Control (off-audio) | `ResourceLedger::admit(instance_id, audio.resource_charge(voices, voice_bytes, script_heap))` (`manifold-native`) | Checked arithmetic across per-instance and aggregate ceilings (`decoded_resources_bytes`, `voices`, `voice_state_bytes`, `graph_buffer_bytes`, `pdc_aligner_bytes`, `event_and_scratch_bytes`, `script_heap_bytes`, `retained_generations`). Rejects before activation without mutating ledger or sibling instances. |
| **4. Activation & Processing** | Audio (RT) | `NativeScriptAudio::{io_layout, host_parameters, latency_samples, tail_samples, process_io_planar, process_io, process, reset_processing}` | Zero locks, zero heap allocations, zero JS on audio thread. Each instance owns an isolated `Arc<Handoff>` SPSC pointer slot and `PublishedParameters` seqlock readback. |
| **5. Live Control & Replacement** | Control -> Audio -> Control | `NativeScriptControl::{begin_set_path, begin_call, begin_load_script, begin_load_runtime, poll}` + `ResourceLedger::{stage_replacement, commit_swap, reclaim_retired, abort_replacement}` | Invalid controls, bus-layout mismatches (`0-in` vs `2-in`), corrupt graphs, and over-budget candidates fail closed on control before touching the audio handoff. Valid replacements swap atomically at block start; `poll()` drops the retired `PreparedNativeProject` off the audio thread. |
| **6. Stop & Snapshot** | Control (stream stopped) | `NativeScriptAudio::stop_and_snapshot()` -> `ProjectPackage::save_with_state(&state)` | Cancels capture staging, applies final accepted non-event edits, publishes coherent parameters, and emits portable v1 state without executing JS. |
| **7. Removal & Independent Retirement** | Control (off-audio) | `drop(audio)`, `drop(control)`, `ResourceLedger::release(instance_id)` | Dropping an instance reclaims only its own `PreparedNativeProject`, `ProjectJsRuntime`, and `Handoff`. If `NativeScriptAudio` drops while a command is in flight, `Drop` marks `Pending.accepted = false` and returns it to `completed` so `control.poll()` resolves immediately with `Err(NativeHostError::Rejected)` instead of hanging or leaking. |

## 2. Toolchain & Trust Boundary Review

- **Controller VM:** Pure-Rust `psychoscript` (`crates/manifold-project-js/src/psychoscript_adapter.rs`), zero C/C++ dependencies, zero filesystem/network/clock ambient I/O. Only two host bindings exist: `__nativeEnqueue` (capped at `16` queued commands per call) and `__nativeEncodePcm` (finite-checked `Float32Array` -> base64).
- **Resource & CPU Confinement:** Hard `MAX_HEAP_BYTES = 64 MiB` reachable heap ceiling, `CALL_BUDGET_MS = 2000 ms` measured against `Clock::ThreadCpu`, `max_source_bytes = 16 MiB`, `max_value_depth = 64`, plus `CompiledBundle` process compile cache (`8` entries).
- **Session Identity Binding:** `session_build_fingerprint()` hashes crate version, `rustc` version, target, profile, sorted feature CSV, and crate source SHA-256; external hosts can bind their own `Cargo.lock` + app label via `host_build_identity_from_cargo_lock` + `session_build_fingerprint_with_host_identity`.
- **Execution Isolation:** Multiple instances never share mutable `ProjectJsRuntime`, `Handoff`, `PublishedParameters`, or `PreparedNativeProject` state; `NodeRegistry` is immutable `Arc<NodeRegistry>`.

## 3. Capability Delta: Studio Pin (`cc42fb663`) vs Current Upstream (`v0.2.46` + PRs `#8`–`#13`)

| Capability | Studio Pin (`cc42fb663`, `v0.2.38`) | Current Upstream (`v0.2.46` + PRs `#8`–`#13`) | Notes / Required Upstream Commits |
|---|---|---|---|
| Rust MSRV / Edition | `1.88` / `2024` | `1.99.1` / `2024` | Toolchain bump required before adopting `v0.2.46+`. |
| `ProjectPackage` v1 strict parse + SHA-256 + `prepare_native` | Present | Present (v1 reader unchanged) | Identical strict v1 envelope contract. |
| `NativeScriptControl` / `NativeScriptAudio` SPSC handoff, `begin_load_script`, `stop_and_snapshot`, `Drop` cancellation | Present | Present + `resource_charge`, `latency_samples`, `tail_samples`, `host_parameters`, `reset_processing` | Core lifecycle surface already exists on pin; helper accessors & `reset_processing` added post-pin (PR `#8` `3fc31a84`). |
| `ResourceLedger` checked per-instance & aggregate admission + retirement backpressure | Present | Present | `crates/manifold-native/src/resource_budget.rs` available on pin. |
| Wait-free reverse-SPSC retirement ring (`WaitFreeRetirementRing`) in `ParameterMailbox` / `GraphHost` | Absent (`ArrayQueue`) | Present | Requires `93d1b4e9` (`v0.2.44`). |
| Double-buffered wait-free latency seqlock (`MetaSlot::lat_banks`) | Absent | Present | Requires `45355658`, `c461a24a`, `dcdfcde9` (`v0.2.42`). |
| External consumer `host_build_identity_from_cargo_lock` (`UP08`) | Absent | Present | Requires `435fe31b` (`v0.2.42`). |
| Bounded delivery-window `CommandScopeGuard` (`UP10` / `UP-E`) | Basic scope | Bounded windows + reclaim + telemetry | Requires `d1f62dc8`, `05235a42`, `b90afc10` (`v0.2.42`). |
| Signed-occurrence & `Panic` route capability propagation (`UP06`/`UP09`/`UP11`) | Absent | Present | Requires `51dc35a9`, `7363dc82`, `be3b221f` (`v0.2.42`). |
| `VoiceAllocator` CC 64 sustain, CC 120/123, MPE Master Channel + `ExecutionPlan::reset_processing()` partial/base reset | Absent | Present | Requires PR `#8` (`3fc31a84`). |
| Deterministic `fdn-tank` / `diffuser` seek/reset (`Wander::reset`, `BlockAllpass::clear`, `Clock::clear`) | Absent | Present | Requires PR `#9` (`3788fea7`). |
| Automated DSP validation (`#69`), round-trip harness (`#51`), companion pack-manifest (`#52`) & preset-bank (`#53`) proposals | Absent | Present (PRs `#10`–`#13`) | Proposals remain flagged for downstream review before Studio adoption. |

## 4. Executable Verification

```sh
cargo test -p manifold-project-js --test shared_device_host_lifecycle -- --nocapture
```

Verifies:
1. Simultaneous independent preparation, `ResourceLedger` admission, interleaved activation/processing, four mid-stream refusals (versioned missing-node fixture, cross-device bus-layout mismatch, invalid/NaN control write, over-budget aggregate replacement) without disturbing either active instance (bit-exact PCM SHA-256 parity vs solo baselines), independent stop/snapshot/reopen/retirement of Koto Harp while Velvet Chamber continues bit-exact processing, live replacement + off-audio retirement on Velvet Chamber, and final retirement to an exact-zero ledger.
2. Abrupt `NativeScriptAudio` drop while a control edit is in flight cleanly returns `Err(NativeHostError::Rejected)` on `control.poll()` without disturbing the sibling device.
3. Two real concurrent OS audio threads driving Koto Harp and Velvet Chamber simultaneously with mid-stream edits, refused replacement, staggered shutdown, and clean thread retirement.
