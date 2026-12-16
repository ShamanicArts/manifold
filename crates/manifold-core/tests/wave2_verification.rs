use std::sync::Arc;

use manifold_core::events::EventKind;
use manifold_core::graph::{Connection, GraphDescription, NodeKind, NodeSpec};
use manifold_core::voice::VoiceSynth;
use manifold_node::{
    CustomNode, CustomNodeConfig, CustomNodeFactory, CustomNodeSpec, CustomParamSpec,
    CustomPortSpec, CustomProcessCtx, GraphError, NodeRegistry,
};

#[test]
fn green_proof_wave2_liveness_scratch_pool_shrinks_40_node_chain_to_2_buffers() {
    let mut chain = GraphDescription::default();
    chain.nodes.push(NodeSpec {
        id: 1,
        kind: NodeKind::InputRaw,
    });
    for id in 2..=39 {
        chain.nodes.push(NodeSpec {
            id,
            kind: NodeKind::FixedGain { gain: 1.0 },
        });
        chain.connections.push(Connection {
            from: id - 1,
            output_port: 0,
            to: id,
            input_port: 0,
        });
    }
    chain.nodes.push(NodeSpec {
        id: 40,
        kind: NodeKind::Output,
    });
    chain.connections.push(Connection {
        from: 39,
        output_port: 0,
        to: 40,
        input_port: 0,
    });

    let mut pooled = chain.compile(48_000.0, 256).unwrap();
    let mut dedicated = chain.compile_patchable(48_000.0, 256).unwrap();

    eprintln!(
        "[GREEN PROOF] 40-node chain scratch pool: pooled={} buffers vs dedicated={} buffers",
        pooled.scratch_pool_size(),
        dedicated.scratch_pool_size()
    );
    assert_eq!(
        pooled.scratch_pool_size(),
        2,
        "40-node serial chain must reuse only 2 L1-hot scratch buffers"
    );
    assert_eq!(dedicated.scratch_pool_size(), 40);

    let input: Vec<f32> = (0..256).map(|i| (i as f32 * 0.03).sin()).collect();
    let mut pl = vec![0.0f32; 256];
    let mut pr = vec![0.0f32; 256];
    let mut dl = vec![0.0f32; 256];
    let mut dr = vec![0.0f32; 256];
    pooled.process([&input, &input], [&mut pl, &mut pr]);
    dedicated.process([&input, &input], [&mut dl, &mut dr]);
    assert_eq!(
        pl, dl,
        "pooled output must be bit-identical to dedicated buffers"
    );
    assert_eq!(pr, dr);
}

#[test]
fn green_proof_wave2_liveness_diamond_and_cv_feedback_are_bit_identical() {
    // Diamond + parallel branches + CvFeedback: ensures liveness never aliases
    // live fan-out sources or CvFeedback previous-block buffers.
    let mut g = GraphDescription::default();
    g.nodes.push(NodeSpec {
        id: 1,
        kind: NodeKind::InputRaw,
    });
    g.nodes.push(NodeSpec {
        id: 2,
        kind: NodeKind::FixedGain { gain: 0.5 },
    });
    g.nodes.push(NodeSpec {
        id: 3,
        kind: NodeKind::FixedGain { gain: 0.25 },
    });
    g.nodes.push(NodeSpec {
        id: 4,
        kind: NodeKind::Sum2 {
            gain_a: 1.0,
            gain_b: 1.0,
        },
    });
    g.nodes.push(NodeSpec {
        id: 5,
        kind: NodeKind::Lfo {
            waveform: 0,
            rate: 7.0,
        },
    });
    g.nodes.push(NodeSpec {
        id: 6,
        kind: NodeKind::CvFeedback,
    });
    g.nodes.push(NodeSpec {
        id: 7,
        kind: NodeKind::ModulatedGain {
            base: 0.5,
            depth: 0.5,
        },
    });
    g.nodes.push(NodeSpec {
        id: 8,
        kind: NodeKind::Output,
    });
    g.connections.push(Connection {
        from: 1,
        output_port: 0,
        to: 2,
        input_port: 0,
    });
    g.connections.push(Connection {
        from: 1,
        output_port: 0,
        to: 3,
        input_port: 0,
    });
    g.connections.push(Connection {
        from: 2,
        output_port: 0,
        to: 4,
        input_port: 0,
    });
    g.connections.push(Connection {
        from: 3,
        output_port: 0,
        to: 4,
        input_port: 1,
    });
    g.connections.push(Connection {
        from: 5,
        output_port: 0,
        to: 6,
        input_port: 0,
    });
    g.connections.push(Connection {
        from: 4,
        output_port: 0,
        to: 7,
        input_port: 0,
    });
    g.connections.push(Connection {
        from: 6,
        output_port: 0,
        to: 7,
        input_port: 1,
    });
    g.connections.push(Connection {
        from: 7,
        output_port: 0,
        to: 8,
        input_port: 0,
    });

    let mut pooled = g.compile(48_000.0, 128).unwrap();
    let mut dedicated = g.compile_patchable(48_000.0, 128).unwrap();
    assert!(
        pooled.scratch_pool_size() < dedicated.scratch_pool_size(),
        "diamond graph should still reduce scratch pool ({} vs {})",
        pooled.scratch_pool_size(),
        dedicated.scratch_pool_size()
    );

    let input: Vec<f32> = (0..128).map(|i| (i as f32 * 0.11).sin()).collect();
    let mut pl = vec![0.0f32; 128];
    let mut pr = vec![0.0f32; 128];
    let mut dl = vec![0.0f32; 128];
    let mut dr = vec![0.0f32; 128];
    for _ in 0..4 {
        pooled.process([&input, &input], [&mut pl, &mut pr]);
        dedicated.process([&input, &input], [&mut dl, &mut dr]);
        assert_eq!(pl, dl);
        assert_eq!(pr, dr);
    }
}

