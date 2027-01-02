use super::*;

pub(super) enum Kernel {
    MidiInput,
    MidiOutput,
    MidiMerge(Box<MidiMerge>),
    MidiChannelSplit(Box<MidiChannelSplit>),
    MidiNoteSplit(Box<MidiNoteSplit>),
    FeedbackZone(FeedbackZone),
    FeedbackSend(FeedbackSendState),
    FeedbackReturn(FeedbackReturnState),
    // Kernels with large fixed tables (MIDI note maps, the voice synth) are boxed so
    // they do not set the size of every compiled node. Kernels are built off the
    // audio thread, so the box costs nothing there.
    MidiArpeggiator(Box<MidiArpeggiator>),
    MidiTranspose(MidiTranspose),
    MidiNoteFilter(MidiNoteFilter),
    MidiScaleQuantizer(MidiScaleQuantizer),
    MidiVelocityMapper(MidiVelocityMapper),
    InputRaw,
    InputSidechain,
    InputMonitor {
        gain: f32,
    },
    Constant {
        value: f32,
    },
    Gain {
        target: f32,
        current: f32,
        target_r: f32,
        current_r: f32,
        smoothing: f32,
        muted: bool,
    },
    FixedGain {
        gain: f32,
    },
    Sum2 {
        gain_a: f32,
        gain_b: f32,
    },
    LinearBlend {
        mix: f32,
        current: f32,
        smoothing: f32,
    },
    Crossfader(CrossfaderState),
    Mixer(MixerState),
    Svf(Filter),
    ModulatedSvf {
        filter: Filter,
        depth_hz: f32,
    },
    Slew(SlewLimiter),
    AttenuverterBias(AttenuverterBias),
    SampleHold(SampleHold),
    CvMix(CvMix),
    CvCompare(MainCompare),
    CvRange(RangeMapper),
    ControlValue {
        value: f32,
    },
    CvMath(CvMath),
    CvCurve(CvCurve),
    CvSelect(CvSelect),
    AudioSwitch(AudioSwitch),
    MidiSwitch(Box<MidiSwitch>),
    CvConvert(CvConvert),
    Clock(Clock),
    Ramp(Ramp),
    EdgeDetector(EdgeDetector),
    SignalAnalysis(SignalAnalysis),
    VoiceAllocator(VoiceAllocator),
    CvFeedback,
    Keytrack(Keytrack),
    PitchMotion(PitchMotion),
    MidiCv(MidiCv),
    ControlInput(ControlInput),
    LinkClock(LinkClock),
    RingModulator(RingModulator),
    AudioFm(AudioFm),
    AudioSync(AudioSync),
    EnvelopeFollower(EnvelopeFollower),
    EnvelopeControl(EnvelopeFollower),
    VoiceSynth(Box<VoiceSynth>),
    Oscillator(Oscillator),
    AdsrEnvelope(AdsrEnvelope),
    NoiseGenerator(NoiseGenerator),
    Lfo(Lfo),
    ModulatedGain {
        current: [f32; 2],
        target: [f32; 2],
        smoothing: f32,
        last_effective: f32,
    },
    PhraseGain(PhraseGain),
    DcBlocker(DcBlocker),
    AudioTap(Box<AudioTap>),
    Panner(Panner),
    Delay(Box<ShortDelay>),
    AdEnvelope(AdEnvelope),
    Custom {
        node: Box<dyn CustomNode>,
        spec: Arc<CustomNodeSpec>,
        /// The factory's declaration, resolved once at compile time so hand-off
        /// paths scope `transfer_state_from` without consulting the registry.
        caps: NodeCapabilities,
    },
    Output,
}

pub(super) struct FeedbackSendState {
    pub(super) bus_id: u32,
    pub(super) bus_slot: usize,
    pub(super) gain: f32,
    pub(super) target_gain: f32,
    pub(super) drive: f32,
    pub(super) freeze: bool,
    pub(super) dc_block: bool,
    pub(super) smooth: f32,
    pub(super) dc_x: [f32; 2],
    pub(super) dc_y: [f32; 2],
    pub(super) dc_r: f32,
}

pub(super) struct FeedbackReturnState {
    pub(super) bus_id: u32,
    pub(super) bus_slot: usize,
    pub(super) max_delay_ms: f32,
    pub(super) delay_ms: f32,
    pub(super) target_delay_ms: f32,
    pub(super) delay_right_ms: f32,
    pub(super) target_delay_right_ms: f32,
    pub(super) gain: f32,
    pub(super) target_gain: f32,
    pub(super) cross: f32,
    pub(super) target_cross: f32,
    pub(super) smooth: f32,
}

pub(super) struct CrossfaderState {
    pub(super) current: [f32; 3],
    pub(super) target: [f32; 3],
    pub(super) smoothing: f32,
}

pub(super) struct MixerState {
    pub(super) independent_gains: Vec<f32>,
    pub(super) target_gains: Vec<f32>,
    pub(super) gains: Vec<f32>,
    pub(super) target_pans: Vec<f32>,
    pub(super) pans: Vec<f32>,
    pub(super) target_master: f32,
    pub(super) master: f32,
    pub(super) linked_depth: f32,
    pub(super) linked_enabled: bool,
    pub(super) smoothing: f32,
}

