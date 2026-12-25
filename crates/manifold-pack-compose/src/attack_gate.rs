//! Sample-time logic shared by native instruments and the compose pack.
//!
//! A gate describes *how long*. An attack describes *when*, even when the
//! previous gate is still high.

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
