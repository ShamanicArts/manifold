//! P88–89: Verify simultaneous `bow + grain + pluck` (`PluckedString` bowed + `Granulator` +
//! `PluckedString` plucked running concurrently on the same timeline) peak amplitude, exact
//! peak sample frame, bit-for-bit parity, and interrupt/panic/restart recovery across `64`,
//! `128`, and `512`-frame block sizes.
//!
//! Pure upstream verification/test evidence: zero production/DSP/ABI/pin changes, synthetic
//! media only, zero audition claims.

use manifold_pack_spectral::granulator::{
    DEFAULT_MAX_SOURCE_FRAMES, DEFAULTS as GRAN_DEFAULTS, Granulator, GranulatorBehavior,
    SharedStereoSource,
};
use manifold_pack_synth::plucked_string::{DEFAULTS as STRING_DEFAULTS, PluckedString};

const SR: f32 = 48_000.0;
const TOTAL_FRAMES: usize = 96_000; // 2.0 s simultaneous bow + grain + pluck
const INTERRUPT_FRAME: usize = 36_864; // exact multiple of 64, 128, and 512 (72 * 512)
const OFFLINE_STOP_PEAK: f32 = 4.0;

fn make_source() -> SharedStereoSource {
    let frames = 16_200usize;
    let mut pcm = vec![0.0_f32; frames * 2];
    for f in 0..frames {
        let t = f as f32 / SR;
        let s = 0.25 * (2.0 * std::f32::consts::PI * 293.66 * t).sin() * (-t * 3.0).exp();
        pcm[f * 2] = s;
        pcm[f * 2 + 1] = s * 0.94;
    }
    SharedStereoSource::from_interleaved(&pcm, SR, SR, DEFAULT_MAX_SOURCE_FRAMES)
        .expect("valid source")
}

fn fnv1a_stereo(l: &[f32], r: &[f32]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for (&a, &b) in l.iter().zip(r.iter()) {
        for v in [a, b] {
            for byte in v.to_bits().to_le_bytes() {
                h ^= byte as u64;
                h = h.wrapping_mul(0x0000_0100_0000_01b3);
            }
        }
    }
    h
}

struct TrioRig {
    pluck_v: PluckedString,
    bow_v: PluckedString,
    gran_v: Granulator,
    pluck_init: [f32; 9],
    bow_init: [f32; 9],
    gran_init: [f32; 11],
}

impl TrioRig {
    fn new(src: SharedStereoSource) -> Self {
        let mut pluck_init = STRING_DEFAULTS;
        pluck_init[1] = 1.2;
        pluck_init[2] = 0.75;
        pluck_init[5] = 0.0;
        pluck_init[7] = 0.85;

        let mut bow_init = STRING_DEFAULTS;
        bow_init[0] = 220.0;
        bow_init[1] = 2.6;
        bow_init[2] = 0.60;
        bow_init[5] = 0.0;
        bow_init[7] = 0.80;

        let mut gran_init = GRAN_DEFAULTS;
        gran_init[0] = 64.0;
        gran_init[1] = 32.0;
        gran_init[2] = 0.30;
        gran_init[3] = 12.0;
        gran_init[4] = 0.14;
        gran_init[5] = 1.0;
        gran_init[7] = 0.0;
        gran_init[8] = 1.0;
        gran_init[9] = 0.0;
        gran_init[10] = 1.0;

        let pluck_v = PluckedString::new(SR, pluck_init);
        let bow_v = PluckedString::new(SR, bow_init);
        let gran_v = Granulator::new_source_only(SR, gran_init, src)
            .expect("gran")
            .with_behavior(GranulatorBehavior {
                reset_seed: Some(0x8889),
                immediate_first_grain: false,
            });
        Self {
            pluck_v,
            bow_v,
            gran_v,
            pluck_init,
            bow_init,
            gran_init,
        }
    }

    fn panic_reset(&mut self) {
        assert!(self.bow_v.set_parameter(5, 0.0));
        for (id, &v) in self.pluck_init.iter().enumerate() {
            assert!(self.pluck_v.set_parameter(id as u32, v));
        }
        for (id, &v) in self.bow_init.iter().enumerate() {
            assert!(self.bow_v.set_parameter(id as u32, v));
        }
        self.pluck_v.reset();
        self.bow_v.reset();
        self.gran_v.reset_to(self.gran_init);
    }

