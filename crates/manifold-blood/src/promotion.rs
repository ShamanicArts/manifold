//! Per-target Blood vs Rust backend promotion policy and hybrid registry routing.
//!
//! Ensures Manifold never regresses a user's experience on any target and that
//! promotion evidence is **opaque and non-transferable**:
//! - [`BackendDecision`] has private fields and cannot be forged or retagged.
//! - [`EvaluatedCandidate<B>`] owns the exact evaluated factory instance directly
//!   and registers that exact instance (or falls back to Rust), making candidate
//!   substitution impossible at compile time.
//! - [`register_promoted_blood_factory`] accepts only [`BloodNodeFactory`] and
//!   verifies non-reusable monotonic library/instance identity while retaining
//!   the evaluated `Arc<BloodLibraryHandle>` through registration.

use manifold_node::GraphError;
use manifold_node::custom_node::{
    CustomNodeFactory, CustomNodeSpec, NodeCapabilities, NodeRegistry,
};
use serde_json::{Value, json};

use crate::adapter::{BloodArtifactIdentity, BloodNodeFactory};
use crate::oracle::{OracleReport, OracleThresholds, evaluate_equivalence};

/// Compute a deterministic fingerprint of a node's specification and capabilities.
pub fn spec_capabilities_fingerprint(spec: &CustomNodeSpec, capabilities: NodeCapabilities) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mix = |acc: &mut u64, bytes: &[u8]| {
        for &b in bytes {
            *acc ^= u64::from(b);
            *acc = acc.wrapping_mul(0x0000_0100_0000_01b3);
        }
    };
    let spec_json = spec.to_json().to_string();
    mix(&mut h, spec_json.as_bytes());
    let cap_json = capabilities.to_json().to_string();
    mix(&mut h, cap_json.as_bytes());
    h
}

/// Deployment target evaluated for backend promotion.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DeploymentTarget {
    Wasm32,
    LinuxX86_64,
    LinuxAarch64,
    MacosAarch64,
    WindowsX86_64,
    /// Unrecognized host architecture/OS — always fails closed to Rust.
    Unknown,
}

impl DeploymentTarget {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Wasm32 => "wasm32-unknown-unknown",
            Self::LinuxX86_64 => "x86_64-unknown-linux-gnu",
            Self::LinuxAarch64 => "aarch64-unknown-linux-gnu",
            Self::MacosAarch64 => "aarch64-apple-darwin",
            Self::WindowsX86_64 => "x86_64-pc-windows-msvc",
            Self::Unknown => "unknown-target",
        }
    }

    /// Whether Blood's current toolchain provides production-eligible artifacts for this target.
    pub const fn blood_supported(self) -> bool {
        matches!(
            self,
            Self::Wasm32 | Self::LinuxX86_64 | Self::LinuxAarch64 | Self::MacosAarch64
        )
    }

    /// Compile-time host target for the currently running Rust binary.
    /// Unknown OS/architecture combinations return [`Self::Unknown`] and fail closed.
    pub const fn current_host() -> Self {
        #[cfg(target_arch = "wasm32")]
        {
            Self::Wasm32
        }
        #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
        {
            Self::LinuxX86_64
        }
        #[cfg(all(target_os = "linux", target_arch = "aarch64"))]
        {
            Self::LinuxAarch64
        }
        #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
        {
            Self::MacosAarch64
        }
        #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
        {
            Self::WindowsX86_64
        }
        #[cfg(not(any(
            target_arch = "wasm32",
            all(target_os = "linux", target_arch = "x86_64"),
            all(target_os = "linux", target_arch = "aarch64"),
            all(target_os = "macos", target_arch = "aarch64"),
            all(target_os = "windows", target_arch = "x86_64")
        )))]
        {
            Self::Unknown
        }
    }
}

/// Private, unforgeable binding tying a [`BackendDecision`] to the exact evaluated
/// target, node type, and non-reusable Blood artifact handle.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct CandidateBinding {
    pub(crate) type_id: String,
    pub(crate) target: DeploymentTarget,
    pub(crate) artifact: Option<BloodArtifactIdentity>,
}

/// Opaque, unforgeable promotion decision bound to one evaluated `(node_type, target, artifact)`.
///
/// External callers cannot construct or mutate a `BackendDecision` or retag its target/artifact.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BackendDecision {
    promoted: bool,
    binding: CandidateBinding,
    reason: String,
}

impl BackendDecision {
    pub fn is_blood(&self) -> bool {
        self.promoted
    }

    pub fn backend_name(&self) -> &'static str {
        if self.promoted { "blood" } else { "rust" }
    }

    pub fn reason(&self) -> &str {
        &self.reason
    }

    pub fn target(&self) -> DeploymentTarget {
        self.binding.target
    }

    pub fn type_id(&self) -> &str {
        &self.binding.type_id
    }

    pub(crate) fn binding(&self) -> &CandidateBinding {
        &self.binding
    }
}

