//! Bounded world-space voice selection for first-order Ambisonics.
//!
//! On the scene thread, create an [`EmitterPool`], update emitter poses, then
//! [schedule](EmitterPool::schedule) an immutable [`VoicePlan`] for the next
//! block. Transfer it through the host's snapshot handoff. Only the selected
//! slots cross into [`EmitterRenderer`]. No scene scan or sorting runs there.
//! All timestamps and source positions are in graph-rate frames. The caller
//! provides one random-access mono sample per rendered voice. Keep replaced
//! sample generations available until the release fade ends. Stateful sources
//! require a separate reconstruction or simulation policy.
//!
//! The directional gains use the same ACN/SN3D W,Y,Z,X order as FoaEncoder.
//! Feed each shared room send to one FoaReverb, mix returns with the direct
//! field and rotate/decode once per listener.

use std::cmp::Ordering;

/// Stable even when a removed source's table slot is reused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EmitterId {
    index: usize,
    generation: u64,
}

/// How a source behaves when it loses its rendering slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VirtualPolicy {
    /// Keep the original clock. A non-looping sound can finish while virtual.
    Advance,
    /// Freeze at the scene decision frame until selected again.
    Pause,
    /// Return to frame zero on each new selection.
    Restart,
}

/// Immutable voice metadata. Looping wraps the half-open tail after the
/// first playthrough. The seed and asset identifier survive virtualization.
#[derive(Debug, Clone, Copy)]
pub struct Emitter {
    pub asset: u64,
    pub seed: u64,
    pub start_frame: u64,
    pub length: u64,
    pub loop_start: Option<u64>,
    pub policy: VirtualPolicy,
}

/// Gains are linear. A closed door may attenuate the direct path without
/// muting the room. Use positive azimuth toward the left, in radians.
#[derive(Debug, Clone, Copy)]
pub struct Pose {
    pub azimuth: f32,
    pub elevation: f32,
    pub distance_m: f32,
    pub level: f32,
    pub transmission: f32,
    pub room: Option<usize>,
    pub send: f32,
    /// Multiplies ranking only. Use 1 for unweighted loudness.
    pub salience: f32,
    /// Eligible for reserved speech or warning slots.
    pub priority: bool,
}
impl Default for Pose {
    fn default() -> Self {
        Self {
            azimuth: 0.,
            elevation: 0.,
            distance_m: 1.,
            level: 1.,
            transmission: 1.,
            room: None,
            send: 0.,
            salience: 1.,
            priority: false,
        }
    }
}

