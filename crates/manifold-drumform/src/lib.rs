//! Pure-MIT opt-in adapter bridging Drumform (`betweentwomidnights/drumform.cpp`)
//! into [`manifold_neural_gen`] and `manifold-node-v1`.
//!
//! Under default features (`[]`), this crate compiles 100% pure Rust with zero C++
//! toolchain or `DRUMFORM_CPP_DIR` required. Enable `features = ["native-ggml"]`
//! (with optional `vulkan`, `metal`, or `cuda`) to statically link `drumform_core` + `ggml`.

#[cfg(feature = "native-ggml")]
pub mod backend;
#[cfg(feature = "native-ggml")]
pub mod ffi;

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use manifold_neural_gen::{
    DEFAULT_IDLE_UNLOAD_TIMEOUT, GenerationRequest, GeneratorError, ModelSpec,
    NeuralAudioGenerator, NeuralSamplerFactory, SharedGenWorker,
};
use manifold_node::{GraphError, NodeRegistry};
use serde::{Deserialize, Serialize};

#[cfg(feature = "native-ggml")]
pub use backend::{NativeDrumformBackend, register_official, register_official_from_env};

/// Native Drumform synthesis sample rate (44.1 kHz).
pub const DRUMFORM_SAMPLE_RATE: u32 = 44_100;

/// Preroll frames emitted before the strike in Drumform v1.
pub const DRUMFORM_PREROLL: usize = 256;

/// Number of continuous timbre/envelope controls exposed by Drumform v1.
pub const DRUMFORM_CONTROL_COUNT: usize = 12;

/// Maximum seed accepted by Drumform (`2^31 - 1`).
pub const DRUMFORM_MAX_SEED: u32 = 2_147_483_647;

/// Maximum UTF-8 character count for Drumform prompts.
pub const DRUMFORM_MAX_PROMPT_CHARS: usize = 240;

/// Minimum / maximum control values in standard deviations (`-3.0..=3.0`).
pub const DRUMFORM_CONTROL_MIN: f32 = -3.0;
pub const DRUMFORM_CONTROL_MAX: f32 = 3.0;

/// Verified byte size of the official `drumform-v1-f16.gguf` model file.
pub const DRUMFORM_V1_F16_BYTES: u64 = 318_244_640;

/// Verified SHA-256 of the official `drumform-v1-f16.gguf` model file.
pub const DRUMFORM_V1_F16_SHA256: &str =
    "ddf2f2ddecc6408287614340207461eea67f7d27ff23c495751c82670ed2bb46";

/// Canonical filename for the official Drumform v1 FP16 GGUF model.
pub const DRUMFORM_V1_F16_FILENAME: &str = "drumform-v1-f16.gguf";

/// Official download URL for `drumform-v1-f16.gguf`.
pub const DRUMFORM_V1_F16_URL: &str =
    "https://huggingface.co/thepatch/drumform-v1-GGUF/resolve/main/drumform-v1-f16.gguf";

/// Verified [`ModelSpec`] for Drumform v1 FP16 weights.
pub static DRUMFORM_V1_F16_SPEC: LazyLock<ModelSpec> = LazyLock::new(|| ModelSpec {
    filename: DRUMFORM_V1_F16_FILENAME.to_string(),
    url: DRUMFORM_V1_F16_URL.to_string(),
    expected_bytes: DRUMFORM_V1_F16_BYTES,
    expected_sha256: DRUMFORM_V1_F16_SHA256.to_string(),
});

/// Runtime configuration for a Drumform backend session.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DrumformConfig {
    pub model_path: PathBuf,
    /// `""` for best GPU with CPU fallback, `"cpu"`, `"gpu"`, or `"gpu:<index or name>"`.
    pub device: String,
    /// CPU thread count (`0` lets GGML choose automatically).
    pub threads: i32,
    /// Worker idle timeout before unloading weights (default 180 seconds = 3 minutes).
    pub idle_unload_secs: u64,
}

impl Default for DrumformConfig {
    fn default() -> Self {
        Self {
            model_path: PathBuf::from(DRUMFORM_V1_F16_FILENAME),
            device: String::new(),
            threads: 0,
            idle_unload_secs: DEFAULT_IDLE_UNLOAD_TIMEOUT.as_secs(),
        }
    }
}

