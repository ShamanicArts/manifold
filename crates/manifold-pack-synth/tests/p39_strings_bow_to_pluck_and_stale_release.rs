//! P39a-b: Strings (`manifold/plucked-string`) sustained Bow -> Pluck transitions / pedal
//! release and malformed/stale same-frame release after voice reuse.
//!
//! Covers:
//! - P39a: Sustained bowing (`bowPressure = 0.50`) transitioning into:
//!   1. Bowed re-pluck (pluck while `bowPressure` remains `0.50`), and
//!   2. Pedal-release -> Pluck (host sustain-pedal adapter holds bow/sustain while `CC64 >= 64`,
//!      releases `bowPressure -> 0.0` on pedal-up, then re-plucks cleanly and decays to exact `0.0`).
//!
//!   Both transitions are verified bit-exact across split blocks (`[64]`, `[256]`, `[19, 53, 127]`)
//!   and bounded strictly within `OFFLINE_STOP_PEAK = 4.0`.
//! - P39b: Malformed or stale same-frame release after voice reuse — pins the exact host
//!   voice-steal `(slot, generation)` token contract:
//!   - Demonstrates unguarded failure mode (stale Gen-1 release arriving on Gen-2's same frame
//!     prematurely zeroes Gen-2's `bowPressure`!).
//!   - Proves guarded host contract rejects stale generation, mismatched note, duplicate release,
//!     and non-finite pressure payloads so Gen-2 renders **bit-identically** to an undisturbed
//!     fresh voice with bounded finite traces.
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

