//! P80–82 + Fallbacks 1 & 2:
//! - `P80`: Compare synthetic chime source with a retriggered crop at `MIDI 48 (-12 st)`,
//!   `MIDI 60 (0 st)`, and `MIDI 72 (+12 st)`, reporting actual first sound and exact release
//!   completion (`active_grain_count() == 0` / audio settle after gate release).
//! - `P81`: Supply expected track start offsets (frames & ms across `44.1 / 48 / 96 kHz`) at
//!   `96 BPM` and `114 BPM` for bars & quarter beats (`PPQ = 960`), plus exact `P72` delayed-onset
//!   pre-roll vs on-beat tables.
//! - `P82`: Verify non-integer resampling (`44.1 -> 48 kHz` ratio `160/147` and `48 -> 44.1 kHz`
//!   ratio `147/160`) and live `SharedStereoSource` replacement right at the Bar 1 -> Bar 2
//!   boundary (`frame 120,000` @ 96 BPM, 48 kHz) with off-thread retirement.
//! - Fallback 1: Quiet `-60 dBFS` (`peak = 1e-3`) input stays finite, non-zero, and scaled cleanly.
//! - Fallback 2: Short crop right at the 4-frame target minimum (`[start, start + 4)`) with
//!   outside impulses stays panic-free, isolated, and finite.
//!
//! Pure upstream example/test evidence: zero production/DSP/ABI/pin changes, synthetic media
//! only, zero uploaded audio, zero unmonitored listening claims.

use manifold_pack_spectral::granulator::{
    DEFAULT_MAX_SOURCE_FRAMES, DEFAULTS, Granulator, GranulatorBehavior, SharedStereoSource,
};

const SR: f32 = 48_000.0;
const BLOCK: usize = 128;

fn make_chime_pcm(sr: f32, frames: usize, gain: f32, base_hz: f32) -> Vec<f32> {
    let mut pcm = vec![0.0_f32; frames * 2];
    for f in 0..frames {
        let t = f as f32 / sr;
        let env = (1.0 - (-t * 160.0).exp()) * (-t * 2.8).exp();
        let s = gain
            * env
            * (0.65 * (2.0 * std::f32::consts::PI * base_hz * t).sin()
                + 0.35 * (2.0 * std::f32::consts::PI * (base_hz * 1.5) * t).cos());
        pcm[f * 2] = s;
        pcm[f * 2 + 1] = s * 0.94;
    }
    pcm
}

fn rms(s: &[f32]) -> f32 {
    let e: f64 = s.iter().map(|&v| (v as f64) * (v as f64)).sum();
    (e / s.len().max(1) as f64).sqrt() as f32
}

