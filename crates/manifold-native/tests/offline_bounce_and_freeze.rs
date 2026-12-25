use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use manifold_core::events::EventKind;
use manifold_core::graph::{
    Connection, ExecutionPlan, GraphDescription, GraphError, NodeKind, NodeSpec,
};
use manifold_core::{MeterPoint, TempoCurve, TempoMap, TempoPoint, TransportState};
use manifold_native::offline_bounce::{
    OfflineBounceConfig, OfflineBounceError, OfflineRenderer, SampleEncoding, StemRenderTarget,
    TailPolicy, read_wav_interleaved,
};
use manifold_native::track_freeze::{
    FreezeCleanupPolicy, FreezeProvenance, FrozenProcessor, freeze_track,
};
use manifold_native::{
    CustomNode, CustomNodeConfig, CustomNodeFactory, CustomNodeSpec, CustomPortSpec,
    CustomProcessCtx, NativeProcessor, NodeRegistry, packs,
};
use manifold_stream::{StreamingPeakCache, WavReader};

static NEXT_TEST_DIR: AtomicU64 = AtomicU64::new(1);

/// RAII temporary directory under Cargo's target tmpdir (never `/tmp`).
struct TestDir {
    path: PathBuf,
}

impl TestDir {
    fn new(label: &str) -> Self {
        let id = NEXT_TEST_DIR.fetch_add(1, Ordering::Relaxed);
        let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
            .join("manifold-native-offline-freeze")
            .join(format!("{label}-{}-{id}", std::process::id()));
        fs::create_dir_all(&path).expect("create test directory");
        Self { path }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.path.join(name)
    }

    fn dir(&self, name: &str) -> PathBuf {
        let path = self.path.join(name);
        fs::create_dir_all(&path).expect("create test subdirectory");
        path
    }
}

impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn edge(from: u64, to: u64, input_port: usize) -> Connection {
    Connection {
        from,
        to,
        input_port,
        output_port: 0,
    }
}

fn synth_delay_filter_graph() -> GraphDescription {
    GraphDescription {
        nodes: vec![
            NodeSpec {
                id: 1,
                kind: NodeKind::VoiceSynth,
            },
            NodeSpec {
                id: 2,
                kind: NodeKind::Delay {
                    max_delay_ms: 120.0,
                },
            },
            NodeSpec {
                id: 3,
                kind: NodeKind::Svf,
            },
            NodeSpec {
                id: 4,
                kind: NodeKind::Output,
            },
        ],
        connections: vec![edge(1, 2, 0), edge(2, 3, 0), edge(3, 4, 0)],
    }
}

fn compile_graph(
    graph: &GraphDescription,
    sample_rate: f32,
    max_frames: usize,
    registry: &NodeRegistry,
) -> ExecutionPlan {
    packs::compile(graph, sample_rate, max_frames, false, None, registry).expect("compile graph")
}

fn compile_synth_plan(max_frames: usize) -> ExecutionPlan {
    let registry = NodeRegistry::new();
    let mut plan = compile_graph(&synth_delay_filter_graph(), 48_000.0, max_frames, &registry);
    assert!(plan.set_parameter(2, 0, 28.0)); // delay time ms
    assert!(plan.set_parameter(2, 1, 0.55)); // feedback
    assert!(plan.set_parameter(2, 2, 0.8)); // wet mix
    assert!(plan.set_parameter(3, 1, 2400.0)); // filter cutoff
    plan
}

fn ramp_tempo_map() -> TempoMap {
    TempoMap::new(
        vec![
            TempoPoint {
                ppq: 0.0,
                bpm: 90.0,
                curve: TempoCurve::Linear,
            },
            TempoPoint {
                ppq: 8.0,
                bpm: 150.0,
                curve: TempoCurve::Step,
            },
        ],
        vec![MeterPoint {
            ppq: 0.0,
            numerator: 4,
            denominator: 4,
        }],
    )
    .expect("valid tempo map")
}

fn note_events() -> Vec<(u64, EventKind)> {
    vec![
        (
            0,
            EventKind::NoteOn {
                channel: 0,
                note: 60,
                velocity: 110,
            },
        ),
        (
            1_800,
            EventKind::NoteOff {
                channel: 0,
                note: 60,
            },
        ),
        (
            3_500,
            EventKind::NoteOn {
                channel: 0,
                note: 67,
                velocity: 100,
            },
        ),
        (
            5_200,
            EventKind::NoteOff {
                channel: 0,
                note: 67,
            },
        ),
    ]
}

fn assert_peak_cache_parity(cache: &StreamingPeakCache, path: &PathBuf, base_bin: usize) {
    let mut reader = WavReader::open(path).expect("reopen bounce WAV");
    let reopened = StreamingPeakCache::from_backend(&mut reader, base_bin).expect("rebuild peaks");
    assert_eq!(cache.channels(), reopened.channels());
    assert_eq!(cache.base_frames_per_bin(), reopened.base_frames_per_bin());
    assert_eq!(cache.total_frames(), reopened.total_frames());
    assert_eq!(cache.lod_count(), reopened.lod_count());
    for level in 0..cache.lod_count() {
        assert_eq!(
            cache.lod_bins(level),
            reopened.lod_bins(level),
            "peak LOD {level} must match reopened WAV"
        );
    }
}

fn oscillator_plan(frequency: f32) -> ExecutionPlan {
    let graph = GraphDescription {
        nodes: vec![
            NodeSpec {
                id: 1,
                kind: NodeKind::Oscillator {
                    frequency,
                    amplitude: 0.35,
                    waveform: 1,
                },
            },
            NodeSpec {
                id: 2,
                kind: NodeKind::Output,
            },
        ],
        connections: vec![edge(1, 2, 0)],
    };
    compile_graph(&graph, 48_000.0, 256, &NodeRegistry::new())
}

