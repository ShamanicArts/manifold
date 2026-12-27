//! `StateSnapshot` (`.mfstate.json` / `.mfstate`) parsing, canonical
//! serialization, bundling, and three-tier asset resolution.

use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde_json::{Map, Value, json};

use super::{
    AssetResolver, DeviceStateError, DeviceStateErrorCode, MemoryAssetResolver, MissingAssetReport,
    OpenPolicy, ResolutionReport, ResolvedAsset, decode_mfr1, decode_store_zip, encode_store_zip,
    is_sha256_hex, json_as_u32, json_as_u64, sha256_hex, to_canonical_json_string,
};

/// Structured resource target addressing a graph/node slot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ResourceTarget {
    NodeKey { node_key: String, slot: u32 },
    NodeId { node_id: u32, slot: u32 },
    Graph { slot: u32 },
    ControlGroup { control_group: String, slot: u32 },
}

/// Content-addressed reference to a canonical `MFR1` asset.
#[derive(Clone, Debug, PartialEq)]
pub struct AssetRef {
    pub scheme: String,
    pub digest: String,
    pub kind: u32,
    pub byte_length: u64,
    pub hint: Option<String>,
    pub unknown_fields: BTreeMap<String, Value>,
}

/// Inline JSON-transported `MFR1` asset pool entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InlineAsset {
    pub format: String,
    pub bytes: Vec<u8>,
}

/// Modulation route persisted by a state snapshot.
#[derive(Clone, Debug, PartialEq)]
pub struct ModRoute {
    pub id: String,
    pub source: String,
    pub target: String,
    pub amount: f64,
    pub bipolar: bool,
    pub unknown_fields: BTreeMap<String, Value>,
}

/// Structured binding from a resource target to an asset reference.
#[derive(Clone, Debug, PartialEq)]
pub struct ResourceBinding {
    pub target: ResourceTarget,
    pub target_unknown_fields: BTreeMap<String, Value>,
    pub asset: AssetRef,
    pub unknown_fields: BTreeMap<String, Value>,
}

/// Mutable runtime state snapshot for a `DeviceContainer`.
#[derive(Clone, Debug, PartialEq)]
pub struct StateSnapshot {
    pub format: String,
    pub schema_version: u32,
    pub device_id: String,
    pub device_version: Option<String>,
    pub name: Option<String>,
    pub parameters: BTreeMap<String, f64>,
    pub switches: BTreeMap<String, Value>,
    pub mod_routes: Vec<ModRoute>,
    pub resources: Vec<ResourceBinding>,
    pub retained_assets: Vec<AssetRef>,
    pub inline_assets: BTreeMap<String, InlineAsset>,
    pub extensions: Value,
    pub unknown_fields: BTreeMap<String, Value>,
    pub warnings: Vec<String>,
}

fn as_object<'a>(
    value: &'a Value,
    context: &str,
) -> Result<&'a Map<String, Value>, DeviceStateError> {
    value
        .as_object()
        .ok_or_else(|| DeviceStateError::invalid(format!("{context} must be a JSON object")))
}

fn required_str<'a>(
    object: &'a Map<String, Value>,
    key: &str,
    context: &str,
) -> Result<&'a str, DeviceStateError> {
    object
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| DeviceStateError::invalid(format!("{context} missing string `{key}`")))
}

fn optional_string(
    object: &Map<String, Value>,
    key: &str,
    context: &str,
) -> Result<Option<String>, DeviceStateError> {
    match object.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(value)) => Ok(Some(value.clone())),
        Some(_) => Err(DeviceStateError::invalid(format!(
            "{context} `{key}` must be a string"
        ))),
    }
}

fn collect_unknown(object: &Map<String, Value>, known: &[&str]) -> BTreeMap<String, Value> {
    let mut out = BTreeMap::new();
    for (key, value) in object {
        if !known.contains(&key.as_str()) {
            out.insert(key.clone(), value.clone());
        }
    }
    out
}

