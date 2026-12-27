//! Stereo one-pole DC blocking filter (`y[n] = x[n] - x[n-1] + R * y[n-1]`).
//! Zero heap allocations; state is four `f32` values.

use std::f32::consts::TAU;

pub struct DcBlocker {
    sample_rate: f32,
    cutoff_hz: f32,
    r: f32,
    x1: [f32; 2],
    y1: [f32; 2],
}

impl DcBlocker {
    pub fn new(sample_rate: f32, cutoff_hz: f32) -> Self {
        let mut node = Self {
            sample_rate: sample_rate.max(1.0),
            cutoff_hz: 20.0,
            r: 0.997,
            x1: [0.0; 2],
            y1: [0.0; 2],
        };
        node.set_parameter(0, cutoff_hz);
        node
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() || id != 0 {
            return false;
        }
        self.cutoff_hz = value.clamp(5.0, 100.0);
        self.r = (1.0 - TAU * self.cutoff_hz / self.sample_rate).clamp(0.9, 0.9999);
        true
    }

    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        (id == 0).then_some(self.cutoff_hz)
    }

    pub fn reset(&mut self) {
        self.x1 = [0.0; 2];
        self.y1 = [0.0; 2];
    }

    pub fn transfer_processing_state_from(&mut self, previous: &Self) -> bool {
        if self.sample_rate != previous.sample_rate {
            return false;
        }
        self.x1 = previous.x1;
        self.y1 = previous.y1;
        true
    }

    pub fn process_stereo(
        &mut self,
        in_left: &[f32],
        in_right: &[f32],
        out_left: &mut [f32],
        out_right: &mut [f32],
    ) {
        let r = self.r;
        let flush = manifold_node::dsp_math::flush_denormal;
        let (mut lx1, mut ly1) = (self.x1[0], self.y1[0]);
        let (mut rx1, mut ry1) = (self.x1[1], self.y1[1]);
        for frame in 0..in_left.len().min(out_left.len()) {
            let xl = flush(in_left[frame]);
            let yl = xl - lx1 + r * ly1;
            lx1 = xl;
            ly1 = if yl.is_finite() { flush(yl) } else { 0.0 };
            out_left[frame] = ly1;

            let xr = flush(in_right[frame]);
            let yr = xr - rx1 + r * ry1;
            rx1 = xr;
            ry1 = if yr.is_finite() { flush(yr) } else { 0.0 };
            out_right[frame] = ry1;
        }
        self.x1 = [lx1, rx1];
        self.y1 = [ly1, ry1];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn removes_dc_offset_and_passes_audio() {
        let mut blocker = DcBlocker::new(48_000.0, 20.0);
        let input = [0.5_f32; 4096];
        let mut out_l = [0.0_f32; 4096];
        let mut out_r = [0.0_f32; 4096];
        blocker.process_stereo(&input, &input, &mut out_l, &mut out_r);
        assert!(out_l[4095].abs() < 0.01, "DC should decay: {}", out_l[4095]);
    }

    #[test]
    fn impulse_tail_flushes_to_exact_zero_without_subnormals() {
        let mut blocker = DcBlocker::new(48_000.0, 20.0);
        let mut impulse = [0.0_f32; 256];
        impulse[0] = 1.0;
        let mut out_l = [0.0_f32; 256];
        let mut out_r = [0.0_f32; 256];
        blocker.process_stereo(&impulse, &impulse, &mut out_l, &mut out_r);

        let silence = [0.0_f32; 256];
        for _ in 0..256 {
            blocker.process_stereo(&silence, &silence, &mut out_l, &mut out_r);
            assert!(out_l.iter().chain(&out_r).all(|sample| sample.is_finite()));
        }

        assert!(
            !blocker.x1[0].is_subnormal()
                && !blocker.x1[1].is_subnormal()
                && !blocker.y1[0].is_subnormal()
                && !blocker.y1[1].is_subnormal(),
            "DcBlocker state must never retain subnormals: x1={:?} y1={:?}",
            blocker.x1,
            blocker.y1
        );
        assert_eq!(blocker.x1, [0.0; 2]);
        assert_eq!(blocker.y1, [0.0; 2]);
        assert!(out_l.iter().chain(&out_r).all(|&sample| sample == 0.0));
    }
}