impl Kernel {
    pub(super) fn latency_samples(&self) -> usize {
        match self {
            Self::Custom { node, .. } => node.latency_samples(),
            _ => 0,
        }
    }

    pub(super) fn custom_tail_samples(&self) -> Option<u32> {
        match self {
            Self::Custom { node, .. } => node.tail_samples(),
            _ => Some(0),
        }
    }

    pub(super) fn reset_processing(&mut self) {
        match self {
            Self::MidiInput
            | Self::MidiOutput
            | Self::InputRaw
            | Self::InputSidechain
            | Self::InputMonitor { .. }
            | Self::Constant { .. }
            | Self::Sum2 { .. }
            | Self::Output => {}
            Self::LinearBlend { mix, current, .. } => {
                *current = *mix;
            }
            Self::MidiArpeggiator(node) => node.reset(),
            Self::MidiMerge(node) => node.reset(),
            Self::MidiChannelSplit(node) => node.reset(),
            Self::MidiNoteSplit(node) => node.reset(),
            Self::FeedbackZone(node) => node.reset(),
            Self::FeedbackSend(state) => {
                state.gain = state.target_gain;
                state.dc_x = [0.0; 2];
                state.dc_y = [0.0; 2];
            }
            Self::FeedbackReturn(state) => {
                state.delay_ms = state.target_delay_ms;
                state.delay_right_ms = if state.target_delay_right_ms > 0.0 {
                    state.target_delay_right_ms
                } else {
                    state.target_delay_ms
                };
                state.gain = state.target_gain;
                state.cross = state.target_cross;
            }
            Self::MidiTranspose(node) => node.reset(),
            Self::MidiNoteFilter(node) => node.reset(),
            Self::MidiScaleQuantizer(node) => node.reset(),
            Self::MidiVelocityMapper(node) => node.reset(),
            Self::Gain {
                target,
                current,
                target_r,
                current_r,
                ..
            } => {
                *current = *target;
                *current_r = *target_r;
            }
            Self::FixedGain { .. } => {}
            Self::Crossfader(state) => state.current = state.target,
            Self::Mixer(state) => {
                state.gains.copy_from_slice(&state.target_gains);
                state.pans.copy_from_slice(&state.target_pans);
                state.master = state.target_master;
            }
            Self::Svf(node) => node.settle(),
            Self::ModulatedSvf { filter, .. } => filter.settle(),
            Self::Slew(node) => node.reset(),
            Self::AttenuverterBias(node) => node.reset(),
            Self::SampleHold(node) => node.reset(),
            Self::CvMix(node) => node.reset(),
            Self::CvCompare(node) => node.reset_state(),
            Self::CvRange(node) => node.reset_state(),
            Self::ControlValue { .. } => {}
            Self::CvMath(node) => node.reset(),
            Self::CvCurve(node) => node.reset(),
            Self::CvSelect(node) => node.reset(),
            Self::AudioSwitch(node) => node.reset(),
            Self::MidiSwitch(node) => node.reset(),
            Self::CvConvert(node) => node.reset(),
            Self::Clock(node) => node.reset(),
            Self::Ramp(node) => node.reset(),
            Self::EdgeDetector(node) => node.reset(),
            Self::SignalAnalysis(node) => node.reset(),
            Self::VoiceAllocator(node) => node.reset(),
            Self::CvFeedback | Self::Keytrack(_) => {}
            Self::PitchMotion(node) => node.reset(),
            Self::MidiCv(node) => node.reset(),
            Self::ControlInput(node) => node.reset(),
            Self::LinkClock(node) => node.reset(),
            Self::RingModulator(node) => node.reset(),
            Self::AudioFm(node) => node.reset(),
            Self::AudioSync(node) => node.reset(),
            Self::EnvelopeFollower(node) | Self::EnvelopeControl(node) => node.reset(),
            Self::VoiceSynth(node) => node.reset(),
            Self::Oscillator(node) => {
                node.reset();
                node.finish_preparation();
            }
            Self::AdsrEnvelope(node) => node.reset_processing(),
            Self::NoiseGenerator(node) => node.reset(),
            Self::Lfo(node) => node.reset(),
            Self::ModulatedGain {
                current,
                target,
                last_effective,
                ..
            } => {
                *current = *target;
                *last_effective = target[0];
            }
            Self::PhraseGain(node) => node.reset(),
            Self::DcBlocker(node) => node.reset(),
            Self::AudioTap(node) => node.reset(),
            Self::Panner(node) => node.reset(),
            Self::Delay(node) => node.reset(),
            Self::AdEnvelope(node) => node.reset(),
            Self::Custom { node, .. } => node.reset(),
        }
    }