fn parse_target(
    value: &Value,
) -> Result<(ResourceTarget, BTreeMap<String, Value>), DeviceStateError> {
    let object = as_object(value, "resource target")?;
    let slot = object
        .get("slot")
        .and_then(json_as_u32)
        .ok_or_else(|| DeviceStateError::invalid("resource target missing u32 `slot`"))?;

    let mut chosen = None;
    if let Some(node_key) = object.get("nodeKey") {
        let node_key = node_key
            .as_str()
            .filter(|key| !key.trim().is_empty())
            .ok_or_else(|| {
                DeviceStateError::invalid("resource target `nodeKey` must be a non-empty string")
            })?;
        chosen = Some(ResourceTarget::NodeKey {
            node_key: node_key.to_owned(),
            slot,
        });
    }
    if let Some(node_id) = object.get("nodeId") {
        let node_id = json_as_u32(node_id)
            .ok_or_else(|| DeviceStateError::invalid("resource target `nodeId` must be a u32"))?;
        if chosen.is_some() {
            return Err(DeviceStateError::invalid(
                "resource target has multiple selectors",
            ));
        }
        chosen = Some(ResourceTarget::NodeId { node_id, slot });
    }
    if let Some(scope) = object.get("scope") {
        let scope = scope
            .as_str()
            .ok_or_else(|| DeviceStateError::invalid("resource target `scope` must be a string"))?;
        if scope != "graph" {
            return Err(DeviceStateError::invalid(format!(
                "unsupported resource target scope {scope:?}"
            )));
        }
        if chosen.is_some() {
            return Err(DeviceStateError::invalid(
                "resource target has multiple selectors",
            ));
        }
        chosen = Some(ResourceTarget::Graph { slot });
    }
    if let Some(group) = object.get("controlGroup") {
        let group = group
            .as_str()
            .filter(|group| !group.trim().is_empty())
            .ok_or_else(|| {
                DeviceStateError::invalid(
                    "resource target `controlGroup` must be a non-empty string",
                )
            })?;
        if chosen.is_some() {
            return Err(DeviceStateError::invalid(
                "resource target has multiple selectors",
            ));
        }
        chosen = Some(ResourceTarget::ControlGroup {
            control_group: group.to_owned(),
            slot,
        });
    }
    let target =
        chosen.ok_or_else(|| DeviceStateError::invalid("resource target missing selector"))?;
    let unknown = collect_unknown(
        object,
        &["slot", "nodeKey", "nodeId", "scope", "controlGroup"],
    );
    Ok((target, unknown))
}

fn target_to_json(target: &ResourceTarget, unknown: &BTreeMap<String, Value>) -> Value {
    let mut object = Map::new();
    match target {
        ResourceTarget::NodeKey { node_key, slot } => {
            object.insert("nodeKey".to_owned(), Value::String(node_key.clone()));
            object.insert("slot".to_owned(), json!(slot));
        }
        ResourceTarget::NodeId { node_id, slot } => {
            object.insert("nodeId".to_owned(), json!(node_id));
            object.insert("slot".to_owned(), json!(slot));
        }
        ResourceTarget::Graph { slot } => {
            object.insert("scope".to_owned(), Value::String("graph".to_owned()));
            object.insert("slot".to_owned(), json!(slot));
        }
        ResourceTarget::ControlGroup {
            control_group,
            slot,
        } => {
            object.insert(
                "controlGroup".to_owned(),
                Value::String(control_group.clone()),
            );
            object.insert("slot".to_owned(), json!(slot));
        }
    }
    for (key, value) in unknown {
        object.entry(key.clone()).or_insert_with(|| value.clone());
    }
    Value::Object(object)
}

fn parse_asset_ref(value: &Value) -> Result<AssetRef, DeviceStateError> {
    let object = as_object(value, "asset reference")?;
    let scheme = required_str(object, "scheme", "asset reference")?.to_owned();
    if scheme != "sha256" {
        return Err(DeviceStateError::invalid(format!(
            "unsupported asset scheme {scheme:?}"
        )));
    }
    let digest = required_str(object, "digest", "asset reference")?.to_owned();
    if !is_sha256_hex(&digest) {
        return Err(DeviceStateError::invalid(
            "asset reference `digest` must be 64 lowercase hex characters",
        ));
    }
    let kind = object
        .get("kind")
        .and_then(json_as_u32)
        .ok_or_else(|| DeviceStateError::invalid("asset reference missing u32 `kind`"))?;
    let byte_length = object
        .get("byteLength")
        .and_then(json_as_u64)
        .ok_or_else(|| DeviceStateError::invalid("asset reference missing u64 `byteLength`"))?;
    let hint = optional_string(object, "hint", "asset reference")?;
    let unknown_fields =
        collect_unknown(object, &["scheme", "digest", "kind", "byteLength", "hint"]);
    Ok(AssetRef {
        scheme,
        digest,
        kind,
        byte_length,
        hint,
        unknown_fields,
    })
}

