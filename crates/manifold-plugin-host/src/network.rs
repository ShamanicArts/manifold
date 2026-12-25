//! Opt-in off-audio-thread OSC, OSCQuery, and Ableton Link bridge for [`crate::GraphHost`].
//!
//! # Security & Real-Time Invariants
//! - Strictly **OFF by default**: constructing a [`NetworkBridge`] binds zero sockets,
//!   spawns zero threads, and never instantiates `ServiceSession` or `ablink::Link`.
//! - Zero locks, zero allocations, and zero I/O on the audio thread: inbound OSC edits
//!   travel across a bounded lock-free [`ArrayQueue`], Link transport snapshots travel
//!   across a wait-free double-buffered [`LinkTransportMailbox`], and live graph swaps
//!   notify the worker via a single atomic epoch increment.
//! - Clean teardown: disabling the bridge or dropping [`crate::GraphHost`] signals the
//!   worker thread, joins it synchronously, and drops its `ServiceSession` so every UDP,
//!   TCP/HTTP/WebSocket, and Link resource is closed before returning.

use std::collections::{BTreeSet, HashMap};
use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, AtomicU16, AtomicU32, AtomicU64, Ordering, fence};
use std::sync::{Arc, Mutex, mpsc};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crossbeam_queue::ArrayQueue;
use manifold_core::TransportState;
use manifold_core::custom_node::NodeRegistry;
use manifold_native::host_values::ValueBank;
use manifold_native::parameters::{HostSlots, host_parameter_displays};
use manifold_native::project::NativeProject;
use manifold_services::ServiceSession;
use serde_json::{Value, json};

const WORKER_POLL_INTERVAL: Duration = Duration::from_millis(5);
const FEEDBACK_THROTTLE: Duration = Duration::from_millis(20);
const LINK_POLL_INTERVAL: Duration = Duration::from_millis(50);
const MAX_FEEDBACK_TARGET_LEN: usize = 128;
const PARAM_QUEUE_CAPACITY: usize = 256;

/// Opt-in network configuration for a plug-in host instance.
///
/// [`Default`] leaves every network service strictly disabled (`any_enabled() == false`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NetworkConfig {
    pub osc_enabled: bool,
    /// UDP port to bind for inbound/outbound OSC (`0` = OS ephemeral port).
    pub osc_port: u16,
    pub osc_query_enabled: bool,
    /// TCP port to bind for HTTP/WebSocket OSCQuery discovery (`0` = OS ephemeral port).
    pub osc_query_port: u16,
    /// Optional explicit `"IP:port"` UDP destination for throttled OSC parameter feedback.
    pub osc_feedback_target: Option<String>,
    pub link_enabled: bool,
    pub link_tempo_sync: bool,
}

impl NetworkConfig {
    /// Returns `true` if any network service is requested.
    pub const fn any_enabled(&self) -> bool {
        self.osc_enabled || self.osc_query_enabled || self.link_enabled
    }

    /// Decode and validate a `network.configure` IPC payload.
    ///
    /// Missing boolean fields default to `false`; missing ports default to `0`.
    /// Returns `None` if any present field has an invalid type or out-of-range value.
    pub fn from_json(value: &Value) -> Option<Self> {
        let parse_bool = |key: &str| -> Option<bool> {
            match value.get(key) {
                None | Some(Value::Null) => Some(false),
                Some(v) => v.as_bool(),
            }
        };
        let parse_port = |key: &str| -> Option<u16> {
            match value.get(key) {
                None | Some(Value::Null) => Some(0),
                Some(v) => u16::try_from(v.as_u64()?).ok(),
            }
        };
        let osc_feedback_target = match value.get("oscFeedbackTarget") {
            None | Some(Value::Null) => None,
            Some(v) => {
                let s = v.as_str()?;
                let trimmed = s.trim();
                if trimmed.is_empty() {
                    None
                } else if trimmed.len() <= MAX_FEEDBACK_TARGET_LEN {
                    Some(trimmed.to_owned())
                } else {
                    return None;
                }
            }
        };
        Some(Self {
            osc_enabled: parse_bool("oscEnabled")?,
            osc_port: parse_port("oscPort")?,
            osc_query_enabled: parse_bool("oscQueryEnabled")?,
            osc_query_port: parse_port("oscQueryPort")?,
            osc_feedback_target,
            link_enabled: parse_bool("linkEnabled")?,
            link_tempo_sync: parse_bool("linkTempoSync")?,
        })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "oscEnabled": self.osc_enabled,
            "oscPort": self.osc_port,
            "oscQueryEnabled": self.osc_query_enabled,
            "oscQueryPort": self.osc_query_port,
            "oscFeedbackTarget": self.osc_feedback_target,
            "linkEnabled": self.link_enabled,
            "linkTempoSync": self.link_tempo_sync,
        })
    }
}

