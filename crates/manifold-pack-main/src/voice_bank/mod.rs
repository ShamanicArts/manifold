//! Prepared, eight-voice Main wave/sample and Ring branches. The original UI's voice ownership is
//! preserved; per-sample ADSR timing is an explicit v2 change from its UI tick.

#[allow(dead_code)]
mod allocator;
#[allow(dead_code)]
mod arpeggiator;
mod note_filter;
mod scale_quantizer;
mod transpose;
mod velocity_mapper;

use self::allocator::{EnvelopePhase, MAIN_VOICE_COUNT, MainVoiceAllocator, MainVoiceSlot};
use self::arpeggiator::{ArpChanges, MainArpeggiator};
use self::note_filter::MainNoteFilter;
use self::scale_quantizer::MainScaleQuantizer;
use self::transpose::MainTranspose;
use self::velocity_mapper::MainVelocityMapper;
use manifold_core::envelope::AdsrEnvelope;
use manifold_core::envelope_follower::EnvelopeFollower;
use manifold_core::events::EventKind;
use manifold_core::oscillator::Oscillator;
use manifold_core::phrase_gain::PhraseGain;
use manifold_core::pitch_motion::MainDirectionalMotion;
use manifold_core::pitch_routing::route_main_pitch;
use manifold_core::ring_modulator::RingModulator;
use manifold_core::wave_add_oscillator::{WaveAddOscillator, prepare_default_tables};
use manifold_pack_sampler::sample_region::{
    PreparedStereo, RetiredStereo, SampleRegion, ValidatedStereo,
};
use manifold_pack_spectral::phase_vocoder::PhaseVocoder;
use manifold_pack_spectral::sine_bank::{DEFAULTS as SINE_DEFAULTS, PartialSet, SineBank};
use manifold_pack_spectral::spectral_targets::{
    AddFlavor, prepare_add_target, prepare_morph_target,
};
use manifold_pack_spectral::temporal_partials::{
    MAX_TEMPORAL_FRAMES, TemporalFrame, interpolate_temporal_frames,
};

pub const MAX_MAIN_TEMPORAL_TARGETS: usize = 256;

pub use manifold_node::protocol::partials::MainTemporalRecipe;

fn prepare_raw_temporal_target(
    frames: &[TemporalFrame],
    recipe: MainTemporalRecipe,
    wave: &PartialSet,
    position: f32,
    mode: u32,
) -> PartialSet {
    let source = interpolate_temporal_frames(frames, position, recipe.smooth, recipe.contrast);
    if mode == 4 {
        prepare_add_target(&source, recipe.shape, recipe.add_flavor)
    } else {
        prepare_morph_target(wave, &source, recipe.morph, recipe.shape)
    }
}

struct MainVoice {
    player: SampleRegion,
    oscillator: Oscillator,
    vocoder: PhaseVocoder,
    ring_sample_to_wave: RingModulator,
    ring_wave_to_sample: RingModulator,
    wave_add: SineBank,
    wave_add_oscillator: WaveAddOscillator,
    sample_add: SineBank,
    follower: EnvelopeFollower,
    phrase: PhraseGain,
    envelope: AdsrEnvelope,
    motion: MainDirectionalMotion,
    mapped_gain: f32,
    last_left: f32,
    last_right: f32,
    declick_left: f32,
    declick_right: f32,
    declick_remaining: usize,
}

pub struct MainVoiceBank {
    allocator: MainVoiceAllocator,
    arp_sources: MainVoiceAllocator,
    arpeggiator: MainArpeggiator,
    arp_connected: bool,
    sample_clock: u64,
    scale_quantizer: MainScaleQuantizer,
    transpose: MainTranspose,
    note_filter: MainNoteFilter,
    velocity_mapper: MainVelocityMapper,
    velocity_gain_smoothing: f32,
    voices: [MainVoice; MAIN_VOICE_COUNT],
    raw_left: Vec<f32>,
    raw_right: Vec<f32>,
    pitched_left: Vec<f32>,
    pitched_right: Vec<f32>,
    wave: Vec<f32>,
    ring_left: Vec<f32>,
    ring_right: Vec<f32>,
    add_wave_left: Vec<f32>,
    add_wave_right: Vec<f32>,
    add_sample_left: Vec<f32>,
    add_sample_right: Vec<f32>,
    add_left: Vec<f32>,
    add_right: Vec<f32>,
    sample_envelope: Vec<f32>,
    temporal_source_targets: Vec<PartialSet>,
    temporal_source_frames: Vec<TemporalFrame>,
    temporal_recipe: Option<MainTemporalRecipe>,
    wave_target: PartialSet,
    temporal_positions: [f32; MAIN_VOICE_COUNT],
    temporal_speed: f32,
    original_add_wave: bool,
    waveform: u32,
    blend: f32,
    root_note: f32,
    keytrack: u32,
    sample_pitch: f32,
    pitch_mode: u32,
    direction_mode: u32,
    depth: f32,
    wave_to_sample: f32,
    sample_to_wave: f32,
    retrigger: bool,
    master: f32,
    time_stretch: f32,
    declick_samples: usize,
}

impl MainVoiceBank {
    pub fn new(sample_rate: f32, max_frames: usize, fft_order: u32) -> Self {
        let order = fft_order.clamp(9, 12);
        let mut add_wave_defaults = SINE_DEFAULTS;
        // The original Add oscillator is prepared at 220 Hz before note-on retunes it.
        add_wave_defaults[0] = 220.0;
        let wave_add_tables = prepare_default_tables();
        let voices = std::array::from_fn(|_| {
            let mut envelope = AdsrEnvelope::new(sample_rate);
            envelope.set_parameter(0, 0.005);
            envelope.set_parameter(1, 0.08);
            envelope.set_parameter(2, 0.8);
            envelope.set_parameter(3, 0.16);
            let mut player = SampleRegion::new(sample_rate);
            player.set_parameter(8, 0.1);
            MainVoice {
                player,
                oscillator: Oscillator::new(sample_rate, 261.62555, 0.0, 0),
                vocoder: PhaseVocoder::new(sample_rate, [0.0, 0.0, 1.0, 0.0, order as f32, 0.0]),
                ring_sample_to_wave: RingModulator::new(sample_rate, [120.0, 0.0, 0.0, 0.0, 0.0]),
                ring_wave_to_sample: RingModulator::new(sample_rate, [120.0, 0.0, 0.0, 0.0, 0.0]),
                wave_add: SineBank::new(sample_rate, add_wave_defaults),
                wave_add_oscillator: WaveAddOscillator::new(sample_rate, wave_add_tables.clone()),
                sample_add: SineBank::new(sample_rate, SINE_DEFAULTS),
                follower: EnvelopeFollower::new(sample_rate, 8.0, 85.0),
                phrase: PhraseGain::new(sample_rate, 0.0, 0.2),
                envelope,
                motion: MainDirectionalMotion::new(sample_rate),
                mapped_gain: 1.0,
                last_left: 0.0,
                last_right: 0.0,
                declick_left: 0.0,
                declick_right: 0.0,
                declick_remaining: 0,
            }
        });
        let declick_samples = ((sample_rate.max(1.0) * 0.0025).round() as usize).max(1);
        Self {
            allocator: MainVoiceAllocator::default(),
            arp_sources: MainVoiceAllocator::default(),
            arpeggiator: MainArpeggiator::new(sample_rate),
            arp_connected: false,
            sample_clock: 0,
            scale_quantizer: MainScaleQuantizer::new(),
            transpose: MainTranspose::new(),
            note_filter: MainNoteFilter::new(),
            velocity_mapper: MainVelocityMapper::new(),
            velocity_gain_smoothing: (1.0 - (-1.0 / (0.010 * sample_rate)).exp())
                .clamp(0.0001, 1.0),
            voices,
            raw_left: vec![0.0; max_frames],
            raw_right: vec![0.0; max_frames],
            pitched_left: vec![0.0; max_frames],
            pitched_right: vec![0.0; max_frames],
            wave: vec![0.0; max_frames],
            ring_left: vec![0.0; max_frames],
            ring_right: vec![0.0; max_frames],
            add_wave_left: vec![0.0; max_frames],
            add_wave_right: vec![0.0; max_frames],
            add_sample_left: vec![0.0; max_frames],
            add_sample_right: vec![0.0; max_frames],
            add_left: vec![0.0; max_frames],
            add_right: vec![0.0; max_frames],
            sample_envelope: vec![0.0; max_frames],
            temporal_source_targets: Vec::new(),
            temporal_source_frames: Vec::new(),
            temporal_recipe: None,
            wave_target: PartialSet::default(),
            temporal_positions: [0.0; MAIN_VOICE_COUNT],
            temporal_speed: 1.0,
            original_add_wave: false,
            waveform: 0,
            blend: 0.0,
            root_note: 60.0,
            keytrack: 2,
            sample_pitch: 0.0,
            pitch_mode: 0,
            direction_mode: 0,
            depth: 0.5,
            wave_to_sample: 0.5,
            sample_to_wave: 0.0,
            retrigger: true,
            master: 1.0,
            time_stretch: 1.0,
            declick_samples,
        }
    }

