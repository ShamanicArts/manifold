//! Lock-free real-time DAG worker pool with preallocated per-plan scratch.
//!
//! [`AudioWorkerPool::execute_dag`] executes a static DAG in dependency order on
//! the calling thread plus optional background workers. All dispatch state
//! (atomic in-degrees, bounded MPMC ready queue, task metadata) either lives in
//! the preallocated [`DagRunScratch`] or on the caller's stack. The hot path
//! performs zero heap allocations, zero heap deallocations, and zero mutex
//! locks. Workers spin briefly and then park with `thread::park`, woken via
//! `Thread::unpark`.
//!
//! On `wasm32` the pool has no worker threads and executes synchronously on the
//! calling thread through the exact same API.

use std::any::Any;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use super::{CompiledNode, Kernel, SignalKind};

#[cfg(not(target_arch = "wasm32"))]
use std::sync::atomic::{AtomicPtr, AtomicU64};
#[cfg(not(target_arch = "wasm32"))]
use std::thread::{self, JoinHandle, Thread};

/// Spin iterations before an idle worker parks.
#[cfg(not(target_arch = "wasm32"))]
const WORKER_SPIN_LIMIT: usize = 256;

/// Spin iterations before a waiting thread yields to the OS scheduler so a
/// higher-priority audio callback cannot starve a preempted worker thread.
#[cfg(not(target_arch = "wasm32"))]
const WAIT_SPIN_BEFORE_YIELD: usize = 256;

/// Default expected audio callback period in microseconds (~128 frames @ 48 kHz)
/// for OS real-time scheduling policies (e.g. macOS Mach time-constraint policy).
pub const DEFAULT_AUDIO_PERIOD_US: u32 = 2_667;

/// Scheduling priority policy for background threads in [`AudioWorkerPool`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AudioThreadPriority {
    /// Leave worker threads at default OS scheduling priority (best for offline bounce).
    Normal,
    /// Best-effort promotion to real-time audio priority on worker spawn
    /// (`SCHED_FIFO` on Linux when permitted, Mach `THREAD_TIME_CONSTRAINT_POLICY`
    /// on macOS, MMCSS `"Pro Audio"` / `THREAD_PRIORITY_TIME_CRITICAL` on Windows).
    ///
    /// Never panics if the process lacks OS real-time privileges; inspect
    /// [`AudioWorkerPool::realtime_worker_count`] or supply a host hook via
    /// [`AudioWorkerConfig::on_worker_start`] (for example macOS `os_workgroup_join`
    /// or Linux RTKit enrollment).
    Realtime,
}

/// Optional lifecycle hook invoked on each worker thread with its `0..worker_count` index.
pub type WorkerLifecycleHook = Arc<dyn Fn(usize) + Send + Sync>;

/// Configuration for [`AudioWorkerPool::with_config`].
#[derive(Clone)]
pub struct AudioWorkerConfig {
    /// Number of background worker threads (`0` runs synchronously on caller).
    pub worker_count: usize,
    /// Scheduling priority policy applied when each worker starts.
    pub priority: AudioThreadPriority,
    /// Expected audio callback period in microseconds (used on macOS Mach
    /// time-constraint policy; clamped to `250..=50_000`).
    pub period_us: u32,
    /// Optional host hook run on each worker right after OS priority promotion
    /// and before the worker enters the dispatch loop.
    pub on_worker_start: Option<WorkerLifecycleHook>,
    /// Optional host cleanup hook run on each worker right before exit.
    pub on_worker_exit: Option<WorkerLifecycleHook>,
}

impl AudioWorkerConfig {
    /// Live real-time audio configuration (best-effort OS RT priority).
    pub fn realtime(worker_count: usize) -> Self {
        Self {
            worker_count,
            priority: AudioThreadPriority::Realtime,
            period_us: DEFAULT_AUDIO_PERIOD_US,
            on_worker_start: None,
            on_worker_exit: None,
        }
    }

    /// Normal-priority configuration suitable for offline rendering or batch jobs.
    pub fn normal(worker_count: usize) -> Self {
        Self {
            worker_count,
            priority: AudioThreadPriority::Normal,
            period_us: DEFAULT_AUDIO_PERIOD_US,
            on_worker_start: None,
            on_worker_exit: None,
        }
    }

    /// Set the expected callback period in microseconds (e.g. `128 / 48000` -> `2667`).
    pub fn with_period_us(mut self, period_us: u32) -> Self {
        self.period_us = period_us;
        self
    }

    /// Attach a host worker-start hook (e.g. Audio Workgroup / RTKit / CPU affinity).
    pub fn with_on_worker_start(mut self, hook: WorkerLifecycleHook) -> Self {
        self.on_worker_start = Some(hook);
        self
    }

    /// Attach a host worker-exit hook.
    pub fn with_on_worker_exit(mut self, hook: WorkerLifecycleHook) -> Self {
        self.on_worker_exit = Some(hook);
        self
    }
}

#[inline]
fn yield_or_spin(spins: &mut usize) {
    #[cfg(not(target_arch = "wasm32"))]
    {
        if *spins >= WAIT_SPIN_BEFORE_YIELD {
            *spins = 0;
            thread::yield_now();
            return;
        }
        *spins += 1;
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = spins;
    }
    std::hint::spin_loop();
}

struct QueueCell {
    sequence: AtomicUsize,
    value: AtomicUsize,
}

impl QueueCell {
    fn new(sequence: usize) -> Self {
        Self {
            sequence: AtomicUsize::new(sequence),
            value: AtomicUsize::new(0),
        }
    }
}

/// Keeps the MPMC producer and consumer cursors on separate 64-byte cache lines.
#[repr(align(64))]
struct CachePadded<T>(T);

/// Bounded Vyukov lock-free MPMC ring buffer of `usize` node indices.
///
/// Capacity is a power of two; `push` returns `false` only if the ring is full
/// (impossible for a valid DAG whose scratch capacity is at least `node_count`,
/// since every node enters the queue at most once).
struct MpmcQueue {
    cells: Vec<QueueCell>,
    mask: usize,
    enqueue_pos: CachePadded<AtomicUsize>,
    dequeue_pos: CachePadded<AtomicUsize>,
}

impl MpmcQueue {
    fn new(capacity: usize) -> Self {
        debug_assert!(capacity >= 2 && capacity.is_power_of_two());
        let mut cells = Vec::with_capacity(capacity);
        for index in 0..capacity {
            cells.push(QueueCell::new(index));
        }
        Self {
            cells,
            mask: capacity - 1,
            enqueue_pos: CachePadded(AtomicUsize::new(0)),
            dequeue_pos: CachePadded(AtomicUsize::new(0)),
        }
    }

    /// Reset to an empty ring. Caller must ensure no concurrent access.
    fn reset(&self) {
        for (index, cell) in self.cells.iter().enumerate() {
            cell.sequence.store(index, Ordering::Relaxed);
        }
        self.enqueue_pos.0.store(0, Ordering::Relaxed);
        self.dequeue_pos.0.store(0, Ordering::Relaxed);
    }

    fn push(&self, value: usize) -> bool {
        let mut pos = self.enqueue_pos.0.load(Ordering::Relaxed);
        loop {
            let cell = &self.cells[pos & self.mask];
            let seq = cell.sequence.load(Ordering::Acquire);
            let diff = seq.wrapping_sub(pos) as isize;
            if diff == 0 {
                match self.enqueue_pos.0.compare_exchange_weak(
                    pos,
                    pos.wrapping_add(1),
                    Ordering::Relaxed,
                    Ordering::Relaxed,
                ) {
                    Ok(_) => {
                        cell.value.store(value, Ordering::Relaxed);
                        cell.sequence.store(pos.wrapping_add(1), Ordering::Release);
                        return true;
                    }
                    Err(next) => pos = next,
                }
            } else if diff < 0 {
                return false;
            } else {
                pos = self.enqueue_pos.0.load(Ordering::Relaxed);
            }
        }
    }

