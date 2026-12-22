//! P58a–b + Fallback 2: Live-gesture continuity without voice resets on `Granulator` (seeded
//! density/size modulation) and `PluckedString` (bow pressure + brightness phrase on one held
//! note), explicit missing host-facing API inventory, and quick-source-swap pressure when the
//! bounded retirement tray is full (zero audio-thread drops).
//!
//! Pure upstream example/test evidence: zero DSP/ABI/production changes, synthetic sources only,
//! zero uploaded audio, zero unmonitored listening claims.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use manifold_pack_spectral::granulator::{
    DEFAULT_MAX_SOURCE_FRAMES, DEFAULTS as GRAN_DEFAULTS, Granulator, GranulatorBehavior,
    SharedStereoSource,
};
use manifold_pack_synth::plucked_string::{DEFAULTS as STRING_DEFAULTS, PluckedString};

const SR: f32 = 48_000.0;
const BLOCK: usize = 128;

fn make_harmonic_source(seed_freq: f32) -> SharedStereoSource {
    let frames = 24_000usize;
    let mut pcm = vec![0.0_f32; frames * 2];
    for f in 0..frames {
        let t = f as f32 / SR;
        let s = 0.24 * (2.0 * std::f32::consts::PI * seed_freq * t).sin()
            + 0.12 * (2.0 * std::f32::consts::PI * (seed_freq * 1.5) * t).cos();
        pcm[f * 2] = s;
        pcm[f * 2 + 1] = s * 0.95;
    }
    SharedStereoSource::from_interleaved(&pcm, SR, SR, DEFAULT_MAX_SOURCE_FRAMES)
        .expect("valid harmonic source")
}

fn high_freq_ratio(sig: &[f32]) -> f32 {
    // First-difference energy / signal energy: higher when upper harmonics (brightness) increase.
    let mut diff_e = 0.0_f64;
    let mut sig_e = 0.0_f64;
    for w in sig.windows(2) {
        let d = (w[1] - w[0]) as f64;
        diff_e += d * d;
        sig_e += (w[0] as f64) * (w[0] as f64);
    }
    if sig_e <= 1e-12 {
        0.0
    } else {
        (diff_e / sig_e).sqrt() as f32
    }
}

#[test]
fn p58a_seeded_granular_density_and_size_live_gesture_continuity_without_reset() {
    let source = make_harmonic_source(220.0);
    let run_gesture = |src: SharedStereoSource| -> (Vec<f32>, Vec<f32>, usize, f32) {
        let mut p = GRAN_DEFAULTS;
        p[0] = 45.0; // grainSize ms
        p[1] = 12.0; // density Hz
        p[2] = 0.35;
        p[4] = 0.15;
        p[5] = 1.0;
        p[7] = 0.0; // Hann
        p[8] = 1.0; // Source mode
        p[9] = 0.05;
        p[10] = 0.95;

        let mut gran = Granulator::new_source_only(SR, p, src)
            .expect("gran")
            .with_behavior(GranulatorBehavior {
                reset_seed: Some(0x5801),
                immediate_first_grain: true,
            });

        // 2.0 s = 750 blocks of 128 samples: live gesture modulates `grainSize` (30..240 ms)
        // and `density` (8..48 Hz) continuously via `set_parameter` ONLY — NEVER calling `reset()`.
        let total = 750 * BLOCK;
        let mut out_l = vec![0.0_f32; total];
        let mut out_r = vec![0.0_f32; total];
        let zero = [0.0_f32; BLOCK];
        let mut min_active_after_warmup = usize::MAX;

        for blk in 0..750usize {
            let phase = blk as f32 / 750.0;
            // Smooth triangle/sine gesture arcs: size 65 -> 240 -> 75 ms; density 18 -> 48 -> 18 Hz
            // (minimum overlap 0.065 * 18 = 1.17 > 1.0 so continuous cloud never gaps).
            let size_ms = if phase < 0.5 {
                65.0 + (phase * 2.0) * 175.0
            } else {
                240.0 - ((phase - 0.5) * 2.0) * 165.0
            };
            let density_hz = 33.0 + 15.0 * (2.0 * std::f32::consts::PI * phase * 2.0).sin();
            assert!(gran.set_parameter(0, size_ms));
            assert!(gran.set_parameter(1, density_hz));

            let pos = blk * BLOCK;
            gran.process_planar(
                [&zero, &zero],
                [&mut out_l[pos..pos + BLOCK], &mut out_r[pos..pos + BLOCK]],
            );
            if blk >= 20 {
                min_active_after_warmup = min_active_after_warmup.min(gran.active_grain_count());
            }
        }

        let mut max_step = 0.0_f32;
        for w in out_l.windows(2) {
            max_step = max_step.max((w[1] - w[0]).abs());
        }
        for w in out_r.windows(2) {
            max_step = max_step.max((w[1] - w[0]).abs());
        }
        (out_l, out_r, min_active_after_warmup, max_step)
    };

    let (l1, r1, min_active, max_step) = run_gesture(source.clone());
    let (l2, r2, _, _) = run_gesture(source);

    // 1. Exact seeded determinism across identical live gesture automation.
    assert_eq!(
        l1.iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
        l2.iter().map(|v| v.to_bits()).collect::<Vec<_>>()
    );
    assert_eq!(
        r1.iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
        r2.iter().map(|v| v.to_bits()).collect::<Vec<_>>()
    );
    // 2. Continuous active cloud (never reset or collapsed to 0 active grains) and click-safe step.
    assert!(
        min_active >= 1,
        "live density/size gesture must keep active grains continuous without voice reset (min={min_active})"
    );
    assert!(
        max_step < 0.25,
        "live density/size gesture remained click-safe (max_step={max_step})"
    );
}

