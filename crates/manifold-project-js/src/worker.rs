//! A dedicated control thread for an authored JS project instance.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use manifold_core::custom_node::NodeRegistry;
use serde_json::Value;

use crate::{HostCommand, ProjectJsRuntime, ScriptError};

enum Request {
    Call(String, Vec<Value>),
    Acknowledge(u64, bool),
    SynchronizeParameters(Vec<u8>),
    Stop,
    Snapshot,
    Presentation(Sender<Result<Value, WorkerError>>),
}

#[derive(Debug)]
pub enum WorkerResult {
    Project(Vec<u8>),
    Command(HostCommand),
}

#[derive(Debug)]
pub enum WorkerError {
    Script(ScriptError),
    Stopped,
    Timeout,
    MissingCommand,
    StateMismatch,
}

// Exceeds PsychoScript's 2 s per-call CPU budget so normal budgeted scripts
// always finish and join cleanly before a host can unload the plugin library.
const WORKER_SHUTDOWN_TIMEOUT: Duration = Duration::from_millis(2_500);

type CompletionSignal = Arc<(Mutex<bool>, Condvar)>;

struct CompletionGuard(CompletionSignal);

impl Drop for CompletionGuard {
    fn drop(&mut self) {
        if let Ok(mut completed) = self.0.0.lock() {
            *completed = true;
            self.0.1.notify_all();
        }
    }
}

fn wait_for_completion(signal: &CompletionSignal, timeout: Duration) -> bool {
    let deadline = Instant::now() + timeout;
    let (completed, condvar) = &**signal;
    let Ok(mut guard) = completed.lock() else {
        return false;
    };
    loop {
        if *guard {
            return true;
        }
        let Some(remaining) = deadline.checked_duration_since(Instant::now()) else {
            return false;
        };
        let Ok((next, _)) = condvar.wait_timeout(guard, remaining) else {
            return false;
        };
        guard = next;
    }
}

pub struct ProjectScriptWorker {
    requests: Option<Sender<Request>>,
    replies: Receiver<Result<WorkerResult, WorkerError>>,
    thread: Option<JoinHandle<()>>,
    completed: CompletionSignal,
    cancelled: Arc<AtomicBool>,
    shutdown_timeout: Duration,
}

fn project_or_command(
    script: &ProjectJsRuntime,
    result: Result<Option<Vec<u8>>, ScriptError>,
) -> Result<WorkerResult, WorkerError> {
    match result.map_err(WorkerError::Script)? {
        Some(project) => Ok(WorkerResult::Project(project)),
        None => script
            .take_command()
            .map(WorkerResult::Command)
            .ok_or(WorkerError::MissingCommand),
    }
}

fn same_json(left: &Value, right: &Value) -> bool {
    match (left, right) {
        (Value::Number(a), Value::Number(b)) => a.as_f64() == b.as_f64(),
        (Value::Array(a), Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(left, right)| same_json(left, right))
        }
        (Value::Object(a), Value::Object(b)) => {
            a.len() == b.len()
                && a.iter().all(|(key, value)| {
                    b.get(key).is_some_and(|other| {
                        if key == "connections" {
                            match (value.as_array(), other.as_array()) {
                                (Some(left), Some(right)) => same_unordered_json(left, right),
                                _ => same_json(value, other),
                            }
                        } else {
                            same_json(value, other)
                        }
                    })
                })
        }
        _ => left == right,
    }
}

// Graph edge order changes when a route replaces an existing input. Restore
// preserves the same edges but emits them in canonical graph traversal order.
fn same_unordered_json(left: &[Value], right: &[Value]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    let mut used = vec![false; right.len()];
    left.iter().all(|edge| {
        let Some(index) = right
            .iter()
            .enumerate()
            .find(|(index, other)| !used[*index] && same_json(edge, other))
            .map(|(index, _)| index)
        else {
            return false;
        };
        used[index] = true;
        true
    })
}

pub(crate) fn same_project(left: &[u8], right: &[u8]) -> bool {
    serde_json::from_slice::<Value>(left)
        .ok()
        .zip(serde_json::from_slice::<Value>(right).ok())
        .is_some_and(|(left, right)| same_json(&left, &right))
}

