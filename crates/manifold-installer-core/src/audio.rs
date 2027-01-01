//! Lock-free `AudioDeckPort` for optional installer soundtrack playback,
//! real-time oscilloscope samples, and snare-band transient glitch detection.
//!
//! Real-time audio thread discipline:
//! - Ogg/Vorbis decoding happens **once off the audio thread** during deck
//!   construction.
//! - The `cpal` audio callback never acquires locks, allocates heap memory,
//!   or touches I/O — it loops the pre-decoded `Arc<[f32]>` buffer and writes
//!   mono mix samples into a lock-free SPSC [`PcmRingBuffer`].

#[cfg(feature = "audio-deck")]
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};

/// Number of samples returned in each UI oscilloscope snapshot.
pub const SCOPE_SAMPLES: usize = 128;

/// Lock-free single-producer single-consumer (SPSC) PCM sample ring buffer.
///
/// Uses `AtomicU32` bit-packed `f32` samples with `Acquire`/`Release` cursors
/// so the audio callback never locks or allocates.
pub struct PcmRingBuffer {
    slots: Box<[AtomicU32]>,
    mask: usize,
    write_pos: AtomicUsize,
    read_pos: AtomicUsize,
}

impl PcmRingBuffer {
    /// Allocate a power-of-two ring buffer (`capacity` is rounded up to at least 256).
    pub fn new(capacity: usize) -> Self {
        let cap = capacity.max(256).next_power_of_two();
        let slots: Vec<AtomicU32> = (0..cap).map(|_| AtomicU32::new(0)).collect();
        Self {
            slots: slots.into_boxed_slice(),
            mask: cap - 1,
            write_pos: AtomicUsize::new(0),
            read_pos: AtomicUsize::new(0),
        }
    }

    pub fn capacity(&self) -> usize {
        self.slots.len()
    }

    /// Push one mono sample from the audio thread (never blocks, overwrites oldest
    /// if the UI falls behind).
    #[inline]
    pub fn push(&self, sample: f32) {
        let w = self.write_pos.load(Ordering::Relaxed);
        self.slots[w & self.mask].store(sample.to_bits(), Ordering::Relaxed);
        self.write_pos.store(w.wrapping_add(1), Ordering::Release);
    }

    /// Drain available samples into `out` on the UI thread, returning how many
    /// new samples were read (clamped to `out.len()`, keeping the most recent).
    pub fn drain_latest(&self, out: &mut [f32]) -> usize {
        let w = self.write_pos.load(Ordering::Acquire);
        let r = self.read_pos.load(Ordering::Relaxed);
        let avail = w.wrapping_sub(r).min(self.slots.len());
        if avail == 0 || out.is_empty() {
            return 0;
        }
        let count = avail.min(out.len());
        let start = w.wrapping_sub(count);
        for (i, dst) in out[..count].iter_mut().enumerate() {
            let bits = self.slots[start.wrapping_add(i) & self.mask].load(Ordering::Relaxed);
            *dst = f32::from_bits(bits);
        }
        self.read_pos.store(w, Ordering::Release);
        count
    }
}

/// UI-facing telemetry frame emitted by [`AudioDeckPort::snapshot`].
#[derive(Clone, Debug)]
pub struct AudioDeckSnapshot {
    pub playing: bool,
    pub rms: f32,
    /// Normalized high-band transient energy (`0.0..=1.0`) driving snare-reactive
    /// sprite slice glitches.
    pub snare_energy: f32,
    pub waveform: [f32; SCOPE_SAMPLES],
}

impl Default for AudioDeckSnapshot {
    fn default() -> Self {
        Self {
            playing: false,
            rms: 0.0,
            snare_energy: 0.0,
            waveform: [0.0; SCOPE_SAMPLES],
        }
    }
}

/// Stateful UI-side analyzer consuming samples from a [`PcmRingBuffer`].
pub struct ScopeAnalyzer {
    waveform: [f32; SCOPE_SAMPLES],
    prev_sample: f32,
    snare_env: f32,
    rms_env: f32,
}

impl Default for ScopeAnalyzer {
    fn default() -> Self {
        Self::new()
    }
}

impl ScopeAnalyzer {
    pub fn new() -> Self {
        Self {
            waveform: [0.0; SCOPE_SAMPLES],
            prev_sample: 0.0,
            snare_env: 0.0,
            rms_env: 0.0,
        }
    }

