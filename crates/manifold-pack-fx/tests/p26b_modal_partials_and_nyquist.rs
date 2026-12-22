//! P26b: Offline impulse audit of exact built-in (`0=String..5=Tube`) and custom
//! (`6=Custom`) `ModalBank` partials and frequency/Nyquist suppression (`< 15 Hz`,
//! `0.40*sr..0.45*sr` taper, `>= 0.45*sr` hard mute).
//!
//! Explicitly distinguishes:
//! - **Observable via public API:** rendered audio DFT peaks, relative amplitudes,
//!   stereo spread polarity, and decay rates.
//! - **Inferred / non-observable via public API:** internal `GEOMETRIES` table and
//!   per-mode `radius`/`gain_l`/`gain_r` arrays are private, and `ModalBankNode::meter()`
//!   returns `None` (no MIDI claims; `ModalBank` is strictly an audio processor).

use manifold_pack_fx::modal_bank::{self, CUSTOM_GEOMETRY_INDEX, ModalBank};

const SR: f32 = 48_000.0;

fn dft_mag(samples: &[f32], sr: f32, freq: f32) -> f32 {
    let m = samples.len();
    let (mut re, mut im) = (0.0f64, 0.0f64);
    for (k, &s) in samples.iter().enumerate() {
        let w = 0.5 * (1.0 - (std::f64::consts::TAU * k as f64 / m as f64).cos());
        let a = std::f64::consts::TAU * f64::from(freq) * k as f64 / f64::from(sr);
        re += f64::from(s) * w * a.cos();
        im -= f64::from(s) * w * a.sin();
    }
    (re * re + im * im).sqrt() as f32
}

fn render_impulse(bank: &mut ModalBank, frames: usize) -> (Vec<f32>, Vec<f32>) {
    let mut imp = vec![0.0f32; frames];
    imp[0] = 1.0;
    let mut ol = vec![0.0f32; frames];
    let mut or = vec![0.0f32; frames];
    for start in (0..frames).step_by(128) {
        let end = (start + 128).min(frames);
        bank.process_planar(
            [&imp[start..end], &imp[start..end]],
            [&mut ol[start..end], &mut or[start..end]],
        );
    }
    (ol, or)
}

#[test]
fn observable_impulse_partials_match_all_six_builtin_geometries() {
    let frames = 16_384usize;
    let f0 = 200.0_f32;

    // Each built-in geometry (`0..=5`) tested with structure=0, brightness=1, position=0.13
    // (avoids low integer nodal cancellations), stereoSpread=0 (mono sum).
    // Expected first 3 observable partials and one quiet off-mode reference frequency:
    let cases: [(&str, f32, [f32; 3], f32); 6] = [
        ("String", 0.0, [200.0, 400.2, 600.8], 300.0),
        ("Bar", 1.0, [200.0, 551.2, 1080.8], 375.0),
        ("Bell", 2.0, [100.0, 200.0, 236.6], 150.0), // Bell mode 0 is 0.5x hum partial!
        ("Membrane", 3.0, [200.0, 318.6, 427.2], 260.0),
        ("Plate", 4.0, [200.0, 294.0, 418.0], 245.0),
        ("Tube", 5.0, [200.0, 600.0, 1000.0], 310.0), // Stopped cylindrical pipe: odd harmonics
    ];

    for (name, geom_idx, partials, off_hz) in cases {
        let mut p = modal_bank::DEFAULTS;
        p[0] = geom_idx;
        p[1] = f0;
        p[2] = 0.0; // unwarped structure
        p[3] = 1.0; // full brightness
        p[4] = 1.5; // 1.5 s RT60
        p[5] = 0.13; // off-node strike position
        p[6] = 0.0; // mono so L captures all modes
        p[7] = 1.0; // pure wet
        let mut bank = ModalBank::new(SR, p);
        let (ol, or) = render_impulse(&mut bank, frames);
        assert_eq!(ol, or, "{name}: stereoSpread=0 must produce identical L/R");

        let off_mag = dft_mag(&ol, SR, off_hz);
        let mags = partials.map(|hz| dft_mag(&ol, SR, hz));
        eprintln!(
            "P26b {name:8} (f0=200): partials={partials:?} mags=[{:.2}, {:.2}, {:.2}] off({off_hz:.0}Hz)={off_mag:.3}",
            mags[0], mags[1], mags[2]
        );
        for (idx, &m) in mags.iter().enumerate() {
            assert!(
                m > off_mag * 8.0,
                "{name} partial {} ({} Hz) failed SNR check: {m:.3} vs off {off_mag:.3}",
                idx,
                partials[idx]
            );
        }
    }

    // Observable stereo spread verification: at stereoSpread=1.0, even mode indices pan L
    // (`pan = -1 -> cos(0)=1, sin(0)=0`) and odd mode indices pan R (`pan = +1 -> cos(pi/2)=0, sin(pi/2)=1`)!
    let mut ps = modal_bank::DEFAULTS;
    ps[0] = CUSTOM_GEOMETRY_INDEX as f32;
    ps[1] = 200.0;
    ps[3] = 1.0;
    ps[4] = 1.5;
    ps[5] = 0.17;
    ps[6] = 1.0; // full stereo spread
    ps[7] = 1.0;
    let mut mb_st = ModalBank::new(SR, ps);
    assert!(mb_st.set_custom_modes(&[1.0, 1.0, 1.0, 2.5, 1.0, 1.0]));
    let (sl, sr_out) = render_impulse(&mut mb_st, frames);
    assert!(dft_mag(&sl, SR, 200.0) > dft_mag(&sr_out, SR, 200.0) * 100.0);
    assert!(dft_mag(&sr_out, SR, 500.0) > dft_mag(&sl, SR, 500.0) * 100.0);
}

