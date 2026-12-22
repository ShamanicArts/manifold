//! P16: `manifold/spectral-smear` latency and parallel dry/wet impulse alignment
//! audit across `44.1 / 48 / 96 kHz` measuring exact nonzero onset, peak sample index
//! & amplitude, reported `latency_samples()`, `reset()` repeatability, and short
//! block-partition invariance (`[16, 32, 64, 128]`).
//!
//! Pure evidence — zero DSP behavior changes.

use manifold_node::{
    CustomNode, CustomNodeConfig, CustomNodeFactory, CustomProcessCtx, MAX_CUSTOM_PORTS, SignalKind,
};
use manifold_pack_spectral::pack::spectral_smear_factory;

fn run_partitioned_impulse(
    node: &mut dyn CustomNode,
    sr: f32,
    total: usize,
    blocks: &[usize],
) -> Vec<f32> {
    let mut out = vec![0.0f32; total];
    let in_sigs = [SignalKind::Audio; MAX_CUSTOM_PORTS];
    let out_sigs = [SignalKind::Audio; MAX_CUSTOM_PORTS];
    let mut extra = Vec::new();
    let mut pos = 0usize;
    let mut b_idx = 0usize;

    while pos < total {
        let len = blocks[b_idx % blocks.len()].min(total - pos);
        b_idx += 1;
        let mut in_l = vec![0.0f32; len];
        let mut in_r = vec![0.0f32; len];
        if pos == 0 {
            in_l[0] = 1.0;
            in_r[0] = 1.0;
        }
        let mut out_l = vec![0.0f32; len];
        let mut out_r = vec![0.0f32; len];
        let mut ctx = CustomProcessCtx::new(
            len,
            sr,
            len,
            1,
            in_sigs,
            [&in_l; MAX_CUSTOM_PORTS],
            [&in_r; MAX_CUSTOM_PORTS],
            1,
            out_sigs,
            &mut out_l,
            &mut out_r,
            &mut extra,
        );
        node.process(&mut ctx);
        out[pos..pos + len].copy_from_slice(&out_l);
        pos += len;
    }
    out
}

fn impulse_metrics(buf: &[f32], start: usize) -> (Option<usize>, Option<usize>, usize, f32) {
    let first_nonzero = buf[start..]
        .iter()
        .position(|s| *s != 0.0)
        .map(|i| start + i);
    let onset_1e6 = buf[start..]
        .iter()
        .position(|s| s.abs() > 1e-6)
        .map(|i| start + i);
    let mut best_i = start;
    let mut best_v = 0.0f32;
    for (i, &s) in buf.iter().enumerate().skip(start) {
        assert!(s.is_finite(), "non-finite sample at {i}");
        if s.abs() > best_v {
            best_v = s.abs();
            best_i = i;
        }
    }
    (first_nonzero, onset_1e6, best_i, best_v)
}

