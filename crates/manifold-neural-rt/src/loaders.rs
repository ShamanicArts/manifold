//! Unified model loaders for NAM (`.nam`), AIDA-X / RTNeural (`.aidax` / `.json`),
//! GuitarML Proteus (`.json`), and the `no_std`-compatible `MFNN` compact binary codec.

use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
#[cfg(feature = "json")]
use alloc::string::ToString;
#[cfg(feature = "json")]
use alloc::vec;
use alloc::vec::Vec;
use core::fmt;

use crate::conv1d::{CausalConv1d, Conv1x1, DEFAULT_MAX_BLOCK, FilmLayer};
use crate::layers::{
    DenseLayer, GatingMode, GruLayer, GruModel, LinearFirModel, LstmLayer, LstmModel, MlpModel,
    ModelMetadata, NeuralEffectModel, WaveNetLayer, WaveNetLayerArray, WaveNetLayerFilms,
    WaveNetModel, WaveNetPostHead,
};
use crate::math::Activation;

/// 8-byte magic header for the compact little-endian `MFNN` v1 binary format.
pub const MFNN_MAGIC: [u8; 8] = *b"MFNN\x01\x00\x00\x00";

/// Errors produced when parsing JSON or binary neural model files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoadError {
    JsonParse(String),
    UnsupportedFormat(String),
    UnsupportedVersion(String),
    UnsupportedArchitecture(String),
    InvalidConfig(String),
    WeightCountMismatch { expected: usize, actual: usize },
    InvalidBinary(String),
    UnexpectedEof,
}

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::JsonParse(msg) => write!(f, "JSON parse error: {msg}"),
            Self::UnsupportedFormat(msg) => write!(f, "unsupported model format: {msg}"),
            Self::UnsupportedVersion(msg) => write!(f, "unsupported model version: {msg}"),
            Self::UnsupportedArchitecture(msg) => {
                write!(f, "unsupported architecture: {msg}")
            }
            Self::InvalidConfig(msg) => write!(f, "invalid model config: {msg}"),
            Self::WeightCountMismatch { expected, actual } => {
                write!(
                    f,
                    "weight count mismatch: expected {expected}, found {actual}"
                )
            }
            Self::InvalidBinary(msg) => write!(f, "invalid MFNN binary: {msg}"),
            Self::UnexpectedEof => write!(f, "unexpected end of MFNN binary payload"),
        }
    }
}

impl core::error::Error for LoadError {}

/// Model / payload type tag in an `MFNN` binary header.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum MfnnKind {
    Mlp = 1,
    Gru = 2,
    Lstm = 3,
    WaveNet = 4,
    Linear = 5,
    Ddsp = 6,
    MicroTcn = 7,
}

impl MfnnKind {
    pub fn from_u8(v: u8) -> Result<Self, LoadError> {
        match v {
            1 => Ok(Self::Mlp),
            2 => Ok(Self::Gru),
            3 => Ok(Self::Lstm),
            4 => Ok(Self::WaveNet),
            5 => Ok(Self::Linear),
            6 => Ok(Self::Ddsp),
            7 => Ok(Self::MicroTcn),
            _ => Err(LoadError::InvalidBinary(format!(
                "unknown MFNN kind tag: {v}"
            ))),
        }
    }
}

/// Decoded generic typed `MFNN` blob (e.g. `Ddsp` or `MicroTcn` weight payloads).
#[derive(Debug, Clone, PartialEq)]
pub struct MfnnBlob<'a> {
    pub kind: MfnnKind,
    pub metadata: ModelMetadata,
    pub payload: &'a [u8],
}

// ============================================================================
// JSON Loaders (.nam, .aidax, Proteus .json)
// ============================================================================

/// Auto-detect and parse a JSON neural model (`.nam`, `.aidax`, or GuitarML Proteus `.json`).
#[cfg(feature = "json")]
pub fn load_json_model(bytes: &[u8]) -> Result<NeuralEffectModel, LoadError> {
    let val: serde_json::Value =
        serde_json::from_slice(bytes).map_err(|e| LoadError::JsonParse(e.to_string()))?;
    load_json_value(&val)
}

#[cfg(feature = "json")]
fn load_json_value(val: &serde_json::Value) -> Result<NeuralEffectModel, LoadError> {
    let obj = val
        .as_object()
        .ok_or_else(|| LoadError::InvalidConfig("top-level JSON must be an object".into()))?;

    // 1. NAM (.nam): has "version", "architecture", "config", "weights"
    if obj.contains_key("architecture") && obj.contains_key("config") && obj.contains_key("weights")
    {
        return load_nam_value(val);
    }

    // 2. GuitarML Proteus (.json): has "model_data" and "state_dict"
    if obj.contains_key("model_data") && obj.contains_key("state_dict") {
        return load_proteus_value(val);
    }

    // 3. AIDA-X / RTNeural Keras (.aidax / .json): has "layers"
    if obj.contains_key("layers") {
        return load_aidax_value(val);
    }

    Err(LoadError::UnsupportedFormat(
        "could not detect NAM, AIDA-X, or Proteus JSON structure".into(),
    ))
}

#[cfg(feature = "json")]
struct WeightCursor<'a> {
    weights: &'a [f32],
    pos: usize,
}

#[cfg(feature = "json")]
impl<'a> WeightCursor<'a> {
    fn new(weights: &'a [f32]) -> Self {
        Self { weights, pos: 0 }
    }

    fn take(&mut self, count: usize) -> Result<&'a [f32], LoadError> {
        let end = self
            .pos
            .checked_add(count)
            .ok_or_else(|| LoadError::InvalidConfig("weight offset overflow".into()))?;
        if end > self.weights.len() {
            return Err(LoadError::WeightCountMismatch {
                expected: end,
                actual: self.weights.len(),
            });
        }
        let slice = &self.weights[self.pos..end];
        self.pos = end;
        Ok(slice)
    }

    fn take_one(&mut self) -> Result<f32, LoadError> {
        Ok(self.take(1)?[0])
    }

    fn ensure_exhausted(&self) -> Result<(), LoadError> {
        if self.pos != self.weights.len() {
            return Err(LoadError::WeightCountMismatch {
                expected: self.pos,
                actual: self.weights.len(),
            });
        }
        Ok(())
    }
}

#[cfg(feature = "json")]
fn validate_nam_semver(version: &str) -> Result<(u32, u32, u32), LoadError> {
    let base = version.split('-').next().unwrap_or(version);
    let mut parts = base.split('.');
    let major: u32 = parts
        .next()
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| LoadError::UnsupportedVersion(version.into()))?;
    let minor: u32 = parts
        .next()
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| LoadError::UnsupportedVersion(version.into()))?;
    let patch: u32 = parts
        .next()
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| LoadError::UnsupportedVersion(version.into()))?;
    if parts.next().is_some() {
        return Err(LoadError::UnsupportedVersion(version.into()));
    }
    if major != 0 || !(5..=7).contains(&minor) {
        return Err(LoadError::UnsupportedVersion(format!(
            "NAM version {version} is outside supported 0.5.x–0.7.x range"
        )));
    }
    Ok((major, minor, patch))
}

#[cfg(feature = "json")]
fn parse_f32_array(val: &serde_json::Value, ctx: &str) -> Result<Vec<f32>, LoadError> {
    let arr = val
        .as_array()
        .ok_or_else(|| LoadError::InvalidConfig(format!("{ctx} must be a JSON array")))?;
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        let f = item
            .as_f64()
            .ok_or_else(|| LoadError::InvalidConfig(format!("{ctx} contains non-numeric entry")))?
            as f32;
        if !f.is_finite() {
            return Err(LoadError::InvalidConfig(format!(
                "{ctx} contains non-finite float"
            )));
        }
        out.push(f);
    }
    Ok(out)
}

/// Flattened float tensor paired with its optional 2D `(rows, cols)` shape.
#[cfg(feature = "json")]
type ParsedTensor = (Vec<f32>, Option<(usize, usize)>);

/// Flatten either a 1D array `[...]` or a 2D nested array `[[...], ...]` into row-major `Vec<f32>`.
#[cfg(feature = "json")]
fn parse_tensor_flat(val: &serde_json::Value, ctx: &str) -> Result<ParsedTensor, LoadError> {
    let arr = val
        .as_array()
        .ok_or_else(|| LoadError::InvalidConfig(format!("{ctx} must be a JSON array")))?;
    if arr.is_empty() {
        return Ok((Vec::new(), Some((0, 0))));
    }
    if arr[0].is_array() {
        let rows = arr.len();
        let cols = arr[0]
            .as_array()
            .map(Vec::len)
            .ok_or_else(|| LoadError::InvalidConfig(format!("{ctx} malformed 2D array")))?;
        let mut out = Vec::with_capacity(rows * cols);
        for row_val in arr {
            let row = row_val
                .as_array()
                .ok_or_else(|| LoadError::InvalidConfig(format!("{ctx} inconsistent row type")))?;
            if row.len() != cols {
                return Err(LoadError::InvalidConfig(format!(
                    "{ctx} jagged 2D array row length"
                )));
            }
            for item in row {
                let f = item
                    .as_f64()
                    .ok_or_else(|| LoadError::InvalidConfig(format!("{ctx} non-numeric element")))?
                    as f32;
                if !f.is_finite() {
                    return Err(LoadError::InvalidConfig(format!("{ctx} non-finite float")));
                }
                out.push(f);
            }
        }
        Ok((out, Some((rows, cols))))
    } else {
        let flat = parse_f32_array(val, ctx)?;
        Ok((flat, None))
    }
}

#[cfg(feature = "json")]
fn transpose_2d(src: &[f32], src_rows: usize, src_cols: usize) -> Vec<f32> {
    let mut dst = vec![0.0_f32; src_rows * src_cols];
    for r in 0..src_rows {
        for c in 0..src_cols {
            dst[c * src_rows + r] = src[r * src_cols + c];
        }
    }
    dst
}

#[cfg(feature = "json")]
#[derive(Debug, Clone, Copy)]
struct FilmSpec {
    active: bool,
    shift: bool,
    groups: usize,
}

#[cfg(feature = "json")]
impl Default for FilmSpec {
    fn default() -> Self {
        Self {
            active: false,
            shift: true,
            groups: 1,
        }
    }
}

#[cfg(feature = "json")]
fn parse_film_spec(
    obj: &serde_json::Map<String, serde_json::Value>,
    key: &str,
    alt_key: &str,
) -> Result<FilmSpec, LoadError> {
    let Some(val) = obj.get(key).or_else(|| obj.get(alt_key)) else {
        return Ok(FilmSpec::default());
    };
    match val {
        serde_json::Value::Null => Ok(FilmSpec::default()),
        serde_json::Value::Bool(b) => Ok(FilmSpec {
            active: *b,
            shift: true,
            groups: 1,
        }),
        serde_json::Value::Object(m) => {
            let active = m.get("active").and_then(|v| v.as_bool()).unwrap_or(true);
            let shift = m.get("shift").and_then(|v| v.as_bool()).unwrap_or(true);
            let groups = m.get("groups").and_then(|v| v.as_u64()).unwrap_or(1) as usize;
            if groups == 0 {
                return Err(LoadError::InvalidConfig(format!(
                    "{key}.groups must be >= 1"
                )));
            }
            Ok(FilmSpec {
                active,
                shift,
                groups,
            })
        }
        _ => Err(LoadError::InvalidConfig(format!(
            "{key} must be a bool or object"
        ))),
    }
}