#[test]
fn deterministic_bounce_is_block_size_invariant_and_peak_parity_holds() {
    let dir = TestDir::new("deterministic");
    let events = note_events();
    let mut config = OfflineBounceConfig {
        sample_rate: 48_000,
        block_frames: 128,
        channels: 2,
        encoding: SampleEncoding::Float32,
        duration_frames: 48_000,
        tail_policy: TailPolicy::None,
        compensate_pdc: true,
        tempo_map: Some(ramp_tempo_map()),
        peak_base_bin_frames: 256,
    };

    let path_128 = dir.path("bounce-128.wav");
    let mut plan_128 = compile_synth_plan(512);
    let report_128 =
        OfflineRenderer::bounce_stereo_to_wav(&mut plan_128, &config, &events, &path_128, None)
            .expect("bounce 128");

    config.block_frames = 512;
    let path_512 = dir.path("bounce-512.wav");
    let mut plan_512 = compile_synth_plan(512);
    let report_512 =
        OfflineRenderer::bounce_stereo_to_wav(&mut plan_512, &config, &events, &path_512, None)
            .expect("bounce 512");

    assert_eq!(fs::read(&path_128).unwrap(), fs::read(&path_512).unwrap());
    assert_eq!(report_128.pcm_sha256, report_512.pcm_sha256);
    assert_eq!(report_128.frames_written, config.duration_frames);
    assert_eq!(report_128.tail_frames_written, 0);
    assert_eq!(report_512.frames_written, config.duration_frames);
    assert!(report_128.peak_linear > 0.0);
    assert!(report_128.rms_linear > 0.0);
    assert!(
        report_128.realtime_factor > 1.0,
        "expected faster-than-realtime bounce, got {}",
        report_128.realtime_factor
    );
    assert_peak_cache_parity(&report_128.peaks, &path_128, config.peak_base_bin_frames);

    // Reusing the same plan through the renderer is reset-deterministic too.
    config.block_frames = 128;
    let path_repeat = dir.path("bounce-repeat.wav");
    let report_repeat =
        OfflineRenderer::bounce_stereo_to_wav(&mut plan_128, &config, &events, &path_repeat, None)
            .expect("repeat bounce");
    assert_eq!(report_repeat.pcm_sha256, report_128.pcm_sha256);
    assert_eq!(
        fs::read(&path_repeat).unwrap(),
        fs::read(&path_128).unwrap()
    );
}

#[test]
fn plan_tail_or_silence_captures_decaying_tail_and_stops() {
    let dir = TestDir::new("tail");
    let events = note_events();
    let mut plan = compile_synth_plan(256);
    let plan_tail = plan.tail_samples();
    let config = OfflineBounceConfig {
        sample_rate: 48_000,
        block_frames: 256,
        channels: 2,
        encoding: SampleEncoding::Float32,
        duration_frames: 6_000,
        tail_policy: TailPolicy::PlanTailOrSilence {
            max_tail_frames: 48_000,
            silence_threshold_db: -70.0,
            consecutive_silent_frames: 480,
        },
        compensate_pdc: true,
        tempo_map: None,
        peak_base_bin_frames: 128,
    };
    let path = dir.path("tail.wav");
    let report = OfflineRenderer::bounce_stereo_to_wav(&mut plan, &config, &events, &path, None)
        .expect("tail bounce");
    assert!(report.frames_written > config.duration_frames);
    assert!(report.tail_frames_written > 0);
    assert!(
        report.frames_written <= config.duration_frames + 48_000,
        "tail must stay bounded by max_tail_frames (plan tail {plan_tail:?})"
    );
    if plan_tail.is_none() {
        assert!(
            report.frames_written < config.duration_frames + 48_000,
            "silence detector should stop before max_tail_frames"
        );
    }

    // A finite plan tail bound is clamped to max_tail_frames.
    let graph = GraphDescription {
        nodes: vec![
            NodeSpec {
                id: 1,
                kind: NodeKind::Constant { value: 0.2 },
            },
            NodeSpec {
                id: 2,
                kind: NodeKind::Delay {
                    max_delay_ms: 100.0,
                },
            },
            NodeSpec {
                id: 3,
                kind: NodeKind::Output,
            },
        ],
        connections: vec![edge(1, 2, 0), edge(2, 3, 0)],
    };
    let mut bounded_plan = compile_graph(&graph, 48_000.0, 256, &NodeRegistry::new());
    assert!(bounded_plan.tail_samples().is_some());
    let bounded_config = OfflineBounceConfig {
        duration_frames: 240,
        tail_policy: TailPolicy::PlanTailOrSilence {
            max_tail_frames: 1_000,
            silence_threshold_db: -120.0,
            consecutive_silent_frames: 500,
        },
        ..config.clone()
    };
    let bounded_path = dir.path("bounded-tail.wav");
    let bounded_report = OfflineRenderer::bounce_stereo_to_wav(
        &mut bounded_plan,
        &bounded_config,
        &[],
        &bounded_path,
        None,
    )
    .expect("bounded tail bounce");
    assert_eq!(bounded_report.tail_frames_written, 1_000);
    assert_eq!(bounded_report.frames_written, 1_240);
}

#[derive(Clone)]
struct ImpulseLatencyNode {
    latency: usize,
    processed: u64,
}

