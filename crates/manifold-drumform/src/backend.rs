//! Native GGML `drumform.cpp` backend implementing `manifold_neural_gen::NeuralAudioGenerator`.

use std::collections::BTreeMap;
use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::mem::MaybeUninit;
use std::ptr::NonNull;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use manifold_neural_gen::{
    GeneratedAudio, GenerationRequest, GeneratorError, NeuralAudioGenerator, NeuralSamplerFactory,
    SharedGenWorker,
};
use manifold_node::{GraphError, NodeRegistry};

use crate::ffi;
use crate::{
    DRUMFORM_SAMPLE_RATE, DrumformBackend, DrumformConfig, DrumformControl, DrumformControlScale,
    DrumformDetail, DrumformInstrument, DrumformTail,
};

const ERROR_BUF_LEN: usize = 512;

struct OwnedEngine(NonNull<ffi::drumform_engine>);

// SAFETY: `drumform_engine` has no thread affinity as long as access is serialized by a mutex
// ("call it from one thread at a time" per `drumform.h`).
unsafe impl Send for OwnedEngine {}

impl Drop for OwnedEngine {
    fn drop(&mut self) {
        // SAFETY: sole owner of the handle returned by `drumform_open`.
        unsafe { ffi::drumform_close(self.0.as_ptr()) };
    }
}

struct OwnedAdapter(NonNull<ffi::drumform_adapter>);

// SAFETY: adapter is read-only once opened and lives strictly inside a locked generate call.
unsafe impl Send for OwnedAdapter {}

impl Drop for OwnedAdapter {
    fn drop(&mut self) {
        // SAFETY: sole owner of the handle returned by `drumform_adapter_open`.
        unsafe { ffi::drumform_adapter_close(self.0.as_ptr()) };
    }
}

struct OwnedHit(NonNull<ffi::drumform_hit>);

// SAFETY: `drumform_hit` owns its buffers and is read-only after creation.
unsafe impl Send for OwnedHit {}

impl Drop for OwnedHit {
    fn drop(&mut self) {
        // SAFETY: sole owner of the handle returned by `drumform_render`/`drumform_refinish`.
        unsafe { ffi::drumform_hit_free(self.0.as_ptr()) };
    }
}

struct CachedHit {
    audio_sha256: String,
    base_fingerprint: BaseFingerprint,
    hit: OwnedHit,
}

#[derive(PartialEq)]
struct BaseFingerprint {
    instrument: String,
    prompt: String,
    seed: u32,
    style_seed: Option<u32>,
    amount: u32,
    suggest: u32,
    width: u32,
    target_hz: Option<u32>,
    detail: Option<String>,
    tail: Option<String>,
    controls: BTreeMap<String, u32>,
    adapter_path: Option<std::path::PathBuf>,
}

impl BaseFingerprint {
    fn from_request(req: &GenerationRequest) -> Self {
        Self {
            instrument: req.instrument.clone(),
            prompt: req.prompt.clone(),
            seed: req.seed,
            style_seed: req.style_seed,
            amount: req.amount.to_bits(),
            suggest: req.suggest.to_bits(),
            width: req.width.to_bits(),
            target_hz: req.target_hz.map(f32::to_bits),
            detail: req.detail.clone(),
            tail: req.tail.clone(),
            controls: req
                .controls
                .iter()
                .map(|(k, v)| (k.clone(), v.to_bits()))
                .collect(),
            adapter_path: req.adapter_path.clone(),
        }
    }
}

struct EngineState {
    engine: Option<OwnedEngine>,
    active_backend: String,
    last_hit: Option<CachedHit>,
}

fn c_error_string(buf: &[c_char]) -> String {
    let bytes: &[u8] =
        // SAFETY: `c_char` and `u8` have identical size and alignment.
        unsafe { std::slice::from_raw_parts(buf.as_ptr().cast::<u8>(), buf.len()) };
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    String::from_utf8_lossy(&bytes[..end]).into_owned()
}

fn classify_error(message: String, on_cpu: bool, cancelled: bool) -> GeneratorError {
    if cancelled {
        return GeneratorError::Cancelled;
    }
    let lower = message.to_ascii_lowercase();
    if lower.contains("cancel") {
        return GeneratorError::Cancelled;
    }
    if !on_cpu
        && (lower.contains("unsupported")
            || lower.contains("vulkan")
            || lower.contains("metal")
            || lower.contains("cuda")
            || lower.contains("gpu")
            || lower.contains("backend"))
    {
        return GeneratorError::UnsupportedOp(message);
    }
    if lower.contains("must be")
        || lower.contains("select an instrument")
        || lower.contains("seeds go from")
        || lower.contains("controls go from")
        || lower.contains("prompt")
        || lower.contains("pitch target")
        || lower.contains("detail mode")
        || lower.contains("longer tails")
        || lower.contains("transpose")
        || lower.contains("timing edits")
        || lower.contains("tone edits")
        || lower.contains("fine-tune")
    {
        return GeneratorError::InvalidRequest(message);
    }
    GeneratorError::Backend(message)
}

