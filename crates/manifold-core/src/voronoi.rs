//! Exact 2D Voronoi / Sibson natural neighbor weight solver for N-site (`N = 2..=16`)
//! patch morphing, with morph-aware `QualityTier` (`Studio` / `Live` / `Eco`) pruning.
//!
//! Strictly stack-allocated and zero-allocation during real-time evaluation. Internal
//! half-plane polygon clipping uses `f64` for exact numerical parity with the JavaScript
//! `@shamanicarts/manifold/voronoi-morph` implementation.

use manifold_node::QualityTier;

pub use crate::morph_physics::{
    MAX_MOOD_IMPULSES, MAX_ORBIT_WAYPOINTS, MorphOrbitConfig, MorphOrbitKind, MorphPhysics,
    MorphPhysicsConfig, MorphPhysicsMode, MorphPhysicsStep,
};

/// Maximum number of sites supported in a 2D Voronoi morph field.
pub const MAX_VORONOI_SITES: usize = 16;
/// Padded domain lower bound so boundary sites in `[0, 1]^2` have symmetric cells.
pub const VORONOI_DOMAIN_MIN: f64 = -0.5;
/// Padded domain upper bound so boundary sites in `[0, 1]^2` have symmetric cells.
pub const VORONOI_DOMAIN_MAX: f64 = 1.5;
/// Euclidean distance threshold below which a query snaps directly to a site center.
pub const VORONOI_SITE_EPSILON: f64 = 1.0e-6;
/// Tail weight threshold pruned in [`QualityTier::Studio`] to prevent
/// sub-audible (`< -40 dB`) Sibson corner slivers from waking dormant engines.
pub const VORONOI_STUDIO_PRUNE_THRESHOLD: f32 = 0.01;
/// Tail weight threshold pruned in [`QualityTier::Live`].
pub const VORONOI_LIVE_PRUNE_THRESHOLD: f32 = 0.02;
/// Tail weight threshold pruned in [`QualityTier::Eco`].
pub const VORONOI_ECO_PRUNE_THRESHOLD: f32 = 0.08;
/// Maximum number of active sites retained in [`QualityTier::Eco`].
pub const VORONOI_ECO_MAX_ACTIVE: usize = 2;

const MAX_POLY_VERTS: usize = 32;
const SITE_EPSILON_SQ: f64 = VORONOI_SITE_EPSILON * VORONOI_SITE_EPSILON;
const VERTEX_DEDUP_EPS_SQ: f64 = 1.0e-24;
const BISECTOR_EPS_SQ: f64 = 1.0e-18;

/// Internal 2D point in double precision for exact polygon clipping.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Vec2 {
    x: f64,
    y: f64,
}

impl Vec2 {
    #[inline]
    const fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }

    #[inline]
    fn sub(self, rhs: Self) -> Self {
        Self::new(self.x - rhs.x, self.y - rhs.y)
    }

    #[inline]
    fn dot(self, rhs: Self) -> f64 {
        self.x * rhs.x + self.y * rhs.y
    }

    #[inline]
    fn dist_sq(self, rhs: Self) -> f64 {
        let dx = self.x - rhs.x;
        let dy = self.y - rhs.y;
        dx * dx + dy * dy
    }

    #[inline]
    fn lerp(self, rhs: Self, t: f64) -> Self {
        Self::new(self.x + (rhs.x - self.x) * t, self.y + (rhs.y - self.y) * t)
    }
}

/// Fixed-capacity stack-allocated convex polygon buffer (CCW vertex order).
#[derive(Clone, Copy, Debug)]
struct Poly {
    verts: [Vec2; MAX_POLY_VERTS],
    len: usize,
}

impl Poly {
    #[inline]
    const fn empty() -> Self {
        Self {
            verts: [Vec2::new(0.0, 0.0); MAX_POLY_VERTS],
            len: 0,
        }
    }