#[test]
fn p58b_strings_pressure_and_brightness_live_phrase_continuity_without_reset() {
    // One held A3 (220 Hz) voice driven through a continuous bowPressure + brightness phrase
    // using `set_parameter` ONLY (never calling `reset()`, `pluck()`, or rising `trigger`).
    //
    // Missing host-facing APIs observed directly while building this live gesture:
    // 1. `PluckedString` recomputes `lp_a` (brightness), `bow_pressure`, `freq_hz`, and `level`
    //    once per `process_planar` call (no opt-in per-sample parameter smoothing).
    // 2. `PluckedString` exposes no read-only `is_idle()` / `waveguide_rms()` query for a host
    //    voice allocator to detect natural decay completion without scanning output buffers.
    let mut p = STRING_DEFAULTS;
    p[0] = 220.0;
    p[1] = 2.4;
    p[2] = 0.25; // start dark
    p[5] = 0.20; // soft bow start
    p[7] = 0.85;

    let mut ps = PluckedString::new(SR, p);
    let total_blocks = 1200usize; // 3.2 s @ 128-frame blocks
    let mut out_l = vec![0.0_f32; total_blocks * BLOCK];
    let mut out_r = vec![0.0_f32; total_blocks * BLOCK];

    for blk in 0..total_blocks {
        let t = blk as f32 / total_blocks as f32;
        // Phrase segments (no voice reset anywhere):
        // - 0.00..0.30: dark soft bow (`bowPressure 0.20 -> 0.55`, `brightness = 0.22`)
        // - 0.30..0.60: bright expressive push (`bowPressure = 0.65`, `brightness 0.22 -> 0.92`)
        // - 0.60..0.80: dark diminuendo (`bowPressure 0.65 -> 0.22`, `brightness 0.92 -> 0.20`)
        // - 0.80..1.00: bow lifted (`bowPressure = 0.0`) -> natural waveguide ring decay
        let (bow, bright) = if t < 0.30 {
            (0.20 + (t / 0.30) * 0.35, 0.22)
        } else if t < 0.60 {
            (0.65, 0.22 + ((t - 0.30) / 0.30) * 0.70)
        } else if t < 0.80 {
            let u = (t - 0.60) / 0.20;
            (0.65 - u * 0.43, 0.92 - u * 0.72)
        } else {
            (0.0, 0.20)
        };
        assert!(ps.set_parameter(5, bow));
        assert!(ps.set_parameter(2, bright));

        let pos = blk * BLOCK;
        ps.process_planar(
            None,
            None,
            [&mut out_l[pos..pos + BLOCK], &mut out_r[pos..pos + BLOCK]],
        );
    }

    let rms = |s: &[f32]| -> f32 {
        let e: f64 = s.iter().map(|&v| (v as f64) * (v as f64)).sum();
        (e / s.len().max(1) as f64).sqrt() as f32
    };

    let dark_seg = &out_l[200 * BLOCK..340 * BLOCK];
    let bright_seg = &out_l[580 * BLOCK..710 * BLOCK];
    let tail_end = &out_l[1120 * BLOCK..1200 * BLOCK];

    let dark_rms = rms(dark_seg);
    let bright_rms = rms(bright_seg);
    let tail_rms = rms(tail_end);
    let dark_hf = high_freq_ratio(dark_seg);
    let bright_hf = high_freq_ratio(bright_seg);

    println!(
        "P58b_STRINGS_PHRASE dark=(rms={dark_rms:.4}, hf={dark_hf:.4}) bright=(rms={bright_rms:.4}, hf={bright_hf:.4}) tail_end_rms={tail_rms:.4}"
    );
    assert!(dark_rms > 0.02 && bright_rms > 0.05);
    assert!(
        bright_hf > dark_hf * 1.4,
        "live brightness gesture must audibly shift harmonic tilt (bright_hf={bright_hf:.4} vs dark_hf={dark_hf:.4})"
    );
    assert!(
        tail_rms < bright_rms * 0.5,
        "lifting bowPressure to 0.0 decays smoothly without voice reset"
    );
    assert!(
        out_l
            .iter()
            .chain(&out_r)
            .all(|&v| v.is_finite() && v.abs() <= 4.0)
    );
}

