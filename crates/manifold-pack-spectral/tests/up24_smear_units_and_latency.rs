use manifold_node::{
    CustomNode, CustomNodeConfig, CustomNodeFactory, CustomProcessCtx, MAX_CUSTOM_PORTS, SignalKind,
};
use manifold_pack_spectral::pack::spectral_smear_factory;

fn run_impulse(node: &mut dyn CustomNode, sr: f32, total: usize) -> (Vec<f32>, Vec<f32>) {
    let mut in_l = vec![0.0f32; total];
    let mut in_r = vec![0.0f32; total];
    in_l[0] = 1.0;
    in_r[0] = 1.0;
    let mut out_l = vec![0.0f32; total];
    let mut out_r = vec![0.0f32; total];
    let in_sigs = [SignalKind::Audio; MAX_CUSTOM_PORTS];
    let out_sigs = [SignalKind::Audio; MAX_CUSTOM_PORTS];
    let mut extra = Vec::new();
    let mut ctx = CustomProcessCtx::new(
        total,
        sr,
        total,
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
    (out_l, out_r)
}

#[test]
fn spectral_smear_factory_vs_kernel_units_and_mode_impulse_latencies() {
    let sr = 48_000.0;
    let factory = spectral_smear_factory();
    let spec = factory.spec();
    let mut node = factory.prepare(&CustomNodeConfig::new(), sr, 2048).unwrap();

    // 1. Factory vs kernel parameter defaults, min/max clamps, and NaN/Inf rejection.
    for p in &spec.parameters {
        let def = node.parameter_target(p.id).unwrap();
        assert!(
            (def - p.default).abs() <= 1e-5,
            "spectral-smear param {} ({}): factory default {} != kernel {}",
            p.id,
            p.name,
            p.default,
            def
        );
        assert!(!node.set_parameter(p.id, f32::NAN));
        assert!(!node.set_parameter(p.id, f32::INFINITY));
        assert!(node.set_parameter(p.id, p.min - 100.0));
        assert!((node.parameter_target(p.id).unwrap() - p.min).abs() <= 1e-5);
        assert!(node.set_parameter(p.id, p.max + 100.0));
        assert!((node.parameter_target(p.id).unwrap() - p.max).abs() <= 1e-5);
        assert!(node.set_parameter(p.id, p.default));
    }
    assert!(!node.set_parameter(spec.parameters.len() as u32 + 5, 0.0));
    assert_eq!(node.latency_samples(), 0);

    // 2. Dry/bypass mode (smear = 0): exact zero latency at sample 0.
    let (dry_l, _) = run_impulse(node.as_mut(), sr, 2048);
    assert!((dry_l[0] - 1.0).abs() < 1e-6);
    assert!(dry_l[1..].iter().all(|&s| s == 0.0));

    // 3. Micro-loop mode (smear = 1, morph = 0, mix = 0.5): dry onset arrives at sample 0
    //    (0 pipeline delay), while micro-loop capture arms on onset.
    let mut loop_node = factory.prepare(&CustomNodeConfig::new(), sr, 2048).unwrap();
    assert!(loop_node.set_parameter(0, 1.0)); // smear = 1
    assert!(loop_node.set_parameter(1, 0.0)); // morph = micro-loop
    assert!(loop_node.set_parameter(4, 0.5)); // mix = 0.5
    loop_node.reset();
    let (loop_l, _) = run_impulse(loop_node.as_mut(), sr, 2048);
    assert!(
        (loop_l[0] - 0.5).abs() < 1e-5,
        "micro-loop mode dry component must arrive at sample 0 (0.5), got {}",
        loop_l[0]
    );

    // 4. Pure STFT mode (smear = 1, morph = 1, mix = 1, exact settled via reset):
    //    measure exact algorithmic STFT wet delay separately from dry=0.
    let mut stft_node = factory.prepare(&CustomNodeConfig::new(), sr, 2048).unwrap();
    assert!(stft_node.set_parameter(0, 1.0)); // smear = 1
    assert!(stft_node.set_parameter(1, 1.0)); // morph = 1 (pure 512-pt STFT, hop 128)
    assert!(stft_node.set_parameter(4, 1.0)); // mix = 1 (dry == 0.0 exact)
    stft_node.reset();
    let (stft_l, _) = run_impulse(stft_node.as_mut(), sr, 2048);
    let first_nonzero = stft_l
        .iter()
        .position(|s| s.abs() > 1e-6)
        .expect("STFT smear must produce wet impulse response");
    let (peak_idx, peak_val) =
        stft_l
            .iter()
            .enumerate()
            .fold((0usize, 0.0f32), |(bi, bv), (i, &s)| {
                assert!(s.is_finite());
                if s.abs() > bv { (i, s.abs()) } else { (bi, bv) }
            });
    assert!(peak_val > 1e-3);
    assert!(
        first_nonzero >= 512,
        "expected 512-pt STFT wet impulse arrival >= 512 samples, got first_nonzero={first_nonzero} peak_idx={peak_idx}"
    );
    eprintln!(
        "spectral-smear STFT impulse: reported_latency={} dry_at_0={:.6} wet_first_nonzero={} wet_peak_idx={} wet_peak_val={:.6}",
        stft_node.latency_samples(),
        stft_l[0],
        first_nonzero,
        peak_idx,
        peak_val
    );
}