    pub(super) fn from_kind_with_registry(
        node_id: NodeId,
        kind: &NodeKind,
        sample_rate: f32,
        max_frames: usize,
        registry: &NodeRegistry,
    ) -> Result<Self, GraphError> {
        if let NodeKind::Custom { spec, config } = kind {
            let factory = registry
                .get(&spec.type_id)
                .ok_or_else(|| GraphError::UnknownCustomNode(spec.type_id.clone()))?;
            if !factory.spec().ports_match(spec) {
                return Err(GraphError::CustomNodeMismatch(node_id));
            }
            let node = factory.prepare(config, sample_rate, max_frames)?;
            return Ok(Self::Custom {
                node,
                spec: spec.clone(),
                caps: factory.capabilities(),
            });
        }
        Self::from_kind(kind, sample_rate, max_frames)
    }

    pub(super) fn from_kind(
        kind: &NodeKind,
        sample_rate: f32,
        max_frames: usize,
    ) -> Result<Self, GraphError> {
        Ok(match kind {
            NodeKind::MidiInput => Self::MidiInput,
            NodeKind::MidiOutput => Self::MidiOutput,
            NodeKind::MidiMerge => Self::MidiMerge(Box::default()),
            NodeKind::MidiChannelSplit { channel } => {
                Self::MidiChannelSplit(Box::new(MidiChannelSplit::new(*channel)))
            }
            NodeKind::MidiNoteSplit { split_note } => {
                Self::MidiNoteSplit(Box::new(MidiNoteSplit::new(*split_note)))
            }
            NodeKind::FeedbackZone { max_delay_samples } => {
                Self::FeedbackZone(FeedbackZone::new(sample_rate, *max_delay_samples))
            }
            NodeKind::FeedbackSend { bus_id, .. } => {
                let sr = sample_rate.max(1.0);
                let smooth = (1.0 - (-1.0 / (0.01 * sr as f64)).exp() as f32).clamp(0.0001, 1.0);
                let dc_r = (1.0 - (std::f64::consts::TAU * 5.0 / sr as f64)) as f32;
                Self::FeedbackSend(FeedbackSendState {
                    bus_id: *bus_id,
                    bus_slot: 0,
                    gain: 0.5,
                    target_gain: 0.5,
                    drive: 0.0,
                    freeze: false,
                    dc_block: true,
                    smooth,
                    dc_x: [0.0; 2],
                    dc_y: [0.0; 2],
                    dc_r: dc_r.clamp(0.9, 0.9999),
                })
            }
            NodeKind::FeedbackReturn {
                bus_id,
                max_delay_ms,
            } => {
                let sr = sample_rate.max(1.0);
                let smooth = (1.0 - (-1.0 / (0.01 * sr as f64)).exp() as f32).clamp(0.0001, 1.0);
                let min_ms = 34.0 / sr * 1000.0;
                let init_ms = 250.0_f32.clamp(min_ms, *max_delay_ms);
                Self::FeedbackReturn(FeedbackReturnState {
                    bus_id: *bus_id,
                    bus_slot: 0,
                    max_delay_ms: *max_delay_ms,
                    delay_ms: init_ms,
                    target_delay_ms: init_ms,
                    delay_right_ms: init_ms,
                    target_delay_right_ms: 0.0,
                    gain: 1.0,
                    target_gain: 1.0,
                    cross: 0.0,
                    target_cross: 0.0,
                    smooth,
                })
            }
            NodeKind::MidiArpeggiator { rate, mode } => {
                Self::MidiArpeggiator(Box::new(MidiArpeggiator::new(sample_rate, *rate, *mode)))
            }
            NodeKind::MidiTranspose { semitones } => {
                let mut effect = MidiTranspose::new();
                let mut out = [EventKind::AllNotesOff; MAX_OUTPUT_EVENTS];
                effect.set_semitones(*semitones, &mut out);
                Self::MidiTranspose(effect)
            }
            NodeKind::MidiNoteFilter { low, high, mode } => {
                Self::MidiNoteFilter(MidiNoteFilter::new(*low, *high, *mode as f32))
            }
            NodeKind::MidiScaleQuantizer {
                root,
                scale,
                direction,
            } => Self::MidiScaleQuantizer(MidiScaleQuantizer::new(*root, *scale, *direction)),
            NodeKind::MidiVelocityMapper {
                amount,
                curve,
                offset,
            } => Self::MidiVelocityMapper(MidiVelocityMapper::new(*amount, *curve, *offset)),
            NodeKind::InputRaw => Self::InputRaw,
            NodeKind::InputSidechain => Self::InputSidechain,
            NodeKind::InputMonitor { gain } => Self::InputMonitor { gain: *gain },
            NodeKind::Constant { value } => Self::Constant { value: *value },
            NodeKind::Gain { gain } => {
                let target = gain.max(0.0);
                Self::Gain {
                    target,
                    current: target,
                    target_r: target,
                    current_r: target,
                    smoothing: ((1.0 - (-1.0 / (0.010 * sample_rate as f64)).exp()) as f32)
                        .clamp(0.0001, 1.0),
                    muted: false,
                }
            }
            NodeKind::FixedGain { gain } => Self::FixedGain { gain: *gain },
            NodeKind::Sum2 { gain_a, gain_b } => Self::Sum2 {
                gain_a: *gain_a,
                gain_b: *gain_b,
            },
            NodeKind::LinearBlend { mix } => {
                let clamped = mix.clamp(0.0, 1.0);
                Self::LinearBlend {
                    mix: clamped,
                    current: clamped,
                    smoothing: ((1.0 - (-1.0 / (0.010 * sample_rate as f64)).exp()) as f32)
                        .clamp(0.0001, 1.0),
                }
            }
            NodeKind::Crossfader {
                position,
                curve,
                mix,
            } => {
                let values = [
                    position.clamp(-1.0, 1.0),
                    curve.clamp(0.0, 1.0),
                    mix.clamp(0.0, 1.0),
                ];
                Self::Crossfader(CrossfaderState {
                    current: values,
                    target: values,
                    smoothing: ((1.0 - (-1.0 / (0.010 * sample_rate as f64)).exp()) as f32)
                        .clamp(0.0001, 1.0),
                })
            }
            NodeKind::Mixer {
                inputs: _,
                gains,
                pans,
                master,
            } => {
                let prepare =
                    |values: &[f32], min: f32, max: f32| -> Result<Vec<f32>, GraphError> {
                        let mut result = crate::io::prepare_planar_buffer(1, values.len())
                            .map_err(|_| GraphError::ResourceAllocation)?;
                        for (target, value) in result.iter_mut().zip(values) {
                            *target = value.clamp(min, max);
                        }
                        Ok(result)
                    };
                let gains = prepare(gains, 0.0, 2.0)?;
                let pans = prepare(pans, -1.0, 1.0)?;
                let master = master.clamp(0.0, 2.0);
                Self::Mixer(MixerState {
                    independent_gains: prepare(&gains, 0.0, 2.0)?,
                    target_gains: prepare(&gains, 0.0, 2.0)?,
                    gains,
                    target_pans: prepare(&pans, -1.0, 1.0)?,
                    pans,
                    target_master: master,
                    master,
                    linked_depth: 0.5,
                    linked_enabled: false,
                    smoothing: ((1.0 - (-1.0 / (0.010 * sample_rate as f64)).exp()) as f32)
                        .clamp(0.0001, 1.0),
                })
            }
            NodeKind::Svf => Self::Svf(Filter::new(sample_rate)),
            NodeKind::ModulatedSvf { depth_hz } => Self::ModulatedSvf {
                filter: Filter::new(sample_rate),
                depth_hz: depth_hz.clamp(-20_000.0, 20_000.0),
            },
            NodeKind::SlewAudio { up, down } | NodeKind::SlewControl { up, down } => {
                Self::Slew(SlewLimiter::new_at_sample_rate(sample_rate, *up, *down))
            }
            NodeKind::AttenuverterBias { amount, bias } => {
                Self::AttenuverterBias(AttenuverterBias::new(*amount, *bias))
            }
            NodeKind::SampleHold { mode } => Self::SampleHold(SampleHold::new(*mode)),
            NodeKind::CvMix { levels, offset } => Self::CvMix(CvMix::new(*levels, *offset)),
            NodeKind::CvCompare => Self::CvCompare(MainCompare::new()),
            NodeKind::CvRange => Self::CvRange(RangeMapper::new()),
            NodeKind::ControlValue { value } => Self::ControlValue { value: *value },
            NodeKind::CvMath {
                operation,
                constant,
            } => Self::CvMath(CvMath::new(*operation, *constant)),
            NodeKind::CvCurve { shape, amount } => Self::CvCurve(CvCurve::new(*shape, *amount)),
            NodeKind::CvSelect { index } => Self::CvSelect(CvSelect::new(*index)),
            NodeKind::AudioSwitch { select } => {
                Self::AudioSwitch(AudioSwitch::new(sample_rate, *select))
            }
            NodeKind::MidiSwitch { select } => Self::MidiSwitch(Box::new(MidiSwitch::new(*select))),
            NodeKind::CvConvert { mode } => Self::CvConvert(CvConvert::new(*mode)),
            NodeKind::Clock { tempo, division } => {
                Self::Clock(Clock::new(sample_rate, *tempo, *division))
            }
            NodeKind::Ramp { duration_ms, mode } => {
                Self::Ramp(Ramp::new(sample_rate, *duration_ms, *mode))
            }
            NodeKind::EdgeDetector { threshold, hold_ms } => {
                Self::EdgeDetector(EdgeDetector::new(sample_rate, *threshold, *hold_ms))
            }
            NodeKind::SignalAnalysis { params } => {
                Self::SignalAnalysis(SignalAnalysis::new(sample_rate, *params))
            }
            NodeKind::VoiceAllocator { voices } => {
                Self::VoiceAllocator(VoiceAllocator::new(*voices))
            }
            NodeKind::CvFeedback => Self::CvFeedback,
            NodeKind::Keytrack { params } => Self::Keytrack(Keytrack::new(*params)),
            NodeKind::PitchMotion { params } => {
                Self::PitchMotion(PitchMotion::new(sample_rate, *params))
            }
            NodeKind::MidiCc { params } => Self::MidiCv(MidiCv::new(
                sample_rate,
                MidiCvSource::ControlChange,
                params,
            )),
            NodeKind::MidiBend { params } => {
                Self::MidiCv(MidiCv::new(sample_rate, MidiCvSource::PitchBend, params))
            }
            NodeKind::ControlInput { params } => {
                Self::ControlInput(ControlInput::new(sample_rate, *params))
            }
            NodeKind::LinkClock { params } => Self::LinkClock(LinkClock::new(sample_rate, *params)),
            NodeKind::RingModulator { params } => {
                Self::RingModulator(RingModulator::new(sample_rate, *params))
            }
            NodeKind::AudioFm { params } => {
                Self::AudioFm(AudioFm::new(sample_rate, max_frames, *params))
            }
            NodeKind::AudioSync { params } => {
                Self::AudioSync(AudioSync::new(sample_rate, max_frames, *params))
            }
            NodeKind::EnvelopeFollower {
                attack_ms,
                release_ms,
                sensitivity,
                highpass_hz,
                mode,
            }
            | NodeKind::EnvelopeControl {
                attack_ms,
                release_ms,
                sensitivity,
                highpass_hz,
                mode,
            } => {
                let mut follower = EnvelopeFollower::new(sample_rate, *attack_ms, *release_ms);
                follower.set_parameter(2, *sensitivity);
                follower.set_parameter(3, *highpass_hz);
                follower.set_parameter(4, *mode as f32);
                // Authored values are settled before the first block.
                follower.settle();
                if matches!(kind, NodeKind::EnvelopeControl { .. }) {
                    Self::EnvelopeControl(follower)
                } else {
                    Self::EnvelopeFollower(follower)
                }
            }
            NodeKind::VoiceSynth => Self::VoiceSynth(Box::new(VoiceSynth::new(sample_rate))),
            NodeKind::Oscillator {
                frequency,
                amplitude,
                waveform,
            }
            | NodeKind::ExtendedOscillator {
                frequency,
                amplitude,
                waveform,
            } => Self::Oscillator(Oscillator::new(
                sample_rate,
                *frequency,
                *amplitude,
                *waveform,
            )),
            NodeKind::PulseOscillator {
                frequency,
                amplitude,
                width,
            } => {
                let mut oscillator = Oscillator::new(sample_rate, *frequency, *amplitude, 6);
                oscillator.set_parameter(4, *width);
                Self::Oscillator(oscillator)
            }
            NodeKind::AdsrEnvelope => Self::AdsrEnvelope(AdsrEnvelope::new(sample_rate)),
            NodeKind::NoiseGenerator { level, color } => {
                Self::NoiseGenerator(NoiseGenerator::new(sample_rate, *level, *color))
            }
            NodeKind::Lfo { waveform, rate } => Self::Lfo(Lfo::new(sample_rate, *waveform, *rate)),
            NodeKind::ModulatedGain { base, depth } => {
                let values = [base.clamp(0.0, 2.0), depth.clamp(-2.0, 2.0)];
                Self::ModulatedGain {
                    current: values,
                    target: values,
                    smoothing: ((1.0 - (-1.0 / (0.010 * sample_rate as f64)).exp()) as f32)
                        .clamp(0.0001, 1.0),
                    last_effective: values[0],
                }
            }
            NodeKind::PhraseGain { amount, reference } => {
                Self::PhraseGain(PhraseGain::new(sample_rate, *amount, *reference))
            }
            NodeKind::DcBlocker { cutoff_hz } => {
                Self::DcBlocker(DcBlocker::new(sample_rate, *cutoff_hz))
            }
            NodeKind::AudioTap => Self::AudioTap(Box::new(AudioTap::new(sample_rate))),
            NodeKind::Panner { pan, law } => {
                Self::Panner(Panner::new_with_sample_rate(*pan, *law, sample_rate))
            }
            NodeKind::Delay { max_delay_ms } => {
                Self::Delay(Box::new(ShortDelay::new(sample_rate, *max_delay_ms)))
            }
            NodeKind::AdEnvelope => Self::AdEnvelope(AdEnvelope::new(sample_rate)),
            NodeKind::Custom { spec, .. } => {
                return Err(GraphError::UnknownCustomNode(spec.type_id.clone()));
            }
            NodeKind::Output => Self::Output,
        })
    }

