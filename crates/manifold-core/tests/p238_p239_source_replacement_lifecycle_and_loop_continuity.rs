//! P238–239 (Batch 2 of Wave P232–243, `#7958778325`):
//! - `P238`: `SharedStereoSource` hot-replacement lifecycle via `try_install_shared_source`
//!   and `take_shared_source` — zero audio-thread Arc drop, rate-mismatch rejection returning
//!   rejected ownership intact, clean A -> B -> silent -> unload -> reload recovery.
//! - `P239`: Loop continuity across Forge `108 BPM` phrase boundary — continuous cloud seam
//!   (zero dropout) vs fresh-instance fixed-phase bit-exact repeat on `cc42fb66`.
//!
//! Pure upstream fixture/test evidence: zero pin, ABI, production, or media changes.

use manifold_pack_spectral::granulator::{
    DEFAULT_MAX_SOURCE_FRAMES, DEFAULTS as GRAN_DEFAULTS, GranularSourceError, Granulator,
    GranulatorBehavior, SharedStereoSource,
};
use manifold_pack_synth::plucked_string::{DEFAULTS as STR_DEFAULTS, PluckedString};

const SR: f32 = 48_000.0;
const BLOCK: usize = 256;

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

fn zcr(s: &[f32]) -> f32 {
    s.windows(2)
        .filter(|w| (w[0] >= 0.0 && w[1] < 0.0) || (w[0] < 0.0 && w[1] >= 0.0))
        .count() as f32
        / s.len().max(1) as f32
}

fn make_bow_src(sr: f32, midi: u8, brightness: f32, frames: usize) -> SharedStereoSource {
    let mut p = STR_DEFAULTS;
    p[0] = midi_to_hz(midi);
    p[1] = 2.40;
    p[2] = brightness;
    p[3] = 0.25;
    p[4] = 0.06;
    p[5] = 0.52;
    p[6] = 0.35;
    p[7] = 0.85;
    let mut ps = PluckedString::new(sr, p);
    let (mut wl, mut wr) = (vec![0.0_f32; 12_000], vec![0.0_f32; 12_000]);
    ps.process_planar(None, None, [&mut wl, &mut wr]);
    let (mut l, mut r) = (vec![0.0_f32; frames], vec![0.0_f32; frames]);
    ps.process_planar(None, None, [&mut l, &mut r]);
    let mut inter = Vec::with_capacity(frames * 2);
    for i in 0..frames {
        inter.push(l[i]);
        inter.push(r[i]);
    }
    SharedStereoSource::from_interleaved(&inter, sr, sr, DEFAULT_MAX_SOURCE_FRAMES).unwrap()
}

fn run_gran(g: &mut Granulator, frames: usize) -> (Vec<f32>, Vec<f32>) {
    let z = [0.0_f32; BLOCK];
    let (mut ol, mut or) = (vec![0.0_f32; frames], vec![0.0_f32; frames]);
    let mut pos = 0;
    while pos < frames {
        let n = BLOCK.min(frames - pos);
        g.process_planar(
            [&z[..n], &z[..n]],
            [&mut ol[pos..pos + n], &mut or[pos..pos + n]],
        );
        pos += n;
    }
    (ol, or)
}

#[test]
fn p238_shared_source_replacement_lifecycle() {
    let src_a = make_bow_src(SR, 50, 0.22, 24_000); // dark D3 @ 48 kHz
    let src_b = make_bow_src(SR, 81, 0.88, 24_000); // bright A5 @ 48 kHz
    let src_wrong_sr = make_bow_src(44_100.0, 50, 0.50, 22_050);
    let src_silent = SharedStereoSource::from_interleaved(
        &vec![0.0_f32; 48_000],
        SR,
        SR,
        DEFAULT_MAX_SOURCE_FRAMES,
    )
    .unwrap();

    let mut gp = GRAN_DEFAULTS;
    gp[0] = 70.0;
    gp[1] = 24.0;
    gp[2] = 0.40;
    gp[5] = 1.0;
    gp[8] = 1.0;

    let mut g = Granulator::new_source_only(SR, gp, src_a.clone())
        .unwrap()
        .with_behavior(GranulatorBehavior::default());

    // 1. Render Source A
    let (la, ra) = run_gran(&mut g, 14_400);
    let rms_a = stereo_rms(&la[4_800..], &ra[4_800..]);
    let zcr_a = zcr(&la[4_800..]);
    assert!(rms_a > 0.04);

    // 2. Reject 44.1 kHz mismatch without dropping incoming Arc or disturbing Source A
    let err = g.try_install_shared_source(src_wrong_sr).unwrap_err();
    assert!(matches!(
        err.0,
        GranularSourceError::TargetRateMismatch { .. }
    ));
    assert_eq!(err.1.strong_count(), 1);
    assert!(g.shared_source().unwrap().ptr_eq(&src_a));

    // 3. Hot-swap to Source B -> displaced Source A returned for off-thread retirement
    let displaced_a = g.try_install_shared_source(src_b.clone()).unwrap().unwrap();
    assert!(displaced_a.ptr_eq(&src_a));
    let (lb, rb) = run_gran(&mut g, 14_400);
    let rms_b = stereo_rms(&lb[4_800..], &rb[4_800..]);
    let zcr_b = zcr(&lb[4_800..]);
    assert!(rms_b > 0.04 && zcr_b > zcr_a * 4.0);

    // 4. Hot-swap to silent source -> exact 0.0e0
    let displaced_b = g.try_install_shared_source(src_silent).unwrap().unwrap();
    assert!(displaced_b.ptr_eq(&src_b));
    let (ls, rs) = run_gran(&mut g, 9_600);
    assert_eq!(peak_rms(&ls).0.max(peak_rms(&rs).0), 0.0);

    // 5. Unload via take_shared_source -> exact 0.0e0 & 0 active grains
    let unloaded = g.take_shared_source();
    assert!(unloaded.is_some());
    let (lu, ru) = run_gran(&mut g, 4_800);
    assert_eq!(peak_rms(&lu).0.max(peak_rms(&ru).0), 0.0);
    assert_eq!(g.active_grain_count(), 0);

    // 6. Reload Source A -> clean recovery
    assert!(
        g.try_install_shared_source(src_a.clone())
            .unwrap()
            .is_none()
    );
    let (lr, rr) = run_gran(&mut g, 14_400);
    let rms_rec = stereo_rms(&lr[4_800..], &rr[4_800..]);
    assert!(rms_rec > 0.04);

    let h = fnv1a_stereo(&la, &ra) ^ fnv1a_stereo(&lb, &rb) ^ fnv1a_stereo(&lr, &rr);
    println!(
        "P238 lifecycle zcr_A={zcr_a:.4} zcr_B={zcr_b:.4} silent=0.0e0 unload=0.0e0 rec_rms={rms_rec:.4} h=0x{h:016x}"
    );
}