fn asset_ref_to_json(asset: &AssetRef) -> Value {
    let mut object = Map::new();
    object.insert("scheme".to_owned(), Value::String(asset.scheme.clone()));
    object.insert("digest".to_owned(), Value::String(asset.digest.clone()));
    object.insert("kind".to_owned(), json!(asset.kind));
    object.insert("byteLength".to_owned(), json!(asset.byte_length));
    if let Some(hint) = &asset.hint {
        object.insert("hint".to_owned(), Value::String(hint.clone()));
    }
    for (key, value) in &asset.unknown_fields {
        object.entry(key.clone()).or_insert_with(|| value.clone());
    }
    Value::Object(object)
}

fn parse_mod_route(value: &Value) -> Result<ModRoute, DeviceStateError> {
    let object = as_object(value, "modRoute")?;
    let amount = object
        .get("amount")
        .and_then(Value::as_f64)
        .ok_or_else(|| DeviceStateError::invalid("modRoute missing numeric `amount`"))?;
    if !amount.is_finite() {
        return Err(DeviceStateError::new(
            DeviceStateErrorCode::NonFiniteData,
            "modRoute amount is not finite",
        ));
    }
    let bipolar = match object.get("bipolar") {
        None | Some(Value::Null) => false,
        Some(Value::Bool(flag)) => *flag,
        Some(_) => {
            return Err(DeviceStateError::invalid(
                "modRoute `bipolar` must be a boolean",
            ));
        }
    };
    let unknown_fields = collect_unknown(object, &["id", "source", "target", "amount", "bipolar"]);
    Ok(ModRoute {
        id: required_str(object, "id", "modRoute")?.to_owned(),
        source: required_str(object, "source", "modRoute")?.to_owned(),
        target: required_str(object, "target", "modRoute")?.to_owned(),
        amount: if amount == 0.0 { 0.0 } else { amount },
        bipolar,
        unknown_fields,
    })
}

fn validate_candidate_bytes(bytes: &[u8], asset: &AssetRef) -> bool {
    if bytes.len() as u64 != asset.byte_length {
        return false;
    }
    if sha256_hex(bytes) != asset.digest {
        return false;
    }
    match decode_mfr1(bytes) {
        Ok(frame) => frame.kind == asset.kind,
        Err(_) => false,
    }
}

impl StateSnapshot {
    /// Parse and validate a JSON state snapshot (`.mfstate.json`) in lenient
    /// unknown-key mode (records diagnostics in `self.warnings` and preserves
    /// unknown keys losslessly on round-trip).
    pub fn from_json_str(raw: &str) -> Result<Self, DeviceStateError> {
        Self::from_json_str_with_options(raw, false)
    }

