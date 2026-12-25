//! Once-per-strike round robin for linked samples. The player decides whether
//! to accept a strike first. Copy its take into the owner of the note, then use
//! that same value for *all* microphones, attack layers and release tails.
//! Voice stealing or releasing an owner never draws a new take.
//!
//! ```
//! use manifold_pack_sampler::take_sequence::{TakeSequence, Domain};
//! let mut takes = TakeSequence::default();
//! // Availability is a bit per take, independent of the number of mics.
//! assert_eq!(takes.strike(Domain::Key(60), 0b111), Some(0));
//! assert_eq!(takes.strike(Domain::Key(60), 0b101), Some(2));
//! assert_eq!(takes.strike(Domain::Key(61), 0b111), Some(0));
//! ```

/// Independent sequence per instrument, MIDI key or articulation. Separate
/// instances can distinguish channels or groups that need different cycles.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Domain {
    Instrument,
    Key(u8),
    Articulation(u8),
}

impl Domain {
    fn slot(self) -> Option<usize> {
        match self {
            Self::Instrument => Some(0),
            Self::Key(k @ 0..=127) => Some(1 + k as usize),
            Self::Articulation(a @ 0..=127) => Some(129 + a as usize),
            _ => None,
        }
    }
}

/// Fixed snapshot layout. Byte 0 is global, 1..=128 are keys, 129..=256
/// are articulations. Each value is a zero-based starting position in 0..8.
pub const SNAPSHOT_BYTES: usize = 257;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TakeSequence {
    next: [u8; SNAPSHOT_BYTES],
}

impl Default for TakeSequence {
    fn default() -> Self {
        Self {
            next: [0; SNAPSHOT_BYTES],
        }
    }
}

impl TakeSequence {
    /// Pass a nonempty mask of eligible takes *after* validating the strike and
    /// reserving a voice. A missing take is skipped without drawing twice.
    /// Invalid domains and an empty mask leave the sequence untouched.
    pub fn strike(&mut self, domain: Domain, eligible: u8) -> Option<u8> {
        let cursor = &mut self.next[domain.slot()?];
        if eligible == 0 {
            return None;
        }
        let advance = eligible.rotate_right(u32::from(*cursor)).trailing_zeros() as u8;
        let take = (*cursor + advance) & 7;
        *cursor = (take + 1) & 7;
        Some(take)
    }

    pub fn reset(&mut self) {
        self.next.fill(0);
    }

    /// Live sequence only. A host saving held notes must also persist their
    /// captured takes and asset identities separately.
    pub fn snapshot(&self) -> &[u8; SNAPSHOT_BYTES] {
        &self.next
    }

    /// Atomic with respect to validation. Truncated or corrupt snapshots
    /// never partially alter a playing sequence.
    pub fn restore(&mut self, bytes: &[u8]) -> bool {
        if bytes.len() != SNAPSHOT_BYTES || bytes.iter().any(|&value| value > 7) {
            return false;
        }
        self.next.copy_from_slice(bytes);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::{Domain::*, *};

    #[test]
    fn every_mask_and_start_matches_a_linear_oracle() {
        let mut state = TakeSequence::default();
        for start in 0..8u8 {
            for mask in 0..=u8::MAX {
                state.next[0] = start;
                let expected = (0..8)
                    .map(|d| (start + d) % 8)
                    .find(|n| mask & (1 << n) != 0);
                assert_eq!(state.strike(Instrument, mask), expected);
                assert_eq!(state.next[0], expected.map_or(start, |n| (n + 1) % 8));
            }
        }
    }

    #[test]
    fn all_domains_are_independent_and_rejections_are_inert() {
        let mut state = TakeSequence::default();
        for n in 0..128 {
            assert_eq!(state.strike(Key(n), 7), Some(0));
            assert_eq!(state.strike(Articulation(n), 7), Some(0));
        }
        assert_eq!(state.strike(Instrument, 7), Some(0));
        assert_eq!(state.snapshot(), &[1; SNAPSHOT_BYTES]);
        for d in [Key(128), Articulation(255)] {
            assert_eq!(state.strike(d, 7), None);
        }
        assert_eq!(state.strike(Key(60), 0), None);
        for bytes in [&[8; SNAPSHOT_BYTES][..], &[0; 256], &[0; 258]] {
            assert!(!state.restore(bytes));
        }
        assert_eq!(state.snapshot(), &[1; SNAPSHOT_BYTES]);
    }

    #[test]
    fn restore_replays_ten_thousand_strikes_across_skips_and_voice_steals() {
        let mut state = TakeSequence::default();
        let mut replay = TakeSequence::default();
        let mut ring = [None; 5];
        for i in 0..10_000 {
            let key = Key((i % 3) as u8);
            let mask = if i % 17 == 0 { 0b101 } else { 0b111 };
            if i % 13 == 0 {
                let bytes = *state.snapshot();
                replay.reset();
                assert!(replay.restore(&bytes));
            }
            let take = state.strike(key, mask).unwrap();
            assert_eq!(replay.strike(key, mask), Some(take));
            // The player overwrites a much smaller voice ring than the
            // sequence domain count, at a different period from the takes.
            if let Some((prev, selected)) = ring[i % 5].replace((i, take)) {
                assert_eq!(prev, i - 5);
                assert!(selected < 3);
            }
        }
        state.reset();
        assert_eq!(state, TakeSequence::default());
    }
}