    pub(super) fn set_parameter(&mut self, parameter: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        match (self, parameter) {
            (Self::InputMonitor { gain }, 0) => *gain = value,
            (
                Self::Gain {
                    target, target_r, ..
                },
                0,
            ) => {
                let g = value.max(0.0);
                *target = g;
                *target_r = g;
            }
            (Self::Gain { muted, .. }, 1) => *muted = value >= 0.5,
            (Self::Constant { value: current }, 0) => *current = value,
            (Self::Sum2 { gain_a, .. }, 0) => *gain_a = value,
            (Self::Sum2 { gain_b, .. }, 1) => *gain_b = value,
            (Self::LinearBlend { mix, .. }, 0) => *mix = value.clamp(0.0, 1.0),
            (Self::Crossfader(state), id @ 0..=2) => {
                state.target[id as usize] = if id == 0 {
                    value.clamp(-1.0, 1.0)
                } else {
                    value.clamp(0.0, 1.0)
                }
            }
            (Self::Mixer(state), 0) => state.target_master = value.clamp(0.0, 2.0),
            (Self::Mixer(state), 65) if state.gains.len() == 2 => {
                state.linked_depth = value.clamp(0.0, 1.0);
                if state.linked_enabled {
                    state.target_gains[0] = 1.0 - state.linked_depth;
                    state.target_gains[1] = state.linked_depth;
                }
            }
            (Self::Mixer(state), 66) if state.gains.len() == 2 => {
                state.linked_enabled = value >= 0.5;
                if state.linked_enabled {
                    state.target_gains[0] = 1.0 - state.linked_depth;
                    state.target_gains[1] = state.linked_depth;
                } else {
                    state.target_gains.copy_from_slice(&state.independent_gains);
                }
            }
            (Self::Mixer(state), id) => {
                let Some((index, pan)) = crate::parameter_catalog::mixer_input_for_parameter(id)
                else {
                    return false;
                };
                if index >= state.gains.len() {
                    return false;
                }
                if pan {
                    state.target_pans[index] = value.clamp(-1.0, 1.0);
                } else {
                    let gain = value.clamp(0.0, 2.0);
                    state.independent_gains[index] = gain;
                    if !state.linked_enabled {
                        state.target_gains[index] = gain;
                    }
                }
            }
            (Self::Svf(filter), id) => return filter.set_parameter(id, value),
            (Self::ModulatedSvf { filter, .. }, id @ 0..=2) => {
                return filter.set_parameter(id, value);
            }
            (Self::ModulatedSvf { depth_hz, .. }, 3) => {
                *depth_hz = value.clamp(-20_000.0, 20_000.0)
            }
            (Self::ModulatedSvf { filter, .. }, 4) => return filter.set_parameter(3, value),
            (Self::Slew(slew), id) => return slew.set_parameter(id, value),
            (Self::AttenuverterBias(control), id) => return control.set_parameter(id, value),
            (Self::SampleHold(control), id) => return control.set_parameter(id, value),
            (Self::CvMix(control), id) => return control.set_parameter(id, value),
            (Self::CvCompare(control), id) => return control.set_parameter(id, value),
            (Self::CvRange(control), id) => return control.set_parameter(id, value),
            (Self::ControlValue { value: current }, 0) => *current = value,
            (Self::CvMath(node), id) => return node.set_parameter(id, value),
            (Self::CvCurve(node), id) => return node.set_parameter(id, value),
            (Self::CvSelect(node), id) => return node.set_parameter(id, value),
            (Self::AudioSwitch(node), id) => return node.set_parameter(id, value),
            (Self::CvConvert(node), id) => return node.set_parameter(id, value),
            (Self::Clock(node), id) => return node.set_parameter(id, value),
            (Self::Ramp(node), id) => return node.set_parameter(id, value),
            (Self::EdgeDetector(node), id) => return node.set_parameter(id, value),
            (Self::SignalAnalysis(node), id) => return node.set_parameter(id, value),
            (Self::VoiceAllocator(node), id) => return node.set_parameter(id, value),
            (Self::Keytrack(node), id) => return node.set_parameter(id, value),
            (Self::PitchMotion(node), id) => return node.set_parameter(id, value),
            (Self::MidiCv(node), id) => return node.set_parameter(id, value),
            (Self::MidiArpeggiator(node), id) => return node.set_parameter_deferred(id, value),
            (Self::ControlInput(node), id) => return node.set_parameter(id, value),
            (Self::LinkClock(node), id) => return node.set_parameter(id, value),
            (Self::RingModulator(ring), id) => return ring.set_parameter(id, value),
            (Self::AudioFm(fm), id) => return fm.set_parameter(id, value),
            (Self::AudioSync(sync), id) => return sync.set_parameter(id, value),
            (Self::EnvelopeFollower(follower), id) => return follower.set_parameter(id, value),
            (Self::EnvelopeControl(follower), id) => return follower.set_parameter(id, value),
            (Self::VoiceSynth(synth), id) => return synth.set_parameter(id, value),
            (Self::Oscillator(oscillator), id) => return oscillator.set_parameter(id, value),
            (Self::AdsrEnvelope(envelope), id) => return envelope.set_parameter(id, value),
            (Self::NoiseGenerator(noise), id) => return noise.set_parameter(id, value),
            (Self::Lfo(lfo), id) => return lfo.set_parameter(id, value),
            (Self::ModulatedGain { target, .. }, id @ 0..=1) => {
                target[id as usize] = if id == 0 {
                    value.clamp(0.0, 2.0)
                } else {
                    value.clamp(-2.0, 2.0)
                }
            }
            (Self::PhraseGain(gain), id) => return gain.set_parameter(id, value),
            (Self::DcBlocker(node), id) => return node.set_parameter(id, value),
            (Self::Panner(node), id) => return node.set_parameter(id, value),
            (Self::Delay(node), id) => return node.set_parameter(id, value),
            (Self::AdEnvelope(node), id) => return node.set_parameter(id, value),
            (Self::FeedbackZone(node), id) => return node.set_parameter(id, value),
            (Self::FeedbackSend(state), 0) => state.target_gain = value.clamp(0.0, 1.25),
            (Self::FeedbackSend(state), 1) => state.drive = value.clamp(0.0, 1.0),
            (Self::FeedbackSend(state), 2) => state.freeze = value >= 0.5,
            (Self::FeedbackSend(state), 3) => state.dc_block = value >= 0.5,
            (Self::FeedbackReturn(state), 0) => {
                state.target_delay_ms = value.clamp(0.75, state.max_delay_ms);
            }
            (Self::FeedbackReturn(state), 1) => state.target_gain = value.clamp(0.0, 2.0),
            (Self::FeedbackReturn(state), 2) => {
                state.target_delay_right_ms = if value <= 0.0 {
                    0.0
                } else {
                    value.clamp(0.75, state.max_delay_ms)
                };
            }
            (Self::FeedbackReturn(state), 3) => state.target_cross = value.clamp(0.0, 1.0),
            (Self::Custom { node, .. }, id) => return node.set_parameter(id, value),
            _ => return false,
        }
        true
    }