#[test]
fn p39a_sustained_bow_to_pluck_transitions_and_pedal_release() {
    // Timeline (48 kHz, 96_000 frames = 2.0 s):
    // - 0..24_000: Sustained bow at A3 (220 Hz, bowPressure = 0.50, pluck(0.6) to initiate stick-slip).
    // - 24_000: Host pedal is DOWN (`sustain = true`); physical note release arrives at 20_000 but
    //   host keeps `bowPressure = 0.50` active until pedal-up!
    // - 24_000..36_000: Bowed re-pluck (`pluck(1.0)` while `bowPressure` stays `0.50`).
    // - 36_000: Pedal UP -> host drops `bowPressure = 0.0` AND re-articulates E4 (329.62756 Hz)
    //   as a pure passive pluck (`pluck(0.95)`, `decay = 0.35 s`)!
    // - 36_000..96_000: Clean passive decay down to exact 0.0 silence!
    const TOTAL: usize = 96_000;

    #[derive(Clone, Copy)]
    enum HostCue {
        NoteOn { hz: f32, vel: f32, bow: f32 },
        Pedal(bool),
        PhysicalRelease,
        BowedRepluck { vel: f32 },
    }

    let cues = [
        (0usize, HostCue::Pedal(true)),
        (
            0,
            HostCue::NoteOn {
                hz: 220.0,
                vel: 0.6,
                bow: 0.50,
            },
        ),
        (20_000, HostCue::PhysicalRelease), // held by pedal!
        (24_000, HostCue::BowedRepluck { vel: 1.0 }),
        (36_000, HostCue::Pedal(false)), // releases bowPressure -> 0.0!
        (
            36_000,
            HostCue::NoteOn {
                hz: 329.62756,
                vel: 0.95,
                bow: 0.0,
            },
        ),
    ];

    let render_with_blocks = |pattern: &[usize]| -> (Vec<f32>, Vec<f32>) {
        let mut s = PluckedString::new(SR, [220.0, 0.35, 0.72, 0.22, 0.12, 0.0, 0.35, 0.85, 0.0]);
        let mut pedal_down = false;
        let mut key_held = false;
        let mut active_bow = 0.0_f32;

        let mut ol = vec![0.0_f32; TOTAL];
        let mut or = vec![0.0_f32; TOTAL];
        let mut cursor = 0usize;
        let mut cue_idx = 0usize;
        let mut pat_idx = 0usize;

        while cursor < TOTAL {
            while cue_idx < cues.len() && cues[cue_idx].0 == cursor {
                match cues[cue_idx].1 {
                    HostCue::Pedal(down) => {
                        pedal_down = down;
                        if !pedal_down && !key_held && active_bow > 0.0 {
                            active_bow = 0.0;
                            assert!(s.set_parameter(5, 0.0));
                        }
                    }
                    HostCue::NoteOn { hz, vel, bow } => {
                        key_held = true;
                        active_bow = bow;
                        assert!(s.set_parameter(0, hz));
                        assert!(s.set_parameter(5, bow));
                        s.pluck(vel);
                    }
                    HostCue::PhysicalRelease => {
                        key_held = false;
                        if !pedal_down {
                            active_bow = 0.0;
                            assert!(s.set_parameter(5, 0.0));
                        }
                    }
                    HostCue::BowedRepluck { vel } => {
                        s.pluck(vel);
                    }
                }
                cue_idx += 1;
            }
            let next_cue = cues.get(cue_idx).map(|(f, _)| *f).unwrap_or(TOTAL);
            let n = pattern[pat_idx % pattern.len()]
                .min(next_cue - cursor)
                .min(TOTAL - cursor);
            pat_idx += 1;
            s.process_planar(
                None,
                None,
                [&mut ol[cursor..cursor + n], &mut or[cursor..cursor + n]],
            );
            cursor += n;
        }
        (ol, or)
    };

    let (ref_l, ref_r) = render_with_blocks(&[TOTAL]);
    for pattern in [&[64usize][..], &[256][..], &[19, 53, 127][..]] {
        let (cmp_l, cmp_r) = render_with_blocks(pattern);
        for i in 0..TOTAL {
            assert_eq!(
                ref_l[i].to_bits(),
                cmp_l[i].to_bits(),
                "P39a L drift at {i} for {pattern:?}"
            );
            assert_eq!(
                ref_r[i].to_bits(),
                cmp_r[i].to_bits(),
                "P39a R drift at {i} for {pattern:?}"
            );
        }
    }

    let overall_peak = check_bounded(&ref_l, &ref_r, "p39a bow-to-pluck");
    assert!(overall_peak > 0.25 && overall_peak <= 2.0);

    // Pedal held bow sustained through 20_000..24_000 despite physical release at 20_000!
    let held_bow_rms = rms_stereo(&ref_l[20_000..24_000], &ref_r[20_000..24_000]);
    let bowed_repluck_rms = rms_stereo(&ref_l[24_000..26_000], &ref_r[24_000..26_000]);
    let passive_pluck_attack_rms = rms_stereo(&ref_l[36_000..38_400], &ref_r[36_000..38_400]);
    let final_tail_peak = check_bounded(
        &ref_l[TOTAL - 2048..],
        &ref_r[TOTAL - 2048..],
        "p39a final tail",
    );

    assert!(
        held_bow_rms > 0.05,
        "pedal must keep bowed string sustained after key-up (rms={held_bow_rms})"
    );
    assert!(
        bowed_repluck_rms > 0.10,
        "bowed re-pluck must stay active & bounded (rms={bowed_repluck_rms})"
    );
    assert!(
        passive_pluck_attack_rms > 0.05,
        "pedal-release -> passive pluck must attack cleanly (rms={passive_pluck_attack_rms})"
    );
    assert_eq!(
        final_tail_peak, 0.0,
        "post-pedal-release passive pluck must decay to exact 0.0"
    );
}