impl CustomNode for ImpulseLatencyNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let frames = ctx.frames();
        if let Some([out_l, out_r]) = ctx.output_audio(0) {
            for index in 0..frames {
                let frame = self.processed + index as u64;
                let sample = if frame == self.latency as u64 {
                    1.0
                } else {
                    0.0
                };
                out_l[index] = sample;
                out_r[index] = sample;
            }
        }
        self.processed += frames as u64;
    }

    fn set_parameter(&mut self, _: u32, _: f32) -> bool {
        false
    }

    fn parameter_target(&self, _: u32) -> Option<f32> {
        None
    }

    fn reset(&mut self) {
        self.processed = 0;
    }

    fn latency_samples(&self) -> usize {
        self.latency
    }
}

struct ImpulseLatencyFactory {
    spec: CustomNodeSpec,
    latency: usize,
}

impl CustomNodeFactory for ImpulseLatencyFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.spec
    }

    fn prepare(
        &self,
        _config: &CustomNodeConfig,
        _sample_rate: f32,
        _max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        Ok(Box::new(ImpulseLatencyNode {
            latency: self.latency,
            processed: 0,
        }))
    }
}

fn compile_latency_plan(latency: usize) -> (ExecutionPlan, usize) {
    let spec = Arc::new(CustomNodeSpec {
        type_id: "test/impulse-latency".to_string(),
        display_name: "Test Impulse Latency".to_string(),
        version: "1.0.0".to_string(),
        inputs: Vec::new(),
        outputs: vec![CustomPortSpec::audio("out")],
        parameters: Vec::new(),
    });
    let mut registry = NodeRegistry::new();
    registry
        .register(ImpulseLatencyFactory {
            spec: (*spec).clone(),
            latency,
        })
        .unwrap();
    let graph = GraphDescription {
        nodes: vec![
            NodeSpec {
                id: 1,
                kind: NodeKind::Custom {
                    spec,
                    config: CustomNodeConfig::new(),
                },
            },
            NodeSpec {
                id: 2,
                kind: NodeKind::Output,
            },
        ],
        connections: vec![edge(1, 2, 0)],
    };
    let plan = compile_graph(&graph, 48_000.0, 256, &registry);
    (plan, latency)
}

#[test]
fn pdc_compensation_aligns_impulse_at_frame_zero() {
    let dir = TestDir::new("pdc");
    let latency = 37;
    let mut config = OfflineBounceConfig {
        sample_rate: 48_000,
        block_frames: 128,
        channels: 2,
        encoding: SampleEncoding::Float32,
        duration_frames: 256,
        tail_policy: TailPolicy::None,
        compensate_pdc: true,
        tempo_map: None,
        peak_base_bin_frames: 64,
    };

    let (mut compensated_plan, _) = compile_latency_plan(latency);
    let compensated_path = dir.path("compensated.wav");
    let report = OfflineRenderer::bounce_stereo_to_wav(
        &mut compensated_plan,
        &config,
        &[],
        &compensated_path,
        None,
    )
    .expect("compensated bounce");
    assert_eq!(report.pdc_trimmed_frames, latency);
    assert_eq!(report.frames_written, config.duration_frames);
    let (_, channels, samples) = read_wav_interleaved(&compensated_path).unwrap();
    assert_eq!(channels, 2);
    let (frames, _) = samples.as_chunks::<2>();
    let left: Vec<f32> = frames.iter().map(|frame| frame[0]).collect();
    assert_eq!(
        left[0], 1.0,
        "impulse should land at frame 0 after PDC trim"
    );
    assert!(left[1..].iter().all(|&sample| sample == 0.0));

    config.compensate_pdc = false;
    let (mut raw_plan, _) = compile_latency_plan(latency);
    let raw_path = dir.path("raw.wav");
    let raw_report =
        OfflineRenderer::bounce_stereo_to_wav(&mut raw_plan, &config, &[], &raw_path, None)
            .expect("raw bounce");
    assert_eq!(raw_report.pdc_trimmed_frames, 0);
    let (_, _, raw_samples) = read_wav_interleaved(&raw_path).unwrap();
    let (raw_frames, _) = raw_samples.as_chunks::<2>();
    let raw_left: Vec<f32> = raw_frames.iter().map(|frame| frame[0]).collect();
    assert_eq!(raw_left[latency], 1.0);
    assert!(raw_left[..latency].iter().all(|&sample| sample == 0.0));
}

