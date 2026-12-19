//! Tempo-warped & host-PPQ quantized stereo PCM clip launcher for DAW tracks.
//!
//! Loads stereo interleaved PCM through the standard `resource::STEREO_PCM` port
//! (`slot = 0, meta = [source_sample_rate], data = [L0, R0, L1, R1, ...]`).
//! Supports quantized beat/bar launch, loop region, reverse/one-shot modes,
//! BPM tempo-following warp ratio, and smooth boundary de-click fades.

use manifold_node::TransportState;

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
    last_ppq_beat: i64,
    last_ppq_bar: i64,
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
            last_ppq_beat: i64::MIN,
            last_ppq_bar: i64::MIN,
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
        self.last_ppq_beat = i64::MIN;
        self.last_ppq_bar = i64::MIN;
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

        // Quantized PPQ launch check
        if self.armed_launch {
            if !transport.valid || !transport.playing {
                self.trigger_now();
            } else {
                let beat = transport.ppq_position.floor() as i64;
                let beats_per_bar = (transport.time_sig_num.max(1) as f64)
                    * (4.0 / (transport.time_sig_den.max(1) as f64));
                let bar = (transport.ppq_position / beats_per_bar.max(1.0)).floor() as i64;
                let fire = match self.quantize {
                    1 => beat != self.last_ppq_beat,
                    2 => bar != self.last_ppq_bar,
                    _ => true,
                };
                if fire {
                    self.trigger_now();
                }
            }
        }
        if transport.valid {
            self.last_ppq_beat = transport.ppq_position.floor() as i64;
            let beats_per_bar = (transport.time_sig_num.max(1) as f64)
                * (4.0 / (transport.time_sig_den.max(1) as f64));
            self.last_ppq_bar = (transport.ppq_position / beats_per_bar.max(1.0)).floor() as i64;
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
        let max_idx = self.pcm_l.len() - 1;
        let mut pk = 0.0f32;

        // Arrangement timeline region mode: when `regionStartBeat >= 0` and host transport
        // is valid, play sample-accurately ONLY while transport PPQ is inside
        // `[region_start_beat, region_start_beat + region_length_beats)`.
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
                let clamped = pos.clamp(start, (end - 1.0).max(start));
                let i0 = (clamped.floor() as usize).min(max_idx);
                let i1 = (i0 + 1).min(max_idx);
                let frac = (clamped - clamped.floor()) as f32;
                let mut l = self.pcm_l[i0] + (self.pcm_l[i1] - self.pcm_l[i0]) * frac;
                let mut r = self.pcm_r[i0] + (self.pcm_r[i1] - self.pcm_r[i0]) * frac;
                if reg_fade_beats > 1e-6 {
                    let env = (local_beats / reg_fade_beats)
                        .min((reg_end - ppq) / reg_fade_beats)
                        .clamp(0.0, 1.0) as f32;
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
            let i0 = (pos.floor() as usize).min(max_idx);
            let i1 = (i0 + 1).min(max_idx);
            let frac = (pos - pos.floor()) as f32;
            let mut l = self.pcm_l[i0] + (self.pcm_l[i1] - self.pcm_l[i0]) * frac;
            let mut r = self.pcm_r[i0] + (self.pcm_r[i1] - self.pcm_r[i0]) * frac;

            // Smooth boundary fade-in / fade-out de-click envelope
            if fade_samples > 1.0 {
                let dist_start = pos - start;
                let dist_end = (end - pos).max(0.0);
                let env = (dist_start / fade_samples)
                    .min(dist_end / fade_samples)
                    .clamp(0.0, 1.0) as f32;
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
}
