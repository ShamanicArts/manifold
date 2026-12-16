use super::*;

impl GraphDescription {
    pub fn compile(
        &self,
        sample_rate: f32,
        max_frames: usize,
    ) -> Result<ExecutionPlan, GraphError> {
        self.compile_inner(sample_rate, max_frames, false, None, &NodeRegistry::new())
    }

    /// Retain disconnected kernels so a bounded route change can activate them later.
    pub fn compile_patchable(
        &self,
        sample_rate: f32,
        max_frames: usize,
    ) -> Result<ExecutionPlan, GraphError> {
        self.compile_inner(sample_rate, max_frames, true, None, &NodeRegistry::new())
    }

    /// Compile arbitrary named host buses and explicit channel maps into the
    /// same execution plan as the DSP graph. No host stereo default is applied.
    pub fn compile_with_io(
        &self,
        sample_rate: f32,
        max_frames: usize,
        patchable: bool,
        layout: &IoLayout,
    ) -> Result<ExecutionPlan, GraphError> {
        layout.validate(self)?;
        self.compile_inner(
            sample_rate,
            max_frames,
            patchable,
            Some(layout),
            &NodeRegistry::new(),
        )
    }

    /// Compile a graph that may contain [`NodeKind::Custom`] nodes resolved
    /// through an external [`NodeRegistry`].
    pub fn compile_with_registry(
        &self,
        sample_rate: f32,
        max_frames: usize,
        patchable: bool,
        layout: Option<&IoLayout>,
        registry: &NodeRegistry,
    ) -> Result<ExecutionPlan, GraphError> {
        if let Some(io) = layout {
            io.validate(self)?;
        }
        self.compile_inner(sample_rate, max_frames, patchable, layout, registry)
    }

