//! Deterministic Rust-vs-Blood Equivalence Oracle & Per-Target Promotion Gate.
//!
//! Evaluates `examples/blood-tape-saturator` against the reference Rust
//! `shamanic/tape-saturator` across all 7 deterministic scenarios + ABBA speed
//! and prints a machine-readable JSON promotion manifest.
//!
//! Run with:
//! ```sh
//! cargo run --release -p manifold-blood --example oracle_gate
//! ```

use std::path::PathBuf;

use manifold_blood::{
    BloodDynamicPack, BloodNodeFactory, DeploymentTarget, OracleThresholds, PromotionEntry,
    PromotionManifest, decide_promotion, evaluate_equivalence, register_promoted_factory,
};
use manifold_node::GraphError;
use manifold_node::custom_node::{
    CustomNode, CustomNodeConfig, CustomNodeFactory, CustomNodeSpec, CustomParamSpec,
    CustomPortSpec, CustomProcessCtx, NodeRegistry,
};

struct RustTapeSaturator {
    sample_rate: f32,
    drive_target: f32,
    bias_target: f32,
    warmth_target: f32,
    mix_target: f32,
    drive_cur: f32,
    mix_cur: f32,
    smoothing: f32,
    dc_pole: f32,
    warmth_coeff: f32,
    dc_in: [f32; 2],
    dc_out: [f32; 2],
    warmth_state: [f32; 2],
    peak: f32,
    saturation: f32,
}

impl RustTapeSaturator {
    fn warmth_coeff(sample_rate: f32, warmth: f32) -> f32 {
        let cutoff = (18_000.0 * (300.0_f32 / 18_000.0).powf(warmth)).min(0.45 * sample_rate);
        1.0 - (-std::f32::consts::TAU * cutoff / sample_rate).exp()
    }
}

impl CustomNode for RustTapeSaturator {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let frames = ctx.frames();
        let Some([in_l, in_r]) = ctx.input_audio(0) else {
            return;
        };
        let Some([out_l, out_r]) = ctx.output_audio(0) else {
            return;
        };
        let bias = self.bias_target;
        let bias_offset = bias.tanh();
        let start_drive = self.drive_cur;
        let start_mix = self.mix_cur;
        let mut peak = 0.0_f32;
        let mut driven_peak = 0.0_f32;

        for (ch, (inp_ch, out_ch)) in [(in_l, out_l), (in_r, out_r)].into_iter().enumerate() {
            let mut drive = start_drive;
            let mut mix = start_mix;
            let mut dc_in = self.dc_in[ch];
            let mut dc_out = self.dc_out[ch];
            let mut warmth = self.warmth_state[ch];
            for i in 0..frames {
                drive += (self.drive_target - drive) * self.smoothing;
                mix += (self.mix_target - mix) * self.smoothing;
                let inp = inp_ch[i];
                let driven = drive * inp + bias;
                driven_peak = driven_peak.max(driven.abs());
                let shaped = (driven.tanh() - bias_offset) / drive.tanh();
                let blocked = shaped - dc_in + self.dc_pole * dc_out;
                dc_in = shaped;
                dc_out = blocked;
                warmth += (blocked - warmth) * self.warmth_coeff;
                let sample = inp + (warmth - inp) * mix;
                out_ch[i] = sample;
                peak = peak.max(sample.abs());
            }
            self.dc_in[ch] = dc_in;
            self.dc_out[ch] = dc_out;
            self.warmth_state[ch] = warmth;
            if ch == 1 {
                self.drive_cur = drive;
                self.mix_cur = mix;
            }
        }
        self.peak = peak;
        self.saturation = if driven_peak > 1e-6 {
            (1.0 - driven_peak.tanh() / driven_peak).clamp(0.0, 1.0)
        } else {
            0.0
        };
    }

    fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        match id {
            0 if (0.5..=12.0).contains(&value) => self.drive_target = value,
            1 if (-0.5..=0.5).contains(&value) => self.bias_target = value,
            2 if (0.0..=1.0).contains(&value) => {
                self.warmth_target = value;
                self.warmth_coeff = Self::warmth_coeff(self.sample_rate, value);
            }
            3 if (0.0..=1.0).contains(&value) => self.mix_target = value,
            _ => return false,
        }
        true
    }

    fn parameter_target(&self, id: u32) -> Option<f32> {
        match id {
            0 => Some(self.drive_target),
            1 => Some(self.bias_target),
            2 => Some(self.warmth_target),
            3 => Some(self.mix_target),
            _ => None,
        }
    }

    fn reset(&mut self) {
        self.drive_cur = self.drive_target;
        self.mix_cur = self.mix_target;
        self.dc_in = [0.0; 2];
        self.dc_out = [0.0; 2];
        self.warmth_state = [0.0; 2];
        self.peak = 0.0;
        self.saturation = 0.0;
    }

    fn meter(&self, band: usize) -> Option<f32> {
        match band {
            0 => Some(self.peak),
            1 => Some(self.saturation),
            _ => None,
        }
    }
}

struct RustTapeFactory(CustomNodeSpec);

