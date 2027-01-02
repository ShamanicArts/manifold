//! Native host boundary for the same prepared graph used by the browser.
//! The host owns device I/O and calls this adapter with planar f32 blocks.

pub use capabilities::node_capabilities;
pub use manifold_core::custom_node::{
    CustomNode, CustomNodeConfig, CustomNodeFactory, CustomNodeSpec, CustomParamSpec,
    CustomPortSpec, CustomProcessCtx, NodeCapabilities, NodeRegistry, QualityMode, QualityTier,
};
pub use manifold_core::descriptor_catalog::{
    self, CatalogError, DESCRIPTOR_CATALOG_SCHEMA_VERSION, DescriptorCatalog, NodeDescriptor,
    ParameterChoice, ParameterDescriptor, ParameterScale, PortDescriptor, PortDirection,
};
use manifold_core::events::{EventError, TimedEvent};
pub use manifold_core::graph::{
    AudioWorkerPool, MorphBankRejectReason, MorphBankReplaceError, QualityReport,
};
use manifold_core::graph::{ExecutionPlan, GraphDescription, GraphError, NodeId, NodeKind};
pub use manifold_core::io::{
    AudioBus, InputBinding, InputBuffers, InputBus, InputChannel, IoError, IoLayout, OutputBuffers,
    OutputBus, OutputChannel, prepare_planar_buffer,
};
use manifold_core::node_catalog::WorkspaceType;
use manifold_node::protocol::partials::{
    CMD_SET_TEMPORAL_SPEED, MainTemporalRecipe, PartialSet, TemporalFrame,
    encode_temporal_frames_resource,
};
use manifold_node::resource;

/// A catalog type as a graph node: core kinds by ABI code, official pack
/// kinds as `NodeKind::Custom` through the same factories hosts prepare.
pub(crate) fn workspace_node_kind(spec: &WorkspaceType, a: f32, b: f32) -> Option<NodeKind> {
    if spec.id == "main-voice-bank"
        && !(a.is_finite() && a.fract() == 0.0 && (9.0..=12.0).contains(&a))
    {
        return None;
    }
    spec.node_kind(a, b, packs::official_registry())
}

pub mod author;
pub mod automation_thin;
pub mod automation_write;
pub mod capabilities;
pub mod capture_mailbox;
pub mod device_state_v1;
pub mod host_buffers;
pub mod host_transport;
pub mod host_values;
mod io_automation;
pub mod live_events;
pub mod live_parameters;
pub mod live_routes;
pub mod loop_state_mailbox;
pub mod morph;
pub mod offline_bounce;
pub mod pack_port;
pub mod packs;
pub mod parameter_transactions;
pub mod parameters;
mod poly_params;
pub mod preset_library_v1;
mod ramped_automation;
pub mod resource_budget;
pub mod retirement_ring;
pub mod track_freeze;
pub mod visual_analysis;
pub mod voronoi;

pub use morph::{
    DEFAULT_MORPH_SMOOTHING_MS, MORPH_HYSTERESIS_HIGH, MORPH_HYSTERESIS_LOW, MorphAxisBinding,
    MorphBank, MorphCorners, MorphModRouteEntry, MorphMode, MorphParamEntry, MorphPreWarmKind,
    MorphSnapshot, MorphSnapshotProjectExt, MorphTelemetrySnapshot, VoronoiSiteSnapshot,
    compile_morph_bank,
};
pub use offline_bounce::{
    OfflineBounceConfig, OfflineBounceError, OfflineBounceReport, OfflineRenderer,
    ProcessorStemTarget, SampleEncoding, StemBounceReport, StemRenderTarget, TailPolicy,
    TimelineAutomationRamp, TimelineMidiEvent,
};
pub use pack_port::PackPort;
pub use retirement_ring::WaitFreeRetirementRing;
pub use track_freeze::{
    FreezableTrack, FreezeCleanupPolicy, FreezeProvenance, FrozenProcessor, FrozenTrack,
    FrozenTrackArtifact, TrackFreezeError, TrackFreezeState, freeze_track,
};
pub use voronoi::{
    MAX_VORONOI_SITES, VORONOI_DOMAIN_MAX, VORONOI_DOMAIN_MIN, VORONOI_ECO_MAX_ACTIVE,
    VORONOI_ECO_PRUNE_THRESHOLD, VORONOI_LIVE_PRUNE_THRESHOLD, VORONOI_SITE_EPSILON,
    VORONOI_STUDIO_PRUNE_THRESHOLD, VoronoiField, VoronoiSiteCoord, VoronoiWeights,
    apply_quality_pruning, solve_sibson_weights,
};
pub mod project;

use parameters::{AutomationError, HOST_SLOT_BASE, HostParameter, TimedAutomation};
pub use parameters::{AutomationRampCurve, AutomationRampResolution, TimedAutomationRamp};

const MAX_SPLIT_MIDI_EVENTS: usize = 1024;
const MAX_AUTOMATION_POINTS: usize = 4096;

#[derive(Debug, PartialEq, Eq)]
pub enum NativeError {
    Io(IoError),
    Graph(GraphError),
    InvalidSampleRate,
    InvalidDefaultSession,
    BlockTooLarge,
    ChannelLengthMismatch,
    Event(EventError),
    Automation(AutomationError),
}

impl From<GraphError> for NativeError {
    fn from(error: GraphError) -> Self {
        Self::Graph(error)
    }
}

