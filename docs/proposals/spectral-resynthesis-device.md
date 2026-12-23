# Spectral Resynthesis Device Pilot: Spectral Chime Resynth (`#64`)

**Package ID:** `arts.shamanic.manifold.spectral-resynth` (`1.0.0`)  
**Authoring Source:** `examples/native-devices/spectral-resynth.mjs`  
**Canonical Fixture:** `crates/manifold-project-js/tests/fixtures/spectral-resynth.manifold.json`  
**Failure Fixture:** `crates/manifold-project-js/tests/fixtures/spectral-resynth-missing-source-refusal.manifold.json` (`temporal` analysis entry with missing source asset — refused before activation)

## 1. Off-Audio Spectral Analysis & Preparation Progress Contract

All spectral extraction happens strictly **off the audio thread** before activation; the real-time audio callback performs zero FFTs and zero heap allocations:

| Stage | Label | Thread | Accounting / Failure Mode |
|---|---|---|---|
| 1 | `ParseAndVerifyEnvelope` | Control (off-audio) | `ProjectPackage::parse_with_registry` checks exact v1 schema, controller SHA-256, and decodes/validates embedded PCM finite bounds (`16,384` stereo frames = `131,072 B` at `48 kHz`). Zero JS execution. |
| 2 | `AnalyzeTemporalPartials` | Control (off-audio) | `NativeProject::prepare_patchable_with_state` runs `analyze_temporal_stereo(&source.stereo, source.rate, 0..source_frames, 128)` off-audio, extracting 128 validated `TemporalFrame` partial tables and packaging `MainTemporalRecipe` across the generic `manifold-node-v1` resource port. |
| 3 | `CompileResynthGraph` | Control (off-audio) | Compiles `midi-input -> main-voice-bank (blendMode = 4 Additive Self-Resynthesis) -> svf -> gain -> output` with zero hidden STFT overlap latency (`latency_samples() == 0`). |
| 4 | `AdmitResourceBudget` | Control (off-audio) | Accounts exact `decoded_resources_bytes` (`131,072 B`), `graph_buffer_bytes`, `event_and_scratch_bytes`, voice bank state (`8` voices), and script heap into `ResourceLedger` before activation. Over-budget analysis/assets are refused before activation. |
| 5 | `ReadyForAudio` | Audio (RT) | Pure additive oscillator bank + bounded temporal-frame interpolation; zero locks, zero allocs, zero FFTs. |

## 2. Generated Source & Measured Properties

- **Generated Source:** `16,384` stereo frames @ `48 kHz` (`341.3 ms`, 100% original deterministic synthesis) combining a `4 ms` percussive harmonic attack ping with a `220 Hz` (A3) 6-harmonic pitched body (`sampleRoot = 57`).
- **Tuning:** Verified via DFT peak estimation across 3 pitches (`A3 = 220 Hz`, `A4 = 440 Hz`, `E5 = 659.25 Hz`) within `< 20 cents` of equal temperament.
- **Transient Response:** Crisp onset within `< 15 ms` of `NoteOn`, exact zero pre-ringing before the note-on sample offset, finite bounded peak.
- **Latency:** `0` samples (additive partial resynthesis avoids STFT overlap-add framing delay).
- **Offline Parity & Recall:** Bit-exact PCM SHA-256 across regular `128`-frame live blocks, fresh `128`-frame offline bounce, `reset_processing()`, and cold `save_with_state` -> reopen. Because `MainVoiceBank` updates temporal partial targets at block boundaries, irregular-block partitions (`[17, 64, 113, 29, 128]`) are measured explicitly for RMS and max sample deviation rather than claimed bit-identical.

## 3. Executable Verification

```sh
cargo test -p manifold-project-js --test spectral_resynthesis_device -- --nocapture
```
