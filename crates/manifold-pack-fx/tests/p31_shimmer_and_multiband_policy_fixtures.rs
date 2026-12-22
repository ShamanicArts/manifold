//! P31a-b: Bounded offline render policy fixtures for `Shimmer` and `MultibandDynamics`.
//!
//! Covers:
//! - P31a (`manifold/shimmer`): bypass -> enable (`mix = 0 -> 1`) both with active pre-charged
//!   tank and after clean `reset()`, mid-tail `reset()`, offline tail/decay & `SleepGate`
//!   settlement, end-of-render truncation boundary magnitude vs settled zero, declared vs
//!   wet-impulse latency, and explicit unavailable meter (`meter(0) == None`).
//! - P31b (`manifold/multiband-dynamics`): bypass -> enable (`mix = 0 -> 1`) fast dry copy
//!   (noting LR4/env state persistence unless `reset()` is called), `reset()`, offline LR4 +
//!   envelope release tail & silent-sleep zeroing, end-of-render truncation vs settled zero,
//!   0-sample latency proof, declared `tail_samples() == None` vs real ring-out length, and
//!   explicit separation of observable downward GR (`< 0 dB`), upward OTT boost (`> 0 dB`),
//!   silence (`Some(0.0)`), and out-of-range band (`None`).
//!
//! Strict offline safety stop limit (`OFFLINE_STOP_PEAK = 4.0`), bounded synthetic signals,
//! zero audition/listening claims, zero DSP/ABI/production changes.

use manifold_node::{CustomNodeConfig, CustomNodeFactory};
use manifold_pack_fx::multiband_dynamics::MultibandDynamics;
use manifold_pack_fx::pack::{multiband_dynamics_factory, shimmer_factory};
use manifold_pack_fx::shimmer::Shimmer;
use serde_json::{Value, json};

const SR: f32 = 48_000.0;
const BLOCK: usize = 256;
const OFFLINE_STOP_PEAK: f32 = 4.0;

fn assert_bounded(left: &[f32], right: &[f32], context: &str) -> f32 {
    let mut peak = 0.0_f32;
    for &s in left.iter().chain(right.iter()) {
        assert!(s.is_finite(), "non-finite sample in {context}");
        let a = s.abs();
        assert!(
            a <= OFFLINE_STOP_PEAK,
            "offline safety ceiling breached in {context}: |sample|={a} > {OFFLINE_STOP_PEAK}"
        );
        peak = peak.max(a);
    }
    peak
}

fn round6(v: f32) -> f64 {
    ((v as f64) * 1_000_000.0).round() / 1_000_000.0
}

fn make_sine_burst(len: usize, freq_hz: f32, amp: f32) -> (Vec<f32>, Vec<f32>) {
    let mut l = vec![0.0_f32; len];
    let mut r = vec![0.0_f32; len];
    for i in 0..len {
        let ph = 2.0 * std::f32::consts::PI * freq_hz * (i as f32) / SR;
        // 5 ms cosine fade-in/out to avoid click artifacts.
        let fade = 240usize.min(len / 4).max(1);
        let env = if i < fade {
            0.5 - 0.5 * (std::f32::consts::PI * i as f32 / fade as f32).cos()
        } else if i + fade >= len {
            let rem = len - 1 - i;
            0.5 - 0.5 * (std::f32::consts::PI * rem as f32 / fade as f32).cos()
        } else {
            1.0
        };
        l[i] = amp * env * ph.sin();
        r[i] = amp * env * (ph + 0.35).sin();
    }
    (l, r)
}

