use super::*;

impl ExecutionPlan {
    /// Flat planar storage for FFI/Wasm hosts. Each channel occupies `stride`
    /// samples; only the first `frames` are processed. No temporary channel
    /// tables are needed. Optional disconnected buses supply zero samples.
    pub fn process_io_planar(
        &mut self,
        input: &[f32],
        output: &mut [f32],
        stride: usize,
        frames: usize,
        events: &[TimedEvent],
    ) -> Result<(), IoError> {
        self.process_io_buffers_range(
            &InputBuffers::Planar {
                samples: input,
                stride,
            },
            &mut OutputBuffers::Planar {
                samples: output,
                stride,
            },
            frames,
            0..frames,
            events,
        )
    }

    pub fn io_layout(&self) -> Option<&IoLayout> {
        self.io.as_ref().map(|io| &io.layout)
    }

    /// Process exactly the declared host buses. Validation precedes events,
    /// state changes and output writes; absent optional inputs become silence.
    pub fn validate_io(
        &self,
        inputs: &[InputBus<'_, '_>],
        outputs: &[OutputBus<'_, '_>],
        frames: usize,
        events: &[TimedEvent],
    ) -> Result<(), IoError> {
        let io = self.io.as_ref().ok_or(IoError::NotPrepared)?;
        if frames > self.max_frames {
            return Err(IoError::BlockTooLarge);
        }
        InputBuffers::Buses(inputs).validate(&io.layout.inputs, frames)?;
        crate::io::validate_output_buses(outputs, &io.layout.outputs, frames)?;
        self.validate_events(events, frames)
            .map_err(IoError::Event)?;
        Ok(())
    }

    pub fn process_io(
        &mut self,
        inputs: &[InputBus<'_, '_>],
        outputs: &mut [OutputBus<'_, '_>],
        frames: usize,
        events: &[TimedEvent],
    ) -> Result<(), IoError> {
        self.process_io_buffers_range(
            &InputBuffers::Buses(inputs),
            &mut OutputBuffers::Buses(outputs),
            frames,
            0..frames,
            events,
        )
    }

    /// Validate a complete block before automation or publication changes state.
    pub fn validate_io_buffers(
        &self,
        inputs: &InputBuffers<'_, '_, '_>,
        outputs: &OutputBuffers<'_, '_, '_>,
        frames: usize,
        events: &[TimedEvent],
    ) -> Result<(), IoError> {
        let io = self.io.as_ref().ok_or(IoError::NotPrepared)?;
        if frames > self.max_frames {
            return Err(IoError::BlockTooLarge);
        }
        inputs.validate(&io.layout.inputs, frames)?;
        outputs.validate(&io.layout.outputs, frames)?;
        self.validate_events(events, frames).map_err(IoError::Event)
    }

    /// Render a range of a validated buffer shape without rebuilding channel
    /// tables. Event offsets are relative to this range, not the enclosing block.
    /// Range and event validation still precede every state or output change.
    pub fn process_io_buffers_range(
        &mut self,
        inputs: &InputBuffers<'_, '_, '_>,
        outputs: &mut OutputBuffers<'_, '_, '_>,
        block_frames: usize,
        range: std::ops::Range<usize>,
        events: &[TimedEvent],
    ) -> Result<(), IoError> {
        if range.start > range.end || range.end > block_frames {
            return Err(IoError::BlockTooLarge);
        }
        self.validate_io_buffers(inputs, outputs, block_frames, &[])?;
        let frames = range.end - range.start;
        self.validate_events(events, frames)
            .map_err(IoError::Event)?;
        self.apply_main_directional(frames);
        let mut position = 0;
        let mut event_index = 0;
        while position < frames {
            let external = events.get(event_index).map_or(frames, |event| event.offset);
            let internal = self
                .next_arpeggiator_deadline()
                .map_or(frames, |deadline| {
                    deadline.saturating_sub(self.frame_clock).min(frames as u64) as usize
                })
                .max(position);
            let at = external.min(internal).min(frames);
            if at > position {
                self.render_audio_span(
                    [&[]; 2],
                    None,
                    None,
                    Some(inputs),
                    range.start + position,
                    at - position,
                );
                let io = self.io.as_ref().unwrap();
                let mut route_index = 0;
                for (bus, declared) in io.layout.outputs.iter().enumerate() {
                    for channel in 0..declared.channels {
                        let destination = &mut outputs.channel(bus, channel, route_index)
                            [range.start + position..range.start + at];
                        if let Some((node, port, lane)) = io.outputs[route_index] {
                            let source = if port == 0 {
                                &self.nodes[node].scratch
                            } else {
                                &self.nodes[node].additional_outputs[port - 1]
                            };
                            let start = lane * self.max_frames;
                            destination.copy_from_slice(&source[start..start + at - position]);
                        } else {
                            destination.fill(0.0);
                        }
                        route_index += 1;
                    }
                }
            }
            position = at;
            while event_index < events.len() && events[event_index].offset == at {
                let event = events[event_index];
                self.dispatch_event(event.node, event.kind, at);
                event_index += 1;
            }
            if at < frames {
                self.fire_due_arpeggiators(at);
            }
        }
        self.frame_clock = self.frame_clock.saturating_add(frames as u64);
        Ok(())
    }
    /// Write one record per supported surviving node without allocation.
    pub fn export_live_state_records(&self, output: &mut [LiveStateRecord]) -> usize {
        let mut count = 0;
        for node in &self.nodes {
            let (kind, values) = match &node.kernel {
                Kernel::Gain { current, .. } => {
                    let mut values = [0.0; 8];
                    values[0] = *current;
                    (1, values)
                }
                #[cfg(feature = "pack-fx")]
                Kernel::StereoWidener(widener) => (2, widener.processing_state()),
                _ => continue,
            };
            if count >= output.len() {
                break;
            }
            output[count] = LiveStateRecord {
                node_id: node.id,
                kind,
                sample_rate_bits: self.sample_rate.to_bits(),
                values,
            };
            count += 1;
        }
        count
    }

