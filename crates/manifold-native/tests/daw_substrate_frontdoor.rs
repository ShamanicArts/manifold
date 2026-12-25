//! End-to-end behavioral proofs that Waves 1–6 DAW substrate primitives run
//! through Manifold's real `GraphWorkspace -> NativeProject -> NativeProcessor`
//! front doors with zero side-door workarounds and zero hardcoded node indices.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use manifold_core::events::EventKind;
use manifold_core::{TempoCurve, TempoMap, TempoPoint, TransportState};
use manifold_native::author::GraphWorkspace;
use manifold_native::automation_thin::{
    AUTOMATION_LANE_CMD_SET_POINTS, AUTOMATION_LANE_MAX_POINTS, AutomationCurveKind,
    AutomationPoint, ThinConfig, encode_automation_lane_command, merge_pass_into_lane,
    thin_captured_points,
};
use manifold_native::automation_write::{
    AutomationCaptureRing, AutomationMode, LaneWriteConfig, LaneWriteEngine,
};
use manifold_native::parameters::graph_parameter_id;
use manifold_native::project::NativeProject;
use manifold_native::{
    AudioBlock, AudioWorkerPool, AutomationRampCurve, FreezeCleanupPolicy, FrozenProcessor,
    NativeProcessor, OfflineBounceConfig, OfflineRenderer, SampleEncoding, TailPolicy,
    TimelineAutomationRamp, TimelineMidiEvent,
};

const SAMPLE_RATE: f32 = 48_000.0;
static NEXT_DIR_ID: AtomicU64 = AtomicU64::new(1);

struct TestDir(PathBuf);

