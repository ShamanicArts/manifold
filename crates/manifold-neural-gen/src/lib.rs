//! Pure-Rust, MIT-clean neural audio generation port, RIFF 24-bit WAV + `DFRM` codec,
//! process-wide shared worker, verified model store, and lock-free RT `manifold/neural-sampler`.

#[cfg(not(target_arch = "wasm32"))]
pub mod model_store;
pub mod port;
pub mod sampler;
pub mod wav_recipe;
#[cfg(not(target_arch = "wasm32"))]
pub mod worker;

#[cfg(not(target_arch = "wasm32"))]
pub use model_store::{ModelAssetStore, ModelSpec, StoreError, sha256_file};
pub use port::{
    GeneratedAudio, GenerationRequest, GeneratorError, NeuralAudioGenerator, ONSET_PREROLL_FRAMES,
    ONSET_THRESHOLD, detect_onset_frame,
};
pub use sampler::{
    AudioTake, CMD_CLEAR_TAKES, CMD_RELOAD_NOW, CMD_SET_OFFLINE, LOOKAHEAD_TAKES, MAX_AUDIO_SLOTS,
    MAX_VOICES, NEURAL_SAMPLER_TYPE_ID, NeuralSamplerFactory, NeuralSamplerHandle,
    NeuralSamplerNode, PARAM_GAIN, PARAM_OFFLINE_WAIT, PARAM_RELOAD_EVERY_HIT, PARAM_TONE_AIR_DB,
    PARAM_TONE_BASS_DB, PARAM_TUNE_SEMITONES, PARAM_VARIATION, PARAM_WIDTH, RESOURCE_SLOT_REQUEST,
    RESOURCE_SLOT_STATE, RESOURCE_SLOT_WAV, neural_sampler_spec,
};
pub use wav_recipe::{
    DFRM_FOURCC, MAX_RECIPE_BYTES, MAX_RIFF_CHUNKS, MAX_WAV_BYTES, WavError,
    compute_pre_tag_wav_sha256, decode_wav_with_recipe, encode_wav_24bit,
    encode_wav_24bit_with_digest, quantize_pcm24, quantize_sample_24bit,
};
#[cfg(not(target_arch = "wasm32"))]
pub use worker::{DEFAULT_IDLE_UNLOAD_TIMEOUT, JobHandle, SharedGenWorker};

#[cfg(test)]
mod tests {
    use super::*;
    use manifold_node::{
        CustomNode, CustomNodeConfig, CustomProcessCtx, EventKind, MAX_CUSTOM_PORTS, SignalKind,
        resource,
    };
    use std::collections::{BTreeMap, HashSet};
    use std::fs;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::time::{Duration, Instant};

    struct MockGenerator {
        name: &'static str,
        unloads: Arc<AtomicUsize>,
        cpu_fallbacks: Arc<AtomicUsize>,
        calls: Arc<AtomicUsize>,
        on_cpu: AtomicBool,
        mode: MockMode,
    }

    #[derive(Clone, Copy)]
    enum MockMode {
        Normal,
        UnsupportedThenCpu,
        AlwaysInvalidRequest,
    }

    impl MockGenerator {
        fn new(mode: MockMode) -> Self {
            Self {
                name: "mock-gen",
                unloads: Arc::new(AtomicUsize::new(0)),
                cpu_fallbacks: Arc::new(AtomicUsize::new(0)),
                calls: Arc::new(AtomicUsize::new(0)),
                on_cpu: AtomicBool::new(false),
                mode,
            }
        }
    }

    impl NeuralAudioGenerator for MockGenerator {
        fn backend_name(&self) -> &str {
            self.name
        }

