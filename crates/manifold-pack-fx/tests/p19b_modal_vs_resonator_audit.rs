//! P19b: Audit of `manifold/modal-bank` vs `manifold/resonator` for:
//! 1. Independent pitched MIDI voice support (measured supported behavior: BOTH are audio-only FX).
//! 2. Canonical partial & decay behavior + visualization data visibility.
//! 3. Stable note release (natural decay, damping/gain choke, mid-ring retuning, reset).
//!
//! Pure characterization — zero DSP or API changes.

use manifold_node::{
    CustomNode, CustomNodeConfig, CustomNodeFactory, CustomProcessCtx, EventKind, MAX_CUSTOM_PORTS,
    SignalKind, resource,
};
use manifold_pack_fx::modal_bank::{self, CUSTOM_GEOMETRY_INDEX, ModalBank};
use manifold_pack_fx::pack::{modal_bank_factory, resonator_factory};
use manifold_pack_fx::resonator::{self, Resonator};

const SR: f32 = 48_000.0;

fn run_custom(
    node: &mut dyn CustomNode,
    in_l: &[f32],
    in_r: &[f32],
    block: usize,
) -> (Vec<f32>, Vec<f32>) {
    let total = in_l.len();
    let mut out_l = vec![0.0f32; total];
    let mut out_r = vec![0.0f32; total];
    let in_sigs = [SignalKind::Audio; MAX_CUSTOM_PORTS];
    let out_sigs = [SignalKind::Audio; MAX_CUSTOM_PORTS];
    let mut extra = Vec::new();
    let mut pos = 0usize;
    while pos < total {
        let len = block.min(total - pos);
        let mut bl = vec![0.0f32; len];
        let mut br = vec![0.0f32; len];
        let mut ctx = CustomProcessCtx::new(
            len,
            SR,
            len,
            1,
            in_sigs,
            [&in_l[pos..pos + len]; MAX_CUSTOM_PORTS],
            [&in_r[pos..pos + len]; MAX_CUSTOM_PORTS],
            1,
            out_sigs,
            &mut bl,
            &mut br,
            &mut extra,
        );
        node.process(&mut ctx);
        out_l[pos..pos + len].copy_from_slice(&bl);
        out_r[pos..pos + len].copy_from_slice(&br);
        pos += len;
    }
    (out_l, out_r)
}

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

#[test]
fn neither_modal_bank_nor_resonator_has_native_midi_voice_support() {
    let mb_factory = modal_bank_factory();
    let res_factory = resonator_factory();

    // Spec audit: both declare strictly 1 Audio input and 1 Audio output (ZERO Midi ports).
    for (name, spec) in [
        ("modal-bank", mb_factory.spec()),
        ("resonator", res_factory.spec()),
    ] {
        assert_eq!(spec.inputs.len(), 1, "{name} has 1 input");
        assert_eq!(
            spec.inputs[0].signal,
            SignalKind::Audio,
            "{name} input is Audio"
        );
        assert!(
            spec.inputs.iter().all(|p| p.signal != SignalKind::Midi),
            "{name} has NO native MIDI input port"
        );
        assert_eq!(spec.outputs.len(), 1);
        assert_eq!(spec.outputs[0].signal, SignalKind::Audio);
    }

    // Behavioral proof: sending MIDI NoteOn/NoteOff to either node with silent audio input
    // produces exact 0.0 output (default `CustomNode::send_event` is a no-op) and meter(0) is None.
    let zeros = vec![0.0f32; 1024];
    for mut node in [
        mb_factory
            .prepare(&CustomNodeConfig::new(), SR, 256)
            .unwrap(),
        res_factory
            .prepare(&CustomNodeConfig::new(), SR, 256)
            .unwrap(),
    ] {
        node.send_event(EventKind::NoteOn {
            note: 69,
            velocity: 100,
            channel: 0,
        });
        let (l, r) = run_custom(node.as_mut(), &zeros, &zeros, 128);
        assert!(l.iter().all(|&s| s == 0.0) && r.iter().all(|&s| s == 0.0));
        assert_eq!(
            node.meter(0),
            None,
            "no built-in meter/partial telemetry exposed"
        );
        node.send_event(EventKind::NoteOff {
            note: 69,
            channel: 0,
        });
    }
}

