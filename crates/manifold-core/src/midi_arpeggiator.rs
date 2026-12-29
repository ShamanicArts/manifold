//! Fixed-capacity, sample-clocked, composable MIDI arpeggiator (`midi-arpeggiator`).
//!
//! Designed around orthogonal controls and open modular seams:
//! - Happy-path internal clock (`Free Hz` / `Host Tempo` / `Host Grid PPQ`) OR
//!   external `trigger` control input (`clockSource: Auto | Internal | External`).
//! - Built-in direction modes (`Up`, `Down`, `UpDown`, `Random`, `Order`,
//!   `UpDownRepeat`, `Converge`, `Diverge`, `Chord`) OR external `select` control
//!   input (`0..1` mapped across the active held sequence).
//! - Orthogonal `octaveMode` (`Cycle` | `Interleave` | `Stack`), orthogonal
//!   `latchMode` (`Replace` | `Accumulate`), and glitch-free `enabled` bypass.
//! - Zero-alloc 32-note held stack, 32-lane NoteOff scheduler, and `phase` / `step`
//!   control outputs for lockstep modulation and UI feedback.

use crate::events::EventKind;

/// Maximum simultaneously held/latched input keys (zero-alloc fixed capacity).
pub const ARP_MAX_HELD: usize = 32;
/// Maximum expanded single-note sequence length (`ARP_MAX_HELD * 4` octaves).
pub const ARP_MAX_SEQUENCE: usize = ARP_MAX_HELD * 4;
/// Maximum simultaneous sounding output lanes (supports multi-octave Chord/Stack hits).
pub const ARP_MAX_LANES: usize = 32;
/// Maximum MIDI events emitted by one arpeggiator call (steal offs + new ons).
pub const ARP_MAX_OUTPUT_EVENTS: usize = ARP_MAX_LANES * 2;

/// Musical beat divisions for tempo-synced arpeggiation:
/// 0: 1/1, 1: 1/2, 2: 1/4, 3: 1/8, 4: 1/16, 5: 1/32, 6: 1/8d, 7: 1/8t, 8: 1/16t.
const ARP_DIVISION_BEATS: [f64; 9] = [4.0, 2.0, 1.0, 0.5, 0.25, 0.125, 0.75, 1.0 / 3.0, 1.0 / 6.0];

/// Parameter IDs for `midi-arpeggiator`.
pub const PARAM_RATE_HZ: u32 = 0;
pub const PARAM_DIRECTION: u32 = 1;
pub const PARAM_OCTAVES: u32 = 2;
pub const PARAM_GATE: u32 = 3;
pub const PARAM_HOLD: u32 = 4;
pub const PARAM_SYNC: u32 = 5;
pub const PARAM_DIVISION: u32 = 6;
pub const PARAM_TEMPO: u32 = 7;
pub const PARAM_SWING: u32 = 8;
pub const PARAM_ENABLED: u32 = 9;
pub const PARAM_OCTAVE_MODE: u32 = 10;
pub const PARAM_LATCH_MODE: u32 = 11;
pub const PARAM_CLOCK_SOURCE: u32 = 12;

/// Direction modes (`PARAM_DIRECTION`).
pub const DIR_UP: u8 = 0;
pub const DIR_DOWN: u8 = 1;
pub const DIR_UP_DOWN: u8 = 2;
pub const DIR_RANDOM: u8 = 3;
pub const DIR_ORDER: u8 = 4;
pub const DIR_UP_DOWN_REPEAT: u8 = 5;
pub const DIR_CONVERGE: u8 = 6;
pub const DIR_DIVERGE: u8 = 7;
pub const DIR_CHORD: u8 = 8;

/// Sync modes (`PARAM_SYNC`).
pub const SYNC_FREE: u8 = 0;
pub const SYNC_TEMPO: u8 = 1;
pub const SYNC_HOST_GRID: u8 = 2;

/// Octave expansion modes (`PARAM_OCTAVE_MODE`).
pub const OCTAVE_CYCLE: u8 = 0;
pub const OCTAVE_INTERLEAVE: u8 = 1;
pub const OCTAVE_STACK: u8 = 2;

/// Latch replacement modes (`PARAM_LATCH_MODE`).
pub const LATCH_REPLACE: u8 = 0;
pub const LATCH_ACCUMULATE: u8 = 1;

/// Clock source selection (`PARAM_CLOCK_SOURCE`).
pub const CLOCK_AUTO: u8 = 0;
pub const CLOCK_INTERNAL: u8 = 1;
pub const CLOCK_EXTERNAL: u8 = 2;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Note {
    active: bool,
    channel: u8,
    pitch: u8,
    velocity: u8,
    stamp: u64,
}

#[derive(Clone, Copy, Debug, Default)]
struct Lane {
    active: bool,
    channel: u8,
    pitch: u8,
    close_at: u64,
}

/// Read-only, GUI-independent timing snapshot derived strictly from existing
/// [`MidiArpeggiator`] state with zero additional counters or behavior changes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ArpTimingSnapshot {
    pub sample_rate_hz: f64,
    pub active_sequence_len: usize,
    pub next_step_index: Option<usize>,
    pub direction: Option<i8>,
    pub capture_pending: bool,
    pub hold: bool,
    pub sync: bool,
    pub active_lane_count: usize,
    pub next_step_frame: Option<u64>,
    pub next_gate_close_frame: Option<u64>,
    pub next_deadline_frame: Option<u64>,
    pub upcoming_step_period_frames: f64,
    pub frames_until_next_step: Option<u64>,
    pub step_phase: Option<f32>,
}

pub struct MidiArpeggiator {
    sample_rate: f64,
    rate: f32,
    mode: u8,
    octaves: u8,
    gate: f32,
    hold: bool,
    sync_mode: u8,
    division: usize,
    tempo: f64,
    swing: f32,
    enabled: bool,
    octave_mode: u8,
    latch_mode: u8,
    clock_source: u8,

    swing_odd: bool,
    pressed: [Note; ARP_MAX_HELD],
    latched: [Note; ARP_MAX_HELD],
    base: [Note; ARP_MAX_HELD],
    base_len: usize,
    sequence: [Note; ARP_MAX_SEQUENCE],
    sequence_len: usize,
    lanes: [Lane; ARP_MAX_LANES],
    next_lane: usize,
    step_index: usize,
    direction: i8,
    next_step: Option<f64>,
    capture_pending: bool,
    stamp: u64,
    random_state: u64,

    // Host transport PPQ grid tracking (`sync_mode == SYNC_HOST_GRID`).
    host_playing: bool,
    host_ppq: f64,
    pending_grid_step: Option<i64>,
    last_grid_step: Option<i64>,

    // Open modular CV seams (`trigger`, `select`) + CV outputs (`phase`, `step`).
    ext_trigger_connected: bool,
    ext_select_connected: bool,
    ext_select_value: f32,
    prev_trigger_high: bool,
    last_ext_trigger_frame: Option<u64>,
    last_ext_interval_frames: f64,
    last_step_norm: f32,

    // Deferred MIDI events from CV / ModMatrix / offset parameter updates (zero-alloc).
    last_known_frame: u64,
    pending_param_events: [EventKind; ARP_MAX_OUTPUT_EVENTS],
    pending_param_count: usize,
}

