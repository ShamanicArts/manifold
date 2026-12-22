//! Checked aggregate resource admission accounting and high-water telemetry.
//!
//! Off-audio control and preparation paths charge every bounded runtime
//! resource together using strictly checked arithmetic (`checked_add` /
//! `checked_mul`):
//! - decoded assets (PCM samples, wavetables, IRs, partial tables)
//! - voice counts and voice state storage
//! - graph signal buffers
//! - Plugin Delay Compensation (PDC) aligner rings
//! - event / automation scratch queues
//! - script VM reachable heap
//! - retained retired generations awaiting reclamation
//!
//! Exceeding any per-instance or aggregate limit — or triggering arithmetic
//! overflow — rejects the candidate **before publication** without mutating
//! active ledger state. Hosts supply explicit [`ResourceLimits`] rather than
//! relying on hardcoded production guesses.

use std::collections::BTreeMap;

use serde_json::{Value, json};

/// Category of a bounded runtime resource checked by [`ResourceLedger`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResourceCategory {
    TotalBytes,
    DecodedResourcesBytes,
    Voices,
    VoiceStateBytes,
    GraphBufferBytes,
    PdcAlignerBytes,
    EventAndScratchBytes,
    ScriptHeapBytes,
    RetainedGenerations,
    RetainedGenerationsBytes,
}

impl ResourceCategory {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::TotalBytes => "total_bytes",
            Self::DecodedResourcesBytes => "decoded_resources_bytes",
            Self::Voices => "voices",
            Self::VoiceStateBytes => "voice_state_bytes",
            Self::GraphBufferBytes => "graph_buffer_bytes",
            Self::PdcAlignerBytes => "pdc_aligner_bytes",
            Self::EventAndScratchBytes => "event_and_scratch_bytes",
            Self::ScriptHeapBytes => "script_heap_bytes",
            Self::RetainedGenerations => "retained_generations",
            Self::RetainedGenerationsBytes => "retained_generations_bytes",
        }
    }
}

/// Complete checked resource footprint for one device/graph instance (or an
/// aggregate sum across instances).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ResourceCharge {
    pub decoded_resources_bytes: usize,
    pub voices: usize,
    pub voice_state_bytes: usize,
    pub graph_buffer_bytes: usize,
    pub pdc_aligner_bytes: usize,
    pub event_and_scratch_bytes: usize,
    pub script_heap_bytes: usize,
    pub retained_generations: usize,
    pub retained_generations_bytes: usize,
}

impl ResourceCharge {
    /// Checked sum of every byte-denominated category in this charge.
    pub fn checked_total_bytes(&self) -> Result<usize, ResourceBudgetError> {
        self.decoded_resources_bytes
            .checked_add(self.voice_state_bytes)
            .and_then(|v| v.checked_add(self.graph_buffer_bytes))
            .and_then(|v| v.checked_add(self.pdc_aligner_bytes))
            .and_then(|v| v.checked_add(self.event_and_scratch_bytes))
            .and_then(|v| v.checked_add(self.script_heap_bytes))
            .and_then(|v| v.checked_add(self.retained_generations_bytes))
            .ok_or(ResourceBudgetError::ArithmeticOverflow)
    }

    /// Checked component-wise sum of two charges.
    pub fn checked_add(self, rhs: Self) -> Result<Self, ResourceBudgetError> {
        let sum = Self {
            decoded_resources_bytes: self
                .decoded_resources_bytes
                .checked_add(rhs.decoded_resources_bytes)
                .ok_or(ResourceBudgetError::ArithmeticOverflow)?,
            voices: self
                .voices
                .checked_add(rhs.voices)
                .ok_or(ResourceBudgetError::ArithmeticOverflow)?,
            voice_state_bytes: self
                .voice_state_bytes
                .checked_add(rhs.voice_state_bytes)
                .ok_or(ResourceBudgetError::ArithmeticOverflow)?,
            graph_buffer_bytes: self
                .graph_buffer_bytes
                .checked_add(rhs.graph_buffer_bytes)
                .ok_or(ResourceBudgetError::ArithmeticOverflow)?,
            pdc_aligner_bytes: self
                .pdc_aligner_bytes
                .checked_add(rhs.pdc_aligner_bytes)
                .ok_or(ResourceBudgetError::ArithmeticOverflow)?,
            event_and_scratch_bytes: self
                .event_and_scratch_bytes
                .checked_add(rhs.event_and_scratch_bytes)
                .ok_or(ResourceBudgetError::ArithmeticOverflow)?,
            script_heap_bytes: self
                .script_heap_bytes
                .checked_add(rhs.script_heap_bytes)
                .ok_or(ResourceBudgetError::ArithmeticOverflow)?,
            retained_generations: self
                .retained_generations
                .checked_add(rhs.retained_generations)
                .ok_or(ResourceBudgetError::ArithmeticOverflow)?,
            retained_generations_bytes: self
                .retained_generations_bytes
                .checked_add(rhs.retained_generations_bytes)
                .ok_or(ResourceBudgetError::ArithmeticOverflow)?,
        };
        let _ = sum.checked_total_bytes()?;
        Ok(sum)
    }

