use super::*;

impl ExecutionPlan {
    pub fn set_parameter(&mut self, node: NodeId, parameter: u32, value: f32) -> bool {
        let Some(index) = self.nodes.iter().position(|entry| entry.id == node) else {
            return false;
        };
        if value.is_finite() {
            if let Some(slot) = self.nodes[index].parameter_port_slot(parameter) {
                self.nodes[index].parameter_ports[slot].1 = value;
            }
        }
        if let Kernel::MidiTranspose(effect) = &mut self.nodes[index].kernel {
            if parameter != 0 || !value.is_finite() {
                return false;
            }
            let mut out = [EventKind::AllNotesOff; MAX_OUTPUT_EVENTS];
            let count = effect.set_semitones(value, &mut out);
            self.record_midi_effect(index, None, &out[..count], 0);
            self.route_midi_outputs(index, &out[..count], 0);
            true
        } else if let Kernel::MidiNoteFilter(effect) = &mut self.nodes[index].kernel {
            let mut out = [EventKind::AllNotesOff; MAX_OUTPUT_EVENTS];
            let Some(count) = effect.set_parameter(parameter, value, &mut out) else {
                return false;
            };
            self.record_midi_effect(index, None, &out[..count], 0);
            self.route_midi_outputs(index, &out[..count], 0);
            true
        } else if let Kernel::MidiScaleQuantizer(effect) = &mut self.nodes[index].kernel {
            let mut out = [EventKind::AllNotesOff; MAX_OUTPUT_EVENTS];
            let Some(count) = effect.set_parameter(parameter, value, &mut out) else {
                return false;
            };
            self.record_midi_effect(index, None, &out[..count], 0);
            self.route_midi_outputs(index, &out[..count], 0);
            true
        } else if let Kernel::MidiVelocityMapper(effect) = &mut self.nodes[index].kernel {
            let mut out = [EventKind::AllNotesOff; MAX_OUTPUT_EVENTS];
            let Some(count) = effect.set_parameter(parameter, value, &mut out) else {
                return false;
            };
            self.record_midi_effect(index, None, &out[..count], 0);
            self.route_midi_outputs(index, &out[..count], 0);
            true
        } else if let Kernel::MidiSwitch(effect) = &mut self.nodes[index].kernel {
            let mut out = [EventKind::AllNotesOff; MAX_OUTPUT_EVENTS];
            let Some(count) = effect.set_parameter(parameter, value, &mut out) else {
                return false;
            };
            self.record_midi_effect(index, None, &out[..count], 0);
            self.route_midi_outputs(index, &out[..count], 0);
            true
        } else if let Kernel::MidiArpeggiator(effect) = &mut self.nodes[index].kernel {
            let mut out = [EventKind::AllNotesOff; MAX_OUTPUT_EVENTS];
            let Some(count) = effect.set_parameter(parameter, value, self.frame_clock, &mut out)
            else {
                return false;
            };
            self.record_midi_effect(index, None, &out[..count], 0);
            self.route_midi_outputs(index, &out[..count], 0);
            true
        } else {
            self.nodes[index].kernel.set_parameter(parameter, value)
        }
    }

    /// Traverse the prepared MIDI graph without allocating in the audio callback.
    pub(super) fn record_midi_effect(
        &mut self,
        index: usize,
        input: Option<EventKind>,
        events: &[EventKind],
        offset: usize,
    ) {
        if events.is_empty() {
            if let Some(kind @ (EventKind::NoteOn { .. } | EventKind::NoteOff { .. })) = input {
                self.push_midi_trace(index, kind, false, offset);
            }
        } else {
            for &kind in events {
                self.push_midi_trace(index, kind, true, offset);
            }
        }
    }

    fn push_midi_trace(&mut self, index: usize, kind: EventKind, emitted: bool, offset: usize) {
        self.midi_trace_sequence = self.midi_trace_sequence.wrapping_add(1);
        self.midi_trace[self.midi_trace_write] = Some(MidiTraceEntry {
            sequence: self.midi_trace_sequence,
            node: self.nodes[index].id,
            offset,
            kind,
            emitted,
        });
        self.midi_trace_write = (self.midi_trace_write + 1) % MIDI_TRACE_CAPACITY;
        self.midi_trace_count = (self.midi_trace_count + 1).min(MIDI_TRACE_CAPACITY);
    }

    pub(super) fn route_midi_outputs(&mut self, source: usize, events: &[EventKind], offset: usize) {
        self.midi_stack.clear();
        self.push_midi_children(source, events);
        while let Some((index, input_port, event)) = self.midi_stack.pop() {
            let mut out = [EventKind::AllNotesOff; MAX_OUTPUT_EVENTS];
            let now = self.frame_clock.saturating_add(offset as u64);
            let count = match &mut self.nodes[index].kernel {
                Kernel::MidiInput => {
                    out[0] = event;
                    1
                }
                Kernel::MidiTranspose(effect) => effect.handle(event, &mut out),
                Kernel::MidiNoteFilter(effect) => effect.handle(event, &mut out),
                Kernel::MidiScaleQuantizer(effect) => effect.handle(event, &mut out),
                Kernel::MidiVelocityMapper(effect) => effect.handle(event, &mut out),
                Kernel::MidiArpeggiator(effect) => effect.handle(event, now, &mut out),
                Kernel::MidiSwitch(effect) => effect.handle(input_port, event, &mut out),
                kernel => {
                    kernel.send_event(event);
                    0
                }
            };
            if matches!(
                &self.nodes[index].kernel,
                Kernel::MidiTranspose(_)
                    | Kernel::MidiNoteFilter(_)
                    | Kernel::MidiScaleQuantizer(_)
                    | Kernel::MidiVelocityMapper(_)
                    | Kernel::MidiSwitch(_)
            ) {
                self.record_midi_effect(index, Some(event), &out[..count], offset);
            } else if matches!(&self.nodes[index].kernel, Kernel::MidiArpeggiator(_)) && count > 0 {
                self.record_midi_effect(index, None, &out[..count], offset);
            }
            self.push_midi_children(index, &out[..count]);
        }
    }

    fn push_midi_children(&mut self, source: usize, events: &[EventKind]) {
        for event in events.iter().rev() {
            for index in (source + 1..self.nodes.len()).rev() {
                let child = &self.nodes[index];
                if !child.active {
                    continue;
                }
                for (input_port, (signal, input)) in
                    child.input_signals.iter().zip(&child.sources).enumerate()
                {
                    if *signal == SignalKind::Midi && *input == Some((source, 0)) {
                        debug_assert!(self.midi_stack.len() < self.midi_stack.capacity());
                        self.midi_stack.push((index, input_port, *event));
                    }
                }
            }
        }
    }

    pub(super) fn dispatch_event(&mut self, target: NodeId, event: EventKind, offset: usize) {
        let index = self
            .nodes
            .iter()
            .position(|node| node.id == target)
            .unwrap();
        let mut out = [EventKind::AllNotesOff; MAX_OUTPUT_EVENTS];
        let now = self.frame_clock.saturating_add(offset as u64);
        let count = match &mut self.nodes[index].kernel {
            Kernel::MidiInput => {
                out[0] = event;
                1
            }
            Kernel::MidiTranspose(effect) => effect.handle(event, &mut out),
            Kernel::MidiNoteFilter(effect) => effect.handle(event, &mut out),
            Kernel::MidiScaleQuantizer(effect) => effect.handle(event, &mut out),
            Kernel::MidiVelocityMapper(effect) => effect.handle(event, &mut out),
            Kernel::MidiArpeggiator(effect) => effect.handle(event, now, &mut out),
            Kernel::MidiSwitch(effect) => effect.handle(0, event, &mut out),
            kernel => {
                kernel.send_event(event);
                0
            }
        };
        if matches!(
            &self.nodes[index].kernel,
            Kernel::MidiTranspose(_)
                | Kernel::MidiNoteFilter(_)
                | Kernel::MidiScaleQuantizer(_)
                | Kernel::MidiVelocityMapper(_)
                | Kernel::MidiSwitch(_)
        ) {
            self.record_midi_effect(index, Some(event), &out[..count], offset);
        } else if matches!(&self.nodes[index].kernel, Kernel::MidiArpeggiator(_)) && count > 0 {
            self.record_midi_effect(index, None, &out[..count], offset);
        }
        self.route_midi_outputs(index, &out[..count], offset);
    }

