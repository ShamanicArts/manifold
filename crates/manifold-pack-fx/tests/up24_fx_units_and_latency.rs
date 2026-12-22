use manifold_node::{
    CustomNode, CustomNodeConfig, CustomNodeFactory, CustomProcessCtx, MAX_CUSTOM_PORTS, SignalKind,
};
use manifold_pack_fx::pack::{multiband_dynamics_factory, shimmer_factory, wavefolder_factory};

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

fn peak_index(buf: &[f32]) -> (usize, f32) {
    let mut best_i = 0usize;
    let mut best_v = 0.0f32;
    for (i, &s) in buf.iter().enumerate() {
        assert!(s.is_finite(), "non-finite impulse sample at {i}");
        if s.abs() > best_v {
            best_v = s.abs();
            best_i = i;
        }
    }
    (best_i, best_v)
}

fn assert_factory_matches_kernel(factory: &dyn CustomNodeFactory, sr: f32) {
    let spec = factory.spec();
    let mut node = factory.prepare(&CustomNodeConfig::new(), sr, 512).unwrap();
    for p in &spec.parameters {
        let def = node
            .parameter_target(p.id)
            .unwrap_or_else(|| panic!("{}: missing default target for id {}", spec.type_id, p.id));
        assert!(
            (def - p.default).abs() <= 1e-5,
            "{} param {} ({}): factory default {} != kernel default {}",
            spec.type_id,
            p.id,
            p.name,
            p.default,
            def
        );

        assert!(
            !node.set_parameter(p.id, f32::NAN),
            "{} param {}: NaN must be rejected",
            spec.type_id,
            p.id
        );
        assert!(
            !node.set_parameter(p.id, f32::INFINITY),
            "{} param {}: +Inf must be rejected",
            spec.type_id,
            p.id
        );

        assert!(node.set_parameter(p.id, p.min - 100.0));
        let clamped_lo = node.parameter_target(p.id).unwrap();
        assert!(
            (clamped_lo - p.min).abs() <= 1e-5,
            "{} param {} ({}): factory min {} != kernel clamped min {}",
            spec.type_id,
            p.id,
            p.name,
            p.min,
            clamped_lo
        );

        assert!(node.set_parameter(p.id, p.max + 100.0));
        let clamped_hi = node.parameter_target(p.id).unwrap();
        assert!(
            (clamped_hi - p.max).abs() <= 1e-5,
            "{} param {} ({}): factory max {} != kernel clamped max {}",
            spec.type_id,
            p.id,
            p.name,
            p.max,
            clamped_hi
        );

        assert!(node.set_parameter(p.id, p.default));
    }
    assert!(
        !node.set_parameter(spec.parameters.len() as u32 + 10, 0.0),
        "{}: out-of-range param id must be rejected",
        spec.type_id
    );
}