/// All capacities are fixed at construction.
#[derive(Debug, Clone, Copy)]
pub struct VoiceBudget {
    pub voices: usize,
    pub reserved: usize,
    pub rooms: usize,
    /// Reserved priority voices may preempt a lower-priority hold.
    pub hold_frames: u64,
    /// Relative ranking bonus for a currently selected voice.
    pub hysteresis: f32,
    /// Per-side linear fade and movement smoothing, in frames.
    pub fade_frames: u32,
}
impl VoiceBudget {
    fn valid(self) -> bool {
        self.voices > 0
            && self.voices <= (isize::MAX as usize) / std::mem::size_of::<Slot>()
            && self.reserved <= self.voices
            && self.fade_frames > 0
            && self.hysteresis.is_finite()
            && self.hysteresis >= 0.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SceneError {
    InvalidBudget,
    InvalidPose,
    InvalidSource,
    Full,
    UnknownEmitter,
    StalePlan,
    FuturePlan,
    CapacityMismatch,
}

#[derive(Clone, Copy)]
struct Entry {
    id: EmitterId,
    source: Emitter,
    pose: Pose,
    age: u64,
    selected_at: Option<u64>,
}
impl Entry {
    fn sample(self, advance: u64) -> Option<VoiceSample> {
        let age = self.age.saturating_add(advance);
        let source_frame = if age < self.source.length {
            age
        } else {
            let start = self.source.loop_start?;
            start + (age - start) % (self.source.length - start)
        };
        Some(VoiceSample {
            id: self.id,
            asset: self.source.asset,
            seed: self.source.seed,
            age,
            source_frame,
        })
    }
}

/// Reconstruct phase from `source_frame` and a non-looping envelope from `age`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VoiceSample {
    pub id: EmitterId,
    pub asset: u64,
    pub seed: u64,
    pub age: u64,
    pub source_frame: u64,
}

#[derive(Clone, Copy)]
struct Candidate {
    id: EmitterId,
    held: bool,
    score: f64,
    priority: bool,
}
fn rank(a: &Candidate, b: &Candidate) -> Ordering {
    b.held
        .cmp(&a.held)
        .then_with(|| b.score.total_cmp(&a.score))
        .then_with(|| a.id.generation.cmp(&b.id.generation))
}

#[derive(Clone, Copy)]
struct Assignment {
    source: Entry,
    frame: u64,
    direct: [f32; 4],
    room: [f32; 4],
}

/// Allocate separate snapshots for the producer and consumer at preparation
/// time. The renderer copies assignments during apply and keeps no reference.
pub struct VoicePlan {
    slots: Box<[Option<Assignment>]>,
    rooms: usize,
    time: Option<(u64, u64)>,
}
impl VoicePlan {
    /// Voice order is stable under changes of rank among retained sources.
    pub fn voices(&self) -> impl Iterator<Item = VoiceSample> + '_ {
        self.slots
            .iter()
            .flatten()
            .filter_map(|a| a.source.sample(0))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SceneStats {
    pub selected: usize,
    pub virtualized: usize,
    pub promoted: usize,
    pub demoted: usize,
}

pub struct EmitterPool {
    budget: VoiceBudget,
    entries: Box<[Option<Entry>]>,
    free: Vec<usize>,
    generation: u64,
    candidates: Vec<Candidate>,
    retained: Box<[Option<EmitterId>]>,
    time: Option<(u64, u64)>,
}

impl Pose {
    fn gains(self) -> (f32, f32) {
        let d = self.distance_m.max(1.);
        let direct = self.level * self.transmission / d;
        let room = if self.room.is_some() {
            self.level * self.send / d.sqrt()
        } else {
            0.
        };
        (direct, room)
    }
    fn valid(self, rooms: usize) -> bool {
        self.azimuth.is_finite()
            && self.elevation.is_finite()
            && self.distance_m.is_finite()
            && self.distance_m >= 0.
            && self.level.is_finite()
            && self.level >= 0.
            && self.salience.is_finite()
            && self.salience >= 0.
            && (0.0..=1.0).contains(&self.transmission)
            && (0.0..=1.0).contains(&self.send)
            && self.room.is_none_or(|index| index < rooms)
    }
}

impl EmitterPool {
    pub fn new(capacity: usize, budget: VoiceBudget) -> Result<Self, SceneError> {
        if !budget.valid()
            || capacity < budget.voices
            || capacity > (isize::MAX as usize) / std::mem::size_of::<Option<Entry>>()
        {
            return Err(SceneError::InvalidBudget);
        }
        Ok(Self {
            budget,
            entries: vec![None; capacity].into_boxed_slice(),
            free: (0..capacity).rev().collect(),
            generation: 0,
            candidates: Vec::with_capacity(capacity),
            retained: vec![None; budget.voices].into_boxed_slice(),
            time: None,
        })
    }
    pub fn plan(&self) -> VoicePlan {
        VoicePlan {
            slots: vec![None; self.budget.voices].into_boxed_slice(),
            rooms: self.budget.rooms,
            time: None,
        }
    }
    pub fn insert(&mut self, source: Emitter, pose: Pose) -> Result<EmitterId, SceneError> {
        if source.length == 0 || source.loop_start.is_some_and(|f| f >= source.length) {
            return Err(SceneError::InvalidSource);
        }
        if !pose.valid(self.budget.rooms) {
            return Err(SceneError::InvalidPose);
        }
        let generation = self.generation.checked_add(1).ok_or(SceneError::Full)?;
        let index = self.free.pop().ok_or(SceneError::Full)?;
        self.generation = generation;
        let id = EmitterId { index, generation };
        self.entries[index] = Some(Entry {
            id,
            source,
            pose,
            age: 0,
            selected_at: None,
        });
        Ok(id)
    }
    fn entry(&mut self, id: EmitterId) -> Result<&mut Entry, SceneError> {
        self.entries
            .get_mut(id.index)
            .and_then(Option::as_mut)
            .filter(|e| e.id == id)
            .ok_or(SceneError::UnknownEmitter)
    }
    pub fn remove(&mut self, id: EmitterId) -> Result<(), SceneError> {
        self.entry(id)?;
        self.entries[id.index] = None;
        self.free.push(id.index);
        Ok(())
    }
    pub fn set_pose(&mut self, id: EmitterId, pose: Pose) -> Result<(), SceneError> {
        if !pose.valid(self.budget.rooms) {
            return Err(SceneError::InvalidPose);
        }
        self.entry(id)?.pose = pose;
        Ok(())
    }

