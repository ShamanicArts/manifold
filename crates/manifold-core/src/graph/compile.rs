use super::*;

impl GraphDescription {
    pub fn compile(
        &self,
        sample_rate: f32,
        max_frames: usize,
    ) -> Result<ExecutionPlan, GraphError> {
        self.compile_inner(
            sample_rate,
            max_frames,
            false,
            None,
            &NodeRegistry::new(),
            CompileLimits::default(),
            &ModulationConfig::default(),
            None,
        )
    }

    /// Retain disconnected kernels so a bounded route change can activate them later.
    pub fn compile_patchable(
        &self,
        sample_rate: f32,
        max_frames: usize,
    ) -> Result<ExecutionPlan, GraphError> {
        self.compile_inner(
            sample_rate,
            max_frames,
            true,
            None,
            &NodeRegistry::new(),
            CompileLimits::default(),
            &ModulationConfig::default(),
            None,
        )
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
            CompileLimits::default(),
            &ModulationConfig::default(),
            None,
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
        self.compile_with_limits(
            sample_rate,
            max_frames,
            patchable,
            layout,
            registry,
            CompileLimits::default(),
        )
    }

    /// Compile a graph with explicit [`CompileLimits`] (such as PDC delay-ring
    /// memory admission bounds).
    pub fn compile_with_limits(
        &self,
        sample_rate: f32,
        max_frames: usize,
        patchable: bool,
        layout: Option<&IoLayout>,
        registry: &NodeRegistry,
        limits: CompileLimits,
    ) -> Result<ExecutionPlan, GraphError> {
        self.compile_with_limits_and_modulation(
            sample_rate,
            max_frames,
            patchable,
            layout,
            registry,
            limits,
            &ModulationConfig::default(),
        )
    }

    /// Compile a graph with an external [`NodeRegistry`] and compile-time
    /// [`ModulationConfig`] (registered live modulation sources & initial routes).
    pub fn compile_with_modulation(
        &self,
        sample_rate: f32,
        max_frames: usize,
        patchable: bool,
        layout: Option<&IoLayout>,
        registry: &NodeRegistry,
        modulation: &ModulationConfig,
    ) -> Result<ExecutionPlan, GraphError> {
        self.compile_with_limits_and_modulation(
            sample_rate,
            max_frames,
            patchable,
            layout,
            registry,
            CompileLimits::default(),
            modulation,
        )
    }

    /// Compile a graph with explicit [`CompileLimits`] and compile-time [`ModulationConfig`].
    #[allow(clippy::too_many_arguments)]
    pub fn compile_with_limits_and_modulation(
        &self,
        sample_rate: f32,
        max_frames: usize,
        patchable: bool,
        layout: Option<&IoLayout>,
        registry: &NodeRegistry,
        limits: CompileLimits,
        modulation: &ModulationConfig,
    ) -> Result<ExecutionPlan, GraphError> {
        if let Some(io) = layout {
            io.validate(self)?;
        }
        self.compile_inner(
            sample_rate,
            max_frames,
            patchable,
            layout,
            registry,
            limits,
            modulation,
            None,
        )
    }

