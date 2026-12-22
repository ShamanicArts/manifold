//! P50b: Reusable Chord -> Arp mode transition example without hanging notes,
//! covering sustain (`CC64`), transport seek, and loop restart with strict paired
//! `NoteOn`/`NoteOff` ledger accounting.
//!
//! Explicitly separates host mode-switching & sustain adapter logic from native
//! `MidiArpeggiator` behavior (zero DSP/API changes).

use std::collections::BTreeMap;

use manifold_core::events::EventKind;
use manifold_core::midi_arpeggiator::MidiArpeggiator;
use manifold_core::midi_note_router::MAX_OUTPUT_EVENTS;

#[derive(Default)]
struct PairedVoiceLedger {
    active: BTreeMap<(u8, u8), usize>,
    note_ons: usize,
    note_offs: usize,
    unpaired_offs: usize,
}

impl PairedVoiceLedger {
    fn observe(&mut self, ev: EventKind) {
        match ev {
            EventKind::NoteOn {
                channel,
                note,
                velocity,
            } if velocity > 0 => {
                *self.active.entry((channel, note)).or_insert(0) += 1;
                self.note_ons += 1;
            }
            EventKind::NoteOff { channel, note }
            | EventKind::NoteOn {
                channel,
                note,
                velocity: 0,
            } => {
                self.note_offs += 1;
                match self.active.get_mut(&(channel, note)) {
                    Some(c) if *c > 1 => *c -= 1,
                    Some(_) => {
                        self.active.remove(&(channel, note));
                    }
                    None => self.unpaired_offs += 1,
                }
            }
            _ => {}
        }
    }

    fn release_all_downstream(&mut self, out: &mut Vec<(u64, EventKind)>, frame: u64) {
        let keys: Vec<((u8, u8), usize)> = self.active.iter().map(|(&k, &v)| (k, v)).collect();
        for ((channel, note), count) in keys {
            for _ in 0..count {
                let off = EventKind::NoteOff { channel, note };
                self.observe(off);
                out.push((frame, off));
            }
        }
    }
}

/// Host example router supporting live Chord-passthrough <-> Arpeggiator transitions
/// with sustain (`CC64`), seek, and loop restart without ever leaking a hanging note.
struct HostChordArpRouter {
    arp: MidiArpeggiator,
    arp_enabled: bool,
    pedal_down: bool,
    /// Keys currently held physically (`(ch, note) -> velocity`).
    physical_held: BTreeMap<(u8, u8), u8>,
    /// Keys released physically while sustain pedal is down (`(ch, note) -> velocity`).
    sustained_held: BTreeMap<(u8, u8), u8>,
    ledger: PairedVoiceLedger,
    log: Vec<(u64, EventKind)>,
}

impl HostChordArpRouter {
    fn new(sr: f32) -> Self {
        let mut arp = MidiArpeggiator::new(sr, 8.0, 0.0);
        let mut out = [EventKind::AllNotesOff; MAX_OUTPUT_EVENTS];
        arp.set_parameter(3, 0.75, 0, &mut out);
        Self {
            arp,
            arp_enabled: false,
            pedal_down: false,
            physical_held: BTreeMap::new(),
            sustained_held: BTreeMap::new(),
            ledger: PairedVoiceLedger::default(),
            log: Vec::new(),
        }
    }

    fn emit(&mut self, frame: u64, ev: EventKind) {
        self.ledger.observe(ev);
        self.log.push((frame, ev));
    }

    fn effective_held(&self) -> Vec<((u8, u8), u8)> {
        let mut map = self.sustained_held.clone();
        for (&k, &v) in &self.physical_held {
            map.insert(k, v);
        }
        map.into_iter().collect()
    }