impl MidiArpeggiator {
    pub fn new(sample_rate: f32, rate: f32, mode: f32) -> Self {
        Self {
            sample_rate: f64::from(sample_rate),
            rate: rate.clamp(0.25, 20.0),
            mode: discrete(mode, 0.0, 8.0),
            octaves: 1,
            gate: 0.6,
            hold: false,
            sync_mode: SYNC_FREE,
            division: 4, // 1/16
            tempo: 120.0,
            swing: 0.0,
            enabled: true,
            octave_mode: OCTAVE_CYCLE,
            latch_mode: LATCH_REPLACE,
            clock_source: CLOCK_AUTO,
            swing_odd: false,
            pressed: [Note::default(); ARP_MAX_HELD],
            latched: [Note::default(); ARP_MAX_HELD],
            base: [Note::default(); ARP_MAX_HELD],
            base_len: 0,
            sequence: [Note::default(); ARP_MAX_SEQUENCE],
            sequence_len: 0,
            lanes: [Lane::default(); ARP_MAX_LANES],
            next_lane: 0,
            step_index: 0,
            direction: 1,
            next_step: None,
            capture_pending: false,
            stamp: 0,
            random_state: 0x9e37_79b9_7f4a_7c15,
            host_playing: false,
            host_ppq: 0.0,
            pending_grid_step: None,
            last_grid_step: None,
            ext_trigger_connected: false,
            ext_select_connected: false,
            ext_select_value: 0.0,
            prev_trigger_high: false,
            last_ext_trigger_frame: None,
            last_ext_interval_frames: 0.0,
            last_step_norm: 0.0,
            last_known_frame: 0,
            pending_param_events: [EventKind::AllNotesOff; ARP_MAX_OUTPUT_EVENTS],
            pending_param_count: 0,
        }
    }

    /// Clear held notes and scheduled gates, preserving parameter settings.
    pub fn reset(&mut self) {
        self.pressed.fill(Note::default());
        self.latched.fill(Note::default());
        self.base.fill(Note::default());
        self.base_len = 0;
        self.sequence.fill(Note::default());
        self.sequence_len = 0;
        self.lanes.fill(Lane::default());
        self.next_lane = 0;
        self.step_index = 0;
        self.direction = 1;
        self.swing_odd = false;
        self.next_step = None;
        self.capture_pending = false;
        self.stamp = 0;
        self.random_state = 0x9e37_79b9_7f4a_7c15;
        self.host_playing = false;
        self.host_ppq = 0.0;
        self.pending_grid_step = None;
        self.last_grid_step = None;
        self.prev_trigger_high = false;
        self.last_ext_trigger_frame = None;
        self.last_ext_interval_frames = 0.0;
        self.last_step_norm = 0.0;
        self.pending_param_count = 0;
    }

    #[inline]
    pub const fn param_may_emit_midi(id: u32) -> bool {
        matches!(id, PARAM_HOLD | PARAM_ENABLED)
    }

    #[inline]
    pub fn set_frame_hint(&mut self, now: u64) {
        self.last_known_frame = now;
    }

    /// Update a parameter without an immediate MIDI output buffer (used by CV wires,
    /// ModMatrix routes, and parameter offsets). Any resulting note-off events are queued
    /// inline with zero allocation and flushed on the next `process_control_span` or `fire_due`.
    pub fn set_parameter_deferred(&mut self, id: u32, value: f32) -> bool {
        let mut out = [EventKind::AllNotesOff; ARP_MAX_OUTPUT_EVENTS];
        let Some(count) = self.set_parameter(id, value, self.last_known_frame, &mut out) else {
            return false;
        };
        for &ev in &out[..count] {
            if self.pending_param_count < self.pending_param_events.len() {
                self.pending_param_events[self.pending_param_count] = ev;
                self.pending_param_count += 1;
            }
        }
        true
    }

    #[inline]
    pub fn external_clock_active(&self) -> bool {
        match self.clock_source {
            CLOCK_INTERNAL => false,
            CLOCK_EXTERNAL => true,
            _ => self.ext_trigger_connected,
        }
    }

    /// Update tempo from host transport (1-arg signature retained for compatibility).
    pub fn apply_host_transport(&mut self, transport: manifold_node::TransportState) {
        if self.sync_mode >= SYNC_TEMPO
            && transport.valid
            && transport.tempo_bpm.is_finite()
            && transport.tempo_bpm > 0.0
        {
            self.tempo = transport.tempo_bpm.clamp(20.0, 300.0);
        }
    }

    /// Update tempo and (when `sync == HostGrid` and DAW is playing) lock step timing
    /// directly to `transport.ppq_position` at `now`.
    pub fn apply_host_transport_at(&mut self, transport: manifold_node::TransportState, now: u64) {
        self.last_known_frame = now;
        self.apply_host_transport(transport);
        let playing = transport.valid && transport.playing && transport.ppq_position.is_finite();
        if !playing {
            self.host_playing = false;
            self.pending_grid_step = None;
            self.last_grid_step = None;
            return;
        }
        // Reset grid latch on transport start or backward seek / loop wrap.
        if !self.host_playing || transport.ppq_position < self.host_ppq - 1e-4 {
            self.last_grid_step = None;
            self.pending_grid_step = None;
        }
        self.host_playing = true;
        self.host_ppq = transport.ppq_position;

        if self.sync_mode == SYNC_HOST_GRID
            && self.enabled
            && !self.external_clock_active()
            && self.sequence_len > 0
        {
            self.schedule_next_grid_step(transport.ppq_position, now);
        }
    }

    fn schedule_next_grid_step(&mut self, ppq: f64, now: u64) {
        let div = ARP_DIVISION_BEATS[self.division.min(ARP_DIVISION_BEATS.len() - 1)];
        let half_swing = f64::from(self.swing) * 0.5;
        let step_ppq = |k: i64| -> f64 {
            let swing_offset = if (k & 1) != 0 { half_swing } else { 0.0 };
            (k as f64 + swing_offset) * div
        };
        let mut k = (ppq / div).floor() as i64 - 1;
        while step_ppq(k) < ppq - 1e-6 || self.last_grid_step == Some(k) {
            k += 1;
        }
        let delta_beats = (step_ppq(k) - ppq).max(0.0);
        let frames_per_beat = (60.0 / self.tempo.clamp(20.0, 300.0)) * self.sample_rate;
        self.next_step = Some(now as f64 + delta_beats * frames_per_beat);
        self.pending_grid_step = Some(k);
        self.swing_odd = (k & 1) != 0;
        self.capture_pending = false;
    }

