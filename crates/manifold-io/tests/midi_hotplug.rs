use manifold_core::events::{EventKind, TimedEvent};
use manifold_io::{
    ClockOffsetEstimator, MAX_DEVICE_DISCONNECT_EVENTS, MidiBlockAligner, MidiHotPlugEvent,
    MidiInputQueue, MidiIoBackend, MidiIoError, MidiPortInfo, MidiPortRegistry, RawMidiPacket,
};

fn empty_event() -> TimedEvent {
    TimedEvent {
        offset: 0,
        node: 0,
        kind: EventKind::AllNotesOff,
    }
}

fn frame_to_ns(frame: u64, sample_rate: u32) -> u64 {
    (frame as u128 * 1_000_000_000u128 / sample_rate as u128) as u64
}

#[test]
fn aligns_sub_block_timestamps_with_clock_offset_and_defers_future_packets() {
    let sample_rate = 48_000u32;
    let block_frames = 128usize;
    let base_host_ns = 10_000_000_000u64;
    let offset_ns = 12_345_678i64; // host time = hardware time + offset
    let offsets = [0usize, 1, 17, 63, 64, 127];
    let blocks = 12usize;

    let (mut producer, mut consumer) = MidiInputQueue::new(256);
    let mut aligner = MidiBlockAligner::new(sample_rate, 42).with_clock_offset_ns(offset_ns);
    assert_eq!(aligner.clock_offset_ns(), offset_ns);

    let mut expected = Vec::new();
    for block in 0..blocks {
        let block_start = base_host_ns + frame_to_ns((block * block_frames) as u64, sample_rate);
        for (index, &offset) in offsets.iter().enumerate() {
            let host_event_ns = block_start + frame_to_ns(offset as u64, sample_rate);
            let hardware_event_ns = host_event_ns as i128 - offset_ns as i128;
            let channel = (block % 16) as u8;
            let packet = RawMidiPacket::from_bytes(
                hardware_event_ns as u64,
                &[0xB0 | channel, index as u8, block as u8],
            );
            producer.try_push(packet).unwrap();
            expected.push((block, offset, channel, index as u8));
        }
    }
    let total_packets = expected.len();

    let mut drained_total = 0usize;
    let mut cursor = 0usize;
    for block in 0..blocks {
        let block_start = base_host_ns + frame_to_ns((block * block_frames) as u64, sample_rate);
        let mut out = [empty_event(); 16];
        let written = aligner.drain_into_block(&mut consumer, block_start, block_frames, &mut out);
        assert_eq!(written, offsets.len());
        for index in 0..written {
            let (expected_block, expected_offset, expected_channel, expected_controller) =
                expected[cursor + index];
            assert_eq!(expected_block, block);
            let event = out[index];
            assert_eq!(event.node, 42);
            assert!(
                event.offset.abs_diff(expected_offset) <= 1,
                "block {block} event {index}: got offset {} expected {expected_offset}",
                event.offset
            );
            assert_eq!(event.offset, expected_offset);
            assert_eq!(
                event.kind,
                EventKind::ControlChange {
                    channel: expected_channel,
                    controller: expected_controller,
                    value: block as u8,
                }
            );
        }
        cursor += written;
        drained_total += written;
        assert_eq!(consumer.len(), total_packets - drained_total);
    }
    assert_eq!(drained_total, total_packets);
    assert!(consumer.is_empty());
}

#[test]
fn late_packets_clamp_to_zero_and_queue_cursors_never_rewind() {
    let sample_rate = 48_000u32;
    let block_frames = 128usize;
    let base_host_ns = 5_000_000_000u64;
    let (mut producer, mut consumer) = MidiInputQueue::new(2);
    let mut aligner = MidiBlockAligner::new(sample_rate, 7);
    assert_eq!(producer.capacity(), 2);

    let late_host_ns = base_host_ns - frame_to_ns(9, sample_rate);
    producer
        .try_push(RawMidiPacket::from_bytes(late_host_ns, &[0x90, 60, 100]))
        .unwrap();
    let second =
        RawMidiPacket::from_bytes(base_host_ns + frame_to_ns(40, sample_rate), &[0x80, 60, 0]);
    producer.try_push(second).unwrap();
    assert!(producer.is_full());
    assert_eq!(producer.try_push(second).unwrap_err(), second);

    let mut out = [empty_event(); 4];
    let written = aligner.drain_into_block(&mut consumer, base_host_ns, block_frames, &mut out);
    assert_eq!(written, 2);
    assert_eq!(out[0].offset, 0);
    assert_eq!(
        out[0].kind,
        EventKind::NoteOn {
            channel: 0,
            note: 60,
            velocity: 100,
        }
    );
    assert_eq!(out[1].offset, 40);
    assert_eq!(
        out[1].kind,
        EventKind::NoteOff {
            channel: 0,
            note: 60,
        }
    );
    assert!(producer.is_empty());
    // Freed slot is reused by advancing the monotonic tail cursor.
    producer.try_push(second).unwrap();
    assert_eq!(consumer.len(), 1);
    let peeked = consumer.try_peek().unwrap();
    assert_eq!(peeked, second);
    assert_eq!(consumer.try_peek().unwrap(), second);
    assert_eq!(consumer.try_pop().unwrap(), second);
    assert!(consumer.try_peek().is_none());
}

