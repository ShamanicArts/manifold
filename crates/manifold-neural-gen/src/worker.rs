//! Process-wide `Weak`-shared neural generation worker with idle weight unloading,
//! per-instance job coalescing, and `UnsupportedOp`-only CPU fallback.

use std::collections::{BTreeMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock, Weak};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::port::{GeneratedAudio, GenerationRequest, GeneratorError, NeuralAudioGenerator};

/// Default duration of worker inactivity before calling [`NeuralAudioGenerator::unload_weights`]
/// (3 minutes).
pub const DEFAULT_IDLE_UNLOAD_TIMEOUT: Duration = Duration::from_secs(180);

type CompletionFn = Box<dyn FnOnce(Result<GeneratedAudio, GeneratorError>) + Send + 'static>;

enum JobKind {
    Generate(GenerationRequest),
    Refinish {
        base: Arc<GeneratedAudio>,
        request: GenerationRequest,
    },
}

struct QueuedJob {
    instance_id: u64,
    coalesce_slot: u64,
    kind: JobKind,
    cancel: Arc<AtomicBool>,
    on_complete: CompletionFn,
}

struct WorkerQueue {
    pending: VecDeque<QueuedJob>,
    active_job: Option<(u64, u64, Arc<AtomicBool>)>,
    stop: bool,
}

struct WorkerState {
    queue: Mutex<WorkerQueue>,
    condvar: Condvar,
}

struct JobResultSlot {
    outcome: Mutex<Option<Result<GeneratedAudio, GeneratorError>>>,
    condvar: Condvar,
}

/// Handle to a submitted job on a [`SharedGenWorker`].
#[derive(Clone)]
pub struct JobHandle {
    cancel: Arc<AtomicBool>,
    result: Arc<JobResultSlot>,
}

impl JobHandle {
    /// Request cooperative cancellation of this job.
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Release);
    }

    /// Whether cancellation has been requested (either explicitly or by coalescing).
    pub fn is_cancelled(&self) -> bool {
        self.cancel.load(Ordering::Acquire)
    }

    /// Non-blocking poll for completion.
    pub fn try_recv(&self) -> Option<Result<GeneratedAudio, GeneratorError>> {
        self.result.outcome.lock().ok().and_then(|g| g.clone())
    }

    /// Block until the job finishes and return its result.
    pub fn wait(&self) -> Result<GeneratedAudio, GeneratorError> {
        let mut guard = self.result.outcome.lock().unwrap();
        loop {
            if let Some(outcome) = guard.as_ref() {
                return outcome.clone();
            }
            guard = self.result.condvar.wait(guard).unwrap();
        }
    }

    /// Block until the job finishes or `timeout` elapses.
    pub fn wait_timeout(
        &self,
        timeout: Duration,
    ) -> Option<Result<GeneratedAudio, GeneratorError>> {
        let deadline = Instant::now() + timeout;
        let mut guard = self.result.outcome.lock().unwrap();
        loop {
            if let Some(outcome) = guard.as_ref() {
                return Some(outcome.clone());
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return None;
            }
            let (next_guard, wait_res) =
                self.result.condvar.wait_timeout(guard, remaining).unwrap();
            guard = next_guard;
            if wait_res.timed_out() {
                return guard.clone();
            }
        }
    }
}

fn shared_registry() -> &'static Mutex<BTreeMap<String, Weak<SharedGenWorker>>> {
    static REGISTRY: OnceLock<Mutex<BTreeMap<String, Weak<SharedGenWorker>>>> = OnceLock::new();
    REGISTRY.get_or_init(|| Mutex::new(BTreeMap::new()))
}

/// Process-wide shared background generation worker.
///
/// Multiple plug-in instances acquire the same `Arc<SharedGenWorker>` via
/// [`SharedGenWorker::acquire`] so only one model copy and one inference thread
/// remain resident per `worker_key`.
pub struct SharedGenWorker {
    worker_key: String,
    generator: Arc<dyn NeuralAudioGenerator>,
    idle_unload_timeout: Duration,
    state: Arc<WorkerState>,
    thread: Option<JoinHandle<()>>,
}

