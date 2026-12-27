//! Multi-pack Rust-DSP → Blood sweep + Equivalence Oracle across 4 official Manifold packs.
//!
//! Takes 22 REAL, unmodified production Rust files straight from `manifold-pack-fx`,
//! `manifold-pack-synth`, `manifold-pack-daw`, and `manifold-pack-spatial`:
//!   1. `mid_side.rs`          (`manifold/mid-side` — pure linear stereo DSP)
//!   2. `noise_gate.rs`        (`manifold/noise-gate` — hysteresis + sidechain + dB meter)
//!   3. `transient_shaper.rs`  (`manifold/transient-shaper` — `[f32; 4]` arrays + `fast_exp2` + dual envelopes)
//!   4. `compressor.rs`        (`manifold/compressor` — `[f32; 12]` + `fast_lin_to_db`/`fast_db_to_lin` + sidechain)
//!   5. `allpass.rs`           (`manifold/allpass` — stereo Catmull-Rom `Ring` delay lines + `Clock` + `SleepGate`)
//!   6. `comb.rs`              (`manifold/comb` — 4 `Ring` delay lines + `Clock` + `SleepGate`)
//!   7. `stereo_delay.rs`      (`manifold/stereo-delay` — 16-param stereo delay + `Ring` + `DcBlocker` + `soft_ceiling` + ducking + ping-pong)
//!   8. `bitcrusher.rs`        (`manifold/bit-crusher` — bit/rate reduction + dual-input sidechain logic modes)
//!   9. `stereo_widener.rs`    (`manifold/stereo-widener` — same-file `Copy` helper structs `HpCoeffs` + `HpStage` LR4 bass-mono + correlation meter)
//!  10. `reverse_delay.rs`     (`manifold/reverse-delay` — same-file `Copy` `Grain` struct + `Ring` + `fast_sin_unit` + `let ... else`)
//!  11. `chaos_osc.rs`         (`manifold/chaos-osc` — 0-input synth generator + `[Audio, Control]` dual output + RK2 Lorenz/Rössler/Chua/Rungler)
//!  12. `analog_filter.rs`     (`manifold/analog-filter` — 4-topology ZDF Moog/303/MS-20/SEM + audio-rate FM)
//!  13. `resonator.rs`         (`manifold/resonator` — Cytomic TPT SVF `f64` resonator + `from_fn` + `OptHelper`)
//!  14. `loudness_meter.rs`    (`manifold/loudness-meter` — ITU-R BS.1770-4 / EBU R128 + 4x cubic true peak + 8-band meter)
//!  15. `channel_strip.rs`     (`manifold/channel-strip` — DAW console strip + 3 stereo outputs + 5-band meter)
//!  16. `foa_rotator.rs`       (`manifold/foa-rotator` — First-Order Ambisonics 4-ch contiguous ACN/SN3D 3D rotator)
//!  17. `foa_decoder.rs`       (`manifold/foa-decoder` — First-Order Ambisonics → Front/Rear Stereo dual-band max-rE decoder)
//!  18. `bus_mixer.rs`         (`manifold/bus-mixer` — 8-stereo-input DAW summing bus mixer + 33 params + 4-band meter)
//!  19. `crossfade_router.rs`  (`manifold/crossfade-router` — 4-stereo-input equal-power A/B/C/D monitor controller)
//!  20. `foa_mixer.rs`         (`manifold/foa-mixer` — 4-bus First-Order Ambisonics soundfield mixer)
//!  21. `modal_bank.rs`        (`manifold/modal-bank` — 16-mode coupled physical-modeling resonator bank, 6 built-in geometries)
//!  22. `convolver.rs`         (`manifold/convolver` — FFT/partitioned convolution → cleanly declined → KeepRust)
//!
//! For each lowered node:
//!   - Emits standalone Blood `manifold-node-v1` package with `@overflow(wrap)` and `@budget(max_heap_allocs: 0)`
//!   - Runs `blood test` (proving zero heap allocs & zero buffer copies in `process_planar`)
//!   - Builds BOTH native `.so` (`--opt 3`) AND `wasm32` `.wasm` (`--opt 3`)
//!   - Loads the `.so` via `BloodDynamicPack` and runs all 7 deterministic Equivalence Oracle scenarios
//!     + ABBA native timing against the REAL `manifold-pack-fx` Rust factory
//!   - Emits `promotion-manifest.json`!
//!
//! Run with:
//! ```sh
//! export PATH="$HOME/.blood/bin:$PATH"
//! cargo run --release -p manifold-blood --example lower_pack_fx
//! ```

use std::path::{Path, PathBuf};
use std::process::Command;

use manifold_blood::{
    BloodDynamicPack, CtorArgBinding, DeploymentTarget, LowerBufferedOutputsSpec, LowerCommandSpec,
    LowerConfig, LowerMeterSpec, LowerPartialResourceSpec, LowerPartialsInputHook, LowerPostCtor,
    LowerResourceSpec, LowerStereoPcmResourceSpec, LowerTailSpec, OracleThresholds, PromotionEntry,
    PromotionManifest, evaluate_equivalence, lower_rust_dsp_to_blood,
    lower_rust_dsp_to_blood_oversampled,
};
use manifold_node::custom_node::CustomNodeFactory;

fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf()
}

fn blood_bin() -> String {
    if let Ok(home) = std::env::var("HOME") {
        let p = PathBuf::from(home).join(".blood/bin/blood");
        if p.exists() {
            return p.to_string_lossy().into_owned();
        }
    }
    "blood".to_string()
}

fn compile_and_verify(
    label: &str,
    rust_src: &str,
    cfg: &LowerConfig<'_>,
    rust_factory: &dyn CustomNodeFactory,
    out_root: &Path,
    manifest: &mut PromotionManifest,
) {
    compile_and_verify_with_os(label, rust_src, cfg, None, rust_factory, out_root, manifest);
}

