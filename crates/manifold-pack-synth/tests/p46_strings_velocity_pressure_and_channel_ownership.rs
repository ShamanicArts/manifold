//! P46a-b: Strings (`manifold/plucked-string`) MIDI velocity -> bow-pressure boundaries
//! (`0 / 1 / 64 / 127`), pedal-up overlap under the published host adapter mapping, and
//! repeated same-pitch ownership crossing physical MIDI + computer-typing channels.
//!
//! Explicitly separates **host adapter mapping** (because `PluckedString` has no native MIDI
//! input port) from native `PluckedString` DSP (`freqHz`, `bowPressure`, `pluck(vel)`, `reset`):
//! - P46a: Published host velocity -> pressure mapping boundaries at MIDI `0 / 1 / 64 / 127`:
//!   - `vel == 0`: MIDI running-status `NoteOff` (NEVER triggers a pluck or positive bow pressure!).
//!   - `vel in {1, 64, 127}`: strictly monotonic initial attack & sustained bow RMS across
//!     `vel = 1 < 64 < 127`, bounded within `OFFLINE_STOP_PEAK = 4.0`.
//!   - Pedal-up overlap: Voice 0 (note 57, held by pedal after physical key-up) overlaps with
//!     Voice 1 (note 64, STILL physically held when pedal releases); on pedal-up, Voice 0 drops
//!     `bowPressure -> 0.0` and decays cleanly to exact `0.0` while Voice 1 continues sustaining!
//! - P46b: Repeated same-pitch note ownership crossing physical MIDI channel (`ch 0`) and
//!   computer-typing keyboard channel (`ch 1`) on a shared 2-voice polyphonic pool keyed by
//!   `(source_channel, note)`:
//!   - Both `ch 0` (physical MIDI, note 60) and `ch 1` (typing keyboard, note 60) hold independent
//!     voice slots with deterministic ownership.
//!   - Releasing typing keyboard `ch 1` note 60 releases ONLY `ch 1`'s slot (decays to `0.0`)
//!     without interrupting physical MIDI `ch 0`'s sustained slot!
//!   - Re-pressing `ch 0` note 60 steals/reuses ONLY `ch 0`'s slot cleanly via `reset()`;
//!     releasing both channels leaves `0` held notes and decays all voices cleanly to exact `0.0`.
//!
//! Pure upstream test evidence: zero DSP/ABI/production changes, zero audition claims.

use manifold_pack_synth::plucked_string::PluckedString;

const SR: f32 = 48_000.0;
const OFFLINE_STOP_PEAK: f32 = 4.0;

fn check_bounded(l: &[f32], r: &[f32], ctx: &str) -> f32 {
    let mut peak = 0.0_f32;
    for &s in l.iter().chain(r.iter()) {
        assert!(s.is_finite(), "non-finite sample in {ctx}");
        let a = s.abs();
        assert!(
            a <= OFFLINE_STOP_PEAK,
            "stop ceiling breached in {ctx}: {a}"
        );
        peak = peak.max(a);
    }
    peak
}

fn rms_stereo(l: &[f32], r: &[f32]) -> f32 {
    let n = l.len().min(r.len()).max(1);
    let sum: f64 = l[..n]
        .iter()
        .zip(&r[..n])
        .map(|(&a, &b)| (a as f64) * (a as f64) + (b as f64) * (b as f64))
        .sum();
    (sum / (2.0 * n as f64)).sqrt() as f32
}

/// Published host MIDI velocity -> `(pluck_vel, bow_pressure)` mapping.
/// Velocity `0` is `None` (MIDI NoteOff, never a note trigger).
fn map_midi_velocity_to_bow_and_pluck(vel_u7: u8) -> Option<(f32, f32)> {
    if vel_u7 == 0 {
        return None;
    }
    let norm = (vel_u7.min(127) as f32) / 127.0;
    let pluck_vel = 0.05 + norm * 1.15; // [~0.059 .. 1.20], inside PluckedString [0.05, 1.5]
    let bow_pressure = 0.08 + norm * 0.62; // [~0.085 .. 0.70], strictly above 0.001 bow threshold
    Some((pluck_vel, bow_pressure))
}

