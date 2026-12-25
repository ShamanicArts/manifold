use manifold_core::events::{EventKind, TimedEvent};
use manifold_io::midi_transport::{
    MidiClockFollower, MidiSyncMode, MidiTransport, PulseStatus, TimedMidiTransport,
};
use manifold_io::{MidiBlockAligner, MidiInputQueue, RawMidiPacket};

fn note_buffer() -> [TimedEvent; 4] {
    [TimedEvent {
        offset: 0,
        node: 0,
        kind: EventKind::AllNotesOff,
    }; 4]
}

fn observation(timestamp_ns: u64, kind: MidiTransport) -> TimedMidiTransport {
    TimedMidiTransport {
        offset: 0,
        timestamp_ns,
        kind,
    }
}

#[test]
fn song_transport_and_keyboard_share_one_input_across_sample_rates_and_block_sizes() {
    for rate in [44100, 48000] {
        for block in [63, 128, 1024] {
            let (mut tx, mut notes, mut timing) = MidiInputQueue::with_transport(1, 32);
            tx.try_push(RawMidiPacket::from_bytes(0, &[0xf2, 4, 0]))
                .unwrap();
            tx.try_push(RawMidiPacket::from_bytes(0, &[0xfa])).unwrap();
            for n in 1..=24 {
                tx.try_push(RawMidiPacket::from_bytes(
                    (n * 500_000_000 + 12) / 24,
                    &[0xf8],
                ))
                .unwrap();
            }
            for bytes in [&[0xfc][..], &[0xfb], &[0x90, 60, 100]] {
                tx.try_push(RawMidiPacket::from_bytes(500_000_000, bytes))
                    .unwrap();
            }
            let mut align = MidiBlockAligner::new(rate, 3);
            let mut stream = Vec::new();
            let mut keys = Vec::new();
            for frame in (0..=(rate / 2) as usize).step_by(block) {
                let start = frame as u64 * 1_000_000_000 / u64::from(rate);
                let mut buf = note_buffer();
                let n = align.drain_into_block(&mut notes, start, block, &mut buf);
                for event in &buf[..n] {
                    keys.push((frame + event.offset, event.kind));
                }
                let mut buf = [TimedMidiTransport::default(); 8];
                let n = align.drain_transport_into_block(&mut timing, start, block, &mut buf);
                for event in &buf[..n] {
                    stream.push((frame + event.offset, *event));
                }
            }
            assert!(timing.is_empty() && notes.is_empty());
            assert_eq!(align.held_note_count(), 1);
            assert_eq!(keys.len(), 1);
            assert_eq!(keys[0].0, (rate / 2) as usize);
            assert!(matches!(
                keys[0].1,
                EventKind::NoteOn {
                    note: 60,
                    velocity: 100,
                    ..
                }
            ));
            assert_eq!(stream.len(), 28);
            assert_eq!(stream[0].1.kind, MidiTransport::SongPosition(4));
            assert_eq!(stream[1].1.kind, MidiTransport::Start);
            for n in 1..=24 {
                let (frame, pulse) = stream[n + 1];
                assert_eq!(pulse.kind, MidiTransport::Clock);
                // Either adjacent sample is a valid nearest point at exact half-frame
                // ties when capture and block timestamps round to integer ns.
                assert!((frame * 48).abs_diff(n * rate as usize) <= 24);
                if n == 24 {
                    assert_eq!(frame, rate as usize / 2);
                }
            }
            assert_eq!(stream[26].1.kind, MidiTransport::Stop);
            assert_eq!(stream[27].1.kind, MidiTransport::Continue);
            let mut follower = MidiClockFollower::new(1, MidiSyncMode::Song);
            for (_, event) in stream {
                follower.observe(1, event).unwrap();
            }
            let state = follower.poll(500_000_000);
            assert!(state.playing);
            assert_eq!(state.ppq_position(), 1.0);
            assert!((state.tempo_bpm.unwrap() - 120.0).abs() < 1e-5);
        }
    }
}

#[test]
fn future_clock_and_lane_overflow_never_starve_notes() {
    let (mut tx, mut notes, mut timing) = MidiInputQueue::with_transport(1, 1);
    tx.try_push(RawMidiPacket::from_bytes(1_000_000_000, &[0xf8]))
        .unwrap();
    assert!(
        tx.try_push(RawMidiPacket::from_bytes(1_001_000_000, &[0xfc]))
            .is_err()
    );
    tx.try_push(RawMidiPacket::from_bytes(1_000_000, &[0x90, 51, 100]))
        .unwrap();
    assert_eq!(timing.dropped(), 1);
    assert_eq!(notes.dropped(), 0);
    let mut note_align = MidiBlockAligner::new(48000, 7);
    let mut time_align = MidiBlockAligner::new(48000, 7).with_clock_offset_ns(2_000_000);
    let mut channels = note_buffer();
    let mut clocks = [TimedMidiTransport::default(); 1];
    assert_eq!(
        time_align.drain_transport_into_block(&mut timing, 0, 128, &mut clocks),
        0
    );
    assert_eq!(
        note_align.drain_into_block(&mut notes, 0, 128, &mut channels),
        1
    );
    assert_eq!(channels[0].offset, 48);
    assert_eq!(
        time_align.drain_transport_into_block(&mut timing, 1_000_000_000, 128, &mut clocks),
        1
    );
    assert_eq!(clocks[0].offset, 96);
    assert_eq!(clocks[0].timestamp_ns, 1_000_000_000);

    let (mut tx, mut legacy) = MidiInputQueue::new(2);
    tx.try_push(RawMidiPacket::from_bytes(5_000_000_000, &[0xf8]))
        .unwrap();
    tx.try_push(RawMidiPacket::from_bytes(1_000_000, &[0x80, 51, 0]))
        .unwrap();
    assert_eq!(
        note_align.drain_into_block(&mut legacy, 0, 128, &mut channels),
        1
    );
    assert_eq!(note_align.held_note_count(), 0);
}