    fn compile_inner(
        &self,
        sample_rate: f32,
        max_frames: usize,
        patchable: bool,
        io: Option<&IoLayout>,
        registry: &NodeRegistry,
    ) -> Result<ExecutionPlan, GraphError> {
        if !sample_rate.is_finite()
            || sample_rate <= 1.0
            || max_frames == 0
            || max_frames.checked_mul(2).is_none()
        {
            return Err(GraphError::InvalidPreparation);
        }
        let mut index_by_id = HashMap::with_capacity(self.nodes.len());
        let mut output = None;
        for (index, spec) in self.nodes.iter().enumerate() {
            if index_by_id.insert(spec.id, index).is_some() {
                return Err(GraphError::DuplicateNode(spec.id));
            }
            if !spec.kind.valid() {
                return Err(GraphError::InvalidParameter(spec.id));
            }
            if matches!(spec.kind, NodeKind::Output) && output.replace(index).is_some() {
                return Err(GraphError::WrongOutputCount);
            }
        }
        if output.is_none() && io.is_none() {
            return Err(GraphError::WrongOutputCount);
        }
        let mut sources: Vec<Vec<Option<(usize, usize)>>> = self
            .nodes
            .iter()
            .map(|spec| vec![None; spec.kind.input_count()])
            .collect();
        let mut children = vec![Vec::new(); self.nodes.len()];
        let mut indegree = vec![0usize; self.nodes.len()];
        for edge in &self.connections {
            let from = *index_by_id
                .get(&edge.from)
                .ok_or(GraphError::MissingNode(edge.from))?;
            let to = *index_by_id
                .get(&edge.to)
                .ok_or(GraphError::MissingNode(edge.to))?;
            if matches!(self.nodes[from].kind, NodeKind::Output) {
                return Err(GraphError::OutputAsSource(edge.from));
            }
            if edge.input_port >= self.nodes[to].kind.input_count() {
                return Err(GraphError::InvalidPort(edge.to, edge.input_port));
            }
            let output_signal = self.nodes[from]
                .kind
                .output_port_signal(edge.output_port)
                .ok_or(GraphError::InvalidOutputPort(edge.from, edge.output_port))?;
            if output_signal != self.nodes[to].kind.input_signal(edge.input_port) {
                return Err(GraphError::SignalTypeMismatch(
                    edge.from,
                    edge.to,
                    edge.input_port,
                ));
            }
            if sources[to][edge.input_port]
                .replace((from, edge.output_port))
                .is_some()
            {
                return Err(GraphError::OccupiedPort(edge.to, edge.input_port));
            }
            // A feedback node reads its source's previous block, so the edge
            // into it imposes no ordering and closes no cycle.
            if matches!(self.nodes[to].kind, NodeKind::CvFeedback) {
                continue;
            }
            children[from].push(to);
            indegree[to] += 1;
        }

        let mut ready: VecDeque<_> = indegree
            .iter()
            .enumerate()
            .filter_map(|(index, count)| (*count == 0).then_some(index))
            .collect();
        let mut order = Vec::with_capacity(self.nodes.len());
        while let Some(index) = ready.pop_front() {
            order.push(index);
            for &child in &children[index] {
                indegree[child] -= 1;
                if indegree[child] == 0 {
                    ready.push_back(child);
                }
            }
        }
        if order.len() != self.nodes.len() {
            return Err(GraphError::Cycle);
        }
        if patchable {
            // The output can be retargeted to any prepared upstream branch.
            // Keep it after every candidate, including currently inaudible ones.
            if let Some(output) = output {
                order.retain(|index| *index != output);
                order.push(output);
            }
        }

        // Retrospective captures are processing roots even without an audible route.
        // Their ancestors provide input, while unrelated sources remain parked.
        let mut live = vec![false; self.nodes.len()];
        let mut stack: Vec<_> = if io.is_none() {
            output.into_iter().collect()
        } else {
            Vec::new()
        };
        if let Some(io) = io {
            stack.extend(
                io.output_bindings
                    .iter()
                    .flatten()
                    .map(|b| index_by_id[&b.node]),
            );
        }
        let is_always_active = |kind: &NodeKind| -> bool {
            match kind {
                NodeKind::Custom { spec, .. } => registry
                    .get(&spec.type_id)
                    .is_some_and(|f| f.always_active()),
                _ => false,
            }
        };
        stack.extend(self.nodes.iter().enumerate().filter_map(|(index, node)| {
            (is_always_active(&node.kind)
                || matches!(
                    node.kind,
                    NodeKind::SignalAnalysis { .. } | NodeKind::MidiOutput
                ))
            .then_some(index)
        }));
        while let Some(index) = stack.pop() {
            if live[index] {
                continue;
            }
            live[index] = true;
            for (source, _) in sources[index].iter().flatten() {
                stack.push(*source);
            }
        }
        let mut old_to_new = vec![usize::MAX; self.nodes.len()];
        let order: Vec<usize> = order
            .into_iter()
            .filter(|index| patchable || live[*index])
            .collect();
        for (new, old) in order.iter().enumerate() {
            old_to_new[*old] = new;
        }
        let mut nodes = Vec::new();
        for index in order {
            let kernel = Kernel::from_kind_with_registry(
                self.nodes[index].id,
                &self.nodes[index].kind,
                sample_rate,
                max_frames,
                registry,
            )?;
            let parameter_ports: Vec<(u32, f32)> = self.nodes[index]
                .kind
                .parameter_port_ids()
                .into_iter()
                .map(|id| (id, kernel.target_parameter(id).unwrap_or(0.0)))
                .collect();
            let signal_inputs = self.nodes[index].kind.signal_input_count();
            let modulated = Vec::with_capacity(parameter_ports.len());
            let input_aligners = (0..sources[index].len()).map(|_| None).collect();
            nodes.push(CompiledNode {
                id: self.nodes[index].id,
                kernel,
                sources: sources[index]
                    .iter()
                    .map(|source| source.map(|(old, port)| (old_to_new[old], port)))
                    .collect(),
                input_aligners,
                signal_inputs,
                parameter_ports,
                modulated,
                input_signals: (0..self.nodes[index].kind.input_count())
                    .map(|port| self.nodes[index].kind.input_signal(port))
                    .collect(),
                output_signals: (0..self.nodes[index].kind.output_port_count())
                    .map(|port| self.nodes[index].kind.output_port_signal(port).unwrap())
                    .collect(),
                active: live[index],
                always_active: is_always_active(&self.nodes[index].kind),
                // Analysis is useful with nothing downstream: its readings are
                // observed through node meters, so it runs like a capture.
                processing_root: is_always_active(&self.nodes[index].kind)
                    || matches!(
                        self.nodes[index].kind,
                        NodeKind::SignalAnalysis { .. } | NodeKind::MidiOutput
                    )
                    || io.is_some_and(|layout| {
                        layout
                            .output_bindings
                            .iter()
                            .flatten()
                            .any(|b| b.node == self.nodes[index].id)
                    }),
                host_input: io.and_then(|layout| {
                    layout
                        .input_bindings
                        .iter()
                        .find(|b| b.node == self.nodes[index].id)
                        .map(|b| b.channels)
                }),
                scratch_slot: 0,
                additional_outputs: (1..self.nodes[index].kind.output_port_count())
                    .map(|port| {
                        let min_len = if self.nodes[index].kind.output_port_signal(port)
                            == Some(SignalKind::Partials)
                        {
                            crate::PARTIALS_BLOCK_FLOATS
                        } else {
                            0
                        };
                        vec![0.0; (max_frames * 2).max(min_len)]
                    })
                    .collect(),
                partial_output: [0.0; crate::PARTIALS_BLOCK_FLOATS],
                partial_revision: 0,
                partial_seen: 0,
            });
        }
        for node in &mut nodes {
            node.refresh_modulated();
        }
        let has_modulated_nodes = nodes
            .iter()
            .any(|node| node.active && !node.modulated.is_empty());

        // Compute critical-path audio latencies and insert pre-allocated
        // parallel-branch delay aligners so wet/dry parallel sums never comb-filter.
        let mut node_latencies = vec![0usize; nodes.len()];
        for index in 0..nodes.len() {
            if !nodes[index].active {
                continue;
            }
            let mut arrival = 0usize;
            for (port, signal) in nodes[index].input_signals.iter().enumerate() {
                if *signal == SignalKind::Audio
                    && let Some((src, _)) = nodes[index].sources[port]
                {
                    arrival = arrival.max(node_latencies[src]);
                }
            }
            if arrival > 0 {
                for port in 0..nodes[index].input_signals.len() {
                    if nodes[index].input_signals[port] == SignalKind::Audio
                        && let Some((src, _)) = nodes[index].sources[port]
                    {
                        let delta = arrival.saturating_sub(node_latencies[src]);
                        if delta > 0 {
                            nodes[index].input_aligners[port] =
                                Some(DelayAligner::new(delta, max_frames));
                        }
                    }
                }
            }
            node_latencies[index] = arrival + nodes[index].kernel.latency_samples();
        }

        let mut id_to_index: Vec<(NodeId, usize)> = nodes
            .iter()
            .enumerate()
            .map(|(index, node)| (node.id, index))
            .collect();
        id_to_index.sort_unstable_by_key(|&(id, _)| id);

        let output_index =
            output.and_then(|index| (old_to_new[index] != usize::MAX).then_some(old_to_new[index]));
        let compiled_io = io.map(|layout| CompiledIo {
            layout: layout.clone(),
            input_offsets: layout
                .inputs
                .iter()
                .scan(0, |offset, bus| {
                    let start = *offset;
                    *offset += bus.channels;
                    Some(start)
                })
                .collect(),
            outputs: layout
                .output_bindings
                .iter()
                .map(|binding| {
                    binding.map(|b| (old_to_new[index_by_id[&b.node]], b.port, b.channel))
                })
                .collect(),
        });
        let latency_samples = if let Some(io) = &compiled_io {
            io.outputs
                .iter()
                .flatten()
                .map(|&(node, _, _)| node_latencies[node])
                .max()
                .unwrap_or(0)
        } else if let Some(output) = output_index {
            node_latencies[output]
        } else {
            0
        };

        // Buffer-liveness scratch pool allocation: non-patchable graphs reuse
        // a minimal L1-hot pool of stereo scratch buffers based on topological
        // last-use, pinning outputs and CvFeedback sources. Patchable graphs
        // retain 1:1 slots so zero-alloc live route edits stay invariant.
        let pool_len = if patchable {
            for (index, node) in nodes.iter_mut().enumerate() {
                node.scratch_slot = index;
            }
            nodes.len()
        } else {
            let mut last_use = vec![0usize; nodes.len()];
            for (index, item) in last_use.iter_mut().enumerate() {
                *item = index;
            }
            for (consumer, node) in nodes.iter().enumerate() {
                let is_cv_fb = matches!(node.kernel, Kernel::CvFeedback);
                for &(src, output_port) in node.sources.iter().flatten() {
                    if output_port == 0 {
                        if is_cv_fb {
                            last_use[src] = usize::MAX;
                        } else if last_use[src] < consumer {
                            last_use[src] = consumer;
                        }
                    }
                }
            }
            if let Some(output) = output_index {
                last_use[output] = usize::MAX;
            }
            if let Some(io) = &compiled_io {
                for &(node, port, _) in io.outputs.iter().flatten() {
                    if port == 0 {
                        last_use[node] = usize::MAX;
                    }
                }
            }
            let mut free_slots: Vec<usize> = Vec::new();
            let mut allocated = 0usize;
            for index in 0..nodes.len() {
                let slot = if let Some(reused) = free_slots.pop() {
                    reused
                } else {
                    let next = allocated;
                    allocated += 1;
                    next
                };
                nodes[index].scratch_slot = slot;
                // Release inputs whose last consumer is `index` AFTER assigning
                // `index`'s own slot so a node never aliases any of its inputs.
                for source_entry in nodes[index].sources.clone() {
                    if let Some((src, 0)) = source_entry
                        && last_use[src] == index
                    {
                        let freed = nodes[src].scratch_slot;
                        if !free_slots.contains(&freed) {
                            free_slots.push(freed);
                        }
                    }
                }
                if last_use[index] == index && !free_slots.contains(&slot) {
                    free_slots.push(slot);
                }
            }
            allocated
        };
        let scratch_pool = (0..pool_len).map(|_| vec![0.0; max_frames * 2]).collect();

        let tail_samples = compute_graph_tail_samples(
            &self.nodes,
            &old_to_new,
            &nodes,
            sample_rate,
            latency_samples,
        );

        Ok(ExecutionPlan {
            resource_match_scratch: vec![false; nodes.len()],
            output_index,
            io: compiled_io,
            route_scratch: patchable.then(|| RouteScratch {
                indegree: vec![0; nodes.len()],
                ready: Vec::with_capacity(nodes.len()),
                order: Vec::with_capacity(nodes.len()),
                old_to_new: vec![0; nodes.len()],
                slots: (0..nodes.len()).map(|_| None).collect(),
            }),
            id_to_index,
            nodes,
            sample_rate,
            max_frames,
            scratch_pool,
            silence: vec![0.0; max_frames * 2],
            patchable,
            has_modulated_nodes,
            latency_samples,
            tail_samples,
            node_latencies,
            transport: TransportState::inactive(),
            midi_stack: Vec::with_capacity(
                self.nodes
                    .len()
                    .saturating_mul(MAX_OUTPUT_EVENTS * 2)
                    .max(1),
            ),
            midi_output_events: Vec::with_capacity(MIDI_OUTPUT_CAPACITY),
            midi_trace: [None; MIDI_TRACE_CAPACITY],
            midi_trace_write: 0,
            midi_trace_count: 0,
            midi_trace_sequence: 0,
            frame_clock: 0,
        })
    }
}