    #[inline]
    const fn domain_box() -> Self {
        let mut verts = [Vec2::new(0.0, 0.0); MAX_POLY_VERTS];
        verts[0] = Vec2::new(VORONOI_DOMAIN_MIN, VORONOI_DOMAIN_MIN);
        verts[1] = Vec2::new(VORONOI_DOMAIN_MAX, VORONOI_DOMAIN_MIN);
        verts[2] = Vec2::new(VORONOI_DOMAIN_MAX, VORONOI_DOMAIN_MAX);
        verts[3] = Vec2::new(VORONOI_DOMAIN_MIN, VORONOI_DOMAIN_MAX);
        Self { verts, len: 4 }
    }

    #[inline]
    fn push_dedup(&mut self, pt: Vec2) {
        if self.len > 0 && self.verts[self.len - 1].dist_sq(pt) <= VERTEX_DEDUP_EPS_SQ {
            return;
        }
        if self.len < MAX_POLY_VERTS {
            self.verts[self.len] = pt;
            self.len += 1;
        }
    }

    /// Clip this convex polygon against the half-plane `dot(p - mid, normal) <= 0`.
    fn clip_half_plane(&self, mid: Vec2, normal: Vec2) -> Self {
        let mut out = Self::empty();
        if self.len < 3 {
            return out;
        }
        let mut prev = self.verts[self.len - 1];
        let mut prev_d = prev.sub(mid).dot(normal);

        for &curr in self.verts.iter().take(self.len) {
            let curr_d = curr.sub(mid).dot(normal);
            let prev_in = prev_d <= 0.0;
            let curr_in = curr_d <= 0.0;

            if prev_in && curr_in {
                out.push_dedup(curr);
            } else if prev_in && !curr_in {
                let denom = prev_d - curr_d;
                if denom.abs() > 1.0e-30 {
                    let t = (prev_d / denom).clamp(0.0, 1.0);
                    out.push_dedup(prev.lerp(curr, t));
                }
            } else if !prev_in && curr_in {
                let denom = prev_d - curr_d;
                if denom.abs() > 1.0e-30 {
                    let t = (prev_d / denom).clamp(0.0, 1.0);
                    out.push_dedup(prev.lerp(curr, t));
                }
                out.push_dedup(curr);
            }

            prev = curr;
            prev_d = curr_d;
        }

        if out.len > 1 && out.verts[0].dist_sq(out.verts[out.len - 1]) <= VERTEX_DEDUP_EPS_SQ {
            out.len -= 1;
        }
        if out.len < 3 {
            out.len = 0;
        }
        out
    }

    /// Unsigned area via the shoelace formula.
    #[inline]
    fn area(&self) -> f64 {
        if self.len < 3 {
            return 0.0;
        }
        let mut sum = 0.0;
        let mut prev = self.verts[self.len - 1];
        for &curr in self.verts.iter().take(self.len) {
            sum += prev.x * curr.y - curr.x * prev.y;
            prev = curr;
        }
        0.5 * sum.abs()
    }
}

/// Normalized `[0.0..=1.0]^2` coordinate of a Voronoi morph site.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct VoronoiSiteCoord {
    pub x: f32,
    pub y: f32,
}

impl VoronoiSiteCoord {
    #[inline]
    pub fn new(x: f32, y: f32) -> Self {
        Self {
            x: clamp_unit(x),
            y: clamp_unit(y),
        }
    }

    #[inline]
    fn as_vec2(self) -> Vec2 {
        Vec2::new(f64::from(self.x), f64::from(self.y))
    }
}

/// Evaluated Sibson natural-neighbor weights and activity masks (stack-only, RT-safe).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VoronoiWeights {
    pub weights: [f32; MAX_VORONOI_SITES],
    pub count: usize,
    pub active_mask: u16,
    pub pruned_mask: u16,
}

impl Default for VoronoiWeights {
    fn default() -> Self {
        Self::empty()
    }
}

impl VoronoiWeights {
    #[inline]
    pub const fn empty() -> Self {
        Self {
            weights: [0.0; MAX_VORONOI_SITES],
            count: 0,
            active_mask: 0,
            pruned_mask: 0,
        }
    }

    #[inline]
    pub fn as_slice(&self) -> &[f32] {
        &self.weights[..self.count.min(MAX_VORONOI_SITES)]
    }