#[cfg(feature = "json")]
fn take_optional_film(
    spec: FilmSpec,
    cond_dim: usize,
    input_dim: usize,
    cursor: &mut WeightCursor<'_>,
) -> Result<Option<FilmLayer>, LoadError> {
    if !spec.active {
        return Ok(None);
    }
    if !cond_dim.is_multiple_of(spec.groups) {
        return Err(LoadError::InvalidConfig(
            "FiLM condition_size not divisible by groups".into(),
        ));
    }
    let out_dim = if spec.shift { 2 * input_dim } else { input_dim };
    let w_len = out_dim * (cond_dim / spec.groups);
    let weights = cursor.take(w_len)?;
    let bias = cursor.take(out_dim)?.to_vec();
    let film = FilmLayer::new(
        cond_dim,
        input_dim,
        spec.shift,
        spec.groups,
        weights,
        bias,
        DEFAULT_MAX_BLOCK,
    )
    .map_err(|e| LoadError::InvalidConfig(e.into()))?;
    Ok(Some(film))
}

#[cfg(feature = "json")]
fn parse_nam_metadata(
    obj: &serde_json::Map<String, serde_json::Value>,
    arch: &str,
) -> ModelMetadata {
    let mut meta = ModelMetadata {
        architecture: arch.into(),
        ..ModelMetadata::default()
    };
    if let Some(m) = obj.get("metadata").and_then(|v| v.as_object()) {
        meta.name = m.get("name").and_then(|v| v.as_str()).map(String::from);
        meta.gear_type = m
            .get("gear_type")
            .and_then(|v| v.as_str())
            .map(String::from);
        meta.input_level_dbu = m.get("input_level_dbu").and_then(|v| v.as_f64());
        meta.output_level_dbu = m.get("output_level_dbu").and_then(|v| v.as_f64());
        meta.loudness = m.get("loudness").and_then(|v| v.as_f64());
        meta.gain = m.get("gain").and_then(|v| v.as_f64());
        meta.sample_rate = m.get("sample_rate").and_then(|v| v.as_f64());
    }
    if let Some(sr) = obj.get("sample_rate").and_then(|v| v.as_f64()) {
        meta.sample_rate = Some(sr);
    }
    meta
}

#[cfg(feature = "json")]
fn load_nam_value(val: &serde_json::Value) -> Result<NeuralEffectModel, LoadError> {
    let obj = val
        .as_object()
        .ok_or_else(|| LoadError::InvalidConfig("NAM root must be an object".into()))?;

    let version = obj
        .get("version")
        .and_then(|v| v.as_str())
        .ok_or_else(|| LoadError::InvalidConfig("NAM missing 'version' string".into()))?;
    let _semver = validate_nam_semver(version)?;

    let arch = obj
        .get("architecture")
        .and_then(|v| v.as_str())
        .ok_or_else(|| LoadError::InvalidConfig("NAM missing 'architecture' string".into()))?;
    let config = obj
        .get("config")
        .and_then(|v| v.as_object())
        .ok_or_else(|| LoadError::InvalidConfig("NAM missing 'config' object".into()))?;
    let weights_val = obj
        .get("weights")
        .ok_or_else(|| LoadError::InvalidConfig("NAM missing 'weights' array".into()))?;
    let weights = parse_f32_array(weights_val, "NAM weights")?;
    let metadata = parse_nam_metadata(obj, arch);

    match arch {
        "WaveNet" => load_nam_wavenet(config, &weights, metadata),
        "LSTM" => load_nam_lstm(config, &weights, metadata),
        "Linear" => load_nam_linear(config, &weights, metadata),
        other => Err(LoadError::UnsupportedArchitecture(other.into())),
    }
}

#[cfg(feature = "json")]
fn parse_usize_field(
    obj: &serde_json::Map<String, serde_json::Value>,
    key: &str,
) -> Result<usize, LoadError> {
    obj.get(key)
        .and_then(|v| v.as_u64())
        .map(|v| v as usize)
        .ok_or_else(|| LoadError::InvalidConfig(format!("missing integer field '{key}'")))
}