/// Derive a safe upper bound on tail samples after audio input ceases.
/// Returns `None` (infinite tail) whenever the graph holds a free-running
/// generator, synth, sampler, looper, or feedback loop.
fn compute_graph_tail_samples(
    specs: &[NodeSpec],
    old_to_new: &[usize],
    compiled: &[CompiledNode],
    sample_rate: f32,
    latency_samples: usize,
) -> Option<u32> {
    let sr = sample_rate.max(1.0) as f64;
    let mut max_tail: u64 = latency_samples as u64;
    for (spec_idx, spec) in specs.iter().enumerate() {
        let new_idx = old_to_new[spec_idx];
        if new_idx == usize::MAX || !compiled[new_idx].active {
            continue;
        }
        let node_tail: Option<u64> = match &spec.kind {
            NodeKind::Oscillator { .. }
            | NodeKind::ExtendedOscillator { .. }
            | NodeKind::PulseOscillator { .. }
            | NodeKind::NoiseGenerator { .. }
            | NodeKind::Constant { .. }
            | NodeKind::VoiceSynth
            | NodeKind::FeedbackZone { .. }
            | NodeKind::CvFeedback => None,
            NodeKind::Delay { max_delay_ms } => {
                Some(((f64::from(*max_delay_ms) * 0.001 * sr) * 4.0).ceil() as u64)
            }
            NodeKind::AdsrEnvelope | NodeKind::AdEnvelope => Some((sr * 2.0).ceil() as u64),
            NodeKind::Custom { spec, .. } => match spec.type_id.as_str() {
                "manifold/main-voice-bank"
                | "manifold/sample-instrument"
                | "manifold/sample-region"
                | "manifold/loop-capture"
                | "manifold/loop-layer"
                | "manifold/retrospective-capture"
                | "manifold/tape-deck"
                | "manifold/granulator"
                | "manifold/sine-bank"
                | "manifold/temporal-resynth" => None,
                "manifold/reverb" | "manifold/shimmer" | "manifold/resonator" => {
                    Some((sr * 8.0).ceil() as u64)
                }
                "manifold/stereo-delay"
                | "manifold/multitap-delay"
                | "manifold/reverse-delay"
                | "manifold/stutter"
                | "manifold/comb"
                | "manifold/allpass" => Some((sr * 4.0).ceil() as u64),
                "manifold/chorus" | "manifold/phaser" | "manifold/pitch-shifter" => {
                    Some((sr * 0.5).ceil() as u64)
                }
                _ => Some(0),
            },
            _ => Some(0),
        };
        let t = node_tail?;
        if t > max_tail {
            max_tail = t;
        }
    }
    Some(max_tail.min(i32::MAX as u64 - 1) as u32)
}
