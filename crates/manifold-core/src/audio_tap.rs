//! Zero-latency stereo audio passthrough probe with a fixed pre-allocated ring
//! buffer and live stereo RMS, peak, and phase-correlation metering.
//!
//! All storage is allocated once at construction; `process_stereo` performs no
//! heap allocations, locks, or I/O. Hosts (browser, headless Node, or native
//! CLAP/VST3/AUv2) inspect the latest unwrapped stereo window through the
//! generic `export_node_resource(slot=0, kind=STEREO_PCM)` port and live levels
//! through `node_meter(band=0..=4)`.

use manifold_node::resource::STEREO_PCM;

pub const RING_FRAMES: usize = 1024;
const RING_MASK: usize = RING_FRAMES - 1;

pub struct AudioTap {
    sample_rate: f32,
    left: [f32; RING_FRAMES],
    right: [f32; RING_FRAMES],
    write: usize,
    mean_sq_l: f32,
    mean_sq_r: f32,
    cross_lr: f32,
    peak_l: f32,
    peak_r: f32,
    rms_alpha: f32,
    peak_release: f32,
}

impl AudioTap {
    pub fn new(sample_rate: f32) -> Self {
        let rate = if sample_rate > 1.0 {
            sample_rate
        } else {
            48_000.0
        };
        let rms_alpha = 1.0 - (-1.0 / (0.05 * rate)).exp();
        let peak_release = (-1.0 / (0.25 * rate)).exp();
        Self {
            sample_rate: rate,
            left: [0.0; RING_FRAMES],
            right: [0.0; RING_FRAMES],
            write: 0,
            mean_sq_l: 0.0,
            mean_sq_r: 0.0,
            cross_lr: 0.0,
            peak_l: 0.0,
            peak_r: 0.0,
            rms_alpha,
            peak_release,
        }
    }

    pub fn reset(&mut self) {
        self.left.fill(0.0);
        self.right.fill(0.0);
        self.write = 0;
        self.mean_sq_l = 0.0;
        self.mean_sq_r = 0.0;
        self.cross_lr = 0.0;
        self.peak_l = 0.0;
        self.peak_r = 0.0;
    }

    /// Copy stereo audio untouched while updating the ring buffer and meters.
    pub fn process_stereo(
        &mut self,
        in_l: &[f32],
        in_r: &[f32],
        out_l: &mut [f32],
        out_r: &mut [f32],
    ) {
        let frames = in_l.len().min(in_r.len()).min(out_l.len()).min(out_r.len());
        let alpha = self.rms_alpha;
        let release = self.peak_release;
        let mut w = self.write;
        let mut msq_l = self.mean_sq_l;
        let mut msq_r = self.mean_sq_r;
        let mut cross = self.cross_lr;
        let mut pk_l = self.peak_l;
        let mut pk_r = self.peak_r;

        for i in 0..frames {
            let l = in_l[i];
            let r = in_r[i];
            out_l[i] = l;
            out_r[i] = r;

            self.left[w] = l;
            self.right[w] = r;
            w = (w + 1) & RING_MASK;

            msq_l += alpha * (l * l - msq_l);
            msq_r += alpha * (r * r - msq_r);
            cross += alpha * (l * r - cross);

            let al = l.abs();
            let ar = r.abs();
            pk_l = if al >= pk_l { al } else { pk_l * release };
            pk_r = if ar >= pk_r { ar } else { pk_r * release };
        }

        self.write = w;
        self.mean_sq_l = msq_l;
        self.mean_sq_r = msq_r;
        self.cross_lr = cross;
        self.peak_l = pk_l;
        self.peak_r = pk_r;
    }

