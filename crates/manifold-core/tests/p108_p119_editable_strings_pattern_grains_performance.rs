//! P108–119 (Batch 1 of Wave P108–123):
//! One original, editable **Strings + Pattern + Grains** performance (*"Lantern & Loom"*,
//! 4 bars D Dorian @ `PPQ = 960`, loaded from
//! `crates/manifold-core/fixtures/strings_pattern_grains_performance_v1.json`):
//! - `P108`: Editable `960`-PPQ melody with explicit rests (`vel = 0` strictly treated as
//!   release, never `pluck(0.0)`) and dynamics (`vel 68..114`).
//! - `P109`: Complementary `E(7, 16)` Pattern rhythm with explicit `rotation = 3`.
//! - `P110`: Deterministic timing/velocity variation (`seed = 1369948382`) vs straight replay.
//! - `P111`: Contrasting plucked articulation using damping (`brightness`) and `decay`.
//! - `P112`: Bowed answer with explicit `bowPressure` and `level` envelopes, distinguishing
//!   natural `bowPressure = 0.0` release tail from hard panic/reset (`0.0` exact).
//! - `P113`: Two-voice pluck-to-bow handoff retaining the pluck's natural release tail.
//! - `P114`: Stereo textures derived from documented integer pre-crops (`[12000..45600)` and
//!   `[24000..57600)` @ `48 kHz`) of the Strings phrases.
//! - `P115`: Five-control `Granulator` cloud response (baseline delayed grain onset
//!   `immediate_first_grain: false`) with explicit **host-side** equal-power stereo panning
//!   (separated cleanly from the kernel, which has no built-in panner).
//! - `P116`: Musical source change at the Bar 3 beat 4 rest (`tick 10560`) using
//!   `try_install_shared_source` + generation-safe bounded `snapshot_active_grains`.
//! - `P117`: Rapid 16th-note retrigger + sustained overlapping lines within a 4-voice Strings +
//!   1-cloud Grains budget (`5` DSP nodes total).
//! - `P118`: Complete arrangement replayed at two contrasting tempos (`92 BPM` vs `132 BPM`)
//!   with exact note boundaries and per-channel L/R levels.
//! - `P119`: Complete baseline `120 BPM` arrangement assembly, editable event validation,
//!   reproducible render command, and numerical reference hashes.
//!
//! Pure upstream test/example evidence: zero production/DSP/ABI/dependency/pin changes,
//! local synthetic audio only, zero audition claims.

use manifold_pack_spectral::granulator::{
    DEFAULT_MAX_SOURCE_FRAMES, DEFAULTS as GRAN_DEFAULTS, GrainSnapshot, Granulator,
    GranulatorBehavior, MAX_GRAINS, SharedStereoSource,
};
use manifold_pack_synth::plucked_string::{DEFAULTS as STR_DEFAULTS, PluckedString};
use serde_json::Value;

const FIXTURE_JSON: &str = include_str!("../fixtures/strings_pattern_grains_performance_v1.json");
const BLOCK: usize = 256;

#[derive(Debug, Clone)]
struct PerformanceFixture {
    schema: String,
    title: String,
    ppq: usize,
    beats_per_bar: usize,
    total_ticks: usize,
    sample_rate: f32,
    default_tempo_bpm: f64,
    contrasting_tempos_bpm: [f64; 2],
    humanize: HumanizeSpec,
    strings_patches: StringsPatches,
    grains_cloud: GrainsSpec,
    melody_events: Vec<MelodyEvent>,
    pattern_rhythm: PatternSpec,
    bow_phrase: Vec<BowEvent>,
}

#[derive(Debug, Clone)]
struct HumanizeSpec {
    seed: u64,
    max_tick_jitter: i32,
    max_vel_jitter: i32,
}

#[derive(Debug, Clone)]
struct StringPatch {
    decay: f32,
    brightness: f32,
    pick_position: f32,
    stiffness: f32,
    bow_pressure: f32,
    stereo_width: f32,
    level: f32,
}

#[derive(Debug, Clone)]
struct StringsPatches {
    pluck_open: StringPatch,
    pluck_muted: StringPatch,
    bow_answer: StringPatch,
}

#[derive(Debug, Clone)]
struct GrainsSpec {
    grain_size_ms: f32,
    density_hz: f32,
    position_start: f32,
    position_end: f32,
    pitch_semitones_section_a: f32,
    pitch_semitones_section_b: f32,
    spray: f32,
    wet_mix: f32,
    window_mode: u32,
    immediate_first_grain: bool,
    crop_a_frames_48k: [usize; 2],
    crop_b_frames_48k: [usize; 2],
    rest_swap_tick: usize,
    host_pan_sweep: [f32; 2],
}

#[derive(Debug, Clone)]
struct MelodyEvent {
    tick: usize,
    midi_note: u8,
    velocity: u8,
    patch: String,
}

#[derive(Debug, Clone)]
struct PatternSpec {
    steps: usize,
    pulses: usize,
    rotation: usize,
    step_ticks: usize,
    active_bars: Vec<usize>,
    notes: Vec<u8>,
    velocities: Vec<u8>,
    patch: String,
}

#[derive(Debug, Clone)]
struct BowEvent {
    tick: usize,
    midi_note: u8,
    bow_pressure: f32,
    level: f32,
}

