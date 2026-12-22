//! P61a–b: Studio-compatible versions of the two `P57` granular recipes (`vocal_cloud_450ms` &
//! `perc_scatter_450ms`) using:
//! - Integer pre-crop at native `source_rate` (`44.1 kHz`) BEFORE resampling to `48 kHz`
//!   (`regionStart = 0.0, regionEnd = 1.0`),
//! - Current delayed onset (`GranulatorBehavior::default()`, `immediate_first_grain = false`),
//! - Studio's 5 exposed controls (`grainSize`, `density`, `position`, `pitch`, `spray`) +
//!   default Hann window (`envelope = 0`).
//!
//! Also quantifies the exact percussive attack difference when Tukey (`envelope = 3`) is
//! not selectable, plus an honest measurement of the partial Hann-only workaround.
//!
//! Pure upstream example/test evidence: zero DSP/ABI/production changes, synthetic sources only,
//! zero uploaded audio, zero unmonitored listening claims.

use manifold_pack_spectral::granulator::{
    DEFAULT_MAX_SOURCE_FRAMES, DEFAULTS, Granulator, GranulatorBehavior, SharedStereoSource,
};

const SRC_SR: f32 = 44_100.0;
const HOST_SR: f32 = 48_000.0;
const SRC_TAP_FRAMES: usize = 19_845; // exact 450 ms @ 44.1 kHz
const BLOCK: usize = 256;

fn make_vocal_tap_44k1() -> Vec<f32> {
    let mut pcm = vec![0.0_f32; SRC_TAP_FRAMES * 2];
    let fade = 1764usize; // 40 ms @ 44.1 kHz
    for f in 0..SRC_TAP_FRAMES {
        let t = f as f32 / SRC_SR;
        let env = (f as f32 / fade as f32)
            .min((SRC_TAP_FRAMES - 1 - f) as f32 / fade as f32)
            .min(1.0);
        let s = 0.26 * (2.0 * std::f32::consts::PI * 220.0 * t).sin()
            + 0.20 * (2.0 * std::f32::consts::PI * 730.0 * t).sin()
            + 0.12 * (2.0 * std::f32::consts::PI * 1090.0 * t).sin()
            + 0.06 * (2.0 * std::f32::consts::PI * 2440.0 * t).sin();
        pcm[f * 2] = s * env;
        pcm[f * 2 + 1] = s * env * 0.96;
    }
    pcm
}

fn make_perc_tap_44k1() -> Vec<f32> {
    let mut pcm = vec![0.0_f32; SRC_TAP_FRAMES * 2];
    let mut rng: u64 = 0x9e37_79b9_7f4a_7c15;
    for f in 0..SRC_TAP_FRAMES {
        let t = f as f32 / SRC_SR;
        rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1);
        let noise = ((rng >> 33) as f32 / (u32::MAX >> 1) as f32) * 2.0 - 1.0;
        let click = if f < 88 {
            // 2 ms crisp transient @ 44.1 kHz
            noise * (1.0 - f as f32 / 88.0) * 0.75
        } else {
            0.0
        };
        let pitch_sweep = 180.0 + 140.0 * (-t * 40.0).exp();
        let body = 0.45 * (2.0 * std::f32::consts::PI * pitch_sweep * t).sin() * (-t * 22.0).exp();
        let s = (click + body).clamp(-0.95, 0.95);
        pcm[f * 2] = s;
        pcm[f * 2 + 1] = s * 0.94;
    }
    pcm
}

/// Studio-compatible integer pre-crop at native `SRC_SR` BEFORE resampling to `HOST_SR`.
fn precrop_then_resample(
    full_44k1: &[f32],
    start_frac: f32,
    end_frac: f32,
) -> (SharedStereoSource, usize, usize) {
    let total = full_44k1.len() / 2;
    let start = ((start_frac * total as f32).round() as usize).min(total);
    let end = ((end_frac * total as f32).round() as usize).min(total);
    assert!(end > start);
    let slice = &full_44k1[start * 2..end * 2];
    let shared =
        SharedStereoSource::from_interleaved(slice, SRC_SR, HOST_SR, DEFAULT_MAX_SOURCE_FRAMES)
            .expect("valid pre-cropped resampled source");
    (shared, start, end)
}