pub struct AudioBlock<'a> {
    pub main: Option<[&'a [f32]; 2]>,
    pub sidechain: Option<[&'a [f32]; 2]>,
    pub output: [&'a mut [f32]; 2],
    pub events: &'a [TimedEvent],
}

pub struct NativeProcessor {
    plan: ExecutionPlan,
    max_frames: usize,
    silence: Vec<f32>,
    host_parameters: Vec<HostParameter>,
    current_parameter_values: Vec<f32>,
    poly_params: poly_params::PolyParamTable,
    slot_bindings: std::collections::BTreeMap<u32, u64>,
    event_scratch: Vec<TimedEvent>,
    midi_output_scratch: Vec<TimedEvent>,
}

impl NativeProcessor {
    /// Hand a prepared graph to an enclosing instrument on the control side.
    /// Host buffers and parameter maps are discarded before audio publication.
    pub fn into_plan(self) -> ExecutionPlan {
        self.plan
    }

    pub fn transfer_retrospective_history_from(&mut self, previous: &mut Self) -> usize {
        self.plan
            .transfer_retrospective_history_from(&mut previous.plan)
    }

    /// Carry supported node histories across an authored graph publication.
    /// Call only with exclusive access at a block boundary.
    pub fn transfer_live_state_from(&mut self, previous: &mut Self) -> usize {
        self.plan.transfer_live_state_from(&mut previous.plan)
    }

    pub fn transfer_live_state_by_ids(
        &mut self,
        previous: &mut Self,
        identity: &[(manifold_core::graph::NodeId, manifold_core::graph::NodeId)],
    ) -> usize {
        self.plan
            .transfer_live_state_by_ids(&mut previous.plan, identity)
    }

    pub fn transfer_live_state_by_resolver(
        &mut self,
        previous: &mut Self,
        previous_id: impl Fn(manifold_core::graph::NodeId) -> Option<manifold_core::graph::NodeId>,
    ) -> usize {
        self.plan
            .transfer_live_state_by_resolver(&mut previous.plan, previous_id)
    }

    /// Prepare all kernels and scratch outside the host's process callback.
    pub fn prepare(
        graph: &GraphDescription,
        sample_rate: f32,
        max_frames: usize,
    ) -> Result<Self, NativeError> {
        Self::prepare_inner(graph, sample_rate, max_frames, false, None)
    }

    /// Retain prepared kernels for route edits between process blocks.
    pub fn prepare_patchable(
        graph: &GraphDescription,
        sample_rate: f32,
        max_frames: usize,
    ) -> Result<Self, NativeError> {
        Self::prepare_inner(graph, sample_rate, max_frames, true, None)
    }

    /// Prepare named buses and explicit channel routes for library/native hosts.
    pub fn prepare_with_io(
        graph: &GraphDescription,
        layout: &IoLayout,
        sample_rate: f32,
        max_frames: usize,
        patchable: bool,
    ) -> Result<Self, NativeError> {
        Self::prepare_inner(graph, sample_rate, max_frames, patchable, Some(layout))
    }

    /// Prepare a graph whose custom nodes resolve through `registry`; official
    /// `manifold/*` packs it lacks are added on demand ([`packs::resolve`]).
    /// Factories allocate here, on the control thread, never in `process`.
    pub fn prepare_with_registry(
        graph: &GraphDescription,
        sample_rate: f32,
        max_frames: usize,
        patchable: bool,
        io: Option<&IoLayout>,
        registry: &NodeRegistry,
    ) -> Result<Self, NativeError> {
        Self::prepare_with_registry_and_modulation(
            graph,
            sample_rate,
            max_frames,
            patchable,
            io,
            None,
            registry,
        )
    }

    /// Prepare a graph with optional compile-time [`manifold_core::graph::ModulationConfig`].
    #[allow(clippy::too_many_arguments)]
    pub fn prepare_with_registry_and_modulation(
        graph: &GraphDescription,
        sample_rate: f32,
        max_frames: usize,
        patchable: bool,
        io: Option<&IoLayout>,
        modulation: Option<&manifold_core::graph::ModulationConfig>,
        registry: &NodeRegistry,
    ) -> Result<Self, NativeError> {
        if max_frames > 65_536 {
            return Err(NativeError::BlockTooLarge);
        }
        let plan = packs::compile_with_modulation(
            graph,
            sample_rate,
            max_frames,
            patchable,
            io,
            modulation,
            registry,
        )?;
        Ok(Self::from_plan(plan, max_frames))
    }

    pub fn io_layout(&self) -> Option<&IoLayout> {
        self.plan.io_layout()
    }

    /// Critical-path processing latency in samples for Plugin Delay Compensation (PDC).
    pub fn latency_samples(&self) -> usize {
        self.plan.latency_samples()
    }

    /// Total bytes allocated across parallel-branch PDC delay aligners.
    pub fn pdc_buffer_bytes(&self) -> usize {
        self.plan.pdc_buffer_bytes()
    }

    /// Total bytes allocated across compiled graph signal buffers (excluding PDC).
    pub fn graph_buffer_bytes(&self) -> usize {
        self.plan.graph_buffer_bytes()
    }

    /// Total bytes allocated across event/automation scratch buffers on this processor.
    pub fn event_scratch_bytes(&self) -> usize {
        self.plan
            .event_scratch_bytes()
            .saturating_add(
                self.event_scratch
                    .capacity()
                    .saturating_mul(std::mem::size_of::<TimedEvent>()),
            )
            .saturating_add(
                self.silence
                    .capacity()
                    .saturating_mul(std::mem::size_of::<f32>()),
            )
    }

    /// Tail length in samples after audio input goes silent (`None` = infinite).
    pub fn tail_samples(&self) -> Option<u32> {
        self.plan.tail_samples()
    }

    /// Update host transport state before rendering the next audio block.
    pub fn set_transport(&mut self, transport: manifold_core::TransportState) {
        self.plan.set_transport(transport);
    }

    /// Enable or disable universal opt-in zero-CPU idle sleep for unused/silent FX branches.
    pub fn set_idle_sleep(&mut self, enabled: bool) {
        self.plan.set_idle_sleep(enabled);
    }

    /// Whether opt-in zero-CPU idle sleep is enabled on the underlying plan.
    pub fn idle_sleep(&self) -> bool {
        self.plan.idle_sleep()
    }

    /// MIDI events emitted by `midi-output` nodes during the latest processed block.
    pub fn midi_output_events(&self) -> &[manifold_core::events::TimedEvent] {
        self.plan.midi_output_events()
    }

    /// Read a node's authored/current DSP parameter target.
    pub fn node_parameter_target(&self, node: NodeId, parameter: u32) -> Option<f32> {
        self.plan.parameter_target(node, parameter)
    }

    /// Live meter of a prepared node (custom nodes report through
    /// `CustomNode::meter`). Read on the control thread between blocks.
    pub fn node_meter(&self, node: NodeId, band: usize) -> Option<f32> {
        self.plan.node_meter(node, band)
    }

    /// Register or update a modulation source in the core `ModulationTable`.
    pub fn register_mod_source(&mut self, spec: &manifold_core::graph::ModSourceSpec) -> bool {
        self.plan.register_mod_source(spec)
    }

    /// Add or update an additive modulation route in the core `ModulationTable`.
    pub fn set_mod_route(&mut self, spec: &manifold_core::graph::ModRouteSpec) -> bool {
        self.plan.set_mod_route(spec)
    }

    /// Remove a modulation route by slot, restoring unmodulated base values if unreferenced.
    pub fn remove_mod_route(&mut self, slot: usize) -> bool {
        self.plan.remove_mod_route(slot)
    }

    /// Clear all modulation routes, restoring unmodulated base values.
    pub fn clear_mod_routes(&mut self) {
        self.plan.clear_mod_routes();
    }

    /// Keep registered modulation sources awake for UI telemetry even without active routes.
    pub fn set_mod_telemetry_active(&mut self, active: bool) {
        self.plan.set_mod_telemetry_active(active);
    }

    /// Number of active modulation routes in the core `ModulationTable`.
    pub fn mod_route_count(&self) -> usize {
        self.plan.active_mod_route_count()
    }

    /// Export a flat snapshot of active modulation source values and modulated target L/R values.
    pub fn export_mod_telemetry(
        &self,
        meta_out: &mut [f32],
        data_out: &mut [f32],
    ) -> Option<(usize, usize)> {
        self.plan.export_mod_telemetry(0, meta_out, data_out)
    }
    pub fn validate_io(
        &self,
        inputs: &[InputBus<'_, '_>],
        outputs: &[OutputBus<'_, '_>],
        frames: usize,
        events: &[TimedEvent],
    ) -> Result<(), NativeError> {
        self.plan
            .validate_io(inputs, outputs, frames, events)
            .map_err(NativeError::Io)
    }

    /// Caller supplies the admitted bus/channel shape without allocating here.
    pub fn process_io(
        &mut self,
        inputs: &[InputBus<'_, '_>],
        outputs: &mut [OutputBus<'_, '_>],
        frames: usize,
        events: &[TimedEvent],
    ) -> Result<(), NativeError> {
        self.plan
            .process_io(inputs, outputs, frames, events)
            .map_err(NativeError::Io)
    }

    pub fn validate_io_planar(
        &self,
        input: &[f32],
        output: &mut [f32],
        stride: usize,
        frames: usize,
        events: &[TimedEvent],
    ) -> Result<(), NativeError> {
        self.plan
            .validate_io_buffers(
                &InputBuffers::Planar {
                    samples: input,
                    stride,
                },
                &OutputBuffers::Planar {
                    samples: output,
                    stride,
                },
                frames,
                events,
            )
            .map_err(NativeError::Io)
    }

    pub fn process_io_planar(
        &mut self,
        input: &[f32],
        output: &mut [f32],
        stride: usize,
        frames: usize,
        events: &[TimedEvent],
    ) -> Result<(), NativeError> {
        self.plan
            .process_io_planar(input, output, stride, frames, events)
            .map_err(NativeError::Io)
    }
    fn prepare_inner(
        graph: &GraphDescription,
        sample_rate: f32,
        max_frames: usize,
        patchable: bool,
        io: Option<&IoLayout>,
    ) -> Result<Self, NativeError> {
        Self::prepare_with_registry(
            graph,
            sample_rate,
            max_frames,
            patchable,
            io,
            project::empty_registry(),
        )
    }

    fn from_plan(plan: ExecutionPlan, max_frames: usize) -> Self {
        Self {
            plan,
            max_frames,
            silence: vec![0.0; max_frames],
            host_parameters: Vec::new(),
            current_parameter_values: Vec::new(),
            poly_params: poly_params::PolyParamTable::default(),
            slot_bindings: std::collections::BTreeMap::new(),
            event_scratch: Vec::with_capacity(MAX_SPLIT_MIDI_EVENTS),
            midi_output_scratch: Vec::with_capacity(manifold_core::graph::MIDI_OUTPUT_CAPACITY),
        }
    }

    pub fn host_parameters(&self) -> &[HostParameter] {
        &self.host_parameters
    }

    /// Whether host parameter `index` targets `poly()` per-voice lane node(s).
    /// O(1), zero heap allocations, audio-thread safe.
    #[inline]
    pub fn host_parameter_is_poly(&self, index: usize) -> bool {
        self.poly_params.is_poly(index)
    }

    /// Pre-resolved `(target_node_id, target_param_id)` slice for host parameter
    /// `index` on `voice_lane`. O(1), zero heap allocations, audio-thread safe.
    #[inline]
    pub fn poly_parameter_targets(&self, index: usize, voice_lane: usize) -> &[(NodeId, u32)] {
        self.poly_params.targets_for(index, voice_lane)
    }

    /// Number of voice lanes indexed by the preallocated poly parameter table.
    #[inline]
    pub fn poly_voice_lane_count(&self) -> usize {
        self.poly_params.voice_lane_count()
    }

    /// Apply a non-destructive additive per-note modulation offset (`delta_physical`
    /// in physical parameter units) to host parameter `index` on the voice lane
    /// currently owned by `note_id`. Zero allocations, audio-thread safe.
    #[inline]
    pub fn apply_poly_param_mod(
        &mut self,
        index: usize,
        note_id: i32,
        delta_physical: f32,
    ) -> bool {
        if !delta_physical.is_finite() {
            return false;
        }
        let Some(voice_lane) = self.plan.voice_for_note_id(note_id) else {
            return false;
        };
        let targets = self.poly_params.targets_for(index, voice_lane);
        if targets.is_empty() {
            return false;
        }
        let mut applied = false;
        for &(node_id, param_id) in targets {
            applied |= self
                .plan
                .set_node_param_offset(node_id, param_id, delta_physical);
        }
        applied
    }

    /// Clear all active per-note parameter offsets on the voice lane currently
    /// owned by `note_id`. Zero allocations, audio-thread safe.
    #[inline]
    pub fn clear_poly_param_mod_for_note(&mut self, note_id: i32) -> bool {
        let Some(voice_lane) = self.plan.voice_for_note_id(note_id) else {
            return false;
        };
        self.clear_poly_param_mod_for_voice(voice_lane);
        true
    }

    /// Clear all active per-note parameter offsets on `voice_lane`. Zero
    /// allocations, audio-thread safe.
    #[inline]
    pub fn clear_poly_param_mod_for_voice(&mut self, voice_lane: usize) {
        let targets = self.poly_params.voice_lane_targets(voice_lane);
        for &(node_id, param_id) in targets {
            let _ = self.plan.clear_node_param_offset(node_id, param_id);
        }
    }

    /// Set the user-selected quality mode (`Auto` / `Studio` / `Live` / `Eco`).
    /// Zero allocations, audio-thread safe.
    #[inline]
    pub fn set_quality_mode(&mut self, mode: QualityMode) {
        self.plan.set_quality_mode(mode.as_u8());
    }

    #[inline]
    pub fn quality_mode(&self) -> QualityMode {
        self.plan.quality_mode()
    }

    /// Mark whether the host is rendering offline (DAW bounce/freeze).
    /// Zero allocations, audio-thread safe.
    #[inline]
    pub fn set_offline_rendering(&mut self, offline: bool) {
        self.plan.set_offline_rendering(offline);
    }

    #[inline]
    pub fn is_offline_rendering(&self) -> bool {
        self.plan.is_offline_rendering()
    }

    #[inline]
    pub fn effective_quality_tier(&self) -> QualityTier {
        self.plan.effective_quality_tier()
    }

    #[inline]
    pub fn quality_report(&self) -> QualityReport {
        self.plan.quality_report()
    }

    #[inline]
    pub fn set_overload_tier(&mut self, tier: u8) {
        self.plan.set_overload_tier(tier);
    }

    #[inline]
    pub fn overload_tier(&self) -> u8 {
        self.plan.overload_tier()
    }

    #[inline]
    pub fn voice_for_note_id(&self, note_id: i32) -> Option<usize> {
        self.plan.voice_for_note_id(note_id)
    }

    #[inline]
    pub fn record_note_on_id(&mut self, channel: u8, note: u8, note_id: i32) -> Option<usize> {
        self.plan.record_note_on_id(channel, note, note_id)
    }

    #[inline]
    pub fn clear_note_id(&mut self, note_id: i32) {
        self.plan.clear_note_id(note_id);
    }

    #[inline]
    pub fn node_voice_lane(&self, node_id: NodeId) -> Option<(NodeId, usize)> {
        self.plan.node_voice_lane(node_id)
    }

    #[inline]
    pub fn set_node_param_offset(&mut self, node_id: NodeId, param_id: u32, offset: f32) -> bool {
        self.plan.set_node_param_offset(node_id, param_id, offset)
    }

    #[inline]
    pub fn clear_node_param_offset(&mut self, node_id: NodeId, param_id: u32) -> bool {
        self.plan.clear_node_param_offset(node_id, param_id)
    }

    #[inline]
    pub fn clear_node_param_offsets(&mut self) {
        self.plan.clear_node_param_offsets();
    }

    #[inline]
    pub fn node_param_offset(&self, node_id: NodeId, param_id: u32) -> f32 {
        self.plan.node_param_offset(node_id, param_id)
    }

    /// Current physical values in the same order as `host_parameters`.
    /// Read this only while host processing is suspended or otherwise synchronized.
    pub fn current_parameter_values(&self) -> &[f32] {
        &self.current_parameter_values
    }

    pub(crate) fn refresh_parameter_values_from_plan(&mut self) {
        for (index, parameter) in self.host_parameters.iter().enumerate() {
            if let Some(value) = self
                .plan
                .parameter_target(parameter.node, parameter.local_id)
            {
                self.current_parameter_values[index] = value;
            }
        }
    }

    // Loop transport setters can change more than their requested target
    // (record disables play; play on an empty take remains off). Read DSP truth.
    pub(crate) fn refresh_loop_parameter_values(&mut self, node: NodeId) {
        Self::sync_loop_parameter_values(
            &self.plan,
            &self.host_parameters,
            &mut self.current_parameter_values,
            node,
        );
    }

    fn sync_loop_parameter_values(
        plan: &ExecutionPlan,
        parameters: &[HostParameter],
        values: &mut [f32],
        node: NodeId,
    ) {
        if !plan
            .node_capabilities(node)
            .is_some_and(|caps| caps.capture_ring || caps.loop_layer)
        {
            return;
        }
        for (index, parameter) in parameters.iter().enumerate() {
            if parameter.node == node
                && let Some(value) = plan.parameter_target(node, parameter.local_id)
            {
                values[index] = value;
            }
        }
    }

    /// Whether compilation retained this node in the prepared plan. A portable
    /// project can also describe disconnected nodes whose values stay in state.
    pub fn has_prepared_node(&self, node: NodeId) -> bool {
        self.plan.node_active(node).is_some()
    }

    /// Change a prepared edge at a block boundary. Route validation and any
    /// reorder use scratch allocated with the patchable plan.
    pub fn set_route_from(
        &mut self,
        target: NodeId,
        input_port: usize,
        source: Option<(NodeId, usize)>,
    ) -> Result<(), NativeError> {
        self.plan
            .set_route_from(target, input_port, source)
            .map_err(Into::into)
    }

    /// Host control transaction: call only with exclusive access to this
    /// processor. Subsequent process blocks freeze the requested window.
    /// May grow staging storage; `0` requests the whole take.
    pub fn begin_capture_staging(&mut self, node: NodeId, requested_frames: usize) -> bool {
        self.plan.begin_capture_staging(node, requested_frames)
    }

    /// Reserve a callback-safe window while preparing the native graph.
    pub fn reserve_capture_staging(&mut self, node: NodeId, frames: usize) -> bool {
        self.plan.reserve_capture_staging(node, frames)
    }

    /// Audio-thread entry point. It never grows staging storage.
    pub fn begin_prepared_capture_staging(
        &mut self,
        node: NodeId,
        requested_frames: usize,
    ) -> bool {
        self.plan
            .begin_prepared_capture_staging(node, requested_frames)
    }

    pub fn capture_staging_status(&self, node: NodeId) -> Option<bool> {
        self.plan.capture_staging_status(node)
    }

    pub fn capture_revision(&self, node: NodeId) -> Option<u64> {
        self.plan.capture_revision(node)
    }

    pub fn stable_capture_length(&self, node: NodeId) -> Option<usize> {
        self.plan.stable_capture_length(node)
    }

    /// Committed loop length; `None` while the loop is recording.
    pub fn capture_length(&self, node: NodeId) -> Option<usize> {
        self.plan.capture_length(node)
    }

    pub fn copy_stopped_loop_interleaved(
        &self,
        node: NodeId,
        start_frame: usize,
        output: &mut [f32],
    ) -> usize {
        self.plan
            .copy_capture_interleaved(node, start_frame, output)
    }

    pub fn capture_capacity(&self, node: NodeId) -> Option<usize> {
        self.plan.capture_capacity(node)
    }

    pub fn retrospective_cursor(&self, node: NodeId) -> Option<(usize, usize)> {
        self.plan.retrospective_cursor(node)
    }

    pub fn capture_staged_length(&self, node: NodeId) -> Option<usize> {
        self.plan.capture_staged_length(node)
    }

    /// Copy frozen PCM into caller-owned storage outside the audio callback.
    pub fn copy_capture_staged_interleaved(
        &self,
        node: NodeId,
        start_frame: usize,
        output: &mut [f32],
    ) -> usize {
        self.plan
            .copy_capture_staged_interleaved(node, start_frame, output)
    }

    pub fn cancel_capture_staging(&mut self, node: NodeId) -> bool {
        self.plan.cancel_capture_staging(node)
    }

    /// Audio-thread reset of prepared signal state; host controls and assets stay loaded.
    pub fn reset_processing(&mut self) {
        self.plan.clear_node_param_offsets();
        self.plan.reset_processing();
        self.event_scratch.clear();
    }

    /// Off-audio compilation of a Tier-1 1D (`A <-> B`) or 2D (`A/B/C/D`) patch
    /// morph bank against this processor's prepared parameter surface.
    pub fn compile_morph_bank(
        &self,
        corners: &morph::MorphCorners,
        endpoints: &[project::ParameterEndpoint],
    ) -> morph::MorphBank {
        morph::compile_morph_bank(
            corners,
            &self.host_parameters,
            &self.current_parameter_values,
            endpoints,
            &self.plan,
        )
    }

    /// Install a pre-compiled [`morph::MorphBank`] on this processor (off-audio).
    pub fn set_morph_bank(&mut self, bank: Option<morph::MorphBank>) {
        self.plan.set_morph_bank(bank);
    }

    /// Swap the active [`morph::MorphBank`] at `slot` (`0..MAX_MORPH_BANKS`) on the audio thread.
    ///
    /// Returns `Ok(displaced)` on success or `Err(MorphBankReplaceError)` carrying the rejected
    /// candidate bank back by value for off-audio retirement. Zero allocations.
    #[inline]
    #[allow(clippy::result_large_err)] // Audio-thread safe: returns rejected MorphBank by value without boxing/allocating.
    pub fn replace_morph_bank_at(
        &mut self,
        slot: usize,
        bank: Option<morph::MorphBank>,
    ) -> Result<Option<morph::MorphBank>, MorphBankReplaceError> {
        self.plan.replace_morph_bank_at(slot, bank)
    }

    /// Inspect the active [`morph::MorphBank`] at `slot`, if any.
    #[inline]
    pub fn morph_bank_at(&self, slot: usize) -> Option<&morph::MorphBank> {
        self.plan.morph_bank_at(slot)
    }

    /// Swap the active [`morph::MorphBank`] at slot `0` on the audio thread.
    ///
    /// Returns `Ok(displaced)` on success or `Err(MorphBankReplaceError)` carrying the rejected
    /// candidate bank back by value for off-audio retirement. Zero allocations.
    #[inline]
    #[allow(clippy::result_large_err)] // Audio-thread safe: returns rejected MorphBank by value without boxing/allocating.
    pub fn replace_morph_bank(
        &mut self,
        bank: Option<morph::MorphBank>,
    ) -> Result<Option<morph::MorphBank>, MorphBankReplaceError> {
        self.plan.replace_morph_bank(bank)
    }

    /// Bind or clear `(morphX, morphY)` graph parameters for `slot` (`0..MAX_MORPH_BANKS`).
    #[inline]
    pub fn set_morph_binding_at(&mut self, slot: usize, binding: Option<morph::MorphAxisBinding>) {
        self.plan.set_morph_binding_at(slot, binding);
    }

    /// Resolve auto pre-warm classifications and initial stages on `bank` against this plan.
    /// Zero allocations, audio-thread safe.
    #[inline]
    pub fn sync_morph_bank_prewarm(&self, bank: &mut morph::MorphBank) {
        bank.sync_prewarm_with_plan(&self.plan);
    }

    /// Bind or clear `(morphX, morphY)` graph parameters for automatic per-block RT morphing.
    #[inline]
    pub fn set_morph_binding(&mut self, binding: Option<morph::MorphAxisBinding>) {
        self.plan.set_morph_binding(binding);
    }

    #[inline]
    pub fn morph_binding(&self) -> Option<morph::MorphAxisBinding> {
        self.plan.morph_binding()
    }

    #[inline]
    pub fn morph_telemetry(&self) -> morph::MorphTelemetrySnapshot {
        self.plan.morph_telemetry()
    }

    /// Compile and install 1D or 2D patch morph corners off the audio thread.
    pub fn set_morph_corners(
        &mut self,
        corners: &morph::MorphCorners,
        endpoints: &[project::ParameterEndpoint],
    ) {
        let bank = self.compile_morph_bank(corners, endpoints);
        self.plan.set_morph_bank(Some(bank));
    }

    /// Compile and install a 1D `A <-> B` morph bank directly from two presets in `project`.
    pub fn set_morph_presets_1d(
        &mut self,
        project: &project::NativeProject,
        preset_a: usize,
        preset_b: usize,
    ) -> bool {
        let (Some(a), Some(b)) = (
            morph::MorphSnapshot::from_project_preset(project, preset_a),
            morph::MorphSnapshot::from_project_preset(project, preset_b),
        ) else {
            return false;
        };
        let corners = morph::MorphCorners::Line { a, b };
        self.set_morph_corners(&corners, project.parameter_endpoints());
        true
    }

    /// Compile and install a 2D `A / B / C / D` XY morph bank directly from four presets in `project`.
    pub fn set_morph_presets_2d(
        &mut self,
        project: &project::NativeProject,
        preset_a: usize,
        preset_b: usize,
        preset_c: usize,
        preset_d: usize,
    ) -> bool {
        let (Some(a), Some(b), Some(c), Some(d)) = (
            morph::MorphSnapshot::from_project_preset(project, preset_a),
            morph::MorphSnapshot::from_project_preset(project, preset_b),
            morph::MorphSnapshot::from_project_preset(project, preset_c),
            morph::MorphSnapshot::from_project_preset(project, preset_d),
        ) else {
            return false;
        };
        let corners = morph::MorphCorners::Quad { a, b, c, d };
        self.set_morph_corners(&corners, project.parameter_endpoints());
        true
    }

    /// Compile and install an N-site (`1..=16`, typically `2..=16`) Voronoi / Sibson morph bank
    /// off the audio thread.
    pub fn set_morph_voronoi_sites(
        &mut self,
        sites: Vec<morph::VoronoiSiteSnapshot>,
        endpoints: &[project::ParameterEndpoint],
    ) -> bool {
        if sites.is_empty() || sites.len() > voronoi::MAX_VORONOI_SITES {
            return false;
        }
        let mut seen = std::collections::BTreeSet::new();
        for site in &sites {
            if site.id.trim().is_empty() || !seen.insert(site.id.as_str()) {
                return false;
            }
        }
        let corners = morph::MorphCorners::Voronoi(sites);
        self.set_morph_corners(&corners, endpoints);
        true
    }

    /// Compile and install a Voronoi morph bank from a project's persisted `morph_sites()` layout.
    pub fn set_morph_voronoi_from_project(&mut self, project: &project::NativeProject) -> bool {
        let layout = project.morph_sites();
        if layout.is_empty() || layout.len() > voronoi::MAX_VORONOI_SITES {
            return false;
        }
        let mut sites = Vec::with_capacity(layout.len());
        for entry in layout {
            let Some(preset_idx) = project
                .presets()
                .iter()
                .position(|preset| preset.name == entry.preset_name)
            else {
                return false;
            };
            let Some(snapshot) = morph::MorphSnapshot::from_project_preset(project, preset_idx)
            else {
                return false;
            };
            sites.push(morph::VoronoiSiteSnapshot::new(
                entry.id.clone(),
                entry.x,
                entry.y,
                snapshot,
            ));
        }
        self.set_morph_voronoi_sites(sites, project.parameter_endpoints())
    }

    /// Add a site to the active Voronoi morph bank off the audio thread, preserving
    /// smoothing settings, position, and quality-tier state.
    pub fn add_morph_voronoi_site(
        &mut self,
        site: morph::VoronoiSiteSnapshot,
        endpoints: &[project::ParameterEndpoint],
    ) -> bool {
        if site.id.trim().is_empty() {
            return false;
        }
        let mut sites = match self.plan.morph_bank() {
            Some(bank) if bank.mode() == morph::MorphMode::Voronoi => bank.export_voronoi_sites(),
            Some(_) => return false,
            None => Vec::new(),
        };
        if sites.len() >= voronoi::MAX_VORONOI_SITES
            || sites.iter().any(|existing| existing.id == site.id)
        {
            return false;
        }
        sites.push(site);
        let corners = morph::MorphCorners::Voronoi(sites);
        let mut next_bank = self.compile_morph_bank(&corners, endpoints);
        if let Some(prev) = self.plan.morph_bank() {
            next_bank.carry_state_from(prev);
        }
        self.plan.set_morph_bank(Some(next_bank));
        true
    }

    /// Move an existing Voronoi site's coordinates in place without heap allocation.
    #[inline]
    pub fn move_morph_voronoi_site(&mut self, id: &str, x: f32, y: f32) -> bool {
        let Some(bank) = self.plan.morph_bank_mut() else {
            return false;
        };
        bank.move_voronoi_site_in_place(id, x, y)
    }

    /// Remove a site by `id` from the active Voronoi morph bank off the audio thread.
    /// Returns `false` if the site does not exist or removing it would leave zero sites.
    pub fn remove_morph_voronoi_site(
        &mut self,
        id: &str,
        endpoints: &[project::ParameterEndpoint],
    ) -> bool {
        let Some(prev_sites) = self
            .plan
            .morph_bank()
            .filter(|bank| bank.mode() == morph::MorphMode::Voronoi)
            .map(morph::MorphBank::export_voronoi_sites)
        else {
            return false;
        };
        let mut sites = prev_sites;
        let before = sites.len();
        sites.retain(|site| site.id != id);
        if sites.len() == before || sites.is_empty() {
            return false;
        }
        let corners = morph::MorphCorners::Voronoi(sites);
        let mut next_bank = self.compile_morph_bank(&corners, endpoints);
        if let Some(prev) = self.plan.morph_bank() {
            next_bank.carry_state_from(prev);
        }
        self.plan.set_morph_bank(Some(next_bank));
        true
    }

    /// Current effective Voronoi / morph site weights and active/pruned masks (zero alloc).
    #[inline]
    pub fn morph_site_weights(&self) -> voronoi::VoronoiWeights {
        self.plan.morph_bank().map_or_else(
            voronoi::VoronoiWeights::empty,
            morph::MorphBank::site_weights,
        )
    }

    /// RT-safe per-block 2D Voronoi / Sibson morph update (`x, y` in `0.0..=1.0`),
    /// automatically reading `plan.effective_quality_tier()` for Morph-Aware Eco pruning.
    /// Zero heap allocations, zero locks.
    #[inline]
    pub fn apply_morph_voronoi(&mut self, x: f32, y: f32) -> bool {
        self.apply_morph_voronoi_for_frames(x, y, self.max_frames)
    }

    /// RT-safe 2D Voronoi / Sibson morph update with an explicit block frame count.
    /// Zero heap allocations, zero locks.
    #[inline]
    pub fn apply_morph_voronoi_for_frames(&mut self, x: f32, y: f32, frames: usize) -> bool {
        self.apply_morph_inner((x, y), frames, false)
    }

    /// RT-safe immediate (unsmoothed) 2D Voronoi / Sibson morph snap. Zero allocations, zero locks.
    #[inline]
    pub fn snap_morph_voronoi(&mut self, x: f32, y: f32) -> bool {
        self.apply_morph_inner((x, y), self.max_frames, true)
    }

    #[inline]
    fn apply_morph_inner(&mut self, target: (f32, f32), frames: usize, snap: bool) -> bool {
        let Some(mut bank) = self.plan.take_morph_bank() else {
            return false;
        };
        let sample_rate = self.plan.sample_rate();
        let ok = bank.evaluate_and_apply(
            target,
            frames,
            sample_rate,
            snap,
            &mut self.plan,
            Some(&mut self.current_parameter_values),
        );
        self.plan.set_morph_bank(Some(bank));
        ok
    }

    pub fn morph_bank(&self) -> Option<&morph::MorphBank> {
        self.plan.morph_bank()
    }

    pub fn clear_morph_bank(&mut self) {
        self.plan.set_morph_binding(None);
        self.plan.set_morph_bank(None);
    }

    /// Set the exponential morph smoothing time constant in milliseconds (`0.0` = instant).
    /// Zero allocations, audio-thread safe.
    #[inline]
    pub fn set_morph_smoothing_ms(&mut self, ms: f32) {
        if let Some(bank) = self.plan.morph_bank_mut() {
            bank.set_smoothing_ms(ms);
        }
    }

    /// Current morph smoothing time constant in milliseconds.
    #[inline]
    pub fn morph_smoothing_ms(&self) -> f32 {
        self.plan.morph_bank().map_or(
            morph::DEFAULT_MORPH_SMOOTHING_MS,
            morph::MorphBank::smoothing_ms,
        )
    }

    /// Current smoothed `(x, y)` morph position.
    #[inline]
    pub fn morph_position(&self) -> (f32, f32) {
        self.plan
            .morph_bank()
            .map_or((0.0, 0.0), morph::MorphBank::position)
    }

    /// RT-safe per-block 1D `A <-> B` morph update (`morph` in `0.0..=1.0`).
    /// Zero heap allocations, zero locks.
    #[inline]
    pub fn apply_morph_1d(&mut self, morph: f32) -> bool {
        self.apply_morph_1d_for_frames(morph, self.max_frames)
    }

    /// RT-safe 1D `A <-> B` morph update with an explicit block frame count for smoothing.
    /// Zero heap allocations, zero locks.
    #[inline]
    pub fn apply_morph_1d_for_frames(&mut self, morph: f32, frames: usize) -> bool {
        self.apply_morph_inner((morph, 0.0), frames, false)
    }

    /// RT-safe per-block 2D XY (`A/B/C/D`) bilinear morph update (`x, y` in `0.0..=1.0`).
    /// Zero heap allocations, zero locks.
    #[inline]
    pub fn apply_morph_2d(&mut self, x: f32, y: f32) -> bool {
        self.apply_morph_2d_for_frames(x, y, self.max_frames)
    }

    /// RT-safe 2D XY bilinear morph update with an explicit block frame count for smoothing.
    /// Zero heap allocations, zero locks.
    #[inline]
    pub fn apply_morph_2d_for_frames(&mut self, x: f32, y: f32, frames: usize) -> bool {
        self.apply_morph_inner((x, y), frames, false)
    }

    /// RT-safe immediate (unsmoothed) 1D morph snap. Zero heap allocations, zero locks.
    #[inline]
    pub fn snap_morph_1d(&mut self, morph: f32) -> bool {
        self.apply_morph_inner((morph, 0.0), self.max_frames, true)
    }

    /// RT-safe immediate (unsmoothed) 2D XY morph snap. Zero heap allocations, zero locks.
    #[inline]
    pub fn snap_morph_2d(&mut self, x: f32, y: f32) -> bool {
        self.apply_morph_inner((x, y), self.max_frames, true)
    }

    /// Fixed public host slots; a slot may be unbound in a given project.
    pub fn bound_graph_parameter(&self, slot: u32) -> Option<u64> {
        self.slot_bindings.get(&slot).copied()
    }

    fn parameter_for_id(&self, id: u64, fixed_slots: bool) -> Option<&HostParameter> {
        let graph_id = if fixed_slots {
            let slot = u32::try_from(id.checked_sub(u64::from(HOST_SLOT_BASE))?).ok()?;
            self.slot_bindings.get(&slot).copied()?
        } else {
            id
        };
        self.host_parameters
            .iter()
            .find(|entry| entry.id == graph_id)
    }

    /// Prepared parameter changes may be applied between blocks. The host must
    /// map its stable public parameter IDs to node-local IDs before this call.
    pub fn set_parameter(&mut self, node: NodeId, parameter: u32, value: f32) -> bool {
        if let Some(descriptor) = self
            .host_parameters
            .iter()
            .find(|entry| entry.node == node && entry.local_id == parameter)
            && (descriptor.to_normalized(value).is_none()
                || (descriptor.discrete && value.fract() != 0.0))
        {
            return false;
        }
        if !self.plan.set_parameter(node, parameter, value) {
            return false;
        }
        if let Some(index) = self
            .host_parameters
            .iter()
            .position(|entry| entry.node == node && entry.local_id == parameter)
        {
            self.current_parameter_values[index] = value;
        }
        self.refresh_loop_parameter_values(node);
        true
    }

    /// A public target batch is checked in full before changing any kernel.
    /// Shares the same atomic batch preflight (`validate_parameter_for_batch`)
    /// as [`parameter_transactions::ParameterTransactionRing::apply_atomic_batch`]
    /// so unguaranteed custom nodes cannot trigger partial side effects before a
    /// later edit rejects. Call between blocks; descriptors were allocated during
    /// preparation.
    pub fn set_parameter_batch(&mut self, edits: &[(u32, u32, f64)]) -> bool {
        let multi_edit = edits.len() > 1;
        if edits.is_empty()
            || edits.iter().any(|&(node, id, value)| {
                !value.is_finite()
                    || !self.host_parameters.iter().any(|entry| {
                        entry.node == u64::from(node)
                            && entry.local_id == id
                            && entry.to_normalized(value as f32).is_some()
                            && (!entry.discrete || value.fract() == 0.)
                    })
                    || !self.plan.validate_parameter_for_batch(
                        node.into(),
                        id,
                        value as f32,
                        multi_edit,
                    )
            })
        {
            return false;
        }
        for &(node, id, value) in edits {
            if !self.set_parameter(node.into(), id, value as f32) {
                return false;
            }
        }
        true
    }

    /// Validate host/script event admission against the current sole DSP owner.
    pub fn validate_events(&self, events: &[TimedEvent], frames: usize) -> Result<(), NativeError> {
        self.plan
            .validate_events(events, frames)
            .map_err(NativeError::Event)
    }

    pub fn load_sample_stereo(&mut self, node: NodeId, stereo: Vec<f32>, source_rate: f32) -> bool {
        self.plan.load_sample_stereo(node, stereo, source_rate)
    }

    /// Bind `target` to `source`'s prepared PCM (one allocation, own cursors).
    pub fn share_sample_region(&mut self, source: NodeId, target: NodeId) -> bool {
        self.plan.share_sample_region(source, target)
    }

    pub fn load_partials_target(
        &mut self,
        node: NodeId,
        target: u32,
        partials: PartialSet,
    ) -> bool {
        self.plan.load_partials_target(node, target, partials)
    }

    pub fn receive_resource(
        &mut self,
        node: NodeId,
        slot: u32,
        kind: u32,
        meta: &[f32],
        data: &[f32],
    ) -> bool {
        self.plan.load_node_resource(node, slot, kind, meta, data)
    }

    /// Apply a strictly real-time-safe command on the audio thread (zero heap
    /// allocations and zero heap deallocations).
    pub fn apply_command_rt(&mut self, node: NodeId, opcode: u32, args: &[f32]) -> bool {
        self.plan.apply_node_command_rt(node, opcode, args)
    }

    /// Apply a node-defined command between process blocks through the generic
    /// `manifold-node-v1` command port.
    pub fn apply_command(&mut self, node: NodeId, opcode: u32, args: &[f32]) -> bool {
        self.plan.apply_node_command(node, opcode, args)
    }

    /// Replace all active modulation routes in the compiled graph from
    /// pre-encoded `MOD_SET_ROUTE` 12-float command buffers (zero allocations,
    /// RT-safe for audio-thread preset switching).
    pub fn replace_modulation_routes(&mut self, commands: &[[f32; 12]]) {
        let _ = self
            .plan
            .apply_node_command(0, manifold_node::graph_cmd::MOD_CLEAR_ROUTES, &[]);
        for cmd in commands {
            let _ = self
                .plan
                .apply_node_command(0, manifold_node::graph_cmd::MOD_SET_ROUTE, cmd);
        }
    }

    /// Off-callback readback of a typed resource slice (or `(total_meta, total_data)`
    /// size probe when both output slices are empty) through `manifold-node-v1`.
    pub fn export_resource(
        &self,
        node: NodeId,
        slot: u32,
        kind: u32,
        offset: u32,
        meta_out: &mut [f32],
        data_out: &mut [f32],
    ) -> Option<(usize, usize)> {
        self.plan
            .export_node_resource(node, slot, kind, offset, meta_out, data_out)
    }

    /// Bind `target` to `source`'s prepared resource in `slot` without copying.
    pub fn share_node_resource(&mut self, source: NodeId, target: NodeId, slot: u32) -> bool {
        self.plan.share_node_resource(source, target, slot)
    }

    /// Attach or clear a piecewise [`manifold_core::TempoMap`] driving per-block
    /// [`manifold_core::TransportSpan`] evaluation.
    pub fn set_tempo_map(&mut self, map: Option<manifold_core::TempoMap>) {
        self.plan.set_tempo_map(map);
    }

    pub fn tempo_map(&self) -> Option<&manifold_core::TempoMap> {
        self.plan.tempo_map()
    }

    pub fn set_transport_loop_ppq(&mut self, loop_ppq: Option<(f64, f64)>) {
        self.plan.set_transport_loop_ppq(loop_ppq);
    }

    pub fn set_transport_sample(&mut self, sample: u64) {
        self.plan.set_transport_sample(sample);
    }

    pub fn transport_sample(&self) -> u64 {
        self.plan.transport_sample()
    }

    pub fn transport_span(&self) -> manifold_core::TransportSpan {
        self.plan.transport_span()
    }

    pub fn sample_rate(&self) -> f32 {
        self.plan.sample_rate()
    }

    pub fn max_frames(&self) -> usize {
        self.max_frames
    }

    /// Default MIDI/event target node in this prepared graph (`MidiInput` if
    /// present, else the first active event-accepting node).
    pub fn default_event_node(&self) -> Option<NodeId> {
        self.plan.default_event_node()
    }

    pub fn parallel_dag_max_width(&self) -> usize {
        self.plan.parallel_dag_max_width()
    }

    pub fn plan(&self) -> &ExecutionPlan {
        &self.plan
    }

    pub fn plan_mut(&mut self) -> &mut ExecutionPlan {
        &mut self.plan
    }

    /// Render one host block across `pool` workers using the compiled graph's
    /// static parallel DAG. Falls back cleanly to sequential execution when the
    /// pool has zero workers, the DAG is narrow, or custom MIDI outputs are routed.
    pub fn process_parallel(
        &mut self,
        pool: &AudioWorkerPool,
        block: AudioBlock<'_>,
    ) -> Result<(), NativeError> {
        if self.plan.io_layout().is_some() {
            return Err(NativeError::Io(IoError::DeclaredBusesRequired));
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
        if frames == 0 {
            return if events.is_empty() {
                Ok(())
            } else {
                Err(NativeError::Event(EventError::OffsetOutOfRange))
            };
        }
        let input = main.unwrap_or([&self.silence[..frames], &self.silence[..frames]]);
        if let Some(sc) = sidechain {
            if events.is_empty() {
                self.plan
                    .process_parallel_with_sidechain(pool, input, sc, output, frames);
                Ok(())
            } else {
                // Validate and execute sequentially when sidechain + timed events are both active.
                self.plan
                    .process_with_events_sidechain(input, Some(sc), output, events)
                    .map_err(NativeError::Event)
            }
        } else {
            self.plan
                .process_parallel_with_events(pool, input, output, events, frames)
                .map_err(NativeError::Event)
        }
    }

    /// Parallel multi-bus counterpart to [`Self::process_io`] across `pool` workers.
    pub fn process_io_parallel(
        &mut self,
        pool: &AudioWorkerPool,
        inputs: &InputBuffers<'_, '_, '_>,
        outputs: &mut OutputBuffers<'_, '_, '_>,
        events: &[TimedEvent],
        frames: usize,
    ) -> Result<(), NativeError> {
        if frames > self.max_frames {
            return Err(NativeError::BlockTooLarge);
        }
        self.plan
            .process_io_parallel(pool, inputs, outputs, events, frames)
            .map_err(NativeError::Io)
    }

    pub fn load_main_temporal_frames(
        &mut self,
        node: NodeId,
        frames: Vec<TemporalFrame>,
        recipe: MainTemporalRecipe,
    ) -> bool {
        let (meta, data) = encode_temporal_frames_resource(&frames, &recipe);
        self.plan
            .load_node_resource(node, 0, resource::TEMPORAL_RAW_FRAMES, &meta, &data)
    }

    pub fn set_main_temporal_speed(&mut self, node: NodeId, speed: f32) -> bool {
        self.plan
            .apply_node_command(node, CMD_SET_TEMPORAL_SPEED, &[speed])
    }

    /// Render one host block without allocating. Missing buses are silence.
    /// Events use offsets within this block and are checked before any output
    /// is written. The host may pass any block length up to the prepared limit.
    pub fn process(&mut self, block: AudioBlock<'_>) -> Result<(), NativeError> {
        if self.plan.io_layout().is_some() {
            return Err(NativeError::Io(IoError::DeclaredBusesRequired));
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
        if frames == 0 {
            return if events.is_empty() {
                Ok(())
            } else {
                Err(NativeError::Event(EventError::OffsetOutOfRange))
            };
        }
        let input = main.unwrap_or([&self.silence[..frames], &self.silence[..frames]]);
        self.plan
            .process_with_events_sidechain(input, sidechain, output, events)
            .map_err(NativeError::Event)
    }

    /// Apply normalized graph controls at exact offsets. Host IDs come from a
    /// restored project; all queues are validated before rendering any output.
    /// The event scratch is allocated during prepare and never grows here.
    pub fn process_automated(
        &mut self,
        block: AudioBlock<'_>,
        automation: &[TimedAutomation],
    ) -> Result<(), NativeError> {
        self.process_automated_impl(block, automation, false)
    }

    /// The VST3-facing automation path uses a fixed set of 128 macro IDs.
    /// Bindings are restored with the project, so graph edits cannot renumber
    /// host automation lanes.
    pub fn process_host_automated(
        &mut self,
        block: AudioBlock<'_>,
        automation: &[TimedAutomation],
    ) -> Result<(), NativeError> {
        self.process_automated_impl(block, automation, true)
    }

    fn process_automated_impl(
        &mut self,
        block: AudioBlock<'_>,
        automation: &[TimedAutomation],
        fixed_slots: bool,
    ) -> Result<(), NativeError> {
        if self.plan.io_layout().is_some() {
            return Err(NativeError::Io(IoError::DeclaredBusesRequired));
        }
        if automation.is_empty() {
            return self.process(block);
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
        self.validate_automation(frames, events, automation, fixed_slots)?;
        if frames == 0 {
            for point in automation {
                let descriptor = self
                    .parameter_for_id(point.id, fixed_slots)
                    .expect("validated ID");
                let value = descriptor
                    .from_normalized(point.normalized)
                    .expect("validated normalized value");
                let node = descriptor.node;
                let local_id = descriptor.local_id;
                let applied = self.set_parameter(node, local_id, value);
                debug_assert!(applied);
            }
            return Ok(());
        }
        let [left_out, right_out] = output;
        let [main_left, main_right] =
            main.unwrap_or([&self.silence[..frames], &self.silence[..frames]]);
        let mut start = 0;
        let mut point_index = 0;
        let mut event_index = 0;
        while start < frames {
            while point_index < automation.len() && automation[point_index].offset == start {
                let point = automation[point_index];
                let descriptor = self
                    .parameter_for_id(point.id, fixed_slots)
                    .expect("validated ID");
                let value = descriptor
                    .from_normalized(point.normalized)
                    .expect("validated normalized value");
                let node = descriptor.node;
                let local_id = descriptor.local_id;
                let applied = self.plan.set_parameter(node, local_id, value);
                debug_assert!(applied);
                if let Some(index) = self
                    .host_parameters
                    .iter()
                    .position(|entry| entry.node == node && entry.local_id == local_id)
                {
                    self.current_parameter_values[index] = value;
                }
                Self::sync_loop_parameter_values(
                    &self.plan,
                    &self.host_parameters,
                    &mut self.current_parameter_values,
                    node,
                );
                point_index += 1;
            }
            let end = automation
                .get(point_index)
                .map_or(frames, |point| point.offset);
            self.event_scratch.clear();
            while event_index < events.len() && events[event_index].offset < end {
                let mut event = events[event_index];
                event.offset -= start;
                self.event_scratch.push(event);
                event_index += 1;
            }
            self.plan
                .process_with_events_sidechain(
                    [&main_left[start..end], &main_right[start..end]],
                    sidechain.map(|[left, right]| [&left[start..end], &right[start..end]]),
                    [&mut left_out[start..end], &mut right_out[start..end]],
                    &self.event_scratch,
                )
                .map_err(NativeError::Event)?;
            start = end;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use manifold_core::events::EventKind;
    use manifold_core::graph::{Connection, NodeKind, NodeSpec};

    fn stereo_graph() -> GraphDescription {
        GraphDescription {
            nodes: vec![
                NodeSpec {
                    id: 1,
                    kind: NodeKind::InputRaw,
                },
                NodeSpec {
                    id: 2,
                    kind: NodeKind::InputSidechain,
                },
                NodeSpec {
                    id: 3,
                    kind: NodeKind::Sum2 {
                        gain_a: 1.0,
                        gain_b: 1.0,
                    },
                },
                NodeSpec {
                    id: 4,
                    kind: NodeKind::Output,
                },
            ],
            connections: vec![
                Connection {
                    from: 1,
                    to: 3,
                    input_port: 0,
                    output_port: 0,
                },
                Connection {
                    from: 2,
                    to: 3,
                    input_port: 1,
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

    #[test]
    fn separate_buses_and_missing_buses_render_at_variable_block_sizes() {
        let mut processor = NativeProcessor::prepare(&stereo_graph(), 48_000.0, 128).unwrap();
        for frames in [16, 128, 31] {
            let main = vec![0.25; frames];
            let side = vec![-0.5; frames];
            let mut left = vec![0.0; frames];
            let mut right = vec![0.0; frames];
            processor
                .process(AudioBlock {
                    main: Some([&main, &main]),
                    sidechain: Some([&side, &side]),
                    output: [&mut left, &mut right],
                    events: &[],
                })
                .unwrap();
            assert_eq!(left, vec![-0.25; frames]);
            assert_eq!(right, left);
            processor
                .process(AudioBlock {
                    main: Some([&main, &main]),
                    sidechain: None,
                    output: [&mut left, &mut right],
                    events: &[],
                })
                .unwrap();
            assert_eq!(left, vec![0.25; frames]);
            processor
                .process(AudioBlock {
                    main: None,
                    sidechain: Some([&side, &side]),
                    output: [&mut left, &mut right],
                    events: &[],
                })
                .unwrap();
            assert_eq!(left, vec![-0.5; frames]);
        }
    }

    #[test]
    fn rejects_bad_buffers_before_touching_output() {
        let mut processor = NativeProcessor::prepare(&stereo_graph(), 48_000.0, 16).unwrap();
        let main = [1.0; 17];
        let mut left = [9.0; 17];
        let mut right = [9.0; 17];
        assert_eq!(
            processor.process(AudioBlock {
                main: Some([&main, &main]),
                sidechain: None,
                output: [&mut left, &mut right],
                events: &[]
            }),
            Err(NativeError::BlockTooLarge)
        );
        assert_eq!(left, [9.0; 17]);
        let mut short = [9.0; 15];
        assert_eq!(
            processor.process(AudioBlock {
                main: None,
                sidechain: None,
                output: [&mut left[..16], &mut short],
                events: &[]
            }),
            Err(NativeError::ChannelLengthMismatch)
        );
        assert_eq!(left, [9.0; 17]);
    }

    #[test]
    fn timed_midi_event_enters_native_graph_at_its_frame() {
        let graph = GraphDescription {
            nodes: vec![
                NodeSpec {
                    id: 1,
                    kind: NodeKind::VoiceSynth,
                },
                NodeSpec {
                    id: 2,
                    kind: NodeKind::Output,
                },
            ],
            connections: vec![Connection {
                from: 1,
                to: 2,
                input_port: 0,
                output_port: 0,
            }],
        };
        let mut processor = NativeProcessor::prepare(&graph, 48_000.0, 128).unwrap();
        let mut left = [0.0; 128];
        let mut right = [0.0; 128];
        let note = TimedEvent {
            offset: 40,
            node: 1,
            kind: EventKind::NoteOn {
                channel: 0,
                note: 60,
                velocity: 127,
            },
        };
        processor
            .process(AudioBlock {
                main: None,
                sidechain: None,
                output: [&mut left, &mut right],
                events: &[note],
            })
            .unwrap();
        assert_eq!(left[..40], [0.0; 40]);
        assert!(left[41..].iter().any(|sample| sample.abs() > 0.0001));
        let invalid = TimedEvent {
            offset: 128,
            ..note
        };
        left.fill(9.0);
        assert_eq!(
            processor.process(AudioBlock {
                main: None,
                sidechain: None,
                output: [&mut left, &mut right],
                events: &[invalid]
            }),
            Err(NativeError::Event(EventError::OffsetOutOfRange))
        );
        assert_eq!(left, [9.0; 128]);
    }
}