    /// Replace decoded sample storage between process calls. No decoding or allocation in process.
    pub fn load_sample_stereo(&mut self, node: NodeId, stereo: Vec<f32>, source_rate: f32) -> bool {
        #[cfg(feature = "pack-looper")]
        let sample_rate = self.sample_rate;
        self.nodes
            .iter_mut()
            .find(|entry| entry.id == node)
            .is_some_and(|entry| match &mut entry.kernel {
                #[cfg(feature = "pack-sampler")]
                Kernel::SampleRegion(player) => player.load_stereo(stereo, source_rate),
                #[cfg(feature = "pack-sampler")]
                Kernel::SampleInstrument(instrument) => instrument.load_stereo(stereo, source_rate),
                #[cfg(feature = "pack-spectral")]
                Kernel::MainVoiceBank(bank) => bank.load_stereo(stereo, source_rate),
                #[cfg(feature = "pack-spectral")]
                Kernel::Granulator(granulator) => granulator.load_stereo(stereo, source_rate),
                #[cfg(feature = "pack-looper")]
                Kernel::LoopCapture(loop_node) => {
                    loop_node.load_stereo(stereo, source_rate, sample_rate)
                }
                #[cfg(feature = "pack-looper")]
                Kernel::LoopLayer(layer) => layer.load_stereo(stereo, source_rate, sample_rate),
                // Pack/custom nodes (e.g. a dynamically loaded granulator/sampler/looper) take
                // the same stereo PCM through the typed resource port.
                Kernel::Custom { node, .. } => node.receive_resource(
                    0,
                    manifold_node::resource::STEREO_PCM,
                    &[source_rate],
                    &stereo,
                ),
                _ => false,
            })
    }

    /// Deliver a typed resource to a custom/pack node between process calls.
    pub fn load_node_resource(
        &mut self,
        node: NodeId,
        slot: u32,
        kind: u32,
        meta: &[f32],
        data: &[f32],
    ) -> bool {
        self.nodes
            .iter_mut()
            .find(|entry| entry.id == node)
            .is_some_and(|entry| match &mut entry.kernel {
                Kernel::Custom { node, .. } => node.receive_resource(slot, kind, meta, data),
                _ => false,
            })
    }

    /// Apply a node-defined command to a custom/pack node between process calls.
    pub fn apply_node_command(&mut self, node: NodeId, opcode: u32, args: &[f32]) -> bool {
        self.nodes
            .iter_mut()
            .find(|entry| entry.id == node)
            .is_some_and(|entry| match &mut entry.kernel {
                Kernel::Custom { node, .. } => node.apply_command(opcode, args),
                _ => false,
            })
    }

    /// Export a typed resource (or probe `(total_meta, total_data)` when both
    /// output slices are empty) from a custom/pack node between process calls.
    pub fn export_node_resource(
        &self,
        node: NodeId,
        slot: u32,
        kind: u32,
        offset: u32,
        meta_out: &mut [f32],
        data_out: &mut [f32],
    ) -> Option<(usize, usize)> {
        self.nodes
            .iter()
            .find(|entry| entry.id == node)
            .and_then(|entry| match &entry.kernel {
                Kernel::Custom { node, .. } => {
                    node.export_resource(slot, kind, offset, meta_out, data_out)
                }
                _ => None,
            })
    }

    /// Bind another prepared SampleRegion to the same PCM allocation. This is
    /// a control-thread preparation operation; each player keeps its own cursor.
    #[cfg(feature = "pack-sampler")]
    pub fn share_sample_region(&mut self, source: NodeId, target: NodeId) -> bool {
        if source == target {
            return false;
        }
        let prepared = self
            .nodes
            .iter()
            .find(|entry| entry.id == source)
            .and_then(|entry| match &entry.kernel {
                Kernel::SampleRegion(player) => player.prepared_source(),
                _ => None,
            });
        let Some(prepared) = prepared else {
            return false;
        };
        self.nodes
            .iter_mut()
            .find(|entry| entry.id == target)
            .is_some_and(|entry| {
                if let Kernel::SampleRegion(player) = &mut entry.kernel {
                    drop(player.replace_prepared(&prepared));
                    true
                } else {
                    false
                }
            })
    }

    /// Atomically replace a prepared sine bank's fixed partial target between blocks.
    #[cfg(feature = "pack-spectral")]
    pub fn load_partials(&mut self, node: NodeId, partials: PartialSet) -> bool {
        self.load_partials_target(node, 0, partials)
    }

    #[cfg(feature = "pack-spectral")]
    pub fn load_partials_target(
        &mut self,
        node: NodeId,
        target: u32,
        partials: PartialSet,
    ) -> bool {
        self.nodes
            .iter_mut()
            .find(|entry| entry.id == node)
            .is_some_and(|entry| match &mut entry.kernel {
                Kernel::SineBank(bank) if target == 0 => bank.load_partials(partials),
                Kernel::MainVoiceBank(bank) => bank.load_partials(target, partials),
                Kernel::PartialSource(node) if target == 0 => node.load(partials),
                Kernel::TemporalResynth(node) => node.load_frame(target as usize, partials),
                _ => false,
            })
    }

    /// Install prepared Main source spectra between process calls. Each voice
    /// then follows its own sample playhead through the shared target table.
    #[cfg(feature = "pack-spectral")]
    pub fn load_main_temporal_targets(&mut self, node: NodeId, targets: Vec<PartialSet>) -> bool {
        self.nodes
            .iter_mut()
            .find(|entry| entry.id == node)
            .is_some_and(|entry| match &mut entry.kernel {
                Kernel::MainVoiceBank(bank) => bank.load_temporal_source_targets(targets),
                _ => false,
            })
    }

    #[cfg(feature = "pack-spectral")]
    pub fn load_main_temporal_frames(
        &mut self,
        node: NodeId,
        frames: Vec<TemporalFrame>,
        recipe: MainTemporalRecipe,
    ) -> bool {
        self.nodes
            .iter_mut()
            .find(|entry| entry.id == node)
            .is_some_and(|entry| match &mut entry.kernel {
                Kernel::MainVoiceBank(bank) => bank.load_temporal_source_frames(frames, recipe),
                _ => false,
            })
    }

    #[cfg(feature = "pack-spectral")]
    pub fn clear_main_temporal_targets(&mut self, node: NodeId) -> bool {
        self.nodes
            .iter_mut()
            .find(|entry| entry.id == node)
            .is_some_and(|entry| match &mut entry.kernel {
                Kernel::MainVoiceBank(bank) => {
                    bank.clear_temporal_source_targets();
                    true
                }
                _ => false,
            })
    }

    #[cfg(feature = "pack-spectral")]
    pub fn set_main_temporal_speed(&mut self, node: NodeId, speed: f32) -> bool {
        self.nodes
            .iter_mut()
            .find(|entry| entry.id == node)
            .is_some_and(|entry| match &mut entry.kernel {
                Kernel::MainVoiceBank(bank) => bank.set_temporal_speed(speed),
                _ => false,
            })
    }

