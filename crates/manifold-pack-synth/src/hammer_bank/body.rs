//! Reduced modal string and unilateral hammer contact.
//!
//! Store (omega * displacement, velocity). A free step is a rotation. Prewarp
//! the midpoint frequency so the free mode rings at its intended pitch. During
//! contact, solve the discrete gradient of the compressive cubic potential.

use std::f64::consts::PI;

const MODES: usize = 6;
const STRING_MASS: f64 = 0.005;
const HAMMER_MASS: f64 = 0.008;

#[derive(Clone, Copy, Default)]
struct Mode {
    x: f64,
    v: f64,
    cos: f64,
    sin: f64,
    inv_omega: f64,
    bridge: f64,
    loss: f64,
}

#[derive(Clone, Copy)]
struct Hammer {
    y: f64,
    u: f64,
    stiffness: f64,
    contact: [f64; MODES],
    compliance: f64,
    remaining: usize,
}

#[derive(Clone, Copy)]
pub(super) struct Body {
    modes: [Mode; MODES],
    hammer: Option<Hammer>,
    pub(super) awake: bool,
    pub(super) pan: [f64; 2],
    pub(super) bridge_speed: f64,
}

impl Body {
    pub(super) fn new(note: usize, dt: f64) -> Self {
        let hz = 440.0 * 2.0_f64.powf((note as f64 - 69.0) / 12.0);
        let mut modes = [Mode::default(); MODES];
        let mut norm = 0.0;
        for (i, mode) in modes.iter_mut().enumerate() {
            let k = (i + 1) as f64;
            let f = hz * k * (1.0 + 0.00024 * (k * k - 1.0)).sqrt();
            if f * dt >= 0.45 {
                break;
            }
            let w = PI * f * dt;
            (mode.sin, mode.cos) = (2.0 * w).sin_cos();
            mode.inv_omega = 0.5 * dt / w.tan();
            mode.loss = (-dt * i as f64 * 0.65).exp();
            mode.bridge = 1.0 / k.sqrt();
            norm += mode.bridge * mode.bridge;
        }
        if norm > 0.0 {
            for mode in &mut modes {
                mode.bridge /= norm.sqrt();
            }
        }
        let angle = PI * (0.25 + 0.12 * (note as f64 - 64.5) / 43.5);
        Self {
            modes,
            hammer: None,
            awake: false,
            pan: [angle.cos(), angle.sin()],
            bridge_speed: 0.0,
        }
    }

    pub(super) fn available(&self) -> bool {
        self.modes[0].inv_omega > 0.0
    }

    pub(super) fn clear(&mut self) {
        self.hammer = None;
        self.awake = false;
        self.bridge_speed = 0.0;
        for m in &mut self.modes {
            m.x = 0.0;
            m.v = 0.0;
        }
    }

    pub(super) fn strike(
        &mut self,
        dt: f64,
        velocity: f64,
        position: f64,
        hardness: f64,
        soft: f64,
    ) {
        // A very slow depression lifts the damper without launching the hammer.
        if velocity <= 0.01 || self.modes[0].inv_omega == 0.0 {
            return;
        }
        let mut h = Hammer {
            y: 0.0,
            u: (0.12 + 3.9 * velocity) * (1.0 - 0.32 * soft),
            stiffness: (2.5e7 + 5.0e8 * hardness * hardness) * (1.0 - 0.76 * soft),
            contact: [0.0; MODES],
            compliance: 0.5 * dt * dt / HAMMER_MASS,
            remaining: (0.015 / dt).ceil() as usize,
        };
        for (i, m) in self.modes.iter().enumerate() {
            if m.inv_omega == 0.0 {
                break;
            }
            let b = (PI * (i + 1) as f64 * position).sin();
            h.contact[i] = b;
            // A re-strike starts at the current contact surface, retaining the
            // displacement and velocity of every mode from the previous strike.
            h.y += b * m.x * m.inv_omega;
            h.compliance += 0.5 * dt / STRING_MASS * b * b * m.sin * m.inv_omega;
        }
        self.hammer = Some(h);
        self.awake = true;
    }

    fn contact_step(&mut self, dt: f64) {
        let Some(h) = &mut self.hammer else { return };
        let mut before = h.y;
        let mut free = h.y + h.u * dt;
        for (m, b) in self.modes.iter_mut().zip(h.contact) {
            before -= b * m.x * m.inv_omega;
            (m.x, m.v) = (m.cos * m.x + m.sin * m.v, m.cos * m.v - m.sin * m.x);
            free -= b * m.x * m.inv_omega;
        }
        let force = contact_force(before, free, h.compliance, h.stiffness);
        let impulse = 0.5 * dt * force / STRING_MASS;
        for (m, b) in self.modes.iter_mut().zip(h.contact) {
            m.x += b * m.sin * impulse;
            m.v += b * (1.0 + m.cos) * impulse;
        }
        let velocity = h.u - dt * force / HAMMER_MASS;
        h.y += 0.5 * dt * (velocity + h.u);
        h.u = velocity;
        h.remaining -= 1;
        if h.remaining == 0 || (force == 0.0 && velocity < 0.0) {
            self.hammer = None;
        }
    }

    pub(super) fn advance(&mut self, dt: f64, damping: f64) {
        if self.hammer.is_some() {
            self.contact_step(dt);
        } else {
            for m in &mut self.modes {
                (m.x, m.v) = (m.cos * m.x + m.sin * m.v, m.cos * m.v - m.sin * m.x);
            }
        }
        let mut speed = 0.0;
        let mut energy = 0.0;
        for m in &mut self.modes {
            let attenuation = damping * m.loss;
            m.v *= attenuation;
            m.x *= attenuation;
            speed += m.bridge * m.v;
            energy += m.v * m.v + m.x * m.x;
        }
        self.bridge_speed = speed;
        if energy < 1e-18 && self.hammer.is_none() {
            self.clear();
        }
    }

    pub(super) fn scatter(&mut self, delta: f64) {
        if delta.abs() < 1e-15 {
            return;
        }
        self.awake = true;
        self.bridge_speed += delta;
        for m in &mut self.modes {
            m.v += m.bridge * delta;
        }
    }

    #[cfg(test)]
    pub(super) fn energy(&self) -> f64 {
        self.modes.iter().map(|m| m.v * m.v + m.x * m.x).sum()
    }
}

// For compression x, V(x) = stiffness * max(0,x)^3 / 3. Solve
// F = (V(after) - V(before)) / (after - before), after = free - compliance*F.
// Use the polynomial form on the compressed side, including equal endpoints.
fn contact_force(before: f64, free: f64, compliance: f64, stiffness: f64) -> f64 {
    let peak = before.max(free);
    if peak <= 0.0 {
        return 0.0;
    }
    let mut lo = 0.0;
    let mut hi = stiffness * peak * peak;
    for _ in 0..24 {
        let mid = (lo + hi) * 0.5;
        let after = free - compliance * mid;
        let gradient = if before >= 0.0 && after >= 0.0 {
            before * before + before * after + after * after
        } else if before <= 0.0 && after <= 0.0 {
            0.0
        } else {
            (after.max(0.0).powi(3) - before.max(0.0).powi(3)) / (after - before)
        };
        if mid > (stiffness / 3.0) * gradient {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    (lo + hi) * 0.5
}