    #[inline]
    fn base_step_frames(&self) -> f64 {
        if self.sync_mode >= SYNC_TEMPO {
            let beats = ARP_DIVISION_BEATS[self.division.min(ARP_DIVISION_BEATS.len() - 1)];
            let seconds = beats * 60.0 / self.tempo.clamp(20.0, 300.0);
            (seconds * self.sample_rate).max(1.0)
        } else {
            (self.sample_rate / f64::from(self.rate)).max(1.0)
        }
    }

    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        match id {
            PARAM_RATE_HZ => Some(self.rate),
            PARAM_DIRECTION => Some(self.mode as f32),
            PARAM_OCTAVES => Some(self.octaves as f32),
            PARAM_GATE => Some(self.gate),
            PARAM_HOLD => Some(f32::from(self.hold)),
            PARAM_SYNC => Some(self.sync_mode as f32),
            PARAM_DIVISION => Some(self.division as f32),
            PARAM_TEMPO => Some(self.tempo as f32),
            PARAM_SWING => Some(self.swing),
            PARAM_ENABLED => Some(f32::from(self.enabled)),
            PARAM_OCTAVE_MODE => Some(self.octave_mode as f32),
            PARAM_LATCH_MODE => Some(self.latch_mode as f32),
            PARAM_CLOCK_SOURCE => Some(self.clock_source as f32),
            _ => None,
        }
    }

    pub fn set_parameter(
        &mut self,
        id: u32,
        value: f32,
        now: u64,
        out: &mut [EventKind],
    ) -> Option<usize> {
        self.last_known_frame = now;
        if !value.is_finite() {
            return None;
        }
        let mut count = 0usize;
        match id {
            PARAM_RATE_HZ => self.rate = value.clamp(0.25, 20.0),
            PARAM_DIRECTION => self.mode = discrete(value, 0.0, 8.0),
            PARAM_OCTAVES => self.octaves = discrete(value, 1.0, 4.0),
            PARAM_GATE => self.gate = value.clamp(0.05, 1.0),
            PARAM_HOLD => {
                let hold = value.clamp(0.0, 1.0) > 0.5;
                if hold && !self.hold {
                    self.latched = self.pressed;
                }
                self.hold = hold;
                if !self.hold {
                    self.latched.fill(Note::default());
                }
            }
            PARAM_SYNC => {
                let next_sync = discrete(value, 0.0, 2.0);
                if next_sync != self.sync_mode {
                    self.sync_mode = next_sync;
                    self.last_grid_step = None;
                    self.pending_grid_step = None;
                }
            }
            PARAM_DIVISION => {
                self.division = discrete(value, 0.0, 8.0) as usize;
                self.last_grid_step = None;
            }
            PARAM_TEMPO => self.tempo = f64::from(value.clamp(20.0, 300.0)),
            PARAM_SWING => self.swing = value.clamp(0.0, 0.75),
            PARAM_ENABLED => {
                let next_enabled = value.clamp(0.0, 1.0) >= 0.5;
                if next_enabled == self.enabled {
                    return Some(0);
                }
                self.enabled = next_enabled;
                if !self.enabled {
                    // Turning OFF: flush all sounding arp lanes and stop internal timer.
                    count += self.flush_active_lanes(out);
                    self.latched.fill(Note::default());
                    self.base_len = 0;
                    self.sequence_len = 0;
                    self.next_step = None;
                    self.capture_pending = false;
                    self.pending_grid_step = None;
                    self.last_grid_step = None;
                    self.prev_trigger_high = false;
                    self.last_step_norm = 0.0;
                    return Some(count);
                }
                // Turning ON: flush any pass-through notes currently held in `pressed`,
                // then hand those held keys straight into the arpeggiator cleanly.
                for slot in &self.pressed {
                    if slot.active && count < out.len() {
                        out[count] = EventKind::NoteOff {
                            channel: slot.channel,
                            note: slot.pitch,
                        };
                        count += 1;
                    }
                }
                if self.hold {
                    self.latched = self.pressed;
                }
            }
            PARAM_OCTAVE_MODE => self.octave_mode = discrete(value, 0.0, 2.0),
            PARAM_LATCH_MODE => self.latch_mode = discrete(value, 0.0, 1.0),
            PARAM_CLOCK_SOURCE => self.clock_source = discrete(value, 0.0, 2.0),
            _ => return None,
        }
        if !self.enabled {
            return Some(count);
        }
        count += self.refresh_sequence(now, &mut out[count..]);
        if self.sync_mode == SYNC_HOST_GRID
            && self.host_playing
            && !self.external_clock_active()
            && self.sequence_len > 0
            && self.next_step.is_some()
        {
            self.schedule_next_grid_step(self.host_ppq, now);
        }
        Some(count)
    }

    pub fn handle(&mut self, event: EventKind, now: u64, out: &mut [EventKind]) -> usize {
        self.last_known_frame = now;
        if matches!(event, EventKind::Panic) {
            self.pressed.fill(Note::default());
            self.latched.fill(Note::default());
            let mut count = self.refresh_sequence(now, out);
            if count < out.len() {
                out[count] = EventKind::Panic;
                count += 1;
            }
            return count;
        }
        if !self.enabled {
            return self.handle_bypass(event, out);
        }
        match event.into_legacy_midi() {
            EventKind::NoteOn {
                channel,
                note,
                velocity: 0,
            }
            | EventKind::NoteOff { channel, note } => {
                if let Some(slot) = self
                    .pressed
                    .iter_mut()
                    .find(|slot| slot.active && slot.channel == channel && slot.pitch == note)
                {
                    slot.active = false;
                }
                self.refresh_sequence(now, out)
            }
            EventKind::NoteOn {
                channel,
                note,
                velocity,
            } => {
                let had_pressed = self.pressed.iter().any(|slot| slot.active);
                self.stamp = self.stamp.wrapping_add(1);
                let entry = Note {
                    active: true,
                    channel,
                    pitch: note,
                    velocity,
                    stamp: self.stamp,
                };
                insert_note(&mut self.pressed, entry);
                if self.hold {
                    if self.latch_mode == LATCH_REPLACE && !had_pressed {
                        self.latched.fill(Note::default());
                    }
                    insert_note(&mut self.latched, entry);
                }
                self.refresh_sequence(now, out)
            }
            EventKind::AllNotesOff => {
                self.pressed.fill(Note::default());
                self.latched.fill(Note::default());
                self.refresh_sequence(now, out)
            }
            EventKind::PitchBend { .. }
            | EventKind::ControlChange { .. }
            | EventKind::ChannelPressure { .. }
            | EventKind::PolyPressure { .. }
            | EventKind::NoteExpression { .. }
            | EventKind::Control { .. }
                if !out.is_empty() =>
            {
                out[0] = event;
                1
            }
            _ => 0,
        }
    }

    fn handle_bypass(&mut self, event: EventKind, out: &mut [EventKind]) -> usize {
        match event.into_legacy_midi() {
            EventKind::NoteOn {
                channel,
                note,
                velocity: 0,
            }
            | EventKind::NoteOff { channel, note } => {
                if let Some(slot) = self
                    .pressed
                    .iter_mut()
                    .find(|slot| slot.active && slot.channel == channel && slot.pitch == note)
                {
                    slot.active = false;
                }
            }
            EventKind::NoteOn {
                channel,
                note,
                velocity,
            } => {
                self.stamp = self.stamp.wrapping_add(1);
                insert_note(
                    &mut self.pressed,
                    Note {
                        active: true,
                        channel,
                        pitch: note,
                        velocity,
                        stamp: self.stamp,
                    },
                );
            }
            EventKind::AllNotesOff => {
                self.pressed.fill(Note::default());
                self.latched.fill(Note::default());
            }
            _ => {}
        }
        if !out.is_empty() {
            out[0] = event;
            1
        } else {
            0
        }
    }

    #[inline]
    pub fn has_active_sequence(&self) -> bool {
        self.sequence_len > 0 || self.base_len > 0
    }

    pub fn next_deadline(&self) -> Option<u64> {
        if self.pending_param_count > 0 {
            return Some(self.last_known_frame);
        }
        if !self.enabled {
            return None;
        }
        let step = if self.external_clock_active() {
            None
        } else {
            self.next_step.map(|time| time.ceil() as u64)
        };
        self.lanes
            .iter()
            .filter(|lane| lane.active)
            .map(|lane| lane.close_at)
            .chain(step)
            .min()
    }

    /// Read-only timing & active-state snapshot at `now_frame`, computed solely from
    /// existing fields with zero allocations, zero mutation, and zero behavior changes.
    pub fn timing_snapshot(&self, now_frame: u64) -> ArpTimingSnapshot {
        let next_step_frame = if self.enabled && !self.external_clock_active() {
            self.next_step.map(|time| time.ceil() as u64)
        } else {
            None
        };
        let next_gate_close_frame = self
            .lanes
            .iter()
            .filter(|lane| lane.active)
            .map(|lane| lane.close_at)
            .min();
        let next_deadline_frame = match (next_step_frame, next_gate_close_frame) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b),
            (None, None) => None,
        };
        let active_lane_count = self.lanes.iter().filter(|lane| lane.active).count();

        let (next_step_index, direction) = if self.sequence_len == 0 {
            (None, None)
        } else {
            match self.mode {
                DIR_DOWN => (Some(self.sequence_len - 1 - self.step_index), Some(-1)),
                DIR_UP_DOWN => (Some(self.step_index), Some(self.direction)),
                DIR_RANDOM => (None, None),
                DIR_UP_DOWN_REPEAT => {
                    let len = self.sequence_len;
                    let idx = if self.step_index < len {
                        self.step_index
                    } else {
                        2 * len - 1 - self.step_index
                    };
                    let dir = if self.step_index < len { 1 } else { -1 };
                    (Some(idx), Some(dir))
                }
                DIR_CONVERGE => (
                    Some(converge_index(self.step_index, self.sequence_len)),
                    Some(1),
                ),
                DIR_DIVERGE => (
                    Some(diverge_index(self.step_index, self.sequence_len)),
                    Some(1),
                ),
                DIR_CHORD => (Some(0), Some(1)),
                _ => (Some(self.step_index), Some(1)),
            }
        };

        let base_period = self.base_step_frames();
        let upcoming_swing_scale = if self.swing_odd {
            1.0 - f64::from(self.swing) * 0.5
        } else {
            1.0 + f64::from(self.swing) * 0.5
        };
        let upcoming_step_period_frames = (base_period * upcoming_swing_scale).max(1.0);
        let frames_until_next_step = next_step_frame.map(|target| target.saturating_sub(now_frame));
        let step_phase = self.compute_step_phase(now_frame, base_period);

        ArpTimingSnapshot {
            sample_rate_hz: self.sample_rate,
            active_sequence_len: self.sequence_len,
            next_step_index,
            direction,
            capture_pending: self.capture_pending,
            hold: self.hold,
            sync: self.sync_mode >= SYNC_TEMPO,
            active_lane_count,
            next_step_frame,
            next_gate_close_frame,
            next_deadline_frame,
            upcoming_step_period_frames,
            frames_until_next_step,
            step_phase,
        }
    }

    #[inline]
    fn compute_step_phase(&self, now_frame: u64, base_period: f64) -> Option<f32> {
        if !self.enabled || self.sequence_len == 0 || self.capture_pending {
            return None;
        }
        if self.external_clock_active() {
            let last = self.last_ext_trigger_frame?;
            let period = if self.last_ext_interval_frames > 0.0 {
                self.last_ext_interval_frames
            } else {
                base_period
            };
            let elapsed = now_frame.saturating_sub(last) as f64;
            return Some((elapsed / period.max(1.0)).clamp(0.0, 1.0) as f32);
        }
        let target_f = self.next_step?;
        let prev_swing_scale = if !self.swing_odd {
            1.0 - f64::from(self.swing) * 0.5
        } else {
            1.0 + f64::from(self.swing) * 0.5
        };
        let prev_period = (base_period * prev_swing_scale).max(1.0);
        let now_f = now_frame as f64;
        let remaining = target_f - now_f;
        if remaining >= 0.0 && remaining <= prev_period {
            Some(((prev_period - remaining) / prev_period).clamp(0.0, 1.0) as f32)
        } else {
            None
        }
    }

    /// Process open CV seams (`trigger`, `select`) and write control outputs (`phase`, `step`).
    ///
    /// Emits any sample-accurate MIDI events triggered by rising edges on `trigger` into
    /// `midi_out` as `(output_port = 0, sample_offset, EventKind)` tuples.
    #[allow(clippy::too_many_arguments)]
    pub fn process_control_span(
        &mut self,
        frames: usize,
        span_start: u64,
        trigger: Option<&[f32]>,
        select: Option<&[f32]>,
        phase_out: &mut [f32],
        step_out: &mut [f32],
        midi_out: &mut [(usize, usize, EventKind)],
    ) -> usize {
        self.last_known_frame = span_start;
        self.ext_trigger_connected = trigger.is_some();
        self.ext_select_connected = select.is_some();
        let ext_clock = self.external_clock_active();
        let base_period = self.base_step_frames();
        let mut midi_count = 0usize;
        if self.pending_param_count > 0 {
            for &ev in &self.pending_param_events[..self.pending_param_count] {
                if midi_count < midi_out.len() {
                    midi_out[midi_count] = (0, 0, ev);
                    midi_count += 1;
                }
            }
            self.pending_param_count = 0;
        }

        for frame in 0..frames {
            if let Some(sel_buf) = select {
                let s = sel_buf[frame];
                if s.is_finite() {
                    self.ext_select_value = s.clamp(0.0, 1.0);
                }
            }
            if let Some(trig_buf) = trigger {
                if self.enabled {
                    let high = trig_buf[frame] >= 0.5;
                    if high && !self.prev_trigger_high && ext_clock && self.sequence_len > 0 {
                        let now = span_start.saturating_add(frame as u64);
                        if let Some(prev) = self.last_ext_trigger_frame {
                            let diff = now.saturating_sub(prev) as f64;
                            if diff >= 1.0 && diff <= self.sample_rate * 4.0 {
                                self.last_ext_interval_frames = diff;
                            }
                        }
                        self.last_ext_trigger_frame = Some(now);
                        let gate_period = if self.last_ext_interval_frames > 0.0 {
                            self.last_ext_interval_frames
                        } else {
                            base_period
                        };
                        let mut tmp = [EventKind::AllNotesOff; ARP_MAX_OUTPUT_EVENTS];
                        let emitted = self.fire_step_events(now, gate_period, &mut tmp);
                        for &ev in &tmp[..emitted] {
                            if midi_count < midi_out.len() {
                                midi_out[midi_count] = (0, frame, ev);
                                midi_count += 1;
                            }
                        }
                    }
                    self.prev_trigger_high = high;
                } else {
                    self.prev_trigger_high = false;
                }
            } else {
                self.prev_trigger_high = false;
            }
            let now = span_start.saturating_add(frame as u64);
            phase_out[frame] = self.compute_step_phase(now, base_period).unwrap_or(0.0);
            step_out[frame] = if self.enabled && self.sequence_len > 0 {
                self.last_step_norm
            } else {
                0.0
            };
        }
        self.last_known_frame = span_start.saturating_add(frames as u64);
        midi_count
    }

    pub fn fire_due(&mut self, now: u64, out: &mut [EventKind]) -> usize {
        self.last_known_frame = now;
        let mut count = 0;
        if self.pending_param_count > 0 {
            for &ev in &self.pending_param_events[..self.pending_param_count] {
                if count < out.len() {
                    out[count] = ev;
                    count += 1;
                }
            }
            self.pending_param_count = 0;
        }
        if !self.enabled {
            return count;
        }
        for lane in &mut self.lanes {
            if lane.active && lane.close_at <= now {
                if count < out.len() {
                    out[count] = EventKind::NoteOff {
                        channel: lane.channel,
                        note: lane.pitch,
                    };
                    count += 1;
                }
                lane.active = false;
            }
        }
        if !self.external_clock_active()
            && self.next_step.is_some_and(|time| time.ceil() as u64 <= now)
            && self.sequence_len > 0
        {
            self.capture_pending = false;
            let base_period = self.base_step_frames();
            let swing_scale = if self.swing_odd {
                1.0 - f64::from(self.swing) * 0.5
            } else {
                1.0 + f64::from(self.swing) * 0.5
            };
            let period = (base_period * swing_scale).max(1.0);
            self.swing_odd = !self.swing_odd;
            count += self.fire_step_events(now, period, &mut out[count..]);
            if self.sync_mode == SYNC_HOST_GRID && self.host_playing {
                if let Some(k) = self.pending_grid_step {
                    self.last_grid_step = Some(k);
                    let next_k = k + 1;
                    self.pending_grid_step = Some(next_k);
                    self.swing_odd = (next_k & 1) != 0;
                    let div = ARP_DIVISION_BEATS[self.division.min(ARP_DIVISION_BEATS.len() - 1)];
                    let half_swing = f64::from(self.swing) * 0.5;
                    let step_ppq_curr =
                        (k as f64 + if (k & 1) != 0 { half_swing } else { 0.0 }) * div;
                    let step_ppq_next =
                        (next_k as f64 + if (next_k & 1) != 0 { half_swing } else { 0.0 }) * div;
                    let frames_per_beat = (60.0 / self.tempo.clamp(20.0, 300.0)) * self.sample_rate;
                    self.next_step = self
                        .next_step
                        .map(|t| t + (step_ppq_next - step_ppq_curr) * frames_per_beat);
                } else {
                    self.next_step = self.next_step.map(|time| time + period);
                }
            } else {
                self.next_step = self.next_step.map(|time| time + period);
            }
        }
        count
    }

    fn fire_step_events(&mut self, now: u64, period: f64, out: &mut [EventKind]) -> usize {
        let gate_frames = (period * f64::from(self.gate)).round().max(1.0) as u64;
        let mut count = 0usize;

        if self.mode == DIR_CHORD {
            let octs = usize::from(self.octaves.max(1));
            if self.octave_mode == OCTAVE_STACK {
                self.last_step_norm = 1.0;
                for oct in 0..octs {
                    for i in 0..self.base_len {
                        let mut entry = self.base[i];
                        entry.pitch = entry.pitch.saturating_add((oct * 12) as u8).min(127);
                        count += self.emit_lane_note(entry, now, gate_frames, &mut out[count..]);
                    }
                }
            } else {
                let oct = if self.ext_select_connected {
                    ((self.ext_select_value * octs as f32).floor() as usize).min(octs - 1)
                } else {
                    let chosen = self.step_index % octs;
                    self.step_index = (chosen + 1) % octs;
                    chosen
                };
                self.last_step_norm = if octs > 1 {
                    oct as f32 / (octs - 1) as f32
                } else {
                    1.0
                };
                for i in 0..self.base_len {
                    let mut entry = self.base[i];
                    entry.pitch = entry.pitch.saturating_add((oct * 12) as u8).min(127);
                    count += self.emit_lane_note(entry, now, gate_frames, &mut out[count..]);
                }
            }
            return count;
        }

        let (entry, chosen_idx) = self.choose_step();
        let len = self.sequence_len;
        self.last_step_norm = if len > 1 {
            chosen_idx as f32 / (len - 1) as f32
        } else {
            1.0
        };

        if self.octave_mode == OCTAVE_STACK {
            let octs = usize::from(self.octaves.max(1));
            let mut prev_pitch: Option<u8> = None;
            for oct in 0..octs {
                let pitch = entry.pitch.saturating_add((oct * 12) as u8).min(127);
                if prev_pitch == Some(pitch) {
                    continue;
                }
                prev_pitch = Some(pitch);
                let stacked = Note { pitch, ..entry };
                count += self.emit_lane_note(stacked, now, gate_frames, &mut out[count..]);
            }
        } else {
            count += self.emit_lane_note(entry, now, gate_frames, &mut out[count..]);
        }
        count
    }

    fn emit_lane_note(
        &mut self,
        entry: Note,
        now: u64,
        gate_frames: u64,
        out: &mut [EventKind],
    ) -> usize {
        let mut count = 0usize;
        let lane_index = (0..ARP_MAX_LANES)
            .map(|offset| (self.next_lane + offset) % ARP_MAX_LANES)
            .find(|&index| !self.lanes[index].active)
            .unwrap_or(self.next_lane);
        let lane = &mut self.lanes[lane_index];
        if lane.active && count < out.len() {
            out[count] = EventKind::NoteOff {
                channel: lane.channel,
                note: lane.pitch,
            };
            count += 1;
        }
        *lane = Lane {
            active: true,
            channel: entry.channel,
            pitch: entry.pitch,
            close_at: now.saturating_add(gate_frames),
        };
        if count < out.len() {
            out[count] = EventKind::NoteOn {
                channel: entry.channel,
                note: entry.pitch,
                velocity: entry.velocity,
            };
            count += 1;
        }
        self.next_lane = (lane_index + 1) % ARP_MAX_LANES;
        count
    }

    fn flush_active_lanes(&mut self, out: &mut [EventKind]) -> usize {
        let mut count = 0usize;
        for lane in &mut self.lanes {
            if lane.active {
                if count < out.len() {
                    out[count] = EventKind::NoteOff {
                        channel: lane.channel,
                        note: lane.pitch,
                    };
                    count += 1;
                }
                lane.active = false;
            }
        }
        count
    }

    fn choose_step(&mut self) -> (Note, usize) {
        let len = self.sequence_len;
        if self.ext_select_connected {
            let idx = ((self.ext_select_value * len as f32).floor() as usize).min(len - 1);
            return (self.sequence[idx], idx);
        }
        let index = match self.mode {
            DIR_DOWN => {
                let index = len - 1 - self.step_index;
                self.step_index = (self.step_index + 1) % len;
                index
            }
            DIR_UP_DOWN => {
                let index = self.step_index;
                if len > 1 {
                    if self.direction > 0 && self.step_index + 1 == len {
                        self.direction = -1;
                    } else if self.direction < 0 && self.step_index == 0 {
                        self.direction = 1;
                    }
                    self.step_index = self
                        .step_index
                        .wrapping_add_signed(isize::from(self.direction));
                }
                index
            }
            DIR_RANDOM => {
                self.random_state ^= self.random_state << 13;
                self.random_state ^= self.random_state >> 7;
                self.random_state ^= self.random_state << 17;
                (self.random_state as usize) % len
            }
            DIR_UP_DOWN_REPEAT => {
                let cycle = len * 2;
                let pos = self.step_index % cycle;
                let index = if pos < len { pos } else { cycle - 1 - pos };
                self.step_index = (pos + 1) % cycle;
                index
            }
            DIR_CONVERGE => {
                let index = converge_index(self.step_index, len);
                self.step_index = (self.step_index + 1) % len;
                index
            }
            DIR_DIVERGE => {
                let index = diverge_index(self.step_index, len);
                self.step_index = (self.step_index + 1) % len;
                index
            }
            _ => {
                // DIR_UP, DIR_ORDER (base already sorted by stamp)
                let index = self.step_index;
                self.step_index = (self.step_index + 1) % len;
                index
            }
        };
        (self.sequence[index], index)
    }

    fn refresh_sequence(&mut self, now: u64, out: &mut [EventKind]) -> usize {
        let source = if self.hold {
            &self.latched
        } else {
            &self.pressed
        };
        let mut base = [Note::default(); ARP_MAX_HELD];
        let mut len = 0;
        for &entry in source.iter().filter(|entry| entry.active) {
            if let Some(existing) = base[..len]
                .iter_mut()
                .find(|note| note.pitch == entry.pitch)
            {
                if entry.stamp > existing.stamp {
                    *existing = entry;
                }
            } else if len < ARP_MAX_HELD {
                base[len] = entry;
                len += 1;
            }
        }
        if self.mode == DIR_ORDER {
            base[..len].sort_unstable_by_key(|note| note.stamp);
        } else {
            base[..len].sort_unstable_by_key(|note| (note.pitch, note.stamp));
        }

        let mut expanded = [Note::default(); ARP_MAX_SEQUENCE];
        let mut expanded_len = 0;
        let octs = self.octaves.max(1);
        if self.mode != DIR_CHORD && self.octave_mode == OCTAVE_STACK {
            for &entry in &base[..len] {
                expanded[expanded_len] = entry;
                expanded_len += 1;
            }
        } else if self.mode != DIR_CHORD && self.octave_mode == OCTAVE_INTERLEAVE {
            for &entry in &base[..len] {
                for octave in 0..octs {
                    expanded[expanded_len] = Note {
                        pitch: entry.pitch.saturating_add(octave * 12).min(127),
                        ..entry
                    };
                    expanded_len += 1;
                }
            }
        } else {
            for octave in 0..octs {
                for &entry in &base[..len] {
                    expanded[expanded_len] = Note {
                        pitch: entry.pitch.saturating_add(octave * 12).min(127),
                        ..entry
                    };
                    expanded_len += 1;
                }
            }
        }

        if len == self.base_len
            && base[..len] == self.base[..self.base_len]
            && expanded_len == self.sequence_len
            && expanded[..expanded_len] == self.sequence[..self.sequence_len]
        {
            return 0;
        }
        let was_empty = self.sequence_len == 0;
        self.base = base;
        self.base_len = len;
        self.sequence = expanded;
        self.sequence_len = expanded_len;
        self.step_index = 0;
        self.direction = 1;
        if expanded_len == 0 {
            self.next_step = None;
            self.capture_pending = false;
            self.pending_grid_step = None;
            self.last_step_norm = 0.0;
            self.flush_active_lanes(out)
        } else {
            if was_empty {
                if self.sync_mode == SYNC_HOST_GRID && self.host_playing {
                    self.schedule_next_grid_step(self.host_ppq, now);
                } else {
                    self.capture_pending = true;
                    self.next_step = Some((now + (self.sample_rate * 0.03).ceil() as u64) as f64);
                }
            } else if !self.capture_pending {
                self.next_step = Some(self.next_step.unwrap_or(now as f64).max(now as f64));
            }
            0
        }
    }
}

