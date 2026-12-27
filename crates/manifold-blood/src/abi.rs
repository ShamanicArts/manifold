//! Portable `manifold-node-v1` C ABI vtable for Blood-compiled DSP packs.
//!
//! Works identically whether the Blood pack is statically linked via
//! `blood build --emit staticlib --rt-prefix <name>` or dynamically loaded at
//! runtime via `blood build --emit cdylib`.

use std::ffi::c_void;

use manifold_node::SignalKind;
use manifold_node::custom_node::{CustomNodeSpec, MAX_CUSTOM_PORTS, NodeCapabilities};
use manifold_node::node_abi::NODE_ABI_VERSION;
use serde_json::Value;

/// Parsed node entry from a Blood `manifold-node-v1` manifest.
#[derive(Clone, Debug, PartialEq)]
pub struct BloodNodeManifestEntry {
    pub spec: CustomNodeSpec,
    pub capabilities: NodeCapabilities,
    pub always_active: bool,
}

/// Opaque native node instance handle returned by `manifold_node_create`.
pub type BloodNodeHandle = *mut c_void;

/// Function-pointer table matching Manifold's `manifold-node-v1` C ABI.
#[derive(Clone, Copy)]
pub struct BloodNodeVtable {
    pub abi_version: unsafe extern "C" fn() -> u32,
    pub buffer: Option<unsafe extern "C" fn(usize) -> *mut u8>,
    pub manifest_len: unsafe extern "C" fn() -> usize,
    pub manifest_copy: unsafe extern "C" fn(*mut u8, usize) -> usize,
    pub create:
        unsafe extern "C" fn(*const u8, usize, *const u8, usize, f32, usize) -> BloodNodeHandle,
    pub destroy: unsafe extern "C" fn(BloodNodeHandle),
    pub input_ptr: unsafe extern "C" fn(BloodNodeHandle, usize, usize) -> *mut f32,
    pub output_ptr: unsafe extern "C" fn(BloodNodeHandle, usize, usize) -> *const f32,
    pub process: unsafe extern "C" fn(BloodNodeHandle, usize) -> u32,
    pub set_parameter: unsafe extern "C" fn(BloodNodeHandle, u32, f32) -> u32,
    pub parameter_target: unsafe extern "C" fn(BloodNodeHandle, u32) -> f32,
    pub send_event: Option<unsafe extern "C" fn(BloodNodeHandle, u32, u32, u32, u32, f32) -> u32>,
    pub drain_midi: Option<unsafe extern "C" fn(BloodNodeHandle, usize) -> usize>,
    pub midi_out_ptr: Option<unsafe extern "C" fn() -> *const u32>,
    /// Per-handle MIDI output word pointer returning a handle-private `[u32; 64 * 6]`
    /// staging buffer (zero global/TLS data races across concurrent audio threads).
    pub handle_midi_out_ptr: Option<unsafe extern "C" fn(BloodNodeHandle) -> *const u32>,
    pub reset: unsafe extern "C" fn(BloodNodeHandle),
    pub meter: Option<unsafe extern "C" fn(BloodNodeHandle, usize) -> f32>,
    pub latency: Option<unsafe extern "C" fn(BloodNodeHandle) -> u32>,
    pub tail: Option<unsafe extern "C" fn(BloodNodeHandle) -> u32>,
    pub set_transport: Option<unsafe extern "C" fn(u32, f64, f64, f64, u32, u32, u32)>,
    /// Per-handle transport setter storing `TransportState` inside `InstanceMeta`
    /// with zero global/TLS state and zero data races across concurrent audio threads.
    pub set_handle_transport:
        Option<unsafe extern "C" fn(BloodNodeHandle, u32, f64, f64, f64, u32, u32, u32)>,
    pub set_port_masks: Option<unsafe extern "C" fn(BloodNodeHandle, u32, u32)>,
    pub state_schema: Option<unsafe extern "C" fn(BloodNodeHandle) -> u64>,
    pub state_size: Option<unsafe extern "C" fn(BloodNodeHandle) -> usize>,
    pub export_state: Option<unsafe extern "C" fn(BloodNodeHandle, *mut u8, usize) -> usize>,
    pub import_state: Option<unsafe extern "C" fn(BloodNodeHandle, u64, *const u8, usize) -> u32>,
    /// Optional O(1) same-library handle-to-handle live state handoff for heap-owning
    /// DSP nodes (`Ring`/`BlockAllpass`/`DelayBank`), swapping owned buffer pointers
    /// in place with zero aliasing, zero allocation, and zero multi-KB copies.
    pub transfer_state: Option<unsafe extern "C" fn(BloodNodeHandle, BloodNodeHandle) -> u32>,
    /// Optional native `manifold-node-v1` resource receiver (`slot`, `kind`, `meta`, `data`).
    pub receive_resource: Option<
        unsafe extern "C" fn(
            BloodNodeHandle,
            u32,
            u32,
            *const f32,
            usize,
            *const f32,
            usize,
        ) -> u32,
    >,
    /// Optional native `manifold-node-v1` control command receiver (`opcode`, `args`, `args_len`).
    pub apply_command: Option<unsafe extern "C" fn(BloodNodeHandle, u32, *const f32, usize) -> u32>,
}