#[cfg(feature = "json")]
fn load_nam_wavenet(
    config: &serde_json::Map<String, serde_json::Value>,
    weights: &[f32],
    metadata: ModelMetadata,
) -> Result<NeuralEffectModel, LoadError> {
    let layers_cfg = config
        .get("layers")
        .and_then(|v| v.as_array())
        .ok_or_else(|| LoadError::InvalidConfig("WaveNet config missing 'layers' array".into()))?;
    if layers_cfg.is_empty() {
        return Err(LoadError::InvalidConfig(
            "WaveNet 'layers' must not be empty".into(),
        ));
    }

    // Optional nested condition_dsp (has its own weights; consumes 0 floats from parent!).
    let condition_dsp = match config.get("condition_dsp") {
        None | Some(serde_json::Value::Null) => None,
        Some(sub_val) => Some(Box::new(load_nam_value(sub_val)?)),
    };

    let mut cursor = WeightCursor::new(weights);
    let mut layer_arrays = Vec::with_capacity(layers_cfg.len());

    for arr_val in layers_cfg {
        let arr_obj = arr_val.as_object().ok_or_else(|| {
            LoadError::InvalidConfig("WaveNet layer array entry must be an object".into())
        })?;

        let input_size = arr_obj
            .get("input_size")
            .and_then(|v| v.as_u64())
            .unwrap_or(1) as usize;
        let condition_size = arr_obj
            .get("condition_size")
            .and_then(|v| v.as_u64())
            .unwrap_or(1) as usize;
        let head_size = parse_usize_field(arr_obj, "head_size")?;
        let channels = parse_usize_field(arr_obj, "channels")?;
        let bottleneck = arr_obj
            .get("bottleneck")
            .and_then(|v| v.as_u64())
            .map(|v| v as usize)
            .unwrap_or(channels);

        let dilations_arr = arr_obj
            .get("dilations")
            .and_then(|v| v.as_array())
            .ok_or_else(|| LoadError::InvalidConfig("LayerArray missing 'dilations'".into()))?;
        if dilations_arr.is_empty() {
            return Err(LoadError::InvalidConfig(
                "LayerArray 'dilations' must not be empty".into(),
            ));
        }
        let mut dilations = Vec::with_capacity(dilations_arr.len());
        for d in dilations_arr {
            let dv = d.as_u64().ok_or_else(|| {
                LoadError::InvalidConfig("dilation must be positive integer".into())
            })? as usize;
            if dv == 0 {
                return Err(LoadError::InvalidConfig("dilation must be >= 1".into()));
            }
            dilations.push(dv);
        }
        let n_layers = dilations.len();

        let kernel_sizes: Vec<usize> =
            if let Some(ks) = arr_obj.get("kernel_sizes").and_then(|v| v.as_array()) {
                if ks.len() != n_layers {
                    return Err(LoadError::InvalidConfig(
                        "kernel_sizes length must match dilations length".into(),
                    ));
                }
                let mut out = Vec::with_capacity(n_layers);
                for k in ks {
                    out.push(k.as_u64().ok_or_else(|| {
                        LoadError::InvalidConfig("kernel_size must be integer".into())
                    })? as usize);
                }
                out
            } else {
                let k = parse_usize_field(arr_obj, "kernel_size")?;
                vec![k; n_layers]
            };

        let groups_input = arr_obj
            .get("groups_input")
            .and_then(|v| v.as_u64())
            .unwrap_or(1) as usize;
        let groups_input_mixin = arr_obj
            .get("groups_input_mixin")
            .and_then(|v| v.as_u64())
            .unwrap_or(1) as usize;
        let groups_1x1_default = arr_obj
            .get("groups_1x1")
            .and_then(|v| v.as_u64())
            .unwrap_or(1) as usize;
        let head_bias = arr_obj
            .get("head_bias")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);

        let (layer1x1_active, layer1x1_groups) =
            if let Some(l1) = arr_obj.get("layer1x1").and_then(|v| v.as_object()) {
                let active = l1.get("active").and_then(|v| v.as_bool()).unwrap_or(true);
                let g = l1
                    .get("groups")
                    .and_then(|v| v.as_u64())
                    .map(|v| v as usize)
                    .unwrap_or(groups_1x1_default);
                (active, g)
            } else {
                (true, groups_1x1_default)
            };

        let (head1x1_active, head1x1_out_ch, head1x1_groups) =
            if let Some(h1) = arr_obj.get("head1x1").and_then(|v| v.as_object()) {
                let active = h1.get("active").and_then(|v| v.as_bool()).unwrap_or(false);
                let out_c = h1
                    .get("out_channels")
                    .and_then(|v| v.as_u64())
                    .map(|v| v as usize)
                    .unwrap_or(bottleneck);
                let g = h1.get("groups").and_then(|v| v.as_u64()).unwrap_or(1) as usize;
                (active, out_c, g)
            } else {
                (false, bottleneck, 1)
            };
        let head_in_ch = if head1x1_active {
            head1x1_out_ch
        } else {
            bottleneck
        };

        // Primary activations per layer.
        let primary_acts: Vec<Activation> =
            if let Some(arr) = arr_obj.get("activations").and_then(|v| v.as_array()) {
                if arr.len() != n_layers {
                    return Err(LoadError::InvalidConfig(
                        "activations length must match dilations length".into(),
                    ));
                }
                let mut out = Vec::with_capacity(n_layers);
                for a in arr {
                    out.push(Activation::from_json_value(a).ok_or_else(|| {
                        LoadError::InvalidConfig(format!("unknown activation: {a}"))
                    })?);
                }
                out
            } else if let Some(a) = arr_obj.get("activation") {
                let act = Activation::from_json_value(a)
                    .ok_or_else(|| LoadError::InvalidConfig(format!("unknown activation: {a}")))?;
                vec![act; n_layers]
            } else {
                vec![Activation::Tanh; n_layers]
            };

        // Secondary (gate / blend) activations per layer.
        let secondary_acts: Vec<Activation> = if let Some(arr) = arr_obj
            .get("secondary_activations")
            .and_then(|v| v.as_array())
        {
            if arr.len() != n_layers {
                return Err(LoadError::InvalidConfig(
                    "secondary_activations length must match dilations length".into(),
                ));
            }
            let mut out = Vec::with_capacity(n_layers);
            for a in arr {
                out.push(Activation::from_json_value(a).ok_or_else(|| {
                    LoadError::InvalidConfig(format!("unknown secondary activation: {a}"))
                })?);
            }
            out
        } else if let Some(a) = arr_obj.get("secondary_activation") {
            if a.is_null() {
                vec![Activation::Sigmoid; n_layers]
            } else {
                let act = Activation::from_json_value(a).ok_or_else(|| {
                    LoadError::InvalidConfig(format!("unknown secondary activation: {a}"))
                })?;
                vec![act; n_layers]
            }
        } else {
            vec![Activation::Sigmoid; n_layers]
        };

        // Gating mode per layer.
        let gating_tag = if let Some(gm) = arr_obj.get("gating_mode").and_then(|v| v.as_str()) {
            gm.trim().to_ascii_lowercase()
        } else if arr_obj
            .get("gated")
            .and_then(|v| v.as_bool())
            .unwrap_or(false)
        {
            String::from("gated")
        } else {
            String::from("none")
        };

        // All 8 optional FiLM configs.
        let film_conv_pre = parse_film_spec(arr_obj, "conv_pre_film", "conv_pre_film_params")?;
        let film_conv_post = parse_film_spec(arr_obj, "conv_post_film", "conv_post_film_params")?;
        let film_mixin_pre = parse_film_spec(
            arr_obj,
            "input_mixin_pre_film",
            "input_mixin_pre_film_params",
        )?;
        let film_mixin_post = parse_film_spec(
            arr_obj,
            "input_mixin_post_film",
            "input_mixin_post_film_params",
        )?;
        let film_act_pre =
            parse_film_spec(arr_obj, "activation_pre_film", "activation_pre_film_params")?;
        let film_act_post = parse_film_spec(
            arr_obj,
            "activation_post_film",
            "activation_post_film_params",
        )?;
        let film_l1x1_post =
            parse_film_spec(arr_obj, "layer1x1_post_film", "layer1x1_post_film_params")?;
        let film_h1x1_post =
            parse_film_spec(arr_obj, "head1x1_post_film", "head1x1_post_film_params")?;

        // 1. Rechannel (no bias).
        let rechannel_w = cursor.take(channels * input_size)?;
        let rechannel = Conv1x1::from_pytorch_weights(input_size, channels, 1, rechannel_w, None)
            .map_err(|e| LoadError::InvalidConfig(e.into()))?;

        // 2. Layers.
        let mut layers = Vec::with_capacity(n_layers);
        for i in 0..n_layers {
            let gating_mode = match gating_tag.as_str() {
                "none" => GatingMode::None,
                "gated" => GatingMode::Gated {
                    input_act: primary_acts[i].clone(),
                    gate_act: secondary_acts[i].clone(),
                },
                "blended" => GatingMode::Blended {
                    input_act: primary_acts[i].clone(),
                    blend_act: secondary_acts[i].clone(),
                },
                other => {
                    return Err(LoadError::InvalidConfig(format!(
                        "unsupported gating_mode '{other}'"
                    )));
                }
            };
            let conv_out_ch = if gating_mode.is_dual_width() {
                2 * bottleneck
            } else {
                bottleneck
            };

            if !channels.is_multiple_of(groups_input) {
                return Err(LoadError::InvalidConfig(
                    "channels not divisible by groups_input".into(),
                ));
            }
            if !condition_size.is_multiple_of(groups_input_mixin) {
                return Err(LoadError::InvalidConfig(
                    "condition_size not divisible by groups_input_mixin".into(),
                ));
            }

            // 2a. Causal dilated conv (with bias).
            let conv_w_len = conv_out_ch * (channels / groups_input) * kernel_sizes[i];
            let conv_w = cursor.take(conv_w_len)?;
            let conv_b = cursor.take(conv_out_ch)?.to_vec();
            let conv = CausalConv1d::from_pytorch_weights(
                channels,
                conv_out_ch,
                kernel_sizes[i],
                dilations[i],
                groups_input,
                conv_w,
                Some(conv_b),
                DEFAULT_MAX_BLOCK,
            )
            .map_err(|e| LoadError::InvalidConfig(e.into()))?;

            // 2b. input_mixin (no bias).
            let mixin_w_len = conv_out_ch * (condition_size / groups_input_mixin);
            let mixin_w = cursor.take(mixin_w_len)?;
            let input_mixin = Conv1x1::from_pytorch_weights(
                condition_size,
                conv_out_ch,
                groups_input_mixin,
                mixin_w,
                None,
            )
            .map_err(|e| LoadError::InvalidConfig(e.into()))?;

            // 2c. Optional layer1x1 (with bias).
            let layer1x1 = if layer1x1_active {
                if !bottleneck.is_multiple_of(layer1x1_groups) {
                    return Err(LoadError::InvalidConfig(
                        "bottleneck not divisible by layer1x1 groups".into(),
                    ));
                }
                let l_w_len = channels * (bottleneck / layer1x1_groups);
                let l_w = cursor.take(l_w_len)?;
                let l_b = cursor.take(channels)?.to_vec();
                Some(
                    Conv1x1::from_pytorch_weights(
                        bottleneck,
                        channels,
                        layer1x1_groups,
                        l_w,
                        Some(l_b),
                    )
                    .map_err(|e| LoadError::InvalidConfig(e.into()))?,
                )
            } else {
                None
            };

            // 2d. Optional head1x1 (with bias).
            let head1x1 = if head1x1_active {
                if !bottleneck.is_multiple_of(head1x1_groups) {
                    return Err(LoadError::InvalidConfig(
                        "bottleneck not divisible by head1x1 groups".into(),
                    ));
                }
                let h_w_len = head1x1_out_ch * (bottleneck / head1x1_groups);
                let h_w = cursor.take(h_w_len)?;
                let h_b = cursor.take(head1x1_out_ch)?.to_vec();
                Some(
                    Conv1x1::from_pytorch_weights(
                        bottleneck,
                        head1x1_out_ch,
                        head1x1_groups,
                        h_w,
                        Some(h_b),
                    )
                    .map_err(|e| LoadError::InvalidConfig(e.into()))?,
                )
            } else {
                None
            };

            // 2e. All 8 optional FiLM hooks in exact NAM order.
            let films = WaveNetLayerFilms {
                conv_pre: take_optional_film(film_conv_pre, condition_size, channels, &mut cursor)?,
                conv_post: take_optional_film(
                    film_conv_post,
                    condition_size,
                    conv_out_ch,
                    &mut cursor,
                )?,
                input_mixin_pre: take_optional_film(
                    film_mixin_pre,
                    condition_size,
                    condition_size,
                    &mut cursor,
                )?,
                input_mixin_post: take_optional_film(
                    film_mixin_post,
                    condition_size,
                    conv_out_ch,
                    &mut cursor,
                )?,
                activation_pre: take_optional_film(
                    film_act_pre,
                    condition_size,
                    conv_out_ch,
                    &mut cursor,
                )?,
                activation_post: take_optional_film(
                    film_act_post,
                    condition_size,
                    bottleneck,
                    &mut cursor,
                )?,
                layer1x1_post: take_optional_film(
                    film_l1x1_post,
                    condition_size,
                    channels,
                    &mut cursor,
                )?,
                head1x1_post: take_optional_film(
                    film_h1x1_post,
                    condition_size,
                    head_in_ch,
                    &mut cursor,
                )?,
            };

            layers.push(WaveNetLayer {
                channels,
                bottleneck,
                condition_size,
                conv,
                input_mixin,
                layer1x1,
                head1x1,
                activation: primary_acts[i].clone(),
                gating_mode,
                films,
            });
        }

        // 3. head_rechannel (optional bias controlled by `head_bias`).
        let hr_w = cursor.take(head_size * head_in_ch)?;
        let hr_b = if head_bias {
            Some(cursor.take(head_size)?.to_vec())
        } else {
            None
        };
        let head_rechannel = Conv1x1::from_pytorch_weights(head_in_ch, head_size, 1, hr_w, hr_b)
            .map_err(|e| LoadError::InvalidConfig(e.into()))?;

        let arr = WaveNetLayerArray::new(
            input_size,
            condition_size,
            head_size,
            channels,
            bottleneck,
            head_bias,
            rechannel,
            layers,
            head_rechannel,
            DEFAULT_MAX_BLOCK,
        )
        .map_err(|e| LoadError::InvalidConfig(e.into()))?;
        layer_arrays.push(arr);
    }

    // Optional post-stack head.
    let post_head = match config.get("head") {
        None | Some(serde_json::Value::Null) => None,
        Some(head_val) => {
            let h_obj = head_val.as_object().ok_or_else(|| {
                LoadError::InvalidConfig("WaveNet 'head' must be null or object".into())
            })?;
            let in_c = h_obj
                .get("in_channels")
                .and_then(|v| v.as_u64())
                .map(|v| v as usize)
                .unwrap_or_else(|| layer_arrays[layer_arrays.len() - 1].head_size());
            let mid_c = h_obj
                .get("channels")
                .and_then(|v| v.as_u64())
                .map(|v| v as usize)
                .unwrap_or(in_c);
            let out_c = h_obj
                .get("out_channels")
                .and_then(|v| v.as_u64())
                .map(|v| v as usize)
                .unwrap_or(1);
            let act = h_obj
                .get("activation")
                .and_then(Activation::from_json_value)
                .unwrap_or(Activation::ReLU);
            let ks_arr = h_obj
                .get("kernel_sizes")
                .and_then(|v| v.as_array())
                .ok_or_else(|| {
                    LoadError::InvalidConfig("WaveNet head missing 'kernel_sizes'".into())
                })?;
            if ks_arr.is_empty() {
                return Err(LoadError::InvalidConfig(
                    "WaveNet head 'kernel_sizes' must not be empty".into(),
                ));
            }
            let mut head_layers = Vec::with_capacity(ks_arr.len());
            let mut cur_in = in_c;
            for (idx, k_val) in ks_arr.iter().enumerate() {
                let k = k_val.as_u64().ok_or_else(|| {
                    LoadError::InvalidConfig("WaveNet head kernel_size must be integer".into())
                })? as usize;
                let cur_out = if idx + 1 == ks_arr.len() {
                    out_c
                } else {
                    mid_c
                };
                let w = cursor.take(cur_out * cur_in * k)?;
                let b = cursor.take(cur_out)?.to_vec();
                let conv = CausalConv1d::from_pytorch_weights(
                    cur_in,
                    cur_out,
                    k,
                    1,
                    1,
                    w,
                    Some(b),
                    DEFAULT_MAX_BLOCK,
                )
                .map_err(|e| LoadError::InvalidConfig(e.into()))?;
                head_layers.push((act.clone(), conv));
                cur_in = cur_out;
            }
            Some(
                WaveNetPostHead::new(head_layers, DEFAULT_MAX_BLOCK)
                    .map_err(|e| LoadError::InvalidConfig(e.into()))?,
            )
        }
    };

    // Trailing `_head_scale` scalar consumed from weights!
    let head_scale = cursor.take_one()?;
    cursor.ensure_exhausted()?;

    let model = WaveNetModel::new(
        layer_arrays,
        post_head,
        head_scale,
        condition_dsp,
        DEFAULT_MAX_BLOCK,
        metadata,
    )
    .map_err(|e| LoadError::InvalidConfig(e.into()))?;

    Ok(NeuralEffectModel::WaveNet(Box::new(model)))
}

#[cfg(feature = "json")]
fn load_nam_lstm(
    config: &serde_json::Map<String, serde_json::Value>,
    weights: &[f32],
    metadata: ModelMetadata,
) -> Result<NeuralEffectModel, LoadError> {
    let num_layers = parse_usize_field(config, "num_layers")?;
    let input_size = parse_usize_field(config, "input_size")?;
    let hidden_size = parse_usize_field(config, "hidden_size")?;
    let output_size = config
        .get("output_size")
        .and_then(|v| v.as_u64())
        .unwrap_or(1) as usize;
    if num_layers == 0 || input_size == 0 || hidden_size == 0 || output_size == 0 {
        return Err(LoadError::InvalidConfig(
            "NAM LSTM dimensions must be non-zero".into(),
        ));
    }

    let mut cursor = WeightCursor::new(weights);
    let mut layers = Vec::with_capacity(num_layers);

    for l in 0..num_layers {
        let layer_in = if l == 0 { input_size } else { hidden_size };
        let w_len = 4 * hidden_size * (layer_in + hidden_size);
        let w = cursor.take(w_len)?;
        let b = cursor.take(4 * hidden_size)?.to_vec();
        let h_0 = cursor.take(hidden_size)?.to_vec();
        let c_0 = cursor.take(hidden_size)?.to_vec();
        layers.push(
            LstmLayer::new(layer_in, hidden_size, w, b, h_0, c_0)
                .map_err(|e| LoadError::InvalidConfig(e.into()))?,
        );
    }

    let head_w = cursor.take(output_size * hidden_size)?;
    let head_b = cursor.take(output_size)?.to_vec();
    cursor.ensure_exhausted()?;

    let model = LstmModel::new(layers, head_w, head_b, false, metadata)
        .map_err(|e| LoadError::InvalidConfig(e.into()))?;
    Ok(NeuralEffectModel::Lstm(Box::new(model)))
}

