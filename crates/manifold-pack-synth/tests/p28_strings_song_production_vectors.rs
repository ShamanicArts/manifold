//! P28a-c: Song-production verification vectors for `manifold/plucked-string` (`PluckedString`).
//!
//! Covers:
//! - P28a: Playback/print block-partition parity for timed `Pluck -> Bow` pressure transition,
//!   zero-pressure (`<= 0.001`) release, and rearticulation (`gate` / `trigger` / `pluck`).
//! - P28b: Pitch-wheel and velocity response bounds across octaves and sample rates
//!   (`44.1 / 48 / 96 / 192 kHz`), explicitly distinguishing node port/parameter semantics
//!   from host MIDI-to-parameter obligations (`PluckedString` has no native MIDI input port).
//! - P28c: Offline tail termination criteria (`quiet_samples == DELAY_SIZE = 8192` with
//!   pre-level `waveguide_peak <= 1e-7`) and measured single-voice + 4-voice overlapping
//!   synthetic-MIDI phrase peak/headroom.
//!
//! Pure upstream test evidence: zero DSP/ABI changes, zero audition/listening claims.

use manifold_node::{CustomNodeFactory, SignalKind};
use manifold_pack_synth::pack::plucked_string_factory;
use manifold_pack_synth::plucked_string::{DELAY_SIZE, MAX_DELAY_SAMPLES, PluckedString};

#[derive(Clone, Copy)]
enum StringAction {
    SetParam { id: u32, value: f32 },
    Pluck { velocity: f32 },
}

fn midi_note_and_wheel_to_hz(note: u8, wheel_14bit: u16, bend_range_semitones: f64) -> f32 {
    let norm = ((wheel_14bit.min(16_383) as f64) - 8192.0) / 8192.0;
    let semitones = (note as f64) - 69.0 + norm * bend_range_semitones;
    (440.0 * 2.0_f64.powf(semitones / 12.0)) as f32
}

fn midi_vel_to_pluck(vel_u7: u8) -> f32 {
    0.05 + (vel_u7.min(127) as f32 / 127.0) * 1.45
}

fn block_rms_stereo(left: &[f32], right: &[f32]) -> f32 {
    let n = left.len().min(right.len());
    if n == 0 {
        return 0.0;
    }
    let energy: f64 = left[..n]
        .iter()
        .zip(&right[..n])
        .map(|(&l, &r)| (l as f64) * (l as f64) + (r as f64) * (r as f64))
        .sum();
    (energy / (2.0 * n as f64)).sqrt() as f32
}

fn block_peak_stereo(left: &[f32], right: &[f32]) -> f32 {
    left.iter()
        .chain(right.iter())
        .fold(0.0_f32, |acc, &s| acc.max(s.abs()))
}

fn estimate_fundamental_hz_autocorr(signal: &[f32], sr: f32, expected_hz: f32) -> f32 {
    let expected_lag = (sr / expected_hz).round() as usize;
    let min_lag = (expected_lag as f32 * 0.72).floor().max(4.0) as usize;
    let max_lag = (expected_lag as f32 * 1.35)
        .ceil()
        .min((signal.len() / 2) as f32) as usize;
    let window = (signal.len() - max_lag).min(2048);
    let mut best_lag = min_lag;
    let mut best_score = f64::NEG_INFINITY;
    for lag in min_lag..=max_lag {
        let mut dot = 0.0_f64;
        for i in 0..window {
            dot += (signal[i] as f64) * (signal[i + lag] as f64);
        }
        if dot > best_score {
            best_score = dot;
            best_lag = lag;
        }
    }
    sr / best_lag as f32
}

