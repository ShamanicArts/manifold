//! P226–227 (Batch 2 of Wave P220–231, `#7958504348`):
//! - `P226`: Deterministic human variation (seeded LCG micro-timing, velocity,
//!   pick-position, and cents jitter) — bit-exact repeat on identical seed, distinct
//!   from rigid quantized grid and alternate seeds.
//! - `P227`: Supported resonance vs explicit capability gap audit on `cc42fb66`:
//!   1. Proves **sympathetic open-string resonance IS supported today** via
//!      `PluckedString::process_planar(Some([send_l, send_r]), None, ...)` (audio
//!      exciter port): harmonic driver excites open D3 strongly and leaves a sustained
//!      ring after driver stops, dissonant driver excites far less, silent control is
//!      exact `0.0e0`.
//!   2. Documents the **explicit capability gap** inside `PluckedString`: no internal
//!      wooden body / soundboard IR or modal resonator and no internal multi-voice
//!      coupling matrix; recommends external `manifold/modal-bank` / `manifold/convolver`
//!      plus `exciter`-fed sympathetic voices on `cc42fb66`.
//!
//! Pure upstream fixture/test evidence: zero pin, ABI, production, or media changes.

use manifold_pack_synth::plucked_string::{DEFAULTS as STR_DEFAULTS, PluckedString};
use serde_json::Value;

const SHEET_JSON: &str =
    include_str!("../fixtures/strings_articulation_and_grains_timing_sheet_v1.json");
const SR: f32 = 48_000.0;
const BLOCK: usize = 256;

fn midi_to_hz(note: u8) -> f32 {
    440.0 * 2.0_f32.powf((note as f32 - 69.0) / 12.0)
}

fn fnv1a_stereo(l: &[f32], r: &[f32]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for (&a, &b) in l.iter().zip(r.iter()) {
        for v in [a, b] {
            for byte in v.to_bits().to_le_bytes() {
                h ^= byte as u64;
                h = h.wrapping_mul(0x0000_0100_0000_01b3);
            }
        }
    }
    h
}

fn peak_rms(s: &[f32]) -> (f32, f32) {
    let mut pk = 0.0_f32;
    let mut sq = 0.0_f64;
    for &v in s {
        assert!(v.is_finite());
        pk = pk.max(v.abs());
        sq += (v as f64) * (v as f64);
    }
    (pk, (sq / s.len().max(1) as f64).sqrt() as f32)
}

fn stereo_rms(l: &[f32], r: &[f32]) -> f32 {
    let (_, rl) = peak_rms(l);
    let (_, rr) = peak_rms(r);
    (0.5 * (rl * rl + rr * rr)).sqrt()
}

struct DetRng(u64);
impl DetRng {
    fn next_unit(&mut self) -> f32 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        let u = ((self.0 >> 40) as u32) as f32 / (1u32 << 24) as f32;
        u * 2.0 - 1.0
    }
}

fn render_humanized_ostinato(seed: Option<u64>) -> (Vec<f32>, Vec<f32>, u64) {
    let notes = [50u8, 57, 53, 55, 50, 57, 58, 57]; // D minor 8-eighth ostinato
    let step_frames = 13_333usize; // ~277.8 ms (108 BPM eighth)
    let total = step_frames * notes.len() + 12_000;
    let mut l = vec![0.0_f32; total];
    let mut r = vec![0.0_f32; total];

    let mut rng = DetRng(seed.unwrap_or(0));
    let mut events: Vec<(usize, f32, f32, f32)> = Vec::with_capacity(notes.len());
    for (idx, &note) in notes.iter().enumerate() {
        let base_t = idx * step_frames + 1_000;
        let (dt, dvel, dpick, dcents) = if seed.is_some() {
            (
                (rng.next_unit() * 432.0).round() as isize, // <= ±9 ms @ 48 kHz
                rng.next_unit() * (8.0 / 127.0),            // ±8 MIDI vel
                rng.next_unit() * 0.06,                     // ±0.06 pickPosition
                rng.next_unit() * 4.5,                      // ±4.5 cents
            )
        } else {
            (0, 0.0, 0.0, 0.0)
        };
        let t = (base_t as isize + dt).max(0) as usize;
        let hz = midi_to_hz(note) * 2.0_f32.powf(dcents / 1200.0);
        let vel = (0.72 + dvel).clamp(0.10, 1.0);
        let pick = (0.22 + dpick).clamp(0.08, 0.85);
        events.push((t, hz, vel, pick));
    }

    let mut p = STR_DEFAULTS;
    p[1] = 1.15;
    p[2] = 0.76;
    p[3] = 0.22;
    p[4] = 0.08;
    p[5] = 0.0;
    p[6] = 0.35;
    p[7] = 0.85;
    let mut ps = PluckedString::new(SR, p);

    let mut next_ev = 0usize;
    let mut pos = 0usize;
    while pos < total {
        let mut end = (pos + BLOCK).min(total);
        if next_ev < events.len() && events[next_ev].0 > pos && events[next_ev].0 < end {
            end = events[next_ev].0;
        }
        while next_ev < events.len() && events[next_ev].0 == pos {
            let (_, hz, vel, pick) = events[next_ev];
            ps.set_parameter(0, hz);
            ps.set_parameter(3, pick);
            ps.pluck(vel);
            next_ev += 1;
        }
        ps.process_planar(None, None, [&mut l[pos..end], &mut r[pos..end]]);
        pos = end;
    }

    let h = fnv1a_stereo(&l, &r);
    (l, r, h)
}

