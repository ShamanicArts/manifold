//! Off-audio automation curve thinning, punch-merge and portable `automation-lane`
//! command encoding. Everything here is allowed to allocate and runs strictly
//! away from the audio callback.

use crate::automation_write::{
    CapturedPoint, FLAG_DISCONTINUITY, FLAG_GESTURE_END, FLAG_GESTURE_START, sanitize_normalized,
};

/// Matches `manifold/automation-lane` `CMD_SET_POINTS`.
pub const AUTOMATION_LANE_CMD_SET_POINTS: u32 = 1;
/// Matches `manifold/automation-lane` maximum packed points.
pub const AUTOMATION_LANE_MAX_POINTS: usize = 4096;

const ANCHOR_FLAGS: u8 = FLAG_GESTURE_START | FLAG_GESTURE_END | FLAG_DISCONTINUITY;

/// Curve shape of the segment starting at an [`AutomationPoint`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AutomationCurveKind {
    #[default]
    Linear = 0,
    Exp = 1,
    SCurve = 2,
    Step = 3,
}

impl AutomationCurveKind {
    /// Decode the lane's rounded `curve_kind` float back into a curve kind.
    pub fn from_code(code: f32) -> Self {
        if !code.is_finite() {
            return Self::Linear;
        }
        match code.round().clamp(0.0, 3.0) as u8 {
            1 => Self::Exp,
            2 => Self::SCurve,
            3 => Self::Step,
            _ => Self::Linear,
        }
    }

    pub const fn code(self) -> u8 {
        self as u8
    }
}

/// One portable breakpoint in an automation lane.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AutomationPoint {
    pub ppq: f64,
    pub value: f32,
    pub curve: AutomationCurveKind,
}

impl AutomationPoint {
    pub const fn new(ppq: f64, value: f32, curve: AutomationCurveKind) -> Self {
        Self { ppq, value, curve }
    }
}

/// Thinning parameters for captured automation points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ThinConfig {
    pub value_tolerance: f32,
    pub min_ppq_delta: f64,
    pub preserve_extrema: bool,
    pub max_points: usize,
}

impl Default for ThinConfig {
    fn default() -> Self {
        Self {
            value_tolerance: 0.002,
            min_ppq_delta: 1e-4,
            preserve_extrema: true,
            max_points: AUTOMATION_LANE_MAX_POINTS,
        }
    }
}

#[derive(Clone, Copy)]
struct WorkPoint {
    ppq: f64,
    value: f32,
    flags: u8,
}

/// Thin captured points into a compact lane curve.
///
/// Points are sanitized, sorted by PPQ and clamped to `0.0..=1.0`. Each monotonic
/// PPQ run is simplified with vertical-error Douglas-Peucker while preserving
/// endpoints, gesture/discontinuity anchors and (optionally) local extrema.
pub fn thin_captured_points(raw: &[CapturedPoint], config: &ThinConfig) -> Vec<AutomationPoint> {
    let work = normalize_raw(raw, config.min_ppq_delta);
    if work.is_empty() || config.max_points == 0 {
        return Vec::new();
    }
    if work.len() == 1 {
        return vec![AutomationPoint::new(
            work[0].ppq,
            work[0].value,
            AutomationCurveKind::Linear,
        )];
    }

    let anchors = compute_anchors(&work, config.preserve_extrema);
    let kept = douglas_peucker(&work, &anchors, config.value_tolerance);
    let kept = enforce_max_points(&work, kept, &anchors, config.max_points);

    let mut points: Vec<AutomationPoint> = kept
        .iter()
        .map(|&index| {
            let p = work[index];
            AutomationPoint::new(p.ppq, p.value, AutomationCurveKind::Linear)
        })
        .collect();
    // A discontinuity anchor represents a step arriving at that point, so the
    // segment leading into it holds the previous value until the edge.
    for position in 1..kept.len() {
        let index = kept[position];
        if work[index].flags & FLAG_DISCONTINUITY != 0
            && points[position - 1].ppq < points[position].ppq
        {
            points[position - 1].curve = AutomationCurveKind::Step;
        }
    }
    points
}

fn normalize_raw(raw: &[CapturedPoint], min_ppq_delta: f64) -> Vec<WorkPoint> {
    let mut work: Vec<WorkPoint> = raw
        .iter()
        .filter_map(|point| {
            if !point.ppq.is_finite() {
                return None;
            }
            Some(WorkPoint {
                ppq: point.ppq,
                value: sanitize_normalized(point.value),
                flags: point.flags,
            })
        })
        .collect();
    work.sort_by(|a, b| a.ppq.total_cmp(&b.ppq));
    let min_delta = if min_ppq_delta.is_finite() && min_ppq_delta > 0.0 {
        min_ppq_delta
    } else {
        0.0
    };
    if min_delta > 0.0 && work.len() > 2 {
        let total = work.len();
        let mut coalesced: Vec<WorkPoint> = Vec::with_capacity(total);
        for (index, point) in work.into_iter().enumerate() {
            let is_last = index + 1 == total;
            let len = coalesced.len();
            if len > 0 {
                let last = &mut coalesced[len - 1];
                let gap = point.ppq - last.ppq;
                let anchored = (point.flags | last.flags) & ANCHOR_FLAGS != 0;
                if gap == 0.0 && len > 1 && !anchored && !is_last {
                    // Same timestamp: replace the value without moving the reference.
                    last.value = point.value;
                    continue;
                }
                if gap > 0.0 && gap < min_delta && !anchored && !is_last {
                    // Within the minimum spacing: skip without sliding the reference.
                    continue;
                }
            }
            coalesced.push(point);
        }
        work = coalesced;
    }
    work
}

