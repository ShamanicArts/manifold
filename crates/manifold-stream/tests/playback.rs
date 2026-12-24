mod common;

use common::TestDir;
use manifold_stream::{
    LoopPlaybackConfig, LoopedPlaybackStream, StreamIoConfig, StreamIoWorker, StreamWriteBackend,
    WavReader, WavSampleFormat, WavWriter,
};
use std::thread;
use std::time::Duration;

const SAMPLE_RATE: u32 = 48_000;
const CHANNELS: usize = 2;

fn write_float_wav(path: &std::path::Path, samples: &[f32], frames: usize) {
    let mut writer =
        WavWriter::create(path, SAMPLE_RATE, CHANNELS as u16, WavSampleFormat::Float32).unwrap();
    let written = writer.write_interleaved(samples).unwrap();
    assert_eq!(written, frames);
    writer.finalize().unwrap();
}

fn make_crossfade_test_signal(total_frames: usize, loop_start: usize, loop_end: usize) -> Vec<f32> {
    let loop_len = (loop_end - loop_start) as f64;
    let mut samples = Vec::with_capacity(total_frames * CHANNELS);
    for frame in 0..total_frames {
        let t = frame as f64 / f64::from(SAMPLE_RATE);
        let left = (2.0 * std::f64::consts::PI * 220.0 * t).sin() * 0.5;
        let right = if frame >= loop_start && frame < loop_end {
            // Linear ramp from +0.8 at loop_start to -0.8 at the last loop frame:
            // the cyclic wrap is a full -0.8 -> +0.8 jump that the equal-power
            // crossfade must smooth out.
            let position = (frame - loop_start) as f64 / (loop_len - 1.0);
            0.8 - 1.6 * position
        } else {
            (2.0 * std::f64::consts::PI * 220.0 * t + 0.7).sin() * 0.3
        };
        samples.push(left as f32);
        samples.push(right as f32);
    }
    samples
}

#[test]
fn looped_playback_fifty_wraps_equal_power_crossfade_zero_underruns() {
    let dir = TestDir::new("playback-fifty-wraps");
    let path = dir.path("loop-source.wav");
    let total_frames = SAMPLE_RATE as usize * 2;
    let loop_start = 12_000usize;
    let loop_end = loop_start + 4_096;
    let samples = make_crossfade_test_signal(total_frames, loop_start, loop_end);
    write_float_wav(&path, &samples, total_frames);

    let worker = StreamIoWorker::new(StreamIoConfig::default()).unwrap();
    let config = LoopPlaybackConfig {
        loop_start: loop_start as u64,
        loop_end: loop_end as u64,
        crossfade_frames: 64,
        enabled: true,
    };
    let mut stream = LoopedPlaybackStream::from_backends(
        &worker,
        WavReader::open(&path).unwrap(),
        WavReader::open(&path).unwrap(),
        config,
    )
    .unwrap();
    assert!(
        stream.wait_for_prefill(Duration::from_secs(5)),
        "initial loop prefill timed out"
    );
    assert_eq!(stream.crossfade_frames(), 64);

    let mut left = [0.0f32; 256];
    let mut right = [0.0f32; 256];
    let block_pattern = [64usize, 113, 128, 37, 256];
    let mut block_index = 0usize;
    let mut previous = [0.0f32; CHANNELS];
    let mut have_previous = false;
    let mut max_discontinuity = 0.0f32;

    while stream.loop_wraps() < 50 {
        let block = block_pattern[block_index % block_pattern.len()];
        block_index += 1;
        let got = stream.read_planar(&mut [&mut left[..block], &mut right[..block]], block);
        assert_eq!(got, block, "short read before reaching 50 wraps");
        for local in 0..block {
            assert!(left[local].is_finite(), "non-finite left sample");
            assert!(right[local].is_finite(), "non-finite right sample");
            let current = [left[local], right[local]];
            if have_previous {
                for channel in 0..CHANNELS {
                    let delta = (current[channel] - previous[channel]).abs();
                    if delta > max_discontinuity {
                        max_discontinuity = delta;
                    }
                }
            }
            previous = current;
            have_previous = true;
        }
        thread::sleep(Duration::from_millis(1));
    }

    assert_eq!(stream.loop_wraps(), 50);
    assert_eq!(stream.underruns(), 0, "unexpected underruns during loops");
    assert!(
        max_discontinuity < 0.12,
        "crossfade discontinuity {max_discontinuity} exceeded bound"
    );
    let playhead = stream.playhead_frame();
    assert!(
        playhead >= loop_start as u64 && playhead < loop_end as u64,
        "playhead {playhead} escaped loop range"
    );
}