impl BloodNodeVtable {
    /// True when this pack exposes either O(1) handle-to-handle live state handoff
    /// or all four schema-checked byte state handoff symbols.
    pub fn supports_state_handoff(&self) -> bool {
        self.transfer_state.is_some()
            || (self.state_schema.is_some()
                && self.state_size.is_some()
                && self.export_state.is_some()
                && self.import_state.is_some())
    }

    /// True when this pack exposes canonical `manifold-node-v1` MIDI output drain exports.
    pub fn supports_midi_output(&self) -> bool {
        self.drain_midi.is_some()
            && (self.handle_midi_out_ptr.is_some() || self.midi_out_ptr.is_some())
    }

    /// Verify that every port shape declared by `spec` is backed by the required ABI exports.
    pub fn validate_spec(&self, spec: &CustomNodeSpec) -> Result<(), BloodLoadError> {
        if spec.inputs.len() > MAX_CUSTOM_PORTS || spec.outputs.len() > MAX_CUSTOM_PORTS {
            return Err(BloodLoadError::InvalidManifest(format!(
                "node `{}` exceeds MAX_CUSTOM_PORTS ({MAX_CUSTOM_PORTS})",
                spec.type_id
            )));
        }
        if spec.inputs.iter().any(|p| p.signal == SignalKind::Midi) && self.send_event.is_none() {
            return Err(BloodLoadError::MissingSymbol("manifold_node_send_event"));
        }
        if spec.outputs.iter().any(|p| p.signal == SignalKind::Midi) {
            if self.drain_midi.is_none() {
                return Err(BloodLoadError::MissingSymbol("manifold_node_drain_midi"));
            }
            if self.handle_midi_out_ptr.is_none() && self.midi_out_ptr.is_none() {
                return Err(BloodLoadError::MissingSymbol("manifold_node_midi_out_ptr"));
            }
        }
        Ok(())
    }
}

// Function pointers are pure code addresses and safe to share across threads.
unsafe impl Send for BloodNodeVtable {}
unsafe impl Sync for BloodNodeVtable {}

/// Errors produced when validating, loading, or preparing a Blood DSP pack.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BloodLoadError {
    UnsupportedPlatform,
    OpenFailed(String),
    MissingSymbol(&'static str),
    IncompatibleAbi {
        expected: u32,
        found: u32,
    },
    InvalidManifest(String),
    ChecksumMismatch {
        artifact: String,
        expected: String,
        actual: String,
    },
    EmptyPack,
}