impl TestDir {
    fn new(prefix: &str) -> Self {
        let base = std::env::var_os("CARGO_TARGET_TMPDIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/tmp"));
        let id = NEXT_DIR_ID.fetch_add(1, Ordering::Relaxed);
        let dir = base.join(format!(
            "manifold-frontdoor-{prefix}-{}-{id}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).expect("create test temp dir");
        Self(dir)
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn prepare_workspace(ws: &GraphWorkspace, max_frames: usize) -> NativeProcessor {
    let doc = ws.to_project().expect("export workspace to project JSON");
    let json = serde_json::to_vec(&doc).expect("serialize project JSON");
    let project = NativeProject::parse(&json).expect("parse NativeProject");
    project
        .prepare(SAMPLE_RATE, max_frames)
        .expect("prepare NativeProcessor")
}

#[test]
fn workspace_instrument_bounces_and_freezes_without_hardcoded_node_1() {
    let dir = TestDir::new("bounce-freeze");
    let mut ws = GraphWorkspace::new();
    // Node 1 is InputRaw, node 3 is Output in GraphWorkspace::new().
    ws.add(2, "midi-input").unwrap();
    ws.add(4, "voice-synth").unwrap();
    ws.add(5, "gain").unwrap();
    ws.connect(2, "out", 4, "midi").unwrap();
    ws.connect(4, "out", 5, "audio").unwrap();
    ws.connect(5, "out", 3, "in").unwrap();
    ws.set_parameter(5, 0, 1.0).unwrap();

    let mut proc = prepare_workspace(&ws, 512);
    // Node 1 is InputRaw; default_event_node MUST resolve to MidiInput (node 2).
    assert_eq!(proc.default_event_node(), Some(2));

    let events = vec![
        TimelineMidiEvent {
            sample: 0,
            node: 2,
            kind: EventKind::NoteOn {
                channel: 0,
                note: 60,
                velocity: 115,
            },
        },
        TimelineMidiEvent {
            sample: 12_000,
            node: 2,
            kind: EventKind::NoteOff {
                channel: 0,
                note: 60,
            },
        },
    ];
    let gain_param = graph_parameter_id(5, 0);
    let ramps = vec![TimelineAutomationRamp {
        start_sample: 0,
        end_sample: 12_000,
        id: gain_param,
        start_normalized: 0.25,
        end_normalized: 0.9,
        curve: AutomationRampCurve::Linear,
    }];
    let cfg = OfflineBounceConfig {
        sample_rate: SAMPLE_RATE as u32,
        block_frames: 256,
        channels: 2,
        encoding: SampleEncoding::Float32,
        duration_frames: 16_384,
        tail_policy: TailPolicy::FixedFrames(4_096),
        compensate_pdc: true,
        tempo_map: None,
        peak_base_bin_frames: 256,
    };

    let bounce_path = dir.path("workspace-bounce.wav");
    let report = OfflineRenderer::bounce_processor_to_wav(
        &mut proc,
        &cfg,
        &events,
        &ramps,
        None,
        &bounce_path,
        None,
    )
    .expect("bounce NativeProcessor workspace instrument");
    assert_eq!(report.frames_written, 20_480);
    assert!(
        report.peak_linear > 0.05,
        "expected audible bounced instrument, got peak={}",
        report.peak_linear
    );

    // Freeze the NativeProcessor directly through FrozenProcessor and verify parity + unfreeze.
    let mut frozen = FrozenProcessor::freeze(
        "lead-synth",
        proc,
        b"workspace-synth-v1",
        &cfg,
        &events,
        &ramps,
        None,
        dir.path("freeze-cache"),
    )
    .expect("freeze NativeProcessor")
    .with_cleanup_policy(FreezeCleanupPolicy::DeleteCache);
    frozen.verify_cache_integrity().unwrap();
    assert_eq!(frozen.artifact().pcm_sha256, report.pcm_sha256);

    let mut fl = vec![0.0f32; 256];
    let mut fr = vec![0.0f32; 256];
    let mut frozen_peak = 0.0f32;
    let mut total_read = 0usize;
    loop {
        let got = frozen.read_frozen_block(&mut fl, &mut fr).unwrap();
        if got == 0 {
            break;
        }
        total_read += got;
        for &s in &fl[..got] {
            frozen_peak = frozen_peak.max(s.abs());
        }
    }
    assert_eq!(total_read as u64, report.frames_written);
    assert!((frozen_peak - report.peak_linear).abs() < 1e-6);

    let cache_path = frozen.artifact().wav_path.clone();
    let mut restored_proc = frozen.unfreeze();
    assert!(!Path::new(&cache_path).exists());

    // Legacy bounce_stereo_to_wav over the workspace ExecutionPlan must ALSO
    // resolve MidiInput (node 2) automatically instead of failing on InputRaw (node 1).
    let legacy_path = dir.path("legacy-plan-bounce.wav");
    let legacy_events = [
        (
            0u64,
            EventKind::NoteOn {
                channel: 0,
                note: 64,
                velocity: 110,
            },
        ),
        (
            10_000u64,
            EventKind::NoteOff {
                channel: 0,
                note: 64,
            },
        ),
    ];
    let legacy_report = OfflineRenderer::bounce_stereo_to_wav(
        restored_proc.plan_mut(),
        &cfg,
        &legacy_events,
        &legacy_path,
        None,
    )
    .expect("legacy bounce_stereo_to_wav must resolve MidiInput (node 2)");
    assert!(legacy_report.peak_linear > 0.05);
}

#[test]
fn automation_write_thin_merge_commits_into_live_automation_lane_via_native_processor() {
    // Build a real workspace with automation-lane modulating a constant->gain path.
    let mut ws = GraphWorkspace::new();
    ws.add(4, "automation-lane").unwrap();
    ws.add(5, "constant").unwrap();
    ws.add(6, "gain").unwrap();
    ws.set_parameter(5, 0, 1.0).unwrap();
    ws.set_parameter(4, 0, 4.0).unwrap(); // lengthBeats = 4.0
    ws.set_parameter(4, 4, 0.0).unwrap(); // smoothMs = 0.0 for exact value tracking
    ws.connect(5, "out", 6, "audio").unwrap();
    ws.connect(4, "cv", 6, "parameter:0").unwrap();
    ws.connect(6, "out", 3, "in").unwrap();

    let mut proc = prepare_workspace(&ws, 256);

    // 1. Capture a real Touch gesture via LaneWriteEngine + lock-free SPSC capture ring.
    let (mut producer, mut consumer) = AutomationCaptureRing::new(512);
    let mut engine = LaneWriteEngine::new(LaneWriteConfig {
        lane_id: 4,
        mode: AutomationMode::Touch,
        touch_return_samples: 0,
        min_capture_interval_samples: 64,
    });
    engine.begin_touch(0.1);
    for step in 0..=40 {
        let ppq = 0.5 + (step as f64 / 40.0) * 2.0; // 0.5..=2.5 beats
        let val = (0.1 + (step as f32 / 40.0) * 0.8).clamp(0.0, 1.0); // ramp 0.1 -> 0.9
        engine.move_gesture(val);
        engine.step(true, ppq, 0.25, 128, &mut producer);
    }
    engine.end_touch();
    engine.step(true, 2.55, 0.25, 128, &mut producer);

    // 2. Drain captured points off the audio thread, thin with Douglas-Peucker,
    //    merge into existing lane, and encode the portable CMD_SET_POINTS command.
    let mut raw = Vec::new();
    consumer.drain_into(&mut raw, 512);
    assert!(
        raw.len() >= 20,
        "expected dense touch capture, got {}",
        raw.len()
    );

    let thinned = thin_captured_points(&raw, &ThinConfig::default());
    assert!(
        thinned.len() < raw.len(),
        "thinning should reduce points: raw={} thinned={}",
        raw.len(),
        thinned.len()
    );
    let base_lane = vec![
        AutomationPoint {
            ppq: 0.0,
            value: 0.25,
            curve: AutomationCurveKind::Linear,
        },
        AutomationPoint {
            ppq: 4.0,
            value: 0.25,
            curve: AutomationCurveKind::Linear,
        },
    ];
    let merged = merge_pass_into_lane(&base_lane, &thinned);
    let cmd_args = encode_automation_lane_command(&merged, AUTOMATION_LANE_MAX_POINTS);

    // 3. Commit into the live manifold/automation-lane node via NativeProcessor::apply_command!
    assert!(
        proc.apply_command(4, AUTOMATION_LANE_CMD_SET_POINTS, &cmd_args),
        "NativeProcessor::apply_command must commit thinned lane into manifold/automation-lane"
    );

    // 4. Drive with a TempoMap via NativeProcessor::set_tempo_map and verify live audio gain!
    let map = TempoMap::new(
        vec![TempoPoint {
            ppq: 0.0,
            bpm: 120.0,
            curve: TempoCurve::Step,
        }],
        Vec::new(),
    )
    .unwrap();
    proc.set_tempo_map(Some(map));
    proc.set_transport(TransportState {
        playing: true,
        tempo_bpm: 120.0,
        ppq_position: 0.0,
        bar_start_ppq: 0.0,
        time_sig_num: 4,
        time_sig_den: 4,
        valid: true,
    });

    // At 120 BPM & 48 kHz, 1 beat = 24,000 samples.
    // Sample at beat 0.25 (before punch -> ~0.25), beat 1.5 (mid ramp -> ~0.5), beat 2.4 (near top -> ~0.86).
    let mut sample_at_beat = |beat: f64| -> f32 {
        let target_sample = (beat * 24_000.0).round() as u64;
        proc.set_transport_sample(target_sample);
        let mut l = [0.0f32; 64];
        let mut r = [0.0f32; 64];
        // Settle Gain's 1-pole smoother over ~64 ms at this transport position.
        for _ in 0..48 {
            proc.set_transport_sample(target_sample);
            proc.process(AudioBlock {
                main: None,
                sidechain: None,
                output: [&mut l, &mut r],
                events: &[],
            })
            .unwrap();
        }
        l[63]
    };

    let v_pre = sample_at_beat(0.2);
    let v_mid = sample_at_beat(1.5);
    let v_hi = sample_at_beat(2.4);
    assert!(
        (v_pre - 0.25).abs() < 0.05,
        "pre-punch exterior should hold ~0.25, got {v_pre}"
    );
    assert!(
        (v_mid - 0.50).abs() < 0.08,
        "mid-ramp at beat 1.5 should be ~0.50, got {v_mid}"
    );
    assert!(
        v_hi > 0.78,
        "upper ramp at beat 2.4 should rise above 0.78, got {v_hi}"
    );
}

#[test]
fn native_processor_runs_euclidean_seq_bit_exact_and_parallel_dag() {
    // 1. EuclideanSeq -> VoiceSynth inside GraphWorkspace -> NativeProcessor:
    //    prove 0.000e0 bit-exact irregular block partition invariance through NativeProcessor!
    let mut seq_ws = GraphWorkspace::new();
    seq_ws.add(4, "euclidean-seq").unwrap();
    seq_ws.add(5, "voice-synth").unwrap();
    seq_ws.set_parameter(4, 0, 1.0).unwrap(); // play
    seq_ws.set_parameter(4, 1, 16.0).unwrap(); // steps
    seq_ws.set_parameter(4, 2, 7.0).unwrap(); // pulses
    seq_ws.connect(4, "midi", 5, "midi").unwrap();
    seq_ws.connect(5, "out", 3, "in").unwrap();

    let map = TempoMap::new(
        vec![
            TempoPoint {
                ppq: 0.0,
                bpm: 104.0,
                curve: TempoCurve::Exponential,
            },
            TempoPoint {
                ppq: 4.0,
                bpm: 156.0,
                curve: TempoCurve::Step,
            },
        ],
        Vec::new(),
    )
    .unwrap();

    let render_blocks = |blocks: &[usize]| -> Vec<f32> {
        let mut proc = prepare_workspace(&seq_ws, 512);
        proc.set_tempo_map(Some(map.clone()));
        proc.set_transport_loop_ppq(Some((0.0, 4.0)));
        proc.set_transport_sample(0);
        proc.set_transport(TransportState {
            playing: true,
            tempo_bpm: 104.0,
            ppq_position: 0.0,
            bar_start_ppq: 0.0,
            time_sig_num: 4,
            time_sig_den: 4,
            valid: true,
        });
        let total: usize = blocks.iter().sum();
        let mut out = Vec::with_capacity(total);
        for &b in blocks {
            let mut l = vec![0.0f32; b];
            let mut r = vec![0.0f32; b];
            proc.process(AudioBlock {
                main: None,
                sidechain: None,
                output: [&mut l, &mut r],
                events: &[],
            })
            .unwrap();
            out.extend_from_slice(&l);
        }
        out
    };

    let total = 24_000usize;
    let uniform: Vec<usize> = std::iter::repeat_n(512, total / 512)
        .chain(std::iter::once(total % 512).filter(|&r| r > 0))
        .collect();
    let pat = [17usize, 64, 113, 29, 128, 161];
    let mut irregular = Vec::new();
    let mut rem = total;
    let mut i = 0;
    while rem > 0 {
        let chunk = pat[i % pat.len()].min(rem);
        irregular.push(chunk);
        rem -= chunk;
        i += 1;
    }
    let u = render_blocks(&uniform);
    let ir = render_blocks(&irregular);
    let max_diff = u
        .iter()
        .zip(&ir)
        .map(|(a, b)| (a - b).abs())
        .fold(0.0f32, f32::max);
    assert_eq!(
        max_diff, 0.0,
        "EuclideanSeq -> VoiceSynth inside NativeProcessor must be 0.000e0 bit-exact, got {max_diff}"
    );
    let peak = u.iter().map(|v| v.abs()).fold(0.0f32, f32::max);
    assert!(
        peak > 0.05,
        "expected audible Euclidean synth output, got {peak}"
    );

    // 2. Multi-branch GraphWorkspace -> NativeProcessor::process_parallel parity (0.000e0).
    let mut par_ws = GraphWorkspace::new();
    par_ws.add(2, "midi-input").unwrap();
    par_ws.add(20, "bus-mixer").unwrap();
    par_ws.connect(20, "audio", 3, "in").unwrap();
    for ch in 0..8u32 {
        let synth_id = 30 + ch * 2;
        let filter_id = 31 + ch * 2;
        par_ws.add(synth_id, "voice-synth").unwrap();
        par_ws.add(filter_id, "svf").unwrap();
        par_ws.connect(2, "out", synth_id, "midi").unwrap();
        par_ws.connect(synth_id, "out", filter_id, "audio").unwrap();
        par_ws
            .connect(filter_id, "out", 20, &format!("ch{}", ch + 1))
            .unwrap();
    }
    let mut seq_proc = prepare_workspace(&par_ws, 256);
    let mut par_proc = prepare_workspace(&par_ws, 256);
    assert!(
        par_proc.parallel_dag_max_width() >= 8,
        "expected >= 8 parallel branches, got {}",
        par_proc.parallel_dag_max_width()
    );
    let pool = AudioWorkerPool::new(4);
    let ev = [manifold_core::events::TimedEvent {
        offset: 0,
        node: 2,
        kind: EventKind::NoteOn {
            channel: 0,
            note: 57,
            velocity: 110,
        },
    }];
    let mut sl = [0.0f32; 256];
    let mut sr = [0.0f32; 256];
    let mut pl = [0.0f32; 256];
    let mut pr = [0.0f32; 256];
    for blk in 0..16 {
        let events = if blk == 0 { &ev[..] } else { &[] };
        seq_proc
            .process(AudioBlock {
                main: None,
                sidechain: None,
                output: [&mut sl, &mut sr],
                events,
            })
            .unwrap();
        par_proc
            .process_parallel(
                &pool,
                AudioBlock {
                    main: None,
                    sidechain: None,
                    output: [&mut pl, &mut pr],
                    events,
                },
            )
            .unwrap();
        for f in 0..256 {
            assert_eq!(sl[f].to_bits(), pl[f].to_bits());
            assert_eq!(sr[f].to_bits(), pr[f].to_bits());
        }
    }
}

#[test]
fn duplex_io_midi_aligner_native_processor_and_stream_record_end_to_end() {
    use manifold_io::{
        AudioIoBackend, AudioStreamConfig, DuplexLatencyPing, LoopbackAudioBackend,
        MidiBlockAligner, MidiInputQueue, RawMidiPacket, RecordingOffsetCompensator,
    };
    use manifold_stream::{
        MultiTrackRecorder, StreamIoConfig, StreamIoWorker, StreamReadBackend, WavReader,
        WavSampleFormat, WavWriter,
    };
    use std::sync::{Arc, Mutex};

    let dir = TestDir::new("duplex-io-e2e");

    // 1. Measure duplex loopback round-trip latency with real DuplexLatencyPing + correlation_curve.
    let simulated_delay = 193usize;
    let ping = Arc::new(Mutex::new(DuplexLatencyPing::new(512)));
    let ping_cb = ping.clone();
    let mut loopback = LoopbackAudioBackend::new(simulated_delay);
    let mut ping_stream = loopback
        .open_duplex(
            AudioStreamConfig {
                device_id: "loopback-duplex".into(),
                sample_rate: SAMPLE_RATE as u32,
                buffer_frames: 128,
                input_channels: 2,
                output_channels: 2,
            },
            Box::new(move |inputs, outputs, frames| {
                outputs[0][..frames].fill(0.0);
                outputs[1][..frames].fill(0.0);
                ping_cb
                    .lock()
                    .unwrap()
                    .process_block(&inputs[0][..frames], &mut outputs[0][..frames]);
            }),
        )
        .unwrap();
    ping_stream.start().unwrap();
    loopback.pump_blocks(10).unwrap();
    drop(ping_stream);

    let measured = ping.lock().unwrap().analyze().expect("MLS ping analysis");
    assert_eq!(measured.round_trip_frames, simulated_delay);
    let mut curve = vec![0.0f32; 513];
    let lags = ping.lock().unwrap().correlation_curve(512, &mut curve);
    assert_eq!(lags, 513);
    assert!(curve[simulated_delay].abs() > 0.99);
    let comp = RecordingOffsetCompensator::from_ping(&measured, 64, 64, 0);
    assert_eq!(comp.recording_alignment_frames(), simulated_delay - 128);

    // 2. Drive hardware MIDI -> MidiBlockAligner -> NativeProcessor (GraphWorkspace) ->
    //    LoopbackAudioBackend -> MultiTrackRecorder WAV!
    let mut ws = GraphWorkspace::new();
    ws.add(2, "midi-input").unwrap();
    ws.add(4, "voice-synth").unwrap();
    ws.connect(2, "out", 4, "midi").unwrap();
    ws.connect(4, "out", 3, "in").unwrap();
    let proc = Arc::new(Mutex::new(prepare_workspace(&ws, 128)));

    let (mut midi_tx, mut midi_rx) = MidiInputQueue::new(64);
    midi_tx
        .try_push(RawMidiPacket::from_bytes(0, &[0x90, 60, 118]))
        .unwrap();
    midi_tx
        .try_push(RawMidiPacket::from_bytes(20_000_000, &[0x80, 60, 0]))
        .unwrap();

    let worker = StreamIoWorker::new(StreamIoConfig::default()).unwrap();
    let rec_path = dir.path("duplex-recorded.wav");
    let writer =
        WavWriter::create(&rec_path, SAMPLE_RATE as u32, 2, WavSampleFormat::Float32).unwrap();
    let (recorder, _rec_handle) = MultiTrackRecorder::start(&worker, vec![writer], 128).unwrap();
    let recorder = Arc::new(Mutex::new(recorder));

    let proc_cb = proc.clone();
    let rec_cb = recorder.clone();
    let mut aligner = MidiBlockAligner::new(SAMPLE_RATE as u32, 2);
    let mut block_index = 0u64;
    let mut audio_backend = LoopbackAudioBackend::new(0);
    let mut stream = audio_backend
        .open_duplex(
            AudioStreamConfig {
                device_id: "loopback-duplex".into(),
                sample_rate: SAMPLE_RATE as u32,
                buffer_frames: 128,
                input_channels: 2,
                output_channels: 2,
            },
            Box::new(move |_inputs, outputs, frames| {
                let mut timed = [manifold_core::events::TimedEvent {
                    offset: 0,
                    node: 2,
                    kind: EventKind::AllNotesOff,
                }; 32];
                let block_start_ns = block_index * 2_666_666;
                let ev_count =
                    aligner.drain_into_block(&mut midi_rx, block_start_ns, frames, &mut timed);
                block_index += 1;
                let (l_slice, r_slice) = outputs.split_at_mut(1);
                let l = &mut l_slice[0][..frames];
                let r = &mut r_slice[0][..frames];
                proc_cb
                    .lock()
                    .unwrap()
                    .process(AudioBlock {
                        main: None,
                        sidechain: None,
                        output: [l, r],
                        events: &timed[..ev_count],
                    })
                    .unwrap();
                let _ = rec_cb
                    .lock()
                    .unwrap()
                    .write_track_planar(0, &[&*l, &*r], frames);
            }),
        )
        .unwrap();
    stream.start().unwrap();
    audio_backend.pump_blocks(16).unwrap();
    drop(stream);
    drop(audio_backend);

    let recorder = Arc::try_unwrap(recorder)
        .ok()
        .expect("sole recorder owner")
        .into_inner()
        .unwrap();
    let summaries = recorder.finish_all(&worker).unwrap();
    assert_eq!(summaries.len(), 1);
    assert_eq!(summaries[0].frames_written, 16 * 128);
    assert_eq!(summaries[0].overruns, 0);

    let mut reader = WavReader::open(&rec_path).unwrap();
    let mut pcm = vec![0.0f32; 16 * 128 * 2];
    reader.read_interleaved(0, &mut pcm).unwrap();
    let peak = pcm.iter().map(|s| s.abs()).fold(0.0f32, f32::max);
    assert!(
        peak > 0.05,
        "expected audible MIDI-triggered synth recorded through duplex loopback, peak={peak}"
    );
    drop(worker);
}

#[test]
fn declared_stereo_bounce_honors_output_bindings_and_timed_events() {
    use manifold_native::offline_bounce::read_wav_interleaved;
    use manifold_native::{AudioBus, InputBinding, IoLayout, OutputChannel};
    let dir = TestDir::new("bound-output");
    let mut ws = GraphWorkspace::new();
    ws.add(7, "midi-input").unwrap();
    ws.add(8, "voice-synth").unwrap();
    ws.add(9, "gain").unwrap();
    ws.connect(7, "out", 8, "midi").unwrap();
    ws.connect(8, "out", 9, "audio").unwrap();
    // Like a Device, bind the instrument itself and leave node 3 disconnected.
    ws.set_io_layout(IoLayout {
        version: 1,
        inputs: vec![],
        outputs: vec![AudioBus {
            id: "main".into(),
            name: "Main".into(),
            channels: 2,
            optional: false,
        }],
        input_bindings: vec![InputBinding {
            node: 1,
            channels: [None, None],
        }],
        output_bindings: vec![
            None,
            Some(OutputChannel {
                node: 9,
                port: 0,
                channel: 0,
            }),
        ],
    })
    .unwrap();
    let events = [TimelineMidiEvent {
        sample: 77,
        node: 7,
        kind: EventKind::NoteOn {
            channel: 0,
            note: 52,
            velocity: 105,
        },
    }];
    let config = OfflineBounceConfig {
        block_frames: 128,
        duration_frames: 2061,
        ..Default::default()
    };
    let mut processor = prepare_workspace(&ws, 128);
    let path = dir.path("declared.wav");
    OfflineRenderer::bounce_processor_to_wav(
        &mut processor,
        &config,
        &events,
        &[],
        None,
        &path,
        None,
    )
    .unwrap();
    let (_, _, pcm) = read_wav_interleaved(&path).unwrap();
    assert_eq!(pcm.len(), 2 * 2061);
    assert!(pcm[..2 * 77].iter().all(|&s| s == 0.));
    assert!(pcm.iter().step_by(2).all(|&s| s == 0.));
    assert!(pcm.iter().skip(1).step_by(2).any(|&s| s.abs() > 0.001));

    let pool = AudioWorkerPool::new(2);
    let mut other = prepare_workspace(&ws, 128);
    OfflineRenderer::bounce_timed_events_to_wav(
        other.plan_mut(),
        &config,
        &events,
        Some(&pool),
        &path,
        None,
    )
    .unwrap();
    assert_eq!(read_wav_interleaved(&path).unwrap().2, pcm);

    let mono = OfflineBounceConfig {
        channels: 1,
        ..config.clone()
    };
    let mut summed = prepare_workspace(&ws, 128);
    OfflineRenderer::bounce_processor_to_wav(
        &mut summed,
        &mono,
        &events,
        &[],
        Some(&pool),
        &path,
        None,
    )
    .unwrap();
    let (_, channels, downmix) = read_wav_interleaved(&path).unwrap();
    assert_eq!(channels, 1);
    assert!(
        downmix
            .iter()
            .copied()
            .eq(pcm.as_chunks::<2>().0.iter().map(|pair| 0.5 * pair[1]))
    );

    let ramp = TimelineAutomationRamp {
        start_sample: 0,
        end_sample: 2000,
        id: graph_parameter_id(9, 0),
        start_normalized: 0.,
        end_normalized: 0.1,
        curve: AutomationRampCurve::Linear,
    };
    let mut other = prepare_workspace(&ws, 128);
    OfflineRenderer::bounce_processor_to_wav(
        &mut other,
        &config,
        &events,
        &[ramp],
        Some(&pool),
        &path,
        None,
    )
    .unwrap();
    let (_, _, faded) = read_wav_interleaved(&path).unwrap();
    assert_ne!(faded, pcm);
    assert!(faded.iter().step_by(2).all(|&s| s == 0.));
    assert!(faded.iter().any(|s| s.abs() > 0.001));
}

#[test]
fn declared_mono_bounce_preserves_level_and_rejects_ambiguous_layouts_up_front() {
    use manifold_native::offline_bounce::read_wav_interleaved;
    use manifold_native::{
        AudioBus, InputBinding, InputChannel, IoLayout, OfflineBounceError, OutputChannel,
    };

    let dir = TestDir::new("mono-output");
    let path = dir.path("mono.wav");
    let mut ws = GraphWorkspace::new();
    ws.add(7, "constant").unwrap();
    ws.set_parameter(7, 0, 0.25).unwrap();
    let bus = |name: &str, channels| AudioBus {
        id: name.into(),
        name: name.into(),
        channels,
        optional: false,
    };
    let mut io = IoLayout {
        version: 1,
        inputs: vec![
            bus("source", 3),
            AudioBus {
                optional: true,
                ..bus("key", 1)
            },
        ],
        outputs: vec![bus("main", 1)],
        input_bindings: vec![InputBinding {
            node: 1,
            channels: [
                Some(InputChannel { bus: 0, channel: 2 }),
                Some(InputChannel { bus: 1, channel: 0 }),
            ],
        }],
        output_bindings: vec![Some(OutputChannel {
            node: 7,
            port: 0,
            channel: 0,
        })],
    };
    ws.set_io_layout(io.clone()).unwrap();
    let mut config = OfflineBounceConfig {
        block_frames: 128,
        duration_frames: 257,
        channels: 1,
        ..Default::default()
    };
    let mut proc = prepare_workspace(&ws, 128);
    OfflineRenderer::bounce_stereo_to_wav(proc.plan_mut(), &config, &[], &path, None).unwrap();
    let (_, channels, pcm) = read_wav_interleaved(&path).unwrap();
    assert_eq!(channels, 1);
    assert_eq!(pcm, vec![0.25; 257]);

    // No implicit mono duplication and no implicit selection of a main bus.
    let original = fs::read(&path).unwrap();
    config.channels = 2;
    assert!(matches!(
        OfflineRenderer::bounce_stereo_to_wav(proc.plan_mut(), &config, &[], &path, None),
        Err(OfflineBounceError::InvalidConfig(_))
    ));
    assert_eq!(fs::read(&path).unwrap(), original);
    io.outputs.push(bus("send", 1));
    io.output_bindings.push(None);
    ws.set_io_layout(io).unwrap();
    let mut proc = prepare_workspace(&ws, 128);
    assert!(matches!(
        OfflineRenderer::bounce_processor_to_wav(&mut proc, &config, &[], &[], None, &path, None),
        Err(OfflineBounceError::InvalidConfig(_))
    ));
    assert_eq!(fs::read(&path).unwrap(), original);
}
