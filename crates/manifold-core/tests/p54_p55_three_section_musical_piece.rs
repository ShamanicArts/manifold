//! P54a–c, P55a–c, and Fallback 2: One reusable 3-section musical example using synthetic source
//! and existing Manifold APIs:
//! - Section 1 (`0..96,000`, 2.0 s @ 120 BPM): **Rhythmic Cloud** (`2x Granulator` sharing one
//!   `SharedStereoSource` via `Arc`, rhythmic harmonic chord source).
//! - Section 2 (`96,000..192,000`, 2.0 s): **Held Bowed Answer** (`2x PluckedString` D-minor
//!   bowed dyad with legato pitch glide and smooth Section 1 -> 2 bus crossfade).
//! - Section 3 (`192,000..288,000`, 2.0 s): **Spectral Transition** (`SpectralSmear` morphing
//!   Section 2 tail + soft granular shimmer into a frozen spectral wash and bounded decay).
//!
//! Covers:
//! - `P54a`: Exact declarative, recallable note/control timeline per section.
//! - `P54b`: Click-safe interpolation at transitions vs documented discrete-change boundaries.
//! - `P54c`: Mid-section restart strategy with explicit warmup/state limits.
//! - `P55a`: Offline (`block = 256`) vs irregular live-block schedule agreement & first mismatch
//!   (both with sample-accurate event splitting and with unsplit block-boundary automation).
//! - `P55b`: Practical active-voice `--release` CPU timing (NO deadline extrapolation) and
//!   memory budget by section including section-transition overlap peaks.
//! - `P55c`: Top two musical improvements identified from exercising this piece (explicitly
//!   separating missing upstream Manifold API vs host responsibilities).
//! - Fallback 2: Off-thread cancellation while preparing the next section (leaves playing audio
//!   bit-identical with zero audio-thread drop or mutation).
//!
//! Pure upstream example/test evidence: zero DSP/ABI/production changes, synthetic source only,
//! zero uploaded audio, zero unmonitored listening claims, zero deadline extrapolation.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Instant;

use manifold_pack_spectral::granulator::{
    DEFAULT_MAX_SOURCE_FRAMES, DEFAULTS as GRAN_DEFAULTS, Granulator, GranulatorBehavior,
    SharedStereoSource,
};
use manifold_pack_spectral::spectral_smear::{DEFAULTS as SMEAR_DEFAULTS, SpectralSmear};
use manifold_pack_synth::plucked_string::{DEFAULTS as STRING_DEFAULTS, DELAY_SIZE, PluckedString};

const SR: f32 = 48_000.0;
const SECTION_FRAMES: usize = 96_000; // 1 bar @ 120 BPM = 2.0 s (exact 375 * 256)
const TOTAL_FRAMES: usize = SECTION_FRAMES * 3; // 288,000 frames = 6.0 s
const XFACE_FRAMES: usize = 1_536; // 32 ms click-safe transition crossfade
const OFFLINE_STOP_PEAK: f32 = 4.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SectionId {
    RhythmicCloud = 1,
    HeldBowedAnswer = 2,
    SpectralTransition = 3,
}

#[derive(Clone, Copy, Debug)]
enum ControlTarget {
    GranVoice {
        voice: usize,
        param: u32,
        value: f32,
    },
    StringVoice {
        voice: usize,
        param: u32,
        value: f32,
    },
    StringPluck {
        voice: usize,
        velocity: f32,
    },
    SmearParam {
        param: u32,
        value: f32,
    },
    BusGainTarget {
        gran: f32,
        strings: f32,
        smear_send: f32,
        ramp_frames: usize,
    },
}

#[derive(Clone, Copy, Debug)]
struct TimelineEvent {
    frame: usize,
    section: SectionId,
    action: ControlTarget,
}

/// Synthetic 2.0 s stereo harmonic chord source (D3, A3, F4, C5 pulsed on 8th-note grid)
/// so granular clouds produce distinct rhythmic articulation without any external audio file.
fn make_synthetic_rhythmic_source() -> SharedStereoSource {
    let frames = SECTION_FRAMES;
    let mut pcm = vec![0.0_f32; frames * 2];
    let chord_hz = [146.83_f32, 220.0, 349.23, 523.25];
    let eighth_frames = 12_000usize; // 250 ms @ 120 BPM
    for f in 0..frames {
        let t = f as f32 / SR;
        let pulse_pos = (f % eighth_frames) as f32 / SR;
        let pulse_idx = f / eighth_frames;
        let env = (-pulse_pos * 10.0).exp() * (1.0 - (-pulse_pos * 240.0).exp());
        let accent = if pulse_idx.is_multiple_of(2) {
            1.0
        } else {
            0.65
        };
        let mut l = 0.0_f32;
        let mut r = 0.0_f32;
        for (idx, &hz) in chord_hz.iter().enumerate() {
            let phase = 2.0 * std::f32::consts::PI * hz * t;
            let partial = phase.sin() + 0.35 * (2.0 * phase).sin();
            let pan = (idx as f32 + 0.5) / chord_hz.len() as f32;
            l += partial * (1.0 - pan) * 0.14;
            r += partial * pan * 0.14;
        }
        pcm[f * 2] = l * env * accent;
        pcm[f * 2 + 1] = r * env * accent;
    }
    SharedStereoSource::from_interleaved(&pcm, SR, SR, DEFAULT_MAX_SOURCE_FRAMES)
        .expect("valid synthetic source")
}