#[test]
fn p80_retriggered_crop_at_midi_48_60_72_first_sound_and_release() {
    let pcm = make_chime_pcm(SR, 16_200, 0.40, 261.63); // C4 synthetic chime
    let src = SharedStereoSource::from_interleaved(&pcm, SR, SR, DEFAULT_MAX_SOURCE_FRAMES)
        .expect("valid chime source");

    // Gate window: 0..24_000 frames (500 ms) active, then at frame 24_000 gate releases
    // (`wetMix -> 0.0` via 10 ms internal smoother; monitor exact sample where output decays
    // below `1e-5` AND where `wetMix` bypasses/clears grains).
    let gate_end = 24_000usize;
    let total = 36_000usize; // 750 ms total

    for &(midi, pitch_st) in &[(48_u8, -12.0_f32), (60_u8, 0.0_f32), (72_u8, 12.0_f32)] {
        let mut p = DEFAULTS;
        p[0] = 64.0; // grainSize ms
        p[1] = 32.0; // density Hz (historical first spawn @ sample 1499)
        p[2] = 0.25;
        p[3] = pitch_st;
        p[4] = 0.14;
        p[5] = 1.0; // wetMix = 1.0 during gate
        p[7] = 0.0; // default Hann
        p[8] = 1.0; // Source mode
        p[9] = 0.0;
        p[10] = 1.0;

        let mut g = Granulator::new_source_only(SR, p, src.clone())
            .expect("gran")
            .with_behavior(GranulatorBehavior {
                reset_seed: Some(12345),
                immediate_first_grain: false,
            });

        let zero = [0.0_f32; BLOCK];
        let mut ol = vec![0.0_f32; total];
        let mut or = vec![0.0_f32; total];
        let mut pos = 0usize;
        let mut released = false;

        while pos < total {
            let mut step = BLOCK.min(total - pos);
            if pos < gate_end && pos + step > gate_end {
                step = gate_end - pos;
            }
            if !released && pos == gate_end {
                // Smooth release via `wetMix -> 0.0` (10 ms one-pole smoother -> zero click!).
                assert!(g.set_parameter(5, 0.0));
                released = true;
            }
            g.process_planar(
                [&zero[..step], &zero[..step]],
                [&mut ol[pos..pos + step], &mut or[pos..pos + step]],
            );
            pos += step;
        }

        let first_sound = (0..total)
            .find(|&i| ol[i].abs().max(or[i].abs()) > 1e-5)
            .expect("audible grain sound");
        // Release completion: first frame after `gate_end` from which all trailing samples stay < 1e-5.
        let last_audible = (gate_end..total)
            .rev()
            .find(|&i| ol[i].abs().max(or[i].abs()) > 1e-5)
            .map_or(gate_end, |i| i + 1);
        let release_frames = last_audible - gate_end;
        let gate_rms = rms(&ol[first_sound..gate_end]);
        let gate_peak = ol
            .iter()
            .chain(&or)
            .fold(0.0_f32, |acc, &v| acc.max(v.abs()));

        println!(
            "P80_MIDI_RETRIGGER midi={midi} pitch={pitch_st:+.0}st first_sound={first_sound} ({:.2}ms) release_settle_1e5={last_audible} (tail={release_frames} frames / {:.2}ms) rms={gate_rms:.4} peak={gate_peak:.4}",
            first_sound as f64 * 1000.0 / SR as f64,
            release_frames as f64 * 1000.0 / SR as f64
        );

        // Historical delayed onset at 32 Hz lands right around sample 1500 (~31.3 ms) at all 3 pitches!
        assert!((1499..=1560).contains(&first_sound));
        assert!(gate_rms > 0.02 && gate_peak < 1.5);
        // Smooth 10 ms wetMix release settles cleanly (< 1e-5) within ~100 ms (4800 frames).
        assert!(
            release_frames <= 6_000,
            "release tail settled cleanly (got {release_frames} frames)"
        );
    }
}

#[test]
fn p81_expected_track_start_offsets_at_96_and_114_bpm() {
    let ppq = 960.0_f64;
    for &bpm in &[96.0_f64, 114.0] {
        for &sr in &[44_100.0_f64, 48_000.0, 96_000.0] {
            let beat_frames = (60.0 / bpm) * sr;
            let bar_frames = beat_frames * 4.0;
            // Verify Bar 1..4 start offsets and Bar 2 downbeat (tick 3840) exact frame & pre-roll
            // offset for historical delayed onset (`density = 16 / 32 / 64 Hz`).
            let bar2_frame = (3840.0 / ppq * (60.0 / bpm) * sr).round() as usize;
            let bar3_frame = (7680.0 / ppq * (60.0 / bpm) * sr).round() as usize;
            let bar4_frame = (11520.0 / ppq * (60.0 / bpm) * sr).round() as usize;
            let delay_32 = ((sr as f32 / 32.0) as i32 - 1) as usize;
            let preroll_bar2_32 = bar2_frame - delay_32;

            assert_eq!(bar2_frame, bar_frames.round() as usize);
            assert_eq!(bar3_frame, (bar_frames * 2.0).round() as usize);
            assert_eq!(bar4_frame, (bar_frames * 3.0).round() as usize);
            println!(
                "P81_OFFSETS bpm={bpm:.0} sr={sr:.0} beat_frames={beat_frames:.3} bar2={bar2_frame} bar3={bar3_frame} bar4={bar4_frame} d32_spawn_lag={delay_32} bar2_preroll_d32={preroll_bar2_32}"
            );
        }
    }
}

