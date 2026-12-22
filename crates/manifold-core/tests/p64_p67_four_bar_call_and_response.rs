//! P64–67 + Fallbacks: One cohesive, reusable 4-bar Call & Response musical deliverable for
//! the Pattern -> Strings -> Granular workflow using existing upstream APIs only.
//!
//! Driven directly by `crates/manifold-core/fixtures/call_response_four_bar_v1.json`
//! (`4/4`, `96 BPM`, `PPQ = 960`, `D3` Dorian, 4 bars = `15,360` ticks = `10.0 s` @ `48 kHz`):
//! - `P64a/b`: Complementary Call (Bars 1 & 3) and Response (Bars 2 & 4) event sequences with
//!   exact `PPQ = 960` starts/lengths, velocity, accents, deterministic Bar 3 variation, and
//!   one editable rest slot (`bar3_beat3_pickup`).
//! - `P65a/b`: Expressive Bowed Response via the 7 saved timbre controls + alternate Plucked
//!   take, with the minimal 3-event bow swell/release host contract (`SetFreqHz`, 3-breakpoint
//!   `BowSwell` on a 64-sample grid, `VoiceRelease` `bowPressure -> 0.0`).
//! - `P66a/b`: Quarter-note synced Granular reply using Studio-compatible `44.1 -> 48 kHz`
//!   integer pre-crop and historical delayed onset (`floor(48_000 / 16) = 3,000` samples =
//!   `62.5 ms`), comparing pre-rolled downbeat alignment vs intentional late-attack halo.
//! - `P67a/b/c`: Compact host-readable versioned fixture, full deterministic render, and top
//!   two most consequential missing musical capabilities identified directly from building it.
//! - Fallback 1: Root transposition with explicit MIDI & `PluckedString::supported_freq_range_hz`
//!   range handling (in-range +7 st vs rejected out-of-range shifts).
//! - Fallback 2: Interrupted mid-loop pickup recovery returning cleanly to Bar 1 (`tick 0`) with
//!   bit-for-bit identical replay vs a fresh start.
//!
//! Pure upstream example/test/fixture evidence: zero production/DSP/ABI/pin changes, synthetic
//! media only, zero uploaded audio, zero unmonitored listening claims.

use manifold_pack_spectral::granulator::{
    DEFAULT_MAX_SOURCE_FRAMES, DEFAULTS as GRAN_DEFAULTS, Granulator, GranulatorBehavior,
    SharedStereoSource,
};
use manifold_pack_synth::plucked_string::{DEFAULTS as STRING_DEFAULTS, PluckedString};
use serde_json::Value;

const SR: f32 = 48_000.0;
const SRC_SR: f32 = 44_100.0;
const BLOCK: usize = 256;
const GRID_FRAMES: usize = 64;
const OFFLINE_STOP_PEAK: f32 = 4.0;

#[derive(Clone, Copy, Debug)]
struct SevenKeyPatch {
    decay: f32,
    brightness: f32,
    pick_position: f32,
    stiffness: f32,
    bow_pressure: f32,
    stereo_width: f32,
    level: f32,
}

impl SevenKeyPatch {
    fn from_json(v: &Value) -> Self {
        Self {
            decay: v["decay"].as_f64().unwrap() as f32,
            brightness: v["brightness"].as_f64().unwrap() as f32,
            pick_position: v["pickPosition"].as_f64().unwrap() as f32,
            stiffness: v["stiffness"].as_f64().unwrap() as f32,
            bow_pressure: v["bowPressure"].as_f64().unwrap() as f32,
            stereo_width: v["stereoWidth"].as_f64().unwrap() as f32,
            level: v["level"].as_f64().unwrap() as f32,
        }
    }

    fn to_params(self) -> [f32; 9] {
        let mut p = STRING_DEFAULTS;
        p[0] = 220.0; // host-owned per note-on
        p[1] = self.decay;
        p[2] = self.brightness;
        p[3] = self.pick_position;
        p[4] = self.stiffness;
        p[5] = self.bow_pressure;
        p[6] = self.stereo_width;
        p[7] = self.level;
        p[8] = 0.0; // trigger off on patch load
        p
    }
}

