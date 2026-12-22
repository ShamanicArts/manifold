//! P96–99:
//! - `P96–97`: Renders the exact `P92` `MIDI 60 vel 96` pluck at `44.1 kHz` (`450 ms = 19,845`
//!   frames), integer pre-crops `[0.0, 0.90]` BEFORE resampling to `48 kHz`, feeds it to
//!   `Granulator` under an exact 3-beat `120 BPM` (`PPQ = 960`, `24,000` frames/beat) gate
//!   schedule (Beat 0 delayed first token -> Beat 1 `MIDI 60` -> Beat 2 Rest), and reports
//!   measured `L/R` peak & RMS per beat plus exact first/last above `1e-5`.
//! - `P98`: Quantifies exact expected energy loss when a scheduled note (`960..1440` ticks =
//!   `24,000..36,000` frames) lies outside or straddles a trimmed range (past `trim_end`,
//!   truncated at `trim_end`, or before `trim_start` with vs without pre-roll).
//! - `P99`: Verifies sustained `2.0 s` (`96,000`-frame) stereo bit-parity across prime
//!   `127`-frame vs `512`-frame blocks on combined `Pluck + Bow + Grains`.
//!
//! Pure upstream verification/test evidence: zero production/DSP/ABI/pin changes, synthetic
//! media only, zero audition claims.

use manifold_pack_spectral::granulator::{
    DEFAULT_MAX_SOURCE_FRAMES, DEFAULTS as GRAN_DEFAULTS, Granulator, GranulatorBehavior,
    SharedStereoSource,
};
use manifold_pack_synth::plucked_string::{DEFAULTS as STRING_DEFAULTS, PluckedString};

const SRC_SR: f32 = 44_100.0;
const HOST_SR: f32 = 48_000.0;
const KEY60_HZ: f32 = 261.625_56;
const VEL96: f32 = 96.0 / 127.0;
const BEAT_FRAMES_120BPM: usize = 24_000; // 960 ticks @ 120 BPM, 48 kHz

fn fnv1a_stereo(l: &[f32], r: &[f32]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for (&a, &b) in l.iter().zip(r.iter()) {
        for v in [a, b] {
            for byte in v.to_bits().to_le_bytes() {
                h ^= byte as u64;
                h = h.wrapping_mul(0x0000_0100_0000_01b3);
            }
        }
    }
    h
}

fn peak_and_rms(s: &[f32]) -> (f32, f32) {
    let mut peak = 0.0_f32;
    let mut sum_sq = 0.0_f64;
    for &v in s {
        assert!(v.is_finite());
        peak = peak.max(v.abs());
        sum_sq += (v as f64) * (v as f64);
    }
    (peak, (sum_sq / s.len().max(1) as f64).sqrt() as f32)
}

fn energy(l: &[f32], r: &[f32]) -> f64 {
    l.iter()
        .chain(r.iter())
        .map(|&v| (v as f64) * (v as f64))
        .sum()
}

/// Render the exact `P92` `MIDI 60 vel 96` pluck at `44.1 kHz` (`450 ms = 19,845` frames),
/// then integer pre-crop `[0.0, 0.90]` BEFORE resampling to `48 kHz` (`P53b`/`P61a`).
fn make_p92_pluck_450ms_precrop_48k() -> (SharedStereoSource, usize, usize) {
    let mut p = STRING_DEFAULTS;
    p[0] = KEY60_HZ;
    p[1] = 1.2;
    p[2] = 0.72;
    p[3] = 0.22;
    p[4] = 0.12;
    p[5] = 0.0;
    p[6] = 0.35;
    p[7] = 0.85;
    p[8] = 0.0;

    let frames_44k1 = 19_845usize; // exact 450 ms @ 44.1 kHz
    let mut ps = PluckedString::new(SRC_SR, p);
    ps.pluck(VEL96);
    let mut l = vec![0.0_f32; frames_44k1];
    let mut r = vec![0.0_f32; frames_44k1];
    ps.process_planar(None, None, [&mut l, &mut r]);

    // Integer pre-crop `[0.0, 0.90]` -> `17,861` frames @ 44.1 kHz BEFORE resampling to 48 kHz.
    let crop_end = ((0.90 * frames_44k1 as f32).round() as usize).min(frames_44k1);
    let mut interleaved = Vec::with_capacity(crop_end * 2);
    for i in 0..crop_end {
        interleaved.push(l[i]);
        interleaved.push(r[i]);
    }
    let shared = SharedStereoSource::from_interleaved(
        &interleaved,
        SRC_SR,
        HOST_SR,
        DEFAULT_MAX_SOURCE_FRAMES,
    )
    .expect("valid resampled pluck source");
    let resampled = shared.frames();
    (shared, crop_end, resampled)
}

