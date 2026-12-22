//! P70–71: Playable quarter-gate granular reply using ONLY Studio's 5 controls (`grainSize`
//! `1..=500 ms`, `density` `4..=100 Hz`, `position`, `spray`, `pitch` `-24..=+24 st`) with
//! default Hann window and NO pre-roll (`GranulatorBehavior::default()`), contrasted directly
//! with existing opt-in `GranulatorBehavior { immediate_first_grain: true }`.
//!
//! Pure upstream example/test evidence: zero production/DSP/ABI/pin changes, synthetic media
//! only, zero uploaded audio, zero unmonitored listening claims.

use manifold_pack_spectral::granulator::{
    DEFAULT_MAX_SOURCE_FRAMES, DEFAULTS, Granulator, GranulatorBehavior, SharedStereoSource,
};

const SR: f32 = 48_000.0;
const BLOCK: usize = 128;
const QUARTER_FRAMES_96BPM: usize = 30_000; // 625 ms @ 96 BPM

#[derive(Clone, Copy, Debug)]
struct StudioFiveControls {
    grain_size_ms: f32, // [1.0, 500.0]
    density_hz: f32,    // [4.0, 100.0]
    position: f32,      // [0.0, 1.0]
    pitch_st: f32,      // [-24.0, 24.0]
    spray: f32,         // [0.0, 1.0]
}

impl StudioFiveControls {
    fn to_params(self) -> [f32; 11] {
        assert!((1.0..=500.0).contains(&self.grain_size_ms));
        assert!((4.0..=100.0).contains(&self.density_hz));
        assert!((0.0..=1.0).contains(&self.position));
        assert!((-24.0..=24.0).contains(&self.pitch_st));
        assert!((0.0..=1.0).contains(&self.spray));
        let mut p = DEFAULTS;
        p[0] = self.grain_size_ms;
        p[1] = self.density_hz;
        p[2] = self.position;
        p[3] = self.pitch_st;
        p[4] = self.spray;
        p[5] = 1.0; // wetMix
        p[6] = 0.0; // freeze off
        p[7] = 0.0; // default Hann
        p[8] = 1.0; // Source mode
        p[9] = 0.0; // pre-cropped
        p[10] = 1.0;
        p
    }
}

fn make_synthetic_chime_tap() -> SharedStereoSource {
    let frames = 16_200usize; // 337.5 ms pre-cropped chime @ 48 kHz
    let mut pcm = vec![0.0_f32; frames * 2];
    for f in 0..frames {
        let t = f as f32 / SR;
        let env = (1.0 - (-t * 160.0).exp()) * (-t * 3.0).exp();
        let s = 0.28 * (2.0 * std::f32::consts::PI * 293.66 * t).sin()
            + 0.16 * (2.0 * std::f32::consts::PI * 440.0 * t).sin();
        pcm[f * 2] = s * env;
        pcm[f * 2 + 1] = s * env * 0.95;
    }
    SharedStereoSource::from_interleaved(&pcm, SR, SR, DEFAULT_MAX_SOURCE_FRAMES)
        .expect("valid chime tap")
}

struct GateMetrics {
    first_audible_frame: usize,
    first_50ms_rms: f32,
    quarter_rms: f32,
    quarter_peak: f32,
}

fn render_quarter_gate(
    source: SharedStereoSource,
    ctrl: StudioFiveControls,
    immediate_first_grain: bool,
) -> GateMetrics {
    let mut g = Granulator::new_source_only(SR, ctrl.to_params(), source)
        .expect("gran")
        .with_behavior(GranulatorBehavior {
            reset_seed: Some(12345),
            immediate_first_grain,
        });
    let zero = [0.0_f32; BLOCK];
    let mut ol = vec![0.0_f32; QUARTER_FRAMES_96BPM];
    let mut or = vec![0.0_f32; QUARTER_FRAMES_96BPM];
    let mut pos = 0usize;
    while pos < QUARTER_FRAMES_96BPM {
        let step = BLOCK.min(QUARTER_FRAMES_96BPM - pos);
        g.process_planar(
            [&zero[..step], &zero[..step]],
            [&mut ol[pos..pos + step], &mut or[pos..pos + step]],
        );
        pos += step;
    }

    let first_audible_frame = (0..QUARTER_FRAMES_96BPM)
        .find(|&i| ol[i].abs().max(or[i].abs()) > 1e-5)
        .expect("audible gate reply");
    let rms_of = |slice_l: &[f32], slice_r: &[f32]| -> f32 {
        let sum: f64 = slice_l
            .iter()
            .zip(slice_r)
            .map(|(&a, &b)| (a as f64) * (a as f64) + (b as f64) * (b as f64))
            .sum();
        (sum / (2.0 * slice_l.len().max(1) as f64)).sqrt() as f32
    };
    let w50 = 2_400usize; // first 50 ms @ 48 kHz
    let first_50ms_rms = rms_of(&ol[..w50], &or[..w50]);
    let quarter_rms = rms_of(&ol, &or);
    let quarter_peak = ol
        .iter()
        .chain(&or)
        .fold(0.0_f32, |acc, &v| acc.max(v.abs()));

    GateMetrics {
        first_audible_frame,
        first_50ms_rms,
        quarter_rms,
        quarter_peak,
    }
}

