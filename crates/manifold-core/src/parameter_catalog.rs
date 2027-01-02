//! Numeric parameter contract for core `manifold-core` kernels.
//! Official pack nodes (`manifold-pack-*`) and third-party custom nodes own
//! their parameter contracts through `CustomNodeFactory::spec()`.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ParameterSpec {
    pub id: u32,
    pub min: f64,
    pub max: f64,
    pub default: f64,
    pub discrete: bool,
}

const fn p(id: u32, min: f64, max: f64, default: f64, discrete: bool) -> ParameterSpec {
    ParameterSpec {
        id,
        min,
        max,
        default,
        discrete,
    }
}

// Live inputs can require microphone preamplification; the gain kernel already
// supports this range without changing its smoothing or callback allocation.
const GAIN: [ParameterSpec; 1] = [p(0, 0.0, 8.0, 0.7, false)];
const ADSR: [ParameterSpec; 6] = [
    p(0, 0.0001, 5.0, 0.05, false),
    p(1, 0.001, 5.0, 0.2, false),
    p(2, 0.0, 1.0, 0.7, false),
    p(3, 0.001, 10.0, 0.4, false),
    p(4, 0.0, 1.0, 0.0, true),
    p(5, 0.0, 1_000_000.0, 0.0, true),
];
const fn mixer_parameters<const N: usize>(inputs: usize) -> [ParameterSpec; N] {
    let mut result = [p(0, 0.0, 2.0, 1.0, false); N];
    let mut index = 0;
    while index < inputs {
        result[index + 1] = p(index as u32 + 1, 0.0, 2.0, 1.0, false);
        result[inputs + index + 1] = p(index as u32 + 33, -1.0, 1.0, 0.0, false);
        index += 1;
    }
    result
}
const MIXER: [ParameterSpec; 65] = mixer_parameters(32);

/// Stable per-input identities: existing gain/pan IDs keep their meaning when
/// ports grow. IDs 65/66 remain the two-input mixer's linked controls.
pub fn mixer_input_parameter(index: usize, pan: bool) -> Option<u32> {
    let id = if index < 32 {
        index + if pan { 33 } else { 1 }
    } else {
        index
            .checked_sub(32)?
            .checked_mul(2)?
            .checked_add(67 + usize::from(pan))?
    };
    u32::try_from(id).ok()
}

pub fn mixer_input_for_parameter(id: u32) -> Option<(usize, bool)> {
    match id {
        1..=32 => Some((id as usize - 1, false)),
        33..=64 => Some((id as usize - 33, true)),
        67.. => Some(((id as usize - 67) / 2 + 32, id.is_multiple_of(2))),
        _ => None,
    }
}

pub fn mixer_parameter(inputs: usize, id: u32) -> Option<ParameterSpec> {
    if id == 0 {
        return Some(MIXER[0]);
    }
    let (index, pan) = mixer_input_for_parameter(id)?;
    if index >= inputs {
        return None;
    }
    Some(if pan {
        p(id, -1.0, 1.0, 0.0, false)
    } else {
        p(id, 0.0, 2.0, 1.0, false)
    })
}

pub fn configured_mixer_parameters(inputs: usize) -> impl Iterator<Item = ParameterSpec> {
    std::iter::once(MIXER[0]).chain([false, true].into_iter().flat_map(move |pan| {
        (0..inputs).filter_map(move |index| {
            mixer_input_parameter(index, pan).and_then(|id| mixer_parameter(inputs, id))
        })
    }))
}