fn parse_patch(v: &Value) -> StringPatch {
    StringPatch {
        decay: v["decay"].as_f64().unwrap() as f32,
        brightness: v["brightness"].as_f64().unwrap() as f32,
        pick_position: v["pick_position"].as_f64().unwrap() as f32,
        stiffness: v["stiffness"].as_f64().unwrap() as f32,
        bow_pressure: v["bow_pressure"].as_f64().unwrap() as f32,
        stereo_width: v["stereo_width"].as_f64().unwrap() as f32,
        level: v["level"].as_f64().unwrap() as f32,
    }
}

fn load_fixture() -> PerformanceFixture {
    let v: Value = serde_json::from_str(FIXTURE_JSON).expect("parse fixture json");
    let g = &v["grains_cloud"];
    let p = &v["pattern_rhythm"];
    PerformanceFixture {
        schema: v["schema"].as_str().unwrap().to_string(),
        title: v["title"].as_str().unwrap().to_string(),
        ppq: v["ppq"].as_u64().unwrap() as usize,
        beats_per_bar: v["beats_per_bar"].as_u64().unwrap() as usize,
        total_ticks: v["total_ticks"].as_u64().unwrap() as usize,
        sample_rate: v["sample_rate"].as_f64().unwrap() as f32,
        default_tempo_bpm: v["default_tempo_bpm"].as_f64().unwrap(),
        contrasting_tempos_bpm: [
            v["contrasting_tempos_bpm"][0].as_f64().unwrap(),
            v["contrasting_tempos_bpm"][1].as_f64().unwrap(),
        ],
        humanize: HumanizeSpec {
            seed: v["humanize"]["seed"].as_u64().unwrap(),
            max_tick_jitter: v["humanize"]["max_tick_jitter"].as_i64().unwrap() as i32,
            max_vel_jitter: v["humanize"]["max_vel_jitter"].as_i64().unwrap() as i32,
        },
        strings_patches: StringsPatches {
            pluck_open: parse_patch(&v["strings_patches"]["pluck_open"]),
            pluck_muted: parse_patch(&v["strings_patches"]["pluck_muted"]),
            bow_answer: parse_patch(&v["strings_patches"]["bow_answer"]),
        },
        grains_cloud: GrainsSpec {
            grain_size_ms: g["grain_size_ms"].as_f64().unwrap() as f32,
            density_hz: g["density_hz"].as_f64().unwrap() as f32,
            position_start: g["position_start"].as_f64().unwrap() as f32,
            position_end: g["position_end"].as_f64().unwrap() as f32,
            pitch_semitones_section_a: g["pitch_semitones_section_a"].as_f64().unwrap() as f32,
            pitch_semitones_section_b: g["pitch_semitones_section_b"].as_f64().unwrap() as f32,
            spray: g["spray"].as_f64().unwrap() as f32,
            wet_mix: g["wet_mix"].as_f64().unwrap() as f32,
            window_mode: g["window_mode"].as_u64().unwrap() as u32,
            immediate_first_grain: g["immediate_first_grain"].as_bool().unwrap(),
            crop_a_frames_48k: [
                g["crop_a_frames_48k"][0].as_u64().unwrap() as usize,
                g["crop_a_frames_48k"][1].as_u64().unwrap() as usize,
            ],
            crop_b_frames_48k: [
                g["crop_b_frames_48k"][0].as_u64().unwrap() as usize,
                g["crop_b_frames_48k"][1].as_u64().unwrap() as usize,
            ],
            rest_swap_tick: g["rest_swap_tick"].as_u64().unwrap() as usize,
            host_pan_sweep: [
                g["host_pan_sweep"][0].as_f64().unwrap() as f32,
                g["host_pan_sweep"][1].as_f64().unwrap() as f32,
            ],
        },
        melody_events: v["melody_events"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| MelodyEvent {
                tick: e["tick"].as_u64().unwrap() as usize,
                midi_note: e["midi_note"].as_u64().unwrap() as u8,
                velocity: e["velocity"].as_u64().unwrap() as u8,
                patch: e["patch"].as_str().unwrap().to_string(),
            })
            .collect(),
        pattern_rhythm: PatternSpec {
            steps: p["steps"].as_u64().unwrap() as usize,
            pulses: p["pulses"].as_u64().unwrap() as usize,
            rotation: p["rotation"].as_u64().unwrap() as usize,
            step_ticks: p["step_ticks"].as_u64().unwrap() as usize,
            active_bars: p["active_bars"]
                .as_array()
                .unwrap()
                .iter()
                .map(|x| x.as_u64().unwrap() as usize)
                .collect(),
            notes: p["notes"]
                .as_array()
                .unwrap()
                .iter()
                .map(|x| x.as_u64().unwrap() as u8)
                .collect(),
            velocities: p["velocities"]
                .as_array()
                .unwrap()
                .iter()
                .map(|x| x.as_u64().unwrap() as u8)
                .collect(),
            patch: p["patch"].as_str().unwrap().to_string(),
        },
        bow_phrase: v["bow_phrase"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| BowEvent {
                tick: e["tick"].as_u64().unwrap() as usize,
                midi_note: e["midi_note"].as_u64().unwrap() as u8,
                bow_pressure: e["bow_pressure"].as_f64().unwrap() as f32,
                level: e["level"].as_f64().unwrap() as f32,
            })
            .collect(),
    }
}

