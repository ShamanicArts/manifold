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
    /// Host slots inside an open begin/end gesture, mapped to their latest sent
    /// normalized value so stale async host state echoes never snap back a drag.
    active: BTreeMap<u32, f64>,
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
        let view = authored
            .unwrap_or_else(|| {
                endpoints
                    .iter()
                    .map(|endpoint| {
                        json!({"id": endpoint["path"], "type": "parameter",
                            "label": endpoint["path"], "path": endpoint["path"]})
                    })
                    .collect()
            })
            .into_iter()
            // The DAW owns MIDI input; an on-screen keyboard has nowhere to
            // send notes in a plug-in.
            .filter(|item| item["type"] != "keyboard")
            .collect();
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
            active: BTreeMap::new(),
            revision: 0,
        })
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

    /// Suggested compact default logical height in points based on authored
    /// view items (avoids empty void below short control strips).
    pub fn preferred_height(&self) -> u32 {
        let header = if self.presets.is_empty() { 24 } else { 58 };
        let rows: u32 = self
            .view
            .iter()
            .map(|item| match item["type"].as_str().unwrap_or("") {
                "filterResponse" | "waveform" | "spectrum" | "meter" => 150,
                "section" | "group" => 36,
                _ => 42,
            })
            .sum();
        (header + rows + 24).clamp(180, 680)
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
            let normalized = self
                .active
                .get(&id)
                .copied()
                .unwrap_or_else(|| control["normalized"].as_f64().unwrap_or(0.0));
            let physical = min + normalized * (max - min);
            let value = if discrete { physical.round() } else { physical };
            let default = endpoint["default"]
                .as_f64()
                .or_else(|| self.initial.get(&k).copied())
                .unwrap_or(value);
            parameters.push(json!({"path": path, "min": min, "max": max, "value": value,
                "default": default, "discrete": discrete, "operation": "parameter.set"}));
            self.by_path
                .insert(path.to_owned(), HostControl { id, min, max });
        }
        self.revision += 1;
        json!({"revision": self.revision, "components": self.view, "parameters": parameters})
            .to_string()
    }

    /// Translate one egui command into host gestures. The first move of a
    /// control opens its gesture; [`Self::release`] closes it when the pointer
    /// lifts. Anything a plug-in cannot carry (notes, mapped controls) is
    /// refused with the reason.
    pub fn translate(&mut self, command: &Value) -> Result<Vec<HostGesture>, String> {
        let operation = command["operation"].as_str().unwrap_or_default();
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

    /// Close every open gesture once the pointer is up. Covers drags that
    /// ended where they began (no undoable commit) and discrete clicks.
    pub fn release(&mut self) -> Vec<HostGesture> {
        std::mem::take(&mut self.active)
            .into_keys()
            .map(|id| HostGesture::End { id })
            .collect()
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
    fn host_state_projects_to_physical_values_without_a_keyboard() {
        let mut face = face();
        let snapshot: Value = serde_json::from_str(&face.snapshot(&json!({"controls": [
            {"id": 1_000_001, "nodeId": 4, "parameterId": 0, "min": 0, "max": 2,
             "discrete": false, "normalized": 0.25}
        ]})))
        .unwrap();
        assert_eq!(snapshot["parameters"][0]["value"], 0.5);
        assert_eq!(snapshot["components"].as_array().unwrap().len(), 1);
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
}