const CROSSFADER: [ParameterSpec; 3] = [
    p(0, -1.0, 1.0, 0.0, false),
    p(1, 0.0, 1.0, 1.0, false),
    p(2, 0.0, 1.0, 1.0, false),
];
const RING_MODULATOR: [ParameterSpec; 5] = [
    p(0, 0.1, 8000.0, 180.0, false),
    p(1, 0.0, 1.0, 1.0, false),
    p(2, 0.0, 1.0, 1.0, false),
    p(3, 0.0, 180.0, 0.0, false),
    p(4, 0.0, 1.0, 1.0, true),
];
const AUDIO_FM: [ParameterSpec; 2] = [p(0, 0.0, 1.0, 0.0, false), p(1, 0.0, 1.0, 0.0, false)];
const AUDIO_SYNC: [ParameterSpec; 2] = AUDIO_FM;

const SVF: [ParameterSpec; 4] = [
    p(0, 0.0, 3.0, 0.0, true),
    p(1, 20.0, 20000.0, 3200.0, false),
    p(2, 0.1, 1.0, 0.75, false),
    p(3, 0.0, 10.0, 0.0, false),
];

const MODULATED_SVF: [ParameterSpec; 5] = [
    p(0, 0.0, 3.0, 0.0, true),
    p(1, 20.0, 20000.0, 3200.0, false),
    p(2, 0.1, 1.0, 0.75, false),
    p(3, 0.0, 20000.0, 2000.0, false),
    p(4, 0.0, 10.0, 0.0, false),
];

const OSCILLATOR: [ParameterSpec; 3] = [
    p(0, 0.0, 4.0, 0.0, true),
    p(1, 20.0, 16000.0, 220.0, false),
    p(2, 0.0, 1.0, 0.4, false),
];
const EXTENDED_OSCILLATOR: [ParameterSpec; 17] = [
    p(0, 0.0, 7.0, 1.0, true),
    p(1, 20.0, 16000.0, 220.0, false),
    p(2, 0.0, 1.0, 0.4, false),
    p(3, 0.0, 1.0, 0.0, true),
    p(4, 0.01, 0.99, 0.5, false),
    p(5, 0.0, 20.0, 0.0, false),
    p(6, 0.0, 3.0, 0.0, true),
    p(7, -1.0, 1.0, 0.0, false),
    p(8, 0.0, 1.0, 1.0, false),
    p(9, 0.0, 1.0, 0.0, true),
    p(10, 1.0, 8.0, 1.0, false),
    p(11, 0.0, 100.0, 0.0, false),
    p(12, 0.0, 1.0, 0.0, false),
    p(13, 0.0, 1.0, 0.0, true),
    p(14, 1.0, 32.0, 8.0, false),
    p(15, -1.0, 1.0, 0.0, false),
    p(16, 0.0, 1.0, 0.0, false),
];
const PULSE_OSCILLATOR: [ParameterSpec; 3] = [
    p(1, 20.0, 16000.0, 220.0, false),
    p(2, 0.0, 1.0, 0.4, false),
    p(4, 0.01, 0.99, 0.25, false),
];

const NOISE: [ParameterSpec; 3] = [
    p(0, 0.0, 1.0, 0.08, false),
    p(1, 0.0, 1.0, 0.5, false),
    p(2, 0.0, 1.0, 1.0, false),
];
const LFO: [ParameterSpec; 7] = [
    p(0, 0.0, 5.0, 0.0, true),
    p(1, 0.05, 20.0, 2.0, false),
    p(2, 0.0, 1.0, 0.0, true),
    p(3, 0.0, 8.0, 4.0, true),
    p(4, 20.0, 300.0, 120.0, false),
    p(5, 0.0, 1.0, 0.0, true),
    p(6, 0.0, 1.0, 0.0, false),
];
const MODULATED_GAIN: [ParameterSpec; 2] =
    [p(0, 0.0, 2.0, 0.5, false), p(1, -2.0, 2.0, 0.4, false)];
