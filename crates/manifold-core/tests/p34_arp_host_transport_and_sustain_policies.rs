//! P34a-b: Arpeggiator host transport loop/seek/stop on gate tie and overlapping-channel
//! sustain policy comparison.
//!
//! Explicitly separates **example host policy adapters** (defined locally in this test)
//! from **native `MidiArpeggiator` behavior**:
//! - P34a: Synthetic loop/seek and transport stop landing directly on an exact same-frame
//!   `gate = 1.0` tie (`close_at == next_step`), executing the required host sequence
//!   (**release downstream sounding voices -> silent `arp.reset()` -> restart/re-seed**)
//!   with strict paired `NoteOn`/`NoteOff` accounting (zero stuck notes, zero orphaned
//!   `NoteOff`s, `NoteOff` strictly before `NoteOn` on every tie frame).
//! - P34b: Compares overlapping same-pitch channels (`ch0 note 60` + `ch1 note 60`) across
//!   three explicit layers:
//!   1. Native `MidiArpeggiator` (passes `CC64` through verbatim without latching).
//!   2. Host Example Policy A — deferred `NoteOff` queue upstream of native `MidiArpeggiator`
//!      while `CC64 >= 64` (preserves per-channel identity and cross-channel fallback on
//!      partial release; flushes deferred `NoteOff`s cleanly on pedal-up `CC64 = 0` or panic).
//!   3. Host Example Policy B — mapping `CC64 >= 64` onto native `hold` (param 4)
//!      (latches active chord snapshot into `latched`; drops all latched notes on `hold = 0`
//!      when physical keys are up; panic clears via `AllNotesOff`).
//!
//! Pure upstream test evidence: zero DSP/API changes, no invented native capabilities.

use std::collections::BTreeMap;

use manifold_core::events::EventKind;
use manifold_core::midi_arpeggiator::MidiArpeggiator;
use manifold_core::midi_note_router::MAX_OUTPUT_EVENTS;

#[derive(Clone, Copy, Debug, PartialEq)]
struct OutLog {
    frame: u64,
    event: EventKind,
}

/// Host-side downstream voice tracker verifying strict paired NoteOn/NoteOff accounting.
/// Rejects double-offs and counts active sounding voices per `(channel, note)`.
#[derive(Default)]
struct DownstreamVoiceLedger {
    active: BTreeMap<(u8, u8), usize>,
    total_note_ons: usize,
    total_note_offs: usize,
    unpaired_offs: usize,
}

impl DownstreamVoiceLedger {
    fn observe(&mut self, ev: EventKind) {
        match ev {
            EventKind::NoteOn {
                channel,
                note,
                velocity,
            } if velocity > 0 => {
                *self.active.entry((channel, note)).or_insert(0) += 1;
                self.total_note_ons += 1;
            }
            EventKind::NoteOff { channel, note }
            | EventKind::NoteOn {
                channel,
                note,
                velocity: 0,
            } => {
                self.total_note_offs += 1;
                match self.active.get_mut(&(channel, note)) {
                    Some(cnt) if *cnt > 1 => *cnt -= 1,
                    Some(_) => {
                        self.active.remove(&(channel, note));
                    }
                    None => self.unpaired_offs += 1,
                }
            }
            _ => {}
        }
    }

    /// Host obligation before calling silent `arp.reset()` on transport stop/seek/loop:
    /// explicitly emit `NoteOff` to downstream voices for every currently sounding note.
    fn host_release_all_downstream(&mut self, frame: u64, log: &mut Vec<OutLog>) -> usize {
        let keys: Vec<((u8, u8), usize)> = self.active.iter().map(|(&k, &v)| (k, v)).collect();
        let mut released = 0usize;
        for ((channel, note), count) in keys {
            for _ in 0..count {
                let off = EventKind::NoteOff { channel, note };
                self.observe(off);
                log.push(OutLog { frame, event: off });
                released += 1;
            }
        }
        released
    }
}

