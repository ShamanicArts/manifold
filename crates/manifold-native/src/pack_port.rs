//! Native vocabulary for official pack nodes, spoken over the generic
//! `ExecutionPlan` port (`node_meter`, `apply_node_command`,
//! `export_node_resource`, `load_node_resource`, `share_node_resource`).
//!
//! `manifold-core` knows nothing about capture rings, loops, samples or
//! partial targets. Hosts (`NativeProcessor`, plug-ins, the JS host, tests)
//! use these names; each call is scoped by the capabilities the node's factory
//! declared, then crosses the same `CustomNode` port the browser drives.
//!
//! Real-time contract: the capture/loop reads, exports and the reserve-free
//! staging commands (`begin_prepared_capture_staging`, `cancel_capture_staging`)
//! are a bounded node lookup plus one virtual call: no locks, no allocation;
//! exports write into caller storage. Methods documented "control thread" may
//! allocate and must never run in a process callback.

use manifold_core::custom_node::NodeCapabilities;
use manifold_core::graph::{ExecutionPlan, NodeId};
use manifold_core::resource;
use manifold_node::protocol::looper::{
    CMD_BEGIN_STAGING, CMD_BEGIN_STAGING_GROW, CMD_CANCEL_STAGING, CMD_RESERVE_STAGING,
};
use manifold_node::protocol::partials::PartialSet;

// Capture/loop meter bands published by `manifold-pack-looper` nodes.
const METER_CAPTURE_LENGTH: usize = 10;
const METER_STABLE_LENGTH: usize = 11;
const METER_REVISION: usize = 12;
const METER_CAPACITY: usize = 13;
const METER_RETROSPECTIVE_WRITE: usize = 14;
const METER_STAGING_STATUS: usize = 15;
const METER_STAGED_LENGTH: usize = 16;
// Export slots of a capture ring: the live/stopped take, then the frozen window.
const SLOT_CAPTURE: u32 = 0;
const SLOT_STAGED: u32 = 1;
// PCM resource slot of a sample node that swaps sources live, keeping voices
// that still play the previous PCM (`manifold-pack-sampler`).
const SLOT_LIVE_PCM: u32 = 1;

/// Which nodes a loop read addresses: capture rings only, or loop layers too.
#[derive(Clone, Copy)]
enum Loops {
    Rings,
    RingsAndLayers,
}

impl Loops {
    fn admits(self, caps: NodeCapabilities) -> bool {
        caps.capture_ring || matches!(self, Self::RingsAndLayers) && caps.loop_layer
    }
}

fn frames(value: Option<f32>) -> Option<usize> {
    value
        .filter(|v| v.is_finite() && *v >= 0.0)
        .map(|v| v as usize)
}

fn loop_meter(plan: &ExecutionPlan, node: NodeId, band: usize, loops: Loops) -> Option<f32> {
    if !loops.admits(plan.node_capabilities(node)?) {
        return None;
    }
    plan.node_meter(node, band)
}

fn capture_command(plan: &mut ExecutionPlan, node: NodeId, opcode: u32, args: &[f32]) -> bool {
    plan.node_capabilities(node)
        .is_some_and(|caps| caps.capture_ring)
        && plan.apply_node_command(node, opcode, args)
}

fn export_stereo(
    plan: &ExecutionPlan,
    node: NodeId,
    slot: u32,
    start_frame: usize,
    output: &mut [f32],
    loops: Loops,
) -> usize {
    // An empty output would turn the export into a size probe.
    if output.len() < 2
        || !plan
            .node_capabilities(node)
            .is_some_and(|caps| loops.admits(caps))
    {
        return 0;
    }
    let Ok(start_frame) = u32::try_from(start_frame) else {
        return 0;
    };
    plan.export_node_resource(
        node,
        slot,
        resource::STEREO_PCM,
        start_frame,
        &mut [],
        output,
    )
    .map_or(0, |(_, written)| written / 2)
}

/// Capture, loop, sample and partial-target operations on official pack nodes.
pub trait PackPort {
    /// Committed take length (a loop layer's stable length); `None` while recording.
    fn capture_length(&self, node: NodeId) -> Option<usize>;
    fn stable_capture_length(&self, node: NodeId) -> Option<usize>;
    fn capture_revision(&self, node: NodeId) -> Option<u64>;
    fn capture_capacity(&self, node: NodeId) -> Option<usize>;
    /// `(write offset, ring capacity)` of a retrospective capture ring.
    fn retrospective_cursor(&self, node: NodeId) -> Option<(usize, usize)>;
    /// `None` when idle, `Some(false)` while copying, `Some(true)` when ready.
    fn capture_staging_status(&self, node: NodeId) -> Option<bool>;
    fn capture_staged_length(&self, node: NodeId) -> Option<usize>;
    /// Copy a stopped take (capture ring or loop layer) into caller storage.
    fn copy_capture_interleaved(
        &self,
        node: NodeId,
        start_frame: usize,
        output: &mut [f32],
    ) -> usize;
    fn copy_capture_staged_interleaved(
        &self,
        node: NodeId,
        start_frame: usize,
        output: &mut [f32],
    ) -> usize;
    /// Control thread: allocate callback-safe staging storage.
    fn reserve_capture_staging(&mut self, node: NodeId, frames: usize) -> bool;
    /// Control thread: freeze a window, growing staging if needed (`0` = whole take).
    fn begin_capture_staging(&mut self, node: NodeId, requested_frames: usize) -> bool;
    /// Audio thread: freeze a window inside reserved staging; never grows it.
    fn begin_prepared_capture_staging(&mut self, node: NodeId, requested_frames: usize) -> bool;
    fn cancel_capture_staging(&mut self, node: NodeId) -> bool;
    /// Control thread: bind `target` to `source`'s prepared PCM without copying.
    fn share_sample_region(&mut self, source: NodeId, target: NodeId) -> bool;
    /// Control thread: upload one partial-set target (`resource::PARTIAL_SET`).
    fn load_partials_target(&mut self, node: NodeId, target: u32, partials: PartialSet) -> bool;
    /// Control thread: publish interleaved stereo PCM to a sample node as a live
    /// source swap; voices still sounding keep the previous PCM.
    fn publish_sample(&mut self, node: NodeId, stereo: &[f32], source_rate: f32) -> bool;
    /// Control thread: copy a stopped take once and publish it to a sample node.
    fn publish_capture_to_instrument(&mut self, capture: NodeId, instrument: NodeId) -> bool;
}