    /// Restore compatible history by stable node identity and kind. New gains
    /// fade in from zero, matching `transfer_live_state_from`.
    pub fn import_live_state_records(&mut self, records: &[LiveStateRecord]) -> usize {
        let mut transferred = 0;
        for node in &mut self.nodes {
            let record = records.iter().find(|record| {
                record.node_id == node.id && record.sample_rate_bits == self.sample_rate.to_bits()
            });
            match (&mut node.kernel, record) {
                (Kernel::Gain { current, .. }, Some(record))
                    if record.kind == 1
                        && record.values[0].is_finite()
                        && record.values[0] >= 0.0 =>
                {
                    *current = record.values[0];
                    transferred += 1;
                }
                (Kernel::Gain { current, .. }, _) => *current = 0.0,
                #[cfg(feature = "pack-fx")]
                (Kernel::StereoWidener(widener), Some(record)) if record.kind == 2 => {
                    transferred += usize::from(widener.restore_processing_state(record.values));
                }
                _ => {}
            }
        }
        transferred
    }

    /// Carry bounded DSP history for matching instances at a publication
    /// boundary. This scans the prepared node arrays without allocation.
    /// New gain instances fade in from zero; surviving gains keep their ramp.
    pub fn transfer_live_state_from(&mut self, previous: &Self) -> usize {
        self.transfer_live_state_matching(previous, Some)
    }

    /// Match compatible DSP histories by a control-thread prepared identity map.
    /// The first ID is in this plan; the second is in the previous plan.
    /// This method allocates nothing and may run at a block boundary.
    pub fn transfer_live_state_by_ids(
        &mut self,
        previous: &Self,
        identity: &[(NodeId, NodeId)],
    ) -> usize {
        self.transfer_live_state_matching(previous, |id| {
            identity
                .iter()
                .find(|(next, _)| *next == id)
                .map(|(_, old)| *old)
        })
    }

    /// Resolve previous IDs from prepared host identity tables.
    /// The resolver must be bounded and allocation free in an audio callback.
    pub fn transfer_live_state_by_resolver(
        &mut self,
        previous: &Self,
        previous_id: impl Fn(NodeId) -> Option<NodeId>,
    ) -> usize {
        self.transfer_live_state_matching(previous, previous_id)
    }

    fn transfer_live_state_matching(
        &mut self,
        previous: &Self,
        previous_id: impl Fn(NodeId) -> Option<NodeId>,
    ) -> usize {
        if self.sample_rate != previous.sample_rate {
            return 0;
        }
        let mut transferred = 0;
        for index in 0..self.nodes.len() {
            let midi_compatible = matches!(
                self.nodes[index].kernel,
                Kernel::VoiceSynth(_) | Kernel::MidiTranspose(_)
            ) && self.midi_history_matches(index, previous, &previous_id);
            let node = &mut self.nodes[index];
            let old =
                previous_id(node.id).and_then(|id| previous.nodes.iter().find(|old| old.id == id));
            match (&mut node.kernel, old.map(|old| &old.kernel)) {
                (Kernel::Svf(next), Some(Kernel::Svf(old))) => {
                    transferred += usize::from(next.transfer_processing_state_from(old));
                }
                #[cfg(feature = "pack-spectral")]
                (Kernel::Eq8(next), Some(Kernel::Eq8(old))) => {
                    transferred += usize::from(next.transfer_processing_state_from(old));
                }
                #[cfg(feature = "pack-fx")]
                (Kernel::WaveShaper(next), Some(Kernel::WaveShaper(old))) => {
                    transferred += usize::from(next.transfer_processing_state_from(old));
                }
                #[cfg(feature = "pack-spectral")]
                (Kernel::LegacyFilter(next), Some(Kernel::LegacyFilter(old))) => {
                    transferred += usize::from(next.transfer_processing_state_from(old));
                }
                (Kernel::Gain { current, .. }, Some(Kernel::Gain { current: old, .. })) => {
                    *current = *old;
                    transferred += 1;
                }
                (Kernel::Gain { current, .. }, _) => *current = 0.0,
                #[cfg(feature = "pack-fx")]
                (Kernel::StereoWidener(next), Some(Kernel::StereoWidener(old))) => {
                    transferred += usize::from(next.transfer_processing_state_from(old));
                }
                (Kernel::Oscillator(next), Some(Kernel::Oscillator(old))) => {
                    transferred += usize::from(next.transfer_processing_state_from(old));
                }
                (Kernel::AdsrEnvelope(next), Some(Kernel::AdsrEnvelope(old))) => {
                    transferred += usize::from(next.transfer_processing_state_from(old));
                }
                (Kernel::Lfo(next), Some(Kernel::Lfo(old))) => {
                    transferred += usize::from(next.transfer_processing_state_from(old));
                }
                (
                    Kernel::ModulatedGain {
                        current,
                        last_effective,
                        ..
                    },
                    Some(Kernel::ModulatedGain {
                        current: old,
                        last_effective: old_effective,
                        ..
                    }),
                ) => {
                    *current = *old;
                    *last_effective = *old_effective;
                    transferred += 1;
                }
                (Kernel::ModulatedSvf {filter:next,..},Some(Kernel::ModulatedSvf {filter:old,..})) => {
                    transferred+=usize::from(next.transfer_processing_state_from(old));
                }
                (Kernel::Slew(next),Some(Kernel::Slew(old))) => {next.transfer_processing_state_from(old);transferred+=1;}
                (Kernel::SampleHold(next),Some(Kernel::SampleHold(old))) => {transferred+=usize::from(next.restore(old.meter(),old.trigger_high()));}
                (Kernel::CvCompare(next),Some(Kernel::CvCompare(old))) => {next.transfer_processing_state_from(old);transferred+=1;}
                (Kernel::CvRange(next),Some(Kernel::CvRange(old))) => {next.transfer_processing_state_from(old);transferred+=1;}
                (Kernel::TransportState(next), Some(Kernel::TransportState(old))) => {
                    *next = *old;
                    transferred += 1;
                }
                (Kernel::RecordState(next), Some(Kernel::RecordState(old))) => {
                    *next = *old;
                    transferred += 1;
                }
                (Kernel::TempoInference(next), Some(Kernel::TempoInference(old))) => {
                    transferred += usize::from(next.restore(old.tempo()));
                }
                (Kernel::ForwardCommitScheduler(next), Some(Kernel::ForwardCommitScheduler(old))) => {
                    let tempo = next.tempo();
                    *next = *old;
                    next.set_tempo(tempo);
                    transferred += 1;
                }
                (Kernel::NoiseGenerator(next),Some(Kernel::NoiseGenerator(old))) => {transferred+=usize::from(next.transfer_processing_state_from(old));}
                (Kernel::RingModulator(next),Some(Kernel::RingModulator(old))) => {transferred+=usize::from(next.transfer_processing_state_from(old));}
                #[cfg(feature = "pack-fx")]
                (Kernel::Distortion(next), Some(Kernel::Distortion(old))) => {
                    next.transfer_processing_state_from(old);
                    transferred += 1;
                }
                (Kernel::Crossfader(next), Some(Kernel::Crossfader(old))) => {
                    next.current = old.current;
                    transferred += 1;
                }
                (Kernel::Mixer(next), Some(Kernel::Mixer(old))) => {
                    // Port indices retain their identity through configured
                    // input growth/shrinkage. New ports keep prepared state.
                    let retained = next.gains.len().min(old.gains.len());
                    next.gains[..retained].copy_from_slice(&old.gains[..retained]);
                    next.pans[..retained].copy_from_slice(&old.pans[..retained]);
                    next.master = old.master;
                    transferred += 1;
                }
                (Kernel::VoiceSynth(next), Some(Kernel::VoiceSynth(old))) if midi_compatible => {
                    transferred += usize::from(next.transfer_processing_state_from(old));
                }
                (Kernel::MidiTranspose(next), Some(Kernel::MidiTranspose(old)))
                    if midi_compatible =>
                {
                    next.transfer_processing_state_from(old);
                    transferred += 1;
                }
                _ => {}
            }
        }
        // Every voice must own its old state before any transform emits a
        // candidate parameter's held-note off/on remap into the new graph.
        for index in 0..self.nodes.len() {
            if !matches!(self.nodes[index].kernel, Kernel::MidiTranspose(_)) {
                continue;
            }
            if !self.midi_history_matches(index, previous, &previous_id) {
                continue;
            }
            let old = previous_id(self.nodes[index].id)
                .and_then(|id| previous.nodes.iter().find(|old| old.id == id));
            let mut output = [EventKind::AllNotesOff; MAX_OUTPUT_EVENTS];
            let count = match (&mut self.nodes[index].kernel, old.map(|node| &node.kernel)) {
                (Kernel::MidiTranspose(next), Some(Kernel::MidiTranspose(old))) => {
                    next.reconcile_transferred_state(old, &mut output)
                }
                _ => 0,
            };
            if count != 0 {
                self.record_midi_effect(index, None, &output[..count], 0);
                self.route_midi_outputs(index, &output[..count], 0);
            }
        }
        transferred
    }

