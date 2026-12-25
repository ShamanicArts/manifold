mod common;

use std::sync::Arc;
use std::thread;
use std::time::Duration;

use common::TestDir;
use manifold_core::custom_node::{CustomNodeConfig, CustomNodeFactory, NodeRegistry};
use manifold_core::graph::{Connection, GraphDescription, NodeKind, NodeSpec};
use manifold_stream::{
    StreamIoConfig, StreamIoWorker, StreamPlayerFactory, StreamPlayerSource, StreamReadBackend,
    StreamRecorderFactory, StreamWriteBackend, WavReader, WavSampleFormat, WavWriter,
};

const SAMPLE_RATE: u32 = 48_000;
const CHANNELS: usize = 2;
const CHANNELS_U16: u16 = 2;
const BLOCK_FRAMES: usize = 256;
const BLOCKS: usize = 64;
const TRACK_COUNT: usize = 16;
const TOTAL_FRAMES: usize = BLOCK_FRAMES * BLOCKS;

fn make_track_interleaved(track: usize, frames: usize) -> Vec<f32> {
    let frequency = 110.0 + 37.0 * track as f64;
    let amplitude = 0.045 + 0.002 * track as f64;
    let phase = track as f64 * 0.31;
    let mut samples = Vec::with_capacity(frames * CHANNELS);
    for frame in 0..frames {
        let time = frame as f64 / f64::from(SAMPLE_RATE);
        let angle = 2.0 * std::f64::consts::PI * frequency * time + phase;
        let left = angle.sin() * amplitude;
        let right = (angle * 1.0 + 0.8).cos() * amplitude * 0.75;
        samples.push(left as f32);
        samples.push(right as f32);
    }
    samples
}

fn write_wav(path: &std::path::Path, interleaved: &[f32], frames: usize) {
    let mut writer =
        WavWriter::create(path, SAMPLE_RATE, CHANNELS_U16, WavSampleFormat::Float32).unwrap();
    let written = writer.write_interleaved(interleaved).unwrap();
    assert_eq!(written, frames);
    writer.finalize().unwrap();
}

