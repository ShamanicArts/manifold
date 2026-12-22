//! Platform-independent audio kernels. The prepared filter allocates nothing in process.

pub mod descriptor_catalog;
pub mod node_catalog;
pub mod parameter_catalog;
pub use manifold_node::{
    FOA_CHANNELS, PARTIALS_BLOCK_FLOATS, TransportState, custom_node, events, export_node_module,
    node_abi, resource,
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
pub mod voice;
pub mod voice_allocator;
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
    resonance: f32,
    target_resonance: f32,
    drive: f32,
    target_drive: f32,
    mix: f32,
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
            resonance: 0.75,
            target_resonance: 0.75,
            drive: 0.0,
            target_drive: 0.0,
            mix: 1.0,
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
        }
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
        self.state = previous.state;
        self.cutoff = previous.cutoff;
        self.resonance = previous.resonance;
        self.drive = previous.drive;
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
            1 => self.target_cutoff = value.clamp(20.0, 20_000.0),
            2 => self.target_resonance = value.clamp(0.06, 1.0),
            3 => self.target_drive = value.clamp(0.0, 10.0),
            _ => return false,
        }
        true
    }

    pub fn reset(&mut self) {
        self.state = [ChannelState::default(); 2];
    }

    /// Apply authored values before processing begins or after a slot type switch.
    pub fn settle(&mut self) {
        self.cutoff = self.target_cutoff;
        self.resonance = self.target_resonance;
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

        for index in 0..left_in.len() {
            let requested_cutoff = cv.map_or(self.target_cutoff, |cv| {
                (self.target_cutoff + cv[index] * depth_hz).clamp(20.0, 20_000.0)
            });
            self.cutoff += (requested_cutoff - self.cutoff) * self.cutoff_smoothing;
            self.resonance += (self.target_resonance - self.resonance) * self.resonance_smoothing;
            self.drive += (self.target_drive - self.drive) * self.drive_smoothing;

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
            right_out[index] = self.process_sample(right_in[index], 1, k, a1, a2, a3);
        }
        self.cached_cutoff = c_cut;
        self.cached_resonance = c_res;
        self.cached_k = k;
        self.cached_a1 = a1;
        self.cached_a2 = a2;
        self.cached_a3 = a3;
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
            return dry;
        }
        // Avoid subnormal state values in long silent tails.
        if state.ic1eq.abs() < 1e-20 {
            state.ic1eq = 0.0;
        }
        if state.ic2eq.abs() < 1e-20 {
            state.ic2eq = 0.0;
        }
        let wet = match self.mode {
            FilterMode::Lowpass => v2,
            FilterMode::Bandpass => v1,
            FilterMode::Highpass => input - k * v1 - v2,
            FilterMode::Notch => input - k * v1,
        };
        let result = dry * (1.0 - self.mix) + wet * self.mix;
        if result.is_finite() {
            result
        } else {
            *state = ChannelState::default();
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
}