#[cfg(feature = "json")]
fn load_nam_linear(
    config: &serde_json::Map<String, serde_json::Value>,
    weights: &[f32],
    metadata: ModelMetadata,
) -> Result<NeuralEffectModel, LoadError> {
    let receptive_field = parse_usize_field(config, "receptive_field")?;
    let has_bias = config
        .get("bias")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let mut cursor = WeightCursor::new(weights);
    let w = cursor.take(receptive_field)?;
    let b = if has_bias {
        Some(cursor.take(1)?.to_vec())
    } else {
        None
    };
    cursor.ensure_exhausted()?;

    let model = LinearFirModel::new(1, 1, receptive_field, w, b, DEFAULT_MAX_BLOCK, metadata)
        .map_err(|e| LoadError::InvalidConfig(e.into()))?;
    Ok(NeuralEffectModel::Linear(Box::new(model)))
}

// ============================================================================
// AIDA-X (.aidax / RTNeural Keras JSON)
// ============================================================================

#[cfg(feature = "json")]
fn load_aidax_value(val: &serde_json::Value) -> Result<NeuralEffectModel, LoadError> {
    let obj = val
        .as_object()
        .ok_or_else(|| LoadError::InvalidConfig("AIDA-X root must be an object".into()))?;
    let layers_json = obj
        .get("layers")
        .and_then(|v| v.as_array())
        .ok_or_else(|| LoadError::InvalidConfig("AIDA-X missing 'layers' array".into()))?;
    if layers_json.is_empty() {
        return Err(LoadError::InvalidConfig(
            "AIDA-X 'layers' must not be empty".into(),
        ));
    }

    let residual_skip = match obj.get("in_skip") {
        Some(serde_json::Value::Bool(b)) => *b,
        Some(serde_json::Value::Number(n)) => n.as_i64().unwrap_or(0) != 0,
        _ => false,
    };

    let mut metadata = ModelMetadata {
        sample_rate: Some(48_000.0),
        ..ModelMetadata::default()
    };
    if let Some(m) = obj.get("metadata").and_then(|v| v.as_object()) {
        metadata.name = m.get("name").and_then(|v| v.as_str()).map(String::from);
        metadata.gear_type = m
            .get("gear_type")
            .and_then(|v| v.as_str())
            .map(String::from);
        metadata.gain = m.get("gain").and_then(|v| v.as_f64());
        if let Some(sr) = m.get("sample_rate").and_then(|v| v.as_f64()) {
            metadata.sample_rate = Some(sr);
        }
    }
    if let Some(sr) = obj.get("sample_rate").and_then(|v| v.as_f64()) {
        metadata.sample_rate = Some(sr);
    }

    let in_shape_dim: Option<usize> =
        obj.get("in_shape")
            .and_then(|v| v.as_array())
            .and_then(|a| {
                a.iter()
                    .rev()
                    .find_map(|item| item.as_u64().filter(|&n| n > 0).map(|n| n as usize))
            });

    // Classify layer sequence by first layer type.
    let first_type = layers_json[0]
        .get("type")
        .and_then(|v| v.as_str())
        .ok_or_else(|| LoadError::InvalidConfig("AIDA-X layer missing 'type'".into()))?
        .to_ascii_lowercase();

    match first_type.as_str() {
        "gru" => {
            metadata.architecture = "AIDA-X GRU".into();
            load_aidax_gru(layers_json, in_shape_dim, residual_skip, metadata)
        }
        "lstm" => {
            metadata.architecture = "AIDA-X LSTM".into();
            load_aidax_lstm(layers_json, in_shape_dim, residual_skip, metadata)
        }
        "dense" => {
            metadata.architecture = "AIDA-X MLP".into();
            load_aidax_mlp(layers_json, in_shape_dim, residual_skip, metadata)
        }
        other => Err(LoadError::UnsupportedArchitecture(format!(
            "AIDA-X layer type '{other}'"
        ))),
    }
}

#[cfg(feature = "json")]
fn parse_keras_dense_head(
    layer_obj: &serde_json::Map<String, serde_json::Value>,
    in_dim: usize,
) -> Result<(Vec<f32>, Vec<f32>, usize, Activation), LoadError> {
    let w_arr = layer_obj
        .get("weights")
        .and_then(|v| v.as_array())
        .ok_or_else(|| LoadError::InvalidConfig("dense layer missing 'weights'".into()))?;
    if w_arr.is_empty() {
        return Err(LoadError::InvalidConfig("dense layer weights empty".into()));
    }
    let (k_flat, k_shape) = parse_tensor_flat(&w_arr[0], "dense kernel")?;
    let out_dim = if let Some((r, c)) = k_shape {
        if r != in_dim {
            return Err(LoadError::InvalidConfig(format!(
                "dense kernel rows {r} != expected in_dim {in_dim}"
            )));
        }
        c
    } else if let Some(s) = layer_obj.get("shape").and_then(|v| v.as_array()) {
        s.last()
            .and_then(|v| v.as_u64())
            .map(|v| v as usize)
            .ok_or_else(|| LoadError::InvalidConfig("dense shape missing out_dim".into()))?
    } else if in_dim > 0 && k_flat.len().is_multiple_of(in_dim) {
        k_flat.len() / in_dim
    } else {
        return Err(LoadError::InvalidConfig(
            "cannot infer dense out_dim".into(),
        ));
    };

    if k_flat.len() != in_dim * out_dim {
        return Err(LoadError::WeightCountMismatch {
            expected: in_dim * out_dim,
            actual: k_flat.len(),
        });
    }
    // Keras kernel is [in_dim, out_dim] -> transpose to row-major [out_dim, in_dim].
    let w_row_major = transpose_2d(&k_flat, in_dim, out_dim);
    let bias = if w_arr.len() >= 2 {
        let (b_flat, _) = parse_tensor_flat(&w_arr[1], "dense bias")?;
        if b_flat.len() != out_dim {
            return Err(LoadError::WeightCountMismatch {
                expected: out_dim,
                actual: b_flat.len(),
            });
        }
        b_flat
    } else {
        vec![0.0_f32; out_dim]
    };
    let act = layer_obj
        .get("activation")
        .and_then(Activation::from_json_value)
        .unwrap_or(Activation::Identity);

    Ok((w_row_major, bias, out_dim, act))
}

#[cfg(feature = "json")]
fn load_aidax_gru(
    layers_json: &[serde_json::Value],
    in_shape_dim: Option<usize>,
    residual_skip: bool,
    metadata: ModelMetadata,
) -> Result<NeuralEffectModel, LoadError> {
    let mut gru_layers = Vec::new();
    let mut cur_in = in_shape_dim;
    let mut dense_head: Option<(Vec<f32>, Vec<f32>)> = None;

    for (idx, layer_val) in layers_json.iter().enumerate() {
        let l_obj = layer_val
            .as_object()
            .ok_or_else(|| LoadError::InvalidConfig("AIDA-X layer must be object".into()))?;
        let l_type = l_obj
            .get("type")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_ascii_lowercase();

        match l_type.as_str() {
            "gru" => {
                if dense_head.is_some() {
                    return Err(LoadError::InvalidConfig(
                        "unexpected GRU layer after dense head".into(),
                    ));
                }
                let w_arr = l_obj
                    .get("weights")
                    .and_then(|v| v.as_array())
                    .ok_or_else(|| {
                        LoadError::InvalidConfig("GRU layer missing 'weights'".into())
                    })?;
                if w_arr.len() < 3 {
                    return Err(LoadError::InvalidConfig(
                        "GRU weights must contain [kernel, recurrent_kernel, bias]".into(),
                    ));
                }
                let (k_flat, k_shape) = parse_tensor_flat(&w_arr[0], "GRU kernel")?;
                let (rk_flat, rk_shape) = parse_tensor_flat(&w_arr[1], "GRU recurrent_kernel")?;
                let (b_flat, b_shape) = parse_tensor_flat(&w_arr[2], "GRU bias")?;

                // Infer hidden_size H and in_dim from shapes (Keras kernel: [in_dim, 3H], rk: [H, 3H]).
                let hidden_size = if let Some((h, gates)) = rk_shape {
                    if gates != 3 * h {
                        return Err(LoadError::InvalidConfig(
                            "GRU recurrent_kernel shape must be [H, 3*H]".into(),
                        ));
                    }
                    h
                } else if let Some(s) = l_obj.get("shape").and_then(|v| v.as_array()) {
                    s.last()
                        .and_then(|v| v.as_u64())
                        .map(|v| v as usize)
                        .ok_or_else(|| {
                            LoadError::InvalidConfig("GRU shape missing hidden_size".into())
                        })?
                } else {
                    return Err(LoadError::InvalidConfig(
                        "cannot infer GRU hidden_size".into(),
                    ));
                };

                let in_dim = if let Some((r, c)) = k_shape {
                    if c != 3 * hidden_size {
                        return Err(LoadError::InvalidConfig(
                            "GRU kernel cols != 3 * hidden_size".into(),
                        ));
                    }
                    r
                } else if let Some(ci) = cur_in {
                    ci
                } else if hidden_size > 0 && k_flat.len().is_multiple_of(3 * hidden_size) {
                    k_flat.len() / (3 * hidden_size)
                } else {
                    return Err(LoadError::InvalidConfig("cannot infer GRU in_dim".into()));
                };

                if let Some(expected_in) = cur_in
                    && expected_in != in_dim
                {
                    return Err(LoadError::InvalidConfig(format!(
                        "GRU layer {idx} in_dim {in_dim} != expected {expected_in}"
                    )));
                }
                let gates = 3 * hidden_size;
                if k_flat.len() != in_dim * gates || rk_flat.len() != hidden_size * gates {
                    return Err(LoadError::InvalidConfig("GRU weight count mismatch".into()));
                }

                // Keras GRU is ALREADY in canonical (z, r, n) order; transpose [in, 3H] -> [3H, in].
                let w_ih = transpose_2d(&k_flat, in_dim, gates);
                let w_hh = transpose_2d(&rk_flat, hidden_size, gates);

                // Dual bias: [[b_ih], [b_hh]] (shape [2, 3H]) or flat 6H or single 3H.
                let (b_ih, b_hh) = if b_shape == Some((2, gates)) || b_flat.len() == 2 * gates {
                    (b_flat[..gates].to_vec(), b_flat[gates..2 * gates].to_vec())
                } else if b_flat.len() == gates {
                    (b_flat, vec![0.0_f32; gates])
                } else {
                    return Err(LoadError::InvalidConfig(format!(
                        "GRU bias length {} incompatible with 3*H={gates}",
                        b_flat.len()
                    )));
                };

                let layer = GruLayer::new(
                    in_dim,
                    hidden_size,
                    &w_ih,
                    &w_hh,
                    b_ih,
                    b_hh,
                    vec![0.0_f32; hidden_size],
                )
                .map_err(|e| LoadError::InvalidConfig(e.into()))?;
                gru_layers.push(layer);
                cur_in = Some(hidden_size);
            }
            "dense" => {
                if dense_head.is_some() {
                    return Err(LoadError::InvalidConfig(
                        "multiple dense heads after GRU are not supported".into(),
                    ));
                }
                let in_d = cur_in.ok_or_else(|| {
                    LoadError::InvalidConfig("dense head missing preceding GRU".into())
                })?;
                let (w, b, _, _) = parse_keras_dense_head(l_obj, in_d)?;
                dense_head = Some((w, b));
            }
            other => {
                return Err(LoadError::UnsupportedArchitecture(format!(
                    "unsupported layer '{other}' inside AIDA-X GRU"
                )));
            }
        }
    }

    let last_h = gru_layers
        .last()
        .map(GruLayer::hidden_size)
        .ok_or_else(|| LoadError::InvalidConfig("AIDA-X GRU has no GRU layers".into()))?;
    let (head_w, head_b) = match dense_head {
        Some(pair) => pair,
        None => {
            let mut eye = vec![0.0_f32; last_h * last_h];
            for i in 0..last_h {
                eye[i * last_h + i] = 1.0;
            }
            (eye, vec![0.0_f32; last_h])
        }
    };

    let model = GruModel::new(gru_layers, &head_w, head_b, residual_skip, metadata)
        .map_err(|e| LoadError::InvalidConfig(e.into()))?;
    Ok(NeuralEffectModel::Gru(Box::new(model)))
}