#[test]
fn p39b_malformed_or_stale_same_frame_release_after_voice_reuse() {
    // Exact host voice-steal token contract for reusing a single `PluckedString` voice slot:
    // Each allocation increments a monotonic `generation: u64` and records `(note, generation)`.
    // Releases MUST present matching `(generation, note)` and finite parameters; any stale,
    // mismatched, duplicate, or malformed release payload is rejected before touching the node!
    struct HostVoiceSlot {
        node: PluckedString,
        generation: u64,
        active_note: Option<u8>,
        rejected_releases: usize,
    }

    impl HostVoiceSlot {
        fn new() -> Self {
            Self {
                node: PluckedString::new(SR, [220.0, 2.0, 0.72, 0.22, 0.12, 0.0, 0.35, 0.85, 0.0]),
                generation: 0,
                active_note: None,
                rejected_releases: 0,
            }
        }

        fn steal_and_start(&mut self, note: u8, hz: f32, bow: f32, vel: f32) -> u64 {
            self.generation += 1;
            self.active_note = Some(note);
            self.node.reset();
            assert!(self.node.set_parameter(0, hz));
            assert!(self.node.set_parameter(5, bow));
            self.node.pluck(vel);
            self.generation
        }

        fn guarded_release(&mut self, token_gen: u64, note: u8, release_bow: f32) -> bool {
            if token_gen != self.generation
                || self.active_note != Some(note)
                || !release_bow.is_finite()
                || release_bow < 0.0
            {
                self.rejected_releases += 1;
                return false;
            }
            self.active_note = None;
            assert!(self.node.set_parameter(5, release_bow));
            true
        }
    }

    // 1. Warm up Gen-1 low bowed note (note 45, A2 = 110 Hz, bow = 0.55) for 0.25 s.
    let mut guarded = HostVoiceSlot::new();
    let gen1 = guarded.steal_and_start(45, 110.0, 0.55, 0.8);
    let mut wl = vec![0.0_f32; 12_000];
    let mut wr = vec![0.0_f32; 12_000];
    guarded.node.process_planar(None, None, [&mut wl, &mut wr]);
    check_bounded(&wl, &wr, "p39b gen1 warmup");

    // 2. Steal slot for Gen-2 bowed note (note 69, A4 = 440 Hz, bow = 0.50).
    let gen2 = guarded.steal_and_start(69, 440.0, 0.50, 0.9);
    assert_eq!(gen2, gen1 + 1);

    // 3. On the EXACT SAME FRAME after Gen-2 starts, bombard the slot with malformed & stale releases:
    //    - stale Gen-1 release for old note 45
    //    - stale Gen-1 release spoofed with Gen-2's note 69
    //    - current Gen-2 release with wrong note 60
    //    - current Gen-2 release with NaN / negative malformed pressure
    assert!(!guarded.guarded_release(gen1, 45, 0.0));
    assert!(!guarded.guarded_release(gen1, 69, 0.0));
    assert!(!guarded.guarded_release(gen2, 60, 0.0));
    assert!(!guarded.guarded_release(gen2, 69, f32::NAN));
    assert!(!guarded.guarded_release(gen2, 69, -0.5));
    assert_eq!(guarded.rejected_releases, 5);
    assert_eq!(guarded.node.target_parameter(5), Some(0.50));

    // Render 24_000 samples (0.5 s) and compare bit-for-bit against an undisturbed fresh Gen-2 voice!
    let mut fresh = HostVoiceSlot::new();
    let _ = fresh.steal_and_start(69, 440.0, 0.50, 0.9);
    let mut gl = vec![0.0_f32; 24_000];
    let mut gr = vec![0.0_f32; 24_000];
    let mut fl = vec![0.0_f32; 24_000];
    let mut fr = vec![0.0_f32; 24_000];
    guarded.node.process_planar(None, None, [&mut gl, &mut gr]);
    fresh.node.process_planar(None, None, [&mut fl, &mut fr]);
    check_bounded(&gl, &gr, "p39b guarded gen2");
    for i in 0..24_000 {
        assert_eq!(
            gl[i].to_bits(),
            fl[i].to_bits(),
            "guarded Gen-2 L drifted at {i}"
        );
        assert_eq!(
            gr[i].to_bits(),
            fr[i].to_bits(),
            "guarded Gen-2 R drifted at {i}"
        );
    }

    // 4. Contrast with UNGUARDED stale release on same frame: zeroes `bowPressure` on Gen-2
    //    prematurely -> Gen-2 decays instead of sustaining (proving why generation gating is mandatory!).
    let mut unguarded = HostVoiceSlot::new();
    let _ = unguarded.steal_and_start(69, 440.0, 0.50, 0.9);
    assert!(unguarded.node.set_parameter(5, 0.0)); // unguarded stale Gen-1 release leaks through!
    let mut ul = vec![0.0_f32; 24_000];
    let mut ur = vec![0.0_f32; 24_000];
    unguarded
        .node
        .process_planar(None, None, [&mut ul, &mut ur]);
    check_bounded(&ul, &ur, "p39b unguarded gen2");
    let guarded_late_rms = rms_stereo(&gl[16_000..], &gr[16_000..]);
    let unguarded_late_rms = rms_stereo(&ul[16_000..], &ur[16_000..]);
    assert!(
        guarded_late_rms > unguarded_late_rms * 1.4,
        "unguarded stale release must visibly collapse Gen-2 sustain vs guarded Gen-2 (guarded={guarded_late_rms}, unguarded={unguarded_late_rms})"
    );

    // 5. Valid Gen-2 release succeeds once; duplicate second release is cleanly rejected!
    assert!(guarded.guarded_release(gen2, 69, 0.0));
    assert!(!guarded.guarded_release(gen2, 69, 0.0));
    assert_eq!(guarded.rejected_releases, 6);
    assert_eq!(guarded.node.target_parameter(5), Some(0.0));
}