/// Drumform v1 drum instrument classes matching `drumform.h`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(i32)]
pub enum DrumformInstrument {
    Kick = 0,
    Snare = 1,
    Clap = 2,
    Hat = 3,
    Cymbal = 4,
    Perc = 5,
}

impl DrumformInstrument {
    pub const ALL: [Self; 6] = [
        Self::Kick,
        Self::Snare,
        Self::Clap,
        Self::Hat,
        Self::Cymbal,
        Self::Perc,
    ];

    pub const fn as_c_int(self) -> i32 {
        self as i32
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Kick => "kick",
            Self::Snare => "snare",
            Self::Clap => "clap",
            Self::Hat => "hat",
            Self::Cymbal => "cymbal",
            Self::Perc => "perc",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "kick" => Some(Self::Kick),
            "snare" => Some(Self::Snare),
            "clap" => Some(Self::Clap),
            "hat" | "hihat" | "hi-hat" => Some(Self::Hat),
            "cymbal" => Some(Self::Cymbal),
            "perc" | "percussion" => Some(Self::Perc),
            _ => None,
        }
    }

    /// Default stereo side-energy width for each instrument from `drumform.cpp`.
    pub const fn default_width(self) -> f32 {
        match self {
            Self::Kick => 0.009,
            Self::Snare => 0.055,
            Self::Clap => 0.10,
            Self::Hat => 0.065,
            Self::Cymbal => 0.14,
            Self::Perc => 0.06,
        }
    }

    /// Default transient/treble detail mode for each instrument.
    pub const fn default_detail(self) -> DrumformDetail {
        match self {
            Self::Kick => DrumformDetail::Micro,
            Self::Snare | Self::Clap | Self::Perc => DrumformDetail::Needle,
            Self::Hat => DrumformDetail::Bridge,
            Self::Cymbal => DrumformDetail::Filament,
        }
    }

    /// Allowed explicit detail modes for this instrument.
    pub const fn allowed_details(self) -> &'static [DrumformDetail] {
        match self {
            Self::Kick => &[
                DrumformDetail::Micro,
                DrumformDetail::Plain,
                DrumformDetail::Needle,
            ],
            Self::Snare | Self::Clap => &[
                DrumformDetail::Needle,
                DrumformDetail::Plain,
                DrumformDetail::Micro,
            ],
            Self::Hat => &[
                DrumformDetail::Bridge,
                DrumformDetail::Filament,
                DrumformDetail::Lens,
                DrumformDetail::Plain,
            ],
            Self::Cymbal => &[
                DrumformDetail::Filament,
                DrumformDetail::Bridge,
                DrumformDetail::Lens,
                DrumformDetail::Plain,
            ],
            Self::Perc => &[DrumformDetail::Needle, DrumformDetail::Plain],
        }
    }

    /// Default tail mode (`Natural` for cymbals, `Fixed` for all others).
    pub const fn default_tail(self) -> DrumformTail {
        match self {
            Self::Cymbal => DrumformTail::Natural,
            _ => DrumformTail::Fixed,
        }
    }

    /// Starter prompt, seed, and suggest amount matching `drumform_starter`.
    pub const fn starter_preset(self) -> (&'static str, u32, f32) {
        match self {
            Self::Kick => ("techno, heavy, Playboi Carti", 8_042_901, 0.65),
            Self::Snare => ("an old Motown recording", 5_794_179, 0.65),
            Self::Clap => ("electronic clap in a house tune", 2_359_148, 0.95),
            Self::Hat => ("closed hat with a woody stick tip", 9_062_140, 0.85),
            Self::Cymbal => ("defined ride ping over a smooth wash", 3_086_121, 0.95),
            Self::Perc => ("conga", 2_389_201, 0.95),
        }
    }
}

/// The 12 continuous Drumform v1 controls (`-3.0..=3.0` standard deviations).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[repr(usize)]
pub enum DrumformControl {
    Attack = 0,
    Body = 1,
    Decay = 2,
    Width = 3,
    Bass = 4,
    LowMid = 5,
    UpperMid = 6,
    Air = 7,
    Ring = 8,
    Pitch = 9,
    Resonance = 10,
    Crest = 11,
}