#[test]
fn multi_bus_stem_export_writes_aligned_distinct_stems_and_rejects_bad_names() {
    let dir = TestDir::new("stems");
    let out_dir = dir.dir("stems-out");
    let config = OfflineBounceConfig {
        sample_rate: 48_000,
        block_frames: 256,
        channels: 2,
        encoding: SampleEncoding::Pcm24,
        duration_frames: 4_800,
        tail_policy: TailPolicy::None,
        compensate_pdc: true,
        tempo_map: None,
        peak_base_bin_frames: 128,
    };
    let names = ["drums", "bass", "pad", "lead"];
    let frequencies = [82.0, 110.0, 220.0, 660.0];
    let mut plans: Vec<ExecutionPlan> = frequencies
        .iter()
        .map(|&frequency| oscillator_plan(frequency))
        .collect();
    let mut stems: Vec<StemRenderTarget<'_>> = names
        .iter()
        .zip(plans.iter_mut())
        .map(|(name, plan)| StemRenderTarget {
            name: (*name).to_string(),
            plan,
            events: &[],
        })
        .collect();
    let reports = OfflineRenderer::bounce_stems_to_wav(&mut stems, &config, &out_dir, None)
        .expect("stem export");
    assert_eq!(reports.len(), 4);
    let mut digests = BTreeSet::new();
    for (report, expected_name) in reports.iter().zip(names) {
        assert_eq!(report.name, expected_name);
        let path = out_dir.join(format!("{expected_name}.wav"));
        assert!(path.exists());
        assert_eq!(report.output_path, path);
        assert_eq!(report.frames_written, config.duration_frames);
        assert!(report.peak_linear > 0.0);
        assert!(report.rms_linear > 0.0);
        assert!(digests.insert(report.pcm_sha256));
        let (_, channels, samples) = read_wav_interleaved(&path).unwrap();
        assert_eq!(channels, 2);
        assert_eq!(samples.len(), config.duration_frames as usize * 2);
    }

    let mut traversal_plan = oscillator_plan(330.0);
    let mut traversal_stems = [StemRenderTarget {
        name: "../evil".to_string(),
        plan: &mut traversal_plan,
        events: &[],
    }];
    let traversal_err =
        OfflineRenderer::bounce_stems_to_wav(&mut traversal_stems, &config, &out_dir, None)
            .expect_err("path traversal must be rejected");
    assert!(matches!(
        traversal_err,
        OfflineBounceError::InvalidStemName(_)
    ));

    let mut duplicate_a = oscillator_plan(330.0);
    let mut duplicate_b = oscillator_plan(440.0);
    let mut duplicate_stems = [
        StemRenderTarget {
            name: "Drums".to_string(),
            plan: &mut duplicate_a,
            events: &[],
        },
        StemRenderTarget {
            name: "drums".to_string(),
            plan: &mut duplicate_b,
            events: &[],
        },
    ];
    let duplicate_err =
        OfflineRenderer::bounce_stems_to_wav(&mut duplicate_stems, &config, &out_dir, None)
            .expect_err("case-insensitive duplicate names must be rejected");
    assert!(matches!(
        duplicate_err,
        OfflineBounceError::DuplicateStemName(_)
    ));
    assert!(!out_dir.join("Drums.wav").exists());

    for invalid_name in ["CON", "nul.txt", "drums.", "drums "] {
        let mut invalid_stems = [StemRenderTarget {
            name: invalid_name.to_string(),
            plan: &mut traversal_plan,
            events: &[],
        }];
        let err = OfflineRenderer::bounce_stems_to_wav(&mut invalid_stems, &config, &out_dir, None)
            .expect_err("reserved or unsafe stem name must be rejected");
        assert!(
            matches!(err, OfflineBounceError::InvalidStemName(_)),
            "unexpected error for {invalid_name:?}: {err}"
        );
    }
}

#[test]
fn plan_validation_rejects_bad_block_and_sample_rate_and_clears_stale_tempo() {
    let dir = TestDir::new("validation");
    let base_config = OfflineBounceConfig {
        sample_rate: 48_000,
        block_frames: 128,
        channels: 2,
        encoding: SampleEncoding::Float32,
        duration_frames: 1_024,
        tail_policy: TailPolicy::None,
        compensate_pdc: true,
        tempo_map: None,
        peak_base_bin_frames: 64,
    };

    let mut small_plan = compile_synth_plan(64);
    let block_path = dir.path("oversized-block.wav");
    let err = OfflineRenderer::bounce_stereo_to_wav(
        &mut small_plan,
        &base_config,
        &[],
        &block_path,
        None,
    )
    .expect_err("block_frames larger than plan max_frames must be rejected");
    assert!(matches!(err, OfflineBounceError::InvalidConfig(_)));
    assert!(!block_path.exists());

    let mut rate_plan = compile_synth_plan(256);
    let mut wrong_rate = base_config.clone();
    wrong_rate.sample_rate = 44_100;
    let rate_path = dir.path("wrong-rate.wav");
    let err =
        OfflineRenderer::bounce_stereo_to_wav(&mut rate_plan, &wrong_rate, &[], &rate_path, None)
            .expect_err("mismatched sample rate must be rejected");
    assert!(matches!(err, OfflineBounceError::InvalidConfig(_)));
    assert!(!rate_path.exists());

    let mut stale_plan = compile_synth_plan(256);
    stale_plan.set_tempo_map(Some(ramp_tempo_map()));
    stale_plan.set_transport(TransportState {
        playing: true,
        valid: true,
        ..TransportState::inactive()
    });
    stale_plan.set_transport_sample(9_999);
    let stale_path = dir.path("stale-cleared.wav");
    let stale_report = OfflineRenderer::bounce_stereo_to_wav(
        &mut stale_plan,
        &base_config,
        &note_events(),
        &stale_path,
        None,
    )
    .expect("bounce with stale state cleared");
    assert!(stale_plan.tempo_map().is_none());
    assert!(!stale_plan.transport().valid);
    assert_eq!(stale_plan.transport_sample(), 0);

    let mut fresh_plan = compile_synth_plan(256);
    let fresh_path = dir.path("fresh-no-tempo.wav");
    let fresh_report = OfflineRenderer::bounce_stereo_to_wav(
        &mut fresh_plan,
        &base_config,
        &note_events(),
        &fresh_path,
        None,
    )
    .expect("fresh bounce");
    assert_eq!(stale_report.pcm_sha256, fresh_report.pcm_sha256);
}

#[test]
fn cancellation_returns_cancelled_and_removes_partial_output() {
    let dir = TestDir::new("cancel");
    let config = OfflineBounceConfig {
        sample_rate: 48_000,
        block_frames: 256,
        channels: 2,
        encoding: SampleEncoding::Float32,
        duration_frames: 48_000,
        tail_policy: TailPolicy::None,
        compensate_pdc: true,
        tempo_map: None,
        peak_base_bin_frames: 256,
    };
    let mut plan = compile_synth_plan(256);
    let path = dir.path("cancelled.wav");
    let mut progress = |done: u64, total: u64| -> bool { done * 4 < total };
    let result =
        OfflineRenderer::bounce_stereo_to_wav(&mut plan, &config, &[], &path, Some(&mut progress));
    assert!(matches!(result, Err(OfflineBounceError::Cancelled)));
    assert!(!path.exists(), "partial output must be removed on cancel");
}

