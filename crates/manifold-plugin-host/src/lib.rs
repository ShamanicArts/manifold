//! Shared plug-in graph runtime shared by the CLAP and VST3 adapters.
//!
//! Owns lock-free audio-thread runtime swaps, capture/route/parameter/event/spectrum
//! mailboxes, state snapshot publication, JS project script orchestration and
//! the editor companion protocol so format crates only implement CLAP or VST3
//! ABI glue.

pub mod capture;
pub mod diagnostics;
pub mod editor;
pub mod lifecycle;
pub mod live_edits;
mod mcp_backend;
pub mod network;
pub mod product;
pub mod script;

pub use manifold_core::custom_node::{QualityMode, QualityTier};
pub use network::{
    LinkTransportMailbox, NetworkBridge, NetworkConfig, NetworkHostEvent, NetworkParamEdit,
    NetworkStatus,
};

use std::collections::BTreeMap;
use std::ptr::null_mut;
use std::sync::atomic::{
    AtomicBool, AtomicI32, AtomicPtr, AtomicU8, AtomicU32, AtomicU64, Ordering, fence,
};
use std::sync::{Arc, Mutex, OnceLock};

use crossbeam_queue::ArrayQueue;
use manifold_core::custom_node::NodeRegistry;
use manifold_core::events::{EventKind, TimedEvent};
use manifold_native::WaitFreeRetirementRing;
use manifold_native::capture_mailbox::{AudioCaptureWorker, CaptureMailbox, CapturedWindow};
use manifold_native::host_buffers::{HostBuffers, IoHostBuffers};
use manifold_native::host_transport::{CaptureWindow, HostBarClock};
use manifold_native::host_values::ValueBank;
use manifold_native::live_events::EventMailbox;
use manifold_native::live_parameters::ParameterMailbox;
use manifold_native::live_routes::RouteMailbox;
use manifold_native::loop_state_mailbox::{LoopStateCache, LoopStateMailbox, LoopStateWorker};
use manifold_native::parameters::{
    HOST_SLOT_BASE, HostParameter, HostSlots, HostSurface, TimedAutomation, host_slots,
    normalized_host_values,
};
use manifold_native::project::{NativeProject, PreparedNativeProject};
use manifold_native::visual_analysis::{OutputSpectrum, SpectrumMailbox};
use manifold_project_js::package::ProjectPackage;
use manifold_project_js::worker::ProjectScriptWorker;

static DEFAULT_NODE_REGISTRY: OnceLock<Arc<NodeRegistry>> = OnceLock::new();

/// Install the custom node factories every host built with [`GraphHost::new`]
/// in this process resolves. A plug-in product that ships custom DSP calls
/// this once, before the host creates its first instance; the CLAP and VST3
/// adapters then parse, prepare, automate and save projects containing those
/// nodes. Returns `false` when a registry was already installed or read.
pub fn install_node_registry(registry: Arc<NodeRegistry>) -> bool {
    DEFAULT_NODE_REGISTRY.set(registry).is_ok()
}

/// The process registry from [`install_node_registry`], or an empty one.
pub fn default_node_registry() -> Arc<NodeRegistry> {
    Arc::clone(DEFAULT_NODE_REGISTRY.get_or_init(|| Arc::new(NodeRegistry::new())))
}

pub const MAX_AUTOMATION: usize = 4096;
pub const MAX_NOTES: usize = 1024;

#[derive(Clone, Copy)]
pub struct ProductMeta {
    pub name: &'static str,
    pub id: &'static str,
    pub exported: bool,
}

const CPU_WINDOW_SIZE: usize = 32;
const OVERLOAD_TIER1_LOAD: f32 = 0.85;
const OVERLOAD_TIER2_LOAD: f32 = 0.98;
const OVERLOAD_RECOVERY_LOAD: f32 = 0.60;
const OVERLOAD_TIER1_BLOCKS: u32 = 8;
const OVERLOAD_TIER2_BLOCKS: u32 = 6;
const OVERLOAD_RECOVERY_MS: f64 = 750.0;

/// Snapshot of lock-free real-time CPU load and overload hysteresis telemetry.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CpuTelemetrySnapshot {
    pub last_block_us: u32,
    pub peak_block_us: u32,
    pub avg_block_us: u32,
    pub budget_us: u32,
    pub avg_cpu_load: f32,
    pub overload_level: u8,
    pub overload_events: u32,
    pub overrun_count: u32,
}

impl CpuTelemetrySnapshot {
    pub fn to_json(&self) -> serde_json::Value {
        let rounded_load = ((f64::from(self.avg_cpu_load)) * 10_000.0).round() / 10_000.0;
        let last_load = if self.budget_us > 0 {
            ((f64::from(self.last_block_us) / f64::from(self.budget_us)) * 10_000.0).round()
                / 10_000.0
        } else {
            0.0
        };
        serde_json::json!({
            "lastBlockUs": self.last_block_us,
            "peakBlockUs": self.peak_block_us,
            "avgBlockUs": self.avg_block_us,
            "quantumUs": self.budget_us,
            "cpuLoad": last_load,
            "avgCpuLoad": rounded_load,
            "overloadLevel": self.overload_level,
            "overloadEvents": self.overload_events,
            "overrunCount": self.overrun_count,
        })
    }
}

/// Wait-free atomic mailbox for real-time audio-block CPU telemetry.
/// Written exclusively on the audio thread with zero locks or heap allocations.
pub struct CpuTelemetry {
    last_block_us: AtomicU32,
    peak_block_us: AtomicU32,
    avg_block_us: AtomicU32,
    budget_us: AtomicU32,
    avg_cpu_load_bits: AtomicU32,
    overload_level: AtomicU8,
    overload_events: AtomicU32,
    overrun_count: AtomicU32,
}

impl CpuTelemetry {
    pub const fn new() -> Self {
        Self {
            last_block_us: AtomicU32::new(0),
            peak_block_us: AtomicU32::new(0),
            avg_block_us: AtomicU32::new(0),
            budget_us: AtomicU32::new(0),
            avg_cpu_load_bits: AtomicU32::new(0),
            overload_level: AtomicU8::new(0),
            overload_events: AtomicU32::new(0),
            overrun_count: AtomicU32::new(0),
        }
    }

    #[allow(clippy::too_many_arguments)]
    #[inline]
    pub fn store(
        &self,
        last_block_us: u32,
        avg_block_us: u32,
        budget_us: u32,
        avg_cpu_load: f32,
        overload_level: u8,
        overload_events: u32,
        overrun: bool,
    ) {
        self.last_block_us.store(last_block_us, Ordering::Relaxed);
        let prev_peak = self.peak_block_us.load(Ordering::Relaxed);
        if last_block_us > prev_peak {
            self.peak_block_us.store(last_block_us, Ordering::Relaxed);
        }
        self.avg_block_us.store(avg_block_us, Ordering::Relaxed);
        self.budget_us.store(budget_us, Ordering::Relaxed);
        self.avg_cpu_load_bits
            .store(avg_cpu_load.to_bits(), Ordering::Relaxed);
        self.overload_level.store(overload_level, Ordering::Relaxed);
        self.overload_events
            .store(overload_events, Ordering::Relaxed);
        if overrun {
            self.overrun_count.fetch_add(1, Ordering::Relaxed);
        }
    }

    pub fn snapshot(&self) -> CpuTelemetrySnapshot {
        let raw_load = f32::from_bits(self.avg_cpu_load_bits.load(Ordering::Relaxed));
        CpuTelemetrySnapshot {
            last_block_us: self.last_block_us.load(Ordering::Relaxed),
            peak_block_us: self.peak_block_us.load(Ordering::Relaxed),
            avg_block_us: self.avg_block_us.load(Ordering::Relaxed),
            budget_us: self.budget_us.load(Ordering::Relaxed),
            avg_cpu_load: if raw_load.is_finite() && raw_load >= 0.0 {
                raw_load
            } else {
                0.0
            },
            overload_level: self.overload_level.load(Ordering::Relaxed).min(2),
            overload_events: self.overload_events.load(Ordering::Relaxed),
            overrun_count: self.overrun_count.load(Ordering::Relaxed),
        }
    }

    pub fn to_json(&self) -> serde_json::Value {
        self.snapshot().to_json()
    }
}

impl Default for CpuTelemetry {
    fn default() -> Self {
        Self::new()
    }
}

/// Audio-thread rolling 32-block CPU load window and overload hysteresis tracker
/// (matches `packages/manifold/prepared-processor.js` constants 1:1).
pub struct CpuLoadTracker {
    window_us: [f32; CPU_WINDOW_SIZE],
    window_index: usize,
    window_count: usize,
    tier1_streak: u32,
    tier2_streak: u32,
    recovery_streak: u32,
    overload_level: u8,
    overload_events: u32,
    ui_telemetry_frames: u32,
}

impl CpuLoadTracker {
    pub const fn new() -> Self {
        Self {
            window_us: [0.0; CPU_WINDOW_SIZE],
            window_index: 0,
            window_count: 0,
            tier1_streak: 0,
            tier2_streak: 0,
            recovery_streak: 0,
            overload_level: 0,
            overload_events: 0,
            ui_telemetry_frames: 0,
        }
    }
}

impl Default for CpuLoadTracker {
    fn default() -> Self {
        Self::new()
    }
}

pub struct GraphRuntime<E> {
    pub generation: u64,
    pub sample_rate: f64,
    pub capture_worker: Option<AudioCaptureWorker>,
    pub loop_mailbox: Option<Arc<LoopStateMailbox>>,
    pub loop_worker: Option<LoopStateWorker>,
    pub preserve_capture_history: bool,
    pub values: Arc<ValueBank>,
    pub prepared: PreparedNativeProject,
    pub spectrum: OutputSpectrum,
    pub buffers: HostBuffers,
    pub io_buffers: Option<IoHostBuffers>,
    pub extra: E,
    pub max_frames: usize,
    pub automation: Vec<TimedAutomation>,
    pub param_base: Vec<f32>,
    pub param_mod: Vec<f32>,
    pub automation_has_value: bool,
    pub events: Vec<TimedEvent>,
    pub slot_indices: BTreeMap<usize, Option<usize>>,
    /// Pre-computed host parameter descriptors for every exposed slot, including
    /// slots whose DSP node was pruned out of the compiled `ExecutionPlan`.
    pub slot_descriptors: BTreeMap<usize, Option<HostParameter>>,
    /// Pre-encoded `MOD_SET_ROUTE` commands per factory preset (`None` if the
    /// preset does not specify `modRoutes`, `Some(vec)` including `Some(vec![])`
    /// when it does). Allocated once off the audio thread.
    pub preset_mod_commands: Vec<Option<Vec<[f32; 12]>>>,
    /// Pre-allocated audio-thread staging buffer for lock-free `ModTelemetryMailbox` export.
    pub mod_telemetry_scratch: Box<[f32]>,
    /// Pre-discovered `(node_id, slot)` meter targets allocated once off the audio thread.
    pub meter_targets: Box<[(u64, u32)]>,
    pub midi_node: Option<u64>,
    pub midi_nodes: Vec<u64>,
    pub midi_out_nodes: Vec<u64>,
    pub cpu_tracker: CpuLoadTracker,
}

pub struct StateSnapshot {
    pub bytes: Arc<Vec<u8>>,
    pub descriptors: HostSlots,
    pub values: Arc<ValueBank>,
    pub loop_cache: Option<LoopStateCache>,
    pub capture_mailbox: Option<Arc<CaptureMailbox>>,
    pub package: Option<Arc<ProjectPackage>>,
}

pub struct Publication {
    pub committed: StateSnapshot,
    pub staged: Vec<(u64, StateSnapshot)>,
    pub route_generation: Option<u64>,
    pub parameter_generation: Option<u64>,
}

impl Publication {
    pub fn acknowledge(&mut self, generation: u64) {
        if let Some(index) = self.staged.iter().position(|(id, _)| *id == generation) {
            let (_, snapshot) = self.staged.remove(index);
            self.committed = snapshot;
            self.staged.retain(|(id, _)| *id > generation);
            if self.route_generation == Some(generation) {
                self.route_generation = None;
            }
            if self.parameter_generation == Some(generation) {
                self.parameter_generation = None;
            }
        }
    }

    pub fn has_live_edit(&self) -> bool {
        self.route_generation.is_some() || self.parameter_generation.is_some()
    }
}

#[derive(Clone, Copy)]
pub enum ScriptEditKind {
    Graph,
    Route,
    Parameter,
    Event,
}

pub enum PackageUpdate {
    Preserve,
    Replace(Option<Arc<ProjectPackage>>),
}

pub struct InstalledScript {
    pub package: Option<Arc<ProjectPackage>>,
    pub worker: ProjectScriptWorker,
    pub parameter_baseline: Vec<u8>,
    pub ready_generation: u64,
    pub in_flight: Option<(u64, u64, ScriptEditKind)>,
    pub last_completed: Option<(u64, bool)>,
    pub call_generation: Option<u64>,
}

/// Bounded, lock-free MIDI event pushed from an editor's on-screen keyboard
/// or chord pads and drained on the audio thread with zero allocations.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GuiMidiEvent {
    NoteOn { note: u8, velocity: u8 },
    NoteOff { note: u8 },
    Panic,
}

/// Maximum number of float arguments in a lock-free `LiveNodeCommand`.
pub const MAX_NODE_CMD_ARGS: usize = 64;

/// Bounded, lock-free node or modulation command pushed from the main/editor
/// thread and drained on the audio thread with zero locks and zero allocations.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LiveNodeCommand {
    pub node_id: u64,
    pub opcode: u32,
    pub arg_len: u8,
    pub args: [f32; MAX_NODE_CMD_ARGS],
}

impl LiveNodeCommand {
    pub fn apply(node_id: u64, opcode: u32, slice: &[f32]) -> Option<Self> {
        if slice.len() > MAX_NODE_CMD_ARGS || !slice.iter().all(|v| v.is_finite()) {
            return None;
        }
        let mut args = [0.0f32; MAX_NODE_CMD_ARGS];
        args[..slice.len()].copy_from_slice(slice);
        Some(Self {
            node_id,
            opcode,
            arg_len: slice.len() as u8,
            args,
        })
    }

    pub fn mod_set_route(route_args: [f32; 12]) -> Self {
        let mut args = [0.0f32; MAX_NODE_CMD_ARGS];
        args[..12].copy_from_slice(&route_args);
        Self {
            node_id: 0,
            opcode: 2, // `graph_cmd::MOD_SET_ROUTE`
            arg_len: 12,
            args,
        }
    }

    pub fn mod_remove_route(slot: u32) -> Self {
        let mut args = [0.0f32; MAX_NODE_CMD_ARGS];
        args[0] = slot as f32;
        Self {
            node_id: 0,
            opcode: 3, // `graph_cmd::MOD_REMOVE_ROUTE`
            arg_len: 1,
            args,
        }
    }

    pub fn mod_clear_routes() -> Self {
        Self {
            node_id: 0,
            opcode: 4, // `graph_cmd::MOD_CLEAR_ROUTES`
            arg_len: 0,
            args: [0.0f32; MAX_NODE_CMD_ARGS],
        }
    }
}

/// Lock-free seqlocked mailbox carrying solved RT `MorphBank` telemetry from
/// the audio thread to the editor UI (zero RT locks/allocs).
pub struct MorphTelemetryMailbox {
    sequence: AtomicU32,
    active: AtomicU32,
    mode: AtomicU32,
    site_count: AtomicU32,
    active_mask: AtomicU32,
    pruned_mask: AtomicU32,
    smoothed_x: AtomicU32,
    smoothed_y: AtomicU32,
    weights: [AtomicU32; manifold_native::MAX_VORONOI_SITES],
}

impl MorphTelemetryMailbox {
    pub fn new() -> Self {
        Self {
            sequence: AtomicU32::new(0),
            active: AtomicU32::new(0),
            mode: AtomicU32::new(0),
            site_count: AtomicU32::new(0),
            active_mask: AtomicU32::new(0),
            pruned_mask: AtomicU32::new(0),
            smoothed_x: AtomicU32::new(0),
            smoothed_y: AtomicU32::new(0),
            weights: std::array::from_fn(|_| AtomicU32::new(0)),
        }
    }

    pub fn publish(&self, snap: manifold_native::MorphTelemetrySnapshot) {
        self.sequence.fetch_add(1, Ordering::SeqCst);
        self.active.store(u32::from(snap.active), Ordering::SeqCst);
        self.mode.store(u32::from(snap.mode), Ordering::SeqCst);
        self.site_count
            .store(snap.site_count as u32, Ordering::SeqCst);
        self.active_mask
            .store(u32::from(snap.active_mask), Ordering::SeqCst);
        self.pruned_mask
            .store(u32::from(snap.pruned_mask), Ordering::SeqCst);
        self.smoothed_x
            .store(snap.smoothed_x.to_bits(), Ordering::SeqCst);
        self.smoothed_y
            .store(snap.smoothed_y.to_bits(), Ordering::SeqCst);
        for (dst, &w) in self.weights.iter().zip(snap.weights.iter()) {
            dst.store(w.to_bits(), Ordering::SeqCst);
        }
        self.sequence.fetch_add(1, Ordering::SeqCst);
    }

    pub fn snapshot(&self) -> Option<manifold_native::MorphTelemetrySnapshot> {
        for _ in 0..3 {
            let before = self.sequence.load(Ordering::SeqCst);
            if before == 0 || !before.is_multiple_of(2) {
                continue;
            }
            let active = self.active.load(Ordering::SeqCst) != 0;
            let mode = self.mode.load(Ordering::SeqCst) as u8;
            let site_count = (self.site_count.load(Ordering::SeqCst) as usize)
                .min(manifold_native::MAX_VORONOI_SITES);
            let active_mask = self.active_mask.load(Ordering::SeqCst) as u16;
            let pruned_mask = self.pruned_mask.load(Ordering::SeqCst) as u16;
            let smoothed_x = f32::from_bits(self.smoothed_x.load(Ordering::SeqCst));
            let smoothed_y = f32::from_bits(self.smoothed_y.load(Ordering::SeqCst));
            let mut weights = [0.0f32; manifold_native::MAX_VORONOI_SITES];
            for (dst, src) in weights.iter_mut().zip(self.weights.iter()) {
                *dst = f32::from_bits(src.load(Ordering::SeqCst));
            }
            let after = self.sequence.load(Ordering::SeqCst);
            if before == after {
                return Some(manifold_native::MorphTelemetrySnapshot {
                    active,
                    mode,
                    site_count,
                    active_mask,
                    pruned_mask,
                    smoothed_x,
                    smoothed_y,
                    weights,
                });
            }
        }
        None
    }
}

