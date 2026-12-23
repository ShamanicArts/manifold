//! Automated native DSP safety and parity validation for `manifold.package` v1 devices.
//!
//! Exercises a device package offline without touching any audio hardware:
//! 1. Strict v1 package parsing & native preparation against the supplied `NodeRegistry`
//! 2. Checked aggregate resource admission (`ResourceLedger` / `ResourceLimits`)
//! 3. Silence floor & DC offset check
//! 4. Impulse (effect) or MIDI note (instrument) excitation + finite/peak bounds +
//!    bit-exact native-vs-offline PCM SHA-256 parity
//! 5. Extreme-value sweep (every declared endpoint at min & max + hot input / dense MIDI + Panic)
//!
//! Both passing reports and failures carry `engineVersion` and `fixtureSha256` so
//! downstream automation can retain results and failures by revision.

use std::sync::Arc;

use manifold_core::custom_node::NodeRegistry;
use manifold_core::events::{EventKind, TimedEvent};
use manifold_native::project::NativeProject;
use manifold_native::resource_budget::{ResourceCharge, ResourceLedger, ResourceLimits};
use serde_json::{Value, json};

use crate::deterministic_replay::sha256_hex;
use crate::native_host::{NativeScriptAudio, NativeScriptControl};
use crate::package::ProjectPackage;

/// Safety and resource ceilings applied by [`validate_device_package`].
#[derive(Clone, Debug)]
pub struct DspValidationConfig {
    pub sample_rate: f32,
    pub block_frames: usize,
    pub silence_frames: usize,
    pub excitation_frames: usize,
    pub extreme_frames: usize,
    pub max_silence_peak: f32,
    pub min_excitation_peak: f32,
    pub max_excitation_peak: f32,
    pub max_extreme_peak: f32,
    pub resource_limits: ResourceLimits,
}

impl Default for DspValidationConfig {
    fn default() -> Self {
        Self {
            sample_rate: 48_000.0,
            block_frames: 128,
            silence_frames: 4_096,
            excitation_frames: 24_000,
            extreme_frames: 8_192,
            max_silence_peak: 1e-5,
            min_excitation_peak: 1e-4,
            max_excitation_peak: 4.0,
            max_extreme_peak: 16.0,
            resource_limits: ResourceLimits::with_total_bytes(64 * 1024 * 1024)
                .max_voices(32)
                .max_graph_buffer_bytes(8 * 1024 * 1024)
                .max_pdc_aligner_bytes(4 * 1024 * 1024)
                .max_event_and_scratch_bytes(4 * 1024 * 1024)
                .max_script_heap_bytes(16 * 1024 * 1024),
        }
    }
}

/// Measured report produced when a device passes every automated DSP validation check.
#[derive(Clone, Debug)]
pub struct DspValidationReport {
    pub engine_version: String,
    pub fixture_sha256: String,
    pub package_id: String,
    pub package_version: String,
    pub device_kind: &'static str,
    pub input_channels: usize,
    pub output_channels: usize,
    pub control_count: usize,
    pub latency_samples: usize,
    pub tail_samples: Option<u32>,
    pub silence_peak: f32,
    pub silence_dc: f32,
    pub excitation_peak: f32,
    pub excitation_rms: f32,
    pub preset_peaks: Vec<(String, f32)>,
    pub extreme_min_peak: f32,
    pub extreme_max_peak: f32,
    pub native_pcm_sha256: String,
    pub repeat_pcm_sha256: String,
    pub offline_pcm_sha256: String,
    pub resource_charge: ResourceCharge,
    pub resource_total_bytes: usize,
}