    /// Matching node identities alone are insufficient for note ownership:
    /// every incoming MIDI edge and upstream MIDI kind must still match.
    /// The compiled graph is acyclic; this traversal allocates nothing.
    fn midi_history_matches(
        &self,
        index: usize,
        previous: &Self,
        previous_id: &impl Fn(NodeId) -> Option<NodeId>,
    ) -> bool {
        let node = &self.nodes[index];
        let Some(old) =
            previous_id(node.id).and_then(|id| previous.nodes.iter().find(|old| old.id == id))
        else {
            return false;
        };
        if std::mem::discriminant(&node.kernel) != std::mem::discriminant(&old.kernel) {
            return false;
        }
        for (port, signal) in node.input_signals.iter().enumerate() {
            if *signal != SignalKind::Midi {
                continue;
            }
            match (node.sources[port], old.sources.get(port).copied().flatten()) {
                (None, None) => {}
                (Some((source, output)), Some((old_source, old_output))) => {
                    if output != old_output
                        || previous_id(self.nodes[source].id) != Some(previous.nodes[old_source].id)
                        || !self.midi_history_matches(source, previous, previous_id)
                    {
                        return false;
                    }
                }
                _ => return false,
            }
        }
        true
    }

    /// Transfer owned Sample and FFT state from a control-prepared resource
    /// table. Asset equality is a host contract, not a PCM scan in the callback.
    /// Identity must describe the complete old/new graph, including MIDI routes.
    pub fn transfer_owned_resource_history_by_resolver(
        &mut self,
        previous: &mut Self,
        resources: &[(NodeId, NodeId)],
        previous_id: impl Fn(NodeId) -> Option<NodeId>,
    ) -> usize {
        if self.sample_rate != previous.sample_rate {
            return 0;
        }
        // Plans store nodes in topological order, including after route edits.
        // Each input is visited once; reconvergent graphs do not recurse.
        let mut matched = std::mem::take(&mut self.resource_match_scratch);
        matched.fill(false);
        for index in 0..self.nodes.len() {
            let node = &self.nodes[index];
            let Some(old) =
                previous_id(node.id).and_then(|id| previous.nodes.iter().find(|old| old.id == id))
            else {
                continue;
            };
            if std::mem::discriminant(&node.kernel) != std::mem::discriminant(&old.kernel) {
                continue;
            }
            if matches!(
                node.kernel,
                Kernel::SampleRegion(_) | Kernel::SampleInstrument(_) | Kernel::LoopCapture(_)
            ) && !resources.contains(&(node.id, old.id))
            {
                continue;
            }
            if matches!(
                node.kernel,
                Kernel::SampleRegion(_) | Kernel::SampleInstrument(_)
            ) && !self.midi_history_matches(index, previous, &previous_id)
            {
                continue;
            }
            if let (Kernel::PhaseVocoder(next), Kernel::PhaseVocoder(old)) =
                (&node.kernel, &old.kernel)
            {
                if next.latency_samples() != old.latency_samples() {
                    continue;
                }
            }
            matched[index] = node.input_signals.iter().enumerate().all(|(port, signal)| {
                if *signal != SignalKind::Audio {
                    return true;
                }
                match (node.sources[port], old.sources.get(port).copied().flatten()) {
                    (None, None) => true,
                    (Some((source, output)), Some((old_source, old_output))) => {
                        source < index
                            && matched[source]
                            && output == old_output
                            && previous_id(self.nodes[source].id)
                                == Some(previous.nodes[old_source].id)
                    }
                    _ => false,
                }
            });
        }
        let mut transferred = 0;
        for &(new_id, old_id) in resources {
            let Some(index) = self.nodes.iter().position(|node| node.id == new_id) else {
                continue;
            };
            if !matched[index] {
                continue;
            }
            let Some(old) = previous.nodes.iter_mut().find(|node| node.id == old_id) else {
                continue;
            };
            transferred += usize::from(match (&mut self.nodes[index].kernel, &mut old.kernel) {
                (Kernel::SampleRegion(next), Kernel::SampleRegion(old)) => {
                    next.transfer_owned_history(old)
                }
                (Kernel::SampleInstrument(next), Kernel::SampleInstrument(old)) => {
                    next.transfer_owned_history(old)
                }
                (Kernel::PhaseVocoder(next), Kernel::PhaseVocoder(old)) => {
                    next.transfer_owned_history(old)
                }
                #[cfg(feature = "pack-spectral")]
                (Kernel::Granulator(next), Kernel::Granulator(old)) => {
                    next.transfer_owned_history(old)
                }
                _ => false,
            });
        }
        self.resource_match_scratch = matched;
        transferred
    }