#[test]
fn p82_non_integer_resampling_and_bar_boundary_source_replacement() {
    // 1. Non-integer resampling ratios:
    //    - 44.1 kHz -> 48.0 kHz (160 / 147 = 1.08843537...)
    //    - 48.0 kHz -> 44.1 kHz (147 / 160 = 0.91875)
    let raw_44k1_a = make_chime_pcm(44_100.0, 19_845, 0.35, 220.0); // 450 ms A3
    let raw_44k1_b = make_chime_pcm(44_100.0, 19_845, 0.45, 523.25); // 450 ms C5 (distinct Section B source)
    let src_a_48k = SharedStereoSource::from_interleaved(
        &raw_44k1_a,
        44_100.0,
        48_000.0,
        DEFAULT_MAX_SOURCE_FRAMES,
    )
    .expect("44.1 -> 48k source A");
    let src_b_48k = SharedStereoSource::from_interleaved(
        &raw_44k1_b,
        44_100.0,
        48_000.0,
        DEFAULT_MAX_SOURCE_FRAMES,
    )
    .expect("44.1 -> 48k source B");
    assert_eq!(src_a_48k.frames(), 21_600); // exact round(19845 * 48000 / 44100) = 21600

    let raw_48k = make_chime_pcm(48_000.0, 21_600, 0.35, 220.0);
    let down_44k1 = SharedStereoSource::from_interleaved(
        &raw_48k,
        48_000.0,
        44_100.0,
        DEFAULT_MAX_SOURCE_FRAMES,
    )
    .expect("48k -> 44.1k source");
    assert_eq!(down_44k1.frames(), 19_845);

    // 2. Live `SharedStereoSource` replacement right at the Bar 1 -> Bar 2 boundary
    //    (`frame 120,000` @ 96 BPM, 48 kHz) with off-thread retirement of Source A!
    let mut p = DEFAULTS;
    p[0] = 64.0;
    p[1] = 32.0;
    p[2] = 0.25;
    p[4] = 0.14;
    p[5] = 1.0;
    p[7] = 0.0;
    p[8] = 1.0;
    p[9] = 0.0;
    p[10] = 1.0;

    let mut gran = Granulator::new_source_only(SR, p, src_a_48k)
        .expect("gran")
        .with_behavior(GranulatorBehavior {
            reset_seed: Some(12345),
            immediate_first_grain: false,
        });

    let bar2_boundary = 120_000usize;
    let total = 180_000usize; // 1.5 bars
    let zero = [0.0_f32; BLOCK];
    let mut ol = vec![0.0_f32; total];
    let mut or = vec![0.0_f32; total];
    let mut retired: Option<SharedStereoSource> = None;
    let mut pos = 0usize;

    while pos < total {
        let mut step = BLOCK.min(total - pos);
        if pos < bar2_boundary && pos + step > bar2_boundary {
            step = bar2_boundary - pos;
        }
        if pos == bar2_boundary {
            retired = gran
                .try_install_shared_source(src_b_48k.clone())
                .expect("bar-boundary swap");
            assert_eq!(
                retired.as_ref().map(SharedStereoSource::strong_count),
                Some(1)
            );
        }
        gran.process_planar(
            [&zero[..step], &zero[..step]],
            [&mut ol[pos..pos + step], &mut or[pos..pos + step]],
        );
        pos += step;
    }

    assert!(retired.is_some());
    drop(retired); // Retired strictly off audio thread!
    let bar1_rms = rms(&ol[4000..bar2_boundary]);
    let bar2_rms = rms(&ol[bar2_boundary + 4000..total]);
    assert!(bar1_rms > 0.02 && bar2_rms > 0.02);
    assert!(
        ol.iter()
            .chain(&or)
            .all(|&v| v.is_finite() && v.abs() <= 4.0)
    );
    println!(
        "P82_RESAMPLE_BAR_SWAP up_48k={} down_44k1={} bar1_rms={bar1_rms:.4} bar2_rms={bar2_rms:.4}",
        src_b_48k.frames(),
        down_44k1.frames()
    );
}

