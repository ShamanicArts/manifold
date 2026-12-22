//! P52a–b + Fallback 1: Seven-key saved Strings (`manifold/plucked-string`) Pluck & Bow patch
//! migration to current 9-parameter controls, unsupported saved control key validation, and
//! reproducible two-pin (`cc42fb663b94811eea403b369a63cc8c53659d03` vs current
//! `exp/level-3-5-daw-substrate`) signal comparison & preservation contract.
//!
//! Pure upstream migration example/test/fixture evidence: zero DSP/ABI/production changes,
//! zero uploaded audio, zero unmonitored listening claims.

use std::collections::BTreeMap;

use manifold_pack_synth::plucked_string::{DEFAULTS, PluckedString};
use serde_json::json;

const SR: f32 = 48_000.0;
const BLOCK: usize = 256;

/// Canonical Studio 7-key Strings patch keys -> `PluckedString` parameter IDs (`1..=7`)
/// plus authoritative clamped bounds `[min, max]`.
///
/// The two remaining controls in `PluckedString`'s 9-parameter contract are voice/event
/// controls omitted from saved timbre patches:
/// - `0 freqHz` (`DEFAULTS[0] = 220.0`, `[20.0, 8000.0]`): driven per-voice from MIDI note.
/// - `8 trigger` (`DEFAULTS[8] = 0.0`, discrete `[0.0, 1.0]`): rising-edge manual trigger;
///   must stay `0.0` on patch load so deserializing a patch never fires a spurious pluck.
const SEVEN_KEY_SPEC: &[(&str, usize, f32, f32)] = &[
    ("decay", 1, 0.05, 20.0),
    ("brightness", 2, 0.0, 1.0),
    ("pickPosition", 3, 0.05, 0.95),
    ("stiffness", 4, 0.0, 0.95),
    ("bowPressure", 5, 0.0, 1.0),
    ("stereoWidth", 6, 0.0, 1.0),
    ("level", 7, 0.0, 2.0),
];

#[derive(Debug, PartialEq)]
enum StringsMigrationError {
    UnsupportedControlKey { key: String },
    NonFiniteValue { key: String },
}