#[test]
fn decodes_channel_voice_messages_and_tracks_note_ownership() {
    let sample_rate = 48_000u32;
    let block_frames = 128usize;
    let base = 1_000_000_000u64;
    let (mut producer, mut consumer) = MidiInputQueue::new(32);
    let mut aligner = MidiBlockAligner::new(sample_rate, 11);

    let packets = [
        RawMidiPacket::from_bytes(base + frame_to_ns(0, sample_rate), &[0x90, 60, 110]),
        RawMidiPacket::from_bytes(base + frame_to_ns(1, sample_rate), &[0xA0, 60, 77]),
        RawMidiPacket::from_bytes(base + frame_to_ns(2, sample_rate), &[0xB0, 7, 99]),
        RawMidiPacket::from_bytes(base + frame_to_ns(3, sample_rate), &[0xE0, 0x00, 0x40]),
        RawMidiPacket::from_bytes(base + frame_to_ns(4, sample_rate), &[0xD0, 55]),
        RawMidiPacket::from_bytes(base + frame_to_ns(5, sample_rate), &[0x90, 60, 0]),
        RawMidiPacket::from_bytes(base + frame_to_ns(6, sample_rate), &[0x80, 61, 0]),
        RawMidiPacket::from_bytes(base + frame_to_ns(7, sample_rate), &[0x90, 62, 90]),
        RawMidiPacket::from_bytes(base + frame_to_ns(8, sample_rate), &[0x80, 62, 0]),
        RawMidiPacket::from_bytes(base + frame_to_ns(9, sample_rate), &[0x90]), // malformed len 1
        RawMidiPacket::from_bytes(base + frame_to_ns(10, sample_rate), &[0x90, 60]), // malformed len 2
        RawMidiPacket::from_bytes(base + frame_to_ns(11, sample_rate), &[0x80, 62]), // malformed len 2
    ];
    for packet in packets {
        producer.try_push(packet).unwrap();
    }

    let mut out = [empty_event(); 16];
    let written = aligner.drain_into_block(&mut consumer, base, block_frames, &mut out);
    assert_eq!(written, 9);
    assert_eq!(
        out[0].kind,
        EventKind::NoteOn {
            channel: 0,
            note: 60,
            velocity: 110,
        }
    );
    assert_eq!(
        out[1].kind,
        EventKind::PolyPressure {
            channel: 0,
            note: 60,
            pressure: 77,
        }
    );
    assert_eq!(
        out[2].kind,
        EventKind::ControlChange {
            channel: 0,
            controller: 7,
            value: 99,
        }
    );
    assert_eq!(
        out[3].kind,
        EventKind::PitchBend {
            channel: 0,
            value: 8192,
        }
    );
    assert_eq!(
        out[4].kind,
        EventKind::ChannelPressure {
            channel: 0,
            pressure: 55,
        }
    );
    assert_eq!(
        out[5].kind,
        EventKind::NoteOff {
            channel: 0,
            note: 60,
        }
    );
    assert_eq!(
        out[6].kind,
        EventKind::NoteOff {
            channel: 0,
            note: 61,
        }
    );
    assert_eq!(
        out[7].kind,
        EventKind::NoteOn {
            channel: 0,
            note: 62,
            velocity: 90,
        }
    );
    assert_eq!(
        out[8].kind,
        EventKind::NoteOff {
            channel: 0,
            note: 62,
        }
    );
    assert_eq!(aligner.held_note_count(), 0);
    assert_eq!(aligner.sustain_held(), 0);
    assert!(consumer.is_empty());
}

