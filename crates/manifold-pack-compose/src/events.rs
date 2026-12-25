//! Sample-time logic shared by native instruments and the compose pack.
//!
//! A gate describes *how long*. An attack describes *when*, even when the
//! previous gate is still high. Counter state advances on events, independent
//! of the host's callback size or tempo.

/// One monophonic lane. Set the events for one sample, then call [Self::tick].
/// Multiple attacks in the same sample coalesce into a single pulse. Use
/// separate lanes or an event stream to represent simultaneous attacks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AttackGate {
    pending: bool,
    held: bool,
}

impl AttackGate {
    /// Continue a gate across render spans, without synthesizing an onset.
    pub fn from_held(held: bool) -> Self {
        Self {
            held,
            pending: false,
        }
    }

    /// Strike or retrigger. A high gate does not suppress an attack.
    pub fn attack(&mut self) {
        self.pending = true;
        self.held = true;
    }

    /// Lower the gate without cancelling a strike at the same sample.
    pub fn release(&mut self) {
        self.held = false;
    }

    /// Emit `(trigger, gate)`. Only the trigger is consumed.
    pub fn tick(&mut self) -> (bool, bool) {
        (std::mem::take(&mut self.pending), self.held)
    }

    /// Clear a pending trigger as well as the gate.
    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

/// Count irregular rising edges. The held output is the *post-event*
/// index in `0..length`. From reset, the Nth pulse of a unit-step counter
/// of length N produces `(0, true)`. Reset has priority on a tie.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EventCounter {
    index: u32,
    length: u32,
    step: u32,
    clock_high: bool,
    reset_high: bool,
}

impl Default for EventCounter {
    fn default() -> Self {
        Self::new(4)
    }
}

impl EventCounter {
    /// A range representable exactly at the floating-point control ports.
    pub const LIMIT: u32 = 65_536;

    /// Clamp the length to 1..=65,536, start at index zero and increment by one.
    pub fn new(length: u32) -> Self {
        Self {
            length: length.clamp(1, Self::LIMIT),
            index: 0,
            step: 1,
            clock_high: false,
            reset_high: false,
        }
    }

    pub fn index(&self) -> u32 {
        self.index
    }

    pub fn length(&self) -> u32 {
        self.length
    }

    pub fn step(&self) -> u32 {
        self.step
    }

    /// Readdress the held value without inventing a wrap.
    pub fn set_length(&mut self, length: u32) {
        self.length = length.clamp(1, Self::LIMIT);
        self.index %= self.length;
    }

    /// A stride crossing several periods still generates one wrap at that event.
    pub fn set_step(&mut self, step: u32) {
        self.step = step.clamp(1, Self::LIMIT);
    }

    /// Reset count and both edge detectors. Retain length and step.
    pub fn reset(&mut self) {
        self.index = 0;
        self.clock_high = false;
        self.reset_high = false;
    }

    /// Advance one discrete event, without interpreting it as a level.
    /// Use this for a stream of already separated attacks.
    pub fn advance(&mut self) -> (u32, bool) {
        let next = self.index + self.step;
        self.index = next % self.length;
        (self.index, next >= self.length)
    }

    /// Sample both gates. Only rising edges act. Holding reset high does
    /// not suppress later clocks, and a coincident clock edge is consumed.
    pub fn tick(&mut self, clock_high: bool, reset_high: bool) -> (u32, bool) {
        let clock = clock_high && !self.clock_high;
        let reset = reset_high && !self.reset_high;
        self.clock_high = clock_high;
        self.reset_high = reset_high;
        if reset {
            self.index = 0;
        } else if clock {
            return self.advance();
        }
        (self.index, false)
    }

    pub(crate) fn transfer_history(&mut self, previous: &Self) {
        self.index = previous.index % self.length;
        self.clock_high = previous.clock_high;
        self.reset_high = previous.reset_high;
    }
}