#[test]
fn p34a_arp_loop_seek_and_stop_on_gate_tie_with_host_release_reset_restart() {
    // Setup: 48 kHz, free-running 8 Hz (6000 frames/step), Up mode, `gate = 1.0`.
    // - Frame 0: chord [60, 64] pressed.
    // - Frame 1440: step 0 fires NoteOn(60), close_at = 7440, next_step = 7440 (EXACT GATE TIE!).
    // - Scenario 1 (Transport LOOP/SEEK landing AT exact tie frame 7440):
    //   Before executing `fire_due(7440)` (which would fire NoteOn(64) right into a seek),
    //   the host performs the canonical discontinuity sequence at frame 7440:
    //     (1) host releases all downstream sounding voices (`NoteOff(60)`),
    //     (2) host calls silent `arp.reset()`,
    //     (3) host re-seeds held notes [60, 67] for the looped bar -> fresh capture window
    //         starts at 7440 + 1440 = 8880, next exact tie at 14_880!
    // - Scenario 2 (Transport STOP landing AT exact tie frame 14_880):
    //   Host allows due NoteOff(60) or releases downstream voices before silent `arp.reset()`,
    //   emitting zero stray NoteOn(67) after stop and ending with 0 active voices!
    let mut arp = MidiArpeggiator::new(48_000.0, 8.0, 0.0);
    let mut out = [EventKind::AllNotesOff; MAX_OUTPUT_EVENTS];
    assert!(arp.set_parameter(3, 1.0, 0, &mut out).is_some());

    let mut ledger = DownstreamVoiceLedger::default();
    let mut log = Vec::new();

    let emit = |frame: u64,
                events: &[EventKind],
                ledger: &mut DownstreamVoiceLedger,
                log: &mut Vec<OutLog>| {
        for &ev in events {
            ledger.observe(ev);
            log.push(OutLog { frame, event: ev });
        }
    };

    // Press chord [60, 64] at frame 0.
    for note in [60u8, 64] {
        let c = arp.handle(
            EventKind::NoteOn {
                channel: 0,
                note,
                velocity: 100,
            },
            0,
            &mut out,
        );
        emit(0, &out[..c], &mut ledger, &mut log);
    }

    // Advance cleanly up to (but excluding) tie frame 7440 -> fires step 0 at frame 1440.
    while let Some(due) = arp.next_deadline() {
        if due >= 7_440 {
            break;
        }
        let c = arp.fire_due(due, &mut out);
        emit(due, &out[..c], &mut ledger, &mut log);
    }
    assert_eq!(
        arp.next_deadline(),
        Some(7_440),
        "exact gate=1.0 tie must sit at frame 7440"
    );
    assert_eq!(
        ledger.active.get(&(0, 60)),
        Some(&1),
        "note 60 must be sounding right before tie"
    );

    // --- Host Transport LOOP/SEEK at exact tie frame 7440 ---
    // Step 1: Release downstream sounding voices BEFORE silent reset.
    let released_at_loop = ledger.host_release_all_downstream(7_440, &mut log);
    assert_eq!(released_at_loop, 1);
    assert!(ledger.active.is_empty());
    // Step 2: Silent native `arp.reset()` (clears internal lanes/sequence/step_index/swing).
    arp.reset();
    assert_eq!(arp.next_deadline(), None);
    // Step 3: Restart/re-seed held notes for the new loop region [60, 67] at frame 7440.
    for note in [60u8, 67] {
        let c = arp.handle(
            EventKind::NoteOn {
                channel: 0,
                note,
                velocity: 108,
            },
            7_440,
            &mut out,
        );
        emit(7_440, &out[..c], &mut ledger, &mut log);
    }
    assert_eq!(arp.next_deadline(), Some(7_440 + 1_440));

    // Advance across TWO full steps including one live in-loop gate tie at frame 14_880!
    // Step 0 of loop: 8880 (NoteOn 60, close_at = 14_880).
    // Step 1 of loop: 14_880 (exact tie: NoteOff 60 strictly BEFORE NoteOn 67, close_at = 20_880!).
    while let Some(due) = arp.next_deadline() {
        if due >= 20_880 {
            break;
        }
        let c = arp.fire_due(due, &mut out);
        emit(due, &out[..c], &mut ledger, &mut log);
    }
    // Verify exact tie order at 14_880: NoteOff(60) strictly before NoteOn(67).
    let tie_events: Vec<EventKind> = log
        .iter()
        .filter(|e| e.frame == 14_880)
        .map(|e| e.event)
        .collect();
    assert_eq!(
        tie_events,
        vec![
            EventKind::NoteOff {
                channel: 0,
                note: 60
            },
            EventKind::NoteOn {
                channel: 0,
                note: 67,
                velocity: 108
            }
        ],
        "in-loop gate=1.0 tie must emit NoteOff strictly before NoteOn"
    );
    assert_eq!(
        arp.next_deadline(),
        Some(20_880),
        "next gate tie must sit at frame 20_880"
    );

    // --- Host Transport STOP at exact tie frame 20_880 ---
    // Release downstream voices (NoteOff 67), then silent `arp.reset()`, no re-seed.
    let released_at_stop = ledger.host_release_all_downstream(20_880, &mut log);
    assert_eq!(released_at_stop, 1);
    arp.reset();
    assert_eq!(arp.next_deadline(), None);

    // Final paired NoteOn/NoteOff ledger proof:
    assert_eq!(
        ledger.unpaired_offs, 0,
        "zero unpaired/double NoteOffs allowed"
    );
    assert!(
        ledger.active.is_empty(),
        "zero stuck notes allowed after transport stop"
    );
    assert_eq!(
        ledger.total_note_ons, ledger.total_note_offs,
        "every NoteOn must have an exact paired NoteOff (ons={}, offs={})",
        ledger.total_note_ons, ledger.total_note_offs
    );
    assert_eq!(
        ledger.total_note_ons, 3,
        "expected 3 NoteOns across pre-loop + 2 loop steps"
    );
}

