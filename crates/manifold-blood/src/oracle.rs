//! Deterministic Rust-vs-Blood equivalence oracle.
//!
//! Runs a candidate Blood DSP node side by side against a reference Rust
//! [`CustomNodeFactory`] across six deterministic audio, parameter, edge-case,
//! reset, and ABBA performance checks, producing a structured [`OracleReport`]
//! that decides whether promoting the Blood backend is provably safe.

use std::any::Any;
use std::time::Instant;

use manifold_node::custom_node::{
    CustomNode, CustomNodeConfig, CustomNodeFactory, CustomNodeSpec, CustomProcessCtx,
    MAX_CUSTOM_PORTS,
};
use manifold_node::events::{EventKind, note_expression};
use manifold_node::{FOA_CHANNELS, PARTIALS_BLOCK_FLOATS, SignalKind};
use serde_json::{Value, json};

use crate::adapter::{BloodArtifactIdentity, BloodNodeFactory};
use crate::promotion::DeploymentTarget;

/// Pass/fail thresholds used by [`evaluate_equivalence`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OracleThresholds {
    /// Maximum tolerated sample-by-sample absolute difference (`1e-4` = `-80 dBFS`).
    pub max_abs_diff: f32,
    /// Maximum tolerated RMS difference (`1e-5` = `-100 dBFS`).
    pub max_rms_diff: f64,
    /// Maximum tolerated meter reading difference when both nodes expose a meter band.
    pub max_meter_diff: f32,
    /// Minimum acceptable `rust_time / blood_time` ratio for speed-gated promotion.
    /// Set to `0.0` when promoting on audio parity + RT proof alone.
    pub min_speedup: f64,
    /// Number of 128-frame stereo blocks per ABBA benchmark trial (0 skips timing).
    pub abba_blocks: usize,
}

impl Default for OracleThresholds {
    fn default() -> Self {
        Self {
            max_abs_diff: 1e-4,
            max_rms_diff: 1e-5,
            max_meter_diff: 1e-4,
            min_speedup: 0.95,
            abba_blocks: 4_000,
        }
    }
}

impl OracleThresholds {
    /// Strict audio parity (`-100 dBFS` peak) without rejecting slower native codegen.
    pub fn parity_only() -> Self {
        Self {
            max_abs_diff: 1e-5,
            max_rms_diff: 1e-6,
            max_meter_diff: 1e-4,
            min_speedup: 0.0,
            abba_blocks: 4_000,
        }
    }
}

/// Result of one deterministic equivalence scenario.
#[derive(Clone, Debug, PartialEq)]
pub struct ScenarioResult {
    pub name: &'static str,
    pub passed: bool,
    pub samples_compared: usize,
    pub max_abs_diff: f32,
    pub max_rel_diff: f32,
    pub rms_diff: f64,
    pub failure_reason: Option<String>,
}

impl ScenarioResult {
    pub fn to_json(&self) -> Value {
        json!({
            "name": self.name,
            "passed": self.passed,
            "samplesCompared": self.samples_compared,
            "maxAbsDiff": self.max_abs_diff,
            "maxRelDiff": self.max_rel_diff,
            "rmsDiff": self.rms_diff,
            "failureReason": self.failure_reason,
        })
    }
}

/// Measured ABBA throughput comparison for one target.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AbbaTiming {
    pub blocks: usize,
    pub frames_per_block: usize,
    pub rust_median_ms: f64,
    pub blood_median_ms: f64,
    pub rust_ns_per_frame: f64,
    pub blood_ns_per_frame: f64,
    /// `rust_median_ms / blood_median_ms` (`> 1.0` means Blood is faster).
    pub speedup: f64,
}

impl AbbaTiming {
    pub fn to_json(&self) -> Value {
        json!({
            "blocks": self.blocks,
            "framesPerBlock": self.frames_per_block,
            "rustMedianMs": self.rust_median_ms,
            "bloodMedianMs": self.blood_median_ms,
            "rustNsPerFrame": self.rust_ns_per_frame,
            "bloodNsPerFrame": self.blood_ns_per_frame,
            "speedup": self.speedup,
        })
    }
}

/// Unforgeable, crate-private oracle evidence sealed inside [`OracleReport`].
/// Even if a caller mutates public diagnostic fields on [`OracleReport`],
/// [`crate::decide_promotion`] checks this sealed copy and fails closed on tampering.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SealedOracleEvidence {
    pub(crate) type_id: String,
    pub(crate) target: DeploymentTarget,
    pub(crate) passed: bool,
    pub(crate) candidate_artifact: Option<BloodArtifactIdentity>,
}

/// Complete deterministic equivalence scorecard for one `(reference, candidate)` node pair.
#[derive(Clone, Debug, PartialEq)]
pub struct OracleReport {
    pub type_id: String,
    pub target: DeploymentTarget,
    pub(crate) sealed: SealedOracleEvidence,
    pub sample_rate: f32,
    pub spec_matched: bool,
    pub spec_mismatch: Option<String>,
    pub scenarios: Vec<ScenarioResult>,
    pub worst_max_abs_diff: f32,
    pub worst_rms_diff: f64,
    pub timing: Option<AbbaTiming>,
    pub parity_passed: bool,
    pub speed_passed: bool,
    pub passed: bool,
    pub summary_reason: String,
}

impl OracleReport {
    pub fn to_json(&self) -> Value {
        json!({
            "typeId": self.type_id,
            "target": self.target.as_str(),
            "sampleRate": self.sample_rate,
            "specMatched": self.spec_matched,
            "specMismatch": self.spec_mismatch,
            "parityPassed": self.parity_passed,
            "speedPassed": self.speed_passed,
            "passed": self.passed,
            "worstMaxAbsDiff": self.worst_max_abs_diff,
            "worstRmsDiff": self.worst_rms_diff,
            "timing": self.timing.as_ref().map(AbbaTiming::to_json),
            "summaryReason": self.summary_reason,
            "scenarios": self.scenarios.iter().map(ScenarioResult::to_json).collect::<Vec<_>>(),
        })
    }
}

/// Run the full deterministic equivalence oracle comparing `reference` (Rust)
/// against `candidate` (Blood) at `sample_rate` on the current host target.
///
/// The returned [`OracleReport`] is strictly bound to [`DeploymentTarget::current_host()`],
/// and — when `candidate` is a [`BloodNodeFactory`] — pins its non-reusable
/// `Arc<BloodLibraryHandle>` monotonic library/instance identity through registration.
pub fn evaluate_equivalence<C>(
    reference: &dyn CustomNodeFactory,
    candidate: &C,
    sample_rate: f32,
    thresholds: OracleThresholds,
) -> OracleReport
where
    C: CustomNodeFactory + 'static,
{
    let target = DeploymentTarget::current_host();
    let ref_spec = reference.spec();
    let type_id = ref_spec.type_id.clone();
    let candidate_artifact = (candidate as &dyn Any)
        .downcast_ref::<BloodNodeFactory>()
        .map(BloodNodeFactory::artifact_identity);

    if let Err(mismatch) = check_spec_compatibility(reference, candidate) {
        let sealed = SealedOracleEvidence {
            type_id: type_id.clone(),
            target,
            passed: false,
            candidate_artifact,
        };
        return OracleReport {
            type_id,
            target,
            sealed,
            sample_rate,
            spec_matched: false,
            spec_mismatch: Some(mismatch.clone()),
            scenarios: Vec::new(),
            worst_max_abs_diff: f32::INFINITY,
            worst_rms_diff: f64::INFINITY,
            timing: None,
            parity_passed: false,
            speed_passed: false,
            passed: false,
            summary_reason: format!("spec mismatch: {mismatch}"),
        };
    }

    if let Err(unsupported) = check_oracle_port_coverage(ref_spec) {
        let sc = failed("port_signal_coverage", unsupported.clone());
        let sealed = SealedOracleEvidence {
            type_id: type_id.clone(),
            target,
            passed: false,
            candidate_artifact,
        };
        return OracleReport {
            type_id,
            target,
            sealed,
            sample_rate,
            spec_matched: true,
            spec_mismatch: None,
            scenarios: vec![sc],
            worst_max_abs_diff: f32::INFINITY,
            worst_rms_diff: f64::INFINITY,
            timing: None,
            parity_passed: false,
            speed_passed: false,
            passed: false,
            summary_reason: unsupported,
        };
    }

    let mut scenarios = vec![
        run_config_init_scenario(reference, candidate, sample_rate),
        run_impulse_scenario(reference, candidate, sample_rate, thresholds),
        run_multitone_scenario(reference, candidate, sample_rate, thresholds),
        run_parameter_ramp_scenario(reference, candidate, sample_rate, thresholds),
        run_odd_block_sizes_scenario(reference, candidate, sample_rate, thresholds),
        run_invalid_param_and_fuzz_scenario(reference, candidate, sample_rate, thresholds),
        run_reset_determinism_scenario(reference, candidate, sample_rate, thresholds),
        run_disconnected_optional_ports_scenario(reference, candidate, sample_rate, thresholds),
    ];
    if spec_uses_midi(ref_spec) {
        scenarios.push(run_midi_events_scenario(
            reference,
            candidate,
            sample_rate,
            thresholds,
        ));
    }
    if reference.capabilities().transfers_live_state {
        scenarios.push(run_live_state_handoff_scenario(
            reference,
            candidate,
            sample_rate,
            thresholds,
        ));
    }
    if let Some(res_sc) =
        run_resource_receiver_scenario(reference, candidate, sample_rate, thresholds)
    {
        scenarios.push(res_sc);
    }
    if let Some(tc_sc) =
        run_transport_and_commands_scenario(reference, candidate, sample_rate, thresholds)
    {
        scenarios.push(tc_sc);
    }

    let mut worst_max = 0.0_f32;
    let mut worst_rms = 0.0_f64;
    let mut first_failure = None;
    for sc in &scenarios {
        worst_max = worst_max.max(sc.max_abs_diff);
        worst_rms = worst_rms.max(sc.rms_diff);
        if !sc.passed && first_failure.is_none() {
            first_failure = Some(format!(
                "scenario `{}` failed: {}",
                sc.name,
                sc.failure_reason.as_deref().unwrap_or("mismatch")
            ));
        }
    }

    let parity_passed = first_failure.is_none();
    let timing = if parity_passed && thresholds.abba_blocks > 0 {
        measure_abba(reference, candidate, sample_rate, thresholds.abba_blocks)
    } else {
        None
    };

    // Fail closed: positive `min_speedup` REQUIRES measured ABBA timing evidence.
    let speed_passed = if thresholds.min_speedup > 0.0 {
        timing.is_some_and(|t| t.speedup >= thresholds.min_speedup)
    } else {
        true
    };

    let passed = parity_passed && speed_passed;
    let summary_reason = if let Some(fail) = first_failure {
        fail
    } else if !speed_passed {
        if let Some(t) = timing {
            format!(
                "audio parity passed (max_diff={worst_max:.2e}), but native speedup {:.2}x < {:.2}x threshold ({:.1} ns/fr vs Rust {:.1} ns/fr)",
                t.speedup, thresholds.min_speedup, t.blood_ns_per_frame, t.rust_ns_per_frame
            )
        } else {
            format!(
                "audio parity passed (max_diff={worst_max:.2e}), but ABBA timing evidence is missing for min_speedup={:.2}x",
                thresholds.min_speedup
            )
        }
    } else if let Some(t) = timing {
        format!(
            "all {} deterministic scenarios passed (max_diff={worst_max:.2e}, speedup={:.2}x)",
            scenarios.len(),
            t.speedup
        )
    } else {
        format!(
            "all {} deterministic scenarios passed (max_diff={worst_max:.2e})",
            scenarios.len()
        )
    };

    let sealed = SealedOracleEvidence {
        type_id: type_id.clone(),
        target,
        passed,
        candidate_artifact,
    };
    OracleReport {
        type_id,
        target,
        sealed,
        sample_rate,
        spec_matched: true,
        spec_mismatch: None,
        scenarios,
        worst_max_abs_diff: worst_max,
        worst_rms_diff: worst_rms,
        timing,
        parity_passed,
        speed_passed,
        passed,
        summary_reason,
    }
}

