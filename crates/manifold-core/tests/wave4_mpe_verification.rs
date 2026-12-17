use manifold_core::events::{EventKind, note_expression};
use manifold_core::voice::VoiceSynth;
use manifold_core::voice_allocator::VoiceAllocator;

fn dft_magnitude(samples: &[f32], freq_hz: f64, sr: f64) -> f64 {
    let mut re = 0.0f64;
    let mut im = 0.0f64;
    let n = samples.len();
    for (k, &s) in samples.iter().enumerate() {
        let w = 0.5 * (1.0 - (2.0 * std::f64::consts::PI * k as f64 / n as f64).cos());
        let ang = 2.0 * std::f64::consts::PI * freq_hz * k as f64 / sr;
        re += f64::from(s) * w * ang.cos();
        im -= f64::from(s) * w * ang.sin();
    }
    (re * re + im * im).sqrt()
}

#[test]
fn green_proof_wave4_per_note_expression_bends_and_mutes_held_notes_independently() {
    let sr = 48_000.0;
    let mut synth = VoiceSynth::new(sr);
    synth.set_parameter(0, 0.0); // Sine
    synth.set_parameter(1, 0.001); // Instant attack
    synth.set_parameter(3, 1.0); // Full sustain
    synth.set_parameter(5, 1.0); // Unity level

    // Hold C4 (60, 261.63 Hz) and E4 (64, 329.63 Hz) on the SAME channel 0.
    synth.event(EventKind::NoteOn {
        channel: 0,
        note: 60,
        velocity: 127,
    });
    synth.event(EventKind::NoteOn {
        channel: 0,
        note: 64,
        velocity: 127,
    });
    // Bend ONLY note 60 up +7 semitones (to G4 = 392.00 Hz) and mute ONLY note 64.
    synth.event(EventKind::NoteExpression {
        channel: 0,
        note: 60,
        expression_id: note_expression::TUNING,
        value: 7.0,
    });
    synth.event(EventKind::NoteExpression {
        channel: 0,
        note: 64,
        expression_id: note_expression::VOLUME,
        value: 0.0,
    });

    // Warm past attack, then capture 4096 samples via batched 4-wide SOA process_block.
    let mut warm_l = [0.0f32; 512];
    let mut warm_r = [0.0f32; 512];
    synth.process_block(&mut warm_l, &mut warm_r);
    let mut buf_l = vec![0.0f32; 4096];
    let mut buf_r = vec![0.0f32; 4096];
    synth.process_block(&mut buf_l, &mut buf_r);

    let mag_c4 = dft_magnitude(&buf_l, 261.6256, f64::from(sr));
    let mag_e4 = dft_magnitude(&buf_l, 329.6276, f64::from(sr));
    let mag_g4 = dft_magnitude(&buf_l, 391.9954, f64::from(sr));
    eprintln!(
        "[GREEN PROOF] Per-note expr DFT mags: C4={mag_c4:.1}, E4={mag_e4:.1}, G4(bent)={mag_g4:.1}"
    );
    assert!(
        mag_g4 > 300.0 && mag_g4 > mag_c4 * 50.0 && mag_g4 > mag_e4 * 50.0,
        "note 60 must sound purely at G4 (392 Hz) while note 64 is muted"
    );
}

#[test]
fn green_proof_wave4_voice_allocator_tracks_per_note_tuning_and_mpe_member_channels() {
    let mut alloc = VoiceAllocator::new(4);
    alloc.set_parameter(0, 12.0); // 12-semitone MPE bend range

    // Same channel: per-note expression bends lane 0 only.
    alloc.event(EventKind::NoteOn {
        channel: 0,
        note: 60,
        velocity: 100,
    });
    alloc.event(EventKind::NoteOn {
        channel: 0,
        note: 64,
        velocity: 100,
    });
    alloc.event(EventKind::NoteExpression {
        channel: 0,
        note: 60,
        expression_id: note_expression::TUNING,
        value: 7.0,
    });
    let lane0 = alloc.outputs(0);
    let lane1 = alloc.outputs(1);
    assert!(
        (lane0[2] - 391.9954).abs() < 0.1,
        "lane 0 bent to G4: {}",
        lane0[2]
    );
    assert!(
        (lane1[2] - 329.6276).abs() < 0.1,
        "lane 1 untouched at E4: {}",
        lane1[2]
    );

    // MPE member channels: ch 1 bends up +12 semitones, ch 2 stays at A4 (440 Hz).
    alloc.event(EventKind::NoteOn {
        channel: 1,
        note: 69,
        velocity: 100,
    });
    alloc.event(EventKind::NoteOn {
        channel: 2,
        note: 69,
        velocity: 100,
    });
    alloc.event(EventKind::PitchBend {
        channel: 1,
        value: 16383,
    });
    let mpe_bent = alloc.outputs(2);
    let mpe_flat = alloc.outputs(3);
    assert!(
        (mpe_bent[2] - 880.0).abs() < 1.0,
        "MPE ch1 bent to A5: {}",
        mpe_bent[2]
    );
    assert!(
        (mpe_flat[2] - 440.0).abs() < 0.1,
        "MPE ch2 untouched at A4: {}",
        mpe_flat[2]
    );
}
