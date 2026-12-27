//! Tempo-warped & host-PPQ quantized stereo PCM clip launcher for DAW tracks.
//!
//! Loads stereo interleaved PCM through the standard `resource::STEREO_PCM` port
//! (`slot = 0, meta = [source_sample_rate], data = [L0, R0, L1, R1, ...]`).
//! Supports quantized beat/bar launch, loop region, reverse/one-shot modes,
//! BPM tempo-following warp ratio, and smooth boundary de-click fades.

use manifold_node::{
    TransportSpan, TransportState,
    timeline::{FadeCurve, fade_gain},
};

pub const PARAM_PLAY: u32 = 0;
pub const PARAM_LOOP_MODE: u32 = 1; // 0 = Loop, 1 = OneShot, 2 = ReverseLoop
pub const PARAM_QUANTIZE: u32 = 2; // 0 = Immediate, 1 = Beat, 2 = Bar
pub const PARAM_LOOP_START: u32 = 3; // 0..1
pub const PARAM_LOOP_END: u32 = 4; // 0..1
pub const PARAM_SPEED: u32 = 5; // 0.25..4.0
pub const PARAM_CLIP_BPM: u32 = 6; // 0 = free, >0 = follow host BPM
pub const PARAM_GAIN_DB: u32 = 7; // -36..+12 dB
pub const PARAM_FADE_MS: u32 = 8; // 0..100 ms
pub const PARAM_REGION_START_BEAT: u32 = 9; // -1 = disabled (launcher mode), >= 0 = arrangement beat start
pub const PARAM_REGION_LENGTH_BEATS: u32 = 10; // 0.25..1024 beats arrangement span

/// 4-point cubic Hermite (Catmull-Rom) interpolation between `y1` and `y2`.
#[inline]
fn catmull_rom(y0: f32, y1: f32, y2: f32, y3: f32, t: f32) -> f32 {
    let c0 = y1;
    let c1 = 0.5 * (y2 - y0);
    let c2 = y0 - 2.5 * y1 + 2.0 * y2 - 0.5 * y3;
    let c3 = 0.5 * (y3 - y0) + 1.5 * (y1 - y2);
    ((c3 * t + c2) * t + c1) * t + c0
}

pub struct ClipPlayer {
    sample_rate: f32,
    source_rate: f32,
    pcm_l: Vec<f32>,
    pcm_r: Vec<f32>,

    play_requested: bool,
    is_playing: bool,
    armed_launch: bool,
    loop_mode: u32,
    quantize: u32,
    loop_start: f32,
    loop_end: f32,
    speed: f32,
    clip_bpm: f32,
    gain_db: f32,
    fade_ms: f32,
    region_start_beat: f32,
    region_length_beats: f32,

    playhead: f64,
    prev_gate: f32,
    last_quant_beat: i64,
    last_quant_bar_anchor: f64,
    has_quant_state: bool,
    meter_peak: f32,
}

impl ClipPlayer {
    pub fn new(sample_rate: f32) -> Self {
        Self {
            sample_rate: sample_rate.max(8_000.0),
            source_rate: sample_rate.max(8_000.0),
            pcm_l: Vec::new(),
            pcm_r: Vec::new(),
            play_requested: false,
            is_playing: false,
            armed_launch: false,
            loop_mode: 0,
            quantize: 0,
            loop_start: 0.0,
            loop_end: 1.0,
            speed: 1.0,
            clip_bpm: 0.0,
            gain_db: 0.0,
            fade_ms: 6.0,
            region_start_beat: -1.0,
            region_length_beats: 4.0,
            playhead: 0.0,
            prev_gate: 0.0,
            last_quant_beat: i64::MIN,
            last_quant_bar_anchor: f64::NAN,
            has_quant_state: false,
            meter_peak: 0.0,
        }
    }

    pub fn load_stereo_interleaved(&mut self, data: &[f32], source_rate: f32) -> bool {
        if !source_rate.is_finite()
            || source_rate < 1_000.0
            || data.len() < 2
            || !data.len().is_multiple_of(2)
        {
            return false;
        }
        let frames = data.len() / 2;
        self.pcm_l.clear();
        self.pcm_r.clear();
        self.pcm_l.reserve(frames);
        self.pcm_r.reserve(frames);
        for chunk in data.as_chunks::<2>().0 {
            self.pcm_l
                .push(if chunk[0].is_finite() { chunk[0] } else { 0.0 });
            self.pcm_r
                .push(if chunk[1].is_finite() { chunk[1] } else { 0.0 });
        }
        self.source_rate = source_rate;
        self.playhead = self.start_frame();
        true
    }