    /// Preparation constraints for a host that embeds this plan in a larger
    /// preallocated instrument. Read on the control side before publication.
    pub fn preparation(&self) -> (f32, usize) {
        (self.sample_rate, self.max_frames)
    }

    /// Move owned loop/capture storage using a control-thread prepared table.
    /// Each tuple identifies candidate, old instance and accepted control
    /// intent. Unchanged assets must be established by the host before mapping.
    /// Buffers are swapped, never copied or destroyed here.
    pub fn transfer_owned_loop_history(
        &mut self,
        previous: &mut Self,
        transfers: &[(NodeId, NodeId, [f32; 7])],
    ) -> usize {
        if self.sample_rate != previous.sample_rate {
            return 0;
        }
        let mut count = 0;
        for &(next_id, old_id, parameters) in transfers {
            let Some(next) = self.nodes.iter_mut().find(|node| node.id == next_id) else {
                continue;
            };
            let Some(old) = previous.nodes.iter_mut().find(|node| node.id == old_id) else {
                continue;
            };
            if next.always_active != old.always_active {
                continue;
            }
            if let (Kernel::LoopCapture(next), Kernel::LoopCapture(old)) =
                (&mut next.kernel, &mut old.kernel)
            {
                count += usize::from(next.transfer_owned_history_from(old, parameters));
            }
        }
        count
    }

    /// Retain compatible retrospective rings when a host publishes a prepared
    /// replacement. This runs at a block boundary and moves only owned ring
    /// buffers and cursors; it never compiles or allocates.
    pub fn transfer_retrospective_history_from(&mut self, previous: &mut Self) -> usize {
        if self.sample_rate != previous.sample_rate {
            return 0;
        }
        let mut transferred = 0;
        for node in &mut self.nodes {
            if !node.always_active {
                continue;
            }
            let Some(old) = previous
                .nodes
                .iter_mut()
                .find(|old| old.id == node.id && old.always_active)
            else {
                continue;
            };
            if let (Kernel::LoopCapture(next), Kernel::LoopCapture(old)) =
                (&mut node.kernel, &mut old.kernel)
            {
                transferred += usize::from(next.transfer_retrospective_history_from(old));
            }
            if let (Kernel::LoopLayer(next), Kernel::LoopLayer(old)) =
                (&mut node.kernel, &mut old.kernel)
            {
                transferred += usize::from(next.transfer_from(old));
            }
        }
        transferred
    }

    /// Clear signal history in place while retaining compiled routing, assets,
    /// and current parameter targets. No allocation or host synchronization.
    pub fn reset_processing(&mut self) {
        for node in &mut self.nodes {
            node.kernel.reset_processing();
        }
        if let Some(binding) = &mut self.main_directional {
            binding.motion.reset();
            binding.was_active = false;
        }
        self.midi_stack.clear();
        self.midi_trace.fill(None);
        self.midi_trace_write = 0;
        self.midi_trace_count = 0;
        self.midi_trace_sequence = 0;
        self.frame_clock = 0;
    }

    pub fn configure_main_directional(&mut self, oscillator: NodeId, sample: NodeId) -> bool {
        let Some(oscillator_index) = self.nodes.iter().position(|node| {
            node.id == oscillator && node.active && matches!(node.kernel, Kernel::Oscillator(_))
        }) else {
            return false;
        };
        let Some(sample_index) = self.nodes.iter().position(|node| {
            node.id == sample && node.active && matches!(node.kernel, Kernel::SampleRegion(_))
        }) else {
            return false;
        };
        self.main_directional = Some(MainDirectionalBinding {
            oscillator_index,
            sample_index,
            motion: MainDirectionalMotion::new(self.sample_rate),
            was_active: false,
            manual_sync: false,
            pitch: None,
        });
        true
    }

    pub fn configure_main_pitch(&mut self, vocoder: NodeId) -> bool {
        let Some(binding) = &mut self.main_directional else {
            return false;
        };
        let Some(vocoder_index) = self.nodes.iter().position(|node| {
            node.id == vocoder && node.active && matches!(node.kernel, Kernel::PhaseVocoder(_))
        }) else {
            return false;
        };
        let manual_vocoder = match &self.nodes[vocoder_index].kernel {
            Kernel::PhaseVocoder(vocoder) => [
                vocoder.target_parameter(0),
                vocoder.target_parameter(1),
                vocoder.target_parameter(3),
            ],
            _ => return false,
        };
        binding.pitch = Some(MainPitchBinding {
            vocoder_index,
            enabled: false,
            root_note: 60.0,
            keytrack: 0,
            semitones: 0.0,
            mode: 0,
            manual_vocoder,
        });
        true
    }

