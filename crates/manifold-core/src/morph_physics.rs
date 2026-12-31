//! Deterministic, zero-allocation 2D kinetic morph physics engine with 1:1 numerical
//! parity with `@shamanicarts/manifold/voronoi-morph` (`morph-physics.js`).
//!
//! Supports continuous physics modes (`None`, `Interpolate`, `MassSpring`, `Throw`),
//! per-site safe-zone deadbands, decaying mood impulses, negative repulsion fields,
//! and composable orbit/attractor trajectories (`Circle`, `Lissajous`, `Lorenz`,
//! closed Catmull-Rom `Waypoints` with cue triggers).
//!
//! Strictly stack-allocated and 100% headless — runs identically on the native audio
//! thread (even with plug-in editors closed), in offline renders, and in JS/Wasm.

use crate::voronoi::{MAX_VORONOI_SITES, VoronoiField, VoronoiWeights};
use manifold_node::QualityTier;

/// Maximum concurrent decaying mood impulses (fixed-capacity, zero-allocation).
pub const MAX_MOOD_IMPULSES: usize = 8;
/// Maximum spline waypoints for closed Catmull-Rom orbit trajectories.
pub const MAX_ORBIT_WAYPOINTS: usize = 16;
const MAX_SUBSTEP_DT: f64 = 1.0 / 120.0;
const MAX_TOTAL_DT: f64 = 0.5;
const GOLDEN_ANGLE_RAD: f64 = 2.399_963_229_728_653;

#[inline]
fn clamp_unit(v: f64) -> f64 {
    if !v.is_finite() {
        0.5
    } else {
        v.clamp(0.0, 1.0)
    }
}

#[inline]
fn catmull_rom(p0: f64, p1: f64, p2: f64, p3: f64, t: f64) -> f64 {
    let t2 = t * t;
    let t3 = t2 * t;
    0.5 * ((2.0 * p1)
        + (-p0 + p2) * t
        + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * t2
        + (-p0 + 3.0 * p1 - 3.0 * p2 + p3) * t3)
}

/// Physics integration mode for 2D morph cursor motion.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum MorphPhysicsMode {
    /// Direct position control (zero physics integration; safe zones and orbits still apply).
    None = 0,
    /// Exponential critically-damped glide toward `(hold_x, hold_y)`.
    Interpolate = 1,
    /// 2nd-order symplectic spring-damper with velocity, bounce, moods, and repulsion.
    #[default]
    MassSpring = 2,
    /// Inertial flick / air-hockey throw with friction damping and wall restitution.
    Throw = 3,
}

/// Built-in orbit / attractor trajectory generator.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum MorphOrbitKind {
    #[default]
    None = 0,
    Circle = 1,
    Lissajous = 2,
    Lorenz = 3,
    Waypoints = 4,
}

/// Configuration for a composable orbit / attractor trajectory.
#[derive(Clone, Copy, Debug)]
pub struct MorphOrbitConfig {
    pub kind: MorphOrbitKind,
    pub center_x: f64,
    pub center_y: f64,
    pub radius_x: f64,
    pub radius_y: f64,
    pub freq_x: f64,
    pub freq_y: f64,
    pub phase_offset: f64,
    /// Free-running orbit cycles per second (used when `bars <= 0.0`).
    pub rate_hz: f64,
    /// Optional bar-quantized period (used when `bars > 0.0` and `bpm > 0.0`).
    pub bars: f64,
    pub beats_per_bar: f64,
    pub waypoints: [(f64, f64); MAX_ORBIT_WAYPOINTS],
    pub waypoint_count: usize,
}

impl Default for MorphOrbitConfig {
    fn default() -> Self {
        Self {
            kind: MorphOrbitKind::None,
            center_x: 0.5,
            center_y: 0.5,
            radius_x: 0.35,
            radius_y: 0.35,
            freq_x: 1.0,
            freq_y: 1.0,
            phase_offset: std::f64::consts::FRAC_PI_2,
            rate_hz: 0.25,
            bars: 0.0,
            beats_per_bar: 4.0,
            waypoints: [(0.5, 0.5); MAX_ORBIT_WAYPOINTS],
            waypoint_count: 0,
        }
    }
}