fn compute_anchors(work: &[WorkPoint], preserve_extrema: bool) -> Vec<bool> {
    let count = work.len();
    let mut anchors = vec![false; count];
    if count == 0 {
        return anchors;
    }
    anchors[0] = true;
    anchors[count - 1] = true;
    for index in 0..count {
        if work[index].flags & ANCHOR_FLAGS != 0 {
            anchors[index] = true;
        }
        if work[index].flags & FLAG_DISCONTINUITY != 0 && index > 0 {
            anchors[index - 1] = true;
        }
    }
    if preserve_extrema && count >= 3 {
        for index in 1..count - 1 {
            let before = work[index].value - work[index - 1].value;
            let after = work[index + 1].value - work[index].value;
            if before != 0.0 && after != 0.0 && before.signum() != after.signum() {
                anchors[index] = true;
            }
        }
    }
    anchors
}

fn douglas_peucker(work: &[WorkPoint], anchors: &[bool], tolerance: f32) -> Vec<usize> {
    let count = work.len();
    if count == 0 {
        return Vec::new();
    }
    if count == 1 {
        return vec![0];
    }
    let tolerance = if tolerance.is_finite() {
        tolerance.max(0.0)
    } else {
        0.0
    };
    let anchor_indices: Vec<usize> = (0..count).filter(|&i| anchors[i]).collect();
    let mut kept = vec![false; count];
    for window in anchor_indices.windows(2) {
        let start = window[0];
        let end = window[1];
        kept[start] = true;
        kept[end] = true;
        dp_segment(work, start, end, tolerance, &mut kept);
    }
    // Keep a lone anchor for degenerate one-point input.
    kept[anchor_indices[0]] = true;
    kept[anchor_indices[anchor_indices.len() - 1]] = true;
    (0..count).filter(|&i| kept[i]).collect()
}

fn dp_segment(work: &[WorkPoint], start: usize, end: usize, tolerance: f32, kept: &mut [bool]) {
    if end <= start + 1 {
        return;
    }
    let mut stack = vec![(start, end)];
    while let Some((a, b)) = stack.pop() {
        if b <= a + 1 {
            continue;
        }
        let dx = work[b].ppq - work[a].ppq;
        let dv = work[b].value - work[a].value;
        let mut max_error = -1.0f32;
        let mut max_index = a;
        for index in (a + 1)..b {
            let interpolated = if dx.is_finite() && dx > 1e-12 {
                let t = ((work[index].ppq - work[a].ppq) / dx).clamp(0.0, 1.0) as f32;
                if t.is_finite() {
                    work[a].value + dv * t
                } else {
                    work[a].value
                }
            } else {
                work[a].value
            };
            let error = (work[index].value - interpolated).abs();
            if error > max_error {
                max_error = error;
                max_index = index;
            }
        }
        if max_index != a && max_error > tolerance {
            kept[max_index] = true;
            stack.push((a, max_index));
            stack.push((max_index, b));
        }
    }
}

fn enforce_max_points(
    work: &[WorkPoint],
    kept: Vec<usize>,
    anchors: &[bool],
    max_points: usize,
) -> Vec<usize> {
    if max_points == 0 {
        return Vec::new();
    }
    if kept.len() <= max_points {
        return kept;
    }
    let mut kept = kept;
    while kept.len() > max_points && kept.len() > 2 {
        let mut best_position = None;
        let mut best_error = f64::INFINITY;
        let mut found_non_anchor = false;
        for position in 1..kept.len() - 1 {
            let index = kept[position];
            let is_anchor = anchors.get(index).copied().unwrap_or(false);
            if found_non_anchor && is_anchor {
                continue;
            }
            let error = removal_error(work, kept[position - 1], kept[position + 1]);
            if !found_non_anchor && !is_anchor {
                found_non_anchor = true;
                best_position = Some(position);
                best_error = error;
            } else if error < best_error || (error == best_error && best_position.is_none()) {
                best_position = Some(position);
                best_error = error;
            }
        }
        let Some(position) = best_position else {
            break;
        };
        kept.remove(position);
    }
    if kept.len() > max_points {
        kept.truncate(max_points);
    }
    kept
}

fn removal_error(work: &[WorkPoint], left: usize, right: usize) -> f64 {
    if right <= left + 1 {
        return 0.0;
    }
    let a = work[left];
    let b = work[right];
    let dx = b.ppq - a.ppq;
    let mut max_error = 0.0f64;
    for point in &work[(left + 1)..right] {
        let interpolated = if dx.is_finite() && dx > 1e-12 {
            let t = ((point.ppq - a.ppq) / dx).clamp(0.0, 1.0) as f32;
            if t.is_finite() {
                a.value + (b.value - a.value) * t
            } else {
                a.value
            }
        } else {
            a.value
        };
        let error = (point.value - interpolated).abs() as f64;
        if error > max_error {
            max_error = error;
        }
    }
    max_error
}

