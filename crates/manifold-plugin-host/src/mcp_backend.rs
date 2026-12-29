//! Off-audio-thread [`McpBackend`] adapter bridging [`crate::network::NetworkBridge`]
//! to [`manifold_services::McpHttpServer`].
//!
//! Strictly obeys real-time audio invariants: zero locks, zero allocations, and zero I/O
//! ever touch the audio thread. Parameter writes cross the bounded lock-free
//! `pending_inbound` `ArrayQueue`; reads inspect atomic `ValueBank`, `NodeMetersMailbox`,
//! and off-audio presentation caches; structured graph/MIDI/morph/preset commands enqueue
//! onto the bounded off-audio `pending_editor_ipc` ring.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use manifold_services::{McpBackend, McpToolSpec};
use serde_json::{Value, json};

use crate::network::{
    NetworkHostEvent, NetworkInbound, NetworkParamEdit, NetworkShared, push_overwrite,
};

pub(crate) struct HostMcpBackend {
    product_name: &'static str,
    shared: Arc<NetworkShared>,
}

impl HostMcpBackend {
    pub(crate) fn new(product_name: &'static str, shared: Arc<NetworkShared>) -> Self {
        Self {
            product_name,
            shared,
        }
    }

    fn apply_control(&self, path: &str, raw: f64) -> Result<Value, String> {
        let normalized_path = if path.starts_with('/') {
            path.to_owned()
        } else {
            format!("/{path}")
        };
        let catalog = self
            .shared
            .active_catalog
            .lock()
            .map_err(|_| "Control catalog lock unavailable".to_owned())?
            .clone();
        let Some(&idx) = catalog.by_path.get(&normalized_path) else {
            return Err(format!("Unknown control path: {normalized_path}"));
        };
        let param = &catalog.params[idx];
        let Some((physical, normalized)) = param.parse_inbound_value(raw) else {
            return Err(format!(
                "Invalid non-finite value {raw} for {normalized_path}"
            ));
        };
        if let Some(slot) = param.slot {
            push_overwrite(
                &self.shared.pending_inbound,
                NetworkInbound::Gesture { slot, begin: true },
            );
            if !self.shared.audio_active.load(Ordering::Acquire) {
                push_overwrite(
                    &self.shared.applied_host_events,
                    NetworkHostEvent::GestureBegin { slot },
                );
            }
        }
        push_overwrite(
            &self.shared.pending_inbound,
            NetworkInbound::Param(NetworkParamEdit {
                slot: param.slot,
                node: param.node,
                local_id: param.local_id,
                physical,
                normalized,
            }),
        );
        if let Some(slot) = param.slot {
            if !self.shared.audio_active.load(Ordering::Acquire) {
                catalog.values.write_slot(slot, normalized);
                push_overwrite(
                    &self.shared.applied_host_events,
                    NetworkHostEvent::Parameter { slot, normalized },
                );
                push_overwrite(
                    &self.shared.applied_host_events,
                    NetworkHostEvent::GestureEnd { slot },
                );
            }
            push_overwrite(
                &self.shared.pending_inbound,
                NetworkInbound::Gesture { slot, begin: false },
            );
        }
        Ok(json!({
            "path": param.path,
            "value": physical,
            "normalized": normalized,
        }))
    }
}

impl McpBackend for HostMcpBackend {
    fn server_name(&self) -> String {
        self.product_name.to_owned()
    }

    fn server_version(&self) -> String {
        env!("CARGO_PKG_VERSION").to_owned()
    }

