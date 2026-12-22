//! P32a-c: Precision sample-index vs block-boundary matrix for `Shimmer` and `MultibandDynamics`.
//!
//! Additive to P31 (`fixtures/shimmer_multiband_policy_v1.json` remains untouched); pins
//! `fixtures/shimmer_multiband_precision_v1.json`:
//! - P32a: Explicitly disambiguates `last_nonzero_block_end_exclusive` (`(b + 1) * BLOCK`) vs
//!   exact inclusive `last_nonzero_lr_sample_index` vs exact `first_sustained_silence_sample_index`
//!   (sample immediately after the final nonzero LR sample through the observation cap).
//! - P32b: Measures `MultibandDynamics` audio vs meter settling across sample rates
//!   (`44.1 / 48 / 96 kHz`), crossover/release extremes (`60/9000 Hz, 10 ms` vs `600/900 Hz, 800 ms`),
//!   and uneven trailing blocks (`[256, 137, 73, 19]`), verifying exact sample-index semantics.
//! - P32c: Measures `Shimmer` cold start vs dry-precharged (`mix 0 -> 1` without `reset()`) vs
//!   `reset()` tails across rates (`44.1 / 48 / 96 kHz`) and decay extremes (resolving `decay=0.35`
//!   vs cap-hitting `decay=0.92, shimmer=0.80`) with explicit `observation_cap_samples` and
//!   `tail_unresolved_at_cap` flag (`OFFLINE_STOP_PEAK = 4.0`, zero audition).
//!
//! Pure upstream test/fixture evidence: zero DSP/ABI/production changes.

use manifold_pack_fx::multiband_dynamics::MultibandDynamics;
use manifold_pack_fx::shimmer::Shimmer;
use serde_json::{Value, json};

const OFFLINE_STOP_PEAK: f32 = 4.0;

fn round6(v: f32) -> f64 {
    ((v as f64) * 1_000_000.0).round() / 1_000_000.0
}

fn check_bounded(left: &[f32], right: &[f32], ctx: &str) -> f32 {
    let mut peak = 0.0_f32;
    for &s in left.iter().chain(right.iter()) {
        assert!(s.is_finite(), "non-finite sample in {ctx}");
        let a = s.abs();
        assert!(
            a <= OFFLINE_STOP_PEAK,
            "offline stop ceiling breached in {ctx}: {a} > {OFFLINE_STOP_PEAK}"
        );
        peak = peak.max(a);
    }
    peak
}