#[test]
fn looped_playback_zero_crossfade_is_bit_exact_across_twenty_wraps() {
    let dir = TestDir::new("playback-zero-crossfade");
    let path = dir.path("periodic-loop.wav");
    let total_frames = SAMPLE_RATE as usize * 2;
    let loop_start = 4_800usize;
    let period = 240usize; // 200 Hz at 48 kHz
    let loop_len = period * 16;
    let loop_end = loop_start + loop_len;
    let mut samples = Vec::with_capacity(total_frames * CHANNELS);
    for frame in 0..total_frames {
        let t = frame as f64 / f64::from(SAMPLE_RATE);
        let left = (2.0 * std::f64::consts::PI * 200.0 * t).sin() * 0.75;
        let right = (2.0 * std::f64::consts::PI * 200.0 * t + 1.2).cos() * 0.6;
        samples.push(left as f32);
        samples.push(right as f32);
    }
    write_float_wav(&path, &samples, total_frames);

    let worker = StreamIoWorker::new(StreamIoConfig::default()).unwrap();
    let config = LoopPlaybackConfig {
        loop_start: loop_start as u64,
        loop_end: loop_end as u64,
        crossfade_frames: 0,
        enabled: true,
    };
    let mut stream = LoopedPlaybackStream::from_backends(
        &worker,
        WavReader::open(&path).unwrap(),
        WavReader::open(&path).unwrap(),
        config,
    )
    .unwrap();
    assert!(stream.wait_for_prefill(Duration::from_secs(5)));

    let mut left = [0.0f32; 128];
    let mut right = [0.0f32; 128];
    let block_pattern = [128usize, 37, 256 - 128, 64];
    let mut block_index = 0usize;
    let mut output_frame = 0usize;

    while stream.loop_wraps() < 20 {
        let wanted = block_pattern[block_index % block_pattern.len()];
        let block = if wanted > 128 { 128 } else { wanted };
        block_index += 1;
        let got = stream.read_planar(&mut [&mut left[..block], &mut right[..block]], block);
        assert_eq!(got, block, "short read at output frame {output_frame}");
        for local in 0..block {
            let loop_offset = output_frame % loop_len;
            let source_frame = loop_start + loop_offset;
            let base = source_frame * CHANNELS;
            assert_eq!(left[local].to_bits(), samples[base].to_bits());
            assert_eq!(right[local].to_bits(), samples[base + 1].to_bits());
            output_frame += 1;
        }
        thread::sleep(Duration::from_millis(1));
    }

    assert_eq!(stream.loop_wraps(), 20);
    assert_eq!(stream.underruns(), 0);
}