#[test]
fn hot_plug_disconnect_releases_every_held_note_and_sustain_pedal() {
    let sample_rate = 48_000u32;
    let block_frames = 128usize;
    let base = 2_000_000_000u64;
    let (mut producer, mut consumer) = MidiInputQueue::new(32);
    let mut aligner = MidiBlockAligner::new(sample_rate, 99);

    for (index, note) in (60..66u8).enumerate() {
        let timestamp = base + frame_to_ns(index as u64, sample_rate);
        producer
            .try_push(RawMidiPacket::from_bytes(timestamp, &[0x90, note, 100]))
            .unwrap();
    }
    producer
        .try_push(RawMidiPacket::from_bytes(
            base + frame_to_ns(7, sample_rate),
            &[0xB0, 64, 127],
        ))
        .unwrap();
    // A note that is already released before unplug must not be emitted again.
    producer
        .try_push(RawMidiPacket::from_bytes(
            base + frame_to_ns(8, sample_rate),
            &[0x90, 70, 80],
        ))
        .unwrap();
    producer
        .try_push(RawMidiPacket::from_bytes(
            base + frame_to_ns(9, sample_rate),
            &[0x80, 70, 0],
        ))
        .unwrap();

    let mut out = [empty_event(); 16];
    let drained = aligner.drain_into_block(&mut consumer, base, block_frames, &mut out);
    assert_eq!(drained, 9);
    assert_eq!(aligner.held_note_count(), 6);
    assert_eq!(aligner.sustain_held(), 1);

    let mut released = vec![empty_event(); MAX_DEVICE_DISCONNECT_EVENTS];
    let count = aligner.on_device_disconnected(&mut released);
    assert_eq!(count, 7);
    let notes: Vec<u8> = released[..count]
        .iter()
        .filter_map(|event| match event.kind {
            EventKind::NoteOff { channel: 0, note } => Some(note),
            _ => None,
        })
        .collect();
    assert_eq!(notes, vec![60, 61, 62, 63, 64, 65]);
    assert!(released[..count].iter().all(|event| {
        event.offset == 0
            && event.node == 99
            && matches!(
                event.kind,
                EventKind::NoteOff { .. } | EventKind::ControlChange { .. }
            )
    }));
    assert!(released[..count].iter().any(|event| {
        event.kind
            == EventKind::ControlChange {
                channel: 0,
                controller: 64,
                value: 0,
            }
    }));
    assert_eq!(aligner.held_note_count(), 0);
    assert_eq!(aligner.sustain_held(), 0);
    assert_eq!(aligner.on_device_disconnected(&mut released), 0);
}

#[test]
fn midi_port_registry_connect_disconnect_and_hotplug_events() {
    let port = MidiPortInfo {
        id: "hw-in".to_string(),
        name: "Hardware MIDI In".to_string(),
        is_input: true,
        connected: false,
    };
    let mut registry = MidiPortRegistry::with_ports(vec![port]);
    registry.connect_port("hw-in").unwrap();
    assert_eq!(
        registry.connect_port("hw-in").unwrap_err(),
        MidiIoError::AlreadyConnected("hw-in".to_string())
    );
    assert!(registry.enumerate_ports().unwrap()[0].connected);
    registry.disconnect_port("hw-in").unwrap();
    assert_eq!(
        registry.disconnect_port("hw-in").unwrap_err(),
        MidiIoError::NotConnected("hw-in".to_string())
    );
    assert_eq!(
        registry.connect_port("missing").unwrap_err(),
        MidiIoError::PortNotFound("missing".to_string())
    );

    registry.hot_plug_port(MidiPortInfo {
        id: "hw-out".to_string(),
        name: "Hardware MIDI Out".to_string(),
        is_input: false,
        connected: true,
    });
    registry.remove_port("hw-out").unwrap();
    let mut events = Vec::new();
    let count = registry.drain_hotplug_events(&mut events);
    assert_eq!(count, 2);
    assert!(matches!(
        events[0],
        MidiHotPlugEvent::PortConnected(ref info) if info.id == "hw-out" && !info.connected
    ));
    assert!(matches!(
        events[1],
        MidiHotPlugEvent::PortDisconnected(ref info) if info.id == "hw-out" && !info.connected
    ));
    assert_eq!(registry.drain_hotplug_events(&mut events), 0);
}

#[test]
fn smoothed_clock_estimator_converges_to_offset_anchor() {
    let raw_offset = 1_000_000i64;
    let mut estimator = ClockOffsetEstimator::new(0);
    let first_hw = 5_000u64;
    estimator.observe(first_hw, first_hw + raw_offset as u64);
    assert_eq!(estimator.offset_ns(), raw_offset);
    assert_eq!(estimator.anchors(), 1);

    estimator.set_offset_ns(0);
    for step in 0..40u64 {
        let hw = 1_000_000 + step * 16_667;
        estimator.observe(hw, hw + raw_offset as u64);
    }
    assert!(estimator.anchors() == 40);
    assert!((estimator.offset_ns() - raw_offset).abs() <= 1_000);
}