#[test]
fn modal_bank_canonical_partial_series_decay_and_custom_table_verification() {
    // 1. Verify custom MODAL_TABLE via CustomNode::receive_resource(slot=0, MODAL_TABLE):
    //    3 modes: (1.0, 1.0, 1.0), (2.5, 0.5, 0.8), (4.0, 0.25, 0.6) at f0 = 200 Hz, dampingSec = 1.0 s.
    let mut node = modal_bank_factory()
        .prepare(&CustomNodeConfig::new(), SR, 256)
        .unwrap();
    assert!(node.set_parameter(0, CUSTOM_GEOMETRY_INDEX as f32)); // Custom geometry
    assert!(node.set_parameter(1, 200.0)); // freqHz
    assert!(node.set_parameter(2, 0.0)); // structure = 0 (unwarped ratios)
    assert!(node.set_parameter(3, 1.0)); // brightness = 1.0 (zero HF decay tilt)
    assert!(node.set_parameter(4, 1.0)); // dampingSec = 1.0 s
    assert!(node.set_parameter(5, 0.17)); // strike position avoiding low-mode nodes
    assert!(node.set_parameter(6, 0.0)); // mono so L sees all modes
    assert!(node.set_parameter(7, 1.0)); // pure wet
    assert!(node.receive_resource(
        0,
        resource::MODAL_TABLE,
        &[],
        &[1.0, 1.0, 1.0, 2.5, 0.5, 0.8, 4.0, 0.25, 0.6],
    ));
    node.reset();

    // Excite with 1-sample unit impulse and render 1.0 s (48,000 samples).
    let mut imp = vec![0.0f32; 48_000];
    imp[0] = 1.0;
    let (out_l, _) = run_custom(node.as_mut(), &imp, &imp, 128);

    // Early window (0..8192): all 3 partials ring strongly above off-mode floor (350 Hz).
    let m1_early = dft_mag(&out_l[..8192], SR, 200.0);
    let m2_early = dft_mag(&out_l[..8192], SR, 500.0);
    let m3_early = dft_mag(&out_l[..8192], SR, 800.0);
    let off_early = dft_mag(&out_l[..8192], SR, 350.0);
    assert!(m1_early > off_early * 15.0);
    assert!(m2_early > off_early * 10.0);
    assert!(m3_early > off_early * 8.0);

    // Late window (24_000..32_192, +0.5 s later):
    // Mode 1 (RT60 = 1.0 s) decays by -30 dB (~0.0316x);
    // Mode 2 (RT60 = 0.5 s) decays by -60 dB (~0.001x);
    // Mode 3 (RT60 = 0.25 s) decays by -120 dB (~1e-6x).
    let m1_late = dft_mag(&out_l[24_000..32_192], SR, 200.0);
    let m2_late = dft_mag(&out_l[24_000..32_192], SR, 500.0);
    let m3_late = dft_mag(&out_l[24_000..32_192], SR, 800.0);
    let r1 = m1_late / m1_early;
    let r2 = m2_late / m2_early;
    let r3 = m3_late / m3_early;
    eprintln!(
        "P19b ModalBank custom +0.5s decay ratios: m1(RT60=1.0s)={r1:.5} m2(RT60=0.5s)={r2:.5} m3(RT60=0.25s)={r3:.6}"
    );
    assert!(
        r1 > r2 * 5.0 && r2 > r3 * 5.0,
        "mode decay rates must follow per-mode RT60 ordering"
    );

    // 2. Compare Resonator single-mode analytical decay: at f0=200 Hz, Q=100,
    //    tau = Q / (pi * f0) = 0.15915 s -> after 0.5 s amplitude ratio = exp(-0.5 / tau) = 0.0432.
    let mut res = Resonator::new(SR, [1.0, 200.0, 100.0]);
    let mut rl = vec![0.0f32; 48_000];
    let mut rr = vec![0.0f32; 48_000];
    for start in (0..48_000).step_by(128) {
        let end = (start + 128).min(48_000);
        res.process_planar(
            [&imp[start..end], &imp[start..end]],
            [&mut rl[start..end], &mut rr[start..end]],
        );
    }
    let res_early = dft_mag(&rl[..8192], SR, 200.0);
    let res_late = dft_mag(&rl[24_000..32_192], SR, 200.0);
    let res_harm2 = dft_mag(&rl[..8192], SR, 400.0);
    let res_ratio = res_late / res_early;
    let expected_res_ratio = (-0.5_f32 / (100.0 / (std::f32::consts::PI * 200.0))).exp();
    eprintln!(
        "P19b Resonator(200Hz, Q=100) +0.5s decay ratio={res_ratio:.5} (theory={expected_res_ratio:.5}), 2nd_harm/fund={:.5}",
        res_harm2 / res_early
    );
    assert!((res_ratio - expected_res_ratio).abs() < 0.015);
    assert!(
        res_harm2 / res_early < 0.02,
        "Resonator is strictly single-mode (no overtone series)"
    );
}

