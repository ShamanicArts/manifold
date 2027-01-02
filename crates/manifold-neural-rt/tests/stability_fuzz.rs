//! Adversarial stability & NaN/Inf/subnormal fuzz test across every architecture,
//! activation function, and the polyphase resampler.
//!
//! Feeds `NaN`, `+Inf`, `-Inf`, `±1e12`, `±1e-40` subnormals, and DC steps followed by clean
//! recovery audio, asserting 100% finite, zero-subnormal, bounded outputs and zero NaN latch.

use manifold_neural_rt::{
    Activation, BlockResampler, DenseLayer, GruLayer, GruModel, LinearFirModel, LstmLayer,
    LstmModel, MlpModel, ModelMetadata, NeuralEffectModel, exp_sigmoid_f32, fast_exp_f32,
    fast_sigmoid_f32, fast_sin_f32, fast_tanh_f32, flush_subnormal_f32, load_json_model,
    nam_fast_tanh_f32, silu_f32,
};
use serde_json::json;

/// Adversarial stream: toxic edge values followed by DC steps and clean recovery sine wave.
fn adversarial_stream() -> Vec<f32> {
    let mut s = vec![
        f32::NAN,
        f32::INFINITY,
        f32::NEG_INFINITY,
        1.0e12,
        -1.0e12,
        1.0e-40,
        -1.0e-40,
        f32::MIN_POSITIVE * 0.5,
        -f32::MIN_POSITIVE * 0.5,
        0.0,
        f32::NAN,
        1.0e12,
        f32::NEG_INFINITY,
    ];
    // +1.0 DC step (64 samples), -1.0 DC step (64 samples)
    s.extend(std::iter::repeat_n(1.0_f32, 64));
    s.extend(std::iter::repeat_n(-1.0_f32, 64));
    // Clean recovery sine wave (256 samples) to verify zero NaN latch!
    for i in 0..256 {
        s.push(0.25 * ((i as f32) * 0.17).sin());
    }
    s
}

fn assert_clean_audio(name: &str, out: &[f32], max_abs_bound: f32) {
    assert!(!out.is_empty());
    for (idx, &y) in out.iter().enumerate() {
        assert!(
            y.is_finite(),
            "{name}: non-finite output {y} at sample {idx}"
        );
        assert!(
            y == 0.0 || y.abs() >= f32::MIN_POSITIVE,
            "{name}: subnormal output {y:e} at sample {idx}"
        );
        assert!(
            y.abs() <= max_abs_bound,
            "{name}: output {y:e} exceeded bound {max_abs_bound:e} at sample {idx}"
        );
    }
    // Check recovery tail (last 128 samples) is finite and well-bounded (zero NaN latch).
    let tail = &out[out.len() - 128..];
    let tail_energy: f32 = tail.iter().map(|v| v * v).sum();
    assert!(
        tail_energy.is_finite(),
        "{name}: non-finite recovery tail energy"
    );
    assert!(
        tail.iter().all(|v| v.abs() < 1.0e4),
        "{name}: recovery tail did not settle after adversarial spike"
    );
}

