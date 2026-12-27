//! Per-block parameter ramp segments with exact cross-block phase continuity.

use std::collections::BTreeMap;

use manifold_core::graph::{AudioWorkerPool, ExecutionPlan};
use manifold_core::io::{InputBuffers, OutputBuffers};

use crate::parameters::{
    AutomationError, AutomationRampCurve, AutomationRampResolution, HOST_SLOT_BASE, HostParameter,
    TimedAutomationRamp,
};
use crate::{
    AudioBlock, InputBus, IoError, MAX_AUTOMATION_POINTS, MAX_SPLIT_MIDI_EVENTS, NativeError,
    NativeProcessor, OutputBus, TimedEvent,
};

fn resolve_parameter<'a>(
    host_parameters: &'a [HostParameter],
    slot_bindings: &'a BTreeMap<u32, u64>,
    id: u64,
    fixed_slots: bool,
) -> Option<&'a HostParameter> {
    let graph_id = if fixed_slots {
        let slot = u32::try_from(id.checked_sub(u64::from(HOST_SLOT_BASE))?).ok()?;
        slot_bindings.get(&slot).copied()?
    } else {
        id
    };
    host_parameters.iter().find(|entry| entry.id == graph_id)
}

fn apply_parameter_normalized(
    plan: &mut ExecutionPlan,
    host_parameters: &[HostParameter],
    current_parameter_values: &mut [f32],
    descriptor: HostParameter,
    normalized: f32,
) {
    let Some(value) = descriptor.from_normalized(normalized) else {
        return;
    };
    if !plan.set_parameter(descriptor.node, descriptor.local_id, value) {
        return;
    }
    if let Some(index) = host_parameters
        .iter()
        .position(|entry| entry.node == descriptor.node && entry.local_id == descriptor.local_id)
        && let Some(slot) = current_parameter_values.get_mut(index)
    {
        *slot = value;
    }
    NativeProcessor::sync_loop_parameter_values(
        plan,
        host_parameters,
        current_parameter_values,
        descriptor.node,
    );
}

/// Exact sample count elapsed from the original global ramp start up to
/// `ramp.start_offset`, recovered from `phase_start..phase_end` so
/// `SubBlock(step)` cadence stays invariant across host/bounce block sizes.
#[inline]
fn ramp_elapsed_before_slice(ramp: &TimedAutomationRamp) -> u64 {
    if ramp.phase_start <= 0.0 {
        return 0;
    }
    let span = ramp.end_offset.saturating_sub(ramp.start_offset);
    let d_phase = ramp.phase_end - ramp.phase_start;
    if span == 0 || !d_phase.is_finite() || d_phase <= 0.0 {
        return 0;
    }
    ((ramp.phase_start / d_phase) * span as f64)
        .round()
        .max(0.0) as u64
}

#[allow(clippy::too_many_arguments)]
fn apply_ramp_updates_at(
    plan: &mut ExecutionPlan,
    host_parameters: &[HostParameter],
    slot_bindings: &BTreeMap<u32, u64>,
    current_parameter_values: &mut [f32],
    ramps: &[TimedAutomationRamp],
    pos: usize,
    fixed_slots: bool,
    resolution: AutomationRampResolution,
) {
    for ramp in ramps {
        if ramp.start_offset > pos {
            break;
        }
        if pos > ramp.end_offset {
            continue;
        }
        let is_global_start = pos == ramp.start_offset && ramp.phase_start <= 0.0;
        let is_global_end = pos == ramp.end_offset && ramp.phase_end >= 1.0;
        let update = if is_global_start || is_global_end {
            true
        } else {
            match (ramp.curve, resolution) {
                (AutomationRampCurve::Step, _) => false,
                (_, AutomationRampResolution::SampleAccurate) => true,
                (_, AutomationRampResolution::SubBlock(step)) => {
                    let step = step.max(1) as u64;
                    let global_elapsed =
                        ramp_elapsed_before_slice(ramp) + (pos - ramp.start_offset) as u64;
                    global_elapsed.is_multiple_of(step)
                }
            }
        };
        if !update {
            continue;
        }
        let Some(descriptor) =
            resolve_parameter(host_parameters, slot_bindings, ramp.id, fixed_slots).copied()
        else {
            continue;
        };
        apply_parameter_normalized(
            plan,
            host_parameters,
            current_parameter_values,
            descriptor,
            ramp.evaluate_at(pos),
        );
    }
}

fn next_ramp_boundary(
    ramps: &[TimedAutomationRamp],
    pos: usize,
    frames: usize,
    resolution: AutomationRampResolution,
) -> usize {
    let mut next = frames;
    for ramp in ramps {
        if ramp.start_offset > pos {
            next = next.min(ramp.start_offset);
        }
        if ramp.end_offset > pos {
            next = next.min(ramp.end_offset);
        }
        if ramp.start_offset <= pos
            && pos < ramp.end_offset
            && !matches!(ramp.curve, AutomationRampCurve::Step)
        {
            match resolution {
                AutomationRampResolution::SampleAccurate => {
                    next = next.min(pos + 1);
                }
                AutomationRampResolution::SubBlock(step) => {
                    let step = step.max(1) as u64;
                    let base = ramp_elapsed_before_slice(ramp);
                    let global_elapsed = base + (pos - ramp.start_offset) as u64;
                    let next_global_tick = (global_elapsed / step + 1).saturating_mul(step);
                    let delta = next_global_tick.saturating_sub(base);
                    let next_tick = ramp
                        .start_offset
                        .saturating_add(usize::try_from(delta).unwrap_or(usize::MAX));
                    next = next.min(next_tick.min(ramp.end_offset));
                }
            }
        }
    }
    if next <= pos {
        next = pos + 1;
    }
    next.min(frames)
}

