# Safe Execution & Resource Limits Proposal (`#46`)

**Status:** Upstream architecture & budget measurement proof (Studio remains pinned to `cc42fb663`; Studio-wide default numbers are proposed starting ceilings subject to downstream owner approval before adoption).

## 1. Enforced Upstream Ceilings & Proposed Host Budget Matrix

| Dimension | Authoritative Upstream Enforcement | Hard / Default Limit | Failure Mode |
|---|---|---|---|
| **Graph & Signal** | `manifold-core::graph::compile` + `ResourceLedger` | `MAX_SAMPLE_RATE = 1_000_000 Hz`, `MAX_BLOCK_FRAMES = 1_048_576`, `MAX_FEEDBACK_DELAY_SAMPLES = 4096`, `MAX_SPLIT_MIDI_EVENTS = 1024`, `MAX_AUTOMATION_POINTS = 4096`; checked `graph_buffer_bytes`, `pdc_aligner_bytes`, `event_and_scratch_bytes` | Compile/prepare refusal or `ResourceBudgetError::{PerInstanceLimitExceeded, AggregateLimitExceeded}` before activation |
| **Voices** | Fixed voice-bank caps (`VoiceSynth` `MAX_VOICES = 16`, `MainVoiceAllocator` `MAIN_VOICE_COUNT = 8`, `SampleSlicer` `MAX_VOICES = 8`); **`VoiceAllocator` (`voice-allocator`) has NO built-in voice cap (`min: 1.0`, `max: None`)** and is bounded strictly by host-supplied `ResourceLimits::{max_voices, max_voice_state_bytes, max_graph_buffer_bytes}` | Per-instance voice + voice-state byte caps and Studio-wide aggregate voice cap (proposed starting host budget: `32` per instance / `128` aggregate) | Rejected before activation; active devices undisturbed |
| **Memory** | `ResourceLedger` (`checked_add` / `checked_total_bytes`) + `psychoscript` `MAX_HEAP_BYTES` | `64 MiB` reachable JS heap per controller VM; explicit host-supplied `max_total_bytes` per-instance & aggregate across all 7 byte categories | `ScriptError::MemoryLimit(_)` (poisons controller, zero RT impact) or `ResourceBudgetError::{PerInstanceLimitExceeded, AggregateLimitExceeded, ArithmeticOverflow}` |
| **CPU (Controller)** | `psychoscript` `Limits { timeout_ms: Some(2000), clock: Clock::ThreadCpu }` | `2000 ms` ThreadCpu per controller call (`load`, `set`, `beginCall`, `acknowledge`, `snapshot`). Measured in thread CPU time so host DAW load never causes spurious wall-clock timeouts. | `ScriptError::Timeout` + controller poisoned (`ScriptError::Poisoned` on subsequent calls); audio thread never runs JS and never stalls |
| **Assets (Embedded PCM / IR / Partials)** | `PreparedNativeProject::decoded_asset_bytes()` -> `ResourceCharge::decoded_resources_bytes` + `psychoscript` source/output caps | `max_decoded_resources_bytes` per-instance & aggregate; `max_source_bytes = 16 MiB`, `max_output_bytes = 32 MiB`, `max_result_bytes = 32 MiB`, `max_value_depth = 64` | Refused on parse/prepare or `ResourceLedger::admit` before publication |
| **Workers & Command Queues** | `psychoscript` `MAX_QUEUED_COMMANDS`, `COMPILE_CACHE_ENTRIES`, `ProjectScriptWorker`, `CommandScopeGuard` | `16` queued host commands per call, `256` continuations per call (`MAX_COMMAND_CONTINUATIONS_PER_CALL`), `8` cached compiled bundles per process, bounded delivery windows (`UP10`/`UP-E`), clean off-audio worker join | Typed `ScriptError` / `WorkerError` / `CommandScopeError`; zero audio-thread allocation or blocking |

## 2. Combined Old + New Graph Budgets During Live Replacement

Live graph replacement (`NativeScriptControl::begin_load_script` / `GraphHost` publication) temporarily keeps **both** the currently playing graph (`active`) and the newly prepared replacement (`candidate`) resident until the audio block swaps pointers and the control thread reclaims the retired generation off the audio thread.

`ResourceLedger` accounts for this peak explicitly across three phases so live replacement can never bypass host ceilings:

1. **Pre-Swap Staging (`ResourceLedger::stage_replacement(id, candidate)`):**
   - Refuses immediately with `ResourceBudgetError::RetirementBackpressure(id)` if a previous retired generation has not yet been reclaimed off the audio thread, or `ReplacementAlreadyStaged(id)` if another candidate is already in flight.
   - Reserves retirement capacity (`retained_generations = 1`, `retained_generations_bytes = active.checked_total_bytes()`) up front across all instances so two concurrent replacements on different tracks cannot race into overcommit when both commit.
   - Validates **both**:
     - **Pre-swap peak:** `active + candidate` (plus all other instances' live charges) against per-instance and aggregate ceilings; and
     - **Post-swap pre-reclaim peak:** `candidate + reserved_retirement(active)` (plus all other instances' active, existing retired, and reserved future retirements).
   - On refusal, active ledger state is unchanged and the running audio graph is never touched.
2. **Atomic Swap (`ResourceLedger::commit_swap(id)`):**
   - Promotes `candidate -> active` and moves the reservation into `retired_generation = Some(old_active)`.
   - `ResourceLedger::release(id)` and any further `stage_replacement(id, ...)` fail closed with `RetirementBackpressure(id)` until reclamation completes.
3. **Off-Audio Reclamation (`NativeScriptControl::poll()` + `ResourceLedger::reclaim_retired(id)`):**
   - Control thread drops the retired `PreparedNativeProject` off the audio thread, then clears `retired_generation` in the ledger, releasing the combined peak back down to `candidate` alone.

## 3. Executable Verification

```sh
cargo test -p manifold-project-js --test safe_execution_resource_limits -- --nocapture
```

Measures exact `ResourceCharge` across pilot and generated voice/graph/PDC/PCM fixtures, verifies pre-activation refusal on every resource category + arithmetic overflow, proves combined old+new replacement peak accounting and cross-instance retirement reservation + backpressure, and proves both load-time (`resource-limit-hung-on-load.manifold.json`) and runtime (`resource-limit-runaway-controller.manifold.json`) hung/OOM controllers are contained strictly off the audio thread while live audio keeps streaming uninterrupted.
