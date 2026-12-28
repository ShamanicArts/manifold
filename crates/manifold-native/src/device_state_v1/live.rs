//! Layer 1 (`device-and-state-v1`) live-host staging, lock-free swap,
//! Tier 2/3 relink, and wait-free off-audio retirement.
//!
//! All parsing, SHA-256 verification, asset resolution, graph compilation, and
//! resource loading execute strictly off the audio thread in
//! [`prepare_staged_processor`]. Audio callbacks run [`LiveDeviceAudio::process`]
//! with zero heap allocations, zero deallocations, and zero locks.

use std::ptr;
use std::sync::Arc;
use std::sync::atomic::{AtomicPtr, Ordering};

use manifold_core::custom_node::NodeRegistry;
use manifold_core::graph::{GraphDescription, NodeId};

use crate::{AudioBlock, NativeError, NativeProcessor, WaitFreeRetirementRing};

use super::{
    AssetResolver, DeviceStateError, DeviceStateErrorCode, OpenPolicy, ResolutionReport,
    ResourceTarget, StateSnapshot, decode_mfr1,
};

struct LiveDeviceChannel {
    pending: AtomicPtr<NativeProcessor>,
    retirement: WaitFreeRetirementRing<Box<NativeProcessor>>,
}

impl Drop for LiveDeviceChannel {
    fn drop(&mut self) {
        let ptr = self.pending.swap(ptr::null_mut(), Ordering::AcqRel);
        if !ptr.is_null() {
            // SAFETY: `pending` owns a heap `Box<NativeProcessor>` created via `Box::into_raw`.
            unsafe {
                drop(Box::from_raw(ptr));
            }
        }
        while self.retirement.pop().is_some() {}
    }
}

/// Control-thread handle for publishing staged processors and reclaiming
/// retired instances strictly off the audio thread.
pub struct LiveDeviceControl {
    channel: Arc<LiveDeviceChannel>,
}

/// Audio-thread handle for wait-free, zero-allocation processing and swap adoption.
pub struct LiveDeviceAudio {
    active: Option<Box<NativeProcessor>>,
    channel: Arc<LiveDeviceChannel>,
}

/// Construct a paired `(LiveDeviceControl, LiveDeviceAudio)` channel around an
/// already-prepared initial `NativeProcessor`.
pub fn live_device_pair(
    initial: NativeProcessor,
    retirement_capacity: usize,
) -> (LiveDeviceControl, LiveDeviceAudio) {
    let channel = Arc::new(LiveDeviceChannel {
        pending: AtomicPtr::new(ptr::null_mut()),
        retirement: WaitFreeRetirementRing::new(retirement_capacity.max(2)),
    });
    let control = LiveDeviceControl {
        channel: Arc::clone(&channel),
    };
    let audio = LiveDeviceAudio {
        active: Some(Box::new(initial)),
        channel,
    };
    (control, audio)
}

impl LiveDeviceControl {
    /// Publish a fully prepared replacement processor for the audio thread to
    /// adopt on its next callback.
    ///
    /// If an older staged processor had not yet been picked up by the audio
    /// thread, it is dropped immediately on this control thread.
    pub fn publish(&self, staged: NativeProcessor) {
        let raw = Box::into_raw(Box::new(staged));
        let superseded = self.channel.pending.swap(raw, Ordering::AcqRel);
        if !superseded.is_null() {
            // SAFETY: `superseded` came from `Box::into_raw` in an earlier `publish`.
            unsafe {
                drop(Box::from_raw(superseded));
            }
        }
    }

    /// Reclaim and drop all superseded processors retired by the audio thread.
    /// Always call from a control/UI thread, never from the audio callback.
    pub fn reclaim_retired(&self) -> usize {
        let mut reclaimed = 0usize;
        while let Some(retired) = self.channel.retirement.pop() {
            drop(retired);
            reclaimed += 1;
        }
        reclaimed
    }

    /// Number of retired processors currently waiting for control-thread cleanup.
    pub fn pending_retirement_count(&self) -> usize {
        self.channel.retirement.len()
    }
}