#[allow(clippy::too_many_arguments)]
fn apply_ramp_post_block(
    plan: &mut ExecutionPlan,
    host_parameters: &[HostParameter],
    slot_bindings: &BTreeMap<u32, u64>,
    current_parameter_values: &mut [f32],
    ramps: &[TimedAutomationRamp],
    frames: usize,
    fixed_slots: bool,
    resolution: AutomationRampResolution,
) {
    for ramp in ramps {
        if ramp.end_offset != frames {
            continue;
        }
        // Only apply a post-block endpoint if the global ramp actually ends
        // here (or in SampleAccurate mode); mid-ramp block boundaries under
        // SubBlock(N) wait for the next aligned global quantum tick.
        if ramp.phase_end < 1.0 && !matches!(resolution, AutomationRampResolution::SampleAccurate) {
            continue;
        }
        let Some(descriptor) =
            resolve_parameter(host_parameters, slot_bindings, ramp.id, fixed_slots).copied()
        else {
            continue;
        };
        apply_parameter_normalized(
            plan,
            host_parameters,
            current_parameter_values,
            descriptor,
            ramp.evaluate_at(ramp.end_offset),
        );
    }
}

fn collect_span_midi_output(
    plan: &ExecutionPlan,
    out: &mut Vec<TimedEvent>,
    span_start: usize,
    frames: usize,
) {
    let cap = out.capacity();
    let max_offset = frames.saturating_sub(1);
    for event in plan.midi_output_events() {
        if out.len() >= cap {
            break;
        }
        let mut rebased = *event;
        rebased.offset = rebased.offset.saturating_add(span_start).min(max_offset);
        out.push(rebased);
    }
}

impl NativeProcessor {
    /// Per-block curve automation using the project's graph parameter IDs.
    pub fn process_ramped_automation(
        &mut self,
        block: AudioBlock<'_>,
        ramps: &[TimedAutomationRamp],
        resolution: AutomationRampResolution,
    ) -> Result<(), NativeError> {
        self.process_ramped_automation_impl(block, ramps, resolution, false, None)
    }

    /// Parallel counterpart to [`Self::process_ramped_automation`] that
    /// dispatches every automation sub-block span through `pool`.
    pub fn process_ramped_automation_parallel(
        &mut self,
        pool: &AudioWorkerPool,
        block: AudioBlock<'_>,
        ramps: &[TimedAutomationRamp],
        resolution: AutomationRampResolution,
    ) -> Result<(), NativeError> {
        self.process_ramped_automation_impl(block, ramps, resolution, false, Some(pool))
    }

    /// Per-block curve automation using fixed CLAP/VST3 host slot IDs.
    pub fn process_host_ramped_automation(
        &mut self,
        block: AudioBlock<'_>,
        ramps: &[TimedAutomationRamp],
        resolution: AutomationRampResolution,
    ) -> Result<(), NativeError> {
        self.process_ramped_automation_impl(block, ramps, resolution, true, None)
    }

    fn process_ramped_automation_impl(
        &mut self,
        block: AudioBlock<'_>,
        ramps: &[TimedAutomationRamp],
        resolution: AutomationRampResolution,
        fixed_slots: bool,
        pool: Option<&AudioWorkerPool>,
    ) -> Result<(), NativeError> {
        if self.plan.io_layout().is_some() {
            return Err(NativeError::Io(IoError::DeclaredBusesRequired));
        }
        if ramps.is_empty() {
            return match pool {
                Some(pool) => self.process_parallel(pool, block),
                None => self.process(block),
            };
        }
        let AudioBlock {
            main,
            sidechain,
            output,
            events,
        } = block;
        let frames = output[0].len();
        if frames > self.max_frames {
            return Err(NativeError::BlockTooLarge);
        }
        if output[1].len() != frames
            || main.is_some_and(|bus| bus.iter().any(|channel| channel.len() != frames))
            || sidechain.is_some_and(|bus| bus.iter().any(|channel| channel.len() != frames))
        {
            return Err(NativeError::ChannelLengthMismatch);
        }
        self.validate_ramped_automation(frames, events, ramps, fixed_slots)?;
        if frames == 0 {
            self.apply_zero_frame_ramps(ramps, fixed_slots);
            return Ok(());
        }
        let [left_out, right_out] = output;
        let [main_left, main_right] =
            main.unwrap_or([&self.silence[..frames], &self.silence[..frames]]);
        let mut pos = 0usize;
        let mut event_index = 0usize;
        self.midi_output_scratch.clear();
        while pos < frames {
            apply_ramp_updates_at(
                &mut self.plan,
                &self.host_parameters,
                &self.slot_bindings,
                &mut self.current_parameter_values,
                ramps,
                pos,
                fixed_slots,
                resolution,
            );
            let mut next = next_ramp_boundary(ramps, pos, frames, resolution);
            if let Some(event) = events.get(event_index)
                && event.offset > pos
            {
                next = next.min(event.offset);
            }
            self.event_scratch.clear();
            while let Some(event) = events.get(event_index) {
                if event.offset >= next {
                    break;
                }
                let mut shifted = *event;
                shifted.offset = shifted.offset.saturating_sub(pos);
                self.event_scratch.push(shifted);
                event_index += 1;
            }
            if let Some(pool) = pool {
                match sidechain {
                    Some([sc_left, sc_right]) if self.event_scratch.is_empty() => {
                        self.plan.process_parallel_with_sidechain(
                            pool,
                            [&main_left[pos..next], &main_right[pos..next]],
                            [&sc_left[pos..next], &sc_right[pos..next]],
                            [&mut left_out[pos..next], &mut right_out[pos..next]],
                            next - pos,
                        );
                    }
                    Some([sc_left, sc_right]) => {
                        self.plan
                            .process_with_events_sidechain(
                                [&main_left[pos..next], &main_right[pos..next]],
                                Some([&sc_left[pos..next], &sc_right[pos..next]]),
                                [&mut left_out[pos..next], &mut right_out[pos..next]],
                                &self.event_scratch,
                            )
                            .map_err(NativeError::Event)?;
                    }
                    None => {
                        self.plan
                            .process_parallel_with_events(
                                pool,
                                [&main_left[pos..next], &main_right[pos..next]],
                                [&mut left_out[pos..next], &mut right_out[pos..next]],
                                &self.event_scratch,
                                next - pos,
                            )
                            .map_err(NativeError::Event)?;
                    }
                }
            } else {
                self.plan
                    .process_with_events_sidechain(
                        [&main_left[pos..next], &main_right[pos..next]],
                        sidechain.map(|[left, right]| [&left[pos..next], &right[pos..next]]),
                        [&mut left_out[pos..next], &mut right_out[pos..next]],
                        &self.event_scratch,
                    )
                    .map_err(NativeError::Event)?;
            }
            collect_span_midi_output(&self.plan, &mut self.midi_output_scratch, pos, frames);
            pos = next;
        }
        self.plan
            .replace_midi_output_events(&self.midi_output_scratch);
        apply_ramp_post_block(
            &mut self.plan,
            &self.host_parameters,
            &self.slot_bindings,
            &mut self.current_parameter_values,
            ramps,
            frames,
            fixed_slots,
            resolution,
        );
        Ok(())
    }