/// Decides whether to promote Blood or keep Rust for `(report.type_id, target)`.
///
/// Fails closed to Rust if:
/// - `target` does not have supported Blood production artifacts (`WindowsX86_64`, `Unknown`),
/// - `report.target != target` (cross-target evidence cannot approve another target), or
/// - `!report.passed`.
pub fn decide_promotion(target: DeploymentTarget, report: &OracleReport) -> BackendDecision {
    let sealed = &report.sealed;
    let binding = CandidateBinding {
        type_id: sealed.type_id.clone(),
        target,
        artifact: sealed.candidate_artifact.clone(),
    };
    if report.type_id != sealed.type_id
        || report.target != sealed.target
        || report.passed != sealed.passed
    {
        return BackendDecision {
            promoted: false,
            binding,
            reason:
                "oracle report public fields were modified after evaluation; failing closed to Rust"
                    .into(),
        };
    }
    if !target.blood_supported() {
        return BackendDecision {
            promoted: false,
            binding,
            reason: format!(
                "target `{}` keeps Rust backend (Blood 0.x native support is experimental/unsupported)",
                target.as_str()
            ),
        };
    }
    if sealed.target != target {
        return BackendDecision {
            promoted: false,
            binding,
            reason: format!(
                "oracle report was evaluated on `{}` and cannot promote target `{}`",
                sealed.target.as_str(),
                target.as_str()
            ),
        };
    }
    if sealed.passed {
        BackendDecision {
            promoted: true,
            binding,
            reason: report.summary_reason.clone(),
        }
    } else {
        BackendDecision {
            promoted: false,
            binding,
            reason: report.summary_reason.clone(),
        }
    }
}

/// Opaque, instance-bound promotion bundle owning the EXACT evaluated candidate `B`.
///
/// Because `EvaluatedCandidate<B>` retains ownership of the candidate factory that
/// was actually tested by the equivalence oracle, a caller can never substitute a
/// different factory instance (even of the exact same Rust type and `CustomNodeSpec`)
/// between evaluation and registration.
pub struct EvaluatedCandidate<B: CustomNodeFactory> {
    report: OracleReport,
    decision: BackendDecision,
    candidate: B,
}

impl<B: CustomNodeFactory + 'static> EvaluatedCandidate<B> {
    /// Evaluate `candidate` against `reference` on [`DeploymentTarget::current_host()`]
    /// and bind the resulting opaque [`BackendDecision`] to this exact candidate instance.
    pub fn evaluate(
        reference: &dyn CustomNodeFactory,
        candidate: B,
        sample_rate: f32,
        thresholds: OracleThresholds,
    ) -> Self {
        let report = evaluate_equivalence(reference, &candidate, sample_rate, thresholds);
        let decision = decide_promotion(DeploymentTarget::current_host(), &report);
        Self {
            report,
            decision,
            candidate,
        }
    }

    pub fn report(&self) -> &OracleReport {
        &self.report
    }

    pub fn decision(&self) -> &BackendDecision {
        &self.decision
    }

    /// Register either the exact owned evaluated candidate `B` (if promoted) or
    /// `rust_factory` (if kept on Rust) into `registry`.
    pub fn register_into<R: CustomNodeFactory>(
        self,
        registry: &mut NodeRegistry,
        rust_factory: R,
    ) -> Result<&'static str, GraphError> {
        if self.decision.target() != DeploymentTarget::current_host() {
            return Err(GraphError::InvalidPreparation);
        }
        if rust_factory.spec().type_id != self.report.type_id
            || self.candidate.spec().type_id != self.report.type_id
        {
            return Err(GraphError::InvalidPreparation);
        }
        if self.decision.is_blood() {
            registry.register(self.candidate)?;
            Ok("blood")
        } else {
            registry.register(rust_factory)?;
            Ok("rust")
        }
    }
}

/// Evaluate `candidate` against `reference` and return an opaque, instance-bound
/// [`EvaluatedCandidate<B>`] ready for safe registration.
pub fn evaluate_candidate<B: CustomNodeFactory + 'static>(
    reference: &dyn CustomNodeFactory,
    candidate: B,
    sample_rate: f32,
    thresholds: OracleThresholds,
) -> EvaluatedCandidate<B> {
    EvaluatedCandidate::evaluate(reference, candidate, sample_rate, thresholds)
}