    /// Advance virtual clocks, rank by audible gain and publish at most K
    /// voices. Requires monotone frame and topology revision. Unused priority
    /// seats are returned to the general pool. No heap growth after prepare.
    pub fn schedule(
        &mut self,
        frame: u64,
        revision: u64,
        plan: &mut VoicePlan,
    ) -> Result<SceneStats, SceneError> {
        let b = self.budget;
        if plan.slots.len() != b.voices || plan.rooms != b.rooms {
            return Err(SceneError::CapacityMismatch);
        }
        if self.time.is_some_and(|(f, r)| frame < f || revision < r) {
            return Err(SceneError::StalePlan);
        }
        let elapsed = self.time.map_or(0, |(f, _)| frame - f);
        self.time = Some((frame, revision));
        self.candidates.clear();
        let mut live = 0;
        for entry in self.entries.iter_mut().flatten() {
            let source = entry.source;
            if source.start_frame > frame {
                continue;
            }
            if source.loop_start.is_none() && entry.age >= source.length {
                continue;
            }
            match source.policy {
                VirtualPolicy::Advance => entry.age = frame - source.start_frame,
                VirtualPolicy::Pause | VirtualPolicy::Restart if entry.selected_at.is_some() => {
                    entry.age = entry.age.saturating_add(elapsed)
                }
                VirtualPolicy::Restart => entry.age = 0,
                VirtualPolicy::Pause => {}
            }
            if entry.sample(0).is_none() {
                continue;
            }
            live += 1;
            let (dry, send) = entry.pose.gains();
            let mut score = f64::from(dry.max(send)) * f64::from(entry.pose.salience);
            if score == 0.0 {
                continue;
            }
            if entry.selected_at.is_some() {
                score *= 1. + f64::from(b.hysteresis);
            }
            self.candidates.push(Candidate {
                id: entry.id,
                score,
                priority: entry.pose.priority,
                held: entry.selected_at.is_some_and(|t| frame - t < b.hold_frames),
            });
        }
        let count = self.candidates.len().min(b.voices);
        if count > 0 && self.candidates.len() > count {
            let reserved = b.reserved.min(count);
            if reserved > 0 {
                self.candidates.select_nth_unstable_by(reserved, |a, b| {
                    b.priority.cmp(&a.priority).then_with(|| rank(a, b))
                });
            }
            self.candidates[reserved..].select_nth_unstable_by(count - reserved, rank);
        }
        self.candidates.truncate(count);
        self.candidates.sort_unstable_by(rank);
        let mut demoted = 0;
        for current in &mut self.retained {
            let Some(id) = *current else { continue };
            if !self.candidates.iter().any(|c| c.id == id) {
                *current = None;
                if let Some(e) = self.entries[id.index].as_mut().filter(|e| e.id == id) {
                    e.selected_at = None;
                }
                demoted += 1;
            }
        }
        let mut promoted = 0;
        let mut vacant = self.retained.iter_mut().filter(|s| s.is_none());
        for choice in &self.candidates {
            let e = self.entries[choice.id.index].as_mut().unwrap();
            if e.selected_at.is_none() {
                *vacant.next().unwrap() = Some(choice.id);
                e.selected_at = Some(frame);
                promoted += 1;
            }
        }
        for (slot, id) in plan.slots.iter_mut().zip(&self.retained) {
            *slot = id.map(|id| {
                let source = self.entries[id.index].unwrap();
                let pose = source.pose;
                let (sa, ca) = pose.azimuth.sin_cos();
                let (se, ce) = pose.elevation.sin_cos();
                let direction = [1., sa * ce, se, ca * ce];
                let (direct, send) = pose.gains();
                Assignment {
                    source,
                    frame,
                    direct: direction.map(|x| x * direct),
                    room: direction.map(|x| x * send),
                }
            });
        }
        plan.time = self.time;
        Ok(SceneStats {
            selected: count,
            virtualized: live - count,
            promoted,
            demoted,
        })
    }
}

#[derive(Default, Clone, Copy)]
struct Slot {
    live: Option<Assignment>,
    target: Option<Assignment>,
    gain: u32,
    moving: u32,
}

impl Assignment {
    fn continues(self, other: Self) -> bool {
        self.source.id == other.source.id
            && self.source.pose.room == other.source.pose.room
            && self
                .source
                .age
                .saturating_add(other.frame.saturating_sub(self.frame))
                == other.source.age
    }
}

/// Audio-side renderer. Replacements release before the new voice fades in,
/// so even a complete scene change calls the source at most K times per
/// frame. Selection clocks advance during the handoff. A very short strike
/// can expire in that interval. Choose the fade and reserved slots accordingly.
pub struct EmitterRenderer {
    slots: Box<[Slot]>,
    budget: VoiceBudget,
    frame: u64,
    time: Option<(u64, u64)>,
}

impl EmitterRenderer {
    pub fn new(budget: VoiceBudget, start: u64) -> Result<Self, SceneError> {
        if !budget.valid() {
            return Err(SceneError::InvalidBudget);
        }
        Ok(Self {
            slots: vec![Slot::default(); budget.voices].into_boxed_slice(),
            budget,
            frame: start,
            time: None,
        })
    }