struct AudioRateGainNode {
    gain: f32,
}
impl CustomNode for AudioRateGainNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let frames = ctx.frames();
        let gain_audio = ctx.input_param_audio(0).map(|s| s.to_vec());
        let Some([in_l, in_r]) = ctx.input_audio(0) else {
            return;
        };
        let mut tmp_l = [0.0f32; 64];
        let mut tmp_r = [0.0f32; 64];
        for i in 0..frames {
            let g = gain_audio.as_ref().map_or(self.gain, |buf| buf[i]);
            tmp_l[i] = in_l[i] * g;
            tmp_r[i] = in_r[i] * g;
        }
        if let Some([out_l, out_r]) = ctx.output_audio(0) {
            out_l[..frames].copy_from_slice(&tmp_l[..frames]);
            out_r[..frames].copy_from_slice(&tmp_r[..frames]);
        }
    }
    fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if id == 0 {
            self.gain = value;
            true
        } else {
            false
        }
    }
    fn parameter_target(&self, id: u32) -> Option<f32> {
        (id == 0).then_some(self.gain)
    }
}

struct AudioRateGainFactory(CustomNodeSpec);
impl CustomNodeFactory for AudioRateGainFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.0
    }
    fn prepare(
        &self,
        _config: &CustomNodeConfig,
        _sr: f32,
        _max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        Ok(Box::new(AudioRateGainNode { gain: 1.0 }))
    }
}

#[test]
fn green_proof_wave2_audio_rate_parameter_modulation_delivers_every_sample() {
    let spec = CustomNodeSpec {
        type_id: "test/audio-rate-gain".into(),
        display_name: "Audio Rate Gain".into(),
        version: "0.1.0".into(),
        inputs: vec![CustomPortSpec::audio("audio")],
        outputs: vec![CustomPortSpec::audio("out")],
        parameters: vec![CustomParamSpec::float(
            0, "gain", "Gain", -2.0, 2.0, 1.0, "",
        )],
    };
    let mut reg = NodeRegistry::new();
    reg.register(AudioRateGainFactory(spec.clone())).unwrap();

    // LFO (rate 200 Hz) modulating param 0 of AudioRateGain on a constant 1.0 input.
    let mut g = GraphDescription::default();
    g.nodes.push(NodeSpec {
        id: 1,
        kind: NodeKind::Constant { value: 1.0 },
    });
    g.nodes.push(NodeSpec {
        id: 2,
        kind: NodeKind::Lfo {
            waveform: 0,
            rate: 200.0,
        },
    });
    g.nodes.push(NodeSpec {
        id: 3,
        kind: NodeKind::Custom {
            spec: Arc::new(spec),
            config: CustomNodeConfig::new(),
        },
    });
    g.nodes.push(NodeSpec {
        id: 4,
        kind: NodeKind::Output,
    });
    g.connections.push(Connection {
        from: 1,
        output_port: 0,
        to: 3,
        input_port: 0,
    });
    g.connections.push(Connection {
        from: 2,
        output_port: 0,
        to: 3,
        input_port: 1,
    });
    g.connections.push(Connection {
        from: 3,
        output_port: 0,
        to: 4,
        input_port: 0,
    });
    let mut plan = g
        .compile_with_registry(48_000.0, 32, false, None, &reg)
        .unwrap();
    let silence = [0.0f32; 32];
    let mut out_l = [0.0f32; 32];
    let mut out_r = [0.0f32; 32];
    plan.process([&silence, &silence], [&mut out_l, &mut out_r]);
    // Every adjacent sample inside the 32-frame span must advance smoothly (not step once per 32 frames!).
    let changing = out_l
        .windows(2)
        .filter(|w| (w[1] - w[0]).abs() > 1e-4)
        .count();
    eprintln!(
        "[GREEN PROOF] Audio-rate param mod inside 32-frame span: {changing}/31 distinct samples"
    );
    assert!(
        changing >= 28,
        "expected per-sample audio-rate modulation inside 32-frame span, got {changing}/31"
    );
}