    fn pop(&self) -> Option<usize> {
        let mut pos = self.dequeue_pos.0.load(Ordering::Relaxed);
        loop {
            let cell = &self.cells[pos & self.mask];
            let seq = cell.sequence.load(Ordering::Acquire);
            let expected = pos.wrapping_add(1);
            let diff = seq.wrapping_sub(expected) as isize;
            if diff == 0 {
                match self.dequeue_pos.0.compare_exchange_weak(
                    pos,
                    expected,
                    Ordering::Relaxed,
                    Ordering::Relaxed,
                ) {
                    Ok(_) => {
                        let value = cell.value.load(Ordering::Relaxed);
                        cell.sequence
                            .store(pos.wrapping_add(self.mask + 1), Ordering::Release);
                        return Some(value);
                    }
                    Err(next) => pos = next,
                }
            } else if diff < 0 {
                return None;
            } else {
                pos = self.dequeue_pos.0.load(Ordering::Relaxed);
            }
        }
    }
}

/// Preallocated per-plan scratch for lock-free parallel DAG execution.
///
/// Construct off the audio thread with an upper bound on the number of nodes.
/// Reuse across consecutive blocks with zero allocations.
pub struct DagRunScratch {
    node_count: usize,
    in_degrees: Vec<AtomicUsize>,
    queue: MpmcQueue,
}

impl DagRunScratch {
    pub fn new(node_count: usize) -> Self {
        let capacity = node_count.next_power_of_two().max(2);
        let mut in_degrees = Vec::with_capacity(node_count);
        for _ in 0..node_count {
            in_degrees.push(AtomicUsize::new(0));
        }
        Self {
            node_count,
            in_degrees,
            queue: MpmcQueue::new(capacity),
        }
    }

    pub fn node_count(&self) -> usize {
        self.node_count
    }
}

trait IndegreeCount: Copy {
    fn to_usize(self) -> usize;
}

impl IndegreeCount for usize {
    fn to_usize(self) -> usize {
        self
    }
}

impl IndegreeCount for u32 {
    fn to_usize(self) -> usize {
        self as usize
    }
}

fn prepare_scratch<I: IndegreeCount>(
    scratch: &mut DagRunScratch,
    node_count: usize,
    roots: &[usize],
    initial_indegrees: &[I],
) {
    for (index, &degree) in initial_indegrees.iter().take(node_count).enumerate() {
        scratch.in_degrees[index].store(degree.to_usize(), Ordering::Relaxed);
    }
    scratch.queue.reset();
    for &root in roots {
        assert!(root < node_count, "root index out of bounds");
        assert!(
            scratch.queue.push(root),
            "roots exceed DagRunScratch queue capacity"
        );
    }
}

unsafe fn call_task<F>(task_ptr: *const (), node: usize)
where
    F: Fn(usize) + Sync,
{
    let task = unsafe { &*task_ptr.cast::<F>() };
    task(node);
}

/// Type-erased per-dispatch task and workspace shared by caller and workers.
///
/// All pointers refer either to the stack-allocated dispatch context (which
/// outlives worker participation through the pool handshake) or to the
/// caller-provided slices and `DagRunScratch`.
struct RunContext {
    task_ptr: *const (),
    task_call: unsafe fn(*const (), usize),
    queue: *const MpmcQueue,
    in_degrees: *const AtomicUsize,
    child_offsets: *const usize,
    child_indices: *const usize,
    node_count: usize,
    child_indices_len: usize,
    remaining: AtomicUsize,
    aborted: AtomicBool,
    panic_payload: Mutex<Option<Box<dyn Any + Send + 'static>>>,
}

impl RunContext {
    fn new<F>(
        task: &F,
        scratch: &DagRunScratch,
        node_count: usize,
        child_offsets: &[usize],
        child_indices: &[usize],
        root_count: usize,
    ) -> Self
    where
        F: Fn(usize) + Sync,
    {
        Self {
            task_ptr: std::ptr::from_ref(task).cast::<()>(),
            task_call: call_task::<F>,
            queue: std::ptr::from_ref(&scratch.queue),
            in_degrees: scratch.in_degrees.as_ptr(),
            child_offsets: child_offsets.as_ptr(),
            child_indices: child_indices.as_ptr(),
            node_count,
            child_indices_len: child_indices.len(),
            remaining: AtomicUsize::new(root_count),
            aborted: AtomicBool::new(false),
            panic_payload: Mutex::new(None),
        }
    }

    /// Run the node task and propagate its completed dependencies inside one
    /// panic boundary so a malformed DAG or queue failure aborts cleanly
    /// instead of leaking `remaining` and deadlocking the caller.
    fn run_node(&self, node: usize) -> bool {
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
            (self.task_call)(self.task_ptr, node);
            self.complete_node(node);
        }));
        match outcome {
            Ok(()) => true,
            Err(payload) => {
                if let Ok(mut slot) = self.panic_payload.lock()
                    && slot.is_none()
                {
                    *slot = Some(payload);
                }
                self.aborted.store(true, Ordering::SeqCst);
                false
            }
        }
    }

    /// SAFETY: `self.queue`, `self.in_degrees`, `self.child_offsets`, and
    /// `self.child_indices` must remain valid for the duration of the run.
    /// All indexing is bounds-checked via slices.
    unsafe fn complete_node(&self, node: usize) {
        let child_offsets = unsafe {
            std::slice::from_raw_parts(self.child_offsets, self.node_count.saturating_add(1))
        };
        let child_indices =
            unsafe { std::slice::from_raw_parts(self.child_indices, self.child_indices_len) };
        let in_degrees = unsafe { std::slice::from_raw_parts(self.in_degrees, self.node_count) };

        let start = child_offsets[node];
        let end = child_offsets[node + 1];
        assert!(
            start <= end && end <= child_indices.len(),
            "child_offsets out of bounds"
        );
        for &child in &child_indices[start..end] {
            let indegree = &in_degrees[child];
            // AcqRel publishes this node's completed writes before the last
            // predecessor releases the child into the ready queue.
            let previous = indegree.fetch_sub(1, Ordering::AcqRel);
            assert!(previous > 0, "child indegree underflow");
            if previous == 1 {
                self.remaining.fetch_add(1, Ordering::Relaxed);
                let pushed = unsafe { (*self.queue).push(child) };
                assert!(pushed, "ready queue overflow");
            }
        }
        self.remaining.fetch_sub(1, Ordering::AcqRel);
    }

    fn run_caller_loop(&self) {
        let mut spins = 0usize;
        loop {
            if self.aborted.load(Ordering::Acquire) {
                break;
            }
            let next = unsafe { (*self.queue).pop() };
            if let Some(node) = next {
                spins = 0;
                if !self.run_node(node) {
                    break;
                }
                continue;
            }
            if self.remaining.load(Ordering::Acquire) == 0 {
                break;
            }
            yield_or_spin(&mut spins);
        }
    }

    fn take_panic(&self) -> Option<Box<dyn Any + Send + 'static>> {
        self.panic_payload
            .lock()
            .ok()
            .and_then(|mut slot| slot.take())
    }
}