impl Default for MorphTelemetryMailbox {
    fn default() -> Self {
        Self::new()
    }
}

/// Off-audio compiled morph bank payload awaiting atomic audio-thread handoff.
pub struct PendingMorphInstall {
    /// Target morph bank slot (`0..MAX_MORPH_BANKS`), or `-1` to clear all slots.
    pub slot: i32,
    pub bank: Option<manifold_native::MorphBank>,
    pub binding: Option<manifold_native::MorphAxisBinding>,
    /// Pre-allocated slots filled on the audio thread with displaced/rejected banks
    /// so every `MorphBank` drops strictly off the audio thread during `reclaim()`.
    pub retired_banks: [Option<manifold_native::MorphBank>; manifold_core::graph::MAX_MORPH_BANKS],
}

impl PendingMorphInstall {
    pub fn new(
        slot: i32,
        bank: Option<manifold_native::MorphBank>,
        binding: Option<manifold_native::MorphAxisBinding>,
    ) -> Self {
        Self {
            slot,
            bank,
            binding,
            retired_banks: std::array::from_fn(|_| None),
        }
    }
}

/// Lock-free atomic pointer handoff + wait-free retirement ring for live `MorphBank`
/// swaps with zero audio-thread allocation or deallocation.
pub struct MorphSwapSlot {
    pending: AtomicPtr<PendingMorphInstall>,
    retired: WaitFreeRetirementRing<usize>,
}

impl MorphSwapSlot {
    pub fn new(capacity: usize) -> Self {
        Self {
            pending: AtomicPtr::new(std::ptr::null_mut()),
            retired: WaitFreeRetirementRing::new(capacity.max(4)),
        }
    }

    /// Stage a compiled morph install off the audio thread, freeing any unconsumed or
    /// previously retired banks safely off the audio thread.
    pub fn stage(&self, install: PendingMorphInstall) {
        self.reclaim();
        let boxed = Box::into_raw(Box::new(install));
        let prev = self.pending.swap(boxed, Ordering::AcqRel);
        if !prev.is_null() {
            // SAFETY: `prev` was created by `Box::into_raw` and never taken by the audio thread.
            unsafe {
                drop(Box::from_raw(prev));
            }
        }
    }

    /// Free retired `MorphBank` containers on the control thread.
    pub fn reclaim(&self) {
        while let Some(raw) = self.retired.pop() {
            let ptr = raw as *mut PendingMorphInstall;
            if !ptr.is_null() {
                // SAFETY: `ptr` was retired from `Box::into_raw` after audio-thread swap.
                unsafe {
                    drop(Box::from_raw(ptr));
                }
            }
        }
    }

    /// Audio-thread wait-free swap: installs any pending morph bank onto `processor` and
    /// retires the previous bank without allocating or freeing heap memory on the audio thread.
    pub fn drain_on_audio(&self, processor: &mut manifold_native::NativeProcessor) -> bool {
        let ptr = self.pending.swap(std::ptr::null_mut(), Ordering::AcqRel);
        if ptr.is_null() {
            return false;
        }
        // SAFETY: `ptr` was produced by `Box::into_raw` and exclusively claimed by `swap`.
        let mut install = unsafe { Box::from_raw(ptr) };
        if install.slot < 0 {
            for (slot, retired) in install.retired_banks.iter_mut().enumerate() {
                if let Ok(prev) = processor.replace_morph_bank_at(slot, None) {
                    *retired = prev;
                    processor.set_morph_binding_at(slot, None);
                }
            }
        } else {
            let slot = install.slot as usize;
            if slot < manifold_core::graph::MAX_MORPH_BANKS {
                if let Some(mut next_bank) = install.bank.take() {
                    processor.sync_morph_bank_prewarm(&mut next_bank);
                    if let Some(prev) = processor.morph_bank_at(slot) {
                        next_bank.carry_state_from(prev);
                    }
                    match processor.replace_morph_bank_at(slot, Some(next_bank)) {
                        Ok(displaced) => {
                            install.retired_banks[slot] = displaced;
                            if let Some(binding) = install.binding.take() {
                                processor.set_morph_binding_at(slot, Some(binding));
                            }
                        }
                        Err(rejected) => {
                            install.retired_banks[slot] = rejected.bank;
                        }
                    }
                } else if let Ok(prev) = processor.replace_morph_bank_at(slot, None) {
                    install.retired_banks[slot] = prev;
                    processor.set_morph_binding_at(slot, None);
                }
            }
        }
        let retired_raw = Box::into_raw(install) as usize;
        // If the retirement ring is unexpectedly full, intentionally avoid dropping on the RT thread.
        let _ = self.retired.push(retired_raw);
        true
    }
}

impl Drop for MorphSwapSlot {
    fn drop(&mut self) {
        let pending = self.pending.swap(std::ptr::null_mut(), Ordering::AcqRel);
        if !pending.is_null() {
            unsafe {
                drop(Box::from_raw(pending));
            }
        }
        self.reclaim();
    }
}

const MOD_TELEMETRY_DATA_LEN: usize =
    manifold_core::graph::MAX_MOD_SOURCES + manifold_core::graph::MAX_MOD_TARGETS * 4;

/// Lock-free seqlocked mailbox carrying live `ModulationTable` source & target
/// effective values from the audio thread to the editor UI (zero RT locks/allocs).
pub struct ModTelemetryMailbox {
    sequence: AtomicU32,
    source_count: AtomicU32,
    target_count: AtomicU32,
    active_routes: AtomicU32,
    data: Box<[AtomicU32]>,
}

pub struct ModTelemetrySnapshot {
    pub source_values: Vec<f32>,
    pub target_data: Vec<f32>,
    pub active_routes: u32,
}

impl ModTelemetryMailbox {
    pub fn new() -> Self {
        let data = (0..MOD_TELEMETRY_DATA_LEN)
            .map(|_| AtomicU32::new(0))
            .collect::<Vec<_>>()
            .into_boxed_slice();
        Self {
            sequence: AtomicU32::new(0),
            source_count: AtomicU32::new(0),
            target_count: AtomicU32::new(0),
            active_routes: AtomicU32::new(0),
            data,
        }
    }

    /// Wait-free audio-thread publication of the active prefix of `export_mod_telemetry`.
    pub fn publish(
        &self,
        source_count: usize,
        target_count: usize,
        active_routes: u32,
        src: &[f32],
    ) {
        let sc = source_count.min(manifold_core::graph::MAX_MOD_SOURCES);
        let tc = target_count.min(manifold_core::graph::MAX_MOD_TARGETS);
        let count = (sc + tc * 4).min(src.len()).min(self.data.len());
        self.sequence.fetch_add(1, Ordering::SeqCst);
        self.source_count.store(sc as u32, Ordering::SeqCst);
        self.target_count.store(tc as u32, Ordering::SeqCst);
        self.active_routes.store(active_routes, Ordering::SeqCst);
        for (dst, &val) in self.data[..count].iter().zip(&src[..count]) {
            dst.store(val.to_bits(), Ordering::SeqCst);
        }
        self.sequence.fetch_add(1, Ordering::SeqCst);
    }

    /// Non-blocking UI-thread read; returns `None` if never published or torn across retries.
    pub fn snapshot(&self) -> Option<ModTelemetrySnapshot> {
        for _ in 0..3 {
            let before = self.sequence.load(Ordering::SeqCst);
            if before == 0 || !before.is_multiple_of(2) {
                continue;
            }
            let sc = (self.source_count.load(Ordering::SeqCst) as usize)
                .min(manifold_core::graph::MAX_MOD_SOURCES);
            let tc = (self.target_count.load(Ordering::SeqCst) as usize)
                .min(manifold_core::graph::MAX_MOD_TARGETS);
            let active_routes = self.active_routes.load(Ordering::SeqCst);
            let mut source_values = Vec::with_capacity(sc);
            for slot in &self.data[..sc] {
                source_values.push(f32::from_bits(slot.load(Ordering::SeqCst)));
            }
            let target_len = tc * 4;
            let mut target_data = Vec::with_capacity(target_len);
            for slot in &self.data[sc..sc + target_len] {
                target_data.push(f32::from_bits(slot.load(Ordering::SeqCst)));
            }
            if before == self.sequence.load(Ordering::SeqCst) {
                return Some(ModTelemetrySnapshot {
                    source_values,
                    target_data,
                    active_routes,
                });
            }
        }
        None
    }
}

impl Default for ModTelemetryMailbox {
    fn default() -> Self {
        Self::new()
    }
}

/// Maximum total `(node_id, slot)` meter entries published per audio block.
pub const MAX_NODE_METER_SLOTS: usize = 256;

const MAX_METER_SLOTS_PER_NODE: u32 = 64;

/// Lock-free seqlocked mailbox carrying live per-node meter slots from the
/// audio thread to the editor UI (zero RT locks/allocs).
pub struct NodeMetersMailbox {
    sequence: AtomicU32,
    count: AtomicU32,
    node_ids: Box<[AtomicU32]>,
    slots: Box<[AtomicU32]>,
    values: Box<[AtomicU32]>,
}

impl NodeMetersMailbox {
    pub fn new() -> Self {
        let alloc = || {
            (0..MAX_NODE_METER_SLOTS)
                .map(|_| AtomicU32::new(0))
                .collect::<Vec<_>>()
                .into_boxed_slice()
        };
        Self {
            sequence: AtomicU32::new(0),
            count: AtomicU32::new(0),
            node_ids: alloc(),
            slots: alloc(),
            values: alloc(),
        }
    }

    /// Wait-free audio-thread publication of discovered `(node_id, slot)` meter targets.
    pub fn publish(&self, targets: &[(u64, u32)], mut read: impl FnMut(u64, u32) -> f32) {
        let count = targets.len().min(MAX_NODE_METER_SLOTS);
        let seq = self.sequence.load(Ordering::Relaxed);
        self.sequence.store(seq.wrapping_add(1), Ordering::Release);
        fence(Ordering::Release);
        self.count.store(count as u32, Ordering::Relaxed);
        for (((dst_node, dst_slot), dst_val), &(node_id, slot)) in self.node_ids[..count]
            .iter()
            .zip(&self.slots[..count])
            .zip(&self.values[..count])
            .zip(&targets[..count])
        {
            dst_node.store(node_id as u32, Ordering::Relaxed);
            dst_slot.store(slot, Ordering::Relaxed);
            dst_val.store(read(node_id, slot).to_bits(), Ordering::Relaxed);
        }
        fence(Ordering::Release);
        self.sequence.store(seq.wrapping_add(2), Ordering::Release);
    }

    /// Non-blocking UI-thread read; returns `None` if never published or torn across retries.
    pub fn snapshot(&self) -> Option<Vec<(u32, u32, f32)>> {
        for _ in 0..3 {
            let seq1 = self.sequence.load(Ordering::Acquire);
            if seq1 == 0 || !seq1.is_multiple_of(2) {
                continue;
            }
            let count = (self.count.load(Ordering::Relaxed) as usize).min(MAX_NODE_METER_SLOTS);
            let mut entries = Vec::with_capacity(count);
            for ((node_id, slot), value) in self.node_ids[..count]
                .iter()
                .zip(&self.slots[..count])
                .zip(&self.values[..count])
            {
                entries.push((
                    node_id.load(Ordering::Relaxed),
                    slot.load(Ordering::Relaxed),
                    f32::from_bits(value.load(Ordering::Relaxed)),
                ));
            }
            fence(Ordering::Acquire);
            let seq2 = self.sequence.load(Ordering::Acquire);
            if seq1 == seq2 {
                return Some(entries);
            }
        }
        None
    }
}

impl Default for NodeMetersMailbox {
    fn default() -> Self {
        Self::new()
    }
}

/// Tear-free snapshot of read-only active runtime metadata published by the
/// audio/lifecycle owner for main-thread host queries (CLAP, VST3, AUv3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RuntimeMetaSnapshot {
    pub latency_samples: u32,
    pub tail_samples: Option<u32>,
    pub midi_in_count: u32,
    pub midi_out_count: u32,
}

/// Lock-free two-channel runtime metadata publisher for main-thread host queries
/// (CLAP, VST3, AUv3).
///
/// Uses two strictly single-writer seqlock slots (one serialized by
/// `control_lock` for off-audio lifecycle calls, one wait-free for the single
/// audio thread) ordered by a monotonic `stamp`. Concurrent writers from
/// control and audio threads never touch the same seqlock sequence counter, so
/// writers can never corrupt the counter and readers always obtain a tear-free
/// [`RuntimeMetaSnapshot`] without dereferencing `current`.
#[cfg(test)]
type ControlWriteHook = Box<dyn Fn(u64) + Send + Sync>;

struct LatencyBank {
    stamp: AtomicU64,
    latency: AtomicU32,
}

impl LatencyBank {
    const fn new() -> Self {
        Self {
            stamp: AtomicU64::new(0),
            latency: AtomicU32::new(0),
        }
    }
}

struct MetaSlot {
    seq: AtomicU64,
    /// Dedicated single-writer sequence counter for `lat_banks`, incremented ONLY
    /// on real latency updates (never on `clear()`), so `clear()` churn cannot
    /// invalidate bounded latency reads.
    lat_seq: AtomicU64,
    stamp: AtomicU64,
    latency_stamp: AtomicU64,
    valid: AtomicBool,
    latency_samples: AtomicU32,
    tail_samples: AtomicU32,
    midi_in_count: AtomicU32,
    midi_out_count: AtomicU32,
    /// Double-buffered `(latency_stamp, latency_samples)` indexed by `(lat_seq >> 1) & 1`.
    /// While `lat_seq` is odd (`2k + 1`), the single writer writes bank `(k + 1) & 1`,
    /// leaving bank `k & 1` (the last completed write) immutable so wait-free
    /// scalar readers finish immediately even if the writer is suspended mid-write.
    lat_banks: [LatencyBank; 2],
    /// Single-atomic coherently committed latency for this slot (written only
    /// after `lat_seq` completes an even transition). Used only when all 4
    /// double-buffered attempts observe rapid concurrent latency commits on this
    /// slot, guaranteeing an untorn linearizable value published during the read.
    last_committed_latency: AtomicU32,
    #[cfg(test)]
    test_after_odd_seq: Mutex<Option<ControlWriteHook>>,
    #[cfg(test)]
    test_on_latency_read_attempt: Mutex<Option<ControlWriteHook>>,
}

impl MetaSlot {
    const INFINITE_TAIL: u32 = u32::MAX;

    const fn new() -> Self {
        Self {
            seq: AtomicU64::new(0),
            lat_seq: AtomicU64::new(0),
            stamp: AtomicU64::new(0),
            latency_stamp: AtomicU64::new(0),
            valid: AtomicBool::new(false),
            latency_samples: AtomicU32::new(0),
            tail_samples: AtomicU32::new(Self::INFINITE_TAIL),
            midi_in_count: AtomicU32::new(0),
            midi_out_count: AtomicU32::new(0),
            lat_banks: [LatencyBank::new(), LatencyBank::new()],
            last_committed_latency: AtomicU32::new(0),
            #[cfg(test)]
            test_after_odd_seq: Mutex::new(None),
            #[cfg(test)]
            test_on_latency_read_attempt: Mutex::new(None),
        }
    }

    /// Single-writer seqlock update. Caller MUST guarantee exclusive write
    /// ownership of this slot. Strictly wait-free (zero loops or CAS).
    fn write_exclusive(&self, stamp: u64, meta: Option<RuntimeMetaSnapshot>) {
        let seq = self.seq.load(Ordering::Relaxed);
        self.seq.store(seq.wrapping_add(1), Ordering::Release);
        fence(Ordering::Release);
        match meta {
            Some(m) => {
                let lat_seq = self.lat_seq.load(Ordering::Relaxed);
                let next_bank = (((lat_seq >> 1) + 1) & 1) as usize;
                self.lat_seq
                    .store(lat_seq.wrapping_add(1), Ordering::Release);
                fence(Ordering::Release);
                #[cfg(test)]
                if let Some(hook) = self.test_after_odd_seq.lock().unwrap().as_ref() {
                    hook(lat_seq.wrapping_add(1));
                }
                self.stamp.store(stamp, Ordering::Relaxed);
                self.latency_stamp.store(stamp, Ordering::Relaxed);
                self.latency_samples
                    .store(m.latency_samples, Ordering::Relaxed);
                let tail = m
                    .tail_samples
                    .map(|t| t.min(Self::INFINITE_TAIL - 1))
                    .unwrap_or(Self::INFINITE_TAIL);
                self.tail_samples.store(tail, Ordering::Relaxed);
                self.midi_in_count.store(m.midi_in_count, Ordering::Relaxed);
                self.midi_out_count
                    .store(m.midi_out_count, Ordering::Relaxed);
                self.valid.store(true, Ordering::Relaxed);
                self.lat_banks[next_bank]
                    .stamp
                    .store(stamp, Ordering::Relaxed);
                self.lat_banks[next_bank]
                    .latency
                    .store(m.latency_samples, Ordering::Relaxed);
                fence(Ordering::Release);
                self.lat_seq
                    .store(lat_seq.wrapping_add(2), Ordering::Release);
                self.last_committed_latency
                    .store(m.latency_samples, Ordering::Release);
            }
            None => {
                // Keep `lat_seq`, `lat_banks`, `latency_stamp`, and `latency_samples`
                // untouched so `clear()` never disturbs bounded latency readers.
                self.stamp.store(stamp, Ordering::Relaxed);
                self.valid.store(false, Ordering::Relaxed);
                self.tail_samples
                    .store(Self::INFINITE_TAIL, Ordering::Relaxed);
                self.midi_in_count.store(0, Ordering::Relaxed);
                self.midi_out_count.store(0, Ordering::Relaxed);
            }
        }
        fence(Ordering::Release);
        self.seq.store(seq.wrapping_add(2), Ordering::Release);
    }