#[test]
fn green_proof_wave2_batched_soa_voice_synth_matches_scalar_across_all_8_voices() {
    let mut scalar = VoiceSynth::new(48_000.0);
    let mut batched = VoiceSynth::new(48_000.0);

    // Idle voice early-out produces exact zero.
    let mut idle_l = [1.0f32; 64];
    let mut idle_r = [1.0f32; 64];
    batched.process_block(&mut idle_l, &mut idle_r);
    assert!(idle_l.iter().all(|&x| x == 0.0));
    assert!(idle_r.iter().all(|&x| x == 0.0));

    // Trigger 8-voice chord across attack, decay, sustain (4-wide SOA path), and release!
    let notes = [48, 52, 55, 60, 64, 67, 71, 74];
    for &note in &notes {
        let ev = EventKind::NoteOn {
            channel: 0,
            note,
            velocity: 100,
        };
        scalar.event(ev);
        batched.event(ev);
    }

    let mut max_err = 0.0f32;
    let mut bl = [0.0f32; 256];
    let mut br = [0.0f32; 256];
    // Run 40 blocks (~213 ms) covering Attack (10ms) -> Decay (120ms) -> Sustain (4-wide SIMD!)
    for block in 0..40 {
        if block == 30 {
            let off = EventKind::AllNotesOff;
            scalar.event(off);
            batched.event(off);
        }
        batched.process_block(&mut bl, &mut br);
        for i in 0..256 {
            let expected = scalar.process_sample() * std::f32::consts::FRAC_1_SQRT_2;
            max_err = max_err.max((bl[i] - expected).abs());
            assert_eq!(bl[i], br[i]);
        }
    }
    eprintln!("[GREEN PROOF] 8-voice batched SOA VoiceSynth max_err vs scalar: {max_err:.2e}");
    assert!(
        max_err < 1e-5,
        "batched VoiceSynth must match scalar within 1e-5, got {max_err}"
    );
}

#[test]
fn review_fix_feedback_zone_cv_does_not_double_or_clobber_base_param() {
    let mut g = GraphDescription::default();
    g.nodes.push(NodeSpec {
        id: 1,
        kind: NodeKind::InputRaw,
    });
    g.nodes.push(NodeSpec {
        id: 2,
        kind: NodeKind::ControlValue { value: 0.25 },
    });
    g.nodes.push(NodeSpec {
        id: 3,
        kind: NodeKind::FeedbackZone {
            max_delay_samples: 64,
        },
    });
    g.nodes.push(NodeSpec {
        id: 4,
        kind: NodeKind::Output,
    });
    g.connections.push(Connection {
        from: 1,
        output_port: 0,
        to: 3,
        input_port: 0,
    });
    // port 2 on FeedbackZone is `feedback` CV (signal_inputs=1, param 0=delay, param 1=feedback)
    g.connections.push(Connection {
        from: 2,
        output_port: 0,
        to: 3,
        input_port: 2,
    });
    g.connections.push(Connection {
        from: 3,
        output_port: 0,
        to: 4,
        input_port: 0,
    });

    let mut plan = g.compile(48_000.0, 64).unwrap();
    assert!(plan.set_parameter(3, 0, 1.0)); // delay = 1 sample
    assert!(plan.set_parameter(3, 1, 0.5)); // base feedback = 0.5 (+ 0.25 CV = 0.75)

    let mut in_l = [0.0f32; 8];
    let in_r = [0.0f32; 8];
    in_l[0] = 1.0;
    let mut out_l = [0.0f32; 8];
    let mut out_r = [0.0f32; 8];
    plan.process([&in_l, &in_r], [&mut out_l, &mut out_r]);

    // y[0] = 1.0, y[1] = 0.75 * 1.0 = 0.75 (NOT 0.50 from clobbered 0.25+0.25!)
    assert!(
        (out_l[1] - 0.75).abs() < 0.02,
        "expected feedback 0.5 + 0.25 CV = 0.75 at sample 1, got {}",
        out_l[1]
    );
}