#[cfg(feature = "json")]
fn load_aidax_lstm(
    layers_json: &[serde_json::Value],
    in_shape_dim: Option<usize>,
    residual_skip: bool,
    metadata: ModelMetadata,
) -> Result<NeuralEffectModel, LoadError> {
    let mut lstm_layers = Vec::new();
    let mut cur_in = in_shape_dim;
    let mut dense_head: Option<(Vec<f32>, Vec<f32>)> = None;

    for (idx, layer_val) in layers_json.iter().enumerate() {
        let l_obj = layer_val
            .as_object()
            .ok_or_else(|| LoadError::InvalidConfig("AIDA-X layer must be object".into()))?;
        let l_type = l_obj
            .get("type")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_ascii_lowercase();

        match l_type.as_str() {
            "lstm" => {
                if dense_head.is_some() {
                    return Err(LoadError::InvalidConfig(
                        "unexpected LSTM layer after dense head".into(),
                    ));
                }
                let w_arr = l_obj
                    .get("weights")
                    .and_then(|v| v.as_array())
                    .ok_or_else(|| {
                        LoadError::InvalidConfig("LSTM layer missing 'weights'".into())
                    })?;
                if w_arr.len() < 3 {
                    return Err(LoadError::InvalidConfig(
                        "LSTM weights must contain [kernel, recurrent_kernel, bias]".into(),
                    ));
                }
                let (k_flat, k_shape) = parse_tensor_flat(&w_arr[0], "LSTM kernel")?;
                let (rk_flat, rk_shape) = parse_tensor_flat(&w_arr[1], "LSTM recurrent_kernel")?;
                let (b_flat, b_shape) = parse_tensor_flat(&w_arr[2], "LSTM bias")?;

                let hidden_size = if let Some((h, gates)) = rk_shape {
                    if gates != 4 * h {
                        return Err(LoadError::InvalidConfig(
                            "LSTM recurrent_kernel shape must be [H, 4*H]".into(),
                        ));
                    }
                    h
                } else if let Some(s) = l_obj.get("shape").and_then(|v| v.as_array()) {
                    s.last()
                        .and_then(|v| v.as_u64())
                        .map(|v| v as usize)
                        .ok_or_else(|| {
                            LoadError::InvalidConfig("LSTM shape missing hidden_size".into())
                        })?
                } else {
                    return Err(LoadError::InvalidConfig(
                        "cannot infer LSTM hidden_size".into(),
                    ));
                };

                let in_dim = if let Some((r, c)) = k_shape {
                    if c != 4 * hidden_size {
                        return Err(LoadError::InvalidConfig(
                            "LSTM kernel cols != 4 * hidden_size".into(),
                        ));
                    }
                    r
                } else if let Some(ci) = cur_in {
                    ci
                } else if hidden_size > 0 && k_flat.len().is_multiple_of(4 * hidden_size) {
                    k_flat.len() / (4 * hidden_size)
                } else {
                    return Err(LoadError::InvalidConfig("cannot infer LSTM in_dim".into()));
                };

                if let Some(expected_in) = cur_in
                    && expected_in != in_dim
                {
                    return Err(LoadError::InvalidConfig(format!(
                        "LSTM layer {idx} in_dim {in_dim} != expected {expected_in}"
                    )));
                }
                let gates = 4 * hidden_size;
                if k_flat.len() != in_dim * gates || rk_flat.len() != hidden_size * gates {
                    return Err(LoadError::InvalidConfig(
                        "LSTM weight count mismatch".into(),
                    ));
                }

                let w_ih = transpose_2d(&k_flat, in_dim, gates);
                let w_hh = transpose_2d(&rk_flat, hidden_size, gates);

                let (b_ih, b_hh) = if b_shape == Some((2, gates)) || b_flat.len() == 2 * gates {
                    (b_flat[..gates].to_vec(), b_flat[gates..2 * gates].to_vec())
                } else if b_flat.len() == gates {
                    (b_flat, vec![0.0_f32; gates])
                } else {
                    return Err(LoadError::InvalidConfig(format!(
                        "LSTM bias length {} incompatible with 4*H={gates}",
                        b_flat.len()
                    )));
                };

                let layer = LstmLayer::from_split_weights(
                    in_dim,
                    hidden_size,
                    &w_ih,
                    &w_hh,
                    &b_ih,
                    &b_hh,
                    vec![0.0_f32; hidden_size],
                    vec![0.0_f32; hidden_size],
                )
                .map_err(|e| LoadError::InvalidConfig(e.into()))?;
                lstm_layers.push(layer);
                cur_in = Some(hidden_size);
            }
            "dense" => {
                if dense_head.is_some() {
                    return Err(LoadError::InvalidConfig(
                        "multiple dense heads after LSTM are not supported".into(),
                    ));
                }
                let in_d = cur_in.ok_or_else(|| {
                    LoadError::InvalidConfig("dense head missing preceding LSTM".into())
                })?;
                let (w, b, _, _) = parse_keras_dense_head(l_obj, in_d)?;
                dense_head = Some((w, b));
            }
            other => {
                return Err(LoadError::UnsupportedArchitecture(format!(
                    "unsupported layer '{other}' inside AIDA-X LSTM"
                )));
            }
        }
    }

    let last_h = lstm_layers
        .last()
        .map(LstmLayer::hidden_size)
        .ok_or_else(|| LoadError::InvalidConfig("AIDA-X LSTM has no LSTM layers".into()))?;
    let (head_w, head_b) = match dense_head {
        Some(pair) => pair,
        None => {
            let mut eye = vec![0.0_f32; last_h * last_h];
            for i in 0..last_h {
                eye[i * last_h + i] = 1.0;
            }
            (eye, vec![0.0_f32; last_h])
        }
    };

    let model = LstmModel::new(lstm_layers, &head_w, head_b, residual_skip, metadata)
        .map_err(|e| LoadError::InvalidConfig(e.into()))?;
    Ok(NeuralEffectModel::Lstm(Box::new(model)))
}

#[cfg(feature = "json")]
fn load_aidax_mlp(
    layers_json: &[serde_json::Value],
    in_shape_dim: Option<usize>,
    residual_skip: bool,
    metadata: ModelMetadata,
) -> Result<NeuralEffectModel, LoadError> {
    let mut dense_layers = Vec::with_capacity(layers_json.len());
    let mut cur_in = in_shape_dim.unwrap_or(1);

    for layer_val in layers_json {
        let l_obj = layer_val
            .as_object()
            .ok_or_else(|| LoadError::InvalidConfig("AIDA-X layer must be object".into()))?;
        let l_type = l_obj
            .get("type")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if l_type != "dense" {
            return Err(LoadError::UnsupportedArchitecture(format!(
                "unsupported layer '{l_type}' inside AIDA-X MLP"
            )));
        }
        let (w, b, out_d, act) = parse_keras_dense_head(l_obj, cur_in)?;
        dense_layers.push(
            DenseLayer::new(cur_in, out_d, &w, Some(b), act)
                .map_err(|e| LoadError::InvalidConfig(e.into()))?,
        );
        cur_in = out_d;
    }

    let model = MlpModel::new(dense_layers, residual_skip, DEFAULT_MAX_BLOCK, metadata)
        .map_err(|e| LoadError::InvalidConfig(e.into()))?;
    Ok(NeuralEffectModel::Mlp(Box::new(model)))
}

// ============================================================================
// GuitarML Proteus (.json: model_data + PyTorch state_dict)
// ============================================================================

/// Swap PyTorch GRU `(r, z, n)` gate order to canonical `(z, r, n)` for a `(3H, cols)` row-major matrix.
#[cfg(feature = "json")]
fn swap_gru_rzn_to_zrn_matrix(src: &[f32], hidden: usize, cols: usize) -> Vec<f32> {
    let block = hidden * cols;
    let mut dst = vec![0.0_f32; 3 * block];
    // z (was rows H..2H) -> rows 0..H
    dst[0..block].copy_from_slice(&src[block..2 * block]);
    // r (was rows 0..H) -> rows H..2H
    dst[block..2 * block].copy_from_slice(&src[0..block]);
    // n (rows 2H..3H) unchanged
    dst[2 * block..3 * block].copy_from_slice(&src[2 * block..3 * block]);
    dst
}

/// Swap PyTorch GRU `(r, z, n)` gate order to canonical `(z, r, n)` for a `3H` bias vector.
#[cfg(feature = "json")]
fn swap_gru_rzn_to_zrn_bias(src: &[f32], hidden: usize) -> Vec<f32> {
    let mut dst = vec![0.0_f32; 3 * hidden];
    dst[0..hidden].copy_from_slice(&src[hidden..2 * hidden]);
    dst[hidden..2 * hidden].copy_from_slice(&src[0..hidden]);
    dst[2 * hidden..3 * hidden].copy_from_slice(&src[2 * hidden..3 * hidden]);
    dst
}