#[test]
fn p226_deterministic_human_variation() {
    let v: Value = serde_json::from_str(SHEET_JSON).expect("valid sheet json");
    assert_eq!(
        v["strings_articulations"]["p226_human_variation"]["timing_jitter_max_ms"]
            .as_f64()
            .unwrap(),
        9.0
    );

    let (l_rigid, r_rigid, h_rigid) = render_humanized_ostinato(None);
    let (l_a1, r_a1, h_a1) = render_humanized_ostinato(Some(0x5249_5a5a_2260_0001));
    let (l_a2, r_a2, h_a2) = render_humanized_ostinato(Some(0x5249_5a5a_2260_0001));
    let (l_b, r_b, h_b) = render_humanized_ostinato(Some(0x5249_5a5a_2260_0002));

    // Bit-exact repeatability on identical seed
    assert_eq!(h_a1, h_a2);
    assert_eq!(l_a1, l_a2);
    assert_eq!(r_a1, r_a2);

    // Distinct from rigid quantized grid and alternate seed
    assert_ne!(h_a1, h_rigid);
    assert_ne!(h_a1, h_b);

    // Comparable musical energy across all takes
    let rms_rigid = stereo_rms(&l_rigid, &r_rigid);
    let rms_a = stereo_rms(&l_a1, &r_a1);
    let rms_b = stereo_rms(&l_b, &r_b);
    assert!(rms_rigid > 0.03 && rms_a > 0.03 && rms_b > 0.03);
    assert!((rms_a / rms_rigid - 1.0).abs() < 0.25);

    println!(
        "P226 human_var rigid=(rms={rms_rigid:.4},h=0x{h_rigid:016x}) seed1=(rms={rms_a:.4},h=0x{h_a1:016x}) seed2=(rms={rms_b:.4},h=0x{h_b:016x})"
    );
}

#[test]
fn p227_sympathetic_resonance_via_exciter_and_capability_gap() {
    let v: Value = serde_json::from_str(SHEET_JSON).expect("valid sheet json");
    let gaps = v["strings_articulations"]["p227_resonance_audit"]
        ["explicit_capability_gap_in_plucked_string"]
        .as_array()
        .unwrap();
    assert!(gaps.len() >= 2);

    // Open sympathetic string tuned to D3 (146.83 Hz), bowPressure=0.0, long decay=6.0 s
    let run_sympathetic = |driver_midi: Option<u8>| -> (f32, f32, u64) {
        let drive_frames = 24_000usize; // 500 ms driver active
        let ring_frames = 24_000usize; // 500 ms pure sympathetic ring after driver silenced
        let total = drive_frames + ring_frames;

        let mut send_l = vec![0.0_f32; total];
        let mut send_r = vec![0.0_f32; total];
        if let Some(midi) = driver_midi {
            let mut dp = STR_DEFAULTS;
            dp[0] = midi_to_hz(midi);
            dp[1] = 2.00;
            dp[2] = 0.72;
            dp[3] = 0.22;
            dp[4] = 0.04;
            dp[5] = 0.55; // steady bowed excitation
            dp[6] = 0.30;
            dp[7] = 0.85;
            let mut drv = PluckedString::new(SR, dp);
            let mut pos = 0;
            while pos < drive_frames {
                let end = (pos + BLOCK).min(drive_frames);
                drv.process_planar(None, None, [&mut send_l[pos..end], &mut send_r[pos..end]]);
                for i in pos..end {
                    send_l[i] *= 0.15;
                    send_r[i] *= 0.15;
                }
                pos = end;
            }
        }

        let mut sp = STR_DEFAULTS;
        sp[0] = midi_to_hz(50); // open D3 sympathetic string
        sp[1] = 6.00;
        sp[2] = 0.65;
        sp[3] = 0.25;
        sp[4] = 0.04;
        sp[5] = 0.0; // strictly unbowed!
        sp[6] = 0.45;
        sp[7] = 0.90;
        let mut symp = PluckedString::new(SR, sp);

        let mut out_l = vec![0.0_f32; total];
        let mut out_r = vec![0.0_f32; total];
        let mut pos = 0;
        while pos < total {
            let end = (pos + BLOCK).min(total);
            symp.process_planar(
                Some([&send_l[pos..end], &send_r[pos..end]]),
                None,
                [&mut out_l[pos..end], &mut out_r[pos..end]],
            );
            pos = end;
        }

        let ring_rms = stereo_rms(&out_l[drive_frames..], &out_r[drive_frames..]);
        let pk = peak_rms(&out_l).0.max(peak_rms(&out_r).0);
        (ring_rms, pk, fnv1a_stereo(&out_l, &out_r))
    };

    let (silent_ring, silent_pk, _) = run_sympathetic(None);
    let (harm_ring, harm_pk, h_harm) = run_sympathetic(Some(62)); // D4 (2nd harmonic of D3!)
    let (diss_ring, _, h_diss) = run_sympathetic(Some(51)); // Eb3 (non-harmonic semitone)

    assert_eq!(silent_ring, 0.0);
    assert_eq!(silent_pk, 0.0);
    assert!(harm_ring > 0.04 && harm_pk > 0.08);
    let selectivity_db = 20.0 * (harm_ring / diss_ring.max(1e-9)).log10();
    assert!(
        selectivity_db > 6.0,
        "sympathetic D3 should favor D4 over Eb3 by >6 dB, got {selectivity_db:.2} dB (harm={harm_ring:.5}, diss={diss_ring:.5})"
    );
    println!(
        "P227 sympathetic_exciter D4_ring={harm_ring:.4} (h=0x{h_harm:016x}) Eb3_ring={diss_ring:.4} (h=0x{h_diss:016x}) selectivity=+{selectivity_db:.2}dB silent_pk=0.0e0"
    );
}