#[derive(Debug, Clone)]
struct RenderNote {
    frame: usize,
    midi_note: u8,
    velocity: u8,
    muted: bool,
}

struct ArrangementStats {
    total_frames: usize,
    l_peak: f32,
    l_rms: f32,
    r_peak: f32,
    r_rms: f32,
    hash: u64,
    first_melody_frame: usize,
    last_melody_frame: usize,
    swap_frame: usize,
    snap_sec_a_max: usize,
    snap_rest_active: usize,
    snap_sec_b_max: usize,
    cloud_early_lr_diff: f32,
    cloud_late_lr_diff: f32,
}

fn midi_to_hz(note: u8) -> f32 {
    440.0 * 2.0_f32.powf((note as f32 - 69.0) / 12.0)
}

fn tick_to_frame(tick: usize, ppq: usize, bpm: f64, sr: f32) -> usize {
    let fpb = sr as f64 * 60.0 / bpm;
    ((tick as f64 / ppq as f64) * fpb).round() as usize
}

fn patch_to_params(p: &StringPatch, freq_hz: f32) -> [f32; 9] {
    let mut out = STR_DEFAULTS;
    out[0] = freq_hz;
    out[1] = p.decay;
    out[2] = p.brightness;
    out[3] = p.pick_position;
    out[4] = p.stiffness;
    out[5] = p.bow_pressure;
    out[6] = p.stereo_width;
    out[7] = p.level;
    out[8] = 0.0;
    out
}

fn apply_string_patch(ps: &mut PluckedString, p: &StringPatch, freq_hz: f32) {
    assert!(ps.set_parameter(0, freq_hz));
    assert!(ps.set_parameter(1, p.decay));
    assert!(ps.set_parameter(2, p.brightness));
    assert!(ps.set_parameter(3, p.pick_position));
    assert!(ps.set_parameter(4, p.stiffness));
    assert!(ps.set_parameter(5, p.bow_pressure));
    assert!(ps.set_parameter(6, p.stereo_width));
    assert!(ps.set_parameter(7, p.level));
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
    let mut peak = 0.0_f32;
    let mut sum_sq = 0.0_f64;
    for &v in s {
        assert!(v.is_finite());
        peak = peak.max(v.abs());
        sum_sq += (v as f64) * (v as f64);
    }
    (peak, (sum_sq / s.len().max(1) as f64).sqrt() as f32)
}

fn dbfs(v: f32) -> f32 {
    if v > 0.0 {
        20.0 * v.log10()
    } else {
        f32::NEG_INFINITY
    }
}

/// Deterministic Euclidean step mask with explicit rotation.
fn euclidean_rotated_steps(steps: usize, pulses: usize, rotation: usize) -> Vec<usize> {
    let mut base = Vec::new();
    for s in 0..steps {
        if ((s + 1) * pulses / steps) > (s * pulses / steps) {
            base.push(s);
        }
    }
    let mut rotated: Vec<usize> = base.into_iter().map(|s| (s + rotation) % steps).collect();
    rotated.sort_unstable();
    rotated
}

fn lcg_next(state: &mut u64) -> u32 {
    *state = state
        .wrapping_mul(6364136223846793005)
        .wrapping_add(1442695040888963407);
    (*state >> 32) as u32
}

fn build_melody_notes(fx: &PerformanceFixture, bpm: f64, humanize: bool) -> Vec<RenderNote> {
    let mut rng = fx.humanize.seed;
    let mut notes = Vec::new();
    for ev in &fx.melody_events {
        // Explicit rule: MIDI velocity 0 is strictly a release/rest marker — NEVER call pluck(0.0)!
        if ev.velocity == 0 {
            continue;
        }
        let mut tick = ev.tick as i32;
        let mut vel = ev.velocity as i32;
        if humanize {
            let dt = (lcg_next(&mut rng) % (2 * fx.humanize.max_tick_jitter as u32 + 1)) as i32
                - fx.humanize.max_tick_jitter;
            let dv = (lcg_next(&mut rng) % (2 * fx.humanize.max_vel_jitter as u32 + 1)) as i32
                - fx.humanize.max_vel_jitter;
            tick = (tick + dt).clamp(0, (fx.total_ticks - 1) as i32);
            vel = (vel + dv).clamp(1, 127);
        }
        notes.push(RenderNote {
            frame: tick_to_frame(tick as usize, fx.ppq, bpm, fx.sample_rate),
            midi_note: ev.midi_note,
            velocity: vel as u8,
            muted: ev.patch == "pluck_muted",
        });
    }
    notes.sort_by_key(|n| n.frame);
    notes
}