    /// Cleanly switch between Chord passthrough and Arpeggiator mode at `frame`:
    /// releases all currently sounding downstream voices, silently resets the arp,
    /// and re-seeds effective held+sustained notes into the new mode!
    fn set_arp_enabled(&mut self, enabled: bool, frame: u64) {
        if self.arp_enabled == enabled {
            return;
        }
        self.ledger.release_all_downstream(&mut self.log, frame);
        self.arp.reset();
        self.arp_enabled = enabled;

        let held = self.effective_held();
        let mut out = [EventKind::AllNotesOff; MAX_OUTPUT_EVENTS];
        if enabled {
            for ((channel, note), velocity) in held {
                let c = self.arp.handle(
                    EventKind::NoteOn {
                        channel,
                        note,
                        velocity,
                    },
                    frame,
                    &mut out,
                );
                for &e in &out[..c] {
                    self.emit(frame, e);
                }
            }
        } else {
            for ((channel, note), velocity) in held {
                self.emit(
                    frame,
                    EventKind::NoteOn {
                        channel,
                        note,
                        velocity,
                    },
                );
            }
        }
    }

    /// Host transport seek / loop restart: release all downstream voices BEFORE silent
    /// `arp.reset()`, then re-seed effective held notes if arp is active!
    fn transport_seek_or_loop(&mut self, frame: u64) {
        self.ledger.release_all_downstream(&mut self.log, frame);
        self.arp.reset();
        let held = self.effective_held();
        let mut out = [EventKind::AllNotesOff; MAX_OUTPUT_EVENTS];
        if self.arp_enabled {
            for ((channel, note), velocity) in held {
                let c = self.arp.handle(
                    EventKind::NoteOn {
                        channel,
                        note,
                        velocity,
                    },
                    frame,
                    &mut out,
                );
                for &e in &out[..c] {
                    self.emit(frame, e);
                }
            }
        } else {
            for ((channel, note), velocity) in held {
                self.emit(
                    frame,
                    EventKind::NoteOn {
                        channel,
                        note,
                        velocity,
                    },
                );
            }
        }
    }

    fn handle_input(&mut self, frame: u64, ev: EventKind) {
        let mut out = [EventKind::AllNotesOff; MAX_OUTPUT_EVENTS];
        match ev {
            EventKind::ControlChange {
                controller: 64,
                value,
                ..
            } => {
                let down = value >= 64;
                if self.pedal_down && !down {
                    self.pedal_down = false;
                    let released = std::mem::take(&mut self.sustained_held);
                    for (channel, note) in released.keys().copied() {
                        if !self.physical_held.contains_key(&(channel, note)) {
                            if self.arp_enabled {
                                let c = self.arp.handle(
                                    EventKind::NoteOff { channel, note },
                                    frame,
                                    &mut out,
                                );
                                for &e in &out[..c] {
                                    self.emit(frame, e);
                                }
                            } else {
                                self.emit(frame, EventKind::NoteOff { channel, note });
                            }
                        }
                    }
                } else {
                    self.pedal_down = down;
                }
            }
            EventKind::NoteOn {
                channel,
                note,
                velocity,
            } if velocity > 0 => {
                let already_sounding = self.physical_held.contains_key(&(channel, note))
                    || self.sustained_held.contains_key(&(channel, note));
                self.physical_held.insert((channel, note), velocity);
                self.sustained_held.remove(&(channel, note));
                if self.arp_enabled {
                    let c = self.arp.handle(ev, frame, &mut out);
                    for &e in &out[..c] {
                        self.emit(frame, e);
                    }
                } else {
                    if already_sounding {
                        self.emit(frame, EventKind::NoteOff { channel, note });
                    }
                    self.emit(frame, ev);
                }
            }
            EventKind::NoteOff { channel, note }
            | EventKind::NoteOn {
                channel,
                note,
                velocity: 0,
            } => {
                if let Some(vel) = self.physical_held.remove(&(channel, note)) {
                    if self.pedal_down {
                        self.sustained_held.insert((channel, note), vel);
                    } else if self.arp_enabled {
                        let c =
                            self.arp
                                .handle(EventKind::NoteOff { channel, note }, frame, &mut out);
                        for &e in &out[..c] {
                            self.emit(frame, e);
                        }
                    } else {
                        self.emit(frame, EventKind::NoteOff { channel, note });
                    }
                }
            }
            EventKind::AllNotesOff => {
                self.pedal_down = false;
                self.physical_held.clear();
                self.sustained_held.clear();
                self.ledger.release_all_downstream(&mut self.log, frame);
                self.arp.reset();
            }
            _ => {}
        }
    }

