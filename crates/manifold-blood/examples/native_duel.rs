//! Native x86-64 Rust vs Blood parity + ABBA throughput duel through `manifold-core`.
//!
//! Run with:
//! ```sh
//! cargo run --release -p manifold-blood --example native_duel
//! ```

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use manifold_blood::{BloodDynamicPack, register_dynamic_blood_pack};
use manifold_core::graph::{Connection, GraphDescription, NodeKind, NodeSpec};
use manifold_node::GraphError;
use manifold_node::custom_node::{
    CustomNode, CustomNodeConfig, CustomNodeFactory, CustomNodeSpec, CustomParamSpec,
    CustomPortSpec, CustomProcessCtx, NodeRegistry,
};

// Exact Rust twin from `examples/custom-tape-saturator/src/lib.rs` for an apples-to-apples native duel.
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

    fn meter(&self, band: usize) -> Option<f32> {
        match band {
            0 => Some(self.peak),
            1 => Some(self.saturation),
            _ => None,
        }
    }
}

struct RustTapeFactory(CustomNodeSpec);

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

fn build_plan(
    spec: Arc<CustomNodeSpec>,
    registry: &NodeRegistry,
) -> manifold_core::graph::ExecutionPlan {
    let desc = GraphDescription {
        nodes: vec![
            NodeSpec {
                id: 1,
                kind: NodeKind::InputRaw,
            },
            NodeSpec {
                id: 2,
                kind: NodeKind::Custom {
                    spec,
                    config: CustomNodeConfig::new()
                        .with("drive", 4.5)
                        .with("bias", 0.12)
                        .with("warmth", 0.55)
                        .with("mix", 0.85),
                },
            },
            NodeSpec {
                id: 3,
                kind: NodeKind::Output,
            },
        ],
        connections: vec![
            Connection {
                from: 1,
                output_port: 0,
                to: 2,
                input_port: 0,
            },
            Connection {
                from: 2,
                output_port: 0,
                to: 3,
                input_port: 0,
            },
        ],
    };
    desc.compile_with_registry(48_000.0, 128, false, None, registry)
        .expect("compile plan")
}

fn main() {
    let so_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("examples/blood-tape-saturator/dist/libblood_tape_saturator.so");

    let pack = unsafe { BloodDynamicPack::open(&so_path) }.expect("open Blood cdylib");
    let spec = Arc::new(pack.entries()[0].spec.clone());

    let mut blood_reg = NodeRegistry::new();
    register_dynamic_blood_pack(&mut blood_reg, &pack).expect("register Blood");

    let mut rust_reg = NodeRegistry::new();
    rust_reg
        .register(RustTapeFactory(CustomNodeSpec {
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
        }))
        .expect("register Rust");

    let mut rust_plan = build_plan(Arc::clone(&spec), &rust_reg);
    let mut blood_plan = build_plan(Arc::clone(&spec), &blood_reg);

    // 1. Parity across 48,000 stereo frames (375 blocks x 128)
    let mut max_diff = 0.0_f32;
    let mut sum_sq = 0.0_f64;
    let mut n = 0usize;
    let mut in_l = [0.0_f32; 128];
    let mut in_r = [0.0_f32; 128];
    let mut r_l = [0.0_f32; 128];
    let mut r_r = [0.0_f32; 128];
    let mut b_l = [0.0_f32; 128];
    let mut b_r = [0.0_f32; 128];
    for blk in 0..375usize {
        for i in 0..128 {
            let t = (blk * 128 + i) as f32 / 48_000.0;
            in_l[i] = 0.65 * (std::f32::consts::TAU * 220.0 * t).sin()
                + 0.35 * (std::f32::consts::TAU * 554.37 * t).sin();
            in_r[i] = 0.55 * (std::f32::consts::TAU * 330.0 * t).sin()
                + 0.40 * (std::f32::consts::TAU * 440.0 * t).cos();
        }
        rust_plan.process([&in_l, &in_r], [&mut r_l, &mut r_r]);
        blood_plan.process([&in_l, &in_r], [&mut b_l, &mut b_r]);
        for i in 0..128 {
            let dl = (r_l[i] - b_l[i]).abs();
            let dr = (r_r[i] - b_r[i]).abs();
            max_diff = max_diff.max(dl).max(dr);
            sum_sq += f64::from(dl) * f64::from(dl) + f64::from(dr) * f64::from(dr);
            n += 2;
        }
    }
    let rms_diff = (sum_sq / n as f64).sqrt();
    println!(
        "Native parity (96k stereo samples): maxDiff={max_diff:.3e} ({:.1} dBFS), rmsDiff={rms_diff:.3e} ({:.1} dBFS)",
        20.0 * (max_diff.max(1e-12)).log10(),
        20.0 * (rms_diff.max(1e-12)).log10(),
    );

    // 2. Native ABBA throughput inside full manifold-core ExecutionPlan (2.56M stereo frames = 53.33s audio)
    const BLOCKS: usize = 20_000;
    let run = |plan: &mut manifold_core::graph::ExecutionPlan| -> f64 {
        let mut ol = [0.0_f32; 128];
        let mut or = [0.0_f32; 128];
        let mut sink = 0.0_f32;
        let t0 = Instant::now();
        for _ in 0..BLOCKS {
            plan.process([&in_l, &in_r], [&mut ol, &mut or]);
            sink += ol[0];
        }
        std::hint::black_box(sink);
        t0.elapsed().as_secs_f64() * 1000.0
    };
    for _ in 0..3 {
        let _ = run(&mut rust_plan);
        let _ = run(&mut blood_plan);
    }
    let mut rust_ms = Vec::new();
    let mut blood_ms = Vec::new();
    for _ in 0..5 {
        rust_ms.push(run(&mut rust_plan));
        blood_ms.push(run(&mut blood_plan));
        blood_ms.push(run(&mut blood_plan));
        rust_ms.push(run(&mut rust_plan));
    }
    rust_ms.sort_by(|a, b| a.total_cmp(b));
    blood_ms.sort_by(|a, b| a.total_cmp(b));
    let r_med = rust_ms[rust_ms.len() / 2];
    let b_med = blood_ms[blood_ms.len() / 2];
    let audio_ms = (BLOCKS * 128) as f64 / 48.0;
    println!(
        "Native ABBA (53.33s audio inside ExecutionPlan):\n  Rust:  {r_med:.2} ms ({:.0}x realtime, {:.2} ns/frame)\n  Blood: {b_med:.2} ms ({:.0}x realtime, {:.2} ns/frame)  [{:.2}x]",
        audio_ms / r_med,
        (r_med * 1e6) / (BLOCKS * 128) as f64,
        audio_ms / b_med,
        (b_med * 1e6) / (BLOCKS * 128) as f64,
        r_med / b_med,
    );
}