const SLEW_CONTROL: [ParameterSpec; 3] = [
    p(0, 0.0, 96000.0, 16.0, false),
    p(1, 0.0, 96000.0, 16.0, false),
    p(2, 0.0, 1.0, 0.0, true),
];
const ATTENUVERTER_BIAS: [ParameterSpec; 3] = [
    p(0, -1.0, 1.0, 1.0, false),
    p(1, -1.0, 1.0, 0.0, false),
    p(2, 0.0, 1.0, 0.0, true),
];
const SAMPLE_HOLD: [ParameterSpec; 1] = [p(0, 0.0, 2.0, 0.0, true)];
const CV_MIX: [ParameterSpec; 6] = [
    p(0, 0.0, 1.0, 1.0, false),
    p(1, 0.0, 1.0, 0.5, false),
    p(2, 0.0, 1.0, 0.0, false),
    p(3, 0.0, 1.0, 0.0, false),
    p(4, -1.0, 1.0, 0.0, false),
    p(5, 0.0, 1.0, 0.0, true),
];
const CV_COMPARE: [ParameterSpec; 3] = [
    p(0, 0.0, 2.0, 0.0, true),
    p(1, -1.0, 1.0, 0.0, false),
    p(2, 0.0, 0.5, 0.05, false),
];
const CONTROL_VALUE: [ParameterSpec; 1] = [p(0, -1_000_000.0, 1_000_000.0, 0.0, false)];
const CV_MATH: [ParameterSpec; 2] = [
    p(0, 0.0, 7.0, 0.0, true),
    p(1, -1_000_000.0, 1_000_000.0, 0.0, false),
];
const CV_CURVE: [ParameterSpec; 2] = [p(0, 0.0, 4.0, 0.0, true), p(1, 0.0, 1.0, 1.0, false)];
const CV_SELECT: [ParameterSpec; 1] = [p(0, 0.0, 7.0, 0.0, true)];
const AUDIO_SWITCH: [ParameterSpec; 1] = [p(0, 0.0, 1.0, 0.0, true)];
const MIDI_SWITCH: [ParameterSpec; 1] = [p(0, 0.0, 1.0, 0.0, true)];
const MIDI_CHANNEL_SPLIT: [ParameterSpec; 1] = [p(0, 0.0, 15.0, 0.0, true)];
const MIDI_NOTE_SPLIT: [ParameterSpec; 1] = [p(0, 0.0, 127.0, 60.0, true)];
const FEEDBACK_ZONE: [ParameterSpec; 6] = [
    p(0, 1.0, 4096.0, 1.0, false),
    p(1, -0.9995, 0.9995, 0.5, false),
    p(2, 40.0, 24_000.0, 24_000.0, false),
    p(3, 0.0, 1.0, 0.0, false),
    p(4, 0.0, 1.0, 1.0, false),
    p(5, 0.0, 1.0, 0.0, true),
];
const FEEDBACK_SEND: [ParameterSpec; 4] = [
    p(0, 0.0, 1.25, 0.5, false),
    p(1, 0.0, 1.0, 0.0, false),
    p(2, 0.0, 1.0, 0.0, true),
    p(3, 0.0, 1.0, 1.0, true),
];
const FEEDBACK_RETURN: [ParameterSpec; 4] = [
    p(0, 0.75, 5000.0, 250.0, false),
    p(1, 0.0, 2.0, 1.0, false),
    p(2, 0.0, 5000.0, 0.0, false),
    p(3, 0.0, 1.0, 0.0, false),
];
const CV_CONVERT: [ParameterSpec; 1] = [p(0, 0.0, 9.0, 0.0, true)];
const CLOCK: [ParameterSpec; 6] = [
    p(0, 20.0, 300.0, 120.0, false),
    p(1, 0.0, 9.0, 2.0, true),
    p(2, 0.0, 1.0, 1.0, true),
    p(3, 0.05, 0.95, 0.5, false),
    p(4, 0.0, 0.75, 0.0, false),
    p(5, 0.0, 1.0, 0.0, true),
];
const RAMP: [ParameterSpec; 2] = [
    p(0, 1.0, 600_000.0, 1000.0, false),
    p(1, 0.0, 2.0, 0.0, true),
];
const EDGE_DETECTOR: [ParameterSpec; 2] =
    [p(0, -1.0, 1.0, 0.5, false), p(1, 0.0, 1000.0, 0.0, false)];
