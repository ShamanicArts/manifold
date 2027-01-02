//! Generic neural audio generator port trait and request/response types.

use std::collections::BTreeMap;
use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use serde::{Deserialize, Serialize};

use crate::wav_recipe::{WavError, compute_pre_tag_wav_sha256};

/// Full-scale linear amplitude threshold used for leading-silence onset detection.
pub const ONSET_THRESHOLD: f32 = 0.008;

/// Number of preroll frames preserved before the first sample exceeding [`ONSET_THRESHOLD`].
pub const ONSET_PREROLL_FRAMES: usize = 8;

/// Backend-agnostic generation request describing a single neural audio render.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GenerationRequest {
    pub instrument: String,
    pub prompt: String,
    pub seed: u32,
    pub style_seed: Option<u32>,
    pub amount: f32,
    pub suggest: f32,
    pub width: f32,
    pub semitones: f32,
    pub target_hz: Option<f32>,
    pub keep_envelope: bool,
    pub detail: Option<String>,
    pub tail: Option<String>,
    pub controls: BTreeMap<String, f32>,
    pub timing_pct: [f32; 3],
    pub tone_db: [f32; 4],
    pub adapter_path: Option<PathBuf>,
}

impl Default for GenerationRequest {
    fn default() -> Self {
        Self {
            instrument: "kick".to_string(),
            prompt: String::new(),
            seed: 1090,
            style_seed: None,
            amount: 1.0,
            suggest: 0.65,
            width: 0.0,
            semitones: 0.0,
            target_hz: None,
            keep_envelope: false,
            detail: None,
            tail: None,
            controls: BTreeMap::new(),
            timing_pct: [0.0; 3],
            tone_db: [0.0; 4],
            adapter_path: None,
        }
    }
}

/// Immutable audio payload produced by a [`NeuralAudioGenerator`] or restored from disk/state.
#[derive(Clone, Debug, PartialEq)]
pub struct GeneratedAudio {
    pub sample_rate: u32,
    pub channels: u16,
    /// Interleaved audio samples (`frames * channels`).
    pub samples: Arc<[f32]>,
    /// Leading-silence skip index preserving [`ONSET_PREROLL_FRAMES`] frames before the first
    /// sample whose absolute amplitude exceeds [`ONSET_THRESHOLD`].
    pub onset_frame: usize,
    /// Compact UTF-8 recipe JSON for recall / `DFRM` embedding.
    pub recipe_json: String,
    /// Lowercase 64-hex SHA-256 of the pre-tag 24-bit WAV bytes (44-byte RIFF header + `data`).
    pub audio_sha256: String,
    /// Effective control values used during generation.
    pub controls: BTreeMap<String, f32>,
}

impl GeneratedAudio {
    /// Construct a [`GeneratedAudio`] from interleaved samples, computing `onset_frame`
    /// and the canonical pre-tag 24-bit WAV `audio_sha256`.
    pub fn from_interleaved(
        sample_rate: u32,
        channels: u16,
        samples: Vec<f32>,
        recipe_json: impl Into<String>,
        controls: BTreeMap<String, f32>,
    ) -> Result<Self, WavError> {
        let audio_sha256 = compute_pre_tag_wav_sha256(sample_rate, channels, &samples)?;
        let onset_frame = detect_onset_frame(&samples, channels);
        Ok(Self {
            sample_rate,
            channels,
            samples: Arc::from(samples),
            onset_frame,
            recipe_json: recipe_json.into(),
            audio_sha256,
            controls,
        })
    }

    /// Number of interleaved sample frames in [`Self::samples`].
    #[inline]
    pub fn frames(&self) -> usize {
        if self.channels == 0 {
            0
        } else {
            self.samples.len() / usize::from(self.channels)
        }
    }
}

/// Detect the first frame whose absolute amplitude exceeds [`ONSET_THRESHOLD`] (`0.008`),
/// returning that frame minus [`ONSET_PREROLL_FRAMES`] (`8`) saturating at `0`.
/// Returns `0` if `channels == 0` or no sample exceeds the threshold.
pub fn detect_onset_frame(samples: &[f32], channels: u16) -> usize {
    let ch = usize::from(channels);
    if ch == 0 {
        return 0;
    }
    let frames = samples.len() / ch;
    for frame in 0..frames {
        let base = frame * ch;
        for offset in 0..ch {
            let sample = samples[base + offset];
            if sample.is_finite() && sample.abs() > ONSET_THRESHOLD {
                return frame.saturating_sub(ONSET_PREROLL_FRAMES);
            }
        }
    }
    0
}

/// Errors produced by [`NeuralAudioGenerator`] implementations.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GeneratorError {
    /// The backend or active accelerator does not support the requested operation.
    /// Workers may retry once on CPU via [`NeuralAudioGenerator::fallback_to_cpu`].
    UnsupportedOp(String),
    /// Generation was cancelled cooperatively via the `AtomicBool` cancel flag.
    Cancelled,
    /// Required model weight file is missing at the given path.
    ModelMissing(PathBuf),
    /// Caller supplied an out-of-range or inconsistent [`GenerationRequest`].
    InvalidRequest(String),
    /// Unrecoverable backend/runtime failure.
    Backend(String),
}

impl fmt::Display for GeneratorError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedOp(msg) => write!(f, "unsupported operation: {msg}"),
            Self::Cancelled => f.write_str("generation cancelled"),
            Self::ModelMissing(path) => write!(f, "model file missing: {}", path.display()),
            Self::InvalidRequest(msg) => write!(f, "invalid generation request: {msg}"),
            Self::Backend(msg) => write!(f, "generator backend error: {msg}"),
        }
    }
}

impl std::error::Error for GeneratorError {}

/// Port trait implemented by neural audio generation backends (e.g. Drumform).
///
/// All methods execute strictly off the real-time audio thread.
pub trait NeuralAudioGenerator: Send + Sync {
    /// Human-readable backend identifier (for example `"drumform-vulkan"` or `"mock"`).
    fn backend_name(&self) -> &str;

    /// Render audio for `req`, polling `cancel` cooperatively between solver steps.
    fn generate(
        &self,
        req: &GenerationRequest,
        cancel: &AtomicBool,
    ) -> Result<GeneratedAudio, GeneratorError>;

    /// Fast post-processing refinish reusing `base` without re-running the neural network.
    /// Default returns [`GeneratorError::UnsupportedOp`] so callers fall back to [`Self::generate`].
    fn refinish(
        &self,
        _base: &GeneratedAudio,
        _req: &GenerationRequest,
    ) -> Result<GeneratedAudio, GeneratorError> {
        Err(GeneratorError::UnsupportedOp(
            "refinish is not supported by this backend".to_string(),
        ))
    }

    /// Optional prompt-only control proposal without rendering audio.
    fn plan(&self, _req: &GenerationRequest) -> Result<BTreeMap<String, f32>, GeneratorError> {
        Err(GeneratorError::UnsupportedOp(
            "plan is not supported by this backend".to_string(),
        ))
    }

    /// Release resident model weights (invoked by the shared worker after an idle timeout).
    fn unload_weights(&self) {}

    /// Switch backend execution from GPU/accelerator to CPU.
    /// Invoked by the shared worker ONLY on [`GeneratorError::UnsupportedOp`].
    /// Returns `true` if a CPU fallback was activated and generation should be retried once.
    fn fallback_to_cpu(&self) -> bool {
        false
    }
}