fn build_pattern_notes(
    fx: &PerformanceFixture,
    bpm: f64,
    rotation: usize,
    humanize: bool,
) -> Vec<RenderNote> {
    let active_steps =
        euclidean_rotated_steps(fx.pattern_rhythm.steps, fx.pattern_rhythm.pulses, rotation);
    let mut rng = fx.humanize.seed ^ 0xA5A5_5A5A;
    let bar_ticks = fx.ppq * fx.beats_per_bar;
    let mut notes = Vec::new();
    for &bar in &fx.pattern_rhythm.active_bars {
        for (pulse_idx, &step) in active_steps.iter().enumerate() {
            let base_tick = bar * bar_ticks + step * fx.pattern_rhythm.step_ticks;
            let base_vel =
                fx.pattern_rhythm.velocities[pulse_idx % fx.pattern_rhythm.velocities.len()];
            let midi_note = fx.pattern_rhythm.notes[pulse_idx % fx.pattern_rhythm.notes.len()];
            let mut tick = base_tick as i32;
            let mut vel = base_vel as i32;
            if humanize {
                let dt = (lcg_next(&mut rng) % 13) as i32 - 6; // subtle +/-6 tick pattern swing
                let dv = (lcg_next(&mut rng) % 11) as i32 - 5;
                tick = (tick + dt).clamp(0, (fx.total_ticks - 1) as i32);
                vel = (vel + dv).clamp(1, 127);
            }
            notes.push(RenderNote {
                frame: tick_to_frame(tick as usize, fx.ppq, bpm, fx.sample_rate),
                midi_note,
                velocity: vel as u8,
                muted: fx.pattern_rhythm.patch == "pluck_muted",
            });
        }
    }
    notes.sort_by_key(|n| n.frame);
    notes
}

fn render_strings_only(
    fx: &PerformanceFixture,
    bpm: f64,
    humanize: bool,
    rotation: usize,
) -> (Vec<f32>, Vec<f32>, Vec<f32>, Vec<f32>) {
    let total = tick_to_frame(fx.total_ticks, fx.ppq, bpm, fx.sample_rate);
    let melody = build_melody_notes(fx, bpm, humanize);
    let pattern = build_pattern_notes(fx, bpm, rotation, humanize);
    let bow_events: Vec<(usize, u8, f32, f32)> = fx
        .bow_phrase
        .iter()
        .map(|b| {
            (
                tick_to_frame(b.tick, fx.ppq, bpm, fx.sample_rate),
                b.midi_note,
                b.bow_pressure,
                b.level,
            )
        })
        .collect();

    // 4-voice Strings pool:
    // - 2 round-robin Pluck melody voices (retaining natural release tails across overlaps/handoff)
    // - 1 Pluck pattern rhythm voice
    // - 1 Bow answer voice
    let mut mel_v = [
        PluckedString::new(
            fx.sample_rate,
            patch_to_params(&fx.strings_patches.pluck_open, midi_to_hz(62)),
        ),
        PluckedString::new(
            fx.sample_rate,
            patch_to_params(&fx.strings_patches.pluck_open, midi_to_hz(62)),
        ),
    ];
    let mut pat_v = PluckedString::new(
        fx.sample_rate,
        patch_to_params(&fx.strings_patches.pluck_muted, midi_to_hz(50)),
    );
    let mut bow_v = PluckedString::new(
        fx.sample_rate,
        patch_to_params(&fx.strings_patches.bow_answer, midi_to_hz(57)),
    );

    let mut pluck_l = vec![0.0_f32; total];
    let mut pluck_r = vec![0.0_f32; total];
    let mut bow_l = vec![0.0_f32; total];
    let mut bow_r = vec![0.0_f32; total];

    let mut m_idx = 0usize;
    let mut p_idx = 0usize;
    let mut b_idx = 0usize;
    let mut rr = 0usize;

    let mut b0l = [0.0_f32; BLOCK];
    let mut b0r = [0.0_f32; BLOCK];
    let mut b1l = [0.0_f32; BLOCK];
    let mut b1r = [0.0_f32; BLOCK];
    let mut bpl = [0.0_f32; BLOCK];
    let mut bpr = [0.0_f32; BLOCK];
    let mut bbl = [0.0_f32; BLOCK];
    let mut bbr = [0.0_f32; BLOCK];

    let mut pos = 0usize;
    while pos < total {
        while m_idx < melody.len() && melody[m_idx].frame == pos {
            let n = &melody[m_idx];
            let patch = if n.muted {
                &fx.strings_patches.pluck_muted
            } else {
                &fx.strings_patches.pluck_open
            };
            apply_string_patch(&mut mel_v[rr], patch, midi_to_hz(n.midi_note));
            mel_v[rr].pluck(n.velocity as f32 / 127.0);
            rr ^= 1;
            m_idx += 1;
        }
        while p_idx < pattern.len() && pattern[p_idx].frame == pos {
            let n = &pattern[p_idx];
            apply_string_patch(
                &mut pat_v,
                &fx.strings_patches.pluck_muted,
                midi_to_hz(n.midi_note),
            );
            pat_v.pluck(n.velocity as f32 / 127.0);
            p_idx += 1;
        }
        while b_idx < bow_events.len() && bow_events[b_idx].0 == pos {
            let (_, note, pressure, level) = bow_events[b_idx];
            assert!(bow_v.set_parameter(0, midi_to_hz(note)));
            assert!(bow_v.set_parameter(5, pressure));
            assert!(bow_v.set_parameter(7, level));
            b_idx += 1;
        }

        let mut next = (pos + BLOCK).min(total);
        if m_idx < melody.len() {
            next = next.min(melody[m_idx].frame);
        }
        if p_idx < pattern.len() {
            next = next.min(pattern[p_idx].frame);
        }
        if b_idx < bow_events.len() {
            next = next.min(bow_events[b_idx].0);
        }
        let step = (next - pos).max(1);

        mel_v[0].process_planar(None, None, [&mut b0l[..step], &mut b0r[..step]]);
        mel_v[1].process_planar(None, None, [&mut b1l[..step], &mut b1r[..step]]);
        pat_v.process_planar(None, None, [&mut bpl[..step], &mut bpr[..step]]);
        bow_v.process_planar(None, None, [&mut bbl[..step], &mut bbr[..step]]);

        for i in 0..step {
            pluck_l[pos + i] = (b0l[i] + b1l[i]) * 0.42 + bpl[i] * 0.24;
            pluck_r[pos + i] = (b0r[i] + b1r[i]) * 0.42 + bpr[i] * 0.24;
            bow_l[pos + i] = bbl[i] * 0.40;
            bow_r[pos + i] = bbr[i] * 0.40;
        }
        pos += step;
    }

    (pluck_l, pluck_r, bow_l, bow_r)
}

