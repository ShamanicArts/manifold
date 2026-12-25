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

use manifold_stream::{
    PageConfig, PageCursor, StreamError, StreamFormat, StreamIoConfig, StreamIoWorker,
    StreamReadBackend,
};
use std::time::{Duration, Instant};

struct Stereo;

impl StreamReadBackend for Stereo {
    fn format(&self) -> StreamFormat {
        StreamFormat {
            sample_rate: 48_000,
            channels: 2,
            total_frames: 8192,
            bits_per_sample: 32,
        }
    }
    fn read_interleaved(&mut self, start: u64, out: &mut [f32]) -> Result<usize, StreamError> {
        for (i, pair) in out.as_chunks_mut::<2>().0.iter_mut().enumerate() {
            let x = (start + i as u64) as f32;
            pair.copy_from_slice(&[x, -x]);
        }
        Ok(out.len() / 2)
    }
}

fn until(mut done: impl FnMut() -> bool) {
    let limit = Instant::now() + Duration::from_secs(10);
    while !done() {
        assert!(Instant::now() < limit, "worker did not acknowledge request");
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn worker_budget_reclamation_and_audio_path_no_allocation() {
    let worker = StreamIoWorker::new(StreamIoConfig {
        max_total_bytes: 3200,
        chunk_frames: 64,
        ..StreamIoConfig::default()
    })
    .unwrap();
    let config = PageConfig {
        pages: 4,
        pinned_attack_frames: 64,
    };
    let mut cache = worker.register_paged(Stereo, config).unwrap();
    assert!(cache.memory_bytes() >= 5 * 64 * 2 * 4);
    assert_eq!(worker.allocated_bytes(), cache.memory_bytes());
    assert!(matches!(
        worker.register_paged(Stereo, config),
        Err(StreamError::BudgetExceeded)
    ));
    assert_eq!(worker.allocated_bytes(), cache.memory_bytes());

    let mut voice = PageCursor::new(0..8192, 63., -1., true).unwrap();
    until(|| cache.attack_ready());
    let mut left = [0.; 64];
    let mut right = [0.; 64];
    DEALLOCATIONS.with(|n| n.set(0));
    ALLOCATIONS.with(|n| n.set(Some(0)));
    assert!(cache.prefetch(&[voice; 128], 64));
    let ready = cache
        .read_planar(&mut voice, &mut [&mut left, &mut right], 64)
        .unwrap();
    assert_eq!(ready.rendered, 64);
    assert_eq!(left[0], 63.);
    assert_eq!(right[63], 0.);
    for i in 0..128 {
        assert!(voice.seek(128. + i as f64 * 57.));
        assert!(voice.set_rate(if i % 2 == 0 { -0.5 } else { 4. }));
        cache.prefetch(&[voice], 64);
        cache
            .read_planar(&mut voice, &mut [&mut left, &mut right], 64)
            .unwrap();
    }
    let allocs = ALLOCATIONS.with(|n| n.replace(None));
    assert_eq!(allocs, Some(0));
    assert_eq!(DEALLOCATIONS.with(Cell::get), 0);

    assert!(voice.seek(5000.));
    assert!(voice.set_rate(-1.));
    until(|| cache.prefetch(&[voice], 64));
    let ready = cache
        .read_planar(&mut voice, &mut [&mut left, &mut right], 64)
        .unwrap();
    assert_eq!(ready.rendered, 64);
    assert_eq!(left[0], 5000.);
    assert_eq!(right[63], -4937.);
    drop(cache);
    until(|| worker.allocated_bytes() == 0);
    let cache = worker.register_paged(Stereo, config).unwrap();
    drop(worker);
    assert!(cache.is_closed());
}

#[test]
fn warped_prefetch_and_render_never_allocate_or_free() {
    use manifold_node::TempoMap;
    use manifold_stream::{PagedWarp, WarpMap, WarpMode, WarpRead};
    let worker = StreamIoWorker::new(StreamIoConfig {
        chunk_frames: 1024,
        ..StreamIoConfig::default()
    })
    .unwrap();
    let mut cache = worker
        .register_paged(
            Stereo,
            PageConfig {
                pages: 4,
                pinned_attack_frames: 2048,
            },
        )
        .unwrap();
    let mut warp = PagedWarp::new(2, 48000., 1024)
        .unwrap()
        .with_transients(vec![512], 128, 128)
        .unwrap();
    let map = WarpMap::from_bpm(120., 48000., 8192).unwrap();
    let span = TempoMap::constant(120., 4, 4)
        .unwrap()
        .span_for_block(0, 1024, 48000., None);
    let mut l = [0.; 1024];
    let mut r = l;
    until(|| cache.attack_ready());
    DEALLOCATIONS.with(|n| n.set(0));
    ALLOCATIONS.with(|n| n.set(Some(0)));
    for mode in [WarpMode::Varispeed, WarpMode::Wsola] {
        assert!(warp.prefetch(&mut cache, 1024, &span, &map, mode).unwrap());
        let report = warp
            .process_block(&mut cache, &mut [&mut l, &mut r], 1024, &span, &map, mode)
            .unwrap();
        assert_eq!(report, WarpRead::default());
        assert!(l[511] > 0.);
    }
    warp.reset();
    assert_eq!(ALLOCATIONS.with(|n| n.replace(None)), Some(0));
    assert_eq!(DEALLOCATIONS.with(Cell::get), 0);
}
