use super::*;

impl ExecutionPlan {
    /// Pre-flight audio-thread validation before committing an atomic parameter
    /// batch. Verifies the target exists, the value is finite, and any
    /// `CustomNode::validate_parameter` pre-flight check passes before mutating
    /// node state.
    pub fn validate_parameter(&self, node: NodeId, parameter: u32, value: f32) -> bool {
        self.validate_parameter_for_batch(node, parameter, value, false)
    }

    /// Pre-flight audio-thread validation for a parameter transaction.
    ///
    /// When `multi_edit` is `true`, custom nodes must also declare
    /// [`NodeCapabilities::supports_atomic_parameter_commit`] so no earlier edit
    /// in the batch can trigger irreversible DSP or MIDI side effects before a
    /// later custom setter refuses.
    pub fn validate_parameter_for_batch(
        &self,
        node: NodeId,
        parameter: u32,
        value: f32,
        multi_edit: bool,
    ) -> bool {
        if !value.is_finite() || self.parameter_target(node, parameter).is_none() {
            return false;
        }
        let Some(index) = self.find_node(node) else {
            return false;
        };
        if let Kernel::Custom { node, caps, .. } = &self.nodes[index].kernel {
            if multi_edit && !caps.supports_atomic_parameter_commit {
                return false;
            }
            return node.validate_parameter(parameter, value);
        }
        true
    }

