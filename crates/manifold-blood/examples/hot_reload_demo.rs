//! Live Native Blood Hot-Reload Demo with Schema-Checked Zero-Alloc State Handoff.
//!
//! Demonstrates:
//!   1. Compile `v1` of an SDK-authored Blood DSP node (`--emit cdylib --opt 3`),
//!      stream audio through it, and build up live parameter/filter/meter state.
//!   2. Edit the `.blood` DSP formula on disk (`v1` -> `v2` keeping the same `@repr(C)`
//!      state layout + `STATE_SCHEMA`), recompile `v2.so` off the audio thread, measure
//!      exact edit -> `.so` latency, load `v2.so`, and hand off live state via
//!      `CustomNode::transfer_state_from` (zero heap allocations!).
//!   3. Verify `v2` preserves `v1`'s exact runtime parameters & filter state while
//!      immediately rendering the new `v2` DSP curve.
//!   4. Edit `STATE_SCHEMA` (`v3` — simulating an incompatible struct layout change),
//!      recompile `v3.so`, and prove `transfer_state_from` cleanly returns `false`
//!      without corrupting memory.
//!
//! Run with:
//! ```sh
//! export PATH="$HOME/.blood/bin:$PATH"
//! cargo run --release -p manifold-blood --example hot_reload_demo
//! ```

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

use manifold_blood::{BloodDynamicPack, BloodNodeFactory};
use manifold_node::SignalKind;
use manifold_node::custom_node::{
    CustomNode, CustomNodeConfig, CustomNodeFactory, CustomProcessCtx, MAX_CUSTOM_PORTS,
};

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

