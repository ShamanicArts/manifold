mod common;

use common::TestDir;
use manifold_stream::{
    MultiTrackRecorder, StreamIoConfig, StreamIoWorker, StreamReadBackend, StreamingPeakCache,
    WavReader, WavSampleFormat, WavWriter,
};
use std::thread;
use std::time::Duration;

const SAMPLE_RATE: u32 = 48_000;
const CHANNELS: usize = 2;
const TRACK_COUNT: usize = 8;
const TOTAL_FRAMES: usize = SAMPLE_RATE as usize * 2;
const BASE_FRAMES_PER_BIN: usize = 256;

fn make_track_signal(track_index: usize, total_frames: usize) -> Vec<f32> {
    let frequency = 110.0 * (track_index as f64 + 1.0);
    let amplitude = 0.15 + 0.07 * track_index as f64;
    let phase = track_index as f64 * 0.37;
    let mut samples = Vec::with_capacity(total_frames * CHANNELS);
    for frame in 0..total_frames {
        let time = frame as f64 / f64::from(SAMPLE_RATE);
        let left = (2.0 * std::f64::consts::PI * frequency * time + phase).sin() * amplitude;
        let right =
            (2.0 * std::f64::consts::PI * frequency * time + phase + 0.9).cos() * amplitude * 0.8;
        samples.push(left as f32);
        samples.push(right as f32);
    }
    samples
}

fn read_all_frames(path: &std::path::Path, frames: usize) -> Vec<f32> {
    let mut reader = WavReader::open(path).unwrap();
    assert_eq!(reader.format().total_frames, frames as u64);
    let mut samples = vec![0.0f32; frames * CHANNELS];
    let mut offset = 0usize;
    while offset < frames {
        let block = (frames - offset).min(1024);
        let got = reader
            .read_interleaved(
                offset as u64,
                &mut samples[offset * CHANNELS..(offset + block) * CHANNELS],
            )
            .unwrap();
        assert_eq!(got, block);
        offset += got;
    }
    samples
}

fn assert_peak_caches_match(
    live: &StreamingPeakCache,
    offline: &StreamingPeakCache,
    context: &str,
) {
    assert_eq!(live.channels(), offline.channels(), "{context} channels");
    assert_eq!(
        live.base_frames_per_bin(),
        offline.base_frames_per_bin(),
        "{context} base frames"
    );
    assert_eq!(
        live.total_frames(),
        offline.total_frames(),
        "{context} total frames"
    );
    assert_eq!(live.lod_count(), 4, "{context} live LOD count");
    assert_eq!(offline.lod_count(), 4, "{context} offline LOD count");
    for level in 0..4 {
        assert_eq!(
            live.frames_per_bin(level),
            offline.frames_per_bin(level),
            "{context} LOD {level} frames_per_bin"
        );
        let live_bins = live.lod_bins(level).unwrap();
        let offline_bins = offline.lod_bins(level).unwrap();
        assert_eq!(
            live_bins.len(),
            offline_bins.len(),
            "{context} LOD {level} bin count"
        );
        for (bin_index, (live_bin, offline_bin)) in
            live_bins.iter().zip(offline_bins.iter()).enumerate()
        {
            assert_eq!(
                live_bin.count, offline_bin.count,
                "{context} LOD {level} bin {bin_index} count"
            );
            assert!(
                (live_bin.min - offline_bin.min).abs() <= 1e-6,
                "{context} LOD {level} bin {bin_index} min mismatch: live {} vs offline {}",
                live_bin.min,
                offline_bin.min
            );
            assert!(
                (live_bin.max - offline_bin.max).abs() <= 1e-6,
                "{context} LOD {level} bin {bin_index} max mismatch: live {} vs offline {}",
                live_bin.max,
                offline_bin.max
            );
            assert!(
                (live_bin.rms() - offline_bin.rms()).abs() <= 1e-6,
                "{context} LOD {level} bin {bin_index} rms mismatch: live {} vs offline {}",
                live_bin.rms(),
                offline_bin.rms()
            );
        }
    }
}

#[test]
fn multi_track_record_eight_tracks_bit_exact_and_peak_parity() {
    let dir = TestDir::new("record-eight-tracks");
    let signals: Vec<Vec<f32>> = (0..TRACK_COUNT)
        .map(|track| make_track_signal(track, TOTAL_FRAMES))
        .collect();
    let mut paths = Vec::with_capacity(TRACK_COUNT);
    let mut writers = Vec::with_capacity(TRACK_COUNT);
    for track in 0..TRACK_COUNT {
        let path = dir.path(&format!("track-{track}.wav"));
        let writer = WavWriter::create(
            &path,
            SAMPLE_RATE,
            CHANNELS as u16,
            WavSampleFormat::Float32,
        )
        .unwrap();
        paths.push(path);
        writers.push(writer);
    }

    let worker = StreamIoWorker::new(StreamIoConfig::default()).unwrap();
    let (mut recorder, handle) =
        MultiTrackRecorder::start(&worker, writers, BASE_FRAMES_PER_BIN).unwrap();
    assert_eq!(recorder.track_count(), TRACK_COUNT);
    assert_eq!(handle.track_count(), TRACK_COUNT);
    assert_eq!(recorder.write_track_planar(TRACK_COUNT, &[&[], &[]], 0), 0);

    let mut left = [0.0f32; 128];
    let mut right = [0.0f32; 128];
    let mut frame = 0usize;
    while frame < TOTAL_FRAMES {
        let block = (TOTAL_FRAMES - frame).min(128);
        for (track, signal) in signals.iter().enumerate().take(TRACK_COUNT) {
            for local in 0..block {
                let base = (frame + local) * CHANNELS;
                left[local] = signal[base];
                right[local] = signal[base + 1];
            }
            let written =
                recorder.write_track_planar(track, &[&left[..block], &right[..block]], block);
            assert_eq!(
                written, block,
                "short write on track {track} at frame {frame}"
            );
        }
        frame += block;
        thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(recorder.total_overruns(), 0);
    for track in 0..TRACK_COUNT {
        assert_eq!(recorder.overruns(track), 0);
        assert_eq!(handle.overruns(track), 0);
        assert_eq!(
            handle.frames_accepted(track),
            TOTAL_FRAMES as u64,
            "track {track} accepted frame count"
        );
    }

    let summaries = recorder.finish_all(&worker).unwrap();
    assert_eq!(summaries.len(), TRACK_COUNT);
    for (track, (path, summary)) in paths.iter().zip(summaries.iter()).enumerate() {
        assert_eq!(summary.track_index, track);
        assert_eq!(summary.format.sample_rate, SAMPLE_RATE);
        assert_eq!(summary.format.channels, CHANNELS as u16);
        assert_eq!(summary.frames_written, TOTAL_FRAMES as u64);
        assert_eq!(summary.overruns, 0);

        let reopened = read_all_frames(path, TOTAL_FRAMES);
        for (expected, actual) in signals[track].iter().zip(reopened.iter()) {
            assert_eq!(
                expected.to_bits(),
                actual.to_bits(),
                "track {track} sample bits differ after reopen"
            );
        }

        let mut offline_reader = WavReader::open(path).unwrap();
        let offline_cache =
            StreamingPeakCache::from_backend(&mut offline_reader, BASE_FRAMES_PER_BIN).unwrap();
        assert_peak_caches_match(
            &summary.peak_cache,
            &offline_cache,
            &format!("track {track}"),
        );
    }
    assert_eq!(worker.allocated_bytes(), 0);
}