const SIGNAL_ANALYSIS: [ParameterSpec; 4] = [
    p(0, 1.0, 2000.0, 50.0, false),
    p(1, 1.0, 5000.0, 300.0, false),
    p(2, 20.0, 5000.0, 60.0, false),
    p(3, 20.0, 8000.0, 2000.0, false),
];
const VOICE_ALLOCATOR: [ParameterSpec; 5] = [
    p(0, 0.0, 48.0, 2.0, false),
    p(1, 0.0, 2.0, 0.0, true),
    p(2, 0.0, 96.0, 48.0, false),
    p(3, 0.0, 2.0, 0.0, true),
    p(4, 0.0, 1000.0, 0.0, false),
];
const KEYTRACK: [ParameterSpec; 3] = [
    p(0, 0.0, 127.0, 60.0, false),
    p(1, -24.0, 24.0, 0.0, false),
    p(2, 0.0, 2.0, 1.0, true),
];
const PITCH_MOTION: [ParameterSpec; 6] = [
    p(0, 0.0, 2.0, 0.0, true),
    p(1, 0.0, 1.0, 0.5, false),
    p(2, 0.0, 1.0, 0.5, false),
    p(3, 0.0, 1.0, 0.0, false),
    p(4, 0.0, 1.0, 1.0, true),
    p(5, -1.0, 1.0, 1.0, false),
];
const MIDI_CC: [ParameterSpec; 3] = [
    p(0, 0.0, 127.0, 1.0, true),
    p(1, 0.0, 16.0, 16.0, true),
    p(2, 0.0, 500.0, 5.0, false),
];
const CONTROL_INPUT: [ParameterSpec; 2] = [
    p(0, -1_000_000.0, 1_000_000.0, 0.0, false),
    p(1, 0.0, 500.0, 5.0, false),
];
const LINK_CLOCK: [ParameterSpec; 1] = [p(0, 0.25, 64.0, 4.0, false)];
const MIDI_BEND: [ParameterSpec; 2] = [p(0, 0.0, 16.0, 16.0, true), p(1, 0.0, 500.0, 5.0, false)];
const CV_RANGE: [ParameterSpec; 3] = [
    p(0, 0.0, 1.0, 0.0, false),
    p(1, 0.0, 1.0, 1.0, false),
    p(2, 0.0, 1.0, 0.0, true),
];
const MIDI_TRANSPOSE: [ParameterSpec; 1] = [p(0, -24.0, 24.0, 0.0, false)];
const VOICE_SYNTH: [ParameterSpec; 6] = [
    p(0, 0.0, 3.0, 0.0, true),
    p(1, 0.001, 2.0, 0.01, false),
    p(2, 0.001, 2.0, 0.12, false),
    p(3, 0.0, 1.0, 0.65, false),
    p(4, 0.001, 3.0, 0.18, false),
    p(5, 0.0, 1.0, 0.25, false),
];
const ENVELOPE_FOLLOWER: [ParameterSpec; 5] = [
    p(0, 0.01, 500.0, 10.0, false),
    p(1, 0.1, 5000.0, 120.0, false),
    p(2, 0.01, 16.0, 1.0, false),
    p(3, 5.0, 4000.0, 80.0, false),
    p(4, 0.0, 2.0, 0.0, true),
];
const ENVELOPE_CONTROL: [ParameterSpec; 5] = [
    p(0, 0.01, 500.0, 10.0, false),
    p(1, 0.1, 5000.0, 120.0, false),
    p(2, 0.01, 16.0, 1.0, false),
    p(3, 5.0, 4000.0, 80.0, false),
    p(4, 0.0, 2.0, 0.0, true),
];
const MIDI_NOTE_FILTER: [ParameterSpec; 3] = [
    p(0, 0.0, 127.0, 36.0, true),
    p(1, 0.0, 127.0, 96.0, true),
    p(2, 0.0, 1.0, 0.0, true),
];
const MIDI_SCALE_QUANTIZER: [ParameterSpec; 5] = [
    p(0, 0.0, 11.0, 0.0, true),
    p(1, 1.0, 6.0, 1.0, true),
    p(2, 1.0, 3.0, 1.0, true),
    p(3, 0.0, 4095.0, 0.0, true),
    p(4, 0.0, 1.0, 1.0, true),
];
const MIDI_VELOCITY_MAPPER: [ParameterSpec; 3] = [
    p(0, 0.0, 1.0, 1.0, false),
    p(1, 0.0, 2.0, 0.0, true),
    p(2, -1.0, 1.0, 0.0, false),
];
const MIDI_ARPEGGIATOR: [ParameterSpec; 13] = [
    p(0, 0.25, 20.0, 8.0, false),
    p(1, 0.0, 8.0, 0.0, true),
    p(2, 1.0, 4.0, 1.0, true),
    p(3, 0.05, 1.0, 0.6, false),
    p(4, 0.0, 1.0, 0.0, true),
    p(5, 0.0, 2.0, 0.0, true),
    p(6, 0.0, 8.0, 4.0, true),
    p(7, 20.0, 300.0, 120.0, false),
    p(8, 0.0, 0.75, 0.0, false),
    p(9, 0.0, 1.0, 1.0, true),
    p(10, 0.0, 2.0, 0.0, true),
    p(11, 0.0, 1.0, 0.0, true),
    p(12, 0.0, 2.0, 0.0, true),
];
const CONSTANT: [ParameterSpec; 1] = [p(0, -1.0, 1.0, 0.0, false)];
const LINEAR_BLEND: [ParameterSpec; 1] = [p(0, 0.0, 1.0, 0.5, false)];
const SLEW_AUDIO: [ParameterSpec; 3] = [
    p(0, 0.0, 96000.0, 64.0, false),
    p(1, 0.0, 96000.0, 64.0, false),
    p(2, 0.0, 1.0, 0.0, true),
];
const PHRASE_GAIN: [ParameterSpec; 2] = [p(0, 0.0, 1.0, 1.0, false), p(1, 0.05, 0.6, 0.2, false)];
const DC_BLOCKER: [ParameterSpec; 1] = [p(0, 5.0, 100.0, 20.0, false)];
const PANNER: [ParameterSpec; 2] = [p(0, -1.0, 1.0, 0.0, false), p(1, 0.0, 1.0, 0.0, true)];
const DELAY: [ParameterSpec; 4] = [
    p(0, 0.1, 2000.0, 15.0, false),
    p(1, -0.98, 0.98, 0.0, false),
    p(2, 0.0, 1.0, 1.0, false),
    p(3, 0.0, 50.0, 0.0, false),
];
const AD_ENVELOPE: [ParameterSpec; 4] = [
    p(0, 0.0001, 5.0, 0.005, false),
    p(1, 0.001, 10.0, 0.25, false),
    p(2, 0.25, 4.0, 2.0, false),
    p(3, 0.0, 1.0, 0.0, true),
];

