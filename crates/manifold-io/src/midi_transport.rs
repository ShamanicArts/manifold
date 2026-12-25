//! MIDI Timing Clock and Song Position Pointer for one input port.
//!
//! Use MidiInputQueue::with_transport to isolate clocks from notes. Drain the
//! second consumer with MidiBlockAligner::drain_transport_into_block, using a
//! separate aligner when transport and keyboard need different timing offsets.
//! Apply observations in offset order and poll even on blocks without clocks.
//! Queue overflow can drop a Stop, so invalidate the source on known loss.
//! One transport queue and generation belong to one connection.

use crate::midi::RawMidiPacket;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MidiTransport {
    #[default]
    Clock,
    Start,
    Continue,
    Stop,
    /// Number of six-clock units, not quarter notes.
    SongPosition(u16),
}

impl MidiTransport {
    pub fn decode(packet: RawMidiPacket) -> Option<Self> {
        match (packet.len, packet.bytes) {
            (1, [0xf8, ..]) => Some(Self::Clock),
            (1, [0xfa, ..]) => Some(Self::Start),
            (1, [0xfb, ..]) => Some(Self::Continue),
            (1, [0xfc, ..]) => Some(Self::Stop),
            (3, [0xf2, lo, hi]) if lo < 128 && hi < 128 => {
                Some(Self::SongPosition(u16::from(lo) | u16::from(hi) << 7))
            }
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TimedMidiTransport {
    pub offset: usize,
    /// Original capture time, before block alignment or late clamping.
    pub timestamp_ns: u64,
    pub kind: MidiTransport,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MidiSyncMode {
    /// Honor SPP, resume on Continue and rewind on Start.
    Song,
    /// Ignore SPP. Start always rewinds the pattern.
    Pattern,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PulseStatus {
    Acquiring,
    Locked,
    /// One missing clock is possible or was just inferred.
    Holdover,
    /// A fresh Start or explicit song position is required before playback.
    Lost,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MidiSyncState {
    pub playing: bool,
    pub clocks: u64,
    pub status: PulseStatus,
    pub inferred_clocks: u64,
    pub tempo_bpm: Option<f64>,
}

impl MidiSyncState {
    pub fn ppq_position(&self) -> f64 {
        self.clocks as f64 / 24.0
    }
}

const WINDOW: usize = 24;
const LOCK_INTERVALS: usize = 4;
const STARTUP_TIMEOUT_NS: u64 = 1_000_000_000;

/// Bounded input follower. A running source may lose one pulse after lock.
/// Duplicate pulses below half a period are ignored. Longer gaps stop the
/// follower rather than guessing a new song position. A stopped source can
/// continue training the rate estimator without moving the playhead.
pub struct MidiClockFollower {
    generation: u64,
    mode: MidiSyncMode,
    state: MidiSyncState,
    last_event: Option<u64>,
    last_clock: Option<u64>,
    started: Option<u64>,
    intervals: [f64; WINDOW],
    count: usize,
}

impl MidiClockFollower {
    pub fn new(generation: u64, mode: MidiSyncMode) -> Self {
        Self {
            generation,
            mode,
            state: MidiSyncState {
                playing: false,
                clocks: 0,
                status: PulseStatus::Acquiring,
                inferred_clocks: 0,
                tempo_bpm: None,
            },
            last_event: None,
            last_clock: None,
            started: None,
            intervals: [0.0; WINDOW],
            count: 0,
        }
    }

    /// Retire the old input and its clock estimate on disconnect or port switch.
    pub fn replace_source(&mut self, generation: u64) -> bool {
        if generation <= self.generation {
            return false;
        }
        *self = Self::new(generation, self.mode);
        true
    }

    fn period(&self) -> Option<f64> {
        (self.count >= LOCK_INTERVALS)
            .then(|| self.intervals[..self.count].iter().sum::<f64>() / self.count as f64)
    }

    fn forget_rate(&mut self) {
        self.count = 0;
        self.last_clock = None;
        self.state.tempo_bpm = None;
    }

    /// Check the source clock at the end of a drained block in the same clock
    /// domain as the raw packets. Polling never synthesizes a musical tick.
    pub fn poll(&mut self, now_ns: u64) -> MidiSyncState {
        let Some(last) = self.last_clock.or(self.started) else {
            return self.state;
        };
        let elapsed = now_ns.saturating_sub(last);
        let period = self.period();
        let timeout = period.map_or(STARTUP_TIMEOUT_NS, |p| (p * 2.5) as u64);
        if elapsed > timeout {
            self.forget_rate();
            if self.state.playing {
                self.state.playing = false;
                self.started = None;
                self.state.status = PulseStatus::Lost;
            } else if self.state.status != PulseStatus::Lost {
                self.state.status = PulseStatus::Acquiring;
            }
        } else if self.state.playing && period.is_some_and(|p| elapsed as f64 > 1.5 * p) {
            self.state.status = PulseStatus::Holdover;
        }
        self.state
    }

    /// Reject events from retired sources and non-monotonic captures.
    pub fn observe(&mut self, generation: u64, event: TimedMidiTransport) -> Option<MidiSyncState> {
        let time = event.timestamp_ns;
        if generation != self.generation || self.last_event.is_some_and(|prev| time < prev) {
            return None;
        }
        self.poll(time);
        self.last_event = Some(time);
        match event.kind {
            MidiTransport::Start => {
                self.state.clocks = 0;
                self.state.status = PulseStatus::Acquiring;
                self.start(time);
            }
            MidiTransport::Continue
                if self.state.status != PulseStatus::Lost && !self.state.playing =>
            {
                self.start(time)
            }
            MidiTransport::Stop => {
                self.started = None;
                self.state.playing = false;
            }
            MidiTransport::SongPosition(pointer) if self.mode == MidiSyncMode::Song => {
                self.state.clocks = u64::from(pointer) * 6;
                self.state.status = PulseStatus::Acquiring;
                self.last_clock = None;
                if self.state.playing {
                    self.started = Some(time);
                }
            }
            MidiTransport::Clock => self.pulse(time),
            _ => {}
        }
        Some(self.state)
    }

    fn start(&mut self, time: u64) {
        self.state.playing = true;
        self.started = Some(time);
        // Never infer a pulse across a transport discontinuity.
        self.last_clock = None;
    }

    fn pulse(&mut self, time: u64) {
        let mut clocks = 1;
        if let Some(last) = self.last_clock {
            let gap = (time - last) as f64;
            if gap == 0.0 {
                return;
            }
            if let Some(period) = self.period() {
                if gap < period * 0.5 {
                    return;
                }
                if gap > period * 1.5 {
                    clocks = 2;
                }
            }
            self.intervals.rotate_right(1);
            self.intervals[0] = gap / clocks as f64;
            self.count = (self.count + 1).min(WINDOW);
        }
        self.last_clock = Some(time);
        self.state.tempo_bpm = self.period().map(|p| 60e9 / (24.0 * p));
        if self.state.status != PulseStatus::Lost {
            self.state.status = if clocks == 2 {
                PulseStatus::Holdover
            } else if self.state.tempo_bpm.is_some() {
                PulseStatus::Locked
            } else {
                PulseStatus::Acquiring
            };
        }
        if self.state.playing {
            self.state.clocks = self.state.clocks.saturating_add(clocks);
            self.state.inferred_clocks = self.state.inferred_clocks.saturating_add(clocks - 1);
        }
    }
}