#[derive(Clone, Debug)]
struct NoteEvent {
    lane: String,
    start_tick: u64,
    len_ticks: u64,
    midi: i32,
    velocity: u8,
    bow_peak: Option<f32>,
}

#[derive(Clone, Debug)]
struct GranReplyEvent {
    start_tick: u64,
    position: f32,
}

#[derive(Clone, Debug)]
struct Recipe {
    bpm: f64,
    ppq: u64,
    total_ticks: u64,
    call_patch: SevenKeyPatch,
    resp_bowed: SevenKeyPatch,
    resp_plucked: SevenKeyPatch,
    gran_precrop: (f32, f32),
    gran_size: f32,
    gran_density: f32,
    gran_pitch: f32,
    gran_spray: f32,
    gran_delay_samples: usize,
    notes: Vec<NoteEvent>,
    gran_replies: Vec<GranReplyEvent>,
}

#[derive(Debug, PartialEq)]
enum TransposeError {
    MidiOutOfRange {
        original_midi: i32,
        transposed: i32,
    },
    FrequencyOutOfSupportedRange {
        midi: i32,
        hz: f32,
        min_hz: f32,
        max_hz: f32,
    },
}

fn midi_to_hz(midi: i32) -> f32 {
    440.0 * 2.0_f32.powf((midi as f32 - 69.0) / 12.0)
}

fn load_recipe(fill_editable_rest: bool) -> Recipe {
    let raw = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/fixtures/call_response_four_bar_v1.json"
    ))
    .expect("read call_response_four_bar_v1.json");
    let v: Value = serde_json::from_str(&raw).expect("parse fixture json");
    assert_eq!(
        v["schema"].as_str(),
        Some("manifold.call_response_four_bar.v1")
    );
    assert_eq!(v["meter"].as_str(), Some("4/4"));
    assert_eq!(v["ppq"].as_u64(), Some(960));

    let init = &v["initial_values"];
    let g = &init["granular_reply_studio_compat"];
    let rest_slot = &v["editable_rest_slot"];
    let events = v["events"].as_array().expect("events array");

    // Verify discrete strictly non-decreasing tick & sequence order in fixture.
    let mut prev_tick = 0u64;
    let mut notes = Vec::new();
    let mut gran_replies = Vec::new();
    for (idx, ev) in events.iter().enumerate() {
        assert_eq!(ev["seq"].as_u64(), Some(idx as u64));
        let tick = ev["tick"].as_u64().expect("tick");
        assert!(
            tick >= prev_tick,
            "events must be ordered by non-decreasing tick"
        );
        prev_tick = tick;

        let lane = ev["lane"].as_str().expect("lane");
        let kind = ev["kind"].as_str().expect("kind");
        match kind {
            "note" => notes.push(NoteEvent {
                lane: lane.to_string(),
                start_tick: tick,
                len_ticks: ev["len"].as_u64().expect("len"),
                midi: ev["midi"].as_i64().expect("midi") as i32,
                velocity: ev["vel"].as_u64().expect("vel") as u8,
                bow_peak: ev.get("bow_peak").and_then(Value::as_f64).map(|x| x as f32),
            }),
            "editable_rest" => {
                if fill_editable_rest {
                    notes.push(NoteEvent {
                        lane: lane.to_string(),
                        start_tick: tick,
                        len_ticks: rest_slot["length_ticks"].as_u64().expect("rest len"),
                        midi: rest_slot["fill_midi_note"].as_i64().expect("fill midi") as i32,
                        velocity: rest_slot["fill_velocity"].as_u64().expect("fill vel") as u8,
                        bow_peak: None,
                    });
                }
            }
            "quarter_reply" => gran_replies.push(GranReplyEvent {
                start_tick: tick,
                position: ev["position"].as_f64().expect("pos") as f32,
            }),
            other => panic!("unexpected event kind: {other}"),
        }
    }

    Recipe {
        bpm: v["bpm"].as_f64().expect("bpm"),
        ppq: v["ppq"].as_u64().expect("ppq"),
        total_ticks: v["total_ticks"].as_u64().expect("total_ticks"),
        call_patch: SevenKeyPatch::from_json(&init["strings_call_plucked_7key"]),
        resp_bowed: SevenKeyPatch::from_json(&init["strings_response_bowed_7key"]),
        resp_plucked: SevenKeyPatch::from_json(&init["strings_response_plucked_alt_7key"]),
        gran_precrop: (
            g["precrop_frac"][0].as_f64().unwrap() as f32,
            g["precrop_frac"][1].as_f64().unwrap() as f32,
        ),
        gran_size: g["grainSize"].as_f64().unwrap() as f32,
        gran_density: g["density"].as_f64().unwrap() as f32,
        gran_pitch: g["pitch"].as_f64().unwrap() as f32,
        gran_spray: g["spray"].as_f64().unwrap() as f32,
        gran_delay_samples: g["delayed_onset_samples_48k"].as_u64().unwrap() as usize,
        notes,
        gran_replies,
    }
}