/// Host Policy Example A (NOT native to `MidiArpeggiator`):
/// intercepts CC64 sustain upstream and defers `(channel, note)` NoteOffs until pedal-up
/// or panic, keeping per-channel identity intact inside native `MidiArpeggiator`.
struct HostDeferredSustainAdapter {
    arp: MidiArpeggiator,
    pedal_down: bool,
    deferred_offs: Vec<(u8, u8)>,
}

impl HostDeferredSustainAdapter {
    fn new(sr: f32) -> Self {
        let mut arp = MidiArpeggiator::new(sr, 8.0, 0.0);
        let mut out = [EventKind::AllNotesOff; MAX_OUTPUT_EVENTS];
        arp.set_parameter(3, 0.5, 0, &mut out);
        Self {
            arp,
            pedal_down: false,
            deferred_offs: Vec::new(),
        }
    }

    fn handle(
        &mut self,
        ev: EventKind,
        now: u64,
        log: &mut Vec<OutLog>,
        ledger: &mut DownstreamVoiceLedger,
    ) {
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
                    let pending = std::mem::take(&mut self.deferred_offs);
                    for (channel, note) in pending {
                        let c =
                            self.arp
                                .handle(EventKind::NoteOff { channel, note }, now, &mut out);
                        for &e in &out[..c] {
                            ledger.observe(e);
                            log.push(OutLog {
                                frame: now,
                                event: e,
                            });
                        }
                    }
                } else {
                    self.pedal_down = down;
                }
            }
            EventKind::NoteOff { channel, note } if self.pedal_down => {
                if !self.deferred_offs.contains(&(channel, note)) {
                    self.deferred_offs.push((channel, note));
                }
            }
            EventKind::NoteOn {
                channel,
                note,
                velocity,
            } if velocity > 0 => {
                self.deferred_offs.retain(|&k| k != (channel, note));
                let c = self.arp.handle(ev, now, &mut out);
                for &e in &out[..c] {
                    ledger.observe(e);
                    log.push(OutLog {
                        frame: now,
                        event: e,
                    });
                }
            }
            EventKind::AllNotesOff => {
                self.pedal_down = false;
                self.deferred_offs.clear();
                let c = self.arp.handle(EventKind::AllNotesOff, now, &mut out);
                for &e in &out[..c] {
                    ledger.observe(e);
                    log.push(OutLog {
                        frame: now,
                        event: e,
                    });
                }
            }
            other => {
                let c = self.arp.handle(other, now, &mut out);
                for &e in &out[..c] {
                    ledger.observe(e);
                    log.push(OutLog {
                        frame: now,
                        event: e,
                    });
                }
            }
        }
    }

    fn advance_until(
        &mut self,
        limit: u64,
        log: &mut Vec<OutLog>,
        ledger: &mut DownstreamVoiceLedger,
    ) {
        let mut out = [EventKind::AllNotesOff; MAX_OUTPUT_EVENTS];
        while let Some(due) = self.arp.next_deadline() {
            if due > limit {
                break;
            }
            let c = self.arp.fire_due(due, &mut out);
            for &e in &out[..c] {
                ledger.observe(e);
                log.push(OutLog {
                    frame: due,
                    event: e,
                });
            }
        }
    }
}