    /// Single-writer seqlock update of latency only (preserves `stamp`/`valid`/tail/MIDI).
    fn write_latency_exclusive(&self, stamp: u64, latency: u32) {
        let seq = self.seq.load(Ordering::Relaxed);
        let lat_seq = self.lat_seq.load(Ordering::Relaxed);
        let next_bank = (((lat_seq >> 1) + 1) & 1) as usize;
        self.seq.store(seq.wrapping_add(1), Ordering::Release);
        self.lat_seq
            .store(lat_seq.wrapping_add(1), Ordering::Release);
        fence(Ordering::Release);
        #[cfg(test)]
        if let Some(hook) = self.test_after_odd_seq.lock().unwrap().as_ref() {
            hook(lat_seq.wrapping_add(1));
        }
        self.latency_stamp.store(stamp, Ordering::Relaxed);
        self.latency_samples.store(latency, Ordering::Relaxed);
        self.lat_banks[next_bank]
            .stamp
            .store(stamp, Ordering::Relaxed);
        self.lat_banks[next_bank]
            .latency
            .store(latency, Ordering::Relaxed);
        fence(Ordering::Release);
        self.lat_seq
            .store(lat_seq.wrapping_add(2), Ordering::Release);
        self.last_committed_latency
            .store(latency, Ordering::Release);
        self.seq.store(seq.wrapping_add(2), Ordering::Release);
    }

    fn read_stamped(&self) -> (u64, Option<RuntimeMetaSnapshot>, u64, u32) {
        loop {
            let s1 = self.seq.load(Ordering::Acquire);
            if s1 & 1 != 0 {
                std::hint::spin_loop();
                continue;
            }
            let stamp = self.stamp.load(Ordering::Relaxed);
            let lat_stamp = self.latency_stamp.load(Ordering::Relaxed);
            let valid = self.valid.load(Ordering::Relaxed);
            let latency_samples = self.latency_samples.load(Ordering::Relaxed);
            let tail_raw = self.tail_samples.load(Ordering::Relaxed);
            let midi_in_count = self.midi_in_count.load(Ordering::Relaxed);
            let midi_out_count = self.midi_out_count.load(Ordering::Relaxed);
            fence(Ordering::Acquire);
            let s2 = self.seq.load(Ordering::Acquire);
            if s1 == s2 {
                let snap = valid.then_some(RuntimeMetaSnapshot {
                    latency_samples,
                    tail_samples: (tail_raw != Self::INFINITE_TAIL).then_some(tail_raw),
                    midi_in_count,
                    midi_out_count,
                });
                return (stamp, snap, lat_stamp, latency_samples);
            }
            std::hint::spin_loop();
        }
    }

    /// Non-blocking single-shot read of `(latency_stamp, latency_samples)`.
    /// Returns `None` if a concurrent latency write is in flight (zero spin loop).
    #[inline]
    fn try_read_latency_stamped(&self) -> Option<(u64, u32)> {
        let s1 = self.lat_seq.load(Ordering::Acquire);
        if s1 & 1 != 0 {
            return None;
        }
        let bank = &self.lat_banks[((s1 >> 1) & 1) as usize];
        let stamp = bank.stamp.load(Ordering::Relaxed);
        let latency = bank.latency.load(Ordering::Relaxed);
        fence(Ordering::Acquire);
        let s2 = self.lat_seq.load(Ordering::Acquire);
        (s1 == s2).then_some((stamp, latency))
    }

    /// Strictly bounded wait-free read of the last completed `(latency_stamp, latency_samples)`.
    /// Completes on attempt 0 even if the single writer is suspended indefinitely
    /// with an odd `lat_seq` counter, because bank `(s1 >> 1) & 1` is immutable
    /// while `s2.wrapping_sub(s1) <= 1`.
    ///
    /// Returns `None` ONLY if this slot completed >= 4 full latency publications
    /// during this read (in which case `last_committed_latency` is guaranteed to
    /// hold an untorn latency published strictly after the read began).
    #[inline]
    fn try_read_latency_wait_free(&self) -> Option<(u64, u32)> {
        for _attempt in 0..4u64 {
            let s1 = self.lat_seq.load(Ordering::Acquire);
            let bank = &self.lat_banks[((s1 >> 1) & 1) as usize];
            let stamp = bank.stamp.load(Ordering::Relaxed);
            let latency = bank.latency.load(Ordering::Relaxed);
            #[cfg(test)]
            {
                let hook = self.test_on_latency_read_attempt.lock().unwrap().take();
                if let Some(hook) = hook {
                    hook(_attempt);
                    *self.test_on_latency_read_attempt.lock().unwrap() = Some(hook);
                }
            }
            fence(Ordering::Acquire);
            let s2 = self.lat_seq.load(Ordering::Acquire);
            if s2.wrapping_sub(s1) <= 1 {
                return Some((stamp, latency));
            }
        }
        None
    }
}

pub struct PublishedRuntimeMeta {
    next_stamp: AtomicU64,
    control_lock: Mutex<()>,
    control_slot: MetaSlot,
    audio_in_use: AtomicBool,
    audio_slot: MetaSlot,
    #[cfg(test)]
    test_after_control_stamp: Mutex<Option<ControlWriteHook>>,
}

impl PublishedRuntimeMeta {
    pub const fn new() -> Self {
        Self {
            next_stamp: AtomicU64::new(1),
            control_lock: Mutex::new(()),
            control_slot: MetaSlot::new(),
            audio_in_use: AtomicBool::new(false),
            audio_slot: MetaSlot::new(),
            #[cfg(test)]
            test_after_control_stamp: Mutex::new(None),
        }
    }

    #[inline]
    fn read_latest_latency_stamped_wait_free(&self) -> Option<(u64, u32)> {
        let (c_stamp, c_lat) = self.control_slot.try_read_latency_wait_free()?;
        let (a_stamp, a_lat) = self.audio_slot.try_read_latency_wait_free()?;
        Some(if a_stamp > c_stamp {
            (a_stamp, a_lat)
        } else {
            (c_stamp, c_lat)
        })
    }

    /// Update the published latency scalar from the control/lifecycle path,
    /// returning `true` if it changed.
    pub fn set_latency_samples(&self, latency: usize) -> bool {
        let _guard = self.control_lock.lock().unwrap_or_else(|e| e.into_inner());
        let clamped = latency.min(u32::MAX as usize) as u32;
        let prev_opt = self.read_latest_latency_stamped_wait_free();
        let stamp = self.next_stamp.fetch_add(1, Ordering::AcqRel);
        self.control_slot.write_latency_exclusive(stamp, clamped);
        prev_opt.is_none_or(|(prev_stamp, prev_lat)| {
            prev_stamp.wrapping_add(1) != stamp || prev_lat != clamped
        })
    }

    /// Off-audio (control/lifecycle) publication serialized by `control_lock`.
    /// Returns `true` if `latency_samples` changed.
    pub fn publish_control(&self, meta: RuntimeMetaSnapshot) -> bool {
        let _guard = self.control_lock.lock().unwrap_or_else(|e| e.into_inner());
        let prev_opt = self.read_latest_latency_stamped_wait_free();
        let stamp = self.next_stamp.fetch_add(1, Ordering::AcqRel);
        #[cfg(test)]
        if let Some(hook) = self.test_after_control_stamp.lock().unwrap().as_ref() {
            hook(stamp);
        }
        self.control_slot.write_exclusive(stamp, Some(meta));
        prev_opt.is_none_or(|(prev_stamp, prev_lat)| {
            prev_stamp.wrapping_add(1) != stamp || prev_lat != meta.latency_samples
        })
    }

    /// Audio-thread strictly wait-free publication (zero locks, zero CAS loops,
    /// single audio-thread owner). Returns `true` if `latency_samples` changed
    /// (conservatively `true` whenever a concurrent control publication was
    /// mid-flight or the latest observed latency stamp is not the immediate
    /// predecessor of the newly reserved stamp).
    pub fn publish_audio(&self, meta: RuntimeMetaSnapshot) -> bool {
        let already_in_use = self.audio_in_use.swap(true, Ordering::Acquire);
        debug_assert!(
            !already_in_use,
            "publish_audio requires exclusive audio-thread writer ownership"
        );
        if already_in_use {
            return false;
        }
        // Exclusive owner of `audio_slot`: relaxed reads are exact without seqlock spin.
        let a_prev_stamp = self.audio_slot.latency_stamp.load(Ordering::Relaxed);
        let a_prev_lat = self.audio_slot.latency_samples.load(Ordering::Relaxed);
        let prev_opt = self
            .control_slot
            .try_read_latency_stamped()
            .map(|(c_stamp, c_lat)| {
                if a_prev_stamp > c_stamp {
                    (a_prev_stamp, a_prev_lat)
                } else {
                    (c_stamp, c_lat)
                }
            });
        let stamp = self.next_stamp.fetch_add(1, Ordering::AcqRel);
        self.audio_slot.write_exclusive(stamp, Some(meta));
        self.audio_in_use.store(false, Ordering::Release);
        prev_opt.is_none_or(|(prev_stamp, prev_lat)| {
            prev_stamp.wrapping_add(1) != stamp || prev_lat != meta.latency_samples
        })
    }

    /// Default serialized publication helper (safe from any off-audio thread).
    pub fn publish(&self, meta: RuntimeMetaSnapshot) -> bool {
        self.publish_control(meta)
    }

    /// Mark runtime metadata inactive (called on host deactivation).
    pub fn clear(&self) {
        let _guard = self.control_lock.lock().unwrap_or_else(|e| e.into_inner());
        let stamp = self.next_stamp.fetch_add(1, Ordering::AcqRel);
        self.control_slot.write_exclusive(stamp, None);
    }

    /// Read a tear-free snapshot of the most recently published runtime metadata,
    /// or `None` when inactive. Ordered by full 64-bit monotonic stamps, resolving
    /// `latency_samples` from the exact same latency stamps as [`Self::latency_samples`].
    pub fn snapshot(&self) -> Option<RuntimeMetaSnapshot> {
        let (c_stamp, c_snap, c_lat_stamp, c_lat) = self.control_slot.read_stamped();
        let (a_stamp, a_snap, a_lat_stamp, a_lat) = self.audio_slot.read_stamped();
        let mut winner = if a_stamp > c_stamp { a_snap } else { c_snap }?;
        winner.latency_samples = if a_lat_stamp > c_lat_stamp {
            a_lat
        } else {
            c_lat
        };
        Some(winner)
    }

    /// Strictly bounded wait-free read of the most recently published latency
    /// in samples, ordered by the same full 64-bit monotonic stamps as
    /// [`Self::snapshot`]. Completes immediately even if a writer is suspended
    /// mid-publication, and falls back only to a single-atomic untorn latency
    /// committed during the read if a slot completes >= 4 latency writes while
    /// reading.
    pub fn latency_samples(&self) -> u32 {
        match (
            self.control_slot.try_read_latency_wait_free(),
            self.audio_slot.try_read_latency_wait_free(),
        ) {
            (Some((c_stamp, c_lat)), Some((a_stamp, a_lat))) => {
                if a_stamp > c_stamp {
                    a_lat
                } else {
                    c_lat
                }
            }
            // A slot returning `None` completed >= 4 full latency publications
            // AFTER this call began (never `clear()`), so its single-atomic
            // `last_committed_latency` is strictly newer than any pre-call state
            // and cannot tear against a separate stamp atomic.
            (None, Some(_)) => self
                .control_slot
                .last_committed_latency
                .load(Ordering::Acquire),
            (_, None) => self
                .audio_slot
                .last_committed_latency
                .load(Ordering::Acquire),
        }
    }
}

impl Default for PublishedRuntimeMeta {
    fn default() -> Self {
        Self::new()
    }
}

pub struct GraphHost<E> {
    pub product: ProductMeta,
    pub current: AtomicPtr<GraphRuntime<E>>,
    pub pending: AtomicPtr<GraphRuntime<E>>,
    pub published_generation: AtomicU64,
    pub next_generation: AtomicU64,
    pub publication: Mutex<Publication>,
    pub live_routes: RouteMailbox,
    pub live_parameters: ParameterMailbox,
    pub live_events: EventMailbox,
    pub gui_midi: Arc<ArrayQueue<GuiMidiEvent>>,
    pub live_node_commands: Arc<ArrayQueue<LiveNodeCommand>>,
    pub retired: WaitFreeRetirementRing<usize>,
    pub active: AtomicBool,
    pub processing: AtomicBool,
    pub editor_open: AtomicBool,
    /// Pending factory preset index whose modulation routes should be applied on
    /// the next active audio block (`-1` = none).
    pub pending_mod_preset: AtomicI32,
    /// Most recently applied factory preset index that replaced modulation routes
    /// (`-1` = none; cleared when full project state is restored/replaced).
    pub active_mod_preset: AtomicI32,
    pub bar_clock: HostBarClock,
    pub output_spectrum: SpectrumMailbox,
    pub mod_telemetry: ModTelemetryMailbox,
    pub morph_telemetry: MorphTelemetryMailbox,
    pub morph_swap: MorphSwapSlot,
    pub node_meters: Arc<NodeMetersMailbox>,
    pub output_rms: AtomicU32,
    pub runtime_meta: PublishedRuntimeMeta,
    pub latency_changed: AtomicBool,
    /// User-selected performance mode (`QualityMode::as_u8()`); defaults to `Auto` (`0`).
    pub quality_mode: Arc<AtomicU8>,
    /// Whether the DAW host is performing an offline bounce/freeze render.
    pub offline_rendering: Arc<AtomicBool>,
    /// Active per-block quality tier (`QualityTier::as_u8()`) published by runtime hysteresis.
    pub effective_quality_tier: Arc<AtomicU8>,
    /// Lock-free real-time CPU load and overload hysteresis telemetry published on the audio thread.
    pub cpu_telemetry: Arc<CpuTelemetry>,
    /// Opt-in off-audio-thread OSC, OSCQuery, Link, and Remote Touch Surface bridge (strictly OFF by default).
    pub network: NetworkBridge,
    pub control: Mutex<()>,
    pub script: Mutex<Option<InstalledScript>>,
    pub configuration: Mutex<Option<(f32, usize)>>,
    pub state: Mutex<Arc<Vec<u8>>>,
    pub capture_result: Mutex<Option<CapturedWindow>>,
    pub capture_window: Mutex<Option<CaptureWindow>>,
    pub descriptors: Mutex<HostSlots>,
    pub values: Mutex<Arc<ValueBank>>,
    /// Compiled-in WebView editor definition (`document["device"]`) for remote Full Plugin UI.
    editor_device: Mutex<Option<serde_json::Value>>,
    /// Non-audio editor UI state (active tab, zoom, drawers) persisted across editor close/reopen.
    editor_state: Mutex<serde_json::Value>,
    /// Custom node factories for every project this host parses or prepares.
    pub registry: Arc<NodeRegistry>,
}

unsafe impl<E: Send> Sync for GraphHost<E> {}
unsafe impl<E: Send> Send for GraphHost<E> {}

impl<E> GraphHost<E> {
    /// A host resolving custom nodes through [`default_node_registry`].
    pub fn new(
        default_bytes: &[u8],
        product: ProductMeta,
        retire_capacity: usize,
    ) -> (Self, NativeProject, HostSlots, Arc<ValueBank>) {
        Self::new_with_registry(
            default_bytes,
            product,
            retire_capacity,
            default_node_registry(),
        )
    }

    pub fn new_with_registry(
        default_bytes: &[u8],
        product: ProductMeta,
        retire_capacity: usize,
        registry: Arc<NodeRegistry>,
    ) -> (Self, NativeProject, HostSlots, Arc<ValueBank>) {
        let project = NativeProject::parse_with_registry(default_bytes, &registry)
            .expect("authored default graph");
        let descriptors = host_slots(&project, HostSurface::for_product(product.exported));
        let bank = Arc::new(ValueBank::from_slots(normalized_host_values(&descriptors)));
        let state = Arc::new(default_bytes.to_vec());
        let initial_network_catalog = network::ParamCatalog::build(
            state.as_slice(),
            &descriptors,
            Arc::clone(&bank),
            &registry,
        );
        let node_meters = Arc::new(NodeMetersMailbox::new());
        let quality_mode = Arc::new(AtomicU8::new(QualityMode::Auto.as_u8()));
        let offline_rendering = Arc::new(AtomicBool::new(false));
        let effective_quality_tier = Arc::new(AtomicU8::new(QualityTier::Studio.as_u8()));
        let cpu_telemetry = Arc::new(CpuTelemetry::new());
        let gui_midi = Arc::new(ArrayQueue::new(128));
        let live_node_commands = Arc::new(ArrayQueue::new(256));
        let network = NetworkBridge::new(
            product.name,
            product.id,
            initial_network_catalog,
            Arc::clone(&node_meters),
            Arc::clone(&quality_mode),
            Arc::clone(&offline_rendering),
            Arc::clone(&effective_quality_tier),
            Arc::clone(&cpu_telemetry),
            Arc::clone(&gui_midi),
            Arc::clone(&live_node_commands),
        );
        network.set_full_ui_dir(crate::editor::discover_full_ui_dir(None));
        let host = Self {
            product,
            current: AtomicPtr::new(null_mut()),
            pending: AtomicPtr::new(null_mut()),
            published_generation: AtomicU64::new(0),
            next_generation: AtomicU64::new(1),
            publication: Mutex::new(Publication {
                committed: StateSnapshot {
                    bytes: Arc::clone(&state),
                    descriptors: descriptors.clone(),
                    values: Arc::clone(&bank),
                    loop_cache: None,
                    capture_mailbox: None,
                    package: None,
                },
                staged: Vec::new(),
                route_generation: None,
                parameter_generation: None,
            }),
            live_routes: RouteMailbox::new(),
            live_parameters: ParameterMailbox::new(),
            live_events: EventMailbox::new(),
            gui_midi,
            live_node_commands,
            retired: WaitFreeRetirementRing::new(retire_capacity.max(1)),
            active: AtomicBool::new(false),
            processing: AtomicBool::new(false),
            editor_open: AtomicBool::new(false),
            pending_mod_preset: AtomicI32::new(-1),
            active_mod_preset: AtomicI32::new(-1),
            bar_clock: HostBarClock::new(),
            output_spectrum: SpectrumMailbox::new(),
            mod_telemetry: ModTelemetryMailbox::new(),
            morph_telemetry: MorphTelemetryMailbox::new(),
            morph_swap: MorphSwapSlot::new(retire_capacity.max(8)),
            node_meters,
            output_rms: AtomicU32::new(0),
            runtime_meta: PublishedRuntimeMeta::new(),
            latency_changed: AtomicBool::new(false),
            quality_mode,
            offline_rendering,
            effective_quality_tier,
            cpu_telemetry,
            network,
            control: Mutex::new(()),
            script: Mutex::new(None),
            configuration: Mutex::new(None),
            state: Mutex::new(state),
            capture_result: Mutex::new(None),
            capture_window: Mutex::new(None),
            descriptors: Mutex::new(descriptors.clone()),
            values: Mutex::new(Arc::clone(&bank)),
            editor_device: Mutex::new(None),
            editor_state: Mutex::new(serde_json::json!({})),
            registry,
        };
        (host, project, descriptors, bank)
    }

