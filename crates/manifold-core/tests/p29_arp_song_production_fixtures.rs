//! P29a-c: Song-production canonical fixtures for `MidiArpeggiator`.
//!
//! Covers:
//! - P29a: Canonical JSON note-list fixtures (`fixtures/arp_song_production_v1.json`) for
//!   held/repeated pitch identities (same-channel overwrite & cross-channel newest-stamp
//!   deduplication + fallback on release), `hold` vs pass-through `CC64` sustain host
//!   obligation, `AllNotesOff` panic vs silent `reset()`, and host transport restart.
//! - P29b: Exact short/long block gate ties at same-frame events (`gate = 1.0` where prior
//!   lane `close_at == next_step`, verifying `NoteOff` emits strictly before `NoteOn`, plus
//!   `gate = 0.05` min clamp across partitions `[1, 16, 64, 512]`).
//! - P29c: PPQ discontinuities (`apply_host_transport` reads `tempo_bpm` only and ignores
//!   `ppq_position`/`playing`/`bar_start_ppq`), mid-phrase tempo changes, rate changes, and
//!   `swing` (`0.0 / 0.5 / 0.75` alternating `(1 + 0.5*s)` / `(1 - 0.5*s)`).
//!
//! Explicitly separates node semantics from host obligations; zero invented capabilities,
//! zero DSP/API changes.

use manifold_core::events::EventKind;
use manifold_core::midi_arpeggiator::MidiArpeggiator;
use manifold_core::midi_note_router::MAX_OUTPUT_EVENTS;
use manifold_node::TransportState;
use serde_json::{Value, json};

#[derive(Clone, Debug, PartialEq, Eq)]
struct TimedEvent {
    frame: u64,
    kind: &'static str,
    channel: u8,
    data1: u8,
    data2: u8,
}

impl TimedEvent {
    fn from_event(frame: u64, ev: EventKind) -> Self {
        match ev {
            EventKind::NoteOn {
                channel,
                note,
                velocity,
            } => Self {
                frame,
                kind: "note_on",
                channel,
                data1: note,
                data2: velocity,
            },
            EventKind::NoteOff { channel, note } => Self {
                frame,
                kind: "note_off",
                channel,
                data1: note,
                data2: 0,
            },
            EventKind::ControlChange {
                channel,
                controller,
                value,
            } => Self {
                frame,
                kind: "cc",
                channel,
                data1: controller,
                data2: value,
            },
            other => panic!("unexpected event in P29 fixture: {other:?}"),
        }
    }

    fn to_json(&self) -> Value {
        json!({
            "frame": self.frame,
            "kind": self.kind,
            "channel": self.channel,
            "data1": self.data1,
            "data2": self.data2,
        })
    }
}

#[derive(Clone, Copy)]
enum ScriptAction {
    Event(EventKind),
    SetParam { id: u32, value: f32 },
    Transport(TransportState),
    Reset,
}

fn run_script(
    sr: f32,
    init_rate: f32,
    init_mode: f32,
    init_params: &[(u32, f32)],
    actions: &[(u64, ScriptAction)],
    total_frames: u64,
    block_sizes: &[u64],
) -> Vec<TimedEvent> {
    let mut arp = MidiArpeggiator::new(sr, init_rate, init_mode);
    let mut out = [EventKind::AllNotesOff; MAX_OUTPUT_EVENTS];
    for &(id, value) in init_params {
        assert!(arp.set_parameter(id, value, 0, &mut out).is_some());
    }

    let mut log = Vec::new();
    let mut act_idx = 0usize;
    let mut block_start = 0u64;
    let mut b_idx = 0usize;

    while block_start < total_frames {
        let block_len = block_sizes[b_idx % block_sizes.len()].min(total_frames - block_start);
        b_idx += 1;
        let block_end = block_start + block_len;
        let mut cursor = block_start;

        loop {
            let next_act = actions
                .get(act_idx)
                .map(|(f, _)| *f)
                .filter(|&f| f < block_end);
            let next_due = arp.next_deadline().filter(|&f| f < block_end);
            let next_frame = match (next_act, next_due) {
                (Some(a), Some(b)) => a.min(b),
                (Some(a), None) => a,
                (None, Some(b)) => b,
                (None, None) => break,
            };
            cursor = cursor.max(next_frame);

            if arp.next_deadline().is_some_and(|d| d <= cursor) {
                let count = arp.fire_due(cursor, &mut out);
                for &ev in &out[..count] {
                    log.push(TimedEvent::from_event(cursor, ev));
                }
            }
            while let Some(&(f, action)) = actions.get(act_idx) {
                if f > cursor {
                    break;
                }
                match action {
                    ScriptAction::Event(ev) => {
                        let count = arp.handle(ev, cursor, &mut out);
                        for &emitted in &out[..count] {
                            log.push(TimedEvent::from_event(cursor, emitted));
                        }
                    }
                    ScriptAction::SetParam { id, value } => {
                        let count = arp
                            .set_parameter(id, value, cursor, &mut out)
                            .expect("valid parameter");
                        for &emitted in &out[..count] {
                            log.push(TimedEvent::from_event(cursor, emitted));
                        }
                    }
                    ScriptAction::Transport(t) => {
                        arp.apply_host_transport(t);
                    }
                    ScriptAction::Reset => {
                        arp.reset();
                    }
                }
                act_idx += 1;
            }
        }
        block_start = block_end;
    }
    log
}