impl RustTapeFactory {
    fn new() -> Self {
        Self(CustomNodeSpec {
            type_id: "shamanic/tape-saturator".into(),
            display_name: "Tape Saturator".into(),
            version: "0.1.0".into(),
            inputs: vec![CustomPortSpec::audio("in")],
            outputs: vec![CustomPortSpec::audio("out")],
            parameters: vec![
                CustomParamSpec::float(0, "drive", "Drive", 0.5, 12.0, 2.0, "x"),
                CustomParamSpec::float(1, "bias", "Bias", -0.5, 0.5, 0.0, ""),
                CustomParamSpec::float(2, "warmth", "Warmth", 0.0, 1.0, 0.35, ""),
                CustomParamSpec::float(3, "mix", "Mix", 0.0, 1.0, 1.0, ""),
            ],
        })
    }
}

impl CustomNodeFactory for RustTapeFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.0
    }

    fn prepare(
        &self,
        config: &CustomNodeConfig,
        sample_rate: f32,
        _max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        let drive = config.get_f32("drive").unwrap_or(2.0).clamp(0.5, 12.0);
        let bias = config.get_f32("bias").unwrap_or(0.0).clamp(-0.5, 0.5);
        let warmth = config.get_f32("warmth").unwrap_or(0.35).clamp(0.0, 1.0);
        let mix = config.get_f32("mix").unwrap_or(1.0).clamp(0.0, 1.0);
        Ok(Box::new(RustTapeSaturator {
            sample_rate,
            drive_target: drive,
            bias_target: bias,
            warmth_target: warmth,
            mix_target: mix,
            drive_cur: drive,
            mix_cur: mix,
            smoothing: 1.0 - (-1.0 / (0.005 * sample_rate)).exp(),
            dc_pole: (-std::f32::consts::TAU * 10.0 / sample_rate).exp(),
            warmth_coeff: RustTapeSaturator::warmth_coeff(sample_rate, warmth),
            dc_in: [0.0; 2],
            dc_out: [0.0; 2],
            warmth_state: [0.0; 2],
            peak: 0.0,
            saturation: 0.0,
        }))
    }
}

fn main() {
    let so_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("examples/blood-tape-saturator/dist/libblood_tape_saturator.so");

    let pack = unsafe { BloodDynamicPack::open(&so_path) }.expect("open Blood cdylib");
    let entry = &pack.entries()[0];
    let blood_factory =
        BloodNodeFactory::from_static(entry.spec.clone(), entry.capabilities, pack.vtable());
    let rust_factory = RustTapeFactory::new();

    // 1. Speed-gated policy (default: min_speedup = 0.95)
    let speed_report = evaluate_equivalence(
        &rust_factory,
        &blood_factory,
        48_000.0,
        OracleThresholds::default(),
    );

    // 2. Parity-only / bit-determinism policy (min_speedup = 0.0)
    let parity_report = evaluate_equivalence(
        &rust_factory,
        &blood_factory,
        48_000.0,
        OracleThresholds::parity_only(),
    );

    println!("=== Oracle Scenarios (shamanic/tape-saturator @ 48 kHz) ===");
    for sc in &speed_report.scenarios {
        println!(
            "  [{status}] {name:<25} samples={samples:<6} max_diff={max:.3e} rms_diff={rms:.3e}",
            status = if sc.passed { "PASS" } else { "FAIL" },
            name = sc.name,
            samples = sc.samples_compared,
            max = sc.max_abs_diff,
            rms = sc.rms_diff,
        );
    }
    if let Some(t) = speed_report.timing {
        println!(
            "  [ABBA] rust={:.2} ns/fr | blood={:.2} ns/fr | speedup={:.2}x",
            t.rust_ns_per_frame, t.blood_ns_per_frame, t.speedup
        );
    }

    let mut manifest = PromotionManifest::new();
    manifest.push(PromotionEntry::from_report(
        DeploymentTarget::LinuxX86_64,
        &speed_report,
    ));
    manifest.push(PromotionEntry::from_report(
        DeploymentTarget::WindowsX86_64,
        &parity_report,
    ));

    // Demonstrate hybrid NodeRegistry routing under speed-gated host policy
    let host_target = DeploymentTarget::current_host();
    let host_decision = decide_promotion(host_target, &speed_report);
    let mut registry = NodeRegistry::new();
    let selected = register_promoted_factory(
        &mut registry,
        RustTapeFactory::new(),
        BloodNodeFactory::from_static(entry.spec.clone(), entry.capabilities, pack.vtable()),
        &host_decision,
    )
    .expect("register promoted factory");
    println!(
        "\nHost ({}) speed-gated routing selected: `{selected}` ({})",
        host_target.as_str(),
        host_decision.reason()
    );

    let parity_decision = decide_promotion(host_target, &parity_report);
    println!(
        "Host ({}) parity/RT-proof policy selected: `{}` ({})",
        host_target.as_str(),
        parity_decision.backend_name(),
        parity_decision.reason()
    );

    println!("\n=== Promotion Manifest JSON ===");
    println!(
        "{}",
        serde_json::to_string_pretty(&manifest.to_json()).unwrap()
    );
}
