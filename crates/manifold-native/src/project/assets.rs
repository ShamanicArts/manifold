//! Sample/capture PCM embedding into portable project documents.

use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde_json::Value;

use super::*;

/// Store PCM for one node in a project document's `assets`, replacing any
/// existing asset for that node. Control-thread only: this encodes base64.
pub fn replace_sample_asset(
    document: &mut Value,
    node: u32,
    stereo: &[f32],
    source_rate: u32,
    label: &str,
    capture: Option<u32>,
) -> Result<(), ProjectError> {
    let frames = stereo.len() / 2;
    if !stereo.len().is_multiple_of(2)
        || !(8_000..=384_000).contains(&source_rate)
        || frames == 0
        || !stereo.iter().all(|sample| sample.is_finite())
    {
        return Err(ProjectError::Invalid("replacement sample"));
    }
    let assets = document
        .as_object_mut()
        .ok_or(ProjectError::Invalid("project"))?
        .entry("assets")
        .or_insert_with(|| Value::Array(Vec::new()))
        .as_array_mut()
        .ok_or(ProjectError::Invalid("assets"))?;
    let mut pcm = Vec::with_capacity(stereo.len() * 4);
    for sample in stereo {
        pcm.extend_from_slice(&sample.to_le_bytes());
    }
    let asset = serde_json::json!({
        "nodeId": node, "sourceRate": source_rate, "frames": frames,
        "label": label, "pcmF32Base64": STANDARD.encode(pcm),
    });
    if let Some(existing) = assets.iter_mut().find(|entry| entry["nodeId"] == node) {
        *existing = asset;
    } else {
        assets.push(asset);
    }
    if let Some(capture) = capture {
        document["signal"]["selectedCaptureNodeId"] = Value::from(capture);
        if let Some(sources) = document["signal"]["captureSources"].as_array() {
            let selected = sources.iter().find(|source| source["nodeId"] == capture);
            if let Some(source) = selected {
                document["signal"]["selectedCaptureSourceId"] = source["id"].clone();
            }
        }
    }
    Ok(())
}

impl NativeProject {
    /// Assemble a captured window into portable state on a host control thread.
    /// The returned bytes can be passed through the ordinary CLAP/VST3 state
    /// replacement path, which prepares a new graph before publication.
    pub fn embed_capture_asset(
        state: &[u8],
        capture: u32,
        instrument: u32,
        stereo: &[f32],
        source_rate: u32,
        label: &str,
    ) -> Result<Vec<u8>, ProjectError> {
        Self::embed_capture_asset_inner(
            state,
            capture,
            instrument,
            stereo,
            source_rate,
            label,
            None,
            empty_registry(),
        )
    }

    pub fn embed_capture_asset_with_registry(
        state: &[u8],
        capture: u32,
        instrument: u32,
        stereo: &[f32],
        source_rate: u32,
        label: &str,
        registry: &Arc<NodeRegistry>,
    ) -> Result<Vec<u8>, ProjectError> {
        Self::embed_capture_asset_inner(
            state,
            capture,
            instrument,
            stereo,
            source_rate,
            label,
            None,
            registry,
        )
    }

    pub fn embed_capture_asset_with_window(
        state: &[u8],
        capture: u32,
        instrument: u32,
        stereo: &[f32],
        source_rate: u32,
        label: &str,
        window: crate::host_transport::CaptureWindow,
    ) -> Result<Vec<u8>, ProjectError> {
        Self::embed_capture_asset_inner(
            state,
            capture,
            instrument,
            stereo,
            source_rate,
            label,
            Some(window),
            empty_registry(),
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn embed_capture_asset_with_window_and_registry(
        state: &[u8],
        capture: u32,
        instrument: u32,
        stereo: &[f32],
        source_rate: u32,
        label: &str,
        window: crate::host_transport::CaptureWindow,
        registry: &Arc<NodeRegistry>,
    ) -> Result<Vec<u8>, ProjectError> {
        Self::embed_capture_asset_inner(
            state,
            capture,
            instrument,
            stereo,
            source_rate,
            label,
            Some(window),
            registry,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn embed_capture_asset_inner(
        state: &[u8],
        capture: u32,
        instrument: u32,
        stereo: &[f32],
        source_rate: u32,
        label: &str,
        window: Option<crate::host_transport::CaptureWindow>,
        registry: &Arc<NodeRegistry>,
    ) -> Result<Vec<u8>, ProjectError> {
        let parsed = Self::parse_with_registry(state, registry)?;
        let mut document = parsed.document;
        if let Some(window) = window {
            let signal = &mut document["signal"];
            match window {
                crate::host_transport::CaptureWindow::Seconds(seconds) => {
                    signal["captureWindowMode"] = serde_json::json!("seconds");
                    signal["captureWindowSeconds"] = serde_json::json!(seconds);
                }
                crate::host_transport::CaptureWindow::Free => {
                    signal["captureWindowMode"] = serde_json::json!("free");
                    signal["captureWindowSeconds"] =
                        serde_json::json!((stereo.len() / 2) as f64 / f64::from(source_rate));
                }
                crate::host_transport::CaptureWindow::Bars {
                    bars,
                    tempo_bpm,
                    numerator,
                    denominator,
                } => {
                    signal["captureWindowMode"] = serde_json::json!("bars");
                    signal["captureWindowBars"] = serde_json::json!(bars);
                    signal["captureTempoBpm"] = serde_json::json!(tempo_bpm);
                    signal["captureTimeSignatureNumerator"] = serde_json::json!(numerator);
                    signal["captureTimeSignatureDenominator"] = serde_json::json!(denominator);
                    signal["captureWindowSeconds"] =
                        serde_json::json!((stereo.len() / 2) as f64 / f64::from(source_rate));
                }
            }
        }
        replace_sample_asset(
            &mut document,
            instrument,
            stereo,
            source_rate,
            label,
            Some(capture),
        )?;
        let bytes = serde_json::to_vec(&document).map_err(|_| ProjectError::Invalid("JSON"))?;
        Self::parse_with_registry(&bytes, registry)?;
        Ok(bytes)
    }
}