fn scenario_repeated_pitch_and_sustain_boundary(block_sizes: &[u64]) -> Vec<TimedEvent> {
    // 48 kHz, free-running 8 Hz (6000 frames/step), Up mode, gate = 0.5 (3000 frames).
    // - Frame 0: C4 ch0 vel=80, E4 ch0 vel=90.
    // - Frame 200: repeated C4 ch0 vel=110 (overwrites ch0 C4 slot in place).
    // - Frame 400: cross-channel C4 ch1 vel=120 (newest stamp wins sequence pitch 60).
    // - Frame 800: CC64=127 sustain down (passed through verbatim; does NOT latch).
    // - Frame 8_000: release C4 ch1 -> sequence falls back to still-held C4 ch0 vel=110!
    // - Frame 14_000: release C4 ch0 & E4 ch0 while CC64=127 is still down -> arpeggiator
    //   stops immediately and emits NoteOff for active lane (proving CC64 is a host obligation).
    let actions = [
        (
            0,
            ScriptAction::Event(EventKind::NoteOn {
                channel: 0,
                note: 60,
                velocity: 80,
            }),
        ),
        (
            0,
            ScriptAction::Event(EventKind::NoteOn {
                channel: 0,
                note: 64,
                velocity: 90,
            }),
        ),
        (
            200,
            ScriptAction::Event(EventKind::NoteOn {
                channel: 0,
                note: 60,
                velocity: 110,
            }),
        ),
        (
            400,
            ScriptAction::Event(EventKind::NoteOn {
                channel: 1,
                note: 60,
                velocity: 120,
            }),
        ),
        (
            800,
            ScriptAction::Event(EventKind::ControlChange {
                channel: 0,
                controller: 64,
                value: 127,
            }),
        ),
        (
            8_000,
            ScriptAction::Event(EventKind::NoteOff {
                channel: 1,
                note: 60,
            }),
        ),
        (
            14_000,
            ScriptAction::Event(EventKind::NoteOff {
                channel: 0,
                note: 60,
            }),
        ),
        (
            14_000,
            ScriptAction::Event(EventKind::NoteOff {
                channel: 0,
                note: 64,
            }),
        ),
    ];
    run_script(
        48_000.0,
        8.0,
        0.0,
        &[(3, 0.5)],
        &actions,
        24_000,
        block_sizes,
    )
}

fn scenario_hold_panic_vs_transport_restart(block_sizes: &[u64]) -> Vec<TimedEvent> {
    // Compare `hold = 1` + `AllNotesOff` (emits NoteOff for sounding lane) vs silent `reset()`
    // on host transport restart (emits zero NoteOffs; host must clear downstream voices).
    let actions = [
        (0, ScriptAction::SetParam { id: 4, value: 1.0 }),
        (
            0,
            ScriptAction::Event(EventKind::NoteOn {
                channel: 0,
                note: 60,
                velocity: 100,
            }),
        ),
        (
            100,
            ScriptAction::Event(EventKind::NoteOn {
                channel: 0,
                note: 67,
                velocity: 105,
            }),
        ),
        // Release physical keys at 300; `hold = 1` keeps sequence latched!
        (
            300,
            ScriptAction::Event(EventKind::NoteOff {
                channel: 0,
                note: 60,
            }),
        ),
        (
            300,
            ScriptAction::Event(EventKind::NoteOff {
                channel: 0,
                note: 67,
            }),
        ),
        // Panic via AllNotesOff while step 1 (note 67) is sounding at frame 8_500 -> emits NoteOff(67).
        (8_500, ScriptAction::Event(EventKind::AllNotesOff)),
        // Re-seed chord at 10_000, then host transport restart calls `reset()` at 12_000 while note 60 is sounding.
        (
            10_000,
            ScriptAction::Event(EventKind::NoteOn {
                channel: 0,
                note: 60,
                velocity: 95,
            }),
        ),
        (12_000, ScriptAction::Reset),
        // Re-seed fresh note after transport restart at 13_000.
        (
            13_000,
            ScriptAction::Event(EventKind::NoteOn {
                channel: 0,
                note: 64,
                velocity: 100,
            }),
        ),
    ];
    run_script(
        48_000.0,
        8.0,
        0.0,
        &[(3, 0.5)],
        &actions,
        22_000,
        block_sizes,
    )
}