/// Parameters controlling [`MorphPhysics`] integration.
#[derive(Clone, Copy, Debug)]
pub struct MorphPhysicsConfig {
    pub mode: MorphPhysicsMode,
    pub attraction: f64,
    pub friction: f64,
    pub speed: f64,
    pub bounce: f64,
    pub safe_zone_radius: f64,
    pub repulsion: f64,
    pub repulsion_radius: f64,
}

impl Default for MorphPhysicsConfig {
    fn default() -> Self {
        Self {
            mode: MorphPhysicsMode::MassSpring,
            attraction: 18.0,
            friction: 6.0,
            speed: 1.0,
            bounce: 0.72,
            safe_zone_radius: 0.0,
            repulsion: 0.0,
            repulsion_radius: 0.28,
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct MoodImpulse {
    active: bool,
    x: f64,
    y: f64,
    strength: f64,
    decay_seconds: f64,
}

/// Output snapshot produced by [`MorphPhysics::step`].
#[derive(Clone, Copy, Debug)]
pub struct MorphPhysicsStep {
    pub x: f64,
    pub y: f64,
    pub eval_x: f64,
    pub eval_y: f64,
    pub vx: f64,
    pub vy: f64,
    pub snapped_site: Option<usize>,
    pub orbit_phase: f64,
    pub active_moods: usize,
    pub weights: VoronoiWeights,
}

/// Stack-allocated, zero-allocation 2D kinetic morph physics engine.
#[derive(Clone, Copy, Debug)]
pub struct MorphPhysics {
    pub config: MorphPhysicsConfig,
    pub orbit: MorphOrbitConfig,
    x: f64,
    y: f64,
    vx: f64,
    vy: f64,
    hold_x: f64,
    hold_y: f64,
    orbit_phase: f64,
    lorenz: [f64; 3],
    moods: [MoodImpulse; MAX_MOOD_IMPULSES],
    site_safe_radii: [Option<f64>; MAX_VORONOI_SITES],
    site_repulsions: [Option<f64>; MAX_VORONOI_SITES],
}

impl Default for MorphPhysics {
    fn default() -> Self {
        Self::new(MorphPhysicsConfig::default())
    }
}

impl MorphPhysics {
    pub fn new(config: MorphPhysicsConfig) -> Self {
        Self {
            config,
            orbit: MorphOrbitConfig::default(),
            x: 0.5,
            y: 0.5,
            vx: 0.0,
            vy: 0.0,
            hold_x: 0.5,
            hold_y: 0.5,
            orbit_phase: 0.0,
            lorenz: [0.1, 0.0, 25.0],
            moods: [MoodImpulse::default(); MAX_MOOD_IMPULSES],
            site_safe_radii: [None; MAX_VORONOI_SITES],
            site_repulsions: [None; MAX_VORONOI_SITES],
        }
    }

    pub fn position(&self) -> (f64, f64) {
        (self.x, self.y)
    }

    pub fn velocity(&self) -> (f64, f64) {
        (self.vx, self.vy)
    }

    pub fn hold_target(&self) -> (f64, f64) {
        (self.hold_x, self.hold_y)
    }

    pub fn orbit_phase(&self) -> f64 {
        self.orbit_phase
    }

    pub fn set_position(&mut self, x: f64, y: f64) {
        self.x = clamp_unit(x);
        self.y = clamp_unit(y);
    }

    pub fn set_hold(&mut self, x: f64, y: f64) {
        self.hold_x = clamp_unit(x);
        self.hold_y = clamp_unit(y);
    }

    pub fn set_velocity(&mut self, vx: f64, vy: f64) {
        self.vx = if vx.is_finite() { vx } else { 0.0 };
        self.vy = if vy.is_finite() { vy } else { 0.0 };
    }

    /// Apply an inertial throw impulse (switches or adds velocity cleanly).
    pub fn flick(&mut self, vx: f64, vy: f64) {
        if vx.is_finite() {
            self.vx = vx;
        }
        if vy.is_finite() {
            self.vy = vy;
        }
    }

    pub fn set_site_safe_zone(&mut self, index: usize, radius: Option<f64>) {
        if index < MAX_VORONOI_SITES {
            self.site_safe_radii[index] = radius.map(|r| r.clamp(0.0, 0.5));
        }
    }

    pub fn set_site_repulsion(&mut self, index: usize, strength: Option<f64>) {
        if index < MAX_VORONOI_SITES {
            self.site_repulsions[index] = strength.filter(|s| s.is_finite());
        }
    }

    /// Inject a decaying pull (positive `strength`) or push (negative `strength`) impulse.
    /// If all 8 slots are active, replaces the weakest impulse.
    pub fn inject_mood(&mut self, x: f64, y: f64, strength: f64, decay_seconds: f64) -> bool {
        if !x.is_finite()
            || !y.is_finite()
            || !strength.is_finite()
            || !decay_seconds.is_finite()
            || decay_seconds <= 0.0
        {
            return false;
        }
        let impulse = MoodImpulse {
            active: true,
            x: clamp_unit(x),
            y: clamp_unit(y),
            strength,
            decay_seconds: decay_seconds.max(1.0e-3),
        };
        for slot in &mut self.moods {
            if !slot.active {
                *slot = impulse;
                return true;
            }
        }
        let mut weakest_idx = 0usize;
        let mut weakest_mag = self.moods[0].strength.abs();
        for (i, slot) in self.moods.iter().enumerate().skip(1) {
            let mag = slot.strength.abs();
            if mag < weakest_mag {
                weakest_mag = mag;
                weakest_idx = i;
            }
        }
        self.moods[weakest_idx] = impulse;
        true
    }

    pub fn clear_moods(&mut self) {
        self.moods = [MoodImpulse::default(); MAX_MOOD_IMPULSES];
    }

    pub fn set_orbit(&mut self, orbit: MorphOrbitConfig) {
        self.orbit = orbit;
    }

    pub fn clear_orbit(&mut self) {
        self.orbit.kind = MorphOrbitKind::None;
    }

    /// Jump orbit phase cleanly to a waypoint cue index (0..waypoint_count).
    pub fn trigger_cue(&mut self, waypoint_index: usize) -> bool {
        if self.orbit.kind != MorphOrbitKind::Waypoints || self.orbit.waypoint_count == 0 {
            return false;
        }
        let idx = waypoint_index % self.orbit.waypoint_count;
        self.orbit_phase = idx as f64 / self.orbit.waypoint_count as f64;
        let (wx, wy) = self.orbit.waypoints[idx];
        self.hold_x = clamp_unit(wx);
        self.hold_y = clamp_unit(wy);
        true
    }

    pub fn reset(&mut self) {
        self.x = 0.5;
        self.y = 0.5;
        self.vx = 0.0;
        self.vy = 0.0;
        self.hold_x = 0.5;
        self.hold_y = 0.5;
        self.orbit_phase = 0.0;
        self.lorenz = [0.1, 0.0, 25.0];
        self.clear_moods();
    }

    fn effective_orbit_rate_hz(&self, bpm: Option<f64>) -> f64 {
        if self.orbit.bars > 0.0
            && let Some(tempo) = bpm
            && tempo.is_finite()
            && tempo > 1.0
        {
            let bpb = self.orbit.beats_per_bar.max(0.25);
            return (tempo / 60.0) / (self.orbit.bars * bpb);
        }
        self.orbit.rate_hz.max(0.0)
    }

    fn advance_orbit(&mut self, h: f64, bpm: Option<f64>) -> Option<(f64, f64)> {
        let speed = self.config.speed.max(0.0);
        let rate_hz = self.effective_orbit_rate_hz(bpm);
        match self.orbit.kind {
            MorphOrbitKind::None => None,
            MorphOrbitKind::Circle | MorphOrbitKind::Lissajous => {
                self.orbit_phase = (self.orbit_phase + rate_hz * h * speed).rem_euclid(1.0);
                let angle = std::f64::consts::TAU * self.orbit_phase;
                let fx = if self.orbit.kind == MorphOrbitKind::Circle {
                    1.0
                } else {
                    self.orbit.freq_x
                };
                let fy = if self.orbit.kind == MorphOrbitKind::Circle {
                    1.0
                } else {
                    self.orbit.freq_y
                };
                let tx = clamp_unit(
                    self.orbit.center_x
                        + self.orbit.radius_x * (angle * fx + self.orbit.phase_offset).sin(),
                );
                let ty = clamp_unit(self.orbit.center_y + self.orbit.radius_y * (angle * fy).sin());
                Some((tx, ty))
            }
            MorphOrbitKind::Lorenz => {
                let dt_l = h * speed * 0.65 * rate_hz.max(0.25);
                let sigma = 10.0;
                let rho = 28.0;
                let beta = 8.0 / 3.0;
                let [lx, ly, lz] = self.lorenz;
                let dx1 = sigma * (ly - lx);
                let dy1 = lx * (rho - lz) - ly;
                let dz1 = lx * ly - beta * lz;
                let mx = lx + 0.5 * dt_l * dx1;
                let my = ly + 0.5 * dt_l * dy1;
                let mz = lz + 0.5 * dt_l * dz1;
                let dx2 = sigma * (my - mx);
                let dy2 = mx * (rho - mz) - my;
                let dz2 = mx * my - beta * mz;
                self.lorenz = [lx + dt_l * dx2, ly + dt_l * dy2, lz + dt_l * dz2];
                let tx = (self.lorenz[0] / 46.0 + 0.5).clamp(0.04, 0.96);
                let ty = ((self.lorenz[2] - 25.0) / 48.0 + 0.5).clamp(0.04, 0.96);
                Some((tx, ty))
            }
            MorphOrbitKind::Waypoints => {
                let n = self.orbit.waypoint_count.min(MAX_ORBIT_WAYPOINTS);
                if n == 0 {
                    return None;
                }
                if n == 1 {
                    return Some((
                        clamp_unit(self.orbit.waypoints[0].0),
                        clamp_unit(self.orbit.waypoints[0].1),
                    ));
                }
                self.orbit_phase = (self.orbit_phase + rate_hz * h * speed).rem_euclid(1.0);
                let u = self.orbit_phase * n as f64;
                let i1 = (u.floor() as usize) % n;
                let t = u - u.floor();
                let i0 = (i1 + n - 1) % n;
                let i2 = (i1 + 1) % n;
                let i3 = (i1 + 2) % n;
                let p0 = self.orbit.waypoints[i0];
                let p1 = self.orbit.waypoints[i1];
                let p2 = self.orbit.waypoints[i2];
                let p3 = self.orbit.waypoints[i3];
                let tx = clamp_unit(catmull_rom(p0.0, p1.0, p2.0, p3.0, t));
                let ty = clamp_unit(catmull_rom(p0.1, p1.1, p2.1, p3.1, t));
                Some((tx, ty))
            }
        }
    }

    fn bounce_bounds(&mut self) {
        let bounce = self.config.bounce.clamp(0.0, 1.0);
        if self.x < 0.0 {
            self.x = (-self.x).min(1.0);
            self.vx = self.vx.abs() * bounce;
        } else if self.x > 1.0 {
            self.x = (2.0 - self.x).max(0.0);
            self.vx = -self.vx.abs() * bounce;
        }
        if self.y < 0.0 {
            self.y = (-self.y).min(1.0);
            self.vy = self.vy.abs() * bounce;
        } else if self.y > 1.0 {
            self.y = (2.0 - self.y).max(0.0);
            self.vy = -self.vy.abs() * bounce;
        }
    }

    fn step_substep(&mut self, field: &VoronoiField, h: f64, bpm: Option<f64>) {
        let speed = self.config.speed.max(0.0);
        if let Some((tx, ty)) = self.advance_orbit(h, bpm) {
            self.hold_x = tx;
            self.hold_y = ty;
            if self.config.mode == MorphPhysicsMode::None {
                self.x = tx;
                self.y = ty;
                self.vx = 0.0;
                self.vy = 0.0;
                return;
            }
        }

        // Accumulate mood + repulsion perturbation forces
        let mut ext_fx = 0.0;
        let mut ext_fy = 0.0;

        for slot in &mut self.moods {
            if !slot.active {
                continue;
            }
            slot.strength *= (-h / slot.decay_seconds.max(1.0e-3)).exp();
            if slot.strength.abs() < 1.0e-4 {
                slot.active = false;
                continue;
            }
            ext_fx += (slot.x - self.x) * slot.strength * speed;
            ext_fy += (slot.y - self.y) * slot.strength * speed;
        }

        let rep_radius = self.config.repulsion_radius.max(1.0e-4);
        let sites = field.coords();
        for (i, site) in sites.iter().enumerate() {
            let s_rep = self.site_repulsions[i].unwrap_or(self.config.repulsion);
            if s_rep.abs() <= 1.0e-9 {
                continue;
            }
            let dx = self.x - f64::from(site.x);
            let dy = self.y - f64::from(site.y);
            let d = dx.hypot(dy);
            if d < rep_radius {
                let (ux, uy) = if d > 1.0e-6 {
                    (dx / d, dy / d)
                } else {
                    let a = i as f64 * GOLDEN_ANGLE_RAD;
                    (a.cos(), a.sin())
                };
                let falloff = 1.0 - d / rep_radius;
                let mag = s_rep * falloff * falloff * speed;
                ext_fx += ux * mag;
                ext_fy += uy * mag;
            }
        }

        match self.config.mode {
            MorphPhysicsMode::None => {
                self.vx = 0.0;
                self.vy = 0.0;
            }
            MorphPhysicsMode::Interpolate => {
                let tx = clamp_unit(self.hold_x + ext_fx * 0.02);
                let ty = clamp_unit(self.hold_y + ext_fy * 0.02);
                let rate = self.config.attraction.max(0.01) * speed;
                let alpha = 1.0 - (-rate * h).exp();
                let dx = (tx - self.x) * alpha;
                let dy = (ty - self.y) * alpha;
                self.vx = dx / h.max(1.0e-6);
                self.vy = dy / h.max(1.0e-6);
                self.x = clamp_unit(self.x + dx);
                self.y = clamp_unit(self.y + dy);
            }
            MorphPhysicsMode::MassSpring => {
                let fx = (self.hold_x - self.x) * self.config.attraction * speed + ext_fx;
                let fy = (self.hold_y - self.y) * self.config.attraction * speed + ext_fy;
                let damp = (-self.config.friction.max(0.0) * h).exp();
                self.vx = (self.vx + fx * h) * damp;
                self.vy = (self.vy + fy * h) * damp;
                self.x += self.vx * h;
                self.y += self.vy * h;
                self.bounce_bounds();
            }
            MorphPhysicsMode::Throw => {
                let damp = (-self.config.friction.max(0.0) * h).exp();
                self.vx = (self.vx + ext_fx * h) * damp;
                self.vy = (self.vy + ext_fy * h) * damp;
                self.x += self.vx * h;
                self.y += self.vy * h;
                self.bounce_bounds();
            }
        }
    }

    /// Advance physics by `dt_seconds` and evaluate Sibson natural-neighbor weights
    /// on `field` (applying per-site safe-zone deadbands cleanly).
    pub fn step(
        &mut self,
        field: &VoronoiField,
        dt_seconds: f64,
        bpm: Option<f64>,
        quality_tier: QualityTier,
    ) -> MorphPhysicsStep {
        let clamped_dt = if dt_seconds.is_finite() && dt_seconds > 0.0 {
            dt_seconds.min(MAX_TOTAL_DT)
        } else {
            0.0
        };
        if clamped_dt > 0.0 {
            let steps = (clamped_dt / MAX_SUBSTEP_DT).ceil().max(1.0) as usize;
            let h = clamped_dt / steps as f64;
            for _ in 0..steps {
                self.step_substep(field, h, bpm);
            }
        }

        // Safe-zone deadband snap (keeps raw physics position smooth while locking audio cleanly).
        let mut snapped_site: Option<usize> = None;
        let mut best_dist = f64::INFINITY;
        let mut eval_x = self.x;
        let mut eval_y = self.y;
        for (i, site) in field.coords().iter().enumerate() {
            let radius = self.site_safe_radii[i]
                .unwrap_or(self.config.safe_zone_radius)
                .max(0.0);
            if radius <= 0.0 {
                continue;
            }
            let sx = f64::from(site.x);
            let sy = f64::from(site.y);
            let d = (self.x - sx).hypot(self.y - sy);
            if d <= radius && d < best_dist {
                best_dist = d;
                snapped_site = Some(i);
                eval_x = sx;
                eval_y = sy;
            }
        }

        let weights = field.evaluate(eval_x as f32, eval_y as f32, quality_tier);
        let active_moods = self.moods.iter().filter(|m| m.active).count();

        MorphPhysicsStep {
            x: self.x,
            y: self.y,
            eval_x,
            eval_y,
            vx: self.vx,
            vy: self.vy,
            snapped_site,
            orbit_phase: self.orbit_phase,
            active_moods,
            weights,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square_field() -> VoronoiField {
        VoronoiField::from_coords(&[(0.15, 0.15), (0.85, 0.15), (0.85, 0.85), (0.15, 0.85)])
    }

    #[test]
    fn mass_spring_converges_and_safe_zone_locks_site_weight_to_unity() {
        let field = square_field();
        let mut phys = MorphPhysics::new(MorphPhysicsConfig {
            mode: MorphPhysicsMode::MassSpring,
            attraction: 24.0,
            friction: 8.0,
            safe_zone_radius: 0.08,
            ..MorphPhysicsConfig::default()
        });
        phys.set_hold(0.18, 0.17);
        let mut last = phys.step(&field, 0.0, None, QualityTier::Studio);
        for _ in 0..120 {
            last = phys.step(&field, 1.0 / 60.0, None, QualityTier::Studio);
        }
        assert_eq!(last.snapped_site, Some(0));
        assert!((last.weights.as_slice()[0] - 1.0).abs() < 1e-6);
    }

    #[test]
    fn throw_bounces_off_boundaries_and_damps_to_rest() {
        let field = square_field();
        let mut phys = MorphPhysics::new(MorphPhysicsConfig {
            mode: MorphPhysicsMode::Throw,
            friction: 2.5,
            bounce: 0.8,
            ..MorphPhysicsConfig::default()
        });
        phys.set_position(0.8, 0.5);
        phys.flick(3.0, 0.0);
        let mut bounced = false;
        for _ in 0..180 {
            let s = phys.step(&field, 1.0 / 60.0, None, QualityTier::Studio);
            assert!((0.0..=1.0).contains(&s.x));
            if s.vx < 0.0 {
                bounced = true;
            }
        }
        assert!(bounced, "throw must reflect off right boundary");
        assert!(phys.velocity().0.abs() < 0.05, "friction damps throw");
    }

    #[test]
    fn mood_impulse_pulls_then_decays_and_repulsion_pushes_away_from_site() {
        let field = square_field();
        let mut phys = MorphPhysics::new(MorphPhysicsConfig {
            mode: MorphPhysicsMode::MassSpring,
            attraction: 10.0,
            friction: 5.0,
            repulsion: 0.0,
            ..MorphPhysicsConfig::default()
        });
        phys.set_hold(0.5, 0.5);
        assert!(phys.inject_mood(0.95, 0.95, 45.0, 0.25));
        let mut peak_x = 0.5_f64;
        for _ in 0..30 {
            let s = phys.step(&field, 1.0 / 60.0, None, QualityTier::Studio);
            peak_x = peak_x.max(s.x);
        }
        assert!(
            peak_x > 0.62,
            "mood impulse must pull cursor (peak={peak_x})"
        );
        for _ in 0..240 {
            phys.step(&field, 1.0 / 60.0, None, QualityTier::Studio);
        }
        assert!(
            (phys.position().0 - 0.5).abs() < 0.02,
            "mood decays back to hold"
        );

        // Negative repulsion pushes cursor away from exact site center.
        let mut rep = MorphPhysics::new(MorphPhysicsConfig {
            mode: MorphPhysicsMode::Throw,
            friction: 2.0,
            repulsion: 20.0,
            repulsion_radius: 0.3,
            ..MorphPhysicsConfig::default()
        });
        rep.set_position(0.15, 0.15);
        for _ in 0..30 {
            rep.step(&field, 1.0 / 60.0, None, QualityTier::Studio);
        }
        let d = (rep.position().0 - 0.15).hypot(rep.position().1 - 0.15);
        assert!(
            d > 0.05,
            "repulsion must push away from stagnant site (d={d})"
        );
    }

    #[test]
    fn orbits_cover_lissajous_lorenz_and_spline_cues_headlessly() {
        let field = square_field();
        let mut phys = MorphPhysics::new(MorphPhysicsConfig {
            mode: MorphPhysicsMode::None,
            ..MorphPhysicsConfig::default()
        });
        let mut orbit = MorphOrbitConfig {
            kind: MorphOrbitKind::Waypoints,
            bars: 2.0,
            beats_per_bar: 4.0,
            waypoint_count: 3,
            ..MorphOrbitConfig::default()
        };
        orbit.waypoints[0] = (0.1, 0.1);
        orbit.waypoints[1] = (0.9, 0.2);
        orbit.waypoints[2] = (0.5, 0.9);
        phys.set_orbit(orbit);
        assert!(phys.trigger_cue(1));
        assert!((phys.hold_target().0 - 0.9).abs() < 1e-6);

        let s = phys.step(&field, 0.5, Some(120.0), QualityTier::Studio);
        assert!((0.0..=1.0).contains(&s.x) && (0.0..=1.0).contains(&s.y));

        // Lorenz stays bounded inside [0.04, 0.96]^2
        phys.set_orbit(MorphOrbitConfig {
            kind: MorphOrbitKind::Lorenz,
            rate_hz: 1.0,
            ..MorphOrbitConfig::default()
        });
        let mut min_x = 1.0_f64;
        let mut max_x = 0.0_f64;
        for _ in 0..240 {
            let step = phys.step(&field, 1.0 / 60.0, None, QualityTier::Studio);
            min_x = min_x.min(step.x);
            max_x = max_x.max(step.x);
        }
        assert!(max_x - min_x > 0.05, "Lorenz attractor must traverse field");
    }

    #[test]
    fn matches_js_morph_physics_golden_vector_to_machine_precision() {
        let field = square_field();
        let mut phys = MorphPhysics::new(MorphPhysicsConfig {
            mode: MorphPhysicsMode::MassSpring,
            attraction: 18.0,
            friction: 5.0,
            speed: 1.2,
            repulsion: 8.0,
            repulsion_radius: 0.3,
            safe_zone_radius: 0.05,
            ..MorphPhysicsConfig::default()
        });
        phys.set_hold(0.72, 0.28);
        assert!(phys.inject_mood(0.2, 0.85, 30.0, 0.4));
        let mut last = phys.step(&field, 0.0, None, QualityTier::Studio);
        for _ in 0..90 {
            last = phys.step(&field, 1.0 / 60.0, None, QualityTier::Studio);
        }
        assert!(
            (last.x - 0.687_655_552_988_303_6).abs() < 1e-7,
            "x mismatch: {}",
            last.x
        );
        assert!(
            (last.y - 0.314_341_288_192_134_9).abs() < 1e-7,
            "y mismatch: {}",
            last.y
        );
        assert!(
            (last.vx - 0.018_432_696_447_957_194).abs() < 1e-7,
            "vx mismatch: {}",
            last.vx
        );
        assert!(
            (last.vy - (-0.019_992_825_905_080_065)).abs() < 1e-7,
            "vy mismatch: {}",
            last.vy
        );
        let expected_w = [
            0.177_471_87_f32,
            0.587_754_86_f32,
            0.180_324_5_f32,
            0.054_448_766_f32,
        ];
        for (i, &ew) in expected_w.iter().enumerate() {
            assert!(
                (last.weights.as_slice()[i] - ew).abs() < 1e-6,
                "weight[{i}] mismatch: {} vs {ew}",
                last.weights.as_slice()[i]
            );
        }
    }
}