#[test]
fn stable_release_damping_choke_and_mid_ring_retuning_comparison() {
    // Compare host-driven note release (damping/gain choke) and mid-ring pitch retune on both.
    let mut imp = vec![0.0f32; 24_000]; // 0.5 s
    imp[0] = 1.0;

    // 1. ModalBank: long ring (dampingSec = 8.0 s) excited at 220 Hz, then choked to 0.05 s at 0.1 s.
    let mut mb_p = modal_bank::DEFAULTS;
    mb_p[1] = 220.0;
    mb_p[4] = 8.0; // long sustain
    mb_p[6] = 0.0;
    mb_p[7] = 1.0;
    let mut mb = ModalBank::new(SR, mb_p);
    let mut mb_out = vec![0.0f32; 24_000];
    let mut mb_r = vec![0.0f32; 24_000];
    for start in (0..24_000).step_by(128) {
        if start == 4864 {
            assert!(mb.set_parameter(4, 0.05)); // host-driven release choke
        }
        let end = (start + 128).min(24_000);
        mb.process_planar(
            [&imp[start..end], &imp[start..end]],
            [&mut mb_out[start..end], &mut mb_r[start..end]],
        );
    }
    assert!(mb_out.iter().all(|s| s.is_finite() && s.abs() < 1.5));
    let mb_pre_choke = mb_out[4000..4864]
        .iter()
        .fold(0.0f32, |m, s| m.max(s.abs()));
    let mb_choke_step = (mb_out[4864] - mb_out[4863]).abs();
    let mb_tail = mb_out[14_400..].iter().fold(0.0f32, |m, s| m.max(s.abs()));
    eprintln!(
        "P19b ModalBank choke (8s->0.05s): pre={mb_pre_choke:.4} step={mb_choke_step:.5} +200ms_tail={mb_tail:.6}"
    );
    assert!(mb_pre_choke > 0.01 && mb_choke_step < 0.05 && mb_tail < 1e-3);

    // 2. Resonator: high-Q ring (Q = 300 at 220 Hz) excited by a 40 ms 220 Hz burst
    //    (constant-peak `out_scale = gain / Q` yields ~1e-4 on a 1-sample impulse, vs >0.1 on burst),
    //    then choked via Q=300->1.0 + gain=1->0 at 0.1 s.
    let mut burst = vec![0.0f32; 24_000];
    for (i, slot) in burst.iter_mut().enumerate().take(1920) {
        *slot = (std::f32::consts::TAU * 220.0 * i as f32 / SR).sin();
    }
    let mut res = Resonator::new(SR, [1.0, 220.0, 300.0]);
    let mut res_out = vec![0.0f32; 24_000];
    let mut res_r = vec![0.0f32; 24_000];
    for start in (0..24_000).step_by(128) {
        if start == 4864 {
            assert!(res.set_parameter(2, 1.0));
            assert!(res.set_parameter(0, 0.0));
        }
        let end = (start + 128).min(24_000);
        res.process_planar(
            [&burst[start..end], &burst[start..end]],
            [&mut res_out[start..end], &mut res_r[start..end]],
        );
    }
    assert!(res_out.iter().all(|s| s.is_finite() && s.abs() < 1.5));
    let res_pre = res_out[4000..4864]
        .iter()
        .fold(0.0f32, |m, s| m.max(s.abs()));
    let res_step = (res_out[4864] - res_out[4863]).abs();
    let res_tail = res_out[5120..].iter().fold(0.0f32, |m, s| m.max(s.abs()));
    eprintln!(
        "P19b Resonator choke (Q300->1, gain 1->0): pre={res_pre:.5} step={res_step:.5} post_block_tail={res_tail:.6}"
    );
    assert!(res_pre > 0.05 && res_step < 0.05 && res_tail == 0.0);

    // 3. Documented block-size dependency on Resonator pitch retune:
    //    `Resonator` linearly ramps parameters across a single block (`step = (target - cur) / frames`),
    //    so a 64-sample block finishes retuning in 64 samples while a 512-sample block takes 512!
    let mut r_short = Resonator::new(SR, [1.0, 220.0, 50.0]);
    let mut r_long = Resonator::new(SR, [1.0, 220.0, 50.0]);
    let mut s_l = vec![0.0f32; 512];
    let mut s_r = vec![0.0f32; 512];
    let mut l_l = vec![0.0f32; 512];
    let mut l_r = vec![0.0f32; 512];
    let mut ping = vec![0.0f32; 512];
    ping[0] = 1.0;
    assert!(r_short.set_parameter(1, 880.0));
    assert!(r_long.set_parameter(1, 880.0));
    for start in (0..512).step_by(64) {
        r_short.process_planar(
            [&ping[start..start + 64], &ping[start..start + 64]],
            [&mut s_l[start..start + 64], &mut s_r[start..start + 64]],
        );
    }
    r_long.process_planar([&ping, &ping], [&mut l_l, &mut l_r]);
    let block_dep_diff = s_l
        .iter()
        .zip(&l_l)
        .map(|(a, b)| (a - b).abs())
        .fold(0.0f32, f32::max);
    eprintln!(
        "P19b Resonator pitch-step block-size dependence (64 vs 512): max_diff={block_dep_diff:.5}"
    );
    assert!(
        block_dep_diff > 1e-3,
        "documented contract: Resonator parameter ramp duration equals caller block size"
    );

    // 4. Verify `resonator::DEFAULTS` sanity and ModalBank mid-ring pitch retune stability.
    assert_eq!(resonator::DEFAULTS, [1.0, 1000.0, 10.0]);
    let mut mb_retune = ModalBank::new(SR, mb_p);
    let mut rt_l = vec![0.0f32; 8192];
    let mut rt_r = vec![0.0f32; 8192];
    for start in (0..8192).step_by(128) {
        if start == 2048 {
            assert!(mb_retune.set_parameter(1, 440.0));
        }
        let end = (start + 128).min(8192);
        mb_retune.process_planar(
            [&imp[start..end], &imp[start..end]],
            [&mut rt_l[start..end], &mut rt_r[start..end]],
        );
    }
    assert!(rt_l.iter().all(|s| s.is_finite() && s.abs() < 1.5));
}
