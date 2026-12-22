//! P63a–b + Fallback 2: Truthful observability audit of `SpectralSmear` freeze states with
//! existing APIs, a read-only telemetry contract sketch covering silence, capture, reset, and
//! seek (**NO production API change**), and Fallback 2 suppressing stale telemetry after a
//! cancelled freeze capture.
//!
//! Pure upstream example/test evidence: zero DSP/ABI/production changes, synthetic source only,
//! zero uploaded audio, zero unmonitored listening claims.

use std::sync::atomic::{AtomicU64, Ordering};

use manifold_pack_spectral::spectral_smear::{DEFAULTS, SpectralSmear};

const SR: f32 = 48_000.0;
const BLOCK: usize = 256;
const STFT_FFT_SIZE: usize = 2048;

fn make_harmonic_block(start_frame: usize, out_l: &mut [f32], out_r: &mut [f32]) {
    for i in 0..out_l.len() {
        let t = (start_frame + i) as f32 / SR;
        let s = 0.22 * (2.0 * std::f32::consts::PI * 220.0 * t).sin()
            + 0.14 * (2.0 * std::f32::consts::PI * 330.0 * t).cos()
            + 0.08 * (2.0 * std::f32::consts::PI * 523.25 * t).sin();
        out_l[i] = s;
        out_r[i] = s * 0.96;
    }
}

fn rms_stereo(l: &[f32], r: &[f32]) -> f32 {
    let n = l.len().min(r.len()).max(1);
    let sum: f64 = l[..n]
        .iter()
        .zip(&r[..n])
        .map(|(&a, &b)| (a as f64) * (a as f64) + (b as f64) * (b as f64))
        .sum();
    (sum / (2.0 * n as f64)).sqrt() as f32
}

/// P63b read-only telemetry contract sketch (test-side proposal ONLY; zero production API edit).
/// Distinguishes the exact states existing `SpectralSmear::target_parameter(5)` cannot separate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SpectralFreezeState {
    /// `freeze < 0.5`: normal live processing (no frozen hold).
    Inactive,
    /// `freeze < 0.5` and host has armed a capture pre-roll, accumulating STFT frames before
    /// `STFT_FFT_SIZE` (2048) frames have populated the spectral bank.
    CaptureWarmingUp {
        captured_frames: u32,
        required_frames: u32,
    },
    /// `freeze >= 0.5` latched over silence or before STFT warmup completed: held energy is zero.
    FrozenSilent,
    /// `freeze >= 0.5` latched with populated STFT magnitudes sustaining non-zero spectral wash.
    FrozenSustaining,
    /// `reset()` or transport seek cleared internal STFT/micro-loop buffers while `freeze` param
    /// remained `>= 0.5` (explicitly prevents UI from falsely displaying "Frozen / Holding").
    ClearedByResetOrSeek,
}

/// Fixed-size `Copy` read-only telemetry snapshot (zero allocations, transportable over the
/// same SPSC triple-buffer pattern demonstrated in `P60`).
#[derive(Clone, Copy, Debug, PartialEq)]
struct SpectralTelemetrySnapshot {
    /// Monotonic capture/operation ID incremented on every new freeze capture, cancel, reset, or seek.
    capture_id: u64,
    /// Monotonic audio frame at snapshot time.
    monotonic_frame: u64,
    state: SpectralFreezeState,
    /// Measured RMS of the held spectral output (or `0.0` when inactive/empty/cleared).
    held_rms: f32,
}

/// Host-side reference tracker + stale-telemetry gate demonstrating `P63b` and Fallback 2.
struct SpectralFreezeTelemetryGate {
    active_capture_id: AtomicU64,
    last_published: Option<SpectralTelemetrySnapshot>,
}

impl SpectralFreezeTelemetryGate {
    fn new() -> Self {
        Self {
            active_capture_id: AtomicU64::new(1),
            last_published: None,
        }
    }

    fn current_capture_id(&self) -> u64 {
        self.active_capture_id.load(Ordering::Acquire)
    }

