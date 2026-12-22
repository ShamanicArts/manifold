//! P86–87: Active-grain snapshot audio equivalence with telemetry enabled vs disabled at BOTH
//! `44.1 kHz` and `48 kHz`, including mid-stream `SharedStereoSource` generation replacement
//! (`gen 1 -> gen 2 -> gen 3`).
//!
//! Proves `Granulator::snapshot_active_grains` is 100% read-only / side-effect-free on audio
//! state (bit-for-bit `0.0` audio difference between telemetry-on and telemetry-off runs) while
//! verifying every snapshot reports valid `[0, 1)` positions and clears pre-swap grains on
//! generation replacement.
//!
//! Pure upstream verification/test evidence: zero production/DSP/ABI/pin changes.

use manifold_pack_spectral::granulator::{
    DEFAULT_MAX_SOURCE_FRAMES, DEFAULTS, GrainSnapshot, Granulator, GranulatorBehavior, MAX_GRAINS,
    SharedStereoSource,
};

const BLOCK: usize = 128;

fn make_source(sr: f32, freq: f32) -> SharedStereoSource {
    let frames = (0.45 * sr).round() as usize;
    let mut pcm = vec![0.0_f32; frames * 2];
    for f in 0..frames {
        let t = f as f32 / sr;
        let s = 0.26 * (2.0 * std::f32::consts::PI * freq * t).sin();
        pcm[f * 2] = s;
        pcm[f * 2 + 1] = s * 0.95;
    }
    SharedStereoSource::from_interleaved(&pcm, sr, sr, DEFAULT_MAX_SOURCE_FRAMES)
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

#[test]
fn p86_p87_snapshot_audio_equivalence_at_44k1_and_48k_with_generation_replacement() {
    for &sr in &[44_100.0_f32, 48_000.0_f32] {
        let src1 = make_source(sr, 220.0);
        let src2 = make_source(sr, 330.0);
        let src3 = make_source(sr, 440.0);

        let mut p = DEFAULTS;
        p[0] = 85.0; // grainSize ms
        p[1] = 28.0; // density Hz
        p[2] = 0.35;
        p[4] = 0.18;
        p[5] = 1.0;
        p[7] = 0.0;
        p[8] = 1.0;
        p[9] = 0.10;
        p[10] = 0.90;

        let behavior = GranulatorBehavior {
            reset_seed: Some(0x8687),
            immediate_first_grain: true,
        };
        let mut g_on = Granulator::new_source_only(sr, p, src1.clone())
            .expect("g_on")
            .with_behavior(behavior);
        let mut g_off = Granulator::new_source_only(sr, p, src1)
            .expect("g_off")
            .with_behavior(behavior);

        let total_blocks = 300usize; // ~0.80–0.87 s across 3 source generations
        let total_frames = total_blocks * BLOCK;
        let zero = [0.0_f32; BLOCK];
        let mut on_l = vec![0.0_f32; total_frames];
        let mut on_r = vec![0.0_f32; total_frames];
        let mut off_l = vec![0.0_f32; total_frames];
        let mut off_r = vec![0.0_f32; total_frames];

        let mut snap_buf = [GrainSnapshot {
            normalized_position: 0.0,
            normalized_age: 0.0,
            envelope: 0.0,
        }; MAX_GRAINS];
        let mut gen_id = 1u64;
        let mut snaps_collected = 0usize;
        let mut max_grains_seen = 0usize;

        for blk in 0..total_blocks {
            // Live generation replacements at blocks 100 (gen 1 -> 2) and 200 (gen 2 -> 3).
            if blk == 100 {
                let _r_on = g_on
                    .try_install_shared_source(src2.clone())
                    .expect("swap 2");
                let _r_off = g_off
                    .try_install_shared_source(src2.clone())
                    .expect("swap 2");
                gen_id = 2;
                // Immediately after swap (before next process_planar), active grains MUST be 0!
                assert_eq!(g_on.snapshot_active_grains(&mut snap_buf), 0);
            } else if blk == 200 {
                let _r_on = g_on
                    .try_install_shared_source(src3.clone())
                    .expect("swap 3");
                let _r_off = g_off
                    .try_install_shared_source(src3.clone())
                    .expect("swap 3");
                gen_id = 3;
                assert_eq!(g_on.snapshot_active_grains(&mut snap_buf), 0);
            }

            let pos = blk * BLOCK;
            g_on.process_planar(
                [&zero, &zero],
                [&mut on_l[pos..pos + BLOCK], &mut on_r[pos..pos + BLOCK]],
            );
            g_off.process_planar(
                [&zero, &zero],
                [&mut off_l[pos..pos + BLOCK], &mut off_r[pos..pos + BLOCK]],
            );

            // Telemetry-enabled voice queries snapshot on EVERY block; disabled voice never does.
            let count = g_on.snapshot_active_grains(&mut snap_buf);
            assert!((1..=MAX_GRAINS).contains(&count));
            for g in &snap_buf[..count] {
                assert!(
                    g.normalized_position >= 0.10 - 1e-4 && g.normalized_position < 0.90 + 1e-4,
                    "sr={sr} gen={gen_id}: snapshot pos {} outside [0.10, 0.90]",
                    g.normalized_position
                );
                assert!(g.normalized_age >= 0.0 && g.normalized_age <= 1.0);
                assert!(g.envelope >= 0.0 && g.envelope <= 1.0);
            }
            snaps_collected += 1;
            max_grains_seen = max_grains_seen.max(count);
        }

        let hash_on = fnv1a_stereo(&on_l, &on_r);
        let hash_off = fnv1a_stereo(&off_l, &off_r);
        assert_eq!(
            hash_on, hash_off,
            "sr={sr}: telemetry-enabled audio MUST match telemetry-disabled audio bit-for-bit"
        );
        assert_eq!(
            on_l.iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
            off_l.iter().map(|v| v.to_bits()).collect::<Vec<_>>()
        );
        assert_eq!(
            on_r.iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
            off_r.iter().map(|v| v.to_bits()).collect::<Vec<_>>()
        );
        println!(
            "P86_87_EQUIV sr={sr:.0} hash_on={hash_on:#018x} hash_off={hash_off:#018x} snaps={snaps_collected} max_grains={max_grains_seen} gens=3"
        );
    }
}