    pub fn registry(&self) -> &Arc<NodeRegistry> {
        &self.registry
    }

    fn build_network_catalog(&self) -> network::ParamCatalog {
        let bytes = self
            .state
            .lock()
            .map(|state| Arc::clone(&state))
            .unwrap_or_else(|_| Arc::new(Vec::new()));
        let descriptors = self
            .descriptors
            .lock()
            .map(|d| d.clone())
            .unwrap_or_default();
        let values = self
            .values
            .lock()
            .map(|v| Arc::clone(&v))
            .unwrap_or_else(|_| Arc::new(ValueBank::from_slots([])));
        network::ParamCatalog::build(bytes.as_slice(), &descriptors, values, &self.registry)
    }

    /// Register the plugin's authored web UI directory (`index.html`, `editor.js`, etc.)
    /// so Remote Touch Surface can serve Full Plugin UI Remote Mode natively.
    pub fn set_full_ui_dir(&self, dir: Option<std::path::PathBuf>) {
        self.network.set_full_ui_dir(dir);
    }

    /// Register the compiled-in WebView editor definition JSON (`crate::product::editor()`)
    /// so Remote Full Plugin UI snapshots include `document["device"]` even when no DAW
    /// editor window has been opened yet.
    pub fn set_editor_definition(&self, editor_json: &[u8]) {
        if editor_json.is_empty() {
            return;
        }
        if let Ok(parsed) = serde_json::from_slice::<serde_json::Value>(editor_json)
            && let Ok(mut slot) = self.editor_device.lock()
        {
            *slot = Some(parsed);
        }
    }

    pub fn editor_state_json(&self) -> serde_json::Value {
        self.editor_state
            .lock()
            .ok()
            .map(|guard| guard.clone())
            .unwrap_or_else(|| serde_json::json!({}))
    }