    /// Choose a latency reference for each explicit output bus. All lanes on
    /// buses assigned the same group ID align to the greatest declared path
    /// latency in that group. A `None` entry preserves raw taps for monitoring.
    /// The slice must contain exactly one entry per output bus in layout order.
    /// Other compile methods align each declared bus independently.
    #[allow(clippy::too_many_arguments)]
    pub fn compile_with_output_groups(
        &self,
        sample_rate: f32,
        max_frames: usize,
        patchable: bool,
        layout: &IoLayout,
        registry: &NodeRegistry,
        limits: CompileLimits,
        modulation: &ModulationConfig,
        groups: &[Option<usize>],
    ) -> Result<ExecutionPlan, GraphError> {
        layout.validate(self)?;
        self.compile_inner(
            sample_rate,
            max_frames,
            patchable,
            Some(layout),
            registry,
            limits,
            modulation,
            Some(groups),
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn compile_inner(
        &self,
        sample_rate: f32,
        max_frames: usize,
        patchable: bool,
        io: Option<&IoLayout>,
        registry: &NodeRegistry,
        limits: CompileLimits,
        modulation: &ModulationConfig,
        output_groups: Option<&[Option<usize>]>,
    ) -> Result<ExecutionPlan, GraphError> {
        const MAX_SAMPLE_RATE: f32 = 1_000_000.0;
        const MAX_BLOCK_FRAMES: usize = 1_048_576;
        if !sample_rate.is_finite()
            || sample_rate <= 1.0
            || sample_rate > MAX_SAMPLE_RATE
            || max_frames == 0
            || max_frames > MAX_BLOCK_FRAMES
            || max_frames.checked_mul(crate::FOA_CHANNELS).is_none()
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
                NodeKind::Custom { spec, config } => {
                    registry
                        .get(&spec.type_id)
                        .is_some_and(|f| f.always_active())
                        || config.get_f32("keepHistoryWarm").is_some_and(|v| v >= 0.5)
                }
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
        let mut mod_source_mask = vec![false; self.nodes.len()];
        for src in &modulation.sources {
            for &(node_id, _) in &src.lanes {
                if let Some(&idx) = index_by_id.get(&node_id) {
                    mod_source_mask[idx] = true;
                    stack.push(idx);
                }
            }
        }
        for route in &modulation.routes {
            if let Some(&idx) = index_by_id.get(&route.dst_node) {
                stack.push(idx);
            }
        }
        while let Some(index) = stack.pop() {
            if live[index] {
                continue;
            }
            live[index] = true;
            for (source, _) in sources[index].iter().flatten() {
                stack.push(*source);
            }
            if let NodeKind::FeedbackReturn { bus_id, .. } = self.nodes[index].kind {
                for (send_idx, send_node) in self.nodes.iter().enumerate() {
                    if matches!(send_node.kind, NodeKind::FeedbackSend { bus_id: b, .. } if b == bus_id)
                    {
                        stack.push(send_idx);
                    }
                }
            }
        }
        let mut old_to_new = vec![usize::MAX; self.nodes.len()];
        let order: Vec<usize> = order
            .into_iter()
            .filter(|index| {
                patchable
                    || live[*index]
                    || matches!(self.nodes[*index].kind, NodeKind::ControlValue { .. })
            })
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
            let modulated_target_idx = Vec::with_capacity(parameter_ports.len());
            let modulated_cache = Vec::with_capacity(parameter_ports.len());
            let input_aligners = (0..sources[index].len()).map(|_| None).collect();
            let has_connected_audio_in = (0..signal_inputs).any(|port| {
                matches!(
                    self.nodes[index].kind.input_signal(port),
                    SignalKind::Audio | SignalKind::Ambisonics
                ) && sources[index][port].is_some()
            });
            let has_midi_in = (0..signal_inputs)
                .any(|port| self.nodes[index].kind.input_signal(port) == SignalKind::Midi);
            let has_non_audio_out = (0..self.nodes[index].kind.output_port_count()).any(|port| {
                matches!(
                    self.nodes[index].kind.output_port_signal(port),
                    Some(SignalKind::Control | SignalKind::Midi | SignalKind::Partials)
                )
            });
            let is_generator_or_env = matches!(
                self.nodes[index].kind,
                NodeKind::AdsrEnvelope
                    | NodeKind::AdEnvelope
                    | NodeKind::Oscillator { .. }
                    | NodeKind::PulseOscillator { .. }
                    | NodeKind::ExtendedOscillator { .. }
                    | NodeKind::VoiceSynth
                    | NodeKind::FeedbackZone { .. }
            );
            let is_custom_without_tail = matches!(self.nodes[index].kind, NodeKind::Custom { .. })
                && kernel.custom_tail_samples().is_none();
            let is_boundary = matches!(
                self.nodes[index].kind,
                NodeKind::InputRaw
                    | NodeKind::InputSidechain
                    | NodeKind::InputMonitor { .. }
                    | NodeKind::Output
                    | NodeKind::FeedbackSend { .. }
                    | NodeKind::FeedbackReturn { .. }
                    | NodeKind::CvFeedback
            );
            let always_active = is_always_active(&self.nodes[index].kind);
            let processing_root = always_active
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
                });
            let is_audio_fx = has_connected_audio_in
                && !has_midi_in
                && !has_non_audio_out
                && !is_generator_or_env
                && !is_custom_without_tail
                && !always_active
                && !processing_root
                && !is_boundary;
            let idle_tail_samples = if is_audio_fx {
                match &self.nodes[index].kind {
                    NodeKind::Delay { max_delay_ms } => Some(
                        ((f64::from(*max_delay_ms) * 0.001 * f64::from(sample_rate.max(1.0))) * 4.0)
                            .ceil()
                            .min(i32::MAX as f64 - 1.0) as u32,
                    ),
                    NodeKind::FeedbackZone { .. } | NodeKind::VoiceSynth => None,
                    NodeKind::Custom { .. } => kernel.custom_tail_samples(),
                    _ => Some(0),
                }
            } else {
                None
            };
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
                modulated_target_idx,
                modulated_cache,
                has_valid_modulated_cache: false,
                input_signals: (0..self.nodes[index].kind.input_count())
                    .map(|port| self.nodes[index].kind.input_signal(port))
                    .collect(),
                output_signals: (0..self.nodes[index].kind.output_port_count())
                    .filter_map(|port| self.nodes[index].kind.output_port_signal(port))
                    .collect(),
                active: live[index],
                always_active,
                // Analysis is useful with nothing downstream: its readings are
                // observed through node meters, so it runs like a capture.
                processing_root,
                mod_source_live: mod_source_mask[index],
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
                        let min_len = match self.nodes[index].kind.output_port_signal(port) {
                            Some(SignalKind::Partials) => crate::PARTIALS_BLOCK_FLOATS,
                            Some(SignalKind::Ambisonics) => max_frames * crate::FOA_CHANNELS,
                            _ => 0,
                        };
                        vec![0.0; (max_frames * 2).max(min_len)]
                    })
                    .collect(),
                partial_output: [0.0; crate::PARTIALS_BLOCK_FLOATS],
                partial_revision: 0,
                partial_seen: 0,
                ambisonics_output: if self.nodes[index].kind.output_port_signal(0)
                    == Some(SignalKind::Ambisonics)
                {
                    vec![0.0; max_frames * crate::FOA_CHANNELS]
                } else {
                    Vec::new()
                },
                ambisonics_input_scratch: {
                    let in_count = self.nodes[index].kind.signal_input_count();
                    let has_foa_in = (0..in_count).any(|port| {
                        self.nodes[index].kind.input_port_signal(port)
                            == Some(SignalKind::Ambisonics)
                    });
                    if has_foa_in {
                        (0..in_count)
                            .map(|port| {
                                if self.nodes[index].kind.input_port_signal(port)
                                    == Some(SignalKind::Ambisonics)
                                {
                                    vec![0.0; max_frames * crate::FOA_CHANNELS]
                                } else {
                                    Vec::new()
                                }
                            })
                            .collect()
                    } else {
                        Vec::new()
                    }
                },
                voice_owner: None,
                voice_alloc_slot: u16::MAX,
                voice_sleep_post_release: false,
                voice_sleep_scratch: 0,
                is_audio_fx,
                idle_tail_samples,
                feeds_idle_tail_fx: false,
                has_custom_demand_gates: false,
                feeds_demand_gate: false,
            });
        }
        for node in &mut nodes {
            node.refresh_modulated();
        }
        let has_modulated_nodes = refresh_voice_owners_and_sub_block(&mut nodes, false);

        // Compute critical-path audio/Ambisonics latencies and insert
        // pre-allocated parallel-branch delay aligners so wet/dry or parallel
        // sums never comb-filter, subject to `limits.max_pdc_bytes`.
        let mut node_latencies = vec![0usize; nodes.len()];
        let mut pdc_bytes = 0usize;
        for index in 0..nodes.len() {
            if !nodes[index].active {
                continue;
            }
            let mut arrival = 0usize;
            for (port, signal) in nodes[index].input_signals.iter().enumerate() {
                if matches!(*signal, SignalKind::Audio | SignalKind::Ambisonics)
                    && let Some((src, _)) = nodes[index].sources[port]
                {
                    arrival = arrival.max(node_latencies[src]);
                }
            }
            if arrival > 0 {
                for port in 0..nodes[index].input_signals.len() {
                    let channels = match nodes[index].input_signals[port] {
                        SignalKind::Audio => 2,
                        SignalKind::Ambisonics => crate::FOA_CHANNELS,
                        _ => continue,
                    };
                    if let Some((src, _)) = nodes[index].sources[port] {
                        let delta = arrival.saturating_sub(node_latencies[src]);
                        if delta > 0 {
                            nodes[index].input_aligners[port] = Some(DelayAligner::prepare(
                                channels,
                                delta,
                                max_frames,
                                limits,
                                &mut pdc_bytes,
                            )?);
                        }
                    }
                }
            }
            node_latencies[index] = arrival
                .checked_add(nodes[index].kernel.latency_samples())
                .ok_or(GraphError::ResourceSizeOverflow)?;
        }

        let mut id_to_index: Vec<(NodeId, usize)> = nodes
            .iter()
            .enumerate()
            .map(|(index, node)| (node.id, index))
            .collect();
        id_to_index.sort_unstable_by_key(|&(id, _)| id);

        let output_index =
            output.and_then(|index| (old_to_new[index] != usize::MAX).then_some(old_to_new[index]));
        let compiled_io = if let Some(layout) = io {
            let outputs = layout
                .output_bindings
                .iter()
                .map(|binding| {
                    binding.map(|b| (old_to_new[index_by_id[&b.node]], b.port, b.channel))
                })
                .collect::<Vec<_>>();
            let output_pdc = OutputPdc::prepare(
                layout,
                &outputs,
                output_groups,
                &node_latencies,
                max_frames,
                limits,
                &mut pdc_bytes,
            )?;
            Some(CompiledIo {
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
                outputs,
                output_pdc,
            })
        } else {
            None
        };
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

        // Allocate pre-sized stereo ring buffers for every unique DAG feedback bus
        // and bind each FeedbackSend / FeedbackReturn kernel to its bus slot.
        let mut bus_max_ms: std::collections::BTreeMap<u32, f32> =
            std::collections::BTreeMap::new();
        for node in &nodes {
            match &node.kernel {
                Kernel::FeedbackSend(s) => {
                    bus_max_ms.entry(s.bus_id).or_insert(2000.0);
                }
                Kernel::FeedbackReturn(r) => {
                    let entry = bus_max_ms.entry(r.bus_id).or_insert(r.max_delay_ms);
                    *entry = entry.max(r.max_delay_ms);
                }
                _ => {}
            }
        }
        for spec in &self.nodes {
            if let NodeKind::FeedbackSend {
                bus_id,
                max_delay_ms,
            }
            | NodeKind::FeedbackReturn {
                bus_id,
                max_delay_ms,
            } = spec.kind
                && let Some(entry) = bus_max_ms.get_mut(&bus_id)
            {
                *entry = entry.max(max_delay_ms);
            }
        }
        let mut feedback_buses = Vec::with_capacity(bus_max_ms.len());
        let mut bus_slot_map = std::collections::BTreeMap::new();
        for (bus_id, max_ms) in bus_max_ms {
            let slot = feedback_buses.len();
            bus_slot_map.insert(bus_id, slot);
            feedback_buses.push(super::FeedbackBus::new(bus_id, max_ms, sample_rate));
        }
        for node in &mut nodes {
            match &mut node.kernel {
                Kernel::FeedbackSend(s) => {
                    if let Some(&slot) = bus_slot_map.get(&s.bus_id) {
                        s.bus_slot = slot;
                    }
                }
                Kernel::FeedbackReturn(r) => {
                    if let Some(&slot) = bus_slot_map.get(&r.bus_id) {
                        r.bus_slot = slot;
                    }
                }
                _ => {}
            }
        }

        let tail_samples = compute_graph_tail_samples(
            &self.nodes,
            &old_to_new,
            &nodes,
            sample_rate,
            latency_samples,
            compiled_io.as_ref(),
        );

        let has_feedback_buses = !feedback_buses.is_empty();
        let needs_sub_block = has_modulated_nodes || has_feedback_buses;
        let node_count = nodes.len();
        let total_input_ports: usize = nodes.iter().map(|n| n.sources.len()).sum();
        let parallel_dag = ParallelDag::build(&nodes, ParallelDag::edge_capacity_for(&nodes));
        // Buffer-liveness scratch pool allocation: non-patchable graphs reuse
        // a minimal L1-hot pool of stereo scratch buffers while guaranteeing
        // concurrent DAG branches never share a slot. Patchable graphs retain
        // 1:1 slots so zero-alloc live route edits stay invariant.
        let pool_len = allocate_scratch_slots(
            &mut nodes,
            &parallel_dag,
            output_index,
            compiled_io.as_ref(),
            patchable,
        );
        let scratch_pool = (0..pool_len).map(|_| vec![0.0; max_frames * 2]).collect();
        let parallel_scratch = DagRunScratch::new(node_count);
        let mod_sub_block = if has_feedback_buses {
            CONTROL_SUB_BLOCK
        } else {
            ACTIVE_MOD_SUB_BLOCK
        };
        let mut mod_table = ModulationTable::new(&nodes, mod_sub_block);
        mod_table.telemetry_active = modulation.telemetry_active;
        for src in &modulation.sources {
            let _ = mod_table.register_source(src, &mut nodes);
        }
        for route in &modulation.routes {
            let _ = mod_table.set_route(route, &mut nodes);
        }
        let mut plan = ExecutionPlan {
            resource_match_scratch: vec![false; node_count],
            resource_history_evaluated: false,
            live_continuity_scratch: vec![false; node_count],
            output_index,
            io: compiled_io,
            route_scratch: patchable.then(|| RouteScratch {
                indegree: vec![0; node_count],
                ready: Vec::with_capacity(node_count),
                order: Vec::with_capacity(node_count),
                old_to_new: vec![0; node_count],
                slots: (0..node_count).map(|_| None).collect(),
                candidate_active: vec![false; node_count],
                candidate_latencies: vec![0; node_count],
                tail_scratch: vec![0; node_count],
                adj_head: vec![usize::MAX; node_count],
                adj_to: Vec::with_capacity(total_input_ports),
                adj_next: Vec::with_capacity(total_input_ports),
            }),
            id_to_index,
            nodes,
            feedback_buses,
            sample_rate,
            max_frames,
            scratch_pool,
            silence: vec![0.0; max_frames * crate::FOA_CHANNELS],
            patchable,
            has_modulated_nodes: needs_sub_block,
            latency_samples,
            tail_samples,
            node_latencies,
            transport: TransportState::inactive(),
            tempo_map: None,
            transport_sample: 0,
            transport_loop_ppq: None,
            current_transport_span: TransportSpan::inactive(),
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
            idle_sleep: false,
            demand_active: vec![true; node_count],
            node_sleeping: vec![false; node_count],
            node_sleep_state: vec![SLEEP_AWAKE; node_count],
            voice_allocators: Vec::new(),
            voice_sleep_masks: Vec::new(),
            external_audio_inputs: Vec::new(),
            autonomous_midi_producers: Vec::new(),
            has_always_active_nodes: false,
            node_scratch_zeroed: vec![false; node_count],
            node_cv_zero_state: vec![u32::MAX; node_count],
            demand_dirty: AtomicBool::new(true),
            overload_tier: 0,
            quality_mode: QualityMode::Auto,
            offline_rendering: false,
            node_output_silent: vec![false; node_count],
            node_silent_samples: vec![0; node_count],
            node_span_origin: vec![0; node_count],
            node_span_len: vec![0; node_count],
            parallel_dag,
            parallel_scratch,
            modulation: mod_table,
            param_offsets: NodeParamOffsetTable::new(),
            morph_banks: {
                let mut slots = Vec::with_capacity(MAX_MORPH_BANKS);
                for _ in 0..MAX_MORPH_BANKS {
                    slots.push(MorphBankSlot::default());
                }
                slots.into_boxed_slice()
            },
            #[cfg(test)]
            demand_recompute_count: 0,
            #[cfg(test)]
            scratch_zero_count: AtomicUsize::new(0),
        };
        plan.refresh_fast_dispatch_metadata();
        plan.seed_initial_static_control_currents();
        Ok(plan)
    }
}