fn midi_note_to_hz(note: u8) -> f32 {
    (440.0 * 2.0_f64.powf((note as f64 - 69.0) / 12.0)) as f32
}

#[test]
fn p46a_velocity_to_pressure_boundaries_and_pedal_up_overlap() {
    // 1. Velocity -> pressure boundaries at MIDI 0 / 1 / 64 / 127:
    assert_eq!(map_midi_velocity_to_bow_and_pluck(0), None);
    let mut attack_rms = Vec::new();
    let mut sustain_rms = Vec::new();

    for vel in [1u8, 64, 127] {
        let (pluck_vel, bow_p) = map_midi_velocity_to_bow_and_pluck(vel).unwrap();
        let mut s = PluckedString::new(SR, [220.0, 2.0, 0.72, 0.22, 0.12, bow_p, 0.35, 0.85, 0.0]);
        s.pluck(pluck_vel);
        let mut l = vec![0.0_f32; 24_000];
        let mut r = vec![0.0_f32; 24_000];
        s.process_planar(None, None, [&mut l, &mut r]);
        let peak = check_bounded(&l, &r, "p46a velocity boundary");
        assert!(peak > 0.01 && peak <= 2.0);
        attack_rms.push(rms_stereo(&l[0..2400], &r[0..2400]));
        sustain_rms.push(rms_stereo(&l[16_000..24_000], &r[16_000..24_000]));
    }
    assert!(
        attack_rms[0] < attack_rms[1] && attack_rms[1] < attack_rms[2],
        "attack RMS must rise monotonically across MIDI vel 1 < 64 < 127: {attack_rms:?}"
    );
    assert!(
        sustain_rms[0] < sustain_rms[1] && sustain_rms[1] < sustain_rms[2],
        "bowed sustain RMS must rise monotonically across MIDI vel 1 < 64 < 127: {sustain_rms:?}"
    );

    // Confirm vel=0 (running-status NoteOff) on a fresh voice produces exact 0.0 silence:
    let mut silent_voice =
        PluckedString::new(SR, [220.0, 2.0, 0.72, 0.22, 0.12, 0.0, 0.35, 0.85, 0.0]);
    if let Some((pv, bp)) = map_midi_velocity_to_bow_and_pluck(0) {
        silent_voice.set_parameter(5, bp);
        silent_voice.pluck(pv);
    }
    let mut sl = [0.0_f32; 512];
    let mut sr_out = [0.0_f32; 512];
    silent_voice.process_planar(None, None, [&mut sl, &mut sr_out]);
    assert_eq!(check_bounded(&sl, &sr_out, "p46a vel=0"), 0.0);

    // 2. Pedal-up overlap across two bowed voices:
    //    - Frame 0: pedal DOWN; Voice 0 starts note 57 (vel=96).
    //    - Frame 6_000: Voice 0 physical key-up -> pedal holds Voice 0's bowPressure active!
    //    - Frame 12_000: Voice 1 starts note 64 (vel=108) while pedal is STILL down.
    //    - Frame 18_000: pedal UP -> Voice 0 (key already up) drops bowPressure -> 0.0 and decays
    //      to exact 0.0, while Voice 1 (key STILL physically held) keeps sustaining!
    struct PedalVoice {
        node: PluckedString,
        key_held: bool,
        held_by_pedal: bool,
        bow_target: f32,
    }
    impl PedalVoice {
        fn new() -> Self {
            Self {
                node: PluckedString::new(SR, [220.0, 0.35, 0.72, 0.22, 0.12, 0.0, 0.35, 0.85, 0.0]),
                key_held: false,
                held_by_pedal: false,
                bow_target: 0.0,
            }
        }
        fn note_on(&mut self, note: u8, vel: u8) {
            let (pv, bp) = map_midi_velocity_to_bow_and_pluck(vel).unwrap();
            self.node.reset();
            self.key_held = true;
            self.held_by_pedal = false;
            self.bow_target = bp;
            assert!(self.node.set_parameter(0, midi_note_to_hz(note)));
            assert!(self.node.set_parameter(5, bp));
            self.node.pluck(pv);
        }
        fn key_up(&mut self, pedal_down: bool) {
            self.key_held = false;
            if pedal_down {
                self.held_by_pedal = true;
            } else {
                self.held_by_pedal = false;
                assert!(self.node.set_parameter(5, 0.0));
            }
        }
        fn pedal_up(&mut self) {
            if self.held_by_pedal && !self.key_held {
                self.held_by_pedal = false;
                assert!(self.node.set_parameter(5, 0.0));
            }
        }
    }

    let mut v0 = PedalVoice::new();
    let mut v1 = PedalVoice::new();
    let mut pedal_down = true;
    v0.note_on(57, 96);

    const TOTAL: usize = 72_000;
    let mut v0_l = vec![0.0_f32; TOTAL];
    let mut v0_r = vec![0.0_f32; TOTAL];
    let mut v1_l = vec![0.0_f32; TOTAL];
    let mut v1_r = vec![0.0_f32; TOTAL];

    let chunks = [
        (0usize, 6_000usize),
        (6_000, 12_000),
        (12_000, 18_000),
        (18_000, TOTAL),
    ];
    for (idx, (s, e)) in chunks.into_iter().enumerate() {
        match idx {
            1 => v0.key_up(pedal_down),
            2 => v1.note_on(64, 108),
            3 => {
                pedal_down = false;
                v0.pedal_up();
                v1.pedal_up();
            }
            _ => {}
        }
        v0.node
            .process_planar(None, None, [&mut v0_l[s..e], &mut v0_r[s..e]]);
        v1.node
            .process_planar(None, None, [&mut v1_l[s..e], &mut v1_r[s..e]]);
    }

    check_bounded(&v0_l, &v0_r, "p46a v0");
    check_bounded(&v1_l, &v1_r, "p46a v1");
    assert_eq!(v0.node.target_parameter(5), Some(0.0));
    assert_eq!(v1.node.target_parameter(5), Some(v1.bow_target));

    let v0_pre_pedal_up = rms_stereo(&v0_l[14_000..18_000], &v0_r[14_000..18_000]);
    let v0_final = check_bounded(&v0_l[TOTAL - 2048..], &v0_r[TOTAL - 2048..], "p46a v0 tail");
    let v1_final_rms = rms_stereo(&v1_l[TOTAL - 8192..], &v1_r[TOTAL - 8192..]);
    assert!(
        v0_pre_pedal_up > 0.05,
        "v0 must remain held by pedal before frame 18_000"
    );
    assert_eq!(v0_final, 0.0, "v0 must decay to exact 0.0 after pedal-up");
    assert!(
        v1_final_rms > 0.05,
        "v1 must remain sustained after pedal-up while physically held"
    );
}

