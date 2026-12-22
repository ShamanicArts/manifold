//! End-to-end Rust-DSP → Blood lowerer + Blood build + Step 2 Equivalence Oracle demo
//! on REAL unmodified production `manifold-pack-fx` source files:
//!
//! 1. `crates/manifold-pack-fx/src/mid_side.rs`   (`manifold/mid-side` — pure linear stereo DSP)
//! 2. `crates/manifold-pack-fx/src/noise_gate.rs` (`manifold/noise-gate` — stateful dynamics + sidechain + meter)
//! 3. `crates/manifold-pack-fx/src/allpass.rs`    (`manifold/allpass` — uses `Ring`/`SleepGate`, cleanly declined → KeepRust!)
//!
//! Run with:
//! ```sh
//! export PATH="$HOME/.blood/bin:$PATH"
//! cargo run --release -p manifold-blood --example lower_pack_fx
//! ```

use std::path::{Path, PathBuf};
use std::process::Command;

use manifold_blood::{
    BloodDynamicPack, BloodNodeFactory, CtorArgBinding, DeploymentTarget, LowerConfig,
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
    println!("\n============================================================");
    println!(
        "Lowering `{}` ({}) from production Rust source...",
        cfg.spec.type_id, label
    );
    let lowered = match lower_rust_dsp_to_blood(rust_src, cfg) {
        Ok(pkg) => pkg,
        Err(err) => {
            println!("  [DECLINED → KEEP RUST] {err}");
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
    // 1. Run Blood test (includes auto-generated @budget(max_heap_allocs: 0, max_buffer_copies: 0) check!)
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

    // 2. Build native cdylib (.so)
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

    // 3. Build wasm32 cdylib (.wasm)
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

    // 4. Load the newly compiled Blood .so and run Step 2's Equivalence Oracle against the REAL manifold-pack-fx Rust factory!
    let pack = unsafe { BloodDynamicPack::open(&so_path) }.expect("dlopen auto-lowered Blood .so");
    let entry = &pack.entries()[0];
    let blood_factory =
        BloodNodeFactory::from_static(entry.spec.clone(), entry.capabilities, pack.vtable());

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
    let host_entry = PromotionEntry::from_report(DeploymentTarget::current_host(), &report);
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
            PathBuf::from("/home/shamanic/.bb/thread-storage/thr_47w3xri4gh/tmp/blood-lab/lowered")
        });
    std::fs::create_dir_all(&out_root).expect("create output dir");

    let mut manifest = PromotionManifest::new();

    // 1. REAL `manifold/mid-side` from `crates/manifold-pack-fx/src/mid_side.rs`
    let mid_side_src =
        std::fs::read_to_string(root.join("crates/manifold-pack-fx/src/mid_side.rs"))
            .expect("read mid_side.rs");
    let mid_side_rust = manifold_pack_fx::pack::mid_side_factory();
    let mid_side_cfg = LowerConfig {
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
    };
    compile_and_verify(
        "crates/manifold-pack-fx/src/mid_side.rs",
        &mid_side_src,
        &mid_side_cfg,
        &mid_side_rust,
        &out_root,
        &mut manifest,
    );

    // 2. REAL `manifold/noise-gate` from `crates/manifold-pack-fx/src/noise_gate.rs`
    let noise_gate_src =
        std::fs::read_to_string(root.join("crates/manifold-pack-fx/src/noise_gate.rs"))
            .expect("read noise_gate.rs");
    let noise_gate_rust = manifold_pack_fx::pack::noise_gate_factory();
    let noise_gate_cfg = LowerConfig {
        package_name: "lowered_noise_gate",
        struct_name: Some("NoiseGate"),
        spec: noise_gate_rust.spec(),
        ctor_args: vec![],
        meter_method: Some("gain_reduction_db"),
    };
    compile_and_verify(
        "crates/manifold-pack-fx/src/noise_gate.rs",
        &noise_gate_src,
        &noise_gate_cfg,
        &noise_gate_rust,
        &out_root,
        &mut manifest,
    );

    // 3. REAL `manifold/allpass` from `crates/manifold-pack-fx/src/allpass.rs` (expected clean decline -> KeepRust!)
    let allpass_src = std::fs::read_to_string(root.join("crates/manifold-pack-fx/src/allpass.rs"))
        .expect("read allpass.rs");
    let allpass_rust = manifold_pack_fx::pack::allpass_factory();
    let allpass_cfg = LowerConfig {
        package_name: "lowered_allpass",
        struct_name: Some("Allpass"),
        spec: allpass_rust.spec(),
        ctor_args: vec![],
        meter_method: None,
    };
    compile_and_verify(
        "crates/manifold-pack-fx/src/allpass.rs",
        &allpass_src,
        &allpass_cfg,
        &allpass_rust,
        &out_root,
        &mut manifest,
    );

    println!("\n=== Combined Auto-Lowered Promotion Manifest ===");
    println!(
        "{}",
        serde_json::to_string_pretty(&manifest.to_json()).unwrap()
    );
}