fn spec_uses_midi(spec: &CustomNodeSpec) -> bool {
    spec.inputs
        .iter()
        .chain(spec.outputs.iter())
        .any(|p| p.signal == SignalKind::Midi)
}

/// Fail closed when a node exceeds `MAX_CUSTOM_PORTS` or declares an unknown future signal kind.
/// All five canonical Manifold signals (`Audio`, `Control`, `Midi`, `Partials`, `Ambisonics`)
/// are independently stimulated and verified by this oracle.
fn check_oracle_port_coverage(spec: &CustomNodeSpec) -> Result<(), String> {
    if spec.inputs.len() > MAX_CUSTOM_PORTS || spec.outputs.len() > MAX_CUSTOM_PORTS {
        return Err(format!(
            "node `{}` exceeds MAX_CUSTOM_PORTS ({MAX_CUSTOM_PORTS})",
            spec.type_id
        ));
    }
    for port in spec.inputs.iter().chain(spec.outputs.iter()) {
        match port.signal {
            SignalKind::Audio
            | SignalKind::Control
            | SignalKind::Midi
            | SignalKind::Partials
            | SignalKind::Ambisonics => {}
        }
    }
    Ok(())
}

fn check_spec_compatibility(
    reference: &dyn CustomNodeFactory,
    candidate: &dyn CustomNodeFactory,
) -> Result<(), String> {
    let a = reference.spec();
    let b = candidate.spec();
    if a.type_id != b.type_id {
        return Err(format!("type_id `{}` != `{}`", a.type_id, b.type_id));
    }
    if reference.always_active() != candidate.always_active() {
        return Err(format!(
            "always_active differs: rust={} != candidate={}",
            reference.always_active(),
            candidate.always_active()
        ));
    }
    if reference.capabilities() != candidate.capabilities() {
        return Err(format!(
            "capabilities differ: rust={:?} != candidate={:?}",
            reference.capabilities(),
            candidate.capabilities()
        ));
    }
    if a.inputs != b.inputs {
        return Err(format!("inputs differ: {:?} != {:?}", a.inputs, b.inputs));
    }
    if a.outputs != b.outputs {
        return Err(format!(
            "outputs differ: {:?} != {:?}",
            a.outputs, b.outputs
        ));
    }
    if a.parameters.len() != b.parameters.len() {
        return Err(format!(
            "parameter count {} != {}",
            a.parameters.len(),
            b.parameters.len()
        ));
    }
    for (pa, pb) in a.parameters.iter().zip(b.parameters.iter()) {
        if pa.id != pb.id
            || pa.name != pb.name
            || pa.discrete != pb.discrete
            || (pa.min - pb.min).abs() > 1e-6
            || (pa.max - pb.max).abs() > 1e-6
            || (pa.default - pb.default).abs() > 1e-6
        {
            return Err(format!(
                "parameter `{}` (id {}) differs: {:?} vs {:?}",
                pa.name, pa.id, pa, pb
            ));
        }
    }
    Ok(())
}

fn non_default_config(spec: &CustomNodeSpec) -> CustomNodeConfig {
    let mut cfg = CustomNodeConfig::new();
    for (idx, p) in spec.parameters.iter().enumerate() {
        let frac = 0.25 + 0.5 * ((idx % 3) as f32 / 2.0);
        let mut v = p.min + (p.max - p.min) * frac;
        if p.discrete {
            v = v.round().clamp(p.min, p.max);
        }
        cfg = cfg.with(p.name.clone(), f64::from(v));
    }
    cfg
}

fn run_config_init_scenario(
    reference: &dyn CustomNodeFactory,
    candidate: &dyn CustomNodeFactory,
    sample_rate: f32,
) -> ScenarioResult {
    let spec = reference.spec();
    let cfg = non_default_config(spec);
    let (Ok(ref_node), Ok(cand_node)) = (
        reference.prepare(&cfg, sample_rate, 256),
        candidate.prepare(&cfg, sample_rate, 256),
    ) else {
        return failed(
            "config_init",
            "prepare() failed with valid non-default config",
        );
    };

    for p in &spec.parameters {
        let ra = ref_node.parameter_target(p.id);
        let rb = cand_node.parameter_target(p.id);
        match (ra, rb) {
            (Some(va), Some(vb)) if (va - vb).abs() <= 1e-4 => {}
            _ => {
                return failed(
                    "config_init",
                    format!(
                        "parameter `{}` (id {}) target mismatch after config init: rust={ra:?}, blood={rb:?}",
                        p.name, p.id
                    ),
                );
            }
        }
    }

    if ref_node.latency_samples() != cand_node.latency_samples() {
        return failed(
            "config_init",
            format!(
                "latency mismatch: rust={}, blood={}",
                ref_node.latency_samples(),
                cand_node.latency_samples()
            ),
        );
    }

    if ref_node.tail_samples() != cand_node.tail_samples() {
        return failed(
            "config_init",
            format!(
                "tail_samples mismatch: rust={:?}, blood={:?}",
                ref_node.tail_samples(),
                cand_node.tail_samples()
            ),
        );
    }

    ScenarioResult {
        name: "config_init",
        passed: true,
        samples_compared: 0,
        max_abs_diff: 0.0,
        max_rel_diff: 0.0,
        rms_diff: 0.0,
        failure_reason: None,
    }
}

fn run_impulse_scenario(
    reference: &dyn CustomNodeFactory,
    candidate: &dyn CustomNodeFactory,
    sample_rate: f32,
    thresholds: OracleThresholds,
) -> ScenarioResult {
    let cfg = non_default_config(reference.spec());
    let (Ok(mut rn), Ok(mut cn)) = (
        reference.prepare(&cfg, sample_rate, 256),
        candidate.prepare(&cfg, sample_rate, 256),
    ) else {
        return failed("impulse_response", "prepare() failed");
    };

    let mut acc = DiffAccum::default();
    for blk in 0..16 {
        let mut in_l = [0.0_f32; 128];
        let mut in_r = [0.0_f32; 128];
        if blk == 0 {
            in_l[0] = 1.0;
            in_r[0] = -0.75;
        }
        if let Err(msg) = step_and_compare(
            reference.spec(),
            &mut *rn,
            &mut *cn,
            sample_rate,
            &in_l,
            &in_r,
            &mut acc,
            thresholds,
        ) {
            return failed("impulse_response", msg);
        }
    }
    acc.finish("impulse_response", thresholds)
}

fn run_multitone_scenario(
    reference: &dyn CustomNodeFactory,
    candidate: &dyn CustomNodeFactory,
    sample_rate: f32,
    thresholds: OracleThresholds,
) -> ScenarioResult {
    let cfg = non_default_config(reference.spec());
    let (Ok(mut rn), Ok(mut cn)) = (
        reference.prepare(&cfg, sample_rate, 256),
        candidate.prepare(&cfg, sample_rate, 256),
    ) else {
        return failed("multitone_steady", "prepare() failed");
    };

    let mut acc = DiffAccum::default();
    let mut in_l = [0.0_f32; 128];
    let mut in_r = [0.0_f32; 128];
    for blk in 0..128 {
        for i in 0..128 {
            let t = (blk * 128 + i) as f32 / sample_rate;
            in_l[i] = 0.65 * (std::f32::consts::TAU * 220.0 * t).sin()
                + 0.35 * (std::f32::consts::TAU * 554.37 * t).sin();
            in_r[i] = 0.55 * (std::f32::consts::TAU * 330.0 * t).sin()
                + 0.40 * (std::f32::consts::TAU * 440.0 * t).cos();
        }
        if let Err(msg) = step_and_compare(
            reference.spec(),
            &mut *rn,
            &mut *cn,
            sample_rate,
            &in_l,
            &in_r,
            &mut acc,
            thresholds,
        ) {
            return failed("multitone_steady", msg);
        }
    }

    // Dynamically probe all exposed meter bands (up to 256) plus out-of-bounds sentinel.
    if let Err(msg) = check_all_meter_bands(&*rn, &*cn, thresholds.max_meter_diff) {
        return failed("multitone_steady", msg);
    }
    acc.finish("multitone_steady", thresholds)
}

fn run_parameter_ramp_scenario(
    reference: &dyn CustomNodeFactory,
    candidate: &dyn CustomNodeFactory,
    sample_rate: f32,
    thresholds: OracleThresholds,
) -> ScenarioResult {
    let spec = reference.spec();
    let cfg = CustomNodeConfig::new();
    let (Ok(mut rn), Ok(mut cn)) = (
        reference.prepare(&cfg, sample_rate, 256),
        candidate.prepare(&cfg, sample_rate, 256),
    ) else {
        return failed("parameter_ramp_and_step", "prepare() failed");
    };

    let mut acc = DiffAccum::default();
    let mut rng = XorShift32(0x1357_9BDF);
    let mut in_l = [0.0_f32; 128];
    let mut in_r = [0.0_f32; 128];

    let steps = [0.0_f32, 0.33, 0.67, 1.0, 0.5];
    for (step_idx, &frac) in steps.iter().enumerate() {
        for p in &spec.parameters {
            let mut v = p.min + (p.max - p.min) * frac;
            if p.discrete {
                v = v.round().clamp(p.min, p.max);
            }
            let r_ok = rn.set_parameter(p.id, v);
            let c_ok = cn.set_parameter(p.id, v);
            if r_ok != c_ok {
                return failed(
                    "parameter_ramp_and_step",
                    format!(
                        "set_parameter({}, {v}) agreement failed at step {step_idx}: rust={r_ok}, blood={c_ok}",
                        p.id
                    ),
                );
            }
        }
        for _ in 0..4 {
            for i in 0..128 {
                in_l[i] = rng.next_bipolar() * 0.7;
                in_r[i] = rng.next_bipolar() * 0.7;
            }
            if let Err(msg) = step_and_compare(
                spec,
                &mut *rn,
                &mut *cn,
                sample_rate,
                &in_l,
                &in_r,
                &mut acc,
                thresholds,
            ) {
                return failed("parameter_ramp_and_step", msg);
            }
        }
        if let Err(msg) = check_all_meter_bands(&*rn, &*cn, thresholds.max_meter_diff) {
            return failed("parameter_ramp_and_step", format!("step {step_idx} {msg}"));
        }
    }
    acc.finish("parameter_ramp_and_step", thresholds)
}