/// Assign stereo scratch slots so no two concurrent DAG branches ever alias.
///
/// Two nodes may share a slot only when the previous owner reaches the new
/// owner in the static `ParallelDag`, every scratch consumer of the previous
/// owner is a strict ancestor of the new owner, and the previous owner is not
/// pinned (audio outputs or `CvFeedback` previous-span source). Same-slot
/// nodes therefore form a strict chain of reachability; a linear chain still
/// reuses just two L1-hot buffers.
fn allocate_scratch_slots(
    nodes: &mut [CompiledNode],
    parallel_dag: &ParallelDag,
    output_index: Option<usize>,
    compiled_io: Option<&CompiledIo>,
    patchable: bool,
) -> usize {
    let node_count = nodes.len();
    if patchable {
        for (index, node) in nodes.iter_mut().enumerate() {
            node.scratch_slot = index;
        }
        return node_count;
    }
    if node_count == 0 {
        return 0;
    }
    let words = node_count.div_ceil(64);
    let mut reach = vec![0u64; node_count * words];
    for from in (0..node_count).rev() {
        let start = parallel_dag.child_offsets[from];
        let end = parallel_dag.child_offsets[from + 1];
        for &child in &parallel_dag.child_indices[start..end] {
            if child >= node_count || child <= from {
                continue;
            }
            let (before, after) = reach.split_at_mut(child * words);
            let row = &mut before[from * words..(from + 1) * words];
            let child_row = &after[..words];
            for word in 0..words {
                row[word] |= child_row[word];
            }
            row[child >> 6] |= 1u64 << (child & 63);
        }
    }
    let mut pinned = vec![false; node_count];
    if let Some(output) = output_index
        && output < node_count
    {
        pinned[output] = true;
    }
    if let Some(io) = compiled_io {
        for &(node, port, _) in io.outputs.iter().flatten() {
            if port == 0 && node < node_count {
                pinned[node] = true;
            }
        }
    }
    for node in nodes.iter() {
        if matches!(node.kernel, Kernel::CvFeedback) {
            for &(src, output_port) in node.sources.iter().flatten() {
                if output_port == 0 && src < node_count {
                    pinned[src] = true;
                }
            }
        }
    }
    // `safe_owners[owner]` is the set of targets that may overwrite `owner`'s
    // slot: strict descendants of `owner` that also strictly descend from
    // every scratch consumer of `owner`.
    let mut safe_owners = reach.clone();
    for (dst, node) in nodes.iter().enumerate() {
        if matches!(node.kernel, Kernel::CvFeedback) {
            continue;
        }
        for &(src, output_port) in node.sources.iter().flatten() {
            if output_port == 0 && src < node_count && src != dst {
                for word in 0..words {
                    safe_owners[src * words + word] &= reach[dst * words + word];
                }
            }
        }
        if let Some((alloc_idx, _)) = node.voice_owner
            && alloc_idx < node_count
            && alloc_idx != dst
        {
            for word in 0..words {
                safe_owners[alloc_idx * words + word] &= reach[dst * words + word];
            }
        }
    }
    let mut owners: Vec<usize> = Vec::new();
    for index in 0..node_count {
        let mut chosen = None;
        for (slot, &owner) in owners.iter().enumerate() {
            if pinned[owner] {
                continue;
            }
            let bit = (safe_owners[owner * words + (index >> 6)] >> (index & 63)) & 1 != 0;
            if bit {
                chosen = Some(slot);
                break;
            }
        }
        let slot = match chosen {
            Some(slot) => {
                owners[slot] = index;
                slot
            }
            None => {
                let slot = owners.len();
                owners.push(index);
                slot
            }
        };
        nodes[index].scratch_slot = slot;
    }
    owners.len()
}

