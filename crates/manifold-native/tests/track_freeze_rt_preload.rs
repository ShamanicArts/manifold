use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use manifold_core::graph::{Connection, GraphDescription, NodeKind, NodeSpec};
use manifold_native::track_freeze::{FrozenProcessor, FrozenTrack, TrackFreezeError, freeze_track};
use manifold_native::{NativeProcessor, OfflineBounceConfig, SampleEncoding, TailPolicy};

thread_local! {
    static THREAD_ALLOCATIONS: Cell<usize> = const { Cell::new(0) };
}

struct CountingAllocator;

unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let ptr = unsafe { System.alloc(layout) };
        THREAD_ALLOCATIONS.with(|count| count.set(count.get() + 1));
        ptr
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) };
    }
}

#[global_allocator]
static GLOBAL_ALLOCATOR: CountingAllocator = CountingAllocator;

fn thread_allocations() -> usize {
    THREAD_ALLOCATIONS.with(|count| count.get())
}

static NEXT_TEST_DIR: AtomicU64 = AtomicU64::new(1);

struct TestDir {
    path: PathBuf,
}

impl TestDir {
    fn new(label: &str) -> Self {
        let base = std::env::var_os("CARGO_TARGET_TMPDIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/tmp"));
        let id = NEXT_TEST_DIR.fetch_add(1, Ordering::Relaxed);
        let path = base
            .join("manifold-native-freeze-rt")
            .join(format!("{label}-{}-{id}", std::process::id()));
        fs::create_dir_all(&path).expect("create test directory");
        Self { path }
    }

    fn dir(&self, name: &str) -> PathBuf {
        let path = self.path.join(name);
        fs::create_dir_all(&path).expect("create test cache dir");
        path
    }
}

impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn oscillator_graph() -> GraphDescription {
    GraphDescription {
        nodes: vec![
            NodeSpec {
                id: 1,
                kind: NodeKind::Oscillator {
                    frequency: 220.0,
                    amplitude: 0.4,
                    waveform: 0,
                },
            },
            NodeSpec {
                id: 2,
                kind: NodeKind::Output,
            },
        ],
        connections: vec![Connection {
            from: 1,
            to: 2,
            input_port: 0,
            output_port: 0,
        }],
    }
}

fn freeze_config(channels: u16, duration_frames: u64) -> OfflineBounceConfig {
    OfflineBounceConfig {
        sample_rate: 48_000,
        block_frames: 64,
        channels,
        encoding: SampleEncoding::Float32,
        duration_frames,
        tail_policy: TailPolicy::None,
        compensate_pdc: true,
        tempo_map: None,
        peak_base_bin_frames: 64,
    }
}

fn prepare_processor(config: &OfflineBounceConfig) -> NativeProcessor {
    NativeProcessor::prepare(
        &oscillator_graph(),
        config.sample_rate as f32,
        config.block_frames,
    )
    .expect("prepare oscillator processor")
}

trait FrozenPlayback {
    fn preload_for_rt(&mut self) -> Result<(), TrackFreezeError>;
    fn is_preloaded_for_rt(&self) -> bool;
    fn read_disk(
        &mut self,
        out_l: &mut [f32],
        out_r: &mut [f32],
    ) -> Result<usize, TrackFreezeError>;
    fn read_rt(&mut self, out_l: &mut [f32], out_r: &mut [f32]) -> Option<usize>;
    fn seek(&mut self, frame: u64);
    fn rewind(&mut self);
}

impl FrozenPlayback for FrozenTrack {
    fn preload_for_rt(&mut self) -> Result<(), TrackFreezeError> {
        FrozenTrack::preload_for_rt(self)
    }

    fn is_preloaded_for_rt(&self) -> bool {
        FrozenTrack::is_preloaded_for_rt(self)
    }

    fn read_disk(
        &mut self,
        out_l: &mut [f32],
        out_r: &mut [f32],
    ) -> Result<usize, TrackFreezeError> {
        FrozenTrack::read_frozen_block(self, out_l, out_r)
    }

    fn read_rt(&mut self, out_l: &mut [f32], out_r: &mut [f32]) -> Option<usize> {
        FrozenTrack::read_frozen_block_rt(self, out_l, out_r)
    }

    fn seek(&mut self, frame: u64) {
        FrozenTrack::seek_frozen_frame(self, frame);
    }

    fn rewind(&mut self) {
        FrozenTrack::rewind_frozen(self);
    }
}

impl FrozenPlayback for FrozenProcessor {
    fn preload_for_rt(&mut self) -> Result<(), TrackFreezeError> {
        FrozenProcessor::preload_for_rt(self)
    }

    fn is_preloaded_for_rt(&self) -> bool {
        FrozenProcessor::is_preloaded_for_rt(self)
    }