    fn tools(&self) -> Vec<McpToolSpec> {
        vec![
            McpToolSpec {
                name: "get_plugin_info",
                description: "Inspect plugin metadata, control count, quality tier, and network/remote URLs.",
                input_schema: json!({"type": "object", "properties": {}}),
            },
            McpToolSpec {
                name: "list_controls",
                description: "List exposed plugin controls with current physical values, bounds, units, and groups.",
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "group": { "type": "string", "description": "Optional group name filter (case-insensitive substring)." },
                        "search": { "type": "string", "description": "Optional path/label filter (case-insensitive substring)." },
                        "offset": { "type": "integer", "minimum": 0 },
                        "limit": { "type": "integer", "minimum": 1, "maximum": 512 }
                    }
                }),
            },
            McpToolSpec {
                name: "set_controls",
                description: "Batch-set one or more controls by path/name to physical values (RT-safe lock-free queue).",
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "controls": {
                            "description": "Object mapping path->value OR array of {path, value} objects.",
                            "type": ["object", "array"]
                        }
                    },
                    "required": ["controls"]
                }),
            },
            McpToolSpec {
                name: "list_mod_routes",
                description: "List active modulation sources and modulation routes.",
                input_schema: json!({"type": "object", "properties": {}}),
            },
            McpToolSpec {
                name: "set_mod_route",
                description: "Add or update a modulation route via the plugin control queue.",
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "slot": { "type": "integer", "minimum": 0, "maximum": 255 },
                        "src": { "type": ["string", "integer"] },
                        "dst": { "type": "string" },
                        "amount": { "type": "number" },
                        "bipolar": { "type": "boolean" },
                        "stereo": { "type": "boolean" },
                        "scale": { "type": "string" }
                    },
                    "required": ["src", "dst", "amount"]
                }),
            },
            McpToolSpec {
                name: "remove_mod_route",
                description: "Remove a modulation route by slot index or route ID.",
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "slot": { "type": "integer", "minimum": 0, "maximum": 255 },
                        "id": { "type": "string" }
                    }
                }),
            },
            McpToolSpec {
                name: "get_morph_state",
                description: "Inspect live MorphBank cursor (x, y), site weights, morphEditorMeta, and reserved route slots.",
                input_schema: json!({"type": "object", "properties": {}}),
            },
            McpToolSpec {
                name: "set_morph",
                description: "Move morph cursor (x, y), reposition a Voronoi site, adjust smoothing/quality tier, or clear the active bank.",
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "x": { "type": "number", "minimum": 0.0, "maximum": 1.0 },
                        "y": { "type": "number", "minimum": 0.0, "maximum": 1.0 },
                        "moveSite": {
                            "type": "object",
                            "properties": {
                                "index": { "type": "integer", "minimum": 0, "maximum": 15 },
                                "x": { "type": "number" },
                                "y": { "type": "number" }
                            }
                        },
                        "qualityTier": { "type": "string", "enum": ["auto", "studio", "live", "eco"] },
                        "smoothingMs": { "type": "number", "minimum": 0.0 },
                        "clear": { "type": "boolean" }
                    }
                }),
            },
            McpToolSpec {
                name: "list_presets",
                description: "List available plugin presets.",
                input_schema: json!({"type": "object", "properties": {}}),
            },
            McpToolSpec {
                name: "apply_preset",
                description: "Recall a preset by name or index.",
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "name": { "type": "string" },
                        "index": { "type": "integer", "minimum": 0 }
                    }
                }),
            },
            McpToolSpec {
                name: "read_audio_telemetry",
                description: "Read live output RMS, peak, dBFS, per-node meters, and DSP quality tier.",
                input_schema: json!({"type": "object", "properties": {}}),
            },
            McpToolSpec {
                name: "audition_notes",
                description: "Send MIDI note-on/note-off or panic to audition the live sound.",
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "notes": {
                            "type": "array",
                            "items": { "type": "integer", "minimum": 0, "maximum": 127 }
                        },
                        "velocity": { "type": "integer", "minimum": 0, "maximum": 127 },
                        "on": { "type": "boolean" },
                        "panic": { "type": "boolean" }
                    }
                }),
            },
            McpToolSpec {
                name: "capture_audio_analysis",
                description: "Inspect bounded off-audio RMS, peak, crest factor (dB), spectral analysis, and estimated pitch.",
                input_schema: json!({"type": "object", "properties": {}}),
            },
        ]
    }

    fn call_tool(&self, name: &str, arguments: Value) -> Result<Value, String> {
        match name {
            "get_plugin_info" => {
                let status = self.shared.status_with_live_clients();
                let quality = self.shared.quality_status_json();
                let param_count = self
                    .shared
                    .active_catalog
                    .lock()
                    .map(|c| c.params.len())
                    .unwrap_or(0);
                Ok(json!({
                    "name": self.product_name,
                    "version": env!("CARGO_PKG_VERSION"),
                    "paramCount": param_count,
                    "quality": quality,
                    "network": status.to_json(),
                }))
            }
            "list_controls" => {
                let group_filter = arguments
                    .get("group")
                    .and_then(Value::as_str)
                    .map(|s| s.to_ascii_lowercase());
                let search_filter = arguments
                    .get("search")
                    .and_then(Value::as_str)
                    .map(|s| s.to_ascii_lowercase());
                let offset = arguments.get("offset").and_then(Value::as_u64).unwrap_or(0) as usize;
                let limit = arguments
                    .get("limit")
                    .and_then(Value::as_u64)
                    .unwrap_or(256)
                    .clamp(1, 512) as usize;

                let catalog = self
                    .shared
                    .active_catalog
                    .lock()
                    .map_err(|_| "Control catalog lock unavailable".to_owned())?
                    .clone();
                let fallback: Vec<f32> = catalog.params.iter().map(|p| p.initial).collect();
                let mut matched = Vec::new();
                for (idx, param) in catalog.params.iter().enumerate() {
                    if let Some(ref g) = group_filter
                        && !param.group.to_ascii_lowercase().contains(g)
                    {
                        continue;
                    }
                    if let Some(ref s) = search_filter
                        && !param.path.to_ascii_lowercase().contains(s)
                        && !param.label.to_ascii_lowercase().contains(s)
                    {
                        continue;
                    }
                    let val = catalog.current_physical(idx, &fallback);
                    matched.push(json!({
                        "path": param.path,
                        "label": param.label,
                        "value": val,
                        "min": param.min,
                        "max": param.max,
                        "default": param.initial,
                        "unit": param.unit,
                        "discrete": param.discrete,
                        "group": param.group,
                    }));
                }
                let total = matched.len();
                let page: Vec<Value> = matched.into_iter().skip(offset).take(limit).collect();
                Ok(json!({
                    "total": total,
                    "offset": offset,
                    "count": page.len(),
                    "controls": page,
                }))
            }
            "set_controls" => {
                let Some(controls) = arguments.get("controls") else {
                    return Err("set_controls requires `controls` object or array".to_owned());
                };
                let mut applied = Vec::new();
                let mut errors = Vec::new();
                if let Some(map) = controls.as_object() {
                    for (path, val) in map {
                        let Some(num) = val
                            .as_f64()
                            .or_else(|| val.as_bool().map(|b| if b { 1.0 } else { 0.0 }))
                        else {
                            errors.push(format!("Non-numeric value for {path}"));
                            continue;
                        };
                        match self.apply_control(path, num) {
                            Ok(entry) => applied.push(entry),
                            Err(e) => errors.push(e),
                        }
                    }
                } else if let Some(arr) = controls.as_array() {
                    for item in arr {
                        let Some(path) = item.get("path").and_then(Value::as_str) else {
                            errors.push("Missing path in controls array item".to_owned());
                            continue;
                        };
                        let Some(num) = item.get("value").and_then(|v| {
                            v.as_f64()
                                .or_else(|| v.as_bool().map(|b| if b { 1.0 } else { 0.0 }))
                        }) else {
                            errors.push(format!("Non-numeric value for {path}"));
                            continue;
                        };
                        match self.apply_control(path, num) {
                            Ok(entry) => applied.push(entry),
                            Err(e) => errors.push(e),
                        }
                    }
                } else {
                    return Err("`controls` must be an object or array".to_owned());
                }
                if applied.is_empty() && !errors.is_empty() {
                    return Err(errors.join("; "));
                }
                Ok(json!({
                    "applied": applied,
                    "errors": errors,
                }))
            }
            "list_mod_routes" => {
                let pres = self
                    .shared
                    .last_presentation
                    .lock()
                    .ok()
                    .and_then(|g| g.clone());
                let modulation = pres
                    .as_ref()
                    .and_then(|d| d.get("modulation"))
                    .cloned()
                    .unwrap_or_else(|| json!({ "sources": [], "routes": [] }));
                let telemetry = pres
                    .as_ref()
                    .and_then(|d| d.get("modTelemetry"))
                    .cloned()
                    .unwrap_or(Value::Null);
                Ok(json!({
                    "modulation": modulation,
                    "modTelemetry": telemetry,
                }))
            }
            "set_mod_route" => {
                push_overwrite(
                    &self.shared.pending_editor_ipc,
                    json!({
                        "kind": "mcp-set-mod-route",
                        "route": arguments,
                    }),
                );
                Ok(json!({ "queued": true, "route": arguments }))
            }
            "remove_mod_route" => {
                if let Some(slot) = arguments.get("slot").and_then(Value::as_u64) {
                    push_overwrite(
                        &self.shared.pending_editor_ipc,
                        json!({
                            "kind": "node-command",
                            "nodeIds": [0],
                            "op": 2,
                            "args": [slot as f64],
                        }),
                    );
                    Ok(json!({ "queued": true, "slot": slot }))
                } else if let Some(id) = arguments.get("id").and_then(Value::as_str) {
                    push_overwrite(
                        &self.shared.pending_editor_ipc,
                        json!({
                            "kind": "mcp-remove-mod-route",
                            "id": id,
                        }),
                    );
                    Ok(json!({ "queued": true, "id": id }))
                } else {
                    Err("remove_mod_route requires `slot` or `id`".to_owned())
                }
            }
            "get_morph_state" => {
                let pres = self
                    .shared
                    .last_presentation
                    .lock()
                    .ok()
                    .and_then(|g| g.clone());
                let morph = pres
                    .as_ref()
                    .and_then(|d| d.get("morph"))
                    .cloned()
                    .unwrap_or(Value::Null);
                let editor_meta = pres
                    .as_ref()
                    .and_then(|d| d.get("morphEditorMeta"))
                    .cloned()
                    .unwrap_or(Value::Null);
                let bank_slots = pres
                    .as_ref()
                    .and_then(|d| d.get("morphBankSlots"))
                    .cloned()
                    .unwrap_or_else(|| json!([]));
                Ok(json!({
                    "morph": morph,
                    "morphEditorMeta": editor_meta,
                    "morphBankSlots": bank_slots,
                }))
            }
            "set_morph" => {
                let mut actions = Vec::new();
                if let Some(x) = arguments.get("x").and_then(Value::as_f64)
                    && let Ok(entry) = self.apply_control("/morphX", x)
                {
                    actions.push(json!({ "axis": "x", "applied": entry }));
                }
                if let Some(y) = arguments.get("y").and_then(Value::as_f64)
                    && let Ok(entry) = self.apply_control("/morphY", y)
                {
                    actions.push(json!({ "axis": "y", "applied": entry }));
                }
                if let Some(mv) = arguments.get("moveSite").and_then(Value::as_object)
                    && let (Some(idx), Some(sx), Some(sy)) = (
                        mv.get("index").and_then(Value::as_u64),
                        mv.get("x").and_then(Value::as_f64),
                        mv.get("y").and_then(Value::as_f64),
                    )
                {
                    push_overwrite(
                        &self.shared.pending_editor_ipc,
                        json!({
                            "kind": "node-command",
                            "nodeIds": [0],
                            "op": 11,
                            "args": [idx as f64, sx, sy],
                        }),
                    );
                    actions.push(json!({ "movedSite": idx, "x": sx, "y": sy }));
                }
                if let Some(tier) = arguments.get("qualityTier").and_then(Value::as_str) {
                    let code = match tier {
                        "studio" => 0.0,
                        "live" => 1.0,
                        "eco" => 2.0,
                        _ => -1.0,
                    };
                    push_overwrite(
                        &self.shared.pending_editor_ipc,
                        json!({
                            "kind": "node-command",
                            "nodeIds": [0],
                            "op": 14,
                            "args": [code],
                        }),
                    );
                    actions.push(json!({ "qualityTier": tier }));
                }
                if let Some(ms) = arguments.get("smoothingMs").and_then(Value::as_f64) {
                    push_overwrite(
                        &self.shared.pending_editor_ipc,
                        json!({
                            "kind": "node-command",
                            "nodeIds": [0],
                            "op": 15,
                            "args": [ms],
                        }),
                    );
                    actions.push(json!({ "smoothingMs": ms }));
                }
                if arguments.get("clear").and_then(Value::as_bool) == Some(true) {
                    push_overwrite(
                        &self.shared.pending_editor_ipc,
                        json!({
                            "kind": "node-command",
                            "nodeIds": [0],
                            "op": 16,
                            "args": [],
                        }),
                    );
                    actions.push(json!({ "cleared": true }));
                }
                Ok(json!({ "actions": actions }))
            }
            "list_presets" => {
                let presets = self
                    .shared
                    .last_presentation
                    .lock()
                    .ok()
                    .and_then(|g| g.as_ref().and_then(|d| d.get("presets")).cloned())
                    .unwrap_or_else(|| json!([]));
                Ok(json!({ "presets": presets }))
            }
            "apply_preset" => {
                if let Some(name) = arguments.get("name").and_then(Value::as_str) {
                    push_overwrite(
                        &self.shared.pending_editor_ipc,
                        json!({ "kind": "preset-apply", "name": name }),
                    );
                    Ok(json!({ "queued": true, "name": name }))
                } else if let Some(index) = arguments.get("index").and_then(Value::as_u64) {
                    push_overwrite(
                        &self.shared.pending_editor_ipc,
                        json!({ "kind": "preset-apply", "index": index }),
                    );
                    Ok(json!({ "queued": true, "index": index }))
                } else {
                    Err("apply_preset requires `name` or `index`".to_owned())
                }
            }
            "read_audio_telemetry" => {
                let meters = self.shared.snapshot_remote_meters();
                let rms = f64::from(meters.rms);
                let peak = f64::from(meters.peak);
                let rms_db = if rms > 1e-6 {
                    20.0 * rms.log10()
                } else {
                    -120.0
                };
                let peak_db = if peak > 1e-6 {
                    20.0 * peak.log10()
                } else {
                    -120.0
                };
                Ok(json!({
                    "rms": rms,
                    "peak": peak,
                    "rmsDb": rms_db,
                    "peakDb": peak_db,
                    "nodeMeters": meters.node_meters,
                    "quality": self.shared.quality_status_json(),
                }))
            }
            "audition_notes" => {
                if arguments.get("panic").and_then(Value::as_bool) == Some(true) {
                    push_overwrite(&self.shared.gui_midi, crate::GuiMidiEvent::Panic);
                    push_overwrite(
                        &self.shared.pending_editor_ipc,
                        json!({ "kind": "midi-panic" }),
                    );
                    return Ok(json!({ "panic": true }));
                }
                let on = arguments.get("on").and_then(Value::as_bool).unwrap_or(true);
                let velocity = arguments
                    .get("velocity")
                    .and_then(Value::as_u64)
                    .unwrap_or(if on { 100 } else { 0 })
                    .min(127);
                let notes: Vec<u64> = arguments
                    .get("notes")
                    .and_then(Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter_map(Value::as_u64)
                            .filter(|&n| n <= 127)
                            .collect()
                    })
                    .unwrap_or_default();
                if notes.is_empty() {
                    return Err(
                        "audition_notes requires non-empty `notes` array or `panic: true`"
                            .to_owned(),
                    );
                }
                for &note in &notes {
                    let midi_ev = if on {
                        crate::GuiMidiEvent::NoteOn {
                            note: note as u8,
                            velocity: velocity as u8,
                        }
                    } else {
                        crate::GuiMidiEvent::NoteOff { note: note as u8 }
                    };
                    push_overwrite(&self.shared.gui_midi, midi_ev);
                    push_overwrite(
                        &self.shared.pending_editor_ipc,
                        json!({
                            "kind": "midi-note",
                            "on": on,
                            "note": note,
                            "velocity": velocity,
                        }),
                    );
                }
                Ok(json!({ "queued": true, "on": on, "notes": notes, "velocity": velocity }))
            }
            "capture_audio_analysis" => {
                let meters = self.shared.snapshot_remote_meters();
                let rms = f64::from(meters.rms);
                let peak = f64::from(meters.peak);
                let rms_db = if rms > 1e-6 {
                    20.0 * rms.log10()
                } else {
                    -120.0
                };
                let peak_db = if peak > 1e-6 {
                    20.0 * peak.log10()
                } else {
                    -120.0
                };
                let crest_db = if rms > 1e-6 && peak >= rms {
                    20.0 * (peak / rms).log10()
                } else {
                    0.0
                };
                let analysis = self
                    .shared
                    .last_presentation
                    .lock()
                    .ok()
                    .and_then(|g| g.as_ref().and_then(|d| d.get("analysis")).cloned())
                    .unwrap_or(Value::Null);
                Ok(json!({
                    "rms": rms,
                    "peak": peak,
                    "rmsDb": rms_db,
                    "peakDb": peak_db,
                    "crestDb": crest_db,
                    "nodeMeters": meters.node_meters,
                    "analysis": analysis,
                    "quality": self.shared.quality_status_json(),
                }))
            }
            _ => Err(format!("Unknown MCP tool: {name}")),
        }
    }
}