fn run_odd_block_sizes_scenario(
    reference: &dyn CustomNodeFactory,
    candidate: &dyn CustomNodeFactory,
    sample_rate: f32,
    thresholds: OracleThresholds,
) -> ScenarioResult {
    let cfg = non_default_config(reference.spec());
    let (Ok(mut rn), Ok(mut cn)) = (
        reference.prepare(&cfg, sample_rate, 256),
        candidate.prepare(&cfg, sample_rate, 256),
    ) else {
        return failed("odd_block_sizes", "prepare() failed");
    };

    let mut acc = DiffAccum::default();
    let mut rng = XorShift32(0xDEAD_BEEF);
    for &frames in &[1usize, 7, 13, 31, 64, 127, 128, 255] {
        let mut in_l = vec![0.0_f32; frames];
        let mut in_r = vec![0.0_f32; frames];
        for i in 0..frames {
            in_l[i] = rng.next_bipolar() * 0.8;
            in_r[i] = rng.next_bipolar() * 0.8;
        }
        if let Err(msg) = step_and_compare(
            reference.spec(),
            &mut *rn,
            &mut *cn,
            sample_rate,
            &in_l,
            &in_r,
            &mut acc,
            thresholds,
        ) {
            return failed("odd_block_sizes", msg);
        }
    }
    acc.finish("odd_block_sizes", thresholds)
}

fn run_invalid_param_and_fuzz_scenario(
    reference: &dyn CustomNodeFactory,
    candidate: &dyn CustomNodeFactory,
    sample_rate: f32,
    thresholds: OracleThresholds,
) -> ScenarioResult {
    let spec = reference.spec();
    let cfg = non_default_config(spec);
    let (Ok(mut rn), Ok(mut cn)) = (
        reference.prepare(&cfg, sample_rate, 256),
        candidate.prepare(&cfg, sample_rate, 256),
    ) else {
        return failed("invalid_param_rejection", "prepare() failed");
    };

    for p in &spec.parameters {
        let before = rn.parameter_target(p.id);
        // Valid finite parameter values must pass `validate_parameter` on both reference and candidate.
        for valid_v in [p.min, p.default, p.max] {
            let rv = rn.validate_parameter(p.id, valid_v);
            let cv = cn.validate_parameter(p.id, valid_v);
            if rv != cv {
                return failed(
                    "invalid_param_rejection",
                    format!(
                        "validate_parameter({}, {valid_v}) mismatch: rust={rv}, blood={cv}",
                        p.id
                    ),
                );
            }
        }
        for non_finite in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let r_ok = rn.set_parameter(p.id, non_finite);
            let c_ok = cn.set_parameter(p.id, non_finite);
            if r_ok || c_ok {
                return failed(
                    "invalid_param_rejection",
                    format!(
                        "non-finite parameter `{}` (id {}) value {non_finite:?} accepted: rust={r_ok}, blood={c_ok}",
                        p.name, p.id
                    ),
                );
            }
            if cn.parameter_target(p.id) != before {
                return failed(
                    "invalid_param_rejection",
                    format!(
                        "rejected write mutated parameter_target for `{}`: expected {before:?}, got {:?}",
                        p.name,
                        cn.parameter_target(p.id)
                    ),
                );
            }
        }
        for oob in [p.min - 1.0, p.max + 1.0] {
            let r_ok = rn.set_parameter(p.id, oob);
            let c_ok = cn.set_parameter(p.id, oob);
            if r_ok != c_ok {
                return failed(
                    "invalid_param_rejection",
                    format!(
                        "out-of-range `{}` (id {}) value {oob} agreement failed: rust={r_ok}, blood={c_ok}",
                        p.name, p.id
                    ),
                );
            }
            let rt = rn.parameter_target(p.id);
            let ct = cn.parameter_target(p.id);
            match (rt, ct) {
                (Some(a), Some(b)) if (a - b).abs() <= 1e-4 => {}
                (None, None) => {}
                _ => {
                    return failed(
                        "invalid_param_rejection",
                        format!(
                            "out-of-range `{}` target mismatch: rust={rt:?}, blood={ct:?}",
                            p.name
                        ),
                    );
                }
            }
        }
        if let Some(prev) = before {
            let _ = rn.set_parameter(p.id, prev);
            let _ = cn.set_parameter(p.id, prev);
        }
    }
    if cn.set_parameter(999, 0.5) {
        return failed(
            "invalid_param_rejection",
            "unknown parameter id 999 accepted",
        );
    }

    // Denormal / tiny / hot input block must remain finite and match.
    let mut in_l = [0.0_f32; 64];
    let mut in_r = [0.0_f32; 64];
    for i in 0..64 {
        in_l[i] = match i % 4 {
            0 => 1e-30,
            1 => -1e-30,
            2 => 1.5,
            _ => -1.5,
        };
        in_r[i] = -in_l[i];
    }
    let mut acc = DiffAccum::default();
    if let Err(msg) = step_and_compare(
        spec,
        &mut *rn,
        &mut *cn,
        sample_rate,
        &in_l,
        &in_r,
        &mut acc,
        thresholds,
    ) {
        return failed("invalid_param_rejection", msg);
    }
    acc.finish("invalid_param_rejection", thresholds)
}

fn run_reset_determinism_scenario(
    reference: &dyn CustomNodeFactory,
    candidate: &dyn CustomNodeFactory,
    sample_rate: f32,
    thresholds: OracleThresholds,
) -> ScenarioResult {
    let spec = reference.spec();
    let cfg = non_default_config(spec);
    let (Ok(mut rn), Ok(mut cn)) = (
        reference.prepare(&cfg, sample_rate, 256),
        candidate.prepare(&cfg, sample_rate, 256),
    ) else {
        return failed("reset_determinism", "prepare() failed");
    };

    // Prime internal filter/delay state with deterministic noise.
    let mut rng = XorShift32(0x5EED_CAFE);
    let mut prime_l = [0.0_f32; 128];
    let mut prime_r = [0.0_f32; 128];
    let mut dummy = DiffAccum::default();
    for _ in 0..8 {
        for i in 0..128 {
            prime_l[i] = rng.next_bipolar() * 0.9;
            prime_r[i] = rng.next_bipolar() * 0.9;
        }
        if let Err(msg) = step_and_compare(
            spec,
            &mut *rn,
            &mut *cn,
            sample_rate,
            &prime_l,
            &prime_r,
            &mut dummy,
            thresholds,
        ) {
            return failed("reset_determinism", msg);
        }
    }

    rn.reset();
    cn.reset();

    // Verify all meter bands match immediately after reset.
    if let Err(msg) = check_all_meter_bands(&*rn, &*cn, thresholds.max_meter_diff) {
        return failed("reset_determinism", format!("post-reset {msg}"));
    }

    // Re-drive with fresh deterministic signal and verify post-reset parity.
    let mut acc = DiffAccum::default();
    let mut probe_l = [0.0_f32; 128];
    let mut probe_r = [0.0_f32; 128];
    for blk in 0..8 {
        for i in 0..128 {
            let t = (blk * 128 + i) as f32 / sample_rate;
            probe_l[i] = 0.5 * (std::f32::consts::TAU * 440.0 * t).sin();
            probe_r[i] = 0.5 * (std::f32::consts::TAU * 660.0 * t).cos();
        }
        if let Err(msg) = step_and_compare(
            spec,
            &mut *rn,
            &mut *cn,
            sample_rate,
            &probe_l,
            &probe_r,
            &mut acc,
            thresholds,
        ) {
            return failed("reset_determinism", msg);
        }
    }
    acc.finish("reset_determinism", thresholds)
}

/// Probe every exposed meter band dynamically (up to 256 bands) until both nodes return `None`,
/// then verify one out-of-range sentinel band also returns `None` on both.
fn check_all_meter_bands(
    rn: &dyn CustomNode,
    cn: &dyn CustomNode,
    max_meter_diff: f32,
) -> Result<(), String> {
    const MAX_METER_BANDS: usize = 256;
    let mut first_none = None;
    for band in 0..MAX_METER_BANDS {
        match (rn.meter(band), cn.meter(band)) {
            (Some(a), Some(b)) => {
                if !a.is_finite() || !b.is_finite() {
                    return Err(format!("meter band {band} non-finite: rust={a}, blood={b}"));
                }
                let tol = max_meter_diff.max(max_meter_diff * a.abs().max(b.abs()));
                if (a - b).abs() > tol {
                    return Err(format!(
                        "meter band {band} mismatch: rust={a}, blood={b} (diff={:.3e})",
                        (a - b).abs()
                    ));
                }
            }
            (Some(a), None) => {
                return Err(format!(
                    "meter band {band} presence mismatch: rust=Some({a}), blood=None"
                ));
            }
            (None, Some(b)) => {
                return Err(format!(
                    "meter band {band} presence mismatch: rust=None, blood=Some({b})"
                ));
            }
            (None, None) => {
                first_none = Some(band);
                break;
            }
        }
    }
    let sentinel = first_none.map_or(MAX_METER_BANDS, |b| b + 1);
    if rn.meter(sentinel).is_some() || cn.meter(sentinel).is_some() {
        return Err(format!(
            "out-of-range sentinel meter band {sentinel} mismatch: rust={:?}, blood={:?}",
            rn.meter(sentinel),
            cn.meter(sentinel)
        ));
    }
    Ok(())
}