    /// Component-wise maximum used to maintain high-water telemetry.
    fn merge_max(&mut self, other: Self) {
        self.decoded_resources_bytes = self
            .decoded_resources_bytes
            .max(other.decoded_resources_bytes);
        self.voices = self.voices.max(other.voices);
        self.voice_state_bytes = self.voice_state_bytes.max(other.voice_state_bytes);
        self.graph_buffer_bytes = self.graph_buffer_bytes.max(other.graph_buffer_bytes);
        self.pdc_aligner_bytes = self.pdc_aligner_bytes.max(other.pdc_aligner_bytes);
        self.event_and_scratch_bytes = self
            .event_and_scratch_bytes
            .max(other.event_and_scratch_bytes);
        self.script_heap_bytes = self.script_heap_bytes.max(other.script_heap_bytes);
        self.retained_generations = self.retained_generations.max(other.retained_generations);
        self.retained_generations_bytes = self
            .retained_generations_bytes
            .max(other.retained_generations_bytes);
    }

    pub fn to_json(&self) -> Value {
        json!({
            "totalBytes": self.checked_total_bytes().ok(),
            "decodedResourcesBytes": self.decoded_resources_bytes,
            "voices": self.voices,
            "voiceStateBytes": self.voice_state_bytes,
            "graphBufferBytes": self.graph_buffer_bytes,
            "pdcAlignerBytes": self.pdc_aligner_bytes,
            "eventAndScratchBytes": self.event_and_scratch_bytes,
            "scriptHeapBytes": self.script_heap_bytes,
            "retainedGenerations": self.retained_generations,
            "retainedGenerationsBytes": self.retained_generations_bytes,
        })
    }
}

/// Host-configured admission ceilings (per-instance or aggregate).
/// `None` leaves a specific sub-category bounded only by `max_total_bytes`
/// (and checked `usize` arithmetic).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResourceLimits {
    pub max_total_bytes: usize,
    pub max_decoded_resources_bytes: Option<usize>,
    pub max_voices: Option<usize>,
    pub max_voice_state_bytes: Option<usize>,
    pub max_graph_buffer_bytes: Option<usize>,
    pub max_pdc_aligner_bytes: Option<usize>,
    pub max_event_and_scratch_bytes: Option<usize>,
    pub max_script_heap_bytes: Option<usize>,
    pub max_retained_generations: Option<usize>,
    pub max_retained_generations_bytes: Option<usize>,
}

impl ResourceLimits {
    /// Explicit total-byte budget with optional per-category refinements.
    pub const fn with_total_bytes(max_total_bytes: usize) -> Self {
        Self {
            max_total_bytes,
            max_decoded_resources_bytes: None,
            max_voices: None,
            max_voice_state_bytes: None,
            max_graph_buffer_bytes: None,
            max_pdc_aligner_bytes: None,
            max_event_and_scratch_bytes: None,
            max_script_heap_bytes: None,
            max_retained_generations: None,
            max_retained_generations_bytes: None,
        }
    }

    /// Unbounded except for checked `usize` overflow (for diagnostics/tests).
    pub const fn unlimited() -> Self {
        Self::with_total_bytes(usize::MAX)
    }

    pub const fn max_decoded_resources_bytes(mut self, limit: usize) -> Self {
        self.max_decoded_resources_bytes = Some(limit);
        self
    }

    pub const fn max_voices(mut self, limit: usize) -> Self {
        self.max_voices = Some(limit);
        self
    }

    pub const fn max_voice_state_bytes(mut self, limit: usize) -> Self {
        self.max_voice_state_bytes = Some(limit);
        self
    }

    pub const fn max_graph_buffer_bytes(mut self, limit: usize) -> Self {
        self.max_graph_buffer_bytes = Some(limit);
        self
    }

    pub const fn max_pdc_aligner_bytes(mut self, limit: usize) -> Self {
        self.max_pdc_aligner_bytes = Some(limit);
        self
    }

    pub const fn max_event_and_scratch_bytes(mut self, limit: usize) -> Self {
        self.max_event_and_scratch_bytes = Some(limit);
        self
    }

    pub const fn max_script_heap_bytes(mut self, limit: usize) -> Self {
        self.max_script_heap_bytes = Some(limit);
        self
    }

    pub const fn max_retained_generations(mut self, limit: usize) -> Self {
        self.max_retained_generations = Some(limit);
        self
    }

    pub const fn max_retained_generations_bytes(mut self, limit: usize) -> Self {
        self.max_retained_generations_bytes = Some(limit);
        self
    }