    fn read_disk(
        &mut self,
        out_l: &mut [f32],
        out_r: &mut [f32],
    ) -> Result<usize, TrackFreezeError> {
        FrozenProcessor::read_frozen_block(self, out_l, out_r)
    }

    fn read_rt(&mut self, out_l: &mut [f32], out_r: &mut [f32]) -> Option<usize> {
        FrozenProcessor::read_frozen_block_rt(self, out_l, out_r)
    }

    fn seek(&mut self, frame: u64) {
        FrozenProcessor::seek_frozen_frame(self, frame);
    }

    fn rewind(&mut self) {
        FrozenProcessor::rewind_frozen(self);
    }
}

fn assert_rt_matches_disk(
    disk: &mut impl FrozenPlayback,
    rt: &mut impl FrozenPlayback,
    total_frames: usize,
) {
    assert!(!disk.is_preloaded_for_rt());
    assert!(!rt.is_preloaded_for_rt());

    let mut left_a = vec![0.0_f32; 257];
    let mut right_a = vec![0.0_f32; 257];
    let mut left_b = vec![5.0_f32; 257];
    let mut right_b = vec![7.0_f32; 257];
    assert_eq!(
        rt.read_rt(&mut left_b, &mut right_b),
        None,
        "read_frozen_block_rt must return None before preload_for_rt"
    );
    assert!(left_b.iter().all(|&sample| sample == 0.0));
    assert!(right_b.iter().all(|&sample| sample == 0.0));

    rt.preload_for_rt().expect("preload frozen PCM");
    assert!(rt.is_preloaded_for_rt());
    assert!(!disk.is_preloaded_for_rt());

    type DiskRead<'a> = &'a mut dyn FnMut(&mut [f32], &mut [f32]) -> usize;
    type RtRead<'a> = &'a mut dyn FnMut(&mut [f32], &mut [f32]) -> Option<usize>;

    let mut saw_nonzero = false;
    let mut compare = |disk: DiskRead<'_>, rt: RtRead<'_>, frames: usize| {
        let disk_got = disk(&mut left_a[..frames], &mut right_a[..frames]);
        let rt_got = rt(&mut left_b[..frames], &mut right_b[..frames]);
        assert_eq!(rt_got, Some(disk_got));
        for index in 0..frames {
            assert_eq!(
                left_a[index].to_bits(),
                left_b[index].to_bits(),
                "left sample {index} differed"
            );
            assert_eq!(
                right_a[index].to_bits(),
                right_b[index].to_bits(),
                "right sample {index} differed"
            );
            saw_nonzero |= left_a[index] != 0.0 || right_a[index] != 0.0;
        }
    };

    // Sequential chunks, middle seek, rewind, tail partial block, and EOF.
    compare(
        &mut |l, r| disk.read_disk(l, r).unwrap(),
        &mut |l, r| rt.read_rt(l, r),
        64,
    );
    compare(
        &mut |l, r| disk.read_disk(l, r).unwrap(),
        &mut |l, r| rt.read_rt(l, r),
        37,
    );
    disk.seek(500);
    rt.seek(500);
    compare(
        &mut |l, r| disk.read_disk(l, r).unwrap(),
        &mut |l, r| rt.read_rt(l, r),
        100,
    );
    disk.rewind();
    rt.rewind();
    compare(
        &mut |l, r| disk.read_disk(l, r).unwrap(),
        &mut |l, r| rt.read_rt(l, r),
        128,
    );
    disk.seek(total_frames as u64 - 37);
    rt.seek(total_frames as u64 - 37);
    compare(
        &mut |l, r| disk.read_disk(l, r).unwrap(),
        &mut |l, r| rt.read_rt(l, r),
        100,
    );
    compare(
        &mut |l, r| disk.read_disk(l, r).unwrap(),
        &mut |l, r| rt.read_rt(l, r),
        64,
    );
    disk.seek(20);
    rt.seek(20);
    compare(
        &mut |l, r| disk.read_disk(l, r).unwrap(),
        &mut |l, r| rt.read_rt(l, r),
        1,
    );
    assert!(saw_nonzero, "frozen signal must contain audible samples");

    // The regular read_frozen_block path must also use preloaded RAM once loaded.
    disk.rewind();
    rt.rewind();
    let disk_got = disk
        .read_disk(&mut left_a[..64], &mut right_a[..64])
        .unwrap();
    let rt_got = rt.read_disk(&mut left_b[..64], &mut right_b[..64]).unwrap();
    assert_eq!(rt_got, disk_got);
    for index in 0..64 {
        assert_eq!(left_a[index].to_bits(), left_b[index].to_bits());
        assert_eq!(right_a[index].to_bits(), right_b[index].to_bits());
    }

    // Once preloaded, reads, seeks, and rewinds perform zero heap allocations.
    let mut stack_l = [0.0_f32; 220];
    let mut stack_r = [0.0_f32; 220];
    let mut checksum = 0.0_f32;
    let before = thread_allocations();
    rt.rewind();
    checksum += rt.read_rt(&mut stack_l[..64], &mut stack_r[..64]).unwrap() as f32;
    checksum += rt.read_rt(&mut stack_l[..37], &mut stack_r[..37]).unwrap() as f32;
    rt.seek(333);
    checksum += rt
        .read_rt(&mut stack_l[..128], &mut stack_r[..128])
        .unwrap() as f32;
    checksum += rt
        .read_disk(&mut stack_l[..64], &mut stack_r[..64])
        .unwrap() as f32;
    rt.rewind();
    checksum += rt.read_rt(&mut stack_l[..1], &mut stack_r[..1]).unwrap() as f32;
    rt.seek(total_frames as u64 + 50);
    checksum += rt.read_rt(&mut stack_l[..64], &mut stack_r[..64]).unwrap() as f32;
    let after = thread_allocations();
    assert_eq!(
        after,
        before,
        "preloaded RT reads/seek/rewind allocated {} times",
        after.saturating_sub(before)
    );
    assert!(checksum.is_finite());
}