/// Derive a safe upper bound on tail samples after audio input ceases by
/// accumulating the longest topological path tail sum across active audio/ambisonics
/// nodes (so cascaded FIR/delay nodes sum their tails rather than taking `max`).
/// Returns `None` (infinite tail) whenever the graph holds a free-running
/// audio generator, synth, feedback loop, or custom node that reports `None`.
fn compute_graph_tail_samples(
    specs: &[NodeSpec],
    old_to_new: &[usize],
    compiled: &[CompiledNode],
    sample_rate: f32,
    latency_samples: usize,
    io: Option<&CompiledIo>,
) -> Option<u32> {
    let sr = sample_rate.max(1.0) as f64;
    let mut own_tails = vec![Some(0u64); compiled.len()];
    // Check whether a free-running generator actually feeds an active audio
    // consumer (as opposed to purely modulating a CV/control parameter port).
    let feeds_audio = |src_idx: usize| -> bool {
        compiled.iter().any(|consumer| {
            consumer.active
                && consumer.sources.iter().enumerate().any(|(port, source)| {
                    source.is_some_and(|(s, _)| s == src_idx)
                        && matches!(
                            consumer.input_signals.get(port),
                            Some(SignalKind::Audio | SignalKind::Ambisonics)
                        )
                })
        })
    };
    for (spec_idx, spec) in specs.iter().enumerate() {
        let new_idx = old_to_new[spec_idx];
        if new_idx == usize::MAX || !compiled[new_idx].active {
            continue;
        }
        own_tails[new_idx] = match &spec.kind {
            NodeKind::Oscillator { .. }
            | NodeKind::ExtendedOscillator { .. }
            | NodeKind::PulseOscillator { .. }
            | NodeKind::NoiseGenerator { .. } => {
                if feeds_audio(new_idx) {
                    None
                } else {
                    Some(0)
                }
            }
            NodeKind::VoiceSynth
            | NodeKind::FeedbackZone { .. }
            | NodeKind::FeedbackSend { .. }
            | NodeKind::FeedbackReturn { .. }
            | NodeKind::CvFeedback => None,
            NodeKind::Delay { max_delay_ms } => {
                Some(((f64::from(*max_delay_ms) * 0.001 * sr) * 4.0).ceil() as u64)
            }
            NodeKind::AdsrEnvelope | NodeKind::AdEnvelope => Some((sr * 2.0).ceil() as u64),
            NodeKind::Custom { .. } => compiled[new_idx]
                .kernel
                .custom_tail_samples()
                .map(u64::from),
            _ => Some(0),
        };
    }
    let mut path_tail = vec![0u64; compiled.len()];
    let mut max_tail: u64 = latency_samples as u64;
    for (idx, node) in compiled.iter().enumerate() {
        if !node.active {
            continue;
        }
        let own = own_tails[idx]?;
        let mut upstream = 0u64;
        for (port, source) in node.sources.iter().enumerate() {
            if let Some((src, _)) = *source
                && src < idx
                && compiled[src].active
                && matches!(
                    node.input_signals.get(port),
                    Some(SignalKind::Audio | SignalKind::Ambisonics)
                )
            {
                let delay = node.input_aligners[port]
                    .as_ref()
                    .map_or(0, |a| a.delay as u64);
                upstream = upstream.max(path_tail[src].saturating_add(delay));
            }
        }
        let total = upstream.saturating_add(own);
        path_tail[idx] = total;
        if total > max_tail {
            max_tail = total;
        }
    }
    if let Some(io) = io {
        max_tail = max_tail.max(io.output_pdc.tail(&io.outputs, &path_tail));
    }
    Some(max_tail.min(i32::MAX as u64 - 1) as u32)
}