/// Prime all ports with active audio/CV, then disconnect optional secondary inputs,
/// all inputs, and secondary outputs to catch stale FFI buffers or constant-`Some` lowering.
fn run_disconnected_optional_ports_scenario(
    reference: &dyn CustomNodeFactory,
    candidate: &dyn CustomNodeFactory,
    sample_rate: f32,
    thresholds: OracleThresholds,
) -> ScenarioResult {
    let spec = reference.spec();
    let cfg = CustomNodeConfig::new();
    let (Ok(mut rn), Ok(mut cn)) = (
        reference.prepare(&cfg, sample_rate, 256),
        candidate.prepare(&cfg, sample_rate, 256),
    ) else {
        return failed("disconnected_optional_ports", "prepare() failed");
    };

    let mut acc = DiffAccum::default();
    let mut in_l = [0.0_f32; 128];
    let mut in_r = [0.0_f32; 128];

    let all_in_count = spec.inputs.len().min(MAX_CUSTOM_PORTS);
    let all_out_count = spec.outputs.len().min(MAX_CUSTOM_PORTS);
    let all_in_mask = if all_in_count == 0 {
        0u32
    } else {
        (1u32 << all_in_count) - 1
    };
    let all_out_mask = if all_out_count == 0 {
        0u32
    } else {
        (1u32 << all_out_count) - 1
    };

    // Phase 1: Prime all connected ports with strong non-zero signals so any stale
    // buffer retention on disconnect is exposed immediately.
    for blk in 0..4 {
        for i in 0..128 {
            let t = (blk * 128 + i) as f32 / sample_rate;
            in_l[i] = 0.7 * (std::f32::consts::TAU * 261.63 * t).sin();
            in_r[i] = 0.6 * (std::f32::consts::TAU * 392.0 * t).cos();
        }
        if let Err(msg) = step_and_compare_port_masks(
            spec,
            &mut *rn,
            &mut *cn,
            sample_rate,
            &in_l,
            &in_r,
            all_in_mask,
            all_out_mask,
            &mut acc,
            thresholds,
        ) {
            return failed("disconnected_optional_ports", format!("prime: {msg}"));
        }
    }

    // Phase 2: Disconnect secondary inputs (`in_mask = 0b1`) when node has multiple inputs.
    if all_in_count > 1 {
        for blk in 0..4 {
            for i in 0..128 {
                let t = ((blk + 4) * 128 + i) as f32 / sample_rate;
                in_l[i] = 0.55 * (std::f32::consts::TAU * 311.13 * t).sin();
                in_r[i] = 0.45 * (std::f32::consts::TAU * 466.16 * t).cos();
            }
            if let Err(msg) = step_and_compare_port_masks(
                spec,
                &mut *rn,
                &mut *cn,
                sample_rate,
                &in_l,
                &in_r,
                1u32,
                all_out_mask,
                &mut acc,
                thresholds,
            ) {
                return failed(
                    "disconnected_optional_ports",
                    format!("secondary inputs disconnected: {msg}"),
                );
            }
        }
        // Phase 2b: Selective non-prefix input disconnects — drop each individual port `p`
        // while keeping later ports connected (e.g. `pm=None, sync=Some` or `cv0=None, cv1=Some`).
        for drop_p in 0..all_in_count.min(4) {
            let mask = all_in_mask & !(1u32 << drop_p);
            for i in 0..128 {
                let t = ((drop_p + 16) * 128 + i) as f32 / sample_rate;
                in_l[i] = 0.5 * (std::f32::consts::TAU * 293.66 * t).sin();
                in_r[i] = 0.45 * (std::f32::consts::TAU * 440.0 * t).cos();
            }
            if let Err(msg) = step_and_compare_port_masks(
                spec,
                &mut *rn,
                &mut *cn,
                sample_rate,
                &in_l,
                &in_r,
                mask,
                all_out_mask,
                &mut acc,
                thresholds,
            ) {
                return failed(
                    "disconnected_optional_ports",
                    format!("selective input port {drop_p} disconnected (mask=0x{mask:x}): {msg}"),
                );
            }
        }
    }

    // Phase 3: Disconnect all inputs (`in_mask = 0`) when node has inputs.
    if all_in_count > 0 {
        for blk in 0..4 {
            for i in 0..128 {
                let t = ((blk + 8) * 128 + i) as f32 / sample_rate;
                in_l[i] = 0.4 * (std::f32::consts::TAU * 220.0 * t).sin();
                in_r[i] = 0.4 * (std::f32::consts::TAU * 330.0 * t).cos();
            }
            if let Err(msg) = step_and_compare_port_masks(
                spec,
                &mut *rn,
                &mut *cn,
                sample_rate,
                &in_l,
                &in_r,
                0u32,
                all_out_mask,
                &mut acc,
                thresholds,
            ) {
                return failed(
                    "disconnected_optional_ports",
                    format!("all inputs disconnected: {msg}"),
                );
            }
        }
    }

    // Phase 4: Disconnect secondary outputs (`out_mask = 0b1`) and selective non-prefix
    // individual output ports (e.g. `low_out=None, mid_out=Some, high_out=Some`).
    if all_out_count > 1 {
        for blk in 0..4 {
            for i in 0..128 {
                let t = ((blk + 12) * 128 + i) as f32 / sample_rate;
                in_l[i] = 0.6 * (std::f32::consts::TAU * 185.0 * t).sin();
                in_r[i] = 0.5 * (std::f32::consts::TAU * 277.18 * t).cos();
            }
            if let Err(msg) = step_and_compare_port_masks(
                spec,
                &mut *rn,
                &mut *cn,
                sample_rate,
                &in_l,
                &in_r,
                all_in_mask,
                1u32,
                &mut acc,
                thresholds,
            ) {
                return failed(
                    "disconnected_optional_ports",
                    format!("secondary outputs disconnected: {msg}"),
                );
            }
        }
        for drop_p in 0..all_out_count.min(4) {
            let mask = all_out_mask & !(1u32 << drop_p);
            for i in 0..128 {
                let t = ((drop_p + 24) * 128 + i) as f32 / sample_rate;
                in_l[i] = 0.55 * (std::f32::consts::TAU * 246.94 * t).sin();
                in_r[i] = 0.5 * (std::f32::consts::TAU * 369.99 * t).cos();
            }
            if let Err(msg) = step_and_compare_port_masks(
                spec,
                &mut *rn,
                &mut *cn,
                sample_rate,
                &in_l,
                &in_r,
                all_in_mask,
                mask,
                &mut acc,
                thresholds,
            ) {
                return failed(
                    "disconnected_optional_ports",
                    format!("selective output port {drop_p} disconnected (mask=0x{mask:x}): {msg}"),
                );
            }
        }
    }

    acc.finish("disconnected_optional_ports", thresholds)
}

/// Verify `transfer_state_from` live-edit handoff for nodes declaring `transfers_live_state`:
/// 1. Prime instance A with audio + params A, prepare instance B with DIFFERENT params B.
/// 2. Transfer A -> B: assert return-value parity, params B preserved (NOT clobbered by A!),
///    and bit/tolerance parity on subsequent audio & meters.
/// 3. Verify sample-rate mismatch (`44_100` vs `48_000`) return-value & state preservation parity.
fn run_live_state_handoff_scenario(
    reference: &dyn CustomNodeFactory,
    candidate: &dyn CustomNodeFactory,
    sample_rate: f32,
    thresholds: OracleThresholds,
) -> ScenarioResult {
    let spec = reference.spec();
    let cfg = CustomNodeConfig::new();
    let (Ok(mut rn_a), Ok(mut cn_a)) = (
        reference.prepare(&cfg, sample_rate, 256),
        candidate.prepare(&cfg, sample_rate, 256),
    ) else {
        return failed("live_state_handoff", "prepare(A) failed");
    };

    // Set params A to 0.25 of range and prime with active audio so filter/phase/oversampler
    // state is non-zero and hot.
    for p in &spec.parameters {
        let mut v = p.min + (p.max - p.min) * 0.25;
        if p.discrete {
            v = v.round().clamp(p.min, p.max);
        }
        let _ = rn_a.set_parameter(p.id, v);
        let _ = cn_a.set_parameter(p.id, v);
    }

    let mut acc = DiffAccum::default();
    let mut in_l = [0.0_f32; 128];
    let mut in_r = [0.0_f32; 128];
    for blk in 0..4 {
        for i in 0..128 {
            let t = (blk * 128 + i) as f32 / sample_rate;
            in_l[i] = 0.65 * (std::f32::consts::TAU * 220.0 * t).sin();
            in_r[i] = 0.55 * (std::f32::consts::TAU * 330.0 * t).cos();
        }
        if let Err(msg) = step_and_compare(
            spec,
            &mut *rn_a,
            &mut *cn_a,
            sample_rate,
            &in_l,
            &in_r,
            &mut acc,
            thresholds,
        ) {
            return failed("live_state_handoff", format!("prime A: {msg}"));
        }
    }

    // Prepare instance B with DIFFERENT parameter targets (0.73 of range).
    let (Ok(mut rn_b), Ok(mut cn_b)) = (
        reference.prepare(&cfg, sample_rate, 256),
        candidate.prepare(&cfg, sample_rate, 256),
    ) else {
        return failed("live_state_handoff", "prepare(B) failed");
    };
    for p in &spec.parameters {
        let mut v = p.min + (p.max - p.min) * 0.73;
        if p.discrete {
            v = v.round().clamp(p.min, p.max);
        }
        let _ = rn_b.set_parameter(p.id, v);
        let _ = cn_b.set_parameter(p.id, v);
    }

    let r_ok = rn_b.transfer_state_from(&mut *rn_a, &[]);
    let c_ok = cn_b.transfer_state_from(&mut *cn_a, &[]);
    if r_ok != c_ok {
        return failed(
            "live_state_handoff",
            format!("transfer_state_from return mismatch: rust={r_ok}, blood={c_ok}"),
        );
    }
    if !r_ok {
        return failed(
            "live_state_handoff",
            "expected transfer_state_from to succeed on matching sample rate",
        );
    }
    // Verify B's newly prepared target parameters were PRESERVED (not overwritten by A!).
    for p in &spec.parameters {
        let rt = rn_b.parameter_target(p.id);
        let ct = cn_b.parameter_target(p.id);
        match (rt, ct) {
            (Some(a), Some(b)) if (a - b).abs() <= 1e-4 => {}
            (None, None) => {}
            _ => {
                return failed(
                    "live_state_handoff",
                    format!(
                        "parameter `{}` target after handoff mismatch (clobbered live edit?): rust={rt:?}, blood={ct:?}",
                        p.name
                    ),
                );
            }
        }
    }
    for blk in 0..4 {
        for i in 0..128 {
            let t = ((blk + 4) * 128 + i) as f32 / sample_rate;
            in_l[i] = 0.6 * (std::f32::consts::TAU * 293.66 * t).sin();
            in_r[i] = 0.5 * (std::f32::consts::TAU * 440.0 * t).cos();
        }
        if let Err(msg) = step_and_compare(
            spec,
            &mut *rn_b,
            &mut *cn_b,
            sample_rate,
            &in_l,
            &in_r,
            &mut acc,
            thresholds,
        ) {
            return failed("live_state_handoff", format!("post-handoff audio: {msg}"));
        }
    }
    if let Err(msg) = check_all_meter_bands(&*rn_b, &*cn_b, thresholds.max_meter_diff) {
        return failed("live_state_handoff", format!("post-handoff meter: {msg}"));
    }

    // Sample-rate mismatch check: prepare instance C at a different sample rate and verify
    // transfer_state_from agreement (must reject when Rust rejects!).
    let other_sr = if (sample_rate - 44_100.0).abs() > 100.0 {
        44_100.0
    } else {
        48_000.0
    };
    let (Ok(mut rn_sr), Ok(mut cn_sr)) = (
        reference.prepare(&cfg, other_sr, 256),
        candidate.prepare(&cfg, other_sr, 256),
    ) else {
        return failed("live_state_handoff", "prepare(other_sr) failed");
    };
    let r_sr_ok = rn_sr.transfer_state_from(&mut *rn_b, &[]);
    let c_sr_ok = cn_sr.transfer_state_from(&mut *cn_b, &[]);
    if r_sr_ok != c_sr_ok {
        return failed(
            "live_state_handoff",
            format!(
                "sample-rate mismatch ({sample_rate} -> {other_sr}) transfer_state_from disagreement: rust={r_sr_ok}, blood={c_sr_ok}"
            ),
        );
    }
    for i in 0..128 {
        let t = i as f32 / other_sr;
        in_l[i] = 0.5 * (std::f32::consts::TAU * 349.23 * t).sin();
        in_r[i] = 0.4 * (std::f32::consts::TAU * 523.25 * t).cos();
    }
    if let Err(msg) = step_and_compare(
        spec,
        &mut *rn_sr,
        &mut *cn_sr,
        other_sr,
        &in_l,
        &in_r,
        &mut acc,
        thresholds,
    ) {
        return failed(
            "live_state_handoff",
            format!("post-sr-mismatch audio: {msg}"),
        );
    }

    acc.finish("live_state_handoff", thresholds)
}