unsafe extern "C" fn cancel_trampoline(user: *mut c_void) -> c_int {
    if user.is_null() {
        return 0;
    }
    // SAFETY: pointer passed from `generate` references a live `AtomicBool` for the call duration.
    let flag = unsafe { &*(user as *const AtomicBool) };
    c_int::from(flag.load(Ordering::Acquire))
}

struct PreparedRequest {
    raw: ffi::drumform_request,
    _prompt: Option<CString>,
    _adapter: Option<OwnedAdapter>,
}

fn build_c_request(req: &GenerationRequest) -> Result<PreparedRequest, GeneratorError> {
    let instrument = DrumformInstrument::from_name(&req.instrument).ok_or_else(|| {
        GeneratorError::InvalidRequest(format!("unknown drumform instrument `{}`", req.instrument))
    })?;
    let mut raw = MaybeUninit::<ffi::drumform_request>::zeroed();
    // SAFETY: writes valid defaults into `raw`.
    let mut c_req = unsafe {
        ffi::drumform_defaults(raw.as_mut_ptr(), instrument.as_c_int());
        raw.assume_init()
    };

    let prompt_c = if req.prompt.is_empty() {
        None
    } else {
        Some(
            CString::new(req.prompt.as_str())
                .map_err(|_| GeneratorError::InvalidRequest("prompt contains NUL byte".into()))?,
        )
    };
    c_req.prompt = prompt_c.as_ref().map_or(std::ptr::null(), |s| s.as_ptr());
    c_req.seed = req.seed;
    c_req.style_seed = req.style_seed.map_or(-1, i64::from);
    c_req.amount = f64::from(req.amount);
    c_req.suggest = f64::from(req.suggest);
    c_req.width = f64::from(req.width);
    c_req.hz = f64::from(req.target_hz.unwrap_or(0.0));
    c_req.semitones = f64::from(req.semitones);
    c_req.keep_envelope = i32::from(req.keep_envelope);

    c_req.detail = match req.detail.as_deref() {
        None => ffi::DRUMFORM_DETAIL_AUTO,
        Some(name) => DrumformDetail::from_name(name)
            .ok_or_else(|| GeneratorError::InvalidRequest(format!("unknown detail `{name}`")))?
            .as_c_int(),
    };
    c_req.tail = match req.tail.as_deref() {
        None => ffi::DRUMFORM_TAIL_AUTO,
        Some(name) => DrumformTail::from_name(name)
            .ok_or_else(|| GeneratorError::InvalidRequest(format!("unknown tail `{name}`")))?
            .as_c_int(),
    };

    for (name, &val) in &req.controls {
        let Some(ctrl) = DrumformControl::from_name(name) else {
            return Err(GeneratorError::InvalidRequest(format!(
                "unknown drumform control `{name}`"
            )));
        };
        if ctrl == DrumformControl::Width {
            return Err(GeneratorError::InvalidRequest(
                "set width via GenerationRequest::width instead of controls".into(),
            ));
        }
        let idx = ctrl.index();
        c_req.held |= 1u32 << idx;
        c_req.knobs[idx] = val;
    }

    for (dst, &src) in c_req.timing.iter_mut().zip(&req.timing_pct) {
        *dst = f64::from(src);
    }
    for (dst, &src) in c_req.tone.iter_mut().zip(&req.tone_db) {
        *dst = f64::from(src);
    }

    let adapter = if let Some(path) = &req.adapter_path {
        let path_str = path.to_string_lossy();
        let c_path = CString::new(path_str.as_ref())
            .map_err(|_| GeneratorError::InvalidRequest("adapter path contains NUL".into()))?;
        let mut err_buf = [0 as c_char; ERROR_BUF_LEN];
        // SAFETY: valid NUL-terminated path and writable error buffer.
        let ptr = unsafe {
            ffi::drumform_adapter_open(c_path.as_ptr(), err_buf.as_mut_ptr(), err_buf.len())
        };
        let non_null = NonNull::new(ptr).ok_or_else(|| {
            GeneratorError::InvalidRequest(format!(
                "failed to open drumform adapter: {}",
                c_error_string(&err_buf)
            ))
        })?;
        c_req.adapter = non_null.as_ptr();
        Some(OwnedAdapter(non_null))
    } else {
        None
    };

    Ok(PreparedRequest {
        raw: c_req,
        _prompt: prompt_c,
        _adapter: adapter,
    })
}

