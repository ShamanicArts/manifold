//! Atomic live instance registry for opt-in per-plugin Manifold MCP endpoints.
//!
//! Stores running native and browser plugin MCP endpoints in
//! `$XDG_CACHE_HOME/manifold/mcp-instances.json` (or `~/.cache/manifold/mcp-instances.json`,
//! overridable via `MANIFOLD_MCP_REGISTRY_PATH` for hermetic tests) so `manifold mcp list`
//! and `manifold mcp proxy` can discover every active plugin instance automatically.

use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

static REGISTRY_LOCK: Mutex<()> = Mutex::new(());

/// One live Manifold plugin MCP instance entry stored in the local registry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct McpInstanceRecord {
    pub instance_id: String,
    pub pid: u32,
    pub kind: String,
    pub plugin_name: String,
    pub product_id: String,
    pub url: String,
    pub bind_addr: String,
    pub token_required: bool,
    pub updated_at_ms: u64,
}

impl McpInstanceRecord {
    pub fn to_json(&self) -> Value {
        json!({
            "instanceId": self.instance_id,
            "pid": self.pid,
            "kind": self.kind,
            "pluginName": self.plugin_name,
            "productId": self.product_id,
            "url": self.url,
            "bindAddr": self.bind_addr,
            "tokenRequired": self.token_required,
            "updatedAtMs": self.updated_at_ms,
        })
    }

    pub fn from_json(value: &Value) -> Option<Self> {
        Some(Self {
            instance_id: value.get("instanceId")?.as_str()?.to_owned(),
            pid: u32::try_from(value.get("pid")?.as_u64()?).ok()?,
            kind: value
                .get("kind")
                .and_then(Value::as_str)
                .unwrap_or("native")
                .to_owned(),
            plugin_name: value
                .get("pluginName")
                .and_then(Value::as_str)
                .unwrap_or("Manifold")
                .to_owned(),
            product_id: value
                .get("productId")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned(),
            url: value.get("url")?.as_str()?.to_owned(),
            bind_addr: value
                .get("bindAddr")
                .and_then(Value::as_str)
                .unwrap_or("127.0.0.1")
                .to_owned(),
            token_required: value
                .get("tokenRequired")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            updated_at_ms: value
                .get("updatedAtMs")
                .and_then(Value::as_u64)
                .unwrap_or(0),
        })
    }
}

pub fn now_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Resolve the registry file path, honoring `MANIFOLD_MCP_REGISTRY_PATH` and `XDG_CACHE_HOME`.
pub fn registry_path() -> PathBuf {
    if let Ok(explicit) = std::env::var("MANIFOLD_MCP_REGISTRY_PATH") {
        let trimmed = explicit.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    if let Ok(xdg) = std::env::var("XDG_CACHE_HOME") {
        let trimmed = xdg.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed)
                .join("manifold")
                .join("mcp-instances.json");
        }
    }
    if let Ok(home) = std::env::var("HOME").or_else(|_| std::env::var("USERPROFILE")) {
        let trimmed = home.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed)
                .join(".cache")
                .join("manifold")
                .join("mcp-instances.json");
        }
    }
    std::env::temp_dir()
        .join("manifold-cache")
        .join("mcp-instances.json")
}

#[cfg(unix)]
fn pid_alive(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    if pid == std::process::id() {
        return true;
    }
    // Check `/proc/<pid>` first on Linux without spawning any subprocess; fall back to true on
    // non-procfs Unix (macOS) where staleness pruning covers dead entries.
    if std::path::Path::new("/proc").is_dir() {
        std::path::Path::new(&format!("/proc/{pid}")).exists()
    } else {
        true
    }
}

#[cfg(not(unix))]
fn pid_alive(pid: u32) -> bool {
    pid > 0
}

fn read_records_unlocked(path: &PathBuf) -> Vec<McpInstanceRecord> {
    let Ok(raw) = fs::read_to_string(path) else {
        return Vec::new();
    };
    let Ok(doc) = serde_json::from_str::<Value>(&raw) else {
        return Vec::new();
    };
    let Some(arr) = doc.get("instances").and_then(Value::as_array) else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(McpInstanceRecord::from_json)
        .filter(|rec| pid_alive(rec.pid))
        .collect()
}

fn write_records_unlocked(path: &PathBuf, records: &[McpInstanceRecord]) {
    let Some(parent) = path.parent() else {
        return;
    };
    if fs::create_dir_all(parent).is_err() {
        return;
    }
    let body = json!({
        "schemaVersion": 1,
        "updatedAtMs": now_epoch_ms(),
        "instances": records.iter().map(McpInstanceRecord::to_json).collect::<Vec<_>>(),
    });
    let Ok(bytes) = serde_json::to_vec_pretty(&body) else {
        return;
    };
    let tmp = path.with_extension(format!(
        "json.tmp.{}.{}",
        std::process::id(),
        now_epoch_ms()
    ));
    if fs::write(&tmp, bytes).is_ok() && fs::rename(&tmp, path).is_err() {
        let _ = fs::remove_file(&tmp);
    }
}

/// Register or update one live MCP instance in the registry file.
pub fn register_instance(record: McpInstanceRecord) {
    let _guard = REGISTRY_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let path = registry_path();
    let mut records = read_records_unlocked(&path);
    records.retain(|r| r.instance_id != record.instance_id);
    records.push(record);
    write_records_unlocked(&path, &records);
}

/// Remove one MCP instance from the registry file.
pub fn deregister_instance(instance_id: &str) {
    let _guard = REGISTRY_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let path = registry_path();
    if !path.exists() {
        return;
    }
    let mut records = read_records_unlocked(&path);
    let before = records.len();
    records.retain(|r| r.instance_id != instance_id);
    if records.len() != before {
        write_records_unlocked(&path, &records);
    }
}

/// Read all currently live registered MCP instances (pruning dead PIDs).
pub fn list_instances() -> Vec<McpInstanceRecord> {
    let _guard = REGISTRY_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let path = registry_path();
    read_records_unlocked(&path)
}