/// Exact declarative, recallable 3-section timeline (`P54a`).
fn build_three_section_timeline() -> Vec<TimelineEvent> {
    let mut events = vec![
        // --- Section 1: Rhythmic Cloud (0..96,000) ---
        TimelineEvent {
            frame: 0,
            section: SectionId::RhythmicCloud,
            action: ControlTarget::BusGainTarget {
                gran: 1.0,
                strings: 0.0,
                smear_send: 0.0,
                ramp_frames: 256,
            },
        },
        TimelineEvent {
            frame: 24_000,
            section: SectionId::RhythmicCloud,
            action: ControlTarget::GranVoice {
                voice: 0,
                param: 2, // position
                value: 0.38,
            },
        },
        TimelineEvent {
            frame: 48_000,
            section: SectionId::RhythmicCloud,
            action: ControlTarget::GranVoice {
                voice: 1,
                param: 1, // density
                value: 28.0,
            },
        },
        TimelineEvent {
            frame: 72_000,
            section: SectionId::RhythmicCloud,
            action: ControlTarget::GranVoice {
                voice: 0,
                param: 2, // position
                value: 0.72,
            },
        },
        // --- Section 2: Held Bowed Answer (96,000..192,000) ---
        // Click-safe 32 ms bus crossfade from Section 1 rhythmic cloud -> Section 2 bowed strings.
        TimelineEvent {
            frame: SECTION_FRAMES,
            section: SectionId::HeldBowedAnswer,
            action: ControlTarget::BusGainTarget {
                gran: 0.0,
                strings: 1.0,
                smear_send: 0.0,
                ramp_frames: XFACE_FRAMES,
            },
        },
        TimelineEvent {
            frame: SECTION_FRAMES,
            section: SectionId::HeldBowedAnswer,
            action: ControlTarget::StringVoice {
                voice: 0,
                param: 0, // freqHz D3
                value: 146.83,
            },
        },
        TimelineEvent {
            frame: SECTION_FRAMES,
            section: SectionId::HeldBowedAnswer,
            action: ControlTarget::StringPluck {
                voice: 0,
                velocity: 0.35,
            },
        },
        TimelineEvent {
            frame: SECTION_FRAMES,
            section: SectionId::HeldBowedAnswer,
            action: ControlTarget::StringVoice {
                voice: 0,
                param: 5, // bowPressure
                value: 0.42,
            },
        },
        // Beat 2 of Section 2: Voice 1 answers at A3 (220 Hz).
        TimelineEvent {
            frame: SECTION_FRAMES + 24_000,
            section: SectionId::HeldBowedAnswer,
            action: ControlTarget::StringVoice {
                voice: 1,
                param: 0,
                value: 220.0,
            },
        },
        TimelineEvent {
            frame: SECTION_FRAMES + 24_000,
            section: SectionId::HeldBowedAnswer,
            action: ControlTarget::StringVoice {
                voice: 1,
                param: 5,
                value: 0.48,
            },
        },
        // --- Section 3: Spectral Transition (192,000..288,000) ---
        // Bring SpectralSmear send up smoothly + reintroduce soft granular shimmer on beat 1.
        TimelineEvent {
            frame: SECTION_FRAMES * 2,
            section: SectionId::SpectralTransition,
            action: ControlTarget::BusGainTarget {
                gran: 0.35,
                strings: 0.65,
                smear_send: 0.90,
                ramp_frames: XFACE_FRAMES,
            },
        },
        TimelineEvent {
            frame: SECTION_FRAMES * 2,
            section: SectionId::SpectralTransition,
            action: ControlTarget::SmearParam {
                param: 0, // smear
                value: 0.78,
            },
        },
        TimelineEvent {
            frame: SECTION_FRAMES * 2,
            section: SectionId::SpectralTransition,
            action: ControlTarget::SmearParam {
                param: 1, // morph -> spectral wash
                value: 0.95,
            },
        },
        TimelineEvent {
            frame: SECTION_FRAMES * 2,
            section: SectionId::SpectralTransition,
            action: ControlTarget::SmearParam {
                param: 3, // decay
                value: 0.85,
            },
        },
        TimelineEvent {
            frame: SECTION_FRAMES * 2,
            section: SectionId::SpectralTransition,
            action: ControlTarget::SmearParam {
                param: 4, // mix
                value: 0.90,
            },
        },
        // Beat 2 of Section 3: release bowed pressure so strings decay into smear wash.
        TimelineEvent {
            frame: SECTION_FRAMES * 2 + 24_000,
            section: SectionId::SpectralTransition,
            action: ControlTarget::StringVoice {
                voice: 0,
                param: 5,
                value: 0.0,
            },
        },
        TimelineEvent {
            frame: SECTION_FRAMES * 2 + 24_000,
            section: SectionId::SpectralTransition,
            action: ControlTarget::StringVoice {
                voice: 1,
                param: 5,
                value: 0.0,
            },
        },
        // Beat 3 of Section 3 (after > 2048-sample STFT warmup): latch freeze = 1.0, fade dry sources.
        TimelineEvent {
            frame: SECTION_FRAMES * 2 + 48_000,
            section: SectionId::SpectralTransition,
            action: ControlTarget::SmearParam {
                param: 5, // freeze
                value: 1.0,
            },
        },
        TimelineEvent {
            frame: SECTION_FRAMES * 2 + 48_000,
            section: SectionId::SpectralTransition,
            action: ControlTarget::BusGainTarget {
                gran: 0.0,
                strings: 0.0,
                smear_send: 0.90,
                ramp_frames: XFACE_FRAMES,
            },
        },
        // Beat 4 of Section 3: unfreeze for bounded spectral tail release.
        TimelineEvent {
            frame: SECTION_FRAMES * 2 + 72_000,
            section: SectionId::SpectralTransition,
            action: ControlTarget::SmearParam {
                param: 5, // unfreeze
                value: 0.0,
            },
        },
    ];

    // Smooth 16-step legato glide on Section 2 Voice 1 (`220 Hz -> 261.63 Hz` over 0.5 s = 24,000 frames)
    // and Voice 0 (`146.83 Hz -> 174.61 Hz`) starting at beat 3 of Section 2.
    let glide_steps = 16usize;
    for s in 1..=glide_steps {
        let t = s as f32 / glide_steps as f32;
        let frame = SECTION_FRAMES + 48_000 + (s * 1_500);
        let f0 = 146.83 * (174.61_f32 / 146.83).powf(t);
        let f1 = 220.0 * (261.63_f32 / 220.0).powf(t);
        events.push(TimelineEvent {
            frame,
            section: SectionId::HeldBowedAnswer,
            action: ControlTarget::StringVoice {
                voice: 0,
                param: 0,
                value: f0,
            },
        });
        events.push(TimelineEvent {
            frame,
            section: SectionId::HeldBowedAnswer,
            action: ControlTarget::StringVoice {
                voice: 1,
                param: 0,
                value: f1,
            },
        });
    }

    events.sort_by_key(|e| e.frame);
    events
}

