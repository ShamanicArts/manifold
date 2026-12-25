mod common;

use common::TestDir;
use manifold_stream::{
    AudioRingBuffer, RecordGap, StreamError, StreamIoConfig, StreamIoWorker, StreamReadBackend,
    StreamWriteBackend, WavReader, WavSampleFormat, WavWriter,
};
use std::thread;
use std::time::{Duration, Instant};

fn make_signal(frames: usize, channels: usize) -> Vec<f32> {
    let mut samples = Vec::with_capacity(frames * channels);
    for frame in 0..frames {
        for channel in 0..channels {
            let t = frame as f32;
            let value = match channel {
                0 => (t * 0.013).sin() * 0.8,
                1 => (t * 0.017 + 0.4).cos() * 0.7,
                _ => ((frame % 97) as f32 / 97.0 - 0.5) * 1.1,
            };
            samples.push(value.clamp(-1.0, 1.0));
        }
    }
    samples
}

fn write_reference_wav(path: &std::path::Path, samples: &[f32], frames: usize, channels: u16) {
    let mut writer = WavWriter::create(path, 48_000, channels, WavSampleFormat::Float32).unwrap();
    let written = writer.write_interleaved(samples).unwrap();
    assert_eq!(written, frames);
    writer.finalize().unwrap();
}

fn read_all_frames(path: &std::path::Path, frames: usize, channels: usize) -> Vec<f32> {
    let mut reader = WavReader::open(path).unwrap();
    assert_eq!(reader.format().total_frames, frames as u64);
    let mut samples = vec![0.0f32; frames * channels];
    let mut offset = 0usize;
    while offset < frames {
        let block = (frames - offset).min(1024);
        let got = reader
            .read_interleaved(
                offset as u64,
                &mut samples[offset * channels..(offset + block) * channels],
            )
            .unwrap();
        assert_eq!(got, block);
        offset += got;
    }
    samples
}

