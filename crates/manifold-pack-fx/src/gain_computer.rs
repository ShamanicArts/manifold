//! Calibrated dynamics gain computer (`manifold/gain-computer`).
//!
//! Pure CV-in (`level`, linear amplitude) to dual CV-out (`gain` linear
//! multiplier, `gainDb` calibrated dB gain change) transfer curve supporting
//! Downward Compression, Upward Compression, Downward Expansion, Hysteretic
//! Noise Gate, and Brickwall Limiting with soft knee, noise-floor threshold,
//! maximum gain-change range clamp, and makeup gain.
//!
//! Decouples the dynamics curve from any specific envelope detector or crossover
//! so authors can wire any detector (`envelope-follower`, sidechain `biquad`,
//! `multiband-split`, or dual-envelope transient detector) into calibrated gain
//! reduction. Zero heap allocations in `process()`.

pub const PARAM_MODE: u32 = 0;
pub const PARAM_THRESHOLD_DB: u32 = 1;
pub const PARAM_RATIO: u32 = 2;
pub const PARAM_KNEE_DB: u32 = 3;
pub const PARAM_HYSTERESIS_DB: u32 = 4;
pub const PARAM_RANGE_DB: u32 = 5;
pub const PARAM_MAKEUP_DB: u32 = 6;
pub const PARAM_FLOOR_DB: u32 = 7;

pub const PARAM_COUNT: usize = 8;
pub const DEFAULTS: [f32; PARAM_COUNT] = [0.0, -18.0, 4.0, 6.0, 0.0, 40.0, 0.0, -115.0];

const FLOOR_LIN: f64 = 1e-6; // -120 dBFS floor

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum GainComputerMode {
    DownwardComp = 0,
    UpwardComp = 1,
    Expander = 2,
    Gate = 3,
    Limiter = 4,
}

impl GainComputerMode {
    #[inline]
    pub fn from_f32(v: f32) -> Self {
        match v.round().clamp(0.0, 4.0) as u8 {
            1 => Self::UpwardComp,
            2 => Self::Expander,
            3 => Self::Gate,
            4 => Self::Limiter,
            _ => Self::DownwardComp,
        }
    }
}

#[derive(Clone)]
pub struct GainComputer {
    params: [f32; PARAM_COUNT],
    gate_open: bool,
    last_gr_db: f32,
}

impl Default for GainComputer {
    fn default() -> Self {
        Self::new()
    }
}

impl GainComputer {
    pub fn new() -> Self {
        Self {
            params: DEFAULTS,
            gate_open: false,
            last_gr_db: 0.0,
        }
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        match id {
            PARAM_MODE => {
                self.params[0] = value.round().clamp(0.0, 4.0);
                true
            }
            PARAM_THRESHOLD_DB => {
                self.params[1] = value.clamp(-80.0, 0.0);
                true
            }
            PARAM_RATIO => {
                self.params[2] = value.clamp(1.0, 40.0);
                true
            }
            PARAM_KNEE_DB => {
                self.params[3] = value.clamp(0.0, 24.0);
                true
            }
            PARAM_HYSTERESIS_DB => {
                self.params[4] = value.clamp(0.0, 18.0);
                true
            }
            PARAM_RANGE_DB => {
                self.params[5] = value.clamp(0.0, 80.0);
                true
            }
            PARAM_MAKEUP_DB => {
                self.params[6] = value.clamp(-24.0, 24.0);
                true
            }
            PARAM_FLOOR_DB => {
                self.params[7] = value.clamp(-120.0, 0.0);
                true
            }
            _ => false,
        }
    }

    pub fn parameter_target(&self, id: u32) -> Option<f32> {
        self.params.get(id as usize).copied()
    }

    /// Last computed gain change in dB (negative = attenuation, positive = upward boost).
    pub fn gain_reduction_db(&self) -> f32 {
        self.last_gr_db
    }

    pub fn reset(&mut self) {
        self.gate_open = false;
        self.last_gr_db = 0.0;
    }