    pub fn set_parameter(&mut self, node: NodeId, parameter: u32, value: f32) -> bool {
        let Some(index) = self.find_node(node) else {
            return false;
        };
        if value.is_finite()
            && let Some(slot) = self.nodes[index].parameter_port_slot(parameter)
        {
            self.nodes[index].parameter_ports[slot].1 = value;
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
        } else if let Kernel::MidiChannelSplit(effect) = &mut self.nodes[index].kernel {
            let mut split_out = SplitEvents::new();
            if !effect.set_parameter(parameter, value, &mut split_out) {
                return false;
            }
            self.route_split_outputs(index, &split_out, 0);
            true
        } else if let Kernel::MidiNoteSplit(effect) = &mut self.nodes[index].kernel {
            let mut split_out = SplitEvents::new();
            if !effect.set_parameter(parameter, value, &mut split_out) {
                return false;
            }
            self.route_split_outputs(index, &split_out, 0);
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

    pub(super) fn route_midi_outputs(
        &mut self,
        source: usize,
        events: &[EventKind],
        offset: usize,
    ) {
        self.midi_stack.clear();
        self.push_midi_children(source, 0, events);
        self.drain_midi_stack(offset);
    }

    pub(super) fn route_split_outputs(
        &mut self,
        source: usize,
        split_out: &SplitEvents,
        offset: usize,
    ) {
        self.midi_stack.clear();
        self.push_midi_children(source, 1, split_out.port(1));
        self.push_midi_children(source, 0, split_out.port(0));
        self.drain_midi_stack(offset);
    }

    fn drain_midi_stack(&mut self, offset: usize) {
        while let Some((index, input_port, event)) = self.midi_stack.pop() {
            let mut out = [EventKind::AllNotesOff; MAX_OUTPUT_EVENTS];
            let mut split_out = SplitEvents::new();
            let now = self.frame_clock.saturating_add(offset as u64);
            let mut is_split = false;
            let count = match &mut self.nodes[index].kernel {
                Kernel::MidiInput => {
                    out[0] = event;
                    1
                }
                Kernel::MidiOutput => {
                    if self.midi_output_events.len() < MIDI_OUTPUT_CAPACITY {
                        self.midi_output_events.push(TimedEvent {
                            offset,
                            node: self.nodes[index].id,
                            kind: event,
                        });
                    }
                    0
                }
                Kernel::MidiTranspose(effect) => effect.handle(event, &mut out),
                Kernel::MidiNoteFilter(effect) => effect.handle(event, &mut out),
                Kernel::MidiScaleQuantizer(effect) => effect.handle(event, &mut out),
                Kernel::MidiVelocityMapper(effect) => effect.handle(event, &mut out),
                Kernel::MidiArpeggiator(effect) => effect.handle(event, now, &mut out),
                Kernel::MidiSwitch(effect) => effect.handle(input_port, event, &mut out),
                Kernel::MidiMerge(effect) => effect.handle(input_port, event, &mut out),
                Kernel::MidiChannelSplit(effect) => {
                    effect.handle(event, &mut split_out);
                    is_split = true;
                    0
                }
                Kernel::MidiNoteSplit(effect) => {
                    effect.handle(event, &mut split_out);
                    is_split = true;
                    0
                }
                Kernel::Custom { node, spec, .. } => {
                    node.send_event(event);
                    if spec.outputs.iter().any(|p| p.signal == SignalKind::Midi) {
                        let mut custom_buf = [(0usize, EventKind::AllNotesOff); 32];
                        let emitted = node.drain_midi_output(&mut custom_buf);
                        for &(port, ev) in custom_buf[..emitted].iter().rev() {
                            self.push_midi_children(index, port, &[ev]);
                        }
                    }
                    0
                }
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
                    | Kernel::MidiMerge(_)
            ) {
                self.record_midi_effect(index, Some(event), &out[..count], offset);
            } else if matches!(&self.nodes[index].kernel, Kernel::MidiArpeggiator(_)) && count > 0 {
                self.record_midi_effect(index, None, &out[..count], offset);
            }
            if is_split {
                self.push_midi_children(index, 1, split_out.port(1));
                self.push_midi_children(index, 0, split_out.port(0));
            } else {
                self.push_midi_children(index, 0, &out[..count]);
            }
        }
    }

    fn push_midi_children(&mut self, source: usize, output_port: usize, events: &[EventKind]) {
        for event in events.iter().rev() {
            for index in (source + 1..self.nodes.len()).rev() {
                let child = &self.nodes[index];
                if !child.active {
                    continue;
                }
                for (input_port, (signal, input)) in
                    child.input_signals.iter().zip(&child.sources).enumerate()
                {
                    if *signal == SignalKind::Midi
                        && *input == Some((source, output_port))
                        && self.midi_stack.len() < self.midi_stack.capacity()
                    {
                        self.midi_stack.push((index, input_port, *event));
                    }
                }
            }
        }
    }

    pub(super) fn dispatch_event(&mut self, target: NodeId, event: EventKind, offset: usize) {
        let Some(index) = self.find_node(target) else {
            return;
        };
        let mut out = [EventKind::AllNotesOff; MAX_OUTPUT_EVENTS];
        let mut split_out = SplitEvents::new();
        let mut is_split = false;
        let now = self.frame_clock.saturating_add(offset as u64);
        let count = match &mut self.nodes[index].kernel {
            Kernel::MidiInput => {
                out[0] = event;
                1
            }
            Kernel::MidiOutput => {
                if self.midi_output_events.len() < MIDI_OUTPUT_CAPACITY {
                    self.midi_output_events.push(TimedEvent {
                        offset,
                        node: self.nodes[index].id,
                        kind: event,
                    });
                }
                0
            }
            Kernel::MidiTranspose(effect) => effect.handle(event, &mut out),
            Kernel::MidiNoteFilter(effect) => effect.handle(event, &mut out),
            Kernel::MidiScaleQuantizer(effect) => effect.handle(event, &mut out),
            Kernel::MidiVelocityMapper(effect) => effect.handle(event, &mut out),
            Kernel::MidiArpeggiator(effect) => effect.handle(event, now, &mut out),
            Kernel::MidiSwitch(effect) => effect.handle(0, event, &mut out),
            Kernel::MidiMerge(effect) => effect.handle(0, event, &mut out),
            Kernel::MidiChannelSplit(effect) => {
                effect.handle(event, &mut split_out);
                is_split = true;
                0
            }
            Kernel::MidiNoteSplit(effect) => {
                effect.handle(event, &mut split_out);
                is_split = true;
                0
            }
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
                | Kernel::MidiMerge(_)
        ) {
            self.record_midi_effect(index, Some(event), &out[..count], offset);
        } else if matches!(&self.nodes[index].kernel, Kernel::MidiArpeggiator(_)) && count > 0 {
            self.record_midi_effect(index, None, &out[..count], offset);
        }
        if is_split {
            self.route_split_outputs(index, &split_out, offset);
        } else {
            self.route_midi_outputs(index, &out[..count], offset);
        }
    }

    /// Replace decoded sample storage between process calls. No decoding or allocation in process.
    pub fn load_sample_stereo(&mut self, node: NodeId, stereo: Vec<f32>, source_rate: f32) -> bool {
        let Some(index) = self.find_node(node) else {
            return false;
        };
        match &mut self.nodes[index].kernel {
            // Pack/custom nodes (e.g. a dynamically loaded granulator/sampler/looper) take
            // the same stereo PCM through the typed resource port.
            Kernel::Custom { node, .. } => node.receive_resource(
                0,
                manifold_node::resource::STEREO_PCM,
                &[source_rate],
                &stereo,
            ),
            _ => false,
        }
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
        let Some(index) = self.find_node(node) else {
            return false;
        };
        match &mut self.nodes[index].kernel {
            Kernel::Custom { node, .. } => node.receive_resource(slot, kind, meta, data),
            _ => false,
        }
    }

    /// Apply a node-defined command to a custom/pack node between process calls.
    pub fn apply_node_command(&mut self, node: NodeId, opcode: u32, args: &[f32]) -> bool {
        let Some(index) = self.find_node(node) else {
            return false;
        };
        match &mut self.nodes[index].kernel {
            Kernel::Custom { node, .. } => node.apply_command(opcode, args),
            _ => false,
        }
    }

    /// Bind `target` to `source`'s prepared resource in `slot` without copying
    /// (`CustomNode::share_resource_with`). Control thread, between blocks.
    pub fn share_node_resource(&mut self, source: NodeId, target: NodeId, slot: u32) -> bool {
        let Some(source) = self.find_node(source) else {
            return false;
        };
        let Some(target) = self.find_node(target) else {
            return false;
        };
        if source == target {
            return false;
        }
        let (source, target) = if source < target {
            let (head, tail) = self.nodes.split_at_mut(target);
            (&head[source], &mut tail[0])
        } else {
            let (head, tail) = self.nodes.split_at_mut(source);
            (&tail[0], &mut head[target])
        };
        match (&source.kernel, &mut target.kernel) {
            (Kernel::Custom { node: source, .. }, Kernel::Custom { node: target, .. }) => {
                source.share_resource_with(slot, target.as_mut())
            }
            _ => false,
        }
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
        let index = self.find_node(node)?;
        match &self.nodes[index].kernel {
            Kernel::Custom { node, .. } => {
                node.export_resource(slot, kind, offset, meta_out, data_out)
            }
            Kernel::AudioTap(tap) => tap.export_resource(slot, kind, offset, meta_out, data_out),
            _ => None,
        }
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
        let _denormals = crate::denormals::NoDenormals::enter();
        let frames = input[0].len();
        if let Some([left, right]) = sidechain {
            assert_eq!(left.len(), frames);
            assert_eq!(right.len(), frames);
        }
        self.validate_events(events, frames)?;
        self.midi_output_events.clear();
        if self.transport.valid {
            for node in &mut self.nodes {
                if node.active
                    && let Kernel::MidiArpeggiator(arp) = &mut node.kernel
                {
                    arp.apply_host_transport(self.transport);
                }
            }
        }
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
            let max_step = if self.has_modulated_nodes {
                position + CONTROL_SUB_BLOCK
            } else {
                frames
            };
            let at = external.min(internal).min(max_step).min(frames);
            if at > position {
                self.render_audio_span(
                    [&left_in[position..at], &right_in[position..at]],
                    sidechain.map(|[left, right]| [&left[position..at], &right[position..at]]),
                    Some([&mut left_out[position..at], &mut right_out[position..at]]),
                    None,
                    0,
                    position,
                    at - position,
                );
                self.advance_transport(at - position);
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
                .find_node(event.node)
                .is_some_and(|idx| self.nodes[idx].kernel.accepts_events())
            {
                return Err(EventError::UnknownTarget);
            }
            previous_offset = event.offset;
        }
        Ok(())
    }

    /// `frames` may be smaller than prepared capacity. Buffers are planar stereo.
    pub fn process(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let _ = self.process_with_events(input, output, &[]);
    }

    pub fn process_with_sidechain(
        &mut self,
        input: [&[f32]; 2],
        sidechain: [&[f32]; 2],
        output: [&mut [f32]; 2],
    ) {
        let _ = self.process_with_events_sidechain(input, Some(sidechain), output, &[]);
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

    /// Universal opt-in zero-CPU demand-liveness backward pass (zero allocation).
    /// Walks backward from audio outputs & always-active roots, skipping dry/muted/
    /// unselected upstream audio branches of `LinearBlend`, `AudioSwitch`,
    /// `Crossfader`, `Gain`, `FixedGain`, `Sum2`, and `Mixer`, while always keeping
    /// control/CV/MIDI modulation sources alive so live controls wake slots instantly.
    fn compute_demand_active(&mut self) {
        self.demand_active.fill(false);
        if let Some(out) = self.output_index
            && out < self.nodes.len()
            && self.nodes[out].active
        {
            self.demand_active[out] = true;
        }
        if let Some(ref io) = self.io {
            for &(node_idx, _, _) in io.outputs.iter().flatten() {
                if node_idx < self.nodes.len() && self.nodes[node_idx].active {
                    self.demand_active[node_idx] = true;
                }
            }
        }
        for (idx, node) in self.nodes.iter().enumerate() {
            if node.active && (node.always_active || node.processing_root) {
                self.demand_active[idx] = true;
            }
        }
        for index in (0..self.nodes.len()).rev() {
            if !self.demand_active[index] || !self.nodes[index].active {
                continue;
            }
            if let Kernel::FeedbackReturn(ret) = &self.nodes[index].kernel {
                let target_bus = ret.bus_id;
                for (send_idx, send_node) in self.nodes.iter().enumerate() {
                    if send_node.active
                        && matches!(&send_node.kernel, Kernel::FeedbackSend(send) if send.bus_id == target_bus)
                    {
                        self.demand_active[send_idx] = true;
                    }
                }
            }
            let sig_inputs = self.nodes[index].signal_inputs;
            let num_ports = self.nodes[index].sources.len();
            for port in 0..num_ports {
                let Some((src, _)) = self.nodes[index].sources[port] else {
                    continue;
                };
                if !self.nodes[src].active {
                    continue;
                }
                let is_audio_sig = port < sig_inputs
                    && matches!(
                        self.nodes[index].input_signals.get(port),
                        Some(SignalKind::Audio | SignalKind::Ambisonics)
                    );
                let needed = if !is_audio_sig {
                    true
                } else {
                    match &self.nodes[index].kernel {
                        Kernel::LinearBlend { mix } => match port {
                            0 => *mix < 1.0 - 1e-6,
                            1 => *mix > 1e-6,
                            _ => true,
                        },
                        Kernel::AudioSwitch(sw) => {
                            let m = sw.mix();
                            let tgt = sw.target_parameter(0).unwrap_or(0.0);
                            match port {
                                0 => m < 1.0 - 1e-4 || tgt < 0.5,
                                1 => m > 1e-4 || tgt >= 0.5,
                                _ => true,
                            }
                        }
                        Kernel::Crossfader(st) => {
                            let mix_zero = st.current[2] <= 1e-6 && st.target[2] <= 1e-6;
                            let mix_full =
                                st.current[2] >= 1.0 - 1e-6 && st.target[2] >= 1.0 - 1e-6;
                            let full_a = st.current[0] <= -0.9999 && st.target[0] <= -0.9999;
                            let full_b = st.current[0] >= 0.9999 && st.target[0] >= 0.9999;
                            match port {
                                0 => !(mix_full && full_b),
                                1 => !(mix_zero || full_a),
                                _ => true,
                            }
                        }
                        Kernel::Gain {
                            target,
                            current,
                            muted,
                            ..
                        } => !((*muted || target.abs() <= 1e-7) && current.abs() <= 1e-7),
                        Kernel::FixedGain { gain } => gain.abs() > 1e-7,
                        Kernel::Sum2 { gain_a, gain_b } => match port {
                            0 => gain_a.abs() > 1e-7,
                            1 => gain_b.abs() > 1e-7,
                            _ => true,
                        },
                        Kernel::Mixer(st) => {
                            if st.master.abs() <= 1e-7 && st.target_master.abs() <= 1e-7 {
                                false
                            } else if port < st.gains.len() {
                                st.gains[port].abs() > 1e-7 || st.target_gains[port].abs() > 1e-7
                            } else {
                                true
                            }
                        }
                        _ => true,
                    }
                };
                if needed {
                    self.demand_active[src] = true;
                }
            }
        }
    }

    // Internal DSP span dispatcher carrying explicit input and block-relative MIDI offsets.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn render_audio_span(
        &mut self,
        input: [&[f32]; 2],
        sidechain: Option<[&[f32]; 2]>,
        output: Option<[&mut [f32]; 2]>,
        io_input: Option<&InputBuffers<'_, '_, '_>>,
        input_offset: usize,
        midi_offset: usize,
        frames: usize,
    ) {
        assert!(frames <= self.max_frames);
        let transport_span = self.compute_span_for_frames(frames);
        self.current_transport_span = transport_span;
        for bus in &mut self.feedback_buses {
            bus.has_written = false;
        }
        if self.idle_sleep {
            self.compute_demand_active();
        }
        for index in 0..self.nodes.len() {
            if !self.nodes[index].active {
                continue;
            }
            if self.idle_sleep {
                if !self.demand_active[index] {
                    if !self.node_sleeping[index] {
                        let slot = self.nodes[index].scratch_slot;
                        let buf = &mut self.scratch_pool[slot];
                        buf[..frames].fill(0.0);
                        buf[self.max_frames..self.max_frames + frames].fill(0.0);
                        for extra in &mut self.nodes[index].additional_outputs {
                            extra[..frames].fill(0.0);
                            extra[self.max_frames..self.max_frames + frames].fill(0.0);
                        }
                        self.node_sleeping[index] = true;
                        self.node_output_silent[index] = true;
                        self.node_silent_samples[index] = 0;
                    }
                    continue;
                }
                if self.node_sleeping[index] {
                    self.node_sleeping[index] = false;
                    self.node_silent_samples[index] = 0;
                    self.node_output_silent[index] = false;
                    if self.nodes[index].is_audio_fx {
                        self.nodes[index].kernel.reset_processing();
                    }
                }
                if let Some(tail) = self.nodes[index].idle_tail_samples {
                    let sig_inputs = self.nodes[index].signal_inputs;
                    let mut all_audio_silent = true;
                    for port in 0..sig_inputs {
                        if matches!(
                            self.nodes[index].input_signals.get(port),
                            Some(SignalKind::Audio | SignalKind::Ambisonics)
                        ) && let Some((src, _)) = self.nodes[index].sources[port]
                            && !self.node_output_silent[src]
                        {
                            all_audio_silent = false;
                            break;
                        }
                    }
                    if all_audio_silent {
                        if self.node_output_silent[index] && self.node_silent_samples[index] >= tail
                        {
                            self.node_sleeping[index] = true;
                            continue;
                        }
                        self.node_silent_samples[index] =
                            self.node_silent_samples[index].saturating_add(frames as u32);
                    } else {
                        self.node_silent_samples[index] = 0;
                    }
                }
            }
            if let Some((alloc_idx, voice_idx)) = self.nodes[index].voice_owner {
                let allow_post_release = self.nodes[index].voice_sleep_post_release;
                let sleeping = match &self.nodes[alloc_idx].kernel {
                    Kernel::VoiceAllocator(alloc) => {
                        let has_level = self.nodes[alloc_idx]
                            .sources
                            .get(1 + voice_idx)
                            .is_some_and(|s| s.is_some());
                        alloc.is_voice_sleeping(voice_idx, has_level, allow_post_release)
                    }
                    _ => false,
                };
                if sleeping {
                    let slot = self.nodes[index].scratch_slot;
                    let buf = &mut self.scratch_pool[slot];
                    buf[..frames].fill(0.0);
                    buf[self.max_frames..self.max_frames + frames].fill(0.0);
                    for extra in &mut self.nodes[index].additional_outputs {
                        extra[..frames].fill(0.0);
                        extra[self.max_frames..self.max_frames + frames].fill(0.0);
                    }
                    if !self.nodes[index].ambisonics_output.is_empty() {
                        for ch in 0..crate::FOA_CHANNELS {
                            let base = ch * self.max_frames;
                            self.nodes[index].ambisonics_output[base..base + frames].fill(0.0);
                        }
                    }
                    continue;
                }
            }
            if matches!(self.nodes[index].kernel, Kernel::CvFeedback) {
                // Copy the source's previous-span output; it may sit anywhere
                // in the order. The scratch swap allocates nothing.
                let current_slot = self.nodes[index].scratch_slot;
                let mut scratch = std::mem::take(&mut self.scratch_pool[current_slot]);
                match self.nodes[index].sources[0] {
                    Some((source, output_port)) => {
                        if output_port != 0 || self.nodes[source].scratch_slot != current_slot {
                            let buffer = if output_port == 0 {
                                &self.scratch_pool[self.nodes[source].scratch_slot]
                            } else {
                                &self.nodes[source].additional_outputs[output_port - 1]
                            };
                            scratch[..frames].copy_from_slice(&buffer[..frames]);
                            scratch[self.max_frames..self.max_frames + frames].copy_from_slice(
                                &buffer[self.max_frames..self.max_frames + frames],
                            );
                        }
                    }
                    None => {
                        scratch[..frames].fill(0.0);
                        scratch[self.max_frames..self.max_frames + frames].fill(0.0);
                    }
                }
                self.scratch_pool[current_slot] = scratch;
                continue;
            }
            let current_slot = self.nodes[index].scratch_slot;
            let mut current_scratch = std::mem::take(&mut self.scratch_pool[current_slot]);
            let scratch_pool = &self.scratch_pool;
            let (previous, current_and_later) = self.nodes.split_at_mut(index);
            let current = &mut current_and_later[0];
            // Run any parallel-branch PDC delay aligners before reading audio/Ambisonics sources.
            for port in 0..current.input_aligners.len() {
                if let (Some(aligner), Some((src, output_port))) =
                    (current.input_aligners[port].as_mut(), current.sources[port])
                {
                    match current.input_signals[port] {
                        SignalKind::Ambisonics => {
                            let buffer = if output_port == 0 {
                                &previous[src].ambisonics_output
                            } else {
                                &previous[src].additional_outputs[output_port - 1]
                            };
                            aligner.process_planar(buffer, frames, frames, frames);
                        }
                        _ => {
                            let buffer = if output_port == 0 {
                                &scratch_pool[previous[src].scratch_slot]
                            } else {
                                &previous[src].additional_outputs[output_port - 1]
                            };
                            aligner.process_planar(
                                buffer,
                                self.max_frames,
                                self.max_frames,
                                frames,
                            );
                        }
                    }
                }
            }
            // Control-rate parameter modulation (sub-blocked to <= CONTROL_SUB_BLOCK frames):
            // the first frame of each plugged control source sets the parameter for this span.
            // FeedbackZone consumes its own audio-rate CV inputs directly without mutating base params.
            if !matches!(current.kernel, Kernel::FeedbackZone(_)) {
                for slot in 0..current.modulated.len() {
                    let port_index = current.modulated[slot];
                    let Some((source, output_port)) =
                        current.sources[current.signal_inputs + port_index]
                    else {
                        continue;
                    };
                    let buffer = if output_port == 0 {
                        &scratch_pool[previous[source].scratch_slot]
                    } else {
                        &previous[source].additional_outputs[output_port - 1]
                    };
                    let value = buffer[0];
                    let id = current.parameter_ports[port_index].0;
                    current.kernel.set_parameter(id, value);
                }
            }
            let host_input = if let (Some(buses), Some(io)) = (io_input, self.io.as_ref()) {
                current.host_input.unwrap_or([None; 2]).map(|route| {
                    route
                        .and_then(|r| buses.channel(r, &io.input_offsets))
                        .map(|samples| &samples[input_offset..input_offset + frames])
                        .unwrap_or(&self.silence[..frames])
                })
            } else if matches!(current.kernel, Kernel::InputSidechain) {
                sidechain.unwrap_or([&self.silence[..frames]; 2])
            } else {
                input
            };
            let source = |port: usize, channel: usize| -> &[f32] {
                match current.sources[port] {
                    None => {
                        &self.silence[channel * self.max_frames..channel * self.max_frames + frames]
                    }
                    Some((source, output_port)) => {
                        if let Some(aligner) = current.input_aligners[port].as_ref() {
                            return aligner.output(channel, frames);
                        }
                        let buffer = if output_port == 0 {
                            &scratch_pool[previous[source].scratch_slot]
                        } else {
                            &previous[source].additional_outputs[output_port - 1]
                        };
                        &buffer[channel * self.max_frames..channel * self.max_frames + frames]
                    }
                }
            };
            // A `partials` input reads the set its producer published this
            // block together with the producer's revision, so a consumer only
            // reloads when the set changed.
            let (left, right) = current_scratch.split_at_mut(self.max_frames);
            let left = &mut left[..frames];
            let right = &mut right[..frames];
            match &mut current.kernel {
                Kernel::MidiInput
                | Kernel::MidiOutput
                | Kernel::MidiMerge(_)
                | Kernel::MidiChannelSplit(_)
                | Kernel::MidiNoteSplit(_)
                | Kernel::MidiTranspose(_)
                | Kernel::MidiNoteFilter(_)
                | Kernel::MidiArpeggiator(_)
                | Kernel::MidiScaleQuantizer(_)
                | Kernel::MidiVelocityMapper(_)
                | Kernel::MidiSwitch(_) => {
                    left.fill(0.0);
                    right.fill(0.0);
                }
                Kernel::FeedbackZone(zone) => {
                    let from_left = source(0, 0);
                    let from_right = source(0, 1);
                    let delay_cv = current
                        .sources
                        .get(current.signal_inputs)
                        .and_then(|s| s.map(|_| source(current.signal_inputs, 0)));
                    let fb_cv = current
                        .sources
                        .get(current.signal_inputs + 1)
                        .and_then(|s| s.map(|_| source(current.signal_inputs + 1, 0)));
                    zone.process_stereo(from_left, from_right, delay_cv, fb_cv, left, right);
                }
                Kernel::FeedbackSend(state) => {
                    let from_left = source(0, 0);
                    let from_right = source(0, 1);
                    left.copy_from_slice(from_left);
                    right.copy_from_slice(from_right);
                    if let Some(bus) = self.feedback_buses.get_mut(state.bus_slot) {
                        let write_base = bus.write;
                        let mask = bus.mask;
                        let additive = bus.has_written;
                        let drive_scale = 1.0 + state.drive * 4.0;
                        let inv_drive = if state.drive > 1e-5 {
                            1.0 / drive_scale.tanh()
                        } else {
                            1.0
                        };
                        for i in 0..frames {
                            let target_g = if state.freeze { 1.0 } else { state.target_gain };
                            state.gain += (target_g - state.gain) * state.smooth;
                            let mut xl = from_left[i];
                            let mut xr = from_right[i];
                            // Optional 5 Hz 1-pole DC blocker prevents runaway offset in nonlinear loops.
                            let dl = xl - state.dc_x[0] + state.dc_r * state.dc_y[0];
                            let dr = xr - state.dc_x[1] + state.dc_r * state.dc_y[1];
                            state.dc_x = [xl, xr];
                            state.dc_y = [dl, dr];
                            if state.dc_block {
                                xl = dl * state.gain;
                                xr = dr * state.gain;
                            } else {
                                xl *= state.gain;
                                xr *= state.gain;
                            }
                            if state.drive > 1e-5 {
                                xl = (xl * drive_scale).tanh() * inv_drive;
                                xr = (xr * drive_scale).tanh() * inv_drive;
                            }
                            if !xl.is_finite() {
                                xl = 0.0;
                            }
                            if !xr.is_finite() {
                                xr = 0.0;
                            }
                            let idx = (write_base + i) & mask;
                            if additive {
                                bus.left[idx] += xl;
                                bus.right[idx] += xr;
                            } else {
                                bus.left[idx] = xl;
                                bus.right[idx] = xr;
                            }
                        }
                        bus.has_written = true;
                    }
                }
                Kernel::FeedbackReturn(state) => {
                    if let Some(bus) = self.feedback_buses.get(state.bus_slot) {
                        let sr = f64::from(self.sample_rate.max(1.0));
                        let min_delay = (CONTROL_SUB_BLOCK as f64 + 2.0).max(34.0);
                        let max_delay =
                            (bus.left.len().saturating_sub(CONTROL_SUB_BLOCK + 4)) as f64;
                        let read_origin = bus.write as f64;
                        let target_r_ms = if state.target_delay_right_ms > 0.0 {
                            state.target_delay_right_ms
                        } else {
                            state.target_delay_ms
                        };
                        for i in 0..frames {
                            state.delay_ms +=
                                (state.target_delay_ms - state.delay_ms) * state.smooth;
                            state.delay_right_ms +=
                                (target_r_ms - state.delay_right_ms) * state.smooth;
                            state.gain += (state.target_gain - state.gain) * state.smooth;
                            state.cross += (state.target_cross - state.cross) * state.smooth;
                            let delay_l = (f64::from(state.delay_ms) * 0.001 * sr)
                                .clamp(min_delay, max_delay);
                            let delay_r = (f64::from(state.delay_right_ms) * 0.001 * sr)
                                .clamp(min_delay, max_delay);
                            let (rl, _) = bus.read_cubic(read_origin - delay_l + i as f64);
                            let (_, rr) = bus.read_cubic(read_origin - delay_r + i as f64);
                            let c = state.cross;
                            let keep = 1.0 - c;
                            left[i] = (rl * keep + rr * c) * state.gain;
                            right[i] = (rr * keep + rl * c) * state.gain;
                        }
                    } else {
                        left.fill(0.0);
                        right.fill(0.0);
                    }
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
                    let steady = (0..3)
                        .all(|index| (state.target[index] - state.current[index]).abs() <= 1e-6);
                    if steady {
                        let t = (0.5 * (state.current[0] + 1.0)).clamp(0.0, 1.0);
                        let (power_b, power_a) = (0.5 * std::f32::consts::PI * t).sin_cos();
                        let curve = state.current[1].clamp(0.0, 1.0);
                        let gain_a = (1.0 - t) * (1.0 - curve) + power_a * curve;
                        let gain_b = t * (1.0 - curve) + power_b * curve;
                        let mix = state.current[2];
                        let total_a = (1.0 - mix) + gain_a * mix;
                        let total_b = gain_b * mix;
                        for frame in 0..frames {
                            left[frame] = a_left[frame] * total_a + b_left[frame] * total_b;
                            right[frame] = a_right[frame] * total_a + b_right[frame] * total_b;
                        }
                    } else {
                        for frame in 0..frames {
                            for index in 0..3 {
                                state.current[index] +=
                                    (state.target[index] - state.current[index]) * state.smoothing;
                            }
                            let t = (0.5 * (state.current[0] + 1.0)).clamp(0.0, 1.0);
                            let (power_b, power_a) = (0.5 * std::f32::consts::PI * t).sin_cos();
                            let curve = state.current[1].clamp(0.0, 1.0);
                            let gain_a = (1.0 - t) * (1.0 - curve) + power_a * curve;
                            let gain_b = t * (1.0 - curve) + power_b * curve;
                            let mix = state.current[2];
                            let dry = 1.0 - mix;
                            left[frame] = a_left[frame] * dry
                                + (a_left[frame] * gain_a + b_left[frame] * gain_b) * mix;
                            right[frame] = a_right[frame] * dry
                                + (a_right[frame] * gain_a + b_right[frame] * gain_b) * mix;
                        }
                    }
                }
                Kernel::Mixer(state) => {
                    let bus_count = state.gains.len();
                    let steady = (state.target_master - state.master).abs() <= 1e-6
                        && (0..bus_count).all(|bus| {
                            (state.target_gains[bus] - state.gains[bus]).abs() <= 1e-6
                                && (state.target_pans[bus] - state.pans[bus]).abs() <= 1e-6
                        });
                    if steady {
                        left[..frames].fill(0.0);
                        right[..frames].fill(0.0);
                        let master = state.master;
                        if master.abs() > 1e-7 {
                            for bus in 0..bus_count {
                                let g = state.gains[bus] * master;
                                if g.abs() <= 1e-7 {
                                    continue;
                                }
                                let t = 0.5 * (state.pans[bus].clamp(-1.0, 1.0) + 1.0);
                                let (pan_right, pan_left) =
                                    (0.5 * std::f32::consts::PI * t).sin_cos();
                                let gl = g * pan_left;
                                let gr = g * pan_right;
                                let src_l = source(bus, 0);
                                let src_r = source(bus, 1);
                                for frame in 0..frames {
                                    left[frame] += src_l[frame] * gl;
                                    right[frame] += src_r[frame] * gr;
                                }
                            }
                        }
                    } else {
                        for frame in 0..frames {
                            let mut out_left = 0.0;
                            let mut out_right = 0.0;
                            for bus in 0..bus_count {
                                state.gains[bus] +=
                                    (state.target_gains[bus] - state.gains[bus]) * state.smoothing;
                                state.pans[bus] +=
                                    (state.target_pans[bus] - state.pans[bus]) * state.smoothing;
                                let t = 0.5 * (state.pans[bus].clamp(-1.0, 1.0) + 1.0);
                                let (pan_right, pan_left) =
                                    (0.5 * std::f32::consts::PI * t).sin_cos();
                                out_left += source(bus, 0)[frame] * state.gains[bus] * pan_left;
                                out_right += source(bus, 1)[frame] * state.gains[bus] * pan_right;
                            }
                            state.master += (state.target_master - state.master) * state.smoothing;
                            left[frame] = out_left * state.master;
                            right[frame] = out_right * state.master;
                        }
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
                Kernel::ControlValue { value } => {
                    left[..frames].fill(*value);
                    right[..frames].fill(*value);
                }
                Kernel::CvFeedback => unreachable!("feedback is copied before the kernel match"),
                Kernel::VoiceAllocator(node) => {
                    // Level feedback is read once per span; lanes hold their
                    // values across the span since events land at span starts.
                    for voice in 0..node.voices() {
                        let level = current.sources[1 + voice].map(|_| source(1 + voice, 0)[0]);
                        node.report_level(voice, level);
                    }
                    let voice_count = node.voices();
                    for voice in 0..voice_count {
                        let values = node.outputs(voice);
                        for (lane, &value) in values.iter().enumerate().take(4) {
                            let port = voice * 4 + lane;
                            let (lane_left, lane_right) = if port == 0 {
                                (&mut *left, &mut *right)
                            } else {
                                let (l, r) = current.additional_outputs[port - 1]
                                    .split_at_mut(self.max_frames);
                                (&mut l[..frames], &mut r[..frames])
                            };
                            lane_left.fill(value);
                            lane_right.fill(value);
                        }
                        let expr = node.expression_outputs(voice);
                        for (lane, &value) in expr.iter().enumerate() {
                            let port = voice_count * 4 + voice * 2 + lane;
                            let (l, r) =
                                current.additional_outputs[port - 1].split_at_mut(self.max_frames);
                            l[..frames].fill(value);
                            r[..frames].fill(value);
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
                    let inputs = [
                        source(0, 0),
                        source(1, 0),
                        source(2, 0),
                        source(3, 0),
                        source(4, 0),
                        source(5, 0),
                        source(6, 0),
                        source(7, 0),
                    ];
                    let select = source(SELECT_INPUTS, 0);
                    for frame in 0..frames {
                        let out = node.process_sample(
                            [
                                inputs[0][frame],
                                inputs[1][frame],
                                inputs[2][frame],
                                inputs[3][frame],
                                inputs[4][frame],
                                inputs[5][frame],
                                inputs[6][frame],
                                inputs[7][frame],
                            ],
                            select[frame],
                        );
                        left[frame] = out;
                        right[frame] = out;
                    }
                }
                Kernel::Clock(node) => {
                    if self.transport.valid
                        && node.sync_host_enabled()
                        && current.sources[1].is_none()
                    {
                        node.apply_host_transport(self.transport);
                    }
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
                Kernel::MidiCv(node) => {
                    node.process(left);
                    right.copy_from_slice(left);
                }
                Kernel::ControlInput(node) => {
                    node.process(left);
                    right.copy_from_slice(left);
                }
                Kernel::LinkClock(node) => {
                    if self.transport.valid {
                        node.apply_host_transport(self.transport);
                    }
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
                        for (lane, value) in [out.beat, out.bar, out.gate, out.tempo, out.playing]
                            .into_iter()
                            .enumerate()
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
                    let lanes = current.additional_outputs.iter_mut().zip(&values[1..3]);
                    for (output, &value) in lanes {
                        let (l, r) = output.split_at_mut(self.max_frames);
                        l[..frames].fill(value);
                        r[..frames].fill(value);
                    }
                }
                Kernel::PitchMotion(node) => {
                    let read = |port: usize, fallback: f32| {
                        current.sources[port].map_or(fallback, |_| source(port, 0)[0])
                    };
                    let gate = current.sources[3].is_none() || source(3, 0)[0] >= 0.5;
                    let values = node.tick(frames, read(0, 0.0), read(1, 0.0), read(2, 0.0), gate);
                    left.fill(values[0]);
                    right.fill(values[0]);
                    let lanes = current.additional_outputs.iter_mut().zip(&values[1..5]);
                    for (output, &value) in lanes {
                        let (l, r) = output.split_at_mut(self.max_frames);
                        l[..frames].fill(value);
                        r[..frames].fill(value);
                    }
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
                    synth.process_block(left, right);
                }
                Kernel::Oscillator(oscillator) => {
                    let sync = current.sources[0].map(|_| source(0, 0));
                    oscillator.process_stereo_block(
                        sync,
                        &mut left[..frames],
                        &mut right[..frames],
                    );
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
                Kernel::AdEnvelope(envelope) => {
                    let from_left = source(0, 0);
                    let from_right = source(0, 1);
                    let trig = source(1, 0);
                    let (level_left, level_right) =
                        current.additional_outputs[0].split_at_mut(self.max_frames);
                    for frame in 0..frames {
                        let level = envelope.step(trig[frame]);
                        left[frame] = from_left[frame] * level;
                        right[frame] = from_right[frame] * level;
                        level_left[frame] = level;
                        level_right[frame] = level;
                    }
                }
                Kernel::DcBlocker(blocker) => {
                    let from_left = source(0, 0);
                    let from_right = source(0, 1);
                    blocker.process_stereo(
                        &from_left[..frames],
                        &from_right[..frames],
                        &mut left[..frames],
                        &mut right[..frames],
                    );
                }
                Kernel::AudioTap(tap) => {
                    let from_left = source(0, 0);
                    let from_right = source(0, 1);
                    tap.process_stereo(
                        &from_left[..frames],
                        &from_right[..frames],
                        &mut left[..frames],
                        &mut right[..frames],
                    );
                }
                Kernel::Panner(panner) => {
                    let from_left = source(0, 0);
                    let from_right = source(0, 1);
                    let cv = current.sources[1].map(|_| &source(1, 0)[..frames]);
                    panner.process_stereo(
                        &from_left[..frames],
                        &from_right[..frames],
                        cv,
                        &mut left[..frames],
                        &mut right[..frames],
                    );
                }
                Kernel::Delay(delay) => {
                    let from_left = source(0, 0);
                    let from_right = source(0, 1);
                    let cv = current.sources[1].map(|_| &source(1, 0)[..frames]);
                    delay.process_stereo(
                        &from_left[..frames],
                        &from_right[..frames],
                        cv,
                        &mut left[..frames],
                        &mut right[..frames],
                    );
                }
                Kernel::NoiseGenerator(noise) => {
                    for frame in 0..frames {
                        let value = noise.process_sample();
                        left[frame] = value[0];
                        right[frame] = value[1];
                    }
                }
                Kernel::Lfo(lfo) => {
                    if self.transport.valid
                        && lfo.sync_enabled()
                        && !current
                            .modulated
                            .iter()
                            .any(|&slot| current.parameter_ports[slot].0 == 4)
                    {
                        lfo.apply_host_transport(self.transport);
                    }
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
                Kernel::Custom { node, spec, .. } => {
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
                        } else if sig == SignalKind::Ambisonics {
                            let foa_len = frames * crate::FOA_CHANNELS;
                            input_left[port] = match current.sources[port] {
                                None => &self.silence[..foa_len],
                                Some((src, out_port)) => {
                                    if let Some(aligner) = current.input_aligners[port].as_ref() {
                                        aligner.output_packed(frames)
                                    } else if out_port == 0 {
                                        &previous[src].ambisonics_output[..foa_len]
                                    } else {
                                        &previous[src].additional_outputs[out_port - 1][..foa_len]
                                    }
                                }
                            };
                            input_right[port] = silence_slice;
                        } else {
                            input_left[port] = source(port, 0);
                            input_right[port] = source(port, 1);
                        }
                    }
                    let mut output_signals = [SignalKind::Audio; MAX_CUSTOM_PORTS];
                    let out_count = spec.outputs.len().min(MAX_CUSTOM_PORTS);
                    for (signal, output) in output_signals.iter_mut().zip(&spec.outputs) {
                        *signal = output.signal;
                    }
                    left.fill(0.0);
                    right.fill(0.0);
                    let foa_len = frames * crate::FOA_CHANNELS;
                    for (idx, extra) in current.additional_outputs.iter_mut().enumerate() {
                        if idx + 1 < out_count {
                            match output_signals[idx + 1] {
                                SignalKind::Partials => {
                                    extra[..crate::PARTIALS_BLOCK_FLOATS].fill(0.0);
                                }
                                SignalKind::Ambisonics => {
                                    extra[..foa_len].fill(0.0);
                                }
                                _ => {
                                    extra[..frames].fill(0.0);
                                    extra[self.max_frames..self.max_frames + frames].fill(0.0);
                                }
                            }
                        } else {
                            extra[..frames].fill(0.0);
                            extra[self.max_frames..self.max_frames + frames].fill(0.0);
                        }
                    }
                    let out0_is_partials =
                        out_count > 0 && output_signals[0] == SignalKind::Partials;
                    let out0_is_ambisonics =
                        out_count > 0 && output_signals[0] == SignalKind::Ambisonics;
                    if out0_is_ambisonics {
                        current.ambisonics_output[..foa_len].fill(0.0);
                    }
                    let mut partials_scratch = [0.0f32; crate::PARTIALS_BLOCK_FLOATS];
                    let mut custom_midi = [(0usize, EventKind::AllNotesOff); 32];
                    let mut custom_midi_count = 0usize;
                    {
                        let out0_left: &mut [f32] = if out0_is_partials {
                            &mut partials_scratch
                        } else if out0_is_ambisonics {
                            &mut current.ambisonics_output[..foa_len]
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
                        )
                        .with_transport(self.transport)
                        .with_transport_span(transport_span);
                        for &port_index in &current.modulated {
                            let param_id = current.parameter_ports[port_index].0;
                            let mod_buf = source(current.signal_inputs + port_index, 0);
                            ctx.push_param_audio(param_id, mod_buf);
                        }
                        node.process(&mut ctx);
                        if output_signals[..out_count].contains(&SignalKind::Midi) {
                            custom_midi_count = node.drain_midi_output(&mut custom_midi);
                        }
                    }
                    if out0_is_partials
                        && (partials_scratch[1..] != current.partial_output[1..]
                            || (current.partial_revision == 0 && partials_scratch[1] > 0.0))
                    {
                        current.partial_revision = current.partial_revision.wrapping_add(1);
                        current.partial_output = partials_scratch;
                        let rev = (current.partial_revision & 0x00FF_FFFF).max(1) as f32;
                        current.partial_output[0] = rev;
                    }
                    // Mirror mono Control outputs into channel 1 to match built-in CV nodes.
                    if out_count > 0 && output_signals[0] == SignalKind::Control {
                        right.copy_from_slice(left);
                    }
                    let extra_signals = output_signals[1..out_count.max(1)].iter();
                    for (signal, output) in extra_signals.zip(current.additional_outputs.iter_mut())
                    {
                        if *signal == SignalKind::Control {
                            let (cl, cr) = output.split_at_mut(self.max_frames);
                            cr[..frames].copy_from_slice(&cl[..frames]);
                        }
                    }
                    if self.idle_sleep {
                        let out_is_audio = current
                            .output_signals
                            .first()
                            .is_some_and(|s| *s == SignalKind::Audio);
                        if out_is_audio {
                            let silent = left[..frames].iter().all(|&v| v.abs() <= 1e-6)
                                && right[..frames].iter().all(|&v| v.abs() <= 1e-6);
                            self.node_output_silent[index] = silent;
                        } else {
                            self.node_output_silent[index] = false;
                        }
                    }
                    self.scratch_pool[current_slot] = current_scratch;
                    if custom_midi_count > 0 {
                        self.midi_stack.clear();
                        for &(port, ev) in custom_midi[..custom_midi_count].iter().rev() {
                            self.push_midi_children(index, port, &[ev]);
                        }
                        self.drain_midi_stack(midi_offset);
                    }
                    continue;
                }
                Kernel::Output => {
                    left.copy_from_slice(source(0, 0));
                    right.copy_from_slice(source(0, 1));
                }
            }
            if self.idle_sleep {
                let out_is_audio = current
                    .output_signals
                    .first()
                    .is_some_and(|s| *s == SignalKind::Audio);
                if out_is_audio {
                    let silent = left[..frames].iter().all(|&v| v.abs() <= 1e-6)
                        && right[..frames].iter().all(|&v| v.abs() <= 1e-6);
                    self.node_output_silent[index] = silent;
                } else {
                    self.node_output_silent[index] = false;
                }
            }
            self.scratch_pool[current_slot] = current_scratch;
        }
        for bus in &mut self.feedback_buses {
            if !bus.has_written {
                for i in 0..frames {
                    let idx = (bus.write + i) & bus.mask;
                    bus.left[idx] = 0.0;
                    bus.right[idx] = 0.0;
                }
            }
            bus.write = (bus.write + frames) & bus.mask;
        }
        if let (Some(output), Some(out_node)) = (output, self.output_index) {
            let result = &self.scratch_pool[self.nodes[out_node].scratch_slot];
            output[0].copy_from_slice(&result[..frames]);
            output[1].copy_from_slice(&result[self.max_frames..self.max_frames + frames]);
        }
    }
}
