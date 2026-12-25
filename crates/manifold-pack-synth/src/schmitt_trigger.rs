//! Per-sample Schmitt Trigger with Refractory Interval (`manifold/schmitt-trigger`).
//!
//! Converts noisy continuous CV (envelope followers, onset detectors, sensors)
//! into clean hysteretic `gate` + 1-sample `rise` and `fall` trigger pulses.
//! Immune to chatter inside `[lowThreshold, highThreshold]` and supports a
//! sample-accurate `refractoryMs` blanking window after each rising transition.
//!
//! Zero heap allocations in `process()`.

pub const PARAM_HIGH_THRESHOLD: u32 = 0;
pub const PARAM_LOW_THRESHOLD: u32 = 1;
pub const PARAM_REFRACTORY_MS: u32 = 2;
pub const PARAM_INVERT: u32 = 3;

pub const PARAM_COUNT: usize = 4;
pub const DEFAULTS: [f32; PARAM_COUNT] = [0.6, 0.4, 0.0, 0.0];

#[derive(Clone)]
pub struct SchmittTrigger {
    sample_rate: f64,
    params: [f32; PARAM_COUNT],
    high: bool,
    refractory_remaining: usize,
}

impl SchmittTrigger {
    pub fn new(sample_rate: f32) -> Self {
        Self {
            sample_rate: f64::from(sample_rate.max(1000.0)),
            params: DEFAULTS,
            high: false,
            refractory_remaining: 0,
        }
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        match id {
            PARAM_HIGH_THRESHOLD => {
                self.params[0] = value.clamp(-10.0, 10.0);
                true
            }
            PARAM_LOW_THRESHOLD => {
                self.params[1] = value.clamp(-10.0, 10.0);
                true
            }
            PARAM_REFRACTORY_MS => {
                self.params[2] = value.clamp(0.0, 1000.0);
                true
            }
            PARAM_INVERT => {
                self.params[3] = if value >= 0.5 { 1.0 } else { 0.0 };
                true
            }
            _ => false,
        }
    }

    pub fn parameter_target(&self, id: u32) -> Option<f32> {
        self.params.get(id as usize).copied()
    }

    pub fn is_high(&self) -> bool {
        self.high
    }

    pub fn reset(&mut self) {
        self.high = false;
        self.refractory_remaining = 0;
    }

    pub fn process_control(
        &mut self,
        cv: &[f32],
        gate_out: &mut [f32],
        rise_out: &mut [f32],
        fall_out: &mut [f32],
    ) {
        let frames = cv
            .len()
            .min(gate_out.len())
            .min(rise_out.len())
            .min(fall_out.len());
        if frames == 0 {
            return;
        }
        let raw_hi = self.params[0];
        let raw_lo = self.params[1];
        let hi = raw_hi.max(raw_lo);
        let lo = raw_hi.min(raw_lo);
        let refractory_samples =
            ((f64::from(self.params[2]) * 0.001) * self.sample_rate).round() as usize;
        let invert = self.params[3] >= 0.5;

        for (((&x, g), r), f) in cv[..frames]
            .iter()
            .zip(&mut gate_out[..frames])
            .zip(&mut rise_out[..frames])
            .zip(&mut fall_out[..frames])
        {
            let x = if x.is_finite() { x } else { 0.0 };
            let prev = self.high;
            if self.high {
                if x < lo {
                    self.high = false;
                }
            } else if self.refractory_remaining == 0 && x >= hi {
                self.high = true;
                self.refractory_remaining = refractory_samples;
            }
            if self.refractory_remaining > 0 && !(self.high && !prev) {
                self.refractory_remaining -= 1;
            }
            let out_state = if invert { !self.high } else { self.high };
            let out_prev = if invert { !prev } else { prev };
            *g = if out_state { 1.0 } else { 0.0 };
            *r = if out_state && !out_prev { 1.0 } else { 0.0 };
            *f = if !out_state && out_prev { 1.0 } else { 0.0 };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_chatter_enforces_refractory_and_is_block_partition_invariant() {
        let sr = 1000.0; // 1 ms = 1 sample
        let mut trig = SchmittTrigger::new(sr);
        trig.set_parameter(PARAM_HIGH_THRESHOLD, 0.6);
        trig.set_parameter(PARAM_LOW_THRESHOLD, 0.4);
        trig.set_parameter(PARAM_REFRACTORY_MS, 5.0);

        // Input: rises at 2, chatters 0.45..0.55, drops at 4, spikes at 5 (inside 5ms refractory -> ignored!),
        // drops at 6, spikes at 8 (outside refractory -> triggers!).
        let cv = [0.0, 0.5, 0.7, 0.45, 0.3, 0.8, 0.2, 0.2, 0.8, 0.5, 0.1, 0.0];
        let mut g_full = [0.0; 12];
        let mut r_full = [0.0; 12];
        let mut f_full = [0.0; 12];
        trig.process_control(&cv, &mut g_full, &mut r_full, &mut f_full);

        // Only TWO rises: sample 2 and sample 8 (sample 5 blocked by refractory!).
        let rises: Vec<usize> = r_full
            .iter()
            .enumerate()
            .filter_map(|(i, &v)| (v > 0.5).then_some(i))
            .collect();
        assert_eq!(rises, vec![2, 8]);

        // Block-partition invariance: [1, 3, 2, 6] must match [12] bit-identically.
        trig.reset();
        let mut g_part = [0.0; 12];
        let mut r_part = [0.0; 12];
        let mut f_part = [0.0; 12];
        let mut pos = 0;
        for chunk in [1, 3, 2, 6] {
            trig.process_control(
                &cv[pos..pos + chunk],
                &mut g_part[pos..pos + chunk],
                &mut r_part[pos..pos + chunk],
                &mut f_part[pos..pos + chunk],
            );
            pos += chunk;
        }
        assert_eq!(g_full, g_part);
        assert_eq!(r_full, r_part);
        assert_eq!(f_full, f_part);
    }
}