impl DrumformControl {
    pub const ALL: [Self; DRUMFORM_CONTROL_COUNT] = [
        Self::Attack,
        Self::Body,
        Self::Decay,
        Self::Width,
        Self::Bass,
        Self::LowMid,
        Self::UpperMid,
        Self::Air,
        Self::Ring,
        Self::Pitch,
        Self::Resonance,
        Self::Crest,
    ];

    pub const fn index(self) -> usize {
        self as usize
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Attack => "attack",
            Self::Body => "body",
            Self::Decay => "decay",
            Self::Width => "width",
            Self::Bass => "bass",
            Self::LowMid => "low_mid",
            Self::UpperMid => "upper_mid",
            Self::Air => "air",
            Self::Ring => "ring",
            Self::Pitch => "pitch",
            Self::Resonance => "resonance",
            Self::Crest => "crest",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "attack" => Some(Self::Attack),
            "body" => Some(Self::Body),
            "decay" => Some(Self::Decay),
            "width" => Some(Self::Width),
            "bass" => Some(Self::Bass),
            "low_mid" | "low-mid" | "lowmid" => Some(Self::LowMid),
            "upper_mid" | "upper-mid" | "uppermid" => Some(Self::UpperMid),
            "air" => Some(Self::Air),
            "ring" => Some(Self::Ring),
            "pitch" => Some(Self::Pitch),
            "resonance" => Some(Self::Resonance),
            "crest" => Some(Self::Crest),
            _ => None,
        }
    }

    /// Clamp a control value to Drumform's valid `[-3.0, 3.0]` standard-deviation range
    /// (mapping non-finite values to `0.0`).
    #[inline]
    pub fn clamp_value(value: f32) -> f32 {
        if value.is_finite() {
            value.clamp(DRUMFORM_CONTROL_MIN, DRUMFORM_CONTROL_MAX)
        } else {
            0.0
        }
    }
}

/// Drumform transient/treble detail finisher modes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(i32)]
pub enum DrumformDetail {
    Auto = -1,
    Plain = 0,
    Micro = 1,
    Needle = 2,
    Bridge = 3,
    Filament = 4,
    Lens = 5,
}

impl DrumformDetail {
    pub const fn as_c_int(self) -> i32 {
        self as i32
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Plain => "plain",
            Self::Micro => "micro",
            Self::Needle => "needle",
            Self::Bridge => "bridge",
            Self::Filament => "filament",
            Self::Lens => "lens",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "auto" => Some(Self::Auto),
            "plain" => Some(Self::Plain),
            "micro" => Some(Self::Micro),
            "needle" => Some(Self::Needle),
            "bridge" => Some(Self::Bridge),
            "filament" => Some(Self::Filament),
            "lens" => Some(Self::Lens),
            _ => None,
        }
    }
}

/// Drumform tail length / decay mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(i32)]
pub enum DrumformTail {
    Auto = -1,
    Fixed = 0,
    Natural = 1,
    Motion = 2,
}

impl DrumformTail {
    pub const fn as_c_int(self) -> i32 {
        self as i32
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Fixed => "fixed",
            Self::Natural => "natural",
            Self::Motion => "motion",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "auto" => Some(Self::Auto),
            "fixed" => Some(Self::Fixed),
            "natural" => Some(Self::Natural),
            "motion" => Some(Self::Motion),
            _ => None,
        }
    }
}

/// Linear mapping (`physical = center + value * scale`) reported by `drumform_control_scale`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DrumformControlScale {
    pub center: f64,
    pub scale: f64,
}

impl DrumformControlScale {
    #[inline]
    pub fn to_physical(self, std_devs: f32) -> f64 {
        self.center + f64::from(DrumformControl::clamp_value(std_devs)) * self.scale
    }
}

/// Extended backend trait for Drumform implementations (native GGML or mock/remote).
pub trait DrumformBackend: NeuralAudioGenerator {
    fn config(&self) -> &DrumformConfig;
    fn active_device(&self) -> String;
    fn control_scale(
        &self,
        instrument: DrumformInstrument,
        control: DrumformControl,
    ) -> Option<DrumformControlScale>;
}

