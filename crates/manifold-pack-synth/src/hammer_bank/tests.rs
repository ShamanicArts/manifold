use super::*;
use crate::pack::hammer_bank_factory;
use manifold_node::{CustomNodeConfig, CustomNodeFactory};

const RATE: f32 = 48_000.0;
const C: usize = (60 - LOW) as usize;

fn on(note: u8, velocity: u8) -> EventKind {
    EventKind::NoteOn {
        channel: 0,
        note,
        velocity,
    }
}

fn off(note: u8) -> EventKind {
    EventKind::NoteOff { channel: 0, note }
}

fn strike(note_id: i32, velocity: f32) -> EventKind {
    EventKind::NoteOnId {
        channel: 0,
        note: 60,
        note_id,
        velocity,
    }
}

fn release(channel: u8, note_id: i32) -> EventKind {
    EventKind::NoteOffId {
        channel,
        note: 60,
        note_id,
    }
}

fn cc(controller: u8, value: u8) -> EventKind {
    EventKind::ControlChange {
        channel: 0,
        controller,
        value,
    }
}

fn block(bank: &mut HammerBank, frames: usize) -> Vec<f32> {
    let mut l = vec![0.0; frames];
    let mut r = vec![0.0; frames];
    bank.process_planar([&mut l, &mut r]);
    assert!(l.iter().chain(&r).all(|x| x.abs() <= 1.000001));
    l
}

fn energy(bank: &HammerBank) -> f64 {
    bank.bodies.iter().map(Body::energy).sum()
}

#[test]
fn held_octave_collects_energy_with_silent_key_and_coupling_only() {
    fn observe(hold: bool, coupling: f32, note: u8) -> f64 {
        let mut b = HammerBank::new(RATE);
        b.set_parameter(2, coupling);
        if hold {
            b.send_event(on(note, 1));
        }
        assert_eq!(block(&mut b, 140), vec![0.0; 140]);
        b.send_event(on(48, 109));
        block(&mut b, 8640);
        b.send_event(off(48));
        block(&mut b, 7200);
        b.bodies[usize::from(note - LOW)].energy()
    }
    assert_eq!(observe(false, 0.4, 60), 0.0);
    assert_eq!(observe(true, 0.0, 60), 0.0);
    let octave = observe(true, 0.4, 60);
    assert!(octave > 0.001);
    assert!(octave > 10.0 * observe(true, 0.4, 61));
}

#[test]
fn lifting_pedal_between_overlapping_strikes_preserves_the_held_body() {
    let mut b = HammerBank::new(RATE);
    b.set_parameter(2, 0.0);
    b.send_event(cc(64, 127));
    b.send_event(strike(i32::MIN, 0.9));
    block(&mut b, 4200);
    let prior = energy(&b);
    assert!(prior > 0.1);
    b.send_event(strike(i32::MAX, 0.82));
    assert_eq!(energy(&b), prior);
    b.send_event(strike(i32::MAX, 0.1)); // duplicate
    b.send_event(release(0, i32::MIN));
    b.send_event(release(0, i32::MIN)); // stale
    b.send_event(release(3, i32::MAX)); // other channel
    b.send_event(off(60)); // untagged
    b.send_event(cc(64, 0));
    assert_eq!(b.action.held[C], 1);
    block(&mut b, 9600);
    assert!(energy(&b) > 0.01);
    b.send_event(release(0, i32::MAX));
    block(&mut b, 9600);
    assert!(energy(&b) < 1e-6);
    assert_eq!(b.action.held[C], 0);
}

#[test]
fn re_pedalling_catches_decay_and_half_pedal_is_continuous() {
    fn observe(amount: u8, delay: usize) -> f64 {
        let mut b = HammerBank::new(RATE);
        b.set_parameter(2, 0.0);
        b.send_event(on(60, 99));
        block(&mut b, 3400);
        b.send_event(off(60));
        block(&mut b, delay);
        b.send_event(cc(64, amount));
        block(&mut b, 9600 - delay);
        energy(&b)
    }
    let closed = observe(0, 0);
    let half = observe(64, 0);
    let caught = observe(127, 700);
    let open = observe(127, 0);
    assert!(closed < half && half < caught && caught < open);
    assert!(open > 0.001);
}

#[test]
fn sostenuto_only_captures_keys_down_on_rising_edge() {
    let mut b = HammerBank::new(RATE);
    b.set_parameter(2, 0.0);
    b.send_event(on(60, 120));
    b.send_event(cc(66, 64));
    b.send_event(on(61, 120));
    b.send_event(cc(66, 127));
    block(&mut b, 2400);
    b.send_event(EventKind::AllNotesOff);
    block(&mut b, 12000);
    assert!(b.bodies[C].energy() > 0.01);
    assert!(b.bodies[C + 1].energy() < 1e-9);
    b.send_event(cc(66, 0));
    block(&mut b, 12000);
    assert!(energy(&b) < 1e-9);
}