fn transpose_recipe(
    recipe: &Recipe,
    semitones: i32,
    sample_rate: f32,
) -> Result<Recipe, TransposeError> {
    let (min_hz, max_hz) = PluckedString::supported_freq_range_hz(sample_rate);
    let mut out = recipe.clone();
    for note in &mut out.notes {
        let t = note.midi + semitones;
        if !(0..=127).contains(&t) {
            return Err(TransposeError::MidiOutOfRange {
                original_midi: note.midi,
                transposed: t,
            });
        }
        let hz = midi_to_hz(t);
        if hz < min_hz || hz > max_hz {
            return Err(TransposeError::FrequencyOutOfSupportedRange {
                midi: t,
                hz,
                min_hz,
                max_hz,
            });
        }
        note.midi = t;
    }
    Ok(out)
}

fn tick_to_frame(tick: u64, bpm: f64, ppq: u64) -> usize {
    let sec = (tick as f64 / ppq as f64) * (60.0 / bpm);
    (sec * SR as f64).round() as usize
}

/// Synthetic 450 ms @ 44.1 kHz harmonic chime/formant tap, integer pre-cropped BEFORE resampling
/// to 48 kHz (`P53b`/`P61a` Studio-compatible path).
fn make_precrop_granular_source(precrop: (f32, f32)) -> SharedStereoSource {
    let total_44k1 = 19_845usize; // 450 ms @ 44.1 kHz
    let mut pcm = vec![0.0_f32; total_44k1 * 2];
    for f in 0..total_44k1 {
        let t = f as f32 / SRC_SR;
        let env = (1.0 - (-t * 140.0).exp()) * (-t * 3.5).exp();
        let s = 0.24 * (2.0 * std::f32::consts::PI * 293.66 * t).sin() // D4
            + 0.16 * (2.0 * std::f32::consts::PI * 440.0 * t).sin() // A4
            + 0.10 * (2.0 * std::f32::consts::PI * 659.25 * t).cos(); // E5
        pcm[f * 2] = s * env;
        pcm[f * 2 + 1] = s * env * 0.94;
    }
    let s0 = ((precrop.0 * total_44k1 as f32).round() as usize).min(total_44k1);
    let s1 = ((precrop.1 * total_44k1 as f32).round() as usize).min(total_44k1);
    SharedStereoSource::from_interleaved(
        &pcm[s0 * 2..s1 * 2],
        SRC_SR,
        SR,
        DEFAULT_MAX_SOURCE_FRAMES,
    )
    .expect("valid precropped granular source")
}

