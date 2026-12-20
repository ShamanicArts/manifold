//! 4-bus First-Order Ambisonics (ACN/SN3D) soundfield mixer.
//!
//! Sums up to four FOA soundfields with smoothed per-bus gains and a master trim.
//! Cascade multiple mixers to combine arbitrary numbers of spatialized voices.

pub const PARAM_GAIN_A: u32 = 0;
pub const PARAM_GAIN_B: u32 = 1;
pub const PARAM_GAIN_C: u32 = 2;
pub const PARAM_GAIN_D: u32 = 3;
pub const PARAM_MASTER: u32 = 4;

pub struct FoaMixer {
    targets: [f32; 5],
    current: [f32; 5],
    smooth: f32,
}

impl FoaMixer {
    pub fn new(sample_rate: f32) -> Self {
        let sr = sample_rate.max(8_000.0);
        Self {
            targets: [1.0; 5],
            current: [1.0; 5],
            smooth: 1.0 - (-1.0 / (0.006 * sr)).exp(),
        }
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() || id >= 5 {
            return false;
        }
        self.targets[id as usize] = value.clamp(0.0, 2.0);
        true
    }

    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        self.targets.get(id as usize).copied()
    }

    pub fn reset(&mut self) {
        self.current = self.targets;
    }

    pub fn process_planar(&mut self, inputs: [Option<[&[f32]; 4]>; 4], output: [&mut [f32]; 4]) {
        let frames = output[0].len();
        let [ow, oy, oz, ox] = output;
        let settled = (0..5).all(|k| (self.targets[k] - self.current[k]).abs() < 1e-6);
        if settled {
            self.current = self.targets;
            let master = self.current[4];
            let g0 = self.current[0] * master;
            let g1 = self.current[1] * master;
            let g2 = self.current[2] * master;
            let g3 = self.current[3] * master;
            let gains = [g0, g1, g2, g3];
            ow[..frames].fill(0.0);
            oy[..frames].fill(0.0);
            oz[..frames].fill(0.0);
            ox[..frames].fill(0.0);
            for (bus_idx, bus) in inputs.iter().enumerate() {
                if let Some([bw, by, bz, bx]) = bus {
                    let g = gains[bus_idx];
                    if g > 1e-7 {
                        for i in 0..frames {
                            ow[i] += bw[i] * g;
                            oy[i] += by[i] * g;
                            oz[i] += bz[i] * g;
                            ox[i] += bx[i] * g;
                        }
                    }
                }
            }
            return;
        }
        let c = self.smooth;
        for i in 0..frames {
            for k in 0..5 {
                self.current[k] += (self.targets[k] - self.current[k]) * c;
            }
            let master = self.current[4];
            let mut w = 0.0f32;
            let mut y = 0.0f32;
            let mut z = 0.0f32;
            let mut x = 0.0f32;
            for (bus_idx, bus) in inputs.iter().enumerate() {
                if let Some([bw, by, bz, bx]) = bus {
                    let g = self.current[bus_idx];
                    w += bw[i] * g;
                    y += by[i] * g;
                    z += bz[i] * g;
                    x += bx[i] * g;
                }
            }
            ow[i] = w * master;
            oy[i] = y * master;
            oz[i] = z * master;
            ox[i] = x * master;
        }
    }
}