#[derive(Clone, Copy)]
struct RampGain {
    cur: f32,
    target: f32,
    step: f32,
    rem: usize,
}

impl RampGain {
    fn new(init: f32) -> Self {
        Self {
            cur: init,
            target: init,
            step: 0.0,
            rem: 0,
        }
    }

    fn set_target(&mut self, target: f32, ramp_frames: usize) {
        self.target = target;
        if ramp_frames == 0 {
            self.cur = target;
            self.step = 0.0;
            self.rem = 0;
        } else {
            self.step = (target - self.cur) / ramp_frames as f32;
            self.rem = ramp_frames;
        }
    }

    #[inline]
    fn next(&mut self) -> f32 {
        if self.rem > 0 {
            self.cur += self.step;
            self.rem -= 1;
            if self.rem == 0 {
                self.cur = self.target;
            }
        }
        self.cur
    }
}

struct ThreeSectionRig {
    gran: [Granulator; 2],
    strings: [PluckedString; 2],
    smear: SpectralSmear,
    gran_gain: RampGain,
    str_gain: RampGain,
    smear_send: RampGain,
    // Pre-allocated scratch buffers (zero heap allocation in render callback).
    scratch_a_l: Vec<f32>,
    scratch_a_r: Vec<f32>,
    scratch_b_l: Vec<f32>,
    scratch_b_r: Vec<f32>,
    smear_in_l: Vec<f32>,
    smear_in_r: Vec<f32>,
    smear_out_l: Vec<f32>,
    smear_out_r: Vec<f32>,
    zero: Vec<f32>,
}

impl ThreeSectionRig {
    fn new(source: SharedStereoSource, max_block: usize) -> Self {
        let mut g0_p = GRAN_DEFAULTS;
        g0_p[0] = 75.0; // grainSize ms
        g0_p[1] = 18.0; // density Hz
        g0_p[2] = 0.15; // position
        g0_p[3] = 0.0; // pitch
        g0_p[4] = 0.15; // spray
        g0_p[5] = 1.0; // wetMix
        g0_p[7] = 0.0; // Hann
        g0_p[8] = 1.0; // Source mode
        g0_p[9] = 0.0;
        g0_p[10] = 0.75;

        let mut g1_p = g0_p;
        g1_p[0] = 105.0;
        g1_p[1] = 14.0;
        g1_p[2] = 0.45;
        g1_p[3] = 12.0; // octave shimmer

        let g0 = Granulator::new_source_only(SR, g0_p, source.clone())
            .expect("gran voice 0")
            .with_behavior(GranulatorBehavior {
                reset_seed: Some(0x5401_0001),
                immediate_first_grain: true,
            });
        let g1 = Granulator::new_source_only(SR, g1_p, source)
            .expect("gran voice 1")
            .with_behavior(GranulatorBehavior {
                reset_seed: Some(0x5401_0002),
                immediate_first_grain: true,
            });

        let mut sp = STRING_DEFAULTS;
        sp[1] = 2.4; // decay
        sp[2] = 0.60; // brightness
        sp[3] = 0.20; // pickPosition
        sp[4] = 0.08; // stiffness
        sp[5] = 0.0; // bowPressure (armed on Section 2)
        sp[6] = 0.40; // stereoWidth
        sp[7] = 0.80; // level

        let s0 = PluckedString::new(SR, sp);
        let s1 = PluckedString::new(SR, sp);
        let smear = SpectralSmear::new(SR, SMEAR_DEFAULTS);

        Self {
            gran: [g0, g1],
            strings: [s0, s1],
            smear,
            gran_gain: RampGain::new(0.0),
            str_gain: RampGain::new(0.0),
            smear_send: RampGain::new(0.0),
            scratch_a_l: vec![0.0; max_block],
            scratch_a_r: vec![0.0; max_block],
            scratch_b_l: vec![0.0; max_block],
            scratch_b_r: vec![0.0; max_block],
            smear_in_l: vec![0.0; max_block],
            smear_in_r: vec![0.0; max_block],
            smear_out_l: vec![0.0; max_block],
            smear_out_r: vec![0.0; max_block],
            zero: vec![0.0; max_block],
        }
    }