/// Live status snapshot of the opt-in network bridge.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NetworkStatus {
    pub active: bool,
    pub osc_port: u16,
    pub osc_query_url: Option<String>,
    pub link_peers: usize,
    pub link_tempo: Option<f64>,
    pub param_count: usize,
    pub error: Option<String>,
}

impl NetworkStatus {
    pub fn to_json(&self) -> Value {
        json!({
            "active": self.active,
            "oscPort": self.osc_port,
            "oscQueryUrl": self.osc_query_url,
            "linkPeers": self.link_peers,
            "linkTempo": self.link_tempo,
            "paramCount": self.param_count,
            "error": self.error,
        })
    }
}

/// Lock-free inbound OSC parameter edit queued from the network worker to the audio thread.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NetworkParamEdit {
    pub slot: Option<usize>,
    pub node: u32,
    pub local_id: u32,
    pub physical: f32,
    pub normalized: f32,
}

struct TransportBank {
    valid: AtomicBool,
    playing: AtomicBool,
    tempo_bpm_bits: AtomicU64,
    ppq_position_bits: AtomicU64,
    bar_start_ppq_bits: AtomicU64,
    time_sig_num: AtomicU16,
    time_sig_den: AtomicU16,
}

impl TransportBank {
    const fn new() -> Self {
        Self {
            valid: AtomicBool::new(false),
            playing: AtomicBool::new(false),
            tempo_bpm_bits: AtomicU64::new(120.0_f64.to_bits()),
            ppq_position_bits: AtomicU64::new(0.0_f64.to_bits()),
            bar_start_ppq_bits: AtomicU64::new(0.0_f64.to_bits()),
            time_sig_num: AtomicU16::new(4),
            time_sig_den: AtomicU16::new(4),
        }
    }

    fn write(&self, state: TransportState) {
        self.playing.store(state.playing, Ordering::Relaxed);
        self.tempo_bpm_bits
            .store(state.tempo_bpm.to_bits(), Ordering::Relaxed);
        self.ppq_position_bits
            .store(state.ppq_position.to_bits(), Ordering::Relaxed);
        self.bar_start_ppq_bits
            .store(state.bar_start_ppq.to_bits(), Ordering::Relaxed);
        self.time_sig_num
            .store(state.time_sig_num, Ordering::Relaxed);
        self.time_sig_den
            .store(state.time_sig_den, Ordering::Relaxed);
        self.valid.store(state.valid, Ordering::Relaxed);
    }

    fn read(&self) -> Option<TransportState> {
        if !self.valid.load(Ordering::Relaxed) {
            return None;
        }
        Some(TransportState {
            playing: self.playing.load(Ordering::Relaxed),
            tempo_bpm: f64::from_bits(self.tempo_bpm_bits.load(Ordering::Relaxed)),
            ppq_position: f64::from_bits(self.ppq_position_bits.load(Ordering::Relaxed)),
            bar_start_ppq: f64::from_bits(self.bar_start_ppq_bits.load(Ordering::Relaxed)),
            time_sig_num: self.time_sig_num.load(Ordering::Relaxed),
            time_sig_den: self.time_sig_den.load(Ordering::Relaxed),
            valid: true,
        })
    }
}

/// Wait-free double-buffered mailbox carrying Link's latest [`TransportState`]
/// from the off-audio network worker to the audio thread.
pub struct LinkTransportMailbox {
    seq: AtomicU32,
    banks: [TransportBank; 2],
}

impl LinkTransportMailbox {
    pub const fn new() -> Self {
        Self {
            seq: AtomicU32::new(0),
            banks: [TransportBank::new(), TransportBank::new()],
        }
    }

    /// Single-writer off-audio publication of a Link transport snapshot.
    pub fn publish(&self, state: TransportState) {
        let seq = self.seq.load(Ordering::Relaxed);
        let next_bank = (((seq >> 1) + 1) & 1) as usize;
        self.seq.store(seq.wrapping_add(1), Ordering::Release);
        fence(Ordering::Release);
        self.banks[next_bank].write(state);
        fence(Ordering::Release);
        self.seq.store(seq.wrapping_add(2), Ordering::Release);
    }

    /// Single-writer off-audio clear (marks Link transport unavailable).
    pub fn clear(&self) {
        self.publish(TransportState::inactive());
    }

    /// Wait-free audio-thread read of the latest completed Link transport snapshot.
    /// Returns `None` when Link tempo sync is disabled or inactive.
    pub fn snapshot(&self) -> Option<TransportState> {
        for _ in 0..4 {
            let s1 = self.seq.load(Ordering::Acquire);
            if s1 == 0 {
                return None;
            }
            let bank = &self.banks[((s1 >> 1) & 1) as usize];
            let snap = bank.read();
            fence(Ordering::Acquire);
            let s2 = self.seq.load(Ordering::Acquire);
            if s2.wrapping_sub(s1) <= 1 {
                return snap;
            }
        }
        None
    }
}