impl DspValidationReport {
    pub fn to_json(&self) -> Value {
        let preset_json: Vec<Value> = self
            .preset_peaks
            .iter()
            .map(|(name, peak)| json!({ "name": name, "peak": peak }))
            .collect();
        json!({
            "passed": true,
            "engineVersion": self.engine_version,
            "fixtureSha256": self.fixture_sha256,
            "packageId": self.package_id,
            "packageVersion": self.package_version,
            "deviceKind": self.device_kind,
            "inputChannels": self.input_channels,
            "outputChannels": self.output_channels,
            "controlCount": self.control_count,
            "latencySamples": self.latency_samples,
            "tailSamples": self.tail_samples,
            "silence": {
                "peak": self.silence_peak,
                "dc": self.silence_dc,
            },
            "excitation": {
                "peak": self.excitation_peak,
                "rms": self.excitation_rms,
                "nativePcmSha256": self.native_pcm_sha256,
                "repeatPcmSha256": self.repeat_pcm_sha256,
                "offlinePcmSha256": self.offline_pcm_sha256,
                "resetDeterministic": self.native_pcm_sha256 == self.repeat_pcm_sha256,
                "parityMatch": self.native_pcm_sha256 == self.offline_pcm_sha256,
            },
            "presets": preset_json,
            "extreme": {
                "minSweepPeak": self.extreme_min_peak,
                "maxSweepPeak": self.extreme_max_peak,
            },
            "resources": {
                "totalBytes": self.resource_total_bytes,
                "voices": self.resource_charge.voices,
                "decodedResourcesBytes": self.resource_charge.decoded_resources_bytes,
                "graphBufferBytes": self.resource_charge.graph_buffer_bytes,
                "pdcAlignerBytes": self.resource_charge.pdc_aligner_bytes,
                "eventAndScratchBytes": self.resource_charge.event_and_scratch_bytes,
                "voiceStateBytesEstimated": self.resource_charge.voice_state_bytes,
                "scriptHeapBytesEstimated": self.resource_charge.script_heap_bytes,
            },
        })
    }
}

/// Structured, revision-tagged failure returned when any validation check refuses a device.
#[derive(Clone, Debug)]
pub struct DspValidationFailure {
    pub engine_version: String,
    pub fixture_sha256: String,
    pub package_id: Option<String>,
    pub stage: &'static str,
    pub reason: String,
}

impl DspValidationFailure {
    pub fn to_json(&self) -> Value {
        json!({
            "passed": false,
            "engineVersion": self.engine_version,
            "fixtureSha256": self.fixture_sha256,
            "packageId": self.package_id,
            "stage": self.stage,
            "reason": self.reason,
        })
    }
}

impl std::fmt::Display for DspValidationFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "validation failed at stage `{}` (engine {}, fixture {}): {}",
            self.stage, self.engine_version, self.fixture_sha256, self.reason
        )
    }
}

impl std::error::Error for DspValidationFailure {}

#[derive(Clone, Copy)]
struct StampedEvent {
    frame: usize,
    kind: EventKind,
}

#[derive(Clone, Copy)]
struct RenderShape {
    in_channels: usize,
    out_channels: usize,
    block_frames: usize,
    midi_node: Option<u64>,
}

fn pcm_sha256(interleaved: &[f32]) -> String {
    let mut bytes = Vec::with_capacity(interleaved.len() * 4);
    for &s in interleaved {
        let canonical = if s == 0.0 { 0.0f32 } else { s };
        bytes.extend_from_slice(&canonical.to_le_bytes());
    }
    sha256_hex(&bytes)
}

fn analyze_audio(samples: &[f32]) -> Result<(f32, f32, f32), usize> {
    let mut peak = 0.0f32;
    let mut sum = 0.0f64;
    let mut sum_sq = 0.0f64;
    for (idx, &s) in samples.iter().enumerate() {
        if !s.is_finite() {
            return Err(idx);
        }
        peak = peak.max(s.abs());
        sum += f64::from(s);
        sum_sq += f64::from(s) * f64::from(s);
    }
    let n = samples.len().max(1) as f64;
    let dc = (sum / n).abs() as f32;
    let rms = (sum_sq / n).sqrt() as f32;
    Ok((peak, rms, dc))
}

fn declared_voice_count(doc: &Value) -> usize {
    doc["signal"]["nodes"]
        .as_array()
        .map(|nodes| {
            nodes
                .iter()
                .map(|n| match n["type"].as_str() {
                    Some("voice-allocator") => n["config"]["voices"]
                        .as_u64()
                        .or_else(|| n["voices"].as_u64())
                        .or_else(|| n["a"].as_u64())
                        .unwrap_or(1) as usize,
                    Some("voice-synth") => 16,
                    _ => 0,
                })
                .sum()
        })
        .unwrap_or(0)
}