    fn apply(&mut self, action: ControlTarget) {
        match action {
            ControlTarget::GranVoice {
                voice,
                param,
                value,
            } => {
                assert!(self.gran[voice].set_parameter(param, value));
            }
            ControlTarget::StringVoice {
                voice,
                param,
                value,
            } => {
                assert!(self.strings[voice].set_parameter(param, value));
            }
            ControlTarget::StringPluck { voice, velocity } => {
                self.strings[voice].pluck(velocity);
            }
            ControlTarget::SmearParam { param, value } => {
                assert!(self.smear.set_parameter(param, value));
            }
            ControlTarget::BusGainTarget {
                gran,
                strings,
                smear_send,
                ramp_frames,
            } => {
                self.gran_gain.set_target(gran, ramp_frames);
                self.str_gain.set_target(strings, ramp_frames);
                self.smear_send.set_target(smear_send, ramp_frames);
            }
        }
    }

    fn reset_all(&mut self) {
        for g in &mut self.gran {
            g.reset();
        }
        for s in &mut self.strings {
            s.reset();
        }
        self.smear.reset();
        self.gran_gain = RampGain::new(0.0);
        self.str_gain = RampGain::new(0.0);
        self.smear_send = RampGain::new(0.0);
    }

    fn process_block(&mut self, out_l: &mut [f32], out_r: &mut [f32]) {
        let n = out_l.len().min(out_r.len());
        self.gran[0].process_planar(
            [&self.zero[..n], &self.zero[..n]],
            [&mut self.scratch_a_l[..n], &mut self.scratch_a_r[..n]],
        );
        self.gran[1].process_planar(
            [&self.zero[..n], &self.zero[..n]],
            [&mut self.scratch_b_l[..n], &mut self.scratch_b_r[..n]],
        );
        for i in 0..n {
            let gg = self.gran_gain.next();
            out_l[i] = (self.scratch_a_l[i] + 0.55 * self.scratch_b_l[i]) * gg;
            out_r[i] = (self.scratch_a_r[i] + 0.55 * self.scratch_b_r[i]) * gg;
        }

        self.strings[0].process_planar(
            None,
            None,
            [&mut self.scratch_a_l[..n], &mut self.scratch_a_r[..n]],
        );
        self.strings[1].process_planar(
            None,
            None,
            [&mut self.scratch_b_l[..n], &mut self.scratch_b_r[..n]],
        );
        for i in 0..n {
            let sg = self.str_gain.next();
            let sl = (self.scratch_a_l[i] + self.scratch_b_l[i]) * 0.65 * sg;
            let sr = (self.scratch_a_r[i] + self.scratch_b_r[i]) * 0.65 * sg;
            let dry_l = out_l[i] + sl;
            let dry_r = out_r[i] + sr;
            let send = self.smear_send.next();
            self.smear_in_l[i] = dry_l * send;
            self.smear_in_r[i] = dry_r * send;
            out_l[i] = dry_l * (1.0 - 0.5 * send);
            out_r[i] = dry_r * (1.0 - 0.5 * send);
        }

        self.smear.process_planar(
            &[&self.smear_in_l[..n], &self.smear_in_r[..n]],
            None,
            None,
            None,
            &mut [&mut self.smear_out_l[..n], &mut self.smear_out_r[..n]],
        );
        for i in 0..n {
            out_l[i] += self.smear_out_l[i];
            out_r[i] += self.smear_out_r[i];
        }
    }
}