#[test]
fn observable_sub_15hz_and_nyquist_taper_and_hard_mute_suppression() {
    let frames = 16_384usize;

    // 1. Sub-15 Hz suppression (`modal_bank.rs:325`: `fm < 15.0` -> muted):
    //    At `f0 = 25 Hz` (min `freqHz`), custom mode 0 at `ratio = 0.5` (`12.5 Hz < 15 Hz`)
    //    is muted, while mode 1 at `ratio = 1.0` (`25 Hz`) and mode 2 at `ratio = 4.0` (`100 Hz`) ring!
    let mut p_low = modal_bank::DEFAULTS;
    p_low[0] = CUSTOM_GEOMETRY_INDEX as f32;
    p_low[1] = 25.0;
    p_low[3] = 1.0;
    p_low[4] = 2.0;
    p_low[5] = 0.17;
    p_low[6] = 0.0;
    p_low[7] = 1.0;
    let mut low_bank = ModalBank::new(SR, p_low);
    assert!(low_bank.set_custom_modes(&[0.5, 1.0, 1.0, 1.0, 1.0, 1.0, 4.0, 1.0, 1.0]));
    let (ll, _) = render_impulse(&mut low_bank, frames);
    let m_sub15 = dft_mag(&ll, SR, 12.5);
    let m_25 = dft_mag(&ll, SR, 25.0);
    let m_100 = dft_mag(&ll, SR, 100.0);
    eprintln!("P26b sub-15Hz check: 12.5Hz={m_sub15:.4} 25Hz={m_25:.4} 100Hz={m_100:.4}");
    assert!(m_100 > m_sub15 * 10.0 && m_25 > m_sub15 * 3.0);

    // 2. Nyquist taper (`0.40*sr = 19_200 Hz` .. `0.45*sr = 21_600 Hz`) and hard mute (`>= 21_600 Hz`):
    //    Place 3 single-mode custom tests at `f0 = 4000 Hz` (`position = 0.5`, single mode `m = 0` so
    //    `nodal = sin(pi * 0.5) = 1.0` and `order_norm = 0.0` -> zero brightness/nodal confound!):
    //    - `ratio = 4.0` -> `16_000 Hz` (`< 19_200`, `nyq_fade = 1.0`)
    //    - `ratio = 5.1` -> `20_400 Hz` (exact midpoint of `19_200..21_600`, `nyq_fade = 0.5`)
    //    - `ratio = 5.5` -> `22_000 Hz` (`>= 21_600`, hard muted -> exact `0.0` output!)
    let measure_single_mode = |ratio: f32| -> (f32, f32) {
        let mut p = modal_bank::DEFAULTS;
        p[0] = CUSTOM_GEOMETRY_INDEX as f32;
        p[1] = 4000.0;
        p[3] = 1.0;
        p[4] = 1.0;
        p[5] = 0.5;
        p[6] = 0.0;
        p[7] = 1.0;
        let mut bank = ModalBank::new(SR, p);
        assert!(bank.set_custom_modes(&[ratio, 1.0, 1.0]));
        let (ol, _) = render_impulse(&mut bank, frames);
        let peak_abs = ol.iter().fold(0.0f32, |m, s| m.max(s.abs()));
        let mag = dft_mag(&ol, SR, (4000.0 * ratio).min(SR * 0.5));
        (peak_abs, mag)
    };

    let (pk_16k, mag_16k) = measure_single_mode(4.0);
    let (_pk_20_4k, mag_20_4k) = measure_single_mode(5.1);
    let (pk_22k, mag_22k) = measure_single_mode(5.5);
    let taper_ratio = mag_20_4k / mag_16k;
    eprintln!(
        "P26b Nyquist suppression (48kHz, taper 19.2..21.6k): 16k={mag_16k:.3} (pk={pk_16k:.4}) | 20.4k={mag_20_4k:.3} (ratio={taper_ratio:.3}) | 22k_muted={mag_22k:.6} (pk={pk_22k:.6})"
    );
    assert!(mag_16k > 10.0);
    assert!(
        (taper_ratio - 0.5).abs() < 0.08,
        "20.4 kHz midpoint should attenuate by ~0.5x vs 16 kHz, got {taper_ratio:.3}"
    );
    assert_eq!(
        pk_22k, 0.0,
        "mode >= 0.45*sr (22 kHz) must be hard-muted to exact 0.0"
    );
}
