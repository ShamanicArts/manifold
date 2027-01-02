use super::*;

struct CustomMidiOut {
    count: usize,
    events: [(usize, usize, EventKind); 64],
}

impl CustomMidiOut {
    fn new() -> Self {
        Self {
            count: 0,
            events: [(0, 0, EventKind::AllNotesOff); 64],
        }
    }
}

struct SpanContext<'a, 'b, 'c, 'd> {
    nodes: *mut CompiledNode,
    scratch_headers: *mut Vec<f32>,
    feedback_buses: *mut FeedbackBus,
    feedback_bus_count: usize,
    node_sleeping: *mut bool,
    node_sleep_state: *mut u8,
    node_scratch_zeroed: *mut bool,
    node_cv_zero_state: *mut u32,
    demand_dirty: *const AtomicBool,
    node_output_silent: *mut bool,
    node_silent_samples: *mut u32,
    node_span_origin: *const usize,
    node_span_len: *const usize,
    demand_active: *const bool,
    max_frames: usize,
    sample_rate: f32,
    quality_tier: u8,
    transport: TransportState,
    transport_span: TransportSpan,
    idle_sleep: bool,
    cv_latch_swap_gen: u32,
    input: [&'a [f32]; 2],
    sidechain: Option<[&'a [f32]; 2]>,
    io_input: Option<&'a InputBuffers<'b, 'c, 'd>>,
    io: *const CompiledIo,
    input_offset: usize,
    sub_offset: usize,
    span_frame: u64,
    frames: usize,
    silence: *const f32,
    silence_len: usize,
    cv_port_offsets: *const usize,
    cv_port_counts: *const usize,
    cv_latch_next: *mut f32,
    cv_latch_len: usize,
    mod_targets: *mut CompiledModTarget,
    mod_target_count: usize,
    param_offsets: *const NodeParamOffsetEntry,
    param_offset_count: usize,
    #[cfg(test)]
    scratch_zero_count: *const AtomicUsize,
}

// SAFETY: the `parallel_dag` guarantees every concurrent node touches a
// disjoint scratch slot, node index, and (for feedback buses) a disjoint or
// serialized feedback bus. All raw pointers remain valid for the synchronous
// duration of `AudioWorkerPool::execute_dag`.
unsafe impl Sync for SpanContext<'_, '_, '_, '_> {}

impl SpanContext<'_, '_, '_, '_> {
    #[inline]
    unsafe fn scratch_ptr(&self, slot: usize) -> *const f32 {
        unsafe { (*self.scratch_headers.add(slot)).as_ptr() }
    }

    #[inline]
    unsafe fn scratch_ptr_mut(&self, slot: usize) -> *mut f32 {
        unsafe { (*self.scratch_headers.add(slot)).as_mut_ptr() }
    }
}

#[inline]
unsafe fn feedback_bus_mut<'a>(
    buses: *mut FeedbackBus,
    count: usize,
    slot: usize,
) -> Option<&'a mut FeedbackBus> {
    if slot < count {
        Some(unsafe { &mut *buses.add(slot) })
    } else {
        None
    }
}

#[inline]
unsafe fn feedback_bus<'a>(
    buses: *const FeedbackBus,
    count: usize,
    slot: usize,
) -> Option<&'a FeedbackBus> {
    if slot < count {
        Some(unsafe { &*buses.add(slot) })
    } else {
        None
    }
}

unsafe fn scratch_slice<'a>(span: &SpanContext<'_, '_, '_, '_>, slot: usize) -> &'a [f32] {
    let len = span.max_frames * 2;
    unsafe { std::slice::from_raw_parts(span.scratch_ptr(slot), len) }
}

#[inline]
unsafe fn node_ref<'a>(nodes: *mut CompiledNode, index: usize) -> &'a CompiledNode {
    unsafe { &*nodes.add(index) }
}

unsafe fn scratch_slice_mut<'a>(span: &SpanContext<'_, '_, '_, '_>, slot: usize) -> &'a mut [f32] {
    let len = span.max_frames * 2;
    unsafe { std::slice::from_raw_parts_mut(span.scratch_ptr_mut(slot), len) }
}

#[inline]
unsafe fn write_cv_latch_zero(span: &SpanContext<'_, '_, '_, '_>, index: usize) {
    if span.cv_latch_next.is_null() {
        return;
    }
    unsafe {
        let offset = *span.cv_port_offsets.add(index);
        let count = *span.cv_port_counts.add(index);
        let end = offset.saturating_add(count).min(span.cv_latch_len);
        for pos in offset..end {
            *span.cv_latch_next.add(pos) = 0.0;
        }
    }
}

#[inline]
unsafe fn write_cv_latch_outputs(
    span: &SpanContext<'_, '_, '_, '_>,
    index: usize,
    left: &[f32],
    additional_outputs: &[Vec<f32>],
    frames: usize,
) {
    if span.cv_latch_next.is_null() || frames == 0 {
        return;
    }
    unsafe {
        let offset = *span.cv_port_offsets.add(index);
        let count = *span.cv_port_counts.add(index);
        let last = frames - 1;
        if offset < span.cv_latch_len && count > 0 {
            let v0 = left.get(last).copied().unwrap_or(0.0);
            *span.cv_latch_next.add(offset) = if v0.is_finite() { v0 } else { 0.0 };
        }
        for port in 1..count {
            let pos = offset + port;
            if pos >= span.cv_latch_len {
                break;
            }
            let v = additional_outputs
                .get(port - 1)
                .and_then(|buf| buf.get(last).copied())
                .unwrap_or(0.0);
            *span.cv_latch_next.add(pos) = if v.is_finite() { v } else { 0.0 };
        }
    }
}

#[inline]
unsafe fn mark_sleeping_node_zeroed(span: &SpanContext<'_, '_, '_, '_>, index: usize) {
    unsafe {
        // Every downstream consumer checks `*span.node_scratch_zeroed.add(src)`
        // and reads `&span.silence` / `0.0` directly, so sleeping nodes never
        // need per-sub-block scratch memsets even when scratch slots are shared
        // (`patchable == false`). We only invalidate the modulated parameter
        // cache once on entry and keep the CV latch zeroed across swap generations.
        if !*span.node_scratch_zeroed.add(index) {
            (*span.nodes.add(index)).invalidate_modulated_cache();
            write_cv_latch_zero(span, index);
            *span.node_scratch_zeroed.add(index) = true;
            *span.node_cv_zero_state.add(index) = span.cv_latch_swap_gen;
            #[cfg(test)]
            (*span.scratch_zero_count).fetch_add(1, Ordering::Relaxed);
        } else {
            let cv_state = *span.node_cv_zero_state.add(index);
            if cv_state != u32::MAX && cv_state != span.cv_latch_swap_gen {
                write_cv_latch_zero(span, index);
                *span.node_cv_zero_state.add(index) = u32::MAX;
            }
        }
    }
}

