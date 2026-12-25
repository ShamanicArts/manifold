//! Physical parameter values and stable graph-scoped host identifiers.

/// Studio's published DAW interface. Internal graph controls remain unrestricted.
pub const STUDIO_HOST_SLOT_COUNT: usize = 2048;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HostSurface {
    Studio,
    Exported,
}

impl HostSurface {
    pub const fn for_product(exported: bool) -> Self {
        if exported {
            Self::Exported
        } else {
            Self::Studio
        }
    }
}

pub type HostSlots = std::collections::BTreeMap<usize, Option<HostParameter>>;

/// Check the plug-in format's ID namespace, without restricting internal graph IDs.
pub fn host_ids_fit(
    project: &crate::project::NativeProject,
    surface: HostSurface,
    last_id: u32,
) -> bool {
    project.host_bindings().iter().all(|binding| {
        surface == HostSurface::Studio && binding.slot as usize >= STUDIO_HOST_SLOT_COUNT
            || HOST_SLOT_BASE
                .checked_add(binding.slot)
                .is_some_and(|id| id <= last_id)
    })
}

pub fn host_slots(project: &crate::project::NativeProject, surface: HostSurface) -> HostSlots {
    let mut slots: HostSlots = if surface == HostSurface::Studio {
        (0..STUDIO_HOST_SLOT_COUNT)
            .map(|slot| (slot, None))
            .collect()
    } else {
        HostSlots::new()
    };
    let parameters: std::collections::BTreeMap<_, _> = project
        .host_parameters()
        .iter()
        .map(|parameter| (parameter.id, *parameter))
        .collect();
    for binding in project.host_bindings() {
        let slot = binding.slot as usize;
        if surface == HostSurface::Studio && slot >= STUDIO_HOST_SLOT_COUNT {
            continue;
        }
        if let Some(parameter) = parameters.get(&binding.graph_parameter) {
            slots.insert(slot, Some(*parameter));
        }
    }
    slots
}

/// Prepared on control, separate from Copy DSP descriptors and callback state.
#[derive(Clone, Debug, PartialEq)]
pub struct HostParameterDisplay {
    pub name: String,
    pub module: String,
    pub unit: String,
    pub parameter: Option<HostParameter>,
    pub default_value: f32,
    pub choices: Vec<(f64, String)>,
    pub poly: bool,
}

pub fn host_parameter_displays(
    project: &crate::project::NativeProject,
    slots: &HostSlots,
) -> std::collections::BTreeMap<usize, HostParameterDisplay> {
    let voice_owners = project.static_voice_owners();
    slots
        .iter()
        .map(|(&slot, &parameter)| {
            (
                slot,
                project.host_parameter_display_with_owners(slot, parameter, &voice_owners),
            )
        })
        .collect()
}

impl HostParameterDisplay {
    pub fn text_from_physical(&self, physical: f64) -> String {
        let Some(parameter) = self.parameter else {
            return format!("{physical:.3}");
        };
        let min = f64::from(parameter.min);
        let max = f64::from(parameter.max);
        let clamped = if parameter.discrete {
            physical.round().clamp(min, max)
        } else {
            physical.clamp(min, max)
        };
        if let Some((_, label)) = self
            .choices
            .iter()
            .find(|(value, _)| (*value - clamped).abs() < 1e-6)
        {
            return label.clone();
        }
        let value = if parameter.discrete {
            format!("{clamped:.0}")
        } else {
            format!("{clamped:.3}")
        };
        if self.unit.is_empty() {
            value
        } else {
            format!("{value} {}", self.unit)
        }
    }
    pub fn physical(&self, text: &str) -> Option<f64> {
        let Some(parameter) = self.parameter else {
            return text.parse().ok();
        };
        let min = f64::from(parameter.min);
        let max = f64::from(parameter.max);
        let raw = self
            .choices
            .iter()
            .find(|(_, label)| label == text)
            .map(|(value, _)| *value)
            .or_else(|| {
                text.trim()
                    .trim_end_matches(&self.unit)
                    .trim()
                    .parse::<f64>()
                    .ok()
            })?;
        if !raw.is_finite() {
            return None;
        }
        let snapped = if parameter.discrete { raw.round() } else { raw };
        // `f64::from(0.001_f32)` is `0.001000000047...`, so decimal-formatted endpoints
        // can sit ~1e-7 outside `[min, max]` in f64; snap boundary rounding back inside.
        let tol = 1e-4 * (max - min).abs().max(1.0);
        if snapped < min - tol || snapped > max + tol {
            return None;
        }
        Some(snapped.clamp(min, max))
    }
    pub fn text(&self, normalized: f64) -> String {
        let Some(parameter) = self.parameter else {
            return format!("{normalized:.3}");
        };
        let physical = parameter
            .from_normalized(normalized as f32)
            .unwrap_or(parameter.initial);
        self.text_from_physical(f64::from(physical))
    }
    pub fn normalized(&self, text: &str) -> Option<f64> {
        let Some(parameter) = self.parameter else {
            return text.parse().ok();
        };
        let physical = self.physical(text)?;
        parameter.to_normalized(physical as f32).map(f64::from)
    }
}