    pub fn load_stereo(&mut self, stereo: Vec<f32>, source_rate: f32) -> bool {
        let Some(source) = ValidatedStereo::from_stereo(stereo, source_rate) else {
            return false;
        };
        self.load_validated(source);
        true
    }

    pub fn load_validated(&mut self, source: ValidatedStereo) {
        self.voices[0].player.load_validated(source);
        let (first, remaining) = self.voices.split_at_mut(1);
        for voice in remaining {
            voice.player.share_sample_from(&first[0].player);
        }
        self.temporal_source_targets.clear();
        self.temporal_source_frames.clear();
        self.temporal_recipe = None;
        self.panic();
    }

    /// Swap a control-prepared source at a block boundary and return the old
    /// shared PCM for destruction by the host control thread.
    pub fn publish_prepared(&mut self, source: &PreparedStereo) -> RetiredStereo {
        let old = self.voices[0].player.replace_prepared(source);
        let (first, remaining) = self.voices.split_at_mut(1);
        for voice in remaining {
            voice.player.share_sample_from(&first[0].player);
        }
        self.temporal_source_targets.clear();
        self.temporal_source_frames.clear();
        self.temporal_recipe = None;
        self.panic();
        old
    }

    pub fn clear_sample(&mut self) {
        self.voices[0].player.clear_sample();
        let (first, remaining) = self.voices.split_at_mut(1);
        for voice in remaining {
            voice.player.share_sample_from(&first[0].player);
        }
        self.temporal_source_targets.clear();
        self.temporal_source_frames.clear();
        self.temporal_recipe = None;
        self.panic();
    }

    /// A uniformly spaced, prepared source spectrum table. The control side
    /// builds every target; processing only selects and copies one per voice.
    pub fn load_temporal_source_targets(&mut self, targets: Vec<PartialSet>) -> bool {
        if targets.len() < 2
            || targets.len() > MAX_MAIN_TEMPORAL_TARGETS
            || targets.iter().any(|target| !target.validate())
        {
            return false;
        }
        self.temporal_source_targets = targets;
        self.temporal_source_frames.clear();
        self.temporal_recipe = None;
        self.temporal_positions.fill(0.0);
        true
    }

    /// Publish bounded raw source frames between callbacks. Only interpolation
    /// and recipe shaping run at the next voice block; extraction stays off-thread.
    pub fn load_temporal_source_frames(
        &mut self,
        frames: Vec<TemporalFrame>,
        recipe: MainTemporalRecipe,
    ) -> bool {
        if frames.len() < 2
            || frames.len() > MAX_TEMPORAL_FRAMES
            || !recipe.smooth.is_finite()
            || !(0.0..=1.0).contains(&recipe.smooth)
            || !recipe.contrast.is_finite()
            || !(0.0..=2.0).contains(&recipe.contrast)
            || !recipe.shape.stretch.is_finite()
            || !(0.0..=1.0).contains(&recipe.shape.stretch)
            || recipe.shape.tilt_mode > 2
            || !recipe.morph.position.is_finite()
            || !(0.0..=1.0).contains(&recipe.morph.position)
            || !recipe.morph.depth.is_finite()
            || !(0.0..=1.0).contains(&recipe.morph.depth)
            || recipe.morph.curve > 2
            || matches!(recipe.add_flavor, AddFlavor::Driven { waveform, pulse_width }
                if waveform > 7 || !pulse_width.is_finite()
                    || !(0.01..=0.99).contains(&pulse_width))
            || frames.iter().any(|frame| {
                !frame.position.is_finite()
                    || !(0.0..=1.0).contains(&frame.position)
                    || !frame.partials.validate()
            })
            || frames
                .windows(2)
                .any(|pair| pair[0].position >= pair[1].position)
        {
            return false;
        }
        self.temporal_source_frames = frames;
        self.temporal_recipe = Some(recipe);
        self.temporal_source_targets.clear();
        self.temporal_positions.fill(0.0);
        true
    }

    pub fn clear_temporal_source_targets(&mut self) {
        self.temporal_source_targets.clear();
        self.temporal_source_frames.clear();
        self.temporal_recipe = None;
    }

    pub fn set_temporal_speed(&mut self, speed: f32) -> bool {
        if !speed.is_finite() || !(0.0..=4.0).contains(&speed) {
            return false;
        }
        self.temporal_speed = speed;
        true
    }

    /// Target 0 is the authored wave recipe; target 1 is the analyzed source.
    /// Uploads happen between blocks and are validated before any voice changes.
    pub fn load_partials(&mut self, target: u32, partials: PartialSet) -> bool {
        if target > 1 || !partials.validate() {
            return false;
        }
        if target == 0 {
            self.wave_target = partials;
        }
        for voice in &mut self.voices {
            let bank = if target == 0 {
                &mut voice.wave_add
            } else {
                &mut voice.sample_add
            };
            bank.load_partials(partials);
        }
        if target == 1 {
            self.temporal_source_targets.clear();
            self.temporal_source_frames.clear();
            self.temporal_recipe = None;
        }
        true
    }