#[test]
fn test_math_and_activations_adversarial() {
    let inputs = [
        f32::NAN,
        f32::INFINITY,
        f32::NEG_INFINITY,
        1.0e12,
        -1.0e12,
        1.0e38,
        -1.0e38,
        1.0e-40,
        -1.0e-40,
        0.0,
        -0.0,
        1.0,
        -1.0,
    ];

    for &x in &inputs {
        assert!(fast_tanh_f32(x).is_finite());
        assert!(fast_tanh_f32(x).abs() <= 1.0);
        assert!(nam_fast_tanh_f32(x).is_finite());
        assert!(nam_fast_tanh_f32(x).abs() <= 1.05);
        assert!(fast_exp_f32(x).is_finite());
        assert!(fast_sigmoid_f32(x).is_finite());
        assert!((0.0..=1.0).contains(&fast_sigmoid_f32(x)));
        assert!(exp_sigmoid_f32(x).is_finite());
        assert!(fast_sin_f32(x).is_finite());
        assert!(fast_sin_f32(x).abs() <= 1.0001);
        let flushed = flush_subnormal_f32(x);
        if x.is_nan() || x.abs() <= 1.0e-30 {
            assert_eq!(flushed, 0.0);
        }
        if x.is_finite() {
            assert!(silu_f32(x).is_finite());
        } else {
            // NaN and -Inf must map to 0.0 in silu_f32.
            if x.is_nan() || x < 0.0 {
                assert_eq!(silu_f32(x), 0.0);
            }
        }
    }

    let acts = [
        Activation::Identity,
        Activation::Tanh,
        Activation::FastTanh,
        Activation::HardTanh,
        Activation::ReLU,
        Activation::LeakyReLU(0.01),
        Activation::PReLU(vec![0.1, 0.25]),
        Activation::Sigmoid,
        Activation::SiLU,
        Activation::HardSwish,
        Activation::LeakyHardTanh {
            min_val: -1.0,
            max_val: 1.0,
            min_slope: 0.01,
            max_slope: 0.01,
        },
        Activation::Softsign,
        Activation::Siren(30.0),
    ];
    for act in &acts {
        for &x in &inputs {
            if !x.is_finite() {
                // Verify NaN never propagates through any activation.
                if x.is_nan() {
                    assert!(
                        act.apply_scalar(x, 0).is_finite(),
                        "Activation {act:?} propagated NaN"
                    );
                }
            } else {
                let y = act.apply_scalar(x, 0);
                assert!(
                    y.is_finite(),
                    "Activation {act:?} produced non-finite {y} for finite {x:e}"
                );
            }
        }
    }
}

