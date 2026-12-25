//! Shared by two independent, single-test integration binaries.
//! The test harness can allocate while the pool runs. Mark the caller and
//! every worker at startup instead of counting unrelated process threads.
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::hint::black_box;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use manifold_core::graph::{AudioWorkerConfig, AudioWorkerPool};

static ARMED: AtomicBool = AtomicBool::new(false);
// Slot zero belongs to the caller. The parallel plan uses four workers,
// and the direct DAG test uses three.
static COUNTERS: [Counter; 5] = [const {
    Counter {
        allocations: AtomicUsize::new(0),
        frees: AtomicUsize::new(0),
    }
}; 5];

struct Counter {
    allocations: AtomicUsize,
    frees: AtomicUsize,
}

thread_local! {
    static PARTICIPANT: Cell<Option<&'static Counter>> = const { Cell::new(None) };
}

struct CountingAllocator;

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

fn record(select: fn(&Counter) -> &AtomicUsize) {
    if ARMED.load(Ordering::Relaxed) {
        let _ = PARTICIPANT.try_with(|local| {
            if let Some(c) = local.get() {
                select(c).fetch_add(1, Ordering::Relaxed);
            }
        });
    }
}

unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        record(|c| &c.allocations);
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        record(|c| &c.allocations);
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        record(|c| &c.allocations);
        unsafe { System.realloc(ptr, layout, new_size) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        record(|c| &c.frees);
        unsafe { System.dealloc(ptr, layout) }
    }
}

fn register(slot: usize) {
    PARTICIPANT.set(Some(&COUNTERS[slot]));
    // Positive control on each participating thread. The worker hook runs
    // before the pool announces readiness, even for workers that never steal.
    drop(black_box(Box::new(black_box(slot))));
}

pub fn measured_pool(workers: usize) -> AudioWorkerPool {
    assert!(workers < COUNTERS.len());
    start();
    register(0);
    let mut config = AudioWorkerConfig::realtime(workers);
    config.on_worker_start = Some(Arc::new(|index| register(index + 1)));
    let pool = AudioWorkerPool::with_config(config);
    ARMED.store(false, Ordering::SeqCst);
    // Worker hooks contain a panic boundary. Verify their evidence here
    // on the caller instead of asserting inside the hooks.
    for (slot, counter) in COUNTERS[..=workers].iter().enumerate() {
        assert!(
            counter.allocations.load(Ordering::SeqCst) > 0,
            "missed allocation on participant {slot}"
        );
        assert!(
            counter.frees.load(Ordering::SeqCst) > 0,
            "missed free on participant {slot}"
        );
    }
    pool
}

pub fn start() {
    for counter in &COUNTERS {
        counter.allocations.store(0, Ordering::Release);
        counter.frees.store(0, Ordering::Release);
    }
    ARMED.store(true, Ordering::SeqCst);
}

pub fn stop() -> (usize, usize) {
    ARMED.store(false, Ordering::SeqCst);
    COUNTERS.iter().fold((0, 0), |(allocs, frees), c| {
        (
            allocs + c.allocations.load(Ordering::SeqCst),
            frees + c.frees.load(Ordering::SeqCst),
        )
    })
}