#[test]
fn p46b_repeated_same_pitch_ownership_across_physical_and_typing_channels() {
    // Channel 0 = physical MIDI keyboard, Channel 1 = computer typing keyboard.
    // Both play the SAME MIDI pitch (60 = C4) with overlapping press/re-press/release cycles.
    const CH_PHYSICAL: u8 = 0;
    const CH_TYPING: u8 = 1;
    const PITCH_C4: u8 = 60;

    struct OwnedVoice {
        owner: Option<(u8, u8)>, // (channel, note)
        held: bool,
        node: PluckedString,
    }

    struct CrossChannelPool {
        voices: [OwnedVoice; 2],
    }

    impl CrossChannelPool {
        fn new() -> Self {
            Self {
                voices: std::array::from_fn(|_| OwnedVoice {
                    owner: None,
                    held: false,
                    node: PluckedString::new(
                        SR,
                        [220.0, 0.30, 0.72, 0.22, 0.12, 0.0, 0.35, 0.85, 0.0],
                    ),
                }),
            }
        }

        fn note_on(&mut self, ch: u8, note: u8, vel: u8) -> usize {
            let Some((pv, bp)) = map_midi_velocity_to_bow_and_pluck(vel) else {
                self.note_off(ch, note);
                return usize::MAX;
            };
            // Reuse exact `(ch, note)` owner if already present, else take first free slot.
            let idx = self
                .voices
                .iter()
                .position(|v| v.owner == Some((ch, note)))
                .or_else(|| self.voices.iter().position(|v| !v.held))
                .unwrap_or(0);
            let v = &mut self.voices[idx];
            v.owner = Some((ch, note));
            v.held = true;
            v.node.reset();
            assert!(v.node.set_parameter(0, midi_note_to_hz(note)));
            assert!(v.node.set_parameter(5, bp));
            v.node.pluck(pv);
            idx
        }

        fn note_off(&mut self, ch: u8, note: u8) -> bool {
            if let Some(v) = self
                .voices
                .iter_mut()
                .find(|v| v.held && v.owner == Some((ch, note)))
            {
                v.held = false;
                assert!(v.node.set_parameter(5, 0.0));
                true
            } else {
                false
            }
        }

        fn held_count(&self) -> usize {
            self.voices.iter().filter(|v| v.held).count()
        }
    }

    let mut pool = CrossChannelPool::new();
    let slot_phys = pool.note_on(CH_PHYSICAL, PITCH_C4, 100);
    let slot_type = pool.note_on(CH_TYPING, PITCH_C4, 80);
    assert_ne!(
        slot_phys, slot_type,
        "physical and typing channels must own distinct slots for same pitch"
    );
    assert_eq!(pool.held_count(), 2);

    let mut l0 = vec![0.0_f32; 8192];
    let mut r0 = vec![0.0_f32; 8192];
    let mut l1 = vec![0.0_f32; 8192];
    let mut r1 = vec![0.0_f32; 8192];
    pool.voices[slot_phys]
        .node
        .process_planar(None, None, [&mut l0, &mut r0]);
    pool.voices[slot_type]
        .node
        .process_planar(None, None, [&mut l1, &mut r1]);

    // Re-pressing physical MIDI ch0 C4 reuses ONLY `slot_phys` without touching typing `slot_type`!
    let slot_phys_re = pool.note_on(CH_PHYSICAL, PITCH_C4, 115);
    assert_eq!(slot_phys_re, slot_phys);
    assert!(pool.voices[slot_type].held);

    // Releasing typing ch1 C4 releases ONLY `slot_type`; duplicate typing NoteOff returns false!
    assert!(pool.note_off(CH_TYPING, PITCH_C4));
    assert!(!pool.note_off(CH_TYPING, PITCH_C4));
    assert_eq!(pool.held_count(), 1);
    assert!(pool.voices[slot_phys].held);
    assert_eq!(pool.voices[slot_type].node.target_parameter(5), Some(0.0));
    assert!(pool.voices[slot_phys].node.target_parameter(5).unwrap() > 0.5);

    // Render 1.25 s: typing slot decays to exact 0.0 while physical slot remains sustained!
    let mut tail_l = vec![0.0_f32; 60_000];
    let mut tail_r = vec![0.0_f32; 60_000];
    pool.voices[slot_type]
        .node
        .process_planar(None, None, [&mut tail_l, &mut tail_r]);
    assert_eq!(
        check_bounded(&tail_l[56_000..], &tail_r[56_000..], "p46b typing decayed"),
        0.0
    );

    pool.voices[slot_phys]
        .node
        .process_planar(None, None, [&mut tail_l, &mut tail_r]);
    check_bounded(&tail_l, &tail_r, "p46b physical sustained");
    assert!(rms_stereo(&tail_l[50_000..], &tail_r[50_000..]) > 0.05);

    // Final cleanup: release physical ch0 C4 -> 0 held notes, decays cleanly to exact 0.0!
    assert!(pool.note_off(CH_PHYSICAL, PITCH_C4));
    assert_eq!(pool.held_count(), 0);
    pool.voices[slot_phys]
        .node
        .process_planar(None, None, [&mut tail_l, &mut tail_r]);
    assert_eq!(
        check_bounded(&tail_l[56_000..], &tail_r[56_000..], "p46b final cleanup"),
        0.0
    );
}
