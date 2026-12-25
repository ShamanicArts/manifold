//! Bounded layered instrument selection, independent of PCM storage and playback.
//!
//! Build a map on the control thread. At note-on, resolve *both* phases against
//! the same key, strike velocity and articulation. Later edits or key switches
//! affect new attacks only. Keep the backing assets for any captured IDs alive
//! until their users finish playing.
//!
//! ```
//! use manifold_pack_sampler::region_selector::{Region, RegionSelector, Trigger};
//!
//! let attack = Region {
//!     id: 12, key: [60, 72], velocity: [80, 127], articulation: Some(2),
//!     trigger: Trigger::Attack, gain: 1.0,
//! };
//! let release = Region { id: 13, trigger: Trigger::Release, ..attack };
//! let mut sampler = RegionSelector::new(&[attack, release]).unwrap();
//! let layers = sampler.attack(101, 60, 100, 2).unwrap();
//! assert_eq!(layers.as_slice()[0].id, 12);
//! assert_eq!(sampler.release(101).as_slice()[0].id, 13);
//! assert!(sampler.release(101).is_empty());
//! ```

/// Maximum rows in a prepared table, including release rows.
pub const MAX_REGIONS: usize = 512;
/// Layer limit per phase. Over-budget strikes fail before sounding any layers.
pub const MAX_LAYERS: usize = 8;
/// Active note identities, independent of the number of voices in the player.
pub const MAX_HELD: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trigger {
    Attack,
    Release,
}

/// Both ranges are inclusive 7-bit MIDI values. `None` matches any articulation.
/// Gain is linear and independent of the player's velocity curve.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Region {
    pub id: u32,
    pub key: [u8; 2],
    pub velocity: [u8; 2],
    pub articulation: Option<u8>,
    pub trigger: Trigger,
    pub gain: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Layer {
    pub id: u32,
    pub gain: f32,
}

/// Copyable, stack-resident result in map declaration order.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Selection {
    layers: [Layer; MAX_LAYERS],
    len: usize,
}

impl Selection {
    pub fn as_slice(&self) -> &[Layer] {
        &self.layers[..self.len]
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    // Only the fixed MIDI adapter uses the one-based lane ID as a take index.
    pub(crate) fn retain_take(&mut self, count: u8, take: u8) {
        let mut kept = 0;
        for index in 0..self.len {
            let layer = self.layers[index];
            if (layer.id as u8 - 1) % count == take {
                self.layers[kept] = layer;
                kept += 1;
            }
        }
        self.len = kept;
    }

    fn push(&mut self, region: Region) -> Result<(), SelectorError> {
        let slot = self
            .layers
            .get_mut(self.len)
            .ok_or(SelectorError::TooManyLayers)?;
        *slot = Layer {
            id: region.id,
            gain: region.gain,
        };
        self.len += 1;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelectorError {
    TooManyRegions,
    InvalidRegion(u32),
    DuplicateRegion(u32),
    InvalidStrike,
    DuplicateNote(i32),
    TooManyLayers,
    NoFreeNote,
}

impl std::fmt::Display for SelectorError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TooManyRegions => write!(f, "more than {MAX_REGIONS} regions"),
            Self::InvalidRegion(id) => write!(f, "invalid ranges or gain for region {id}"),
            Self::DuplicateRegion(id) => write!(f, "duplicate region ID {id}"),
            Self::InvalidStrike => f.write_str("key or velocity outside 0..=127"),
            Self::DuplicateNote(id) => write!(f, "note ID {id} already active"),
            Self::TooManyLayers => write!(f, "more than {MAX_LAYERS} layers in one phase"),
            Self::NoFreeNote => write!(f, "all {MAX_HELD} note slots in use"),
        }
    }
}

impl std::error::Error for SelectorError {}

#[derive(Clone, Copy, Default)]
pub(crate) struct Strike {
    pub(crate) attack: Selection,
    pub(crate) release: Selection,
}