fn hit_to_generated_audio(hit: &ffi::drumform_hit) -> Result<GeneratedAudio, GeneratorError> {
    if hit.frames <= 0 || (hit.channels != 1 && hit.channels != 2) || hit.audio.is_null() {
        return Err(GeneratorError::Backend(
            "drumform returned invalid audio dimensions".into(),
        ));
    }
    let sample_count = (hit.frames as usize)
        .checked_mul(hit.channels as usize)
        .ok_or_else(|| GeneratorError::Backend("audio length overflow".into()))?;
    // SAFETY: `drumform_hit::audio` points to `frames * channels` interleaved floats owned by `hit`.
    let slice = unsafe { std::slice::from_raw_parts(hit.audio, sample_count) };
    let preset_json = if hit.preset.is_null() {
        String::new()
    } else {
        // SAFETY: `preset` is a NUL-terminated UTF-8 string owned by `hit`.
        unsafe { CStr::from_ptr(hit.preset) }
            .to_string_lossy()
            .into_owned()
    };

    let mut controls = BTreeMap::new();
    for ctrl in DrumformControl::ALL {
        controls.insert(ctrl.as_str().to_string(), hit.controls[ctrl.index()]);
    }

    GeneratedAudio::from_interleaved(
        DRUMFORM_SAMPLE_RATE,
        hit.channels as u16,
        slice.to_vec(),
        preset_json,
        controls,
    )
    .map_err(|e| GeneratorError::Backend(e.to_string()))
}

/// Native GGML Drumform generator implementing [`NeuralAudioGenerator`] and [`DrumformBackend`].
pub struct NativeDrumformBackend {
    config: DrumformConfig,
    force_cpu: AtomicBool,
    state: Mutex<EngineState>,
}

impl NativeDrumformBackend {
    pub fn new(config: DrumformConfig) -> Result<Self, GeneratorError> {
        // SAFETY: pure C version query with no preconditions.
        let api_version = unsafe { ffi::drumform_api_version() };
        if !(ffi::DRUMFORM_API_VERSION_MIN..=ffi::DRUMFORM_API_VERSION).contains(&api_version) {
            return Err(GeneratorError::Backend(format!(
                "drumform ABI mismatch: expected {}..={}, got {api_version}",
                ffi::DRUMFORM_API_VERSION_MIN,
                ffi::DRUMFORM_API_VERSION
            )));
        }
        let starts_cpu = config.device.eq_ignore_ascii_case("cpu");
        Ok(Self {
            config,
            force_cpu: AtomicBool::new(starts_cpu),
            state: Mutex::new(EngineState {
                engine: None,
                active_backend: if starts_cpu {
                    "cpu".to_string()
                } else {
                    "unloaded".to_string()
                },
                last_hit: None,
            }),
        })
    }

    fn ensure_engine_locked<'a>(
        &self,
        state: &'a mut EngineState,
    ) -> Result<&'a mut OwnedEngine, GeneratorError> {
        if state.engine.is_none() {
            if !self.config.model_path.is_file() {
                return Err(GeneratorError::ModelMissing(self.config.model_path.clone()));
            }
            let model_str = self.config.model_path.to_string_lossy();
            let c_model = CString::new(model_str.as_ref()).map_err(|_| {
                GeneratorError::InvalidRequest("model path contains NUL byte".into())
            })?;
            let on_cpu = self.force_cpu.load(Ordering::Acquire);
            let device = if on_cpu {
                "cpu"
            } else {
                self.config.device.as_str()
            };
            let c_device = CString::new(device)
                .map_err(|_| GeneratorError::InvalidRequest("device string contains NUL".into()))?;
            let mut err_buf = [0 as c_char; ERROR_BUF_LEN];
            // SAFETY: valid C strings and writable error buffer.
            let raw = unsafe {
                ffi::drumform_open(
                    c_model.as_ptr(),
                    c_device.as_ptr(),
                    self.config.threads as c_int,
                    err_buf.as_mut_ptr(),
                    err_buf.len(),
                )
            };
            let Some(non_null) = NonNull::new(raw) else {
                return Err(classify_error(c_error_string(&err_buf), on_cpu, false));
            };
            // SAFETY: `non_null` is a live engine handle just returned by `drumform_open`.
            let backend_ptr = unsafe { ffi::drumform_backend(non_null.as_ptr()) };
            state.active_backend = if backend_ptr.is_null() {
                device.to_string()
            } else {
                // SAFETY: `drumform_backend` returns a NUL-terminated string owned by the engine.
                unsafe { CStr::from_ptr(backend_ptr) }
                    .to_string_lossy()
                    .into_owned()
            };
            state.engine = Some(OwnedEngine(non_null));
        }
        Ok(state.engine.as_mut().unwrap())
    }
}