#[test]
fn p96_p97_resampled_pluck_cropped_grains_gate_schedule_lr_peak_rms() {
    let (src, crop_44k1, resamp_48k) = make_p92_pluck_450ms_precrop_48k();
    assert_eq!(crop_44k1, 17_861);

    // Exact 3-beat gate schedule @ 120 BPM, PPQ=960, 48 kHz (24,000 frames/beat, 72,000 total):
    // - Beat 0 (`ticks 0..960`, `frames 0..24,000`): Delayed first token (`MIDI 60`, `pitch=0`,
    //   `density=32 Hz`, historical default delayed onset -> first spawn @ sample 1,499).
    // - Beat 1 (`ticks 960..1920`, `frames 24,000..48,000`): Second `MIDI 60` token (`position`
    //   steps `0.15 -> 0.35`, sustained cloud).
    // - Beat 2 (`ticks 1920..2880`, `frames 48,000..72,000`): Rest (`wetMix -> 0.0` smooth
    //   release at frame `48,000`, settling `< 1e-5` cleanly before frame `54,000`).
    let mut gp = GRAN_DEFAULTS;
    gp[0] = 64.0; // grainSize ms
    gp[1] = 32.0; // density Hz
    gp[2] = 0.15; // position Beat 0
    gp[3] = 0.0; // MIDI 60 root
    gp[4] = 0.14; // spray
    gp[5] = 1.0; // wetMix active
    gp[7] = 0.0; // default Hann
    gp[8] = 1.0; // Source mode
    gp[9] = 0.0; // pre-cropped
    gp[10] = 1.0;

    let mut gran = Granulator::new_source_only(HOST_SR, gp, src)
        .expect("gran")
        .with_behavior(GranulatorBehavior {
            reset_seed: Some(12345),
            immediate_first_grain: false,
        });

    let total = BEAT_FRAMES_120BPM * 3; // 72,000 frames = 1.5 s
    let z = [0.0_f32; 256];
    let mut ol = vec![0.0_f32; total];
    let mut or = vec![0.0_f32; total];
    let mut pos = 0usize;

    while pos < total {
        let mut step = 256usize.min(total - pos);
        for &ev in &[BEAT_FRAMES_120BPM, BEAT_FRAMES_120BPM * 2] {
            if ev > pos && ev < pos + step {
                step = ev - pos;
            }
        }
        if pos == BEAT_FRAMES_120BPM {
            assert!(gran.set_parameter(2, 0.35)); // Beat 1 MIDI 60 token
        } else if pos == BEAT_FRAMES_120BPM * 2 {
            assert!(gran.set_parameter(5, 0.0)); // Beat 2 Rest (smooth 10 ms release)
        }
        gran.process_planar(
            [&z[..step], &z[..step]],
            [&mut ol[pos..pos + step], &mut or[pos..pos + step]],
        );
        pos += step;
    }

    let first_l = (0..total).find(|&i| ol[i].abs() > 1e-5).unwrap();
    let first_r = (0..total).find(|&i| or[i].abs() > 1e-5).unwrap();
    let last_l = (0..total).rev().find(|&i| ol[i].abs() > 1e-5).unwrap();
    let last_r = (0..total).rev().find(|&i| or[i].abs() > 1e-5).unwrap();
    let (b0_lp, b0_lr) = peak_and_rms(&ol[..BEAT_FRAMES_120BPM]);
    let (b0_rp, b0_rr) = peak_and_rms(&or[..BEAT_FRAMES_120BPM]);
    let (b1_lp, b1_lr) = peak_and_rms(&ol[BEAT_FRAMES_120BPM..BEAT_FRAMES_120BPM * 2]);
    let (b1_rp, b1_rr) = peak_and_rms(&or[BEAT_FRAMES_120BPM..BEAT_FRAMES_120BPM * 2]);
    let (b2_tail_lp, b2_tail_lr) = peak_and_rms(&ol[BEAT_FRAMES_120BPM * 2 + 6_000..]);
    let (b2_tail_rp, b2_tail_rr) = peak_and_rms(&or[BEAT_FRAMES_120BPM * 2 + 6_000..]);
    let hash = fnv1a_stereo(&ol, &or);

    println!(
        "P96_97_GRAINS crop44k1={crop_44k1} resamp48k={resamp_48k} hash={hash:#018x} first_1e5=(L={first_l}, R={first_r}) last_1e5=(L={last_l}, R={last_r})"
    );
    println!(
        "P96_97_BEATS beat0_L=({b0_lp:.4}, {b0_lr:.4}) beat0_R=({b0_rp:.4}, {b0_rr:.4}) beat1_L=({b1_lp:.4}, {b1_lr:.4}) beat1_R=({b1_rp:.4}, {b1_rr:.4}) beat2_rest_tail_L=({b2_tail_lp:.2e}, {b2_tail_lr:.2e}) beat2_rest_tail_R=({b2_tail_rp:.2e}, {b2_tail_rr:.2e})"
    );

    assert!((1499..=1560).contains(&first_l) && (1499..=1560).contains(&first_r));
    assert!(b0_lr > 0.02 && b0_rr > 0.015 && b1_lr > 0.01 && b1_rr > 0.008);
    assert!(b2_tail_lp < 1e-5 && b2_tail_rp < 1e-5);
}

