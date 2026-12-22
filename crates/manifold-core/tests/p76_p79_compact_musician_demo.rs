//! P76–79: Compact editable musician demonstration reusing the existing committed fixtures
//! (`call_response_four_bar_v1.json` + `call_response_eight_bar_ab_v1.json`, zero new fixtures):
//! - `P76`: Reduces the 8-bar A/B result into two memorable, self-contained 4-bar phrases
//!   (`Phrase 1: D-Dorian Ground` and `Phrase 2: High-Lift Answer`, both `0..15,360` ticks).
//! - `P77`: Emits exact quarter-note MIDI tokens and rests (`PPQ = 960`, 16 beats / 4 bars)
//!   for Studio Grains.
//! - `P78`: Expresses pluck vs bow contrast using EXACTLY the 7 saved controls (`decay`,
//!   `brightness`, `pickPosition`, `stiffness`, `bowPressure`, `stereoWidth`, `level`) with
//!   **ZERO extra host ramps** (no 64-sample swell shaping; raw 7-key saved patch only).
//! - `P79`: Fits a real Granular texture response directly OVER the rendered Strings print
//!   (pre-cropping a 450 ms resonant window from the Strings print into `SharedStereoSource`)
//!   using ONLY Studio's 5 supported texture controls (`grainSize`, `density`, `position`,
//!   `pitch`, `spray`) + default Hann window.
//!
//! Pure upstream example/test evidence: zero new fixtures, zero production/DSP/ABI/pin changes,
//! synthetic media only, zero uploaded audio, zero unmonitored listening claims.

use manifold_pack_spectral::granulator::{
    DEFAULT_MAX_SOURCE_FRAMES, DEFAULTS as GRAN_DEFAULTS, Granulator, GranulatorBehavior,
    SharedStereoSource,
};
use manifold_pack_synth::plucked_string::{DEFAULTS as STRING_DEFAULTS, PluckedString};
use serde_json::Value;

const SR: f32 = 48_000.0;
const BLOCK: usize = 256;
const PPQ: u64 = 960;
const BPM: f64 = 96.0;
const FOUR_BAR_TICKS: u64 = 15_360;
const FOUR_BAR_FRAMES: usize = 480_000; // 10.0 s @ 96 BPM, 48 kHz
const OFFLINE_STOP_PEAK: f32 = 4.0;

const SEVEN_KEYS: &[(&str, usize)] = &[
    ("decay", 1),
    ("brightness", 2),
    ("pickPosition", 3),
    ("stiffness", 4),
    ("bowPressure", 5),
    ("stereoWidth", 6),
    ("level", 7),
];

#[derive(Clone, Copy, Debug)]
struct MidiNote {
    start_tick: u64,
    len_ticks: u64,
    midi: i32,
    vel: u8,
}

/// P77: Exact quarter-note MIDI token/rest representation for Studio Grains (`PPQ = 960`).
#[derive(Clone, Copy, Debug, PartialEq)]
enum GrainQuarterToken {
    Rest {
        beat_idx: usize,
        tick: u64,
        len_ticks: u64,
    },
    Note {
        beat_idx: usize,
        tick: u64,
        len_ticks: u64,
        midi: u8,
        vel: u8,
        position: f32,
    },
}

fn midi_to_hz(midi: i32) -> f32 {
    440.0 * 2.0_f32.powf((midi as f32 - 69.0) / 12.0)
}

fn tick_to_frame(tick: u64) -> usize {
    ((tick as f64 / PPQ as f64) * (60.0 / BPM) * SR as f64).round() as usize
}

fn patch_from_json(v: &Value) -> [f32; 9] {
    let mut p = STRING_DEFAULTS;
    for &(k, id) in SEVEN_KEYS {
        p[id] = v[k].as_f64().expect(k) as f32;
    }
    p[0] = 220.0;
    p[8] = 0.0;
    p
}