    /// Per-block curve automation over explicitly declared planar buses.
    pub fn process_io_ramped_automation(
        &mut self,
        inputs: &[InputBus<'_, '_>],
        outputs: &mut [OutputBus<'_, '_>],
        frames: usize,
        events: &[TimedEvent],
        ramps: &[TimedAutomationRamp],
        resolution: AutomationRampResolution,
    ) -> Result<(), NativeError> {
        self.process_io_ramped_automation_impl(
            None,
            &InputBuffers::Buses(inputs),
            &mut OutputBuffers::Buses(outputs),
            frames,
            events,
            ramps,
            resolution,
            false,
        )
    }

    /// Parallel counterpart to [`Self::process_io_ramped_automation`] that
    /// dispatches every automation sub-block span through `pool`.
    #[allow(clippy::too_many_arguments)]
    pub fn process_io_ramped_automation_parallel(
        &mut self,
        pool: &AudioWorkerPool,
        inputs: &[InputBus<'_, '_>],
        outputs: &mut [OutputBus<'_, '_>],
        frames: usize,
        events: &[TimedEvent],
        ramps: &[TimedAutomationRamp],
        resolution: AutomationRampResolution,
    ) -> Result<(), NativeError> {
        self.process_io_ramped_automation_impl(
            Some(pool),
            &InputBuffers::Buses(inputs),
            &mut OutputBuffers::Buses(outputs),
            frames,
            events,
            ramps,
            resolution,
            false,
        )
    }