    #[inline]
    pub const fn active_count(&self) -> u32 {
        self.active_mask.count_ones()
    }

    #[inline]
    pub const fn pruned_count(&self) -> u32 {
        self.pruned_mask.count_ones()
    }

    #[inline]
    pub const fn is_active(&self, index: usize) -> bool {
        index < self.count && (self.active_mask & (1u16 << index)) != 0
    }

    #[inline]
    pub const fn is_pruned(&self, index: usize) -> bool {
        index < self.count && (self.pruned_mask & (1u16 << index)) != 0
    }
}

/// Precomputed stack-backed Voronoi diagram over `0..=16` sites in `[0, 1]^2`.
///
/// Cell polygons are built via exact Sutherland-Hodgman half-plane clipping whenever
/// sites are added, moved, or removed. Per-block query evaluation (`evaluate`,
/// `evaluate_raw`) performs strictly zero heap allocations.
#[derive(Clone, Debug)]
pub struct VoronoiField {
    sites: [VoronoiSiteCoord; MAX_VORONOI_SITES],
    cells: [Poly; MAX_VORONOI_SITES],
    count: usize,
}

impl Default for VoronoiField {
    fn default() -> Self {
        Self::new()
    }
}

impl VoronoiField {
    #[inline]
    pub const fn new() -> Self {
        Self {
            sites: [VoronoiSiteCoord { x: 0.0, y: 0.0 }; MAX_VORONOI_SITES],
            cells: [Poly::empty(); MAX_VORONOI_SITES],
            count: 0,
        }
    }

    /// Build a precomputed Voronoi field from up to [`MAX_VORONOI_SITES`] `(x, y)` pairs.
    pub fn from_coords(coords: &[(f32, f32)]) -> Self {
        let mut field = Self::new();
        let n = coords.len().min(MAX_VORONOI_SITES);
        for (i, &(x, y)) in coords.iter().take(n).enumerate() {
            field.sites[i] = VoronoiSiteCoord::new(x, y);
        }
        field.count = n;
        field.rebuild_cells();
        field
    }

    #[inline]
    pub const fn count(&self) -> usize {
        self.count
    }

    #[inline]
    pub fn coords(&self) -> &[VoronoiSiteCoord] {
        &self.sites[..self.count]
    }

    /// Update an existing site's coordinates in place and rebuild Voronoi cells (zero alloc).
    pub fn set_site_coord(&mut self, index: usize, x: f32, y: f32) -> bool {
        if index >= self.count || !x.is_finite() || !y.is_finite() {
            return false;
        }
        self.sites[index] = VoronoiSiteCoord::new(x, y);
        self.rebuild_cells();
        true
    }

    /// Append a new site coordinate up to [`MAX_VORONOI_SITES`] and rebuild cells (zero alloc).
    pub fn push_site_coord(&mut self, x: f32, y: f32) -> Option<usize> {
        if self.count >= MAX_VORONOI_SITES || !x.is_finite() || !y.is_finite() {
            return None;
        }
        let idx = self.count;
        self.sites[idx] = VoronoiSiteCoord::new(x, y);
        self.count += 1;
        self.rebuild_cells();
        Some(idx)
    }

    /// Remove a site by index, shifting subsequent sites down, and rebuild cells (zero alloc).
    pub fn remove_site_coord(&mut self, index: usize) -> bool {
        if index >= self.count {
            return false;
        }
        for i in index..(self.count - 1) {
            self.sites[i] = self.sites[i + 1];
        }
        self.count -= 1;
        self.sites[self.count] = VoronoiSiteCoord::default();
        self.cells[self.count] = Poly::empty();
        self.rebuild_cells();
        true
    }

    /// Area of site `index`'s clipped Voronoi cell within the padded bounding box.
    pub fn cell_area(&self, index: usize) -> f64 {
        if index >= self.count {
            return 0.0;
        }
        self.cells[index].area()
    }