impl SharedGenWorker {
    /// Acquire or create the process-wide shared worker for `worker_key` with a custom
    /// `idle_unload_timeout` (default in production: [`DEFAULT_IDLE_UNLOAD_TIMEOUT`] = 180s).
    pub fn acquire(
        worker_key: impl Into<String>,
        generator: Arc<dyn NeuralAudioGenerator>,
        idle_unload_timeout: Duration,
    ) -> Arc<Self> {
        let key = worker_key.into();
        let mut map = shared_registry().lock().unwrap();
        map.retain(|_, weak| weak.strong_count() > 0);
        if let Some(existing) = map.get(&key).and_then(Weak::upgrade) {
            return existing;
        }
        let worker = Arc::new(Self::spawn(key.clone(), generator, idle_unload_timeout));
        map.insert(key, Arc::downgrade(&worker));
        worker
    }

    /// Acquire or create the process-wide shared worker using the default 3-minute idle unload
    /// timeout.
    pub fn acquire_default(
        worker_key: impl Into<String>,
        generator: Arc<dyn NeuralAudioGenerator>,
    ) -> Arc<Self> {
        Self::acquire(worker_key, generator, DEFAULT_IDLE_UNLOAD_TIMEOUT)
    }

    /// Create an isolated worker not registered in the process-wide map.
    pub fn new_isolated(
        generator: Arc<dyn NeuralAudioGenerator>,
        idle_unload_timeout: Duration,
    ) -> Arc<Self> {
        Arc::new(Self::spawn(String::new(), generator, idle_unload_timeout))
    }

    fn spawn(
        worker_key: String,
        generator: Arc<dyn NeuralAudioGenerator>,
        idle_unload_timeout: Duration,
    ) -> Self {
        let state = Arc::new(WorkerState {
            queue: Mutex::new(WorkerQueue {
                pending: VecDeque::new(),
                active_job: None,
                stop: false,
            }),
            condvar: Condvar::new(),
        });
        let thread_state = Arc::clone(&state);
        let thread_gen = Arc::clone(&generator);
        let thread = thread::Builder::new()
            .name("manifold-neural-gen".to_string())
            .spawn(move || worker_loop(thread_state, thread_gen, idle_unload_timeout))
            .expect("failed to spawn manifold-neural-gen worker thread");
        Self {
            worker_key,
            generator,
            idle_unload_timeout,
            state,
            thread: Some(thread),
        }
    }

    pub fn worker_key(&self) -> &str {
        &self.worker_key
    }

    pub fn backend_name(&self) -> &str {
        self.generator.backend_name()
    }

    pub fn idle_unload_timeout(&self) -> Duration {
        self.idle_unload_timeout
    }

    /// Submit a primary generation request for `instance_id`.
    ///
    /// Any superseded pending or active primary job for the same `instance_id`
    /// (`coalesce_slot = 0`) has its cancel flag set immediately.
    pub fn submit(&self, instance_id: u64, request: GenerationRequest) -> JobHandle {
        self.submit_coalesced(instance_id, 0, request)
    }

    /// Submit a generation request scoped to `(instance_id, coalesce_slot)`.
    /// Jobs with the same `(instance_id, coalesce_slot)` coalesce cleanly while
    /// distinct slots (such as lookahead takes `1..=8`) execute without cancelling each other.
    pub fn submit_coalesced(
        &self,
        instance_id: u64,
        coalesce_slot: u64,
        request: GenerationRequest,
    ) -> JobHandle {
        let result = Arc::new(JobResultSlot {
            outcome: Mutex::new(None),
            condvar: Condvar::new(),
        });
        let slot = Arc::clone(&result);
        let cancel = self.submit_internal(
            instance_id,
            coalesce_slot,
            JobKind::Generate(request),
            Box::new(move |outcome| {
                let mut guard = slot.outcome.lock().unwrap();
                *guard = Some(outcome);
                slot.condvar.notify_all();
            }),
        );
        JobHandle { cancel, result }
    }