fn render_scheduled_gesture(
    sr: f32,
    total_frames: usize,
    actions: &[(usize, StringAction)],
    gate_pulse_range: Option<(usize, usize, f32)>,
    block_sizes: &[usize],
) -> (Vec<f32>, Vec<f32>) {
    let mut string = PluckedString::new(sr, [220.0, 2.0, 0.72, 0.22, 0.12, 0.0, 0.35, 0.85, 0.0]);
    let mut out_l = vec![0.0_f32; total_frames];
    let mut out_r = vec![0.0_f32; total_frames];
    let mut gate_buf = vec![0.0_f32; total_frames];
    if let Some((start, end, val)) = gate_pulse_range {
        for sample in &mut gate_buf[start.min(total_frames)..end.min(total_frames)] {
            *sample = val;
        }
    }

    let mut action_idx = 0usize;
    let mut cursor = 0usize;
    let mut block_idx = 0usize;
    while cursor < total_frames {
        while action_idx < actions.len() && actions[action_idx].0 == cursor {
            match actions[action_idx].1 {
                StringAction::SetParam { id, value } => {
                    assert!(string.set_parameter(id, value));
                }
                StringAction::Pluck { velocity } => string.pluck(velocity),
            }
            action_idx += 1;
        }
        let next_action = actions
            .get(action_idx)
            .map(|(frame, _)| *frame)
            .unwrap_or(total_frames);
        let nominal = block_sizes[block_idx % block_sizes.len()];
        block_idx += 1;
        let end = (cursor + nominal).min(next_action).min(total_frames);
        let gate_slice = &gate_buf[cursor..end];
        string.process_planar(
            None,
            Some(gate_slice),
            [&mut out_l[cursor..end], &mut out_r[cursor..end]],
        );
        cursor = end;
    }
    (out_l, out_r)
}

#[test]
fn p28a_pluck_to_bow_transition_release_rearticulation_and_partition_parity() {
    const SR: f32 = 48_000.0;
    const TOTAL: usize = 72_000; // 1.5 s

    // Timed song-production gesture:
    // 1. 0..12_000: Pluck A3 (220 Hz) with zero bow pressure.
    // 2. 12_000..36_000: Timed ramp into sustained bowing (0.0 -> 0.45 in 8 steps).
    // 3. 36_000..48_000: Release to sub-threshold (0.0005) then exact zero pressure (0.0).
    // 4. 48_000..60_000: Rearticulate E4 (329.62756 Hz) via control gate rising edge.
    // 5. 60_000..72_000: Rearticulate A4 (440.0 Hz) via discrete trigger param 8 rising edge.
    let mut actions = vec![(0, StringAction::Pluck { velocity: 0.9 })];
    for step in 1..=8 {
        actions.push((
            12_000 + (step - 1) * 512,
            StringAction::SetParam {
                id: 5,
                value: 0.45 * (step as f32 / 8.0),
            },
        ));
    }
    actions.push((
        36_000,
        StringAction::SetParam {
            id: 5,
            value: 0.0005, // <= 0.001 passive threshold
        },
    ));
    actions.push((38_400, StringAction::SetParam { id: 5, value: 0.0 }));
    actions.push((
        48_000,
        StringAction::SetParam {
            id: 0,
            value: 329.62756,
        },
    ));
    actions.push((
        60_000,
        StringAction::SetParam {
            id: 0,
            value: 440.0,
        },
    ));
    actions.push((60_000, StringAction::SetParam { id: 8, value: 1.0 }));
    actions.push((60_128, StringAction::SetParam { id: 8, value: 0.0 }));

    let gate_pulse = Some((48_000, 48_256, 0.85));

    // Offline event-aligned single-chunk print vs live fixed and jittered playback partitions.
    let (print_l, print_r) = render_scheduled_gesture(SR, TOTAL, &actions, gate_pulse, &[TOTAL]);
    for partition in [
        &[64][..],
        &[128][..],
        &[256][..],
        &[13, 37, 64, 19, 128, 7, 95][..],
    ] {
        let (live_l, live_r) = render_scheduled_gesture(SR, TOTAL, &actions, gate_pulse, partition);
        for i in 0..TOTAL {
            assert_eq!(
                print_l[i].to_bits(),
                live_l[i].to_bits(),
                "L playback/print bit mismatch at frame {i} for partition {partition:?}"
            );
            assert_eq!(
                print_r[i].to_bits(),
                live_r[i].to_bits(),
                "R playback/print bit mismatch at frame {i} for partition {partition:?}"
            );
        }
    }

    assert!(
        print_l.iter().chain(&print_r).all(|s| s.is_finite()),
        "all rendered samples must remain finite"
    );

    let pluck_attack_rms = block_rms_stereo(&print_l[0..2400], &print_r[0..2400]);
    let pre_bow_tail_rms = block_rms_stereo(&print_l[9600..12_000], &print_r[9600..12_000]);
    let bow_sustain_rms = block_rms_stereo(&print_l[24_000..36_000], &print_r[24_000..36_000]);
    let release_late_rms = block_rms_stereo(&print_l[44_000..48_000], &print_r[44_000..48_000]);
    let gate_reartic_rms = block_rms_stereo(&print_l[48_000..50_400], &print_r[48_000..50_400]);
    let trig_reartic_rms = block_rms_stereo(&print_l[60_000..62_400], &print_r[60_000..62_400]);

    assert!(
        pluck_attack_rms > 0.05 && pre_bow_tail_rms < pluck_attack_rms,
        "pluck must excite and decay passively before bow engage (attack={pluck_attack_rms}, pre_bow={pre_bow_tail_rms})"
    );
    assert!(
        bow_sustain_rms > pre_bow_tail_rms * 1.15,
        "timed bow engage must inject sustained energy (bow={bow_sustain_rms}, pre_bow={pre_bow_tail_rms})"
    );
    assert!(
        release_late_rms < bow_sustain_rms * 0.85,
        "dropping bowPressure <= 0.001 / 0.0 must release back into passive decay (bow={bow_sustain_rms}, release={release_late_rms})"
    );
    assert!(
        gate_reartic_rms > release_late_rms * 1.1,
        "rising control gate rearticulation must inject fresh attack energy (gate={gate_reartic_rms}, release={release_late_rms})"
    );
    assert!(
        trig_reartic_rms > 0.05,
        "discrete trigger param 8 rising edge must rearticulate cleanly (trig={trig_reartic_rms})"
    );

    // Zero-pressure transition guard: ensure dropping bowPressure to 0.0005 / 0.0 never causes a click spike.
    let bow_peak = block_peak_stereo(&print_l[24_000..36_000], &print_r[24_000..36_000]);
    let release_seam_peak = block_peak_stereo(&print_l[36_000..38_600], &print_r[36_000..38_600]);
    assert!(
        release_seam_peak <= bow_peak * 1.15,
        "bow release seam should stay smoothly bounded (bow_peak={bow_peak}, seam_peak={release_seam_peak})"
    );
}

