//! Pure-Rust PsychoScript (`psychoscript`) adapter for [`crate::engine::ScriptEngine`].
//!
//! Runs bundled `ManifoldProject` controllers inside a confined, zero-C,
//! zero-ambient-I/O bytecode VM (`psychoscript::Session`). Persistent JS state
//! stays in the session closure across calls and commands pause cleanly on
//! unresolved host promises until the audio host acknowledges each step.
//!
//! Key properties:
//! - erasable TypeScript bundles compile natively (no transpiler step);
//! - a hard reachable-heap cap and a thread-CPU time budget per call, so a
//!   runaway controller fails with a typed error instead of taking the DAW down;
//! - bundles compile once per process ([`CompiledBundle`]) and every further
//!   plug-in instance of the same bundle skips parsing and bytecode generation;
//! - `Float32Array` PCM crosses to Rust by borrowing the program's own bytes;
//! - the live controller (closures, PRNG state, counters) saves to bytes and
//!   restores into a fresh instance ([`ScriptEngine::save_session_state`]).

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Mutex};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use manifold_core::custom_node::NodeRegistry;
use manifold_native::project::NativeProject;
use psychoscript::{
    Clock, CompileOptions, Compiled, Data, Diagnostic, DiagnosticKind, HostError, HostFunction,
    HostResult, HostValue, Limits, ProgramOptions, Runtime, Session, TypedKind,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::engine::ScriptEngine;
use crate::{HostCommand, ScriptError, parse_command};

/// Reachable JS heap one controller may hold. Embedded artwork and multi-MiB
/// sample assets fit; a runaway allocation loop stops here, not at host OOM.
const MAX_HEAP_BYTES: u64 = 64 * 1024 * 1024;
/// Thread-CPU budget for any one call into the controller (load, `set`,
/// acknowledgement, snapshot). CPU time, so a loaded DAW never times out a
/// controller that was only waiting for a core.
const CALL_BUDGET_MS: u64 = 2_000;
/// Host command queue depth per in-flight call.
const MAX_QUEUED_COMMANDS: usize = 16;
/// Distinct compiled bundles kept per process for instant re-instantiation.
const COMPILE_CACHE_ENTRIES: usize = 8;
/// Header of a saved live session: magic, bundle SHA-256, and build fingerprint.
const SESSION_MAGIC: &[u8; 8] = b"MFJSSES2";

/// Deterministic build fingerprint binding saved PsychoScript sessions to the
/// exact crate version, enabled feature set, rustc compiler version, target
/// triple, build profile, git build revision, locked `psychoscript` VM
/// identity, and session wire magic (`MFJSSES2`) so a stale compiled session
/// can never be resumed under a different build.
pub fn session_build_fingerprint() -> [u8; 32] {
    session_build_fingerprint_with_features(env!("MANIFOLD_BUILD_FEATURES"))
}

/// Compute the deterministic build fingerprint for this build while
/// substituting a caller-specified sorted feature list (useful for testing
/// cross-feature incompatibility between equal-version builds).
pub fn session_build_fingerprint_with_features(features_csv: &str) -> [u8; 32] {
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
    hasher.update(env!("MANIFOLD_PSYCHOSCRIPT_IDENTITY").as_bytes());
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

fn map_diagnostic(diag: &Diagnostic) -> ScriptError {
    match diag.kind {
        DiagnosticKind::TimeoutExceeded
        | DiagnosticKind::SliceExceeded
        | DiagnosticKind::StepExceeded => ScriptError::Timeout,
        DiagnosticKind::MemoryLimitExceeded
        | DiagnosticKind::ObjectLimitExceeded
        | DiagnosticKind::StringLimitExceeded => ScriptError::MemoryLimit(diag.message.to_string()),
        _ => ScriptError::JavaScript(format!("{}: {}", diag.kind.name(), diag.message)),
    }
}

fn outcome_string(outcome: psychoscript::Outcome) -> Result<String, ScriptError> {
    match outcome.result {
        Ok(Data::String(text)) => Ok(text.to_string_lossy().into_owned()),
        Ok(other) => Ok(other.to_json().to_string()),
        Err(diag) => Err(map_diagnostic(&diag)),
    }
}

fn bundle_digest(bundle: &str) -> [u8; 32] {
    Sha256::digest(bundle.as_bytes()).into()
}

fn limits() -> Limits {
    Limits {
        timeout_ms: Some(CALL_BUDGET_MS),
        clock: Clock::ThreadCpu,
        max_heap_bytes: Some(MAX_HEAP_BYTES),
        max_source_bytes: Some(16 * 1024 * 1024),
        max_output_bytes: Some(32 * 1024 * 1024),
        max_result_bytes: Some(32 * 1024 * 1024),
        max_value_depth: Some(64),
        ..Default::default()
    }
}

/// `__manifoldHost.encodePcmBase64(samples)`: little-endian f32 PCM as base64,
/// the `pcmF32Base64` form of a project asset. A `Float32Array` is read in
/// place (the program's own bytes, no copy, no per-sample boxing); a plain
/// array of numbers is accepted for portability and crosses element by element.
fn encode_pcm_base64(args: Vec<HostValue>) -> HostResult {
    let type_error = |message: &str| Err(HostError::located("TypeError", message));
    match args.first() {
        Some(HostValue::TypedArray(samples)) if samples.kind() == TypedKind::F32 => {
            let encoded = samples.with_bytes(|bytes| {
                let finite = bytes
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .all(|sample| f32::from_le_bytes(*sample).is_finite());
                finite.then(|| STANDARD.encode(bytes))
            });
            match encoded {
                Some(text) => Ok(HostValue::from(text)),
                None => type_error("encodePcmBase64: samples must be finite"),
            }
        }
        Some(HostValue::Array(items)) => {
            let mut bytes = Vec::with_capacity(items.len() * 4);
            for item in items {
                let Some(value) = item.as_ref().and_then(HostValue::as_f64) else {
                    return type_error("encodePcmBase64: expected numbers");
                };
                let sample = value as f32;
                if !sample.is_finite() {
                    return type_error("encodePcmBase64: samples must be finite");
                }
                bytes.extend_from_slice(&sample.to_le_bytes());
            }
            Ok(HostValue::from(STANDARD.encode(bytes)))
        }
        _ => type_error("encodePcmBase64: expected a Float32Array or an array of numbers"),
    }
}

/// The confined runtime every controller runs in: limits plus the only two
/// host functions a bundle can reach. Restoring a saved session requires
/// exactly these globals, so both start and restore build it here.
fn runtime(commands: &Arc<Mutex<VecDeque<HostCommand>>>, registry: &Arc<NodeRegistry>) -> Runtime {
    let callback_commands = Arc::clone(commands);
    let callback_registry = Arc::clone(registry);
    Runtime::make()
        .offload(false)
        .limits(limits())
        .globals(move |_run| {
            let cmds = Arc::clone(&callback_commands);
            let reg = Arc::clone(&callback_registry);
            [
                (
                    "__nativeEnqueue",
                    HostFunction::new(move |args: Vec<HostValue>, _| {
                        let Some(source) = args.first().and_then(HostValue::as_host_string) else {
                            return HostValue::Bool(false);
                        };
                        let Some(command) = parse_command(&source.to_string_lossy(), &reg) else {
                            return HostValue::Bool(false);
                        };
                        let Ok(mut queue) = cmds.lock() else {
                            return HostValue::Bool(false);
                        };
                        if queue.len() >= MAX_QUEUED_COMMANDS {
                            return HostValue::Bool(false);
                        }
                        queue.push_back(command);
                        HostValue::Bool(true)
                    }),
                ),
                (
                    "__nativeEncodePcm",
                    HostFunction::new(|args: Vec<HostValue>, _| encode_pcm_base64(args)),
                ),
            ]
        })
}

/// Bundle source wrapped into a session whose top level returns the call
/// surface. `var ManifoldProject = ...` binds in the session's own scope.
fn session_source(bundle: &str) -> String {
    format!(
        r#"{bundle}
;
const __manifoldResolvers = new Map();
let __manifoldCommandId = 0;
let __manifoldReply = null;

function __manifoldSubmit(command) {{
  const id = ++__manifoldCommandId;
  return new Promise((resolve, reject) => {{
    if (!__nativeEnqueue(JSON.stringify({{ id, ...command }}))) {{
      reject(new Error('Native host command queue rejected the request'));
      return;
    }}
    __manifoldResolvers.set(id, resolve);
  }});
}}

const __manifoldHost = Object.freeze({{
  setParameter: edit => __manifoldSubmit({{
    kind: 'parameter',
    nodeId: edit.nodeId,
    parameterId: edit.id,
    value: edit.value,
  }}),
  setParameterBatch: edits => __manifoldSubmit({{ kind: 'parameterBatch', edits }}),
  sendEvent: async event => {{
    const accepted = await __manifoldSubmit({{ ...event, kind: 'event', eventKind: event.kind }});
    if (!accepted) throw new Error('Native host rejected the event');
    return true;
  }},
  setRoute: route => __manifoldSubmit({{
    kind: 'route',
    to: route.to,
    inputPort: route.inputPort,
    from: route.from ?? 0,
    outputPort: route.outputPort ?? 0,
  }}),
  replaceGraph: project => __manifoldSubmit({{ kind: 'replaceGraph', project }}),
  updateMetadata: project => __manifoldSubmit({{ kind: 'metadata', project }}),
  encodePcmBase64: samples => __nativeEncodePcm(samples),
}});

let __manifoldProject = null;

return {{
  // The saved document arrives as an argument rather than a program binding:
  // bindings stay reachable for the session's life, pinning the whole saved
  // JSON (multi-MiB with embedded assets) in the heap cap and every snapshot.
  start(savedJson) {{
    __manifoldProject = savedJson !== null
      ? ManifoldProject.restoreProject(__manifoldHost, JSON.parse(savedJson))
      : ManifoldProject.createProject(__manifoldHost);
    return null;
  }},
  toProject() {{
    return JSON.stringify(__manifoldProject.toProject());
  }},
  presentation() {{
    return JSON.stringify(__manifoldProject.presentation());
  }},
  async beginCall(method, argsJson) {{
    __manifoldReply = null;
    const args = JSON.parse(argsJson);
    let settled = false;
    Promise.resolve()
      .then(() => __manifoldProject[method](...args))
      .then(
        project => {{ __manifoldReply = {{ ok: true, project }}; settled = true; }},
        error => {{ __manifoldReply = {{ ok: false, message: String(error) }}; settled = true; }},
      );
    for (let i = 0; i < 64 && !settled && __manifoldResolvers.size === 0; i++) {{
      await Promise.resolve();
    }}
    return JSON.stringify(__manifoldReply);
  }},
  async acknowledge(id, accepted) {{
    const resolve = __manifoldResolvers.get(id);
    if (!resolve) throw new Error('Unknown native host command');
    __manifoldResolvers.delete(id);
    resolve(accepted);
    for (let i = 0; i < 64 && __manifoldReply === null && __manifoldResolvers.size === 0; i++) {{
      await Promise.resolve();
    }}
    return JSON.stringify(__manifoldReply);
  }},
}};
"#
    )
}

/// A controller bundle parsed and compiled to PsychoScript bytecode once.
/// Cheap to clone and `Send + Sync`: every plug-in instance of the same bundle
/// can start from it without running the Oxc parser or the compiler again.
#[derive(Clone)]
pub struct CompiledBundle {
    compiled: Compiled,
    digest: [u8; 32],
}

impl CompiledBundle {
    /// Compile `bundle` (JavaScript or erasable TypeScript).
    pub fn compile(bundle: &str) -> Result<Self, ScriptError> {
        let source = session_source(bundle);
        // Compilation is pure; limits only bound the source size.
        let compiled = Runtime::make()
            .limits(limits())
            .compile_with(&source, &CompileOptions::new().typescript(true))
            .map_err(|diag| map_diagnostic(&diag))?;
        Ok(Self {
            compiled,
            digest: bundle_digest(bundle),
        })
    }

    /// SHA-256 of the bundle text this was compiled from.
    pub fn digest(&self) -> [u8; 32] {
        self.digest
    }
}

/// Process-wide compile cache keyed by bundle digest, so CLAP/VST3/worker hosts
/// that load the same bundle again (another plug-in instance, a reopened
/// project) reuse its bytecode without any host-side wiring.
static COMPILE_CACHE: Mutex<Vec<CompiledBundle>> = Mutex::new(Vec::new());

fn cached_compile(bundle: &str) -> Result<CompiledBundle, ScriptError> {
    let digest = bundle_digest(bundle);
    if let Ok(mut cache) = COMPILE_CACHE.lock()
        && let Some(index) = cache.iter().position(|entry| entry.digest == digest)
    {
        let entry = cache.remove(index);
        cache.insert(0, entry.clone());
        return Ok(entry);
    }
    let compiled = CompiledBundle::compile(bundle)?;
    if let Ok(mut cache) = COMPILE_CACHE.lock() {
        cache.insert(0, compiled.clone());
        cache.truncate(COMPILE_CACHE_ENTRIES);
    }
    Ok(compiled)
}

pub(crate) struct PsychoscriptEngine {
    session: RefCell<Session>,
    commands: Arc<Mutex<VecDeque<HostCommand>>>,
    pending: Cell<bool>,
    poisoned: Cell<bool>,
    awaiting: Cell<Option<u64>>,
    initial_project: Vec<u8>,
    registry: Arc<NodeRegistry>,
    digest: [u8; 32],
}

impl PsychoscriptEngine {
    /// Load from source through the process compile cache.
    pub(crate) fn load(
        bundle: &str,
        saved: Option<&[u8]>,
        registry: Arc<NodeRegistry>,
    ) -> Result<Self, ScriptError> {
        Self::load_compiled(&cached_compile(bundle)?, saved, registry)
    }

    /// Start a controller from already compiled bytecode.
    pub(crate) fn load_compiled(
        bundle: &CompiledBundle,
        saved: Option<&[u8]>,
        registry: Arc<NodeRegistry>,
    ) -> Result<Self, ScriptError> {
        let saved_json = match saved {
            Some(bytes) => {
                NativeProject::parse_with_registry(bytes, &registry)
                    .map_err(|error| ScriptError::InvalidProject(format!("{error:?}")))?;
                let text = std::str::from_utf8(bytes)
                    .map_err(|error| ScriptError::InvalidProject(error.to_string()))?;
                Data::from_json(&json!(text))
            }
            None => Data::Null,
        };

        let commands = Arc::new(Mutex::new(VecDeque::<HostCommand>::new()));
        let runtime = runtime(&commands, &registry);
        let options = ProgramOptions::new().typescript(true);

        let (mut session, start_outcome) = runtime.session(&bundle.compiled, &options);
        if let Err(diag) = start_outcome.result {
            return Err(map_diagnostic(&diag));
        }
        if let Err(diag) = session.call("start", &[saved_json]).result {
            return Err(map_diagnostic(&diag));
        }
        Self::adopt(session, commands, registry, bundle.digest)
    }

    /// Continue a live controller saved by [`ScriptEngine::save_session_state`],
    /// validating that BOTH the caller-supplied `expected_build_fingerprint`
    /// AND the session header match the running build's
    /// [`session_build_fingerprint`]. Foreign builds are always refused before
    /// VM deserialization.
    pub(crate) fn restore_session_with_fingerprint(
        bundle: &str,
        state: &[u8],
        expected_build_fingerprint: [u8; 32],
        registry: Arc<NodeRegistry>,
    ) -> Result<Self, ScriptError> {
        Self::restore_session_against(
            bundle,
            state,
            expected_build_fingerprint,
            session_build_fingerprint(),
            crate::session_build_identity_verified(),
            registry,
        )
    }

    pub(crate) fn restore_session_with_host_identity(
        bundle: &str,
        state: &[u8],
        host_build_identity: [u8; 32],
        registry: Arc<NodeRegistry>,
    ) -> Result<Self, ScriptError> {
        let bound_fp = crate::session_build_fingerprint_with_host_identity(host_build_identity)?;
        Self::restore_session_against(bundle, state, bound_fp, bound_fp, true, registry)
    }

    pub(crate) fn restore_session_against(
        bundle: &str,
        state: &[u8],
        expected_build_fingerprint: [u8; 32],
        running_build: [u8; 32],
        identity_verified: bool,
        registry: Arc<NodeRegistry>,
    ) -> Result<Self, ScriptError> {
        let refused = |why: &str| ScriptError::InvalidSession(why.into());
        if !identity_verified {
            return Err(refused(
                "persistent session resume refused: linked psychoscript VM identity is unverified for this external build; supply an explicit verified host build identity via load_with_session_state_with_host_identity",
            ));
        }
        if expected_build_fingerprint != running_build {
            return Err(refused(
                "expected build fingerprint does not match the running build",
            ));
        }
        let bundle_end = SESSION_MAGIC.len() + 32;
        let header = bundle_end + 32;
        if state.len() <= header || &state[..SESSION_MAGIC.len()] != SESSION_MAGIC {
            return Err(refused("not a saved Manifold controller session"));
        }
        let digest = bundle_digest(bundle);
        if state[SESSION_MAGIC.len()..bundle_end] != digest {
            return Err(refused("saved session belongs to a different bundle"));
        }
        if state[bundle_end..header] != running_build {
            return Err(refused("saved session belongs to a different build"));
        }
        let snapshot = psychoscript::from_bytes(&state[header..])
            .map_err(|error| ScriptError::InvalidSession(error.to_string()))?;
        let commands = Arc::new(Mutex::new(VecDeque::<HostCommand>::new()));
        let runtime = runtime(&commands, &registry);
        // psychoscript validates the snapshot's hash but documents that a forged
        // one may still panic in safe Rust; contain that at the host boundary.
        let session = catch_unwind(AssertUnwindSafe(|| runtime.restore_session(&snapshot)))
            .map_err(|_| refused("saved session is corrupt"))?
            .map_err(|error| ScriptError::InvalidSession(error.to_string()))?;
        Self::adopt(session, commands, registry, digest)
    }

    fn adopt(
        mut session: Session,
        commands: Arc<Mutex<VecDeque<HostCommand>>>,
        registry: Arc<NodeRegistry>,
        digest: [u8; 32],
    ) -> Result<Self, ScriptError> {
        let initial_json = outcome_string(session.call("toProject", &[]))?;
        NativeProject::parse_with_registry(initial_json.as_bytes(), &registry)
            .map_err(|error| ScriptError::InvalidProject(format!("{error:?}")))?;

        let has_pending = commands.lock().map(|q| !q.is_empty()).unwrap_or(false);
        if has_pending {
            return Err(ScriptError::InvalidProject(
                "project controller submitted a host command during construction".into(),
            ));
        }

        Ok(Self {
            session: RefCell::new(session),
            commands,
            pending: Cell::new(false),
            poisoned: Cell::new(false),
            awaiting: Cell::new(None),
            initial_project: initial_json.into_bytes(),
            registry,
            digest,
        })
    }

    fn parse_reply(&self, reply_json: &str) -> Result<Option<Vec<u8>>, ScriptError> {
        let reply: Value = serde_json::from_str(reply_json)
            .map_err(|error| ScriptError::JavaScript(error.to_string()))?;
        if reply.is_null() {
            return Ok(None);
        }
        self.pending.set(false);
        if reply["ok"] != true {
            return Err(ScriptError::Rejected(
                reply["message"].as_str().unwrap_or("rejected").into(),
            ));
        }
        let project = serde_json::to_vec(&reply["project"])
            .map_err(|error| ScriptError::JavaScript(error.to_string()))?;
        NativeProject::parse_with_registry(&project, &self.registry)
            .map_err(|error| ScriptError::InvalidProject(format!("{error:?}")))?;
        Ok(Some(project))
    }

    fn call_and_reply(&self, name: &str, args: &[Data]) -> Result<Option<Vec<u8>>, ScriptError> {
        let outcome = self.session.borrow_mut().call(name, args);
        let reply_json = match outcome_string(outcome) {
            Ok(s) => s,
            Err(err) => {
                self.poisoned.set(true);
                self.pending.set(false);
                return Err(err);
            }
        };
        self.parse_reply(&reply_json).inspect_err(|error| {
            if !matches!(error, ScriptError::Rejected(_)) {
                self.poisoned.set(true);
            }
        })
    }
}

impl ScriptEngine for PsychoscriptEngine {
    fn initial_project(&self) -> &[u8] {
        &self.initial_project
    }

    fn registry(&self) -> &Arc<NodeRegistry> {
        &self.registry
    }

    fn presentation(&self) -> Result<Value, ScriptError> {
        let source = outcome_string(self.session.borrow_mut().call("presentation", &[]))?;
        serde_json::from_str(&source).map_err(|error| ScriptError::JavaScript(error.to_string()))
    }

    fn snapshot_project(&self) -> Result<Vec<u8>, ScriptError> {
        if self.poisoned.get() {
            return Err(ScriptError::Poisoned);
        }
        let outcome = self.session.borrow_mut().call("toProject", &[]);
        let source = match outcome_string(outcome) {
            Ok(s) => s,
            Err(err) => {
                self.poisoned.set(true);
                return Err(err);
            }
        };
        let document = source.into_bytes();
        NativeProject::parse_with_registry(&document, &self.registry)
            .map_err(|error| ScriptError::InvalidProject(format!("{error:?}")))?;
        Ok(document)
    }

    fn begin_call(
        &self,
        method: &str,
        arguments: &[Value],
    ) -> Result<Option<Vec<u8>>, ScriptError> {
        if self.poisoned.get() {
            return Err(ScriptError::Poisoned);
        }
        if self.pending.get() {
            return Err(ScriptError::Pending);
        }
        let args_json = serde_json::to_string(arguments)
            .map_err(|error| ScriptError::JavaScript(error.to_string()))?;
        self.pending.set(true);
        self.call_and_reply(
            "beginCall",
            &[
                Data::from_json(&json!(method)),
                Data::from_json(&json!(args_json)),
            ],
        )
    }

    fn take_command(&self) -> Option<HostCommand> {
        if self.poisoned.get() || self.awaiting.get().is_some() {
            return None;
        }
        let command = self.commands.lock().ok()?.pop_front()?;
        self.awaiting.set(Some(command.id));
        Some(command)
    }

    fn acknowledge(&self, id: u64, accepted: bool) -> Result<Option<Vec<u8>>, ScriptError> {
        if self.poisoned.get() {
            return Err(ScriptError::Poisoned);
        }
        if self.awaiting.get() != Some(id) {
            return Err(ScriptError::WrongAcknowledgement);
        }
        self.awaiting.set(None);
        self.call_and_reply(
            "acknowledge",
            &[Data::from_json(&json!(id)), Data::Bool(accepted)],
        )
    }

    /// Save the live controller between calls. Refused while a call is still
    /// waiting on the audio host or when the linked VM build identity is
    /// unverified (external consumers must use
    /// `ProjectJsRuntime::save_session_state_with_host_identity`).
    fn save_session_state(&self) -> Result<Option<Vec<u8>>, ScriptError> {
        if !crate::session_build_identity_verified() {
            return Err(ScriptError::InvalidSession(
                "persistent session save refused: linked psychoscript VM identity is unverified for this external build; supply an explicit verified host build identity via save_session_state_with_host_identity".into(),
            ));
        }
        self.save_session_state_with_fingerprint(session_build_fingerprint())
    }

    fn save_session_state_with_fingerprint(
        &self,
        build_fp: [u8; 32],
    ) -> Result<Option<Vec<u8>>, ScriptError> {
        if self.poisoned.get() {
            return Err(ScriptError::Poisoned);
        }
        let queued = self.commands.lock().map(|q| !q.is_empty()).unwrap_or(true);
        if self.pending.get() || self.awaiting.get().is_some() || queued {
            return Err(ScriptError::Pending);
        }
        let snapshot = self
            .session
            .borrow()
            .save()
            .map_err(|error| ScriptError::InvalidSession(error.to_string()))?;
        let body = psychoscript::to_bytes(&snapshot);
        let mut state = Vec::with_capacity(SESSION_MAGIC.len() + 32 + 32 + body.len());
        state.extend_from_slice(SESSION_MAGIC);
        state.extend_from_slice(&self.digest);
        state.extend_from_slice(&build_fp);
        state.extend_from_slice(&body);
        Ok(Some(state))
    }
}