#[test]
fn looped_playback_mid_loop_request_seek_fades_in_and_reaches_target() {
    let dir = TestDir::new("playback-request-seek");
    let path = dir.path("seek-source.wav");
    let total_frames = SAMPLE_RATE as usize * 2;
    let loop_start = 12_000usize;
    let loop_end = loop_start + 4_096;
    let samples = make_crossfade_test_signal(total_frames, loop_start, loop_end);
    write_float_wav(&path, &samples, total_frames);

    let worker = StreamIoWorker::new(StreamIoConfig::default()).unwrap();
    let config = LoopPlaybackConfig {
        loop_start: loop_start as u64,
        loop_end: loop_end as u64,
        crossfade_frames: 64,
        enabled: true,
    };
    let mut stream = LoopedPlaybackStream::from_backends(
        &worker,
        WavReader::open(&path).unwrap(),
        WavReader::open(&path).unwrap(),
        config,
    )
    .unwrap();
    assert!(stream.wait_for_prefill(Duration::from_secs(5)));

    let mut left = [0.0f32; 256];
    let mut right = [0.0f32; 256];
    let mut consumed = 0usize;
    let mut last_left = 0.0f32;
    let mut last_right = 0.0f32;
    while consumed < 1_000 {
        let block = (1_000 - consumed).min(128);
        let got = stream.read_planar(&mut [&mut left[..block], &mut right[..block]], block);
        assert_eq!(got, block);
        last_left = left[block - 1];
        last_right = right[block - 1];
        consumed += block;
        thread::sleep(Duration::from_millis(1));
    }

    let target = (loop_start + 2_000) as u64;
    stream.request_seek(target);
    assert_eq!(stream.playhead_frame(), target);
    assert!(
        stream.wait_for_seek(Duration::from_secs(5)),
        "seek ack timed out"
    );

    let got = stream.read_planar(&mut [&mut left[..256], &mut right[..256]], 256);
    assert_eq!(got, 256);
    assert_eq!(stream.playhead_frame(), target + 256);

    // The first frame after the seek is faded in from the last sample before it,
    // so the jump is small even though the source jumped across the loop.
    assert!(
        (left[0] - last_left).abs() < 0.08,
        "left seek seam jump too large: {}",
        (left[0] - last_left).abs()
    );
    assert!(
        (right[0] - last_right).abs() < 0.08,
        "right seek seam jump too large: {}",
        (right[0] - last_right).abs()
    );

    // After the short fade window, samples are bit-exact target audio.
    for local in 64..256 {
        let source_base = (target as usize + local) * CHANNELS;
        assert_eq!(left[local].to_bits(), samples[source_base].to_bits());
        assert_eq!(right[local].to_bits(), samples[source_base + 1].to_bits());
    }
    assert_eq!(stream.underruns(), 0);
}

#[test]
fn looped_playback_underrun_negative_control_reports_underruns() {
    let dir = TestDir::new("playback-underrun-negative");
    let path = dir.path("negative-source.wav");
    let total_frames = SAMPLE_RATE as usize * 2;
    let samples = make_crossfade_test_signal(total_frames, 0, 48_000);
    write_float_wav(&path, &samples, total_frames);

    let worker = StreamIoWorker::new(StreamIoConfig {
        ring_frames: 256,
        chunk_frames: 64,
        poll_interval_ms: 200,
        max_total_bytes: StreamIoConfig::default().max_total_bytes,
    })
    .unwrap();
    let config = LoopPlaybackConfig {
        loop_start: 0,
        loop_end: 48_000,
        crossfade_frames: 64,
        enabled: true,
    };
    let mut stream = LoopedPlaybackStream::from_backends(
        &worker,
        WavReader::open(&path).unwrap(),
        WavReader::open(&path).unwrap(),
        config,
    )
    .unwrap();
    assert!(stream.wait_for_prefill(Duration::from_secs(5)));

    let mut left = [0.0f32; 512];
    let mut right = [0.0f32; 512];
    let got = stream.read_planar(&mut [&mut left, &mut right], 512);
    assert!(
        got < 512,
        "expected a short read from a tiny ring with a slow worker"
    );
    assert!(
        stream.underruns() > 0,
        "negative control failed to report underruns"
    );
}