    /// Render simultaneous `bow + grain + pluck` timeline with sample-accurate event splits
    /// inside arbitrary host block sizes (`64 / 128 / 512`).
    fn render(&mut self, limit_frames: usize, block_size: usize) -> (Vec<f32>, Vec<f32>) {
        // Event frames chosen on exact 512-frame multiples + unaligned mid-block points to
        // prove sample-accurate event splitting makes `64 / 128 / 512` bit-identical!
        const PLUCK_EVENTS: &[(usize, f32, f32)] = &[
            (0, 146.83, 0.90),
            (18_000, 174.61, 0.82),
            (30_000, 220.00, 0.95),
            (54_000, 146.83, 0.88),
        ];
        const BOW_ON: usize = 6_000;
        const BOW_PITCH_SHIFT: usize = 30_000;
        const BOW_OFF: usize = 72_000;
        const GRAN_POS_SHIFT: usize = 24_000;

        let mut ml = vec![0.0_f32; limit_frames];
        let mut mr = vec![0.0_f32; limit_frames];
        let z = vec![0.0_f32; block_size];
        let mut pl = vec![0.0_f32; block_size];
        let mut pr = vec![0.0_f32; block_size];
        let mut bl = vec![0.0_f32; block_size];
        let mut br = vec![0.0_f32; block_size];
        let mut gl = vec![0.0_f32; block_size];
        let mut gr = vec![0.0_f32; block_size];
        let mut pos = 0usize;

        while pos < limit_frames {
            let mut step = block_size.min(limit_frames - pos);
            for &(f, _, _) in PLUCK_EVENTS {
                if f > pos && f < pos + step {
                    step = f - pos;
                }
            }
            for &f in &[BOW_ON, BOW_PITCH_SHIFT, BOW_OFF, GRAN_POS_SHIFT] {
                if f > pos && f < pos + step {
                    step = f - pos;
                }
            }

            for &(f, hz, vel) in PLUCK_EVENTS {
                if f == pos {
                    assert!(self.pluck_v.set_parameter(0, hz));
                    self.pluck_v.pluck(vel);
                }
            }
            if pos == BOW_ON {
                assert!(self.bow_v.set_parameter(0, 220.0));
                assert!(self.bow_v.set_parameter(5, 0.48));
            }
            if pos == BOW_PITCH_SHIFT {
                assert!(self.bow_v.set_parameter(0, 261.63));
            }
            if pos == BOW_OFF {
                assert!(self.bow_v.set_parameter(5, 0.0));
            }
            if pos == GRAN_POS_SHIFT {
                assert!(self.gran_v.set_parameter(2, 0.62));
            }

            self.pluck_v
                .process_planar(None, None, [&mut pl[..step], &mut pr[..step]]);
            self.bow_v
                .process_planar(None, None, [&mut bl[..step], &mut br[..step]]);
            self.gran_v
                .process_planar([&z[..step], &z[..step]], [&mut gl[..step], &mut gr[..step]]);

            for i in 0..step {
                let l = pl[i] * 0.45 + bl[i] * 0.50 + gl[i] * 0.40;
                let r = pr[i] * 0.45 + br[i] * 0.50 + gr[i] * 0.40;
                assert!(l.is_finite() && r.is_finite());
                assert!(l.abs() <= OFFLINE_STOP_PEAK && r.abs() <= OFFLINE_STOP_PEAK);
                ml[pos + i] = l;
                mr[pos + i] = r;
            }
            pos += step;
        }
        (ml, mr)
    }
}

fn peak_and_frame(l: &[f32], r: &[f32]) -> (f32, usize) {
    let mut best = 0.0_f32;
    let mut best_f = 0usize;
    for i in 0..l.len() {
        let a = l[i].abs().max(r[i].abs());
        if a > best {
            best = a;
            best_f = i;
        }
    }
    (best, best_f)
}

#[test]
fn p88_p89_simultaneous_bow_grain_pluck_peak_timing_and_interrupt_recovery_64_128_512() {
    let src = make_source();
    let mut ref_hash: Option<u64> = None;
    let mut ref_peak: Option<(f32, usize)> = None;

    for &block in &[64usize, 128, 512] {
        // 1. Fresh full 2.0 s simultaneous bow + grain + pluck render.
        let mut fresh = TrioRig::new(src.clone());
        let (fl, fr) = fresh.render(TOTAL_FRAMES, block);
        let h_fresh = fnv1a_stereo(&fl, &fr);
        let pf = peak_and_frame(&fl, &fr);

        // 2. Interrupt at `INTERRUPT_FRAME = 36_864` (all 3 voices sounding simultaneously),
        //    execute panic reset, verify 4,096 frames of exact `0.0` silence, and restart cleanly!
        let mut dirty = TrioRig::new(src.clone());
        let _partial = dirty.render(INTERRUPT_FRAME, block);
        dirty.panic_reset();

        let mut cl = vec![0.0_f32; block];
        let mut cr = vec![0.0_f32; block];
        let mut bl = vec![0.0_f32; block];
        let mut br = vec![0.0_f32; block];
        for _ in 0..(4096 / block) {
            dirty.pluck_v.process_planar(None, None, [&mut cl, &mut cr]);
            dirty.bow_v.process_planar(None, None, [&mut bl, &mut br]);
            assert!(cl.iter().chain(&cr).all(|&v| v == 0.0));
            assert!(bl.iter().chain(&br).all(|&v| v == 0.0));
            assert_eq!(dirty.gran_v.active_grain_count(), 0);
        }

        let (rl, rr) = dirty.render(TOTAL_FRAMES, block);
        let h_restarted = fnv1a_stereo(&rl, &rr);
        let pf_restarted = peak_and_frame(&rl, &rr);

        println!(
            "P88_89_BLOCK block={block} peak={:.4} peak_frame={} fresh_hash={h_fresh:#018x} restarted_hash={h_restarted:#018x}",
            pf.0, pf.1
        );

        assert_eq!(
            h_fresh, h_restarted,
            "block={block}: restart must be bit-identical"
        );
        assert_eq!(pf, pf_restarted);
        assert!(pf.0 > 0.25 && pf.0 <= OFFLINE_STOP_PEAK);

        // Cross-block-size parity: `64`, `128`, and `512` MUST match peak, peak frame, and hash bit-for-bit!
        if let Some(rh) = ref_hash {
            assert_eq!(
                h_fresh, rh,
                "block={block} must match 64-frame hash bit-for-bit"
            );
            assert_eq!(
                pf,
                ref_peak.unwrap(),
                "block={block} must match exact peak & frame"
            );
        } else {
            ref_hash = Some(h_fresh);
            ref_peak = Some(pf);
        }
    }
}