        fn generate(
            &self,
            req: &GenerationRequest,
            cancel: &AtomicBool,
        ) -> Result<GeneratedAudio, GeneratorError> {
            self.calls.fetch_add(1, Ordering::AcqRel);
            if cancel.load(Ordering::Acquire) {
                return Err(GeneratorError::Cancelled);
            }
            match self.mode {
                MockMode::UnsupportedThenCpu if !self.on_cpu.load(Ordering::Acquire) => {
                    return Err(GeneratorError::UnsupportedOp("vulkan op missing".into()));
                }
                MockMode::AlwaysInvalidRequest => {
                    return Err(GeneratorError::InvalidRequest("bad prompt".into()));
                }
                _ => {}
            }
            let frames = 256usize;
            let mut samples = Vec::with_capacity(frames * 2);
            let freq = 220.0 + f64::from(req.seed % 1000);
            for i in 0..frames {
                let phase = (i as f64 / 44_100.0) * freq * std::f64::consts::TAU;
                let raw_l = (phase.sin() * 0.6) as f32;
                let raw_r = (phase.cos() * 0.5) as f32;
                samples.push(quantize_sample_24bit(raw_l));
                samples.push(quantize_sample_24bit(raw_r));
            }
            let recipe = format!(
                r#"{{"instrument":"{}","seed":{},"prompt":"{}"}}"#,
                req.instrument, req.seed, req.prompt
            );
            GeneratedAudio::from_interleaved(44_100, 2, samples, recipe, req.controls.clone())
                .map_err(|e| GeneratorError::Backend(e.to_string()))
        }

        fn unload_weights(&self) {
            self.unloads.fetch_add(1, Ordering::AcqRel);
        }

        fn fallback_to_cpu(&self) -> bool {
            self.cpu_fallbacks.fetch_add(1, Ordering::AcqRel);
            !self.on_cpu.swap(true, Ordering::AcqRel)
        }
    }

    fn process_block(node: &mut NeuralSamplerNode, frames: usize) -> (Vec<f32>, Vec<f32>) {
        let mut left = vec![0.0_f32; frames];
        let mut right = vec![0.0_f32; frames];
        let mut extra = Vec::new();
        let in_signals = [SignalKind::Midi; MAX_CUSTOM_PORTS];
        let out_signals = [SignalKind::Audio; MAX_CUSTOM_PORTS];
        let in_l: [&[f32]; MAX_CUSTOM_PORTS] = [&[]; MAX_CUSTOM_PORTS];
        let in_r: [&[f32]; MAX_CUSTOM_PORTS] = [&[]; MAX_CUSTOM_PORTS];
        let mut ctx = CustomProcessCtx::new(
            frames,
            44_100.0,
            frames,
            1,
            in_signals,
            in_l,
            in_r,
            1,
            out_signals,
            &mut left,
            &mut right,
            &mut extra,
        );
        node.process(&mut ctx);
        (left, right)
    }