impl Default for LinkTransportMailbox {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Clone, Debug)]
struct MappedParameter {
    path: String,
    label: String,
    unit: String,
    slot: Option<usize>,
    node: u32,
    local_id: u32,
    min: f32,
    max: f32,
    discrete: bool,
    initial: f32,
}

impl MappedParameter {
    fn physical_from_normalized(&self, normalized: f32) -> f32 {
        if !normalized.is_finite() {
            return self.initial;
        }
        let norm = f64::from(normalized.clamp(0.0, 1.0));
        let min = f64::from(self.min);
        let max = f64::from(self.max);
        let value = min + norm * (max - min);
        if self.discrete {
            value.round().clamp(min, max) as f32
        } else {
            value.clamp(min, max) as f32
        }
    }

    fn to_normalized(&self, physical: f32) -> f32 {
        let min = f64::from(self.min);
        let max = f64::from(self.max);
        if !physical.is_finite() || (max - min).abs() <= f64::EPSILON {
            return 0.0;
        }
        ((f64::from(physical) - min) / (max - min)).clamp(0.0, 1.0) as f32
    }

    /// Interpret an inbound OSC numeric argument as either physical (when inside
    /// `[min, max]`) or normalized `0..=1` (when `[0, 1]` falls outside `[min, max]`,
    /// e.g. `/filterCutoff 0.5` on a `20..20000` Hz cutoff). Out-of-range values
    /// clamp cleanly to `[min, max]`.
    fn parse_osc_value(&self, raw: f64) -> Option<(f32, f32)> {
        if !raw.is_finite() {
            return None;
        }
        let min = f64::from(self.min);
        let max = f64::from(self.max);
        if max <= min {
            return None;
        }
        let physical_f64 = if (min..=max).contains(&raw) {
            raw
        } else if (0.0..=1.0).contains(&raw) {
            min + raw * (max - min)
        } else {
            raw.clamp(min, max)
        };
        let snapped = if self.discrete {
            physical_f64.round().clamp(min, max)
        } else {
            physical_f64.clamp(min, max)
        };
        let physical = snapped as f32;
        let normalized = self.to_normalized(physical);
        Some((physical, normalized))
    }
}

pub(crate) struct ParamCatalog {
    params: Vec<MappedParameter>,
    by_path: HashMap<String, usize>,
    values: Arc<ValueBank>,
}

impl ParamCatalog {
    pub(crate) fn build(
        bytes: &[u8],
        descriptors: &HostSlots,
        values: Arc<ValueBank>,
        registry: &Arc<NodeRegistry>,
    ) -> Self {
        let Ok(project) = NativeProject::parse_with_registry(bytes, registry) else {
            return Self {
                params: Vec::new(),
                by_path: HashMap::new(),
                values,
            };
        };
        let document = serde_json::from_slice::<Value>(bytes).ok();
        let displays = host_parameter_displays(&project, descriptors);
        let endpoints = project.parameter_endpoints();
        let mut params = Vec::new();
        let mut used_paths = BTreeSet::<String>::new();
        let mut mapped_targets = BTreeSet::<(u32, u32)>::new();

        for (&slot, maybe_param) in descriptors {
            let Some(param) = maybe_param else {
                continue;
            };
            let node = param.node as u32;
            let local_id = param.local_id;
            let endpoint = endpoints
                .iter()
                .find(|ep| ep.node == node && ep.id == local_id);
            let reserved_path = document
                .as_ref()
                .and_then(|doc| doc["hostAssignments"].as_array())
                .and_then(|arr| {
                    arr.iter()
                        .find(|entry| entry["slot"].as_u64() == Some(slot as u64))
                })
                .and_then(|entry| entry["path"].as_str());
            let mut path = endpoint
                .map(|ep| ep.path.clone())
                .or_else(|| {
                    reserved_path.map(|p| {
                        if p.starts_with('/') {
                            p.to_owned()
                        } else {
                            format!("/{p}")
                        }
                    })
                })
                .unwrap_or_else(|| format!("/node/{node}/param/{local_id}"));
            if !path.starts_with('/') {
                path.insert(0, '/');
            }
            if !used_paths.insert(path.clone()) {
                continue;
            }
            mapped_targets.insert((node, local_id));
            let display = displays.get(&slot);
            let label = display
                .map(|d| d.name.clone())
                .filter(|name| !name.is_empty())
                .unwrap_or_else(|| {
                    path.rsplit('/')
                        .next()
                        .unwrap_or(&path)
                        .replace(['-', '_'], " ")
                });
            let unit = display.map(|d| d.unit.clone()).unwrap_or_default();
            params.push(MappedParameter {
                path,
                label,
                unit,
                slot: Some(slot),
                node,
                local_id,
                min: param.min,
                max: param.max,
                discrete: param.discrete,
                initial: param.initial,
            });
        }

        // Also expose any declared project endpoints not bound to a host slot.
        let host_params = project.host_parameters();
        for endpoint in endpoints {
            if mapped_targets.contains(&(endpoint.node, endpoint.id))
                || !used_paths.insert(endpoint.path.clone())
            {
                continue;
            }
            let host_param = host_params
                .iter()
                .find(|p| p.node == u64::from(endpoint.node) && p.local_id == endpoint.id);
            let view_item = document
                .as_ref()
                .and_then(|doc| doc["liveAuthoring"]["view"].as_array())
                .and_then(|view| view.iter().find(|item| item["path"] == endpoint.path));
            let label = view_item
                .and_then(|v| v["label"].as_str())
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .unwrap_or_else(|| {
                    endpoint
                        .path
                        .rsplit('/')
                        .next()
                        .unwrap_or(&endpoint.path)
                        .replace(['-', '_'], " ")
                });
            let unit = view_item
                .and_then(|v| v["unit"].as_str())
                .unwrap_or("")
                .to_owned();
            params.push(MappedParameter {
                path: endpoint.path.clone(),
                label,
                unit,
                slot: None,
                node: endpoint.node,
                local_id: endpoint.id,
                min: endpoint.min as f32,
                max: endpoint.max as f32,
                discrete: host_param.is_some_and(|p| p.discrete),
                initial: host_param
                    .map(|p| p.initial)
                    .unwrap_or(endpoint.default as f32),
            });
        }

        let by_path = params
            .iter()
            .enumerate()
            .map(|(index, param)| (param.path.clone(), index))
            .collect();
        Self {
            params,
            by_path,
            values,
        }
    }

