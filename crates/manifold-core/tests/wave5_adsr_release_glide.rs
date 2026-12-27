use manifold_core::envelope::AdsrEnvelope;

#[test]
fn wave5_adsr_release_param_change_mid_release_has_no_step_jump() {
    let sr = 48_000.0_f32;
    let mut env = AdsrEnvelope::new(sr);
    assert!(env.set_parameter(0, 0.005)); // 5 ms attack
    assert!(env.set_parameter(1, 0.005)); // 5 ms decay
    assert!(env.set_parameter(2, 0.8)); // 0.8 sustain
    assert!(env.set_parameter(3, 0.1)); // 100 ms release
    env.set_gate(true);

    // Run 20 ms to settle on sustain = 0.8
    for _ in 0..960 {
        env.process_sample();
    }
    assert!((env.level() - 0.8).abs() < 0.02);

    // Release for 50 ms -> level should be ~0.4
    env.set_gate(false);
    for _ in 0..2400 {
        env.process_sample();
    }
    let before = env.level();
    assert!(
        before > 0.3 && before < 0.5,
        "expected mid-release ~0.4, got {before}"
    );

    // Change release time drastically from 0.1 s to 2.0 s mid-release.
    assert!(env.set_parameter(3, 2.0));
    let mut prev = before;
    let mut max_step = 0.0_f32;
    let mut max_upward = 0.0_f32;
    for _ in 0..4800 {
        let v = env.process_sample();
        max_step = max_step.max((v - prev).abs());
        max_upward = max_upward.max(v - prev);
        prev = v;
    }
    assert!(
        max_upward <= 1e-5,
        "ADSR release parameter increase jumped envelope UPWARD mid-release (max_upward={max_upward:.5})"
    );
    assert!(
        max_step < 0.01,
        "ADSR release parameter change caused audible step jump (max_step={max_step:.5})"
    );
}