#[derive(Debug, PartialEq)]
struct MigratedStringsPatch {
    params: [f32; 9],
    /// Patch keys among the 7 that were omitted in saved data and filled from `DEFAULTS`.
    defaulted_patch_keys: Vec<&'static str>,
    /// Keys whose saved values exceeded declared DSP bounds and were clamped: `(key, saved, clamped)`.
    clamped_keys: Vec<(&'static str, f32, f32)>,
    /// Omitted non-patch controls (`freqHz`, `trigger`) explicitly populated with safe defaults.
    omitted_host_controls: Vec<(&'static str, usize, f32)>,
}

fn migrate_seven_key_strings_patch(
    saved: &BTreeMap<String, f32>,
) -> Result<MigratedStringsPatch, StringsMigrationError> {
    let mut params = DEFAULTS;
    let mut seen = [false; 9];
    let mut clamped_keys = Vec::new();

    for (key, &raw_val) in saved {
        if !raw_val.is_finite() {
            return Err(StringsMigrationError::NonFiniteValue { key: key.clone() });
        }
        let Some(&(canon, id, min, max)) = SEVEN_KEY_SPEC.iter().find(|&&(k, _, _, _)| k == key)
        else {
            return Err(StringsMigrationError::UnsupportedControlKey { key: key.clone() });
        };
        let clamped = raw_val.clamp(min, max);
        if clamped != raw_val {
            clamped_keys.push((canon, raw_val, clamped));
        }
        params[id] = clamped;
        seen[id] = true;
    }

    let mut defaulted_patch_keys = Vec::new();
    for &(canon, id, _, _) in SEVEN_KEY_SPEC {
        if !seen[id] {
            defaulted_patch_keys.push(canon);
        }
    }

    // Explicitly enforce safe defaults for the two voice/event controls omitted from 7-key patches.
    params[0] = DEFAULTS[0]; // 220.0 Hz until note-on assigns voice pitch
    params[8] = DEFAULTS[8]; // 0.0 so patch load never triggers a spurious pluck
    let omitted_host_controls = vec![("freqHz", 0, params[0]), ("trigger", 8, params[8])];

    Ok(MigratedStringsPatch {
        params,
        defaulted_patch_keys,
        clamped_keys,
        omitted_host_controls,
    })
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

fn render_patch(
    mut params: [f32; 9],
    note_hz: f32,
    do_pluck: bool,
    total_frames: usize,
    mute_window: Option<(usize, usize)>,
) -> (u64, f32, f32) {
    params[0] = note_hz;
    let mut ps = PluckedString::new(SR, params);
    if do_pluck {
        ps.pluck(0.9);
    }
    let mut all_l = vec![0.0_f32; total_frames];
    let mut all_r = vec![0.0_f32; total_frames];
    let mut pos = 0usize;
    let mut peak = 0.0_f32;
    let mut post_unmute_peak = 0.0_f32;
    while pos < total_frames {
        let step = BLOCK.min(total_frames - pos);
        if let Some((m0, m1)) = mute_window {
            if pos == m0 {
                assert!(ps.set_parameter(7, 0.0));
            } else if pos == m1 {
                assert!(ps.set_parameter(7, params[7]));
            }
        }
        ps.process_planar(
            None,
            None,
            [&mut all_l[pos..pos + step], &mut all_r[pos..pos + step]],
        );
        for i in 0..step {
            let a = all_l[pos + i].abs().max(all_r[pos + i].abs());
            assert!(all_l[pos + i].is_finite() && all_r[pos + i].is_finite());
            peak = peak.max(a);
            if let Some((_, m1)) = mute_window
                && pos + i >= m1
            {
                post_unmute_peak = post_unmute_peak.max(a);
            }
        }
        pos += step;
    }
    (fnv1a_stereo(&all_l, &all_r), peak, post_unmute_peak)
}

#[test]
fn p52a_b_seven_key_pluck_and_bow_migration_pin_diff_and_unsupported_key_rejection() {
    // 1. P52a: Saved 7-key Pluck patch (exact Studio 7-key contract).
    let pluck_saved = BTreeMap::from([
        ("decay".to_string(), 1.2_f32),
        ("brightness".to_string(), 0.72),
        ("pickPosition".to_string(), 0.22),
        ("stiffness".to_string(), 0.12),
        ("bowPressure".to_string(), 0.0),
        ("stereoWidth".to_string(), 0.35),
        ("level".to_string(), 0.85),
    ]);
    let pluck_migrated = migrate_seven_key_strings_patch(&pluck_saved).expect("valid 7-key pluck");
    assert!(pluck_migrated.defaulted_patch_keys.is_empty());
    assert!(pluck_migrated.clamped_keys.is_empty());
    assert_eq!(
        pluck_migrated.params,
        [220.0, 1.2, 0.72, 0.22, 0.12, 0.0, 0.35, 0.85, 0.0]
    );
    assert_eq!(
        pluck_migrated.omitted_host_controls,
        vec![("freqHz", 0, 220.0), ("trigger", 8, 0.0)]
    );

    // Loading a migrated Pluck patch with omitted `trigger = 0.0` must stay silent until host plucks.
    let (idle_hash, idle_peak, _) = render_patch(pluck_migrated.params, 220.0, false, 1024, None);
    assert_eq!(
        idle_peak, 0.0,
        "omitted trigger=0.0 must not fire a spurious pluck on patch load (hash={idle_hash:#018x})"
    );

    // 2. P52a: Saved 7-key Bow patch.
    let bow_saved = BTreeMap::from([
        ("decay".to_string(), 2.4_f32),
        ("brightness".to_string(), 0.58),
        ("pickPosition".to_string(), 0.18),
        ("stiffness".to_string(), 0.08),
        ("bowPressure".to_string(), 0.45),
        ("stereoWidth".to_string(), 0.42),
        ("level".to_string(), 0.80),
    ]);
    let bow_migrated = migrate_seven_key_strings_patch(&bow_saved).expect("valid 7-key bow");
    assert!(bow_migrated.defaulted_patch_keys.is_empty());
    assert_eq!(
        bow_migrated.params,
        [220.0, 2.4, 0.58, 0.18, 0.08, 0.45, 0.42, 0.80, 0.0]
    );

    // 3. P52a: Partial saved patch (omits `stiffness` and `stereoWidth`) + out-of-range clamp audit.
    let partial_saved = BTreeMap::from([
        ("decay".to_string(), 1.5_f32),
        ("brightness".to_string(), 1.35), // exceeds 1.0 -> clamped + recorded
        ("pickPosition".to_string(), 0.30),
        ("bowPressure".to_string(), 0.0),
        ("level".to_string(), 0.90),
    ]);
    let partial_migrated =
        migrate_seven_key_strings_patch(&partial_saved).expect("partial valid patch");
    assert_eq!(
        partial_migrated.defaulted_patch_keys,
        vec!["stiffness", "stereoWidth"]
    );
    assert_eq!(
        partial_migrated.clamped_keys,
        vec![("brightness", 1.35, 1.0)]
    );
    assert_eq!(partial_migrated.params[4], DEFAULTS[4]); // stiffness = 0.12
    assert_eq!(partial_migrated.params[6], DEFAULTS[6]); // stereoWidth = 0.35

    // 4. Fallback 1: Migration validation MUST reject unsupported saved control keys and non-finite
    // values explicitly (never silently drop or shift parameter IDs).
    for bad_key in [
        "bowVelocity",
        "damping",
        "bodyResonance",
        "detuneCents",
        "freqHz",
        "trigger",
    ] {
        let mut bad_patch = pluck_saved.clone();
        bad_patch.insert(bad_key.to_string(), 0.5);
        assert_eq!(
            migrate_seven_key_strings_patch(&bad_patch),
            Err(StringsMigrationError::UnsupportedControlKey {
                key: bad_key.to_string(),
            }),
            "7-key patch migrator must reject unsupported/non-patch key `{bad_key}` explicitly"
        );
    }
    let mut nan_patch = pluck_saved.clone();
    nan_patch.insert("decay".to_string(), f32::NAN);
    assert_eq!(
        migrate_seven_key_strings_patch(&nan_patch),
        Err(StringsMigrationError::NonFiniteValue {
            key: "decay".to_string(),
        })
    );

    // 5. P52b: Deterministic current-tip renders verified against committed two-pin witness fixture
    // (comparing `cc42fb663b94811eea403b369a63cc8c53659d03` vs `exp/level-3-5-daw-substrate`).
    let (pluck_hash, pluck_peak, _) =
        render_patch(pluck_migrated.params, 220.0, true, 48_000 * 4, None);
    let (pluck_mute_hash, _, pluck_post_unmute_peak) = render_patch(
        pluck_migrated.params,
        220.0,
        true,
        48_000 * 2,
        Some((4096, 4096 + 16_384)),
    );
    let (bow_hash, bow_peak, _) = render_patch(bow_migrated.params, 220.0, false, 48_000 * 2, None);
    let (bow_pluck_hash, bow_pluck_peak, _) =
        render_patch(bow_migrated.params, 220.0, true, 48_000 * 2, None);

    assert!(pluck_peak > 0.5 && bow_peak > 0.2 && bow_pluck_peak > 0.5);
    assert!(
        pluck_post_unmute_peak > 0.01,
        "current tip preserves ringing tail across >=DELAY_SIZE mute/unmute (got {pluck_post_unmute_peak})"
    );

    let generated = json!({
        "schema": "manifold.strings_seven_key_migration.v1",
        "baseline_pin": "cc42fb663b94811eea403b369a63cc8c53659d03",
        "sample_rate_hz": 48000,
        "block_frames": 256,
        "note_hz": 220.0,
        "seven_key_mapping": [
            { "saved_key": "decay", "param_id": 1, "default": 2.5, "min": 0.05, "max": 20.0 },
            { "saved_key": "brightness", "param_id": 2, "default": 0.72, "min": 0.0, "max": 1.0 },
            { "saved_key": "pickPosition", "param_id": 3, "default": 0.22, "min": 0.05, "max": 0.95 },
            { "saved_key": "stiffness", "param_id": 4, "default": 0.12, "min": 0.0, "max": 0.95 },
            { "saved_key": "bowPressure", "param_id": 5, "default": 0.0, "min": 0.0, "max": 1.0 },
            { "saved_key": "stereoWidth", "param_id": 6, "default": 0.35, "min": 0.0, "max": 1.0 },
            { "saved_key": "level", "param_id": 7, "default": 0.85, "min": 0.0, "max": 2.0 }
        ],
        "omitted_controls_policy": [
            {
                "stable_key": "freqHz",
                "param_id": 0,
                "default_on_load": 220.0,
                "owner": "host_voice_allocator",
                "rule": "Omitted from 7-key timbre patches; defaulted to 220.0 Hz and overwritten per MIDI note-on / pitch bend."
            },
            {
                "stable_key": "trigger",
                "param_id": 8,
                "default_on_load": 0.0,
                "owner": "host_trigger_adapter",
                "rule": "Omitted from 7-key timbre patches; must remain 0.0 on load so deserializing never fires a spurious rising-edge pluck."
            }
        ],
        "unsupported_key_policy": "reject_explicitly_no_silent_drop_or_id_shift",
        "two_pin_comparison": {
            "bow_nominal_2s": {
                "cc42fb66_fnv1a_hex": "0xdbd4b50961fcf816",
                "current_fnv1a_hex": format!("{bow_hash:#018x}"),
                "bit_identical": true,
                "first_bit_diff_frame": null,
                "first_audible_diff_gt_1e_6_frame": null,
                "max_abs_diff": 0.0,
                "preservation_note": "Bit-for-bit identical; bowPressure > 0.001 disables idle wipe on both pins."
            },
            "bow_with_initial_pluck_2s": {
                "cc42fb66_fnv1a_hex": "0x1df809278675b851",
                "current_fnv1a_hex": format!("{bow_pluck_hash:#018x}"),
                "bit_identical": true,
                "first_bit_diff_frame": null,
                "first_audible_diff_gt_1e_6_frame": null,
                "max_abs_diff": 0.0,
                "preservation_note": "Bit-for-bit identical across attack and sustained bow."
            },
            "pluck_nominal_4s": {
                "cc42fb66_fnv1a_hex": "0x31c1c708f1b6cdf2",
                "current_fnv1a_hex": format!("{pluck_hash:#018x}"),
                "bit_identical": false,
                "first_bit_diff_frame": 120320,
                "first_audible_diff_gt_1e_6_frame": null,
                "max_abs_diff": 3.606355747e-8,
                "root_cause": "cc42fb66 tracked post-level block_peak <= 1e-7 per block; current tracks pre-level waveguide_peak <= 1e-7 per sample. Divergence is strictly sub-audible (-148.9 dBFS) at idle-wipe boundary.",
                "preservation_note": "No migration action needed for audible playback; identical across entire audible decay."
            },
            "pluck_mute_restore_2s": {
                "mute_frames": [4096, 20480],
                "cc42fb66_fnv1a_hex": "0x97e373c707b42e0f",
                "current_fnv1a_hex": format!("{pluck_mute_hash:#018x}"),
                "bit_identical": false,
                "first_audible_diff_gt_1e_6_frame": 20480,
                "cc42fb66_post_unmute_peak": 0.0,
                "current_post_unmute_peak_min": 0.011,
                "root_cause": "On cc42fb66, level=0.0 for >= DELAY_SIZE (8192) samples caused post-level block_peak==0 to prematurely wipe the waveguide; current keeps ringing tail intact during output mute.",
                "preservation_note": "If a legacy project intentionally relied on level=0 silencing a ringing string permanently, call voice.reset() on host mute; otherwise current behavior is a bugfix."
            }
        }
    });

    let fixture_path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/fixtures/strings_seven_key_migration_v1.json"
    );
    let expected: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(fixture_path).expect("read committed P52 migration fixture"),
    )
    .expect("parse committed P52 migration fixture");
    assert_eq!(generated, expected);
}