    pub(super) fn send_event(&mut self, event: EventKind) -> bool {
        match self {
            Self::VoiceSynth(synth) => {
                synth.event(event);
                true
            }
            Self::VoiceAllocator(node) => {
                node.event(event);
                true
            }
            Self::MidiCv(node) => {
                node.event(event);
                true
            }
            Self::ControlInput(node) => {
                node.event(event);
                true
            }
            Self::LinkClock(node) => {
                node.event(event);
                true
            }
            Self::Custom { node, spec, .. } if spec.accepts_midi() => {
                node.send_event(event);
                true
            }
            _ => false,
        }
    }

    pub(super) fn accepts_events(&self) -> bool {
        match self {
            Self::MidiInput
            | Self::MidiOutput
            | Self::MidiMerge(_)
            | Self::MidiChannelSplit(_)
            | Self::MidiNoteSplit(_)
            | Self::MidiArpeggiator(_)
            | Self::MidiTranspose(_)
            | Self::MidiNoteFilter(_)
            | Self::MidiScaleQuantizer(_)
            | Self::MidiVelocityMapper(_)
            | Self::MidiSwitch(_)
            | Self::VoiceSynth(_)
            | Self::VoiceAllocator(_)
            | Self::MidiCv(_)
            | Self::ControlInput(_)
            | Self::LinkClock(_) => true,
            Self::Custom { spec, .. } => spec.accepts_midi(),
            _ => false,
        }
    }