    #[inline]
    fn compute_gain_db(&mut self, level_db: f64) -> f64 {
        let mode = GainComputerMode::from_f32(self.params[0]);
        let thresh = f64::from(self.params[1]);
        let ratio = f64::from(self.params[2]).max(1.0);
        let knee = f64::from(self.params[3]).max(0.0);
        let hyst = f64::from(self.params[4]).max(0.0);
        let range = f64::from(self.params[5]).max(0.0);

        let half_knee = 0.5 * knee;
        match mode {
            GainComputerMode::DownwardComp => {
                let slope = 1.0 / ratio - 1.0; // negative
                let over = level_db - thresh;
                let gr = if knee > 1e-6 && over.abs() < half_knee {
                    let x = over + half_knee;
                    slope * x * x / (2.0 * knee)
                } else if over >= half_knee {
                    slope * over
                } else {
                    0.0
                };
                gr.clamp(-range, 0.0)
            }
            GainComputerMode::Limiter => {
                let over = level_db - thresh;
                let gr = if knee > 1e-6 && over.abs() < half_knee {
                    let x = over + half_knee;
                    -(x * x) / (2.0 * knee)
                } else if over >= half_knee {
                    -over
                } else {
                    0.0
                };
                gr.clamp(-range, 0.0)
            }
            GainComputerMode::UpwardComp => {
                // Boost signals below threshold toward threshold at `ratio`, without lifting
                // the noise floor below `floor_db`. A 6 dB smoothstep taper above `floor_db`
                // prevents hard stepping when entering or leaving the floor region.
                let floor_db = f64::from(self.params[7]);
                if level_db <= floor_db {
                    return 0.0;
                }
                let slope = 1.0 - 1.0 / ratio; // positive
                let under = thresh - level_db;
                let boost = if knee > 1e-6 && under.abs() < half_knee {
                    let x = under + half_knee;
                    slope * x * x / (2.0 * knee)
                } else if under >= half_knee {
                    slope * under
                } else {
                    0.0
                };
                let boost = boost.clamp(0.0, range);
                let above_floor = level_db - floor_db;
                if above_floor < 6.0 {
                    let t = (above_floor / 6.0).clamp(0.0, 1.0);
                    let fade = t * t * (3.0 - 2.0 * t);
                    boost * fade
                } else {
                    boost
                }
            }
            GainComputerMode::Expander => {
                let slope = ratio - 1.0;
                let under = thresh - level_db;
                let gr = if knee > 1e-6 && under.abs() < half_knee {
                    let x = under + half_knee;
                    -slope * x * x / (2.0 * knee)
                } else if under >= half_knee {
                    -slope * under
                } else {
                    0.0
                };
                gr.clamp(-range, 0.0)
            }
            GainComputerMode::Gate => {
                let close_thresh = thresh - hyst;
                if self.gate_open {
                    if level_db < close_thresh {
                        self.gate_open = false;
                    }
                } else if level_db >= thresh {
                    self.gate_open = true;
                }
                if self.gate_open { 0.0 } else { -range }
            }
        }
    }

    pub fn process_control(&mut self, level: &[f32], gain_out: &mut [f32]) {
        self.process_control_with_db(level, gain_out, None);
    }

