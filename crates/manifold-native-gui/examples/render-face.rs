//! Render an exported device's standard face to a PPM image, headlessly.
//!
//! `cargo run -p manifold-native-gui --example render-face -- <package.json|device.json> <out.ppm>`
//!
//! A `manifold.package` is reduced to the same device definition
//! `build/plugin-export.rs` compiles into an exported plug-in; host controls
//! are synthesized from its endpoints at their initial values.

use std::io::Write;

use manifold_native_gui::PluginView;
use serde_json::{Value, json};

fn main() {
    let arguments: Vec<String> = std::env::args().collect();
    let (Some(input), Some(output)) = (arguments.get(1), arguments.get(2)) else {
        eprintln!("usage: render-face <package.json|device.json> <out.ppm>");
        std::process::exit(2);
    };
    let source: Value =
        serde_json::from_slice(&std::fs::read(input).expect("read input")).expect("input is JSON");
    let device = if source["format"] == "manifold.package" {
        json!({"name": source["state"]["name"].as_str().or(source["packageId"].as_str()).unwrap_or("Manifold"),
            "presentation": source["presentation"],
            "endpoints": source["state"]["endpoints"],
            "initialParameters": source["state"]["signal"]["initialParameters"],
            "presets": source["state"]["presets"]})
    } else {
        source
    };
    let initial = |endpoint: &Value| {
        device["initialParameters"]
            .as_array()
            .and_then(|parameters| {
                parameters
                    .iter()
                    .find(|p| p["nodeId"] == endpoint["nodeId"] && p["id"] == endpoint["id"])
            })
            .and_then(|p| p["value"].as_f64())
            .or_else(|| endpoint["default"].as_f64())
            .unwrap_or(0.0)
    };
    let controls: Vec<Value> = device["endpoints"]
        .as_array()
        .expect("device endpoints")
        .iter()
        .enumerate()
        .map(|(index, endpoint)| {
            let (min, max) = (
                endpoint["min"].as_f64().unwrap_or(0.0),
                endpoint["max"].as_f64().unwrap_or(1.0),
            );
            let normalized = ((initial(endpoint) - min) / (max - min)).clamp(0.0, 1.0);
            json!({"id": 1_000_000 + index, "nodeId": endpoint["nodeId"],
                "parameterId": endpoint["id"], "min": min, "max": max,
                "discrete": endpoint["discrete"], "normalized": normalized})
        })
        .collect();
    let mut view = PluginView::new(800, 600);
    view.receive_line(
        &json!({"kind": "state", "document": {"controls": controls, "device": device}}).to_string(),
    );
    let started = std::time::Instant::now();
    view.frame(0.0);
    view.frame(0.1);
    eprintln!("rendered {:?} in {:?}", view.size(), started.elapsed() / 2);
    let (width, height) = view.size();
    let mut file = std::fs::File::create(output).expect("create output");
    write!(file, "P6\n{width} {height}\n255\n").unwrap();
    for [r, g, b, _] in view.rgba() {
        file.write_all(&[r, g, b]).unwrap();
    }
}