#[test]
fn review_fix_voice_synth_mpe_pressure_and_brightness_affect_audio() {
    let mut base = VoiceSynth::new(48_000.0);
    let mut expressed = VoiceSynth::new(48_000.0);
    let on = EventKind::NoteOn {
        channel: 1,
        note: 60,
        velocity: 100,
    };
    base.event(on);
    expressed.event(on);
    expressed.event(EventKind::PolyPressure {
        channel: 1,
        note: 60,
        pressure: 127,
    });
    expressed.event(EventKind::NoteExpression {
        channel: 1,
        note: 60,
        expression_id: manifold_node::events::note_expression::BRIGHTNESS,
        value: 0.8,
    });

    let mut bl = [0.0f32; 512];
    let mut br = [0.0f32; 512];
    let mut el = [0.0f32; 512];
    let mut er = [0.0f32; 512];
    base.process_block(&mut bl, &mut br);
    expressed.process_block(&mut el, &mut er);

    let rms_base: f32 = (bl.iter().map(|x| x * x).sum::<f32>() / 512.0).sqrt();
    let rms_expr: f32 = (el.iter().map(|x| x * x).sum::<f32>() / 512.0).sqrt();
    assert!(
        rms_expr > rms_base * 1.2,
        "MPE pressure + brightness must audibly modulate VoiceSynth: base={rms_base}, expr={rms_expr}"
    );
}

#[test]
fn review_fix_midi_channel_split_broadcasts_wildcard_note_expression() {
    let mut split = manifold_core::midi_channel_split::MidiChannelSplit::new(3);
    let mut out = manifold_core::midi_split::SplitEvents::new();
    let expr = EventKind::NoteExpression {
        channel: 255,
        note: 255,
        expression_id: manifold_node::events::note_expression::TUNING,
        value: 0.5,
    };
    split.handle(expr, &mut out);
    assert_eq!(out.port(0), &[expr]);
    assert_eq!(out.port(1), &[expr]);
}

#[test]
fn review_fix_constant_cv_and_stateless_fx_report_zero_tail_not_infinite() {
    let mut g = GraphDescription::default();
    g.nodes.push(NodeSpec {
        id: 1,
        kind: NodeKind::InputRaw,
    });
    g.nodes.push(NodeSpec {
        id: 2,
        kind: NodeKind::ControlValue { value: 0.5 },
    });
    g.nodes.push(NodeSpec {
        id: 3,
        kind: NodeKind::Gain { gain: 1.0 },
    });
    g.nodes.push(NodeSpec {
        id: 4,
        kind: NodeKind::Output,
    });
    g.connections.push(Connection {
        from: 1,
        output_port: 0,
        to: 3,
        input_port: 0,
    });
    g.connections.push(Connection {
        from: 2,
        output_port: 0,
        to: 3,
        input_port: 1,
    });
    g.connections.push(Connection {
        from: 3,
        output_port: 0,
        to: 4,
        input_port: 0,
    });

    let plan = g.compile(48_000.0, 64).unwrap();
    assert_eq!(plan.tail_samples(), Some(0));
}