#[test]
fn frozen_track_preload_matches_disk_across_seeks_and_allocates_zero() {
    let dir = TestDir::new("frozen-track-stereo");
    let cache = dir.dir("cache");
    let config = freeze_config(2, 1536);
    let graph_digest = b"rt-preload-track-v1";

    let mut disk = freeze_track(
        "rt-track",
        prepare_processor(&config).into_plan(),
        graph_digest,
        &config,
        &[],
        &cache,
    )
    .expect("freeze disk-backed track");
    let mut rt = freeze_track(
        "rt-track",
        prepare_processor(&config).into_plan(),
        graph_digest,
        &config,
        &[],
        &cache,
    )
    .expect("freeze preloaded track");
    assert_rt_matches_disk(&mut disk, &mut rt, config.duration_frames as usize);
    let _ = disk.unfreeze();
    let _ = rt.unfreeze();

    // Mono cache path duplicates the single channel to both outputs.
    let mono_dir = TestDir::new("frozen-track-mono");
    let mono_cache = mono_dir.dir("cache");
    let mono = freeze_config(1, 512);
    let mut mono_disk = freeze_track(
        "rt-mono",
        prepare_processor(&mono).into_plan(),
        b"rt-preload-mono-v1",
        &mono,
        &[],
        &mono_cache,
    )
    .expect("freeze mono disk track");
    let mut mono_rt = freeze_track(
        "rt-mono",
        prepare_processor(&mono).into_plan(),
        b"rt-preload-mono-v1",
        &mono,
        &[],
        &mono_cache,
    )
    .expect("freeze mono preloaded track");
    assert_rt_matches_disk(&mut mono_disk, &mut mono_rt, mono.duration_frames as usize);
    let _ = mono_disk.unfreeze();
    let _ = mono_rt.unfreeze();
}

#[test]
fn frozen_processor_preload_matches_disk_across_seeks_and_allocates_zero() {
    let dir = TestDir::new("frozen-processor-stereo");
    let cache = dir.dir("cache");
    let config = freeze_config(2, 1536);
    let graph_digest = b"rt-preload-processor-v1";

    let mut disk = FrozenProcessor::freeze(
        "rt-proc",
        prepare_processor(&config),
        graph_digest,
        &config,
        &[],
        &[],
        None,
        &cache,
    )
    .expect("freeze disk-backed processor");
    let mut rt = FrozenProcessor::freeze(
        "rt-proc",
        prepare_processor(&config),
        graph_digest,
        &config,
        &[],
        &[],
        None,
        &cache,
    )
    .expect("freeze preloaded processor");
    assert_rt_matches_disk(&mut disk, &mut rt, config.duration_frames as usize);
    let _ = disk.unfreeze();
    let _ = rt.unfreeze();

    let mono_dir = TestDir::new("frozen-processor-mono");
    let mono_cache = mono_dir.dir("cache");
    let mono = freeze_config(1, 512);
    let mut mono_disk = FrozenProcessor::freeze(
        "rt-mono-proc",
        prepare_processor(&mono),
        b"rt-preload-processor-mono-v1",
        &mono,
        &[],
        &[],
        None,
        &mono_cache,
    )
    .expect("freeze mono disk processor");
    let mut mono_rt = FrozenProcessor::freeze(
        "rt-mono-proc",
        prepare_processor(&mono),
        b"rt-preload-processor-mono-v1",
        &mono,
        &[],
        &[],
        None,
        &mono_cache,
    )
    .expect("freeze mono preloaded processor");
    assert_rt_matches_disk(&mut mono_disk, &mut mono_rt, mono.duration_frames as usize);
    let _ = mono_disk.unfreeze();
    let _ = mono_rt.unfreeze();
}
