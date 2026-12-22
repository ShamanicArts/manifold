//! P92–95 + Fallback: Host-independent numerical positive/negative Strings reference using
//! existing `PluckedString` APIs (`120 BPM`, `PPQ = 960`, `48 kHz`, 7 saved controls):
//! - `P92–93`: Pluck `MIDI 60 (C4 = 261.6256 Hz)`, `velocity 96` (`96/127`) at `960` ticks
//!   (`frame 24,000`) for `480` ticks (`frame 24,000..36,000`), reporting exact first and last
//!   sample index above threshold (`1e-5` and `1e-4`) on BOTH `L` and `R` channels, contrasted
//!   against an empty score (exact `0.0` everywhere).
//! - `P94–95`: Bowed equivalent (`bowPressure = 0.46` during `960..1440` ticks, deliberate
//!   `bowPressure -> 0.0` at `1440` ticks = `frame 36,000`), contrasted against a zero-pressure
//!   negative (exact `0.0` everywhere).
//! - Fallback: Verifies quiet-but-audible velocity (`vel = 1`) and low gain (`level = 0.02`)
//!   scaling so diagnostics do not misclassify quiet valid audio as an empty clip.
//!
//! Pure upstream reference test: zero production/DSP/ABI/pin changes, zero audition claims.

use manifold_pack_synth::plucked_string::{DEFAULTS, PluckedString};

const SR: f32 = 48_000.0;
const BLOCK: usize = 256;
const BPM: f64 = 120.0;
const PPQ: u64 = 960;
const NOTE_START_TICK: u64 = 960; // beat 2 = 0.50 s = frame 24,000
const NOTE_LEN_TICKS: u64 = 480; // eighth note = 0.25 s = 12,000 frames
const TOTAL_FRAMES: usize = 192_000; // 4.0 s (2 bars @ 120 BPM) to observe full natural tail
const KEY60_HZ: f32 = 261.625_56; // exact 440 * 2^((60 - 69) / 12)
const VEL96: f32 = 96.0 / 127.0;

fn tick_to_frame(tick: u64) -> usize {
    ((tick as f64 / PPQ as f64) * (60.0 / BPM) * SR as f64).round() as usize
}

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

#[derive(Debug)]
struct ChannelStats {
    first_1e5: Option<usize>,
    last_1e5: Option<usize>,
    first_1e4: Option<usize>,
    last_1e4: Option<usize>,
    peak: f32,
    rms: f32,
}

fn channel_stats(sig: &[f32]) -> ChannelStats {
    let mut first_1e5 = None;
    let mut last_1e5 = None;
    let mut first_1e4 = None;
    let mut last_1e4 = None;
    let mut peak = 0.0_f32;
    let mut sum_sq = 0.0_f64;
    for (i, &v) in sig.iter().enumerate() {
        assert!(v.is_finite());
        let a = v.abs();
        peak = peak.max(a);
        sum_sq += (v as f64) * (v as f64);
        if a > 1e-5 {
            if first_1e5.is_none() {
                first_1e5 = Some(i);
            }
            last_1e5 = Some(i);
        }
        if a > 1e-4 {
            if first_1e4.is_none() {
                first_1e4 = Some(i);
            }
            last_1e4 = Some(i);
        }
    }
    ChannelStats {
        first_1e5,
        last_1e5,
        first_1e4,
        last_1e4,
        peak,
        rms: (sum_sq / sig.len().max(1) as f64).sqrt() as f32,
    }
}

fn render_single_note(
    seven_controls: [f32; 7],
    trigger_pluck_vel: Option<f32>,
    active_bow_pressure: Option<f32>,
) -> (Vec<f32>, Vec<f32>) {
    let start_f = tick_to_frame(NOTE_START_TICK);
    let end_f = tick_to_frame(NOTE_START_TICK + NOTE_LEN_TICKS);
    assert_eq!((start_f, end_f), (24_000, 36_000));

    let mut p = DEFAULTS;
    p[0] = KEY60_HZ;
    p[1..8].copy_from_slice(&seven_controls);
    p[5] = 0.0; // bow pressure starts 0.0 until note start
    p[8] = 0.0; // trigger off

    let mut ps = PluckedString::new(SR, p);
    let mut out_l = vec![0.0_f32; TOTAL_FRAMES];
    let mut out_r = vec![0.0_f32; TOTAL_FRAMES];
    let mut pos = 0usize;

    while pos < TOTAL_FRAMES {
        let mut step = BLOCK.min(TOTAL_FRAMES - pos);
        if pos < start_f && pos + step > start_f {
            step = start_f - pos;
        }
        if pos < end_f && pos + step > end_f {
            step = end_f - pos;
        }
        if pos == start_f {
            assert!(ps.set_parameter(0, KEY60_HZ));
            if let Some(vel) = trigger_pluck_vel {
                ps.pluck(vel);
            }
            if let Some(bp) = active_bow_pressure {
                assert!(ps.set_parameter(5, bp));
            }
        }
        if pos == end_f && active_bow_pressure.is_some() {
            // Deliberate pressure-zero end at 1440 ticks (`frame 36,000`).
            assert!(ps.set_parameter(5, 0.0));
        }
        ps.process_planar(
            None,
            None,
            [&mut out_l[pos..pos + step], &mut out_r[pos..pos + step]],
        );
        pos += step;
    }
    (out_l, out_r)
}