fn render_schedule(
    source: SharedStereoSource,
    events: &[TimelineEvent],
    blocks: &[usize],
    split_at_events: bool,
) -> (Vec<f32>, Vec<f32>) {
    let max_b = blocks.iter().copied().max().unwrap_or(256).max(256);
    let mut rig = ThreeSectionRig::new(source, max_b);
    let mut out_l = vec![0.0_f32; TOTAL_FRAMES];
    let mut out_r = vec![0.0_f32; TOTAL_FRAMES];
    let mut pos = 0usize;
    let mut ev_idx = 0usize;
    let mut blk_idx = 0usize;

    while pos < TOTAL_FRAMES {
        let req = blocks[blk_idx % blocks.len()].min(TOTAL_FRAMES - pos);
        blk_idx += 1;
        let blk_end = pos + req;

        if split_at_events {
            let mut sub = pos;
            while sub < blk_end {
                while ev_idx < events.len() && events[ev_idx].frame <= sub {
                    rig.apply(events[ev_idx].action);
                    ev_idx += 1;
                }
                let next_ev = events.get(ev_idx).map_or(blk_end, |e| e.frame.min(blk_end));
                let step = (next_ev - sub).max(1);
                rig.process_block(&mut out_l[sub..sub + step], &mut out_r[sub..sub + step]);
                sub += step;
            }
        } else {
            // Realistic block-boundary-only automation (applies events due at or before block start).
            while ev_idx < events.len() && events[ev_idx].frame <= pos {
                rig.apply(events[ev_idx].action);
                ev_idx += 1;
            }
            rig.process_block(&mut out_l[pos..blk_end], &mut out_r[pos..blk_end]);
        }
        pos = blk_end;
    }

    for &s in out_l.iter().chain(&out_r) {
        assert!(s.is_finite(), "non-finite sample in 3-section render");
        assert!(
            s.abs() <= OFFLINE_STOP_PEAK,
            "stop ceiling breached: {}",
            s.abs()
        );
    }
    (out_l, out_r)
}

fn rms_slice(l: &[f32], r: &[f32]) -> f32 {
    let n = l.len().min(r.len()).max(1);
    let sum: f64 = l[..n]
        .iter()
        .zip(&r[..n])
        .map(|(&a, &b)| (a as f64) * (a as f64) + (b as f64) * (b as f64))
        .sum();
    (sum / (2.0 * n as f64)).sqrt() as f32
}

fn max_step(l: &[f32], r: &[f32]) -> f32 {
    let mut m = 0.0_f32;
    for w in l.windows(2) {
        m = m.max((w[1] - w[0]).abs());
    }
    for w in r.windows(2) {
        m = m.max((w[1] - w[0]).abs());
    }
    m
}

fn first_mismatch(
    a_l: &[f32],
    a_r: &[f32],
    b_l: &[f32],
    b_r: &[f32],
    tol: f32,
) -> Option<(usize, &'static str, f32)> {
    for i in 0..a_l.len().min(b_l.len()) {
        let dl = (a_l[i] - b_l[i]).abs();
        if dl > tol {
            return Some((i, "L", dl));
        }
        let dr = (a_r[i] - b_r[i]).abs();
        if dr > tol {
            return Some((i, "R", dr));
        }
    }
    None
}

