//! Native control-thread execution of bundled `manifold/graph` projects.
//! JavaScript state advances only after the audio host acknowledges a command.

pub mod command_scope;
pub mod deterministic_replay;
pub mod engine;
pub mod native_host;
pub mod package;
#[cfg(feature = "scripting")]
mod psychoscript_adapter;
pub mod publication;
pub mod worker;

use std::sync::Arc;

use manifold_core::custom_node::NodeRegistry;
#[cfg(feature = "scripting")]
use manifold_core::events::EventKind;
use manifold_core::events::TimedEvent;
#[cfg(feature = "scripting")]
use manifold_native::project::NativeProject;
use serde_json::{Value, json};

use crate::engine::ScriptEngine;
#[cfg(feature = "scripting")]
pub use crate::psychoscript_adapter::{
    CompiledBundle, session_build_fingerprint, session_build_fingerprint_with_features,
};

/// Inspectable compile-time identity inputs bound into [`session_build_fingerprint`].
///
/// Scope note: `vm_identity_verified` is `true` only when `manifold-project-js`
/// is built directly as a primary package (`CARGO_PRIMARY_PACKAGE` set) outside
/// any Cargo cache (including custom `CARGO_HOME`) with a single unambiguous
/// `psychoscript` package in `../../Cargo.lock`. Whenever `manifold-project-js`
/// is consumed as a dependency — including a path dependency pointing at an
/// intact sibling Manifold checkout, a git/registry checkout, or a custom
/// `CARGO_HOME` — `vm_identity_verified` is `false` and default persistent
/// session save/resume fails closed. External hosts must derive a verified
/// non-zero 32-byte host identity from their own resolved build/lockfile (for
/// example with [`host_build_identity_from_cargo_lock`]) and call
/// [`ProjectJsRuntime::save_session_state_with_host_identity`] and
/// [`ProjectJsRuntime::load_with_session_state_with_host_identity`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SessionBuildIdentity {
    pub crate_version: &'static str,
    pub rustc_version: &'static str,
    pub target: &'static str,
    pub profile: &'static str,
    pub features: &'static str,
    pub psychoscript_identity: &'static str,
    pub vm_identity_verified: bool,
    pub vcs_rev: &'static str,
    pub source_sha256: &'static str,
}

/// Return whether the linked `psychoscript` VM identity was verified from an
/// authoritative workspace `Cargo.lock` at compile time.
///
/// Requires BOTH that `manifold-project-js` is built directly as a primary
/// package (`CARGO_PRIMARY_PACKAGE` set by Cargo for `rustc`) AND that
/// `build.rs` observed a non-cache, unambiguous `../../Cargo.lock` entry.
pub const fn session_build_identity_verified() -> bool {
    option_env!("CARGO_PRIMARY_PACKAGE").is_some()
        && matches!(
            env!("MANIFOLD_PSYCHOSCRIPT_IDENTITY_VERIFIED").as_bytes(),
            b"1"
        )
}

/// Return the effective compile-time `psychoscript` VM identity bound into
/// [`session_build_fingerprint`]. Returns `"unverified-external-consumer"`
/// whenever [`session_build_identity_verified`] is `false` so external path or
/// cache consumers never inherit an adjacent checkout's `Cargo.lock`.
pub const fn session_psychoscript_identity() -> &'static str {
    if session_build_identity_verified() {
        env!("MANIFOLD_PSYCHOSCRIPT_IDENTITY")
    } else {
        "unverified-external-consumer"
    }
}

/// Return the compile-time build identity inputs hashed into [`session_build_fingerprint`].
pub const fn session_build_identity() -> SessionBuildIdentity {
    SessionBuildIdentity {
        crate_version: env!("CARGO_PKG_VERSION"),
        rustc_version: env!("MANIFOLD_BUILD_RUSTC_VERSION"),
        target: env!("MANIFOLD_BUILD_TARGET"),
        profile: env!("MANIFOLD_BUILD_PROFILE"),
        features: env!("MANIFOLD_BUILD_FEATURES"),
        psychoscript_identity: session_psychoscript_identity(),
        vm_identity_verified: session_build_identity_verified(),
        vcs_rev: env!("MANIFOLD_BUILD_VCS_REV"),
        source_sha256: env!("MANIFOLD_BUILD_SOURCE_SHA256"),
    }
}

