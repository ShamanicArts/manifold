//! P49a-b: Authoritative `DevicePresentationSpec` v1 control samples for `manifold/granulator`
//! and `manifold/plucked-string` plus availability/feature compatibility matrix against
//! Studio pin `cc42fb663b94811eea403b369a63cc8c53659d03`.
//!
//! Pins `fixtures/presentation_compat_cc42fb66_v1.json`:
//! - P49a: Resolves real `granulator_presentation()` and `plucked_string_presentation()`
//!   against their live `CustomNodeFactory::spec()` definitions, exporting authoritative
//!   bounds, defaults, units, display scales, and stable parameter keys.
//! - P49b: Explicitly maps features shared with `cc42fb66`, features added on
//!   `exp/level-3-5-daw-substrate`, and capabilities that **cannot be represented honestly**
//!   on either revision without inventing unsupported DSP/host semantics.
//!
//! Pure upstream test/fixture evidence: zero DSP/ABI/production changes.

use manifold_node::{CustomNodeFactory, DevicePresentationSpec, ResolvedPresentation};
use manifold_pack_spectral::pack::granulator_factory;
use manifold_pack_spectral::presentation::granulator_presentation;
use manifold_pack_synth::pack::plucked_string_factory;
use manifold_pack_synth::presentation::plucked_string_presentation;
use serde_json::{Value, json};

fn round6(v: f32) -> f64 {
    ((v as f64) * 1_000_000.0).round() / 1_000_000.0
}

fn export_validated_presentation(
    factory: &dyn CustomNodeFactory,
    pres: &'static DevicePresentationSpec,
) -> Value {
    let spec = factory.spec();
    let resolved = pres.resolve_against(spec);
    assert!(
        matches!(resolved, ResolvedPresentation::Validated(_)),
        "{} presentation must validate cleanly against factory spec: {resolved:?}",
        spec.type_id
    );

    let controls: Vec<Value> = spec
        .parameters
        .iter()
        .map(|param| {
            let p = pres.parameter(param.id).unwrap_or_else(|| {
                panic!(
                    "missing presentation entry for {}.{}",
                    spec.type_id, param.name
                )
            });
            json!({
                "id": param.id,
                "stable_key": param.name,
                "label": p.label,
                "group_id": p.group_id,
                "unit": p.unit,
                "display_scale": round6(p.display_scale),
                "min": round6(param.min),
                "max": round6(param.max),
                "default": round6(param.default),
                "discrete": param.discrete,
                "scale": format!("{:?}", p.scale),
                "widget": format!("{:?}", p.widget),
                "role": format!("{:?}", p.role),
            })
        })
        .collect();

    json!({
        "type_id": spec.type_id,
        "display_name": spec.display_name,
        "schema_version": pres.schema_version,
        "summary": pres.summary,
        "parameter_count": controls.len(),
        "controls": controls,
    })
}

