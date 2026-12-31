//! Platform-independent audio kernels. The prepared filter allocates nothing in process.

pub mod descriptor_catalog;
pub mod node_catalog;
pub mod parameter_catalog;
pub use graph::{QUALITY_FLAG_NODE_SCALING, QUALITY_FLAG_VOICE_CAP, QualityReport};
pub use manifold_node::{
    BarBeatPosition, FOA_CHANNELS, MeterPoint, PARTIALS_BLOCK_FLOATS, QualityMode, QualityTier,
    TempoCurve, TempoMap, TempoMapError, TempoPoint, TransportSpan, TransportState, custom_node,
    events, export_node_module, graph_cmd, node_abi, resource,
};

#[cfg(test)]
mod custom_node_tests;

// Official DSP packs (fx, spectral, sampler, looper, tape, main) are not linked
// here: they are `manifold-node-v1` custom nodes that hosts register in a
// `NodeRegistry` and compile through `NodeKind::Custom`.

pub mod ad_envelope;
pub mod audio_fm;
pub mod audio_switch;
pub mod audio_sync;
pub mod audio_tap;
pub mod control_math;
pub mod cv_compare;
pub mod cv_range;
pub mod cv_utilities;
pub mod dc_blocker;
pub mod denormals;
pub mod envelope;
pub mod envelope_follower;
pub mod extended_additive;
pub mod feedback_zone;
pub mod graph;
pub mod io;
pub mod lfo;
pub mod midi_arpeggiator;
pub mod midi_channel_split;
pub mod midi_cv;
pub mod midi_merge;
pub mod midi_note_filter;
pub mod midi_note_router;
pub mod midi_note_split;
pub mod midi_scale_quantizer;
pub mod midi_split;
pub mod midi_switch;
pub mod midi_transpose;
pub mod midi_velocity_mapper;
pub mod morph;
pub mod morph_physics;
pub mod noise;
pub mod oscillator;
pub use manifold_node::oversample;
pub mod panner;
pub mod phrase_gain;
pub mod pitch_motion;
pub mod pitch_nodes;
pub mod pitch_routing;
pub mod remote_control;
pub mod ring_modulator;
pub mod short_delay;
pub mod signal_analysis;
pub mod slew_limiter;
pub use manifold_node::timeline;
pub mod voice;
pub mod voice_allocator;
pub mod voronoi;
pub mod wave_add_oscillator;

use std::f32::consts::PI;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum FilterMode {
    Lowpass = 0,
    Bandpass = 1,
    Highpass = 2,
    Notch = 3,
}

impl FilterMode {
    fn from_parameter(value: f32) -> Self {
        match value.round().clamp(0.0, 3.0) as u32 {
            1 => Self::Bandpass,
            2 => Self::Highpass,
            3 => Self::Notch,
            _ => Self::Lowpass,
        }
    }
}

#[derive(Clone, Copy, Default)]
struct ChannelState {
    ic1eq: f32,
    ic2eq: f32,
}

/// Port of the legacy Standalone Filter's `SVFNode` scalar path.
/// One instance belongs to one audio stream. Parameter changes target the next sample.
pub struct Filter {
    sample_rate: f32,
    mode: FilterMode,
    cutoff: f32,
    target_cutoff: f32,
    cutoff_r: f32,
    target_cutoff_r: f32,
    resonance: f32,
    target_resonance: f32,
    resonance_r: f32,
    target_resonance_r: f32,
    drive: f32,
    target_drive: f32,
    cutoff_smoothing: f32,
    resonance_smoothing: f32,
    drive_smoothing: f32,
    state: [ChannelState; 2],
    cached_cutoff: f32,
    cached_resonance: f32,
    cached_k: f32,
    cached_a1: f32,
    cached_a2: f32,
    cached_a3: f32,
    cached_cutoff_r: f32,
    cached_resonance_r: f32,
    cached_k_r: f32,
    cached_a1_r: f32,
    cached_a2_r: f32,
    cached_a3_r: f32,
    non_finite_faults: u64,
}