    pub fn set_main_pitch_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        let Some(pitch) = self
            .main_directional
            .as_mut()
            .and_then(|binding| binding.pitch.as_mut())
        else {
            return false;
        };
        match id {
            0 if value == 0.0 || value == 1.0 => pitch.enabled = value == 1.0,
            1 if (12.0..=96.0).contains(&value) => pitch.root_note = value,
            2 if (0.0..=2.0).contains(&value) && value.fract() == 0.0 => {
                pitch.keytrack = value as u32;
            }
            3 if (-24.0..=24.0).contains(&value) => pitch.semitones = value,
            4 if (0.0..=2.0).contains(&value) && value.fract() == 0.0 => {
                pitch.mode = value as u32;
            }
            _ => return false,
        }
        true
    }

    pub fn set_main_directional_parameter(&mut self, id: u32, value: f32) -> bool {
        self.main_directional
            .as_mut()
            .is_some_and(|binding| binding.motion.set_parameter(id, value))
    }

    pub(super) fn apply_main_directional(&mut self, frames: usize) {
        let Some(binding) = &mut self.main_directional else {
            return;
        };
        let sample_position = match &self.nodes[binding.sample_index].kernel {
            Kernel::SampleRegion(sample) => sample.legacy_normalized_position(),
            _ => return,
        };
        let voice_frequency = binding.motion.base_frequency();
        let pitch_route = binding
            .pitch
            .as_ref()
            .filter(|pitch| pitch.enabled)
            .map(|pitch| {
                route_main_pitch(
                    voice_frequency,
                    pitch.root_note,
                    pitch.keytrack,
                    pitch.semitones,
                    pitch.mode,
                )
            });
        let base_speed =
            pitch_route.map_or(binding.motion.base_speed(), |route| route.sample_speed);
        let update = if let Some(update) =
            binding
                .motion
                .tick_with_speed(frames, sample_position, base_speed)
        {
            binding.was_active = true;
            update
        } else if pitch_route.is_some() {
            binding.was_active = true;
            let mut baseline = binding.motion.baseline();
            baseline.sample_speed = base_speed;
            baseline.sync_enabled = binding.manual_sync;
            baseline
        } else if binding.was_active {
            binding.was_active = false;
            let mut baseline = binding.motion.baseline();
            baseline.sync_enabled = binding.manual_sync;
            baseline
        } else {
            return;
        };
        let mut update = update;
        if let (Some(pitch), Some(route)) = (&binding.pitch, pitch_route) {
            update.oscillator_frequency = route.wave_after_modulation(
                update.oscillator_frequency,
                voice_frequency,
                pitch.keytrack,
            );
            if let Kernel::PhaseVocoder(vocoder) = &mut self.nodes[pitch.vocoder_index].kernel {
                vocoder.set_parameter(0, route.vocoder_mode as f32);
                vocoder.set_parameter(1, route.vocoder_semitones);
                vocoder.set_parameter(3, route.vocoder_mix);
            }
        } else if let Some(pitch) = &binding.pitch {
            if let Kernel::PhaseVocoder(vocoder) = &mut self.nodes[pitch.vocoder_index].kernel {
                for (id, value) in [
                    (0, pitch.manual_vocoder[0]),
                    (1, pitch.manual_vocoder[1]),
                    (3, pitch.manual_vocoder[2]),
                ] {
                    vocoder.set_parameter(id, value);
                }
            }
        }
        Self::apply_directional_update(
            &mut self.nodes,
            binding.oscillator_index,
            binding.sample_index,
            update,
        );
    }

    fn apply_directional_update(
        nodes: &mut [CompiledNode],
        oscillator: usize,
        sample: usize,
        update: DirectionalUpdate,
    ) {
        if let Kernel::SampleRegion(player) = &mut nodes[sample].kernel {
            if update.sample_retrigger {
                player.set_parameter(7, 1.0);
            }
            if update.sample_play {
                player.set_parameter(6, 1.0);
            }
            player.set_parameter(0, update.sample_speed);
        }
        if let Kernel::Oscillator(osc) = &mut nodes[oscillator].kernel {
            osc.set_parameter(1, update.oscillator_frequency);
            osc.set_parameter(3, f32::from(update.sync_enabled));
        }
    }

    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }

    pub fn midi_trace_count(&self) -> usize {
        self.midi_trace_count
    }

    pub fn midi_trace_entry(&self, index: usize) -> Option<MidiTraceEntry> {
        if index >= self.midi_trace_count {
            return None;
        }
        let oldest = (self.midi_trace_write + MIDI_TRACE_CAPACITY - self.midi_trace_count)
            % MIDI_TRACE_CAPACITY;
        self.midi_trace[(oldest + index) % MIDI_TRACE_CAPACITY]
    }

    pub fn accepts_events(&self, node: NodeId) -> bool {
        self.nodes
            .iter()
            .any(|entry| entry.id == node && entry.kernel.accepts_events())
    }

    pub fn node_active(&self, node: NodeId) -> Option<bool> {
        self.nodes
            .iter()
            .find(|entry| entry.id == node)
            .map(|entry| entry.active)
    }

    /// Change one prepared route between blocks without allocation. Recomputes
    /// reachability and, when needed, order. Untouched kernels retain state.
    pub fn set_route(
        &mut self,
        target: NodeId,
        port: usize,
        source: Option<NodeId>,
    ) -> Result<(), GraphError> {
        self.set_route_from(target, port, source.map(|node| (node, 0)))
    }

    /// Select a named source output by index; use output_port_signal to inspect its type.
    pub fn set_route_from(
        &mut self,
        target: NodeId,
        port: usize,
        source: Option<(NodeId, usize)>,
    ) -> Result<(), GraphError> {
        if !self.patchable {
            return Err(GraphError::RouteChangeUnavailable);
        }
        let target_index = self
            .nodes
            .iter()
            .position(|node| node.id == target)
            .ok_or(GraphError::MissingNode(target))?;
        let expected = *self.nodes[target_index]
            .input_signals
            .get(port)
            .ok_or(GraphError::InvalidPort(target, port))?;
        let source_index = if let Some((source, output_port)) = source {
            let index = self
                .nodes
                .iter()
                .position(|node| node.id == source)
                .ok_or(GraphError::MissingNode(source))?;
            let actual = *self.nodes[index]
                .output_signals
                .get(output_port)
                .ok_or(GraphError::InvalidOutputPort(source, output_port))?;
            if actual != expected {
                return Err(GraphError::SignalTypeMismatch(source, target, port));
            }
            Some((index, output_port))
        } else {
            None
        };
        let feedback = matches!(self.nodes[target_index].kernel, Kernel::CvFeedback);
        if !feedback && source_index.is_some_and(|(index, _)| index >= target_index) {
            self.reorder_for_route(target_index, port, source_index)?;
        } else {
            self.nodes[target_index].sources[port] = source_index;
        }
        for node in &mut self.nodes {
            node.active = false;
            node.refresh_modulated();
        }
        if self.io.is_none() {
            if let Some(output) = self.output_index {
                self.nodes[output].active = true;
            }
        }
        for node in &mut self.nodes {
            if node.processing_root {
                node.active = true;
            }
        }
        for index in (0..self.nodes.len()).rev() {
            if self.nodes[index].active {
                for port in 0..self.nodes[index].sources.len() {
                    if let Some((source, _)) = self.nodes[index].sources[port] {
                        self.nodes[source].active = true;
                    }
                }
            }
        }
        Ok(())
    }

    /// Verify the proposed edge before moving kernels, then remap stored indices.
    /// All scratch was allocated when the patchable plan was compiled.
    fn reorder_for_route(
        &mut self,
        target_index: usize,
        port: usize,
        source_index: Option<(usize, usize)>,
    ) -> Result<(), GraphError> {
        let count = self.nodes.len();
        let scratch = self.route_scratch.as_mut().expect("patchable plan scratch");
        scratch.indegree.fill(0);
        scratch.ready.clear();
        scratch.order.clear();
        for (to, node) in self.nodes.iter().enumerate() {
            if matches!(node.kernel, Kernel::CvFeedback) {
                continue;
            }
            for (input, existing) in node.sources.iter().enumerate() {
                let source = if to == target_index && input == port {
                    source_index
                } else {
                    *existing
                };
                if source.is_some() {
                    scratch.indegree[to] += 1;
                }
            }
        }
        for (index, degree) in scratch.indegree.iter().enumerate() {
            if *degree == 0 {
                scratch.ready.push(index);
            }
        }
        let mut head = 0;
        while head < scratch.ready.len() {
            let index = scratch.ready[head];
            head += 1;
            scratch.order.push(index);
            for (to, node) in self.nodes.iter().enumerate() {
                if matches!(node.kernel, Kernel::CvFeedback) {
                    continue;
                }
                for (input, existing) in node.sources.iter().enumerate() {
                    let source = if to == target_index && input == port {
                        source_index
                    } else {
                        *existing
                    };
                    if source.is_some_and(|(from, _)| from == index) {
                        scratch.indegree[to] -= 1;
                        if scratch.indegree[to] == 0 {
                            scratch.ready.push(to);
                        }
                    }
                }
            }
        }
        if scratch.order.len() != count {
            return Err(GraphError::Cycle);
        }
        if let Some(output) = self.output_index {
            scratch.order.retain(|index| *index != output);
            scratch.order.push(output);
        }
        for (new, old) in scratch.order.iter().enumerate() {
            scratch.old_to_new[*old] = new;
        }
        self.nodes[target_index].sources[port] = source_index;
        for (index, node) in self.nodes.drain(..).enumerate() {
            scratch.slots[index] = Some(node);
        }
        for &old in &scratch.order {
            self.nodes.push(scratch.slots[old].take().unwrap());
        }
        for node in &mut self.nodes {
            for source in node.sources.iter_mut().flatten() {
                source.0 = scratch.old_to_new[source.0];
            }
        }
        self.output_index = self.output_index.map(|index| scratch.old_to_new[index]);
        if let Some(io) = &mut self.io {
            for route in io.outputs.iter_mut().flatten() {
                route.0 = scratch.old_to_new[route.0];
            }
        }
        if let Some(binding) = &mut self.main_directional {
            binding.oscillator_index = scratch.old_to_new[binding.oscillator_index];
            binding.sample_index = scratch.old_to_new[binding.sample_index];
            if let Some(pitch) = &mut binding.pitch {
                pitch.vocoder_index = scratch.old_to_new[pitch.vocoder_index];
            }
        }
        for (index, _, _) in &mut self.midi_stack {
            *index = scratch.old_to_new[*index];
        }
        Ok(())
    }

    /// Snapshot one analyzer band after a completed block. No audio-thread allocation.
    pub fn node_meter(&self, node: NodeId, band: usize) -> Option<f32> {
        self.nodes
            .iter()
            .find(|entry| entry.id == node)
            .and_then(|entry| match &entry.kernel {
                #[cfg(feature = "pack-spectral")]
                Kernel::SpectrumAnalyzer(analyzer) => analyzer.band(band),
                #[cfg(feature = "pack-spectral")]
                Kernel::FftSpectrum(analyzer) => analyzer.meter(band),
                Kernel::AttenuverterBias(control) if band == 0 => Some(control.meter()),
                Kernel::SampleHold(control) if band == 0 => Some(control.meter()),
                Kernel::CvMix(control) if band == 0 => Some(control.meter()),
                Kernel::CvCompare(control) if band == 0 => Some(control.gate()),
                Kernel::CvCompare(control) if band == 1 => Some(control.trigger()),
                Kernel::CvRange(control) if band == 0 => Some(control.output()),
                Kernel::LoopLayer(node) => node.meter(band),
                Kernel::PlaybackGate(gate) if band == 0 => Some(gate.gain()),
                Kernel::TransportState(transport) if band == 0 => {
                    Some(transport.state() as u32 as f32)
                }
                Kernel::RecordState(record) if band == 0 => Some(f32::from(record.recording())),
                Kernel::RecordState(record) if band == 1 => Some(record.recorded() as f32),
                Kernel::MusicalQuantizer(node) if band == 0 => Some(node.last().frames as f32),
                Kernel::MusicalQuantizer(node) if band == 1 => Some(node.last().bars),
                Kernel::TempoInference(node) if band == 0 => Some(node.tempo()),
                Kernel::TempoInference(node) if band == 1 => Some(node.last_bars()),
                Kernel::ForwardCommitScheduler(node) if band == 0 => {
                    Some(node.scheduler().armed().unwrap_or(0.0))
                }
                Kernel::ControlValue { value } if band == 0 => Some(*value),
                Kernel::CvMath(node) if band == 0 => Some(node.meter()),
                Kernel::CvCurve(node) if band == 0 => Some(node.meter()),
                Kernel::CvSelect(node) if band == 0 => Some(node.meter()),
                Kernel::CvSelect(node) if band == 1 => Some(node.selected() as f32),
                Kernel::AudioSwitch(node) if band == 0 => Some(node.mix()),
                Kernel::CvConvert(node) if band == 0 => Some(node.meter()),
                Kernel::Clock(node) if band == 0 => Some(node.last().phase),
                Kernel::Clock(node) if band == 1 => Some(node.last().gate),
                Kernel::Ramp(node) if band == 0 => Some(node.last().value),
                Kernel::EdgeDetector(node) if band == 0 => Some(node.last().state),
                Kernel::SignalAnalysis(node) if band == 0 => Some(node.last().rms),
                Kernel::SignalAnalysis(node) if band == 1 => Some(node.last().peak),
                Kernel::SignalAnalysis(node) if band == 2 => Some(node.last().pitch),
                Kernel::SignalAnalysis(node) if band == 3 => Some(node.last().clarity),
                Kernel::ModulatedGain { last_effective, .. } if band == 0 => Some(*last_effective),
                Kernel::PhraseGain(gain) if band == 0 => Some(gain.last_gain()),
                Kernel::EnvelopeFollower(follower) if band == 0 => Some(follower.meter()),
                Kernel::EnvelopeControl(follower) if band == 0 => Some(follower.meter()),
                #[cfg(feature = "pack-fx")]
                Kernel::Compressor(compressor) if band == 0 => Some(compressor.gain_reduction_db()),
                #[cfg(feature = "pack-fx")]
                Kernel::TransientShaper(transient) if band == 0 => Some(transient.meter()),
                #[cfg(feature = "pack-fx")]
                Kernel::Limiter(limiter) if band == 0 => Some(limiter.gain_reduction_db()),
                #[cfg(feature = "pack-fx")]
                Kernel::StereoWidener(widener) if band == 0 => Some(widener.correlation()),
                Kernel::SampleRegion(player) => player.meter(band),
                Kernel::Oscillator(oscillator) => oscillator.meter(band),
                Kernel::PhaseVocoder(vocoder) if band <= 3 => Some(vocoder.target_parameter(band)),
                Kernel::SampleInstrument(instrument) => instrument.meter(band),
                Kernel::MainVoiceBank(bank) => bank.meter(band),
                Kernel::Custom { node, .. } => node.meter(band),
                _ => None,
            })
    }

    /// Built-in EQ8 response. A pack-served eq8 (`manifold-spectral.wasm`)
    /// publishes the same curve as meter bands instead.
    pub fn eq8_response_db(&self, node: NodeId, frequency: f32) -> Option<f32> {
        #[cfg(not(feature = "pack-spectral"))]
        let _ = frequency;
        self.nodes
            .iter()
            .find(|entry| entry.id == node)
            .and_then(|entry| match &entry.kernel {
                #[cfg(feature = "pack-spectral")]
                Kernel::Eq8(eq) => eq.response_db_at(frequency),
                _ => None,
            })
    }

    pub fn effect_slot_params(&self, node: NodeId, effect_type: u32) -> Option<[f32; 5]> {
        let _ = effect_type;
        self.nodes
            .iter()
            .find(|entry| entry.id == node)
            .and_then(|entry| match &entry.kernel {
                #[cfg(feature = "pack-fx")]
                Kernel::EffectSlot(slot) => slot.params_for_type(effect_type),
                _ => None,
            })
    }

    pub fn restore_effect_slot_params(
        &mut self,
        node: NodeId,
        effect_type: u32,
        values: [f32; 5],
    ) -> bool {
        let _ = (effect_type, values);
        self.nodes
            .iter_mut()
            .find(|entry| entry.id == node)
            .is_some_and(|entry| match &mut entry.kernel {
                #[cfg(feature = "pack-fx")]
                Kernel::EffectSlot(slot) => slot.restore_stored_params(effect_type, values),
                _ => false,
            })
    }

    pub fn reset_effect_slot(&mut self, node: NodeId) -> bool {
        self.nodes
            .iter_mut()
            .find(|entry| entry.id == node)
            .is_some_and(|entry| match &mut entry.kernel {
                #[cfg(feature = "pack-fx")]
                Kernel::EffectSlot(slot) => {
                    slot.reset_processing();
                    true
                }
                _ => false,
            })
    }

    pub fn capture_length(&self, node: NodeId) -> Option<usize> {
        self.nodes
            .iter()
            .find(|entry| entry.id == node)
            .and_then(|entry| match &entry.kernel {
                Kernel::LoopCapture(loop_node) => loop_node.capture_length(),
                Kernel::LoopLayer(layer) => layer.stable_length(),
                _ => None,
            })
    }

    pub fn capture_revision(&self, node: NodeId) -> Option<u64> {
        self.nodes
            .iter()
            .find(|entry| entry.id == node)
            .and_then(|entry| match &entry.kernel {
                Kernel::LoopCapture(loop_node) => Some(loop_node.revision()),
                Kernel::LoopLayer(layer) => Some(layer.revision()),
                _ => None,
            })
    }

    pub fn stable_capture_length(&self, node: NodeId) -> Option<usize> {
        self.nodes
            .iter()
            .find(|entry| entry.id == node)
            .and_then(|entry| match &entry.kernel {
                Kernel::LoopCapture(loop_node) => loop_node.stable_capture_length(),
                Kernel::LoopLayer(layer) => layer.stable_length(),
                _ => None,
            })
    }

    pub fn retrospective_cursor(&self, node: NodeId) -> Option<(usize, usize)> {
        self.nodes
            .iter()
            .find(|entry| entry.id == node)
            .and_then(|entry| match &entry.kernel {
                Kernel::LoopCapture(loop_node) => loop_node.retrospective_cursor(),
                _ => None,
            })
    }

    pub fn begin_capture_staging(&mut self, node: NodeId, requested_frames: usize) -> bool {
        self.nodes
            .iter_mut()
            .find(|entry| entry.id == node)
            .is_some_and(|entry| match &mut entry.kernel {
                Kernel::LoopCapture(loop_node) => {
                    loop_node.begin_staged_snapshot_recent(requested_frames)
                }
                _ => false,
            })
    }

    pub fn capture_capacity(&self, node: NodeId) -> Option<usize> {
        match &self.nodes.iter().find(|entry| entry.id == node)?.kernel {
            Kernel::LoopCapture(capture) => Some(capture.capacity()),
            _ => None,
        }
    }

    pub fn reserve_capture_staging(&mut self, node: NodeId, frames: usize) -> bool {
        self.nodes
            .iter_mut()
            .find(|entry| entry.id == node)
            .is_some_and(|entry| match &mut entry.kernel {
                Kernel::LoopCapture(loop_node) => loop_node.reserve_staging_capacity(frames),
                _ => false,
            })
    }

    pub fn begin_prepared_capture_staging(
        &mut self,
        node: NodeId,
        requested_frames: usize,
    ) -> bool {
        self.nodes
            .iter_mut()
            .find(|entry| entry.id == node)
            .is_some_and(|entry| match &mut entry.kernel {
                Kernel::LoopCapture(loop_node) => {
                    loop_node.begin_prepared_staged_snapshot_recent(requested_frames)
                }
                _ => false,
            })
    }

    pub fn capture_staging_status(&self, node: NodeId) -> Option<bool> {
        self.nodes
            .iter()
            .find(|entry| entry.id == node)
            .and_then(|entry| match &entry.kernel {
                Kernel::LoopCapture(loop_node) => loop_node.staged_status(),
                _ => None,
            })
    }

    /// A bounded copy step between render blocks, including suspended hosts.
    pub fn advance_capture_staging(&mut self, node: NodeId) -> Option<bool> {
        self.nodes
            .iter_mut()
            .find(|entry| entry.id == node)
            .and_then(|entry| match &mut entry.kernel {
                Kernel::LoopCapture(capture) => {
                    capture.advance_staged(128);
                    capture.staged_status()
                }
                _ => None,
            })
    }

    pub fn capture_staged_length(&self, node: NodeId) -> Option<usize> {
        self.nodes
            .iter()
            .find(|entry| entry.id == node)
            .and_then(|entry| match &entry.kernel {
                Kernel::LoopCapture(loop_node) => loop_node.staged_length(),
                _ => None,
            })
    }

    pub fn copy_capture_staged_interleaved(
        &self,
        node: NodeId,
        start_frame: usize,
        output: &mut [f32],
    ) -> usize {
        self.nodes
            .iter()
            .find(|entry| entry.id == node)
            .map_or(0, |entry| match &entry.kernel {
                Kernel::LoopCapture(loop_node) => {
                    loop_node.copy_staged_interleaved(start_frame, output)
                }
                _ => 0,
            })
    }

    pub fn cancel_capture_staging(&mut self, node: NodeId) -> bool {
        self.nodes
            .iter_mut()
            .find(|entry| entry.id == node)
            .is_some_and(|entry| match &mut entry.kernel {
                Kernel::LoopCapture(loop_node) => {
                    loop_node.cancel_staged();
                    true
                }
                _ => false,
            })
    }

    /// Move a frozen capture buffer into the instrument. The caller has already
    /// exported its project asset; held notes retain the previous shared PCM.
    pub fn publish_staged_capture_to_instrument(
        &mut self,
        capture: NodeId,
        instrument: NodeId,
    ) -> bool {
        if capture == instrument || !self.accepts_sample_instrument(instrument) {
            return false;
        }
        let Some(stereo) = self
            .nodes
            .iter_mut()
            .find(|entry| entry.id == capture)
            .and_then(|entry| match &mut entry.kernel {
                Kernel::LoopCapture(loop_node) => loop_node.take_staged(),
                _ => None,
            })
        else {
            return false;
        };
        self.nodes
            .iter_mut()
            .find(|entry| entry.id == instrument)
            .is_some_and(|entry| match &mut entry.kernel {
                Kernel::SampleInstrument(player) => player.publish_stereo(stereo, self.sample_rate),
                _ => false,
            })
    }

    pub fn accepts_sample_instrument(&self, node: NodeId) -> bool {
        self.nodes
            .iter()
            .any(|entry| entry.id == node && matches!(entry.kernel, Kernel::SampleInstrument(_)))
    }

    pub fn accepts_sample_region(&self, node: NodeId) -> bool {
        self.nodes
            .iter()
            .any(|entry| entry.id == node && matches!(entry.kernel, Kernel::SampleRegion(_)))
    }

    /// Switch one public Sample Region to an already validated source between
    /// render calls. Other regions may then share the same prepared PCM.
    pub fn publish_validated_sample_to_region(
        &mut self,
        node: NodeId,
        source: ValidatedStereo,
    ) -> bool {
        self.nodes
            .iter_mut()
            .find(|entry| entry.id == node)
            .is_some_and(|entry| match &mut entry.kernel {
                Kernel::SampleRegion(player) => {
                    drop(player.replace_prepared(&source.prepare()));
                    true
                }
                _ => false,
            })
    }

    /// Publish already prepared PCM without restarting voices that use the
    /// previous source. The caller owns the complete buffer off process().
    pub fn publish_prepared_sample_to_instrument(
        &mut self,
        instrument: NodeId,
        stereo: Vec<f32>,
        source_rate: f32,
    ) -> bool {
        self.nodes
            .iter_mut()
            .find(|entry| entry.id == instrument)
            .is_some_and(|entry| match &mut entry.kernel {
                Kernel::SampleInstrument(player) => player.publish_stereo(stereo, source_rate),
                _ => false,
            })
    }

    /// Publish a source whose complete PCM was validated in bounded control
    /// steps. The final switch does not scan the full file on the render thread.
    pub fn publish_validated_sample_to_instrument(
        &mut self,
        instrument: NodeId,
        source: ValidatedStereo,
    ) -> bool {
        self.nodes
            .iter_mut()
            .find(|entry| entry.id == instrument)
            .is_some_and(|entry| match &mut entry.kernel {
                Kernel::SampleInstrument(player) => player.publish_validated(source),
                _ => false,
            })
    }

    pub fn copy_capture_interleaved(
        &self,
        node: NodeId,
        start_frame: usize,
        output: &mut [f32],
    ) -> usize {
        self.nodes
            .iter()
            .find(|entry| entry.id == node)
            .map_or(0, |entry| match &entry.kernel {
                Kernel::LoopCapture(loop_node) => {
                    loop_node.copy_capture_interleaved(start_frame, output)
                }
                Kernel::LoopLayer(layer) => layer.copy_interleaved(start_frame, output),
                _ => 0,
            })
    }

    /// Publish a stopped capture to a sample instrument between process calls.
    /// The source ring is copied once; held notes retain their previous PCM.
    pub fn publish_capture_to_instrument(&mut self, capture: NodeId, instrument: NodeId) -> bool {
        if capture == instrument
            || !self.nodes.iter().any(|entry| {
                entry.id == instrument && matches!(entry.kernel, Kernel::SampleInstrument(_))
            })
        {
            return false;
        }
        let Some(frames) = self.capture_length(capture).filter(|frames| *frames > 0) else {
            return false;
        };
        let mut stereo = vec![0.0; frames * 2];
        if self.copy_capture_interleaved(capture, 0, &mut stereo) != frames {
            return false;
        }
        self.nodes
            .iter_mut()
            .find(|entry| entry.id == instrument)
            .is_some_and(|entry| match &mut entry.kernel {
                Kernel::SampleInstrument(player) => player.publish_stereo(stereo, self.sample_rate),
                _ => false,
            })
    }

    /// Read an actual DSP target, rather than reconstructing an accepted value
    /// in a host. Unsupported target introspection is explicit.
    pub fn parameter_target(&self, node: NodeId, parameter: u32) -> Option<f32> {
        let entry = self.nodes.iter().find(|entry| entry.id == node)?;
        if let Some(slot) = entry.parameter_port_slot(parameter) {
            if entry.sources[entry.signal_inputs + slot].is_some() {
                return Some(entry.parameter_ports[slot].1);
            }
        }
        entry.kernel.target_parameter(parameter)
    }
}