#[test]
fn p98_expected_energy_loss_when_note_outside_or_straddling_trimmed_range() {
    // Reference note: `MIDI 60 vel 96` @ `frame 24,000..36,000` (inside `0..96,000` full render).
    let mut p = STRING_DEFAULTS;
    p[0] = KEY60_HZ;
    p[1] = 1.2;
    p[2] = 0.72;
    p[5] = 0.0;
    p[7] = 0.85;

    let render_trimmed =
        |trim_start: usize, trim_end: usize, preroll: bool| -> (Vec<f32>, Vec<f32>) {
            let mut ps = PluckedString::new(HOST_SR, p);
            let note_start = 24_000usize;
            if preroll && trim_start > 0 {
                let mut pl = vec![0.0_f32; trim_start];
                let mut pr = vec![0.0_f32; trim_start];
                if note_start < trim_start {
                    ps.process_planar(None, None, [&mut pl[..note_start], &mut pr[..note_start]]);
                    ps.pluck(VEL96);
                    ps.process_planar(None, None, [&mut pl[note_start..], &mut pr[note_start..]]);
                } else {
                    ps.process_planar(None, None, [&mut pl, &mut pr]);
                }
            }
            let len = trim_end - trim_start;
            let mut l = vec![0.0_f32; len];
            let mut r = vec![0.0_f32; len];
            if note_start >= trim_start && note_start < trim_end {
                let rel = note_start - trim_start;
                ps.process_planar(None, None, [&mut l[..rel], &mut r[..rel]]);
                ps.pluck(VEL96);
                ps.process_planar(None, None, [&mut l[rel..], &mut r[rel..]]);
            } else {
                ps.process_planar(None, None, [&mut l, &mut r]);
            }
            (l, r)
        };

    let (full_l, full_r) = render_trimmed(0, 96_000, false);
    let e_full = energy(&full_l, &full_r);

    // Case A: Scheduled note starts AT/AFTER `trim_end` (`[0, 24_000)`) -> 100% energy loss!
    let (a_l, a_r) = render_trimmed(0, 24_000, false);
    let e_after_end = energy(&a_l, &a_r);

    // Case B: Note straddles `trim_end` (`[24_000, 30_000)` = 125 ms) -> tail energy truncated!
    let (b_l, b_r) = render_trimmed(24_000, 30_000, false);
    let e_straddle = energy(&b_l, &b_r);
    let straddle_loss_pct = (1.0 - e_straddle / e_full) * 100.0;

    // Case C: Note starts BEFORE `trim_start` (`[36_000, 96_000)`):
    // - Without pre-roll: 100% energy loss (exact `0.0`, identical to empty clip!).
    // - With pre-roll: retains decaying tail (`> 0`), loses initial attack energy.
    let (c_no_l, c_no_r) = render_trimmed(36_000, 96_000, false);
    let (c_pre_l, c_pre_r) = render_trimmed(36_000, 96_000, true);
    let e_before_no_preroll = energy(&c_no_l, &c_no_r);
    let e_before_preroll = energy(&c_pre_l, &c_pre_r);
    let preroll_retain_pct = (e_before_preroll / e_full) * 100.0;

    println!(
        "P98_TRIM_LOSS full_energy={e_full:.4} after_trim_end={e_after_end:.1e} (100% loss) straddle_125ms_loss={straddle_loss_pct:.2}% before_trim_no_preroll={e_before_no_preroll:.1e} (100% loss) before_trim_with_preroll_retain={preroll_retain_pct:.2}%"
    );
    assert_eq!(e_after_end, 0.0);
    assert_eq!(e_before_no_preroll, 0.0);
    assert!(straddle_loss_pct > 5.0 && straddle_loss_pct < 95.0);
    assert!(preroll_retain_pct > 1.0 && preroll_retain_pct < 90.0);
}