fn scenario_same_frame_gate_ties(block_sizes: &[u64]) -> Vec<TimedEvent> {
    // 48 kHz, 8 Hz -> exact 6000-frame steps.
    // `gate = 1.0` -> step 0 fires at 1440 with close_at = 7440 == step 1 start (exact same-frame tie!).
    // Verifies `NoteOff(60)` emits strictly BEFORE `NoteOn(64)` at frame 7440, and `NoteOff(64)`
    // emits strictly BEFORE `NoteOn(60)` at frame 13_440.
    // At frame 15_000, switches `gate = 0.01` (clamped to min `0.05` -> 300-frame gate).
    let actions = [
        (
            0,
            ScriptAction::Event(EventKind::NoteOn {
                channel: 0,
                note: 60,
                velocity: 96,
            }),
        ),
        (
            0,
            ScriptAction::Event(EventKind::NoteOn {
                channel: 0,
                note: 64,
                velocity: 104,
            }),
        ),
        (15_000, ScriptAction::SetParam { id: 3, value: 0.01 }),
    ];
    run_script(
        48_000.0,
        8.0,
        0.0,
        &[(3, 1.0)],
        &actions,
        24_000,
        block_sizes,
    )
}

fn scenario_ppq_discontinuity_tempo_rate_and_swing(block_sizes: &[u64]) -> Vec<TimedEvent> {
    // 48 kHz, sync = 1, division = 4 (1/16 = 0.25 beat), tempo = 120 BPM (6000 frames base),
    // swing = 0.5 -> alternating 7500 (even) / 4500 (odd) frames!
    // - Frame 5_000: huge PPQ discontinuity (ppq 0.1 -> 99.75, playing=false) at same tempo 120 BPM.
    //   Because `apply_host_transport` ignores `ppq_position`/`playing`, step 1 still fires at exact 8940!
    // - Frame 10_000: host transport changes tempo 120 -> 150 BPM (base = 4800 frames; odd step = 3600, even = 6000).
    // - Frame 18_000: switch sync = 0, rate = 10.0 Hz (base = 4800 frames), swing = 0.75 (even = 6600, odd = 3000).
    let actions = [
        (
            0,
            ScriptAction::Event(EventKind::NoteOn {
                channel: 0,
                note: 60,
                velocity: 100,
            }),
        ),
        (
            0,
            ScriptAction::Event(EventKind::NoteOn {
                channel: 0,
                note: 67,
                velocity: 100,
            }),
        ),
        (
            5_000,
            ScriptAction::Transport(TransportState {
                valid: true,
                playing: false,
                tempo_bpm: 120.0,
                ppq_position: 99.75,
                bar_start_ppq: 96.0,
                time_sig_num: 4,
                time_sig_den: 4,
            }),
        ),
        (
            10_000,
            ScriptAction::Transport(TransportState {
                valid: true,
                playing: true,
                tempo_bpm: 150.0,
                ppq_position: 100.5,
                bar_start_ppq: 100.0,
                time_sig_num: 4,
                time_sig_den: 4,
            }),
        ),
        (18_000, ScriptAction::SetParam { id: 5, value: 0.0 }),
        (18_000, ScriptAction::SetParam { id: 0, value: 10.0 }),
        (18_000, ScriptAction::SetParam { id: 8, value: 0.75 }),
    ];
    run_script(
        48_000.0,
        8.0,
        0.0,
        &[(3, 0.5), (5, 1.0), (6, 4.0), (7, 120.0), (8, 0.5)],
        &actions,
        36_000,
        block_sizes,
    )
}