#[test]
fn cancellation_during_pdc_preroll_responds_and_cleans_up() {
    let dir = TestDir::new("preroll-cancel");
    let (mut plan, _) = compile_latency_plan(8_192);
    let config = OfflineBounceConfig {
        sample_rate: 48_000,
        block_frames: 128,
        channels: 2,
        encoding: SampleEncoding::Float32,
        duration_frames: 64,
        tail_policy: TailPolicy::None,
        compensate_pdc: true,
        tempo_map: None,
        peak_base_bin_frames: 64,
    };
    let path = dir.path("preroll-cancelled.wav");
    let mut calls = 0u32;
    let mut progress = |_done: u64, _total: u64| -> bool {
        calls += 1;
        false
    };
    let result =
        OfflineRenderer::bounce_stereo_to_wav(&mut plan, &config, &[], &path, Some(&mut progress));
    assert!(matches!(result, Err(OfflineBounceError::Cancelled)));
    assert_eq!(
        calls, 1,
        "pre-roll must poll the progress callback immediately"
    );
    assert!(!path.exists());
}

fn render_plan_events_to_bytes(
    path: &PathBuf,
    config: &OfflineBounceConfig,
    events: &[(u64, EventKind)],
    max_frames: usize,
) -> (manifold_native::OfflineBounceReport, Vec<u8>) {
    let mut plan = compile_synth_plan(max_frames);
    let report =
        OfflineRenderer::bounce_stereo_to_wav(&mut plan, config, events, path, None).unwrap();
    let bytes = fs::read(path).unwrap();
    (report, bytes)
}