#[test]
fn p99_sustained_stereo_parity_across_prime_127_and_512_blocks() {
    let (src, _, _) = make_p92_pluck_450ms_precrop_48k();
    let total = 96_000usize; // 2.0 s sustained combined stereo render

    let render_block = |block: usize| -> (Vec<f32>, Vec<f32>) {
        let mut p_plk = STRING_DEFAULTS;
        p_plk[0] = KEY60_HZ;
        p_plk[1] = 1.2;
        p_plk[2] = 0.72;
        p_plk[5] = 0.0;
        p_plk[7] = 0.85;

        let mut p_bow = STRING_DEFAULTS;
        p_bow[0] = 220.0;
        p_bow[1] = 2.4;
        p_bow[2] = 0.58;
        p_bow[5] = 0.0;
        p_bow[7] = 0.82;

        let mut gp = GRAN_DEFAULTS;
        gp[0] = 64.0;
        gp[1] = 32.0;
        gp[2] = 0.15;
        gp[4] = 0.14;
        gp[5] = 1.0;
        gp[7] = 0.0;
        gp[8] = 1.0;
        gp[9] = 0.0;
        gp[10] = 1.0;

        let mut plk = PluckedString::new(HOST_SR, p_plk);
        let mut bow = PluckedString::new(HOST_SR, p_bow);
        let mut gran = Granulator::new_source_only(HOST_SR, gp, src.clone())
            .expect("gran")
            .with_behavior(GranulatorBehavior {
                reset_seed: Some(12345),
                immediate_first_grain: false,
            });

        let events = [0usize, 12_000, 24_000, 36_000, 48_000, 72_000];
        let mut ml = vec![0.0_f32; total];
        let mut mr = vec![0.0_f32; total];
        let z = vec![0.0_f32; block];
        let mut pl = vec![0.0_f32; block];
        let mut pr = vec![0.0_f32; block];
        let mut bl = vec![0.0_f32; block];
        let mut br = vec![0.0_f32; block];
        let mut gl = vec![0.0_f32; block];
        let mut gr = vec![0.0_f32; block];
        let mut pos = 0usize;

        while pos < total {
            let mut step = block.min(total - pos);
            for &ev in &events {
                if ev > pos && ev < pos + step {
                    step = ev - pos;
                }
            }
            match pos {
                0 => plk.pluck(VEL96),
                12_000 => assert!(bow.set_parameter(5, 0.46)),
                24_000 => assert!(gran.set_parameter(2, 0.35)),
                36_000 => assert!(bow.set_parameter(5, 0.0)),
                48_000 => {
                    assert!(plk.set_parameter(0, 329.63));
                    plk.pluck(0.85);
                }
                72_000 => assert!(gran.set_parameter(5, 0.0)),
                _ => {}
            }
            plk.process_planar(None, None, [&mut pl[..step], &mut pr[..step]]);
            bow.process_planar(None, None, [&mut bl[..step], &mut br[..step]]);
            gran.process_planar([&z[..step], &z[..step]], [&mut gl[..step], &mut gr[..step]]);
            for i in 0..step {
                ml[pos + i] = pl[i] * 0.45 + bl[i] * 0.45 + gl[i] * 0.45;
                mr[pos + i] = pr[i] * 0.45 + br[i] * 0.45 + gr[i] * 0.45;
            }
            pos += step;
        }
        (ml, mr)
    };

    let (l127, r127) = render_block(127);
    let (l512, r512) = render_block(512);
    let h127 = fnv1a_stereo(&l127, &r127);
    let h512 = fnv1a_stereo(&l512, &r512);
    let max_diff = l127
        .iter()
        .chain(&r127)
        .zip(l512.iter().chain(&r512))
        .fold(0.0_f32, |acc, (&a, &b)| acc.max((a - b).abs()));

    println!(
        "P99_PARITY_127_512 hash_127={h127:#018x} hash_512={h512:#018x} max_abs_diff={max_diff:.1e}"
    );
    assert_eq!(h127, h512);
    assert_eq!(max_diff, 0.0);
}