fn declared_presets(doc: &Value) -> Vec<(String, Vec<(String, f64)>)> {
    doc["presets"]
        .as_array()
        .map(|presets| {
            presets
                .iter()
                .filter_map(|p| {
                    let name = p["name"].as_str()?.to_owned();
                    let vals = p["values"]
                        .as_object()?
                        .iter()
                        .filter_map(|(k, v)| Some((k.clone(), v.as_f64()?)))
                        .collect();
                    Some((name, vals))
                })
                .collect()
        })
        .unwrap_or_default()
}

fn is_output_mute_control(path: &str, min: f64, default: f64) -> bool {
    if min != 0.0 || default <= 0.0 {
        return false;
    }
    let lower = path.to_ascii_lowercase();
    lower.contains("level")
        || lower.contains("gain")
        || lower.contains("volume")
        || lower.contains("output")
}

fn midi_input_node_id(doc: &Value) -> Option<u64> {
    doc["signal"]["nodes"].as_array().and_then(|nodes| {
        nodes
            .iter()
            .find(|n| n["type"] == "midi-input")
            .and_then(|n| n["id"].as_u64())
    })
}

fn declared_endpoints(doc: &Value) -> Vec<(String, f64, f64, f64)> {
    doc["endpoints"]
        .as_array()
        .map(|eps| {
            eps.iter()
                .filter_map(|ep| {
                    let path = ep["path"].as_str()?.to_owned();
                    let min = ep["min"].as_f64()?;
                    let max = ep["max"].as_f64()?;
                    let def = ep["default"].as_f64().unwrap_or(min);
                    Some((path, min, max, def))
                })
                .collect()
        })
        .unwrap_or_default()
}

fn apply_control_values(
    control: &mut NativeScriptControl,
    audio: &mut NativeScriptAudio,
    shape: RenderShape,
    assignments: &[(String, f64)],
) -> Result<(), String> {
    let in_zeros = vec![0.0f32; shape.in_channels * shape.block_frames];
    let mut out_scratch = vec![0.0f32; shape.out_channels * shape.block_frames];
    for (path, value) in assignments {
        control
            .begin_set_path(path, *value)
            .map_err(|e| format!("begin_set_path({path}, {value}): {e:?}"))?;
        audio
            .process_io_planar(
                &in_zeros,
                &mut out_scratch,
                shape.block_frames,
                shape.block_frames,
                &[],
            )
            .map_err(|e| format!("publish control {path}: {e:?}"))?;
        let _ = control
            .poll()
            .map_err(|e| format!("poll control {path}: {e:?}"))?;
    }
    audio.reset_processing();
    Ok(())
}

fn render_live(
    audio: &mut NativeScriptAudio,
    shape: RenderShape,
    input_planar_full: &[Vec<f32>],
    events: &[StampedEvent],
    total_frames: usize,
) -> Result<Vec<f32>, String> {
    let mut out = Vec::with_capacity(total_frames * shape.out_channels);
    let mut in_buf = vec![0.0f32; shape.in_channels * shape.block_frames];
    let mut out_buf = vec![0.0f32; shape.out_channels * shape.block_frames];
    let mut block_events = Vec::new();
    let mut frame = 0usize;
    while frame < total_frames {
        let chunk = shape.block_frames.min(total_frames - frame);
        in_buf.fill(0.0);
        out_buf.fill(0.0);
        for (ch, src) in input_planar_full.iter().enumerate().take(shape.in_channels) {
            let dst_off = ch * shape.block_frames;
            in_buf[dst_off..dst_off + chunk].copy_from_slice(&src[frame..frame + chunk]);
        }
        block_events.clear();
        if let Some(node) = shape.midi_node {
            for ev in events {
                if ev.frame >= frame && ev.frame < frame + chunk {
                    block_events.push(TimedEvent {
                        offset: ev.frame - frame,
                        node,
                        kind: ev.kind,
                    });
                }
            }
        }
        audio
            .process_io_planar(
                &in_buf,
                &mut out_buf,
                shape.block_frames,
                chunk,
                &block_events,
            )
            .map_err(|e| format!("process_io_planar failed at frame {frame}: {e:?}"))?;
        for i in 0..chunk {
            for ch in 0..shape.out_channels {
                out.push(out_buf[ch * shape.block_frames + i]);
            }
        }
        frame += chunk;
    }
    Ok(out)
}