#[cfg(feature = "json")]
fn load_proteus_value(val: &serde_json::Value) -> Result<NeuralEffectModel, LoadError> {
    let obj = val
        .as_object()
        .ok_or_else(|| LoadError::InvalidConfig("Proteus root must be an object".into()))?;
    let model_data = obj
        .get("model_data")
        .and_then(|v| v.as_object())
        .ok_or_else(|| LoadError::InvalidConfig("Proteus missing 'model_data'".into()))?;
    let state_dict = obj
        .get("state_dict")
        .and_then(|v| v.as_object())
        .ok_or_else(|| LoadError::InvalidConfig("Proteus missing 'state_dict'".into()))?;

    let unit_type = model_data
        .get("unit_type")
        .and_then(|v| v.as_str())
        .unwrap_or("LSTM")
        .to_ascii_uppercase();
    let hidden_size = parse_usize_field(model_data, "hidden_size")?;
    let input_size = model_data
        .get("input_size")
        .and_then(|v| v.as_u64())
        .unwrap_or(1) as usize;
    let output_size = model_data
        .get("output_size")
        .and_then(|v| v.as_u64())
        .unwrap_or(1) as usize;
    let num_layers = if let Some(n) = model_data.get("num_layers").and_then(|v| v.as_u64()) {
        n as usize
    } else {
        let mut count = 0;
        while state_dict.contains_key(&format!("rec.weight_ih_l{count}")) {
            count += 1;
        }
        count.max(1)
    };

    let sample_rate = obj
        .get("sample_rate")
        .and_then(|v| v.as_f64())
        .or_else(|| model_data.get("sample_rate").and_then(|v| v.as_f64()))
        .unwrap_or(44_100.0);

    let metadata = ModelMetadata {
        name: model_data
            .get("name")
            .and_then(|v| v.as_str())
            .map(String::from),
        architecture: format!("Proteus {unit_type}"),
        sample_rate: Some(sample_rate),
        ..ModelMetadata::default()
    };

    let lin_w_val = state_dict
        .get("lin.weight")
        .ok_or_else(|| LoadError::InvalidConfig("Proteus missing 'lin.weight'".into()))?;
    let lin_b_val = state_dict
        .get("lin.bias")
        .ok_or_else(|| LoadError::InvalidConfig("Proteus missing 'lin.bias'".into()))?;
    let (lin_w, _) = parse_tensor_flat(lin_w_val, "lin.weight")?;
    let (lin_b, _) = parse_tensor_flat(lin_b_val, "lin.bias")?;
    if lin_w.len() != output_size * hidden_size || lin_b.len() != output_size {
        return Err(LoadError::InvalidConfig(
            "Proteus linear head weight/bias mismatch".into(),
        ));
    }

    match unit_type.as_str() {
        "LSTM" => {
            let mut layers = Vec::with_capacity(num_layers);
            for l in 0..num_layers {
                let layer_in = if l == 0 { input_size } else { hidden_size };
                let (w_ih, _) = parse_tensor_flat(
                    state_dict
                        .get(&format!("rec.weight_ih_l{l}"))
                        .ok_or_else(|| {
                            LoadError::InvalidConfig(format!("missing rec.weight_ih_l{l}"))
                        })?,
                    "rec.weight_ih",
                )?;
                let (w_hh, _) = parse_tensor_flat(
                    state_dict
                        .get(&format!("rec.weight_hh_l{l}"))
                        .ok_or_else(|| {
                            LoadError::InvalidConfig(format!("missing rec.weight_hh_l{l}"))
                        })?,
                    "rec.weight_hh",
                )?;
                let (b_ih, _) = parse_tensor_flat(
                    state_dict
                        .get(&format!("rec.bias_ih_l{l}"))
                        .ok_or_else(|| {
                            LoadError::InvalidConfig(format!("missing rec.bias_ih_l{l}"))
                        })?,
                    "rec.bias_ih",
                )?;
                let (b_hh, _) = parse_tensor_flat(
                    state_dict
                        .get(&format!("rec.bias_hh_l{l}"))
                        .ok_or_else(|| {
                            LoadError::InvalidConfig(format!("missing rec.bias_hh_l{l}"))
                        })?,
                    "rec.bias_hh",
                )?;
                layers.push(
                    LstmLayer::from_split_weights(
                        layer_in,
                        hidden_size,
                        &w_ih,
                        &w_hh,
                        &b_ih,
                        &b_hh,
                        vec![0.0_f32; hidden_size],
                        vec![0.0_f32; hidden_size],
                    )
                    .map_err(|e| LoadError::InvalidConfig(e.into()))?,
                );
            }
            // Proteus unconditionally uses residual skip!
            let model = LstmModel::new(layers, &lin_w, lin_b, true, metadata)
                .map_err(|e| LoadError::InvalidConfig(e.into()))?;
            Ok(NeuralEffectModel::Lstm(Box::new(model)))
        }
        "GRU" => {
            let mut layers = Vec::with_capacity(num_layers);
            for l in 0..num_layers {
                let layer_in = if l == 0 { input_size } else { hidden_size };
                let (w_ih_pt, _) = parse_tensor_flat(
                    state_dict
                        .get(&format!("rec.weight_ih_l{l}"))
                        .ok_or_else(|| {
                            LoadError::InvalidConfig(format!("missing rec.weight_ih_l{l}"))
                        })?,
                    "rec.weight_ih",
                )?;
                let (w_hh_pt, _) = parse_tensor_flat(
                    state_dict
                        .get(&format!("rec.weight_hh_l{l}"))
                        .ok_or_else(|| {
                            LoadError::InvalidConfig(format!("missing rec.weight_hh_l{l}"))
                        })?,
                    "rec.weight_hh",
                )?;
                let (b_ih_pt, _) = parse_tensor_flat(
                    state_dict
                        .get(&format!("rec.bias_ih_l{l}"))
                        .ok_or_else(|| {
                            LoadError::InvalidConfig(format!("missing rec.bias_ih_l{l}"))
                        })?,
                    "rec.bias_ih",
                )?;
                let (b_hh_pt, _) = parse_tensor_flat(
                    state_dict
                        .get(&format!("rec.bias_hh_l{l}"))
                        .ok_or_else(|| {
                            LoadError::InvalidConfig(format!("missing rec.bias_hh_l{l}"))
                        })?,
                    "rec.bias_hh",
                )?;
                let gates = 3 * hidden_size;
                if w_ih_pt.len() != gates * layer_in
                    || w_hh_pt.len() != gates * hidden_size
                    || b_ih_pt.len() != gates
                    || b_hh_pt.len() != gates
                {
                    return Err(LoadError::InvalidConfig(
                        "Proteus GRU tensor length mismatch".into(),
                    ));
                }
                // PyTorch GRU uses (r, z, n); swap to canonical (z, r, n) and keep b_ih & b_hh separate!
                let w_ih = swap_gru_rzn_to_zrn_matrix(&w_ih_pt, hidden_size, layer_in);
                let w_hh = swap_gru_rzn_to_zrn_matrix(&w_hh_pt, hidden_size, hidden_size);
                let b_ih = swap_gru_rzn_to_zrn_bias(&b_ih_pt, hidden_size);
                let b_hh = swap_gru_rzn_to_zrn_bias(&b_hh_pt, hidden_size);

                layers.push(
                    GruLayer::new(
                        layer_in,
                        hidden_size,
                        &w_ih,
                        &w_hh,
                        b_ih,
                        b_hh,
                        vec![0.0_f32; hidden_size],
                    )
                    .map_err(|e| LoadError::InvalidConfig(e.into()))?,
                );
            }
            // Proteus unconditionally uses residual skip!
            let model = GruModel::new(layers, &lin_w, lin_b, true, metadata)
                .map_err(|e| LoadError::InvalidConfig(e.into()))?;
            Ok(NeuralEffectModel::Gru(Box::new(model)))
        }
        other => Err(LoadError::UnsupportedArchitecture(format!(
            "Proteus unit_type '{other}'"
        ))),
    }
}

// ============================================================================
// MFNN Compact Binary Codec (no_std compatible)
// ============================================================================

struct BinWriter {
    buf: Vec<u8>,
}

impl BinWriter {
    fn new() -> Self {
        Self { buf: Vec::new() }
    }

    fn write_bytes(&mut self, data: &[u8]) {
        self.buf.extend_from_slice(data);
    }

    fn write_u8(&mut self, v: u8) {
        self.buf.push(v);
    }

    fn write_bool(&mut self, v: bool) {
        self.buf.push(u8::from(v));
    }

    fn write_u16(&mut self, v: u16) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }

    fn write_u32(&mut self, v: u32) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }

    fn write_f32(&mut self, v: f32) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }

    fn write_f64(&mut self, v: f64) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }

    fn write_f32_slice(&mut self, slice: &[f32]) {
        self.write_u32(slice.len() as u32);
        self.buf.reserve(slice.len() * 4);
        for &v in slice {
            self.write_f32(v);
        }
    }

    fn write_str(&mut self, s: &str) {
        let bytes = s.as_bytes();
        self.write_u32(bytes.len() as u32);
        self.write_bytes(bytes);
    }

    fn write_opt_str(&mut self, s: Option<&str>) {
        match s {
            Some(v) => {
                self.write_bool(true);
                self.write_str(v);
            }
            None => self.write_bool(false),
        }
    }

    fn write_opt_f64(&mut self, v: Option<f64>) {
        match v {
            Some(x) => {
                self.write_bool(true);
                self.write_f64(x);
            }
            None => self.write_bool(false),
        }
    }

    fn write_metadata(&mut self, m: &ModelMetadata) {
        self.write_opt_str(m.name.as_deref());
        self.write_opt_str(m.gear_type.as_deref());
        self.write_str(&m.architecture);
        self.write_opt_f64(m.sample_rate);
        self.write_opt_f64(m.input_level_dbu);
        self.write_opt_f64(m.output_level_dbu);
        self.write_opt_f64(m.loudness);
        self.write_opt_f64(m.gain);
    }

    fn write_activation(&mut self, act: &Activation) {
        match act {
            Activation::Identity => self.write_u8(0),
            Activation::Tanh => self.write_u8(1),
            Activation::FastTanh => self.write_u8(2),
            Activation::HardTanh => self.write_u8(3),
            Activation::ReLU => self.write_u8(4),
            Activation::LeakyReLU(s) => {
                self.write_u8(5);
                self.write_f32(*s);
            }
            Activation::PReLU(slopes) => {
                self.write_u8(6);
                self.write_f32_slice(slopes);
            }
            Activation::Sigmoid => self.write_u8(7),
            Activation::SiLU => self.write_u8(8),
            Activation::HardSwish => self.write_u8(9),
            Activation::LeakyHardTanh {
                min_val,
                max_val,
                min_slope,
                max_slope,
            } => {
                self.write_u8(10);
                self.write_f32(*min_val);
                self.write_f32(*max_val);
                self.write_f32(*min_slope);
                self.write_f32(*max_slope);
            }
            Activation::Softsign => self.write_u8(11),
            Activation::Siren(omega) => {
                self.write_u8(12);
                self.write_f32(*omega);
            }
        }
    }

    fn write_gating_mode(&mut self, gm: &GatingMode) {
        match gm {
            GatingMode::None => self.write_u8(0),
            GatingMode::Gated {
                input_act,
                gate_act,
            } => {
                self.write_u8(1);
                self.write_activation(input_act);
                self.write_activation(gate_act);
            }
            GatingMode::Blended {
                input_act,
                blend_act,
            } => {
                self.write_u8(2);
                self.write_activation(input_act);
                self.write_activation(blend_act);
            }
        }
    }

    fn write_conv1x1(&mut self, c: &Conv1x1) {
        self.write_u32(c.in_channels() as u32);
        self.write_u32(c.out_channels() as u32);
        self.write_u32(c.groups() as u32);
        let w = c.to_pytorch_weights();
        self.write_f32_slice(&w);
        match c.bias() {
            Some(b) => {
                self.write_bool(true);
                self.write_f32_slice(b);
            }
            None => self.write_bool(false),
        }
    }

    fn write_conv1d(&mut self, c: &CausalConv1d) {
        self.write_u32(c.in_channels() as u32);
        self.write_u32(c.out_channels() as u32);
        self.write_u32(c.kernel_size() as u32);
        self.write_u32(c.dilation() as u32);
        self.write_u32(c.groups() as u32);
        let w = c.to_pytorch_weights();
        self.write_f32_slice(&w);
        match c.bias() {
            Some(b) => {
                self.write_bool(true);
                self.write_f32_slice(b);
            }
            None => self.write_bool(false),
        }
    }

    fn write_opt_film(&mut self, f: Option<&FilmLayer>) {
        match f {
            Some(film) => {
                self.write_bool(true);
                self.write_u32(film.cond_dim() as u32);
                self.write_u32(film.input_dim() as u32);
                self.write_bool(film.shift());
                self.write_u32(film.groups() as u32);
                let w = film.conv().to_pytorch_weights();
                self.write_f32_slice(&w);
                self.write_f32_slice(film.conv().bias().unwrap_or(&[]));
            }
            None => self.write_bool(false),
        }
    }
}