    pub fn frame(&self) -> u64 {
        self.frame
    }

    /// Accept a snapshot at a callback boundary. Reject older topology
    /// revisions and stale timestamps without changing any voice. A late
    /// plan catches up to the local clock instead of replaying old attacks.
    pub fn apply(&mut self, plan: &VoicePlan) -> Result<(), SceneError> {
        if self.slots.len() != plan.slots.len() || self.budget.rooms != plan.rooms {
            return Err(SceneError::CapacityMismatch);
        }
        let (frame, revision) = plan.time.ok_or(SceneError::StalePlan)?;
        if frame > self.frame {
            return Err(SceneError::FuturePlan);
        }
        if self.time.is_some_and(|(f, r)| frame < f || revision < r) {
            return Err(SceneError::StalePlan);
        }
        // A virtual source may be promoted into another slot before its
        // release completes. Move that tail instead of rendering it twice.
        for (i, desired) in plan.slots.iter().enumerate() {
            if let Some(target) = desired
                && !self.slots[i]
                    .live
                    .is_some_and(|a| a.source.id == target.source.id)
                && let Some(old) = self
                    .slots
                    .iter()
                    .position(|s| s.live.is_some_and(|a| a.source.id == target.source.id))
            {
                self.slots.swap(i, old);
            }
        }
        for (slot, target) in self.slots.iter_mut().zip(&plan.slots) {
            // Repeating the same pose in smaller callback partitions must
            // not restart an in-progress interpolation.
            if !matches!((slot.target,*target),(Some(old),Some(new)) if
                old.continues(new) && old.direct==new.direct && old.room==new.room)
            {
                slot.moving = self.budget.fade_frames;
            }
            slot.target = *target;
        }
        self.time = plan.time;
        Ok(())
    }

    /// Render a world-space direct field and overwrite one FOA frame per
    /// shared room. Supply a real-time-safe provider for graph-rate mono PCM.
    /// An empty slot never calls it. Non-finite samples are treated as silence.
    pub fn render_frame(
        &mut self,
        rooms: &mut [[f32; 4]],
        mut source: impl FnMut(VoiceSample) -> f32,
    ) -> Result<[f32; 4], SceneError> {
        if rooms.len() != self.budget.rooms {
            return Err(SceneError::CapacityMismatch);
        }
        rooms.fill([0.; 4]);
        let mut direct = [0.; 4];
        let fade = self.budget.fade_frames;
        for slot in &mut self.slots {
            if slot.live.is_none() {
                slot.live = slot.target;
                slot.moving = 0;
            }
            let Some(live) = &mut slot.live else {
                continue;
            };
            if let Some(target) = slot.target.as_ref().filter(|t| live.continues(**t)) {
                slot.gain = slot.gain.saturating_add(1).min(fade);
                if slot.moving > 0 {
                    let step = 1.0 / slot.moving as f32;
                    for c in 0..4 {
                        live.direct[c] += (target.direct[c] - live.direct[c]) * step;
                        live.room[c] += (target.room[c] - live.room[c]) * step;
                    }
                    slot.moving -= 1;
                }
            } else {
                slot.gain = slot.gain.saturating_sub(1);
                if slot.gain == 0 {
                    slot.live = None;
                    continue;
                }
            }
            let Some(voice) = live.source.sample(self.frame - live.frame) else {
                continue;
            };
            let sample = source(voice);
            if !sample.is_finite() {
                continue;
            }
            let x = sample * (slot.gain as f32 / fade as f32);
            for (dst, weight) in direct.iter_mut().zip(live.direct) {
                *dst += x * weight;
            }
            if let Some(room) = live.source.pose.room {
                for (dst, weight) in rooms[room].iter_mut().zip(live.room) {
                    *dst += x * weight;
                }
            }
        }
        self.frame = self.frame.saturating_add(1);
        Ok(direct)
    }
}