fn read_wav(path: &std::path::Path, frames: usize) -> Vec<f32> {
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

fn register_playback(
    worker: &StreamIoWorker,
    path: &std::path::Path,
) -> manifold_stream::PlaybackStream {
    let stream = worker
        .register_playback(WavReader::open(path).unwrap())
        .unwrap();
    assert!(
        stream.wait_for_prefill(Duration::from_secs(5)),
        "playback prefill timed out for {}",
        path.display()
    );
    stream
}

fn run_sixteen_stream_players_and_two_recorders(use_parallel: bool) {
    let dir = TestDir::new(if use_parallel {
        "stream-nodes-sixteen-parallel"
    } else {
        "stream-nodes-sixteen"
    });
    let tracks: Vec<Vec<f32>> = (0..TRACK_COUNT)
        .map(|track| make_track_interleaved(track, TOTAL_FRAMES))
        .collect();
    let mut paths = Vec::with_capacity(TRACK_COUNT);
    for (track, samples) in tracks.iter().enumerate().take(TRACK_COUNT) {
        let path = dir.path(&format!("player-{track}.wav"));
        write_wav(&path, samples, TOTAL_FRAMES);
        paths.push(path);
    }

    let mut expected_left = vec![0.0f32; TOTAL_FRAMES];
    let mut expected_right = vec![0.0f32; TOTAL_FRAMES];
    for track in &tracks {
        for frame in 0..TOTAL_FRAMES {
            expected_left[frame] += track[frame * CHANNELS];
            expected_right[frame] += track[frame * CHANNELS + 1];
        }
    }

    let worker = StreamIoWorker::new(StreamIoConfig::default()).unwrap();
    let mut players = Vec::with_capacity(TRACK_COUNT);
    for path in &paths {
        players.push(StreamPlayerSource::Playback(register_playback(
            &worker, path,
        )));
    }
    let player_factory = StreamPlayerFactory::new(players);
    let player_spec = Arc::new(player_factory.spec().clone());

    let track_record_path = dir.path("recorded-track-0.wav");
    let master_record_path = dir.path("recorded-master.wav");
    let track_writer = WavWriter::create(
        &track_record_path,
        SAMPLE_RATE,
        CHANNELS_U16,
        WavSampleFormat::Float32,
    )
    .unwrap();
    let master_writer = WavWriter::create(
        &master_record_path,
        SAMPLE_RATE,
        CHANNELS_U16,
        WavSampleFormat::Float32,
    )
    .unwrap();
    let recorder_streams = vec![
        worker.register_record(track_writer).unwrap(),
        worker.register_record(master_writer).unwrap(),
    ];
    let recorder_factory = StreamRecorderFactory::new(recorder_streams);
    let recorder_spec = Arc::new(recorder_factory.spec().clone());

    let mut registry = NodeRegistry::new();
    registry.register(player_factory).unwrap();
    registry.register(recorder_factory).unwrap();

    let player_id = |index: usize| 100u64 + index as u64;
    let recorder_track_id = 200u64;
    let recorder_master_id = 201u64;
    let output_id = 999u64;

    let mut nodes = Vec::new();
    for index in 0..TRACK_COUNT {
        nodes.push(NodeSpec {
            id: player_id(index),
            kind: NodeKind::Custom {
                spec: player_spec.clone(),
                config: CustomNodeConfig::new().with("streamIndex", index as f64),
            },
        });
    }
    nodes.push(NodeSpec {
        id: recorder_track_id,
        kind: NodeKind::Custom {
            spec: recorder_spec.clone(),
            config: CustomNodeConfig::new()
                .with("streamIndex", 0.0)
                .with("record", 1.0)
                .with("passthrough", 1.0),
        },
    });
    nodes.push(NodeSpec {
        id: recorder_master_id,
        kind: NodeKind::Custom {
            spec: recorder_spec.clone(),
            config: CustomNodeConfig::new()
                .with("streamIndex", 1.0)
                .with("record", 1.0)
                .with("passthrough", 1.0),
        },
    });

    let mut connections = Vec::new();
    connections.push(Connection {
        from: player_id(0),
        output_port: 0,
        to: recorder_track_id,
        input_port: 0,
    });
    let mut feed = recorder_track_id;
    for index in 1..TRACK_COUNT {
        let sum_id = 300u64 + (index - 1) as u64;
        nodes.push(NodeSpec {
            id: sum_id,
            kind: NodeKind::Sum2 {
                gain_a: 1.0,
                gain_b: 1.0,
            },
        });
        connections.push(Connection {
            from: feed,
            output_port: 0,
            to: sum_id,
            input_port: 0,
        });
        connections.push(Connection {
            from: player_id(index),
            output_port: 0,
            to: sum_id,
            input_port: 1,
        });
        feed = sum_id;
    }
    nodes.push(NodeSpec {
        id: output_id,
        kind: NodeKind::Output,
    });
    connections.push(Connection {
        from: feed,
        output_port: 0,
        to: recorder_master_id,
        input_port: 0,
    });
    connections.push(Connection {
        from: recorder_master_id,
        output_port: 0,
        to: output_id,
        input_port: 0,
    });

    let graph = GraphDescription { nodes, connections };
    let mut plan = graph
        .compile_with_registry(SAMPLE_RATE as f32, BLOCK_FRAMES, false, None, &registry)
        .unwrap();

    let zero = vec![0.0f32; BLOCK_FRAMES];
    let mut out_l = vec![0.0f32; BLOCK_FRAMES];
    let mut out_r = vec![0.0f32; BLOCK_FRAMES];
    let pool = use_parallel.then(|| manifold_core::graph::AudioWorkerPool::new(4));
    for block_index in 0..BLOCKS {
        if let Some(pool) = &pool {
            plan.process_parallel(pool, [&zero, &zero], [&mut out_l, &mut out_r], BLOCK_FRAMES);
        } else {
            plan.process([&zero, &zero], [&mut out_l, &mut out_r]);
        }
        let base = block_index * BLOCK_FRAMES;
        for local in 0..BLOCK_FRAMES {
            let frame = base + local;
            assert!(
                out_l[local].is_finite() && out_r[local].is_finite(),
                "non-finite master output at block {block_index}"
            );
            assert!(
                (out_l[local] - expected_left[frame]).abs() <= 1e-5,
                "left mismatch at frame {frame}: {} vs {}",
                out_l[local],
                expected_left[frame]
            );
            assert!(
                (out_r[local] - expected_right[frame]).abs() <= 1e-5,
                "right mismatch at frame {frame}: {} vs {}",
                out_r[local],
                expected_right[frame]
            );
        }
        thread::sleep(Duration::from_millis(1));
    }

    for index in 0..TRACK_COUNT {
        let id = player_id(index);
        assert_eq!(
            plan.node_meter(id, 2),
            Some(0.0),
            "player {index} reported underruns"
        );
        assert!(
            plan.node_meter(id, 0).unwrap() > 0.0,
            "player {index} reported zero peak"
        );
    }
    assert_eq!(plan.node_meter(recorder_track_id, 2), Some(0.0));
    assert_eq!(plan.node_meter(recorder_master_id, 2), Some(0.0));
    assert_eq!(plan.node_meter(recorder_track_id, 1), Some(1.0));
    assert_eq!(plan.node_meter(recorder_master_id, 1), Some(1.0));

    drop(plan);
    drop(worker);

    let recorded_track = read_wav(&track_record_path, TOTAL_FRAMES);
    assert_eq!(
        recorded_track, tracks[0],
        "track-0 recorder is not bit-exact"
    );
    let recorded_master = read_wav(&master_record_path, TOTAL_FRAMES);
    for frame in 0..TOTAL_FRAMES {
        let left = recorded_master[frame * CHANNELS];
        let right = recorded_master[frame * CHANNELS + 1];
        assert!(
            (left - expected_left[frame]).abs() <= 1e-5,
            "master recording left mismatch at frame {frame}"
        );
        assert!(
            (right - expected_right[frame]).abs() <= 1e-5,
            "master recording right mismatch at frame {frame}"
        );
    }
}

#[test]
fn sixteen_stream_players_and_two_recorders_inside_execution_plan() {
    run_sixteen_stream_players_and_two_recorders(false);
}

#[test]
fn sixteen_stream_players_and_two_recorders_parallel_execution_plan() {
    run_sixteen_stream_players_and_two_recorders(true);
}

#[test]
fn stream_player_and_recorder_parameter_control() {
    let dir = TestDir::new("stream-nodes-parameters");
    let total_frames = 2_048usize;
    let track = make_track_interleaved(3, total_frames);
    let source_path = dir.path("control-source.wav");
    write_wav(&source_path, &track, total_frames);
    let recorded_path = dir.path("control-recorded.wav");

    let worker = StreamIoWorker::new(StreamIoConfig::default()).unwrap();
    let playback = register_playback(&worker, &source_path);
    let player_factory = StreamPlayerFactory::new(vec![StreamPlayerSource::Playback(playback)]);
    let player_spec = Arc::new(player_factory.spec().clone());

    let writer = WavWriter::create(
        &recorded_path,
        SAMPLE_RATE,
        CHANNELS_U16,
        WavSampleFormat::Float32,
    )
    .unwrap();
    let record_stream = worker.register_record(writer).unwrap();
    let recorder_factory = StreamRecorderFactory::new(vec![record_stream]);
    let recorder_spec = Arc::new(recorder_factory.spec().clone());

    let mut registry = NodeRegistry::new();
    registry.register(player_factory).unwrap();
    registry.register(recorder_factory).unwrap();

    let graph = GraphDescription {
        nodes: vec![
            NodeSpec {
                id: 1,
                kind: NodeKind::Custom {
                    spec: player_spec,
                    config: CustomNodeConfig::new().with("streamIndex", 0.0),
                },
            },
            NodeSpec {
                id: 2,
                kind: NodeKind::Custom {
                    spec: recorder_spec,
                    config: CustomNodeConfig::new().with("streamIndex", 0.0),
                },
            },
            NodeSpec {
                id: 3,
                kind: NodeKind::Output,
            },
        ],
        connections: vec![
            Connection {
                from: 1,
                output_port: 0,
                to: 2,
                input_port: 0,
            },
            Connection {
                from: 2,
                output_port: 0,
                to: 3,
                input_port: 0,
            },
        ],
    };
    let mut plan = graph
        .compile_with_registry(SAMPLE_RATE as f32, BLOCK_FRAMES, false, None, &registry)
        .unwrap();

    let zero = vec![0.0f32; BLOCK_FRAMES];
    let mut out_l = vec![0.0f32; BLOCK_FRAMES];
    let mut out_r = vec![0.0f32; BLOCK_FRAMES];

    // Block 0: default play=1, gain=0 dB, record=0, passthrough=1.
    plan.process([&zero, &zero], [&mut out_l, &mut out_r]);
    for local in 0..BLOCK_FRAMES {
        assert_eq!(out_l[local], track[local * CHANNELS]);
        assert_eq!(out_r[local], track[local * CHANNELS + 1]);
    }
    assert_eq!(plan.parameter_target(1, 0), Some(1.0));
    assert_eq!(plan.parameter_target(2, 0), Some(0.0));
    assert_eq!(plan.parameter_target(2, 1), Some(1.0));

    // Block 1: play=0 silences output and pauses playback.
    assert!(plan.set_parameter(1, 0, 0.0));
    assert_eq!(plan.parameter_target(1, 0), Some(0.0));
    plan.process([&zero, &zero], [&mut out_l, &mut out_r]);
    assert!(out_l.iter().all(|sample| *sample == 0.0));
    assert!(out_r.iter().all(|sample| *sample == 0.0));

    // Block 2: play resumes with gainDb=-6.
    assert!(plan.set_parameter(1, 0, 1.0));
    assert!(plan.set_parameter(1, 1, -6.0));
    assert_eq!(plan.parameter_target(1, 1), Some(-6.0));
    let gain = 10.0f32.powf(-6.0 / 20.0);
    plan.process([&zero, &zero], [&mut out_l, &mut out_r]);
    for local in 0..BLOCK_FRAMES {
        let frame = BLOCK_FRAMES + local;
        let expected_l = track[frame * CHANNELS] * gain;
        let expected_r = track[frame * CHANNELS + 1] * gain;
        assert!((out_l[local] - expected_l).abs() <= 1e-5);
        assert!((out_r[local] - expected_r).abs() <= 1e-5);
    }

    // Block 3: record=1, passthrough=1 records frames [128..192).
    assert!(plan.set_parameter(1, 1, 0.0));
    assert!(plan.set_parameter(2, 0, 1.0));
    assert_eq!(plan.parameter_target(2, 0), Some(1.0));
    plan.process([&zero, &zero], [&mut out_l, &mut out_r]);
    assert_eq!(plan.node_meter(2, 1), Some(1.0));
    for local in 0..BLOCK_FRAMES {
        let frame = 2 * BLOCK_FRAMES + local;
        assert_eq!(out_l[local], track[frame * CHANNELS]);
        assert_eq!(out_r[local], track[frame * CHANNELS + 1]);
    }

    // Block 4: passthrough=0 keeps recording while muting output.
    assert!(plan.set_parameter(2, 1, 0.0));
    assert_eq!(plan.parameter_target(2, 1), Some(0.0));
    plan.process([&zero, &zero], [&mut out_l, &mut out_r]);
    assert!(out_l.iter().all(|sample| *sample == 0.0));
    assert!(out_r.iter().all(|sample| *sample == 0.0));

    // Block 5: record=0 and passthrough=1 stop recording and pass audio.
    assert!(plan.set_parameter(2, 0, 0.0));
    assert!(plan.set_parameter(2, 1, 1.0));
    plan.process([&zero, &zero], [&mut out_l, &mut out_r]);
    assert_eq!(plan.node_meter(2, 1), Some(0.0));
    for local in 0..BLOCK_FRAMES {
        let frame = 4 * BLOCK_FRAMES + local;
        assert_eq!(out_l[local], track[frame * CHANNELS]);
        assert_eq!(out_r[local], track[frame * CHANNELS + 1]);
    }
    assert_eq!(plan.node_meter(2, 2), Some(0.0));

    drop(plan);
    drop(worker);

    let recorded = read_wav(&recorded_path, BLOCK_FRAMES * 2);
    let expected_start = 2 * BLOCK_FRAMES * CHANNELS;
    let expected_end = 4 * BLOCK_FRAMES * CHANNELS;
    assert_eq!(recorded, track[expected_start..expected_end]);
}

fn playback_plan(stream: manifold_stream::PlaybackStream) -> manifold_core::graph::ExecutionPlan {
    let player_factory = StreamPlayerFactory::new(vec![StreamPlayerSource::Playback(stream)]);
    let player_spec = Arc::new(player_factory.spec().clone());
    let mut registry = NodeRegistry::new();
    registry.register(player_factory).unwrap();

    let graph = GraphDescription {
        nodes: vec![
            NodeSpec {
                id: 1,
                kind: NodeKind::Custom {
                    spec: player_spec,
                    config: CustomNodeConfig::new().with("streamIndex", 0.0),
                },
            },
            NodeSpec {
                id: 3,
                kind: NodeKind::Output,
            },
        ],
        connections: vec![Connection {
            from: 1,
            output_port: 0,
            to: 3,
            input_port: 0,
        }],
    };
    graph
        .compile_with_registry(SAMPLE_RATE as f32, BLOCK_FRAMES, false, None, &registry)
        .unwrap()
}

#[test]
fn one_short_read_increments_the_player_meter_once() {
    let dir = TestDir::new("stream-player-short-read");
    let path = dir.path("long.wav");
    let frames = BLOCK_FRAMES * 8;
    let samples = vec![0.25; frames * CHANNELS];
    write_wav(&path, &samples, frames);
    // A single 256-frame read cannot fit in this ring. The file is longer
    // than the block, so the short read is a genuine underrun, not EOF.
    let worker = StreamIoWorker::new(StreamIoConfig {
        ring_frames: BLOCK_FRAMES / 2,
        chunk_frames: 64,
        ..StreamIoConfig::default()
    })
    .unwrap();
    let mut plan = playback_plan(register_playback(&worker, &path));
    let mut left = [0.0; BLOCK_FRAMES];
    let mut right = [0.0; BLOCK_FRAMES];
    let input = [0.0; BLOCK_FRAMES];
    plan.process([&input, &input], [&mut left, &mut right]);
    assert!(
        left[..BLOCK_FRAMES / 2]
            .iter()
            .all(|&sample| sample == 0.25)
    );
    assert!(left[BLOCK_FRAMES / 2..].iter().all(|&sample| sample == 0.0));
    assert_eq!(plan.node_meter(1, 2), Some(1.0));
}

#[test]
fn non_looped_player_reaches_eof_without_underruns() {
    let dir = TestDir::new("stream-player-eof");
    let frames = 512usize;
    let track = make_track_interleaved(5, frames);
    let path = dir.path("short.wav");
    write_wav(&path, &track, frames);

    let worker = StreamIoWorker::new(StreamIoConfig::default()).unwrap();
    let mut plan = playback_plan(register_playback(&worker, &path));
    let zero = vec![0.0f32; BLOCK_FRAMES];
    let mut out_l = vec![0.0f32; BLOCK_FRAMES];
    let mut out_r = vec![0.0f32; BLOCK_FRAMES];
    for block_index in 0..3 {
        plan.process([&zero, &zero], [&mut out_l, &mut out_r]);
        if block_index < 2 {
            for local in 0..BLOCK_FRAMES {
                let frame = block_index * BLOCK_FRAMES + local;
                assert_eq!(out_l[local], track[frame * CHANNELS]);
                assert_eq!(out_r[local], track[frame * CHANNELS + 1]);
            }
        } else {
            assert!(out_l.iter().all(|sample| *sample == 0.0));
            assert!(out_r.iter().all(|sample| *sample == 0.0));
        }
    }
    assert_eq!(plan.node_meter(1, 2), Some(0.0));
    let normalized = plan.node_meter(1, 1).unwrap();
    assert!(
        (normalized - 1.0).abs() < 1e-5,
        "expected source playhead at 1.0, got {normalized}"
    );
    drop(plan);
    drop(worker);
}

#[test]
fn looped_player_parameter_toggles_looped_stream() {
    use manifold_stream::{LoopPlaybackConfig, LoopedPlaybackStream};

    let dir = TestDir::new("stream-looped-player-toggle");
    let frames = 4096usize;
    let loop_end = 1024usize;
    let mut track = Vec::with_capacity(frames * CHANNELS);
    for frame in 0..frames {
        if frame < loop_end {
            track.push(0.25f32);
            track.push(0.5f32);
        } else {
            track.push(0.75f32);
            track.push(-0.5f32);
        }
    }
    let path = dir.path("looped.wav");
    write_wav(&path, &track, frames);

    let worker = StreamIoWorker::new(StreamIoConfig::default()).unwrap();
    let active = register_playback(&worker, &path);
    let preroll = register_playback(&worker, &path);
    let looped = LoopedPlaybackStream::new(
        active,
        preroll,
        LoopPlaybackConfig {
            loop_start: 0,
            loop_end: loop_end as u64,
            crossfade_frames: 0,
            enabled: false,
        },
    )
    .unwrap();
    assert!(looped.wait_for_prefill(Duration::from_secs(5)));
    thread::sleep(Duration::from_millis(20));

    let player_factory = StreamPlayerFactory::new(vec![StreamPlayerSource::from(looped)]);
    let player_spec = Arc::new(player_factory.spec().clone());
    let mut registry = NodeRegistry::new();
    registry.register(player_factory).unwrap();

    let graph = GraphDescription {
        nodes: vec![
            NodeSpec {
                id: 1,
                kind: NodeKind::Custom {
                    spec: player_spec,
                    config: CustomNodeConfig::new().with("streamIndex", 0.0),
                },
            },
            NodeSpec {
                id: 3,
                kind: NodeKind::Output,
            },
        ],
        connections: vec![Connection {
            from: 1,
            output_port: 0,
            to: 3,
            input_port: 0,
        }],
    };
    let mut plan = graph
        .compile_with_registry(SAMPLE_RATE as f32, BLOCK_FRAMES, false, None, &registry)
        .unwrap();

    let zero = vec![0.0f32; BLOCK_FRAMES];
    let mut out_l = vec![0.0f32; BLOCK_FRAMES];
    let mut out_r = vec![0.0f32; BLOCK_FRAMES];

    plan.process([&zero, &zero], [&mut out_l, &mut out_r]);
    assert!(out_l.iter().all(|sample| *sample == 0.25));
    assert!(out_r.iter().all(|sample| *sample == 0.5));

    assert!(plan.set_parameter(1, 2, 1.0));
    assert_eq!(plan.parameter_target(1, 2), Some(1.0));
    thread::sleep(Duration::from_millis(30));
    for _ in 0..4 {
        plan.process([&zero, &zero], [&mut out_l, &mut out_r]);
        assert!(
            out_l.iter().all(|sample| *sample == 0.25),
            "looped player left loop range after enabling loopEnabled"
        );
        assert!(
            out_r.iter().all(|sample| *sample == 0.5),
            "looped player right loop range after enabling loopEnabled"
        );
        thread::sleep(Duration::from_millis(25));
    }

    assert!(plan.set_parameter(1, 2, 0.0));
    assert_eq!(plan.parameter_target(1, 2), Some(0.0));
    for block in 0..4 {
        plan.process([&zero, &zero], [&mut out_l, &mut out_r]);
        if block == 3 {
            assert!(
                out_l.contains(&0.75),
                "disabling loopEnabled did not resume past loop_end"
            );
            assert!(out_r.contains(&-0.5));
        }
        thread::sleep(Duration::from_millis(25));
    }
    drop(plan);
    drop(worker);
}

#[test]
fn warped_player_loops_at_eof_without_underruns() {
    let dir = TestDir::new("stream-warped-loop");
    let frames = 1024usize;
    let mut track = Vec::with_capacity(frames * CHANNELS);
    for _ in 0..frames {
        track.push(0.25f32);
        track.push(0.5f32);
    }
    let path = dir.path("warp-loop.wav");
    write_wav(&path, &track, frames);

    let worker = StreamIoWorker::new(StreamIoConfig::default()).unwrap();
    let player_factory = StreamPlayerFactory::new(vec![StreamPlayerSource::Playback(
        register_playback(&worker, &path),
    )]);
    let player_spec = Arc::new(player_factory.spec().clone());
    let mut registry = NodeRegistry::new();
    registry.register(player_factory).unwrap();

    let graph = GraphDescription {
        nodes: vec![
            NodeSpec {
                id: 1,
                kind: NodeKind::Custom {
                    spec: player_spec,
                    config: CustomNodeConfig::new()
                        .with("streamIndex", 0.0)
                        .with("speed", 0.5)
                        .with("warpMode", 0.0)
                        .with("loopEnabled", 1.0),
                },
            },
            NodeSpec {
                id: 3,
                kind: NodeKind::Output,
            },
        ],
        connections: vec![Connection {
            from: 1,
            output_port: 0,
            to: 3,
            input_port: 0,
        }],
    };
    let mut plan = graph
        .compile_with_registry(SAMPLE_RATE as f32, BLOCK_FRAMES, false, None, &registry)
        .unwrap();

    let zero = vec![0.0f32; BLOCK_FRAMES];
    let mut out_l = vec![0.0f32; BLOCK_FRAMES];
    let mut out_r = vec![0.0f32; BLOCK_FRAMES];
    let mut saw_zero_after_loop = false;
    let mut resumed_after_loop = false;

    for block in 0..16 {
        plan.process([&zero, &zero], [&mut out_l, &mut out_r]);
        if block == 0 {
            let expected = 0.125f32;
            let playhead = plan.node_meter(1, 1).unwrap();
            assert!(
                (playhead - expected).abs() < 1e-3,
                "warped meter(1) drifted: expected {expected}, got {playhead}"
            );
            assert!(out_l[128..].iter().all(|sample| *sample == 0.25));
            assert!(out_r[128..].iter().all(|sample| *sample == 0.5));
        }
        if block >= 8 {
            let silent = out_l.iter().all(|sample| sample.abs() < 1e-6);
            if silent {
                saw_zero_after_loop = true;
            } else if out_l.iter().any(|sample| sample.abs() > 0.2) {
                resumed_after_loop = true;
            }
        }
        thread::sleep(Duration::from_millis(3));
    }
    assert!(
        saw_zero_after_loop,
        "expected asynchronous seek gap at EOF loop wrap"
    );
    assert!(
        resumed_after_loop,
        "warped player never resumed audio after EOF loop wrap"
    );
    assert_eq!(plan.node_meter(1, 2), Some(0.0));
    drop(plan);
    drop(worker);
}

#[test]
fn stream_player_and_recorder_survive_live_graph_hot_swap_via_transfer_live_state_from() {
    let dir = TestDir::new("stream-nodes-hot-swap");
    let total_frames = BLOCK_FRAMES * 8;
    let source_interleaved = make_track_interleaved(0, total_frames);
    let source_path = dir.path("source.wav");
    write_wav(&source_path, &source_interleaved, total_frames);

    let record_path = dir.path("recorded.wav");
    let worker = StreamIoWorker::new(StreamIoConfig::default()).unwrap();
    let playback = register_playback(&worker, &source_path);
    let writer = WavWriter::create(
        &record_path,
        SAMPLE_RATE,
        CHANNELS_U16,
        WavSampleFormat::Float32,
    )
    .unwrap();
    let record_stream = worker.register_record(writer).unwrap();

    let player_factory = StreamPlayerFactory::from_playback(vec![playback]);
    let player_spec = Arc::new(player_factory.spec().clone());
    let recorder_factory = StreamRecorderFactory::with_stream(record_stream);
    let recorder_spec = Arc::new(recorder_factory.spec().clone());

    let mut registry = NodeRegistry::new();
    registry.register(player_factory).unwrap();
    registry.register(recorder_factory).unwrap();

    let build_graph = |extra_gain: bool| {
        let player_cfg = CustomNodeConfig::new().with("streamIndex", 0.0);
        let rec_cfg = CustomNodeConfig::new()
            .with("streamIndex", 0.0)
            .with("record", 1.0);
        let mut nodes = vec![
            NodeSpec {
                id: 1,
                kind: NodeKind::Custom {
                    spec: player_spec.clone(),
                    config: player_cfg,
                },
            },
            NodeSpec {
                id: 2,
                kind: NodeKind::Custom {
                    spec: recorder_spec.clone(),
                    config: rec_cfg,
                },
            },
            NodeSpec {
                id: 3,
                kind: NodeKind::Output,
            },
        ];
        let connections = if extra_gain {
            nodes.push(NodeSpec {
                id: 4,
                kind: NodeKind::FixedGain { gain: 1.0 },
            });
            vec![
                Connection {
                    from: 1,
                    output_port: 0,
                    to: 2,
                    input_port: 0,
                },
                Connection {
                    from: 2,
                    output_port: 0,
                    to: 4,
                    input_port: 0,
                },
                Connection {
                    from: 4,
                    output_port: 0,
                    to: 3,
                    input_port: 0,
                },
            ]
        } else {
            vec![
                Connection {
                    from: 1,
                    output_port: 0,
                    to: 2,
                    input_port: 0,
                },
                Connection {
                    from: 2,
                    output_port: 0,
                    to: 3,
                    input_port: 0,
                },
            ]
        };
        GraphDescription { nodes, connections }
    };

    let mut plan_a = build_graph(false)
        .compile_with_registry(SAMPLE_RATE as f32, BLOCK_FRAMES, false, None, &registry)
        .unwrap();

    let zero = vec![0.0f32; BLOCK_FRAMES];
    let mut out_l = vec![0.0f32; BLOCK_FRAMES];
    let mut out_r = vec![0.0f32; BLOCK_FRAMES];
    let mut captured_l = Vec::with_capacity(total_frames);
    let mut captured_r = Vec::with_capacity(total_frames);

    for _ in 0..4 {
        plan_a.process([&zero, &zero], [&mut out_l, &mut out_r]);
        captured_l.extend_from_slice(&out_l);
        captured_r.extend_from_slice(&out_r);
    }

    // Re-prepare a modified graph against the SAME registry while plan_a holds the live streams!
    let mut plan_b = build_graph(true)
        .compile_with_registry(SAMPLE_RATE as f32, BLOCK_FRAMES, false, None, &registry)
        .unwrap();
    let transferred = plan_b.transfer_live_state_from(&mut plan_a);
    assert!(
        transferred >= 2,
        "expected both stream-player and stream-recorder to transfer state, got {transferred}"
    );
    drop(plan_a);

    for _ in 0..4 {
        plan_b.process([&zero, &zero], [&mut out_l, &mut out_r]);
        captured_l.extend_from_slice(&out_l);
        captured_r.extend_from_slice(&out_r);
    }
    drop(plan_b);
    drop(worker);

    let recorded = read_wav(&record_path, total_frames);
    for frame in 0..total_frames {
        assert_eq!(captured_l[frame], source_interleaved[frame * 2]);
        assert_eq!(captured_r[frame], source_interleaved[frame * 2 + 1]);
        assert_eq!(recorded[frame * 2], source_interleaved[frame * 2]);
        assert_eq!(recorded[frame * 2 + 1], source_interleaved[frame * 2 + 1]);
    }
}

#[test]
fn stream_recorder_runs_when_unrouted_with_idle_sleep_enabled() {
    let dir = TestDir::new("stream-recorder-always-active");
    let total_frames = BLOCK_FRAMES * 4;
    let record_path = dir.path("side-tap.wav");
    let worker = StreamIoWorker::new(StreamIoConfig::default()).unwrap();
    let writer = WavWriter::create(
        &record_path,
        SAMPLE_RATE,
        CHANNELS_U16,
        WavSampleFormat::Float32,
    )
    .unwrap();
    let record_stream = worker.register_record(writer).unwrap();

    let recorder_factory = StreamRecorderFactory::with_stream(record_stream);
    assert!(recorder_factory.always_active());
    let recorder_spec = Arc::new(recorder_factory.spec().clone());
    let mut registry = NodeRegistry::new();
    registry.register(recorder_factory).unwrap();

    let rec_cfg = CustomNodeConfig::new().with("record", 1.0);
    // Side-tap: InputRaw -> Output AND InputRaw -> StreamRecorder (unrouted output!)
    let graph = GraphDescription {
        nodes: vec![
            NodeSpec {
                id: 1,
                kind: NodeKind::InputRaw,
            },
            NodeSpec {
                id: 2,
                kind: NodeKind::Custom {
                    spec: recorder_spec,
                    config: rec_cfg,
                },
            },
            NodeSpec {
                id: 3,
                kind: NodeKind::Output,
            },
        ],
        connections: vec![
            Connection {
                from: 1,
                output_port: 0,
                to: 3,
                input_port: 0,
            },
            Connection {
                from: 1,
                output_port: 0,
                to: 2,
                input_port: 0,
            },
        ],
    };
    let mut plan = graph
        .compile_with_registry(SAMPLE_RATE as f32, BLOCK_FRAMES, false, None, &registry)
        .unwrap();
    plan.set_idle_sleep(true);

    let input_interleaved = make_track_interleaved(2, total_frames);
    let mut out_l = vec![0.0f32; BLOCK_FRAMES];
    let mut out_r = vec![0.0f32; BLOCK_FRAMES];
    for block in 0..4 {
        let mut in_l = vec![0.0f32; BLOCK_FRAMES];
        let mut in_r = vec![0.0f32; BLOCK_FRAMES];
        for i in 0..BLOCK_FRAMES {
            let f = block * BLOCK_FRAMES + i;
            in_l[i] = input_interleaved[f * 2];
            in_r[i] = input_interleaved[f * 2 + 1];
        }
        plan.process([&in_l, &in_r], [&mut out_l, &mut out_r]);
    }
    drop(plan);
    drop(worker);

    let recorded = read_wav(&record_path, total_frames);
    assert_eq!(recorded, input_interleaved);
}

#[test]
fn stream_player_apply_node_command_seeks_and_sets_loop_range() {
    let dir = TestDir::new("stream-player-commands");
    let total_frames = 4096usize;
    let mut source_interleaved = Vec::with_capacity(total_frames * CHANNELS);
    for frame in 0..total_frames {
        let v = (frame as f32 + 1.0) / 8192.0;
        source_interleaved.push(v);
        source_interleaved.push(-v);
    }
    let source_path = dir.path("ramp.wav");
    write_wav(&source_path, &source_interleaved, total_frames);

    let worker = StreamIoWorker::new(StreamIoConfig::default()).unwrap();
    let active = worker
        .register_playback(WavReader::open(&source_path).unwrap())
        .unwrap();
    let preroll = worker
        .register_playback(WavReader::open(&source_path).unwrap())
        .unwrap();
    let looped = manifold_stream::LoopedPlaybackStream::new(
        active,
        preroll,
        manifold_stream::LoopPlaybackConfig {
            loop_start: 0,
            loop_end: 2048,
            crossfade_frames: 0,
            enabled: true,
        },
    )
    .unwrap();
    assert!(looped.wait_for_prefill(Duration::from_secs(5)));

    let player_factory = StreamPlayerFactory::from_looped(vec![looped]);
    let player_spec = Arc::new(player_factory.spec().clone());
    let mut registry = NodeRegistry::new();
    registry.register(player_factory).unwrap();

    let cfg = CustomNodeConfig::new().with("loopEnabled", 1.0);
    let graph = GraphDescription {
        nodes: vec![
            NodeSpec {
                id: 1,
                kind: NodeKind::Custom {
                    spec: player_spec,
                    config: cfg,
                },
            },
            NodeSpec {
                id: 2,
                kind: NodeKind::Output,
            },
        ],
        connections: vec![Connection {
            from: 1,
            output_port: 0,
            to: 2,
            input_port: 0,
        }],
    };
    let mut plan = graph
        .compile_with_registry(SAMPLE_RATE as f32, BLOCK_FRAMES, false, None, &registry)
        .unwrap();

    // Update loop range and seek to frame 1536 through generic apply_node_command.
    assert!(plan.apply_node_command(1, manifold_stream::CMD_SET_LOOP_RANGE, &[1024.0, 2048.0]));
    assert!(plan.apply_node_command(1, manifold_stream::CMD_SEEK, &[1536.0]));

    let zero = vec![0.0f32; BLOCK_FRAMES];
    let mut out_l = vec![0.0f32; BLOCK_FRAMES];
    let mut out_r = vec![0.0f32; BLOCK_FRAMES];
    // Wait for async seek ack by pumping briefly.
    let mut first_nonzero = None;
    for _ in 0..40 {
        plan.process([&zero, &zero], [&mut out_l, &mut out_r]);
        if let Some(&v) = out_l.iter().find(|v| v.abs() > 1e-6) {
            first_nonzero = Some(v);
            break;
        }
        thread::sleep(Duration::from_millis(5));
    }
    let val = first_nonzero.expect("expected audio after CMD_SEEK");
    let expected = (1536.0 + 1.0) / 8192.0;
    assert!(
        (val - expected).abs() < 1e-5,
        "expected seek to frame 1536 ({expected}), got {val}"
    );
    drop(plan);
    drop(worker);
}

#[test]
fn stream_player_transfer_state_syncs_loop_enabled_warp_cache_and_clamps_huge_seek() {
    // Regression for Grug Round 75 P1 #3 & P1 #4:
    // 1. Live hot-swap transferring a LoopedPlaybackStream into a new graph with
    //    `loopEnabled = 0.0` and `speed = 1.5` must sync `source.set_loop_enabled(false)`
    //    and activate the warp cache rather than staying stuck looping.
    // 2. `CMD_SEEK` with a huge finite target (`1e30`) must clamp cleanly instead of
    //    wrapping `cache_base` to a negative `i64`.
    let dir = TestDir::new("stream-transfer-sync-clamp");
    let frames = 4096usize;
    let mut track = Vec::with_capacity(frames * CHANNELS);
    for i in 0..frames {
        let v = if i < 1024 { 0.25f32 } else { 0.75f32 };
        track.push(v);
        track.push(-v);
    }
    let source_path = dir.path("sync-source.wav");
    write_wav(&source_path, &track, frames);

    let worker = StreamIoWorker::new(StreamIoConfig::default()).unwrap();
    let active = worker
        .register_playback(WavReader::open(&source_path).unwrap())
        .unwrap();
    let preroll = worker
        .register_playback(WavReader::open(&source_path).unwrap())
        .unwrap();
    let looped = manifold_stream::LoopedPlaybackStream::new(
        active,
        preroll,
        manifold_stream::LoopPlaybackConfig {
            loop_start: 0,
            loop_end: 1024,
            crossfade_frames: 0,
            enabled: true,
        },
    )
    .unwrap();
    assert!(looped.wait_for_prefill(Duration::from_secs(5)));

    let player_factory = StreamPlayerFactory::from_looped(vec![looped]);
    let player_spec = Arc::new(player_factory.spec().clone());
    let mut registry = NodeRegistry::new();
    registry.register(player_factory).unwrap();

    let build_plan = |loop_enabled: f64, speed: f64| {
        let cfg = CustomNodeConfig::new()
            .with("loopEnabled", loop_enabled)
            .with("speed", speed);
        let graph = GraphDescription {
            nodes: vec![
                NodeSpec {
                    id: 1,
                    kind: NodeKind::Custom {
                        spec: player_spec.clone(),
                        config: cfg,
                    },
                },
                NodeSpec {
                    id: 2,
                    kind: NodeKind::Output,
                },
            ],
            connections: vec![Connection {
                from: 1,
                output_port: 0,
                to: 2,
                input_port: 0,
            }],
        };
        graph
            .compile_with_registry(SAMPLE_RATE as f32, BLOCK_FRAMES, false, None, &registry)
            .unwrap()
    };

    let mut plan_a = build_plan(1.0, 1.0);
    let zero = vec![0.0f32; BLOCK_FRAMES];
    let mut out_l = vec![0.0f32; BLOCK_FRAMES];
    let mut out_r = vec![0.0f32; BLOCK_FRAMES];
    for _ in 0..5 {
        plan_a.process([&zero, &zero], [&mut out_l, &mut out_r]);
        assert!(out_l.iter().all(|&s| (s - 0.25).abs() < 1e-5));
        thread::sleep(Duration::from_millis(25));
    }

    // Hot-swap into plan_b with loopEnabled = 0.0 and speed = 1.5 (varispeed cache active).
    let mut plan_b = build_plan(0.0, 1.5);
    let transferred = plan_b.transfer_live_state_from(&mut plan_a);
    assert!(transferred >= 1);

    // Must advance past loop_end (1024) into the 0.75 region (not stay stuck looping 0.25!).
    let mut saw_past_loop = false;
    for _ in 0..12 {
        plan_b.process([&zero, &zero], [&mut out_l, &mut out_r]);
        assert!(out_l.iter().all(|v| v.is_finite()));
        if out_l.iter().any(|&v| v > 0.6) {
            saw_past_loop = true;
            break;
        }
        thread::sleep(Duration::from_millis(25));
    }
    assert!(
        saw_past_loop,
        "hot-swap with loopEnabled=0.0 must sync LoopedPlaybackStream and advance past loop_end"
    );

    // Huge finite seek target must clamp cleanly without negative cache_base corruption.
    assert!(plan_b.apply_node_command(1, manifold_stream::CMD_SEEK, &[1.0e30]));
    for _ in 0..4 {
        plan_b.process([&zero, &zero], [&mut out_l, &mut out_r]);
        assert!(out_l.iter().all(|v| v.is_finite()));
        assert!(out_r.iter().all(|v| v.is_finite()));
    }
    drop(plan_b);
    drop(plan_a);
    drop(worker);
}
