//! Deterministic stereo StutterNode port with an eight-second prepared ring
//! and raised-cosine de-click envelopes on every slice/gate/wrap boundary.

use crate::tail::TailFlusher;
use std::f32::consts::PI;

pub const PARAM_COUNT: usize = 8;
pub const DEFAULTS: [f32; PARAM_COUNT] = [0.5, 0.8, 0.3, 0.2, 0.5, 255.0, 120.0, 1.0];
const MIN_SEG_LEN: usize = 32;

pub fn set_value(params: &mut [f32; PARAM_COUNT], id: u32, value: f32) -> bool {
    if !value.is_finite() || id as usize >= PARAM_COUNT {
        return false;
    }
    params[id as usize] = match id {
        0 => value.clamp(0.015_625, 8.0),
        1..=4 | 7 => value.clamp(0.0, 1.0),
        5 => (value as i32) as f32,
        6 => value.clamp(20.0, 300.0),
        _ => unreachable!(),
    };
    true
}

pub struct Stutter {
    sample_rate: f32,
    target: [f32; PARAM_COUNT],
    current: [f32; PARAM_COUNT],
    smooth: f32,
    ring: [Vec<f32>; 2],
    stamps: Vec<u64>,
    generation: u64,
    write_index: usize,
    active: bool,
    active_blend: f32,
    blend_smooth: f32,
    active_seg_len: usize,
    latched_seg_len: usize,
    elapsed: usize,
    read_start: usize,
    read_phase: f64,
    resize_xfade_rem: usize,
    resize_xfade_total: usize,
    resize_xfade_from_phase: f64,
    resize_xfade_from_elapsed: usize,
    resize_xfade_from_seg_len: usize,
    resize_xfade_lowpass: [f32; 2],
    step_counter: i32,
    active_repeat_count: u32,
    pitch_ramp_semitones: f32,
    filter_mode: u8, // 0=Lowpass, 1=Highpass, 2=Bandpass
    stereo_spread: f32,
    rate_ramp: f32,
    lowpass: [f32; 2],
    highpass_lp: [f32; 2],
    resize_xfade_hp_lp: [f32; 2],
    random_seed: u64,
    tempo_sync: bool,
    host_bpm: Option<f32>,
    trigger_mode: u8, // 0=Auto (external if trigger/gate patched), 1=Internal, 2=External
    hold_mode: u8,    // 0=RecaptureOnResize, 1=SubdivideLatched
    prev_trigger: f32,
    flusher: TailFlusher,
}

impl Stutter {
    pub fn new(sample_rate: f32, max_frames: usize, params: [f32; PARAM_COUNT]) -> Self {
        let rate = if sample_rate > 1.0 {
            sample_rate
        } else {
            44_100.0
        };
        let size = (rate as usize * 8).saturating_add(max_frames.max(16));
        let mut target = DEFAULTS;
        for (id, value) in params.into_iter().enumerate() {
            set_value(&mut target, id as u32, value);
        }
        Self {
            sample_rate: rate,
            target,
            current: target,
            smooth: ((1.0 - (-1.0 / (0.01 * rate as f64)).exp()) as f32).clamp(0.0001, 1.0),
            ring: [vec![0.0; size], vec![0.0; size]],
            stamps: vec![0; size],
            generation: 1,
            write_index: 0,
            active: false,
            active_blend: 0.0,
            blend_smooth: ((1.0 - (-1.0 / (0.003 * rate as f64)).exp()) as f32).clamp(0.0005, 1.0),
            active_seg_len: 1,
            latched_seg_len: 1,
            elapsed: 1,
            read_start: 0,
            read_phase: 0.0,
            resize_xfade_rem: 0,
            resize_xfade_total: 1,
            resize_xfade_from_phase: 0.0,
            resize_xfade_from_elapsed: 0,
            resize_xfade_from_seg_len: 1,
            resize_xfade_lowpass: [0.0; 2],
            step_counter: 0,
            active_repeat_count: 0,
            pitch_ramp_semitones: 0.0,
            filter_mode: 0,
            stereo_spread: 0.0,
            rate_ramp: 0.0,
            lowpass: [0.0; 2],
            highpass_lp: [0.0; 2],
            resize_xfade_hp_lp: [0.0; 2],
            random_seed: 12345,
            tempo_sync: false,
            host_bpm: None,
            trigger_mode: 0,
            hold_mode: 0,
            prev_trigger: 0.0,
            flusher: TailFlusher::new(),
        }
    }

    /// Arm a click-free ~3 ms raised-cosine wet fade-out followed by O(1) ring clear.
    pub fn trigger_clear_tail(&mut self) {
        self.flusher.arm(self.sample_rate);
    }

    fn reset_state(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        if self.generation == 0 {
            self.stamps.fill(0);
            self.generation = 1;
        }
        self.write_index = 0;
        self.active = false;
        self.active_blend = 0.0;
        self.active_seg_len = 1;
        self.latched_seg_len = 1;
        self.elapsed = 1;
        self.read_start = 0;
        self.read_phase = 0.0;
        self.resize_xfade_rem = 0;
        self.resize_xfade_from_phase = 0.0;
        self.resize_xfade_from_elapsed = 0;
        self.resize_xfade_from_seg_len = 1;
        self.resize_xfade_lowpass = [0.0; 2];
        self.step_counter = 0;
        self.active_repeat_count = 0;
        self.lowpass = [0.0; 2];
        self.highpass_lp = [0.0; 2];
        self.resize_xfade_hp_lp = [0.0; 2];
        self.prev_trigger = 0.0;
        self.flusher.reset();
        // Preserve deterministic PRNG stream across reset().
    }

    pub fn reset(&mut self) {
        self.reset_to(self.target);
    }

    pub fn reset_to(&mut self, params: [f32; PARAM_COUNT]) {
        self.target = DEFAULTS;
        for (id, value) in params.into_iter().enumerate() {
            set_value(&mut self.target, id as u32, value);
        }
        self.current = self.target;
        self.reset_state();
    }

