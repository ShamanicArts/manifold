//! P68–69: 8-bar A/B arrangement reusing `P64–67` (`call_response_four_bar_v1.json`) directly
//! as Section A (Bars 1–4) and transitioning at `tick 15,360` into Section B (Bars 5–8) via an
//! explicit note/tick/velocity and 7-control edit list (`call_response_eight_bar_ab_v1.json`).
//!
//! Pure upstream example/test/fixture evidence: zero production/DSP/ABI/pin changes, synthetic
//! media only, zero uploaded audio, zero unmonitored listening claims.

use manifold_pack_spectral::granulator::{
    DEFAULT_MAX_SOURCE_FRAMES, DEFAULTS as GRAN_DEFAULTS, Granulator, GranulatorBehavior,
    SharedStereoSource,
};
use manifold_pack_synth::plucked_string::{DEFAULTS as STRING_DEFAULTS, PluckedString};
use serde_json::Value;

const SR: f32 = 48_000.0;
const SRC_SR: f32 = 44_100.0;
const GRID_FRAMES: usize = 64;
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

fn midi_to_hz(midi: i32) -> f32 {
    440.0 * 2.0_f32.powf((midi as f32 - 69.0) / 12.0)
}

fn tick_to_frame(tick: u64, bpm: f64, ppq: u64) -> usize {
    let sec = (tick as f64 / ppq as f64) * (60.0 / bpm);
    (sec * SR as f64).round() as usize
}

fn patch_from_json(v: &Value) -> [f32; 9] {
    let mut p = STRING_DEFAULTS;
    for &(key, id) in SEVEN_KEYS {
        p[id] = v[key].as_f64().expect(key) as f32;
    }
    p[0] = 220.0;
    p[8] = 0.0;
    p
}

fn apply_seven_control_edits(base: [f32; 9], edits: &[Value]) -> [f32; 9] {
    assert_eq!(
        edits.len(),
        7,
        "edit list must account for all 7 saved controls"
    );
    let mut next = base;
    for edit in edits {
        let key = edit["key"].as_str().expect("key");
        let from = edit["from"].as_f64().expect("from") as f32;
        let to = edit["to"].as_f64().expect("to") as f32;
        let &(_, id) = SEVEN_KEYS
            .iter()
            .find(|&&(k, _)| k == key)
            .expect("valid 7-key");
        assert!(
            (base[id] - from).abs() < 1e-5,
            "transition edit `from` for {key} ({from}) must match Section A value ({})",
            base[id]
        );
        next[id] = to;
    }
    next
}

