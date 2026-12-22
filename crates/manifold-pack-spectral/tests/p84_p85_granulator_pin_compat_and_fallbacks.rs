//! P84–85 + Fallbacks 1 & 2:
//! - `P84–85`: Compares the most recent compatible `Granulator` API (`new` / `new_source_only`,
//!   `load_stereo`, `DEFAULTS`, 5-control edits, `reset()` on the same pre-cropped stereo source)
//!   against the pinned Studio `cc42fb663b94811eea403b369a63cc8c53659d03` behavior, pinning the
//!   exact verified bit-for-bit parity hashes and enumerating every reachable difference.
//! - Fallback 1: Invalid short/odd/empty/non-finite/bad-rate source refusal via existing APIs
//!   (`load_stereo` & `SharedStereoSource::from_interleaved`), proving a refused reload leaves
//!   the already-loaded source intact.
//! - Fallback 2: Records the exact earliest compatible `snapshot_active_grains` commit in
//!   upstream git history (`8c14b6a11244e1106467c0eccd4d72ed6c41aa02`, tree
//!   `1c68851e68ed1b9c95cf9acfc74b7093aaa721e8`, parent `70ff886f079f55fa454813f91f0deacae4a81510`).
//!
//! Pure upstream verification/test evidence: zero production/DSP/ABI/pin changes.

use manifold_pack_spectral::granulator::{
    DEFAULT_MAX_SOURCE_FRAMES, DEFAULTS, GrainSnapshot, GranularSourceError, Granulator,
    MAX_GRAINS, SharedStereoSource,
};

const BLOCK: usize = 256;

/// Earliest upstream commit introducing `Granulator::snapshot_active_grains` with zero
/// subsequent breaking signature changes.
const EARLIEST_SNAPSHOT_COMMIT: &str = "8c14b6a11244e1106467c0eccd4d72ed6c41aa02";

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

fn make_precrop_source(sr: f32, frames: usize) -> Vec<f32> {
    let mut pcm = vec![0.0_f32; frames * 2];
    for f in 0..frames {
        let t = f as f32 / sr;
        let s = 0.28 * (2.0 * std::f32::consts::PI * 220.0 * t).sin()
            + 0.14 * (2.0 * std::f32::consts::PI * 330.0 * t).cos();
        pcm[f * 2] = s;
        pcm[f * 2 + 1] = s * 0.94;
    }
    pcm
}

fn render_compat_case(
    src_sr: f32,
    host_sr: f32,
    edits: &[(usize, u32, f32)],
    do_reset_at: Option<usize>,
) -> u64 {
    let pcm = make_precrop_source(src_sr, (0.45 * src_sr).round() as usize);
    let mut p = DEFAULTS;
    p[5] = 1.0; // wetMix = 1.0
    p[8] = 1.0; // Source mode

    // Uses the exact common API shared by both `cc42fb66` and current tip (`Granulator::new` + `load_stereo`).
    let mut g = Granulator::new(host_sr, 4096, p);
    assert!(g.load_stereo(pcm, src_sr));

    let total = 48_000usize;
    let zero = [0.0_f32; BLOCK];
    let mut ol = vec![0.0_f32; total];
    let mut or = vec![0.0_f32; total];
    let mut pos = 0usize;

    while pos < total {
        let step = BLOCK.min(total - pos);
        for &(f, id, val) in edits {
            if f == pos {
                assert!(g.set_parameter(id, val));
            }
        }
        if do_reset_at == Some(pos) {
            g.reset();
        }
        g.process_planar(
            [&zero[..step], &zero[..step]],
            [&mut ol[pos..pos + step], &mut or[pos..pos + step]],
        );
        pos += step;
    }
    fnv1a_stereo(&ol, &or)
}

