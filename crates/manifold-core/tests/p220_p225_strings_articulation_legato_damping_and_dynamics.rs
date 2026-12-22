//! P220–225 (Batch 1 of Wave P220–231, `#7958504348` refining `#7958456044`):
//! Strings expressive articulation, bow transitions, sustained expression, legato &
//! repeated attacks, damping/release shapes, and 4-bar phrase dynamics on `cc42fb66`.
//!
//! Consumes `crates/manifold-core/fixtures/strings_articulation_and_grains_timing_sheet_v1.json`.
//! Pure upstream fixture/test evidence: zero pin, ABI, production, or media changes.

use manifold_pack_synth::plucked_string::{DEFAULTS as STR_DEFAULTS, PluckedString};
use serde_json::Value;

const SHEET_JSON: &str =
    include_str!("../fixtures/strings_articulation_and_grains_timing_sheet_v1.json");
const SR: f32 = 48_000.0;
const BLOCK: usize = 256;

fn midi_to_hz(note: u8) -> f32 {
    440.0 * 2.0_f32.powf((note as f32 - 69.0) / 12.0)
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

fn peak_rms(s: &[f32]) -> (f32, f32) {
    let mut pk = 0.0_f32;
    let mut sq = 0.0_f64;
    for &v in s {
        assert!(v.is_finite(), "non-finite sample");
        pk = pk.max(v.abs());
        sq += (v as f64) * (v as f64);
    }
    (pk, (sq / s.len().max(1) as f64).sqrt() as f32)
}

fn stereo_rms(l: &[f32], r: &[f32]) -> f32 {
    let (_, rl) = peak_rms(l);
    let (_, rr) = peak_rms(r);
    (0.5 * (rl * rl + rr * rr)).sqrt()
}

fn max_sample_step(s: &[f32]) -> f32 {
    s.windows(2)
        .map(|w| (w[1] - w[0]).abs())
        .fold(0.0_f32, f32::max)
}

fn render_blocks(ps: &mut PluckedString, frames: usize) -> (Vec<f32>, Vec<f32>) {
    let mut l = vec![0.0_f32; frames];
    let mut r = vec![0.0_f32; frames];
    let mut pos = 0;
    while pos < frames {
        let end = (pos + BLOCK).min(frames);
        ps.process_planar(None, None, [&mut l[pos..end], &mut r[pos..end]]);
        pos = end;
    }
    (l, r)
}

#[test]
fn p220_pluck_velocity_articulation_ladder() {
    let v: Value = serde_json::from_str(SHEET_JSON).expect("valid sheet json");
    let vels: Vec<u8> = v["strings_articulations"]["p220_pluck_velocity_ladder"]["velocities_midi"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_u64().unwrap() as u8)
        .collect();
    assert_eq!(vels, vec![0, 6, 7, 32, 64, 96, 127]);

    let freq = midi_to_hz(50); // D3
    let run_vel = |midi_vel: u8| -> (Vec<f32>, Vec<f32>, f32, Option<usize>) {
        let mut p = STR_DEFAULTS;
        p[0] = freq;
        p[1] = 1.60;
        p[2] = 0.78;
        p[3] = 0.20;
        p[4] = 0.10;
        p[5] = 0.0;
        p[6] = 0.35;
        p[7] = 0.85;
        let mut ps = PluckedString::new(SR, p);
        if midi_vel > 0 {
            ps.pluck(midi_vel as f32 / 127.0);
        }
        let (l, r) = render_blocks(&mut ps, 12_000); // 250 ms
        let rms = stereo_rms(&l[..4_800], &r[..4_800]);
        let first_nz = l
            .iter()
            .zip(r.iter())
            .position(|(&a, &b)| a.abs() > 0.0 || b.abs() > 0.0);
        (l, r, rms, first_nz)
    };

    // Filtered vel=0 rest -> exact 0.0e0
    let (l0, r0, rms0, nz0) = run_vel(0);
    assert_eq!(rms0, 0.0);
    assert_eq!(nz0, None);
    assert_eq!(peak_rms(&l0).0, 0.0);
    assert_eq!(peak_rms(&r0).0, 0.0);

    // vel=1 and vel=6 both clamp to 0.05 -> bit-identical
    let (l1, r1, rms1, _) = run_vel(1);
    let (l6, r6, rms6, nz6) = run_vel(6);
    assert_eq!(l1, l6, "vel 1 and vel 6 must collapse to exact 0.05 floor");
    assert_eq!(r1, r6);
    assert!(rms6 > 1e-4 && nz6.is_some());

    // Strict monotonic articulation ladder from 6 -> 7 -> 32 -> 64 -> 96 -> 127
    let mut prev_rms = rms6;
    let mut ladder_rms = vec![(6u8, rms6)];
    let mut h_acc = fnv1a_stereo(&l6, &r6);
    for &vel in &[7u8, 32, 64, 96, 127] {
        let (l, r, rms, nz) = run_vel(vel);
        assert!(
            rms > prev_rms,
            "vel {vel} rms {rms:.6} must exceed prior {prev_rms:.6}"
        );
        assert!(nz.is_some_and(|i| i < 128), "vel {vel} onset landmark");
        prev_rms = rms;
        ladder_rms.push((vel, rms));
        h_acc ^= fnv1a_stereo(&l, &r).rotate_left(vel as u32 % 63);
    }
    let dyn_db = 20.0 * (ladder_rms.last().unwrap().1 / rms1).log10();
    assert!(
        dyn_db > 18.0,
        "expected >18 dB pluck velocity span, got {dyn_db:.2} dB"
    );
    println!(
        "P220 pluck_vel_ladder span={dyn_db:.2}dB rms6={:.5} rms7={:.5} rms64={:.5} rms127={:.5} h=0x{h_acc:016x}",
        ladder_rms[0].1, ladder_rms[1].1, ladder_rms[3].1, ladder_rms[5].1
    );
}

#[test]
fn p221_bow_pressure_transitions_and_threshold() {
    let freq = midi_to_hz(57); // A3
    let make_bow = |bp: f32| -> (f32, f32) {
        let mut p = STR_DEFAULTS;
        p[0] = freq;
        p[1] = 2.40;
        p[2] = 0.58;
        p[3] = 0.26;
        p[4] = 0.08;
        p[5] = bp;
        p[6] = 0.40;
        p[7] = 0.85;
        let mut ps = PluckedString::new(SR, p);
        let (l, r) = render_blocks(&mut ps, 9_600);
        (peak_rms(&l).0.max(peak_rms(&r).0), stereo_rms(&l, &r))
    };

    // Exact off threshold vs 0.001_f32 edge
    let (pk_off, _) = make_bow(0.000_999);
    let (pk_edge, _) = make_bow(0.001);
    assert_eq!(pk_off, 0.0, "bowPressure=0.000999 must stay exact 0.0e0");
    assert!(pk_edge > 0.0, "0.001_f32 as f64 > 0.001_f64 emits rosin");

    // Continuous 5-stage pressure ramp on one voice
    let mut p = STR_DEFAULTS;
    p[0] = freq;
    p[1] = 2.40;
    p[2] = 0.58;
    p[3] = 0.26;
    p[4] = 0.08;
    p[5] = 0.0;
    p[6] = 0.40;
    p[7] = 0.85;
    let mut ps = PluckedString::new(SR, p);

    let total = 81_600usize; // 1.7 s: 0.1s off, 0.45s whisper, 0.4s cantabile, 0.35s forte, 0.4s lift
    let mut l = vec![0.0_f32; total];
    let mut r = vec![0.0_f32; total];
    let mut pos = 0;
    while pos < total {
        let end = (pos + BLOCK).min(total);
        let t_ms = pos as f32 * 1000.0 / SR;
        let bp = if t_ms < 100.0 {
            0.0
        } else if t_ms < 550.0 {
            0.28 * ((t_ms - 100.0) / 100.0).min(1.0)
        } else if t_ms < 950.0 {
            0.28 + 0.26 * ((t_ms - 550.0) / 150.0).min(1.0)
        } else if t_ms < 1300.0 {
            0.54 + 0.26 * ((t_ms - 950.0) / 120.0).min(1.0)
        } else {
            0.0
        };
        ps.set_parameter(5, bp);
        ps.process_planar(None, None, [&mut l[pos..end], &mut r[pos..end]]);
        pos = end;
    }

    let rms_off = stereo_rms(&l[..4_800], &r[..4_800]);
    let rms_whisper = stereo_rms(&l[16_800..26_400], &r[16_800..26_400]);
    let rms_cant = stereo_rms(&l[36_000..45_600], &r[36_000..45_600]);
    let rms_forte = stereo_rms(&l[52_800..62_400], &r[52_800..62_400]);
    let rms_tail_late = stereo_rms(&l[76_800..81_600], &r[76_800..81_600]);
    assert_eq!(rms_off, 0.0);
    assert!(rms_whisper > 0.01, "whisper rms too low: {rms_whisper:.6}");
    assert!(rms_cant > rms_whisper * 1.15);
    assert!(rms_forte > rms_cant * 1.05);
    assert!(rms_tail_late < rms_forte * 0.70);
    let h = fnv1a_stereo(&l, &r);
    println!(
        "P221 bow_transitions off=0.0e0 whisper={rms_whisper:.4} cant={rms_cant:.4} forte={rms_forte:.4} late_tail={rms_tail_late:.4} h=0x{h:016x}"
    );
}

#[test]
fn p222_sustained_expression_vibrato_and_timbral_swell() {
    let base_hz = midi_to_hz(57);
    let mut p = STR_DEFAULTS;
    p[0] = base_hz;
    p[1] = 2.60;
    p[2] = 0.30;
    p[3] = 0.28;
    p[4] = 0.08;
    p[5] = 0.32;
    p[6] = 0.42;
    p[7] = 0.85;
    let mut ps = PluckedString::new(SR, p);

    let total = 72_000usize; // 1.5 s swell
    let mut l = vec![0.0_f32; total];
    let mut r = vec![0.0_f32; total];
    let mut pos = 0;
    while pos < total {
        let end = (pos + BLOCK).min(total);
        let t = pos as f32 / SR;
        // Raised-cosine swell peaking at 0.75 s
        let swell = 0.5 - 0.5 * (std::f32::consts::TAU * (t / 1.5)).cos();
        let vib_cents = 18.0 * (std::f32::consts::TAU * 5.2 * t).sin() * (t / 0.25).min(1.0);
        let f_hz = base_hz * 2.0_f32.powf(vib_cents / 1200.0);
        ps.set_parameter(0, f_hz);
        ps.set_parameter(2, 0.30 + 0.48 * swell);
        ps.set_parameter(5, 0.32 + 0.36 * swell);
        ps.process_planar(None, None, [&mut l[pos..end], &mut r[pos..end]]);
        pos = end;
    }

    let rms_early = stereo_rms(&l[9_600..19_200], &r[9_600..19_200]);
    let rms_mid = stereo_rms(&l[31_200..40_800], &r[31_200..40_800]);
    let rms_late = stereo_rms(&l[57_600..67_200], &r[57_600..67_200]);
    let step_max = max_sample_step(&l).max(max_sample_step(&r));
    assert!(rms_mid > rms_early * 1.25 && rms_mid > rms_late * 1.15);
    assert!(step_max < 0.85, "unexpected click step={step_max:.4}");
    let h = fnv1a_stereo(&l, &r);
    println!(
        "P222 sustained_expr early={rms_early:.4} mid_swell={rms_mid:.4} late={rms_late:.4} max_step={step_max:.4} h=0x{h:016x}"
    );
}

#[test]
fn p223_legato_bow_glide_and_repeated_pluck_attacks() {
    // (a) Bowed legato line D3 -> E3 -> F3 -> A3 with continuous bowPressure (zero dropout)
    let notes = [50u8, 52, 53, 57];
    let mut p = STR_DEFAULTS;
    p[0] = midi_to_hz(notes[0]);
    p[1] = 2.40;
    p[2] = 0.62;
    p[3] = 0.25;
    p[4] = 0.08;
    p[5] = 0.50;
    p[6] = 0.38;
    p[7] = 0.85;
    let mut bow = PluckedString::new(SR, p);

    let note_len = 16_000usize; // 333 ms each
    let total = note_len * notes.len();
    let mut bl = vec![0.0_f32; total];
    let mut br = vec![0.0_f32; total];
    let mut pos = 0;
    while pos < total {
        let end = (pos + BLOCK).min(total);
        let idx = (pos / note_len).min(notes.len() - 1);
        let local = pos % note_len;
        let target_hz = midi_to_hz(notes[idx]);
        let hz = if idx > 0 && local < 1_920 {
            // 40 ms smooth portamento across note boundary
            let prev_hz = midi_to_hz(notes[idx - 1]);
            let alpha = local as f32 / 1_920.0;
            prev_hz * (target_hz / prev_hz).powf(alpha)
        } else {
            target_hz
        };
        bow.set_parameter(0, hz);
        bow.process_planar(None, None, [&mut bl[pos..end], &mut br[pos..end]]);
        pos = end;
    }

    // Verify no silence dropout across any of the 3 legato note boundaries
    for boundary in [note_len, note_len * 2, note_len * 3] {
        let seam_rms = stereo_rms(
            &bl[boundary - 1_200..boundary + 1_200],
            &br[boundary - 1_200..boundary + 1_200],
        );
        assert!(
            seam_rms > 0.08,
            "legato seam at {boundary} dropped out: rms={seam_rms:.5}"
        );
    }
    let h_legato = fnv1a_stereo(&bl, &br);

    // (b) Repeated pluck attacks on single voice (4 hits every 12,000 frames / 250 ms)
    let mut pp = STR_DEFAULTS;
    pp[0] = midi_to_hz(50);
    pp[1] = 1.10;
    pp[2] = 0.78;
    pp[3] = 0.22;
    pp[4] = 0.10;
    pp[5] = 0.0;
    pp[6] = 0.30;
    pp[7] = 0.85;
    let mut pluck = PluckedString::new(SR, pp);
    let rep_total = 48_000usize;
    let mut pl = vec![0.0_f32; rep_total];
    let mut pr = vec![0.0_f32; rep_total];
    for hit in 0..4usize {
        let start = hit * 12_000;
        let vel = [0.55_f32, 0.72, 0.85, 0.96][hit];
        pluck.pluck(vel);
        let mut ppos = start;
        while ppos < start + 12_000 {
            let end = (ppos + BLOCK).min(start + 12_000);
            pluck.process_planar(None, None, [&mut pl[ppos..end], &mut pr[ppos..end]]);
            ppos = end;
        }
    }
    for hit in 1..4usize {
        let start = hit * 12_000;
        let tail_before = stereo_rms(&pl[start - 2_400..start], &pr[start - 2_400..start]);
        let attack_after = stereo_rms(&pl[start..start + 2_400], &pr[start..start + 2_400]);
        assert!(
            attack_after > tail_before * 1.4,
            "re-attack {hit} must jump above tail: after={attack_after:.4} before={tail_before:.4}"
        );
    }
    let h_rep = fnv1a_stereo(&pl, &pr);
    println!("P223 legato_h=0x{h_legato:016x} repeated_pluck_h=0x{h_rep:016x}");
}

#[test]
fn p224_damping_and_release_modes() {
    let run_mode = |decay_rel: f32, bright_rel: f32, do_reset: bool| -> (f32, f32, u64) {
        let mut p = STR_DEFAULTS;
        p[0] = midi_to_hz(57);
        p[1] = 2.50;
        p[2] = 0.62;
        p[3] = 0.25;
        p[4] = 0.08;
        p[5] = 0.52;
        p[6] = 0.40;
        p[7] = 0.85;
        let mut ps = PluckedString::new(SR, p);
        let (sl, sr) = render_blocks(&mut ps, 24_000); // 500 ms steady sustain
        let sustain_rms = stereo_rms(&sl[14_400..24_000], &sr[14_400..24_000]);
        assert!(sustain_rms > 0.10);

        ps.set_parameter(5, 0.0);
        ps.set_parameter(1, decay_rel);
        ps.set_parameter(2, bright_rel);
        if do_reset {
            ps.reset();
        }
        let (tl, tr) = render_blocks(&mut ps, 19_200); // 400 ms release window
        let late_rms = stereo_rms(&tl[9_600..19_200], &tr[9_600..19_200]);
        let tail_pk = peak_rms(&tl).0.max(peak_rms(&tr).0);
        (late_rms, tail_pk, fnv1a_stereo(&tl, &tr))
    };

    let (open_late, _, h_open) = run_mode(2.50, 0.62, false);
    let (damp_late, _, h_damp) = run_mode(0.14, 0.25, false);
    let (panic_late, panic_pk, h_panic) = run_mode(0.14, 0.25, true);

    assert!(
        open_late > damp_late * 5.0,
        "open ring ({open_late:.5}) must greatly exceed palm damp ({damp_late:.5})"
    );
    assert!(damp_late < 0.015, "palm damp should decay sharply");
    assert_eq!(panic_late, 0.0);
    assert_eq!(panic_pk, 0.0);
    println!(
        "P224 release_modes open_late={open_late:.5} (h=0x{h_open:016x}) damp_late={damp_late:.5} (h=0x{h_damp:016x}) panic_pk=0.0e0 (h=0x{h_panic:016x})"
    );
}

#[test]
fn p225_phrase_dynamics_four_bar_contour() {
    // 108 BPM, 4/4 -> 1 beat = 26,667 frames, 1 bar = 106,667 frames (use compact 24,000 f/bar = 0.5 s/bar musical study + exact 12,000 f rest)
    let bar = 24_000usize;
    let rest = 12_000usize;
    let total = bar * 4 + rest;
    let mut mix_l = vec![0.0_f32; total];
    let mut mix_r = vec![0.0_f32; total];

    let mut p_plk = STR_DEFAULTS;
    p_plk[1] = 0.90;
    p_plk[2] = 0.72;
    p_plk[3] = 0.22;
    p_plk[4] = 0.08;
    p_plk[5] = 0.0;
    p_plk[6] = 0.35;
    p_plk[7] = 0.80;
    let mut plk = PluckedString::new(SR, p_plk);

    let mut p_bow = STR_DEFAULTS;
    p_bow[0] = midi_to_hz(50);
    p_bow[1] = 2.00;
    p_bow[2] = 0.50;
    p_bow[3] = 0.28;
    p_bow[4] = 0.08;
    p_bow[5] = 0.0;
    p_bow[6] = 0.45;
    p_bow[7] = 0.75;
    let mut bow = PluckedString::new(SR, p_bow);

    // 4-bar contour: bar0 pp, bar1 mf cresc, bar2 ff climax, bar3 mp decresc -> exact rest
    let bar_notes = [50u8, 53, 58, 57]; // D3, F3, Bb3, A3
    let bar_vels = [0.24_f32, 0.58, 0.98, 0.40];
    let bar_bows = [0.18_f32, 0.44, 0.78, 0.26];
    let bar_bright = [0.36_f32, 0.62, 0.86, 0.44];

    for b in 0..4usize {
        let b0 = b * bar;
        plk.set_parameter(0, midi_to_hz(bar_notes[b] + 12));
        plk.set_parameter(2, bar_bright[b]);
        plk.pluck(bar_vels[b]);
        bow.set_parameter(0, midi_to_hz(bar_notes[b]));
        bow.set_parameter(2, bar_bright[b]);
        bow.set_parameter(5, bar_bows[b]);

        let mut pos = b0;
        let mut bl = [0.0_f32; BLOCK];
        let mut br = [0.0_f32; BLOCK];
        let mut pl = [0.0_f32; BLOCK];
        let mut pr = [0.0_f32; BLOCK];
        while pos < b0 + bar {
            let n = BLOCK.min(b0 + bar - pos);
            // Mid-bar secondary pluck for phrase pulse
            if pos == b0 + bar / 2 {
                plk.pluck(bar_vels[b] * 0.85);
            }
            // Bar 3 final 100 ms damp into exact rest
            if b == 3 && pos >= b0 + bar - 4_800 {
                bow.set_parameter(5, 0.0);
                bow.set_parameter(1, 0.10);
                plk.set_parameter(1, 0.10);
            }
            plk.process_planar(None, None, [&mut pl[..n], &mut pr[..n]]);
            bow.process_planar(None, None, [&mut bl[..n], &mut br[..n]]);
            for i in 0..n {
                mix_l[pos + i] = 0.55 * pl[i] + 0.55 * bl[i];
                mix_r[pos + i] = 0.55 * pr[i] + 0.55 * br[i];
            }
            pos += n;
        }
    }

    // Explicit rest window after bar 4 (hard gate/reset at bar 4 boundary for exact rest control)
    bow.set_parameter(5, 0.0);
    bow.reset();
    plk.reset();
    let (rl, rr) = render_blocks(&mut bow, rest);
    mix_l[bar * 4..].copy_from_slice(&rl);
    mix_r[bar * 4..].copy_from_slice(&rr);

    let r0 = stereo_rms(&mix_l[0..bar], &mix_r[0..bar]);
    let r1 = stereo_rms(&mix_l[bar..bar * 2], &mix_r[bar..bar * 2]);
    let r2 = stereo_rms(&mix_l[bar * 2..bar * 3], &mix_r[bar * 2..bar * 3]);
    let r3 = stereo_rms(&mix_l[bar * 3..bar * 4], &mix_r[bar * 3..bar * 4]);
    let rest_pk = peak_rms(&mix_l[bar * 4..])
        .0
        .max(peak_rms(&mix_r[bar * 4..]).0);

    assert!(r1 > r0 * 1.35, "bar1 ({r1:.4}) > bar0 ({r0:.4})");
    assert!(r2 > r1 * 1.15, "bar2 ({r2:.4}) > bar1 ({r1:.4})");
    assert!(r3 < r2 * 0.75, "bar3 ({r3:.4}) < bar2 ({r2:.4})");
    assert_eq!(rest_pk, 0.0, "rest window must be exact 0.0e0");
    let h = fnv1a_stereo(&mix_l, &mix_r);
    println!(
        "P225 phrase_dynamics bars=({r0:.4},{r1:.4},{r2:.4},{r3:.4}) rest_pk=0.0e0 h=0x{h:016x}"
    );
}
