//! Standalone `manifold-tape.wasm` host ABI for [`crate::tape_deck::TapeDeck`]
//! (moved out of core `manifold.wasm`). All DSP and loop/capture state live in `tape_deck`.

use crate::tape_deck::{CaptureSource, MATRIX_STEPS, TapeDeck};
use std::cell::RefCell;

const TRANSFER_FRAMES: usize = 4096;
const MAX_PEAK_FLOATS: usize = 9 * 256;

struct TapeUpload {
    track_index: usize,
    total_frames: usize,
    left: Vec<f32>,
    right: Vec<f32>,
    copied: usize,
    bars: f32,
    gain: f32,
}

struct TapeWorkletHost {
    deck: TapeDeck,
    capacity: usize,
    input: Vec<f32>,
    output: Vec<f32>,
    transfer: Vec<f32>,
    peaks: Vec<f32>,
    upload: Option<TapeUpload>,
}

thread_local! {
    static TAPE: RefCell<Option<TapeWorkletHost>> = const { RefCell::new(None) };
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_tape_prepare(
    sample_rate: f32,
    capacity: u32,
    capture_seconds: f32,
    track_count: u32,
) -> u32 {
    if !sample_rate.is_finite()
        || !(8_000.0..=192_000.0).contains(&sample_rate)
        || !(1..=2048).contains(&capacity)
        || track_count == 0
    {
        return 0;
    }
    let cap = capacity as usize;
    let deck = TapeDeck::new(sample_rate, capture_seconds, track_count as usize);
    TAPE.with(|slot| {
        *slot.borrow_mut() = Some(TapeWorkletHost {
            deck,
            capacity: cap,
            input: vec![0.0; cap * 2],
            output: vec![0.0; cap * 2],
            transfer: vec![0.0; TRANSFER_FRAMES * 2],
            peaks: vec![0.0; MAX_PEAK_FLOATS],
            upload: None,
        });
    });
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_tape_input_ptr() -> *mut f32 {
    TAPE.with(|slot| {
        slot.borrow_mut()
            .as_mut()
            .map_or(std::ptr::null_mut(), |h| h.input.as_mut_ptr())
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_tape_output_ptr() -> *const f32 {
    TAPE.with(|slot| {
        slot.borrow()
            .as_ref()
            .map_or(std::ptr::null(), |h| h.output.as_ptr())
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_tape_transfer_ptr() -> *mut f32 {
    TAPE.with(|slot| {
        slot.borrow_mut()
            .as_mut()
            .map_or(std::ptr::null_mut(), |h| h.transfer.as_mut_ptr())
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_tape_transfer_capacity() -> u32 {
    TRANSFER_FRAMES as u32
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_tape_peaks_ptr() -> *const f32 {
    TAPE.with(|slot| {
        slot.borrow()
            .as_ref()
            .map_or(std::ptr::null(), |h| h.peaks.as_ptr())
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_tape_process(frames: u32) -> u32 {
    TAPE.with(|slot| {
        let mut slot = slot.borrow_mut();
        let Some(host) = slot.as_mut() else {
            return 0;
        };
        let n = frames as usize;
        if n > host.capacity {
            return 0;
        }
        let (in_l, in_r) = host.input.split_at(host.capacity);
        let (out_l, out_r) = host.output.split_at_mut(host.capacity);
        host.deck
            .process([&in_l[..n], &in_r[..n]], [&mut out_l[..n], &mut out_r[..n]]);
        1
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_tape_load_begin(
    track_index: u32,
    total_frames: u32,
    bars: f32,
    gain: f32,
) -> u32 {
    TAPE.with(|slot| {
        let mut slot = slot.borrow_mut();
        let Some(host) = slot.as_mut() else {
            return 0;
        };
        let idx = track_index as usize;
        if idx >= host.deck.track_count() {
            return 0;
        }
        let total = total_frames as usize;
        host.upload = Some(TapeUpload {
            track_index: idx,
            total_frames: total,
            left: vec![0.0; total],
            right: vec![0.0; total],
            copied: 0,
            bars,
            gain,
        });
        1
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_tape_load_chunk(frames: u32) -> u32 {
    TAPE.with(|slot| {
        let mut slot = slot.borrow_mut();
        let Some(host) = slot.as_mut() else {
            return 0;
        };
        let Some(up) = host.upload.as_mut() else {
            return 0;
        };
        let n = (frames as usize).min(TRANSFER_FRAMES);
        if up.copied + n > up.total_frames {
            return 0;
        }
        let (src_l, src_r) = host.transfer.split_at(TRANSFER_FRAMES);
        up.left[up.copied..up.copied + n].copy_from_slice(&src_l[..n]);
        up.right[up.copied..up.copied + n].copy_from_slice(&src_r[..n]);
        up.copied += n;
        1
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_tape_load_finish() -> u32 {
    TAPE.with(|slot| {
        let mut slot = slot.borrow_mut();
        let Some(host) = slot.as_mut() else {
            return 0;
        };
        let Some(up) = host.upload.take() else {
            return 0;
        };
        u32::from(
            host.deck
                .load_track(up.track_index, up.left, up.right, up.bars, up.gain),
        )
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_tape_finish_reel(bpm: f32, autoplay: u32) -> u32 {
    TAPE.with(|slot| {
        let mut slot = slot.borrow_mut();
        let Some(host) = slot.as_mut() else {
            return 0;
        };
        host.deck.finish_reel_load(bpm, autoplay != 0);
        1
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_tape_play() {
    TAPE.with(|s| {
        if let Some(h) = s.borrow_mut().as_mut() {
            h.deck.play();
        }
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_tape_pause() {
    TAPE.with(|s| {
        if let Some(h) = s.borrow_mut().as_mut() {
            h.deck.pause();
        }
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_tape_set_speed(speed: f32) {
    TAPE.with(|s| {
        if let Some(h) = s.borrow_mut().as_mut() {
            h.deck.set_speed(speed);
        }
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_tape_set_bpm(bpm: f32, tape_linked: u32) {
    TAPE.with(|s| {
        if let Some(h) = s.borrow_mut().as_mut() {
            h.deck.set_bpm(bpm, tape_linked != 0);
        }
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_tape_set_track_gain(track_index: u32, gain: f32) {
    TAPE.with(|s| {
        if let Some(h) = s.borrow_mut().as_mut() {
            h.deck.set_track_gain(track_index as usize, gain);
        }
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_tape_clear_track(track_index: u32) {
    TAPE.with(|s| {
        if let Some(h) = s.borrow_mut().as_mut() {
            h.deck.clear_track(track_index as usize);
        }
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_tape_clear_all(bpm: f32) {
    TAPE.with(|s| {
        if let Some(h) = s.borrow_mut().as_mut() {
            h.deck.clear_all(bpm);
        }
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_tape_set_capture_source(track_or_neg1: i32) {
    TAPE.with(|s| {
        if let Some(h) = s.borrow_mut().as_mut() {
            let src = if track_or_neg1 < 0 {
                CaptureSource::External
            } else {
                CaptureSource::Track(track_or_neg1 as usize)
            };
            h.deck.set_capture_source(src);
        }
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_tape_scrub_start() {
    TAPE.with(|s| {
        if let Some(h) = s.borrow_mut().as_mut() {
            h.deck.scrub_start();
        }
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_tape_scrub_velocity(vel: f32) {
    TAPE.with(|s| {
        if let Some(h) = s.borrow_mut().as_mut() {
            h.deck.scrub_velocity(vel);
        }
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_tape_scrub_end(has_release: u32, release_vel: f32) {
    TAPE.with(|s| {
        if let Some(h) = s.borrow_mut().as_mut() {
            h.deck.scrub_end(if has_release != 0 {
                Some(release_vel)
            } else {
                None
            });
        }
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_tape_matrix_step_beats(step_beats: f32) {
    TAPE.with(|s| {
        if let Some(h) = s.borrow_mut().as_mut()
            && step_beats.is_finite()
        {
            h.deck.matrix_mut().step_beats = step_beats.clamp(0.125, 2.0);
        }
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_tape_matrix_cell(
    step: u32,
    shuffle_on: u32,
    shuffle_slot: u32,
    repeat_on: u32,
    rev_on: u32,
    warp_on: u32,
) {
    let idx = step as usize;
    if idx >= MATRIX_STEPS {
        return;
    }
    TAPE.with(|s| {
        if let Some(h) = s.borrow_mut().as_mut() {
            let m = h.deck.matrix_mut();
            m.shuffle_on[idx] = shuffle_on != 0;
            m.shuffle_map[idx] = (shuffle_slot as usize % MATRIX_STEPS) as u8;
            m.repeat_on[idx] = repeat_on != 0;
            m.rev_on[idx] = rev_on != 0;
            m.warp_on[idx] = warp_on != 0;
        }
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_tape_first_loop_start() {
    TAPE.with(|s| {
        if let Some(h) = s.borrow_mut().as_mut() {
            h.deck.first_loop_start();
        }
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_tape_first_loop_stop(track_index: u32, target_bpm: f32) -> f32 {
    TAPE.with(|s| {
        let mut s = s.borrow_mut();
        let Some(h) = s.as_mut() else {
            return 0.0;
        };
        h.deck
            .first_loop_stop(track_index as usize, target_bpm)
            .map_or(0.0, |(_, bars)| bars)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_tape_commit_bars(track_index: u32, bars: f32, overdub: u32) -> f32 {
    TAPE.with(|s| {
        let mut s = s.borrow_mut();
        let Some(h) = s.as_mut() else {
            return 0.0;
        };
        h.deck
            .commit_bars(track_index as usize, bars, overdub != 0)
            .unwrap_or(0.0)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_tape_compute_capture_strips(bins: u32) -> u32 {
    let b = (bins as usize).min(256);
    if b == 0 {
        return 0;
    }
    TAPE.with(|s| {
        let mut s = s.borrow_mut();
        let Some(h) = s.as_mut() else {
            return 0;
        };
        h.deck.fill_capture_strips(b, &mut h.peaks);
        (9 * b) as u32
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_tape_compute_track_peaks(track_index: u32, bins: u32) -> u32 {
    let b = (bins as usize).min(MAX_PEAK_FLOATS);
    if b == 0 {
        return 0;
    }
    TAPE.with(|s| {
        let mut s = s.borrow_mut();
        let Some(h) = s.as_mut() else {
            return 0;
        };
        if let Some(tr) = h.deck.track(track_index as usize) {
            tr.write_peaks(&mut h.peaks[..b]);
            b as u32
        } else {
            0
        }
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_tape_pos_norm() -> f32 {
    TAPE.with(|s| s.borrow().as_ref().map_or(0.0, |h| h.deck.pos_norm()))
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_tape_velocity() -> f32 {
    TAPE.with(|s| s.borrow().as_ref().map_or(0.0, |h| h.deck.velocity()))
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_tape_step_idx() -> u32 {
    TAPE.with(|s| {
        s.borrow()
            .as_ref()
            .map_or(0, |h| h.deck.step_index() as u32)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_tape_bpm() -> f32 {
    TAPE.with(|s| s.borrow().as_ref().map_or(110.0, |h| h.deck.bpm()))
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_tape_first_loop_sec() -> f32 {
    TAPE.with(|s| {
        s.borrow()
            .as_ref()
            .map_or(0.0, |h| h.deck.first_loop_seconds())
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_tape_track_rms(track_index: u32) -> f32 {
    TAPE.with(|s| {
        s.borrow()
            .as_ref()
            .and_then(|h| h.deck.track(track_index as usize))
            .map_or(0.0, |tr| tr.rms())
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_tape_track_pos_norm(track_index: u32) -> f32 {
    TAPE.with(|s| {
        s.borrow()
            .as_ref()
            .and_then(|h| h.deck.track(track_index as usize))
            .map_or(0.0, |tr| tr.pos_norm())
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_tape_track_bars(track_index: u32) -> f32 {
    TAPE.with(|s| {
        s.borrow()
            .as_ref()
            .and_then(|h| h.deck.track(track_index as usize))
            .map_or(0.0, |tr| tr.bars())
    })
}