fn crop_stereo_source(l: &[f32], r: &[f32], bounds: [usize; 2], sr: f32) -> SharedStereoSource {
    let start = bounds[0].min(l.len().saturating_sub(1));
    let end = bounds[1].min(l.len());
    assert!(end > start + 256, "integer crop must be non-empty");
    let mut interleaved = Vec::with_capacity((end - start) * 2);
    for i in start..end {
        interleaved.push(l[i]);
        interleaved.push(r[i]);
    }
    let crop_rms = peak_rms(&interleaved).1;
    assert!(
        crop_rms > 1e-3,
        "integer crop [{start}..{end}) must contain active audio (got rms={crop_rms})"
    );
    SharedStereoSource::from_interleaved(&interleaved, sr, sr, DEFAULT_MAX_SOURCE_FRAMES)
        .expect("valid integer-cropped stereo source")
}

/// Host-side equal-power stereo panning (applied OUTSIDE `Granulator` because the kernel has no panner).
fn host_equal_power_pan(l: f32, r: f32, pan: f32) -> (f32, f32) {
    let angle = (pan.clamp(-1.0, 1.0) + 1.0) * 0.25 * std::f32::consts::PI;
    (
        l * angle.cos() * std::f32::consts::SQRT_2,
        r * angle.sin() * std::f32::consts::SQRT_2,
    )
}