impl Filter {
    pub fn new(sample_rate: f32) -> Self {
        let sample_rate = if sample_rate.is_finite() && sample_rate > 1.0 {
            sample_rate
        } else {
            44_100.0
        };
        Self {
            sample_rate,
            mode: FilterMode::Lowpass,
            cutoff: 3200.0,
            target_cutoff: 3200.0,
            cutoff_r: 3200.0,
            target_cutoff_r: 3200.0,
            resonance: 0.75,
            target_resonance: 0.75,
            resonance_r: 0.75,
            target_resonance_r: 0.75,
            drive: 0.0,
            target_drive: 0.0,
            cutoff_smoothing: (1.0 - (-1.0 / (0.020 * sample_rate)).exp()).clamp(0.0001, 1.0),
            resonance_smoothing: (1.0 - (-1.0 / (0.010 * sample_rate)).exp()).clamp(0.0001, 1.0),
            drive_smoothing: (1.0 - (-1.0 / (0.010 * sample_rate)).exp()).clamp(0.0001, 1.0),
            state: [ChannelState::default(); 2],
            cached_cutoff: -1.0,
            cached_resonance: -1.0,
            cached_k: 0.0,
            cached_a1: 0.0,
            cached_a2: 0.0,
            cached_a3: 0.0,
            cached_cutoff_r: -1.0,
            cached_resonance_r: -1.0,
            cached_k_r: 0.0,
            cached_a1_r: 0.0,
            cached_a2_r: 0.0,
            cached_a3_r: 0.0,
            non_finite_faults: 0,
        }
    }

    /// Allocation-free diagnostic counter of non-finite audio/CV or integrator
    /// fault recoveries observed by this filter instance.
    pub fn non_finite_faults(&self) -> u64 {
        self.non_finite_faults
    }

    pub fn clear_non_finite_faults(&mut self) {
        self.non_finite_faults = 0;
    }

    pub fn mode(&self) -> FilterMode {
        self.mode
    }

    /// Copy bounded integrator/smoothing history, retaining the candidate's
    /// authored targets. Used when the same instance survives a live graph edit.
    pub fn transfer_processing_state_from(&mut self, previous: &Self) -> bool {
        if self.sample_rate != previous.sample_rate {
            return false;
        }
        for (dst, src) in self.state.iter_mut().zip(previous.state.iter()) {
            *dst = if src.ic1eq.is_finite() && src.ic2eq.is_finite() {
                *src
            } else {
                ChannelState::default()
            };
        }
        self.cutoff = if previous.cutoff.is_finite() {
            previous.cutoff.clamp(20.0, 20_000.0)
        } else {
            self.target_cutoff
        };
        self.cutoff_r = if previous.cutoff_r.is_finite() {
            previous.cutoff_r.clamp(20.0, 20_000.0)
        } else {
            self.target_cutoff_r
        };
        self.resonance = if previous.resonance.is_finite() {
            previous.resonance.clamp(0.06, 1.0)
        } else {
            self.target_resonance
        };
        self.resonance_r = if previous.resonance_r.is_finite() {
            previous.resonance_r.clamp(0.06, 1.0)
        } else {
            self.target_resonance_r
        };
        self.drive = if previous.drive.is_finite() {
            previous.drive.clamp(0.0, 10.0)
        } else {
            self.target_drive
        };
        true
    }
    // Getters report the authored target; the same-named `cutoff`/`resonance`/`drive`
    // fields hold the smoothed per-sample value the filter is gliding through.
    #[allow(clippy::misnamed_getters)]
    pub fn cutoff(&self) -> f32 {
        self.target_cutoff
    }
    #[allow(clippy::misnamed_getters)]
    pub fn resonance(&self) -> f32 {
        self.target_resonance
    }
    #[allow(clippy::misnamed_getters)]
    pub fn drive(&self) -> f32 {
        self.target_drive
    }