fn compile_and_verify_with_os(
    label: &str,
    rust_src: &str,
    cfg: &LowerConfig<'_>,
    oversample_default: Option<u32>,
    rust_factory: &dyn CustomNodeFactory,
    out_root: &Path,
    manifest: &mut PromotionManifest,
) {
    let filter = std::env::var("MANIFOLD_BLOOD_ONLY").ok();
    if let Some(ref f) = filter
        && !f
            .split(',')
            .any(|tok| cfg.spec.type_id.contains(tok.trim()))
    {
        return;
    }
    println!("\n============================================================");
    println!("Lowering `{}` ({})", cfg.spec.type_id, label);
    let lowered_res = if let Some(def_factor) = oversample_default {
        lower_rust_dsp_to_blood_oversampled(rust_src, cfg, def_factor)
    } else {
        lower_rust_dsp_to_blood(rust_src, cfg)
    };
    let lowered = match lowered_res {
        Ok(pkg) => pkg,
        Err(err) => {
            println!("  [DECLINED -> KEEP RUST] {err}");
            return;
        }
    };

    let pkg_dir = out_root.join(&lowered.package_name);
    lowered
        .write_to_dir(&pkg_dir)
        .expect("write generated Blood package");
    println!(
        "  [LOWERED] {} lines of Blood -> {}",
        lowered.lib_blood.lines().count(),
        pkg_dir.join("src/lib.blood").display()
    );

    let blood = blood_bin();
    let test_out = Command::new(&blood)
        .arg("test")
        .current_dir(&pkg_dir)
        .output()
        .expect("run blood test");
    if !test_out.status.success() {
        eprintln!(
            "blood test failed for {}:\n{}\n{}",
            cfg.spec.type_id,
            String::from_utf8_lossy(&test_out.stdout),
            String::from_utf8_lossy(&test_out.stderr)
        );
        std::process::exit(1);
    }
    println!(
        "  [BLOOD TEST @budget(0 alloc)] {}",
        String::from_utf8_lossy(&test_out.stdout).trim()
    );

    let so_path = pkg_dir.join(format!("lib{}.so", lowered.package_name));
    let build_so = Command::new(&blood)
        .args([
            "build",
            &format!("{}.root", lowered.package_name),
            "--emit",
            "cdylib",
            "--opt",
            "3",
            "-o",
            so_path.to_str().unwrap(),
        ])
        .current_dir(&pkg_dir)
        .output()
        .expect("run blood build cdylib");
    if !build_so.status.success() {
        eprintln!(
            "blood build cdylib failed:\n{}\n{}",
            String::from_utf8_lossy(&build_so.stdout),
            String::from_utf8_lossy(&build_so.stderr)
        );
        std::process::exit(1);
    }

    let wasm_path = pkg_dir.join(format!("{}.wasm", lowered.package_name));
    let build_wasm = Command::new(&blood)
        .args([
            "build",
            &format!("{}.root", lowered.package_name),
            "--emit",
            "cdylib",
            "--target",
            "wasm32-unknown-unknown",
            "--opt",
            "3",
            "-o",
            wasm_path.to_str().unwrap(),
        ])
        .current_dir(&pkg_dir)
        .output()
        .expect("run blood build wasm");
    if !build_wasm.status.success() {
        eprintln!(
            "blood build wasm failed:\n{}\n{}",
            String::from_utf8_lossy(&build_wasm.stdout),
            String::from_utf8_lossy(&build_wasm.stderr)
        );
        std::process::exit(1);
    }
    let wasm_bytes = std::fs::metadata(&wasm_path).map(|m| m.len()).unwrap_or(0);
    let so_bytes = std::fs::metadata(&so_path).map(|m| m.len()).unwrap_or(0);
    println!(
        "  [BUILT] native .so = {:.1} KB | wasm32 .wasm = {:.1} KB",
        so_bytes as f64 / 1024.0,
        wasm_bytes as f64 / 1024.0
    );

    let pack = unsafe { BloodDynamicPack::open(&so_path) }.expect("dlopen auto-lowered Blood .so");
    let blood_factory = pack
        .factories()
        .into_iter()
        .next()
        .expect("lowered Blood factory");

    let report = evaluate_equivalence(
        rust_factory,
        &blood_factory,
        48_000.0,
        OracleThresholds::default(),
    );

    let run_stereo = |node: &mut dyn manifold_node::custom_node::CustomNode,
                      in_l: &[f32],
                      in_r: &[f32],
                      out_l: &mut [f32],
                      out_r: &mut [f32]| {
        let mut in_left: [&[f32]; manifold_node::custom_node::MAX_CUSTOM_PORTS] =
            [&[]; manifold_node::custom_node::MAX_CUSTOM_PORTS];
        let mut in_right: [&[f32]; manifold_node::custom_node::MAX_CUSTOM_PORTS] =
            [&[]; manifold_node::custom_node::MAX_CUSTOM_PORTS];
        in_left[0] = in_l;
        in_right[0] = in_r;
        let mut extra: [Vec<f32>; 0] = [];
        let mut ctx = manifold_node::custom_node::CustomProcessCtx::new(
            in_l.len(),
            48_000.0,
            in_l.len(),
            1,
            [manifold_node::SignalKind::Audio; manifold_node::custom_node::MAX_CUSTOM_PORTS],
            in_left,
            in_right,
            1,
            [manifold_node::SignalKind::Audio; manifold_node::custom_node::MAX_CUSTOM_PORTS],
            out_l,
            out_r,
            &mut extra,
        );
        node.process(&mut ctx);
    };

    // For oversampled nodes, also verify all 4 explicit `oversample` configs `{1, 2, 4, 8}`
    // (latency, tail, live state handoff including 8x > 4096 B, and audio parity)!
    if oversample_default.is_some() {
        let mut os_summary = Vec::new();
        for os_factor in [1u32, 2, 4, 8] {
            let os_cfg = manifold_node::custom_node::CustomNodeConfig::new()
                .with("oversample", f64::from(os_factor));
            let mut rn = rust_factory
                .prepare(&os_cfg, 48_000.0, 128)
                .expect("prepare rust oversample");
            let mut bn = blood_factory
                .prepare(&os_cfg, 48_000.0, 128)
                .expect("prepare blood oversample");
            assert_eq!(
                rn.latency_samples(),
                bn.latency_samples(),
                "{} {os_factor}x latency mismatch: rust={}, blood={}",
                cfg.spec.type_id,
                rn.latency_samples(),
                bn.latency_samples()
            );
            assert_eq!(
                rn.tail_samples(),
                bn.tail_samples(),
                "{} {os_factor}x tail mismatch: rust={:?}, blood={:?}",
                cfg.spec.type_id,
                rn.tail_samples(),
                bn.tail_samples()
            );
            let mut in_l = [0.0f32; 128];
            let mut in_r = [0.0f32; 128];
            let mut rl = [0.0f32; 128];
            let mut rr = [0.0f32; 128];
            let mut bl = [0.0f32; 128];
            let mut br = [0.0f32; 128];
            let mut max_d = 0.0f32;
            for blk in 0..4 {
                for i in 0..128 {
                    let t = (blk * 128 + i) as f32 / 48_000.0;
                    in_l[i] = 0.65 * (std::f32::consts::TAU * 220.0 * t).sin();
                    in_r[i] = 0.55 * (std::f32::consts::TAU * 330.0 * t).cos();
                }
                run_stereo(&mut *rn, &in_l, &in_r, &mut rl, &mut rr);
                run_stereo(&mut *bn, &in_l, &in_r, &mut bl, &mut br);
                for i in 0..128 {
                    max_d = max_d.max((rl[i] - bl[i]).abs()).max((rr[i] - br[i]).abs());
                }
            }
            assert!(
                max_d <= 1e-4,
                "{} {os_factor}x audio mismatch: max_diff={max_d:.3e}",
                cfg.spec.type_id
            );
            // Verify live state handoff across matching factor (including 8x > 4096 B!)
            if rust_factory.capabilities().transfers_live_state {
                let mut rn2 = rust_factory
                    .prepare(&os_cfg, 48_000.0, 128)
                    .expect("prepare rust oversample B");
                let mut bn2 = blood_factory
                    .prepare(&os_cfg, 48_000.0, 128)
                    .expect("prepare blood oversample B");
                assert_eq!(
                    rn2.transfer_state_from(&mut *rn, &[]),
                    bn2.transfer_state_from(&mut *bn, &[]),
                    "{} {os_factor}x live state handoff mismatch",
                    cfg.spec.type_id
                );
                run_stereo(&mut *rn2, &in_l, &in_r, &mut rl, &mut rr);
                run_stereo(&mut *bn2, &in_l, &in_r, &mut bl, &mut br);
                for i in 0..128 {
                    max_d = max_d.max((rl[i] - bl[i]).abs()).max((rr[i] - br[i]).abs());
                }
                assert!(
                    max_d <= 1e-4,
                    "{} {os_factor}x post-handoff audio mismatch: max_diff={max_d:.3e}",
                    cfg.spec.type_id
                );
            }
            os_summary.push(format!(
                "{os_factor}x(lat={},max={max_d:.2e})",
                bn.latency_samples()
            ));
        }
        println!("  [OVERSAMPLE 1x/2x/4x/8x] {}", os_summary.join(" | "));
    }

    // Exercise zero-latency empty `F32Buf`/`U64Buf` sentinel + `truePeak` bool JSON config
    // paths on compiled Blood (`{ lookaheadMs: 0, truePeak: 0 }` and `{ lookaheadMs: 0, truePeak: 1 }`).
    if cfg.spec.type_id == "manifold/limiter" {
        let mut cfg_summary = Vec::new();
        for (label, la_ms, tp) in [
            ("la=0,tp=0", 0.0_f64, 0.0_f64),
            ("la=0,tp=1", 0.0_f64, 1.0_f64),
            ("la=5,tp=0", 5.0_f64, 0.0_f64),
        ] {
            let lim_cfg = manifold_node::custom_node::CustomNodeConfig::new()
                .with("lookaheadMs", la_ms)
                .with("truePeak", tp);
            let mut rn = rust_factory
                .prepare(&lim_cfg, 48_000.0, 128)
                .expect("prepare rust limiter config");
            let mut bn = blood_factory
                .prepare(&lim_cfg, 48_000.0, 128)
                .expect("prepare blood limiter config");
            assert_eq!(
                rn.latency_samples(),
                bn.latency_samples(),
                "limiter {label} latency mismatch: rust={}, blood={}",
                rn.latency_samples(),
                bn.latency_samples()
            );
            assert_eq!(
                rn.tail_samples(),
                bn.tail_samples(),
                "limiter {label} tail mismatch: rust={:?}, blood={:?}",
                rn.tail_samples(),
                bn.tail_samples()
            );
            assert!(rn.set_parameter(0, -6.0));
            assert!(bn.set_parameter(0, -6.0));
            let mut in_l = [0.0f32; 128];
            let mut in_r = [0.0f32; 128];
            let mut rl = [0.0f32; 128];
            let mut rr = [0.0f32; 128];
            let mut bl = [0.0f32; 128];
            let mut br = [0.0f32; 128];
            let mut max_d = 0.0f32;
            for blk in 0..4 {
                for i in 0..128 {
                    let t = (blk * 128 + i) as f32 / 48_000.0;
                    in_l[i] = 1.4 * (std::f32::consts::TAU * 440.0 * t).sin();
                    in_r[i] = 1.2 * (std::f32::consts::TAU * 660.0 * t).cos();
                }
                run_stereo(&mut *rn, &in_l, &in_r, &mut rl, &mut rr);
                run_stereo(&mut *bn, &in_l, &in_r, &mut bl, &mut br);
                for i in 0..128 {
                    max_d = max_d.max((rl[i] - bl[i]).abs()).max((rr[i] - br[i]).abs());
                }
            }
            let r_gr = rn.meter(0).unwrap_or(f32::NAN);
            let b_gr = bn.meter(0).unwrap_or(f32::NAN);
            assert!(
                (r_gr - b_gr).abs() <= 1e-4,
                "limiter {label} meter mismatch: rust={r_gr}, blood={b_gr}"
            );
            assert!(
                max_d <= 1e-4,
                "limiter {label} audio mismatch: max_diff={max_d:.3e}"
            );
            cfg_summary.push(format!(
                "{label}(lat={},gr={b_gr:.2}dB,max={max_d:.2e})",
                bn.latency_samples()
            ));
        }
        println!("  [LIMITER CONFIGS] {}", cfg_summary.join(" | "));
    }

    println!("  [ORACLE SCENARIOS vs real manifold-pack-fx Rust factory]");
    for sc in &report.scenarios {
        println!(
            "    [{status}] {name:<28} samples={samples:<6} max={max:.3e} rel={rel:.3e} rms={rms:.3e}{err}",
            status = if sc.passed { "PASS" } else { "FAIL" },
            name = sc.name,
            samples = sc.samples_compared,
            max = sc.max_abs_diff,
            rel = sc.max_rel_diff,
            rms = sc.rms_diff,
            err = sc
                .failure_reason
                .as_ref()
                .map(|r| format!("  ({r})"))
                .unwrap_or_default(),
        );
    }
    if let Some(t) = report.timing {
        println!(
            "    [ABBA] rust={:.2} ns/fr | blood={:.2} ns/fr | speedup={:.2}x",
            t.rust_ns_per_frame, t.blood_ns_per_frame, t.speedup
        );
    }
    let mut host_entry = PromotionEntry::from_report(DeploymentTarget::current_host(), &report);
    if host_entry.decision.is_blood() {
        let rel = format!("{}/lib{}.so", lowered.package_name, lowered.package_name);
        if let Ok(digest) = manifold_blood::pack_loader::sha256_file_hex(&out_root.join(&rel)) {
            host_entry = host_entry.with_sha256(digest);
        }
        host_entry = host_entry.with_artifact(rel);
    }
    println!(
        "  [DECISION on {}] => `{}` ({})",
        host_entry.target.as_str(),
        host_entry.decision.backend_name(),
        host_entry.decision.reason()
    );
    manifest.push(host_entry);
}

