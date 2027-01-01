//! The standard plug-in face: the native host's accepted, normalized controls
//! projected onto the same named endpoints the browser and egui views read,
//! and egui's parameter commands translated back into host-slot gestures.
//!
//! This is the Rust twin of `web/src/plugin-runtime.js`. Slot numbers are
//! host identities, not paths, so they never leave this module.

use std::collections::BTreeMap;

use serde_json::{Value, json};

/// One host-automatable parameter as the plug-in exposes it.
#[derive(Clone, Debug, PartialEq)]
struct HostControl {
    id: u32,
    min: f64,
    max: f64,
}

/// One message for the host, in the shared editor protocol vocabulary.
#[derive(Clone, Debug, PartialEq)]
pub enum HostGesture {
    Begin { id: u32 },
    Value { id: u32, normalized: f64 },
    End { id: u32 },
    MidiNote { on: bool, note: u8, velocity: u8 },
    MidiPanic,
    QualitySetMode { mode: String },
    NetworkStatus,
}

impl HostGesture {
    /// The protocol line every editor backend sends for this gesture.
    pub fn line(&self) -> String {
        match self {
            Self::Begin { id } => json!({"version": 1, "kind": "gesture-begin", "id": id}),
            Self::Value { id, normalized } => {
                json!({"version": 1, "kind": "parameter", "id": id, "value": normalized})
            }
            Self::End { id } => json!({"version": 1, "kind": "gesture-end", "id": id}),
            Self::MidiNote { on, note, velocity } => json!({
                "version": 1, "kind": "midi-note", "on": on, "note": note, "velocity": velocity
            }),
            Self::MidiPanic => json!({"version": 1, "kind": "midi-panic"}),
            Self::QualitySetMode { mode } => json!({
                "version": 1, "kind": "quality.setMode", "mode": mode
            }),
            Self::NetworkStatus => json!({"version": 1, "kind": "network.status"}),
        }
        .to_string()
    }
}

/// One authored factory preset (`Device.preset(name, values)`).
#[derive(Clone, Debug, PartialEq)]
pub struct FacePreset {
    pub name: String,
    pub values: BTreeMap<String, f64>,
}

/// The compiled-in device definition (`product::EDITOR`): name, authored
/// presentation, endpoints, initial values and factory presets.
pub struct PluginFace {
    name: String,
    view: Vec<Value>,
    endpoints: Vec<Value>,
    initial: BTreeMap<(u64, u64), f64>,
    presets: Vec<FacePreset>,
    selected_preset: Option<usize>,
    by_path: BTreeMap<String, HostControl>,
    by_key: BTreeMap<(u64, u64), (String, HostControl, bool)>,
    /// Latest displayed normalized value per host slot (for instant A/B compare snapshots).
    current_normalized: BTreeMap<u32, f64>,
    /// Latest authoritative host normalized value per host slot, updated even while
    /// a local drag gesture overlays `active`, so release reconciles cleanly.
    authoritative_normalized: BTreeMap<u32, f64>,
    ab_slot_b: bool,
    ab_store_a: BTreeMap<u32, f64>,
    ab_store_b: BTreeMap<u32, f64>,
    /// Host slots inside an open begin/end gesture, mapped to their latest sent
    /// normalized value so stale async host state echoes never snap back a drag.
    active: BTreeMap<u32, f64>,
    latest_quality: Value,
    latest_network: Value,
    revision: u64,
}

fn key(node: &Value, id: &Value) -> Option<(u64, u64)> {
    Some((node.as_u64()?, id.as_u64()?))
}