struct BinReader<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> BinReader<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, pos: 0 }
    }

    fn take(&mut self, n: usize) -> Result<&'a [u8], LoadError> {
        let end = self.pos.checked_add(n).ok_or(LoadError::UnexpectedEof)?;
        if end > self.bytes.len() {
            return Err(LoadError::UnexpectedEof);
        }
        let slice = &self.bytes[self.pos..end];
        self.pos = end;
        Ok(slice)
    }

    fn remaining(&self) -> &'a [u8] {
        &self.bytes[self.pos..]
    }

    fn read_u8(&mut self) -> Result<u8, LoadError> {
        Ok(self.take(1)?[0])
    }

    fn read_bool(&mut self) -> Result<bool, LoadError> {
        match self.read_u8()? {
            0 => Ok(false),
            1 => Ok(true),
            v => Err(LoadError::InvalidBinary(format!("invalid bool byte: {v}"))),
        }
    }

    fn read_u16(&mut self) -> Result<u16, LoadError> {
        let b = self.take(2)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }

    fn read_u32(&mut self) -> Result<u32, LoadError> {
        let b = self.take(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn read_f32(&mut self) -> Result<f32, LoadError> {
        let b = self.take(4)?;
        let f = f32::from_le_bytes([b[0], b[1], b[2], b[3]]);
        if !f.is_finite() {
            return Err(LoadError::InvalidBinary("non-finite f32 in MFNN".into()));
        }
        Ok(f)
    }

    fn read_f64(&mut self) -> Result<f64, LoadError> {
        let b = self.take(8)?;
        let f = f64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]);
        if !f.is_finite() {
            return Err(LoadError::InvalidBinary("non-finite f64 in MFNN".into()));
        }
        Ok(f)
    }

    fn read_f32_vec(&mut self) -> Result<Vec<f32>, LoadError> {
        let len = self.read_u32()? as usize;
        let byte_len = len.checked_mul(4).ok_or(LoadError::UnexpectedEof)?;
        let raw = self.take(byte_len)?;
        let mut out = Vec::with_capacity(len);
        let (chunks, _) = raw.as_chunks::<4>();
        for &chunk in chunks {
            let f = f32::from_le_bytes(chunk);
            if !f.is_finite() {
                return Err(LoadError::InvalidBinary("non-finite f32 in MFNN".into()));
            }
            out.push(f);
        }
        Ok(out)
    }

    fn read_str(&mut self) -> Result<String, LoadError> {
        let len = self.read_u32()? as usize;
        let raw = self.take(len)?;
        let s = core::str::from_utf8(raw)
            .map_err(|_| LoadError::InvalidBinary("invalid UTF-8 string in MFNN".into()))?;
        Ok(String::from(s))
    }

    fn read_opt_str(&mut self) -> Result<Option<String>, LoadError> {
        if self.read_bool()? {
            Ok(Some(self.read_str()?))
        } else {
            Ok(None)
        }
    }

    fn read_opt_f64(&mut self) -> Result<Option<f64>, LoadError> {
        if self.read_bool()? {
            Ok(Some(self.read_f64()?))
        } else {
            Ok(None)
        }
    }

    fn read_metadata(&mut self) -> Result<ModelMetadata, LoadError> {
        Ok(ModelMetadata {
            name: self.read_opt_str()?,
            gear_type: self.read_opt_str()?,
            architecture: self.read_str()?,
            sample_rate: self.read_opt_f64()?,
            input_level_dbu: self.read_opt_f64()?,
            output_level_dbu: self.read_opt_f64()?,
            loudness: self.read_opt_f64()?,
            gain: self.read_opt_f64()?,
        })
    }

    fn read_activation(&mut self) -> Result<Activation, LoadError> {
        match self.read_u8()? {
            0 => Ok(Activation::Identity),
            1 => Ok(Activation::Tanh),
            2 => Ok(Activation::FastTanh),
            3 => Ok(Activation::HardTanh),
            4 => Ok(Activation::ReLU),
            5 => Ok(Activation::LeakyReLU(self.read_f32()?)),
            6 => Ok(Activation::PReLU(self.read_f32_vec()?)),
            7 => Ok(Activation::Sigmoid),
            8 => Ok(Activation::SiLU),
            9 => Ok(Activation::HardSwish),
            10 => Ok(Activation::LeakyHardTanh {
                min_val: self.read_f32()?,
                max_val: self.read_f32()?,
                min_slope: self.read_f32()?,
                max_slope: self.read_f32()?,
            }),
            11 => Ok(Activation::Softsign),
            12 => Ok(Activation::Siren(self.read_f32()?)),
            t => Err(LoadError::InvalidBinary(format!(
                "unknown activation tag {t}"
            ))),
        }
    }

    fn read_gating_mode(&mut self) -> Result<GatingMode, LoadError> {
        match self.read_u8()? {
            0 => Ok(GatingMode::None),
            1 => Ok(GatingMode::Gated {
                input_act: self.read_activation()?,
                gate_act: self.read_activation()?,
            }),
            2 => Ok(GatingMode::Blended {
                input_act: self.read_activation()?,
                blend_act: self.read_activation()?,
            }),
            t => Err(LoadError::InvalidBinary(format!(
                "unknown gating mode tag {t}"
            ))),
        }
    }

    fn read_conv1x1(&mut self) -> Result<Conv1x1, LoadError> {
        let in_c = self.read_u32()? as usize;
        let out_c = self.read_u32()? as usize;
        let groups = self.read_u32()? as usize;
        let w = self.read_f32_vec()?;
        let bias = if self.read_bool()? {
            Some(self.read_f32_vec()?)
        } else {
            None
        };
        Conv1x1::from_pytorch_weights(in_c, out_c, groups, &w, bias)
            .map_err(|e| LoadError::InvalidBinary(e.into()))
    }

    fn read_conv1d(&mut self) -> Result<CausalConv1d, LoadError> {
        let in_c = self.read_u32()? as usize;
        let out_c = self.read_u32()? as usize;
        let k = self.read_u32()? as usize;
        let d = self.read_u32()? as usize;
        let groups = self.read_u32()? as usize;
        let w = self.read_f32_vec()?;
        let bias = if self.read_bool()? {
            Some(self.read_f32_vec()?)
        } else {
            None
        };
        CausalConv1d::from_pytorch_weights(in_c, out_c, k, d, groups, &w, bias, DEFAULT_MAX_BLOCK)
            .map_err(|e| LoadError::InvalidBinary(e.into()))
    }

    fn read_opt_film(&mut self) -> Result<Option<FilmLayer>, LoadError> {
        if !self.read_bool()? {
            return Ok(None);
        }
        let cond_dim = self.read_u32()? as usize;
        let input_dim = self.read_u32()? as usize;
        let shift = self.read_bool()?;
        let groups = self.read_u32()? as usize;
        let w = self.read_f32_vec()?;
        let b = self.read_f32_vec()?;
        let film = FilmLayer::new(cond_dim, input_dim, shift, groups, &w, b, DEFAULT_MAX_BLOCK)
            .map_err(|e| LoadError::InvalidBinary(e.into()))?;
        Ok(Some(film))
    }
}

/// Encode a generic typed `MFNN` blob (e.g. `MfnnKind::Ddsp` or `MfnnKind::MicroTcn`).
pub fn encode_mfnn_blob(kind: MfnnKind, metadata: &ModelMetadata, payload: &[u8]) -> Vec<u8> {
    let mut w = BinWriter::new();
    w.write_bytes(&MFNN_MAGIC);
    w.write_u8(kind as u8);
    w.write_u8(0); // flags
    w.write_u16(0); // reserved
    w.write_metadata(metadata);
    w.write_u32(payload.len() as u32);
    w.write_bytes(payload);
    w.buf
}

/// Decode a generic typed `MFNN` blob header and borrow its raw payload slice.
pub fn decode_mfnn_blob(bytes: &[u8]) -> Result<MfnnBlob<'_>, LoadError> {
    let mut r = BinReader::new(bytes);
    let magic = r.take(8)?;
    if magic != MFNN_MAGIC {
        return Err(LoadError::InvalidBinary(
            "MFNN magic header mismatch".into(),
        ));
    }
    let kind = MfnnKind::from_u8(r.read_u8()?)?;
    let _flags = r.read_u8()?;
    let _reserved = r.read_u16()?;
    let metadata = r.read_metadata()?;
    let payload_len = r.read_u32()? as usize;
    let payload = r.take(payload_len)?;
    if !r.remaining().is_empty() {
        return Err(LoadError::InvalidBinary(
            "trailing bytes after MFNN blob payload".into(),
        ));
    }
    Ok(MfnnBlob {
        kind,
        metadata,
        payload,
    })
}