fn sanitize_points(points: &[AutomationPoint]) -> Vec<AutomationPoint> {
    let mut out: Vec<AutomationPoint> = points
        .iter()
        .filter_map(|point| {
            if !point.ppq.is_finite() {
                return None;
            }
            Some(AutomationPoint {
                ppq: point.ppq,
                value: sanitize_normalized(point.value),
                curve: point.curve,
            })
        })
        .collect();
    out.sort_by(|a, b| a.ppq.total_cmp(&b.ppq));
    out
}

fn eval_curve(a: &AutomationPoint, b: &AutomationPoint, ppq: f64) -> f32 {
    let span = b.ppq - a.ppq;
    let t = if span.is_finite() && span > 1e-12 {
        let raw = ((ppq - a.ppq) / span) as f32;
        if raw.is_finite() {
            raw.clamp(0.0, 1.0)
        } else {
            0.0
        }
    } else {
        0.0
    };
    let shaped = match a.curve {
        AutomationCurveKind::Linear => t,
        AutomationCurveKind::Exp => t * t,
        AutomationCurveKind::SCurve => t * t * (3.0 - 2.0 * t),
        AutomationCurveKind::Step => 0.0,
    };
    a.value + (b.value - a.value) * shaped
}

fn eval_lane(points: &[AutomationPoint], ppq: f64) -> f32 {
    if points.is_empty() {
        return 0.0;
    }
    if points.len() == 1 || ppq <= points[0].ppq {
        return points[0].value;
    }
    let last = points.len() - 1;
    if ppq >= points[last].ppq {
        return points[last].value;
    }
    for index in 0..last {
        let a = points[index];
        let b = points[index + 1];
        if ppq >= a.ppq && ppq <= b.ppq {
            return eval_curve(&a, &b, ppq);
        }
    }
    points[last].value
}

fn segment_curve_at(points: &[AutomationPoint], ppq: f64) -> AutomationCurveKind {
    let mut curve = AutomationCurveKind::Linear;
    for point in points {
        if point.ppq <= ppq {
            curve = point.curve;
        } else {
            break;
        }
    }
    curve
}

const BAKE_TOLERANCE: f32 = 5e-5;
const BAKE_MAX_DEPTH: u8 = 6;

fn bake_clipped_segment(
    a: AutomationPoint,
    b: AutomationPoint,
    from_ppq: f64,
    to_ppq: f64,
    out: &mut Vec<AutomationPoint>,
) {
    if !from_ppq.is_finite() || !to_ppq.is_finite() || to_ppq <= from_ppq + 1e-12 {
        return;
    }
    let y_from = sanitize_normalized(eval_curve(&a, &b, from_ppq));
    let y_to = sanitize_normalized(eval_curve(&a, &b, to_ppq));
    let mut stack = vec![(from_ppq, y_from, to_ppq, y_to, 0u8)];
    let mut interior = Vec::new();
    while let Some((x0, y0, x1, y1, depth)) = stack.pop() {
        if depth >= BAKE_MAX_DEPTH {
            continue;
        }
        let mid = 0.5 * (x0 + x1);
        let y_mid = sanitize_normalized(eval_curve(&a, &b, mid));
        let q1 = 0.5 * (x0 + mid);
        let q3 = 0.5 * (mid + x1);
        let err_mid = (y_mid - 0.5 * (y0 + y1)).abs();
        let err_q1 = (sanitize_normalized(eval_curve(&a, &b, q1)) - (0.75 * y0 + 0.25 * y1)).abs();
        let err_q3 = (sanitize_normalized(eval_curve(&a, &b, q3)) - (0.25 * y0 + 0.75 * y1)).abs();
        if err_mid.max(err_q1).max(err_q3) > BAKE_TOLERANCE {
            interior.push(AutomationPoint::new(
                mid,
                y_mid,
                AutomationCurveKind::Linear,
            ));
            stack.push((mid, y_mid, x1, y1, depth + 1));
            stack.push((x0, y0, mid, y_mid, depth + 1));
        }
    }
    interior.sort_by(|p, q| p.ppq.total_cmp(&q.ppq));
    out.extend_from_slice(&interior);
}