fn main() {
    let root = workspace_root();
    let out_root = std::env::var("MANIFOLD_BLOOD_LOWER_OUT")
        .map(PathBuf::from)
        .unwrap_or_else(|_| {
            std::env::temp_dir().join(format!("manifold-blood-lowered-{}", std::process::id()))
        });
    std::fs::create_dir_all(&out_root).expect("create output dir");

    let mut manifest = PromotionManifest::new();

    // 1. manifold/mid-side
    let mid_side_src =
        std::fs::read_to_string(root.join("crates/manifold-pack-fx/src/mid_side.rs")).unwrap();
    let mid_side_rust = manifold_pack_fx::pack::mid_side_factory();
    compile_and_verify(
        "crates/manifold-pack-fx/src/mid_side.rs",
        &mid_side_src,
        &LowerConfig {
            struct_name: Some("MidSide"),
            ctor_args: vec![
                CtorArgBinding {
                    config_key: Some("mode".into()),
                    default_blood: "0u32".into(),
                    blood_type: "u32".into(),
                    clamp_range: Some((0.0, 1.0)),
                },
                CtorArgBinding {
                    config_key: Some("width".into()),
                    default_blood: "1.0f32".into(),
                    blood_type: "f32".into(),
                    clamp_range: None,
                },
            ],
            ..LowerConfig::for_factory("lowered_mid_side", &mid_side_rust)
        },
        &mid_side_rust,
        &out_root,
        &mut manifest,
    );

    // 2. manifold/noise-gate
    let noise_gate_src =
        std::fs::read_to_string(root.join("crates/manifold-pack-fx/src/noise_gate.rs")).unwrap();
    let noise_gate_rust = manifold_pack_fx::pack::noise_gate_factory();
    compile_and_verify(
        "crates/manifold-pack-fx/src/noise_gate.rs",
        &noise_gate_src,
        &LowerConfig {
            struct_name: Some("NoiseGate"),
            meter_method: Some("gain_reduction_db"),
            ..LowerConfig::for_factory("lowered_noise_gate", &noise_gate_rust)
        },
        &noise_gate_rust,
        &out_root,
        &mut manifest,
    );

    // 3. manifold/transient-shaper
    let ts_src =
        std::fs::read_to_string(root.join("crates/manifold-pack-fx/src/transient_shaper.rs"))
            .unwrap();
    let ts_rust = manifold_pack_fx::pack::transient_shaper_factory();
    compile_and_verify(
        "crates/manifold-pack-fx/src/transient_shaper.rs",
        &ts_src,
        &LowerConfig {
            struct_name: Some("TransientShaper"),
            ctor_args: vec![CtorArgBinding {
                config_key: None,
                default_blood: "DEFAULTS".into(),
                blood_type: "[f32; 4]".into(),
                clamp_range: None,
            }],
            meter_method: Some("meter"),
            ..LowerConfig::for_factory("lowered_transient_shaper", &ts_rust)
        },
        &ts_rust,
        &out_root,
        &mut manifest,
    );

    // 4. manifold/compressor
    let comp_src =
        std::fs::read_to_string(root.join("crates/manifold-pack-fx/src/compressor.rs")).unwrap();
    let comp_rust = manifold_pack_fx::pack::compressor_factory();
    compile_and_verify(
        "crates/manifold-pack-fx/src/compressor.rs",
        &comp_src,
        &LowerConfig {
            struct_name: Some("Compressor"),
            ctor_args: vec![CtorArgBinding {
                config_key: None,
                default_blood: "fn_defaults()".into(),
                blood_type: "[f32; 12]".into(),
                clamp_range: None,
            }],
            meter_method: Some("gain_reduction_db"),
            ..LowerConfig::for_factory("lowered_compressor", &comp_rust)
        },
        &comp_rust,
        &out_root,
        &mut manifest,
    );

    // 5. manifold/allpass (stereo Ring delay lines + Clock + SleepGate!)
    let ap_src =
        std::fs::read_to_string(root.join("crates/manifold-pack-fx/src/allpass.rs")).unwrap();
    let ap_rust = manifold_pack_fx::pack::allpass_factory();
    compile_and_verify(
        "crates/manifold-pack-fx/src/allpass.rs",
        &ap_src,
        &LowerConfig {
            struct_name: Some("Allpass"),
            ctor_args: vec![
                CtorArgBinding {
                    config_key: Some("maxDelayMs".into()),
                    default_blood: "2000.0f32".into(),
                    blood_type: "f32".into(),
                    clamp_range: None,
                },
                CtorArgBinding {
                    config_key: None,
                    default_blood: "DEFAULTS".into(),
                    blood_type: "[f32; 2]".into(),
                    clamp_range: None,
                },
            ],
            tail: LowerTailSpec::Seconds(4.0),
            ..LowerConfig::for_factory("lowered_allpass", &ap_rust)
        },
        &ap_rust,
        &out_root,
        &mut manifest,
    );

    // 6. manifold/comb (4 Ring delay lines + Clock + SleepGate!)
    let comb_src =
        std::fs::read_to_string(root.join("crates/manifold-pack-fx/src/comb.rs")).unwrap();
    let comb_rust = manifold_pack_fx::pack::comb_factory();
    compile_and_verify(
        "crates/manifold-pack-fx/src/comb.rs",
        &comb_src,
        &LowerConfig {
            struct_name: Some("Comb"),
            ctor_args: vec![
                CtorArgBinding {
                    config_key: Some("maxDelayMs".into()),
                    default_blood: "2000.0f32".into(),
                    blood_type: "f32".into(),
                    clamp_range: None,
                },
                CtorArgBinding {
                    config_key: None,
                    default_blood: "DEFAULTS".into(),
                    blood_type: "[f32; 4]".into(),
                    clamp_range: None,
                },
            ],
            tail: LowerTailSpec::Seconds(4.0),
            ..LowerConfig::for_factory("lowered_comb", &comb_rust)
        },
        &comb_rust,
        &out_root,
        &mut manifest,
    );

    // 7. manifold/stereo-delay (16-param stereo Ring + Clock + DcBlocker + soft_ceiling + ducking + ping-pong!)
    let sd_src =
        std::fs::read_to_string(root.join("crates/manifold-pack-fx/src/stereo_delay.rs")).unwrap();
    let sd_rust = manifold_pack_fx::pack::stereo_delay_factory();
    compile_and_verify(
        "crates/manifold-pack-fx/src/stereo_delay.rs",
        &sd_src,
        &LowerConfig {
            struct_name: Some("StereoDelay"),
            ctor_args: vec![CtorArgBinding {
                config_key: None,
                default_blood: "fn_defaults()".into(),
                blood_type: "[f32; 16]".into(),
                clamp_range: None,
            }],
            tail: LowerTailSpec::Seconds(4.0),
            ..LowerConfig::for_factory("lowered_stereo_delay", &sd_rust)
        },
        &sd_rust,
        &out_root,
        &mut manifest,
    );

    // 8. manifold/bit-crusher (5-param bit/rate crusher + dual-input sidechain logic modes!)
    let bc_src =
        std::fs::read_to_string(root.join("crates/manifold-pack-fx/src/bitcrusher.rs")).unwrap();
    let bc_rust = manifold_pack_fx::pack::bit_crusher_factory();
    compile_and_verify(
        "crates/manifold-pack-fx/src/bitcrusher.rs",
        &bc_src,
        &LowerConfig {
            struct_name: Some("BitCrusher"),
            ctor_args: vec![CtorArgBinding {
                config_key: None,
                default_blood: "DEFAULTS".into(),
                blood_type: "[f32; 5]".into(),
                clamp_range: None,
            }],
            ..LowerConfig::for_factory("lowered_bit_crusher", &bc_rust)
        },
        &bc_rust,
        &out_root,
        &mut manifest,
    );

    // 9. manifold/stereo-widener (same-file Copy helper structs HpCoeffs + HpStage + correlation meter)
    let sw_src =
        std::fs::read_to_string(root.join("crates/manifold-pack-fx/src/stereo_widener.rs"))
            .unwrap();
    let sw_rust = manifold_pack_fx::pack::stereo_widener_factory();
    compile_and_verify(
        "crates/manifold-pack-fx/src/stereo_widener.rs",
        &sw_src,
        &LowerConfig {
            struct_name: Some("StereoWidener"),
            ctor_args: vec![CtorArgBinding {
                config_key: None,
                default_blood: "DEFAULTS".into(),
                blood_type: "[f32; 3]".into(),
                clamp_range: None,
            }],
            meter_method: Some("correlation"),
            ..LowerConfig::for_factory("lowered_stereo_widener", &sw_rust)
        },
        &sw_rust,
        &out_root,
        &mut manifest,
    );

    // 10. manifold/reverse-delay (same-file Copy Grain struct + Ring + fast_sin_unit + let-else)
    let rd_src =
        std::fs::read_to_string(root.join("crates/manifold-pack-fx/src/reverse_delay.rs")).unwrap();
    let rd_rust = manifold_pack_fx::pack::reverse_delay_factory();
    compile_and_verify(
        "crates/manifold-pack-fx/src/reverse_delay.rs",
        &rd_src,
        &LowerConfig {
            struct_name: Some("ReverseDelay"),
            ctor_args: vec![CtorArgBinding {
                config_key: None,
                default_blood: "DEFAULTS".into(),
                blood_type: "[f32; 4]".into(),
                clamp_range: None,
            }],
            tail: LowerTailSpec::Seconds(4.0),
            ..LowerConfig::for_factory("lowered_reverse_delay", &rd_rust)
        },
        &rd_rust,
        &out_root,
        &mut manifest,
    );

    // 11. manifold/chaos-osc (0-input synth generator + [Audio, Control] dual output + infinite tail)
    let co_src =
        std::fs::read_to_string(root.join("crates/manifold-pack-synth/src/chaos_osc.rs")).unwrap();
    let co_rust = manifold_pack_synth::pack::chaos_osc_factory();
    compile_and_verify(
        "crates/manifold-pack-synth/src/chaos_osc.rs",
        &co_src,
        &LowerConfig {
            struct_name: Some("ChaosOsc"),
            tail: LowerTailSpec::Infinite,
            ..LowerConfig::for_factory("lowered_chaos_osc", &co_rust)
        },
        &co_rust,
        &out_root,
        &mut manifest,
    );

    // 12. manifold/analog-filter (4-topology ZDF Moog/303/MS-20/SEM + audio-rate FM)
    let af_src =
        std::fs::read_to_string(root.join("crates/manifold-pack-fx/src/analog_filter.rs")).unwrap();
    let af_rust = manifold_pack_fx::pack::analog_filter_factory();
    compile_and_verify(
        "crates/manifold-pack-fx/src/analog_filter.rs",
        &af_src,
        &LowerConfig {
            struct_name: Some("AnalogFilter"),
            ctor_args: vec![CtorArgBinding {
                config_key: None,
                default_blood: "DEFAULTS".into(),
                blood_type: "[f32; 8]".into(),
                clamp_range: None,
            }],
            tail: LowerTailSpec::Seconds(0.5),
            ..LowerConfig::for_factory("lowered_analog_filter", &af_rust)
        },
        &af_rust,
        &out_root,
        &mut manifest,
    );

    // 13. manifold/resonator (Cytomic TPT SVF f64 resonator + from_fn + OptHelper + dynamic ch indexing)
    let res_src =
        std::fs::read_to_string(root.join("crates/manifold-pack-fx/src/resonator.rs")).unwrap();
    let res_rust = manifold_pack_fx::pack::resonator_factory();
    compile_and_verify(
        "crates/manifold-pack-fx/src/resonator.rs",
        &res_src,
        &LowerConfig {
            struct_name: Some("Resonator"),
            ctor_args: vec![CtorArgBinding {
                config_key: None,
                default_blood: "DEFAULTS".into(),
                blood_type: "[f32; 3]".into(),
                clamp_range: None,
            }],
            tail: LowerTailSpec::Seconds(8.0),
            ..LowerConfig::for_factory("lowered_resonator", &res_rust)
        },
        &res_rust,
        &out_root,
        &mut manifest,
    );

    // 14. manifold/loudness-meter (ITU-R BS.1770-4 / EBU R128 + 4x cubic true peak + 2D array + 8-band meter)
    let lm_src =
        std::fs::read_to_string(root.join("crates/manifold-pack-daw/src/loudness_meter.rs"))
            .unwrap();
    let lm_rust = manifold_pack_daw::pack::loudness_meter_factory();
    compile_and_verify(
        "crates/manifold-pack-daw/src/loudness_meter.rs",
        &lm_src,
        &LowerConfig {
            struct_name: Some("LoudnessMeter"),
            meter_method: Some("meter"),
            ..LowerConfig::for_factory("lowered_loudness_meter", &lm_rust)
        },
        &lm_rust,
        &out_root,
        &mut manifest,
    );

    // 15. manifold/channel-strip (DAW console strip: HPF + 3-band EQ + pan + 3 stereo outputs + 5-band meter)
    let cs_src =
        std::fs::read_to_string(root.join("crates/manifold-pack-daw/src/channel_strip.rs"))
            .unwrap();
    let cs_rust = manifold_pack_daw::pack::channel_strip_factory();
    compile_and_verify(
        "crates/manifold-pack-daw/src/channel_strip.rs",
        &cs_src,
        &LowerConfig {
            struct_name: Some("ChannelStrip"),
            meter_method: Some("meter"),
            ..LowerConfig::for_factory("lowered_channel_strip", &cs_rust)
        },
        &cs_rust,
        &out_root,
        &mut manifest,
    );

    // 16. manifold/foa-rotator (First-Order Ambisonics 4-ch contiguous ACN/SN3D 3D rotator)
    let fr_src =
        std::fs::read_to_string(root.join("crates/manifold-pack-spatial/src/foa_rotator.rs"))
            .unwrap();
    let fr_rust = manifold_pack_spatial::pack::foa_rotator_factory();
    compile_and_verify(
        "crates/manifold-pack-spatial/src/foa_rotator.rs",
        &fr_src,
        &LowerConfig {
            struct_name: Some("FoaRotator"),
            ..LowerConfig::for_factory("lowered_foa_rotator", &fr_rust)
        },
        &fr_rust,
        &out_root,
        &mut manifest,
    );

    // 17. manifold/foa-decoder (First-Order Ambisonics -> Front/Rear Stereo dual-band max-rE decoder)
    let fd_src =
        std::fs::read_to_string(root.join("crates/manifold-pack-spatial/src/foa_decoder.rs"))
            .unwrap();
    let fd_rust = manifold_pack_spatial::pack::foa_decoder_factory();
    compile_and_verify(
        "crates/manifold-pack-spatial/src/foa_decoder.rs",
        &fd_src,
        &LowerConfig {
            struct_name: Some("FoaDecoder"),
            ..LowerConfig::for_factory("lowered_foa_decoder", &fd_rust)
        },
        &fd_rust,
        &out_root,
        &mut manifest,
    );

    // 18. manifold/bus-mixer (8-stereo-input DAW summing bus mixer + 33 params + 4-band meter)
    let bm_src =
        std::fs::read_to_string(root.join("crates/manifold-pack-daw/src/bus_mixer.rs")).unwrap();
    let bm_rust = manifold_pack_daw::pack::bus_mixer_factory();
    compile_and_verify(
        "crates/manifold-pack-daw/src/bus_mixer.rs",
        &bm_src,
        &LowerConfig {
            struct_name: Some("BusMixer"),
            meter_method: Some("meter"),
            ..LowerConfig::for_factory("lowered_bus_mixer", &bm_rust)
        },
        &bm_rust,
        &out_root,
        &mut manifest,
    );

    // 19. manifold/crossfade-router (4-stereo-input equal-power A/B/C/D monitor controller)
    let cr_src =
        std::fs::read_to_string(root.join("crates/manifold-pack-daw/src/crossfade_router.rs"))
            .unwrap();
    let cr_rust = manifold_pack_daw::pack::crossfade_router_factory();
    compile_and_verify(
        "crates/manifold-pack-daw/src/crossfade_router.rs",
        &cr_src,
        &LowerConfig {
            struct_name: Some("CrossfadeRouter"),
            ..LowerConfig::for_factory("lowered_crossfade_router", &cr_rust)
        },
        &cr_rust,
        &out_root,
        &mut manifest,
    );

    // 20. manifold/foa-mixer (4-bus First-Order Ambisonics soundfield mixer)
    let fm_src =
        std::fs::read_to_string(root.join("crates/manifold-pack-spatial/src/foa_mixer.rs"))
            .unwrap();
    let fm_rust = manifold_pack_spatial::pack::foa_mixer_factory();
    compile_and_verify(
        "crates/manifold-pack-spatial/src/foa_mixer.rs",
        &fm_src,
        &LowerConfig {
            struct_name: Some("FoaMixer"),
            ..LowerConfig::for_factory("lowered_foa_mixer", &fm_rust)
        },
        &fm_rust,
        &out_root,
        &mut manifest,
    );

    // 21. manifold/modal-bank (16-mode coupled physical-modeling resonator bank, 6 geometries)
    let mb_src =
        std::fs::read_to_string(root.join("crates/manifold-pack-fx/src/modal_bank.rs")).unwrap();
    let mb_rust = manifold_pack_fx::pack::modal_bank_factory();
    compile_and_verify(
        "crates/manifold-pack-fx/src/modal_bank.rs",
        &mb_src,
        &LowerConfig {
            struct_name: Some("ModalBank"),
            ctor_args: vec![CtorArgBinding {
                config_key: None,
                default_blood: "DEFAULTS".into(),
                blood_type: "[f32; 8]".into(),
                clamp_range: None,
            }],
            tail: LowerTailSpec::Seconds(6.0),
            resource_receivers: vec![LowerResourceSpec {
                slot: 0,
                kind: manifold_node::resource::MODAL_TABLE,
                method: "set_custom_modes".into(),
            }],
            ..LowerConfig::for_factory("lowered_modal_bank", &mb_rust)
        },
        &mb_rust,
        &out_root,
        &mut manifest,
    );

    // 22. manifold/multiband-dynamics (3-band LR4 OTT multiband compressor/expander + 3-band meter)
    let mbd_src =
        std::fs::read_to_string(root.join("crates/manifold-pack-fx/src/multiband_dynamics.rs"))
            .unwrap();
    let mbd_rust = manifold_pack_fx::pack::multiband_dynamics_factory();
    compile_and_verify(
        "crates/manifold-pack-fx/src/multiband_dynamics.rs",
        &mbd_src,
        &LowerConfig {
            struct_name: Some("MultibandDynamics"),
            meter_method: Some("meter"),
            ..LowerConfig::for_factory("lowered_multiband_dynamics", &mbd_rust)
        },
        &mbd_rust,
        &out_root,
        &mut manifest,
    );

    // 23. manifold/vocoder (20-band 4th-order stereo channel vocoder, carrier + optional modulator)
    let voc_src =
        std::fs::read_to_string(root.join("crates/manifold-pack-spectral/src/vocoder.rs")).unwrap();
    let voc_rust = manifold_pack_spectral::pack::vocoder_factory();
    compile_and_verify(
        "crates/manifold-pack-spectral/src/vocoder.rs",
        &voc_src,
        &LowerConfig {
            struct_name: Some("Vocoder"),
            ..LowerConfig::for_factory("lowered_vocoder", &voc_rust)
        },
        &voc_rust,
        &out_root,
        &mut manifest,
    );

    // 24. manifold/spectrum-analyzer (8-band smoothed spectrum analyzer + stereo passthrough)
    let sa_src = std::fs::read_to_string(
        root.join("crates/manifold-pack-spectral/src/spectrum_analyzer.rs"),
    )
    .unwrap();
    let sa_rust = manifold_pack_spectral::pack::spectrum_analyzer_factory();
    compile_and_verify(
        "crates/manifold-pack-spectral/src/spectrum_analyzer.rs",
        &sa_src,
        &LowerConfig {
            struct_name: Some("SpectrumAnalyzer"),
            ctor_args: vec![
                CtorArgBinding {
                    config_key: Some("sensitivity".into()),
                    default_blood: "1.0f32".into(),
                    blood_type: "f32".into(),
                    clamp_range: None,
                },
                CtorArgBinding {
                    config_key: Some("smoothing".into()),
                    default_blood: "0.85f32".into(),
                    blood_type: "f32".into(),
                    clamp_range: None,
                },
                CtorArgBinding {
                    config_key: Some("floorDb".into()),
                    default_blood: "-72.0f32".into(),
                    blood_type: "f32".into(),
                    clamp_range: None,
                },
            ],
            meter_method: Some("band"),
            ..LowerConfig::for_factory("lowered_spectrum_analyzer", &sa_rust)
        },
        &sa_rust,
        &out_root,
        &mut manifest,
    );

    // 25. manifold/three-band-eq (3-band stereo low/high shelf + peaking mid EQ)
    let eq3_src =
        std::fs::read_to_string(root.join("crates/manifold-pack-spectral/src/three_band_eq.rs"))
            .unwrap();
    let eq3_rust = manifold_pack_spectral::pack::three_band_eq_factory();
    compile_and_verify(
        "crates/manifold-pack-spectral/src/three_band_eq.rs",
        &eq3_src,
        &LowerConfig {
            struct_name: Some("LegacyEq"),
            ctor_args: vec![CtorArgBinding {
                config_key: None,
                default_blood: "DEFAULTS".into(),
                blood_type: "[f32; 9]".into(),
                clamp_range: None,
            }],
            ..LowerConfig::for_factory("lowered_three_band_eq", &eq3_rust)
        },
        &eq3_rust,
        &out_root,
        &mut manifest,
    );

    // 26. manifold/phaser (6/12-stage stereo allpass phaser with octave LFO + DC-blocked feedback)
    let ph_src =
        std::fs::read_to_string(root.join("crates/manifold-pack-fx/src/phaser.rs")).unwrap();
    let ph_rust = manifold_pack_fx::pack::phaser_factory();
    compile_and_verify(
        "crates/manifold-pack-fx/src/phaser.rs",
        &ph_src,
        &LowerConfig {
            struct_name: Some("Phaser"),
            ctor_args: vec![CtorArgBinding {
                config_key: None,
                default_blood: "fn_defaults()".into(),
                blood_type: "[f32; 5]".into(),
                clamp_range: None,
            }],
            tail: LowerTailSpec::Seconds(0.5),
            ..LowerConfig::for_factory("lowered_phaser", &ph_rust)
        },
        &ph_rust,
        &out_root,
        &mut manifest,
    );

    // 27. manifold/frequency-shift (12-section elliptic Hilbert SSB frequency shifter, 32-sample PDC)
    let fs_src =
        std::fs::read_to_string(root.join("crates/manifold-pack-fx/src/frequency_shift.rs"))
            .unwrap();
    let fs_rust = manifold_pack_fx::pack::frequency_shift_factory();
    compile_and_verify(
        "crates/manifold-pack-fx/src/frequency_shift.rs",
        &fs_src,
        &LowerConfig {
            struct_name: Some("FrequencyShift"),
            ctor_args: vec![CtorArgBinding {
                config_key: None,
                default_blood: "DEFAULTS".into(),
                blood_type: "[f32; 2]".into(),
                clamp_range: None,
            }],
            ..LowerConfig::for_factory("lowered_frequency_shift", &fs_rust)
        },
        &fs_rust,
        &out_root,
        &mut manifest,
    );

    // 28. manifold/multiband-split (phase-coherent 3-band LR4 stereo crossover splitter -> 3 stereo outputs)
    let mbs_src =
        std::fs::read_to_string(root.join("crates/manifold-pack-fx/src/multiband_split.rs"))
            .unwrap();
    let mbs_rust = manifold_pack_fx::pack::multiband_split_factory();
    compile_and_verify(
        "crates/manifold-pack-fx/src/multiband_split.rs",
        &mbs_src,
        &LowerConfig {
            struct_name: Some("MultibandSplit"),
            ctor_args: vec![CtorArgBinding {
                config_key: None,
                default_blood: "DEFAULTS".into(),
                blood_type: "[f32; 2]".into(),
                clamp_range: None,
            }],
            ..LowerConfig::for_factory("lowered_multiband_split", &mbs_rust)
        },
        &mbs_rust,
        &out_root,
        &mut manifest,
    );

    // 29. manifold/harmonic-fm-shifter (12-pole Hilbert SSB + pitch-tracked FM mangler with 4 CV inputs)
    let hfm_src = std::fs::read_to_string(
        root.join("crates/manifold-pack-spectral/src/harmonic_fm_shifter.rs"),
    )
    .unwrap();
    let hfm_rust = manifold_pack_spectral::pack::harmonic_fm_shifter_factory();
    compile_and_verify(
        "crates/manifold-pack-spectral/src/harmonic_fm_shifter.rs",
        &hfm_src,
        &LowerConfig {
            struct_name: Some("HarmonicFmShifter"),
            ctor_args: vec![CtorArgBinding {
                config_key: None,
                default_blood: "DEFAULTS".into(),
                blood_type: "[f32; 4]".into(),
                clamp_range: None,
            }],
            ..LowerConfig::for_factory("lowered_harmonic_fm_shifter", &hfm_rust)
        },
        &hfm_rust,
        &out_root,
        &mut manifest,
    );

    // 30. manifold/fm-operator (TX81Z 8-waveform thru-zero PM/FM operator + 4x half-band Decimator4x)
    let fmo_src =
        std::fs::read_to_string(root.join("crates/manifold-pack-synth/src/fm_operator.rs"))
            .unwrap();
    let fmo_rust = manifold_pack_synth::pack::fm_operator_factory();
    compile_and_verify(
        "crates/manifold-pack-synth/src/fm_operator.rs",
        &fmo_src,
        &LowerConfig {
            struct_name: Some("FmOperator"),
            ctor_args: vec![CtorArgBinding {
                config_key: None,
                default_blood: "DEFAULTS".into(),
                blood_type: "[f32; 9]".into(),
                clamp_range: None,
            }],
            ..LowerConfig::for_factory("lowered_fm_operator", &fmo_rust)
        },
        &fmo_rust,
        &out_root,
        &mut manifest,
    );

    // 31. manifold/eq8 (8-band Vicanek matched peaking/shelf stereo EQ with Simd4 cascade)
    let eq8_src =
        std::fs::read_to_string(root.join("crates/manifold-pack-spectral/src/eq8.rs")).unwrap();
    let eq8_rust = manifold_pack_spectral::pack::eq8_factory();
    compile_and_verify(
        "crates/manifold-pack-spectral/src/eq8.rs",
        &eq8_src,
        &LowerConfig {
            struct_name: Some("Eq8"),
            ctor_args: vec![CtorArgBinding {
                config_key: None,
                default_blood: "fn_defaults()".into(),
                blood_type: "[f32; 42]".into(),
                clamp_range: None,
            }],
            meter: LowerMeterSpec::LogFreqResponse {
                method: "response_db_at",
                bins: 64,
                min_hz: 20.0,
                max_hz: 20_000.0,
            },
            ..LowerConfig::for_factory("lowered_eq8", &eq8_rust)
        },
        &eq8_rust,
        &out_root,
        &mut manifest,
    );

    // 32. manifold/formant-filter (3-band resonant vowel filter with ADAA saturation & loudness tracking)
    let ff_src =
        std::fs::read_to_string(root.join("crates/manifold-pack-fx/src/formant_filter.rs"))
            .unwrap();
    let ff_rust = manifold_pack_fx::pack::formant_filter_factory();
    compile_and_verify(
        "crates/manifold-pack-fx/src/formant_filter.rs",
        &ff_src,
        &LowerConfig {
            struct_name: Some("FormantFilter"),
            ctor_args: vec![CtorArgBinding {
                config_key: None,
                default_blood: "DEFAULTS".into(),
                blood_type: "[f32; 5]".into(),
                clamp_range: None,
            }],
            ..LowerConfig::for_factory("lowered_formant_filter", &ff_rust)
        },
        &ff_rust,
        &out_root,
        &mut manifest,
    );

    // 33. manifold/distortion (ADAA asymmetric tube saturator wrapped in OversampleStage default 2x)
    let dist_src =
        std::fs::read_to_string(root.join("crates/manifold-pack-fx/src/distortion.rs")).unwrap();
    let dist_rust = manifold_pack_fx::pack::distortion_factory();
    compile_and_verify_with_os(
        "crates/manifold-pack-fx/src/distortion.rs",
        &dist_src,
        &LowerConfig {
            struct_name: Some("Distortion"),
            ctor_args: vec![
                CtorArgBinding {
                    config_key: None,
                    default_blood: "4.0f32".into(),
                    blood_type: "f32".into(),
                    clamp_range: None,
                },
                CtorArgBinding {
                    config_key: None,
                    default_blood: "0.7f32".into(),
                    blood_type: "f32".into(),
                    clamp_range: None,
                },
                CtorArgBinding {
                    config_key: None,
                    default_blood: "0.8f32".into(),
                    blood_type: "f32".into(),
                    clamp_range: None,
                },
            ],
            ..LowerConfig::for_factory("lowered_distortion", &dist_rust)
        },
        Some(2),
        &dist_rust,
        &out_root,
        &mut manifest,
    );

    // 34. manifold/wave-shaper (7-curve ADAA wave shaper wrapped in OversampleStage default 2x)
    let ws_src =
        std::fs::read_to_string(root.join("crates/manifold-pack-fx/src/waveshaper.rs")).unwrap();
    let ws_rust = manifold_pack_fx::pack::wave_shaper_factory();
    compile_and_verify_with_os(
        "crates/manifold-pack-fx/src/waveshaper.rs",
        &ws_src,
        &LowerConfig {
            struct_name: Some("WaveShaper"),
            ctor_args: vec![CtorArgBinding {
                config_key: None,
                default_blood: "DEFAULTS".into(),
                blood_type: "[f32; 7]".into(),
                clamp_range: None,
            }],
            ..LowerConfig::for_factory("lowered_wave_shaper", &ws_rust)
        },
        Some(2),
        &ws_rust,
        &out_root,
        &mut manifest,
    );

    // 35. manifold/wavefolder (West-Coast 4-topology ADAA2 wavefolder wrapped in OversampleStage default 2x)
    let wf_src =
        std::fs::read_to_string(root.join("crates/manifold-pack-fx/src/wavefolder.rs")).unwrap();
    let wf_rust = manifold_pack_fx::pack::wavefolder_factory();
    compile_and_verify_with_os(
        "crates/manifold-pack-fx/src/wavefolder.rs",
        &wf_src,
        &LowerConfig {
            struct_name: Some("Wavefolder"),
            ctor_args: vec![CtorArgBinding {
                config_key: None,
                default_blood: "DEFAULTS".into(),
                blood_type: "[f32; 5]".into(),
                clamp_range: None,
            }],
            ..LowerConfig::for_factory("lowered_wavefolder", &wf_rust)
        },
        Some(2),
        &wf_rust,
        &out_root,
        &mut manifest,
    );

    // 36. manifold/chorus (multi-voice BBD chorus with Ring::read_glide + Ring::put_block + Reconstruction filters)
    let ch_src =
        std::fs::read_to_string(root.join("crates/manifold-pack-fx/src/chorus.rs")).unwrap();
    let ch_rust = manifold_pack_fx::pack::chorus_factory();
    compile_and_verify(
        "crates/manifold-pack-fx/src/chorus.rs",
        &ch_src,
        &LowerConfig {
            struct_name: Some("Chorus"),
            ctor_args: vec![CtorArgBinding {
                config_key: None,
                default_blood: "fn_defaults()".into(),
                blood_type: "[f32; 7]".into(),
                clamp_range: None,
            }],
            tail: LowerTailSpec::Seconds(0.5),
            ..LowerConfig::for_factory("lowered_chorus", &ch_rust)
        },
        &ch_rust,
        &out_root,
        &mut manifest,
    );

    // 37. manifold/multitap-delay (8-tap panned gliding delay with FixedTap + Ring::accumulate_tap + read_glide)
    let mt_src =
        std::fs::read_to_string(root.join("crates/manifold-pack-fx/src/multitap_delay.rs"))
            .unwrap();
    let mt_rust = manifold_pack_fx::pack::multitap_delay_factory();
    compile_and_verify(
        "crates/manifold-pack-fx/src/multitap_delay.rs",
        &mt_src,
        &LowerConfig {
            struct_name: Some("MultitapDelay"),
            ctor_args: vec![CtorArgBinding {
                config_key: None,
                default_blood: "DEFAULTS".into(),
                blood_type: "[f32; 27]".into(),
                clamp_range: None,
            }],
            tail: LowerTailSpec::Seconds(4.0),
            ..LowerConfig::for_factory("lowered_multitap_delay", &mt_rust)
        },
        &mt_rust,
        &out_root,
        &mut manifest,
    );

    // 38. manifold/reverb (8-line modulated Walsh-Hadamard FDN reverb + 8 BlockAllpass + O(1) live state swap)
    let rev_src =
        std::fs::read_to_string(root.join("crates/manifold-pack-fx/src/reverb.rs")).unwrap();
    let rev_rust = manifold_pack_fx::pack::reverb_factory();
    compile_and_verify(
        "crates/manifold-pack-fx/src/reverb.rs",
        &rev_src,
        &LowerConfig {
            struct_name: Some("Reverb"),
            ctor_args: vec![CtorArgBinding {
                config_key: None,
                default_blood: "DEFAULTS".into(),
                blood_type: "[f32; 5]".into(),
                clamp_range: None,
            }],
            tail: LowerTailSpec::Seconds(8.0),
            ..LowerConfig::for_factory("lowered_reverb", &rev_rust)
        },
        &rev_rust,
        &out_root,
        &mut manifest,
    );

    // 39. manifold/early-reflections (16-tap geometric stereo ER + FixedTap + room crossfade + O(1) live state swap)
    let er_src =
        std::fs::read_to_string(root.join("crates/manifold-pack-fx/src/early_reflections.rs"))
            .unwrap();
    let er_rust = manifold_pack_fx::pack::early_reflections_factory();
    compile_and_verify(
        "crates/manifold-pack-fx/src/early_reflections.rs",
        &er_src,
        &LowerConfig {
            struct_name: Some("EarlyReflections"),
            ctor_args: vec![CtorArgBinding {
                config_key: None,
                default_blood: "DEFAULTS".into(),
                blood_type: "[f32; 8]".into(),
                clamp_range: None,
            }],
            tail: LowerTailSpec::Seconds(1.0),
            resource_receivers: vec![LowerResourceSpec {
                slot: 0,
                kind: manifold_node::resource::TAP_TABLE,
                method: "set_custom_taps".into(),
            }],
            ..LowerConfig::for_factory("lowered_early_reflections", &er_rust)
        },
        &er_rust,
        &out_root,
        &mut manifest,
    );

    // 40. manifold/cv-quantizer (musical scale CV quantizer: u16 bitmasks, i32::rem_euclid, optional Control input)
    let cvq_src =
        std::fs::read_to_string(root.join("crates/manifold-pack-synth/src/cv_quantizer.rs"))
            .unwrap();
    let cvq_rust = manifold_pack_synth::pack::cv_quantizer_factory();
    compile_and_verify(
        "crates/manifold-pack-synth/src/cv_quantizer.rs",
        &cvq_src,
        &LowerConfig {
            struct_name: Some("CvQuantizer"),
            ctor_args: vec![CtorArgBinding {
                config_key: None,
                default_blood: "DEFAULTS".into(),
                blood_type: "[f32; 3]".into(),
                clamp_range: None,
            }],
            ..LowerConfig::for_factory("lowered_cv_quantizer", &cvq_rust)
        },
        &cvq_rust,
        &out_root,
        &mut manifest,
    );

    // 41. manifold/foa-encoder (First-Order Ambisonics 3D encoder with Doppler F32Buf delay lines + air absorption)
    let fe_src =
        std::fs::read_to_string(root.join("crates/manifold-pack-spatial/src/foa_encoder.rs"))
            .unwrap();
    let fe_rust = manifold_pack_spatial::pack::foa_encoder_factory();
    compile_and_verify(
        "crates/manifold-pack-spatial/src/foa_encoder.rs",
        &fe_src,
        &LowerConfig {
            struct_name: Some("FoaEncoder"),
            ..LowerConfig::for_factory("lowered_foa_encoder", &fe_rust)
        },
        &fe_rust,
        &out_root,
        &mut manifest,
    );

    // 42. manifold/membrane-drum (MIDI-triggered physical Chladni 12-mode drum synth + snare rattle!)
    let md_src =
        std::fs::read_to_string(root.join("crates/manifold-pack-synth/src/membrane_drum.rs"))
            .unwrap();
    let md_rust = manifold_pack_synth::pack::membrane_drum_factory();
    compile_and_verify(
        "crates/manifold-pack-synth/src/membrane_drum.rs",
        &md_src,
        &LowerConfig {
            struct_name: Some("MembraneDrum"),
            tail: LowerTailSpec::Infinite,
            ..LowerConfig::for_factory("lowered_membrane_drum", &md_rust)
        },
        &md_rust,
        &out_root,
        &mut manifest,
    );

    // 43. manifold/limiter (4x ITU-R BS.1770 true-peak lookahead brickwall limiter + PDC + GR meter)
    let lim_src =
        std::fs::read_to_string(root.join("crates/manifold-pack-fx/src/limiter.rs")).unwrap();
    let lim_rust = manifold_pack_fx::pack::limiter_factory();
    compile_and_verify(
        "crates/manifold-pack-fx/src/limiter.rs",
        &lim_src,
        &LowerConfig {
            struct_name: Some("Limiter"),
            ctor_method: Some("with_options"),
            ctor_args: vec![
                CtorArgBinding {
                    config_key: None,
                    default_blood: "fn_defaults()".into(),
                    blood_type: "[f32; 5]".into(),
                    clamp_range: None,
                },
                CtorArgBinding {
                    config_key: Some("lookaheadMs".into()),
                    default_blood: "2.0f32".into(),
                    blood_type: "f32".into(),
                    clamp_range: None,
                },
                CtorArgBinding {
                    config_key: Some("truePeak".into()),
                    default_blood: "true".into(),
                    blood_type: "bool".into(),
                    clamp_range: None,
                },
            ],
            meter_method: Some("gain_reduction_db"),
            ..LowerConfig::for_factory("lowered_limiter", &lim_rust)
        },
        &lim_rust,
        &out_root,
        &mut manifest,
    );

    // 44. manifold/bowed-string (Helmholtz stick-slip waveguide bowed string + MIDI + 2x decimation)
    let bow_src =
        std::fs::read_to_string(root.join("crates/manifold-pack-synth/src/bowed_string.rs"))
            .unwrap();
    let bow_rust = manifold_pack_synth::pack::bowed_string_factory();
    compile_and_verify(
        "crates/manifold-pack-synth/src/bowed_string.rs",
        &bow_src,
        &LowerConfig {
            struct_name: Some("BowedString"),
            tail: LowerTailSpec::Infinite,
            ..LowerConfig::for_factory("lowered_bowed_string", &bow_rust)
        },
        &bow_rust,
        &out_root,
        &mut manifest,
    );

    // 45. manifold/plucked-string (digital waveguide plucked/bowed string with Box<[f32; 8192]> + live state handoff)
    let pluck_src =
        std::fs::read_to_string(root.join("crates/manifold-pack-synth/src/plucked_string.rs"))
            .unwrap();
    let pluck_rust = manifold_pack_synth::pack::plucked_string_factory();
    compile_and_verify(
        "crates/manifold-pack-synth/src/plucked_string.rs",
        &pluck_src,
        &LowerConfig {
            struct_name: Some("PluckedString"),
            ctor_args: vec![CtorArgBinding {
                config_key: None,
                default_blood: "DEFAULTS".into(),
                blood_type: "[f32; 9]".into(),
                clamp_range: None,
            }],
            ..LowerConfig::for_factory("lowered_plucked_string", &pluck_rust)
        },
        &pluck_rust,
        &out_root,
        &mut manifest,
    );

    // 46. manifold/fdn-tank (8-line multi-topology FDN reverb tank with open send/insert loop + O(1) live state swap)
    let fdn_src =
        std::fs::read_to_string(root.join("crates/manifold-pack-fx/src/fdn_tank.rs")).unwrap();
    let fdn_rust = manifold_pack_fx::pack::fdn_tank_factory();
    compile_and_verify(
        "crates/manifold-pack-fx/src/fdn_tank.rs",
        &fdn_src,
        &LowerConfig {
            struct_name: Some("FdnTank"),
            ctor_args: vec![CtorArgBinding {
                config_key: None,
                default_blood: "DEFAULTS".into(),
                blood_type: "[f32; 18]".into(),
                clamp_range: None,
            }],
            tail: LowerTailSpec::Seconds(12.0),
            ..LowerConfig::for_factory("lowered_fdn_tank", &fdn_rust)
        },
        &fdn_rust,
        &out_root,
        &mut manifest,
    );

    // 47. manifold/diffuser (8-stage modulated 4-channel Hadamard scattering diffuser + O(1) live state swap)
    let diff_src =
        std::fs::read_to_string(root.join("crates/manifold-pack-fx/src/diffuser.rs")).unwrap();
    let diff_rust = manifold_pack_fx::pack::diffuser_factory();
    compile_and_verify(
        "crates/manifold-pack-fx/src/diffuser.rs",
        &diff_src,
        &LowerConfig {
            struct_name: Some("Diffuser"),
            ctor_args: vec![CtorArgBinding {
                config_key: None,
                default_blood: "DEFAULTS".into(),
                blood_type: "[f32; 9]".into(),
                clamp_range: None,
            }],
            tail: LowerTailSpec::Seconds(2.0),
            ..LowerConfig::for_factory("lowered_diffuser", &diff_rust)
        },
        &diff_rust,
        &out_root,
        &mut manifest,
    );

    // 48. manifold/foa-reverb (3D First-Order Ambisonics 8-line FDN reverb + dynamic tail_samples())
    let foa_rev_src =
        std::fs::read_to_string(root.join("crates/manifold-pack-spatial/src/foa_reverb.rs"))
            .unwrap();
    let foa_rev_rust = manifold_pack_spatial::pack::foa_reverb_factory();
    compile_and_verify(
        "crates/manifold-pack-spatial/src/foa_reverb.rs",
        &foa_rev_src,
        &LowerConfig {
            struct_name: Some("FoaReverb"),
            tail: LowerTailSpec::Method("tail_samples"),
            ..LowerConfig::for_factory("lowered_foa_reverb", &foa_rev_rust)
        },
        &foa_rev_rust,
        &out_root,
        &mut manifest,
    );

    // 49. manifold/foa-binaural (8-virtual-speaker spherical-head HRTF + ITD binaural FOA decoder)
    let foa_bin_src =
        std::fs::read_to_string(root.join("crates/manifold-pack-spatial/src/foa_binaural.rs"))
            .unwrap();
    let foa_bin_rust = manifold_pack_spatial::pack::foa_binaural_factory();
    compile_and_verify(
        "crates/manifold-pack-spatial/src/foa_binaural.rs",
        &foa_bin_src,
        &LowerConfig {
            struct_name: Some("FoaBinaural"),
            ..LowerConfig::for_factory("lowered_foa_binaural", &foa_bin_rust)
        },
        &foa_bin_rust,
        &out_root,
        &mut manifest,
    );

    // 50. manifold/time-shaper (4-mode TimeCurve/TapeStop/HalfTime/Reverse varispeed buffer FX + 2 CV ports)
    let ts_src =
        std::fs::read_to_string(root.join("crates/manifold-pack-fx/src/time_shaper.rs")).unwrap();
    let ts_rust = manifold_pack_fx::pack::time_shaper_factory();
    compile_and_verify(
        "crates/manifold-pack-fx/src/time_shaper.rs",
        &ts_src,
        &LowerConfig {
            struct_name: Some("TimeShaper"),
            ctor_args: vec![CtorArgBinding {
                config_key: None,
                default_blood: "DEFAULTS".into(),
                blood_type: "[f32; 7]".into(),
                clamp_range: None,
            }],
            tail: LowerTailSpec::Seconds(2.0),
            ..LowerConfig::for_factory("lowered_time_shaper", &ts_rust)
        },
        &ts_rust,
        &out_root,
        &mut manifest,
    );

    // 51. manifold/stutter (8-second stamped ring stutter/repeat with raised-cosine de-click)
    let stut_src =
        std::fs::read_to_string(root.join("crates/manifold-pack-fx/src/stutter.rs")).unwrap();
    let stut_rust = manifold_pack_fx::pack::stutter_factory();
    compile_and_verify(
        "crates/manifold-pack-fx/src/stutter.rs",
        &stut_src,
        &LowerConfig {
            struct_name: Some("Stutter"),
            ctor_args: vec![
                CtorArgBinding {
                    config_key: None,
                    default_blood: "__max_frames__".into(),
                    blood_type: "u64".into(),
                    clamp_range: None,
                },
                CtorArgBinding {
                    config_key: None,
                    default_blood: "DEFAULTS".into(),
                    blood_type: "[f32; 8]".into(),
                    clamp_range: None,
                },
            ],
            tail: LowerTailSpec::Seconds(4.0),
            ..LowerConfig::for_factory("lowered_stutter", &stut_rust)
        },
        &stut_rust,
        &out_root,
        &mut manifest,
    );

    // 52. manifold/mod-delay (stereo modulated cubic Hermite delay, Tape/Crossfade, Simd4 fast path, send/insert + O(1) swap)
    let md_src =
        std::fs::read_to_string(root.join("crates/manifold-pack-fx/src/mod_delay.rs")).unwrap();
    let md_rust = manifold_pack_fx::pack::mod_delay_factory();
    compile_and_verify(
        "crates/manifold-pack-fx/src/mod_delay.rs",
        &md_src,
        &LowerConfig {
            struct_name: Some("ModDelay"),
            ctor_args: vec![
                CtorArgBinding {
                    config_key: Some("maxDelayMs".into()),
                    default_blood: "MAX_DELAY_MS".into(),
                    blood_type: "f32".into(),
                    clamp_range: None,
                },
                CtorArgBinding {
                    config_key: None,
                    default_blood: "DEFAULTS".into(),
                    blood_type: "[f32; 17]".into(),
                    clamp_range: None,
                },
            ],
            tail: LowerTailSpec::Seconds(6.0),
            ..LowerConfig::for_factory("lowered_mod_delay", &md_rust)
        },
        &md_rust,
        &out_root,
        &mut manifest,
    );

    // 53. manifold/pitch-shifter (WSOLA waveform-aligned pitch shifter + 4th-order Butterworth BandLimiter via extra_sources `splicer.rs`)
    let splicer_src =
        std::fs::read_to_string(root.join("crates/manifold-pack-fx/src/splicer.rs")).unwrap();
    let ps_src =
        std::fs::read_to_string(root.join("crates/manifold-pack-fx/src/pitch_shifter.rs")).unwrap();
    let ps_rust = manifold_pack_fx::pack::pitch_shifter_factory();
    compile_and_verify(
        "crates/manifold-pack-fx/src/pitch_shifter.rs",
        &ps_src,
        &LowerConfig {
            struct_name: Some("PitchShifter"),
            ctor_args: vec![CtorArgBinding {
                config_key: None,
                default_blood: "DEFAULTS".into(),
                blood_type: "[f32; 4]".into(),
                clamp_range: None,
            }],
            tail: LowerTailSpec::Seconds(0.5),
            extra_sources: vec![&splicer_src],
            ..LowerConfig::for_factory("lowered_pitch_shifter", &ps_rust)
        },
        &ps_rust,
        &out_root,
        &mut manifest,
    );

    // 54. manifold/shimmer (8-line Hadamard FDN + 4-stage diffuser + parallel WSOLA Splicer & BandLimiter via extra_sources `splicer.rs`)
    let shim_src =
        std::fs::read_to_string(root.join("crates/manifold-pack-fx/src/shimmer.rs")).unwrap();
    let shim_rust = manifold_pack_fx::pack::shimmer_factory();
    compile_and_verify(
        "crates/manifold-pack-fx/src/shimmer.rs",
        &shim_src,
        &LowerConfig {
            struct_name: Some("Shimmer"),
            ctor_args: vec![CtorArgBinding {
                config_key: None,
                default_blood: "DEFAULTS".into(),
                blood_type: "[f32; 6]".into(),
                clamp_range: None,
            }],
            tail: LowerTailSpec::Seconds(8.0),
            extra_sources: vec![&splicer_src],
            ..LowerConfig::for_factory("lowered_shimmer", &shim_rust)
        },
        &shim_rust,
        &out_root,
        &mut manifest,
    );

    // 55. manifold/mseg (16-breakpoint MSEG envelope / host-PPQ-synced LFO + MSEG_POINTS resource + live state handoff)
    let mseg_src =
        std::fs::read_to_string(root.join("crates/manifold-pack-synth/src/mseg.rs")).unwrap();
    let mseg_rust = manifold_pack_synth::pack::mseg_factory();
    compile_and_verify(
        "crates/manifold-pack-synth/src/mseg.rs",
        &mseg_src,
        &LowerConfig {
            struct_name: Some("Mseg"),
            ctor_args: vec![CtorArgBinding {
                config_key: None,
                default_blood: "DEFAULTS".into(),
                blood_type: "[f32; 8]".into(),
                clamp_range: None,
            }],
            meter_method: Some("meter_band"),
            resource_receivers: vec![LowerResourceSpec {
                slot: 0,
                kind: manifold_node::resource::MSEG_POINTS,
                method: "set_custom_points".into(),
            }],
            ..LowerConfig::for_factory("lowered_mseg", &mseg_rust)
        },
        &mseg_rust,
        &out_root,
        &mut manifest,
    );

    // 56. manifold/automation-lane (host-PPQ synced breakpoint automation lane + apply_command)
    let al_src =
        std::fs::read_to_string(root.join("crates/manifold-pack-daw/src/automation_lane.rs"))
            .unwrap();
    let al_rust = manifold_pack_daw::pack::automation_lane_factory();
    compile_and_verify(
        "crates/manifold-pack-daw/src/automation_lane.rs",
        &al_src,
        &LowerConfig {
            struct_name: Some("AutomationLane"),
            tail: LowerTailSpec::Infinite,
            ..LowerConfig::for_factory("lowered_automation_lane", &al_rust)
        },
        &al_rust,
        &out_root,
        &mut manifest,
    );

    // 57. manifold/euclidean-seq (Bjorklund Euclidean MIDI + Gate/Vel CV sequencer via extra_sources `scales.rs`)
    let scales_src =
        std::fs::read_to_string(root.join("crates/manifold-pack-compose/src/scales.rs")).unwrap();
    let es_src =
        std::fs::read_to_string(root.join("crates/manifold-pack-compose/src/euclidean_seq.rs"))
            .unwrap();
    let es_rust = manifold_pack_compose::pack::euclidean_seq_factory();
    compile_and_verify(
        "crates/manifold-pack-compose/src/euclidean_seq.rs",
        &es_src,
        &LowerConfig {
            struct_name: Some("EuclideanSeq"),
            tail: LowerTailSpec::Infinite,
            extra_sources: vec![&scales_src],
            ..LowerConfig::for_factory("lowered_euclidean_seq", &es_rust)
        },
        &es_rust,
        &out_root,
        &mut manifest,
    );

    // 58. manifold/turing-machine (West-Coast 16-bit shift-register MIDI + Pitch/Gate CV sequencer)
    let tm_src =
        std::fs::read_to_string(root.join("crates/manifold-pack-compose/src/turing_machine.rs"))
            .unwrap();
    let tm_rust = manifold_pack_compose::pack::turing_machine_factory();
    compile_and_verify(
        "crates/manifold-pack-compose/src/turing_machine.rs",
        &tm_src,
        &LowerConfig {
            struct_name: Some("TuringMachine"),
            tail: LowerTailSpec::Infinite,
            extra_sources: vec![&scales_src],
            ..LowerConfig::for_factory("lowered_turing_machine", &tm_rust)
        },
        &tm_rust,
        &out_root,
        &mut manifest,
    );

    // 59. manifold/step-sequencer (16-step polymetric MIDI + CV sequencer + apply_command)
    let ss_src =
        std::fs::read_to_string(root.join("crates/manifold-pack-compose/src/step_sequencer.rs"))
            .unwrap();
    let ss_rust = manifold_pack_compose::pack::step_sequencer_factory();
    compile_and_verify(
        "crates/manifold-pack-compose/src/step_sequencer.rs",
        &ss_src,
        &LowerConfig {
            struct_name: Some("StepSequencer"),
            tail: LowerTailSpec::Infinite,
            extra_sources: vec![&scales_src],
            ..LowerConfig::for_factory("lowered_step_sequencer", &ss_rust)
        },
        &ss_rust,
        &out_root,
        &mut manifest,
    );

    // 60. manifold/markov-melody (8-state weighted Markov melody generator + apply_command)
    let mm_src =
        std::fs::read_to_string(root.join("crates/manifold-pack-compose/src/markov_melody.rs"))
            .unwrap();
    let mm_rust = manifold_pack_compose::pack::markov_melody_factory();
    compile_and_verify(
        "crates/manifold-pack-compose/src/markov_melody.rs",
        &mm_src,
        &LowerConfig {
            struct_name: Some("MarkovMelody"),
            tail: LowerTailSpec::Infinite,
            extra_sources: vec![&scales_src],
            ..LowerConfig::for_factory("lowered_markov_melody", &mm_rust)
        },
        &mm_rust,
        &out_root,
        &mut manifest,
    );

    // 61. manifold/microtonal-mapper (Scala & non-Western microtonal MIDI/MPE + freq/gate CV engine)
    let mt_src =
        std::fs::read_to_string(root.join("crates/manifold-pack-compose/src/microtonal_mapper.rs"))
            .unwrap();
    let mt_rust = manifold_pack_compose::pack::microtonal_mapper_factory();
    compile_and_verify(
        "crates/manifold-pack-compose/src/microtonal_mapper.rs",
        &mt_src,
        &LowerConfig {
            struct_name: Some("MicrotonalMapper"),
            ..LowerConfig::for_factory("lowered_microtonal_mapper", &mt_rust)
        },
        &mt_rust,
        &out_root,
        &mut manifest,
    );

    // 62. manifold/chord-engine (diatonic/modal harmonic voicing + voice-leading pure MIDI engine)
    let ce_src =
        std::fs::read_to_string(root.join("crates/manifold-pack-compose/src/chord_engine.rs"))
            .unwrap();
    let ce_rust = manifold_pack_compose::pack::chord_engine_factory();
    compile_and_verify(
        "crates/manifold-pack-compose/src/chord_engine.rs",
        &ce_src,
        &LowerConfig {
            struct_name: Some("ChordEngine"),
            extra_sources: vec![&scales_src],
            ..LowerConfig::for_factory("lowered_chord_engine", &ce_rust)
        },
        &ce_rust,
        &out_root,
        &mut manifest,
    );

    // 63. manifold/midi-clip (multi-bar polyphonic MIDI pattern / arrangement clip + apply_command)
    let mc_src =
        std::fs::read_to_string(root.join("crates/manifold-pack-daw/src/midi_clip.rs")).unwrap();
    let mc_rust = manifold_pack_daw::pack::midi_clip_factory();
    compile_and_verify(
        "crates/manifold-pack-daw/src/midi_clip.rs",
        &mc_src,
        &LowerConfig {
            struct_name: Some("MidiClip"),
            tail: LowerTailSpec::Infinite,
            ..LowerConfig::for_factory("lowered_midi_clip", &mc_rust)
        },
        &mc_rust,
        &out_root,
        &mut manifest,
    );

    // 64. manifold/spatial-panner (all-in-one 3D stereo/binaural object panner composing FoaEncoder + FoaBinaural via extra_sources)
    let sp_enc_src =
        std::fs::read_to_string(root.join("crates/manifold-pack-spatial/src/foa_encoder.rs"))
            .unwrap();
    let sp_src =
        std::fs::read_to_string(root.join("crates/manifold-pack-spatial/src/spatial_panner.rs"))
            .unwrap();
    let sp_rust = manifold_pack_spatial::pack::spatial_panner_factory();
    compile_and_verify(
        "crates/manifold-pack-spatial/src/spatial_panner.rs",
        &sp_src,
        &LowerConfig {
            struct_name: Some("SpatialPanner"),
            ctor_args: vec![CtorArgBinding {
                config_key: None,
                default_blood: "__max_frames__".into(),
                blood_type: "u64".into(),
                clamp_range: None,
            }],
            extra_sources: vec![&sp_enc_src, &foa_bin_src],
            ..LowerConfig::for_factory("lowered_spatial_panner", &sp_rust)
        },
        &sp_rust,
        &out_root,
        &mut manifest,
    );

    // 65. manifold/pitch-sync-mangler (TD-PSOLA pitch/formant/alternator/smear/MIDI-lock vocal mangler)
    let psm_src = std::fs::read_to_string(
        root.join("crates/manifold-pack-spectral/src/pitch_sync_mangler.rs"),
    )
    .unwrap();
    let psm_rust = manifold_pack_spectral::pack::pitch_sync_mangler_factory();
    compile_and_verify(
        "crates/manifold-pack-spectral/src/pitch_sync_mangler.rs",
        &psm_src,
        &LowerConfig {
            struct_name: Some("PitchSyncMangler"),
            ctor_args: vec![CtorArgBinding {
                config_key: None,
                default_blood: "DEFAULTS".into(),
                blood_type: "[f32; 9]".into(),
                clamp_range: None,
            }],
            ..LowerConfig::for_factory("lowered_pitch_sync_mangler", &psm_rust)
        },
        &psm_rust,
        &out_root,
        &mut manifest,
    );

    // 66. manifold/pitch-detector (normalized YIN F0 pitch tracker with 4 control outputs + 4-band meter)
    let pd_src =
        std::fs::read_to_string(root.join("crates/manifold-pack-spectral/src/pitch_detector.rs"))
            .unwrap();
    let pd_rust = manifold_pack_spectral::pack::pitch_detector_factory();
    compile_and_verify(
        "crates/manifold-pack-spectral/src/pitch_detector.rs",
        &pd_src,
        &LowerConfig {
            struct_name: Some("PitchDetector"),
            meter_method: Some("meter_band"),
            ctor_args: vec![CtorArgBinding {
                config_key: None,
                default_blood: "DEFAULTS".into(),
                blood_type: "[f32; 4]".into(),
                clamp_range: None,
            }],
            ..LowerConfig::for_factory("lowered_pitch_detector", &pd_rust)
        },
        &pd_rust,
        &out_root,
        &mut manifest,
    );

    // 67. manifold/fft-spectrum (2048-pt Hann radix-2 FFT analyzer with 32 log bands + parabolic peak Hz)
    let fft_src =
        std::fs::read_to_string(root.join("crates/manifold-pack-spectral/src/fft_spectrum.rs"))
            .unwrap();
    let fft_rust = manifold_pack_spectral::pack::fft_spectrum_factory();
    compile_and_verify(
        "crates/manifold-pack-spectral/src/fft_spectrum.rs",
        &fft_src,
        &LowerConfig {
            struct_name: Some("FftSpectrum"),
            meter_method: Some("meter"),
            always_active: true,
            ctor_args: vec![
                CtorArgBinding {
                    config_key: Some("smoothing".into()),
                    default_blood: "0.45f32".into(),
                    blood_type: "f32".into(),
                    clamp_range: None,
                },
                CtorArgBinding {
                    config_key: Some("floorDb".into()),
                    default_blood: "-72.0f32".into(),
                    blood_type: "f32".into(),
                    clamp_range: None,
                },
            ],
            ..LowerConfig::for_factory("lowered_fft_spectrum", &fft_rust)
        },
        &fft_rust,
        &out_root,
        &mut manifest,
    );

    // 68. manifold/spectral-smear (dual-character pitch-locked micro-loop + 512-pt 4x Hann COLA STFT smear)
    let sm_src =
        std::fs::read_to_string(root.join("crates/manifold-pack-spectral/src/spectral_smear.rs"))
            .unwrap();
    let sm_rust = manifold_pack_spectral::pack::spectral_smear_factory();
    compile_and_verify(
        "crates/manifold-pack-spectral/src/spectral_smear.rs",
        &sm_src,
        &LowerConfig {
            struct_name: Some("SpectralSmear"),
            ctor_args: vec![CtorArgBinding {
                config_key: None,
                default_blood: "DEFAULTS".into(),
                blood_type: "[f32; 6]".into(),
                clamp_range: None,
            }],
            ..LowerConfig::for_factory("lowered_spectral_smear", &sm_rust)
        },
        &sm_rust,
        &out_root,
        &mut manifest,
    );

    // 69. manifold/sine-bank (32-partial x 8-unison additive QuadraturePhasor bank with Partials input + resource)
    let sb_src =
        std::fs::read_to_string(root.join("crates/manifold-pack-spectral/src/sine_bank.rs"))
            .unwrap();
    let sb_rust = manifold_pack_spectral::pack::sine_bank_factory();
    compile_and_verify(
        "crates/manifold-pack-spectral/src/sine_bank.rs",
        &sb_src,
        &LowerConfig {
            struct_name: Some("SineBank"),
            ctor_args: vec![CtorArgBinding {
                config_key: None,
                default_blood: "DEFAULTS".into(),
                blood_type: "[f32; 11]".into(),
                clamp_range: None,
            }],
            tail: LowerTailSpec::Infinite,
            partials_input_hook: Some(LowerPartialsInputHook {
                port_idx: 1,
                method: "load_partials".into(),
            }),
            partial_resource: Some(LowerPartialResourceSpec {
                slot: Some(0),
                method: "load_partials".into(),
            }),
            post_ctor: LowerPostCtor::PreloadSingleSine("load_partials"),
            ..LowerConfig::for_factory("lowered_sine_bank", &sb_rust)
        },
        &sb_rust,
        &out_root,
        &mut manifest,
    );

    // 70–74. Partial-graph additive nodes (`partial_nodes.rs` + `spectral_targets.rs` + `temporal_partials.rs`)
    let pn_src =
        std::fs::read_to_string(root.join("crates/manifold-pack-spectral/src/partial_nodes.rs"))
            .unwrap();
    let st_src =
        std::fs::read_to_string(root.join("crates/manifold-pack-spectral/src/spectral_targets.rs"))
            .unwrap();
    let tp_src = std::fs::read_to_string(
        root.join("crates/manifold-pack-spectral/src/temporal_partials.rs"),
    )
    .unwrap();

    let pset_rust = manifold_pack_spectral::pack::partial_set_factory();
    compile_and_verify(
        "crates/manifold-pack-spectral/src/partial_nodes.rs",
        &pn_src,
        &LowerConfig {
            struct_name: Some("PartialSource"),
            partial_resource: Some(LowerPartialResourceSpec {
                slot: Some(0),
                method: "load".into(),
            }),
            ..LowerConfig::for_factory("lowered_partial_set", &pset_rust)
        },
        &pset_rust,
        &out_root,
        &mut manifest,
    );

    let pshape_rust = manifold_pack_spectral::pack::partial_shape_factory();
    compile_and_verify(
        "crates/manifold-pack-spectral/src/partial_nodes.rs",
        &pn_src,
        &LowerConfig {
            struct_name: Some("PartialShape"),
            ctor_args: vec![CtorArgBinding {
                config_key: None,
                default_blood: "SHAPE_DEFAULTS".into(),
                blood_type: "[f32; 3]".into(),
                clamp_range: None,
            }],
            extra_sources: vec![&st_src],
            ..LowerConfig::for_factory("lowered_partial_shape", &pshape_rust)
        },
        &pshape_rust,
        &out_root,
        &mut manifest,
    );

    let pdrive_rust = manifold_pack_spectral::pack::partial_drive_factory();
    compile_and_verify(
        "crates/manifold-pack-spectral/src/partial_nodes.rs",
        &pn_src,
        &LowerConfig {
            struct_name: Some("PartialDrive"),
            ctor_args: vec![CtorArgBinding {
                config_key: None,
                default_blood: "DRIVE_DEFAULTS".into(),
                blood_type: "[f32; 2]".into(),
                clamp_range: None,
            }],
            extra_sources: vec![&st_src],
            ..LowerConfig::for_factory("lowered_partial_drive", &pdrive_rust)
        },
        &pdrive_rust,
        &out_root,
        &mut manifest,
    );

    let pmorph_rust = manifold_pack_spectral::pack::partial_morph_factory();
    compile_and_verify(
        "crates/manifold-pack-spectral/src/partial_nodes.rs",
        &pn_src,
        &LowerConfig {
            struct_name: Some("PartialMorph"),
            ctor_args: vec![CtorArgBinding {
                config_key: None,
                default_blood: "MORPH_DEFAULTS".into(),
                blood_type: "[f32; 3]".into(),
                clamp_range: None,
            }],
            extra_sources: vec![&st_src],
            ..LowerConfig::for_factory("lowered_partial_morph", &pmorph_rust)
        },
        &pmorph_rust,
        &out_root,
        &mut manifest,
    );

    let tres_rust = manifold_pack_spectral::pack::temporal_resynth_factory();
    compile_and_verify(
        "crates/manifold-pack-spectral/src/partial_nodes.rs",
        &pn_src,
        &LowerConfig {
            struct_name: Some("TemporalResynth"),
            ctor_args: vec![CtorArgBinding {
                config_key: None,
                default_blood: "TEMPORAL_DEFAULTS".into(),
                blood_type: "[f32; 3]".into(),
                clamp_range: None,
            }],
            tail: LowerTailSpec::Infinite,
            partial_resource: Some(LowerPartialResourceSpec {
                slot: None,
                method: "load_frame".into(),
            }),
            commands: vec![LowerCommandSpec {
                opcode: 1,
                method: "clear".into(),
            }],
            extra_sources: vec![&tp_src],
            ..LowerConfig::for_factory("lowered_temporal_resynth", &tres_rust)
        },
        &tres_rust,
        &out_root,
        &mut manifest,
    );

    // 75. manifold/mod-matrix (8-source × 16-target sparse CV modulation matrix + cross-mod + 24 meters + live state + commands)
    let mm_src =
        std::fs::read_to_string(root.join("crates/manifold-pack-synth/src/mod_matrix.rs")).unwrap();
    let mm_rust = manifold_pack_synth::pack::mod_matrix_factory();
    compile_and_verify(
        "crates/manifold-pack-synth/src/mod_matrix.rs",
        &mm_src,
        &LowerConfig {
            struct_name: Some("ModMatrix"),
            ctor_args: vec![CtorArgBinding {
                config_key: None,
                default_blood: "__max_frames_min_4096__".into(),
                blood_type: "u64".into(),
                clamp_range: None,
            }],
            meter_method: Some("meter_band"),
            buffered_control_outputs: Some(LowerBufferedOutputsSpec {
                buf_field: "out_bufs".into(),
                stride_field: "buf_cap".into(),
            }),
            ..LowerConfig::for_factory("lowered_mod_matrix", &mm_rust)
        },
        &mm_rust,
        &out_root,
        &mut manifest,
    );

    // 76. manifold/clip-player (tempo-warped & host-PPQ quantized stereo PCM clip launcher + STEREO_PCM resource)
    let cp_src =
        std::fs::read_to_string(root.join("crates/manifold-pack-daw/src/clip_player.rs")).unwrap();
    let cp_rust = manifold_pack_daw::pack::clip_player_factory();
    compile_and_verify(
        "crates/manifold-pack-daw/src/clip_player.rs",
        &cp_src,
        &LowerConfig {
            struct_name: Some("ClipPlayer"),
            meter_method: Some("meter"),
            tail: LowerTailSpec::Infinite,
            stereo_pcm_resource: Some(LowerStereoPcmResourceSpec {
                slots: vec![0, 1],
                method: "load_stereo_interleaved".into(),
            }),
            ..LowerConfig::for_factory("lowered_clip_player", &cp_rust)
        },
        &cp_rust,
        &out_root,
        &mut manifest,
    );

    // 77. manifold/convolver (partitioned FFT convolution -> cleanly declined -> KeepRust!)
    let conv_src =
        std::fs::read_to_string(root.join("crates/manifold-pack-fx/src/convolver.rs")).unwrap();
    let conv_rust = manifold_pack_fx::pack::convolver_factory();
    compile_and_verify(
        "crates/manifold-pack-fx/src/convolver.rs",
        &conv_src,
        &LowerConfig {
            struct_name: Some("Convolver"),
            ..LowerConfig::for_factory("lowered_convolver", &conv_rust)
        },
        &conv_rust,
        &out_root,
        &mut manifest,
    );

    // 78. manifold/wavetable-osc (OnceLock global mipmap table -> cleanly declined -> KeepRust!)
    let wt_src =
        std::fs::read_to_string(root.join("crates/manifold-pack-synth/src/wavetable_osc.rs"))
            .unwrap();
    let wt_rust = manifold_pack_synth::pack::wavetable_osc_factory();
    compile_and_verify(
        "crates/manifold-pack-synth/src/wavetable_osc.rs",
        &wt_src,
        &LowerConfig {
            struct_name: Some("WavetableOsc"),
            ..LowerConfig::for_factory("lowered_wavetable_osc", &wt_rust)
        },
        &wt_rust,
        &out_root,
        &mut manifest,
    );

    // 79. manifold/granulator (Arc<[f32]> shared stereo source -> cleanly declined -> KeepRust!)
    let gr_src =
        std::fs::read_to_string(root.join("crates/manifold-pack-spectral/src/granulator.rs"))
            .unwrap();
    let gr_rust = manifold_pack_spectral::pack::granulator_factory();
    compile_and_verify(
        "crates/manifold-pack-spectral/src/granulator.rs",
        &gr_src,
        &LowerConfig {
            struct_name: Some("Granulator"),
            ..LowerConfig::for_factory("lowered_granulator", &gr_rust)
        },
        &gr_rust,
        &out_root,
        &mut manifest,
    );

    // 80. manifold/phase-vocoder (dynamic fft_order StereoFft -> cleanly declined -> KeepRust!)
    let pv_src =
        std::fs::read_to_string(root.join("crates/manifold-pack-spectral/src/phase_vocoder.rs"))
            .unwrap();
    let pv_rust = manifold_pack_spectral::pack::phase_vocoder_factory();
    compile_and_verify(
        "crates/manifold-pack-spectral/src/phase_vocoder.rs",
        &pv_src,
        &LowerConfig {
            struct_name: Some("PhaseVocoder"),
            ..LowerConfig::for_factory("lowered_phase_vocoder", &pv_rust)
        },
        &pv_rust,
        &out_root,
        &mut manifest,
    );

    let manifest_json = serde_json::to_string_pretty(&manifest.to_json()).unwrap();
    let manifest_path = out_root.join("promotion-manifest.json");
    std::fs::write(&manifest_path, &manifest_json).expect("write promotion-manifest.json");
    println!(
        "\n=== Combined Auto-Lowered Promotion Manifest ({}) ===",
        manifest_path.display()
    );
    println!("{manifest_json}");
}