/// Derive a persistent-session build fingerprint binding BOTH the running
/// `manifold-project-js` crate build fingerprint AND a caller-supplied,
/// non-zero verified external host build identity (for downstream DAW hosts
/// consuming `manifold-project-js` outside the Manifold workspace).
pub fn session_build_fingerprint_with_host_identity(
    host_build_identity: [u8; 32],
) -> Result<[u8; 32], ScriptError> {
    if host_build_identity == [0u8; 32] {
        return Err(ScriptError::InvalidSession(
            "host_build_identity must be non-zero".into(),
        ));
    }
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    hasher.update(b"MFJSSES2-HOST\0");
    hasher.update(session_build_fingerprint());
    hasher.update(host_build_identity);
    Ok(hasher.finalize().into())
}

/// Derive a verified 32-byte host build identity from an external consumer's
/// own `host_label` (e.g. host crate version + VCS commit) and its active
/// `Cargo.lock` contents.
///
/// Fails closed if `host_label` is empty or if `cargo_lock` does not contain a
/// single unambiguous `[[package]]` entry for `psychoscript` (0 entries or >1
/// distinct entries).
pub fn host_build_identity_from_cargo_lock(
    host_label: &str,
    cargo_lock: &str,
) -> Result<[u8; 32], ScriptError> {
    if host_label.trim().is_empty() {
        return Err(ScriptError::InvalidSession(
            "host_label must be non-empty".into(),
        ));
    }
    let mut matches = Vec::new();
    let mut in_pkg = false;
    let mut version: Option<String> = None;
    let mut checksum: Option<String> = None;
    let mut source: Option<String> = None;

    let flush = |in_pkg: &mut bool,
                 version: &mut Option<String>,
                 checksum: &mut Option<String>,
                 source: &mut Option<String>,
                 out: &mut Vec<String>| {
        if *in_pkg {
            if let Some(ver) = version.take() {
                let extra = checksum
                    .take()
                    .or_else(|| source.take())
                    .unwrap_or_else(|| "local".into());
                out.push(format!("psychoscript@{ver}#{extra}"));
            }
            *in_pkg = false;
            *checksum = None;
            *source = None;
        }
    };

    for line in cargo_lock.lines() {
        let trimmed = line.trim();
        if trimmed == "[[package]]" {
            flush(
                &mut in_pkg,
                &mut version,
                &mut checksum,
                &mut source,
                &mut matches,
            );
            continue;
        }
        if trimmed == r#"name = "psychoscript""# {
            in_pkg = true;
            continue;
        }
        if !in_pkg {
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("version = ") {
            version = Some(rest.trim_matches('"').to_owned());
        } else if let Some(rest) = trimmed.strip_prefix("checksum = ") {
            checksum = Some(rest.trim_matches('"').to_owned());
        } else if let Some(rest) = trimmed.strip_prefix("source = ") {
            source = Some(rest.trim_matches('"').to_owned());
        }
    }
    flush(
        &mut in_pkg,
        &mut version,
        &mut checksum,
        &mut source,
        &mut matches,
    );

    if matches.len() != 1 {
        return Err(ScriptError::InvalidSession(format!(
            "consumer Cargo.lock must contain exactly one psychoscript entry (found {})",
            matches.len()
        )));
    }
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    hasher.update(b"MFJSHOSTLOCK1\0");
    hasher.update(host_label.as_bytes());
    hasher.update(b"\0");
    hasher.update(matches[0].as_bytes());
    Ok(hasher.finalize().into())
}

#[cfg(not(feature = "scripting"))]
pub fn session_build_fingerprint() -> [u8; 32] {
    session_build_fingerprint_with_features(env!("MANIFOLD_BUILD_FEATURES"))
}