/// Clamping and validating builder that constructs canonical Drumform [`GenerationRequest`]s.
#[derive(Clone, Debug, PartialEq)]
pub struct DrumformRequestBuilder {
    instrument: DrumformInstrument,
    prompt: String,
    seed: u32,
    style_seed: Option<u32>,
    amount: f32,
    suggest: f32,
    width: f32,
    semitones: f32,
    target_hz: Option<f32>,
    keep_envelope: bool,
    detail: DrumformDetail,
    tail: DrumformTail,
    controls: BTreeMap<DrumformControl, f32>,
    timing_pct: [f32; 3],
    tone_db: [f32; 4],
    adapter_path: Option<PathBuf>,
}

impl DrumformRequestBuilder {
    /// Start from Drumform's canonical per-instrument defaults (`drumform_defaults`).
    pub fn new(instrument: DrumformInstrument) -> Self {
        Self {
            instrument,
            prompt: String::new(),
            seed: 1090,
            style_seed: None,
            amount: 1.0,
            suggest: 0.65,
            width: instrument.default_width(),
            semitones: 0.0,
            target_hz: None,
            keep_envelope: false,
            detail: DrumformDetail::Auto,
            tail: DrumformTail::Auto,
            controls: BTreeMap::new(),
            timing_pct: [0.0; 3],
            tone_db: [0.0; 4],
            adapter_path: None,
        }
    }

    /// Start from Drumform's built-in starter prompt, seed, and suggest amount (`drumform_starter`).
    pub fn starter(instrument: DrumformInstrument) -> Self {
        let (prompt, seed, suggest) = instrument.starter_preset();
        Self::new(instrument)
            .prompt(prompt)
            .seed(seed)
            .suggest(suggest)
    }

    pub fn prompt(mut self, prompt: impl Into<String>) -> Self {
        let raw = prompt.into();
        self.prompt = raw.chars().take(DRUMFORM_MAX_PROMPT_CHARS).collect();
        self
    }

    pub fn seed(mut self, seed: u32) -> Self {
        self.seed = seed.min(DRUMFORM_MAX_SEED);
        self
    }

    pub fn style_seed(mut self, style_seed: Option<u32>) -> Self {
        self.style_seed = style_seed.map(|s| s.min(DRUMFORM_MAX_SEED));
        if self.style_seed.is_some() {
            self.adapter_path = None;
        }
        self
    }

    pub fn amount(mut self, amount: f32) -> Self {
        self.amount = if amount.is_finite() {
            amount.clamp(0.0, 1.6)
        } else {
            1.0
        };
        self
    }

    pub fn suggest(mut self, suggest: f32) -> Self {
        self.suggest = if suggest.is_finite() {
            suggest.clamp(0.0, 1.0)
        } else {
            0.65
        };
        self
    }

    /// Set stereo side-energy share: `0.0` for mono, or `[0.003, 0.4]`.
    pub fn width(mut self, width: f32) -> Self {
        self.width = if !width.is_finite() || width < 0.0015 {
            0.0
        } else {
            width.clamp(0.003, 0.4)
        };
        self
    }

    /// Playback transposition in semitones (`[-12.0, 12.0]`). Clears `target_hz`.
    pub fn semitones(mut self, semitones: f32) -> Self {
        self.semitones = if semitones.is_finite() {
            semitones.clamp(-12.0, 12.0)
        } else {
            0.0
        };
        if self.semitones != 0.0 {
            self.target_hz = None;
        }
        self
    }

    /// Kick pitch target in Hz (`[32.0, 146.0]`). Ignored on non-kick instruments;
    /// clears `semitones` and any held `Pitch` control.
    pub fn target_hz(mut self, hz: Option<f32>) -> Self {
        if self.instrument != DrumformInstrument::Kick {
            self.target_hz = None;
            return self;
        }
        self.target_hz = hz
            .filter(|v| v.is_finite() && *v > 0.0)
            .map(|v| v.clamp(32.0, 146.0));
        if self.target_hz.is_some() {
            self.semitones = 0.0;
            self.controls.remove(&DrumformControl::Pitch);
        }
        self
    }

    pub fn keep_envelope(mut self, keep: bool) -> Self {
        self.keep_envelope = keep;
        self
    }

    pub fn detail(mut self, detail: DrumformDetail) -> Self {
        self.detail = detail;
        self
    }

    pub fn tail(mut self, tail: DrumformTail) -> Self {
        self.tail = tail;
        self
    }

