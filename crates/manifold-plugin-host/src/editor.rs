//! Shared editor companion plumbing for the CLAP and VST3 graph editors.
//!
//! Both formats show the same editor protocol through one of two backends
//! (see [`EditorBackend`]):
//! - **Native** (Linux): exported products with the standard Manifold face
//!   draw `manifold_ui::ProjectView` straight into the host window through
//!   `manifold-native-gui`, in-process, with no WebView or companion binary.
//! - **WebView**: authored `webView` faces, creator mode and the Studio graph
//!   editor. On Linux an isolated `manifold-editor` child speaks
//!   newline-delimited JSON over stdin/stdout; on macOS/Windows an embedded
//!   `manifold_editor::NativeView` speaks the same messages.
//!
//! Both backends' outbound lines go through the same [`EditorInbox`]
//! validation, so the format crates cannot tell them apart. Everything protocol-shaped lives here: request
//! decoding and validation, chunked project import assembly, the outbound
//! command vocabulary, the editor session, creator-edit tracking and bundle
//! path checks. Format crates keep only their ABI glue (CLAP `clap_plugin_gui`
//! and host callbacks, VST3 `IPlugView`/`ITimerHandler`) and decide on which
//! thread each decoded request is applied.

use std::io::{BufRead, Read};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use base64::Engine;
use manifold_core::custom_node::QualityMode;
use manifold_native::parameters::HOST_SLOT_BASE;
use serde_json::{Value, json};

use crate::network::{NetworkConfig, NetworkStatus};

/// Default editor size for WebView/Studio; native egui faces auto-fit height
/// via [`preferred_size`] and support dynamic resizing + HiDPI scaling.
pub const WIDTH: u32 = 800;
pub const HEIGHT: u32 = 600;
pub const MIN_WIDTH: u32 = 320;
pub const MIN_HEIGHT: u32 = 160;
pub const MAX_WIDTH: u32 = 2560;
pub const MAX_HEIGHT: u32 = 1600;

fn estimate_node_height(item: &Value) -> u32 {
    let k = item["type"].as_str().unwrap_or("");
    let w = item["widget"].as_str().unwrap_or("");
    match k {
        "group" => {
            let head: u32 = if item["label"].as_str().unwrap_or("").is_empty() {
                18
            } else {
                38
            };
            let children = item["children"]
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or(&[]);
            let cols = item["columns"].as_u64().unwrap_or(1).max(1) as usize;
            let body: u32 = if cols > 1 {
                children
                    .chunks(cols)
                    .map(|row| row.iter().map(estimate_node_height).max().unwrap_or(0) + 6)
                    .sum()
            } else {
                children.iter().map(|c| estimate_node_height(c) + 6).sum()
            };
            head + body
        }
        "row" => {
            let children = item["children"]
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or(&[]);
            children
                .iter()
                .map(estimate_node_height)
                .max()
                .unwrap_or(30)
                + 6
        }
        "column" => {
            let children = item["children"]
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or(&[]);
            children.iter().map(|c| estimate_node_height(c) + 6).sum()
        }
        "grid" => {
            let cols = item["columns"].as_u64().unwrap_or(2).max(1) as usize;
            let children = item["children"]
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or(&[]);
            children
                .chunks(cols)
                .map(|row| row.iter().map(estimate_node_height).max().unwrap_or(0) + 6)
                .sum()
        }
        "tabs" => {
            let tabs = item["tabs"].as_array().map(Vec::as_slice).unwrap_or(&[]);
            let max_tab: u32 = tabs
                .iter()
                .map(|t| {
                    t["children"]
                        .as_array()
                        .map(|ch| ch.iter().map(|c| estimate_node_height(c) + 6).sum())
                        .unwrap_or(0)
                })
                .max()
                .unwrap_or(80);
            36 + max_tab
        }
        "filter-response" | "filterResponse" => 200,
        "adsr" => item["height"].as_u64().unwrap_or(132) as u32 + 6,
        "eq" => item["height"].as_u64().unwrap_or(168) as u32 + 6,
        "spatial-panner" => item["height"].as_u64().unwrap_or(176) as u32 + 6,
        "step-grid" => item["height"].as_u64().unwrap_or(144) as u32 + 6,
        "scope" | "spectrum" | "loudness" => item["height"].as_u64().unwrap_or(124) as u32 + 6,
        "vectorscope" => item["height"].as_u64().unwrap_or(136) as u32 + 6,
        "xypad" => item["height"].as_u64().unwrap_or(132) as u32 + 6,
        "curve" => item["height"].as_u64().unwrap_or(108) as u32 + 6,
        "keyboard" => 130,
        "chord-pads" => 110,
        "button" => item["height"].as_u64().unwrap_or(28) as u32 + 4,
        "meter" => item["height"].as_u64().unwrap_or(22) as u32,
        "label" => 22,
        _ if w == "fader" => item["height"].as_u64().unwrap_or(148) as u32 + 6,
        _ if w == "knob" || w == "encoder" => 78,
        _ if w == "numberbox" => 40,
        _ => 30,
    }
}

/// Estimate logical `(width, height)` for a `presentation.view` array laid out
/// by `manifold_ui::ProjectView::draw` (compositional trees or 2-column cards).
pub fn estimate_view_size(view: &[Value], has_header: bool) -> (u32, u32) {
    let header: u32 = if has_header { 42 } else { 24 };
    let is_container = |k: &str| matches!(k, "group" | "row" | "column" | "grid" | "tabs");
    if view
        .iter()
        .any(|c| is_container(c["type"].as_str().unwrap_or("")))
    {
        let is_full = |c: &Value| {
            let k = c["type"].as_str().unwrap_or("");
            c["span"].as_str() == Some("full")
                || c["span"].as_u64() == Some(2)
                || matches!(
                    k,
                    "row" | "column" | "grid" | "tabs" | "keyboard" | "chord-pads"
                )
        };
        let mut total: u32 = header + 24;
        let mut idx = 0usize;
        let mut wide = false;
        while idx < view.len() {
            let cur = &view[idx];
            if cur["type"].as_str() == Some("group") && !is_full(cur) {
                let mut pair_end = idx + 1;
                if pair_end < view.len()
                    && view[pair_end]["type"].as_str() == Some("group")
                    && !is_full(&view[pair_end])
                {
                    pair_end += 1;
                    wide = true;
                }
                let row_h = view[idx..pair_end]
                    .iter()
                    .map(estimate_node_height)
                    .max()
                    .unwrap_or(80);
                total += row_h + 10;
                idx = pair_end;
            } else {
                if matches!(cur["type"].as_str(), Some("row" | "grid" | "tabs")) {
                    wide = true;
                }
                total += estimate_node_height(cur) + 10;
                idx += 1;
            }
        }
        let width = if wide || view.len() >= 3 { 860 } else { 640 };
        return (width, total.clamp(280, 980));
    }
    let is_monitor = |k: &str| {
        matches!(
            k,
            "curve" | "scope" | "spectrum" | "vectorscope" | "loudness"
        )
    };
    let is_deck = |k: &str| matches!(k, "keyboard" | "chord-pads");

    let monitors: Vec<&Value> = view
        .iter()
        .filter(|item| is_monitor(item["type"].as_str().unwrap_or("")))
        .collect();
    let decks: Vec<&Value> = view
        .iter()
        .filter(|item| is_deck(item["type"].as_str().unwrap_or("")))
        .collect();

    let mut groups = Vec::<String>::new();
    for item in view {
        let k = item["type"].as_str().unwrap_or("");
        if !is_monitor(k) && !is_deck(k) {
            let g = item["group"].as_str().unwrap_or("").to_owned();
            if !groups.contains(&g) {
                groups.push(g);
            }
        }
    }

    let item_height = |item: &Value| -> u32 {
        let k = item["type"].as_str().unwrap_or("");
        let w = item["widget"].as_str().unwrap_or("");
        match k {
            "filter-response" | "filterResponse" => 200,
            "adsr" => item["height"].as_u64().unwrap_or(114) as u32 + 6,
            "xypad" => item["height"].as_u64().unwrap_or(188) as u32 + 6,
            "meter" => 22,
            "label" => 26,
            _ if w == "numberbox" => 40,
            _ => 30,
        }
    };

    let group_height = |group: &str| -> u32 {
        let items: Vec<&Value> = view
            .iter()
            .filter(|item| {
                let k = item["type"].as_str().unwrap_or("");
                !is_monitor(k) && !is_deck(k) && item["group"].as_str().unwrap_or("") == group
            })
            .collect();
        let mut h: u32 = if group.is_empty() { 16 } else { 38 };
        let mut i = 0;
        while i < items.len() {
            if items[i]["widget"].as_str() == Some("knob") {
                let start = i;
                while i < items.len() && items[i]["widget"].as_str() == Some("knob") {
                    i += 1;
                }
                let knob_rows = ((i - start) as u32).div_ceil(4);
                h += knob_rows * 82;
            } else {
                h += item_height(items[i]);
                i += 1;
            }
        }
        h
    };

    let mut total: u32 = header + 16;
    if !monitors.is_empty() {
        let mon_rows = (monitors.len() as u32).div_ceil(2);
        let mon_h = monitors
            .iter()
            .filter_map(|m| m["height"].as_u64())
            .max()
            .unwrap_or(108) as u32;
        total += mon_rows * (mon_h + 10);
    }
    if groups.len() <= 1 {
        if let Some(g) = groups.first() {
            total += group_height(g) + 8;
        }
    } else {
        for pair in groups.chunks(2) {
            let row_h = pair.iter().map(|g| group_height(g)).max().unwrap_or(0);
            total += row_h + 10;
        }
    }
    for deck in &decks {
        total += match deck["type"].as_str().unwrap_or("") {
            "chord-pads" => 122,
            "keyboard" => 176,
            _ => 110,
        };
    }

    let wide = groups.len() >= 2 || monitors.len() >= 2 || !decks.is_empty();
    let width = if wide { 780 } else { 560 };
    (width, total.clamp(220, 960))
}

/// Compute a content-fitted initial logical `(width, height)` for an exported
/// native egui face, or the authored `presentation.webView.{width,height}`
/// dimensions (clamped to `MIN..MAX`, falling back to `WIDTH x HEIGHT`) for
/// WebView faces.
pub fn preferred_size(editor_json: &[u8], native: bool) -> (u32, u32) {
    if editor_json.is_empty() {
        return (WIDTH, HEIGHT);
    }
    let Ok(device) = serde_json::from_slice::<Value>(editor_json) else {
        return (WIDTH, HEIGHT);
    };
    if !native {
        let wv = &device["presentation"]["webView"];
        if wv.is_object() {
            let w = wv["width"]
                .as_f64()
                .filter(|v| v.is_finite() && *v > 0.0)
                .map(|v| (v.round() as u32).clamp(MIN_WIDTH, MAX_WIDTH))
                .unwrap_or(WIDTH);
            let h = wv["height"]
                .as_f64()
                .filter(|v| v.is_finite() && *v > 0.0)
                .map(|v| (v.round() as u32).clamp(MIN_HEIGHT, MAX_HEIGHT))
                .unwrap_or(HEIGHT);
            return (w, h);
        }
        return (WIDTH, HEIGHT);
    }
    if let Some(view) = device["presentation"]["view"].as_array() {
        return estimate_view_size(view, true);
    }
    let count = device["endpoints"]
        .as_array()
        .map(|eps| eps.len() as u32)
        .unwrap_or(6);
    (560, (66 + count * 30 + 24).clamp(220, 720))
}

fn gcd_u32(mut a: u32, mut b: u32) -> u32 {
    while b != 0 {
        let r = a % b;
        a = b;
        b = r;
    }
    a.max(1)
}

/// Host-agnostic window resize policy shared by CLAP (`can_resize` /
/// `get_resize_hints` / `adjust_size` / `set_size`) and VST3 (`canResize` /
/// `checkSizeConstraint` / `onSize`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EditorResizePolicy {
    pub resizable: bool,
    pub preserve_aspect_ratio: bool,
    pub min_width: u32,
    pub min_height: u32,
    pub max_width: u32,
    pub max_height: u32,
    pub aspect_width: u32,
    pub aspect_height: u32,
}

impl EditorResizePolicy {
    /// Derive resize policy from the embedded editor JSON and active backend.
    pub fn from_editor_json(editor_json: &[u8], native: bool) -> Self {
        let (pref_w, pref_h) = preferred_size(editor_json, native);
        let g = gcd_u32(pref_w, pref_h);
        let mut policy = Self {
            resizable: true,
            preserve_aspect_ratio: false,
            min_width: MIN_WIDTH.min(pref_w),
            min_height: MIN_HEIGHT.min(pref_h),
            max_width: MAX_WIDTH.max(pref_w),
            max_height: MAX_HEIGHT.max(pref_h),
            aspect_width: (pref_w / g).max(1),
            aspect_height: (pref_h / g).max(1),
        };
        if native || editor_json.is_empty() {
            return policy;
        }
        let Ok(device) = serde_json::from_slice::<Value>(editor_json) else {
            return policy;
        };
        let wv = &device["presentation"]["webView"];
        if !wv.is_object() {
            return policy;
        }
        if let Some(resizable) = wv["resizable"].as_bool() {
            policy.resizable = resizable;
        }
        if let Some(preserve) = wv["preserveAspectRatio"].as_bool() {
            policy.preserve_aspect_ratio = preserve;
        }
        if let Some(min_w) = wv["minWidth"]
            .as_f64()
            .filter(|v| v.is_finite() && *v > 0.0)
            .map(|v| (v.round() as u32).clamp(MIN_WIDTH, MAX_WIDTH))
        {
            policy.min_width = min_w.min(pref_w);
        }
        if let Some(min_h) = wv["minHeight"]
            .as_f64()
            .filter(|v| v.is_finite() && *v > 0.0)
            .map(|v| (v.round() as u32).clamp(MIN_HEIGHT, MAX_HEIGHT))
        {
            policy.min_height = min_h.min(pref_h);
        }
        if let Some(max_w) = wv["maxWidth"]
            .as_f64()
            .filter(|v| v.is_finite() && *v > 0.0)
            .map(|v| (v.round() as u32).clamp(MIN_WIDTH, MAX_WIDTH))
        {
            policy.max_width = max_w.max(pref_w);
        }
        if let Some(max_h) = wv["maxHeight"]
            .as_f64()
            .filter(|v| v.is_finite() && *v > 0.0)
            .map(|v| (v.round() as u32).clamp(MIN_HEIGHT, MAX_HEIGHT))
        {
            policy.max_height = max_h.max(pref_h);
        }
        policy
    }

    /// True when `size` satisfies bounds (and rounded aspect ratio when locked).
    pub fn is_valid_size(self, size: (u32, u32)) -> bool {
        let (w, h) = size;
        if w < self.min_width || w > self.max_width || h < self.min_height || h > self.max_height {
            return false;
        }
        if !self.preserve_aspect_ratio {
            return true;
        }
        let ratio = f64::from(self.aspect_width.max(1)) / f64::from(self.aspect_height.max(1));
        let h_from_w = (f64::from(w) / ratio).round() as u32;
        let w_from_h = (f64::from(h) * ratio).round() as u32;
        h == h_from_w || w == w_from_h
    }

    /// Constrain a host-proposed `(width, height)` against `current`.
    /// Strictly idempotent under integer rounding: any already-valid rounded
    /// pair is returned verbatim. When `preserve_aspect_ratio` is enabled,
    /// single-edge horizontal or vertical drags drive the opposite axis cleanly.
    pub fn constrain_size(self, current: (u32, u32), proposed: (u32, u32)) -> (u32, u32) {
        if !self.resizable {
            return current;
        }
        let (prop_w, prop_h) = proposed;
        if !self.preserve_aspect_ratio {
            return (
                prop_w.clamp(self.min_width, self.max_width),
                prop_h.clamp(self.min_height, self.max_height),
            );
        }
        if self.is_valid_size(proposed) {
            return proposed;
        }
        let ratio = f64::from(self.aspect_width.max(1)) / f64::from(self.aspect_height.max(1));
        let from_width = |raw_w: u32| -> (u32, u32) {
            let mut w = raw_w.clamp(self.min_width, self.max_width);
            let mut h = (f64::from(w) / ratio).round() as u32;
            if h < self.min_height {
                h = self.min_height;
                w = (f64::from(h) * ratio)
                    .round()
                    .clamp(f64::from(self.min_width), f64::from(self.max_width))
                    as u32;
            } else if h > self.max_height {
                h = self.max_height;
                w = (f64::from(h) * ratio)
                    .round()
                    .clamp(f64::from(self.min_width), f64::from(self.max_width))
                    as u32;
            }
            (w, h)
        };
        let from_height = |raw_h: u32| -> (u32, u32) {
            let mut h = raw_h.clamp(self.min_height, self.max_height);
            let mut w = (f64::from(h) * ratio).round() as u32;
            if w < self.min_width {
                w = self.min_width;
                h = (f64::from(w) / ratio)
                    .round()
                    .clamp(f64::from(self.min_height), f64::from(self.max_height))
                    as u32;
            } else if w > self.max_width {
                w = self.max_width;
                h = (f64::from(w) / ratio)
                    .round()
                    .clamp(f64::from(self.min_height), f64::from(self.max_height))
                    as u32;
            }
            (w, h)
        };

        let (cur_w, cur_h) = current;
        let dw = prop_w.abs_diff(cur_w);
        let dh = prop_h.abs_diff(cur_h);
        if dw == 0 && dh == 0 {
            return from_width(cur_w);
        }
        if dw > 0 && dh == 0 {
            return from_width(prop_w);
        }
        if dh > 0 && dw == 0 {
            return from_height(prop_h);
        }
        let rel_w = dw as f64 / cur_w.max(1) as f64;
        let rel_h = dh as f64 / cur_h.max(1) as f64;
        if rel_w >= rel_h {
            from_width(prop_w)
        } else {
            from_height(prop_h)
        }
    }
}

/// Resolve the resize policy for the given editor metadata and backend.
pub fn resize_policy(editor_json: &[u8], native: bool) -> EditorResizePolicy {
    EditorResizePolicy::from_editor_json(editor_json, native)
}
/// Linux companion executable, installed next to the plug-in module.
pub const CHILD_EDITOR_BINARY: &str = "manifold-editor";