// Both the public player API and the MIDI router call this same pure decision.
pub(crate) fn select(
    regions: impl Iterator<Item = Region>,
    key: u8,
    velocity: u8,
    articulation: u8,
) -> Result<Strike, SelectorError> {
    if key > 127 || velocity > 127 {
        return Err(SelectorError::InvalidStrike);
    }
    let mut hit = Strike::default();
    for region in regions {
        if !(region.key[0]..=region.key[1]).contains(&key)
            || !(region.velocity[0]..=region.velocity[1]).contains(&velocity)
            || region.articulation.is_some_and(|a| a != articulation)
        {
            continue;
        }
        match region.trigger {
            Trigger::Attack => hit.attack.push(region)?,
            Trigger::Release => hit.release.push(region)?,
        }
    }
    Ok(hit)
}

#[derive(Clone, Copy)]
struct Held {
    id: i32,
    release: Selection,
}

/// Owns a prepared map and a bounded list of pending releases. The caller
/// assigns an unambiguous ID per note, across all channels and instruments
/// sharing this selector. Never recycle an ID while a stale off could arrive.
pub struct RegionSelector {
    regions: Box<[Region]>,
    held: Box<[Option<Held>]>,
}

fn prepare(regions: &[Region]) -> Result<Box<[Region]>, SelectorError> {
    if regions.len() > MAX_REGIONS {
        return Err(SelectorError::TooManyRegions);
    }
    for (i, region) in regions.iter().enumerate() {
        let valid = |[lo, hi]: [u8; 2]| lo <= hi && hi <= 127;
        if !valid(region.key)
            || !valid(region.velocity)
            || !region.gain.is_finite()
            || region.gain < 0.0
        {
            return Err(SelectorError::InvalidRegion(region.id));
        }
        if regions[..i].iter().any(|r| r.id == region.id) {
            return Err(SelectorError::DuplicateRegion(region.id));
        }
    }
    Ok(regions.into())
}

impl RegionSelector {
    /// Control thread only. An empty map is valid and never claims any notes.
    pub fn new(regions: &[Region]) -> Result<Self, SelectorError> {
        Ok(Self {
            regions: prepare(regions)?,
            held: vec![None; MAX_HELD].into_boxed_slice(),
        })
    }

    /// Control thread only. Invalid replacements leave the previous mapping
    /// intact. Existing notes still hold their original release IDs and gains.
    pub fn replace_regions(&mut self, regions: &[Region]) -> Result<(), SelectorError> {
        self.regions = prepare(regions)?;
        Ok(())
    }

    /// Real-time safe. An empty result may still have release-only layers.
    /// Pair every accepted attack with `release` or `cancel`. On error no
    /// state changes, so the caller can choose its own voice stealing policy.
    pub fn attack(
        &mut self,
        note_id: i32,
        key: u8,
        velocity: u8,
        articulation: u8,
    ) -> Result<Selection, SelectorError> {
        if self.held.iter().flatten().any(|note| note.id == note_id) {
            return Err(SelectorError::DuplicateNote(note_id));
        }
        let hit = select(self.regions.iter().copied(), key, velocity, articulation)?;
        if !hit.attack.is_empty() || !hit.release.is_empty() {
            let slot = self
                .held
                .iter_mut()
                .find(|slot| slot.is_none())
                .ok_or(SelectorError::NoFreeNote)?;
            *slot = Some(Held {
                id: note_id,
                release: hit.release,
            });
        }
        Ok(hit.attack)
    }

    /// Real-time safe. Ignores unmatched and repeated note-offs.
    pub fn release(&mut self, note_id: i32) -> Selection {
        self.held
            .iter_mut()
            .find(|slot| slot.is_some_and(|note| note.id == note_id))
            .and_then(Option::take)
            .map(|note| note.release)
            .unwrap_or_default()
    }

    /// Real-time safe. A stolen or choked note must not start a release layer.
    pub fn cancel(&mut self, note_id: i32) {
        let _ = self.release(note_id);
    }

    pub fn reset(&mut self) {
        self.held.fill(None);
    }

    pub fn active_notes(&self) -> usize {
        self.held.iter().flatten().count()
    }
}

#[cfg(test)]
#[path = "region_selector_tests.rs"]
mod tests;