    fn check(&self, charge: &ResourceCharge) -> Result<(), (ResourceCategory, usize, usize)> {
        let total = charge.checked_total_bytes().map_err(|_| {
            (
                ResourceCategory::TotalBytes,
                usize::MAX,
                self.max_total_bytes,
            )
        })?;
        if total > self.max_total_bytes {
            return Err((ResourceCategory::TotalBytes, total, self.max_total_bytes));
        }
        let checks = [
            (
                ResourceCategory::DecodedResourcesBytes,
                charge.decoded_resources_bytes,
                self.max_decoded_resources_bytes,
            ),
            (ResourceCategory::Voices, charge.voices, self.max_voices),
            (
                ResourceCategory::VoiceStateBytes,
                charge.voice_state_bytes,
                self.max_voice_state_bytes,
            ),
            (
                ResourceCategory::GraphBufferBytes,
                charge.graph_buffer_bytes,
                self.max_graph_buffer_bytes,
            ),
            (
                ResourceCategory::PdcAlignerBytes,
                charge.pdc_aligner_bytes,
                self.max_pdc_aligner_bytes,
            ),
            (
                ResourceCategory::EventAndScratchBytes,
                charge.event_and_scratch_bytes,
                self.max_event_and_scratch_bytes,
            ),
            (
                ResourceCategory::ScriptHeapBytes,
                charge.script_heap_bytes,
                self.max_script_heap_bytes,
            ),
            (
                ResourceCategory::RetainedGenerations,
                charge.retained_generations,
                self.max_retained_generations,
            ),
            (
                ResourceCategory::RetainedGenerationsBytes,
                charge.retained_generations_bytes,
                self.max_retained_generations_bytes,
            ),
        ];
        for (category, requested, limit) in checks {
            if let Some(limit) = limit
                && requested > limit
            {
                return Err((category, requested, limit));
            }
        }
        Ok(())
    }
}

/// Errors returned when resource admission fails before publication.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResourceBudgetError {
    ArithmeticOverflow,
    DuplicateInstance(u64),
    UnknownInstance(u64),
    ReplacementAlreadyStaged(u64),
    NoStagedReplacement(u64),
    /// A previous retired generation (or staged candidate on close) has not yet
    /// been reclaimed off the audio thread. Hosts must reclaim before staging a
    /// subsequent replacement or releasing the instance.
    RetirementBackpressure(u64),
    PerInstanceLimitExceeded {
        instance_id: u64,
        category: ResourceCategory,
        requested: usize,
        limit: usize,
    },
    AggregateLimitExceeded {
        instance_id: u64,
        category: ResourceCategory,
        requested: usize,
        limit: usize,
    },
}

/// High-water marks observed across the lifetime of a [`ResourceLedger`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ResourceHighWater {
    pub peak_total_bytes: usize,
    pub peak_per_category: ResourceCharge,
    pub peak_active_instances: usize,
    pub admitted_count: u64,
    pub rejected_count: u64,
}

