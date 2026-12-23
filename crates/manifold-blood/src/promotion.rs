//! Per-target Blood vs Rust backend promotion policy and hybrid registry routing.
//!
//! Ensures Manifold never regresses a user's experience on any target:
//! - Targets where Blood's native backend is unsupported/experimental (such as
//!   Windows native during Blood `0.x`, or unknown architectures) fail closed to Rust.
//! - Reports evaluated on a different target than the requested deployment target
//!   fail closed to Rust (preventing a Linux report from approving macOS or Wasm).
//! - Decisions are cryptographically/structurally bound to the evaluated `(type_id,
//!   target, spec_fingerprint, candidate_type_id, artifact_fingerprint)` so a passing
//!   report for one candidate can never register an unrelated or untested candidate.

use std::any::{Any, TypeId};

use manifold_node::GraphError;
use manifold_node::custom_node::{
    CustomNodeFactory, CustomNodeSpec, NodeCapabilities, NodeRegistry,
};
use serde_json::{Value, json};

use crate::adapter::BloodNodeFactory;
use crate::oracle::OracleReport;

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

/// Binding tying a promotion decision strictly to the evaluated node, target, and artifact.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CandidateBinding {
    pub type_id: String,
    pub target: DeploymentTarget,
    pub spec_fingerprint: u64,
    pub candidate_type_id: TypeId,
    pub artifact_fingerprint: Option<u64>,
}

/// Explicit promotion outcome bound to one evaluated `(node_type, artifact, target)` triple.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BackendDecision {
    PromoteBlood {
        binding: CandidateBinding,
        reason: String,
    },
    KeepRust {
        binding: CandidateBinding,
        reason: String,
    },
}

impl BackendDecision {
    pub fn is_blood(&self) -> bool {
        matches!(self, Self::PromoteBlood { .. })
    }

    pub fn backend_name(&self) -> &'static str {
        if self.is_blood() { "blood" } else { "rust" }
    }

    pub fn reason(&self) -> &str {
        match self {
            Self::PromoteBlood { reason, .. } | Self::KeepRust { reason, .. } => reason,
        }
    }

    pub fn binding(&self) -> &CandidateBinding {
        match self {
            Self::PromoteBlood { binding, .. } | Self::KeepRust { binding, .. } => binding,
        }
    }
}

/// Decides whether to promote Blood or keep Rust for `(report.type_id, target)`.
///
/// Fails closed to [`BackendDecision::KeepRust`] if:
/// - `target` does not have supported Blood production artifacts (`WindowsX86_64`, `Unknown`),
/// - `report.target != target` (cross-target evidence cannot approve another target), or
/// - `!report.passed`.
pub fn decide_promotion(target: DeploymentTarget, report: &OracleReport) -> BackendDecision {
    let binding = CandidateBinding {
        type_id: report.type_id.clone(),
        target,
        spec_fingerprint: report.candidate_spec_fingerprint,
        candidate_type_id: report.candidate_type_id,
        artifact_fingerprint: report.candidate_artifact_fingerprint,
    };
    if !target.blood_supported() {
        return BackendDecision::KeepRust {
            binding,
            reason: format!(
                "target `{}` keeps Rust backend (Blood 0.x native support is experimental/unsupported)",
                target.as_str()
            ),
        };
    }
    if report.target != target {
        return BackendDecision::KeepRust {
            binding,
            reason: format!(
                "oracle report was evaluated on `{}` and cannot promote target `{}`",
                report.target.as_str(),
                target.as_str()
            ),
        };
    }
    if report.passed {
        BackendDecision::PromoteBlood {
            binding,
            reason: report.summary_reason.clone(),
        }
    } else {
        BackendDecision::KeepRust {
            binding,
            reason: report.summary_reason.clone(),
        }
    }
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
        }
    }

    pub fn to_json(&self) -> Value {
        json!({
            "typeId": self.type_id,
            "target": self.target.as_str(),
            "backend": self.decision.backend_name(),
            "reason": self.decision.reason(),
            "worstMaxAbsDiff": self.worst_max_abs_diff,
            "worstRmsDiff": self.worst_rms_diff,
            "speedup": self.speedup,
        })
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

/// Register either `blood_factory` or `rust_factory` into `registry` according to `decision`.
///
/// Fails closed with [`GraphError::InvalidPreparation`] if `decision` was not produced for:
/// - the current host target (`DeploymentTarget::current_host()`),
/// - matching `type_id` on both factories,
/// - the exact evaluated candidate factory type and `(spec, capabilities)` fingerprint, and
/// - the exact loaded Blood native artifact (`BloodNodeFactory::artifact_fingerprint`) when
///   promoting a Blood factory.
pub fn register_promoted_factory<R, B>(
    registry: &mut NodeRegistry,
    rust_factory: R,
    blood_factory: B,
    decision: &BackendDecision,
) -> Result<&'static str, GraphError>
where
    R: CustomNodeFactory,
    B: CustomNodeFactory + 'static,
{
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
        if TypeId::of::<B>() != binding.candidate_type_id {
            return Err(GraphError::InvalidPreparation);
        }
        let cand_fp =
            spec_capabilities_fingerprint(blood_factory.spec(), blood_factory.capabilities());
        if cand_fp != binding.spec_fingerprint {
            return Err(GraphError::InvalidPreparation);
        }
        let actual_artifact = (&blood_factory as &dyn Any)
            .downcast_ref::<BloodNodeFactory>()
            .map(BloodNodeFactory::artifact_fingerprint);
        if actual_artifact != binding.artifact_fingerprint {
            return Err(GraphError::InvalidPreparation);
        }
        registry.register(blood_factory)?;
        Ok("blood")
    } else {
        registry.register(rust_factory)?;
        Ok("rust")
    }
}