/// Replace the span `[pass.first().ppq, pass.last().ppq]` of `existing` with the
/// recorded `pass`, preserving existing automation outside that span.
///
/// Boundary guard points pin the old curve value at both edges so removing the
/// old points inside the pass cannot tilt the untouched outside segments. When a
/// punch boundary splits a non-linear segment (`SCurve` on either edge, or `Exp`
/// on the trailing edge) whose clipped sub-curve cannot be represented exactly by
/// a single breakpoint curve, the exterior sub-segment is adaptively baked to
/// linear breakpoints so exterior evaluation matches the original lane.
pub fn merge_pass_into_lane(
    existing: &[AutomationPoint],
    pass: &[AutomationPoint],
) -> Vec<AutomationPoint> {
    let existing = sanitize_points(existing);
    let pass = sanitize_points(pass);
    if pass.is_empty() {
        return existing;
    }
    if existing.is_empty() {
        return pass;
    }
    let start = pass[0].ppq;
    let end = pass[pass.len() - 1].ppq;
    let left: Vec<AutomationPoint> = existing
        .iter()
        .copied()
        .filter(|point| point.ppq < start)
        .collect();
    let right: Vec<AutomationPoint> = existing
        .iter()
        .copied()
        .filter(|point| point.ppq > end)
        .collect();

    let mut out = Vec::with_capacity(left.len() + pass.len() + right.len() + 2);
    out.extend_from_slice(&left);
    if !left.is_empty() {
        if let Some(&b) = existing.get(left.len()) {
            let a = left[left.len() - 1];
            if a.ppq < start
                && start < b.ppq
                && a.curve == AutomationCurveKind::SCurve
                && (b.value - a.value).abs() > 1e-7
            {
                if let Some(last) = out.last_mut() {
                    last.curve = AutomationCurveKind::Linear;
                }
                bake_clipped_segment(a, b, a.ppq, start, &mut out);
            }
        }
        out.push(AutomationPoint::new(
            start,
            sanitize_normalized(eval_lane(&existing, start)),
            AutomationCurveKind::Linear,
        ));
    }
    out.extend_from_slice(&pass);
    if !right.is_empty() {
        let first_right_idx = existing.len() - right.len();
        let split_right = if first_right_idx > 0 {
            let a = existing[first_right_idx - 1];
            let b = existing[first_right_idx];
            if a.ppq < end
                && end < b.ppq
                && matches!(
                    a.curve,
                    AutomationCurveKind::SCurve | AutomationCurveKind::Exp
                )
                && (b.value - a.value).abs() > 1e-7
            {
                Some((a, b))
            } else {
                None
            }
        } else {
            None
        };
        if let Some((a, b)) = split_right {
            out.push(AutomationPoint::new(
                end,
                sanitize_normalized(eval_lane(&existing, end)),
                AutomationCurveKind::Linear,
            ));
            bake_clipped_segment(a, b, end, b.ppq, &mut out);
        } else {
            out.push(AutomationPoint::new(
                end,
                sanitize_normalized(eval_lane(&existing, end)),
                segment_curve_at(&existing, end),
            ));
        }
    }
    out.extend_from_slice(&right);
    out.sort_by(|a, b| a.ppq.total_cmp(&b.ppq));
    out
}

fn dp_automation_indices(points: &[AutomationPoint], tolerance: f32) -> Vec<usize> {
    let count = points.len();
    if count == 0 {
        return Vec::new();
    }
    if count == 1 {
        return vec![0];
    }
    let tolerance = if tolerance.is_finite() {
        tolerance.max(0.0)
    } else {
        0.0
    };
    let mut kept = vec![false; count];
    kept[0] = true;
    kept[count - 1] = true;
    let mut stack = vec![(0usize, count - 1)];
    while let Some((a, b)) = stack.pop() {
        if b <= a + 1 {
            continue;
        }
        let dx = points[b].ppq - points[a].ppq;
        let dv = points[b].value - points[a].value;
        let mut max_error = -1.0f32;
        let mut max_index = a;
        for index in (a + 1)..b {
            let interpolated = if dx.is_finite() && dx > 1e-12 {
                let t = ((points[index].ppq - points[a].ppq) / dx).clamp(0.0, 1.0) as f32;
                if t.is_finite() {
                    points[a].value + dv * t
                } else {
                    points[a].value
                }
            } else {
                points[a].value
            };
            let error = (points[index].value - interpolated).abs();
            if error > max_error {
                max_error = error;
                max_index = index;
            }
        }
        if max_index != a && max_error > tolerance {
            kept[max_index] = true;
            stack.push((a, max_index));
            stack.push((max_index, b));
        }
    }
    (0..count).filter(|&index| kept[index]).collect()
}

/// Adaptively thin sanitized points to `limit` with increasing Douglas-Peucker
/// epsilons, always preserving the first and last point (full time span).
fn thin_automation_points_to_limit(
    points: Vec<AutomationPoint>,
    limit: usize,
) -> Vec<AutomationPoint> {
    let count = points.len();
    if count <= limit {
        return points;
    }
    if limit == 0 {
        return Vec::new();
    }
    if limit == 1 {
        return vec![points[0]];
    }
    let mut tolerance = 1e-6f32;
    let mut kept = dp_automation_indices(&points, tolerance);
    while kept.len() > limit && tolerance < 2.0 {
        tolerance = (tolerance * 2.0).max(tolerance + 1e-6);
        kept = dp_automation_indices(&points, tolerance);
    }
    if kept.len() > limit {
        kept = vec![0, count - 1];
    }
    kept.sort_unstable();
    kept.dedup();
    if kept.len() > limit {
        let mut endpoints = vec![0usize];
        if count > 1 && limit > 1 {
            endpoints.push(count - 1);
        }
        kept = endpoints;
    }
    kept.into_iter().map(|index| points[index]).collect()
}

