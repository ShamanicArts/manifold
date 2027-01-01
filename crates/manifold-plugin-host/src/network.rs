//! Opt-in off-audio-thread OSC, OSCQuery, Ableton Link, and Remote Touch Surface
//! bridge for [`crate::GraphHost`].
//!
//! # Security & Real-Time Invariants
//! - Strictly **OFF by default**: constructing a [`NetworkBridge`] binds zero sockets,
//!   spawns zero threads, and never instantiates `ServiceSession`, `ablink::Link`, or
//!   `RemoteUiServer`.
//! - Zero locks, zero allocations, and zero I/O on the audio thread: inbound OSC and
//!   WebSocket parameter/gesture edits travel across a bounded lock-free [`ArrayQueue`],
//!   Link transport snapshots travel across a wait-free double-buffered
//!   [`LinkTransportMailbox`], output meters travel across relaxed atomics + the
//!   seqlocked [`NodeMetersMailbox`], and live graph swaps notify the worker via a single
//!   atomic epoch increment.
//! - Clean teardown: disabling the bridge or dropping [`crate::GraphHost`] signals the
//!   worker thread, joins it synchronously, and drops its `ServiceSession` and
//!   `RemoteUiServer` so every UDP, TCP/HTTP/WebSocket, and Link resource is closed
//!   before returning.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::atomic::{
    AtomicBool, AtomicU8, AtomicU16, AtomicU32, AtomicU64, AtomicUsize, Ordering, fence,
};
use std::sync::{Arc, Mutex, mpsc};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crossbeam_queue::ArrayQueue;
use manifold_core::TransportState;
use manifold_core::custom_node::{NodeRegistry, QualityMode, QualityTier};
use manifold_native::host_values::ValueBank;
use manifold_native::parameters::{HOST_SLOT_BASE, HostSlots, host_parameter_displays};
use manifold_native::project::NativeProject;
use manifold_services::remote_ui::{
    RemoteUiCommand, RemoteUiMeters, RemoteUiOptions, RemoteUiParam, RemoteUiServer,
    RemoteUiSnapshot, format_advertise_host,
};
use manifold_services::{
    McpHttpServer, McpServerOptions, ServiceSession, SessionInstanceRecord, SessionRegistryGuard,
    generate_session_instance_id, has_explicit_session_registry_env,
};
use serde_json::{Value, json};

use crate::mcp_backend::HostMcpBackend;
use crate::{CpuTelemetry, GuiMidiEvent, LiveNodeCommand, NodeMetersMailbox};

const WORKER_POLL_INTERVAL: Duration = Duration::from_millis(5);
const FEEDBACK_THROTTLE: Duration = Duration::from_millis(20);
const INBOUND_SETTLE_WINDOW: Duration = Duration::from_millis(80);
const METERS_THROTTLE: Duration = Duration::from_millis(50);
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
    /// Opt-in HTTP + WebSocket Remote Touch Surface server (strictly OFF by default).
    pub remote_ui_enabled: bool,
    /// TCP port for the Remote Touch Surface HTTP server (`0` = OS ephemeral port).
    pub remote_ui_port: u16,
    /// Optional bind IP address for the Remote Touch Surface (defaults to `"127.0.0.1"`;
    /// accepts `"0.0.0.0"` for LAN/Tailscale phones/tablets).
    pub remote_bind_addr: Option<String>,
    /// Opt-in per-plugin Streamable HTTP MCP server (`POST /mcp`, strictly OFF by default).
    pub mcp_enabled: bool,
    /// TCP port for the per-plugin MCP HTTP server (`0` = OS ephemeral port).
    pub mcp_port: u16,
    /// Optional bind IP address for the MCP server (defaults to `"127.0.0.1"`).
    pub mcp_bind_addr: Option<String>,
    /// Optional human-readable track/instance label surfaced in the Session Registry and Hub.
    pub label: Option<String>,
    /// When `true` and `remote_ui_port == 0`, bind an OS ephemeral loopback port immediately
    /// instead of preferring sticky `:4780` (ideal when running behind `manifold hub`).
    pub ephemeral_ports: bool,
}

impl NetworkConfig {
    /// Returns `true` if any network service is requested.
    pub const fn any_enabled(&self) -> bool {
        self.osc_enabled
            || self.osc_query_enabled
            || self.link_enabled
            || self.remote_ui_enabled
            || self.mcp_enabled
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
        let parse_opt_addr = |key: &str| -> Option<Option<String>> {
            match value.get(key) {
                None | Some(Value::Null) => Some(None),
                Some(v) => {
                    let s = v.as_str()?;
                    let trimmed = s.trim();
                    if trimmed.is_empty() {
                        Some(None)
                    } else if trimmed.len() <= MAX_FEEDBACK_TARGET_LEN {
                        Some(Some(trimmed.to_owned()))
                    } else {
                        None
                    }
                }
            }
        };
        Some(Self {
            osc_enabled: parse_bool("oscEnabled")?,
            osc_port: parse_port("oscPort")?,
            osc_query_enabled: parse_bool("oscQueryEnabled")?,
            osc_query_port: parse_port("oscQueryPort")?,
            osc_feedback_target: parse_opt_addr("oscFeedbackTarget")?,
            link_enabled: parse_bool("linkEnabled")?,
            link_tempo_sync: parse_bool("linkTempoSync")?,
            remote_ui_enabled: parse_bool("remoteUiEnabled")?,
            remote_ui_port: parse_port("remoteUiPort")?,
            remote_bind_addr: parse_opt_addr("remoteBindAddr")?,
            mcp_enabled: parse_bool("mcpEnabled")?,
            mcp_port: parse_port("mcpPort")?,
            mcp_bind_addr: parse_opt_addr("mcpBindAddr")?,
            label: parse_opt_addr("label")?,
            ephemeral_ports: parse_bool("ephemeralPorts")?,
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
            "remoteUiEnabled": self.remote_ui_enabled,
            "remoteUiPort": self.remote_ui_port,
            "remoteBindAddr": self.remote_bind_addr,
            "mcpEnabled": self.mcp_enabled,
            "mcpPort": self.mcp_port,
            "mcpBindAddr": self.mcp_bind_addr,
            "label": self.label,
            "ephemeralPorts": self.ephemeral_ports,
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
    pub remote_ui_enabled: bool,
    pub remote_ui_url: Option<String>,
    pub remote_ws_url: Option<String>,
    pub reachable_urls: Vec<String>,
    pub has_full_ui: bool,
    pub remote_clients: usize,
    pub mcp_enabled: bool,
    pub mcp_url: Option<String>,
    pub mcp_token: Option<String>,
    pub mcp_instance_id: Option<String>,
    pub session_instance_id: Option<String>,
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
            "remoteUiEnabled": self.remote_ui_enabled,
            "remoteUiUrl": self.remote_ui_url,
            "remoteWsUrl": self.remote_ws_url,
            "reachableUrls": self.reachable_urls,
            "hasFullUi": self.has_full_ui,
            "remoteClients": self.remote_clients,
            "mcpEnabled": self.mcp_enabled,
            "mcpUrl": self.mcp_url,
            "mcpToken": self.mcp_token,
            "mcpInstanceId": self.mcp_instance_id,
            "sessionInstanceId": self.session_instance_id,
            "error": self.error,
        })
    }