fn render_offline(
    state_bytes: &[u8],
    registry: &Arc<NodeRegistry>,
    sample_rate: f32,
    shape: RenderShape,
    input_planar_full: &[Vec<f32>],
    events: &[StampedEvent],
    total_frames: usize,
) -> Result<Vec<f32>, String> {
    let mut processor = NativeProject::parse_with_registry(state_bytes, registry)
        .map_err(|e| format!("offline parse failed: {e:?}"))?
        .prepare_with_registry(sample_rate, shape.block_frames, registry)
        .map_err(|e| format!("offline prepare failed: {e:?}"))?;
    let mut out = Vec::with_capacity(total_frames * shape.out_channels);
    let mut in_buf = vec![0.0f32; shape.in_channels * shape.block_frames];
    let mut out_buf = vec![0.0f32; shape.out_channels * shape.block_frames];
    let mut block_events = Vec::new();
    let mut frame = 0usize;
    while frame < total_frames {
        let chunk = shape.block_frames.min(total_frames - frame);
        in_buf.fill(0.0);
        out_buf.fill(0.0);
        for (ch, src) in input_planar_full.iter().enumerate().take(shape.in_channels) {
            let dst_off = ch * shape.block_frames;
            in_buf[dst_off..dst_off + chunk].copy_from_slice(&src[frame..frame + chunk]);
        }
        block_events.clear();
        if let Some(node) = shape.midi_node {
            for ev in events {
                if ev.frame >= frame && ev.frame < frame + chunk {
                    block_events.push(TimedEvent {
                        offset: ev.frame - frame,
                        node,
                        kind: ev.kind,
                    });
                }
            }
        }
        processor
            .process_io_planar(
                &in_buf,
                &mut out_buf,
                shape.block_frames,
                chunk,
                &block_events,
            )
            .map_err(|e| format!("offline process_io_planar failed at frame {frame}: {e:?}"))?;
        for i in 0..chunk {
            for ch in 0..shape.out_channels {
                out.push(out_buf[ch * shape.block_frames + i]);
            }
        }
        frame += chunk;
    }
    Ok(out)
}

