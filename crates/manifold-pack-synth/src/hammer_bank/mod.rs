//! Shared 88-key modal hammer instrument. MIDI occurrences own keys, not voices.
//! The key action, finite hammer contact and vibrating body have independent
//! lifetimes. Each pitch retains its original body until it falls silent.

mod body;
#[cfg(test)]
mod tests;

use body::Body;
use manifold_node::{EventKind, dsp_math::fast_tanh};

const LOW: u8 = 21;
const KEYS: usize = 88;
const OWNERS: usize = 256;
pub(crate) const PARAMETERS: [(&str, f32, f32, f32); 8] = [
    ("ringSec", 0.3, 12.0, 3.4),
    ("damperSec", 0.015, 1.0, 0.14),
    ("coupling", 0.0, 1.0, 0.28),
    ("hardness", 0.0, 1.0, 0.54),
    ("strikePosition", 0.04, 0.45, 0.18),
    ("pedal", 0.0, 1.0, 0.0),
    ("soft", 0.0, 1.0, 0.0),
    ("level", 0.0, 1.0, 0.65),
];

#[derive(Clone, Copy, PartialEq)]
struct Owner {
    key: usize,
    channel: u8,
    id: Option<i32>,
}

#[derive(Clone)]
struct Action {
    held: [u16; KEYS],
    owners: [Option<Owner>; OWNERS],
    sustain: [u8; 16],
    soft: [u8; 16],
    sostenuto: u16,
    captured: [u16; KEYS],
}

impl Action {
    fn new() -> Self {
        Self {
            held: [0; KEYS],
            owners: [None; OWNERS],
            sustain: [0; 16],
            soft: [0; 16],
            sostenuto: 0,
            captured: [0; KEYS],
        }
    }

    fn release(&mut self, channel: Option<u8>) {
        for slot in &mut self.owners {
            if let Some(owner) = slot
                && channel.is_none_or(|ch| ch == owner.channel)
            {
                self.held[owner.key] -= 1;
                *slot = None;
            }
        }
    }

    fn sostenuto(&mut self, channel: u8, high: bool) {
        let bit = 1 << channel;
        if high && self.sostenuto & bit == 0 {
            for (i, capture) in self.captured.iter_mut().enumerate() {
                if self.held[i] > 0 {
                    *capture |= bit;
                }
            }
            self.sostenuto |= bit;
        } else if !high {
            self.sostenuto &= !bit;
            for capture in &mut self.captured {
                *capture &= !bit;
            }
        }
    }
}

pub struct HammerBank {
    dt: f64,
    params: [f32; PARAMETERS.len()],
    bodies: Vec<Body>,
    action: Action,
    prev_cv_trig: f32,
    cv_held_note: Option<u8>,
}