impl PluginFace {
    /// Build the face from the device definition the plug-in compiled in.
    pub fn from_device(device: &Value) -> Result<Self, &'static str> {
        let endpoints = device["endpoints"]
            .as_array()
            .cloned()
            .ok_or("device definition has no endpoints")?;
        let authored = device["presentation"]["view"].as_array().cloned();
        let view = authored.unwrap_or_else(|| {
            endpoints
                .iter()
                .map(|endpoint| {
                    json!({"id": endpoint["path"], "type": "parameter",
                        "label": endpoint["path"], "path": endpoint["path"]})
                })
                .collect()
        });
        let initial = device["initialParameters"]
            .as_array()
            .map(|parameters| {
                parameters
                    .iter()
                    .filter_map(|p| Some((key(&p["nodeId"], &p["id"])?, p["value"].as_f64()?)))
                    .collect()
            })
            .unwrap_or_default();
        let presets = device["presets"]
            .as_array()
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| {
                        let name = item["name"].as_str()?.to_owned();
                        let values = item["values"]
                            .as_object()?
                            .iter()
                            .filter_map(|(k, v)| Some((k.clone(), v.as_f64()?)))
                            .collect();
                        Some(FacePreset { name, values })
                    })
                    .collect()
            })
            .unwrap_or_default();
        Ok(Self {
            name: device["name"].as_str().unwrap_or("Manifold").to_owned(),
            view,
            endpoints,
            initial,
            presets,
            selected_preset: None,
            by_path: BTreeMap::new(),
            by_key: BTreeMap::new(),
            current_normalized: BTreeMap::new(),
            authoritative_normalized: BTreeMap::new(),
            ab_slot_b: false,
            ab_store_a: BTreeMap::new(),
            ab_store_b: BTreeMap::new(),
            active: BTreeMap::new(),
            latest_quality: device.get("quality").cloned().unwrap_or_else(|| json!({})),
            latest_network: device.get("network").cloned().unwrap_or_else(|| json!({})),
            revision: 0,
        })
    }

    /// Synthesize a usable flat parameter face directly from `document["controls"]`
    /// when a WebView-only or Studio plug-in falls back to native rendering and
    /// does not ship a declarative `device.endpoints` schema.
    pub fn from_document_controls(document: &Value) -> Option<Self> {
        let controls = document["controls"].as_array()?;
        if controls.is_empty() {
            return None;
        }
        let mut endpoints = Vec::with_capacity(controls.len());
        let mut view = Vec::with_capacity(controls.len());
        for (idx, ctrl) in controls.iter().enumerate() {
            let node_id = ctrl["nodeId"].as_u64()?;
            let param_id = ctrl["parameterId"].as_u64()?;
            let label = ctrl["name"]
                .as_str()
                .or_else(|| ctrl["label"].as_str())
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .unwrap_or_else(|| format!("Param {}", idx + 1));
            let path = ctrl["path"]
                .as_str()
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .unwrap_or_else(|| format!("param.{node_id}.{param_id}"));
            let min = ctrl["min"].as_f64().unwrap_or(0.0);
            let max = ctrl["max"].as_f64().unwrap_or(1.0);
            let mut ep = json!({
                "path": path,
                "nodeId": node_id,
                "parameterId": param_id,
                "min": min,
                "max": max,
                "unit": ctrl["unit"].as_str().unwrap_or(""),
                "discrete": ctrl["discrete"].as_bool().unwrap_or(false),
            });
            if let Some(choices) = ctrl.get("choices").filter(|v| v.is_array()) {
                ep["choices"] = choices.clone();
            }
            endpoints.push(ep);
            view.push(json!({
                "id": path,
                "type": "parameter",
                "label": label,
                "path": path,
            }));
        }
        let name = document["device"]["name"]
            .as_str()
            .or_else(|| document["title"].as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or("Manifold Fallback Controls")
            .to_owned();
        Some(Self {
            name,
            view,
            endpoints,
            initial: BTreeMap::new(),
            presets: Vec::new(),
            selected_preset: None,
            by_path: BTreeMap::new(),
            by_key: BTreeMap::new(),
            current_normalized: BTreeMap::new(),
            authoritative_normalized: BTreeMap::new(),
            ab_slot_b: false,
            ab_store_a: BTreeMap::new(),
            ab_store_b: BTreeMap::new(),
            active: BTreeMap::new(),
            latest_quality: document
                .get("quality")
                .cloned()
                .unwrap_or_else(|| json!({})),
            latest_network: document
                .get("network")
                .cloned()
                .unwrap_or_else(|| json!({})),
            revision: 0,
        })
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    fn refresh_selected_preset(&mut self) {
        if self.presets.is_empty() {
            return;
        }
        let mut matched = None;
        for (idx, preset) in self.presets.iter().enumerate() {
            if preset.values.is_empty() {
                continue;
            }
            let ok = preset.values.iter().all(|(path, want)| {
                let Some(ctrl) = self.by_path.get(path) else {
                    return true;
                };
                let Some(&norm) = self.current_normalized.get(&ctrl.id) else {
                    return false;
                };
                let actual = ctrl.min + norm * (ctrl.max - ctrl.min);
                (actual - want).abs() <= 1e-3 * want.abs().max(1.0)
            });
            if ok {
                matched = Some(idx);
                break;
            }
        }
        self.selected_preset = matched;
    }

    pub fn is_slot_b(&self) -> bool {
        self.ab_slot_b
    }

    /// Switch active A/B compare bank, preserving the current bank and emitting
    /// host gestures for the target bank (cloning current values on first switch).
    pub fn select_ab(&mut self, to_b: bool) -> Vec<HostGesture> {
        if self.ab_slot_b == to_b {
            return Vec::new();
        }
        if self.ab_slot_b {
            self.ab_store_b = self.current_normalized.clone();
        } else {
            self.ab_store_a = self.current_normalized.clone();
        }
        self.ab_slot_b = to_b;
        let target = if to_b {
            if self.ab_store_b.is_empty() {
                self.ab_store_b = self.current_normalized.clone();
            }
            self.ab_store_b.clone()
        } else {
            if self.ab_store_a.is_empty() {
                self.ab_store_a = self.current_normalized.clone();
            }
            self.ab_store_a.clone()
        };
        let mut gestures = Vec::with_capacity(target.len() * 3);
        for (id, normalized) in target {
            gestures.push(HostGesture::Begin { id });
            gestures.push(HostGesture::Value { id, normalized });
            gestures.push(HostGesture::End { id });
        }
        gestures
    }

    /// Copy current slot values into the inactive A/B slot.
    pub fn copy_ab(&mut self) {
        if self.ab_slot_b {
            self.ab_store_a = self.current_normalized.clone();
        } else {
            self.ab_store_b = self.current_normalized.clone();
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn presets(&self) -> &[FacePreset] {
        &self.presets
    }

    pub fn selected_preset(&self) -> Option<usize> {
        self.selected_preset
    }

    /// Suggested compact default logical `(width, height)` based on authored
    /// view items (2-column groups + top monitors + bottom performance deck).
    pub fn preferred_size(&self) -> (u32, u32) {
        let is_monitor = |k: &str| matches!(k, "curve" | "scope" | "spectrum" | "loudness");
        let is_deck = |k: &str| matches!(k, "keyboard" | "chord-pads");
        let monitors = self
            .view
            .iter()
            .filter(|item| is_monitor(item["type"].as_str().unwrap_or("")))
            .count();
        let decks = self
            .view
            .iter()
            .filter(|item| is_deck(item["type"].as_str().unwrap_or("")))
            .count();
        let mut groups = Vec::<String>::new();
        for item in &self.view {
            let k = item["type"].as_str().unwrap_or("");
            if !is_monitor(k) && !is_deck(k) {
                let g = item["group"].as_str().unwrap_or("").to_owned();
                if !groups.contains(&g) {
                    groups.push(g);
                }
            }
        }
        let width = if groups.len() >= 2 || monitors >= 2 || decks > 0 {
            780
        } else {
            560
        };
        (width, self.preferred_height())
    }

    /// Suggested compact default logical height in points based on authored
    /// view items (avoids empty void below short control strips).
    pub fn preferred_height(&self) -> u32 {
        let is_monitor = |k: &str| matches!(k, "curve" | "scope" | "spectrum" | "loudness");
        let is_deck = |k: &str| matches!(k, "keyboard" | "chord-pads");
        let mut total: u32 = 58;
        let monitors: Vec<&Value> = self
            .view
            .iter()
            .filter(|item| is_monitor(item["type"].as_str().unwrap_or("")))
            .collect();
        if !monitors.is_empty() {
            let rows = (monitors.len() as u32).div_ceil(2);
            total += rows * 118;
        }
        let mut groups = Vec::<String>::new();
        for item in &self.view {
            let k = item["type"].as_str().unwrap_or("");
            if !is_monitor(k) && !is_deck(k) {
                let g = item["group"].as_str().unwrap_or("").to_owned();
                if !groups.contains(&g) {
                    groups.push(g);
                }
            }
        }
        let group_h = |group: &str| -> u32 {
            let items: Vec<&Value> = self
                .view
                .iter()
                .filter(|item| {
                    let k = item["type"].as_str().unwrap_or("");
                    !is_monitor(k) && !is_deck(k) && item["group"].as_str().unwrap_or("") == group
                })
                .collect();
            let mut h: u32 = if group.is_empty() { 16 } else { 38 };
            for item in items {
                h += match item["type"].as_str().unwrap_or("") {
                    "filter-response" | "filterResponse" => 200,
                    "adsr" => 120,
                    "xypad" => 194,
                    "canvas" => item["height"].as_u64().unwrap_or(140) as u32,
                    "web-slot" => item["height"].as_u64().unwrap_or(180) as u32,
                    "meter" => 22,
                    _ if item["widget"].as_str() == Some("numberbox") => 40,
                    _ if item["widget"].as_str() == Some("readout-field") => 50,
                    _ if matches!(item["widget"].as_str(), Some("knob" | "encoder")) => 44,
                    _ => 30,
                };
            }
            h
        };
        if groups.len() <= 1 {
            if let Some(g) = groups.first() {
                total += group_h(g) + 8;
            }
        } else {
            for pair in groups.chunks(2) {
                total += pair.iter().map(|g| group_h(g)).max().unwrap_or(0) + 10;
            }
        }
        for item in &self.view {
            total += match item["type"].as_str().unwrap_or("") {
                "chord-pads" => 122,
                "keyboard" => 176,
                _ => 0,
            };
        }
        total.clamp(220, 960)
    }

    /// Emit host gestures applying factory preset `index`.
    pub fn apply_preset(&mut self, index: usize) -> Vec<HostGesture> {
        let Some(preset) = self.presets.get(index).cloned() else {
            return Vec::new();
        };
        self.selected_preset = Some(index);
        let mut gestures = Vec::with_capacity(preset.values.len() * 3);
        for (path, physical) in preset.values {
            let Some(control) = self.by_path.get(&path) else {
                continue;
            };
            if !physical.is_finite() || control.max <= control.min {
                continue;
            }
            let normalized =
                ((physical - control.min) / (control.max - control.min)).clamp(0.0, 1.0);
            gestures.push(HostGesture::Begin { id: control.id });
            gestures.push(HostGesture::Value {
                id: control.id,
                normalized,
            });
            gestures.push(HostGesture::End { id: control.id });
        }
        gestures
    }

    /// Project one host `state` document onto a `ViewSnapshot` (JSON) for
    /// `manifold_ui::ProjectView::receive`.
    pub fn snapshot(&mut self, document: &Value) -> String {
        let controls: BTreeMap<(u64, u64), &Value> = document["controls"]
            .as_array()
            .map(|controls| {
                controls
                    .iter()
                    .filter_map(|c| Some((key(&c["nodeId"], &c["parameterId"])?, c)))
                    .collect()
            })
            .unwrap_or_default();
        self.by_path.clear();
        self.by_key.clear();
        let mut parameters = Vec::with_capacity(self.endpoints.len());
        for endpoint in &self.endpoints {
            let (Some(path), Some(k)) = (
                endpoint["path"].as_str(),
                key(&endpoint["nodeId"], &endpoint["id"]),
            ) else {
                continue;
            };
            let Some(control) = controls.get(&k) else {
                continue;
            };
            let (Some(id), Some(min), Some(max)) = (
                control["id"].as_u64().and_then(|id| u32::try_from(id).ok()),
                control["min"].as_f64(),
                control["max"].as_f64(),
            ) else {
                continue;
            };
            let discrete = control["discrete"].as_bool().unwrap_or(false);
            let host_norm = control["normalized"]
                .as_f64()
                .unwrap_or(0.0)
                .clamp(0.0, 1.0);
            self.authoritative_normalized.insert(id, host_norm);
            let normalized = self.active.get(&id).copied().unwrap_or(host_norm);
            let physical = min + normalized * (max - min);
            let value = if discrete { physical.round() } else { physical };
            let default = endpoint["default"]
                .as_f64()
                .or_else(|| self.initial.get(&k).copied())
                .unwrap_or(value);
            parameters.push(json!({"path": path, "min": min, "max": max, "value": value,
                "default": default, "discrete": discrete, "operation": "parameter.set"}));
            self.current_normalized.insert(id, normalized);
            let hc = HostControl { id, min, max };
            self.by_path.insert(path.to_owned(), hc.clone());
            self.by_key.insert(k, (path.to_owned(), hc, discrete));
        }
        self.revision += 1;
        self.refresh_selected_preset();
        let analysis = document
            .get("analysis")
            .cloned()
            .unwrap_or_else(|| json!({}));
        if let Some(q) = document.get("quality").filter(|v| !v.is_null()) {
            self.latest_quality = q.clone();
        }
        if let Some(n) = document.get("network").filter(|v| !v.is_null()) {
            self.latest_network = n.clone();
        }
        json!({
            "revision": self.revision,
            "components": self.view,
            "parameters": parameters,
            "analysis": analysis,
            "quality": self.latest_quality,
            "network": self.latest_network
        })
        .to_string()
    }

    /// Update cached quality state from a standalone `quality-status` host line.
    pub fn update_quality(&mut self, quality: Value) {
        if !quality.is_null() {
            self.latest_quality = quality;
        }
    }

    /// Apply incremental `[nodeId, paramId, normalized]` deltas from a
    /// `parameters-delta` host frame. Always updates authoritative host values
    /// (even during an active drag overlay so release reconciles accurately),
    /// refreshes matched preset selection, and advances the revision.
    /// Returns `(path, physical_value)` pairs for visibly updated controls.
    pub fn apply_parameter_deltas(&mut self, changes: &Value) -> Vec<(String, f64)> {
        let Some(list) = changes.as_array() else {
            return Vec::new();
        };
        let mut updated = Vec::with_capacity(list.len());
        for entry in list {
            let Some(arr) = entry.as_array() else {
                continue;
            };
            if arr.len() < 3 {
                continue;
            }
            let (Some(node_id), Some(param_id), Some(norm)) = (
                arr[0].as_u64(),
                arr[1].as_u64(),
                arr[2].as_f64().filter(|v| v.is_finite()),
            ) else {
                continue;
            };
            let Some((path, ctrl, discrete)) = self.by_key.get(&(node_id, param_id)) else {
                continue;
            };
            let host_norm = norm.clamp(0.0, 1.0);
            self.authoritative_normalized.insert(ctrl.id, host_norm);
            if let Some(&drag_norm) = self.active.get(&ctrl.id) {
                self.current_normalized.insert(ctrl.id, drag_norm);
                continue;
            }
            self.current_normalized.insert(ctrl.id, host_norm);
            let physical = ctrl.min + host_norm * (ctrl.max - ctrl.min);
            let value = if *discrete {
                physical.round()
            } else {
                physical
            };
            updated.push((path.clone(), value));
        }
        if !updated.is_empty() {
            self.revision += 1;
            self.refresh_selected_preset();
        }
        updated
    }

    /// Update cached network status from a standalone `network-status` host line.
    pub fn update_network(&mut self, network: Value) {
        if !network.is_null() {
            self.latest_network = network;
        }
    }

    /// Translate one egui command into host gestures. The first move of a
    /// control opens its gesture; [`Self::release`] closes it when the pointer
    /// lifts. Anything a plug-in cannot carry (notes, mapped controls) is
    /// refused with the reason.
    pub fn translate(&mut self, command: &Value) -> Result<Vec<HostGesture>, String> {
        let operation = command["operation"].as_str().unwrap_or_default();
        if operation == "quality.setMode" {
            let mode = match &command["mode"] {
                Value::String(s) => {
                    let norm = s.trim().to_ascii_lowercase();
                    if matches!(norm.as_str(), "auto" | "studio" | "live" | "eco") {
                        norm
                    } else {
                        return Err(format!("Invalid quality mode: {s}"));
                    }
                }
                Value::Number(n) => match n.as_u64() {
                    Some(0) => "auto".to_owned(),
                    Some(1) => "studio".to_owned(),
                    Some(2) => "live".to_owned(),
                    Some(3) => "eco".to_owned(),
                    _ => return Err(format!("Invalid quality mode: {n}")),
                },
                _ => return Err("Missing quality mode".to_owned()),
            };
            return Ok(vec![HostGesture::QualitySetMode { mode }]);
        }
        if operation == "network.status" {
            return Ok(vec![HostGesture::NetworkStatus]);
        }
        if operation == "event.send" {
            let ev = &command["event"];
            return match ev["type"].as_str().unwrap_or_default() {
                "note-on" => {
                    let note = ev["note"]
                        .as_u64()
                        .and_then(|n| u8::try_from(n).ok())
                        .filter(|n| *n <= 127)
                        .ok_or_else(|| "Invalid MIDI note-on".to_owned())?;
                    let velocity = ev["velocity"]
                        .as_u64()
                        .and_then(|v| u8::try_from(v).ok())
                        .map(|v| v.clamp(1, 127))
                        .unwrap_or(100);
                    Ok(vec![HostGesture::MidiNote {
                        on: true,
                        note,
                        velocity,
                    }])
                }
                "note-off" => {
                    let note = ev["note"]
                        .as_u64()
                        .and_then(|n| u8::try_from(n).ok())
                        .filter(|n| *n <= 127)
                        .ok_or_else(|| "Invalid MIDI note-off".to_owned())?;
                    Ok(vec![HostGesture::MidiNote {
                        on: false,
                        note,
                        velocity: 0,
                    }])
                }
                "panic" => Ok(vec![HostGesture::MidiPanic]),
                other => Err(format!("Unsupported native editor event: {other}")),
            };
        }
        let edits: Vec<&Value> = match operation {
            // egui's release commit is Studio history; in a plug-in the DAW
            // owns undo and the gesture ends with the pointer (`release`).
            "parameter.set" if command["undoable"] == true => return Ok(Vec::new()),
            "parameter.set" => vec![command],
            "parameter.batch" => command["edits"]
                .as_array()
                .map(|edits| edits.iter().collect())
                .unwrap_or_default(),
            other => return Err(format!("Unsupported native editor operation: {other}")),
        };
        let mut gestures = Vec::with_capacity(edits.len() * 2);
        for edit in edits {
            let path = edit["path"].as_str().unwrap_or_default();
            let control = self
                .by_path
                .get(path)
                .ok_or_else(|| format!("No host parameter for {path}"))?;
            let value = edit["value"].as_f64().unwrap_or(f64::NAN);
            if !value.is_finite()
                || control.max <= control.min
                || value < control.min
                || value > control.max
            {
                return Err(format!("Invalid value for {path}"));
            }
            let normalized = (value - control.min) / (control.max - control.min);
            let id = control.id;
            if self.active.insert(id, normalized).is_none() {
                gestures.push(HostGesture::Begin { id });
            }
            gestures.push(HostGesture::Value { id, normalized });
        }
        Ok(gestures)
    }

    /// Close every open gesture once the pointer is up and return both the
    /// `HostGesture::End` messages and any `(path, physical)` reconciliations
    /// where authoritative host automation changed during the drag.
    pub fn release_and_reconcile(&mut self) -> (Vec<HostGesture>, Vec<(String, f64)>) {
        let released = std::mem::take(&mut self.active);
        let mut gestures = Vec::with_capacity(released.len());
        let mut reconciled = Vec::new();
        for (id, drag_norm) in released {
            gestures.push(HostGesture::End { id });
            if let Some(&auth_norm) = self.authoritative_normalized.get(&id)
                && (auth_norm - drag_norm).abs() > 1e-6
            {
                self.current_normalized.insert(id, auth_norm);
                if let Some((path, ctrl, discrete)) =
                    self.by_key.values().find(|(_, hc, _)| hc.id == id)
                {
                    let physical = ctrl.min + auth_norm * (ctrl.max - ctrl.min);
                    let value = if *discrete {
                        physical.round()
                    } else {
                        physical
                    };
                    reconciled.push((path.clone(), value));
                }
            }
        }
        if !reconciled.is_empty() {
            self.revision += 1;
            self.refresh_selected_preset();
        }
        (gestures, reconciled)
    }

    /// Close every open gesture once the pointer is up. Covers drags that
    /// ended where they began (no undoable commit) and discrete clicks.
    pub fn release(&mut self) -> Vec<HostGesture> {
        self.release_and_reconcile().0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn face() -> PluginFace {
        let mut face = PluginFace::from_device(&json!({
            "name": "Test",
            "presentation": {"view": [
                {"id": "drive", "type": "parameter", "label": "Drive", "path": "/fx/drive"},
                {"id": "keys", "type": "keyboard"}
            ]},
            "endpoints": [{"path": "/fx/drive", "nodeId": 4, "id": 0, "min": 0, "max": 2, "default": 1}],
            "initialParameters": [{"nodeId": 4, "id": 0, "value": 1}]
        }))
        .unwrap();
        face.snapshot(&json!({"controls": [
            {"id": 1_000_001, "nodeId": 4, "parameterId": 0, "min": 0, "max": 2,
             "discrete": false, "normalized": 0.25}
        ]}));
        face
    }

    #[test]
    fn host_state_projects_to_physical_values_and_preserves_keyboard() {
        let mut face = face();
        let snapshot: Value = serde_json::from_str(&face.snapshot(&json!({"controls": [
            {"id": 1_000_001, "nodeId": 4, "parameterId": 0, "min": 0, "max": 2,
             "discrete": false, "normalized": 0.25}
        ]})))
        .unwrap();
        assert_eq!(snapshot["parameters"][0]["value"], 0.5);
        assert_eq!(snapshot["components"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn a_drag_is_one_host_gesture_and_bad_values_are_refused() {
        let mut face = face();
        let moved =
            |value| json!({"operation": "parameter.set", "path": "/fx/drive", "value": value});
        assert_eq!(
            face.translate(&moved(1.0)).unwrap(),
            vec![
                HostGesture::Begin { id: 1_000_001 },
                HostGesture::Value {
                    id: 1_000_001,
                    normalized: 0.5
                }
            ]
        );
        assert_eq!(
            face.translate(&moved(2.0)).unwrap(),
            vec![HostGesture::Value {
                id: 1_000_001,
                normalized: 1.0
            }]
        );
        let commit = json!({"operation": "parameter.set", "path": "/fx/drive", "value": 2.0,
            "from": 0.5, "undoable": true});
        assert!(face.translate(&commit).unwrap().is_empty());
        assert_eq!(face.release(), vec![HostGesture::End { id: 1_000_001 }]);
        assert!(face.release().is_empty());
        assert!(face.translate(&moved(3.0)).is_err());
        assert_eq!(
            face.translate(
                &json!({"operation": "event.send", "event": {"type": "note-on", "note": 60, "velocity": 96}})
            )
            .unwrap(),
            vec![HostGesture::MidiNote {
                on: true,
                note: 60,
                velocity: 96
            }]
        );
        assert!(
            face.translate(&json!({"operation": "event.send", "event": {"type": "note-on"}}))
                .is_err()
        );
    }

    #[test]
    fn stale_host_state_cannot_snap_back_active_drag_gesture() {
        let mut face = face();
        face.translate(&json!({"operation": "parameter.set", "path": "/fx/drive", "value": 1.5}))
            .unwrap();
        let stale: Value = serde_json::from_str(&face.snapshot(&json!({"controls": [
            {"id": 1_000_001, "nodeId": 4, "parameterId": 0, "min": 0, "max": 2,
             "discrete": false, "normalized": 0.25}
        ]})))
        .unwrap();
        assert_eq!(
            stale["parameters"][0]["value"], 1.5,
            "active drag intent must overlay stale host state echoes"
        );
        assert_eq!(face.release(), vec![HostGesture::End { id: 1_000_001 }]);
        let settled: Value = serde_json::from_str(&face.snapshot(&json!({"controls": [
            {"id": 1_000_001, "nodeId": 4, "parameterId": 0, "min": 0, "max": 2,
             "discrete": false, "normalized": 0.5}
        ]})))
        .unwrap();
        assert_eq!(settled["parameters"][0]["value"], 1.0);
    }

    #[test]
    fn quality_and_network_state_and_commands_round_trip() {
        let mut face = face();
        let snap: Value = serde_json::from_str(&face.snapshot(&json!({
            "controls": [],
            "quality": { "mode": "auto", "effectiveTier": "live", "offline": false },
            "network": { "active": true, "oscPort": 9000, "linkPeers": 1 }
        })))
        .unwrap();
        assert_eq!(snap["quality"]["mode"], "auto");
        assert_eq!(snap["quality"]["effectiveTier"], "live");
        assert_eq!(snap["network"]["active"], true);
        assert_eq!(snap["network"]["oscPort"], 9000);

        let gestures = face
            .translate(&json!({"operation": "quality.setMode", "mode": "eco"}))
            .unwrap();
        assert_eq!(
            gestures,
            vec![HostGesture::QualitySetMode {
                mode: "eco".to_owned()
            }]
        );
        let line: Value = serde_json::from_str(&gestures[0].line()).unwrap();
        assert_eq!(line["kind"], "quality.setMode");
        assert_eq!(line["mode"], "eco");
        assert!(
            face.translate(&json!({"operation": "quality.setMode", "mode": "turbo"}))
                .is_err()
        );
    }

    #[test]
    fn parameter_deltas_update_physical_values_reconcile_on_release_and_refresh_presets() {
        let mut face = PluginFace::from_device(&json!({
            "name": "Test",
            "presentation": {"view": [
                {"id": "drive", "type": "parameter", "label": "Drive", "path": "/fx/drive"}
            ]},
            "endpoints": [{"path": "/fx/drive", "nodeId": 4, "id": 0, "min": 0, "max": 2, "default": 1}],
            "initialParameters": [{"nodeId": 4, "id": 0, "value": 1}],
            "presets": [
                {"name": "Soft", "values": {"/fx/drive": 0.2}},
                {"name": "Hot", "values": {"/fx/drive": 1.5}}
            ]
        }))
        .unwrap();
        let _ = face.snapshot(&json!({"controls": [
            {"id": 1_000_001, "nodeId": 4, "parameterId": 0, "min": 0, "max": 2,
             "discrete": false, "normalized": 0.25}
        ]}));
        let rev0 = face.revision();
        assert_eq!(face.selected_preset(), None);

        // Idle delta updates value, advances revision, and refreshes matched preset ("Hot").
        let updates = face.apply_parameter_deltas(&json!([[4, 0, 0.75]]));
        assert_eq!(updates, vec![("/fx/drive".to_owned(), 1.5)]);
        assert!(face.revision() > rev0);
        assert_eq!(face.selected_preset(), Some(1));

        // Active drag gesture is not snapped back by incoming automation at 0.1 (physical 0.2),
        // AND releasing reconciles back to authoritative 0.2 + matches preset "Soft" (0).
        face.translate(&json!({"operation": "parameter.set", "path": "/fx/drive", "value": 1.8}))
            .unwrap();
        let guarded = face.apply_parameter_deltas(&json!([[4, 0, 0.1]]));
        assert!(
            guarded.is_empty(),
            "active drag overlay suppresses immediate snap-back"
        );
        let (gestures, reconciled) = face.release_and_reconcile();
        assert_eq!(gestures, vec![HostGesture::End { id: 1_000_001 }]);
        assert_eq!(reconciled.len(), 1);
        assert_eq!(reconciled[0].0, "/fx/drive");
        assert!((reconciled[0].1 - 0.2).abs() < 1e-6);
        assert_eq!(face.selected_preset(), Some(0));
    }
}