#[cfg(not(target_arch = "wasm32"))]
struct PoolShared {
    shutdown: AtomicBool,
    busy: AtomicBool,
    active: AtomicBool,
    epoch: AtomicU64,
    in_flight: AtomicUsize,
    realtime_workers: AtomicUsize,
    job: AtomicPtr<ActiveJob>,
}

#[cfg(not(target_arch = "wasm32"))]
impl PoolShared {
    fn new() -> Self {
        Self {
            shutdown: AtomicBool::new(false),
            busy: AtomicBool::new(false),
            active: AtomicBool::new(false),
            epoch: AtomicU64::new(0),
            in_flight: AtomicUsize::new(0),
            realtime_workers: AtomicUsize::new(0),
            job: AtomicPtr::new(std::ptr::null_mut()),
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
struct ActiveJob {
    context: RunContext,
    shared: *const PoolShared,
}

/// Compile-time static execution DAG for an [`super::ExecutionPlan`].
///
/// All buffers are preallocated at compile time. Patchable plans rebuild the
/// DAG in place inside `set_route_from()` with zero heap allocations; if a
/// graph ever exceeds the preallocated edge capacity the DAG falls back to
/// sequential execution (`max_width = 1`) rather than allocating on the audio
/// thread.
pub(super) struct ParallelDag {
    pub(super) child_offsets: Vec<usize>,
    pub(super) child_indices: Vec<usize>,
    pub(super) in_degrees: Vec<u32>,
    pub(super) roots: Vec<usize>,
    pub(super) max_width: usize,
    pub(super) has_custom_midi_outputs: bool,
    pub(super) has_heavy_parallel_work: bool,
    raw_edges: Vec<(usize, usize)>,
    levels: Vec<u32>,
    level_counts: Vec<u32>,
}

impl ParallelDag {
    pub(super) fn edge_capacity_for(nodes: &[CompiledNode]) -> usize {
        let node_count = nodes.len();
        let total_input_ports: usize = nodes.iter().map(|node| node.sources.len()).sum();
        // Data-flow edges and CvFeedback ordering edges each enumerate at most
        // one edge per input port; voice-owner and feedback-chain edges add at
        // most one per node each.
        total_input_ports
            .saturating_mul(2)
            .saturating_add(node_count.saturating_mul(2))
            .saturating_add(4)
    }

    pub(super) fn build(nodes: &[CompiledNode], edge_capacity: usize) -> Self {
        let node_count = nodes.len();
        let capacity = edge_capacity.max(4);
        let mut dag = Self {
            child_offsets: vec![0; node_count + 1],
            child_indices: Vec::with_capacity(capacity),
            in_degrees: vec![0; node_count],
            roots: Vec::with_capacity(node_count),
            max_width: node_count.min(1),
            has_custom_midi_outputs: false,
            has_heavy_parallel_work: false,
            raw_edges: Vec::with_capacity(capacity),
            levels: vec![0; node_count],
            level_counts: vec![0; node_count + 1],
        };
        if !dag.rebuild_in_place(nodes) {
            dag.max_width = 1;
        }
        dag
    }

    pub(super) fn fallback_sequential(&mut self) {
        self.max_width = 1;
    }

    /// Rebuild CSR children, in-degrees, roots, and concurrency width in place
    /// without allocating. Returns `false` if preallocated capacity is exceeded.
    pub(super) fn rebuild_in_place(&mut self, nodes: &[CompiledNode]) -> bool {
        let node_count = nodes.len();
        if self.child_offsets.len() != node_count + 1
            || self.in_degrees.len() != node_count
            || self.levels.len() != node_count
            || self.level_counts.len() != node_count + 1
        {
            return false;
        }
        fn push_edge(edges: &mut Vec<(usize, usize)>, from: usize, to: usize) -> bool {
            if from == to {
                return true;
            }
            if edges.len() >= edges.capacity() {
                return false;
            }
            edges.push((from, to));
            true
        }

        self.raw_edges.clear();
        for (dst, node) in nodes.iter().enumerate() {
            let is_cv_feedback = matches!(node.kernel, Kernel::CvFeedback);
            if is_cv_feedback {
                // CvFeedback reads its source's previous-span buffer; preserve
                // the sequential relative order by ordering the pair along the
                // topological index direction.
                for source in node.sources.iter().flatten() {
                    let (src, _) = *source;
                    if src == dst {
                        continue;
                    }
                    let (from, to) = if dst < src { (dst, src) } else { (src, dst) };
                    if !push_edge(&mut self.raw_edges, from, to) {
                        return false;
                    }
                }
            } else {
                for source in node.sources.iter().flatten() {
                    let (src, _) = *source;
                    if !push_edge(&mut self.raw_edges, src, dst) {
                        return false;
                    }
                }
            }
            if let Some((alloc_idx, _)) = node.voice_owner
                && !push_edge(&mut self.raw_edges, alloc_idx, dst)
            {
                return false;
            }
        }
        let mut last_on_bus = [usize::MAX; 64];
        for (index, node) in nodes.iter().enumerate() {
            let bus_id = match &node.kernel {
                Kernel::FeedbackSend(state) => Some(state.bus_id),
                Kernel::FeedbackReturn(state) => Some(state.bus_id),
                _ => None,
            };
            if let Some(bus_id) = bus_id {
                let Some(last) = last_on_bus.get_mut(bus_id as usize) else {
                    return false;
                };
                if *last != usize::MAX && !push_edge(&mut self.raw_edges, *last, index) {
                    return false;
                }
                *last = index;
            }
        }
        self.raw_edges.sort_unstable();
        self.raw_edges.dedup();
        if self.raw_edges.len() > self.child_indices.capacity() {
            return false;
        }
        for &(from, to) in &self.raw_edges {
            if from >= to {
                return false;
            }
        }

        self.child_offsets.fill(0);
        self.in_degrees.fill(0);
        for &(from, to) in &self.raw_edges {
            self.child_offsets[from + 1] += 1;
            self.in_degrees[to] += 1;
        }
        for index in 0..node_count {
            self.child_offsets[index + 1] += self.child_offsets[index];
        }
        self.child_indices.clear();
        for &(_, to) in &self.raw_edges {
            self.child_indices.push(to);
        }
        self.roots.clear();
        for (index, &degree) in self.in_degrees.iter().enumerate() {
            if degree == 0 {
                if self.roots.len() >= self.roots.capacity() {
                    return false;
                }
                self.roots.push(index);
            }
        }
        self.levels.fill(0);
        for from in 0..node_count {
            let start = self.child_offsets[from];
            let end = self.child_offsets[from + 1];
            let level = self.levels[from];
            for &to in &self.child_indices[start..end] {
                let candidate = level.saturating_add(1);
                if self.levels[to] < candidate {
                    self.levels[to] = candidate;
                }
            }
        }
        self.level_counts.fill(0);
        let mut max_width = 0usize;
        for &level in &self.levels {
            if let Some(count) = self.level_counts.get_mut(level as usize) {
                *count += 1;
                max_width = max_width.max(*count as usize);
            }
        }
        self.max_width = max_width;
        self.has_custom_midi_outputs = nodes.iter().any(|node| {
            (matches!(node.kernel, Kernel::Custom { .. })
                && node.output_signals.contains(&SignalKind::Midi))
                || (matches!(node.kernel, Kernel::MidiArpeggiator(_))
                    && (node.sources.get(1).is_some_and(Option::is_some)
                        || node.modulated.iter().any(|&slot| {
                            crate::midi_arpeggiator::MidiArpeggiator::param_may_emit_midi(
                                node.parameter_ports[slot].0,
                            )
                        })))
        });
        let custom_count = nodes
            .iter()
            .filter(|node| matches!(node.kernel, Kernel::Custom { .. }))
            .count();
        self.has_heavy_parallel_work = max_width >= 8 || (max_width >= 2 && custom_count >= 2);
        true
    }
}

/// Real-time audio worker thread pool executing static DAGs with zero
/// audio-thread heap allocations and zero locks on the dispatch path.
///
/// On `wasm32` the pool is single-threaded (no worker threads are spawned) and
/// executes every DAG synchronously on the calling thread.
pub struct AudioWorkerPool {
    #[cfg(not(target_arch = "wasm32"))]
    shared: Arc<PoolShared>,
    #[cfg(not(target_arch = "wasm32"))]
    workers: Vec<WorkerHandle>,
}

#[cfg(not(target_arch = "wasm32"))]
struct WorkerHandle {
    thread: Thread,
    join: Option<JoinHandle<()>>,
}

#[cfg(not(target_arch = "wasm32"))]
struct BusyGuard<'a> {
    shared: &'a PoolShared,
}

#[cfg(not(target_arch = "wasm32"))]
impl Drop for BusyGuard<'_> {
    fn drop(&mut self) {
        self.shared.busy.store(false, Ordering::Release);
    }
}

#[cfg(not(target_arch = "wasm32"))]
struct ActiveGuard<'a> {
    shared: &'a PoolShared,
}

