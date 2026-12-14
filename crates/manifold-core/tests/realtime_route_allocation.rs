use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use manifold_core::graph::{Connection, GraphDescription, GraphError, NodeKind, NodeSpec};

thread_local! {
    static ALLOCATIONS: Cell<Option<usize>> = const { Cell::new(None) };
    static DEALLOCATIONS: Cell<usize> = const { Cell::new(0) };
}

struct CountingAllocator;

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

impl CountingAllocator {
    fn record() {
        let _ = ALLOCATIONS.try_with(|count| {
            if let Some(value) = count.get() {
                count.set(Some(value + 1));
            }
        });
    }
}

unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        Self::record();
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        Self::record();
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        Self::record();
        unsafe { System.realloc(ptr, layout, new_size) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        if ALLOCATIONS.try_with(Cell::get).ok().flatten().is_some() {
            DEALLOCATIONS.with(|count| count.set(count.get() + 1));
        }
        unsafe { System.dealloc(ptr, layout) }
    }
}

fn edge(from: u64, to: u64) -> Connection {
    Connection {
        from,
        output_port: 0,
        to,
        input_port: 0,
    }
}

#[test]
fn backward_live_routes_and_audio_blocks_do_not_allocate() {
    let graph = GraphDescription {
        nodes: vec![
            NodeSpec {
                id: 1,
                kind: NodeKind::InputRaw,
            },
            NodeSpec {
                id: 2,
                kind: NodeKind::Gain { gain: 0.5 },
            },
            NodeSpec {
                id: 3,
                kind: NodeKind::Output,
            },
            NodeSpec {
                id: 4,
                kind: NodeKind::Gain { gain: 0.8 },
            },
            NodeSpec {
                id: 5,
                kind: NodeKind::Gain { gain: 0.5 },
            },
        ],
        connections: vec![edge(1, 2), edge(2, 3), edge(1, 4), edge(4, 5)],
    };
    let mut plan = graph.compile_patchable(48_000.0, 128).unwrap();
    let input = [1.0; 128];
    let mut left = [0.0; 128];
    let mut right = [0.0; 128];
    // Initialize the counter and exercise one edit before measuring runtime work.
    ALLOCATIONS.with(|count| count.set(None));
    plan.set_route(2, 0, Some(5)).unwrap();
    plan.set_route(2, 0, Some(1)).unwrap();

    ALLOCATIONS.with(|count| count.set(Some(0)));
    for _ in 0..32 {
        plan.set_route(2, 0, Some(5)).unwrap();
        plan.process([&input, &input], [&mut left, &mut right]);
        assert!((left[127] - 0.2).abs() < 1e-6);
        assert_eq!(plan.set_route(5, 0, Some(2)), Err(GraphError::Cycle));
        plan.set_route(2, 0, Some(1)).unwrap();
        plan.process([&input, &input], [&mut left, &mut right]);
        assert!((left[127] - 0.5).abs() < 1e-6);
    }
    let allocations = ALLOCATIONS.with(|count| count.replace(None).unwrap());
    assert_eq!(allocations, 0, "audio block or backward route allocated");
}