fn render_complete_arrangement(
    fx: &PerformanceFixture,
    bpm: f64,
    humanize: bool,
    host_pan_enabled: bool,
) -> (Vec<f32>, Vec<f32>, ArrangementStats) {
    let (plk_l, plk_r, bow_l, bow_r) =
        render_strings_only(fx, bpm, humanize, fx.pattern_rhythm.rotation);
    let total = plk_l.len();

    // P114: Derive Textures A (Pluck) & B (Bow) via documented integer pre-crops from baseline 120 BPM
    // Strings render so texture timbre stays anchored while playback tempo varies cleanly.
    let (ref_plk_l, ref_plk_r, ref_bow_l, ref_bow_r) = if (bpm - fx.default_tempo_bpm).abs() < 1e-6
    {
        (plk_l.clone(), plk_r.clone(), bow_l.clone(), bow_r.clone())
    } else {
        render_strings_only(
            fx,
            fx.default_tempo_bpm,
            humanize,
            fx.pattern_rhythm.rotation,
        )
    };
    let tex_a = crop_stereo_source(
        &ref_plk_l,
        &ref_plk_r,
        fx.grains_cloud.crop_a_frames_48k,
        fx.sample_rate,
    );
    let tex_b = crop_stereo_source(
        &ref_bow_l,
        &ref_bow_r,
        fx.grains_cloud.crop_b_frames_48k,
        fx.sample_rate,
    );

    let mut gp = GRAN_DEFAULTS;
    gp[0] = fx.grains_cloud.grain_size_ms;
    gp[1] = fx.grains_cloud.density_hz;
    gp[2] = fx.grains_cloud.position_start;
    gp[3] = fx.grains_cloud.pitch_semitones_section_a;
    gp[4] = fx.grains_cloud.spray;
    gp[5] = fx.grains_cloud.wet_mix;
    gp[7] = fx.grains_cloud.window_mode as f32;
    gp[8] = 1.0; // Source mode
    gp[9] = 0.0;
    gp[10] = 1.0;

    let mut gran = Granulator::new_source_only(fx.sample_rate, gp, tex_a.clone())
        .expect("gran")
        .with_behavior(GranulatorBehavior {
            reset_seed: Some(12345),
            immediate_first_grain: fx.grains_cloud.immediate_first_grain, // false = baseline delayed onset
        });

    let rest_swap_frame =
        tick_to_frame(fx.grains_cloud.rest_swap_tick, fx.ppq, bpm, fx.sample_rate);
    let section_b_frame = tick_to_frame(11_520, fx.ppq, bpm, fx.sample_rate);

    let mut mix_l = vec![0.0_f32; total];
    let mut mix_r = vec![0.0_f32; total];
    let mut cloud_l = vec![0.0_f32; total];
    let mut cloud_r = vec![0.0_f32; total];
    let z = [0.0_f32; BLOCK];
    let mut gl = [0.0_f32; BLOCK];
    let mut gr = [0.0_f32; BLOCK];
    let mut snap_buf = [GrainSnapshot::default(); MAX_GRAINS];
    let mut snap_sec_a_max = 0usize;
    let mut snap_rest_active = usize::MAX;
    let mut snap_sec_b_max = 0usize;
    let mut swapped = false;
    let mut reopened = false;

    let mut pos = 0usize;
    while pos < total {
        if !swapped && pos == rest_swap_frame {
            // P116: Musical source change at Bar 3 beat 4 rest: release cloud gate, swap source, clear grains.
            assert!(gran.set_parameter(5, 0.0));
            let old = gran
                .try_install_shared_source(tex_b.clone())
                .expect("swap tex_b")
                .expect("displaced tex_a");
            assert!(old.ptr_eq(&tex_a));
            assert!(gran.set_parameter(3, fx.grains_cloud.pitch_semitones_section_b));
            snap_rest_active = gran.snapshot_active_grains(&mut snap_buf);
            swapped = true;
        }
        if !reopened && pos == section_b_frame {
            assert!(gran.set_parameter(5, fx.grains_cloud.wet_mix));
            reopened = true;
        }

        // Smooth position drift across the 4-bar arrangement (block-rate modulation).
        let norm_t = pos as f32 / total.max(1) as f32;
        let target_pos = fx.grains_cloud.position_start
            + (fx.grains_cloud.position_end - fx.grains_cloud.position_start) * norm_t;
        assert!(gran.set_parameter(2, target_pos));

        let mut next = (pos + BLOCK).min(total);
        if !swapped && rest_swap_frame > pos {
            next = next.min(rest_swap_frame);
        }
        if !reopened && section_b_frame > pos {
            next = next.min(section_b_frame);
        }
        let step = (next - pos).max(1);

        gran.process_planar([&z[..step], &z[..step]], [&mut gl[..step], &mut gr[..step]]);
        let n_snap = gran.snapshot_active_grains(&mut snap_buf);
        assert!(n_snap <= MAX_GRAINS);
        if pos < rest_swap_frame {
            snap_sec_a_max = snap_sec_a_max.max(n_snap);
        } else if pos >= section_b_frame {
            snap_sec_b_max = snap_sec_b_max.max(n_snap);
        }

        let pan = if host_pan_enabled {
            fx.grains_cloud.host_pan_sweep[0]
                + (fx.grains_cloud.host_pan_sweep[1] - fx.grains_cloud.host_pan_sweep[0]) * norm_t
        } else {
            0.0
        };

        for i in 0..step {
            let (cl, cr) = if host_pan_enabled {
                host_equal_power_pan(gl[i], gr[i], pan)
            } else {
                (gl[i], gr[i])
            };
            cloud_l[pos + i] = cl;
            cloud_r[pos + i] = cr;
            mix_l[pos + i] = plk_l[pos + i] + bow_l[pos + i] + cl * 0.28;
            mix_r[pos + i] = plk_r[pos + i] + bow_r[pos + i] + cr * 0.28;
        }
        pos += step;
    }

    let (l_peak, l_rms) = peak_rms(&mix_l);
    let (r_peak, r_rms) = peak_rms(&mix_r);
    let q = total / 4;
    let cloud_early_lr_diff = peak_rms(&cloud_l[..q]).1 - peak_rms(&cloud_r[..q]).1;
    let cloud_late_lr_diff = peak_rms(&cloud_l[3 * q..]).1 - peak_rms(&cloud_r[3 * q..]).1;
    let melody = build_melody_notes(fx, bpm, humanize);
    let stats = ArrangementStats {
        total_frames: total,
        l_peak,
        l_rms,
        r_peak,
        r_rms,
        hash: fnv1a_stereo(&mix_l, &mix_r),
        first_melody_frame: melody.first().unwrap().frame,
        last_melody_frame: melody.last().unwrap().frame,
        swap_frame: rest_swap_frame,
        snap_sec_a_max,
        snap_rest_active,
        snap_sec_b_max,
        cloud_early_lr_diff,
        cloud_late_lr_diff,
    };
    (mix_l, mix_r, stats)
}