fn build_golden_fixture() -> Value {
    json!({
        "schema": "manifold.arp_song_production.v1",
        "sample_rate_hz": 48_000.0,
        "node_vs_host_obligations": {
            "sustain_cc64": "passthrough_only_host_must_latch_or_map_to_hold_param_4",
            "transport_ppq_and_playing": "ignored_by_node_apply_host_transport_reads_tempo_bpm_only_when_sync_enabled",
            "transport_restart_cleanup": "reset_is_silent_host_must_send_all_notes_off_or_note_off_downstream",
            "same_frame_gate_tie_order": "note_off_strictly_before_note_on_in_fire_due",
            "gate_clamp_range": [0.05, 1.0],
            "swing_clamp_range": [0.0, 0.75],
            "swing_formula": "even_step=base*(1+0.5*swing), odd_step=base*(1-0.5*swing)"
        },
        "scenarios": {
            "repeated_pitch_and_sustain_boundary": scenario_repeated_pitch_and_sustain_boundary(&[64])
                .iter()
                .map(TimedEvent::to_json)
                .collect::<Vec<_>>(),
            "hold_panic_vs_transport_restart": scenario_hold_panic_vs_transport_restart(&[64])
                .iter()
                .map(TimedEvent::to_json)
                .collect::<Vec<_>>(),
            "same_frame_gate_ties": scenario_same_frame_gate_ties(&[64])
                .iter()
                .map(TimedEvent::to_json)
                .collect::<Vec<_>>(),
            "ppq_discontinuity_tempo_rate_and_swing": scenario_ppq_discontinuity_tempo_rate_and_swing(&[64])
                .iter()
                .map(TimedEvent::to_json)
                .collect::<Vec<_>>(),
        }
    })
}

