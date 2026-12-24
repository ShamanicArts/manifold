//! Proves `AudioWorkerPool::execute_dag` performs zero heap allocations and
//! zero deallocations on every participating thread while executing a
//! 65-node parallel fan-out/fan-in DAG across 1,000 consecutive blocks.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use manifold_core::graph::{AudioWorkerPool, DagRunScratch};

static ARMED: AtomicBool = AtomicBool::new(false);
static ALLOCATIONS: AtomicUsize = AtomicUsize::new(0);
static DEALLOCATIONS: AtomicUsize = AtomicUsize::new(0);

struct CountingAllocator;

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

fn record_alloc() {
    if ARMED.load(Ordering::Relaxed) {
        ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
    }
}

fn record_dealloc() {
    if ARMED.load(Ordering::Relaxed) {
        DEALLOCATIONS.fetch_add(1, Ordering::Relaxed);
    }
}

unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        record_alloc();
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        record_alloc();
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        record_alloc();
        unsafe { System.realloc(ptr, layout, new_size) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        record_dealloc();
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[test]
fn execute_dag_is_zero_alloc_and_zero_dealloc() {
    const NODE_COUNT: usize = 65;
    const SINK: usize = NODE_COUNT - 1;
    const CALLS: usize = 1_000;

    let mut initial_indegrees = vec![0usize; NODE_COUNT];
    let mut edges = Vec::new();
    for node in 1..SINK {
        edges.push((0usize, node));
        initial_indegrees[node] += 1;
        edges.push((node, SINK));
        initial_indegrees[SINK] += 1;
    }
    let mut child_offsets = vec![0usize; NODE_COUNT + 1];
    for &(from, _) in &edges {
        child_offsets[from + 1] += 1;
    }
    for index in 0..NODE_COUNT {
        child_offsets[index + 1] += child_offsets[index];
    }
    let mut child_indices = vec![0usize; edges.len()];
    let mut cursor = child_offsets.clone();
    for &(from, to) in &edges {
        child_indices[cursor[from]] = to;
        cursor[from] += 1;
    }
    let roots = [0usize];

    let pool = AudioWorkerPool::new(3);
    let mut scratch = DagRunScratch::new(NODE_COUNT);
    let executed = AtomicUsize::new(0);
    let task = |_: usize| {
        executed.fetch_add(1, Ordering::Relaxed);
    };

    // Warm up worker wakeups and validate the graph before arming the counter.
    pool.execute_dag(
        NODE_COUNT,
        &roots,
        &initial_indegrees,
        &child_offsets,
        &child_indices,
        &mut scratch,
        &task,
    );
    assert_eq!(executed.load(Ordering::Acquire), NODE_COUNT);
    executed.store(0, Ordering::Release);

    ALLOCATIONS.store(0, Ordering::Release);
    DEALLOCATIONS.store(0, Ordering::Release);
    ARMED.store(true, Ordering::SeqCst);
    for _ in 0..CALLS {
        pool.execute_dag(
            NODE_COUNT,
            &roots,
            &initial_indegrees,
            &child_offsets,
            &child_indices,
            &mut scratch,
            &task,
        );
    }
    ARMED.store(false, Ordering::SeqCst);

    let allocations = ALLOCATIONS.load(Ordering::SeqCst);
    let deallocations = DEALLOCATIONS.load(Ordering::SeqCst);
    let total = executed.load(Ordering::Acquire);
    assert_eq!(
        total,
        NODE_COUNT * CALLS,
        "not every node executed every call"
    );
    assert_eq!(
        allocations, 0,
        "execute_dag allocated on the caller or a worker thread"
    );
    assert_eq!(
        deallocations, 0,
        "execute_dag deallocated on the caller or a worker thread"
    );
}