    /// Hold a Drumform control in standard deviations (`[-3.0, 3.0]`).
    /// `DrumformControl::Width` is ignored here because width uses [`Self::width`].
    pub fn control(mut self, control: DrumformControl, value: f32) -> Self {
        if control == DrumformControl::Width {
            return self;
        }
        let clamped = DrumformControl::clamp_value(value);
        if control == DrumformControl::Pitch {
            self.target_hz = None;
        }
        self.controls.insert(control, clamped);
        self
    }

    /// Set `[attack, body, decay]` timing edits in percent (`[-50.0, 100.0]`).
    pub fn timing_pct(mut self, timing: [f32; 3]) -> Self {
        self.timing_pct = timing.map(|v| {
            if v.is_finite() {
                v.clamp(-50.0, 100.0)
            } else {
                0.0
            }
        });
        self
    }

    /// Set `[bass, low_mid, upper_mid, air]` tone edits in dB (`[-12.0, 12.0]`).
    pub fn tone_db(mut self, tone: [f32; 4]) -> Self {
        self.tone_db = tone.map(|v| {
            if v.is_finite() {
                v.clamp(-12.0, 12.0)
            } else {
                0.0
            }
        });
        self
    }

    /// Attach a `.safetensors` fine-tune adapter (clears `style_seed`).
    pub fn adapter_path(mut self, path: Option<PathBuf>) -> Self {
        self.adapter_path = path;
        if self.adapter_path.is_some() {
            self.style_seed = None;
        }
        self
    }

    /// Validate instrument-specific detail/tail compatibility and build a [`GenerationRequest`].
    pub fn build_checked(self) -> Result<GenerationRequest, GeneratorError> {
        if self.detail != DrumformDetail::Auto
            && !self.instrument.allowed_details().contains(&self.detail)
        {
            return Err(GeneratorError::InvalidRequest(format!(
                "detail `{}` is not valid for `{}`",
                self.detail.as_str(),
                self.instrument.as_str()
            )));
        }
        if self.tail != DrumformTail::Auto
            && self.tail != DrumformTail::Fixed
            && self.instrument != DrumformInstrument::Cymbal
        {
            return Err(GeneratorError::InvalidRequest(format!(
                "tail `{}` is only supported for cymbals",
                self.tail.as_str()
            )));
        }
        Ok(self.build_unchecked())
    }

    /// Build a sanitized [`GenerationRequest`], falling back invalid detail/tail selections to `Auto`.
    pub fn build(mut self) -> GenerationRequest {
        if self.detail != DrumformDetail::Auto
            && !self.instrument.allowed_details().contains(&self.detail)
        {
            self.detail = DrumformDetail::Auto;
        }
        if self.tail != DrumformTail::Auto
            && self.tail != DrumformTail::Fixed
            && self.instrument != DrumformInstrument::Cymbal
        {
            self.tail = DrumformTail::Auto;
        }
        self.build_unchecked()
    }

    fn build_unchecked(self) -> GenerationRequest {
        let controls = self
            .controls
            .into_iter()
            .map(|(k, v)| (k.as_str().to_string(), v))
            .collect();
        let detail =
            (self.detail != DrumformDetail::Auto).then(|| self.detail.as_str().to_string());
        let tail = (self.tail != DrumformTail::Auto).then(|| self.tail.as_str().to_string());

        GenerationRequest {
            instrument: self.instrument.as_str().to_string(),
            prompt: self.prompt,
            seed: self.seed,
            style_seed: self.style_seed,
            amount: self.amount,
            suggest: self.suggest,
            width: self.width,
            semitones: self.semitones,
            target_hz: self.target_hz,
            keep_envelope: self.keep_envelope,
            detail,
            tail,
            controls,
            timing_pct: self.timing_pct,
            tone_db: self.tone_db,
            adapter_path: self.adapter_path,
        }
    }
}

/// Construct a [`NeuralSamplerFactory`] wired to any [`NeuralAudioGenerator`] via a shared worker.
pub fn create_sampler_factory(
    backend: Arc<dyn NeuralAudioGenerator>,
    worker_key: impl Into<String>,
    idle_unload_timeout: Duration,
) -> NeuralSamplerFactory {
    let worker = SharedGenWorker::acquire(worker_key, backend, idle_unload_timeout);
    NeuralSamplerFactory::with_worker(worker)
}