#[test]
fn clock_offset_estimator_preserves_precision_on_epoch_sized_timestamps() {
    let epoch_ns = 1_798_000_000_000_000_000u64;
    let offset_ns = 12_345_678i64;
    let mut estimator = ClockOffsetEstimator::new(0);
    estimator.observe(epoch_ns, epoch_ns + offset_ns as u64);
    assert_eq!(estimator.offset_ns_i128(), offset_ns as i128);
    assert_eq!(estimator.offset_ns(), offset_ns);

    let sample_rate = 48_000u32;
    let block_frames = 128usize;
    let mut aligner = MidiBlockAligner::new(sample_rate, 21);
    let anchor_host = epoch_ns;
    let anchor_hardware = (anchor_host as i128 - offset_ns as i128) as u64;
    aligner.calibrate_clock(anchor_hardware, anchor_host);
    assert_eq!(aligner.clock_offset_ns(), offset_ns);

    let block_start_host = epoch_ns + 1_000_000_000;
    let (mut producer, mut consumer) = MidiInputQueue::new(16);
    let offsets = [0usize, 1, 37, 127];
    for (index, &offset) in offsets.iter().enumerate() {
        let host_event = block_start_host + frame_to_ns(offset as u64, sample_rate);
        let hardware_event = (host_event as i128 - offset_ns as i128) as u64;
        producer
            .try_push(RawMidiPacket::from_bytes(
                hardware_event,
                &[0xB0, index as u8, offset as u8],
            ))
            .unwrap();
    }
    let mut out = [empty_event(); 8];
    let written = aligner.drain_into_block(&mut consumer, block_start_host, block_frames, &mut out);
    assert_eq!(written, offsets.len());
    for (index, &offset) in offsets.iter().enumerate() {
        assert_eq!(out[index].offset, offset);
        assert_eq!(
            out[index].kind,
            EventKind::ControlChange {
                channel: 0,
                controller: index as u8,
                value: offset as u8,
            }
        );
    }
}

#[test]
fn zero_block_frames_drains_nothing_and_keeps_packet_queued() {
    let sample_rate = 48_000u32;
    let (mut producer, mut consumer) = MidiInputQueue::new(8);
    let mut aligner = MidiBlockAligner::new(sample_rate, 5);
    let timestamp = 1_000_000u64;
    producer
        .try_push(RawMidiPacket::from_bytes(timestamp, &[0x90, 60, 100]))
        .unwrap();

    let mut out = [empty_event(); 4];
    assert_eq!(
        aligner.drain_into_block(&mut consumer, timestamp, 0, &mut out),
        0
    );
    assert_eq!(consumer.len(), 1);
    assert_eq!(aligner.held_note_count(), 0);

    let written = aligner.drain_into_block(&mut consumer, timestamp, 128, &mut out);
    assert_eq!(written, 1);
    assert_eq!(out[0].offset, 0);
    assert_eq!(
        out[0].kind,
        EventKind::NoteOn {
            channel: 0,
            note: 60,
            velocity: 100,
        }
    );
    assert_eq!(aligner.held_note_count(), 1);
}

#[test]
fn all_notes_off_and_all_sound_off_clear_ownership_and_controllers() {
    let sample_rate = 48_000u32;
    let block_frames = 128usize;
    let base = 1_000_000_000u64;
    let (mut producer, mut consumer) = MidiInputQueue::new(16);
    let mut aligner = MidiBlockAligner::new(sample_rate, 3);

    let packets = [
        (0u64, [0x90, 60, 100]), // ch0 note
        (1, [0xB0, 64, 127]),    // ch0 sustain on
        (2, [0xB0, 123, 0]),     // ch0 All Notes Off, sustain preserved
        (3, [0x91, 62, 100]),    // ch1 note
        (4, [0xB1, 64, 127]),    // ch1 sustain on
        (5, [0xB1, 120, 0]),     // ch1 All Sound Off, clears sustain
        (6, [0x92, 64, 100]),    // ch2 note
        (7, [0xB2, 64, 127]),    // ch2 sustain on
        (8, [0xB2, 121, 0]),     // ch2 Reset All Controllers, note remains
    ];
    for (index, bytes) in packets {
        let timestamp = base + frame_to_ns(index, sample_rate);
        producer
            .try_push(RawMidiPacket::from_bytes(timestamp, &bytes))
            .unwrap();
    }

    let mut out = [empty_event(); 16];
    let written = aligner.drain_into_block(&mut consumer, base, block_frames, &mut out);
    assert_eq!(written, packets.len());
    assert_eq!(aligner.sustain_held(), 1 << 0);
    assert_eq!(aligner.held_note_count(), 1);

    let mut released = vec![empty_event(); MAX_DEVICE_DISCONNECT_EVENTS];
    let count = aligner.on_device_disconnected(&mut released);
    assert_eq!(count, 2);
    assert!(released[..count].iter().any(|event| {
        event.kind
            == EventKind::NoteOff {
                channel: 2,
                note: 64,
            }
    }));
    assert!(released[..count].iter().any(|event| {
        event.kind
            == EventKind::ControlChange {
                channel: 0,
                controller: 64,
                value: 0,
            }
    }));
    assert_eq!(aligner.held_note_count(), 0);
    assert_eq!(aligner.sustain_held(), 0);
    assert_eq!(aligner.on_device_disconnected(&mut released), 0);
}

