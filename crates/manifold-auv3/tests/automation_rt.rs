use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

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

use manifold_auv3::*;
use std::ptr::{null, null_mut};

#[test]
fn starting_interrupting_and_finishing_ramps_never_allocate_or_free() {
    let inst = manifold_auv3_new();
    assert!(!inst.is_null());
    assert!(manifold_auv3_allocate(inst, 48000., 128));
    let mut info = unsafe { std::mem::zeroed::<ManifoldAuv3ParamInfo>() };
    assert!(
        (0..manifold_auv3_param_count(inst))
            .any(|i| manifold_auv3_param_info(inst, i, &mut info) && !info.discrete)
    );
    let change = ManifoldAuv3ParamEvent {
        sample_offset: 31,
        address: info.address,
        value: info.max_value,
    };
    let mut l = [0.; 128];
    let mut r = [0.; 128];
    DEALLOCATIONS.with(|n| n.set(0));
    ALLOCATIONS.with(|n| n.set(Some(0)));
    for _ in 0..4 {
        for (n, count) in [(64, 1), (97, 1), (3, 0), (128, 0), (64, 0)] {
            assert!(manifold_auv3_render_v2(
                inst,
                null(),
                null(),
                l.as_mut_ptr(),
                r.as_mut_ptr(),
                n,
                null(),
                null(),
                0,
                &change,
                count,
                &256,
                null_mut(),
                0,
                null_mut()
            ));
        }
    }
    let allocations = ALLOCATIONS.with(|n| n.replace(None).unwrap());
    let frees = DEALLOCATIONS.with(|n| n.get());
    manifold_auv3_deallocate(inst);
    manifold_auv3_free(inst);
    assert_eq!((allocations, frees), (0, 0));
}
