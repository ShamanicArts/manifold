//! Behavioral verification for Batches A–F composable primitive seams:
//! external clocking/reset/select on compose sequencers, unified 12-bit scale
//! masks and bypass across scale/chord primitives, external grain/stutter
//! triggers, core modulator trigger outputs & waveforms, physical model
//! exciter/CV inputs, and modulation FX / DAW timeline external CV seams.

use manifold_core::events::EventKind;
use manifold_native::AudioBlock;
use manifold_native::author::GraphWorkspace;
use manifold_native::project::NativeProject;

const SR: f32 = 48_000.0;

fn run_graph(ws: &GraphWorkspace, blocks: usize, frames: usize) -> (Vec<f32>, Vec<f32>) {
    let bytes = ws.to_project_json().unwrap();
    let project = NativeProject::parse(&bytes).unwrap();
    let mut prepared = project.prepare(SR, frames).unwrap();
    let mut out_l = Vec::with_capacity(blocks * frames);
    let mut out_r = Vec::with_capacity(blocks * frames);
    let mut bl = vec![0.0f32; frames];
    let mut br = vec![0.0f32; frames];
    for _ in 0..blocks {
        prepared
            .process(AudioBlock {
                main: None,
                sidechain: None,
                output: [&mut bl, &mut br],
                events: &[],
            })
            .unwrap();
        out_l.extend_from_slice(&bl);
        out_r.extend_from_slice(&br);
    }
    (out_l, out_r)
}

#[test]
fn batch_a_euclidean_clocks_turing_and_exposes_phase_and_step() {
    let mut ws = GraphWorkspace::new();
    ws.add(10, "euclidean-seq").unwrap();
    ws.add(11, "turing-machine").unwrap();
    ws.add(12, "voice-synth").unwrap();
    // Euclidean runs internal 1/16 clock at 180 BPM; its gate clocks Turing Machine externally!
    ws.set_parameter(10, 1, 8.0).unwrap(); // steps = 8
    ws.set_parameter(10, 2, 8.0).unwrap(); // pulses = 8 (every step hits)
    ws.set_parameter(10, 11, 180.0).unwrap(); // tempo = 180 BPM
    ws.set_parameter(11, 11, 2.0).unwrap(); // clockSource = External
    // Custom 12-bit scaleMask on Turing Machine: C-E-G major triad (bits 0, 4, 7 = 0b0000_1001_0001 = 145)
    ws.set_parameter(11, 12, 145.0).unwrap();

    ws.connect(10, "gate", 11, "trigger").unwrap();
    ws.connect(11, "midi", 12, "midi").unwrap();
    ws.connect(12, "out", 3, "in").unwrap();

    let (l, _) = run_graph(&ws, 32, 256);
    let peak = l.iter().fold(0.0f32, |acc, &v| acc.max(v.abs()));
    assert!(
        peak > 0.05,
        "externally clocked Turing Machine must drive audible synth notes, got peak={peak}"
    );

    // When external clockSource=2 and trigger is NOT wired, Turing Machine must stay silent.
    let mut ws_silent = GraphWorkspace::new();
    ws_silent.add(11, "turing-machine").unwrap();
    ws_silent.add(12, "voice-synth").unwrap();
    ws_silent.set_parameter(11, 11, 2.0).unwrap();
    ws_silent.connect(11, "midi", 12, "midi").unwrap();
    ws_silent.connect(12, "out", 3, "in").unwrap();
    let (sl, _) = run_graph(&ws_silent, 32, 256);
    let silent_peak = sl.iter().fold(0.0f32, |acc, &v| acc.max(v.abs()));
    assert!(
        silent_peak < 1e-6,
        "External clockSource with no trigger must not self-clock, got peak={silent_peak}"
    );
}

