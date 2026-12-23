//! Per-target Blood vs Rust backend promotion policy and hybrid registry routing.
//!
//! Ensures Manifold never regresses a user's experience on any target:
//! - Targets where Blood's native backend is unsupported/experimental (such as
//!   Windows native during Blood `0.x`, or unknown architectures) fail closed to Rust.
//! - Reports evaluated on a different target than the requested deployment target
//!   fail closed to Rust (preventing a Linux report from approving macOS or Wasm).
//! - Targets where the [`crate::oracle::OracleReport`] fails parity, misses required
//!   timing evidence, or misses the configured speedup threshold automatically stay
//!   on Rust with a clear reason.
//! - Targets where Blood passes every deterministic check promote cleanly to Blood
//!   through the exact same `manifold-node-v1` [`NodeRegistry`] port.

use manifold_node::GraphError;
use manifold_node::custom_node::{CustomNodeFactory, NodeRegistry};
use serde_json::{Value, json};

use crate::oracle::OracleReport;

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

/// Explicit promotion outcome for one `(node_type, target)` pair.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BackendDecision {
    PromoteBlood { reason: String },
    KeepRust { reason: String },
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
            Self::PromoteBlood { reason } | Self::KeepRust { reason } => reason,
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
    if !target.blood_supported() {
        return BackendDecision::KeepRust {
            reason: format!(
                "target `{}` keeps Rust backend (Blood 0.x native support is experimental/unsupported)",
                target.as_str()
            ),
        };
    }
    if report.target != target {
        return BackendDecision::KeepRust {
            reason: format!(
                "oracle report was evaluated on `{}` and cannot promote target `{}`",
                report.target.as_str(),
                target.as_str()
            ),
        };
    }
    if report.passed {
        BackendDecision::PromoteBlood {
            reason: report.summary_reason.clone(),
        }
    } else {
        BackendDecision::KeepRust {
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
/// Both factories share the exact same `manifold-node-v1` port (`CustomNodeFactory`),
/// so callers and graphs remain completely oblivious to which backend won.
pub fn register_promoted_factory<R, B>(
    registry: &mut NodeRegistry,
    rust_factory: R,
    blood_factory: B,
    decision: &BackendDecision,
) -> Result<&'static str, GraphError>
where
    R: CustomNodeFactory,
    B: CustomNodeFactory,
{
    if decision.is_blood() {
        registry.register(blood_factory)?;
        Ok("blood")
    } else {
        registry.register(rust_factory)?;
        Ok("rust")
    }
}
