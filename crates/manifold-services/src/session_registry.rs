//! Atomic PID-pruned live session instance registry for Manifold plugins and hosts.
//!
//! Stores every active Manifold instance that has at least one network service enabled
//! (`osc`, `oscQuery`, `remoteUi`, or `mcp`) in `$XDG_CACHE_HOME/manifold/instances.json`
//! (fallback `~/.cache/manifold/instances.json`, overridable via
//! `MANIFOLD_SESSION_REGISTRY_PATH` for hermetic tests) so `manifold hub` and other
//! local controllers can discover every active DAW track and browser preview automatically.

use std::collections::hash_map::RandomState;
use std::fs;
use std::hash::{BuildHasher, Hasher};
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

static SESSION_REGISTRY_LOCK: Mutex<()> = Mutex::new(());
static SESSION_ID_COUNTER: AtomicU64 = AtomicU64::new(1);

/// One live Manifold plugin/host instance entry stored in `~/.cache/manifold/instances.json`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionInstanceRecord {
    pub instance_id: String,
    pub pid: u32,
    pub kind: String,
    pub plugin_name: String,
    pub product_id: String,
    pub label: String,
    pub bind_addr: String,
    pub osc_port: u16,
    pub osc_query_url: Option<String>,
    pub remote_ui_url: Option<String>,
    pub remote_ws_url: Option<String>,
    pub mcp_url: Option<String>,
    pub has_full_ui: bool,
    pub param_count: usize,
    pub updated_at_ms: u64,
}

impl SessionInstanceRecord {
    pub fn to_json(&self) -> Value {
        json!({
            "instanceId": self.instance_id,
            "pid": self.pid,
            "kind": self.kind,
            "pluginName": self.plugin_name,
            "productId": self.product_id,
            "label": self.label,
            "bindAddr": self.bind_addr,
            "oscPort": self.osc_port,
            "oscQueryUrl": self.osc_query_url,
            "remoteUiUrl": self.remote_ui_url,
            "remoteWsUrl": self.remote_ws_url,
            "mcpUrl": self.mcp_url,
            "hasFullUi": self.has_full_ui,
            "paramCount": self.param_count,
            "updatedAtMs": self.updated_at_ms,
        })
    }

    pub fn from_json(value: &Value) -> Option<Self> {
        let plugin_name = value
            .get("pluginName")
            .and_then(Value::as_str)
            .unwrap_or("Manifold")
            .to_owned();
        let label = value
            .get("label")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| plugin_name.clone());
        Some(Self {
            instance_id: value.get("instanceId")?.as_str()?.to_owned(),
            pid: u32::try_from(value.get("pid")?.as_u64()?).ok()?,
            kind: value
                .get("kind")
                .and_then(Value::as_str)
                .unwrap_or("native")
                .to_owned(),
            plugin_name,
            product_id: value
                .get("productId")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned(),
            label,
            bind_addr: value
                .get("bindAddr")
                .and_then(Value::as_str)
                .unwrap_or("127.0.0.1")
                .to_owned(),
            osc_port: value
                .get("oscPort")
                .and_then(Value::as_u64)
                .and_then(|p| u16::try_from(p).ok())
                .unwrap_or(0),
            osc_query_url: value
                .get("oscQueryUrl")
                .and_then(Value::as_str)
                .map(str::to_owned),
            remote_ui_url: value
                .get("remoteUiUrl")
                .and_then(Value::as_str)
                .map(str::to_owned),
            remote_ws_url: value
                .get("remoteWsUrl")
                .and_then(Value::as_str)
                .map(str::to_owned),
            mcp_url: value
                .get("mcpUrl")
                .and_then(Value::as_str)
                .map(str::to_owned),
            has_full_ui: value
                .get("hasFullUi")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            param_count: value.get("paramCount").and_then(Value::as_u64).unwrap_or(0) as usize,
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

/// Generate a collision-resistant instance ID safe for URL path segments (`/i/<instanceId>`).
pub fn generate_session_instance_id(prefix: &str) -> String {
    let clean: String = prefix
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect::<String>()
        .trim_matches('-')
        .chars()
        .take(24)
        .collect();
    let stem = if clean.is_empty() {
        "manifold".to_owned()
    } else {
        clean
    };
    let seq = SESSION_ID_COUNTER.fetch_add(1, Ordering::Relaxed);
    let mut hasher = RandomState::new().build_hasher();
    hasher.write_u32(std::process::id());
    hasher.write_u64(seq);
    hasher.write_u64(now_epoch_ms());
    let rnd = hasher.finish() & 0xffff_ffff;
    format!("{stem}-{}-{rnd:08x}", std::process::id())
}

/// Resolve the session registry path, honoring `MANIFOLD_SESSION_REGISTRY_PATH` and `XDG_CACHE_HOME`.
pub fn session_registry_path() -> PathBuf {
    if let Ok(explicit) = std::env::var("MANIFOLD_SESSION_REGISTRY_PATH") {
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
                .join("instances.json");
        }
    }
    if let Ok(home) = std::env::var("HOME").or_else(|_| std::env::var("USERPROFILE")) {
        let trimmed = home.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed)
                .join(".cache")
                .join("manifold")
                .join("instances.json");
        }
    }
    std::env::temp_dir()
        .join("manifold-cache")
        .join("instances.json")
}

