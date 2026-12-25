//! AU events name a target and a duration in sample frames. Carry the original
//! endpoints and elapsed frame count across callbacks so block size never
//! changes the slope. HostParameter uses an affine normalization for continuous
//! controls, so linear normalized interpolation is linear in AU units as well.
use super::{
    HOST_SLOT_BASE, HostParameter, ManifoldAuv3ParamEvent, stable_offset_sort, to_normalized,
};
use manifold_native::parameters::{AutomationRampCurve, TimedAutomationRamp};
use manifold_plugin_host::MAX_AUTOMATION;
use std::collections::BTreeMap;

#[derive(Clone, Copy)]
struct Edit {
    offset: usize,
    index: usize,
    id: u64,
    target: f32,
    duration: u32,
}

struct Running {
    edit: Edit,
    from: f32,
    elapsed: u32,
}

impl Running {
    /// Emit the part owned by this ramp up to the next edit or callback edge.
    /// A later edit at the same sample owns that sample.
    fn advance(
        &mut self,
        until: usize,
        base: &mut [f32],
        spans: &mut Vec<TimedAutomationRamp>,
    ) -> bool {
        let edit = self.edit;
        let remaining = edit.duration - self.elapsed;
        let frames = (until - edit.offset).min(remaining as usize);
        if frames > 0 {
            let end = edit.offset + frames;
            let mut span = TimedAutomationRamp::new(
                edit.offset,
                end,
                edit.id,
                self.from,
                edit.target,
                AutomationRampCurve::Linear,
            );
            span.phase_start = f64::from(self.elapsed) / f64::from(edit.duration);
            self.elapsed += frames as u32;
            span.phase_end = f64::from(self.elapsed) / f64::from(edit.duration);
            base[edit.index] = span.evaluate_at(end);
            spans.push(span);
        }
        self.edit.offset = 0;
        self.elapsed < edit.duration
    }
}

#[derive(Default)]
pub(super) struct Queue {
    edits: Vec<Edit>,
    active: Vec<Running>,
    pub(super) spans: Vec<TimedAutomationRamp>,
}

impl Queue {
    pub(super) fn prepare(parameters: usize) -> Self {
        Self {
            edits: Vec::with_capacity(MAX_AUTOMATION),
            active: Vec::with_capacity(parameters.min(MAX_AUTOMATION)),
            spans: Vec::with_capacity(MAX_AUTOMATION),
        }
    }

    pub(super) fn clear(&mut self) {
        self.active.clear();
        self.spans.clear();
    }

    pub(super) fn cancel(&mut self, index: usize) {
        self.active.retain(|r| r.edit.index != index);
    }

    pub(super) fn active(&self) -> bool {
        !self.active.is_empty()
    }