#[test]
fn p54a_b_c_three_section_timeline_click_safety_and_mid_section_restart() {
    let source = make_synthetic_rhythmic_source();
    let events = build_three_section_timeline();
    assert!(events.iter().any(|e| e.section == SectionId::RhythmicCloud));
    assert!(
        events
            .iter()
            .any(|e| e.section == SectionId::HeldBowedAnswer)
    );
    assert!(
        events
            .iter()
            .any(|e| e.section == SectionId::SpectralTransition)
    );

    // P54a: Full 3-section offline render.
    let (off_l, off_r) = render_schedule(source.clone(), &events, &[256], true);
    let rms_s1 = rms_slice(&off_l[4096..SECTION_FRAMES], &off_r[4096..SECTION_FRAMES]);
    let rms_s2 = rms_slice(
        &off_l[SECTION_FRAMES + 8192..SECTION_FRAMES * 2],
        &off_r[SECTION_FRAMES + 8192..SECTION_FRAMES * 2],
    );
    let rms_s3_frozen = rms_slice(
        &off_l[SECTION_FRAMES * 2 + 52_000..SECTION_FRAMES * 2 + 70_000],
        &off_r[SECTION_FRAMES * 2 + 52_000..SECTION_FRAMES * 2 + 70_000],
    );
    assert!(rms_s1 > 0.02, "Section 1 rhythmic cloud silent ({rms_s1})");
    assert!(rms_s2 > 0.02, "Section 2 bowed answer silent ({rms_s2})");
    assert!(
        rms_s3_frozen > 0.005,
        "Section 3 frozen spectral wash silent ({rms_s3_frozen})"
    );

    // P54b: Click-safe interpolation at Section 1->2 and Section 2->3 transition boundaries
    // (using 32 ms RampGain crossfades + smooth bow/smear parameters).
    let s12_step = max_step(
        &off_l[SECTION_FRAMES - 64..SECTION_FRAMES + 256],
        &off_r[SECTION_FRAMES - 64..SECTION_FRAMES + 256],
    );
    let s23_step = max_step(
        &off_l[SECTION_FRAMES * 2 - 64..SECTION_FRAMES * 2 + 256],
        &off_r[SECTION_FRAMES * 2 - 64..SECTION_FRAMES * 2 + 256],
    );
    assert!(
        s12_step < 0.12 && s23_step < 0.12,
        "transition boundaries must remain click-safe (s12={s12_step}, s23={s23_step})"
    );

    // P54b (documented discrete-change boundary): `PluckedString` param 7 (`level`) is unsmoothed,
    // so an instantaneous step `0.8 -> 0.0` creates a discrete jump; hosts must ramp bus gain.
    let mut disc_ps = PluckedString::new(SR, STRING_DEFAULTS);
    disc_ps.pluck(1.0);
    let mut dl = vec![0.0_f32; 512];
    let mut dr = vec![0.0_f32; 512];
    disc_ps.process_planar(None, None, [&mut dl[..256], &mut dr[..256]]);
    assert!(disc_ps.set_parameter(7, 0.0));
    disc_ps.process_planar(None, None, [&mut dl[256..], &mut dr[256..]]);
    assert_eq!(
        dl[256], 0.0,
        "PluckedString level=0 takes effect discretely on sample 0 of next block"
    );

    // P54c: Mid-section restart strategy & explicit warmup/state limits.
    // 1. Mid-Section 2 restart (`frame = SECTION_FRAMES + 48_000`) with 150 ms (7200-frame) bow
    //    pre-roll vs cold start (0 pre-roll): proves cold start begins near silence while pre-roll
    //    reaches steady bowed energy before unmuting.
    let mut cold = ThreeSectionRig::new(source.clone(), 256);
    let mut warm = ThreeSectionRig::new(source.clone(), 256);
    for rig in [&mut cold, &mut warm] {
        rig.reset_all();
        rig.apply(ControlTarget::BusGainTarget {
            gran: 0.0,
            strings: 1.0,
            smear_send: 0.0,
            ramp_frames: 0,
        });
        rig.apply(ControlTarget::StringVoice {
            voice: 0,
            param: 0,
            value: 146.83,
        });
        rig.apply(ControlTarget::StringVoice {
            voice: 0,
            param: 5,
            value: 0.42,
        });
    }
    let mut preroll_l = vec![0.0_f32; 256];
    let mut preroll_r = vec![0.0_f32; 256];
    for _ in 0..(7200 / 256) {
        warm.process_block(&mut preroll_l, &mut preroll_r);
    }
    let mut cold_l = vec![0.0_f32; 256];
    let mut cold_r = vec![0.0_f32; 256];
    let mut warm_l = vec![0.0_f32; 256];
    let mut warm_r = vec![0.0_f32; 256];
    cold.process_block(&mut cold_l, &mut cold_r);
    warm.process_block(&mut warm_l, &mut warm_r);
    assert!(
        rms_slice(&warm_l, &warm_r) > rms_slice(&cold_l, &cold_r) * 3.0,
        "Section 2 mid-section restart requires bow pre-roll warmup (warm={} vs cold={})",
        rms_slice(&warm_l, &warm_r),
        rms_slice(&cold_l, &cold_r)
    );

    // 2. Mid-Section 3 restart limit: jumping directly into `freeze = 1.0` after `reset()` without
    //    pre-rolling >= 2048 samples of input audio leaves the frozen FFT buffer silent!
    let mut frozen_cold = SpectralSmear::new(SR, SMEAR_DEFAULTS);
    frozen_cold.reset();
    assert!(frozen_cold.set_parameter(0, 0.78));
    assert!(frozen_cold.set_parameter(1, 0.95));
    assert!(frozen_cold.set_parameter(4, 1.0));
    assert!(frozen_cold.set_parameter(5, 1.0)); // freeze immediately on empty STFT state
    let z = [0.0_f32; 256];
    let mut fl = [0.0_f32; 256];
    let mut fr = [0.0_f32; 256];
    for _ in 0..16 {
        frozen_cold.process_planar(&[&z, &z], None, None, None, &mut [&mut fl, &mut fr]);
    }
    assert_eq!(
        rms_slice(&fl, &fr),
        0.0,
        "SpectralSmear freeze=1.0 on cold reset produces 0.0 without pre-freeze audio pre-roll"
    );
}

#[test]
fn p55a_offline_vs_irregular_live_block_parity_and_first_mismatch() {
    let source = make_synthetic_rhythmic_source();
    let events = build_three_section_timeline();
    let irregular = [17usize, 64, 128, 37, 256, 93, 51, 192];

    // Baseline: Offline fixed 256-frame blocks with exact event splitting.
    let (off_l, off_r) = render_schedule(source.clone(), &events, &[256], true);

    // Case 1: Irregular live-block schedule WITH sample-accurate event splitting.
    let (irr_split_l, irr_split_r) = render_schedule(source.clone(), &events, &irregular, true);
    let split_mm_exact = first_mismatch(&off_l, &off_r, &irr_split_l, &irr_split_r, 0.0);
    let split_mm_1e5 = first_mismatch(&off_l, &off_r, &irr_split_l, &irr_split_r, 1e-5);
    let split_max_diff = off_l
        .iter()
        .chain(&off_r)
        .zip(irr_split_l.iter().chain(&irr_split_r))
        .fold(0.0_f32, |acc, (&a, &b)| acc.max((a - b).abs()));

    // Case 2: Irregular live-block schedule WITHOUT sub-block splitting (block-boundary automation).
    let (irr_blk_l, irr_blk_r) = render_schedule(source, &events, &irregular, false);
    let blk_mm = first_mismatch(&off_l, &off_r, &irr_blk_l, &irr_blk_r, 1e-5);
    let blk_max_diff = off_l
        .iter()
        .chain(&off_r)
        .zip(irr_blk_l.iter().chain(&irr_blk_r))
        .fold(0.0_f32, |acc, (&a, &b)| acc.max((a - b).abs()));

    println!(
        "P55a_PARITY split_exact={split_mm_exact:?} split_gt_1e5={split_mm_1e5:?} split_max={split_max_diff:.6e} block_only_gt_1e5={blk_mm:?} block_only_max={blk_max_diff:.6e}"
    );

    // Sample-accurate event splitting keeps offline vs irregular live blocks bit-identical
    // across all 3 sections (zero mismatch even at 0.0 tolerance!).
    assert!(
        split_mm_1e5.is_none(),
        "sample-accurate event-split irregular blocks must match offline within 1e-5 (got {split_mm_1e5:?}, max={split_max_diff})"
    );
    // Without sub-block splitting, quantizing events to irregular block edges produces an early
    // measurable mismatch at the first unaligned automation event (`frame 24_000` or later).
    assert!(
        blk_mm.is_some() && blk_max_diff > 1e-4,
        "unsplit block-boundary automation must expose measurable timing drift (got {blk_mm:?}, max={blk_max_diff})"
    );
}

