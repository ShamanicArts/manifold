//! P57a–b: Reproducible musical granular preset pair suitable for short vocal-like vs percussive
//! `450 ms` (`21,600`-frame @ `48 kHz`) taps, with explicit controls, source-independent recipes,
//! launch-timing analysis (`immediate_first_grain` off vs on), gain/overlap headroom scaling
//! (`FREE_OVERLAP = 2.0`), and `450 ms` crop-range wrap implications.
//!
//! Pure upstream example/test evidence: zero DSP/ABI/production changes, synthetic sources only,
//! zero uploaded audio, zero unmonitored listening claims.

use manifold_pack_spectral::granulator::{
    DEFAULT_MAX_SOURCE_FRAMES, DEFAULTS, Granulator, GranulatorBehavior, SharedStereoSource,
};

const SR: f32 = 48_000.0;
const TAP_FRAMES: usize = 21_600; // 450 ms @ 48 kHz
const BLOCK: usize = 256;
const SEED: u64 = 0x5757_5757;

#[derive(Clone, Copy, Debug)]
struct GranularPresetSpec {
    name: &'static str,
    grain_size_ms: f32,
    density_hz: f32,
    position: f32,
    pitch_st: f32,
    spray: f32,
    wet_mix: f32,
    envelope: f32,
    region_start: f32,
    region_end: f32,
}

impl GranularPresetSpec {
    fn to_params(self) -> [f32; 11] {
        let mut p = DEFAULTS;
        p[0] = self.grain_size_ms;
        p[1] = self.density_hz;
        p[2] = self.position;
        p[3] = self.pitch_st;
        p[4] = self.spray;
        p[5] = self.wet_mix;
        p[6] = 0.0; // freeze off
        p[7] = self.envelope;
        p[8] = 1.0; // Source mode
        p[9] = self.region_start;
        p[10] = self.region_end;
        p
    }
}

/// Preset A: Short vocal-like formant pad (`overlap = 0.11 * 18 = 1.98`, right at `FREE_OVERLAP = 2.0`,
/// Hann window for smooth phase-blended vowel sustain, crop `[0.12, 0.88]` = `342 ms >= 110 ms` grain).
const PRESET_VOCAL_CLOUD: GranularPresetSpec = GranularPresetSpec {
    name: "vocal_cloud_450ms",
    grain_size_ms: 110.0,
    density_hz: 18.0,
    position: 0.45,
    pitch_st: 0.0,
    spray: 0.12,
    wet_mix: 1.0,
    envelope: 0.0, // Hann
    region_start: 0.12,
    region_end: 0.88,
};

/// Preset B: Percussive micro-rhythmic scatter (`overlap = 0.028 * 32 = 0.896`, Tukey flat-top
/// preserves transient snap, crop `[0.00, 0.55]` = `247.5 ms` targets attack + body over quiet tail).
const PRESET_PERC_SCATTER: GranularPresetSpec = GranularPresetSpec {
    name: "perc_scatter_450ms",
    grain_size_ms: 28.0,
    density_hz: 32.0,
    position: 0.02,
    pitch_st: 0.0,
    spray: 0.18,
    wet_mix: 1.0,
    envelope: 3.0, // Tukey
    region_start: 0.0,
    region_end: 0.55,
};

/// Synthetic 450 ms vocal-like formant burst (F0 = 220 Hz + vowel formants 730/1090/2440 Hz,
/// smooth 40 ms fade-in/out).
fn make_synthetic_vocal_tap() -> SharedStereoSource {
    let mut pcm = vec![0.0_f32; TAP_FRAMES * 2];
    let fade = 1920usize; // 40 ms
    for f in 0..TAP_FRAMES {
        let t = f as f32 / SR;
        let env_in = (f as f32 / fade as f32).min(1.0);
        let env_out = ((TAP_FRAMES - 1 - f) as f32 / fade as f32).min(1.0);
        let env = env_in.min(env_out);
        let s = 0.26 * (2.0 * std::f32::consts::PI * 220.0 * t).sin()
            + 0.20 * (2.0 * std::f32::consts::PI * 730.0 * t).sin()
            + 0.12 * (2.0 * std::f32::consts::PI * 1090.0 * t).sin()
            + 0.06 * (2.0 * std::f32::consts::PI * 2440.0 * t).sin();
        pcm[f * 2] = s * env;
        pcm[f * 2 + 1] = s * env * 0.96;
    }
    SharedStereoSource::from_interleaved(&pcm, SR, SR, DEFAULT_MAX_SOURCE_FRAMES)
        .expect("valid vocal tap")
}

