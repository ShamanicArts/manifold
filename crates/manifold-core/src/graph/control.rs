use super::*;

impl ExecutionPlan {
    /// Discrete note, pedal, and panic events stay sample-accurate; continuous
    /// control/expression streams may coalesce to the control-event quantum.
    #[inline]
    pub fn is_sample_accurate_event(kind: EventKind) -> bool {
        matches!(
            kind,
            EventKind::NoteOn { .. }
                | EventKind::NoteOnId { .. }
                | EventKind::NoteOff { .. }
                | EventKind::NoteOffId { .. }
                | EventKind::AllNotesOff
                | EventKind::Panic
                | EventKind::ControlChange {
                    controller: 64 | 66 | 120 | 123,
                    ..
                }
        )
    }

    /// Next block-relative offset at which the graph must split for events.
    /// Sample-accurate events split exactly at their offset; dense continuous
    /// control/expression streams with multiple distinct offsets within one
    /// `CONTROL_EVENT_QUANTUM` window coalesce onto the quantum boundary (or
    /// an intervening sample-accurate event). Isolated or simultaneous
    /// same-offset continuous events stay at their own offset. Zero allocation.
    #[inline]
    pub(super) fn next_event_split_offset(
        &self,
        events: &[TimedEvent],
        event_index: usize,
        position: usize,
        frames: usize,
    ) -> usize {
        let Some(first) = events.get(event_index) else {
            return frames;
        };
        if first.offset <= position {
            return position;
        }
        if Self::is_sample_accurate_event(first.kind) {
            return first.offset.min(frames);
        }
        let quantum_target =
            (first.offset.div_ceil(CONTROL_EVENT_QUANTUM) * CONTROL_EVENT_QUANTUM).min(frames);
        let mut target = quantum_target;
        let mut has_distinct_peer_continuous = false;
        for event in &events[event_index + 1..] {
            if event.offset >= target {
                break;
            }
            if Self::is_sample_accurate_event(event.kind) {
                target = event.offset;
                break;
            }
            if event.offset > first.offset {
                has_distinct_peer_continuous = true;
            }
        }
        if !has_distinct_peer_continuous {
            return first.offset.min(frames);
        }
        target
    }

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
        let _denormals = crate::denormals::NoDenormals::enter();
        self.validate_io_buffers(inputs, outputs, block_frames, &[])?;
        let frames = range.end - range.start;
        self.validate_events(events, frames)
            .map_err(IoError::Event)?;
        self.midi_output_events.clear();
        self.step_bound_morph(frames);
        let mut position = 0;
        let mut event_index = 0;
        while position < frames {
            let external = self.next_event_split_offset(events, event_index, position, frames);
            let internal = self
                .next_arpeggiator_deadline()
                .map_or(frames, |deadline| {
                    deadline.saturating_sub(self.frame_clock).min(frames as u64) as usize
                })
                .max(position);
            let max_step = self.next_sub_block_end(position, frames);
            let at = external.min(internal).min(max_step).min(frames);
            if at > position {
                self.render_audio_span(
                    [&[]; 2],
                    None,
                    None,
                    Some(inputs),
                    Some((outputs, range.start + position)),
                    range.start + position,
                    position,
                    at - position,
                );
                self.advance_transport(at - position);
            }
            position = at;
            let dispatch_offset = at.min(frames.saturating_sub(1));
            while event_index < events.len() && events[event_index].offset <= at {
                let event = events[event_index];
                self.dispatch_event(event.node, event.kind, dispatch_offset);
                event_index += 1;
            }
            if at < frames {
                self.fire_due_arpeggiators(at);
            }
        }
        self.frame_clock = self.frame_clock.saturating_add(frames as u64);
        Ok(())
    }

    /// Parallel counterpart to [`Self::process_io`] over explicit host buses.
    pub fn process_io_parallel(
        &mut self,
        pool: &AudioWorkerPool,
        inputs: &InputBuffers<'_, '_, '_>,
        outputs: &mut OutputBuffers<'_, '_, '_>,
        events: &[TimedEvent],
        frames: usize,
    ) -> Result<(), IoError> {
        self.process_io_parallel_range(pool, inputs, outputs, frames, 0..frames, events)
    }

    /// Zero-allocation parallel counterpart to [`Self::process_io_buffers_range`].
    pub fn process_io_parallel_range(
        &mut self,
        pool: &AudioWorkerPool,
        inputs: &InputBuffers<'_, '_, '_>,
        outputs: &mut OutputBuffers<'_, '_, '_>,
        block_frames: usize,
        range: std::ops::Range<usize>,
        events: &[TimedEvent],
    ) -> Result<(), IoError> {
        if range.start > range.end || range.end > block_frames {
            return Err(IoError::BlockTooLarge);
        }
        let _denormals = crate::denormals::NoDenormals::enter();
        self.validate_io_buffers(inputs, outputs, block_frames, &[])?;
        let frames = range.end - range.start;
        self.validate_events(events, frames)
            .map_err(IoError::Event)?;
        self.midi_output_events.clear();
        self.step_bound_morph(frames);
        let mut position = 0;
        let mut event_index = 0;
        while position < frames {
            let external = self.next_event_split_offset(events, event_index, position, frames);
            let internal = self
                .next_arpeggiator_deadline()
                .map_or(frames, |deadline| {
                    deadline.saturating_sub(self.frame_clock).min(frames as u64) as usize
                })
                .max(position);
            let max_step = self.next_sub_block_end(position, frames);
            let at = external.min(internal).min(max_step).min(frames);
            if at > position {
                self.render_audio_span_parallel(
                    pool,
                    [&[]; 2],
                    None,
                    None,
                    Some(inputs),
                    Some((outputs, range.start + position)),
                    range.start + position,
                    position,
                    at - position,
                );
                self.advance_transport(at - position);
            }
            position = at;
            let dispatch_offset = at.min(frames.saturating_sub(1));
            while event_index < events.len() && events[event_index].offset <= at {
                let event = events[event_index];
                self.dispatch_event(event.node, event.kind, dispatch_offset);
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
                (
                    Kernel::Gain {
                        current, current_r, ..
                    },
                    Some(record),
                ) if record.kind == 1
                    && record.values[0].is_finite()
                    && record.values[0] >= 0.0 =>
                {
                    *current = record.values[0];
                    *current_r = record.values[0];
                    transferred += 1;
                }
                (
                    Kernel::Gain {
                        current, current_r, ..
                    },
                    _,
                ) => {
                    *current = 0.0;
                    *current_r = 0.0;
                }
                _ => {}
            }
        }
        self.demand_dirty.store(true, Ordering::Relaxed);
        transferred
    }

    /// Carry bounded DSP history for matching instances at a publication
    /// boundary. This scans the prepared node arrays without allocation.
    /// New gain instances fade in from zero; surviving gains keep their ramp.
    pub fn transfer_live_state_from(&mut self, previous: &mut Self) -> usize {
        self.transfer_live_state_matching(previous, Some)
    }

    /// Match compatible DSP histories by a control-thread prepared identity map.
    /// The first ID is in this plan; the second is in the previous plan.
    /// This method allocates nothing and may run at a block boundary.
    pub fn transfer_live_state_by_ids(
        &mut self,
        previous: &mut Self,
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
        previous: &mut Self,
        previous_id: impl Fn(NodeId) -> Option<NodeId>,
    ) -> usize {
        self.transfer_live_state_matching(previous, previous_id)
    }

    fn transfer_live_state_matching(
        &mut self,
        previous: &mut Self,
        previous_id: impl Fn(NodeId) -> Option<NodeId>,
    ) -> usize {
        if self.sample_rate != previous.sample_rate {
            return 0;
        }
        let mut transferred = 0;
        for index in 0..self.nodes.len() {
            let midi_compatible = matches!(
                self.nodes[index].kernel,
                Kernel::VoiceSynth(_)
                    | Kernel::MidiTranspose(_)
                    | Kernel::MidiMerge(_)
                    | Kernel::MidiChannelSplit(_)
                    | Kernel::MidiNoteSplit(_)
            ) && self.midi_history_matches(index, previous, &previous_id);
            let node = &mut self.nodes[index];
            let old = previous_id(node.id)
                .and_then(|id| previous.find_node(id))
                .map(|idx| &previous.nodes[idx]);
            match (&mut node.kernel, old.map(|old| &old.kernel)) {
                (Kernel::Svf(next), Some(Kernel::Svf(old))) => {
                    transferred += usize::from(next.transfer_processing_state_from(old));
                }
                (
                    Kernel::Gain {
                        current, current_r, ..
                    },
                    Some(Kernel::Gain {
                        current: old,
                        current_r: old_r,
                        ..
                    }),
                ) => {
                    *current = *old;
                    *current_r = *old_r;
                    transferred += 1;
                }
                (
                    Kernel::Gain {
                        current, current_r, ..
                    },
                    _,
                ) => {
                    *current = 0.0;
                    *current_r = 0.0;
                }
                (Kernel::Oscillator(next), Some(Kernel::Oscillator(old))) => {
                    transferred += usize::from(next.transfer_processing_state_from(old));
                }
                (Kernel::AdsrEnvelope(next), Some(Kernel::AdsrEnvelope(old))) => {
                    transferred += usize::from(next.transfer_processing_state_from(old));
                }
                (Kernel::AdEnvelope(next), Some(Kernel::AdEnvelope(old))) => {
                    transferred += usize::from(next.transfer_processing_state_from(old));
                }
                (Kernel::DcBlocker(next), Some(Kernel::DcBlocker(old))) => {
                    transferred += usize::from(next.transfer_processing_state_from(old));
                }
                (Kernel::Delay(next), Some(Kernel::Delay(old))) => {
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
                (
                    Kernel::ModulatedSvf { filter: next, .. },
                    Some(Kernel::ModulatedSvf { filter: old, .. }),
                ) => {
                    transferred += usize::from(next.transfer_processing_state_from(old));
                }
                (Kernel::Slew(next), Some(Kernel::Slew(old))) => {
                    next.transfer_processing_state_from(old);
                    transferred += 1;
                }
                (Kernel::SampleHold(next), Some(Kernel::SampleHold(old))) => {
                    transferred += usize::from(next.restore(old.meter(), old.trigger_high()));
                }
                (Kernel::CvCompare(next), Some(Kernel::CvCompare(old))) => {
                    next.transfer_processing_state_from(old);
                    transferred += 1;
                }
                (Kernel::CvRange(next), Some(Kernel::CvRange(old))) => {
                    next.transfer_processing_state_from(old);
                    transferred += 1;
                }
                (Kernel::NoiseGenerator(next), Some(Kernel::NoiseGenerator(old))) => {
                    transferred += usize::from(next.transfer_processing_state_from(old));
                }
                (Kernel::RingModulator(next), Some(Kernel::RingModulator(old))) => {
                    transferred += usize::from(next.transfer_processing_state_from(old));
                }
                (Kernel::AudioFm(next), Some(Kernel::AudioFm(old))) => {
                    transferred += usize::from(next.transfer_processing_state_from(old));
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
                (Kernel::MidiMerge(next), Some(Kernel::MidiMerge(old))) if midi_compatible => {
                    next.transfer_state_from(old);
                    transferred += 1;
                }
                (Kernel::MidiChannelSplit(next), Some(Kernel::MidiChannelSplit(old)))
                    if midi_compatible =>
                {
                    next.transfer_state_from(old);
                    transferred += 1;
                }
                (Kernel::MidiNoteSplit(next), Some(Kernel::MidiNoteSplit(old)))
                    if midi_compatible =>
                {
                    next.transfer_state_from(old);
                    transferred += 1;
                }
                (Kernel::FeedbackZone(next), Some(Kernel::FeedbackZone(old))) => {
                    transferred += usize::from(next.transfer_processing_state_from(old));
                }
                (Kernel::FeedbackSend(next), Some(Kernel::FeedbackSend(old))) => {
                    next.gain = old.gain;
                    next.dc_x = old.dc_x;
                    next.dc_y = old.dc_y;
                    transferred += 1;
                }
                (Kernel::FeedbackReturn(next), Some(Kernel::FeedbackReturn(old))) => {
                    next.delay_ms = old.delay_ms;
                    next.delay_right_ms = old.delay_right_ms;
                    next.gain = old.gain;
                    next.cross = old.cross;
                    transferred += 1;
                }
                _ => {}
            }
        }
        // Transfer matching DAG feedback bus rings so live graph swaps preserve delay/reverb tails.
        for bus in &mut self.feedback_buses {
            if let Some(old_bus) = previous
                .feedback_buses
                .iter()
                .find(|old| old.bus_id == bus.bus_id && old.left.len() == bus.left.len())
            {
                bus.left.copy_from_slice(&old_bus.left);
                bus.right.copy_from_slice(&old_bus.right);
                bus.write = old_bus.write;
            }
        }
        // Pack and third-party nodes that declare `transfers_live_state` carry
        // their bounded processing history through the generic CustomNode port.
        // Track per-node continuity in preallocated `live_continuity_scratch`
        // (zero allocations, O(N log N) via `find_node`, without clobbering
        // `resource_match_scratch` from the resource-continuity pass) so
        // downstream PDC aligners only inherit ring history when their upstream
        // feed, resource assets, and source kernel actually stayed continuous.
        let mut continuity = std::mem::take(&mut self.live_continuity_scratch);
        continuity.resize(self.nodes.len(), false);
        continuity.fill(false);

        for index in 0..self.nodes.len() {
            let Some(old_id) = previous_id(self.nodes[index].id) else {
                continue;
            };
            let Some(old_index) = previous.find_node(old_id) else {
                continue;
            };
            let same_kind = std::mem::discriminant(&self.nodes[index].kernel)
                == std::mem::discriminant(&previous.nodes[old_index].kernel);
            if !same_kind {
                continue;
            }
            let feeds_continuous =
                self.nodes[index]
                    .input_signals
                    .iter()
                    .enumerate()
                    .all(|(port, signal)| {
                        if !matches!(*signal, SignalKind::Audio | SignalKind::Ambisonics) {
                            return true;
                        }
                        match (
                            self.nodes[index].sources[port],
                            previous.nodes[old_index]
                                .sources
                                .get(port)
                                .copied()
                                .flatten(),
                        ) {
                            (None, None) => true,
                            (Some((src, out_port)), Some((old_src, old_out_port))) => {
                                src < index
                                    && continuity[src]
                                    && out_port == old_out_port
                                    && previous_id(self.nodes[src].id)
                                        == Some(previous.nodes[old_src].id)
                            }
                            _ => false,
                        }
                    });
            let mut node_ok = feeds_continuous
                && self.nodes[index].host_input == previous.nodes[old_index].host_input;
            let accepts_midi = match &self.nodes[index].kernel {
                Kernel::Custom { spec, caps, .. } if caps.transfers_live_state => {
                    if caps.accepts_pcm_asset
                        && !(self.resource_history_evaluated && self.resource_match_scratch[index])
                    {
                        node_ok = false;
                    }
                    Some(spec.accepts_midi())
                }
                Kernel::Custom { spec, caps, .. } => {
                    if let Kernel::Custom { spec: old_spec, .. } = &previous.nodes[old_index].kernel
                    {
                        node_ok &= spec.type_id == old_spec.type_id;
                    }
                    if caps.accepts_pcm_asset {
                        node_ok &=
                            self.resource_history_evaluated && self.resource_match_scratch[index];
                    } else if self.resource_history_evaluated
                        && caps.transfers_state
                        && !self.resource_match_scratch[index]
                    {
                        node_ok = false;
                    }
                    None
                }
                _ => None,
            };
            if let Some(needs_midi) = accepts_midi {
                let midi_ok =
                    !needs_midi || self.midi_history_matches(index, previous, &previous_id);
                if midi_ok
                    && let (
                        Kernel::Custom {
                            node: next,
                            spec: next_spec,
                            ..
                        },
                        Kernel::Custom {
                            node: old,
                            spec: old_spec,
                            ..
                        },
                    ) = (
                        &mut self.nodes[index].kernel,
                        &mut previous.nodes[old_index].kernel,
                    )
                    && next_spec.type_id == old_spec.type_id
                {
                    let ok = next.transfer_state_from(old.as_mut(), &[]);
                    transferred += usize::from(ok);
                    node_ok &= ok;
                } else {
                    node_ok = false;
                }
            }
            // Transfer matching PDC delay-aligner histories only for edges whose
            // upstream source stayed continuous (never inherit stale audio from
            // a refusing or replaced source node).
            let port_count = self.nodes[index]
                .input_aligners
                .len()
                .min(previous.nodes[old_index].input_aligners.len());
            for port in 0..port_count {
                let (Some((src, out_port)), Some((old_src, old_out_port))) = (
                    self.nodes[index].sources[port],
                    previous.nodes[old_index].sources[port],
                ) else {
                    continue;
                };
                if src >= index
                    || !continuity[src]
                    || out_port != old_out_port
                    || previous_id(self.nodes[src].id) != Some(previous.nodes[old_src].id)
                {
                    continue;
                }
                if let (Some(next_aligner), Some(old_aligner)) = (
                    self.nodes[index].input_aligners[port].as_mut(),
                    previous.nodes[old_index].input_aligners[port].as_mut(),
                ) {
                    next_aligner.transfer_state_from(old_aligner);
                }
            }
            continuity[index] = node_ok;
        }
        if let (Some(io), Some(old)) = (&mut self.io, &mut previous.io)
            && io.layout.outputs == old.layout.outputs
            && io.layout.inputs == old.layout.inputs
        {
            for (lane, ring) in io.output_pdc.rings.iter_mut().enumerate() {
                let (Some(next_ring), Some(old_ring)) = (ring, old.output_pdc.rings[lane].as_mut())
                else {
                    continue;
                };
                let (Some((src, port, ch)), Some((old_src, old_port, old_ch))) =
                    (io.outputs[lane], old.outputs[lane])
                else {
                    continue;
                };
                if continuity[src]
                    && port == old_port
                    && ch == old_ch
                    && previous_id(self.nodes[src].id) == Some(previous.nodes[old_src].id)
                {
                    next_ring.transfer_state_from(old_ring);
                }
            }
        }
        self.live_continuity_scratch = continuity;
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
                .and_then(|id| previous.find_node(id))
                .map(|idx| &previous.nodes[idx]);
            let mut output = [EventKind::AllNotesOff; MAX_OUTPUT_EVENTS];
            let count = match (&mut self.nodes[index].kernel, old.map(|node| &node.kernel)) {
                (Kernel::MidiTranspose(next), Some(Kernel::MidiTranspose(old))) => {
                    next.reconcile_transferred_state(old, &mut output)
                }
                _ => 0,
            };
            if count != 0 {
                self.route_note_remap(index, &output[..count]);
            }
        }
        self.transport_sample = previous.transport_sample;
        self.transport_loop_ppq = previous.transport_loop_ppq;
        self.current_transport_span = previous.current_transport_span;
        if !self.transport.valid && previous.transport.valid {
            self.transport = previous.transport;
        }
        if self.tempo_map.is_some() && self.transport.valid {
            self.sync_transport_from_map();
        }
        for node in &mut self.nodes {
            node.invalidate_modulated_cache();
        }
        self.node_scratch_zeroed.fill(false);
        self.node_cv_zero_state.fill(0);
        self.demand_dirty.store(true, Ordering::Relaxed);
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
        let Some(old) = previous_id(node.id)
            .and_then(|id| previous.find_node(id))
            .map(|idx| &previous.nodes[idx])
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

    /// Transfer owned custom-node state (assets, voices, spectral frames) from a
    /// control-prepared resource
    /// table. Asset equality is a host contract, not a PCM scan in the callback.
    /// Identity must describe the complete old/new graph, including MIDI routes.
    pub fn transfer_owned_resource_history_by_resolver(
        &mut self,
        previous: &mut Self,
        resources: &[(NodeId, NodeId)],
        previous_id: impl Fn(NodeId) -> Option<NodeId>,
    ) -> usize {
        self.resource_history_evaluated = true;
        if self.sample_rate != previous.sample_rate {
            self.resource_match_scratch.fill(false);
            return 0;
        }
        // Plans store nodes in topological order, including after route edits.
        // Each input is visited once; reconvergent graphs do not recurse.
        let mut matched = std::mem::take(&mut self.resource_match_scratch);
        matched.fill(false);
        let mut transferred = 0;
        for index in 0..self.nodes.len() {
            let node = &self.nodes[index];
            let Some(old_index) = previous_id(node.id).and_then(|id| previous.find_node(id)) else {
                continue;
            };
            let old = &previous.nodes[old_index];
            if std::mem::discriminant(&node.kernel) != std::mem::discriminant(&old.kernel) {
                continue;
            }
            let listed = resources.contains(&(node.id, old.id));
            if let (
                Kernel::Custom {
                    spec: next_spec,
                    caps,
                    ..
                },
                Kernel::Custom { spec: old_spec, .. },
            ) = (&node.kernel, &old.kernel)
            {
                if next_spec.type_id != old_spec.type_id {
                    continue;
                }
                // An asset owner only continues when the host established the
                // same asset in its prepared table; otherwise downstream history
                // would outlive the audio it was built from.
                if caps.accepts_pcm_asset && !listed {
                    continue;
                }
                if next_spec.accepts_midi()
                    && listed
                    && !self.midi_history_matches(index, previous, &previous_id)
                {
                    continue;
                }
            }
            matched[index] = node.input_signals.iter().enumerate().all(|(port, signal)| {
                if !matches!(*signal, SignalKind::Audio | SignalKind::Ambisonics) {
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
            if !matched[index] || !listed {
                continue;
            }
            // Transfer in topological order so a node that refuses its history
            // (e.g. a spectral node whose latency changed) also breaks the
            // continuity of everything downstream of it.
            if let (
                Kernel::Custom {
                    node: next, caps, ..
                },
                Kernel::Custom { node: old, .. },
            ) = (
                &mut self.nodes[index].kernel,
                &mut previous.nodes[old_index].kernel,
            ) {
                // Capture rings and loop layers are only gated by this table;
                // their storage moves through the owned-loop and retrospective
                // paths, which carry the control intent this path lacks.
                if caps.capture_ring || caps.loop_layer {
                    continue;
                }
                if next.transfer_state_from(old.as_mut(), &[]) {
                    transferred += 1;
                } else {
                    matched[index] = false;
                }
            }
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
            let Some(next_index) = self.find_node(next_id) else {
                continue;
            };
            let Some(old_index) = previous.find_node(old_id) else {
                continue;
            };
            let next = &mut self.nodes[next_index];
            let old = &mut previous.nodes[old_index];
            if next.always_active != old.always_active {
                continue;
            }
            if let (
                Kernel::Custom {
                    node: next,
                    spec: next_spec,
                    ..
                },
                Kernel::Custom {
                    node: old,
                    spec: old_spec,
                    ..
                },
            ) = (&mut next.kernel, &mut old.kernel)
                && next_spec.type_id == old_spec.type_id
            {
                count += usize::from(next.transfer_state_from(old.as_mut(), &parameters));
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
            let Some(old_index) = previous.find_node(node.id) else {
                continue;
            };
            if !previous.nodes[old_index].always_active {
                continue;
            }
            let old = &mut previous.nodes[old_index];
            if let (
                Kernel::Custom {
                    node: next,
                    spec: next_spec,
                    ..
                },
                Kernel::Custom {
                    node: old,
                    spec: old_spec,
                    ..
                },
            ) = (&mut node.kernel, &mut old.kernel)
                && next_spec.type_id == old_spec.type_id
            {
                transferred += usize::from(next.transfer_state_from(old.as_mut(), &[]));
            }
        }
        transferred
    }

    /// Clear signal history in place while retaining compiled routing, assets,
    /// and current parameter targets. No allocation or host synchronization.
    pub fn reset_processing(&mut self) {
        if let Some(io) = &mut self.io {
            for ring in io.output_pdc.rings.iter_mut().flatten() {
                ring.reset();
            }
        }
        for node in &mut self.nodes {
            for &slot in &node.modulated {
                let (param_id, base_value) = node.parameter_ports[slot];
                node.kernel.set_parameter(param_id, base_value);
            }
            node.invalidate_modulated_cache();
            node.kernel.reset_processing();
            for aligner in node.input_aligners.iter_mut().flatten() {
                aligner.reset();
            }
            for buf in &mut node.additional_outputs {
                buf.fill(0.0);
            }
            node.ambisonics_output.fill(0.0);
            node.partial_output.fill(0.0);
            node.partial_revision = 0;
            node.partial_seen = 0;
        }
        for buf in &mut self.scratch_pool {
            buf.fill(0.0);
        }
        for bus in &mut self.feedback_buses {
            bus.reset();
        }
        self.node_sleeping.fill(false);
        self.node_sleep_state.fill(SLEEP_AWAKE);
        self.node_scratch_zeroed.fill(false);
        self.node_cv_zero_state.fill(u32::MAX);
        self.demand_dirty.store(true, Ordering::Relaxed);
        self.node_output_silent.fill(false);
        self.node_silent_samples.fill(0);
        self.midi_stack.clear();
        self.midi_output_events.clear();
        self.midi_trace.fill(None);
        self.midi_trace_write = 0;
        self.midi_trace_count = 0;
        self.midi_trace_sequence = 0;
        self.frame_clock = 0;
        self.current_transport_span = TransportSpan::inactive();
        self.param_offsets
            .clear_all(&mut self.nodes, &mut self.modulation);
        self.modulation.reset_processing(&mut self.nodes);
        for slot in &mut self.morph_banks {
            if let Some(bank) = &mut slot.bank {
                bank.reset();
            }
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
        self.find_node(node)
            .is_some_and(|idx| self.nodes[idx].kernel.accepts_events())
    }

    pub fn node_active(&self, node: NodeId) -> Option<bool> {
        self.find_node(node).map(|idx| self.nodes[idx].active)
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
    ///
    /// Strictly transactional and zero-allocation: candidate topological order,
    /// liveness, and PDC aligner capacity are fully validated in preallocated
    /// scratch before mutating any node order, edges, latencies, or runtime masks.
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
            .find_node(target)
            .ok_or(GraphError::MissingNode(target))?;
        let expected = *self.nodes[target_index]
            .input_signals
            .get(port)
            .ok_or(GraphError::InvalidPort(target, port))?;
        let source_index = if let Some((source, output_port)) = source {
            let index = self
                .find_node(source)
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
        let mut scratch = self
            .route_scratch
            .take()
            .ok_or(GraphError::RouteChangeUnavailable)?;
        let result = self.set_route_from_with_scratch(
            &mut scratch,
            target_index,
            port,
            source,
            source_index,
        );
        self.route_scratch = Some(scratch);
        result
    }

    fn set_route_from_with_scratch(
        &mut self,
        scratch: &mut RouteScratch,
        target_index: usize,
        port: usize,
        source: Option<(NodeId, usize)>,
        source_index: Option<(usize, usize)>,
    ) -> Result<(), GraphError> {
        let count = self.nodes.len();
        let prev_edge_id = self.nodes[target_index].sources[port]
            .map(|(src_idx, out_port)| (self.nodes[src_idx].id, out_port));
        let feedback = matches!(self.nodes[target_index].kernel, Kernel::CvFeedback);
        let needs_reorder =
            !feedback && source_index.is_some_and(|(index, _)| index >= target_index);

        // Phase 1: Validate candidate topological order without mutating `self.nodes`.
        scratch.order.clear();
        if needs_reorder {
            scratch.indegree.fill(0);
            scratch.ready.clear();
            scratch.adj_head.fill(usize::MAX);
            scratch.adj_to.clear();
            scratch.adj_next.clear();
            for (to, node) in self.nodes.iter().enumerate() {
                if matches!(node.kernel, Kernel::CvFeedback) {
                    continue;
                }
                for (input, existing) in node.sources.iter().enumerate() {
                    let edge = if to == target_index && input == port {
                        source_index
                    } else {
                        *existing
                    };
                    if let Some((from, _)) = edge {
                        let edge_idx = scratch.adj_to.len();
                        scratch.adj_to.push(to);
                        scratch.adj_next.push(scratch.adj_head[from]);
                        scratch.adj_head[from] = edge_idx;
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
                let mut edge_idx = scratch.adj_head[index];
                while edge_idx != usize::MAX {
                    let to = scratch.adj_to[edge_idx];
                    scratch.indegree[to] -= 1;
                    if scratch.indegree[to] == 0 {
                        scratch.ready.push(to);
                    }
                    edge_idx = scratch.adj_next[edge_idx];
                }
            }
            if scratch.order.len() != count {
                return Err(GraphError::Cycle);
            }
            if let Some(output) = self.output_index {
                scratch.order.retain(|index| *index != output);
                scratch.order.push(output);
            }
            for (new, &old) in scratch.order.iter().enumerate() {
                scratch.old_to_new[old] = new;
            }
        } else {
            for index in 0..count {
                scratch.order.push(index);
                scratch.old_to_new[index] = index;
            }
        }

        // Phase 2: Compute candidate active liveness in scratch (zero state mutation).
        scratch.candidate_active.fill(false);
        if self.io.is_none()
            && let Some(output) = self.output_index
        {
            scratch.candidate_active[output] = true;
        }
        for (idx, node) in self.nodes.iter().enumerate() {
            if node.processing_root || node.mod_source_live {
                scratch.candidate_active[idx] = true;
            }
        }
        loop {
            let mut changed = false;
            for &old_idx in scratch.order.iter().rev() {
                if !scratch.candidate_active[old_idx] {
                    continue;
                }
                for (input_port, existing) in self.nodes[old_idx].sources.iter().enumerate() {
                    let edge = if old_idx == target_index && input_port == port {
                        source_index
                    } else {
                        *existing
                    };
                    if let Some((src_old, _)) = edge
                        && !scratch.candidate_active[src_old]
                    {
                        scratch.candidate_active[src_old] = true;
                        changed = true;
                    }
                }
                if let Kernel::FeedbackReturn(ret) = &self.nodes[old_idx].kernel {
                    let bus_id = ret.bus_id;
                    for (cand_idx, candidate) in self.nodes.iter().enumerate() {
                        if let Kernel::FeedbackSend(send) = &candidate.kernel
                            && send.bus_id == bus_id
                            && !scratch.candidate_active[cand_idx]
                        {
                            scratch.candidate_active[cand_idx] = true;
                            changed = true;
                        }
                    }
                }
            }
            if !changed {
                break;
            }
        }

        // Phase 3: Validate candidate PDC latencies and preallocated aligner capacities
        // in candidate topological order before touching any runtime state.
        scratch.candidate_latencies.fill(0);
        for &old_idx in &scratch.order {
            if !scratch.candidate_active[old_idx] {
                scratch.candidate_latencies[old_idx] = 0;
                continue;
            }
            let node = &self.nodes[old_idx];
            let mut arrival = 0usize;
            for (input_port, signal) in node.input_signals.iter().enumerate() {
                if matches!(*signal, SignalKind::Audio | SignalKind::Ambisonics) {
                    let edge = if old_idx == target_index && input_port == port {
                        source_index
                    } else {
                        node.sources[input_port]
                    };
                    if let Some((src_old, _)) = edge {
                        arrival = arrival.max(scratch.candidate_latencies[src_old]);
                    }
                }
            }
            for input_port in 0..node.input_aligners.len() {
                if matches!(
                    node.input_signals[input_port],
                    SignalKind::Audio | SignalKind::Ambisonics
                ) {
                    let edge = if old_idx == target_index && input_port == port {
                        source_index
                    } else {
                        node.sources[input_port]
                    };
                    if let Some((src_old, _)) = edge {
                        let delta = arrival.saturating_sub(scratch.candidate_latencies[src_old]);
                        if delta > 0 {
                            match node.input_aligners[input_port].as_ref() {
                                Some(aligner) if delta <= aligner.max_delay() => {}
                                _ => return Err(GraphError::RouteChangeUnavailable),
                            }
                        }
                    }
                }
            }
            scratch.candidate_latencies[old_idx] = arrival
                .checked_add(node.kernel.latency_samples())
                .ok_or(GraphError::ResourceSizeOverflow)?;
        }

        if let Some(io) = &self.io
            && !io
                .output_pdc
                .fits(&io.outputs, &scratch.candidate_latencies)
        {
            return Err(GraphError::RouteChangeUnavailable);
        }

        // Phase 4: Infallible commit. All graph, topology, and PDC checks have succeeded.
        self.nodes[target_index].sources[port] = source_index;
        let target_new_index = scratch.old_to_new[target_index];
        if needs_reorder {
            for (index, node) in self.nodes.drain(..).enumerate() {
                scratch.slots[index] = Some(node);
            }
            for (new_idx, &old_idx) in scratch.order.iter().enumerate() {
                if let Some(mut node) = scratch.slots[old_idx].take() {
                    node.active = scratch.candidate_active[old_idx];
                    for edge in node.sources.iter_mut().flatten() {
                        edge.0 = scratch.old_to_new[edge.0];
                    }
                    node.refresh_modulated();
                    self.nodes.push(node);
                    self.node_latencies[new_idx] = scratch.candidate_latencies[old_idx];
                }
            }
            self.output_index = self.output_index.map(|index| scratch.old_to_new[index]);
            if let Some(io) = &mut self.io {
                for route in io.outputs.iter_mut().flatten() {
                    route.0 = scratch.old_to_new[route.0];
                }
            }
            for (index, _, _) in &mut self.midi_stack {
                *index = scratch.old_to_new[*index];
            }
            for (_, idx) in &mut self.id_to_index {
                *idx = scratch.old_to_new[*idx];
            }
            self.modulation
                .remap_nodes(&scratch.old_to_new, &mut self.nodes);
            self.param_offsets.remap_nodes(&scratch.old_to_new);
            if self.resource_history_evaluated {
                for (new_idx, &old_idx) in scratch.order.iter().enumerate() {
                    self.live_continuity_scratch[new_idx] = self.resource_match_scratch[old_idx];
                }
                std::mem::swap(
                    &mut self.resource_match_scratch,
                    &mut self.live_continuity_scratch,
                );
            }
        } else {
            for idx in 0..count {
                self.nodes[idx].active = scratch.candidate_active[idx];
                self.nodes[idx].refresh_modulated();
                self.node_latencies[idx] = scratch.candidate_latencies[idx];
            }
            self.modulation.refresh_node_target_indices(&mut self.nodes);
            self.modulation.invalidate_caches();
        }
        self.commit_validated_latencies_and_tail(&mut scratch.tail_scratch);
        if prev_edge_id != source
            && let Some(io) = &mut self.io
        {
            // The liveness scratch is free after commit. Discard pending output
            // history only downstream of the changed audio route.
            let changed = &mut scratch.candidate_active;
            changed.fill(false);
            for (idx, node) in self.nodes.iter().enumerate() {
                changed[idx] = idx == target_new_index
                    || node.sources.iter().enumerate().any(|(port, edge)| {
                        matches!(
                            node.input_signals[port],
                            SignalKind::Audio | SignalKind::Ambisonics
                        ) && edge.is_some_and(|(src, _)| changed[src])
                    });
            }
            for (ring, route) in io.output_pdc.rings.iter_mut().zip(&io.outputs) {
                if let Some(ring) = ring
                    && route.is_some_and(|(src, _, _)| changed[src])
                {
                    ring.reset();
                }
            }
        }
        if prev_edge_id != source
            && let Some(aligner) = self.nodes[target_new_index].input_aligners[port].as_mut()
        {
            aligner.reset();
        }
        self.has_modulated_nodes = super::compile::refresh_voice_owners_and_sub_block(
            &mut self.nodes,
            !self.feedback_buses.is_empty(),
        );
        self.refresh_fast_dispatch_metadata();
        if !self.parallel_dag.rebuild_in_place(&self.nodes) {
            self.parallel_dag.fallback_sequential();
        }
        self.demand_active.fill(true);
        self.node_sleeping.fill(false);
        self.node_sleep_state.fill(SLEEP_AWAKE);
        self.node_scratch_zeroed.fill(false);
        self.node_cv_zero_state.fill(0);
        self.demand_dirty.store(true, Ordering::Relaxed);
        self.node_output_silent.fill(false);
        self.node_silent_samples.fill(0);
        Ok(())
    }

    /// Host-facing capabilities a prepared custom node's factory declared;
    /// `None` for core kernels and absent nodes. Hosts scope meter bands,
    /// resource slots and commands by these before addressing a node.
    pub fn node_capabilities(&self, node: NodeId) -> Option<NodeCapabilities> {
        let entry = &self.nodes[self.find_node(node)?];
        match &entry.kernel {
            Kernel::Custom { caps, .. } => Some(*caps),
            _ => None,
        }
    }

    /// Effective event capabilities for a node and every active downstream
    /// MIDI node reachable from it in this compiled plan.
    ///
    /// Intersects `supports_note_occurrence_id`, `supports_panic`,
    /// `supports_note_expression`, and `supports_poly_pressure` across the
    /// entry node AND every reachable active MIDI consumer so a native router
    /// chain (`Router1 -> Router2 -> LegacySink` or heterogeneous fan-out)
    /// can NEVER falsely claim native support when any downstream sink lacks
    /// that capability.
    pub fn effective_midi_capabilities(&self, entry: NodeId) -> Option<NodeCapabilities> {
        let start = self.find_node(entry)?;
        let mut visited = vec![false; self.nodes.len()];
        let mut stack = vec![start];
        visited[start] = true;
        let mut effective = Self::kernel_event_capabilities(&self.nodes[start].kernel);

        while let Some(source) = stack.pop() {
            for (idx, child) in self.nodes.iter().enumerate().skip(source + 1) {
                if visited[idx] || !child.active {
                    continue;
                }
                let receives_midi =
                    child
                        .input_signals
                        .iter()
                        .zip(&child.sources)
                        .any(|(sig, src)| {
                            *sig == SignalKind::Midi
                                && matches!(src, Some((src_idx, _)) if *src_idx == source)
                        });
                if receives_midi {
                    visited[idx] = true;
                    effective = effective.intersect_event_capabilities(
                        Self::kernel_event_capabilities(&child.kernel),
                    );
                    stack.push(idx);
                }
            }
        }
        Some(effective)
    }

    /// Negotiate whether delivering `kind` to `entry` preserves full fidelity
    /// across `entry` and EVERY active downstream MIDI consumer reachable from
    /// `entry`. Returns `None` if `entry` is not in the compiled plan.
    pub fn negotiate_event_route(
        &self,
        entry: NodeId,
        kind: EventKind,
    ) -> Option<crate::custom_node::EventNegotiation> {
        self.effective_midi_capabilities(entry)
            .map(|caps| caps.negotiate_event(kind))
    }

    fn kernel_event_capabilities(kernel: &Kernel) -> NodeCapabilities {
        match kernel {
            Kernel::Custom { caps, .. } => *caps,
            Kernel::MidiInput | Kernel::MidiOutput | Kernel::MidiVelocityMapper(_) => {
                NodeCapabilities {
                    supports_note_occurrence_id: true,
                    supports_note_expression_id: true,
                    supports_panic: true,
                    supports_note_expression: true,
                    supports_poly_pressure: true,
                    ..NodeCapabilities::NONE
                }
            }
            Kernel::MidiChannelSplit(_)
            | Kernel::MidiNoteSplit(_)
            | Kernel::MidiTranspose(_)
            | Kernel::MidiNoteFilter(_)
            | Kernel::MidiScaleQuantizer(_) => NodeCapabilities {
                supports_note_occurrence_id: true,
                supports_note_expression_id: true,
                supports_panic: true,
                ..NodeCapabilities::NONE
            },
            Kernel::VoiceSynth(_) | Kernel::VoiceAllocator(_) => NodeCapabilities {
                supports_note_occurrence_id: true,
                supports_note_expression_id: true,
                supports_panic: true,
                supports_note_expression: true,
                supports_poly_pressure: true,
                ..NodeCapabilities::NONE
            },
            _ => NodeCapabilities::NONE,
        }
    }

    /// Snapshot one analyzer band after a completed block. No audio-thread allocation.
    pub fn node_meter(&self, node: NodeId, band: usize) -> Option<f32> {
        if node == 0 {
            let slot = band / crate::morph::MORPH_METER_COUNT;
            let sub = band % crate::morph::MORPH_METER_COUNT;
            if slot >= self.morph_banks.len() {
                return None;
            }
            let active = self.morph_banks[slot]
                .binding
                .is_some_and(|bind| bind.active);
            if let Some(bank) = &self.morph_banks[slot].bank {
                return bank.meter(sub, active);
            }
            return Some(0.0);
        }
        let entry = &self.nodes[self.find_node(node)?];
        match &entry.kernel {
            Kernel::AttenuverterBias(control) if band == 0 => Some(control.meter()),
            Kernel::SampleHold(control) if band == 0 => Some(control.meter()),
            Kernel::CvMix(control) if band == 0 => Some(control.meter()),
            Kernel::CvCompare(control) if band == 0 => Some(control.gate()),
            Kernel::CvCompare(control) if band == 1 => Some(control.trigger()),
            Kernel::CvRange(control) if band == 0 => Some(control.output()),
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
            Kernel::Oscillator(oscillator) => oscillator.meter(band),
            Kernel::AudioTap(tap) => tap.meter(band),
            Kernel::Custom { node, .. } => node.meter(band),
            _ => None,
        }
    }

    /// Read an actual DSP target, rather than reconstructing an accepted value
    /// in a host. Unsupported target introspection is explicit.
    pub fn parameter_target(&self, node: NodeId, parameter: u32) -> Option<f32> {
        let index = self.find_node(node)?;
        let entry = &self.nodes[index];
        if let Some(base) = self.param_offsets.base_for(index, parameter, entry) {
            return Some(base);
        }
        if let Some(slot) = entry.parameter_port_slot(parameter)
            && (entry.sources[entry.signal_inputs + slot].is_some()
                || self.modulation.is_param_modulated(index, parameter))
        {
            return Some(entry.parameter_ports[slot].1);
        }
        entry.kernel.target_parameter(parameter)
    }
}