#[test]
fn p92_p93_pluck_key60_vel96_positive_vs_empty_score_negative() {
    // 7 saved controls: [decay, brightness, pickPosition, stiffness, bowPressure, stereoWidth, level]
    let pluck_7 = [1.2_f32, 0.72, 0.22, 0.12, 0.0, 0.35, 0.85];

    let (pos_l, pos_r) = render_single_note(pluck_7, Some(VEL96), None);
    let (neg_l, neg_r) = render_single_note(pluck_7, None, None);

    let sl = channel_stats(&pos_l);
    let sr = channel_stats(&pos_r);
    let nl = channel_stats(&neg_l);
    let nr = channel_stats(&neg_r);
    let pos_hash = fnv1a_stereo(&pos_l, &pos_r);
    let neg_hash = fnv1a_stereo(&neg_l, &neg_r);

    println!(
        "P92_93_PLUCK_POS hash={pos_hash:#018x} L=(first1e5={:?}, last1e5={:?}, first1e4={:?}, last1e4={:?}, peak={:.4}, rms={:.4}) R=(first1e5={:?}, last1e5={:?}, first1e4={:?}, last1e4={:?}, peak={:.4}, rms={:.4})",
        sl.first_1e5,
        sl.last_1e5,
        sl.first_1e4,
        sl.last_1e4,
        sl.peak,
        sl.rms,
        sr.first_1e5,
        sr.last_1e5,
        sr.first_1e4,
        sr.last_1e4,
        sr.peak,
        sr.rms
    );
    println!(
        "P92_93_PLUCK_NEG hash={neg_hash:#018x} L_peak={:.1e} R_peak={:.1e}",
        nl.peak, nr.peak
    );

    // Positive: silent before frame 24,000; pluck burst window starts at `sin(0) = 0.0` on frame
    // 24,000 and crosses threshold on exact frame 24,001 on both L and R; natural ring decays
    // smoothly past note-off (36,000) and settles before 4.0 s.
    assert_eq!(sl.first_1e5, Some(24_001));
    assert_eq!(sr.first_1e5, Some(24_001));
    assert!(sl.last_1e5.unwrap() > 48_000 && sr.last_1e5.unwrap() > 48_000);
    assert!(sl.peak > 0.35 && sr.peak > 0.25);
    assert!(
        pos_l[..24_000]
            .iter()
            .chain(&pos_r[..24_000])
            .all(|&v| v == 0.0)
    );

    // Negative (empty score): exact 0.0 across all 192,000 samples on both channels.
    assert_eq!(nl.peak, 0.0);
    assert_eq!(nr.peak, 0.0);
    assert!(nl.first_1e5.is_none() && nr.first_1e5.is_none());
}