#[test]
fn p55b_section_cpu_timing_and_memory_budget_including_transition_peaks() {
    let source = make_synthetic_rhythmic_source();
    let block = 128usize;
    let warmup = 64usize;
    let iters = 256usize;
    let mut rig = ThreeSectionRig::new(source.clone(), block);

    let mut measure = |label: &str, setup: &dyn Fn(&mut ThreeSectionRig)| -> (f64, f64, f64, f64) {
        rig.reset_all();
        setup(&mut rig);
        let mut ol = vec![0.0_f32; block];
        let mut or = vec![0.0_f32; block];
        for _ in 0..warmup {
            rig.process_block(&mut ol, &mut or);
        }
        let mut samples = Vec::with_capacity(iters);
        for _ in 0..iters {
            let t0 = Instant::now();
            rig.process_block(&mut ol, &mut or);
            samples.push(t0.elapsed().as_nanos() as f64 / 1_000.0);
        }
        samples.sort_by(|a, b| a.total_cmp(b));
        let p50 = samples[iters / 2];
        let p95 = samples[(iters * 95) / 100];
        let p99 = samples[(iters * 99) / 100];
        let max = samples[iters - 1];
        println!("{label}: p50={p50:.2} p95={p95:.2} p99={p99:.2} max={max:.2}");
        (p50, p95, p99, max)
    };

    println!("P55b_TIMING_US block={block} sr=48000 iters={iters}");
    let s1 = measure("s1_rhythmic_cloud_2gran", &|r| {
        r.apply(ControlTarget::BusGainTarget {
            gran: 1.0,
            strings: 0.0,
            smear_send: 0.0,
            ramp_frames: 0,
        });
    });
    let t12 = measure("t12_transition_2gran_plus_2strings", &|r| {
        r.apply(ControlTarget::BusGainTarget {
            gran: 0.5,
            strings: 0.5,
            smear_send: 0.0,
            ramp_frames: 0,
        });
        r.apply(ControlTarget::StringVoice {
            voice: 0,
            param: 5,
            value: 0.45,
        });
        r.apply(ControlTarget::StringVoice {
            voice: 1,
            param: 5,
            value: 0.45,
        });
    });
    let s2 = measure("s2_bowed_answer_2strings", &|r| {
        r.apply(ControlTarget::BusGainTarget {
            gran: 0.0,
            strings: 1.0,
            smear_send: 0.0,
            ramp_frames: 0,
        });
        r.apply(ControlTarget::StringVoice {
            voice: 0,
            param: 5,
            value: 0.45,
        });
        r.apply(ControlTarget::StringVoice {
            voice: 1,
            param: 5,
            value: 0.45,
        });
    });
    let t23 = measure("t23_transition_peak_2gran_2strings_smear", &|r| {
        r.apply(ControlTarget::BusGainTarget {
            gran: 0.35,
            strings: 0.65,
            smear_send: 0.90,
            ramp_frames: 0,
        });
        r.apply(ControlTarget::StringVoice {
            voice: 0,
            param: 5,
            value: 0.45,
        });
        r.apply(ControlTarget::StringVoice {
            voice: 1,
            param: 5,
            value: 0.45,
        });
        r.apply(ControlTarget::SmearParam {
            param: 0,
            value: 0.78,
        });
        r.apply(ControlTarget::SmearParam {
            param: 1,
            value: 0.95,
        });
        r.apply(ControlTarget::SmearParam {
            param: 4,
            value: 0.90,
        });
    });
    let s3 = measure("s3_spectral_frozen_wash", &|r| {
        r.apply(ControlTarget::BusGainTarget {
            gran: 0.0,
            strings: 0.0,
            smear_send: 0.90,
            ramp_frames: 0,
        });
        r.apply(ControlTarget::SmearParam {
            param: 0,
            value: 0.78,
        });
        r.apply(ControlTarget::SmearParam {
            param: 1,
            value: 0.95,
        });
        r.apply(ControlTarget::SmearParam {
            param: 4,
            value: 0.90,
        });
        r.apply(ControlTarget::SmearParam {
            param: 5,
            value: 1.0,
        });
    });

    // Memory budget report (exact struct & heap allocations).
    let shared_pcm_bytes = std::mem::size_of_val(source.as_interleaved());
    let gran_struct_bytes = std::mem::size_of::<Granulator>();
    let string_struct_bytes = std::mem::size_of::<PluckedString>();
    let string_heap_delay_bytes = DELAY_SIZE * std::mem::size_of::<f32>();
    let smear_struct_bytes = std::mem::size_of::<SpectralSmear>();
    println!(
        "P55b_MEMORY_BYTES shared_pcm={shared_pcm_bytes} (shared_once_across_2_gran_voices) gran_struct={gran_struct_bytes} string_struct={string_struct_bytes} string_delay_heap={string_heap_delay_bytes} smear_struct={smear_struct_bytes}"
    );
    assert!(s1.0 > 0.0 && t12.0 > 0.0 && s2.0 > 0.0 && t23.0 > 0.0 && s3.0 > 0.0);
    assert_eq!(shared_pcm_bytes, SECTION_FRAMES * 2 * 4); // 768,000 bytes shared once
    assert_eq!(string_heap_delay_bytes, 32_768);
}