    pub fn meter(&self, band: usize) -> Option<f32> {
        match band {
            0 => Some(self.mean_sq_l.max(0.0).sqrt()),
            1 => Some(self.mean_sq_r.max(0.0).sqrt()),
            2 => Some(self.peak_l),
            3 => Some(self.peak_r),
            4 => {
                let denom = (self.mean_sq_l * self.mean_sq_r).max(0.0).sqrt();
                if denom > 1e-9 {
                    Some((self.cross_lr / denom).clamp(-1.0, 1.0))
                } else {
                    Some(0.0)
                }
            }
            _ => None,
        }
    }

    /// Export chronological interleaved stereo frames (`[L0, R0, L1, R1, ...]`)
    /// through the generic `STEREO_PCM` resource port.
    pub fn export_resource(
        &self,
        slot: u32,
        kind: u32,
        offset: u32,
        meta_out: &mut [f32],
        data_out: &mut [f32],
    ) -> Option<(usize, usize)> {
        if slot != 0 || kind != STEREO_PCM {
            return None;
        }
        let start_frame = (offset as usize).min(RING_FRAMES);
        let remaining_frames = RING_FRAMES - start_frame;
        if meta_out.is_empty() && data_out.is_empty() {
            return Some((3, remaining_frames * 2));
        }

        let frames_to_write = remaining_frames.min(data_out.len() / 2);
        let meta_written = if meta_out.len() >= 3 {
            meta_out[0] = self.sample_rate;
            meta_out[1] = frames_to_write as f32;
            meta_out[2] = 2.0;
            3
        } else {
            0
        };

        let base = (self.write + start_frame) & RING_MASK;
        for i in 0..frames_to_write {
            let idx = (base + i) & RING_MASK;
            data_out[i * 2] = self.left[idx];
            data_out[i * 2 + 1] = self.right[idx];
        }
        Some((meta_written, frames_to_write * 2))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audio_tap_passthrough_ring_unwrap_and_correlation() {
        let mut tap = AudioTap::new(48_000.0);
        // Push 4800 frames (100 ms > RING_FRAMES=1024) to settle RMS & exercise ring wrap-around.
        let total = 4800usize;
        let in_l: Vec<f32> = (0..total).map(|i| (i as f32 * 0.01).sin()).collect();
        let in_r: Vec<f32> = in_l.iter().map(|v| -*v).collect(); // inverted polarity
        let mut out_l = vec![0.0; total];
        let mut out_r = vec![0.0; total];

        tap.process_stereo(&in_l, &in_r, &mut out_l, &mut out_r);

        // Bit-exact 0-latency passthrough
        assert_eq!(out_l, in_l);
        assert_eq!(out_r, in_r);

        // Probe size matches 3 meta floats + 1024*2 interleaved floats
        assert_eq!(
            tap.export_resource(0, STEREO_PCM, 0, &mut [], &mut []),
            Some((3, RING_FRAMES * 2))
        );

        let mut meta = [0.0; 3];
        let mut data = vec![0.0; RING_FRAMES * 2];
        let (mw, dw) = tap
            .export_resource(0, STEREO_PCM, 0, &mut meta, &mut data)
            .expect("export should succeed");
        assert_eq!(mw, 3);
        assert_eq!(dw, RING_FRAMES * 2);
        assert_eq!(meta[0], 48_000.0);
        assert_eq!(meta[1], RING_FRAMES as f32);
        assert_eq!(meta[2], 2.0);

        // Exported window matches the last 1024 frames chronologically
        let start = total - RING_FRAMES;
        for i in 0..RING_FRAMES {
            assert!((data[i * 2] - in_l[start + i]).abs() < 1e-6);
            assert!((data[i * 2 + 1] - in_r[start + i]).abs() < 1e-6);
        }

        // Phase correlation of inverted stereo must be close to -1.0
        let corr = tap.meter(4).expect("correlation meter");
        assert!(
            corr < -0.99,
            "expected inverted correlation ~ -1.0, got {corr}"
        );
        assert!(tap.meter(0).unwrap() > 0.5);
        assert!(tap.meter(2).unwrap() > 0.9);
    }
}