/// Pack points into the exact 3-float tuple stream accepted by
/// `manifold/automation-lane` `CMD_SET_POINTS` (`[beat, value, curve] * n`).
///
/// When more points arrive than `max_points`, the curve is adaptively thinned
/// with Douglas-Peucker instead of dropping the tail, preserving the full time
/// span including the final point.
pub fn encode_automation_lane_command(points: &[AutomationPoint], max_points: usize) -> Vec<f32> {
    let limit = max_points.min(AUTOMATION_LANE_MAX_POINTS);
    if limit == 0 {
        return Vec::new();
    }
    let mut sanitized: Vec<AutomationPoint> = sanitize_points(points)
        .into_iter()
        .filter(|point| (point.ppq.max(0.0) as f32).is_finite())
        .collect();
    if sanitized.len() > limit {
        sanitized = thin_automation_points_to_limit(sanitized, limit);
    }
    let mut out = Vec::with_capacity(sanitized.len() * 3);
    for point in sanitized {
        let beat = point.ppq.max(0.0) as f32;
        out.push(beat);
        out.push(sanitize_normalized(point.value));
        out.push(point.curve.code() as f32);
    }
    out
}

/// Decode the packed `[beat, value, curve]` stream published through
/// `manifold/automation-lane` `CMD_SET_POINTS` (mirrors the node's `apply_command`).
pub fn decode_automation_lane_command(args: &[f32]) -> Vec<AutomationPoint> {
    if args.is_empty() || !args.len().is_multiple_of(3) {
        return Vec::new();
    }
    let mut points = Vec::new();
    for chunk in args
        .as_chunks::<3>()
        .0
        .iter()
        .take(AUTOMATION_LANE_MAX_POINTS)
    {
        if !chunk.iter().all(|value| value.is_finite()) {
            continue;
        }
        let beat = chunk[0].max(0.0);
        let value = chunk[1].clamp(0.0, 1.0);
        let curve = AutomationCurveKind::from_code(chunk[2]);
        points.push(AutomationPoint::new(f64::from(beat), value, curve));
    }
    points.sort_by(|a, b| a.ppq.total_cmp(&b.ppq));
    points
}

#[cfg(test)]
mod tests {
    use super::*;

    fn captured(index: usize, total: usize, value: f32, flags: u8) -> CapturedPoint {
        let u = if total <= 1 {
            0.0
        } else {
            index as f64 / (total - 1) as f64
        };
        CapturedPoint {
            lane_id: 1,
            gesture_seq: 1,
            ppq: u * 4.0,
            value,
            flags,
        }
    }

    fn reconstruct_linear(points: &[AutomationPoint], ppq: f64) -> f32 {
        eval_lane(points, ppq)
    }

    #[test]
    fn thins_smooth_linear_plus_sine_sweep_within_tolerance() {
        let total = 1_000usize;
        let mut raw = Vec::with_capacity(total);
        for index in 0..total {
            let u = index as f64 / (total - 1) as f64;
            let value = (0.15 + 0.5 * u + 0.08 * (std::f64::consts::TAU * 2.0 * u).sin()) as f32;
            raw.push(captured(index, total, value, 0));
        }
        let config = ThinConfig {
            value_tolerance: 0.001,
            min_ppq_delta: 0.0,
            preserve_extrema: true,
            max_points: 256,
        };
        let thinned = thin_captured_points(&raw, &config);
        assert!(thinned.len() * 5 <= raw.len(), "reduction must be >= 80%");
        assert!(thinned.len() >= 2);
        assert_eq!(thinned[0].ppq, raw[0].ppq);
        assert_eq!(thinned[thinned.len() - 1].ppq, raw[raw.len() - 1].ppq);
        let mut max_error = 0.0f32;
        for point in &raw {
            let reconstructed = reconstruct_linear(&thinned, point.ppq);
            max_error = max_error.max((reconstructed - point.value).abs());
        }
        assert!(
            max_error <= config.value_tolerance + 1e-5,
            "max reconstruction error {max_error} exceeds tolerance"
        );
        for window in thinned.windows(2) {
            assert!(window[0].ppq <= window[1].ppq);
        }
        assert!(
            thinned
                .iter()
                .all(|p| p.ppq.is_finite() && (0.0..=1.0).contains(&p.value))
        );
    }

    #[test]
    fn dense_capture_normalization_keeps_first_timestamp_and_tolerance() {
        let total = 2_000usize;
        let dt = 5e-5;
        let mut raw = Vec::with_capacity(total);
        for index in 0..total {
            let u = index as f64 / (total - 1) as f64;
            let value = (0.5 + 0.45 * (std::f64::consts::TAU * u).sin()) as f32;
            raw.push(CapturedPoint {
                lane_id: 1,
                gesture_seq: 3,
                ppq: index as f64 * dt,
                value,
                flags: 0,
            });
        }
        let config = ThinConfig::default();
        let thinned = thin_captured_points(&raw, &config);
        assert_eq!(thinned[0].ppq, raw[0].ppq);
        assert!((thinned[0].value - raw[0].value).abs() < 1e-6);
        let mut max_error = 0.0f32;
        for point in &raw {
            max_error = max_error.max((eval_lane(&thinned, point.ppq) - point.value).abs());
        }
        assert!(
            max_error <= config.value_tolerance,
            "max reconstruction error {max_error} exceeds tolerance"
        );
    }