impl NeuralAudioGenerator for NativeDrumformBackend {
    fn backend_name(&self) -> &str {
        "drumform-ggml"
    }

    fn generate(
        &self,
        req: &GenerationRequest,
        cancel: &AtomicBool,
    ) -> Result<GeneratedAudio, GeneratorError> {
        if cancel.load(Ordering::Acquire) {
            return Err(GeneratorError::Cancelled);
        }
        let prepared = build_c_request(req)?;
        let fingerprint = BaseFingerprint::from_request(req);
        let mut state = self.state.lock().unwrap();
        let on_cpu = self.force_cpu.load(Ordering::Acquire);
        let engine = self.ensure_engine_locked(&mut state)?;

        let mut err_buf = [0 as c_char; ERROR_BUF_LEN];
        let cancel_ptr = (cancel as *const AtomicBool).cast_mut().cast::<c_void>();
        // SAFETY: `engine` is exclusively locked, `prepared.raw` borrows live strings/adapter,
        // and `cancel_trampoline` only reads `cancel` during the synchronous `drumform_render` call.
        let hit_ptr = unsafe {
            ffi::drumform_render(
                engine.0.as_ptr(),
                &prepared.raw,
                Some(cancel_trampoline),
                cancel_ptr,
                err_buf.as_mut_ptr(),
                err_buf.len(),
            )
        };
        let Some(hit_nn) = NonNull::new(hit_ptr) else {
            return Err(classify_error(
                c_error_string(&err_buf),
                on_cpu,
                cancel.load(Ordering::Acquire),
            ));
        };
        let owned_hit = OwnedHit(hit_nn);
        // SAFETY: `owned_hit` is live and uniquely owned.
        let audio = hit_to_generated_audio(unsafe { owned_hit.0.as_ref() })?;
        state.last_hit = Some(CachedHit {
            audio_sha256: audio.audio_sha256.clone(),
            base_fingerprint: fingerprint,
            hit: owned_hit,
        });
        Ok(audio)
    }

    fn refinish(
        &self,
        base: &GeneratedAudio,
        req: &GenerationRequest,
    ) -> Result<GeneratedAudio, GeneratorError> {
        let prepared = build_c_request(req)?;
        let fingerprint = BaseFingerprint::from_request(req);
        let mut state = self.state.lock().unwrap();
        let Some(cached) = state.last_hit.as_ref() else {
            return Err(GeneratorError::UnsupportedOp(
                "no cached hit available for drumform_refinish".into(),
            ));
        };
        if cached.audio_sha256 != base.audio_sha256 || cached.base_fingerprint != fingerprint {
            return Err(GeneratorError::UnsupportedOp(
                "request differs from cached drumform hit; full generate required".into(),
            ));
        }

        let mut err_buf = [0 as c_char; ERROR_BUF_LEN];
        // SAFETY: `cached.hit` and `prepared.raw` are live and valid.
        let hit_ptr = unsafe {
            ffi::drumform_refinish(
                cached.hit.0.as_ptr(),
                &prepared.raw,
                err_buf.as_mut_ptr(),
                err_buf.len(),
            )
        };
        let Some(hit_nn) = NonNull::new(hit_ptr) else {
            return Err(classify_error(c_error_string(&err_buf), true, false));
        };
        let owned_hit = OwnedHit(hit_nn);
        // SAFETY: `owned_hit` is live and uniquely owned.
        let audio = hit_to_generated_audio(unsafe { owned_hit.0.as_ref() })?;
        state.last_hit = Some(CachedHit {
            audio_sha256: audio.audio_sha256.clone(),
            base_fingerprint: fingerprint,
            hit: owned_hit,
        });
        Ok(audio)
    }

    fn unload_weights(&self) {
        let mut state = self.state.lock().unwrap();
        state.last_hit = None;
        state.engine = None;
        state.active_backend = "unloaded".to_string();
    }

    fn fallback_to_cpu(&self) -> bool {
        if self.force_cpu.swap(true, Ordering::AcqRel) {
            return false;
        }
        let mut state = self.state.lock().unwrap();
        state.last_hit = None;
        state.engine = None;
        state.active_backend = "cpu".to_string();
        true
    }
}