/// Serializable entry in a per-target backend promotion manifest.
#[derive(Clone, Debug, PartialEq)]
pub struct PromotionEntry {
    pub type_id: String,
    pub target: DeploymentTarget,
    pub decision: BackendDecision,
    pub worst_max_abs_diff: f32,
    pub worst_rms_diff: f64,
    pub speedup: Option<f64>,
    /// Optional relative path (from the manifest directory) to the promoted native
    /// shared library (`.so` / `.dylib` / `.dll`) loaded by [`crate::BloodPromotionPack`].
    pub artifact: Option<String>,
    /// Optional lowercase 64-hex SHA-256 digest of the promoted native shared library,
    /// verified by [`crate::BloodPromotionPack`] before `dlopen`.
    pub sha256: Option<String>,
}

impl PromotionEntry {
    pub fn from_report(target: DeploymentTarget, report: &OracleReport) -> Self {
        Self {
            type_id: report.type_id.clone(),
            target,
            decision: decide_promotion(target, report),
            worst_max_abs_diff: report.worst_max_abs_diff,
            worst_rms_diff: report.worst_rms_diff,
            speedup: report.timing.map(|t| t.speedup),
            artifact: None,
            sha256: None,
        }
    }

    /// Attach a relative native shared-library artifact path (e.g. `"libfoo.so"` or
    /// `"lowered_foo/liblowered_foo.so"`) for drop-in loading via [`crate::BloodPromotionPack`].
    pub fn with_artifact(mut self, relative_path: impl Into<String>) -> Self {
        self.artifact = Some(relative_path.into());
        self
    }

    /// Attach the expected lowercase 64-hex SHA-256 digest for the promoted artifact.
    pub fn with_sha256(mut self, sha256_hex: impl Into<String>) -> Self {
        self.sha256 = Some(sha256_hex.into());
        self
    }

    pub fn to_json(&self) -> Value {
        let mut obj = json!({
            "typeId": self.type_id,
            "target": self.target.as_str(),
            "backend": self.decision.backend_name(),
            "reason": self.decision.reason(),
            "worstMaxAbsDiff": self.worst_max_abs_diff,
            "worstRmsDiff": self.worst_rms_diff,
            "speedup": self.speedup,
        });
        if let Some(map) = obj.as_object_mut() {
            if let Some(artifact) = &self.artifact {
                map.insert("artifact".into(), Value::String(artifact.clone()));
            }
            if let Some(sha256) = &self.sha256 {
                map.insert("sha256".into(), Value::String(sha256.clone()));
            }
        }
        obj
    }
}

/// Multi-target promotion manifest collecting oracle decisions across nodes & targets.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PromotionManifest {
    pub entries: Vec<PromotionEntry>,
}

impl PromotionManifest {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(&mut self, entry: PromotionEntry) {
        self.entries.push(entry);
    }

    pub fn to_json(&self) -> Value {
        json!({
            "schemaVersion": 1,
            "entries": self.entries.iter().map(PromotionEntry::to_json).collect::<Vec<_>>(),
        })
    }
}

/// Register either a verified [`BloodNodeFactory`] or `rust_factory` into `registry`
/// according to an opaque [`BackendDecision`].
///
/// Fails closed with [`GraphError::InvalidPreparation`] if:
/// - `decision` was not decided for [`DeploymentTarget::current_host()`],
/// - `type_id` does not match `rust_factory` and `blood_factory`, or
/// - `decision` promotes Blood without a matching non-reusable [`BloodArtifactIdentity`]
///   (same pinned `Arc<BloodLibraryHandle>` monotonic `library_id` for dynamic packs, or
///   same static `factory_instance_id` + vtable fingerprint for static packs).
///
/// For arbitrary non-Blood [`CustomNodeFactory`] types (which have no verifiable native
/// artifact handle), use [`evaluate_candidate`] + [`EvaluatedCandidate::register_into`] so
/// the exact evaluated instance is owned through registration.
pub fn register_promoted_blood_factory<R: CustomNodeFactory>(
    registry: &mut NodeRegistry,
    rust_factory: R,
    blood_factory: BloodNodeFactory,
    decision: &BackendDecision,
) -> Result<&'static str, GraphError> {
    let binding = decision.binding();
    if binding.target != DeploymentTarget::current_host() {
        return Err(GraphError::InvalidPreparation);
    }
    if rust_factory.spec().type_id != binding.type_id
        || blood_factory.spec().type_id != binding.type_id
    {
        return Err(GraphError::InvalidPreparation);
    }
    if decision.is_blood() {
        let Some(expected_artifact) = &binding.artifact else {
            return Err(GraphError::InvalidPreparation);
        };
        if &blood_factory.artifact_identity() != expected_artifact {
            return Err(GraphError::InvalidPreparation);
        }
        registry.register(blood_factory)?;
        Ok("blood")
    } else {
        registry.register(rust_factory)?;
        Ok("rust")
    }
}