#[test]
fn wavefolder_shimmer_multiband_factory_vs_kernel_units_and_impulse_latency() {
    let sr = 48_000.0;

    // 1. Factory vs kernel parameter defaults, min/max clamps, and NaN/Inf rejection.
    let wf_factory = wavefolder_factory();
    let shimmer_f = shimmer_factory();
    let mb_factory = multiband_dynamics_factory();
    assert_factory_matches_kernel(&wf_factory, sr);
    assert_factory_matches_kernel(&shimmer_f, sr);
    assert_factory_matches_kernel(&mb_factory, sr);

    // 2. Wavefolder impulse latency across 1x, 2x (default), 4x, 8x — BOTH dry (mix=0)
    //    and wet (mix=1) MUST align with reported latency_samples().
    let expected_os_lat = [
        (1.0f64, 0usize),
        (2.0, manifold_node::Oversampler2x::new().latency_samples()),
        (4.0, manifold_node::Oversampler4x::new().latency_samples()),
        (8.0, manifold_node::Oversampler8x::new().latency_samples()),
    ];
    for (cfg_os, expected_lat) in expected_os_lat {
        let cfg = CustomNodeConfig::new().with("oversample", cfg_os);
        let mut dry_node = wf_factory.prepare(&cfg, sr, 512).unwrap();
        let reported = dry_node.latency_samples();
        assert_eq!(
            reported, expected_lat,
            "wavefolder {cfg_os}x reported latency mismatch"
        );
        assert!(dry_node.set_parameter(4, 0.0)); // mix = 0.0 (dry)
        dry_node.reset(); // snap smoother to target so sample 0 is settled dry
        let (dl, _) = run_impulse(dry_node.as_mut(), sr, 512);
        let (dry_peak_idx, dry_peak_val) = peak_index(&dl);
        assert!(
            dry_peak_val > 0.9,
            "wavefolder {cfg_os}x dry impulse weak: {dry_peak_val} at {dry_peak_idx}"
        );
        assert_eq!(
            dry_peak_idx, reported,
            "wavefolder {cfg_os}x dry (mix=0) impulse peak at {dry_peak_idx}, reported latency {reported}"
        );

        let mut wet_node = wf_factory.prepare(&cfg, sr, 512).unwrap();
        assert!(wet_node.set_parameter(1, 1.0)); // folds = 1.0 (clean linear fold)
        assert!(wet_node.set_parameter(4, 1.0)); // mix = 1.0 (wet)
        wet_node.reset(); // snap smoother to target
        let (wl, _) = run_impulse(wet_node.as_mut(), sr, 512);
        let (wet_peak_idx, wet_peak_val) = peak_index(&wl);
        assert!(wet_peak_val > 0.2, "wavefolder {cfg_os}x wet impulse weak");
        // Post-fold 14 kHz TPT damper shifts wet peak by at most +1 sample relative to linear-phase FIR peak.
        assert!(
            wet_peak_idx >= reported && wet_peak_idx <= reported + 1,
            "wavefolder {cfg_os}x wet impulse peak at {wet_peak_idx}, expected {reported}..={}",
            reported + 1
        );
        eprintln!(
            "wavefolder {cfg_os}x: reported={reported} dry_peak_idx={dry_peak_idx} ({dry_peak_val:.4}) wet_peak_idx={wet_peak_idx} ({wet_peak_val:.4})"
        );
    }

    // 3. Shimmer: reported latency = 0, dry impulse arrives at sample 0, tail_samples = 8s.
    let mut shimmer = shimmer_f
        .prepare(&CustomNodeConfig::new(), sr, 2048)
        .unwrap();
    assert_eq!(shimmer.latency_samples(), 0);
    assert_eq!(shimmer.tail_samples(), Some((sr * 8.0) as u32));
    assert!(shimmer.set_parameter(3, 0.0)); // dry
    shimmer.reset();
    let (sl_dry, _) = run_impulse(shimmer.as_mut(), sr, 512);
    assert_eq!(peak_index(&sl_dry).0, 0);
    assert!((sl_dry[0] - 1.0).abs() < 1e-6);

    let mut shimmer_wet = shimmer_f
        .prepare(&CustomNodeConfig::new(), sr, 4096)
        .unwrap();
    assert!(shimmer_wet.set_parameter(3, 1.0)); // 100% wet
    shimmer_wet.reset();
    let (sl_wet, _) = run_impulse(shimmer_wet.as_mut(), sr, 4096);
    let first_shimmer = sl_wet
        .iter()
        .position(|s| s.abs() > 1e-6)
        .expect("shimmer wet impulse");
    let (shimmer_peak_i, shimmer_peak_v) = peak_index(&sl_wet);
    assert!(shimmer_peak_v > 1e-3);
    eprintln!(
        "shimmer: reported=0 dry_peak=0 wet_first_nonzero={first_shimmer} wet_peak_idx={shimmer_peak_i} ({shimmer_peak_v:.4})"
    );

    // 4. Multiband Dynamics: reported latency = 0; dry mix=0 exact sample 0; neutral LR4
    //    wet (ratio=1, upDepth=0, gains=0 dB, mix=1) impulse peaks at sample 0 with 0 dB passband.
    let mut mb_dry = mb_factory
        .prepare(&CustomNodeConfig::new(), sr, 512)
        .unwrap();
    assert_eq!(mb_dry.latency_samples(), 0);
    assert!(mb_dry.set_parameter(10, 0.0));
    let (mbl_dry, _) = run_impulse(mb_dry.as_mut(), sr, 512);
    assert_eq!(peak_index(&mbl_dry).0, 0);
    assert!((mbl_dry[0] - 1.0).abs() < 1e-6);

    let mut mb_wet = mb_factory
        .prepare(&CustomNodeConfig::new(), sr, 512)
        .unwrap();
    assert!(mb_wet.set_parameter(3, 1.0)); // downRatio = 1.0
    assert!(mb_wet.set_parameter(4, 0.0)); // upDepth = 0.0
    assert!(mb_wet.set_parameter(10, 1.0)); // mix = 1.0
    let (mbl_wet, _) = run_impulse(mb_wet.as_mut(), sr, 512);
    let (mb_peak_idx, mb_peak_val) = peak_index(&mbl_wet);
    assert_eq!(mb_peak_idx, 0);
    assert!(mb_peak_val > 0.5 && mb_peak_val <= 1.01);
    eprintln!(
        "multiband-dynamics: reported=0 dry_peak=0 neutral_lr4_peak_idx={mb_peak_idx} ({mb_peak_val:.4})"
    );
}