    /// Parse and validate a JSON state snapshot with explicit strictness for
    /// unknown top-level keys outside `extensions` (§3.2.3).
    pub fn from_json_str_with_options(
        raw: &str,
        strict_unknown_keys: bool,
    ) -> Result<Self, DeviceStateError> {
        let value: Value = serde_json::from_str(raw).map_err(|error| {
            let msg = error.to_string();
            if msg.contains("number out of range") {
                DeviceStateError::new(
                    DeviceStateErrorCode::NonFiniteData,
                    format!("state JSON contains out-of-range non-finite number: {msg}"),
                )
            } else {
                DeviceStateError::invalid(format!("invalid state JSON: {msg}"))
            }
        })?;
        let object = as_object(&value, "state snapshot")?;

        let format = required_str(object, "format", "state snapshot")?.to_owned();
        if format != "manifold.state" {
            return Err(DeviceStateError::invalid(format!(
                "state format must be `manifold.state`, got {format:?}"
            )));
        }
        let schema_version = object
            .get("schemaVersion")
            .and_then(json_as_u32)
            .ok_or_else(|| DeviceStateError::invalid("state snapshot missing `schemaVersion`"))?;
        if schema_version != 1 {
            return Err(DeviceStateError::invalid(format!(
                "unsupported state snapshot schemaVersion {schema_version}"
            )));
        }
        let device_id = required_str(object, "deviceId", "state snapshot")?.to_owned();
        if device_id.trim().is_empty() {
            return Err(DeviceStateError::invalid("state `deviceId` is empty"));
        }
        let device_version = optional_string(object, "deviceVersion", "state snapshot")?;
        let name = optional_string(object, "name", "state snapshot")?;

        let mut parameters = BTreeMap::new();
        if let Some(parameters_value) = object.get("parameters")
            && !parameters_value.is_null()
        {
            let parameters_obj = as_object(parameters_value, "state `parameters`")?;
            for (key, value) in parameters_obj {
                let number = value.as_f64().ok_or_else(|| {
                    DeviceStateError::invalid(format!("parameter {key:?} must be a number"))
                })?;
                if !number.is_finite() {
                    return Err(DeviceStateError::new(
                        DeviceStateErrorCode::NonFiniteData,
                        format!("parameter {key:?} is not finite"),
                    ));
                }
                parameters.insert(key.clone(), if number == 0.0 { 0.0 } else { number });
            }
        }

        let mut switches = BTreeMap::new();
        if let Some(switches_value) = object.get("switches")
            && !switches_value.is_null()
        {
            let switches_obj = as_object(switches_value, "state `switches`")?;
            for (key, value) in switches_obj {
                switches.insert(key.clone(), value.clone());
            }
        }

        let mut mod_routes = Vec::new();
        if let Some(routes_value) = object.get("modRoutes")
            && !routes_value.is_null()
        {
            let routes = routes_value
                .as_array()
                .ok_or_else(|| DeviceStateError::invalid("state `modRoutes` must be an array"))?;
            for route in routes {
                mod_routes.push(parse_mod_route(route)?);
            }
        }

        let mut resources = Vec::new();
        if let Some(resources_value) = object.get("resources")
            && !resources_value.is_null()
        {
            let items = resources_value
                .as_array()
                .ok_or_else(|| DeviceStateError::invalid("state `resources` must be an array"))?;
            for item in items {
                let binding = as_object(item, "resource binding")?;
                let target_value = binding.get("target").ok_or_else(|| {
                    DeviceStateError::invalid("resource binding missing `target`")
                })?;
                let asset_value = binding
                    .get("asset")
                    .ok_or_else(|| DeviceStateError::invalid("resource binding missing `asset`"))?;
                let (target, target_unknown_fields) = parse_target(target_value)?;
                let asset = parse_asset_ref(asset_value)?;
                let unknown_fields = collect_unknown(binding, &["target", "asset"]);
                resources.push(ResourceBinding {
                    target,
                    target_unknown_fields,
                    asset,
                    unknown_fields,
                });
            }
        }

        let mut retained_assets = Vec::new();
        if let Some(retained_value) = object.get("retainedAssets")
            && !retained_value.is_null()
        {
            let items = retained_value.as_array().ok_or_else(|| {
                DeviceStateError::invalid("state `retainedAssets` must be an array")
            })?;
            for item in items {
                retained_assets.push(parse_asset_ref(item)?);
            }
        }

        let mut inline_assets = BTreeMap::new();
        if let Some(inline_value) = object.get("inlineAssets")
            && !inline_value.is_null()
        {
            let inline_obj = as_object(inline_value, "state `inlineAssets`")?;
            for (key, item) in inline_obj {
                if !is_sha256_hex(key) {
                    return Err(DeviceStateError::invalid(
                        "inline asset key must be 64 lowercase hex characters",
                    ));
                }
                let item_obj = as_object(item, "inline asset")?;
                let inline_format = required_str(item_obj, "format", "inline asset")?.to_owned();
                if inline_format != "mfr1-base64" {
                    return Err(DeviceStateError::invalid(format!(
                        "unsupported inline asset format {inline_format:?}"
                    )));
                }
                let payload = required_str(item_obj, "bytes", "inline asset")?;
                let bytes = STANDARD.decode(payload).map_err(|error| {
                    DeviceStateError::invalid(format!("invalid inline asset base64: {error}"))
                })?;
                let actual = sha256_hex(&bytes);
                if actual != *key {
                    return Err(DeviceStateError::new(
                        DeviceStateErrorCode::DigestMismatch,
                        format!("inline asset digest {actual} does not match key {key}"),
                    ));
                }
                decode_mfr1(&bytes)?;
                inline_assets.insert(
                    key.clone(),
                    InlineAsset {
                        format: inline_format,
                        bytes,
                    },
                );
            }
        }

        let extensions = match object.get("extensions") {
            None | Some(Value::Null) => Value::Object(Map::new()),
            Some(value) if value.is_object() => value.clone(),
            Some(_) => {
                return Err(DeviceStateError::invalid(
                    "state `extensions` must be an object",
                ));
            }
        };

        const KNOWN_KEYS: &[&str] = &[
            "format",
            "schemaVersion",
            "deviceId",
            "deviceVersion",
            "name",
            "parameters",
            "switches",
            "modRoutes",
            "resources",
            "retainedAssets",
            "inlineAssets",
            "extensions",
        ];
        let unknown_fields = collect_unknown(object, KNOWN_KEYS);
        let mut warnings = Vec::new();
        if !unknown_fields.is_empty() {
            let paths: Vec<String> = unknown_fields
                .keys()
                .map(|key| format!("$.{key}"))
                .collect();
            if strict_unknown_keys {
                return Err(DeviceStateError::invalid(format!(
                    "unknown top-level state key(s): {}",
                    paths.join(", ")
                )));
            }
            for path in paths {
                warnings.push(format!("unknown top-level key {path}"));
            }
        }

        Ok(Self {
            format,
            schema_version,
            device_id,
            device_version,
            name,
            parameters,
            switches,
            mod_routes,
            resources,
            retained_assets,
            inline_assets,
            extensions,
            unknown_fields,
            warnings,
        })
    }