#[test]
fn looped_playback_seek_near_loop_end_does_not_cancel_pending_seek() {
    let dir = TestDir::new("playback-seek-near-loop-end");
    let path = dir.path("seek-near-end.wav");
    let total_frames = SAMPLE_RATE as usize * 2;
    let loop_start = 12_000usize;
    let loop_end = loop_start + 4_096;
    let samples = make_crossfade_test_signal(total_frames, loop_start, loop_end);
    write_float_wav(&path, &samples, total_frames);

    // Slow poll interval keeps the explicit seek pending long enough to prove
    // that reads during the pending seek do not trigger a wrap and cancel it.
    let worker = StreamIoWorker::new(StreamIoConfig {
        poll_interval_ms: 100,
        ..StreamIoConfig::default()
    })
    .unwrap();
    let config = LoopPlaybackConfig {
        loop_start: loop_start as u64,
        loop_end: loop_end as u64,
        crossfade_frames: 64,
        enabled: true,
    };
    let mut stream = LoopedPlaybackStream::from_backends(
        &worker,
        WavReader::open(&path).unwrap(),
        WavReader::open(&path).unwrap(),
        config,
    )
    .unwrap();
    assert!(stream.wait_for_prefill(Duration::from_secs(5)));

    let target = (loop_end - 16) as u64;
    stream.request_seek(target);
    assert_eq!(stream.playhead_frame(), target);

    // Still pending: a read must return silence without wrapping or cancelling
    // the outstanding seek.
    let mut left = [0.0f32; 64];
    let mut right = [0.0f32; 64];
    let pending = stream.read_planar(&mut [&mut left, &mut right], 64);
    assert_eq!(
        pending, 0,
        "seek acked unexpectedly fast for the slow worker"
    );
    assert!(left.iter().all(|&sample| sample == 0.0));
    assert!(right.iter().all(|&sample| sample == 0.0));
    assert_eq!(stream.loop_wraps(), 0);
    assert_eq!(stream.playhead_frame(), target);

    assert!(
        stream.wait_for_seek(Duration::from_secs(5)),
        "seek ack timed out"
    );
    let got = stream.read_planar(&mut [&mut left, &mut right], 64);
    assert_eq!(got, 64);
    // Only 16 frames remain before loop_end, so the wrap crossfade must be
    // clamped to 16 frames. Frame 0 is pure tail audio at the seek target.
    assert_eq!(stream.loop_wraps(), 1);
    let target_base = target as usize * CHANNELS;
    assert!(
        (left[0] - samples[target_base]).abs() <= 1e-6,
        "left frame 0 did not come from the seek target"
    );
    assert!(
        (right[0] - samples[target_base + 1]).abs() <= 1e-6,
        "right frame 0 did not come from the seek target"
    );
    // After the 16-frame clamped crossfade, playback resumes at loop_start + 16.
    let resumed_base = (loop_start + 16) * CHANNELS;
    assert_eq!(left[16].to_bits(), samples[resumed_base].to_bits());
    assert_eq!(right[16].to_bits(), samples[resumed_base + 1].to_bits());
    assert_eq!(stream.playhead_frame(), (loop_start + 16 + 48) as u64);
}