    /// Submit a generation job with a completion callback invoked off the queue lock.
    pub fn submit_with_callback<F>(
        &self,
        instance_id: u64,
        coalesce_slot: u64,
        request: GenerationRequest,
        on_complete: F,
    ) -> Arc<AtomicBool>
    where
        F: FnOnce(Result<GeneratedAudio, GeneratorError>) + Send + 'static,
    {
        self.submit_internal(
            instance_id,
            coalesce_slot,
            JobKind::Generate(request),
            Box::new(on_complete),
        )
    }

    /// Submit a generation job that invokes `on_complete` off-lock AND resolves a [`JobHandle`].
    pub fn submit_observed<F>(
        &self,
        instance_id: u64,
        coalesce_slot: u64,
        request: GenerationRequest,
        on_complete: F,
    ) -> JobHandle
    where
        F: FnOnce(&Result<GeneratedAudio, GeneratorError>) + Send + 'static,
    {
        let result = Arc::new(JobResultSlot {
            outcome: Mutex::new(None),
            condvar: Condvar::new(),
        });
        let slot = Arc::clone(&result);
        let cancel = self.submit_internal(
            instance_id,
            coalesce_slot,
            JobKind::Generate(request),
            Box::new(move |outcome| {
                on_complete(&outcome);
                let mut guard = slot.outcome.lock().unwrap();
                *guard = Some(outcome);
                slot.condvar.notify_all();
            }),
        );
        JobHandle { cancel, result }
    }

    /// Submit a fast refinish request against `base`. If the backend returns
    /// [`GeneratorError::UnsupportedOp`], the worker transparently falls back to `generate`.
    pub fn submit_refinish(
        &self,
        instance_id: u64,
        base: Arc<GeneratedAudio>,
        request: GenerationRequest,
    ) -> JobHandle {
        let result = Arc::new(JobResultSlot {
            outcome: Mutex::new(None),
            condvar: Condvar::new(),
        });
        let slot = Arc::clone(&result);
        let cancel = self.submit_internal(
            instance_id,
            0,
            JobKind::Refinish { base, request },
            Box::new(move |outcome| {
                let mut guard = slot.outcome.lock().unwrap();
                *guard = Some(outcome);
                slot.condvar.notify_all();
            }),
        );
        JobHandle { cancel, result }
    }

    /// Cancel all pending and active jobs belonging to `instance_id`.
    pub fn cancel_instance(&self, instance_id: u64) {
        let mut cancelled_callbacks = Vec::new();
        {
            let mut guard = self.state.queue.lock().unwrap();
            let mut kept = VecDeque::with_capacity(guard.pending.len());
            while let Some(job) = guard.pending.pop_front() {
                if job.instance_id == instance_id {
                    job.cancel.store(true, Ordering::Release);
                    cancelled_callbacks.push(job.on_complete);
                } else {
                    kept.push_back(job);
                }
            }
            guard.pending = kept;
            if let Some((active_inst, _, ref active_cancel)) = guard.active_job
                && active_inst == instance_id
            {
                active_cancel.store(true, Ordering::Release);
            }
        }
        for cb in cancelled_callbacks {
            cb(Err(GeneratorError::Cancelled));
        }
    }

    fn submit_internal(
        &self,
        instance_id: u64,
        coalesce_slot: u64,
        kind: JobKind,
        on_complete: CompletionFn,
    ) -> Arc<AtomicBool> {
        let cancel = Arc::new(AtomicBool::new(false));
        let mut superseded = Vec::new();
        let mut rejected_cb: Option<CompletionFn> = None;

        {
            let mut guard = self.state.queue.lock().unwrap();
            if guard.stop {
                rejected_cb = Some(on_complete);
            } else {
                let mut kept = VecDeque::with_capacity(guard.pending.len() + 1);
                while let Some(job) = guard.pending.pop_front() {
                    if job.instance_id == instance_id && job.coalesce_slot == coalesce_slot {
                        job.cancel.store(true, Ordering::Release);
                        superseded.push(job.on_complete);
                    } else {
                        kept.push_back(job);
                    }
                }
                guard.pending = kept;
                if let Some((active_inst, active_slot, ref active_cancel)) = guard.active_job
                    && active_inst == instance_id
                    && active_slot == coalesce_slot
                {
                    active_cancel.store(true, Ordering::Release);
                }
                guard.pending.push_back(QueuedJob {
                    instance_id,
                    coalesce_slot,
                    kind,
                    cancel: Arc::clone(&cancel),
                    on_complete,
                });
                self.state.condvar.notify_one();
            }
        }

        for cb in superseded {
            cb(Err(GeneratorError::Cancelled));
        }
        if let Some(cb) = rejected_cb {
            cancel.store(true, Ordering::Release);
            cb(Err(GeneratorError::Cancelled));
        }
        cancel
    }
}