pub(crate) fn synchronize_parameters(
    script: &ProjectJsRuntime,
    current: &[u8],
    published: &[u8],
) -> Result<Vec<u8>, WorkerError> {
    manifold_native::project::NativeProject::parse_with_registry(published, script.registry())
        .map_err(|error| WorkerError::Script(ScriptError::InvalidProject(format!("{error:?}"))))?;
    let mut expected: Value =
        serde_json::from_slice(current).map_err(|_| WorkerError::StateMismatch)?;
    let host: Value = serde_json::from_slice(published).map_err(|_| WorkerError::StateMismatch)?;
    // Parameter synchronization is valid only for the same published topology.
    // A separate raw import must install its own corresponding controller.
    if !same_json(&expected["signal"]["nodes"], &host["signal"]["nodes"])
        || !same_unordered_json(
            expected["signal"]["connections"]
                .as_array()
                .ok_or(WorkerError::StateMismatch)?,
            host["signal"]["connections"]
                .as_array()
                .ok_or(WorkerError::StateMismatch)?,
        )
        || !same_json(&expected["instances"], &host["instances"])
    {
        return Err(WorkerError::StateMismatch);
    }
    let accepted = host["signal"]["initialParameters"]
        .as_array()
        .ok_or(WorkerError::StateMismatch)?;
    let parameters = expected["signal"]["initialParameters"]
        .as_array_mut()
        .ok_or(WorkerError::StateMismatch)?;
    let mut edits = Vec::new();
    for entry in accepted {
        if let Some(target) = parameters
            .iter_mut()
            .find(|target| target["nodeId"] == entry["nodeId"] && target["id"] == entry["id"])
        {
            if !same_json(&target["value"], &entry["value"]) {
                target["value"] = entry["value"].clone();
                edits.push(entry.clone());
            }
        } else {
            parameters.push(entry.clone());
            edits.push(entry.clone());
        }
    }
    if edits.is_empty() {
        return Ok(current.to_vec());
    }
    let expected = serde_json::to_vec(&expected).map_err(|_| WorkerError::StateMismatch)?;
    let result = script
        .begin_call("adoptPublishedParameters", &[Value::Array(edits)])
        .map_err(WorkerError::Script)?;
    let Some(project) = result else {
        return Err(WorkerError::StateMismatch);
    };
    if !same_project(&expected, &project) {
        return Err(WorkerError::StateMismatch);
    }
    Ok(project)
}

impl ProjectScriptWorker {
    pub fn start(bundle: String, saved: Vec<u8>) -> Result<Self, WorkerError> {
        Self::start_with_registry(bundle, saved, Arc::new(NodeRegistry::new()))
    }