    /// Ingest a slice of freshly drained mono samples and return the updated snapshot.
    pub fn ingest(&mut self, playing: bool, samples: &[f32]) -> AudioDeckSnapshot {
        if !playing {
            self.snare_env *= 0.80;
            self.rms_env *= 0.80;
            for v in &mut self.waveform {
                *v *= 0.78;
            }
            return AudioDeckSnapshot {
                playing: false,
                rms: self.rms_env,
                snare_energy: self.snare_env,
                waveform: self.waveform,
            };
        }

        if !samples.is_empty() {
            let mut sum_sq = 0.0f32;
            let mut hp_sq = 0.0f32;
            for &s in samples {
                let s = if s.is_finite() {
                    s.clamp(-1.5, 1.5)
                } else {
                    0.0
                };
                let diff = s - self.prev_sample;
                self.prev_sample = s;
                sum_sq += s * s;
                hp_sq += diff * diff;
            }
            let n = samples.len() as f32;
            let rms = (sum_sq / n).sqrt();
            // High-frequency derivative energy spikes cleanly on snare / hi-hat transients.
            let snare_raw = ((hp_sq / n).sqrt() * 2.4).clamp(0.0, 1.0);
            self.rms_env = self.rms_env * 0.65 + rms * 0.35;
            self.snare_env = if snare_raw > self.snare_env {
                self.snare_env * 0.25 + snare_raw * 0.75
            } else {
                self.snare_env * 0.84 + snare_raw * 0.16
            };

            // Resample latest window cleanly into SCOPE_SAMPLES points.
            let len = samples.len();
            for (i, dst) in self.waveform.iter_mut().enumerate() {
                let idx = (i * len) / SCOPE_SAMPLES;
                *dst = samples[idx.min(len - 1)].clamp(-1.0, 1.0);
            }
        } else {
            self.snare_env *= 0.90;
        }

        AudioDeckSnapshot {
            playing: true,
            rms: self.rms_env,
            snare_energy: self.snare_env,
            waveform: self.waveform,
        }
    }
}

/// Port controlling optional installer background audio + oscilloscope feed.
pub trait AudioDeckPort: Send {
    fn is_available(&self) -> bool;
    fn is_playing(&self) -> bool;
    fn set_playing(&mut self, playing: bool);
    fn toggle(&mut self) -> bool {
        let next = !self.is_playing();
        self.set_playing(next);
        self.is_playing()
    }
    fn snapshot(&mut self) -> AudioDeckSnapshot;
}

/// Always-available silent deck when no audio track or hardware backend is active.
#[derive(Default)]
pub struct SilentAudioDeck {
    playing: bool,
}

impl AudioDeckPort for SilentAudioDeck {
    fn is_available(&self) -> bool {
        false
    }

    fn is_playing(&self) -> bool {
        self.playing
    }

    fn set_playing(&mut self, playing: bool) {
        self.playing = playing;
    }

    fn snapshot(&mut self) -> AudioDeckSnapshot {
        AudioDeckSnapshot::default()
    }
}

/// Deterministic zero-hardware deck for offscreen visual proofs and unit tests.
pub struct SimulatedAudioDeck {
    playing: bool,
    phase: f32,
    analyzer: ScopeAnalyzer,
}

impl SimulatedAudioDeck {
    pub fn new(playing: bool) -> Self {
        Self {
            playing,
            phase: 0.0,
            analyzer: ScopeAnalyzer::new(),
        }
    }
}

impl AudioDeckPort for SimulatedAudioDeck {
    fn is_available(&self) -> bool {
        true
    }

    fn is_playing(&self) -> bool {
        self.playing
    }

    fn set_playing(&mut self, playing: bool) {
        self.playing = playing;
    }

    fn snapshot(&mut self) -> AudioDeckSnapshot {
        if !self.playing {
            return self.analyzer.ingest(false, &[]);
        }
        self.phase += 0.28;
        let mut buf = [0.0f32; 256];
        let snare_hit = ((self.phase * 1.3).sin()).max(0.0).powf(6.0);
        for (i, dst) in buf.iter_mut().enumerate() {
            let t = self.phase + (i as f32) * 0.14;
            let bass = (t * 0.5).sin() * 0.42;
            let lead = (t * 2.2).sin() * 0.24;
            let noise =
                ((i as f32 * 12.9898 + self.phase * 78.233).sin() * 43_758.547).fract() * 2.0 - 1.0;
            *dst = (bass + lead + noise * snare_hit * 0.55).clamp(-1.0, 1.0);
        }
        self.analyzer.ingest(true, &buf)
    }
}

/// Native `cpal 0.18` + pure-Rust Ogg/Vorbis looping audio deck feeding a
/// lock-free SPSC [`PcmRingBuffer`].
#[cfg(feature = "audio-deck")]
pub struct CpalOggAudioDeck {
    _stream: cpal::Stream,
    playing: Arc<AtomicBool>,
    ring: Arc<PcmRingBuffer>,
    analyzer: ScopeAnalyzer,
    scratch: Vec<f32>,
}