impl ResourceHighWater {
    pub fn to_json(&self) -> Value {
        json!({
            "peakTotalBytes": self.peak_total_bytes,
            "peakPerCategory": self.peak_per_category.to_json(),
            "peakActiveInstances": self.peak_active_instances,
            "admittedCount": self.admitted_count,
            "rejectedCount": self.rejected_count,
        })
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct RetirementReservation {
    retained_generations: usize,
    retained_generations_bytes: usize,
}

impl RetirementReservation {
    fn from_active(active: ResourceCharge) -> Result<Self, ResourceBudgetError> {
        let retained_generations = 1usize
            .checked_add(active.retained_generations)
            .ok_or(ResourceBudgetError::ArithmeticOverflow)?;
        let retained_generations_bytes = active.checked_total_bytes()?;
        Ok(Self {
            retained_generations,
            retained_generations_bytes,
        })
    }

    fn as_charge(self) -> ResourceCharge {
        ResourceCharge {
            retained_generations: self.retained_generations,
            retained_generations_bytes: self.retained_generations_bytes,
            ..ResourceCharge::default()
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct InstanceEntry {
    active: ResourceCharge,
    staged_candidate: Option<ResourceCharge>,
    /// Future retirement capacity reserved at [`ResourceLedger::stage_replacement`],
    /// released on [`ResourceLedger::abort_replacement`], and transferred to
    /// `retired_generation` on [`ResourceLedger::commit_swap`].
    reserved_retirement: Option<RetirementReservation>,
    retired_generation: Option<ResourceCharge>,
}

impl InstanceEntry {
    /// Current live per-category charge (active + staged candidate + actually
    /// retired generation), without double-counting `active` bytes as retired
    /// prior to swap.
    fn checked_live_combined(&self) -> Result<ResourceCharge, ResourceBudgetError> {
        let mut total = self.active;
        if let Some(candidate) = self.staged_candidate {
            total = total.checked_add(candidate)?;
        }
        if let Some(retired) = self.retired_generation {
            let retired_charge = RetirementReservation::from_active(retired)?.as_charge();
            total = total.checked_add(retired_charge)?;
        }
        Ok(total)
    }

    /// Worst-case post-swap pre-reclaim charge once any staged replacement
    /// commits and transfers its [`RetirementReservation`] to an active retired
    /// generation.
    fn checked_post_swap_combined(&self) -> Result<ResourceCharge, ResourceBudgetError> {
        if let Some(candidate) = self.staged_candidate {
            let reservation = match self.reserved_retirement {
                Some(res) => res,
                None => RetirementReservation::from_active(self.active)?,
            };
            let mut total = candidate.checked_add(reservation.as_charge())?;
            if let Some(retired) = self.retired_generation {
                let retired_charge = RetirementReservation::from_active(retired)?.as_charge();
                total = total.checked_add(retired_charge)?;
            }
            Ok(total)
        } else {
            self.checked_live_combined()
        }
    }
}

/// Authoritative off-audio admission ledger enforcing per-instance and
/// aggregate checked resource limits across live devices and replacements.
#[derive(Clone, Debug)]
pub struct ResourceLedger {
    per_instance: ResourceLimits,
    aggregate: ResourceLimits,
    instances: BTreeMap<u64, InstanceEntry>,
    high_water: ResourceHighWater,
}

impl ResourceLedger {
    pub fn new(per_instance: ResourceLimits, aggregate: ResourceLimits) -> Self {
        Self {
            per_instance,
            aggregate,
            instances: BTreeMap::new(),
            high_water: ResourceHighWater::default(),
        }
    }

    pub fn per_instance_limits(&self) -> ResourceLimits {
        self.per_instance
    }

    pub fn aggregate_limits(&self) -> ResourceLimits {
        self.aggregate
    }

    pub fn high_water(&self) -> &ResourceHighWater {
        &self.high_water
    }

    pub fn active_instance_count(&self) -> usize {
        self.instances.len()
    }

    /// Current checked aggregate charge across all admitted instances (including
    /// any staged candidates and un-reclaimed retired generations).
    pub fn current_aggregate(&self) -> Result<ResourceCharge, ResourceBudgetError> {
        let mut sum = ResourceCharge::default();
        for entry in self.instances.values() {
            sum = sum.checked_add(entry.checked_live_combined()?)?;
        }
        Ok(sum)
    }

    /// Checked aggregate post-swap charge assuming every currently staged
    /// replacement commits before any retired generation is reclaimed.
    pub fn current_reserved_post_swap_aggregate(
        &self,
    ) -> Result<ResourceCharge, ResourceBudgetError> {
        let mut sum = ResourceCharge::default();
        for entry in self.instances.values() {
            sum = sum.checked_add(entry.checked_post_swap_combined()?)?;
        }
        Ok(sum)
    }

    /// Admit a brand-new instance before publishing it to audio. On any error,
    /// the ledger state is untouched (except `rejected_count`).
    pub fn admit(
        &mut self,
        instance_id: u64,
        charge: ResourceCharge,
    ) -> Result<ResourceCharge, ResourceBudgetError> {
        if self.instances.contains_key(&instance_id) {
            self.high_water.rejected_count += 1;
            return Err(ResourceBudgetError::DuplicateInstance(instance_id));
        }
        let candidate_entry = InstanceEntry {
            active: charge,
            staged_candidate: None,
            reserved_retirement: None,
            retired_generation: None,
        };
        if let Err(err) = self.validate_entry(instance_id, candidate_entry, None) {
            self.high_water.rejected_count += 1;
            return Err(err);
        }
        self.instances.insert(instance_id, candidate_entry);
        self.record_admission()
    }

    /// Stage a replacement graph/controller candidate for an existing instance.
    ///
    /// Enforces a single retirement slot per instance: if a prior retired
    /// generation has not yet been reclaimed via [`Self::reclaim_retired`],
    /// returns [`ResourceBudgetError::RetirementBackpressure`] without mutating
    /// ledger state.
    ///
    /// Reserves aggregate retirement capacity (count and bytes) up front so
    /// concurrent staged replacements across independent instances cannot
    /// overcommit `max_retained_generations` or `max_retained_generations_bytes`
    /// upon commit in either order. Validates **both** the pre-swap staged peak
    /// (`active + candidate`) and the post-swap pre-reclaim peak (including all
    /// other instances' existing retirements and reserved future retirements)
    /// against both per-instance and aggregate ceilings before mutating state.
    pub fn stage_replacement(
        &mut self,
        instance_id: u64,
        candidate: ResourceCharge,
    ) -> Result<ResourceCharge, ResourceBudgetError> {
        let Some(&existing) = self.instances.get(&instance_id) else {
            self.high_water.rejected_count += 1;
            return Err(ResourceBudgetError::UnknownInstance(instance_id));
        };
        if existing.retired_generation.is_some() {
            self.high_water.rejected_count += 1;
            return Err(ResourceBudgetError::RetirementBackpressure(instance_id));
        }
        if existing.staged_candidate.is_some() {
            self.high_water.rejected_count += 1;
            return Err(ResourceBudgetError::ReplacementAlreadyStaged(instance_id));
        }
        let reservation = match RetirementReservation::from_active(existing.active) {
            Ok(r) => r,
            Err(err) => {
                self.high_water.rejected_count += 1;
                return Err(err);
            }
        };
        let next_entry = InstanceEntry {
            active: existing.active,
            staged_candidate: Some(candidate),
            reserved_retirement: Some(reservation),
            retired_generation: existing.retired_generation,
        };
        if let Err(err) = self.validate_entry(instance_id, next_entry, Some(instance_id)) {
            self.high_water.rejected_count += 1;
            return Err(err);
        }
        self.instances.insert(instance_id, next_entry);
        self.record_admission()
    }

    /// Move a staged candidate to active and transfer its reserved retirement
    /// slot into `retired_generation` (still charged until
    /// [`Self::reclaim_retired`] is called once dropped off the audio thread).
    ///
    /// Re-validates per-instance and aggregate limits (including other
    /// instances' active and reserved retirements) before mutating ledger state.
    pub fn commit_swap(&mut self, instance_id: u64) -> Result<ResourceCharge, ResourceBudgetError> {
        let Some(&existing) = self.instances.get(&instance_id) else {
            return Err(ResourceBudgetError::UnknownInstance(instance_id));
        };
        let Some(candidate) = existing.staged_candidate else {
            return Err(ResourceBudgetError::NoStagedReplacement(instance_id));
        };
        let committed_entry = InstanceEntry {
            active: candidate,
            staged_candidate: None,
            reserved_retirement: None,
            retired_generation: Some(existing.active),
        };
        if let Err(err) = self.validate_entry(instance_id, committed_entry, Some(instance_id)) {
            self.high_water.rejected_count += 1;
            return Err(err);
        }
        self.instances.insert(instance_id, committed_entry);
        self.refresh_high_water()
    }

    /// Drop the retired generation charge after the host has reclaimed it off
    /// the audio thread.
    pub fn reclaim_retired(
        &mut self,
        instance_id: u64,
    ) -> Result<ResourceCharge, ResourceBudgetError> {
        let entry = self
            .instances
            .get_mut(&instance_id)
            .ok_or(ResourceBudgetError::UnknownInstance(instance_id))?;
        entry.retired_generation = None;
        self.current_aggregate()
    }

    /// Cancel a staged replacement that was never published and release its
    /// aggregate retirement reservation.
    pub fn abort_replacement(
        &mut self,
        instance_id: u64,
    ) -> Result<ResourceCharge, ResourceBudgetError> {
        let entry = self
            .instances
            .get_mut(&instance_id)
            .ok_or(ResourceBudgetError::UnknownInstance(instance_id))?;
        entry.staged_candidate = None;
        entry.reserved_retirement = None;
        self.current_aggregate()
    }

    /// Release all charges for a closed/revoked instance after its staged
    /// candidate (if any) has been aborted and any retired generation has been
    /// reclaimed off the audio thread. Refuses with
    /// [`ResourceBudgetError::RetirementBackpressure`] if a retired generation
    /// or staged candidate is still live, preserving its charge until reclaim.
    pub fn release(&mut self, instance_id: u64) -> Result<ResourceCharge, ResourceBudgetError> {
        let Some(entry) = self.instances.get(&instance_id) else {
            return Err(ResourceBudgetError::UnknownInstance(instance_id));
        };
        if entry.retired_generation.is_some()
            || entry.staged_candidate.is_some()
            || entry.reserved_retirement.is_some()
        {
            self.high_water.rejected_count += 1;
            return Err(ResourceBudgetError::RetirementBackpressure(instance_id));
        }
        self.instances.remove(&instance_id);
        self.current_aggregate()
    }

    fn validate_entry(
        &self,
        instance_id: u64,
        candidate_entry: InstanceEntry,
        replacing_instance: Option<u64>,
    ) -> Result<(), ResourceBudgetError> {
        let live_instance = candidate_entry.checked_live_combined()?;
        let post_swap_instance = candidate_entry.checked_post_swap_combined()?;
        let _ = live_instance.checked_total_bytes()?;
        let _ = post_swap_instance.checked_total_bytes()?;

        for instance_view in [live_instance, post_swap_instance] {
            if let Err((category, requested, limit)) = self.per_instance.check(&instance_view) {
                return Err(ResourceBudgetError::PerInstanceLimitExceeded {
                    instance_id,
                    category,
                    requested,
                    limit,
                });
            }
        }

        let mut aggregate_live = live_instance;
        let mut aggregate_post_swap = post_swap_instance;
        for (&id, entry) in &self.instances {
            if replacing_instance == Some(id) {
                continue;
            }
            aggregate_live = aggregate_live.checked_add(entry.checked_live_combined()?)?;
            aggregate_post_swap =
                aggregate_post_swap.checked_add(entry.checked_post_swap_combined()?)?;
        }

        for aggregate_view in [aggregate_live, aggregate_post_swap] {
            let _ = aggregate_view.checked_total_bytes()?;
            if let Err((category, requested, limit)) = self.aggregate.check(&aggregate_view) {
                return Err(ResourceBudgetError::AggregateLimitExceeded {
                    instance_id,
                    category,
                    requested,
                    limit,
                });
            }
        }
        Ok(())
    }

    fn record_admission(&mut self) -> Result<ResourceCharge, ResourceBudgetError> {
        self.high_water.admitted_count += 1;
        self.refresh_high_water()
    }

    fn refresh_high_water(&mut self) -> Result<ResourceCharge, ResourceBudgetError> {
        let aggregate = self.current_aggregate()?;
        let total_bytes = aggregate.checked_total_bytes()?;
        self.high_water.peak_total_bytes = self.high_water.peak_total_bytes.max(total_bytes);
        self.high_water.peak_per_category.merge_max(aggregate);
        self.high_water.peak_active_instances = self
            .high_water
            .peak_active_instances
            .max(self.instances.len());
        Ok(aggregate)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checked_arithmetic_rejects_overflow_without_mutating_ledger() {
        let mut ledger =
            ResourceLedger::new(ResourceLimits::unlimited(), ResourceLimits::unlimited());
        let overflow = ResourceCharge {
            decoded_resources_bytes: usize::MAX,
            pdc_aligner_bytes: 16,
            ..ResourceCharge::default()
        };
        assert_eq!(
            ledger.admit(1, overflow),
            Err(ResourceBudgetError::ArithmeticOverflow)
        );
        assert_eq!(ledger.active_instance_count(), 0);
        assert_eq!(ledger.high_water().rejected_count, 1);
        assert_eq!(ledger.high_water().admitted_count, 0);
    }

    #[test]
    fn enforces_per_instance_aggregate_and_retained_generation_bounds() {
        let per_instance = ResourceLimits::with_total_bytes(4 * 1024 * 1024)
            .max_voices(32)
            .max_pdc_aligner_bytes(1024 * 1024)
            .max_retained_generations(1);
        let aggregate = ResourceLimits::with_total_bytes(6 * 1024 * 1024)
            .max_voices(48)
            .max_retained_generations(2);
        let mut ledger = ResourceLedger::new(per_instance, aggregate);

        let dev1 = ResourceCharge {
            decoded_resources_bytes: 512 * 1024,
            voices: 16,
            voice_state_bytes: 64 * 1024,
            graph_buffer_bytes: 128 * 1024,
            pdc_aligner_bytes: 256 * 1024,
            event_and_scratch_bytes: 32 * 1024,
            script_heap_bytes: 512 * 1024,
            ..ResourceCharge::default()
        };
        let agg1 = ledger.admit(1, dev1).unwrap();
        assert_eq!(agg1.checked_total_bytes().unwrap(), 1_504 * 1024);

        // Second device fits in per-instance AND aggregate.
        let dev2 = ResourceCharge {
            voices: 24,
            graph_buffer_bytes: 512 * 1024,
            script_heap_bytes: 1024 * 1024,
            ..ResourceCharge::default()
        };
        let agg2 = ledger.admit(2, dev2).unwrap();
        assert_eq!(agg2.voices, 40);

        // Third device breaches aggregate voices (40 + 16 = 56 > 48) and is rejected cleanly.
        let dev3 = ResourceCharge {
            voices: 16,
            graph_buffer_bytes: 64 * 1024,
            ..ResourceCharge::default()
        };
        assert_eq!(
            ledger.admit(3, dev3),
            Err(ResourceBudgetError::AggregateLimitExceeded {
                instance_id: 3,
                category: ResourceCategory::Voices,
                requested: 56,
                limit: 48,
            })
        );
        assert_eq!(ledger.active_instance_count(), 2);

        // Replacement of instance 1 accounts for candidate + active (staged peak)
        // AND candidate + retiring generation (post-swap peak): 16 + 8 + 24 = 48 <= 48.
        let bigger_dev1 = ResourceCharge {
            decoded_resources_bytes: 1024 * 1024,
            voices: 8,
            graph_buffer_bytes: 256 * 1024,
            script_heap_bytes: 512 * 1024,
            ..ResourceCharge::default()
        };
        let staged = ledger.stage_replacement(1, bigger_dev1).unwrap();
        assert!(staged.checked_total_bytes().unwrap() > agg2.checked_total_bytes().unwrap());
        let after_swap = ledger.commit_swap(1).unwrap();
        assert_eq!(after_swap.retained_generations, 1);
        assert_eq!(after_swap.retained_generations_bytes, 1_504 * 1024);

        // Reclaiming retired generation drops retained bytes back to 0.
        let after_reclaim = ledger.reclaim_retired(1).unwrap();
        assert_eq!(after_reclaim.retained_generations, 0);
        assert_eq!(after_reclaim.retained_generations_bytes, 0);
        assert!(ledger.high_water().peak_total_bytes >= after_swap.checked_total_bytes().unwrap());
        assert_eq!(ledger.high_water().rejected_count, 1);
    }

    #[test]
    fn replacement_enforces_retirement_backpressure_staged_and_post_swap_categories_and_close_abort()
     {
        // Three 40-byte generations vs 100-byte ceiling: A -> B -> C before A is
        // reclaimed must fail with A and B still charged.
        let limits = ResourceLimits::with_total_bytes(100)
            .max_voices(10)
            .max_retained_generations(1);
        let mut ledger = ResourceLedger::new(limits, limits);

        let gen_40 = |voices: usize| ResourceCharge {
            graph_buffer_bytes: 40,
            voices,
            ..ResourceCharge::default()
        };

        // Admit A (40 bytes, 6 voices).
        let agg_a = ledger.admit(1, gen_40(6)).unwrap();
        assert_eq!(agg_a.checked_total_bytes().unwrap(), 40);

        // Staged category check: B with 6 voices would stage 6 + 6 = 12 > 10 voices
        // even though 40 + 40 = 80 <= 100 bytes; must fail before mutation.
        assert_eq!(
            ledger.stage_replacement(1, gen_40(6)),
            Err(ResourceBudgetError::PerInstanceLimitExceeded {
                instance_id: 1,
                category: ResourceCategory::Voices,
                requested: 12,
                limit: 10,
            })
        );
        assert_eq!(
            ledger
                .current_aggregate()
                .unwrap()
                .checked_total_bytes()
                .unwrap(),
            40
        );

        // Stage B (40 bytes, 4 voices) -> staged 80B / 10 voices, post-swap 80B / 4 voices / 1 ret -> OK.
        let staged_b = ledger.stage_replacement(1, gen_40(4)).unwrap();
        assert_eq!(staged_b.checked_total_bytes().unwrap(), 80);

        // Close before abort/reclaim is refused while staged replacement exists.
        assert_eq!(
            ledger.release(1),
            Err(ResourceBudgetError::RetirementBackpressure(1))
        );

        // Abort B restores exact A charge (40 bytes).
        let after_abort = ledger.abort_replacement(1).unwrap();
        assert_eq!(after_abort.checked_total_bytes().unwrap(), 40);

        // Stage and commit B -> active=B(40), retired=A(40), total=80.
        ledger.stage_replacement(1, gen_40(4)).unwrap();
        let after_swap = ledger.commit_swap(1).unwrap();
        assert_eq!(after_swap.checked_total_bytes().unwrap(), 80);
        assert_eq!(after_swap.retained_generations, 1);
        assert_eq!(after_swap.retained_generations_bytes, 40);

        // Staging C (40 bytes) before A is reclaimed MUST fail with backpressure,
        // leaving both A and B charged (80 bytes).
        assert_eq!(
            ledger.stage_replacement(1, gen_40(4)),
            Err(ResourceBudgetError::RetirementBackpressure(1))
        );
        let unchanged = ledger.current_aggregate().unwrap();
        assert_eq!(unchanged.checked_total_bytes().unwrap(), 80);
        assert_eq!(unchanged.retained_generations, 1);
        assert_eq!(unchanged.retained_generations_bytes, 40);

        // Close before reclaiming A MUST also fail with backpressure.
        assert_eq!(
            ledger.release(1),
            Err(ResourceBudgetError::RetirementBackpressure(1))
        );

        // Reclaim A -> only B (40 bytes) remains -> now C stages or close succeeds cleanly.
        let after_reclaim = ledger.reclaim_retired(1).unwrap();
        assert_eq!(after_reclaim.checked_total_bytes().unwrap(), 40);
        assert_eq!(after_reclaim.retained_generations, 0);
        let after_close = ledger.release(1).unwrap();
        assert_eq!(after_close.checked_total_bytes().unwrap(), 0);
        assert_eq!(ledger.active_instance_count(), 0);
    }

    #[test]
    fn aggregate_retirement_reservation_across_devices_enforces_count_bytes_abort_reclaim_and_commit_order()
     {
        let dev_charge = |bytes: usize| ResourceCharge {
            graph_buffer_bytes: bytes,
            voices: 4,
            ..ResourceCharge::default()
        };

        // 1. Aggregate max_retained_generations = Some(1) with ample bytes:
        //    staging A' reserves the lone aggregate retirement slot so staging B'
        //    fails before publication while A and A' remain intact.
        let per_inst = ResourceLimits::with_total_bytes(1024 * 1024).max_retained_generations(1);
        let agg_one = ResourceLimits::with_total_bytes(1024 * 1024).max_retained_generations(1);
        let mut ledger = ResourceLedger::new(per_inst, agg_one);
        ledger.admit(1, dev_charge(100)).unwrap();
        ledger.admit(2, dev_charge(120)).unwrap();

        ledger.stage_replacement(1, dev_charge(110)).unwrap();
        assert_eq!(
            ledger
                .current_reserved_post_swap_aggregate()
                .unwrap()
                .retained_generations,
            1
        );
        assert_eq!(
            ledger.stage_replacement(2, dev_charge(130)),
            Err(ResourceBudgetError::AggregateLimitExceeded {
                instance_id: 2,
                category: ResourceCategory::RetainedGenerations,
                requested: 2,
                limit: 1,
            })
        );
        // First staged instance remains intact and second is untouched.
        assert_eq!(
            ledger
                .current_aggregate()
                .unwrap()
                .checked_total_bytes()
                .unwrap(),
            100 + 110 + 120
        );

        // Abort A' releases reservation -> retry staging B' succeeds, and now
        // staging A' is blocked instead!
        ledger.abort_replacement(1).unwrap();
        assert_eq!(
            ledger
                .current_reserved_post_swap_aggregate()
                .unwrap()
                .retained_generations,
            0
        );
        ledger.stage_replacement(2, dev_charge(130)).unwrap();
        assert_eq!(
            ledger.stage_replacement(1, dev_charge(110)),
            Err(ResourceBudgetError::AggregateLimitExceeded {
                instance_id: 1,
                category: ResourceCategory::RetainedGenerations,
                requested: 2,
                limit: 1,
            })
        );

        // Commit B' transfers reservation to actual retired generation (still 1).
        let after_b = ledger.commit_swap(2).unwrap();
        assert_eq!(after_b.retained_generations, 1);
        assert_eq!(after_b.retained_generations_bytes, 120);
        // Staging A' still fails while B's retired generation is unreclaimed.
        assert_eq!(
            ledger.stage_replacement(1, dev_charge(110)),
            Err(ResourceBudgetError::AggregateLimitExceeded {
                instance_id: 1,
                category: ResourceCategory::RetainedGenerations,
                requested: 2,
                limit: 1,
            })
        );

        // Reclaim B -> retry staging & committing A' succeeds cleanly.
        ledger.reclaim_retired(2).unwrap();
        ledger.stage_replacement(1, dev_charge(110)).unwrap();
        let after_a = ledger.commit_swap(1).unwrap();
        assert_eq!(after_a.retained_generations, 1);
        assert_eq!(after_a.retained_generations_bytes, 100);
        ledger.reclaim_retired(1).unwrap();

        // 2. Both commit orders (A then B, and B then A) succeed when aggregate
        //    permits 2 retained generations.
        for commit_order in [[1u64, 2u64], [2u64, 1u64]] {
            let agg_two = ResourceLimits::with_total_bytes(1024 * 1024).max_retained_generations(2);
            let mut l2 = ResourceLedger::new(per_inst, agg_two);
            l2.admit(1, dev_charge(100)).unwrap();
            l2.admit(2, dev_charge(200)).unwrap();
            l2.stage_replacement(1, dev_charge(150)).unwrap();
            l2.stage_replacement(2, dev_charge(250)).unwrap();
            assert_eq!(
                l2.current_reserved_post_swap_aggregate()
                    .unwrap()
                    .retained_generations,
                2
            );
            assert_eq!(
                l2.current_reserved_post_swap_aggregate()
                    .unwrap()
                    .retained_generations_bytes,
                300
            );
            let first = l2.commit_swap(commit_order[0]).unwrap();
            assert_eq!(first.retained_generations, 1);
            let second = l2.commit_swap(commit_order[1]).unwrap();
            assert_eq!(second.retained_generations, 2);
            assert_eq!(second.retained_generations_bytes, 300);
        }

        // 3. Aggregate max_retained_generations_bytes also reserves at stage time.
        let mut agg_bytes =
            ResourceLimits::with_total_bytes(1024 * 1024).max_retained_generations(2);
        agg_bytes.max_retained_generations_bytes = Some(150);
        let mut l3 = ResourceLedger::new(per_inst, agg_bytes);
        l3.admit(1, dev_charge(100)).unwrap();
        l3.admit(2, dev_charge(100)).unwrap();
        l3.stage_replacement(1, dev_charge(50)).unwrap();
        assert_eq!(
            l3.stage_replacement(2, dev_charge(50)),
            Err(ResourceBudgetError::AggregateLimitExceeded {
                instance_id: 2,
                category: ResourceCategory::RetainedGenerationsBytes,
                requested: 200,
                limit: 150,
            })
        );
        l3.abort_replacement(1).unwrap();
        l3.stage_replacement(2, dev_charge(50)).unwrap();
        let committed = l3.commit_swap(2).unwrap();
        assert_eq!(committed.retained_generations_bytes, 100);
    }
}