const PROTOCOL_VERSION: u64 = 1;
/// Lines above this are dropped unless they carry a creator request, whose
/// command payload may legitimately be large.
const MAX_LINE: usize = 4096;
/// Base64 text per `import-chunk` / `resource-chunk`; the editor sends 2 KiB raw slices.
const MAX_CHUNK: usize = 3000;
const MAX_PORT_NAME: usize = 32;
const MAX_MOD_STRING: usize = 128;
const MAX_RESOURCE_NODES: usize = 64;
const MAX_RESOURCE_META_FLOATS: usize = 256;
/// 16 MiB = 4M f32 samples (covers 256-frame x 2048-sample wavetables or ~40s stereo PCM).
const MAX_RESOURCE_DATA_BYTES: usize = 16 * 1024 * 1024;
const MAX_EDITOR_META_BYTES: usize = 512 * 1024;
/// Maximum allowed project import payload size accepted over the editor protocol (16 MiB).
const MAX_IMPORT_BYTES: usize = 16 * 1024 * 1024;
/// Initial preallocation ceiling for chunked transfers so a declared length cannot trigger OOM.
const INITIAL_ASSEMBLY_CAPACITY: usize = 64 * 1024;
const MAX_IMPORT_NAME: usize = 256;
const MAX_NODE_CMD_NODES: usize = 64;
const MAX_NODE_CMD_ARGS: usize = 64;