#[test]
fn batch_b_unified_scale_mask_and_bypass_across_midi_and_cv_quantizers() {
    // 1. midi-scale-quantizer: custom 12-bit mask {C, F#} = (1<<0)|(1<<6) = 65, plus clean bypass.
    let mut mq = manifold_core::midi_scale_quantizer::MidiScaleQuantizer::new(0.0, 1.0, 1.0);
    let mut out = [EventKind::AllNotesOff; 16];
    assert!(mq.set_parameter(3, 65.0, &mut out).is_some()); // scaleMask = {0, 6}
    let n = mq.handle(
        EventKind::NoteOn {
            channel: 0,
            note: 65, // F4 -> snaps to F#4 (66)
            velocity: 100,
        },
        &mut out,
    );
    assert_eq!(n, 1);
    assert_eq!(
        out[0],
        EventKind::NoteOn {
            channel: 0,
            note: 66,
            velocity: 100
        }
    );
    // Bypass disables quantization and remaps held note back to 65 cleanly.
    let remap_n = mq.set_parameter(4, 0.0, &mut out).unwrap();
    assert_eq!(remap_n, 2);
    assert_eq!(
        out[1],
        EventKind::NoteOn {
            channel: 0,
            note: 65,
            velocity: 100
        }
    );

    // 2. cv-quantizer: same 12-bit mask 65 + triggered sample-and-quantize + changed pulse.
    let mut cq = manifold_pack_synth::cv_quantizer::CvQuantizer::new(
        manifold_pack_synth::cv_quantizer::DEFAULTS,
    );
    assert!(cq.set_parameter(3, 65.0));
    let inp = [65.0f32, 61.0, 61.0, 65.0];
    let trig = [1.0f32, 0.0, 1.0, 0.0];
    let mut qout = [0.0f32; 4];
    let mut changed = [0.0f32; 4];
    cq.process_block_ext(Some(&inp), Some(&trig), &mut qout, Some(&mut changed));
    assert_eq!(qout, [66.0, 66.0, 60.0, 60.0]);
    assert_eq!(changed, [1.0, 0.0, 1.0, 0.0]);

    // 3. chord-engine: custom intervals command + bypass passthrough.
    let mut ce = manifold_pack_compose::chord_engine::ChordEngine::with_sample_rate(SR);
    assert!(ce.apply_command(
        manifold_pack_compose::chord_engine::CMD_SET_CUSTOM_INTERVALS,
        &[0.0, 7.0, 14.0]
    ));
    ce.send_event(EventKind::NoteOn {
        channel: 0,
        note: 60,
        velocity: 100,
    });
    let mut buf = [(0usize, EventKind::AllNotesOff); 16];
    let count = ce.drain_midi_output(&mut buf);
    assert_eq!(count, 3);
    assert!(ce.set_parameter(manifold_pack_compose::chord_engine::PARAM_ENABLED, 0.0));
    let off_count = ce.drain_midi_output(&mut buf);
    assert_eq!(off_count, 3);
    ce.send_event(EventKind::NoteOn {
        channel: 0,
        note: 64,
        velocity: 90,
    });
    assert_eq!(ce.drain_midi_output(&mut buf), 1);
    assert_eq!(
        buf[0].1,
        EventKind::NoteOn {
            channel: 0,
            note: 64,
            velocity: 90
        }
    );
}

#[test]
fn batch_c_granulator_and_stutter_respond_to_external_triggers() {
    // Granulator in External triggerMode (2): zero grains without trigger, spawns on rising edge.
    let mut g = manifold_pack_spectral::granulator::Granulator::new(
        SR,
        256,
        manifold_pack_spectral::granulator::DEFAULTS,
    );
    assert!(g.set_parameter(11, 2.0)); // triggerMode = External
    let dry = vec![0.5f32; 256];
    let mut ol = vec![0.0f32; 256];
    let mut or = vec![0.0f32; 256];
    let mut act = vec![0.0f32; 256];
    g.process_planar_with_trigger([&dry, &dry], None, [&mut ol, &mut or], Some(&mut act));
    assert_eq!(g.active_grain_count(), 0);

    let mut trig = vec![0.0f32; 256];
    trig[16] = 1.0;
    g.process_planar_with_trigger(
        [&dry, &dry],
        Some(&trig),
        [&mut ol, &mut or],
        Some(&mut act),
    );
    assert!(g.active_grain_count() >= 1);
    assert!(act[32] > 0.0);

    // Stutter in External triggerMode (2): dry until gate goes high.
    let mut st = manifold_pack_fx::stutter::Stutter::new(
        SR,
        256,
        [0.0625, 1.0, 0.0, 0.0, 0.0, 0.0, 120.0, 1.0],
    );
    assert!(st.set_parameter(9, 2.0)); // External
    let sig: Vec<f32> = (0..256).map(|i| (i as f32 * 0.1).sin()).collect();
    let gate_low = vec![0.0f32; 256];
    let gate_high = vec![1.0f32; 256];
    st.process_planar_with_cv([&sig, &sig], None, Some(&gate_low), [&mut ol, &mut or]);
    assert!((ol[200] - sig[200]).abs() < 1e-4);
    st.process_planar_with_cv([&sig, &sig], None, Some(&gate_high), [&mut ol, &mut or]);
    let diff = ol
        .iter()
        .zip(&sig)
        .map(|(a, b)| (a - b).abs())
        .fold(0.0f32, f32::max);
    assert!(
        diff > 0.05,
        "external stutter gate must activate stutter repeats"
    );
}

#[test]
fn batch_d_core_modulator_waveforms_phase_and_envelope_triggers() {
    let mut lfo = manifold_core::lfo::Lfo::new(1000.0, 3, 10.0); // SawUp at 10 Hz
    assert!(lfo.set_parameter(6, 0.25)); // phaseOffset = 0.25
    let (v0, p0) = lfo.process_sample_with_phase();
    assert!((p0 - 0.25).abs() < 1e-5);
    assert!((v0 - (-0.5)).abs() < 1e-5);

    let mut env = manifold_core::ad_envelope::AdEnvelope::new(1000.0);
    assert!(env.set_parameter(0, 0.01)); // 10 samples attack
    assert!(env.set_parameter(1, 0.02)); // 20 samples decay
    let mut eoa_count = 0;
    let mut eoc_count = 0;
    for i in 0..60 {
        let (_, eoa, eoc) = env.step_with_triggers(if i == 0 { 1.0 } else { 0.0 });
        if eoa > 0.5 {
            eoa_count += 1;
        }
        if eoc > 0.5 {
            eoc_count += 1;
        }
    }
    assert_eq!(eoa_count, 1);
    assert_eq!(eoc_count, 1);
}