unsafe fn process_node_span<'a, 'b, 'c, 'd>(
    span: &SpanContext<'a, 'b, 'c, 'd>,
    index: usize,
    midi_out: &mut CustomMidiOut,
) {
    unsafe {
        midi_out.count = 0;
        let nodes = span.nodes;
        let frames = span.frames;
        let max_frames = span.max_frames;
        let silence = std::slice::from_raw_parts(span.silence, span.silence_len);
        if !(*nodes.add(index)).active {
            return;
        }
        if span.idle_sleep {
            if !*span.demand_active.add(index) {
                mark_sleeping_node_zeroed(span, index);
                if *span.node_sleep_state.add(index) != SLEEP_DEMAND {
                    *span.node_sleep_state.add(index) = SLEEP_DEMAND;
                    *span.node_sleeping.add(index) = true;
                    *span.node_output_silent.add(index) = true;
                    *span.node_silent_samples.add(index) = 0;
                }
                return;
            }
            if *span.node_sleep_state.add(index) == SLEEP_DEMAND {
                *span.node_sleep_state.add(index) = SLEEP_AWAKE;
                *span.node_sleeping.add(index) = false;
                *span.node_silent_samples.add(index) = 0;
                *span.node_output_silent.add(index) = false;
                let node = &mut *nodes.add(index);
                node.invalidate_modulated_cache();
                if node.is_audio_fx {
                    node.kernel.reset_processing();
                }
            }
            let idle_tail_samples = (*nodes.add(index)).idle_tail_samples;
            if let Some(tail) = idle_tail_samples {
                let node = &*nodes.add(index);
                let sig_inputs = node.signal_inputs;
                let mut all_audio_silent = true;
                for port in 0..sig_inputs {
                    if matches!(
                        node.input_signals.get(port),
                        Some(SignalKind::Audio | SignalKind::Ambisonics)
                    ) && let Some((src, _)) = node.sources[port]
                        && !*span.node_output_silent.add(src)
                    {
                        all_audio_silent = false;
                        break;
                    }
                }
                if all_audio_silent {
                    if *span.node_sleep_state.add(index) == SLEEP_IDLE_TAIL {
                        *span.node_output_silent.add(index) = true;
                        mark_sleeping_node_zeroed(span, index);
                        return;
                    }
                    if *span.node_output_silent.add(index)
                        && *span.node_silent_samples.add(index) >= tail
                    {
                        *span.node_sleep_state.add(index) = SLEEP_IDLE_TAIL;
                        *span.node_sleeping.add(index) = true;
                        *span.node_output_silent.add(index) = true;
                        mark_sleeping_node_zeroed(span, index);
                        return;
                    }
                    *span.node_silent_samples.add(index) =
                        (*span.node_silent_samples.add(index)).saturating_add(frames as u32);
                } else {
                    *span.node_silent_samples.add(index) = 0;
                    if *span.node_sleep_state.add(index) == SLEEP_IDLE_TAIL {
                        *span.node_sleep_state.add(index) = SLEEP_AWAKE;
                        *span.node_sleeping.add(index) = false;
                        *span.node_output_silent.add(index) = false;
                        (*nodes.add(index)).invalidate_modulated_cache();
                    }
                }
            }
        }
        let (voice_owner, allow_post_release) = {
            let node = &*nodes.add(index);
            (node.voice_owner, node.voice_sleep_post_release)
        };
        if let Some((alloc_idx, voice_idx)) = voice_owner {
            let sleeping = match &(*nodes.add(alloc_idx)).kernel {
                Kernel::VoiceAllocator(alloc) => {
                    let alloc_node = &*nodes.add(alloc_idx);
                    let has_level = alloc_node
                        .sources
                        .get(1 + voice_idx)
                        .is_some_and(|s| s.is_some());
                    alloc.is_voice_sleeping(voice_idx, has_level, allow_post_release)
                }
                _ => false,
            };
            if sleeping {
                *span.node_output_silent.add(index) = true;
                mark_sleeping_node_zeroed(span, index);
                return;
            }
        }
        *span.node_scratch_zeroed.add(index) = false;
        *span.node_cv_zero_state.add(index) = 0;
        if matches!(&(*nodes.add(index)).kernel, Kernel::CvFeedback) {
            let current_slot = (*nodes.add(index)).scratch_slot;
            let edge = node_ref(nodes, index).sources.first().copied().flatten();
            match edge {
                Some((source, output_port)) if !*span.node_scratch_zeroed.add(source) => {
                    let src_offset = span
                        .sub_offset
                        .saturating_sub(*span.node_span_origin.add(source));
                    let source_slot = (*nodes.add(source)).scratch_slot;
                    if output_port != 0 || source_slot != current_slot || src_offset != 0 {
                        if output_port == 0 {
                            let dst = std::slice::from_raw_parts_mut(
                                span.scratch_ptr_mut(current_slot),
                                max_frames * 2,
                            );
                            let src = std::slice::from_raw_parts(
                                span.scratch_ptr(source_slot),
                                max_frames * 2,
                            );
                            dst[..frames].copy_from_slice(&src[src_offset..src_offset + frames]);
                            dst[max_frames..max_frames + frames].copy_from_slice(
                                &src[max_frames + src_offset..max_frames + src_offset + frames],
                            );
                        } else {
                            let dst = std::slice::from_raw_parts_mut(
                                span.scratch_ptr_mut(current_slot),
                                max_frames * 2,
                            );
                            let buffer =
                                &node_ref(nodes, source).additional_outputs[output_port - 1];
                            dst[..frames].copy_from_slice(&buffer[src_offset..src_offset + frames]);
                            dst[max_frames..max_frames + frames].copy_from_slice(
                                &buffer[max_frames + src_offset..max_frames + src_offset + frames],
                            );
                        }
                    }
                }
                _ => {
                    let dst = std::slice::from_raw_parts_mut(
                        span.scratch_ptr_mut(current_slot),
                        max_frames * 2,
                    );
                    dst[..frames].fill(0.0);
                    dst[max_frames..max_frames + frames].fill(0.0);
                }
            }
            return;
        }
        let current_slot = (*nodes.add(index)).scratch_slot;
        let current_scratch = scratch_slice_mut(span, current_slot);
        let current = &mut *nodes.add(index);
        for port in 0..current.input_aligners.len() {
            if let (Some(aligner), Some((src, output_port))) =
                (current.input_aligners[port].as_mut(), current.sources[port])
            {
                let src_sleeping = *span.node_scratch_zeroed.add(src);
                let src_offset = span
                    .sub_offset
                    .saturating_sub(*span.node_span_origin.add(src));
                match current.input_signals[port] {
                    SignalKind::Ambisonics => {
                        if src_sleeping {
                            aligner.process_planar(silence, frames, frames, frames);
                        } else {
                            let buffer = if output_port == 0 {
                                &node_ref(nodes, src).ambisonics_output
                            } else {
                                &node_ref(nodes, src).additional_outputs[output_port - 1]
                            };
                            let src_stride = (*span.node_span_len.add(src)).max(frames);
                            aligner.process_planar(
                                &buffer[src_offset..],
                                src_stride,
                                frames,
                                frames,
                            );
                        }
                    }
                    _ => {
                        if src_sleeping {
                            aligner.process_planar(silence, max_frames, max_frames, frames);
                        } else {
                            let buffer = if output_port == 0 {
                                scratch_slice(span, (*nodes.add(src)).scratch_slot)
                            } else {
                                &node_ref(nodes, src).additional_outputs[output_port - 1]
                            };
                            aligner.process_planar(
                                &buffer[src_offset..],
                                max_frames,
                                max_frames,
                                frames,
                            );
                        }
                    }
                }
            }
        }
        if let Kernel::MidiArpeggiator(arp) = &mut current.kernel {
            arp.set_frame_hint(span.span_frame);
        }
        if !matches!(current.kernel, Kernel::FeedbackZone(_)) {
            for slot in 0..current.modulated.len() {
                let port_index = current.modulated[slot];
                let Some((source, output_port)) =
                    current.sources[current.signal_inputs + port_index]
                else {
                    continue;
                };
                let (mut value, retrigger_edge) = if *span.node_scratch_zeroed.add(source) {
                    (0.0, false)
                } else {
                    let src_offset = span
                        .sub_offset
                        .saturating_sub(*span.node_span_origin.add(source));
                    let buffer = if output_port == 0 {
                        scratch_slice(span, (*nodes.add(source)).scratch_slot)
                    } else {
                        &node_ref(nodes, source).additional_outputs[output_port - 1]
                    };
                    let v = buffer[src_offset];
                    // Detect 1-sample `Mono` retrigger pulse (`0.0` at sample 0, `> 0.5` at sample 1)
                    // emitted by `VoiceAllocator` so span-start parameter consumers (`AdsrEnvelope`
                    // gate, custom nodes, etc.) see a clean falling+rising edge on sample 0.
                    if v == 0.0
                        && frames > 1
                        && src_offset + 1 < buffer.len()
                        && buffer[src_offset + 1] > 0.5
                        && matches!(node_ref(nodes, source).kernel, Kernel::VoiceAllocator(_))
                    {
                        (buffer[src_offset + 1], true)
                    } else {
                        (v, false)
                    }
                };
                let id = current.parameter_ports[port_index].0;
                let mut has_offset = false;
                if span.param_offset_count > 0 && !span.param_offsets.is_null() {
                    let entries =
                        std::slice::from_raw_parts(span.param_offsets, span.param_offset_count);
                    for entry in entries {
                        if entry.node_idx == index && entry.param_id == id {
                            value += entry.offset;
                            has_offset = true;
                            break;
                        }
                    }
                }
                let t_idx = current.modulated_target_idx[slot];
                let (eff_l, eff_r, is_stereo) = if t_idx != u16::MAX
                    && (t_idx as usize) < span.mod_target_count
                    && !span.mod_targets.is_null()
                {
                    // SAFETY: each `(dst_idx, dst_param)` target belongs to one unique node
                    // `index`, and `ParallelDag` guarantees a node runs on at most one worker
                    // at a time, so updating `t.eff_l/eff_r` for `t.dst_idx == index` is disjoint.
                    let t = &mut *span.mod_targets.add(t_idx as usize);
                    let (l, r) = t.apply_onto(value);
                    t.eff_l = l;
                    t.eff_r = r;
                    if t.has_stereo && current.kernel.supports_stereo_params() {
                        (l, r, true)
                    } else {
                        let mono = if t.has_stereo { 0.5 * (l + r) } else { l };
                        (mono, mono, false)
                    }
                } else if has_offset {
                    let v = clamp_for_kernel(&current.kernel, id, value);
                    (v, v, false)
                } else {
                    (value, value, false)
                };
                let l_bits = eff_l.to_bits();
                let r_bits = eff_r.to_bits();
                let cache = &mut current.modulated_cache[slot];
                if retrigger_edge
                    || !cache.valid
                    || cache.was_stereo != is_stereo
                    || cache.eff_l_bits != l_bits
                    || cache.eff_r_bits != r_bits
                {
                    if retrigger_edge {
                        if is_stereo {
                            current.kernel.set_parameter_stereo(id, 0.0, 0.0);
                        } else {
                            current.kernel.set_parameter(id, 0.0);
                        }
                    }
                    if is_stereo {
                        current.kernel.set_parameter_stereo(id, eff_l, eff_r);
                    } else {
                        current.kernel.set_parameter(id, eff_l);
                    }
                    if span.idle_sleep
                        && current.has_custom_demand_gates
                        && let Kernel::Custom { node, .. } = &current.kernel
                        && node.param_affects_demand(id)
                    {
                        (*span.demand_dirty).store(true, Ordering::Relaxed);
                    }
                    cache.eff_l_bits = l_bits;
                    cache.eff_r_bits = r_bits;
                    cache.was_stereo = is_stereo;
                    cache.valid = true;
                    current.has_valid_modulated_cache = true;
                }
            }
        }
        let host_input = if let (Some(buses), Some(io)) = (span.io_input, span.io.as_ref()) {
            current.host_input.unwrap_or([None; 2]).map(|route| {
                route
                    .and_then(|r| buses.channel(r, &io.input_offsets))
                    .map(|samples| &samples[span.input_offset..span.input_offset + frames])
                    .unwrap_or(&silence[..frames])
            })
        } else if matches!(current.kernel, Kernel::InputSidechain) {
            span.sidechain.unwrap_or([&silence[..frames]; 2])
        } else {
            span.input
        };
        let source = |port: usize, channel: usize| -> &[f32] {
            match current.sources[port] {
                None => &silence[channel * max_frames..channel * max_frames + frames],
                Some((source, output_port)) => {
                    if let Some(aligner) = current.input_aligners[port].as_ref() {
                        return aligner.output(channel, frames);
                    }
                    if *span.node_scratch_zeroed.add(source) {
                        return &silence[channel * max_frames..channel * max_frames + frames];
                    }
                    let src_offset = span
                        .sub_offset
                        .saturating_sub(*span.node_span_origin.add(source));
                    let buffer = if output_port == 0 {
                        scratch_slice(span, (*nodes.add(source)).scratch_slot)
                    } else {
                        &node_ref(nodes, source).additional_outputs[output_port - 1]
                    };
                    let start = channel * max_frames + src_offset;
                    &buffer[start..start + frames]
                }
            }
        };
        let (left, right) = current_scratch.split_at_mut(max_frames);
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
            | Kernel::MidiScaleQuantizer(_)
            | Kernel::MidiVelocityMapper(_)
            | Kernel::MidiSwitch(_) => {
                left.fill(0.0);
                right.fill(0.0);
            }
            Kernel::MidiArpeggiator(arp) => {
                left.fill(0.0);
                right.fill(0.0);
                let trigger = current.sources.get(1).and_then(|s| s.map(|_| source(1, 0)));
                let select = current.sources.get(2).and_then(|s| s.map(|_| source(2, 0)));
                let (phase_slot, step_slot) = current.additional_outputs.split_at_mut(1);
                let (phase_l, phase_r) = phase_slot[0].split_at_mut(max_frames);
                let (step_l, step_r) = step_slot[0].split_at_mut(max_frames);
                let emitted = arp.process_control_span(
                    frames,
                    span.span_frame,
                    trigger,
                    select,
                    &mut phase_l[..frames],
                    &mut step_l[..frames],
                    &mut midi_out.events,
                );
                phase_r[..frames].copy_from_slice(&phase_l[..frames]);
                step_r[..frames].copy_from_slice(&step_l[..frames]);
                midi_out.count = emitted;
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
                if let Some(bus) =
                    feedback_bus_mut(span.feedback_buses, span.feedback_bus_count, state.bus_slot)
                {
                    let write_base = bus.write + span.sub_offset;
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
                if let Some(bus) =
                    feedback_bus(span.feedback_buses, span.feedback_bus_count, state.bus_slot)
                {
                    let sr = f64::from(span.sample_rate.max(1.0));
                    let min_delay = (CONTROL_SUB_BLOCK as f64 + 2.0).max(34.0);
                    let max_delay = (bus.left.len().saturating_sub(CONTROL_SUB_BLOCK + 4)) as f64;
                    let read_origin = (bus.write + span.sub_offset) as f64;
                    let target_r_ms = if state.target_delay_right_ms > 0.0 {
                        state.target_delay_right_ms
                    } else {
                        state.target_delay_ms
                    };
                    for i in 0..frames {
                        state.delay_ms += (state.target_delay_ms - state.delay_ms) * state.smooth;
                        state.delay_right_ms += (target_r_ms - state.delay_right_ms) * state.smooth;
                        state.gain += (state.target_gain - state.gain) * state.smooth;
                        state.cross += (state.target_cross - state.cross) * state.smooth;
                        let delay_l =
                            (f64::from(state.delay_ms) * 0.001 * sr).clamp(min_delay, max_delay);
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
                target_r,
                current_r,
                smoothing,
                muted,
            } => {
                let from_left = source(0, 0);
                let from_right = source(0, 1);
                let requested_l = if *muted { 0.0 } else { *target };
                let requested_r = if *muted { 0.0 } else { *target_r };
                let was_nonzero = current.abs() > 1e-7 || current_r.abs() > 1e-7;
                if requested_l == requested_r && *current == *current_r {
                    for frame in 0..frames {
                        let next = *current + (requested_l - *current) * *smoothing;
                        // At f32 precision the exponential step can round back
                        // to current forever. Finish at the authored target.
                        *current = if next == *current { requested_l } else { next };
                        left[frame] = from_left[frame] * *current;
                        right[frame] = from_right[frame] * *current;
                    }
                    *current_r = *current;
                } else {
                    for frame in 0..frames {
                        let next_l = *current + (requested_l - *current) * *smoothing;
                        *current = if next_l == *current {
                            requested_l
                        } else {
                            next_l
                        };
                        let next_r = *current_r + (requested_r - *current_r) * *smoothing;
                        *current_r = if next_r == *current_r {
                            requested_r
                        } else {
                            next_r
                        };
                        left[frame] = from_left[frame] * *current;
                        right[frame] = from_right[frame] * *current_r;
                    }
                }
                if span.idle_sleep
                    && was_nonzero
                    && current.abs() <= 1e-7
                    && current_r.abs() <= 1e-7
                {
                    (*span.demand_dirty).store(true, Ordering::Relaxed);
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
            Kernel::LinearBlend {
                mix,
                current,
                smoothing,
            } => {
                let a_left = source(0, 0);
                let a_right = source(0, 1);
                let b_left = source(1, 0);
                let b_right = source(1, 1);
                let target = *mix;
                if (target - *current).abs() <= 1e-6 {
                    *current = target;
                    let dry = 1.0 - target;
                    for frame in 0..frames {
                        left[frame] = a_left[frame] * dry + b_left[frame] * target;
                        right[frame] = a_right[frame] * dry + b_right[frame] * target;
                    }
                } else {
                    let was_zero = *current <= 1e-6;
                    let was_full = *current >= 1.0 - 1e-6;
                    for frame in 0..frames {
                        let next = *current + (target - *current) * *smoothing;
                        *current = if next == *current { target } else { next };
                        let wet = *current;
                        let dry = 1.0 - wet;
                        left[frame] = a_left[frame] * dry + b_left[frame] * wet;
                        right[frame] = a_right[frame] * dry + b_right[frame] * wet;
                    }
                    if span.idle_sleep {
                        let crossed = (!was_zero && *current <= 1e-6)
                            || (!was_full && *current >= 1.0 - 1e-6);
                        if crossed {
                            (*span.demand_dirty).store(true, Ordering::Relaxed);
                        }
                    }
                }
            }
            Kernel::Crossfader(state) => {
                let a_left = source(0, 0);
                let a_right = source(0, 1);
                let b_left = source(1, 0);
                let b_right = source(1, 1);
                let steady =
                    (0..3).all(|index| (state.target[index] - state.current[index]).abs() <= 1e-6);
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
                    let mix_was_zero = state.current[2] <= 1e-6;
                    let mix_was_full = state.current[2] >= 1.0 - 1e-6;
                    let was_full_a = state.current[0] <= -0.9999;
                    let was_full_b = state.current[0] >= 0.9999;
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
                    if span.idle_sleep {
                        let crossed = (!mix_was_zero && state.current[2] <= 1e-6)
                            || (!mix_was_full && state.current[2] >= 1.0 - 1e-6)
                            || (!was_full_a && state.current[0] <= -0.9999)
                            || (!was_full_b && state.current[0] >= 0.9999);
                        if crossed {
                            (*span.demand_dirty).store(true, Ordering::Relaxed);
                        }
                    }
                }
            }
            Kernel::Mixer(state) => {
                let bus_count = state.gains.len();
                let master_steady = (state.target_master - state.master).abs() <= 1e-6;
                let mut steady = master_steady;
                for bus in 0..bus_count {
                    if current.sources[bus].is_none() {
                        state.gains[bus] = state.target_gains[bus];
                        state.pans[bus] = state.target_pans[bus];
                    } else if steady
                        && ((state.target_gains[bus] - state.gains[bus]).abs() > 1e-6
                            || (state.target_pans[bus] - state.pans[bus]).abs() > 1e-6)
                    {
                        steady = false;
                    }
                }
                if steady {
                    left[..frames].fill(0.0);
                    right[..frames].fill(0.0);
                    let master = state.master;
                    if master.abs() > 1e-7 {
                        for bus in 0..bus_count {
                            let Some((src, _)) = current.sources[bus] else {
                                continue;
                            };
                            if current.input_aligners[bus].is_none()
                                && *span.node_scratch_zeroed.add(src)
                            {
                                continue;
                            }
                            let g = state.gains[bus] * master;
                            if g.abs() <= 1e-7 {
                                continue;
                            }
                            let t = 0.5 * (state.pans[bus].clamp(-1.0, 1.0) + 1.0);
                            let (pan_right, pan_left) = (0.5 * std::f32::consts::PI * t).sin_cos();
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
                    left[..frames].fill(0.0);
                    right[..frames].fill(0.0);
                    let s = state.smoothing;
                    let one_minus_s = 1.0 - s;
                    let span_decay = one_minus_s.powi(frames as i32);
                    let master_was_nz = state.master.abs() > 1e-7;
                    let master_muted = master_steady && !master_was_nz;
                    let mut bus_crossed_zero = false;
                    for bus in 0..bus_count {
                        let Some((src, _)) = current.sources[bus] else {
                            continue;
                        };
                        let tg = state.target_gains[bus];
                        let tp = state.target_pans[bus];
                        let was_nz = state.gains[bus].abs() > 1e-7;
                        let bus_muted = !was_nz && tg.abs() <= 1e-7;
                        let bus_sleeping = current.input_aligners[bus].is_none()
                            && *span.node_scratch_zeroed.add(src);
                        if master_muted || bus_muted || bus_sleeping {
                            if bus_muted {
                                state.gains[bus] = tg;
                            } else {
                                state.gains[bus] = tg + (state.gains[bus] - tg) * span_decay;
                            }
                            if (tp - state.pans[bus]).abs() <= 1e-6 {
                                state.pans[bus] = tp;
                            } else {
                                state.pans[bus] = tp + (state.pans[bus] - tp) * span_decay;
                            }
                            if was_nz && state.gains[bus].abs() <= 1e-7 {
                                bus_crossed_zero = true;
                            }
                            continue;
                        }
                        let gain_steady = (tg - state.gains[bus]).abs() <= 1e-6;
                        let pan_steady = (tp - state.pans[bus]).abs() <= 1e-6;
                        let src_l = source(bus, 0);
                        let src_r = source(bus, 1);
                        if pan_steady {
                            let t = 0.5 * (state.pans[bus].clamp(-1.0, 1.0) + 1.0);
                            let (pan_right, pan_left) = (0.5 * std::f32::consts::PI * t).sin_cos();
                            if gain_steady {
                                let gl = state.gains[bus] * pan_left;
                                let gr = state.gains[bus] * pan_right;
                                for frame in 0..frames {
                                    left[frame] += src_l[frame] * gl;
                                    right[frame] += src_r[frame] * gr;
                                }
                            } else {
                                let mut g = state.gains[bus];
                                for frame in 0..frames {
                                    g += (tg - g) * s;
                                    left[frame] += src_l[frame] * (g * pan_left);
                                    right[frame] += src_r[frame] * (g * pan_right);
                                }
                                state.gains[bus] = g;
                            }
                        } else {
                            // Interpolate equal-power `(pan_left, pan_right)` across <=32-sample
                            // chunks (2 `sin_cos` calls per chunk instead of 1 per sample).
                            const PAN_CHUNK: usize = 32;
                            let mut g = state.gains[bus];
                            let mut p = state.pans[bus];
                            let mut start = 0;
                            while start < frames {
                                let n = (frames - start).min(PAN_CHUNK);
                                let p_first = p + (tp - p) * s;
                                let p_last = if n == 1 {
                                    p_first
                                } else {
                                    let chunk_decay = if n == frames {
                                        span_decay
                                    } else {
                                        one_minus_s.powi(n as i32)
                                    };
                                    tp + (p - tp) * chunk_decay
                                };
                                let t0 = 0.5 * (p_first.clamp(-1.0, 1.0) + 1.0);
                                let (pr0, pl0) = (0.5 * std::f32::consts::PI * t0).sin_cos();
                                let (dpl, dpr) = if n > 1 {
                                    let t1 = 0.5 * (p_last.clamp(-1.0, 1.0) + 1.0);
                                    let (pr1, pl1) = (0.5 * std::f32::consts::PI * t1).sin_cos();
                                    let inv = 1.0 / (n - 1) as f32;
                                    ((pl1 - pl0) * inv, (pr1 - pr0) * inv)
                                } else {
                                    (0.0, 0.0)
                                };
                                let mut pl = pl0;
                                let mut pr = pr0;
                                if gain_steady {
                                    for frame in start..(start + n) {
                                        left[frame] += src_l[frame] * (g * pl);
                                        right[frame] += src_r[frame] * (g * pr);
                                        pl += dpl;
                                        pr += dpr;
                                    }
                                } else {
                                    for frame in start..(start + n) {
                                        g += (tg - g) * s;
                                        left[frame] += src_l[frame] * (g * pl);
                                        right[frame] += src_r[frame] * (g * pr);
                                        pl += dpl;
                                        pr += dpr;
                                    }
                                }
                                p = p_last;
                                start += n;
                            }
                            state.gains[bus] = g;
                            state.pans[bus] = p;
                        }
                        if was_nz && state.gains[bus].abs() <= 1e-7 {
                            bus_crossed_zero = true;
                        }
                    }
                    if master_steady {
                        let m = state.master;
                        if (m - 1.0).abs() > 1e-6 && m.abs() > 1e-7 {
                            for frame in 0..frames {
                                left[frame] *= m;
                                right[frame] *= m;
                            }
                        }
                    } else {
                        let mut m = state.master;
                        for frame in 0..frames {
                            m += (state.target_master - m) * s;
                            left[frame] *= m;
                            right[frame] *= m;
                        }
                        state.master = m;
                    }
                    if span.idle_sleep
                        && ((master_was_nz && state.master.abs() <= 1e-7) || bus_crossed_zero)
                    {
                        (*span.demand_dirty).store(true, Ordering::Relaxed);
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
                let was_active = span.idle_sleep && current.feeds_demand_gate && !slew.is_silent();
                slew.process_planar([source(0, 0), source(0, 1)], [left, right]);
                if was_active && slew.is_silent() {
                    (*span.demand_dirty).store(true, Ordering::Relaxed);
                }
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
                    current.additional_outputs[0].split_at_mut(max_frames);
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
                let mut voice_slept = false;
                for voice in 0..node.voices() {
                    let level = current.sources[1 + voice].map(|_| source(1 + voice, 0)[0]);
                    voice_slept |= node.report_level(voice, level);
                }
                if voice_slept && span.idle_sleep {
                    (*span.demand_dirty).store(true, Ordering::Relaxed);
                }
                let voice_count = node.voices();
                for voice in 0..voice_count {
                    let retrigger = node.take_retrigger(voice);
                    let gliding = node.is_gliding(voice);
                    let values = node.outputs(voice);
                    // Lanes 0 (gate) and 3 (velocity) are constant across the span (with optional 1-sample retrigger dip).
                    for lane in [0usize, 3usize] {
                        let value = values[lane];
                        let port = voice * 4 + lane;
                        let (lane_left, lane_right) = if port == 0 {
                            (&mut *left, &mut *right)
                        } else {
                            let (l, r) =
                                current.additional_outputs[port - 1].split_at_mut(max_frames);
                            (&mut l[..frames], &mut r[..frames])
                        };
                        if retrigger && lane == 0 && value > 0.5 && frames > 0 {
                            lane_left[0] = 0.0;
                            lane_right[0] = 0.0;
                            if frames > 1 {
                                lane_left[1..].fill(value);
                                lane_right[1..].fill(value);
                            }
                        } else {
                            lane_left.fill(value);
                            lane_right.fill(value);
                        }
                    }
                    // Lanes 1 (note) and 2 (pitch Hz): per-sample portamento when gliding, else fast fill.
                    let note_port = voice * 4 + 1;
                    let pitch_port = voice * 4 + 2;
                    if gliding {
                        let (note_buf, pitch_buf) = {
                            let (before, after) =
                                current.additional_outputs.split_at_mut(pitch_port - 1);
                            (&mut before[note_port - 1], &mut after[0])
                        };
                        let (note_l, note_r) = note_buf.split_at_mut(max_frames);
                        let (pitch_l, pitch_r) = pitch_buf.split_at_mut(max_frames);
                        for f in 0..frames {
                            let (n_val, p_val) = node.step_glide_sample(voice, span.sample_rate);
                            note_l[f] = n_val;
                            note_r[f] = n_val;
                            pitch_l[f] = p_val;
                            pitch_r[f] = p_val;
                        }
                    } else {
                        for lane in [1usize, 2usize] {
                            let value = values[lane];
                            let port = voice * 4 + lane;
                            let (l, r) =
                                current.additional_outputs[port - 1].split_at_mut(max_frames);
                            l[..frames].fill(value);
                            r[..frames].fill(value);
                        }
                    }
                    let expr = node.expression_outputs(voice);
                    for (lane, &value) in expr.iter().enumerate() {
                        let port = voice_count * 4 + voice * 2 + lane;
                        let (l, r) = current.additional_outputs[port - 1].split_at_mut(max_frames);
                        l[..frames].fill(value);
                        r[..frames].fill(value);
                    }
                }
            }
            Kernel::AudioSwitch(node) => {
                let mix_before = node.mix();
                node.process_planar(
                    [source(0, 0), source(0, 1)],
                    [source(1, 0), source(1, 1)],
                    source(2, 0),
                    [left, right],
                );
                if span.idle_sleep {
                    let mix_after = node.mix();
                    let crossed = (mix_before > 1e-4 && mix_after <= 1e-4)
                        || (mix_before < 1.0 - 1e-4 && mix_after >= 1.0 - 1e-4);
                    if crossed {
                        (*span.demand_dirty).store(true, Ordering::Relaxed);
                    }
                }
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
                if span.transport.valid && node.sync_host_enabled() && current.sources[1].is_none()
                {
                    node.apply_host_transport(span.transport);
                }
                let (reset, tempo) = (source(0, 0), source(1, 0));
                let (tick, gate) = current.additional_outputs.split_at_mut(1);
                let (tick_left, tick_right) = tick[0].split_at_mut(max_frames);
                let (gate_left, gate_right) = gate[0].split_at_mut(max_frames);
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
                    current.additional_outputs[0].split_at_mut(max_frames);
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
                let (fall_left, fall_right) = fall[0].split_at_mut(max_frames);
                let (state_left, state_right) = state[0].split_at_mut(max_frames);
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
                let (peak_left, peak_right) = peak[0].split_at_mut(max_frames);
                let (pitch_left, pitch_right) = pitch[0].split_at_mut(max_frames);
                let (clarity_left, clarity_right) = clarity[0].split_at_mut(max_frames);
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
                if span.transport.valid {
                    node.apply_host_transport(span.transport);
                }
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
                    let (l, r) = output.split_at_mut(max_frames);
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
                    let (l, r) = output.split_at_mut(max_frames);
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
                oscillator.process_stereo_block(sync, &mut left[..frames], &mut right[..frames]);
            }
            Kernel::AdsrEnvelope(envelope) => {
                let was_idle = envelope.is_idle();
                let from_left = source(0, 0);
                let from_right = source(0, 1);
                let (level_out, rest) = current.additional_outputs.split_at_mut(1);
                let (eoa_out, eoc_out) = rest.split_at_mut(1);
                let (level_left, level_right) = level_out[0].split_at_mut(max_frames);
                let (eoa_left, eoa_right) = eoa_out[0].split_at_mut(max_frames);
                let (eoc_left, eoc_right) = eoc_out[0].split_at_mut(max_frames);
                for frame in 0..frames {
                    let (level, eoa, eoc) = envelope.process_sample_with_triggers();
                    left[frame] = from_left[frame] * level;
                    right[frame] = from_right[frame] * level;
                    level_left[frame] = level;
                    level_right[frame] = level;
                    eoa_left[frame] = eoa;
                    eoa_right[frame] = eoa;
                    eoc_left[frame] = eoc;
                    eoc_right[frame] = eoc;
                }
                if span.idle_sleep && was_idle != envelope.is_idle() {
                    (*span.demand_dirty).store(true, Ordering::Relaxed);
                }
            }
            Kernel::AdEnvelope(envelope) => {
                let from_left = source(0, 0);
                let from_right = source(0, 1);
                let trig = source(1, 0);
                let (level_out, rest) = current.additional_outputs.split_at_mut(1);
                let (eoa_out, eoc_out) = rest.split_at_mut(1);
                let (level_left, level_right) = level_out[0].split_at_mut(max_frames);
                let (eoa_left, eoa_right) = eoa_out[0].split_at_mut(max_frames);
                let (eoc_left, eoc_right) = eoc_out[0].split_at_mut(max_frames);
                for frame in 0..frames {
                    let (level, eoa, eoc) = envelope.step_with_triggers(trig[frame]);
                    left[frame] = from_left[frame] * level;
                    right[frame] = from_right[frame] * level;
                    level_left[frame] = level;
                    level_right[frame] = level;
                    eoa_left[frame] = eoa;
                    eoa_right[frame] = eoa;
                    eoc_left[frame] = eoc;
                    eoc_right[frame] = eoc;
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
                if span.transport.valid
                    && lfo.sync_enabled()
                    && !current
                        .modulated
                        .iter()
                        .any(|&slot| current.parameter_ports[slot].0 == 4)
                {
                    lfo.apply_host_transport(span.transport);
                }
                let (inverted, rest) = current.additional_outputs.split_at_mut(1);
                let (unipolar, phase_out) = rest.split_at_mut(1);
                let (inv_left, inv_right) = inverted[0].split_at_mut(max_frames);
                let (uni_left, uni_right) = unipolar[0].split_at_mut(max_frames);
                let (ph_left, ph_right) = phase_out[0].split_at_mut(max_frames);
                for frame in 0..frames {
                    let (value, phase) = lfo.process_sample_with_phase();
                    left[frame] = value;
                    right[frame] = value;
                    inv_left[frame] = -value;
                    inv_right[frame] = -value;
                    uni_left[frame] = (value + 1.0) * 0.5;
                    uni_right[frame] = uni_left[frame];
                    ph_left[frame] = phase;
                    ph_right[frame] = phase;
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
                let was_nz0 = current[0].abs() > 1e-7;
                let was_nz1 = current[1].abs() > 1e-7;
                for frame in 0..frames {
                    for index in 0..2 {
                        current[index] += (target[index] - current[index]) * *smoothing;
                    }
                    let effective = (current[0] + current[1] * cv[frame]).clamp(0.0, 2.0);
                    *last_effective = effective;
                    left[frame] = from_left[frame] * effective;
                    right[frame] = from_right[frame] * effective;
                }
                if span.idle_sleep
                    && ((was_nz0 && current[0].abs() <= 1e-7)
                        || (was_nz1 && current[1].abs() <= 1e-7))
                {
                    (*span.demand_dirty).store(true, Ordering::Relaxed);
                }
            }
            Kernel::PhraseGain(gain) => {
                gain.process_planar([source(0, 0), source(0, 1)], source(1, 0), [left, right])
            }
            Kernel::Custom { node, spec, .. } => {
                static EMPTY_PARTIALS: [f32; crate::PARTIALS_BLOCK_FLOATS] =
                    [0.0; crate::PARTIALS_BLOCK_FLOATS];
                let silence_slice = &silence[..frames];
                let mut input_signals = [SignalKind::Audio; MAX_CUSTOM_PORTS];
                let in_count = current.signal_inputs.min(MAX_CUSTOM_PORTS);
                for (port, signal) in input_signals.iter_mut().enumerate().take(in_count) {
                    *signal = spec.inputs[port].signal;
                }
                // Pre-pack any unaligned `SignalKind::Ambisonics` inputs whose producer
                // ran over a wider span or earlier origin (e.g. during timed custom-MIDI
                // sub-span splits) into preallocated per-port scratch so all 4 channels
                // `[W, Y, Z, X]` stay stride-aligned at `frames` with zero allocation.
                let foa_len = frames * crate::FOA_CHANNELS;
                for (port, &sig) in input_signals.iter().enumerate().take(in_count) {
                    if sig != SignalKind::Ambisonics || current.input_aligners[port].is_some() {
                        continue;
                    }
                    let Some((src, out_port)) = current.sources[port] else {
                        continue;
                    };
                    if *span.node_scratch_zeroed.add(src) {
                        continue;
                    }
                    let src_origin = *span.node_span_origin.add(src);
                    let src_offset = span.sub_offset.saturating_sub(src_origin);
                    let src_stride = (*span.node_span_len.add(src)).max(frames);
                    if (src_offset != 0 || src_stride != frames)
                        && let Some(dst_buf) = current.ambisonics_input_scratch.get_mut(port)
                        && dst_buf.len() >= foa_len
                    {
                        let raw_src: &[f32] = if out_port == 0 {
                            &node_ref(nodes, src).ambisonics_output
                        } else {
                            &node_ref(nodes, src).additional_outputs[out_port - 1]
                        };
                        for ch in 0..crate::FOA_CHANNELS {
                            let src_start = ch * src_stride + src_offset;
                            let dst_start = ch * frames;
                            if src_start + frames <= raw_src.len() {
                                dst_buf[dst_start..dst_start + frames]
                                    .copy_from_slice(&raw_src[src_start..src_start + frames]);
                            } else {
                                dst_buf[dst_start..dst_start + frames].fill(0.0);
                            }
                        }
                    }
                }
                let mut input_left = [silence_slice; MAX_CUSTOM_PORTS];
                let mut input_right = [silence_slice; MAX_CUSTOM_PORTS];
                let mut input_connected_mask = 0u32;
                for port in 0..in_count {
                    if current.sources[port].is_some() {
                        input_connected_mask |= 1u32 << port;
                    }
                    let sig = input_signals[port];
                    if sig == SignalKind::Partials {
                        input_left[port] = current.sources[port]
                            .filter(|&(src, _)| !*span.node_scratch_zeroed.add(src))
                            .map(|(src, out_port)| {
                                if out_port == 0 {
                                    &node_ref(nodes, src).partial_output[..]
                                } else {
                                    &node_ref(nodes, src).additional_outputs[out_port - 1]
                                        [..crate::PARTIALS_BLOCK_FLOATS]
                                }
                            })
                            .unwrap_or(&EMPTY_PARTIALS);
                        input_right[port] = &EMPTY_PARTIALS;
                    } else if sig == SignalKind::Ambisonics {
                        input_left[port] = match current.sources[port] {
                            None => &silence[..foa_len],
                            Some((src, out_port)) => {
                                if let Some(aligner) = current.input_aligners[port].as_ref() {
                                    aligner.output_packed(frames)
                                } else if *span.node_scratch_zeroed.add(src) {
                                    &silence[..foa_len]
                                } else {
                                    let src_origin = *span.node_span_origin.add(src);
                                    let src_offset = span.sub_offset.saturating_sub(src_origin);
                                    let src_stride = (*span.node_span_len.add(src)).max(frames);
                                    if (src_offset != 0 || src_stride != frames)
                                        && let Some(repacked) =
                                            current.ambisonics_input_scratch.get(port)
                                        && repacked.len() >= foa_len
                                    {
                                        &repacked[..foa_len]
                                    } else if out_port == 0 {
                                        &node_ref(nodes, src).ambisonics_output[..foa_len]
                                    } else {
                                        &node_ref(nodes, src).additional_outputs[out_port - 1]
                                            [..foa_len]
                                    }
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
                                extra[max_frames..max_frames + frames].fill(0.0);
                            }
                        }
                    } else {
                        extra[..frames].fill(0.0);
                        extra[max_frames..max_frames + frames].fill(0.0);
                    }
                }
                let out0_is_partials = out_count > 0 && output_signals[0] == SignalKind::Partials;
                let out0_is_ambisonics =
                    out_count > 0 && output_signals[0] == SignalKind::Ambisonics;
                if out0_is_ambisonics {
                    current.ambisonics_output[..foa_len].fill(0.0);
                }
                let mut partials_scratch = [0.0f32; crate::PARTIALS_BLOCK_FLOATS];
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
                        span.sample_rate,
                        max_frames,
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
                    .with_input_connected_mask(input_connected_mask)
                    .with_transport(span.transport)
                    .with_transport_span(span.transport_span)
                    .with_quality_tier(span.quality_tier);
                    for &port_index in &current.modulated {
                        let param_id = current.parameter_ports[port_index].0;
                        let mod_buf = source(current.signal_inputs + port_index, 0);
                        ctx.push_param_audio(param_id, mod_buf);
                    }
                    let custom_demand_ports = if span.idle_sleep && current.has_custom_demand_gates
                    {
                        current.signal_inputs.min(32)
                    } else {
                        0
                    };
                    let mut pre_demand_mask = 0u32;
                    for p in 0..custom_demand_ports {
                        if node.input_port_demanded(p) {
                            pre_demand_mask |= 1u32 << p;
                        }
                    }
                    node.process(&mut ctx);
                    if custom_demand_ports > 0 {
                        let mut post_demand_mask = 0u32;
                        for p in 0..custom_demand_ports {
                            if node.input_port_demanded(p) {
                                post_demand_mask |= 1u32 << p;
                            }
                        }
                        if post_demand_mask != pre_demand_mask {
                            (*span.demand_dirty).store(true, Ordering::Relaxed);
                        }
                    }
                    if output_signals[..out_count].contains(&SignalKind::Midi) {
                        custom_midi_count = node
                            .drain_midi_output_timed(&mut midi_out.events)
                            .min(midi_out.events.len());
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
                for (signal, output) in extra_signals.zip(current.additional_outputs.iter_mut()) {
                    if *signal == SignalKind::Control {
                        let (cl, cr) = output.split_at_mut(max_frames);
                        cr[..frames].copy_from_slice(&cl[..frames]);
                    }
                }
                if span.idle_sleep && current.feeds_idle_tail_fx {
                    let out_is_audio = current
                        .output_signals
                        .first()
                        .is_some_and(|s| *s == SignalKind::Audio);
                    if out_is_audio {
                        let silent = left[..frames].iter().all(|&v| v.abs() <= 1e-6)
                            && right[..frames].iter().all(|&v| v.abs() <= 1e-6);
                        (*span.node_output_silent.add(index)) = silent;
                    } else {
                        (*span.node_output_silent.add(index)) = false;
                    }
                }
                write_cv_latch_outputs(span, index, left, &current.additional_outputs, frames);
                midi_out.count = custom_midi_count;
                return;
            }
            Kernel::Output => {
                left.copy_from_slice(source(0, 0));
                right.copy_from_slice(source(0, 1));
            }
        }
        write_cv_latch_outputs(span, index, left, &current.additional_outputs, frames);
        if span.idle_sleep && current.feeds_idle_tail_fx {
            let out_is_audio = matches!(current.kernel, Kernel::Output)
                || current
                    .output_signals
                    .first()
                    .is_some_and(|s| *s == SignalKind::Audio);
            if out_is_audio {
                let silent = left[..frames].iter().all(|&v| v.abs() <= 1e-6)
                    && right[..frames].iter().all(|&v| v.abs() <= 1e-6);
                *span.node_output_silent.add(index) = silent;
            } else {
                *span.node_output_silent.add(index) = false;
            }
        }
    }
}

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

    /// Whether updating `(index, parameter)` from `old_value` to `new_value`
    /// could alter `compute_demand_active()` (either by toggling/crossing zero
    /// or one on a demand-gating router/gain or by updating a control source
    /// that feeds a demand gate). Non-gating DSP parameters (cutoff, wavetable
    /// position, filter resonance, interior gains/mixes) return `false` so
    /// morphing 150 params/block never triggers full-graph demand recomputation.
    fn param_affects_demand(
        &self,
        index: usize,
        parameter: u32,
        old_value: Option<f32>,
        new_value: f32,
    ) -> bool {
        if let Some(old) = old_value
            && old.to_bits() == new_value.to_bits()
        {
            return false;
        }
        let node = &self.nodes[index];
        if node.feeds_demand_gate {
            return true;
        }
        let old = old_value.unwrap_or(0.0);
        match &node.kernel {
            Kernel::LinearBlend { .. } => {
                parameter == 0
                    && (old <= 1e-5
                        || new_value <= 1e-5
                        || old >= 1.0 - 1e-5
                        || new_value >= 1.0 - 1e-5)
            }
            Kernel::Gain { .. } => match parameter {
                0 => old.abs() <= 1e-5 || new_value.abs() <= 1e-5,
                1 => (old >= 0.5) != (new_value >= 0.5),
                _ => false,
            },
            Kernel::FixedGain { .. } => {
                parameter == 0 && (old.abs() <= 1e-5 || new_value.abs() <= 1e-5)
            }
            Kernel::Sum2 { .. } => {
                matches!(parameter, 0 | 1) && (old.abs() <= 1e-5 || new_value.abs() <= 1e-5)
            }
            Kernel::Crossfader(_) => match parameter {
                0 => old.abs() >= 0.999 || new_value.abs() >= 0.999,
                2 => {
                    old <= 1e-5 || new_value <= 1e-5 || old >= 1.0 - 1e-5 || new_value >= 1.0 - 1e-5
                }
                _ => false,
            },
            Kernel::AudioSwitch(_) => parameter == 0 && (old >= 0.5) != (new_value >= 0.5),
            Kernel::Mixer(_) => match parameter {
                0 => old.abs() <= 1e-5 || new_value.abs() <= 1e-5,
                65 => {
                    old <= 1e-5 || new_value <= 1e-5 || old >= 1.0 - 1e-5 || new_value >= 1.0 - 1e-5
                }
                66 => (old >= 0.5) != (new_value >= 0.5),
                id => {
                    matches!(
                        crate::parameter_catalog::mixer_input_for_parameter(id),
                        Some((_, false))
                    ) && (old.abs() <= 1e-5 || new_value.abs() <= 1e-5)
                }
            },
            Kernel::ModulatedGain { .. } => {
                matches!(parameter, 0 | 1) && (old.abs() <= 1e-5 || new_value.abs() <= 1e-5)
            }
            Kernel::CvSelect(_) => {
                parameter == 0 && (old.round() as i32) != (new_value.round() as i32)
            }
            Kernel::CvMath(math) => match parameter {
                0 => (old.round() as i32) != (new_value.round() as i32),
                1 => (math.target_parameter(0).unwrap_or(0.0).round() as u32) == 2,
                _ => false,
            },
            Kernel::Custom { node, .. } => node.param_affects_demand(parameter),
            _ => false,
        }
    }

    pub fn set_parameter(&mut self, node: NodeId, parameter: u32, value: f32) -> bool {
        let Some(index) = self.find_node(node) else {
            return false;
        };
        let old_value = self.nodes[index].kernel.target_parameter(parameter);
        if value.is_finite() && self.param_affects_demand(index, parameter, old_value, value) {
            self.demand_dirty.store(true, Ordering::Relaxed);
        }
        let active_offset = if value.is_finite() {
            if let Kernel::Custom { node, spec, .. } = &self.nodes[index].kernel
                && self.param_offsets.has_offset(index, parameter)
                && (spec
                    .parameter_by_id(parameter)
                    .is_some_and(|param| value < param.min || value > param.max)
                    || !node.validate_parameter(parameter, value))
            {
                return false;
            }
            if let Some(slot) = self.nodes[index].parameter_port_slot(parameter) {
                self.nodes[index].parameter_ports[slot].1 = value;
            }
            if self.nodes[index].has_valid_modulated_cache {
                let node_mut = &mut self.nodes[index];
                for (mod_slot, &port_index) in node_mut.modulated.iter().enumerate() {
                    if node_mut.parameter_ports[port_index].0 == parameter {
                        node_mut.modulated_cache[mod_slot].valid = false;
                    }
                }
            }
            self.modulation
                .on_target_base_changed(index, parameter, value);
            self.param_offsets.on_base_changed(index, parameter, value)
        } else {
            None
        };
        if let Kernel::MidiTranspose(effect) = &mut self.nodes[index].kernel {
            if parameter != 0 || !value.is_finite() {
                return false;
            }
            let mut out = [EventKind::AllNotesOff; MAX_OUTPUT_EVENTS];
            let count = effect.set_semitones(value, &mut out);
            self.route_note_remap(index, &out[..count]);
            true
        } else if let Kernel::MidiNoteFilter(effect) = &mut self.nodes[index].kernel {
            let mut out = [EventKind::AllNotesOff; MAX_OUTPUT_EVENTS];
            let Some(count) = effect.set_parameter(parameter, value, &mut out) else {
                return false;
            };
            self.route_note_remap(index, &out[..count]);
            true
        } else if let Kernel::MidiScaleQuantizer(effect) = &mut self.nodes[index].kernel {
            let mut out = [EventKind::AllNotesOff; MAX_OUTPUT_EVENTS];
            let Some(count) = effect.set_parameter(parameter, value, &mut out) else {
                return false;
            };
            self.route_note_remap(index, &out[..count]);
            true
        } else if let Kernel::MidiVelocityMapper(effect) = &mut self.nodes[index].kernel {
            let mut out = [EventKind::AllNotesOff; MAX_OUTPUT_EVENTS];
            let Some(count) = effect.set_parameter(parameter, value, &mut out) else {
                return false;
            };
            self.route_note_remap(index, &out[..count]);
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
            let mut out = [EventKind::AllNotesOff; crate::midi_arpeggiator::ARP_MAX_OUTPUT_EVENTS];
            let Some(count) = effect.set_parameter(parameter, value, self.frame_clock, &mut out)
            else {
                return false;
            };
            self.record_midi_effect(index, None, &out[..count], 0);
            self.route_midi_outputs(index, &out[..count], 0);
            true
        } else if let Some(offset) = active_offset {
            let effective = clamp_for_kernel(&self.nodes[index].kernel, parameter, value + offset);
            self.nodes[index].kernel.set_parameter(parameter, effective)
        } else {
            self.nodes[index].kernel.set_parameter(parameter, value)
        }
    }

    /// The off/on sequence is the existing remap contract. New attacks
    /// reset downstream voice state, so reinstate each scoped gesture on
    /// the mapped output before the next audio sample.
    pub(super) fn route_note_remap(&mut self, index: usize, events: &[EventKind]) {
        self.record_midi_effect(index, None, events, 0);
        self.route_midi_outputs(index, events, 0);
        for &event in events {
            if !matches!(event, EventKind::NoteOnId { .. }) {
                continue;
            }
            let router = match &self.nodes[index].kernel {
                Kernel::MidiTranspose(node) => &node.router,
                Kernel::MidiScaleQuantizer(node) => &node.router,
                Kernel::MidiNoteFilter(node) => &node.router,
                Kernel::MidiVelocityMapper(node) => &node.router,
                _ => return,
            };
            let mut saved =
                [EventKind::AllNotesOff; crate::midi_note_router::EXPRESSION_DIMENSIONS];
            let count = router.restore_expression(event, &mut saved);
            if count != 0 {
                self.record_midi_effect(index, None, &saved[..count], 0);
                self.route_midi_outputs(index, &saved[..count], 0);
            }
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
        if !self.midi_stack.is_empty() {
            self.demand_dirty.store(true, Ordering::Relaxed);
        }
        while let Some((index, input_port, event)) = self.midi_stack.pop() {
            if let Kernel::MidiArpeggiator(effect) = &mut self.nodes[index].kernel {
                let mut arp_out =
                    [EventKind::AllNotesOff; crate::midi_arpeggiator::ARP_MAX_OUTPUT_EVENTS];
                let now = self.frame_clock.saturating_add(offset as u64);
                let count = effect.handle(event, now, &mut arp_out);
                if count > 0 {
                    self.record_midi_effect(index, None, &arp_out[..count], offset);
                    self.push_midi_children(index, 0, &arp_out[..count]);
                }
                continue;
            }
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
        self.demand_dirty.store(true, Ordering::Relaxed);
        if let Kernel::MidiArpeggiator(effect) = &mut self.nodes[index].kernel {
            let mut arp_out =
                [EventKind::AllNotesOff; crate::midi_arpeggiator::ARP_MAX_OUTPUT_EVENTS];
            let now = self.frame_clock.saturating_add(offset as u64);
            let count = effect.handle(event, now, &mut arp_out);
            if count > 0 {
                self.record_midi_effect(index, None, &arp_out[..count], offset);
                self.route_midi_outputs(index, &arp_out[..count], offset);
            }
            return;
        }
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
        self.demand_dirty.store(true, Ordering::Relaxed);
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

    /// Deliver a typed resource to a custom/pack node (or graph-level `NodeId(0)`
    /// `resource::MORPH_BANK`) between process calls.
    pub fn load_node_resource(
        &mut self,
        node: NodeId,
        slot: u32,
        kind: u32,
        meta: &[f32],
        data: &[f32],
    ) -> bool {
        if node == 0
            && (slot as usize) < MAX_MORPH_BANKS
            && kind == manifold_node::resource::MORPH_BANK
        {
            return self.install_morph_resource_at(slot as usize, meta, data);
        }
        let Some(index) = self.find_node(node) else {
            return false;
        };
        self.demand_dirty.store(true, Ordering::Relaxed);
        match &mut self.nodes[index].kernel {
            Kernel::Custom { node, .. } => node.receive_resource(slot, kind, meta, data),
            _ => false,
        }
    }

    /// Apply a strictly real-time-safe command on the audio thread (zero heap
    /// allocations and zero heap deallocations).
    ///
    /// Rejects allocating/freeing control-plane graph commands (`TRANSFER_STEREO_PCM_SLICE`
    /// and `MORPH_CLEAR`), which must run off-audio or through an off-thread retirement slot.
    pub fn apply_node_command_rt(&mut self, node: NodeId, opcode: u32, args: &[f32]) -> bool {
        if node == 0
            && (opcode == manifold_node::graph_cmd::TRANSFER_STEREO_PCM_SLICE
                || opcode == manifold_node::graph_cmd::MORPH_CLEAR)
        {
            return false;
        }
        self.apply_node_command(node, opcode, args)
    }

    /// Apply a node-defined command to a custom/pack node (or graph-level command
    /// when `node == 0`) between process calls (offline / control-plane boundary).
    pub fn apply_node_command(&mut self, node: NodeId, opcode: u32, args: &[f32]) -> bool {
        if node == 0 {
            if opcode == manifold_node::graph_cmd::TRANSFER_STEREO_PCM_SLICE {
                return self.transfer_stereo_pcm_slice(args);
            }
            if (manifold_node::graph_cmd::MORPH_BIND_AXES..=manifold_node::graph_cmd::MORPH_CLEAR)
                .contains(&opcode)
            {
                self.demand_dirty.store(true, Ordering::Relaxed);
                return self.apply_morph_command(opcode, args);
            }
            return match self
                .modulation
                .apply_graph_command(opcode, args, &mut self.nodes)
            {
                ModCommandOutcome::Rejected => false,
                ModCommandOutcome::DepthOnly => true,
                ModCommandOutcome::TopologyChanged => {
                    self.param_offsets
                        .reapply_direct(&mut self.nodes, &self.modulation);
                    self.demand_dirty.store(true, Ordering::Relaxed);
                    true
                }
            };
        }
        self.demand_dirty.store(true, Ordering::Relaxed);
        let Some(index) = self.find_node(node) else {
            return false;
        };
        match &mut self.nodes[index].kernel {
            Kernel::Custom { node, .. } => node.apply_command(opcode, args),
            _ => false,
        }
    }

    /// Transfer a stereo PCM slice directly from `src` to `dst` in Rust memory
    /// (zero JS/MessagePort copy). `args = [src_node, dst_node, frames_ago, length_frames, auto_slice_count?, sensitivity?]`.
    fn transfer_stereo_pcm_slice(&mut self, args: &[f32]) -> bool {
        if args.len() < 4 || !args.iter().all(|v| v.is_finite()) {
            return false;
        }
        if args[0] < 1.0 || args[1] < 1.0 || args[2] < 0.0 || args[3] < 0.0 {
            return false;
        }
        let src_id = args[0].round() as NodeId;
        let dst_id = args[1].round() as NodeId;
        let frames_ago = args[2].round() as usize;
        let req_length = args[3].round() as usize;
        let auto_slice_count = args.get(4).copied().unwrap_or(0.0).round().max(0.0);
        let sensitivity = args.get(5).copied().unwrap_or(0.65).clamp(0.0, 1.0);

        let Some(src_idx) = self.find_node(src_id) else {
            return false;
        };
        let Some(dst_idx) = self.find_node(dst_id) else {
            return false;
        };
        if src_idx == dst_idx {
            return false;
        }

        // Prefer slot 0 (committed/stopped capture), falling back to slot 2 (live rolling ring
        // on always-recording retrospective-capture / active loop-capture).
        let (export_slot, total_floats) = match &self.nodes[src_idx].kernel {
            Kernel::Custom { node, .. } => {
                if let Some((_, len)) = node.export_resource(
                    0,
                    manifold_node::resource::STEREO_PCM,
                    0,
                    &mut [],
                    &mut [],
                ) {
                    (0u32, len)
                } else if let Some((_, len)) = node.export_resource(
                    2,
                    manifold_node::resource::STEREO_PCM,
                    0,
                    &mut [],
                    &mut [],
                ) {
                    (2u32, len)
                } else {
                    return false;
                }
            }
            _ => return false,
        };
        let total_frames = total_floats / 2;
        if total_frames == 0 {
            return false;
        }
        let end_frame = total_frames.saturating_sub(frames_ago);
        if end_frame == 0 {
            return false;
        }
        let take_frames = if req_length == 0 {
            end_frame
        } else {
            req_length.min(end_frame)
        };
        let start_frame = end_frame - take_frames;

        let mut pcm = vec![0.0_f32; take_frames * 2];
        let mut meta = [0.0_f32; 4];
        let copied_floats = match &self.nodes[src_idx].kernel {
            Kernel::Custom { node, .. } => node
                .export_resource(
                    export_slot,
                    manifold_node::resource::STEREO_PCM,
                    start_frame as u32,
                    &mut meta,
                    &mut pcm,
                )
                .map(|(_, data_len)| data_len)
                .unwrap_or(0),
            _ => 0,
        };
        if copied_floats < 2 || !copied_floats.is_multiple_of(2) {
            return false;
        }
        pcm.truncate(copied_floats);

        let rate_meta = [self.sample_rate];
        let loaded = match &mut self.nodes[dst_idx].kernel {
            Kernel::Custom { node, .. } => {
                // Prefer slot 1 (atomic live replacement on sample-slicer/sample-region),
                // falling back to slot 0 (initial/general STEREO_PCM load).
                let ok =
                    node.receive_resource(1, manifold_node::resource::STEREO_PCM, &rate_meta, &pcm)
                        || node.receive_resource(
                            0,
                            manifold_node::resource::STEREO_PCM,
                            &rate_meta,
                            &pcm,
                        );
                if ok && auto_slice_count >= 1.0 {
                    // CMD_SLICER_AUTO_SLICE (opcode 12) on manifold/sample-slicer.
                    let _ = node.apply_command(12, &[auto_slice_count, sensitivity]);
                }
                ok
            }
            _ => false,
        };
        if loaded {
            self.demand_dirty.store(true, Ordering::Relaxed);
        }
        loaded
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
    /// output slices are empty) from a custom/pack node (or graph-level `node == 0`
    /// modulation telemetry) between process calls.
    pub fn export_node_resource(
        &self,
        node: NodeId,
        slot: u32,
        kind: u32,
        offset: u32,
        meta_out: &mut [f32],
        data_out: &mut [f32],
    ) -> Option<(usize, usize)> {
        if node == 0 && slot == 0 && kind == manifold_node::resource::MOD_TELEMETRY {
            return self.modulation.export_telemetry(offset, meta_out, data_out);
        }
        if node == 0
            && (slot as usize) < MAX_MORPH_BANKS
            && kind == manifold_node::resource::MORPH_TELEMETRY
        {
            if offset != 0 {
                return None;
            }
            let entry = &self.morph_banks[slot as usize];
            let active = entry.binding.is_some_and(|bind| bind.active);
            if let Some(bank) = &entry.bank {
                return Some(bank.export_telemetry(active, meta_out, data_out));
            }
            if meta_out.is_empty() && data_out.is_empty() {
                return Some((
                    crate::morph::MORPH_TELEMETRY_META_LEN,
                    crate::morph::MORPH_TELEMETRY_DATA_LEN,
                ));
            }
            let m_len = meta_out.len().min(crate::morph::MORPH_TELEMETRY_META_LEN);
            meta_out[..m_len].fill(0.0);
            let d_len = data_out.len().min(crate::morph::MORPH_TELEMETRY_DATA_LEN);
            data_out[..d_len].fill(0.0);
            return Some((m_len, d_len));
        }
        let index = self.find_node(node)?;
        match &self.nodes[index].kernel {
            Kernel::VoiceAllocator(_)
                if slot == 0 && kind == manifold_node::resource::VOICE_TELEMETRY =>
            {
                self.modulation.export_voice_telemetry(
                    index,
                    &self.nodes,
                    offset,
                    meta_out,
                    data_out,
                )
            }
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
        self.step_bound_morph(frames);
        if self.transport.valid {
            let now = self.frame_clock;
            for node in &mut self.nodes {
                if node.active
                    && let Kernel::MidiArpeggiator(arp) = &mut node.kernel
                {
                    arp.apply_host_transport_at(self.transport, now);
                }
            }
        }
        let [left_in, right_in] = input;
        let [left_out, right_out] = output;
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
                    [&left_in[position..at], &right_in[position..at]],
                    sidechain.map(|[left, right]| [&left[position..at], &right[position..at]]),
                    Some([&mut left_out[position..at], &mut right_out[position..at]]),
                    None,
                    None,
                    0,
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

    /// Render a block across `pool` workers using the plan's static
    /// [`ParallelDag`]. Falls back to the sequential span path when the pool
    /// has no workers, the DAG is narrow, or a custom MIDI output is routed.
    pub fn process_parallel(
        &mut self,
        pool: &AudioWorkerPool,
        input: [&[f32]; 2],
        output: [&mut [f32]; 2],
        frames: usize,
    ) {
        let _ = self.process_parallel_with_events_sidechain(pool, input, None, output, &[], frames);
    }

    pub fn process_parallel_with_sidechain(
        &mut self,
        pool: &AudioWorkerPool,
        input: [&[f32]; 2],
        sidechain: [&[f32]; 2],
        output: [&mut [f32]; 2],
        frames: usize,
    ) {
        let _ = self.process_parallel_with_events_sidechain(
            pool,
            input,
            Some(sidechain),
            output,
            &[],
            frames,
        );
    }

    pub fn process_parallel_with_events(
        &mut self,
        pool: &AudioWorkerPool,
        input: [&[f32]; 2],
        output: [&mut [f32]; 2],
        events: &[TimedEvent],
        frames: usize,
    ) -> Result<(), EventError> {
        self.process_parallel_with_events_sidechain(pool, input, None, output, events, frames)
    }

    fn process_parallel_with_events_sidechain(
        &mut self,
        pool: &AudioWorkerPool,
        input: [&[f32]; 2],
        sidechain: Option<[&[f32]; 2]>,
        output: [&mut [f32]; 2],
        events: &[TimedEvent],
        frames: usize,
    ) -> Result<(), EventError> {
        let _denormals = crate::denormals::NoDenormals::enter();
        assert!(frames <= self.max_frames);
        assert!(input[0].len() >= frames && input[1].len() >= frames);
        assert!(output[0].len() >= frames && output[1].len() >= frames);
        if let Some([left, right]) = sidechain {
            assert!(left.len() >= frames && right.len() >= frames);
        }
        self.validate_events(events, frames)?;
        self.midi_output_events.clear();
        self.step_bound_morph(frames);
        if self.transport.valid {
            let now = self.frame_clock;
            for node in &mut self.nodes {
                if node.active
                    && let Kernel::MidiArpeggiator(arp) = &mut node.kernel
                {
                    arp.apply_host_transport_at(self.transport, now);
                }
            }
        }
        let [left_in, right_in] = input;
        let [left_out, right_out] = output;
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
                    [&left_in[position..at], &right_in[position..at]],
                    sidechain.map(|[left, right]| [&left[position..at], &right[position..at]]),
                    Some([&mut left_out[position..at], &mut right_out[position..at]]),
                    None,
                    None,
                    0,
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

    pub fn parallel_dag_max_width(&self) -> usize {
        self.parallel_dag.max_width
    }

    /// Whether a span of `frames` should be dispatched to the worker pool.
    /// Tiny sub-blocks (`frames < 64`) on narrow primitive-only graphs run inline to
    /// avoid thread-wakeup and barrier overhead, while wide or custom-DSP graphs
    /// (including modulated synths split into `CONTROL_SUB_BLOCK = 32` spans) still
    /// dispatch across worker threads.
    pub fn should_dispatch_parallel(&self, worker_count: usize, frames: usize) -> bool {
        worker_count > 0
            && self.parallel_dag.max_width > 1
            && !self.parallel_dag.has_custom_midi_outputs
            && (frames >= 64
                || (frames >= CONTROL_SUB_BLOCK && self.parallel_dag.has_heavy_parallel_work))
    }

    pub(super) fn next_arpeggiator_deadline(&self) -> Option<u64> {
        let mut earliest: Option<u64> = None;
        for &index in &self.autonomous_midi_producers {
            if !self.nodes[index].active {
                continue;
            }
            if let Kernel::MidiArpeggiator(arp) = &self.nodes[index].kernel
                && let Some(deadline) = arp.next_deadline()
            {
                earliest = Some(earliest.map_or(deadline, |cur| cur.min(deadline)));
            }
        }
        earliest
    }

    pub(super) fn fire_due_arpeggiators(&mut self, offset: usize) {
        let now = self.frame_clock.saturating_add(offset as u64);
        for slot in 0..self.autonomous_midi_producers.len() {
            let index = self.autonomous_midi_producers[slot];
            if !self.nodes[index].active {
                continue;
            }
            let due = matches!(
                &self.nodes[index].kernel,
                Kernel::MidiArpeggiator(arp)
                    if arp.next_deadline().is_some_and(|deadline| deadline <= now)
            );
            if !due {
                continue;
            }
            let mut out = [EventKind::AllNotesOff; crate::midi_arpeggiator::ARP_MAX_OUTPUT_EVENTS];
            let count = match &mut self.nodes[index].kernel {
                Kernel::MidiArpeggiator(arp) => arp.fire_due(now, &mut out),
                _ => 0,
            };
            if count > 0 {
                self.record_midi_effect(index, None, &out[..count], offset);
                self.route_midi_outputs(index, &out[..count], offset);
            }
        }
    }

    /// Universal opt-in zero-CPU demand-liveness backward pass (zero allocation).
    #[inline]
    fn is_param_modulated(&self, index: usize, param_id: u32) -> bool {
        let node_ref = &self.nodes[index];
        self.modulation.is_param_modulated(index, param_id)
            || self.param_offsets.has_offset(index, param_id)
            || node_ref
                .modulated
                .iter()
                .any(|&slot| node_ref.parameter_ports[slot].0 == param_id)
    }

    /// Resolve a statically constant control output (`Constant`, unmodulated
    /// `ControlValue`, or `CvMath` over constant inputs) up to `depth` hops.
    /// Zero allocations, zero locks.
    fn const_control_value(&self, src: usize, out_port: u8, depth: u8) -> Option<f32> {
        if depth == 0 || src >= self.nodes.len() || out_port != 0 {
            return None;
        }
        let node = &self.nodes[src];
        if !node.active {
            return Some(0.0);
        }
        match &node.kernel {
            Kernel::Constant { value } => {
                if self.is_param_modulated(src, 0) {
                    None
                } else {
                    Some(if value.is_finite() { *value } else { 0.0 })
                }
            }
            Kernel::ControlValue { value } => {
                if self.modulation.is_param_modulated(src, 0) {
                    return None;
                }
                for &slot in &node.modulated {
                    if node.parameter_ports[slot].0 == 0 {
                        let (up_src, up_port) = node.sources[node.signal_inputs + slot]?;
                        let up_port = u8::try_from(up_port).ok()?;
                        return self.const_control_value(up_src, up_port, depth - 1);
                    }
                }
                Some(if value.is_finite() { *value } else { 0.0 })
            }
            Kernel::CvMath(math) => {
                if self.is_param_modulated(src, 0) || self.is_param_modulated(src, 1) {
                    return None;
                }
                let op = math.target_parameter(0).unwrap_or(0.0).round() as u32;
                let constant = math.target_parameter(1).unwrap_or(0.0);
                let a_val = match node.sources.first().copied().flatten() {
                    None => Some(0.0),
                    Some((s, p)) => u8::try_from(p)
                        .ok()
                        .and_then(|p| self.const_control_value(s, p, depth - 1)),
                };
                let b_val = match node.sources.get(1).copied().flatten() {
                    None => Some(0.0),
                    Some((s, p)) => u8::try_from(p)
                        .ok()
                        .and_then(|p| self.const_control_value(s, p, depth - 1)),
                };
                if op == 2 {
                    if a_val.is_some_and(|a| a.abs() <= 1e-7) {
                        return Some(0.0);
                    }
                    if b_val.is_some_and(|b| (b + constant).abs() <= 1e-7) {
                        return Some(0.0);
                    }
                }
                let a = a_val?;
                let b = b_val? + constant;
                let out = match op {
                    0 => a + b,
                    1 => a - b,
                    2 => a * b,
                    3 => {
                        if b.abs() > 1e-9 {
                            a / b
                        } else {
                            0.0
                        }
                    }
                    4 => a.min(b),
                    5 => a.max(b),
                    6 => 0.5 * (a + b),
                    _ => {
                        if b.abs() > 1e-9 {
                            a.rem_euclid(b.abs())
                        } else {
                            0.0
                        }
                    }
                };
                Some(if out.is_finite() { out } else { 0.0 })
            }
            Kernel::CvSelect(_) => {
                let chosen = self.resolve_static_cv_select(src, depth)?;
                match node.sources.get(chosen).copied().flatten() {
                    None => Some(0.0),
                    Some((s, p)) => u8::try_from(p)
                        .ok()
                        .and_then(|p8| self.const_control_value(s, p8, depth - 1)),
                }
            }
            _ => None,
        }
    }

    /// Resolve the statically selected input index (`0..SELECT_INPUTS`) of a
    /// `Kernel::CvSelect` node when both its `index` parameter (param 0) and
    /// its `"select"` CV wire (port `SELECT_INPUTS`) are statically constant.
    fn resolve_static_cv_select(&self, index: usize, depth: u8) -> Option<usize> {
        if depth == 0 || index >= self.nodes.len() {
            return None;
        }
        let node = &self.nodes[index];
        let Kernel::CvSelect(select_node) = &node.kernel else {
            return None;
        };
        let base_idx = self.resolve_static_param_depth(
            index,
            0,
            select_node.target_parameter(0).unwrap_or(0.0),
            depth - 1,
        )?;
        let select_cv = match node.sources.get(SELECT_INPUTS).copied().flatten() {
            None => 0.0,
            Some((s, p)) => {
                if let Some(v) = u8::try_from(p)
                    .ok()
                    .and_then(|p8| self.const_control_value(s, p8, depth - 1))
                {
                    v
                } else if self.control_source_provably_silent(s, p, depth - 1) {
                    0.0
                } else {
                    return None;
                }
            }
        };
        let requested = select_cv.round() + base_idx.round();
        Some(requested.clamp(0.0, (SELECT_INPUTS - 1) as f32) as usize)
    }

    /// Resolve the effective static scalar value of `(index, param_id)` when it
    /// is not targeted by `ModulationTable` and any connected CV wire resolves
    /// to a constant control value. Returns `None` when dynamically modulated.
    #[inline]
    fn resolve_static_param(&self, index: usize, param_id: u32, fallback: f32) -> Option<f32> {
        self.resolve_static_param_depth(index, param_id, fallback, 4)
    }

    #[inline]
    fn resolve_static_param_depth(
        &self,
        index: usize,
        param_id: u32,
        fallback: f32,
        depth: u8,
    ) -> Option<f32> {
        if self.modulation.is_param_modulated(index, param_id) {
            return None;
        }
        let node_ref = &self.nodes[index];
        for &slot in &node_ref.modulated {
            if node_ref.parameter_ports[slot].0 == param_id {
                let (src, out_port) = node_ref.sources[node_ref.signal_inputs + slot]?;
                if depth == 0 {
                    return None;
                }
                let out_port_u8 = u8::try_from(out_port).ok()?;
                if let Some(val) = self.const_control_value(src, out_port_u8, depth) {
                    return Some(val);
                }
                if self.control_source_provably_silent(src, out_port, depth) {
                    return Some(0.0);
                }
                return None;
            }
        }
        Some(fallback)
    }

    /// Returns true when control output `(index, out_port)` is statically `0.0`
    /// and can only become non-zero via a host edit (`set_parameter` / route /
    /// activation) that marks `demand_dirty`. Unlike `control_source_provably_silent`,
    /// this NEVER treats dynamically woken nodes (`AdsrEnvelope`, `VoiceAllocator`,
    /// or `Slew` fed by them) as zero, so control-domain pruning (`CvMath(Multiply)`)
    /// never starves in-graph MIDI/trigger sources such as `midi-clip`.
    fn control_source_statically_zero(&self, index: usize, out_port: usize, depth: u8) -> bool {
        if depth == 0 || index >= self.nodes.len() {
            return false;
        }
        let node = &self.nodes[index];
        if !node.active {
            return true;
        }
        if let Ok(out_port_u8) = u8::try_from(out_port)
            && self
                .const_control_value(index, out_port_u8, depth)
                .is_some_and(|v| v.abs() <= 1e-7)
        {
            return true;
        }
        match &node.kernel {
            Kernel::Constant { value } => value.abs() <= 1e-7,
            Kernel::ControlValue { value } => {
                !self.is_param_modulated(index, 0) && value.abs() <= 1e-7
            }
            Kernel::Slew(slew) => {
                slew.is_silent()
                    && node
                        .sources
                        .first()
                        .copied()
                        .flatten()
                        .is_none_or(|(s, p)| self.control_source_statically_zero(s, p, depth - 1))
            }
            Kernel::AttenuverterBias(ab) => {
                let bias_zero = !self.is_param_modulated(index, 1)
                    && ab.target_parameter(1).is_some_and(|b| b.abs() <= 1e-7);
                let amount_zero = !self.is_param_modulated(index, 0)
                    && ab.target_parameter(0).is_some_and(|a| a.abs() <= 1e-7);
                bias_zero
                    && (amount_zero
                        || node
                            .sources
                            .first()
                            .copied()
                            .flatten()
                            .is_none_or(|(s, p)| {
                                self.control_source_statically_zero(s, p, depth - 1)
                            }))
            }
            Kernel::FixedGain { gain } => {
                gain.abs() <= 1e-7
                    || node
                        .sources
                        .first()
                        .copied()
                        .flatten()
                        .is_none_or(|(s, p)| self.control_source_statically_zero(s, p, depth - 1))
            }
            Kernel::Gain {
                target,
                current,
                target_r,
                current_r,
                muted,
                ..
            } => {
                *muted
                    || (!self.is_param_modulated(index, 0)
                        && target.abs() <= 1e-7
                        && current.abs() <= 1e-7
                        && target_r.abs() <= 1e-7
                        && current_r.abs() <= 1e-7)
                    || node
                        .sources
                        .first()
                        .copied()
                        .flatten()
                        .is_none_or(|(s, p)| self.control_source_statically_zero(s, p, depth - 1))
            }
            Kernel::CvMath(math) => {
                let op = math.target_parameter(0).unwrap_or(0.0);
                let constant = math.target_parameter(1).unwrap_or(0.0);
                if (op - 2.0).abs() > 1e-6 || self.is_param_modulated(index, 0) {
                    return false;
                }
                let a_zero = match node.sources.first().copied().flatten() {
                    None => true,
                    Some((s, p)) => self.control_source_statically_zero(s, p, depth - 1),
                };
                if a_zero {
                    return true;
                }
                if constant.abs() <= 1e-7 && !self.is_param_modulated(index, 1) {
                    return match node.sources.get(1).copied().flatten() {
                        None => true,
                        Some((s, p)) => self.control_source_statically_zero(s, p, depth - 1),
                    };
                }
                false
            }
            _ => false,
        }
    }

    /// Returns true when control output `(index, out_port)` is provably `0.0`
    /// for the entire upcoming audio span (zero locks, zero allocs, bounded depth).
    fn control_source_provably_silent(&self, index: usize, out_port: usize, depth: u8) -> bool {
        if depth == 0 || index >= self.nodes.len() {
            return false;
        }
        let node = &self.nodes[index];
        if !node.active {
            return true;
        }
        if let Some((alloc_idx, voice_idx)) = node.voice_owner
            && let Kernel::VoiceAllocator(alloc) = &self.nodes[alloc_idx].kernel
        {
            let has_level = self.nodes[alloc_idx]
                .sources
                .get(1 + voice_idx)
                .is_some_and(Option::is_some);
            if alloc.is_voice_sleeping(voice_idx, has_level, node.voice_sleep_post_release) {
                return true;
            }
        }
        match &node.kernel {
            Kernel::Constant { value } => value.abs() <= 1e-7,
            Kernel::ControlValue { value } => {
                !self.is_param_modulated(index, 0) && value.abs() <= 1e-7
            }
            Kernel::VoiceAllocator(alloc) => {
                let voices = alloc.voices();
                let Some(voice_idx) =
                    crate::voice_allocator::VoiceAllocator::voice_for_output_port(voices, out_port)
                else {
                    return false;
                };
                let Some(lane) = alloc.lane(voice_idx) else {
                    return false;
                };
                if out_port < voices * 4 && (out_port & 3) == 0 {
                    !lane.gate
                } else {
                    !lane.active && !lane.gate && lane.stamp == 0
                }
            }
            Kernel::AdsrEnvelope(env) => {
                if !env.is_idle() || self.modulation.is_param_modulated(index, 4) {
                    return false;
                }
                for &slot in &node.modulated {
                    if node.parameter_ports[slot].0 == 4
                        && let Some((gate_src, gate_out_port)) =
                            node.sources[node.signal_inputs + slot]
                        && !self.control_source_provably_silent(gate_src, gate_out_port, depth - 1)
                    {
                        return false;
                    }
                }
                true
            }
            Kernel::CvMath(math) => {
                let op = math.target_parameter(0).unwrap_or(0.0);
                let constant = math.target_parameter(1).unwrap_or(0.0);
                if (op - 2.0).abs() > 1e-6 || self.is_param_modulated(index, 0) {
                    return false;
                }
                let a_silent = match node.sources.first().copied().flatten() {
                    None => true,
                    Some((s, p)) => self.control_source_provably_silent(s, p, depth - 1),
                };
                if a_silent {
                    return true;
                }
                if constant.abs() <= 1e-7 && !self.is_param_modulated(index, 1) {
                    return match node.sources.get(1).copied().flatten() {
                        None => true,
                        Some((s, p)) => self.control_source_provably_silent(s, p, depth - 1),
                    };
                }
                false
            }
            Kernel::CvSelect(_) => {
                if let Some(chosen) = self.resolve_static_cv_select(index, depth) {
                    match node.sources.get(chosen).copied().flatten() {
                        None => true,
                        Some((s, p)) => self.control_source_provably_silent(s, p, depth - 1),
                    }
                } else {
                    false
                }
            }
            Kernel::Slew(slew) => {
                slew.is_silent()
                    && node
                        .sources
                        .first()
                        .copied()
                        .flatten()
                        .is_none_or(|(s, p)| self.control_source_provably_silent(s, p, depth - 1))
            }
            Kernel::AttenuverterBias(ab) => {
                let bias_zero = !self.is_param_modulated(index, 1)
                    && ab.target_parameter(1).is_some_and(|b| b.abs() <= 1e-7);
                let amount_zero = !self.is_param_modulated(index, 0)
                    && ab.target_parameter(0).is_some_and(|a| a.abs() <= 1e-7);
                bias_zero
                    && (amount_zero
                        || node
                            .sources
                            .first()
                            .copied()
                            .flatten()
                            .is_none_or(|(s, p)| {
                                self.control_source_provably_silent(s, p, depth - 1)
                            }))
            }
            Kernel::FixedGain { gain } => {
                gain.abs() <= 1e-7
                    || node
                        .sources
                        .first()
                        .copied()
                        .flatten()
                        .is_none_or(|(s, p)| self.control_source_provably_silent(s, p, depth - 1))
            }
            Kernel::Gain {
                target,
                current,
                target_r,
                current_r,
                muted,
                ..
            } => {
                *muted
                    || (!self.is_param_modulated(index, 0)
                        && target.abs() <= 1e-7
                        && current.abs() <= 1e-7
                        && target_r.abs() <= 1e-7
                        && current_r.abs() <= 1e-7)
                    || node
                        .sources
                        .first()
                        .copied()
                        .flatten()
                        .is_none_or(|(s, p)| self.control_source_provably_silent(s, p, depth - 1))
            }
            Kernel::ModulatedGain {
                current, target, ..
            } => {
                let base_zero = !self.is_param_modulated(index, 0)
                    && current[0].abs() <= 1e-7
                    && target[0].abs() <= 1e-7;
                let depth_zero = !self.is_param_modulated(index, 1)
                    && current[1].abs() <= 1e-7
                    && target[1].abs() <= 1e-7;
                let cv_zero = node
                    .sources
                    .get(1)
                    .copied()
                    .flatten()
                    .is_none_or(|(s, p)| self.control_source_provably_silent(s, p, depth - 1));
                let in_zero = node
                    .sources
                    .first()
                    .copied()
                    .flatten()
                    .is_none_or(|(s, p)| self.control_source_provably_silent(s, p, depth - 1));
                (base_zero && (depth_zero || cv_zero)) || in_zero
            }
            _ => false,
        }
    }

    pub(super) fn seed_initial_static_control_currents(&mut self) {
        let count = self.nodes.len();
        for index in 0..count {
            let static_mix = match &self.nodes[index].kernel {
                Kernel::LinearBlend { mix, .. } => self.resolve_static_param(index, 0, *mix),
                _ => None,
            };
            if let Some(v) = static_mix
                && let Kernel::LinearBlend { mix, current, .. } = &mut self.nodes[index].kernel
            {
                let clamped = v.clamp(0.0, 1.0);
                *mix = clamped;
                *current = clamped;
            }
        }
    }

    fn input_port_demanded(&self, index: usize, port: usize) -> bool {
        let node_ref = &self.nodes[index];
        // Control-domain demand gating (`PC-058d`):
        // - `CvSelect` with a statically known selection only demands that input
        //   (plus its `select` CV port and parameter ports).
        // - `CvMath(Multiply)` with a provably zero operand drops unneeded upstream
        //   sidechains/shapers while keeping `b` alive if `constant != 0` so
        //   `b + constant == 0` still holds when `a` is shared with another branch.
        if port < node_ref.signal_inputs {
            match &node_ref.kernel {
                Kernel::CvSelect(_) => {
                    if port < SELECT_INPUTS
                        && let Some(chosen) = self.resolve_static_cv_select(index, 4)
                    {
                        return port == chosen;
                    }
                    return true;
                }
                Kernel::CvMath(math) => {
                    let op_opt = self.resolve_static_param(
                        index,
                        0,
                        math.target_parameter(0).unwrap_or(0.0),
                    );
                    if let Some(op) = op_opt
                        && (op.round() as u32) == 2
                    {
                        // Only prune a Multiply operand when an operand is *statically*
                        // zero (`Constant(0)`, `ControlValue(0)`, `Slew(ControlValue(0))`),
                        // never on dynamically silent `AdsrEnvelope`/`VoiceAllocator` lanes
                        // that must stay demanded so in-graph MIDI (`midi-clip`) wakes them.
                        let a_zero = match node_ref.sources.first().copied().flatten() {
                            None => true,
                            Some((s, p)) => self.control_source_statically_zero(s, p, 4),
                        };
                        if a_zero {
                            return false;
                        }
                        if let Some(c) = self.resolve_static_param(
                            index,
                            1,
                            math.target_parameter(1).unwrap_or(0.0),
                        ) {
                            let b_total_zero = match node_ref.sources.get(1).copied().flatten() {
                                None => c.abs() <= 1e-7,
                                Some((s, p)) => {
                                    if let Some(bv) = u8::try_from(p)
                                        .ok()
                                        .and_then(|p8| self.const_control_value(s, p8, 4))
                                    {
                                        (bv + c).abs() <= 1e-7
                                    } else {
                                        c.abs() <= 1e-7
                                            && self.control_source_statically_zero(s, p, 4)
                                    }
                                }
                            };
                            if b_total_zero {
                                return port == 1 && c.abs() > 1e-7;
                            }
                        }
                    }
                    return true;
                }
                _ => {}
            }
        }
        let is_audio_sig = port < node_ref.signal_inputs
            && matches!(
                node_ref.input_signals.get(port),
                Some(SignalKind::Audio | SignalKind::Ambisonics)
            );
        if !is_audio_sig {
            return true;
        }
        match &node_ref.kernel {
            Kernel::LinearBlend { mix, current, .. } => {
                if let Some(m) = self.resolve_static_param(index, 0, *mix) {
                    let m = m.clamp(0.0, 1.0);
                    let cur = current.clamp(0.0, 1.0);
                    match port {
                        0 => m < 1.0 - 1e-6 || cur < 1.0 - 1e-6,
                        1 => m > 1e-6 || cur > 1e-6,
                        _ => true,
                    }
                } else {
                    true
                }
            }
            Kernel::AudioSwitch(sw) => {
                let select_cv = node_ref.sources.get(2).is_some_and(Option::is_some);
                if select_cv || self.is_param_modulated(index, 0) {
                    true
                } else {
                    let m = sw.mix();
                    let tgt = sw.target_parameter(0).unwrap_or(0.0);
                    match port {
                        0 => m < 1.0 - 1e-4 || tgt < 0.5,
                        1 => m > 1e-4 || tgt >= 0.5,
                        _ => true,
                    }
                }
            }
            Kernel::Crossfader(st) => {
                if self.is_param_modulated(index, 0) || self.is_param_modulated(index, 2) {
                    true
                } else {
                    let mix_zero = st.current[2] <= 1e-6 && st.target[2] <= 1e-6;
                    let mix_full = st.current[2] >= 1.0 - 1e-6 && st.target[2] >= 1.0 - 1e-6;
                    let full_a = st.current[0] <= -0.9999 && st.target[0] <= -0.9999;
                    let full_b = st.current[0] >= 0.9999 && st.target[0] >= 0.9999;
                    match port {
                        0 => !(mix_full && full_b),
                        1 => !(mix_zero || full_a),
                        _ => true,
                    }
                }
            }
            Kernel::Gain {
                target,
                current,
                target_r,
                current_r,
                muted,
                ..
            } => {
                let eff_muted =
                    match self.resolve_static_param(index, 1, if *muted { 1.0 } else { 0.0 }) {
                        Some(m) => m >= 0.5,
                        None => false,
                    };
                if eff_muted {
                    false
                } else if let Some(level) = self.resolve_static_param(index, 0, *target) {
                    let level = level.max(0.0);
                    let cv_wired = node_ref
                        .modulated
                        .iter()
                        .any(|&slot| node_ref.parameter_ports[slot].0 == 0);
                    let r_zero = cv_wired || target_r.abs() <= 1e-7;
                    !(level <= 1e-7 && current.abs() <= 1e-7 && r_zero && current_r.abs() <= 1e-7)
                } else {
                    true
                }
            }
            Kernel::FixedGain { gain } => gain.abs() > 1e-7,
            Kernel::Sum2 { gain_a, gain_b } => match port {
                0 => gain_a.abs() > 1e-7 || self.is_param_modulated(index, 0),
                1 => gain_b.abs() > 1e-7 || self.is_param_modulated(index, 1),
                _ => true,
            },
            Kernel::Mixer(st) => {
                let master_active = match self.resolve_static_param(index, 0, st.target_master) {
                    Some(m) => m.abs() > 1e-7 || st.master.abs() > 1e-7,
                    None => true,
                };
                if !master_active {
                    false
                } else if port < st.gains.len() {
                    if st.linked_enabled {
                        self.is_param_modulated(index, 65)
                            || self.is_param_modulated(index, 66)
                            || st.gains[port].abs() > 1e-7
                            || st.target_gains[port].abs() > 1e-7
                    } else if self.is_param_modulated(index, 66) {
                        true
                    } else if let Some(param_id) =
                        crate::parameter_catalog::mixer_input_parameter(port, false)
                    {
                        match self.resolve_static_param(index, param_id, st.target_gains[port]) {
                            Some(g) => g.abs() > 1e-7 || st.gains[port].abs() > 1e-7,
                            None => true,
                        }
                    } else {
                        true
                    }
                } else {
                    true
                }
            }
            Kernel::ModulatedGain {
                current, target, ..
            } => {
                if port != 0 {
                    return true;
                }
                if self.is_param_modulated(index, 0)
                    || current[0].abs() > 1e-7
                    || target[0].abs() > 1e-7
                {
                    return true;
                }
                if !self.is_param_modulated(index, 1)
                    && current[1].abs() <= 1e-7
                    && target[1].abs() <= 1e-7
                {
                    return false;
                }
                match node_ref.sources.get(1).copied().flatten() {
                    None => false,
                    Some((cv_src, cv_port)) => {
                        !self.control_source_provably_silent(cv_src, cv_port, 4)
                    }
                }
            }
            Kernel::AdsrEnvelope(_) => {
                if port != 0 {
                    true
                } else {
                    !self.control_source_provably_silent(index, 0, 4)
                }
            }
            Kernel::Custom { node, .. } => {
                if node.input_port_demanded(port) {
                    true
                } else {
                    let mut dynamic_or_stale = false;
                    for &slot in &node_ref.modulated {
                        let param_id = node_ref.parameter_ports[slot].0;
                        if !node.param_affects_demand(param_id) {
                            continue;
                        }
                        let cur = node.parameter_target(param_id).unwrap_or(0.0);
                        match self.resolve_static_param(index, param_id, cur) {
                            Some(resolved) if (resolved - cur).abs() <= 1e-6 => {}
                            _ => {
                                dynamic_or_stale = true;
                                break;
                            }
                        }
                    }
                    if !dynamic_or_stale {
                        for &(param_id, _) in &node_ref.parameter_ports {
                            if node.param_affects_demand(param_id)
                                && (self.modulation.is_param_modulated(index, param_id)
                                    || self.param_offsets.has_offset(index, param_id))
                            {
                                dynamic_or_stale = true;
                                break;
                            }
                        }
                    }
                    dynamic_or_stale
                }
            }
            _ => true,
        }
    }

    fn propagate_demand_reverse(&mut self) {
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
            let num_ports = self.nodes[index].sources.len();
            for port in 0..num_ports {
                let Some((src, _)) = self.nodes[index].sources[port] else {
                    continue;
                };
                if !self.nodes[src].active || self.demand_active[src] {
                    continue;
                }
                if self.input_port_demanded(index, port) {
                    self.demand_active[src] = true;
                }
            }
        }
    }

    /// Walks backward from audio outputs & always-active roots, skipping dry/muted/
    /// unselected upstream audio branches of `LinearBlend`, `AudioSwitch`,
    /// `Crossfader`, `Gain`, `FixedGain`, `Sum2`, `Mixer`, `ModulatedGain`, and
    /// `AdsrEnvelope`, while always keeping control/CV/MIDI modulation sources alive
    /// so live controls and note-on events wake slots on sample 0.
    pub(super) fn compute_demand_active(&mut self) {
        #[cfg(test)]
        {
            self.demand_recompute_count += 1;
        }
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
        for slot in &self.morph_banks {
            if slot.bank.is_some()
                && let Some(binding) = slot.binding
                && binding.active
            {
                if let Some(x_idx) = self.find_node(binding.x_node) {
                    self.demand_active[x_idx] = true;
                }
                if binding.y_node != 0
                    && let Some(y_idx) = self.find_node(binding.y_node)
                {
                    self.demand_active[y_idx] = true;
                }
            }
        }
        self.propagate_demand_reverse();
        // Wake modulation sources feeding any demand-active target (or UI telemetry),
        // then propagate one reverse pass using the exact same audio gating rules so
        // telemetry or active routes never wake gated-off voice audio chains.
        if self.modulation.has_active_routes() || self.modulation.telemetry_active {
            self.modulation
                .mark_demand_active(&self.nodes, &mut self.demand_active);
            self.propagate_demand_reverse();
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn span_context<'a, 'b, 'c, 'd>(
        &mut self,
        input: [&'a [f32]; 2],
        sidechain: Option<[&'a [f32]; 2]>,
        io_input: Option<&'a InputBuffers<'b, 'c, 'd>>,
        input_offset: usize,
        sub_offset: usize,
        span_frame: u64,
        frames: usize,
        transport_span: TransportSpan,
    ) -> SpanContext<'a, 'b, 'c, 'd> {
        let mut transport = self.transport;
        if transport_span.valid {
            if transport_span.start_ppq.is_finite() {
                transport.ppq_position = transport_span.start_ppq;
            }
            if transport_span.start_bpm.is_finite() && transport_span.start_bpm > 0.0 {
                transport.tempo_bpm = transport_span.start_bpm;
            }
        }
        SpanContext {
            nodes: self.nodes.as_mut_ptr(),
            scratch_headers: self.scratch_pool.as_mut_ptr(),
            feedback_buses: self.feedback_buses.as_mut_ptr(),
            feedback_bus_count: self.feedback_buses.len(),
            node_sleeping: self.node_sleeping.as_mut_ptr(),
            node_sleep_state: self.node_sleep_state.as_mut_ptr(),
            node_scratch_zeroed: self.node_scratch_zeroed.as_mut_ptr(),
            node_cv_zero_state: self.node_cv_zero_state.as_mut_ptr(),
            demand_dirty: &self.demand_dirty as *const AtomicBool,
            node_output_silent: self.node_output_silent.as_mut_ptr(),
            node_silent_samples: self.node_silent_samples.as_mut_ptr(),
            node_span_origin: self.node_span_origin.as_ptr(),
            node_span_len: self.node_span_len.as_ptr(),
            demand_active: self.demand_active.as_ptr(),
            max_frames: self.max_frames,
            sample_rate: self.sample_rate,
            quality_tier: self.effective_quality_tier().as_u8(),
            transport,
            transport_span,
            idle_sleep: self.idle_sleep,
            cv_latch_swap_gen: self.modulation.cv_latch_swap_gen(),
            input,
            sidechain,
            io_input,
            io: self
                .io
                .as_ref()
                .map_or(std::ptr::null(), |io| io as *const CompiledIo),
            input_offset,
            sub_offset,
            span_frame,
            frames,
            silence: self.silence.as_ptr(),
            silence_len: self.silence.len(),
            cv_port_offsets: self.modulation.cv_port_offsets.as_ptr(),
            cv_port_counts: self.modulation.cv_port_counts.as_ptr(),
            cv_latch_next: self.modulation.cv_latch_next.as_mut_ptr(),
            cv_latch_len: self.modulation.cv_latch_next.len(),
            mod_targets: self.modulation.targets_mut_ptr(),
            mod_target_count: self.modulation.target_count(),
            param_offsets: self.param_offsets.as_ptr(),
            param_offset_count: self.param_offsets.len(),
            #[cfg(test)]
            scratch_zero_count: &self.scratch_zero_count as *const AtomicUsize,
        }
    }

    fn copy_span_outputs(
        &mut self,
        sub_offset: usize,
        sub_frames: usize,
        output: Option<[&mut [f32]; 2]>,
        io_output: Option<(&mut OutputBuffers<'_, '_, '_>, usize)>,
    ) {
        if let (Some(output), Some(out_node)) = (output, self.output_index) {
            if self.node_scratch_zeroed[out_node] {
                output[0][..sub_frames].fill(0.0);
                output[1][..sub_frames].fill(0.0);
            } else {
                let src_offset = sub_offset.saturating_sub(self.node_span_origin[out_node]);
                let result = &self.scratch_pool[self.nodes[out_node].scratch_slot];
                output[0][..sub_frames]
                    .copy_from_slice(&result[src_offset..src_offset + sub_frames]);
                output[1][..sub_frames].copy_from_slice(
                    &result
                        [self.max_frames + src_offset..self.max_frames + src_offset + sub_frames],
                );
            }
        }
        if let (Some((outputs, io_out_base)), Some(io)) = (io_output, self.io.as_mut()) {
            let mut route_index = 0;
            for (bus, declared) in io.layout.outputs.iter().enumerate() {
                for channel in 0..declared.channels {
                    let destination = &mut outputs.channel(bus, channel, route_index)
                        [io_out_base..io_out_base + sub_frames];
                    if let Some((node, port, lane)) = io.outputs[route_index] {
                        let lane = if self.node_scratch_zeroed[node] {
                            &self.silence[..sub_frames]
                        } else {
                            let src_offset = sub_offset.saturating_sub(self.node_span_origin[node]);
                            let source = if port == 0 {
                                &self.scratch_pool[self.nodes[node].scratch_slot]
                            } else {
                                &self.nodes[node].additional_outputs[port - 1]
                            };
                            let start = lane * self.max_frames + src_offset;
                            &source[start..start + sub_frames]
                        };
                        if let Some(ring) = &mut io.output_pdc.rings[route_index] {
                            ring.process_planar(lane, sub_frames, sub_frames, sub_frames);
                            destination.copy_from_slice(ring.output(0, sub_frames));
                        } else {
                            destination.copy_from_slice(lane);
                        }
                    } else {
                        destination.fill(0.0);
                    }
                    route_index += 1;
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn render_sequential_sub_span(
        &mut self,
        start_node: usize,
        sub_offset: usize,
        sub_frames: usize,
        input: [&[f32]; 2],
        sidechain: Option<[&[f32]; 2]>,
        mut output: Option<[&mut [f32]; 2]>,
        io_input: Option<&InputBuffers<'_, '_, '_>>,
        mut io_output: Option<(&mut OutputBuffers<'_, '_, '_>, usize)>,
        input_offset: usize,
        midi_offset: usize,
    ) {
        let node_count = self.nodes.len();
        let transport_span = self.compute_span_for_frames_at(sub_offset, sub_frames);
        if sub_offset == 0 && start_node == 0 {
            self.current_transport_span = transport_span;
        }
        let span_frame = self
            .frame_clock
            .saturating_add(midi_offset.saturating_add(sub_offset) as u64);
        self.refresh_voice_sleep_masks();
        let mut span = self.span_context(
            input,
            sidechain,
            io_input,
            input_offset,
            sub_offset,
            span_frame,
            sub_frames,
            transport_span,
        );
        let mut midi_out = CustomMidiOut::new();
        for index in start_node..node_count {
            // Fast-skip already-sleeping nodes (demand-inactive, voice-sleeping,
            // or settled idle-tail FX) without entering `process_node_span`.
            if self.idle_sleep
                && !self.demand_active[index]
                && self.node_sleep_state[index] == SLEEP_DEMAND
                && self.node_cv_zero_state[index] == u32::MAX
            {
                continue;
            }
            let alloc_slot = self.nodes[index].voice_alloc_slot;
            if alloc_slot != u16::MAX
                && self.node_scratch_zeroed[index]
                && self.node_output_silent[index]
                && self.node_cv_zero_state[index] == u32::MAX
                && let Some((_, voice_idx)) = self.nodes[index].voice_owner
                && voice_idx < 64
            {
                let (strict_mask, post_mask) = self.voice_sleep_masks[alloc_slot as usize];
                let mask = if self.nodes[index].voice_sleep_post_release {
                    post_mask
                } else {
                    strict_mask
                };
                if (mask & (1u64 << voice_idx)) != 0 {
                    continue;
                }
            }
            if self.idle_sleep
                && self.node_sleep_state[index] == SLEEP_IDLE_TAIL
                && self.node_scratch_zeroed[index]
                && self.node_output_silent[index]
                && self.node_cv_zero_state[index] == u32::MAX
            {
                let node = &self.nodes[index];
                let mut all_audio_silent = true;
                for port in 0..node.signal_inputs {
                    if matches!(
                        node.input_signals.get(port),
                        Some(SignalKind::Audio | SignalKind::Ambisonics)
                    ) && let Some((src, _)) = node.sources[port]
                        && !self.node_output_silent[src]
                    {
                        all_audio_silent = false;
                        break;
                    }
                }
                if all_audio_silent {
                    continue;
                }
            }
            self.node_span_origin[index] = sub_offset;
            self.node_span_len[index] = sub_frames;
            unsafe {
                process_node_span(&span, index, &mut midi_out);
            }
            if matches!(self.nodes[index].kernel, Kernel::VoiceAllocator(_))
                && let Some(slot) = self.voice_allocators.iter().position(|&idx| idx == index)
            {
                self.refresh_voice_sleep_mask_for(slot);
            }
            if midi_out.count > 0 {
                let count = midi_out.count.min(midi_out.events.len());
                let mut has_nonzero_offset = false;
                for item in &mut midi_out.events[..count] {
                    if item.1 >= sub_frames {
                        item.1 = sub_frames.saturating_sub(1);
                    }
                    if item.1 > 0 {
                        has_nonzero_offset = true;
                    }
                }
                if !has_nonzero_offset {
                    let record_trace =
                        matches!(self.nodes[index].kernel, Kernel::MidiArpeggiator(_));
                    if record_trace {
                        for &(_port, _offset, ev) in &midi_out.events[..count] {
                            self.push_midi_trace(index, ev, true, midi_offset);
                        }
                    }
                    self.midi_stack.clear();
                    for &(port, _offset, ev) in midi_out.events[..count].iter().rev() {
                        self.push_midi_children(index, port, &[ev]);
                    }
                    self.drain_midi_stack(midi_offset);
                    if self.idle_sleep {
                        self.compute_demand_active();
                        self.demand_dirty.store(false, Ordering::Relaxed);
                    }
                    if self.modulation.has_deferred_targets() {
                        self.modulation.flush_deferred_targets(
                            &mut self.nodes,
                            self.idle_sleep,
                            &self.demand_active,
                        );
                    }
                    midi_out.count = 0;
                    span = self.span_context(
                        input,
                        sidechain,
                        io_input,
                        input_offset,
                        sub_offset,
                        span_frame,
                        sub_frames,
                        transport_span,
                    );
                } else {
                    // Snapshot per-bus `has_written` before splitting so every sub-span
                    // starts from the exact pre-split write state (preventing a downstream
                    // `FeedbackSend` from summing onto stale ring samples on sub-span 2+),
                    // then OR all sub-span writes back for the post-span zero-fill check.
                    let mut pre_bus_written = [0u64; 4];
                    let mut any_bus_written = [0u64; 4];
                    for (b_idx, bus) in self.feedback_buses.iter().enumerate().take(256) {
                        if bus.has_written {
                            pre_bus_written[b_idx / 64] |= 1u64 << (b_idx % 64);
                            any_bus_written[b_idx / 64] |= 1u64 << (b_idx % 64);
                        }
                    }
                    // Stable insertion sort by in-block sample offset (count <= 64, zero alloc).
                    for i in 1..count {
                        let key = midi_out.events[i];
                        let mut j = i;
                        while j > 0 && midi_out.events[j - 1].1 > key.1 {
                            midi_out.events[j] = midi_out.events[j - 1];
                            j -= 1;
                        }
                        midi_out.events[j] = key;
                    }
                    let events = midi_out.events;
                    let mut cur = 0usize;
                    let mut ev_idx = 0usize;
                    while ev_idx < count {
                        let ev_at = events[ev_idx].1;
                        if ev_at > cur {
                            let chunk = ev_at - cur;
                            for (b_idx, bus) in self.feedback_buses.iter_mut().enumerate().take(256)
                            {
                                bus.has_written =
                                    (pre_bus_written[b_idx / 64] & (1u64 << (b_idx % 64))) != 0;
                            }
                            let sub_in = if input[0].is_empty() {
                                input
                            } else {
                                [&input[0][cur..ev_at], &input[1][cur..ev_at]]
                            };
                            let sub_sc = sidechain.map(|[l, r]| [&l[cur..ev_at], &r[cur..ev_at]]);
                            let sub_out = output
                                .as_mut()
                                .map(|[l, r]| [&mut l[cur..ev_at], &mut r[cur..ev_at]]);
                            let sub_io_out = io_output
                                .as_mut()
                                .map(|(bufs, base)| (&mut **bufs, *base + cur));
                            self.render_sequential_sub_span(
                                index + 1,
                                sub_offset + cur,
                                chunk,
                                sub_in,
                                sub_sc,
                                sub_out,
                                io_input,
                                sub_io_out,
                                input_offset + cur,
                                midi_offset + cur,
                            );
                            for (b_idx, bus) in self.feedback_buses.iter().enumerate().take(256) {
                                if bus.has_written {
                                    any_bus_written[b_idx / 64] |= 1u64 << (b_idx % 64);
                                }
                            }
                            cur = ev_at;
                        }
                        let batch_start = ev_idx;
                        while ev_idx < count && events[ev_idx].1 == ev_at {
                            ev_idx += 1;
                        }
                        if matches!(self.nodes[index].kernel, Kernel::MidiArpeggiator(_)) {
                            for &(_port, _offset, ev) in &events[batch_start..ev_idx] {
                                self.push_midi_trace(index, ev, true, midi_offset + ev_at);
                            }
                        }
                        self.midi_stack.clear();
                        for &(port, _offset, ev) in events[batch_start..ev_idx].iter().rev() {
                            self.push_midi_children(index, port, &[ev]);
                        }
                        self.drain_midi_stack(midi_offset + ev_at);
                        if self.idle_sleep {
                            self.compute_demand_active();
                            self.demand_dirty.store(false, Ordering::Relaxed);
                        }
                        if self.modulation.has_deferred_targets() {
                            self.modulation.flush_deferred_targets(
                                &mut self.nodes,
                                self.idle_sleep,
                                &self.demand_active,
                            );
                        }
                    }
                    if cur < sub_frames {
                        let chunk = sub_frames - cur;
                        for (b_idx, bus) in self.feedback_buses.iter_mut().enumerate().take(256) {
                            bus.has_written =
                                (pre_bus_written[b_idx / 64] & (1u64 << (b_idx % 64))) != 0;
                        }
                        let sub_in = if input[0].is_empty() {
                            input
                        } else {
                            [&input[0][cur..sub_frames], &input[1][cur..sub_frames]]
                        };
                        let sub_sc =
                            sidechain.map(|[l, r]| [&l[cur..sub_frames], &r[cur..sub_frames]]);
                        let sub_out = output
                            .as_mut()
                            .map(|[l, r]| [&mut l[cur..sub_frames], &mut r[cur..sub_frames]]);
                        let sub_io_out = io_output
                            .as_mut()
                            .map(|(bufs, base)| (&mut **bufs, *base + cur));
                        self.render_sequential_sub_span(
                            index + 1,
                            sub_offset + cur,
                            chunk,
                            sub_in,
                            sub_sc,
                            sub_out,
                            io_input,
                            sub_io_out,
                            input_offset + cur,
                            midi_offset + cur,
                        );
                        for (b_idx, bus) in self.feedback_buses.iter().enumerate().take(256) {
                            if bus.has_written {
                                any_bus_written[b_idx / 64] |= 1u64 << (b_idx % 64);
                            }
                        }
                    }
                    for (b_idx, bus) in self.feedback_buses.iter_mut().enumerate().take(256) {
                        bus.has_written =
                            (any_bus_written[b_idx / 64] & (1u64 << (b_idx % 64))) != 0;
                    }
                    return;
                }
            }
        }
        self.copy_span_outputs(sub_offset, sub_frames, output, io_output);
    }

    /// Refresh compile-time / post-topology-edit fast-dispatch metadata (zero
    /// audio-thread allocations when called on steady playback).
    pub(super) fn refresh_fast_dispatch_metadata(&mut self) {
        self.voice_allocators.clear();
        self.external_audio_inputs.clear();
        self.autonomous_midi_producers.clear();
        self.has_always_active_nodes = false;
        for (idx, node) in self.nodes.iter_mut().enumerate() {
            node.feeds_idle_tail_fx = node.idle_tail_samples.is_some();
            node.voice_alloc_slot = u16::MAX;
            if !node.active {
                continue;
            }
            if matches!(node.kernel, Kernel::VoiceAllocator(_)) {
                self.voice_allocators.push(idx);
            }
            if node.always_active {
                self.has_always_active_nodes = true;
            }
            if node.host_input.is_some()
                || matches!(
                    node.kernel,
                    Kernel::InputRaw | Kernel::InputSidechain | Kernel::InputMonitor { .. }
                )
            {
                self.external_audio_inputs.push(idx);
            }
            let is_autonomous_midi = matches!(node.kernel, Kernel::MidiArpeggiator(_))
                || (matches!(node.kernel, Kernel::Custom { .. })
                    && node.output_signals.contains(&SignalKind::Midi));
            if is_autonomous_midi {
                self.autonomous_midi_producers.push(idx);
            }
        }
        if let Some(out) = self.output_index
            && out < self.nodes.len()
        {
            self.nodes[out].feeds_idle_tail_fx = true;
        }
        if let Some(ref io) = self.io {
            for &(node_idx, _, _) in io.outputs.iter().flatten() {
                if node_idx < self.nodes.len() {
                    self.nodes[node_idx].feeds_idle_tail_fx = true;
                }
            }
        }
        for idx in 0..self.nodes.len() {
            if let Some((alloc_idx, _)) = self.nodes[idx].voice_owner
                && let Some(slot) = self.voice_allocators.iter().position(|&a| a == alloc_idx)
                && let Ok(slot_u16) = u16::try_from(slot)
            {
                self.nodes[idx].voice_alloc_slot = slot_u16;
            }
            if self.nodes[idx].idle_tail_samples.is_some() {
                let sig_in = self.nodes[idx].signal_inputs;
                for port in 0..sig_in {
                    if matches!(
                        self.nodes[idx].input_signals.get(port),
                        Some(SignalKind::Audio | SignalKind::Ambisonics)
                    ) && let Some((src, _)) = self.nodes[idx].sources[port]
                    {
                        self.nodes[src].feeds_idle_tail_fx = true;
                    }
                }
            }
        }
        self.voice_sleep_masks
            .resize(self.voice_allocators.len(), (0, 0));
        self.refresh_voice_sleep_masks();
    }

    #[inline]
    fn refresh_voice_sleep_mask_for(&mut self, slot: usize) {
        let Some(&alloc_idx) = self.voice_allocators.get(slot) else {
            return;
        };
        let alloc_node = &self.nodes[alloc_idx];
        let Kernel::VoiceAllocator(alloc) = &alloc_node.kernel else {
            self.voice_sleep_masks[slot] = (0, 0);
            return;
        };
        let mut strict_mask = 0u64;
        let mut post_mask = 0u64;
        let voices = alloc.voices().min(64);
        for v in 0..voices {
            let has_level = alloc_node.sources.get(1 + v).is_some_and(|s| s.is_some());
            if alloc.is_voice_sleeping(v, has_level, false) {
                strict_mask |= 1u64 << v;
            }
            if alloc.is_voice_sleeping(v, has_level, true) {
                post_mask |= 1u64 << v;
            }
        }
        self.voice_sleep_masks[slot] = (strict_mask, post_mask);
    }

    #[inline]
    fn refresh_voice_sleep_masks(&mut self) {
        for slot in 0..self.voice_allocators.len() {
            self.refresh_voice_sleep_mask_for(slot);
        }
    }

    #[inline]
    fn all_poly_voices_sleeping(&self) -> bool {
        if self.voice_allocators.is_empty() {
            return false;
        }
        for &alloc_idx in &self.voice_allocators {
            let alloc_node = &self.nodes[alloc_idx];
            let Kernel::VoiceAllocator(alloc) = &alloc_node.kernel else {
                continue;
            };
            for v in 0..alloc.voices() {
                let has_level = alloc_node.sources.get(1 + v).is_some_and(|s| s.is_some());
                if !alloc.is_voice_sleeping(v, has_level, true) {
                    return false;
                }
            }
        }
        true
    }

    #[inline]
    pub(super) fn can_use_idle_full_block(&self) -> bool {
        if !self.idle_sleep
            || !self.feedback_buses.is_empty()
            || self.voice_allocators.is_empty()
            || self.has_always_active_nodes
            || !self.all_poly_voices_sleeping()
        {
            return false;
        }
        for &idx in &self.external_audio_inputs {
            if self.demand_active[idx] {
                return false;
            }
        }
        for &idx in &self.autonomous_midi_producers {
            if !self.demand_active[idx] {
                continue;
            }
            match &self.nodes[idx].kernel {
                Kernel::MidiArpeggiator(arp) => {
                    if arp.next_deadline().is_some() || arp.has_active_sequence() {
                        return false;
                    }
                }
                _ => return false,
            }
        }
        if let Some(out) = self.output_index
            && out < self.node_output_silent.len()
            && !self.node_output_silent[out]
        {
            return false;
        }
        if let Some(ref io) = self.io {
            for &(node_idx, _, _) in io.outputs.iter().flatten() {
                if node_idx < self.node_output_silent.len() && !self.node_output_silent[node_idx] {
                    return false;
                }
            }
        }
        true
    }

    #[inline]
    fn control_sub_block(&self) -> usize {
        if self.feedback_buses.is_empty() {
            ACTIVE_MOD_SUB_BLOCK
        } else {
            CONTROL_SUB_BLOCK
        }
    }

    // Internal DSP span dispatcher carrying explicit input and block-relative MIDI offsets.
    #[inline]
    pub(super) fn next_sub_block_end(&self, position: usize, frames: usize) -> usize {
        if self.can_use_idle_full_block() {
            return frames;
        }
        if self.modulation.has_active_routes() {
            position + self.modulation.sub_block_remaining()
        } else if self.has_modulated_nodes {
            position + self.control_sub_block()
        } else {
            frames
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn render_audio_span(
        &mut self,
        input: [&[f32]; 2],
        sidechain: Option<[&[f32]; 2]>,
        output: Option<[&mut [f32]; 2]>,
        io_input: Option<&InputBuffers<'_, '_, '_>>,
        io_output: Option<(&mut OutputBuffers<'_, '_, '_>, usize)>,
        input_offset: usize,
        midi_offset: usize,
        frames: usize,
    ) {
        self.render_audio_span_with_pool(
            None,
            input,
            sidechain,
            output,
            io_input,
            io_output,
            input_offset,
            midi_offset,
            frames,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn render_audio_span_parallel(
        &mut self,
        pool: &AudioWorkerPool,
        input: [&[f32]; 2],
        sidechain: Option<[&[f32]; 2]>,
        output: Option<[&mut [f32]; 2]>,
        io_input: Option<&InputBuffers<'_, '_, '_>>,
        io_output: Option<(&mut OutputBuffers<'_, '_, '_>, usize)>,
        input_offset: usize,
        midi_offset: usize,
        frames: usize,
    ) {
        if frames == 0 {
            return;
        }
        if !self.should_dispatch_parallel(pool.worker_count(), frames) {
            self.render_audio_span(
                input,
                sidechain,
                output,
                io_input,
                io_output,
                input_offset,
                midi_offset,
                frames,
            );
            return;
        }
        self.render_audio_span_with_pool(
            Some(pool),
            input,
            sidechain,
            output,
            io_input,
            io_output,
            input_offset,
            midi_offset,
            frames,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn render_audio_span_with_pool(
        &mut self,
        pool: Option<&AudioWorkerPool>,
        input: [&[f32]; 2],
        sidechain: Option<[&[f32]; 2]>,
        output: Option<[&mut [f32]; 2]>,
        io_input: Option<&InputBuffers<'_, '_, '_>>,
        io_output: Option<(&mut OutputBuffers<'_, '_, '_>, usize)>,
        input_offset: usize,
        midi_offset: usize,
        frames: usize,
    ) {
        assert!(frames <= self.max_frames);
        for bus in &mut self.feedback_buses {
            bus.has_written = false;
        }
        if self.idle_sleep && self.demand_dirty.swap(false, Ordering::Relaxed) {
            self.compute_demand_active();
        }
        self.modulation.apply_if_needed(
            &mut self.nodes,
            self.idle_sleep,
            &self.demand_active,
            &self.param_offsets,
        );
        let node_count = self.nodes.len();
        if let Some(pool) = pool {
            let transport_span = self.compute_span_for_frames(frames);
            self.current_transport_span = transport_span;
            self.node_span_origin.fill(0);
            self.node_span_len.fill(frames);
            let span = self.span_context(
                input,
                sidechain,
                io_input,
                input_offset,
                0,
                self.frame_clock.saturating_add(midi_offset as u64),
                frames,
                transport_span,
            );
            let task = |index: usize| {
                let mut midi_out = CustomMidiOut::new();
                unsafe {
                    process_node_span(&span, index, &mut midi_out);
                }
            };
            let dag = &self.parallel_dag;
            pool.execute_dag_u32(
                node_count,
                &dag.roots,
                &dag.in_degrees,
                &dag.child_offsets,
                &dag.child_indices,
                &mut self.parallel_scratch,
                &task,
            );
            self.copy_span_outputs(0, frames, output, io_output);
        } else {
            self.render_sequential_sub_span(
                0,
                0,
                frames,
                input,
                sidechain,
                output,
                io_input,
                io_output,
                input_offset,
                midi_offset,
            );
        }
        self.modulation.advance_frames(frames, &self.nodes);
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
    }
}
