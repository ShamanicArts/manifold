//! QuickJS (`rquickjs`) adapter for [`crate::engine::ScriptEngine`].

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use manifold_core::custom_node::NodeRegistry;
use manifold_native::project::NativeProject;
use rquickjs::{Context, Ctx, Runtime, prelude::Func};
use serde_json::Value;

use crate::engine::{ScriptEngine, is_authoring_request};
use crate::{HostCommand, ScriptError, parse_command};

fn js_error(ctx: &Ctx<'_>, error: rquickjs::Error) -> ScriptError {
    if error.is_exception() {
        let exception = ctx.catch();
        let message = exception
            .as_object()
            .and_then(|object| object.get::<_, String>("stack").ok())
            .or_else(|| {
                exception
                    .as_string()
                    .and_then(|value| value.to_string().ok())
            })
            .unwrap_or_else(|| format!("{exception:?}"));
        ScriptError::JavaScript(message)
    } else {
        ScriptError::JavaScript(error.to_string())
    }
}

pub(crate) struct QuickJsEngine {
    // Keep the QuickJS runtime alive for the lifetime of `context`.
    #[allow(dead_code)]
    runtime: Runtime,
    context: Context,
    deadline: Rc<Cell<Option<Instant>>>,
    commands: Rc<RefCell<VecDeque<HostCommand>>>,
    pending: Cell<bool>,
    poisoned: Cell<bool>,
    awaiting: Cell<Option<u64>>,
    initial_project: Vec<u8>,
    registry: Arc<NodeRegistry>,
}