/// Encode any [`NeuralEffectModel`] into the compact little-endian `MFNN` v1 binary format.
pub fn encode_mfnn(model: &NeuralEffectModel) -> Vec<u8> {
    let mut w = BinWriter::new();
    w.write_bytes(&MFNN_MAGIC);
    let kind = match model {
        NeuralEffectModel::Mlp(_) => MfnnKind::Mlp,
        NeuralEffectModel::Gru(_) => MfnnKind::Gru,
        NeuralEffectModel::Lstm(_) => MfnnKind::Lstm,
        NeuralEffectModel::WaveNet(_) => MfnnKind::WaveNet,
        NeuralEffectModel::Linear(_) => MfnnKind::Linear,
    };
    w.write_u8(kind as u8);
    w.write_u8(0); // flags
    w.write_u16(0); // reserved
    w.write_metadata(model.metadata());

    match model {
        NeuralEffectModel::Mlp(m) => {
            w.write_bool(m.residual_skip());
            w.write_u32(m.layers().len() as u32);
            for layer in m.layers() {
                w.write_u32(layer.in_dim() as u32);
                w.write_u32(layer.out_dim() as u32);
                w.write_activation(&layer.activation);
                let weights = layer.weight.to_row_major();
                w.write_f32_slice(&weights);
                match &layer.bias {
                    Some(b) => {
                        w.write_bool(true);
                        w.write_f32_slice(b);
                    }
                    None => w.write_bool(false),
                }
            }
        }
        NeuralEffectModel::Gru(m) => {
            w.write_bool(m.residual_skip());
            w.write_u32(m.layers().len() as u32);
            for layer in m.layers() {
                w.write_u32(layer.in_dim() as u32);
                w.write_u32(layer.hidden_size() as u32);
                w.write_f32_slice(&layer.w_ih().to_row_major());
                w.write_f32_slice(&layer.w_hh().to_row_major());
                w.write_f32_slice(layer.b_ih());
                w.write_f32_slice(layer.b_hh());
                w.write_f32_slice(layer.h_init());
            }
            w.write_f32_slice(&m.head_weight().to_row_major());
            w.write_f32_slice(m.head_bias());
        }
        NeuralEffectModel::Lstm(m) => {
            w.write_bool(m.residual_skip());
            w.write_u32(m.layers().len() as u32);
            for layer in m.layers() {
                w.write_u32(layer.in_dim() as u32);
                w.write_u32(layer.hidden_size() as u32);
                w.write_f32_slice(&layer.w_comb().to_row_major());
                w.write_f32_slice(layer.bias());
                w.write_f32_slice(layer.h_init());
                w.write_f32_slice(layer.c_init());
            }
            w.write_f32_slice(&m.head_weight().to_row_major());
            w.write_f32_slice(m.head_bias());
        }
        NeuralEffectModel::WaveNet(m) => {
            w.write_f32(m.head_scale());
            match m.condition_dsp() {
                Some(cdsp) => {
                    w.write_bool(true);
                    let sub_bytes = encode_mfnn(cdsp);
                    w.write_u32(sub_bytes.len() as u32);
                    w.write_bytes(&sub_bytes);
                }
                None => w.write_bool(false),
            }
            w.write_u32(m.layer_arrays().len() as u32);
            for arr in m.layer_arrays() {
                w.write_u32(arr.input_size() as u32);
                w.write_u32(arr.condition_size() as u32);
                w.write_u32(arr.head_size() as u32);
                w.write_u32(arr.channels() as u32);
                w.write_u32(arr.bottleneck() as u32);
                w.write_bool(arr.head_bias());
                w.write_conv1x1(arr.rechannel());
                w.write_u32(arr.layers().len() as u32);
                for layer in arr.layers() {
                    w.write_activation(&layer.activation);
                    w.write_gating_mode(&layer.gating_mode);
                    w.write_conv1d(&layer.conv);
                    w.write_conv1x1(&layer.input_mixin);
                    match &layer.layer1x1 {
                        Some(l1) => {
                            w.write_bool(true);
                            w.write_conv1x1(l1);
                        }
                        None => w.write_bool(false),
                    }
                    match &layer.head1x1 {
                        Some(h1) => {
                            w.write_bool(true);
                            w.write_conv1x1(h1);
                        }
                        None => w.write_bool(false),
                    }
                    w.write_opt_film(layer.films.conv_pre.as_ref());
                    w.write_opt_film(layer.films.conv_post.as_ref());
                    w.write_opt_film(layer.films.input_mixin_pre.as_ref());
                    w.write_opt_film(layer.films.input_mixin_post.as_ref());
                    w.write_opt_film(layer.films.activation_pre.as_ref());
                    w.write_opt_film(layer.films.activation_post.as_ref());
                    w.write_opt_film(layer.films.layer1x1_post.as_ref());
                    w.write_opt_film(layer.films.head1x1_post.as_ref());
                }
                w.write_conv1x1(arr.head_rechannel());
            }
            match m.head() {
                Some(head) => {
                    w.write_bool(true);
                    w.write_u32(head.layers().len() as u32);
                    for (act, conv) in head.layers() {
                        w.write_activation(act);
                        w.write_conv1d(conv);
                    }
                }
                None => w.write_bool(false),
            }
        }
        NeuralEffectModel::Linear(m) => {
            w.write_u32(m.in_channels() as u32);
            w.write_u32(m.out_channels() as u32);
            w.write_u32(m.receptive_field() as u32);
            let weights = m.conv().to_pytorch_weights();
            w.write_f32_slice(&weights);
            match m.conv().bias() {
                Some(b) => {
                    w.write_bool(true);
                    w.write_f32_slice(b);
                }
                None => w.write_bool(false),
            }
        }
    }

    w.buf
}

/// Decode an `MFNN` v1 binary payload into a [`NeuralEffectModel`] (`no_std`-compatible).
pub fn decode_mfnn(bytes: &[u8]) -> Result<NeuralEffectModel, LoadError> {
    let mut r = BinReader::new(bytes);
    let magic = r.take(8)?;
    if magic != MFNN_MAGIC {
        return Err(LoadError::InvalidBinary(
            "MFNN magic header mismatch".into(),
        ));
    }
    let kind = MfnnKind::from_u8(r.read_u8()?)?;
    let _flags = r.read_u8()?;
    let _reserved = r.read_u16()?;
    let metadata = r.read_metadata()?;

    let model = match kind {
        MfnnKind::Mlp => {
            let residual_skip = r.read_bool()?;
            let n_layers = r.read_u32()? as usize;
            let mut layers = Vec::with_capacity(n_layers);
            for _ in 0..n_layers {
                let in_d = r.read_u32()? as usize;
                let out_d = r.read_u32()? as usize;
                let act = r.read_activation()?;
                let weights = r.read_f32_vec()?;
                let bias = if r.read_bool()? {
                    Some(r.read_f32_vec()?)
                } else {
                    None
                };
                layers.push(
                    DenseLayer::new(in_d, out_d, &weights, bias, act)
                        .map_err(|e| LoadError::InvalidBinary(e.into()))?,
                );
            }
            NeuralEffectModel::Mlp(Box::new(
                MlpModel::new(layers, residual_skip, DEFAULT_MAX_BLOCK, metadata)
                    .map_err(|e| LoadError::InvalidBinary(e.into()))?,
            ))
        }
        MfnnKind::Gru => {
            let residual_skip = r.read_bool()?;
            let n_layers = r.read_u32()? as usize;
            let mut layers = Vec::with_capacity(n_layers);
            for _ in 0..n_layers {
                let in_d = r.read_u32()? as usize;
                let hidden = r.read_u32()? as usize;
                let w_ih = r.read_f32_vec()?;
                let w_hh = r.read_f32_vec()?;
                let b_ih = r.read_f32_vec()?;
                let b_hh = r.read_f32_vec()?;
                let h_init = r.read_f32_vec()?;
                layers.push(
                    GruLayer::new(in_d, hidden, &w_ih, &w_hh, b_ih, b_hh, h_init)
                        .map_err(|e| LoadError::InvalidBinary(e.into()))?,
                );
            }
            let head_w = r.read_f32_vec()?;
            let head_b = r.read_f32_vec()?;
            NeuralEffectModel::Gru(Box::new(
                GruModel::new(layers, &head_w, head_b, residual_skip, metadata)
                    .map_err(|e| LoadError::InvalidBinary(e.into()))?,
            ))
        }
        MfnnKind::Lstm => {
            let residual_skip = r.read_bool()?;
            let n_layers = r.read_u32()? as usize;
            let mut layers = Vec::with_capacity(n_layers);
            for _ in 0..n_layers {
                let in_d = r.read_u32()? as usize;
                let hidden = r.read_u32()? as usize;
                let w_comb = r.read_f32_vec()?;
                let bias = r.read_f32_vec()?;
                let h_init = r.read_f32_vec()?;
                let c_init = r.read_f32_vec()?;
                layers.push(
                    LstmLayer::new(in_d, hidden, &w_comb, bias, h_init, c_init)
                        .map_err(|e| LoadError::InvalidBinary(e.into()))?,
                );
            }
            let head_w = r.read_f32_vec()?;
            let head_b = r.read_f32_vec()?;
            NeuralEffectModel::Lstm(Box::new(
                LstmModel::new(layers, &head_w, head_b, residual_skip, metadata)
                    .map_err(|e| LoadError::InvalidBinary(e.into()))?,
            ))
        }
        MfnnKind::WaveNet => {
            let head_scale = r.read_f32()?;
            let condition_dsp = if r.read_bool()? {
                let sub_len = r.read_u32()? as usize;
                let sub_bytes = r.take(sub_len)?;
                Some(Box::new(decode_mfnn(sub_bytes)?))
            } else {
                None
            };
            let n_arrays = r.read_u32()? as usize;
            let mut layer_arrays = Vec::with_capacity(n_arrays);
            for _ in 0..n_arrays {
                let input_size = r.read_u32()? as usize;
                let condition_size = r.read_u32()? as usize;
                let head_size = r.read_u32()? as usize;
                let channels = r.read_u32()? as usize;
                let bottleneck = r.read_u32()? as usize;
                let head_bias = r.read_bool()?;
                let rechannel = r.read_conv1x1()?;
                let n_layers = r.read_u32()? as usize;
                let mut layers = Vec::with_capacity(n_layers);
                for _ in 0..n_layers {
                    let activation = r.read_activation()?;
                    let gating_mode = r.read_gating_mode()?;
                    let conv = r.read_conv1d()?;
                    let input_mixin = r.read_conv1x1()?;
                    let layer1x1 = if r.read_bool()? {
                        Some(r.read_conv1x1()?)
                    } else {
                        None
                    };
                    let head1x1 = if r.read_bool()? {
                        Some(r.read_conv1x1()?)
                    } else {
                        None
                    };
                    let films = WaveNetLayerFilms {
                        conv_pre: r.read_opt_film()?,
                        conv_post: r.read_opt_film()?,
                        input_mixin_pre: r.read_opt_film()?,
                        input_mixin_post: r.read_opt_film()?,
                        activation_pre: r.read_opt_film()?,
                        activation_post: r.read_opt_film()?,
                        layer1x1_post: r.read_opt_film()?,
                        head1x1_post: r.read_opt_film()?,
                    };
                    layers.push(WaveNetLayer {
                        channels,
                        bottleneck,
                        condition_size,
                        conv,
                        input_mixin,
                        layer1x1,
                        head1x1,
                        activation,
                        gating_mode,
                        films,
                    });
                }
                let head_rechannel = r.read_conv1x1()?;
                layer_arrays.push(
                    WaveNetLayerArray::new(
                        input_size,
                        condition_size,
                        head_size,
                        channels,
                        bottleneck,
                        head_bias,
                        rechannel,
                        layers,
                        head_rechannel,
                        DEFAULT_MAX_BLOCK,
                    )
                    .map_err(|e| LoadError::InvalidBinary(e.into()))?,
                );
            }
            let post_head = if r.read_bool()? {
                let n = r.read_u32()? as usize;
                let mut head_layers = Vec::with_capacity(n);
                for _ in 0..n {
                    let act = r.read_activation()?;
                    let conv = r.read_conv1d()?;
                    head_layers.push((act, conv));
                }
                Some(
                    WaveNetPostHead::new(head_layers, DEFAULT_MAX_BLOCK)
                        .map_err(|e| LoadError::InvalidBinary(e.into()))?,
                )
            } else {
                None
            };
            NeuralEffectModel::WaveNet(Box::new(
                WaveNetModel::new(
                    layer_arrays,
                    post_head,
                    head_scale,
                    condition_dsp,
                    DEFAULT_MAX_BLOCK,
                    metadata,
                )
                .map_err(|e| LoadError::InvalidBinary(e.into()))?,
            ))
        }
        MfnnKind::Linear => {
            let in_c = r.read_u32()? as usize;
            let out_c = r.read_u32()? as usize;
            let rf = r.read_u32()? as usize;
            let weights = r.read_f32_vec()?;
            let bias = if r.read_bool()? {
                Some(r.read_f32_vec()?)
            } else {
                None
            };
            NeuralEffectModel::Linear(Box::new(
                LinearFirModel::new(in_c, out_c, rf, &weights, bias, DEFAULT_MAX_BLOCK, metadata)
                    .map_err(|e| LoadError::InvalidBinary(e.into()))?,
            ))
        }
        MfnnKind::Ddsp | MfnnKind::MicroTcn => {
            return Err(LoadError::UnsupportedArchitecture(format!(
                "MFNN kind {kind:?} is a raw typed blob; use decode_mfnn_blob()"
            )));
        }
    };

    if !r.remaining().is_empty() {
        return Err(LoadError::InvalidBinary(
            "trailing bytes after MFNN model payload".into(),
        ));
    }

    Ok(model)
}