    fn begin_new_capture(&mut self) -> u64 {
        let id = self.active_capture_id.fetch_add(1, Ordering::AcqRel) + 1;
        self.last_published = None;
        id
    }

    /// Fallback 2: Cancelling an in-flight freeze capture (or resetting/seeking) advances
    /// `active_capture_id` and clears any cached snapshot so stale pre-cancel telemetry can
    /// NEVER be surfaced to the UI.
    fn cancel_or_seek(&mut self) -> u64 {
        let id = self.active_capture_id.fetch_add(1, Ordering::AcqRel) + 1;
        self.last_published = None;
        id
    }

    fn publish(&mut self, snap: SpectralTelemetrySnapshot) {
        self.last_published = Some(snap);
    }

    fn read_if_current(&self) -> Option<SpectralTelemetrySnapshot> {
        let live_id = self.active_capture_id.load(Ordering::Acquire);
        self.last_published
            .filter(|snap| snap.capture_id == live_id)
    }
}

#[test]
fn p63a_truthful_observability_matrix_with_existing_spectral_smear_apis() {
    // Existing public query surface on `SpectralSmear`:
    // - `target_parameter(0..=5) -> Option<f32>` (only reflects requested param targets!)
    // - `latency_samples() -> usize` (always 0 for dry/micro-loop path)
    // NO `meter()`, NO `is_frozen_populated()`, NO `stft_hops_captured()`.
    let mut smear = SpectralSmear::new(SR, DEFAULTS);
    assert!(smear.set_parameter(0, 0.78)); // smear
    assert!(smear.set_parameter(1, 1.0)); // morph -> full spectral FFT path
    assert!(smear.set_parameter(3, 0.85)); // decay
    assert!(smear.set_parameter(4, 1.0)); // mix = 100% wet

    let zero = [0.0_f32; BLOCK];
    let mut in_l = [0.0_f32; BLOCK];
    let mut in_r = [0.0_f32; BLOCK];
    let mut out_l = [0.0_f32; BLOCK];
    let mut out_r = [0.0_f32; BLOCK];

    // State 1: Freeze OFF (`target_parameter(5) == 0.0`) — ONLY state directly distinguishable
    // from `SpectralSmear`'s existing query API without rendering/inspecting audio.
    assert_eq!(smear.target_parameter(5), Some(0.0));

    // State 2: Freeze requested over silence (`FreezeSilent`).
    // `target_parameter(5)` reports `1.0`, yet rendered output is exact `0.0`.
    assert!(smear.set_parameter(5, 1.0));
    assert_eq!(smear.target_parameter(5), Some(1.0));
    for _ in 0..12 {
        smear.process_planar(
            &[&zero, &zero],
            None,
            None,
            None,
            &mut [&mut out_l, &mut out_r],
        );
    }
    let rms_frozen_silent = rms_stereo(&out_l, &out_r);
    assert_eq!(rms_frozen_silent, 0.0);

    // State 3: Freeze requested after partial warmup (< 2048 samples = 4 blocks = 1024 samples).
    // `target_parameter(5)` reports `1.0`, yet STFT frame has NOT completed 2048-sample onset!
    smear.reset();
    assert!(smear.set_parameter(5, 0.0));
    for b in 0..4 {
        make_harmonic_block(b * BLOCK, &mut in_l, &mut in_r);
        smear.process_planar(
            &[&in_l, &in_r],
            None,
            None,
            None,
            &mut [&mut out_l, &mut out_r],
        );
    }
    assert!(smear.set_parameter(5, 1.0));
    assert_eq!(smear.target_parameter(5), Some(1.0));
    for _ in 0..12 {
        smear.process_planar(
            &[&zero, &zero],
            None,
            None,
            None,
            &mut [&mut out_l, &mut out_r],
        );
    }
    let rms_frozen_partial_warmup = rms_stereo(&out_l, &out_r);

    // State 4: Freeze requested after full STFT warmup (24 blocks = 6144 samples >> 2048).
    // `target_parameter(5)` STILL reports identical `Some(1.0)`, while output sustains strongly.
    smear.reset();
    assert!(smear.set_parameter(5, 0.0));
    for b in 0..24 {
        make_harmonic_block(b * BLOCK, &mut in_l, &mut in_r);
        smear.process_planar(
            &[&in_l, &in_r],
            None,
            None,
            None,
            &mut [&mut out_l, &mut out_r],
        );
    }
    assert!(smear.set_parameter(5, 1.0));
    assert_eq!(smear.target_parameter(5), Some(1.0));
    for _ in 0..12 {
        smear.process_planar(
            &[&zero, &zero],
            None,
            None,
            None,
            &mut [&mut out_l, &mut out_r],
        );
    }
    let rms_frozen_populated = rms_stereo(&out_l, &out_r);
    assert!(
        rms_frozen_populated > 0.02,
        "populated freeze must sustain audible spectral wash (got {rms_frozen_populated})"
    );

    // State 5: `reset()` (e.g. transport seek/stop) while `freeze == 1.0`.
    // CRITICAL OBSERVABILITY GAP: `reset()` zeroes internal STFT/rings (`output == 0.0`) while
    // leaving `self.freeze == 1.0` (`target_parameter(5) == Some(1.0)`)!
    smear.reset();
    assert_eq!(
        smear.target_parameter(5),
        Some(1.0),
        "SpectralSmear::reset() retains freeze target=1.0 even though STFT state is cleared"
    );
    for _ in 0..12 {
        smear.process_planar(
            &[&zero, &zero],
            None,
            None,
            None,
            &mut [&mut out_l, &mut out_r],
        );
    }
    let rms_post_reset_while_frozen = rms_stereo(&out_l, &out_r);
    assert_eq!(rms_post_reset_while_frozen, 0.0);

    println!(
        "P63a_FREEZE_OBSERVABILITY target_param5_all_equal_1.0=true rms=(silent={rms_frozen_silent:.5}, partial_1024={rms_frozen_partial_warmup:.5}, populated_6144={rms_frozen_populated:.5}, post_reset_while_frozen={rms_post_reset_while_frozen:.5})"
    );
}