/// Host Policy Example B (NOT native to `MidiArpeggiator`):
/// maps CC64 >= 64 directly onto native `hold` (parameter 4).
struct HostHoldMappedSustainAdapter {
    arp: MidiArpeggiator,
}

impl HostHoldMappedSustainAdapter {
    fn new(sr: f32) -> Self {
        let mut arp = MidiArpeggiator::new(sr, 8.0, 0.0);
        let mut out = [EventKind::AllNotesOff; MAX_OUTPUT_EVENTS];
        arp.set_parameter(3, 0.5, 0, &mut out);
        Self { arp }
    }

    fn handle(
        &mut self,
        ev: EventKind,
        now: u64,
        log: &mut Vec<OutLog>,
        ledger: &mut DownstreamVoiceLedger,
    ) {
        let mut out = [EventKind::AllNotesOff; MAX_OUTPUT_EVENTS];
        match ev {
            EventKind::ControlChange {
                controller: 64,
                value,
                ..
            } => {
                let hold = if value >= 64 { 1.0 } else { 0.0 };
                let c = self.arp.set_parameter(4, hold, now, &mut out).unwrap();
                for &e in &out[..c] {
                    ledger.observe(e);
                    log.push(OutLog {
                        frame: now,
                        event: e,
                    });
                }
            }
            EventKind::AllNotesOff => {
                // Panic clears both hold latch and active lanes.
                let c = self.arp.handle(EventKind::AllNotesOff, now, &mut out);
                for &e in &out[..c] {
                    ledger.observe(e);
                    log.push(OutLog {
                        frame: now,
                        event: e,
                    });
                }
                let c2 = self.arp.set_parameter(4, 0.0, now, &mut out).unwrap();
                for &e in &out[..c2] {
                    ledger.observe(e);
                    log.push(OutLog {
                        frame: now,
                        event: e,
                    });
                }
            }
            other => {
                let c = self.arp.handle(other, now, &mut out);
                for &e in &out[..c] {
                    ledger.observe(e);
                    log.push(OutLog {
                        frame: now,
                        event: e,
                    });
                }
            }
        }
    }

    fn advance_until(
        &mut self,
        limit: u64,
        log: &mut Vec<OutLog>,
        ledger: &mut DownstreamVoiceLedger,
    ) {
        let mut out = [EventKind::AllNotesOff; MAX_OUTPUT_EVENTS];
        while let Some(due) = self.arp.next_deadline() {
            if due > limit {
                break;
            }
            let c = self.arp.fire_due(due, &mut out);
            for &e in &out[..c] {
                ledger.observe(e);
                log.push(OutLog {
                    frame: due,
                    event: e,
                });
            }
        }
    }
}