#[test]
fn track_freeze_unfreeze_provenance_and_cache_integrity() {
    let dir = TestDir::new("freeze");
    let cache_dir = dir.dir("cache");
    let events = note_events();
    let config = OfflineBounceConfig {
        sample_rate: 48_000,
        block_frames: 256,
        channels: 2,
        encoding: SampleEncoding::Float32,
        duration_frames: 12_000,
        tail_policy: TailPolicy::PlanTailOrSilence {
            max_tail_frames: 24_000,
            silence_threshold_db: -75.0,
            consecutive_silent_frames: 480,
        },
        compensate_pdc: true,
        tempo_map: Some(ramp_tempo_map()),
        peak_base_bin_frames: 256,
    };
    let graph_digest = b"canonical-graph-v1";
    let live_plan = compile_synth_plan(512);

    // Fresh live render for parity comparison.
    let fresh_path = dir.path("fresh.wav");
    let (fresh_report, fresh_bytes) =
        render_plan_events_to_bytes(&fresh_path, &config, &events, 512);

    let mut handle = freeze_track(
        "track-1",
        live_plan,
        graph_digest,
        &config,
        &events,
        &cache_dir,
    )
    .expect("freeze track");
    assert_eq!(handle.artifact.track_id, "track-1");
    assert_eq!(handle.artifact.frames_written, fresh_report.frames_written);
    assert_eq!(
        handle.artifact.tail_frames,
        fresh_report.tail_frames_written
    );
    assert_eq!(handle.artifact.pcm_sha256, fresh_report.pcm_sha256);
    assert!(handle.artifact.wav_path.exists());
    assert_eq!(fs::read(&handle.artifact.wav_path).unwrap(), fresh_bytes);
    assert!(handle.parked_plan().node_count() > 0);

    // Stream the frozen track and compare bit-exactly against the fresh WAV.
    let (_, channels, fresh_samples) = read_wav_interleaved(&fresh_path).unwrap();
    assert_eq!(channels, 2);
    let total_frames = handle.artifact.frames_written as usize;
    let mut streamed_left = Vec::with_capacity(total_frames);
    let mut streamed_right = Vec::with_capacity(total_frames);
    let mut block_left = vec![0.0_f32; 257];
    let mut block_right = vec![0.0_f32; 257];
    loop {
        let got = handle
            .read_frozen_block(&mut block_left, &mut block_right)
            .expect("read frozen block");
        if got == 0 {
            break;
        }
        streamed_left.extend_from_slice(&block_left[..got]);
        streamed_right.extend_from_slice(&block_right[..got]);
    }
    assert_eq!(streamed_left.len(), total_frames);
    assert_eq!(streamed_right.len(), total_frames);
    let mut max_abs_diff = 0.0_f32;
    for index in 0..total_frames {
        let fresh_l = fresh_samples[index * 2];
        let fresh_r = fresh_samples[index * 2 + 1];
        max_abs_diff = max_abs_diff
            .max((streamed_left[index] - fresh_l).abs())
            .max((streamed_right[index] - fresh_r).abs());
    }
    assert_eq!(max_abs_diff, 0.0, "frozen stream must be bit-exact");
    handle.rewind_frozen();
    let got = handle
        .read_frozen_block(&mut block_left[..64], &mut block_right[..64])
        .unwrap();
    assert_eq!(got, 64);

    // Partial final block and EOF zero-fill the unread tail cleanly.
    handle.seek_frozen_frame(handle.artifact.frames_written - 37);
    let mut tail_block_l = [9.0_f32; 128];
    let mut tail_block_r = [9.0_f32; 128];
    let got = handle
        .read_frozen_block(&mut tail_block_l, &mut tail_block_r)
        .unwrap();
    assert_eq!(got, 37);
    assert!(tail_block_l[37..].iter().all(|&sample| sample == 0.0));
    assert!(tail_block_r[37..].iter().all(|&sample| sample == 0.0));
    let mut eof_l = [9.0_f32; 32];
    let mut eof_r = [9.0_f32; 32];
    assert_eq!(handle.read_frozen_block(&mut eof_l, &mut eof_r).unwrap(), 0);
    assert!(eof_l.iter().all(|&sample| sample == 0.0));
    assert!(eof_r.iter().all(|&sample| sample == 0.0));

    // Provenance validation and invalidation.
    let provenance = handle.artifact.provenance.clone();
    assert_eq!(provenance.channels, config.channels);
    let same = FreezeProvenance::compute(
        "track-1",
        graph_digest,
        &events,
        config.tempo_map.as_ref(),
        config.sample_rate,
        config.channels,
        config.duration_frames,
        handle.artifact.tail_frames,
        provenance.pdc_trimmed_frames,
        config.encoding,
    );
    assert!(provenance.is_valid_for(&same));
    let different_channels = FreezeProvenance::compute(
        "track-1",
        graph_digest,
        &events,
        config.tempo_map.as_ref(),
        config.sample_rate,
        1,
        config.duration_frames,
        handle.artifact.tail_frames,
        provenance.pdc_trimmed_frames,
        config.encoding,
    );
    assert!(!provenance.is_valid_for(&different_channels));
    let different_graph = FreezeProvenance::compute(
        "track-1",
        b"canonical-graph-v2",
        &events,
        config.tempo_map.as_ref(),
        config.sample_rate,
        config.channels,
        config.duration_frames,
        handle.artifact.tail_frames,
        provenance.pdc_trimmed_frames,
        config.encoding,
    );
    assert!(!provenance.is_valid_for(&different_graph));
    let mut changed_events = events.clone();
    changed_events[0].1 = EventKind::NoteOn {
        channel: 0,
        note: 61,
        velocity: 110,
    };
    let different_events = FreezeProvenance::compute(
        "track-1",
        graph_digest,
        &changed_events,
        config.tempo_map.as_ref(),
        config.sample_rate,
        config.channels,
        config.duration_frames,
        handle.artifact.tail_frames,
        provenance.pdc_trimmed_frames,
        config.encoding,
    );
    assert!(!provenance.is_valid_for(&different_events));
    let different_tempo = FreezeProvenance::compute(
        "track-1",
        graph_digest,
        &events,
        Some(&TempoMap::constant(120.0, 4, 4).unwrap()),
        config.sample_rate,
        config.channels,
        config.duration_frames,
        handle.artifact.tail_frames,
        provenance.pdc_trimmed_frames,
        config.encoding,
    );
    assert!(!provenance.is_valid_for(&different_tempo));

    // Cache integrity passes on intact WAV and fails closed after byte corruption.
    handle.verify_cache_integrity().expect("intact cache");
    let wav_path = handle.artifact.wav_path.clone();
    let original = fs::read(&wav_path).unwrap();
    let mut corrupted = original.clone();
    let middle = corrupted.len() / 2;
    corrupted[middle] ^= 0xFF;
    fs::write(&wav_path, &corrupted).unwrap();
    assert!(handle.verify_cache_integrity().is_err());
    fs::write(&wav_path, &original).unwrap();
    handle.verify_cache_integrity().expect("restored cache");

    // Unfreeze restores the live plan, which renders bit-exact identical audio.
    let mut restored = handle.unfreeze();
    assert!(wav_path.exists(), "KeepCache retains the cache WAV");
    let restored_path = dir.path("restored.wav");
    let restored_report = OfflineRenderer::bounce_stereo_to_wav(
        &mut restored,
        &config,
        &events,
        &restored_path,
        None,
    )
    .expect("bounce restored plan");
    assert_eq!(restored_report.pcm_sha256, fresh_report.pcm_sha256);
    assert_eq!(fs::read(&restored_path).unwrap(), fresh_bytes);

    // DeleteCache cleanup policy removes the cache WAV on unfreeze.
    let delete_handle = freeze_track(
        "track-delete",
        restored,
        graph_digest,
        &config,
        &events,
        &cache_dir,
    )
    .expect("freeze delete track")
    .with_cleanup_policy(FreezeCleanupPolicy::DeleteCache);
    let delete_path = delete_handle.artifact.wav_path.clone();
    assert!(delete_path.exists());
    let restored_again = delete_handle.unfreeze();
    assert!(!delete_path.exists());

    // Re-freezing the same identity over an existing KeepCache WAV is atomic
    // and removes the old destination before rename (required on Windows).
    let refreezed = freeze_track(
        "track-1",
        restored_again,
        graph_digest,
        &config,
        &events,
        &cache_dir,
    )
    .expect("refreeze identical path");
    assert_eq!(refreezed.artifact.pcm_sha256, fresh_report.pcm_sha256);
    assert_eq!(refreezed.artifact.wav_path, wav_path);
    refreezed.verify_cache_integrity().unwrap();
    let _ = refreezed.unfreeze();
}