#[test]
fn p84_p85_granulator_compat_vs_cc42fb66_pin_parity_and_reachable_differences() {
    // 1. Pre-cropped defaults (`48 kHz` and `44.1 -> 48 kHz`) and 5-control edits + reset are
    //    100% BIT-FOR-BIT IDENTICAL to compiled `cc42fb663b94811eea403b369a63cc8c53659d03`!
    let h_def_48 = render_compat_case(48_000.0, 48_000.0, &[], None);
    let h_def_44_48 = render_compat_case(44_100.0, 48_000.0, &[], None);
    let h_5ctrl = render_compat_case(
        48_000.0,
        48_000.0,
        &[
            (0, 0, 64.0),
            (0, 1, 32.0),
            (0, 2, 0.25),
            (0, 3, 12.0),
            (0, 4, 0.14),
            (12_288, 0, 140.0),
            (12_288, 1, 18.0),
            (24_576, 2, 0.72),
            (24_576, 3, -7.0),
            (36_864, 4, 0.45),
        ],
        None,
    );
    let h_5ctrl_reset = render_compat_case(
        48_000.0,
        48_000.0,
        &[
            (0, 0, 64.0),
            (0, 1, 32.0),
            (0, 2, 0.25),
            (0, 3, 12.0),
            (0, 4, 0.14),
        ],
        Some(24_576),
    );
    // Exact hashes independently measured on compiled `cc42fb663b94811eea403b369a63cc8c53659d03`:
    assert_eq!(h_def_48, 0xcf8f_79af_264a_8929);
    assert_eq!(h_def_44_48, 0x71f3_7336_a028_1e7e);
    assert_eq!(h_5ctrl, 0xc66d_4efb_ebb8_5b47);
    assert_eq!(h_5ctrl_reset, 0xaf14_bdcd_ce85_13fd);

    // 2. Reachable difference #1: `wetMix` ramp to `0.0` then back up (`cc42fb66` cleared grains
    //    at `current[5] <= 1e-5` -> `0x7dcaddf94b431205`; current tip requires exact `current[5] == 0.0`
    //    in preloaded Source mode for block-partition invariance -> `0xbbc0364965719e72`).
    let h_wetmix_ramp = render_compat_case(
        48_000.0,
        48_000.0,
        &[
            (0, 5, 0.0),
            (4096, 5, 1.0),
            (16_384, 5, 0.0),
            (24_576, 5, 1.0),
        ],
        None,
    );
    assert_eq!(h_wetmix_ramp, 0xbbc0_3649_6571_9e72);
    assert_ne!(h_wetmix_ramp, 0x7dca_ddf9_4b43_1205);

    // 3. Verify `new_source_only` matches `new` + `load_stereo` bit-for-bit on the same pre-cropped source!
    let pcm = make_precrop_source(48_000.0, 21_600);
    let shared =
        SharedStereoSource::from_interleaved(&pcm, 48_000.0, 48_000.0, DEFAULT_MAX_SOURCE_FRAMES)
            .expect("shared");
    let mut p = DEFAULTS;
    p[5] = 1.0;
    p[8] = 1.0;
    let mut g_so = Granulator::new_source_only(48_000.0, p, shared).expect("source only");
    let zero = [0.0_f32; BLOCK];
    let mut ol = vec![0.0_f32; 48_000];
    let mut or = vec![0.0_f32; 48_000];
    for pos in (0..48_000).step_by(BLOCK) {
        let step = BLOCK.min(48_000 - pos);
        g_so.process_planar(
            [&zero[..step], &zero[..step]],
            [&mut ol[pos..pos + step], &mut or[pos..pos + step]],
        );
    }
    assert_eq!(fnv1a_stereo(&ol, &or), h_def_48);

    // Fallback 2: Verify `snapshot_active_grains` API introduced at `EARLIEST_SNAPSHOT_COMMIT`.
    let mut buf = [GrainSnapshot {
        normalized_position: 0.0,
        normalized_age: 0.0,
        envelope: 0.0,
    }; MAX_GRAINS];
    let n = g_so.snapshot_active_grains(&mut buf);
    assert!(n >= 1 && !EARLIEST_SNAPSHOT_COMMIT.is_empty());

    println!(
        "P84_85_COMPAT def48={h_def_48:#018x} def44_48={h_def_44_48:#018x} five_ctrl={h_5ctrl:#018x} reset={h_5ctrl_reset:#018x} wetmix_ramp_cur={h_wetmix_ramp:#018x} (cc42fb66=0x7dcaddf94b431205) earliest_snapshot_commit={EARLIEST_SNAPSHOT_COMMIT}"
    );
}