    /// Load a bundled `.mfstate` Store-only ZIP (`state.json` + embedded assets).
    pub fn from_zip_bytes(bytes: &[u8]) -> Result<(Self, MemoryAssetResolver), DeviceStateError> {
        let entries = decode_store_zip(bytes)?;
        let state_bytes = entries
            .get("state.json")
            .ok_or_else(|| DeviceStateError::invalid("state archive missing `state.json`"))?;
        let state_text = std::str::from_utf8(state_bytes)
            .map_err(|_| DeviceStateError::invalid("state.json is not valid UTF-8"))?;
        let state = Self::from_json_str(state_text)?;

        let mut resolver = MemoryAssetResolver::new();
        for (name, data) in &entries {
            if name == "state.json" {
                continue;
            }
            let Some(rest) = name.strip_prefix("assets/") else {
                continue;
            };
            let digest = rest
                .strip_prefix("sha256-")
                .and_then(|value| value.strip_suffix(".mfr1"))
                .filter(|value| is_sha256_hex(value))
                .ok_or_else(|| {
                    DeviceStateError::new(
                        DeviceStateErrorCode::InvalidEntryPath,
                        format!(
                            "asset entry {name:?} must match assets/sha256-<64-lower-hex>.mfr1"
                        ),
                    )
                })?;
            let actual = sha256_hex(data);
            if actual != digest {
                return Err(DeviceStateError::new(
                    DeviceStateErrorCode::DigestMismatch,
                    format!("asset {name:?} digest {actual} does not match filename"),
                ));
            }
            decode_mfr1(data)?;
            resolver.insert_verified(digest.to_owned(), data.clone());
        }
        Ok((state, resolver))
    }

    /// Bundle as a canonical Store-only `.mfstate` ZIP (`state.json` + every
    /// deduplicated asset in the liveness root `resources ∪ retainedAssets`).
    pub fn to_zip_bytes(
        &self,
        resolvers: &[&dyn AssetResolver],
    ) -> Result<Vec<u8>, DeviceStateError> {
        let resolution = self.resolve_assets(OpenPolicy::Strict, resolvers)?;
        let mut entries: BTreeMap<String, Vec<u8>> = BTreeMap::new();
        for resolved in &resolution.resolved {
            entries
                .entry(format!("assets/sha256-{}.mfr1", resolved.digest))
                .or_insert_with(|| resolved.bytes.to_vec());
        }
        let mut bundled = self.clone();
        bundled.inline_assets.clear();
        entries.insert(
            "state.json".to_owned(),
            bundled.to_json_string()?.into_bytes(),
        );
        encode_store_zip(&entries)
    }