#[cfg(not(target_arch = "wasm32"))]
impl Drop for ActiveGuard<'_> {
    fn drop(&mut self) {
        // Stop accepting new workers, then wait for every worker that already
        // registered in_flight to finish referencing the stack ActiveJob.
        // Bounded spin-then-yield prevents starving a preempted worker thread.
        self.shared.active.store(false, Ordering::SeqCst);
        let mut spins = 0usize;
        while self.shared.in_flight.load(Ordering::SeqCst) != 0 {
            yield_or_spin(&mut spins);
        }
        self.shared
            .job
            .store(std::ptr::null_mut(), Ordering::Release);
    }
}

#[cfg(not(target_arch = "wasm32"))]
struct InFlightGuard<'a> {
    counter: &'a AtomicUsize,
}

#[cfg(not(target_arch = "wasm32"))]
impl Drop for InFlightGuard<'_> {
    fn drop(&mut self) {
        self.counter.fetch_sub(1, Ordering::SeqCst);
    }
}

impl AudioWorkerPool {
    /// Spawn `worker_count` background worker threads using best-effort
    /// real-time audio scheduling priority. A count of zero runs entirely on
    /// the calling thread. Total participating threads is `worker_count + 1`.
    pub fn new(worker_count: usize) -> Self {
        Self::with_config(AudioWorkerConfig::realtime(worker_count))
    }