    pub fn start_with_registry(
        bundle: String,
        saved: Vec<u8>,
        registry: Arc<NodeRegistry>,
    ) -> Result<Self, WorkerError> {
        let (requests, incoming) = mpsc::channel();
        let (outgoing, replies) = mpsc::channel();
        let completed: CompletionSignal = Arc::new((Mutex::new(false), Condvar::new()));
        let cancelled = Arc::new(AtomicBool::new(false));
        let worker_cancelled = Arc::clone(&cancelled);
        let completion_guard = CompletionGuard(Arc::clone(&completed));
        let thread = thread::spawn(move || {
            let _completion = completion_guard;
            let script =
                ProjectJsRuntime::load_with_project_and_registry(&bundle, Some(&saved), registry);
            let script = match script {
                Ok(script) => script,
                Err(error) => {
                    let _ = outgoing.send(Err(WorkerError::Script(error)));
                    return;
                }
            };
            if worker_cancelled.load(Ordering::Acquire) {
                return;
            }
            if !same_project(script.initial_project(), &saved) {
                let _ = outgoing.send(Err(WorkerError::StateMismatch));
                return;
            }
            if outgoing
                .send(Ok(WorkerResult::Project(script.initial_project().to_vec())))
                .is_err()
            {
                return;
            }
            let mut current = script.initial_project().to_vec();
            let mut faulted = false;
            let mut pending_command: Option<HostCommand> = None;
            while let Ok(request) = incoming.recv() {
                if worker_cancelled.load(Ordering::Acquire) || matches!(request, Request::Stop) {
                    break;
                }
                if faulted {
                    if let Request::Presentation(reply) = request {
                        let _ = reply.send(Err(WorkerError::StateMismatch));
                        continue;
                    }
                    if matches!(request, Request::Stop) {
                        break;
                    }
                    if outgoing.send(Err(WorkerError::StateMismatch)).is_err() {
                        break;
                    }
                    continue;
                }
                let result = match request {
                    Request::Presentation(reply) => {
                        let _ = reply.send(script.presentation().map_err(WorkerError::Script));
                        continue;
                    }
                    Request::Call(method, args) => {
                        let result = project_or_command(&script, script.begin_call(&method, &args));
                        if let Ok(WorkerResult::Project(ref project)) = result {
                            if !same_project(&current, project) {
                                match crate::publication::accepted_bookkeeping(
                                    &current,
                                    project,
                                    script.registry(),
                                ) {
                                    Ok(accepted) => {
                                        current = accepted;
                                        result
                                    }
                                    Err(error) => {
                                        faulted = true;
                                        Err(error)
                                    }
                                }
                            } else {
                                result
                            }
                        } else {
                            result
                        }
                    }
                    Request::SynchronizeParameters(published) => {
                        match synchronize_parameters(&script, &current, &published) {
                            Ok(project) => {
                                current = project.clone();
                                Ok(WorkerResult::Project(project))
                            }
                            Err(error) => {
                                if matches!(error, WorkerError::StateMismatch) {
                                    faulted = true;
                                }
                                Err(error)
                            }
                        }
                    }
                    Request::Acknowledge(id, accepted) => {
                        let result = project_or_command(&script, script.acknowledge(id, accepted));
                        if accepted {
                            let snapshot = script.snapshot_project();
                            let verified =
                                snapshot.map_err(WorkerError::Script).and_then(|snapshot| {
                                    let command = pending_command
                                        .take()
                                        .filter(|command| command.id == id)
                                        .ok_or(WorkerError::MissingCommand)?;
                                    crate::publication::accepted_project(
                                        &current,
                                        &command.kind,
                                        &snapshot,
                                        script.registry(),
                                    )
                                });
                            match verified {
                                Ok(project) => current = project,
                                Err(error) => {
                                    faulted = true;
                                    if outgoing.send(Err(error)).is_err() {
                                        break;
                                    }
                                    continue;
                                }
                            }
                        }
                        result
                    }
                    Request::Snapshot => Ok(WorkerResult::Project(current.clone())),
                    Request::Stop => break,
                };
                if let Ok(WorkerResult::Command(command)) = &result {
                    pending_command = Some(command.clone());
                }
                if outgoing.send(result).is_err() {
                    break;
                }
            }
        });
        let worker = Self {
            requests: Some(requests),
            replies,
            thread: Some(thread),
            completed,
            cancelled,
            shutdown_timeout: WORKER_SHUTDOWN_TIMEOUT,
        };
        match worker.receive() {
            Ok(WorkerResult::Project(_)) => Ok(worker),
            Ok(WorkerResult::Command(_)) => Err(WorkerError::MissingCommand),
            Err(error) => Err(error),
        }
    }

    fn send_request(&self, request: Request) -> Result<(), WorkerError> {
        self.requests
            .as_ref()
            .ok_or(WorkerError::Stopped)?
            .send(request)
            .map_err(|_| WorkerError::Stopped)
    }

    fn receive(&self) -> Result<WorkerResult, WorkerError> {
        self.replies
            .recv_timeout(Duration::from_secs(4))
            .map_err(|error| match error {
                mpsc::RecvTimeoutError::Timeout => WorkerError::Timeout,
                mpsc::RecvTimeoutError::Disconnected => WorkerError::Stopped,
            })?
    }

    pub fn published_project(&self) -> Result<Vec<u8>, WorkerError> {
        self.send_request(Request::Snapshot)?;
        match self.receive()? {
            WorkerResult::Project(project) => Ok(project),
            _ => Err(WorkerError::StateMismatch),
        }
    }