/// Probes `receive_resource` table kinds (`MODAL_TABLE`, `TAP_TABLE`) against the
/// reference factory. When the reference node accepts a custom table, verifies that
/// the candidate also accepts it, rejects malformed/non-finite/wrong-slot payloads
/// identically, and renders matching audio with the custom table active.
fn run_resource_receiver_scenario(
    reference: &dyn CustomNodeFactory,
    candidate: &dyn CustomNodeFactory,
    sample_rate: f32,
    thresholds: OracleThresholds,
) -> Option<ScenarioResult> {
    let spec = reference.spec();
    let cfg = non_default_config(spec);
    let Ok(mut rn) = reference.prepare(&cfg, sample_rate, 256) else {
        return None;
    };
    let mut stereo_pcm_probe = [0.0_f32; 512];
    for i in 0..256 {
        let ph = std::f32::consts::TAU * (i as f32) / 64.0;
        stereo_pcm_probe[i * 2] = 0.65 * ph.sin();
        stereo_pcm_probe[i * 2 + 1] = 0.55 * (ph * 1.5).cos();
    }
    let probes: &[(u32, &[f32], &[f32])] = &[
        (
            manifold_node::resource::MODAL_TABLE,
            &[],
            &[
                1.0, 0.85, 0.9, 2.37, 0.55, 0.65, 4.19, 0.35, 0.45, 7.11, 0.22, 0.25,
            ],
        ),
        (
            manifold_node::resource::TAP_TABLE,
            &[],
            &[
                4.5, 6.2, 0.85, 11.3, 13.7, -0.65, 22.1, 25.4, 0.50, 39.8, 43.2, -0.35,
            ],
        ),
        (
            manifold_node::resource::MSEG_POINTS,
            &[2.0, 1.0, 2.0],
            &[
                0.0, 0.0, -0.35, 0.25, 1.0, 0.4, 0.65, 0.45, 0.0, 1.0, 0.0, 0.3,
            ],
        ),
        (
            manifold_node::resource::PARTIAL_SET,
            &[220.0],
            &[
                220.0, 1.0, 0.1, 0.0, 440.0, 0.6, 0.3, 0.0, 660.0, 0.35, 0.5, 0.0,
            ],
        ),
        (
            manifold_node::resource::STEREO_PCM,
            &[sample_rate],
            &stereo_pcm_probe,
        ),
    ];
    let mut accepted: Option<(u32, &[f32], &[f32])> = None;
    for &(kind, meta, payload) in probes {
        if rn.receive_resource(0, kind, meta, payload) {
            accepted = Some((kind, meta, payload));
            break;
        }
    }
    let (kind, meta, payload) = accepted?;

    let Ok(mut cn) = candidate.prepare(&cfg, sample_rate, 256) else {
        return Some(failed(
            "receive_resource_tables",
            "candidate prepare() failed",
        ));
    };
    if !cn.receive_resource(0, kind, meta, payload) {
        return Some(failed(
            "receive_resource_tables",
            format!("candidate rejected valid resource kind={kind} that reference accepted"),
        ));
    }

    // Verify both reject malformed payloads identically.
    struct BadResource<'a> {
        label: &'static str,
        slot: u32,
        kind: u32,
        meta: &'a [f32],
        data: &'a [f32],
    }
    let bad_cases = [
        BadResource {
            label: "short_payload",
            slot: 0,
            kind,
            meta,
            data: &[1.0, 2.0],
        },
        BadResource {
            label: "nan_payload",
            slot: 0,
            kind,
            meta,
            data: &[1.0, f32::NAN, 0.5],
        },
        BadResource {
            label: "wrong_slot",
            slot: 7,
            kind,
            meta,
            data: payload,
        },
        BadResource {
            label: "out_of_range_slot",
            slot: 999,
            kind,
            meta,
            data: payload,
        },
        BadResource {
            label: "wrong_kind",
            slot: 0,
            kind: 0xdead_beef,
            meta,
            data: payload,
        },
    ];
    for bc in bad_cases {
        let r_bad = rn.receive_resource(bc.slot, bc.kind, bc.meta, bc.data);
        let c_bad = cn.receive_resource(bc.slot, bc.kind, bc.meta, bc.data);
        if r_bad != c_bad {
            return Some(failed(
                "receive_resource_tables",
                format!(
                    "malformed resource `{}` mismatch: rust={r_bad}, blood={c_bad}",
                    bc.label
                ),
            ));
        }
    }

    // Activate custom slot if parameter 0 is a discrete selector (e.g. room=6, geometry=6),
    // and ensure oscillator amplitude is audible (e.g. `sine-bank`).
    if let Some(p0) = spec.parameters.first().filter(|p| p.discrete) {
        let _ = rn.set_parameter(p0.id, p0.max);
        let _ = cn.set_parameter(p0.id, p0.max);
    }
    if let Some(pa) = spec.parameters.iter().find(|p| p.name == "amplitude") {
        let _ = rn.set_parameter(pa.id, 0.75_f32.clamp(pa.min, pa.max));
        let _ = cn.set_parameter(pa.id, 0.75_f32.clamp(pa.min, pa.max));
    }
    if let Some(pp) = spec.parameters.iter().find(|p| p.name == "play") {
        let _ = rn.set_parameter(pp.id, pp.max);
        let _ = cn.set_parameter(pp.id, pp.max);
    }

    let mut acc = DiffAccum::default();
    let mut in_l = [0.0_f32; 128];
    let mut in_r = [0.0_f32; 128];
    for blk in 0..8 {
        in_l.fill(0.0);
        in_r.fill(0.0);
        if blk == 0 {
            in_l[0] = 1.0;
            in_r[0] = -0.75;
        } else {
            for i in 0..128 {
                let t = (blk * 128 + i) as f32 / sample_rate;
                in_l[i] = 0.55 * (std::f32::consts::TAU * 220.0 * t).sin();
                in_r[i] = 0.45 * (std::f32::consts::TAU * 330.0 * t).cos();
            }
        }
        if let Err(msg) = step_and_compare(
            spec,
            &mut *rn,
            &mut *cn,
            sample_rate,
            &in_l,
            &in_r,
            &mut acc,
            thresholds,
        ) {
            return Some(failed("receive_resource_tables", msg));
        }
    }
    Some(acc.finish("receive_resource_tables", thresholds))
}