#[inline]
fn converge_index(step: usize, len: usize) -> usize {
    let s = step % len;
    if s.is_multiple_of(2) {
        s / 2
    } else {
        len - 1 - (s / 2)
    }
}

#[inline]
fn diverge_index(step: usize, len: usize) -> usize {
    let r = len - 1 - (step % len);
    if r.is_multiple_of(2) {
        r / 2
    } else {
        len - 1 - (r / 2)
    }
}

fn discrete(value: f32, lo: f32, hi: f32) -> u8 {
    value.clamp(lo, hi).floor() as u8
}

fn insert_note(notes: &mut [Note; ARP_MAX_HELD], note: Note) {
    let index = notes
        .iter()
        .position(|slot| slot.active && slot.channel == note.channel && slot.pitch == note.pitch)
        .or_else(|| notes.iter().position(|slot| !slot.active))
        .unwrap_or_else(|| {
            notes
                .iter()
                .enumerate()
                .min_by_key(|(_, slot)| slot.stamp)
                .map(|(idx, _)| idx)
                .unwrap_or(0)
        });
    notes[index] = note;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::midi_note_router::MAX_OUTPUT_EVENTS;

    fn notes_for_mode(mode: f32) -> Vec<u8> {
        let mut arp = MidiArpeggiator::new(48_000.0, 8.0, mode);
        let mut out = [EventKind::AllNotesOff; MAX_OUTPUT_EVENTS];
        arp.set_parameter(2, 2.0, 0, &mut out);
        arp.handle(
            EventKind::NoteOn {
                channel: 0,
                note: 60,
                velocity: 90,
            },
            0,
            &mut out,
        );
        arp.handle(
            EventKind::NoteOn {
                channel: 0,
                note: 64,
                velocity: 100,
            },
            480,
            &mut out,
        );
        [1440, 7440, 13440, 19440, 25440]
            .into_iter()
            .map(|frame| {
                let count = arp.fire_due(frame, &mut out);
                out[..count]
                    .iter()
                    .find_map(|event| match event {
                        EventKind::NoteOn { note, .. } => Some(*note),
                        _ => None,
                    })
                    .unwrap()
            })
            .collect()
    }

    #[test]
    fn captures_chord_then_steps_and_closes_gate_at_sample_deadlines() {
        let mut arp = MidiArpeggiator::new(48_000.0, 8.0, 0.0);
        let mut out = [EventKind::AllNotesOff; MAX_OUTPUT_EVENTS];
        assert_eq!(
            arp.handle(
                EventKind::NoteOn {
                    channel: 0,
                    note: 60,
                    velocity: 90
                },
                0,
                &mut out
            ),
            0
        );
        assert_eq!(arp.next_deadline(), Some(1440));
        assert_eq!(
            arp.handle(
                EventKind::NoteOn {
                    channel: 0,
                    note: 64,
                    velocity: 100
                },
                480,
                &mut out
            ),
            0
        );
        assert_eq!(arp.next_deadline(), Some(1440));
        assert_eq!(arp.fire_due(1440, &mut out), 1);
        assert_eq!(
            out[0],
            EventKind::NoteOn {
                channel: 0,
                note: 60,
                velocity: 90
            }
        );
        assert_eq!(arp.next_deadline(), Some(5040));
        assert_eq!(arp.fire_due(5040, &mut out), 1);
        assert_eq!(
            out[0],
            EventKind::NoteOff {
                channel: 0,
                note: 60
            }
        );
        assert_eq!(arp.next_deadline(), Some(7440));
        assert_eq!(arp.fire_due(7440, &mut out), 1);
        assert_eq!(
            out[0],
            EventKind::NoteOn {
                channel: 0,
                note: 64,
                velocity: 100
            }
        );
    }

    #[test]
    fn modes_and_octaves_follow_sorted_legacy_sequence() {
        assert_eq!(notes_for_mode(0.0), [60, 64, 72, 76, 60]);
        assert_eq!(notes_for_mode(1.0), [76, 72, 64, 60, 76]);
        assert_eq!(notes_for_mode(2.0), [60, 64, 72, 76, 72]);
        assert_eq!(notes_for_mode(2.9), notes_for_mode(2.0));
    }

    #[test]
    fn hold_latches_released_key_until_switched_off() {
        let mut arp = MidiArpeggiator::new(48_000.0, 8.0, 0.0);
        let mut out = [EventKind::AllNotesOff; MAX_OUTPUT_EVENTS];
        assert_eq!(arp.set_parameter(4, 1.0, 0, &mut out), Some(0));
        arp.handle(
            EventKind::NoteOn {
                channel: 2,
                note: 67,
                velocity: 80,
            },
            0,
            &mut out,
        );
        arp.handle(
            EventKind::NoteOff {
                channel: 2,
                note: 67,
            },
            600,
            &mut out,
        );
        assert_eq!(arp.next_deadline(), Some(1440));
        assert_eq!(arp.fire_due(1440, &mut out), 1);
        assert_eq!(
            out[0],
            EventKind::NoteOn {
                channel: 2,
                note: 67,
                velocity: 80
            }
        );
        assert_eq!(arp.set_parameter(4, 0.0, 2000, &mut out), Some(1));
        assert_eq!(
            out[0],
            EventKind::NoteOff {
                channel: 2,
                note: 67
            }
        );
        assert_eq!(arp.next_deadline(), None);
    }

    #[test]
    fn enabling_hold_captures_keys_already_pressed() {
        let mut arp = MidiArpeggiator::new(48_000.0, 8.0, 0.0);
        let mut out = [EventKind::AllNotesOff; MAX_OUTPUT_EVENTS];
        arp.handle(
            EventKind::NoteOn {
                channel: 0,
                note: 60,
                velocity: 100,
            },
            0,
            &mut out,
        );
        assert_eq!(arp.set_parameter(4, 1.0, 100, &mut out), Some(0));
        arp.handle(
            EventKind::NoteOff {
                channel: 0,
                note: 60,
            },
            200,
            &mut out,
        );
        assert_eq!(arp.next_deadline(), Some(1440));
        assert_eq!(arp.fire_due(1440, &mut out), 1);
        assert_eq!(
            out[0],
            EventKind::NoteOn {
                channel: 0,
                note: 60,
                velocity: 100,
            }
        );
    }

    #[test]
    fn tempo_sync_and_swing_follow_host_transport_with_exact_two_step_period() {
        let mut arp = MidiArpeggiator::new(1000.0, 8.0, 0.0);
        let mut out = [EventKind::AllNotesOff; MAX_OUTPUT_EVENTS];
        assert!(arp.set_parameter(5, 1.0, 0, &mut out).is_some()); // sync = Tempo
        assert!(arp.set_parameter(6, 2.0, 0, &mut out).is_some()); // 1/4 note
        assert!(arp.set_parameter(8, 0.5, 0, &mut out).is_some()); // swing 0.5
        arp.apply_host_transport(manifold_node::TransportState {
            valid: true,
            playing: true,
            tempo_bpm: 120.0,
            ppq_position: 0.0,
            bar_start_ppq: 0.0,
            time_sig_num: 4,
            time_sig_den: 4,
        });
        arp.handle(
            EventKind::NoteOn {
                channel: 0,
                note: 60,
                velocity: 100,
            },
            0,
            &mut out,
        );
        let t0 = arp.next_deadline().expect("scheduled initial step");
        assert_eq!(arp.fire_due(t0, &mut out), 1);
        assert_eq!(arp.next_step.map(|t| t.round() as u64), Some(t0 + 625));
        assert!(arp.fire_due(t0 + 625, &mut out) >= 1);
        assert_eq!(arp.next_step.map(|t| t.round() as u64), Some(t0 + 1000));
    }

    #[test]
    fn orthogonal_modes_order_chord_octave_modes_and_latch_modes() {
        let mut out = [EventKind::AllNotesOff; ARP_MAX_OUTPUT_EVENTS];

        // 1. Order (4) preserves press order (67, 60, 64) + Interleave octave mode (1)
        let mut arp = MidiArpeggiator::new(48_000.0, 8.0, f32::from(DIR_ORDER));
        arp.set_parameter(PARAM_OCTAVES, 2.0, 0, &mut out);
        arp.set_parameter(PARAM_OCTAVE_MODE, f32::from(OCTAVE_INTERLEAVE), 0, &mut out);
        for (i, pitch) in [67u8, 60, 64].into_iter().enumerate() {
            arp.handle(
                EventKind::NoteOn {
                    channel: 0,
                    note: pitch,
                    velocity: 100,
                },
                i as u64 * 100,
                &mut out,
            );
        }
        let mut played = Vec::new();
        for step in 0..6 {
            let t = 1440 + step * 6000;
            let n = arp.fire_due(t, &mut out);
            for &ev in &out[..n] {
                if let EventKind::NoteOn { note, .. } = ev {
                    played.push(note);
                }
            }
        }
        assert_eq!(played, vec![67, 79, 60, 72, 64, 76]);

        // 2. Chord (8) + Octave Cycle (0) vs Octave Stack (2)
        let mut chord_cycle = MidiArpeggiator::new(48_000.0, 8.0, f32::from(DIR_CHORD));
        chord_cycle.set_parameter(PARAM_OCTAVES, 2.0, 0, &mut out);
        chord_cycle.set_parameter(PARAM_OCTAVE_MODE, f32::from(OCTAVE_CYCLE), 0, &mut out);
        for pitch in [60u8, 64, 67] {
            chord_cycle.handle(
                EventKind::NoteOn {
                    channel: 0,
                    note: pitch,
                    velocity: 90,
                },
                0,
                &mut out,
            );
        }
        let n0 = chord_cycle.fire_due(1440, &mut out);
        let hit0: Vec<u8> = out[..n0]
            .iter()
            .filter_map(|e| match e {
                EventKind::NoteOn { note, .. } => Some(*note),
                _ => None,
            })
            .collect();
        let n1 = chord_cycle.fire_due(7440, &mut out);
        let hit1: Vec<u8> = out[..n1]
            .iter()
            .filter_map(|e| match e {
                EventKind::NoteOn { note, .. } => Some(*note),
                _ => None,
            })
            .collect();
        assert_eq!(hit0, vec![60, 64, 67]);
        assert_eq!(hit1, vec![72, 76, 79]);

        // Switch orthogonally to Octave Stack -> single hit plays all 6 notes!
        chord_cycle.set_parameter(PARAM_OCTAVE_MODE, f32::from(OCTAVE_STACK), 8000, &mut out);
        let n2 = chord_cycle.fire_due(13440, &mut out);
        let hit2: Vec<u8> = out[..n2]
            .iter()
            .filter_map(|e| match e {
                EventKind::NoteOn { note, .. } => Some(*note),
                _ => None,
            })
            .collect();
        assert_eq!(hit2, vec![60, 64, 67, 72, 76, 79]);

        // 3. Latch Replace (0) vs Accumulate (1)
        let mut latch = MidiArpeggiator::new(48_000.0, 8.0, f32::from(DIR_UP));
        latch.set_parameter(PARAM_HOLD, 1.0, 0, &mut out);
        latch.set_parameter(PARAM_LATCH_MODE, f32::from(LATCH_REPLACE), 0, &mut out);
        latch.handle(
            EventKind::NoteOn {
                channel: 0,
                note: 60,
                velocity: 100,
            },
            0,
            &mut out,
        );
        latch.handle(
            EventKind::NoteOff {
                channel: 0,
                note: 60,
            },
            100,
            &mut out,
        );
        // Pressing new key after full release replaces C with G
        latch.handle(
            EventKind::NoteOn {
                channel: 0,
                note: 67,
                velocity: 100,
            },
            200,
            &mut out,
        );
        assert_eq!(latch.timing_snapshot(200).active_sequence_len, 1);
        let n = latch.fire_due(1440, &mut out);
        assert!(out[..n].contains(&EventKind::NoteOn {
            channel: 0,
            note: 67,
            velocity: 100
        }));

        // Switch to Accumulate -> releasing G and pressing E keeps both G and E!
        latch.set_parameter(
            PARAM_LATCH_MODE,
            f32::from(LATCH_ACCUMULATE),
            1500,
            &mut out,
        );
        latch.handle(
            EventKind::NoteOff {
                channel: 0,
                note: 67,
            },
            1600,
            &mut out,
        );
        latch.handle(
            EventKind::NoteOn {
                channel: 0,
                note: 64,
                velocity: 100,
            },
            1700,
            &mut out,
        );
        assert_eq!(latch.timing_snapshot(1700).active_sequence_len, 2);
    }

    #[test]
    fn bypass_transitions_emit_clean_note_offs_with_zero_stuck_notes() {
        let mut arp = MidiArpeggiator::new(48_000.0, 8.0, 0.0);
        let mut out = [EventKind::AllNotesOff; ARP_MAX_OUTPUT_EVENTS];
        arp.handle(
            EventKind::NoteOn {
                channel: 0,
                note: 60,
                velocity: 100,
            },
            0,
            &mut out,
        );
        assert_eq!(arp.fire_due(1440, &mut out), 1);
        // Disable mid-gate -> flushes sounding arp lane with NoteOff(60)
        let flushed = arp
            .set_parameter(PARAM_ENABLED, 0.0, 2000, &mut out)
            .unwrap();
        assert_eq!(flushed, 1);
        assert_eq!(
            out[0],
            EventKind::NoteOff {
                channel: 0,
                note: 60
            }
        );
        assert_eq!(arp.next_deadline(), None);

        // While bypassed, incoming notes pass straight through
        let pass_on = arp.handle(
            EventKind::NoteOn {
                channel: 0,
                note: 64,
                velocity: 110,
            },
            2500,
            &mut out,
        );
        assert_eq!(pass_on, 1);
        assert_eq!(
            out[0],
            EventKind::NoteOn {
                channel: 0,
                note: 64,
                velocity: 110
            }
        );

        // Re-enabling flushes pass-through held notes (60, 64) cleanly and starts arpeggiating them
        let re_enabled = arp
            .set_parameter(PARAM_ENABLED, 1.0, 3000, &mut out)
            .unwrap();
        assert_eq!(re_enabled, 2);
        assert!(out[..re_enabled].contains(&EventKind::NoteOff {
            channel: 0,
            note: 60
        }));
        assert!(out[..re_enabled].contains(&EventKind::NoteOff {
            channel: 0,
            note: 64
        }));
        assert!(arp.next_deadline().is_some());
    }

    #[test]
    fn external_trigger_and_select_cv_drive_arp_without_internal_clock() {
        let mut arp = MidiArpeggiator::new(1000.0, 8.0, 0.0);
        let mut out = [EventKind::AllNotesOff; ARP_MAX_OUTPUT_EVENTS];
        for pitch in [60u8, 64, 67, 72] {
            arp.handle(
                EventKind::NoteOn {
                    channel: 0,
                    note: pitch,
                    velocity: 100,
                },
                0,
                &mut out,
            );
        }
        // Patch trigger rising edges at samples 10 and 60, select = 0.8 (note 72) then 0.3 (note 64)
        let mut trig = [0.0f32; 100];
        trig[10] = 1.0;
        trig[60] = 1.0;
        let mut sel = [0.0f32; 100];
        for s in &mut sel[..50] {
            *s = 0.8;
        }
        for s in &mut sel[50..] {
            *s = 0.3;
        }
        let mut phase = [0.0f32; 100];
        let mut step = [0.0f32; 100];
        let mut midi_out = [(0usize, 0usize, EventKind::AllNotesOff); 64];
        let emitted = arp.process_control_span(
            100,
            0,
            Some(&trig),
            Some(&sel),
            &mut phase,
            &mut step,
            &mut midi_out,
        );
        assert_eq!(emitted, 2);
        assert_eq!(
            midi_out[0],
            (
                0,
                10,
                EventKind::NoteOn {
                    channel: 0,
                    note: 72,
                    velocity: 100
                }
            )
        );
        assert_eq!(
            midi_out[1],
            (
                0,
                60,
                EventKind::NoteOn {
                    channel: 0,
                    note: 64,
                    velocity: 100
                }
            )
        );
        assert!(step[10] > 0.9);
        assert!((step[60] - (1.0 / 3.0)).abs() < 0.01);
    }

    #[test]
    fn host_grid_sync_locks_steps_to_ppq_and_handles_loop_seek() {
        // 1 kHz, 120 BPM => 500 frames/beat; 1/4 note (div 2) => 500 frames/step.
        let mut arp = MidiArpeggiator::new(1000.0, 8.0, 0.0);
        let mut out = [EventKind::AllNotesOff; ARP_MAX_OUTPUT_EVENTS];
        arp.set_parameter(PARAM_SYNC, f32::from(SYNC_HOST_GRID), 0, &mut out);
        arp.set_parameter(PARAM_DIVISION, 2.0, 0, &mut out);
        arp.apply_host_transport_at(
            manifold_node::TransportState {
                valid: true,
                playing: true,
                tempo_bpm: 120.0,
                ppq_position: 0.5, // halfway through beat 0 -> next beat 1.0 is 250 frames away!
                bar_start_ppq: 0.0,
                time_sig_num: 4,
                time_sig_den: 4,
            },
            0,
        );
        arp.handle(
            EventKind::NoteOn {
                channel: 0,
                note: 60,
                velocity: 100,
            },
            0,
            &mut out,
        );
        // Locked directly to PPQ beat 1.0 at frame 250 (no 30 ms lag!)
        assert_eq!(arp.next_deadline(), Some(250));
        assert_eq!(arp.fire_due(250, &mut out), 1);

        // Simulate DAW loop wrap back to PPQ 0.0 at frame 500 -> fires beat 0 immediately at 500
        arp.apply_host_transport_at(
            manifold_node::TransportState {
                valid: true,
                playing: true,
                tempo_bpm: 120.0,
                ppq_position: 0.0,
                bar_start_ppq: 0.0,
                time_sig_num: 4,
                time_sig_den: 4,
            },
            500,
        );
        assert_eq!(arp.next_deadline(), Some(500));
    }

    #[test]
    fn holds_32_notes_without_dropping_or_allocating() {
        let mut arp = MidiArpeggiator::new(48_000.0, 8.0, f32::from(DIR_UP));
        let mut out = [EventKind::AllNotesOff; ARP_MAX_OUTPUT_EVENTS];
        for i in 0..32u8 {
            arp.handle(
                EventKind::NoteOn {
                    channel: 0,
                    note: 36 + i,
                    velocity: 100,
                },
                0,
                &mut out,
            );
        }
        assert_eq!(arp.timing_snapshot(0).active_sequence_len, 32);
    }
}