impl LiveDeviceAudio {
    /// Adopt any pending staged processor (wait-free, zero alloc, zero dealloc)
    /// and process one stereo audio block.
    ///
    /// Returns `Ok(true)` if a staged replacement was adopted on this block.
    pub fn process(&mut self, block: AudioBlock<'_>) -> Result<bool, NativeError> {
        let mut swapped = false;
        // Only pull a replacement when the retirement ring has a guaranteed free
        // slot so the old `Box<NativeProcessor>` is NEVER dropped on the audio thread.
        if !self.channel.retirement.is_full() {
            let next_ptr = self.channel.pending.swap(ptr::null_mut(), Ordering::AcqRel);
            if !next_ptr.is_null() {
                // SAFETY: `next_ptr` was allocated with `Box::into_raw` by `publish`.
                let mut next = unsafe { Box::from_raw(next_ptr) };
                if let Some(mut previous) = self.active.take() {
                    next.transfer_live_state_from(&mut previous);
                    if let Err(returned) = self.channel.retirement.push(previous) {
                        // Should be unreachable because `!is_full()` was checked on the
                        // sole audio producer, but never drop `returned` on the audio thread.
                        self.active = Some(returned);
                        let raw = Box::into_raw(next);
                        let prev_pending = self.channel.pending.swap(raw, Ordering::AcqRel);
                        debug_assert!(prev_pending.is_null());
                        return self.active.as_mut().unwrap().process(block).map(|()| false);
                    }
                }
                self.active = Some(next);
                swapped = true;
            }
        }
        self.active
            .as_mut()
            .expect("LiveDeviceAudio always owns an active processor")
            .process(block)?;
        Ok(swapped)
    }
}

/// Outcome of off-audio state staging (parameters, resources, and asset resolution).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StagedStateReport {
    pub resolution: ResolutionReport,
    pub applied_parameters: usize,
    pub applied_resources: usize,
}

/// Validate a Layer 1 [`StateSnapshot`], resolve all liveness-root `MFR1` assets
/// across the supplied resolver tiers, compile a replacement [`NativeProcessor`],
/// and load all parameters and resolved resources strictly off the audio thread.
///
/// Atomic refusal guarantee: if device-ID binding, asset resolution (under
/// `OpenPolicy::Strict`), finite checks, or graph compilation fail, this
/// function returns `Err(...)` before the caller publishes anything to the
/// live audio thread.
#[allow(clippy::too_many_arguments)]
pub fn prepare_staged_processor<FP, FK>(
    graph: &GraphDescription,
    sample_rate: f32,
    max_frames: usize,
    registry: &NodeRegistry,
    state: &StateSnapshot,
    expected_device_id: Option<&str>,
    policy: OpenPolicy,
    resolvers: &[&dyn AssetResolver],
    map_parameter: FP,
    map_node_key: FK,
) -> Result<(NativeProcessor, StagedStateReport), DeviceStateError>
where
    FP: Fn(&str) -> Option<(NodeId, u32)>,
    FK: Fn(&str) -> Option<NodeId>,
{
    if let Some(expected) = expected_device_id
        && state.device_id != expected
    {
        return Err(DeviceStateError::new(
            DeviceStateErrorCode::DeviceIdMismatch,
            format!(
                "state deviceId {:?} does not match target device {:?}",
                state.device_id, expected
            ),
        ));
    }

    let resolution = state.resolve_assets(policy, resolvers)?;

    let mut processor = NativeProcessor::prepare_with_registry(
        graph,
        sample_rate,
        max_frames,
        false,
        None,
        registry,
    )
    .map_err(|err| DeviceStateError::invalid(format!("graph prepare failed: {err:?}")))?;

    let mut applied_parameters = 0usize;
    for (key, &value) in &state.parameters {
        if !value.is_finite() {
            return Err(DeviceStateError::new(
                DeviceStateErrorCode::NonFiniteData,
                format!("parameter {key:?} is non-finite"),
            ));
        }
        if let Some((node_id, param_id)) = map_parameter(key)
            && processor.set_parameter(node_id, param_id, value as f32)
        {
            applied_parameters += 1;
        }
    }

    let mut applied_resources = 0usize;
    for resolved in &resolution.resolved {
        let Some(target) = &resolved.target else {
            // `retainedAssets` stay alive for host Collect & Save without mounting to a node slot.
            continue;
        };
        let decoded = decode_mfr1(&resolved.bytes)?;
        let target_node_and_slot = match target {
            ResourceTarget::NodeId { node_id, slot } => Some((u64::from(*node_id), *slot)),
            ResourceTarget::Graph { slot } => Some((0u64, *slot)),
            ResourceTarget::NodeKey { node_key, slot } => {
                map_node_key(node_key).map(|id| (id, *slot))
            }
            ResourceTarget::ControlGroup { .. } => None,
        };
        if let Some((node_id, slot)) = target_node_and_slot
            && processor.receive_resource(node_id, slot, decoded.kind, &decoded.meta, &decoded.data)
        {
            applied_resources += 1;
        }
    }

    Ok((
        processor,
        StagedStateReport {
            resolution,
            applied_parameters,
            applied_resources,
        },
    ))
}