struct RenderMetrics {
    first_nz: usize,
    attack_5ms_peak: f32,
    attack_5ms_rms: f32,
    full_rms: f32,
    full_peak: f32,
}

fn render_studio_5ctrl(
    source: SharedStereoSource,
    grain_size_ms: f32,
    density_hz: f32,
    position: f32,
    pitch_st: f32,
    spray: f32,
    envelope: f32,
) -> RenderMetrics {
    let mut p = DEFAULTS;
    p[0] = grain_size_ms;
    p[1] = density_hz;
    p[2] = position;
    p[3] = pitch_st;
    p[4] = spray;
    p[5] = 1.0; // wetMix
    p[6] = 0.0; // freeze off
    p[7] = envelope; // Studio default = 0.0 (Hann); P57 percussive used 3.0 (Tukey)
    p[8] = 1.0; // Source mode
    p[9] = 0.0; // pre-cropped [0, 1]
    p[10] = 1.0;

    // Explicitly uses `GranulatorBehavior::default()` (current delayed onset, default seed 12345).
    let mut g = Granulator::new_source_only(HOST_SR, p, source)
        .expect("studio compat gran")
        .with_behavior(GranulatorBehavior::default());

    let total = 48_000usize;
    let zero = [0.0_f32; BLOCK];
    let mut ol = vec![0.0_f32; total];
    let mut or = vec![0.0_f32; total];
    let mut pos = 0usize;
    while pos < total {
        let step = BLOCK.min(total - pos);
        g.process_planar(
            [&zero[..step], &zero[..step]],
            [&mut ol[pos..pos + step], &mut or[pos..pos + step]],
        );
        pos += step;
    }

    let first_nz = (0..total)
        .find(|&i| ol[i].abs().max(or[i].abs()) > 1e-6)
        .expect("non-silent render");
    let win_end = (first_nz + 240).min(total); // first 5 ms (240 frames @ 48 kHz) of first grain
    let mut attack_peak = 0.0_f32;
    let mut attack_sq = 0.0_f64;
    for i in first_nz..win_end {
        attack_peak = attack_peak.max(ol[i].abs()).max(or[i].abs());
        attack_sq += (ol[i] as f64) * (ol[i] as f64) + (or[i] as f64) * (or[i] as f64);
    }
    let attack_rms = (attack_sq / (2.0 * (win_end - first_nz) as f64)).sqrt() as f32;

    let mut full_peak = 0.0_f32;
    let mut full_sq = 0.0_f64;
    for i in 0..total {
        full_peak = full_peak.max(ol[i].abs()).max(or[i].abs());
        full_sq += (ol[i] as f64) * (ol[i] as f64) + (or[i] as f64) * (or[i] as f64);
    }
    let full_rms = (full_sq / (2.0 * total as f64)).sqrt() as f32;

    RenderMetrics {
        first_nz,
        attack_5ms_peak: attack_peak,
        attack_5ms_rms: attack_rms,
        full_rms,
        full_peak,
    }
}

