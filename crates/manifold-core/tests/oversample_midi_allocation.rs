//! The oversamplers and MIDI routing primitives run on the audio thread: their
//! process and event paths must never touch the heap.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use manifold_core::events::EventKind;
use manifold_core::midi_channel_split::MidiChannelSplit;
use manifold_core::midi_merge::MidiMerge;
use manifold_core::midi_note_router::MAX_OUTPUT_EVENTS;
use manifold_core::midi_note_split::MidiNoteSplit;
use manifold_core::midi_split::SplitEvents;
use manifold_core::oversample::{Oversampler2x, Oversampler4x};

thread_local! {
    static HEAP_CALLS: Cell<Option<usize>> = const { Cell::new(None) };
}

struct CountingAllocator;

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

fn record() {
    let _ = HEAP_CALLS.try_with(|count| {
        if let Some(value) = count.get() {
            count.set(Some(value + 1));
        }
    });
}

unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        record();
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        record();
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        record();
        unsafe { System.realloc(ptr, layout, new_size) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        record();
        unsafe { System.dealloc(ptr, layout) }
    }
}

fn heap_calls_during(work: impl FnOnce()) -> usize {
    HEAP_CALLS.with(|count| count.set(Some(0)));
    work();
    HEAP_CALLS.with(|count| count.replace(None).unwrap())
}

#[test]
fn oversampler_blocks_do_not_touch_the_heap() {
    let input: Vec<f32> = (0..1024).map(|n| (n as f32 * 0.07).sin() * 0.8).collect();
    let mut left = vec![0.0f32; 1024];
    let mut right = vec![0.0f32; 1024];
    let mut twice = Oversampler2x::new();
    let mut quad = Oversampler4x::new();
    let shaper = |l: f32, r: f32| ((8.0 * l).tanh(), (8.0 * r).tanh());

    let calls = heap_calls_during(|| {
        for block in [1usize, 64, 128, 512, 1024] {
            twice.process_block(
                [&input[..block], &input[..block]],
                [&mut left[..block], &mut right[..block]],
                shaper,
            );
            quad.process_block(
                [&input[..block], &input[..block]],
                [&mut left[..block], &mut right[..block]],
                shaper,
            );
        }
        let _ = quad.process_frame(0.5, -0.5, shaper);
        twice.reset();
        quad.reset();
    });
    assert_eq!(calls, 0);
}

#[test]
fn midi_routing_event_paths_do_not_touch_the_heap() {
    let mut merge = MidiMerge::new();
    let mut channel_split = MidiChannelSplit::new(0);
    let mut note_split = MidiNoteSplit::default();
    let mut out = [EventKind::AllNotesOff; MAX_OUTPUT_EVENTS];
    let mut split_out = SplitEvents::new();

    let calls = heap_calls_during(|| {
        for note in 30..90u8 {
            let press = EventKind::NoteOn {
                channel: note % 3,
                note,
                velocity: 100,
            };
            merge.handle(usize::from(note % 4), press, &mut out);
            channel_split.handle(press, &mut split_out);
            note_split.handle(press, &mut split_out);
        }
        // Mid-chord parameter changes and overflowing releases.
        channel_split.set_parameter(0, 1.0, &mut split_out);
        note_split.set_parameter(0, 72.0, &mut split_out);
        note_split.set_parameter(0, 31.0, &mut split_out);
        merge.handle(1, EventKind::AllNotesOff, &mut out);
        merge.release_all(&mut out);
        channel_split.handle(EventKind::AllNotesOff, &mut split_out);
        note_split.handle(EventKind::AllNotesOff, &mut split_out);
    });
    assert_eq!(calls, 0);
}