    pub fn set_editor_state(
        &self,
        state: serde_json::Value,
        merge: bool,
    ) -> Result<serde_json::Value, &'static str> {
        let mut guard = self
            .editor_state
            .lock()
            .map_err(|_| "editor state lock poisoned")?;
        crate::editor::apply_editor_state_update(&mut guard, state, merge)
    }

    /// Push a full WebView presentation document to connected Remote Full Plugin UI clients
    /// and cache it for newly connecting phones/tablets and MCP inspection tools.
    pub fn push_remote_presentation(&self, mut document: serde_json::Value) {
        if document.get("device").is_none()
            && let Ok(slot) = self.editor_device.lock()
            && let Some(device) = slot.as_ref()
        {
            document["device"] = device.clone();
        }
        self.network.push_remote_presentation(document);
    }

    /// Forward an off-audio `resource-result` ACK to connected Remote Full Plugin UI clients.
    pub fn push_remote_resource_result(&self, result: serde_json::Value) {
        self.network.push_remote_resource_result(result);
    }

    /// Pop one inbound WebView IPC message sent by a Remote Full Plugin UI client.
    pub fn pop_remote_editor_ipc(&self) -> Option<serde_json::Value> {
        self.network.pop_remote_editor_ipc()
    }

    /// Configure or disable the opt-in off-audio OSC, OSCQuery, Link, Remote Touch, and MCP bridge.
    ///
    /// Strictly off by default; passing a config with all services disabled tears
    /// down every socket and worker thread synchronously before returning.
    pub fn set_network_config(&self, config: NetworkConfig) -> NetworkStatus {
        if config.remote_ui_enabled
            && !self.network.has_full_ui_dir()
            && let Some(dir) = crate::editor::discover_full_ui_dir(None)
        {
            self.network.set_full_ui_dir(Some(dir));
        }
        if config.remote_ui_enabled || config.mcp_enabled {
            let bytes = self
                .state
                .lock()
                .map(|state| Arc::clone(&state))
                .unwrap_or_else(|_| Arc::new(Vec::new()));
            let values = self
                .values
                .lock()
                .map(|v| Arc::clone(&v))
                .unwrap_or_else(|_| Arc::new(ValueBank::from_slots([])));
            if let Ok(project) =
                NativeProject::parse_with_registry(bytes.as_slice(), &self.registry)
                && let Some(mut doc) =
                    build_presentation(bytes.as_slice(), &project, self.product.exported)
            {
                if let Some(controls) = doc.get_mut("controls").and_then(|v| v.as_array_mut()) {
                    for ctrl in controls {
                        if let Some(id) = ctrl["id"].as_u64()
                            && let Some(slot) = id.checked_sub(u64::from(HOST_SLOT_BASE))
                        {
                            ctrl["normalized"] = serde_json::json!(values.read_slot(slot as usize));
                        }
                    }
                }
                doc["quality"] = self.quality_status_json();
                self.push_remote_presentation(doc);
            }
        }
        let catalog = self.build_network_catalog();
        self.network.configure(config, catalog)
    }

    /// Snapshot the current opt-in network bridge status.
    pub fn network_status(&self) -> NetworkStatus {
        self.network.status()
    }

    /// Snapshot the current opt-in network bridge status as editor-ready JSON
    /// (`{ active, oscPort, oscQueryUrl, linkPeers, linkTempo, paramCount, error }`).
    pub fn network_status_json(&self) -> serde_json::Value {
        self.network.status_json()
    }

    /// Re-sync declared host parameters onto the opt-in network bridge after a
    /// control-thread graph/state swap (off the audio thread).
    pub fn sync_network_parameters(&self) {
        let catalog = self.build_network_catalog();
        self.network.sync_catalog(catalog);
    }

    /// Wait-free audio-thread read of Link's latest [`manifold_core::TransportState`].
    /// Returns `None` unless `link_enabled && link_tempo_sync` is active.
    #[inline]
    pub fn link_transport_state(&self) -> Option<manifold_core::TransportState> {
        self.network.link_transport_state()
    }

    /// Wait-free pop of one ordered host automation gesture or parameter value edit
    /// triggered by OSC or the Remote Touch Surface.
    #[inline]
    pub fn pop_network_host_event(&self) -> Option<NetworkHostEvent> {
        self.network.pop_applied_host_event()
    }

    /// Wait-free pop of one `(slot, normalized)` host parameter edit applied via OSC/Remote.
    #[inline]
    pub fn pop_network_host_edit(&self) -> Option<(usize, f32)> {
        self.network.pop_applied_host_edit()
    }

    /// Drain queued inbound OSC and Remote Touch Surface parameter/gesture edits onto
    /// `runtime.prepared.processor` on the audio thread with zero locks and zero heap allocations.
    pub fn drain_network_parameters(&self, runtime: &mut GraphRuntime<E>) -> bool {
        let mut applied = false;
        while let Some(item) = self.network.pop_inbound() {
            match item {
                network::NetworkInbound::Gesture { slot, begin } => {
                    let event = if begin {
                        NetworkHostEvent::GestureBegin { slot }
                    } else {
                        NetworkHostEvent::GestureEnd { slot }
                    };
                    self.network.record_applied_host_event(event);
                }
                network::NetworkInbound::Param(edit) => {
                    if runtime.prepared.processor.set_parameter(
                        u64::from(edit.node),
                        edit.local_id,
                        edit.physical,
                    ) {
                        if let Some(slot) = edit.slot {
                            if let Some(index) = runtime.slot_indices.get(&slot).copied().flatten()
                                && index < runtime.param_base.len()
                            {
                                runtime.param_base[index] = edit.normalized;
                            }
                            self.network.record_applied_host_edit(slot, edit.normalized);
                        }
                        applied = true;
                    } else if let Some(slot) = edit.slot
                        && runtime.slot_descriptors.contains_key(&slot)
                    {
                        runtime.values.write_slot(slot, edit.normalized);
                        self.network.record_applied_host_edit(slot, edit.normalized);
                        applied = true;
                    }
                }
            }
        }
        applied
    }

    /// Set the user-selected performance quality mode (`PC-064`, atomic / lock-free).
    pub fn set_quality_mode(&self, mode: QualityMode) {
        self.quality_mode.store(mode.as_u8(), Ordering::Release);
        match mode {
            QualityMode::Studio => {
                self.effective_quality_tier
                    .store(QualityTier::Studio.as_u8(), Ordering::Release);
            }
            QualityMode::Live => {
                self.effective_quality_tier
                    .store(QualityTier::Live.as_u8(), Ordering::Release);
            }
            QualityMode::Eco => {
                self.effective_quality_tier
                    .store(QualityTier::Eco.as_u8(), Ordering::Release);
            }
            QualityMode::Auto => {
                if self.is_offline_rendering() {
                    self.effective_quality_tier
                        .store(QualityTier::Studio.as_u8(), Ordering::Release);
                }
            }
        }
    }

    /// Read the active user-selected [`QualityMode`] (wait-free, audio-thread safe).
    #[inline]
    pub fn quality_mode(&self) -> QualityMode {
        QualityMode::from_u8(self.quality_mode.load(Ordering::Acquire))
    }

    /// Record whether the DAW host is currently rendering offline (wait-free).
    #[inline]
    pub fn set_offline_rendering(&self, offline: bool) {
        self.offline_rendering.store(offline, Ordering::Release);
    }

    /// Whether the DAW host is currently rendering offline (wait-free, audio-thread safe).
    #[inline]
    pub fn is_offline_rendering(&self) -> bool {
        self.offline_rendering.load(Ordering::Acquire)
    }

    /// Publish the active per-block [`QualityTier`] resolved by `ExecutionPlan`
    /// hysteresis on the audio thread (wait-free).
    #[inline]
    pub fn set_effective_quality_tier(&self, tier: QualityTier) {
        self.effective_quality_tier
            .store(tier.as_u8(), Ordering::Release);
    }

    /// Resolve the active effective [`QualityTier`] from [`Self::quality_mode`],
    /// [`Self::is_offline_rendering`], and published runtime hysteresis (wait-free).
    #[inline]
    pub fn effective_quality_tier(&self) -> QualityTier {
        match self.quality_mode() {
            QualityMode::Studio => QualityTier::Studio,
            QualityMode::Live => QualityTier::Live,
            QualityMode::Eco => QualityTier::Eco,
            QualityMode::Auto => {
                if self.is_offline_rendering() {
                    QualityTier::Studio
                } else {
                    QualityTier::from_u8(self.effective_quality_tier.load(Ordering::Acquire))
                }
            }
        }
    }

    /// Snapshot quality state as editor-ready JSON
    /// (`{ mode, effectiveTier, offline, avgCpuLoad, overloadLevel, overloadEvents, ... }`).
    pub fn quality_status_json(&self) -> serde_json::Value {
        let cpu = self.cpu_telemetry.snapshot();
        let rounded_load = ((f64::from(cpu.avg_cpu_load)) * 10_000.0).round() / 10_000.0;
        serde_json::json!({
            "mode": self.quality_mode().as_str(),
            "effectiveTier": self.effective_quality_tier().as_str(),
            "offline": self.is_offline_rendering(),
            "avgCpuLoad": rounded_load,
            "avgBlockUs": cpu.avg_block_us,
            "lastBlockUs": cpu.last_block_us,
            "peakBlockUs": cpu.peak_block_us,
            "quantumUs": cpu.budget_us,
            "overloadLevel": cpu.overload_level,
            "overloadEvents": cpu.overload_events,
            "overrunCount": cpu.overrun_count,
        })
    }

    /// Record real-time audio block wall-clock duration, update rolling 32-block CPU load
    /// and overload hysteresis, and publish atomically to [`Self::cpu_telemetry`] with zero
    /// locks and zero allocations.
    ///
    /// Returns `true` approximately 5 times per second while an editor window is open so
    /// hosts (such as Linux CLAP) can schedule a lightweight main-thread telemetry refresh.
    pub fn record_audio_block_timing(
        &self,
        runtime: &mut GraphRuntime<E>,
        elapsed: std::time::Duration,
        frames: usize,
    ) -> bool {
        if frames == 0 || !runtime.sample_rate.is_finite() || runtime.sample_rate <= 0.0 {
            return false;
        }
        let budget_us_f64 = (frames as f64 / runtime.sample_rate) * 1_000_000.0;
        let budget_us = budget_us_f64.round().clamp(1.0, u32::MAX as f64) as u32;
        let elapsed_us_f64 = elapsed.as_secs_f64() * 1_000_000.0;
        let elapsed_us = elapsed_us_f64.round().clamp(0.0, u32::MAX as f64) as u32;

        let tracker = &mut runtime.cpu_tracker;
        tracker.window_us[tracker.window_index] = elapsed_us_f64 as f32;
        tracker.window_index = (tracker.window_index + 1) % CPU_WINDOW_SIZE;
        if tracker.window_count < CPU_WINDOW_SIZE {
            tracker.window_count += 1;
        }
        let mut sum_us = 0.0f32;
        for &sample_us in &tracker.window_us[..tracker.window_count] {
            sum_us += sample_us;
        }
        let avg_block_us_f32 = sum_us / (tracker.window_count as f32);
        let avg_block_us = avg_block_us_f32.round().clamp(0.0, u32::MAX as f32) as u32;
        let avg_cpu_load = if budget_us_f64 > 0.0 {
            (avg_block_us_f32 as f64 / budget_us_f64) as f32
        } else {
            0.0
        };

        let mode = self.quality_mode();
        let offline = self.is_offline_rendering();
        if mode == QualityMode::Auto && !offline {
            let prev_level = tracker.overload_level;
            let mut next_level = prev_level;
            let recovery_blocks = ((OVERLOAD_RECOVERY_MS / 1000.0)
                * (runtime.sample_rate / frames as f64))
                .round()
                .max(1.0) as u32;
            if avg_cpu_load > OVERLOAD_TIER2_LOAD {
                tracker.tier2_streak = tracker.tier2_streak.saturating_add(1);
                tracker.tier1_streak = tracker.tier1_streak.saturating_add(1);
                tracker.recovery_streak = 0;
            } else if avg_cpu_load > OVERLOAD_TIER1_LOAD {
                tracker.tier2_streak = 0;
                tracker.tier1_streak = tracker.tier1_streak.saturating_add(1);
                tracker.recovery_streak = 0;
            } else if avg_cpu_load < OVERLOAD_RECOVERY_LOAD {
                tracker.tier2_streak = 0;
                tracker.tier1_streak = 0;
                if prev_level > 0 {
                    tracker.recovery_streak = tracker.recovery_streak.saturating_add(1);
                } else {
                    tracker.recovery_streak = 0;
                }
            } else {
                tracker.tier2_streak = 0;
                tracker.tier1_streak = 0;
                tracker.recovery_streak = 0;
            }

            if prev_level == 0 {
                if tracker.tier1_streak >= OVERLOAD_TIER1_BLOCKS {
                    next_level = 1;
                    tracker.tier1_streak = 0;
                    tracker.tier2_streak = 0;
                    tracker.recovery_streak = 0;
                }
            } else if prev_level == 1 {
                if tracker.tier2_streak >= OVERLOAD_TIER2_BLOCKS {
                    next_level = 2;
                    tracker.tier1_streak = 0;
                    tracker.tier2_streak = 0;
                    tracker.recovery_streak = 0;
                } else if tracker.recovery_streak >= recovery_blocks {
                    next_level = 0;
                    tracker.recovery_streak = 0;
                }
            } else if tracker.recovery_streak >= recovery_blocks {
                next_level = 1;
                tracker.recovery_streak = 0;
            }

            if next_level != prev_level {
                if next_level > prev_level {
                    tracker.overload_events = tracker.overload_events.saturating_add(1);
                }
                tracker.overload_level = next_level;
                runtime.prepared.processor.set_overload_tier(next_level);
                self.set_effective_quality_tier(
                    runtime.prepared.processor.effective_quality_tier(),
                );
            }
        } else {
            tracker.tier1_streak = 0;
            tracker.tier2_streak = 0;
            tracker.recovery_streak = 0;
        }

        self.cpu_telemetry.store(
            elapsed_us,
            avg_block_us,
            budget_us,
            avg_cpu_load,
            tracker.overload_level,
            tracker.overload_events,
            elapsed_us > budget_us,
        );

        if self.editor_open.load(Ordering::Relaxed) {
            let interval_frames = (runtime.sample_rate * 0.2).round().max(1.0) as u32;
            tracker.ui_telemetry_frames = tracker
                .ui_telemetry_frames
                .saturating_add(frames.min(u32::MAX as usize) as u32);
            if tracker.ui_telemetry_frames >= interval_frames {
                tracker.ui_telemetry_frames %= interval_frames;
                return true;
            }
        } else {
            tracker.ui_telemetry_frames = 0;
        }
        false
    }

    /// Push one editor MIDI event into the lock-free audio queue.
    pub fn push_gui_midi(&self, event: GuiMidiEvent) -> bool {
        self.gui_midi.push(event).is_ok()
    }

    /// Push one lock-free node or modulation command to be applied on the next
    /// audio callback (zero locks/allocs/frees on the audio thread).
    ///
    /// - Rejects `TRANSFER_STEREO_PCM_SLICE` (allocating PCM copy must never run on the RT thread).
    /// - Routes `MORPH_CLEAR` through `self.morph_swap` so displaced `MorphBank`s drop off-audio.
    pub fn push_live_node_command(&self, command: LiveNodeCommand) -> bool {
        if command.node_id == 0 {
            if command.opcode == manifold_core::graph_cmd::TRANSFER_STEREO_PCM_SLICE {
                return false;
            }
            if command.opcode == manifold_core::graph_cmd::MORPH_CLEAR {
                let slot = if command.arg_len == 0 {
                    0
                } else {
                    let raw = command.args[0];
                    if !raw.is_finite() {
                        return false;
                    }
                    if raw < 0.0 {
                        -1
                    } else {
                        let idx = raw.round() as usize;
                        if idx >= manifold_core::graph::MAX_MORPH_BANKS {
                            return false;
                        }
                        idx as i32
                    }
                };
                self.morph_swap
                    .stage(PendingMorphInstall::new(slot, None, None));
                return true;
            }
        }
        self.live_node_commands.push(command).is_ok()
    }

    /// Drain queued live node/modulation commands (and any lock-free pending `MorphBank`
    /// swap) onto `runtime.prepared.processor` on the audio thread with zero locks and zero
    /// heap allocations or deallocations.
    pub fn drain_live_node_commands(&self, runtime: &mut GraphRuntime<E>) -> bool {
        let mut applied = self
            .morph_swap
            .drain_on_audio(&mut runtime.prepared.processor);
        while let Some(cmd) = self.live_node_commands.pop() {
            let len = (cmd.arg_len as usize).min(MAX_NODE_CMD_ARGS);
            applied |= runtime.prepared.processor.apply_command_rt(
                cmd.node_id,
                cmd.opcode,
                &cmd.args[..len],
            );
        }
        applied
    }

    /// Compile and atomically install a `resource::MORPH_BANK` (`nodeId = 0, slot = 0`)
    /// off the audio thread, persisting it (plus any opaque off-audio `editor_meta`) in
    /// host state so DAW save/reopen restores both audio morphing and editor identity even
    /// when the plugin editor is closed. Zero audio interruption.
    pub fn install_morph_bank_from_resource(&self, upload: &editor::NodeResourceUpload) -> bool {
        if upload.slot != 0
            || upload.kind != manifold_core::resource::MORPH_BANK
            || upload.node_ids.len() != 1
            || upload.node_ids[0] != 0
        {
            return false;
        }
        let Some((bank, binding)) = manifold_native::MorphBank::from_resource_payload_with(
            &upload.meta,
            &upload.data,
            |_, _| manifold_native::MorphPreWarmKind::None,
            |_, _| None,
        ) else {
            return false;
        };
        if let Ok(mut state) = self.state.lock()
            && let Some(updated) = Self::patch_morph_bank_bytes(state.as_slice(), upload)
        {
            *state = Arc::new(updated);
        } else {
            return false;
        }
        if let Ok(mut publication) = self.publication.lock()
            && let Some(updated) =
                Self::patch_morph_bank_bytes(publication.committed.bytes.as_slice(), upload)
        {
            publication.committed.bytes = Arc::new(updated);
        }
        self.morph_swap
            .stage(PendingMorphInstall::new(0, Some(bank), binding));
        true
    }

    /// Atomically clear the active RT `MorphBank` (retiring it off the audio thread) and
    /// remove any persisted `(nodeId = 0, slot = 0, kind = MORPH_BANK)` resource and
    /// `morphEditorMeta` from host state.
    pub fn clear_persisted_morph_bank(&self) -> bool {
        let remove_morph = |bytes: &[u8]| -> Option<Vec<u8>> {
            let mut doc: serde_json::Value = serde_json::from_slice(bytes).ok()?;
            let root = doc.as_object_mut()?;
            if let Some(resources) = root.get_mut("nodeResources").and_then(|v| v.as_array_mut()) {
                resources.retain(|entry| {
                    !(entry["nodeId"].as_u64() == Some(0)
                        && entry["slot"].as_u64().unwrap_or(0) == 0
                        && entry["kind"].as_u64()
                            == Some(u64::from(manifold_core::resource::MORPH_BANK)))
                });
            }
            root.remove("morphEditorMeta");
            serde_json::to_vec(&doc).ok()
        };
        if let Ok(mut state) = self.state.lock()
            && let Some(updated) = remove_morph(state.as_slice())
        {
            *state = Arc::new(updated);
        }
        if let Ok(mut publication) = self.publication.lock()
            && let Some(updated) = remove_morph(publication.committed.bytes.as_slice())
        {
            publication.committed.bytes = Arc::new(updated);
        }
        self.morph_swap
            .stage(PendingMorphInstall::new(0, None, None));
        true
    }

    /// Patch `nodeResources` + `morphEditorMeta` in a project JSON document for a `MORPH_BANK` upload.
    fn patch_morph_bank_bytes(
        bytes: &[u8],
        upload: &editor::NodeResourceUpload,
    ) -> Option<Vec<u8>> {
        let patched = Self::patch_node_resource_bytes(bytes, upload)?;
        let mut doc: serde_json::Value = serde_json::from_slice(&patched).ok()?;
        let root = doc.as_object_mut()?;
        if let Some(editor_meta) = &upload.editor_meta {
            root.insert("morphEditorMeta".to_owned(), editor_meta.clone());
        } else {
            root.remove("morphEditorMeta");
        }
        serde_json::to_vec(&doc).ok()
    }

    /// Extract off-audio `(morphEditorMeta, morphBankSlots)` from persisted project JSON bytes.
    pub fn morph_editor_state_from_bytes(bytes: &[u8]) -> (Option<serde_json::Value>, Vec<u32>) {
        let Ok(doc) = serde_json::from_slice::<serde_json::Value>(bytes) else {
            return (None, Vec::new());
        };
        let editor_meta = doc.get("morphEditorMeta").cloned().filter(|v| !v.is_null());
        let mut slots = Vec::new();
        if let Some(resources) = doc.get("nodeResources").and_then(|v| v.as_array()) {
            for entry in resources {
                if entry["nodeId"].as_u64() == Some(0)
                    && entry["slot"].as_u64().unwrap_or(0) == 0
                    && entry["kind"].as_u64()
                        == Some(u64::from(manifold_core::resource::MORPH_BANK))
                    && let (Some(meta_arr), Some(data_arr)) =
                        (entry["meta"].as_array(), entry["data"].as_array())
                {
                    let meta: Vec<f32> = meta_arr
                        .iter()
                        .filter_map(|v| v.as_f64().map(|x| x as f32))
                        .collect();
                    let data: Vec<f32> = data_arr
                        .iter()
                        .filter_map(|v| v.as_f64().map(|x| x as f32))
                        .collect();
                    if meta.len() == meta_arr.len()
                        && data.len() == data_arr.len()
                        && let Some(extracted) =
                            manifold_core::morph::extract_morph_bank_route_slots(&meta, &data)
                    {
                        slots = extracted;
                        break;
                    }
                }
            }
        }
        (editor_meta, slots)
    }

    /// Persist a live modulation route edit into `self.state` and the committed
    /// snapshot, and push the lock-free `ModSetRoute` command when active.
    pub fn apply_mod_route_set(&self, edit: &editor::ModRouteEdit) -> bool {
        let route_json = edit.to_json();
        let slot = u64::from(edit.slot);
        let update_bytes = |bytes: &[u8]| -> Option<Arc<Vec<u8>>> {
            let mut doc: serde_json::Value = serde_json::from_slice(bytes).ok()?;
            upsert_mod_route_json(&mut doc, slot, route_json.clone());
            serde_json::to_vec(&doc).ok().map(Arc::new)
        };
        if let Ok(mut state) = self.state.lock()
            && let Some(updated) = update_bytes(state.as_slice())
        {
            *state = updated;
        } else {
            return false;
        }
        if let Ok(mut publication) = self.publication.lock()
            && let Some(updated) = update_bytes(publication.committed.bytes.as_slice())
        {
            publication.committed.bytes = updated;
        }
        self.clear_mod_preset_state();
        if self.active.load(Ordering::Acquire) {
            let _ =
                self.push_live_node_command(LiveNodeCommand::mod_set_route(edit.to_command_args()));
        }
        true
    }

    /// Remove a modulation route slot from persisted state and push the lock-free
    /// `ModRemoveRoute` command when active.
    pub fn apply_mod_route_remove(&self, slot: u32) -> bool {
        let slot_u64 = u64::from(slot);
        let update_bytes = |bytes: &[u8]| -> Option<Arc<Vec<u8>>> {
            let mut doc: serde_json::Value = serde_json::from_slice(bytes).ok()?;
            remove_mod_route_json(&mut doc, slot_u64);
            serde_json::to_vec(&doc).ok().map(Arc::new)
        };
        if let Ok(mut state) = self.state.lock()
            && let Some(updated) = update_bytes(state.as_slice())
        {
            *state = updated;
        } else {
            return false;
        }
        if let Ok(mut publication) = self.publication.lock()
            && let Some(updated) = update_bytes(publication.committed.bytes.as_slice())
        {
            publication.committed.bytes = updated;
        }
        self.clear_mod_preset_state();
        if self.active.load(Ordering::Acquire) {
            let _ = self.push_live_node_command(LiveNodeCommand::mod_remove_route(slot));
        }
        true
    }

    /// Clear all modulation routes from persisted state and push the lock-free
    /// `ModClearRoutes` command when active.
    pub fn apply_mod_routes_clear(&self) -> bool {
        let update_bytes = |bytes: &[u8]| -> Option<Arc<Vec<u8>>> {
            let mut doc: serde_json::Value = serde_json::from_slice(bytes).ok()?;
            apply_mod_routes_json(&mut doc, &[]);
            serde_json::to_vec(&doc).ok().map(Arc::new)
        };
        if let Ok(mut state) = self.state.lock()
            && let Some(updated) = update_bytes(state.as_slice())
        {
            *state = updated;
        } else {
            return false;
        }
        if let Ok(mut publication) = self.publication.lock()
            && let Some(updated) = update_bytes(publication.committed.bytes.as_slice())
        {
            publication.committed.bytes = updated;
        }
        self.clear_mod_preset_state();
        if self.active.load(Ordering::Acquire) {
            let _ = self.push_live_node_command(LiveNodeCommand::mod_clear_routes());
        }
        true
    }

    /// Patch `nodeResources` in a project JSON document with an uploaded custom
    /// node resource (upserting per `(nodeId, slot)`), ready for off-audio
    /// preparation through `NativeProject::prepare_with_state` -> `receive_resource`.
    pub fn patch_node_resource_bytes(
        bytes: &[u8],
        upload: &editor::NodeResourceUpload,
    ) -> Option<Vec<u8>> {
        let mut doc: serde_json::Value = serde_json::from_slice(bytes).ok()?;
        let root = doc.as_object_mut()?;
        let resources = root
            .entry("nodeResources".to_owned())
            .or_insert_with(|| serde_json::Value::Array(Vec::new()))
            .as_array_mut()?;
        for &node_id in &upload.node_ids {
            resources.retain(|entry| {
                !(entry["nodeId"].as_u64() == Some(u64::from(node_id))
                    && entry["slot"].as_u64().unwrap_or(0) == u64::from(upload.slot))
            });
            resources.push(serde_json::json!({
                "nodeId": node_id,
                "slot": upload.slot,
                "kind": upload.kind,
                "meta": upload.meta,
                "data": upload.data,
            }));
        }
        serde_json::to_vec(&doc).ok()
    }

    /// Drain queued editor MIDI events onto `runtime.events` on the audio
    /// thread with zero locks and zero heap allocations.
    pub fn drain_gui_midi(&self, runtime: &mut GraphRuntime<E>) {
        if runtime.midi_nodes.is_empty() && runtime.midi_node.is_none() {
            while self.gui_midi.pop().is_some() {}
            return;
        }
        let existing_len = runtime.events.len();
        while let Some(ev) = self.gui_midi.pop() {
            let kind = match ev {
                GuiMidiEvent::NoteOn { note, velocity } => EventKind::NoteOn {
                    channel: 0,
                    note: note.min(127),
                    velocity: velocity.clamp(1, 127),
                },
                GuiMidiEvent::NoteOff { note } => EventKind::NoteOff {
                    channel: 0,
                    note: note.min(127),
                },
                GuiMidiEvent::Panic => EventKind::Panic,
            };
            if !runtime.midi_nodes.is_empty() {
                for &node in &runtime.midi_nodes {
                    if runtime.events.len() < runtime.events.capacity() {
                        runtime.events.push(TimedEvent {
                            node,
                            offset: 0,
                            kind,
                        });
                    }
                }
            } else if let Some(node) = runtime.midi_node
                && runtime.events.len() < runtime.events.capacity()
            {
                runtime.events.push(TimedEvent {
                    node,
                    offset: 0,
                    kind,
                });
            }
        }
        // Preserve ascending sample-offset order without heap allocation when host MIDI
        // events with offset > 0 were already collected earlier in the same block.
        if existing_len > 0 && runtime.events.len() > existing_len {
            for i in existing_len..runtime.events.len() {
                let mut j = i;
                while j > 0 && runtime.events[j - 1].offset > runtime.events[j].offset {
                    runtime.events.swap(j - 1, j);
                    j -= 1;
                }
            }
        }
    }

    /// Apply any pending live route or live parameter edits on the audio thread
    /// with zero locks or allocations. Returns `(route_applied, param_applied)`.
    pub fn apply_live_control(
        &self,
        runtime: &mut GraphRuntime<E>,
        mut on_snapshot: impl FnMut(&GraphRuntime<E>),
    ) -> (bool, bool) {
        self.network.set_audio_active(true);
        let mut route_changed = false;
        if let Some((generation, accepted)) =
            self.live_routes.apply(&mut runtime.prepared.processor)
        {
            if accepted {
                self.record_published_runtime_meta(runtime);
                self.publish_snapshot(runtime);
                on_snapshot(runtime);
                self.published_generation
                    .store(generation, Ordering::Release);
            }
            route_changed = true;
        }
        let mut param_changed = false;
        if let Some((generation, accepted)) =
            self.live_parameters.apply(&mut runtime.prepared.processor)
            && accepted
        {
            self.publish_snapshot(runtime);
            on_snapshot(runtime);
            self.published_generation
                .store(generation, Ordering::Release);
            param_changed = true;
        }
        if self.drain_network_parameters(runtime) {
            self.publish_snapshot(runtime);
            on_snapshot(runtime);
            param_changed = true;
        }
        (route_changed, param_changed)
    }

    /// Publish lock-free output RMS, FFT/waveform spectrum, and service any
    /// attached retrospective capture worker on the audio thread.
    pub fn service_audio_telemetry(&self, runtime: &mut GraphRuntime<E>, frames: usize) {
        let rms = runtime.io_buffers.as_ref().map_or_else(
            || runtime.buffers.output_rms(frames),
            |buffers| buffers.output_rms(frames),
        );
        self.output_rms.store(rms.to_bits(), Ordering::Relaxed);
        let channels = runtime.io_buffers.as_ref().map_or_else(
            || runtime.buffers.output_stereo(frames),
            |buffers| buffers.output_stereo(frames),
        );
        let editor_open = self.editor_open.load(Ordering::Relaxed);
        let remote_active = self.network.has_remote_clients();
        let ui_active = editor_open || remote_active;
        if ui_active {
            runtime.spectrum.process(channels, &self.output_spectrum);
        }
        if remote_active {
            let mut peak = 0.0f32;
            for ch in channels {
                for &sample in ch {
                    let abs = sample.abs();
                    if abs > peak {
                        peak = abs;
                    }
                }
            }
            self.network.publish_meters(rms, peak);
        }
        runtime
            .prepared
            .processor
            .set_mod_telemetry_active(ui_active);
        if ui_active || runtime.prepared.processor.mod_route_count() > 0 {
            let mut meta = [0.0f32; 4];
            if let Some((meta_len, _)) = runtime
                .prepared
                .processor
                .export_mod_telemetry(&mut meta, &mut runtime.mod_telemetry_scratch)
                && meta_len >= 4
            {
                let sc = meta[1].round().max(0.0) as usize;
                let tc = meta[2].round().max(0.0) as usize;
                let active_routes = meta[3].round().max(0.0) as u32;
                self.mod_telemetry
                    .publish(sc, tc, active_routes, &runtime.mod_telemetry_scratch);
            }
        }
        if editor_open || runtime.prepared.processor.morph_bank().is_some() {
            self.morph_telemetry
                .publish(runtime.prepared.processor.morph_telemetry());
        }
        if editor_open || remote_active {
            if !runtime.meter_targets.is_empty() {
                self.node_meters
                    .publish(&runtime.meter_targets, |node_id, slot| {
                        runtime
                            .prepared
                            .processor
                            .node_meter(node_id, slot as usize)
                            .unwrap_or(0.0)
                    });
            } else if self.node_meters.count.load(Ordering::Relaxed) != 0 {
                self.node_meters.publish(&[], |_, _| 0.0);
            }
        }
        if let Some(worker) = runtime.capture_worker.as_mut() {
            worker.service(&mut runtime.prepared.processor);
        }
    }

    /// Snapshot live per-node meter values (`{ "<nodeId>": [slot0, slot1, ...] }`)
    /// from the lock-free seqlocked mailbox for editor meters & scopes.
    pub fn node_meters_json(&self) -> Option<serde_json::Value> {
        network::node_meters_to_json(&self.node_meters)
    }

    /// Snapshot live modulation telemetry (`sourceValues`, `targetData`, `activeRoutes`)
    /// from the lock-free seqlocked mailbox for editor modulation rings & meters.
    pub fn mod_telemetry_json(&self) -> Option<serde_json::Value> {
        let snap = self.mod_telemetry.snapshot()?;
        Some(serde_json::json!({
            "version": 1,
            "sourceCount": snap.source_values.len(),
            "targetCount": snap.target_data.len() / 4,
            "activeRoutes": snap.active_routes,
            "sourceValues": snap.source_values,
            "targetData": snap.target_data,
        }))
    }

    /// Snapshot live RT morph telemetry (`active`, `mode`, `siteCount`, `activeMask`,
    /// `prunedMask`, `x`, `y`, `weights`) from the lock-free seqlocked mailbox.
    pub fn morph_telemetry_json(&self) -> Option<serde_json::Value> {
        let snap = self.morph_telemetry.snapshot()?;
        Some(serde_json::json!({
            "active": snap.active,
            "mode": snap.mode,
            "siteCount": snap.site_count,
            "activeMask": snap.active_mask,
            "prunedMask": snap.pruned_mask,
            "x": snap.smoothed_x,
            "y": snap.smoothed_y,
            "weights": &snap.weights[..snap.site_count],
        }))
    }

    /// Snapshot live audio analysis (`rms`, `peak`, `bands`, `waveform`, `peakHz`, `cpu`)
    /// from the lock-free mailboxes for editor scopes, FFTs, and meters.
    pub fn analysis_json(&self) -> serde_json::Value {
        let rms = f32::from_bits(self.output_rms.load(Ordering::Relaxed));
        let cpu = self.cpu_telemetry.to_json();
        if let Some(spectrum) = self.output_spectrum.snapshot() {
            serde_json::json!({
                "rms": rms,
                "peak": spectrum.peak,
                "bands": spectrum.bands.as_slice(),
                "waveform": spectrum.waveform.as_slice(),
                "waveformR": spectrum.waveform_r.as_slice(),
                "peakHz": spectrum.peak_hz,
                "sampleRate": spectrum.sample_rate,
                "cpu": cpu
            })
        } else {
            serde_json::json!({ "rms": rms, "cpu": cpu })
        }
    }

    /// Record the active runtime's latency in samples; flags `latency_changed`
    /// when a live swap alters it so hosts can notify PDC on the main thread.
    pub fn record_published_latency(&self, latency: usize) -> bool {
        if self.runtime_meta.set_latency_samples(latency) {
            self.latency_changed.store(true, Ordering::Release);
            true
        } else {
            false
        }
    }

    /// Publish a tear-free snapshot of read-only runtime metadata (latency,
    /// tail, MIDI port counts) from the audio thread (wait-free).
    pub fn record_published_runtime_meta(&self, runtime: &GraphRuntime<E>) {
        let meta = RuntimeMetaSnapshot {
            latency_samples: runtime
                .prepared
                .processor
                .latency_samples()
                .min(u32::MAX as usize) as u32,
            tail_samples: runtime.prepared.processor.tail_samples(),
            midi_in_count: runtime.midi_nodes.len().max(1) as u32,
            midi_out_count: runtime.midi_out_nodes.len() as u32,
        };
        if self.runtime_meta.publish_audio(meta) {
            self.latency_changed.store(true, Ordering::Release);
        }
    }

    /// Publish runtime metadata from the control/lifecycle thread (serialized).
    pub fn record_published_runtime_meta_control(&self, runtime: &GraphRuntime<E>) {
        self.network.set_audio_active(true);
        self.network.mark_graph_swapped();
        let meta = RuntimeMetaSnapshot {
            latency_samples: runtime
                .prepared
                .processor
                .latency_samples()
                .min(u32::MAX as usize) as u32,
            tail_samples: runtime.prepared.processor.tail_samples(),
            midi_in_count: runtime.midi_nodes.len().max(1) as u32,
            midi_out_count: runtime.midi_out_nodes.len() as u32,
        };
        if self.runtime_meta.publish_control(meta) {
            self.latency_changed.store(true, Ordering::Release);
        }
    }

    pub fn published_latency_samples(&self) -> u32 {
        self.runtime_meta.latency_samples()
    }

    pub fn published_runtime_meta(&self) -> Option<RuntimeMetaSnapshot> {
        self.runtime_meta.snapshot()
    }

    pub fn published_tail_samples(&self) -> Option<u32> {
        self.runtime_meta.snapshot()?.tail_samples
    }

    pub fn published_midi_counts(&self) -> Option<(u32, u32)> {
        let snap = self.runtime_meta.snapshot()?;
        Some((snap.midi_in_count, snap.midi_out_count))
    }

    /// Parse a project with this host's custom node registry.
    pub fn parse_project(
        &self,
        bytes: &[u8],
    ) -> Result<NativeProject, manifold_native::project::ProjectError> {
        NativeProject::parse_with_registry(bytes, &self.registry)
    }

    /// [`prepare_runtime_with_registry`] with this host's registry.
    pub fn prepare_runtime(
        &self,
        bytes: &[u8],
        rate: f32,
        max_frames: usize,
        values: Arc<ValueBank>,
        extra: E,
        validate: impl FnOnce(&NativeProject) -> bool,
    ) -> Option<Box<GraphRuntime<E>>> {
        let Some(runtime) = prepare_runtime_with_registry(
            bytes,
            rate,
            max_frames,
            values,
            extra,
            validate,
            &self.registry,
        ) else {
            let reason = match NativeProject::parse_with_registry(bytes, &self.registry) {
                Ok(_) => "Project failed host layout validation or DSP preparation".to_owned(),
                Err(err) => format!("Project parse failed: {err:?}"),
            };
            let _ = diagnostics::report_fault(
                diagnostics::HostFault {
                    fault_kind: "host.project_load_failed".into(),
                    category: "runtime".into(),
                    severity: "error".into(),
                    surface: "host".into(),
                    device_name: self.product.name.to_owned(),
                    summary: format!("Failed to prepare graph for {}", self.product.name),
                    details: reason,
                    ..Default::default()
                },
                None,
                None,
            );
            return None;
        };
        let catalog = network::ParamCatalog::build(
            bytes,
            &runtime.slot_descriptors,
            Arc::clone(&runtime.values),
            &self.registry,
        );
        self.network.stage_catalog(catalog);
        Some(runtime)
    }

    pub fn slots_for(&self, project: &NativeProject) -> HostSlots {
        host_slots(project, HostSurface::for_product(self.product.exported))
    }

    /// Apply any pending main-thread preset modulation route switch on the audio
    /// thread with zero locks and zero heap allocations.
    pub fn apply_pending_mod_preset(&self, runtime: &mut GraphRuntime<E>) -> bool {
        let idx = self.pending_mod_preset.swap(-1, Ordering::AcqRel);
        if idx < 0 {
            return false;
        }
        self.apply_mod_preset_on_audio(runtime, idx as usize)
    }

    /// Apply a factory preset's pre-encoded modulation routes directly on the
    /// audio thread (zero locks, zero heap allocations).
    pub fn apply_mod_preset_on_audio(
        &self,
        runtime: &mut GraphRuntime<E>,
        preset_idx: usize,
    ) -> bool {
        let Some(Some(cmds)) = runtime.preset_mod_commands.get(preset_idx) else {
            return false;
        };
        runtime.prepared.processor.replace_modulation_routes(cmds);
        self.active_mod_preset
            .store(preset_idx as i32, Ordering::Release);
        true
    }

    /// Clear tracked preset modulation route overrides when full state is
    /// restored or replaced.
    pub fn clear_mod_preset_state(&self) {
        self.pending_mod_preset.store(-1, Ordering::Release);
        self.active_mod_preset.store(-1, Ordering::Release);
    }

    /// Update stored project state JSON (`self.state` and committed snapshot)
    /// with a preset's `modRoutes` on the control/main thread, and queue the
    /// lock-free audio-thread update when active.
    pub fn apply_preset_mod_routes_to_state(
        &self,
        preset_idx: usize,
        routes: &[serde_json::Value],
    ) -> bool {
        let update_bytes = |bytes: &[u8]| -> Option<Arc<Vec<u8>>> {
            let mut doc: serde_json::Value = serde_json::from_slice(bytes).ok()?;
            apply_mod_routes_json(&mut doc, routes);
            serde_json::to_vec(&doc).ok().map(Arc::new)
        };
        if let Ok(mut state) = self.state.lock()
            && let Some(updated) = update_bytes(state.as_slice())
        {
            *state = updated;
        } else {
            return false;
        }
        if let Ok(mut publication) = self.publication.lock()
            && let Some(updated) = update_bytes(publication.committed.bytes.as_slice())
        {
            publication.committed.bytes = updated;
        }
        self.active_mod_preset
            .store(preset_idx as i32, Ordering::Release);
        if self.active.load(Ordering::Acquire) {
            self.pending_mod_preset
                .store(preset_idx as i32, Ordering::Release);
        }
        true
    }

    pub fn encode_state(
        state: &[u8],
        descriptors: &HostSlots,
        bank: &ValueBank,
        live_loops: Option<&LoopStateCache>,
    ) -> Option<Vec<u8>> {
        Self::encode_state_with_mod_preset(state, descriptors, bank, live_loops, None)
            .map(|(bytes, _)| bytes)
    }

    fn encode_state_with_mod_preset(
        state: &[u8],
        descriptors: &HostSlots,
        bank: &ValueBank,
        live_loops: Option<&LoopStateCache>,
        active_mod_preset: Option<usize>,
    ) -> Option<(Vec<u8>, u32)> {
        let (values, program) = bank.read_all_and_program();
        let mut document: serde_json::Value = serde_json::from_slice(state).ok()?;
        if let Some(obj) = document.as_object_mut() {
            obj.entry("stateVersion")
                .or_insert_with(|| serde_json::Value::from(1));
        }
        if let Some(preset_idx) = active_mod_preset
            && let Some(routes) = document["presets"]
                .as_array()
                .and_then(|presets| presets.get(preset_idx))
                .and_then(|preset| preset.get("modRoutes"))
                .and_then(serde_json::Value::as_array)
                .cloned()
        {
            apply_mod_routes_json(&mut document, &routes);
        }
        let entries = document["signal"]["initialParameters"].as_array_mut()?;
        for (slot, descriptor) in descriptors.iter() {
            let Some(descriptor) = descriptor else {
                continue;
            };
            if live_loops.is_some_and(|cache| cache.contains_node(descriptor.node)) {
                continue;
            }
            let normalized = values[slot];
            let physical = if descriptor
                .to_normalized(descriptor.initial)
                .is_some_and(|init_norm| init_norm == normalized)
            {
                descriptor.initial
            } else {
                descriptor.from_normalized(normalized)?
            };
            if let Some(entry) = entries.iter_mut().find(|entry| {
                entry["nodeId"] == descriptor.node && entry["id"] == descriptor.local_id
            }) {
                entry["value"] = serde_json::Value::from(physical);
            } else {
                entries.push(serde_json::json!({
                    "nodeId": descriptor.node,
                    "id": descriptor.local_id,
                    "value": physical
                }));
            }
        }
        Some((serde_json::to_vec(&document).ok()?, program))
    }
}

