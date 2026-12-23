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
    BloodDynamicPack, CtorArgBinding, DeploymentTarget, LowerConfig, LowerTailSpec,
    OracleThresholds, PromotionEntry, PromotionManifest, evaluate_equivalence,
    lower_rust_dsp_to_blood,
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
    let lowered = match lower_rust_dsp_to_blood(rust_src, cfg) {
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

    println!("  [ORACLE SCENARIOS vs real manifold-pack-fx Rust factory]");
    for sc in &report.scenarios {
        println!(
            "    [{status}] {name:<25} samples={samples:<6} max_diff={max:.3e} rms_diff={rms:.3e}{err}",
            status = if sc.passed { "PASS" } else { "FAIL" },
            name = sc.name,
            samples = sc.samples_compared,
            max = sc.max_abs_diff,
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
        host_entry = host_entry.with_artifact(format!(
            "{}/lib{}.so",
            lowered.package_name, lowered.package_name
        ));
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
            package_name: "lowered_mid_side",
            struct_name: Some("MidSide"),
            spec: mid_side_rust.spec(),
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
            meter_method: None,
            tail: LowerTailSpec::Zero,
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
            package_name: "lowered_noise_gate",
            struct_name: Some("NoiseGate"),
            spec: noise_gate_rust.spec(),
            ctor_args: vec![],
            meter_method: Some("gain_reduction_db"),
            tail: LowerTailSpec::Zero,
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
            package_name: "lowered_transient_shaper",
            struct_name: Some("TransientShaper"),
            spec: ts_rust.spec(),
            ctor_args: vec![CtorArgBinding {
                config_key: None,
                default_blood: "DEFAULTS".into(),
                blood_type: "[f32; 4]".into(),
                clamp_range: None,
            }],
            meter_method: Some("meter"),
            tail: LowerTailSpec::Zero,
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
            package_name: "lowered_compressor",
            struct_name: Some("Compressor"),
            spec: comp_rust.spec(),
            ctor_args: vec![CtorArgBinding {
                config_key: None,
                default_blood: "fn_defaults()".into(),
                blood_type: "[f32; 12]".into(),
                clamp_range: None,
            }],
            meter_method: Some("gain_reduction_db"),
            tail: LowerTailSpec::Zero,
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
            package_name: "lowered_allpass",
            struct_name: Some("Allpass"),
            spec: ap_rust.spec(),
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
            meter_method: None,
            tail: LowerTailSpec::Seconds(4.0),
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
            package_name: "lowered_comb",
            struct_name: Some("Comb"),
            spec: comb_rust.spec(),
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
            meter_method: None,
            tail: LowerTailSpec::Seconds(4.0),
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
            package_name: "lowered_stereo_delay",
            struct_name: Some("StereoDelay"),
            spec: sd_rust.spec(),
            ctor_args: vec![CtorArgBinding {
                config_key: None,
                default_blood: "fn_defaults()".into(),
                blood_type: "[f32; 16]".into(),
                clamp_range: None,
            }],
            meter_method: None,
            tail: LowerTailSpec::Seconds(4.0),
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
            package_name: "lowered_bit_crusher",
            struct_name: Some("BitCrusher"),
            spec: bc_rust.spec(),
            ctor_args: vec![CtorArgBinding {
                config_key: None,
                default_blood: "DEFAULTS".into(),
                blood_type: "[f32; 5]".into(),
                clamp_range: None,
            }],
            meter_method: None,
            tail: LowerTailSpec::Zero,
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
            package_name: "lowered_stereo_widener",
            struct_name: Some("StereoWidener"),
            spec: sw_rust.spec(),
            ctor_args: vec![CtorArgBinding {
                config_key: None,
                default_blood: "DEFAULTS".into(),
                blood_type: "[f32; 3]".into(),
                clamp_range: None,
            }],
            meter_method: Some("correlation"),
            tail: LowerTailSpec::Zero,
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
            package_name: "lowered_reverse_delay",
            struct_name: Some("ReverseDelay"),
            spec: rd_rust.spec(),
            ctor_args: vec![CtorArgBinding {
                config_key: None,
                default_blood: "DEFAULTS".into(),
                blood_type: "[f32; 4]".into(),
                clamp_range: None,
            }],
            meter_method: None,
            tail: LowerTailSpec::Seconds(4.0),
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
            package_name: "lowered_chaos_osc",
            struct_name: Some("ChaosOsc"),
            spec: co_rust.spec(),
            ctor_args: vec![],
            meter_method: None,
            tail: LowerTailSpec::Infinite,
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
            package_name: "lowered_analog_filter",
            struct_name: Some("AnalogFilter"),
            spec: af_rust.spec(),
            ctor_args: vec![CtorArgBinding {
                config_key: None,
                default_blood: "DEFAULTS".into(),
                blood_type: "[f32; 8]".into(),
                clamp_range: None,
            }],
            meter_method: None,
            tail: LowerTailSpec::Seconds(0.5),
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
            package_name: "lowered_resonator",
            struct_name: Some("Resonator"),
            spec: res_rust.spec(),
            ctor_args: vec![CtorArgBinding {
                config_key: None,
                default_blood: "DEFAULTS".into(),
                blood_type: "[f32; 3]".into(),
                clamp_range: None,
            }],
            meter_method: None,
            tail: LowerTailSpec::Seconds(8.0),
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
            package_name: "lowered_loudness_meter",
            struct_name: Some("LoudnessMeter"),
            spec: lm_rust.spec(),
            ctor_args: vec![],
            meter_method: Some("meter"),
            tail: LowerTailSpec::Zero,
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
            package_name: "lowered_channel_strip",
            struct_name: Some("ChannelStrip"),
            spec: cs_rust.spec(),
            ctor_args: vec![],
            meter_method: Some("meter"),
            tail: LowerTailSpec::Zero,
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
            package_name: "lowered_foa_rotator",
            struct_name: Some("FoaRotator"),
            spec: fr_rust.spec(),
            ctor_args: vec![],
            meter_method: None,
            tail: LowerTailSpec::Zero,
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
            package_name: "lowered_foa_decoder",
            struct_name: Some("FoaDecoder"),
            spec: fd_rust.spec(),
            ctor_args: vec![],
            meter_method: None,
            tail: LowerTailSpec::Zero,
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
            package_name: "lowered_bus_mixer",
            struct_name: Some("BusMixer"),
            spec: bm_rust.spec(),
            ctor_args: vec![],
            meter_method: Some("meter"),
            tail: LowerTailSpec::Zero,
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
            package_name: "lowered_crossfade_router",
            struct_name: Some("CrossfadeRouter"),
            spec: cr_rust.spec(),
            ctor_args: vec![],
            meter_method: None,
            tail: LowerTailSpec::Zero,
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
            package_name: "lowered_foa_mixer",
            struct_name: Some("FoaMixer"),
            spec: fm_rust.spec(),
            ctor_args: vec![],
            meter_method: None,
            tail: LowerTailSpec::Zero,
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
            package_name: "lowered_modal_bank",
            struct_name: Some("ModalBank"),
            spec: mb_rust.spec(),
            ctor_args: vec![CtorArgBinding {
                config_key: None,
                default_blood: "DEFAULTS".into(),
                blood_type: "[f32; 8]".into(),
                clamp_range: None,
            }],
            meter_method: None,
            tail: LowerTailSpec::Seconds(6.0),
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
            package_name: "lowered_multiband_dynamics",
            struct_name: Some("MultibandDynamics"),
            spec: mbd_rust.spec(),
            ctor_args: vec![],
            meter_method: Some("meter"),
            tail: LowerTailSpec::Zero,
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
            package_name: "lowered_vocoder",
            struct_name: Some("Vocoder"),
            spec: voc_rust.spec(),
            ctor_args: vec![],
            meter_method: None,
            tail: LowerTailSpec::Zero,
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
            package_name: "lowered_spectrum_analyzer",
            struct_name: Some("SpectrumAnalyzer"),
            spec: sa_rust.spec(),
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
            tail: LowerTailSpec::Zero,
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
            package_name: "lowered_three_band_eq",
            struct_name: Some("LegacyEq"),
            spec: eq3_rust.spec(),
            ctor_args: vec![CtorArgBinding {
                config_key: None,
                default_blood: "DEFAULTS".into(),
                blood_type: "[f32; 9]".into(),
                clamp_range: None,
            }],
            meter_method: None,
            tail: LowerTailSpec::Zero,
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
            package_name: "lowered_phaser",
            struct_name: Some("Phaser"),
            spec: ph_rust.spec(),
            ctor_args: vec![CtorArgBinding {
                config_key: None,
                default_blood: "fn_defaults()".into(),
                blood_type: "[f32; 5]".into(),
                clamp_range: None,
            }],
            meter_method: None,
            tail: LowerTailSpec::Seconds(0.5),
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
            package_name: "lowered_frequency_shift",
            struct_name: Some("FrequencyShift"),
            spec: fs_rust.spec(),
            ctor_args: vec![CtorArgBinding {
                config_key: None,
                default_blood: "DEFAULTS".into(),
                blood_type: "[f32; 2]".into(),
                clamp_range: None,
            }],
            meter_method: None,
            tail: LowerTailSpec::Zero,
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
            package_name: "lowered_multiband_split",
            struct_name: Some("MultibandSplit"),
            spec: mbs_rust.spec(),
            ctor_args: vec![CtorArgBinding {
                config_key: None,
                default_blood: "DEFAULTS".into(),
                blood_type: "[f32; 2]".into(),
                clamp_range: None,
            }],
            meter_method: None,
            tail: LowerTailSpec::Zero,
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
            package_name: "lowered_harmonic_fm_shifter",
            struct_name: Some("HarmonicFmShifter"),
            spec: hfm_rust.spec(),
            ctor_args: vec![CtorArgBinding {
                config_key: None,
                default_blood: "DEFAULTS".into(),
                blood_type: "[f32; 4]".into(),
                clamp_range: None,
            }],
            meter_method: None,
            tail: LowerTailSpec::Zero,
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
            package_name: "lowered_fm_operator",
            struct_name: Some("FmOperator"),
            spec: fmo_rust.spec(),
            ctor_args: vec![CtorArgBinding {
                config_key: None,
                default_blood: "DEFAULTS".into(),
                blood_type: "[f32; 9]".into(),
                clamp_range: None,
            }],
            meter_method: None,
            tail: LowerTailSpec::Zero,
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
            package_name: "lowered_eq8",
            struct_name: Some("Eq8"),
            spec: eq8_rust.spec(),
            ctor_args: vec![CtorArgBinding {
                config_key: None,
                default_blood: "fn_defaults()".into(),
                blood_type: "[f32; 42]".into(),
                clamp_range: None,
            }],
            meter_method: Some("response_db_at"),
            tail: LowerTailSpec::Zero,
        },
        &eq8_rust,
        &out_root,
        &mut manifest,
    );

    // 32. manifold/convolver (partitioned FFT convolution -> cleanly declined -> KeepRust!)
    let conv_src =
        std::fs::read_to_string(root.join("crates/manifold-pack-fx/src/convolver.rs")).unwrap();
    let conv_rust = manifold_pack_fx::pack::convolver_factory();
    compile_and_verify(
        "crates/manifold-pack-fx/src/convolver.rs",
        &conv_src,
        &LowerConfig {
            package_name: "lowered_convolver",
            struct_name: Some("Convolver"),
            spec: conv_rust.spec(),
            ctor_args: vec![],
            meter_method: None,
            tail: LowerTailSpec::Zero,
        },
        &conv_rust,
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