    fn rebuild_cells(&mut self) {
        let n = self.count;
        for i in 0..n {
            let mut poly = Poly::domain_box();
            let si = self.sites[i].as_vec2();
            for (j, site_j) in self.sites.iter().enumerate().take(n) {
                if i == j {
                    continue;
                }
                let sj = site_j.as_vec2();
                let normal = sj.sub(si);
                if normal.dot(normal) <= BISECTOR_EPS_SQ {
                    continue;
                }
                let mid = Vec2::new(0.5 * (si.x + sj.x), 0.5 * (si.y + sj.y));
                poly = poly.clip_half_plane(mid, normal);
                if poly.len < 3 {
                    break;
                }
            }
            self.cells[i] = poly;
        }
        for cell in self.cells.iter_mut().take(MAX_VORONOI_SITES).skip(n) {
            *cell = Poly::empty();
        }
    }

    /// Compute exact unpruned Sibson natural-neighbor weights (`QualityTier::Studio`).
    /// Strictly stack-allocated and zero-allocation.
    pub fn evaluate_raw(&self, qx: f32, qy: f32) -> VoronoiWeights {
        let n = self.count;
        let mut out = VoronoiWeights::empty();
        out.count = n;
        if n == 0 {
            return out;
        }
        if n == 1 {
            out.weights[0] = 1.0;
            out.active_mask = 1;
            return out;
        }

        let q = Vec2::new(f64::from(clamp_unit(qx)), f64::from(clamp_unit(qy)));

        // Exact site-center snap within VORONOI_SITE_EPSILON (handles coincident sites evenly).
        let mut hit_mask: u16 = 0;
        let mut hit_count: u32 = 0;
        for (i, site) in self.sites.iter().enumerate().take(n) {
            if q.dist_sq(site.as_vec2()) <= SITE_EPSILON_SQ {
                hit_mask |= 1u16 << i;
                hit_count += 1;
            }
        }
        if hit_count > 0 {
            let w = (1.0 / f64::from(hit_count)) as f32;
            for (i, weight) in out.weights.iter_mut().enumerate().take(n) {
                if (hit_mask & (1u16 << i)) != 0 {
                    *weight = w;
                }
            }
            out.active_mask = hit_mask;
            return out;
        }

        // Clip each existing cell V_i against the bisector half-plane closer to q than s_i:
        // dot(p - mid(q, s_i), s_i - q) <= 0.
        let mut stolen = [0.0f64; MAX_VORONOI_SITES];
        let mut total_area = 0.0f64;
        for i in 0..n {
            let si = self.sites[i].as_vec2();
            let mid = Vec2::new(0.5 * (q.x + si.x), 0.5 * (q.y + si.y));
            let normal = si.sub(q);
            let clipped = self.cells[i].clip_half_plane(mid, normal);
            let area = clipped.area();
            if area > 0.0 {
                stolen[i] = area;
                total_area += area;
            }
        }

        if total_area > 1.0e-18 {
            for i in 0..n {
                if stolen[i] > 0.0 {
                    let w = (stolen[i] / total_area) as f32;
                    if w > 0.0 {
                        out.weights[i] = w;
                        out.active_mask |= 1u16 << i;
                    }
                }
            }
            return out;
        }

        // Defensive fallback for degenerate geometry: snap to nearest site.
        let mut best_idx = 0usize;
        let mut best_d2 = f64::INFINITY;
        for (i, site) in self.sites.iter().enumerate().take(n) {
            let d2 = q.dist_sq(site.as_vec2());
            if d2 < best_d2 {
                best_d2 = d2;
                best_idx = i;
            }
        }
        out.weights[best_idx] = 1.0;
        out.active_mask = 1u16 << best_idx;
        out
    }

    /// Compute Sibson weights with morph-aware `QualityTier` pruning.
    /// Strictly stack-allocated and zero-allocation.
    pub fn evaluate(&self, qx: f32, qy: f32, tier: QualityTier) -> VoronoiWeights {
        let raw = self.evaluate_raw(qx, qy);
        apply_quality_pruning(raw, self.coords(), qx, qy, tier)
    }
}