    pub fn process_control_with_db(
        &mut self,
        level: &[f32],
        gain_out: &mut [f32],
        gain_db_out: Option<&mut [f32]>,
    ) {
        let mut frames = level.len().min(gain_out.len());
        if let Some(ref db_out) = gain_db_out {
            frames = frames.min(db_out.len());
        }
        if frames == 0 {
            return;
        }
        let makeup_db = f64::from(self.params[6]);
        let mut last_gr = 0.0_f64;
        if let Some(db_out) = gain_db_out {
            for ((&lv, out), db) in level[..frames]
                .iter()
                .zip(&mut gain_out[..frames])
                .zip(&mut db_out[..frames])
            {
                let lin = if lv.is_finite() {
                    f64::from(lv).abs().max(FLOOR_LIN)
                } else {
                    FLOOR_LIN
                };
                let level_db = 20.0 * lin.log10();
                let gr_db = self.compute_gain_db(level_db);
                last_gr = gr_db;
                let total_db = (gr_db + makeup_db).clamp(-120.0, 36.0);
                *out = 10.0_f64.powf(total_db * 0.05) as f32;
                *db = total_db as f32;
            }
        } else {
            for (&lv, out) in level[..frames].iter().zip(&mut gain_out[..frames]) {
                let lin = if lv.is_finite() {
                    f64::from(lv).abs().max(FLOOR_LIN)
                } else {
                    FLOOR_LIN
                };
                let level_db = 20.0 * lin.log10();
                let gr_db = self.compute_gain_db(level_db);
                last_gr = gr_db;
                let total_db = (gr_db + makeup_db).clamp(-120.0, 36.0);
                *out = 10.0_f64.powf(total_db * 0.05) as f32;
            }
        }
        self.last_gr_db = last_gr as f32;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db_to_lin(db: f32) -> f32 {
        10.0_f32.powf(db / 20.0)
    }

    fn lin_to_db(lin: f32) -> f32 {
        20.0 * lin.max(1e-6).log10()
    }

    #[test]
    fn downward_comp_limiter_upward_expander_and_hysteretic_gate_match_exact_curves() {
        // 1. Downward comp: thresh -20 dB, ratio 4:1, hard knee, input -8 dB (+12 dB over) => -9 dB GR
        let mut gc = GainComputer::new();
        gc.set_parameter(PARAM_MODE, GainComputerMode::DownwardComp as u8 as f32);
        gc.set_parameter(PARAM_THRESHOLD_DB, -20.0);
        gc.set_parameter(PARAM_RATIO, 4.0);
        gc.set_parameter(PARAM_KNEE_DB, 0.0);
        let inp = [db_to_lin(-8.0); 4];
        let mut out = [0.0; 4];
        gc.process_control(&inp, &mut out);
        assert!((lin_to_db(out[0]) - (-9.0)).abs() < 0.05);
        assert!((gc.gain_reduction_db() - (-9.0)).abs() < 0.05);

        // 2. Limiter: thresh -6 dB, input 0 dB => -6 dB GR
        gc.set_parameter(PARAM_MODE, GainComputerMode::Limiter as u8 as f32);
        gc.set_parameter(PARAM_THRESHOLD_DB, -6.0);
        let inp_lim = [1.0; 4];
        gc.process_control(&inp_lim, &mut out);
        assert!((lin_to_db(out[0]) - (-6.0)).abs() < 0.05);

        // 3. Upward comp: thresh -20 dB, ratio 4:1, input -32 dB (-12 dB under) => +9 dB boost
        gc.set_parameter(PARAM_MODE, GainComputerMode::UpwardComp as u8 as f32);
        gc.set_parameter(PARAM_THRESHOLD_DB, -20.0);
        gc.set_parameter(PARAM_RATIO, 4.0);
        let inp_up = [db_to_lin(-32.0); 4];
        gc.process_control(&inp_up, &mut out);
        assert!((lin_to_db(out[0]) - 9.0).abs() < 0.05);

        // 4. Hysteretic gate: open at -20 dB, close at -26 dB (hyst 6 dB), range 40 dB
        gc.reset();
        gc.set_parameter(PARAM_MODE, GainComputerMode::Gate as u8 as f32);
        gc.set_parameter(PARAM_THRESHOLD_DB, -20.0);
        gc.set_parameter(PARAM_HYSTERESIS_DB, 6.0);
        gc.set_parameter(PARAM_RANGE_DB, 40.0);
        let trace = [
            db_to_lin(-23.0), // starts closed, below -20 -> stays closed (-40 dB)
            db_to_lin(-18.0), // crosses -20 -> opens (0 dB)
            db_to_lin(-23.0), // inside hysteresis band [-26, -20] -> stays open (0 dB)
            db_to_lin(-28.0), // below -26 -> closes (-40 dB)
        ];
        gc.process_control(&trace, &mut out);
        assert!((lin_to_db(out[0]) - (-40.0)).abs() < 0.1);
        assert!(lin_to_db(out[1]).abs() < 0.1);
        assert!(lin_to_db(out[2]).abs() < 0.1);
        assert!((lin_to_db(out[3]) - (-40.0)).abs() < 0.1);
    }

    #[test]
    fn gain_db_matches_linear_gain_across_all_modes_and_makeup() {
        let modes = [
            GainComputerMode::DownwardComp,
            GainComputerMode::UpwardComp,
            GainComputerMode::Expander,
            GainComputerMode::Gate,
            GainComputerMode::Limiter,
        ];
        let levels = [
            db_to_lin(-50.0),
            db_to_lin(-30.0),
            db_to_lin(-18.0),
            db_to_lin(-10.0),
            db_to_lin(-3.0),
            db_to_lin(-22.0),
        ];
        for &makeup in &[0.0_f32, 6.0, -4.5] {
            for &mode in &modes {
                let mut gc = GainComputer::new();
                gc.set_parameter(PARAM_MODE, mode as u8 as f32);
                gc.set_parameter(PARAM_THRESHOLD_DB, -18.0);
                gc.set_parameter(PARAM_RATIO, 4.0);
                gc.set_parameter(PARAM_KNEE_DB, 6.0);
                gc.set_parameter(PARAM_HYSTERESIS_DB, 4.0);
                gc.set_parameter(PARAM_RANGE_DB, 36.0);
                gc.set_parameter(PARAM_MAKEUP_DB, makeup);

                let mut gain = [0.0_f32; 6];
                let mut gain_db = [0.0_f32; 6];
                gc.process_control_with_db(&levels, &mut gain, Some(&mut gain_db));

                for (&g, &db) in gain.iter().zip(&gain_db) {
                    let from_lin = 20.0 * f64::from(g).log10();
                    let err = (from_lin - f64::from(db)).abs();
                    assert!(
                        err < 1e-4,
                        "mode={mode:?} makeup={makeup} gain={g} gain_db={db} err={err}"
                    );
                }
            }
        }
    }

    #[test]
    fn upward_comp_floor_db_blocks_noise_floor_and_ramps_smoothly() {
        let mut gc = GainComputer::new();
        gc.set_parameter(PARAM_MODE, GainComputerMode::UpwardComp as u8 as f32);
        gc.set_parameter(PARAM_THRESHOLD_DB, -18.0);
        gc.set_parameter(PARAM_RATIO, 4.0);
        gc.set_parameter(PARAM_KNEE_DB, 0.0);
        gc.set_parameter(PARAM_RANGE_DB, 40.0);
        gc.set_parameter(PARAM_MAKEUP_DB, 0.0);
        gc.set_parameter(PARAM_FLOOR_DB, -60.0);

        // -70 dBFS noise floor receives 0.0 dB boost; -40 dBFS (22 dB below -18) receives +16.5 dB.
        let probe = [db_to_lin(-70.0), db_to_lin(-60.0), db_to_lin(-40.0)];
        let mut gain = [0.0_f32; 3];
        let mut gain_db = [0.0_f32; 3];
        gc.process_control_with_db(&probe, &mut gain, Some(&mut gain_db));
        assert_eq!(gain_db[0], 0.0);
        assert!(gain_db[1].abs() < 1e-6, "got {}", gain_db[1]);
        assert!((gain_db[2] - 16.5).abs() < 1e-3, "got {}", gain_db[2]);

        // Sweep across [-60.5, -53.5] dBFS in 0.25 dB increments and verify smooth taper with zero discontinuity.
        let steps = 29;
        let sweep_in: Vec<f32> = (0..steps)
            .map(|i| db_to_lin(-60.5 + i as f32 * 0.25))
            .collect();
        let mut sweep_gain = vec![0.0_f32; steps];
        let mut sweep_db = vec![0.0_f32; steps];
        gc.process_control_with_db(&sweep_in, &mut sweep_gain, Some(&mut sweep_db));

        assert_eq!(sweep_db[0], 0.0); // -60.5 dBFS
        assert!(sweep_db[2].abs() < 1e-6, "got {}", sweep_db[2]); // -60.0 dBFS
        // At -54.0 dBFS (index 26), full upward boost: (54 - 18) * 0.75 = 27.0 dB
        assert!(
            (sweep_db[26] - 27.0).abs() < 1e-2,
            "expected 27.0 dB at -54 dBFS, got {}",
            sweep_db[26]
        );
        // No abrupt jump anywhere across the ramp or its boundaries.
        for pair in sweep_db.windows(2) {
            let delta = (pair[1] - pair[0]).abs();
            assert!(
                delta < 2.5,
                "discontinuity in floor ramp: {} -> {} (delta={delta})",
                pair[0],
                pair[1]
            );
        }
        // Mid-ramp (-57.0 dBFS, idx 14): t = 0.5, fade = 0.5 => 0.5 * (57 - 18) * 0.75 = 14.625 dB.
        assert!(
            (sweep_db[14] - 14.625).abs() < 1e-2,
            "expected 14.625 dB at -57 dBFS, got {}",
            sweep_db[14]
        );
        // Every interior ramp sample is strictly positive and bounded by range.
        for &db in &sweep_db[3..=26] {
            assert!(db > 0.0 && db <= 40.0, "unexpected ramp boost value: {db}");
        }
    }
}