    /// Spawn a worker pool with explicit scheduling priority and optional host
    /// lifecycle hooks (e.g. macOS Audio Workgroups or Linux RTKit enrollment).
    pub fn with_config(config: AudioWorkerConfig) -> Self {
        #[cfg(target_arch = "wasm32")]
        {
            let _ = config;
            Self {}
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let shared = Arc::new(PoolShared::new());
            let (ready_tx, ready_rx) = std::sync::mpsc::channel();
            let mut joins = Vec::with_capacity(config.worker_count);
            for worker_index in 0..config.worker_count {
                let worker_shared = Arc::clone(&shared);
                let ready = ready_tx.clone();
                let priority = config.priority;
                let period_us = config.period_us;
                let on_start = config.on_worker_start.clone();
                let on_exit = config.on_worker_exit.clone();
                // Capture the initial generation before announcing readiness so
                // a job started immediately after `with_config` returns is never missed.
                let initial_epoch = shared.epoch.load(Ordering::Acquire);
                let join = thread::Builder::new()
                    .name(format!("manifold-audio-worker-{worker_index}"))
                    .spawn(move || {
                        let _rt_guard = match priority {
                            AudioThreadPriority::Realtime => {
                                let guard = promote_current_thread_realtime(period_us);
                                if guard.promoted {
                                    worker_shared
                                        .realtime_workers
                                        .fetch_add(1, Ordering::Release);
                                }
                                Some(guard)
                            }
                            AudioThreadPriority::Normal => None,
                        };
                        let _exit_guard = WorkerExitGuard {
                            worker_index,
                            on_exit,
                        };
                        if let Some(hook) = on_start {
                            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                                hook(worker_index);
                            }));
                        }
                        let _ = ready.send(thread::current());
                        worker_main(worker_shared, initial_epoch);
                    })
                    .expect("failed to spawn manifold audio worker");
                joins.push(join);
            }
            drop(ready_tx);
            let mut threads = Vec::with_capacity(config.worker_count);
            for _ in 0..config.worker_count {
                threads.push(
                    ready_rx
                        .recv()
                        .expect("manifold audio worker failed to start"),
                );
            }
            let workers = threads
                .into_iter()
                .zip(joins)
                .map(|(thread, join)| WorkerHandle {
                    thread,
                    join: Some(join),
                })
                .collect();
            Self { shared, workers }
        }
    }

    /// Number of active background worker threads. Always `0` on `wasm32`,
    /// which runs single-threaded on the caller.
    pub fn worker_count(&self) -> usize {
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.workers.len()
        }
        #[cfg(target_arch = "wasm32")]
        {
            0
        }
    }

    /// Number of background workers that successfully promoted to OS real-time
    /// audio priority at startup. Always `0` on `wasm32` or under
    /// [`AudioThreadPriority::Normal`].
    pub fn realtime_worker_count(&self) -> usize {
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.shared.realtime_workers.load(Ordering::Acquire)
        }
        #[cfg(target_arch = "wasm32")]
        {
            0
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn lock_busy(&self) -> BusyGuard<'_> {
        let acquired =
            self.shared
                .busy
                .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed);
        assert!(
            acquired.is_ok(),
            "AudioWorkerPool::execute_dag called concurrently on the same pool"
        );
        BusyGuard {
            shared: &self.shared,
        }
    }

    /// Execute a static DAG of `node_count` nodes in dependency order.
    ///
    /// - `roots`: node indices with initial in-degree 0
    /// - `initial_indegrees`: length `node_count`, dependency count per node
    /// - `child_offsets`: length `node_count + 1` CSR offsets into `child_indices`
    /// - `child_indices`: CSR adjacency list of downstream consumer node indices
    /// - `scratch`: preallocated [`DagRunScratch`] with `scratch.node_count() >= node_count`
    /// - `task`: `Fn(usize) + Sync`, invoked exactly once per reachable node,
    ///   strictly after all its predecessors have completed.
    ///
    /// Handles `node_count == 0` or `roots.is_empty()` as a no-op. A pool
    /// constructed with `worker_count == 0` (and every pool on `wasm32`) runs
    /// directly on the calling thread.
    ///
    /// Concurrent calls into the same pool panic rather than racing on the
    /// single active-dispatch slot; reuse is serialized by the caller.
    // The specified open API takes the DAG slices explicitly (DAG input is 7 args).
    #[allow(clippy::too_many_arguments)]
    pub fn execute_dag<F>(
        &self,
        node_count: usize,
        roots: &[usize],
        initial_indegrees: &[usize],
        child_offsets: &[usize],
        child_indices: &[usize],
        scratch: &mut DagRunScratch,
        task: &F,
    ) where
        F: Fn(usize) + Sync,
    {
        self.execute_dag_impl(
            node_count,
            roots,
            initial_indegrees,
            child_offsets,
            child_indices,
            scratch,
            task,
        );
    }

    /// Same as [`Self::execute_dag`] with compact `u32` in-degrees from
    /// [`ParallelDag`], avoiding a second per-plan `usize` table.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn execute_dag_u32<F>(
        &self,
        node_count: usize,
        roots: &[usize],
        initial_indegrees: &[u32],
        child_offsets: &[usize],
        child_indices: &[usize],
        scratch: &mut DagRunScratch,
        task: &F,
    ) where
        F: Fn(usize) + Sync,
    {
        self.execute_dag_impl(
            node_count,
            roots,
            initial_indegrees,
            child_offsets,
            child_indices,
            scratch,
            task,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn execute_dag_impl<F, I>(
        &self,
        node_count: usize,
        roots: &[usize],
        initial_indegrees: &[I],
        child_offsets: &[usize],
        child_indices: &[usize],
        scratch: &mut DagRunScratch,
        task: &F,
    ) where
        F: Fn(usize) + Sync,
        I: IndegreeCount,
    {
        if node_count == 0 || roots.is_empty() {
            return;
        }
        assert!(
            scratch.node_count() >= node_count,
            "DagRunScratch smaller than node_count"
        );
        assert!(
            initial_indegrees.len() >= node_count,
            "initial_indegrees shorter than node_count"
        );
        assert!(
            child_offsets.len() > node_count,
            "child_offsets shorter than node_count + 1"
        );

        #[cfg(target_arch = "wasm32")]
        {
            let _ = self;
            execute_sequential(
                node_count,
                roots,
                initial_indegrees,
                child_offsets,
                child_indices,
                scratch,
                task,
            );
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            if self.workers.is_empty() {
                let _busy = self.lock_busy();
                execute_sequential(
                    node_count,
                    roots,
                    initial_indegrees,
                    child_offsets,
                    child_indices,
                    scratch,
                    task,
                );
            } else {
                self.execute_parallel(
                    node_count,
                    roots,
                    initial_indegrees,
                    child_offsets,
                    child_indices,
                    scratch,
                    task,
                );
            }
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    // Mirrors execute_dag's explicit DAG-slice signature plus `&self`.
    #[allow(clippy::too_many_arguments)]
    fn execute_parallel<F, I>(
        &self,
        node_count: usize,
        roots: &[usize],
        initial_indegrees: &[I],
        child_offsets: &[usize],
        child_indices: &[usize],
        scratch: &mut DagRunScratch,
        task: &F,
    ) where
        F: Fn(usize) + Sync,
        I: IndegreeCount,
    {
        let busy_guard = self.lock_busy();
        prepare_scratch(scratch, node_count, roots, initial_indegrees);
        let context = RunContext::new(
            task,
            scratch,
            node_count,
            child_offsets,
            child_indices,
            roots.len(),
        );
        let job = ActiveJob {
            context,
            shared: Arc::as_ptr(&self.shared),
        };
        let active_guard = ActiveGuard {
            shared: &self.shared,
        };

        self.shared
            .job
            .store(std::ptr::from_ref(&job).cast_mut(), Ordering::Release);
        self.shared.active.store(true, Ordering::SeqCst);
        self.shared.epoch.fetch_add(1, Ordering::SeqCst);
        for worker in &self.workers {
            worker.thread.unpark();
        }

        job.context.run_caller_loop();

        // Wait for all workers that entered this generation before tearing
        // down the stack ActiveJob and releasing the busy slot.
        drop(active_guard);
        let payload = job.context.take_panic();
        drop(job);
        drop(busy_guard);
        if let Some(payload) = payload {
            std::panic::resume_unwind(payload);
        }
    }
}

impl Drop for AudioWorkerPool {
    fn drop(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.shared.shutdown.store(true, Ordering::SeqCst);
            for worker in &self.workers {
                worker.thread.unpark();
            }
            for worker in &mut self.workers {
                if let Some(join) = worker.join.take() {
                    let _ = join.join();
                }
            }
        }
    }
}

fn execute_sequential<F, I>(
    node_count: usize,
    roots: &[usize],
    initial_indegrees: &[I],
    child_offsets: &[usize],
    child_indices: &[usize],
    scratch: &mut DagRunScratch,
    task: &F,
) where
    F: Fn(usize) + Sync,
    I: IndegreeCount,
{
    prepare_scratch(scratch, node_count, roots, initial_indegrees);
    let context = RunContext::new(
        task,
        scratch,
        node_count,
        child_offsets,
        child_indices,
        roots.len(),
    );
    context.run_caller_loop();
    if let Some(payload) = context.take_panic() {
        std::panic::resume_unwind(payload);
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn worker_main(shared: Arc<PoolShared>, initial_epoch: u64) {
    let _denormals = crate::denormals::NoDenormals::enter();
    let mut seen_epoch = initial_epoch;
    loop {
        if shared.shutdown.load(Ordering::Acquire) {
            return;
        }
        let epoch = shared.epoch.load(Ordering::Acquire);
        if epoch != seen_epoch {
            seen_epoch = epoch;
            // Register before checking the job slot. The caller clears
            // `active` and then waits for `in_flight == 0`, so this ordering
            // guarantees a worker never dereferences a retired ActiveJob:
            // if it registers before the caller's check it is counted; if it
            // registers after, its SeqCst active load observes `false` before
            // touching the job pointer.
            shared.in_flight.fetch_add(1, Ordering::SeqCst);
            let in_flight = InFlightGuard {
                counter: &shared.in_flight,
            };
            if shared.active.load(Ordering::SeqCst) {
                let job_ptr = shared.job.load(Ordering::Acquire);
                if !job_ptr.is_null() {
                    let job = unsafe { &*job_ptr };
                    unsafe { worker_help(job) };
                }
            }
            drop(in_flight);
            continue;
        }

        let mut spins = 0usize;
        loop {
            if shared.shutdown.load(Ordering::Acquire) {
                return;
            }
            if shared.epoch.load(Ordering::Acquire) != seen_epoch {
                break;
            }
            if spins >= WORKER_SPIN_LIMIT {
                thread::park();
                break;
            }
            std::hint::spin_loop();
            spins += 1;
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
struct WorkerExitGuard {
    worker_index: usize,
    on_exit: Option<WorkerLifecycleHook>,
}

#[cfg(not(target_arch = "wasm32"))]
impl Drop for WorkerExitGuard {
    fn drop(&mut self) {
        if let Some(hook) = self.on_exit.take() {
            let index = self.worker_index;
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
                hook(index);
            }));
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
struct RealtimeThreadGuard {
    promoted: bool,
    #[cfg(target_os = "windows")]
    avrt_module: *mut std::ffi::c_void,
    #[cfg(target_os = "windows")]
    mmcss_handle: *mut std::ffi::c_void,
    #[cfg(target_os = "windows")]
    revert_fn: Option<unsafe extern "system" fn(*mut std::ffi::c_void) -> std::ffi::c_int>,
}

#[cfg(target_os = "windows")]
impl Drop for RealtimeThreadGuard {
    fn drop(&mut self) {
        if !self.mmcss_handle.is_null()
            && let Some(revert) = self.revert_fn
        {
            unsafe {
                let _ = revert(self.mmcss_handle);
            }
        }
        if !self.avrt_module.is_null() {
            #[link(name = "kernel32")]
            unsafe extern "system" {
                fn FreeLibrary(module: *mut std::ffi::c_void) -> std::ffi::c_int;
            }
            unsafe {
                let _ = FreeLibrary(self.avrt_module);
            }
        }
    }
}

#[cfg(target_os = "linux")]
fn promote_current_thread_realtime(_period_us: u32) -> RealtimeThreadGuard {
    #[repr(C)]
    struct SchedParam {
        sched_priority: std::ffi::c_int,
    }
    const SCHED_FIFO: std::ffi::c_int = 1;
    unsafe extern "C" {
        fn pthread_self() -> std::ffi::c_ulong;
        fn sched_get_priority_min(policy: std::ffi::c_int) -> std::ffi::c_int;
        fn sched_get_priority_max(policy: std::ffi::c_int) -> std::ffi::c_int;
        fn pthread_setschedparam(
            thread: std::ffi::c_ulong,
            policy: std::ffi::c_int,
            param: *const SchedParam,
        ) -> std::ffi::c_int;
    }
    let promoted = unsafe {
        let min = sched_get_priority_min(SCHED_FIFO);
        let max = sched_get_priority_max(SCHED_FIFO);
        if min >= 0 && max >= min {
            let target = min + ((max - min) * 7) / 10;
            // Descend through common Linux RLIMIT_RTPRIO ceilings so non-root
            // audio users (e.g. `@audio - rtprio 50`) still promote to SCHED_FIFO.
            let candidates = [
                target.clamp(min, max),
                50.clamp(min, max),
                20.clamp(min, max),
                min,
            ];
            let thread = pthread_self();
            let mut ok = false;
            for (idx, &prio) in candidates.iter().enumerate() {
                if candidates[..idx].contains(&prio) {
                    continue;
                }
                let param = SchedParam {
                    sched_priority: prio,
                };
                if pthread_setschedparam(thread, SCHED_FIFO, &param) == 0 {
                    ok = true;
                    break;
                }
            }
            ok
        } else {
            false
        }
    };
    RealtimeThreadGuard { promoted }
}

#[cfg(target_os = "macos")]
fn promote_current_thread_realtime(period_us: u32) -> RealtimeThreadGuard {
    #[repr(C)]
    struct MachTimebaseInfo {
        numer: u32,
        denom: u32,
    }
    #[repr(C)]
    struct ThreadTimeConstraintPolicy {
        period: u32,
        computation: u32,
        constraint: u32,
        preemptible: std::ffi::c_int,
    }
    const THREAD_TIME_CONSTRAINT_POLICY: u32 = 2;
    const THREAD_TIME_CONSTRAINT_POLICY_COUNT: u32 = 4;
    unsafe extern "C" {
        fn mach_thread_self() -> u32;
        fn mach_port_deallocate(task: u32, name: u32) -> std::ffi::c_int;
        static mach_task_self_: u32;
        fn mach_timebase_info(info: *mut MachTimebaseInfo) -> std::ffi::c_int;
        fn thread_policy_set(
            thread: u32,
            flavor: u32,
            policy_info: *const u32,
            count: u32,
        ) -> std::ffi::c_int;
    }
    let promoted = unsafe {
        let mut timebase = MachTimebaseInfo { numer: 1, denom: 1 };
        if mach_timebase_info(&mut timebase) != 0 || timebase.numer == 0 || timebase.denom == 0 {
            false
        } else {
            let clamped_us = u64::from(period_us.clamp(250, 50_000));
            let period_ns = clamped_us.saturating_mul(1_000);
            let ticks = period_ns
                .saturating_mul(u64::from(timebase.denom))
                .checked_div(u64::from(timebase.numer))
                .unwrap_or(period_ns)
                .clamp(1, u64::from(u32::MAX)) as u32;
            let policy = ThreadTimeConstraintPolicy {
                period: ticks,
                computation: (ticks / 2).max(1),
                constraint: ticks,
                preemptible: 1,
            };
            let thread = mach_thread_self();
            let rc = thread_policy_set(
                thread,
                THREAD_TIME_CONSTRAINT_POLICY,
                (&policy as *const ThreadTimeConstraintPolicy).cast::<u32>(),
                THREAD_TIME_CONSTRAINT_POLICY_COUNT,
            );
            let _ = mach_port_deallocate(mach_task_self_, thread);
            rc == 0
        }
    };
    RealtimeThreadGuard { promoted }
}

#[cfg(target_os = "windows")]
fn promote_current_thread_realtime(_period_us: u32) -> RealtimeThreadGuard {
    const THREAD_PRIORITY_TIME_CRITICAL: std::ffi::c_int = 15;
    type AvSetFn = unsafe extern "system" fn(*const u8, *mut u32) -> *mut std::ffi::c_void;
    type AvRevertFn = unsafe extern "system" fn(*mut std::ffi::c_void) -> std::ffi::c_int;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentThread() -> *mut std::ffi::c_void;
        fn SetThreadPriority(
            thread: *mut std::ffi::c_void,
            priority: std::ffi::c_int,
        ) -> std::ffi::c_int;
        fn LoadLibraryA(lp_lib_file_name: *const u8) -> *mut std::ffi::c_void;
        fn GetProcAddress(
            module: *mut std::ffi::c_void,
            proc_name: *const u8,
        ) -> *const std::ffi::c_void;
        fn FreeLibrary(module: *mut std::ffi::c_void) -> std::ffi::c_int;
    }
    unsafe {
        let mut avrt_module = LoadLibraryA(b"avrt.dll\0".as_ptr());
        let mut mmcss_handle = std::ptr::null_mut();
        let mut revert_fn: Option<AvRevertFn> = None;
        if !avrt_module.is_null() {
            let set_sym = GetProcAddress(avrt_module, b"AvSetMmThreadCharacteristicsA\0".as_ptr());
            let rev_sym =
                GetProcAddress(avrt_module, b"AvRevertMmThreadCharacteristics\0".as_ptr());
            if !set_sym.is_null() && !rev_sym.is_null() {
                let set_fn: AvSetFn = std::mem::transmute(set_sym);
                let rev: AvRevertFn = std::mem::transmute(rev_sym);
                let mut task_index = 0u32;
                let handle = set_fn(b"Pro Audio\0".as_ptr(), &mut task_index);
                if !handle.is_null() {
                    mmcss_handle = handle;
                    revert_fn = Some(rev);
                }
            }
            if mmcss_handle.is_null() {
                let _ = FreeLibrary(avrt_module);
                avrt_module = std::ptr::null_mut();
            }
        }
        // Avoid clobbering MMCSS's dynamic "Pro Audio" priority management when
        // enrollment succeeded; fall back to THREAD_PRIORITY_TIME_CRITICAL only
        // when avrt.dll / MMCSS is unavailable.
        let promoted = if !mmcss_handle.is_null() {
            true
        } else {
            SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL) != 0
        };
        RealtimeThreadGuard {
            promoted,
            avrt_module,
            mmcss_handle,
            revert_fn,
        }
    }
}

#[cfg(all(
    not(target_arch = "wasm32"),
    not(target_os = "linux"),
    not(target_os = "macos"),
    not(target_os = "windows")
))]
fn promote_current_thread_realtime(_period_us: u32) -> RealtimeThreadGuard {
    RealtimeThreadGuard { promoted: false }
}

#[cfg(not(target_arch = "wasm32"))]
unsafe fn worker_help(job: &ActiveJob) {
    let context = &job.context;
    let shared = unsafe { &*job.shared };
    let mut spins = 0usize;
    loop {
        if context.aborted.load(Ordering::Acquire) {
            break;
        }
        if !shared.active.load(Ordering::Acquire) {
            break;
        }
        let next = unsafe { (*context.queue).pop() };
        if let Some(node) = next {
            spins = 0;
            if context.aborted.load(Ordering::Acquire) {
                break;
            }
            if !context.run_node(node) {
                break;
            }
        } else {
            if context.remaining.load(Ordering::Acquire) == 0 {
                break;
            }
            yield_or_spin(&mut spins);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{AudioWorkerPool, DagRunScratch};
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    struct Dag {
        node_count: usize,
        roots: Vec<usize>,
        initial_indegrees: Vec<usize>,
        child_offsets: Vec<usize>,
        child_indices: Vec<usize>,
    }

    fn build_dag(node_count: usize, edges: &[(usize, usize)]) -> Dag {
        let mut initial_indegrees = vec![0usize; node_count];
        for &(from, to) in edges {
            assert!(from < node_count && to < node_count);
            initial_indegrees[to] += 1;
        }
        let mut child_offsets = vec![0usize; node_count + 1];
        for &(from, _) in edges {
            child_offsets[from + 1] += 1;
        }
        for index in 0..node_count {
            child_offsets[index + 1] += child_offsets[index];
        }
        let mut child_indices = vec![0usize; edges.len()];
        let mut cursor = child_offsets.clone();
        for &(from, to) in edges {
            child_indices[cursor[from]] = to;
            cursor[from] += 1;
        }
        let roots = (0..node_count)
            .filter(|&node| initial_indegrees[node] == 0)
            .collect();
        Dag {
            node_count,
            roots,
            initial_indegrees,
            child_offsets,
            child_indices,
        }
    }

    #[test]
    fn wide_fanout_depth_4_converging_on_master_respects_dependencies() {
        let chains = 64usize;
        let depth = 4usize;
        let master = chains * depth;
        let node_count = master + 1;
        let mut edges = Vec::new();
        for chain in 0..chains {
            let base = chain * depth;
            for level in 0..depth - 1 {
                edges.push((base + level, base + level + 1));
            }
            edges.push((base + depth - 1, master));
        }
        let dag = build_dag(node_count, &edges);
        let mut predecessors = vec![Vec::new(); node_count];
        for &(from, to) in &edges {
            predecessors[to].push(from);
        }

        for worker_count in [0usize, 1, 3, 7] {
            let pool = AudioWorkerPool::new(worker_count);
            let mut scratch = DagRunScratch::new(node_count);
            let counts: Vec<AtomicUsize> = (0..node_count).map(|_| AtomicUsize::new(0)).collect();
            let done: Vec<AtomicBool> = (0..node_count).map(|_| AtomicBool::new(false)).collect();
            pool.execute_dag(
                dag.node_count,
                &dag.roots,
                &dag.initial_indegrees,
                &dag.child_offsets,
                &dag.child_indices,
                &mut scratch,
                &|node: usize| {
                    for &pred in &predecessors[node] {
                        assert!(
                            done[pred].load(Ordering::Acquire),
                            "node {node} ran before predecessor {pred}"
                        );
                    }
                    counts[node].fetch_add(1, Ordering::AcqRel);
                    for _ in 0..4 {
                        std::hint::spin_loop();
                    }
                    done[node].store(true, Ordering::Release);
                },
            );
            for node in 0..node_count {
                assert_eq!(
                    counts[node].load(Ordering::Acquire),
                    1,
                    "node {node} ran wrong number of times with {worker_count} workers"
                );
                assert!(
                    done[node].load(Ordering::Acquire),
                    "node {node} did not finish with {worker_count} workers"
                );
            }
        }
    }

    #[test]
    fn diamond_disconnected_and_deep_chain_run_once() {
        {
            let dag = build_dag(4, &[(0, 1), (0, 2), (1, 3), (2, 3)]);
            let pool = AudioWorkerPool::new(3);
            let mut scratch = DagRunScratch::new(4);
            let counts: Vec<AtomicUsize> = (0..4).map(|_| AtomicUsize::new(0)).collect();
            let done: Vec<AtomicBool> = (0..4).map(|_| AtomicBool::new(false)).collect();
            pool.execute_dag(
                dag.node_count,
                &dag.roots,
                &dag.initial_indegrees,
                &dag.child_offsets,
                &dag.child_indices,
                &mut scratch,
                &|node: usize| {
                    match node {
                        1 | 2 => assert!(done[0].load(Ordering::Acquire)),
                        3 => {
                            assert!(done[1].load(Ordering::Acquire));
                            assert!(done[2].load(Ordering::Acquire));
                        }
                        _ => {}
                    }
                    counts[node].fetch_add(1, Ordering::AcqRel);
                    done[node].store(true, Ordering::Release);
                },
            );
            for (node, counter) in counts.iter().enumerate() {
                assert_eq!(counter.load(Ordering::Acquire), 1);
                assert!(done[node].load(Ordering::Acquire));
            }
        }
        {
            // Disconnected components: 0 -> 1 and 2 -> 3.
            let dag = build_dag(4, &[(0, 1), (2, 3)]);
            let pool = AudioWorkerPool::new(3);
            let mut scratch = DagRunScratch::new(4);
            let counts: Vec<AtomicUsize> = (0..4).map(|_| AtomicUsize::new(0)).collect();
            pool.execute_dag(
                dag.node_count,
                &dag.roots,
                &dag.initial_indegrees,
                &dag.child_offsets,
                &dag.child_indices,
                &mut scratch,
                &|node: usize| {
                    counts[node].fetch_add(1, Ordering::AcqRel);
                },
            );
            for counter in &counts {
                assert_eq!(counter.load(Ordering::Acquire), 1);
            }
        }
        {
            // Deep chain of depth 128 must execute strictly in order.
            let nodes = 128usize;
            let edges: Vec<(usize, usize)> = (0..nodes - 1).map(|i| (i, i + 1)).collect();
            let dag = build_dag(nodes, &edges);
            let pool = AudioWorkerPool::new(3);
            let mut scratch = DagRunScratch::new(nodes);
            let next = AtomicUsize::new(0);
            pool.execute_dag(
                dag.node_count,
                &dag.roots,
                &dag.initial_indegrees,
                &dag.child_offsets,
                &dag.child_indices,
                &mut scratch,
                &|node: usize| {
                    let expected = next.fetch_add(1, Ordering::AcqRel);
                    assert_eq!(node, expected, "chain executed out of order");
                },
            );
            assert_eq!(next.load(Ordering::Acquire), nodes);
        }
    }

    #[test]
    fn empty_and_single_node_graphs() {
        let pool = AudioWorkerPool::new(3);
        let called = AtomicUsize::new(0);
        let mut empty = DagRunScratch::new(0);
        pool.execute_dag(0, &[], &[], &[0], &[], &mut empty, &|_| {
            called.fetch_add(1, Ordering::Relaxed);
        });
        assert_eq!(called.load(Ordering::Acquire), 0);

        let mut scratch = DagRunScratch::new(4);
        pool.execute_dag(
            4,
            &[],
            &[1, 1, 1, 1],
            &[0, 0, 0, 0, 0],
            &[],
            &mut scratch,
            &|_| {
                called.fetch_add(1, Ordering::Relaxed);
            },
        );
        assert_eq!(called.load(Ordering::Acquire), 0);

        for worker_count in [0usize, 3] {
            let pool = AudioWorkerPool::new(worker_count);
            let mut scratch = DagRunScratch::new(1);
            let count = AtomicUsize::new(0);
            pool.execute_dag(1, &[0], &[0], &[0, 0], &[], &mut scratch, &|node: usize| {
                assert_eq!(node, 0);
                count.fetch_add(1, Ordering::AcqRel);
            });
            assert_eq!(count.load(Ordering::Acquire), 1);
        }
    }

    #[test]
    fn scratch_reuse_across_500_varying_blocks() {
        const MAX_NODES: usize = 48;
        let pool = AudioWorkerPool::new(2);
        let mut scratch = DagRunScratch::new(MAX_NODES);
        let counts: Vec<AtomicUsize> = (0..MAX_NODES).map(|_| AtomicUsize::new(0)).collect();

        for block in 0..500usize {
            for counter in &counts {
                counter.store(0, Ordering::Relaxed);
            }
            let active = 1 + (block % MAX_NODES);
            let mut edges = Vec::new();
            for node in 0..active.saturating_sub(1) {
                edges.push((node, node + 1));
            }
            for node in active..MAX_NODES.saturating_sub(1) {
                edges.push((node, node + 1));
            }
            let dag = build_dag(MAX_NODES, &edges);
            // Only traverse the first (active) component; the second
            // component's root is indegree 0 but intentionally omitted.
            pool.execute_dag(
                MAX_NODES,
                &[0],
                &dag.initial_indegrees,
                &dag.child_offsets,
                &dag.child_indices,
                &mut scratch,
                &|node: usize| {
                    counts[node].fetch_add(1, Ordering::AcqRel);
                },
            );
            for (node, counter) in counts.iter().enumerate() {
                let expected = usize::from(node < active);
                assert_eq!(
                    counter.load(Ordering::Acquire),
                    expected,
                    "block {block} active {active} node {node}"
                );
            }
        }
    }

    #[test]
    fn rapid_pool_create_execute_drop_stress() {
        let mut edges = Vec::new();
        for node in 1..63 {
            edges.push((0, node));
            edges.push((node, 63));
        }
        let dag = build_dag(64, &edges);
        for _ in 0..20 {
            let pool = AudioWorkerPool::new(3);
            let mut scratch = DagRunScratch::new(64);
            let executed = AtomicUsize::new(0);
            for _ in 0..4 {
                executed.store(0, Ordering::Relaxed);
                pool.execute_dag(
                    dag.node_count,
                    &dag.roots,
                    &dag.initial_indegrees,
                    &dag.child_offsets,
                    &dag.child_indices,
                    &mut scratch,
                    &|_| {
                        executed.fetch_add(1, Ordering::Relaxed);
                    },
                );
                assert_eq!(executed.load(Ordering::Acquire), 64);
            }
            drop(pool);
        }
    }

    #[test]
    fn task_panic_wakes_waiters_and_pool_recovers() {
        let dag = build_dag(4, &[(0, 1), (0, 2), (1, 3), (2, 3)]);
        let pool = AudioWorkerPool::new(3);
        let mut scratch = DagRunScratch::new(4);
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            pool.execute_dag(
                dag.node_count,
                &dag.roots,
                &dag.initial_indegrees,
                &dag.child_offsets,
                &dag.child_indices,
                &mut scratch,
                &|node: usize| {
                    if node == 0 {
                        panic!("synthetic task failure");
                    }
                },
            );
        }));
        assert!(result.is_err());

        let count = AtomicUsize::new(0);
        pool.execute_dag(1, &[0], &[0], &[0, 0], &[], &mut scratch, &|_| {
            count.fetch_add(1, Ordering::Relaxed);
        });
        assert_eq!(count.load(Ordering::Acquire), 1);
    }

    #[test]
    fn invalid_child_edges_panic_cleanly_and_pool_recovers() {
        let pool = AudioWorkerPool::new(3);
        let mut scratch = DagRunScratch::new(4);
        let task = |_: usize| {};

        // Child index beyond node_count.
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            pool.execute_dag(
                4,
                &[0],
                &[0, 0, 0, 0],
                &[0, 1, 1, 1, 1],
                &[99],
                &mut scratch,
                &task,
            );
        }));
        assert!(result.is_err());

        // child_offsets end exceeds child_indices length.
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            pool.execute_dag(
                4,
                &[0],
                &[0, 0, 0, 0],
                &[0, 5, 5, 5, 5],
                &[1],
                &mut scratch,
                &task,
            );
        }));
        assert!(result.is_err());

        // child_offsets start > end.
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            pool.execute_dag(
                4,
                &[0],
                &[0, 1, 1, 1, 1],
                &[0, 1, 0, 0, 0],
                &[1],
                &mut scratch,
                &task,
            );
        }));
        assert!(result.is_err());

        // Pool and scratch remain usable after clean panic unwinding.
        let count = AtomicUsize::new(0);
        pool.execute_dag(1, &[0], &[0], &[0, 0], &[], &mut scratch, &|_| {
            count.fetch_add(1, Ordering::Relaxed);
        });
        assert_eq!(count.load(Ordering::Acquire), 1);
    }

    #[test]
    fn worker_config_invokes_lifecycle_hooks_and_handles_priority_and_preemption() {
        use super::{AudioThreadPriority, AudioWorkerConfig};
        use std::sync::Arc;

        // 1. Normal priority runs zero RT promotions and invokes start/exit hooks for every worker.
        let started = Arc::new(AtomicUsize::new(0));
        let exited = Arc::new(AtomicUsize::new(0));
        let started_mask = Arc::new(AtomicUsize::new(0));
        let exited_mask = Arc::new(AtomicUsize::new(0));
        {
            let s = Arc::clone(&started);
            let sm = Arc::clone(&started_mask);
            let e = Arc::clone(&exited);
            let em = Arc::clone(&exited_mask);
            let cfg = AudioWorkerConfig::normal(3)
                .with_period_us(2_667)
                .with_on_worker_start(Arc::new(move |idx| {
                    s.fetch_add(1, Ordering::AcqRel);
                    sm.fetch_or(1usize << idx, Ordering::AcqRel);
                }))
                .with_on_worker_exit(Arc::new(move |idx| {
                    e.fetch_add(1, Ordering::AcqRel);
                    em.fetch_or(1usize << idx, Ordering::AcqRel);
                }));
            assert_eq!(cfg.priority, AudioThreadPriority::Normal);
            let pool = AudioWorkerPool::with_config(cfg);
            assert_eq!(pool.worker_count(), 3);
            assert_eq!(pool.realtime_worker_count(), 0);
            assert_eq!(started.load(Ordering::Acquire), 3);
            assert_eq!(started_mask.load(Ordering::Acquire), 0b111);

            // Simulate a preempted worker mid-node (1 ms sleep) while caller waits via spin-then-yield.
            let mut scratch = DagRunScratch::new(4);
            let ran = AtomicUsize::new(0);
            pool.execute_dag(
                4,
                &[0, 1, 2, 3],
                &[0, 0, 0, 0],
                &[0, 0, 0, 0, 0],
                &[],
                &mut scratch,
                &|node| {
                    if node == 3 {
                        std::thread::sleep(std::time::Duration::from_millis(1));
                    }
                    ran.fetch_add(1, Ordering::AcqRel);
                },
            );
            assert_eq!(ran.load(Ordering::Acquire), 4);
        }
        assert_eq!(exited.load(Ordering::Acquire), 3);
        assert_eq!(exited_mask.load(Ordering::Acquire), 0b111);

        // 2. Realtime config never panics even without root/RT privileges and reports bounded count.
        let rt_pool = AudioWorkerPool::with_config(AudioWorkerConfig::realtime(2));
        assert_eq!(rt_pool.worker_count(), 2);
        assert!(rt_pool.realtime_worker_count() <= 2);
    }
}