pub const SHOW_COMMAND: &str = "{\"kind\":\"show\"}";
pub const HIDE_COMMAND: &str = "{\"kind\":\"hide\"}";
#[cfg(target_os = "linux")]
const QUIT_COMMAND: &str = "{\"kind\":\"quit\"}";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GestureKind {
    Begin,
    Value,
    End,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CaptureLength {
    Bars(f64),
    Seconds(f64),
}

#[derive(Debug, PartialEq)]
pub struct ProjectImport {
    pub name: String,
    pub bytes: Vec<u8>,
}

/// Validated live modulation route edit decoded from editor IPC or VST3 peer messages.
#[derive(Clone, Debug, PartialEq)]
pub struct ModRouteEdit {
    pub slot: u32,
    pub active: bool,
    pub bypass: bool,
    pub bipolar: bool,
    pub stereo: bool,
    pub src_slot: u32,
    pub dst_node: u32,
    pub dst_param: u32,
    pub amount: f32,
    pub power: f32,
    /// `0` = linear, `1` = log.
    pub scale: u8,
    pub min: f32,
    pub max: f32,
    pub aux_src_slot: Option<u32>,
    pub aux_amount: f32,
    pub id: Option<String>,
    pub src_key: Option<String>,
    pub dst_path: Option<String>,
}

impl ModRouteEdit {
    pub fn from_json(value: &Value) -> Option<Self> {
        let slot = value["slot"]
            .as_u64()
            .and_then(|v| u32::try_from(v).ok())
            .filter(|&v| (v as usize) < manifold_core::graph::MAX_MOD_ROUTES)?;
        let src_slot = value["srcSlot"]
            .as_u64()
            .and_then(|v| u32::try_from(v).ok())
            .filter(|&v| (v as usize) < manifold_core::graph::MAX_MOD_SOURCES)?;
        let dst_node = node_id(&value["dstNodeId"])?;
        let dst_param = value["dstParamId"]
            .as_u64()
            .and_then(|v| u32::try_from(v).ok())?;
        let amount = value["amount"]
            .as_f64()
            .filter(|v| v.is_finite() && (-4.0..=4.0).contains(v))? as f32;
        let active = value.get("active").and_then(Value::as_bool).unwrap_or(true);
        let bypass = value
            .get("bypass")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let bipolar = value
            .get("bipolar")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let stereo = value
            .get("stereo")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let power = match value.get("power") {
            None | Some(Value::Null) => 0.0,
            Some(v) => {
                v.as_f64()
                    .filter(|x| x.is_finite() && (-4.0..=4.0).contains(x))? as f32
            }
        };
        let scale = match value.get("scale") {
            None | Some(Value::Null) => 0,
            Some(Value::String(s)) => match s.as_str() {
                "linear" => 0,
                "log" => 1,
                _ => return None,
            },
            Some(v) => match v.as_u64()? {
                0 => 0,
                1 => 1,
                _ => return None,
            },
        };
        let min = match value.get("min") {
            None | Some(Value::Null) => 0.0,
            Some(v) => v.as_f64().filter(|x| x.is_finite())? as f32,
        };
        let max = match value.get("max") {
            None | Some(Value::Null) => 1.0,
            Some(v) => v.as_f64().filter(|x| x.is_finite())? as f32,
        };
        let aux_src_slot = match value.get("auxSrcSlot") {
            None | Some(Value::Null) => None,
            Some(v) => Some(
                v.as_u64()
                    .and_then(|x| u32::try_from(x).ok())
                    .filter(|&x| (x as usize) < manifold_core::graph::MAX_MOD_SOURCES)?,
            ),
        };
        let aux_amount = match value.get("auxAmount") {
            None | Some(Value::Null) => 1.0,
            Some(v) => {
                v.as_f64()
                    .filter(|x| x.is_finite() && (-4.0..=4.0).contains(x))? as f32
            }
        };
        let opt_str = |key: &str| -> Option<Option<String>> {
            match value.get(key) {
                None | Some(Value::Null) => Some(None),
                Some(v) => v
                    .as_str()
                    .filter(|s| s.len() <= MAX_MOD_STRING)
                    .map(|s| Some(s.to_owned())),
            }
        };
        let id = opt_str("id")?;
        let src_key = opt_str("srcKey")?;
        let dst_path = opt_str("dstPath")?;
        Some(Self {
            slot,
            active,
            bypass,
            bipolar,
            stereo,
            src_slot,
            dst_node,
            dst_param,
            amount,
            power,
            scale,
            min,
            max,
            aux_src_slot,
            aux_amount,
            id,
            src_key,
            dst_path,
        })
    }

    pub fn to_command_args(&self) -> [f32; 12] {
        let spec = manifold_core::graph::ModRouteSpec {
            slot: self.slot as usize,
            active: self.active,
            bypass: self.bypass,
            bipolar: self.bipolar,
            stereo: self.stereo,
            src_slot: self.src_slot as usize,
            dst_node: u64::from(self.dst_node),
            dst_param: self.dst_param,
            amount: self.amount,
            power: self.power,
            scale: if self.scale == 1 {
                manifold_core::graph::ModScale::Log
            } else {
                manifold_core::graph::ModScale::Linear
            },
            min: self.min,
            max: self.max,
            aux_src_slot: self.aux_src_slot.map(|s| s as usize),
            aux_amount: self.aux_amount,
        };
        spec.to_command_args()
    }

    pub fn to_json(&self) -> Value {
        let mut map = serde_json::Map::new();
        map.insert("slot".into(), json!(self.slot));
        map.insert("srcSlot".into(), json!(self.src_slot));
        map.insert("dstNodeId".into(), json!(self.dst_node));
        map.insert("dstParamId".into(), json!(self.dst_param));
        map.insert("amount".into(), json!(self.amount));
        map.insert("active".into(), json!(self.active));
        map.insert("bypass".into(), json!(self.bypass));
        map.insert("bipolar".into(), json!(self.bipolar));
        map.insert("stereo".into(), json!(self.stereo));
        map.insert("power".into(), json!(self.power));
        map.insert(
            "scale".into(),
            json!(if self.scale == 1 { "log" } else { "linear" }),
        );
        map.insert("min".into(), json!(self.min));
        map.insert("max".into(), json!(self.max));
        if let Some(aux) = self.aux_src_slot {
            map.insert("auxSrcSlot".into(), json!(aux));
            map.insert("auxAmount".into(), json!(self.aux_amount));
        }
        if let Some(id) = &self.id {
            map.insert("id".into(), json!(id));
        }
        if let Some(src_key) = &self.src_key {
            map.insert("srcKey".into(), json!(src_key));
        }
        if let Some(dst_path) = &self.dst_path {
            map.insert("dstPath".into(), json!(dst_path));
        }
        Value::Object(map)
    }
}

/// Validated chunked custom node resource payload (`manifold-node-v1` `receive_resource`).
#[derive(Clone, Debug, PartialEq)]
pub struct NodeResourceUpload {
    pub node_ids: Vec<u32>,
    pub slot: u32,
    pub kind: u32,
    pub meta: Vec<f32>,
    pub data: Vec<f32>,
    /// Optional off-audio opaque editor metadata persisted alongside the resource
    /// (for example `MorphBank` site IDs, names, colors, and patch identity). Never
    /// sent to or touched by the real-time audio thread.
    pub editor_meta: Option<Value>,
}

impl NodeResourceUpload {
    /// Compact little-endian binary encoding for VST3 `IConnectionPoint` transfer.
    pub fn encode_binary(&self) -> Vec<u8> {
        let editor_meta_bytes = self
            .editor_meta
            .as_ref()
            .and_then(|v| serde_json::to_vec(v).ok())
            .filter(|b| b.len() <= MAX_EDITOR_META_BYTES);
        let extra = editor_meta_bytes.as_ref().map_or(0, |b| 4 + b.len());
        let total = 4 * (5 + self.node_ids.len() + self.meta.len() + self.data.len()) + extra;
        let mut out = Vec::with_capacity(total);
        out.extend_from_slice(&(self.node_ids.len() as u32).to_le_bytes());
        for &id in &self.node_ids {
            out.extend_from_slice(&id.to_le_bytes());
        }
        out.extend_from_slice(&self.slot.to_le_bytes());
        out.extend_from_slice(&self.kind.to_le_bytes());
        out.extend_from_slice(&(self.meta.len() as u32).to_le_bytes());
        for &v in &self.meta {
            out.extend_from_slice(&v.to_le_bytes());
        }
        out.extend_from_slice(&(self.data.len() as u32).to_le_bytes());
        for &v in &self.data {
            out.extend_from_slice(&v.to_le_bytes());
        }
        if let Some(meta_bytes) = editor_meta_bytes {
            out.extend_from_slice(&(meta_bytes.len() as u32).to_le_bytes());
            out.extend_from_slice(&meta_bytes);
        }
        out
    }

    pub fn decode_binary(bytes: &[u8]) -> Option<Self> {
        let mut cursor = 0usize;
        let read_u32 = |cur: &mut usize| -> Option<u32> {
            let slice = bytes.get(*cur..*cur + 4)?;
            *cur += 4;
            Some(u32::from_le_bytes(slice.try_into().ok()?))
        };
        let node_count = read_u32(&mut cursor)? as usize;
        if node_count == 0 || node_count > MAX_RESOURCE_NODES {
            return None;
        }
        let mut node_ids = Vec::with_capacity(node_count);
        for _ in 0..node_count {
            node_ids.push(read_u32(&mut cursor)?);
        }
        let slot = read_u32(&mut cursor)?;
        let kind = read_u32(&mut cursor)?;
        let allows_graph_node = slot == 0 && kind == manifold_core::resource::MORPH_BANK;
        if node_ids.iter().any(|&id| id == 0 && !allows_graph_node) {
            return None;
        }
        let meta_len = read_u32(&mut cursor)? as usize;
        if meta_len > MAX_RESOURCE_META_FLOATS {
            return None;
        }
        let mut meta = Vec::with_capacity(meta_len);
        for _ in 0..meta_len {
            let v = f32::from_bits(read_u32(&mut cursor)?);
            if !v.is_finite() {
                return None;
            }
            meta.push(v);
        }
        let data_len = read_u32(&mut cursor)? as usize;
        if data_len.saturating_mul(4) > MAX_RESOURCE_DATA_BYTES {
            return None;
        }
        let mut data = Vec::with_capacity(data_len);
        for _ in 0..data_len {
            let v = f32::from_bits(read_u32(&mut cursor)?);
            if !v.is_finite() {
                return None;
            }
            data.push(v);
        }
        let editor_meta = if cursor == bytes.len() {
            None
        } else {
            let meta_json_len = read_u32(&mut cursor)? as usize;
            if meta_json_len == 0 || meta_json_len > MAX_EDITOR_META_BYTES {
                return None;
            }
            let slice = bytes.get(cursor..cursor + meta_json_len)?;
            cursor += meta_json_len;
            if cursor != bytes.len() {
                return None;
            }
            Some(serde_json::from_slice(slice).ok()?)
        };
        Some(Self {
            node_ids,
            slot,
            kind,
            meta,
            data,
            editor_meta,
        })
    }
}

/// One validated request from the editor. Ids, ports and values are already
/// range-checked; what remains is for the format to apply.
#[derive(Debug, PartialEq)]
pub enum EditorRequest {
    Ready,
    Creator {
        id: u64,
        command: Value,
    },
    /// A finished import, or the reason the transfer was abandoned.
    Import(Result<ProjectImport, &'static str>),
    Assign {
        id: u32,
        slot: u32,
    },
    Route {
        to: u32,
        input: String,
        from: Option<(u32, String)>,
    },
    /// `length` is `None` when the editor named a node but no usable window.
    CaptureStart {
        node: u32,
        length: Option<CaptureLength>,
    },
    CaptureFreeArm {
        node: u32,
    },
    CaptureFreeStop {
        node: u32,
    },
    CaptureFinish {
        instrument: u32,
    },
    /// Host-slot gesture. `value` is normalized `0..=1` for `Value`, else 0.
    Gesture {
        kind: GestureKind,
        id: u32,
        value: f64,
    },
    /// On-screen keyboard or chord-pad MIDI note from the editor.
    MidiNote {
        on: bool,
        note: u8,
        velocity: u8,
    },
    /// Release all held notes from the editor.
    MidiPanic,
    /// Add or update an additive modulation route in the core `ModulationTable`.
    ModRouteSet(Box<ModRouteEdit>),
    /// Remove an additive modulation route slot.
    ModRouteRemove {
        slot: u32,
    },
    /// Clear all additive modulation routes.
    ModRoutesClear,
    /// Apply a declared factory preset by index and/or name.
    PresetApply {
        index: Option<usize>,
        name: Option<String>,
    },
    /// A finished chunked custom-node resource upload, or why the transfer failed.
    ResourceUpload {
        request_id: Option<u64>,
        result: Result<NodeResourceUpload, &'static str>,
    },
    /// Generic `manifold-node-v1` `apply_command` broadcast to one or more nodes.
    NodeCommand {
        node_ids: Vec<u32>,
        op: u32,
        args: Vec<f32>,
    },
    /// Configure or disable the opt-in network/OSC/OSCQuery/Link bridge (`network.configure`).
    NetworkConfigure(NetworkConfig),
    /// Request a fresh opt-in network bridge status snapshot (`network.status`).
    NetworkStatus,
    /// Set the host performance quality mode (`quality.setMode`).
    QualitySetMode(QualityMode),
    /// Persist bounded non-audio UI state (active tab, zoom, drawer layout)
    /// across DAW editor close/reopen (`editor-state`).
    EditorStateSet {
        state: Value,
        merge: bool,
    },
    /// Ask the DAW host to open its native context menu for a host-visible
    /// parameter (VST3 `IComponentHandler3::createContextMenu` / CLAP
    /// `CLAP_EXT_CONTEXT_MENU::popup`) at editor-local coordinates `(x, y)`.
    ParameterContextMenu {
        id: u32,
        x: i32,
        y: i32,
    },
}

/// Maximum serialized byte size for persisted non-audio `editorState`.
pub const MAX_EDITOR_STATE_BYTES: usize = 64 * 1024;

/// Validate and merge (or replace) bounded non-audio `editorState` JSON.
pub fn apply_editor_state_update(
    current: &mut Value,
    next: Value,
    merge: bool,
) -> Result<Value, &'static str> {
    let Some(next_obj) = next.as_object() else {
        return Err("editorState must be a JSON object");
    };
    let mut candidate = if merge {
        current.as_object().cloned().unwrap_or_default()
    } else {
        serde_json::Map::new()
    };
    for (k, v) in next_obj {
        if v.is_null() {
            candidate.remove(k);
        } else {
            candidate.insert(k.clone(), v.clone());
        }
    }
    let candidate_val = Value::Object(candidate);
    let encoded_len = serde_json::to_vec(&candidate_val)
        .map(|b| b.len())
        .unwrap_or(usize::MAX);
    if encoded_len > MAX_EDITOR_STATE_BYTES {
        return Err("editorState exceeds 64 KiB limit");
    }
    *current = candidate_val.clone();
    Ok(candidate_val)
}

/// Decode a `QualityMode` value from editor IPC (`"auto"|"studio"|"live"|"eco"` or `0..=3`).
pub fn parse_quality_mode(value: &Value) -> Option<QualityMode> {
    if let Some(s) = value.as_str() {
        match s.trim().to_ascii_lowercase().as_str() {
            "auto" => Some(QualityMode::Auto),
            "studio" => Some(QualityMode::Studio),
            "live" => Some(QualityMode::Live),
            "eco" => Some(QualityMode::Eco),
            _ => None,
        }
    } else if let Some(n) = value.as_u64() {
        match n {
            0 => Some(QualityMode::Auto),
            1 => Some(QualityMode::Studio),
            2 => Some(QualityMode::Live),
            3 => Some(QualityMode::Eco),
            _ => None,
        }
    } else {
        None
    }
}

/// Format a [`NetworkStatus`] for CLAP/VST3/editor state snapshots.
pub fn network_status_json(status: &NetworkStatus) -> Value {
    status.to_json()
}

struct Assembly {
    name: String,
    expected: usize,
    bytes: Vec<u8>,
}

struct ResourceAssembly {
    request_id: Option<u64>,
    node_ids: Vec<u32>,
    slot: u32,
    kind: u32,
    meta: Vec<f32>,
    expected: usize,
    bytes: Vec<u8>,
    editor_meta_expected: usize,
    editor_meta_bytes: Vec<u8>,
}

/// Decodes editor lines into requests. Holds the in-progress chunked import and
/// chunked node-resource upload, so keep one per editor connection.
#[derive(Default)]
pub struct EditorInbox {
    assembly: Option<Assembly>,
    resource_assembly: Option<ResourceAssembly>,
}

fn node_id(value: &Value) -> Option<u32> {
    value
        .as_u64()
        .and_then(|id| u32::try_from(id).ok())
        .filter(|id| *id > 0)
}

impl EditorInbox {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn decode(&mut self, line: &str) -> Option<EditorRequest> {
        let message = serde_json::from_str::<Value>(line).ok()?;
        if message["version"] != PROTOCOL_VERSION {
            return None;
        }
        let kind = message["kind"].as_str()?;
        let max_line = if kind == "editor-state" || kind == "editor.setState" {
            MAX_EDITOR_STATE_BYTES + 256
        } else {
            MAX_LINE
        };
        if line.len() > max_line && kind != "creator-request" {
            return None;
        }
        match kind {
            "editor-ready" => Some(EditorRequest::Ready),
            "creator-request" => Some(EditorRequest::Creator {
                id: message["id"].as_u64()?,
                command: message["command"].clone(),
            }),
            "import-start" => {
                self.assembly = None;
                let size = message["size"]
                    .as_u64()
                    .and_then(|size| usize::try_from(size).ok())
                    .filter(|size| *size > 0 && *size <= MAX_IMPORT_BYTES);
                let name = message["name"]
                    .as_str()
                    .filter(|name| !name.is_empty() && name.len() <= MAX_IMPORT_NAME);
                match (size, name) {
                    (Some(size), Some(name)) => {
                        self.assembly = Some(Assembly {
                            name: name.to_owned(),
                            expected: size,
                            bytes: Vec::with_capacity(size.min(INITIAL_ASSEMBLY_CAPACITY)),
                        });
                        None
                    }
                    _ => Some(EditorRequest::Import(Err(
                        "invalid project import description",
                    ))),
                }
            }
            "import-chunk" => {
                let current = self.assembly.as_mut()?;
                let decoded = message["data"]
                    .as_str()
                    .filter(|chunk| chunk.len() <= MAX_CHUNK)
                    .and_then(|chunk| base64::engine::general_purpose::STANDARD.decode(chunk).ok());
                let failure = match decoded {
                    None => "invalid project transfer",
                    Some(bytes)
                        if current
                            .bytes
                            .len()
                            .checked_add(bytes.len())
                            .is_some_and(|next| next <= current.expected) =>
                    {
                        current.bytes.extend_from_slice(&bytes);
                        return None;
                    }
                    Some(_) => "project transfer exceeded its size",
                };
                self.assembly = None;
                Some(EditorRequest::Import(Err(failure)))
            }
            "import-end" => {
                let current = self.assembly.take()?;
                Some(EditorRequest::Import(
                    if current.bytes.len() == current.expected {
                        Ok(ProjectImport {
                            name: current.name,
                            bytes: current.bytes,
                        })
                    } else {
                        Err("project transfer incomplete")
                    },
                ))
            }
            "slot-assign" => {
                let id = message["id"]
                    .as_u64()
                    .and_then(|id| u32::try_from(id).ok())?;
                let slot = message["slot"]
                    .as_u64()
                    .and_then(|slot| u32::try_from(slot).ok())?;
                (id >= HOST_SLOT_BASE && slot <= u32::MAX - HOST_SLOT_BASE)
                    .then_some(EditorRequest::Assign { id, slot })
            }
            "route" => {
                let to = message["to"]
                    .as_u64()
                    .and_then(|to| u32::try_from(to).ok())?;
                let input = message["input"]
                    .as_str()
                    .filter(|input| input.len() <= MAX_PORT_NAME)?;
                let from = if message["from"].is_null() {
                    None
                } else {
                    let node = message["from"]
                        .as_u64()
                        .and_then(|node| u32::try_from(node).ok())?;
                    let port = message["output"]
                        .as_str()
                        .filter(|port| port.len() <= MAX_PORT_NAME)?;
                    Some((node, port.to_owned()))
                };
                Some(EditorRequest::Route {
                    to,
                    input: input.to_owned(),
                    from,
                })
            }
            "capture-start" => {
                let node = node_id(&message["nodeId"])?;
                let positive = |value: &Value| value.as_f64().filter(|v| v.is_finite() && *v > 0.0);
                let length = positive(&message["bars"])
                    .map(CaptureLength::Bars)
                    .or_else(|| positive(&message["seconds"]).map(CaptureLength::Seconds));
                Some(EditorRequest::CaptureStart { node, length })
            }
            "capture-free-arm" => Some(EditorRequest::CaptureFreeArm {
                node: node_id(&message["nodeId"])?,
            }),
            "capture-free-stop" => Some(EditorRequest::CaptureFreeStop {
                node: node_id(&message["nodeId"])?,
            }),
            "capture-finish" => Some(EditorRequest::CaptureFinish {
                instrument: node_id(&message["instrumentId"])?,
            }),
            "gesture-begin" | "parameter" | "gesture-end" => {
                let kind = match kind {
                    "gesture-begin" => GestureKind::Begin,
                    "parameter" => GestureKind::Value,
                    _ => GestureKind::End,
                };
                let id = message["id"]
                    .as_u64()
                    .and_then(|id| u32::try_from(id).ok())
                    .filter(|id| *id >= HOST_SLOT_BASE)?;
                let value = if kind == GestureKind::Value {
                    message["value"]
                        .as_f64()
                        .filter(|value| value.is_finite() && (0. ..=1.).contains(value))?
                } else {
                    0.
                };
                Some(EditorRequest::Gesture { kind, id, value })
            }
            "midi-note" => {
                let on = message["on"].as_bool()?;
                let note = message["note"]
                    .as_u64()
                    .and_then(|n| u8::try_from(n).ok())
                    .filter(|n| *n <= 127)?;
                let velocity = message["velocity"]
                    .as_u64()
                    .and_then(|v| u8::try_from(v).ok())
                    .map(|v| v.min(127))
                    .unwrap_or(100);
                Some(EditorRequest::MidiNote { on, note, velocity })
            }
            "midi-panic" => Some(EditorRequest::MidiPanic),
            "mod-set-route" => ModRouteEdit::from_json(&message)
                .map(|edit| EditorRequest::ModRouteSet(Box::new(edit))),
            "mod-remove-route" => {
                let slot = message["slot"]
                    .as_u64()
                    .and_then(|v| u32::try_from(v).ok())
                    .filter(|&v| (v as usize) < manifold_core::graph::MAX_MOD_ROUTES)?;
                Some(EditorRequest::ModRouteRemove { slot })
            }
            "mod-clear-routes" => Some(EditorRequest::ModRoutesClear),
            "preset-apply" => {
                let index = match message.get("index") {
                    None | Some(Value::Null) => None,
                    Some(v) => Some(usize::try_from(v.as_u64()?).ok()?),
                };
                let name = match message.get("name") {
                    None | Some(Value::Null) => None,
                    Some(v) => Some(
                        v.as_str()
                            .filter(|s| !s.is_empty() && s.len() <= MAX_MOD_STRING)?
                            .to_owned(),
                    ),
                };
                (index.is_some() || name.is_some())
                    .then_some(EditorRequest::PresetApply { index, name })
            }
            "resource-start" => {
                self.resource_assembly = None;
                let request_id = message.get("requestId").and_then(Value::as_u64);
                let parsed = (|| -> Option<ResourceAssembly> {
                    let slot = match message.get("slot") {
                        None | Some(Value::Null) => 0,
                        Some(v) => u32::try_from(v.as_u64()?).ok()?,
                    };
                    let resource_kind = message
                        .get("resourceKind")
                        .or_else(|| message.get("dataKind"))
                        .and_then(Value::as_u64)
                        .and_then(|v| u32::try_from(v).ok())?;
                    let allows_graph_node =
                        slot == 0 && resource_kind == manifold_core::resource::MORPH_BANK;
                    let node_ids_arr = message["nodeIds"].as_array()?;
                    if node_ids_arr.is_empty() || node_ids_arr.len() > MAX_RESOURCE_NODES {
                        return None;
                    }
                    let mut node_ids = Vec::with_capacity(node_ids_arr.len());
                    for item in node_ids_arr {
                        let id = item.as_u64().and_then(|v| u32::try_from(v).ok())?;
                        if id == 0 && !allows_graph_node {
                            return None;
                        }
                        node_ids.push(id);
                    }
                    let meta = match message.get("meta") {
                        None | Some(Value::Null) => Vec::new(),
                        Some(v) => {
                            let arr = v.as_array()?;
                            if arr.len() > MAX_RESOURCE_META_FLOATS {
                                return None;
                            }
                            let mut out = Vec::with_capacity(arr.len());
                            for item in arr {
                                let f = item.as_f64().filter(|x| x.is_finite())? as f32;
                                if !f.is_finite() {
                                    return None;
                                }
                                out.push(f);
                            }
                            out
                        }
                    };
                    let size = usize::try_from(message["size"].as_u64()?).ok()?;
                    if size > MAX_RESOURCE_DATA_BYTES || !size.is_multiple_of(4) {
                        return None;
                    }
                    let editor_meta_expected = match message.get("editorMetaSize") {
                        None | Some(Value::Null) => 0,
                        Some(v) => usize::try_from(v.as_u64()?).ok()?,
                    };
                    if editor_meta_expected > MAX_EDITOR_META_BYTES {
                        return None;
                    }
                    Some(ResourceAssembly {
                        request_id,
                        node_ids,
                        slot,
                        kind: resource_kind,
                        meta,
                        expected: size,
                        bytes: Vec::with_capacity(size.min(INITIAL_ASSEMBLY_CAPACITY)),
                        editor_meta_expected,
                        editor_meta_bytes: Vec::with_capacity(
                            editor_meta_expected.min(INITIAL_ASSEMBLY_CAPACITY),
                        ),
                    })
                })();
                if let Some(assembly) = parsed {
                    self.resource_assembly = Some(assembly);
                    None
                } else {
                    Some(EditorRequest::ResourceUpload {
                        request_id,
                        result: Err("invalid node resource description"),
                    })
                }
            }
            "resource-chunk" => {
                let current = self.resource_assembly.as_mut()?;
                let decoded = message["data"]
                    .as_str()
                    .filter(|chunk| chunk.len() <= MAX_CHUNK)
                    .and_then(|chunk| base64::engine::general_purpose::STANDARD.decode(chunk).ok());
                let failure = match decoded {
                    None => "invalid node resource transfer",
                    Some(bytes) if current.bytes.len() + bytes.len() <= current.expected => {
                        current.bytes.extend_from_slice(&bytes);
                        return None;
                    }
                    Some(_) => "node resource transfer exceeded its size",
                };
                let request_id = current.request_id;
                self.resource_assembly = None;
                Some(EditorRequest::ResourceUpload {
                    request_id,
                    result: Err(failure),
                })
            }
            "resource-meta-chunk" => {
                let current = self.resource_assembly.as_mut()?;
                let decoded = message["data"]
                    .as_str()
                    .filter(|chunk| chunk.len() <= MAX_CHUNK)
                    .and_then(|chunk| base64::engine::general_purpose::STANDARD.decode(chunk).ok());
                let failure = match decoded {
                    None => "invalid node resource editor metadata transfer",
                    Some(bytes)
                        if current.editor_meta_bytes.len() + bytes.len()
                            <= current.editor_meta_expected =>
                    {
                        current.editor_meta_bytes.extend_from_slice(&bytes);
                        return None;
                    }
                    Some(_) => "node resource editor metadata exceeded its size",
                };
                let request_id = current.request_id;
                self.resource_assembly = None;
                Some(EditorRequest::ResourceUpload {
                    request_id,
                    result: Err(failure),
                })
            }
            "resource-end" => {
                let current = self.resource_assembly.take()?;
                let request_id = current.request_id;
                if current.bytes.len() != current.expected || !current.bytes.len().is_multiple_of(4)
                {
                    return Some(EditorRequest::ResourceUpload {
                        request_id,
                        result: Err("node resource transfer incomplete"),
                    });
                }
                if current.editor_meta_bytes.len() != current.editor_meta_expected {
                    return Some(EditorRequest::ResourceUpload {
                        request_id,
                        result: Err("node resource editor metadata incomplete"),
                    });
                }
                let mut data = Vec::with_capacity(current.bytes.len() / 4);
                for &chunk in current.bytes.as_chunks::<4>().0 {
                    let v = f32::from_le_bytes(chunk);
                    if !v.is_finite() {
                        return Some(EditorRequest::ResourceUpload {
                            request_id,
                            result: Err("node resource contains non-finite values"),
                        });
                    }
                    data.push(v);
                }
                let editor_meta = if current.editor_meta_expected > 0 {
                    match serde_json::from_slice::<Value>(&current.editor_meta_bytes) {
                        Ok(val) => Some(val),
                        Err(_) => {
                            return Some(EditorRequest::ResourceUpload {
                                request_id,
                                result: Err("invalid node resource editor metadata JSON"),
                            });
                        }
                    }
                } else {
                    None
                };
                Some(EditorRequest::ResourceUpload {
                    request_id,
                    result: Ok(NodeResourceUpload {
                        node_ids: current.node_ids,
                        slot: current.slot,
                        kind: current.kind,
                        meta: current.meta,
                        data,
                        editor_meta,
                    }),
                })
            }
            "node-command" => {
                let op = message["op"].as_u64().and_then(|v| u32::try_from(v).ok())?;
                let allows_graph_node = (manifold_core::graph_cmd::MOD_REGISTER_SOURCE
                    ..=manifold_core::graph_cmd::MOD_SET_TELEMETRY_ACTIVE)
                    .contains(&op)
                    || (manifold_core::graph_cmd::MORPH_BIND_AXES
                        ..=manifold_core::graph_cmd::MORPH_CLEAR)
                        .contains(&op);
                let node_ids_arr = message["nodeIds"].as_array()?;
                if node_ids_arr.is_empty() || node_ids_arr.len() > MAX_NODE_CMD_NODES {
                    return None;
                }
                let mut node_ids = Vec::with_capacity(node_ids_arr.len());
                for item in node_ids_arr {
                    let id = item.as_u64().and_then(|v| u32::try_from(v).ok())?;
                    if id == 0 && !allows_graph_node {
                        return None;
                    }
                    node_ids.push(id);
                }
                let args = match message.get("args") {
                    None | Some(Value::Null) => Vec::new(),
                    Some(v) => {
                        let arr = v.as_array()?;
                        if arr.len() > MAX_NODE_CMD_ARGS {
                            return None;
                        }
                        let mut out = Vec::with_capacity(arr.len());
                        for item in arr {
                            let f = item.as_f64().filter(|x| x.is_finite())? as f32;
                            if !f.is_finite() {
                                return None;
                            }
                            out.push(f);
                        }
                        out
                    }
                };
                Some(EditorRequest::NodeCommand { node_ids, op, args })
            }
            "network.configure" | "network-configure" => {
                let payload = message
                    .get("config")
                    .filter(|v| v.is_object())
                    .unwrap_or(&message);
                NetworkConfig::from_json(payload).map(EditorRequest::NetworkConfigure)
            }
            "network.status" | "network-status" => Some(EditorRequest::NetworkStatus),
            "quality.setMode" | "quality-set-mode" => {
                parse_quality_mode(&message["mode"]).map(EditorRequest::QualitySetMode)
            }
            "editor-state" | "editor.setState" => {
                let state = message.get("state")?.clone();
                if !state.is_object() {
                    return None;
                }
                let encoded_len = serde_json::to_vec(&state).ok()?.len();
                if encoded_len > MAX_EDITOR_STATE_BYTES {
                    return None;
                }
                let merge = message
                    .get("merge")
                    .and_then(Value::as_bool)
                    .unwrap_or(true);
                Some(EditorRequest::EditorStateSet { state, merge })
            }
            "parameter-context-menu" => {
                let id = message["id"]
                    .as_u64()
                    .and_then(|id| u32::try_from(id).ok())
                    .filter(|id| *id >= HOST_SLOT_BASE)?;
                let x = message["x"]
                    .as_f64()
                    .filter(|v| v.is_finite())
                    .map(|v| v.round().clamp(-32_768.0, 32_768.0) as i32)?;
                let y = message["y"]
                    .as_f64()
                    .filter(|v| v.is_finite())
                    .map(|v| v.round().clamp(-32_768.0, 32_768.0) as i32)?;
                Some(EditorRequest::ParameterContextMenu { id, x, y })
            }
            _ => None,
        }
    }
}

/// Reader-thread loop: decode every line from the companion until EOF or
/// until `handle` returns `false`.
pub fn read_requests(reader: impl BufRead, mut handle: impl FnMut(EditorRequest) -> bool) {
    let mut inbox = EditorInbox::new();
    for line in reader.lines() {
        let Ok(line) = line else { break };
        if let Some(request) = inbox.decode(&line)
            && !handle(request)
        {
            break;
        }
    }
}

/// Files the editor needs from the installed plug-in bundle.
#[derive(Clone, Debug)]
pub struct EditorBundle {
    /// Linux: the companion executable. macOS/Windows: the plug-in module.
    pub program: PathBuf,
    pub assets: PathBuf,
}

/// Optional host metadata passed into [`EditorSession`] so startup faults
/// carry exact plug-in identity, format surface, and probed bundle paths.
#[derive(Clone, Debug, Default)]
pub struct EditorOpenContext {
    pub surface: &'static str,
    pub device_name: String,
    pub module_path: Option<PathBuf>,
    pub assets_hint: Option<PathBuf>,
    pub probed_paths: Vec<String>,
}

/// Probe Linux companion editor paths and return `(bundle, probed_paths)`.
pub fn probe_child_editor_bundle(
    module_dir: &Path,
    assets: PathBuf,
) -> (Option<EditorBundle>, Vec<String>) {
    let program_override = std::env::var_os("MANIFOLD_EDITOR_BIN")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from);
    let assets_override = std::env::var_os("MANIFOLD_EDITOR_ASSETS_DIR")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from);
    let mut probed = Vec::new();
    if let Some(p) = &program_override {
        probed.push(p.display().to_string());
    }
    if let Some(p) = option_env!("MANIFOLD_EDITOR_BIN").filter(|s| !s.is_empty()) {
        probed.push(p.to_owned());
    }
    probed.push(module_dir.join(CHILD_EDITOR_BINARY).display().to_string());
    if let Some(a) = &assets_override {
        probed.push(a.join("index.html").display().to_string());
    }
    if let Some(a) = option_env!("MANIFOLD_EDITOR_ASSETS_DIR").filter(|s| !s.is_empty()) {
        probed.push(Path::new(a).join("index.html").display().to_string());
    }
    probed.push(assets.join("index.html").display().to_string());
    let bundle =
        child_editor_bundle_with_overrides(module_dir, assets, program_override, assets_override);
    (bundle, probed)
}