#[test]
fn looped_playback_set_loop_range_shrinks_below_and_near_playhead() {
    let dir = TestDir::new("playback-shrink-loop");
    let path = dir.path("shrink-source.wav");
    let total_frames = SAMPLE_RATE as usize * 2;
    let loop_start = 12_000usize;
    let loop_end = loop_start + 4_096;
    let samples = make_crossfade_test_signal(total_frames, loop_start, loop_end);
    write_float_wav(&path, &samples, total_frames);

    let worker = StreamIoWorker::new(StreamIoConfig::default()).unwrap();
    let config = LoopPlaybackConfig {
        loop_start: loop_start as u64,
        loop_end: loop_end as u64,
        crossfade_frames: 64,
        enabled: true,
    };
    let mut stream = LoopedPlaybackStream::from_backends(
        &worker,
        WavReader::open(&path).unwrap(),
        WavReader::open(&path).unwrap(),
        config,
    )
    .unwrap();
    assert!(stream.wait_for_prefill(Duration::from_secs(5)));

    let mut left = [0.0f32; 64];
    let mut right = [0.0f32; 64];
    let mut consumed = 0usize;
    while consumed < 1_000 {
        let block = (1_000 - consumed).min(64);
        let got = stream.read_planar(&mut [&mut left[..block], &mut right[..block]], block);
        assert_eq!(got, block);
        consumed += block;
        thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(stream.playhead_frame(), (loop_start + 1_000) as u64);

    // Shrink loop_end below playhead: the next read hard-wraps to loop_start.
    stream.set_loop_range(loop_start as u64, (loop_start + 500) as u64);
    assert_eq!(stream.config().loop_end, (loop_start + 500) as u64);
    assert!(stream.wait_for_prefill(Duration::from_secs(5)));
    let got = stream.read_planar(&mut [&mut left[..64], &mut right[..64]], 64);
    assert_eq!(got, 64);
    assert_eq!(stream.loop_wraps(), 1);
    let start_base = loop_start * CHANNELS;
    assert_eq!(left[0].to_bits(), samples[start_base].to_bits());
    assert_eq!(right[0].to_bits(), samples[start_base + 1].to_bits());
    assert_eq!(stream.playhead_frame(), (loop_start + 64) as u64);

    // Move playhead near the end of a generous loop range.
    stream.set_loop_range(loop_start as u64, (loop_start + 1_000) as u64);
    assert!(stream.wait_for_prefill(Duration::from_secs(5)));
    let mut advanced = 0usize;
    while advanced < 800 {
        let block = (800 - advanced).min(64);
        let got = stream.read_planar(&mut [&mut left[..block], &mut right[..block]], block);
        assert_eq!(got, block);
        advanced += block;
        thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(stream.playhead_frame(), (loop_start + 864) as u64);
    assert_eq!(stream.loop_wraps(), 1);

    // Shrink loop_end so playhead is inside the crossfade tail: only the
    // remaining frames until loop_end are wrapped.
    stream.set_loop_range(loop_start as u64, (loop_start + 896) as u64);
    assert!(stream.wait_for_prefill(Duration::from_secs(5)));
    let got = stream.read_planar(&mut [&mut left[..64], &mut right[..64]], 64);
    assert_eq!(got, 64);
    assert_eq!(stream.loop_wraps(), 2);
    // Playhead was loop_start + 864 and loop_end is loop_start + 896, so the
    // wrap is clamped to 32 frames. Frame 0 comes from the old active tail.
    let tail_base = (loop_start + 864) * CHANNELS;
    assert!(
        (left[0] - samples[tail_base]).abs() <= 1e-6,
        "clamped crossfade frame 0 must come from the active tail"
    );
    // After the 32-frame clamped crossfade, the new active ring resumes at
    // loop_start + 32 and supplies frames 32..64 of this read.
    let resumed_base = (loop_start + 32) * CHANNELS;
    assert_eq!(left[32].to_bits(), samples[resumed_base].to_bits());
    assert_eq!(right[32].to_bits(), samples[resumed_base + 1].to_bits());
    assert_eq!(stream.playhead_frame(), (loop_start + 64) as u64);
}

#[test]
fn looped_playback_set_loop_range_clamps_past_total_frames() {
    let dir = TestDir::new("playback-clamp-loop-range");
    let path = dir.path("clamp-source.wav");
    let total_frames = SAMPLE_RATE as usize * 2;
    let loop_start = 12_000usize;
    let loop_end = loop_start + 4_096;
    let samples = make_crossfade_test_signal(total_frames, loop_start, loop_end);
    write_float_wav(&path, &samples, total_frames);

    let worker = StreamIoWorker::new(StreamIoConfig::default()).unwrap();
    let config = LoopPlaybackConfig {
        loop_start: loop_start as u64,
        loop_end: loop_end as u64,
        crossfade_frames: 64,
        enabled: true,
    };
    let mut stream = LoopedPlaybackStream::from_backends(
        &worker,
        WavReader::open(&path).unwrap(),
        WavReader::open(&path).unwrap(),
        config,
    )
    .unwrap();
    assert!(stream.wait_for_prefill(Duration::from_secs(5)));

    let past_end = total_frames as u64 + 5_000;
    stream.set_loop_range(13_000, past_end);
    assert_eq!(stream.config().loop_start, 13_000);
    assert_eq!(stream.config().loop_end, total_frames as u64);
    assert!(stream.wait_for_prefill(Duration::from_secs(5)));

    // Both endpoints past EOF clamp to loop_start == loop_end == total_frames.
    stream.set_loop_range(past_end, past_end + 1_000);
    assert_eq!(stream.config().loop_start, total_frames as u64);
    assert_eq!(stream.config().loop_end, total_frames as u64);
    assert!(stream.wait_for_prefill(Duration::from_secs(5)));
}