impl QuickJsEngine {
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
                    .map_err(|error| ScriptError::InvalidProject(error.to_string()))?,
            )
        } else {
            None
        };
        let runtime = Runtime::new().map_err(|error| ScriptError::JavaScript(error.to_string()))?;
        runtime.set_max_stack_size(1024 * 1024);
        let deadline = Rc::new(Cell::new(None::<Instant>));
        let interrupt_deadline = Rc::clone(&deadline);
        runtime.set_interrupt_handler(Some(Box::new(move || {
            interrupt_deadline
                .get()
                .is_some_and(|instant| Instant::now() >= instant)
        })));
        let context =
            Context::full(&runtime).map_err(|error| ScriptError::JavaScript(error.to_string()))?;
        let commands = Rc::new(RefCell::new(VecDeque::new()));
        let callback_commands = Rc::clone(&commands);
        let callback_registry = Arc::clone(&registry);
        deadline.set(Some(Instant::now() + Duration::from_secs(2)));
        let initial_project = context.with(|ctx| {
            ctx.globals()
                .set(
                    "__nativeEnqueue",
                    Func::new(move |source: String| {
                        let Some(command) = parse_command(&source, &callback_registry) else {
                            return false;
                        };
                        let mut queue = callback_commands.borrow_mut();
                        if queue.len() >= 16 {
                            return false;
                        }
                        queue.push_back(command);
                        true
                    }),
                )
                .map_err(|error| js_error(&ctx, error))?;
            ctx.eval::<(), _>(
                r#"
                globalThis.structuredClone ??= function clone(value) {
                  if (value === null || typeof value !== 'object') return value;
                  if (ArrayBuffer.isView(value)) return new value.constructor(value);
                  if (value instanceof ArrayBuffer) return value.slice(0);
                  if (Array.isArray(value)) return value.map(clone);
                  return Object.fromEntries(Object.entries(value).map(([key, item]) => [key, clone(item)]));
                };
            "#,
            )
            .map_err(|error| js_error(&ctx, error))?;
            ctx.eval::<(), _>(bundle)
                .map_err(|error| js_error(&ctx, error))?;
            ctx.eval::<(), _>(
                r#"
                // QuickJS's wide-string -> UTF-8 conversion reserves a worst-case
                // buffer for the whole string. Embedded artwork makes that spike
                // exceed the bounded heap even though the live document fits.
                // ASCII JSON is lossless, including surrogate pairs, and avoids
                // that second wide-string conversion allocation at the host seam.
                function __manifoldJSON(value) {
                  return JSON.stringify(value).replace(/[\u007f-\uffff]/g,
                    character => '\\u' + character.charCodeAt(0).toString(16).padStart(4, '0'));
                }
                // Portable twin of PsychoScript's zero-copy host encoder: the
                // same `pcmF32Base64` text, computed in JS on this engine.
                function __manifoldEncodePcm(samples) {
                  let floats;
                  if (samples instanceof Float32Array) {
                    floats = samples;
                  } else if (Array.isArray(samples)) {
                    if (!samples.every(value => typeof value === 'number')) {
                      throw new TypeError('encodePcmBase64: expected numbers');
                    }
                    floats = Float32Array.from(samples);
                  } else {
                    throw new TypeError('encodePcmBase64: expected a Float32Array or an array of numbers');
                  }
                  if (!floats.every(Number.isFinite)) {
                    throw new TypeError('encodePcmBase64: samples must be finite');
                  }
                  const bytes = new Uint8Array(floats.buffer, floats.byteOffset, floats.byteLength);
                  const alphabet = 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/';
                  const parts = [];
                  let line = '';
                  let index = 0;
                  for (; index + 2 < bytes.length; index += 3) {
                    const triple = (bytes[index] << 16) | (bytes[index + 1] << 8) | bytes[index + 2];
                    line += alphabet[triple >> 18] + alphabet[(triple >> 12) & 63]
                      + alphabet[(triple >> 6) & 63] + alphabet[triple & 63];
                    if (line.length >= 8192) {
                      parts.push(line);
                      line = '';
                    }
                  }
                  const rest = bytes.length - index;
                  if (rest > 0) {
                    const triple = (bytes[index] << 16) | (rest > 1 ? bytes[index + 1] << 8 : 0);
                    line += alphabet[triple >> 18] + alphabet[(triple >> 12) & 63]
                      + (rest > 1 ? alphabet[(triple >> 6) & 63] : '=') + '=';
                  }
                  parts.push(line);
                  return parts.join('');
                }
                const __manifoldResolvers = new Map();
                let __manifoldCommandId = 0;
                function __manifoldSubmit(command) {
                  const id = ++__manifoldCommandId;
                  return new Promise((resolve, reject) => {
                    if (!__nativeEnqueue(__manifoldJSON({ id, ...command }))) {
                      reject(new Error('Native host command queue rejected the request'));
                      return;
                    }
                    __manifoldResolvers.set(id, resolve);
                  });
                }
                globalThis.__manifoldAcknowledge = (id, accepted) => {
                  const resolve = __manifoldResolvers.get(id);
                  if (!resolve) throw new Error('Unknown native host command');
                  __manifoldResolvers.delete(id);
                  resolve(accepted);
                };
                globalThis.__manifoldHost = Object.freeze({
                  setParameter: edit => __manifoldSubmit({kind: 'parameter',
                    nodeId: edit.nodeId, parameterId: edit.id, value: edit.value}),
                  setParameterBatch: edits => __manifoldSubmit({kind: 'parameterBatch', edits}),
                  sendEvent: async event => {
                    const accepted = await __manifoldSubmit({ ...event, kind: 'event', eventKind: event.kind });
                    if (!accepted) throw new Error('Native host rejected the event');
                    return true;
                  },
                  setRoute: route => __manifoldSubmit({kind: 'route', to: route.to,
                    inputPort: route.inputPort, from: route.from ?? 0,
                    outputPort: route.outputPort ?? 0}),
                  replaceGraph: project => __manifoldSubmit({kind: 'replaceGraph', project}),
                  updateMetadata: project => __manifoldSubmit({kind: 'metadata', project}),
                  encodePcmBase64: __manifoldEncodePcm,
                });
            "#,
            )
            .map_err(|error| js_error(&ctx, error))?;
            if let Some(source) = saved_source {
                ctx.globals()
                    .set("__manifoldSavedDocument", source)
                    .map_err(|error| js_error(&ctx, error))?;
                ctx.eval::<(), _>(
                    r#"
                    (() => {
                      const saved = JSON.parse(__manifoldSavedDocument);
                      delete globalThis.__manifoldSavedDocument;
                      globalThis.__manifoldProject = ManifoldProject.restoreProject(__manifoldHost, saved);
                    })();
                "#,
                )
                .map_err(|error| js_error(&ctx, error))?;
            } else {
                ctx.eval::<(), _>(
                    "globalThis.__manifoldProject = ManifoldProject.createProject(__manifoldHost)",
                )
                .map_err(|error| js_error(&ctx, error))?;
            }
            let source: String = ctx
                .eval("__manifoldJSON(__manifoldProject.toProject())")
                .map_err(|error| js_error(&ctx, error))?;
            NativeProject::parse_with_registry(source.as_bytes(), &registry)
                .map_err(|error| ScriptError::InvalidProject(format!("{error:?}")))?;
            Ok::<_, ScriptError>(source.into_bytes())
        });
        let timed_out = deadline
            .get()
            .is_some_and(|instant| Instant::now() >= instant);
        deadline.set(None);
        if timed_out {
            return Err(ScriptError::Timeout);
        }
        let initial_project = initial_project?;
        if !commands.borrow().is_empty() {
            return Err(ScriptError::InvalidProject(
                "project controller submitted a host command during construction".into(),
            ));
        }
        Ok(Self {
            runtime,
            context,
            deadline,
            commands,
            pending: Cell::new(false),
            poisoned: Cell::new(false),
            awaiting: Cell::new(None),
            initial_project,
            registry,
        })
    }

    fn drain_jobs(&self) -> Result<(), ScriptError> {
        self.context.with(|ctx| {
            ctx.drain_jobs()
                .map_err(|error| ScriptError::JavaScript(format!("{error:?}")))
        })
    }

    fn read_reply(&self) -> Result<Option<Vec<u8>>, ScriptError> {
        self.context.with(|ctx| {
            let source: String = ctx
                .eval("__manifoldJSON(__manifoldReply)")
                .map_err(|error| js_error(&ctx, error))?;
            let reply: Value = serde_json::from_str(&source)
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
        })
    }
}

