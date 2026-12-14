use super::*;

pub(super) enum Kernel {
    MidiInput,
    MidiArpeggiator(MidiArpeggiator),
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
    CvRange(MainRangeMapper),
    #[cfg(feature = "pack-looper")]
    LoopLayer(LoopLayerNode),
    #[cfg(feature = "pack-looper")]
    PlaybackGate(PlaybackGate),
    #[cfg(feature = "pack-looper")]
    TransportState(TransportState),
    #[cfg(feature = "pack-looper")]
    RecordState(RecordState),
    #[cfg(feature = "pack-looper")]
    RecordModePolicy(RecordModePolicy),
    #[cfg(feature = "pack-looper")]
    MusicalQuantizer(MusicalQuantizerNode),
    #[cfg(feature = "pack-looper")]
    TempoInference(TempoInference),
    #[cfg(feature = "pack-looper")]
    ForwardCommitScheduler(ForwardCommitSchedulerNode),
    ControlValue {
        value: f32,
    },
    #[cfg(feature = "pack-fx")]
    MidSide(MidSide),
    CvMath(CvMath),
    CvCurve(CvCurve),
    CvSelect(CvSelect),
    AudioSwitch(AudioSwitch),
    MidiSwitch(MidiSwitch),
    CvConvert(CvConvert),
    Clock(Clock),
    Ramp(Ramp),
    EdgeDetector(EdgeDetector),
    SignalAnalysis(SignalAnalysis),
    #[cfg(feature = "pack-fx")]
    Comb(Comb),
    #[cfg(feature = "pack-fx")]
    Allpass(Allpass),
    #[cfg(feature = "pack-fx")]
    FrequencyShift(FrequencyShift),
    VoiceAllocator(VoiceAllocator),
    CvFeedback,
    #[cfg(feature = "pack-spectral")]
    PartialSource(PartialSource),
    #[cfg(feature = "pack-spectral")]
    PartialShape(PartialShape),
    #[cfg(feature = "pack-spectral")]
    PartialDrive(PartialDrive),
    #[cfg(feature = "pack-spectral")]
    PartialMorph(PartialMorph),
    #[cfg(feature = "pack-spectral")]
    TemporalResynth(TemporalResynth),
    Keytrack(Keytrack),
    PitchMotion(PitchMotion),
    MidiCv(MidiCv),
    ControlInput(ControlInput),
    LinkClock(LinkClock),
    #[cfg(feature = "pack-fx")]
    Distortion(Distortion),
    #[cfg(feature = "pack-fx")]
    Compressor(Compressor),
    #[cfg(feature = "pack-fx")]
    Limiter(Limiter),
    #[cfg(feature = "pack-fx")]
    StereoDelay(StereoDelay),
    #[cfg(feature = "pack-fx")]
    Phaser(Phaser),
    #[cfg(feature = "pack-fx")]
    Chorus(Chorus),
    #[cfg(feature = "pack-spectral")]
    Eq8(Eq8),
    #[cfg(feature = "pack-fx")]
    WaveShaper(WaveShaper),
    #[cfg(feature = "pack-fx")]
    StereoWidener(StereoWidener),
    #[cfg(feature = "pack-spectral")]
    LegacyFilter(LegacyFilter),
    #[cfg(feature = "pack-fx")]
    Reverb(Reverb),
    #[cfg(feature = "pack-fx")]
    MultitapDelay(MultitapDelay),
    RingModulator(RingModulator),
    AudioFm(AudioFm),
    AudioSync(AudioSync),
    #[cfg(feature = "pack-fx")]
    TransientShaper(TransientShaper),
    #[cfg(feature = "pack-fx")]
    BitCrusher(BitCrusher),
    #[cfg(feature = "pack-spectral")]
    LegacyEq(LegacyEq),
    #[cfg(feature = "pack-fx")]
    FormantFilter(FormantFilter),
    #[cfg(feature = "pack-fx")]
    Resonator(Resonator),
    #[cfg(feature = "pack-spectral")]
    SineBank(SineBank),
    #[cfg(feature = "pack-fx")]
    ReverseDelay(ReverseDelay),
    #[cfg(feature = "pack-fx")]
    Stutter(Stutter),
    #[cfg(feature = "pack-fx")]
    PitchShifter(PitchShifter),
    #[cfg(feature = "pack-spectral")]
    PhaseVocoder(PhaseVocoder),
    #[cfg(feature = "pack-fx")]
    Shimmer(Shimmer),
    #[cfg(feature = "pack-spectral")]
    Granulator(Granulator),
    #[cfg(feature = "pack-looper")]
    LoopCapture(LoopCapture),
    #[cfg(feature = "pack-sampler")]
    SampleRegion(SampleRegion),
    #[cfg(feature = "pack-sampler")]
    SampleInstrument(SampleInstrument),
    #[cfg(feature = "pack-spectral")]
    MainVoiceBank(Box<MainVoiceBank>),
    #[cfg(feature = "pack-spectral")]
    SpectrumAnalyzer(SpectrumAnalyzer),
    #[cfg(feature = "pack-spectral")]
    FftSpectrum(Box<FftSpectrum>),
    EnvelopeFollower(EnvelopeFollower),
    EnvelopeControl(EnvelopeFollower),
    VoiceSynth(VoiceSynth),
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
    Custom {
        node: Box<dyn CustomNode>,
        spec: Arc<CustomNodeSpec>,
    },
    Output,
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
    pub(super) fn reset_processing(&mut self) {
        match self {
            Self::MidiInput
            | Self::InputRaw
            | Self::InputSidechain
            | Self::InputMonitor { .. }
            | Self::Constant { .. }
            | Self::Sum2 { .. }
            | Self::LinearBlend { .. }
            | Self::Output => {}
            Self::MidiArpeggiator(node) => node.reset(),
            Self::MidiTranspose(node) => node.reset(),
            Self::MidiNoteFilter(node) => node.reset(),
            Self::MidiScaleQuantizer(node) => node.reset(),
            Self::MidiVelocityMapper(node) => node.reset(),
            Self::Gain {
                target, current, ..
            } => *current = *target,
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
            #[cfg(feature = "pack-looper")]
            Self::LoopLayer(node) => node.reset_processing(),
            #[cfg(feature = "pack-looper")]
            Self::PlaybackGate(node) => node.reset(),
            #[cfg(feature = "pack-looper")]
            Self::TransportState(node) => node.reset(),
            #[cfg(feature = "pack-looper")]
            Self::RecordState(node) => node.reset(),
            #[cfg(feature = "pack-looper")]
            Self::RecordModePolicy(_) => {}
            #[cfg(feature = "pack-looper")]
            Self::MusicalQuantizer(node) => node.reset(),
            #[cfg(feature = "pack-looper")]
            Self::TempoInference(node) => node.reset(),
            #[cfg(feature = "pack-looper")]
            Self::ForwardCommitScheduler(node) => node.reset(),
            Self::ControlValue { .. } => {}
            #[cfg(feature = "pack-fx")]
            Self::MidSide(node) => node.reset(),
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
            #[cfg(feature = "pack-fx")]
            Self::Comb(node) => node.reset(),
            #[cfg(feature = "pack-fx")]
            Self::Allpass(node) => node.reset(),
            #[cfg(feature = "pack-fx")]
            Self::FrequencyShift(node) => node.reset(),
            Self::VoiceAllocator(node) => node.reset(),
            Self::CvFeedback | Self::Keytrack(_) => {}
            #[cfg(feature = "pack-spectral")]
            Self::PartialSource(_)
            | Self::PartialShape(_)
            | Self::PartialDrive(_)
            | Self::PartialMorph(_)
            | Self::TemporalResynth(_) => {}
            Self::PitchMotion(node) => node.reset(),
            Self::MidiCv(node) => node.reset(),
            Self::ControlInput(node) => node.reset(),
            Self::LinkClock(node) => node.reset(),
            #[cfg(feature = "pack-fx")]
            Self::Distortion(node) => node.reset(),
            #[cfg(feature = "pack-fx")]
            Self::Compressor(node) => node.reset(),
            #[cfg(feature = "pack-fx")]
            Self::Limiter(node) => node.reset(),
            #[cfg(feature = "pack-fx")]
            Self::StereoDelay(node) => node.reset(),
            #[cfg(feature = "pack-fx")]
            Self::Phaser(node) => node.reset(),
            #[cfg(feature = "pack-fx")]
            Self::Chorus(node) => node.reset(),
            #[cfg(feature = "pack-spectral")]
            Self::Eq8(node) => node.reset(),
            #[cfg(feature = "pack-fx")]
            Self::WaveShaper(node) => node.reset(),
            #[cfg(feature = "pack-fx")]
            Self::StereoWidener(node) => node.reset(),
            #[cfg(feature = "pack-spectral")]
            Self::LegacyFilter(node) => node.reset(),
            #[cfg(feature = "pack-fx")]
            Self::Reverb(node) => node.reset(),
            #[cfg(feature = "pack-fx")]
            Self::MultitapDelay(node) => node.reset(),
            Self::RingModulator(node) => node.reset(),
            Self::AudioFm(node) => node.reset(),
            Self::AudioSync(node) => node.reset(),
            #[cfg(feature = "pack-fx")]
            Self::TransientShaper(node) => node.reset(),
            #[cfg(feature = "pack-fx")]
            Self::BitCrusher(node) => node.reset(),
            #[cfg(feature = "pack-spectral")]
            Self::LegacyEq(node) => node.reset(),
            #[cfg(feature = "pack-fx")]
            Self::FormantFilter(node) => node.reset(),
            #[cfg(feature = "pack-fx")]
            Self::Resonator(node) => node.reset(),
            #[cfg(feature = "pack-spectral")]
            Self::SineBank(node) => node.reset(),
            #[cfg(feature = "pack-fx")]
            Self::ReverseDelay(node) => node.reset(),
            #[cfg(feature = "pack-fx")]
            Self::Stutter(node) => node.reset(),
            #[cfg(feature = "pack-fx")]
            Self::PitchShifter(node) => node.reset(),
            #[cfg(feature = "pack-spectral")]
            Self::PhaseVocoder(node) => node.reset(),
            #[cfg(feature = "pack-fx")]
            Self::Shimmer(node) => node.reset(),
            #[cfg(feature = "pack-spectral")]
            Self::Granulator(node) => node.reset(),
            #[cfg(feature = "pack-looper")]
            Self::LoopCapture(node) => node.reset_processing(),
            #[cfg(feature = "pack-sampler")]
            Self::SampleRegion(node) => node.reset(),
            #[cfg(feature = "pack-sampler")]
            Self::SampleInstrument(node) => node.reset(),
            #[cfg(feature = "pack-spectral")]
            Self::MainVoiceBank(node) => node.reset_processing(),
            #[cfg(feature = "pack-spectral")]
            Self::SpectrumAnalyzer(node) => node.reset(),
            #[cfg(feature = "pack-spectral")]
            Self::FftSpectrum(node) => node.reset(),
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
            });
        }
        Self::from_kind(kind, sample_rate, max_frames)
    }

    pub(super) fn from_kind(kind: &NodeKind, sample_rate: f32, max_frames: usize) -> Result<Self, GraphError> {
        Ok(match kind {
            NodeKind::MidiInput => Self::MidiInput,
            NodeKind::MidiArpeggiator { rate, mode } => {
                Self::MidiArpeggiator(MidiArpeggiator::new(sample_rate, *rate, *mode))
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
            NodeKind::LinearBlend { mix } => Self::LinearBlend { mix: *mix },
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
                let prepare = |values: &[f32], min: f32, max: f32| -> Result<Vec<f32>, GraphError> {
                    let mut result = crate::io::prepare_planar_buffer(1, values.len())
                        .map_err(|_| GraphError::ResourceAllocation)?;
                    for (target, value) in result.iter_mut().zip(values) { *target = value.clamp(min, max); }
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
                Self::Slew(SlewLimiter::new(*up, *down))
            }
            NodeKind::AttenuverterBias { amount, bias } => {
                Self::AttenuverterBias(AttenuverterBias::new(*amount, *bias))
            }
            NodeKind::SampleHold { mode } => Self::SampleHold(SampleHold::new(*mode)),
            NodeKind::CvMix { levels, offset } => Self::CvMix(CvMix::new(*levels, *offset)),
            NodeKind::CvCompare => Self::CvCompare(MainCompare::new()),
            NodeKind::CvRange => Self::CvRange(MainRangeMapper::new()),
            #[cfg(feature = "pack-looper")]
            NodeKind::LoopLayer { capacity_seconds } => Self::LoopLayer(
                LoopLayerNode::new(sample_rate, *capacity_seconds)
                    .ok_or(GraphError::ResourceAllocation)?,
            ),
            #[cfg(feature = "pack-looper")]
            NodeKind::PlaybackGate => Self::PlaybackGate(PlaybackGate::new(sample_rate)),
            #[cfg(feature = "pack-looper")]
            NodeKind::TransportState => Self::TransportState(TransportState::new()),
            #[cfg(feature = "pack-looper")]
            NodeKind::RecordState => Self::RecordState(RecordState::new()),
            #[cfg(feature = "pack-looper")]
            NodeKind::RecordModePolicy => Self::RecordModePolicy(RecordModePolicy::new(0)),
            #[cfg(feature = "pack-looper")]
            NodeKind::MusicalQuantizer => Self::MusicalQuantizer(MusicalQuantizerNode::new(
                sample_rate,
                crate::looper_control::Division::STRAIGHT,
            )),
            #[cfg(feature = "pack-looper")]
            NodeKind::TempoInference => {
                Self::TempoInference(TempoInference::new(sample_rate, 120.0))
            }
            #[cfg(feature = "pack-looper")]
            NodeKind::ForwardCommitScheduler => {
                Self::ForwardCommitScheduler(ForwardCommitSchedulerNode::new(sample_rate))
            }
            NodeKind::ControlValue { value } => Self::ControlValue { value: *value },
            #[cfg(feature = "pack-fx")]
            NodeKind::MidSide { mode, width } => {
                #[cfg(feature = "pack-fx")]
                Self::MidSide(MidSide::new(sample_rate, *mode, *width))
            }
            NodeKind::CvMath {
                operation,
                constant,
            } => Self::CvMath(CvMath::new(*operation, *constant)),
            NodeKind::CvCurve { shape, amount } => Self::CvCurve(CvCurve::new(*shape, *amount)),
            NodeKind::CvSelect { index } => Self::CvSelect(CvSelect::new(*index)),
            NodeKind::AudioSwitch { select } => {
                Self::AudioSwitch(AudioSwitch::new(sample_rate, *select))
            }
            NodeKind::MidiSwitch { select } => Self::MidiSwitch(MidiSwitch::new(*select)),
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
            #[cfg(feature = "pack-fx")]
            NodeKind::Comb {
                max_delay_ms,
                params,
            } => Self::Comb(Comb::new(sample_rate, *max_delay_ms, *params)),
            #[cfg(feature = "pack-fx")]
            NodeKind::Allpass {
                max_delay_ms,
                params,
            } => Self::Allpass(Allpass::new(sample_rate, *max_delay_ms, *params)),
            #[cfg(feature = "pack-fx")]
            NodeKind::FrequencyShift { params } => {
                #[cfg(feature = "pack-fx")]
                Self::FrequencyShift(FrequencyShift::new(sample_rate, *params))
            }
            NodeKind::VoiceAllocator { voices } => Self::VoiceAllocator(VoiceAllocator::new(*voices)),
            NodeKind::CvFeedback => Self::CvFeedback,
            #[cfg(feature = "pack-spectral")]
            NodeKind::PartialSet => Self::PartialSource(PartialSource::new()),
            #[cfg(feature = "pack-spectral")]
            NodeKind::PartialShape { params } => Self::PartialShape(PartialShape::new(*params)),
            #[cfg(feature = "pack-spectral")]
            NodeKind::PartialDrive { params } => Self::PartialDrive(PartialDrive::new(*params)),
            #[cfg(feature = "pack-spectral")]
            NodeKind::PartialMorph { params } => Self::PartialMorph(PartialMorph::new(*params)),
            #[cfg(feature = "pack-spectral")]
            NodeKind::TemporalResynth { params } => {
                Self::TemporalResynth(TemporalResynth::new(*params))
            }
            NodeKind::Keytrack { params } => Self::Keytrack(Keytrack::new(*params)),
            NodeKind::PitchMotion { params } => {
                Self::PitchMotion(PitchMotion::new(sample_rate, *params))
            }
            NodeKind::MidiCc { params } => {
                Self::MidiCv(MidiCv::new(sample_rate, MidiCvSource::ControlChange, params))
            }
            NodeKind::MidiBend { params } => {
                Self::MidiCv(MidiCv::new(sample_rate, MidiCvSource::PitchBend, params))
            }
            NodeKind::ControlInput { params } => {
                Self::ControlInput(ControlInput::new(sample_rate, *params))
            }
            NodeKind::LinkClock { params } => Self::LinkClock(LinkClock::new(sample_rate, *params)),
            #[cfg(feature = "pack-fx")]
            NodeKind::Distortion { drive, mix, output } => {
                #[cfg(feature = "pack-fx")]
                Self::Distortion(Distortion::new(sample_rate, *drive, *mix, *output))
            }
            #[cfg(feature = "pack-fx")]
            NodeKind::Compressor { params } => {
                #[cfg(feature = "pack-fx")]
                Self::Compressor(Compressor::new(sample_rate, *params))
            }
            #[cfg(feature = "pack-fx")]
            NodeKind::Limiter { params } => Self::Limiter(Limiter::new(sample_rate, *params)),
            #[cfg(feature = "pack-fx")]
            NodeKind::StereoDelay { params } => {
                #[cfg(feature = "pack-fx")]
                Self::StereoDelay(StereoDelay::new(sample_rate, *params))
            }
            #[cfg(feature = "pack-fx")]
            NodeKind::Phaser { params } => Self::Phaser(Phaser::new(sample_rate, *params)),
            #[cfg(feature = "pack-fx")]
            NodeKind::Chorus { params } => {
                #[cfg(feature = "pack-fx")]
                Self::Chorus(Chorus::new(sample_rate, max_frames, *params))
            }
            #[cfg(feature = "pack-spectral")]
            NodeKind::Eq8 { params } => Self::Eq8(Eq8::new(sample_rate, *params)),
            #[cfg(feature = "pack-fx")]
            NodeKind::WaveShaper { params } => {
                #[cfg(feature = "pack-fx")]
                Self::WaveShaper(WaveShaper::new(sample_rate, *params))
            }
            #[cfg(feature = "pack-fx")]
            NodeKind::StereoWidener { params } => {
                #[cfg(feature = "pack-fx")]
                Self::StereoWidener(StereoWidener::new(sample_rate, *params))
            }
            #[cfg(feature = "pack-spectral")]
            NodeKind::LegacyFilter { params } => {
                #[cfg(feature = "pack-spectral")]
                Self::LegacyFilter(LegacyFilter::new(sample_rate, *params))
            }
            #[cfg(feature = "pack-fx")]
            NodeKind::Reverb { params } => Self::Reverb(Reverb::new(sample_rate, *params)),
            #[cfg(feature = "pack-fx")]
            NodeKind::MultitapDelay { params } => {
                #[cfg(feature = "pack-fx")]
                Self::MultitapDelay(MultitapDelay::new(sample_rate, max_frames, *params))
            }
            NodeKind::RingModulator { params } => {
                Self::RingModulator(RingModulator::new(sample_rate, *params))
            }
            NodeKind::AudioFm { params } => {
                Self::AudioFm(AudioFm::new(sample_rate, max_frames, *params))
            }
            NodeKind::AudioSync { params } => {
                Self::AudioSync(AudioSync::new(sample_rate, max_frames, *params))
            }
            #[cfg(feature = "pack-fx")]
            NodeKind::TransientShaper { params } => {
                #[cfg(feature = "pack-fx")]
                Self::TransientShaper(TransientShaper::new(sample_rate, *params))
            }
            #[cfg(feature = "pack-fx")]
            NodeKind::BitCrusher { params } => {
                #[cfg(feature = "pack-fx")]
                Self::BitCrusher(BitCrusher::new(sample_rate, *params))
            }
            #[cfg(feature = "pack-spectral")]
            NodeKind::LegacyEq { params } => Self::LegacyEq(LegacyEq::new(sample_rate, *params)),
            #[cfg(feature = "pack-fx")]
            NodeKind::FormantFilter { params } => {
                #[cfg(feature = "pack-fx")]
                Self::FormantFilter(FormantFilter::new(sample_rate, *params))
            }
            #[cfg(feature = "pack-fx")]
            NodeKind::Resonator { params } => Self::Resonator(Resonator::new(sample_rate, *params)),
            #[cfg(feature = "pack-spectral")]
            NodeKind::SineBank { params } => {
                // A bank without an authored partial set is a single sine at
                // its reference fundamental, so insertion is audible; an
                // authored set replaces it.
                let mut bank = SineBank::new(sample_rate, *params);
                let mut partials = PartialSet::default();
                partials.count = 1;
                partials.partials[0] = sine_bank::Partial {
                    frequency: 440.0,
                    amplitude: 1.0,
                    phase: 0.0,
                    decay_rate: 0.0,
                };
                bank.load_partials(partials);
                Self::SineBank(bank)
            }
            #[cfg(feature = "pack-fx")]
            NodeKind::ReverseDelay { params } => {
                #[cfg(feature = "pack-fx")]
                Self::ReverseDelay(ReverseDelay::new(sample_rate, max_frames, *params))
            }
            #[cfg(feature = "pack-fx")]
            NodeKind::Stutter { params } => {
                #[cfg(feature = "pack-fx")]
                Self::Stutter(Stutter::new(sample_rate, max_frames, *params))
            }
            #[cfg(feature = "pack-fx")]
            NodeKind::PitchShifter { params } => {
                #[cfg(feature = "pack-fx")]
                Self::PitchShifter(PitchShifter::new(sample_rate, max_frames, *params))
            }
            #[cfg(feature = "pack-spectral")]
            NodeKind::PhaseVocoder { params } => {
                Self::PhaseVocoder(PhaseVocoder::new(sample_rate, *params))
            }
            #[cfg(feature = "pack-fx")]
            NodeKind::Shimmer { params } => {
                #[cfg(feature = "pack-fx")]
                Self::Shimmer(Shimmer::new(sample_rate, max_frames, *params))
            }
            #[cfg(feature = "pack-spectral")]
            NodeKind::Granulator { params } => {
                #[cfg(feature = "pack-spectral")]
                Self::Granulator(Granulator::new(sample_rate, max_frames, *params))
            }
            #[cfg(feature = "pack-looper")]
            NodeKind::LoopCapture {
                capacity_seconds,
                mix,
            } => Self::LoopCapture(LoopCapture::new(sample_rate, *capacity_seconds, *mix).ok_or(GraphError::ResourceAllocation)?),
            #[cfg(feature = "pack-looper")]
            NodeKind::RetrospectiveCapture { capacity_seconds } => Self::LoopCapture(
                LoopCapture::new_retrospective(sample_rate, *capacity_seconds).ok_or(GraphError::ResourceAllocation)?,
            ),
            #[cfg(feature = "pack-sampler")]
            NodeKind::SampleRegion => Self::SampleRegion(SampleRegion::new(sample_rate)),
            #[cfg(feature = "pack-sampler")]
            NodeKind::SampleInstrument => {
                Self::SampleInstrument(SampleInstrument::new(sample_rate))
            }
            #[cfg(feature = "pack-spectral")]
            NodeKind::MainVoiceBank { fft_order } => Self::MainVoiceBank(Box::new(
                MainVoiceBank::new(sample_rate, max_frames, *fft_order),
            )),
            #[cfg(feature = "pack-spectral")]
            NodeKind::SpectrumAnalyzer {
                sensitivity,
                smoothing,
                floor_db,
            } => Self::SpectrumAnalyzer(SpectrumAnalyzer::new(
                sample_rate,
                *sensitivity,
                *smoothing,
                *floor_db,
            )),
            #[cfg(feature = "pack-spectral")]
            NodeKind::FftSpectrum {
                smoothing,
                floor_db,
            } => Self::FftSpectrum(Box::new(FftSpectrum::new(
                sample_rate,
                *smoothing,
                *floor_db,
            ))),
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
            NodeKind::VoiceSynth => Self::VoiceSynth(VoiceSynth::new(sample_rate)),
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
            (Self::Gain { target, .. }, 0) => *target = value.max(0.0),
            (Self::Gain { muted, .. }, 1) => *muted = value >= 0.5,
            (Self::Constant { value: current }, 0) => *current = value,
            (Self::Sum2 { gain_a, .. }, 0) => *gain_a = value,
            (Self::Sum2 { gain_b, .. }, 1) => *gain_b = value,
            (Self::LinearBlend { mix }, 0) => *mix = value.clamp(0.0, 1.0),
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
                let Some((index, pan)) = crate::parameter_catalog::mixer_input_for_parameter(id) else { return false; };
                if index >= state.gains.len() { return false; }
                if pan { state.target_pans[index] = value.clamp(-1.0, 1.0); }
                else {
                    let gain = value.clamp(0.0, 2.0);
                    state.independent_gains[index] = gain;
                    if !state.linked_enabled { state.target_gains[index] = gain; }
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
            #[cfg(feature = "pack-looper")]
            (Self::LoopLayer(node), id) => return node.set_parameter(id, value),
            #[cfg(feature = "pack-looper")]
            (Self::PlaybackGate(node), 0) => return node.set_muted(value),
            #[cfg(feature = "pack-looper")]
            (Self::RecordModePolicy(node), 0) => return node.set_mode(value),
            #[cfg(feature = "pack-looper")]
            (Self::MusicalQuantizer(node), id) => return node.set_parameter(id, value),
            #[cfg(feature = "pack-looper")]
            (Self::TempoInference(node), 0) => return node.set_target_bpm(value),
            #[cfg(feature = "pack-looper")]
            (Self::ForwardCommitScheduler(node), 0) => return node.set_tempo(value),
            (Self::ControlValue { value: current }, 0) => *current = value,
            #[cfg(feature = "pack-fx")]
            (Self::MidSide(node), id) => return node.set_parameter(id, value),
            (Self::CvMath(node), id) => return node.set_parameter(id, value),
            (Self::CvCurve(node), id) => return node.set_parameter(id, value),
            (Self::CvSelect(node), id) => return node.set_parameter(id, value),
            (Self::AudioSwitch(node), id) => return node.set_parameter(id, value),
            (Self::CvConvert(node), id) => return node.set_parameter(id, value),
            (Self::Clock(node), id) => return node.set_parameter(id, value),
            (Self::Ramp(node), id) => return node.set_parameter(id, value),
            (Self::EdgeDetector(node), id) => return node.set_parameter(id, value),
            (Self::SignalAnalysis(node), id) => return node.set_parameter(id, value),
            #[cfg(feature = "pack-fx")]
            (Self::Comb(node), id) => return node.set_parameter(id, value),
            #[cfg(feature = "pack-fx")]
            (Self::Allpass(node), id) => return node.set_parameter(id, value),
            #[cfg(feature = "pack-fx")]
            (Self::FrequencyShift(node), id) => return node.set_parameter(id, value),
            (Self::VoiceAllocator(node), id) => return node.set_parameter(id, value),
            #[cfg(feature = "pack-spectral")]
            (Self::PartialShape(node), id) => return node.set_parameter(id, value),
            #[cfg(feature = "pack-spectral")]
            (Self::PartialDrive(node), id) => return node.set_parameter(id, value),
            #[cfg(feature = "pack-spectral")]
            (Self::PartialMorph(node), id) => return node.set_parameter(id, value),
            #[cfg(feature = "pack-spectral")]
            (Self::TemporalResynth(node), id) => return node.set_parameter(id, value),
            (Self::Keytrack(node), id) => return node.set_parameter(id, value),
            (Self::PitchMotion(node), id) => return node.set_parameter(id, value),
            (Self::MidiCv(node), id) => return node.set_parameter(id, value),
            (Self::ControlInput(node), id) => return node.set_parameter(id, value),
            (Self::LinkClock(node), id) => return node.set_parameter(id, value),
            #[cfg(feature = "pack-fx")]
            (Self::Distortion(distortion), id) => return distortion.set_parameter(id, value),
            #[cfg(feature = "pack-fx")]
            (Self::Compressor(compressor), id) => return compressor.set_parameter(id, value),
            #[cfg(feature = "pack-fx")]
            (Self::Limiter(limiter), id) => return limiter.set_parameter(id, value),
            #[cfg(feature = "pack-fx")]
            (Self::StereoDelay(delay), id) => return delay.set_parameter(id, value),
            #[cfg(feature = "pack-fx")]
            (Self::Phaser(phaser), id) => return phaser.set_parameter(id, value),
            #[cfg(feature = "pack-fx")]
            (Self::Chorus(chorus), id) => return chorus.set_parameter(id, value),
            #[cfg(feature = "pack-spectral")]
            (Self::Eq8(eq), id) => return eq.set_parameter(id, value),
            #[cfg(feature = "pack-fx")]
            (Self::WaveShaper(shaper), id) => return shaper.set_parameter(id, value),
            #[cfg(feature = "pack-fx")]
            (Self::StereoWidener(widener), id) => return widener.set_parameter(id, value),
            #[cfg(feature = "pack-spectral")]
            (Self::LegacyFilter(filter), id) => return filter.set_parameter(id, value),
            #[cfg(feature = "pack-fx")]
            (Self::Reverb(reverb), id) => return reverb.set_parameter(id, value),
            #[cfg(feature = "pack-fx")]
            (Self::MultitapDelay(delay), id) => return delay.set_parameter(id, value),
            (Self::RingModulator(ring), id) => return ring.set_parameter(id, value),
            (Self::AudioFm(fm), id) => return fm.set_parameter(id, value),
            (Self::AudioSync(sync), id) => return sync.set_parameter(id, value),
            #[cfg(feature = "pack-fx")]
            (Self::TransientShaper(transient), id) => return transient.set_parameter(id, value),
            #[cfg(feature = "pack-fx")]
            (Self::BitCrusher(crusher), id) => return crusher.set_parameter(id, value),
            #[cfg(feature = "pack-spectral")]
            (Self::LegacyEq(eq), id) => return eq.set_parameter(id, value),
            #[cfg(feature = "pack-fx")]
            (Self::FormantFilter(formant), id) => return formant.set_parameter(id, value),
            #[cfg(feature = "pack-fx")]
            (Self::Resonator(resonator), id) => return resonator.set_parameter(id, value),
            #[cfg(feature = "pack-spectral")]
            (Self::SineBank(bank), id) => return bank.set_parameter(id, value),
            #[cfg(feature = "pack-fx")]
            (Self::ReverseDelay(delay), id) => return delay.set_parameter(id, value),
            #[cfg(feature = "pack-fx")]
            (Self::Stutter(stutter), id) => return stutter.set_parameter(id, value),
            #[cfg(feature = "pack-fx")]
            (Self::PitchShifter(shifter), id) => return shifter.set_parameter(id, value),
            #[cfg(feature = "pack-spectral")]
            (Self::PhaseVocoder(vocoder), id) => return vocoder.set_parameter(id, value),
            #[cfg(feature = "pack-fx")]
            (Self::Shimmer(shimmer), id) => return shimmer.set_parameter(id, value),
            #[cfg(feature = "pack-spectral")]
            (Self::Granulator(granulator), id) => return granulator.set_parameter(id, value),
            #[cfg(feature = "pack-looper")]
            (Self::LoopCapture(loop_node), id) => return loop_node.set_parameter(id, value),
            #[cfg(feature = "pack-sampler")]
            (Self::SampleRegion(player), id) => return player.set_parameter(id, value),
            #[cfg(feature = "pack-sampler")]
            (Self::SampleInstrument(instrument), id) => return instrument.set_parameter(id, value),
            #[cfg(feature = "pack-spectral")]
            (Self::MainVoiceBank(bank), id) => return bank.set_parameter(id, value),
            #[cfg(feature = "pack-spectral")]
            (Self::SpectrumAnalyzer(analyzer), id) => return analyzer.set_parameter(id, value),
            #[cfg(feature = "pack-spectral")]
            (Self::FftSpectrum(analyzer), id) => return analyzer.set_parameter(id, value),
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
            #[cfg(feature = "pack-sampler")]
            Self::SampleRegion(player) => {
                player.event(event);
                true
            }
            #[cfg(feature = "pack-sampler")]
            Self::SampleInstrument(instrument) => {
                instrument.event(event);
                true
            }
            #[cfg(feature = "pack-spectral")]
            Self::MainVoiceBank(bank) => {
                bank.event(event);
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
            Self::Custom { node, spec } if spec.accepts_midi() => {
                node.send_event(event);
                true
            }
            _ => false,
        }
    }

    pub(super) fn accepts_events(&self) -> bool {
        match self {
            Self::MidiInput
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
            #[cfg(feature = "pack-sampler")]
            Self::SampleRegion(_) | Self::SampleInstrument(_) => true,
            #[cfg(feature = "pack-spectral")]
            Self::MainVoiceBank(_) => true,
            Self::Custom { spec, .. } => spec.accepts_midi(),
            _ => false,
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
            (Kernel::LinearBlend { mix }, 0) => Some(*mix),
            (Kernel::Crossfader(state), id @ 0..=2) => Some(state.target[id as usize]),
            (Kernel::Svf(filter), 0) => Some(filter.mode() as u32 as f32),
            (Kernel::Svf(filter), 1) => Some(filter.cutoff()),
            (Kernel::Svf(filter), 2) => Some(filter.resonance()),
            (Kernel::Svf(filter), 3) => Some(filter.drive()),
            #[cfg(feature = "pack-spectral")]
            (Kernel::Eq8(eq), id) => eq.control_snapshot().get(id as usize).copied(),
            #[cfg(feature = "pack-fx")]
            (Kernel::WaveShaper(node), id) => node.target_parameter(id),
            #[cfg(feature = "pack-spectral")]
            (Kernel::LegacyFilter(node), id) => node.target_parameter(id),
            (Kernel::ModulatedSvf{filter,..},0)=>Some(filter.mode() as u32 as f32),
            (Kernel::ModulatedSvf{filter,..},1)=>Some(filter.cutoff()),
            (Kernel::ModulatedSvf{filter,..},2)=>Some(filter.resonance()),
            (Kernel::ModulatedSvf{depth_hz,..},3)=>Some(*depth_hz),
            (Kernel::ModulatedSvf{filter,..},4)=>Some(filter.drive()),
            (Kernel::Slew(node),id)=>node.target_parameter(id),
            (Kernel::AttenuverterBias(node),id)=>node.target_parameter(id),
            (Kernel::SampleHold(node),id)=>node.target_parameter(id),
            (Kernel::CvMix(node),id)=>node.target_parameter(id),
            (Kernel::CvCompare(node),id)=>node.target_parameter(id),
            (Kernel::CvRange(node),id)=>node.target_parameter(id),
            #[cfg(feature = "pack-looper")]
            (Kernel::LoopLayer(node), id) => node.target_parameter(id),
            #[cfg(feature = "pack-looper")]
            (Kernel::PlaybackGate(node), 0) => Some(f32::from(node.muted())),
            #[cfg(feature = "pack-looper")]
            (Kernel::RecordModePolicy(node), 0) => Some(node.mode() as u32 as f32),
            #[cfg(feature = "pack-looper")]
            (Kernel::MusicalQuantizer(node), id) => node.target_parameter(id),
            #[cfg(feature = "pack-looper")]
            (Kernel::TempoInference(node), 0) => Some(node.target_bpm()),
            #[cfg(feature = "pack-looper")]
            (Kernel::ForwardCommitScheduler(node), 0) => Some(node.tempo()),
            (Kernel::ControlValue { value }, 0) => Some(*value),
            #[cfg(feature = "pack-fx")]
            (Kernel::MidSide(node), id) => node.target_parameter(id),
            (Kernel::CvMath(node), id) => node.target_parameter(id),
            (Kernel::CvCurve(node), id) => node.target_parameter(id),
            (Kernel::CvSelect(node), id) => node.target_parameter(id),
            (Kernel::AudioSwitch(node), id) => node.target_parameter(id),
            (Kernel::MidiSwitch(node), id) => node.target_parameter(id),
            (Kernel::CvConvert(node), id) => node.target_parameter(id),
            (Kernel::Clock(node), id) => node.target_parameter(id),
            (Kernel::Ramp(node), id) => node.target_parameter(id),
            (Kernel::EdgeDetector(node), id) => node.target_parameter(id),
            (Kernel::SignalAnalysis(node), id) => node.target_parameter(id),
            #[cfg(feature = "pack-fx")]
            (Kernel::Comb(node), id) => node.target_parameter(id),
            #[cfg(feature = "pack-fx")]
            (Kernel::Allpass(node), id) => node.target_parameter(id),
            #[cfg(feature = "pack-fx")]
            (Kernel::FrequencyShift(node), id) => node.target_parameter(id),
            (Kernel::VoiceAllocator(node), id) => node.target_parameter(id),
            #[cfg(feature = "pack-spectral")]
            (Kernel::PartialShape(node), id) => node.target_parameter(id),
            #[cfg(feature = "pack-spectral")]
            (Kernel::PartialDrive(node), id) => node.target_parameter(id),
            #[cfg(feature = "pack-spectral")]
            (Kernel::PartialMorph(node), id) => node.target_parameter(id),
            #[cfg(feature = "pack-spectral")]
            (Kernel::TemporalResynth(node), id) => node.target_parameter(id),
            (Kernel::Keytrack(node), id) => node.target_parameter(id),
            (Kernel::PitchMotion(node), id) => node.target_parameter(id),
            (Kernel::MidiCv(node), id) => node.target_parameter(id),
            (Kernel::ControlInput(node), id) => node.target_parameter(id),
            (Kernel::LinkClock(node), id) => node.target_parameter(id),
            (Kernel::NoiseGenerator(node),id)=>node.target_parameter(id),
            (Kernel::RingModulator(node),id)=>node.target_parameter(id),
            #[cfg(feature = "pack-fx")]
            (Kernel::StereoWidener(node), id) => node.target_parameter(id),
            #[cfg(feature = "pack-fx")]
            (Kernel::Distortion(node), id) => node.target_parameter(id),
            (Kernel::Oscillator(node), id) => node.target_parameter(id),
            (Kernel::AdsrEnvelope(node), id) => node.target_parameter(id),
            (Kernel::Lfo(node), id) => node.target_parameter(id),
            (Kernel::VoiceSynth(node), id) => node.target_parameter(id),
            (Kernel::MidiTranspose(node), 0) => Some(node.semitones() as f32),
            #[cfg(feature = "pack-looper")]
            (Kernel::LoopCapture(node), id) => node.parameter_target(id),
            #[cfg(feature = "pack-sampler")]
            (Kernel::SampleRegion(node), id) => node.target_parameter(id),
            #[cfg(feature = "pack-sampler")]
            (Kernel::SampleInstrument(node), id) => node.target_parameter(id),
            #[cfg(feature = "pack-spectral")]
            (Kernel::PhaseVocoder(node), id) if id < 5 => Some(node.target_parameter(id as usize)),
            #[cfg(feature = "pack-spectral")]
            (Kernel::Granulator(node), id) => node.target_parameter(id),
            #[cfg(feature = "pack-fx")]
            (Kernel::Compressor(node), id) => node.target_parameter(id),
            #[cfg(feature = "pack-fx")]
            (Kernel::Limiter(node), id) => node.target_parameter(id),
            #[cfg(feature = "pack-fx")]
            (Kernel::StereoDelay(node), id) => node.target_parameter(id),
            #[cfg(feature = "pack-fx")]
            (Kernel::Phaser(node), id) => node.target_parameter(id),
            #[cfg(feature = "pack-fx")]
            (Kernel::Chorus(node), id) => node.target_parameter(id),
            #[cfg(feature = "pack-fx")]
            (Kernel::Reverb(node), id) => node.target_parameter(id),
            #[cfg(feature = "pack-fx")]
            (Kernel::MultitapDelay(node), id) => node.target_parameter(id),
            #[cfg(feature = "pack-fx")]
            (Kernel::TransientShaper(node), id) => node.target_parameter(id),
            #[cfg(feature = "pack-fx")]
            (Kernel::BitCrusher(node), id) => node.target_parameter(id),
            #[cfg(feature = "pack-spectral")]
            (Kernel::LegacyEq(node), id) => node.target_parameter(id),
            #[cfg(feature = "pack-fx")]
            (Kernel::FormantFilter(node), id) => node.target_parameter(id),
            #[cfg(feature = "pack-fx")]
            (Kernel::Resonator(node), id) => node.target_parameter(id),
            #[cfg(feature = "pack-fx")]
            (Kernel::ReverseDelay(node), id) => node.target_parameter(id),
            #[cfg(feature = "pack-fx")]
            (Kernel::Stutter(node), id) => node.target_parameter(id),
            #[cfg(feature = "pack-fx")]
            (Kernel::PitchShifter(node), id) => node.target_parameter(id),
            #[cfg(feature = "pack-fx")]
            (Kernel::Shimmer(node), id) => node.target_parameter(id),
            #[cfg(feature = "pack-spectral")]
            (Kernel::SpectrumAnalyzer(node), id) => node.target_parameter(id),
            #[cfg(feature = "pack-spectral")]
            (Kernel::FftSpectrum(node), id) => node.target_parameter(id),
            (Kernel::EnvelopeFollower(node), id) => node.target_parameter(id),
            (Kernel::EnvelopeControl(node), id) => node.target_parameter(id),
            (Kernel::PhraseGain(node), id) => node.target_parameter(id),
            (Kernel::AudioFm(node), id) => node.target_parameter(id),
            (Kernel::AudioSync(node), id) => node.target_parameter(id),
            #[cfg(feature = "pack-spectral")]
            (Kernel::SineBank(node), id) => node.target_parameter(id),
            #[cfg(feature = "pack-spectral")]
            (Kernel::MainVoiceBank(node), id) => node.target_parameter(id),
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
                if pan { state.target_pans.get(index).copied() } else { state.independent_gains.get(index).copied() }
            }
            (Kernel::Custom { node, .. }, id) => node.parameter_target(id),
            _ => None,
        }
    }
}