/// Probe macOS/Windows embedded editor asset paths and return `(bundle, probed_paths)`.
pub fn probe_native_editor_bundle(
    module: PathBuf,
    assets: PathBuf,
) -> (Option<EditorBundle>, Vec<String>) {
    let assets_override = std::env::var_os("MANIFOLD_EDITOR_ASSETS_DIR")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from);
    let mut probed = Vec::new();
    if let Some(a) = &assets_override {
        probed.push(a.join("index.html").display().to_string());
    }
    if let Some(a) = option_env!("MANIFOLD_EDITOR_ASSETS_DIR").filter(|s| !s.is_empty()) {
        probed.push(Path::new(a).join("index.html").display().to_string());
    }
    probed.push(assets.join("index.html").display().to_string());
    let bundle = native_editor_bundle(module, assets);
    (bundle, probed)
}

fn resolve_editor_program(module_dir: &Path, runtime_override: Option<PathBuf>) -> Option<PathBuf> {
    if let Some(path) = runtime_override
        && path.is_file()
    {
        return Some(path);
    }
    if let Some(path) = option_env!("MANIFOLD_EDITOR_BIN")
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        && path.is_file()
    {
        return Some(path);
    }
    let sibling = module_dir.join(CHILD_EDITOR_BINARY);
    sibling.is_file().then_some(sibling)
}

fn resolve_editor_assets(
    default_assets: PathBuf,
    runtime_override: Option<PathBuf>,
    allow_filter_html: bool,
) -> Option<PathBuf> {
    let has_entry = |dir: &Path| {
        dir.join("index.html").is_file() || (allow_filter_html && dir.join("filter.html").is_file())
    };
    if let Some(dir) = runtime_override
        && has_entry(&dir)
    {
        return Some(dir);
    }
    if let Some(dir) = option_env!("MANIFOLD_EDITOR_ASSETS_DIR")
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        && has_entry(&dir)
    {
        return Some(dir);
    }
    has_entry(&default_assets).then_some(default_assets)
}

/// Linux child editor: resolves `manifold-editor` from `MANIFOLD_EDITOR_BIN`
/// (runtime or compile-time) or `module_dir`, and web assets from
/// `MANIFOLD_EDITOR_ASSETS_DIR` (runtime or compile-time), `assets`, or
/// `"--embedded"` when the editor binary carries embedded assets.
pub fn child_editor_bundle(module_dir: &Path, assets: PathBuf) -> Option<EditorBundle> {
    child_editor_bundle_with_overrides(
        module_dir,
        assets,
        std::env::var_os("MANIFOLD_EDITOR_BIN")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from),
        std::env::var_os("MANIFOLD_EDITOR_ASSETS_DIR")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from),
    )
}

fn child_editor_bundle_with_overrides(
    module_dir: &Path,
    assets: PathBuf,
    program_override: Option<PathBuf>,
    assets_override: Option<PathBuf>,
) -> Option<EditorBundle> {
    let program = resolve_editor_program(module_dir, program_override)?;
    let resolved_assets = resolve_editor_assets(assets, assets_override, false)
        .unwrap_or_else(|| PathBuf::from("--embedded"));
    Some(EditorBundle {
        program,
        assets: resolved_assets,
    })
}

/// Embedded native editor: the WebView loads the shared asset root
/// (honoring `MANIFOLD_EDITOR_ASSETS_DIR` runtime/compile-time overrides first).
pub fn native_editor_bundle(module: PathBuf, assets: PathBuf) -> Option<EditorBundle> {
    let resolved_assets = resolve_editor_assets(
        assets,
        std::env::var_os("MANIFOLD_EDITOR_ASSETS_DIR")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from),
        true,
    )?;
    Some(EditorBundle {
        program: module,
        assets: resolved_assets,
    })
}

/// Discover the plugin's authored web UI assets directory (`index.html`, `editor.js`,
/// `editor.css`, `modules.json`) off the audio thread for native Full Plugin UI Remote Mode.
///
/// Checks `MANIFOLD_EDITOR_ASSETS_DIR` (runtime then compile-time) first, then probes
/// standard CLAP/VST3 bundle layouts relative to `module_path` (or [`loaded_module_path`]):
/// 1. `<bundle>/Contents/Resources/assets` (macOS `.clap` bundle directory),
/// 2. `<bundle>/Contents/Resources/assets` from `Contents/<arch>/<plugin>` (VST3 & macOS),
/// 3. `<dir>/assets` beside the plugin binary (Linux/Windows CLAP).
pub fn discover_full_ui_dir(module_path: Option<&Path>) -> Option<PathBuf> {
    discover_full_ui_dir_with_override(
        module_path,
        std::env::var_os("MANIFOLD_EDITOR_ASSETS_DIR")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from),
    )
}

fn discover_full_ui_dir_with_override(
    module_path: Option<&Path>,
    runtime_override: Option<PathBuf>,
) -> Option<PathBuf> {
    let has_index = |dir: &Path| dir.join("index.html").is_file();
    if let Some(dir) = runtime_override
        && has_index(&dir)
    {
        return Some(dir);
    }
    if let Some(dir) = option_env!("MANIFOLD_EDITOR_ASSETS_DIR")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        && has_index(&dir)
    {
        return Some(dir);
    }
    let resolved = module_path
        .map(Path::to_path_buf)
        .or_else(loaded_module_path)?;
    let canonical = resolved.canonicalize().unwrap_or(resolved);
    if canonical.is_dir() {
        let bundle_assets = canonical.join("Contents").join("Resources").join("assets");
        if has_index(&bundle_assets) {
            return Some(bundle_assets);
        }
        let direct_assets = canonical.join("assets");
        if has_index(&direct_assets) {
            return Some(direct_assets);
        }
    }
    if let Some(contents) = canonical.parent().and_then(Path::parent)
        && contents.file_name().is_some_and(|name| name == "Contents")
    {
        let bundle_assets = contents.join("Resources").join("assets");
        if has_index(&bundle_assets) {
            return Some(bundle_assets);
        }
    }
    if let Some(parent) = canonical.parent() {
        let sibling_assets = parent.join("assets");
        if has_index(&sibling_assets) {
            return Some(sibling_assets);
        }
    }
    None
}

/// Which editor implementation draws a plug-in's window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditorBackend {
    /// `manifold_ui::ProjectView` drawn natively into the host window.
    Native,
    /// The packaged web editor in a WebView.
    WebView,
}

/// The export manifest's `editor` choice, compiled in as `product::EDITOR_BACKEND`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditorPreference {
    /// Native for the standard face, WebView for an authored `webView` face.
    Auto,
    Native,
    WebView,
}

impl EditorPreference {
    pub const fn parse(value: &str) -> Self {
        match value.as_bytes() {
            b"native" => Self::Native,
            b"webview" => Self::WebView,
            _ => Self::Auto,
        }
    }
}

impl EditorBackend {
    /// Choose the backend for a compiled editor definition (`product::EDITOR`).
    ///
    /// Only an exported device's standard face can be drawn natively: an
    /// authored `webView` face is HTML/JS by definition, and creator mode and
    /// the Studio graph editor (empty `editor`) are web applications. Those
    /// always use the WebView. Native drawing needs a native presenter
    /// (Linux X11 today); elsewhere the WebView remains the fallback.
    pub fn select(editor: &[u8], creator: bool, preference: EditorPreference) -> Self {
        if creator || preference == EditorPreference::WebView || !NATIVE_PRESENTER {
            return Self::WebView;
        }
        let Ok(device) = serde_json::from_slice::<Value>(editor) else {
            return Self::WebView;
        };
        let authored_web_face = !device["presentation"]["webView"].is_null();
        if authored_web_face && preference == EditorPreference::Auto {
            Self::WebView
        } else {
            Self::Native
        }
    }
}

/// Whether this build has a native presenter for the host's window API.
pub const NATIVE_PRESENTER: bool = cfg!(all(
    any(
        target_os = "linux",
        target_os = "macos",
        target_os = "windows"
    ),
    feature = "native-gui"
));

/// Path of the shared library this code is linked into (the plug-in binary),
/// for formats whose entry point does not hand the path over.
#[cfg(unix)]
pub fn loaded_module_path() -> Option<PathBuf> {
    use std::ffi::{CStr, c_void};
    let mut info = unsafe { std::mem::zeroed::<libc::Dl_info>() };
    let address = loaded_module_path as *const c_void;
    if unsafe { libc::dladdr(address, &mut info) } == 0 || info.dli_fname.is_null() {
        return None;
    }
    let path = PathBuf::from(unsafe { CStr::from_ptr(info.dli_fname) }.to_str().ok()?);
    Some(path.canonicalize().unwrap_or(path))
}

#[cfg(target_os = "windows")]
pub fn loaded_module_path() -> Option<PathBuf> {
    use windows_sys::Win32::System::LibraryLoader::{
        GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
        GetModuleFileNameW, GetModuleHandleExW,
    };
    let mut handle = std::ptr::null_mut();
    if unsafe {
        GetModuleHandleExW(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
            loaded_module_path as *const u16,
            &mut handle,
        )
    } == 0
    {
        return None;
    }
    let mut text = [0u16; 32768];
    let len = unsafe { GetModuleFileNameW(handle, text.as_mut_ptr(), text.len() as u32) };
    if len == 0 || len as usize >= text.len() {
        return None;
    }
    Some(PathBuf::from(
        String::from_utf16(&text[..len as usize]).ok()?,
    ))
}

/// Editor-to-host lines from either backend, readable like the child's stdout.
pub type EditorOutput = Box<dyn Read + Send>;

/// Lines from an in-process editor, presented as a byte stream so the same
/// `read_requests` loop (and the same `EditorInbox` validation) serves both
/// backends.
#[cfg(all(target_os = "linux", feature = "native-gui"))]
struct LineStream {
    lines: std::sync::mpsc::Receiver<String>,
    pending: std::collections::VecDeque<u8>,
}

#[cfg(all(target_os = "linux", feature = "native-gui"))]
impl Read for LineStream {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        if self.pending.is_empty() {
            let Ok(line) = self.lines.recv() else {
                return Ok(0);
            };
            self.pending.extend(line.into_bytes());
            self.pending.push_back(b'\n');
        }
        let count = buffer.len().min(self.pending.len());
        for (slot, byte) in buffer.iter_mut().zip(self.pending.drain(..count)) {
            *slot = byte;
        }
        Ok(count)
    }
}

/// One live Linux editor: the native egui view on its UI thread, or a
/// `manifold-editor` child process. Either way a reader thread turns its
/// outbound lines into requests, and if the WebView helper fails to start or
/// exits before `editor-ready`, it automatically hot-swaps to `native-gui`
/// with a diagnostic warning banner inside the same host X11 window.
#[cfg(target_os = "linux")]
pub struct EditorSession {
    backend: std::sync::Arc<Mutex<LinuxEditor>>,
    reader: Option<std::thread::JoinHandle<()>>,
    watchdog: Option<std::thread::JoinHandle<()>>,
    running: std::sync::Arc<AtomicBool>,
}

#[cfg(target_os = "linux")]
enum LinuxEditor {
    #[cfg(feature = "native-gui")]
    Native(manifold_native_gui::x11::X11Editor),
    Child(std::process::Child),
    Closed,
}

#[cfg(target_os = "linux")]
const LINUX_STARTUP_TIMEOUT_MS: u64 = 8_000;

#[cfg(target_os = "linux")]
struct FallbackPipeReader {
    phase: LinuxReadPhase,
    backend: std::sync::Arc<Mutex<LinuxEditor>>,
    running: std::sync::Arc<AtomicBool>,
    saw_ready: std::sync::Arc<AtomicBool>,
    timed_out: std::sync::Arc<AtomicBool>,
    stderr_ring: std::sync::Arc<Mutex<crate::diagnostics::StderrRing>>,
    stderr_thread: Option<std::thread::JoinHandle<()>>,
    #[cfg(feature = "native-gui")]
    parent: usize,
    #[cfg(feature = "native-gui")]
    size: (u32, u32),
    bundle: EditorBundle,
    ctx: EditorOpenContext,
    ready_tail: Vec<u8>,
}

#[cfg(target_os = "linux")]
enum LinuxReadPhase {
    Child(std::process::ChildStdout),
    #[cfg(feature = "native-gui")]
    Native(LineStream),
    Done,
}

#[cfg(target_os = "linux")]
impl FallbackPipeReader {
    fn scan_ready(&mut self, bytes: &[u8]) {
        if self.saw_ready.load(Ordering::Relaxed) {
            return;
        }
        self.ready_tail.extend_from_slice(bytes);
        let text = String::from_utf8_lossy(&self.ready_tail);
        if text.contains("\"editor-ready\"") || text.contains("\"kind\":\"ready\"") {
            self.saw_ready.store(true, Ordering::Release);
            self.ready_tail.clear();
            return;
        }
        if self.ready_tail.len() > 256 {
            let drain = self.ready_tail.len() - 128;
            self.ready_tail.drain(..drain);
        }
    }

    fn handle_child_eof(&mut self) -> bool {
        use std::os::unix::process::ExitStatusExt;

        if !self.running.load(Ordering::Acquire) {
            self.phase = LinuxReadPhase::Done;
            return false;
        }

        if let Some(handle) = self.stderr_thread.take() {
            let _ = handle.join();
        }

        let mut exit_code: Option<i32> = None;
        let mut signal: Option<i32> = None;
        let child_opt = self.backend.lock().ok().and_then(|mut guard| {
            if matches!(&*guard, LinuxEditor::Child(_)) {
                match std::mem::replace(&mut *guard, LinuxEditor::Closed) {
                    LinuxEditor::Child(child) => Some(child),
                    _ => None,
                }
            } else {
                None
            }
        });
        if let Some(mut child) = child_opt
            && let Ok(status) = child.wait()
        {
            exit_code = status.code();
            signal = status.signal();
        }

        let stderr_text = self
            .stderr_ring
            .lock()
            .map(|r| r.as_str().to_owned())
            .unwrap_or_default();
        let was_timeout = self.timed_out.load(Ordering::Acquire);
        let was_ready = self.saw_ready.load(Ordering::Acquire);

        // If the child cleanly exited with code 0 after becoming ready, don't
        // raise a crash fault (unless it crashed with non-zero/signal).
        if !was_timeout && was_ready && exit_code == Some(0) && signal.is_none() {
            self.phase = LinuxReadPhase::Done;
            return false;
        }

        let fault_kind = if was_timeout {
            "editor.startup_timeout"
        } else if signal.is_some() {
            "editor.child_crashed"
        } else {
            "editor.child_exited"
        };

        let summary = if was_timeout {
            "WebView UI timed out waiting for editor-ready (8s)".to_owned()
        } else if let Some(missing) =
            crate::diagnostics::extract_missing_shared_library(&stderr_text)
        {
            format!("WebView UI failed to launch: missing {missing}")
        } else if let Some(sig) = signal {
            format!("manifold-editor crashed with signal {sig}")
        } else if let Some(code) = exit_code {
            format!("manifold-editor exited with status {code}")
        } else {
            "manifold-editor exited unexpectedly".to_owned()
        };

        let details = format!(
            "program={} assets={} sawReady={was_ready} exitCode={exit_code:?} signal={signal:?}",
            self.bundle.program.display(),
            self.bundle.assets.display()
        );
        let _outcome = crate::diagnostics::report_fault(
            crate::diagnostics::HostFault {
                fault_kind: fault_kind.into(),
                category: "crash".into(),
                severity: "blocker".into(),
                surface: self.ctx.surface.to_owned(),
                device_name: self.ctx.device_name.clone(),
                summary,
                details,
                exit_code,
                signal,
                stderr: (!stderr_text.is_empty()).then_some(stderr_text),
                probed_paths: self.ctx.probed_paths.clone(),
                ..Default::default()
            },
            self.ctx
                .assets_hint
                .as_deref()
                .or(Some(self.bundle.assets.as_path())),
            self.ctx.module_path.as_deref(),
        );

        #[cfg(feature = "native-gui")]
        if self.running.load(Ordering::Acquire)
            && let Ok(parent_u32) = u32::try_from(self.parent)
            && parent_u32 != 0
        {
            let (outbound, lines) = std::sync::mpsc::channel();
            let width = self.size.0.clamp(MIN_WIDTH, MAX_WIDTH) as u16;
            let height = self.size.1.clamp(MIN_HEIGHT, MAX_HEIGHT) as u16;
            match manifold_native_gui::x11::X11Editor::open(parent_u32, width, height, outbound) {
                Ok(editor) => {
                    let _ = editor.send(&_outcome.banner.to_protocol_line());
                    let installed = self.backend.lock().is_ok_and(|mut guard| {
                        if !self.running.load(Ordering::Acquire) {
                            return false;
                        }
                        *guard = LinuxEditor::Native(editor);
                        true
                    });
                    if installed {
                        self.phase = LinuxReadPhase::Native(LineStream {
                            lines,
                            pending: Default::default(),
                        });
                        return true;
                    }
                }
                Err(error) => {
                    let _ = crate::diagnostics::report_fault(
                        crate::diagnostics::HostFault {
                            fault_kind: "editor.native_open_failed".into(),
                            category: "crash".into(),
                            severity: "blocker".into(),
                            surface: self.ctx.surface.to_owned(),
                            device_name: self.ctx.device_name.clone(),
                            summary: format!("Native fallback UI failed to open: {error}"),
                            details: error.to_string(),
                            ..Default::default()
                        },
                        self.ctx.assets_hint.as_deref(),
                        self.ctx.module_path.as_deref(),
                    );
                }
            }
        }

        self.phase = LinuxReadPhase::Done;
        false
    }
}