pub fn normalized_host_values(slots: &HostSlots) -> std::collections::BTreeMap<usize, f32> {
    slots
        .iter()
        .map(|(slot, parameter)| {
            (
                *slot,
                parameter
                    .and_then(|p| p.to_normalized(p.initial))
                    .unwrap_or(0.0),
            )
        })
        .collect()
}
pub const HOST_SLOT_BASE: u32 = 0x0100_0000;

/// Explicit user reassignment swaps reservations as well as active bindings.
/// A deleted control's reservation is not silently discarded by this operation.
pub fn swap_host_assignments(document: &mut serde_json::Value, source: u32, destination: u32) {
    if let Some(assignments) = document
        .get_mut("hostAssignments")
        .and_then(serde_json::Value::as_array_mut)
    {
        for assignment in assignments.iter_mut() {
            if assignment["slot"] == source {
                assignment["slot"] = destination.into();
            } else if assignment["slot"] == destination {
                assignment["slot"] = source.into();
            }
        }
        assignments.sort_by_key(|entry| entry["slot"].as_u64());
    }
}

/// Internal graph-control identity. Host automation uses its separate stable
/// slot ID; neither node IDs nor local parameter IDs share each other's bits.
pub const fn graph_parameter_id(node: u32, local: u32) -> u64 {
    (node as u64) << 32 | local as u64
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HostBinding {
    pub slot: u32,
    pub graph_parameter: u64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HostParameter {
    /// Stable while the node ID and its local control ID remain in the project.
    pub id: u64,
    pub node: u64,
    pub local_id: u32,
    pub min: f32,
    pub max: f32,
    pub discrete: bool,
    pub initial: f32,
}

impl HostParameter {
    pub(crate) fn new(
        node: u32,
        local_id: u32,
        min: f32,
        max: f32,
        discrete: bool,
        initial: f32,
    ) -> Self {
        Self {
            id: graph_parameter_id(node, local_id),
            node: node.into(),
            local_id,
            min,
            max,
            discrete,
            initial,
        }
    }

    pub fn from_normalized(&self, normalized: f32) -> Option<f32> {
        if !normalized.is_finite() || !(0.0..=1.0).contains(&normalized) {
            return None;
        }
        let min = f64::from(self.min);
        let max = f64::from(self.max);
        let value = (min + f64::from(normalized) * (max - min)) as f32;
        Some(if self.discrete { value.round() } else { value })
    }

    pub fn to_normalized(&self, physical: f32) -> Option<f32> {
        if !physical.is_finite() || physical < self.min || physical > self.max {
            return None;
        }
        let min = f64::from(self.min);
        let max = f64::from(self.max);
        Some(((f64::from(physical) - min) / (max - min)).clamp(0.0, 1.0) as f32)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TimedAutomation {
    pub offset: usize,
    pub id: u64,
    pub normalized: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AutomationError {
    OffsetOutOfRange,
    Unsorted,
    UnknownParameter,
    InvalidNormalized,
    TooManyEvents,
    OverlappingRamp,
}

/// Curve applied to a normalized progress phase in `0.0..=1.0`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AutomationRampCurve {
    /// Hold `start_normalized` until the endpoint, then snap to `end_normalized`.
    Step,
    /// Linear interpolation in phase.
    Linear,
    /// Ease-in `t^2`, matching `automation_lane`'s exponential curve.
    Exp,
    /// Smoothstep `t^2 * (3 - 2t)`.
    SCurve,
}

impl AutomationRampCurve {
    /// Evaluate the curve shape at a normalized phase. Output is shaped in
    /// `0.0..=1.0`; the caller interpolates between the two normalized values.
    #[inline]
    pub fn evaluate(self, phase: f64) -> f64 {
        let t = phase.clamp(0.0, 1.0);
        match self {
            Self::Step => {
                if t >= 1.0 {
                    1.0
                } else {
                    0.0
                }
            }
            Self::Linear => t,
            Self::Exp => t * t,
            Self::SCurve => t * t * (3.0 - 2.0 * t),
        }
    }
}

/// A per-block normalized parameter sweep segment.
///
/// `start_offset` is inclusive and `end_offset` is the inclusive endpoint
/// (one-past-the-last active sample when the ramp reaches the block boundary).
/// `phase_start..phase_end` tracks the global curve progress so a multi-block
/// ramp sliced by [`TimedAutomationRamp::slice_for_block`] evaluates the exact
/// same global curve at every sample regardless of block partitioning.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TimedAutomationRamp {
    pub start_offset: usize,
    pub end_offset: usize,
    pub id: u64,
    pub start_normalized: f32,
    pub end_normalized: f32,
    pub curve: AutomationRampCurve,
    pub phase_start: f64,
    pub phase_end: f64,
}

impl TimedAutomationRamp {
    /// Build a whole-block ramp over phase `0.0..=1.0`.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        start_offset: usize,
        end_offset: usize,
        id: u64,
        start_normalized: f32,
        end_normalized: f32,
        curve: AutomationRampCurve,
    ) -> Self {
        Self {
            start_offset,
            end_offset,
            id,
            start_normalized,
            end_normalized,
            curve,
            phase_start: 0.0,
            phase_end: 1.0,
        }
    }

    /// Evaluate the normalized value at a block-local sample offset.
    #[inline]
    pub fn evaluate_at(&self, offset: usize) -> f32 {
        let span = self.end_offset.saturating_sub(self.start_offset);
        if span == 0 {
            return if offset < self.start_offset {
                self.start_normalized
            } else {
                self.end_normalized
            };
        }
        let local = if offset <= self.start_offset {
            0.0
        } else if offset >= self.end_offset {
            1.0
        } else {
            (offset - self.start_offset) as f64 / span as f64
        };
        let phase = self.phase_start + (self.phase_end - self.phase_start) * local;
        let shaped = self.curve.evaluate(phase);
        let start = f64::from(self.start_normalized);
        let end = f64::from(self.end_normalized);
        (start + (end - start) * shaped).clamp(0.0, 1.0) as f32
    }

    /// Slice a global multi-block ramp into an exact per-block segment.
    ///
    /// Returns `None` when the ramp is not active anywhere in the block. The
    /// zero-length global ramp is an instantaneous point applied when its
    /// sample offset falls inside the block. A ramp ending at or before the
    /// block start was already completed by the preceding block.
    #[allow(clippy::too_many_arguments)]
    pub fn slice_for_block(
        global_start: u64,
        global_end: u64,
        start_normalized: f32,
        end_normalized: f32,
        curve: AutomationRampCurve,
        id: u64,
        block_start: u64,
        block_frames: usize,
    ) -> Option<Self> {
        if global_end < global_start || block_frames == 0 {
            return None;
        }
        let block_end = block_start.checked_add(block_frames as u64)?;
        if global_start == global_end {
            if global_start >= block_start && global_start < block_end {
                let offset = (global_start - block_start) as usize;
                return Some(Self {
                    start_offset: offset,
                    end_offset: offset,
                    id,
                    start_normalized,
                    end_normalized,
                    curve,
                    phase_start: 1.0,
                    phase_end: 1.0,
                });
            }
            return None;
        }
        if global_start >= block_end || global_end <= block_start {
            return None;
        }
        let active_start = global_start.max(block_start);
        let active_end = global_end.min(block_end);
        let length = (global_end - global_start) as f64;
        let start_offset = (active_start - block_start) as usize;
        let end_offset = (active_end - block_start) as usize;
        let phase_start = (active_start - global_start) as f64 / length;
        let phase_end = (active_end - global_start) as f64 / length;
        Some(Self {
            start_offset,
            end_offset,
            id,
            start_normalized,
            end_normalized,
            curve,
            phase_start,
            phase_end,
        })
    }
}

/// How often a non-`Step` ramp updates its parameter during a block.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AutomationRampResolution {
    /// Update the parameter on every active curve sample.
    SampleAccurate,
    /// Update every `n.max(1)` frames during active curve spans.
    SubBlock(usize),
}