    /// Decode a serialized [`NetworkStatus`] JSON payload (used across VST3 controller/processor IPC).
    pub fn from_json(value: &Value) -> Option<Self> {
        let reachable_urls = value
            .get("reachableUrls")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|v| v.as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default();
        Some(Self {
            active: value["active"].as_bool()?,
            osc_port: u16::try_from(value["oscPort"].as_u64()?).ok()?,
            osc_query_url: value["oscQueryUrl"].as_str().map(str::to_owned),
            link_peers: value["linkPeers"].as_u64()? as usize,
            link_tempo: value["linkTempo"].as_f64(),
            param_count: value["paramCount"].as_u64()? as usize,
            remote_ui_enabled: value
                .get("remoteUiEnabled")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            remote_ui_url: value
                .get("remoteUiUrl")
                .and_then(Value::as_str)
                .map(str::to_owned),
            remote_ws_url: value
                .get("remoteWsUrl")
                .and_then(Value::as_str)
                .map(str::to_owned),
            reachable_urls,
            has_full_ui: value
                .get("hasFullUi")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            remote_clients: value
                .get("remoteClients")
                .and_then(Value::as_u64)
                .unwrap_or(0) as usize,
            mcp_enabled: value
                .get("mcpEnabled")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            mcp_url: value
                .get("mcpUrl")
                .and_then(Value::as_str)
                .map(str::to_owned),
            mcp_token: value
                .get("mcpToken")
                .and_then(Value::as_str)
                .map(str::to_owned),
            mcp_instance_id: value
                .get("mcpInstanceId")
                .and_then(Value::as_str)
                .map(str::to_owned),
            session_instance_id: value
                .get("sessionInstanceId")
                .and_then(Value::as_str)
                .map(str::to_owned),
            error: value["error"].as_str().map(str::to_owned),
        })
    }
}

/// Lock-free inbound OSC or Remote Touch Surface parameter edit queued from the
/// network worker to the audio thread.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NetworkParamEdit {
    pub slot: Option<usize>,
    pub node: u32,
    pub local_id: u32,
    pub physical: f32,
    pub normalized: f32,
}