    /// The accepted (unsmoothed) value of parameter `id`, for host readback.
    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        match id {
            8 => Some(f32::from(self.tempo_sync)),
            9 => Some(f32::from(self.trigger_mode)),
            10 => Some(f32::from(self.hold_mode)),
            11 => Some(self.pitch_ramp_semitones),
            12 => Some(f32::from(self.filter_mode)),
            13 => Some(self.stereo_spread),
            14 => Some(self.rate_ramp),
            _ => self.target.get(id as usize).copied(),
        }
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        match id {
            8 => {
                self.tempo_sync = value >= 0.5;
                true
            }
            9 => {
                let next = value.round().clamp(0.0, 2.0) as u8;
                if next == 2 && self.trigger_mode != 2 {
                    self.active = false;
                    self.elapsed = 0;
                    self.read_phase = 0.0;
                    self.resize_xfade_rem = 0;
                    self.active_repeat_count = 0;
                }
                self.trigger_mode = next;
                true
            }
            10 => {
                self.hold_mode = if value >= 0.5 { 1 } else { 0 };
                true
            }
            11 => {
                self.pitch_ramp_semitones = value.clamp(-24.0, 24.0);
                true
            }
            12 => {
                self.filter_mode = value.round().clamp(0.0, 2.0) as u8;
                true
            }
            13 => {
                self.stereo_spread = value.clamp(0.0, 1.0);
                true
            }
            14 => {
                self.rate_ramp = value.clamp(0.0, 1.0);
                true
            }
            _ => set_value(&mut self.target, id, value),
        }
    }

    pub fn apply_host_transport(&mut self, transport: manifold_node::TransportState) {
        if transport.valid && transport.tempo_bpm.is_finite() && transport.tempo_bpm > 1.0 {
            self.host_bpm = Some((transport.tempo_bpm as f32).clamp(20.0, 300.0));
        } else {
            self.host_bpm = None;
        }
    }

    fn next_random_float(&mut self) -> f32 {
        self.random_seed =
            (self.random_seed.wrapping_mul(0x5deece66d).wrapping_add(11)) & 0xffffffffffff;
        let raw = (self.random_seed >> 16) as u32;
        (raw as f32 / 4_294_967_296.0_f32).min(1.0 - f32::EPSILON)
    }

    /// 4-point cubic read `offset` samples into the latched slice.
    #[inline]
    fn read_ring(&self, ch: usize, offset: f64) -> f32 {
        let size = self.stamps.len();
        let whole = offset as usize;
        let weights = crate::ring::cubic_weights((offset - whole as f64) as f32);
        let mut index = (self.read_start + whole + size - 1) % size;
        let mut sum = 0.0;
        for weight in weights {
            if self.stamps[index] == self.generation {
                sum += self.ring[ch][index] * weight;
            }
            index += 1;
            if index == size {
                index = 0;
            }
        }
        sum
    }

    #[allow(clippy::needless_range_loop)] // `channel` addresses parallel per-channel DSP state
    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        self.process_planar_with_cv(input, None, None, output);
    }

    #[allow(clippy::needless_range_loop)] // `channel` addresses parallel per-channel DSP state
    pub fn process_planar_with_cv(
        &mut self,
        input: [&[f32]; 2],
        trigger: Option<&[f32]>,
        gate_cv: Option<&[f32]>,
        output: [&mut [f32]; 2],
    ) {
        let [in_l, in_r] = input;
        let [out_l, out_r] = output;
        let frames = in_l.len().min(in_r.len()).min(out_l.len()).min(out_r.len());
        let size = self.stamps.len();
        let pattern = self.target[5] as i32;
        let bpm = if self.tempo_sync {
            self.host_bpm.unwrap_or(self.target[6])
        } else {
            self.target[6]
        };
        let beat_sec = 60.0 / bpm.max(20.0);
        let max_fade = ((0.003 * self.sample_rate).round() as usize).clamp(32, 192);
        let use_external = match self.trigger_mode {
            1 => false,
            2 => true,
            _ => trigger.is_some() || gate_cv.is_some(),
        };

        let external_engaging = if use_external {
            let gate_active =
                gate_cv.is_some_and(|g| g.iter().take(frames).any(|&v| v.is_finite() && v > 0.5));
            let trig_rising = trigger.is_some_and(|t| {
                let mut prev = self.prev_trigger;
                for &raw in t.iter().take(frames) {
                    let v = if raw.is_finite() { raw } else { 0.0 };
                    if v > 0.5 && prev <= 0.5 {
                        return true;
                    }
                    prev = v;
                }
                false
            });
            gate_active || trig_rising || self.active
        } else {
            false
        };

        // Fast dry pass when mix has settled at 0: still records the rolling ring so
        // engaging stutter later catches live history with zero gap, while skipping
        // segment playback, lowpass, and interpolation.
        if self.target[7] <= 1e-6
            && self.current[7] <= 1e-6
            && !self.flusher.is_active()
            && !external_engaging
        {
            self.current[7] = 0.0;
            for id in [0, 1, 2, 3, 4] {
                self.current[id] = self.target[id];
            }
            let seg_len = ((beat_sec * self.current[0] * self.sample_rate).round() as usize)
                .clamp(MIN_SEG_LEN, size - 2);
            let generation = self.generation;
            let mut w = self.write_index;
            for frame in 0..frames {
                let dl = in_l[frame];
                let dr = in_r[frame];
                self.ring[0][w] = dl;
                self.ring[1][w] = dr;
                self.stamps[w] = generation;
                out_l[frame] = dl;
                out_r[frame] = dr;
                w += 1;
                if w == size {
                    w = 0;
                }
            }
            self.write_index = w;
            self.active_blend = 0.0;
            if use_external {
                if let Some(trig) = trigger
                    && let Some(&last) = trig.get(frames.saturating_sub(1))
                {
                    self.prev_trigger = if last.is_finite() { last } else { 0.0 };
                }
                self.active = false;
                self.elapsed = 0;
                self.read_phase = 0.0;
                self.active_repeat_count = 0;
                self.resize_xfade_rem = 0;
            } else {
                self.elapsed = self.elapsed.saturating_add(frames);
                while self.elapsed >= self.active_seg_len {
                    self.elapsed -= self.active_seg_len;
                    let pattern_on = ((pattern >> (self.step_counter & 7)) & 1) != 0;
                    let random_on = self.next_random_float() <= self.current[4];
                    self.active = pattern_on && random_on;
                    self.active_seg_len = seg_len;
                    self.read_start = (w + size - seg_len) % size;
                    self.read_phase = 0.0;
                    self.step_counter += 1;
                }
            }
            return;
        }

        let smooth_needed = [0, 1, 2, 3, 4, 7]
            .iter()
            .any(|&id| (self.target[id] - self.current[id]).abs() > 1e-6);

        for frame in 0..frames {
            if smooth_needed {
                for id in [0, 1, 2, 3, 4, 7] {
                    self.current[id] += (self.target[id] - self.current[id]) * self.smooth;
                }
            }
            let dry = [in_l[frame], in_r[frame]];
            // Protect the entire latched phrase (plus 4-point cubic neighbors) from
            // ring wraparound overwrites while holding in SubdivideLatched mode.
            let write_protected = self.active && self.hold_mode == 1 && {
                let start = (self.read_start + size - 1) % size;
                let protected_len = self.latched_seg_len.saturating_add(3).min(size);
                ((self.write_index + size - start) % size) < protected_len
            };
            if !write_protected {
                self.ring[0][self.write_index] = dry[0];
                self.ring[1][self.write_index] = dry[1];
                self.stamps[self.write_index] = self.generation;
            }

            if use_external {
                let next_seg = ((beat_sec * self.current[0] * self.sample_rate).round() as usize)
                    .clamp(MIN_SEG_LEN, size - 2);
                let mut fired_trigger = false;
                if let Some(trig) = trigger
                    && frame < trig.len()
                {
                    let t = if trig[frame].is_finite() {
                        trig[frame]
                    } else {
                        0.0
                    };
                    if t > 0.5 && self.prev_trigger <= 0.5 {
                        fired_trigger = true;
                    }
                    self.prev_trigger = t;
                }
                let gate_high = gate_cv
                    .and_then(|g| g.get(frame).copied())
                    .filter(|v| v.is_finite())
                    .map(|v| v > 0.5);
                if fired_trigger {
                    self.current[0] = self.target[0];
                    let latch_seg = ((beat_sec * self.target[0] * self.sample_rate).round()
                        as usize)
                        .clamp(MIN_SEG_LEN, size - 2);
                    self.read_start = (self.write_index + size - latch_seg) % size;
                    self.active = true;
                    self.active_seg_len = latch_seg;
                    self.latched_seg_len = latch_seg;
                    self.elapsed = 0;
                    self.read_phase = 0.0;
                    self.resize_xfade_rem = 0;
                    self.active_repeat_count = 0;
                    self.step_counter += 1;
                } else if let Some(high) = gate_high {
                    if high {
                        let read_stamped = self.stamps[self.read_start] == self.generation;
                        if !self.active {
                            self.current[0] = self.target[0];
                            let latch_seg = ((beat_sec * self.target[0] * self.sample_rate).round()
                                as usize)
                                .clamp(MIN_SEG_LEN, size - 2);
                            self.read_start = (self.write_index + size - latch_seg) % size;
                            self.active = true;
                            self.active_seg_len = latch_seg;
                            self.latched_seg_len = latch_seg;
                            self.elapsed = 0;
                            self.read_phase = 0.0;
                            self.resize_xfade_rem = 0;
                            self.active_repeat_count = 0;
                            self.step_counter += 1;
                        } else if self.hold_mode == 1 && read_stamped {
                            // SubdivideLatched: keep `read_start` anchored to the frozen phrase
                            // and tighten/expand `active_seg_len` immediately with a 3 ms crossfade.
                            let base_seg = f64::from(beat_sec)
                                * f64::from(self.target[0])
                                * f64::from(self.sample_rate);
                            let accel = if self.rate_ramp > 1e-5 {
                                1.0 + f64::from(self.rate_ramp)
                                    * 0.5
                                    * f64::from(self.active_repeat_count)
                            } else {
                                1.0
                            };
                            let max_seg = size.saturating_sub(2).max(MIN_SEG_LEN);
                            let target_seg =
                                ((base_seg / accel).round() as usize).clamp(MIN_SEG_LEN, max_seg);
                            if self.elapsed >= self.active_seg_len {
                                self.elapsed = 0;
                                self.read_phase = 0.0;
                                self.active_repeat_count =
                                    self.active_repeat_count.saturating_add(1);
                                self.step_counter += 1;
                                let next_accel = if self.rate_ramp > 1e-5 {
                                    1.0 + f64::from(self.rate_ramp)
                                        * 0.5
                                        * f64::from(self.active_repeat_count)
                                } else {
                                    1.0
                                };
                                self.active_seg_len = ((base_seg / next_accel).round() as usize)
                                    .clamp(MIN_SEG_LEN, max_seg);
                            } else if target_seg != self.active_seg_len {
                                let old_phase = self
                                    .read_phase
                                    .min((self.active_seg_len.saturating_sub(1)) as f64);
                                self.resize_xfade_from_phase = old_phase;
                                self.resize_xfade_from_elapsed = self.elapsed;
                                self.resize_xfade_from_seg_len =
                                    self.active_seg_len.max(MIN_SEG_LEN);
                                self.resize_xfade_lowpass = self.lowpass;
                                self.resize_xfade_hp_lp = self.highpass_lp;
                                self.resize_xfade_total = max_fade;
                                self.resize_xfade_rem = max_fade;
                                self.active_seg_len = target_seg;
                                self.elapsed %= target_seg;
                                self.read_phase %= target_seg as f64;
                            }
                        } else if self.elapsed >= self.active_seg_len {
                            if !read_stamped || next_seg != self.active_seg_len {
                                self.read_start = (self.write_index + size - next_seg) % size;
                                self.latched_seg_len = next_seg;
                            }
                            self.active = true;
                            self.active_seg_len = next_seg;
                            self.elapsed = 0;
                            self.read_phase = 0.0;
                            self.active_repeat_count = self.active_repeat_count.saturating_add(1);
                            self.step_counter += 1;
                        }
                    } else {
                        self.active = false;
                        self.active_repeat_count = 0;
                        self.resize_xfade_rem = 0;
                    }
                } else if self.active && self.elapsed >= self.active_seg_len {
                    self.active = false;
                    self.active_repeat_count = 0;
                    self.resize_xfade_rem = 0;
                }
            } else if self.elapsed >= self.active_seg_len {
                let next_seg = ((beat_sec * self.current[0] * self.sample_rate).round() as usize)
                    .clamp(MIN_SEG_LEN, size - 2);
                let pattern_on = ((pattern >> (self.step_counter & 7)) & 1) != 0;
                let random_on = self.next_random_float() <= self.current[4];
                let next_active = pattern_on && random_on;
                // Re-capture a fresh slice when entering active stutter from dry,
                // or continue repeating the latched slice seamlessly when staying active.
                let read_stamped = self.stamps[self.read_start] == self.generation;
                if !self.active || !next_active || !read_stamped {
                    self.read_start = (self.write_index + size - next_seg) % size;
                    self.latched_seg_len = next_seg;
                    self.active_seg_len = next_seg;
                    self.active_repeat_count = 0;
                } else if self.hold_mode == 1 {
                    let target_seg =
                        next_seg.clamp(MIN_SEG_LEN, size.saturating_sub(2).max(MIN_SEG_LEN));
                    if target_seg != self.active_seg_len {
                        self.resize_xfade_from_phase = self
                            .read_phase
                            .min((self.active_seg_len.saturating_sub(1)) as f64);
                        self.resize_xfade_from_elapsed = self.elapsed;
                        self.resize_xfade_from_seg_len = self.active_seg_len.max(MIN_SEG_LEN);
                        self.resize_xfade_lowpass = self.lowpass;
                        self.resize_xfade_total = max_fade;
                        self.resize_xfade_rem = max_fade;
                        self.active_seg_len = target_seg;
                    }
                    self.active_repeat_count = self.active_repeat_count.saturating_add(1);
                } else if next_seg != self.active_seg_len {
                    self.read_start = (self.write_index + size - next_seg) % size;
                    self.latched_seg_len = next_seg;
                    self.active_seg_len = next_seg;
                    self.active_repeat_count = self.active_repeat_count.saturating_add(1);
                } else {
                    self.active_repeat_count = self.active_repeat_count.saturating_add(1);
                }
                self.active = next_active;
                self.elapsed = 0;
                self.read_phase = 0.0;
                self.step_counter += 1;
            }

            let target_blend = if self.active { 1.0f32 } else { 0.0f32 };
            self.active_blend += (target_blend - self.active_blend) * self.blend_smooth;

            let seg_len = self.active_seg_len.max(MIN_SEG_LEN);
            let latched_cap = self.latched_seg_len.max(MIN_SEG_LEN);
            let raw_gated = ((seg_len as f32 * self.current[1]).round() as usize).clamp(1, seg_len);
            // When SubdivideLatched expands active_seg_len past the initial latched slice,
            // cap the sounding grain at latched_cap so we never read stale ring audio.
            let gated = if self.hold_mode == 1 {
                raw_gated.min(latched_cap)
            } else {
                raw_gated
            };
            let read_cap = if self.hold_mode == 1 {
                seg_len.min(latched_cap)
            } else {
                seg_len
            };
            // Smooth raised-cosine de-click window on every slice start, gate-off, and wrap edge
            let fade = max_fade.min(gated / 2).max(1);

            let mut repeat_out = [0.0f32; 2];
            if self.active_blend > 1e-5 {
                let mut new_out = [0.0f32; 2];
                if self.elapsed < gated {
                    let progress = self.elapsed as f32 / seg_len as f32;
                    let base_pitch = (1.0 - self.current[3] * progress).max(0.5);
                    let pitch_factor = if self.pitch_ramp_semitones.abs() > 1e-6 {
                        let ramp_st = (self.pitch_ramp_semitones
                            * (self.active_repeat_count as f32 + progress))
                            .clamp(-48.0, 48.0);
                        (base_pitch * 2.0_f32.powf(ramp_st / 12.0)).clamp(0.25, 16.0)
                    } else {
                        base_pitch
                    };
                    let env_in = if self.elapsed < fade {
                        0.5 - 0.5 * (PI * self.elapsed as f32 / fade as f32).cos()
                    } else {
                        1.0
                    };
                    let rem = gated - 1 - self.elapsed;
                    let env_out = if rem < fade {
                        0.5 - 0.5 * (PI * rem as f32 / fade as f32).cos()
                    } else {
                        1.0
                    };
                    let env = env_in * env_out;
                    let decay = 1.0 - self.current[2] * progress * 0.5;
                    let lp_alpha = (1.0 - self.current[2] * progress * 0.85).clamp(0.08, 1.0);
                    let hp_alpha =
                        (self.current[2] * (0.12 + 0.88 * progress) * 0.45).clamp(0.005, 0.65);
                    let read_pos = if pitch_factor > 1.0 {
                        self.read_phase.rem_euclid(read_cap as f64)
                    } else {
                        self.read_phase.min((read_cap.saturating_sub(1)) as f64)
                    };
                    let spread_off = if self.stereo_spread > 1e-5 {
                        read_cap as f64 * 0.25 * f64::from(self.stereo_spread)
                    } else {
                        0.0
                    };
                    let pan_sign = if (self.active_repeat_count & 1) == 0 {
                        1.0_f32
                    } else {
                        -1.0_f32
                    };
                    for ch in 0..2 {
                        let ch_pos = if ch == 1 && spread_off > 0.0 {
                            (read_pos + spread_off).rem_euclid(read_cap as f64)
                        } else {
                            read_pos
                        };
                        let pan_gain = if self.stereo_spread > 1e-5 {
                            let tilt = 0.35 * self.stereo_spread * pan_sign;
                            if ch == 0 { 1.0 + tilt } else { 1.0 - tilt }
                        } else {
                            1.0
                        };
                        let raw = self.read_ring(ch, ch_pos) * decay * pan_gain;
                        let filtered = match self.filter_mode {
                            1 => {
                                self.highpass_lp[ch] += hp_alpha * (raw - self.highpass_lp[ch]);
                                raw - self.highpass_lp[ch]
                            }
                            2 => {
                                self.lowpass[ch] += lp_alpha * (raw - self.lowpass[ch]);
                                let lp = self.lowpass[ch];
                                self.highpass_lp[ch] += hp_alpha * (lp - self.highpass_lp[ch]);
                                lp - self.highpass_lp[ch]
                            }
                            _ => {
                                self.lowpass[ch] += lp_alpha * (raw - self.lowpass[ch]);
                                self.lowpass[ch]
                            }
                        };
                        new_out[ch] = filtered * env;
                    }
                    self.read_phase += f64::from(pitch_factor);
                } else {
                    for ch in 0..2 {
                        self.lowpass[ch] *= 0.94;
                        self.highpass_lp[ch] *= 0.94;
                    }
                }

                if self.resize_xfade_rem > 0 {
                    let done = self
                        .resize_xfade_total
                        .saturating_sub(self.resize_xfade_rem);
                    let frac = done as f32 / self.resize_xfade_total.max(1) as f32;
                    let blend = 0.5 - 0.5 * (PI * frac).cos();
                    self.resize_xfade_rem -= 1;

                    let old_seg = self.resize_xfade_from_seg_len.max(MIN_SEG_LEN);
                    let raw_old_gated =
                        ((old_seg as f32 * self.current[1]).round() as usize).clamp(1, old_seg);
                    let old_gated = if self.hold_mode == 1 {
                        raw_old_gated.min(latched_cap)
                    } else {
                        raw_old_gated
                    };
                    let old_fade = max_fade.min(old_gated / 2).max(1);
                    let mut old_out = [0.0f32; 2];
                    if self.resize_xfade_from_elapsed < old_gated {
                        let old_prog = self.resize_xfade_from_elapsed as f32 / old_seg as f32;
                        let old_base = (1.0 - self.current[3] * old_prog).max(0.5);
                        let old_pitch = if self.pitch_ramp_semitones.abs() > 1e-6 {
                            let ramp_st = (self.pitch_ramp_semitones
                                * (self.active_repeat_count as f32 + old_prog))
                                .clamp(-48.0, 48.0);
                            (old_base * 2.0_f32.powf(ramp_st / 12.0)).clamp(0.25, 16.0)
                        } else {
                            old_base
                        };
                        let old_env_in = if self.resize_xfade_from_elapsed < old_fade {
                            0.5 - 0.5
                                * (PI * self.resize_xfade_from_elapsed as f32 / old_fade as f32)
                                    .cos()
                        } else {
                            1.0
                        };
                        let old_rem = old_gated - 1 - self.resize_xfade_from_elapsed;
                        let old_env_out = if old_rem < old_fade {
                            0.5 - 0.5 * (PI * old_rem as f32 / old_fade as f32).cos()
                        } else {
                            1.0
                        };
                        let old_env = old_env_in * old_env_out;
                        let old_decay = 1.0 - self.current[2] * old_prog * 0.5;
                        let old_lp_alpha =
                            (1.0 - self.current[2] * old_prog * 0.85).clamp(0.08, 1.0);
                        let old_wrap = self.latched_seg_len.max(MIN_SEG_LEN);
                        let old_pos = if old_pitch > 1.0 {
                            self.resize_xfade_from_phase.rem_euclid(old_wrap as f64)
                        } else {
                            self.resize_xfade_from_phase
                                .min((old_wrap.saturating_sub(1)) as f64)
                        };
                        for ch in 0..2 {
                            let old_raw = self.read_ring(ch, old_pos) * old_decay;
                            self.resize_xfade_lowpass[ch] +=
                                old_lp_alpha * (old_raw - self.resize_xfade_lowpass[ch]);
                            old_out[ch] = self.resize_xfade_lowpass[ch] * old_env;
                        }
                        self.resize_xfade_from_phase += f64::from(old_pitch);
                    } else {
                        for ch in 0..2 {
                            self.resize_xfade_lowpass[ch] *= 0.94;
                        }
                    }
                    self.resize_xfade_from_elapsed =
                        self.resize_xfade_from_elapsed.saturating_add(1);

                    for ch in 0..2 {
                        repeat_out[ch] = old_out[ch] * (1.0 - blend) + new_out[ch] * blend;
                    }
                } else {
                    repeat_out = new_out;
                }
            } else {
                self.lowpass = dry;
            }

            let (flush_scale, flush_done) = self.flusher.step();
            if flush_scale < 1.0 {
                repeat_out[0] *= flush_scale;
                repeat_out[1] *= flush_scale;
            }
            if flush_done {
                self.reset_state();
            }

            let wet = [
                dry[0] * (1.0 - self.active_blend) + repeat_out[0] * self.active_blend,
                dry[1] * (1.0 - self.active_blend) + repeat_out[1] * self.active_blend,
            ];
            let dry_mix = 1.0 - self.current[7];
            out_l[frame] = dry[0] * dry_mix + wet[0] * self.current[7];
            out_r[frame] = dry[1] * dry_mix + wet[1] * self.current[7];

            self.write_index += 1;
            if self.write_index == size {
                self.write_index = 0;
            }
            self.elapsed += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn probability_zero_is_dry_and_pattern_zero_disables_repeats() {
        let mut node = Stutter::new(
            48_000.0,
            128,
            [0.125, 0.8, 0.3, 0.2, 0.0, 255.0, 120.0, 1.0],
        );
        let input = [0.25; 128];
        let mut left = [0.0; 128];
        let mut right = [0.0; 128];
        node.process_planar([&input, &input], [&mut left, &mut right]);
        assert_eq!(left, input);
        assert_eq!(right, input);
        node.reset_to([0.125, 0.8, 0.3, 0.2, 1.0, 0.0, 120.0, 1.0]);
        node.process_planar([&input, &input], [&mut left, &mut right]);
        assert_eq!(left, input);
    }

    #[test]
    fn stutter_slice_gate_and_wrap_boundaries_have_zero_step_clicks() {
        let sr = 48_000.0;
        let frames = 72_000; // 1.5s across many slices
        let input: Vec<f32> = (0..frames)
            .map(|i| (2.0 * PI * 220.0 * i as f32 / sr).sin() * 0.35)
            .collect();

        for (len_beats, gate, pattern) in [
            (0.125f32, 0.88f32, 1.0f32),
            (0.125f32, 1.0f32, 255.0f32),
            (0.0625f32, 0.75f32, 255.0f32),
        ] {
            let mut node = Stutter::new(
                sr,
                128,
                [len_beats, gate, 0.0, 0.0, 1.0, pattern, 124.0, 1.0],
            );
            let mut out_l = vec![0.0f32; frames];
            let mut out_r = vec![0.0f32; frames];
            for off in (0..frames).step_by(128) {
                let end = (off + 128).min(frames);
                node.process_planar(
                    [&input[off..end], &input[off..end]],
                    [&mut out_l[off..end], &mut out_r[off..end]],
                );
            }
            assert!(out_l.iter().all(|v| v.is_finite()));
            let max_jump = out_l
                .windows(2)
                .map(|w| (w[1] - w[0]).abs())
                .fold(0.0f32, f32::max);
            assert!(
                max_jump < 0.025,
                "stutter(len={len_beats}, gate={gate}, pat={pattern}) had step click max_jump={max_jump}"
            );
            let rms = (out_l[16_000..].iter().map(|v| v * v).sum::<f32>()
                / (out_l.len() - 16_000) as f32)
                .sqrt();
            assert!(
                rms > 0.12,
                "stutter(len={len_beats}, gate={gate}, pat={pattern}) went silent (rms={rms})"
            );
        }
    }

    #[test]
    fn hold_mode_subdivide_latched_preserves_frozen_phrase_across_length_changes() {
        let sr = 10_000.0; // 1 beat at 120 BPM = 5,000 samples
        let mut node = Stutter::new(sr, 128, [1.0, 1.0, 0.0, 0.0, 1.0, 255.0, 120.0, 1.0]);
        assert!(node.set_parameter(9, 2.0)); // External trigger/gate
        assert!(node.set_parameter(10, 1.0)); // SubdivideLatched
        assert_eq!(node.target_parameter(10), Some(1.0));

        // Feed 1 beat of +0.6 (the vocal phrase we want to latch), then hold gate high
        // while feeding -0.6 (brand new live audio that must NOT overwrite the frozen phrase).
        let phrase = [0.6_f32; 5_000];
        let mut out_l = vec![0.0_f32; 5_000];
        let mut out_r = vec![0.0_f32; 5_000];
        let gate_low = [0.0_f32; 5_000];
        node.process_planar_with_cv(
            [&phrase, &phrase],
            None,
            Some(&gate_low),
            [&mut out_l, &mut out_r],
        );

        // Engage gate high for 1_000 samples (latches the +0.6 phrase), then subdivide lengthBeats
        // from 1.0 -> 0.25 -> 0.125 while live input is -0.6.
        let new_live = [-0.6_f32; 2_000];
        let gate_high = [1.0_f32; 2_000];
        let mut hold_l = vec![0.0_f32; 2_000];
        let mut hold_r = vec![0.0_f32; 2_000];
        node.process_planar_with_cv(
            [&new_live[..1_000], &new_live[..1_000]],
            None,
            Some(&gate_high[..1_000]),
            [&mut hold_l[..1_000], &mut hold_r[..1_000]],
        );

        // Subdivide to 1/4 beat (1,250 samples) while still holding gate high.
        assert!(node.set_parameter(0, 0.25));
        node.process_planar_with_cv(
            [&new_live, &new_live],
            None,
            Some(&gate_high),
            [&mut hold_l, &mut hold_r],
        );
        // Output must still be positive (+0.6 frozen phrase), NOT recaptured (-0.6)!
        let mean_after_subdivide: f32 = hold_l[500..1_500].iter().sum::<f32>() / 1_000.0;
        assert!(
            mean_after_subdivide > 0.4,
            "SubdivideLatched must keep frozen +0.6 phrase, got mean={mean_after_subdivide}"
        );

        // Hold for > 9 seconds of silence (exceeding the 8s ring + padding): frozen phrase must NOT be overwritten!
        let silence = [0.0_f32; 10_000];
        let gate_long = [1.0_f32; 10_000];
        let mut long_l = vec![0.0_f32; 10_000];
        let mut long_r = vec![0.0_f32; 10_000];
        for _ in 0..9 {
            node.process_planar_with_cv(
                [&silence, &silence],
                None,
                Some(&gate_long),
                [&mut long_l, &mut long_r],
            );
        }
        let mean_after_9s: f32 = long_l[2_000..4_000].iter().sum::<f32>() / 2_000.0;
        assert!(
            mean_after_9s > 0.4,
            "SubdivideLatched must protect frozen phrase past 8s ring wrap, got mean={mean_after_9s}"
        );
    }

    #[test]
    fn hold_mode_resize_at_exact_subdivision_boundary_has_no_zero_jump() {
        let sr = 48_000.0; // 1 beat at 120 BPM = 24,000 samples
        let mut node = Stutter::new(sr, 128, [1.0, 1.0, 0.0, 0.0, 1.0, 255.0, 120.0, 1.0]);
        assert!(node.set_parameter(9, 2.0));
        assert!(node.set_parameter(10, 1.0));

        let dc = [0.5_f32; 24_000];
        let gate_low = [0.0_f32; 24_000];
        let mut out_l = vec![0.0_f32; 24_000];
        let mut out_r = vec![0.0_f32; 24_000];
        node.process_planar_with_cv([&dc, &dc], None, Some(&gate_low), [&mut out_l, &mut out_r]);

        // Hold gate high for exactly 12,000 samples (half a beat), then shrink to 0.5 beats.
        let gate_high = [1.0_f32; 12_000];
        let mut hold_l = vec![0.0_f32; 12_000];
        let mut hold_r = vec![0.0_f32; 12_000];
        node.process_planar_with_cv(
            [&dc[..12_000], &dc[..12_000]],
            None,
            Some(&gate_high),
            [&mut hold_l, &mut hold_r],
        );
        let before = *hold_l.last().unwrap();
        assert!(before > 0.45);

        assert!(node.set_parameter(0, 0.5));
        let mut after_l = vec![0.0_f32; 256];
        let mut after_r = vec![0.0_f32; 256];
        node.process_planar_with_cv(
            [&dc[..256], &dc[..256]],
            None,
            Some(&gate_high[..256]),
            [&mut after_l, &mut after_r],
        );
        let first_jump = (after_l[0] - before).abs();
        assert!(
            first_jump < 0.05,
            "resize must not jump to zero on sample 0: before={before}, after0={}",
            after_l[0]
        );
    }

    #[test]
    fn audio_rate_floor_and_cumulative_upward_pitch_ramp_work_and_reset() {
        let sr = 48_000.0;
        let mut node = Stutter::new(sr, 128, [0.5, 1.0, 0.0, 0.0, 1.0, 255.0, 131.0, 1.0]);
        assert!(node.set_parameter(9, 2.0)); // External gate
        assert!(node.set_parameter(10, 1.0)); // SubdivideLatched
        assert!(node.set_parameter(0, 0.015_625)); // 1/256 beat (~343 samples @ 131 BPM)
        assert!((node.target_parameter(0).unwrap() - 0.015_625).abs() < 1e-6);
        assert!(node.set_parameter(11, 2.0)); // +2 semitones per repeat

        // Feed a 220 Hz sine to fill ring buffer while gate is low.
        let n_fill = 4800;
        let sine: Vec<f32> = (0..n_fill)
            .map(|i| 0.6 * (std::f32::consts::TAU * 220.0 * i as f32 / sr).sin())
            .collect();
        let gate_low = vec![0.0_f32; n_fill];
        let mut out_l = vec![0.0_f32; n_fill];
        let mut out_r = vec![0.0_f32; n_fill];
        node.process_planar_with_cv(
            [&sine, &sine],
            None,
            Some(&gate_low),
            [&mut out_l, &mut out_r],
        );

        // Now hold gate high at 0.125 beats (~2748 samples/repeat) for ~6 repeats.
        assert!(node.set_parameter(0, 0.125));
        let n_hold = 16_500;
        let silence = vec![0.0_f32; n_hold];
        let gate_high = vec![1.0_f32; n_hold];
        let mut hold_l = vec![0.0_f32; n_hold];
        let mut hold_r = vec![0.0_f32; n_hold];
        node.process_planar_with_cv(
            [&silence, &silence],
            None,
            Some(&gate_high),
            [&mut hold_l, &mut hold_r],
        );

        let count_zc = |slice: &[f32]| -> usize {
            slice
                .windows(2)
                .filter(|w| w[0] <= 0.0 && w[1] > 0.0)
                .count()
        };
        let early_zc = count_zc(&hold_l[200..2200]);
        let late_zc = count_zc(&hold_l[13_000..15_000]);
        assert!(
            late_zc > early_zc + 4,
            "cumulative upward pitchRampSemitones must raise pitch across repeats (no sample freeze): early_zc={early_zc}, late_zc={late_zc}"
        );

        // Drop gate low, then trigger clear_tail and verify reset & silence.
        let mut drop_l = vec![0.0_f32; 512];
        let mut drop_r = vec![0.0_f32; 512];
        node.process_planar_with_cv(
            [&silence[..512], &silence[..512]],
            None,
            Some(&gate_low[..512]),
            [&mut drop_l, &mut drop_r],
        );
        assert_eq!(node.active_repeat_count, 0);

        // Test audio-rate 1/256 beat buzz produces non-zero periodic output.
        assert!(node.set_parameter(0, 0.015_625));
        assert!(node.set_parameter(11, 0.0));
        node.process_planar_with_cv(
            [&sine[..2048], &sine[..2048]],
            None,
            Some(&gate_low[..2048]),
            [&mut out_l[..2048], &mut out_r[..2048]],
        );
        let mut buzz_l = vec![0.0_f32; 2048];
        let mut buzz_r = vec![0.0_f32; 2048];
        node.process_planar_with_cv(
            [&silence[..2048], &silence[..2048]],
            None,
            Some(&gate_high[..2048]),
            [&mut buzz_l, &mut buzz_r],
        );
        let buzz_peak = buzz_l.iter().fold(0.0_f32, |m, &s| m.max(s.abs()));
        assert!(
            buzz_peak > 0.2,
            "1/256 beat stutter must buzz audibly: peak={buzz_peak}"
        );

        // RIVET-20: filterMode (Highpass/Bandpass), stereoSpread, and rateRamp acceleration.
        assert!(node.set_parameter(0, 0.25)); // 1/4 beat start
        assert!(node.set_parameter(2, 0.8)); // strong filter decay
        assert!(node.set_parameter(12, 1.0)); // Highpass
        assert!(node.set_parameter(13, 0.75)); // stereoSpread
        assert!(node.set_parameter(14, 0.8)); // rateRamp acceleration
        node.process_planar_with_cv(
            [&sine, &sine],
            None,
            Some(&gate_low),
            [&mut out_l, &mut out_r],
        );
        let mut riser_l = vec![0.0_f32; n_hold];
        let mut riser_r = vec![0.0_f32; n_hold];
        node.process_planar_with_cv(
            [&silence, &silence],
            None,
            Some(&gate_high),
            [&mut riser_l, &mut riser_r],
        );
        assert!(
            node.active_seg_len < node.latched_seg_len,
            "rateRamp must accelerate active_seg_len below latched_seg_len across repeats: latched={}, end={}",
            node.latched_seg_len,
            node.active_seg_len
        );
        let stereo_diff = riser_l
            .iter()
            .zip(&riser_r)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0_f32, f32::max);
        assert!(
            stereo_diff > 0.05,
            "stereoSpread must widen L/R channels on mono source: max_diff={stereo_diff}"
        );
    }

    #[test]
    fn subdivide_latched_expands_past_initial_latch_without_stale_bleed() {
        let sr = 48_000.0; // 1 beat at 120 BPM = 24,000 samples
        let mut node = Stutter::new(sr, 128, [0.125, 1.0, 0.0, 0.0, 1.0, 255.0, 120.0, 1.0]);
        assert!(node.set_parameter(9, 2.0)); // External gate
        assert!(node.set_parameter(10, 1.0)); // SubdivideLatched

        // Fill ring with negative (-0.8) stale history, then a 3,000-sample (0.125-beat) +0.6 slice.
        let stale = vec![-0.8_f32; 24_000];
        let gate_low = vec![0.0_f32; 24_000];
        let (mut ol, mut or) = (vec![0.0_f32; 24_000], vec![0.0_f32; 24_000]);
        node.process_planar_with_cv([&stale, &stale], None, Some(&gate_low), [&mut ol, &mut or]);

        let latched_phrase = vec![0.6_f32; 3_000];
        node.process_planar_with_cv(
            [&latched_phrase, &latched_phrase],
            None,
            Some(&gate_low[..3_000]),
            [&mut ol[..3_000], &mut or[..3_000]],
        );

        // Latch at 1/32 (0.125 beats = 3,000 samples).
        let gate_high = vec![1.0_f32; 24_000];
        let live_neg = vec![-0.5_f32; 24_000];
        let (mut hl, mut hr) = (vec![0.0_f32; 3_000], vec![0.0_f32; 3_000]);
        node.process_planar_with_cv(
            [&live_neg[..3_000], &live_neg[..3_000]],
            None,
            Some(&gate_high[..3_000]),
            [&mut hl, &mut hr],
        );
        assert_eq!(node.latched_seg_len, 3_000);
        assert_eq!(node.active_seg_len, 3_000);

        // Expand lengthBeats to 0.5 beats (12,000 samples) while holding gate high!
        assert!(node.set_parameter(0, 0.5));
        let (mut el, mut er) = (vec![0.0_f32; 24_000], vec![0.0_f32; 24_000]);
        node.process_planar_with_cv(
            [&live_neg, &live_neg],
            None,
            Some(&gate_high),
            [&mut el, &mut er],
        );
        assert_eq!(
            node.active_seg_len, 12_000,
            "SubdivideLatched must expand active_seg_len past initial latched_seg_len"
        );
        // Must NEVER bleed negative (-0.8 stale or -0.5 live) audio during the expanded silent gap!
        let min_sample = el.iter().copied().fold(f32::INFINITY, f32::min);
        assert!(
            min_sample >= -0.02,
            "expanded SubdivideLatched leaked stale/live negative audio: min={min_sample}"
        );
        // Frozen +0.6 slice must still repeat cleanly at the 12,000-sample expanded interval!
        let second_hit_peak = el[12_000..15_000].iter().copied().fold(0.0_f32, f32::max);
        assert!(
            second_hit_peak > 0.45,
            "frozen slice must repeat cleanly at expanded 0.5-beat interval: peak={second_hit_peak}"
        );
    }

    #[test]
    fn external_subdivide_latched_after_mix_zero_idle_and_clear_tail_always_latches_live_audio() {
        let sr = 48_000.0_f32;
        let block = 128_usize;
        let zero = vec![0.0_f32; block];
        let gate_low = vec![0.0_f32; block];
        let gate_high = vec![1.0_f32; block];
        let tone: Vec<f32> = (0..block)
            .map(|i| 0.7 * (std::f32::consts::TAU * 330.0 * i as f32 / sr).sin())
            .collect();

        // Sweep idle durations including Clip 13's exact 21.688 s offset, keeping default
        // `random = 0.5` so any bogus internal PRNG coin-flip in the mix==0 fast path fails!
        for &idle_sec in &[0.5_f64, 1.9, 5.0, 21.688] {
            let mut node = Stutter::new(sr, block, [4.0, 1.0, 0.0, 0.0, 0.5, 255.0, 120.0, 0.0]);
            assert!(node.set_parameter(9, 2.0)); // External
            assert!(node.set_parameter(10, 1.0)); // SubdivideLatched

            let (mut ol, mut or) = (vec![0.0_f32; block], vec![0.0_f32; block]);
            // Trigger CLEAR_TAIL while idle, then coast at mix == 0 for `idle_sec`.
            node.trigger_clear_tail();
            let idle_blocks = ((idle_sec * f64::from(sr)) / block as f64).round() as usize;
            for _ in 0..idle_blocks {
                node.process_planar_with_cv(
                    [&zero, &zero],
                    None,
                    Some(&gate_low),
                    [&mut ol, &mut or],
                );
            }
            assert!(
                !node.active,
                "External stutter must never self-activate during mix==0 idle (idle_sec={idle_sec})"
            );

            // Feed 0.5 s (1 beat @ 120 BPM) of live audio while mix == 0, gate == 0.
            let phrase_blocks = ((0.5 * f64::from(sr)) / block as f64).round() as usize;
            for _ in 0..phrase_blocks {
                node.process_planar_with_cv(
                    [&tone, &tone],
                    None,
                    Some(&gate_low),
                    [&mut ol, &mut or],
                );
            }

            // Now latch gate = 1 and shorten to 0.25 beats (6,000 samples) while input goes silent,
            // testing BOTH simultaneous mix=1 and gate-before-mix (gate=1 at mix=0 for 2 blocks).
            assert!(node.set_parameter(0, 0.25));
            for _ in 0..2 {
                node.process_planar_with_cv(
                    [&zero, &zero],
                    None,
                    Some(&gate_high),
                    [&mut ol, &mut or],
                );
            }
            assert!(
                node.active && node.latched_seg_len >= 5_900,
                "gate=1 at mix==0 must still latch live phrase cleanly (idle_sec={idle_sec}, active={}, latched={})",
                node.active,
                node.latched_seg_len
            );
            assert!(node.set_parameter(7, 1.0)); // mix -> 1.0

            let mut looped_peak = 0.0_f32;
            for _ in 0..200 {
                node.process_planar_with_cv(
                    [&zero, &zero],
                    None,
                    Some(&gate_high),
                    [&mut ol, &mut or],
                );
                for &s in ol.iter().chain(&or) {
                    looped_peak = looped_peak.max(s.abs());
                }
            }
            assert!(
                looped_peak > 0.4,
                "External SubdivideLatched stutter must deterministically loop live phrase after {idle_sec}s idle (peak={looped_peak})"
            );
        }
    }
}