    fn current_physical(&self, index: usize, fallback_values: &[f32]) -> f32 {
        let param = &self.params[index];
        if let Some(slot) = param.slot {
            param.physical_from_normalized(self.values.read_slot(slot))
        } else {
            fallback_values.get(index).copied().unwrap_or(param.initial)
        }
    }

    fn endpoints_json(&self, values: &[f32]) -> Value {
        let entries: Vec<Value> = self
            .params
            .iter()
            .enumerate()
            .map(|(index, param)| {
                let value = values.get(index).copied().unwrap_or(param.initial);
                json!({
                    "path": param.path,
                    "name": param.label,
                    "label": param.label,
                    "unit": param.unit,
                    "min": f64::from(param.min),
                    "max": f64::from(param.max),
                    "value": f64::from(value),
                })
            })
            .collect();
        Value::Array(entries)
    }
}

enum WorkerCommand {
    SyncCatalog(Arc<ParamCatalog>),
    Stop,
}

struct ActiveWorker {
    sender: mpsc::Sender<WorkerCommand>,
    handle: Option<JoinHandle<()>>,
}

impl ActiveWorker {
    fn stop(&mut self) {
        let _ = self.sender.send(WorkerCommand::Stop);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for ActiveWorker {
    fn drop(&mut self) {
        self.stop();
    }
}

struct NetworkShared {
    pending_params: ArrayQueue<NetworkParamEdit>,
    applied_host_edits: ArrayQueue<(usize, f32)>,
    audio_active: AtomicBool,
    graph_swap_epoch: AtomicU64,
    staged_catalog: Mutex<Option<Arc<ParamCatalog>>>,
    active_catalog: Mutex<Arc<ParamCatalog>>,
    status: Mutex<NetworkStatus>,
    link_transport: LinkTransportMailbox,
}

/// Host-owned opt-in network bridge. Strictly inactive until [`Self::configure`]
/// is called with at least one service enabled.
pub struct NetworkBridge {
    product_name: &'static str,
    shared: Arc<NetworkShared>,
    worker: Mutex<Option<ActiveWorker>>,
}

impl NetworkBridge {
    pub(crate) fn new(product_name: &'static str, initial_catalog: ParamCatalog) -> Self {
        Self {
            product_name,
            shared: Arc::new(NetworkShared {
                pending_params: ArrayQueue::new(PARAM_QUEUE_CAPACITY),
                applied_host_edits: ArrayQueue::new(PARAM_QUEUE_CAPACITY),
                audio_active: AtomicBool::new(false),
                graph_swap_epoch: AtomicU64::new(0),
                staged_catalog: Mutex::new(None),
                active_catalog: Mutex::new(Arc::new(initial_catalog)),
                status: Mutex::new(NetworkStatus::default()),
                link_transport: LinkTransportMailbox::new(),
            }),
            worker: Mutex::new(None),
        }
    }

    /// Reconfigure or disable the network bridge.
    ///
    /// Always tears down any existing worker/sockets before applying the new config.
    /// When `!config.any_enabled()`, leaves zero sockets bound and zero worker threads running.
    pub(crate) fn configure(&self, config: NetworkConfig, catalog: ParamCatalog) -> NetworkStatus {
        let catalog = Arc::new(catalog);
        if let Ok(mut active) = self.shared.active_catalog.lock() {
            *active = Arc::clone(&catalog);
        }
        if let Ok(mut staged) = self.shared.staged_catalog.lock() {
            *staged = None;
        }

        let Ok(mut slot) = self.worker.lock() else {
            return NetworkStatus {
                error: Some("Network bridge lock unavailable".into()),
                ..NetworkStatus::default()
            };
        };

        // Tear down any previous active session cleanly before rebinding.
        if let Some(mut existing) = slot.take() {
            existing.stop();
        }
        self.shared.link_transport.clear();

        if !config.any_enabled() {
            let status = NetworkStatus::default();
            if let Ok(mut st) = self.shared.status.lock() {
                *st = status.clone();
            }
            return status;
        }

        // Validate optional feedback target before binding any sockets.
        let feedback_target = match &config.osc_feedback_target {
            Some(raw) => match raw.parse::<SocketAddr>() {
                Ok(addr) => Some(addr.to_string()),
                Err(_) => {
                    let status = NetworkStatus {
                        error: Some(format!("Invalid OSC feedback target: {raw}")),
                        ..NetworkStatus::default()
                    };
                    if let Ok(mut st) = self.shared.status.lock() {
                        *st = status.clone();
                    }
                    return status;
                }
            },
            None => None,
        };

        let (cmd_tx, cmd_rx) = mpsc::channel::<WorkerCommand>();
        let (ready_tx, ready_rx) = mpsc::sync_channel::<Result<NetworkStatus, String>>(1);
        let shared = Arc::clone(&self.shared);
        let product_name = self.product_name;
        let initial_epoch = shared.graph_swap_epoch.load(Ordering::Acquire);

        let handle = match std::thread::Builder::new()
            .name("manifold-network".into())
            .spawn(move || {
                run_worker(
                    config,
                    feedback_target,
                    product_name,
                    catalog,
                    initial_epoch,
                    shared,
                    cmd_rx,
                    ready_tx,
                );
            }) {
            Ok(handle) => handle,
            Err(err) => {
                let status = NetworkStatus {
                    error: Some(format!("Failed to start network worker: {err}")),
                    ..NetworkStatus::default()
                };
                if let Ok(mut st) = self.shared.status.lock() {
                    *st = status.clone();
                }
                return status;
            }
        };

        match ready_rx.recv_timeout(Duration::from_secs(5)) {
            Ok(Ok(status)) => {
                if let Ok(mut st) = self.shared.status.lock() {
                    *st = status.clone();
                }
                *slot = Some(ActiveWorker {
                    sender: cmd_tx,
                    handle: Some(handle),
                });
                status
            }
            Ok(Err(err)) => {
                let _ = handle.join();
                let status = NetworkStatus {
                    error: Some(err),
                    ..NetworkStatus::default()
                };
                if let Ok(mut st) = self.shared.status.lock() {
                    *st = status.clone();
                }
                status
            }
            Err(_) => {
                let _ = cmd_tx.send(WorkerCommand::Stop);
                let _ = handle.join();
                let status = NetworkStatus {
                    error: Some("Network worker startup timed out".into()),
                    ..NetworkStatus::default()
                };
                if let Ok(mut st) = self.shared.status.lock() {
                    *st = status.clone();
                }
                status
            }
        }
    }

    pub fn status(&self) -> NetworkStatus {
        self.shared
            .status
            .lock()
            .map(|st| st.clone())
            .unwrap_or_default()
    }

    pub fn status_json(&self) -> Value {
        self.status().to_json()
    }

    /// Stage a freshly prepared runtime's parameter catalog off the audio thread.
    /// Promoted automatically when the audio thread calls [`Self::mark_graph_swapped`].
    pub(crate) fn stage_catalog(&self, catalog: ParamCatalog) {
        if let Ok(mut staged) = self.shared.staged_catalog.lock() {
            *staged = Some(Arc::new(catalog));
        }
    }

    /// Immediately synchronize the active parameter catalog from the control thread
    /// (e.g. after an inactive project restore or manual parameter refresh).
    pub(crate) fn sync_catalog(&self, catalog: ParamCatalog) {
        let catalog = Arc::new(catalog);
        if let Ok(mut active) = self.shared.active_catalog.lock() {
            *active = Arc::clone(&catalog);
        }
        if let Ok(guard) = self.worker.lock()
            && let Some(worker) = guard.as_ref()
        {
            let _ = worker.sender.send(WorkerCommand::SyncCatalog(catalog));
        }
    }

    /// Wait-free audio-thread notification that a live graph swap was published.
    #[inline]
    pub fn mark_graph_swapped(&self) {
        self.shared.graph_swap_epoch.fetch_add(1, Ordering::Release);
    }

    /// Track whether an active audio thread owns `ValueBank` writes.
    #[inline]
    pub fn set_audio_active(&self, active: bool) {
        self.shared.audio_active.store(active, Ordering::Release);
    }

    /// Wait-free audio-thread pop of one pending inbound OSC parameter edit.
    #[inline]
    pub fn pop_param_edit(&self) -> Option<NetworkParamEdit> {
        self.shared.pending_params.pop()
    }

    /// Wait-free audio-thread record of a host slot edit applied from OSC so
    /// format adapters can optionally mirror it to DAW automation.
    #[inline]
    pub fn record_applied_host_edit(&self, slot: usize, normalized: f32) {
        push_overwrite(&self.shared.applied_host_edits, (slot, normalized));
    }

    /// Wait-free pop of one applied `(slot, normalized)` host edit triggered by OSC.
    #[inline]
    pub fn pop_applied_host_edit(&self) -> Option<(usize, f32)> {
        self.shared.applied_host_edits.pop()
    }

    /// Wait-free audio-thread read of Link's latest [`TransportState`].
    /// Returns `None` unless `link_enabled && link_tempo_sync` is active.
    #[inline]
    pub fn link_transport_state(&self) -> Option<TransportState> {
        self.shared.link_transport.snapshot()
    }
}

impl Drop for NetworkBridge {
    fn drop(&mut self) {
        if let Ok(mut slot) = self.worker.lock()
            && let Some(mut worker) = slot.take()
        {
            worker.stop();
        }
        self.shared.link_transport.clear();
    }
}

fn push_overwrite<T>(queue: &ArrayQueue<T>, item: T) {
    if let Err(item) = queue.push(item) {
        let _ = queue.pop();
        let _ = queue.push(item);
    }
}

fn parse_bound_port(address: &str) -> Option<u16> {
    address.parse::<SocketAddr>().ok().map(|addr| addr.port())
}

fn first_numeric_osc_arg(args: &Value) -> Option<f64> {
    let first = args.as_array()?.first()?;
    if let Some(v) = first.as_f64() {
        Some(v)
    } else {
        first.as_bool().map(|b| if b { 1.0 } else { 0.0 })
    }
}

fn link_snapshot_to_transport(state: &Value) -> Option<TransportState> {
    if !state["enabled"].as_bool().unwrap_or(false) {
        return None;
    }
    let tempo_bpm = state["tempo"]
        .as_f64()
        .filter(|v| v.is_finite() && *v > 0.0)?;
    let beat = state["beat"]
        .as_f64()
        .filter(|v| v.is_finite())
        .unwrap_or(0.0);
    let phase = state["phase"]
        .as_f64()
        .filter(|v| v.is_finite())
        .unwrap_or(0.0);
    let quantum = state["quantum"]
        .as_f64()
        .filter(|v| v.is_finite() && *v >= 1.0)
        .unwrap_or(4.0);
    let playing = state["playing"].as_bool().unwrap_or(false);
    Some(TransportState {
        playing,
        tempo_bpm,
        ppq_position: beat,
        bar_start_ppq: beat - phase,
        time_sig_num: quantum.round().clamp(1.0, 64.0) as u16,
        time_sig_den: 4,
        valid: true,
    })
}

#[allow(clippy::too_many_arguments)] // Worker thread owns its session startup and loop state cleanly in one function.
fn run_worker(
    config: NetworkConfig,
    feedback_target: Option<String>,
    product_name: &'static str,
    mut catalog: Arc<ParamCatalog>,
    mut seen_epoch: u64,
    shared: Arc<NetworkShared>,
    cmd_rx: mpsc::Receiver<WorkerCommand>,
    ready_tx: mpsc::SyncSender<Result<NetworkStatus, String>>,
) {
    let mut session = ServiceSession::new();
    let mut osc_socket_id: Option<u64> = None;
    let mut osc_port: u16 = 0;
    let mut osc_query_url: Option<String> = None;
    let mut link_peers: usize = 0;
    let mut link_tempo: Option<f64> = None;

    let mut fallback_values: Vec<f32> = catalog.params.iter().map(|p| p.initial).collect();
    let current_values: Vec<f32> = (0..catalog.params.len())
        .map(|i| catalog.current_physical(i, &fallback_values))
        .collect();

    // 1. Optional inbound/outbound OSC UDP socket.
    if config.osc_enabled {
        let bind_addr = format!("127.0.0.1:{}", config.osc_port);
        match session.request(&json!({
            "operation": "osc.bind",
            "address": bind_addr,
        })) {
            Ok(bound) => {
                osc_socket_id = bound["id"].as_u64();
                osc_port = bound["address"]
                    .as_str()
                    .and_then(parse_bound_port)
                    .unwrap_or(config.osc_port);
            }
            Err(err) => {
                let _ = ready_tx.send(Err(format!("OSC bind failed on {bind_addr}: {err}")));
                return;
            }
        }
    }

    // 2. Publish initial auto-mapped parameter endpoints before starting OSCQuery.
    if config.osc_query_enabled {
        let endpoints = catalog.endpoints_json(&current_values);
        if let Err(err) = session.request(&json!({
            "operation": "endpoints.publish",
            "endpoints": endpoints,
        })) {
            let _ = ready_tx.send(Err(format!("OSCQuery endpoint publish failed: {err}")));
            return;
        }
        let query_addr = format!("127.0.0.1:{}", config.osc_query_port);
        match session.request(&json!({
            "operation": "oscQuery.start",
            "address": query_addr,
            "oscPort": osc_port,
            "name": product_name,
        })) {
            Ok(started) => {
                if let Some(addr) = started["address"].as_str() {
                    osc_query_url = Some(format!("http://{addr}"));
                }
            }
            Err(err) => {
                let _ = ready_tx.send(Err(format!("OSCQuery start failed on {query_addr}: {err}")));
                return;
            }
        }
    }

    // 3. Optional MIT Ableton Link service.
    if config.link_enabled {
        match session.request(&json!({
            "operation": "link.configure",
            "enabled": true,
            "tempoSync": config.link_tempo_sync,
        })) {
            Ok(snap) => {
                link_peers = snap["peers"].as_u64().unwrap_or(0) as usize;
                link_tempo = snap["tempo"].as_f64();
                if config.link_tempo_sync
                    && let Some(transport) = link_snapshot_to_transport(&snap)
                {
                    shared.link_transport.publish(transport);
                }
            }
            Err(err) => {
                let _ = ready_tx.send(Err(format!("Link startup failed: {err}")));
                return;
            }
        }
    }

    let initial_status = NetworkStatus {
        active: true,
        osc_port,
        osc_query_url: osc_query_url.clone(),
        link_peers,
        link_tempo,
        param_count: catalog.params.len(),
        error: None,
    };
    let _ = ready_tx.send(Ok(initial_status));

    let mut last_published_values = current_values.clone();
    let mut last_feedback_values = current_values;
    let mut last_feedback_at = Instant::now();
    let mut last_link_poll = Instant::now();

    loop {
        match cmd_rx.recv_timeout(WORKER_POLL_INTERVAL) {
            Ok(WorkerCommand::Stop) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Ok(WorkerCommand::SyncCatalog(next_catalog)) => {
                adopt_catalog(
                    &mut session,
                    &config,
                    &shared,
                    next_catalog,
                    &mut catalog,
                    &mut fallback_values,
                    &mut last_published_values,
                    &mut last_feedback_values,
                );
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }

        // Drain any additional queued control messages before polling sockets.
        let mut should_stop = false;
        while let Ok(cmd) = cmd_rx.try_recv() {
            match cmd {
                WorkerCommand::Stop => {
                    should_stop = true;
                    break;
                }
                WorkerCommand::SyncCatalog(next_catalog) => {
                    adopt_catalog(
                        &mut session,
                        &config,
                        &shared,
                        next_catalog,
                        &mut catalog,
                        &mut fallback_values,
                        &mut last_published_values,
                        &mut last_feedback_values,
                    );
                }
            }
        }
        if should_stop {
            break;
        }

        // Auto-sync parameter map whenever the audio thread completes a live graph swap.
        let epoch = shared.graph_swap_epoch.load(Ordering::Acquire);
        if epoch != seen_epoch {
            seen_epoch = epoch;
            let next_catalog = shared
                .staged_catalog
                .lock()
                .ok()
                .and_then(|mut staged| staged.take())
                .or_else(|| {
                    shared
                        .active_catalog
                        .lock()
                        .ok()
                        .map(|active| Arc::clone(&active))
                });
            if let Some(next_catalog) = next_catalog {
                if let Ok(mut active) = shared.active_catalog.lock() {
                    *active = Arc::clone(&next_catalog);
                }
                adopt_catalog(
                    &mut session,
                    &config,
                    &shared,
                    next_catalog,
                    &mut catalog,
                    &mut fallback_values,
                    &mut last_published_values,
                    &mut last_feedback_values,
                );
            }
        }

        // Poll inbound UDP OSC messages and Link updates.
        let mut inbound_dirty = false;
        if let Ok(batch) = session.request(&json!({"operation": "events.poll"}))
            && let Some(events) = batch["events"].as_array()
        {
            for event in events {
                match event["type"].as_str() {
                    Some("osc") => {
                        if let Some(path) = event["path"].as_str()
                            && let Some(&index) = catalog.by_path.get(path)
                            && let Some(raw) = first_numeric_osc_arg(&event["args"])
                            && let Some((physical, normalized)) =
                                catalog.params[index].parse_osc_value(raw)
                        {
                            let param = &catalog.params[index];
                            push_overwrite(
                                &shared.pending_params,
                                NetworkParamEdit {
                                    slot: param.slot,
                                    node: param.node,
                                    local_id: param.local_id,
                                    physical,
                                    normalized,
                                },
                            );
                            if let Some(slot) = param.slot {
                                if !shared.audio_active.load(Ordering::Acquire) {
                                    catalog.values.write_slot(slot, normalized);
                                    push_overwrite(&shared.applied_host_edits, (slot, normalized));
                                }
                            } else if index < fallback_values.len() {
                                fallback_values[index] = physical;
                            }
                            if index < last_feedback_values.len() {
                                // Avoid echoing the exact inbound value back to the sender.
                                last_feedback_values[index] = physical;
                            }
                            inbound_dirty = true;
                        }
                    }
                    Some("link") => {
                        let state = &event["state"];
                        update_link_state(
                            state,
                            config.link_tempo_sync,
                            &shared,
                            &mut link_peers,
                            &mut link_tempo,
                        );
                    }
                    _ => {}
                }
            }
        }

        // Refresh Link transport & peer count on a 50 ms cadence while enabled.
        if config.link_enabled && last_link_poll.elapsed() >= LINK_POLL_INTERVAL {
            last_link_poll = Instant::now();
            if let Ok(snap) = session.request(&json!({"operation": "link.inspect"})) {
                update_link_state(
                    &snap,
                    config.link_tempo_sync,
                    &shared,
                    &mut link_peers,
                    &mut link_tempo,
                );
            }
        }

        // Sync live parameter values to OSCQuery and throttled outbound OSC feedback.
        let throttle_elapsed = last_feedback_at.elapsed() >= FEEDBACK_THROTTLE;
        if (config.osc_query_enabled && (inbound_dirty || throttle_elapsed))
            || (osc_socket_id.is_some() && feedback_target.is_some() && throttle_elapsed)
        {
            let mut query_changed = false;
            let mut feedback_batch = Vec::new();
            let mut latest_values = Vec::with_capacity(catalog.params.len());

            for index in 0..catalog.params.len() {
                let phys = catalog.current_physical(index, &fallback_values);
                latest_values.push(phys);
                if (phys - last_published_values[index]).abs() > 1e-6 {
                    query_changed = true;
                }
                if throttle_elapsed && (phys - last_feedback_values[index]).abs() > 1e-6 {
                    feedback_batch.push((index, phys));
                }
            }

            if config.osc_query_enabled && (query_changed || inbound_dirty) {
                let endpoints = catalog.endpoints_json(&latest_values);
                let _ = session.request(&json!({
                    "operation": "endpoints.publish",
                    "endpoints": endpoints,
                }));
                last_published_values = latest_values;
            }

            if throttle_elapsed {
                if let (Some(sock_id), Some(target)) = (osc_socket_id, feedback_target.as_deref()) {
                    for (index, phys) in feedback_batch {
                        let _ = session.request(&json!({
                            "operation": "osc.send",
                            "id": sock_id,
                            "address": target,
                            "path": catalog.params[index].path,
                            "args": [f64::from(phys)],
                        }));
                        last_feedback_values[index] = phys;
                    }
                }
                last_feedback_at = Instant::now();
            }
        }
    }

    // Explicit teardown: dropping `session` closes all UDP sockets, stops OSCQuery,
    // joins its HTTP/WS threads, and disables/drops Link.
    drop(session);
    shared.link_transport.clear();
}

#[allow(clippy::too_many_arguments)]
fn adopt_catalog(
    session: &mut ServiceSession,
    config: &NetworkConfig,
    shared: &NetworkShared,
    next_catalog: Arc<ParamCatalog>,
    catalog: &mut Arc<ParamCatalog>,
    fallback_values: &mut Vec<f32>,
    last_published_values: &mut Vec<f32>,
    last_feedback_values: &mut Vec<f32>,
) {
    *catalog = next_catalog;
    *fallback_values = catalog.params.iter().map(|p| p.initial).collect();
    let current: Vec<f32> = (0..catalog.params.len())
        .map(|i| catalog.current_physical(i, fallback_values))
        .collect();
    if config.osc_query_enabled {
        let endpoints = catalog.endpoints_json(&current);
        let _ = session.request(&json!({
            "operation": "endpoints.publish",
            "endpoints": endpoints,
        }));
    }
    *last_published_values = current.clone();
    *last_feedback_values = current;
    if let Ok(mut status) = shared.status.lock() {
        status.param_count = catalog.params.len();
    }
}

fn update_link_state(
    state: &Value,
    tempo_sync: bool,
    shared: &NetworkShared,
    link_peers: &mut usize,
    link_tempo: &mut Option<f64>,
) {
    let peers = state["peers"].as_u64().unwrap_or(0) as usize;
    let tempo = state["tempo"].as_f64().filter(|v| v.is_finite());
    if peers != *link_peers || tempo != *link_tempo {
        *link_peers = peers;
        *link_tempo = tempo;
        if let Ok(mut status) = shared.status.lock() {
            status.link_peers = peers;
            status.link_tempo = tempo;
        }
    }
    if tempo_sync {
        if let Some(transport) = link_snapshot_to_transport(state) {
            shared.link_transport.publish(transport);
        }
    } else {
        shared.link_transport.clear();
    }
}
