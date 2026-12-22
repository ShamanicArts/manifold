//! P53a–b: Fixed-seed `Granulator` phrase crossing BOTH `[regionStart, regionEnd]` crop edges
//! with a high-amplitude impulse outside the crop, comparing legacy pre-cropped PCM vs native
//! range, plus the minimal upgrade compatibility recipe including sample-rate conversion order.
//!
//! Cross-references existing upstream tests without duplicating their full matrices:
//! - `crates/manifold-pack-spectral/tests/p30_granular_crop_canaries_and_worker_stress.rs`
//!   (high-amplitude canary sweeps across envelope modes and concurrent crop edits)
//! - `crates/manifold-pack-spectral/tests/p33_granular_deterministic_stress_and_resample_crop.rs`
//!   (phase-offset resampler boundary bleed sweep at 48 kHz -> 44.1 kHz)
//! - `crates/manifold-pack-spectral/tests/p36_granular_loaded_crop_parity_and_spray.rs`
//!   (loaded crop parity vs pre-cropped buffers and spray variance)
//!
//! Pure upstream migration example/test evidence: zero DSP/ABI/production changes,
//! zero uploaded audio, zero unmonitored listening claims.

use manifold_pack_spectral::granulator::{
    DEFAULT_MAX_SOURCE_FRAMES, DEFAULTS, Granulator, GranulatorBehavior, SharedStereoSource,
};

const SR: f32 = 48_000.0;
const BLOCK: usize = 256;
const SEED: u64 = 0x5353_5353;

/// Build a `4096`-frame synthetic stereo buffer with:
/// - Smooth low-amplitude harmonic material (`peak <= 0.14`) inside `[1024, 2048)` (`[0.25, 0.50)`).
/// - High-amplitude `+/-0.95` impulses immediately outside BOTH crop edges (`1023`, `2048`)
///   and at outer buffer edges (`0`, `4095`).
fn make_source_with_outside_impulses(
    total_frames: usize,
    crop_start: usize,
    crop_end: usize,
) -> Vec<f32> {
    let mut pcm = vec![0.0_f32; total_frames * 2];
    for f in crop_start..crop_end {
        let t = (f - crop_start) as f32 / (crop_end - crop_start) as f32;
        let l = 0.10 * (2.0 * std::f32::consts::PI * 6.0 * t).sin()
            + 0.04 * (2.0 * std::f32::consts::PI * 13.0 * t).cos();
        let r = 0.10 * (2.0 * std::f32::consts::PI * 7.0 * t).cos()
            + 0.04 * (2.0 * std::f32::consts::PI * 11.0 * t).sin();
        pcm[f * 2] = l;
        pcm[f * 2 + 1] = r;
    }
    // Outside-crop impulses immediately adjacent to both crop edges and buffer ends.
    for &(idx, val) in &[
        (0usize, 0.95_f32),
        (crop_start - 1, -0.95),
        (crop_end, 0.95),
        (total_frames - 1, -0.95),
    ] {
        pcm[idx * 2] = val;
        pcm[idx * 2 + 1] = -val;
    }
    pcm
}

fn render_edge_crossing_phrase(gran: &mut Granulator) -> (Vec<f32>, Vec<f32>) {
    // 1.0 s phrase sweeping `position` across BOTH crop edges:
    // - 0.00..0.50 s: near left crop edge (`position = 0.02`, `spray = 0.25`)
    // - 0.50..1.00 s: near right crop edge (`position = 0.98`, `spray = 0.25`)
    // With `grainSize = 80 ms` (3840 frames > crop_len 1024 frames) and `pitch = 0 st`,
    // every grain crosses `regionEnd -> regionStart` wrap boundaries multiple times.
    let total = 48_000usize;
    let mut out_l = vec![0.0_f32; total];
    let mut out_r = vec![0.0_f32; total];
    let zero = [0.0_f32; BLOCK];
    let mut pos = 0usize;
    while pos < total {
        let step = BLOCK.min(total - pos);
        let p = if pos < total / 2 { 0.02 } else { 0.98 };
        assert!(gran.set_parameter(2, p));
        gran.process_planar(
            [&zero[..step], &zero[..step]],
            [&mut out_l[pos..pos + step], &mut out_r[pos..pos + step]],
        );
        pos += step;
    }
    (out_l, out_r)
}