impl HammerBank {
    pub fn new(sample_rate: f32) -> Self {
        let dt = 1.0 / f64::from(sample_rate.max(8000.0));
        Self {
            dt,
            params: PARAMETERS.map(|p| p.3),
            bodies: (0..KEYS)
                .map(|i| Body::new(usize::from(LOW) + i, dt))
                .collect(),
            action: Action::new(),
            prev_cv_trig: 0.0,
            cv_held_note: None,
        }
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        let Some(&(_, min, max, _)) = PARAMETERS.get(id as usize) else {
            return false;
        };
        if !value.is_finite() {
            return false;
        }
        self.params[id as usize] = value.clamp(min, max);
        true
    }

    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        self.params.get(id as usize).copied()
    }

    pub fn reset(&mut self) {
        self.action = Action::new();
        for body in &mut self.bodies {
            body.clear();
        }
        self.prev_cv_trig = 0.0;
        self.cv_held_note = None;
    }

    pub fn transfer_state_from(&mut self, previous: &Self) -> bool {
        if self.dt != previous.dt {
            return false;
        }
        self.action.clone_from(&previous.action);
        self.bodies.copy_from_slice(&previous.bodies);
        true
    }

    fn key(&mut self, channel: u8, note: u8, id: Option<i32>, velocity: Option<f32>) {
        let Some(index) = note.checked_sub(LOW) else {
            return;
        };
        let key = usize::from(index);
        if key >= KEYS || channel >= 16 {
            return;
        }
        let owner = Owner { key, channel, id };
        let Some(velocity) = velocity else {
            if let Some(slot) = self.action.owners.iter_mut().find(|s| **s == Some(owner)) {
                *slot = None;
                self.action.held[key] -= 1;
            }
            return;
        };
        if !velocity.is_finite() || velocity < 0.0 {
            return;
        }
        if id.is_some() && self.action.owners.contains(&Some(owner)) {
            return;
        }
        // Keep previously accepted occurrences releasable on overload.
        let Some(slot) = self.action.owners.iter_mut().find(|s| s.is_none()) else {
            return;
        };
        *slot = Some(owner);
        self.action.held[key] += 1;
        let soft = self.params[6].max(f32::from(self.action.soft[usize::from(channel)]) / 127.0);
        self.bodies[key].strike(
            self.dt,
            f64::from(velocity.min(1.0)),
            f64::from(self.params[4]),
            f64::from(self.params[3]),
            f64::from(soft),
        );
    }

    pub fn send_event(&mut self, event: EventKind) {
        match event {
            EventKind::NoteOn {
                channel,
                note,
                velocity,
            } => self.key(
                channel,
                note,
                None,
                (velocity > 0).then_some(f32::from(velocity) / 127.0),
            ),
            EventKind::NoteOff { channel, note } => self.key(channel, note, None, None),
            EventKind::NoteOnId {
                channel,
                note,
                note_id,
                velocity,
            } => self.key(channel, note, Some(note_id), Some(velocity)),
            EventKind::NoteOffId {
                channel,
                note,
                note_id,
            } => self.key(channel, note, Some(note_id), None),
            EventKind::AllNotesOff => self.action.release(None),
            EventKind::Panic => self.reset(),
            EventKind::ControlChange {
                channel,
                controller,
                value,
            } if channel < 16 => {
                let ch = usize::from(channel);
                match controller {
                    64 => self.action.sustain[ch] = value.min(127),
                    66 => self.action.sostenuto(channel, value >= 64),
                    67 => self.action.soft[ch] = value.min(127),
                    120 => self.reset(),
                    121 => {
                        self.action.sustain[ch] = 0;
                        self.action.soft[ch] = 0;
                        self.action.sostenuto(channel, false);
                    }
                    123 => self.action.release(Some(channel)),
                    _ => {}
                }
            }
            _ => {}
        }
    }

    pub fn process_planar(&mut self, output: [&mut [f32]; 2]) {
        self.process_planar_ext(None, None, None, output);
    }

    pub fn process_planar_ext(
        &mut self,
        exciter: Option<[&[f32]; 2]>,
        trigger: Option<&[f32]>,
        pitch_note: Option<&[f32]>,
        output: [&mut [f32]; 2],
    ) {
        if exciter.is_none() && trigger.is_none() {
            let [left, right] = output;
            if !self.bodies.iter().any(|b| b.awake) {
                left.fill(0.0);
                right.fill(0.0);
                return;
            }
            self.render_span(None, left, right);
            return;
        }
        let [left, right] = output;
        let frames = left.len().min(right.len());
        if let Some(trig) = trigger {
            let mut seg_start = 0usize;
            for i in 0..frames {
                let t = trig
                    .get(i)
                    .copied()
                    .filter(|v| v.is_finite())
                    .unwrap_or(0.0);
                let rising = t > 0.5 && self.prev_cv_trig <= 0.5;
                let falling = t <= 0.5 && self.prev_cv_trig > 0.5;
                self.prev_cv_trig = t;
                if rising || falling {
                    if i > seg_start {
                        let sub_exc =
                            exciter.map(|[el, er]| [&el[seg_start..i], &er[seg_start..i]]);
                        self.render_span(
                            sub_exc,
                            &mut left[seg_start..i],
                            &mut right[seg_start..i],
                        );
                        seg_start = i;
                    }
                    if let Some(prev) = self.cv_held_note.take() {
                        self.key(0, prev, Some(-99), None);
                    }
                    if rising {
                        let note = pitch_note
                            .and_then(|p| p.get(i).copied())
                            .filter(|v| v.is_finite())
                            .map(|v| {
                                v.round()
                                    .clamp(f32::from(LOW), f32::from(LOW + KEYS as u8 - 1))
                                    as u8
                            })
                            .unwrap_or(60);
                        self.key(0, note, Some(-99), Some(0.85));
                        self.cv_held_note = Some(note);
                    }
                }
            }
            if seg_start < frames {
                let sub_exc =
                    exciter.map(|[el, er]| [&el[seg_start..frames], &er[seg_start..frames]]);
                self.render_span(
                    sub_exc,
                    &mut left[seg_start..frames],
                    &mut right[seg_start..frames],
                );
            }
        } else {
            self.render_span(exciter, &mut left[..frames], &mut right[..frames]);
        }
    }

    fn render_span(&mut self, exciter: Option<[&[f32]; 2]>, left: &mut [f32], right: &mut [f32]) {
        let has_exc = exciter.is_some_and(|[el, er]| {
            el.iter()
                .zip(er)
                .any(|(&a, &b)| a.abs() > 1e-6 || b.abs() > 1e-6)
        });
        if !has_exc && !self.bodies.iter().any(|b| b.awake) {
            left.fill(0.0);
            right.fill(0.0);
            return;
        }
        let [ring, damper, coupling, _, _, pedal, _, level] = self.params.map(f64::from);
        let lift = pedal.max(f64::from(*self.action.sustain.iter().max().unwrap_or(&0)) / 127.0);
        let rate = self.dt * 1000.0_f64.ln();
        let open_loss = (-rate / ring).exp();
        let felt_loss = open_loss * (-rate * (1.0 - lift).powi(2) / damper).exp();
        let coupling = 1.0 - (-coupling * 80.0 * self.dt).exp();
        let mut participating = [0_usize; KEYS];
        let mut weight = [0.0; KEYS];
        let mut losses = [0.0; KEYS];
        let mut count = 0;
        let mut total = 0.0;
        for (key, body) in self.bodies.iter().enumerate() {
            let open = self.action.held[key] > 0 || self.action.captured[key] != 0;
            let amount = if open { 1.0 } else { lift };
            if !body.available() || !(body.awake || (amount > 0.0 && (coupling > 0.0 || has_exc))) {
                continue;
            }
            participating[count] = key;
            count += 1;
            weight[key] = amount;
            total += amount;
            losses[key] = if open { open_loss } else { felt_loss };
        }
        let active = &participating[..count];
        for (idx, (l, r)) in left.iter_mut().zip(right).enumerate() {
            let ext_drive = exciter
                .map(|[el, er]| {
                    let a = el.get(idx).copied().unwrap_or(0.0);
                    let b = er.get(idx).copied().unwrap_or(0.0);
                    let m = 0.5 * (a + b);
                    if m.is_finite() {
                        f64::from(m.clamp(-2.0, 2.0)) * 0.04
                    } else {
                        0.0
                    }
                })
                .unwrap_or(0.0);
            let mut sum = 0.0;
            for &key in active {
                let body = &mut self.bodies[key];
                if body.awake {
                    body.advance(self.dt, losses[key]);
                }
                sum += body.bridge_speed * weight[key];
            }
            // Every open string moves a fraction of the way to the weighted
            // bridge velocity. The projection is unit norm and coupling <= 1,
            // so the scatter cannot add kinetic energy.
            let mean = if total > 0.0 { sum / total } else { 0.0 };
            let mut stereo = [0.0; 2];
            for &key in active {
                let body = &mut self.bodies[key];
                body.scatter(
                    coupling * weight[key] * (mean - body.bridge_speed) + ext_drive * weight[key],
                );
                stereo[0] += body.bridge_speed * body.pan[0];
                stereo[1] += body.bridge_speed * body.pan[1];
            }
            *l = fast_tanh((stereo[0] * level * 0.4) as f32);
            *r = fast_tanh((stereo[1] * level * 0.4) as f32);
        }
    }
}