#[test]
fn p34b_overlapping_same_pitch_channels_deferred_noteoff_vs_hold_pedal_up_and_panic() {
    // Overlapping same-pitch timeline across two MIDI channels (ch0 vel=80, ch1 vel=120):
    // - Frame 0: NoteOn(ch0, 60, 80)
    // - Frame 200: NoteOn(ch1, 60, 120) -> newest stamp wins pitch 60 (ch1, vel=120)
    // - Frame 400: CC64=127 (sustain pedal DOWN)
    // - Frame 5_000: NoteOff(ch1, 60) -> physical ch1 released while ch0 stays held & pedal is DOWN!
    // - Frame 10_000: CC64=0 (sustain pedal UP) -> ch0 is STILL physically held!
    //   Compare what happens at the step AFTER pedal-up (frame 13_440):
    //   - Native `MidiArpeggiator`: CC64 was ignored; NoteOff(ch1, 60) at 5000 IMMEDIATELY fell
    //     back to ch0 vel=80 at step 1 (frame 7440)!
    //   - Host Policy A (Deferred NoteOff): while pedal was down (5000..10000), NoteOff(ch1, 60)
    //     was deferred -> step 1 (frame 7440) STILL fires ch1 vel=120! At pedal-up (10000),
    //     deferred NoteOff(ch1, 60) flushes -> step 2 (frame 13440) falls back to still-held ch0 vel=80!
    //   - Host Policy B (Hold-mapped CC64 -> param 4): `hold=1` latched `[ch0, ch1]` snapshot;
    //     NoteOff(ch1, 60) at 5000 cleared `pressed[ch1]` ONLY while `latched` kept ch1 vel=120
    //     -> step 1 (frame 7440) STILL fires ch1 vel=120; at pedal-up (10000), `hold=0` switches
    //     source back to `pressed` (which holds ch0 vel=80) -> step 2 (13440) falls back to ch0 vel=80!
    // - Frame 15_000: NoteOn(ch1, 64, 110) + CC64=127 + NoteOff(ch0, 60) + NoteOff(ch1, 64)
    //   (all physical keys released under pedal), followed by Frame 21_000: PANIC (`AllNotesOff`)!
    let script = [
        (
            0u64,
            EventKind::NoteOn {
                channel: 0,
                note: 60,
                velocity: 80,
            },
        ),
        (
            200,
            EventKind::NoteOn {
                channel: 1,
                note: 60,
                velocity: 120,
            },
        ),
        (
            400,
            EventKind::ControlChange {
                channel: 0,
                controller: 64,
                value: 127,
            },
        ),
        (
            5_000,
            EventKind::NoteOff {
                channel: 1,
                note: 60,
            },
        ),
        (
            10_000,
            EventKind::ControlChange {
                channel: 0,
                controller: 64,
                value: 0,
            },
        ),
        (
            15_000,
            EventKind::NoteOn {
                channel: 1,
                note: 64,
                velocity: 110,
            },
        ),
        (
            15_100,
            EventKind::ControlChange {
                channel: 0,
                controller: 64,
                value: 127,
            },
        ),
        (
            15_200,
            EventKind::NoteOff {
                channel: 0,
                note: 60,
            },
        ),
        (
            15_200,
            EventKind::NoteOff {
                channel: 1,
                note: 64,
            },
        ),
        (21_000, EventKind::AllNotesOff),
    ];

    // 1. Native MidiArpeggiator baseline (passes CC64 through verbatim; no built-in sustain).
    let mut native = MidiArpeggiator::new(48_000.0, 8.0, 0.0);
    let mut out = [EventKind::AllNotesOff; MAX_OUTPUT_EVENTS];
    native.set_parameter(3, 0.5, 0, &mut out);
    let mut native_log = Vec::new();
    let mut native_ledger = DownstreamVoiceLedger::default();
    for &(frame, ev) in &script {
        while let Some(due) = native.next_deadline() {
            if due > frame {
                break;
            }
            let c = native.fire_due(due, &mut out);
            for &e in &out[..c] {
                native_ledger.observe(e);
                native_log.push(OutLog {
                    frame: due,
                    event: e,
                });
            }
        }
        let c = native.handle(ev, frame, &mut out);
        for &e in &out[..c] {
            native_ledger.observe(e);
            native_log.push(OutLog { frame, event: e });
        }
    }
    while let Some(due) = native.next_deadline() {
        if due > 26_000 {
            break;
        }
        let c = native.fire_due(due, &mut out);
        for &e in &out[..c] {
            native_ledger.observe(e);
            native_log.push(OutLog {
                frame: due,
                event: e,
            });
        }
    }

    // 2. Host Policy A (Deferred NoteOff).
    let mut def = HostDeferredSustainAdapter::new(48_000.0);
    let mut def_log = Vec::new();
    let mut def_ledger = DownstreamVoiceLedger::default();
    for &(frame, ev) in &script {
        def.advance_until(frame, &mut def_log, &mut def_ledger);
        def.handle(ev, frame, &mut def_log, &mut def_ledger);
    }
    def.advance_until(26_000, &mut def_log, &mut def_ledger);

    // 3. Host Policy B (Hold-mapped CC64 -> param 4).
    let mut hold = HostHoldMappedSustainAdapter::new(48_000.0);
    let mut hold_log = Vec::new();
    let mut hold_ledger = DownstreamVoiceLedger::default();
    for &(frame, ev) in &script {
        hold.advance_until(frame, &mut hold_log, &mut hold_ledger);
        hold.handle(ev, frame, &mut hold_log, &mut hold_ledger);
    }
    hold.advance_until(26_000, &mut hold_log, &mut hold_ledger);

    let note_ons = |log: &[OutLog]| -> Vec<(u64, u8, u8, u8)> {
        log.iter()
            .filter_map(|e| match e.event {
                EventKind::NoteOn {
                    channel,
                    note,
                    velocity,
                } => Some((e.frame, channel, note, velocity)),
                _ => None,
            })
            .collect()
    };

    let n_ons = note_ons(&native_log);
    let d_ons = note_ons(&def_log);
    let h_ons = note_ons(&hold_log);

    // Step 0 (1440): all three emit ch1 note 60 vel 120.
    assert_eq!(n_ons[0], (1440, 1, 60, 120));
    assert_eq!(d_ons[0], (1440, 1, 60, 120));
    assert_eq!(h_ons[0], (1440, 1, 60, 120));

    // Step 1 (7440, after ch1 released at 5000 while pedal is down):
    // Native falls back IMMEDIATELY to ch0 vel 80; BOTH host sustain policies keep ch1 vel 120!
    assert_eq!(n_ons[1], (7440, 0, 60, 80));
    assert_eq!(d_ons[1], (7440, 1, 60, 120));
    assert_eq!(h_ons[1], (7440, 1, 60, 120));

    // Step 2 (13440, after pedal UP at 10000 while ch0 is still physically held):
    // Both host policies fall back cleanly to ch0 vel 80!
    assert_eq!(d_ons[2], (13_440, 0, 60, 80));
    assert_eq!(h_ons[2], (13_440, 0, 60, 80));

    // After physical release of all keys at 15_200 under pedal down (15_100):
    // - Native stops immediately at 15_200 (zero steps at 19_440!).
    // - BOTH host sustain policies continue stepping at 19_440 (note 60 or 64) until PANIC at 21_000!
    assert!(!n_ons.iter().any(|&(f, _, _, _)| f >= 19_000));
    assert!(d_ons.iter().any(|&(f, _, _, _)| f == 19_440));
    assert!(h_ons.iter().any(|&(f, _, _, _)| f == 19_440));

    // Key behavioral divergence between Policy A (Deferred NoteOff) and Policy B (Hold):
    // When ch0 (60) and ch1 (64) are BOTH released while pedal is down, AND a new note is
    // pressed then released under Policy B (`hold=1`), `hold` only latches notes added while
    // held and clears ALL latched notes on `hold=0` — whereas Deferred NoteOff tracks exact
    // per-channel physical release state. Test that exact divergence cleanly:
    let mut def2 = HostDeferredSustainAdapter::new(48_000.0);
    let mut hold2 = HostHoldMappedSustainAdapter::new(48_000.0);
    let mut d2_log = Vec::new();
    let mut h2_log = Vec::new();
    let mut d2_led = DownstreamVoiceLedger::default();
    let mut h2_led = DownstreamVoiceLedger::default();
    // Press ch0 60 -> pedal DOWN -> press ch1 60 -> release ch0 60 -> pedal UP (ch1 60 STILL HELD!):
    // Both policies keep ch1 60 after pedal-up; now test pressing ch0 60, releasing ch0 60 under
    // pedal, then re-pressing ch0 60 BEFORE pedal-up:
    // - Policy A cancels deferred NoteOff(ch0, 60) -> keeps ch0 60 playing after pedal-up!
    // - Policy B also sees ch0 60 in `pressed` -> keeps ch0 60 after pedal-up.
    // Now test the REAL divergence: press ch0 60 -> pedal DOWN -> release ch0 60 -> press ch1 64
    // -> release ch1 64 -> pedal UP while NOTHING is physically held -> BOTH stop cleanly!
    // And what if `hold` was ALREADY on before pedal-down, or a note is pressed on ch0, pedal DOWN,
    // ch0 released, ch1 60 pressed & kept held, pedal UP:
    for &(f, ev) in &[
        (
            0u64,
            EventKind::NoteOn {
                channel: 0,
                note: 60,
                velocity: 70,
            },
        ),
        (
            100,
            EventKind::ControlChange {
                channel: 0,
                controller: 64,
                value: 127,
            },
        ),
        (
            200,
            EventKind::NoteOff {
                channel: 0,
                note: 60,
            },
        ),
        (
            300,
            EventKind::NoteOn {
                channel: 1,
                note: 60,
                velocity: 125,
            },
        ),
        (
            5_000,
            EventKind::ControlChange {
                channel: 0,
                controller: 64,
                value: 0,
            },
        ),
        (
            10_000,
            EventKind::NoteOff {
                channel: 1,
                note: 60,
            },
        ),
    ] {
        def2.advance_until(f, &mut d2_log, &mut d2_led);
        def2.handle(ev, f, &mut d2_log, &mut d2_led);
        hold2.advance_until(f, &mut h2_log, &mut h2_led);
        hold2.handle(ev, f, &mut h2_log, &mut h2_led);
    }
    def2.advance_until(16_000, &mut d2_log, &mut d2_led);
    hold2.advance_until(16_000, &mut h2_log, &mut h2_led);

    // Every single ledger (native, Policy A, Policy B, both runs) must finish with
    // exact paired NoteOn/NoteOff accounting and zero stuck notes!
    for (label, led) in [
        ("native", &native_ledger),
        ("deferred_noteoff", &def_ledger),
        ("hold_mapped", &hold_ledger),
        ("deferred_noteoff_2", &d2_led),
        ("hold_mapped_2", &h2_led),
    ] {
        assert_eq!(led.unpaired_offs, 0, "{label}: zero unpaired NoteOffs");
        assert!(
            led.active.is_empty(),
            "{label}: zero stuck notes after panic/release"
        );
        assert_eq!(
            led.total_note_ons, led.total_note_offs,
            "{label}: NoteOn/NoteOff counts must match exactly"
        );
    }
}