fn apply_mod_routes_json(document: &mut serde_json::Value, routes: &[serde_json::Value]) {
    let routes_val = serde_json::Value::Array(routes.to_vec());
    if let Some(mod_obj) = document
        .get_mut("modulation")
        .and_then(serde_json::Value::as_object_mut)
    {
        mod_obj.insert("routes".to_owned(), routes_val);
    } else if let Some(root) = document.as_object_mut() {
        root.insert(
            "modulation".to_owned(),
            serde_json::json!({ "sources": [], "routes": routes_val }),
        );
    }
}

fn upsert_mod_route_json(document: &mut serde_json::Value, slot: u64, route: serde_json::Value) {
    let mod_obj = if let Some(obj) = document
        .get_mut("modulation")
        .and_then(serde_json::Value::as_object_mut)
    {
        obj
    } else if let Some(root) = document.as_object_mut() {
        root.insert(
            "modulation".to_owned(),
            serde_json::json!({ "sources": [], "routes": [] }),
        );
        document
            .get_mut("modulation")
            .and_then(serde_json::Value::as_object_mut)
            .expect("inserted modulation object")
    } else {
        return;
    };
    let routes = mod_obj
        .entry("routes".to_owned())
        .or_insert_with(|| serde_json::Value::Array(Vec::new()));
    if let Some(arr) = routes.as_array_mut() {
        if let Some(existing) = arr
            .iter_mut()
            .find(|entry| entry["slot"].as_u64() == Some(slot))
        {
            *existing = route;
        } else {
            arr.push(route);
        }
    }
}

fn remove_mod_route_json(document: &mut serde_json::Value, slot: u64) {
    if let Some(arr) = document
        .get_mut("modulation")
        .and_then(serde_json::Value::as_object_mut)
        .and_then(|obj| obj.get_mut("routes"))
        .and_then(serde_json::Value::as_array_mut)
    {
        arr.retain(|entry| entry["slot"].as_u64() != Some(slot));
    }
}

type PublishedGraph = (Vec<u8>, Option<Arc<ProjectPackage>>);

impl<E> GraphHost<E> {
    fn active_mod_preset_index(&self) -> Option<usize> {
        let idx = self.active_mod_preset.load(Ordering::Acquire);
        (idx >= 0).then_some(idx as usize)
    }

    pub fn current_state_bytes(&self) -> Option<Vec<u8>> {
        self.recover_rejected_live_edits();
        let state = self.state.lock().ok()?;
        let descriptors = self.descriptors.lock().ok()?;
        let bank = self.values.lock().ok()?;
        Self::encode_state_with_mod_preset(
            state.as_slice(),
            &descriptors,
            &bank,
            None,
            self.active_mod_preset_index(),
        )
        .map(|(bytes, _)| bytes)
    }

    pub fn published_snapshot(&self) -> Option<(Vec<u8>, Option<Arc<ProjectPackage>>)> {
        self.published_snapshot_with_program()
            .map(|(snapshot, _)| snapshot)
    }

    fn published_snapshot_with_program(&self) -> Option<(PublishedGraph, u32)> {
        self.recover_rejected_live_edits();
        let mut publication = self.publication.lock().ok()?;
        let generation = self.published_generation.load(Ordering::Acquire);
        publication.acknowledge(generation);
        // When a full state restore succeeded while active but the audio thread has not
        // yet run a process() block (e.g. host project open -> save while stopped/muted),
        // prefer the validated staged snapshot over the stale committed baseline.
        // Unacknowledged live route/parameter edits still wait for audio-thread adoption.
        let pub_ref = &mut *publication;
        let snapshot = if !pub_ref.has_live_edit() {
            pub_ref
                .staged
                .last_mut()
                .map(|(_, staged)| staged)
                .unwrap_or(&mut pub_ref.committed)
        } else {
            &mut pub_ref.committed
        };
        if let Some(cache) = snapshot.loop_cache.as_mut() {
            let refreshed = cache.refresh(snapshot.bytes.as_slice())?;
            snapshot.bytes = Arc::new(refreshed);
        }
        let (bytes, program) = Self::encode_state_with_mod_preset(
            snapshot.bytes.as_slice(),
            &snapshot.descriptors,
            &snapshot.values,
            snapshot.loop_cache.as_ref(),
            self.active_mod_preset_index(),
        )?;
        Some(((bytes, snapshot.package.clone()), program))
    }

    pub fn published_state_bytes(&self) -> Option<Vec<u8>> {
        self.published_snapshot().map(|(bytes, _)| bytes)
    }
}

pub fn prepare_runtime<E>(
    bytes: &[u8],
    rate: f32,
    max_frames: usize,
    values: Arc<ValueBank>,
    extra: E,
    validate: impl FnOnce(&NativeProject) -> bool,
) -> Option<Box<GraphRuntime<E>>> {
    prepare_runtime_with_registry(
        bytes,
        rate,
        max_frames,
        values,
        extra,
        validate,
        &default_node_registry(),
    )
}