fn build_fixture() -> Value {
    let gran_factory = granulator_factory();
    let str_factory = plucked_string_factory();

    json!({
        "schema": "manifold.presentation_compat_cc42fb66.v1",
        "studio_reference_pin": "cc42fb663b94811eea403b369a63cc8c53659d03",
        "p49a_validated_presentations": {
            "granulator": export_validated_presentation(&gran_factory, granulator_presentation()),
            "plucked_string": export_validated_presentation(&str_factory, plucked_string_presentation()),
        },
        "p49b_feature_compatibility_vs_cc42fb66": {
            "shared_on_both_pins": [
                "Granulator::new(sr, max_frames, params)",
                "Granulator::load_stereo(Vec<f32>, source_rate) with linear resampling",
                "Granulator::set_parameter / target_parameter / reset / reset_to / process_planar (11 params)",
                "Granulator default onset (wait floor(SR / density) frames)",
                "PluckedString 9-parameter waveguide (audio exciter + control gate + stereo out)",
                "MidiArpeggiator sample-clocked f64 accumulator, same-frame NoteOff-before-NoteOn ties, swing",
                "Shimmer 6-parameter FDN reverb + MultibandDynamics 11-parameter 3-band OTT + signed meter(0..3)"
            ],
            "added_after_cc42fb66_on_upstream_branch": [
                "SharedStereoSource (Arc<[f32]> shared zero-copy storage, validated error enum, strong_count)",
                "Granulator::new_source_only_unloaded (0-byte capture ring)",
                "Granulator::try_install_shared_source / take_shared_source (no-drop RT swap)",
                "Granulator::source_region_bounds (strict half-open [start, end) in-crop wrapping)",
                "Granulator::snapshot_active_grains / active_grain_count (allocation-free GrainSnapshot)",
                "GranulatorBehavior { reset_seed, immediate_first_grain } + reset_with_seed",
                "DevicePresentationSpec v1 (granulator_presentation, plucked_string_presentation, shimmer/multiband presentations)",
                "MidiArpeggiator::timing_snapshot (read-only ArpTimingSnapshot)",
                "PluckedString::supported_freq_range_hz (sample-rate waveguide floor/ceiling query)"
            ],
            "unavailable_cannot_be_represented_honestly": [
                {
                    "device": "manifold/granulator",
                    "capability": "reverse_grain_playback",
                    "reason": "grain increment is 2^(pitch/12) in [0.25, 4.0]; strictly forward-only"
                },
                {
                    "device": "manifold/granulator",
                    "capability": "cc42fb66_in_crop_wrap_isolation",
                    "reason": "on cc42fb66, read_source_stereo wraps modulo full source_len rather than crop_len; pre-crop before load_stereo"
                },
                {
                    "device": "manifold/plucked-string",
                    "capability": "native_midi_input_or_poly_aftertouch",
                    "reason": "node inputs are [Audio(exciter), Control(gate)] only; MIDI pitch/velocity/pressure/pedal belong to host adapter"
                },
                {
                    "device": "midi-arpeggiator",
                    "capability": "native_cc64_sustain_or_ppq_phase_lock",
                    "reason": "CC64 passes through verbatim and apply_host_transport reads tempo_bpm only; sustain and transport restart belong to host"
                },
                {
                    "device": "manifold/shimmer",
                    "capability": "measured_rt60_or_live_meter_or_runtime_sample_rate_change_or_wander_rng_rewind",
                    "reason": "decay param is target decay not measured RT60; meter(0)==None; SR fixed at construction; Wander::reset continues rng"
                },
                {
                    "device": "manifold/multiband-dynamics",
                    "capability": "native_per_band_bypass_or_meter_as_audio_tail_proxy",
                    "reason": "no per-band bypass param (only global mix + band gains, both unsmoothed); meter decay can settle before or after LR4 audio ring"
                }
            ]
        }
    })
}

#[test]
fn p49_presentation_v1_samples_and_cc42fb66_compat_matrix() {
    let generated = build_fixture();
    let fixture_path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/fixtures/presentation_compat_cc42fb66_v1.json"
    );
    let committed: Value = serde_json::from_str(
        &std::fs::read_to_string(fixture_path).expect("read presentation_compat_cc42fb66_v1.json"),
    )
    .expect("parse presentation_compat_cc42fb66_v1.json");
    assert_eq!(
        generated, committed,
        "live P49 presentation/compat fixture drifted from committed presentation_compat_cc42fb66_v1.json"
    );

    let gran = &committed["p49a_validated_presentations"]["granulator"];
    let strings = &committed["p49a_validated_presentations"]["plucked_string"];
    assert_eq!(gran["parameter_count"].as_u64(), Some(11));
    assert_eq!(strings["parameter_count"].as_u64(), Some(9));
    assert!(
        committed["p49b_feature_compatibility_vs_cc42fb66"]
            ["unavailable_cannot_be_represented_honestly"]
            .as_array()
            .unwrap()
            .len()
            >= 6
    );
}