    /// Read the accepted creator view on its existing control worker. This
    /// never creates a second controller or submits an audio command.
    pub fn presentation(&self) -> Result<Value, WorkerError> {
        let (reply, result) = mpsc::channel();
        self.send_request(Request::Presentation(reply))?;
        result
            .recv_timeout(Duration::from_secs(4))
            .map_err(|_| WorkerError::Timeout)?
    }

    pub fn set_path(&self, path: &str, value: f64) -> Result<WorkerResult, WorkerError> {
        if !value.is_finite() {
            return Err(WorkerError::Script(ScriptError::Rejected(
                "non-finite value".into(),
            )));
        }
        self.call("set", vec![Value::from(path), Value::from(value)])
    }

    pub fn call(&self, method: &str, args: Vec<Value>) -> Result<WorkerResult, WorkerError> {
        self.send_request(Request::Call(method.into(), args))?;
        self.receive()
    }

    /// Adopt accepted DSP targets before another authored edit. Runs entirely
    /// on the control worker; retains this controller and its local state.
    pub fn synchronize_parameters(&self, published: &[u8]) -> Result<WorkerResult, WorkerError> {
        self.send_request(Request::SynchronizeParameters(published.to_vec()))?;
        self.receive()
    }

    pub fn acknowledge(&self, id: u64, accepted: bool) -> Result<WorkerResult, WorkerError> {
        self.send_request(Request::Acknowledge(id, accepted))?;
        self.receive()
    }
}

impl Drop for ProjectScriptWorker {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Release);
        let _ = self.send_request(Request::Stop);
        // Close the request channel so the worker sees disconnect if it is
        // between requests, then wait past the per-call script CPU budget so
        // every normal budgeted script finishes and joins cleanly before a
        // host can unload the plugin library.
        drop(self.requests.take());
        let completed_in_time = wait_for_completion(&self.completed, self.shutdown_timeout);
        if let Some(thread) = self.thread.take()
            && completed_in_time
        {
            let _ = thread.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stub_worker(
        shutdown_timeout: Duration,
        body: impl FnOnce(Receiver<Request>, Arc<AtomicBool>) + Send + 'static,
    ) -> ProjectScriptWorker {
        let (requests, incoming) = mpsc::channel();
        let (_outgoing, replies) = mpsc::channel();
        let completed: CompletionSignal = Arc::new((Mutex::new(false), Condvar::new()));
        let cancelled = Arc::new(AtomicBool::new(false));
        let worker_cancelled = Arc::clone(&cancelled);
        let guard = CompletionGuard(Arc::clone(&completed));
        let thread = thread::spawn(move || {
            let _completion = guard;
            body(incoming, worker_cancelled);
        });
        ProjectScriptWorker {
            requests: Some(requests),
            replies,
            thread: Some(thread),
            completed,
            cancelled,
            shutdown_timeout,
        }
    }

    #[test]
    fn drop_joins_promptly_when_worker_exits_normally() {
        let worker = stub_worker(WORKER_SHUTDOWN_TIMEOUT, |incoming, cancelled| {
            while let Ok(request) = incoming.recv() {
                if cancelled.load(Ordering::Acquire) || matches!(request, Request::Stop) {
                    break;
                }
            }
        });
        let start = Instant::now();
        drop(worker);
        let elapsed = start.elapsed();
        assert!(
            elapsed < Duration::from_millis(400),
            "normal worker drop took {elapsed:?}"
        );
    }

    #[test]
    fn drop_is_bounded_when_worker_is_blocked() {
        let (release_sender, release_receiver) = mpsc::channel::<()>();
        let worker = stub_worker(Duration::from_millis(200), move |_incoming, _cancelled| {
            let _ = release_receiver.recv();
        });
        let start = Instant::now();
        drop(worker);
        let elapsed = start.elapsed();
        assert!(
            elapsed >= Duration::from_millis(180),
            "drop returned before the bounded wait elapsed: {elapsed:?}"
        );
        assert!(
            elapsed < Duration::from_millis(1000),
            "blocked worker drop was not bounded: {elapsed:?}"
        );
        let _ = release_sender.send(());
    }
}