    #[test]
    fn preserves_endpoints_extrema_and_discontinuity_step_edges() {
        // A tiny shallow peak that Douglas-Peucker alone would discard.
        let raw = vec![
            CapturedPoint {
                lane_id: 2,
                gesture_seq: 7,
                ppq: 0.0,
                value: 0.5,
                flags: FLAG_GESTURE_START,
            },
            CapturedPoint {
                lane_id: 2,
                gesture_seq: 7,
                ppq: 1.0,
                value: 0.5,
                flags: 0,
            },
            CapturedPoint {
                lane_id: 2,
                gesture_seq: 7,
                ppq: 2.0,
                value: 0.5005,
                flags: 0,
            },
            CapturedPoint {
                lane_id: 2,
                gesture_seq: 7,
                ppq: 3.0,
                value: 0.5,
                flags: 0,
            },
            CapturedPoint {
                lane_id: 2,
                gesture_seq: 7,
                ppq: 3.0,
                value: 0.5,
                flags: 0,
            },
            CapturedPoint {
                lane_id: 2,
                gesture_seq: 7,
                ppq: 4.0,
                value: 0.75,
                flags: FLAG_DISCONTINUITY,
            },
            CapturedPoint {
                lane_id: 2,
                gesture_seq: 7,
                ppq: 5.0,
                value: 0.75,
                flags: FLAG_GESTURE_END,
            },
        ];
        let config = ThinConfig {
            value_tolerance: 0.01,
            min_ppq_delta: 0.0,
            preserve_extrema: true,
            max_points: 256,
        };
        let thinned = thin_captured_points(&raw, &config);
        assert!(thinned.iter().any(|p| p.ppq == 2.0));
        assert!(thinned.iter().any(|p| p.ppq == 0.0));
        assert!(thinned.iter().any(|p| p.ppq == 5.0));
        let edge = thinned
            .iter()
            .find(|p| p.ppq == 4.0 && p.value == 0.75)
            .expect("discontinuity anchor retained");
        assert_eq!(edge.value, 0.75);
        let position = thinned.iter().position(|p| *p == *edge).unwrap();
        assert!(position > 0);
        assert_eq!(thinned[position - 1].curve, AutomationCurveKind::Step);
        // The predecessor raw point pins the old value before the step edge.
        assert_eq!(thinned[position - 1].ppq, 3.0);

        // With preserve_extrema disabled the tiny peak is allowed to vanish.
        let flat = thin_captured_points(
            &raw,
            &ThinConfig {
                preserve_extrema: false,
                ..config
            },
        );
        assert!(!flat.iter().any(|p| p.ppq == 2.0));
    }

    #[test]
    fn sanitizes_nonfinite_and_sorts_and_caps_points() {
        let mut raw = Vec::new();
        for index in (0..40usize).rev() {
            raw.push(captured(index, 40, (index as f32 / 39.0) * 1.5, 0));
        }
        raw.push(CapturedPoint {
            lane_id: 1,
            gesture_seq: 1,
            ppq: f64::NAN,
            value: 0.5,
            flags: 0,
        });
        raw.push(CapturedPoint {
            lane_id: 1,
            gesture_seq: 1,
            ppq: 2.0,
            value: f32::NAN,
            flags: 0,
        });
        let config = ThinConfig {
            value_tolerance: 0.0001,
            min_ppq_delta: 0.0,
            preserve_extrema: true,
            max_points: 12,
        };
        let thinned = thin_captured_points(&raw, &config);
        assert!(thinned.len() <= 12);
        assert!(thinned.len() >= 2);
        assert_eq!(thinned[0].ppq, 0.0);
        assert_eq!(thinned[thinned.len() - 1].ppq, 4.0);
        assert!(
            thinned
                .iter()
                .all(|p| p.ppq.is_finite() && (0.0..=1.0).contains(&p.value))
        );
        for window in thinned.windows(2) {
            assert!(window[0].ppq <= window[1].ppq);
        }
    }

    #[test]
    fn punch_merge_preserves_outside_and_guards_boundaries() {
        let mut existing = Vec::new();
        for beat in 0..=16 {
            let value = 0.1 + 0.03 * beat as f32;
            existing.push(AutomationPoint::new(
                f64::from(beat),
                value,
                AutomationCurveKind::Linear,
            ));
        }
        let pass = vec![
            AutomationPoint::new(4.0, 0.9, AutomationCurveKind::Linear),
            AutomationPoint::new(5.5, 0.2, AutomationCurveKind::Exp),
            AutomationPoint::new(8.0, 0.65, AutomationCurveKind::Linear),
        ];
        let merged = merge_pass_into_lane(&existing, &pass);

        for old in existing.iter().filter(|p| p.ppq < 4.0 || p.ppq > 8.0) {
            assert!(
                merged.contains(old),
                "outside existing point {old:?} must be untouched"
            );
        }
        for recorded in &pass {
            assert!(merged.contains(recorded));
        }
        // Strict interior of the punched span follows the recorded pass.
        assert!((eval_lane(&merged, 4.5) - eval_lane(&pass, 4.5)).abs() < 1e-6);
        assert!((eval_lane(&merged, 6.5) - eval_lane(&pass, 6.5)).abs() < 1e-6);
        assert!((eval_lane(&merged, 5.5) - 0.2).abs() < 1e-6);
        // Outside curves did not tilt into the new pass values.
        for probe in [0.5, 2.25, 3.5, 8.5, 9.5, 12.75, 15.5] {
            let before = eval_lane(&existing, probe);
            let after = eval_lane(&merged, probe);
            assert!(
                (before - after).abs() < 1e-5,
                "probe {probe}: before {before} after {after}"
            );
        }
        for window in merged.windows(2) {
            assert!(window[0].ppq <= window[1].ppq);
        }
    }