#[test]
fn shared_freeze_cache_survives_first_delete_until_last_handle_unfreezes() {
    let dir = TestDir::new("freeze-shared-lease");
    let cache_dir = dir.dir("cache");
    let events = note_events();
    let config = OfflineBounceConfig {
        sample_rate: 48_000,
        block_frames: 256,
        channels: 2,
        encoding: SampleEncoding::Float32,
        duration_frames: 2_048,
        tail_policy: TailPolicy::None,
        compensate_pdc: true,
        tempo_map: None,
        peak_base_bin_frames: 128,
    };
    let graph_digest = b"shared-lease-graph-v1";

    // FrozenTrack: two identical handles both configured with DeleteCache.
    let handle_a = freeze_track(
        "shared-track",
        compile_synth_plan(256),
        graph_digest,
        &config,
        &events,
        &cache_dir,
    )
    .expect("freeze handle A")
    .with_cleanup_policy(FreezeCleanupPolicy::DeleteCache);
    let mut handle_b = freeze_track(
        "shared-track",
        compile_synth_plan(256),
        graph_digest,
        &config,
        &events,
        &cache_dir,
    )
    .expect("freeze handle B")
    .with_cleanup_policy(FreezeCleanupPolicy::DeleteCache);

    let shared_path = handle_a.artifact.wav_path.clone();
    assert_eq!(shared_path, handle_b.artifact.wav_path);
    assert!(shared_path.exists());
    let (_, _, expected_samples) = read_wav_interleaved(&shared_path).unwrap();

    // Unfreezing Handle A must NOT delete the cache WAV out from under Handle B.
    let _ = handle_a.unfreeze();
    assert!(
        shared_path.exists(),
        "cache WAV must remain while Handle B is live"
    );
    handle_b
        .verify_cache_integrity()
        .expect("Handle B must reopen and verify cache after Handle A unfreezes");

    let total_frames = handle_b.artifact.frames_written as usize;
    let mut left = vec![0.0f32; total_frames];
    let mut right = vec![0.0f32; total_frames];
    let got = handle_b.read_frozen_block(&mut left, &mut right).unwrap();
    assert_eq!(got, total_frames);
    let (expected_frames, _) = expected_samples.as_chunks::<2>();
    for (index, pair) in expected_frames.iter().enumerate() {
        assert_eq!(left[index].to_bits(), pair[0].to_bits());
        assert_eq!(right[index].to_bits(), pair[1].to_bits());
    }

    // Unfreezing the final live handle cleanly deletes the cache WAV.
    let _ = handle_b.unfreeze();
    assert!(
        !shared_path.exists(),
        "cache WAV must be deleted once the last live handle unfreezes"
    );

    // FrozenProcessor: same lease protection for identical processor freezes.
    let proc_graph = synth_delay_filter_graph();
    let proc_a = NativeProcessor::prepare(&proc_graph, 48_000.0, 256).expect("prepare proc A");
    let proc_b = NativeProcessor::prepare(&proc_graph, 48_000.0, 256).expect("prepare proc B");
    let frozen_a = FrozenProcessor::freeze(
        "shared-proc",
        proc_a,
        graph_digest,
        &config,
        &[],
        &[],
        None,
        &cache_dir,
    )
    .expect("freeze proc A")
    .with_cleanup_policy(FreezeCleanupPolicy::DeleteCache);
    let mut frozen_b = FrozenProcessor::freeze(
        "shared-proc",
        proc_b,
        graph_digest,
        &config,
        &[],
        &[],
        None,
        &cache_dir,
    )
    .expect("freeze proc B")
    .with_cleanup_policy(FreezeCleanupPolicy::DeleteCache);

    let proc_path = frozen_a.artifact.wav_path.clone();
    assert_eq!(proc_path, frozen_b.artifact.wav_path);
    let _ = frozen_a.unfreeze();
    assert!(proc_path.exists());
    frozen_b.verify_cache_integrity().unwrap();
    let mut proc_l = vec![0.0f32; 64];
    let mut proc_r = vec![0.0f32; 64];
    assert_eq!(
        frozen_b
            .read_frozen_block(&mut proc_l, &mut proc_r)
            .unwrap(),
        64
    );
    let _ = frozen_b.unfreeze();
    assert!(!proc_path.exists());
}

#[derive(Clone)]
struct SingleImpulseNode {
    emitted: bool,
}

impl CustomNode for SingleImpulseNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let frames = ctx.frames();
        if let Some([out_l, out_r]) = ctx.output_audio(0) {
            out_l[..frames].fill(0.0);
            out_r[..frames].fill(0.0);
            if !self.emitted && frames > 0 {
                out_l[0] = 1.0;
                out_r[0] = 1.0;
                self.emitted = true;
            }
        }
    }

    fn set_parameter(&mut self, _: u32, _: f32) -> bool {
        false
    }

    fn parameter_target(&self, _: u32) -> Option<f32> {
        None
    }

    fn reset(&mut self) {
        self.emitted = false;
    }

    fn tail_samples(&self) -> Option<u32> {
        Some(0)
    }
}

struct SingleImpulseFactory {
    spec: CustomNodeSpec,
}

impl CustomNodeFactory for SingleImpulseFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.spec
    }

    fn prepare(
        &self,
        _config: &CustomNodeConfig,
        _sample_rate: f32,
        _max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        Ok(Box::new(SingleImpulseNode { emitted: false }))
    }
}

#[derive(Clone)]
struct FixedEchoNode {
    delay: usize,
    gain: f32,
    buf_l: Vec<f32>,
    buf_r: Vec<f32>,
    pos: usize,
}

impl CustomNode for FixedEchoNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let frames = ctx.frames();
        let mut in_l = [0.0f32; 256];
        let mut in_r = [0.0f32; 256];
        if let Some([src_l, src_r]) = ctx.input_audio(0) {
            in_l[..frames].copy_from_slice(&src_l[..frames]);
            in_r[..frames].copy_from_slice(&src_r[..frames]);
        }
        if let Some([out_l, out_r]) = ctx.output_audio(0) {
            for ((dst_l, dst_r), (&x_l, &x_r)) in out_l[..frames]
                .iter_mut()
                .zip(out_r[..frames].iter_mut())
                .zip(in_l[..frames].iter().zip(in_r[..frames].iter()))
            {
                let d_l = self.buf_l[self.pos];
                let d_r = self.buf_r[self.pos];
                self.buf_l[self.pos] = x_l;
                self.buf_r[self.pos] = x_r;
                self.pos = (self.pos + 1) % self.delay;
                *dst_l = x_l + d_l * self.gain;
                *dst_r = x_r + d_r * self.gain;
            }
        }
    }

    fn set_parameter(&mut self, _: u32, _: f32) -> bool {
        false
    }

    fn parameter_target(&self, _: u32) -> Option<f32> {
        None
    }

    fn reset(&mut self) {
        self.buf_l.fill(0.0);
        self.buf_r.fill(0.0);
        self.pos = 0;
    }

    fn tail_samples(&self) -> Option<u32> {
        Some(self.delay as u32)
    }
}