struct FourBarOutput {
    mix_l: Vec<f32>,
    mix_r: Vec<f32>,
    resp_l: Vec<f32>,
    gran_l: Vec<f32>,
    first_gran_frame: Option<usize>,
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

fn rms_slice(s: &[f32]) -> f32 {
    let e: f64 = s.iter().map(|&v| (v as f64) * (v as f64)).sum();
    (e / s.len().max(1) as f64).sqrt() as f32
}

/// Render the full 4-bar Call & Response recipe.
/// - `use_bowed_response`: `true` for expressive bowed response (`P65a`), `false` for alternate plucked take.
/// - `preroll_granular`: `true` compensates historical delayed onset (`floor(SR/density) = 3,000` frames)
///   by starting the granular reply `3,000` frames early (`P66a`); `false` starts right on the downbeat
///   for an intentional `62.5 ms` late-attack halo (`P66b`).
fn render_four_bar(
    recipe: &Recipe,
    gran_src: SharedStereoSource,
    use_bowed_response: bool,
    preroll_granular: bool,
    interrupted_pickup_at_frame: Option<usize>,
) -> FourBarOutput {
    let total_frames = tick_to_frame(recipe.total_ticks, recipe.bpm, recipe.ppq);
    let mut call_v = PluckedString::new(SR, recipe.call_patch.to_params());
    let mut resp_v = PluckedString::new(
        SR,
        if use_bowed_response {
            recipe.resp_bowed.to_params()
        } else {
            recipe.resp_plucked.to_params()
        },
    );
    let mut gran_p = GRAN_DEFAULTS;
    gran_p[0] = recipe.gran_size;
    gran_p[1] = recipe.gran_density;
    gran_p[2] = 0.35;
    gran_p[3] = recipe.gran_pitch;
    gran_p[4] = recipe.gran_spray;
    gran_p[5] = 1.0;
    gran_p[7] = 0.0; // Studio default Hann
    gran_p[8] = 1.0; // Source mode
    gran_p[9] = 0.0; // pre-cropped
    gran_p[10] = 1.0;
    // Historical delayed onset (`GranulatorBehavior::default()`, `immediate_first_grain: false`).
    let mut gran_v = Granulator::new_source_only(SR, gran_p, gran_src)
        .expect("gran")
        .with_behavior(GranulatorBehavior {
            reset_seed: Some(12345),
            immediate_first_grain: false,
        });

    let call_notes: Vec<(usize, usize, f32, f32)> = recipe
        .notes
        .iter()
        .filter(|n| n.lane == "call")
        .map(|n| {
            (
                tick_to_frame(n.start_tick, recipe.bpm, recipe.ppq),
                tick_to_frame(n.start_tick + n.len_ticks, recipe.bpm, recipe.ppq),
                midi_to_hz(n.midi),
                n.velocity as f32 / 127.0,
            )
        })
        .collect();
    let resp_notes: Vec<(usize, usize, f32, f32, f32)> = recipe
        .notes
        .iter()
        .filter(|n| n.lane == "response")
        .map(|n| {
            (
                tick_to_frame(n.start_tick, recipe.bpm, recipe.ppq),
                tick_to_frame(n.start_tick + n.len_ticks, recipe.bpm, recipe.ppq),
                midi_to_hz(n.midi),
                n.velocity as f32 / 127.0,
                n.bow_peak.unwrap_or(recipe.resp_bowed.bow_pressure),
            )
        })
        .collect();
    let gran_cues: Vec<(usize, f32)> = recipe
        .gran_replies
        .iter()
        .map(|r| {
            let beat_f = tick_to_frame(r.start_tick, recipe.bpm, recipe.ppq);
            let trig_f = if preroll_granular {
                beat_f.saturating_sub(recipe.gran_delay_samples)
            } else {
                beat_f
            };
            (trig_f, r.position)
        })
        .collect();

    let run_pass = |call_v: &mut PluckedString,
                    resp_v: &mut PluckedString,
                    gran_v: &mut Granulator,
                    limit_frames: usize|
     -> FourBarOutput {
        let mut mix_l = vec![0.0_f32; limit_frames];
        let mut mix_r = vec![0.0_f32; limit_frames];
        let mut resp_l = vec![0.0_f32; limit_frames];
        let mut gran_l = vec![0.0_f32; limit_frames];
        let zero = [0.0_f32; GRID_FRAMES];
        let mut cl = [0.0_f32; GRID_FRAMES];
        let mut cr = [0.0_f32; GRID_FRAMES];
        let mut rl = [0.0_f32; GRID_FRAMES];
        let mut rr = [0.0_f32; GRID_FRAMES];
        let mut gl = [0.0_f32; GRID_FRAMES];
        let mut gr = [0.0_f32; GRID_FRAMES];
        let mut gran_active = false;
        let mut first_gran_frame = None;
        let mut gran_end_frame = 0usize;

        // Render on deterministic `GRID_FRAMES = 64`-sample control sub-blocks (`P62b`) while
        // splitting at exact note/cue start frames so every event fires sample-accurately!
        let mut pos = 0usize;
        while pos < limit_frames {
            let mut step = GRID_FRAMES.min(limit_frames - pos);
            for &(s, _, _, _) in &call_notes {
                if s > pos && s < pos + step {
                    step = s - pos;
                }
            }
            for &(s, _, _, _, _) in &resp_notes {
                if s > pos && s < pos + step {
                    step = s - pos;
                }
            }
            for &(trig, _) in &gran_cues {
                if trig > pos && trig < pos + step {
                    step = trig - pos;
                }
            }

            // 1. Call voice (plucked motif).
            for &(s, _, hz, vel) in &call_notes {
                if s == pos {
                    assert!(call_v.set_parameter(0, hz));
                    call_v.pluck(vel);
                }
            }

            // 2. Response voice (minimal 3-event bow swell/release OR alternate plucked take).
            let mut active_bow_pressure = 0.0_f32;
            for &(s, e, hz, vel, bow_peak) in &resp_notes {
                if s == pos {
                    assert!(resp_v.set_parameter(0, hz));
                    if use_bowed_response {
                        resp_v.pluck(0.22 * vel); // soft transient seed
                    } else {
                        resp_v.pluck(vel);
                    }
                }
                if use_bowed_response && pos >= s && pos < e {
                    let dur = (e - s).max(1) as f32;
                    let rel = (pos - s) as f32 / dur;
                    // Minimal 3-breakpoint bow swell: rise (0..0.30) -> hold/ebb (0.30..0.90) -> release (0.90..1.0).
                    let env = if rel < 0.30 {
                        0.30 + (rel / 0.30) * 0.70
                    } else if rel < 0.90 {
                        1.0 - ((rel - 0.30) / 0.60) * 0.25
                    } else {
                        0.0 // explicit VoiceRelease (`bowPressure -> 0.0`) before note end
                    };
                    active_bow_pressure = bow_peak * env;
                }
            }
            if use_bowed_response {
                assert!(resp_v.set_parameter(5, active_bow_pressure));
            }

            // 3. Quarter-note synced granular reply (active during Bar 2 & Bar 4 reply windows).
            for &(trig, p) in &gran_cues {
                if trig == pos {
                    if !gran_active {
                        gran_v.reset();
                        gran_active = true;
                    }
                    assert!(gran_v.set_parameter(2, p));
                    gran_end_frame = trig + 28_000;
                }
            }
            if gran_active && pos >= gran_end_frame {
                gran_active = false;
                gran_v.reset();
            }

            call_v.process_planar(None, None, [&mut cl[..step], &mut cr[..step]]);
            resp_v.process_planar(None, None, [&mut rl[..step], &mut rr[..step]]);
            if gran_active {
                gran_v.process_planar(
                    [&zero[..step], &zero[..step]],
                    [&mut gl[..step], &mut gr[..step]],
                );
            } else {
                gl[..step].fill(0.0);
                gr[..step].fill(0.0);
            }

            for i in 0..step {
                let idx = pos + i;
                let g_mix = 0.45;
                let ml = cl[i] * 0.55 + rl[i] * 0.65 + gl[i] * g_mix;
                let mr = cr[i] * 0.55 + rr[i] * 0.65 + gr[i] * g_mix;
                assert!(ml.is_finite() && mr.is_finite());
                assert!(ml.abs() <= OFFLINE_STOP_PEAK && mr.abs() <= OFFLINE_STOP_PEAK);
                mix_l[idx] = ml;
                mix_r[idx] = mr;
                resp_l[idx] = rl[i];
                gran_l[idx] = gl[i];
                if first_gran_frame.is_none() && gl[i].abs() > 1e-5 {
                    first_gran_frame = Some(idx);
                }
            }
            pos += step;
        }

        FourBarOutput {
            mix_l,
            mix_r,
            resp_l,
            gran_l,
            first_gran_frame,
        }
    };

    // Fallback 2: Simulate an interrupted mid-loop playback before jumping cleanly back to Bar 1!
    if let Some(interrupt_frame) = interrupted_pickup_at_frame {
        let _partial = run_pass(&mut call_v, &mut resp_v, &mut gran_v, interrupt_frame);
        // Clean pickup recovery: restore recipe initial parameters + reset all three DSP voices
        // (`reset_to(gran_p)` restores initial `position` target as well as PRNG/grains!).
        assert!(resp_v.set_parameter(5, 0.0));
        call_v.reset();
        resp_v.reset();
        gran_v.reset_to(gran_p);
    }

    run_pass(&mut call_v, &mut resp_v, &mut gran_v, total_frames)
}

#[test]
fn p64_p67_four_bar_call_and_response_fixture_render_and_fallbacks() {
    let recipe_rest = load_recipe(false);
    let recipe_filled = load_recipe(true);
    let gran_src = make_precrop_granular_source(recipe_rest.gran_precrop);

    // Verify 4 bars @ 96 BPM = 10.0 s = 480,000 frames (120,000 frames/bar).
    let bar_frames = tick_to_frame(3840, recipe_rest.bpm, recipe_rest.ppq);
    assert_eq!(bar_frames, 120_000);
    assert_eq!(recipe_filled.notes.len(), recipe_rest.notes.len() + 1);

    // 1. P64/P65/P67: Full 4-bar Call + Bowed Response + Pre-Rolled Granular Reply.
    let bowed_preroll = render_four_bar(&recipe_rest, gran_src.clone(), true, true, None);
    let bowed_filled = render_four_bar(&recipe_filled, gran_src.clone(), true, true, None);
    let plucked_alt = render_four_bar(&recipe_rest, gran_src.clone(), false, true, None);
    let bowed_late = render_four_bar(&recipe_rest, gran_src.clone(), true, false, None);

    // All 4 bars contain active musical energy.
    for bar in 0..4usize {
        let b_rms = rms_slice(&bowed_preroll.mix_l[bar * bar_frames..(bar + 1) * bar_frames]);
        assert!(b_rms > 0.02, "bar {} silent ({b_rms})", bar + 1);
    }

    // P64b: Editable rest slot (`bar3_beat3_pickup`, tick 9600 = frame 300,000) keeps Bars 1–2
    // bit-identical while introducing deterministic Bar 3 variation after frame 300,000!
    let edit_frame = tick_to_frame(9600, recipe_rest.bpm, recipe_rest.ppq);
    assert_eq!(
        bowed_preroll.mix_l[..edit_frame]
            .iter()
            .map(|v| v.to_bits())
            .collect::<Vec<_>>(),
        bowed_filled.mix_l[..edit_frame]
            .iter()
            .map(|v| v.to_bits())
            .collect::<Vec<_>>()
    );
    let bar3_diff: f32 = bowed_preroll.mix_l[edit_frame..edit_frame + 12_000]
        .iter()
        .zip(&bowed_filled.mix_l[edit_frame..edit_frame + 12_000])
        .map(|(&a, &b)| (a - b).abs())
        .fold(0.0, f32::max);
    assert!(
        bar3_diff > 0.05,
        "toggling editable rest must produce audible Bar 3 pickup fill (max_diff={bar3_diff})"
    );

    // P65a: Bowed response sustains mid-note energy significantly stronger than alternate plucked
    // take over the held Bar 2 beat 1–2 note (frames 120_000 + 24_000..48_000).
    let bowed_sustain_rms =
        rms_slice(&bowed_preroll.resp_l[bar_frames + 24_000..bar_frames + 48_000]);
    let plucked_sustain_rms =
        rms_slice(&plucked_alt.resp_l[bar_frames + 24_000..bar_frames + 48_000]);
    assert!(
        bowed_sustain_rms > plucked_sustain_rms * 1.5,
        "bowed response ({bowed_sustain_rms:.4}) must sustain stronger than plucked take ({plucked_sustain_rms:.4})"
    );

    // P66a/b: Pre-rolled granular reply lands tightly on Bar 2 downbeat (frame 120,000), whereas
    // intentional late-attack reply blossoms `3,000` frames (`62.5 ms`) behind the downbeat!
    assert!(
        rms_slice(&bowed_preroll.gran_l[bar_frames..bar_frames * 2]) > 0.01,
        "isolated granular reply stem must be audible in Bar 2"
    );
    let pre_first = bowed_preroll.first_gran_frame.expect("preroll gran audio");
    let late_first = bowed_late.first_gran_frame.expect("late gran audio");
    let preroll_err = (pre_first as isize - bar_frames as isize).abs();
    let late_lag = late_first as isize - bar_frames as isize;
    assert!(
        preroll_err <= GRID_FRAMES as isize,
        "pre-rolled granular reply should hit Bar 2 downbeat within 1 control grid (err={preroll_err})"
    );
    assert!(
        (2950..=3128).contains(&late_lag),
        "intentional late attack should bloom ~3000 frames (62.5ms) after Bar 2 downbeat (lag={late_lag})"
    );

    // Fallback 1: Root transposition (+7 st -> A3 Dorian succeeds; -36 st below 20 Hz & +84 st
    // above MIDI 127 fail explicitly with typed range errors).
    let transposed_a = transpose_recipe(&recipe_rest, 7, SR).expect("D3 -> A3 valid");
    let transposed_out = render_four_bar(&transposed_a, gran_src.clone(), true, true, None);
    assert!(rms_slice(&transposed_out.mix_l[..bar_frames]) > 0.02);
    assert!(matches!(
        transpose_recipe(&recipe_rest, -36, SR),
        Err(TransposeError::FrequencyOutOfSupportedRange { .. })
    ));
    assert!(matches!(
        transpose_recipe(&recipe_rest, 84, SR),
        Err(TransposeError::MidiOutOfRange { .. })
    ));

    // Fallback 2: Interrupted mid-Bar 2 loop pickup recovery (`tick 5280` = `frame 165,000`)
    // recovers Bar 1–4 BIT-FOR-BIT IDENTICALLY to a clean fresh start!
    let interrupt_frame = tick_to_frame(5280, recipe_rest.bpm, recipe_rest.ppq);
    let recovered = render_four_bar(&recipe_rest, gran_src, true, true, Some(interrupt_frame));
    let clean_hash = fnv1a_stereo(&bowed_preroll.mix_l, &bowed_preroll.mix_r);
    let recov_hash = fnv1a_stereo(&recovered.mix_l, &recovered.mix_r);
    assert_eq!(
        clean_hash, recov_hash,
        "interrupted loop pickup recovery must match fresh Bar 1 render bit-for-bit"
    );

    println!(
        "P64_67_RENDER bowed_hash={clean_hash:#018x} bowed_sustain_rms={bowed_sustain_rms:.4} plucked_sustain_rms={plucked_sustain_rms:.4} gran_preroll_frame={pre_first} (err={preroll_err}) gran_late_frame={late_first} (lag={late_lag} frames / {:.2} ms) bar3_rest_toggle_diff={bar3_diff:.4} block={BLOCK}",
        late_lag as f64 * 1000.0 / SR as f64
    );
}