#[test]
fn silent_occurrences_counts_overflow_and_resets_are_bounded() {
    let mut b = HammerBank::new(RATE);
    for event in [
        on(20, 127),
        on(109, 127),
        strike(-1, f32::NAN),
        strike(-1, -1.0),
    ] {
        b.send_event(event);
    }
    b.send_event(strike(0, 0.0));
    b.send_event(on(60, 1));
    b.send_event(on(60, 1));
    b.send_event(on(60, 0));
    assert_eq!(b.action.held[C], 2);
    assert_eq!(block(&mut b, 64), vec![0.0; 64]);
    for i in 1..=OWNERS {
        b.send_event(strike(i as i32, 1.0));
    }
    assert_eq!(usize::from(b.action.held[C]), OWNERS);
    b.send_event(release(0, OWNERS as i32)); // rejected at capacity
    assert_eq!(usize::from(b.action.held[C]), OWNERS);
    b.send_event(cc(64, 127));
    b.send_event(cc(66, 127));
    b.send_event(cc(67, 127));
    b.send_event(cc(123, 0));
    assert_eq!(b.action.held[C], 0);
    assert_eq!(b.action.sustain[0], 127);
    assert!(block(&mut b, 128).iter().any(|x| x.abs() > 0.01));
    b.send_event(cc(121, 0));
    assert_eq!(b.action.sustain[0] + b.action.soft[0], 0);
    assert_eq!(b.action.captured[C], 0);
    for clear in [EventKind::Panic, cc(120, 0)] {
        b.send_event(on(60, 110));
        block(&mut b, 128);
        b.send_event(clear);
        assert_eq!(b.action.held[C], 0);
        assert_eq!(block(&mut b, 128), vec![0.0; 128]);
    }
}

#[test]
fn soft_pedal_and_strike_position_apply_to_future_impacts_only() {
    fn impact(soft: u8, pos: f32, change: bool) -> Vec<f32> {
        let mut b = HammerBank::new(RATE);
        b.send_event(cc(67, soft));
        b.set_parameter(4, pos);
        b.send_event(on(60, 99));
        if change {
            b.send_event(cc(67, 127));
            b.set_parameter(4, 0.05);
        }
        block(&mut b, 1800)
    }
    let hit = impact(0, 0.18, false);
    assert_eq!(hit, impact(0, 0.18, true));
    assert_ne!(hit, impact(0, 0.31, false));
    let power = |x: &[f32]| x.iter().map(|v| v * v).sum::<f32>();
    assert!(power(&impact(127, 0.18, false)) < 0.8 * power(&hit));
}

#[test]
fn full_bridge_is_passive_after_hammer_contact_at_multiple_rates() {
    for rate in [8000.0_f32, 44100.0, RATE, 96000.0] {
        let mut b = HammerBank::new(rate);
        for id in [2, 3, 5, 7] {
            assert!(b.set_parameter(id, 1.0));
        }
        for note in [21, 45, 69, 96, 108] {
            b.send_event(on(note, 127));
        }
        block(&mut b, (rate * 0.016).ceil() as usize);
        let initial = energy(&b);
        // Each fresh strike starts with 1.6 * 4.02^2 units of squared
        // modal speed (hammer mass / string mass times speed squared).
        assert!(initial > 0.001 && initial < 5.0 * 1.6 * 4.02_f64.powi(2));
        let mut previous = initial;
        for _ in 0..12 {
            block(&mut b, 23);
            let e = energy(&b);
            assert!(e < previous, "rate {rate}, {e} >= {previous}");
            previous = e;
        }
    }
}

#[test]
fn different_callback_sizes_and_live_state_transfer_keep_the_same_contact() {
    fn run(size: usize) -> Vec<f32> {
        let mut b = HammerBank::new(RATE);
        b.send_event(on(60, 118));
        b.send_event(on(72, 1));
        let mut trace = vec![];
        while trace.len() < 1400 {
            trace.extend(block(&mut b, size.min(1400 - trace.len())));
        }
        trace
    }
    let reference = run(1400);
    for frames in [1, 16, 127, 128, 257] {
        assert_eq!(reference, run(frames));
    }
    let factory = hammer_bank_factory();
    let flags = factory.capabilities();
    assert!(
        flags.transfers_live_state && flags.supports_note_occurrence_id && flags.supports_panic
    );
    let prepare = |rate| {
        factory
            .prepare(&CustomNodeConfig::default(), rate, 256)
            .unwrap()
    };
    let mut a = prepare(RATE);
    let mut b = prepare(RATE);
    assert_eq!(a.tail_samples(), None);
    assert!(!b.set_parameter(0, f32::INFINITY));
    assert!(!b.set_parameter(8, 1.0));
    assert!(b.set_parameter(7, 0.4));
    a.send_event(strike(-91, 0.625));
    a.send_event(cc(66, 127));
    assert!(b.transfer_state_from(a.as_mut(), &[]));
    assert_eq!(b.parameter_target(7), Some(0.4));
    assert!(!prepare(44100.0).transfer_state_from(a.as_mut(), &[]));
    let mut old = HammerBank::new(RATE);
    old.send_event(strike(-91, 0.625));
    old.send_event(cc(66, 127));
    block(&mut old, 11);
    let mut fresh = HammerBank::new(RATE);
    assert!(fresh.transfer_state_from(&old));
    old.send_event(release(0, -91));
    fresh.send_event(release(0, -91));
    assert_eq!(fresh.action.held[C], 0);
    assert_eq!(fresh.action.captured[C], 1);
    assert_eq!(block(&mut old, 3700), block(&mut fresh, 3700));
}