/// Propagate exclusive polyphonic voice ownership through topological order and
/// determine whether any control-rate modulation requires `CONTROL_SUB_BLOCK`
/// splitting (piecewise-constant sources like `VoiceAllocator`, `ControlValue`,
/// and `Constant` only change on events/param edits, so downstream FX chains
/// can execute full 128-frame blocks).
pub(super) fn refresh_voice_owners_and_sub_block(
    nodes: &mut [CompiledNode],
    has_feedback_buses: bool,
) -> bool {
    const VCA_GATE_BIT: u8 = 1 << 0;
    const HAS_AUDIO_CONSUMER_BIT: u8 = 1 << 1;
    const CONSUMER_UNBLOCKED_BIT: u8 = 1 << 2;

    for idx in 0..nodes.len() {
        nodes[idx].voice_owner = None;
        nodes[idx].voice_sleep_post_release = false;
        nodes[idx].voice_sleep_scratch = 0;
        if !nodes[idx].active || nodes[idx].always_active || nodes[idx].processing_root {
            continue;
        }
        let kernel_eligible = !matches!(
            nodes[idx].kernel,
            Kernel::VoiceAllocator(_)
                | Kernel::CvFeedback
                | Kernel::FeedbackSend(_)
                | Kernel::FeedbackReturn(_)
                | Kernel::FeedbackZone(_)
                | Kernel::Output
                | Kernel::InputRaw
                | Kernel::InputSidechain
                | Kernel::InputMonitor { .. }
                | Kernel::MidiInput
                | Kernel::MidiOutput
                | Kernel::MidiMerge(_)
                | Kernel::MidiChannelSplit(_)
                | Kernel::MidiNoteSplit(_)
                | Kernel::MidiTranspose(_)
                | Kernel::MidiNoteFilter(_)
                | Kernel::MidiArpeggiator(_)
                | Kernel::MidiScaleQuantizer(_)
                | Kernel::MidiVelocityMapper(_)
                | Kernel::MidiSwitch(_)
        );
        if !kernel_eligible {
            continue;
        }
        // A node that emits MIDI or actually receives a wired MIDI input is driven
        // outside any single VoiceAllocator lane. Nodes that merely declare an
        // optional unconnected MIDI input (e.g. `manifold/sample-region` inside
        // `poly()` driven strictly by voice `gate` + `speed` CV) inherit the
        // voice owner cleanly so idle voices still sleep.
        let has_connected_midi_input =
            nodes[idx]
                .input_signals
                .iter()
                .enumerate()
                .any(|(port, s)| {
                    *s == SignalKind::Midi
                        && nodes[idx]
                            .sources
                            .get(port)
                            .is_some_and(|src| src.is_some())
                });
        let has_midi_output = nodes[idx].output_signals.contains(&SignalKind::Midi);
        if has_connected_midi_input || has_midi_output {
            continue;
        }

        let mut owner: Option<(usize, usize)> = None;
        let mut conflict = false;
        let mut upstream_keeps_awake = false;
        for (port, source) in nodes[idx].sources.iter().enumerate() {
            let Some((src, out_port)) = *source else {
                continue;
            };
            let candidate = match &nodes[src].kernel {
                Kernel::VoiceAllocator(alloc) => {
                    crate::voice_allocator::VoiceAllocator::voice_for_output_port(
                        alloc.voices(),
                        out_port,
                    )
                    .map(|v| (src, v))
                }
                _ => nodes[src].voice_owner,
            };
            let is_audio_in = matches!(
                nodes[idx].input_signals.get(port),
                Some(SignalKind::Audio | SignalKind::Ambisonics)
            );
            if let Some(c) = candidate {
                match owner {
                    None => owner = Some(c),
                    Some(prev) if prev == c => {}
                    Some(_) => {
                        conflict = true;
                        break;
                    }
                }
                if is_audio_in
                    && nodes[src].voice_owner == Some(c)
                    && !nodes[src].voice_sleep_post_release
                {
                    upstream_keeps_awake = true;
                }
            } else if is_audio_in {
                // Mixing an unowned audio stream (e.g. drums/sampler/live input)
                // with a single-voice synth must never put the shared bus to sleep.
                conflict = true;
                break;
            }
        }
        if !conflict && let Some(o) = owner {
            let own_tail = match &nodes[idx].kernel {
                Kernel::Delay(_)
                | Kernel::DcBlocker(_)
                | Kernel::Svf(_)
                | Kernel::ModulatedSvf { .. } => true,
                Kernel::Custom { .. } => nodes[idx].kernel.custom_tail_samples() != Some(0),
                _ => false,
            };
            let zero_gated_vca =
                match &nodes[idx].kernel {
                    Kernel::AdsrEnvelope(_) => true,
                    Kernel::ModulatedGain { target, .. } => {
                        target[0].abs() <= 1e-6
                            && nodes[idx].sources.get(1).and_then(|s| *s).is_some_and(
                                |(cv_src, _)| {
                                    nodes[cv_src].voice_owner == Some(o)
                                        && nodes[cv_src].voice_sleep_post_release
                                },
                            )
                    }
                    _ => false,
                };
            if zero_gated_vca {
                nodes[idx].voice_sleep_scratch |= VCA_GATE_BIT;
            }
            nodes[idx].voice_owner = Some(o);
            nodes[idx].voice_sleep_post_release = if zero_gated_vca {
                true
            } else {
                !own_tail && !upstream_keeps_awake
            };
        }
    }

    // Zero-allocation reverse topological pass: allow pre-VCA resonant `Svf`/`ModulatedSvf`
    // inside a poly voice (strictly upstream of a voice-owned zero-gated VCA) to keep
    // sleeping post-release, while post-VCA filters and all downstream FX chains stay
    // awake so live IIR/reverb/delay tails never hard-chop on release.
    for idx in (0..nodes.len()).rev() {
        let flags = nodes[idx].voice_sleep_scratch;
        let gated = (flags & VCA_GATE_BIT) != 0
            || (nodes[idx].voice_owner.is_some()
                && !nodes[idx].processing_root
                && (flags & HAS_AUDIO_CONSUMER_BIT) != 0
                && (flags & CONSUMER_UNBLOCKED_BIT) == 0);
        if gated
            && matches!(
                nodes[idx].kernel,
                Kernel::Svf(_) | Kernel::ModulatedSvf { .. }
            )
        {
            nodes[idx].voice_sleep_post_release = true;
        }
        let dst_owner = nodes[idx].voice_owner;
        let source_count = nodes[idx].sources.len();
        for port in 0..source_count {
            let Some((src, _)) = nodes[idx].sources[port] else {
                continue;
            };
            if matches!(
                nodes[idx].input_signals.get(port),
                Some(SignalKind::Audio | SignalKind::Ambisonics)
            ) {
                nodes[src].voice_sleep_scratch |= HAS_AUDIO_CONSUMER_BIT;
                if !gated || dst_owner != nodes[src].voice_owner {
                    nodes[src].voice_sleep_scratch |= CONSUMER_UNBLOCKED_BIT;
                }
            }
        }
    }

    // Reverse topological pass: mark every control-analyzable ancestor feeding a
    // demand-gating port so `set_parameter()` skips `demand_dirty` on non-gating
    // DSP params while always waking gates when a static control source changes.
    let is_control_analyzable = |kernel: &Kernel| -> bool {
        matches!(
            kernel,
            Kernel::Constant { .. }
                | Kernel::ControlValue { .. }
                | Kernel::CvMath(_)
                | Kernel::CvSelect(_)
                | Kernel::Slew(_)
                | Kernel::AttenuverterBias(_)
                | Kernel::FixedGain { .. }
                | Kernel::Gain { .. }
                | Kernel::ModulatedGain { .. }
                | Kernel::AdsrEnvelope(_)
                | Kernel::VoiceAllocator(_)
        )
    };
    for node in nodes.iter_mut() {
        node.feeds_demand_gate = false;
        node.has_custom_demand_gates = match &node.kernel {
            Kernel::Custom { node: custom, .. } => node
                .parameter_ports
                .iter()
                .any(|&(id, _)| custom.param_affects_demand(id)),
            _ => false,
        };
    }
    for idx in (0..nodes.len()).rev() {
        let is_gate = nodes[idx].has_custom_demand_gates
            || matches!(
                nodes[idx].kernel,
                Kernel::LinearBlend { .. }
                    | Kernel::AudioSwitch(_)
                    | Kernel::Crossfader(_)
                    | Kernel::Gain { .. }
                    | Kernel::FixedGain { .. }
                    | Kernel::Sum2 { .. }
                    | Kernel::Mixer(_)
                    | Kernel::ModulatedGain { .. }
                    | Kernel::CvSelect(_)
                    | Kernel::CvMath(_)
            );
        let propagate_all = nodes[idx].feeds_demand_gate;
        if is_gate {
            let sig_in = nodes[idx].signal_inputs;
            for port in sig_in..nodes[idx].sources.len() {
                if let Some((src, _)) = nodes[idx].sources[port]
                    && src < idx
                    && is_control_analyzable(&nodes[src].kernel)
                {
                    if nodes[idx].has_custom_demand_gates
                        && let Kernel::Custom { node: custom, .. } = &nodes[idx].kernel
                    {
                        let param_slot = port - sig_in;
                        let param_id = nodes[idx].parameter_ports[param_slot].0;
                        if !custom.param_affects_demand(param_id) {
                            continue;
                        }
                    }
                    nodes[src].feeds_demand_gate = true;
                }
            }
            match &nodes[idx].kernel {
                Kernel::AudioSwitch(_) => {
                    if let Some(Some((src, _))) = nodes[idx].sources.get(2)
                        && *src < idx
                        && is_control_analyzable(&nodes[*src].kernel)
                    {
                        nodes[*src].feeds_demand_gate = true;
                    }
                }
                Kernel::ModulatedGain { .. } => {
                    if let Some(Some((src, _))) = nodes[idx].sources.get(1)
                        && *src < idx
                        && is_control_analyzable(&nodes[*src].kernel)
                    {
                        nodes[*src].feeds_demand_gate = true;
                    }
                }
                Kernel::CvSelect(_) => {
                    if let Some(Some((src, _))) = nodes[idx].sources.get(super::SELECT_INPUTS)
                        && *src < idx
                        && is_control_analyzable(&nodes[*src].kernel)
                    {
                        nodes[*src].feeds_demand_gate = true;
                    }
                }
                Kernel::CvMath(_) => {
                    for port in 0..2 {
                        if let Some(Some((src, _))) = nodes[idx].sources.get(port)
                            && *src < idx
                            && is_control_analyzable(&nodes[*src].kernel)
                        {
                            nodes[*src].feeds_demand_gate = true;
                        }
                    }
                }
                _ => {}
            }
        }
        if propagate_all {
            for port in 0..nodes[idx].sources.len() {
                if let Some((src, _)) = nodes[idx].sources[port]
                    && src < idx
                    && is_control_analyzable(&nodes[src].kernel)
                {
                    nodes[src].feeds_demand_gate = true;
                }
            }
        }
    }

    if has_feedback_buses {
        return true;
    }
    for node in nodes.iter() {
        if !node.active {
            continue;
        }
        if matches!(node.kernel, Kernel::FeedbackZone(_)) {
            return true;
        }
        for &port_index in &node.modulated {
            let Some((src, _)) = node.sources[node.signal_inputs + port_index] else {
                continue;
            };
            let piecewise_constant = matches!(
                nodes[src].kernel,
                Kernel::VoiceAllocator(_) | Kernel::ControlValue { .. } | Kernel::Constant { .. }
            );
            if !piecewise_constant {
                return true;
            }
        }
    }
    false
}