fn make_multiband_burst(len: usize, amp_per_band: f32) -> (Vec<f32>, Vec<f32>) {
    let mut l = vec![0.0_f32; len];
    let mut r = vec![0.0_f32; len];
    for i in 0..len {
        let t = i as f32 / SR;
        let fade = 240usize.min(len / 4).max(1);
        let env = if i < fade {
            0.5 - 0.5 * (std::f32::consts::PI * i as f32 / fade as f32).cos()
        } else if i + fade >= len {
            let rem = len - 1 - i;
            0.5 - 0.5 * (std::f32::consts::PI * rem as f32 / fade as f32).cos()
        } else {
            1.0
        };
        let low = (2.0 * std::f32::consts::PI * 90.0 * t).sin();
        let mid = (2.0 * std::f32::consts::PI * 800.0 * t).sin();
        let high = (2.0 * std::f32::consts::PI * 6000.0 * t).sin();
        l[i] = amp_per_band * env * (low + mid + high);
        r[i] = amp_per_band * env * (low + mid * 0.9 + high);
    }
    (l, r)
}

fn measure_shimmer_policy() -> Value {
    let factory = shimmer_factory();
    let mut node = factory
        .prepare(&CustomNodeConfig::default(), SR, BLOCK)
        .expect("prepare shimmer");
    let declared_latency_samples = node.latency_samples();
    let declared_tail_samples = node.tail_samples();
    let meter_available = node.meter(0).is_some();
    node.reset();

    // 1. Real wet impulse onset (dry latency = 0; wet path has diffuser/FDN delay).
    let mut imp_node = Shimmer::new(SR, [0.35, 12.0, 0.30, 1.0, 0.0, 6000.0]);
    let mut imp_in_l = vec![0.0_f32; 2048];
    let mut imp_in_r = vec![0.0_f32; 2048];
    imp_in_l[0] = 0.5;
    imp_in_r[0] = 0.5;
    let mut imp_l = vec![0.0_f32; 2048];
    let mut imp_r = vec![0.0_f32; 2048];
    imp_node.process_planar([&imp_in_l, &imp_in_r], [&mut imp_l, &mut imp_r]);
    assert_bounded(&imp_l, &imp_r, "shimmer impulse");
    let wet_impulse_onset_frame = imp_l
        .iter()
        .zip(&imp_r)
        .position(|(&l, &r)| l.abs().max(r.abs()) > 1e-6)
        .expect("shimmer wet impulse must emerge within 2048 frames");

    // 2. Bypass -> enable (`mix = 0.0 -> 1.0`):
    //    (a) Active input while mix=0.0 passes dry bit-identically AND charges internal tank;
    //        enabling mix=1.0 without reset() reveals pre-charged wet tail on silence!
    //    (b) Calling reset() before enabling mix=1.0 on silence produces exact 0.0.
    let (burst_l, burst_r) = make_sine_burst(12_000, 220.0, 0.35);
    let zero_block = [0.0_f32; BLOCK];
    let mut out_l = [0.0_f32; BLOCK];
    let mut out_r = [0.0_f32; BLOCK];

    let mut bypass_warm = Shimmer::new(SR, [0.35, 12.0, 0.30, 0.0, 0.0, 6000.0]);
    let mut bypass_max_dry_err = 0.0_f32;
    for chunk in 0..(burst_l.len() / BLOCK) {
        let s = chunk * BLOCK;
        let e = s + BLOCK;
        bypass_warm.process_planar([&burst_l[s..e], &burst_r[s..e]], [&mut out_l, &mut out_r]);
        assert_bounded(&out_l, &out_r, "shimmer bypass");
        for i in 0..BLOCK {
            bypass_max_dry_err = bypass_max_dry_err
                .max((out_l[i] - burst_l[s + i]).abs())
                .max((out_r[i] - burst_r[s + i]).abs());
        }
    }
    assert!(bypass_warm.set_parameter(3, 1.0));
    let mut precharged_enable_peak = 0.0_f32;
    for _ in 0..8 {
        bypass_warm.process_planar([&zero_block, &zero_block], [&mut out_l, &mut out_r]);
        precharged_enable_peak =
            precharged_enable_peak.max(assert_bounded(&out_l, &out_r, "shimmer precharged enable"));
    }

    // Reset clears tank completely -> exact 0.0 on subsequent silence.
    bypass_warm.reset();
    bypass_warm.process_planar([&zero_block, &zero_block], [&mut out_l, &mut out_r]);
    let post_reset_peak = assert_bounded(&out_l, &out_r, "shimmer post-reset");

    // 3. Offline tail/decay & end-of-render truncation:
    //    Feed bounded 0.25 s 220 Hz burst at decay=0.35, shimmer=0.30, mix=1.0,
    //    then feed silence up to 10 s observing exact SleepGate zero-settlement frame
    //    and end-of-render truncation magnitude at +0.5 s vs +1.0 s vs settled.
    let mut tail_node = Shimmer::new(SR, [0.35, 12.0, 0.30, 1.0, 0.0, 6000.0]);
    let mut active_peak = 0.0_f32;
    for chunk in 0..(burst_l.len() / BLOCK) {
        let s = chunk * BLOCK;
        let e = s + BLOCK;
        tail_node.process_planar([&burst_l[s..e], &burst_r[s..e]], [&mut out_l, &mut out_r]);
        active_peak = active_peak.max(assert_bounded(&out_l, &out_r, "shimmer active"));
    }

    let max_tail_blocks = (SR as usize * 10) / BLOCK;
    let mut trunc_05s_boundary_peak = 0.0_f32;
    let mut trunc_10s_boundary_peak = 0.0_f32;
    let mut settled_zero_frame: Option<usize> = None;
    let mut last_nonzero_tail_frame = 0usize;
    let mut zero_run = 0usize;
    let block_05s = (SR as usize / 2) / BLOCK;
    let block_10s = (SR as usize) / BLOCK;

    for b in 0..max_tail_blocks {
        tail_node.process_planar([&zero_block, &zero_block], [&mut out_l, &mut out_r]);
        let bp = assert_bounded(&out_l, &out_r, "shimmer tail");
        if b == block_05s {
            trunc_05s_boundary_peak = bp;
        }
        if b == block_10s {
            trunc_10s_boundary_peak = bp;
        }
        if bp > 0.0 {
            last_nonzero_tail_frame = (b + 1) * BLOCK;
            zero_run = 0;
        } else {
            zero_run += 1;
            if zero_run == 4 && settled_zero_frame.is_none() {
                settled_zero_frame = Some((b + 1 - 3) * BLOCK);
            }
        }
    }

    json!({
        "type_id": "manifold/shimmer",
        "offline_stop_peak_limit": OFFLINE_STOP_PEAK,
        "declared_latency_samples": declared_latency_samples,
        "wet_impulse_onset_frame": wet_impulse_onset_frame,
        "declared_tail_samples": declared_tail_samples,
        "meter_available": meter_available,
        "bypass_max_dry_error": round6(bypass_max_dry_err),
        "bypass_charges_internal_tank": precharged_enable_peak > 0.01,
        "precharged_enable_peak": round6(precharged_enable_peak),
        "post_reset_silence_peak": round6(post_reset_peak),
        "active_burst_peak": round6(active_peak),
        "truncation_0_5s_block_peak": round6(trunc_05s_boundary_peak),
        "truncation_1_0s_block_peak": round6(trunc_10s_boundary_peak),
        "last_nonzero_tail_frame": last_nonzero_tail_frame,
        "settled_exact_zero_frame": settled_zero_frame,
    })
}