#[test]
fn p53a_fixed_seed_phrase_crossing_both_crop_edges_legacy_precrop_vs_native_range() {
    let total_frames = 4096usize;
    let crop_start = 1024usize; // 0.25
    let crop_end = 2048usize; // 0.50
    let full_pcm = make_source_with_outside_impulses(total_frames, crop_start, crop_end);
    let precropped_pcm = full_pcm[crop_start * 2..crop_end * 2].to_vec();

    let behavior = GranulatorBehavior {
        reset_seed: Some(SEED),
        immediate_first_grain: true,
    };

    // Base params: grainSize=80ms (> 21.3ms crop_len so grains wrap repeatedly),
    // density=30Hz, position=0.02, pitch=0st, spray=0.25, wetMix=1.0, freeze=0,
    // envelope=Tukey (3), mode=Source (1).
    let mut legacy_params = DEFAULTS;
    legacy_params[0] = 80.0;
    legacy_params[1] = 30.0;
    legacy_params[2] = 0.02;
    legacy_params[3] = 0.0;
    legacy_params[4] = 0.25;
    legacy_params[5] = 1.0;
    legacy_params[6] = 0.0;
    legacy_params[7] = 3.0;
    legacy_params[8] = 1.0;
    legacy_params[9] = 0.0;
    legacy_params[10] = 1.0;

    let mut native_params = legacy_params;
    native_params[9] = 0.25;
    native_params[10] = 0.50;

    // Path 1: Legacy pre-cropped PCM (`regionStart = 0.0, regionEnd = 1.0`), compatible with cc42fb66 & HEAD.
    let legacy_src =
        SharedStereoSource::from_interleaved(&precropped_pcm, SR, SR, DEFAULT_MAX_SOURCE_FRAMES)
            .expect("valid pre-cropped source");
    let mut g_legacy = Granulator::new_source_only(SR, legacy_params, legacy_src)
        .expect("legacy granulator")
        .with_behavior(behavior);

    // Path 2: Native range (`regionStart = 0.25, regionEnd = 0.50`) over full uncropped PCM on HEAD.
    let full_src =
        SharedStereoSource::from_interleaved(&full_pcm, SR, SR, DEFAULT_MAX_SOURCE_FRAMES)
            .expect("valid full source");
    let mut g_native = Granulator::new_source_only(SR, native_params, full_src)
        .expect("native granulator")
        .with_behavior(behavior);
    assert_eq!(
        g_native.source_region_bounds(),
        Some((crop_start, crop_end))
    );

    let (leg_l, leg_r) = render_edge_crossing_phrase(&mut g_legacy);
    let (nat_l, nat_r) = render_edge_crossing_phrase(&mut g_native);

    let leg_peak = leg_l
        .iter()
        .chain(&leg_r)
        .fold(0.0_f32, |acc, &v| acc.max(v.abs()));
    let nat_peak = nat_l
        .iter()
        .chain(&nat_r)
        .fold(0.0_f32, |acc, &v| acc.max(v.abs()));
    let mut max_abs_diff = 0.0_f32;
    for (&a, &b) in leg_l.iter().chain(&leg_r).zip(nat_l.iter().chain(&nat_r)) {
        assert!(a.is_finite() && b.is_finite());
        max_abs_diff = max_abs_diff.max((a - b).abs());
    }

    // Both produce active granular output while completely isolating the +/-0.95 outside impulses.
    assert!(leg_peak > 0.05 && nat_peak > 0.05);
    assert!(
        leg_peak < 0.35 && nat_peak < 0.35,
        "neither path may leak +/-0.95 outside impulses (leg_peak={leg_peak}, nat_peak={nat_peak})"
    );
    // At matching sample rate and exact integer frame crop bounds, legacy pre-cropped PCM and
    // native `[regionStart, regionEnd]` agree to float32 read_pos ULP precision (< 1e-4).
    assert!(
        max_abs_diff < 1e-4,
        "legacy pre-crop vs native range diverged by {max_abs_diff}"
    );
}