/// Probes host `TransportState` delivery (`valid`, `playing`, `tempo_bpm`, `ppq_position`)
/// and control `apply_command(opcode, args)` parity. Activates automatically whenever the
/// reference node either accepts a probed command or responds to host transport changes.
fn run_transport_and_commands_scenario(
    reference: &dyn CustomNodeFactory,
    candidate: &dyn CustomNodeFactory,
    sample_rate: f32,
    thresholds: OracleThresholds,
) -> Option<ScenarioResult> {
    let spec = reference.spec();
    let cfg = non_default_config(spec);
    let Ok(mut probe_a) = reference.prepare(&cfg, sample_rate, 256) else {
        return None;
    };
    let Ok(mut probe_b) = reference.prepare(&cfg, sample_rate, 256) else {
        return None;
    };

    // Enable host-sync / LFO-like parameters on probe nodes if present so transport-synced
    // modes are genuinely exercised.
    let configure_sync = |node: &mut dyn CustomNode| {
        for p in &spec.parameters {
            match p.name.as_str() {
                "sync" | "loop" => {
                    let _ = node.set_parameter(p.id, p.max);
                }
                "mode" => {
                    // MSEG mode 2 = Host-Synced LFO
                    let _ = node.set_parameter(p.id, 2.0_f32.clamp(p.min, p.max));
                }
                "smoothMs" => {
                    let _ = node.set_parameter(p.id, 0.0_f32.clamp(p.min, p.max));
                }
                _ => {}
            }
        }
    };
    configure_sync(&mut *probe_a);
    configure_sync(&mut *probe_b);

    let cmd_mseg: [f32; 12] = [0.0, 0.1, 2.0, 1.25, 0.9, 1.0, 2.5, 0.2, 3.0, 4.0, 0.75, 0.0];
    let cmd_steps: [f32; 10] = [60.0, 110.0, 0.6, 1.0, 1.0, 67.0, 95.0, 0.4, 1.0, 1.0];
    let mut cmd_markov = [0.25_f32; 64];
    for r in 0..8 {
        cmd_markov[r * 8 + ((r + 1) % 8)] = 2.0;
    }
    let cmd_cents: [f32; 6] = [0.0, 204.0, 386.0, 702.0, 996.0, 1200.0];
    let cmd_mod_target: [f32; 5] = [0.0, 0.25, 12.0, -12.0, 12.0];
    let candidate_cmds: &[&[f32]] = &[
        &cmd_mseg,
        &cmd_steps,
        &cmd_markov,
        &cmd_cents,
        &cmd_mod_target,
        &[],
    ];
    let accepted_cmd: Option<&[f32]> = candidate_cmds
        .iter()
        .copied()
        .find(|payload| probe_a.apply_command(1, payload));

    // Check whether host TransportState changes the reference output (driving non-zero
    // stereo excitation so tempo-synced audio effects are exercised alongside generators/sequencers).
    let frames = 128usize;
    let mut in_l = [0.0_f32; 128];
    let mut in_r = [0.0_f32; 128];
    for i in 0..frames {
        let t = i as f32 / sample_rate.max(1.0);
        in_l[i] = (std::f32::consts::TAU * 220.0 * t).sin() * 0.45;
        in_r[i] = (std::f32::consts::TAU * 330.0 * t).cos() * 0.45;
    }
    let prepared = prepare_inputs(spec, &in_l, &in_r);
    let (mut a_l, mut a_r) = alloc_out0(spec, frames);
    let mut a_ex = alloc_extra_outputs(spec, frames);
    let (mut b_l, mut b_r) = alloc_out0(spec, frames);
    let mut b_ex = alloc_extra_outputs(spec, frames);
    let tr_active = manifold_node::TransportState {
        playing: true,
        tempo_bpm: 132.0,
        ppq_position: 0.76,
        bar_start_ppq: 0.0,
        time_sig_num: 4,
        time_sig_den: 4,
        valid: true,
    };
    let tr_active_2 = manifold_node::TransportState {
        playing: true,
        tempo_bpm: 132.0,
        ppq_position: 1.55,
        bar_start_ppq: 0.0,
        time_sig_num: 4,
        time_sig_den: 4,
        valid: true,
    };
    let tr_alt = manifold_node::TransportState {
        playing: true,
        tempo_bpm: 96.0,
        ppq_position: 0.0,
        bar_start_ppq: 0.0,
        time_sig_num: 3,
        time_sig_den: 4,
        valid: true,
    };
    let in_count = spec.inputs.len().min(MAX_CUSTOM_PORTS);
    let out_count = spec.outputs.len().min(MAX_CUSTOM_PORTS);
    let in_mask = if in_count == 0 {
        0u32
    } else {
        (1u32 << in_count) - 1
    };
    let out_mask = if out_count == 0 {
        0u32
    } else {
        (1u32 << out_count) - 1
    };
    let mut a_midi = [(0usize, EventKind::AllNotesOff); 64];
    let mut b_midi = [(0usize, EventKind::AllNotesOff); 64];
    let mut transport_sensitive = false;
    for (tr_a, tr_b) in [(tr_active, tr_alt), (tr_active_2, tr_alt)] {
        process_one_precomputed_masks_with_transport(
            spec,
            &mut *probe_a,
            sample_rate,
            frames,
            &prepared,
            in_mask,
            out_mask,
            tr_a,
            &mut a_l,
            &mut a_r,
            &mut a_ex,
        );
        process_one_precomputed_masks_with_transport(
            spec,
            &mut *probe_b,
            sample_rate,
            frames,
            &prepared,
            in_mask,
            out_mask,
            tr_b,
            &mut b_l,
            &mut b_r,
            &mut b_ex,
        );
        let a_mlen = probe_a.drain_midi_output(&mut a_midi);
        let b_mlen = probe_b.drain_midi_output(&mut b_midi);
        let midi_diff = a_mlen != b_mlen || a_midi[..a_mlen] != b_midi[..b_mlen];
        let extra_diff = a_ex
            .iter()
            .zip(&b_ex)
            .flat_map(|(a, b)| a.iter().zip(b))
            .any(|(x, y)| (x - y).abs() > 1e-6);
        let main_diff = a_l
            .iter()
            .zip(&b_l)
            .chain(a_r.iter().zip(&b_r))
            .any(|(x, y)| (x - y).abs() > 1e-6);
        if midi_diff || extra_diff || main_diff {
            transport_sensitive = true;
            break;
        }
    }

    if accepted_cmd.is_none() && !transport_sensitive {
        return None;
    }

    let (Ok(mut rn), Ok(mut cn)) = (
        reference.prepare(&cfg, sample_rate, 256),
        candidate.prepare(&cfg, sample_rate, 256),
    ) else {
        return Some(failed("transport_and_commands", "prepare() failed"));
    };
    configure_sync(&mut *rn);
    configure_sync(&mut *cn);

    // 1. Exercise malformed and valid `apply_command` payloads (malformed first so valid
    //    custom data remains active for the subsequent transport render).
    if let Some(cmd_payload) = accepted_cmd {
        let bad_cmds: &[(&str, u32, &[f32])] = &[
            ("unknown_opcode", 999, cmd_payload),
            ("empty_args", 1, &[]),
            ("misaligned_args", 1, &[0.0, 0.5]),
            ("nan_args", 1, &[0.0, f32::NAN, 0.0]),
        ];
        for &(label, op, args) in bad_cmds {
            let r_bad = rn.apply_command(op, args);
            let c_bad = cn.apply_command(op, args);
            if r_bad != c_bad {
                return Some(failed(
                    "transport_and_commands",
                    format!(
                        "malformed apply_command `{label}` mismatch: rust={r_bad}, blood={c_bad}"
                    ),
                ));
            }
        }
        let r_ok = rn.apply_command(1, cmd_payload);
        let c_ok = cn.apply_command(1, cmd_payload);
        if r_ok != c_ok || !c_ok {
            return Some(failed(
                "transport_and_commands",
                format!("valid apply_command(1) mismatch: rust={r_ok}, blood={c_ok}"),
            ));
        }
    }

    // 2. Render across playing, jumped PPQ, paused, and invalid transport states,
    //    interleaving a second candidate handle on `tr_alt` to prove per-handle transport isolation.
    let mut cn_iso = if transport_sensitive {
        let Ok(mut other) = candidate.prepare(&cfg, sample_rate, 256) else {
            return Some(failed(
                "transport_and_commands",
                "second candidate prepare() failed for transport isolation check",
            ));
        };
        configure_sync(&mut *other);
        Some(other)
    } else {
        None
    };
    let (mut iso_l, mut iso_r) = alloc_out0(spec, frames);
    let mut iso_ex = alloc_extra_outputs(spec, frames);
    let transports = [
        tr_active,
        manifold_node::TransportState {
            playing: true,
            tempo_bpm: 132.0,
            ppq_position: 2.12,
            bar_start_ppq: 0.0,
            time_sig_num: 4,
            time_sig_den: 4,
            valid: true,
        },
        manifold_node::TransportState {
            playing: false,
            tempo_bpm: 132.0,
            ppq_position: 2.75,
            bar_start_ppq: 0.0,
            time_sig_num: 4,
            time_sig_den: 4,
            valid: true,
        },
        manifold_node::TransportState::inactive(),
    ];
    let mut acc = DiffAccum::default();
    let (mut rl, mut rr) = alloc_out0(spec, frames);
    let mut rex = alloc_extra_outputs(spec, frames);
    let (mut cl, mut cr) = alloc_out0(spec, frames);
    let mut cex = alloc_extra_outputs(spec, frames);
    for (step, tr) in transports.iter().enumerate() {
        if let Some(other) = cn_iso.as_deref_mut() {
            // Interleave an unrelated candidate handle with a conflicting transport right before
            // processing `cn`, proving transport state is strictly per-handle.
            process_one_precomputed_masks_with_transport(
                spec,
                other,
                sample_rate,
                frames,
                &prepared,
                in_mask,
                out_mask,
                tr_alt,
                &mut iso_l,
                &mut iso_r,
                &mut iso_ex,
            );
            let _ = other.drain_midi_output(&mut b_midi);
        }
        process_one_precomputed_masks_with_transport(
            spec,
            &mut *rn,
            sample_rate,
            frames,
            &prepared,
            in_mask,
            out_mask,
            *tr,
            &mut rl,
            &mut rr,
            &mut rex,
        );
        process_one_precomputed_masks_with_transport(
            spec,
            &mut *cn,
            sample_rate,
            frames,
            &prepared,
            in_mask,
            out_mask,
            *tr,
            &mut cl,
            &mut cr,
            &mut cex,
        );
        if let Err(msg) = compare_output_buffers(
            spec, frames, &rl, &rr, &rex, &cl, &cr, &cex, &mut *rn, &mut *cn, &mut acc, thresholds,
        ) {
            return Some(failed(
                "transport_and_commands",
                format!("transport step {step}: {msg}"),
            ));
        }
        if let Err(msg) = check_all_meter_bands(&*rn, &*cn, thresholds.max_abs_diff) {
            return Some(failed(
                "transport_and_commands",
                format!("transport step {step} meter: {msg}"),
            ));
        }
    }
    Some(acc.finish("transport_and_commands", thresholds))
}

fn run_midi_events_scenario(
    reference: &dyn CustomNodeFactory,
    candidate: &dyn CustomNodeFactory,
    sample_rate: f32,
    thresholds: OracleThresholds,
) -> ScenarioResult {
    let spec = reference.spec();
    let cfg = non_default_config(spec);
    let (Ok(mut rn), Ok(mut cn)) = (
        reference.prepare(&cfg, sample_rate, 256),
        candidate.prepare(&cfg, sample_rate, 256),
    ) else {
        return failed("midi_events", "prepare() failed");
    };

    let events: &[EventKind] = &[
        EventKind::NoteOn {
            channel: 0,
            note: 60,
            velocity: 108,
        },
        EventKind::NoteOnId {
            channel: 0,
            note: 64,
            note_id: 42,
            velocity: 0.78,
        },
        EventKind::ControlChange {
            channel: 0,
            controller: 74,
            value: 96,
        },
        EventKind::PitchBend {
            channel: 0,
            value: 9600,
        },
        EventKind::PolyPressure {
            channel: 0,
            note: 60,
            pressure: 80,
        },
        EventKind::NoteExpression {
            channel: 0,
            note: 64,
            expression_id: note_expression::BRIGHTNESS,
            value: 0.65,
        },
        EventKind::NoteOffId {
            channel: 0,
            note: 64,
            note_id: 42,
        },
        EventKind::NoteOff {
            channel: 0,
            note: 60,
        },
        EventKind::AllNotesOff,
        EventKind::Panic,
    ];

    let mut acc = DiffAccum::default();
    let mut in_l = [0.0_f32; 128];
    let mut in_r = [0.0_f32; 128];
    for (step, &ev) in events.iter().enumerate() {
        rn.send_event(ev);
        cn.send_event(ev);
        for i in 0..128 {
            let t = (step * 128 + i) as f32 / sample_rate;
            in_l[i] = 0.25 * (std::f32::consts::TAU * 220.0 * t).sin();
            in_r[i] = 0.25 * (std::f32::consts::TAU * 330.0 * t).cos();
        }
        if let Err(msg) = step_and_compare(
            spec,
            &mut *rn,
            &mut *cn,
            sample_rate,
            &in_l,
            &in_r,
            &mut acc,
            thresholds,
        ) {
            return failed("midi_events", msg);
        }
    }
    acc.finish("midi_events", thresholds)
}