fn measure_multiband_policy() -> Value {
    let factory = multiband_dynamics_factory();
    let node = factory
        .prepare(&CustomNodeConfig::default(), SR, BLOCK)
        .expect("prepare multiband");
    let declared_latency_samples = node.latency_samples();
    let declared_tail_samples = node.tail_samples();
    let meter_band_count = (0..8).take_while(|&b| node.meter(b).is_some()).count();

    // 1. Real latency proof: single-sample impulse emerges at frame 0 (0-sample IIR LR4 latency).
    let mut imp_node = MultibandDynamics::new(SR);
    let mut imp_in_l = [0.0_f32; 64];
    let mut imp_in_r = [0.0_f32; 64];
    imp_in_l[0] = 0.5;
    imp_in_r[0] = 0.5;
    let mut imp_l = [0.0_f32; 64];
    let mut imp_r = [0.0_f32; 64];
    imp_node.process_planar([&imp_in_l, &imp_in_r], [&mut imp_l, &mut imp_r]);
    assert_bounded(&imp_l, &imp_r, "multiband impulse");
    let impulse_onset_frame = imp_l
        .iter()
        .zip(&imp_r)
        .position(|(&l, &r)| l.abs().max(r.abs()) > 1e-6)
        .expect("multiband impulse must emerge immediately");

    // 2. Observable GR vs OTT upward boost vs silence separation:
    let zero_block = [0.0_f32; BLOCK];
    let mut out_l = [0.0_f32; BLOCK];
    let mut out_r = [0.0_f32; BLOCK];

    // (a) Loud multi-band burst (amp=0.28 per band -> well above -18 dB threshold -> downward GR < 0 dB).
    let (loud_l, loud_r) = make_multiband_burst(12_000, 0.28);
    let mut mb_down = MultibandDynamics::new(SR);
    let mut loud_peak = 0.0_f32;
    for chunk in 0..(loud_l.len() / BLOCK) {
        let s = chunk * BLOCK;
        let e = s + BLOCK;
        mb_down.process_planar([&loud_l[s..e], &loud_r[s..e]], [&mut out_l, &mut out_r]);
        loud_peak = loud_peak.max(assert_bounded(&out_l, &out_r, "multiband loud"));
    }
    let loud_gr_db = [
        round6(mb_down.meter(0).unwrap()),
        round6(mb_down.meter(1).unwrap()),
        round6(mb_down.meter(2).unwrap()),
    ];

    // (b) Quiet multi-band burst (amp=0.005 per band -> below -18 dB threshold with upDepth=0.35 -> positive OTT boost > 0 dB).
    let (quiet_l, quiet_r) = make_multiband_burst(12_000, 0.005);
    let mut mb_up = MultibandDynamics::new(SR);
    for chunk in 0..(quiet_l.len() / BLOCK) {
        let s = chunk * BLOCK;
        let e = s + BLOCK;
        mb_up.process_planar([&quiet_l[s..e], &quiet_r[s..e]], [&mut out_l, &mut out_r]);
        assert_bounded(&out_l, &out_r, "multiband quiet");
    }
    let quiet_ott_boost_db = [
        round6(mb_up.meter(0).unwrap()),
        round6(mb_up.meter(1).unwrap()),
        round6(mb_up.meter(2).unwrap()),
    ];

    // (c) Bypass -> enable (`mix = 0.0 -> 1.0`):
    //     At `mix = 0.0`, fast dry copy outputs input bit-identically and zeroes `meter(0..3)`
    //     without clearing prior LR4/envelope state unless `reset()` is called.
    let mut mb_bypass = MultibandDynamics::new(SR);
    for chunk in 0..8 {
        let s = chunk * BLOCK;
        let e = s + BLOCK;
        mb_bypass.process_planar([&loud_l[s..e], &loud_r[s..e]], [&mut out_l, &mut out_r]);
    }
    assert!(mb_bypass.set_parameter(10, 0.0));
    let mut bypass_max_dry_err = 0.0_f32;
    mb_bypass.process_planar(
        [&loud_l[2048..2048 + BLOCK], &loud_r[2048..2048 + BLOCK]],
        [&mut out_l, &mut out_r],
    );
    for i in 0..BLOCK {
        bypass_max_dry_err = bypass_max_dry_err
            .max((out_l[i] - loud_l[2048 + i]).abs())
            .max((out_r[i] - loud_r[2048 + i]).abs());
    }
    let bypass_gr_db = [
        round6(mb_bypass.meter(0).unwrap()),
        round6(mb_bypass.meter(1).unwrap()),
        round6(mb_bypass.meter(2).unwrap()),
    ];
    // Re-enabling without reset() on silence still emits decaying LR4 ring-out!
    assert!(mb_bypass.set_parameter(10, 1.0));
    mb_bypass.process_planar([&zero_block, &zero_block], [&mut out_l, &mut out_r]);
    let reenable_without_reset_ring_peak =
        assert_bounded(&out_l, &out_r, "multiband reenable without reset");

    // Reset clears LR4 & envelope -> exact 0.0 output and 0.0 dB meters on silence.
    mb_bypass.reset();
    mb_bypass.process_planar([&zero_block, &zero_block], [&mut out_l, &mut out_r]);
    let post_reset_silence_peak = assert_bounded(&out_l, &out_r, "multiband post-reset");
    let post_reset_gr_db = [
        round6(mb_bypass.meter(0).unwrap()),
        round6(mb_bypass.meter(1).unwrap()),
        round6(mb_bypass.meter(2).unwrap()),
    ];

    // 3. Offline tail/decay (LR4 + envelope release) & end-of-render truncation:
    //    Continue `mb_down` (freshly driven by loud multi-band burst) into silence until
    //    both audio output and `meter(0..3)` settle permanently to exact 0.0.
    //    Note: LR4 audio decays to 0.0 well before `env` finishes its 90 ms release; as `env`
    //    falls through the [-32 dB, -62 dB] OTT upward window, `meter(0..3)` transiently reads
    //    positive boost on silent audio until `env <= 2e-5` triggers silent-sleep!
    let mut trunc_block0_peak = 0.0_f32;
    let mut last_nonzero_audio_frame = 0usize;
    let mut last_nonzero_meter_frame = 0usize;
    let mut meter_positive_after_audio_zero = false;
    let max_tail_blocks = (SR as usize * 3) / BLOCK;
    for b in 0..max_tail_blocks {
        mb_down.process_planar([&zero_block, &zero_block], [&mut out_l, &mut out_r]);
        let bp = assert_bounded(&out_l, &out_r, "multiband tail");
        if b == 0 {
            trunc_block0_peak = bp;
        }
        let frame_end = (b + 1) * BLOCK;
        if bp > 0.0 {
            last_nonzero_audio_frame = frame_end;
        }
        let max_pos_gr = (0..3)
            .map(|band| mb_down.meter(band).unwrap())
            .fold(0.0_f32, f32::max);
        let gr_active = (0..3).any(|band| mb_down.meter(band).unwrap().abs() > 0.0);
        if gr_active {
            last_nonzero_meter_frame = frame_end;
        }
        if bp == 0.0 && max_pos_gr > 0.5 {
            meter_positive_after_audio_zero = true;
        }
    }
    let audio_settled_zero_frame = last_nonzero_audio_frame + BLOCK;
    let meter_settled_zero_frame = last_nonzero_meter_frame + BLOCK;
    let settled_gr_db = [
        round6(mb_down.meter(0).unwrap()),
        round6(mb_down.meter(1).unwrap()),
        round6(mb_down.meter(2).unwrap()),
    ];

    json!({
        "type_id": "manifold/multiband-dynamics",
        "offline_stop_peak_limit": OFFLINE_STOP_PEAK,
        "declared_latency_samples": declared_latency_samples,
        "measured_impulse_onset_frame": impulse_onset_frame,
        "declared_tail_samples": declared_tail_samples,
        "meter_band_count": meter_band_count,
        "meter_out_of_range_is_none": node.meter(3).is_none(),
        "bypass_max_dry_error": round6(bypass_max_dry_err),
        "bypass_gr_db": bypass_gr_db,
        "bypass_retains_lr4_state_until_reset": reenable_without_reset_ring_peak > 1e-4,
        "reenable_without_reset_ring_peak": round6(reenable_without_reset_ring_peak),
        "post_reset_silence_peak": round6(post_reset_silence_peak),
        "post_reset_gr_db": post_reset_gr_db,
        "loud_burst_output_peak": round6(loud_peak),
        "loud_downward_gr_db": loud_gr_db,
        "quiet_upward_ott_gr_db": quiet_ott_boost_db,
        "truncation_immediate_tail_block_peak": round6(trunc_block0_peak),
        "last_nonzero_audio_frame": last_nonzero_audio_frame,
        "audio_settled_exact_zero_frame": audio_settled_zero_frame,
        "last_nonzero_meter_frame": last_nonzero_meter_frame,
        "meter_settled_exact_zero_frame": meter_settled_zero_frame,
        "meter_reenters_ott_window_during_silent_release": meter_positive_after_audio_zero,
        "settled_silence_gr_db": settled_gr_db,
    })
}