fn apply_edits(base: [f32; 9], edits: &[Value]) -> [f32; 9] {
    let mut next = base;
    for e in edits {
        let k = e["key"].as_str().unwrap();
        let &(_, id) = SEVEN_KEYS.iter().find(|&&(ck, _)| ck == k).unwrap();
        next[id] = e["to"].as_f64().unwrap() as f32;
    }
    next
}

fn extract_phrase_notes(
    events: &[Value],
    tick_offset: u64,
) -> (Vec<MidiNote>, Vec<MidiNote>, Vec<(u64, f32)>) {
    let mut call = Vec::new();
    let mut resp = Vec::new();
    let mut gran = Vec::new();
    for ev in events {
        let tick = ev["tick"].as_u64().unwrap() - tick_offset;
        assert!(tick < FOUR_BAR_TICKS);
        match ev["kind"].as_str().unwrap() {
            "note" => {
                let n = MidiNote {
                    start_tick: tick,
                    len_ticks: ev["len"].as_u64().unwrap(),
                    midi: ev["midi"].as_i64().unwrap() as i32,
                    vel: ev["vel"].as_u64().unwrap() as u8,
                };
                if ev["lane"].as_str().unwrap() == "call" {
                    call.push(n);
                } else {
                    resp.push(n);
                }
            }
            "quarter_reply" => {
                gran.push((tick, ev["position"].as_f64().unwrap() as f32));
            }
            _ => {}
        }
    }
    (call, resp, gran)
}

/// P77: Build the exact 16-beat (4-bar) quarter-note MIDI token/rest grid for Studio Grains.
fn build_quarter_grain_tokens(cues: &[(u64, f32)]) -> Vec<GrainQuarterToken> {
    let mut tokens = Vec::with_capacity(16);
    for beat in 0..16usize {
        let tick = (beat as u64) * PPQ;
        if let Some(&(_, pos)) = cues.iter().find(|&&(t, _)| t == tick) {
            let vel = if beat.is_multiple_of(4) {
                96
            } else if beat % 4 == 2 {
                90
            } else {
                82
            };
            tokens.push(GrainQuarterToken::Note {
                beat_idx: beat,
                tick,
                len_ticks: PPQ - 120, // 840 ticks = 7/8 quarter-note gate for clean separation
                midi: 60, // C4 unity pitch token (`pitch = +12 st` lives in 5-ctrl texture)
                vel,
                position: pos,
            });
        } else {
            tokens.push(GrainQuarterToken::Rest {
                beat_idx: beat,
                tick,
                len_ticks: PPQ,
            });
        }
    }
    tokens
}