#[test]
fn p70_p71_playable_five_control_quarter_gate_vs_optin_immediate_first_grain() {
    let source = make_synthetic_chime_tap();

    // P70: Playable 5-control quarter-gate replies with NO pre-roll (historical delayed onset).
    // - Moderate pocket (`density = 32 Hz`, `grainSize = 62 ms`, `overlap = 1.98`): onset = 31.25 ms.
    // - Tight live pocket (`density = 64 Hz`, `grainSize = 36 ms`, `overlap = 2.30`): onset = 15.63 ms.
    let pocket_32 = StudioFiveControls {
        grain_size_ms: 62.0,
        density_hz: 32.0,
        position: 0.25,
        pitch_st: 12.0,
        spray: 0.14,
    };
    let tight_64 = StudioFiveControls {
        grain_size_ms: 36.0,
        density_hz: 64.0,
        position: 0.25,
        pitch_st: 12.0,
        spray: 0.14,
    };

    // P70 (historical default, no pre-roll) vs P71 (opt-in `immediate_first_grain: true`).
    let m32_def = render_quarter_gate(source.clone(), pocket_32, false);
    let m32_imm = render_quarter_gate(source.clone(), pocket_32, true);
    let m64_def = render_quarter_gate(source.clone(), tight_64, false);
    let m64_imm = render_quarter_gate(source, tight_64, true);

    println!(
        "P70_71_QUARTER_GATE d32_default=(first={} / {:.2}ms, rms50ms={:.4}, qrms={:.4}, peak={:.4}) d32_optin=(first={} / {:.2}ms, rms50ms={:.4}, qrms={:.4}, peak={:.4})",
        m32_def.first_audible_frame,
        m32_def.first_audible_frame as f64 * 1000.0 / SR as f64,
        m32_def.first_50ms_rms,
        m32_def.quarter_rms,
        m32_def.quarter_peak,
        m32_imm.first_audible_frame,
        m32_imm.first_audible_frame as f64 * 1000.0 / SR as f64,
        m32_imm.first_50ms_rms,
        m32_imm.quarter_rms,
        m32_imm.quarter_peak
    );
    println!(
        "P70_71_TIGHT_64HZ   d64_default=(first={} / {:.2}ms, rms50ms={:.4}, qrms={:.4}, peak={:.4}) d64_optin=(first={} / {:.2}ms, rms50ms={:.4}, qrms={:.4}, peak={:.4})",
        m64_def.first_audible_frame,
        m64_def.first_audible_frame as f64 * 1000.0 / SR as f64,
        m64_def.first_50ms_rms,
        m64_def.quarter_rms,
        m64_def.quarter_peak,
        m64_imm.first_audible_frame,
        m64_imm.first_audible_frame as f64 * 1000.0 / SR as f64,
        m64_imm.first_50ms_rms,
        m64_imm.quarter_rms,
        m64_imm.quarter_peak
    );

    // P70: Historical delayed onset scales inversely with density (`~1500` frames @ 32 Hz,
    // `~750` frames @ 64 Hz), giving a playable ~16 ms live attack at 64 Hz using ONLY 5 controls.
    assert!((1500..=1560).contains(&m32_def.first_audible_frame));
    assert!((750..=810).contains(&m64_def.first_audible_frame));

    // P71: Opt-in `immediate_first_grain: true` eliminates the density-coupled wait completely
    // (launching within first ~35 samples of Hann ramp-in) and increases first-50ms attack RMS!
    assert!(m32_imm.first_audible_frame <= 64);
    assert!(m64_imm.first_audible_frame <= 64);
    assert!(m32_imm.first_50ms_rms > m32_def.first_50ms_rms * 1.4);
    assert!(m64_imm.first_50ms_rms > m64_def.first_50ms_rms * 1.15);
    assert!(m32_def.quarter_peak < 1.5 && m64_def.quarter_peak < 1.5);
}
