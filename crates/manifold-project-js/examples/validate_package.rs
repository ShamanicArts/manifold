//! Native package preflight and automated DSP safety validator, outside any DAW
//! or real-time audio callback.
//!
//! Usage:
//!   cargo run -p manifold-project-js --example validate_package -- <package.json> [--json]

use std::sync::Arc;

use manifold_core::custom_node::NodeRegistry;
use manifold_native::packs::register_official_packs;
use manifold_project_js::validation::{DspValidationConfig, validate_device_package};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let json_output = args.iter().any(|a| a == "--json");
    let path = args
        .iter()
        .find(|a| !a.starts_with("--"))
        .ok_or("usage: validate_package <package.json> [--json]")?;

    let bytes = std::fs::read(path)?;
    let mut registry = NodeRegistry::new();
    register_official_packs(&mut registry)
        .map_err(|e| format!("register official packs: {e:?}"))?;
    let registry = Arc::new(registry);

    match validate_device_package(&bytes, &registry, &DspValidationConfig::default()) {
        Ok(report) => {
            if json_output {
                println!("{}", serde_json::to_string_pretty(&report.to_json())?);
            } else {
                println!(
                    "Native DSP validation PASS: {}@{} ({}, {}in/{}out, latency={}, tail={:?}, \
                     silence_peak={:.2e}, exc_peak={:.4}, extreme_max_peak={:.4}, \
                     resources={}B, parity={})",
                    report.package_id,
                    report.package_version,
                    report.device_kind,
                    report.input_channels,
                    report.output_channels,
                    report.latency_samples,
                    report.tail_samples,
                    report.silence_peak,
                    report.excitation_peak,
                    report.extreme_max_peak,
                    report.resource_total_bytes,
                    report.native_pcm_sha256,
                );
            }
            Ok(())
        }
        Err(failure) => {
            if json_output {
                eprintln!("{}", serde_json::to_string_pretty(&failure.to_json())?);
            } else {
                eprintln!("{failure}");
            }
            std::process::exit(1);
        }
    }
}