/// Synthetic 450 ms percussive tap (2 ms deterministic transient burst + 180 Hz damped membrane
/// body over 120 ms + quiet tail).
fn make_synthetic_perc_tap() -> SharedStereoSource {
    let mut pcm = vec![0.0_f32; TAP_FRAMES * 2];
    let mut rng: u64 = 0x9e37_79b9_7f4a_7c15;
    for f in 0..TAP_FRAMES {
        let t = f as f32 / SR;
        rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1);
        let noise = ((rng >> 33) as f32 / (u32::MAX >> 1) as f32) * 2.0 - 1.0;
        let click = if f < 96 {
            noise * (1.0 - f as f32 / 96.0) * 0.70
        } else {
            0.0
        };
        let pitch_sweep = 180.0 + 140.0 * (-t * 40.0).exp();
        let body = 0.45 * (2.0 * std::f32::consts::PI * pitch_sweep * t).sin() * (-t * 22.0).exp();
        let s = (click + body).clamp(-0.95, 0.95);
        pcm[f * 2] = s;
        pcm[f * 2 + 1] = s * 0.94;
    }
    SharedStereoSource::from_interleaved(&pcm, SR, SR, DEFAULT_MAX_SOURCE_FRAMES)
        .expect("valid perc tap")
}

fn render_preset(
    preset: GranularPresetSpec,
    source: SharedStereoSource,
    immediate: bool,
    total_frames: usize,
) -> (f32, f32, Option<usize>) {
    let mut g = Granulator::new_source_only(SR, preset.to_params(), source)
        .expect("preset granulator")
        .with_behavior(GranulatorBehavior {
            reset_seed: Some(SEED),
            immediate_first_grain: immediate,
        });
    let zero = [0.0_f32; BLOCK];
    let mut out_l = vec![0.0_f32; total_frames];
    let mut out_r = vec![0.0_f32; total_frames];
    let mut pos = 0usize;
    while pos < total_frames {
        let step = BLOCK.min(total_frames - pos);
        g.process_planar(
            [&zero[..step], &zero[..step]],
            [&mut out_l[pos..pos + step], &mut out_r[pos..pos + step]],
        );
        pos += step;
    }
    let mut peak = 0.0_f32;
    let mut sum_sq = 0.0_f64;
    let mut first_nz = None;
    for i in 0..total_frames {
        let l = out_l[i];
        let r = out_r[i];
        assert!(l.is_finite() && r.is_finite());
        let a = l.abs().max(r.abs());
        if first_nz.is_none() && a > 1e-6 {
            first_nz = Some(i);
        }
        peak = peak.max(a);
        sum_sq += (l as f64) * (l as f64) + (r as f64) * (r as f64);
    }
    let rms = (sum_sq / (2.0 * total_frames as f64)).sqrt() as f32;
    (rms, peak, first_nz)
}