impl std::fmt::Display for BloodLoadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnsupportedPlatform => {
                write!(
                    f,
                    "dynamic Blood pack loading is only supported on Unix targets"
                )
            }
            Self::OpenFailed(msg) => write!(f, "failed to open Blood pack library: {msg}"),
            Self::MissingSymbol(sym) => write!(f, "Blood pack missing required symbol `{sym}`"),
            Self::IncompatibleAbi { expected, found } => {
                write!(
                    f,
                    "incompatible manifold-node ABI version (expected {expected}, found {found})"
                )
            }
            Self::InvalidManifest(msg) => write!(f, "invalid Blood pack manifest: {msg}"),
            Self::ChecksumMismatch {
                artifact,
                expected,
                actual,
            } => write!(
                f,
                "SHA-256 mismatch for Blood pack artifact `{artifact}`: expected {expected}, got {actual}"
            ),
            Self::EmptyPack => write!(f, "Blood pack manifest declared zero nodes"),
        }
    }
}

impl std::error::Error for BloodLoadError {}

impl BloodNodeVtable {
    /// Validate ABI version and decode every [`CustomNodeSpec`] exported by this pack.
    ///
    /// # Safety
    /// All function pointers in `self` must remain valid for the duration of the call
    /// and obey the `manifold-node-v1` C ABI contract.
    pub unsafe fn read_manifest(&self) -> Result<Vec<BloodNodeManifestEntry>, BloodLoadError> {
        let abi = unsafe { (self.abi_version)() };
        if abi != NODE_ABI_VERSION {
            return Err(BloodLoadError::IncompatibleAbi {
                expected: NODE_ABI_VERSION,
                found: abi,
            });
        }
        let len = unsafe { (self.manifest_len)() };
        if len == 0 || len > 4 * 1024 * 1024 {
            return Err(BloodLoadError::InvalidManifest(format!(
                "manifest length {len} is out of range"
            )));
        }
        let mut buf = vec![0u8; len];
        let copied = unsafe { (self.manifest_copy)(buf.as_mut_ptr(), buf.len()) };
        if copied == 0 || copied > buf.len() {
            return Err(BloodLoadError::InvalidManifest(format!(
                "manifest_copy returned {copied} for buffer length {}",
                buf.len()
            )));
        }
        buf.truncate(copied);
        let text = std::str::from_utf8(&buf)
            .map_err(|e| BloodLoadError::InvalidManifest(format!("non-UTF-8 manifest: {e}")))?;
        let entries = parse_manifest_specs(text)?;
        for entry in &entries {
            self.validate_spec(&entry.spec)?;
        }
        Ok(entries)
    }
}

/// Parse a `manifold-node-v1` manifest JSON document into validated [`BloodNodeManifestEntry`] records.
pub fn parse_manifest_specs(
    json_text: &str,
) -> Result<Vec<BloodNodeManifestEntry>, BloodLoadError> {
    let root: Value = serde_json::from_str(json_text)
        .map_err(|e| BloodLoadError::InvalidManifest(format!("JSON parse error: {e}")))?;
    let schema = root
        .get("schemaVersion")
        .and_then(Value::as_u64)
        .ok_or_else(|| BloodLoadError::InvalidManifest("missing `schemaVersion`".into()))?;
    if schema != 1 {
        return Err(BloodLoadError::InvalidManifest(format!(
            "unsupported manifest schemaVersion {schema}"
        )));
    }
    let nodes = root
        .get("nodes")
        .and_then(Value::as_array)
        .ok_or_else(|| BloodLoadError::InvalidManifest("missing `nodes` array".into()))?;
    if nodes.is_empty() {
        return Err(BloodLoadError::EmptyPack);
    }
    let mut entries = Vec::with_capacity(nodes.len());
    for entry in nodes {
        let spec = CustomNodeSpec::from_json(entry).map_err(BloodLoadError::InvalidManifest)?;
        let capabilities = match entry.get("capabilities") {
            Some(v) => NodeCapabilities::from_json(v).map_err(BloodLoadError::InvalidManifest)?,
            None => NodeCapabilities::from_json(entry).map_err(BloodLoadError::InvalidManifest)?,
        };
        let always_active = match entry.get("alwaysActive") {
            None => false,
            Some(Value::Bool(b)) => *b,
            Some(_) => {
                return Err(BloodLoadError::InvalidManifest(
                    "node `alwaysActive` must be a boolean".into(),
                ));
            }
        };
        entries.push(BloodNodeManifestEntry {
            spec,
            capabilities,
            always_active,
        });
    }
    Ok(entries)
}