/// Pure-Rust Ogg/Vorbis decode helper (runs strictly off the audio thread).
#[cfg(feature = "audio-deck")]
pub fn decode_ogg_vorbis(ogg_bytes: &[u8]) -> Result<(Vec<f32>, usize, u32), String> {
    use std::io::Cursor;

    let mut reader = lewton::inside_ogg::OggStreamReader::new(Cursor::new(ogg_bytes))
        .map_err(|e| format!("ogg/vorbis header error: {e}"))?;
    let src_channels = reader.ident_hdr.audio_channels.max(1) as usize;
    let src_rate = reader.ident_hdr.audio_sample_rate.max(8_000);

    let mut decoded_interleaved: Vec<f32> = Vec::new();
    while let Some(packet) = reader
        .read_dec_packet_itl()
        .map_err(|e| format!("ogg/vorbis decode error: {e}"))?
    {
        decoded_interleaved.extend(packet.into_iter().map(|s| s as f32 / 32768.0));
    }
    if decoded_interleaved.is_empty() {
        return Err("ogg/vorbis track contained zero audio frames".into());
    }
    Ok((decoded_interleaved, src_channels, src_rate))
}

#[cfg(feature = "audio-deck")]
impl CpalOggAudioDeck {
    /// Decode `ogg_bytes` off the audio thread and open a looping `cpal` output stream.
    pub fn from_ogg_bytes(ogg_bytes: &[u8], start_playing: bool) -> Result<Self, String> {
        use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

        let (decoded_interleaved, src_channels, src_rate) = decode_ogg_vorbis(ogg_bytes)?;

        let host = cpal::default_host();
        let device = host
            .default_output_device()
            .ok_or_else(|| "no default audio output device".to_owned())?;
        let supported = device
            .default_output_config()
            .map_err(|e| format!("default output config failed: {e}"))?;
        let dst_channels = supported.channels().max(1) as usize;
        let dst_rate = supported.sample_rate();
        let config: cpal::StreamConfig = supported.into();

        // Resample off-thread once to stereo/mono matching the device rate so
        // the audio callback does zero math beyond linear cursor stepping.
        let src_frames = decoded_interleaved.len() / src_channels;
        let dst_frames = ((src_frames as u64 * dst_rate as u64) / src_rate as u64).max(1) as usize;
        let mut loop_pcm = Vec::with_capacity(dst_frames * dst_channels);
        for f in 0..dst_frames {
            let src_pos = (f as f64) * (src_rate as f64) / (dst_rate as f64);
            let i0 = (src_pos.floor() as usize).min(src_frames.saturating_sub(1));
            let i1 = (i0 + 1) % src_frames;
            let frac = (src_pos - src_pos.floor()) as f32;
            for ch in 0..dst_channels {
                let s_ch = ch % src_channels;
                let a = decoded_interleaved[i0 * src_channels + s_ch];
                let b = decoded_interleaved[i1 * src_channels + s_ch];
                loop_pcm.push(a + (b - a) * frac);
            }
        }

        let pcm: Arc<[f32]> = Arc::from(loop_pcm.into_boxed_slice());
        let playing = Arc::new(AtomicBool::new(start_playing));
        let ring = Arc::new(PcmRingBuffer::new(4096));

        let cb_pcm = Arc::clone(&pcm);
        let cb_playing = Arc::clone(&playing);
        let cb_ring = Arc::clone(&ring);
        let mut frame_cursor = 0usize;
        let total_frames = cb_pcm.len() / dst_channels;

        let stream = device
            .build_output_stream(
                config,
                move |data: &mut [f32], _| {
                    if !cb_playing.load(Ordering::Relaxed) || total_frames == 0 {
                        data.fill(0.0);
                        return;
                    }
                    for frame in data.chunks_mut(dst_channels) {
                        let base = frame_cursor * dst_channels;
                        let mut mono = 0.0f32;
                        for (ch, out) in frame.iter_mut().enumerate() {
                            let sample = cb_pcm[base + ch];
                            *out = sample;
                            mono += sample;
                        }
                        cb_ring.push(mono / dst_channels as f32);
                        frame_cursor += 1;
                        if frame_cursor >= total_frames {
                            frame_cursor = 0;
                        }
                    }
                },
                |_err| {},
                None,
            )
            .map_err(|e| format!("cpal build_output_stream failed: {e}"))?;

        stream
            .play()
            .map_err(|e| format!("cpal stream.play failed: {e}"))?;

        Ok(Self {
            _stream: stream,
            playing,
            ring,
            analyzer: ScopeAnalyzer::new(),
            scratch: vec![0.0; 1024],
        })
    }
}

#[cfg(feature = "audio-deck")]
impl AudioDeckPort for CpalOggAudioDeck {
    fn is_available(&self) -> bool {
        true
    }

    fn is_playing(&self) -> bool {
        self.playing.load(Ordering::Relaxed)
    }

    fn set_playing(&mut self, playing: bool) {
        self.playing.store(playing, Ordering::Relaxed);
    }

    fn snapshot(&mut self) -> AudioDeckSnapshot {
        let is_playing = self.is_playing();
        let n = self.ring.drain_latest(&mut self.scratch);
        self.analyzer.ingest(is_playing, &self.scratch[..n])
    }
}

/// Re-export AtomicBool for feature-parity when `audio-deck` is disabled.
#[allow(dead_code)]
const _ATOMIC_BOOL_CHECK: fn(bool) -> AtomicBool = AtomicBool::new;