    /// Serialize to canonical pretty-printed JSON with sorted keys, ECMAScript
    /// number formatting, and a trailing newline (byte-identical to JS `toJson()`).
    pub fn to_json_string(&self) -> Result<String, DeviceStateError> {
        for (key, value) in &self.parameters {
            if !value.is_finite() {
                return Err(DeviceStateError::new(
                    DeviceStateErrorCode::NonFiniteData,
                    format!("parameter {key:?} is not finite"),
                ));
            }
        }
        let mut root = Map::new();
        root.insert("format".to_owned(), Value::String(self.format.clone()));
        root.insert("schemaVersion".to_owned(), json!(self.schema_version));
        root.insert("deviceId".to_owned(), Value::String(self.device_id.clone()));
        if let Some(device_version) = &self.device_version {
            root.insert(
                "deviceVersion".to_owned(),
                Value::String(device_version.clone()),
            );
        }
        if let Some(name) = &self.name {
            root.insert("name".to_owned(), Value::String(name.clone()));
        }
        let parameters = self
            .parameters
            .iter()
            .map(|(key, value)| {
                let normalized = if *value == 0.0 { 0.0 } else { *value };
                (key.clone(), json!(normalized))
            })
            .collect::<Map<String, Value>>();
        root.insert("parameters".to_owned(), Value::Object(parameters));
        let switches = self
            .switches
            .iter()
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect::<Map<String, Value>>();
        root.insert("switches".to_owned(), Value::Object(switches));
        let mod_routes = self
            .mod_routes
            .iter()
            .map(|route| {
                if !route.amount.is_finite() {
                    return Err(DeviceStateError::new(
                        DeviceStateErrorCode::NonFiniteData,
                        "modRoute amount is not finite",
                    ));
                }
                let mut obj = Map::new();
                obj.insert("id".to_owned(), Value::String(route.id.clone()));
                obj.insert("source".to_owned(), Value::String(route.source.clone()));
                obj.insert("target".to_owned(), Value::String(route.target.clone()));
                obj.insert(
                    "amount".to_owned(),
                    json!(if route.amount == 0.0 {
                        0.0
                    } else {
                        route.amount
                    }),
                );
                obj.insert("bipolar".to_owned(), Value::Bool(route.bipolar));
                for (key, value) in &route.unknown_fields {
                    obj.entry(key.clone()).or_insert_with(|| value.clone());
                }
                Ok(Value::Object(obj))
            })
            .collect::<Result<Vec<_>, DeviceStateError>>()?;
        root.insert("modRoutes".to_owned(), Value::Array(mod_routes));
        let resources = self
            .resources
            .iter()
            .map(|binding| {
                let mut obj = Map::new();
                obj.insert(
                    "target".to_owned(),
                    target_to_json(&binding.target, &binding.target_unknown_fields),
                );
                obj.insert("asset".to_owned(), asset_ref_to_json(&binding.asset));
                for (key, value) in &binding.unknown_fields {
                    obj.entry(key.clone()).or_insert_with(|| value.clone());
                }
                Value::Object(obj)
            })
            .collect::<Vec<_>>();
        root.insert("resources".to_owned(), Value::Array(resources));
        let retained_assets = self
            .retained_assets
            .iter()
            .map(asset_ref_to_json)
            .collect::<Vec<_>>();
        root.insert("retainedAssets".to_owned(), Value::Array(retained_assets));
        if !self.inline_assets.is_empty() {
            let inline = self
                .inline_assets
                .iter()
                .map(|(key, asset)| {
                    (
                        key.clone(),
                        json!({
                            "format": asset.format,
                            "bytes": STANDARD.encode(&asset.bytes),
                        }),
                    )
                })
                .collect::<Map<String, Value>>();
            root.insert("inlineAssets".to_owned(), Value::Object(inline));
        }
        root.insert("extensions".to_owned(), self.extensions.clone());
        for (key, value) in &self.unknown_fields {
            root.entry(key.clone()).or_insert_with(|| value.clone());
        }
        to_canonical_json_string(&Value::Object(root))
    }