/// P78: Render Strings call (plucked 7-key) + response (bowed 7-key OR plucked 7-key) using
/// **EXACTLY the 7 saved controls with ZERO extra host ramps** (`bowPressure` is simply toggled
/// to the saved patch's `bowPressure` while a note is held, and `0.0` at note end).
fn render_seven_control_strings_no_ramps(
    call_notes: &[MidiNote],
    resp_notes: &[MidiNote],
    call_patch: [f32; 9],
    resp_patch: [f32; 9],
) -> (Vec<f32>, Vec<f32>, Vec<f32>) {
    let mut call_v = PluckedString::new(SR, call_patch);
    let mut resp_v = PluckedString::new(SR, resp_patch);
    let saved_bow_pressure = resp_patch[5];
    assert!(resp_v.set_parameter(5, 0.0)); // idle until first response note

    let call_ev: Vec<(usize, f32, f32)> = call_notes
        .iter()
        .map(|n| {
            (
                tick_to_frame(n.start_tick),
                midi_to_hz(n.midi),
                n.vel as f32 / 127.0,
            )
        })
        .collect();
    let resp_ev: Vec<(usize, usize, f32, f32)> = resp_notes
        .iter()
        .map(|n| {
            (
                tick_to_frame(n.start_tick),
                tick_to_frame(n.start_tick + n.len_ticks),
                midi_to_hz(n.midi),
                n.vel as f32 / 127.0,
            )
        })
        .collect();

    let mut mix_l = vec![0.0_f32; FOUR_BAR_FRAMES];
    let mut mix_r = vec![0.0_f32; FOUR_BAR_FRAMES];
    let mut resp_l = vec![0.0_f32; FOUR_BAR_FRAMES];
    let mut cl = [0.0_f32; BLOCK];
    let mut cr = [0.0_f32; BLOCK];
    let mut rl = [0.0_f32; BLOCK];
    let mut rr = [0.0_f32; BLOCK];
    let mut pos = 0usize;

    while pos < FOUR_BAR_FRAMES {
        let mut step = BLOCK.min(FOUR_BAR_FRAMES - pos);
        for &(s, _, _) in &call_ev {
            if s > pos && s < pos + step {
                step = s - pos;
            }
        }
        for &(s, e, _, _) in &resp_ev {
            if s > pos && s < pos + step {
                step = s - pos;
            }
            if e > pos && e < pos + step {
                step = e - pos;
            }
        }

        for &(s, hz, vel) in &call_ev {
            if s == pos {
                assert!(call_v.set_parameter(0, hz));
                call_v.pluck(vel);
            }
        }
        let mut bow_held = false;
        for &(s, e, hz, vel) in &resp_ev {
            if s == pos {
                assert!(resp_v.set_parameter(0, hz));
                if saved_bow_pressure <= 0.001 {
                    resp_v.pluck(vel);
                }
            }
            if pos >= s && pos < e {
                bow_held = true;
            }
        }
        // Raw 7-control switch ONLY — zero host swell ramps!
        assert!(resp_v.set_parameter(5, if bow_held { saved_bow_pressure } else { 0.0 }));

        call_v.process_planar(None, None, [&mut cl[..step], &mut cr[..step]]);
        resp_v.process_planar(None, None, [&mut rl[..step], &mut rr[..step]]);
        for i in 0..step {
            let l = cl[i] * 0.55 + rl[i] * 0.65;
            let r = cr[i] * 0.55 + rr[i] * 0.65;
            assert!(l.is_finite() && r.is_finite());
            assert!(l.abs() <= OFFLINE_STOP_PEAK && r.abs() <= OFFLINE_STOP_PEAK);
            mix_l[pos + i] = l;
            mix_r[pos + i] = r;
            resp_l[pos + i] = rl[i];
        }
        pos += step;
    }

    (mix_l, mix_r, resp_l)
}