#[test]
fn p108_p113_melody_pattern_rotation_humanize_articulation_bow_and_handoff() {
    let fx = load_fixture();
    assert_eq!(fx.schema, "manifold.strings_pattern_grains_performance.v1");
    assert_eq!(fx.ppq, 960);

    // P108: Verify editable 960-PPQ melody contains rests (vel == 0) & varied dynamics.
    let rest_count = fx.melody_events.iter().filter(|e| e.velocity == 0).count();
    let note_count = fx.melody_events.iter().filter(|e| e.velocity > 0).count();
    assert!(rest_count >= 3 && note_count >= 16);

    // P109: Pattern E(7,16) rotation=3 vs rotation=0 produces distinct rotated step positions & audio.
    let rot0 = euclidean_rotated_steps(16, 7, 0);
    let rot3 = euclidean_rotated_steps(16, 7, fx.pattern_rhythm.rotation);
    assert_ne!(rot0, rot3);
    let (p0_l, p0_r, _, _) = render_strings_only(&fx, fx.default_tempo_bpm, false, 0);
    let (p3_l, p3_r, _, _) =
        render_strings_only(&fx, fx.default_tempo_bpm, false, fx.pattern_rhythm.rotation);
    assert_ne!(fnv1a_stereo(&p0_l, &p0_r), fnv1a_stereo(&p3_l, &p3_r));

    // P110: Deterministic humanized variation vs straight replay.
    let (st_l, st_r, _, _) =
        render_strings_only(&fx, fx.default_tempo_bpm, false, fx.pattern_rhythm.rotation);
    let (hu_l, hu_r, _, _) =
        render_strings_only(&fx, fx.default_tempo_bpm, true, fx.pattern_rhythm.rotation);
    let (hu2_l, hu2_r, _, _) =
        render_strings_only(&fx, fx.default_tempo_bpm, true, fx.pattern_rhythm.rotation);
    assert_ne!(fnv1a_stereo(&st_l, &st_r), fnv1a_stereo(&hu_l, &hu_r));
    assert_eq!(fnv1a_stereo(&hu_l, &hu_r), fnv1a_stereo(&hu2_l, &hu2_r));

    // P111: Contrasting plucked articulation (open bright/long vs muted damped/short on D4=MIDI 62).
    let eval_pluck = |patch: &StringPatch| -> (f32, f32) {
        let mut ps = PluckedString::new(fx.sample_rate, patch_to_params(patch, midi_to_hz(62)));
        ps.pluck(100.0 / 127.0);
        let mut l = vec![0.0_f32; 48_000];
        let mut r = vec![0.0_f32; 48_000];
        ps.process_planar(None, None, [&mut l, &mut r]);
        (peak_rms(&l[..4_800]).1, peak_rms(&l[24_000..]).1)
    };
    let (open_atk, open_tail) = eval_pluck(&fx.strings_patches.pluck_open);
    let (muted_atk, muted_tail) = eval_pluck(&fx.strings_patches.pluck_muted);
    assert!(open_tail > muted_tail * 8.0 && open_atk > muted_atk);

    // P112: Bow answer natural release (`bowPressure=0.0`) vs panic/reset (`bowPressure=0.0` + `reset()`).
    let mut bow_nat = PluckedString::new(
        fx.sample_rate,
        patch_to_params(&fx.strings_patches.bow_answer, midi_to_hz(62)),
    );
    assert!(bow_nat.set_parameter(5, 0.48));
    let mut bl = vec![0.0_f32; 24_000];
    let mut br = vec![0.0_f32; 24_000];
    bow_nat.process_planar(None, None, [&mut bl, &mut br]);
    let mut bow_panic = PluckedString::new(
        fx.sample_rate,
        patch_to_params(&fx.strings_patches.bow_answer, midi_to_hz(62)),
    );
    assert!(bow_panic.transfer_state_from(&bow_nat));
    assert!(bow_nat.set_parameter(5, 0.0));
    assert!(bow_panic.set_parameter(5, 0.0));
    bow_panic.reset();
    let mut nat_l = vec![0.0_f32; 24_000];
    let mut nat_r = vec![0.0_f32; 24_000];
    let mut pan_l = vec![0.0_f32; 24_000];
    let mut pan_r = vec![0.0_f32; 24_000];
    bow_nat.process_planar(None, None, [&mut nat_l, &mut nat_r]);
    bow_panic.process_planar(None, None, [&mut pan_l, &mut pan_r]);
    let nat_tail_rms = peak_rms(&nat_l).1;
    assert!(nat_tail_rms > 1e-2 && peak_rms(&pan_l).0 == 0.0 && peak_rms(&pan_r).0 == 0.0);

    // P113: Pluck-to-bow handoff at tick 3840 -> 4800 retains pluck release tail underneath bow entry.
    let handoff_start = tick_to_frame(4_800, fx.ppq, fx.default_tempo_bpm, fx.sample_rate);
    let handoff_tail_rms = peak_rms(&p3_l[handoff_start..handoff_start + 24_000]).1;
    assert!(handoff_tail_rms > 1e-3);

    println!(
        "P108_P110 melody_notes={note_count} rests={rest_count} rot0={rot0:?} rot3={rot3:?} h_straight={:#018x} h_humanized={:#018x}",
        fnv1a_stereo(&st_l, &st_r),
        fnv1a_stereo(&hu_l, &hu_r)
    );
    println!(
        "P111_P113 open=(atk={open_atk:.5}, tail={open_tail:.5}) muted=(atk={muted_atk:.5}, tail={muted_tail:.6}) bow_nat_tail_rms={nat_tail_rms:.5} bow_panic_max=0.0e0 handoff_pluck_tail_rms={handoff_tail_rms:.5}"
    );
}