pub fn workspace_parameters(type_id: &str) -> &'static [ParameterSpec] {
    match type_id {
        "adsr" => &ADSR,
        "gain" => &GAIN,
        "mixer" => &MIXER,
        "crossfader" => &CROSSFADER,
        "ring-modulator" => &RING_MODULATOR,
        "audio-fm" => &AUDIO_FM,
        "audio-sync" => &AUDIO_SYNC,
        "svf" => &SVF,
        "modulated-svf" => &MODULATED_SVF,
        "oscillator" => &OSCILLATOR,
        "extended-oscillator" => &EXTENDED_OSCILLATOR,
        "pulse-oscillator" => &PULSE_OSCILLATOR,
        "noise" => &NOISE,
        "lfo" => &LFO,
        "modulated-gain" => &MODULATED_GAIN,
        "slew-control" => &SLEW_CONTROL,
        "attenuverter-bias" => &ATTENUVERTER_BIAS,
        "sample-hold" => &SAMPLE_HOLD,
        "cv-mix" => &CV_MIX,
        "cv-compare" => &CV_COMPARE,
        "control-value" => &CONTROL_VALUE,
        "cv-math" => &CV_MATH,
        "cv-curve" => &CV_CURVE,
        "cv-select" => &CV_SELECT,
        "audio-switch" => &AUDIO_SWITCH,
        "midi-switch" => &MIDI_SWITCH,
        "midi-channel-split" => &MIDI_CHANNEL_SPLIT,
        "midi-note-split" => &MIDI_NOTE_SPLIT,
        "feedback-zone" => &FEEDBACK_ZONE,
        "feedback-send" => &FEEDBACK_SEND,
        "feedback-return" => &FEEDBACK_RETURN,
        "cv-convert" => &CV_CONVERT,
        "clock" => &CLOCK,
        "ramp" => &RAMP,
        "edge-detector" => &EDGE_DETECTOR,
        "signal-analysis" => &SIGNAL_ANALYSIS,
        "voice-allocator" => &VOICE_ALLOCATOR,
        "keytrack" => &KEYTRACK,
        "pitch-motion" => &PITCH_MOTION,
        "midi-cc" => &MIDI_CC,
        "midi-bend" => &MIDI_BEND,
        "control-input" => &CONTROL_INPUT,
        "link-clock" => &LINK_CLOCK,
        "cv-range" => &CV_RANGE,
        "midi-transpose" => &MIDI_TRANSPOSE,
        "voice-synth" => &VOICE_SYNTH,
        "envelope-follower" => &ENVELOPE_FOLLOWER,
        "envelope-control" => &ENVELOPE_CONTROL,
        "midi-note-filter" => &MIDI_NOTE_FILTER,
        "midi-scale-quantizer" => &MIDI_SCALE_QUANTIZER,
        "midi-velocity-mapper" => &MIDI_VELOCITY_MAPPER,
        "midi-arpeggiator" => &MIDI_ARPEGGIATOR,
        "constant" => &CONSTANT,
        "linear-blend" => &LINEAR_BLEND,
        "slew-audio" => &SLEW_AUDIO,
        "phrase-gain" => &PHRASE_GAIN,
        "dc-blocker" => &DC_BLOCKER,
        "panner" => &PANNER,
        "delay" => &DELAY,
        "ad-envelope" => &AD_ENVELOPE,
        _ => &[],
    }
}

pub fn workspace_parameter(type_id: &str, id: u32) -> Option<ParameterSpec> {
    if type_id == "mixer" {
        return mixer_parameter(usize::MAX, id);
    }
    workspace_parameters(type_id)
        .iter()
        .find(|entry| entry.id == id)
        .copied()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::node_catalog::WORKSPACE_TYPES;

    #[test]
    fn every_workspace_parameter_has_a_valid_unique_default() {
        for kind in WORKSPACE_TYPES {
            let mut ids = std::collections::BTreeSet::new();
            for spec in workspace_parameters(kind.id) {
                assert!(ids.insert(spec.id), "{}:{} duplicate", kind.id, spec.id);
                assert!(spec.min.is_finite() && spec.max.is_finite() && spec.default.is_finite());
                assert!(spec.min <= spec.default && spec.default <= spec.max);
                if spec.discrete {
                    assert_eq!(
                        spec.default.fract(),
                        0.0,
                        "{}:{} discrete",
                        kind.id,
                        spec.id
                    );
                }
            }
        }
    }
}