fn make_sine_burst(sr: f32, dur_sec: f32, freq_hz: f32, amp: f32) -> (Vec<f32>, Vec<f32>) {
    let len = (sr * dur_sec).round() as usize;
    let fade = ((sr * 0.005).round() as usize).min(len / 4).max(1);
    let mut l = vec![0.0_f32; len];
    let mut r = vec![0.0_f32; len];
    for i in 0..len {
        let ph = 2.0 * std::f32::consts::PI * freq_hz * (i as f32) / sr;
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

fn make_multiband_burst(sr: f32, dur_sec: f32, amp_per_band: f32) -> (Vec<f32>, Vec<f32>) {
    let len = (sr * dur_sec).round() as usize;
    let fade = ((sr * 0.005).round() as usize).min(len / 4).max(1);
    let mut l = vec![0.0_f32; len];
    let mut r = vec![0.0_f32; len];
    for i in 0..len {
        let t = i as f32 / sr;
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

struct TailObservation {
    observation_cap_samples: usize,
    last_nonzero_block_end_exclusive: Option<usize>,
    last_nonzero_lr_sample_index: Option<usize>,
    first_sustained_silence_sample_index: Option<usize>,
    tail_unresolved_at_cap: bool,
    residual_peak_at_cap: f32,
    last_nonzero_meter_block_end_exclusive: Option<usize>,
    meter_unresolved_at_cap: bool,
}

fn observe_multiband_tail(
    mb: &mut MultibandDynamics,
    cap_samples: usize,
    block_pattern: &[usize],
) -> TailObservation {
    let max_bs = *block_pattern.iter().max().unwrap();
    let zero = vec![0.0_f32; max_bs];
    let mut out_l = vec![0.0_f32; max_bs];
    let mut out_r = vec![0.0_f32; max_bs];

    let mut cursor = 0usize;
    let mut pat_idx = 0usize;
    let mut last_nz_block_end: Option<usize> = None;
    let mut last_nz_sample: Option<usize> = None;
    let mut last_nz_meter_block_end: Option<usize> = None;
    let mut last_block_peak = 0.0_f32;
    let mut last_block_meter_active = false;

    while cursor < cap_samples {
        let n = block_pattern[pat_idx % block_pattern.len()].min(cap_samples - cursor);
        pat_idx += 1;
        mb.process_planar([&zero[..n], &zero[..n]], [&mut out_l[..n], &mut out_r[..n]]);
        let bp = check_bounded(&out_l[..n], &out_r[..n], "p32 multiband tail");
        last_block_peak = bp;
        if bp > 0.0 {
            last_nz_block_end = Some(cursor + n);
            for i in (0..n).rev() {
                if out_l[i] != 0.0 || out_r[i] != 0.0 {
                    last_nz_sample = Some(cursor + i);
                    break;
                }
            }
        }
        let meter_active = (0..3).any(|b| mb.meter(b).unwrap().abs() > 0.0);
        last_block_meter_active = meter_active;
        if meter_active {
            last_nz_meter_block_end = Some(cursor + n);
        }
        cursor += n;
    }

    let tail_unresolved_at_cap = last_block_peak > 0.0;
    let first_sustained_silence_sample_index = if tail_unresolved_at_cap {
        None
    } else {
        Some(last_nz_sample.map_or(0, |idx| idx + 1))
    };

    TailObservation {
        observation_cap_samples: cap_samples,
        last_nonzero_block_end_exclusive: last_nz_block_end,
        last_nonzero_lr_sample_index: last_nz_sample,
        first_sustained_silence_sample_index,
        tail_unresolved_at_cap,
        residual_peak_at_cap: last_block_peak,
        last_nonzero_meter_block_end_exclusive: last_nz_meter_block_end,
        meter_unresolved_at_cap: last_block_meter_active,
    }
}

fn observe_shimmer_tail(
    sh: &mut Shimmer,
    cap_samples: usize,
    block_size: usize,
) -> TailObservation {
    let zero = vec![0.0_f32; block_size];
    let mut out_l = vec![0.0_f32; block_size];
    let mut out_r = vec![0.0_f32; block_size];

    let mut cursor = 0usize;
    let mut last_nz_block_end: Option<usize> = None;
    let mut last_nz_sample: Option<usize> = None;
    let mut last_block_peak = 0.0_f32;

    while cursor < cap_samples {
        let n = block_size.min(cap_samples - cursor);
        sh.process_planar([&zero[..n], &zero[..n]], [&mut out_l[..n], &mut out_r[..n]]);
        let bp = check_bounded(&out_l[..n], &out_r[..n], "p32 shimmer tail");
        last_block_peak = bp;
        if bp > 0.0 {
            last_nz_block_end = Some(cursor + n);
            for i in (0..n).rev() {
                if out_l[i] != 0.0 || out_r[i] != 0.0 {
                    last_nz_sample = Some(cursor + i);
                    break;
                }
            }
        }
        cursor += n;
    }

    let tail_unresolved_at_cap = last_block_peak > 0.0;
    let first_sustained_silence_sample_index = if tail_unresolved_at_cap {
        None
    } else {
        Some(last_nz_sample.map_or(0, |idx| idx + 1))
    };

    TailObservation {
        observation_cap_samples: cap_samples,
        last_nonzero_block_end_exclusive: last_nz_block_end,
        last_nonzero_lr_sample_index: last_nz_sample,
        first_sustained_silence_sample_index,
        tail_unresolved_at_cap,
        residual_peak_at_cap: last_block_peak,
        last_nonzero_meter_block_end_exclusive: None,
        meter_unresolved_at_cap: false,
    }
}

fn drive_mb(mb: &mut MultibandDynamics, l: &[f32], r: &[f32], block_pattern: &[usize]) {
    let max_bs = *block_pattern.iter().max().unwrap();
    let mut ol = vec![0.0_f32; max_bs];
    let mut or = vec![0.0_f32; max_bs];
    let mut cursor = 0usize;
    let mut pat_idx = 0usize;
    while cursor < l.len() {
        let n = block_pattern[pat_idx % block_pattern.len()].min(l.len() - cursor);
        pat_idx += 1;
        mb.process_planar(
            [&l[cursor..cursor + n], &r[cursor..cursor + n]],
            [&mut ol[..n], &mut or[..n]],
        );
        check_bounded(&ol[..n], &or[..n], "p32 multiband drive");
        cursor += n;
    }
}

fn drive_shimmer(sh: &mut Shimmer, l: &[f32], r: &[f32], block_size: usize) {
    let mut ol = vec![0.0_f32; block_size];
    let mut or = vec![0.0_f32; block_size];
    let mut cursor = 0usize;
    while cursor < l.len() {
        let n = block_size.min(l.len() - cursor);
        sh.process_planar(
            [&l[cursor..cursor + n], &r[cursor..cursor + n]],
            [&mut ol[..n], &mut or[..n]],
        );
        check_bounded(&ol[..n], &or[..n], "p32 shimmer drive");
        cursor += n;
    }
}

fn obs_to_json(obs: &TailObservation, include_meter: bool) -> Value {
    let mut obj = json!({
        "observation_cap_samples": obs.observation_cap_samples,
        "last_nonzero_block_end_exclusive": obs.last_nonzero_block_end_exclusive,
        "last_nonzero_lr_sample_index": obs.last_nonzero_lr_sample_index,
        "first_sustained_silence_sample_index": obs.first_sustained_silence_sample_index,
        "tail_unresolved_at_cap": obs.tail_unresolved_at_cap,
        "residual_peak_at_cap": round6(obs.residual_peak_at_cap),
    });
    if include_meter {
        obj["last_nonzero_meter_block_end_exclusive"] =
            json!(obs.last_nonzero_meter_block_end_exclusive);
        obj["meter_unresolved_at_cap"] = json!(obs.meter_unresolved_at_cap);
    }
    obj
}

fn build_precision_fixture() -> Value {
    // 1. MultibandDynamics precision matrix across rates, crossover/release extremes,
    //    and uniform vs uneven trailing block partitions.
    let mut mb_cases = Vec::new();
    let mb_configs = [
        (
            "default_44100_uniform256",
            44_100.0_f32,
            160.0_f32,
            2500.0_f32,
            90.0_f32,
            &[256usize][..],
            3.0_f32,
        ),
        (
            "default_48000_uniform256",
            48_000.0,
            160.0,
            2500.0,
            90.0,
            &[256][..],
            3.0,
        ),
        (
            "default_48000_uneven_tail",
            48_000.0,
            160.0,
            2500.0,
            90.0,
            &[256, 137, 73, 19][..],
            3.0,
        ),
        (
            "default_96000_uniform256",
            96_000.0,
            160.0,
            2500.0,
            90.0,
            &[256][..],
            3.0,
        ),
        (
            "extreme_wide_fast_release_48000",
            48_000.0,
            60.0,
            9000.0,
            10.0,
            &[256][..],
            3.0,
        ),
        (
            "extreme_narrow_slow_release_48000",
            48_000.0,
            600.0,
            900.0,
            800.0,
            &[256][..],
            3.0,
        ),
    ];
    for (label, sr, lo_hz, hi_hz, rel_ms, pattern, cap_sec) in mb_configs {
        let (bl, br) = make_multiband_burst(sr, 0.25, 0.28);
        let mut mb = MultibandDynamics::new(sr);
        assert!(mb.set_parameter(0, lo_hz));
        assert!(mb.set_parameter(1, hi_hz));
        assert!(mb.set_parameter(6, rel_ms));
        drive_mb(&mut mb, &bl, &br, pattern);
        let cap_samples = (sr * cap_sec).round() as usize;
        let obs = observe_multiband_tail(&mut mb, cap_samples, pattern);
        mb_cases.push(json!({
            "case": label,
            "sample_rate_hz": sr,
            "low_xover_hz": lo_hz,
            "high_xover_hz": hi_hz,
            "release_ms": rel_ms,
            "block_pattern": pattern,
            "tail": obs_to_json(&obs, true),
        }));
    }

    // 2. Shimmer precision matrix: cold start (fresh mix=1.0) vs dry-precharged (mix=0->1)
    //    vs reset() across 44.1 / 48 / 96 kHz and moderate (resolving) vs high-decay (unresolved at cap).
    let mut sh_cases = Vec::new();
    for sr in [44_100.0_f32, 48_000.0, 96_000.0] {
        let (bl, br) = make_sine_burst(sr, 0.25, 220.0, 0.35);
        let cap_samples = (sr * 3.0).round() as usize;

        // Cold start (moderate decay=0.35, shimmer=0.30 -> resolves within 3 s cap).
        let mut cold = Shimmer::new(sr, [0.35, 12.0, 0.30, 1.0, 0.0, 6000.0]);
        drive_shimmer(&mut cold, &bl, &br, 256);
        let cold_obs = observe_shimmer_tail(&mut cold, cap_samples, 256);

        // Dry-precharged (mix=0.0 during burst, then mix=1.0 into silence without reset()).
        let mut pre = Shimmer::new(sr, [0.35, 12.0, 0.30, 0.0, 0.0, 6000.0]);
        drive_shimmer(&mut pre, &bl, &br, 256);
        assert!(pre.set_parameter(3, 1.0));
        let pre_obs = observe_shimmer_tail(&mut pre, cap_samples, 256);

        // Reset mid-tail (must immediately report zero nonzero samples, first silence = 0).
        let mut rst = Shimmer::new(sr, [0.35, 12.0, 0.30, 1.0, 0.0, 6000.0]);
        drive_shimmer(&mut rst, &bl, &br, 256);
        rst.reset();
        let rst_obs = observe_shimmer_tail(&mut rst, (sr * 0.25).round() as usize, 256);

        sh_cases.push(json!({
            "sample_rate_hz": sr,
            "decay": 0.35,
            "shimmer": 0.30,
            "cold_start": obs_to_json(&cold_obs, false),
            "dry_precharged_enable": obs_to_json(&pre_obs, false),
            "post_reset": obs_to_json(&rst_obs, false),
        }));
    }

    // Explicit unresolved-tail witness at 48 kHz: high decay=0.92, shimmer=0.80 under a 2.0 s cap.
    let (bl48, br48) = make_sine_burst(48_000.0, 0.25, 220.0, 0.35);
    let mut long_tail = Shimmer::new(48_000.0, [0.92, 12.0, 0.80, 1.0, 0.0, 6000.0]);
    drive_shimmer(&mut long_tail, &bl48, &br48, 256);
    let long_obs = observe_shimmer_tail(&mut long_tail, 96_000, 256);

    json!({
        "schema": "manifold.shimmer_multiband_precision.v1",
        "offline_stop_peak_limit": OFFLINE_STOP_PEAK,
        "index_definitions": {
            "last_nonzero_block_end_exclusive": "cursor_end_of_final_block_containing_any_nonzero_sample",
            "last_nonzero_lr_sample_index": "exact_inclusive_0_based_sample_index_of_final_nonzero_L_or_R_sample",
            "first_sustained_silence_sample_index": "last_nonzero_lr_sample_index_plus_1_when_resolved_before_cap_else_null"
        },
        "multiband_dynamics_cases": mb_cases,
        "shimmer_rate_cases": sh_cases,
        "shimmer_unresolved_cap_witness": {
            "sample_rate_hz": 48_000.0,
            "decay": 0.92,
            "shimmer": 0.80,
            "tail": obs_to_json(&long_obs, false),
        }
    })
}

#[test]
fn p32_shimmer_and_multiband_precision_fixture_and_invariants() {
    let generated = build_precision_fixture();
    let fixture_path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/fixtures/shimmer_multiband_precision_v1.json"
    );
    let committed: Value = serde_json::from_str(
        &std::fs::read_to_string(fixture_path).expect("read shimmer_multiband_precision_v1.json"),
    )
    .expect("parse shimmer_multiband_precision_v1.json");
    assert_eq!(
        generated, committed,
        "live P32 precision matrix drifted from committed shimmer_multiband_precision_v1.json"
    );

    // P32a/b invariants on parsed Multiband cases:
    let mb_cases = committed["multiband_dynamics_cases"].as_array().unwrap();
    assert_eq!(mb_cases.len(), 6);
    for case in mb_cases {
        let name = case["case"].as_str().unwrap();
        let tail = &case["tail"];
        let last_sample = tail["last_nonzero_lr_sample_index"].as_u64().unwrap();
        let block_end = tail["last_nonzero_block_end_exclusive"].as_u64().unwrap();
        let first_sil = tail["first_sustained_silence_sample_index"]
            .as_u64()
            .unwrap();
        assert_eq!(
            tail["tail_unresolved_at_cap"].as_bool(),
            Some(false),
            "{name}: audio tail should resolve within cap"
        );
        assert!(
            last_sample < block_end,
            "{name}: exact inclusive last nonzero sample ({last_sample}) must be strictly < block-end-exclusive ({block_end})"
        );
        assert_eq!(
            first_sil,
            last_sample + 1,
            "{name}: first sustained silence sample must equal last_nonzero_lr_sample_index + 1"
        );
    }

    // Uneven vs uniform 48 kHz Multiband: `flush_denormals()` runs at block boundaries,
    // so shorter uneven blocks flush tiny LR4 tail states slightly earlier than uniform 256-sample
    // blocks (pinning exact block-boundary dependence rather than assuming partition invariance!).
    let mb_48_unif = &mb_cases[1]["tail"];
    let mb_48_uneven = &mb_cases[2]["tail"];
    assert!(
        mb_48_uneven["last_nonzero_lr_sample_index"]
            .as_u64()
            .unwrap()
            < mb_48_unif["last_nonzero_lr_sample_index"].as_u64().unwrap(),
        "more frequent per-block denormal flush on uneven trailing blocks settles audio slightly earlier"
    );

    // Wide/fast release (60/9000 Hz, 10 ms): meter settles BEFORE audio (`2816 < 4864`)!
    let mb_fast = &mb_cases[4]["tail"];
    assert_eq!(mb_fast["tail_unresolved_at_cap"].as_bool(), Some(false));
    assert_eq!(mb_fast["meter_unresolved_at_cap"].as_bool(), Some(false));
    assert!(
        mb_fast["last_nonzero_meter_block_end_exclusive"]
            .as_u64()
            .unwrap()
            < mb_fast["first_sustained_silence_sample_index"]
                .as_u64()
                .unwrap(),
        "fast 10ms release with 60Hz LR4 settles meter BEFORE audio finishes ringing"
    );

    // Narrow/slow release (600/900 Hz, 800 ms): audio settles rapidly (1024), while meter
    // remains unresolved at the 3.0 s cap!
    let mb_slow = &mb_cases[5]["tail"];
    assert_eq!(mb_slow["tail_unresolved_at_cap"].as_bool(), Some(false));
    assert_eq!(mb_slow["meter_unresolved_at_cap"].as_bool(), Some(true));

    // P32c invariants on Shimmer rate matrix and unresolved-cap witness:
    let sh_cases = committed["shimmer_rate_cases"].as_array().unwrap();
    assert_eq!(sh_cases.len(), 3);
    for case in sh_cases {
        let cold = &case["cold_start"];
        let pre = &case["dry_precharged_enable"];
        let rst = &case["post_reset"];
        assert_eq!(cold["tail_unresolved_at_cap"].as_bool(), Some(false));
        assert_eq!(pre["tail_unresolved_at_cap"].as_bool(), Some(false));
        assert!(pre["last_nonzero_lr_sample_index"].as_u64().unwrap() > 1000);
        // Post-reset produces zero nonzero samples -> first sustained silence is sample 0!
        assert!(rst["last_nonzero_lr_sample_index"].is_null());
        assert_eq!(
            rst["first_sustained_silence_sample_index"].as_u64(),
            Some(0)
        );
        assert_eq!(rst["tail_unresolved_at_cap"].as_bool(), Some(false));
    }

    let unresolved = &committed["shimmer_unresolved_cap_witness"]["tail"];
    assert_eq!(unresolved["tail_unresolved_at_cap"].as_bool(), Some(true));
    assert!(unresolved["first_sustained_silence_sample_index"].is_null());
    assert!(unresolved["residual_peak_at_cap"].as_f64().unwrap() > 1e-5);
}