#[test]
fn p239_loop_continuity_seamless_vs_fixed_phase_repeat() {
    let src = make_bow_src(SR, 50, 0.50, 36_000);
    let mut gp = GRAN_DEFAULTS;
    gp[0] = 85.0;
    gp[1] = 24.0;
    gp[2] = 0.20;
    gp[5] = 1.0;
    gp[8] = 1.0;

    let loop_len = 26_667usize; // 1 beat @ 108 BPM, 48 kHz (scaled phrase loop)
    let total = loop_len * 2;
    let z = [0.0_f32; BLOCK];

    // (a) Continuous Granulator across loop boundary -> zero dropout at seam
    let mut g_cont = Granulator::new_source_only(SR, gp, src.clone())
        .unwrap()
        .with_behavior(GranulatorBehavior::default());
    let (mut cl, mut cr) = (vec![0.0_f32; total], vec![0.0_f32; total]);
    let mut pos = 0;
    while pos < total {
        let n = BLOCK.min(total - pos);
        let phase = (pos % loop_len) as f32 / loop_len as f32;
        g_cont.set_parameter(2, 0.20 + 0.55 * phase);
        g_cont.process_planar(
            [&z[..n], &z[..n]],
            [&mut cl[pos..pos + n], &mut cr[pos..pos + n]],
        );
        pos += n;
    }
    let seam_rms = stereo_rms(
        &cl[loop_len - 1_200..loop_len + 1_200],
        &cr[loop_len - 1_200..loop_len + 1_200],
    );
    let seam_step = cl[loop_len - 256..loop_len + 256]
        .windows(2)
        .map(|w| (w[1] - w[0]).abs())
        .fold(0.0_f32, f32::max);
    assert!(seam_rms > 0.04, "loop seam dropped out: rms={seam_rms:.5}");
    assert!(seam_step < 0.85, "loop seam clicked: step={seam_step:.4}");
    let h_cont = fnv1a_stereo(&cl, &cr);

    // (b) Fresh-reconstructed Granulator at loop boundary -> bit-exact Pass 1 == Pass 2
    let render_pass = || {
        let mut g = Granulator::new_source_only(SR, gp, src.clone())
            .unwrap()
            .with_behavior(GranulatorBehavior::default());
        let (mut l, mut r) = (vec![0.0_f32; loop_len], vec![0.0_f32; loop_len]);
        let mut p = 0;
        while p < loop_len {
            let n = BLOCK.min(loop_len - p);
            let phase = p as f32 / loop_len as f32;
            g.set_parameter(2, 0.20 + 0.55 * phase);
            g.process_planar([&z[..n], &z[..n]], [&mut l[p..p + n], &mut r[p..p + n]]);
            p += n;
        }
        (l, r)
    };
    let (p1l, p1r) = render_pass();
    let (p2l, p2r) = render_pass();
    assert_eq!(p1l, p2l);
    assert_eq!(p1r, p2r);
    let h_fixed = fnv1a_stereo(&p1l, &p1r);
    println!(
        "P239 loop_continuity seam_rms={seam_rms:.4} seam_step={seam_step:.4} cont_h=0x{h_cont:016x} fixed_repeat_h=0x{h_fixed:016x}"
    );
}