/// Bounded lock-free-style retirement tray (`capacity = 4`) demonstrating how a real-time host
/// MUST refuse incoming `SharedStereoSource` swaps BEFORE calling `try_install_shared_source`
/// when the retirement tray is full, preventing ANY `Arc` drop on the audio thread!
struct BoundedRetirementTray {
    slots: Vec<Option<SharedStereoSource>>,
    len: usize,
}

impl BoundedRetirementTray {
    fn new(capacity: usize) -> Self {
        Self {
            slots: (0..capacity).map(|_| None).collect(),
            len: 0,
        }
    }

    fn has_room(&self) -> bool {
        self.len < self.slots.len()
    }

    fn push_retired(&mut self, old: SharedStereoSource) -> Result<(), SharedStereoSource> {
        if !self.has_room() {
            return Err(old);
        }
        let idx = self.len;
        self.slots[idx] = Some(old);
        self.len += 1;
        Ok(())
    }

    /// Runs strictly OFF the audio thread to reclaim retired sources.
    fn drain_off_thread(&mut self, dropped_counter: &AtomicUsize) -> usize {
        let mut reclaimed = 0usize;
        for slot in &mut self.slots[..self.len] {
            if let Some(src) = slot.take() {
                drop(src);
                dropped_counter.fetch_add(1, Ordering::Relaxed);
                reclaimed += 1;
            }
        }
        self.len = 0;
        reclaimed
    }
}

#[test]
fn p58_fallback2_quick_source_swap_pressure_at_full_retirement_tray() {
    let initial = make_harmonic_source(220.0);
    let mut p = GRAN_DEFAULTS;
    p[0] = 60.0;
    p[1] = 24.0;
    p[5] = 1.0;
    p[8] = 1.0;
    let mut gran = Granulator::new_source_only(SR, p, initial)
        .expect("gran")
        .with_behavior(GranulatorBehavior {
            reset_seed: Some(0x58F2),
            immediate_first_grain: true,
        });

    let mut tray = BoundedRetirementTray::new(4);
    let off_thread_drops = Arc::new(AtomicUsize::new(0));
    let mut host_rejected_returns = Vec::new();
    let zero = [0.0_f32; BLOCK];
    let mut ol = [0.0_f32; BLOCK];
    let mut or = [0.0_f32; BLOCK];

    // Hammer 12 rapid source swaps while the off-thread collector is stalled:
    // - First 4 swaps succeed and push previous sources into the 4-slot retirement tray.
    // - Swaps 5..=12 see `!tray.has_room()` and refuse BEFORE mutating `gran`, returning the
    //   incoming `SharedStereoSource` back to the non-RT host queue (ZERO audio-thread drops!).
    let mut accepted = 0usize;
    let mut backpressured = 0usize;
    for i in 0..12usize {
        let candidate = make_harmonic_source(240.0 + i as f32 * 25.0);
        if tray.has_room() {
            // Keep a sentinel check: returned `prev` must still have strong_count == 1 (now owned
            // by the tray, never dropped on audio thread!).
            let prev = gran
                .try_install_shared_source(candidate)
                .expect("valid swap");
            if let Some(old) = prev {
                assert_eq!(old.strong_count(), 1);
                assert!(tray.push_retired(old).is_ok());
            }
            accepted += 1;
        } else {
            // Refuse swap cleanly without touching audio-thread state; return candidate to host.
            host_rejected_returns.push(candidate);
            backpressured += 1;
        }
        gran.process_planar([&zero, &zero], [&mut ol, &mut or]);
        assert!(ol.iter().chain(&or).all(|&v| v.is_finite()));
    }

    assert_eq!(accepted, 4);
    assert_eq!(backpressured, 8);
    assert_eq!(tray.len, 4);
    assert_eq!(off_thread_drops.load(Ordering::Relaxed), 0);

    // Off-thread collector drains retirement tray + host drops rejected candidates off-thread.
    let reclaimed = tray.drain_off_thread(&off_thread_drops);
    assert_eq!(reclaimed, 4);
    assert_eq!(off_thread_drops.load(Ordering::Relaxed), 4);
    drop(host_rejected_returns);

    // Next swap now succeeds immediately once tray has room again!
    let next_src = make_harmonic_source(523.25);
    let prev = gran
        .try_install_shared_source(next_src)
        .expect("swap resumes after drain");
    assert!(prev.is_some());
    assert!(tray.push_retired(prev.unwrap()).is_ok());
    assert_eq!(tray.drain_off_thread(&off_thread_drops), 1);
}