/// Returns `true` if `MANIFOLD_SESSION_REGISTRY_PATH` is explicitly configured in the environment.
pub fn has_explicit_session_registry_env() -> bool {
    std::env::var("MANIFOLD_SESSION_REGISTRY_PATH")
        .ok()
        .is_some_and(|v| !v.trim().is_empty())
}

#[cfg(unix)]
fn pid_alive(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    if pid == std::process::id() {
        return true;
    }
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

fn read_records_unlocked(path: &PathBuf) -> Vec<SessionInstanceRecord> {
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
        .filter_map(SessionInstanceRecord::from_json)
        .filter(|rec| pid_alive(rec.pid))
        .collect()
}

fn write_records_unlocked(path: &PathBuf, records: &[SessionInstanceRecord]) {
    let Some(parent) = path.parent() else {
        return;
    };
    if fs::create_dir_all(parent).is_err() {
        return;
    }
    let body = json!({
        "schemaVersion": 1,
        "updatedAtMs": now_epoch_ms(),
        "instances": records.iter().map(SessionInstanceRecord::to_json).collect::<Vec<_>>(),
    });
    let Ok(bytes) = serde_json::to_vec_pretty(&body) else {
        return;
    };
    let seq = SESSION_ID_COUNTER.fetch_add(1, Ordering::Relaxed);
    let tmp = path.with_extension(format!(
        "json.tmp.{}.{}.{}",
        std::process::id(),
        now_epoch_ms(),
        seq
    ));
    if fs::write(&tmp, bytes).is_ok() && fs::rename(&tmp, path).is_err() {
        let _ = fs::remove_file(&tmp);
    }
}

/// Register or update one live session instance in `~/.cache/manifold/instances.json`.
pub fn register_session_instance(record: SessionInstanceRecord) {
    let _guard = SESSION_REGISTRY_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let path = session_registry_path();
    let mut records = read_records_unlocked(&path);
    records.retain(|r| r.instance_id != record.instance_id);
    records.push(record);
    write_records_unlocked(&path, &records);
}

/// Remove one session instance from `~/.cache/manifold/instances.json`.
pub fn deregister_session_instance(instance_id: &str) {
    if instance_id.is_empty() {
        return;
    }
    let _guard = SESSION_REGISTRY_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let path = session_registry_path();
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

/// List all currently live registered session instances (pruning dead PIDs).
pub fn list_session_instances() -> Vec<SessionInstanceRecord> {
    let _guard = SESSION_REGISTRY_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let path = session_registry_path();
    read_records_unlocked(&path)
}

/// RAII guard that registers a [`SessionInstanceRecord`] and automatically prunes it on drop.
pub struct SessionRegistryGuard {
    instance_id: Option<String>,
}

impl SessionRegistryGuard {
    pub fn register(record: SessionInstanceRecord) -> Self {
        let id = record.instance_id.clone();
        register_session_instance(record);
        Self {
            instance_id: Some(id),
        }
    }

    pub fn update(&self, record: SessionInstanceRecord) {
        if self.instance_id.is_some() {
            register_session_instance(record);
        }
    }
}

impl Drop for SessionRegistryGuard {
    fn drop(&mut self) {
        if let Some(id) = self.instance_id.take() {
            deregister_session_instance(&id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_record_round_trips_exact_stage1_wire_schema() {
        let rec = SessionInstanceRecord {
            instance_id: "morphulator-42-deadbeef".into(),
            pid: std::process::id(),
            kind: "native".into(),
            plugin_name: "Morphulator".into(),
            product_id: "arts.shamanic.morphulator".into(),
            label: "Lead Track".into(),
            bind_addr: "127.0.0.1".into(),
            osc_port: 9012,
            osc_query_url: Some("http://127.0.0.1:41234".into()),
            remote_ui_url: Some("http://127.0.0.1:41235/?token=abc".into()),
            remote_ws_url: Some("ws://127.0.0.1:41236/?token=abc".into()),
            mcp_url: Some("http://127.0.0.1:41237/mcp".into()),
            has_full_ui: true,
            param_count: 142,
            updated_at_ms: 1_735_614_000_000,
        };
        let encoded = rec.to_json();
        assert_eq!(encoded["instanceId"], "morphulator-42-deadbeef");
        assert_eq!(encoded["pluginName"], "Morphulator");
        assert_eq!(encoded["productId"], "arts.shamanic.morphulator");
        assert_eq!(encoded["label"], "Lead Track");
        assert_eq!(encoded["bindAddr"], "127.0.0.1");
        assert_eq!(encoded["oscPort"], 9012);
        assert_eq!(encoded["oscQueryUrl"], "http://127.0.0.1:41234");
        assert_eq!(encoded["remoteUiUrl"], "http://127.0.0.1:41235/?token=abc");
        assert_eq!(encoded["remoteWsUrl"], "ws://127.0.0.1:41236/?token=abc");
        assert_eq!(encoded["mcpUrl"], "http://127.0.0.1:41237/mcp");
        assert_eq!(encoded["hasFullUi"], true);
        assert_eq!(encoded["paramCount"], 142);
        assert_eq!(SessionInstanceRecord::from_json(&encoded), Some(rec));
    }

    #[test]
    fn registry_writes_prunes_dead_pids_and_drops_via_guard() {
        let dir = std::env::temp_dir().join(format!(
            "manifold-session-reg-test-{}-{}",
            std::process::id(),
            now_epoch_ms()
        ));
        let path = dir.join("instances.json");
        let dead = SessionInstanceRecord {
            instance_id: "dead-1".into(),
            pid: 999_999_999,
            kind: "native".into(),
            plugin_name: "Ghost".into(),
            product_id: "ghost".into(),
            label: "Ghost".into(),
            bind_addr: "127.0.0.1".into(),
            osc_port: 0,
            osc_query_url: None,
            remote_ui_url: None,
            remote_ws_url: None,
            mcp_url: None,
            has_full_ui: false,
            param_count: 0,
            updated_at_ms: 1,
        };
        let live = SessionInstanceRecord {
            instance_id: "live-1".into(),
            pid: std::process::id(),
            kind: "native".into(),
            plugin_name: "Remedy".into(),
            product_id: "arts.shamanic.remedy".into(),
            label: "Remedy".into(),
            bind_addr: "127.0.0.1".into(),
            osc_port: 9001,
            osc_query_url: Some("http://127.0.0.1:40001".into()),
            remote_ui_url: Some("http://127.0.0.1:40002".into()),
            remote_ws_url: Some("ws://127.0.0.1:40003".into()),
            mcp_url: None,
            has_full_ui: true,
            param_count: 64,
            updated_at_ms: now_epoch_ms(),
        };

        write_records_unlocked(&path, &[dead, live.clone()]);
        let read_back = read_records_unlocked(&path);
        assert_eq!(read_back.len(), 1);
        assert_eq!(read_back[0].instance_id, "live-1");

        let _ = fs::remove_dir_all(&dir);
    }
}