impl Drop for SharedGenWorker {
    fn drop(&mut self) {
        let mut cancelled_callbacks = Vec::new();
        {
            let mut guard = self.state.queue.lock().unwrap();
            guard.stop = true;
            while let Some(job) = guard.pending.pop_front() {
                job.cancel.store(true, Ordering::Release);
                cancelled_callbacks.push(job.on_complete);
            }
            if let Some((_, _, ref active_cancel)) = guard.active_job {
                active_cancel.store(true, Ordering::Release);
            }
            self.state.condvar.notify_all();
        }
        for cb in cancelled_callbacks {
            cb(Err(GeneratorError::Cancelled));
        }
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
        if !self.worker_key.is_empty()
            && let Ok(mut map) = shared_registry().try_lock()
        {
            map.retain(|_, weak| weak.strong_count() > 0);
        }
    }
}

fn run_generate_with_cpu_fallback(
    generator: &dyn NeuralAudioGenerator,
    req: &GenerationRequest,
    cancel: &AtomicBool,
    cpu_fallback_attempted: &mut bool,
) -> Result<GeneratedAudio, GeneratorError> {
    let outcome = generator.generate(req, cancel);
    if matches!(outcome, Err(GeneratorError::UnsupportedOp(_)))
        && !*cpu_fallback_attempted
        && !cancel.load(Ordering::Acquire)
    {
        *cpu_fallback_attempted = true;
        if generator.fallback_to_cpu() {
            return generator.generate(req, cancel);
        }
    }
    outcome
}

fn worker_loop(
    state: Arc<WorkerState>,
    generator: Arc<dyn NeuralAudioGenerator>,
    idle_unload_timeout: Duration,
) {
    let mut weights_loaded = true;
    let mut cpu_fallback_attempted = false;

    loop {
        let job = {
            let mut guard = state.queue.lock().unwrap();
            loop {
                if guard.stop {
                    return;
                }
                if let Some(job) = guard.pending.pop_front() {
                    guard.active_job =
                        Some((job.instance_id, job.coalesce_slot, Arc::clone(&job.cancel)));
                    break job;
                }
                if weights_loaded {
                    let (next_guard, wait_res) = state
                        .condvar
                        .wait_timeout(guard, idle_unload_timeout)
                        .unwrap();
                    guard = next_guard;
                    if guard.stop {
                        return;
                    }
                    if guard.pending.is_empty() && wait_res.timed_out() {
                        weights_loaded = false;
                        // Unlock the queue mutex BEFORE invoking unload_weights().
                        drop(guard);
                        generator.unload_weights();
                        guard = state.queue.lock().unwrap();
                    }
                } else {
                    guard = state.condvar.wait(guard).unwrap();
                }
            }
        };

        let outcome = if job.cancel.load(Ordering::Acquire) {
            Err(GeneratorError::Cancelled)
        } else {
            weights_loaded = true;
            match job.kind {
                JobKind::Generate(ref req) => run_generate_with_cpu_fallback(
                    generator.as_ref(),
                    req,
                    &job.cancel,
                    &mut cpu_fallback_attempted,
                ),
                JobKind::Refinish {
                    ref base,
                    ref request,
                } => match generator.refinish(base, request) {
                    Err(GeneratorError::UnsupportedOp(_))
                        if !job.cancel.load(Ordering::Acquire) =>
                    {
                        run_generate_with_cpu_fallback(
                            generator.as_ref(),
                            request,
                            &job.cancel,
                            &mut cpu_fallback_attempted,
                        )
                    }
                    other => other,
                },
            }
        };

        {
            let mut guard = state.queue.lock().unwrap();
            guard.active_job = None;
        }
        (job.on_complete)(outcome);
    }
}