#[cfg(target_os = "linux")]
impl Read for FallbackPipeReader {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        loop {
            match &mut self.phase {
                LinuxReadPhase::Child(stdout) => match stdout.read(buffer) {
                    Ok(0) => {
                        if !self.handle_child_eof() {
                            return Ok(0);
                        }
                    }
                    Ok(n) => {
                        self.scan_ready(&buffer[..n]);
                        return Ok(n);
                    }
                    Err(err) => {
                        if err.kind() == std::io::ErrorKind::Interrupted {
                            continue;
                        }
                        if !self.handle_child_eof() {
                            return Ok(0);
                        }
                    }
                },
                #[cfg(feature = "native-gui")]
                LinuxReadPhase::Native(stream) => return stream.read(buffer),
                LinuxReadPhase::Done => return Ok(0),
            }
        }
    }
}

#[cfg(target_os = "linux")]
fn should_disable_webkit_dmabuf(
    wayland_display: Option<&std::ffi::OsStr>,
    xdg_session_type: Option<&std::ffi::OsStr>,
    existing_override: Option<&std::ffi::OsStr>,
) -> bool {
    if existing_override.is_some() {
        return false;
    }
    let has_wayland_display = wayland_display.is_some_and(|v| !v.is_empty());
    let is_wayland_session = xdg_session_type
        .and_then(|v| v.to_str())
        .is_some_and(|s| s.eq_ignore_ascii_case("wayland"));
    has_wayland_display || is_wayland_session
}

#[cfg(target_os = "linux")]
fn configure_linux_editor_env(
    cmd: &mut std::process::Command,
    wayland_display: Option<&std::ffi::OsStr>,
    xdg_session_type: Option<&std::ffi::OsStr>,
    existing_override: Option<&std::ffi::OsStr>,
) {
    cmd.env("GDK_BACKEND", "x11");
    if should_disable_webkit_dmabuf(wayland_display, xdg_session_type, existing_override) {
        cmd.env("WEBKIT_DISABLE_DMABUF_RENDERER", "1");
    }
}

#[cfg(target_os = "linux")]
impl EditorSession {
    /// Open `backend` in X11 window `parent` at initial pixel `size`.
    pub fn open(
        backend: EditorBackend,
        bundle: Option<&EditorBundle>,
        parent: usize,
        size: (u32, u32),
        creator: bool,
        read: impl FnOnce(EditorOutput, std::sync::Arc<AtomicBool>) + Send + 'static,
    ) -> Option<Self> {
        Self::open_with_context(
            backend,
            bundle,
            parent,
            size,
            creator,
            EditorOpenContext::default(),
            read,
        )
    }

    /// Open `backend` with host diagnostics context and automatic fallback to
    /// `manifold-native-gui` when WebView launch fails.
    pub fn open_with_context(
        backend: EditorBackend,
        bundle: Option<&EditorBundle>,
        parent: usize,
        size: (u32, u32),
        creator: bool,
        ctx: EditorOpenContext,
        read: impl FnOnce(EditorOutput, std::sync::Arc<AtomicBool>) + Send + 'static,
    ) -> Option<Self> {
        match backend {
            EditorBackend::Native => Self::native_with_banner(parent, size, None, ctx, read),
            EditorBackend::WebView => match bundle {
                Some(bundle) => Self::spawn_with_context(bundle, parent, size, creator, ctx, read),
                None => {
                    let _outcome = crate::diagnostics::report_fault(
                        crate::diagnostics::HostFault {
                            fault_kind: "editor.bundle_missing".into(),
                            category: "install".into(),
                            severity: "blocker".into(),
                            surface: ctx.surface.to_owned(),
                            device_name: ctx.device_name.clone(),
                            summary: "WebView UI helper or assets missing next to plug-in".into(),
                            details: "child_editor_bundle returned None".into(),
                            probed_paths: ctx.probed_paths.clone(),
                            ..Default::default()
                        },
                        ctx.assets_hint.as_deref(),
                        ctx.module_path.as_deref(),
                    );
                    Self::native_with_banner(parent, size, Some(_outcome.banner), ctx, read)
                }
            },
        }
    }

    /// Draw the standard face natively into X11 window `parent`.
    pub fn native(
        parent: usize,
        size: (u32, u32),
        read: impl FnOnce(EditorOutput, std::sync::Arc<AtomicBool>) + Send + 'static,
    ) -> Option<Self> {
        Self::native_with_banner(parent, size, None, EditorOpenContext::default(), read)
    }

    fn native_with_banner(
        parent: usize,
        size: (u32, u32),
        banner: Option<crate::diagnostics::DiagnosticBanner>,
        ctx: EditorOpenContext,
        read: impl FnOnce(EditorOutput, std::sync::Arc<AtomicBool>) + Send + 'static,
    ) -> Option<Self> {
        #[cfg(feature = "native-gui")]
        {
            let parent = u32::try_from(parent).ok().filter(|id| *id != 0)?;
            let (outbound, lines) = std::sync::mpsc::channel();
            let width = size.0.clamp(MIN_WIDTH, MAX_WIDTH) as u16;
            let height = size.1.clamp(MIN_HEIGHT, MAX_HEIGHT) as u16;
            let editor =
                match manifold_native_gui::x11::X11Editor::open(parent, width, height, outbound) {
                    Ok(editor) => editor,
                    Err(error) => {
                        let _ = crate::diagnostics::report_fault(
                            crate::diagnostics::HostFault {
                                fault_kind: "editor.native_open_failed".into(),
                                category: "crash".into(),
                                severity: "blocker".into(),
                                surface: ctx.surface.to_owned(),
                                device_name: ctx.device_name.clone(),
                                summary: format!("Manifold native editor failed to open: {error}"),
                                details: error.to_string(),
                                ..Default::default()
                            },
                            ctx.assets_hint.as_deref(),
                            ctx.module_path.as_deref(),
                        );
                        return None;
                    }
                };
            if let Some(banner) = banner {
                let _ = editor.send(&banner.to_protocol_line());
            }
            let stream = LineStream {
                lines,
                pending: Default::default(),
            };
            Some(Self::with_reader(
                std::sync::Arc::new(Mutex::new(LinuxEditor::Native(editor))),
                Box::new(stream),
                None,
                std::sync::Arc::new(AtomicBool::new(true)),
                read,
            ))
        }
        #[cfg(not(feature = "native-gui"))]
        {
            let _ = (parent, size, banner, ctx, read);
            None
        }
    }

    fn with_reader(
        backend: std::sync::Arc<Mutex<LinuxEditor>>,
        output: EditorOutput,
        watchdog: Option<std::thread::JoinHandle<()>>,
        running: std::sync::Arc<AtomicBool>,
        read: impl FnOnce(EditorOutput, std::sync::Arc<AtomicBool>) + Send + 'static,
    ) -> Self {
        let flag = std::sync::Arc::clone(&running);
        let reader = std::thread::spawn(move || read(output, flag));
        Self {
            backend,
            reader: Some(reader),
            watchdog,
            running,
        }
    }

    /// Spawn the companion reparented into X11 window `parent`.
    pub fn spawn(
        bundle: &EditorBundle,
        parent: usize,
        size: (u32, u32),
        creator: bool,
        read: impl FnOnce(EditorOutput, std::sync::Arc<AtomicBool>) + Send + 'static,
    ) -> Option<Self> {
        Self::spawn_with_context(
            bundle,
            parent,
            size,
            creator,
            EditorOpenContext::default(),
            read,
        )
    }

    fn spawn_with_context(
        bundle: &EditorBundle,
        parent: usize,
        size: (u32, u32),
        creator: bool,
        ctx: EditorOpenContext,
        read: impl FnOnce(EditorOutput, std::sync::Arc<AtomicBool>) + Send + 'static,
    ) -> Option<Self> {
        use std::os::unix::process::CommandExt;
        use std::process::{Command, Stdio};

        let width = size.0.clamp(MIN_WIDTH, MAX_WIDTH);
        let height = size.1.clamp(MIN_HEIGHT, MAX_HEIGHT);
        let mut cmd = Command::new(&bundle.program);
        cmd.process_group(0)
            .arg(parent.to_string())
            .arg(&bundle.assets)
            .arg(if creator { "creator" } else { "graph" })
            .arg("--width")
            .arg(width.to_string())
            .arg("--height")
            .arg(height.to_string())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        configure_linux_editor_env(
            &mut cmd,
            std::env::var_os("WAYLAND_DISPLAY").as_deref(),
            std::env::var_os("XDG_SESSION_TYPE").as_deref(),
            std::env::var_os("WEBKIT_DISABLE_DMABUF_RENDERER").as_deref(),
        );
        let mut child = match cmd.spawn() {
            Ok(child) => child,
            Err(err) => {
                let errno = err.raw_os_error();
                let _outcome = crate::diagnostics::report_fault(
                    crate::diagnostics::HostFault {
                        fault_kind: "editor.spawn_failed".into(),
                        category: "crash".into(),
                        severity: "blocker".into(),
                        surface: ctx.surface.to_owned(),
                        device_name: ctx.device_name.clone(),
                        summary: format!("Failed to spawn manifold-editor: {err}"),
                        details: format!(
                            "program={} assets={} errno={errno:?} error={err}",
                            bundle.program.display(),
                            bundle.assets.display()
                        ),
                        exit_code: errno,
                        probed_paths: ctx.probed_paths.clone(),
                        ..Default::default()
                    },
                    ctx.assets_hint.as_deref().or(Some(bundle.assets.as_path())),
                    ctx.module_path.as_deref(),
                );
                return Self::native_with_banner(parent, size, Some(_outcome.banner), ctx, read);
            }
        };

        let Some(stdout) = child.stdout.take() else {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        };

        let stderr_ring =
            std::sync::Arc::new(Mutex::new(crate::diagnostics::StderrRing::new(8 * 1024)));
        let stderr_thread = child.stderr.take().map(|stderr_pipe| {
            let ring = std::sync::Arc::clone(&stderr_ring);
            std::thread::Builder::new()
                .name("manifold-ed-err".into())
                .spawn(move || {
                    for line in std::io::BufReader::new(stderr_pipe)
                        .lines()
                        .map_while(Result::ok)
                    {
                        eprintln!("[manifold-editor] {line}");
                        if let Ok(mut guard) = ring.lock() {
                            guard.push_line(&line);
                        }
                    }
                })
                .ok()
        });
        let stderr_thread = stderr_thread.flatten();

        let child_pid = child.id() as i32;
        let running = std::sync::Arc::new(AtomicBool::new(true));
        let saw_ready = std::sync::Arc::new(AtomicBool::new(false));
        let timed_out = std::sync::Arc::new(AtomicBool::new(false));
        let backend = std::sync::Arc::new(Mutex::new(LinuxEditor::Child(child)));

        let wd_running = std::sync::Arc::clone(&running);
        let wd_ready = std::sync::Arc::clone(&saw_ready);
        let wd_timed_out = std::sync::Arc::clone(&timed_out);
        let wd_backend = std::sync::Arc::clone(&backend);
        let watchdog = std::thread::Builder::new()
            .name("manifold-ed-wd".into())
            .spawn(move || {
                let steps = LINUX_STARTUP_TIMEOUT_MS / 100;
                for _ in 0..steps {
                    if !wd_running.load(Ordering::Acquire) || wd_ready.load(Ordering::Acquire) {
                        return;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(100));
                }
                if wd_running.load(Ordering::Acquire) && !wd_ready.load(Ordering::Acquire) {
                    let still_child = wd_backend
                        .lock()
                        .is_ok_and(|guard| matches!(&*guard, LinuxEditor::Child(_)));
                    if still_child {
                        wd_timed_out.store(true, Ordering::Release);
                        unsafe {
                            libc::kill(-child_pid, libc::SIGKILL);
                        }
                    }
                }
            })
            .ok();

        let pipe = FallbackPipeReader {
            phase: LinuxReadPhase::Child(stdout),
            backend: std::sync::Arc::clone(&backend),
            running: std::sync::Arc::clone(&running),
            saw_ready,
            timed_out,
            stderr_ring,
            stderr_thread,
            #[cfg(feature = "native-gui")]
            parent,
            #[cfg(feature = "native-gui")]
            size,
            bundle: bundle.clone(),
            ctx,
            ready_tail: Vec::new(),
        };

        Some(Self::with_reader(
            backend,
            Box::new(pipe),
            watchdog,
            running,
            read,
        ))
    }

    pub fn send(&mut self, value: &str) -> bool {
        use std::io::Write;
        let Ok(mut guard) = self.backend.lock() else {
            return false;
        };
        match &mut *guard {
            #[cfg(feature = "native-gui")]
            LinuxEditor::Native(editor) => editor.send(value),
            LinuxEditor::Child(child) => child
                .stdin
                .as_mut()
                .is_some_and(|stdin| writeln!(stdin, "{value}").is_ok() && stdin.flush().is_ok()),
            LinuxEditor::Closed => false,
        }
    }

    pub fn stop(mut self) {
        self.running.store(false, Ordering::Release);
        let _ = self.send(QUIT_COMMAND);
        let taken = self
            .backend
            .lock()
            .ok()
            .map(|mut guard| std::mem::replace(&mut *guard, LinuxEditor::Closed));
        if let Some(backend) = taken {
            match backend {
                #[cfg(feature = "native-gui")]
                LinuxEditor::Native(editor) => editor.stop(),
                LinuxEditor::Child(mut child) => {
                    // WebKit subprocesses can inherit stdout. Retire the owned
                    // process group so the reader reaches EOF before the UI
                    // thread joins it.
                    unsafe {
                        libc::kill(-(child.id() as i32), libc::SIGKILL);
                    }
                    let _ = child.kill();
                    let _ = child.wait();
                }
                LinuxEditor::Closed => {}
            }
        }
        if let Some(reader) = self.reader.take() {
            let _ = reader.join();
        }
        if let Some(watchdog) = self.watchdog.take() {
            let _ = watchdog.join();
        }
    }
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
enum EmbeddedBackend {
    #[cfg(all(target_os = "macos", feature = "native-gui"))]
    Native(manifold_native_gui::macos::MacosEditor),
    #[cfg(all(target_os = "windows", feature = "native-gui"))]
    Native(manifold_native_gui::win32::Win32Editor),
    #[cfg(feature = "webview-editor")]
    WebView(manifold_editor::NativeView),
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
pub struct EditorSession {
    backend: EmbeddedBackend,
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
impl EditorSession {
    /// Open `backend` in NSView/HWND `parent` at logical `size`.
    /// On macOS and Windows, `EditorBackend::Native` draws zero-WebView egui
    /// directly into a child `NSView`/`HWND` with no bundled web assets needed.
    ///
    /// # Safety
    /// `parent` is a live NSView/HWND on this thread, valid until `stop`.
    pub unsafe fn open_embedded(
        backend: EditorBackend,
        bundle: Option<&EditorBundle>,
        parent: usize,
        size: (u32, u32),
        creator: bool,
        on_tick: impl Fn() + 'static,
    ) -> Option<Self> {
        unsafe {
            Self::open_embedded_with_context(
                backend,
                bundle,
                parent,
                size,
                creator,
                EditorOpenContext::default(),
                on_tick,
            )
        }
    }

    /// Open `backend` with host diagnostics context and automatic fallback to
    /// `manifold-native-gui` when embedded WebView open fails.
    ///
    /// # Safety
    /// `parent` is a live NSView/HWND on this thread, valid until `stop`.
    pub unsafe fn open_embedded_with_context(
        backend: EditorBackend,
        bundle: Option<&EditorBundle>,
        parent: usize,
        size: (u32, u32),
        creator: bool,
        ctx: EditorOpenContext,
        on_tick: impl Fn() + 'static,
    ) -> Option<Self> {
        let tick = std::rc::Rc::new(on_tick);
        match backend {
            EditorBackend::Native => unsafe {
                Self::open_native_embedded(parent, size, None, &ctx, tick)
            },
            EditorBackend::WebView => {
                let width = size.0.clamp(MIN_WIDTH, MAX_WIDTH);
                let height = size.1.clamp(MIN_HEIGHT, MAX_HEIGHT);
                let Some(bundle) = bundle else {
                    let _outcome = crate::diagnostics::report_fault(
                        crate::diagnostics::HostFault {
                            fault_kind: "editor.bundle_missing".into(),
                            category: "install".into(),
                            severity: "blocker".into(),
                            surface: ctx.surface.to_owned(),
                            device_name: ctx.device_name.clone(),
                            summary: "WebView UI assets not found next to plug-in".into(),
                            details: "native_editor_bundle returned None".into(),
                            probed_paths: ctx.probed_paths.clone(),
                            ..Default::default()
                        },
                        ctx.assets_hint.as_deref(),
                        ctx.module_path.as_deref(),
                    );
                    return unsafe {
                        Self::open_native_embedded(parent, size, Some(_outcome.banner), &ctx, tick)
                    };
                };
                #[cfg(feature = "webview-editor")]
                {
                    let web_tick = std::rc::Rc::clone(&tick);
                    match unsafe {
                        manifold_editor::NativeView::new(
                            parent,
                            bundle.assets.clone(),
                            width,
                            height,
                            creator,
                            move || web_tick(),
                        )
                    } {
                        Ok(view) => Some(Self {
                            backend: EmbeddedBackend::WebView(view),
                        }),
                        Err(error) => {
                            let _outcome = crate::diagnostics::report_fault(
                                crate::diagnostics::HostFault {
                                    fault_kind: "editor.embedded_open_failed".into(),
                                    category: "crash".into(),
                                    severity: "blocker".into(),
                                    surface: ctx.surface.to_owned(),
                                    device_name: ctx.device_name.clone(),
                                    summary: format!("Embedded WebView failed to open: {error}"),
                                    details: format!(
                                        "assets={} error={error}",
                                        bundle.assets.display()
                                    ),
                                    probed_paths: ctx.probed_paths.clone(),
                                    ..Default::default()
                                },
                                ctx.assets_hint.as_deref().or(Some(bundle.assets.as_path())),
                                ctx.module_path.as_deref(),
                            );
                            unsafe {
                                Self::open_native_embedded(
                                    parent,
                                    size,
                                    Some(_outcome.banner),
                                    &ctx,
                                    tick,
                                )
                            }
                        }
                    }
                }
                #[cfg(not(feature = "webview-editor"))]
                {
                    let _ = (width, height, creator, bundle);
                    let _outcome = crate::diagnostics::report_fault(
                        crate::diagnostics::HostFault {
                            fault_kind: "editor.embedded_open_failed".into(),
                            category: "install".into(),
                            severity: "blocker".into(),
                            surface: ctx.surface.to_owned(),
                            device_name: ctx.device_name.clone(),
                            summary: "WebView editor support is not compiled into this build"
                                .into(),
                            details: "feature `webview-editor` disabled".into(),
                            ..Default::default()
                        },
                        ctx.assets_hint.as_deref(),
                        ctx.module_path.as_deref(),
                    );
                    unsafe {
                        Self::open_native_embedded(parent, size, Some(_outcome.banner), &ctx, tick)
                    }
                }
            }
        }
    }