    /// Events must be ordered by offset. All targets and offsets are checked before processing.
    pub fn process_with_events(
        &mut self,
        input: [&[f32]; 2],
        output: [&mut [f32]; 2],
        events: &[TimedEvent],
    ) -> Result<(), EventError> {
        self.process_with_events_sidechain(input, None, output, events)
    }

    /// An optional independent stereo bus. Missing sidechain input is silence.
    pub fn process_with_events_sidechain(
        &mut self,
        input: [&[f32]; 2],
        sidechain: Option<[&[f32]; 2]>,
        output: [&mut [f32]; 2],
        events: &[TimedEvent],
    ) -> Result<(), EventError> {
        let frames = input[0].len();
        if let Some([left, right]) = sidechain {
            assert_eq!(left.len(), frames);
            assert_eq!(right.len(), frames);
        }
        self.validate_events(events, frames)?;
        let [left_in, right_in] = input;
        let [left_out, right_out] = output;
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
                    [&left_in[position..at], &right_in[position..at]],
                    sidechain.map(|[left, right]| [&left[position..at], &right[position..at]]),
                    Some([&mut left_out[position..at], &mut right_out[position..at]]),
                    None,
                    0,
                    at - position,
                );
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

    /// Validate the whole host event queue before a split block changes output.
    pub fn validate_events(&self, events: &[TimedEvent], frames: usize) -> Result<(), EventError> {
        let mut previous_offset = 0;
        for event in events {
            if event.offset >= frames {
                return Err(EventError::OffsetOutOfRange);
            }
            if event.offset < previous_offset {
                return Err(EventError::Unsorted);
            }
            if !self
                .nodes
                .iter()
                .any(|node| node.id == event.node && node.kernel.accepts_events())
            {
                return Err(EventError::UnknownTarget);
            }
            previous_offset = event.offset;
        }
        Ok(())
    }

    /// `frames` may be smaller than prepared capacity. Buffers are planar stereo.
    pub fn process(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        self.process_with_events(input, output, &[])
            .expect("empty event list is valid");
    }

    pub fn process_with_sidechain(
        &mut self,
        input: [&[f32]; 2],
        sidechain: [&[f32]; 2],
        output: [&mut [f32]; 2],
    ) {
        self.process_with_events_sidechain(input, Some(sidechain), output, &[])
            .expect("empty event list is valid");
    }

    pub(super) fn next_arpeggiator_deadline(&self) -> Option<u64> {
        self.nodes
            .iter()
            .filter(|node| node.active)
            .filter_map(|node| match &node.kernel {
                Kernel::MidiArpeggiator(arp) => arp.next_deadline(),
                _ => None,
            })
            .min()
    }

    pub(super) fn fire_due_arpeggiators(&mut self, offset: usize) {
        let now = self.frame_clock.saturating_add(offset as u64);
        for index in 0..self.nodes.len() {
            if !self.nodes[index].active {
                continue;
            }
            let mut out = [EventKind::AllNotesOff; MAX_OUTPUT_EVENTS];
            let count = match &mut self.nodes[index].kernel {
                Kernel::MidiArpeggiator(arp)
                    if arp.next_deadline().is_some_and(|deadline| deadline <= now) =>
                {
                    arp.fire_due(now, &mut out)
                }
                _ => 0,
            };
            if count > 0 {
                self.record_midi_effect(index, None, &out[..count], offset);
                self.route_midi_outputs(index, &out[..count], offset);
            }
        }
    }