#[test]
fn worker_playback_full_stream_and_mid_stream_seek_bit_exact() {
    let dir = TestDir::new("worker-playback");
    let path = dir.path("playback.wav");
    let channels = 2usize;
    let sample_rate = 48_000u32;
    let total_frames = sample_rate as usize * 3;
    let samples = make_signal(total_frames, channels);
    write_reference_wav(&path, &samples, total_frames, channels as u16);

    let worker = StreamIoWorker::new(StreamIoConfig::default()).unwrap();

    // 1. Full 3-second stream through the default ring/worker config.
    let mut stream = worker
        .register_playback(WavReader::open(&path).unwrap())
        .unwrap();
    let format = stream.format();
    assert_eq!(format.sample_rate, sample_rate);
    assert_eq!(format.channels, channels as u16);
    assert_eq!(format.total_frames, total_frames as u64);
    assert_eq!(format.bits_per_sample, 32);
    assert!(
        stream.wait_for_prefill(Duration::from_secs(5)),
        "initial prefill timed out"
    );

    let mut left = [0.0f32; 128];
    let mut right = [0.0f32; 128];
    let mut frame = 0usize;
    while frame < total_frames {
        let block = (total_frames - frame).min(128);
        let got = stream.read_planar(&mut [&mut left[..block], &mut right[..block]], block);
        assert_eq!(got, block, "short read at frame {frame}");
        for local in 0..block {
            let base = (frame + local) * channels;
            assert_eq!(left[local].to_bits(), samples[base].to_bits());
            assert_eq!(right[local].to_bits(), samples[base + 1].to_bits());
        }
        frame += block;
        thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(stream.underruns(), 0);
    assert!(stream.is_eof());

    // Seeking away from EOF immediately clears is_eof while the seek is pending.
    stream.request_seek(0);
    assert!(
        !stream.is_eof(),
        "is_eof must turn false immediately after seeking from EOF"
    );
    assert!(stream.wait_for_seek(Duration::from_secs(5)));
    let got = stream.read_planar(&mut [&mut left[..128], &mut right[..128]], 128);
    assert_eq!(got, 128);
    for local in 0..128 {
        let base = local * channels;
        assert_eq!(left[local].to_bits(), samples[base].to_bits());
        assert_eq!(right[local].to_bits(), samples[base + 1].to_bits());
    }
    assert_eq!(stream.underruns(), 0);
    assert!(!stream.is_eof());

    // 2. Mid-stream seek: read half a second, seek to frame 48_000, stream 2s.
    let mut seek_stream = worker
        .register_playback(WavReader::open(&path).unwrap())
        .unwrap();
    assert!(seek_stream.wait_for_prefill(Duration::from_secs(5)));
    let mut consumed = 0usize;
    while consumed < 24_000 {
        let block = (24_000 - consumed).min(128);
        let got = seek_stream.read_planar(&mut [&mut left[..block], &mut right[..block]], block);
        assert_eq!(got, block);
        for local in 0..block {
            let base = (consumed + local) * channels;
            assert_eq!(left[local].to_bits(), samples[base].to_bits());
            assert_eq!(right[local].to_bits(), samples[base + 1].to_bits());
        }
        consumed += block;
        thread::sleep(Duration::from_millis(1));
    }

    seek_stream.request_seek(48_000);
    assert!(seek_stream.is_seeking());
    assert!(
        seek_stream.wait_for_seek(Duration::from_secs(5)),
        "seek ack timed out"
    );
    assert_eq!(seek_stream.seek_acknowledged_generation(), 1);

    let mut sought_frame = 48_000usize;
    while sought_frame < total_frames {
        let block = (total_frames - sought_frame).min(128);
        let got = seek_stream.read_planar(&mut [&mut left[..block], &mut right[..block]], block);
        assert_eq!(got, block, "short read after seek at frame {sought_frame}");
        for local in 0..block {
            let base = (sought_frame + local) * channels;
            assert_eq!(left[local].to_bits(), samples[base].to_bits());
            assert_eq!(right[local].to_bits(), samples[base + 1].to_bits());
        }
        sought_frame += block;
        thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(sought_frame, total_frames);
    assert_eq!(seek_stream.underruns(), 0);
    assert!(seek_stream.is_eof());
}

#[test]
fn worker_record_two_seconds_and_reopen_bit_exact() {
    let dir = TestDir::new("worker-record");
    let path = dir.path("record.wav");
    let channels = 2usize;
    let sample_rate = 48_000u32;
    let total_frames = sample_rate as usize * 2;
    let samples = make_signal(total_frames, channels);

    let worker = StreamIoWorker::new(StreamIoConfig::default()).unwrap();
    let writer = WavWriter::create(
        &path,
        sample_rate,
        channels as u16,
        WavSampleFormat::Float32,
    )
    .unwrap();
    let mut stream = worker.register_record(writer).unwrap();
    assert_eq!(stream.format().sample_rate, sample_rate);
    assert_eq!(stream.format().channels, channels as u16);

    let mut left = [0.0f32; 128];
    let mut right = [0.0f32; 128];
    let mut frame = 0usize;
    while frame < total_frames {
        let block = (total_frames - frame).min(128);
        for local in 0..block {
            let base = (frame + local) * channels;
            left[local] = samples[base];
            right[local] = samples[base + 1];
        }
        let written = stream.write_planar(&[&left[..block], &right[..block]], block);
        assert_eq!(written, block, "short write at frame {frame}");
        frame += block;
        thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(stream.overruns(), 0);

    let finished_frames = StreamIoWorker::finish_record(stream).unwrap();
    assert_eq!(finished_frames, total_frames as u64);
    assert_eq!(worker.allocated_bytes(), 0);

    let reopened = read_all_frames(&path, total_frames, channels);
    for (expected, actual) in samples.iter().zip(reopened.iter()) {
        assert_eq!(expected.to_bits(), actual.to_bits());
    }
}

fn unique_signal(frames: usize, channels: usize) -> Vec<f32> {
    const MODULUS: usize = 1_000_003;
    let mut samples = Vec::with_capacity(frames * channels);
    for index in 0..frames * channels {
        let value = ((index % MODULUS) as f32 / MODULUS as f32) - 0.5;
        samples.push(value);
    }
    samples
}

fn wait_allocated_bytes(worker: &StreamIoWorker, expected: usize, timeout: Duration) -> bool {
    let start = Instant::now();
    loop {
        if worker.allocated_bytes() == expected {
            return true;
        }
        if start.elapsed() >= timeout {
            return worker.allocated_bytes() == expected;
        }
        thread::sleep(Duration::from_millis(1));
    }
}

fn read_pending_seek_must_not_be_stale(
    stream: &mut manifold_stream::PlaybackStream,
    left: &mut [f32; 128],
    right: &mut [f32; 128],
    frames: usize,
    target: u64,
    samples: &[f32],
    channels: usize,
) -> usize {
    let got = stream.read_planar(&mut [&mut left[..frames], &mut right[..frames]], frames);
    if got == 0 {
        assert!(left[..frames].iter().all(|&sample| sample == 0.0));
        assert!(right[..frames].iter().all(|&sample| sample == 0.0));
        0
    } else {
        assert!(
            !stream.is_seeking(),
            "returned frames while the seek was still pending"
        );
        for local in 0..got {
            let base = (target as usize + local) * channels;
            assert_eq!(left[local].to_bits(), samples[base].to_bits());
            assert_eq!(right[local].to_bits(), samples[base + 1].to_bits());
        }
        assert!(left[got..frames].iter().all(|&sample| sample == 0.0));
        assert!(right[got..frames].iter().all(|&sample| sample == 0.0));
        got
    }
}

#[test]
fn worker_rapid_seek_stress_has_no_stale_frames() {
    let dir = TestDir::new("worker-rapid-seek");
    let path = dir.path("rapid-seek.wav");
    let channels = 2usize;
    let sample_rate = 48_000u32;
    let total_frames = sample_rate as usize * 2;
    let samples = unique_signal(total_frames, channels);
    write_reference_wav(&path, &samples, total_frames, channels as u16);

    let worker = StreamIoWorker::new(StreamIoConfig::default()).unwrap();
    let mut stream = worker
        .register_playback(WavReader::open(&path).unwrap())
        .unwrap();
    assert!(stream.wait_for_prefill(Duration::from_secs(5)));

    let mut left = [0.0f32; 128];
    let mut right = [0.0f32; 128];
    let max_target = (total_frames - 512) as u64;
    let targets = [
        12_345u64, 0, 95_000, 48_000, 777, 94_000, 1, 64_000, 31_415, 2_000,
    ];

    let verify_frames = |stream: &mut manifold_stream::PlaybackStream,
                         start_frame: usize,
                         blocks: usize,
                         left: &mut [f32; 128],
                         right: &mut [f32; 128]| {
        let mut frame = start_frame;
        for _ in 0..blocks {
            let got = stream.read_planar(&mut [&mut left[..128], &mut right[..128]], 128);
            assert_eq!(got, 128, "short read at frame {frame}");
            for local in 0..128 {
                let base = (frame + local) * channels;
                assert_eq!(left[local].to_bits(), samples[base].to_bits());
                assert_eq!(right[local].to_bits(), samples[base + 1].to_bits());
            }
            frame += 128;
        }
    };

    for (iteration, &raw_target) in targets.iter().enumerate() {
        let target = raw_target % max_target;
        stream.request_seek(target);

        // Reading while a seek is pending must either zero-fill while still
        // seeking, or (if the worker already acked) return target frames only.
        let first_pending_read = read_pending_seek_must_not_be_stale(
            &mut stream,
            &mut left,
            &mut right,
            64,
            target,
            &samples,
            channels,
        );

        let pending_read_offset;
        let expected_target = if iteration % 3 == 0 {
            let coalesced = (target + 1_337) % max_target;
            stream.request_seek(coalesced);
            let coalesced_pending_read = read_pending_seek_must_not_be_stale(
                &mut stream,
                &mut left,
                &mut right,
                32,
                coalesced,
                &samples,
                channels,
            );
            pending_read_offset = coalesced_pending_read;
            coalesced
        } else {
            pending_read_offset = first_pending_read;
            target
        };

        assert!(stream.wait_for_seek(Duration::from_secs(5)));
        verify_frames(
            &mut stream,
            expected_target as usize + pending_read_offset,
            2,
            &mut left,
            &mut right,
        );

        if iteration % 5 == 0 {
            // Hammer several seeks in a row before the worker can ack them.
            let mut final_target = 0u64;
            for step in 0..8u64 {
                final_target = (target + step * 997) % max_target;
                stream.request_seek(final_target);
            }
            assert!(stream.wait_for_seek(Duration::from_secs(5)));
            verify_frames(&mut stream, final_target as usize, 1, &mut left, &mut right);
        }
    }
}

#[test]
fn worker_reclaims_budget_on_dropped_playback_and_abandoned_record() {
    let dir = TestDir::new("worker-drop-reclaim");
    let playback_path = dir.path("playback.wav");
    let samples = unique_signal(64, 2);
    write_reference_wav(&playback_path, &samples, 64, 2);

    let ring_frames = 1024usize;
    let chunk_frames = 256usize;
    let channels = 2usize;
    let exact_bytes = AudioRingBuffer::allocation_bytes(channels, ring_frames)
        + chunk_frames * channels * std::mem::size_of::<f32>();
    let worker = StreamIoWorker::new(StreamIoConfig {
        ring_frames,
        chunk_frames,
        poll_interval_ms: 2,
        max_total_bytes: exact_bytes,
    })
    .unwrap();

    let playback = worker
        .register_playback(WavReader::open(&playback_path).unwrap())
        .unwrap();
    assert_eq!(worker.allocated_bytes(), exact_bytes);
    drop(playback);
    assert!(
        wait_allocated_bytes(&worker, 0, Duration::from_secs(2)),
        "dropped playback stream did not reclaim its budget"
    );

    let record_path = dir.path("abandoned-record.wav");
    let writer = WavWriter::create(&record_path, 48_000, 2, WavSampleFormat::Float32).unwrap();
    let mut record = worker.register_record(writer).unwrap();
    assert_eq!(worker.allocated_bytes(), exact_bytes);

    let recorded_left: Vec<f32> = samples.iter().step_by(2).take(32).copied().collect();
    let recorded_right: Vec<f32> = samples
        .iter()
        .skip(1)
        .step_by(2)
        .take(32)
        .copied()
        .collect();
    let written = record.write_planar(&[&recorded_left, &recorded_right], 32);
    assert_eq!(written, 32);
    assert_eq!(record.overruns(), 0);
    drop(record);
    assert!(
        wait_allocated_bytes(&worker, 0, Duration::from_secs(2)),
        "dropped record stream did not reclaim its budget"
    );

    // The abandoned recording is drained and finalized by the worker before the
    // budget is reclaimed, so the resulting WAV is complete and readable.
    let reopened = read_all_frames(&record_path, 32, 2);
    for index in 0..32 {
        assert_eq!(
            reopened[index * 2].to_bits(),
            recorded_left[index].to_bits()
        );
        assert_eq!(
            reopened[index * 2 + 1].to_bits(),
            recorded_right[index].to_bits()
        );
    }
}

#[test]
fn worker_enforces_memory_budget_and_reclaims_on_finish() {
    let dir = TestDir::new("worker-budget");
    let path = dir.path("tiny.wav");
    let samples = make_signal(64, 2);
    write_reference_wav(&path, &samples, 64, 2);

    // Insufficient budget rejects before allocating.
    let tiny_budget = StreamIoWorker::new(StreamIoConfig {
        ring_frames: 1024,
        chunk_frames: 256,
        poll_interval_ms: 2,
        max_total_bytes: 64,
    })
    .unwrap();
    assert_eq!(tiny_budget.allocated_bytes(), 0);
    match tiny_budget.register_playback(WavReader::open(&path).unwrap()) {
        Err(StreamError::BudgetExceeded) => {}
        Err(other) => panic!("expected BudgetExceeded, got {other}"),
        Ok(_) => panic!("expected BudgetExceeded, but playback registered"),
    }
    assert_eq!(tiny_budget.allocated_bytes(), 0);
    drop(tiny_budget);

    // Exactly enough for one stereo record stream at this ring/chunk size.
    let ring_frames = 1024usize;
    let chunk_frames = 256usize;
    let channels = 2usize;
    let exact_bytes = AudioRingBuffer::allocation_bytes(channels, ring_frames)
        + chunk_frames * channels * std::mem::size_of::<f32>();
    let worker = StreamIoWorker::new(StreamIoConfig {
        ring_frames,
        chunk_frames,
        poll_interval_ms: 2,
        max_total_bytes: exact_bytes,
    })
    .unwrap();

    let path_one = dir.path("budget-one.wav");
    let path_two = dir.path("budget-two.wav");
    let writer_one = WavWriter::create(&path_one, 48_000, 2, WavSampleFormat::Float32).unwrap();
    let stream_one = worker.register_record(writer_one).unwrap();
    assert_eq!(stream_one.memory_bytes(), exact_bytes);
    assert_eq!(worker.allocated_bytes(), exact_bytes);

    let writer_two = WavWriter::create(&path_two, 48_000, 2, WavSampleFormat::Float32).unwrap();
    match worker.register_record(writer_two) {
        Err(StreamError::BudgetExceeded) => {}
        Err(other) => panic!("expected BudgetExceeded, got {other}"),
        Ok(_) => panic!("expected BudgetExceeded, but second record registered"),
    }
    assert_eq!(worker.allocated_bytes(), exact_bytes);

    let finished = StreamIoWorker::finish_record(stream_one).unwrap();
    assert_eq!(finished, 0);
    assert_eq!(worker.allocated_bytes(), 0);

    // Budget is available again after the stream is finalized.
    let writer_three = WavWriter::create(&path_two, 48_000, 2, WavSampleFormat::Float32).unwrap();
    let stream_three = worker.register_record(writer_three).unwrap();
    assert_eq!(worker.allocated_bytes(), exact_bytes);
    let finished = StreamIoWorker::finish_record(stream_three).unwrap();
    assert_eq!(finished, 0);
    assert_eq!(worker.allocated_bytes(), 0);
}

#[test]
fn worker_rejects_invalid_ring_configuration() {
    match StreamIoWorker::new(StreamIoConfig {
        ring_frames: 1000,
        ..StreamIoConfig::default()
    }) {
        Err(StreamError::InvalidFormat(_)) => {}
        Err(other) => panic!("expected InvalidFormat, got {other}"),
        Ok(_) => panic!("expected InvalidFormat, but worker started"),
    }
    match StreamIoWorker::new(StreamIoConfig {
        chunk_frames: 0,
        ..StreamIoConfig::default()
    }) {
        Err(StreamError::InvalidFormat(_)) => {}
        Err(other) => panic!("expected InvalidFormat, got {other}"),
        Ok(_) => panic!("expected InvalidFormat, but worker started"),
    }
}

#[test]
fn worker_record_overrun_preserves_absolute_timeline_with_silence_gap() {
    let dir = TestDir::new("worker-record-overrun-gap");
    let path = dir.path("overrun-gap.wav");
    let worker = StreamIoWorker::new(StreamIoConfig {
        ring_frames: 8,
        chunk_frames: 4,
        poll_interval_ms: 5,
        max_total_bytes: 1024 * 1024,
    })
    .unwrap();
    let writer = WavWriter::create(&path, 48_000, 1, WavSampleFormat::Float32).unwrap();
    let mut stream = worker.register_record(writer).unwrap();

    // Submit 12 frames of 0.25 into an 8-frame ring: 8 accepted, 4 dropped at [8..12).
    let first = [0.25f32; 12];
    let written_first = stream.write_planar(&[&first], 12);
    assert_eq!(written_first, 8);
    assert!(stream.overruns() >= 1);
    assert_eq!(stream.dropped_frames(), 4);
    assert_eq!(
        stream.gaps(),
        vec![RecordGap {
            start_frame: 8,
            frames: 4,
        }]
    );

    // Wait for the worker to drain both the 8 PCM frames and the 4-frame silence gap.
    let deadline = Instant::now() + Duration::from_secs(2);
    while stream.frames_written_to_disk() < 12 && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(stream.frames_written_to_disk(), 12);

    // Submit 4 frames of 0.75: must land at absolute frames [12..16).
    let second = [0.75f32; 4];
    let written_second = stream.write_planar(&[&second], 4);
    assert_eq!(written_second, 4);

    let summary = StreamIoWorker::finish_record_with_summary(stream).unwrap();
    assert_eq!(summary.frames_written, 16);
    assert!(summary.overruns >= 1);
    assert_eq!(summary.dropped_frames, 4);
    assert_eq!(
        summary.gaps,
        vec![RecordGap {
            start_frame: 8,
            frames: 4,
        }]
    );
    assert!(!summary.gaps_overflowed);

    let reopened = read_all_frames(&path, 16, 1);
    assert!(reopened[0..8].iter().all(|&s| s == 0.25));
    assert!(reopened[8..12].iter().all(|&s| s == 0.0));
    assert!(reopened[12..16].iter().all(|&s| s == 0.75));

    // Trailing overrun gap at finish must also be flushed to disk.
    let trailing_path = dir.path("trailing-gap.wav");
    let trailing_writer =
        WavWriter::create(&trailing_path, 48_000, 1, WavSampleFormat::Float32).unwrap();
    let mut trailing_stream = worker.register_record(trailing_writer).unwrap();
    let burst = [0.5f32; 12];
    let burst_written = trailing_stream.write_planar(&[&burst], 12);
    assert_eq!(burst_written, 8);
    let trailing_summary = StreamIoWorker::finish_record_with_summary(trailing_stream).unwrap();
    assert_eq!(trailing_summary.frames_written, 12);
    assert_eq!(trailing_summary.dropped_frames, 4);
    assert_eq!(
        trailing_summary.gaps,
        vec![RecordGap {
            start_frame: 8,
            frames: 4,
        }]
    );
    let reopened_trailing = read_all_frames(&trailing_path, 12, 1);
    assert!(reopened_trailing[0..8].iter().all(|&s| s == 0.5));
    assert!(reopened_trailing[8..12].iter().all(|&s| s == 0.0));
}