#[test]
fn p29_canonical_arp_song_production_fixture_and_block_partition_invariance() {
    let generated = build_golden_fixture();
    let fixture_path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/fixtures/arp_song_production_v1.json"
    );
    let committed: Value = serde_json::from_str(
        &std::fs::read_to_string(fixture_path).expect("read arp_song_production_v1.json"),
    )
    .expect("parse arp_song_production_v1.json");
    assert_eq!(
        generated, committed,
        "live MidiArpeggiator output drifted from committed arp_song_production_v1.json"
    );

    // Verify exact partition invariance across short, nominal, long, and prime block sizes.
    for partition in [
        &[1][..],
        &[16][..],
        &[64][..],
        &[512][..],
        &[13, 37, 128][..],
    ] {
        assert_eq!(
            scenario_repeated_pitch_and_sustain_boundary(&[64]),
            scenario_repeated_pitch_and_sustain_boundary(partition),
            "P29a repeated-pitch/sustain scenario drifted on partition {partition:?}"
        );
        assert_eq!(
            scenario_hold_panic_vs_transport_restart(&[64]),
            scenario_hold_panic_vs_transport_restart(partition),
            "P29a hold/panic/restart scenario drifted on partition {partition:?}"
        );
        assert_eq!(
            scenario_same_frame_gate_ties(&[64]),
            scenario_same_frame_gate_ties(partition),
            "P29b same-frame gate ties drifted on partition {partition:?}"
        );
        assert_eq!(
            scenario_ppq_discontinuity_tempo_rate_and_swing(&[64]),
            scenario_ppq_discontinuity_tempo_rate_and_swing(partition),
            "P29c PPQ/tempo/rate/swing drifted on partition {partition:?}"
        );
    }

    // Explicit semantic assertions directly on live scenario traces:
    // 1. P29a: CC64 passed through verbatim at frame 800; cross-channel C4 ch1 vel=120 wins at
    //    step 0 (1440), then falls back to ch0 vel=110 after ch1 release at 8000, and stops
    //    immediately on NoteOffs at 14_000 despite CC64=127.
    let s1 = scenario_repeated_pitch_and_sustain_boundary(&[64]);
    assert!(
        s1.iter()
            .any(|e| e.frame == 800 && e.kind == "cc" && e.data1 == 64 && e.data2 == 127)
    );
    assert!(s1.iter().any(|e| e.frame == 1440
        && e.kind == "note_on"
        && e.channel == 1
        && e.data1 == 60
        && e.data2 == 120));
    assert!(s1.iter().any(|e| e.frame == 13_440
        && e.kind == "note_on"
        && e.channel == 0
        && e.data1 == 60
        && e.data2 == 110));
    assert!(
        s1.iter()
            .any(|e| e.frame == 14_000 && e.kind == "note_off" && e.channel == 0 && e.data1 == 60)
    );
    assert!(
        !s1.iter().any(|e| e.frame > 14_000),
        "CC64 sustain must not latch notes inside MidiArpeggiator"
    );

    // 2. P29a: AllNotesOff emits NoteOff at 8500; silent reset() at 12_000 emits zero NoteOffs.
    let s2 = scenario_hold_panic_vs_transport_restart(&[64]);
    assert!(
        s2.iter()
            .any(|e| e.frame == 8_500 && e.kind == "note_off" && e.data1 == 67)
    );
    assert!(
        !s2.iter().any(|e| e.frame == 12_000),
        "reset() is silent (host must clear downstream sounding voices on transport restart)"
    );
    assert!(
        s2.iter()
            .any(|e| e.frame == 14_440 && e.kind == "note_on" && e.data1 == 64)
    );

    // 3. P29b: Same-frame gate tie at frame 7440 and 13_440 emits NoteOff strictly before NoteOn,
    //    and gate=0.01 clamps to 0.05 (300 frames at 6000-frame step).
    let s3 = scenario_same_frame_gate_ties(&[64]);
    let at_7440: Vec<&TimedEvent> = s3.iter().filter(|e| e.frame == 7_440).collect();
    assert_eq!(at_7440.len(), 2);
    assert_eq!((at_7440[0].kind, at_7440[0].data1), ("note_off", 60));
    assert_eq!((at_7440[1].kind, at_7440[1].data1), ("note_on", 64));
    let at_13440: Vec<&TimedEvent> = s3.iter().filter(|e| e.frame == 13_440).collect();
    assert_eq!(at_13440.len(), 2);
    assert_eq!((at_13440[0].kind, at_13440[0].data1), ("note_off", 64));
    assert_eq!((at_13440[1].kind, at_13440[1].data1), ("note_on", 60));
    // Step at 19_440 runs with clamped gate=0.05 -> closes at 19_440 + 300 = 19_740.
    assert!(
        s3.iter()
            .any(|e| e.frame == 19_440 && e.kind == "note_on" && e.data1 == 64)
    );
    assert!(
        s3.iter()
            .any(|e| e.frame == 19_740 && e.kind == "note_off" && e.data1 == 64)
    );

    // 4. P29c: PPQ jump at frame 5_000 does NOT move step 1 (still exact 1440 + 7500 = 8940);
    //    tempo change 120 -> 150 BPM at 10_000 changes step 1's odd period to 3600 (next step at 12_540);
    //    rate/swing change at 18_000 applies swing=0.75 (6600 / 3000 alternation).
    let s4 = scenario_ppq_discontinuity_tempo_rate_and_swing(&[64]);
    let note_on_frames: Vec<u64> = s4
        .iter()
        .filter(|e| e.kind == "note_on")
        .map(|e| e.frame)
        .collect();
    // Step 0: 1440 (even, 120 BPM, swing=0.5 -> +7500 -> 8940)
    // Step 1: 8940 (odd, 120 BPM, swing=0.5 -> +4500 -> 13440)
    // Step 2: 13440 (even, 150 BPM, swing=0.5 -> +6000 -> 19440)
    // Step 3: 19440 (odd, sync=0 rate=10Hz base=4800, swing=0.75 -> 4800*(1-0.375)=3000 -> 22440)
    // Step 4: 22440 (even, base=4800, swing=0.75 -> 4800*(1+0.375)=6600 -> 29040)
    // Step 5: 29040 (odd, +3000 -> 32040)
    // Step 6: 32040 (even, +6600 -> 38640 > 36000)
    assert_eq!(
        note_on_frames,
        vec![1440, 8940, 13440, 19440, 22440, 29040, 32040]
    );

    // Compare PPQ discontinuity run against an identical run WITHOUT the frame-5000 PPQ jump:
    // proves byte-for-byte that `ppq_position` and `playing=false` are ignored by the node.
    let no_ppq_jump = run_script(
        48_000.0,
        8.0,
        0.0,
        &[(3, 0.5), (5, 1.0), (6, 4.0), (7, 120.0), (8, 0.5)],
        &[
            (
                0,
                ScriptAction::Event(EventKind::NoteOn {
                    channel: 0,
                    note: 60,
                    velocity: 100,
                }),
            ),
            (
                0,
                ScriptAction::Event(EventKind::NoteOn {
                    channel: 0,
                    note: 67,
                    velocity: 100,
                }),
            ),
            (
                10_000,
                ScriptAction::Transport(TransportState {
                    valid: true,
                    playing: true,
                    tempo_bpm: 150.0,
                    ppq_position: 100.5,
                    bar_start_ppq: 100.0,
                    time_sig_num: 4,
                    time_sig_den: 4,
                }),
            ),
            (18_000, ScriptAction::SetParam { id: 5, value: 0.0 }),
            (18_000, ScriptAction::SetParam { id: 0, value: 10.0 }),
            (18_000, ScriptAction::SetParam { id: 8, value: 0.75 }),
        ],
        36_000,
        &[64],
    );
    assert_eq!(
        s4, no_ppq_jump,
        "PPQ jump and playing=false at constant tempo must produce identical arpeggiator output"
    );
}
