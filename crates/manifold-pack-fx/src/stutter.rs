//! Deterministic stereo StutterNode port with an eight-second prepared ring
//! and raised-cosine de-click envelopes on every slice/gate/wrap boundary.

use std::f32::consts::PI;

pub const PARAM_COUNT: usize = 8;
pub const DEFAULTS: [f32; PARAM_COUNT] = [0.5, 0.8, 0.3, 0.2, 0.5, 255.0, 120.0, 1.0];

pub fn set_value(params: &mut [f32; PARAM_COUNT], id: u32, value: f32) -> bool {
    if !value.is_finite() || id as usize >= PARAM_COUNT {
        return false;
    }
    params[id as usize] = match id {
        0 => value.clamp(0.0625, 8.0),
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
    elapsed: usize,
    read_start: usize,
    read_phase: f64,
    step_counter: i32,
    lowpass: [f32; 2],
    random_seed: u64,
    tempo_sync: bool,
    host_bpm: Option<f32>,
    trigger_mode: u8, // 0=Auto (external if trigger/gate patched), 1=Internal, 2=External
    prev_trigger: f32,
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
            elapsed: 1,
            read_start: 0,
            read_phase: 0.0,
            step_counter: 0,
            lowpass: [0.0; 2],
            random_seed: 12345,
            tempo_sync: false,
            host_bpm: None,
            trigger_mode: 0,
            prev_trigger: 0.0,
        }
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
        self.elapsed = 1;
        self.read_start = 0;
        self.read_phase = 0.0;
        self.step_counter = 0;
        self.lowpass = [0.0; 2];
        self.prev_trigger = 0.0;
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
                self.trigger_mode = value.round().clamp(0.0, 2.0) as u8;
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

        // Fast dry pass when mix has settled at 0: still records the rolling ring so
        // engaging stutter later catches live history with zero gap, while skipping
        // segment playback, lowpass, and interpolation.
        if self.target[7] <= 1e-6 && self.current[7] <= 1e-6 {
            self.current[7] = 0.0;
            for id in [0, 1, 2, 3, 4] {
                self.current[id] = self.target[id];
            }
            let seg_len = ((beat_sec * self.current[0] * self.sample_rate).round() as usize)
                .clamp(64, size - 2);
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
            self.ring[0][self.write_index] = dry[0];
            self.ring[1][self.write_index] = dry[1];
            self.stamps[self.write_index] = self.generation;

            if use_external {
                let next_seg = ((beat_sec * self.current[0] * self.sample_rate).round() as usize)
                    .clamp(64, size - 2);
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
                    self.read_start = (self.write_index + size - next_seg) % size;
                    self.active = true;
                    self.active_seg_len = next_seg;
                    self.elapsed = 0;
                    self.read_phase = 0.0;
                    self.step_counter += 1;
                } else if let Some(high) = gate_high {
                    if high {
                        if !self.active || self.elapsed >= self.active_seg_len {
                            let read_stamped = self.stamps[self.read_start] == self.generation;
                            if !self.active || !read_stamped || next_seg != self.active_seg_len {
                                self.read_start = (self.write_index + size - next_seg) % size;
                            }
                            self.active = true;
                            self.active_seg_len = next_seg;
                            self.elapsed = 0;
                            self.read_phase = 0.0;
                            self.step_counter += 1;
                        }
                    } else {
                        self.active = false;
                    }
                } else if self.active && self.elapsed >= self.active_seg_len {
                    self.active = false;
                }
            } else if self.elapsed >= self.active_seg_len {
                let next_seg = ((beat_sec * self.current[0] * self.sample_rate).round() as usize)
                    .clamp(64, size - 2);
                let pattern_on = ((pattern >> (self.step_counter & 7)) & 1) != 0;
                let random_on = self.next_random_float() <= self.current[4];
                let next_active = pattern_on && random_on;
                // Re-capture a fresh slice when entering active stutter from dry,
                // or continue repeating the latched slice seamlessly when staying active.
                let read_stamped = self.stamps[self.read_start] == self.generation;
                if !self.active || !next_active || !read_stamped || next_seg != self.active_seg_len
                {
                    self.read_start = (self.write_index + size - next_seg) % size;
                }
                self.active = next_active;
                self.active_seg_len = next_seg;
                self.elapsed = 0;
                self.read_phase = 0.0;
                self.step_counter += 1;
            }

            let target_blend = if self.active { 1.0f32 } else { 0.0f32 };
            self.active_blend += (target_blend - self.active_blend) * self.blend_smooth;

            let seg_len = self.active_seg_len.max(64);
            let gated = ((seg_len as f32 * self.current[1]).round() as usize).clamp(1, seg_len);
            // Smooth raised-cosine de-click window on every slice start, gate-off, and wrap edge
            let fade = max_fade.min(gated / 2).max(1);

            let mut repeat_out = [0.0f32; 2];
            if self.active_blend > 1e-5 {
                if self.elapsed < gated {
                    let progress = self.elapsed as f32 / seg_len as f32;
                    let pitch_factor = (1.0 - self.current[3] * progress).max(0.5);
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
                    // Transparent when filterDecay == 0; progressive lowpass darkening as it increases
                    let lp_alpha = (1.0 - self.current[2] * progress * 0.85).clamp(0.08, 1.0);
                    let read_pos = self.read_phase.min((seg_len.saturating_sub(1)) as f64);
                    for ch in 0..2 {
                        let raw = self.read_ring(ch, read_pos) * decay;
                        self.lowpass[ch] += lp_alpha * (raw - self.lowpass[ch]);
                        repeat_out[ch] = self.lowpass[ch] * env;
                    }
                    self.read_phase += f64::from(pitch_factor);
                } else {
                    for ch in 0..2 {
                        self.lowpass[ch] *= 0.94;
                    }
                }
            } else {
                self.lowpass = dry;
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
}