pub fn prepare_runtime_with_registry<E>(
    bytes: &[u8],
    rate: f32,
    max_frames: usize,
    values: Arc<ValueBank>,
    extra: E,
    validate: impl FnOnce(&NativeProject) -> bool,
    registry: &Arc<NodeRegistry>,
) -> Option<Box<GraphRuntime<E>>> {
    let project = NativeProject::parse_with_registry(bytes, registry).ok()?;
    if !validate(&project) {
        return None;
    }
    let io_buffers = project
        .io_layout()
        .map(|layout| IoHostBuffers::prepare(layout, max_frames))
        .transpose()
        .ok()?;
    let document: serde_json::Value = serde_json::from_slice(bytes).ok()?;
    let midi_nodes: Vec<u64> = document["signal"]["nodes"]
        .as_array()?
        .iter()
        .filter_map(|node| {
            (node["type"] == "midi-input")
                .then(|| node["id"].as_u64())
                .flatten()
        })
        .collect();
    let midi_out_nodes: Vec<u64> = document["signal"]["nodes"]
        .as_array()?
        .iter()
        .filter_map(|node| {
            (node["type"] == "midi-output")
                .then(|| node["id"].as_u64())
                .flatten()
        })
        .collect();
    let midi_node = midi_nodes.first().copied();
    let bindings = project.host_bindings().to_vec();
    let project_params = project.host_parameters();
    let slot_descriptors = values
        .slots()
        .map(|slot| {
            (
                slot,
                bindings
                    .iter()
                    .find(|binding| binding.slot as usize == slot)
                    .and_then(|binding| {
                        project_params
                            .iter()
                            .find(|parameter| parameter.id == binding.graph_parameter)
                            .copied()
                    }),
            )
        })
        .collect();
    let preset_mod_commands = (0..project.presets().len())
        .map(|index| {
            project
                .preset_mod_route_specs(index)
                .map(|specs| specs.iter().map(|spec| spec.to_command_args()).collect())
        })
        .collect();
    let prepared = if project.supports_live_routes() {
        project.prepare_patchable_with_state(rate, max_frames)
    } else {
        project.prepare_with_state(rate, max_frames)
    }
    .ok()?;
    let mut all_node_ids: Vec<u64> = document["signal"]["nodes"]
        .as_array()?
        .iter()
        .filter_map(|node| node["id"].as_u64())
        .collect();
    all_node_ids.sort_unstable();
    all_node_ids.dedup();
    let mut meter_targets: Vec<(u64, u32)> = Vec::new();
    'nodes: for node_id in all_node_ids {
        if prepared.processor.node_meter(node_id, 0).is_some() {
            for slot in 0..MAX_METER_SLOTS_PER_NODE {
                if meter_targets.len() >= MAX_NODE_METER_SLOTS {
                    break 'nodes;
                }
                if prepared
                    .processor
                    .node_meter(node_id, slot as usize)
                    .is_some()
                {
                    meter_targets.push((node_id, slot));
                } else {
                    break;
                }
            }
        }
    }
    let meter_targets = meter_targets.into_boxed_slice();
    let slot_indices = values
        .slots()
        .map(|slot| {
            (
                slot,
                bindings
                    .iter()
                    .find(|binding| binding.slot as usize == slot)
                    .and_then(|binding| {
                        prepared
                            .processor
                            .host_parameters()
                            .iter()
                            .position(|parameter| {
                                parameter.id == binding.graph_parameter
                                    && prepared
                                        .processor
                                        .node_parameter_target(parameter.node, parameter.local_id)
                                        .is_some()
                            })
                    }),
            )
        })
        .collect();
    let (loop_mailbox, loop_worker) = if prepared.prepared_loop_specs().is_empty() {
        (None, None)
    } else {
        let (mailbox, worker) = LoopStateMailbox::prepare(
            &prepared.processor,
            prepared.prepared_loop_specs(),
            rate.round() as u32,
        )?;
        (Some(mailbox), Some(worker))
    };
    let param_base: Vec<f32> = prepared
        .processor
        .host_parameters()
        .iter()
        .map(|parameter| {
            let current = prepared
                .processor
                .node_parameter_target(parameter.node, parameter.local_id)
                .unwrap_or(parameter.initial);
            parameter.to_normalized(current).unwrap_or(0.0)
        })
        .collect();
    let param_mod = vec![0.0; param_base.len()];
    Some(Box::new(GraphRuntime {
        generation: 0,
        sample_rate: rate as f64,
        capture_worker: None,
        loop_mailbox,
        loop_worker,
        preserve_capture_history: false,
        values,
        prepared,
        spectrum: OutputSpectrum::prepare(rate),
        buffers: HostBuffers::prepare(max_frames),
        io_buffers,
        extra,
        max_frames,
        automation: Vec::with_capacity(MAX_AUTOMATION),
        param_base,
        param_mod,
        automation_has_value: false,
        events: Vec::with_capacity(MAX_NOTES),
        slot_indices,
        slot_descriptors,
        preset_mod_commands,
        mod_telemetry_scratch: vec![0.0f32; MOD_TELEMETRY_DATA_LEN].into_boxed_slice(),
        meter_targets,
        midi_node,
        midi_nodes,
        midi_out_nodes,
        cpu_tracker: CpuLoadTracker::new(),
    }))
}

/// Why a capture worker could not be attached to a runtime.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaptureAttachError {
    /// The project state is not valid JSON.
    InvalidProject,
    /// The capture mailbox for the prepared capacity could not be allocated.
    Mailbox,
}

pub fn attach_capture_worker<E>(
    runtime: &mut GraphRuntime<E>,
    bytes: &[u8],
) -> Result<Option<Arc<CaptureMailbox>>, CaptureAttachError> {
    let document: serde_json::Value =
        serde_json::from_slice(bytes).map_err(|_| CaptureAttachError::InvalidProject)?;
    if document["signal"]["selectedCaptureNodeId"]
        .as_u64()
        .is_none()
    {
        return Ok(None);
    }
    let frames = runtime.prepared.prepared_capture_capacity();
    let mailbox = CaptureMailbox::new(frames).ok_or(CaptureAttachError::Mailbox)?;
    runtime.capture_worker = Some(AudioCaptureWorker::new(Arc::clone(&mailbox)));
    Ok(Some(mailbox))
}

pub fn build_presentation(
    bytes: &[u8],
    project: &NativeProject,
    exported: bool,
) -> Option<serde_json::Value> {
    let document: serde_json::Value = serde_json::from_slice(bytes).ok()?;
    let nodes: Vec<_> = document["signal"]["nodes"]
        .as_array()?
        .iter()
        .map(|node| {
            let mut obj = serde_json::json!({"id": node["id"], "type": node["type"]});
            if let Some(cfg) = node.get("configuration")
                && !cfg.is_null()
            {
                obj["configuration"] = cfg.clone();
            }
            obj
        })
        .collect();
    let descriptors = host_slots(project, HostSurface::for_product(exported));
    let controls: Vec<_> = descriptors
        .iter()
        .filter_map(|(&slot, descriptor)| {
            descriptor.map(|descriptor| {
                serde_json::json!({
                    "id": HOST_SLOT_BASE + slot as u32,
                    "nodeId": descriptor.node,
                    "parameterId": descriptor.local_id,
                    "min": descriptor.min,
                    "max": descriptor.max,
                    "discrete": descriptor.discrete,
                    "normalized": 0.0,
                })
            })
        })
        .collect();
    let (morph_editor_meta, morph_bank_slots) =
        GraphHost::<()>::morph_editor_state_from_bytes(bytes);
    let pres = serde_json::json!({
        "schemaVersion": 1,
        "id": "manifold.graph",
        "hostSlotCount": if exported { None } else { Some(manifold_native::parameters::STUDIO_HOST_SLOT_COUNT) },
        "nodes": nodes,
        "controls": controls,
        "captureGesture": true,
        "resourceAck": true,
        "liveRoutes": project.supports_live_routes(),
        "connections": document["signal"]["connections"],
        "captureSources": document["signal"]["captureSources"],
        "selectedCaptureNodeId": document["signal"]["selectedCaptureNodeId"],
        "morphBankSlots": morph_bank_slots,
        "morphEditorMeta": morph_editor_meta.unwrap_or(serde_json::Value::Null),
    });
    Some(pres)
}

pub fn stable_offset_sort<T>(items: &mut [T], offset: impl Fn(&T) -> usize) {
    for index in 1..items.len() {
        let mut cursor = index;
        while cursor > 0 && offset(&items[cursor - 1]) > offset(&items[cursor]) {
            items.swap(cursor - 1, cursor);
            cursor -= 1;
        }
    }
}

/// Whether two projects expose the same host-visible audio buses.
///
/// Only declared input/output buses (ids, names, widths, optionality) are a
/// host contract; channel bindings are internal routing. A routing-only edit
/// therefore never forces CLAP or VST3 to renegotiate I/O or restart the
/// component, while any bus change does. `None` is the projectless default.
pub fn same_bus_shape(
    current: Option<&manifold_core::io::IoLayout>,
    next: Option<&manifold_core::io::IoLayout>,
) -> bool {
    match (current, next) {
        (None, None) => true,
        (Some(a), Some(b)) => a.inputs == b.inputs && a.outputs == b.outputs,
        _ => false,
    }
}

/// Stamp `"productId"` into a serialized host state document when running as an
/// exported standalone product so another exported plug-in cannot accidentally
/// load this product's state or script package.
pub fn stamp_state_product_id(bytes: Vec<u8>, exported: bool, product_id: &str) -> Vec<u8> {
    if !exported || product_id.is_empty() {
        return bytes;
    }
    let Ok(mut doc) = serde_json::from_slice::<serde_json::Value>(&bytes) else {
        return bytes;
    };
    if let Some(map) = doc.as_object_mut() {
        map.insert(
            "productId".to_owned(),
            serde_json::Value::String(product_id.to_owned()),
        );
        return serde_json::to_vec(&doc).unwrap_or(bytes);
    }
    bytes
}

/// Verify that an incoming DAW state payload belongs to this exported plug-in
/// (rejecting mismatched `productId` or arbitrary foreign `manifold.package`
/// payloads) and strip the adapter-only `productId` field before strict project
/// parsing.
pub fn verify_and_strip_state_product_id(
    bytes: Vec<u8>,
    exported: bool,
    product_id: &str,
    default_package: &[u8],
) -> Option<Vec<u8>> {
    let Ok(mut doc) = serde_json::from_slice::<serde_json::Value>(&bytes) else {
        return Some(bytes);
    };
    let Some(map) = doc.as_object_mut() else {
        return Some(bytes);
    };
    let is_package =
        map.get("format").and_then(serde_json::Value::as_str) == Some("manifold.package");
    let stamped_id = map
        .remove("productId")
        .and_then(|v| v.as_str().map(str::to_owned));
    if exported {
        match stamped_id.as_deref() {
            Some(found) if found != product_id => return None,
            None if is_package && !legacy_package_matches_default(map, default_package) => {
                return None;
            }
            _ => {}
        }
    }
    if stamped_id.is_some() {
        serde_json::to_vec(&doc).ok()
    } else {
        Some(bytes)
    }
}