fn measure_abba(
    reference: &dyn CustomNodeFactory,
    candidate: &dyn CustomNodeFactory,
    sample_rate: f32,
    blocks: usize,
) -> Option<AbbaTiming> {
    let spec = reference.spec();
    let cfg = non_default_config(spec);
    let mut rn = reference.prepare(&cfg, sample_rate, 128).ok()?;
    let mut cn = candidate.prepare(&cfg, sample_rate, 128).ok()?;

    if spec.inputs.iter().any(|p| p.signal == SignalKind::Midi) {
        let on = EventKind::NoteOn {
            channel: 0,
            note: 60,
            velocity: 100,
        };
        rn.send_event(on);
        cn.send_event(on);
    }

    let mut in_l = [0.0_f32; 128];
    let mut in_r = [0.0_f32; 128];
    for i in 0..128 {
        let t = i as f32 / sample_rate;
        in_l[i] = 0.65 * (std::f32::consts::TAU * 220.0 * t).sin();
        in_r[i] = 0.55 * (std::f32::consts::TAU * 330.0 * t).cos();
    }
    // Precompute all typed input stimuli once OUTSIDE the timed ABBA loop so timing
    // measures pure DSP execution with zero per-block heap allocation or trig overhead.
    let prepared_inputs = prepare_inputs(spec, &in_l, &in_r);

    let run_node = |node: &mut dyn CustomNode| -> f64 {
        let (mut out_l, mut out_r) = alloc_out0(spec, 128);
        let mut extra_outputs = alloc_extra_outputs(spec, 128);
        let mut sink = 0.0_f32;
        let t0 = Instant::now();
        for _ in 0..blocks {
            process_one_precomputed(
                spec,
                node,
                sample_rate,
                128,
                &prepared_inputs,
                &mut out_l,
                &mut out_r,
                &mut extra_outputs,
            );
            sink += out_l.first().copied().unwrap_or(0.0);
        }
        std::hint::black_box(sink);
        t0.elapsed().as_secs_f64() * 1000.0
    };

    // Warmup
    let _ = run_node(&mut *rn);
    let _ = run_node(&mut *cn);

    let mut r_ms = Vec::with_capacity(6);
    let mut c_ms = Vec::with_capacity(6);
    for _ in 0..3 {
        r_ms.push(run_node(&mut *rn));
        c_ms.push(run_node(&mut *cn));
        c_ms.push(run_node(&mut *cn));
        r_ms.push(run_node(&mut *rn));
    }
    r_ms.sort_by(|a, b| a.total_cmp(b));
    c_ms.sort_by(|a, b| a.total_cmp(b));
    let rust_median_ms = r_ms[r_ms.len() / 2];
    let blood_median_ms = c_ms[c_ms.len() / 2];
    let total_frames = (blocks * 128) as f64;
    Some(AbbaTiming {
        blocks,
        frames_per_block: 128,
        rust_median_ms,
        blood_median_ms,
        rust_ns_per_frame: (rust_median_ms * 1e6) / total_frames,
        blood_ns_per_frame: (blood_median_ms * 1e6) / total_frames,
        speedup: rust_median_ms / blood_median_ms.max(1e-9),
    })
}

enum PortInputBuf {
    Audio { left: Vec<f32>, right: Vec<f32> },
    Control { mono: Vec<f32> },
    Ambisonics { foa: Vec<f32> },
    Partials { block: Vec<f32> },
    Midi,
}

fn prepare_inputs(spec: &CustomNodeSpec, in_l: &[f32], in_r: &[f32]) -> Vec<PortInputBuf> {
    let frames = in_l.len();
    spec.inputs
        .iter()
        .enumerate()
        .take(MAX_CUSTOM_PORTS)
        .map(|(port, desc)| match desc.signal {
            SignalKind::Audio => {
                if port == 0 {
                    PortInputBuf::Audio {
                        left: in_l.to_vec(),
                        right: in_r.to_vec(),
                    }
                } else {
                    let (left, right) = derive_secondary_input(in_l, in_r, port);
                    PortInputBuf::Audio { left, right }
                }
            }
            SignalKind::Control => {
                if port == 0 {
                    PortInputBuf::Control {
                        mono: in_l.to_vec(),
                    }
                } else {
                    let (mono, _) = derive_secondary_input(in_l, in_r, port);
                    PortInputBuf::Control { mono }
                }
            }
            SignalKind::Ambisonics => {
                // 4 distinct ACN/SN3D channels [W, Y, Z, X] so swapping or dropping any
                // ambisonic plane produces an immediate parity failure.
                let mut foa = vec![0.0_f32; frames * FOA_CHANNELS];
                let port_phase = (port as f32 + 1.0) * 0.37;
                for i in 0..frames {
                    let l = in_l[i];
                    let r = in_r[i];
                    let t = i as f32 * 0.05 + port_phase;
                    foa[i] = std::f32::consts::FRAC_1_SQRT_2 * (l + r); // W (omni)
                    foa[frames + i] = 0.55 * (l - r) + 0.12 * t.sin(); // Y (left-right)
                    foa[frames * 2 + i] = 0.35 * l * t.cos() - 0.20 * r; // Z (up-down)
                    foa[frames * 3 + i] = 0.45 * (l + 0.5 * r) * t.sin(); // X (front-back)
                }
                PortInputBuf::Ambisonics { foa }
            }
            SignalKind::Partials => {
                // Valid deterministic 16-partial harmonic table [revision, count, f0, (ratio, amp, phase, detune)...].
                let mut block = vec![0.0_f32; PARTIALS_BLOCK_FLOATS];
                let seed =
                    in_l.first().copied().unwrap_or(0.0) + in_r.last().copied().unwrap_or(0.0);
                block[0] = (port as f32 + 1.0) + (seed.abs() * 10.0).floor();
                block[1] = 16.0;
                block[2] = 110.0 + 27.5 * (port as f32) + 15.0 * seed.clamp(-1.0, 1.0);
                for h in 0..16usize {
                    let base = 3 + h * 4;
                    let n = (h + 1) as f32;
                    block[base] = n;
                    block[base + 1] = 0.85 / n.powf(1.1);
                    block[base + 2] =
                        ((h as f32 * 0.41 + port as f32 * 0.19) % 1.0) * std::f32::consts::TAU;
                    block[base + 3] = 0.002 * ((h as f32) - 7.5);
                }
                PortInputBuf::Partials { block }
            }
            SignalKind::Midi => PortInputBuf::Midi,
        })
        .collect()
}

fn alloc_out0(spec: &CustomNodeSpec, frames: usize) -> (Vec<f32>, Vec<f32>) {
    match spec.outputs.first().map(|p| p.signal) {
        Some(SignalKind::Ambisonics) => {
            (vec![0.0_f32; frames * FOA_CHANNELS], vec![0.0_f32; frames])
        }
        Some(SignalKind::Partials) => (vec![0.0_f32; PARTIALS_BLOCK_FLOATS], vec![0.0_f32; frames]),
        _ => (vec![0.0_f32; frames], vec![0.0_f32; frames]),
    }
}

fn alloc_extra_outputs(spec: &CustomNodeSpec, frames: usize) -> Vec<Vec<f32>> {
    spec.outputs
        .iter()
        .skip(1)
        .map(|port| match port.signal {
            SignalKind::Audio => vec![0.0_f32; frames * 2],
            SignalKind::Control => vec![0.0_f32; frames],
            SignalKind::Ambisonics => vec![0.0_f32; frames * FOA_CHANNELS],
            SignalKind::Partials => vec![0.0_f32; PARTIALS_BLOCK_FLOATS],
            SignalKind::Midi => Vec::new(),
        })
        .collect()
}

/// Derive an independent, non-identical deterministic signal for secondary input port `port >= 1`
/// so swapped-input or broken-sidechain candidates can never pass parity.
fn derive_secondary_input(base_l: &[f32], base_r: &[f32], port: usize) -> (Vec<f32>, Vec<f32>) {
    let frames = base_l.len();
    let shift = (port * 17 + 5) % frames.max(1);
    let gain_l = 0.35 + 0.15 * ((port % 3) as f32);
    let gain_r = -0.45 - 0.1 * ((port % 2) as f32);
    let mut sec_l = vec![0.0_f32; frames];
    let mut sec_r = vec![0.0_f32; frames];
    for i in 0..frames {
        let j = (i + shift) % frames;
        let phase = (i as f32 * (0.07 + 0.03 * port as f32)).sin();
        sec_l[i] = (base_r[j] * gain_l + 0.25 * phase).clamp(-1.5, 1.5);
        sec_r[i] = (base_l[j] * gain_r - 0.20 * phase).clamp(-1.5, 1.5);
    }
    (sec_l, sec_r)
}

fn mismatched_signal(sig: SignalKind) -> SignalKind {
    if sig == SignalKind::Midi {
        SignalKind::Audio
    } else {
        SignalKind::Midi
    }
}

#[allow(clippy::too_many_arguments)]
fn process_one_precomputed_masks(
    spec: &CustomNodeSpec,
    node: &mut dyn CustomNode,
    sample_rate: f32,
    frames: usize,
    prepared_inputs: &[PortInputBuf],
    in_mask: u32,
    out_mask: u32,
    out_l: &mut [f32],
    out_r: &mut [f32],
    extra_outputs: &mut [Vec<f32>],
) {
    process_one_precomputed_masks_with_transport(
        spec,
        node,
        sample_rate,
        frames,
        prepared_inputs,
        in_mask,
        out_mask,
        manifold_node::TransportState::inactive(),
        out_l,
        out_r,
        extra_outputs,
    );
}

#[allow(clippy::too_many_arguments)]
fn process_one_precomputed_masks_with_transport(
    spec: &CustomNodeSpec,
    node: &mut dyn CustomNode,
    sample_rate: f32,
    frames: usize,
    prepared_inputs: &[PortInputBuf],
    in_mask: u32,
    out_mask: u32,
    transport: manifold_node::TransportState,
    out_l: &mut [f32],
    out_r: &mut [f32],
    extra_outputs: &mut [Vec<f32>],
) {
    let max_in = spec.inputs.len().min(MAX_CUSTOM_PORTS);
    let max_out = spec.outputs.len().min(MAX_CUSTOM_PORTS);
    let in_count = (0..max_in)
        .rev()
        .find(|&p| (in_mask & (1u32 << p)) != 0)
        .map_or(0, |p| p + 1);
    let out_count = (0..max_out)
        .rev()
        .find(|&p| (out_mask & (1u32 << p)) != 0)
        .map_or(0, |p| p + 1);

    let mut input_signals = [SignalKind::Audio; MAX_CUSTOM_PORTS];
    let mut input_left: [&[f32]; MAX_CUSTOM_PORTS] = [&[]; MAX_CUSTOM_PORTS];
    let mut input_right: [&[f32]; MAX_CUSTOM_PORTS] = [&[]; MAX_CUSTOM_PORTS];
    for (idx, (port, buf)) in spec
        .inputs
        .iter()
        .zip(prepared_inputs.iter())
        .enumerate()
        .take(in_count)
    {
        if (in_mask & (1u32 << idx)) == 0 {
            input_signals[idx] = mismatched_signal(port.signal);
            continue;
        }
        input_signals[idx] = port.signal;
        match buf {
            PortInputBuf::Audio { left, right } => {
                input_left[idx] = left;
                input_right[idx] = right;
            }
            PortInputBuf::Control { mono } => {
                input_left[idx] = mono;
            }
            PortInputBuf::Ambisonics { foa } => {
                input_left[idx] = foa;
            }
            PortInputBuf::Partials { block } => {
                input_left[idx] = block;
            }
            PortInputBuf::Midi => {}
        }
    }
    let mut output_signals = [SignalKind::Audio; MAX_CUSTOM_PORTS];
    for (idx, port) in spec.outputs.iter().enumerate().take(out_count) {
        output_signals[idx] = if (out_mask & (1u32 << idx)) == 0 {
            mismatched_signal(port.signal)
        } else {
            port.signal
        };
    }
    out_l.fill(0.0);
    out_r.fill(0.0);
    for buf in extra_outputs.iter_mut() {
        buf.fill(0.0);
    }
    let extra_len = if out_count > 1 {
        (out_count - 1).min(extra_outputs.len())
    } else {
        0
    };
    let extra_slice = &mut extra_outputs[..extra_len];
    let mut ctx = CustomProcessCtx::new(
        frames,
        sample_rate,
        frames,
        in_count,
        input_signals,
        input_left,
        input_right,
        out_count,
        output_signals,
        out_l,
        out_r,
        extra_slice,
    )
    .with_transport(transport);
    node.process(&mut ctx);
}