/// Lock-free ordered host automation event produced by OSC or Remote Touch Surface edits
/// so CLAP/VST3 adapters can emit split `begin` / `value` / `end` DAW gestures.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum NetworkHostEvent {
    GestureBegin { slot: usize },
    Parameter { slot: usize, normalized: f32 },
    GestureEnd { slot: usize },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum NetworkInbound {
    Gesture { slot: usize, begin: bool },
    Param(NetworkParamEdit),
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
pub(crate) struct MappedParameter {
    pub(crate) path: String,
    pub(crate) label: String,
    pub(crate) unit: String,
    pub(crate) group: String,
    pub(crate) slot: Option<usize>,
    pub(crate) node: u32,
    pub(crate) local_id: u32,
    pub(crate) min: f32,
    pub(crate) max: f32,
    pub(crate) discrete: bool,
    pub(crate) initial: f32,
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

    /// Interpret an inbound numeric argument as either physical (when inside
    /// `[min, max]`) or normalized `0..=1` (when `[0, 1]` falls outside `[min, max]`,
    /// e.g. `/filterCutoff 0.5` on a `20..20000` Hz cutoff). Out-of-range values
    /// clamp cleanly to `[min, max]`.
    pub(crate) fn parse_inbound_value(&self, raw: f64) -> Option<(f32, f32)> {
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

fn derive_group(path: &str, view_item: Option<&Value>) -> String {
    if let Some(group) = view_item
        .and_then(|v| {
            v.get("group")
                .or_else(|| v.get("section"))
                .and_then(Value::as_str)
        })
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return group.to_owned();
    }
    let segments: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
    if segments.len() >= 2 {
        let raw = segments[0].replace(['-', '_'], " ");
        let mut chars = raw.chars();
        if let Some(first) = chars.next() {
            return format!("{}{}", first.to_ascii_uppercase(), chars.as_str());
        }
    }
    "Controls".to_owned()
}

fn extract_presentation(document: Option<&Value>) -> Option<Value> {
    let doc = document?;
    let authoring = doc.get("liveAuthoring").and_then(Value::as_object)?;
    let mut obj = serde_json::Map::new();
    for key in ["view", "layout", "theme", "title", "subtitle"] {
        if let Some(val) = authoring.get(key) {
            obj.insert(key.to_owned(), val.clone());
        }
    }
    (!obj.is_empty()).then_some(Value::Object(obj))
}

pub(crate) struct ParamCatalog {
    pub(crate) params: Vec<MappedParameter>,
    pub(crate) by_path: HashMap<String, usize>,
    pub(crate) values: Arc<ValueBank>,
    presentation: Option<Value>,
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
                presentation: None,
            };
        };
        let document = serde_json::from_slice::<Value>(bytes).ok();
        let presentation = extract_presentation(document.as_ref());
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
            let view_item = document
                .as_ref()
                .and_then(|doc| doc["liveAuthoring"]["view"].as_array())
                .and_then(|view| view.iter().find(|item| item["path"] == path));
            let display = displays.get(&slot);
            let label = display
                .map(|d| d.name.clone())
                .filter(|name| !name.is_empty())
                .or_else(|| {
                    view_item
                        .and_then(|v| v["label"].as_str())
                        .filter(|s| !s.is_empty())
                        .map(str::to_owned)
                })
                .unwrap_or_else(|| {
                    path.rsplit('/')
                        .next()
                        .unwrap_or(&path)
                        .replace(['-', '_'], " ")
                });
            let unit = display
                .map(|d| d.unit.clone())
                .filter(|u| !u.is_empty())
                .or_else(|| {
                    view_item
                        .and_then(|v| v["unit"].as_str())
                        .map(str::to_owned)
                })
                .unwrap_or_default();
            let group = derive_group(&path, view_item);
            params.push(MappedParameter {
                path,
                label,
                unit,
                group,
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
            let group = derive_group(&endpoint.path, view_item);
            params.push(MappedParameter {
                path: endpoint.path.clone(),
                label,
                unit,
                group,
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
            presentation,
        }
    }

    pub(crate) fn current_physical(&self, index: usize, fallback_values: &[f32]) -> f32 {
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

    fn remote_snapshot(
        &self,
        product_name: &str,
        values: &[f32],
        meters: Option<RemoteUiMeters>,
        quality: Value,
        network: Value,
    ) -> RemoteUiSnapshot {
        let parameters = self
            .params
            .iter()
            .enumerate()
            .map(|(index, param)| {
                let value = values.get(index).copied().unwrap_or(param.initial);
                RemoteUiParam {
                    path: param.path.clone(),
                    label: param.label.clone(),
                    unit: param.unit.clone(),
                    min: f64::from(param.min),
                    max: f64::from(param.max),
                    value: f64::from(value),
                    discrete: param.discrete,
                    group: param.group.clone(),
                }
            })
            .collect();
        RemoteUiSnapshot {
            name: product_name.to_owned(),
            parameters,
            presentation: self.presentation.clone(),
            meters,
            quality: Some(quality),
            network: Some(network),
            app_state: None,
        }
    }
}

enum WorkerCommand {
    SyncCatalog(Arc<ParamCatalog>),
    PushPresentation(Value),
    PushResourceResult(Value),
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

pub(crate) struct NetworkShared {
    pub(crate) pending_inbound: ArrayQueue<NetworkInbound>,
    pub(crate) applied_host_events: ArrayQueue<NetworkHostEvent>,
    pub(crate) pending_editor_ipc: ArrayQueue<Value>,
    pub(crate) gui_midi: Arc<ArrayQueue<GuiMidiEvent>>,
    pub(crate) live_node_commands: Arc<ArrayQueue<LiveNodeCommand>>,
    pub(crate) audio_active: AtomicBool,
    graph_swap_epoch: AtomicU64,
    remote_clients: Arc<AtomicUsize>,
    remote_rms: AtomicU32,
    remote_peak: AtomicU32,
    node_meters: Arc<NodeMetersMailbox>,
    quality_mode: Arc<AtomicU8>,
    offline_rendering: Arc<AtomicBool>,
    effective_quality_tier: Arc<AtomicU8>,
    cpu_telemetry: Arc<CpuTelemetry>,
    staged_catalog: Mutex<Option<Arc<ParamCatalog>>>,
    pub(crate) active_catalog: Mutex<Arc<ParamCatalog>>,
    pub(crate) last_presentation: Mutex<Option<Value>>,
    full_ui_dir: Mutex<Option<PathBuf>>,
    sticky_remote_port: Mutex<Option<u16>>,
    sticky_remote_token: Mutex<Option<String>>,
    sticky_mcp_token: Mutex<Option<String>>,
    status: Mutex<NetworkStatus>,
    link_transport: LinkTransportMailbox,
}

impl NetworkShared {
    fn set_quality_mode(&self, mode: QualityMode) {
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
                if self.offline_rendering.load(Ordering::Acquire) {
                    self.effective_quality_tier
                        .store(QualityTier::Studio.as_u8(), Ordering::Release);
                }
            }
        }
    }

    pub(crate) fn quality_status_json(&self) -> Value {
        let mode = QualityMode::from_u8(self.quality_mode.load(Ordering::Acquire));
        let offline = self.offline_rendering.load(Ordering::Acquire);
        let effective = match mode {
            QualityMode::Studio => QualityTier::Studio,
            QualityMode::Live => QualityTier::Live,
            QualityMode::Eco => QualityTier::Eco,
            QualityMode::Auto => {
                if offline {
                    QualityTier::Studio
                } else {
                    QualityTier::from_u8(self.effective_quality_tier.load(Ordering::Acquire))
                }
            }
        };
        let cpu = self.cpu_telemetry.snapshot();
        let rounded_load = ((f64::from(cpu.avg_cpu_load)) * 10_000.0).round() / 10_000.0;
        json!({
            "mode": mode.as_str(),
            "effectiveTier": effective.as_str(),
            "offline": offline,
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

    pub(crate) fn snapshot_remote_meters(&self) -> RemoteUiMeters {
        let rms = f32::from_bits(self.remote_rms.load(Ordering::Relaxed));
        let peak = f32::from_bits(self.remote_peak.load(Ordering::Relaxed));
        let node_meters = node_meters_to_json(&self.node_meters);
        RemoteUiMeters {
            rms,
            peak,
            node_meters,
        }
    }

    pub(crate) fn status_with_live_clients(&self) -> NetworkStatus {
        let mut status = self.status.lock().map(|st| st.clone()).unwrap_or_default();
        if status.remote_ui_enabled {
            status.remote_clients = self.remote_clients.load(Ordering::Acquire);
        } else {
            status.remote_clients = 0;
        }
        status
    }
}

pub(crate) fn node_meters_to_json(mailbox: &NodeMetersMailbox) -> Option<Value> {
    let entries = mailbox.snapshot()?;
    if entries.is_empty() {
        return None;
    }
    let mut by_node: BTreeMap<u32, Vec<f64>> = BTreeMap::new();
    for (node_id, slot, value) in entries {
        let slots = by_node.entry(node_id).or_default();
        let idx = slot as usize;
        if idx >= slots.len() {
            slots.resize(idx + 1, 0.0);
        }
        slots[idx] = if value.is_finite() {
            f64::from(value)
        } else {
            0.0
        };
    }
    let mut map = serde_json::Map::with_capacity(by_node.len());
    for (node_id, values) in by_node {
        map.insert(
            node_id.to_string(),
            Value::Array(values.into_iter().map(Value::from).collect()),
        );
    }
    Some(Value::Object(map))
}

/// Host-owned opt-in network bridge. Strictly inactive until [`Self::configure`]
/// is called with at least one service enabled.
pub struct NetworkBridge {
    product_name: &'static str,
    product_id: &'static str,
    session_instance_id: String,
    shared: Arc<NetworkShared>,
    worker: Mutex<Option<ActiveWorker>>,
}

impl NetworkBridge {
    #[allow(clippy::too_many_arguments)] // Internal constructor wiring shared host mailboxes.
    pub(crate) fn new(
        product_name: &'static str,
        product_id: &'static str,
        initial_catalog: ParamCatalog,
        node_meters: Arc<NodeMetersMailbox>,
        quality_mode: Arc<AtomicU8>,
        offline_rendering: Arc<AtomicBool>,
        effective_quality_tier: Arc<AtomicU8>,
        cpu_telemetry: Arc<CpuTelemetry>,
        gui_midi: Arc<ArrayQueue<GuiMidiEvent>>,
        live_node_commands: Arc<ArrayQueue<LiveNodeCommand>>,
    ) -> Self {
        Self {
            product_name,
            product_id,
            session_instance_id: generate_session_instance_id(product_name),
            shared: Arc::new(NetworkShared {
                pending_inbound: ArrayQueue::new(PARAM_QUEUE_CAPACITY),
                applied_host_events: ArrayQueue::new(PARAM_QUEUE_CAPACITY),
                pending_editor_ipc: ArrayQueue::new(64),
                gui_midi,
                live_node_commands,
                audio_active: AtomicBool::new(false),
                graph_swap_epoch: AtomicU64::new(0),
                remote_clients: Arc::new(AtomicUsize::new(0)),
                remote_rms: AtomicU32::new(0),
                remote_peak: AtomicU32::new(0),
                node_meters,
                quality_mode,
                offline_rendering,
                effective_quality_tier,
                cpu_telemetry,
                staged_catalog: Mutex::new(None),
                active_catalog: Mutex::new(Arc::new(initial_catalog)),
                last_presentation: Mutex::new(None),
                full_ui_dir: Mutex::new(None),
                sticky_remote_port: Mutex::new(None),
                sticky_remote_token: Mutex::new(None),
                sticky_mcp_token: Mutex::new(None),
                status: Mutex::new(NetworkStatus::default()),
                link_transport: LinkTransportMailbox::new(),
            }),
            worker: Mutex::new(None),
        }
    }

    /// Register the plugin's authored web UI directory so Remote Touch Surface can serve
    /// the real Full Plugin UI alongside the compact fallback sheet.
    pub fn set_full_ui_dir(&self, dir: Option<PathBuf>) {
        if let Ok(mut slot) = self.shared.full_ui_dir.lock() {
            *slot = dir;
        }
    }

    /// Returns `true` when an authored Full Plugin UI directory is currently registered.
    pub fn has_full_ui_dir(&self) -> bool {
        self.shared
            .full_ui_dir
            .lock()
            .ok()
            .and_then(|g| g.clone())
            .is_some_and(|dir| dir.join("index.html").is_file())
    }

    /// Push a full WebView presentation document to connected Remote Full Plugin UI clients
    /// and refresh the off-audio presentation snapshot read by MCP inspection tools.
    pub fn push_remote_presentation(&self, document: Value) {
        if let Ok(mut slot) = self.shared.last_presentation.lock() {
            *slot = Some(document.clone());
        }
        if let Ok(slot) = self.worker.lock()
            && let Some(worker) = slot.as_ref()
        {
            let _ = worker
                .sender
                .send(WorkerCommand::PushPresentation(document));
        }
    }

    /// Forward an off-audio `resource-result` ACK to connected Remote Full Plugin UI clients.
    pub fn push_remote_resource_result(&self, result: Value) {
        if let Ok(slot) = self.worker.lock()
            && let Some(worker) = slot.as_ref()
        {
            let _ = worker
                .sender
                .send(WorkerCommand::PushResourceResult(result));
        }
    }

    /// Pop one inbound WebView IPC message sent by a Remote Full Plugin UI client.
    pub fn pop_remote_editor_ipc(&self) -> Option<Value> {
        self.shared.pending_editor_ipc.pop()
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
        self.shared.remote_clients.store(0, Ordering::Release);

        if !config.any_enabled() {
            let status = NetworkStatus::default();
            if let Ok(mut st) = self.shared.status.lock() {
                *st = status.clone();
            }
            return status;
        }

        // Validate optional OSC feedback target before binding any sockets.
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

        // Validate optional LAN/Tailscale bind IP for OSC, OSCQuery, and Remote Touch Surface.
        let remote_bind_ip = if config.remote_ui_enabled || config.remote_bind_addr.is_some() {
            match parse_bind_ip(config.remote_bind_addr.as_deref()) {
                Ok(ip) => ip,
                Err(err) => {
                    let status = NetworkStatus {
                        error: Some(err),
                        ..NetworkStatus::default()
                    };
                    if let Ok(mut st) = self.shared.status.lock() {
                        *st = status.clone();
                    }
                    return status;
                }
            }
        } else {
            IpAddr::V4(Ipv4Addr::LOCALHOST)
        };

        let (cmd_tx, cmd_rx) = mpsc::channel::<WorkerCommand>();
        let (ready_tx, ready_rx) = mpsc::sync_channel::<Result<NetworkStatus, String>>(1);
        let shared = Arc::clone(&self.shared);
        let product_name = self.product_name;
        let product_id = self.product_id;
        let session_instance_id = self.session_instance_id.clone();
        let initial_epoch = shared.graph_swap_epoch.load(Ordering::Acquire);

        let handle = match std::thread::Builder::new()
            .name("manifold-network".into())
            .spawn(move || {
                run_worker(
                    config,
                    feedback_target,
                    remote_bind_ip,
                    product_name,
                    product_id,
                    session_instance_id,
                    catalog,
                    initial_epoch,
                    shared,
                    cmd_rx,
                    ready_tx,
                );
            }) {
            Ok(handle) => handle,
            Err(err) => {
                let message = format!("Failed to start network worker: {err}");
                let _ = crate::diagnostics::report_fault(
                    crate::diagnostics::HostFault {
                        fault_kind: "host.network_bind_failed".into(),
                        category: "runtime".into(),
                        severity: "error".into(),
                        surface: "host".into(),
                        device_name: self.product_name.to_owned(),
                        summary: message.clone(),
                        details: message.clone(),
                        ..Default::default()
                    },
                    self.shared
                        .full_ui_dir
                        .lock()
                        .ok()
                        .and_then(|g| g.clone())
                        .as_deref(),
                    None,
                );
                let status = NetworkStatus {
                    error: Some(message),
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
                let _ = crate::diagnostics::report_fault(
                    crate::diagnostics::HostFault {
                        fault_kind: "host.network_bind_failed".into(),
                        category: "runtime".into(),
                        severity: "error".into(),
                        surface: "host".into(),
                        device_name: self.product_name.to_owned(),
                        summary: format!("Network bridge bind failed: {err}"),
                        details: err.clone(),
                        ..Default::default()
                    },
                    self.shared
                        .full_ui_dir
                        .lock()
                        .ok()
                        .and_then(|g| g.clone())
                        .as_deref(),
                    None,
                );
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
                let message = "Network worker startup timed out".to_owned();
                let _ = crate::diagnostics::report_fault(
                    crate::diagnostics::HostFault {
                        fault_kind: "host.network_bind_failed".into(),
                        category: "runtime".into(),
                        severity: "error".into(),
                        surface: "host".into(),
                        device_name: self.product_name.to_owned(),
                        summary: message.clone(),
                        details: message.clone(),
                        ..Default::default()
                    },
                    self.shared
                        .full_ui_dir
                        .lock()
                        .ok()
                        .and_then(|g| g.clone())
                        .as_deref(),
                    None,
                );
                let status = NetworkStatus {
                    error: Some(message),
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
        self.shared.status_with_live_clients()
    }

    pub fn status_json(&self) -> Value {
        self.status().to_json()
    }

    /// Wait-free count of currently connected Remote Touch Surface WebSocket clients.
    #[inline]
    pub fn remote_client_count(&self) -> usize {
        self.shared.remote_clients.load(Ordering::Relaxed)
    }

    /// Wait-free audio-thread check for whether any Remote Touch Surface client is connected.
    #[inline]
    pub fn has_remote_clients(&self) -> bool {
        self.remote_client_count() > 0
    }

    /// Wait-free audio-thread publication of live stereo output RMS & peak for remote meters.
    #[inline]
    pub fn publish_meters(&self, rms: f32, peak: f32) {
        self.shared
            .remote_rms
            .store(rms.to_bits(), Ordering::Relaxed);
        self.shared
            .remote_peak
            .store(peak.to_bits(), Ordering::Relaxed);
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

    /// Wait-free audio-thread pop of one ordered inbound network parameter or gesture event.
    #[inline]
    pub(crate) fn pop_inbound(&self) -> Option<NetworkInbound> {
        self.shared.pending_inbound.pop()
    }

    /// Wait-free audio-thread pop of one pending inbound OSC/Remote parameter edit.
    #[inline]
    pub fn pop_param_edit(&self) -> Option<NetworkParamEdit> {
        while let Some(item) = self.shared.pending_inbound.pop() {
            match item {
                NetworkInbound::Param(edit) => return Some(edit),
                NetworkInbound::Gesture { slot, begin } => {
                    let event = if begin {
                        NetworkHostEvent::GestureBegin { slot }
                    } else {
                        NetworkHostEvent::GestureEnd { slot }
                    };
                    push_overwrite(&self.shared.applied_host_events, event);
                }
            }
        }
        None
    }

    /// Wait-free audio-thread record of an ordered host gesture or value edit.
    #[inline]
    pub fn record_applied_host_event(&self, event: NetworkHostEvent) {
        push_overwrite(&self.shared.applied_host_events, event);
    }

    /// Wait-free pop of one ordered host gesture or parameter value edit.
    #[inline]
    pub fn pop_applied_host_event(&self) -> Option<NetworkHostEvent> {
        self.shared.applied_host_events.pop()
    }

    /// Wait-free audio-thread record of a host slot edit applied from OSC/Remote so
    /// format adapters can optionally mirror it to DAW automation.
    #[inline]
    pub fn record_applied_host_edit(&self, slot: usize, normalized: f32) {
        self.record_applied_host_event(NetworkHostEvent::Parameter { slot, normalized });
    }

    /// Wait-free pop of one applied `(slot, normalized)` host edit triggered by OSC/Remote.
    #[inline]
    pub fn pop_applied_host_edit(&self) -> Option<(usize, f32)> {
        while let Some(event) = self.shared.applied_host_events.pop() {
            if let NetworkHostEvent::Parameter { slot, normalized } = event {
                return Some((slot, normalized));
            }
        }
        None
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
        self.shared.remote_clients.store(0, Ordering::Release);
    }
}

pub(crate) fn push_overwrite<T>(queue: &ArrayQueue<T>, item: T) {
    if let Err(item) = queue.push(item) {
        let _ = queue.pop();
        let _ = queue.push(item);
    }
}

fn parse_bind_ip(raw: Option<&str>) -> Result<IpAddr, String> {
    let Some(text) = raw else {
        return Ok(IpAddr::V4(Ipv4Addr::LOCALHOST));
    };
    let trimmed = text.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("localhost") {
        return Ok(IpAddr::V4(Ipv4Addr::LOCALHOST));
    }
    trimmed
        .parse::<IpAddr>()
        .map_err(|_| format!("Invalid Remote UI bind address: {trimmed}"))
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

fn parse_quality_mode_str(raw: &str) -> Option<QualityMode> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "auto" => Some(QualityMode::Auto),
        "studio" => Some(QualityMode::Studio),
        "live" => Some(QualityMode::Live),
        "eco" => Some(QualityMode::Eco),
        _ => None,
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

#[allow(clippy::too_many_arguments)]
fn apply_inbound_param(
    path: &str,
    raw: f64,
    catalog: &ParamCatalog,
    shared: &NetworkShared,
    fallback_values: &mut [f32],
    last_feedback_values: &mut [f32],
    last_remote_values: &mut [f32],
    pending_inbound_until: &mut [Option<(f32, Instant)>],
    echo_osc_suppress: bool,
) -> Option<(usize, f32)> {
    let &index = catalog.by_path.get(path)?;
    let (physical, normalized) = catalog.params[index].parse_inbound_value(raw)?;
    let param = &catalog.params[index];
    push_overwrite(
        &shared.pending_inbound,
        NetworkInbound::Param(NetworkParamEdit {
            slot: param.slot,
            node: param.node,
            local_id: param.local_id,
            physical,
            normalized,
        }),
    );
    if let Some(slot) = param.slot {
        if !shared.audio_active.load(Ordering::Acquire) {
            catalog.values.write_slot(slot, normalized);
            push_overwrite(
                &shared.applied_host_events,
                NetworkHostEvent::Parameter { slot, normalized },
            );
        } else if index < pending_inbound_until.len() {
            // While audio is active, the worker may poll before the audio thread drains
            // `pending_inbound` into `ValueBank`; hold back stale pre-drain diffs briefly.
            pending_inbound_until[index] = Some((physical, Instant::now() + INBOUND_SETTLE_WINDOW));
        }
    } else if index < fallback_values.len() {
        fallback_values[index] = physical;
    }
    if echo_osc_suppress && index < last_feedback_values.len() {
        // Avoid echoing the exact inbound OSC value back to the OSC sender.
        last_feedback_values[index] = physical;
    }
    if index < last_remote_values.len() {
        last_remote_values[index] = physical;
    }
    Some((index, physical))
}

#[allow(clippy::too_many_arguments)]
fn handle_remote_editor_ipc(
    message: &Value,
    catalog: &ParamCatalog,
    shared: &NetworkShared,
    server: &RemoteUiServer,
    fallback_values: &mut [f32],
    last_feedback_values: &mut [f32],
    last_remote_values: &mut [f32],
    pending_inbound_until: &mut [Option<(f32, Instant)>],
    last_quality_json: &mut Value,
) -> bool {
    let Some(kind) = message["kind"].as_str() else {
        return false;
    };
    match kind {
        "editor-ready" => {
            if let Ok(guard) = shared.last_presentation.lock()
                && let Some(doc) = guard.as_ref()
            {
                server.update_presentation(doc.clone());
            }
            false
        }
        "gesture-begin" | "gesture-end" => {
            let begin = kind == "gesture-begin";
            if let Some(id) = message["id"].as_u64()
                && let Some(slot) = id.checked_sub(u64::from(HOST_SLOT_BASE))
                && catalog.params.iter().any(|p| p.slot == Some(slot as usize))
            {
                let slot = slot as usize;
                push_overwrite(
                    &shared.pending_inbound,
                    NetworkInbound::Gesture { slot, begin },
                );
                if !shared.audio_active.load(Ordering::Acquire) {
                    push_overwrite(
                        &shared.applied_host_events,
                        if begin {
                            NetworkHostEvent::GestureBegin { slot }
                        } else {
                            NetworkHostEvent::GestureEnd { slot }
                        },
                    );
                }
            }
            false
        }
        "parameter" => {
            let Some(id) = message["id"].as_u64() else {
                return false;
            };
            let Some(slot) = id.checked_sub(u64::from(HOST_SLOT_BASE)) else {
                return false;
            };
            let Some(norm) = message["value"].as_f64() else {
                return false;
            };
            if !norm.is_finite() {
                return false;
            }
            let Some(param) = catalog
                .params
                .iter()
                .find(|p| p.slot == Some(slot as usize))
            else {
                return false;
            };
            let physical = f64::from(param.physical_from_normalized(norm.clamp(0.0, 1.0) as f32));
            let path = param.path.clone();
            if let Some((_index, applied_phys)) = apply_inbound_param(
                &path,
                physical,
                catalog,
                shared,
                fallback_values,
                last_feedback_values,
                last_remote_values,
                pending_inbound_until,
                false,
            ) {
                server.broadcast_parameter(&path, f64::from(applied_phys));
                return true;
            }
            false
        }
        "midi-note" => {
            let Some(note) = message["note"].as_u64() else {
                return false;
            };
            if note > 127 {
                return false;
            }
            let on = message["on"].as_bool().unwrap_or(true);
            let velocity = message["velocity"]
                .as_u64()
                .unwrap_or(if on { 100 } else { 0 })
                .min(127) as u8;
            let event = if on {
                GuiMidiEvent::NoteOn {
                    note: note as u8,
                    velocity,
                }
            } else {
                GuiMidiEvent::NoteOff { note: note as u8 }
            };
            push_overwrite(&shared.gui_midi, event);
            false
        }
        "midi-panic" => {
            push_overwrite(&shared.gui_midi, GuiMidiEvent::Panic);
            false
        }
        "quality-set-mode" => {
            if let Some(mode) = message["mode"].as_str()
                && let Some(parsed) = parse_quality_mode_str(mode)
            {
                shared.set_quality_mode(parsed);
                let q = shared.quality_status_json();
                *last_quality_json = q.clone();
                server.update_quality(q);
            }
            false
        }
        "node-command" => {
            let Some(op) = message["op"].as_u64().and_then(|v| u32::try_from(v).ok()) else {
                return false;
            };
            let Some(node_ids) = message["nodeIds"].as_array() else {
                return false;
            };
            let args: Vec<f32> = message["args"]
                .as_array()
                .map(|arr| {
                    arr.iter()
                        .filter_map(|v| v.as_f64().map(|x| x as f32))
                        .collect()
                })
                .unwrap_or_default();
            for id_val in node_ids {
                if let Some(node_id) = id_val.as_u64()
                    && let Some(cmd) = LiveNodeCommand::apply(node_id, op, &args)
                {
                    push_overwrite(&shared.live_node_commands, cmd);
                }
            }
            false
        }
        _ => false,
    }
}

#[allow(clippy::too_many_arguments)] // Worker thread owns its session startup and loop state cleanly in one function.
fn run_worker(
    config: NetworkConfig,
    feedback_target: Option<String>,
    remote_bind_ip: IpAddr,
    product_name: &'static str,
    product_id: &'static str,
    session_instance_id: String,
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

    let advertise_host = format_advertise_host(remote_bind_ip);

    // 1. Optional inbound/outbound OSC UDP socket (honors remote_bind_ip for LAN/Tailscale).
    if config.osc_enabled {
        let bind_addr = SocketAddr::new(remote_bind_ip, config.osc_port).to_string();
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
        let query_addr = SocketAddr::new(remote_bind_ip, config.osc_query_port).to_string();
        match session.request(&json!({
            "operation": "oscQuery.start",
            "address": query_addr,
            "oscPort": osc_port,
            "name": product_name,
        })) {
            Ok(started) => {
                if let Some(addr) = started["address"].as_str() {
                    let bound_port = parse_bound_port(addr).unwrap_or(config.osc_query_port);
                    osc_query_url = Some(if remote_bind_ip.is_unspecified() {
                        format!("http://{advertise_host}:{bound_port}")
                    } else {
                        format!("http://{addr}")
                    });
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

    // 4. Optional HTTP + WebSocket Remote Touch Surface server (strictly opt-in).
    let mut remote_ui_url: Option<String> = None;
    let mut remote_ws_url: Option<String> = None;
    let mut reachable_urls: Vec<String> = Vec::new();
    let mut has_full_ui = false;
    let mut remote_ui: Option<RemoteUiServer> = None;
    let mut last_quality_json = shared.quality_status_json();
    let mut last_quality_push_at = Instant::now();

    if config.remote_ui_enabled {
        let full_ui_dir = shared.full_ui_dir.lock().ok().and_then(|g| g.clone());
        let prev_sticky_port = shared.sticky_remote_port.lock().ok().and_then(|g| *g);
        let prev_sticky_token = shared
            .sticky_remote_token
            .lock()
            .ok()
            .and_then(|g| g.clone());
        let (target_port, prefer_sticky_port) = if config.remote_ui_port > 0 {
            (config.remote_ui_port, false)
        } else if config.ephemeral_ports {
            (0, false)
        } else if let Some(prev) = prev_sticky_port {
            (prev, true)
        } else {
            (0, true)
        };
        let prelim_status = NetworkStatus {
            active: true,
            osc_port,
            osc_query_url: osc_query_url.clone(),
            link_peers,
            link_tempo,
            param_count: catalog.params.len(),
            remote_ui_enabled: true,
            remote_ui_url: None,
            remote_ws_url: None,
            reachable_urls: Vec::new(),
            has_full_ui: full_ui_dir.is_some(),
            remote_clients: 0,
            mcp_enabled: config.mcp_enabled,
            mcp_url: None,
            mcp_token: None,
            mcp_instance_id: None,
            session_instance_id: Some(session_instance_id.clone()),
            error: None,
        };
        let mut initial_snapshot = catalog.remote_snapshot(
            product_name,
            &current_values,
            Some(shared.snapshot_remote_meters()),
            last_quality_json.clone(),
            prelim_status.to_json(),
        );
        if let Ok(guard) = shared.last_presentation.lock()
            && let Some(ref doc) = *guard
        {
            initial_snapshot.presentation = Some(doc.clone());
        }
        match RemoteUiServer::start_with_options(
            remote_bind_ip,
            target_port,
            initial_snapshot,
            Arc::clone(&shared.remote_clients),
            RemoteUiOptions {
                full_ui_dir,
                session_token: prev_sticky_token,
                prefer_sticky_port,
            },
        ) {
            Ok(server) => {
                if let Ok(mut sp) = shared.sticky_remote_port.lock() {
                    *sp = Some(server.http_addr().port());
                }
                if let Ok(mut st) = shared.sticky_remote_token.lock() {
                    *st = Some(server.session_token().to_owned());
                }
                remote_ui_url = Some(server.http_url().to_owned());
                remote_ws_url = Some(server.ws_url().to_owned());
                reachable_urls = server.reachable_urls().to_vec();
                has_full_ui = server.has_full_ui();
                remote_ui = Some(server);
            }
            Err(err) => {
                let _ = ready_tx.send(Err(err));
                return;
            }
        }
    }

    // 5. Optional per-plugin Streamable HTTP MCP server (strictly opt-in).
    let mut mcp_url: Option<String> = None;
    let mut mcp_token: Option<String> = None;
    let mut mcp_instance_id: Option<String> = None;
    let mut _mcp_server: Option<McpHttpServer> = None;

    if config.mcp_enabled {
        let mcp_bind_ip = match parse_bind_ip(config.mcp_bind_addr.as_deref()) {
            Ok(ip) => ip,
            Err(err) => {
                let _ = ready_tx.send(Err(err));
                return;
            }
        };
        let sticky_token = shared.sticky_mcp_token.lock().ok().and_then(|g| g.clone());
        let backend = Arc::new(HostMcpBackend::new(product_name, Arc::clone(&shared)));
        match McpHttpServer::start(
            mcp_bind_ip,
            config.mcp_port,
            backend,
            McpServerOptions {
                require_token_on_loopback: false,
                bearer_token: sticky_token,
                skip_registry: cfg!(test),
            },
        ) {
            Ok(server) => {
                if let Some(tok) = server.bearer_token()
                    && let Ok(mut slot) = shared.sticky_mcp_token.lock()
                {
                    *slot = Some(tok.to_owned());
                }
                mcp_url = Some(server.url().to_owned());
                mcp_token = server.bearer_token().map(str::to_owned);
                mcp_instance_id = Some(server.instance_id().to_owned());
                _mcp_server = Some(server);
            }
            Err(err) => {
                let _ = ready_tx.send(Err(err));
                return;
            }
        }
    }

    let register_in_session = (config.osc_enabled
        || config.osc_query_enabled
        || config.remote_ui_enabled
        || config.mcp_enabled)
        && (!cfg!(test) || has_explicit_session_registry_env());

    let session_label = config
        .label
        .as_deref()
        .filter(|s| !s.is_empty())
        .unwrap_or(product_name)
        .to_owned();
    let bind_addr_str = remote_bind_ip.to_string();
    let build_session_record = |param_count: usize| SessionInstanceRecord {
        instance_id: session_instance_id.clone(),
        pid: std::process::id(),
        kind: "native".into(),
        plugin_name: product_name.to_owned(),
        product_id: product_id.to_owned(),
        label: session_label.clone(),
        bind_addr: bind_addr_str.clone(),
        osc_port,
        osc_query_url: osc_query_url.clone(),
        remote_ui_url: remote_ui_url.clone(),
        remote_ws_url: remote_ws_url.clone(),
        mcp_url: mcp_url.clone(),
        has_full_ui,
        param_count,
        updated_at_ms: manifold_services::session_registry::now_epoch_ms(),
    };
    let session_guard = if register_in_session {
        Some(SessionRegistryGuard::register(build_session_record(
            catalog.params.len(),
        )))
    } else {
        None
    };

    let initial_status = NetworkStatus {
        active: true,
        osc_port,
        osc_query_url: osc_query_url.clone(),
        link_peers,
        link_tempo,
        param_count: catalog.params.len(),
        remote_ui_enabled: config.remote_ui_enabled,
        remote_ui_url: remote_ui_url.clone(),
        remote_ws_url: remote_ws_url.clone(),
        reachable_urls,
        has_full_ui,
        remote_clients: 0,
        mcp_enabled: config.mcp_enabled,
        mcp_url: mcp_url.clone(),
        mcp_token,
        mcp_instance_id,
        session_instance_id: Some(session_instance_id.clone()),
        error: None,
    };
    if let Some(ref server) = remote_ui {
        server.update_network(initial_status.to_json());
    }
    let _ = ready_tx.send(Ok(initial_status));

    let mut last_published_values = current_values.clone();
    let mut last_feedback_values = current_values.clone();
    let mut last_remote_values = current_values;
    let mut pending_inbound_until: Vec<Option<(f32, Instant)>> = vec![None; catalog.params.len()];
    let mut last_feedback_at = Instant::now();
    let mut last_meters_at = Instant::now();
    let mut last_meters_nonzero = false;
    let mut last_link_poll = Instant::now();
    let mut remote_cmds = Vec::with_capacity(32);

    loop {
        match cmd_rx.recv_timeout(WORKER_POLL_INTERVAL) {
            Ok(WorkerCommand::Stop) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Ok(WorkerCommand::SyncCatalog(next_catalog)) => {
                adopt_catalog(
                    &mut session,
                    remote_ui.as_ref(),
                    product_name,
                    &config,
                    &shared,
                    next_catalog,
                    &mut catalog,
                    &mut fallback_values,
                    &mut last_published_values,
                    &mut last_feedback_values,
                    &mut last_remote_values,
                    &mut pending_inbound_until,
                );
                if let Some(ref guard) = session_guard {
                    guard.update(build_session_record(catalog.params.len()));
                }
            }
            Ok(WorkerCommand::PushPresentation(doc)) => {
                if let Some(ref server) = remote_ui {
                    server.update_presentation(doc);
                }
            }
            Ok(WorkerCommand::PushResourceResult(res)) => {
                if let Some(ref server) = remote_ui {
                    server.send_resource_result(res);
                }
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
                WorkerCommand::PushPresentation(doc) => {
                    if let Some(ref server) = remote_ui {
                        server.update_presentation(doc);
                    }
                }
                WorkerCommand::PushResourceResult(res) => {
                    if let Some(ref server) = remote_ui {
                        server.send_resource_result(res);
                    }
                }
                WorkerCommand::SyncCatalog(next_catalog) => {
                    adopt_catalog(
                        &mut session,
                        remote_ui.as_ref(),
                        product_name,
                        &config,
                        &shared,
                        next_catalog,
                        &mut catalog,
                        &mut fallback_values,
                        &mut last_published_values,
                        &mut last_feedback_values,
                        &mut last_remote_values,
                        &mut pending_inbound_until,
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
                    remote_ui.as_ref(),
                    product_name,
                    &config,
                    &shared,
                    next_catalog,
                    &mut catalog,
                    &mut fallback_values,
                    &mut last_published_values,
                    &mut last_feedback_values,
                    &mut last_remote_values,
                    &mut pending_inbound_until,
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
                            && let Some(raw) = first_numeric_osc_arg(&event["args"])
                            && let Some((index, physical)) = apply_inbound_param(
                                path,
                                raw,
                                &catalog,
                                &shared,
                                &mut fallback_values,
                                &mut last_feedback_values,
                                &mut last_remote_values,
                                &mut pending_inbound_until,
                                true,
                            )
                        {
                            if let Some(ref server) = remote_ui {
                                server.broadcast_parameter(
                                    &catalog.params[index].path,
                                    f64::from(physical),
                                );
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

        // Poll inbound Remote Touch Surface WebSocket commands.
        if let Some(ref server) = remote_ui {
            remote_cmds.clear();
            server.poll_commands(&mut remote_cmds);
            for cmd in remote_cmds.drain(..) {
                match cmd {
                    RemoteUiCommand::GestureBegin { path } => {
                        if let Some(&index) = catalog.by_path.get(&path)
                            && let Some(slot) = catalog.params[index].slot
                        {
                            push_overwrite(
                                &shared.pending_inbound,
                                NetworkInbound::Gesture { slot, begin: true },
                            );
                            if !shared.audio_active.load(Ordering::Acquire) {
                                push_overwrite(
                                    &shared.applied_host_events,
                                    NetworkHostEvent::GestureBegin { slot },
                                );
                            }
                        }
                    }
                    RemoteUiCommand::Parameter { path, value } => {
                        if let Some((index, physical)) = apply_inbound_param(
                            &path,
                            value,
                            &catalog,
                            &shared,
                            &mut fallback_values,
                            &mut last_feedback_values,
                            &mut last_remote_values,
                            &mut pending_inbound_until,
                            false,
                        ) {
                            server.broadcast_parameter(
                                &catalog.params[index].path,
                                f64::from(physical),
                            );
                            inbound_dirty = true;
                        }
                    }
                    RemoteUiCommand::GestureEnd { path } => {
                        if let Some(&index) = catalog.by_path.get(&path)
                            && let Some(slot) = catalog.params[index].slot
                        {
                            push_overwrite(
                                &shared.pending_inbound,
                                NetworkInbound::Gesture { slot, begin: false },
                            );
                            if !shared.audio_active.load(Ordering::Acquire) {
                                push_overwrite(
                                    &shared.applied_host_events,
                                    NetworkHostEvent::GestureEnd { slot },
                                );
                            }
                        }
                    }
                    RemoteUiCommand::Xy {
                        x_path,
                        x_value,
                        y_path,
                        y_value,
                    } => {
                        for (path, val) in [(x_path, x_value), (y_path, y_value)] {
                            if let Some((index, physical)) = apply_inbound_param(
                                &path,
                                val,
                                &catalog,
                                &shared,
                                &mut fallback_values,
                                &mut last_feedback_values,
                                &mut last_remote_values,
                                &mut pending_inbound_until,
                                false,
                            ) {
                                server.broadcast_parameter(
                                    &catalog.params[index].path,
                                    f64::from(physical),
                                );
                                inbound_dirty = true;
                            }
                        }
                    }
                    RemoteUiCommand::QualitySetMode { mode } => {
                        if let Some(parsed) = parse_quality_mode_str(&mode) {
                            shared.set_quality_mode(parsed);
                            let q = shared.quality_status_json();
                            last_quality_json = q.clone();
                            server.update_quality(q);
                        }
                    }
                    RemoteUiCommand::EditorIpc { message } => {
                        if handle_remote_editor_ipc(
                            &message,
                            &catalog,
                            &shared,
                            server,
                            &mut fallback_values,
                            &mut last_feedback_values,
                            &mut last_remote_values,
                            &mut pending_inbound_until,
                            &mut last_quality_json,
                        ) {
                            inbound_dirty = true;
                        }
                        push_overwrite(&shared.pending_editor_ipc, message);
                    }
                    RemoteUiCommand::AppMessage { payload } => {
                        server.broadcast_app_message(payload.clone());
                        push_overwrite(
                            &shared.pending_editor_ipc,
                            json!({ "type": "remoteAppMessage", "payload": payload }),
                        );
                    }
                    RemoteUiCommand::AppState { state } => {
                        server.update_app_state(state.clone());
                        push_overwrite(
                            &shared.pending_editor_ipc,
                            json!({ "type": "remoteAppState", "state": state }),
                        );
                    }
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

        // Sync live parameter values to OSCQuery, throttled outbound OSC feedback, and Remote UI.
        let throttle_elapsed = last_feedback_at.elapsed() >= FEEDBACK_THROTTLE;
        let has_remote_ui = remote_ui.is_some();
        if (config.osc_query_enabled && (inbound_dirty || throttle_elapsed))
            || (osc_socket_id.is_some() && feedback_target.is_some() && throttle_elapsed)
            || (has_remote_ui && throttle_elapsed)
        {
            let mut query_changed = false;
            let mut feedback_batch = Vec::new();
            let mut remote_batch = Vec::new();
            let mut latest_values = Vec::with_capacity(catalog.params.len());

            let now = Instant::now();
            for index in 0..catalog.params.len() {
                let phys = catalog.current_physical(index, &fallback_values);
                let mut waiting_for_audio_drain = false;
                if let Some((expected, deadline)) = pending_inbound_until[index] {
                    if (phys - expected).abs() <= 1e-5 || now >= deadline {
                        pending_inbound_until[index] = None;
                    } else {
                        waiting_for_audio_drain = true;
                    }
                }
                latest_values.push(if waiting_for_audio_drain {
                    last_remote_values[index]
                } else {
                    phys
                });
                if waiting_for_audio_drain {
                    continue;
                }
                if (phys - last_published_values[index]).abs() > 1e-6 {
                    query_changed = true;
                }
                if throttle_elapsed && (phys - last_feedback_values[index]).abs() > 1e-6 {
                    feedback_batch.push((index, phys));
                }
                if throttle_elapsed
                    && has_remote_ui
                    && (phys - last_remote_values[index]).abs() > 1e-6
                {
                    remote_batch.push((index, phys));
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
                if let Some(ref server) = remote_ui {
                    for (index, phys) in remote_batch {
                        server.broadcast_parameter(&catalog.params[index].path, f64::from(phys));
                        last_remote_values[index] = phys;
                    }
                    let q = shared.quality_status_json();
                    let mode_changed = q["mode"] != last_quality_json["mode"]
                        || q["effectiveTier"] != last_quality_json["effectiveTier"]
                        || q["offline"] != last_quality_json["offline"]
                        || q["overloadLevel"] != last_quality_json["overloadLevel"];
                    if mode_changed
                        || (q != last_quality_json
                            && last_quality_push_at.elapsed() >= Duration::from_millis(200))
                    {
                        last_quality_json = q.clone();
                        last_quality_push_at = Instant::now();
                        server.update_quality(q);
                    }
                }
                last_feedback_at = Instant::now();
            }
        }

        // Throttled live audio meter broadcasts to connected Remote Touch Surface clients.
        if let Some(ref server) = remote_ui
            && last_meters_at.elapsed() >= METERS_THROTTLE
        {
            last_meters_at = Instant::now();
            if server.client_count() > 0 {
                let meters = shared.snapshot_remote_meters();
                let active_signal =
                    meters.rms > 1e-6 || meters.peak > 1e-6 || meters.node_meters.is_some();
                if active_signal || last_meters_nonzero {
                    server.broadcast_meters(meters);
                    last_meters_nonzero = active_signal;
                }
            }
        }
    }

    // Explicit teardown: dropping `remote_ui` and `session` closes every HTTP,
    // WebSocket, UDP, and OSCQuery socket, joins all threads, and disables Link.
    drop(remote_ui);
    drop(session);
    shared.link_transport.clear();
    shared.remote_clients.store(0, Ordering::Release);
}

#[allow(clippy::too_many_arguments)]
fn adopt_catalog(
    session: &mut ServiceSession,
    remote_ui: Option<&RemoteUiServer>,
    product_name: &'static str,
    config: &NetworkConfig,
    shared: &NetworkShared,
    next_catalog: Arc<ParamCatalog>,
    catalog: &mut Arc<ParamCatalog>,
    fallback_values: &mut Vec<f32>,
    last_published_values: &mut Vec<f32>,
    last_feedback_values: &mut Vec<f32>,
    last_remote_values: &mut Vec<f32>,
    pending_inbound_until: &mut Vec<Option<(f32, Instant)>>,
) {
    *catalog = next_catalog;
    *fallback_values = catalog.params.iter().map(|p| p.initial).collect();
    *pending_inbound_until = vec![None; catalog.params.len()];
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
    if let Ok(mut status) = shared.status.lock() {
        status.param_count = catalog.params.len();
    }
    if let Some(server) = remote_ui {
        let snap = catalog.remote_snapshot(
            product_name,
            &current,
            Some(shared.snapshot_remote_meters()),
            shared.quality_status_json(),
            shared.status_with_live_clients().to_json(),
        );
        server.update_snapshot(snap);
    }
    *last_published_values = current.clone();
    *last_feedback_values = current.clone();
    *last_remote_values = current;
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpStream;

    fn test_bridge_with_cutoff() -> (NetworkBridge, ParamCatalog, Arc<ValueBank>) {
        let values = Arc::new(ValueBank::new([0.5, 0.0, 0.0, 0.0]));
        let param = MappedParameter {
            path: "/cutoff".into(),
            label: "Cutoff".into(),
            unit: "Hz".into(),
            group: "Filter".into(),
            slot: Some(0),
            node: 1,
            local_id: 0,
            min: 20.0,
            max: 20_000.0,
            discrete: false,
            initial: 1000.0,
        };
        let mut by_path = HashMap::new();
        by_path.insert("/cutoff".into(), 0);
        let catalog = ParamCatalog {
            params: vec![param],
            by_path,
            values: Arc::clone(&values),
            presentation: None,
        };
        let catalog2 = ParamCatalog {
            params: catalog.params.clone(),
            by_path: catalog.by_path.clone(),
            values: Arc::clone(&values),
            presentation: None,
        };
        let bridge = NetworkBridge::new(
            "TestPlugin",
            "arts.shamanic.test.plugin",
            catalog,
            Arc::new(NodeMetersMailbox::default()),
            Arc::new(AtomicU8::new(0)),
            Arc::new(AtomicBool::new(false)),
            Arc::new(AtomicU8::new(0)),
            Arc::new(CpuTelemetry::new()),
            Arc::new(ArrayQueue::new(128)),
            Arc::new(ArrayQueue::new(256)),
        );
        (bridge, catalog2, values)
    }

    #[test]
    fn sticky_remote_port_and_token_survive_disable_enable_and_mcp_sets_controls() {
        let (bridge, cat1, values) = test_bridge_with_cutoff();
        let cat2 = ParamCatalog {
            params: cat1.params.clone(),
            by_path: cat1.by_path.clone(),
            values: Arc::clone(&values),
            presentation: None,
        };
        let cat3 = ParamCatalog {
            params: cat1.params.clone(),
            by_path: cat1.by_path.clone(),
            values: Arc::clone(&values),
            presentation: None,
        };

        let st1 = bridge.configure(
            NetworkConfig {
                remote_ui_enabled: true,
                mcp_enabled: true,
                ..NetworkConfig::default()
            },
            cat1,
        );
        assert!(st1.active, "{st1:?}");
        assert!(st1.remote_ui_enabled);
        assert!(st1.mcp_enabled);
        let url1 = st1.remote_ui_url.clone().expect("remote url");
        let mcp_url = st1.mcp_url.clone().expect("mcp url");
        let mcp_port: u16 = mcp_url
            .trim_start_matches("http://")
            .split('/')
            .next()
            .unwrap()
            .rsplit_once(':')
            .unwrap()
            .1
            .parse()
            .unwrap();

        // Call POST /mcp set_controls on the native plugin MCP server.
        let body = r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"set_controls","arguments":{"controls":{"/cutoff":5000}}}}"#;
        let mut stream = TcpStream::connect(("127.0.0.1", mcp_port)).unwrap();
        let req = format!(
            "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:{mcp_port}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        stream.write_all(req.as_bytes()).unwrap();
        let mut resp = String::new();
        stream.read_to_string(&mut resp).unwrap();
        assert!(resp.contains("200 OK"), "{resp}");
        assert!(resp.contains("\"isError\":false"), "{resp}");
        let expected_norm = ((5000.0 - 20.0) / (20_000.0 - 20.0)) as f32;
        assert!((values.read_slot(0) - expected_norm).abs() < 1e-4);

        // Disable then re-enable: Remote UI MUST preserve the exact same sticky port & session token!
        let st_off = bridge.configure(NetworkConfig::default(), cat2);
        assert!(!st_off.active);
        let st2 = bridge.configure(
            NetworkConfig {
                remote_ui_enabled: true,
                ..NetworkConfig::default()
            },
            cat3,
        );
        assert_eq!(st2.remote_ui_url.as_deref(), Some(url1.as_str()));
    }

    #[test]
    fn ephemeral_multi_instance_session_registry_publishes_and_prunes_cleanly() {
        let dir = std::env::temp_dir().join(format!(
            "manifold-network-session-reg-{}-{}",
            std::process::id(),
            manifold_services::session_registry::now_epoch_ms()
        ));
        let reg_path = dir.join("instances.json");
        // SAFETY: isolated test temp path; restored before returning.
        unsafe {
            std::env::set_var("MANIFOLD_SESSION_REGISTRY_PATH", &reg_path);
        }

        let (b1, c1, _v1) = test_bridge_with_cutoff();
        let (b2, c2, _v2) = test_bridge_with_cutoff();
        let c1_off = ParamCatalog {
            params: c1.params.clone(),
            by_path: c1.by_path.clone(),
            values: Arc::clone(&c1.values),
            presentation: None,
        };

        let st1 = b1.configure(
            NetworkConfig {
                osc_enabled: true,
                osc_query_enabled: true,
                remote_ui_enabled: true,
                ephemeral_ports: true,
                label: Some("Track 1 Lead".into()),
                ..NetworkConfig::default()
            },
            c1,
        );
        let st2 = b2.configure(
            NetworkConfig {
                osc_enabled: true,
                osc_query_enabled: true,
                remote_ui_enabled: true,
                ephemeral_ports: true,
                label: Some("Track 2 Bass".into()),
                ..NetworkConfig::default()
            },
            c2,
        );
        assert!(st1.active && st2.active);
        assert_ne!(st1.remote_ui_url, st2.remote_ui_url);
        assert_ne!(st1.osc_port, st2.osc_port);

        let id1 = st1.session_instance_id.clone().expect("session id 1");
        let id2 = st2.session_instance_id.clone().expect("session id 2");
        let ours = |list: Vec<manifold_services::SessionInstanceRecord>| {
            list.into_iter()
                .filter(|r| r.instance_id == id1 || r.instance_id == id2)
                .collect::<Vec<_>>()
        };

        let listed = ours(manifold_services::list_session_instances());
        assert_eq!(listed.len(), 2, "expected 2 live instances, got {listed:?}");
        assert!(listed.iter().any(|r| {
            r.instance_id == id1
                && r.label == "Track 1 Lead"
                && r.product_id == "arts.shamanic.test.plugin"
                && r.param_count == 1
        }));
        assert!(listed.iter().any(|r| {
            r.instance_id == id2
                && r.label == "Track 2 Bass"
                && r.osc_query_url.is_some()
                && r.remote_ws_url.is_some()
        }));

        // Disabling b1 prunes only b1; dropping b2 prunes b2.
        let _ = b1.configure(NetworkConfig::default(), c1_off);
        let after_disable = ours(manifold_services::list_session_instances());
        assert_eq!(after_disable.len(), 1);
        assert_eq!(after_disable[0].instance_id, id2);
        assert_eq!(after_disable[0].label, "Track 2 Bass");

        drop(b2);
        let after_drop = ours(manifold_services::list_session_instances());
        assert!(
            after_drop.is_empty(),
            "expected empty registry after drop, got {after_drop:?}"
        );

        unsafe {
            std::env::remove_var("MANIFOLD_SESSION_REGISTRY_PATH");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