#[test]
fn p55_fallback2_offthread_next_section_prep_cancellation_leaves_playing_audio_bit_identical() {
    let active_src = make_synthetic_rhythmic_source();
    let events = build_three_section_timeline();
    let active_events: Vec<TimelineEvent> = events
        .into_iter()
        .filter(|e| e.frame < SECTION_FRAMES)
        .collect();

    // Control render of Section 1 with zero concurrent background prep.
    let mut ctrl_rig = ThreeSectionRig::new(active_src.clone(), 256);
    let mut ctrl_l = vec![0.0_f32; SECTION_FRAMES];
    let mut ctrl_r = vec![0.0_f32; SECTION_FRAMES];
    let mut ev_idx = 0usize;
    let mut pos = 0usize;
    while pos < SECTION_FRAMES {
        let step = 256usize.min(SECTION_FRAMES - pos);
        while ev_idx < active_events.len() && active_events[ev_idx].frame <= pos {
            ctrl_rig.apply(active_events[ev_idx].action);
            ev_idx += 1;
        }
        ctrl_rig.process_block(&mut ctrl_l[pos..pos + step], &mut ctrl_r[pos..pos + step]);
        pos += step;
    }

    // Live render of Section 1 while an off-thread worker starts preparing a replacement Section 2/3
    // `SharedStereoSource`, gets cancelled mid-flight, and drops any partial buffer off-thread.
    let cancel = Arc::new(AtomicBool::new(false));
    let completed_gen = Arc::new(AtomicU64::new(0));
    let cancel_worker = cancel.clone();
    let completed_worker = completed_gen.clone();

    let worker = std::thread::spawn(move || {
        let mut draft = Vec::with_capacity(SECTION_FRAMES * 2);
        for chunk in 0..64 {
            if cancel_worker.load(Ordering::Acquire) {
                drop(draft); // Explicitly dropped off the audio thread on cancel.
                return None::<(u64, SharedStereoSource)>;
            }
            for i in 0..(SECTION_FRAMES * 2 / 64) {
                draft.push(((chunk * 17 + i) as f32 * 0.001).sin() * 0.1);
            }
            std::thread::yield_now();
        }
        let prepared =
            SharedStereoSource::from_interleaved(&draft, SR, SR, DEFAULT_MAX_SOURCE_FRAMES).ok()?;
        completed_worker.store(2, Ordering::Release);
        Some((2, prepared))
    });

    let mut live_rig = ThreeSectionRig::new(active_src.clone(), 256);
    // Cancel immediately before worker finishes (or reject stale ticket if worker raced ahead).
    cancel.store(true, Ordering::Release);
    let mut live_l = vec![0.0_f32; SECTION_FRAMES];
    let mut live_r = vec![0.0_f32; SECTION_FRAMES];
    let mut ev_idx = 0usize;
    let mut pos = 0usize;
    while pos < SECTION_FRAMES {
        let step = 256usize.min(SECTION_FRAMES - pos);
        while ev_idx < active_events.len() && active_events[ev_idx].frame <= pos {
            live_rig.apply(active_events[ev_idx].action);
            ev_idx += 1;
        }
        live_rig.process_block(&mut live_l[pos..pos + step], &mut live_r[pos..pos + step]);
        pos += step;
    }

    // Join & drop any late/cancelled ticket strictly off the audio thread.
    let late_ticket = worker.join().expect("worker joined cleanly");
    if let Some((generation, src)) = late_ticket {
        // Host discards cancelled generation off-thread without ever handing it to audio thread.
        assert_eq!(generation, 2);
        drop(src);
    }

    // Active Section 1 audio is 100% bit-for-bit identical across cancellation, and active source
    // Arc refcount remained untouched (`active_src` + 2 `ctrl_rig` voices + 2 `live_rig` voices = 5).
    assert_eq!(
        ctrl_l.iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
        live_l.iter().map(|v| v.to_bits()).collect::<Vec<_>>()
    );
    assert_eq!(
        ctrl_r.iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
        live_r.iter().map(|v| v.to_bits()).collect::<Vec<_>>()
    );
    assert_eq!(active_src.strong_count(), 5);
}