fn rms(s: &[f32]) -> f32 {
    let e: f64 = s.iter().map(|&v| (v as f64) * (v as f64)).sum();
    (e / s.len().max(1) as f64).sqrt() as f32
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

#[test]
fn p76_p79_compact_two_phrase_demo_quarter_tokens_seven_ctrl_contrast_and_five_ctrl_texture() {
    let sec_a: Value = serde_json::from_str(
        &std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/fixtures/call_response_four_bar_v1.json"
        ))
        .expect("read P64 fixture"),
    )
    .unwrap();
    let ab: Value = serde_json::from_str(
        &std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/fixtures/call_response_eight_bar_ab_v1.json"
        ))
        .expect("read P68 fixture"),
    )
    .unwrap();

    // P76: Two memorable self-contained 4-bar phrases extracted from the 8-bar A/B fixtures.
    let (p1_call, p1_resp, p1_gran_cues) =
        extract_phrase_notes(sec_a["events"].as_array().unwrap(), 0);
    let (p2_call, p2_resp, p2_gran_cues) =
        extract_phrase_notes(ab["section_b_events"].as_array().unwrap(), FOUR_BAR_TICKS);

    let call_p1 = patch_from_json(&sec_a["initial_values"]["strings_call_plucked_7key"]);
    let resp_bow_p1 = patch_from_json(&sec_a["initial_values"]["strings_response_bowed_7key"]);
    let resp_pluck_p1 =
        patch_from_json(&sec_a["initial_values"]["strings_response_plucked_alt_7key"]);
    let call_p2 = apply_edits(
        call_p1,
        ab["seven_control_a_to_b_edits"]["strings_call_plucked_7key"]
            .as_array()
            .unwrap(),
    );
    let resp_bow_p2 = apply_edits(
        resp_bow_p1,
        ab["seven_control_a_to_b_edits"]["strings_response_bowed_7key"]
            .as_array()
            .unwrap(),
    );

    // P77: Exact 16-beat quarter-note MIDI token/rest grid for Studio Grains.
    let tokens_p1 = build_quarter_grain_tokens(&p1_gran_cues);
    let tokens_p2 = build_quarter_grain_tokens(&p2_gran_cues);
    assert_eq!(tokens_p1.len(), 16);
    assert_eq!(tokens_p2.len(), 16);
    let note_count_p1 = tokens_p1
        .iter()
        .filter(|t| matches!(t, GrainQuarterToken::Note { .. }))
        .count();
    let rest_count_p1 = tokens_p1
        .iter()
        .filter(|t| matches!(t, GrainQuarterToken::Rest { .. }))
        .count();
    assert_eq!((note_count_p1, rest_count_p1), (8, 8));

    // P78: Pluck vs Bow contrast using EXACTLY the 7 saved controls, ZERO extra host ramps.
    let (p1_bow_l, p1_bow_r, p1_bow_resp) =
        render_seven_control_strings_no_ramps(&p1_call, &p1_resp, call_p1, resp_bow_p1);
    let (_p1_plk_l, _p1_plk_r, p1_plk_resp) =
        render_seven_control_strings_no_ramps(&p1_call, &p1_resp, call_p1, resp_pluck_p1);
    let (p2_bow_l, p2_bow_r, _p2_bow_resp) =
        render_seven_control_strings_no_ramps(&p2_call, &p2_resp, call_p2, resp_bow_p2);

    // Bar 2 held response sustain window (frames 120_000 + 24_000..48_000):
    // Bowed 7-key patch sustains strongly without any host swell ramps vs Plucked 7-key decay!
    let bow_mid_rms = rms(&p1_bow_resp[144_000..168_000]);
    let plk_mid_rms = rms(&p1_plk_resp[144_000..168_000]);
    let p1_rms = rms(&p1_bow_l);
    let p2_rms = rms(&p2_bow_l);
    assert!(
        bow_mid_rms > plk_mid_rms * 5.0 && bow_mid_rms > 0.15,
        "7-control bowed sustain ({bow_mid_rms:.4}) must strongly contrast plucked ({plk_mid_rms:.4})"
    );
    assert!(p1_rms > 0.05 && p2_rms > p1_rms);

    // P79: Fit a real Granular texture response directly OVER the rendered Strings print using
    // ONLY the 5 supported Studio texture controls (`grainSize`, `density`, `position`, `pitch`,
    // `spray`) + default Hann window!
    // Slice a 450 ms (21,600-frame) resonant harmonic window straight from Bar 2 of Phrase 1's
    // rendered Strings print as the pre-cropped stereo source!
    let crop_start = 132_000usize;
    let crop_frames = 21_600usize; // 450 ms @ 48 kHz
    let mut print_tap = Vec::with_capacity(crop_frames * 2);
    for i in crop_start..crop_start + crop_frames {
        print_tap.push(p1_bow_l[i]);
        print_tap.push(p1_bow_r[i]);
    }
    let print_src =
        SharedStereoSource::from_interleaved(&print_tap, SR, SR, DEFAULT_MAX_SOURCE_FRAMES)
            .expect("valid print tap source");

    // 5 supported Studio texture controls ONLY (`size=64ms, density=32Hz, pos=0.25, pitch=+12st, spray=0.16`),
    // default Hann window, historical delayed onset (`GranulatorBehavior::default()`).
    let mut gp = GRAN_DEFAULTS;
    gp[0] = 64.0; // grainSize ms
    gp[1] = 32.0; // density Hz (31.25 ms playable onset without pre-roll)
    gp[2] = 0.25; // position
    gp[3] = 12.0; // pitch (+1 oct shimmer)
    gp[4] = 0.16; // spray
    gp[5] = 1.0; // wetMix
    gp[7] = 0.0; // default Hann
    gp[8] = 1.0; // Source mode
    gp[9] = 0.0; // pre-cropped
    gp[10] = 1.0;

    let mut gran = Granulator::new_source_only(SR, gp, print_src)
        .expect("gran")
        .with_behavior(GranulatorBehavior::default());

    let mut final_l = p1_bow_l.clone();
    let mut final_r = p1_bow_r.clone();
    let mut gran_stem_l = vec![0.0_f32; FOUR_BAR_FRAMES];
    let z = [0.0_f32; BLOCK];
    let mut gl = [0.0_f32; BLOCK];
    let mut gr = [0.0_f32; BLOCK];
    let mut active_until = 0usize;
    let mut gran_on = false;
    let mut pos = 0usize;

    while pos < FOUR_BAR_FRAMES {
        let mut step = BLOCK.min(FOUR_BAR_FRAMES - pos);
        for tok in &tokens_p1 {
            if let GrainQuarterToken::Note {
                tick, len_ticks, ..
            } = *tok
            {
                let s = tick_to_frame(tick);
                let e = tick_to_frame(tick + len_ticks);
                if s > pos && s < pos + step {
                    step = s - pos;
                }
                if e > pos && e < pos + step {
                    step = e - pos;
                }
            }
        }
        for tok in &tokens_p1 {
            if let GrainQuarterToken::Note {
                tick,
                len_ticks,
                position,
                ..
            } = *tok
                && tick_to_frame(tick) == pos
            {
                if !gran_on {
                    gran.reset_to(gp);
                    gran_on = true;
                }
                assert!(gran.set_parameter(2, position));
                active_until = tick_to_frame(tick + len_ticks);
            }
        }
        if gran_on && pos >= active_until {
            gran_on = false;
            gran.reset_to(gp);
        }

        if gran_on {
            gran.process_planar([&z[..step], &z[..step]], [&mut gl[..step], &mut gr[..step]]);
        } else {
            gl[..step].fill(0.0);
            gr[..step].fill(0.0);
        }
        for i in 0..step {
            gran_stem_l[pos + i] = gl[i];
            final_l[pos + i] += gl[i] * 0.42;
            final_r[pos + i] += gr[i] * 0.42;
            assert!(final_l[pos + i].abs() <= OFFLINE_STOP_PEAK);
            assert!(final_r[pos + i].abs() <= OFFLINE_STOP_PEAK);
        }
        pos += step;
    }

    let gran_bar2_rms = rms(&gran_stem_l[120_000..240_000]);
    let gran_bar1_rms = rms(&gran_stem_l[..120_000]);
    let p1_mix_hash = fnv1a_stereo(&final_l, &final_r);
    let p2_hash = fnv1a_stereo(&p2_bow_l, &p2_bow_r);

    println!(
        "P76_79_DEMO p1_rms={p1_rms:.4} p2_rms={p2_rms:.4} bow_vs_plk_mid=({bow_mid_rms:.4} vs {plk_mid_rms:.4}) gran_over_print_bar2_rms={gran_bar2_rms:.4} bar1_rest_rms={gran_bar1_rms:.5} p1_mix_hash={p1_mix_hash:#018x} p2_hash={p2_hash:#018x}"
    );
    assert_eq!(
        gran_bar1_rms, 0.0,
        "Bar 1 quarter tokens are Rest -> exact 0.0"
    );
    assert!(
        gran_bar2_rms > 0.02,
        "5-control granular texture over Strings print must be audible in Bar 2 (got {gran_bar2_rms})"
    );
}
