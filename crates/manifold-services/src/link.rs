//! Ableton Link host service over `ablink`, an independent MIT implementation
//! of the Link protocol (zero GPL dependencies).
use ablink::{Beats, Link};
use serde_json::{Value, json};
use std::time::{Duration, Instant};

pub struct LinkService {
    /// Lazily instantiated only when Link is explicitly enabled, so disabled
    /// sessions never bind Link sockets or spawn Link worker threads.
    link: Option<Link>,
    tempo: f64,
    quantum: f64,
    tempo_sync: bool,
    /// `ablink` always exchanges transport state with peers. The official SDK
    /// makes that opt-in, and the service contract exposes that switch, so
    /// local transport is held here while synchronisation is off.
    start_stop_sync: bool,
    local_playing: bool,
    last: Instant,
}
impl Drop for LinkService {
    fn drop(&mut self) {
        if let Some(link) = self.link.take() {
            link.set_enabled(false);
        }
    }
}
impl LinkService {
    pub fn new() -> Self {
        Self {
            link: None,
            tempo: 120.,
            quantum: 4.,
            tempo_sync: true,
            start_stop_sync: false,
            local_playing: false,
            last: Instant::now(),
        }
    }
    pub fn configure(&mut self, command: &Value) -> Result<Value, String> {
        // Validate every field before changing the session.
        for (key, min, max) in [("tempo", 20., 300.), ("quantum", 0.25, 64.)] {
            if !command[key].is_null()
                && !command[key]
                    .as_f64()
                    .is_some_and(|v| v.is_finite() && v >= min && v <= max)
            {
                return Err(format!("Invalid {key}"));
            }
        }
        for key in ["enabled", "tempoSync", "startStopSync", "playing"] {
            if !command[key].is_null() && !command[key].is_boolean() {
                return Err(format!("Invalid {key}"));
            }
        }
        if let Some(q) = command["quantum"].as_f64() {
            self.quantum = q;
        }
        if let Some(v) = command["tempoSync"].as_bool() {
            self.tempo_sync = v;
        }
        if let Some(v) = command["tempo"].as_f64() {
            self.tempo = v;
        }
        if let Some(v) = command["startStopSync"].as_bool() {
            if v && !self.start_stop_sync
                && let Some(link) = self.link.as_ref()
            {
                // Joining transport sync adopts the session's transport.
                self.local_playing = link.is_playing();
            }
            self.start_stop_sync = v;
        }
        if let Some(enabled) = command["enabled"].as_bool() {
            if enabled {
                let link = self.link.get_or_insert_with(|| Link::new(self.tempo));
                link.set_enabled(true);
            } else if let Some(link) = self.link.take() {
                let state = link.capture_session_state();
                self.tempo = state.tempo();
                link.set_enabled(false);
            }
        }
        if let Some(v) = command["playing"].as_bool() {
            self.local_playing = v;
        }
        if let Some(link) = self.link.as_ref() {
            let now = link.now();
            let mut state = link.capture_session_state();
            if let Some(v) = command["tempo"].as_f64() {
                state.set_tempo(v, now);
            }
            if let Some(v) = command["playing"].as_bool()
                && self.start_stop_sync
            {
                state.set_is_playing(v, now);
            }
            link.commit_session_state(state);
        }
        Ok(self.snapshot())
    }
    pub fn snapshot(&mut self) -> Value {
        if let Some(link) = self.link.as_ref() {
            let now = link.now();
            let state = link.capture_session_state();
            self.tempo = state.tempo();
            let quantum = Beats::from_f64(self.quantum);
            let playing = if self.start_stop_sync {
                state.is_playing()
            } else {
                self.local_playing
            };
            json!({
                "enabled": link.is_enabled(),
                "peers": link.num_peers(),
                "tempo": self.tempo,
                "beat": state.beat_at_time(now, quantum).to_f64(),
                "phase": state.phase_at_time(now, quantum).to_f64(),
                "quantum": self.quantum,
                "playing": playing,
                "tempoSync": self.tempo_sync,
                "startStopSync": self.start_stop_sync,
                "clockMicros": now.micros(),
            })
        } else {
            json!({
                "enabled": false,
                "peers": 0,
                "tempo": self.tempo,
                "beat": 0.0,
                "phase": 0.0,
                "quantum": self.quantum,
                "playing": self.local_playing,
                "tempoSync": self.tempo_sync,
                "startStopSync": self.start_stop_sync,
                "clockMicros": 0,
            })
        }
    }
    pub fn poll(&mut self) -> Option<Value> {
        let enabled = self.link.as_ref().is_some_and(Link::is_enabled);
        if self.last.elapsed() < Duration::from_millis(50) || !enabled {
            return None;
        }
        self.last = Instant::now();
        Some(json!({"type":"link","state":self.snapshot()}))
    }
}