#[allow(clippy::too_many_arguments)]
fn process_one_precomputed(
    spec: &CustomNodeSpec,
    node: &mut dyn CustomNode,
    sample_rate: f32,
    frames: usize,
    prepared_inputs: &[PortInputBuf],
    out_l: &mut [f32],
    out_r: &mut [f32],
    extra_outputs: &mut [Vec<f32>],
) {
    let in_count = spec.inputs.len().min(MAX_CUSTOM_PORTS);
    let out_count = spec.outputs.len().min(MAX_CUSTOM_PORTS);
    let in_mask = if in_count == 0 {
        0u32
    } else {
        (1u32 << in_count) - 1
    };
    let out_mask = if out_count == 0 {
        0u32
    } else {
        (1u32 << out_count) - 1
    };
    process_one_precomputed_masks(
        spec,
        node,
        sample_rate,
        frames,
        prepared_inputs,
        in_mask,
        out_mask,
        out_l,
        out_r,
        extra_outputs,
    );
}

fn midi_events_match(a: EventKind, b: EventKind, tol: f32) -> bool {
    match (a, b) {
        (
            EventKind::NoteOnId {
                channel: ca,
                note: na,
                note_id: ida,
                velocity: va,
            },
            EventKind::NoteOnId {
                channel: cb,
                note: nb,
                note_id: idb,
                velocity: vb,
            },
        ) => ca == cb && na == nb && ida == idb && (va - vb).abs() <= tol,
        (
            EventKind::NoteExpression {
                channel: ca,
                note: na,
                expression_id: ea,
                value: va,
            },
            EventKind::NoteExpression {
                channel: cb,
                note: nb,
                expression_id: eb,
                value: vb,
            },
        ) => ca == cb && na == nb && ea == eb && (va - vb).abs() <= f64::from(tol),
        (
            EventKind::Control {
                index: ia,
                value: va,
            },
            EventKind::Control {
                index: ib,
                value: vb,
            },
        ) => ia == ib && (va - vb).abs() <= tol,
        _ => a == b,
    }
}

#[allow(clippy::too_many_arguments)]
fn step_and_compare(
    spec: &CustomNodeSpec,
    rn: &mut dyn CustomNode,
    cn: &mut dyn CustomNode,
    sample_rate: f32,
    in_l: &[f32],
    in_r: &[f32],
    acc: &mut DiffAccum,
    thresholds: OracleThresholds,
) -> Result<(), String> {
    let in_count = spec.inputs.len().min(MAX_CUSTOM_PORTS);
    let out_count = spec.outputs.len().min(MAX_CUSTOM_PORTS);
    let in_mask = if in_count == 0 {
        0u32
    } else {
        (1u32 << in_count) - 1
    };
    let out_mask = if out_count == 0 {
        0u32
    } else {
        (1u32 << out_count) - 1
    };
    step_and_compare_port_masks(
        spec,
        rn,
        cn,
        sample_rate,
        in_l,
        in_r,
        in_mask,
        out_mask,
        acc,
        thresholds,
    )
}

#[allow(clippy::too_many_arguments)]
fn step_and_compare_port_masks(
    spec: &CustomNodeSpec,
    rn: &mut dyn CustomNode,
    cn: &mut dyn CustomNode,
    sample_rate: f32,
    in_l: &[f32],
    in_r: &[f32],
    in_mask: u32,
    out_mask: u32,
    acc: &mut DiffAccum,
    thresholds: OracleThresholds,
) -> Result<(), String> {
    let frames = in_l.len();
    let prepared = prepare_inputs(spec, in_l, in_r);
    let (mut rl, mut rr) = alloc_out0(spec, frames);
    let (mut cl, mut cr) = alloc_out0(spec, frames);
    let mut r_extra = alloc_extra_outputs(spec, frames);
    let mut c_extra = alloc_extra_outputs(spec, frames);

    process_one_precomputed_masks(
        spec,
        rn,
        sample_rate,
        frames,
        &prepared,
        in_mask,
        out_mask,
        &mut rl,
        &mut rr,
        &mut r_extra,
    );
    process_one_precomputed_masks(
        spec,
        cn,
        sample_rate,
        frames,
        &prepared,
        in_mask,
        out_mask,
        &mut cl,
        &mut cr,
        &mut c_extra,
    );

    compare_output_buffers(
        spec, frames, &rl, &rr, &r_extra, &cl, &cr, &c_extra, rn, cn, acc, thresholds,
    )
}

#[allow(clippy::too_many_arguments)]
fn compare_output_buffers(
    spec: &CustomNodeSpec,
    frames: usize,
    rl: &[f32],
    rr: &[f32],
    r_extra: &[Vec<f32>],
    cl: &[f32],
    cr: &[f32],
    c_extra: &[Vec<f32>],
    rn: &mut dyn CustomNode,
    cn: &mut dyn CustomNode,
    acc: &mut DiffAccum,
    thresholds: OracleThresholds,
) -> Result<(), String> {
    if let Some(out0) = spec.outputs.first() {
        match out0.signal {
            SignalKind::Audio => {
                for i in 0..frames {
                    if !cl[i].is_finite() || !cr[i].is_finite() {
                        return Err(format!(
                            "non-finite Blood output port 0 at frame {i}: ({}, {})",
                            cl[i], cr[i]
                        ));
                    }
                    if !rl[i].is_finite() || !rr[i].is_finite() {
                        return Err(format!(
                            "non-finite Rust output port 0 at frame {i}: ({}, {})",
                            rl[i], rr[i]
                        ));
                    }
                    acc.push(rl[i], cl[i]);
                    acc.push(rr[i], cr[i]);
                }
            }
            SignalKind::Control => {
                for i in 0..frames {
                    if !cl[i].is_finite() || !rl[i].is_finite() {
                        return Err(format!(
                            "non-finite control output port 0 at frame {i}: rust={}, blood={}",
                            rl[i], cl[i]
                        ));
                    }
                    acc.push(rl[i], cl[i]);
                }
            }
            SignalKind::Ambisonics => {
                for i in 0..(frames * FOA_CHANNELS) {
                    if !cl[i].is_finite() || !rl[i].is_finite() {
                        return Err(format!(
                            "non-finite FOA output port 0 sample {i}: rust={}, blood={}",
                            rl[i], cl[i]
                        ));
                    }
                    acc.push(rl[i], cl[i]);
                }
            }
            SignalKind::Partials => {
                for i in 0..PARTIALS_BLOCK_FLOATS {
                    if !cl[i].is_finite() || !rl[i].is_finite() {
                        return Err(format!(
                            "non-finite partials output port 0 element {i}: rust={}, blood={}",
                            rl[i], cl[i]
                        ));
                    }
                    acc.push(rl[i], cl[i]);
                }
            }
            SignalKind::Midi => {}
        }
    }

    for (extra_idx, (rbuf, cbuf)) in r_extra.iter().zip(c_extra.iter()).enumerate() {
        let port = extra_idx + 1;
        for (s_idx, (&rv, &cv)) in rbuf.iter().zip(cbuf.iter()).enumerate() {
            if !cv.is_finite() || !rv.is_finite() {
                return Err(format!(
                    "non-finite output on port {port} sample {s_idx}: rust={rv}, blood={cv}"
                ));
            }
            acc.push(rv, cv);
        }
    }

    if spec.outputs.iter().any(|p| p.signal == SignalKind::Midi) {
        let mut r_midi = [(0usize, EventKind::AllNotesOff); 64];
        let mut c_midi = [(0usize, EventKind::AllNotesOff); 64];
        let r_len = rn.drain_midi_output(&mut r_midi);
        let c_len = cn.drain_midi_output(&mut c_midi);
        if r_len != c_len {
            return Err(format!(
                "MIDI output count mismatch: rust={r_len}, blood={c_len}"
            ));
        }
        for idx in 0..r_len {
            let (rp, re) = r_midi[idx];
            let (cp, ce) = c_midi[idx];
            if rp != cp || !midi_events_match(re, ce, thresholds.max_abs_diff) {
                return Err(format!(
                    "MIDI output event #{idx} mismatch: rust=({rp}, {re:?}), blood=({cp}, {ce:?})"
                ));
            }
        }
    }

    Ok(())
}

#[derive(Default)]
struct DiffAccum {
    samples: usize,
    max_abs: f32,
    max_rel: f32,
    sum_sq: f64,
}

impl DiffAccum {
    fn push(&mut self, a: f32, b: f32) {
        let d = (a - b).abs();
        let denom = a.abs().max(b.abs()).max(1.0);
        self.max_abs = self.max_abs.max(d);
        self.max_rel = self.max_rel.max(d / denom);
        self.sum_sq += f64::from(d) * f64::from(d);
        self.samples += 1;
    }

    fn finish(self, name: &'static str, thresholds: OracleThresholds) -> ScenarioResult {
        let rms = if self.samples > 0 {
            (self.sum_sq / self.samples as f64).sqrt()
        } else {
            0.0
        };
        let failure_reason = if self.max_abs > thresholds.max_abs_diff {
            Some(format!(
                "max_abs_diff {:.3e} > {:.3e} (max_rel_diff {:.3e})",
                self.max_abs, thresholds.max_abs_diff, self.max_rel
            ))
        } else if rms > thresholds.max_rms_diff {
            Some(format!(
                "rms_diff {:.3e} > {:.3e} (max_rel_diff {:.3e})",
                rms, thresholds.max_rms_diff, self.max_rel
            ))
        } else {
            None
        };
        ScenarioResult {
            name,
            passed: failure_reason.is_none(),
            samples_compared: self.samples,
            max_abs_diff: self.max_abs,
            max_rel_diff: self.max_rel,
            rms_diff: rms,
            failure_reason,
        }
    }
}

fn failed(name: &'static str, reason: impl Into<String>) -> ScenarioResult {
    ScenarioResult {
        name,
        passed: false,
        samples_compared: 0,
        max_abs_diff: f32::INFINITY,
        max_rel_diff: f32::INFINITY,
        rms_diff: f64::INFINITY,
        failure_reason: Some(reason.into()),
    }
}

struct XorShift32(u32);

impl XorShift32 {
    fn next_u32(&mut self) -> u32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x;
        x
    }

    fn next_bipolar(&mut self) -> f32 {
        let norm = (self.next_u32() as f32) / (u32::MAX as f32);
        norm * 2.0 - 1.0
    }
}
