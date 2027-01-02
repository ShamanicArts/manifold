//! Polyphonic note ownership as a graph primitive: MIDI in, one gate / note /
//! pitch / velocity control lane per voice out. The steal rule is the
//! original Main VoiceManager's: a free slot, else the quietest releasing
//! slot, else the oldest. Envelope levels fed back on the `level` inputs let
//! the allocator see releases; an unplugged level treats note-off as free.

use crate::events::EventKind;

/// Polyphonic allocation (default).
pub const VOICE_MODE_POLY: u8 = 0;
/// Monophonic last-note-priority allocation with envelope retrigger on every note change.
pub const VOICE_MODE_MONO: u8 = 1;
/// Monophonic last-note-priority allocation with legato pitch glide (no envelope retrigger while held).
pub const VOICE_MODE_LEGATO: u8 = 2;

const MONO_STACK_CAPACITY: usize = 32;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct MonoStackEntry {
    channel: u8,
    note: u8,
    velocity: f32,
    note_id: Option<i32>,
    sustained: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct VoiceLane {
    pub active: bool,
    pub gate: bool,
    /// True when the key was released while CC 64 sustain pedal was held.
    pub sustained: bool,
    /// One-shot 1-sample gate dip flag for `Mono` retrigger while `gate` is already high.
    pub retrigger_pending: bool,
    pub channel: u8,
    pub note: u8,
    /// Optional occurrence ID from `EventKind::NoteOnId` for polyphonic
    /// same-channel/same-pitch note ownership.
    pub note_id: Option<i32>,
    pub velocity: f32,
    /// Per-note tuning offset in semitones from CLAP/VST3/MPE NoteExpression.
    pub note_tuning_semitones: f64,
    /// Per-note pressure (`0..=1`) from PolyPressure, MPE ChannelPressure, or NoteExpression.
    pub note_pressure: f32,
    /// Per-note timbre / Y-axis slide (`0..=1`) from MPE CC74 or NoteExpression::BRIGHTNESS.
    pub note_slide: f32,
    /// Smoothed semitone value for portamento/glide when `glideMs > 0`.
    pub glide_note: f64,
    /// True once this lane has received at least one note since reset.
    pub glide_initialized: bool,
    /// Latest fed-back envelope level, or `None` when the port is unplugged.
    pub level: Option<f32>,
    pub stamp: u64,
}

impl VoiceLane {
    fn releasing(&self) -> bool {
        self.active && !self.gate
    }
}

pub struct VoiceAllocator {
    lanes: Vec<VoiceLane>,
    bend_ratio: [f64; 16],
    channel_slide: [f32; 16],
    channel_pressure: [f32; 16],
    sustain_pedal: [bool; 16],
    bend_range: f32,
    /// 0 = Off (standard MIDI), 1 = MPE Lower Zone (master ch 0, members 1..=15),
    /// 2 = MPE Upper Zone (master ch 15, members 0..=14).
    mpe_mode: u8,
    /// Per-note member channel bend range in semitones when `mpe_mode != 0`.
    mpe_bend_range: f32,
    /// Allocation mode: `0 = Poly`, `1 = Mono` (retrigger), `2 = Legato` (glide without retrigger).
    voice_mode: u8,
    /// Portamento / glide time constant in milliseconds (`0..=1000`, default `0` = instant step).
    glide_ms: f32,
    /// Fixed-capacity zero-alloc last-note-priority held stack used in `Mono` / `Legato` modes.
    mono_stack: [MonoStackEntry; MONO_STACK_CAPACITY],
    mono_stack_len: usize,
    /// RT-safe overload degradation tier (`0` = normal, `1` = soft degrade, `2` = shedding).
    overload_tier: u8,
    stamp: u64,
}

impl VoiceAllocator {
    pub fn new(voices: usize) -> Self {
        Self {
            lanes: vec![VoiceLane::default(); voices.max(1)],
            bend_ratio: [1.0; 16],
            channel_slide: [0.0; 16],
            channel_pressure: [0.0; 16],
            sustain_pedal: [false; 16],
            bend_range: 2.0,
            mpe_mode: 0,
            mpe_bend_range: 48.0,
            voice_mode: VOICE_MODE_POLY,
            glide_ms: 0.0,
            mono_stack: [MonoStackEntry::default(); MONO_STACK_CAPACITY],
            mono_stack_len: 0,
            overload_tier: 0,
            stamp: 0,
        }
    }

    /// Current voice allocation mode (`0 = Poly`, `1 = Mono`, `2 = Legato`).
    #[inline]
    pub fn voice_mode(&self) -> u8 {
        self.voice_mode
    }

    /// Consume any pending 1-sample gate retrigger pulse on `voice`. Zero allocations.
    #[inline]
    pub fn take_retrigger(&mut self, voice: usize) -> bool {
        let Some(lane) = self.lanes.get_mut(voice) else {
            return false;
        };
        let pending = lane.retrigger_pending;
        lane.retrigger_pending = false;
        pending
    }

    fn push_mono_stack(&mut self, entry: MonoStackEntry) {
        // Remove any existing occurrence of the same note (or note_id) so it moves to top.
        let mut write = 0usize;
        for read in 0..self.mono_stack_len {
            let cur = self.mono_stack[read];
            let dup = if entry.note_id.is_some() && cur.note_id.is_some() {
                cur.channel == entry.channel && cur.note_id == entry.note_id
            } else {
                cur.channel == entry.channel && cur.note == entry.note
            };
            if !dup {
                self.mono_stack[write] = cur;
                write += 1;
            }
        }
        self.mono_stack_len = write;
        if self.mono_stack_len == MONO_STACK_CAPACITY {
            self.mono_stack.copy_within(1..MONO_STACK_CAPACITY, 0);
            self.mono_stack[MONO_STACK_CAPACITY - 1] = entry;
        } else {
            self.mono_stack[self.mono_stack_len] = entry;
            self.mono_stack_len += 1;
        }
    }

    fn mono_note_on(&mut self, ch: u8, note: u8, vel: f32, note_id: Option<i32>) -> Option<usize> {
        if self.lanes.is_empty() {
            return None;
        }
        let ch_idx = usize::from(ch);
        let was_gated = self.lanes[0].active && self.lanes[0].gate;
        let prev_glide = self.lanes[0].glide_note;
        let prev_init = self.lanes[0].glide_initialized;
        self.push_mono_stack(MonoStackEntry {
            channel: ch,
            note,
            velocity: vel,
            note_id,
            sustained: false,
        });
        self.stamp = self.stamp.wrapping_add(1);
        let level = self.lanes[0].level;
        let init_pressure = if self.mpe_mode != 0 {
            self.channel_pressure[ch_idx]
        } else {
            0.0
        };
        let retrigger_pending = self.voice_mode == VOICE_MODE_MONO && was_gated;
        let velocity = if self.voice_mode == VOICE_MODE_LEGATO && was_gated {
            self.lanes[0].velocity
        } else {
            vel
        };
        let should_glide = self.glide_ms > 0.0
            && prev_init
            && (self.voice_mode == VOICE_MODE_MONO
                || (self.voice_mode == VOICE_MODE_LEGATO && was_gated));
        let glide_note = if should_glide {
            prev_glide
        } else {
            f64::from(note)
        };
        self.lanes[0] = VoiceLane {
            active: true,
            gate: true,
            sustained: false,
            retrigger_pending,
            channel: ch,
            note,
            note_id,
            velocity,
            note_tuning_semitones: 0.0,
            note_pressure: init_pressure,
            note_slide: self.channel_slide[ch_idx],
            glide_note,
            glide_initialized: true,
            level,
            stamp: self.stamp,
        };
        Some(0)
    }

    fn sync_mono_lane_from_stack(&mut self) {
        if self.lanes.is_empty() {
            return;
        }
        if self.mono_stack_len == 0 {
            let lane = &mut self.lanes[0];
            lane.gate = false;
            lane.sustained = false;
            lane.retrigger_pending = false;
            if lane.level.is_none() {
                lane.active = false;
                lane.note_id = None;
            }
            return;
        }
        let top = self.mono_stack[self.mono_stack_len - 1];
        let lane = &mut self.lanes[0];
        let changed = !lane.active
            || !lane.gate
            || lane.channel != top.channel
            || lane.note != top.note
            || lane.note_id != top.note_id;
        if changed {
            let was_gated = lane.active && lane.gate;
            let should_glide = self.glide_ms > 0.0
                && lane.glide_initialized
                && (self.voice_mode == VOICE_MODE_MONO
                    || (self.voice_mode == VOICE_MODE_LEGATO && was_gated));
            self.stamp = self.stamp.wrapping_add(1);
            lane.active = true;
            lane.gate = true;
            lane.sustained = top.sustained;
            lane.retrigger_pending = self.voice_mode == VOICE_MODE_MONO && was_gated;
            lane.channel = top.channel;
            lane.note = top.note;
            lane.note_id = top.note_id;
            if !should_glide {
                lane.glide_note = f64::from(top.note);
            }
            lane.glide_initialized = true;
            if self.voice_mode != VOICE_MODE_LEGATO || !was_gated {
                lane.velocity = top.velocity;
            }
            lane.note_tuning_semitones = 0.0;
            lane.stamp = self.stamp;
        } else {
            lane.sustained = top.sustained;
        }
    }

    fn mono_note_off(&mut self, channel: u8, note: u8, note_id: i32) {
        let ch_wildcard = channel == 255;
        let note_wildcard = note == 255;
        let ch = channel & 15;
        let master_sustained = self
            .master_channel()
            .is_some_and(|m| self.sustain_pedal[usize::from(m)]);
        let sustain_pedal = self.sustain_pedal;

        let mut write = 0usize;
        for read in 0..self.mono_stack_len {
            let mut entry = self.mono_stack[read];
            let ch_ok = ch_wildcard || entry.channel == ch;
            let note_ok = note_wildcard || entry.note == note;
            let id_ok = note_id < 0 || entry.note_id == Some(note_id);
            if ch_ok && note_ok && id_ok {
                if master_sustained || sustain_pedal[usize::from(entry.channel & 15)] {
                    entry.sustained = true;
                    self.mono_stack[write] = entry;
                    write += 1;
                }
            } else {
                self.mono_stack[write] = entry;
                write += 1;
            }
        }
        self.mono_stack_len = write;
        self.sync_mono_lane_from_stack();
    }

    #[inline]
    fn master_channel(&self) -> Option<u8> {
        match self.mpe_mode {
            1 => Some(0),
            2 => Some(15),
            _ => None,
        }
    }

    #[inline]
    fn is_sustained(&self, ch: u8) -> bool {
        self.sustain_pedal[usize::from(ch & 15)]
            || self
                .master_channel()
                .is_some_and(|m| self.sustain_pedal[usize::from(m)])
    }

    pub fn voices(&self) -> usize {
        self.lanes.len()
    }

    #[inline]
    pub fn overload_tier(&self) -> u8 {
        self.overload_tier
    }

    /// Maximum simultaneous active voices permitted under the current overload
    /// degradation tier without permanently mutating the configured voice count.
    #[inline]
    pub fn effective_voice_cap(&self) -> usize {
        let total = self.lanes.len();
        match self.overload_tier {
            0 => total,
            1 => total.saturating_sub(2).max(2).min(total),
            _ => (total / 2).max(2).min(total),
        }
    }

    #[inline]
    pub fn active_voice_count(&self) -> usize {
        self.lanes.iter().filter(|lane| lane.active).count()
    }

    /// Set the overload degradation tier (`0..=2`), shedding oldest releasing
    /// voices first and then oldest held voices if active voices exceed the new
    /// cap. Zero allocations. Returns `true` if any lane was shed.
    pub fn set_overload_tier(&mut self, tier: u8) -> bool {
        let mut shed_mask = [0u64; 4];
        self.set_overload_tier_with_mask(tier, &mut shed_mask)
    }

    /// Same as [`Self::set_overload_tier`], also recording shed lane indices
    /// (for lanes `< 256`) into `shed_mask` without heap allocation.
    pub(crate) fn set_overload_tier_with_mask(
        &mut self,
        tier: u8,
        shed_mask: &mut [u64; 4],
    ) -> bool {
        shed_mask.fill(0);
        self.overload_tier = tier.min(2);
        if self.overload_tier == 0 {
            return false;
        }
        let cap = self.effective_voice_cap();
        let mut active_count = self.active_voice_count();
        let mut shed_any = false;
        while active_count > cap {
            let victim = self
                .lanes
                .iter()
                .enumerate()
                .filter(|(_, lane)| lane.releasing())
                .min_by_key(|(_, lane)| lane.stamp)
                .or_else(|| {
                    self.lanes
                        .iter()
                        .enumerate()
                        .filter(|(_, lane)| lane.active)
                        .min_by_key(|(_, lane)| lane.stamp)
                })
                .map(|(index, _)| index);
            let Some(index) = victim else {
                break;
            };
            let lane = &mut self.lanes[index];
            lane.active = false;
            lane.gate = false;
            lane.sustained = false;
            lane.note_id = None;
            if lane.level.is_some() {
                lane.level = Some(0.0);
            }
            if index < 256 {
                shed_mask[index / 64] |= 1u64 << (index % 64);
            }
            active_count -= 1;
            shed_any = true;
        }
        shed_any
    }

    pub fn lane(&self, index: usize) -> Option<&VoiceLane> {
        self.lanes.get(index)
    }

    /// Assign (or clear when `note_id < 0`) the CLAP `note_id` associated with `voice`.
    /// Zero allocations, real-time safe.
    #[inline]
    pub fn set_voice_note_id(&mut self, voice: usize, note_id: i32) {
        if let Some(lane) = self.lanes.get_mut(voice) {
            lane.note_id = (note_id >= 0).then_some(note_id);
        }
    }

    /// Return the CLAP `note_id` currently assigned to `voice`, or `-1` when unassigned or out of range.
    #[inline]
    pub fn voice_note_id(&self, voice: usize) -> i32 {
        self.lanes
            .get(voice)
            .and_then(|lane| lane.note_id)
            .unwrap_or(-1)
    }

    /// Resolve the voice lane index currently tracking `note_id` (active or releasing).
    /// Returns `None` for negative/wildcard IDs (`note_id < 0`) or unknown IDs.
    /// O(N) over voice lanes, zero allocations.
    #[inline]
    pub fn voice_for_note_id(&self, note_id: i32) -> Option<usize> {
        if note_id < 0 {
            return None;
        }
        self.lanes
            .iter()
            .position(|lane| lane.note_id == Some(note_id))
    }

    /// Clear `note_id` from whichever voice lane holds it (for example on `CLAP_EVENT_NOTE_END`).
    /// Zero allocations, real-time safe. Returns `true` if a matching lane was cleared.
    #[inline]
    pub fn clear_note_id(&mut self, note_id: i32) -> bool {
        if note_id < 0 {
            return false;
        }
        let mut cleared = false;
        for lane in &mut self.lanes {
            if lane.note_id == Some(note_id) {
                lane.note_id = None;
                cleared = true;
            }
        }
        cleared
    }

    /// Allocate or steal a voice lane for `(channel, note, velocity)` and record `note_id` on it.
    /// Returns the allocated voice lane index, or `None` for non-finite velocity.
    /// Zero allocations, real-time safe.
    pub fn note_on_with_id(
        &mut self,
        channel: u8,
        note: u8,
        velocity: f32,
        note_id: i32,
    ) -> Option<usize> {
        if !velocity.is_finite() || self.lanes.is_empty() {
            return None;
        }
        let ch = channel & 15;
        let ch_idx = usize::from(ch);
        let vel = velocity.clamp(0.0, 1.0);
        if self.voice_mode != VOICE_MODE_POLY {
            return self.mono_note_on(ch, note, vel, (note_id >= 0).then_some(note_id));
        }
        let index = self
            .lanes
            .iter()
            .position(|lane| {
                note_id >= 0 && lane.active && lane.channel == ch && lane.note_id == Some(note_id)
            })
            .unwrap_or_else(|| self.choose());
        self.stamp = self.stamp.wrapping_add(1);
        let level = self.lanes[index].level;
        let init_pressure = if self.mpe_mode != 0 {
            self.channel_pressure[ch_idx]
        } else {
            0.0
        };
        self.lanes[index] = VoiceLane {
            active: true,
            gate: true,
            sustained: false,
            retrigger_pending: false,
            channel: ch,
            note,
            note_id: (note_id >= 0).then_some(note_id),
            velocity: vel,
            note_tuning_semitones: 0.0,
            note_pressure: init_pressure,
            note_slide: self.channel_slide[ch_idx],
            glide_note: f64::from(note),
            glide_initialized: true,
            level,
            stamp: self.stamp,
        };
        Some(index)
    }

    /// Associate `note_id` with the matching active voice lane for `(channel, note)`
    /// (preferring an already-tagged lane, then the newest untagged lane on `(channel, note)`,
    /// then the newest active lane on `(channel, note)`). Zero allocations.
    pub(crate) fn record_note_on_id(
        &mut self,
        channel: u8,
        note: u8,
        note_id: i32,
    ) -> Option<usize> {
        if note_id < 0 {
            return None;
        }
        if let Some(existing) = self.voice_for_note_id(note_id) {
            return Some(existing);
        }
        let ch = channel & 15;
        let target = self
            .lanes
            .iter()
            .enumerate()
            .filter(|(_, lane)| {
                lane.active && lane.channel == ch && lane.note == note && lane.note_id.is_none()
            })
            .max_by_key(|(_, lane)| lane.stamp)
            .or_else(|| {
                self.lanes
                    .iter()
                    .enumerate()
                    .filter(|(_, lane)| lane.active && lane.channel == ch && lane.note == note)
                    .max_by_key(|(_, lane)| lane.stamp)
            })
            .map(|(index, _)| index)?;
        self.lanes[target].note_id = Some(note_id);
        Some(target)
    }

    /// Map a `VoiceAllocator` output port index to its owning voice lane index.
    /// Ports `0..4*N` are `(gate, note, pitch, velocity)` per voice;
    /// ports `4*N..6*N` are `(pressure, slide)` per voice.
    #[inline]
    pub fn voice_for_output_port(voice_count: usize, port: usize) -> Option<usize> {
        let base_ports = voice_count * 4;
        if port < base_ports {
            Some(port / 4)
        } else if port < voice_count * 6 {
            Some((port - base_ports) / 2)
        } else {
            None
        }
    }

    /// True when voice `index` is provably silent and safe to skip:
    /// either never triggered since start/reset (`stamp == 0`), or inactive
    /// with a connected `level` feedback input confirming release decay finished.
    #[inline]
    pub fn is_voice_sleeping(
        &self,
        index: usize,
        has_level_input: bool,
        allow_post_release: bool,
    ) -> bool {
        let Some(lane) = self.lanes.get(index) else {
            return false;
        };
        if lane.active {
            return false;
        }
        lane.stamp == 0 || (allow_post_release && has_level_input)
    }

    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        match id {
            0 => Some(self.bend_range),
            1 => Some(f32::from(self.mpe_mode)),
            2 => Some(self.mpe_bend_range),
            3 => Some(f32::from(self.voice_mode)),
            4 => Some(self.glide_ms),
            _ => None,
        }
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        match id {
            0 => self.bend_range = value.clamp(0.0, 48.0),
            1 => self.mpe_mode = value.round().clamp(0.0, 2.0) as u8,
            2 => self.mpe_bend_range = value.clamp(0.0, 96.0),
            3 => {
                let next = value.round().clamp(0.0, 2.0) as u8;
                if next != self.voice_mode {
                    let prev = self.voice_mode;
                    self.voice_mode = next;
                    if next == VOICE_MODE_POLY {
                        self.mono_stack_len = 0;
                        if let Some(lane) = self.lanes.first_mut() {
                            lane.retrigger_pending = false;
                        }
                    } else if prev == VOICE_MODE_POLY {
                        self.mono_stack_len = 0;
                        for lane in self.lanes.iter_mut().skip(1) {
                            lane.gate = false;
                            lane.sustained = false;
                            lane.retrigger_pending = false;
                            if lane.level.is_none() {
                                lane.active = false;
                                lane.note_id = None;
                            }
                        }
                        if let Some(lane0) = self.lanes.first()
                            && lane0.active
                            && lane0.gate
                        {
                            self.push_mono_stack(MonoStackEntry {
                                channel: lane0.channel,
                                note: lane0.note,
                                velocity: lane0.velocity,
                                note_id: lane0.note_id,
                                sustained: lane0.sustained,
                            });
                        }
                    }
                }
            }
            4 => {
                self.glide_ms = value.clamp(0.0, 1000.0);
                if self.glide_ms <= 0.0 {
                    for lane in &mut self.lanes {
                        if lane.glide_initialized {
                            lane.glide_note = f64::from(lane.note);
                        }
                    }
                }
            }
            _ => return false,
        }
        true
    }

    pub fn reset(&mut self) {
        self.lanes.fill(VoiceLane::default());
        self.bend_ratio = [1.0; 16];
        self.channel_slide = [0.0; 16];
        self.channel_pressure = [0.0; 16];
        self.sustain_pedal = [false; 16];
        self.mono_stack_len = 0;
        // Keep the monotonic onset counter. Reset clears every lane but a
        // later note must never revive a focus token issued before reset.
    }

    /// Report a voice's envelope level from its `level` input, or `None` when
    /// nothing is plugged in. A released voice whose level has died is free.
    /// Returns `true` when this update transitioned the voice from active to inactive.
    pub fn report_level(&mut self, index: usize, level: Option<f32>) -> bool {
        let Some(lane) = self.lanes.get_mut(index) else {
            return false;
        };
        lane.level = level
            .filter(|level| level.is_finite())
            .map(|level| level.clamp(0.0, 1.0));
        if lane.releasing() && lane.level.is_some_and(|level| level <= 1e-4) {
            lane.active = false;
            lane.note_id = None;
            return true;
        }
        false
    }

    fn choose(&self) -> usize {
        let cap = self.effective_voice_cap();
        let active_count = self.active_voice_count();
        if active_count < cap
            && let Some(index) = self.lanes.iter().position(|lane| !lane.active)
        {
            return index;
        }
        if self.overload_tier > 0 {
            if let Some((index, _)) = self
                .lanes
                .iter()
                .enumerate()
                .filter(|(_, lane)| lane.releasing())
                .min_by_key(|(_, lane)| lane.stamp)
            {
                return index;
            }
            return self
                .lanes
                .iter()
                .enumerate()
                .filter(|(_, lane)| lane.active)
                .min_by_key(|(_, lane)| lane.stamp)
                .map_or(0, |(index, _)| index);
        }
        let mut best = None;
        let mut best_level = f32::INFINITY;
        for (index, lane) in self.lanes.iter().enumerate() {
            if lane.releasing() {
                let level = lane.level.unwrap_or(0.0);
                if level < best_level {
                    best = Some(index);
                    best_level = level;
                }
            }
        }
        if let Some(index) = best {
            return index;
        }
        self.lanes
            .iter()
            .enumerate()
            .min_by_key(|(_, lane)| lane.stamp)
            .map_or(0, |(index, _)| index)
    }

    pub fn event(&mut self, event: EventKind) {
        if matches!(event, EventKind::Panic) {
            self.sustain_pedal = [false; 16];
            self.bend_ratio = [1.0; 16];
            self.channel_slide = [0.0; 16];
            self.channel_pressure = [0.0; 16];
            self.mono_stack_len = 0;
            for lane in &mut self.lanes {
                lane.gate = false;
                lane.sustained = false;
                lane.retrigger_pending = false;
                lane.note_pressure = 0.0;
                lane.note_slide = 0.0;
                lane.note_tuning_semitones = 0.0;
                if lane.level.is_none() {
                    lane.active = false;
                    lane.note_id = None;
                }
            }
            return;
        }
        match event {
            EventKind::NoteOnId {
                channel,
                note,
                note_id,
                velocity,
            } if velocity.is_finite() && (0.0..=1.0).contains(&velocity) => {
                // Per CLAP `events.h`, typed `NoteOnId` with `velocity == 0.0`
                // is a valid attack (distinct from raw MIDI 1.0 `0x90 vel=0`).
                let _ = self.note_on_with_id(channel, note, velocity, note_id);
                return;
            }
            EventKind::NoteOnId { .. } => {
                return;
            }
            EventKind::NoteOffId {
                channel,
                note,
                note_id,
            } => {
                if self.voice_mode != VOICE_MODE_POLY {
                    self.mono_note_off(channel, note, note_id);
                    return;
                }
                let ch_wildcard = channel == 255;
                let note_wildcard = note == 255;
                let ch = channel & 15;
                let master_sustained = self
                    .master_channel()
                    .is_some_and(|m| self.sustain_pedal[usize::from(m)]);
                let sustain_pedal = self.sustain_pedal;
                for lane in &mut self.lanes {
                    let ch_ok = ch_wildcard || lane.channel == ch;
                    let note_ok = note_wildcard || lane.note == note;
                    // Late releases for a stolen ID must not silence an
                    // anonymous replacement on the same channel and pitch.
                    let id_ok = note_id < 0 || lane.note_id == Some(note_id);
                    if lane.active && lane.gate && ch_ok && note_ok && id_ok {
                        if master_sustained || sustain_pedal[usize::from(lane.channel & 15)] {
                            lane.sustained = true;
                        } else {
                            lane.gate = false;
                            lane.sustained = false;
                            if lane.level.is_none() {
                                lane.active = false;
                                lane.note_id = None;
                            }
                        }
                    }
                }
                return;
            }
            _ => {}
        }
        match event.into_legacy_midi() {
            EventKind::NoteOn {
                channel,
                note,
                velocity,
            } if velocity > 0 => {
                let ch = channel & 15;
                let ch_idx = usize::from(ch);
                let vel = f32::from(velocity) / 127.0;
                if self.voice_mode != VOICE_MODE_POLY {
                    let _ = self.mono_note_on(ch, note, vel, None);
                    return;
                }
                let index = self.choose();
                self.stamp = self.stamp.wrapping_add(1);
                let level = self.lanes[index].level;
                let init_pressure = if self.mpe_mode != 0 {
                    self.channel_pressure[ch_idx]
                } else {
                    0.0
                };
                self.lanes[index] = VoiceLane {
                    active: true,
                    gate: true,
                    sustained: false,
                    retrigger_pending: false,
                    channel: ch,
                    note,
                    note_id: None,
                    velocity: vel,
                    note_tuning_semitones: 0.0,
                    note_pressure: init_pressure,
                    note_slide: self.channel_slide[ch_idx],
                    glide_note: f64::from(note),
                    glide_initialized: true,
                    level,
                    stamp: self.stamp,
                };
            }
            EventKind::NoteOn { channel, note, .. } | EventKind::NoteOff { channel, note } => {
                if self.voice_mode != VOICE_MODE_POLY {
                    self.mono_note_off(channel & 15, note, -1);
                    return;
                }
                let ch = channel & 15;
                let pedal_down = self.is_sustained(ch);
                for lane in &mut self.lanes {
                    if lane.active && lane.gate && lane.note == note && lane.channel == ch {
                        if pedal_down {
                            lane.sustained = true;
                        } else {
                            lane.gate = false;
                            lane.sustained = false;
                            if lane.level.is_none() {
                                lane.active = false;
                                lane.note_id = None;
                            }
                        }
                    }
                }
            }
            EventKind::PitchBend { channel, value } => {
                // 14-bit bend, 8192 at rest. In MPE mode, member channels use
                // `mpe_bend_range` while the master channel uses `bend_range`.
                let ch = channel & 15;
                let bend = (f64::from(value.min(16383)) - 8192.0) / 8192.0;
                let range = match self.master_channel() {
                    Some(master) if ch != master => self.mpe_bend_range,
                    _ => self.bend_range,
                };
                let semitones = bend * f64::from(range);
                self.bend_ratio[usize::from(ch)] = 2f64.powf(semitones / 12.0);
            }
            EventKind::AllNotesOff => {
                if self.voice_mode != VOICE_MODE_POLY {
                    self.mono_note_off(255, 255, -1);
                    return;
                }
                let master_sustained = self
                    .master_channel()
                    .is_some_and(|m| self.sustain_pedal[usize::from(m)]);
                for lane in &mut self.lanes {
                    if lane.active && lane.gate {
                        if master_sustained || self.sustain_pedal[usize::from(lane.channel)] {
                            lane.sustained = true;
                        } else {
                            lane.gate = false;
                            lane.sustained = false;
                            if lane.level.is_none() {
                                lane.active = false;
                                lane.note_id = None;
                            }
                        }
                    }
                }
            }
            EventKind::ControlChange {
                channel,
                controller: 64,
                value,
            } => {
                let ch = channel & 15;
                let down = value >= 64;
                let is_master = self.master_channel() == Some(ch);
                self.sustain_pedal[usize::from(ch)] = down;
                if !down {
                    let master_sustained = self
                        .master_channel()
                        .is_some_and(|m| self.sustain_pedal[usize::from(m)]);
                    if self.voice_mode != VOICE_MODE_POLY {
                        let mut write = 0usize;
                        for read in 0..self.mono_stack_len {
                            let entry = self.mono_stack[read];
                            let entry_sustained = master_sustained
                                || self.sustain_pedal[usize::from(entry.channel & 15)];
                            let drop_entry = entry.sustained
                                && (is_master || entry.channel == ch)
                                && !entry_sustained;
                            if !drop_entry {
                                self.mono_stack[write] = entry;
                                write += 1;
                            }
                        }
                        self.mono_stack_len = write;
                        self.sync_mono_lane_from_stack();
                        return;
                    }
                    for lane in &mut self.lanes {
                        let lane_sustained =
                            master_sustained || self.sustain_pedal[usize::from(lane.channel)];
                        if lane.active
                            && lane.sustained
                            && (is_master || lane.channel == ch)
                            && !lane_sustained
                        {
                            lane.gate = false;
                            lane.sustained = false;
                            if lane.level.is_none() {
                                lane.active = false;
                                lane.note_id = None;
                            }
                        }
                    }
                }
            }
            EventKind::ControlChange {
                channel,
                controller: 120,
                ..
            } => {
                // MIDI All Sound Off: release held and sustained lanes on this
                // channel (or the whole MPE zone on Master Channel) immediately
                // and clear sustain/expression state.
                let ch = channel & 15;
                let is_master = self.master_channel() == Some(ch);
                if is_master {
                    self.sustain_pedal = [false; 16];
                    self.channel_slide = [0.0; 16];
                    self.channel_pressure = [0.0; 16];
                } else {
                    let ch_idx = usize::from(ch);
                    self.sustain_pedal[ch_idx] = false;
                    self.channel_slide[ch_idx] = 0.0;
                    self.channel_pressure[ch_idx] = 0.0;
                }
                if self.voice_mode != VOICE_MODE_POLY {
                    let mut write = 0usize;
                    for read in 0..self.mono_stack_len {
                        let entry = self.mono_stack[read];
                        if !(is_master || entry.channel == ch) {
                            self.mono_stack[write] = entry;
                            write += 1;
                        }
                    }
                    self.mono_stack_len = write;
                }
                for lane in &mut self.lanes {
                    if is_master || lane.channel == ch {
                        lane.gate = false;
                        lane.sustained = false;
                        lane.retrigger_pending = false;
                        lane.note_pressure = 0.0;
                        lane.note_slide = 0.0;
                        lane.note_tuning_semitones = 0.0;
                        if lane.level.is_none() {
                            lane.active = false;
                            lane.note_id = None;
                        }
                    }
                }
                if self.voice_mode != VOICE_MODE_POLY && self.mono_stack_len > 0 {
                    self.sync_mono_lane_from_stack();
                }
            }
            EventKind::ControlChange {
                channel,
                controller: 123,
                ..
            } => {
                // MIDI CC 123 (All Notes Off): sustain-preserving release on
                // this channel (or all zone channels when sent on MPE Master).
                let ch = channel & 15;
                let is_master = self.master_channel() == Some(ch);
                if self.voice_mode != VOICE_MODE_POLY {
                    self.mono_note_off(if is_master { 255 } else { ch }, 255, -1);
                    return;
                }
                let master_sustained = self
                    .master_channel()
                    .is_some_and(|m| self.sustain_pedal[usize::from(m)]);
                for lane in &mut self.lanes {
                    if lane.active && lane.gate && (is_master || lane.channel == ch) {
                        if master_sustained || self.sustain_pedal[usize::from(lane.channel)] {
                            lane.sustained = true;
                        } else {
                            lane.gate = false;
                            lane.sustained = false;
                            if lane.level.is_none() {
                                lane.active = false;
                                lane.note_id = None;
                            }
                        }
                    }
                }
            }
            EventKind::PolyPressure {
                channel,
                note,
                pressure,
            } => {
                let p = f32::from(pressure.min(127)) / 127.0;
                for lane in &mut self.lanes {
                    if lane.active && lane.channel == (channel & 15) && lane.note == note {
                        lane.note_pressure = p;
                    }
                }
            }
            EventKind::ChannelPressure { channel, pressure } => {
                let ch = channel & 15;
                let p = f32::from(pressure.min(127)) / 127.0;
                self.channel_pressure[usize::from(ch)] = p;
                let is_master = self.master_channel() == Some(ch);
                for lane in &mut self.lanes {
                    if lane.active && (is_master || lane.channel == ch) {
                        lane.note_pressure = p;
                    }
                }
            }
            EventKind::ControlChange {
                channel,
                controller: 74,
                value,
            } => {
                let ch = channel & 15;
                let slide = f32::from(value.min(127)) / 127.0;
                self.channel_slide[usize::from(ch)] = slide;
                let is_master = self.master_channel() == Some(ch);
                for lane in &mut self.lanes {
                    if lane.active && (is_master || lane.channel == ch) {
                        lane.note_slide = slide;
                    }
                }
            }
            EventKind::NoteExpressionId {
                channel,
                note,
                expression_id,
                value,
                ..
            }
            | EventKind::NoteExpression {
                channel,
                note,
                expression_id,
                value,
            } => {
                if !event.is_valid() {
                    return;
                }
                for lane in &mut self.lanes {
                    if let EventKind::NoteExpressionId { note_id, .. } = event
                        && (!lane.gate || lane.note_id != Some(note_id))
                    {
                        continue;
                    }
                    if !lane.active {
                        continue;
                    }
                    if (channel != 255 && lane.channel != (channel & 15))
                        || (note != 255 && lane.note != note)
                    {
                        continue;
                    }
                    match expression_id {
                        manifold_node::events::note_expression::TUNING => {
                            lane.note_tuning_semitones = value.clamp(-120.0, 120.0);
                        }
                        manifold_node::events::note_expression::PRESSURE => {
                            lane.note_pressure = (value as f32).clamp(0.0, 1.0);
                        }
                        manifold_node::events::note_expression::BRIGHTNESS => {
                            lane.note_slide = (value as f32).clamp(0.0, 1.0);
                        }
                        _ => {}
                    }
                }
            }
            EventKind::ControlChange { .. } | EventKind::Control { .. } | _ => {}
        }
    }

    /// True when voice `index` is currently portamento-gliding toward its target note.
    #[inline]
    pub fn is_gliding(&self, index: usize) -> bool {
        let Some(lane) = self.lanes.get(index) else {
            return false;
        };
        self.glide_ms > 0.0
            && lane.glide_initialized
            && (lane.glide_note - f64::from(lane.note)).abs() > 1e-6
    }

    /// Advance portamento by one audio sample and return `(glided_note, pitch_hz)`.
    #[inline]
    pub fn step_glide_sample(&mut self, index: usize, sample_rate: f32) -> (f32, f32) {
        let target = f64::from(self.lanes[index].note);
        let coeff = if self.glide_ms > 0.0 {
            1.0 - (-1.0 / (f64::from(self.glide_ms) * 0.001 * f64::from(sample_rate.max(1.0))))
                .exp()
        } else {
            1.0
        };
        let cur = &mut self.lanes[index].glide_note;
        let diff = target - *cur;
        if diff.abs() <= 1e-5 || coeff >= 1.0 {
            *cur = target;
        } else {
            *cur += diff * coeff;
        }
        let eff_note = *cur;
        let lane = self.lanes[index];
        let master_ratio = match self.master_channel() {
            Some(master) if lane.channel != master => self.bend_ratio[usize::from(master)],
            _ => 1.0,
        };
        let pitch = 440.0
            * 2f64.powf((eff_note + lane.note_tuning_semitones - 69.0) / 12.0)
            * self.bend_ratio[usize::from(lane.channel)]
            * master_ratio;
        (eff_note as f32, pitch as f32)
    }

    /// Current control values of one lane: gate, MIDI note, pitch in Hz with
    /// the channel's (and in MPE mode, master channel's) bend applied, and
    /// velocity 0–1. A free lane holds its last note so a releasing envelope
    /// keeps its pitch.
    pub fn outputs(&self, index: usize) -> [f32; 4] {
        let lane = self.lanes[index];
        let eff_note = if lane.glide_initialized {
            lane.glide_note
        } else {
            f64::from(lane.note)
        };
        let master_ratio = match self.master_channel() {
            Some(master) if lane.channel != master => self.bend_ratio[usize::from(master)],
            _ => 1.0,
        };
        let pitch = 440.0
            * 2f64.powf((eff_note + lane.note_tuning_semitones - 69.0) / 12.0)
            * self.bend_ratio[usize::from(lane.channel)]
            * master_ratio;
        [
            if lane.gate { 1.0 } else { 0.0 },
            eff_note as f32,
            pitch as f32,
            lane.velocity,
        ]
    }

    /// Per-voice expression lanes: `[pressure, slide]` (`0..=1`).
    pub fn expression_outputs(&self, index: usize) -> [f32; 2] {
        let lane = self.lanes[index];
        [lane.note_pressure, lane.note_slide]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn on(note: u8, velocity: u8) -> EventKind {
        EventKind::NoteOn {
            channel: 0,
            note,
            velocity,
        }
    }
    fn off(note: u8) -> EventKind {
        EventKind::NoteOff { channel: 0, note }
    }

    #[test]
    fn notes_take_free_lanes_then_the_quietest_release_then_the_oldest() {
        let mut allocator = VoiceAllocator::new(2);
        allocator.event(on(60, 100));
        allocator.event(on(64, 50));
        assert_eq!(allocator.outputs(0)[1], 60.0);
        assert_eq!(allocator.outputs(1)[1], 64.0);
        assert!((allocator.outputs(1)[3] - 50.0 / 127.0).abs() < 1e-6);
        // Both lanes report envelope levels; release the first and let it decay.
        allocator.report_level(0, Some(0.9));
        allocator.report_level(1, Some(0.9));
        allocator.event(off(60));
        assert_eq!(allocator.outputs(0)[0], 0.0, "gate drops on note-off");
        allocator.report_level(0, Some(0.3));
        // A third note steals the releasing lane, not the held one.
        allocator.event(on(67, 80));
        assert_eq!(allocator.outputs(0)[1], 67.0);
        assert_eq!(allocator.outputs(1)[1], 64.0);
        // With every lane held, the oldest goes.
        allocator.event(on(72, 80));
        assert_eq!(allocator.outputs(1)[1], 72.0);
    }

    #[test]
    fn unplugged_level_frees_on_note_off_and_bend_moves_pitch() {
        let mut allocator = VoiceAllocator::new(1);
        allocator.event(on(69, 127));
        assert!((allocator.outputs(0)[2] - 440.0).abs() < 1e-3);
        allocator.event(EventKind::PitchBend {
            channel: 0,
            value: 16383,
        });
        assert!((allocator.outputs(0)[2] - 440.0 * 2f32.powf(2.0 / 12.0)).abs() < 1e-2);
        allocator.event(off(69));
        assert!(!allocator.lane(0).unwrap().active);
        assert_eq!(
            allocator.outputs(0)[1],
            69.0,
            "pitch holds for the release tail"
        );
        allocator.event(on(60, 1));
        assert_eq!(allocator.outputs(0)[1], 60.0);
    }

    #[test]
    fn a_released_lane_with_a_dead_level_is_free_again() {
        let mut allocator = VoiceAllocator::new(1);
        allocator.report_level(0, Some(0.0));
        allocator.event(on(60, 90));
        allocator.report_level(0, Some(0.5));
        allocator.event(off(60));
        assert!(allocator.lane(0).unwrap().active, "still releasing");
        allocator.report_level(0, Some(0.0));
        assert!(!allocator.lane(0).unwrap().active);
    }

    #[test]
    fn cc64_sustain_holds_gates_until_pedal_up_and_panic_releases_immediately() {
        let mut allocator = VoiceAllocator::new(2);
        allocator.report_level(0, Some(0.0));
        allocator.report_level(1, Some(0.0));

        // Sustain down, strike C4 & E4, then release keys: gates stay high.
        allocator.event(EventKind::ControlChange {
            channel: 0,
            controller: 64,
            value: 127,
        });
        allocator.event(on(60, 100));
        allocator.event(on(64, 90));
        allocator.report_level(0, Some(0.8));
        allocator.report_level(1, Some(0.7));
        allocator.event(off(60));
        assert_eq!(
            allocator.outputs(0)[0],
            1.0,
            "sustained note keeps gate high"
        );
        assert!(allocator.lane(0).unwrap().sustained);

        // Pedal up drops sustained gates cleanly, including notes held by AllNotesOff.
        allocator.event(EventKind::AllNotesOff);
        assert_eq!(allocator.outputs(0)[0], 1.0);
        assert_eq!(allocator.outputs(1)[0], 1.0);

        allocator.event(EventKind::ControlChange {
            channel: 0,
            controller: 64,
            value: 0,
        });
        assert_eq!(allocator.outputs(0)[0], 0.0);
        assert_eq!(allocator.outputs(1)[0], 0.0);
        allocator.report_level(0, Some(0.0));
        allocator.report_level(1, Some(0.0));

        // Hold sustain again + expression + pitch bend, then Panic must clear all.
        allocator.event(EventKind::ControlChange {
            channel: 0,
            controller: 64,
            value: 127,
        });
        allocator.event(on(67, 100));
        allocator.event(EventKind::PitchBend {
            channel: 0,
            value: 16383,
        });
        allocator.event(EventKind::ControlChange {
            channel: 0,
            controller: 74,
            value: 100,
        });
        allocator.event(off(67));
        assert_eq!(allocator.outputs(0)[0], 1.0);
        allocator.event(EventKind::Panic);
        assert_eq!(
            allocator.outputs(0)[0],
            0.0,
            "Panic overrides sustain pedal"
        );
        assert_eq!(allocator.expression_outputs(0), [0.0, 0.0]);
        // Subsequent NoteOff must NOT be held by stale sustain pedal state.
        allocator.event(on(69, 100));
        allocator.event(off(69));
        assert_eq!(allocator.outputs(0)[0], 0.0);
    }

    #[test]
    fn mpe_master_channel_sustain_cc123_and_cc120_apply_to_member_channels() {
        let mut allocator = VoiceAllocator::new(2);
        // Enable MPE Lower Zone: master = ch 0, members = ch 1..=15.
        assert!(allocator.set_parameter(1, 1.0));

        // Master channel CC 64 down sustains notes arriving on member channels 1 & 2.
        allocator.event(EventKind::ControlChange {
            channel: 0,
            controller: 64,
            value: 127,
        });
        allocator.event(EventKind::NoteOn {
            channel: 1,
            note: 60,
            velocity: 100,
        });
        allocator.event(EventKind::NoteOn {
            channel: 2,
            note: 64,
            velocity: 95,
        });
        allocator.event(EventKind::NoteOff {
            channel: 1,
            note: 60,
        });
        assert_eq!(
            allocator.outputs(0)[0],
            1.0,
            "MPE Master CC 64 must sustain member channel 1"
        );
        // Master CC 123 preserves sustained member notes while Master CC 64 is held.
        allocator.event(EventKind::ControlChange {
            channel: 0,
            controller: 123,
            value: 0,
        });
        assert_eq!(allocator.outputs(0)[0], 1.0);
        assert_eq!(allocator.outputs(1)[0], 1.0);

        // Releasing Master CC 64 drops sustained member notes cleanly.
        allocator.event(EventKind::ControlChange {
            channel: 0,
            controller: 64,
            value: 0,
        });
        assert_eq!(allocator.outputs(0)[0], 0.0);
        assert_eq!(allocator.outputs(1)[0], 0.0);

        // Master CC 120 overrides held Master CC 64 and releases all member lanes immediately.
        allocator.event(EventKind::ControlChange {
            channel: 0,
            controller: 64,
            value: 127,
        });
        allocator.event(EventKind::NoteOn {
            channel: 3,
            note: 67,
            velocity: 110,
        });
        allocator.event(EventKind::NoteOff {
            channel: 3,
            note: 67,
        });
        assert_eq!(allocator.outputs(0)[0], 1.0);
        allocator.event(EventKind::ControlChange {
            channel: 0,
            controller: 120,
            value: 0,
        });
        assert_eq!(
            allocator.outputs(0)[0],
            0.0,
            "MPE Master CC 120 must immediately release sustained member lanes"
        );
    }

    #[test]
    fn note_id_tracks_overlapping_same_channel_and_key_independently() {
        let mut allocator = VoiceAllocator::new(4);
        allocator.event(EventKind::NoteOnId {
            channel: 0,
            note: 60,
            note_id: 101,
            velocity: 0.75,
        });
        allocator.event(EventKind::NoteOnId {
            channel: 0,
            note: 60,
            note_id: 102,
            velocity: 0.5,
        });
        assert_eq!(allocator.outputs(0)[0], 1.0);
        assert_eq!(allocator.outputs(1)[0], 1.0);
        assert!((allocator.outputs(0)[3] - 0.75).abs() < 1e-6);
        assert!((allocator.outputs(1)[3] - 0.5).abs() < 1e-6);

        // Releasing note_id 101 must only release lane 0, leaving lane 1 (note_id 102) gated.
        allocator.event(EventKind::NoteOffId {
            channel: 0,
            note: 60,
            note_id: 101,
        });
        assert_eq!(allocator.outputs(0)[0], 0.0);
        assert_eq!(allocator.outputs(1)[0], 1.0);

        // Releasing note_id 102 releases lane 1 cleanly.
        allocator.event(EventKind::NoteOffId {
            channel: 0,
            note: 60,
            note_id: 102,
        });
        assert_eq!(allocator.outputs(1)[0], 0.0);

        // Native CLAP typed NoteOnId with velocity == 0.0 is an attack (not NoteOff).
        allocator.event(EventKind::NoteOnId {
            channel: 0,
            note: 60,
            note_id: 103,
            velocity: 0.0,
        });
        assert_eq!(allocator.outputs(0)[0], 1.0);
        assert_eq!(allocator.outputs(0)[3], 0.0);
        // Wildcard NoteOffId (note_id == -1) releases all matching (channel, note) lanes.
        allocator.event(EventKind::NoteOffId {
            channel: 0,
            note: 60,
            note_id: -1,
        });
        assert_eq!(allocator.outputs(0)[0], 0.0);
    }

    #[test]
    fn overload_tiers_cap_voices_releasing_first_and_recover_cleanly() {
        let mut alloc = VoiceAllocator::new(8);
        for v in 0..8 {
            alloc.report_level(v, Some(0.0));
        }
        for n in 0..8u8 {
            alloc.event(on(60 + n, 100));
            alloc.report_level(usize::from(n), Some(0.8));
        }
        assert_eq!(alloc.voices(), 8);
        assert_eq!(alloc.active_voice_count(), 8);

        // Release notes 61 (lane 1) and 63 (lane 3) so they are releasing.
        alloc.event(off(61));
        alloc.event(off(63));
        assert_eq!(alloc.active_voice_count(), 8);

        // Tier 1 caps 8 voices to max(2, 8 - 2) = 6, preferentially shedding the 2 releasing lanes.
        assert!(alloc.set_overload_tier(1));
        assert_eq!(alloc.overload_tier(), 1);
        assert_eq!(alloc.effective_voice_cap(), 6);
        assert_eq!(alloc.active_voice_count(), 6);
        assert!(!alloc.lane(1).unwrap().active);
        assert!(!alloc.lane(3).unwrap().active);
        for held in [0, 2, 4, 5, 6, 7] {
            assert!(
                alloc.lane(held).unwrap().active && alloc.lane(held).unwrap().gate,
                "held lane {held} should remain active when releasing lanes satisfy tier 1 cap"
            );
        }

        // Tier 2 caps 8 voices to max(2, 8 / 2) = 4, shedding the 2 oldest held lanes (0 and 2).
        assert!(alloc.set_overload_tier(2));
        assert_eq!(alloc.effective_voice_cap(), 4);
        assert_eq!(alloc.active_voice_count(), 4);
        assert!(!alloc.lane(0).unwrap().active);
        assert!(!alloc.lane(2).unwrap().active);
        for newest in [4, 5, 6, 7] {
            assert!(
                alloc.lane(newest).unwrap().active && alloc.lane(newest).unwrap().gate,
                "newest held lane {newest} must survive tier 2 shedding"
            );
        }

        // Playing another note under tier 2 steals oldest active (lane 4) and never exceeds cap 4.
        alloc.event(on(72, 110));
        assert_eq!(alloc.active_voice_count(), 4);
        assert_eq!(alloc.lane(4).unwrap().note, 72);

        // Clamping values > 2 stays at tier 2.
        alloc.set_overload_tier(99);
        assert_eq!(alloc.overload_tier(), 2);

        // Returning to tier 0 restores full 8-voice polyphony without mutating configured voices.
        alloc.set_overload_tier(0);
        assert_eq!(alloc.voices(), 8);
        assert_eq!(alloc.effective_voice_cap(), 8);
        for n in 0..4u8 {
            alloc.event(on(80 + n, 100));
        }
        assert_eq!(alloc.active_voice_count(), 8);
    }

    #[test]
    fn clap_note_id_tracking_handles_poly_lookup_release_tail_steal_and_reset() {
        let mut alloc = VoiceAllocator::new(3);
        for v in 0..3 {
            alloc.report_level(v, Some(0.0));
            assert_eq!(alloc.voice_note_id(v), -1);
        }
        assert_eq!(alloc.voice_for_note_id(-1), None);
        assert_eq!(alloc.voice_for_note_id(42), None);

        let v0 = alloc.note_on_with_id(0, 60, 0.8, 1001).unwrap();
        let v1 = alloc.note_on_with_id(0, 64, 0.7, 1002).unwrap();
        let v2 = alloc.note_on_with_id(0, 67, 0.6, 1003).unwrap();
        assert_eq!((v0, v1, v2), (0, 1, 2));
        alloc.report_level(0, Some(0.8));
        alloc.report_level(1, Some(0.8));
        alloc.report_level(2, Some(0.8));

        assert_eq!(alloc.voice_note_id(0), 1001);
        assert_eq!(alloc.voice_note_id(1), 1002);
        assert_eq!(alloc.voice_note_id(2), 1003);
        assert_eq!(alloc.voice_for_note_id(1001), Some(0));
        assert_eq!(alloc.voice_for_note_id(1002), Some(1));
        assert_eq!(alloc.voice_for_note_id(1003), Some(2));

        // Release note 1002 while envelope is still decaying: note_id stays resolvable
        // for CLAP per-note release-tail modulation until the voice finishes or is stolen.
        alloc.event(EventKind::NoteOffId {
            channel: 0,
            note: 64,
            note_id: 1002,
        });
        assert_eq!(alloc.voice_for_note_id(1002), Some(1));

        // Once release tail decays to silence, note_id clears automatically.
        assert!(alloc.report_level(1, Some(0.0)));
        assert_eq!(alloc.voice_note_id(1), -1);
        assert_eq!(alloc.voice_for_note_id(1002), None);

        // Re-occupy lane 1, then trigger a 4th note to steal the oldest held lane (lane 0).
        let v_reused = alloc.note_on_with_id(0, 65, 0.75, 1004).unwrap();
        assert_eq!(v_reused, 1);
        alloc.report_level(1, Some(0.8));
        let v_stolen = alloc.note_on_with_id(0, 72, 0.9, 1005).unwrap();
        assert_eq!(v_stolen, 0);
        assert_eq!(alloc.voice_for_note_id(1001), None);
        assert_eq!(alloc.voice_for_note_id(1005), Some(0));
        assert_eq!(alloc.voice_note_id(0), 1005);

        // Explicit setter and clear work without allocating.
        alloc.set_voice_note_id(2, 2002);
        assert_eq!(alloc.voice_for_note_id(2002), Some(2));
        assert!(alloc.clear_note_id(2002));
        assert_eq!(alloc.voice_note_id(2), -1);
        assert_eq!(alloc.voice_for_note_id(2002), None);

        // Reset clears every voice note_id to -1.
        alloc.reset();
        for v in 0..3 {
            assert_eq!(alloc.voice_note_id(v), -1);
        }
        assert_eq!(alloc.voice_for_note_id(1004), None);
        assert_eq!(alloc.voice_for_note_id(1005), None);
    }

    #[test]
    fn mono_mode_retriggers_on_overlap_and_returns_to_held_stack() {
        let mut alloc = VoiceAllocator::new(4);
        assert!(alloc.set_parameter(3, f32::from(VOICE_MODE_MONO)));
        assert_eq!(alloc.target_parameter(3), Some(1.0));

        // First note on lane 0: gate high, no retrigger pulse needed on fresh attack.
        alloc.event(on(60, 100));
        assert_eq!(alloc.outputs(0)[0], 1.0);
        assert_eq!(alloc.outputs(0)[1], 60.0);
        assert!(!alloc.take_retrigger(0));
        assert_eq!(alloc.outputs(1)[0], 0.0);

        // Overlapping note 64 steals lane 0 with last-note priority and sets retrigger pulse.
        alloc.event(on(64, 110));
        assert_eq!(alloc.outputs(0)[0], 1.0);
        assert_eq!(alloc.outputs(0)[1], 64.0);
        assert!(alloc.take_retrigger(0), "Mono overlap must retrigger");
        assert!(!alloc.take_retrigger(0), "retrigger pulse is one-shot");
        assert_eq!(alloc.outputs(1)[0], 0.0);

        // Releasing 64 while 60 is still held restores 60 and retriggers in Mono mode.
        alloc.event(off(64));
        assert_eq!(alloc.outputs(0)[0], 1.0);
        assert_eq!(alloc.outputs(0)[1], 60.0);
        assert!(alloc.take_retrigger(0), "Mono stack return must retrigger");

        // Releasing 60 empties the stack and drops gate.
        alloc.event(off(60));
        assert_eq!(alloc.outputs(0)[0], 0.0);
    }

    #[test]
    fn legato_mode_glides_without_retrigger_and_respects_sustain_pedal() {
        let mut alloc = VoiceAllocator::new(4);
        assert!(alloc.set_parameter(3, f32::from(VOICE_MODE_LEGATO)));
        assert_eq!(alloc.target_parameter(3), Some(2.0));

        alloc.event(on(60, 100));
        assert_eq!(alloc.outputs(0)[0], 1.0);
        assert_eq!(alloc.outputs(0)[1], 60.0);
        assert!(!alloc.take_retrigger(0));

        // Overlapping note 67 glides pitch without retriggering the envelope.
        alloc.event(on(67, 120));
        assert_eq!(alloc.outputs(0)[0], 1.0);
        assert_eq!(alloc.outputs(0)[1], 67.0);
        assert!(
            !alloc.take_retrigger(0),
            "Legato must glide without retriggering"
        );

        // Sustain down + release 67 keeps 67 sounding until pedal up.
        alloc.event(EventKind::ControlChange {
            channel: 0,
            controller: 64,
            value: 127,
        });
        alloc.event(off(67));
        assert_eq!(alloc.outputs(0)[0], 1.0);
        assert_eq!(alloc.outputs(0)[1], 67.0);

        // Pedal up drops sustained 67 and glides smoothly back to held 60 without retrigger.
        alloc.event(EventKind::ControlChange {
            channel: 0,
            controller: 64,
            value: 0,
        });
        assert_eq!(alloc.outputs(0)[0], 1.0);
        assert_eq!(alloc.outputs(0)[1], 60.0);
        assert!(!alloc.take_retrigger(0));

        // Release 60 drops gate.
        alloc.event(off(60));
        assert_eq!(alloc.outputs(0)[0], 0.0);
    }

    #[test]
    fn mono_retrigger_restarts_adsr_attack_in_execution_plan() {
        use crate::events::TimedEvent;
        use crate::graph::{Connection, GraphDescription, NodeKind, NodeSpec};

        let graph = GraphDescription {
            nodes: vec![
                NodeSpec {
                    id: 1,
                    kind: NodeKind::MidiInput,
                },
                NodeSpec {
                    id: 2,
                    kind: NodeKind::VoiceAllocator { voices: 4 },
                },
                NodeSpec {
                    id: 3,
                    kind: NodeKind::Constant { value: 1.0 },
                },
                NodeSpec {
                    id: 4,
                    kind: NodeKind::AdsrEnvelope,
                },
                NodeSpec {
                    id: 5,
                    kind: NodeKind::Output,
                },
            ],
            connections: vec![
                Connection {
                    from: 1,
                    output_port: 0,
                    to: 2,
                    input_port: 0,
                },
                Connection {
                    from: 3,
                    output_port: 0,
                    to: 4,
                    input_port: 0,
                },
                // gate-1 (output 0) -> AdsrEnvelope gate parameter port (input 1 + 4 = 5)
                Connection {
                    from: 2,
                    output_port: 0,
                    to: 4,
                    input_port: 5,
                },
                Connection {
                    from: 4,
                    output_port: 0,
                    to: 5,
                    input_port: 0,
                },
            ],
        };
        let mut plan = graph.compile(48_000.0, 128).expect("compile mono plan");
        assert!(plan.set_parameter(2, 3, f32::from(VOICE_MODE_MONO)));
        // Fast attack (5ms), fast decay (5ms), low sustain (0.2) so retrigger jump back toward 1.0 is unmistakable.
        assert!(plan.set_parameter(4, 0, 0.005));
        assert!(plan.set_parameter(4, 1, 0.005));
        assert!(plan.set_parameter(4, 2, 0.2));

        let in_l = [0.0f32; 128];
        let in_r = [0.0f32; 128];
        let mut out_l = [0.0f32; 128];
        let mut out_r = [0.0f32; 128];

        // Strike note 60 and let envelope settle to sustain (0.2).
        plan.process_with_events(
            [&in_l, &in_r],
            [&mut out_l, &mut out_r],
            &[TimedEvent {
                node: 1,
                offset: 0,
                kind: on(60, 100),
            }],
        )
        .unwrap();
        for _ in 0..10 {
            plan.process([&in_l, &in_r], [&mut out_l, &mut out_r]);
        }
        let sustain_level = out_l[127];
        assert!(
            (sustain_level - 0.2).abs() < 0.03,
            "expected sustain ~0.2, got {sustain_level}"
        );

        // Strike overlapping note 64 in Mono mode -> must retrigger ADSR back up toward 1.0!
        plan.process_with_events(
            [&in_l, &in_r],
            [&mut out_l, &mut out_r],
            &[TimedEvent {
                node: 1,
                offset: 0,
                kind: on(64, 100),
            }],
        )
        .unwrap();
        let mut peak = 0.0f32;
        for _ in 0..4 {
            for &s in &out_l {
                peak = peak.max(s);
            }
            plan.process([&in_l, &in_r], [&mut out_l, &mut out_r]);
        }
        assert!(
            peak > 0.85,
            "Mono overlap must retrigger ADSR attack toward 1.0, peak={peak}"
        );

        // Now switch to Legato mode, let sustain settle to 0.2, strike overlapping note 67 -> must NOT retrigger!
        assert!(plan.set_parameter(2, 3, f32::from(VOICE_MODE_LEGATO)));
        for _ in 0..12 {
            plan.process([&in_l, &in_r], [&mut out_l, &mut out_r]);
        }
        plan.process_with_events(
            [&in_l, &in_r],
            [&mut out_l, &mut out_r],
            &[TimedEvent {
                node: 1,
                offset: 0,
                kind: on(67, 100),
            }],
        )
        .unwrap();
        let mut legato_peak = 0.0f32;
        for _ in 0..4 {
            for &s in &out_l {
                legato_peak = legato_peak.max(s);
            }
            plan.process([&in_l, &in_r], [&mut out_l, &mut out_r]);
        }
        assert!(
            (legato_peak - 0.2).abs() < 0.03,
            "Legato overlap must stay at sustain ~0.2 without retrigger, peak={legato_peak}"
        );
    }

    #[test]
    fn legato_glide_ms_slides_pitch_on_overlapping_notes_and_snaps_on_fresh_attack() {
        let mut alloc = VoiceAllocator::new(4);
        assert!(alloc.set_parameter(3, f32::from(VOICE_MODE_LEGATO)));
        assert!(alloc.set_parameter(4, 50.0)); // 50 ms glide
        assert_eq!(alloc.target_parameter(4), Some(50.0));

        // First fresh note 48 (C3) must snap immediately with zero startup slide.
        alloc.event(on(48, 100));
        assert!(!alloc.is_gliding(0));
        assert!((alloc.outputs(0)[1] - 48.0).abs() < 1e-4);

        // Overlapping legato note 60 (C4): must start gliding from 48 toward 60.
        alloc.event(on(60, 100));
        assert!(alloc.is_gliding(0));
        assert!((alloc.outputs(0)[1] - 48.0).abs() < 1e-4);

        // Advance 25 ms @ 48 kHz (1200 samples): should be midway (~52..56).
        let mut mid_note = 48.0_f32;
        for _ in 0..1200 {
            mid_note = alloc.step_glide_sample(0, 48_000.0).0;
        }
        assert!(
            mid_note > 51.0 && mid_note < 57.5,
            "expected smooth mid-glide note after 25 ms, got {mid_note}"
        );

        // Advance another 300 ms: must converge cleanly to 60.
        for _ in 0..14_400 {
            mid_note = alloc.step_glide_sample(0, 48_000.0).0;
        }
        assert!(
            (mid_note - 60.0).abs() < 0.05,
            "glide should converge to 60, got {mid_note}"
        );

        // Release both notes, then fresh non-legato attack on note 36: must snap immediately!
        alloc.event(off(60));
        alloc.event(off(48));
        alloc.event(on(36, 100));
        assert!(!alloc.is_gliding(0));
        assert!((alloc.outputs(0)[1] - 36.0).abs() < 1e-4);
    }
}
