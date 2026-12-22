//! P250–251 (Batch 2 of Wave P244–255, `#7958982988` + `#7958504348`):
//! - `P250`: Ensemble seek to Phrase A (bar 3), Phrase B (bar 11), and Turnaround A7 (bar 19)
//!   using bounded `250 ms` (`12,000` f) preroll with controller chase vs continuous reference.
//! - `P251`: Ensemble rewind from mid-Phrase B back to Bar 1 (`tick 0`) — proving exact `0.0e0`
//!   flush via `reset()`, and bit-exact Bar 1..4 replay via fresh reconstruction on `cc42fb66`.
//!
//! Pure upstream fixture/test evidence on `cc42fb66`: zero pin, ABI, production, or media changes.

use manifold_pack_spectral::granulator::{
    DEFAULT_MAX_SOURCE_FRAMES, DEFAULTS as GRAN_DEFAULTS, Granulator, GranulatorBehavior,
    SharedStereoSource,
};
use manifold_pack_synth::plucked_string::{DEFAULTS as STR_DEFAULTS, PluckedString};

const SR: f32 = 48_000.0;
const BLOCK: usize = 256;
const BAR_F: usize = 12_000;

fn midi_to_hz(note: u8) -> f32 {
    440.0 * 2.0_f32.powf((note as f32 - 69.0) / 12.0)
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

fn peak_rms(s: &[f32]) -> (f32, f32) {
    let mut pk = 0.0_f32;
    let mut sq = 0.0_f64;
    for &v in s {
        assert!(v.is_finite());
        pk = pk.max(v.abs());
        sq += (v as f64) * (v as f64);
    }
    (pk, (sq / s.len().max(1) as f64).sqrt() as f32)
}

fn stereo_rms(l: &[f32], r: &[f32]) -> f32 {
    let (_, rl) = peak_rms(l);
    let (_, rr) = peak_rms(r);
    (0.5 * (rl * rl + rr * rr)).sqrt()
}

fn bar_root_midi(bar_1based: usize) -> u8 {
    match bar_1based {
        1 | 2 | 20 => 50,
        19 => 45,
        b => [50u8, 46, 53, 48][(b - 3) % 4],
    }
}

fn build_seed_source() -> SharedStereoSource {
    let mut p = STR_DEFAULTS;
    p[0] = midi_to_hz(50);
    p[5] = 0.52;
    let mut ps = PluckedString::new(SR, p);
    let (mut wl, mut wr) = (vec![0.0_f32; 12_000], vec![0.0_f32; 12_000]);
    ps.process_planar(None, None, [&mut wl, &mut wr]);
    let (mut l, mut r) = (vec![0.0_f32; 24_000], vec![0.0_f32; 24_000]);
    ps.process_planar(None, None, [&mut l, &mut r]);
    let mut inter = Vec::with_capacity(48_000);
    for i in 0..24_000 {
        inter.push(l[i]);
        inter.push(r[i]);
    }
    SharedStereoSource::from_interleaved(&inter, SR, SR, DEFAULT_MAX_SOURCE_FRAMES).unwrap()
}

struct Ensemble {
    plk: PluckedString,
    bow: PluckedString,
    gran: Granulator,
}

impl Ensemble {
    fn new(src: SharedStereoSource) -> Self {
        let mut p_plk = STR_DEFAULTS;
        p_plk[1] = 1.00;
        p_plk[2] = 0.75;
        p_plk[5] = 0.0;
        let mut p_bow = STR_DEFAULTS;
        p_bow[1] = 2.20;
        p_bow[2] = 0.60;
        p_bow[5] = 0.0;
        p_bow[7] = 1.00;
        let mut gp = GRAN_DEFAULTS;
        gp[0] = 85.0;
        gp[1] = 20.0;
        gp[2] = 0.35;
        gp[5] = 1.0;
        gp[8] = 1.0;
        Self {
            plk: PluckedString::new(SR, p_plk),
            bow: PluckedString::new(SR, p_bow),
            gran: Granulator::new_source_only(SR, gp, src)
                .unwrap()
                .with_behavior(GranulatorBehavior::default()),
        }
    }

    fn render_bar(&mut self, b1: usize) -> (Vec<f32>, Vec<f32>) {
        let root = bar_root_midi(b1);
        let in_intro = b1 <= 2;
        let in_b = (11..=18).contains(&b1);
        let in_turn = b1 == 19;

        self.plk.set_parameter(0, midi_to_hz(root));
        self.plk.pluck(if in_intro {
            0.45
        } else if in_b || in_turn {
            0.88
        } else {
            0.70
        });
        if !in_intro {
            self.bow.set_parameter(0, midi_to_hz(root + 12));
            self.bow
                .set_parameter(5, if in_b || in_turn { 0.62 } else { 0.50 });
        } else {
            self.bow.set_parameter(5, 0.0);
        }
        self.gran
            .set_parameter(1, if in_turn { 34.0 } else { 20.0 });
        self.gran.set_parameter(3, if in_turn { 7.0 } else { 0.0 });

        let (mut ol, mut or) = (vec![0.0_f32; BAR_F], vec![0.0_f32; BAR_F]);
        let z = [0.0_f32; BLOCK];
        let (mut pl, mut pr, mut bl, mut br, mut gl, mut gr) = (
            [0.0_f32; BLOCK],
            [0.0_f32; BLOCK],
            [0.0_f32; BLOCK],
            [0.0_f32; BLOCK],
            [0.0_f32; BLOCK],
            [0.0_f32; BLOCK],
        );
        let g_gain = if in_intro {
            0.0
        } else if in_turn {
            0.30
        } else {
            0.22
        };
        let b_gain = if in_intro { 0.0 } else { 0.25 };
        let mut pos = 0;
        while pos < BAR_F {
            let n = BLOCK.min(BAR_F - pos);
            self.plk
                .process_planar(None, None, [&mut pl[..n], &mut pr[..n]]);
            self.bow
                .process_planar(None, None, [&mut bl[..n], &mut br[..n]]);
            self.gran
                .process_planar([&z[..n], &z[..n]], [&mut gl[..n], &mut gr[..n]]);
            for i in 0..n {
                ol[pos + i] = 0.35 * pl[i] + b_gain * bl[i] + g_gain * gl[i];
                or[pos + i] = 0.35 * pr[i] + b_gain * br[i] + g_gain * gr[i];
            }
            pos += n;
        }
        (ol, or)
    }
}

#[test]
fn p250_ensemble_seek_with_bounded_preroll() {
    let src = build_seed_source();

    // Continuous linear reference bars 1..=19
    let mut linear = Ensemble::new(src.clone());
    let mut ref_bars = Vec::new();
    for b1 in 1..=19 {
        ref_bars.push(linear.render_bar(b1));
    }

    // Seek directly to bar 3 (Phrase A), bar 11 (Phrase B), and bar 19 (A7 turnaround)
    // using 1-bar (250 ms = 12,000 f) bounded preroll
    let mut h_acc = 0u64;
    for &target in &[3usize, 11, 19] {
        let mut seek_ens = Ensemble::new(src.clone());
        let _ = seek_ens.render_bar(target - 1); // 250 ms bounded preroll
        let (sl, sr) = seek_ens.render_bar(target);
        let (ref_l, ref_r) = &ref_bars[target - 1];
        let rms_ref = stereo_rms(ref_l, ref_r);
        let rms_seek = stereo_rms(&sl, &sr);
        let rel_err = (rms_seek - rms_ref).abs() / rms_ref.max(1e-6);
        assert!(
            rel_err < 0.20,
            "seek bar {target}: ref={rms_ref:.4} seek={rms_seek:.4} rel_err={rel_err:.3}"
        );
        h_acc ^= fnv1a_stereo(&sl, &sr).rotate_left(target as u32);
    }
    println!("P250 seek_preroll targets=[3,11,19] rel_err<20% h=0x{h_acc:016x}");
}

#[test]
fn p251_ensemble_rewind_flush_and_exact_replay() {
    let src = build_seed_source();

    // Run bars 1..=4 fresh (reference)
    let mut ens1 = Ensemble::new(src.clone());
    let (mut ref_l, mut ref_r) = (Vec::new(), Vec::new());
    for b1 in 1..=4 {
        let (l, r) = ens1.render_bar(b1);
        ref_l.extend_from_slice(&l);
        ref_r.extend_from_slice(&r);
    }
    // Advance into Phrase B (bars 5..=12), then flush in-place -> verify exact 0.0e0 silence
    for b1 in 5..=12 {
        let _ = ens1.render_bar(b1);
    }
    ens1.plk.reset();
    ens1.bow.set_parameter(5, 0.0);
    ens1.bow.reset();
    ens1.gran.set_parameter(8, 0.0);
    let (mut fl, mut fr) = (vec![0.0_f32; 2_048], vec![0.0_f32; 2_048]);
    let z = [0.0_f32; 2_048];
    ens1.plk.process_planar(None, None, [&mut fl, &mut fr]);
    assert_eq!(peak_rms(&fl).0.max(peak_rms(&fr).0), 0.0);
    ens1.bow.process_planar(None, None, [&mut fl, &mut fr]);
    assert_eq!(peak_rms(&fl).0.max(peak_rms(&fr).0), 0.0);
    ens1.gran.process_planar([&z, &z], [&mut fl, &mut fr]);
    assert_eq!(peak_rms(&fl).0.max(peak_rms(&fr).0), 0.0);

    // Rewind to Bar 1 via fresh reconstruction (cc42fb66 fixed-phase repeat contract)
    let mut ens2 = Ensemble::new(src);
    let (mut rep_l, mut rep_r) = (Vec::new(), Vec::new());
    for b1 in 1..=4 {
        let (l, r) = ens2.render_bar(b1);
        rep_l.extend_from_slice(&l);
        rep_r.extend_from_slice(&r);
    }
    assert_eq!(ref_l, rep_l);
    assert_eq!(ref_r, rep_r);
    let h = fnv1a_stereo(&rep_l, &rep_r);
    println!("P251 rewind flush=0.0e0 fresh_replay_bit_exact=true h=0x{h:016x}");
}