/// Register `manifold/neural-sampler` in `registry` using the supplied Drumform backend.
pub fn register_with_backend(
    registry: &mut NodeRegistry,
    backend: Arc<dyn NeuralAudioGenerator>,
    worker_key: impl Into<String>,
    idle_unload_timeout: Duration,
) -> Result<(), GraphError> {
    let factory = create_sampler_factory(backend, worker_key, idle_unload_timeout);
    registry.register_or_match(factory)
}

#[cfg(test)]
mod tests {
    use super::*;
    use manifold_neural_gen::{GeneratedAudio, NEURAL_SAMPLER_TYPE_ID, quantize_sample_24bit};
    use manifold_node::{
        CustomNode, CustomNodeConfig, CustomProcessCtx, EventKind, MAX_CUSTOM_PORTS, SignalKind,
    };
    use std::sync::atomic::{AtomicBool, Ordering};

    struct MockDrumformBackend {
        config: DrumformConfig,
    }

    impl NeuralAudioGenerator for MockDrumformBackend {
        fn backend_name(&self) -> &str {
            "mock-drumform"
        }

        fn generate(
            &self,
            req: &GenerationRequest,
            cancel: &AtomicBool,
        ) -> Result<GeneratedAudio, GeneratorError> {
            if cancel.load(Ordering::Acquire) {
                return Err(GeneratorError::Cancelled);
            }
            let frames = 128usize;
            let mut samples = Vec::with_capacity(frames * 2);
            let pitch = req.target_hz.unwrap_or(60.0);
            for i in 0..frames {
                let phase = (i as f64 / f64::from(DRUMFORM_SAMPLE_RATE))
                    * f64::from(pitch)
                    * std::f64::consts::TAU;
                let s = quantize_sample_24bit((phase.sin() * 0.75) as f32);
                samples.push(s);
                samples.push(s);
            }
            let recipe = format!(
                r#"{{"instrument":"{}","seed":{},"width":{}}}"#,
                req.instrument, req.seed, req.width
            );
            GeneratedAudio::from_interleaved(
                DRUMFORM_SAMPLE_RATE,
                2,
                samples,
                recipe,
                req.controls.clone(),
            )
            .map_err(|e| GeneratorError::Backend(e.to_string()))
        }
    }

    impl DrumformBackend for MockDrumformBackend {
        fn config(&self) -> &DrumformConfig {
            &self.config
        }

        fn active_device(&self) -> String {
            "mock-cpu".to_string()
        }

        fn control_scale(
            &self,
            _instrument: DrumformInstrument,
            control: DrumformControl,
        ) -> Option<DrumformControlScale> {
            Some(DrumformControlScale {
                center: 0.0,
                scale: if control == DrumformControl::Pitch {
                    12.0
                } else {
                    1.0
                },
            })
        }
    }

    #[test]
    fn model_spec_matches_verified_drumform_v1_f16_metadata() {
        let spec = &*DRUMFORM_V1_F16_SPEC;
        assert_eq!(spec.filename, "drumform-v1-f16.gguf");
        assert_eq!(spec.expected_bytes, 318_244_640);
        assert_eq!(
            spec.expected_sha256,
            "ddf2f2ddecc6408287614340207461eea67f7d27ff23c495751c82670ed2bb46"
        );
        spec.validate().expect("official spec must pass validation");
    }