#[cfg(test)]
mod compile_bounds_tests {
    use super::*;

    fn minimal_graph() -> GraphDescription {
        GraphDescription {
            nodes: vec![NodeSpec {
                id: 1,
                kind: NodeKind::Output,
            }],
            connections: Vec::new(),
        }
    }

    #[test]
    fn compile_rejects_unbounded_sample_rate_and_block_size() {
        let graph = minimal_graph();
        assert_eq!(
            graph.compile(1e9, 128).err(),
            Some(GraphError::InvalidPreparation)
        );
        assert_eq!(
            graph.compile(48_000.0, 2_000_000).err(),
            Some(GraphError::InvalidPreparation)
        );
        assert!(graph.compile(48_000.0, 128).is_ok());
    }

    #[test]
    fn parallel_scratch_slots_never_alias_unordered_dag_nodes() {
        let branches = 16usize;
        let mut graph = GraphDescription::default();
        graph.nodes.push(NodeSpec {
            id: 1,
            kind: NodeKind::InputRaw,
        });
        for branch in 0..branches {
            let first = 10 + branch as u64 * 2;
            let second = first + 1;
            graph.nodes.push(NodeSpec {
                id: first,
                kind: NodeKind::FixedGain { gain: 0.5 },
            });
            graph.nodes.push(NodeSpec {
                id: second,
                kind: NodeKind::Svf,
            });
            graph.connections.push(Connection {
                from: 1,
                output_port: 0,
                to: first,
                input_port: 0,
            });
            graph.connections.push(Connection {
                from: first,
                output_port: 0,
                to: second,
                input_port: 0,
            });
        }
        let mixer_id = 100u64;
        graph.nodes.push(NodeSpec {
            id: mixer_id,
            kind: NodeKind::Mixer {
                inputs: branches * 2,
                gains: vec![1.0; branches * 2],
                pans: vec![0.0; branches * 2],
                master: 0.25,
            },
        });
        let mut mix_port = 0usize;
        for branch in 0..branches {
            let first = 10 + branch as u64 * 2;
            let second = first + 1;
            // Sum the two-stage chains back down so both stages feed the mix.
            graph.connections.push(Connection {
                from: first,
                output_port: 0,
                to: mixer_id,
                input_port: mix_port,
            });
            mix_port += 1;
            graph.connections.push(Connection {
                from: second,
                output_port: 0,
                to: mixer_id,
                input_port: mix_port,
            });
            mix_port += 1;
        }
        graph.nodes.push(NodeSpec {
            id: 200,
            kind: NodeKind::Output,
        });
        graph.connections.push(Connection {
            from: mixer_id,
            output_port: 0,
            to: 200,
            input_port: 0,
        });

        let plan = graph.compile(48_000.0, 64).unwrap();
        let dag = &plan.parallel_dag;
        assert!(dag.max_width > 1, "wide graph must expose parallelism");
        let node_count = plan.nodes.len();
        let words = node_count.div_ceil(64);
        let mut reach = vec![0u64; node_count * words];
        for from in (0..node_count).rev() {
            for &child in &dag.child_indices[dag.child_offsets[from]..dag.child_offsets[from + 1]] {
                let (left, right) = reach.split_at_mut(child * words);
                let row = &mut left[from * words..(from + 1) * words];
                let child_row = &right[..words];
                for word in 0..words {
                    row[word] |= child_row[word];
                }
                row[child >> 6] |= 1u64 << (child & 63);
            }
        }
        let reaches = |a: usize, b: usize| (reach[a * words + (b >> 6)] >> (b & 63)) & 1 != 0;
        for a in 0..node_count {
            for b in (a + 1)..node_count {
                if !reaches(a, b) && !reaches(b, a) {
                    assert_ne!(
                        plan.nodes[a].scratch_slot, plan.nodes[b].scratch_slot,
                        "unordered DAG nodes {a} and {b} share scratch slot {}",
                        plan.nodes[a].scratch_slot
                    );
                }
            }
        }
    }
}