fn compile_so(pkg_dir: &Path, out_so: &Path) -> f64 {
    let t0 = Instant::now();
    let out = Command::new(blood_bin())
        .args([
            "build",
            "blood_tape_saturator.root",
            "--emit",
            "cdylib",
            "--opt",
            "3",
            "-o",
            out_so.to_str().unwrap(),
        ])
        .current_dir(pkg_dir)
        .output()
        .expect("run blood build");
    let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
    if !out.status.success() {
        eprintln!(
            "blood build failed:\n{}\n{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        std::process::exit(1);
    }
    elapsed_ms
}

fn render_block(node: &mut dyn CustomNode, in_l: &[f32], in_r: &[f32]) -> (Vec<f32>, Vec<f32>) {
    let frames = in_l.len();
    let mut out_l = vec![0.0_f32; frames];
    let mut out_r = vec![0.0_f32; frames];
    let mut input_signals = [SignalKind::Audio; MAX_CUSTOM_PORTS];
    let mut input_left: [&[f32]; MAX_CUSTOM_PORTS] = [&[]; MAX_CUSTOM_PORTS];
    let mut input_right: [&[f32]; MAX_CUSTOM_PORTS] = [&[]; MAX_CUSTOM_PORTS];
    input_signals[0] = SignalKind::Audio;
    input_left[0] = in_l;
    input_right[0] = in_r;
    let mut output_signals = [SignalKind::Audio; MAX_CUSTOM_PORTS];
    output_signals[0] = SignalKind::Audio;
    let mut extra: Vec<Vec<f32>> = Vec::new();
    let mut ctx = CustomProcessCtx::new(
        frames,
        48_000.0,
        frames,
        1,
        input_signals,
        input_left,
        input_right,
        1,
        output_signals,
        &mut out_l,
        &mut out_r,
        &mut extra,
    );
    node.process(&mut ctx);
    (out_l, out_r)
}

fn main() {
    let root = workspace_root();
    let tmp_ws =
        PathBuf::from("/home/shamanic/.bb/thread-storage/thr_47w3xri4gh/tmp/blood-lab/hot-reload");
    let pkg_dir = tmp_ws.join("node");
    let sdk_dst = tmp_ws.join("sdk");
    let _ = std::fs::remove_dir_all(&tmp_ws);
    std::fs::create_dir_all(pkg_dir.join("src")).unwrap();
    std::fs::create_dir_all(sdk_dst.join("src")).unwrap();
    std::fs::create_dir_all(sdk_dst.join("c")).unwrap();

    // Mirror sdk + example into scratch workspace so repo files stay untouched.
    std::fs::write(
        tmp_ws.join("workspace.blood"),
        "Workspace {\n    members: [\"sdk\", \"node\"],\n}\n",
    )
    .unwrap();
    std::fs::copy(
        root.join("sdk/blood/manifold_node/package.blood"),
        sdk_dst.join("package.blood"),
    )
    .unwrap();
    std::fs::copy(
        root.join("sdk/blood/manifold_node/c/rt_mem.c"),
        sdk_dst.join("c/rt_mem.c"),
    )
    .unwrap();
    std::fs::copy(
        root.join("sdk/blood/manifold_node/src/lib.blood"),
        sdk_dst.join("src/lib.blood"),
    )
    .unwrap();

    let pkg_toml = r#"Package {
    name: "blood_tape_saturator",
    entry: "blood_tape_saturator.root",
    caps: [],
    deps: [
        Dep { name: "manifold_node", source: .Path { path: "../sdk" }, allow_ffi: true },
    ],
    ffi: Ffi { symbols: ["manifold_node_*"] },
}
"#;
    std::fs::write(pkg_dir.join("package.blood"), pkg_toml).unwrap();
    let orig_src =
        std::fs::read_to_string(root.join("examples/blood-tape-saturator/src/lib.blood")).unwrap();
    let lib_blood = pkg_dir.join("src/lib.blood");
    std::fs::write(&lib_blood, &orig_src).unwrap();

    // 1. Build & run v1
    let so_v1 = tmp_ws.join("libhot_sat_v1.so");
    let ms_v1 = compile_so(&pkg_dir, &so_v1);
    let pack_v1 = unsafe { BloodDynamicPack::open(&so_v1) }.expect("load v1");
    let e1 = &pack_v1.entries()[0];
    let f1 = BloodNodeFactory::from_static(e1.spec.clone(), e1.capabilities, pack_v1.vtable());
    assert!(
        f1.capabilities().transfers_live_state,
        "SDK pack should advertise transfers_live_state"
    );
    let mut node_v1 = f1.prepare(&CustomNodeConfig::new(), 48_000.0, 128).unwrap();

    // Mutate live parameters away from defaults and drive audio to warm up filter state.
    assert!(node_v1.set_parameter(0, 7.5));
    assert!(node_v1.set_parameter(2, 0.72));
    assert!(node_v1.set_parameter(3, 0.9));
    let mut in_l = [0.0_f32; 128];
    let mut in_r = [0.0_f32; 128];
    for i in 0..128 {
        let t = i as f32 / 48_000.0;
        in_l[i] = 0.55 * (std::f32::consts::TAU * 220.0 * t).sin();
        in_r[i] = 0.55 * (std::f32::consts::TAU * 330.0 * t).cos();
    }
    let (out_v1, _) = render_block(&mut *node_v1, &in_l, &in_r);
    let v1_peak = node_v1.meter(0).unwrap();
    println!(
        "[v1] built in {ms_v1:.0} ms | drive={:.2} warmth={:.2} | sample[64]={:.5} | meter_peak={v1_peak:.5}",
        node_v1.parameter_target(0).unwrap(),
        node_v1.parameter_target(2).unwrap(),
        out_v1[64],
    );

    // 2. Live-edit DSP code on disk (v2: add 0.5x soft-clipped output trim, SAME @repr(C) state struct!)
    let v2_src = orig_src.replace(
        "let sample: f32 = inp + (warmth - inp) * mix",
        "let sample: f32 = (inp + (warmth - inp) * mix) * 0.5f32",
    );
    assert_ne!(orig_src, v2_src, "edit must mutate DSP source");
    std::fs::write(&lib_blood, &v2_src).unwrap();

    let so_v2 = tmp_ws.join("libhot_sat_v2.so");
    let ms_v2 = compile_so(&pkg_dir, &so_v2);
    let pack_v2 = unsafe { BloodDynamicPack::open(&so_v2) }.expect("load v2");
    let e2 = &pack_v2.entries()[0];
    let f2 = BloodNodeFactory::from_static(e2.spec.clone(), e2.capabilities, pack_v2.vtable());
    let mut node_v2 = f2.prepare(&CustomNodeConfig::new(), 48_000.0, 128).unwrap();

    // Handoff live state from v1 -> v2 (zero heap allocations, schema-checked!)
    let transferred = node_v2.transfer_state_from(&mut *node_v1, &[]);
    assert!(
        transferred,
        "matching schema must transfer live state cleanly"
    );
    assert!((node_v2.parameter_target(0).unwrap() - 7.5).abs() < 1e-6);
    assert!((node_v2.parameter_target(2).unwrap() - 0.72).abs() < 1e-6);
    assert!((node_v2.meter(0).unwrap() - v1_peak).abs() < 1e-6);

    let (out_v2, _) = render_block(&mut *node_v2, &in_l, &in_r);
    assert!(out_v2.iter().all(|s| s.is_finite()));
    assert!(
        (out_v2[64].abs() - out_v1[64].abs() * 0.5).abs() < 0.15,
        "v2 should immediately render the updated 0.5x DSP formula"
    );
    println!(
        "[v2] hot-rebuilt in {ms_v2:.0} ms | transfer_state_from=true | preserved drive={:.2} warmth={:.2} | new sample[64]={:.5} (vs v1 {:.5})",
        node_v2.parameter_target(0).unwrap(),
        node_v2.parameter_target(2).unwrap(),
        out_v2[64],
        out_v1[64],
    );

    // 3. Incompatible schema edit (v3: bumped STATE_SCHEMA) -> must safely refuse transfer!
    let v3_src = v2_src.replace(
        "const STATE_SCHEMA: u64 = 0x5441_5045_5341_5431u64",
        "const STATE_SCHEMA: u64 = 0x5441_5045_5341_5432u64",
    );
    std::fs::write(&lib_blood, &v3_src).unwrap();

    let so_v3 = tmp_ws.join("libhot_sat_v3.so");
    let ms_v3 = compile_so(&pkg_dir, &so_v3);
    let pack_v3 = unsafe { BloodDynamicPack::open(&so_v3) }.expect("load v3");
    let e3 = &pack_v3.entries()[0];
    let f3 = BloodNodeFactory::from_static(e3.spec.clone(), e3.capabilities, pack_v3.vtable());
    let mut node_v3 = f3.prepare(&CustomNodeConfig::new(), 48_000.0, 128).unwrap();

    let refused = node_v3.transfer_state_from(&mut *node_v2, &[]);
    assert!(
        !refused,
        "mismatched STATE_SCHEMA must cleanly refuse state copy"
    );
    assert!(
        (node_v3.parameter_target(0).unwrap() - 2.0).abs() < 1e-6,
        "refused transfer must leave v3 at clean default drive=2.0"
    );
    println!(
        "[v3] schema-bump rebuilt in {ms_v3:.0} ms | transfer_state_from=false (safely refused!) | clean default drive={:.2}",
        node_v3.parameter_target(0).unwrap(),
    );

    // Keep packs alive until after nodes drop.
    drop(node_v3);
    drop(node_v2);
    drop(node_v1);
    drop(pack_v3);
    drop(pack_v2);
    drop(pack_v1);
}