    #[test]
    fn dfrm_wav_round_trip_odd_even_sha_invariance_and_rejections() {
        // Odd mono sample count (3 samples => 9 PCM bytes, odd!) and odd + even JSON lengths.
        let mono_samples: Vec<f32> = [0.0_f32, 0.25, -0.75]
            .into_iter()
            .map(quantize_sample_24bit)
            .collect();
        let even_json = r#"{"seed":12}"#.to_string(); // 11 bytes? Wait: check len
        assert_eq!(even_json.len(), 11); // odd!
        let true_even_json = r#"{"seed":123}"#.to_string();
        assert_eq!(true_even_json.len(), 12); // even!

        let base_no_tag =
            GeneratedAudio::from_interleaved(44_100, 1, mono_samples.clone(), "", BTreeMap::new())
                .unwrap();
        let (wav_untagged, digest_untagged) =
            encode_wav_24bit_with_digest(&base_no_tag, None).unwrap();
        assert_eq!(digest_untagged, base_no_tag.audio_sha256);

        for recipe in [&even_json, &true_even_json] {
            let audio = GeneratedAudio::from_interleaved(
                44_100,
                1,
                mono_samples.clone(),
                recipe.clone(),
                BTreeMap::new(),
            )
            .unwrap();
            let (wav_tagged, digest_tagged) =
                encode_wav_24bit_with_digest(&audio, Some(DFRM_FOURCC)).unwrap();
            // Pre-tag SHA-256 MUST be identical regardless of DFRM chunk presence or parity.
            assert_eq!(digest_tagged, digest_untagged);
            assert_ne!(wav_tagged.len(), wav_untagged.len());

            let (decoded, decoded_recipe) =
                decode_wav_with_recipe(&wav_tagged, DFRM_FOURCC).unwrap();
            assert_eq!(decoded_recipe.as_deref(), Some(recipe.as_str()));
            assert_eq!(decoded.audio_sha256, digest_untagged);
            assert_eq!(decoded.sample_rate, 44_100);
            assert_eq!(decoded.channels, 1);
            assert_eq!(&*decoded.samples, &mono_samples[..]);
        }

        // Reject > 64 KiB recipe chunk on encode AND decode.
        let huge_recipe = format!(r#"{{"pad":"{}"}}"#, "a".repeat(MAX_RECIPE_BYTES));
        let mut huge_audio = base_no_tag.clone();
        huge_audio.recipe_json = huge_recipe;
        assert!(matches!(
            encode_wav_24bit(&huge_audio, Some(DFRM_FOURCC)),
            Err(WavError::RecipeTooLarge { .. })
        ));

        // Craft a RIFF buffer with a >64 KiB DFRM chunk directly to test decode rejection.
        let mut oversized_dfrm = wav_untagged.clone();
        if (oversized_dfrm.len() & 1) == 1 {
            oversized_dfrm.push(0);
        }
        let oversized_len = (MAX_RECIPE_BYTES + 1) as u32;
        oversized_dfrm.extend_from_slice(&DFRM_FOURCC);
        oversized_dfrm.extend_from_slice(&oversized_len.to_le_bytes());
        oversized_dfrm.resize(oversized_dfrm.len() + oversized_len as usize + 1, b'x');
        let riff_sz = (oversized_dfrm.len() - 8) as u32;
        oversized_dfrm[4..8].copy_from_slice(&riff_sz.to_le_bytes());
        assert!(matches!(
            decode_wav_with_recipe(&oversized_dfrm, DFRM_FOURCC),
            Err(WavError::RecipeTooLarge { .. })
        ));

        // Craft a RIFF buffer with >256 unknown chunks to verify chunk walk limit.
        let mut many_chunks = wav_untagged.clone();
        if (many_chunks.len() & 1) == 1 {
            many_chunks.push(0);
        }
        for _ in 0..(MAX_RIFF_CHUNKS + 2) {
            many_chunks.extend_from_slice(b"JUNK");
            many_chunks.extend_from_slice(&0u32.to_le_bytes());
        }
        let many_riff = (many_chunks.len() - 8) as u32;
        many_chunks[4..8].copy_from_slice(&many_riff.to_le_bytes());
        assert!(matches!(
            decode_wav_with_recipe(&many_chunks, DFRM_FOURCC),
            Err(WavError::TooManyChunks { .. })
        ));

        // Reject malformed RIFF.
        assert!(matches!(
            decode_wav_with_recipe(b"NOT_A_WAV", DFRM_FOURCC),
            Err(WavError::MalformedRiff(_))
        ));
    }

    #[test]
    fn onset_detection_preserves_eight_preroll_samples() {
        let mut samples = vec![0.0_f32; 64];
        samples[20] = 0.005; // below 0.008 threshold
        samples[30] = 0.02; // first above 0.008
        assert_eq!(detect_onset_frame(&samples, 1), 22);

        let mut early = vec![0.0_f32; 16];
        early[3] = -0.1;
        assert_eq!(detect_onset_frame(&early, 1), 0);
    }

    #[test]
    fn shared_worker_idle_unload_and_unsupported_op_only_cpu_fallback() {
        // 1. Idle weight unload (50 ms timeout in test) + process-wide Weak sharing.
        let generator = Arc::new(MockGenerator::new(MockMode::Normal));
        let key = format!("test-idle-unload-{}", std::process::id());
        let w1 =
            SharedGenWorker::acquire(key.clone(), generator.clone(), Duration::from_millis(50));
        let w2 = SharedGenWorker::acquire(key, generator.clone(), Duration::from_millis(50));
        assert!(Arc::ptr_eq(&w1, &w2));

        let res = w1.submit(1, GenerationRequest::default()).wait().unwrap();
        assert_eq!(res.sample_rate, 44_100);

        let deadline = Instant::now() + Duration::from_secs(2);
        while generator.unloads.load(Ordering::Acquire) == 0 {
            assert!(
                Instant::now() < deadline,
                "timed out waiting for idle unload"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(generator.unloads.load(Ordering::Acquire) >= 1);
        drop(w2);
        drop(w1);

        // 2. UnsupportedOp retries ONCE on CPU via fallback_to_cpu().
        let gpu_gen = Arc::new(MockGenerator::new(MockMode::UnsupportedThenCpu));
        let worker_gpu = SharedGenWorker::new_isolated(gpu_gen.clone(), Duration::from_secs(60));
        let ok = worker_gpu
            .submit(1, GenerationRequest::default())
            .wait()
            .expect("should succeed after single CPU fallback");
        assert_eq!(ok.channels, 2);
        assert_eq!(gpu_gen.cpu_fallbacks.load(Ordering::Acquire), 1);
        assert_eq!(gpu_gen.calls.load(Ordering::Acquire), 2);
        drop(worker_gpu);

        // 3. InvalidRequest MUST NOT trigger CPU fallback!
        let bad_gen = Arc::new(MockGenerator::new(MockMode::AlwaysInvalidRequest));
        let worker_bad = SharedGenWorker::new_isolated(bad_gen.clone(), Duration::from_secs(60));
        let err = worker_bad
            .submit(1, GenerationRequest::default())
            .wait()
            .unwrap_err();
        assert!(matches!(err, GeneratorError::InvalidRequest(_)));
        assert_eq!(bad_gen.cpu_fallbacks.load(Ordering::Acquire), 0);
        assert_eq!(bad_gen.calls.load(Ordering::Acquire), 1);
    }

    #[test]
    fn model_free_opaque_state_round_trip_is_bit_exact() {
        let generator = Arc::new(MockGenerator::new(MockMode::Normal));
        let worker = SharedGenWorker::new_isolated(generator, Duration::from_secs(60));
        let factory = NeuralSamplerFactory::with_worker(worker);
        let (mut src_node, src_handle) = factory
            .prepare_with_handle(&CustomNodeConfig::new(), 44_100.0, 256)
            .unwrap();

        let job = src_handle
            .request_generate(GenerationRequest {
                instrument: "snare".into(),
                prompt: "crisp vintage snare".into(),
                seed: 4242,
                ..Default::default()
            })
            .unwrap();
        let generated = job.wait().unwrap();
        assert!(src_handle.publish_active(Arc::new(generated)));

        // Trigger source node and capture 256 frames.
        src_node.send_event(EventKind::NoteOn {
            channel: 0,
            note: 38,
            velocity: 127,
        });
        let (src_l, src_r) = process_block(&mut src_node, 256);
        assert!(src_l.iter().any(|&s| s.abs() > 0.01));

        // Export OPAQUE_STATE via manifold-node resource port.
        let (meta_len, data_len) = src_node
            .export_resource(0, resource::OPAQUE_STATE, 0, &mut [], &mut [])
            .unwrap();
        let mut meta = vec![0.0_f32; meta_len];
        let mut data = vec![0.0_f32; data_len];
        let (mw, dw) = src_node
            .export_resource(0, resource::OPAQUE_STATE, 0, &mut meta, &mut data)
            .unwrap();
        assert_eq!((mw, dw), (meta_len, data_len));

        // Construct a brand-new node with NO NeuralAudioGenerator backend at all!
        let model_free_factory = NeuralSamplerFactory::model_free();
        let (mut dst_node, dst_handle) = model_free_factory
            .prepare_with_handle(&CustomNodeConfig::new(), 44_100.0, 256)
            .unwrap();
        assert!(!dst_handle.has_backend());
        assert!(dst_node.receive_resource(0, resource::OPAQUE_STATE, &meta, &data));

        dst_node.send_event(EventKind::NoteOn {
            channel: 0,
            note: 38,
            velocity: 127,
        });
        let (dst_l, dst_r) = process_block(&mut dst_node, 256);
        assert_eq!(src_l, dst_l);
        assert_eq!(src_r, dst_r);
    }

    #[test]
    fn offline_bounce_produces_unique_takes_beyond_lookahead_ring() {
        let generator = Arc::new(MockGenerator::new(MockMode::Normal));
        let worker = SharedGenWorker::new_isolated(generator, Duration::from_secs(60));
        let factory = NeuralSamplerFactory::with_worker(worker);
        let (mut node, handle) = factory
            .prepare_with_handle(&CustomNodeConfig::new(), 44_100.0, 64)
            .unwrap();

        assert!(node.set_parameter(PARAM_RELOAD_EVERY_HIT, 1.0));
        assert!(node.set_parameter(PARAM_OFFLINE_WAIT, 1.0));
        assert!(node.apply_command(CMD_SET_OFFLINE, &[1.0]));
        assert!(node.is_offline());

        handle.enable_lookahead_refill(GenerationRequest {
            instrument: "hat".into(),
            seed: 777,
            ..Default::default()
        });

        let mut seen_takes = HashSet::new();
        for _ in 0..12 {
            node.send_event(EventKind::NoteOn {
                channel: 0,
                note: 42,
                velocity: 120,
            });
            let (l, _) = process_block(&mut node, 64);
            assert!(l.iter().any(|&s| s.abs() > 0.001));
            let take_id = node.last_played_take_id().expect("voice triggered");
            assert!(
                seen_takes.insert(take_id),
                "offline bounce reused take_id {take_id} across 12 strikes"
            );
        }
        assert_eq!(seen_takes.len(), 12);
    }

    #[test]
    fn model_asset_store_verifies_sha256_and_rejects_corrupt_downloads() {
        let tmp_root = std::env::temp_dir().join(format!(
            "manifold-model-store-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let cache_dir = tmp_root.join("cache");
        let dl_dir = tmp_root.join("downloads");
        fs::create_dir_all(&dl_dir).unwrap();

        let payload = b"synthetic-gguf-weights-payload-for-verification";
        let good_tmp = dl_dir.join("good.part");
        fs::write(&good_tmp, payload).unwrap();
        let (good_len, good_sha) = sha256_file(&good_tmp).unwrap();

        let spec = ModelSpec {
            filename: "test-model-v1.gguf".into(),
            url: "https://example.invalid/test-model-v1.gguf".into(),
            expected_bytes: good_len,
            expected_sha256: good_sha,
        };
        let store = ModelAssetStore::new(&cache_dir);
        assert_eq!(store.verify_cached(&spec).unwrap(), None);

        // Corrupt download with wrong content (same length) must be rejected AND removed!
        let corrupt_tmp = dl_dir.join("corrupt.part");
        let mut corrupt_bytes = payload.to_vec();
        corrupt_bytes[0] ^= 0xFF;
        fs::write(&corrupt_tmp, &corrupt_bytes).unwrap();
        assert!(matches!(
            store.commit_verified_file(&spec, &corrupt_tmp),
            Err(StoreError::Sha256Mismatch { .. })
        ));
        assert!(!corrupt_tmp.exists(), "corrupt temp file must be removed");
        assert_eq!(store.verify_cached(&spec).unwrap(), None);

        // Truncated download must be rejected with SizeMismatch AND removed.
        let short_tmp = dl_dir.join("short.part");
        fs::write(&short_tmp, &payload[..10]).unwrap();
        assert!(matches!(
            store.commit_verified_file(&spec, &short_tmp),
            Err(StoreError::SizeMismatch { .. })
        ));
        assert!(!short_tmp.exists());

        // Valid download commits atomically and verifies cleanly.
        let committed = store.commit_verified_file(&spec, &good_tmp).unwrap();
        assert!(committed.is_file());
        assert_eq!(store.verify_cached(&spec).unwrap(), Some(committed.clone()));

        // Tampering with cached file is caught by verify_cached.
        fs::write(&committed, &corrupt_bytes).unwrap();
        assert!(matches!(
            store.verify_cached(&spec),
            Err(StoreError::Sha256Mismatch { .. })
        ));

        let _ = fs::remove_dir_all(&tmp_root);
    }

    #[test]
    fn shared_worker_coalesces_superseded_pending_jobs_for_same_instance() {
        struct GateGenerator {
            release: Arc<AtomicBool>,
        }
        impl NeuralAudioGenerator for GateGenerator {
            fn backend_name(&self) -> &str {
                "gate"
            }
            fn generate(
                &self,
                req: &GenerationRequest,
                cancel: &AtomicBool,
            ) -> Result<GeneratedAudio, GeneratorError> {
                while !self.release.load(Ordering::Acquire) {
                    if cancel.load(Ordering::Acquire) {
                        return Err(GeneratorError::Cancelled);
                    }
                    std::thread::sleep(Duration::from_millis(2));
                }
                if cancel.load(Ordering::Acquire) {
                    return Err(GeneratorError::Cancelled);
                }
                let samples = vec![quantize_sample_24bit(0.5); 64];
                GeneratedAudio::from_interleaved(
                    44_100,
                    1,
                    samples,
                    format!(r#"{{"seed":{}}}"#, req.seed),
                    BTreeMap::new(),
                )
                .map_err(|e| GeneratorError::Backend(e.to_string()))
            }
        }

        let release = Arc::new(AtomicBool::new(false));
        let worker = SharedGenWorker::new_isolated(
            Arc::new(GateGenerator {
                release: Arc::clone(&release),
            }),
            Duration::from_secs(60),
        );
        // Blocker job on instance 1 keeps the worker thread occupied while we queue 2 jobs on instance 2.
        let blocker = worker.submit(
            1,
            GenerationRequest {
                seed: 1,
                ..Default::default()
            },
        );
        std::thread::sleep(Duration::from_millis(15));
        let obsolete = worker.submit(
            2,
            GenerationRequest {
                seed: 10,
                ..Default::default()
            },
        );
        let latest = worker.submit(
            2,
            GenerationRequest {
                seed: 20,
                ..Default::default()
            },
        );
        assert!(obsolete.is_cancelled());
        assert_eq!(obsolete.wait(), Err(GeneratorError::Cancelled));

        release.store(true, Ordering::Release);
        let _ = blocker.wait().unwrap();
        let done = latest.wait().unwrap();
        assert_eq!(done.recipe_json, r#"{"seed":20}"#);
    }

    #[test]
    fn decode_wav_supports_16bit_pcm_32bit_float_and_skips_unknown_chunks() {
        // Build a 16-bit PCM WAV with an odd-length unknown chunk + DFRM chunk.
        let mut wav16 = Vec::new();
        wav16.extend_from_slice(b"RIFF");
        wav16.extend_from_slice(&0u32.to_le_bytes()); // patched below
        wav16.extend_from_slice(b"WAVE");
        wav16.extend_from_slice(b"JUNK");
        wav16.extend_from_slice(&3u32.to_le_bytes());
        wav16.extend_from_slice(&[1, 2, 3, 0]); // 3 bytes + 1 pad
        wav16.extend_from_slice(b"fmt ");
        wav16.extend_from_slice(&16u32.to_le_bytes());
        wav16.extend_from_slice(&1u16.to_le_bytes()); // PCM
        wav16.extend_from_slice(&1u16.to_le_bytes()); // mono
        wav16.extend_from_slice(&44_100u32.to_le_bytes());
        wav16.extend_from_slice(&(44_100u32 * 2).to_le_bytes());
        wav16.extend_from_slice(&2u16.to_le_bytes());
        wav16.extend_from_slice(&16u16.to_le_bytes());
        wav16.extend_from_slice(b"data");
        wav16.extend_from_slice(&4u32.to_le_bytes());
        wav16.extend_from_slice(&16_384i16.to_le_bytes());
        wav16.extend_from_slice(&(-16_384i16).to_le_bytes());
        let recipe = br#"{"bit":16}"#;
        wav16.extend_from_slice(&DFRM_FOURCC);
        wav16.extend_from_slice(&(recipe.len() as u32).to_le_bytes());
        wav16.extend_from_slice(recipe);
        let sz16 = (wav16.len() - 8) as u32;
        wav16[4..8].copy_from_slice(&sz16.to_le_bytes());

        let (a16, r16) = decode_wav_with_recipe(&wav16, DFRM_FOURCC).unwrap();
        assert_eq!(r16.as_deref(), Some(r#"{"bit":16}"#));
        assert_eq!(a16.samples.len(), 2);
        assert!((a16.samples[0] - 0.5).abs() < 1e-4);
        assert!((a16.samples[1] + 0.5).abs() < 1e-4);
        assert_eq!(a16.audio_sha256.len(), 64);

        // Build a 32-bit IEEE float stereo WAV.
        let mut wav32 = Vec::new();
        wav32.extend_from_slice(b"RIFF");
        wav32.extend_from_slice(&0u32.to_le_bytes());
        wav32.extend_from_slice(b"WAVE");
        wav32.extend_from_slice(b"fmt ");
        wav32.extend_from_slice(&16u32.to_le_bytes());
        wav32.extend_from_slice(&3u16.to_le_bytes()); // IEEE float
        wav32.extend_from_slice(&2u16.to_le_bytes()); // stereo
        wav32.extend_from_slice(&48_000u32.to_le_bytes());
        wav32.extend_from_slice(&(48_000u32 * 8).to_le_bytes());
        wav32.extend_from_slice(&8u16.to_le_bytes());
        wav32.extend_from_slice(&32u16.to_le_bytes());
        wav32.extend_from_slice(b"data");
        wav32.extend_from_slice(&8u32.to_le_bytes());
        wav32.extend_from_slice(&0.25_f32.to_le_bytes());
        wav32.extend_from_slice(&(-0.75_f32).to_le_bytes());
        let sz32 = (wav32.len() - 8) as u32;
        wav32[4..8].copy_from_slice(&sz32.to_le_bytes());

        let (a32, r32) = decode_wav_with_recipe(&wav32, DFRM_FOURCC).unwrap();
        assert_eq!(r32, None);
        assert_eq!(a32.sample_rate, 48_000);
        assert_eq!(a32.channels, 2);
        assert_eq!(&*a32.samples, &[0.25_f32, -0.75_f32]);
    }

    #[test]
    fn resource_slot_1_request_submit_and_slot_2_wav_round_trip() {
        let generator = Arc::new(MockGenerator::new(MockMode::Normal));
        let worker = SharedGenWorker::acquire(
            "slot1-slot2-roundtrip-test",
            generator,
            Duration::from_secs(30),
        );
        let factory = NeuralSamplerFactory::with_worker(worker);
        let (mut node, _handle) = factory
            .prepare_with_handle(&CustomNodeConfig::new(), 44_100.0, 256)
            .unwrap();

        let encode = |bytes: &[u8]| {
            let meta = resource::encode_opaque_meta(bytes.len());
            let mut data = vec![0.0_f32; resource::opaque_state_float_len(bytes.len())];
            resource::encode_opaque_bytes_at(bytes, 0, &mut data);
            (meta, data)
        };
        let export_bytes = |n: &NeuralSamplerNode, slot: u32| -> Vec<u8> {
            let (ml, dl) = n
                .export_resource(slot, resource::OPAQUE_STATE, 0, &mut [], &mut [])
                .expect("probe must succeed");
            let mut meta = vec![0.0_f32; ml];
            let mut data = vec![0.0_f32; dl];
            let _ = n
                .export_resource(slot, resource::OPAQUE_STATE, 0, &mut meta, &mut data)
                .expect("export must succeed");
            let mut out = Vec::new();
            assert!(resource::decode_opaque_bytes(&meta, &data, &mut out));
            out
        };

        // Submit partial GenerationRequest JSON on slot 1.
        let req_json = br#"{"instrument":"snare","prompt":"tight papery snare","seed":701}"#;
        let (req_meta, req_data) = encode(req_json);
        assert!(node.receive_resource(
            RESOURCE_SLOT_REQUEST,
            resource::OPAQUE_STATE,
            &req_meta,
            &req_data
        ));

        let deadline = Instant::now() + Duration::from_secs(2);
        while node.meter(4).unwrap_or(0.0) < 1.0 && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(node.meter(3), Some(2.0)); // ready
        let _ = process_block(&mut node, 128);

        // Export status JSON on slot 1 and raw 24-bit DFRM WAV on slot 2.
        let status_bytes = export_bytes(&node, RESOURCE_SLOT_REQUEST);
        let status: serde_json::Value = serde_json::from_slice(&status_bytes).unwrap();
        assert_eq!(status["hasBackend"], true);
        assert_eq!(status["backend"], "mock-gen");
        assert_eq!(status["status"], 2);
        assert_eq!(status["frames"], 256);
        assert_eq!(status["peaks"].as_array().unwrap().len(), 64);

        let wav_bytes = export_bytes(&node, RESOURCE_SLOT_WAV);
        assert!(wav_bytes.starts_with(b"RIFF"));

        // Import raw DFRM WAV directly into a model-free node on slot 2 and trigger audio.
        let mf_factory = NeuralSamplerFactory::model_free();
        let (mut mf_node, _) = mf_factory
            .prepare_with_handle(&CustomNodeConfig::new(), 44_100.0, 256)
            .unwrap();
        let (wm, wd) = encode(&wav_bytes);
        assert!(mf_node.receive_resource(RESOURCE_SLOT_WAV, resource::OPAQUE_STATE, &wm, &wd));
        mf_node.send_event(EventKind::NoteOn {
            channel: 0,
            note: 38,
            velocity: 120,
        });
        let (l, r) = process_block(&mut mf_node, 256);
        let peak = l.iter().chain(&r).fold(0.0_f32, |acc, &s| acc.max(s.abs()));
        assert!(
            peak > 0.2,
            "expected audible playback from slot-2 WAV, peak={peak}"
        );
    }
}