#[cfg(not(feature = "scripting"))]
pub fn session_build_fingerprint_with_features(features_csv: &str) -> [u8; 32] {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    hasher.update(b"MFJSSES2\0");
    hasher.update(env!("CARGO_PKG_NAME").as_bytes());
    hasher.update(b"\0");
    hasher.update(env!("CARGO_PKG_VERSION").as_bytes());
    hasher.update(b"\0");
    hasher.update(env!("MANIFOLD_BUILD_RUSTC_VERSION").as_bytes());
    hasher.update(b"\0");
    hasher.update(env!("MANIFOLD_BUILD_TARGET").as_bytes());
    hasher.update(b"\0");
    hasher.update(env!("MANIFOLD_BUILD_PROFILE").as_bytes());
    hasher.update(b"\0");
    hasher.update(features_csv.as_bytes());
    hasher.update(b"\0");
    hasher.update(session_psychoscript_identity().as_bytes());
    hasher.update(b"\0");
    hasher.update(env!("MANIFOLD_BUILD_VCS_REV").as_bytes());
    hasher.update(b"\0");
    hasher.update(env!("MANIFOLD_BUILD_SOURCE_SHA256").as_bytes());
    hasher.update(b"\0");
    hasher.update(std::mem::size_of::<usize>().to_le_bytes());
    hasher.update(if cfg!(target_endian = "little") {
        b"le"
    } else {
        b"be"
    });
    hasher.finalize().into()
}

#[cfg(not(feature = "scripting"))]
#[derive(Clone, Debug)]
pub struct CompiledBundle {
    _private: (),
}