struct FixedEchoFactory {
    spec: CustomNodeSpec,
    delay: usize,
    gain: f32,
}

impl CustomNodeFactory for FixedEchoFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.spec
    }

    fn prepare(
        &self,
        _config: &CustomNodeConfig,
        _sample_rate: f32,
        _max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        Ok(Box::new(FixedEchoNode {
            delay: self.delay,
            gain: self.gain,
            buf_l: vec![0.0; self.delay],
            buf_r: vec![0.0; self.delay],
            pos: 0,
        }))
    }
}

fn cascaded_echo_graph_and_registry() -> (GraphDescription, NodeRegistry) {
    let impulse_spec = Arc::new(CustomNodeSpec {
        type_id: "test/single-impulse".to_string(),
        display_name: "Test Single Impulse".to_string(),
        version: "1.0.0".to_string(),
        inputs: Vec::new(),
        outputs: vec![CustomPortSpec::audio("out")],
        parameters: Vec::new(),
    });
    let echo_spec = Arc::new(CustomNodeSpec {
        type_id: "test/fixed-echo-64".to_string(),
        display_name: "Test Fixed Echo 64".to_string(),
        version: "1.0.0".to_string(),
        inputs: vec![CustomPortSpec::audio("in")],
        outputs: vec![CustomPortSpec::audio("out")],
        parameters: Vec::new(),
    });
    let mut registry = NodeRegistry::new();
    registry
        .register(SingleImpulseFactory {
            spec: (*impulse_spec).clone(),
        })
        .unwrap();
    registry
        .register(FixedEchoFactory {
            spec: (*echo_spec).clone(),
            delay: 64,
            gain: 0.5,
        })
        .unwrap();
    let graph = GraphDescription {
        nodes: vec![
            NodeSpec {
                id: 1,
                kind: NodeKind::Custom {
                    spec: impulse_spec,
                    config: CustomNodeConfig::new(),
                },
            },
            NodeSpec {
                id: 2,
                kind: NodeKind::Custom {
                    spec: Arc::clone(&echo_spec),
                    config: CustomNodeConfig::new(),
                },
            },
            NodeSpec {
                id: 3,
                kind: NodeKind::Custom {
                    spec: echo_spec,
                    config: CustomNodeConfig::new(),
                },
            },
            NodeSpec {
                id: 4,
                kind: NodeKind::Output,
            },
        ],
        connections: vec![edge(1, 2, 0), edge(2, 3, 0), edge(3, 4, 0)],
    };
    (graph, registry)
}

#[test]
fn plan_tail_or_silence_preserves_delayed_echo_taps_past_early_silence_gap() {
    let dir = TestDir::new("cascaded-echo-tail");
    let (graph, registry) = cascaded_echo_graph_and_registry();
    let config = OfflineBounceConfig {
        sample_rate: 48_000,
        block_frames: 64,
        channels: 2,
        encoding: SampleEncoding::Float32,
        duration_frames: 1,
        tail_policy: TailPolicy::PlanTailOrSilence {
            max_tail_frames: 4_096,
            silence_threshold_db: -60.0,
            consecutive_silent_frames: 8,
        },
        compensate_pdc: true,
        tempo_map: None,
        peak_base_bin_frames: 64,
    };

    // 1. ExecutionPlan bounce path.
    let mut plan = compile_graph(&graph, 48_000.0, 256, &registry);
    assert_eq!(plan.tail_samples(), Some(128));
    let plan_path = dir.path("plan-echoes.wav");
    let plan_report =
        OfflineRenderer::bounce_stereo_to_wav(&mut plan, &config, &[], &plan_path, None)
            .expect("bounce cascaded echo plan");
    assert_eq!(plan_report.frames_written, 129);
    let (_, _, plan_samples) = read_wav_interleaved(&plan_path).unwrap();
    let (plan_frames, _) = plan_samples.as_chunks::<2>();
    assert_eq!(plan_frames[0][0], 1.0, "dry impulse at frame 0");
    assert_eq!(plan_frames[64][0], 1.0, "first echo tap at frame 64");
    assert_eq!(plan_frames[128][0], 0.25, "cascaded echo tap at frame 128");

    // 2. NativeProcessor bounce path.
    let mut processor =
        NativeProcessor::prepare_with_registry(&graph, 48_000.0, 256, false, None, &registry)
            .expect("prepare proc");
    assert_eq!(processor.plan().tail_samples(), Some(128));
    let proc_path = dir.path("proc-echoes.wav");
    let proc_report = OfflineRenderer::bounce_processor_to_wav(
        &mut processor,
        &config,
        &[],
        &[],
        None,
        &proc_path,
        None,
    )
    .expect("bounce cascaded echo processor");
    assert_eq!(proc_report.frames_written, 129);
    let (_, _, proc_samples) = read_wav_interleaved(&proc_path).unwrap();
    let (proc_frames, _) = proc_samples.as_chunks::<2>();
    assert_eq!(proc_frames[0][0], 1.0, "dry impulse at frame 0");
    assert_eq!(proc_frames[64][0], 1.0, "first echo tap at frame 64");
    assert_eq!(proc_frames[128][0], 0.25, "cascaded echo tap at frame 128");
}