#[test]
fn p57a_vocal_and_percussive_presets_are_reproducible_and_source_independent() {
    let vocal_src = make_synthetic_vocal_tap();
    let perc_src = make_synthetic_perc_tap();
    let len = 48_000usize;

    // 1. Primary pairings + cross-source independence (both presets stay bounded and musical on
    //    arbitrary 450 ms stereo sources without source-specific hacks).
    let (v_on_v_rms, v_on_v_peak, _) =
        render_preset(PRESET_VOCAL_CLOUD, vocal_src.clone(), true, len);
    let (v_on_v_rms2, v_on_v_peak2, _) =
        render_preset(PRESET_VOCAL_CLOUD, vocal_src.clone(), true, len);
    assert_eq!(v_on_v_rms.to_bits(), v_on_v_rms2.to_bits());
    assert_eq!(v_on_v_peak.to_bits(), v_on_v_peak2.to_bits());

    let (p_on_p_rms, p_on_p_peak, _) =
        render_preset(PRESET_PERC_SCATTER, perc_src.clone(), true, len);
    let (v_on_p_rms, v_on_p_peak, _) =
        render_preset(PRESET_VOCAL_CLOUD, perc_src.clone(), true, len);
    let (p_on_v_rms, p_on_v_peak, _) =
        render_preset(PRESET_PERC_SCATTER, vocal_src.clone(), true, len);

    // Primary pairings produce strong audible clouds; cross-pairings remain finite, non-zero,
    // and bounded (note: `vocal_on_perc` reads mid-tap at `position=0.45`, where a front-loaded
    // percussive decay is naturally quieter — confirming why `PRESET_PERC_SCATTER` anchors at
    // `position=0.14` and `[0.00, 0.55]`).
    for (name, rms, peak, min_rms) in [
        (PRESET_VOCAL_CLOUD.name, v_on_v_rms, v_on_v_peak, 0.01_f32),
        (PRESET_PERC_SCATTER.name, p_on_p_rms, p_on_p_peak, 0.01_f32),
        ("vocal_on_perc", v_on_p_rms, v_on_p_peak, 0.0005_f32),
        ("perc_on_vocal", p_on_v_rms, p_on_v_peak, 0.01_f32),
    ] {
        assert!(
            rms > min_rms && peak < 1.5,
            "{name} out of sensible range: rms={rms:.4}, peak={peak:.4}"
        );
    }

    // Confirm the two presets serve distinct musical roles on their target 450 ms taps:
    // - `PRESET_PERC_SCATTER` (early position=0.02, crop [0.0, 0.55], 28 ms Tukey, <1x overlap)
    //   captures >20x more energy from a front-loaded percussive tap than `PRESET_VOCAL_CLOUD`.
    // - `PRESET_VOCAL_CLOUD` (mid-vowel position=0.45, crop [0.12, 0.88], 110 ms Hann, ~2x overlap)
    //   sustains a dense, smooth formant cloud from the vowel core.
    println!(
        "P57a_PRESETS vocal_on_vocal=(rms={v_on_v_rms:.4}, peak={v_on_v_peak:.4}) perc_on_perc=(rms={p_on_p_rms:.4}, peak={p_on_p_peak:.4}) vocal_on_perc=(rms={v_on_p_rms:.4}) perc_on_vocal=(rms={p_on_v_rms:.4})"
    );
    assert!(
        p_on_p_rms > v_on_p_rms * 20.0,
        "percussive preset ({p_on_p_rms:.4}) must capture front-loaded transient/body far better than mid-tap vocal preset ({v_on_p_rms:.4})"
    );
    assert!(
        v_on_v_rms > 0.10 && v_on_v_peak < 1.0 && p_on_p_peak < 1.0,
        "both primary preset renders must stay in sensible musical headroom"
    );
}