#[cfg(not(feature = "scripting"))]
impl CompiledBundle {
    pub fn compile(_bundle: &str) -> Result<Self, ScriptError> {
        Err(ScriptError::Rejected(
            "scripting feature is disabled in this build".into(),
        ))
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum HostCommandKind {
    ParameterBatch {
        edits: Vec<(u32, u32, f64)>,
    },
    Event {
        event: TimedEvent,
    },
    Parameter {
        node: u32,
        id: u32,
        value: f64,
    },
    Route {
        to: u32,
        input_port: u32,
        from: u32,
        output_port: u32,
    },
    ReplaceGraph {
        document: Vec<u8>,
    },
    Metadata {
        document: Vec<u8>,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct HostCommand {
    pub id: u64,
    pub kind: HostCommandKind,
}

#[derive(Debug)]
pub enum ScriptError {
    JavaScript(String),
    InvalidProject(String),
    Rejected(String),
    Pending,
    Poisoned,
    JobLimit,
    WrongAcknowledgement,
    Timeout,
    /// The controller went over its heap, object or string cap.
    MemoryLimit(String),
    /// A saved live session was refused (other bundle, other build, corrupt).
    InvalidSession(String),
}

#[cfg(feature = "scripting")]
pub(crate) fn parse_command(source: &str, registry: &Arc<NodeRegistry>) -> Option<HostCommand> {
    let value: Value = serde_json::from_str(source).ok()?;
    let id = value["id"].as_u64().filter(|id| *id > 0)?;
    let kind = match value["kind"].as_str()? {
        "parameterBatch" => {
            let entries = value["edits"].as_array()?;
            if entries.is_empty() {
                return None;
            }
            let edits = entries
                .iter()
                .map(|edit| {
                    Some((
                        u32::try_from(edit["nodeId"].as_u64()?).ok()?,
                        u32::try_from(edit["id"].as_u64()?).ok()?,
                        edit["value"].as_f64().filter(|v| v.is_finite())?,
                    ))
                })
                .collect::<Option<Vec<_>>>()?;
            HostCommandKind::ParameterBatch { edits }
        }
        "event" => {
            let integer = |key: &str, default: u64, limit: u64| {
                let number = if value[key].is_null() {
                    default
                } else {
                    value[key].as_u64()?
                };
                (number <= limit).then_some(number)
            };
            let node = integer("nodeId", 0, u32::MAX as u64).filter(|v| *v > 0)?;
            let offset = integer("offset", 0, 4096)? as usize;
            let kind = match value["eventKind"].as_u64()? {
                0 => EventKind::NoteOn {
                    channel: integer("channel", 0, 15)? as u8,
                    note: integer("note", 0, 127)? as u8,
                    velocity: integer("velocity", 0, 127)? as u8,
                },
                1 => EventKind::NoteOff {
                    channel: integer("channel", 0, 15)? as u8,
                    note: integer("note", 0, 127)? as u8,
                },
                2 => EventKind::AllNotesOff,
                3 => {
                    let channel = integer("channel", 0, 15)? as u8;
                    let note = integer("note", 0, 127)? as u8;
                    let velocity = integer("velocity", 0, 127)? as u8;
                    EventKind::PitchBend {
                        channel,
                        value: note as u16 | ((velocity as u16) << 7),
                    }
                }
                4 => EventKind::ControlChange {
                    channel: integer("channel", 0, 15)? as u8,
                    controller: integer("controller", integer("note", 0, 127)?, 127)? as u8,
                    value: integer("velocity", integer("value", 0, 127)?, 127)? as u8,
                },
                5 => EventKind::Control {
                    index: integer("index", integer("note", 0, 127)?, 127)? as u8,
                    value: value["value"].as_f64().filter(|v| v.is_finite())? as f32,
                },
                6 => EventKind::ChannelPressure {
                    channel: integer("channel", 0, 15)? as u8,
                    pressure: integer("pressure", integer("velocity", 0, 127)?, 127)? as u8,
                },
                7 => EventKind::PolyPressure {
                    channel: integer("channel", 0, 15)? as u8,
                    note: integer("note", 0, 127)? as u8,
                    pressure: integer("pressure", integer("velocity", 0, 127)?, 127)? as u8,
                },
                8 => EventKind::NoteExpression {
                    channel: integer("channel", 255, 255)? as u8,
                    note: integer("note", 255, 255)? as u8,
                    expression_id: integer("expressionId", 0, u32::MAX as u64)? as u32,
                    value: value["value"].as_f64().filter(|v| v.is_finite())?,
                },
                9 => {
                    let note_id = value["noteId"]
                        .as_i64()
                        .and_then(|v| i32::try_from(v).ok())?;
                    let vel = value["value"]
                        .as_f64()
                        .or_else(|| value["velocity"].as_f64())
                        .filter(|v| v.is_finite())? as f32;
                    EventKind::NoteOnId {
                        channel: integer("channel", 0, 15)? as u8,
                        note: integer("note", 0, 127)? as u8,
                        note_id,
                        velocity: vel,
                    }
                }
                10 => {
                    let note_id = value["noteId"]
                        .as_i64()
                        .and_then(|v| i32::try_from(v).ok())?;
                    EventKind::NoteOffId {
                        channel: integer("channel", 0, 15)? as u8,
                        note: integer("note", 0, 127)? as u8,
                        note_id,
                    }
                }
                11 => EventKind::Panic,
                _ => return None,
            };
            if !kind.is_valid() {
                return None;
            }
            HostCommandKind::Event {
                event: TimedEvent { node, offset, kind },
            }
        }
        "parameter" => HostCommandKind::Parameter {
            node: u32::try_from(value["nodeId"].as_u64()?).ok()?,
            id: u32::try_from(value["parameterId"].as_u64()?).ok()?,
            value: value["value"].as_f64().filter(|value| value.is_finite())?,
        },
        "route" => HostCommandKind::Route {
            to: u32::try_from(value["to"].as_u64()?).ok()?,
            input_port: u32::try_from(value["inputPort"].as_u64()?).ok()?,
            from: u32::try_from(value["from"].as_u64()?).ok()?,
            output_port: u32::try_from(value["outputPort"].as_u64()?).ok()?,
        },
        "replaceGraph" => {
            let document = serde_json::to_vec(&value["project"]).ok()?;
            NativeProject::parse_with_registry(&document, registry).ok()?;
            HostCommandKind::ReplaceGraph { document }
        }
        "metadata" => {
            let document = serde_json::to_vec(&value["project"]).ok()?;
            NativeProject::parse_with_registry(&document, registry).ok()?;
            HostCommandKind::Metadata { document }
        }
        _ => return None,
    };
    Some(HostCommand { id, kind })
}

/// One isolated script runtime and authored graph per native project instance.
/// Bundles expose `ManifoldProject.createProject(host)` and run away from audio.
pub struct ProjectJsRuntime {
    engine: Box<dyn ScriptEngine>,
}

impl ProjectJsRuntime {
    pub fn from_engine(engine: Box<dyn ScriptEngine>) -> Self {
        Self { engine }
    }

    pub fn load(bundle: &str) -> Result<Self, ScriptError> {
        Self::load_with_project(bundle, None)
    }

    pub fn load_with_registry(
        bundle: &str,
        registry: Arc<NodeRegistry>,
    ) -> Result<Self, ScriptError> {
        Self::load_with_project_and_registry(bundle, None, registry)
    }

    /// Restore project logic from the same document that the native audio host
    /// loaded. The bundle must export `restoreProject(host, savedDocument)`.
    pub fn load_with_project(bundle: &str, saved: Option<&[u8]>) -> Result<Self, ScriptError> {
        Self::load_with_project_and_registry(bundle, saved, Arc::new(NodeRegistry::new()))
    }

    /// Restore project logic using a custom [`NodeRegistry`] to validate the
    /// saved document, initial graph, and subsequent script commands. Runs on
    /// the pure-Rust PsychoScript engine and reuses the process compile cache,
    /// so a second instance of the same bundle skips parsing and compilation.
    pub fn load_with_project_and_registry(
        bundle: &str,
        saved: Option<&[u8]>,
        registry: Arc<NodeRegistry>,
    ) -> Result<Self, ScriptError> {
        #[cfg(feature = "scripting")]
        {
            Ok(Self {
                engine: Box::new(psychoscript_adapter::PsychoscriptEngine::load(
                    bundle, saved, registry,
                )?),
            })
        }
        #[cfg(not(feature = "scripting"))]
        {
            let _ = (bundle, saved, registry);
            Err(ScriptError::Rejected(
                "scripting feature is disabled in this build".into(),
            ))
        }
    }

    /// Parse and compile a bundle to PsychoScript bytecode once, for any number
    /// of [`Self::load_compiled`] instances.
    pub fn precompile_bundle(bundle: &str) -> Result<CompiledBundle, ScriptError> {
        CompiledBundle::compile(bundle)
    }

    /// Start a controller from precompiled bytecode: no parse, no compile.
    pub fn load_compiled(
        bundle: &CompiledBundle,
        saved: Option<&[u8]>,
        registry: Arc<NodeRegistry>,
    ) -> Result<Self, ScriptError> {
        #[cfg(feature = "scripting")]
        {
            Ok(Self {
                engine: Box::new(psychoscript_adapter::PsychoscriptEngine::load_compiled(
                    bundle, saved, registry,
                )?),
            })
        }
        #[cfg(not(feature = "scripting"))]
        {
            let _ = (bundle, saved, registry);
            Err(ScriptError::Rejected(
                "scripting feature is disabled in this build".into(),
            ))
        }
    }

    /// Continue a live controller from [`Self::save_session_state`] bytes. The
    /// bundle must be the one it was saved from, and the build fingerprint must
    /// match this build; its JS closures, counters and PRNG state carry on
    /// exactly where the saved instance stopped.
    pub fn load_with_session_state(
        bundle: &str,
        session_state: &[u8],
        registry: Arc<NodeRegistry>,
    ) -> Result<Self, ScriptError> {
        Self::load_with_session_state_checked(
            bundle,
            session_state,
            session_build_fingerprint(),
            registry,
        )
    }

    /// Continue a live controller from [`Self::save_session_state`] bytes,
    /// validating against an explicit expected build fingerprint.
    pub fn load_with_session_state_checked(
        bundle: &str,
        session_state: &[u8],
        expected_build_fingerprint: [u8; 32],
        registry: Arc<NodeRegistry>,
    ) -> Result<Self, ScriptError> {
        #[cfg(feature = "scripting")]
        {
            Ok(Self {
                engine: Box::new(
                    psychoscript_adapter::PsychoscriptEngine::restore_session_with_fingerprint(
                        bundle,
                        session_state,
                        expected_build_fingerprint,
                        registry,
                    )?,
                ),
            })
        }
        #[cfg(not(feature = "scripting"))]
        {
            let _ = (bundle, session_state, expected_build_fingerprint, registry);
            Err(ScriptError::Rejected(
                "scripting feature is disabled in this build".into(),
            ))
        }
    }

    /// Continue a live controller from [`Self::save_session_state_with_host_identity`]
    /// bytes using an explicit, non-zero verified host build identity (required
    /// when `manifold-project-js` is linked as an external path/git/registry
    /// dependency where the workspace `Cargo.lock` VM identity cannot be
    /// verified directly by this crate's build script).
    pub fn load_with_session_state_with_host_identity(
        bundle: &str,
        session_state: &[u8],
        host_build_identity: [u8; 32],
        registry: Arc<NodeRegistry>,
    ) -> Result<Self, ScriptError> {
        #[cfg(feature = "scripting")]
        {
            Ok(Self {
                engine: Box::new(
                    psychoscript_adapter::PsychoscriptEngine::restore_session_with_host_identity(
                        bundle,
                        session_state,
                        host_build_identity,
                        registry,
                    )?,
                ),
            })
        }
        #[cfg(not(feature = "scripting"))]
        {
            let _ = (bundle, session_state, host_build_identity, registry);
            Err(ScriptError::Rejected(
                "scripting feature is disabled in this build".into(),
            ))
        }
    }

    /// Save the live controller between calls (`None` on engines that cannot).
    /// Refused with [`ScriptError::Pending`] while a call awaits the audio host,
    /// and fails closed with [`ScriptError::InvalidSession`] if the linked VM
    /// build identity is unverified (external consumers must use
    /// [`Self::save_session_state_with_host_identity`]).
    pub fn save_session_state(&self) -> Result<Option<Vec<u8>>, ScriptError> {
        self.engine.save_session_state()
    }

    /// Save the live controller bound to both this crate's build fingerprint
    /// and a caller-supplied, non-zero verified host build identity.
    pub fn save_session_state_with_host_identity(
        &self,
        host_build_identity: [u8; 32],
    ) -> Result<Option<Vec<u8>>, ScriptError> {
        let fp = session_build_fingerprint_with_host_identity(host_build_identity)?;
        self.engine.save_session_state_with_fingerprint(fp)
    }

    pub fn initial_project(&self) -> &[u8] {
        self.engine.initial_project()
    }

    pub fn registry(&self) -> &Arc<NodeRegistry> {
        self.engine.registry()
    }

    /// Read the project's authored presentation on its control thread.
    pub fn presentation(&self) -> Result<Value, ScriptError> {
        self.engine.presentation()
    }

    /// Snapshot accepted author state between steps of a pending control call.
    pub(crate) fn snapshot_project(&self) -> Result<Vec<u8>, ScriptError> {
        self.engine.snapshot_project()
    }

    /// Invoke an authored control method. `None` means a host command awaits
    /// publication; read it with `take_command`, then acknowledge that command.
    pub fn begin_call(
        &self,
        method: &str,
        arguments: &[Value],
    ) -> Result<Option<Vec<u8>>, ScriptError> {
        self.engine.begin_call(method, arguments)
    }

    pub fn begin_set_path(&self, path: &str, value: f64) -> Result<Option<Vec<u8>>, ScriptError> {
        if !value.is_finite() {
            return Err(ScriptError::Rejected("non-finite value".into()));
        }
        self.begin_call("set", &[json!(path), json!(value)])
    }

    pub fn take_command(&self) -> Option<HostCommand> {
        self.engine.take_command()
    }

    /// Call after the corresponding host block or stopped processor has accepted
    /// or rejected the command. The script's saved graph advances here.
    pub fn acknowledge(&self, id: u64, accepted: bool) -> Result<Option<Vec<u8>>, ScriptError> {
        self.engine.acknowledge(id, accepted)
    }
}