    /// Stable project parameter IDs: 0 mode, 1 cutoff Hz, 2 resonance, 3 drive.
    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        match id {
            0 => self.mode = FilterMode::from_parameter(value),
            1 => {
                let c = value.clamp(20.0, 20_000.0);
                self.target_cutoff = c;
                self.target_cutoff_r = c;
            }
            2 => {
                let r = value.clamp(0.06, 1.0);
                self.target_resonance = r;
                self.target_resonance_r = r;
            }
            3 => self.target_drive = value.clamp(0.0, 10.0),
            _ => return false,
        }
        true
    }

    /// Stereo per-channel parameter setter (`id == 1` cutoff, `id == 2` resonance).
    /// Zero overhead when `left == right` (mono fast path in `process_planar_with_cv`).
    pub fn set_parameter_stereo(&mut self, id: u32, left: f32, right: f32) -> bool {
        if !left.is_finite() || !right.is_finite() {
            return false;
        }
        match id {
            1 => {
                self.target_cutoff = left.clamp(20.0, 20_000.0);
                self.target_cutoff_r = right.clamp(20.0, 20_000.0);
                true
            }
            2 => {
                self.target_resonance = left.clamp(0.06, 1.0);
                self.target_resonance_r = right.clamp(0.06, 1.0);
                true
            }
            _ => self.set_parameter(id, 0.5 * (left + right)),
        }
    }

    pub fn reset(&mut self) {
        self.state = [ChannelState::default(); 2];
    }

    /// Apply authored values before processing begins or after a slot type switch.
    pub fn settle(&mut self) {
        self.cutoff = self.target_cutoff;
        self.cutoff_r = self.target_cutoff_r;
        self.resonance = self.target_resonance;
        self.resonance_r = self.target_resonance_r;
        self.drive = self.target_drive;
        self.reset();
    }

    /// Planar stereo f32 buffers, equal lengths. No allocations, locks, or host calls.
    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        self.process_planar_with_cv(input, output, None, 0.0);
    }

    /// Optional bipolar control modulates the cutoff target in Hz per sample.
    /// The ordinary 20 ms cutoff smoother still applies after modulation.
    pub fn process_planar_with_cv(
        &mut self,
        input: [&[f32]; 2],
        output: [&mut [f32]; 2],
        cv: Option<&[f32]>,
        depth_hz: f32,
    ) {
        let [left_in, right_in] = input;
        let [left_out, right_out] = output;
        assert_eq!(left_in.len(), right_in.len());
        assert_eq!(left_in.len(), left_out.len());
        assert_eq!(left_in.len(), right_out.len());
        if let Some(cv) = cv {
            assert_eq!(left_in.len(), cv.len());
        }

        let max_cutoff = 0.42 * self.sample_rate;
        let pi_over_sr = PI / self.sample_rate;
        let mut c_cut = self.cached_cutoff;
        let mut c_res = self.cached_resonance;
        let mut k = self.cached_k;
        let mut a1 = self.cached_a1;
        let mut a2 = self.cached_a2;
        let mut a3 = self.cached_a3;
        let mut c_cut_r = self.cached_cutoff_r;
        let mut c_res_r = self.cached_resonance_r;
        let mut k_r = self.cached_k_r;
        let mut a1_r = self.cached_a1_r;
        let mut a2_r = self.cached_a2_r;
        let mut a3_r = self.cached_a3_r;

        let stereo_split = (self.target_cutoff - self.target_cutoff_r).abs() > 1e-4
            || (self.cutoff - self.cutoff_r).abs() > 1e-4
            || (self.target_resonance - self.target_resonance_r).abs() > 1e-5
            || (self.resonance - self.resonance_r).abs() > 1e-5;

        let depth_finite = depth_hz.is_finite();
        for index in 0..left_in.len() {
            let cv_offset = match cv {
                Some(cv) => {
                    let mod_val = cv[index];
                    if mod_val.is_finite() && depth_finite {
                        mod_val * depth_hz
                    } else {
                        self.non_finite_faults = self.non_finite_faults.saturating_add(1);
                        0.0
                    }
                }
                None => 0.0,
            };
            let requested_cutoff = (self.target_cutoff + cv_offset).clamp(20.0, 20_000.0);
            if !self.cutoff.is_finite() {
                self.cutoff = self.target_cutoff;
                self.non_finite_faults = self.non_finite_faults.saturating_add(1);
            }
            if !self.resonance.is_finite() {
                self.resonance = self.target_resonance;
                self.non_finite_faults = self.non_finite_faults.saturating_add(1);
            }
            if !self.drive.is_finite() {
                self.drive = self.target_drive;
                self.non_finite_faults = self.non_finite_faults.saturating_add(1);
            }
            self.cutoff += (requested_cutoff - self.cutoff) * self.cutoff_smoothing;
            self.resonance += (self.target_resonance - self.resonance) * self.resonance_smoothing;
            self.drive += (self.target_drive - self.drive) * self.drive_smoothing;
            self.cutoff = manifold_node::dsp_math::flush_denormal(self.cutoff);
            self.resonance = manifold_node::dsp_math::flush_denormal(self.resonance);
            self.drive = manifold_node::dsp_math::flush_denormal(self.drive);

            let cutoff = self.cutoff.clamp(20.0, max_cutoff);
            let resonance = self.resonance.clamp(0.06, 1.0);
            if (cutoff - c_cut).abs() > 1e-4 * cutoff || (resonance - c_res).abs() > 1e-5 {
                let g = manifold_node::dsp_math::fast_tan(pi_over_sr * cutoff).min(8.0);
                k = 2.0 * (1.0 - resonance * 0.85);
                a1 = 1.0 / (1.0 + g * (g + k));
                a2 = g * a1;
                a3 = g * a2;
                c_cut = cutoff;
                c_res = resonance;
            }

            left_out[index] = self.process_sample(left_in[index], 0, k, a1, a2, a3);
            if stereo_split {
                let requested_cutoff_r = (self.target_cutoff_r + cv_offset).clamp(20.0, 20_000.0);
                if !self.cutoff_r.is_finite() {
                    self.cutoff_r = self.target_cutoff_r;
                    self.non_finite_faults = self.non_finite_faults.saturating_add(1);
                }
                if !self.resonance_r.is_finite() {
                    self.resonance_r = self.target_resonance_r;
                    self.non_finite_faults = self.non_finite_faults.saturating_add(1);
                }
                self.cutoff_r += (requested_cutoff_r - self.cutoff_r) * self.cutoff_smoothing;
                self.resonance_r +=
                    (self.target_resonance_r - self.resonance_r) * self.resonance_smoothing;
                let cutoff_r = self.cutoff_r.clamp(20.0, max_cutoff);
                let resonance_r = self.resonance_r.clamp(0.06, 1.0);
                if (cutoff_r - c_cut_r).abs() > 1e-4 * cutoff_r
                    || (resonance_r - c_res_r).abs() > 1e-5
                {
                    let g_r = manifold_node::dsp_math::fast_tan(pi_over_sr * cutoff_r).min(8.0);
                    k_r = 2.0 * (1.0 - resonance_r * 0.85);
                    a1_r = 1.0 / (1.0 + g_r * (g_r + k_r));
                    a2_r = g_r * a1_r;
                    a3_r = g_r * a2_r;
                    c_cut_r = cutoff_r;
                    c_res_r = resonance_r;
                }
                right_out[index] = self.process_sample(right_in[index], 1, k_r, a1_r, a2_r, a3_r);
            } else {
                self.cutoff_r = self.cutoff;
                self.resonance_r = self.resonance;
                right_out[index] = self.process_sample(right_in[index], 1, k, a1, a2, a3);
            }
        }
        self.cached_cutoff = c_cut;
        self.cached_resonance = c_res;
        self.cached_k = k;
        self.cached_a1 = a1;
        self.cached_a2 = a2;
        self.cached_a3 = a3;
        self.cached_cutoff_r = c_cut_r;
        self.cached_resonance_r = c_res_r;
        self.cached_k_r = k_r;
        self.cached_a1_r = a1_r;
        self.cached_a2_r = a2_r;
        self.cached_a3_r = a3_r;
    }

    #[inline]
    fn process_sample(
        &mut self,
        dry: f32,
        channel: usize,
        k: f32,
        a1: f32,
        a2: f32,
        a3: f32,
    ) -> f32 {
        if !dry.is_finite() {
            self.state[channel] = ChannelState::default();
            self.non_finite_faults = self.non_finite_faults.saturating_add(1);
            return 0.0;
        }
        // Continuous soft input drive: x / (1 + |d*x| * (1 + |d*x| / 3)); unity when drive == 0.
        let magnitude = (dry * self.drive).abs();
        let input = dry / (1.0 + magnitude * (1.0 + magnitude / 3.0));
        let state = &mut self.state[channel];
        let v3 = input - state.ic2eq;
        let v1 = a1 * state.ic1eq + a2 * v3;
        let v2 = state.ic2eq + a2 * state.ic1eq + a3 * v3;
        state.ic1eq = 2.0 * v1 - state.ic1eq;
        state.ic2eq = 2.0 * v2 - state.ic2eq;
        if !state.ic1eq.is_finite() || !state.ic2eq.is_finite() {
            *state = ChannelState::default();
            self.non_finite_faults = self.non_finite_faults.saturating_add(1);
            return dry;
        }
        // Avoid subnormal state values in long silent tails.
        state.ic1eq = manifold_node::dsp_math::flush_denormal(state.ic1eq);
        state.ic2eq = manifold_node::dsp_math::flush_denormal(state.ic2eq);
        let result = match self.mode {
            FilterMode::Lowpass => v2,
            FilterMode::Bandpass => v1,
            FilterMode::Highpass => input - k * v1 - v2,
            FilterMode::Notch => input - k * v1,
        };
        if result.is_finite() {
            result
        } else {
            *state = ChannelState::default();
            self.non_finite_faults = self.non_finite_faults.saturating_add(1);
            dry
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(filter: &mut Filter, input: &[f32]) -> Vec<f32> {
        let mut left = vec![0.0; input.len()];
        let mut right = vec![0.0; input.len()];
        filter.process_planar([input, input], [&mut left, &mut right]);
        assert_eq!(left, right);
        left
    }

    #[test]
    fn block_partition_preserves_state() {
        let input: Vec<_> = (0..1024).map(|n| (n as f32 * 0.03).sin() * 0.4).collect();
        let whole = run(&mut Filter::new(48_000.0), &input);
        let mut split_filter = Filter::new(48_000.0);
        let mut split = run(&mut split_filter, &input[..127]);
        split.extend(run(&mut split_filter, &input[127..]));
        assert_eq!(whole, split);
    }

    #[test]
    fn modes_produce_distinct_finite_signals() {
        let input: Vec<_> = (0..512).map(|n| (n as f32 * 0.19).sin() * 0.2).collect();
        let outputs: Vec<_> = (0..4)
            .map(|mode| {
                let mut filter = Filter::new(48_000.0);
                assert!(filter.set_parameter(0, mode as f32));
                run(&mut filter, &input)
            })
            .collect();
        assert!(outputs.iter().flatten().all(|value| value.is_finite()));
        assert!(outputs.windows(2).all(|pair| pair[0] != pair[1]));
    }

    #[test]
    fn public_resonance_range_retains_legacy_dsp_clamp() {
        let mut filter = Filter::new(48_000.0);
        assert!(filter.set_parameter(2, 2.0));
        assert_eq!(filter.resonance(), 1.0);
        assert!(!filter.set_parameter(1, f32::NAN));
    }

    #[test]
    fn live_filter_replacement_retains_history_and_new_target() {
        let input: Vec<_> = (0..1024).map(|n| (n as f32 * 0.19).sin() * 0.2).collect();
        let mut reference = Filter::new(48_000.0);
        run(&mut reference, &input[..512]);
        let mut replacement = Filter::new(48_000.0);
        replacement.set_parameter(1, 1200.0);
        replacement.settle();
        assert!(replacement.transfer_processing_state_from(&reference));
        assert_eq!(replacement.cutoff(), 1200.0);
        reference.set_parameter(1, 1200.0);
        assert_eq!(
            run(&mut replacement, &input[512..]),
            run(&mut reference, &input[512..])
        );
        assert!(!Filter::new(44_100.0).transfer_processing_state_from(&reference));
    }

    #[test]
    fn control_cutoff_changes_filter_without_changing_unmodulated_path() {
        let input: Vec<_> = (0..1024).map(|n| (n as f32 * 0.12).sin() * 0.3).collect();
        let cv = vec![1.0; input.len()];
        let mut baseline = Filter::new(48_000.0);
        baseline.set_parameter(1, 800.0);
        let ordinary = run(&mut baseline, &input);
        let mut zero_depth = Filter::new(48_000.0);
        zero_depth.set_parameter(1, 800.0);
        let mut zero = vec![0.0; input.len()];
        let mut zero_right = vec![0.0; input.len()];
        zero_depth.process_planar_with_cv(
            [&input, &input],
            [&mut zero, &mut zero_right],
            Some(&cv),
            0.0,
        );
        assert_eq!(ordinary, zero);
        let mut modulated = Filter::new(48_000.0);
        modulated.set_parameter(1, 800.0);
        let mut changed = vec![0.0; input.len()];
        let mut changed_right = vec![0.0; input.len()];
        modulated.process_planar_with_cv(
            [&input, &input],
            [&mut changed, &mut changed_right],
            Some(&cv),
            4000.0,
        );
        assert!(
            changed
                .iter()
                .zip(&ordinary)
                .any(|(a, b)| (a - b).abs() > 0.01)
        );
        assert_eq!(changed, changed_right);
    }

    #[test]
    fn svf_recovers_cleanly_from_non_finite_cv_and_depth() {
        let block = 512usize;
        let tone: Vec<f32> = (0..block).map(|n| (n as f32 * 0.11).sin() * 0.35).collect();
        let mut bad_cv = vec![0.0f32; block];
        bad_cv[0] = f32::NAN;
        bad_cv[16] = f32::INFINITY;
        bad_cv[32] = f32::NEG_INFINITY;

        let mut filter = Filter::new(48_000.0);
        filter.set_parameter(1, 1400.0);
        filter.set_parameter(2, 0.7);
        filter.settle();

        let (mut l, mut r) = (vec![0.0f32; block], vec![0.0f32; block]);
        filter.process_planar_with_cv([&tone, &tone], [&mut l, &mut r], Some(&bad_cv), 2000.0);
        assert!(l.iter().chain(&r).all(|s| s.is_finite()));
        assert_eq!(filter.non_finite_faults(), 3);

        // Non-finite depth_hz must also fall back without contaminating cutoff smoother.
        let finite_cv = vec![0.5f32; block];
        filter.process_planar_with_cv([&tone, &tone], [&mut l, &mut r], Some(&finite_cv), f32::NAN);
        assert!(l.iter().chain(&r).all(|s| s.is_finite()));
        assert_eq!(filter.non_finite_faults(), 3 + block as u64);

        // Subsequent finite CV + audio must respond cleanly and match a fresh settled filter.
        let mut reference = Filter::new(48_000.0);
        reference.set_parameter(1, 1400.0);
        reference.set_parameter(2, 0.7);
        reference.settle();
        let (mut rl, mut rr) = (vec![0.0f32; 2048], vec![0.0f32; 2048]);
        let (mut fl, mut fr) = (vec![0.0f32; 2048], vec![0.0f32; 2048]);
        let long_tone: Vec<f32> = (0..2048).map(|n| (n as f32 * 0.11).sin() * 0.35).collect();
        let valid_cv = vec![0.25f32; 2048];
        reference.process_planar_with_cv(
            [&long_tone, &long_tone],
            [&mut rl, &mut rr],
            Some(&valid_cv),
            2000.0,
        );
        filter.process_planar_with_cv(
            [&long_tone, &long_tone],
            [&mut fl, &mut fr],
            Some(&valid_cv),
            2000.0,
        );
        assert!(fl.iter().chain(&fr).all(|s| s.is_finite()));
        let max_tail_err = fl[1024..]
            .iter()
            .zip(&rl[1024..])
            .map(|(a, b)| (a - b).abs())
            .fold(0.0f32, f32::max);
        assert!(
            max_tail_err < 1e-4,
            "SVF failed to recover after non-finite CV (max_tail_err={max_tail_err})"
        );
    }

    #[test]
    fn svf_impulse_tail_flushes_to_exact_zero_without_subnormals() {
        let mut filter = Filter::new(48_000.0);
        filter.set_parameter(1, 1200.0);
        filter.set_parameter(2, 0.85);
        filter.settle();

        let mut impulse = vec![0.0_f32; 256];
        impulse[0] = 1.0;
        let mut left = vec![0.0_f32; 256];
        let mut right = vec![0.0_f32; 256];
        filter.process_planar([&impulse, &impulse], [&mut left, &mut right]);

        let silence = vec![0.0_f32; 256];
        for _ in 0..256 {
            filter.process_planar([&silence, &silence], [&mut left, &mut right]);
            assert!(left.iter().chain(&right).all(|sample| sample.is_finite()));
        }

        for state in &filter.state {
            assert!(
                !state.ic1eq.is_subnormal() && !state.ic2eq.is_subnormal(),
                "SVF state must never retain subnormals: ic1eq={} ic2eq={}",
                state.ic1eq,
                state.ic2eq
            );
            assert_eq!(state.ic1eq, 0.0);
            assert_eq!(state.ic2eq, 0.0);
        }
        assert!(left.iter().chain(&right).all(|&sample| sample == 0.0));
    }

    #[test]
    fn svf_recovers_cleanly_from_non_finite_audio_input() {
        let mut bad_l = vec![0.25f32; 64];
        let mut bad_r = vec![-0.25f32; 64];
        bad_l[4] = f32::NAN;
        bad_l[10] = f32::INFINITY;
        bad_r[7] = f32::NEG_INFINITY;

        let mut filter = Filter::new(48_000.0);
        filter.set_parameter(1, 1200.0);
        filter.set_parameter(2, 0.85);
        filter.set_parameter(3, 2.0);
        filter.settle();

        let (mut ol, mut or) = (vec![0.0f32; 64], vec![0.0f32; 64]);
        filter.process_planar([&bad_l, &bad_r], [&mut ol, &mut or]);
        assert!(ol.iter().chain(&or).all(|s| s.is_finite()));
        assert_eq!(ol[4], 0.0);
        assert_eq!(ol[10], 0.0);
        assert_eq!(or[7], 0.0);
        assert_eq!(filter.non_finite_faults(), 3);

        // Valid audio afterwards must recover cleanly to match a fresh filter.
        let clean: Vec<f32> = (0..2048).map(|n| (n as f32 * 0.09).sin() * 0.3).collect();
        let mut reference = Filter::new(48_000.0);
        reference.set_parameter(1, 1200.0);
        reference.set_parameter(2, 0.85);
        reference.set_parameter(3, 2.0);
        reference.settle();
        let (mut rl, mut rr) = (vec![0.0f32; 2048], vec![0.0f32; 2048]);
        let (mut fl, mut fr) = (vec![0.0f32; 2048], vec![0.0f32; 2048]);
        reference.process_planar([&clean, &clean], [&mut rl, &mut rr]);
        filter.process_planar([&clean, &clean], [&mut fl, &mut fr]);
        assert!(fl.iter().chain(&fr).all(|s| s.is_finite()));
        let max_tail_err = fl[1024..]
            .iter()
            .zip(&rl[1024..])
            .map(|(a, b)| (a - b).abs())
            .fold(0.0f32, f32::max);
        assert!(
            max_tail_err < 1e-4,
            "SVF failed to recover after non-finite audio (max_tail_err={max_tail_err})"
        );
    }
}