#[test]
fn test_all_architectures_stability_fuzz() {
    let stream = adversarial_stream();

    // 1. WaveNet v0.5 Gated
    {
        // 1 array: in=1, cond=1, ch=4, head=1, k=3, dil=[1, 2], gated => conv_out=8
        // rechannel(4) + 2*(conv(8*4*3+8=104) + mixin(8) + l1x1(4*4+4=20)) + head_rechannel(4+1) + head_scale(1)
        let w = vec![0.12_f32; 4 + 2 * 132 + 5 + 1];
        let doc = json!({
            "version": "0.5.4",
            "architecture": "WaveNet",
            "config": {
                "layers": [{
                    "input_size": 1,
                    "condition_size": 1,
                    "head_size": 1,
                    "channels": 4,
                    "kernel_size": 3,
                    "dilations": [1, 2],
                    "activation": "Fasttanh",
                    "gated": true,
                    "head_bias": true
                }],
                "head": null,
                "head_scale": 0.12
            },
            "weights": w
        });
        let mut model = load_json_model(&serde_json::to_vec(&doc).unwrap()).unwrap();
        let mut out = vec![0.0_f32; stream.len()];
        model.process_block(&stream, &[], &mut out);
        assert_clean_audio("WaveNet v0.5", &out, 1.0e14);
    }

    // 2. WaveNet v0.7 Blended + FiLM + condition_dsp
    {
        let cond_w = vec![0.08_f32; 4 + (4 * 4 * 3 + 4 + 4 + 4 * 4 + 4) + (2 * 4 + 2) + 1];
        let parent_w = vec![0.06_f32; 4 + 2 * (104 + 16 + 20 + 24 + 24) + 5 + 1];
        let doc = json!({
            "version": "0.7.0",
            "architecture": "WaveNet",
            "config": {
                "condition_dsp": {
                    "version": "0.5.4",
                    "architecture": "WaveNet",
                    "config": {
                        "layers": [{
                            "input_size": 1,
                            "condition_size": 1,
                            "head_size": 2,
                            "channels": 4,
                            "kernel_size": 3,
                            "dilations": [1],
                            "activation": "Tanh",
                            "gated": false,
                            "head_bias": true
                        }],
                        "head": null,
                        "head_scale": 0.08
                    },
                    "weights": cond_w
                },
                "layers": [{
                    "input_size": 1,
                    "condition_size": 2,
                    "head_size": 1,
                    "channels": 4,
                    "bottleneck": 4,
                    "kernel_size": 3,
                    "dilations": [1, 2],
                    "activation": "SiLU",
                    "secondary_activation": "Sigmoid",
                    "gating_mode": "blended",
                    "head_bias": true,
                    "conv_pre_film": { "active": true, "shift": true },
                    "activation_post_film": { "active": true, "shift": true }
                }],
                "head": null,
                "head_scale": 0.06
            },
            "weights": parent_w
        });
        let mut model = load_json_model(&serde_json::to_vec(&doc).unwrap()).unwrap();
        let mut out = vec![0.0_f32; stream.len()];
        model.process_block(&stream, &[], &mut out);
        // Note: blended mode mixes (1 - alpha) * pre_act, where pre_act is linear in the 1e12 spike.
        assert_clean_audio("WaveNet v0.7", &out, 1.0e28);
    }

    // 3. LSTM (with residual skip)
    {
        let h = 12;
        let l0 = LstmLayer::new(
            1,
            h,
            &vec![0.15; 4 * h * (1 + h)],
            vec![0.05; 4 * h],
            vec![0.2; h],
            vec![-0.2; h],
        )
        .unwrap();
        let mut model = NeuralEffectModel::Lstm(Box::new(
            LstmModel::new(
                vec![l0],
                &vec![0.1; h],
                vec![0.01],
                true,
                ModelMetadata::default(),
            )
            .unwrap(),
        ));
        let mut out = vec![0.0_f32; stream.len()];
        model.process_block(&stream, &[], &mut out);
        assert_clean_audio("LSTM", &out, 1.1e12);
    }

    // 4. GRU (dual-bias + residual skip)
    {
        let h = 12;
        let l0 = GruLayer::new(
            1,
            h,
            &vec![0.15; 3 * h],
            &vec![0.1; 3 * h * h],
            vec![0.05; 3 * h],
            vec![-0.05; 3 * h],
            vec![0.0; h],
        )
        .unwrap();
        let mut model = NeuralEffectModel::Gru(Box::new(
            GruModel::new(
                vec![l0],
                &vec![0.1; h],
                vec![0.01],
                true,
                ModelMetadata::default(),
            )
            .unwrap(),
        ));
        let mut out = vec![0.0_f32; stream.len()];
        model.process_block(&stream, &[], &mut out);
        assert_clean_audio("GRU", &out, 1.1e12);
    }

    // 5. MLP / SIREN
    {
        let l0 = DenseLayer::new(
            1,
            8,
            &[0.2; 8],
            Some(vec![0.05; 8]),
            Activation::Siren(30.0),
        )
        .unwrap();
        let l1 =
            DenseLayer::new(8, 8, &[0.1; 64], Some(vec![0.0; 8]), Activation::Softsign).unwrap();
        let l2 =
            DenseLayer::new(8, 1, &[0.2; 8], Some(vec![0.0; 1]), Activation::FastTanh).unwrap();
        let mut model = NeuralEffectModel::Mlp(Box::new(
            MlpModel::new(vec![l0, l1, l2], false, 64, ModelMetadata::default()).unwrap(),
        ));
        let mut out = vec![0.0_f32; stream.len()];
        model.process_block(&stream, &[], &mut out);
        assert_clean_audio("MLP/SIREN", &out, 5.0);
    }

    // 6. Linear FIR
    {
        let mut model = NeuralEffectModel::Linear(Box::new(
            LinearFirModel::new(
                1,
                1,
                16,
                &[0.05; 16],
                Some(vec![0.0]),
                64,
                ModelMetadata::default(),
            )
            .unwrap(),
        ));
        let mut out = vec![0.0_f32; stream.len()];
        model.process_block(&stream, &[], &mut out);
        assert_clean_audio("Linear FIR", &out, 1.0e13);
    }

    // 7. BlockResampler
    {
        let mut rs = BlockResampler::new(44_100.0, 48_000.0);
        let mut out = vec![0.0_f32; rs.max_output_frames(stream.len())];
        let n = rs.process(&stream, &mut out);
        assert_clean_audio("BlockResampler", &out[..n], 2.0e12);
    }
}