    /// One segment per carried ramp plus at most one per event. Check admission
    /// before changing any ramp history. All storage was reserved at prepare.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn schedule(
        &mut self,
        frames: usize,
        events: &[ManifoldAuv3ParamEvent],
        durations: &[u32],
        slots: &BTreeMap<usize, Option<usize>>,
        params: &[HostParameter],
        base: &mut [f32],
    ) -> Option<()> {
        if frames == 0
            || events.len() > self.edits.capacity()
            || self.active.capacity() < base.len().min(MAX_AUTOMATION)
            || self.spans.capacity() < MAX_AUTOMATION
            || events.len() > MAX_AUTOMATION.saturating_sub(self.active.len())
            || (!durations.is_empty() && durations.len() != events.len())
        {
            return None;
        }
        self.edits.clear();
        self.spans.clear();
        for (i, event) in events.iter().enumerate() {
            let slot = event.address as usize;
            let Some(index) = slots.get(&slot).copied().flatten() else {
                continue;
            };
            let desc = params[index];
            let Some(target) = to_normalized(Some(desc), event.value) else {
                continue;
            };
            let duration = if desc.discrete {
                0
            } else {
                durations.get(i).copied().unwrap_or(0)
            };
            self.edits.push(Edit {
                offset: (event.sample_offset as usize).min(frames - 1),
                index,
                id: u64::from(HOST_SLOT_BASE) + event.address,
                target,
                duration,
            });
        }
        stable_offset_sort(&mut self.edits, |e| e.offset);
        for &edit in &self.edits {
            if let Some(pos) = self.active.iter().position(|r| r.edit.index == edit.index) {
                self.active
                    .swap_remove(pos)
                    .advance(edit.offset, base, &mut self.spans);
            }
            if edit.duration == 0 {
                self.spans.push(TimedAutomationRamp::new(
                    edit.offset,
                    edit.offset,
                    edit.id,
                    edit.target,
                    edit.target,
                    AutomationRampCurve::Step,
                ));
                base[edit.index] = edit.target;
            } else {
                self.active.push(Running {
                    edit,
                    from: base[edit.index],
                    elapsed: 0,
                });
            }
        }
        self.active
            .retain_mut(|r| r.advance(frames, base, &mut self.spans));
        stable_offset_sort(&mut self.spans, |s| s.start_offset);
        Some(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ManifoldAuv3, manifold_auv3_render, manifold_auv3_render_v2};
    use std::ptr::{null, null_mut};

    fn point(sample_offset: u32, value: f32) -> ManifoldAuv3ParamEvent {
        ManifoldAuv3ParamEvent {
            sample_offset,
            address: 9,
            value,
        }
    }

    fn gain_processor(explicit: bool) -> Box<ManifoldAuv3> {
        let mut doc = serde_json::json!({
            "format":"manifold.project",
            "schemaVersion":1,
            "projectId":"manifold.graph-workspace",
            "hostBindings":[{"slot":9,"nodeId":4,"id":0}],
            "signal":{
                "inputs":2,"outputs":2,"inputSource":"external",
                "nodes":[{"id":1,"type":"input.raw"},{"id":3,"type":"output"},{"id":4,"type":"gain","a":0.7}],
                "connections":[{"from":1,"to":4,"inputPort":0},{"from":4,"to":3,"inputPort":0}],
                "initialParameters":[{"nodeId":4,"id":0,"value":0.25}]
            }
        });
        if explicit {
            doc["signal"]["io"] = serde_json::json!({
                "version":1,
                "inputs":[{"id":"main","name":"Main","channels":2,"optional":false}],
                "outputs":[{"id":"out","name":"Out","channels":2,"optional":false}],
                "inputBindings":[{"nodeId":1,"channels":[{"bus":0,"channel":0},{"bus":0,"channel":1}]}],
                "outputBindings":[{"nodeId":4,"outputPort":0,"channel":0},{"nodeId":4,"outputPort":0,"channel":1}]
            });
        }
        let mut instance = ManifoldAuv3::from_initial_bytes(serde_json::to_vec(&doc).unwrap());
        assert!(instance.allocate(48000., 512));
        assert!((instance.param_get(9) - 0.25).abs() < 1e-6);
        instance
    }

    fn run(explicit: bool, blocks: &[usize], dense: bool) -> Vec<f32> {
        let mut inst = gain_processor(explicit);
        let mut samples = Vec::new();
        for &n in blocks {
            let mut l = vec![0.9f32; n];
            let mut r = vec![-0.5f32; n];
            let start = samples.len();
            let trace = |t: usize| 0.25 + 0.50 * t.saturating_sub(31).min(256) as f32 / 256.;
            let ok = if dense {
                let points = (0..n)
                    .map(|i| point(i as u32, trace(start + i)))
                    .collect::<Vec<_>>();
                manifold_auv3_render(
                    &mut *inst,
                    l.as_ptr(),
                    r.as_ptr(),
                    l.as_mut_ptr(),
                    r.as_mut_ptr(),
                    n as u32,
                    null(),
                    null(),
                    0,
                    points.as_ptr(),
                    n,
                    null_mut(),
                    0,
                    null_mut(),
                )
            } else {
                let at = start <= 31 && start + n > 31;
                let change = point(31usize.saturating_sub(start) as u32, 0.75);
                let ok = manifold_auv3_render_v2(
                    &mut *inst,
                    l.as_ptr(),
                    r.as_ptr(),
                    l.as_mut_ptr(),
                    r.as_mut_ptr(),
                    n as u32,
                    null(),
                    null(),
                    0,
                    &change,
                    usize::from(at),
                    &256,
                    null_mut(),
                    0,
                    null_mut(),
                );
                assert!(
                    (inst.param_get(9) - trace(start + n)).abs() < 1e-5,
                    "wrong endpoint at frame {}",
                    start + n
                );
                ok
            };
            assert!(ok);
            assert!(l.iter().all(|&v| v > 0.) && r.iter().all(|&v| v < 0.));
            samples.extend_from_slice(&l);
        }
        inst.deallocate();
        samples
    }

    #[test]
    fn v2_ramp_matches_v1_dense_points_across_unequal_in_place_callbacks() {
        for explicit in [false, true] {
            let partition = [64, 7, 88, 127, 1, 41];
            let rendered = run(explicit, &partition, false);
            for reference in [
                run(explicit, &partition, true),
                run(explicit, &[328], false),
            ] {
                for (i, (&a, b)) in rendered.iter().zip(reference).enumerate() {
                    assert!((a - b).abs() < 1e-6, "frame {i}, {a} vs {b}");
                }
            }
        }
    }

    #[test]
    fn interruption_starts_at_instantaneous_value_and_points_win_same_frame() {
        let mut inst = gain_processor(false);
        let mut left = [0.1; 64];
        let render = |inst: &mut ManifoldAuv3,
                      left: &mut [f32],
                      events: &[ManifoldAuv3ParamEvent],
                      durations: &[u32]| {
            manifold_auv3_render_v2(
                inst,
                left.as_ptr(),
                null(),
                left.as_mut_ptr(),
                null_mut(),
                left.len() as u32,
                null(),
                null(),
                0,
                events.as_ptr(),
                events.len(),
                durations.as_ptr(),
                null_mut(),
                0,
                null_mut(),
            )
        };
        assert!(render(&mut inst, &mut left, &[point(0, 0.75)], &[128]));
        assert!((inst.param_get(9) - 0.5).abs() < 1e-5);
        assert!(render(&mut inst, &mut left[..32], &[point(0, 0.25)], &[64]));
        assert!((inst.param_get(9) - 0.375).abs() < 1e-5);
        assert!(render(
            &mut inst,
            &mut left,
            &[point(12, 0.9), point(12, 0.125)],
            &[256, 0]
        ));
        assert!((inst.param_get(9) - 0.125).abs() < 1e-5);
        assert!(render(&mut inst, &mut left, &[], &[]));
        assert!((inst.param_get(9) - 0.125).abs() < 1e-5);
        inst.deallocate();
    }

    #[test]
    fn discrete_controls_step_and_rejected_batches_do_not_consume_duration() {
        let slots = BTreeMap::from([(9, Some(0))]);
        let mut p = HostParameter {
            id: 7,
            node: 3,
            local_id: 1,
            min: 0.,
            max: 4.,
            discrete: true,
            initial: 0.,
        };
        let mut q = Queue::prepare(1);
        let mut base = [0.];
        q.schedule(16, &[point(7, 2.2)], &[512], &slots, &[p], &mut base)
            .unwrap();
        assert!(!q.active());
        assert_eq!(q.spans[0].end_offset, 7);
        assert_eq!(base, [0.5]);
        p.discrete = false;
        q.schedule(8, &[point(0, 4.)], &[32], &slots, &[p], &mut base)
            .unwrap();
        let overflow = vec![point(0, 0.); MAX_AUTOMATION];
        assert!(
            q.schedule(8, &overflow, &[], &slots, &[p], &mut base)
                .is_none()
        );
        assert_eq!(base, [0.625]);
        q.schedule(8, &[], &[], &slots, &[p], &mut base).unwrap();
        assert_eq!(base, [0.75]);
        q.clear();
        assert!(!q.active());
    }
}