#[test]
fn p28b_pitch_wheel_and_velocity_bounds_across_octaves_and_rates() {
    // 1. Node vs host boundary contract: `manifold/plucked-string` has NO native MIDI input port.
    //    Pitch wheel and MIDI velocity mapping are explicit host adapter obligations driving
    //    `freqHz` (param 0), `gate` (control input 1), `trigger` (param 8), or `pluck(vel)`.
    let factory = plucked_string_factory();
    let spec = factory.spec();
    assert_eq!(spec.type_id, "manifold/plucked-string");
    assert_eq!(spec.inputs.len(), 2);
    assert_eq!(spec.inputs[0].signal, SignalKind::Audio);
    assert_eq!(spec.inputs[1].signal, SignalKind::Control);
    assert!(
        !spec.inputs.iter().any(|p| p.signal == SignalKind::Midi),
        "PluckedString is audio+control only; MIDI pitch-wheel/velocity translation belongs in the host"
    );

    // 2. Sample-rate fundamental range & pitch-wheel octave sweep across 44.1 / 48 / 96 / 192 kHz.
    let rates = [44_100.0_f32, 48_000.0, 96_000.0, 192_000.0];
    for sr in rates {
        let (min_hz, max_hz) = PluckedString::supported_freq_range_hz(sr);
        let expected_min = ((sr as f64) / (MAX_DELAY_SAMPLES as f64)).clamp(20.0, 8000.0) as f32;
        assert!(
            (min_hz - expected_min).abs() < 1e-4,
            "unexpected min_hz at sr={sr}: got {min_hz}, expected {expected_min}"
        );
        assert_eq!(max_hz, 8000.0);

        // Parameter clamping & non-finite rejection on param 0 (freqHz).
        let mut s = PluckedString::new(sr, [220.0, 1.5, 0.8, 0.25, 0.0, 0.0, 0.0, 0.9, 0.0]);
        assert!(!s.set_parameter(0, f32::NAN));
        assert!(!s.set_parameter(0, f32::INFINITY));
        assert_eq!(s.target_parameter(0), Some(220.0));
        assert!(s.set_parameter(0, 5.0));
        assert_eq!(s.target_parameter(0), Some(20.0));
        assert!(s.set_parameter(0, 20_000.0));
        assert_eq!(s.target_parameter(0), Some(8000.0));

        // Octave + +/-2-semitone pitch-wheel sweep (C1=24 .. C7=96).
        for note in [24u8, 36, 48, 60, 72, 84, 96] {
            for wheel in [0u16, 8192, 16_383] {
                let target_hz = midi_note_and_wheel_to_hz(note, wheel, 2.0);
                let mut voice =
                    PluckedString::new(sr, [target_hz, 1.8, 0.85, 0.25, 0.0, 0.0, 0.0, 0.9, 0.0]);
                voice.pluck(midi_vel_to_pluck(100));
                let len = (sr as usize / 8).max(4096);
                let mut l = vec![0.0_f32; len];
                let mut r = vec![0.0_f32; len];
                voice.process_planar(None, None, [&mut l, &mut r]);
                let peak = block_peak_stereo(&l, &r);
                assert!(
                    l.iter().chain(&r).all(|x| x.is_finite()) && peak > 0.02 && peak <= 2.0,
                    "unstable output at sr={sr}, note={note}, wheel={wheel}, hz={target_hz}: peak={peak}"
                );
            }
        }

        // Verify pitch-wheel bend accuracy on A3 (220 Hz) bent -2 st (196 Hz), 0 st (220 Hz), +2 st (246.94 Hz).
        for (wheel, expected_hz) in [
            (0u16, 195.9977_f32),
            (8192u16, 220.0_f32),
            (16_383u16, 246.9417_f32),
        ] {
            let hz = midi_note_and_wheel_to_hz(57, wheel, 2.0);
            let mut voice = PluckedString::new(sr, [hz, 2.5, 0.95, 0.25, 0.0, 0.0, 0.0, 0.9, 0.0]);
            voice.pluck(1.0);
            let len = (sr as usize / 4).max(8192);
            let mut l = vec![0.0_f32; len];
            let mut r = vec![0.0_f32; len];
            voice.process_planar(None, None, [&mut l, &mut r]);
            let measured = estimate_fundamental_hz_autocorr(&l[len / 4..], sr, expected_hz);
            let rel_err = ((measured - expected_hz) / expected_hz).abs();
            assert!(
                rel_err < 0.02,
                "pitch wheel tracking error at sr={sr}, wheel={wheel}: expected={expected_hz}Hz, measured={measured}Hz (rel_err={rel_err})"
            );
        }
    }

    // 3. Velocity bounds: direct `pluck(vel)` clamps to [0.05, 1.5]; control `gate` triggers on
    //    rising edge `> 0.5` with velocity clamped to `[0.25, 1.0]`.
    let render_pluck_vel = |vel: f32| -> (Vec<f32>, f32) {
        let mut s = PluckedString::new(
            48_000.0,
            [220.0, 1.5, 0.72, 0.22, 0.12, 0.0, 0.0, 0.85, 0.0],
        );
        s.pluck(vel);
        let mut l = vec![0.0_f32; 2048];
        let mut r = vec![0.0_f32; 2048];
        s.process_planar(None, None, [&mut l, &mut r]);
        let rms = block_rms_stereo(&l, &r);
        (l, rms)
    };
    let (v_zero, rms_zero) = render_pluck_vel(0.0);
    let (v_min, rms_min) = render_pluck_vel(0.05);
    let (_, rms_low) = render_pluck_vel(0.25);
    let (_, rms_mid) = render_pluck_vel(0.60);
    let (_, rms_unity) = render_pluck_vel(1.0);
    let (v_max, rms_max) = render_pluck_vel(1.5);
    let (v_over, rms_over) = render_pluck_vel(3.0);

    assert_eq!(
        v_zero, v_min,
        "pluck(0.0) must clamp bit-identically to 0.05"
    );
    assert_eq!(
        v_max, v_over,
        "pluck(3.0) must clamp bit-identically to 1.5"
    );
    assert!(
        rms_zero > 0.0
            && rms_min < rms_low
            && rms_low < rms_mid
            && rms_mid < rms_unity
            && rms_unity < rms_max
            && rms_max == rms_over,
        "pluck velocity RMS must be strictly monotonic across [0.05..1.5]: {:?}",
        [rms_min, rms_low, rms_mid, rms_unity, rms_max]
    );

    let render_gate_vel = |gate_val: f32| -> (Vec<f32>, f32) {
        let mut s = PluckedString::new(
            48_000.0,
            [220.0, 1.5, 0.72, 0.22, 0.12, 0.0, 0.0, 0.85, 0.0],
        );
        let mut gate = vec![0.0_f32; 2048];
        gate[..64].fill(gate_val);
        let mut l = vec![0.0_f32; 2048];
        let mut r = vec![0.0_f32; 2048];
        s.process_planar(None, Some(&gate), [&mut l, &mut r]);
        let rms = block_rms_stereo(&l, &r);
        (l, rms)
    };
    let (_, g_below) = render_gate_vel(0.5);
    let (_, g_soft) = render_gate_vel(0.55);
    let (g_unity_buf, g_unity) = render_gate_vel(1.0);
    let (g_over_buf, _) = render_gate_vel(1.75);
    assert_eq!(g_below, 0.0, "gate <= 0.5 must not trigger");
    assert!(
        g_soft > 0.0 && g_soft < g_unity,
        "gate > 0.5 must scale velocity proportionally (soft={g_soft}, unity={g_unity})"
    );
    assert_eq!(
        g_unity_buf, g_over_buf,
        "gate > 1.0 must clamp bit-identically to 1.0"
    );
}

