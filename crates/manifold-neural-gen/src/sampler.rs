//! Lock-free, real-time-safe `manifold/neural-sampler` (`CustomNode` + `CustomNodeFactory`).
//!
//! Real-time audio thread guarantees inside [`NeuralSamplerNode::process`]:
//! - Zero locks (in real-time mode; offline bounce mode is explicitly opt-in).
//! - Zero heap allocations.
//! - Zero heap deallocations: displaced `Arc<GeneratedAudio>` handles are pushed to a
//!   lock-free retirement queue and dropped strictly on the control/refill thread.
//! - Zero condvar wakeups or file/network I/O.

use std::any::Any;
use std::f64::consts::PI;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
#[cfg(not(target_arch = "wasm32"))]
use std::sync::{Condvar, Mutex};
#[cfg(not(target_arch = "wasm32"))]
use std::thread::{self, JoinHandle};
use std::time::Duration;
#[cfg(not(target_arch = "wasm32"))]
use std::time::Instant;

use crossbeam_queue::ArrayQueue;
use manifold_node::{
    CustomNode, CustomNodeConfig, CustomNodeFactory, CustomNodeSpec, CustomParamSpec,
    CustomPortSpec, CustomProcessCtx, EventKind, GraphError, NodeCapabilities, resource,
};
use serde::Serialize;

#[cfg(not(target_arch = "wasm32"))]
use crate::port::NeuralAudioGenerator;
use crate::port::{GeneratedAudio, GenerationRequest};
use crate::wav_recipe::{DFRM_FOURCC, decode_wav_with_recipe, encode_wav_24bit};
#[cfg(not(target_arch = "wasm32"))]
use crate::worker::{JobHandle, SharedGenWorker};

/// Canonical `manifold-node-v1` type ID for the neural sampler node.
pub const NEURAL_SAMPLER_TYPE_ID: &str = "manifold/neural-sampler";

/// Maximum simultaneous polyphonic voices in [`NeuralSamplerNode`].
pub const MAX_VOICES: usize = 12;

/// Fixed immutable audio slot capacity on the real-time side.
pub const MAX_AUDIO_SLOTS: usize = 16;

/// Number of pre-rendered takes in the "Reload Every Hit" lookahead ring.
pub const LOOKAHEAD_TAKES: usize = 8;

/// Parameter IDs for `manifold/neural-sampler`.
pub const PARAM_GAIN: u32 = 0;
pub const PARAM_TUNE_SEMITONES: u32 = 1;
pub const PARAM_RELOAD_EVERY_HIT: u32 = 2;
pub const PARAM_VARIATION: u32 = 3;
pub const PARAM_TONE_BASS_DB: u32 = 4;
pub const PARAM_TONE_AIR_DB: u32 = 5;
pub const PARAM_WIDTH: u32 = 6;
pub const PARAM_OFFLINE_WAIT: u32 = 7;

const PARAM_COUNT: usize = 8;

/// Command opcode: toggle offline bounce mode (`args = [0.0 | 1.0]`).
pub const CMD_SET_OFFLINE: u32 = 1;
/// Command opcode: trigger an immediate primary hit reload from the current base request.
pub const CMD_RELOAD_NOW: u32 = 2;
/// Command opcode: clear lookahead takes (retiring audio off-thread).
pub const CMD_CLEAR_TAKES: u32 = 3;

/// `resource::OPAQUE_STATE` slot `0`: full `MNS1` state save/restore (params + 24-bit `DFRM` WAV).
pub const RESOURCE_SLOT_STATE: u32 = 0;
/// `resource::OPAQUE_STATE` slot `1`: `GenerationRequest` JSON submit / status + waveform peaks export.
pub const RESOURCE_SLOT_REQUEST: u32 = 1;
/// `resource::OPAQUE_STATE` slot `2`: raw RIFF `.wav` (with optional `DFRM` chunk) import / 24-bit export.
pub const RESOURCE_SLOT_WAV: u32 = 2;

const GEN_STATUS_IDLE: u32 = 0;
#[cfg(not(target_arch = "wasm32"))]
const GEN_STATUS_GENERATING: u32 = 1;
const GEN_STATUS_READY: u32 = 2;
#[cfg(not(target_arch = "wasm32"))]
const GEN_STATUS_ERROR: u32 = 3;
const STATUS_WAVEFORM_BINS: usize = 64;

const SINC_TAPS: usize = 24;
const SINC_HALF: isize = 11;
const SINC_PHASES: usize = 256;
const PENDING_MIDI_CAP: usize = 32;

const OPAQUE_MAGIC: [u8; 4] = *b"MNS1";
const OPAQUE_VERSION: u32 = 1;
const DEFAULT_OFFLINE_WAIT_TIMEOUT: Duration = Duration::from_secs(5);

static NEXT_INSTANCE_ID: AtomicU64 = AtomicU64::new(1);
static NEXT_TAKE_ID: AtomicU64 = AtomicU64::new(1);

/// Build the canonical [`CustomNodeSpec`] for `manifold/neural-sampler`.
pub fn neural_sampler_spec() -> CustomNodeSpec {
    let mut reload_every_hit = CustomParamSpec::float(
        PARAM_RELOAD_EVERY_HIT,
        "reloadEveryHit",
        "Reload Every Hit",
        0.0,
        1.0,
        0.0,
        "",
    );
    reload_every_hit.discrete = true;

    let mut offline_wait = CustomParamSpec::float(
        PARAM_OFFLINE_WAIT,
        "offlineWait",
        "Offline Wait",
        0.0,
        1.0,
        1.0,
        "",
    );
    offline_wait.discrete = true;

    CustomNodeSpec {
        type_id: NEURAL_SAMPLER_TYPE_ID.to_string(),
        display_name: "Neural Sampler".to_string(),
        version: env!("CARGO_PKG_VERSION").to_string(),
        inputs: vec![CustomPortSpec::midi("midi")],
        outputs: vec![CustomPortSpec::audio("out")],
        parameters: vec![
            CustomParamSpec::float(PARAM_GAIN, "gain", "Gain", 0.0, 2.0, 1.0, ""),
            CustomParamSpec::float(
                PARAM_TUNE_SEMITONES,
                "tuneSemitones",
                "Tune",
                -12.0,
                12.0,
                0.0,
                "st",
            ),
            reload_every_hit,
            CustomParamSpec::float(PARAM_VARIATION, "variation", "Variation", 0.0, 1.0, 0.5, ""),
            CustomParamSpec::float(
                PARAM_TONE_BASS_DB,
                "toneBassDb",
                "Tone Bass",
                -12.0,
                12.0,
                0.0,
                "dB",
            ),
            CustomParamSpec::float(
                PARAM_TONE_AIR_DB,
                "toneAirDb",
                "Tone Air",
                -12.0,
                12.0,
                0.0,
                "dB",
            ),
            CustomParamSpec::float(PARAM_WIDTH, "width", "Width", 0.0, 2.0, 1.0, ""),
            offline_wait,
        ],
    }
}

/// Immutable audio payload staged into one real-time slot, paired with an atomic strike counter.
#[derive(Clone, Debug)]
pub struct AudioTake {
    pub take_id: u64,
    pub audio: Arc<GeneratedAudio>,
    /// `0` = unheard take; incremented atomically on the audio thread upon `NoteOn`.
    pub struck: Arc<AtomicU64>,
}