impl PackPort for ExecutionPlan {
    fn capture_length(&self, node: NodeId) -> Option<usize> {
        frames(loop_meter(
            self,
            node,
            METER_CAPTURE_LENGTH,
            Loops::RingsAndLayers,
        ))
    }

    fn stable_capture_length(&self, node: NodeId) -> Option<usize> {
        frames(loop_meter(
            self,
            node,
            METER_STABLE_LENGTH,
            Loops::RingsAndLayers,
        ))
    }

    fn capture_revision(&self, node: NodeId) -> Option<u64> {
        frames(loop_meter(
            self,
            node,
            METER_REVISION,
            Loops::RingsAndLayers,
        ))
        .map(|v| v as u64)
    }

    fn capture_capacity(&self, node: NodeId) -> Option<usize> {
        frames(loop_meter(self, node, METER_CAPACITY, Loops::Rings))
    }

    fn retrospective_cursor(&self, node: NodeId) -> Option<(usize, usize)> {
        let write = frames(loop_meter(
            self,
            node,
            METER_RETROSPECTIVE_WRITE,
            Loops::Rings,
        ))?;
        Some((write, self.capture_capacity(node)?))
    }

    fn capture_staging_status(&self, node: NodeId) -> Option<bool> {
        match loop_meter(self, node, METER_STAGING_STATUS, Loops::Rings)? {
            status if status >= 2.0 => Some(true),
            status if status >= 1.0 => Some(false),
            _ => None,
        }
    }

    fn capture_staged_length(&self, node: NodeId) -> Option<usize> {
        frames(loop_meter(self, node, METER_STAGED_LENGTH, Loops::Rings))
    }

    fn copy_capture_interleaved(
        &self,
        node: NodeId,
        start_frame: usize,
        output: &mut [f32],
    ) -> usize {
        export_stereo(
            self,
            node,
            SLOT_CAPTURE,
            start_frame,
            output,
            Loops::RingsAndLayers,
        )
    }

    fn copy_capture_staged_interleaved(
        &self,
        node: NodeId,
        start_frame: usize,
        output: &mut [f32],
    ) -> usize {
        export_stereo(self, node, SLOT_STAGED, start_frame, output, Loops::Rings)
    }

    fn reserve_capture_staging(&mut self, node: NodeId, frames: usize) -> bool {
        capture_command(self, node, CMD_RESERVE_STAGING, &[frames as f32])
    }

    fn begin_capture_staging(&mut self, node: NodeId, requested_frames: usize) -> bool {
        capture_command(
            self,
            node,
            CMD_BEGIN_STAGING_GROW,
            &[requested_frames as f32],
        )
    }

    fn begin_prepared_capture_staging(&mut self, node: NodeId, requested_frames: usize) -> bool {
        capture_command(self, node, CMD_BEGIN_STAGING, &[requested_frames as f32])
    }

    fn cancel_capture_staging(&mut self, node: NodeId) -> bool {
        capture_command(self, node, CMD_CANCEL_STAGING, &[])
    }

    fn share_sample_region(&mut self, source: NodeId, target: NodeId) -> bool {
        let shares =
            |caps: Option<NodeCapabilities>| caps.is_some_and(|caps| caps.supports_sample_sharing);
        shares(self.node_capabilities(source))
            && shares(self.node_capabilities(target))
            && self.share_node_resource(source, target, 0)
    }

    fn load_partials_target(&mut self, node: NodeId, target: u32, partials: PartialSet) -> bool {
        let count = partials.count.min(partials.partials.len());
        let data: Vec<f32> = partials.partials[..count]
            .iter()
            .flat_map(|p| [p.frequency, p.amplitude, p.phase, p.decay_rate])
            .collect();
        self.load_node_resource(
            node,
            target,
            resource::PARTIAL_SET,
            &[partials.fundamental, count as f32],
            &data,
        )
    }

    fn publish_sample(&mut self, node: NodeId, stereo: &[f32], source_rate: f32) -> bool {
        self.node_capabilities(node)
            .is_some_and(|caps| caps.accepts_pcm_asset && !caps.capture_ring && !caps.loop_layer)
            && self.load_node_resource(
                node,
                SLOT_LIVE_PCM,
                resource::STEREO_PCM,
                &[source_rate],
                stereo,
            )
    }

    fn publish_capture_to_instrument(&mut self, capture: NodeId, instrument: NodeId) -> bool {
        if capture == instrument {
            return false;
        }
        let Some(frames) = self.capture_length(capture).filter(|frames| *frames > 0) else {
            return false;
        };
        let mut stereo = vec![0.0; frames * 2];
        if self.copy_capture_interleaved(capture, 0, &mut stereo) != frames {
            return false;
        }
        let (sample_rate, _) = self.preparation();
        self.publish_sample(instrument, &stereo, sample_rate)
    }
}