#[test]
fn p28c_offline_tail_termination_and_overlapping_phrase_headroom() {
    const SR: f32 = 48_000.0;
    const BLOCK: usize = 256;

    // 1. Offline tail termination criteria:
    //    `PluckedString` enters fast silent idle after `DELAY_SIZE = 8192` consecutive
    //    samples with pre-level `waveguide_peak <= 1e-7`, `burst_remaining == 0`, and
    //    `bow_pressure <= 0.001`. Even when `level == 0.0`, internal state advances and
    //    terminates on the exact same schedule.
    let mut audible = PluckedString::new(SR, [440.0, 0.12, 0.65, 0.22, 0.12, 0.0, 0.35, 0.85, 0.0]);
    let mut muted = PluckedString::new(SR, [440.0, 0.12, 0.65, 0.22, 0.12, 0.0, 0.35, 0.0, 0.0]);
    audible.pluck(1.0);
    muted.pluck(1.0);

    let mut l = [0.0_f32; BLOCK];
    let mut r = [0.0_f32; BLOCK];
    let mut ml = [0.0_f32; BLOCK];
    let mut mr = [0.0_f32; BLOCK];
    let mut last_nonzero_block = 0usize;
    let mut consecutive_exact_zero_blocks = 0usize;
    let mut settled_frame = None;
    let max_blocks = (SR as usize * 5) / BLOCK;
    for b in 0..max_blocks {
        audible.process_planar(None, None, [&mut l, &mut r]);
        muted.process_planar(None, None, [&mut ml, &mut mr]);
        assert_eq!(block_peak_stereo(&ml, &mr), 0.0);
        let peak = block_peak_stereo(&l, &r);
        if peak > 0.0 {
            last_nonzero_block = b;
            consecutive_exact_zero_blocks = 0;
        } else {
            consecutive_exact_zero_blocks += 1;
            if consecutive_exact_zero_blocks == 8 && settled_frame.is_none() {
                settled_frame = Some((b + 1) * BLOCK);
            }
        }
    }
    let settled_at = settled_frame.expect("short-decay pluck must terminate cleanly offline");
    assert!(
        settled_at >= DELAY_SIZE && last_nonzero_block > 0,
        "termination must occur after active decay + DELAY_SIZE quiet window (settled_at={settled_at})"
    );
    // Restoring `level = 0.85` on the muted twin after termination must yield exact silence
    // (confirming pre-level quiet detection cleared the delay ring identically).
    assert!(muted.set_parameter(7, 0.85));
    muted.process_planar(None, None, [&mut ml, &mut mr]);
    assert_eq!(
        block_peak_stereo(&ml, &mr),
        0.0,
        "muted twin must terminate waveguide ring on the exact same pre-level schedule"
    );

    // 2. Active bow (`bowPressure > 0.001`) must NOT prematurely auto-terminate; dropping
    //    `bowPressure <= 0.001` must allow normal offline termination.
    let mut bowed = PluckedString::new(SR, [220.0, 0.8, 0.72, 0.22, 0.12, 0.45, 0.35, 0.85, 0.0]);
    bowed.pluck(0.8);
    let mut last_bow_rms = 0.0_f32;
    for _ in 0..((SR as usize * 2) / BLOCK) {
        bowed.process_planar(None, None, [&mut l, &mut r]);
        last_bow_rms = block_rms_stereo(&l, &r);
    }
    assert!(
        last_bow_rms > 0.05,
        "bowed string with bowPressure=0.45 must remain sustained (rms={last_bow_rms})"
    );
    assert!(bowed.set_parameter(5, 0.0));
    let mut bow_terminated = false;
    for _ in 0..((SR as usize * 8) / BLOCK) {
        bowed.process_planar(None, None, [&mut l, &mut r]);
        if block_peak_stereo(&l, &r) == 0.0 {
            bow_terminated = true;
            break;
        }
    }
    assert!(
        bow_terminated,
        "bowed string must terminate offline once bowPressure drops to 0.0"
    );

    // 3. Realistic 4-voice overlapping synthetic-MIDI phrase: peak, headroom, tail termination,
    //    and bit-exact replay across block sizes [64, 256, 1024].
    #[derive(Clone, Copy)]
    struct VoiceCue {
        frame: usize,
        voice: usize,
        midi_note: u8,
        velocity_u7: u8,
        bow_pressure: f32,
    }
    let cues = [
        VoiceCue {
            frame: 0,
            voice: 0,
            midi_note: 48,
            velocity_u7: 112,
            bow_pressure: 0.0,
        },
        VoiceCue {
            frame: 6_000,
            voice: 1,
            midi_note: 55,
            velocity_u7: 98,
            bow_pressure: 0.0,
        },
        VoiceCue {
            frame: 12_000,
            voice: 2,
            midi_note: 59,
            velocity_u7: 104,
            bow_pressure: 0.0,
        },
        VoiceCue {
            frame: 18_000,
            voice: 3,
            midi_note: 62,
            velocity_u7: 118,
            bow_pressure: 0.0,
        },
        // Legato overlap + 2-voice bowed swell on voices 0 and 1.
        VoiceCue {
            frame: 24_000,
            voice: 0,
            midi_note: 52,
            velocity_u7: 96,
            bow_pressure: 0.35,
        },
        VoiceCue {
            frame: 30_000,
            voice: 1,
            midi_note: 57,
            velocity_u7: 92,
            bow_pressure: 0.32,
        },
        VoiceCue {
            frame: 36_000,
            voice: 2,
            midi_note: 64,
            velocity_u7: 120,
            bow_pressure: 0.0,
        },
        VoiceCue {
            frame: 42_000,
            voice: 3,
            midi_note: 69,
            velocity_u7: 108,
            bow_pressure: 0.0,
        },
    ];
    const BOW_RELEASE_FRAME: usize = 60_000;

    let run_phrase = |block_size: usize| -> (Vec<f32>, Vec<f32>, f32, usize) {
        let mut voices: [PluckedString; 4] = std::array::from_fn(|_| {
            PluckedString::new(SR, [220.0, 0.9, 0.72, 0.22, 0.12, 0.0, 0.35, 0.85, 0.0])
        });
        let total = (SR as usize) * 8; // 8 s offline window (1.25 s phrase + 6.75 s tail budget)
        let mut mix_l = vec![0.0_f32; total];
        let mut mix_r = vec![0.0_f32; total];
        let mut vl = vec![0.0_f32; block_size];
        let mut vr = vec![0.0_f32; block_size];

        let mut cue_idx = 0usize;
        let mut bow_released = false;
        let mut max_single_voice_peak = 0.0_f32;
        let mut last_active_frame = 0usize;
        let mut cursor = 0usize;

        while cursor < total {
            while cue_idx < cues.len() && cues[cue_idx].frame == cursor {
                let c = cues[cue_idx];
                let hz = midi_note_and_wheel_to_hz(c.midi_note, 8192, 2.0);
                voices[c.voice].set_parameter(0, hz);
                voices[c.voice].set_parameter(5, c.bow_pressure);
                voices[c.voice].pluck(midi_vel_to_pluck(c.velocity_u7));
                cue_idx += 1;
            }
            if !bow_released && cursor == BOW_RELEASE_FRAME {
                voices[0].set_parameter(5, 0.0);
                voices[1].set_parameter(5, 0.0);
                bow_released = true;
            }
            let next_event = [
                cues.get(cue_idx).map(|c| c.frame).unwrap_or(total),
                if bow_released {
                    total
                } else {
                    BOW_RELEASE_FRAME
                },
            ]
            .into_iter()
            .min()
            .unwrap();
            let end = (cursor + block_size).min(next_event).min(total);
            let n = end - cursor;
            for voice in &mut voices {
                voice.process_planar(None, None, [&mut vl[..n], &mut vr[..n]]);
                let vp = block_peak_stereo(&vl[..n], &vr[..n]);
                max_single_voice_peak = max_single_voice_peak.max(vp);
                for i in 0..n {
                    mix_l[cursor + i] += vl[i];
                    mix_r[cursor + i] += vr[i];
                    if vl[i] != 0.0 || vr[i] != 0.0 {
                        last_active_frame = cursor + i;
                    }
                }
            }
            cursor = end;
        }
        (mix_l, mix_r, max_single_voice_peak, last_active_frame)
    };

    let (ref_l, ref_r, single_peak, last_active_frame) = run_phrase(256);
    for bs in [64usize, 1024usize] {
        let (cmp_l, cmp_r, _, _) = run_phrase(bs);
        for i in 0..ref_l.len() {
            assert_eq!(
                ref_l[i].to_bits(),
                cmp_l[i].to_bits(),
                "4-voice L mismatch at {i} (bs={bs})"
            );
            assert_eq!(
                ref_r[i].to_bits(),
                cmp_r[i].to_bits(),
                "4-voice R mismatch at {i} (bs={bs})"
            );
        }
    }

    let summed_peak = block_peak_stereo(&ref_l, &ref_r);
    let phrase_rms = block_rms_stereo(&ref_l[0..BOW_RELEASE_FRAME], &ref_r[0..BOW_RELEASE_FRAME]);
    let final_tail_peak =
        block_peak_stereo(&ref_l[ref_l.len() - 4096..], &ref_r[ref_r.len() - 4096..]);

    assert!(
        ref_l.iter().chain(&ref_r).all(|s| s.is_finite()),
        "4-voice mix must remain finite"
    );
    assert!(
        single_peak > 0.2 && single_peak <= 1.75,
        "single-voice peak at level=0.85 must stay cleanly bounded (single_peak={single_peak})"
    );
    assert!(
        summed_peak > single_peak && summed_peak < 4.0 && phrase_rms > 0.05,
        "4-voice overlapping phrase headroom outside expected bounds (summed_peak={summed_peak}, rms={phrase_rms})"
    );
    assert_eq!(
        final_tail_peak, 0.0,
        "all 4 overlapping voices must terminate to exact zero within 8s offline window (last_active_frame={last_active_frame})"
    );
    assert!(
        last_active_frame < ref_l.len() - DELAY_SIZE,
        "4-voice tail should finish cleanly before end of 8s render window (last_active_frame={last_active_frame})"
    );
}