    /// Enforce strict `deviceId` binding (or allow cross-device studio inspection).
    pub fn validate_for_device(
        &self,
        expected_device_id: &str,
        strict: bool,
    ) -> Result<(), DeviceStateError> {
        if strict && self.device_id != expected_device_id {
            return Err(DeviceStateError::new(
                DeviceStateErrorCode::DeviceIdMismatch,
                format!(
                    "state deviceId {:?} does not match expected device {expected_device_id:?}",
                    self.device_id
                ),
            ));
        }
        Ok(())
    }

    /// Resolve every asset in the liveness root (`resources` ∪ `retainedAssets`).
    ///
    /// Each candidate from any resolver tier is verified for exact byte length,
    /// SHA-256 digest, valid finite `MFR1` decode, and matching `kind`. A
    /// corrupted candidate in one tier is treated as a miss so resolution falls
    /// back cleanly to later tiers (including `inline_assets`). Verified buffers
    /// are cached once per digest as `Arc<[u8]>` so shared references never
    /// duplicate memory.
    pub fn resolve_assets(
        &self,
        policy: OpenPolicy,
        resolvers: &[&dyn AssetResolver],
    ) -> Result<ResolutionReport, DeviceStateError> {
        let mut report = ResolutionReport::default();
        let mut verified_cache: BTreeMap<(String, u32, u64), Arc<[u8]>> = BTreeMap::new();
        for binding in &self.resources {
            self.resolve_one(
                Some(binding.target.clone()),
                &binding.asset,
                resolvers,
                &mut verified_cache,
                &mut report,
            );
        }
        for asset in &self.retained_assets {
            self.resolve_one(None, asset, resolvers, &mut verified_cache, &mut report);
        }
        if policy == OpenPolicy::Strict && !report.missing.is_empty() {
            let summary = report
                .missing
                .iter()
                .map(|item| match &item.hint {
                    Some(hint) => format!("{} ({hint})", item.digest),
                    None => item.digest.clone(),
                })
                .collect::<Vec<_>>()
                .join(", ");
            return Err(DeviceStateError::missing_assets_error(
                format!(
                    "missing {} required asset(s): {summary}",
                    report.missing.len()
                ),
                report.missing,
            ));
        }
        Ok(report)
    }

    fn resolve_one(
        &self,
        target: Option<ResourceTarget>,
        asset: &AssetRef,
        resolvers: &[&dyn AssetResolver],
        verified_cache: &mut BTreeMap<(String, u32, u64), Arc<[u8]>>,
        report: &mut ResolutionReport,
    ) {
        let cache_key = (asset.digest.clone(), asset.kind, asset.byte_length);
        if let Some(cached) = verified_cache.get(&cache_key) {
            report.resolved.push(ResolvedAsset {
                digest: asset.digest.clone(),
                bytes: Arc::clone(cached),
                target,
            });
            return;
        }

        let mut found: Option<Arc<[u8]>> = None;
        for resolver in resolvers {
            if let Some(candidate) = resolver.resolve(&asset.digest)
                && validate_candidate_bytes(&candidate, asset)
            {
                found = Some(candidate);
                break;
            }
        }
        if found.is_none()
            && let Some(inline) = self.inline_assets.get(&asset.digest)
            && validate_candidate_bytes(&inline.bytes, asset)
        {
            found = Some(Arc::from(inline.bytes.as_slice()));
        }

        match found {
            Some(bytes) => {
                verified_cache.insert(cache_key, Arc::clone(&bytes));
                report.resolved.push(ResolvedAsset {
                    digest: asset.digest.clone(),
                    bytes,
                    target,
                });
            }
            None => report.missing.push(MissingAssetReport {
                target,
                digest: asset.digest.clone(),
                hint: asset.hint.clone(),
            }),
        }
    }
}

/// Authoritative liveness root: `resources[].asset.digest ∪ retainedAssets[].digest`.
pub fn collect_liveness_digests(state: &StateSnapshot) -> HashSet<String> {
    let mut digests = HashSet::new();
    for binding in &state.resources {
        digests.insert(binding.asset.digest.clone());
    }
    for asset in &state.retained_assets {
        digests.insert(asset.digest.clone());
    }
    digests
}
