//! P83: Demonstrate exact bit-for-bit repeatability from interrupted key / MIDI panic / restart
//! across Call (`PluckedString`), Bowed Response (`PluckedString`), and Granular Reply
//! (`Granulator`), explicitly enforcing `bowPressure -> 0.0` before `reset()` and
//! `Granulator::reset_to(init_params)` so post-panic silence is exact `0.0` and post-restart
//! playback is bit-identical to a fresh cold render.
//!
//! Pure upstream example/test evidence: zero production/DSP/ABI/pin changes, synthetic media
//! only, zero uploaded audio, zero unmonitored listening claims.

use manifold_pack_spectral::granulator::{
    DEFAULT_MAX_SOURCE_FRAMES, DEFAULTS as GRAN_DEFAULTS, Granulator, GranulatorBehavior,
    SharedStereoSource,
};
use manifold_pack_synth::plucked_string::{DEFAULTS as STRING_DEFAULTS, PluckedString};

const SR: f32 = 48_000.0;
const BLOCK: usize = 128;

fn make_source() -> SharedStereoSource {
    let frames = 16_200usize;
    let mut pcm = vec![0.0_f32; frames * 2];
    for f in 0..frames {
        let t = f as f32 / SR;
        let s = 0.25 * (2.0 * std::f32::consts::PI * 293.66 * t).sin() * (-t * 3.0).exp();
        pcm[f * 2] = s;
        pcm[f * 2 + 1] = s * 0.94;
    }
    SharedStereoSource::from_interleaved(&pcm, SR, SR, DEFAULT_MAX_SOURCE_FRAMES)
        .expect("valid source")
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

struct PhraseRig {
    call: PluckedString,
    resp: PluckedString,
    gran: Granulator,
    call_init: [f32; 9],
    resp_init: [f32; 9],
    gran_init: [f32; 11],
}

impl PhraseRig {
    fn new(src: SharedStereoSource) -> Self {
        let mut call_init = STRING_DEFAULTS;
        call_init[1] = 1.1;
        call_init[2] = 0.74;
        call_init[5] = 0.0;
        call_init[7] = 0.84;

        let mut resp_init = STRING_DEFAULTS;
        resp_init[1] = 2.6;
        resp_init[2] = 0.58;
        resp_init[5] = 0.0; // idle until note-on
        resp_init[7] = 0.82;

        let mut gran_init = GRAN_DEFAULTS;
        gran_init[0] = 64.0;
        gran_init[1] = 32.0;
        gran_init[2] = 0.25;
        gran_init[3] = 12.0;
        gran_init[4] = 0.14;
        gran_init[5] = 1.0;
        gran_init[7] = 0.0;
        gran_init[8] = 1.0;
        gran_init[9] = 0.0;
        gran_init[10] = 1.0;

        let call = PluckedString::new(SR, call_init);
        let resp = PluckedString::new(SR, resp_init);
        let gran = Granulator::new_source_only(SR, gran_init, src)
            .expect("gran")
            .with_behavior(GranulatorBehavior {
                reset_seed: Some(12345),
                immediate_first_grain: false,
            });
        Self {
            call,
            resp,
            gran,
            call_init,
            resp_init,
            gran_init,
        }
    }

    /// Authoritative MIDI Panic / Hard-Stop sequence:
    /// 1. Explicitly zero `bowPressure` (`param 5 = 0.0`) on bowed `PluckedString` BEFORE `reset()`
    ///    so stick-slip excitation cannot re-trigger after `reset()`!
    /// 2. Restore initial 7-key / 9-param defaults + `reset()` on every string voice.
    /// 3. Call `gran.reset_to(self.gran_init)` (restores target params + clears grains + rewinds PRNG).
    fn panic_and_restore_initial(&mut self) {
        assert!(self.resp.set_parameter(5, 0.0));
        for (id, &val) in self.call_init.iter().enumerate() {
            assert!(self.call.set_parameter(id as u32, val));
        }
        for (id, &val) in self.resp_init.iter().enumerate() {
            assert!(self.resp.set_parameter(id as u32, val));
        }
        self.call.reset();
        self.resp.reset();
        self.gran.reset_to(self.gran_init);
    }

    fn render_phrase(&mut self, frames: usize, active_gran: bool) -> (Vec<f32>, Vec<f32>) {
        let mut ml = vec![0.0_f32; frames];
        let mut mr = vec![0.0_f32; frames];
        let z = [0.0_f32; BLOCK];
        let mut cl = [0.0_f32; BLOCK];
        let mut cr = [0.0_f32; BLOCK];
        let mut rl = [0.0_f32; BLOCK];
        let mut rr = [0.0_f32; BLOCK];
        let mut gl = [0.0_f32; BLOCK];
        let mut gr = [0.0_f32; BLOCK];
        let mut pos = 0usize;

        while pos < frames {
            let step = BLOCK.min(frames - pos);
            if pos == 0 {
                assert!(self.call.set_parameter(0, 146.83));
                self.call.pluck(0.9);
            }
            if pos == 12_032 {
                assert!(self.resp.set_parameter(0, 220.0));
                assert!(self.resp.set_parameter(5, 0.48));
            }
            if pos == 24_064 && active_gran {
                assert!(self.gran.set_parameter(2, 0.55));
            }
            if pos == 36_096 {
                assert!(self.resp.set_parameter(5, 0.0));
            }

            self.call
                .process_planar(None, None, [&mut cl[..step], &mut cr[..step]]);
            self.resp
                .process_planar(None, None, [&mut rl[..step], &mut rr[..step]]);
            if active_gran && pos >= 12_032 {
                self.gran
                    .process_planar([&z[..step], &z[..step]], [&mut gl[..step], &mut gr[..step]]);
            } else {
                gl[..step].fill(0.0);
                gr[..step].fill(0.0);
            }
            for i in 0..step {
                ml[pos + i] = cl[i] * 0.5 + rl[i] * 0.6 + gl[i] * 0.4;
                mr[pos + i] = cr[i] * 0.5 + rr[i] * 0.6 + gr[i] * 0.4;
            }
            pos += step;
        }
        (ml, mr)
    }
}

#[test]
fn p83_interrupted_key_panic_zero_pressure_reset_and_bit_exact_restart() {
    let src = make_source();
    let full_len = 48_000usize; // 1.0 s phrase

    // 1. Fresh pristine baseline render.
    let mut fresh = PhraseRig::new(src.clone());
    let (fresh_l, fresh_r) = fresh.render_phrase(full_len, true);
    let fresh_hash = fnv1a_stereo(&fresh_l, &fresh_r);

    // 2. Dirty rig: interrupt right in the middle of an active bowed note + shifted granular
    //    position (`frame 28_032`, where `bowPressure == 0.48` and `gran.position == 0.55`),
    //    fire MIDI Panic (`panic_and_restore_initial`), verify exact `0.0` silence across 4,096
    //    post-panic frames, then restart from frame 0!
    let mut dirty = PhraseRig::new(src);
    let _interrupted = dirty.render_phrase(28_032, true);
    dirty.panic_and_restore_initial();

    // Post-panic silence proof: 4,096 frames with zero triggers MUST emit exact `0.0` (proving
    // zero bow re-excitation from stale `bowPressure` and zero lingering active grains!).
    let z = [0.0_f32; BLOCK];
    let mut cl = [0.0_f32; BLOCK];
    let mut cr = [0.0_f32; BLOCK];
    let mut rl = [0.0_f32; BLOCK];
    let mut rr = [0.0_f32; BLOCK];
    for _ in 0..(4096 / BLOCK) {
        dirty.call.process_planar(None, None, [&mut cl, &mut cr]);
        dirty.resp.process_planar(None, None, [&mut rl, &mut rr]);
        assert!(cl.iter().chain(&cr).all(|&v| v == 0.0));
        assert!(rl.iter().chain(&rr).all(|&v| v == 0.0));
        assert_eq!(dirty.gran.active_grain_count(), 0);
        let _ = z;
    }

    // Re-run full phrase after panic -> MUST match pristine fresh render BIT-FOR-BIT!
    let (restarted_l, restarted_r) = dirty.render_phrase(full_len, true);
    let restarted_hash = fnv1a_stereo(&restarted_l, &restarted_r);

    // Second consecutive panic + restart cycle confirms idempotent repeatability!
    dirty.panic_and_restore_initial();
    let (restarted2_l, restarted2_r) = dirty.render_phrase(full_len, true);
    let restarted2_hash = fnv1a_stereo(&restarted2_l, &restarted2_r);

    println!(
        "P83_PANIC_RESTART fresh={fresh_hash:#018x} restart1={restarted_hash:#018x} restart2={restarted2_hash:#018x}"
    );
    assert_eq!(fresh_hash, restarted_hash);
    assert_eq!(fresh_hash, restarted2_hash);
}