    #[test]
    fn punch_after_tail_keeps_trailing_exterior_flat() {
        let existing = vec![
            AutomationPoint::new(0.0, 0.3, AutomationCurveKind::Linear),
            AutomationPoint::new(1.0, 0.3, AutomationCurveKind::Linear),
            AutomationPoint::new(2.0, 0.3, AutomationCurveKind::Linear),
            AutomationPoint::new(3.0, 0.3, AutomationCurveKind::Linear),
        ];
        let pass = vec![
            AutomationPoint::new(5.0, 0.8, AutomationCurveKind::Linear),
            AutomationPoint::new(6.0, 0.9, AutomationCurveKind::Linear),
        ];
        let merged = merge_pass_into_lane(&existing, &pass);
        for old in &existing {
            assert!(merged.contains(old));
        }
        for recorded in &pass {
            assert!(merged.contains(recorded));
        }
        for probe in [3.0, 3.5, 4.0, 4.5, 4.99] {
            let value = eval_lane(&merged, probe);
            assert!(
                (value - 0.3).abs() < 1e-6,
                "exterior probe {probe} tilted to {value}"
            );
        }
    }

    #[test]
    fn punch_before_head_keeps_leading_exterior_flat() {
        let existing = vec![
            AutomationPoint::new(2.0, 0.4, AutomationCurveKind::Linear),
            AutomationPoint::new(3.0, 0.4, AutomationCurveKind::Linear),
            AutomationPoint::new(4.0, 0.4, AutomationCurveKind::Linear),
            AutomationPoint::new(5.0, 0.4, AutomationCurveKind::Linear),
        ];
        let pass = vec![
            AutomationPoint::new(0.0, 0.1, AutomationCurveKind::Linear),
            AutomationPoint::new(1.0, 0.2, AutomationCurveKind::Linear),
        ];
        let merged = merge_pass_into_lane(&existing, &pass);
        for old in &existing {
            assert!(merged.contains(old));
        }
        for recorded in &pass {
            assert!(merged.contains(recorded));
        }
        for probe in [1.01, 1.25, 1.5, 1.75, 1.99, 2.5] {
            let value = eval_lane(&merged, probe);
            assert!(
                (value - 0.4).abs() < 1e-6,
                "exterior probe {probe} tilted to {value}"
            );
        }
    }

    #[test]
    fn automation_lane_command_round_trips_and_matches_packed_layout() {
        let points = vec![
            AutomationPoint::new(0.0, 0.1, AutomationCurveKind::Linear),
            AutomationPoint::new(0.5, 0.9, AutomationCurveKind::Exp),
            AutomationPoint::new(1.0, 0.25, AutomationCurveKind::SCurve),
            AutomationPoint::new(1.5, 0.5, AutomationCurveKind::Step),
            AutomationPoint::new(4.0, 1.0, AutomationCurveKind::Linear),
        ];
        let packed = encode_automation_lane_command(&points, 256);
        assert_eq!(packed.len(), points.len() * 3);
        assert_eq!(&packed[0..6], &[0.0, 0.1, 0.0, 0.5, 0.9, 1.0]);
        let decoded = decode_automation_lane_command(&packed);
        assert_eq!(decoded, points);

        let short = encode_automation_lane_command(&points, 2);
        assert_eq!(short.len(), 6);
        assert_eq!(decode_automation_lane_command(&short).len(), 2);

        // Points that overflow f32 are filtered before max_points truncation.
        let overflow = [
            AutomationPoint::new(f64::MAX, 0.5, AutomationCurveKind::Linear),
            AutomationPoint::new(1.0, 0.25, AutomationCurveKind::Linear),
        ];
        let filtered = encode_automation_lane_command(&overflow, 1);
        assert_eq!(filtered, vec![1.0, 0.25, 0.0]);

        let mut many = Vec::new();
        for index in 0..300 {
            many.push(AutomationPoint::new(
                index as f64 * 0.1,
                (index % 100) as f32 / 100.0,
                AutomationCurveKind::Linear,
            ));
        }
        let kept = encode_automation_lane_command(&many, 512);
        assert_eq!(kept.len(), many.len() * 3);
        assert_eq!(decode_automation_lane_command(&kept).len(), many.len());

        // Malformed tuples and non-finite chunks are rejected like apply_command.
        assert!(decode_automation_lane_command(&[0.0, 0.5]).is_empty());
        assert!(decode_automation_lane_command(&[]).is_empty());
        let mixed = [2.0, 0.3, 3.0, f32::NAN, 0.5, 0.0, 1.0, 0.8, 9.0];
        let decoded = decode_automation_lane_command(&mixed);
        assert_eq!(decoded.len(), 2);
        assert_eq!(decoded[0].ppq, 1.0);
        assert_eq!(decoded[0].value, 0.8);
        assert_eq!(decoded[0].curve, AutomationCurveKind::Step);
        assert_eq!(decoded[1].ppq, 2.0);
        assert_eq!(decoded[1].curve, AutomationCurveKind::Step);
    }

