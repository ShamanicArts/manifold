use manifold_stream::AudioRingBuffer;
use std::thread;

fn expected_sample(frame: u64, channel: usize) -> f32 {
    let mixed = frame
        .wrapping_mul(0x9E37_79B9_7F4A_7C15)
        .wrapping_add((channel as u64).wrapping_mul(0xD1B5_4A32_D192_ED03));
    let mantissa = (mixed >> 40) as u32;
    (mantissa as f32 / 8_388_608.0) - 1.0
}

#[test]
fn ring_planar_interleaved_and_accounting() {
    let (mut producer, mut consumer) = AudioRingBuffer::new(2, 8);
    let expected_bytes = AudioRingBuffer::allocation_bytes(2, 8);
    assert_eq!(producer.memory_bytes(), expected_bytes);
    assert_eq!(consumer.memory_bytes(), expected_bytes);
    assert_eq!(producer.capacity_frames(), 8);
    assert_eq!(consumer.channels(), 2);

    let left = [0.1f32, 0.2, 0.3, 0.4, 0.5];
    let right = [-0.1f32, -0.2, -0.3, -0.4, -0.5];
    assert_eq!(producer.push_planar(&[&left, &right], 5), 5);
    assert_eq!(producer.free_frames(), 3);
    assert_eq!(consumer.len_frames(), 5);

    let mut out_left = [0.0f32; 7];
    let mut out_right = [0.0f32; 7];
    let read = consumer.pop_planar(&mut [&mut out_left, &mut out_right], 4);
    assert_eq!(read, 4);
    for index in 0..4 {
        assert_eq!(out_left[index].to_bits(), left[index].to_bits());
        assert_eq!(out_right[index].to_bits(), right[index].to_bits());
    }
    assert_eq!(consumer.len_frames(), 1);

    consumer.clear_consumer();
    assert_eq!(consumer.len_frames(), 0);
    assert_eq!(producer.free_frames(), 8);

    let interleaved: Vec<f32> = (0..16).map(|index| index as f32 * 0.25).collect();
    assert_eq!(producer.push_interleaved(&interleaved), 8);
    assert_eq!(producer.push_interleaved(&[0.0; 4]), 0);
    let mut popped = vec![0.0f32; 16];
    assert_eq!(consumer.pop_interleaved(&mut popped), 8);
    for (expected, actual) in interleaved.iter().zip(popped.iter()) {
        assert_eq!(expected.to_bits(), actual.to_bits());
    }

    // Partial push respects available capacity.
    assert_eq!(producer.push_interleaved(&interleaved), 8);
    assert_eq!(producer.free_frames(), 0);
    assert_eq!(producer.push_interleaved(&interleaved), 0);
    assert_eq!(consumer.pop_interleaved(&mut popped[..4]), 2);
    assert_eq!(producer.push_interleaved(&interleaved[..8]), 2);
}

#[test]
fn ring_consumer_advance_is_forward_only_and_bounded_by_write_pos() {
    let (mut producer, mut consumer) = AudioRingBuffer::new(1, 4);

    // Empty ring: advancing even one frame past write_pos is ignored.
    assert_eq!(producer.write_pos(), 0);
    consumer.advance_consumer_to(1);
    assert_eq!(consumer.len_frames(), 0);
    assert_eq!(consumer.published_write_pos(), 0);

    let frames = [10.0f32, 11.0, 12.0, 13.0];
    assert_eq!(producer.push_interleaved(&frames), 4);
    let write_pos = producer.write_pos();
    assert_eq!(write_pos, 4);

    // Backwards targets, targets past write_pos, and targets more than one
    // capacity ahead are ignored.
    consumer.advance_consumer_to(0);
    assert_eq!(consumer.len_frames(), 4);
    consumer.advance_consumer_to(write_pos + 1);
    assert_eq!(consumer.len_frames(), 4);
    consumer.advance_consumer_to(write_pos + 4);
    assert_eq!(consumer.len_frames(), 4);

    consumer.advance_consumer_to(2);
    assert_eq!(consumer.len_frames(), 2);
    // Partially-filled ring: one past write_pos is still rejected.
    consumer.advance_consumer_to(write_pos + 1);
    assert_eq!(consumer.len_frames(), 2);
    consumer.advance_consumer_to(write_pos);
    assert_eq!(consumer.len_frames(), 0);
    assert_eq!(producer.write_pos(), write_pos);

    // Producer keeps advancing monotonically from its published write position.
    assert_eq!(producer.push_interleaved(&frames), 4);
    assert_eq!(producer.write_pos(), write_pos + 4);
}

#[test]
fn ring_multi_thread_stress_one_million_stereo_frames_bit_exact() {
    const TOTAL_FRAMES: u64 = 1_000_000;
    const CHANNELS: usize = 2;

    let (mut producer, mut consumer) = AudioRingBuffer::new(CHANNELS, 1024);

    let producer_thread = thread::spawn(move || {
        let pattern = [1usize, 7, 13, 64, 3, 128, 31, 200];
        let mut frame = 0u64;
        let mut pattern_index = 0usize;
        while frame < TOTAL_FRAMES {
            let want =
                (pattern[pattern_index % pattern.len()] as u64).min(TOTAL_FRAMES - frame) as usize;
            pattern_index += 1;
            let mut chunk = Vec::with_capacity(want * CHANNELS);
            for local_frame in 0..want {
                for channel in 0..CHANNELS {
                    chunk.push(expected_sample(frame + local_frame as u64, channel));
                }
            }
            let mut offset = 0usize;
            while offset < want {
                let pushed = producer.push_interleaved(&chunk[offset * CHANNELS..]);
                if pushed == 0 {
                    thread::yield_now();
                } else {
                    offset += pushed;
                }
            }
            frame += want as u64;
        }
    });

    let consumer_thread = thread::spawn(move || {
        let pattern = [5usize, 19, 2, 64, 111, 1, 33, 257];
        let mut frame = 0u64;
        let mut pattern_index = 0usize;
        let mut mismatches = 0usize;
        while frame < TOTAL_FRAMES {
            let want =
                (pattern[pattern_index % pattern.len()] as u64).min(TOTAL_FRAMES - frame) as usize;
            pattern_index += 1;
            let mut buffer = vec![0.0f32; want * CHANNELS];
            let mut offset = 0usize;
            while offset < want {
                let got = consumer.pop_interleaved(&mut buffer[offset * CHANNELS..]);
                if got == 0 {
                    thread::yield_now();
                    continue;
                }
                for local_frame in 0..got {
                    for channel in 0..CHANNELS {
                        let index = (offset + local_frame) * CHANNELS + channel;
                        let expected =
                            expected_sample(frame + (offset + local_frame) as u64, channel);
                        if buffer[index].to_bits() != expected.to_bits() {
                            mismatches += 1;
                        }
                    }
                }
                offset += got;
            }
            frame += want as u64;
        }
        assert_eq!(mismatches, 0);
        assert_eq!(frame, TOTAL_FRAMES);
        assert_eq!(consumer.len_frames(), 0);
    });

    producer_thread.join().unwrap();
    consumer_thread.join().unwrap();
}