    #[test]
    fn request_builder_clamps_controls_ranges_and_enforces_instrument_rules() {
        // Control clamping including NaN/Inf.
        assert_eq!(DrumformControl::clamp_value(10.0), 3.0);
        assert_eq!(DrumformControl::clamp_value(-9.5), -3.0);
        assert_eq!(DrumformControl::clamp_value(f32::NAN), 0.0);
        assert_eq!(DrumformControl::clamp_value(f32::INFINITY), 0.0);

        let scale = DrumformControlScale {
            center: 60.0,
            scale: 4.0,
        };
        assert_eq!(scale.to_physical(5.0), 72.0);
        assert_eq!(scale.to_physical(-5.0), 48.0);

        let long_prompt = "x".repeat(400);
        let req = DrumformRequestBuilder::new(DrumformInstrument::Kick)
            .prompt(long_prompt)
            .seed(u32::MAX)
            .amount(9.0)
            .suggest(-2.0)
            .width(0.99)
            .control(DrumformControl::Attack, 42.0)
            .control(DrumformControl::Body, -10.0)
            .control(DrumformControl::Width, 2.0) // ignored; width has its own field
            .target_hz(Some(20.0)) // clamps to 32.0 Hz
            .timing_pct([-120.0, 200.0, 15.0])
            .tone_db([-24.0, 24.0, 0.0, f32::NAN])
            .build();

        assert_eq!(req.instrument, "kick");
        assert_eq!(req.prompt.chars().count(), DRUMFORM_MAX_PROMPT_CHARS);
        assert_eq!(req.seed, DRUMFORM_MAX_SEED);
        assert_eq!(req.amount, 1.6);
        assert_eq!(req.suggest, 0.0);
        assert_eq!(req.width, 0.4);
        assert_eq!(req.target_hz, Some(32.0));
        assert_eq!(req.controls.get("attack"), Some(&3.0));
        assert_eq!(req.controls.get("body"), Some(&-3.0));
        assert!(!req.controls.contains_key("width"));
        assert_eq!(req.timing_pct, [-50.0, 100.0, 15.0]);
        assert_eq!(req.tone_db, [-12.0, 12.0, 0.0, 0.0]);

        // Mono snap for tiny width.
        let mono_kick = DrumformRequestBuilder::new(DrumformInstrument::Kick)
            .width(0.0005)
            .build();
        assert_eq!(mono_kick.width, 0.0);

        // Checked builder rejects invalid instrument/detail and non-cymbal tails.
        assert!(matches!(
            DrumformRequestBuilder::new(DrumformInstrument::Kick)
                .detail(DrumformDetail::Filament)
                .build_checked(),
            Err(GeneratorError::InvalidRequest(_))
        ));
        assert!(matches!(
            DrumformRequestBuilder::new(DrumformInstrument::Snare)
                .tail(DrumformTail::Natural)
                .build_checked(),
            Err(GeneratorError::InvalidRequest(_))
        ));
        assert!(
            DrumformRequestBuilder::new(DrumformInstrument::Cymbal)
                .detail(DrumformDetail::Filament)
                .tail(DrumformTail::Motion)
                .build_checked()
                .is_ok()
        );
    }

    #[test]
    fn mock_drumform_integrates_with_neural_sampler_factory_and_registry() {
        let backend = Arc::new(MockDrumformBackend {
            config: DrumformConfig::default(),
        });
        assert_eq!(backend.active_device(), "mock-cpu");
        assert!(
            backend
                .control_scale(DrumformInstrument::Kick, DrumformControl::Pitch)
                .is_some()
        );

        let mut registry = NodeRegistry::new();
        register_with_backend(
            &mut registry,
            backend.clone(),
            format!("mock-drumform-reg-{}", std::process::id()),
            Duration::from_secs(60),
        )
        .unwrap();
        assert!(registry.contains(NEURAL_SAMPLER_TYPE_ID));

        let factory = create_sampler_factory(
            backend,
            format!("mock-drumform-fac-{}", std::process::id()),
            Duration::from_secs(60),
        );
        let (mut node, handle) = factory
            .prepare_with_handle(&CustomNodeConfig::new(), 44_100.0, 128)
            .unwrap();

        let req = DrumformRequestBuilder::starter(DrumformInstrument::Kick)
            .target_hz(Some(55.0))
            .build_checked()
            .unwrap();
        let job = handle.request_generate(req).unwrap();
        let audio = job.wait().unwrap();
        assert_eq!(audio.sample_rate, DRUMFORM_SAMPLE_RATE);

        node.send_event(EventKind::NoteOn {
            channel: 0,
            note: 36,
            velocity: 127,
        });
        let mut left = [0.0_f32; 128];
        let mut right = [0.0_f32; 128];
        let mut extra = Vec::new();
        let mut ctx = CustomProcessCtx::new(
            128,
            44_100.0,
            128,
            1,
            [SignalKind::Midi; MAX_CUSTOM_PORTS],
            [&[]; MAX_CUSTOM_PORTS],
            [&[]; MAX_CUSTOM_PORTS],
            1,
            [SignalKind::Audio; MAX_CUSTOM_PORTS],
            &mut left,
            &mut right,
            &mut extra,
        );
        node.process(&mut ctx);
        assert!(left.iter().any(|&s| s.abs() > 0.1));
        assert_eq!(left, right);
    }
}