    #[test]
    fn punch_merge_into_scurve_and_exp_preserves_exterior_curve_evaluation() {
        let existing = vec![
            AutomationPoint::new(0.0, 0.0, AutomationCurveKind::SCurve),
            AutomationPoint::new(4.0, 1.0, AutomationCurveKind::Linear),
        ];
        let pass = vec![
            AutomationPoint::new(2.0, 0.75, AutomationCurveKind::Linear),
            AutomationPoint::new(3.0, 0.25, AutomationCurveKind::Linear),
        ];
        let merged = merge_pass_into_lane(&existing, &pass);

        // P06b: exterior PPQ 1.0 on 0..4 S-curve must remain 0.15625 (not tilt to 0.25).
        let at_1 = eval_lane(&merged, 1.0);
        assert!(
            (at_1 - 0.15625).abs() < 1e-6,
            "expected PPQ 1.0 == 0.15625, got {at_1}"
        );
        // Check probes across both exterior edges (leading and trailing).
        for probe in [
            0.0, 0.25, 0.5, 0.75, 1.0, 1.33, 1.5, 1.9, 3.1, 3.5, 3.77, 4.0,
        ] {
            let expected = eval_lane(&existing, probe);
            let actual = eval_lane(&merged, probe);
            assert!(
                (actual - expected).abs() < 1e-4,
                "SCurve exterior probe {probe}: expected {expected}, got {actual}"
            );
        }
        // Interior punch follows pass.
        assert!((eval_lane(&merged, 2.5) - 0.5).abs() < 1e-6);

        // Exp curve trailing exterior segment must also stay accurate after punch.
        let exp_existing = vec![
            AutomationPoint::new(0.0, 0.0, AutomationCurveKind::Exp),
            AutomationPoint::new(4.0, 1.0, AutomationCurveKind::Linear),
        ];
        let exp_merged = merge_pass_into_lane(&exp_existing, &pass);
        for probe in [0.5, 1.0, 1.5, 3.25, 3.5, 3.75] {
            let expected = eval_lane(&exp_existing, probe);
            let actual = eval_lane(&exp_merged, probe);
            assert!(
                (actual - expected).abs() < 1e-4,
                "Exp exterior probe {probe}: expected {expected}, got {actual}"
            );
        }
        for window in merged.windows(2) {
            assert!(window[0].ppq <= window[1].ppq);
        }
        assert!(merged.len() <= AUTOMATION_LANE_MAX_POINTS);
    }

    #[test]
    fn encode_preserves_full_time_span_beyond_old_and_new_caps() {
        // > old 256 cap but <= new 4096 cap: every point survives intact.
        let points_300: Vec<AutomationPoint> = (0..300)
            .map(|index| {
                let value = 0.5 + 0.4 * ((index as f32) * 0.37).sin();
                AutomationPoint::new(index as f64 * 0.05, value, AutomationCurveKind::Linear)
            })
            .collect();
        let packed_300 = encode_automation_lane_command(&points_300, AUTOMATION_LANE_MAX_POINTS);
        assert_eq!(packed_300.len(), points_300.len() * 3);
        let decoded_300 = decode_automation_lane_command(&packed_300);
        assert_eq!(decoded_300.len(), points_300.len());
        assert_eq!(decoded_300[0].ppq, 0.0);
        assert!(
            (decoded_300[decoded_300.len() - 1].ppq - points_300[points_300.len() - 1].ppq).abs()
                < 1e-3
        );

        // > 4096 cap: adaptive DP thinning keeps the full time span and final
        // point instead of silently truncating the tail.
        let total = 5_000usize;
        let points_5000: Vec<AutomationPoint> = (0..total)
            .map(|index| {
                let u = index as f32 / (total - 1) as f32;
                let value = 0.5 + 0.4 * (u * 27.0).sin();
                AutomationPoint::new(index as f64 * 0.01, value, AutomationCurveKind::Linear)
            })
            .collect();
        let packed_5000 = encode_automation_lane_command(&points_5000, AUTOMATION_LANE_MAX_POINTS);
        assert!(packed_5000.len() <= AUTOMATION_LANE_MAX_POINTS * 3);
        assert!(packed_5000.len() >= 6);
        let decoded_5000 = decode_automation_lane_command(&packed_5000);
        assert!(decoded_5000.len() <= AUTOMATION_LANE_MAX_POINTS);
        assert!(decoded_5000.len() >= 2);
        assert_eq!(decoded_5000[0].ppq, 0.0);
        let expected_last_ppq = (total - 1) as f64 * 0.01;
        assert!(
            (decoded_5000[decoded_5000.len() - 1].ppq - expected_last_ppq).abs() < 1e-3,
            "final point must not be truncated"
        );
        let expected_last_value = points_5000[points_5000.len() - 1].value;
        assert!((decoded_5000[decoded_5000.len() - 1].value - expected_last_value).abs() < 1e-5);
    }
}