fn make_precrop_source(precrop: (f32, f32)) -> SharedStereoSource {
    let total_44k1 = 19_845usize;
    let mut pcm = vec![0.0_f32; total_44k1 * 2];
    for f in 0..total_44k1 {
        let t = f as f32 / SRC_SR;
        let env = (1.0 - (-t * 140.0).exp()) * (-t * 3.5).exp();
        let s = 0.24 * (2.0 * std::f32::consts::PI * 293.66 * t).sin()
            + 0.16 * (2.0 * std::f32::consts::PI * 440.0 * t).sin()
            + 0.10 * (2.0 * std::f32::consts::PI * 659.25 * t).cos();
        pcm[f * 2] = s * env;
        pcm[f * 2 + 1] = s * env * 0.94;
    }
    let s0 = ((precrop.0 * total_44k1 as f32).round() as usize).min(total_44k1);
    let s1 = ((precrop.1 * total_44k1 as f32).round() as usize).min(total_44k1);
    SharedStereoSource::from_interleaved(
        &pcm[s0 * 2..s1 * 2],
        SRC_SR,
        SR,
        DEFAULT_MAX_SOURCE_FRAMES,
    )
    .expect("valid precrop source")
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

fn rms_slice(s: &[f32]) -> f32 {
    let e: f64 = s.iter().map(|&v| (v as f64) * (v as f64)).sum();
    (e / s.len().max(1) as f64).sqrt() as f32
}

#[test]
fn p68_p69_eight_bar_ab_arrangement_reuses_p64_section_a_and_applies_transition_edits() {
    let sec_a_json: Value = serde_json::from_str(
        &std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/fixtures/call_response_four_bar_v1.json"
        ))
        .expect("read Section A fixture"),
    )
    .expect("parse Section A");
    let ab_json: Value = serde_json::from_str(
        &std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/fixtures/call_response_eight_bar_ab_v1.json"
        ))
        .expect("read 8-bar A/B fixture"),
    )
    .expect("parse 8-bar A/B");

    assert_eq!(
        ab_json["schema"].as_str(),
        Some("manifold.call_response_eight_bar_ab.v1")
    );
    assert_eq!(ab_json["bars"].as_u64(), Some(8));
    let bpm = ab_json["bpm"].as_f64().unwrap();
    let ppq = ab_json["ppq"].as_u64().unwrap();
    let trans_tick = ab_json["a_to_b_transition_tick"].as_u64().unwrap();
    assert_eq!(trans_tick, 15_360);

    // P69: Validate exact 7-control A -> B transition edits against Section A initial values.
    let call_a = patch_from_json(&sec_a_json["initial_values"]["strings_call_plucked_7key"]);
    let resp_a = patch_from_json(&sec_a_json["initial_values"]["strings_response_bowed_7key"]);
    let call_b = apply_seven_control_edits(
        call_a,
        ab_json["seven_control_a_to_b_edits"]["strings_call_plucked_7key"]
            .as_array()
            .unwrap(),
    );
    let resp_b = apply_seven_control_edits(
        resp_a,
        ab_json["seven_control_a_to_b_edits"]["strings_response_bowed_7key"]
            .as_array()
            .unwrap(),
    );

    // Collect combined ordered events: Section A (`0..15,360`) + Section B (`15,360..30,720`).
    let mut call_notes = Vec::new();
    let mut resp_notes = Vec::new();
    let mut gran_cues = Vec::new();
    let mut prev_tick = 0u64;
    let mut push_events = |arr: &[Value], min_tick: u64, max_tick: u64| {
        for ev in arr {
            let tick = ev["tick"].as_u64().unwrap();
            assert!(tick >= prev_tick && tick >= min_tick && tick < max_tick);
            prev_tick = tick;
            let lane = ev["lane"].as_str().unwrap();
            match ev["kind"].as_str().unwrap() {
                "note" => {
                    let s = tick_to_frame(tick, bpm, ppq);
                    let e = tick_to_frame(tick + ev["len"].as_u64().unwrap(), bpm, ppq);
                    let hz = midi_to_hz(ev["midi"].as_i64().unwrap() as i32);
                    let vel = ev["vel"].as_u64().unwrap() as f32 / 127.0;
                    if lane == "call" {
                        call_notes.push((s, e, hz, vel));
                    } else {
                        let bow_peak = ev["bow_peak"].as_f64().unwrap() as f32;
                        resp_notes.push((s, e, hz, vel, bow_peak));
                    }
                }
                "quarter_reply" => {
                    let beat_f = tick_to_frame(tick, bpm, ppq);
                    gran_cues.push((beat_f, ev["position"].as_f64().unwrap() as f32));
                }
                "editable_rest" => {}
                other => panic!("unexpected event kind: {other}"),
            }
        }
    };
    push_events(sec_a_json["events"].as_array().unwrap(), 0, 15_360);
    push_events(
        ab_json["section_b_events"].as_array().unwrap(),
        15_360,
        30_720,
    );

    // P68: Render full 8 bars (20.0 s = 960,000 frames @ 48 kHz) applying the 7-control edits
    // cleanly at the A -> B boundary (`frame 480,000`) with zero voice reset click!
    let total_frames = tick_to_frame(30_720, bpm, ppq);
    let trans_frame = tick_to_frame(trans_tick, bpm, ppq);
    let bar_frames = 120_000usize;
    assert_eq!(total_frames, 960_000);
    assert_eq!(trans_frame, 480_000);

    let g_cfg = &sec_a_json["initial_values"]["granular_reply_studio_compat"];
    let gran_src = make_precrop_source((
        g_cfg["precrop_frac"][0].as_f64().unwrap() as f32,
        g_cfg["precrop_frac"][1].as_f64().unwrap() as f32,
    ));
    let mut gran_p = GRAN_DEFAULTS;
    gran_p[0] = g_cfg["grainSize"].as_f64().unwrap() as f32;
    gran_p[1] = g_cfg["density"].as_f64().unwrap() as f32;
    gran_p[2] = 0.35;
    gran_p[3] = g_cfg["pitch"].as_f64().unwrap() as f32;
    gran_p[4] = g_cfg["spray"].as_f64().unwrap() as f32;
    gran_p[5] = 1.0;
    gran_p[7] = 0.0;
    gran_p[8] = 1.0;
    gran_p[9] = 0.0;
    gran_p[10] = 1.0;

    let mut call_v = PluckedString::new(SR, call_a);
    let mut resp_v = PluckedString::new(SR, resp_a);
    let mut gran_v = Granulator::new_source_only(SR, gran_p, gran_src)
        .expect("gran")
        .with_behavior(GranulatorBehavior {
            reset_seed: Some(12345),
            immediate_first_grain: false,
        });

    let mut mix_l = vec![0.0_f32; total_frames];
    let mut mix_r = vec![0.0_f32; total_frames];
    let zero = [0.0_f32; GRID_FRAMES];
    let mut cl = [0.0_f32; GRID_FRAMES];
    let mut cr = [0.0_f32; GRID_FRAMES];
    let mut rl = [0.0_f32; GRID_FRAMES];
    let mut rr = [0.0_f32; GRID_FRAMES];
    let mut gl = [0.0_f32; GRID_FRAMES];
    let mut gr = [0.0_f32; GRID_FRAMES];

    let mut transitioned = false;
    let mut gran_active = false;
    let mut gran_end_frame = 0usize;
    let mut pos = 0usize;
    while pos < total_frames {
        if !transitioned && pos >= trans_frame {
            for &(_, id) in SEVEN_KEYS {
                assert!(call_v.set_parameter(id as u32, call_b[id]));
                assert!(resp_v.set_parameter(id as u32, resp_b[id]));
            }
            transitioned = true;
        }
        let mut step = GRID_FRAMES.min(total_frames - pos);
        if pos < trans_frame && pos + step > trans_frame {
            step = trans_frame - pos;
        }
        for &(s, _, _, _) in &call_notes {
            if s > pos && s < pos + step {
                step = s - pos;
            }
        }
        for &(s, _, _, _, _) in &resp_notes {
            if s > pos && s < pos + step {
                step = s - pos;
            }
        }
        for &(trig, _) in &gran_cues {
            if trig > pos && trig < pos + step {
                step = trig - pos;
            }
        }

        for &(s, _, hz, vel) in &call_notes {
            if s == pos {
                assert!(call_v.set_parameter(0, hz));
                call_v.pluck(vel);
            }
        }
        let mut bow = 0.0_f32;
        for &(s, e, hz, vel, bow_peak) in &resp_notes {
            if s == pos {
                assert!(resp_v.set_parameter(0, hz));
                resp_v.pluck(0.22 * vel);
            }
            if pos >= s && pos < e {
                let rel = (pos - s) as f32 / (e - s).max(1) as f32;
                let env = if rel < 0.30 {
                    0.30 + (rel / 0.30) * 0.70
                } else if rel < 0.90 {
                    1.0 - ((rel - 0.30) / 0.60) * 0.25
                } else {
                    0.0
                };
                bow = bow_peak * env;
            }
        }
        assert!(resp_v.set_parameter(5, bow));

        for &(trig, p) in &gran_cues {
            if trig == pos {
                if !gran_active {
                    gran_v.reset_to(gran_p);
                    gran_active = true;
                }
                assert!(gran_v.set_parameter(2, p));
                gran_end_frame = trig + 28_000;
            }
        }
        if gran_active && pos >= gran_end_frame {
            gran_active = false;
            gran_v.reset_to(gran_p);
        }

        call_v.process_planar(None, None, [&mut cl[..step], &mut cr[..step]]);
        resp_v.process_planar(None, None, [&mut rl[..step], &mut rr[..step]]);
        if gran_active {
            gran_v.process_planar(
                [&zero[..step], &zero[..step]],
                [&mut gl[..step], &mut gr[..step]],
            );
        } else {
            gl[..step].fill(0.0);
            gr[..step].fill(0.0);
        }

        for i in 0..step {
            let idx = pos + i;
            let ml = cl[i] * 0.55 + rl[i] * 0.65 + gl[i] * 0.45;
            let mr = cr[i] * 0.55 + rr[i] * 0.65 + gr[i] * 0.45;
            assert!(ml.is_finite() && mr.is_finite());
            assert!(ml.abs() <= OFFLINE_STOP_PEAK && mr.abs() <= OFFLINE_STOP_PEAK);
            mix_l[idx] = ml;
            mix_r[idx] = mr;
        }
        pos += step;
    }

    // All 8 bars have active musical energy; Section B lift is measurably stronger than Section A.
    for bar in 0..8usize {
        let rms = rms_slice(&mix_l[bar * bar_frames..(bar + 1) * bar_frames]);
        assert!(rms > 0.02, "bar {} silent ({rms})", bar + 1);
    }
    let rms_a = rms_slice(&mix_l[..trans_frame]);
    let rms_b = rms_slice(&mix_l[trans_frame..]);
    let hash_8bar = fnv1a_stereo(&mix_l, &mix_r);
    println!(
        "P68_69_AB_RENDER hash={hash_8bar:#018x} rms_a={rms_a:.4} rms_b={rms_b:.4} call_notes={} resp_notes={} gran_cues={}",
        call_notes.len(),
        resp_notes.len(),
        gran_cues.len()
    );
    assert!(
        rms_b > rms_a,
        "Section B lift (rms={rms_b:.4}) should carry higher musical energy than Section A (rms={rms_a:.4})"
    );
}