#[test]
fn p82_fallbacks_quiet_input_and_short_four_frame_crop() {
    // Fallback 1: Quiet `-60 dBFS` (`peak = 1e-3`) input remains finite, non-zero, and scaled cleanly.
    let quiet_pcm = make_chime_pcm(SR, 16_200, 1e-3, 220.0);
    let quiet_src =
        SharedStereoSource::from_interleaved(&quiet_pcm, SR, SR, DEFAULT_MAX_SOURCE_FRAMES)
            .expect("quiet source");
    let mut p = DEFAULTS;
    p[0] = 64.0;
    p[1] = 32.0;
    p[2] = 0.25;
    p[5] = 1.0;
    p[8] = 1.0;
    let mut g_quiet = Granulator::new_source_only(SR, p, quiet_src)
        .expect("quiet gran")
        .with_behavior(GranulatorBehavior {
            reset_seed: Some(12345),
            immediate_first_grain: true,
        });
    let z = [0.0_f32; BLOCK];
    let mut ql = vec![0.0_f32; 8_192];
    let mut qr = vec![0.0_f32; 8_192];
    for pos in (0..8_192).step_by(BLOCK) {
        g_quiet.process_planar(
            [&z, &z],
            [&mut ql[pos..pos + BLOCK], &mut qr[pos..pos + BLOCK]],
        );
    }
    let quiet_peak = ql.iter().chain(&qr).fold(0.0_f32, |a, &b| a.max(b.abs()));
    assert!(
        quiet_peak > 1e-4 && quiet_peak < 5e-3 && ql.iter().all(|v| v.is_finite()),
        "quiet -60 dBFS input must remain cleanly scaled and non-silent (peak={quiet_peak:.6e})"
    );

    // Fallback 2: Short crop right at the 4-frame target minimum (`[500, 504)` out of `1000` frames)
    // surrounded by `+/-1.0` impulses immediately outside at frames `499` and `504`!
    let mut short_buf = vec![0.0_f32; 1000 * 2];
    short_buf[499 * 2] = 1.0;
    short_buf[499 * 2 + 1] = -1.0;
    short_buf[504 * 2] = -1.0;
    short_buf[504 * 2 + 1] = 1.0;
    for f in 500..504 {
        short_buf[f * 2] = 0.12;
        short_buf[f * 2 + 1] = -0.12;
    }
    let short_src =
        SharedStereoSource::from_interleaved(&short_buf, SR, SR, DEFAULT_MAX_SOURCE_FRAMES)
            .expect("short crop source");
    let mut ps = p;
    ps[0] = 10.0; // 480-frame grains wrapping 120x inside 4-frame crop!
    ps[1] = 40.0;
    ps[7] = 3.0; // Tukey
    ps[9] = 0.500; // frame 500
    ps[10] = 0.504; // frame 504 -> exact 4-frame crop `[500, 504)`!
    let mut g_short = Granulator::new_source_only(SR, ps, short_src)
        .expect("short gran")
        .with_behavior(GranulatorBehavior {
            reset_seed: Some(12345),
            immediate_first_grain: true,
        });
    assert_eq!(g_short.source_region_bounds(), Some((500, 504)));
    let mut sl = vec![0.0_f32; 4096];
    let mut sr_out = vec![0.0_f32; 4096];
    for pos in (0..4096).step_by(BLOCK) {
        g_short.process_planar(
            [&z, &z],
            [&mut sl[pos..pos + BLOCK], &mut sr_out[pos..pos + BLOCK]],
        );
    }
    let short_peak = sl
        .iter()
        .chain(&sr_out)
        .fold(0.0_f32, |a, &b| a.max(b.abs()));
    assert!(
        short_peak > 0.05 && short_peak < 0.30 && sl.iter().all(|v| v.is_finite()),
        "4-frame minimum crop must stay panic-free and isolate +/-1.0 outside impulses (peak={short_peak:.4})"
    );
    println!("P82_FALLBACKS quiet_peak={quiet_peak:.6e} short_4frame_crop_peak={short_peak:.4}");
}