    #[inline]
    pub(super) fn supports_stereo_params(&self) -> bool {
        match self {
            Self::Gain { .. } | Self::Svf(_) | Self::ModulatedSvf { .. } => true,
            Self::Custom { caps, .. } => caps.supports_stereo_params,
            _ => false,
        }
    }

    pub(super) fn set_parameter_stereo(&mut self, parameter: u32, left: f32, right: f32) -> bool {
        if !left.is_finite() || !right.is_finite() {
            return false;
        }
        match (self, parameter) {
            (
                Self::Gain {
                    target, target_r, ..
                },
                0,
            ) => {
                *target = left.max(0.0);
                *target_r = right.max(0.0);
                true
            }
            (Self::Svf(filter), id) => filter.set_parameter_stereo(id, left, right),
            (Self::ModulatedSvf { filter, .. }, id @ 0..=2) => {
                filter.set_parameter_stereo(id, left, right)
            }
            (Self::Custom { node, caps, .. }, id) => {
                if caps.supports_stereo_params {
                    node.set_parameter_stereo(id, left, right)
                } else {
                    node.set_parameter(id, 0.5 * (left + right))
                }
            }
            (other, id) => other.set_parameter(id, 0.5 * (left + right)),
        }
    }
}

impl Kernel {
    /// The accepted (unsmoothed) value of a parameter, for host readback.
    pub(super) fn target_parameter(&self, parameter: u32) -> Option<f32> {
        let kernel = self;
        match (kernel, parameter) {
            (Kernel::Gain { target, .. }, 0) => Some(*target),
            (Kernel::Gain { muted, .. }, 1) => Some(u32::from(*muted) as f32),
            (Kernel::Sum2 { gain_a, .. }, 0) => Some(*gain_a),
            (Kernel::Sum2 { gain_b, .. }, 1) => Some(*gain_b),
            (Kernel::InputMonitor { gain }, 0) => Some(*gain),
            (Kernel::Constant { value }, 0) => Some(*value),
            (Kernel::LinearBlend { mix, .. }, 0) => Some(*mix),
            (Kernel::Crossfader(state), id @ 0..=2) => Some(state.target[id as usize]),
            (Kernel::Svf(filter), 0) => Some(filter.mode() as u32 as f32),
            (Kernel::Svf(filter), 1) => Some(filter.cutoff()),
            (Kernel::Svf(filter), 2) => Some(filter.resonance()),
            (Kernel::Svf(filter), 3) => Some(filter.drive()),
            (Kernel::ModulatedSvf { filter, .. }, 0) => Some(filter.mode() as u32 as f32),
            (Kernel::ModulatedSvf { filter, .. }, 1) => Some(filter.cutoff()),
            (Kernel::ModulatedSvf { filter, .. }, 2) => Some(filter.resonance()),
            (Kernel::ModulatedSvf { depth_hz, .. }, 3) => Some(*depth_hz),
            (Kernel::ModulatedSvf { filter, .. }, 4) => Some(filter.drive()),
            (Kernel::Slew(node), id) => node.target_parameter(id),
            (Kernel::AttenuverterBias(node), id) => node.target_parameter(id),
            (Kernel::SampleHold(node), id) => node.target_parameter(id),
            (Kernel::CvMix(node), id) => node.target_parameter(id),
            (Kernel::CvCompare(node), id) => node.target_parameter(id),
            (Kernel::CvRange(node), id) => node.target_parameter(id),
            (Kernel::ControlValue { value }, 0) => Some(*value),
            (Kernel::CvMath(node), id) => node.target_parameter(id),
            (Kernel::CvCurve(node), id) => node.target_parameter(id),
            (Kernel::CvSelect(node), id) => node.target_parameter(id),
            (Kernel::AudioSwitch(node), id) => node.target_parameter(id),
            (Kernel::MidiSwitch(node), id) => node.target_parameter(id),
            (Kernel::MidiChannelSplit(node), id) => node.target_parameter(id),
            (Kernel::MidiNoteSplit(node), id) => node.target_parameter(id),
            (Kernel::FeedbackZone(node), id) => node.target_parameter(id),
            (Kernel::FeedbackSend(state), 0) => Some(state.target_gain),
            (Kernel::FeedbackSend(state), 1) => Some(state.drive),
            (Kernel::FeedbackSend(state), 2) => Some(f32::from(u8::from(state.freeze))),
            (Kernel::FeedbackSend(state), 3) => Some(f32::from(u8::from(state.dc_block))),
            (Kernel::FeedbackReturn(state), 0) => Some(state.target_delay_ms),
            (Kernel::FeedbackReturn(state), 1) => Some(state.target_gain),
            (Kernel::FeedbackReturn(state), 2) => Some(state.target_delay_right_ms),
            (Kernel::FeedbackReturn(state), 3) => Some(state.target_cross),
            (Kernel::CvConvert(node), id) => node.target_parameter(id),
            (Kernel::Clock(node), id) => node.target_parameter(id),
            (Kernel::Ramp(node), id) => node.target_parameter(id),
            (Kernel::EdgeDetector(node), id) => node.target_parameter(id),
            (Kernel::SignalAnalysis(node), id) => node.target_parameter(id),
            (Kernel::VoiceAllocator(node), id) => node.target_parameter(id),
            (Kernel::Keytrack(node), id) => node.target_parameter(id),
            (Kernel::PitchMotion(node), id) => node.target_parameter(id),
            (Kernel::MidiCv(node), id) => node.target_parameter(id),
            (Kernel::ControlInput(node), id) => node.target_parameter(id),
            (Kernel::LinkClock(node), id) => node.target_parameter(id),
            (Kernel::NoiseGenerator(node), id) => node.target_parameter(id),
            (Kernel::RingModulator(node), id) => node.target_parameter(id),
            (Kernel::Oscillator(node), id) => node.target_parameter(id),
            (Kernel::AdsrEnvelope(node), id) => node.target_parameter(id),
            (Kernel::Lfo(node), id) => node.target_parameter(id),
            (Kernel::VoiceSynth(node), id) => node.target_parameter(id),
            (Kernel::MidiTranspose(node), 0) => Some(node.semitones() as f32),
            (Kernel::EnvelopeFollower(node), id) => node.target_parameter(id),
            (Kernel::EnvelopeControl(node), id) => node.target_parameter(id),
            (Kernel::PhraseGain(node), id) => node.target_parameter(id),
            (Kernel::DcBlocker(node), id) => node.target_parameter(id),
            (Kernel::Panner(node), id) => node.target_parameter(id),
            (Kernel::Delay(node), id) => node.target_parameter(id),
            (Kernel::AdEnvelope(node), id) => node.target_parameter(id),
            (Kernel::AudioFm(node), id) => node.target_parameter(id),
            (Kernel::AudioSync(node), id) => node.target_parameter(id),
            (Kernel::MidiNoteFilter(node), id) => node.target_parameter(id),
            (Kernel::MidiScaleQuantizer(node), id) => node.target_parameter(id),
            (Kernel::MidiVelocityMapper(node), id) => node.target_parameter(id),
            (Kernel::MidiArpeggiator(node), id) => node.target_parameter(id),
            (Kernel::ModulatedGain { target, .. }, id) => target.get(id as usize).copied(),
            (Kernel::Mixer(state), 0) => Some(state.target_master),
            (Kernel::Mixer(state), 65) if state.gains.len() == 2 => Some(state.linked_depth),
            (Kernel::Mixer(state), 66) if state.gains.len() == 2 => {
                Some(u32::from(state.linked_enabled) as f32)
            }
            (Kernel::Mixer(state), id) => {
                let (index, pan) = crate::parameter_catalog::mixer_input_for_parameter(id)?;
                if pan {
                    state.target_pans.get(index).copied()
                } else {
                    state.independent_gains.get(index).copied()
                }
            }
            (Kernel::Custom { node, .. }, id) => node.parameter_target(id),
            _ => None,
        }
    }
}