    unsafe fn open_native_embedded(
        parent: usize,
        size: (u32, u32),
        banner: Option<crate::diagnostics::DiagnosticBanner>,
        ctx: &EditorOpenContext,
        on_tick: std::rc::Rc<dyn Fn()>,
    ) -> Option<Self> {
        #[cfg(all(target_os = "macos", feature = "native-gui"))]
        {
            let width = size.0.clamp(MIN_WIDTH, MAX_WIDTH);
            let height = size.1.clamp(MIN_HEIGHT, MAX_HEIGHT);
            match unsafe {
                manifold_native_gui::macos::MacosEditor::open(parent, width, height, move || {
                    on_tick()
                })
            } {
                Ok(mut editor) => {
                    if let Some(banner) = banner {
                        let _ = editor.send(&banner.to_protocol_line());
                    }
                    Some(Self {
                        backend: EmbeddedBackend::Native(editor),
                    })
                }
                Err(error) => {
                    let _ = crate::diagnostics::report_fault(
                        crate::diagnostics::HostFault {
                            fault_kind: "editor.native_open_failed".into(),
                            category: "crash".into(),
                            severity: "blocker".into(),
                            surface: ctx.surface.to_owned(),
                            device_name: ctx.device_name.clone(),
                            summary: format!("Native macOS editor failed to open: {error}"),
                            details: error.to_string(),
                            ..Default::default()
                        },
                        ctx.assets_hint.as_deref(),
                        ctx.module_path.as_deref(),
                    );
                    None
                }
            }
        }
        #[cfg(all(target_os = "windows", feature = "native-gui"))]
        {
            let width = size.0.clamp(MIN_WIDTH, MAX_WIDTH);
            let height = size.1.clamp(MIN_HEIGHT, MAX_HEIGHT);
            match unsafe {
                manifold_native_gui::win32::Win32Editor::open(parent, width, height, move || {
                    on_tick()
                })
            } {
                Ok(mut editor) => {
                    if let Some(banner) = banner {
                        let _ = editor.send(&banner.to_protocol_line());
                    }
                    Some(Self {
                        backend: EmbeddedBackend::Native(editor),
                    })
                }
                Err(error) => {
                    let _ = crate::diagnostics::report_fault(
                        crate::diagnostics::HostFault {
                            fault_kind: "editor.native_open_failed".into(),
                            category: "crash".into(),
                            severity: "blocker".into(),
                            surface: ctx.surface.to_owned(),
                            device_name: ctx.device_name.clone(),
                            summary: format!("Native Windows editor failed to open: {error}"),
                            details: error.to_string(),
                            ..Default::default()
                        },
                        ctx.assets_hint.as_deref(),
                        ctx.module_path.as_deref(),
                    );
                    None
                }
            }
        }
        #[cfg(not(all(
            any(target_os = "macos", target_os = "windows"),
            feature = "native-gui"
        )))]
        {
            let _ = (parent, size, banner, ctx, on_tick);
            None
        }
    }

    /// # Safety
    /// `parent` is a live NSView/HWND on this thread, valid until `stop`.
    pub unsafe fn embed(
        parent: usize,
        assets: PathBuf,
        width: u32,
        height: u32,
        creator: bool,
        on_tick: impl Fn() + 'static,
    ) -> Option<Self> {
        #[cfg(feature = "webview-editor")]
        {
            match unsafe {
                manifold_editor::NativeView::new(parent, assets, width, height, creator, on_tick)
            } {
                Ok(view) => Some(Self {
                    backend: EmbeddedBackend::WebView(view),
                }),
                Err(error) => {
                    eprintln!("Manifold native editor: {error}");
                    None
                }
            }
        }
        #[cfg(not(feature = "webview-editor"))]
        {
            let _ = (parent, assets, width, height, creator, on_tick);
            None
        }
    }

    pub fn send(&mut self, value: &str) -> bool {
        match &mut self.backend {
            #[cfg(all(
                any(target_os = "macos", target_os = "windows"),
                feature = "native-gui"
            ))]
            EmbeddedBackend::Native(editor) => editor.send(value),
            #[cfg(feature = "webview-editor")]
            EmbeddedBackend::WebView(view) => view.send(value),
            #[allow(unreachable_patterns)]
            _ => {
                let _ = value;
                false
            }
        }
    }

    pub fn poll(&self) -> Vec<String> {
        match &self.backend {
            #[cfg(all(
                any(target_os = "macos", target_os = "windows"),
                feature = "native-gui"
            ))]
            EmbeddedBackend::Native(editor) => editor.poll(),
            #[cfg(feature = "webview-editor")]
            EmbeddedBackend::WebView(view) => view.poll(),
            #[allow(unreachable_patterns)]
            _ => Vec::new(),
        }
    }

    pub fn set_focus(&self, focused: bool) {
        match &self.backend {
            #[cfg(all(
                any(target_os = "macos", target_os = "windows"),
                feature = "native-gui"
            ))]
            EmbeddedBackend::Native(editor) => editor.set_focus(focused),
            #[cfg(feature = "webview-editor")]
            EmbeddedBackend::WebView(view) => {
                if focused {
                    let _ = view.focus();
                }
            }
            #[allow(unreachable_patterns)]
            _ => {
                let _ = focused;
            }
        }
    }

    pub fn handle_key(
        &self,
        key_code: u32,
        text: Option<char>,
        pressed: bool,
        modifier_bits: u32,
    ) -> bool {
        match &self.backend {
            #[cfg(all(
                any(target_os = "macos", target_os = "windows"),
                feature = "native-gui"
            ))]
            EmbeddedBackend::Native(editor) => {
                editor.handle_host_key(key_code, text, pressed, modifier_bits)
            }
            #[allow(unreachable_patterns)]
            _ => {
                let _ = (key_code, text, pressed, modifier_bits);
                false
            }
        }
    }

    pub fn stop(self) {
        match self.backend {
            #[cfg(all(
                any(target_os = "macos", target_os = "windows"),
                feature = "native-gui"
            ))]
            EmbeddedBackend::Native(editor) => editor.stop(),
            #[cfg(feature = "webview-editor")]
            EmbeddedBackend::WebView(view) => view.stop(),
            #[allow(unreachable_patterns)]
            _ => {}
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
struct ControlMetaKey {
    id: u32,
    node_id: u32,
    param_id: u32,
    min_bits: u64,
    max_bits: u64,
    discrete: bool,
}

/// Cached non-control presentation state + last-pushed normalized control values
/// used by `EditorLink::send_state` to downgrade parameter-only updates into
/// lightweight `parameters-delta` messages across CLAP, VST3, and AUv3.
#[derive(Clone, Debug)]
struct ParameterDeltaCache {
    non_control_fields: serde_json::Map<String, Value>,
    controls_meta: Vec<ControlMetaKey>,
    last_normalized: Vec<f32>,
}

enum StateUpdatePlan {
    FullState,
    NoChange,
    ParameterDeltas(Vec<(u32, u32, f32)>),
}

impl ParameterDeltaCache {
    fn capture(document: &Value) -> Option<Self> {
        let obj = document.as_object()?;
        let controls = obj.get("controls")?.as_array()?;
        let mut non_control_fields = serde_json::Map::with_capacity(obj.len());
        for (k, v) in obj {
            if k != "controls" && k != "device" {
                non_control_fields.insert(k.clone(), v.clone());
            }
        }
        let mut controls_meta = Vec::with_capacity(controls.len());
        let mut last_normalized = Vec::with_capacity(controls.len());
        for c in controls {
            let id = u32::try_from(c["id"].as_u64()?).ok()?;
            let node_id = u32::try_from(c["nodeId"].as_u64()?).ok()?;
            let param_id = u32::try_from(c["parameterId"].as_u64()?).ok()?;
            let min = c["min"].as_f64()?;
            let max = c["max"].as_f64()?;
            let discrete = c["discrete"].as_bool().unwrap_or(false);
            let normalized = c["normalized"].as_f64()? as f32;
            controls_meta.push(ControlMetaKey {
                id,
                node_id,
                param_id,
                min_bits: min.to_bits(),
                max_bits: max.to_bits(),
                discrete,
            });
            last_normalized.push(normalized);
        }
        Some(Self {
            non_control_fields,
            controls_meta,
            last_normalized,
        })
    }

    fn plan_update(&self, document: &Value) -> StateUpdatePlan {
        let Some(obj) = document.as_object() else {
            return StateUpdatePlan::FullState;
        };
        let Some(controls) = obj.get("controls").and_then(Value::as_array) else {
            return StateUpdatePlan::FullState;
        };
        if controls.len() != self.controls_meta.len() {
            return StateUpdatePlan::FullState;
        }
        let non_ctrl_count = obj
            .keys()
            .filter(|k| k.as_str() != "controls" && k.as_str() != "device")
            .count();
        if non_ctrl_count != self.non_control_fields.len() {
            return StateUpdatePlan::FullState;
        }
        for (k, v) in obj {
            if k == "controls" || k == "device" {
                continue;
            }
            if self.non_control_fields.get(k) != Some(v) {
                return StateUpdatePlan::FullState;
            }
        }
        let mut deltas = Vec::new();
        for (idx, c) in controls.iter().enumerate() {
            let (Some(id), Some(node_id), Some(param_id), Some(min), Some(max), Some(norm)) = (
                c["id"].as_u64().and_then(|v| u32::try_from(v).ok()),
                c["nodeId"].as_u64().and_then(|v| u32::try_from(v).ok()),
                c["parameterId"]
                    .as_u64()
                    .and_then(|v| u32::try_from(v).ok()),
                c["min"].as_f64(),
                c["max"].as_f64(),
                c["normalized"].as_f64(),
            ) else {
                return StateUpdatePlan::FullState;
            };
            let discrete = c["discrete"].as_bool().unwrap_or(false);
            let meta = ControlMetaKey {
                id,
                node_id,
                param_id,
                min_bits: min.to_bits(),
                max_bits: max.to_bits(),
                discrete,
            };
            if self.controls_meta[idx] != meta {
                return StateUpdatePlan::FullState;
            }
            let norm_f32 = norm as f32;
            if (norm_f32 - self.last_normalized[idx]).abs() > 1e-6 {
                deltas.push((node_id, param_id, norm_f32));
            }
        }
        if deltas.is_empty() {
            StateUpdatePlan::NoChange
        } else {
            StateUpdatePlan::ParameterDeltas(deltas)
        }
    }

    fn apply_deltas(&mut self, deltas: &[(u32, u32, f32)]) {
        for &(node_id, param_id, norm) in deltas {
            for (idx, meta) in self.controls_meta.iter().enumerate() {
                if meta.node_id == node_id && meta.param_id == param_id {
                    self.last_normalized[idx] = norm;
                }
            }
        }
    }
}

/// The host side of one editor connection: the session, whether the editor
/// has announced itself, and whether it was opened in creator mode.
pub struct EditorLink {
    session: Mutex<Option<EditorSession>>,
    last_state_cache: Mutex<Option<ParameterDeltaCache>>,
    ready: AtomicBool,
    needs_face: AtomicBool,
    creator: AtomicBool,
}

impl Default for EditorLink {
    fn default() -> Self {
        Self::new()
    }
}

impl EditorLink {
    pub const fn new() -> Self {
        Self {
            session: Mutex::new(None),
            last_state_cache: Mutex::new(None),
            ready: AtomicBool::new(false),
            needs_face: AtomicBool::new(true),
            creator: AtomicBool::new(false),
        }
    }

    /// True when a session is installed (or the lock is unusable), so a
    /// second attach must be refused.
    pub fn is_open(&self) -> bool {
        self.session
            .lock()
            .map_or(true, |session| session.is_some())
    }

    /// Install a freshly opened session. Refuses (and stops it) if another
    /// session won the race.
    pub fn install(&self, session: EditorSession, creator: bool) -> bool {
        let Ok(mut slot) = self.session.lock() else {
            session.stop();
            return false;
        };
        if slot.is_some() {
            drop(slot);
            session.stop();
            return false;
        }
        self.creator.store(creator, Ordering::Release);
        *slot = Some(session);
        true
    }

    pub fn mark_ready(&self) {
        if let Ok(mut cache) = self.last_state_cache.lock() {
            *cache = None;
        }
        self.needs_face.store(true, Ordering::Release);
        self.ready.store(true, Ordering::Release);
    }

    pub fn is_ready(&self) -> bool {
        self.ready.load(Ordering::Acquire)
    }

    pub fn is_creator(&self) -> bool {
        self.creator.load(Ordering::Acquire)
    }

    pub fn command(&self, value: &str) -> bool {
        self.session
            .lock()
            .ok()
            .and_then(|mut session| session.as_mut().map(|session| session.send(value)))
            .unwrap_or(false)
    }

    pub fn status(&self, message: &str) {
        self.command(&json!({"kind": "status", "message": message}).to_string());
    }

    pub fn resize(&self, width: u32, height: u32) -> bool {
        self.command(&json!({"kind": "resize", "width": width, "height": height}).to_string())
    }

    pub fn set_scale(&self, pixels_per_point: f32) -> bool {
        self.command(&json!({"kind": "scale", "pixelsPerPoint": pixels_per_point}).to_string())
    }

    pub fn capture_result(&self, ok: bool, message: &str) {
        self.command(&json!({"kind": "capture-result", "ok": ok, "message": message}).to_string());
    }

    pub fn resource_result(&self, request_id: Option<u64>, ok: bool, error: Option<&str>) {
        let mut msg = serde_json::Map::new();
        msg.insert("kind".into(), json!("resource-result"));
        msg.insert("ok".into(), json!(ok));
        if let Some(id) = request_id {
            msg.insert("requestId".into(), json!(id));
        }
        if let Some(err) = error {
            msg.insert("error".into(), json!(err));
        }
        self.command(&Value::Object(msg).to_string());
    }

    pub fn network_status(&self, status: &NetworkStatus) -> bool {
        self.command(&json!({"kind": "network-status", "network": status.to_json()}).to_string())
    }

    pub fn quality_status(&self, quality: &Value) -> bool {
        self.command(&json!({"kind": "quality-status", "quality": quality}).to_string())
    }

    /// Push incremental event-driven parameter value changes `(node_id, param_id, normalized)`
    /// without resending the full presentation document.
    pub fn send_parameter_deltas(&self, changes: &[(u32, u32, f32)]) -> bool {
        if changes.is_empty() || !self.is_ready() {
            return true;
        }
        self.command(&json!({"kind": "parameters-delta", "changes": changes}).to_string())
    }

    /// Send the immutable, compiled-in editor definition once per attach,
    /// automatically downgrading parameter-only subsequent ticks to
    /// `parameters-delta` frames (and skipping identical no-op ticks).
    pub fn send_state(&self, mut document: Value, editor: &[u8]) -> bool {
        let is_creator = self.is_creator();
        let initial =
            !editor.is_empty() && !is_creator && self.needs_face.swap(false, Ordering::AcqRel);

        if !initial && !is_creator {
            let plan = self
                .last_state_cache
                .lock()
                .ok()
                .and_then(|cache| cache.as_ref().map(|c| c.plan_update(&document)));
            match plan {
                Some(StateUpdatePlan::NoChange) => return true,
                Some(StateUpdatePlan::ParameterDeltas(deltas)) => {
                    let sent = self.send_parameter_deltas(&deltas);
                    if sent
                        && let Ok(mut cache) = self.last_state_cache.lock()
                        && let Some(c) = cache.as_mut()
                    {
                        c.apply_deltas(&deltas);
                    }
                    return sent;
                }
                Some(StateUpdatePlan::FullState) | None => {}
            }
        }

        if initial {
            document["device"] =
                serde_json::from_slice(editor).expect("compiled editor definition");
        }
        let next_cache = if !is_creator {
            ParameterDeltaCache::capture(&document)
        } else {
            None
        };
        let sent = self.command(&json!({"kind": "state", "document": document}).to_string());
        if sent {
            if let Ok(mut cache) = self.last_state_cache.lock() {
                *cache = next_cache;
            }
        } else if initial {
            self.needs_face.store(true, Ordering::Release);
        }
        sent
    }

    pub fn creator_result(&self, id: u64, error: Option<&str>, document: Option<&Value>) {
        self.command(
            &json!({"kind": "creator-result", "id": id, "error": error, "document": document})
                .to_string(),
        );
    }

    /// Drain lines from an embedded view. `None` when the session is busy:
    /// WebView2 can pump host messages while evaluating JS, so a nested host
    /// callback must wait for the next tick instead of blocking on the lock.
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    pub fn poll(&self) -> Option<Vec<String>> {
        let session = self.session.try_lock().ok()?;
        Some(
            session
                .as_ref()
                .map(EditorSession::poll)
                .unwrap_or_default(),
        )
    }

    #[cfg(any(target_os = "macos", target_os = "windows"))]
    pub fn set_focus(&self, focused: bool) {
        if let Ok(session) = self.session.try_lock()
            && let Some(session) = session.as_ref()
        {
            session.set_focus(focused);
        }
    }

    #[cfg(any(target_os = "macos", target_os = "windows"))]
    pub fn handle_key(
        &self,
        key_code: u32,
        text: Option<char>,
        pressed: bool,
        modifier_bits: u32,
    ) -> bool {
        let Ok(session) = self.session.try_lock() else {
            return false;
        };
        session
            .as_ref()
            .is_some_and(|session| session.handle_key(key_code, text, pressed, modifier_bits))
    }