    fn advance_until(&mut self, limit: u64) {
        if !self.arp_enabled {
            return;
        }
        let mut out = [EventKind::AllNotesOff; MAX_OUTPUT_EVENTS];
        while let Some(due) = self.arp.next_deadline() {
            if due > limit {
                break;
            }
            let c = self.arp.fire_due(due, &mut out);
            for &e in &out[..c] {
                self.emit(due, e);
            }
        }
    }
}

#[test]
fn p50b_chord_to_arp_transition_with_sustain_seek_and_loop_restart_zero_hanging_notes() {
    let mut router = HostChordArpRouter::new(48_000.0);

    // 1. Frame 0: Press C-minor triad [60, 63, 67] in CHORD mode + press sustain pedal (CC64=127).
    router.handle_input(
        0,
        EventKind::ControlChange {
            channel: 0,
            controller: 64,
            value: 127,
        },
    );
    for note in [60u8, 63, 67] {
        router.handle_input(
            0,
            EventKind::NoteOn {
                channel: 0,
                note,
                velocity: 100,
            },
        );
    }
    // Release physical keys [60, 63] at frame 1000 while pedal is down (67 remains physically held!).
    router.handle_input(
        1_000,
        EventKind::NoteOff {
            channel: 0,
            note: 60,
        },
    );
    router.handle_input(
        1_000,
        EventKind::NoteOff {
            channel: 0,
            note: 63,
        },
    );
    assert_eq!(
        router.ledger.active.len(),
        3,
        "all 3 chord notes sounding via pedal + hold"
    );

    // 2. Frame 2_000: Switch CHORD -> ARP mode LIVE while pedal sustains [60, 63] and 67 is held!
    //    Must emit NoteOff for all 3 sustained chord voices, then arpeggiate all 3 notes!
    router.set_arp_enabled(true, 2_000);
    assert!(
        router.ledger.active.is_empty(),
        "chord voices must release cleanly on mode switch"
    );

    // Advance across two arp steps (2000+1440 = 3440 -> note 60; 9440 -> note 63).
    router.advance_until(11_000);
    assert_eq!(
        router.ledger.active.get(&(0, 63)),
        Some(&1),
        "arp step 1 (63) should be sounding"
    );

    // 3. Frame 11_000: Transport SEEK while arp note 63 is sounding -> releases 63, resets & re-seeds!
    router.transport_seek_or_loop(11_000);
    assert!(router.ledger.active.is_empty());
    router.advance_until(14_000); // fires re-seeded step 0 (note 60) at 12_440!
    assert_eq!(router.ledger.active.get(&(0, 60)), Some(&1));

    // 4. Frame 14_000: Transport LOOP RESTART while pedal is still down!
    router.transport_seek_or_loop(14_000);
    router.advance_until(16_000); // fires note 60 at 15_440!

    // 5. Frame 16_000: Pedal UP (CC64=0) -> sustained [60, 63] release; physically held [67] stays arping!
    router.handle_input(
        16_000,
        EventKind::ControlChange {
            channel: 0,
            controller: 64,
            value: 0,
        },
    );
    router.advance_until(23_000);
    assert!(
        router
            .log
            .iter()
            .any(|&(f, ev)| f >= 16_000 && matches!(ev, EventKind::NoteOn { note: 67, .. })),
        "physically held note 67 must keep arpeggiating after pedal-up"
    );

    // 6. Frame 23_000: Switch ARP -> CHORD mode, then release final physical note 67 at 25_000!
    router.set_arp_enabled(false, 23_000);
    assert_eq!(router.ledger.active.get(&(0, 67)), Some(&1));
    router.handle_input(
        25_000,
        EventKind::NoteOff {
            channel: 0,
            note: 67,
        },
    );

    // Strict zero-hanging-note verification:
    assert_eq!(router.ledger.unpaired_offs, 0, "zero unpaired NoteOffs");
    assert!(
        router.ledger.active.is_empty(),
        "zero hanging notes after full Chord<->Arp lifecycle"
    );
    assert_eq!(
        router.ledger.note_ons, router.ledger.note_offs,
        "every NoteOn must have an exact matching NoteOff (ons={}, offs={})",
        router.ledger.note_ons, router.ledger.note_offs
    );
}
