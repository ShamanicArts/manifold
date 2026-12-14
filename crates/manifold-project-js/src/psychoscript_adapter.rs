//! Pure-Rust PsychoScript (`psychoscript`) adapter for [`crate::engine::ScriptEngine`].
//!
//! Runs bundled `ManifoldProject` controllers inside a confined, zero-C,
//! zero-ambient-I/O bytecode VM (`psychoscript::Session`). Persistent JS state
//! stays in the session closure across calls and commands pause cleanly on
//! unresolved host promises until the audio host acknowledges each step.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use manifold_core::custom_node::NodeRegistry;
use manifold_native::project::NativeProject;
use psychoscript::{
    Data, Diagnostic, DiagnosticKind, HostFunction, HostValue, Limits, ProgramOptions, Runtime,
    Session,
};
use serde_json::{Value, json};

use crate::engine::ScriptEngine;
use crate::{HostCommand, ScriptError, parse_command};

fn map_diagnostic(diag: &Diagnostic) -> ScriptError {
    match diag.kind {
        DiagnosticKind::TimeoutExceeded | DiagnosticKind::SliceExceeded => ScriptError::Timeout,
        _ => ScriptError::JavaScript(format!("{:?}: {}", diag.kind, diag.message)),
    }
}

fn outcome_string(outcome: psychoscript::Outcome) -> Result<String, ScriptError> {
    match outcome.result {
        Ok(Data::String(text)) => Ok(text.to_string_lossy().into_owned()),
        Ok(other) => Ok(other.to_json().to_string()),
        Err(diag) => Err(map_diagnostic(&diag)),
    }
}

pub(crate) struct PsychoscriptEngine {
    session: RefCell<Session>,
    commands: Arc<Mutex<VecDeque<HostCommand>>>,
    pending: Cell<bool>,
    poisoned: Cell<bool>,
    awaiting: Cell<Option<u64>>,
    initial_project: Vec<u8>,
    registry: Arc<NodeRegistry>,
}

impl PsychoscriptEngine {
    pub(crate) fn load(
        bundle: &str,
        saved: Option<&[u8]>,
        registry: Arc<NodeRegistry>,
    ) -> Result<Self, ScriptError> {
        let saved_source = if let Some(bytes) = saved {
            NativeProject::parse_with_registry(bytes, &registry)
                .map_err(|error| ScriptError::InvalidProject(format!("{error:?}")))?;
            Some(
                std::str::from_utf8(bytes)
                    .map_err(|error| ScriptError::InvalidProject(error.to_string()))?
                    .to_owned(),
            )
        } else {
            None
        };

        let commands = Arc::new(Mutex::new(VecDeque::<HostCommand>::new()));
        let callback_commands = Arc::clone(&commands);
        let callback_registry = Arc::clone(&registry);

        let runtime = Runtime::make()
            .offload(false)
            .limits(Limits {
                timeout_ms: Some(2_000),
                max_source_bytes: Some(16 * 1024 * 1024),
                max_output_bytes: Some(32 * 1024 * 1024),
                max_result_bytes: Some(32 * 1024 * 1024),
                max_value_depth: Some(64),
                ..Default::default()
            })
            .globals(move |_run| {
                let cmds = Arc::clone(&callback_commands);
                let reg = Arc::clone(&callback_registry);
                [(
                    "__nativeEnqueue",
                    HostFunction::new(move |args: Vec<HostValue>, _| {
                        let Some(source) = args.first().and_then(|v| match v {
                            HostValue::String(s) => Some(s.to_string_lossy().into_owned()),
                            _ => None,
                        }) else {
                            return HostValue::Bool(false);
                        };
                        let Some(command) = parse_command(&source, &reg) else {
                            return HostValue::Bool(false);
                        };
                        let Ok(mut queue) = cmds.lock() else {
                            return HostValue::Bool(false);
                        };
                        if queue.len() >= 16 {
                            return HostValue::Bool(false);
                        }
                        queue.push_back(command);
                        HostValue::Bool(true)
                    }),
                )]
            });

        // Wrap the bundle inside the session's top-level scope so `var ManifoldProject = ...`
        // binds cleanly without requiring `globalThis`, then return the session call surface.
        let session_source = format!(
            r#"{bundle}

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
}});

const __manifoldProject = __manifoldSavedDocument !== null
  ? ManifoldProject.restoreProject(__manifoldHost, JSON.parse(__manifoldSavedDocument))
  : ManifoldProject.createProject(__manifoldHost);

return {{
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
        );

        let saved_binding = match saved_source {
            Some(src) => Data::from_json(&json!(src)),
            None => Data::Null,
        };
        let options = ProgramOptions::new().bindings([("__manifoldSavedDocument", saved_binding)]);

        let (mut session, start_outcome) = runtime.session(session_source.as_str(), &options);
        if let Err(diag) = start_outcome.result {
            return Err(map_diagnostic(&diag));
        }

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
        let outcome = self.session.borrow_mut().call(
            "beginCall",
            &[
                Data::from_json(&json!(method)),
                Data::from_json(&json!(args_json)),
            ],
        );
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
        let outcome = self.session.borrow_mut().call(
            "acknowledge",
            &[Data::from_json(&json!(id)), Data::Bool(accepted)],
        );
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