fn build_policy_fixture() -> Value {
    json!({
        "schema": "manifold.shimmer_multiband_policy.v1",
        "sample_rate_hz": SR,
        "block_size": BLOCK,
        "offline_stop_peak_limit": OFFLINE_STOP_PEAK,
        "shimmer": measure_shimmer_policy(),
        "multiband_dynamics": measure_multiband_policy(),
    })
}

#[test]
fn p31_shimmer_and_multiband_policy_fixture_and_invariants() {
    let generated = build_policy_fixture();
    let fixture_path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/fixtures/shimmer_multiband_policy_v1.json"
    );
    let committed: Value = serde_json::from_str(
        &std::fs::read_to_string(fixture_path).expect("read shimmer_multiband_policy_v1.json"),
    )
    .expect("parse shimmer_multiband_policy_v1.json");
    assert_eq!(
        generated, committed,
        "live Shimmer/Multiband policy measurements drifted from committed fixture"
    );

    // Assert key policy invariants directly against parsed JSON fields:
    let sh = &committed["shimmer"];
    assert_eq!(sh["declared_latency_samples"].as_u64(), Some(0));
    assert_eq!(sh["wet_impulse_onset_frame"].as_u64(), Some(0));
    assert_eq!(sh["declared_tail_samples"].as_u64(), Some(384_000));
    assert_eq!(sh["meter_available"].as_bool(), Some(false));
    assert_eq!(sh["bypass_max_dry_error"].as_f64(), Some(0.0));
    assert_eq!(sh["bypass_charges_internal_tank"].as_bool(), Some(true));
    assert_eq!(sh["post_reset_silence_peak"].as_f64(), Some(0.0));
    assert!(sh["truncation_0_5s_block_peak"].as_f64().unwrap() > 1e-3);
    assert!(sh["settled_exact_zero_frame"].as_u64().is_some());

    let mb = &committed["multiband_dynamics"];
    assert_eq!(mb["declared_latency_samples"].as_u64(), Some(0));
    assert_eq!(mb["measured_impulse_onset_frame"].as_u64(), Some(0));
    assert_eq!(mb["declared_tail_samples"].as_u64(), Some(0));
    assert_eq!(mb["meter_band_count"].as_u64(), Some(3));
    assert_eq!(mb["meter_out_of_range_is_none"].as_bool(), Some(true));
    assert_eq!(mb["bypass_max_dry_error"].as_f64(), Some(0.0));
    assert_eq!(
        mb["bypass_retains_lr4_state_until_reset"].as_bool(),
        Some(true)
    );
    assert_eq!(mb["post_reset_silence_peak"].as_f64(), Some(0.0));
    for band in 0..3 {
        assert!(
            mb["loud_downward_gr_db"][band].as_f64().unwrap() < -0.5,
            "loud band {band} must show negative downward GR dB"
        );
        assert!(
            mb["quiet_upward_ott_gr_db"][band].as_f64().unwrap() > 0.5,
            "quiet band {band} must show positive upward OTT boost dB"
        );
        assert_eq!(
            mb["settled_silence_gr_db"][band].as_f64(),
            Some(0.0),
            "settled silence band {band} must report exact 0.0 dB"
        );
    }
    assert!(mb["truncation_immediate_tail_block_peak"].as_f64().unwrap() > 1e-4);
    assert_eq!(
        mb["meter_reenters_ott_window_during_silent_release"].as_bool(),
        Some(true)
    );
    assert!(
        mb["meter_settled_exact_zero_frame"].as_u64().unwrap()
            > mb["audio_settled_exact_zero_frame"].as_u64().unwrap()
    );
}