/// Validate a portable `manifold.package` v1 document offline across resource
/// ceilings, silence, excitation, extreme parameter/input sweeps, and native vs
/// offline PCM parity.
pub fn validate_device_package(
    package_bytes: &[u8],
    registry: &Arc<NodeRegistry>,
    config: &DspValidationConfig,
) -> Result<DspValidationReport, DspValidationFailure> {
    let engine_version = env!("CARGO_PKG_VERSION").to_owned();
    let fixture_sha256 = sha256_hex(package_bytes);
    let fail =
        |package_id: Option<String>, stage: &'static str, reason: String| DspValidationFailure {
            engine_version: engine_version.clone(),
            fixture_sha256: fixture_sha256.clone(),
            package_id,
            stage,
            reason,
        };

    // 1. Parse and prepare
    let package = ProjectPackage::parse_with_registry(package_bytes, registry)
        .map_err(|e| fail(None, "parse", format!("{e:?}")))?;
    let pkg_id = Some(package.id.clone());
    let doc: Value = serde_json::from_slice(package.state())
        .map_err(|e| fail(pkg_id.clone(), "parse", format!("invalid state json: {e}")))?;

    let (mut control, mut audio) = package
        .prepare_native(config.sample_rate, config.block_frames)
        .map_err(|e| fail(pkg_id.clone(), "prepare", format!("{e:?}")))?;

    let io = audio.io_layout().cloned().ok_or_else(|| {
        fail(
            pkg_id.clone(),
            "layout",
            "device package must declare an explicit IO layout".into(),
        )
    })?;
    let in_channels: usize = io.inputs.iter().map(|b| b.channels).sum();
    let out_channels: usize = io.outputs.iter().map(|b| b.channels).sum();
    if out_channels == 0 {
        return Err(fail(
            pkg_id.clone(),
            "layout",
            "device declares zero audio output channels".into(),
        ));
    }
    let midi_node = midi_input_node_id(&doc);
    let device_kind = match (in_channels > 0, midi_node.is_some()) {
        (false, true) => "instrument",
        (true, true) => "hybrid",
        (true, false) => "effect",
        (false, false) => "generator",
    };
    let shape = RenderShape {
        in_channels,
        out_channels,
        block_frames: config.block_frames,
        midi_node,
    };

    // 2. Checked aggregate resource admission (exact compiled buffer/PDC/asset
    //    footprints plus conservative estimates for voice state & script heap).
    let voices = declared_voice_count(&doc);
    let voice_state_bytes = voices.saturating_mul(65_536);
    let script_heap_bytes = package.bundle.len().saturating_mul(8);
    let charge = audio.resource_charge(voices, voice_state_bytes, script_heap_bytes);
    let mut ledger = ResourceLedger::new(config.resource_limits, config.resource_limits);
    ledger
        .admit(1, charge)
        .map_err(|e| fail(pkg_id.clone(), "resource_budget", format!("{e:?}")))?;
    let resource_total_bytes = charge
        .checked_total_bytes()
        .map_err(|e| fail(pkg_id.clone(), "resource_budget", format!("{e:?}")))?;

    let latency_samples = audio.latency_samples();
    let tail_samples = audio.tail_samples();
    let endpoints = declared_endpoints(&doc);

    // 3. Silence check
    let silent_in: Vec<Vec<f32>> = (0..in_channels)
        .map(|_| vec![0.0f32; config.silence_frames])
        .collect();
    let silence_pcm = render_live(&mut audio, shape, &silent_in, &[], config.silence_frames)
        .map_err(|e| fail(pkg_id.clone(), "silence", e))?;
    let (silence_peak, _, silence_dc) = analyze_audio(&silence_pcm).map_err(|idx| {
        fail(
            pkg_id.clone(),
            "silence",
            format!("non-finite sample at index {idx} on silent input"),
        )
    })?;
    if silence_peak > config.max_silence_peak || silence_dc > config.max_silence_peak {
        return Err(fail(
            pkg_id.clone(),
            "silence",
            format!(
                "silence ceiling exceeded: peak={silence_peak:.6} dc={silence_dc:.6} > {}",
                config.max_silence_peak
            ),
        ));
    }

    // 4. Excitation (audio impulse whenever audio inputs exist + MIDI note whenever
    //    a midi-input exists) + reset determinism + native vs offline parity.
    audio.reset_processing();
    let exc_events = if midi_node.is_some() {
        vec![
            StampedEvent {
                frame: 0,
                kind: EventKind::NoteOn {
                    channel: 0,
                    note: 60,
                    velocity: 100,
                },
            },
            StampedEvent {
                frame: (config.excitation_frames / 2).max(1),
                kind: EventKind::NoteOff {
                    channel: 0,
                    note: 60,
                },
            },
        ]
    } else {
        Vec::new()
    };
    let exc_in = if in_channels > 0 {
        let mut buses: Vec<Vec<f32>> = (0..in_channels)
            .map(|_| vec![0.0f32; config.excitation_frames])
            .collect();
        for ch in &mut buses {
            if !ch.is_empty() {
                ch[0] = 1.0;
            }
        }
        buses
    } else {
        Vec::new()
    };
    let native_pcm = render_live(
        &mut audio,
        shape,
        &exc_in,
        &exc_events,
        config.excitation_frames,
    )
    .map_err(|e| fail(pkg_id.clone(), "excitation", e))?;
    let (excitation_peak, excitation_rms, _) = analyze_audio(&native_pcm).map_err(|idx| {
        fail(
            pkg_id.clone(),
            "excitation",
            format!("non-finite sample at index {idx} during excitation"),
        )
    })?;
    if excitation_peak < config.min_excitation_peak {
        return Err(fail(
            pkg_id.clone(),
            "excitation",
            format!(
                "excitation output too quiet: peak={excitation_peak:.6} < {}",
                config.min_excitation_peak
            ),
        ));
    }
    if excitation_peak > config.max_excitation_peak {
        return Err(fail(
            pkg_id.clone(),
            "excitation",
            format!(
                "excitation peak exceeded ceiling: peak={excitation_peak:.4} > {}",
                config.max_excitation_peak
            ),
        ));
    }

    // 4b. Seek/reset determinism: reset_processing() must reproduce native excitation bit-for-bit.
    audio.reset_processing();
    let repeat_pcm = render_live(
        &mut audio,
        shape,
        &exc_in,
        &exc_events,
        config.excitation_frames,
    )
    .map_err(|e| fail(pkg_id.clone(), "reset_determinism", e))?;
    let native_pcm_sha256 = pcm_sha256(&native_pcm);
    let repeat_pcm_sha256 = pcm_sha256(&repeat_pcm);
    if native_pcm_sha256 != repeat_pcm_sha256 {
        return Err(fail(
            pkg_id.clone(),
            "reset_determinism",
            format!(
                "reset replay diverged: initial={native_pcm_sha256} repeat={repeat_pcm_sha256}"
            ),
        ));
    }

    let offline_pcm = render_offline(
        package.state(),
        registry,
        config.sample_rate,
        shape,
        &exc_in,
        &exc_events,
        config.excitation_frames,
    )
    .map_err(|e| fail(pkg_id.clone(), "offline_parity", e))?;
    let offline_pcm_sha256 = pcm_sha256(&offline_pcm);
    if native_pcm_sha256 != offline_pcm_sha256 {
        return Err(fail(
            pkg_id.clone(),
            "offline_parity",
            format!(
                "native/offline digest mismatch: native={native_pcm_sha256} offline={offline_pcm_sha256}"
            ),
        ));
    }

    // 4c. Sweep every authored preset in `state.presets` for finite, bounded output.
    let mut preset_peaks = Vec::new();
    for (preset_name, assignments) in declared_presets(&doc) {
        apply_control_values(&mut control, &mut audio, shape, &assignments).map_err(|e| {
            fail(
                pkg_id.clone(),
                "presets",
                format!("preset `{preset_name}`: {e}"),
            )
        })?;
        let pcm = render_live(
            &mut audio,
            shape,
            &exc_in,
            &exc_events,
            config.excitation_frames,
        )
        .map_err(|e| {
            fail(
                pkg_id.clone(),
                "presets",
                format!("preset `{preset_name}`: {e}"),
            )
        })?;
        let (peak, _, _) = analyze_audio(&pcm).map_err(|idx| {
            fail(
                pkg_id.clone(),
                "presets",
                format!("non-finite sample at index {idx} in preset `{preset_name}`"),
            )
        })?;
        if peak > config.max_excitation_peak {
            return Err(fail(
                pkg_id.clone(),
                "presets",
                format!(
                    "preset `{preset_name}` peak exceeded ceiling: peak={peak:.4} > {}",
                    config.max_excitation_peak
                ),
            ));
        }
        preset_peaks.push((preset_name, peak));
    }

    // 5. Extreme-value sweep: push all endpoints to min (keeping output-level
    //    controls at their non-zero default so internal blowups aren't masked by
    //    `* 0.0`), then all to max under hot audio + dense MIDI/Panic stress.
    let extreme_events = if midi_node.is_some() {
        vec![
            StampedEvent {
                frame: 0,
                kind: EventKind::ControlChange {
                    channel: 0,
                    controller: 64,
                    value: 127,
                },
            },
            StampedEvent {
                frame: 0,
                kind: EventKind::NoteOn {
                    channel: 0,
                    note: 36,
                    velocity: 127,
                },
            },
            StampedEvent {
                frame: 0,
                kind: EventKind::NoteOn {
                    channel: 0,
                    note: 60,
                    velocity: 127,
                },
            },
            StampedEvent {
                frame: 0,
                kind: EventKind::NoteOn {
                    channel: 0,
                    note: 72,
                    velocity: 127,
                },
            },
            StampedEvent {
                frame: 0,
                kind: EventKind::NoteOn {
                    channel: 0,
                    note: 84,
                    velocity: 127,
                },
            },
            StampedEvent {
                frame: 256,
                kind: EventKind::PitchBend {
                    channel: 0,
                    value: 16_383,
                },
            },
            StampedEvent {
                frame: 256,
                kind: EventKind::ControlChange {
                    channel: 0,
                    controller: 74,
                    value: 127,
                },
            },
            StampedEvent {
                frame: (config.extreme_frames / 2).max(512),
                kind: EventKind::Panic,
            },
        ]
    } else {
        Vec::new()
    };
    let extreme_in = if in_channels > 0 {
        let mut buses: Vec<Vec<f32>> = (0..in_channels)
            .map(|_| vec![0.0f32; config.extreme_frames])
            .collect();
        for ch in &mut buses {
            for (i, sample) in ch
                .iter_mut()
                .take(512.min(config.extreme_frames))
                .enumerate()
            {
                *sample = if i % 2 == 0 { 4.0 } else { -4.0 };
            }
        }
        buses
    } else {
        Vec::new()
    };

    let min_assigns: Vec<(String, f64)> = endpoints
        .iter()
        .map(|(path, min, _, def)| {
            let v = if is_output_mute_control(path, *min, *def) {
                *def
            } else {
                *min
            };
            (path.clone(), v)
        })
        .collect();
    apply_control_values(&mut control, &mut audio, shape, &min_assigns)
        .map_err(|e| fail(pkg_id.clone(), "extreme_min", e))?;
    let pcm_min = render_live(
        &mut audio,
        shape,
        &extreme_in,
        &extreme_events,
        config.extreme_frames,
    )
    .map_err(|e| fail(pkg_id.clone(), "extreme_min", e))?;
    let (extreme_min_peak, _, _) = analyze_audio(&pcm_min).map_err(|idx| {
        fail(
            pkg_id.clone(),
            "extreme_min",
            format!("non-finite sample at index {idx} under min-bounds stress"),
        )
    })?;
    if extreme_min_peak > config.max_extreme_peak {
        return Err(fail(
            pkg_id.clone(),
            "extreme_min",
            format!(
                "min-sweep peak exceeded ceiling: peak={extreme_min_peak:.4} > {}",
                config.max_extreme_peak
            ),
        ));
    }

    let max_assigns: Vec<(String, f64)> = endpoints
        .iter()
        .map(|(path, _, max, _)| (path.clone(), *max))
        .collect();
    apply_control_values(&mut control, &mut audio, shape, &max_assigns)
        .map_err(|e| fail(pkg_id.clone(), "extreme_max", e))?;
    let pcm_max = render_live(
        &mut audio,
        shape,
        &extreme_in,
        &extreme_events,
        config.extreme_frames,
    )
    .map_err(|e| fail(pkg_id.clone(), "extreme_max", e))?;
    let (extreme_max_peak, _, _) = analyze_audio(&pcm_max).map_err(|idx| {
        fail(
            pkg_id.clone(),
            "extreme_max",
            format!("non-finite sample at index {idx} under max-bounds stress"),
        )
    })?;
    if extreme_max_peak > config.max_extreme_peak {
        return Err(fail(
            pkg_id.clone(),
            "extreme_max",
            format!(
                "max-sweep peak exceeded ceiling: peak={extreme_max_peak:.4} > {}",
                config.max_extreme_peak
            ),
        ));
    }

    Ok(DspValidationReport {
        engine_version,
        fixture_sha256,
        package_id: package.id,
        package_version: package.version,
        device_kind,
        input_channels: in_channels,
        output_channels: out_channels,
        control_count: endpoints.len(),
        latency_samples,
        tail_samples,
        silence_peak,
        silence_dc,
        excitation_peak,
        excitation_rms,
        preset_peaks,
        extreme_min_peak,
        extreme_max_peak,
        native_pcm_sha256,
        repeat_pcm_sha256,
        offline_pcm_sha256,
        resource_charge: charge,
        resource_total_bytes,
    })
}