impl AudioTake {
    pub fn new(audio: Arc<GeneratedAudio>) -> Self {
        Self {
            take_id: NEXT_TAKE_ID.fetch_add(1, Ordering::Relaxed),
            audio,
            struck: Arc::new(AtomicU64::new(0)),
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
struct OfflineSync {
    refill_needed: bool,
    take_seq: u64,
}

#[cfg(not(target_arch = "wasm32"))]
struct RefillConfigState {
    base_request: Option<GenerationRequest>,
    take_struck: [Option<Arc<AtomicU64>>; LOOKAHEAD_TAKES],
    in_flight: [bool; LOOKAHEAD_TAKES],
    seed_counter: u64,
    stop: bool,
}

struct SamplerExchange {
    #[cfg(not(target_arch = "wasm32"))]
    instance_id: u64,
    incoming_active: ArrayQueue<AudioTake>,
    incoming_takes: ArrayQueue<(usize, AudioTake)>,
    retired: ArrayQueue<AudioTake>,
    reload_every_hit: AtomicBool,
    variation_bits: AtomicU32,
    clear_takes_flag: AtomicBool,
    gen_status: AtomicU32,
    gen_version: AtomicU32,
    has_backend: bool,
    #[cfg(not(target_arch = "wasm32"))]
    last_error: Mutex<Option<String>>,
    #[cfg(not(target_arch = "wasm32"))]
    offline_lock: Mutex<OfflineSync>,
    #[cfg(not(target_arch = "wasm32"))]
    offline_cv: Condvar,
    #[cfg(not(target_arch = "wasm32"))]
    refill_state: Mutex<RefillConfigState>,
    #[cfg(not(target_arch = "wasm32"))]
    refill_wake: Condvar,
    #[cfg(not(target_arch = "wasm32"))]
    worker: Option<Arc<SharedGenWorker>>,
}

impl SamplerExchange {
    #[cfg(not(target_arch = "wasm32"))]
    fn new(worker: Option<Arc<SharedGenWorker>>) -> Arc<Self> {
        let has_backend = worker.is_some();
        Arc::new(Self {
            instance_id: NEXT_INSTANCE_ID.fetch_add(1, Ordering::Relaxed),
            incoming_active: ArrayQueue::new(MAX_AUDIO_SLOTS),
            incoming_takes: ArrayQueue::new(MAX_AUDIO_SLOTS),
            retired: ArrayQueue::new(MAX_AUDIO_SLOTS * 2),
            reload_every_hit: AtomicBool::new(false),
            variation_bits: AtomicU32::new(0.5_f32.to_bits()),
            clear_takes_flag: AtomicBool::new(false),
            gen_status: AtomicU32::new(GEN_STATUS_IDLE),
            gen_version: AtomicU32::new(0),
            has_backend,
            last_error: Mutex::new(None),
            offline_lock: Mutex::new(OfflineSync {
                refill_needed: false,
                take_seq: 0,
            }),
            offline_cv: Condvar::new(),
            refill_state: Mutex::new(RefillConfigState {
                base_request: None,
                take_struck: std::array::from_fn(|_| None),
                in_flight: [false; LOOKAHEAD_TAKES],
                seed_counter: 0,
                stop: false,
            }),
            refill_wake: Condvar::new(),
            worker,
        })
    }

    #[cfg(target_arch = "wasm32")]
    fn new_model_free() -> Arc<Self> {
        let _ = NEXT_INSTANCE_ID.fetch_add(1, Ordering::Relaxed);
        Arc::new(Self {
            incoming_active: ArrayQueue::new(MAX_AUDIO_SLOTS),
            incoming_takes: ArrayQueue::new(MAX_AUDIO_SLOTS),
            retired: ArrayQueue::new(MAX_AUDIO_SLOTS * 2),
            reload_every_hit: AtomicBool::new(false),
            variation_bits: AtomicU32::new(0.5_f32.to_bits()),
            clear_takes_flag: AtomicBool::new(false),
            gen_status: AtomicU32::new(GEN_STATUS_IDLE),
            gen_version: AtomicU32::new(0),
            has_backend: false,
        })
    }

    fn drain_retired(&self) -> usize {
        let mut count = 0usize;
        while self.retired.pop().is_some() {
            count += 1;
        }
        count
    }

    fn mark_ready(&self) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            *self.last_error.lock().unwrap() = None;
        }
        self.gen_status.store(GEN_STATUS_READY, Ordering::Release);
        self.gen_version.fetch_add(1, Ordering::AcqRel);
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn mark_error(&self, message: String) {
        *self.last_error.lock().unwrap() = Some(message);
        self.gen_status.store(GEN_STATUS_ERROR, Ordering::Release);
        self.gen_version.fetch_add(1, Ordering::AcqRel);
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn notify_take_published(&self) {
        let mut guard = self.offline_lock.lock().unwrap();
        guard.take_seq = guard.take_seq.wrapping_add(1);
        self.offline_cv.notify_all();
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn wake_refill(&self) {
        let mut guard = self.refill_state.lock().unwrap();
        let _ = &mut *guard;
        self.refill_wake.notify_all();
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn request_offline_refill_and_wait(&self, timeout: Duration) -> bool {
        if !self.has_backend {
            return false;
        }
        let deadline = Instant::now() + timeout;
        let seen_seq = {
            let mut guard = self.offline_lock.lock().unwrap();
            guard.refill_needed = true;
            guard.take_seq
        };
        self.wake_refill();

        let mut guard = self.offline_lock.lock().unwrap();
        loop {
            if !self.incoming_takes.is_empty() || guard.take_seq != seen_seq {
                guard.refill_needed = false;
                return true;
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                guard.refill_needed = false;
                return !self.incoming_takes.is_empty();
            }
            let wait_slice = remaining.min(Duration::from_millis(20));
            let (next_guard, _) = self.offline_cv.wait_timeout(guard, wait_slice).unwrap();
            guard = next_guard;
            self.wake_refill();
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
struct RefillThreadGuard {
    exchange: Arc<SamplerExchange>,
    thread: Option<JoinHandle<()>>,
}

#[cfg(not(target_arch = "wasm32"))]
impl RefillThreadGuard {
    fn spawn(exchange: Arc<SamplerExchange>) -> Self {
        let thread_exchange = Arc::clone(&exchange);
        let thread = thread::Builder::new()
            .name("manifold-neural-refill".to_string())
            .spawn(move || refill_loop(thread_exchange))
            .expect("failed to spawn neural sampler refill thread");
        Self {
            exchange,
            thread: Some(thread),
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl Drop for RefillThreadGuard {
    fn drop(&mut self) {
        {
            let mut guard = self.exchange.refill_state.lock().unwrap();
            guard.stop = true;
            self.exchange.refill_wake.notify_all();
        }
        if let Some(worker) = &self.exchange.worker {
            worker.cancel_instance(self.exchange.instance_id);
        }
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
        self.exchange.drain_retired();
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn derive_varied_request(base: &GenerationRequest, seq: u64, variation: f32) -> GenerationRequest {
    let mut req = base.clone();
    let step = seq.wrapping_mul(7_919).wrapping_add(1);
    let spread = (variation.clamp(0.0, 1.0) * 1024.0).round() as u64 + 1;
    let mixed = u64::from(base.seed).wrapping_add(step.wrapping_mul(spread));
    req.seed = (mixed & 0x7FFF_FFFF) as u32;
    if let Some(style) = base.style_seed {
        let style_mixed = u64::from(style).wrapping_add(step.wrapping_mul(17));
        req.style_seed = Some((style_mixed & 0x7FFF_FFFF) as u32);
    }
    req
}

#[cfg(not(target_arch = "wasm32"))]
fn refill_loop(exchange: Arc<SamplerExchange>) {
    let Some(worker) = exchange.worker.clone() else {
        return;
    };

    loop {
        // Always reclaim retired Arc<GeneratedAudio> handles off the audio thread.
        exchange.drain_retired();

        let mut to_submit: Vec<(usize, GenerationRequest)> = Vec::new();
        {
            let mut state = exchange.refill_state.lock().unwrap();
            if state.stop {
                return;
            }
            let reload_on = exchange.reload_every_hit.load(Ordering::Acquire);
            if reload_on && let Some(base) = state.base_request.clone() {
                let variation = f32::from_bits(exchange.variation_bits.load(Ordering::Acquire));
                for slot in 0..LOOKAHEAD_TAKES {
                    if state.in_flight[slot] {
                        continue;
                    }
                    let needs_fill = match &state.take_struck[slot] {
                        None => true,
                        Some(counter) => counter.load(Ordering::Acquire) > 0,
                    };
                    if needs_fill {
                        state.in_flight[slot] = true;
                        state.seed_counter = state.seed_counter.wrapping_add(1);
                        let req = derive_varied_request(&base, state.seed_counter, variation);
                        to_submit.push((slot, req));
                    }
                }
            }
        }

        for (slot, req) in to_submit {
            let ex = Arc::clone(&exchange);
            let coalesce_slot = 1 + slot as u64;
            worker.submit_with_callback(exchange.instance_id, coalesce_slot, req, move |result| {
                ex.drain_retired();
                match result {
                    Ok(audio) => {
                        let take = AudioTake::new(Arc::new(audio));
                        let struck = Arc::clone(&take.struck);
                        {
                            let mut state = ex.refill_state.lock().unwrap();
                            state.in_flight[slot] = false;
                            state.take_struck[slot] = Some(struck);
                        }
                        if let Err((_, displaced)) = ex.incoming_takes.push((slot, take)) {
                            drop(displaced);
                        }
                        ex.notify_take_published();
                    }
                    Err(_) => {
                        let mut state = ex.refill_state.lock().unwrap();
                        state.in_flight[slot] = false;
                        ex.notify_take_published();
                    }
                }
            });
        }

        let state = exchange.refill_state.lock().unwrap();
        if state.stop {
            return;
        }
        let _ = exchange
            .refill_wake
            .wait_timeout(state, Duration::from_millis(5))
            .unwrap();
    }
}

/// Control-thread handle paired with a [`NeuralSamplerNode`] instance.
#[derive(Clone)]
pub struct NeuralSamplerHandle {
    exchange: Arc<SamplerExchange>,
    #[cfg(not(target_arch = "wasm32"))]
    _refill: Option<Arc<RefillThreadGuard>>,
}

impl NeuralSamplerHandle {
    /// Publish a ready [`GeneratedAudio`] as the active hit (draining retired takes off-thread).
    pub fn publish_active(&self, audio: Arc<GeneratedAudio>) -> bool {
        self.exchange.drain_retired();
        let ok = self
            .exchange
            .incoming_active
            .push(AudioTake::new(audio))
            .is_ok();
        if ok {
            self.exchange.mark_ready();
        }
        ok
    }

    /// Publish a ready [`GeneratedAudio`] directly into lookahead ring index `0..8`.
    /// Returns the atomic strike counter (`0` = unheard) if queued.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn publish_take(
        &self,
        ring_index: usize,
        audio: Arc<GeneratedAudio>,
    ) -> Option<Arc<AtomicU64>> {
        if ring_index >= LOOKAHEAD_TAKES {
            return None;
        }
        self.exchange.drain_retired();
        let take = AudioTake::new(audio);
        let struck = Arc::clone(&take.struck);
        {
            let mut state = self.exchange.refill_state.lock().unwrap();
            state.take_struck[ring_index] = Some(Arc::clone(&struck));
            state.in_flight[ring_index] = false;
        }
        if self
            .exchange
            .incoming_takes
            .push((ring_index, take))
            .is_ok()
        {
            self.exchange.notify_take_published();
            Some(struck)
        } else {
            None
        }
    }

    /// Configure the base [`GenerationRequest`] used for primary generation and lookahead refills.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn set_base_request(&self, request: GenerationRequest) {
        {
            let mut state = self.exchange.refill_state.lock().unwrap();
            state.base_request = Some(request);
            for slot in 0..LOOKAHEAD_TAKES {
                state.take_struck[slot] = None;
                state.in_flight[slot] = false;
            }
        }
        self.exchange.wake_refill();
    }

    /// Enable automatic background 8-take lookahead refills for `base_request`.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn enable_lookahead_refill(&self, base_request: GenerationRequest) {
        self.exchange
            .reload_every_hit
            .store(true, Ordering::Release);
        self.set_base_request(base_request);
    }

    /// Submit an immediate generation job for `request` on the attached [`SharedGenWorker`]
    /// and publish the finished audio into the sampler's active slot automatically.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn request_generate(&self, request: GenerationRequest) -> Option<JobHandle> {
        let worker = self.exchange.worker.as_ref()?;
        {
            let mut state = self.exchange.refill_state.lock().unwrap();
            state.base_request = Some(request.clone());
        }
        self.exchange
            .gen_status
            .store(GEN_STATUS_GENERATING, Ordering::Release);
        let ex = Arc::clone(&self.exchange);
        let handle =
            worker.submit_observed(self.exchange.instance_id, 0, request, move |outcome| {
                ex.drain_retired();
                match outcome {
                    Ok(audio) => {
                        let _ = ex
                            .incoming_active
                            .push(AudioTake::new(Arc::new(audio.clone())));
                        ex.mark_ready();
                    }
                    Err(err) => {
                        ex.mark_error(err.to_string());
                    }
                }
            });
        Some(handle)
    }

    /// Explicitly drain and drop all retired [`AudioTake`] handles off the audio thread.
    pub fn drain_retired(&self) -> usize {
        self.exchange.drain_retired()
    }

    /// Current number of retired handles queued for off-thread drop.
    pub fn retired_count(&self) -> usize {
        self.exchange.retired.len()
    }

    /// Whether a generation worker backend is attached.
    pub fn has_backend(&self) -> bool {
        self.exchange.has_backend
    }
}

/// 24-tap × 256-phase Blackman-windowed sinc interpolation table built once in `prepare()`.
struct SincTable {
    phases: Box<[[f32; SINC_TAPS]; SINC_PHASES]>,
}

impl SincTable {
    fn build() -> Self {
        let mut table = vec![[0.0f32; SINC_TAPS]; SINC_PHASES];
        let cutoff = 0.96_f64;
        for (phase, row) in table.iter_mut().enumerate() {
            let frac = phase as f64 / SINC_PHASES as f64;
            let mut sum = 0.0_f64;
            let mut tmp = [0.0_f64; SINC_TAPS];
            for (k, val) in tmp.iter_mut().enumerate() {
                let x = (k as f64 - SINC_HALF as f64) - frac;
                let w_pos = (x + (SINC_TAPS as f64 * 0.5)) / (SINC_TAPS as f64);
                let window = if (0.0..=1.0).contains(&w_pos) {
                    0.42 - 0.5 * (2.0 * PI * w_pos).cos() + 0.08 * (4.0 * PI * w_pos).cos()
                } else {
                    0.0
                };
                let sx = cutoff * x;
                let sinc = if sx.abs() < 1e-12 {
                    1.0
                } else {
                    (PI * sx).sin() / (PI * sx)
                };
                let coeff = sinc * cutoff * window;
                *val = coeff;
                sum += coeff;
            }
            let inv_sum = if sum.abs() > 1e-12 { 1.0 / sum } else { 1.0 };
            for (dst, &src) in row.iter_mut().zip(&tmp) {
                *dst = (src * inv_sum) as f32;
            }
        }
        let boxed_slice = table.into_boxed_slice();
        // Safe fixed-size array conversion with zero unsafe code.
        let phases: Box<[[f32; SINC_TAPS]; SINC_PHASES]> = boxed_slice
            .try_into()
            .expect("sinc table phase count mismatch");
        Self { phases }
    }

    #[inline]
    fn sample_stereo(&self, audio: &GeneratedAudio, pos: f64) -> (f32, f32) {
        let frames = audio.frames();
        if frames == 0 {
            return (0.0, 0.0);
        }
        let base_idx = pos.floor() as isize;
        let frac = (pos - base_idx as f64).clamp(0.0, 0.999_999);
        let phase_f = frac * (SINC_PHASES as f64);
        let phase0 = (phase_f as usize).min(SINC_PHASES - 1);
        let phase1 = (phase0 + 1).min(SINC_PHASES - 1);
        let alpha = (phase_f - phase0 as f64) as f32;
        let taps0 = &self.phases[phase0];
        let taps1 = &self.phases[phase1];

        let samples = &audio.samples;
        let ch = usize::from(audio.channels);
        let mut acc_l = 0.0_f32;
        let mut acc_r = 0.0_f32;

        for k in 0..SINC_TAPS {
            let idx = base_idx + (k as isize - SINC_HALF);
            if idx < 0 || (idx as usize) >= frames {
                continue;
            }
            let w = taps0[k] + alpha * (taps1[k] - taps0[k]);
            let i = idx as usize;
            if ch == 1 {
                let s = samples[i];
                acc_l += s * w;
                acc_r += s * w;
            } else {
                let off = i * 2;
                acc_l += samples[off] * w;
                acc_r += samples[off + 1] * w;
            }
        }
        (acc_l, acc_r)
    }
}

#[derive(Clone, Copy, Default)]
struct StereoBiquad {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    z1_l: f32,
    z2_l: f32,
    z1_r: f32,
    z2_r: f32,
}

impl StereoBiquad {
    fn reset(&mut self) {
        self.z1_l = 0.0;
        self.z2_l = 0.0;
        self.z1_r = 0.0;
        self.z2_r = 0.0;
    }

    fn set_low_shelf(&mut self, sample_rate: f32, freq_hz: f32, gain_db: f32) {
        let sr = f64::from(sample_rate.max(8000.0));
        let f0 = f64::from(freq_hz).clamp(20.0, sr * 0.45);
        let a = 10.0_f64.powf(f64::from(gain_db) / 40.0);
        let w0 = 2.0 * PI * f0 / sr;
        let cos_w0 = w0.cos();
        let sin_w0 = w0.sin();
        let alpha = sin_w0 * 0.5 * 2.0_f64.sqrt();
        let two_sqrt_a_alpha = 2.0 * a.sqrt() * alpha;

        let b0 = a * ((a + 1.0) - (a - 1.0) * cos_w0 + two_sqrt_a_alpha);
        let b1 = 2.0 * a * ((a - 1.0) - (a + 1.0) * cos_w0);
        let b2 = a * ((a + 1.0) - (a - 1.0) * cos_w0 - two_sqrt_a_alpha);
        let a0 = (a + 1.0) + (a - 1.0) * cos_w0 + two_sqrt_a_alpha;
        let a1 = -2.0 * ((a - 1.0) + (a + 1.0) * cos_w0);
        let a2 = (a + 1.0) + (a - 1.0) * cos_w0 - two_sqrt_a_alpha;
        let inv_a0 = 1.0 / a0;

        self.b0 = (b0 * inv_a0) as f32;
        self.b1 = (b1 * inv_a0) as f32;
        self.b2 = (b2 * inv_a0) as f32;
        self.a1 = (a1 * inv_a0) as f32;
        self.a2 = (a2 * inv_a0) as f32;
    }

    fn set_high_shelf(&mut self, sample_rate: f32, freq_hz: f32, gain_db: f32) {
        let sr = f64::from(sample_rate.max(8000.0));
        let f0 = f64::from(freq_hz).clamp(20.0, sr * 0.45);
        let a = 10.0_f64.powf(f64::from(gain_db) / 40.0);
        let w0 = 2.0 * PI * f0 / sr;
        let cos_w0 = w0.cos();
        let sin_w0 = w0.sin();
        let alpha = sin_w0 * 0.5 * 2.0_f64.sqrt();
        let two_sqrt_a_alpha = 2.0 * a.sqrt() * alpha;

        let b0 = a * ((a + 1.0) + (a - 1.0) * cos_w0 + two_sqrt_a_alpha);
        let b1 = -2.0 * a * ((a - 1.0) + (a + 1.0) * cos_w0);
        let b2 = a * ((a + 1.0) + (a - 1.0) * cos_w0 - two_sqrt_a_alpha);
        let a0 = (a + 1.0) - (a - 1.0) * cos_w0 + two_sqrt_a_alpha;
        let a1 = 2.0 * ((a - 1.0) - (a + 1.0) * cos_w0);
        let a2 = (a + 1.0) - (a - 1.0) * cos_w0 - two_sqrt_a_alpha;
        let inv_a0 = 1.0 / a0;

        self.b0 = (b0 * inv_a0) as f32;
        self.b1 = (b1 * inv_a0) as f32;
        self.b2 = (b2 * inv_a0) as f32;
        self.a1 = (a1 * inv_a0) as f32;
        self.a2 = (a2 * inv_a0) as f32;
    }

    #[inline]
    fn process_frame(&mut self, l: f32, r: f32) -> (f32, f32) {
        let out_l = self.b0 * l + self.z1_l;
        self.z1_l = self.b1 * l - self.a1 * out_l + self.z2_l;
        self.z2_l = self.b2 * l - self.a2 * out_l;

        let out_r = self.b0 * r + self.z1_r;
        self.z1_r = self.b1 * r - self.a1 * out_r + self.z2_r;
        self.z2_r = self.b2 * r - self.a2 * out_r;
        (out_l, out_r)
    }
}

#[derive(Clone, Copy, Default)]
struct Voice {
    active: bool,
    slot_idx: usize,
    pos: f64,
    vel_gain: f32,
    age: u64,
}

/// Real-time lock-free `manifold/neural-sampler` DSP node.
pub struct NeuralSamplerNode {
    sample_rate: f32,
    sinc: SincTable,
    exchange: Arc<SamplerExchange>,
    #[cfg(not(target_arch = "wasm32"))]
    _refill: Option<Arc<RefillThreadGuard>>,

    // Fixed 16-slot immutable audio pool owned exclusively by the audio thread.
    // Displaced takes are pushed to `exchange.retired` and dropped strictly off-thread.
    slots: [Option<AudioTake>; MAX_AUDIO_SLOTS],
    active_slot: Option<usize>,
    lookahead_slots: [Option<usize>; LOOKAHEAD_TAKES],
    rr_cursor: usize,

    voices: [Voice; MAX_VOICES],
    voice_age_seq: u64,
    pending_events: [EventKind; PENDING_MIDI_CAP],
    pending_event_len: usize,

    // Parameters (0..8)
    gain: f32,
    tune_semitones: f32,
    reload_every_hit: f32,
    variation: f32,
    tone_bass_db: f32,
    tone_air_db: f32,
    width: f32,
    offline_wait: f32,

    // Instant post-finisher filter state
    bass_shelf: StereoBiquad,
    air_shelf: StereoBiquad,

    // Offline bounce toggle & telemetry
    is_offline: bool,
    offline_wait_timeout: Duration,
    last_peak: f32,
    last_played_take_id: Option<u64>,
}

impl NeuralSamplerNode {
    #[cfg(not(target_arch = "wasm32"))]
    fn new(sample_rate: f32, worker: Option<Arc<SharedGenWorker>>) -> (Self, NeuralSamplerHandle) {
        let exchange = SamplerExchange::new(worker);
        let refill = if exchange.has_backend {
            Some(Arc::new(RefillThreadGuard::spawn(Arc::clone(&exchange))))
        } else {
            None
        };
        let handle = NeuralSamplerHandle {
            exchange: Arc::clone(&exchange),
            _refill: refill.clone(),
        };
        Self::finish_new(sample_rate, exchange, refill, handle)
    }

    #[cfg(target_arch = "wasm32")]
    fn new_model_free(sample_rate: f32) -> (Self, NeuralSamplerHandle) {
        let exchange = SamplerExchange::new_model_free();
        let handle = NeuralSamplerHandle {
            exchange: Arc::clone(&exchange),
        };
        Self::finish_new(sample_rate, exchange, handle)
    }

    fn finish_new(
        sample_rate: f32,
        exchange: Arc<SamplerExchange>,
        #[cfg(not(target_arch = "wasm32"))] refill: Option<Arc<RefillThreadGuard>>,
        handle: NeuralSamplerHandle,
    ) -> (Self, NeuralSamplerHandle) {
        let mut bass_shelf = StereoBiquad::default();
        bass_shelf.set_low_shelf(sample_rate, 120.0, 0.0);
        let mut air_shelf = StereoBiquad::default();
        air_shelf.set_high_shelf(sample_rate, 8_000.0, 0.0);

        let node = Self {
            sample_rate,
            sinc: SincTable::build(),
            exchange,
            #[cfg(not(target_arch = "wasm32"))]
            _refill: refill,
            slots: std::array::from_fn(|_| None),
            active_slot: None,
            lookahead_slots: [None; LOOKAHEAD_TAKES],
            rr_cursor: 0,
            voices: [Voice::default(); MAX_VOICES],
            voice_age_seq: 0,
            pending_events: [EventKind::AllNotesOff; PENDING_MIDI_CAP],
            pending_event_len: 0,
            gain: 1.0,
            tune_semitones: 0.0,
            reload_every_hit: 0.0,
            variation: 0.5,
            tone_bass_db: 0.0,
            tone_air_db: 0.0,
            width: 1.0,
            offline_wait: 1.0,
            bass_shelf,
            air_shelf,
            is_offline: false,
            offline_wait_timeout: DEFAULT_OFFLINE_WAIT_TIMEOUT,
            last_peak: 0.0,
            last_played_take_id: None,
        };
        (node, handle)
    }

    /// Enable or disable offline bounce mode (in offline mode, `reloadEveryHit` waits boundedly
    /// for a unique unheard take when the 8-take lookahead ring drains).
    pub fn set_offline(&mut self, offline: bool) {
        self.is_offline = offline;
    }

    /// Whether offline bounce mode is enabled.
    pub fn is_offline(&self) -> bool {
        self.is_offline
    }

    /// Configure the bounded timeout used when waiting for unique takes in offline bounce mode.
    pub fn set_offline_wait_timeout(&mut self, timeout: Duration) {
        self.offline_wait_timeout = timeout;
    }

    /// Inspect the currently active audio buffer (off-callback / testing helper).
    pub fn active_audio(&self) -> Option<&GeneratedAudio> {
        let idx = self
            .active_slot
            .or_else(|| self.lookahead_slots.iter().flatten().next().copied())?;
        self.slots[idx].as_ref().map(|t| t.audio.as_ref())
    }

    /// Take ID triggered by the most recent `NoteOn`, if any.
    pub fn last_played_take_id(&self) -> Option<u64> {
        self.last_played_take_id
    }

    #[inline]
    fn is_slot_pinned(&self, idx: usize) -> bool {
        self.active_slot == Some(idx) || self.lookahead_slots.contains(&Some(idx))
    }

    #[inline]
    fn is_slot_used_by_voice(&self, idx: usize) -> bool {
        self.voices.iter().any(|v| v.active && v.slot_idx == idx)
    }

    /// Sweep unpinned, unreferenced audio slots into the off-thread retirement queue.
    /// Never drops an `AudioTake` on the audio thread: if `retired` is full, the slot is kept.
    #[inline]
    fn sweep_unused_slots_rt(&mut self) {
        for idx in 0..MAX_AUDIO_SLOTS {
            if self.slots[idx].is_some()
                && !self.is_slot_pinned(idx)
                && !self.is_slot_used_by_voice(idx)
                && let Some(old) = self.slots[idx].take()
                && let Err(returned) = self.exchange.retired.push(old)
            {
                self.slots[idx] = Some(returned);
                break;
            }
        }
    }

    #[inline]
    fn find_free_slot_rt(&mut self) -> Option<usize> {
        if let Some(idx) = self.slots.iter().position(Option::is_none) {
            return Some(idx);
        }
        self.sweep_unused_slots_rt();
        self.slots.iter().position(Option::is_none)
    }

    /// Ingest queued primary hits and lookahead takes without allocating or dropping `Arc`s.
    #[inline]
    fn sync_incoming_rt(&mut self) {
        if self.exchange.clear_takes_flag.swap(false, Ordering::AcqRel) {
            self.lookahead_slots = [None; LOOKAHEAD_TAKES];
        }
        self.sweep_unused_slots_rt();

        while !self.exchange.incoming_active.is_empty() {
            let Some(free_idx) = self.find_free_slot_rt() else {
                break;
            };
            let Some(take) = self.exchange.incoming_active.pop() else {
                break;
            };
            self.slots[free_idx] = Some(take);
            self.active_slot = Some(free_idx);
            self.sweep_unused_slots_rt();
        }

        while !self.exchange.incoming_takes.is_empty() {
            let Some(free_idx) = self.find_free_slot_rt() else {
                break;
            };
            let Some((ring_idx, take)) = self.exchange.incoming_takes.pop() else {
                break;
            };
            if ring_idx < LOOKAHEAD_TAKES {
                self.slots[free_idx] = Some(take);
                let prev = self.lookahead_slots[ring_idx].replace(free_idx);
                if self.active_slot.is_none() || (prev.is_some() && self.active_slot == prev) {
                    self.active_slot = Some(free_idx);
                }
                self.sweep_unused_slots_rt();
            } else if let Err(returned) = self.exchange.retired.push(take) {
                self.slots[free_idx] = Some(returned);
            }
        }
    }

    #[inline]
    fn find_unheard_lookahead(&self) -> Option<(usize, usize)> {
        for step in 0..LOOKAHEAD_TAKES {
            let ring = (self.rr_cursor + step) % LOOKAHEAD_TAKES;
            if let Some(slot_idx) = self.lookahead_slots[ring]
                && let Some(take) = self.slots[slot_idx].as_ref()
                && take.struck.load(Ordering::Acquire) == 0
            {
                return Some((ring, slot_idx));
            }
        }
        None
    }

    #[inline]
    fn find_any_lookahead(&self) -> Option<(usize, usize)> {
        for step in 0..LOOKAHEAD_TAKES {
            let ring = (self.rr_cursor + step) % LOOKAHEAD_TAKES;
            if let Some(slot_idx) = self.lookahead_slots[ring]
                && self.slots[slot_idx].is_some()
            {
                return Some((ring, slot_idx));
            }
        }
        None
    }

    fn select_slot_for_note_on(&mut self) -> Option<usize> {
        if self.reload_every_hit >= 0.5 {
            if let Some((ring, slot_idx)) = self.find_unheard_lookahead() {
                if let Some(take) = self.slots[slot_idx].as_ref() {
                    take.struck.fetch_add(1, Ordering::AcqRel);
                }
                self.rr_cursor = (ring + 1) % LOOKAHEAD_TAKES;
                self.active_slot = Some(slot_idx);
                return Some(slot_idx);
            }

            // Offline bounce mode: wait boundedly for the worker to publish a fresh unique take.
            #[cfg(not(target_arch = "wasm32"))]
            if self.is_offline && self.offline_wait >= 0.5 && self.exchange.has_backend {
                let deadline = Instant::now() + self.offline_wait_timeout;
                loop {
                    self.sync_incoming_rt();
                    if let Some((ring, slot_idx)) = self.find_unheard_lookahead() {
                        if let Some(take) = self.slots[slot_idx].as_ref() {
                            take.struck.fetch_add(1, Ordering::AcqRel);
                        }
                        self.rr_cursor = (ring + 1) % LOOKAHEAD_TAKES;
                        self.active_slot = Some(slot_idx);
                        return Some(slot_idx);
                    }
                    let remaining = deadline.saturating_duration_since(Instant::now());
                    if remaining.is_zero() {
                        break;
                    }
                    // Free an oldest voice slot if all 16 slots are currently occupied in offline mode.
                    if self.slots.iter().all(Option::is_some) {
                        self.free_oldest_voice_slot_offline();
                    }
                    let _ = self.exchange.request_offline_refill_and_wait(remaining);
                }
            }

            // Real-time fallback (or offline wait disabled/timed out): cycle deterministically
            // over ready takes without blocking, locking, or waking any condvar.
            if let Some((ring, slot_idx)) = self.find_any_lookahead() {
                if let Some(take) = self.slots[slot_idx].as_ref() {
                    take.struck.fetch_add(1, Ordering::AcqRel);
                }
                self.rr_cursor = (ring + 1) % LOOKAHEAD_TAKES;
                self.active_slot = Some(slot_idx);
                return Some(slot_idx);
            }
        }

        self.active_slot
            .or_else(|| self.find_any_lookahead().map(|(_, s)| s))
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn free_oldest_voice_slot_offline(&mut self) {
        let mut oldest: Option<(usize, u64)> = None;
        for (i, voice) in self.voices.iter().enumerate() {
            if voice.active && !self.is_slot_pinned(voice.slot_idx) {
                match oldest {
                    None => oldest = Some((i, voice.age)),
                    Some((_, best_age)) if voice.age < best_age => oldest = Some((i, voice.age)),
                    _ => {}
                }
            }
        }
        if let Some((voice_idx, _)) = oldest {
            self.voices[voice_idx].active = false;
            self.sweep_unused_slots_rt();
        }
    }

    #[inline]
    fn trigger_note(&mut self, vel_gain: f32) {
        let Some(slot_idx) = self.select_slot_for_note_on() else {
            return;
        };
        let Some(take) = self.slots[slot_idx].as_ref() else {
            return;
        };
        if take.audio.frames() == 0 {
            return;
        }
        let onset = take
            .audio
            .onset_frame
            .min(take.audio.frames().saturating_sub(1));
        let take_id = take.take_id;

        let voice_idx = if let Some(idx) = self.voices.iter().position(|v| !v.active) {
            idx
        } else {
            // Steal the oldest active voice.
            self.voices
                .iter()
                .enumerate()
                .min_by_key(|(_, v)| v.age)
                .map_or(0, |(i, _)| i)
        };

        self.voice_age_seq = self.voice_age_seq.wrapping_add(1);
        self.voices[voice_idx] = Voice {
            active: true,
            slot_idx,
            pos: onset as f64,
            vel_gain,
            age: self.voice_age_seq,
        };
        self.last_played_take_id = Some(take_id);
    }

    fn param_array(&self) -> [f32; PARAM_COUNT] {
        [
            self.gain,
            self.tune_semitones,
            self.reload_every_hit,
            self.variation,
            self.tone_bass_db,
            self.tone_air_db,
            self.width,
            self.offline_wait,
        ]
    }

    fn encode_opaque_state(&self) -> Option<Vec<u8>> {
        let wav_bytes = if let Some(audio) = self.active_audio() {
            encode_wav_24bit(audio, Some(DFRM_FOURCC)).ok()?
        } else {
            Vec::new()
        };
        let wav_len = u32::try_from(wav_bytes.len()).ok()?;
        let params = self.param_array();

        let mut out = Vec::with_capacity(16 + PARAM_COUNT * 4 + wav_bytes.len());
        out.extend_from_slice(&OPAQUE_MAGIC);
        out.extend_from_slice(&OPAQUE_VERSION.to_le_bytes());
        out.extend_from_slice(&(PARAM_COUNT as u32).to_le_bytes());
        for &val in &params {
            out.extend_from_slice(&val.to_le_bytes());
        }
        out.extend_from_slice(&wav_len.to_le_bytes());
        out.extend_from_slice(&wav_bytes);
        Some(out)
    }

    fn decode_opaque_state(&mut self, bytes: &[u8]) -> bool {
        if bytes.len() < 16 || bytes[0..4] != OPAQUE_MAGIC {
            return false;
        }
        let version = u32::from_le_bytes(bytes[4..8].try_into().unwrap());
        if version != OPAQUE_VERSION {
            return false;
        }
        let param_count = u32::from_le_bytes(bytes[8..12].try_into().unwrap()) as usize;
        let params_end = match 12usize.checked_add(param_count.saturating_mul(4)) {
            Some(end) if end + 4 <= bytes.len() => end,
            _ => return false,
        };
        let wav_len =
            u32::from_le_bytes(bytes[params_end..params_end + 4].try_into().unwrap()) as usize;
        let wav_start = params_end + 4;
        let Some(wav_end) = wav_start.checked_add(wav_len) else {
            return false;
        };
        if wav_end > bytes.len() {
            return false;
        }

        let decoded_audio = if wav_len > 0 {
            match decode_wav_with_recipe(&bytes[wav_start..wav_end], DFRM_FOURCC) {
                Ok((audio, _)) => Some(Arc::new(audio)),
                Err(_) => return false,
            }
        } else {
            None
        };

        for id in 0..param_count.min(PARAM_COUNT) {
            let off = 12 + id * 4;
            let val = f32::from_le_bytes(bytes[off..off + 4].try_into().unwrap());
            let _ = self.set_parameter(id as u32, val);
        }

        // Control-thread state load: install immutable audio directly and retire any prior slot.
        for voice in &mut self.voices {
            voice.active = false;
        }
        self.lookahead_slots = [None; LOOKAHEAD_TAKES];
        self.active_slot = None;
        self.slots.fill(None);
        self.exchange.drain_retired();

        if let Some(audio) = decoded_audio {
            self.slots[0] = Some(AudioTake::new(audio));
            self.active_slot = Some(0);
            self.exchange.mark_ready();
        }
        true
    }

    fn install_wav_bytes(&mut self, bytes: &[u8]) -> bool {
        let Ok((audio, _)) = decode_wav_with_recipe(bytes, DFRM_FOURCC) else {
            return false;
        };
        let take = AudioTake::new(Arc::new(audio));
        if self.exchange.incoming_active.push(take).is_ok() {
            self.sync_incoming_rt();
            self.exchange.drain_retired();
            self.exchange.mark_ready();
            true
        } else {
            false
        }
    }

    fn submit_request_json(&mut self, bytes: &[u8]) -> bool {
        let Ok(req) = serde_json::from_slice::<GenerationRequest>(bytes) else {
            return false;
        };
        #[cfg(not(target_arch = "wasm32"))]
        {
            let Some(worker) = &self.exchange.worker else {
                return false;
            };
            {
                let mut state = self.exchange.refill_state.lock().unwrap();
                state.base_request = Some(req.clone());
                for slot in 0..LOOKAHEAD_TAKES {
                    state.take_struck[slot] = None;
                    state.in_flight[slot] = false;
                }
            }
            self.exchange
                .gen_status
                .store(GEN_STATUS_GENERATING, Ordering::Release);
            let ex = Arc::clone(&self.exchange);
            worker.submit_with_callback(self.exchange.instance_id, 0, req, move |res| {
                ex.drain_retired();
                match res {
                    Ok(audio) => {
                        let _ = ex.incoming_active.push(AudioTake::new(Arc::new(audio)));
                        ex.mark_ready();
                    }
                    Err(err) => {
                        ex.mark_error(err.to_string());
                    }
                }
            });
            self.exchange.wake_refill();
            true
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = req;
            false
        }
    }

    fn export_status_json(&self) -> Option<Vec<u8>> {
        #[derive(Serialize)]
        #[serde(rename_all = "camelCase")]
        struct StatusSnapshot<'a> {
            has_backend: bool,
            backend: &'a str,
            status: u32,
            version: u32,
            error: Option<String>,
            ready_takes: usize,
            active_voices: usize,
            sample_rate: u32,
            frames: usize,
            onset_frame: usize,
            audio_sha256: &'a str,
            recipe: &'a str,
            peaks: Vec<f32>,
        }

        let ready_takes = self
            .lookahead_slots
            .iter()
            .flatten()
            .filter(|&&idx| {
                self.slots[idx]
                    .as_ref()
                    .is_some_and(|t| t.struck.load(Ordering::Acquire) == 0)
            })
            .count();
        let active_voices = self.voices.iter().filter(|v| v.active).count();

        #[cfg(not(target_arch = "wasm32"))]
        let backend_name: &str = self
            .exchange
            .worker
            .as_ref()
            .map_or("model-free", |w| w.backend_name());
        #[cfg(target_arch = "wasm32")]
        let backend_name: &str = "model-free";

        #[cfg(not(target_arch = "wasm32"))]
        let error = self.exchange.last_error.lock().unwrap().clone();
        #[cfg(target_arch = "wasm32")]
        let error: Option<String> = None;

        let (sample_rate, frames, onset_frame, audio_sha256, recipe, peaks) =
            if let Some(audio) = self.active_audio() {
                let total_frames = audio.frames();
                let ch = usize::from(audio.channels).max(1);
                let mut peaks = Vec::with_capacity(STATUS_WAVEFORM_BINS);
                if total_frames > 0 {
                    for bin in 0..STATUS_WAVEFORM_BINS {
                        let f0 = (bin * total_frames) / STATUS_WAVEFORM_BINS;
                        let f1 = (((bin + 1) * total_frames) / STATUS_WAVEFORM_BINS)
                            .max(f0 + 1)
                            .min(total_frames);
                        let mut p = 0.0_f32;
                        for frame in f0..f1 {
                            let base = frame * ch;
                            for c in 0..ch {
                                if let Some(&s) = audio.samples.get(base + c) {
                                    p = p.max(s.abs());
                                }
                            }
                        }
                        peaks.push((p * 10_000.0).round() / 10_000.0);
                    }
                }
                (
                    audio.sample_rate,
                    total_frames,
                    audio.onset_frame,
                    audio.audio_sha256.as_str(),
                    audio.recipe_json.as_str(),
                    peaks,
                )
            } else {
                (0, 0, 0, "", "", Vec::new())
            };

        serde_json::to_vec(&StatusSnapshot {
            has_backend: self.exchange.has_backend,
            backend: backend_name,
            status: self.exchange.gen_status.load(Ordering::Acquire),
            version: self.exchange.gen_version.load(Ordering::Acquire),
            error,
            ready_takes,
            active_voices,
            sample_rate,
            frames,
            onset_frame,
            audio_sha256,
            recipe,
            peaks,
        })
        .ok()
    }
}

impl CustomNode for NeuralSamplerNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        self.sync_incoming_rt();

        // Dispatch queued MIDI events (zero allocation).
        let pending_count = self.pending_event_len;
        self.pending_event_len = 0;
        for idx in 0..pending_count {
            match self.pending_events[idx] {
                EventKind::NoteOn { velocity, .. } if velocity > 0 => {
                    let vel = f32::from(velocity) / 127.0;
                    self.trigger_note(vel);
                }
                EventKind::NoteOnId { velocity, .. } if velocity > 0.0 => {
                    self.trigger_note(velocity.clamp(0.0, 1.0));
                }
                EventKind::Panic => {
                    for voice in &mut self.voices {
                        voice.active = false;
                    }
                }
                _ => {}
            }
        }

        let frames = ctx.frames();
        let Some([out_l, out_r]) = ctx.output_audio(0) else {
            return;
        };
        out_l[..frames].fill(0.0);
        out_r[..frames].fill(0.0);

        let pitch_ratio = 2.0_f64.powf(f64::from(self.tune_semitones) / 12.0);
        let host_sr = f64::from(self.sample_rate.max(1.0));

        for voice in &mut self.voices {
            if !voice.active {
                continue;
            }
            let Some(take) = self.slots[voice.slot_idx].as_ref() else {
                voice.active = false;
                continue;
            };
            let audio = take.audio.as_ref();
            let total_frames = audio.frames();
            if total_frames == 0 {
                voice.active = false;
                continue;
            }
            let step = (f64::from(audio.sample_rate) / host_sr) * pitch_ratio;
            let vel = voice.vel_gain;
            let ch = usize::from(audio.channels);
            let samples = &audio.samples;

            if (step - 1.0).abs() < 1e-9 && voice.pos.fract() == 0.0 {
                // Bit-exact fast path at native sample rate and 0 semitones transposition.
                let mut idx = voice.pos as usize;
                for frame in 0..frames {
                    if idx >= total_frames {
                        voice.active = false;
                        break;
                    }
                    if ch == 1 {
                        let s = samples[idx] * vel;
                        out_l[frame] += s;
                        out_r[frame] += s;
                    } else {
                        let off = idx * 2;
                        out_l[frame] += samples[off] * vel;
                        out_r[frame] += samples[off + 1] * vel;
                    }
                    idx += 1;
                }
                voice.pos = idx as f64;
                if idx >= total_frames {
                    voice.active = false;
                }
            } else {
                for frame in 0..frames {
                    if voice.pos >= total_frames as f64 {
                        voice.active = false;
                        break;
                    }
                    let (sl, sr) = self.sinc.sample_stereo(audio, voice.pos);
                    out_l[frame] += sl * vel;
                    out_r[frame] += sr * vel;
                    voice.pos += step;
                }
                if voice.pos >= total_frames as f64 {
                    voice.active = false;
                }
            }
        }

        // Instant DSP post-finisher (transparent bypass at default neutral settings).
        let use_bass = self.tone_bass_db.abs() > 1e-4;
        let use_air = self.tone_air_db.abs() > 1e-4;
        let use_width = (self.width - 1.0).abs() > 1e-6;
        let use_gain = (self.gain - 1.0).abs() > 1e-6;
        let width = self.width;
        let gain = self.gain;

        let mut peak = 0.0_f32;
        for frame in 0..frames {
            let mut l = out_l[frame];
            let mut r = out_r[frame];
            if use_bass {
                (l, r) = self.bass_shelf.process_frame(l, r);
            }
            if use_air {
                (l, r) = self.air_shelf.process_frame(l, r);
            }
            if use_width {
                let mid = 0.5 * (l + r);
                let side = 0.5 * (l - r) * width;
                l = mid + side;
                r = mid - side;
            }
            if use_gain {
                l *= gain;
                r *= gain;
            }
            out_l[frame] = l;
            out_r[frame] = r;
            peak = peak.max(l.abs()).max(r.abs());
        }
        self.last_peak = peak;
        self.sweep_unused_slots_rt();
    }

    fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        match id {
            PARAM_GAIN => self.gain = value.clamp(0.0, 2.0),
            PARAM_TUNE_SEMITONES => self.tune_semitones = value.clamp(-12.0, 12.0),
            PARAM_RELOAD_EVERY_HIT => {
                let snapped = if value >= 0.5 { 1.0 } else { 0.0 };
                self.reload_every_hit = snapped;
                self.exchange
                    .reload_every_hit
                    .store(snapped >= 0.5, Ordering::Release);
            }
            PARAM_VARIATION => {
                let clamped = value.clamp(0.0, 1.0);
                self.variation = clamped;
                self.exchange
                    .variation_bits
                    .store(clamped.to_bits(), Ordering::Release);
            }
            PARAM_TONE_BASS_DB => {
                let clamped = value.clamp(-12.0, 12.0);
                if (clamped - self.tone_bass_db).abs() > 1e-6 {
                    self.tone_bass_db = clamped;
                    self.bass_shelf
                        .set_low_shelf(self.sample_rate, 120.0, clamped);
                }
            }
            PARAM_TONE_AIR_DB => {
                let clamped = value.clamp(-12.0, 12.0);
                if (clamped - self.tone_air_db).abs() > 1e-6 {
                    self.tone_air_db = clamped;
                    self.air_shelf
                        .set_high_shelf(self.sample_rate, 8_000.0, clamped);
                }
            }
            PARAM_WIDTH => self.width = value.clamp(0.0, 2.0),
            PARAM_OFFLINE_WAIT => {
                self.offline_wait = if value >= 0.5 { 1.0 } else { 0.0 };
            }
            _ => return false,
        }
        true
    }

    fn parameter_target(&self, id: u32) -> Option<f32> {
        match id {
            PARAM_GAIN => Some(self.gain),
            PARAM_TUNE_SEMITONES => Some(self.tune_semitones),
            PARAM_RELOAD_EVERY_HIT => Some(self.reload_every_hit),
            PARAM_VARIATION => Some(self.variation),
            PARAM_TONE_BASS_DB => Some(self.tone_bass_db),
            PARAM_TONE_AIR_DB => Some(self.tone_air_db),
            PARAM_WIDTH => Some(self.width),
            PARAM_OFFLINE_WAIT => Some(self.offline_wait),
            _ => None,
        }
    }

    fn send_event(&mut self, event: EventKind) {
        if self.pending_event_len < PENDING_MIDI_CAP {
            self.pending_events[self.pending_event_len] = event;
            self.pending_event_len += 1;
        }
    }

    fn meter(&self, band: usize) -> Option<f32> {
        match band {
            0 => Some(self.last_peak),
            1 => {
                let ready_unheard = self
                    .lookahead_slots
                    .iter()
                    .flatten()
                    .filter(|&&idx| {
                        self.slots[idx]
                            .as_ref()
                            .is_some_and(|t| t.struck.load(Ordering::Acquire) == 0)
                    })
                    .count();
                Some(ready_unheard as f32)
            }
            2 => {
                let active_voices = self.voices.iter().filter(|v| v.active).count();
                Some(active_voices as f32)
            }
            3 => Some(self.exchange.gen_status.load(Ordering::Acquire) as f32),
            4 => Some(self.exchange.gen_version.load(Ordering::Acquire) as f32),
            _ => None,
        }
    }

    fn reset(&mut self) {
        for voice in &mut self.voices {
            voice.active = false;
        }
        self.pending_event_len = 0;
        self.bass_shelf.reset();
        self.air_shelf.reset();
        self.last_peak = 0.0;
    }

    fn tail_samples(&self) -> Option<u32> {
        None
    }

    fn apply_command(&mut self, opcode: u32, args: &[f32]) -> bool {
        match opcode {
            CMD_SET_OFFLINE => {
                let enabled = args.first().copied().unwrap_or(0.0) >= 0.5;
                self.is_offline = enabled;
                true
            }
            CMD_RELOAD_NOW => {
                #[cfg(not(target_arch = "wasm32"))]
                if let Some(worker) = &self.exchange.worker {
                    let base = self
                        .exchange
                        .refill_state
                        .lock()
                        .unwrap()
                        .base_request
                        .clone();
                    if let Some(req) = base {
                        self.exchange
                            .gen_status
                            .store(GEN_STATUS_GENERATING, Ordering::Release);
                        let ex = Arc::clone(&self.exchange);
                        worker.submit_with_callback(
                            self.exchange.instance_id,
                            0,
                            req,
                            move |res| {
                                ex.drain_retired();
                                match res {
                                    Ok(audio) => {
                                        let _ = ex
                                            .incoming_active
                                            .push(AudioTake::new(Arc::new(audio)));
                                        ex.mark_ready();
                                    }
                                    Err(err) => {
                                        ex.mark_error(err.to_string());
                                    }
                                }
                            },
                        );
                        return true;
                    }
                }
                false
            }
            CMD_CLEAR_TAKES => {
                self.exchange
                    .clear_takes_flag
                    .store(true, Ordering::Release);
                #[cfg(not(target_arch = "wasm32"))]
                {
                    let mut state = self.exchange.refill_state.lock().unwrap();
                    for slot in 0..LOOKAHEAD_TAKES {
                        state.take_struck[slot] = None;
                        state.in_flight[slot] = false;
                    }
                }
                true
            }
            _ => false,
        }
    }

    fn receive_resource(&mut self, slot: u32, kind: u32, meta: &[f32], data: &[f32]) -> bool {
        if kind != resource::OPAQUE_STATE {
            return false;
        }
        let mut bytes = Vec::new();
        if !resource::decode_opaque_bytes(meta, data, &mut bytes) {
            return false;
        }
        match slot {
            RESOURCE_SLOT_STATE => self.decode_opaque_state(&bytes),
            RESOURCE_SLOT_REQUEST => self.submit_request_json(&bytes),
            RESOURCE_SLOT_WAV => self.install_wav_bytes(&bytes),
            _ => false,
        }
    }

    fn export_resource(
        &self,
        slot: u32,
        kind: u32,
        offset: u32,
        meta_out: &mut [f32],
        data_out: &mut [f32],
    ) -> Option<(usize, usize)> {
        if kind != resource::OPAQUE_STATE {
            return None;
        }
        let bytes = match slot {
            RESOURCE_SLOT_STATE => self.encode_opaque_state()?,
            RESOURCE_SLOT_REQUEST => self.export_status_json()?,
            RESOURCE_SLOT_WAV => {
                let audio = self.active_audio()?;
                encode_wav_24bit(audio, Some(DFRM_FOURCC)).ok()?
            }
            _ => return None,
        };
        let total_floats = resource::opaque_state_float_len(bytes.len());
        if meta_out.is_empty() && data_out.is_empty() {
            return Some((2, total_floats));
        }
        let meta = resource::encode_opaque_meta(bytes.len());
        let meta_written = meta.len().min(meta_out.len());
        meta_out[..meta_written].copy_from_slice(&meta[..meta_written]);
        let data_written = resource::encode_opaque_bytes_at(&bytes, offset as usize, data_out);
        Some((meta_written, data_written))
    }

    fn transfer_state_from(&mut self, previous: &mut dyn CustomNode, _meta: &[f32]) -> bool {
        let Some(prev) = previous.as_any_mut().and_then(|a| a.downcast_mut::<Self>()) else {
            return false;
        };
        std::mem::swap(&mut self.exchange, &mut prev.exchange);
        #[cfg(not(target_arch = "wasm32"))]
        std::mem::swap(&mut self._refill, &mut prev._refill);
        std::mem::swap(&mut self.slots, &mut prev.slots);
        std::mem::swap(&mut self.active_slot, &mut prev.active_slot);
        std::mem::swap(&mut self.lookahead_slots, &mut prev.lookahead_slots);
        std::mem::swap(&mut self.rr_cursor, &mut prev.rr_cursor);
        std::mem::swap(&mut self.voices, &mut prev.voices);
        std::mem::swap(&mut self.voice_age_seq, &mut prev.voice_age_seq);
        self.gain = prev.gain;
        self.tune_semitones = prev.tune_semitones;
        self.reload_every_hit = prev.reload_every_hit;
        self.variation = prev.variation;
        self.tone_bass_db = prev.tone_bass_db;
        self.tone_air_db = prev.tone_air_db;
        self.width = prev.width;
        self.offline_wait = prev.offline_wait;
        self.is_offline = prev.is_offline;
        self.last_peak = prev.last_peak;
        self.last_played_take_id = prev.last_played_take_id;
        self.bass_shelf
            .set_low_shelf(self.sample_rate, 120.0, self.tone_bass_db);
        self.air_shelf
            .set_high_shelf(self.sample_rate, 8_000.0, self.tone_air_db);
        true
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn Any> {
        Some(self)
    }
}

/// `CustomNodeFactory` for `manifold/neural-sampler`.
pub struct NeuralSamplerFactory {
    spec: CustomNodeSpec,
    #[cfg(not(target_arch = "wasm32"))]
    worker: Option<Arc<SharedGenWorker>>,
}

impl NeuralSamplerFactory {
    /// Construct a model-free factory with NO [`NeuralAudioGenerator`] backend.
    /// Prepared nodes play back audio restored via `resource::OPAQUE_STATE` bit-exact.
    pub fn model_free() -> Self {
        Self {
            spec: neural_sampler_spec(),
            #[cfg(not(target_arch = "wasm32"))]
            worker: None,
        }
    }

    /// Construct a factory backed by an existing [`SharedGenWorker`].
    #[cfg(not(target_arch = "wasm32"))]
    pub fn with_worker(worker: Arc<SharedGenWorker>) -> Self {
        Self {
            spec: neural_sampler_spec(),
            worker: Some(worker),
        }
    }

    /// Construct a factory acquiring a process-wide [`SharedGenWorker`] for `worker_key`.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn with_generator(
        worker_key: impl Into<String>,
        generator: Arc<dyn NeuralAudioGenerator>,
        idle_unload_timeout: Duration,
    ) -> Self {
        Self::with_worker(SharedGenWorker::acquire(
            worker_key,
            generator,
            idle_unload_timeout,
        ))
    }

    /// Prepare a concrete [`NeuralSamplerNode`] alongside its control-thread [`NeuralSamplerHandle`].
    pub fn prepare_with_handle(
        &self,
        config: &CustomNodeConfig,
        sample_rate: f32,
        max_frames: usize,
    ) -> Result<(NeuralSamplerNode, NeuralSamplerHandle), GraphError> {
        if max_frames == 0 || !sample_rate.is_finite() || sample_rate <= 0.0 {
            return Err(GraphError::InvalidPreparation);
        }
        #[cfg(not(target_arch = "wasm32"))]
        let (mut node, handle) = NeuralSamplerNode::new(sample_rate, self.worker.clone());
        #[cfg(target_arch = "wasm32")]
        let (mut node, handle) = NeuralSamplerNode::new_model_free(sample_rate);
        for param in &self.spec.parameters {
            if let Some(value) = config.get_f32(&param.name) {
                let _ = node.set_parameter(param.id, value);
            }
        }
        Ok((node, handle))
    }
}

impl CustomNodeFactory for NeuralSamplerFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.spec
    }

    fn capabilities(&self) -> NodeCapabilities {
        NodeCapabilities {
            transfers_state: true,
            transfers_live_state: true,
            supports_note_occurrence_id: true,
            supports_panic: true,
            ..NodeCapabilities::NONE
        }
    }

    fn prepare(
        &self,
        config: &CustomNodeConfig,
        sample_rate: f32,
        max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        let (node, _handle) = self.prepare_with_handle(config, sample_rate, max_frames)?;
        Ok(Box::new(node))
    }
}