#[test]
fn batch_e_physical_models_and_chaos_accept_external_exciter_and_cv() {
    // Membrane drum excited purely by external audio (no MIDI).
    let mut drum = manifold_pack_synth::membrane_drum::MembraneDrum::new(SR);
    let mut exc = vec![0.0f32; 256];
    exc[0] = 1.0;
    let mut ol = vec![0.0f32; 256];
    let mut or = vec![0.0f32; 256];
    drum.process_planar_ext(Some([&exc, &exc]), None, None, [&mut ol, &mut or]);
    let peak = ol.iter().fold(0.0f32, |a, &b| a.max(b.abs()));
    assert!(
        peak > 0.05,
        "external exciter must ring membrane drum, got {peak}"
    );

    // Bowed string driven purely by CV gate + pitchHz (no MIDI).
    let mut bow = manifold_pack_synth::bowed_string::BowedString::new(SR);
    let gate = vec![1.0f32; 512];
    let pitch = vec![330.0f32; 512];
    let mut bl = vec![0.0f32; 512];
    let mut br = vec![0.0f32; 512];
    for _ in 0..16 {
        bow.process_planar_ext(None, Some(&gate), Some(&pitch), None, [&mut bl, &mut br]);
    }
    let bow_peak = bl.iter().fold(0.0f32, |a, &b| a.max(b.abs()));
    assert!(
        bow_peak > 0.02,
        "CV gate + pitchHz must bow string, got {bow_peak}"
    );

    // Chaos osc sync resets state deterministically.
    let mut c1 = manifold_pack_synth::chaos_osc::ChaosOsc::new(SR);
    let mut c2 = manifold_pack_synth::chaos_osc::ChaosOsc::new(SR);
    let mut a1 = vec![0.0f32; 64];
    let mut a2 = vec![0.0f32; 64];
    let mut b1 = vec![0.0f32; 64];
    let mut b2 = vec![0.0f32; 64];
    c1.process_planar([&mut a1, &mut a2], None);
    let mut sync = vec![0.0f32; 64];
    sync[0] = 1.0;
    c1.process_planar_ext(Some(&sync), None, [&mut a1, &mut a2], None);
    c2.process_planar([&mut b1, &mut b2], None);
    assert!(
        (a1[32] - b1[32]).abs() < 1e-5,
        "sync trigger must reset ChaosOsc deterministically"
    );
}

#[test]
fn batch_f_daw_timeline_phase_scrub_and_fx_external_mod_cv() {
    // Automation lane scrubbed via external phase CV (0..1 -> preset 1 linear/S-curve rise).
    let mut lane = manifold_pack_daw::automation_lane::AutomationLane::new(SR);
    assert!(lane.set_parameter(manifold_pack_daw::automation_lane::PARAM_PRESET, 1.0));
    assert!(lane.set_parameter(manifold_pack_daw::automation_lane::PARAM_SMOOTH_MS, 0.0));
    let phase = [0.0f32, 0.5, 0.99, 0.0];
    let mut out = [0.0f32; 4];
    lane.process_control_ext(
        manifold_node::TransportSpan::inactive(),
        Some(&phase),
        None,
        &mut out,
    );
    assert!(out[0] < 0.05 && out[1] > 0.4 && out[2] > 0.95 && out[3] < 0.05);

    // Phaser driven by external modCv differs between -1.0 and +1.0 sweep positions.
    let mut ph_lo = manifold_pack_fx::phaser::Phaser::new(SR, manifold_pack_fx::phaser::defaults());
    let mut ph_hi = manifold_pack_fx::phaser::Phaser::new(SR, manifold_pack_fx::phaser::defaults());
    let sig: Vec<f32> = (0..256).map(|i| (i as f32 * 0.15).sin()).collect();
    let cv_lo = vec![-1.0f32; 256];
    let cv_hi = vec![1.0f32; 256];
    let (mut l1, mut r1, mut l2, mut r2) = (
        vec![0.0f32; 256],
        vec![0.0f32; 256],
        vec![0.0f32; 256],
        vec![0.0f32; 256],
    );
    ph_lo.process_planar_with_cv([&sig, &sig], Some(&cv_lo), [&mut l1, &mut r1]);
    ph_hi.process_planar_with_cv([&sig, &sig], Some(&cv_hi), [&mut l2, &mut r2]);
    let delta = l1
        .iter()
        .zip(&l2)
        .map(|(a, b)| (a - b).abs())
        .fold(0.0f32, f32::max);
    assert!(
        delta > 0.05,
        "external modCv must sweep Phaser notches, got delta={delta}"
    );
}