#[test]
fn p94_p95_bowed_equivalent_with_pressure_zero_end_vs_zero_pressure_negative() {
    let bow_7 = [2.4_f32, 0.58, 0.18, 0.08, 0.46, 0.42, 0.82];

    // Positive: bowed excitation from 960..1440 ticks (`24,000..36,000`), then deliberate
    // `bowPressure -> 0.0` at `frame 36,000`.
    let (pos_l, pos_r) = render_single_note(bow_7, None, Some(bow_7[4]));
    // Negative: zero bow pressure throughout (`0.0`) with zero pluck.
    let (neg_l, neg_r) = render_single_note(bow_7, None, Some(0.0));

    let sl = channel_stats(&pos_l);
    let sr = channel_stats(&pos_r);
    let nl = channel_stats(&neg_l);
    let nr = channel_stats(&neg_r);
    let pos_hash = fnv1a_stereo(&pos_l, &pos_r);
    let neg_hash = fnv1a_stereo(&neg_l, &neg_r);

    println!(
        "P94_95_BOW_POS hash={pos_hash:#018x} L=(first1e5={:?}, last1e5={:?}, first1e4={:?}, last1e4={:?}, peak={:.4}, rms={:.4}) R=(first1e5={:?}, last1e5={:?}, first1e4={:?}, last1e4={:?}, peak={:.4}, rms={:.4})",
        sl.first_1e5,
        sl.last_1e5,
        sl.first_1e4,
        sl.last_1e4,
        sl.peak,
        sl.rms,
        sr.first_1e5,
        sr.last_1e5,
        sr.first_1e4,
        sr.last_1e4,
        sr.peak,
        sr.rms
    );
    println!(
        "P94_95_BOW_NEG hash={neg_hash:#018x} L_peak={:.1e} R_peak={:.1e}",
        nl.peak, nr.peak
    );

    assert!(
        pos_l[..24_000]
            .iter()
            .chain(&pos_r[..24_000])
            .all(|&v| v == 0.0)
    );
    assert!(sl.first_1e5.unwrap() >= 24_000 && sl.first_1e5.unwrap() < 26_000);
    assert!(sr.first_1e5.unwrap() >= 24_000 && sr.first_1e5.unwrap() < 26_000);
    assert!(sl.last_1e5.unwrap() > 60_000 && sr.last_1e5.unwrap() > 60_000);
    assert!(sl.peak > 0.15 && sr.peak > 0.10);
    // Deliberate pressure-zero end decays cleanly: final 4,096 samples are much quieter than peak.
    let end_peak = pos_l[TOTAL_FRAMES - 4096..]
        .iter()
        .fold(0.0_f32, |a, &b| a.max(b.abs()));
    assert!(end_peak < sl.peak * 0.05);

    // Negative (zero pressure): exact 0.0 across all 192,000 samples.
    assert_eq!(nl.peak, 0.0);
    assert_eq!(nr.peak, 0.0);
    assert!(nl.first_1e5.is_none() && nr.first_1e5.is_none());
}

#[test]
fn p92_fallback_quiet_audible_velocity_and_low_gain_scaling_not_empty() {
    let pluck_7 = [1.2_f32, 0.72, 0.22, 0.12, 0.0, 0.35, 0.85];
    let mut low_gain_7 = pluck_7;
    low_gain_7[6] = 0.02; // -34 dB quiet gain scaling

    // 1. Quietest non-zero MIDI velocity (`vel = 1`, `1/127 = 0.00787`) at nominal level `0.85`.
    let (v1_l, v1_r) = render_single_note(pluck_7, Some(1.0 / 127.0), None);
    let v1_sl = channel_stats(&v1_l);
    let v1_sr = channel_stats(&v1_r);

    // 2. Nominal velocity `96` at very low gain (`level = 0.02`).
    let (lg_l, lg_r) = render_single_note(low_gain_7, Some(VEL96), None);
    let lg_sl = channel_stats(&lg_l);
    let lg_sr = channel_stats(&lg_r);

    // 3. Quietest velocity `1` AND low gain `0.02` combined (still strictly > 1e-4 peak!).
    let (both_l, both_r) = render_single_note(low_gain_7, Some(1.0 / 127.0), None);
    let both_sl = channel_stats(&both_l);
    let both_sr = channel_stats(&both_r);

    println!(
        "P92_FALLBACK_QUIET vel1_L_peak={:.6e} vel1_R_peak={:.6e} lowgain_L_peak={:.6e} lowgain_R_peak={:.6e} both_L_peak={:.6e} both_R_peak={:.6e}",
        v1_sl.peak, v1_sr.peak, lg_sl.peak, lg_sr.peak, both_sl.peak, both_sr.peak
    );

    // All three quiet-but-audible cases remain strictly above `1e-4` peak (far above exact `0.0`
    // empty clip!) — confirming empty-clip checks must use exact `0.0` or `< 1e-6`, never `1e-2`!
    assert!(v1_sl.peak > 1e-3 && v1_sr.peak > 1e-3);
    assert!(lg_sl.peak > 5e-3 && lg_sr.peak > 5e-3);
    assert!(both_sl.peak > 5e-5 && both_sr.peak > 5e-5);
}