/// Allow legacy pre-`productId` saves from the *same* exported product by
/// checking immutable package identity (`packageId` and `control.sha256`)
/// against the product's embedded default package rather than raw bytes.
fn legacy_package_matches_default(
    incoming: &serde_json::Map<String, serde_json::Value>,
    default_package: &[u8],
) -> bool {
    let Ok(default_doc) = serde_json::from_slice::<serde_json::Value>(default_package) else {
        return false;
    };
    let Some(expected_id) = default_doc
        .get("packageId")
        .and_then(serde_json::Value::as_str)
    else {
        return false;
    };
    let Some(actual_id) = incoming
        .get("packageId")
        .and_then(serde_json::Value::as_str)
    else {
        return false;
    };
    if actual_id != expected_id {
        return false;
    }
    let expected_sha = default_doc
        .get("control")
        .and_then(|c| c.get("sha256"))
        .and_then(serde_json::Value::as_str);
    let actual_sha = incoming
        .get("control")
        .and_then(|c| c.get("sha256"))
        .and_then(serde_json::Value::as_str);
    match (expected_sha, actual_sha) {
        (Some(e), Some(a)) => e == a,
        (None, None) => true,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    #[test]
    fn published_runtime_meta_interleaved_writers_never_tear_or_spin() {
        let meta = Arc::new(PublishedRuntimeMeta::new());
        let done = Arc::new(AtomicBool::new(false));
        let valid_snaps = [
            RuntimeMetaSnapshot {
                latency_samples: 64,
                tail_samples: Some(1024),
                midi_in_count: 1,
                midi_out_count: 2,
            },
            RuntimeMetaSnapshot {
                latency_samples: 256,
                tail_samples: None,
                midi_in_count: 3,
                midi_out_count: 4,
            },
            RuntimeMetaSnapshot {
                latency_samples: 512,
                tail_samples: Some(8192),
                midi_in_count: 5,
                midi_out_count: 0,
            },
        ];

        std::thread::scope(|scope| {
            // Control writer 1 hammering publish_control.
            let m1 = Arc::clone(&meta);
            let d1 = Arc::clone(&done);
            let h1 = scope.spawn(move || {
                for i in 0..4_000 {
                    m1.publish_control(valid_snaps[i % 2]);
                }
                d1.store(true, Ordering::Release);
            });

            // Control writer 2 hammering publish_control + clear concurrently.
            let m2 = Arc::clone(&meta);
            let d2 = Arc::clone(&done);
            let h2 = scope.spawn(move || {
                let mut i = 0usize;
                while !d2.load(Ordering::Acquire) {
                    if i.is_multiple_of(3) {
                        m2.clear();
                    } else {
                        m2.publish_control(valid_snaps[2]);
                    }
                    i += 1;
                }
            });

            // Audio-thread writer publishing independently on the wait-free audio slot.
            let m3 = Arc::clone(&meta);
            let d3 = Arc::clone(&done);
            let h3 = scope.spawn(move || {
                let mut i = 0usize;
                while !d3.load(Ordering::Acquire) {
                    m3.publish_audio(valid_snaps[i % 3]);
                    i += 1;
                }
            });

            // Concurrent reader checking every snapshot is internally coherent.
            let m4 = Arc::clone(&meta);
            let d4 = Arc::clone(&done);
            let h4 = scope.spawn(move || {
                let mut reads = 0usize;
                while !d4.load(Ordering::Acquire) || reads < 512 {
                    if let Some(snap) = m4.snapshot() {
                        assert!(
                            valid_snaps.contains(&snap),
                            "torn snapshot observed: {snap:?}"
                        );
                    }
                    let scalar = m4.latency_samples();
                    assert!(
                        [0, 64, 256, 512].contains(&scalar),
                        "invalid scalar latency: {scalar}"
                    );
                    reads += 1;
                }
            });

            h1.join().unwrap();
            h2.join().unwrap();
            h3.join().unwrap();
            h4.join().unwrap();
        });

        meta.clear();
        assert_eq!(meta.snapshot(), None);
    }

    #[test]
    fn published_runtime_meta_control_audio_interleaving_keeps_scalar_and_snapshot_in_sync() {
        use std::sync::Barrier;

        let meta = Arc::new(PublishedRuntimeMeta::new());
        let entered = Arc::new(Barrier::new(2));
        let release = Arc::new(Barrier::new(2));
        {
            let entered_c = Arc::clone(&entered);
            let release_c = Arc::clone(&release);
            *meta.test_after_control_stamp.lock().unwrap() = Some(Box::new(move |_| {
                entered_c.wait();
                release_c.wait();
            }));
        }

        let control_meta = RuntimeMetaSnapshot {
            latency_samples: 64,
            tail_samples: Some(128),
            midi_in_count: 1,
            midi_out_count: 0,
        };
        let audio_meta = RuntimeMetaSnapshot {
            latency_samples: 256,
            tail_samples: Some(512),
            midi_in_count: 1,
            midi_out_count: 1,
        };

        std::thread::scope(|scope| {
            // 1. Control claims stamp 1 (latency 64), then pauses before writing control_slot.
            let m_ctrl = Arc::clone(&meta);
            let ctrl_handle = scope.spawn(move || m_ctrl.publish_control(control_meta));

            entered.wait();
            // 2. Audio claims stamp 2 (latency 256) and writes audio_slot.
            assert!(meta.publish_audio(audio_meta));
            // 3. Resume control so its older stamp 1 writes control_slot after stamp 2 completed.
            release.wait();
            let _ = ctrl_handle.join().unwrap();
        });

        // Both snapshot() and latency_samples() MUST agree on stamp 2 (256), never 64!
        assert_eq!(meta.snapshot(), Some(audio_meta));
        assert_eq!(meta.latency_samples(), 256);
    }

    #[test]
    fn published_runtime_meta_survives_u32_max_stamp_rollover() {
        let meta = PublishedRuntimeMeta::new();
        meta.next_stamp
            .store(u64::from(u32::MAX), Ordering::Relaxed);

        let s1 = RuntimeMetaSnapshot {
            latency_samples: 64,
            tail_samples: Some(64),
            midi_in_count: 1,
            midi_out_count: 0,
        };
        let s2 = RuntimeMetaSnapshot {
            latency_samples: 256,
            tail_samples: Some(256),
            midi_in_count: 1,
            midi_out_count: 1,
        };
        let s3 = RuntimeMetaSnapshot {
            latency_samples: 128,
            tail_samples: None,
            midi_in_count: 2,
            midi_out_count: 2,
        };

        // Stamp 4,294,967,295 (u32::MAX)
        assert!(meta.publish_control(s1));
        assert_eq!(meta.snapshot(), Some(s1));
        assert_eq!(meta.latency_samples(), 64);

        // Stamp 4,294,967,296 (u32::MAX + 1)
        assert!(meta.publish_audio(s2));
        assert_eq!(meta.snapshot(), Some(s2));
        assert_eq!(meta.latency_samples(), 256);

        // Stamp 4,294,967,297 (u32::MAX + 2)
        assert!(meta.publish_control(s3));
        assert_eq!(meta.snapshot(), Some(s3));
        assert_eq!(meta.latency_samples(), 128);

        // Clear keeps snapshot inactive while preserving latest stamped latency (128).
        meta.clear();
        assert_eq!(meta.snapshot(), None);
        assert_eq!(meta.latency_samples(), 128);
    }

    #[test]
    fn published_runtime_meta_latency_getter_is_wait_free_while_writer_suspended_odd() {
        use std::sync::Barrier;

        let meta = Arc::new(PublishedRuntimeMeta::new());
        let initial = RuntimeMetaSnapshot {
            latency_samples: 64,
            tail_samples: Some(128),
            midi_in_count: 1,
            midi_out_count: 0,
        };
        let next = RuntimeMetaSnapshot {
            latency_samples: 256,
            tail_samples: Some(512),
            midi_in_count: 1,
            midi_out_count: 1,
        };
        assert!(meta.publish_control(initial));
        assert_eq!(meta.latency_samples(), 64);

        let entered_odd = Arc::new(Barrier::new(2));
        let release_odd = Arc::new(Barrier::new(2));
        {
            let entered_c = Arc::clone(&entered_odd);
            let release_c = Arc::clone(&release_odd);
            *meta.control_slot.test_after_odd_seq.lock().unwrap() = Some(Box::new(move |seq| {
                assert_eq!(seq & 1, 1, "hook must fire while seqlock counter is odd");
                entered_c.wait();
                release_c.wait();
            }));
        }

        std::thread::scope(|scope| {
            let m_writer = Arc::clone(&meta);
            let writer_handle = scope.spawn(move || m_writer.publish_control(next));

            // Wait until the control writer has marked its sequence counter ODD and suspended.
            entered_odd.wait();
            // Reader MUST complete without waiting for the suspended writer and return the last completed latency (64)!
            assert_eq!(meta.latency_samples(), 64);

            // Release the suspended writer and confirm the completed write becomes visible.
            release_odd.wait();
            assert!(writer_handle.join().unwrap());
        });

        assert_eq!(meta.latency_samples(), 256);
        assert_eq!(meta.snapshot(), Some(next));
    }

    #[test]
    fn published_runtime_meta_set_latency_agrees_with_snapshot_after_audio_publish() {
        let meta = PublishedRuntimeMeta::new();
        let audio_snap = RuntimeMetaSnapshot {
            latency_samples: 256,
            tail_samples: Some(1024),
            midi_in_count: 2,
            midi_out_count: 3,
        };
        assert!(meta.publish_audio(audio_snap));
        assert!(meta.set_latency_samples(64));

        assert_eq!(meta.latency_samples(), 64);
        let snap = meta.snapshot().expect("snapshot remains active");
        assert_eq!(snap.latency_samples, 64);
        assert_eq!(snap.tail_samples, Some(1024));
        assert_eq!(snap.midi_in_count, 2);
        assert_eq!(snap.midi_out_count, 3);
    }

    #[test]
    fn published_runtime_meta_fallback_after_four_retries_never_returns_torn_or_stale_latency() {
        let meta = Arc::new(PublishedRuntimeMeta::new());
        let ctrl_initial = RuntimeMetaSnapshot {
            latency_samples: 64,
            tail_samples: Some(64),
            midi_in_count: 1,
            midi_out_count: 0,
        };
        let audio_snap = RuntimeMetaSnapshot {
            latency_samples: 256,
            tail_samples: Some(256),
            midi_in_count: 1,
            midi_out_count: 1,
        };
        assert!(meta.publish_control(ctrl_initial));
        assert!(meta.publish_audio(audio_snap));

        // 1. Concurrent `clear()` calls never invalidate `lat_seq`, so scalar read
        //    returns audio's 256 directly on attempt 0.
        let m_clear = Arc::clone(&meta);
        *meta
            .control_slot
            .test_on_latency_read_attempt
            .lock()
            .unwrap() = Some(Box::new(move |_| {
            m_clear.clear();
        }));
        assert_eq!(meta.latency_samples(), 256);

        // 2. Four real latency publications during all 4 attempts exhaust the
        //    double-buffered retries and exercise the single-atomic fallback:
        //    must return a coherently committed latency from inside the read (128),
        //    never stale 64 and never a torn pair.
        let m_churn = Arc::clone(&meta);
        let latencies = [100usize, 110, 120, 128];
        *meta
            .control_slot
            .test_on_latency_read_attempt
            .lock()
            .unwrap() = Some(Box::new(move |attempt| {
            let lat = latencies[attempt as usize];
            m_churn.set_latency_samples(lat);
        }));
        assert_eq!(meta.latency_samples(), 128);
        *meta
            .control_slot
            .test_on_latency_read_attempt
            .lock()
            .unwrap() = None;
        assert_eq!(meta.latency_samples(), 128);
    }

    #[test]
    fn published_runtime_meta_audio_detects_pre_reserved_control_stamp() {
        use std::sync::Barrier;

        let meta = Arc::new(PublishedRuntimeMeta::new());
        let base = RuntimeMetaSnapshot {
            latency_samples: 64,
            tail_samples: Some(64),
            midi_in_count: 1,
            midi_out_count: 0,
        };
        let ctrl_mid = RuntimeMetaSnapshot {
            latency_samples: 256,
            tail_samples: Some(256),
            midi_in_count: 1,
            midi_out_count: 0,
        };
        assert!(meta.publish_audio(base));

        let entered = Arc::new(Barrier::new(2));
        let release = Arc::new(Barrier::new(2));
        {
            let entered_c = Arc::clone(&entered);
            let release_c = Arc::clone(&release);
            *meta.test_after_control_stamp.lock().unwrap() = Some(Box::new(move |_| {
                entered_c.wait();
                release_c.wait();
            }));
        }

        std::thread::scope(|scope| {
            // Control reserves stamp 2 (lat=256) BEFORE audio starts reading, then pauses.
            let m_ctrl = Arc::clone(&meta);
            let ctrl_handle = scope.spawn(move || m_ctrl.publish_control(ctrl_mid));

            entered.wait();
            // Audio publishes lat=64 at stamp 3 while stamp 2 is reserved in flight.
            // Latest observed stamp is 1, whose successor is 2 != 3 -> MUST notify (true)!
            assert!(
                meta.publish_audio(base),
                "pre-reserved intervening control stamp must not cause a false-negative notification"
            );
            release.wait();
            let _ = ctrl_handle.join().unwrap();
        });

        assert_eq!(meta.latency_samples(), 64);
        assert_eq!(meta.snapshot(), Some(base));
    }

    #[test]
    fn node_meters_mailbox_publishes_real_loudness_meter_and_clears_on_unmetered_swap() {
        let mailbox = NodeMetersMailbox::new();
        assert_eq!(mailbox.snapshot(), None);
        mailbox.publish(&[(4, 0), (4, 1), (7, 0)], |node_id, slot| {
            match (node_id, slot) {
                (4, 0) => -14.2,
                (4, 1) => f32::NAN,
                (7, 0) => -3.5,
                _ => 0.0,
            }
        });
        let snap = mailbox.snapshot().expect("published meter snapshot");
        assert_eq!(snap.len(), 3);
        assert_eq!(snap[0].0, 4);
        assert_eq!(snap[0].1, 0);
        assert!((snap[0].2 - (-14.2)).abs() < 1e-4);
        assert!(snap[1].2.is_nan());
        assert_eq!(snap[2], (7, 0, -3.5));

        let mut ws = manifold_native::author::GraphWorkspace::new();
        ws.set_input_source(manifold_native::author::InputSource::External);
        ws.add(4, "loudness-meter").unwrap();
        ws.connect(1, "out", 4, "audio").unwrap();
        ws.connect(4, "audio", 3, "in").unwrap();
        let bytes = ws.to_project_json().unwrap();

        let (host, _, _, bank) = GraphHost::<()>::new(
            &bytes,
            ProductMeta {
                name: "MeterTest",
                id: "test.meter",
                exported: true,
            },
            1,
        );
        let mut runtime = host
            .prepare_runtime(&bytes, 48_000.0, 128, Arc::clone(&bank), (), |_| true)
            .expect("prepare loudness-meter runtime");
        let slots_for_4: Vec<u32> = runtime
            .meter_targets
            .iter()
            .filter_map(|&(node_id, slot)| (node_id == 4).then_some(slot))
            .collect();
        assert_eq!(
            slots_for_4,
            vec![0, 1, 2, 3, 4, 5, 6, 7],
            "loudness-meter must expose slots 0..=7"
        );

        let mut in_l = [0.0f32; 128];
        let mut in_r = [0.0f32; 128];
        for (i, (l, r)) in in_l.iter_mut().zip(&mut in_r).enumerate() {
            let s = (i as f32 * 0.13).sin() * 0.5;
            *l = s;
            *r = s;
        }
        let mut out_l = [0.0f32; 128];
        let mut out_r = [0.0f32; 128];
        for _ in 0..8 {
            runtime
                .prepared
                .processor
                .process(manifold_native::AudioBlock {
                    main: Some([&in_l, &in_r]),
                    sidechain: None,
                    output: [&mut out_l, &mut out_r],
                    events: &[],
                })
                .unwrap();
        }

        // Closed editor must not publish meters.
        host.service_audio_telemetry(&mut runtime, 128);
        assert_eq!(host.node_meters_json(), None);

        // Open editor publishes all 8 slots lock-free.
        host.editor_open.store(true, Ordering::Release);
        host.service_audio_telemetry(&mut runtime, 128);
        let meters = host.node_meters_json().expect("nodeMeters JSON");
        let slots = meters["4"].as_array().expect("node 4 meter array");
        assert_eq!(slots.len(), 8);
        for val in slots {
            assert!(val.as_f64().is_some_and(f64::is_finite));
        }

        // Swapping to an unmetered graph clears stale meters cleanly.
        let mut plain_ws = manifold_native::author::GraphWorkspace::new();
        plain_ws.set_input_source(manifold_native::author::InputSource::External);
        plain_ws.add(4, "gain").unwrap();
        plain_ws.connect(1, "out", 4, "audio").unwrap();
        plain_ws.connect(4, "out", 3, "in").unwrap();
        let plain_bytes = plain_ws.to_project_json().unwrap();
        let mut plain_runtime = host
            .prepare_runtime(&plain_bytes, 48_000.0, 128, Arc::clone(&bank), (), |_| true)
            .expect("prepare unmetered runtime");
        assert!(plain_runtime.meter_targets.is_empty());
        host.service_audio_telemetry(&mut plain_runtime, 128);
        assert_eq!(host.node_meters_json(), None);
    }

    #[test]
    fn install_morph_bank_swaps_lock_free_persists_state_and_publishes_telemetry() {
        let mut ws = manifold_native::author::GraphWorkspace::new();
        ws.set_input_source(manifold_native::author::InputSource::External);
        ws.add(4, "control-value").unwrap(); // morphX
        ws.add(5, "control-value").unwrap(); // morphY
        ws.add(6, "gain").unwrap();
        ws.connect(1, "out", 6, "audio").unwrap();
        ws.connect(6, "out", 3, "in").unwrap();
        let bytes = ws.to_project_json().unwrap();

        let (host, _, _, bank) = GraphHost::<()>::new(
            &bytes,
            ProductMeta {
                name: "MorphHostTest",
                id: "test.morph",
                exported: true,
            },
            2,
        );
        let mut runtime = host
            .prepare_runtime(&bytes, 48_000.0, 128, Arc::clone(&bank), (), |_| true)
            .expect("prepare morph runtime");

        let editor_meta = serde_json::json!({
            "fieldName": "Test Field",
            "siteIds": ["alpha", "beta"],
        });
        let upload = editor::NodeResourceUpload {
            node_ids: vec![0],
            slot: 0,
            kind: manifold_core::resource::MORPH_BANK,
            meta: vec![
                2.0, 2.0, 1.0, 0.0, 0.0,
                0.0, // Voronoi, 2 sites, 1 param, no smoothing/prewarm
                4.0, 0.0, 0.0, 1.0, 5.0, 0.0, 0.0, 1.0,
            ],
            data: vec![
                0.0, 0.5, 1.0, 0.5, // site coords
                6.0, 0.0, 0.0, 0.0, 2.0, 0.25, 0.25, 1.25, // node 6 gain
            ],
            editor_meta: Some(editor_meta.clone()),
        };
        assert!(host.install_morph_bank_from_resource(&upload));

        // Persisted into state JSON so DAW save/reopen restores both the RT morph bank and
        // off-audio opaque editor metadata automatically.
        let saved = host.current_state_bytes().expect("saved state");
        let (persisted_meta, persisted_slots) =
            GraphHost::<()>::morph_editor_state_from_bytes(&saved);
        assert_eq!(persisted_meta, Some(editor_meta));
        assert!(persisted_slots.is_empty());
        let reopened = NativeProject::parse_with_registry(&saved, host.registry())
            .expect("reopen saved project with morph resource")
            .prepare_with_registry(48_000.0, 128, host.registry())
            .expect("prepare reopened project");
        assert!(
            reopened.morph_bank().is_some(),
            "DAW reopen must restore RT MorphBank automatically"
        );

        // Lock-free audio-thread drain installs bank and morphs gain automatically on process().
        assert!(host.drain_live_node_commands(&mut runtime));
        assert!(runtime.prepared.processor.set_parameter(4, 0, 1.0));
        assert!(runtime.prepared.processor.set_parameter(5, 0, 0.5));
        let in_l = [0.5f32; 128];
        let in_r = [0.5f32; 128];
        let mut out_l = [0.0f32; 128];
        let mut out_r = [0.0f32; 128];
        runtime
            .prepared
            .processor
            .process(manifold_native::AudioBlock {
                main: Some([&in_l, &in_r]),
                sidechain: None,
                output: [&mut out_l, &mut out_r],
                events: &[],
            })
            .unwrap();
        assert!(
            (runtime
                .prepared
                .processor
                .node_parameter_target(6, 0)
                .unwrap()
                - 1.25)
                .abs()
                < 1e-5
        );

        host.service_audio_telemetry(&mut runtime, 128);
        let morph_json = host.morph_telemetry_json().expect("morph telemetry JSON");
        assert_eq!(morph_json["active"], true);
        assert_eq!(morph_json["siteCount"], 2);
        let weights = morph_json["weights"].as_array().expect("weights array");
        assert!((weights[1].as_f64().unwrap() - 1.0).abs() < 1e-4);
    }

    #[test]
    fn exported_product_state_binding_stamps_and_rejects_foreign_states() {
        let raw = br#"{"schemaVersion":1,"nodes":[]}"#.to_vec();
        let stamped = stamp_state_product_id(raw.clone(), true, "arts.shamanic.synth.a");
        // Matching exported product passes and strips the adapter envelope field.
        let ok =
            verify_and_strip_state_product_id(stamped.clone(), true, "arts.shamanic.synth.a", b"")
                .expect("matching productId should pass");
        let parsed: serde_json::Value = serde_json::from_slice(&ok).unwrap();
        assert!(parsed.get("productId").is_none());

        // Different exported product MUST reject the foreign state.
        assert!(
            verify_and_strip_state_product_id(stamped, true, "arts.shamanic.synth.b", b"")
                .is_none(),
            "foreign productId must be rejected"
        );

        // Unstamped legacy save from the SAME exported product (same packageId + control.sha256
        // with edited state) MUST still load cleanly.
        let default_pkg = br#"{"format":"manifold.package","packageId":"synth.b","control":{"sha256":"abc123"},"state":{"x":1}}"#;
        let legacy_same = br#"{"format":"manifold.package","packageId":"synth.b","control":{"sha256":"abc123"},"state":{"x":42}}"#.to_vec();
        assert!(
            verify_and_strip_state_product_id(
                legacy_same,
                true,
                "arts.shamanic.synth.b",
                default_pkg
            )
            .is_some(),
            "legacy save from the same exported product must still load"
        );

        // Unstamped arbitrary foreign manifold.package MUST be rejected by an exported product.
        let foreign_pkg = br#"{"format":"manifold.package","packageId":"synth.a","control":{"sha256":"evil999"},"state":{}}"#.to_vec();
        assert!(
            verify_and_strip_state_product_id(
                foreign_pkg.clone(),
                true,
                "arts.shamanic.synth.b",
                default_pkg
            )
            .is_none(),
            "foreign manifold.package must be rejected by exported plugin"
        );

        // Generic Manifold Graph shell (exported=false) still accepts packages cleanly.
        assert!(
            verify_and_strip_state_product_id(
                foreign_pkg,
                false,
                "arts.shamanic.manifold.graph",
                b""
            )
            .is_some()
        );
    }

    #[test]
    fn morph_swap_slot_rejection_preserves_existing_bank_and_binding() {
        use manifold_core::graph::{Connection, GraphDescription, NodeKind, NodeSpec};

        let graph = GraphDescription {
            nodes: vec![
                NodeSpec {
                    id: 1,
                    kind: NodeKind::ControlValue { value: 0.25 },
                },
                NodeSpec {
                    id: 2,
                    kind: NodeKind::ControlValue { value: 0.5 },
                },
                NodeSpec {
                    id: 3,
                    kind: NodeKind::ControlValue { value: 0.75 },
                },
                NodeSpec {
                    id: 4,
                    kind: NodeKind::ControlValue { value: 0.5 },
                },
                NodeSpec {
                    id: 10,
                    kind: NodeKind::Gain { gain: 0.0 },
                },
                NodeSpec {
                    id: 11,
                    kind: NodeKind::Gain { gain: 0.0 },
                },
                NodeSpec {
                    id: 20,
                    kind: NodeKind::Output,
                },
            ],
            connections: vec![
                Connection {
                    from: 10,
                    output_port: 0,
                    to: 11,
                    input_port: 0,
                },
                Connection {
                    from: 11,
                    output_port: 0,
                    to: 20,
                    input_port: 0,
                },
            ],
        };
        let mut processor =
            manifold_native::NativeProcessor::prepare(&graph, 48_000.0, 64).expect("prepare");
        let make_bank = |x_node: f32, y_node: f32, target_node: f32, v0: f32, v1: f32| {
            let meta = [
                2.0, 2.0, 1.0, 0.0, 0.0, 0.0, x_node, 0.0, 0.0, 1.0, y_node, 0.0, 0.0, 1.0,
            ];
            let data = [
                0.0,
                0.5,
                1.0,
                0.5,
                target_node,
                0.0,
                0.0,
                0.0,
                10.0,
                0.0,
                v0,
                v1,
            ];
            manifold_native::MorphBank::from_resource_payload(&meta, &data, processor.plan())
                .expect("valid bank")
        };

        let (bank0, bind0) = make_bank(1.0, 2.0, 10.0, 0.0, 1.0);
        let (bank1, bind1) = make_bank(3.0, 4.0, 11.0, 0.0, 2.0);
        // Conflicting candidate targets slot 0's node 10 while carrying a DIFFERENT axis binding.
        let (conflict_bank, conflict_bind) = make_bank(1.0, 2.0, 10.0, 0.0, 9.0);
        let swap = MorphSwapSlot::new(8);

        swap.stage(PendingMorphInstall::new(0, Some(bank0), bind0));
        assert!(swap.drain_on_audio(&mut processor));
        swap.stage(PendingMorphInstall::new(1, Some(bank1), bind1));
        assert!(swap.drain_on_audio(&mut processor));

        let expected_bind1 = processor.plan().morph_binding_at(1);
        assert_eq!(expected_bind1, bind1);
        assert_ne!(bind1, conflict_bind);

        // Stage conflicting candidate into slot 1; drain_on_audio must reject it and
        // preserve slot 1's existing bank AND MorphAxisBinding untouched.
        swap.stage(PendingMorphInstall::new(
            1,
            Some(conflict_bank),
            conflict_bind,
        ));
        assert!(swap.drain_on_audio(&mut processor));
        assert_eq!(
            processor.plan().morph_binding_at(1),
            expected_bind1,
            "rejected morph install must never overwrite the surviving slot's MorphAxisBinding"
        );
        assert!(processor.morph_bank_at(1).is_some());
        swap.reclaim();
    }
}