#[test]
fn spectral_smear_parallel_dry_wet_impulse_alignment_audit_at_441_48_96k() {
    let factory = spectral_smear_factory();
    let total = 2048usize;

    for sr in [44_100.0_f32, 48_000.0, 96_000.0] {
        // 1. Pure STFT wet (smear=1, morph=1, mix=1): reported latency is 0, while the
        //    512-pt / 128-hop STFT wet onset arrives >= 512 samples later (fixed sample counts).
        let mut wet_node = factory
            .prepare(&CustomNodeConfig::new(), sr, total)
            .unwrap();
        assert_eq!(wet_node.latency_samples(), 0);
        assert!(wet_node.set_parameter(0, 1.0)); // smear
        assert!(wet_node.set_parameter(1, 1.0)); // morph = STFT
        assert!(wet_node.set_parameter(4, 1.0)); // mix = 1.0 (pure wet)
        wet_node.reset();

        let wet_single = run_partitioned_impulse(wet_node.as_mut(), sr, total, &[total]);
        assert_eq!(wet_single[0], 0.0);
        let (wet_nonzero, wet_onset_1e6, wet_peak_idx, wet_peak_val) =
            impulse_metrics(&wet_single, 0);
        let wet_nonzero = wet_nonzero.expect("pure STFT wet must emit nonzero response");
        let wet_onset_1e6 = wet_onset_1e6.expect("pure STFT wet must exceed 1e-6");
        assert!(wet_nonzero >= 512, "sr={sr} wet_nonzero={wet_nonzero}");
        assert!(wet_peak_idx >= wet_onset_1e6 && wet_peak_val > 1e-3);

        // Reset repeatability: exact bit-for-bit identical impulse response after reset().
        wet_node.reset();
        let wet_repeat = run_partitioned_impulse(wet_node.as_mut(), sr, total, &[total]);
        assert_eq!(wet_single, wet_repeat, "sr={sr} reset repeatability failed");

        // Short block-partition invariance: [16, 32, 64, 128] matches single-block bit-for-bit.
        wet_node.reset();
        let wet_short = run_partitioned_impulse(wet_node.as_mut(), sr, total, &[16, 32, 64, 128]);
        assert_eq!(
            wet_single, wet_short,
            "sr={sr} short-partition invariance failed"
        );

        // 2. Parallel dry/wet blend (smear=1, morph=1, mix=0.5):
        //    dry impulse arrives UNCOMPENSATED at sample 0 (amplitude 0.5) while the STFT
        //    wet onset arrives at `wet_nonzero` (>= 512 samples later) — exact documented
        //    parallel dry/wet misalignment gap of `wet_nonzero` samples.
        let mut par_node = factory
            .prepare(&CustomNodeConfig::new(), sr, total)
            .unwrap();
        assert_eq!(par_node.latency_samples(), 0);
        assert!(par_node.set_parameter(0, 1.0));
        assert!(par_node.set_parameter(1, 1.0));
        assert!(par_node.set_parameter(4, 0.5));
        par_node.reset();

        let par_single = run_partitioned_impulse(par_node.as_mut(), sr, total, &[total]);
        assert!(
            (par_single[0] - 0.5).abs() < 1e-6,
            "sr={sr} parallel mix=0.5 dry at sample 0 expected 0.5, got {}",
            par_single[0]
        );
        // Samples 1..wet_nonzero are exact 0.0; samples 1..total match exact 0.5 * wet_single!
        assert!(
            par_single[1..wet_nonzero].iter().all(|&s| s == 0.0),
            "sr={sr} expected exact silent dry-to-wet gap 1..{wet_nonzero}"
        );
        for i in 1..total {
            assert!(
                (par_single[i] - 0.5 * wet_single[i]).abs() < 1e-6,
                "sr={sr} sample {i}: par={} vs 0.5*wet={}",
                par_single[i],
                0.5 * wet_single[i]
            );
        }
        let (par_wet_nonzero, par_wet_onset_1e6, par_wet_peak_idx, par_wet_peak_val) =
            impulse_metrics(&par_single, 1);
        assert_eq!(par_wet_nonzero, Some(wet_nonzero));
        assert_eq!(par_wet_peak_idx, wet_peak_idx);
        assert!(
            (par_wet_peak_val - 0.5 * wet_peak_val).abs() < 1e-5,
            "sr={sr} parallel wet peak expected 0.5x wet"
        );

        // Short partition invariance also holds for parallel mix=0.5!
        par_node.reset();
        let par_short = run_partitioned_impulse(par_node.as_mut(), sr, total, &[16, 32, 64, 128]);
        assert_eq!(par_single, par_short);

        eprintln!(
            "P16 spectral-smear sr={sr:.0}: reported_latency=0 dry_onset=0(0.5) wet_nonzero={wet_nonzero} wet_onset_1e6={wet_onset_1e6} par_onset_1e6={par_wet_onset_1e6:?} wet_peak_idx={wet_peak_idx} wet_peak_val={wet_peak_val:.6}"
        );
    }
}