    pub(super) fn render_audio_span(
        &mut self,
        input: [&[f32]; 2],
        sidechain: Option<[&[f32]; 2]>,
        output: Option<[&mut [f32]; 2]>,
        io_input: Option<&InputBuffers<'_, '_, '_>>,
        input_offset: usize,
        frames: usize,
    ) {
        assert!(frames <= self.max_frames);
        for index in 0..self.nodes.len() {
            if !self.nodes[index].active {
                continue;
            }
            if matches!(self.nodes[index].kernel, Kernel::CvFeedback) {
                // Copy the source's previous-span output; it may sit anywhere
                // in the order. The scratch swap allocates nothing.
                let mut scratch = std::mem::take(&mut self.nodes[index].scratch);
                match self.nodes[index].sources[0] {
                    Some((source, output_port)) => {
                        let buffer = if output_port == 0 {
                            &self.nodes[source].scratch
                        } else {
                            &self.nodes[source].additional_outputs[output_port - 1]
                        };
                        scratch[..frames].copy_from_slice(&buffer[..frames]);
                        scratch[self.max_frames..self.max_frames + frames]
                            .copy_from_slice(&buffer[self.max_frames..self.max_frames + frames]);
                    }
                    None => {
                        scratch[..frames].fill(0.0);
                        scratch[self.max_frames..self.max_frames + frames].fill(0.0);
                    }
                }
                self.nodes[index].scratch = scratch;
                continue;
            }
            let (previous, current_and_later) = self.nodes.split_at_mut(index);
            let current = &mut current_and_later[0];
            // Block-rate parameter modulation: the first frame of each plugged
            // control source becomes the parameter value for this span.
            for slot in 0..current.modulated.len() {
                let port_index = current.modulated[slot];
                let Some((source, output_port)) = current.sources[current.signal_inputs + port_index]
                else {
                    continue;
                };
                let buffer = if output_port == 0 {
                    &previous[source].scratch
                } else {
                    &previous[source].additional_outputs[output_port - 1]
                };
                let value = buffer[0];
                let id = current.parameter_ports[port_index].0;
                current.kernel.set_parameter(id, value);
            }
            let host_input = if let Some(buses) = io_input {
                current.host_input.unwrap_or([None; 2]).map(|route| {
                    route
                        .and_then(|r| buses.channel(r, &self.io.as_ref().unwrap().input_offsets))
                        .map(|samples| &samples[input_offset..input_offset + frames])
                        .unwrap_or(&self.silence[..frames])
                })
            } else if matches!(current.kernel, Kernel::InputSidechain) {
                sidechain.unwrap_or([&self.silence[..frames]; 2])
            } else {
                input
            };
            let source = |port: usize, channel: usize| -> &[f32] {
                current.sources[port]
                    .map(|(source, output_port)| {
                        let buffer = if output_port == 0 {
                            &previous[source].scratch
                        } else {
                            &previous[source].additional_outputs[output_port - 1]
                        };
                        &buffer[channel * self.max_frames..channel * self.max_frames + frames]
                    })
                    .unwrap_or(
                        &self.silence
                            [channel * self.max_frames..channel * self.max_frames + frames],
                    )
            };
            // A `partials` input reads the set its producer published this
            // block together with the producer's revision, so a consumer only
            // reloads when the set changed.
            #[cfg(feature = "pack-spectral")]
            let partial_source = |port: usize| -> Option<(u64, PartialSet)> {
                current.sources[port].map(|(source, output_port)| {
                    if output_port == 0 {
                        (
                            previous[source].partial_revision,
                            unpack_partial_set_wire(&previous[source].partial_output),
                        )
                    } else {
                        let slice = &previous[source].additional_outputs[output_port - 1]
                            [..crate::PARTIALS_BLOCK_FLOATS];
                        let mut buf = [0.0f32; crate::PARTIALS_BLOCK_FLOATS];
                        buf.copy_from_slice(slice);
                        (previous[source].partial_revision, unpack_partial_set_wire(&buf))
                    }
                })
            };
            #[cfg(feature = "pack-spectral")]
            let mut published: Option<PartialSet> = None;
            let (left, right) = current.scratch.split_at_mut(self.max_frames);
            let left = &mut left[..frames];
            let right = &mut right[..frames];
            match &mut current.kernel {
                Kernel::MidiInput
                | Kernel::MidiTranspose(_)
                | Kernel::MidiNoteFilter(_)
                | Kernel::MidiArpeggiator(_)
                | Kernel::MidiScaleQuantizer(_)
                | Kernel::MidiVelocityMapper(_)
                | Kernel::MidiSwitch(_) => {
                    left.fill(0.0);
                    right.fill(0.0);
                }
                Kernel::InputRaw => {
                    left.copy_from_slice(host_input[0]);
                    right.copy_from_slice(host_input[1]);
                }
                Kernel::InputSidechain => {
                    left.copy_from_slice(host_input[0]);
                    right.copy_from_slice(host_input[1]);
                }
                Kernel::InputMonitor { gain } => {
                    for frame in 0..frames {
                        left[frame] = host_input[0][frame] * *gain;
                        right[frame] = host_input[1][frame] * *gain;
                    }
                }
                Kernel::Constant { value } => {
                    left.fill(*value);
                    right.fill(*value);
                }
                Kernel::Gain {
                    target,
                    current,
                    smoothing,
                    muted,
                } => {
                    let from_left = source(0, 0);
                    let from_right = source(0, 1);
                    let requested = if *muted { 0.0 } else { *target };
                    for frame in 0..frames {
                        let next = *current + (requested - *current) * *smoothing;
                        // At f32 precision the exponential step can round back
                        // to current forever. Finish at the authored target.
                        *current = if next == *current { requested } else { next };
                        left[frame] = from_left[frame] * *current;
                        right[frame] = from_right[frame] * *current;
                    }
                }
                Kernel::FixedGain { gain } => {
                    let from_left = source(0, 0);
                    let from_right = source(0, 1);
                    for frame in 0..frames {
                        left[frame] = from_left[frame] * *gain;
                        right[frame] = from_right[frame] * *gain;
                    }
                }
                Kernel::Sum2 { gain_a, gain_b } => {
                    for channel in 0..2 {
                        let a = source(0, channel);
                        let b = source(1, channel);
                        let to = if channel == 0 {
                            &mut *left
                        } else {
                            &mut *right
                        };
                        for frame in 0..frames {
                            to[frame] = a[frame] * *gain_a + b[frame] * *gain_b;
                        }
                    }
                }
                Kernel::LinearBlend { mix } => {
                    for channel in 0..2 {
                        let a = source(0, channel);
                        let b = source(1, channel);
                        let to = if channel == 0 {
                            &mut *left
                        } else {
                            &mut *right
                        };
                        for frame in 0..frames {
                            to[frame] = a[frame] * (1.0 - *mix) + b[frame] * *mix;
                        }
                    }
                }
                Kernel::Crossfader(state) => {
                    let a_left = source(0, 0);
                    let a_right = source(0, 1);
                    let b_left = source(1, 0);
                    let b_right = source(1, 1);
                    for frame in 0..frames {
                        for index in 0..3 {
                            state.current[index] +=
                                (state.target[index] - state.current[index]) * state.smoothing;
                        }
                        let t = (0.5 * (state.current[0] + 1.0)).clamp(0.0, 1.0);
                        let linear_a = 1.0 - t;
                        let linear_b = t;
                        let power_a = (0.5 * std::f32::consts::PI * t).cos();
                        let power_b = (0.5 * std::f32::consts::PI * t).sin();
                        let curve = state.current[1].clamp(0.0, 1.0);
                        let gain_a = linear_a * (1.0 - curve) + power_a * curve;
                        let gain_b = linear_b * (1.0 - curve) + power_b * curve;
                        let mix = state.current[2];
                        let dry = 1.0 - mix;
                        left[frame] = a_left[frame] * dry
                            + (a_left[frame] * gain_a + b_left[frame] * gain_b) * mix;
                        right[frame] = a_right[frame] * dry
                            + (a_right[frame] * gain_a + b_right[frame] * gain_b) * mix;
                    }
                }
                Kernel::Mixer(state) => {
                    for frame in 0..frames {
                        let mut out_left = 0.0;
                        let mut out_right = 0.0;
                        for bus in 0..state.gains.len() {
                            state.gains[bus] +=
                                (state.target_gains[bus] - state.gains[bus]) * state.smoothing;
                            state.pans[bus] +=
                                (state.target_pans[bus] - state.pans[bus]) * state.smoothing;
                            let t = 0.5 * (state.pans[bus].clamp(-1.0, 1.0) + 1.0);
                            let pan_left = (0.5 * std::f32::consts::PI * t).cos();
                            let pan_right = (0.5 * std::f32::consts::PI * t).sin();
                            out_left += source(bus, 0)[frame] * state.gains[bus] * pan_left;
                            out_right += source(bus, 1)[frame] * state.gains[bus] * pan_right;
                        }
                        state.master += (state.target_master - state.master) * state.smoothing;
                        left[frame] = out_left * state.master;
                        right[frame] = out_right * state.master;
                    }
                }
                Kernel::Svf(filter) => {
                    filter.process_planar([source(0, 0), source(0, 1)], [left, right])
                }
                Kernel::ModulatedSvf { filter, depth_hz } => filter.process_planar_with_cv(
                    [source(0, 0), source(0, 1)],
                    [left, right],
                    Some(source(1, 0)),
                    *depth_hz,
                ),
                Kernel::Slew(slew) => {
                    slew.process_planar([source(0, 0), source(0, 1)], [left, right])
                }
                Kernel::AttenuverterBias(control) => {
                    let cv = source(0, 0);
                    for frame in 0..frames {
                        let value = control.process_sample(cv[frame]);
                        left[frame] = value;
                        right[frame] = value;
                    }
                }
                Kernel::SampleHold(control) => {
                    let cv = source(0, 0);
                    let trigger = source(1, 0);
                    for frame in 0..frames {
                        let value = control.process_sample(cv[frame], trigger[frame]);
                        left[frame] = value;
                        right[frame] = value;
                    }
                }
                Kernel::CvMix(control) => {
                    let inputs = [source(0, 0), source(1, 0), source(2, 0), source(3, 0)];
                    for frame in 0..frames {
                        let value = control.process_sample([
                            inputs[0][frame],
                            inputs[1][frame],
                            inputs[2][frame],
                            inputs[3][frame],
                        ]);
                        left[frame] = value;
                        right[frame] = value;
                    }
                }
                Kernel::CvCompare(control) => {
                    // Legacy comparison advances once per control tick. In the graph,
                    // the audio block is that tick, so a two-tick pulse spans two blocks.
                    let input = source(0, 0);
                    let (gate, trigger) = if let Some(&last) = input.last() {
                        control.process(last)
                    } else {
                        (control.gate(), control.trigger())
                    };
                    left.fill(gate);
                    right.fill(gate);
                    let (trigger_left, trigger_right) =
                        current.additional_outputs[0].split_at_mut(self.max_frames);
                    trigger_left[..frames].fill(trigger);
                    trigger_right[..frames].fill(trigger);
                }
                Kernel::CvRange(control) => {
                    let input = source(0, 0);
                    let value = input
                        .last()
                        .map_or(control.output(), |&last| control.process(last));
                    left.fill(value);
                    right.fill(value);
                }
                #[cfg(feature = "pack-looper")]
                Kernel::LoopLayer(node) => {
                    node.begin_block();
                    let (in_l, in_r) = (source(0, 0), source(0, 1));
                    let (commit, play, stop, clear) =
                        (source(1, 0), source(2, 0), source(3, 0), source(4, 0));
                    let (position, rest) = current.additional_outputs.split_at_mut(1);
                    let (bars, playing) = rest.split_at_mut(1);
                    let (position_left, position_right) = position[0].split_at_mut(self.max_frames);
                    let (bars_left, bars_right) = bars[0].split_at_mut(self.max_frames);
                    let (playing_left, playing_right) = playing[0].split_at_mut(self.max_frames);
                    for frame in 0..frames {
                        let out = node.process_sample(
                            [in_l[frame], in_r[frame]],
                            commit[frame],
                            play[frame],
                            stop[frame],
                            clear[frame],
                        );
                        left[frame] = out[0];
                        right[frame] = out[1];
                        let position = node.meter(0).unwrap_or(0.0);
                        position_left[frame] = position;
                        position_right[frame] = position;
                        let loop_bars = node.meter(1).unwrap_or(0.0);
                        bars_left[frame] = loop_bars;
                        bars_right[frame] = loop_bars;
                        let is_playing = node.meter(2).unwrap_or(0.0);
                        playing_left[frame] = is_playing;
                        playing_right[frame] = is_playing;
                    }
                }
                #[cfg(feature = "pack-looper")]
                Kernel::PlaybackGate(gate) => {
                    gate.process_planar(
                        [source(0, 0), source(0, 1)],
                        source(1, 0),
                        [left, right],
                    );
                }
                #[cfg(feature = "pack-looper")]
                Kernel::TransportState(transport) => {
                    let (play, pause, stop) = (source(0, 0), source(1, 0), source(2, 0));
                    let (state, reset) = current.additional_outputs.split_at_mut(1);
                    let (state_left, state_right) = state[0].split_at_mut(self.max_frames);
                    let (reset_left, reset_right) = reset[0].split_at_mut(self.max_frames);
                    for frame in 0..frames {
                        let out = transport.process_sample(play[frame], pause[frame], stop[frame]);
                        left[frame] = out.playing;
                        right[frame] = out.playing;
                        state_left[frame] = out.state;
                        state_right[frame] = out.state;
                        reset_left[frame] = out.reset;
                        reset_right[frame] = out.reset;
                    }
                }
                #[cfg(feature = "pack-looper")]
                Kernel::RecordState(record) => {
                    let (arm, stop) = (source(0, 0), source(1, 0));
                    let (recorded, take) = current.additional_outputs.split_at_mut(1);
                    let (recorded_left, recorded_right) = recorded[0].split_at_mut(self.max_frames);
                    let (take_left, take_right) = take[0].split_at_mut(self.max_frames);
                    for frame in 0..frames {
                        let out = record.process_sample(arm[frame], stop[frame]);
                        left[frame] = out.recording;
                        right[frame] = out.recording;
                        recorded_left[frame] = out.recorded;
                        recorded_right[frame] = out.recorded;
                        take_left[frame] = out.take;
                        take_right[frame] = out.take;
                    }
                }
                #[cfg(feature = "pack-looper")]
                Kernel::RecordModePolicy(policy) => {
                    let out = policy.output();
                    left[..frames].fill(out.infers_tempo);
                    right[..frames].fill(out.infers_tempo);
                    let (retrospective, forward) = current.additional_outputs.split_at_mut(1);
                    let (retro_left, retro_right) = retrospective[0].split_at_mut(self.max_frames);
                    retro_left[..frames].fill(out.retrospective);
                    retro_right[..frames].fill(out.retrospective);
                    let (forward_left, forward_right) = forward[0].split_at_mut(self.max_frames);
                    forward_left[..frames].fill(out.forward);
                    forward_right[..frames].fill(out.forward);
                }
                #[cfg(feature = "pack-looper")]
                Kernel::MusicalQuantizer(node) => {
                    let (take, tempo) = (source(0, 0), source(1, 0));
                    let (bars_left, bars_right) =
                        current.additional_outputs[0].split_at_mut(self.max_frames);
                    for frame in 0..frames {
                        let out = node.process_sample(take[frame], tempo[frame]);
                        left[frame] = out.frames as f32;
                        right[frame] = out.frames as f32;
                        bars_left[frame] = out.bars;
                        bars_right[frame] = out.bars;
                    }
                }
                #[cfg(feature = "pack-looper")]
                Kernel::TempoInference(node) => {
                    let take = source(0, 0);
                    let (bars_left, bars_right) =
                        current.additional_outputs[0].split_at_mut(self.max_frames);
                    for frame in 0..frames {
                        let out = node.process_sample(take[frame]);
                        left[frame] = out.tempo;
                        right[frame] = out.tempo;
                        bars_left[frame] = out.bars;
                        bars_right[frame] = out.bars;
                    }
                }
                Kernel::ControlValue { value } => {
                    left[..frames].fill(*value);
                    right[..frames].fill(*value);
                }
                #[cfg(feature = "pack-fx")]
                Kernel::MidSide(node) => {
                    node.process_planar([source(0, 0), source(0, 1)], [left, right]);
                }
                #[cfg(feature = "pack-fx")]
                Kernel::Comb(node) => {
                    node.process_planar([source(0, 0), source(0, 1)], [left, right]);
                }
                #[cfg(feature = "pack-fx")]
                Kernel::Allpass(node) => {
                    node.process_planar([source(0, 0), source(0, 1)], [left, right]);
                }
                #[cfg(feature = "pack-fx")]
                Kernel::FrequencyShift(node) => {
                    node.process_planar([source(0, 0), source(0, 1)], [left, right]);
                }
                Kernel::CvFeedback => unreachable!("feedback is copied before the kernel match"),
                Kernel::VoiceAllocator(node) => {
                    // Level feedback is read once per span; lanes hold their
                    // values across the span since events land at span starts.
                    for voice in 0..node.voices() {
                        let level = current.sources[1 + voice].map(|_| source(1 + voice, 0)[0]);
                        node.report_level(voice, level);
                    }
                    for voice in 0..node.voices() {
                        let values = node.outputs(voice);
                        for lane in 0..4 {
                            let port = voice * 4 + lane;
                            let (lane_left, lane_right) = if port == 0 {
                                (&mut *left, &mut *right)
                            } else {
                                let (l, r) = current.additional_outputs[port - 1].split_at_mut(self.max_frames);
                                (&mut l[..frames], &mut r[..frames])
                            };
                            lane_left.fill(values[lane]);
                            lane_right.fill(values[lane]);
                        }
                    }
                }
                Kernel::AudioSwitch(node) => {
                    node.process_planar(
                        [source(0, 0), source(0, 1)],
                        [source(1, 0), source(1, 1)],
                        source(2, 0),
                        [left, right],
                    );
                }
                Kernel::CvMath(node) => {
                    let (a, b) = (source(0, 0), source(1, 0));
                    for frame in 0..frames {
                        let out = node.process_sample(a[frame], b[frame]);
                        left[frame] = out;
                        right[frame] = out;
                    }
                }
                Kernel::CvCurve(node) => {
                    let input = source(0, 0);
                    for frame in 0..frames {
                        let out = node.process_sample(input[frame]);
                        left[frame] = out;
                        right[frame] = out;
                    }
                }
                Kernel::CvConvert(node) => {
                    let input = source(0, 0);
                    for frame in 0..frames {
                        let out = node.process_sample(input[frame]);
                        left[frame] = out;
                        right[frame] = out;
                    }
                }
                Kernel::CvSelect(node) => {
                    let inputs = [source(0, 0), source(1, 0), source(2, 0), source(3, 0)];
                    let select = source(SELECT_INPUTS, 0);
                    for frame in 0..frames {
                        let out = node.process_sample(
                            [inputs[0][frame], inputs[1][frame], inputs[2][frame], inputs[3][frame]],
                            select[frame],
                        );
                        left[frame] = out;
                        right[frame] = out;
                    }
                }
                Kernel::Clock(node) => {
                    let (reset, tempo) = (source(0, 0), source(1, 0));
                    let (tick, gate) = current.additional_outputs.split_at_mut(1);
                    let (tick_left, tick_right) = tick[0].split_at_mut(self.max_frames);
                    let (gate_left, gate_right) = gate[0].split_at_mut(self.max_frames);
                    for frame in 0..frames {
                        let out = node.process_sample(reset[frame], tempo[frame]);
                        left[frame] = out.phase;
                        right[frame] = out.phase;
                        tick_left[frame] = out.tick;
                        tick_right[frame] = out.tick;
                        gate_left[frame] = out.gate;
                        gate_right[frame] = out.gate;
                    }
                }
                Kernel::Ramp(node) => {
                    let trigger = source(0, 0);
                    let (done_left, done_right) =
                        current.additional_outputs[0].split_at_mut(self.max_frames);
                    for frame in 0..frames {
                        let out = node.process_sample(trigger[frame]);
                        left[frame] = out.value;
                        right[frame] = out.value;
                        done_left[frame] = out.done;
                        done_right[frame] = out.done;
                    }
                }
                Kernel::EdgeDetector(node) => {
                    let input = source(0, 0);
                    let (fall, state) = current.additional_outputs.split_at_mut(1);
                    let (fall_left, fall_right) = fall[0].split_at_mut(self.max_frames);
                    let (state_left, state_right) = state[0].split_at_mut(self.max_frames);
                    for frame in 0..frames {
                        let out = node.process_sample(input[frame]);
                        left[frame] = out.rise;
                        right[frame] = out.rise;
                        fall_left[frame] = out.fall;
                        fall_right[frame] = out.fall;
                        state_left[frame] = out.state;
                        state_right[frame] = out.state;
                    }
                }
                Kernel::SignalAnalysis(node) => {
                    let (in_l, in_r) = (source(0, 0), source(0, 1));
                    let (peak, rest) = current.additional_outputs.split_at_mut(1);
                    let (pitch, clarity) = rest.split_at_mut(1);
                    let (peak_left, peak_right) = peak[0].split_at_mut(self.max_frames);
                    let (pitch_left, pitch_right) = pitch[0].split_at_mut(self.max_frames);
                    let (clarity_left, clarity_right) = clarity[0].split_at_mut(self.max_frames);
                    for frame in 0..frames {
                        let out = node.process_sample([in_l[frame], in_r[frame]]);
                        left[frame] = out.rms;
                        right[frame] = out.rms;
                        peak_left[frame] = out.peak;
                        peak_right[frame] = out.peak;
                        pitch_left[frame] = out.pitch;
                        pitch_right[frame] = out.pitch;
                        clarity_left[frame] = out.clarity;
                        clarity_right[frame] = out.clarity;
                    }
                }
                #[cfg(feature = "pack-looper")]
                Kernel::ForwardCommitScheduler(node) => {
                    let (arm, clear, tempo) = (source(0, 0), source(1, 0), source(2, 0));
                    let (fire, progress) = current.additional_outputs.split_at_mut(1);
                    let (fire_left, fire_right) = fire[0].split_at_mut(self.max_frames);
                    let (progress_left, progress_right) = progress[0].split_at_mut(self.max_frames);
                    for frame in 0..frames {
                        let out = node.process_sample(arm[frame], clear[frame], tempo[frame]);
                        left[frame] = out.armed;
                        right[frame] = out.armed;
                        fire_left[frame] = out.fire;
                        fire_right[frame] = out.fire;
                        progress_left[frame] = out.progress;
                        progress_right[frame] = out.progress;
                    }
                }
                #[cfg(feature = "pack-fx")]
                Kernel::Distortion(distortion) => {
                    let from_left = source(0, 0);
                    let from_right = source(0, 1);
                    for frame in 0..frames {
                        let value =
                            distortion.process_sample([from_left[frame], from_right[frame]]);
                        left[frame] = value[0];
                        right[frame] = value[1];
                    }
                }
                #[cfg(feature = "pack-fx")]
                Kernel::Compressor(compressor) => {
                    compressor.process_planar([source(0, 0), source(0, 1)], [left, right])
                }
                #[cfg(feature = "pack-fx")]
                Kernel::Limiter(limiter) => {
                    limiter.process_planar([source(0, 0), source(0, 1)], [left, right])
                }
                #[cfg(feature = "pack-fx")]
                Kernel::StereoDelay(delay) => {
                    delay.process_planar([source(0, 0), source(0, 1)], [left, right])
                }
                #[cfg(feature = "pack-fx")]
                Kernel::Phaser(phaser) => {
                    phaser.process_planar([source(0, 0), source(0, 1)], [left, right])
                }
                #[cfg(feature = "pack-fx")]
                Kernel::Chorus(chorus) => {
                    chorus.process_planar([source(0, 0), source(0, 1)], [left, right])
                }
                #[cfg(feature = "pack-spectral")]
                Kernel::Eq8(eq) => eq.process_planar([source(0, 0), source(0, 1)], [left, right]),
                #[cfg(feature = "pack-fx")]
                Kernel::WaveShaper(shaper) => {
                    shaper.process_planar([source(0, 0), source(0, 1)], [left, right])
                }
                #[cfg(feature = "pack-fx")]
                Kernel::StereoWidener(widener) => {
                    widener.process_planar([source(0, 0), source(0, 1)], [left, right])
                }
                #[cfg(feature = "pack-spectral")]
                Kernel::LegacyFilter(filter) => {
                    filter.process_planar([source(0, 0), source(0, 1)], [left, right])
                }
                #[cfg(feature = "pack-fx")]
                Kernel::Reverb(reverb) => {
                    reverb.process_planar([source(0, 0), source(0, 1)], [left, right])
                }
                #[cfg(feature = "pack-fx")]
                Kernel::MultitapDelay(delay) => {
                    delay.process_planar([source(0, 0), source(0, 1)], [left, right])
                }
                Kernel::RingModulator(ring) => {
                    let modulator = current.sources[1].map(|_| [source(1, 0), source(1, 1)]);
                    ring.process_planar([source(0, 0), source(0, 1)], modulator, [left, right])
                }
                Kernel::AudioFm(fm) => {
                    let modulator = current.sources[1].map(|_| [source(1, 0), source(1, 1)]);
                    fm.process_planar([source(0, 0), source(0, 1)], modulator, [left, right])
                }
                Kernel::AudioSync(sync) => {
                    let modulator = current.sources[1].map(|_| [source(1, 0), source(1, 1)]);
                    sync.process_planar([source(0, 0), source(0, 1)], modulator, [left, right])
                }
                #[cfg(feature = "pack-fx")]
                Kernel::TransientShaper(transient) => {
                    transient.process_planar([source(0, 0), source(0, 1)], [left, right])
                }
                #[cfg(feature = "pack-fx")]
                Kernel::BitCrusher(crusher) => {
                    let bus_b = current.sources[1].map(|_| [source(1, 0), source(1, 1)]);
                    crusher.process_planar([source(0, 0), source(0, 1)], bus_b, [left, right])
                }
                #[cfg(feature = "pack-spectral")]
                Kernel::LegacyEq(eq) => {
                    eq.process_planar([source(0, 0), source(0, 1)], [left, right])
                }
                #[cfg(feature = "pack-fx")]
                Kernel::FormantFilter(formant) => {
                    formant.process_planar([source(0, 0), source(0, 1)], [left, right])
                }
                #[cfg(feature = "pack-fx")]
                Kernel::Resonator(resonator) => {
                    resonator.process_planar([source(0, 0), source(0, 1)], [left, right])
                }
                #[cfg(feature = "pack-spectral")]
                Kernel::SineBank(bank) => {
                    if let Some((revision, set)) = partial_source(1) {
                        if revision != current.partial_seen {
                            current.partial_seen = revision;
                            bank.load_partials(set);
                        }
                    }
                    let sync = current.sources[0].map(|_| source(0, 0));
                    bank.process_planar(sync, [left, right])
                }
                #[cfg(feature = "pack-spectral")]
                Kernel::PartialSource(node) => {
                    left.fill(0.0);
                    right.fill(0.0);
                    published = Some(node.output());
                }
                #[cfg(feature = "pack-spectral")]
                Kernel::PartialShape(node) => {
                    left.fill(0.0);
                    right.fill(0.0);
                    let input = partial_source(0).map(|(_, set)| set);
                    published = Some(node.process(input.as_ref()));
                }
                #[cfg(feature = "pack-spectral")]
                Kernel::PartialDrive(node) => {
                    left.fill(0.0);
                    right.fill(0.0);
                    let input = partial_source(0).map(|(_, set)| set);
                    published = Some(node.process(input.as_ref()));
                }
                #[cfg(feature = "pack-spectral")]
                Kernel::PartialMorph(node) => {
                    left.fill(0.0);
                    right.fill(0.0);
                    let a = partial_source(0).map(|(_, set)| set);
                    let b = partial_source(1).map(|(_, set)| set);
                    published = Some(node.process(a.as_ref(), b.as_ref()));
                }
                #[cfg(feature = "pack-spectral")]
                Kernel::TemporalResynth(node) => {
                    left.fill(0.0);
                    right.fill(0.0);
                    let position = current.sources[0].map_or(0.0, |_| source(0, 0)[0]);
                    published = Some(node.process(position));
                }
                Kernel::MidiCv(node) => {
                    node.process(left);
                    right.copy_from_slice(left);
                }
                Kernel::ControlInput(node) => {
                    node.process(left);
                    right.copy_from_slice(left);
                }
                Kernel::LinkClock(node) => {
                    let max_frames = self.max_frames;
                    let (first, rest) = current.additional_outputs.split_at_mut(1);
                    let (second, rest) = rest.split_at_mut(1);
                    let (third, rest) = rest.split_at_mut(1);
                    let (fourth, rest) = rest.split_at_mut(1);
                    let lanes = [
                        first[0].split_at_mut(max_frames),
                        second[0].split_at_mut(max_frames),
                        third[0].split_at_mut(max_frames),
                        fourth[0].split_at_mut(max_frames),
                        rest[0].split_at_mut(max_frames),
                    ];
                    for frame in 0..frames {
                        let out = node.process_sample();
                        left[frame] = out.phase;
                        right[frame] = out.phase;
                        for (lane, value) in
                            [out.beat, out.bar, out.gate, out.tempo, out.playing].into_iter().enumerate()
                        {
                            lanes[lane].0[frame] = value;
                            lanes[lane].1[frame] = value;
                        }
                    }
                }
                Kernel::Keytrack(node) => {
                    let pitch = current.sources[0].map_or(0.0, |_| source(0, 0)[0]);
                    let values = node.outputs(pitch);
                    left.fill(values[0]);
                    right.fill(values[0]);
                    for lane in 1..3 {
                        let (l, r) = current.additional_outputs[lane - 1].split_at_mut(self.max_frames);
                        l[..frames].fill(values[lane]);
                        r[..frames].fill(values[lane]);
                    }
                }
                Kernel::PitchMotion(node) => {
                    let read = |port: usize, fallback: f32| current.sources[port].map_or(fallback, |_| source(port, 0)[0]);
                    let gate = current.sources[3].is_none() || source(3, 0)[0] >= 0.5;
                    let values = node.tick(frames, read(0, 0.0), read(1, 0.0), read(2, 0.0), gate);
                    left.fill(values[0]);
                    right.fill(values[0]);
                    for lane in 1..5 {
                        let (l, r) = current.additional_outputs[lane - 1].split_at_mut(self.max_frames);
                        l[..frames].fill(values[lane]);
                        r[..frames].fill(values[lane]);
                    }
                }
                #[cfg(feature = "pack-fx")]
                Kernel::ReverseDelay(delay) => {
                    delay.process_planar([source(0, 0), source(0, 1)], [left, right])
                }
                #[cfg(feature = "pack-fx")]
                Kernel::Stutter(stutter) => {
                    stutter.process_planar([source(0, 0), source(0, 1)], [left, right])
                }
                #[cfg(feature = "pack-fx")]
                Kernel::PitchShifter(shifter) => {
                    shifter.process_planar([source(0, 0), source(0, 1)], [left, right])
                }
                #[cfg(feature = "pack-spectral")]
                Kernel::PhaseVocoder(vocoder) => {
                    vocoder.process_planar([source(0, 0), source(0, 1)], [left, right])
                }
                #[cfg(feature = "pack-fx")]
                Kernel::Shimmer(shimmer) => {
                    shimmer.process_planar([source(0, 0), source(0, 1)], [left, right])
                }
                #[cfg(feature = "pack-spectral")]
                Kernel::Granulator(granulator) => {
                    granulator.process_planar([source(0, 0), source(0, 1)], [left, right])
                }
                #[cfg(feature = "pack-looper")]
                Kernel::LoopCapture(loop_node) => {
                    loop_node.process_planar([source(0, 0), source(0, 1)], [left, right])
                }
                #[cfg(feature = "pack-sampler")]
                Kernel::SampleRegion(player) => {
                    // Playhead as CV: normalized position and a playing gate,
                    // per frame, so a region can drive anything downstream
                    // the way Main's voices drove their temporal position.
                    let (position, playing) = current.additional_outputs.split_at_mut(1);
                    let (position_left, position_right) = position[0].split_at_mut(self.max_frames);
                    let (playing_left, playing_right) = playing[0].split_at_mut(self.max_frames);
                    let trigger = current.sources[1].map(|_| source(1, 0));
                    for frame in 0..frames {
                        if let Some(trigger) = trigger {
                            player.trigger_edge(trigger[frame]);
                        }
                        let value = player.process_sample();
                        left[frame] = value[0];
                        right[frame] = value[1];
                        let at = player.meter(0).unwrap_or(0.0);
                        position_left[frame] = at;
                        position_right[frame] = at;
                        let gate = player.meter(1).unwrap_or(0.0);
                        playing_left[frame] = gate;
                        playing_right[frame] = gate;
                    }
                }
                #[cfg(feature = "pack-sampler")]
                Kernel::SampleInstrument(instrument) => {
                    for frame in 0..frames {
                        let value = instrument.process_sample();
                        left[frame] = value[0];
                        right[frame] = value[1];
                    }
                }
                #[cfg(feature = "pack-spectral")]
                Kernel::MainVoiceBank(bank) => bank.process_planar([left, right]),
                #[cfg(feature = "pack-spectral")]
                Kernel::SpectrumAnalyzer(analyzer) => {
                    analyzer.process_planar([source(0, 0), source(0, 1)], [left, right])
                }
                #[cfg(feature = "pack-spectral")]
                Kernel::FftSpectrum(analyzer) => {
                    analyzer.process_planar([source(0, 0), source(0, 1)], [left, right])
                }
                Kernel::EnvelopeFollower(follower) => {
                    follower.process_planar([source(0, 0), source(0, 1)], [left, right])
                }
                Kernel::EnvelopeControl(follower) => {
                    let from_left = source(0, 0);
                    let from_right = source(0, 1);
                    for frame in 0..frames {
                        let value = follower.process_sample([from_left[frame], from_right[frame]]);
                        left[frame] = value;
                        right[frame] = value;
                    }
                }
                Kernel::VoiceSynth(synth) => {
                    for frame in 0..frames {
                        let value = synth.process_sample() * std::f32::consts::FRAC_1_SQRT_2;
                        left[frame] = value;
                        right[frame] = value;
                    }
                }
                Kernel::Oscillator(oscillator) => {
                    let sync = current.sources[0].map(|_| source(0, 0));
                    for frame in 0..frames {
                        let value =
                            oscillator.process_stereo_sample(sync.map(|samples| samples[frame]));
                        left[frame] = value[0];
                        right[frame] = value[1];
                    }
                }
                Kernel::AdsrEnvelope(envelope) => {
                    let from_left = source(0, 0);
                    let from_right = source(0, 1);
                    let (level_left, level_right) =
                        current.additional_outputs[0].split_at_mut(self.max_frames);
                    for frame in 0..frames {
                        let level = envelope.process_sample();
                        left[frame] = from_left[frame] * level;
                        right[frame] = from_right[frame] * level;
                        level_left[frame] = level;
                        level_right[frame] = level;
                    }
                }
                Kernel::NoiseGenerator(noise) => {
                    for frame in 0..frames {
                        let value = noise.process_sample();
                        left[frame] = value[0];
                        right[frame] = value[1];
                    }
                }
                Kernel::Lfo(lfo) => {
                    let (inverted, unipolar) = current.additional_outputs.split_at_mut(1);
                    let (inv_left, inv_right) = inverted[0].split_at_mut(self.max_frames);
                    let (uni_left, uni_right) = unipolar[0].split_at_mut(self.max_frames);
                    for frame in 0..frames {
                        let value = lfo.process_sample();
                        left[frame] = value;
                        right[frame] = value;
                        inv_left[frame] = -value;
                        inv_right[frame] = -value;
                        uni_left[frame] = (value + 1.0) * 0.5;
                        uni_right[frame] = uni_left[frame];
                    }
                }
                Kernel::ModulatedGain {
                    current,
                    target,
                    smoothing,
                    last_effective,
                } => {
                    let from_left = source(0, 0);
                    let from_right = source(0, 1);
                    let cv = source(1, 0);
                    for frame in 0..frames {
                        for index in 0..2 {
                            current[index] += (target[index] - current[index]) * *smoothing;
                        }
                        let effective = (current[0] + current[1] * cv[frame]).clamp(0.0, 2.0);
                        *last_effective = effective;
                        left[frame] = from_left[frame] * effective;
                        right[frame] = from_right[frame] * effective;
                    }
                }
                Kernel::PhraseGain(gain) => {
                    gain.process_planar([source(0, 0), source(0, 1)], source(1, 0), [left, right])
                }
                Kernel::Custom { node, spec } => {
                    static EMPTY_PARTIALS: [f32; crate::PARTIALS_BLOCK_FLOATS] =
                        [0.0; crate::PARTIALS_BLOCK_FLOATS];
                    let silence_slice = &self.silence[..frames];
                    let mut input_signals = [SignalKind::Audio; MAX_CUSTOM_PORTS];
                    let mut input_left = [silence_slice; MAX_CUSTOM_PORTS];
                    let mut input_right = [silence_slice; MAX_CUSTOM_PORTS];
                    let in_count = current.signal_inputs.min(MAX_CUSTOM_PORTS);
                    for port in 0..in_count {
                        let sig = spec.inputs[port].signal;
                        input_signals[port] = sig;
                        if sig == SignalKind::Partials {
                            input_left[port] = current.sources[port]
                                .map(|(src, out_port)| {
                                    if out_port == 0 {
                                        &previous[src].partial_output[..]
                                    } else {
                                        &previous[src].additional_outputs[out_port - 1]
                                            [..crate::PARTIALS_BLOCK_FLOATS]
                                    }
                                })
                                .unwrap_or(&EMPTY_PARTIALS);
                            input_right[port] = &EMPTY_PARTIALS;
                        } else {
                            input_left[port] = source(port, 0);
                            input_right[port] = source(port, 1);
                        }
                    }
                    let mut output_signals = [SignalKind::Audio; MAX_CUSTOM_PORTS];
                    let out_count = spec.outputs.len().min(MAX_CUSTOM_PORTS);
                    for port in 0..out_count {
                        output_signals[port] = spec.outputs[port].signal;
                    }
                    left.fill(0.0);
                    right.fill(0.0);
                    for (idx, extra) in current.additional_outputs.iter_mut().enumerate() {
                        if idx + 1 < out_count && output_signals[idx + 1] == SignalKind::Partials {
                            extra[..crate::PARTIALS_BLOCK_FLOATS].fill(0.0);
                        } else {
                            extra[..frames].fill(0.0);
                            extra[self.max_frames..self.max_frames + frames].fill(0.0);
                        }
                    }
                    let out0_is_partials =
                        out_count > 0 && output_signals[0] == SignalKind::Partials;
                    let mut partials_scratch = [0.0f32; crate::PARTIALS_BLOCK_FLOATS];
                    {
                        let out0_left: &mut [f32] = if out0_is_partials {
                            &mut partials_scratch
                        } else {
                            left
                        };
                        let mut ctx = CustomProcessCtx::new(
                            frames,
                            self.sample_rate,
                            self.max_frames,
                            in_count,
                            input_signals,
                            input_left,
                            input_right,
                            out_count,
                            output_signals,
                            out0_left,
                            right,
                            &mut current.additional_outputs,
                        );
                        node.process(&mut ctx);
                    }
                    if out0_is_partials {
                        if partials_scratch[1..] != current.partial_output[1..]
                            || (current.partial_revision == 0 && partials_scratch[1] > 0.0)
                        {
                            current.partial_revision = current.partial_revision.wrapping_add(1);
                            current.partial_output = partials_scratch;
                            let rev = (current.partial_revision & 0x00FF_FFFF).max(1) as f32;
                            current.partial_output[0] = rev;
                        }
                    }
                    // Mirror mono Control outputs into channel 1 to match built-in CV nodes.
                    if out_count > 0 && output_signals[0] == SignalKind::Control {
                        right.copy_from_slice(left);
                    }
                    for port in 1..out_count {
                        if output_signals[port] == SignalKind::Control {
                            let (cl, cr) =
                                current.additional_outputs[port - 1].split_at_mut(self.max_frames);
                            cr[..frames].copy_from_slice(&cl[..frames]);
                        }
                    }
                }
                Kernel::Output => {
                    left.copy_from_slice(source(0, 0));
                    right.copy_from_slice(source(0, 1));
                }
            }
            #[cfg(feature = "pack-spectral")]
            if let Some(set) = published {
                let packed = pack_partial_set_wire(current.partial_revision.wrapping_add(1), &set);
                if packed[1..] != current.partial_output[1..] {
                    current.partial_revision = current.partial_revision.wrapping_add(1);
                    current.partial_output = packed;
                    let rev = (current.partial_revision & 0x00FF_FFFF).max(1) as f32;
                    current.partial_output[0] = rev;
                }
            }
        }
        if let Some(output) = output {
            let result = &self.nodes[self.output_index.expect("legacy stereo output")].scratch;
            output[0].copy_from_slice(&result[..frames]);
            output[1].copy_from_slice(&result[self.max_frames..self.max_frames + frames]);
        }
    }
}