#[test]
fn corrupted_far_future_timestamp_does_not_head_of_line_block_valid_packets() {
    let sample_rate = 48_000u32;
    let block_frames = 128usize;
    let base = 10_000_000_000u64;
    let (mut producer, mut consumer) = MidiInputQueue::new(16);
    let mut aligner = MidiBlockAligner::new(sample_rate, 17);

    // Corrupted u64::MAX timestamp at head of queue, followed by a valid
    // packet inside the current block, followed by a legitimate next-block packet.
    producer
        .try_push(RawMidiPacket::from_bytes(u64::MAX, &[0x90, 60, 100]))
        .unwrap();
    producer
        .try_push(RawMidiPacket::from_bytes(
            base + frame_to_ns(19, sample_rate),
            &[0x90, 64, 110],
        ))
        .unwrap();
    producer
        .try_push(RawMidiPacket::from_bytes(
            base + frame_to_ns(140, sample_rate),
            &[0x80, 64, 0],
        ))
        .unwrap();

    let mut out = [empty_event(); 8];
    let written = aligner.drain_into_block(&mut consumer, base, block_frames, &mut out);
    assert_eq!(written, 1);
    assert_eq!(out[0].offset, 19);
    assert_eq!(
        out[0].kind,
        EventKind::NoteOn {
            channel: 0,
            note: 64,
            velocity: 110,
        }
    );
    // The corrupted NoteOn 60 must have been dropped rather than held.
    assert_eq!(aligner.held_note_count(), 1);
    // The legitimate near-future packet remains deferred for the next block.
    assert_eq!(consumer.len(), 1);

    let next_base = base + frame_to_ns(block_frames as u64, sample_rate);
    let written_next = aligner.drain_into_block(&mut consumer, next_base, block_frames, &mut out);
    assert_eq!(written_next, 1);
    assert_eq!(out[0].offset, 12);
    assert_eq!(
        out[0].kind,
        EventKind::NoteOff {
            channel: 0,
            note: 64,
        }
    );
    assert_eq!(aligner.held_note_count(), 0);
    assert!(consumer.is_empty());
}

#[test]
fn rejects_midi_channel_messages_with_high_bit_data_bytes() {
    let sample_rate = 48_000u32;
    let block_frames = 128usize;
    let base = 2_000_000_000u64;
    let (mut producer, mut consumer) = MidiInputQueue::new(16);
    let mut aligner = MidiBlockAligner::new(sample_rate, 23);

    let bad_packets: [&[u8]; 6] = [
        &[0x90, 0xFE, 0xFF],
        &[0x80, 0x80, 0x00],
        &[0xA0, 60, 0x80],
        &[0xB0, 0x80, 64],
        &[0xD0, 0x81],
        &[0xE0, 0x00, 0x80],
    ];
    for (idx, bytes) in bad_packets.iter().enumerate() {
        producer
            .try_push(RawMidiPacket::from_bytes(
                base + frame_to_ns(idx as u64, sample_rate),
                bytes,
            ))
            .unwrap();
    }
    producer
        .try_push(RawMidiPacket::from_bytes(
            base + frame_to_ns(10, sample_rate),
            &[0x90, 60, 96],
        ))
        .unwrap();

    let mut out = [empty_event(); 16];
    let written = aligner.drain_into_block(&mut consumer, base, block_frames, &mut out);
    assert_eq!(written, 1);
    assert_eq!(out[0].offset, 10);
    assert_eq!(
        out[0].kind,
        EventKind::NoteOn {
            channel: 0,
            note: 60,
            velocity: 96,
        }
    );
    assert_eq!(aligner.held_note_count(), 1);
    assert!(consumer.is_empty());
}
