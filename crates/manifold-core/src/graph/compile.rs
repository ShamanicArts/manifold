use super::*;

impl GraphDescription {
    pub fn capture_ring_bytes(&self, sample_rate: f32) -> Result<usize, GraphError> {
        if !sample_rate.is_finite() || sample_rate <= 1.0 {
            return Err(GraphError::InvalidPreparation);
        }
        #[cfg(not(feature = "pack-looper"))]
        {
            Ok(0)
        }
        #[cfg(feature = "pack-looper")]
        self.nodes.iter().try_fold(0usize, |total, node| {
            let (seconds, buffers): (f32, usize) = match node.kind {
                NodeKind::LoopCapture {
                    capacity_seconds, ..
                }
                | NodeKind::RetrospectiveCapture { capacity_seconds } => (capacity_seconds, 1),
                NodeKind::LoopLayer { capacity_seconds } => (capacity_seconds, 3),
                _ => return Ok(total),
            };
            if !node.kind.valid() {
                return Err(GraphError::InvalidParameter(node.id));
            }
            let frames = (sample_rate * seconds).round();
            if !frames.is_finite() || frames >= (usize::MAX / 24) as f32 {
                return Err(GraphError::ResourceSizeOverflow);
            }
            let bytes = total
                .checked_add((frames as usize).max(1) * 8 * buffers)
                .ok_or(GraphError::ResourceSizeOverflow)?;
            Ok(bytes)
        })
    }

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
        self.compile_inner(sample_rate, max_frames, patchable, Some(layout), &NodeRegistry::new())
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
        self.capture_ring_bytes(sample_rate)?;
        let mut index_by_id = HashMap::with_capacity(self.nodes.len());
        let mut output = None;
        for (index, spec) in self.nodes.iter().enumerate() {
            if index_by_id.insert(spec.id, index).is_some() {
                return Err(GraphError::DuplicateNode(spec.id));
            }
            if !spec.kind.valid() {
                return Err(GraphError::InvalidParameter(spec.id));
            }
            if matches!(spec.kind, NodeKind::Output) {
                if output.replace(index).is_some() {
                    return Err(GraphError::WrongOutputCount);
                }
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
                #[cfg(feature = "pack-looper")]
                NodeKind::RetrospectiveCapture { .. } | NodeKind::LoopLayer { .. } => true,
                NodeKind::Custom { spec, .. } => {
                    registry.get(&spec.type_id).is_some_and(|f| f.always_active())
                }
                _ => false,
            }
        };
        stack.extend(self.nodes.iter().enumerate().filter_map(|(index, node)| {
            (is_always_active(&node.kind) || matches!(node.kind, NodeKind::SignalAnalysis { .. }))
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
        let order: Vec<usize> = order.into_iter().filter(|index| patchable || live[*index]).collect();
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
            nodes.push(CompiledNode {
                id: self.nodes[index].id,
                kernel,
                sources: sources[index]
                    .iter()
                    .map(|source| source.map(|(old, port)| (old_to_new[old], port)))
                    .collect(),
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
                    || matches!(self.nodes[index].kind, NodeKind::SignalAnalysis { .. })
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
                scratch: vec![0.0; max_frames * 2],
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
        Ok(ExecutionPlan {
            resource_match_scratch: vec![false; nodes.len()],
            output_index: output
                .and_then(|index| (old_to_new[index] != usize::MAX).then_some(old_to_new[index])),
            io: io.map(|layout| CompiledIo {
                layout: layout.clone(),
                input_offsets: layout.inputs.iter().scan(0, |offset, bus| {
                    let start = *offset;
                    *offset += bus.channels;
                    Some(start)
                }).collect(),
                outputs: layout
                    .output_bindings
                    .iter()
                    .map(|binding| {
                        binding.map(|b| (old_to_new[index_by_id[&b.node]], b.port, b.channel))
                    })
                    .collect(),
            }),
            route_scratch: patchable.then(|| RouteScratch {
                indegree: vec![0; nodes.len()],
                ready: Vec::with_capacity(nodes.len()),
                order: Vec::with_capacity(nodes.len()),
                old_to_new: vec![0; nodes.len()],
                slots: (0..nodes.len()).map(|_| None).collect(),
            }),
            nodes,
            sample_rate,
            max_frames,
            silence: vec![0.0; max_frames * 2],
            patchable,
            midi_stack: Vec::with_capacity(
                self.nodes.len().saturating_mul(MAX_OUTPUT_EVENTS).max(1),
            ),
            midi_trace: [None; MIDI_TRACE_CAPACITY],
            midi_trace_write: 0,
            midi_trace_count: 0,
            midi_trace_sequence: 0,
            frame_clock: 0,
        })
    }
}