#[test]
fn p57b_launch_timing_gain_overlap_headroom_and_450ms_crop_implications() {
    let vocal_src = make_synthetic_vocal_tap();
    let perc_src = make_synthetic_perc_tap();
    let len = 48_000usize;

    // 1. Launch timing: default `immediate_first_grain = false` waits `floor(SR / density)`
    //    (2666 samples = 55.5 ms for 18 Hz vocal; 1500 samples = 31.25 ms for 32 Hz percussive),
    //    whereas `immediate_first_grain = true` launches right at sample 0 (first non-zero
    //    within first ~10 samples depending on Hann 0-start vs Tukey ramp).
    let (_, _, v_default_nz) = render_preset(PRESET_VOCAL_CLOUD, vocal_src.clone(), false, len);
    let (_, _, v_immed_nz) = render_preset(PRESET_VOCAL_CLOUD, vocal_src.clone(), true, len);
    let (_, _, p_default_nz) = render_preset(PRESET_PERC_SCATTER, perc_src.clone(), false, len);
    let (_, _, p_immed_nz) = render_preset(PRESET_PERC_SCATTER, perc_src.clone(), true, len);

    let v_def = v_default_nz.expect("vocal default emits");
    let v_imm = v_immed_nz.expect("vocal immediate emits");
    let p_def = p_default_nz.expect("perc default emits");
    let p_imm = p_immed_nz.expect("perc immediate emits");
    println!(
        "P57b_LAUNCH_FRAMES vocal_default={v_def} vocal_immediate={v_imm} perc_default={p_def} perc_immediate={p_imm}"
    );
    assert!(v_def >= 2665 && v_imm <= 8);
    assert!(p_def >= 1499 && p_imm <= 8);

    // 2. Sensible gain & overlap scaling (`FREE_OVERLAP = 2.0`):
    //    Compare vocal (`overlap = 1.98`, `cloud_gain = 1.0`) vs dense high-overlap pad
    //    (`200 ms * 40 Hz = 8.0` overlap -> `cloud_gain = sqrt(2/8) = 0.50`).
    let dense_pad = GranularPresetSpec {
        name: "dense_pad_8x",
        grain_size_ms: 200.0,
        density_hz: 40.0,
        ..PRESET_VOCAL_CLOUD
    };
    let (v_rms, v_peak, _) = render_preset(PRESET_VOCAL_CLOUD, vocal_src.clone(), true, len);
    let (d_rms, d_peak, _) = render_preset(dense_pad, vocal_src.clone(), true, len);
    println!(
        "P57b_OVERLAP_GAIN vocal_2x=(rms={v_rms:.4}, peak={v_peak:.4}) dense_8x=(rms={d_rms:.4}, peak={d_peak:.4})"
    );
    // Constant-power scaling keeps dense 8x overlap headroom controlled (not 4x louder!).
    assert!(d_peak < v_peak * 2.5 && d_peak < 1.5);

    // 3. 450 ms tap crop-range implications:
    //    - Wide crop `[0.12, 0.88]` = 342 ms (16,416 frames) >= 110 ms grain (5,280 frames) => 0 full wraps/grain.
    //    - Narrow crop `[0.45, 0.51]` = 27 ms (1,296 frames) < 110 ms grain => > 4.07 full wraps/grain,
    //      inducing periodic wrap modulation (`48000 / 1296 = 37.04 Hz`).
    let wide_bounds = {
        let g = Granulator::new_source_only(SR, PRESET_VOCAL_CLOUD.to_params(), vocal_src.clone())
            .expect("wide");
        g.source_region_bounds().expect("wide bounds")
    };
    let narrow_spec = GranularPresetSpec {
        region_start: 0.45,
        region_end: 0.51,
        ..PRESET_VOCAL_CLOUD
    };
    let narrow_bounds = {
        let g = Granulator::new_source_only(SR, narrow_spec.to_params(), vocal_src.clone())
            .expect("narrow");
        g.source_region_bounds().expect("narrow bounds")
    };
    let wide_len = wide_bounds.1 - wide_bounds.0;
    let narrow_len = narrow_bounds.1 - narrow_bounds.0;
    let grain_frames = (PRESET_VOCAL_CLOUD.grain_size_ms * 0.001 * SR) as usize;
    assert!(
        wide_len > grain_frames,
        "wide 450ms crop avoids within-grain wrap"
    );
    assert!(
        grain_frames / narrow_len >= 4,
        "narrow 27ms crop wraps >=4x per 110ms grain (narrow_len={narrow_len}, grain={grain_frames})"
    );
    let (n_rms, n_peak, _) = render_preset(narrow_spec, vocal_src, true, len);
    assert!(n_rms > 0.01 && n_peak < 1.5);
}