impl ScriptEngine for QuickJsEngine {
    fn initial_project(&self) -> &[u8] {
        &self.initial_project
    }

    fn registry(&self) -> &Arc<NodeRegistry> {
        &self.registry
    }

    fn presentation(&self) -> Result<Value, ScriptError> {
        self.deadline
            .set(Some(Instant::now() + Duration::from_secs(2)));
        let result = self.context.with(|ctx| {
            let source: String = ctx
                .eval("__manifoldJSON(__manifoldProject.presentation())")
                .map_err(|error| js_error(&ctx, error))?;
            serde_json::from_str(&source)
                .map_err(|error| ScriptError::JavaScript(error.to_string()))
        });
        self.deadline.set(None);
        result
    }

    fn snapshot_project(&self) -> Result<Vec<u8>, ScriptError> {
        if self.poisoned.get() {
            return Err(ScriptError::Poisoned);
        }
        self.deadline
            .set(Some(Instant::now() + Duration::from_millis(250)));
        let result = self.context.with(|ctx| {
            ctx.eval::<String, _>("__manifoldJSON(__manifoldProject.toProject())")
                .map_err(|error| js_error(&ctx, error))
        });
        let timed_out = self
            .deadline
            .get()
            .is_some_and(|instant| Instant::now() >= instant);
        self.deadline.set(None);
        if timed_out {
            self.poisoned.set(true);
            return Err(ScriptError::Timeout);
        }
        let document = result?.into_bytes();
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
        let call_budget = if is_authoring_request(method, arguments) {
            Duration::from_secs(2)
        } else {
            Duration::from_millis(250)
        };
        let method = serde_json::to_string(method)
            .map_err(|error| ScriptError::JavaScript(error.to_string()))?;
        let arguments = serde_json::to_string(arguments)
            .map_err(|error| ScriptError::JavaScript(error.to_string()))?;
        self.pending.set(true);
        self.deadline.set(Some(Instant::now() + call_budget));
        let submitted = self.context.with(|ctx| {
            ctx.eval::<(), _>(format!(
                r#"
                globalThis.__manifoldReply = null;
                Promise.resolve().then(() => __manifoldProject[{method}](...{arguments})).then(
                  project => {{ globalThis.__manifoldReply = {{ ok: true, project }}; }},
                  error => {{ globalThis.__manifoldReply = {{ ok: false, message: String(error) }}; }});
            "#
            ))
            .map_err(|error| js_error(&ctx, error))
        });
        let executed = if submitted.is_ok() {
            self.drain_jobs()
        } else {
            Ok(())
        };
        let timed_out = self
            .deadline
            .get()
            .is_some_and(|instant| Instant::now() >= instant);
        self.deadline.set(None);
        if timed_out {
            self.poisoned.set(true);
            self.pending.set(false);
            return Err(ScriptError::Timeout);
        }
        if let Err(error) = submitted.and(executed) {
            self.poisoned.set(true);
            self.pending.set(false);
            return Err(error);
        }
        self.read_reply().inspect_err(|error| {
            if !matches!(error, ScriptError::Rejected(_)) {
                self.poisoned.set(true);
            }
        })
    }

    fn take_command(&self) -> Option<HostCommand> {
        if self.poisoned.get() {
            return None;
        }
        if self.awaiting.get().is_some() {
            return None;
        }
        let command = self.commands.borrow_mut().pop_front()?;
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
        self.deadline
            .set(Some(Instant::now() + Duration::from_millis(250)));
        let applied = self.context.with(|ctx| {
            ctx.globals()
                .get::<_, rquickjs::Function>("__manifoldAcknowledge")
                .and_then(|function| function.call::<_, ()>((id, accepted)))
                .map_err(|error| js_error(&ctx, error))
        });
        let executed = if applied.is_ok() {
            self.drain_jobs()
        } else {
            Ok(())
        };
        let timed_out = self
            .deadline
            .get()
            .is_some_and(|instant| Instant::now() >= instant);
        self.deadline.set(None);
        if timed_out {
            self.poisoned.set(true);
            self.pending.set(false);
            return Err(ScriptError::Timeout);
        }
        if let Err(error) = applied.and(executed) {
            self.poisoned.set(true);
            self.pending.set(false);
            return Err(error);
        }
        self.read_reply().inspect_err(|error| {
            if !matches!(error, ScriptError::Rejected(_)) {
                self.poisoned.set(true);
            }
        })
    }
}