    /// Close the editor and join its reader. Safe to call repeatedly.
    pub fn close(&self) {
        self.ready.store(false, Ordering::Release);
        if let Ok(mut cache) = self.last_state_cache.lock() {
            *cache = None;
        }
        let session = self
            .session
            .lock()
            .ok()
            .and_then(|mut session| session.take());
        if let Some(session) = session {
            session.stop();
        }
    }
}

/// Outcome of a creator edit, ready for `EditorLink::creator_result`.
pub struct CreatorOutcome {
    pub id: u64,
    pub error: Option<&'static str>,
    /// Parameter paths the edit touched, echoed to the host on success.
    pub paths: Vec<String>,
}

/// At most one creator edit in flight per editor.
#[derive(Default)]
pub struct CreatorEdits {
    pending: Mutex<Option<(u64, u64, Vec<String>)>>,
}

impl CreatorEdits {
    pub fn new() -> Self {
        Self::default()
    }

    /// Start editor request `id`. Returns an immediate failure to report, or
    /// `None` once the edit is queued for `poll`.
    pub fn begin(
        &self,
        id: u64,
        command: Value,
        request: impl FnOnce(Value) -> Result<u64, &'static str>,
    ) -> Option<CreatorOutcome> {
        let fail = |error| {
            Some(CreatorOutcome {
                id,
                error: Some(error),
                paths: Vec::new(),
            })
        };
        let Ok(mut pending) = self.pending.lock() else {
            return fail("Creator edit state unavailable");
        };
        if pending.is_some() {
            return fail("Another creator edit is pending");
        }
        let paths = manifold_project_js::publication::creator_parameter_paths(&command);
        match request(command) {
            Ok(generation) => {
                *pending = Some((id, generation, paths));
                None
            }
            Err(error) => fail(error),
        }
    }

    /// Resolve the pending edit. `status` returns `None` while the audio host
    /// is still working, else whether it accepted the edit.
    pub fn poll(
        &self,
        status: impl FnOnce(u64) -> Option<bool>,
        rejected: &'static str,
    ) -> Option<CreatorOutcome> {
        let (id, generation, _) = self.pending.lock().ok()?.clone()?;
        let accepted = status(generation)?;
        let (_, _, paths) = self.pending.lock().ok()?.take()?;
        Some(CreatorOutcome {
            id,
            error: (!accepted).then_some(rejected),
            paths,
        })
    }
}