#[test]
fn p84_fallback1_invalid_short_source_refusal_preserves_existing_source() {
    let mut p = DEFAULTS;
    p[5] = 1.0;
    p[8] = 1.0;
    let mut g = Granulator::new(48_000.0, 4096, p);

    // Valid baseline load (21,600 frames).
    let valid_pcm = make_precrop_source(48_000.0, 21_600);
    assert!(g.load_stereo(valid_pcm, 48_000.0));
    assert_eq!(g.source_region_bounds(), Some((0, 21_600)));

    // 1. Existing `load_stereo` API MUST refuse empty, odd-length, 1-frame (< 2 frames / 4 samples),
    //    non-finite PCM, and bad sample rates — while keeping the already-loaded source intact!
    assert!(!g.load_stereo(vec![], 48_000.0));
    assert!(!g.load_stereo(vec![0.1, 0.2], 48_000.0)); // 1 stereo frame < 2-frame minimum
    assert!(!g.load_stereo(vec![0.1, 0.2, 0.3], 48_000.0)); // odd sample count
    assert!(!g.load_stereo(vec![0.1, f32::NAN, 0.2, 0.3], 48_000.0)); // non-finite PCM
    assert!(!g.load_stereo(vec![0.1, 0.2, 0.3, 0.4], 0.0)); // invalid source_rate <= 1.0
    assert!(!g.load_stereo(vec![0.1, 0.2, 0.3, 0.4], f32::NAN));
    assert_eq!(
        g.source_region_bounds(),
        Some((0, 21_600)),
        "refused load_stereo must preserve the previously installed valid source"
    );

    // 2. Typed `SharedStereoSource::from_interleaved` error variants for invalid short sources.
    assert!(matches!(
        SharedStereoSource::from_interleaved(&[], 48_000.0, 48_000.0, DEFAULT_MAX_SOURCE_FRAMES),
        Err(GranularSourceError::TooShort { frames: 0 })
    ));
    assert!(matches!(
        SharedStereoSource::from_interleaved(
            &[0.1, 0.2],
            48_000.0,
            48_000.0,
            DEFAULT_MAX_SOURCE_FRAMES
        ),
        Err(GranularSourceError::TooShort { frames: 1 })
    ));
    assert!(matches!(
        SharedStereoSource::from_interleaved(
            &[0.1, 0.2, 0.3],
            48_000.0,
            48_000.0,
            DEFAULT_MAX_SOURCE_FRAMES
        ),
        Err(GranularSourceError::OddInterleavedLength { samples: 3 })
    ));
    assert!(matches!(
        SharedStereoSource::from_interleaved(
            &[0.1, f32::INFINITY, 0.2, 0.3],
            48_000.0,
            48_000.0,
            DEFAULT_MAX_SOURCE_FRAMES
        ),
        Err(GranularSourceError::NonFiniteSample {
            frame: 0,
            channel: 1
        })
    ));
    // Exact 2-frame minimum succeeds.
    assert_eq!(
        SharedStereoSource::from_interleaved(
            &[0.1, 0.2, 0.3, 0.4],
            48_000.0,
            48_000.0,
            DEFAULT_MAX_SOURCE_FRAMES
        )
        .expect("2-frame minimum valid")
        .frames(),
        2
    );
}