/// Apply morph-aware `QualityTier` pruning (`Studio` / `Live` / `Eco`) to raw Sibson weights
/// and re-normalize active weights to sum to `1.0`. Zero heap allocations.
pub fn apply_quality_pruning(
    raw: VoronoiWeights,
    coords: &[VoronoiSiteCoord],
    qx: f32,
    qy: f32,
    tier: QualityTier,
) -> VoronoiWeights {
    let n = raw.count.min(MAX_VORONOI_SITES);
    if n <= 1 {
        return raw;
    }

    let q = Vec2::new(f64::from(clamp_unit(qx)), f64::from(clamp_unit(qy)));
    let mut kept = [0.0f64; MAX_VORONOI_SITES];

    match tier {
        QualityTier::Studio => {
            for i in 0..n {
                let w = raw.weights[i];
                if w >= VORONOI_STUDIO_PRUNE_THRESHOLD {
                    kept[i] = f64::from(w);
                }
            }
        }
        QualityTier::Live => {
            for i in 0..n {
                let w = raw.weights[i];
                if w >= VORONOI_LIVE_PRUNE_THRESHOLD {
                    kept[i] = f64::from(w);
                }
            }
        }
        QualityTier::Eco => {
            // Rank sites by raw weight descending, breaking ties by squared distance ascending,
            // then site index ascending. Keep at most VORONOI_ECO_MAX_ACTIVE (2).
            let mut order = [0usize; MAX_VORONOI_SITES];
            let mut d2s = [0.0f64; MAX_VORONOI_SITES];
            for i in 0..n {
                order[i] = i;
                d2s[i] = coords
                    .get(i)
                    .map_or(f64::INFINITY, |c| q.dist_sq(c.as_vec2()));
            }
            for i in 1..n {
                let key = order[i];
                let key_w = raw.weights[key];
                let key_d2 = d2s[key];
                let mut j = i;
                while j > 0 {
                    let prev = order[j - 1];
                    let prev_w = raw.weights[prev];
                    let prev_d2 = d2s[prev];
                    let better = key_w > prev_w
                        || (key_w == prev_w
                            && (key_d2 < prev_d2 || (key_d2 == prev_d2 && key < prev)));
                    if better {
                        order[j] = prev;
                        j -= 1;
                    } else {
                        break;
                    }
                }
                order[j] = key;
            }
            let top_k = n.min(VORONOI_ECO_MAX_ACTIVE);
            for &idx in &order[..top_k] {
                let w = raw.weights[idx];
                if w >= VORONOI_ECO_PRUNE_THRESHOLD {
                    kept[idx] = f64::from(w);
                }
            }
        }
    }

    let mut sum = 0.0f64;
    for val in kept.iter().take(n) {
        sum += *val;
    }

    // Always retain the single heaviest site if every candidate fell below threshold.
    if sum <= 0.0 {
        let mut best_idx = 0usize;
        let mut best_w = -1.0f32;
        let mut best_d2 = f64::INFINITY;
        for (i, &w) in raw.weights.iter().enumerate().take(n) {
            let d2 = coords
                .get(i)
                .map_or(f64::INFINITY, |c| q.dist_sq(c.as_vec2()));
            if w > best_w || (w == best_w && d2 < best_d2) {
                best_w = w;
                best_d2 = d2;
                best_idx = i;
            }
        }
        kept[best_idx] = 1.0;
        sum = 1.0;
    }

    let mut out = VoronoiWeights::empty();
    out.count = n;
    for i in 0..n {
        if kept[i] > 0.0 {
            out.weights[i] = (kept[i] / sum) as f32;
            out.active_mask |= 1u16 << i;
        } else if raw.weights[i] > 0.0 {
            out.pruned_mask |= 1u16 << i;
        }
    }
    out
}

/// One-shot stack-allocated Sibson weight solver for up to [`MAX_VORONOI_SITES`] coordinates.
pub fn solve_sibson_weights(
    coords: &[(f32, f32)],
    qx: f32,
    qy: f32,
    tier: QualityTier,
) -> VoronoiWeights {
    VoronoiField::from_coords(coords).evaluate(qx, qy, tier)
}

#[inline]
fn clamp_unit(value: f32) -> f32 {
    if !value.is_finite() {
        return 0.0;
    }
    value.clamp(0.0, 1.0)
}