/// Host parameter values a successful creator edit changed, so the format
/// can announce them to the DAW as begin/perform/end gestures.
pub fn creator_parameter_updates(document: Option<&Value>, paths: &[String]) -> Vec<(u32, f64)> {
    let Some(view) = document else {
        return Vec::new();
    };
    let registry = crate::default_node_registry();
    paths
        .iter()
        .filter_map(|path| {
            manifold_project_js::publication::creator_host_parameter_with_registry(
                view, path, &registry,
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(value: Value) -> String {
        let mut value = value;
        value["version"] = json!(1);
        value.to_string()
    }

    #[test]
    fn chunked_import_reassembles_and_rejects_bad_transfers() {
        let mut inbox = EditorInbox::new();
        let project = b"{\"signal\":{}}".repeat(400);
        assert!(
            inbox
                .decode(&line(
                    json!({"kind":"import-start","name":"p.json","size":project.len()})
                ))
                .is_none()
        );
        for chunk in project.chunks(2048) {
            let data = base64::engine::general_purpose::STANDARD.encode(chunk);
            assert!(
                inbox
                    .decode(&line(json!({"kind":"import-chunk","data":data})))
                    .is_none()
            );
        }
        assert_eq!(
            inbox.decode(&line(json!({"kind":"import-end"}))),
            Some(EditorRequest::Import(Ok(ProjectImport {
                name: "p.json".into(),
                bytes: project.clone()
            })))
        );

        inbox.decode(&line(json!({"kind":"import-start","name":"p","size":2})));
        let data = base64::engine::general_purpose::STANDARD.encode(b"abc");
        assert_eq!(
            inbox.decode(&line(json!({"kind":"import-chunk","data":data}))),
            Some(EditorRequest::Import(Err(
                "project transfer exceeded its size"
            )))
        );
        assert!(inbox.decode(&line(json!({"kind":"import-end"}))).is_none());

        inbox.decode(&line(json!({"kind":"import-start","name":"p","size":4})));
        let data = base64::engine::general_purpose::STANDARD.encode(b"ab");
        inbox.decode(&line(json!({"kind":"import-chunk","data":data})));
        assert_eq!(
            inbox.decode(&line(json!({"kind":"import-end"}))),
            Some(EditorRequest::Import(Err("project transfer incomplete")))
        );
    }

    #[test]
    fn parameter_gestures_reject_non_host_ids_and_out_of_range_values() {
        let mut inbox = EditorInbox::new();
        let id = HOST_SLOT_BASE + 3;
        assert_eq!(
            inbox.decode(&line(json!({"kind":"parameter","id":id,"value":0.25}))),
            Some(EditorRequest::Gesture {
                kind: GestureKind::Value,
                id,
                value: 0.25
            })
        );
        assert!(
            inbox
                .decode(&line(json!({"kind":"parameter","id":id,"value":1.5})))
                .is_none()
        );
        assert!(
            inbox
                .decode(&line(json!({"kind":"gesture-begin","id":3})))
                .is_none()
        );
        assert!(
            inbox
                .decode(&json!({"kind":"gesture-begin","id":id,"version":2}).to_string())
                .is_none()
        );
        assert_eq!(
            inbox.decode(&line(
                json!({"kind":"parameter-context-menu","id":id,"x":142.6,"y":88.2})
            )),
            Some(EditorRequest::ParameterContextMenu { id, x: 143, y: 88 })
        );
        assert!(
            inbox
                .decode(&line(
                    json!({"kind":"parameter-context-menu","id":3,"x":10,"y":20})
                ))
                .is_none()
        );
        assert!(
            inbox
                .decode(&line(
                    json!({"kind":"parameter-context-menu","id":id,"x":"bad","y":20})
                ))
                .is_none()
        );
    }

    #[test]
    fn child_editor_bundle_supports_overrides_sibling_and_embedded_fallback() {
        let base = std::env::temp_dir().join(format!(
            "manifold-editor-bundle-test-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&base);
        let mod_dir = base.join("lib/clap");
        let libexec = base.join("libexec");
        let sibling_assets = mod_dir.join("assets");
        let custom_assets = base.join("share/manifold/editor");
        std::fs::create_dir_all(&mod_dir).unwrap();
        std::fs::create_dir_all(&libexec).unwrap();
        std::fs::create_dir_all(&custom_assets).unwrap();

        let override_bin = libexec.join("manifold-editor");
        std::fs::write(&override_bin, b"#!/bin/sh\n").unwrap();
        std::fs::write(custom_assets.join("index.html"), b"<html></html>").unwrap();

        // 1. Missing binary -> None.
        assert!(
            child_editor_bundle_with_overrides(&mod_dir, sibling_assets.clone(), None, None)
                .is_none()
        );

        // 2. Override binary + no on-disk assets -> falls back to `--embedded`.
        let embedded = child_editor_bundle_with_overrides(
            &mod_dir,
            sibling_assets.clone(),
            Some(override_bin.clone()),
            None,
        )
        .expect("override bin with embedded fallback");
        assert_eq!(embedded.program, override_bin);
        assert_eq!(embedded.assets, PathBuf::from("--embedded"));

        // 3. Override binary + override assets dir -> uses custom assets dir.
        let custom = child_editor_bundle_with_overrides(
            &mod_dir,
            sibling_assets.clone(),
            Some(override_bin.clone()),
            Some(custom_assets.clone()),
        )
        .expect("override bin + custom assets");
        assert_eq!(custom.program, override_bin);
        assert_eq!(custom.assets, custom_assets);

        // 4. Classic sibling layout still works with zero overrides.
        let sibling_bin = mod_dir.join(CHILD_EDITOR_BINARY);
        std::fs::write(&sibling_bin, b"#!/bin/sh\n").unwrap();
        std::fs::create_dir_all(&sibling_assets).unwrap();
        std::fs::write(sibling_assets.join("index.html"), b"<html></html>").unwrap();
        let classic =
            child_editor_bundle_with_overrides(&mod_dir, sibling_assets.clone(), None, None)
                .expect("classic sibling layout");
        assert_eq!(classic.program, sibling_bin);
        assert_eq!(classic.assets, sibling_assets);

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn discover_full_ui_dir_resolves_vst3_macos_clap_and_sibling_layouts() {
        let root = std::env::temp_dir().join(format!(
            "manifold-full-ui-dir-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));

        // 1. VST3 layout: Plugin.vst3/Contents/x86_64-linux/Plugin.so + Contents/Resources/assets/index.html
        let vst_bin_dir = root.join("Synth.vst3/Contents/x86_64-linux");
        let vst_assets = root.join("Synth.vst3/Contents/Resources/assets");
        std::fs::create_dir_all(&vst_bin_dir).unwrap();
        std::fs::create_dir_all(&vst_assets).unwrap();
        let vst_so = vst_bin_dir.join("Synth.so");
        std::fs::write(&vst_so, b"elf").unwrap();
        std::fs::write(vst_assets.join("index.html"), b"<html></html>").unwrap();
        assert_eq!(
            discover_full_ui_dir_with_override(Some(&vst_so), None),
            Some(vst_assets.canonicalize().unwrap())
        );

        // 2. macOS CLAP bundle directory: Synth.clap/Contents/Resources/assets/index.html
        let mac_clap = root.join("Synth.clap");
        let mac_assets = mac_clap.join("Contents/Resources/assets");
        std::fs::create_dir_all(&mac_assets).unwrap();
        std::fs::write(mac_assets.join("index.html"), b"<html></html>").unwrap();
        assert_eq!(
            discover_full_ui_dir_with_override(Some(&mac_clap), None),
            Some(mac_assets.canonicalize().unwrap())
        );

        // 3. Linux/Windows CLAP sibling: dir/Synth.clap + dir/assets/index.html
        let lin_dir = root.join("linux-clap");
        let lin_assets = lin_dir.join("assets");
        std::fs::create_dir_all(&lin_assets).unwrap();
        let lin_clap = lin_dir.join("Synth.clap");
        std::fs::write(&lin_clap, b"elf").unwrap();
        std::fs::write(lin_assets.join("index.html"), b"<html></html>").unwrap();
        assert_eq!(
            discover_full_ui_dir_with_override(Some(&lin_clap), None),
            Some(lin_assets.canonicalize().unwrap())
        );

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn resize_policy_handles_side_grips_corner_drags_and_clamping() {
        let json = br#"{"presentation":{"webView":{"width":960,"height":600,"resizable":true,"preserveAspectRatio":true,"minWidth":640,"minHeight":400,"maxWidth":1600,"maxHeight":1000}}}"#;
        let policy = resize_policy(json, false);
        assert!(policy.resizable);
        assert!(policy.preserve_aspect_ratio);
        assert_eq!((policy.aspect_width, policy.aspect_height), (8, 5));

        // Width-only side-grip drag smoothly scales height instead of snapping back.
        assert_eq!(policy.constrain_size((960, 600), (1120, 600)), (1120, 700));
        // Height-only side-grip drag smoothly scales width instead of snapping back.
        assert_eq!(policy.constrain_size((960, 600), (960, 750)), (1200, 750));
        // Corner drag follows larger relative axis delta.
        assert_eq!(policy.constrain_size((960, 600), (1280, 780)), (1280, 800));
        // Clamps past max/min while preserving aspect ratio.
        assert_eq!(policy.constrain_size((960, 600), (2200, 600)), (1600, 1000));
        assert_eq!(policy.constrain_size((960, 600), (960, 200)), (640, 400));

        // Strictly idempotent under 1px integer rounding (8:5 ratio: 961x600 -> 961x601 -> 961x601).
        let first = policy.constrain_size((960, 600), (961, 600));
        assert_eq!(first, (961, 601));
        assert_eq!(policy.constrain_size((960, 600), first), first);
        assert_eq!(policy.constrain_size(first, first), first);

        // Fixed-size webview honors resizable: false.
        let fixed = resize_policy(
            br#"{"presentation":{"webView":{"width":800,"height":500,"resizable":false}}}"#,
            false,
        );
        assert!(!fixed.resizable);
        assert_eq!(fixed.constrain_size((800, 500), (1000, 700)), (800, 500));
    }

    #[test]
    fn preferred_size_reads_authored_webview_dimensions_and_clamps() {
        let authored = serde_json::to_vec(&json!({
            "presentation": {
                "webView": { "version": 1, "width": 1440, "height": 900 }
            }
        }))
        .unwrap();
        assert_eq!(preferred_size(&authored, false), (1440, 900));

        let height_only = serde_json::to_vec(&json!({
            "presentation": {
                "webView": { "version": 1, "height": 860 }
            }
        }))
        .unwrap();
        assert_eq!(preferred_size(&height_only, false), (WIDTH, 860));

        let out_of_bounds = serde_json::to_vec(&json!({
            "presentation": {
                "webView": { "version": 1, "width": 9999, "height": 50 }
            }
        }))
        .unwrap();
        assert_eq!(
            preferred_size(&out_of_bounds, false),
            (MAX_WIDTH, MIN_HEIGHT)
        );
        assert_eq!(preferred_size(b"{}", false), (WIDTH, HEIGHT));
    }

    #[test]
    fn modulation_preset_command_and_chunked_resource_protocol_validate_and_decode() {
        let mut inbox = EditorInbox::new();

        // 1. Live modulation routes: set, remove, clear, plus out-of-range rejection.
        let req = inbox.decode(&line(json!({
            "kind": "mod-set-route",
            "slot": 2,
            "srcSlot": 1,
            "dstNodeId": 4,
            "dstParamId": 0,
            "amount": 0.5,
            "bipolar": true,
            "stereo": true,
            "scale": "log",
            "min": 20.0,
            "max": 20000.0,
            "auxSrcSlot": 3,
            "auxAmount": 0.75,
            "id": "lfo1->cutoff"
        })));
        match req {
            Some(EditorRequest::ModRouteSet(edit)) => {
                assert_eq!(edit.slot, 2);
                assert_eq!(edit.src_slot, 1);
                assert_eq!(edit.dst_node, 4);
                assert_eq!(edit.dst_param, 0);
                assert!((edit.amount - 0.5).abs() < 1e-6);
                assert!(edit.bipolar && edit.stereo);
                assert_eq!(edit.scale, 1);
                assert_eq!(edit.aux_src_slot, Some(3));
                assert_eq!(edit.id.as_deref(), Some("lfo1->cutoff"));
            }
            other => panic!("expected ModRouteSet, got {other:?}"),
        }
        assert!(
            inbox
                .decode(&line(json!({
                    "kind": "mod-set-route",
                    "slot": 999,
                    "srcSlot": 0,
                    "dstNodeId": 4,
                    "dstParamId": 0,
                    "amount": 0.5
                })))
                .is_none()
        );
        assert_eq!(
            inbox.decode(&line(json!({"kind": "mod-remove-route", "slot": 2}))),
            Some(EditorRequest::ModRouteRemove { slot: 2 })
        );
        assert_eq!(
            inbox.decode(&line(json!({"kind": "mod-clear-routes"}))),
            Some(EditorRequest::ModRoutesClear)
        );

        // 2. Factory presets by index or name; reject empty.
        assert_eq!(
            inbox.decode(&line(json!({"kind": "preset-apply", "name": "Warm Pad"}))),
            Some(EditorRequest::PresetApply {
                index: None,
                name: Some("Warm Pad".into())
            })
        );
        assert_eq!(
            inbox.decode(&line(json!({"kind": "preset-apply", "index": 3}))),
            Some(EditorRequest::PresetApply {
                index: Some(3),
                name: None
            })
        );
        assert!(
            inbox
                .decode(&line(json!({"kind": "preset-apply"})))
                .is_none()
        );

        // 3. Chunked custom node resource transfer (> MAX_LINE total, chunked <= MAX_CHUNK).
        let floats: Vec<f32> = (0..1500).map(|i| (i as f32) * 0.001).collect();
        let mut raw = Vec::with_capacity(floats.len() * 4);
        for f in &floats {
            raw.extend_from_slice(&f.to_le_bytes());
        }
        let editor_meta = json!({
            "fieldName": "Neon Canopy",
            "siteIds": ["site-a", "site-b"],
        });
        let editor_meta_bytes = serde_json::to_vec(&editor_meta).unwrap();
        assert!(
            inbox
                .decode(&line(json!({
                    "kind": "resource-start",
                    "requestId": 42,
                    "nodeIds": [4, 5],
                    "slot": 1,
                    "resourceKind": 1,
                    "meta": [1.0, 1500.0],
                    "size": raw.len(),
                    "editorMetaSize": editor_meta_bytes.len()
                })))
                .is_none()
        );
        for chunk in raw.chunks(2048) {
            let b64 = base64::engine::general_purpose::STANDARD.encode(chunk);
            let msg = line(json!({"kind": "resource-chunk", "data": b64}));
            assert!(msg.len() <= MAX_LINE);
            assert!(inbox.decode(&msg).is_none());
        }
        for chunk in editor_meta_bytes.chunks(2048) {
            let b64 = base64::engine::general_purpose::STANDARD.encode(chunk);
            let msg = line(json!({"kind": "resource-meta-chunk", "data": b64}));
            assert!(msg.len() <= MAX_LINE);
            assert!(inbox.decode(&msg).is_none());
        }
        let finished = inbox.decode(&line(json!({"kind": "resource-end"})));
        assert_eq!(
            finished,
            Some(EditorRequest::ResourceUpload {
                request_id: Some(42),
                result: Ok(NodeResourceUpload {
                    node_ids: vec![4, 5],
                    slot: 1,
                    kind: 1,
                    meta: vec![1.0, 1500.0],
                    data: floats.clone(),
                    editor_meta: Some(editor_meta),
                }),
            })
        );
        if let Some(EditorRequest::ResourceUpload {
            result: Ok(upload), ..
        }) = finished
        {
            let encoded = upload.encode_binary();
            assert_eq!(NodeResourceUpload::decode_binary(&encoded), Some(upload));
        }

        // Reject NaN payload inside resource chunks.
        let nan_bytes = f32::NAN.to_le_bytes();
        assert!(
            inbox
                .decode(&line(json!({
                    "kind": "resource-start",
                    "nodeIds": [4],
                    "slot": 0,
                    "resourceKind": 9,
                    "meta": [],
                    "size": 4
                })))
                .is_none()
        );
        assert!(
            inbox
                .decode(&line(json!({
                    "kind": "resource-chunk",
                    "data": base64::engine::general_purpose::STANDARD.encode(nan_bytes)
                })))
                .is_none()
        );
        assert_eq!(
            inbox.decode(&line(json!({"kind": "resource-end"}))),
            Some(EditorRequest::ResourceUpload {
                request_id: None,
                result: Err("node resource contains non-finite values"),
            })
        );

        // 4. Generic node command.
        assert_eq!(
            inbox.decode(&line(json!({
                "kind": "node-command",
                "nodeIds": [6, 7],
                "op": 2,
                "args": [0.0, 1.0, 0.5]
            }))),
            Some(EditorRequest::NodeCommand {
                node_ids: vec![6, 7],
                op: 2,
                args: vec![0.0, 1.0, 0.5],
            })
        );
        assert!(
            inbox
                .decode(&line(json!({
                    "kind": "node-command",
                    "nodeIds": [],
                    "op": 2,
                    "args": []
                })))
                .is_none()
        );
    }

    #[test]
    fn network_and_quality_ipc_decode_and_validate() {
        let mut inbox = EditorInbox::new();

        // 1. network.configure with all fields
        assert_eq!(
            inbox.decode(&line(json!({
                "kind": "network.configure",
                "oscEnabled": true,
                "oscPort": 9000,
                "oscQueryEnabled": true,
                "oscQueryPort": 9001,
                "oscFeedbackTarget": "127.0.0.1:9002",
                "linkEnabled": true,
                "linkTempoSync": true,
                "remoteUiEnabled": true,
                "remoteUiPort": 9003,
                "remoteBindAddr": "0.0.0.0"
            }))),
            Some(EditorRequest::NetworkConfigure(NetworkConfig {
                osc_enabled: true,
                osc_port: 9000,
                osc_query_enabled: true,
                osc_query_port: 9001,
                osc_feedback_target: Some("127.0.0.1:9002".into()),
                link_enabled: true,
                link_tempo_sync: true,
                remote_ui_enabled: true,
                remote_ui_port: 9003,
                remote_bind_addr: Some("0.0.0.0".into()),
                mcp_enabled: false,
                mcp_port: 0,
                mcp_bind_addr: None,
                ..NetworkConfig::default()
            }))
        );

        // 1b. Wrapped config object (what web/src/plugin-runtime.js sends).
        assert_eq!(
            inbox.decode(&line(json!({
                "version": 1,
                "kind": "network-configure",
                "config": {
                    "mcpEnabled": true,
                    "mcpPort": 4791,
                    "remoteUiEnabled": true,
                    "remoteUiPort": 4780,
                    "remoteBindAddr": "0.0.0.0",
                    "oscEnabled": true,
                    "oscPort": 9000
                }
            }))),
            Some(EditorRequest::NetworkConfigure(NetworkConfig {
                osc_enabled: true,
                osc_port: 9000,
                osc_query_enabled: false,
                osc_query_port: 0,
                osc_feedback_target: None,
                link_enabled: false,
                link_tempo_sync: false,
                remote_ui_enabled: true,
                remote_ui_port: 4780,
                remote_bind_addr: Some("0.0.0.0".into()),
                mcp_enabled: true,
                mcp_port: 4791,
                mcp_bind_addr: None,
                ..NetworkConfig::default()
            }))
        );

        // Omitted fields default strictly to OFF and ephemeral port 0.
        assert_eq!(
            inbox.decode(&line(json!({
                "kind": "network.configure",
                "oscFeedbackTarget": "",
                "remoteBindAddr": "  "
            }))),
            Some(EditorRequest::NetworkConfigure(NetworkConfig::default()))
        );

        // Invalid types or out-of-range ports are rejected.
        assert!(
            inbox
                .decode(&line(
                    json!({"kind": "network.configure", "oscPort": 70000})
                ))
                .is_none()
        );
        assert!(
            inbox
                .decode(&line(
                    json!({"kind": "network.configure", "remoteUiPort": 70000})
                ))
                .is_none()
        );
        assert!(
            inbox
                .decode(&line(
                    json!({"kind": "network.configure", "oscEnabled": "yes"})
                ))
                .is_none()
        );
        assert!(
            inbox
                .decode(&line(
                    json!({"kind": "network.configure", "remoteUiEnabled": "yes"})
                ))
                .is_none()
        );

        // 2. network.status
        assert_eq!(
            inbox.decode(&line(json!({"kind": "network.status"}))),
            Some(EditorRequest::NetworkStatus)
        );
        assert_eq!(
            network_status_json(&NetworkStatus::default()),
            json!({
                "active": false,
                "oscPort": 0,
                "oscQueryUrl": null,
                "linkPeers": 0,
                "linkTempo": null,
                "paramCount": 0,
                "remoteUiEnabled": false,
                "remoteUiUrl": null,
                "remoteWsUrl": null,
                "reachableUrls": [],
                "hasFullUi": false,
                "remoteClients": 0,
                "mcpEnabled": false,
                "mcpUrl": null,
                "mcpToken": null,
                "mcpInstanceId": null,
                "sessionInstanceId": null,
                "error": null
            })
        );

        // 3. quality.setMode accepts strings ("auto"|"studio"|"live"|"eco") and 0..=3.
        for (raw, expected) in [
            (json!("auto"), QualityMode::Auto),
            (json!("studio"), QualityMode::Studio),
            (json!("LIVE"), QualityMode::Live),
            (json!("eco"), QualityMode::Eco),
            (json!(0), QualityMode::Auto),
            (json!(1), QualityMode::Studio),
            (json!(2), QualityMode::Live),
            (json!(3), QualityMode::Eco),
        ] {
            assert_eq!(
                inbox.decode(&line(json!({"kind": "quality.setMode", "mode": raw}))),
                Some(EditorRequest::QualitySetMode(expected))
            );
        }

        // Invalid quality modes are rejected cleanly.
        for bad in [json!(4), json!(-1), json!(1.5), json!("ultra"), json!(null)] {
            assert!(
                inbox
                    .decode(&line(json!({"kind": "quality.setMode", "mode": bad})))
                    .is_none(),
                "expected {bad:?} to be rejected"
            );
        }
    }

    #[test]
    fn import_start_rejects_oversized_length_without_allocating() {
        let mut inbox = EditorInbox::new();
        let huge = format!(
            "{{\"version\":1,\"kind\":\"import-start\",\"name\":\"evil.manifold\",\"size\":{}}}",
            4_611_686_018_427_387_904_u64
        );
        assert_eq!(
            inbox.decode(&huge),
            Some(EditorRequest::Import(Err(
                "invalid project import description"
            )))
        );
        let just_over = format!(
            "{{\"version\":1,\"kind\":\"import-start\",\"name\":\"big.manifold\",\"size\":{}}}",
            MAX_IMPORT_BYTES + 1
        );
        assert_eq!(
            inbox.decode(&just_over),
            Some(EditorRequest::Import(Err(
                "invalid project import description"
            )))
        );
    }
    #[test]
    fn parameter_delta_cache_downgrades_parameter_only_updates_and_preserves_full_state_changes() {
        let doc1 = json!({
            "nodes": [{"id": 10, "type": "gain"}],
            "connections": [],
            "analysis": {"rms": 0.0},
            "controls": [
                {"id": 1, "nodeId": 10, "parameterId": 0, "min": 20.0, "max": 20000.0, "discrete": false, "normalized": 0.25},
                {"id": 2, "nodeId": 10, "parameterId": 1, "min": 0.0, "max": 3.0, "discrete": true, "normalized": 0.0}
            ]
        });
        let mut cache = ParameterDeltaCache::capture(&doc1).expect("capture initial state");

        // Identical document -> NoChange (skip redundant tick).
        assert!(matches!(
            cache.plan_update(&doc1),
            StateUpdatePlan::NoChange
        ));

        // Only control 0 normalized value changed -> ParameterDeltas with just that entry.
        let doc2 = json!({
            "nodes": [{"id": 10, "type": "gain"}],
            "connections": [],
            "analysis": {"rms": 0.0},
            "controls": [
                {"id": 1, "nodeId": 10, "parameterId": 0, "min": 20.0, "max": 20000.0, "discrete": false, "normalized": 0.75},
                {"id": 2, "nodeId": 10, "parameterId": 1, "min": 0.0, "max": 3.0, "discrete": true, "normalized": 0.0}
            ]
        });
        match cache.plan_update(&doc2) {
            StateUpdatePlan::ParameterDeltas(deltas) => {
                assert_eq!(deltas, vec![(10, 0, 0.75)]);
                cache.apply_deltas(&deltas);
            }
            _ => panic!("expected ParameterDeltas for parameter-only update"),
        }
        // Re-sending doc2 after applying deltas -> NoChange.
        assert!(matches!(
            cache.plan_update(&doc2),
            StateUpdatePlan::NoChange
        ));

        // Non-control field (analysis / nodes / presets) changed -> FullState.
        let doc3 = json!({
            "nodes": [{"id": 10, "type": "gain"}],
            "connections": [],
            "analysis": {"rms": 0.42},
            "controls": [
                {"id": 1, "nodeId": 10, "parameterId": 0, "min": 20.0, "max": 20000.0, "discrete": false, "normalized": 0.75},
                {"id": 2, "nodeId": 10, "parameterId": 1, "min": 0.0, "max": 3.0, "discrete": true, "normalized": 0.0}
            ]
        });
        assert!(matches!(
            cache.plan_update(&doc3),
            StateUpdatePlan::FullState
        ));
    }

    #[test]
    fn editor_state_ipc_decodes_merges_replaces_and_rejects_oversized_payloads() {
        let mut inbox = EditorInbox::new();
        let req = inbox.decode(&line(json!({
            "kind": "editor-state",
            "state": { "activeTab": "fx", "zoom": 1.25 },
            "merge": true
        })));
        assert_eq!(
            req,
            Some(EditorRequest::EditorStateSet {
                state: json!({ "activeTab": "fx", "zoom": 1.25 }),
                merge: true,
            })
        );
        assert!(
            inbox
                .decode(&line(json!({ "kind": "editor-state", "state": [1, 2, 3] })))
                .is_none(),
            "non-object editorState must be rejected"
        );
        let huge_str = "x".repeat(MAX_EDITOR_STATE_BYTES + 10);
        assert!(
            inbox
                .decode(&line(
                    json!({ "kind": "editor-state", "state": { "blob": huge_str } })
                ))
                .is_none(),
            "oversized editorState must be rejected"
        );

        let mut store = json!({});
        let s1 = apply_editor_state_update(&mut store, json!({ "tab": "osc", "zoom": 1.0 }), true)
            .unwrap();
        assert_eq!(s1, json!({ "tab": "osc", "zoom": 1.0 }));
        let s2 = apply_editor_state_update(&mut store, json!({ "zoom": 1.5, "tab": null }), true)
            .unwrap();
        assert_eq!(s2, json!({ "zoom": 1.5 }));
        let s3 = apply_editor_state_update(&mut store, json!({ "tab": "mod" }), false).unwrap();
        assert_eq!(s3, json!({ "tab": "mod" }));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_child_missing_lib_exit_captures_stderr_and_posts_fault_report() {
        use std::io::{Read as _, Write as _};
        use std::net::TcpListener;
        use std::os::unix::fs::PermissionsExt;

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let addr = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
            let mut stream = loop {
                match listener.accept() {
                    Ok((s, _)) => break s,
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        assert!(
                            std::time::Instant::now() < deadline,
                            "timed out waiting for fault report POST"
                        );
                        std::thread::sleep(std::time::Duration::from_millis(10));
                    }
                    Err(e) => panic!("accept failed: {e}"),
                }
            };
            stream.set_nonblocking(false).unwrap();
            stream
                .set_read_timeout(Some(std::time::Duration::from_secs(5)))
                .unwrap();
            let mut raw = Vec::new();
            let mut chunk = [0u8; 4096];
            loop {
                match stream.read(&mut chunk) {
                    Ok(0) => break,
                    Ok(n) => {
                        raw.extend_from_slice(&chunk[..n]);
                        if let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
                            let head = String::from_utf8_lossy(&raw[..pos]);
                            let content_len = head
                                .lines()
                                .find_map(|l| {
                                    let (k, v) = l.split_once(':')?;
                                    k.eq_ignore_ascii_case("content-length")
                                        .then(|| v.trim().parse::<usize>().ok())
                                        .flatten()
                                })
                                .unwrap_or(0);
                            if raw.len() >= pos + 4 + content_len {
                                break;
                            }
                        }
                    }
                    Err(_) => break,
                }
            }
            let _ = stream
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}");
            String::from_utf8_lossy(&raw).into_owned()
        });

        let root =
            std::env::temp_dir().join(format!("manifold-diag-child-test-{}", std::process::id()));
        let assets = root.join("assets");
        std::fs::create_dir_all(&assets).unwrap();
        std::fs::write(assets.join("index.html"), "<!doctype html>").unwrap();
        std::fs::write(
            assets.join("manifold-diagnostics.json"),
            json!({
                "schemaVersion": 1,
                "enabled": true,
                "endpoint": format!("http://{addr}/api/v1/reports"),
                "bearerToken": "mfb_child_test",
                "grantId": "grt_child",
                "surface": "vst3",
                "os": "linux",
                "plugin": {
                    "slug": "chimera",
                    "name": "Chimera",
                    "version": "0.2.0",
                    "rev": "deadbeef",
                    "shellVersion": "0.2.70"
                }
            })
            .to_string(),
        )
        .unwrap();

        let fake_editor = root.join("manifold-editor");
        std::fs::write(
            &fake_editor,
            "#!/bin/sh\necho 'manifold-editor: error while loading shared libraries: libwebkit2gtk-4.1.so.0: cannot open shared object file: No such file or directory' >&2\nexit 127\n",
        )
        .unwrap();
        let mut perms = std::fs::metadata(&fake_editor).unwrap().permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&fake_editor, perms).unwrap();

        let bundle = EditorBundle {
            program: fake_editor,
            assets: assets.clone(),
        };
        let ctx = EditorOpenContext {
            surface: "vst3",
            device_name: "Chimera".into(),
            assets_hint: Some(assets),
            module_path: None,
            probed_paths: vec![root.display().to_string()],
        };
        let (done_tx, done_rx) = std::sync::mpsc::channel();
        let session = EditorSession::open_with_context(
            EditorBackend::WebView,
            Some(&bundle),
            0, // parent=0 keeps X11 headless in unit tests
            (640, 480),
            false,
            ctx,
            move |output, _running| {
                read_requests(std::io::BufReader::new(output), |_| true);
                let _ = done_tx.send(());
            },
        )
        .expect("spawn fake editor");

        done_rx
            .recv_timeout(std::time::Duration::from_secs(5))
            .expect("reader should observe EOF after exit 127");
        session.stop();

        let raw_http = server.join().unwrap();
        let _ = std::fs::remove_dir_all(&root);
        assert!(raw_http.contains("Authorization: Bearer mfb_child_test"));
        let (_, body) = raw_http.split_once("\r\n\r\n").unwrap();
        let report: Value = serde_json::from_str(body).unwrap();
        assert_eq!(report["diagnostics"]["faultKind"], "editor.child_exited");
        assert_eq!(report["diagnostics"]["exitCode"], 127);
        assert!(
            report["diagnostics"]["stderr"]
                .as_str()
                .unwrap()
                .contains("libwebkit2gtk-4.1.so.0")
        );
        assert!(
            report["summary"]
                .as_str()
                .unwrap()
                .contains("libwebkit2gtk-4.1.so.0")
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_editor_env_disables_dmabuf_only_on_xwayland_and_respects_user_override() {
        use std::ffi::OsStr;
        use std::process::Command;

        let dmabuf_env = |cmd: &Command| -> Option<String> {
            cmd.get_envs()
                .find(|(k, _)| *k == OsStr::new("WEBKIT_DISABLE_DMABUF_RENDERER"))
                .and_then(|(_, v)| v)
                .map(|v| v.to_string_lossy().into_owned())
        };

        // Native X11 (Wayland unset): untouched.
        let mut native_x11 = Command::new("manifold-editor");
        configure_linux_editor_env(&mut native_x11, None, Some(OsStr::new("x11")), None);
        assert_eq!(dmabuf_env(&native_x11), None);

        // Empty WAYLAND_DISPLAY on X11: untouched.
        let mut empty_wayland = Command::new("manifold-editor");
        configure_linux_editor_env(
            &mut empty_wayland,
            Some(OsStr::new("")),
            Some(OsStr::new("x11")),
            None,
        );
        assert_eq!(dmabuf_env(&empty_wayland), None);

        // WAYLAND_DISPLAY set -> disables DMA-BUF renderer.
        let mut wayland_display = Command::new("manifold-editor");
        configure_linux_editor_env(
            &mut wayland_display,
            Some(OsStr::new("wayland-0")),
            None,
            None,
        );
        assert_eq!(dmabuf_env(&wayland_display).as_deref(), Some("1"));

        // XDG_SESSION_TYPE=Wayland (case-insensitive) -> disables DMA-BUF renderer.
        let mut xdg_wayland = Command::new("manifold-editor");
        configure_linux_editor_env(&mut xdg_wayland, None, Some(OsStr::new("Wayland")), None);
        assert_eq!(dmabuf_env(&xdg_wayland).as_deref(), Some("1"));

        // Explicit user override WEBKIT_DISABLE_DMABUF_RENDERER=0 under Wayland -> respected (not overwritten).
        let mut user_override = Command::new("manifold-editor");
        configure_linux_editor_env(
            &mut user_override,
            Some(OsStr::new("wayland-0")),
            Some(OsStr::new("wayland")),
            Some(OsStr::new("0")),
        );
        assert_eq!(dmabuf_env(&user_override), None);
    }
}