#[test]
fn malformed_messages_are_ignored_and_song_positions_keep_all_fourteen_bits() {
    let (mut tx, notes, timing) = MidiInputQueue::with_transport(2, 2);
    for bytes in [
        &[0xf2, 1][..],
        &[0xf8, 0],
        &[0xfc, 0],
        &[0xf2, 128, 0],
        &[0xf2, 0, 128],
        &[0xfe],
        &[0xf0],
    ] {
        let packet = RawMidiPacket::from_bytes(0, bytes);
        assert_eq!(MidiTransport::decode(packet), None);
        tx.try_push(packet).unwrap();
    }
    assert!(notes.is_empty() && timing.is_empty());
    assert_eq!(
        MidiTransport::decode(RawMidiPacket::from_bytes(0, &[0xf2, 127, 127])),
        Some(MidiTransport::SongPosition(16383))
    );
}

#[test]
fn clock_alone_trains_tempo_and_only_song_receivers_honor_the_pointer() {
    for mode in [MidiSyncMode::Song, MidiSyncMode::Pattern] {
        let mut follower = MidiClockFollower::new(1, mode);
        for i in 0..25 {
            let state = follower
                .observe(1, observation(i * 20_000_000, MidiTransport::Clock))
                .unwrap();
            assert!(!state.playing);
            assert_eq!(state.clocks, 0);
        }
        assert_eq!(follower.poll(480_000_000).tempo_bpm, Some(125.0));
        follower
            .observe(1, observation(481_000_000, MidiTransport::SongPosition(4)))
            .unwrap();
        let state = follower
            .observe(1, observation(481_000_000, MidiTransport::Continue))
            .unwrap();
        assert_eq!(
            state.clocks,
            if mode == MidiSyncMode::Song { 24 } else { 0 }
        );
        let state = follower
            .observe(1, observation(482_000_000, MidiTransport::Start))
            .unwrap();
        assert_eq!(state.clocks, 0);
        follower
            .observe(1, observation(490_000_000, MidiTransport::Stop))
            .unwrap();
        let state = follower
            .observe(1, observation(500_000_000, MidiTransport::Clock))
            .unwrap();
        assert!(!state.playing);
        assert_eq!(state.clocks, 0);
    }
}

#[test]
fn jitter_one_missing_tick_duplicates_loss_and_source_replacement() {
    let mut follower = MidiClockFollower::new(3, MidiSyncMode::Song);
    let stamp = |tick: u64| {
        (tick * 1000 + if tick.is_multiple_of(2) { 96 } else { 0 }) * 1_000_000_000 / 48000
    };
    follower
        .observe(3, observation(0, MidiTransport::Start))
        .unwrap();
    for tick in 1..=50 {
        if tick == 32 {
            continue;
        }
        let event = observation(stamp(tick), MidiTransport::Clock);
        let state = follower.observe(3, event).unwrap();
        assert_eq!(state.clocks, tick);
        if tick == 25 {
            assert!((state.tempo_bpm.unwrap() - 120.0).abs() < 1e-5);
        }
        if tick == 33 {
            assert_eq!(state.status, PulseStatus::Holdover);
            assert_eq!(state.inferred_clocks, 1);
            assert_eq!(follower.observe(3, event).unwrap(), state);
        }
    }
    assert_eq!(follower.poll(stamp(52)).status, PulseStatus::Holdover);
    assert_eq!(follower.poll(stamp(53)).status, PulseStatus::Lost);
    for kind in [MidiTransport::Clock, MidiTransport::Continue] {
        assert!(
            !follower
                .observe(3, observation(stamp(54), kind))
                .unwrap()
                .playing
        );
    }
    follower
        .observe(3, observation(stamp(55), MidiTransport::SongPosition(4)))
        .unwrap();
    assert!(
        follower
            .observe(3, observation(stamp(55), MidiTransport::Continue))
            .unwrap()
            .playing
    );
    assert!(follower.replace_source(4));
    assert!(!follower.replace_source(3));
    assert!(
        follower
            .observe(3, observation(stamp(56), MidiTransport::Continue))
            .is_none()
    );
    let state = follower
        .observe(4, observation(0, MidiTransport::Clock))
        .unwrap();
    assert!(!state.playing);
    assert_eq!(state.clocks, 0);
    assert!(state.tempo_bpm.is_none());
}