    fn start_frame(&self) -> f64 {
        let len = self.pcm_l.len() as f64;
        (self.loop_start as f64 * len).clamp(0.0, (len - 1.0).max(0.0))
    }

    fn end_frame(&self) -> f64 {
        let len = self.pcm_l.len() as f64;
        let s = self.start_frame();
        (self.loop_end as f64 * len).clamp((s + 1.0).min(len), len)
    }

    /// Integer sample bounds `[lo, hi)` of the active clip/loop region.
    #[inline]
    fn region_bounds(&self) -> (usize, usize) {
        let len = self.pcm_l.len();
        if len == 0 {
            return (0, 0);
        }
        let start = self.start_frame();
        let end = self.end_frame();
        let lo = (start.floor() as usize).min(len - 1);
        let hi = (end.ceil() as usize).clamp(lo + 1, len);
        (lo, hi)
    }

    /// 4-point Catmull-Rom read strictly bounded inside the active clip/loop region.
    /// Looping modes wrap taps around the region seam; one-shot mode clamps taps
    /// to the region edges so out-of-region audio never bleeds.
    #[inline]
    fn read_region_cubic(&self, pos: f64, wrap: bool) -> (f32, f32) {
        let len = self.pcm_l.len();
        if len == 0 {
            return (0.0, 0.0);
        }
        let (lo, hi) = self.region_bounds();
        let last = hi - 1;
        let clamped = pos.clamp(lo as f64, last as f64);
        let floor = clamped.floor();
        let center = (floor as usize).clamp(lo, last);
        let frac = (clamped - floor) as f32;
        let [i0, i1, i2, i3] = if wrap {
            let period = (hi - lo) as isize;
            let base = lo as isize;
            let c = center as isize;
            let wrap_tap = |i: isize| ((i - base).rem_euclid(period) + base) as usize;
            [
                wrap_tap(c - 1),
                wrap_tap(c),
                wrap_tap(c + 1),
                wrap_tap(c + 2),
            ]
        } else {
            let c = center;
            [
                c.saturating_sub(1).max(lo),
                c,
                c.saturating_add(1).min(last),
                c.saturating_add(2).min(last),
            ]
        };
        (
            catmull_rom(
                self.pcm_l[i0],
                self.pcm_l[i1],
                self.pcm_l[i2],
                self.pcm_l[i3],
                frac,
            ),
            catmull_rom(
                self.pcm_r[i0],
                self.pcm_r[i1],
                self.pcm_r[i2],
                self.pcm_r[i3],
                frac,
            ),
        )
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        match id {
            PARAM_PLAY => {
                let want = value >= 0.5;
                if want && !self.play_requested {
                    if self.quantize == 0 {
                        self.trigger_now();
                    } else {
                        self.armed_launch = true;
                    }
                } else if !want {
                    self.is_playing = false;
                    self.armed_launch = false;
                }
                self.play_requested = want;
            }
            PARAM_LOOP_MODE => self.loop_mode = value.round().clamp(0.0, 2.0) as u32,
            PARAM_QUANTIZE => self.quantize = value.round().clamp(0.0, 2.0) as u32,
            PARAM_LOOP_START => self.loop_start = value.clamp(0.0, 0.99),
            PARAM_LOOP_END => self.loop_end = value.clamp(0.01, 1.0),
            PARAM_SPEED => self.speed = value.clamp(0.25, 4.0),
            PARAM_CLIP_BPM => self.clip_bpm = value.clamp(0.0, 240.0),
            PARAM_GAIN_DB => self.gain_db = value.clamp(-36.0, 12.0),
            PARAM_FADE_MS => self.fade_ms = value.clamp(0.0, 100.0),
            PARAM_REGION_START_BEAT => self.region_start_beat = value.clamp(-1.0, 1024.0),
            PARAM_REGION_LENGTH_BEATS => self.region_length_beats = value.clamp(0.25, 1024.0),
            _ => return false,
        }
        true
    }

    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        Some(match id {
            PARAM_PLAY => f32::from(self.play_requested),
            PARAM_LOOP_MODE => self.loop_mode as f32,
            PARAM_QUANTIZE => self.quantize as f32,
            PARAM_LOOP_START => self.loop_start,
            PARAM_LOOP_END => self.loop_end,
            PARAM_SPEED => self.speed,
            PARAM_CLIP_BPM => self.clip_bpm,
            PARAM_GAIN_DB => self.gain_db,
            PARAM_FADE_MS => self.fade_ms,
            PARAM_REGION_START_BEAT => self.region_start_beat,
            PARAM_REGION_LENGTH_BEATS => self.region_length_beats,
            _ => return None,
        })
    }

    fn trigger_now(&mut self) {
        self.is_playing = true;
        self.armed_launch = false;
        self.playhead = if self.loop_mode == 2 {
            (self.end_frame() - 1.0).max(0.0)
        } else {
            self.start_frame()
        };
    }

    pub fn reset(&mut self) {
        self.is_playing = self.play_requested && self.quantize == 0;
        self.armed_launch = self.play_requested && self.quantize > 0;
        self.playhead = self.start_frame();
        self.prev_gate = 0.0;
        self.last_quant_beat = i64::MIN;
        self.last_quant_bar_anchor = f64::NAN;
        self.has_quant_state = false;
        self.meter_peak = 0.0;
    }

    pub fn meter(&self, band: usize) -> Option<f32> {
        Some(match band {
            0 => {
                if self.pcm_l.is_empty() {
                    0.0
                } else {
                    (self.playhead / self.pcm_l.len() as f64).clamp(0.0, 1.0) as f32
                }
            }
            1 => f32::from(self.is_playing),
            2 => self.meter_peak,
            _ => return None,
        })
    }

    #[inline]
    fn span_is_playing(span: TransportSpan) -> bool {
        span.valid
            && span.start_ppq.is_finite()
            && span.end_ppq.is_finite()
            && (span.end_ppq > span.start_ppq || span.loop_wrap_sample >= 0)
    }

    #[inline]
    fn beat_index_at_ppq(ppq: f64) -> i64 {
        if !ppq.is_finite() {
            return i64::MIN;
        }
        let nearest = ppq.round();
        let adjusted = if (ppq - nearest).abs() <= 1e-9 {
            nearest
        } else {
            ppq
        };
        adjusted.floor() as i64
    }

    #[inline]
    fn bar_anchor_at_ppq(span: TransportSpan, ppq: f64, post_wrap: bool) -> f64 {
        if !ppq.is_finite() {
            return span.bar_start_ppq;
        }
        let num = span.time_sig_num.max(1) as f64;
        let den = span.time_sig_den.max(1) as f64;
        let beats_per_bar = (num * 4.0 / den).max(1e-6);
        let base = if post_wrap && span.loop_start_ppq.is_finite() {
            span.loop_start_ppq
        } else if span.bar_start_ppq.is_finite() {
            span.bar_start_ppq
        } else {
            0.0
        };
        if ppq + 1e-9 < base {
            return base;
        }
        let raw = ((ppq - base) / beats_per_bar).max(0.0);
        let nearest = raw.round();
        let idx = if (raw - nearest).abs() <= 1e-9 {
            nearest.max(0.0)
        } else {
            raw.floor()
        };
        base + idx * beats_per_bar
    }

    #[inline]
    fn span_bpm_at_frame(&self, span: TransportSpan, frame: usize, frames: usize) -> f64 {
        let fallback = if span.start_bpm.is_finite() && span.start_bpm > 1.0 {
            span.start_bpm
        } else {
            120.0
        };
        if frames == 0 {
            return fallback;
        }
        let wrap = if span.loop_wrap_sample >= 0 {
            (span.loop_wrap_sample as usize).min(frames)
        } else {
            usize::MAX
        };
        if wrap == usize::MAX {
            let v0 = if span.start_bpm.is_finite() && span.start_bpm > 1.0 {
                span.start_bpm
            } else {
                120.0
            };
            let v1 = if span.end_bpm.is_finite() && span.end_bpm > 1.0 {
                span.end_bpm
            } else {
                v0
            };
            let s = frame.min(frames) as f64 / frames as f64;
            let v = v0 + (v1 - v0) * s;
            return if v.is_finite() && v > 1.0 {
                v
            } else {
                fallback
            };
        }
        let (seg_start, seg_end) = if frame < wrap {
            (0usize, wrap)
        } else {
            (wrap, frames)
        };
        if seg_end <= seg_start + 1 {
            return fallback;
        }
        // Keep the forward difference strictly inside the current segment so
        // `frame == wrap - 1` never reads the wrapped `loop_start_ppq`.
        let max_f0 = seg_end - 2;
        let f0 = frame.clamp(seg_start, max_f0);
        let f1 = f0 + 1;
        let p0 = span.ppq_at_frame(f0, frames);
        let p1 = span.ppq_at_frame(f1, frames);
        let v = (p1 - p0) * 60.0 * f64::from(self.sample_rate);
        if v.is_finite() && v > 1.0 {
            v
        } else {
            fallback
        }
    }

    fn scan_quant_launch(&mut self, frames: usize, span: TransportSpan) -> Option<usize> {
        let mut trigger = None;
        let mut last_beat = self.last_quant_beat;
        let mut last_bar = self.last_quant_bar_anchor;
        let mut has_state = self.has_quant_state;
        let wrap = if span.loop_wrap_sample >= 0 {
            (span.loop_wrap_sample as usize).min(frames)
        } else {
            usize::MAX
        };
        for i in 0..frames {
            let ppq = span.ppq_at_frame(i, frames);
            if !ppq.is_finite() {
                continue;
            }
            let post_wrap = wrap != usize::MAX && i >= wrap;
            let beat = Self::beat_index_at_ppq(ppq);
            let bar = Self::bar_anchor_at_ppq(span, ppq, post_wrap);
            let beat_changed = if has_state && last_beat != i64::MIN {
                beat != last_beat
            } else {
                (ppq - ppq.round()).abs() <= 1e-9
            };
            let bar_changed = if has_state && last_bar.is_finite() {
                (bar - last_bar).abs() > 1e-9
            } else {
                (ppq - bar).abs() <= 1e-9
            };
            if self.armed_launch && trigger.is_none() {
                let fire = match self.quantize {
                    1 => beat_changed,
                    2 => bar_changed,
                    _ => true,
                };
                if fire {
                    trigger = Some(i);
                }
            }
            last_beat = beat;
            last_bar = bar;
            has_state = true;
        }
        self.last_quant_beat = last_beat;
        self.last_quant_bar_anchor = last_bar;
        self.has_quant_state = has_state;
        trigger
    }

    pub fn process_planar(
        &mut self,
        gate: Option<&[f32]>,
        transport: TransportState,
        output: [&mut [f32]; 2],
    ) {
        let frames = output[0].len();
        let [out_l, out_r] = output;
        if self.pcm_l.is_empty() {
            out_l.fill(0.0);
            out_r.fill(0.0);
            self.meter_peak = 0.0;
            return;
        }

        // Quantized PPQ launch check (legacy constant-BPM transport path).
        if self.armed_launch {
            if !transport.valid || !transport.playing {
                self.trigger_now();
            } else {
                let beat = Self::beat_index_at_ppq(transport.ppq_position);
                let beats_per_bar = (transport.time_sig_num.max(1) as f64)
                    * (4.0 / (transport.time_sig_den.max(1) as f64));
                let bar_phase = transport.ppq_position / beats_per_bar.max(1.0);
                let bar = bar_phase.floor();
                let at_beat_boundary =
                    (transport.ppq_position - transport.ppq_position.round()).abs() <= 1e-9;
                let at_bar_boundary = (bar_phase - bar_phase.round()).abs() <= 1e-9;
                let fire = match self.quantize {
                    1 => {
                        if self.has_quant_state {
                            beat != self.last_quant_beat
                        } else {
                            at_beat_boundary
                        }
                    }
                    2 => {
                        if self.has_quant_state {
                            bar != self.last_quant_bar_anchor
                        } else {
                            at_bar_boundary
                        }
                    }
                    _ => true,
                };
                if fire {
                    self.trigger_now();
                }
            }
        }
        if transport.valid {
            self.last_quant_beat = transport.ppq_position.floor() as i64;
            let beats_per_bar = (transport.time_sig_num.max(1) as f64)
                * (4.0 / (transport.time_sig_den.max(1) as f64));
            self.last_quant_bar_anchor = (transport.ppq_position / beats_per_bar.max(1.0)).floor();
            self.has_quant_state = true;
        }

        let start = self.start_frame();
        let end = self.end_frame();
        let region_len = (end - start).max(1.0);
        let bpm_ratio = if self.clip_bpm > 1.0 && transport.valid && transport.tempo_bpm > 1.0 {
            transport.tempo_bpm / (self.clip_bpm as f64)
        } else {
            1.0
        };
        let step =
            (self.source_rate as f64 / self.sample_rate as f64) * (self.speed as f64) * bpm_ratio;
        let dir = if self.loop_mode == 2 { -1.0 } else { 1.0 };
        let gain = 10.0_f32.powf(self.gain_db / 20.0);
        let fade_samples = ((self.fade_ms * 0.001) * self.source_rate) as f64;
        let mut pk = 0.0f32;

        if self.region_start_beat >= 0.0 && transport.valid {
            if !self.play_requested || !transport.playing {
                self.is_playing = false;
                out_l.fill(0.0);
                out_r.fill(0.0);
                self.meter_peak = 0.0;
                return;
            }
            let bpm = if transport.tempo_bpm > 1.0 {
                transport.tempo_bpm
            } else {
                120.0
            };
            let beats_per_sample = (bpm / 60.0) / (self.sample_rate as f64);
            let reg_start = f64::from(self.region_start_beat);
            let reg_len_beats = f64::from(self.region_length_beats).max(0.25);
            let reg_end = reg_start + reg_len_beats;
            let frames_per_beat =
                (self.source_rate as f64 * (60.0 / bpm)) * (self.speed as f64) * bpm_ratio;
            let reg_fade_beats = (f64::from(self.fade_ms) * 0.001) * (bpm / 60.0);
            let mut any_playing = false;

            for i in 0..frames {
                let ppq = transport.ppq_position + beats_per_sample * i as f64;
                if ppq < reg_start || ppq >= reg_end {
                    out_l[i] = 0.0;
                    out_r[i] = 0.0;
                    continue;
                }
                let local_beats = ppq - reg_start;
                let offset_frames = local_beats * frames_per_beat;
                let pos = if self.loop_mode == 1 {
                    let p = start + offset_frames;
                    if p >= end {
                        out_l[i] = 0.0;
                        out_r[i] = 0.0;
                        continue;
                    }
                    p
                } else if self.loop_mode == 2 {
                    end - 1.0 - offset_frames.rem_euclid(region_len)
                } else {
                    start + offset_frames.rem_euclid(region_len)
                };
                any_playing = true;
                self.playhead = pos;
                let (mut l, mut r) = self.read_region_cubic(pos, self.loop_mode != 1);
                if reg_fade_beats > 1e-6 {
                    let fade_len = (reg_fade_beats * frames_per_beat).round().max(1.0) as u64;
                    let in_pos = (local_beats * frames_per_beat).max(0.0).round() as u64;
                    let out_rem = ((reg_end - ppq) * frames_per_beat).max(0.0).round() as u64;
                    let env = fade_gain(in_pos, fade_len, FadeCurve::Linear, true).min(fade_gain(
                        out_rem,
                        fade_len,
                        FadeCurve::Linear,
                        true,
                    ));
                    l *= env;
                    r *= env;
                }
                l *= gain;
                r *= gain;
                out_l[i] = l;
                out_r[i] = r;
                pk = pk.max(l.abs()).max(r.abs());
            }
            self.is_playing = any_playing;
            self.meter_peak = pk;
            return;
        }

        for i in 0..frames {
            if let Some(g) = gate {
                let gv = g[i];
                if gv >= 0.5 && self.prev_gate < 0.5 {
                    self.trigger_now();
                }
                self.prev_gate = gv;
            }
            if !self.is_playing {
                out_l[i] = 0.0;
                out_r[i] = 0.0;
                continue;
            }

            let pos = self.playhead.clamp(start, (end - 1.0).max(start));
            let (mut l, mut r) = self.read_region_cubic(pos, self.loop_mode != 1);

            if fade_samples > 1.0 {
                let fade_len = fade_samples.round().max(1.0) as u64;
                let dist_start = (pos - start).max(0.0).round() as u64;
                let dist_end = (end - pos).max(0.0).round() as u64;
                let env = fade_gain(dist_start, fade_len, FadeCurve::Linear, true).min(fade_gain(
                    dist_end,
                    fade_len,
                    FadeCurve::Linear,
                    true,
                ));
                l *= env;
                r *= env;
            }

            l *= gain;
            r *= gain;
            out_l[i] = l;
            out_r[i] = r;
            pk = pk.max(l.abs()).max(r.abs());

            self.playhead += dir * step;
            if dir > 0.0 && self.playhead >= end {
                if self.loop_mode == 1 {
                    self.is_playing = false;
                } else {
                    self.playhead = start + (self.playhead - end) % region_len;
                }
            } else if dir < 0.0 && self.playhead < start {
                self.playhead = end - (start - self.playhead) % region_len;
            }
        }
        self.meter_peak = pk;
    }

    pub fn process_planar_with_span(
        &mut self,
        gate: Option<&[f32]>,
        span: TransportSpan,
        output: [&mut [f32]; 2],
    ) {
        let frames = output[0].len();
        let [out_l, out_r] = output;
        if self.pcm_l.is_empty() {
            out_l.fill(0.0);
            out_r.fill(0.0);
            self.meter_peak = 0.0;
            return;
        }

        let start = self.start_frame();
        let end = self.end_frame();
        let region_len = (end - start).max(1.0);
        let dir = if self.loop_mode == 2 { -1.0 } else { 1.0 };
        let gain = 10.0_f32.powf(self.gain_db / 20.0);
        let fade_samples = ((self.fade_ms * 0.001) * self.source_rate) as f64;

        // Arrangement timeline region mode: when `regionStartBeat >= 0` and host transport
        // is valid, play sample-accurately ONLY while transport PPQ is inside
        // `[region_start_beat, region_start_beat + region_length_beats)`.
        if self.region_start_beat >= 0.0 && span.valid {
            if frames > 0 && Self::span_is_playing(span) {
                let last_ppq = span.ppq_at_frame(frames - 1, frames);
                if last_ppq.is_finite() {
                    let wrap = if span.loop_wrap_sample >= 0 {
                        (span.loop_wrap_sample as usize).min(frames)
                    } else {
                        usize::MAX
                    };
                    let post_wrap = wrap != usize::MAX && frames > wrap;
                    self.last_quant_beat = Self::beat_index_at_ppq(last_ppq);
                    self.last_quant_bar_anchor = Self::bar_anchor_at_ppq(span, last_ppq, post_wrap);
                    self.has_quant_state = true;
                }
            }
            if !self.play_requested || !Self::span_is_playing(span) {
                self.is_playing = false;
                out_l.fill(0.0);
                out_r.fill(0.0);
                self.meter_peak = 0.0;
                return;
            }
            let reg_start = f64::from(self.region_start_beat);
            let reg_len_beats = f64::from(self.region_length_beats).max(0.25);
            let reg_end = reg_start + reg_len_beats;
            let mut any_playing = false;
            let mut pk = 0.0f32;

            for i in 0..frames {
                let ppq = span.ppq_at_frame(i, frames);
                if !ppq.is_finite() || ppq < reg_start || ppq >= reg_end {
                    out_l[i] = 0.0;
                    out_r[i] = 0.0;
                    continue;
                }
                let local_beats = ppq - reg_start;
                let bpm = self.span_bpm_at_frame(span, i, frames);
                let frames_per_beat = if self.clip_bpm > 1.0 {
                    (self.source_rate as f64 * 60.0 * (self.speed as f64)) / (self.clip_bpm as f64)
                } else {
                    (self.source_rate as f64 * (60.0 / bpm)) * (self.speed as f64)
                };
                let offset_frames = local_beats * frames_per_beat;
                if !offset_frames.is_finite() {
                    out_l[i] = 0.0;
                    out_r[i] = 0.0;
                    continue;
                }
                let pos = if self.loop_mode == 1 {
                    let p = start + offset_frames;
                    if p >= end {
                        out_l[i] = 0.0;
                        out_r[i] = 0.0;
                        continue;
                    }
                    p
                } else if self.loop_mode == 2 {
                    end - 1.0 - offset_frames.rem_euclid(region_len)
                } else {
                    start + offset_frames.rem_euclid(region_len)
                };
                any_playing = true;
                self.playhead = pos;
                let (mut l, mut r) = self.read_region_cubic(pos, self.loop_mode != 1);
                let reg_fade_beats = (f64::from(self.fade_ms) * 0.001) * (bpm / 60.0);
                if reg_fade_beats > 1e-6 {
                    let fade_len = (reg_fade_beats * frames_per_beat).round().max(1.0) as u64;
                    let in_pos = (local_beats * frames_per_beat).max(0.0).round() as u64;
                    let out_rem = ((reg_end - ppq) * frames_per_beat).max(0.0).round() as u64;
                    let env = fade_gain(in_pos, fade_len, FadeCurve::Linear, true).min(fade_gain(
                        out_rem,
                        fade_len,
                        FadeCurve::Linear,
                        true,
                    ));
                    l *= env;
                    r *= env;
                }
                l *= gain;
                r *= gain;
                out_l[i] = l;
                out_r[i] = r;
                pk = pk.max(l.abs()).max(r.abs());
            }
            self.is_playing = any_playing;
            self.meter_peak = pk;
            return;
        }

        let mut trigger_sample: Option<usize> = None;
        if span.valid {
            if Self::span_is_playing(span) {
                trigger_sample = self.scan_quant_launch(frames, span);
            } else {
                if frames > 0 && span.start_ppq.is_finite() {
                    self.last_quant_beat = Self::beat_index_at_ppq(span.start_ppq);
                    self.last_quant_bar_anchor =
                        Self::bar_anchor_at_ppq(span, span.start_ppq, false);
                    self.has_quant_state = true;
                }
                if self.armed_launch {
                    self.trigger_now();
                }
            }
        } else if self.armed_launch {
            trigger_sample = Some(0);
        }

        let mut pk = 0.0f32;
        let span_valid = span.valid;
        for i in 0..frames {
            if trigger_sample == Some(i) {
                self.trigger_now();
            }
            if let Some(g) = gate {
                let gv = g[i];
                if gv.is_finite() && gv >= 0.5 && self.prev_gate < 0.5 {
                    self.trigger_now();
                }
                self.prev_gate = gv;
            }
            if !self.is_playing {
                out_l[i] = 0.0;
                out_r[i] = 0.0;
                continue;
            }

            let bpm_ratio = if self.clip_bpm > 1.0 && span_valid {
                let bpm = self.span_bpm_at_frame(span, i, frames);
                if bpm > 1.0 {
                    bpm / (self.clip_bpm as f64)
                } else {
                    1.0
                }
            } else {
                1.0
            };
            let mut step = (self.source_rate as f64 / self.sample_rate as f64)
                * (self.speed as f64)
                * bpm_ratio;
            if !step.is_finite() {
                step = 0.0;
            }

            let pos = self.playhead.clamp(start, (end - 1.0).max(start));
            let (mut l, mut r) = self.read_region_cubic(pos, self.loop_mode != 1);

            if fade_samples > 1.0 {
                let fade_len = fade_samples.round().max(1.0) as u64;
                let dist_start = (pos - start).max(0.0).round() as u64;
                let dist_end = (end - pos).max(0.0).round() as u64;
                let env = fade_gain(dist_start, fade_len, FadeCurve::Linear, true).min(fade_gain(
                    dist_end,
                    fade_len,
                    FadeCurve::Linear,
                    true,
                ));
                l *= env;
                r *= env;
            }

            l *= gain;
            r *= gain;
            out_l[i] = l;
            out_r[i] = r;
            pk = pk.max(l.abs()).max(r.abs());

            self.playhead += dir * step;
            if dir > 0.0 && self.playhead >= end {
                if self.loop_mode == 1 {
                    self.is_playing = false;
                } else {
                    self.playhead = start + (self.playhead - end) % region_len;
                }
            } else if dir < 0.0 && self.playhead < start {
                self.playhead = end - (start - self.playhead) % region_len;
            }
        }
        self.meter_peak = pk;
    }

    /// Composable block processor supporting optional external `phase` scrub
    /// (`0..1` over the active clip region) and a live `phase_out` playhead CV.
    pub fn process_planar_ext(
        &mut self,
        gate: Option<&[f32]>,
        phase_in: Option<&[f32]>,
        span: TransportSpan,
        output: [&mut [f32]; 2],
        mut phase_out: Option<&mut [f32]>,
    ) {
        let frames = output[0].len().min(output[1].len());
        if let Some(ph_in) = phase_in {
            let [out_l, out_r] = output;
            if self.pcm_l.is_empty() {
                out_l[..frames].fill(0.0);
                out_r[..frames].fill(0.0);
                if let Some(p) = phase_out.as_deref_mut() {
                    let n = frames.min(p.len());
                    p[..n].fill(0.0);
                }
                self.meter_peak = 0.0;
                return;
            }
            let start = self.start_frame();
            let end = self.end_frame();
            let region_len = (end - start).max(1.0);
            let gain = 10.0_f32.powf(self.gain_db / 20.0);
            let wrap = self.loop_mode != 1;
            let mut pk = 0.0f32;
            for i in 0..frames {
                let raw = ph_in
                    .get(i)
                    .copied()
                    .filter(|v| v.is_finite())
                    .unwrap_or(0.0);
                let norm = if wrap {
                    raw.rem_euclid(1.0)
                } else {
                    raw.clamp(0.0, 1.0)
                };
                let pos = start + f64::from(norm) * (region_len - 1.0).max(0.0);
                self.playhead = pos;
                self.is_playing = true;
                let (mut l, mut r) = self.read_region_cubic(pos, wrap);
                l *= gain;
                r *= gain;
                out_l[i] = l;
                out_r[i] = r;
                pk = pk.max(l.abs()).max(r.abs());
                if let Some(p) = phase_out.as_deref_mut()
                    && i < p.len()
                {
                    p[i] = norm;
                }
            }
            self.meter_peak = pk;
            return;
        }
        self.process_planar_with_span(gate, span, output);
        if let Some(p) = phase_out {
            let norm = self.meter(0).unwrap_or(0.0);
            let n = frames.min(p.len());
            p[..n].fill(norm);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use manifold_node::{TempoCurve, TempoMap, TempoPoint};

    #[test]
    fn span_bpm_pre_wrap_last_frame_stays_in_pre_wrap_segment() {
        let map = TempoMap::new(
            vec![
                TempoPoint {
                    ppq: 0.0,
                    bpm: 100.0,
                    curve: TempoCurve::Linear,
                },
                TempoPoint {
                    ppq: 4.0,
                    bpm: 160.0,
                    curve: TempoCurve::Step,
                },
            ],
            Vec::new(),
        )
        .unwrap();
        let sample_rate = 48_000.0;
        let loop_bounds = Some((0.0, 4.0));
        let wrap_base = (map.ppq_to_seconds(4.0) * sample_rate).floor() as u64;
        let start_sample = wrap_base.saturating_sub(1000);
        let frames = 2048usize;
        let span = map.span_for_block(start_sample, frames, sample_rate, loop_bounds);
        let wrap = span.loop_wrap_sample;
        assert!(wrap >= 2, "expected mid-block wrap, got {wrap}");
        let wrap = wrap as usize;
        let wrap = wrap.min(frames);

        let player = ClipPlayer::new(sample_rate as f32);
        let expected = (span.ppq_at_frame(wrap - 1, frames) - span.ppq_at_frame(wrap - 2, frames))
            * 60.0
            * sample_rate;
        assert!(
            (expected - span.start_bpm).abs() > 0.01,
            "ramp should differ from start bpm: expected={expected} start={}",
            span.start_bpm
        );
        let actual = player.span_bpm_at_frame(span, wrap - 1, frames);
        assert!(
            (actual - expected).abs() <= 1e-9,
            "actual={actual} expected={expected}"
        );
    }

    #[test]
    fn cold_and_primed_quantized_bar_launch_align_on_same_bar() {
        let sr = 48_000.0;
        let map = TempoMap::constant(120.0, 4, 4).unwrap();
        let make_player = || {
            let mut p = ClipPlayer::new(sr as f32);
            let pcm = vec![0.5f32; 8192];
            assert!(p.load_stereo_interleaved(&pcm, sr as f32));
            assert!(p.set_parameter(PARAM_FADE_MS, 0.0));
            assert!(p.set_parameter(PARAM_QUANTIZE, 2.0)); // Bar quantize
            p
        };

        let mut cold = make_player();
        let mut primed = make_player();

        // Prime the second node with one playing span while play == 0 immediately before frame 36_000.
        let mut l = [0.0f32; 128];
        let mut r = [0.0f32; 128];
        let prime_span = map.span_for_block(36_000 - 128, 128, sr, None);
        primed.process_planar_with_span(None, prime_span, [&mut l, &mut r]);

        // Arm both at frame 36_000 (beat 1.5, mid-bar).
        assert!(cold.set_parameter(PARAM_PLAY, 1.0));
        assert!(primed.set_parameter(PARAM_PLAY, 1.0));

        let mut cold_first = None;
        let mut primed_first = None;
        let mut frame = 36_000u64;
        while frame < 100_000 {
            let span = map.span_for_block(frame, 128, sr, None);
            let mut cl = [0.0f32; 128];
            let mut cr = [0.0f32; 128];
            let mut pl = [0.0f32; 128];
            let mut pr = [0.0f32; 128];
            cold.process_planar_with_span(None, span, [&mut cl, &mut cr]);
            primed.process_planar_with_span(None, span, [&mut pl, &mut pr]);
            for i in 0..128 {
                if cold_first.is_none() && cl[i].abs() > 0.0 {
                    cold_first = Some(frame + i as u64);
                }
                if primed_first.is_none() && pl[i].abs() > 0.0 {
                    primed_first = Some(frame + i as u64);
                }
            }
            frame += 128;
        }

        // Next bar (beat 4.0 at 120 BPM, 48 kHz) is sample 96_000.
        assert_eq!(primed_first, Some(96_000));
        assert_eq!(
            cold_first, primed_first,
            "cold and primed nodes must launch on the exact same bar"
        );
    }
}
