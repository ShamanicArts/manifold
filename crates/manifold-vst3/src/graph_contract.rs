//! Stable, project-sized host slots for authored graph projects.
use manifold_core::events::EventKind;
use manifold_native::parameters::{HostSlots, HostSurface, host_slots, normalized_host_values};
use manifold_native::project::NativeProject;
use std::collections::BTreeMap;

/// Dedicated VST3 factory preset selection parameter ID (`kIsProgramChange | kIsList`),
/// placed right below `BYPASS_PARAM_ID` and above every host parameter slot.
pub(crate) const PROGRAM_CHANGE_PARAM_ID: u32 = BYPASS_PARAM_ID - 1;

/// Dedicated VST3 bypass parameter ID (`ParameterInfo::kIsBypass`), cleanly
/// below `MIDI_PARAM_BASE` and above every host parameter slot.
pub(crate) const BYPASS_PARAM_ID: u32 = MIDI_PARAM_BASE - 1;

/// Dedicated non-colliding VST3 ParamID block for `IMidiMapping` (CC 0–127,
/// Channel Aftertouch 128, Pitch Bend 129) across up to 16 event buses × 16 channels.
pub(crate) const MIDI_PARAM_BASE: u32 = 0x4000_0000;
const MIDI_PARAM_MASK: u32 = 0xF000_0000;
pub(crate) const MIDI_CTRL_AFTERTOUCH: i16 = 128;
pub(crate) const MIDI_CTRL_PITCH_BEND: i16 = 129;
pub(crate) const MIDI_CHANNELS: usize = 16;
pub(crate) const MIDI_CONTROLLERS: usize = (MIDI_CTRL_PITCH_BEND as usize) + 1;
pub(crate) const MIDI_PARAMS_PER_BUS: usize = MIDI_CHANNELS * MIDI_CONTROLLERS;

pub(crate) fn encode_midi_param(bus: i32, channel: i16, ctrl: i16) -> Option<u32> {
    if !(0..16).contains(&bus)
        || !(0..16).contains(&channel)
        || !(0..=MIDI_CTRL_PITCH_BEND).contains(&ctrl)
    {
        return None;
    }
    Some(MIDI_PARAM_BASE | ((bus as u32) << 12) | ((channel as u32) << 8) | (ctrl as u32))
}

pub(crate) fn decode_midi_param_coords(id: u32) -> Option<(i32, i16, i16)> {
    if (id & MIDI_PARAM_MASK) != MIDI_PARAM_BASE {
        return None;
    }
    let bus = ((id >> 12) & 0x0F) as i32;
    let channel = ((id >> 8) & 0x0F) as i16;
    let ctrl = (id & 0xFF) as i16;
    if ctrl > MIDI_CTRL_PITCH_BEND {
        return None;
    }
    Some((bus, channel, ctrl))
}

pub(crate) fn decode_midi_param(id: u32, normalized: f64) -> Option<(usize, EventKind)> {
    if (id & MIDI_PARAM_MASK) != MIDI_PARAM_BASE || !normalized.is_finite() {
        return None;
    }
    let bus = ((id >> 12) & 0x0F) as usize;
    let channel = ((id >> 8) & 0x0F) as u8;
    let ctrl = (id & 0xFF) as i16;
    let norm = normalized.clamp(0.0, 1.0);
    let kind = match ctrl {
        120 => EventKind::Panic,
        123 => EventKind::AllNotesOff,
        0..=127 => EventKind::ControlChange {
            channel,
            controller: ctrl as u8,
            value: (norm * 127.0).round() as u8,
        },
        MIDI_CTRL_AFTERTOUCH => EventKind::ChannelPressure {
            channel,
            pressure: (norm * 127.0).round() as u8,
        },
        MIDI_CTRL_PITCH_BEND => EventKind::PitchBend {
            channel,
            value: (norm * 16383.0).round() as u16,
        },
        _ => return None,
    };
    Some((bus, kind))
}

/// Strip adapter-only fields before strict project or package validation.
/// Saved parameter values already include any edits made after selecting a
/// program. The index is display state and must never trigger a preset load.
pub(crate) fn strip_vst3_state(bytes: Vec<u8>) -> (bool, u32, Vec<u8>) {
    let Ok(mut doc) = serde_json::from_slice::<serde_json::Value>(&bytes) else {
        return (false, 0, bytes);
    };
    let mut remove = |key: &str| {
        let top = doc.as_object_mut().and_then(|map| map.remove(key));
        doc.get_mut("state")
            .and_then(|state| state.as_object_mut())
            .and_then(|map| map.remove(key))
            .or(top)
    };
    let bypass = remove("vst3Bypass");
    let program = remove("vst3Program");
    if bypass.is_none() && program.is_none() {
        return (false, 0, bytes);
    }
    let bypassed = bypass.and_then(|v| v.as_bool()).unwrap_or(false);
    let state = doc.get("state").unwrap_or(&doc);
    let index = program
        .and_then(|v| v.as_u64())
        .and_then(|n| u32::try_from(n).ok())
        .filter(|&n| state["presets"].get(n as usize).is_some())
        .unwrap_or(0);
    (bypassed, index, serde_json::to_vec(&doc).unwrap_or(bytes))
}

#[allow(dead_code)]
pub(crate) const DEFAULT_PROJECT: &[u8] = crate::product::COMPILED_DEFAULT_GRAPH;
pub(crate) fn default_project() -> &'static [u8] {
    crate::product::default_graph()
}
pub(crate) fn slot_descriptors(project: &NativeProject) -> HostSlots {
    host_slots(
        project,
        HostSurface::for_product(crate::product::exported()),
    )
}
pub(crate) fn normalized_values(slots: &HostSlots) -> BTreeMap<usize, f64> {
    normalized_host_values(slots)
        .into_iter()
        .map(|(slot, value)| (slot, value as f64))
        .collect()
}

pub(crate) fn host_ids_fit(project: &NativeProject) -> bool {
    // VST3 reserves the upper half of ParamID for the host; Manifold reserves
    // PROGRAM_CHANGE_PARAM_ID, BYPASS_PARAM_ID and MIDI_PARAM_BASE..0x5000_0000.
    manifold_native::parameters::host_ids_fit(
        project,
        HostSurface::for_product(crate::product::exported()),
        PROGRAM_CHANGE_PARAM_ID - 1,
    )
}
