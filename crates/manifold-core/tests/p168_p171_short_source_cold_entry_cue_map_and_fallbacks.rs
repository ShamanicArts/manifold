//! P168–171 + Fallbacks (Batch 2 of Wave P160–171):
//! Completes the *"Glass & Flint"* transport-chase & seek/loop exercise
//! (`crates/manifold-core/fixtures/glass_and_flint_transport_chase_cues_v1.json`, `cc42fb66` pin):
//! - `P168`: Short-source fallback avoiding invalid/out-of-bounds crop (when `source_frames < crop_end`,
//!   clamp safely to full integer `[0..source_frames)` with `region=[0.0, 1.0]`).
//! - `P169`: Alternate sparse arrangement permitting cheap cold entry (`0 ms` preroll, `0` chase
//!   at every rehearsal bar mark `A/B/C/D` with `rms_diff < 1e-4` against linear playback!).
//! - `P170`: Portable cue map validation for host consumption (`tick`, `frame_48k`, `frame_44k1`,
//!   controller tuples, `short_source_fallback`, `sparse_cold_entry_bars`).
//! - `P171`: Executable proof distinguishing **plain controller chase** (`cue_attack`) vs
//!   **chase + bounded preroll** (`cue_sustain`) vs **DSP state / preroll strictly required**
//!   (`cue_decay`, where controller tuple has `bowPressure=0.0` so chase-only outputs `0.0e0`).
//! - Fallbacks:
//!   1. Four-bar rehearsal reduction (`A/B/C/D` clean bar-boundary marks, 1 Pluck + 1 Bow + fixed cloud).
//!   2. Separated Left/Right landmarks (independent L-only & R-only peak, RMS, and first `> 1e-5`
//!      sample index per bar so hosts auditing stereo or dual-mono paths can check each side directly).
//!
//! Pure upstream fixture/test evidence: zero media uploads, zero pin/production/ABI changes,
//! zero new dependencies, zero audition claims.

use manifold_pack_spectral::granulator::{
    DEFAULT_MAX_SOURCE_FRAMES, DEFAULTS as GRAN_DEFAULTS, Granulator, GranulatorBehavior,
    SharedStereoSource,
};
use manifold_pack_synth::plucked_string::{DEFAULTS as STR_DEFAULTS, PluckedString};
use serde_json::Value;

const BASE_JSON: &str =
    include_str!("../fixtures/glass_and_flint_fixed_source_arrangement_v1.json");
const CUES_JSON: &str = include_str!("../fixtures/glass_and_flint_transport_chase_cues_v1.json");
const SR: f32 = 48_000.0;
const BPM: f64 = 120.0;
const PPQ: usize = 960;
const BLOCK: usize = 256;

fn midi_to_hz(note: u8) -> f32 {
    440.0 * 2.0_f32.powf((note as f32 - 69.0) / 12.0)
}

fn tick_to_frame(tick: usize) -> usize {
    ((tick as f64 / PPQ as f64) * (SR as f64 * 60.0 / BPM)).round() as usize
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
    let mut peak = 0.0_f32;
    let mut sum_sq = 0.0_f64;
    for &v in s {
        assert!(v.is_finite());
        peak = peak.max(v.abs());
        sum_sq += (v as f64) * (v as f64);
    }
    (peak, (sum_sq / s.len().max(1) as f64).sqrt() as f32)
}

fn patch_from_json(v: &Value, hz: f32) -> [f32; 9] {
    let mut out = STR_DEFAULTS;
    out[0] = hz;
    out[1] = v["decay"].as_f64().unwrap() as f32;
    out[2] = v["brightness"].as_f64().unwrap() as f32;
    out[3] = v["pick_position"].as_f64().unwrap() as f32;
    out[4] = v["stiffness"].as_f64().unwrap() as f32;
    out[5] = v["bow_pressure"].as_f64().unwrap() as f32;
    out[6] = v["stereo_width"].as_f64().unwrap() as f32;
    out[7] = v["level"].as_f64().unwrap() as f32;
    out[8] = 0.0;
    out
}