#[test]
fn p61a_b_studio_compat_precrop_delayed_onset_and_percussive_hann_vs_tukey_delta() {
    // P61a: Vocal cloud recipe (already Hann -> 100% reproducible with Studio's 5 controls +
    // integer pre-crop before 44.1 -> 48 kHz resampling + delayed onset).
    let vocal_44k1 = make_vocal_tap_44k1();
    let (vocal_src, v_s, v_e) = precrop_then_resample(&vocal_44k1, 0.12, 0.88);
    let vocal_m = render_studio_5ctrl(vocal_src.clone(), 110.0, 18.0, 0.45, 0.0, 0.12, 0.0);
    assert!(vocal_m.first_nz >= 2665); // delayed onset floor(48000/18) = 2666 frames (~55.5 ms)
    assert!(vocal_m.full_rms > 0.10 && vocal_m.full_peak < 1.0);

    // P61a + P61b: Percussive scatter recipe on integer pre-cropped [0.00, 0.55] @ 44.1 -> 48 kHz
    // comparing Studio-compatible Hann (`envelope = 0.0`) vs P57 Tukey (`envelope = 3.0`).
    let perc_44k1 = make_perc_tap_44k1();
    let (perc_src, p_s, p_e) = precrop_then_resample(&perc_44k1, 0.0, 0.55);

    let perc_hann = render_studio_5ctrl(perc_src.clone(), 28.0, 32.0, 0.02, 0.0, 0.18, 0.0);
    let perc_tukey = render_studio_5ctrl(perc_src.clone(), 28.0, 32.0, 0.02, 0.0, 0.18, 3.0);

    // Quantify exact dB attenuation of the percussive 5 ms attack window under Hann vs Tukey.
    let attack_peak_db =
        20.0 * (perc_hann.attack_5ms_peak / perc_tukey.attack_5ms_peak.max(1e-9)).log10();
    let attack_rms_db =
        20.0 * (perc_hann.attack_5ms_rms / perc_tukey.attack_5ms_rms.max(1e-9)).log10();
    let full_rms_db = 20.0 * (perc_hann.full_rms / perc_tukey.full_rms.max(1e-9)).log10();

    // Partial Hann-only mitigation test: shortening `grainSize` (`28 -> 16 ms`) steepens the Hann
    // rise over the 2 ms attack transient (moving Hann peak from 14 ms -> 8 ms).
    let perc_hann_short = render_studio_5ctrl(perc_src, 16.0, 42.0, 0.02, 0.0, 0.18, 0.0);
    let short_attack_peak_db =
        20.0 * (perc_hann_short.attack_5ms_peak / perc_tukey.attack_5ms_peak.max(1e-9)).log10();

    println!(
        "P61a_VOCAL_COMPAT crop_44k1=[{v_s},{v_e}) resampled_48k={} onset_frame={} rms={:.4} peak={:.4}",
        vocal_src.frames(),
        vocal_m.first_nz,
        vocal_m.full_rms,
        vocal_m.full_peak
    );
    println!(
        "P61b_PERC_HANN_VS_TUKEY crop_44k1=[{p_s},{p_e}) onset_hann={} onset_tukey={} attack5ms_peak=(hann={:.4} vs tukey={:.4}, delta={:.2} dB) attack5ms_rms=(hann={:.4} vs tukey={:.4}, delta={:.2} dB) full_rms=(hann={:.4} vs tukey={:.4}, delta={:.2} dB) hann_16ms_mitigation_peak={:.4} ({:.2} dB vs tukey)",
        perc_hann.first_nz,
        perc_tukey.first_nz,
        perc_hann.attack_5ms_peak,
        perc_tukey.attack_5ms_peak,
        attack_peak_db,
        perc_hann.attack_5ms_rms,
        perc_tukey.attack_5ms_rms,
        attack_rms_db,
        perc_hann.full_rms,
        perc_tukey.full_rms,
        full_rms_db,
        perc_hann_short.attack_5ms_peak,
        short_attack_peak_db
    );

    // Delayed onset holds on both (~1500 frames = 31.25 ms @ 32 Hz).
    assert!(perc_hann.first_nz >= 1500 && perc_tukey.first_nz >= 1500);
    // Hann significantly attenuates the first 5 ms percussive transient relative to Tukey (>-3 dB loss).
    assert!(
        attack_peak_db < -3.0 && attack_rms_db < -3.0,
        "expected measurable Hann transient attenuation vs Tukey (peak={attack_peak_db:.2} dB, rms={attack_rms_db:.2} dB)"
    );
    // Shortening Hann grainSize partially recovers attack energy (beats 28 ms Hann) without
    // fully reproducing Tukey's flat-top plateau.
    assert!(
        perc_hann_short.attack_5ms_peak > perc_hann.attack_5ms_peak,
        "16ms Hann mitigation should recover early attack energy over 28ms Hann"
    );
}