#[test]
fn p63b_and_fallback2_telemetry_contract_sketch_and_cancelled_capture_suppression() {
    let mut smear = SpectralSmear::new(SR, DEFAULTS);
    assert!(smear.set_parameter(0, 0.78));
    assert!(smear.set_parameter(1, 1.0));
    assert!(smear.set_parameter(3, 0.85));
    assert!(smear.set_parameter(4, 1.0));

    let mut gate = SpectralFreezeTelemetryGate::new();
    let zero = [0.0_f32; BLOCK];
    let mut in_l = [0.0_f32; BLOCK];
    let mut in_r = [0.0_f32; BLOCK];
    let mut out_l = [0.0_f32; BLOCK];
    let mut out_r = [0.0_f32; BLOCK];

    // 0. Initial `Inactive` state and silence-freeze `FrozenSilent` state both exercise the contract.
    let init_id = gate.current_capture_id();
    gate.publish(SpectralTelemetrySnapshot {
        capture_id: init_id,
        monotonic_frame: 0,
        state: SpectralFreezeState::Inactive,
        held_rms: 0.0,
    });
    assert_eq!(
        gate.read_if_current().map(|s| s.state),
        Some(SpectralFreezeState::Inactive)
    );
    let silent_cap = gate.begin_new_capture();
    gate.publish(SpectralTelemetrySnapshot {
        capture_id: silent_cap,
        monotonic_frame: BLOCK as u64,
        state: SpectralFreezeState::FrozenSilent,
        held_rms: 0.0,
    });
    assert_eq!(
        gate.read_if_current().map(|s| s.state),
        Some(SpectralFreezeState::FrozenSilent)
    );

    // 1. Begin freeze capture (warming up STFT over 4 blocks = 1024 < 2048).
    let cap_id = gate.begin_new_capture();
    let mut mono = 0u64;
    for b in 0..4 {
        make_harmonic_block(b * BLOCK, &mut in_l, &mut in_r);
        smear.process_planar(
            &[&in_l, &in_r],
            None,
            None,
            None,
            &mut [&mut out_l, &mut out_r],
        );
        mono += BLOCK as u64;
    }
    gate.publish(SpectralTelemetrySnapshot {
        capture_id: cap_id,
        monotonic_frame: mono,
        state: SpectralFreezeState::CaptureWarmingUp {
            captured_frames: 1024,
            required_frames: STFT_FFT_SIZE as u32,
        },
        held_rms: 0.0,
    });
    assert_eq!(
        gate.read_if_current().map(|s| s.state),
        Some(SpectralFreezeState::CaptureWarmingUp {
            captured_frames: 1024,
            required_frames: 2048,
        })
    );

    // 2. Fallback 2: User CANCELS the freeze capture mid-flight!
    //    `cancel_or_seek()` advances `active_capture_id` and clears cached state. Even if a
    //    delayed/in-flight audio-thread snapshot from the cancelled capture (`cap_id`) arrives
    //    late, `read_if_current()` MUST suppress it (`None`)!
    let post_cancel_id = gate.cancel_or_seek();
    assert!(post_cancel_id > cap_id);
    assert!(smear.set_parameter(5, 0.0));
    smear.reset();

    // Simulate a stale in-flight snapshot from cancelled `cap_id` arriving after cancellation:
    gate.publish(SpectralTelemetrySnapshot {
        capture_id: cap_id,
        monotonic_frame: mono + BLOCK as u64,
        state: SpectralFreezeState::FrozenSustaining,
        held_rms: 0.12,
    });
    assert_eq!(
        gate.read_if_current(),
        None,
        "stale telemetry stamped with cancelled capture_id must be strictly suppressed"
    );

    // 3. New valid capture #4 completes >= 2048-frame warmup, latches freeze, and publishes
    //    honest `FrozenSustaining` -> then transport seek triggers `reset()` and publishes
    //    explicit `ClearedByResetOrSeek` so UI never falsely claims active freeze!
    let cap_live = gate.begin_new_capture();
    for b in 0..24 {
        make_harmonic_block(b * BLOCK, &mut in_l, &mut in_r);
        smear.process_planar(
            &[&in_l, &in_r],
            None,
            None,
            None,
            &mut [&mut out_l, &mut out_r],
        );
        mono += BLOCK as u64;
    }
    assert!(smear.set_parameter(5, 1.0));
    for _ in 0..8 {
        smear.process_planar(
            &[&zero, &zero],
            None,
            None,
            None,
            &mut [&mut out_l, &mut out_r],
        );
        mono += BLOCK as u64;
    }
    let held_rms = rms_stereo(&out_l, &out_r);
    assert!(held_rms > 0.02);
    gate.publish(SpectralTelemetrySnapshot {
        capture_id: cap_live,
        monotonic_frame: mono,
        state: SpectralFreezeState::FrozenSustaining,
        held_rms,
    });
    assert_eq!(
        gate.read_if_current().map(|s| s.state),
        Some(SpectralFreezeState::FrozenSustaining)
    );

    // Transport seek -> reset while freeze target stays 1.0 -> explicit `ClearedByResetOrSeek`.
    let seek_id = gate.cancel_or_seek();
    smear.reset();
    smear.process_planar(
        &[&zero, &zero],
        None,
        None,
        None,
        &mut [&mut out_l, &mut out_r],
    );
    mono += BLOCK as u64;
    assert_eq!(rms_stereo(&out_l, &out_r), 0.0);
    gate.publish(SpectralTelemetrySnapshot {
        capture_id: seek_id,
        monotonic_frame: mono,
        state: SpectralFreezeState::ClearedByResetOrSeek,
        held_rms: 0.0,
    });
    assert_eq!(
        gate.read_if_current().map(|s| s.state),
        Some(SpectralFreezeState::ClearedByResetOrSeek)
    );
}