#[test]
fn pass3_feedback_bus_exact_delay_and_block_size_invariance() {
    let build = |max_frames: usize| {
        let mut g = GraphDescription::default();
        g.nodes.push(NodeSpec {
            id: 1,
            kind: NodeKind::InputRaw,
        });
        g.nodes.push(NodeSpec {
            id: 2,
            kind: NodeKind::FeedbackReturn {
                bus_id: 0,
                max_delay_ms: 500.0,
            },
        });
        g.nodes.push(NodeSpec {
            id: 3,
            kind: NodeKind::Sum2 {
                gain_a: 1.0,
                gain_b: 1.0,
            },
        });
        g.nodes.push(NodeSpec {
            id: 4,
            kind: NodeKind::FeedbackSend {
                bus_id: 0,
                max_delay_ms: 500.0,
            },
        });
        g.nodes.push(NodeSpec {
            id: 5,
            kind: NodeKind::Output,
        });
        g.connections.push(Connection {
            from: 1,
            output_port: 0,
            to: 3,
            input_port: 0,
        });
        g.connections.push(Connection {
            from: 2,
            output_port: 0,
            to: 3,
            input_port: 1,
        });
        g.connections.push(Connection {
            from: 3,
            output_port: 0,
            to: 4,
            input_port: 0,
        });
        g.connections.push(Connection {
            from: 4,
            output_port: 0,
            to: 5,
            input_port: 0,
        });
        let mut plan = g.compile(48_000.0, max_frames).unwrap();
        // Exact 1.0 ms = 48.0 samples delay, feedback gain = 0.5
        assert!(plan.set_parameter(2, 0, 1.0));
        assert!(plan.set_parameter(4, 0, 0.5));
        plan.reset_processing();
        plan
    };

    let render = |block: usize| -> Vec<f32> {
        let mut plan = build(block.max(64));
        let total = 2048;
        let mut input = vec![0.0f32; total];
        input[0] = 1.0;
        let silence = vec![0.0f32; total];
        let mut out_l = vec![0.0f32; total];
        let mut out_r = vec![0.0f32; total];
        let mut pos = 0;
        while pos < total {
            let n = (total - pos).min(block);
            plan.process(
                [&input[pos..pos + n], &silence[pos..pos + n]],
                [&mut out_l[pos..pos + n], &mut out_r[pos..pos + n]],
            );
            pos += n;
        }
        out_l
    };

    let ref_32 = render(32);
    // Impulse at 0, first echo at EXACT sample 48 (~0.5), second echo at EXACT sample 96 (~0.25)!
    assert!((ref_32[0] - 1.0).abs() < 1e-6);
    assert!(
        (ref_32[48] - 0.5).abs() < 1e-2,
        "expected first echo at exact sample 48 = ~0.5, got {}",
        ref_32[48]
    );
    assert!(
        (ref_32[96] - 0.25).abs() < 2e-2,
        "expected second echo at exact sample 96 = ~0.25, got {}",
        ref_32[96]
    );
    // Must be bit-identical across DAW buffer sizes 32, 64, 128, 256, 512, 1024!
    for &block in &[64usize, 128, 256, 512, 1024] {
        let got = render(block);
        let max_err = ref_32
            .iter()
            .zip(&got)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0f32, f32::max);
        assert_eq!(
            max_err, 0.0,
            "FeedbackSend/Return must be bit-identical at block size {block}, max_err={max_err}"
        );
    }

    // Independent L/R delay times + full ping-pong cross=1.0 + dcBlock=0:
    // Left impulse at t=0 -> send (dcBlock=0, gain=0.8) -> return (L=1.0ms=48, R=2.0ms=96, cross=1.0):
    // First bounce from L channel crosses into R output at sample 48!
    let mut plan = build(128);
    assert!(plan.set_parameter(2, 0, 1.0)); // delayMs (L) = 48 samples
    assert!(plan.set_parameter(2, 2, 2.0)); // delayRightMs (R) = 96 samples
    assert!(plan.set_parameter(2, 3, 1.0)); // full ping-pong cross
    assert!(plan.set_parameter(4, 0, 0.8)); // send gain
    assert!(plan.set_parameter(4, 3, 0.0)); // dcBlock off
    plan.reset_processing();

    let total = 512;
    let mut in_l = vec![0.0f32; total];
    let in_r = vec![0.0f32; total];
    in_l[0] = 1.0;
    let mut out_l = vec![0.0f32; total];
    let mut out_r = vec![0.0f32; total];
    for pos in (0..total).step_by(128) {
        plan.process(
            [&in_l[pos..pos + 128], &in_r[pos..pos + 128]],
            [&mut out_l[pos..pos + 128], &mut out_r[pos..pos + 128]],
        );
    }
    // Sample 48: L->R cross hits RIGHT output (~0.8), LEFT output stays silent (~0.0)
    assert!(
        (out_r[48] - 0.8).abs() < 1e-4 && out_l[48].abs() < 1e-4,
        "ping-pong bounce 1 should land on R at sample 48: L={}, R={}",
        out_l[48],
        out_r[48]
    );
    // Sample 48 + 96 = 144: R->L cross hits LEFT output (~0.64), RIGHT output stays silent (~0.0)
    assert!(
        (out_l[144] - 0.64).abs() < 1e-3 && out_r[144].abs() < 1e-4,
        "ping-pong bounce 2 should land on L at sample 144 (48+96): L={}, R={}",
        out_l[144],
        out_r[144]
    );
}