    /// Per-block curve automation over planar buses using fixed host slot IDs.
    pub fn process_io_host_ramped_automation(
        &mut self,
        inputs: &[InputBus<'_, '_>],
        outputs: &mut [OutputBus<'_, '_>],
        frames: usize,
        events: &[TimedEvent],
        ramps: &[TimedAutomationRamp],
        resolution: AutomationRampResolution,
    ) -> Result<(), NativeError> {
        self.process_io_ramped_automation_impl(
            None,
            &InputBuffers::Buses(inputs),
            &mut OutputBuffers::Buses(outputs),
            frames,
            events,
            ramps,
            resolution,
            true,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn process_io_ramped_automation_impl(
        &mut self,
        pool: Option<&AudioWorkerPool>,
        inputs: &InputBuffers<'_, '_, '_>,
        outputs: &mut OutputBuffers<'_, '_, '_>,
        frames: usize,
        events: &[TimedEvent],
        ramps: &[TimedAutomationRamp],
        resolution: AutomationRampResolution,
        fixed_slots: bool,
    ) -> Result<(), NativeError> {
        self.plan
            .validate_io_buffers(inputs, outputs, frames, events)
            .map_err(NativeError::Io)?;
        if ramps.is_empty() {
            return match pool {
                Some(pool) => self
                    .plan
                    .process_io_parallel(pool, inputs, outputs, events, frames)
                    .map_err(NativeError::Io),
                None => self
                    .plan
                    .process_io_buffers_range(inputs, outputs, frames, 0..frames, events)
                    .map_err(NativeError::Io),
            };
        }
        self.validate_ramped_automation(frames, events, ramps, fixed_slots)?;
        if frames == 0 {
            self.apply_zero_frame_ramps(ramps, fixed_slots);
            return Ok(());
        }
        let mut pos = 0usize;
        let mut event_index = 0usize;
        self.midi_output_scratch.clear();
        while pos < frames {
            apply_ramp_updates_at(
                &mut self.plan,
                &self.host_parameters,
                &self.slot_bindings,
                &mut self.current_parameter_values,
                ramps,
                pos,
                fixed_slots,
                resolution,
            );
            let mut next = next_ramp_boundary(ramps, pos, frames, resolution);
            if let Some(event) = events.get(event_index)
                && event.offset > pos
            {
                next = next.min(event.offset);
            }
            self.event_scratch.clear();
            while let Some(event) = events.get(event_index) {
                if event.offset >= next {
                    break;
                }
                let mut shifted = *event;
                shifted.offset = shifted.offset.saturating_sub(pos);
                self.event_scratch.push(shifted);
                event_index += 1;
            }
            match pool {
                Some(pool) => self
                    .plan
                    .process_io_parallel_range(
                        pool,
                        inputs,
                        outputs,
                        frames,
                        pos..next,
                        &self.event_scratch,
                    )
                    .map_err(NativeError::Io)?,
                None => self
                    .plan
                    .process_io_buffers_range(
                        inputs,
                        outputs,
                        frames,
                        pos..next,
                        &self.event_scratch,
                    )
                    .map_err(NativeError::Io)?,
            };
            collect_span_midi_output(&self.plan, &mut self.midi_output_scratch, pos, frames);
            pos = next;
        }
        self.plan
            .replace_midi_output_events(&self.midi_output_scratch);
        apply_ramp_post_block(
            &mut self.plan,
            &self.host_parameters,
            &self.slot_bindings,
            &mut self.current_parameter_values,
            ramps,
            frames,
            fixed_slots,
            resolution,
        );
        Ok(())
    }

    fn validate_ramped_automation(
        &self,
        frames: usize,
        events: &[TimedEvent],
        ramps: &[TimedAutomationRamp],
        fixed_slots: bool,
    ) -> Result<(), NativeError> {
        if events.len() > MAX_SPLIT_MIDI_EVENTS || ramps.len() > MAX_AUTOMATION_POINTS {
            return Err(NativeError::Automation(AutomationError::TooManyEvents));
        }
        self.plan
            .validate_events(events, frames)
            .map_err(NativeError::Event)?;
        let mut previous_start = 0usize;
        for (index, ramp) in ramps.iter().enumerate() {
            if ramp.start_offset > ramp.end_offset
                || ramp.end_offset > frames
                || (frames > 0 && ramp.start_offset >= frames)
            {
                return Err(NativeError::Automation(AutomationError::OffsetOutOfRange));
            }
            if index > 0 && ramp.start_offset < previous_start {
                return Err(NativeError::Automation(AutomationError::Unsorted));
            }
            let descriptor = self
                .parameter_for_id(ramp.id, fixed_slots)
                .ok_or(NativeError::Automation(AutomationError::UnknownParameter))?;
            if descriptor.from_normalized(ramp.start_normalized).is_none()
                || descriptor.from_normalized(ramp.end_normalized).is_none()
            {
                return Err(NativeError::Automation(AutomationError::InvalidNormalized));
            }
            if !ramp.phase_start.is_finite()
                || !ramp.phase_end.is_finite()
                || ramp.phase_start < 0.0
                || ramp.phase_end > 1.0
                || ramp.phase_start > ramp.phase_end
            {
                return Err(NativeError::Automation(AutomationError::InvalidNormalized));
            }
            for prior in &ramps[..index] {
                if prior.id == ramp.id && ramp.start_offset < prior.end_offset {
                    return Err(NativeError::Automation(AutomationError::OverlappingRamp));
                }
            }
            previous_start = ramp.start_offset;
        }
        Ok(())
    }

    fn apply_zero_frame_ramps(&mut self, ramps: &[TimedAutomationRamp], fixed_slots: bool) {
        for ramp in ramps {
            let Some(descriptor) = self.parameter_for_id(ramp.id, fixed_slots).copied() else {
                continue;
            };
            apply_parameter_normalized(
                &mut self.plan,
                &self.host_parameters,
                &mut self.current_parameter_values,
                descriptor,
                ramp.evaluate_at(ramp.end_offset),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parameters::graph_parameter_id;
    use manifold_core::events::{EventKind, TimedEvent};
    use manifold_core::graph::{Connection, GraphDescription, NodeKind, NodeSpec};
    use manifold_core::io::{AudioBus, InputBinding, InputChannel, IoLayout, OutputChannel};

    fn gain_graph() -> GraphDescription {
        GraphDescription {
            nodes: vec![
                NodeSpec {
                    id: 1,
                    kind: NodeKind::InputRaw,
                },
                NodeSpec {
                    id: 2,
                    kind: NodeKind::Gain { gain: 0.0 },
                },
                NodeSpec {
                    id: 3,
                    kind: NodeKind::Output,
                },
            ],
            connections: vec![
                Connection {
                    from: 1,
                    to: 2,
                    input_port: 0,
                    output_port: 0,
                },
                Connection {
                    from: 2,
                    to: 3,
                    input_port: 0,
                    output_port: 0,
                },
            ],
        }
    }

    fn gain_processor(sample_rate: f32, max_frames: usize, max_physical: f32) -> NativeProcessor {
        let mut processor =
            NativeProcessor::prepare(&gain_graph(), sample_rate, max_frames).unwrap();
        processor.host_parameters = vec![HostParameter::new(2, 0, 0.0, max_physical, false, 0.0)];
        processor.current_parameter_values = vec![0.0];
        processor
    }

    fn render_gain_ramp(curve: AutomationRampCurve, end_offset: usize) -> (Vec<f32>, Vec<f32>) {
        let frames = 1024;
        let mut processor = gain_processor(2.0, frames, 1.0);
        let input = vec![1.0f32; frames];
        let mut left = vec![0.0f32; frames];
        let mut right = vec![0.0f32; frames];
        let ramp =
            TimedAutomationRamp::new(0, end_offset, graph_parameter_id(2, 0), 0.0, 1.0, curve);
        processor
            .process_ramped_automation(
                AudioBlock {
                    main: Some([&input, &input]),
                    sidechain: None,
                    output: [&mut left, &mut right],
                    events: &[],
                },
                &[ramp],
                AutomationRampResolution::SampleAccurate,
            )
            .unwrap();
        (left, right)
    }

    fn max_adjacent_step(samples: &[f32]) -> f32 {
        samples
            .windows(2)
            .map(|pair| (pair[1] - pair[0]).abs())
            .fold(0.0, f32::max)
    }

    #[test]
    fn ramped_gain_sweep_is_zipper_free_and_matches_analytical_curves() {
        let frames = 1024;
        for curve in [
            AutomationRampCurve::Linear,
            AutomationRampCurve::Exp,
            AutomationRampCurve::SCurve,
        ] {
            let (left, right) = render_gain_ramp(curve, frames);
            assert_eq!(left, right);
            let step = max_adjacent_step(&left);
            assert!(step < 0.005, "{curve:?} sweep step {step} must stay smooth");
            for (offset, &sample) in left.iter().enumerate() {
                let expected = (curve.evaluate(offset as f64 / frames as f64)) as f32;
                assert!(
                    (sample - expected).abs() < 1e-5,
                    "{curve:?} sample {offset}: {sample} != {expected}"
                );
            }
        }

        let (stepped, _) = render_gain_ramp(AutomationRampCurve::Step, 512);
        assert_eq!(stepped[..512], [0.0f32; 512]);
        assert_eq!(stepped[512..], [1.0f32; 512]);
        assert!(max_adjacent_step(&stepped) > 0.9);
    }

    fn ramp_graph() -> GraphDescription {
        GraphDescription {
            nodes: vec![
                NodeSpec {
                    id: 1,
                    kind: NodeKind::InputRaw,
                },
                NodeSpec {
                    id: 2,
                    kind: NodeKind::Gain { gain: 0.25 },
                },
                NodeSpec {
                    id: 3,
                    kind: NodeKind::Svf,
                },
                NodeSpec {
                    id: 4,
                    kind: NodeKind::Output,
                },
            ],
            connections: vec![
                Connection {
                    from: 1,
                    to: 2,
                    input_port: 0,
                    output_port: 0,
                },
                Connection {
                    from: 2,
                    to: 3,
                    input_port: 0,
                    output_port: 0,
                },
                Connection {
                    from: 3,
                    to: 4,
                    input_port: 0,
                    output_port: 0,
                },
            ],
        }
    }

    fn ramp_processor(max_frames: usize) -> NativeProcessor {
        let mut processor = NativeProcessor::prepare(&ramp_graph(), 48_000.0, max_frames).unwrap();
        processor.host_parameters = vec![
            HostParameter::new(2, 0, 0.0, 8.0, false, 0.25),
            HostParameter::new(3, 1, 20.0, 20_000.0, false, 1000.0),
        ];
        processor.current_parameter_values = vec![0.25, 1000.0];
        processor
    }

    fn partition_signal() -> Vec<f32> {
        (0..512)
            .map(|index| ((index as f32) * 0.13).sin() * 0.5)
            .collect()
    }

    fn render_partition(curve: AutomationRampCurve, blocks: &[usize]) -> (Vec<f32>, f32, f32) {
        let input = partition_signal();
        let mut processor = ramp_processor(512);
        let mut output = vec![0.0f32; 512];
        let mut block_start = 0u64;
        for &frames in blocks {
            let start = block_start as usize;
            let block_input = &input[start..start + frames];
            let mut left = vec![0.0f32; frames];
            let mut right = vec![0.0f32; frames];
            let mut ramps = [
                TimedAutomationRamp::slice_for_block(
                    0,
                    512,
                    0.0,
                    1.0,
                    curve,
                    graph_parameter_id(2, 0),
                    block_start,
                    frames,
                ),
                TimedAutomationRamp::slice_for_block(
                    0,
                    512,
                    0.25,
                    0.75,
                    curve,
                    graph_parameter_id(3, 1),
                    block_start,
                    frames,
                ),
            ]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>();
            ramps.sort_by_key(|ramp| ramp.start_offset);
            processor
                .process_ramped_automation(
                    AudioBlock {
                        main: Some([block_input, block_input]),
                        sidechain: None,
                        output: [&mut left, &mut right],
                        events: &[],
                    },
                    &ramps,
                    AutomationRampResolution::SampleAccurate,
                )
                .unwrap();
            output[start..start + frames].copy_from_slice(&left);
            assert_eq!(left, right);
            block_start += frames as u64;
        }
        assert_eq!(block_start, 512);
        (
            output,
            processor.node_parameter_target(2_u32.into(), 0).unwrap(),
            processor.node_parameter_target(3_u32.into(), 1).unwrap(),
        )
    }

    #[test]
    fn irregular_block_partitions_are_bit_exact_for_all_curves() {
        let partitions: Vec<Vec<usize>> =
            vec![vec![512], vec![17, 64, 113, 29, 128, 161], vec![1; 512]];
        for curve in [
            AutomationRampCurve::Step,
            AutomationRampCurve::Linear,
            AutomationRampCurve::Exp,
            AutomationRampCurve::SCurve,
        ] {
            let reference = render_partition(curve, &partitions[0]);
            for partition in &partitions[1..] {
                let candidate = render_partition(curve, partition);
                assert_eq!(
                    candidate.0, reference.0,
                    "{curve:?} partition {partition:?} diverged from single block"
                );
                assert_eq!(candidate.1, reference.1);
                assert_eq!(candidate.2, reference.2);
            }
            assert!((reference.1 - 8.0).abs() < 1e-5);
            let expected_cutoff = 20.0 + 0.75 * (20_000.0 - 20.0);
            assert!((reference.2 - expected_cutoff).abs() < 1e-2);
        }
    }

    fn io_graph_and_layout() -> (GraphDescription, IoLayout) {
        let graph = GraphDescription {
            nodes: vec![
                NodeSpec {
                    id: 1,
                    kind: NodeKind::InputRaw,
                },
                NodeSpec {
                    id: 2,
                    kind: NodeKind::Gain { gain: 0.0 },
                },
                NodeSpec {
                    id: 3,
                    kind: NodeKind::Svf,
                },
                NodeSpec {
                    id: 4,
                    kind: NodeKind::Sum2 {
                        gain_a: 1.0,
                        gain_b: 1.0,
                    },
                },
                NodeSpec {
                    id: 5,
                    kind: NodeKind::VoiceSynth,
                },
                NodeSpec {
                    id: 6,
                    kind: NodeKind::Output,
                },
            ],
            connections: vec![
                Connection {
                    from: 1,
                    to: 2,
                    input_port: 0,
                    output_port: 0,
                },
                Connection {
                    from: 2,
                    to: 3,
                    input_port: 0,
                    output_port: 0,
                },
                Connection {
                    from: 3,
                    to: 4,
                    input_port: 0,
                    output_port: 0,
                },
                Connection {
                    from: 5,
                    to: 4,
                    input_port: 1,
                    output_port: 0,
                },
                Connection {
                    from: 4,
                    to: 6,
                    input_port: 0,
                    output_port: 0,
                },
            ],
        };
        let layout = IoLayout {
            version: 1,
            inputs: vec![AudioBus {
                id: "main".into(),
                name: "Main".into(),
                channels: 2,
                optional: false,
            }],
            outputs: vec![AudioBus {
                id: "out".into(),
                name: "Out".into(),
                channels: 2,
                optional: false,
            }],
            input_bindings: vec![InputBinding {
                node: 1,
                channels: [
                    Some(InputChannel { bus: 0, channel: 0 }),
                    Some(InputChannel { bus: 0, channel: 1 }),
                ],
            }],
            output_bindings: vec![
                Some(OutputChannel {
                    node: 4,
                    port: 0,
                    channel: 0,
                }),
                Some(OutputChannel {
                    node: 4,
                    port: 0,
                    channel: 1,
                }),
            ],
        };
        (graph, layout)
    }

    fn io_processor(layout: &IoLayout, max_frames: usize) -> NativeProcessor {
        let (graph, _) = io_graph_and_layout();
        let mut processor =
            NativeProcessor::prepare_with_io(&graph, layout, 48_000.0, max_frames, false).unwrap();
        processor.host_parameters = vec![
            HostParameter::new(2, 0, 0.0, 1.0, false, 0.0),
            HostParameter::new(3, 1, 20.0, 20_000.0, false, 1000.0),
        ];
        processor.current_parameter_values = vec![0.0, 1000.0];
        processor
    }

    fn run_io_ramps(
        processor: &mut NativeProcessor,
        frames: usize,
        events: &[TimedEvent],
        ramps: &[TimedAutomationRamp],
    ) -> (Vec<f32>, Vec<f32>) {
        let in_left: Vec<f32> = (0..frames)
            .map(|index| ((index as f32) * 0.17).sin() * 0.5)
            .collect();
        let in_right: Vec<f32> = in_left.iter().map(|sample| sample * 0.5).collect();
        let in_channels = [in_left.as_slice(), in_right.as_slice()];
        let inputs = [InputBus {
            channels: &in_channels,
        }];
        let mut out_left = vec![0.0f32; frames];
        let mut out_right = vec![0.0f32; frames];
        {
            let mut out_channels = [out_left.as_mut_slice(), out_right.as_mut_slice()];
            let mut outputs = [OutputBus {
                channels: &mut out_channels,
            }];
            processor
                .process_io_ramped_automation(
                    &inputs,
                    &mut outputs,
                    frames,
                    events,
                    ramps,
                    AutomationRampResolution::SampleAccurate,
                )
                .unwrap();
        }
        (out_left, out_right)
    }

    #[test]
    fn io_ramps_combine_with_timed_midi_and_match_stepped_automation() {
        let frames = 80usize;
        let (_, layout) = io_graph_and_layout();
        let gain_ramp = TimedAutomationRamp::new(
            0,
            frames,
            graph_parameter_id(2, 0),
            0.0,
            1.0,
            AutomationRampCurve::Linear,
        );
        let cutoff_ramp = TimedAutomationRamp::new(
            8,
            72,
            graph_parameter_id(3, 1),
            0.2,
            0.8,
            AutomationRampCurve::Exp,
        );
        let ramps = [gain_ramp, cutoff_ramp];
        let event = TimedEvent {
            offset: 40,
            node: 5,
            kind: EventKind::NoteOn {
                channel: 0,
                note: 60,
                velocity: 100,
            },
        };
        let mut processor = io_processor(&layout, 96);
        let (left, right) = run_io_ramps(&mut processor, frames, &[event], &ramps);

        let mut stepped = io_processor(&layout, 96);
        let mut points = Vec::new();
        for offset in 0..frames {
            points.push(crate::parameters::TimedAutomation {
                offset,
                id: graph_parameter_id(2, 0),
                normalized: gain_ramp.evaluate_at(offset),
            });
            if (8..=72).contains(&offset) {
                points.push(crate::parameters::TimedAutomation {
                    offset,
                    id: graph_parameter_id(3, 1),
                    normalized: cutoff_ramp.evaluate_at(offset),
                });
            }
        }
        let (stepped_left, stepped_right) = run_stepped_io(&mut stepped, frames, &[event], &points);
        assert_eq!(left, stepped_left);
        assert_eq!(right, stepped_right);

        let mut control = io_processor(&layout, 96);
        let (dry_left, dry_right) = run_io_ramps(&mut control, frames, &[], &ramps);
        assert_eq!(left[..40], dry_left[..40]);
        assert_eq!(right[..40], dry_right[..40]);
        assert!(
            left[40..]
                .iter()
                .zip(&dry_left[40..])
                .any(|(with, without)| (with - without).abs() > 1e-6)
        );
        assert!(
            right[40..]
                .iter()
                .zip(&dry_right[40..])
                .any(|(with, without)| (with - without).abs() > 1e-6)
        );
    }

    fn run_stepped_io(
        processor: &mut NativeProcessor,
        frames: usize,
        events: &[TimedEvent],
        points: &[crate::parameters::TimedAutomation],
    ) -> (Vec<f32>, Vec<f32>) {
        let in_left: Vec<f32> = (0..frames)
            .map(|index| ((index as f32) * 0.17).sin() * 0.5)
            .collect();
        let in_right: Vec<f32> = in_left.iter().map(|sample| sample * 0.5).collect();
        let in_channels = [in_left.as_slice(), in_right.as_slice()];
        let inputs = [InputBus {
            channels: &in_channels,
        }];
        let mut out_left = vec![0.0f32; frames];
        let mut out_right = vec![0.0f32; frames];
        {
            let mut out_channels = [out_left.as_mut_slice(), out_right.as_mut_slice()];
            let mut outputs = [OutputBus {
                channels: &mut out_channels,
            }];
            processor
                .process_io_automated(&inputs, &mut outputs, frames, events, points)
                .unwrap();
        }
        (out_left, out_right)
    }

    fn assert_rejected(
        processor: &mut NativeProcessor,
        ramps: &[TimedAutomationRamp],
        expected: AutomationError,
    ) {
        let frames = 32usize;
        let gain_before = processor.node_parameter_target(2_u32.into(), 0);
        let cutoff_before = processor.node_parameter_target(3_u32.into(), 1);
        let current_before = processor.current_parameter_values().to_vec();
        let input = vec![1.0f32; frames];
        let mut left = vec![9.0f32; frames];
        let mut right = vec![9.0f32; frames];
        let result = processor.process_ramped_automation(
            AudioBlock {
                main: Some([&input, &input]),
                sidechain: None,
                output: [&mut left, &mut right],
                events: &[],
            },
            ramps,
            AutomationRampResolution::SampleAccurate,
        );
        assert_eq!(result, Err(NativeError::Automation(expected)));
        assert_eq!(left, vec![9.0f32; frames]);
        assert_eq!(right, vec![9.0f32; frames]);
        assert_eq!(
            processor.node_parameter_target(2_u32.into(), 0),
            gain_before
        );
        assert_eq!(
            processor.node_parameter_target(3_u32.into(), 1),
            cutoff_before
        );
        assert_eq!(
            processor.current_parameter_values(),
            current_before.as_slice()
        );
    }

    #[test]
    fn invalid_ramps_fail_closed_without_touching_state_or_output() {
        let mut processor = ramp_processor(32);
        let gain = graph_parameter_id(2, 0);
        let cutoff = graph_parameter_id(3, 1);

        let gain_valid =
            TimedAutomationRamp::new(0, 16, gain, 0.0, 1.0, AutomationRampCurve::Linear);
        let unsorted = [
            TimedAutomationRamp::new(8, 16, gain, 0.0, 1.0, AutomationRampCurve::Linear),
            TimedAutomationRamp::new(0, 4, cutoff, 0.2, 0.4, AutomationRampCurve::Linear),
        ];
        assert_rejected(&mut processor, &unsorted, AutomationError::Unsorted);

        assert_rejected(
            &mut processor,
            &[TimedAutomationRamp::new(
                10,
                5,
                gain,
                0.0,
                1.0,
                AutomationRampCurve::Linear,
            )],
            AutomationError::OffsetOutOfRange,
        );
        assert_rejected(
            &mut processor,
            &[TimedAutomationRamp::new(
                0,
                33,
                gain,
                0.0,
                1.0,
                AutomationRampCurve::Linear,
            )],
            AutomationError::OffsetOutOfRange,
        );
        assert_rejected(
            &mut processor,
            &[TimedAutomationRamp::new(
                32,
                32,
                gain,
                0.0,
                1.0,
                AutomationRampCurve::Linear,
            )],
            AutomationError::OffsetOutOfRange,
        );
        assert_rejected(
            &mut processor,
            &[TimedAutomationRamp::new(
                0,
                16,
                999,
                0.0,
                1.0,
                AutomationRampCurve::Linear,
            )],
            AutomationError::UnknownParameter,
        );
        for (start, end) in [
            (f32::NAN, 1.0),
            (0.0, f32::NAN),
            (-0.1, 1.0),
            (0.0, 1.1),
            (0.0, f32::INFINITY),
        ] {
            assert_rejected(
                &mut processor,
                &[TimedAutomationRamp::new(
                    0,
                    16,
                    gain,
                    start,
                    end,
                    AutomationRampCurve::Linear,
                )],
                AutomationError::InvalidNormalized,
            );
        }
        let mut bad_phase = gain_valid;
        bad_phase.phase_start = 0.7;
        bad_phase.phase_end = 0.3;
        assert_rejected(
            &mut processor,
            &[bad_phase],
            AutomationError::InvalidNormalized,
        );
        let mut bad_phase_end = gain_valid;
        bad_phase_end.phase_end = 1.2;
        assert_rejected(
            &mut processor,
            &[bad_phase_end],
            AutomationError::InvalidNormalized,
        );

        let overlap = [
            TimedAutomationRamp::new(0, 16, gain, 0.0, 1.0, AutomationRampCurve::Linear),
            TimedAutomationRamp::new(8, 24, gain, 0.5, 1.0, AutomationRampCurve::Linear),
        ];
        assert_rejected(&mut processor, &overlap, AutomationError::OverlappingRamp);

        let all_or_nothing = [
            gain_valid,
            TimedAutomationRamp::new(4, 8, 999, 0.0, 1.0, AutomationRampCurve::Linear),
        ];
        assert_rejected(
            &mut processor,
            &all_or_nothing,
            AutomationError::UnknownParameter,
        );

        let too_many = vec![gain_valid; MAX_AUTOMATION_POINTS + 1];
        assert_rejected(&mut processor, &too_many, AutomationError::TooManyEvents);
    }

    #[test]
    fn zero_frame_flush_and_discrete_ramps_apply_final_values() {
        let mut processor = ramp_processor(16);
        processor
            .host_parameters
            .push(HostParameter::new(3, 0, 0.0, 3.0, true, 0.0));
        processor.current_parameter_values.push(0.0);
        let ramps = [
            TimedAutomationRamp::new(
                0,
                0,
                graph_parameter_id(2, 0),
                0.0,
                0.75,
                AutomationRampCurve::Linear,
            ),
            TimedAutomationRamp::new(
                0,
                0,
                graph_parameter_id(3, 0),
                0.0,
                0.5,
                AutomationRampCurve::Linear,
            ),
        ];
        let mut empty_left: [f32; 0] = [];
        let mut empty_right: [f32; 0] = [];
        processor
            .process_ramped_automation(
                AudioBlock {
                    main: None,
                    sidechain: None,
                    output: [&mut empty_left, &mut empty_right],
                    events: &[],
                },
                &ramps,
                AutomationRampResolution::SampleAccurate,
            )
            .unwrap();
        assert_eq!(processor.node_parameter_target(2_u32.into(), 0), Some(6.0));
        assert_eq!(processor.node_parameter_target(3_u32.into(), 0), Some(2.0));
    }

    #[test]
    fn host_slots_and_subblock_resolution_render_expected_ramps() {
        let frames = 64usize;
        let mut processor = gain_processor(2.0, frames, 1.0);
        processor.slot_bindings.insert(7, graph_parameter_id(2, 0));
        let input = vec![1.0f32; frames];
        let mut left = vec![0.0f32; frames];
        let mut right = vec![0.0f32; frames];
        let ramp = TimedAutomationRamp::new(
            0,
            frames,
            u64::from(HOST_SLOT_BASE) + 7,
            0.0,
            1.0,
            AutomationRampCurve::Linear,
        );
        processor
            .process_host_ramped_automation(
                AudioBlock {
                    main: Some([&input, &input]),
                    sidechain: None,
                    output: [&mut left, &mut right],
                    events: &[],
                },
                &[ramp],
                AutomationRampResolution::SubBlock(16),
            )
            .unwrap();
        assert_eq!(left[0], 0.0);
        assert_eq!(left[1], 0.0);
        assert!((left[16] - 16.0 / 64.0).abs() < 1e-5);
        assert_eq!(left[17], left[16]);
        assert!((left[32] - 32.0 / 64.0).abs() < 1e-5);
        assert_eq!(left[63], left[48]);
        assert_eq!(processor.node_parameter_target(2_u32.into(), 0), Some(1.0));
    }

    #[test]
    fn parallel_io_ramped_automation_matches_sequential_with_events() {
        let frames = 80usize;
        let (_, layout) = io_graph_and_layout();
        let ramps = [
            TimedAutomationRamp::new(
                0,
                frames,
                graph_parameter_id(2, 0),
                0.0,
                1.0,
                AutomationRampCurve::Linear,
            ),
            TimedAutomationRamp::new(
                8,
                72,
                graph_parameter_id(3, 1),
                0.2,
                0.8,
                AutomationRampCurve::Exp,
            ),
        ];
        let event = TimedEvent {
            offset: 40,
            node: 5,
            kind: EventKind::NoteOn {
                channel: 0,
                note: 60,
                velocity: 100,
            },
        };
        let in_left: Vec<f32> = (0..frames)
            .map(|index| ((index as f32) * 0.17).sin() * 0.5)
            .collect();
        let in_right: Vec<f32> = in_left.iter().map(|sample| sample * 0.5).collect();
        let render = |pool: Option<&AudioWorkerPool>| {
            let mut processor = io_processor(&layout, 128);
            let in_channels = [in_left.as_slice(), in_right.as_slice()];
            let inputs = [InputBus {
                channels: &in_channels,
            }];
            let mut out_left = vec![0.0f32; frames];
            let mut out_right = vec![0.0f32; frames];
            {
                let mut out_channels = [out_left.as_mut_slice(), out_right.as_mut_slice()];
                let mut outputs = [OutputBus {
                    channels: &mut out_channels,
                }];
                let resolution = AutomationRampResolution::SubBlock(8);
                match pool {
                    Some(pool) => processor
                        .process_io_ramped_automation_parallel(
                            pool,
                            &inputs,
                            &mut outputs,
                            frames,
                            &[event],
                            &ramps,
                            resolution,
                        )
                        .unwrap(),
                    None => processor
                        .process_io_ramped_automation(
                            &inputs,
                            &mut outputs,
                            frames,
                            &[event],
                            &ramps,
                            resolution,
                        )
                        .unwrap(),
                }
            }
            (out_left, out_right)
        };
        let pool = AudioWorkerPool::new(2);
        assert_eq!(render(None), render(Some(&pool)));
    }

    #[test]
    fn ramped_automation_preserves_midi_output_across_spans_and_subblock_is_block_size_invariant() {
        // 1. Multi-span ramped processing accumulates MidiOutput with exact block-relative offsets
        //    in both serial and parallel paths.
        let midi_graph = manifold_core::graph::GraphDescription {
            nodes: vec![
                manifold_core::graph::NodeSpec {
                    id: 1,
                    kind: manifold_core::graph::NodeKind::InputRaw,
                },
                manifold_core::graph::NodeSpec {
                    id: 2,
                    kind: manifold_core::graph::NodeKind::Gain { gain: 1.0 },
                },
                manifold_core::graph::NodeSpec {
                    id: 3,
                    kind: manifold_core::graph::NodeKind::Output,
                },
                manifold_core::graph::NodeSpec {
                    id: 4,
                    kind: manifold_core::graph::NodeKind::MidiInput,
                },
                manifold_core::graph::NodeSpec {
                    id: 5,
                    kind: manifold_core::graph::NodeKind::MidiOutput,
                },
            ],
            connections: vec![
                manifold_core::graph::Connection {
                    from: 1,
                    output_port: 0,
                    to: 2,
                    input_port: 0,
                },
                manifold_core::graph::Connection {
                    from: 2,
                    output_port: 0,
                    to: 3,
                    input_port: 0,
                },
                manifold_core::graph::Connection {
                    from: 4,
                    output_port: 0,
                    to: 5,
                    input_port: 0,
                },
            ],
        };
        let events = [
            TimedEvent {
                offset: 10,
                node: 4,
                kind: EventKind::NoteOn {
                    channel: 0,
                    note: 60,
                    velocity: 100,
                },
            },
            TimedEvent {
                offset: 90,
                node: 4,
                kind: EventKind::NoteOff {
                    channel: 0,
                    note: 60,
                },
            },
        ];
        let ramp = [TimedAutomationRamp::new(
            0,
            128,
            graph_parameter_id(2, 0),
            0.2,
            0.9,
            AutomationRampCurve::Linear,
        )];
        let input = [0.25f32; 128];
        let pool = AudioWorkerPool::new(2);
        let run = |use_pool: bool| {
            let mut proc = NativeProcessor::prepare(&midi_graph, 48_000.0, 128).unwrap();
            proc.host_parameters = vec![HostParameter::new(2, 0, 0.0, 1.0, false, 1.0)];
            proc.current_parameter_values = vec![1.0];
            let mut out_l = [0.0f32; 128];
            let mut out_r = [0.0f32; 128];
            let block = AudioBlock {
                main: Some([&input, &input]),
                sidechain: None,
                output: [&mut out_l, &mut out_r],
                events: &events,
            };
            if use_pool {
                proc.process_ramped_automation_parallel(
                    &pool,
                    block,
                    &ramp,
                    AutomationRampResolution::SubBlock(32),
                )
                .unwrap();
            } else {
                proc.process_ramped_automation(
                    block,
                    &ramp,
                    AutomationRampResolution::SubBlock(32),
                )
                .unwrap();
            }
            proc.midi_output_events().to_vec()
        };
        let serial_midi = run(false);
        let parallel_midi = run(true);
        assert_eq!(serial_midi, parallel_midi);
        assert_eq!(serial_midi.len(), 2);
        assert_eq!(serial_midi[0].offset, 10);
        assert_eq!(serial_midi[1].offset, 90);

        // 2. Non-aligned SubBlock(32) ramp starting at frame 5 produces bit-identical PCM
        //    regardless of block partitioning (64-frame blocks vs 128-frame blocks).
        let render_blocks = |block_frames: usize| {
            let mut proc = NativeProcessor::prepare(&midi_graph, 48_000.0, 256).unwrap();
            proc.host_parameters = vec![HostParameter::new(2, 0, 0.0, 1.0, false, 1.0)];
            proc.current_parameter_values = vec![1.0];
            let total = 256usize;
            let src = vec![0.5f32; total];
            let mut out_l = vec![0.0f32; total];
            let mut out_r = vec![0.0f32; total];
            let mut pos = 0usize;
            while pos < total {
                let len = block_frames.min(total - pos);
                let sliced = TimedAutomationRamp::slice_for_block(
                    5,
                    220,
                    0.1,
                    0.9,
                    AutomationRampCurve::Linear,
                    graph_parameter_id(2, 0),
                    pos as u64,
                    len,
                );
                let ramps: &[TimedAutomationRamp] = sliced.as_slice();
                proc.process_ramped_automation(
                    AudioBlock {
                        main: Some([&src[pos..pos + len], &src[pos..pos + len]]),
                        sidechain: None,
                        output: [&mut out_l[pos..pos + len], &mut out_r[pos..pos + len]],
                        events: &[],
                    },
                    ramps,
                    AutomationRampResolution::SubBlock(32),
                )
                .unwrap();
                pos += len;
            }
            out_l
        };
        assert_eq!(render_blocks(64), render_blocks(128));
    }
}