    /// Accepted values of the bank's public parameters, for host readback.
    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        let voice = &self.voices[0];
        Some(match id {
            0 => self.waveform as f32,
            1 => self.blend,
            2 => self.root_note,
            3 => self.keytrack as f32,
            4 => self.sample_pitch,
            5 => self.pitch_mode as f32,
            6 => self.direction_mode as f32,
            7 => self.depth,
            8 => self.wave_to_sample,
            9 => self.sample_to_wave,
            10 => f32::from(self.retrigger),
            11..=14 => return voice.envelope.target_parameter(id - 11),
            15 => self.master,
            16 => self.time_stretch,
            17..=18 => return voice.phrase.target_parameter(id - 17),
            19 => f32::from(self.original_add_wave),
            20 => return voice.player.target_parameter(8),
            _ => return None,
        })
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        match id {
            0 => {
                self.waveform = value.round().clamp(0.0, 4.0) as u32;
                for voice in &mut self.voices {
                    voice.oscillator.set_parameter(0, self.waveform as f32);
                    voice.wave_add_oscillator.set_waveform(self.waveform);
                }
            }
            1 => self.blend = value.clamp(-1.0, 1.0),
            2 => self.root_note = value.clamp(0.0, 127.0),
            3 => self.keytrack = value.round().clamp(0.0, 2.0) as u32,
            4 => self.sample_pitch = value.clamp(-24.0, 24.0),
            5 => self.pitch_mode = value.round().clamp(0.0, 2.0) as u32,
            6 if (0.0..=5.0).contains(&value) && value.fract() == 0.0 => {
                self.direction_mode = value as u32;
                for voice in &mut self.voices {
                    voice.motion.set_parameter(
                        0,
                        if value == 2.0 || value == 3.0 {
                            value
                        } else {
                            0.0
                        },
                    );
                    if value != 1.0 {
                        voice
                            .ring_sample_to_wave
                            .reset_to([120.0, 0.0, 0.0, 0.0, 0.0]);
                        voice
                            .ring_wave_to_sample
                            .reset_to([120.0, 0.0, 0.0, 0.0, 0.0]);
                    }
                }
            }
            7 => self.depth = value.clamp(0.0, 1.0),
            8 => self.wave_to_sample = value.clamp(0.0, 1.0),
            9 => self.sample_to_wave = value.clamp(0.0, 1.0),
            10 => self.retrigger = value >= 0.5,
            11..=14 => {
                for voice in &mut self.voices {
                    voice.envelope.set_parameter(id - 11, value);
                }
            }
            15 => self.master = value.clamp(0.0, 2.0),
            16 => self.time_stretch = value.clamp(0.25, 4.0),
            17..=18 => {
                for voice in &mut self.voices {
                    voice.phrase.set_parameter(id - 17, value);
                }
            }
            19 => self.original_add_wave = value >= 0.5,
            20 => {
                for voice in &mut self.voices {
                    voice.player.set_parameter(8, value.clamp(0.0, 0.5));
                }
            }
            _ => return false,
        }
        true
    }

    pub fn set_scale_quantizer_parameter(&mut self, id: u32, value: f32) -> bool {
        self.scale_quantizer.set_parameter(id, value)
    }

    pub fn scale_quantizer_status(&self, id: u32) -> f32 {
        self.scale_quantizer.status(id)
    }

    pub fn set_transpose_parameter(&mut self, id: u32, value: f32) -> bool {
        self.transpose.set_parameter(id, value)
    }

    pub fn transpose_status(&self, id: u32) -> f32 {
        self.transpose.status(id)
    }

    pub fn set_note_filter_parameter(&mut self, id: u32, value: f32) -> bool {
        self.note_filter.set_parameter(id, value)
    }

    pub fn note_filter_status(&self, id: u32) -> f32 {
        self.note_filter.status(id)
    }

    pub fn set_velocity_mapper_parameter(&mut self, id: u32, value: f32) -> bool {
        self.velocity_mapper.set_parameter(id, value)
    }

    pub fn velocity_mapper_status(&self, id: u32) -> f32 {
        self.velocity_mapper.status(id)
    }

    /// Parameter 5 connects the typed voice route; 0–4 are the original face.
    pub fn set_arpeggiator_parameter(&mut self, id: u32, value: f32) -> bool {
        if id == 5 {
            if value != 0.0 && value != 1.0 {
                return false;
            }
            let connected = value == 1.0;
            if connected != self.arp_connected {
                let held = if connected {
                    *self.allocator.slots()
                } else {
                    *self.arp_sources.slots()
                };
                self.panic();
                self.arp_connected = connected;
                if connected {
                    for slot in held.into_iter().filter(|slot| slot.active && slot.gate) {
                        let index = self.arp_sources.note_on(slot.note, 100);
                        self.arp_sources.set_target_amp(index, slot.target_amp);
                    }
                } else {
                    for slot in held.into_iter().filter(|slot| slot.active && slot.gate) {
                        let index = self.allocator.note_on(slot.note, 100);
                        self.allocator.set_target_amp(index, slot.target_amp);
                        self.prepare_voice(index, slot.note, slot.target_amp);
                    }
                }
            }
            true
        } else {
            self.arpeggiator.set_parameter(id, value)
        }
    }

    pub fn arpeggiator_status(&self, id: u32) -> f32 {
        if id == 11 {
            f32::from(self.arp_connected)
        } else {
            self.arpeggiator.status(id)
        }
    }

    fn routed_note(&self, source_note: u8) -> u8 {
        let scale_note = self.scale_quantizer.note(source_note);
        let transpose_input = if self.transpose.source() == 0 {
            source_note
        } else {
            scale_note
        };
        let transpose_note = self.transpose.note(transpose_input);
        let filter_note = match self.note_filter.source() {
            0 => source_note,
            1 => scale_note,
            _ => transpose_note,
        };
        let current_note = if self.note_filter.connected() {
            filter_note
        } else if self.transpose.connected() {
            transpose_note
        } else {
            scale_note
        };
        if self.velocity_mapper.connected() {
            match self.velocity_mapper.source() {
                0 => source_note,
                1 => scale_note,
                2 => transpose_note,
                3 => filter_note,
                _ => current_note,
            }
        } else {
            current_note
        }
    }

    pub fn event(&mut self, event: EventKind) {
        if matches!(event, EventKind::Panic) {
            self.panic();
            return;
        }
        let event = event.into_legacy_midi();
        if self.arp_connected {
            match event {
                EventKind::NoteOn {
                    note, velocity: 0, ..
                }
                | EventKind::NoteOff { note, .. } => {
                    self.arp_sources.note_off(note);
                    for index in 0..MAIN_VOICE_COUNT {
                        if self.arp_sources.slots()[index].active
                            && !self.arp_sources.slots()[index].gate
                        {
                            self.arp_sources
                                .report_envelope(index, EnvelopePhase::Idle, 0.0);
                        }
                    }
                }
                EventKind::NoteOn { note, velocity, .. } => {
                    self.arp_sources.note_on(note, velocity);
                }
                EventKind::AllNotesOff | EventKind::Panic => self.panic(),
                _ => {}
            }
            return;
        }
        match event {
            EventKind::NoteOn {
                note, velocity: 0, ..
            } => self.release(note),
            EventKind::NoteOn { note, velocity, .. } => {
                let index = self.allocator.note_on(note, velocity);
                let target_amp = self.allocator.slots()[index].target_amp;
                self.prepare_voice(index, note, target_amp);
            }
            EventKind::NoteOff { note, .. } => self.release(note),
            EventKind::AllNotesOff | EventKind::Panic => self.panic(),
            _ => {}
        }
    }

    fn prepare_voice(&mut self, index: usize, note: u8, target_amp: f32) {
        self.temporal_positions[index] = 0.0;
        let raw_target = self
            .temporal_recipe
            .filter(|_| !self.temporal_source_frames.is_empty() && self.direction_mode >= 4)
            .map(|recipe| {
                prepare_raw_temporal_target(
                    &self.temporal_source_frames,
                    recipe,
                    &self.wave_target,
                    0.0,
                    self.direction_mode,
                )
            });
        let pitched_note = if self.arp_connected {
            note
        } else {
            self.routed_note(note)
        };
        let frequency = (440.0_f64 * 2.0_f64.powf((pitched_note as f64 - 69.0) / 12.0)) as f32;
        let declick_samples = self.declick_samples;
        let voice = &mut self.voices[index];
        // If this slot was still sounding (or mid-declick from a prior steal),
        // bridge its combined residual output into the new voice with a short
        // linear de-click tail instead of hard-stepping to 0.
        let residual_gain = if voice.declick_remaining > 0 {
            voice.declick_remaining as f32 / declick_samples.max(1) as f32
        } else {
            0.0
        };
        let prev_l = voice.last_left + voice.declick_left * residual_gain;
        let prev_r = voice.last_right + voice.declick_right * residual_gain;
        if prev_l != 0.0 || prev_r != 0.0 {
            voice.declick_left = prev_l;
            voice.declick_right = prev_r;
            voice.declick_remaining = declick_samples;
        }
        voice.last_left = 0.0;
        voice.last_right = 0.0;
        voice.mapped_gain = 1.0;
        voice.envelope.reset();
        voice.wave_add.reset();
        voice.wave_add_oscillator.reset_phase();
        if let Some(first) = raw_target {
            voice.sample_add.load_partials(first);
        } else if let Some(first) = self.temporal_source_targets.first() {
            voice.sample_add.load_partials(*first);
        }
        voice.sample_add.reset();
        voice.follower.reset();
        voice.envelope.set_gate(true);
        voice.vocoder.reset();
        voice
            .ring_sample_to_wave
            .reset_to([120.0, 0.0, 0.0, 0.0, 0.0]);
        voice
            .ring_wave_to_sample
            .reset_to([120.0, 0.0, 0.0, 0.0, 0.0]);
        voice.motion.set_parameter(1, frequency);
        voice.motion.set_parameter(8, 1.0);
        voice.oscillator.set_parameter(2, target_amp);
        voice.player.set_parameter(7, 1.0);
    }

    fn release(&mut self, note: u8) {
        self.allocator.note_off(note);
        for (slot, voice) in self.allocator.slots().iter().zip(&mut self.voices) {
            if slot.active && slot.note == note && !slot.gate {
                voice.envelope.set_gate(false);
                voice.motion.set_parameter(8, 0.0);
            }
        }
    }

    fn panic(&mut self) {
        self.allocator.panic();
        self.arp_sources.panic();
        self.arpeggiator.reset();
        for voice in &mut self.voices {
            voice.envelope.reset();
            voice.wave_add.reset();
            voice.wave_add_oscillator.reset_phase();
            voice.sample_add.reset();
            voice.follower.reset();
            voice.player.set_parameter(6, 0.0);
            voice.oscillator.set_parameter(2, 0.0);
            voice.motion.set_parameter(8, 0.0);
            voice.vocoder.reset();
            voice
                .ring_sample_to_wave
                .reset_to([120.0, 0.0, 0.0, 0.0, 0.0]);
            voice
                .ring_wave_to_sample
                .reset_to([120.0, 0.0, 0.0, 0.0, 0.0]);
            voice.last_left = 0.0;
            voice.last_right = 0.0;
            voice.declick_left = 0.0;
            voice.declick_right = 0.0;
            voice.declick_remaining = 0;
        }
    }

    /// Discard active voice state while keeping sample assets, spectral targets,
    /// temporal recipes, and the bank's current sound controls prepared.
    pub fn reset_processing(&mut self) {
        self.panic();
        self.sample_clock = 0;
        self.temporal_positions.fill(0.0);
        for voice in &mut self.voices {
            voice.mapped_gain = 1.0;
            voice.player.reset();
            voice.oscillator.set_parameter(1, 261.62555);
            voice.oscillator.reset();
            voice.wave_add.set_parameter(0, 220.0);
            voice.wave_add.set_parameter(1, SINE_DEFAULTS[1]);
            voice.wave_add.reset();
            voice.sample_add.set_parameter(0, SINE_DEFAULTS[0]);
            voice.sample_add.set_parameter(1, SINE_DEFAULTS[1]);
            voice.sample_add.reset();
            voice.motion.reset();
            voice.phrase.reset();
        }
    }

    pub fn meter(&self, band: usize) -> Option<f32> {
        match band {
            0 => Some(if self.arp_connected {
                (0..MAIN_VOICE_COUNT)
                    .filter(|&index| self.arpeggiator.output(index).active)
                    .count() as f32
            } else {
                self.allocator
                    .slots()
                    .iter()
                    .filter(|slot| slot.active)
                    .count() as f32
            }),
            1..=MAIN_VOICE_COUNT => {
                let active = if self.arp_connected {
                    self.arpeggiator.output(band - 1).active
                } else {
                    self.allocator.slots()[band - 1].active
                };
                Some(if active {
                    self.voices[band - 1].player.meter(0).unwrap_or(0.0)
                } else {
                    -1.0
                })
            }
            _ => None,
        }
    }

    pub fn sample_frames(&self) -> usize {
        self.voices[0].player.sample_frames()
    }

    pub fn sample_peak(&self, start: usize, end: usize) -> f32 {
        self.voices[0].player.sample_peak(start, end)
    }

    pub fn copy_sample_interleaved(&self, start_frame: usize, destination: &mut [f32]) -> usize {
        self.voices[0]
            .player
            .copy_stereo_interleaved(start_frame, destination)
    }

    fn route_voice(&mut self, index: usize, source_voice: MainVoiceSlot) -> MainVoiceSlot {
        let scale_voice = self.scale_quantizer.voice(index, source_voice);
        let transpose_input = if self.transpose.source() == 0 {
            source_voice
        } else {
            scale_voice
        };
        let transpose_voice = self.transpose.voice(index, transpose_input);
        let default_voice = if self.transpose.connected() {
            transpose_voice
        } else {
            scale_voice
        };
        let note_filter_input = match self.note_filter.source() {
            0 => source_voice,
            1 => scale_voice,
            _ => transpose_voice,
        };
        let filtered_voice = self.note_filter.voice(index, note_filter_input);
        let default_or_filtered = if self.note_filter.connected() {
            filtered_voice
        } else {
            default_voice
        };
        let mapper_input = match self.velocity_mapper.source() {
            0 => source_voice,
            1 => scale_voice,
            2 => transpose_voice,
            3 => filtered_voice,
            _ => default_or_filtered,
        };
        let mapped_voice = self.velocity_mapper.voice(index, mapper_input);
        if self.velocity_mapper.connected() {
            mapped_voice
        } else {
            default_or_filtered
        }
    }

    fn refresh_arp_inputs(&mut self) {
        let mut routed = [MainVoiceSlot::default(); MAIN_VOICE_COUNT];
        for (index, slot) in routed.iter_mut().enumerate() {
            *slot = self.route_voice(index, self.arp_sources.slots()[index]);
        }
        let changes = self.arpeggiator.update_inputs(routed, self.sample_clock);
        self.apply_arp_changes(changes);
    }

    fn apply_arp_changes(&mut self, changes: ArpChanges) {
        for index in 0..MAIN_VOICE_COUNT {
            let bit = 1 << index;
            if changes.released & bit != 0 {
                self.voices[index].envelope.set_gate(false);
                self.voices[index].motion.set_parameter(8, 0.0);
            }
            if changes.started & bit != 0 {
                let slot = self.arpeggiator.output(index);
                self.prepare_voice(index, slot.note, slot.target_amp);
            }
        }
    }

    pub fn process_planar(&mut self, output: [&mut [f32]; 2]) {
        let [left, right] = output;
        let frames = left.len();
        debug_assert_eq!(frames, right.len());
        debug_assert!(frames <= self.raw_left.len());
        left.fill(0.0);
        right.fill(0.0);
        self.scale_quantizer.begin_block();
        self.transpose.begin_block();
        self.note_filter.begin_block();
        self.velocity_mapper.begin_block();
        if self.arp_connected {
            self.refresh_arp_inputs();
            let mut offset = 0;
            while offset < frames {
                let now = self.sample_clock + offset as u64;
                if self
                    .arpeggiator
                    .next_deadline()
                    .is_some_and(|deadline| deadline <= now)
                {
                    let changes = self.arpeggiator.fire_due(now);
                    self.apply_arp_changes(changes);
                    continue;
                }
                let end = self.arpeggiator.next_deadline().map_or(frames, |deadline| {
                    (deadline.saturating_sub(self.sample_clock) as usize).min(frames)
                });
                self.process_segment([&mut left[offset..end], &mut right[offset..end]]);
                offset = end;
            }
        } else {
            self.process_segment([left, right]);
        }
        self.sample_clock = self.sample_clock.saturating_add(frames as u64);
    }

    fn process_segment(&mut self, output: [&mut [f32]; 2]) {
        let [left, right] = output;
        let frames = left.len();
        let t = (self.blend + 1.0) * 0.5;
        let wave_gain = (std::f32::consts::FRAC_PI_2 * t).cos();
        let sample_gain = (std::f32::consts::FRAC_PI_2 * t).sin();
        for index in 0..MAIN_VOICE_COUNT {
            let source_voice = if self.arp_connected {
                self.arpeggiator.output(index)
            } else {
                self.allocator.slots()[index]
            };
            if !source_voice.active {
                let voice = &mut self.voices[index];
                voice.last_left = 0.0;
                voice.last_right = 0.0;
                continue;
            }
            let slot = if self.arp_connected {
                source_voice
            } else {
                self.route_voice(index, source_voice)
            };
            let target_mapped_gain = if self.velocity_mapper.connected() && !self.arp_connected {
                slot.target_amp / source_voice.target_amp.max(0.0001)
            } else {
                1.0
            };
            let voice = &mut self.voices[index];
            voice.envelope.set_gate(slot.gate);
            voice
                .motion
                .set_parameter(8, if slot.gate { 1.0 } else { 0.0 });
            let note_frequency =
                (440.0_f64 * 2.0_f64.powf((slot.note as f64 - 69.0) / 12.0)) as f32;
            voice.motion.set_parameter(1, note_frequency);
            let pitch = route_main_pitch(
                note_frequency,
                self.root_note,
                self.keytrack,
                self.sample_pitch,
                self.pitch_mode,
            );
            for (id, value) in [
                (3, self.depth),
                (4, self.wave_to_sample),
                (5, self.sample_to_wave),
                (6, f32::from(self.retrigger)),
                (7, self.blend),
            ] {
                voice.motion.set_parameter(id, value);
            }
            let position = voice.player.legacy_normalized_position();
            if self.direction_mode >= 4
                && (!self.temporal_source_targets.is_empty()
                    || !self.temporal_source_frames.is_empty())
            {
                if self.temporal_speed > 0.001 {
                    self.temporal_positions[index] = (position * self.temporal_speed).fract();
                }
                if let Some(recipe) = self
                    .temporal_recipe
                    .filter(|_| !self.temporal_source_frames.is_empty())
                {
                    let target = prepare_raw_temporal_target(
                        &self.temporal_source_frames,
                        recipe,
                        &self.wave_target,
                        self.temporal_positions[index],
                        self.direction_mode,
                    );
                    voice.sample_add.load_partials(target);
                } else {
                    let target_index = (self.temporal_positions[index]
                        * (self.temporal_source_targets.len() - 1) as f32)
                        .round() as usize;
                    voice
                        .sample_add
                        .load_partials(self.temporal_source_targets[target_index]);
                }
            }
            let directional = voice
                .motion
                .tick_with_speed(frames, position, pitch.sample_speed);
            let wave_frequency = pitch.wave_after_modulation(
                directional.map_or(note_frequency, |update| update.oscillator_frequency),
                note_frequency,
                self.keytrack,
            );
            voice.oscillator.set_parameter(1, wave_frequency);
            voice
                .oscillator
                .set_parameter(3, f32::from(directional.is_some_and(|u| u.sync_enabled)));
            voice.player.set_parameter(
                0,
                directional.map_or(pitch.sample_speed, |u| u.sample_speed),
            );
            if let Some(update) = directional {
                if update.sample_retrigger {
                    voice.player.set_parameter(7, 1.0);
                }
                if update.sample_play {
                    voice.player.set_parameter(6, 1.0);
                }
            }
            voice.vocoder.set_parameter(0, pitch.vocoder_mode as f32);
            voice.vocoder.set_parameter(1, pitch.vocoder_semitones);
            voice.vocoder.set_parameter(2, self.time_stretch);
            voice.vocoder.set_parameter(3, pitch.vocoder_mix);
            for frame in 0..frames {
                let sample = voice.player.process_sample();
                // SampleRegion owns the historical equal-power center pan.
                self.raw_left[frame] = sample[0];
                self.raw_right[frame] = sample[1];
                if self.direction_mode >= 4 {
                    self.sample_envelope[frame] = manifold_node::dsp_math::flush_denormal(
                        voice.follower.process_sample(sample),
                    );
                }
            }
            voice.vocoder.process_planar(
                [&self.raw_left[..frames], &self.raw_right[..frames]],
                [
                    &mut self.pitched_left[..frames],
                    &mut self.pitched_right[..frames],
                ],
            );
            let amp = source_voice.target_amp;
            for frame in 0..frames {
                self.wave[frame] = voice.oscillator.process_sample(Some(self.raw_left[frame]));
                self.pitched_left[frame] *= 2.0 * amp;
                self.pitched_right[frame] *= 2.0 * amp;
            }
            if self.direction_mode == 1 {
                let root_frequency =
                    440.0_f64 * 2.0_f64.powf((self.root_note as f64 - 69.0) / 12.0);
                let sample_frequency =
                    (root_frequency * pitch.desired_sample_ratio as f64).clamp(20.0, 8000.0) as f32;
                for (ring, frequency, spread) in [
                    (
                        &mut voice.ring_sample_to_wave,
                        wave_frequency,
                        self.wave_to_sample,
                    ),
                    (
                        &mut voice.ring_wave_to_sample,
                        sample_frequency,
                        self.sample_to_wave,
                    ),
                ] {
                    ring.set_parameter(0, frequency);
                    ring.set_parameter(1, self.depth);
                    ring.set_parameter(2, 1.0);
                    ring.set_parameter(3, spread * 180.0);
                    ring.set_parameter(4, 1.0);
                }
                voice.ring_sample_to_wave.process_planar(
                    [&self.wave[..frames], &self.wave[..frames]],
                    Some([&self.pitched_left[..frames], &self.pitched_right[..frames]]),
                    [&mut self.raw_left[..frames], &mut self.raw_right[..frames]],
                );
                voice.ring_wave_to_sample.process_planar(
                    [&self.pitched_left[..frames], &self.pitched_right[..frames]],
                    Some([&self.wave[..frames], &self.wave[..frames]]),
                    [
                        &mut self.ring_left[..frames],
                        &mut self.ring_right[..frames],
                    ],
                );
            }
            if self.direction_mode >= 4 {
                let root_frequency =
                    440.0_f64 * 2.0_f64.powf((self.root_note as f64 - 69.0) / 12.0);
                let sample_frequency =
                    (root_frequency * pitch.desired_sample_ratio as f64).clamp(20.0, 8000.0) as f32;
                let morph_frequency = wave_frequency + (sample_frequency - wave_frequency) * t;
                if self.direction_mode == 4 {
                    if self.original_add_wave {
                        voice.wave_add_oscillator.set_frequency(wave_frequency);
                        voice.wave_add_oscillator.set_amplitude(amp * 2.0);
                        for frame in 0..frames {
                            let sample = voice.wave_add_oscillator.process_sample();
                            self.add_wave_left[frame] = sample;
                            self.add_wave_right[frame] = sample;
                        }
                    } else {
                        voice.wave_add.set_parameter(0, wave_frequency);
                        voice.wave_add.set_parameter(1, amp * 2.0);
                        voice.wave_add.process_planar(
                            None,
                            [
                                &mut self.add_wave_left[..frames],
                                &mut self.add_wave_right[..frames],
                            ],
                        );
                    }
                }
                voice.sample_add.set_parameter(
                    0,
                    if self.direction_mode == 5 {
                        morph_frequency
                    } else {
                        sample_frequency
                    },
                );
                voice.sample_add.set_parameter(1, amp * 2.0);
                voice.sample_add.process_planar(
                    None,
                    [
                        &mut self.add_sample_left[..frames],
                        &mut self.add_sample_right[..frames],
                    ],
                );
                for frame in 0..frames {
                    if self.direction_mode == 5 {
                        self.add_left[frame] = self.add_sample_left[frame];
                        self.add_right[frame] = self.add_sample_right[frame];
                    } else {
                        self.add_left[frame] = self.add_wave_left[frame] * wave_gain
                            + self.add_sample_left[frame] * sample_gain;
                        self.add_right[frame] = self.add_wave_right[frame] * wave_gain
                            + self.add_sample_right[frame] * sample_gain;
                    }
                }
                voice.phrase.process_planar(
                    [&self.add_left[..frames], &self.add_right[..frames]],
                    &self.sample_envelope[..frames],
                    [
                        &mut self.add_wave_left[..frames],
                        &mut self.add_wave_right[..frames],
                    ],
                );
            }
            for frame in 0..frames {
                let envelope = voice.envelope.process_sample();
                voice.mapped_gain +=
                    (target_mapped_gain - voice.mapped_gain) * self.velocity_gain_smoothing;
                let scaling = envelope
                    * self.master
                    * 0.5
                    * voice.mapped_gain
                    * if slot.active { 1.0 } else { 0.0 };
                let (voice_left, voice_right) = if self.direction_mode == 1 {
                    (
                        (self.raw_left[frame] * wave_gain + self.ring_left[frame] * sample_gain)
                            * scaling,
                        (self.raw_right[frame] * wave_gain + self.ring_right[frame] * sample_gain)
                            * scaling,
                    )
                } else {
                    let base_gain = if self.direction_mode >= 4 {
                        1.0 - self.depth
                    } else {
                        1.0
                    };
                    let add_left = if self.direction_mode >= 4 {
                        self.add_wave_left[frame] * self.depth
                    } else {
                        0.0
                    };
                    let add_right = if self.direction_mode >= 4 {
                        self.add_wave_right[frame] * self.depth
                    } else {
                        0.0
                    };
                    (
                        ((self.wave[frame] * wave_gain + self.pitched_left[frame] * sample_gain)
                            * base_gain
                            + add_left)
                            * scaling,
                        ((self.wave[frame] * wave_gain + self.pitched_right[frame] * sample_gain)
                            * base_gain
                            + add_right)
                            * scaling,
                    )
                };
                let voice_left = manifold_node::dsp_math::flush_denormal(voice_left);
                let voice_right = manifold_node::dsp_math::flush_denormal(voice_right);
                left[frame] += voice_left;
                right[frame] += voice_right;
                voice.last_left = voice_left;
                voice.last_right = voice_right;
            }
            voice.mapped_gain = manifold_node::dsp_math::flush_denormal(voice.mapped_gain);
            let phase = if voice.envelope.is_idle() {
                EnvelopePhase::Idle
            } else if voice.envelope.is_releasing() {
                EnvelopePhase::Release
            } else {
                EnvelopePhase::Sustain
            };
            if self.arp_connected {
                self.arpeggiator
                    .report_envelope(index, phase, voice.envelope.level());
            } else {
                self.allocator
                    .report_envelope(index, phase, voice.envelope.level());
            }
            let active = if self.arp_connected {
                self.arpeggiator.output(index).active
            } else {
                self.allocator.slots()[index].active
            };
            if !active {
                voice.player.set_parameter(6, 0.0);
                // An idle voice will be re-prepared on its next note-on, so clear
                // its decaying IIR/envelope states now (safe at a block boundary).
                voice.follower.reset();
                voice.wave_add.reset();
                voice.sample_add.reset();
            }
        }
        // Continue any voice-steal de-click tails across this block, independent
        // of whether the stolen slot is producing new audio yet.
        let declick_samples = self.declick_samples.max(1) as f32;
        for voice in &mut self.voices {
            let remaining_frames = frames.min(voice.declick_remaining);
            for frame in 0..remaining_frames {
                let gain = voice.declick_remaining as f32 / declick_samples;
                left[frame] += voice.declick_left * gain;
                right[frame] += voice.declick_right * gain;
                voice.declick_remaining -= 1;
            }
        }
        for frame in 0..frames {
            left[frame] = manifold_node::dsp_math::flush_denormal(left[frame]);
            right[frame] = manifold_node::dsp_math::flush_denormal(right[frame]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn main_arp_renders_sample_timed_chord_at_two_host_block_sizes() {
        fn render(block: usize) -> Vec<f32> {
            let mut bank = MainVoiceBank::new(8_000.0, block, 9);
            assert!(bank.set_parameter(0, 0.0));
            assert!(bank.set_parameter(1, -1.0));
            assert!(bank.set_arpeggiator_parameter(0, 20.0));
            assert!(bank.set_arpeggiator_parameter(3, 0.5));
            assert!(bank.set_arpeggiator_parameter(5, 1.0));
            for note in [64, 60] {
                bank.event(EventKind::NoteOn {
                    channel: 0,
                    note,
                    velocity: 100,
                });
            }
            let mut out = Vec::new();
            for _ in 0..(1600 / block) {
                let mut left = vec![0.0; block];
                let mut right = vec![0.0; block];
                bank.process_planar([&mut left, &mut right]);
                out.extend(left);
            }
            assert_eq!(bank.arpeggiator_status(0), 2.0);
            assert_eq!(bank.arpeggiator_status(1), 64.0);
            bank.event(EventKind::NoteOff {
                channel: 0,
                note: 60,
            });
            bank.event(EventKind::NoteOff {
                channel: 0,
                note: 64,
            });
            let mut left = vec![0.0; block];
            let mut right = vec![0.0; block];
            bank.process_planar([&mut left, &mut right]);
            assert_eq!(bank.arpeggiator_status(0), 0.0);
            assert_eq!(bank.arpeggiator_status(2), 0.0);
            out
        }
        let small = render(32);
        let large = render(128);
        assert!(small[..240].iter().all(|sample| *sample == 0.0));
        assert!(small[250..400].iter().any(|sample| sample.abs() > 0.01));
        let deviation = small
            .iter()
            .zip(&large)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0_f32, f32::max);
        assert!(
            deviation < 1e-5,
            "Main arp changed with host block size: {deviation}"
        );
    }

    #[test]
    fn main_arp_route_changes_preserve_held_source_and_clear_old_output_lanes() {
        let mut bank = MainVoiceBank::new(8_000.0, 128, 9);
        bank.set_parameter(1, -1.0);
        bank.event(EventKind::NoteOn {
            channel: 0,
            note: 60,
            velocity: 100,
        });
        assert!(bank.set_arpeggiator_parameter(5, 1.0));
        assert!(bank.allocator.slots().iter().all(|slot| !slot.active));
        assert_eq!(
            bank.arp_sources
                .slots()
                .iter()
                .filter(|slot| slot.gate)
                .count(),
            1
        );
        let mut left = [0.0; 128];
        let mut right = [0.0; 128];
        for _ in 0..4 {
            bank.process_planar([&mut left, &mut right]);
        }
        assert_eq!(bank.arpeggiator_status(0), 1.0);
        assert!(bank.set_arpeggiator_parameter(5, 0.0));
        assert_eq!(bank.arpeggiator_status(2), 0.0);
        assert_eq!(
            bank.allocator
                .slots()
                .iter()
                .filter(|slot| slot.gate)
                .count(),
            1
        );
        bank.event(EventKind::NoteOff {
            channel: 0,
            note: 60,
        });
        assert!(bank.allocator.slots().iter().all(|slot| !slot.gate));
    }

    #[test]
    fn velocity_mapper_changes_held_audio_and_preserves_source_note_release() {
        let mut bank = MainVoiceBank::new(8_000.0, 128, 9);
        assert!(bank.set_parameter(0, 0.0)); // sine
        assert!(bank.set_parameter(1, -1.0)); // Wave only
        assert!(bank.set_parameter(11, 0.005));
        assert!(bank.set_parameter(14, 0.02));
        bank.event(EventKind::NoteOn {
            channel: 0,
            note: 61,
            velocity: 100,
        });
        let mut left = [0.0; 128];
        let mut right = [0.0; 128];
        for _ in 0..20 {
            bank.process_planar([&mut left, &mut right]);
        }
        let baseline: f32 = left.iter().map(|value| value.abs()).sum();
        assert!(baseline > 0.1);
        assert!(bank.set_velocity_mapper_parameter(1, 2.0)); // Hard
        assert!(bank.set_velocity_mapper_parameter(4, 1.0)); // current route
        for _ in 0..20 {
            bank.process_planar([&mut left, &mut right]);
        }
        let mapped: f32 = left.iter().map(|value| value.abs()).sum();
        assert!(
            mapped < baseline * 0.55,
            "Hard curve must audibly reduce held velocity: {baseline} → {mapped}"
        );
        let source_amp = bank.allocator.slots()[0].target_amp;
        assert!((bank.velocity_mapper_status(1) - source_amp).abs() < 1e-6);
        assert!((bank.velocity_mapper_status(2) - source_amp * source_amp).abs() < 1e-6);
        assert!(bank.set_velocity_mapper_parameter(2, 0.2));
        for _ in 0..20 {
            bank.process_planar([&mut left, &mut right]);
        }
        let lifted: f32 = left.iter().map(|value| value.abs()).sum();
        assert!(
            lifted > mapped * 2.0,
            "Offset must reopen held amplitude: {mapped} → {lifted}"
        );
        bank.event(EventKind::NoteOff {
            channel: 0,
            note: 61,
        });
        assert!(!bank.allocator.slots()[0].gate);
        for _ in 0..8 {
            bank.process_planar([&mut left, &mut right]);
        }
        assert_eq!(bank.velocity_mapper_status(0), 0.0);
    }

    #[test]
    fn velocity_mapper_current_source_preserves_filter_gate_and_raw_source_can_bypass_it() {
        let mut bank = MainVoiceBank::new(8_000.0, 128, 9);
        assert!(bank.set_parameter(0, 0.0));
        assert!(bank.set_parameter(1, -1.0));
        for (id, value) in [(0, 60.0), (1, 60.0), (4, 1.0)] {
            assert!(bank.set_note_filter_parameter(id, value));
        }
        assert!(bank.set_velocity_mapper_parameter(4, 1.0));
        bank.event(EventKind::NoteOn {
            channel: 0,
            note: 61,
            velocity: 100,
        });
        let mut left = [0.0; 128];
        let mut right = [0.0; 128];
        bank.process_planar([&mut left, &mut right]);
        assert!(left.iter().all(|sample| *sample == 0.0));
        assert!(bank.set_velocity_mapper_parameter(3, 0.0)); // raw voice
        for _ in 0..8 {
            bank.process_planar([&mut left, &mut right]);
        }
        assert!(left.iter().any(|sample| sample.abs() > 0.001));
        assert!(bank.set_velocity_mapper_parameter(3, 3.0)); // Note Filter voice
        bank.process_planar([&mut left, &mut right]);
        assert!(left.iter().all(|sample| *sample == 0.0));
    }

    #[test]
    fn note_filter_mutes_held_voice_reopens_on_range_change_and_releases_source_note() {
        let mut bank = MainVoiceBank::new(8_000.0, 128, 9);
        assert!(bank.set_parameter(0, 0.0));
        assert!(bank.set_parameter(1, -1.0));
        assert!(bank.set_parameter(11, 0.005));
        assert!(bank.set_parameter(14, 0.02));
        for (id, value) in [(0, 60.0), (1, 60.0), (4, 1.0)] {
            assert!(bank.set_note_filter_parameter(id, value));
        }
        bank.event(EventKind::NoteOn {
            channel: 0,
            note: 61,
            velocity: 100,
        });
        let mut left = [0.0; 128];
        let mut right = [0.0; 128];
        for _ in 0..4 {
            bank.process_planar([&mut left, &mut right]);
        }
        assert!(left.iter().all(|sample| *sample == 0.0));
        assert_eq!(
            (bank.note_filter_status(1), bank.note_filter_status(2)),
            (61.0, 0.0)
        );
        assert!(bank.allocator.slots()[0].active && bank.allocator.slots()[0].gate);
        assert!(bank.set_note_filter_parameter(1, 61.0));
        for _ in 0..8 {
            bank.process_planar([&mut left, &mut right]);
        }
        assert!(left.iter().any(|sample| sample.abs() > 0.001));
        assert_eq!(bank.note_filter_status(2), 1.0);
        assert!(bank.set_note_filter_parameter(2, 1.0));
        bank.process_planar([&mut left, &mut right]);
        assert!(left.iter().all(|sample| *sample == 0.0));
        assert!(bank.allocator.slots()[0].active && bank.allocator.slots()[0].gate);
        assert!(bank.set_note_filter_parameter(2, 0.0));
        for _ in 0..8 {
            bank.process_planar([&mut left, &mut right]);
        }
        assert!(left.iter().any(|sample| sample.abs() > 0.001));
        bank.event(EventKind::NoteOff {
            channel: 0,
            note: 61,
        });
        assert!(!bank.allocator.slots()[0].gate);
        for _ in 0..8 {
            bank.process_planar([&mut left, &mut right]);
        }
        assert!(!bank.allocator.slots()[0].active);
        assert_eq!(bank.note_filter_status(0), 0.0);
    }

    #[test]
    fn note_filter_reads_raw_scale_or_transpose_voice_note() {
        let mut bank = MainVoiceBank::new(8_000.0, 128, 9);
        assert!(bank.set_scale_quantizer_parameter(3, 1.0));
        assert!(bank.set_transpose_parameter(0, 7.0));
        for (id, value) in [(0, 67.0), (1, 67.0), (4, 1.0)] {
            assert!(bank.set_note_filter_parameter(id, value));
        }
        bank.event(EventKind::NoteOn {
            channel: 0,
            note: 61,
            velocity: 100,
        });
        let mut left = [0.0; 128];
        let mut right = [0.0; 128];
        assert!(bank.set_note_filter_parameter(3, 2.0));
        bank.process_planar([&mut left, &mut right]);
        assert_eq!(
            (bank.note_filter_status(1), bank.note_filter_status(2)),
            (67.0, 1.0)
        );
        assert!(bank.set_note_filter_parameter(3, 1.0));
        bank.process_planar([&mut left, &mut right]);
        assert_eq!(
            (bank.note_filter_status(1), bank.note_filter_status(2)),
            (60.0, 0.0)
        );
        assert!(bank.set_note_filter_parameter(3, 0.0));
        bank.process_planar([&mut left, &mut right]);
        assert_eq!(
            (bank.note_filter_status(1), bank.note_filter_status(2)),
            (61.0, 0.0)
        );
        bank.event(EventKind::NoteOff {
            channel: 0,
            note: 61,
        });
        assert!(!bank.allocator.slots()[0].gate);
    }

    #[test]
    fn transpose_selects_raw_or_scale_voice_and_retains_source_release() {
        let mut bank = MainVoiceBank::new(8_000.0, 128, 9);
        assert!(bank.set_scale_quantizer_parameter(3, 1.0));
        assert!(bank.set_transpose_parameter(0, 7.0));
        assert!(bank.set_transpose_parameter(2, 1.0));
        bank.event(EventKind::NoteOn {
            channel: 0,
            note: 61,
            velocity: 100,
        });
        let mut left = [0.0; 128];
        let mut right = [0.0; 128];
        bank.process_planar([&mut left, &mut right]);
        assert_eq!(bank.scale_quantizer_status(2), 60.0);
        assert_eq!(bank.transpose_status(1), 60.0);
        assert_eq!(bank.transpose_status(2), 67.0);
        assert_eq!(bank.allocator.slots()[0].note, 61);
        assert!(bank.set_transpose_parameter(1, 0.0)); // raw voice as input
        bank.process_planar([&mut left, &mut right]);
        assert_eq!(bank.transpose_status(1), 61.0);
        assert_eq!(bank.transpose_status(2), 68.0);
        assert!(bank.set_transpose_parameter(0, -24.0));
        bank.process_planar([&mut left, &mut right]);
        assert_eq!(bank.transpose_status(2), 37.0);
        bank.event(EventKind::NoteOff {
            channel: 0,
            note: 61,
        });
        assert!(!bank.allocator.slots()[0].gate);
        bank.event(EventKind::AllNotesOff);
        bank.process_planar([&mut left, &mut right]);
        assert_eq!(bank.transpose_status(0), 0.0);
    }

    #[test]
    fn scale_quantizer_retones_held_voices_and_releases_by_source_note() {
        let mut bank = MainVoiceBank::new(8_000.0, 128, 9);
        assert!(bank.set_scale_quantizer_parameter(3, 1.0));
        for note in [61, 63] {
            bank.event(EventKind::NoteOn {
                channel: 0,
                note,
                velocity: 100,
            });
        }
        let mut left = [0.0; 128];
        let mut right = [0.0; 128];
        bank.process_planar([&mut left, &mut right]);
        assert_eq!(bank.scale_quantizer_status(0), 2.0);
        assert_eq!(
            [
                bank.scale_quantizer_status(2),
                bank.scale_quantizer_status(4)
            ],
            [60.0, 62.0]
        );
        assert_eq!(
            [
                bank.allocator.slots()[0].note,
                bank.allocator.slots()[1].note
            ],
            [61, 63]
        );
        assert!(bank.set_scale_quantizer_parameter(2, 2.0));
        bank.process_planar([&mut left, &mut right]);
        assert_eq!(
            [
                bank.scale_quantizer_status(2),
                bank.scale_quantizer_status(4)
            ],
            [62.0, 64.0]
        );
        bank.event(EventKind::NoteOff {
            channel: 0,
            note: 61,
        });
        assert!(!bank.allocator.slots()[0].gate);
        assert!(bank.allocator.slots()[1].gate);
        bank.process_planar([&mut left, &mut right]);
        assert_eq!(bank.scale_quantizer_status(0), 2.0); // released voice still has an envelope
        bank.event(EventKind::AllNotesOff);
        bank.process_planar([&mut left, &mut right]);
        assert_eq!(bank.scale_quantizer_status(0), 0.0);
    }

    #[test]
    fn reset_silences_held_main_voice_and_retains_wave_controls() {
        let mut bank = MainVoiceBank::new(8_000.0, 128, 9);
        assert!(bank.set_parameter(0, 1.0));
        assert!(bank.set_parameter(1, -1.0));
        let note = EventKind::NoteOn {
            channel: 0,
            note: 60,
            velocity: 100,
        };
        bank.event(note);
        let mut left = [0.0; 128];
        let mut right = [0.0; 128];
        for _ in 0..8 {
            bank.process_planar([&mut left, &mut right]);
        }
        assert!(left.iter().any(|sample| sample.abs() > 0.0));
        bank.reset_processing();
        assert_eq!(bank.meter(0), Some(0.0));
        bank.process_planar([&mut left, &mut right]);
        assert_eq!(left, [0.0; 128]);
        assert_eq!(right, [0.0; 128]);
        let mut fresh = MainVoiceBank::new(8_000.0, 128, 9);
        assert!(fresh.set_parameter(0, 1.0));
        assert!(fresh.set_parameter(1, -1.0));
        bank.event(note);
        fresh.event(note);
        let mut expected_left = [0.0; 128];
        let mut expected_right = [0.0; 128];
        bank.process_planar([&mut left, &mut right]);
        fresh.process_planar([&mut expected_left, &mut expected_right]);
        assert_eq!(left, expected_left);
        assert_eq!(right, expected_right);
    }
    use manifold_pack_spectral::sine_bank::Partial;

    fn target(harmonics: &[(f32, f32)]) -> PartialSet {
        let mut set = PartialSet {
            fundamental: 1.0,
            count: harmonics.len(),
            ..PartialSet::default()
        };
        for (index, &(frequency, amplitude)) in harmonics.iter().enumerate() {
            set.partials[index] = Partial {
                frequency,
                amplitude,
                phase: 0.0,
                decay_rate: 0.0,
            };
        }
        set
    }

    #[test]
    fn sample_player_center_pan_precedes_the_voice_branches() {
        let mut bank = MainVoiceBank::new(8_000.0, 128, 9);
        assert!(bank.load_stereo(vec![0.5; 8_000 * 2], 8_000.0));
        bank.set_parameter(1, 1.0);
        bank.event(EventKind::NoteOn {
            channel: 0,
            note: 60,
            velocity: 127,
        });
        let mut left = [0.0; 128];
        let mut right = [0.0; 128];
        bank.process_planar([&mut left, &mut right]);
        let expected = 0.5 * std::f32::consts::FRAC_1_SQRT_2;
        assert!((bank.raw_left[0] - expected).abs() < 1e-7);
        assert!((bank.raw_right[0] - expected).abs() < 1e-7);
    }

    #[test]
    fn add_morph_targets_are_independent_and_depth_zero_keeps_the_base() {
        let render = |mode, depth, source: PartialSet| {
            let mut bank = MainVoiceBank::new(8_000.0, 128, 9);
            assert!(bank.load_stereo(vec![0.5; 8_000 * 2], 8_000.0));
            assert!(bank.load_partials(0, target(&[(1.0, 1.0), (2.0, 0.3)])));
            assert!(bank.load_partials(1, source));
            assert!(!bank.load_partials(2, target(&[(1.0, 1.0)])));
            bank.set_parameter(1, 0.0);
            bank.set_parameter(6, mode);
            bank.set_parameter(7, depth);
            for note in [60, 67] {
                bank.event(EventKind::NoteOn {
                    channel: 0,
                    note,
                    velocity: 100,
                });
            }
            let mut left = [0.0; 128];
            let mut right = [0.0; 128];
            for _ in 0..8 {
                bank.process_planar([&mut left, &mut right]);
            }
            (left, right)
        };
        let source = target(&[(1.0, 1.0), (3.0, 0.4)]);
        let (base, _) = render(0.0, 0.0, source);
        let (dry_add, _) = render(4.0, 0.0, source);
        let (add, _) = render(4.0, 1.0, source);
        let (morph, _) = render(5.0, 1.0, source);
        let (changed, _) = render(5.0, 1.0, target(&[(1.0, 1.0), (4.0, 0.4)]));
        assert!(base.iter().zip(dry_add).all(|(a, b)| (a - b).abs() < 1e-6));
        assert!(base.iter().zip(add).any(|(a, b)| (a - b).abs() > 0.01));
        assert!(morph.iter().zip(changed).any(|(a, b)| (a - b).abs() > 0.01));
        assert!(morph.iter().zip(base).any(|(a, b)| (a - b).abs() > 0.01));
    }

    #[test]
    fn temporal_targets_follow_each_voice_and_manual_upload_disables_follow() {
        let mut bank = MainVoiceBank::new(8_000.0, 128, 9);
        assert!(bank.load_stereo(vec![0.5; 4_096 * 2], 8_000.0));
        assert!(bank.load_partials(1, target(&[(1.0, 1.0)])));
        assert!(
            bank.load_temporal_source_targets(vec![target(&[(1.0, 1.0)]), target(&[(3.0, 1.0)]),])
        );
        assert!(!bank.load_temporal_source_targets(vec![PartialSet::default()]));
        assert_eq!(bank.temporal_source_targets.len(), 2);
        assert!(bank.set_temporal_speed(1.0));
        assert!(!bank.set_temporal_speed(f32::NAN));
        bank.set_parameter(1, 1.0);
        bank.set_parameter(6, 4.0);
        bank.set_parameter(7, 1.0);
        bank.event(EventKind::NoteOn {
            channel: 0,
            note: 60,
            velocity: 127,
        });
        let mut left = [0.0; 128];
        let mut right = [0.0; 128];
        for _ in 0..8 {
            bank.process_planar([&mut left, &mut right]);
        }
        bank.event(EventKind::NoteOn {
            channel: 0,
            note: 60,
            velocity: 127,
        });
        for _ in 0..14 {
            bank.process_planar([&mut left, &mut right]);
        }
        assert!(bank.temporal_positions[0] > 0.5);
        assert!(bank.temporal_positions[1] < 0.5);
        assert!(left.iter().any(|sample| sample.abs() > 0.01));
        assert!(bank.load_partials(1, target(&[(2.0, 1.0)])));
        assert!(bank.temporal_source_targets.is_empty());
    }

    #[test]
    fn entering_add_or_morph_clears_previous_fm_sync_motion() {
        let mut bank = MainVoiceBank::new(8_000.0, 128, 9);
        for (previous, next) in [(2.0, 4.0), (3.0, 5.0)] {
            assert!(bank.set_parameter(6, previous));
            assert!(bank.voices.iter().all(|voice| voice.motion.active()));
            assert!(bank.set_parameter(6, next));
            assert!(bank.voices.iter().all(|voice| !voice.motion.active()));
        }
    }

    #[test]
    fn chords_release_independently_and_duplicate_notes_share_release() {
        let mut bank = MainVoiceBank::new(8_000.0, 128, 9);
        assert!(bank.load_stereo(vec![0.5; 8_000 * 2], 8_000.0));
        bank.set_parameter(1, 1.0);
        for note in [60, 64, 67] {
            bank.event(EventKind::NoteOn {
                channel: 0,
                note,
                velocity: 100,
            });
        }
        let mut left = [0.0; 128];
        let mut right = [0.0; 128];
        bank.process_planar([&mut left, &mut right]);
        assert_eq!(bank.meter(0), Some(3.0));
        assert!(left.iter().any(|x| *x > 0.0));
        bank.event(EventKind::NoteOff {
            channel: 0,
            note: 64,
        });
        for _ in 0..12 {
            bank.process_planar([&mut left, &mut right]);
        }
        assert_eq!(bank.meter(0), Some(2.0));
        bank.event(EventKind::NoteOn {
            channel: 0,
            note: 60,
            velocity: 100,
        });
        assert_eq!(bank.meter(0), Some(3.0));
        bank.event(EventKind::NoteOff {
            channel: 0,
            note: 60,
        });
        for _ in 0..12 {
            bank.process_planar([&mut left, &mut right]);
        }
        assert_eq!(bank.meter(0), Some(1.0));
        bank.event(EventKind::AllNotesOff);
        bank.process_planar([&mut left, &mut right]);
        assert!(left.iter().all(|x| *x == 0.0));
    }

    #[test]
    fn ninth_note_uses_original_oldest_slot_rule() {
        let mut bank = MainVoiceBank::new(8_000.0, 128, 9);
        for note in 60..69 {
            bank.event(EventKind::NoteOn {
                channel: 0,
                note,
                velocity: 100,
            });
        }
        assert_eq!(bank.meter(0), Some(8.0));
        assert_eq!(bank.allocator.slots()[0].note, 68);
        bank.event(EventKind::NoteOff {
            channel: 0,
            note: 60,
        });
        assert!(bank.allocator.slots()[0].gate);
    }

    #[test]
    fn stealing_a_sounding_voice_is_declicked_without_a_hard_step() {
        let mut bank = MainVoiceBank::new(8_000.0, 128, 9);
        assert!(bank.set_parameter(0, 0.0)); // sine
        assert!(bank.set_parameter(1, -1.0)); // Wave only
        assert!(bank.set_parameter(11, 0.005));
        assert!(bank.set_parameter(12, 0.02));
        assert!(bank.set_parameter(13, 1.0));
        assert!(bank.set_parameter(14, 0.02));
        for _ in 0..MAIN_VOICE_COUNT {
            bank.event(EventKind::NoteOn {
                channel: 0,
                note: 24,
                velocity: 100,
            });
        }
        let mut left = [0.0_f32; 128];
        let mut right = [0.0_f32; 128];
        for _ in 0..160 {
            bank.process_planar([&mut left, &mut right]);
        }
        // Advance one sample at a time to trigger the steal while the low
        // frequency tone is near a peak sample, maximizing any hard step.
        let mut prev_left = 0.0_f32;
        let mut prev_right = 0.0_f32;
        let mut sample = [0.0_f32; 1];
        let mut sample_r = [0.0_f32; 1];
        for _ in 0..512 {
            bank.process_planar([&mut sample, &mut sample_r]);
            prev_left = sample[0];
            prev_right = sample_r[0];
            if prev_left.abs() > 0.8 {
                break;
            }
        }
        assert!(
            prev_left.abs() > 0.8,
            "steady low-frequency tone should reach a peak sample, got {prev_left}"
        );
        bank.event(EventKind::NoteOn {
            channel: 0,
            note: 24,
            velocity: 100,
        });
        let mut max_jump_l = 0.0_f32;
        let mut max_jump_r = 0.0_f32;
        for _ in 0..4 {
            bank.process_planar([&mut left, &mut right]);
            for frame in 0..128 {
                max_jump_l = max_jump_l.max((left[frame] - prev_left).abs());
                max_jump_r = max_jump_r.max((right[frame] - prev_right).abs());
                prev_left = left[frame];
                prev_right = right[frame];
            }
        }
        assert!(
            max_jump_l < 0.06 && max_jump_r < 0.06,
            "voice steal stepped the waveform: L {max_jump_l}, R {max_jump_r}"
        );
        // A full reset must clear both active voices and pending de-click state.
        bank.reset_processing();
        bank.process_planar([&mut left, &mut right]);
        assert!(left.iter().all(|value| *value == 0.0));
        assert!(right.iter().all(|value| *value == 0.0));
    }

    #[test]
    fn ring_uses_both_live_sources_and_depth_changes_the_held_note() {
        let render = |mode: f32, depth: f32| {
            let mut bank = MainVoiceBank::new(8_000.0, 128, 9);
            assert!(bank.load_stereo(vec![0.5; 8_000 * 2], 8_000.0));
            bank.set_parameter(0, 1.0);
            bank.set_parameter(1, 0.0);
            bank.set_parameter(6, mode);
            bank.set_parameter(7, depth);
            bank.event(EventKind::NoteOn {
                channel: 0,
                note: 60,
                velocity: 127,
            });
            let mut left = [0.0; 128];
            let mut right = [0.0; 128];
            for _ in 0..8 {
                bank.process_planar([&mut left, &mut right]);
            }
            (left, right)
        };
        let (base_l, base_r) = render(0.0, 0.0);
        let (dry_ring_l, dry_ring_r) = render(1.0, 0.0);
        let (wet_ring_l, wet_ring_r) = render(1.0, 1.0);
        assert!(
            base_l
                .iter()
                .zip(&dry_ring_l)
                .all(|(a, b)| (a - b).abs() < 1e-6)
        );
        assert!(
            base_r
                .iter()
                .zip(&dry_ring_r)
                .all(|(a, b)| (a - b).abs() < 1e-6)
        );
        assert!(
            base_l
                .iter()
                .zip(&wet_ring_l)
                .any(|(a, b)| (a - b).abs() > 0.01)
        );
        assert!(
            base_r
                .iter()
                .zip(&wet_ring_r)
                .any(|(a, b)| (a - b).abs() > 0.01)
        );
    }
}