#[test]
fn p114_p119_grains_crop_pan_rest_swap_tempos_and_complete_arrangement() {
    let fx = load_fixture();

    // P114–117 & P119: Full baseline 120 BPM arrangement (straight & humanized) + host-pan isolation proof.
    let (_, _, raw_stats) = render_complete_arrangement(&fx, fx.default_tempo_bpm, false, false);
    let (_, _, pan_stats) = render_complete_arrangement(&fx, fx.default_tempo_bpm, false, true);
    let (_, _, hum_stats) = render_complete_arrangement(&fx, fx.default_tempo_bpm, true, true);
    let (_, _, hum2_stats) = render_complete_arrangement(&fx, fx.default_tempo_bpm, true, true);

    assert_eq!(
        hum_stats.hash, hum2_stats.hash,
        "humanized replay must be deterministic"
    );
    assert_ne!(
        raw_stats.hash, pan_stats.hash,
        "host-side equal-power panning must visibly move stereo image"
    );
    // Both channels nonzero, finite, zero clipping (< 1.0 peak)
    assert!(pan_stats.l_peak > 0.15 && pan_stats.l_peak < 1.0);
    assert!(pan_stats.r_peak > 0.15 && pan_stats.r_peak < 1.0);
    // P116: Bounded generation-safe snapshots active in A & B, exactly 0 at rest swap!
    assert!(pan_stats.snap_sec_a_max >= 2 && pan_stats.snap_sec_a_max <= MAX_GRAINS);
    assert_eq!(pan_stats.snap_rest_active, 0);
    assert!(pan_stats.snap_sec_b_max >= 2 && pan_stats.snap_sec_b_max <= MAX_GRAINS);

    // P115: Verify stereo movement on the Grains cloud stem: early left-biased (L > R) -> late right-biased (R > L)!
    assert!(
        pan_stats.cloud_early_lr_diff > 0.01 && pan_stats.cloud_late_lr_diff < -0.01,
        "host-side pan sweep must move cloud from Left-biased ({}) to Right-biased ({})",
        pan_stats.cloud_early_lr_diff,
        pan_stats.cloud_late_lr_diff
    );
    let raw_shift = raw_stats.cloud_early_lr_diff - raw_stats.cloud_late_lr_diff;
    let pan_shift = pan_stats.cloud_early_lr_diff - pan_stats.cloud_late_lr_diff;
    assert!(pan_shift > raw_shift.abs() + 0.03);

    // P118: Replay complete editable arrangement at contrasting tempos (92 BPM vs 132 BPM).
    let [bpm_slow, bpm_fast] = fx.contrasting_tempos_bpm;
    let (_, _, slow_stats) = render_complete_arrangement(&fx, bpm_slow, true, true);
    let (_, _, fast_stats) = render_complete_arrangement(&fx, bpm_fast, true, true);
    assert!(slow_stats.total_frames > pan_stats.total_frames);
    assert!(pan_stats.total_frames > fast_stats.total_frames);
    assert!(slow_stats.l_peak < 1.0 && slow_stats.r_peak < 1.0);
    assert!(fast_stats.l_peak < 1.0 && fast_stats.r_peak < 1.0);

    println!(
        "P114_P116 title={:?} crop_a={:?} crop_b={:?} rest_swap_frame_120={} snaps=(secA_max={}, rest={}, secB_max={})",
        fx.title,
        fx.grains_cloud.crop_a_frames_48k,
        fx.grains_cloud.crop_b_frames_48k,
        pan_stats.swap_frame,
        pan_stats.snap_sec_a_max,
        pan_stats.snap_rest_active,
        pan_stats.snap_sec_b_max
    );
    println!(
        "P115_HOST_PAN cloud_raw=(early={:.5}, late={:.5}, shift={raw_shift:.5}) cloud_host_pan=(early={:.5}, late={:.5}, shift={pan_shift:.5}) h_raw={:#018x} h_panned={:#018x}",
        raw_stats.cloud_early_lr_diff,
        raw_stats.cloud_late_lr_diff,
        pan_stats.cloud_early_lr_diff,
        pan_stats.cloud_late_lr_diff,
        raw_stats.hash,
        pan_stats.hash
    );
    println!(
        "P118_TEMPOS 92bpm=(frames={}, first_mel={}, last_mel={}, swap={}, L=({:.4},{:.4},{:.2}dB), R=({:.4},{:.4},{:.2}dB), h={:#018x})",
        slow_stats.total_frames,
        slow_stats.first_melody_frame,
        slow_stats.last_melody_frame,
        slow_stats.swap_frame,
        slow_stats.l_peak,
        slow_stats.l_rms,
        dbfs(slow_stats.l_rms),
        slow_stats.r_peak,
        slow_stats.r_rms,
        dbfs(slow_stats.r_rms),
        slow_stats.hash
    );
    println!(
        "P118_TEMPOS 132bpm=(frames={}, first_mel={}, last_mel={}, swap={}, L=({:.4},{:.4},{:.2}dB), R=({:.4},{:.4},{:.2}dB), h={:#018x})",
        fast_stats.total_frames,
        fast_stats.first_melody_frame,
        fast_stats.last_melody_frame,
        fast_stats.swap_frame,
        fast_stats.l_peak,
        fast_stats.l_rms,
        dbfs(fast_stats.l_rms),
        fast_stats.r_peak,
        fast_stats.r_rms,
        dbfs(fast_stats.r_rms),
        fast_stats.hash
    );
    println!(
        "P119_COMPLETE_120BPM straight=(frames={}, L=({:.4},{:.4},{:.2}dB), R=({:.4},{:.4},{:.2}dB), h={:#018x}) humanized=(L=({:.4},{:.4},{:.2}dB), R=({:.4},{:.4},{:.2}dB), h={:#018x})",
        pan_stats.total_frames,
        pan_stats.l_peak,
        pan_stats.l_rms,
        dbfs(pan_stats.l_rms),
        pan_stats.r_peak,
        pan_stats.r_rms,
        dbfs(pan_stats.r_rms),
        pan_stats.hash,
        hum_stats.l_peak,
        hum_stats.l_rms,
        dbfs(hum_stats.l_rms),
        hum_stats.r_peak,
        hum_stats.r_rms,
        dbfs(hum_stats.r_rms),
        hum_stats.hash
    );
}