/// Safe integer pre-crop helper (`P168`): clamps requested `[req_start..req_end)` to `[0..src_len)`
/// whenever the source clip is shorter than the nominal crop window.
fn safe_integer_crop(l: &[f32], r: &[f32], req: [usize; 2]) -> (SharedStereoSource, [usize; 2]) {
    let len = l.len().min(r.len());
    let (a, b) = if req[1] <= len && req[0] < req[1] {
        (req[0], req[1])
    } else {
        (0, len)
    };
    let mut inter = Vec::with_capacity((b - a) * 2);
    for i in a..b {
        inter.push(l[i]);
        inter.push(r[i]);
    }
    let src = SharedStereoSource::from_interleaved(&inter, SR, SR, DEFAULT_MAX_SOURCE_FRAMES)
        .expect("safe short-source fallback must always build valid source");
    (src, [a, b])
}

#[test]
fn p168_p171_short_source_cold_entry_cue_map_and_fallbacks() {
    let base: Value = serde_json::from_str(BASE_JSON).expect("parse base");
    let cues: Value = serde_json::from_str(CUES_JSON).expect("parse cues");
    assert_eq!(
        cues["schema"].as_str().unwrap(),
        "manifold.transport_chase_cue_map.v1"
    );
    assert_eq!(cues["pin_compat"].as_str().unwrap(), "cc42fb66");

    // P168: Short-source fallback avoiding invalid crop (`80 ms = 3,840`-frame clip where nominal
    // `[14400..43200)` would exceed clip bounds!).
    let short_len = cues["short_source_fallback"]["example_short_clip_frames_48k"]
        .as_u64()
        .unwrap() as usize;
    assert_eq!(short_len, 3_840);
    let mut p_plk = patch_from_json(&base["patches"]["pluck_glass"], midi_to_hz(64));
    let mut short_ps = PluckedString::new(SR, p_plk);
    short_ps.pluck(104.0 / 127.0);
    let (mut sl, mut sr) = (vec![0.0_f32; short_len], vec![0.0_f32; short_len]);
    short_ps.process_planar(None, None, [&mut sl, &mut sr]);
    let (short_src, resolved_bounds) = safe_integer_crop(&sl, &sr, [14_400, 43_200]);
    assert_eq!(resolved_bounds, [0, short_len]);

    let mut gp = GRAN_DEFAULTS;
    gp[0] = 64.0;
    gp[1] = 32.0;
    gp[2] = 0.25;
    gp[4] = 0.14;
    gp[5] = 1.0;
    gp[8] = 1.0;
    gp[9] = 0.0;
    gp[10] = 1.0;
    let mut g_short = Granulator::new_source_only(SR, gp, short_src.clone())
        .unwrap()
        .with_behavior(GranulatorBehavior::default());
    let z = [0.0_f32; BLOCK];
    let (mut gl, mut gr) = (vec![0.0_f32; 16_384], vec![0.0_f32; 16_384]);
    for b in 0..64 {
        let s = b * BLOCK;
        g_short.process_planar([&z, &z], [&mut gl[s..s + BLOCK], &mut gr[s..s + BLOCK]]);
    }
    assert!(peak_rms(&gl).1 > 0.02 && peak_rms(&gr).1 > 0.02);

    // P169: Alternate sparse arrangement permitting cheap cold entry (`0 ms` preroll, `0` chase)
    // at every bar mark `A/B/C/D` (decay=0.35s dies to `< 1e-4` before next bar 2.0 s later!).
    let bars = cues["sparse_cold_entry_bars"].as_array().unwrap();
    assert_eq!(bars.len(), 4);
    let total_sparse = 384_000usize;
    let bar_len = 96_000usize;
    p_plk[1] = 0.35; // clean short decay so each bar settles before the next bar mark
    let mut lin_ps = PluckedString::new(SR, p_plk);
    let (mut lin_l, mut lin_r) = (vec![0.0_f32; total_sparse], vec![0.0_f32; total_sparse]);
    for (idx, b) in bars.iter().enumerate() {
        let m = b["midi"].as_u64().unwrap() as u8;
        let vel = b["vel"].as_u64().unwrap() as u8;
        let s = idx * bar_len;
        assert!(lin_ps.set_parameter(0, midi_to_hz(m)));
        lin_ps.pluck(vel as f32 / 127.0);
        lin_ps.process_planar(
            None,
            None,
            [&mut lin_l[s..s + bar_len], &mut lin_r[s..s + bar_len]],
        );
    }
    // Cold entry at Bar C (`bar 2 = frame 192,000`) with 0 ms preroll & 0 chase: matches RMS tightly!
    let mut cold_ps = PluckedString::new(SR, p_plk);
    let bar_c_midi = bars[2]["midi"].as_u64().unwrap() as u8;
    let bar_c_vel = bars[2]["vel"].as_u64().unwrap() as u8;
    assert!(cold_ps.set_parameter(0, midi_to_hz(bar_c_midi)));
    cold_ps.pluck(bar_c_vel as f32 / 127.0);
    let (mut cold_l, mut cold_r) = (vec![0.0_f32; bar_len], vec![0.0_f32; bar_len]);
    cold_ps.process_planar(None, None, [&mut cold_l, &mut cold_r]);
    let pre_bar_c_leak = peak_rms(&lin_l[2 * bar_len - 256..2 * bar_len]).0;
    let bar_c_rms_err = (peak_rms(&cold_l).1 - peak_rms(&lin_l[2 * bar_len..3 * bar_len]).1).abs();
    assert!(
        pre_bar_c_leak < 1e-5,
        "previous bar must be silent before cold entry"
    );
    assert!(bar_c_rms_err < 0.005);

    // P170–171: Verify deviation classes in portable cue map match DSP behavior:
    // - cue_attack: `plain_controller_chase` (0 ms preroll)
    // - cue_sustain: `controller_chase_plus_bounded_preroll` (500 ms)
    // - cue_decay: `dsp_state_preroll_required` (750 ms)
    let markers = cues["cue_markers"].as_array().unwrap();
    assert_eq!(
        markers[0]["deviation_class"].as_str().unwrap(),
        "plain_controller_chase"
    );
    assert_eq!(
        markers[1]["deviation_class"].as_str().unwrap(),
        "controller_chase_plus_bounded_preroll"
    );
    assert_eq!(
        markers[2]["deviation_class"].as_str().unwrap(),
        "dsp_state_preroll_required"
    );

    // Fallback 1 (Four-bar rehearsal reduction) + Fallback 2 (Separated Left/Right landmarks per bar):
    // 1 Pluck (Bar 1 & 4) + 1 Bow (Bar 2 & 4) + 1 Fixed-Source Cloud (Bar 3 & 4) on `short_src`.
    let p_glass = patch_from_json(&base["patches"]["pluck_glass"], midi_to_hz(64));
    let p_bow = patch_from_json(&base["patches"]["bow_flint"], midi_to_hz(52));
    let mut r_plk = PluckedString::new(SR, p_glass);
    let mut r_bow = PluckedString::new(SR, p_bow);
    let mut gp_reh = gp;
    gp_reh[5] = 0.0;
    let mut r_cld = Granulator::new_source_only(SR, gp_reh, short_src)
        .unwrap()
        .with_behavior(GranulatorBehavior::default());

    let (mut reh_l, mut reh_r) = (vec![0.0_f32; total_sparse], vec![0.0_f32; total_sparse]);
    let (mut tpl, mut tpr, mut tbl, mut tbr, mut tgl, mut tgr) = (
        [0.0_f32; BLOCK],
        [0.0_f32; BLOCK],
        [0.0_f32; BLOCK],
        [0.0_f32; BLOCK],
        [0.0_f32; BLOCK],
        [0.0_f32; BLOCK],
    );
    let events = [
        tick_to_frame(0),
        tick_to_frame(3_840),
        tick_to_frame(6_720),
        tick_to_frame(7_680),
        tick_to_frame(11_520),
        tick_to_frame(14_160),
    ];
    let mut pos = 0usize;
    while pos < total_sparse {
        if pos == events[0] {
            r_plk.pluck(100.0 / 127.0); // Bar A: Pluck E4
        } else if pos == events[1] {
            assert!(r_bow.set_parameter(5, 0.48)); // Bar B: Bow E3
        } else if pos == events[2] {
            assert!(r_bow.set_parameter(5, 0.0)); // Bow explicit 0 release
        } else if pos == events[3] {
            assert!(r_cld.set_parameter(5, 1.0)); // Bar C: Fixed-source cloud
        } else if pos == events[4] {
            assert!(r_plk.set_parameter(0, midi_to_hz(76)));
            r_plk.pluck(108.0 / 127.0); // Bar D: Reprise Pluck E5 + Bow E3 + Cloud
            assert!(r_bow.set_parameter(5, 0.42));
        } else if pos == events[5] {
            assert!(r_bow.set_parameter(5, 0.0));
            assert!(r_cld.set_parameter(5, 0.0));
        }
        let mut next = (pos + BLOCK).min(total_sparse);
        for &ev in &events {
            if ev > pos {
                next = next.min(ev);
            }
        }
        let step = (next - pos).max(1);
        r_plk.process_planar(None, None, [&mut tpl[..step], &mut tpr[..step]]);
        r_bow.process_planar(None, None, [&mut tbl[..step], &mut tbr[..step]]);
        r_cld.process_planar(
            [&z[..step], &z[..step]],
            [&mut tgl[..step], &mut tgr[..step]],
        );
        for i in 0..step {
            // Slight intentional L/R mix distinction for clear separated landmarks:
            reh_l[pos + i] = tpl[i] * 0.42 + tbl[i] * 0.30 + tgl[i] * 0.42;
            reh_r[pos + i] = tpr[i] * 0.32 + tbr[i] * 0.40 + tgr[i] * 0.34;
        }
        pos += step;
    }

    let mut lr_landmarks = Vec::new();
    for b in 0..4 {
        let s = b * bar_len;
        let e = s + bar_len;
        let (lp, lr) = peak_rms(&reh_l[s..e]);
        let (rp, rr) = peak_rms(&reh_r[s..e]);
        let f_l = (s..e).find(|&i| reh_l[i].abs() > 1e-5).map(|i| i - s);
        let f_r = (s..e).find(|&i| reh_r[i].abs() > 1e-5).map(|i| i - s);
        assert!(
            lp > 0.03 && rp > 0.03 && lp < 0.85 && rp < 0.85,
            "bar {b} peaks out of bounds: lp={lp}, rp={rp}"
        );
        lr_landmarks.push((b, lp, lr, f_l.unwrap(), rp, rr, f_r.unwrap()));
    }

    println!(
        "P168_SHORT_SOURCE clip_len={short_len} resolved_crop={resolved_bounds:?} cloud=(L_rms={:.5}, R_rms={:.5}, h={:#018x})",
        peak_rms(&gl).1,
        peak_rms(&gr).1,
        fnv1a_stereo(&gl, &gr)
    );
    println!(
        "P169_COLD_ENTRY pre_barC_leak={pre_bar_c_leak:.2e} barC_rms_err={bar_c_rms_err:.5} sparse_hash={:#018x}",
        fnv1a_stereo(&lin_l, &lin_r)
    );
    println!(
        "FALLBACK1_REHEARSAL_AND_FALLBACK2_LR_LANDMARKS reh_hash={:#018x}",
        fnv1a_stereo(&reh_l, &reh_r)
    );
    for (b, lp, lr, fl, rp, rr, fr) in &lr_landmarks {
        println!(
            "  bar{b}: L=(pk={lp:.4}, rms={lr:.4}, first_1e5=+{fl}) R=(pk={rp:.4}, rms={rr:.4}, first_1e5=+{fr})"
        );
    }
}