impl DrumformBackend for NativeDrumformBackend {
    fn config(&self) -> &DrumformConfig {
        &self.config
    }

    fn active_device(&self) -> String {
        self.state.lock().unwrap().active_backend.clone()
    }

    fn control_scale(
        &self,
        instrument: DrumformInstrument,
        control: DrumformControl,
    ) -> Option<DrumformControlScale> {
        let mut state = self.state.lock().unwrap();
        let engine = self.ensure_engine_locked(&mut state).ok()?;
        let mut center = 0.0_f64;
        let mut scale = 0.0_f64;
        // SAFETY: `engine` is live and output pointers are valid.
        let rc = unsafe {
            ffi::drumform_control_scale(
                engine.0.as_ptr(),
                instrument.as_c_int(),
                control.index() as c_int,
                &mut center,
                &mut scale,
            )
        };
        (rc == 0).then_some(DrumformControlScale { center, scale })
    }
}

/// Register the official `manifold/neural-sampler` node backed by [`NativeDrumformBackend`]
/// sharing a single process-wide [`SharedGenWorker`] keyed by model path.
pub fn register_official(
    registry: &mut NodeRegistry,
    config: DrumformConfig,
) -> Result<(), GraphError> {
    let worker_key = format!("drumform:{}", config.model_path.display());
    let idle = Duration::from_secs(config.idle_unload_secs);
    let backend =
        Arc::new(NativeDrumformBackend::new(config).map_err(|_| GraphError::InvalidPreparation)?);
    let worker = SharedGenWorker::acquire(worker_key, backend, idle);
    let factory = NeuralSamplerFactory::with_worker(worker);
    registry.register_or_match(factory)
}

/// Resolve the default `drumform-v1-f16.gguf` model path from `MANIFOLD_DRUMFORM_MODEL`
/// or the standard per-user Manifold models directory.
pub fn resolve_default_model_path() -> Option<std::path::PathBuf> {
    if let Some(raw) = std::env::var_os("MANIFOLD_DRUMFORM_MODEL") {
        let p = std::path::PathBuf::from(raw);
        if p.is_file() {
            return Some(p);
        }
    }
    let filename = crate::DRUMFORM_V1_F16_FILENAME;
    let mut candidates = Vec::new();
    if let Some(xdg) = std::env::var_os("XDG_DATA_HOME") {
        candidates.push(
            std::path::PathBuf::from(xdg)
                .join("manifold")
                .join("models")
                .join(filename),
        );
    }
    if let Some(home) = std::env::var_os("HOME") {
        let home = std::path::PathBuf::from(home);
        candidates.push(
            home.join(".local")
                .join("share")
                .join("manifold")
                .join("models")
                .join(filename),
        );
        candidates.push(
            home.join("Library")
                .join("Application Support")
                .join("Manifold")
                .join("models")
                .join(filename),
        );
    }
    if let Some(local_app_data) = std::env::var_os("LOCALAPPDATA") {
        candidates.push(
            std::path::PathBuf::from(local_app_data)
                .join("Manifold")
                .join("models")
                .join(filename),
        );
    }
    candidates.into_iter().find(|p| p.is_file())
}

/// Register `manifold/neural-sampler` backed by [`NativeDrumformBackend`] when a
/// verified GGUF model is discoverable via `MANIFOLD_DRUMFORM_MODEL` or the user
/// models folder, falling back gracefully to [`NeuralSamplerFactory::model_free`]
/// when no weights file is installed yet.
pub fn register_official_from_env(registry: &mut NodeRegistry) -> Result<(), GraphError> {
    let Some(model_path) = resolve_default_model_path() else {
        return registry.register_or_match(NeuralSamplerFactory::model_free());
    };
    let device = std::env::var("MANIFOLD_DRUMFORM_DEVICE").unwrap_or_default();
    let threads = std::env::var("MANIFOLD_DRUMFORM_THREADS")
        .ok()
        .and_then(|v| v.parse::<i32>().ok())
        .unwrap_or(0);
    let config = DrumformConfig {
        model_path,
        device,
        threads,
        ..DrumformConfig::default()
    };
    match register_official(registry, config) {
        Ok(()) => Ok(()),
        Err(err) => {
            eprintln!(
                "[manifold-drumform] native backend unavailable ({err:?}); falling back to model-free neural-sampler"
            );
            registry.register_or_match(NeuralSamplerFactory::model_free())
        }
    }
}