#[test]
fn p53b_upgrade_compatibility_recipe_sample_rate_conversion_order() {
    // Demonstrate why sample-rate conversion order matters for the upgrade compatibility recipe:
    // Source at 44.1 kHz, host at 48.0 kHz, silent inside `[crop_start, crop_end)` with a +1.0
    // impulse placed immediately outside at `crop_end` (see also `p33b` for 48 -> 44.1 kHz).
    let src_sr = 44_100.0_f32;
    let host_sr = 48_000.0_f32;
    let total_src = 2048usize;
    let crop_start = 512usize; // 0.25
    let crop_end = 1024usize; // 0.50

    let mut full_src_pcm = vec![0.0_f32; total_src * 2];
    // Place +1.0 impulse right outside the right crop edge (`crop_end`) and right before left edge.
    full_src_pcm[(crop_start - 1) * 2] = -1.0;
    full_src_pcm[(crop_start - 1) * 2 + 1] = -1.0;
    full_src_pcm[crop_end * 2] = 1.0;
    full_src_pcm[crop_end * 2 + 1] = 1.0;

    let behavior = GranulatorBehavior {
        reset_seed: Some(SEED),
        immediate_first_grain: true,
    };

    // Recipe Step A (Recommended for legacy cc42fb66 parity & strict zero-bleed isolation):
    // 1. Pre-crop at native source_rate FIRST (`[crop_start, crop_end)`).
    // 2. Resample the pre-cropped PCM to host_sr via `SharedStereoSource::from_interleaved`.
    // 3. Keep `regionStart = 0.0, regionEnd = 1.0` and default behavior for cc42fb66 playback parity.
    let precropped_raw = &full_src_pcm[crop_start * 2..crop_end * 2];
    let precrop_then_resample = SharedStereoSource::from_interleaved(
        precropped_raw,
        src_sr,
        host_sr,
        DEFAULT_MAX_SOURCE_FRAMES,
    )
    .expect("precrop-then-resample");
    let mut p_compat = DEFAULTS;
    p_compat[0] = 60.0;
    p_compat[1] = 40.0;
    p_compat[2] = 0.5;
    p_compat[4] = 0.3;
    p_compat[5] = 1.0;
    p_compat[7] = 3.0;
    p_compat[8] = 1.0;
    p_compat[9] = 0.0;
    p_compat[10] = 1.0;
    let mut g_compat = Granulator::new_source_only(host_sr, p_compat, precrop_then_resample)
        .expect("compat granulator")
        .with_behavior(behavior);

    // Recipe Step B (Resample full buffer FIRST, then apply native `[0.25, 0.50]`):
    // Linear resampling across the full buffer interpolates the adjacent `crop_start - 1` /
    // `crop_end` impulses across the fractional boundary into the resampled crop region.
    let resample_then_native = SharedStereoSource::from_interleaved(
        &full_src_pcm,
        src_sr,
        host_sr,
        DEFAULT_MAX_SOURCE_FRAMES,
    )
    .expect("resample-then-native");
    let mut p_native = p_compat;
    p_native[9] = 0.25;
    p_native[10] = 0.50;
    let mut g_native_resampled =
        Granulator::new_source_only(host_sr, p_native, resample_then_native)
            .expect("native resampled granulator")
            .with_behavior(behavior);

    let (compat_l, compat_r) = render_edge_crossing_phrase(&mut g_compat);
    let (resamp_l, resamp_r) = render_edge_crossing_phrase(&mut g_native_resampled);

    let compat_peak = compat_l
        .iter()
        .chain(&compat_r)
        .fold(0.0_f32, |acc, &v| acc.max(v.abs()));
    let resamp_peak = resamp_l
        .iter()
        .chain(&resamp_r)
        .fold(0.0_f32, |acc, &v| acc.max(v.abs()));

    // Pre-crop BEFORE resample guarantees exact 0.0 leakage across sample-rate conversion.
    assert_eq!(
        compat_peak, 0.0,
        "pre-crop-before-resample must have exact 0.0 impulse leakage (got {compat_peak})"
    );
    // Resample BEFORE native crop leaks the fractional boundary impulse into the resampled region
    // (confirming the exact boundary tradeoff documented in `p33b`).
    assert!(
        resamp_peak > 0.01,
        "resample-before-native-crop leaks boundary impulse as expected (got {resamp_peak})"
    );
}
