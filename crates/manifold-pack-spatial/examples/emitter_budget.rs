//! Offline scheduler and renderer stress test, no audio hardware required.
//! Run with cargo run --release -p manifold-pack-spatial --example emitter_budget
//! Timing is descriptive only. The scene and audio steps run sequentially
//! here but are measured separately to model an external scene thread.

use manifold_pack_spatial::emitters::*;
use manifold_pack_spatial::{foa_decoder::FoaDecoder, foa_reverb::FoaReverb};
use std::hint::black_box;
use std::time::{Duration, Instant};

const BLOCK: usize = 128;
const RATE: f32 = 48000.;
const VOICES: usize = 64;
const RUNS: usize = 2000;
const WARMUP: usize = 50;

fn report(label: &str, times: &mut [Duration]) {
    times.sort_unstable();
    let at =
        |p: f64| times[(p * (times.len() - 1) as f64).round() as usize].as_secs_f64() * 1000000.;
    let over = |portion: f64| {
        times
            .iter()
            .filter(|d| d.as_secs_f64() > BLOCK as f64 / f64::from(RATE) * portion)
            .count()
    };
    println!(
        "{label} microseconds p50 {:.1} p99 {:.1} p99.9 {:.1} max {:.1} over_25pct {} over_full {}",
        at(0.5),
        at(0.99),
        at(0.999),
        at(1.),
        over(0.25),
        over(1.)
    );
}

fn run(population: usize, moving: bool) {
    let budget = VoiceBudget {
        voices: VOICES,
        reserved: 4,
        rooms: 2,
        hold_frames: 256,
        hysteresis: 0.12,
        fade_frames: 32,
    };
    let mut scene = EmitterPool::new(population, budget).unwrap();
    let ids: Vec<_> = (0..population)
        .map(|i| {
            let source = Emitter {
                asset: i as u64,
                seed: i as u64 * 97,
                policy: VirtualPolicy::Advance,
                start_frame: 0,
                length: 1024,
                loop_start: Some(0),
            };
            scene.insert(source, Pose::default()).unwrap()
        })
        .collect();
    let pcm: [f32; 1024] =
        std::array::from_fn(|i| (std::f32::consts::TAU * i as f32 / 1024.).sin() * 0.02);
    let mut plan = scene.plan();
    let mut renderer = EmitterRenderer::new(budget, 0).unwrap();
    let mut room_a = FoaReverb::new(RATE);
    let mut room_b = FoaReverb::new(RATE);
    let mut decoder = FoaDecoder::new(RATE);
    let mut scene_times = Vec::with_capacity(RUNS);
    let mut audio_times = Vec::with_capacity(RUNS);
    let mut field = [[0.; BLOCK]; 4];
    let mut room_fields = [[[0.; BLOCK]; 4]; 2];
    let mut rooms = [[0.; 4]; 2];
    let mut sum = 0.0f64;
    let mut promotions = 0;
    let mut calls = 0;
    for tick in 0..RUNS + WARMUP {
        let start = Instant::now();
        if moving || tick == 0 {
            let centre = ((tick / 31) * 7919 + tick * 3) % population;
            for (i, &id) in ids.iter().enumerate() {
                let x = i as f32 - centre as f32;
                let pose = Pose {
                    azimuth: x.atan2(8.),
                    distance_m: 1. + x.abs() * 0.1,
                    room: Some(i % 2),
                    send: 0.27,
                    transmission: if (i + tick / 7) % 3 == 0 { 0.09 } else { 1.0 },
                    priority: i % 8191 == 0,
                    ..Pose::default()
                };
                scene.set_pose(id, pose).unwrap();
            }
        }
        let stats = scene
            .schedule(renderer.frame(), tick as u64, &mut plan)
            .unwrap();
        let scene_time = start.elapsed();
        promotions += stats.promoted;
        assert_eq!(stats.selected, VOICES);
        let start = Instant::now();
        renderer.apply(&plan).unwrap();
        for i in 0..BLOCK {
            let direct = renderer
                .render_frame(&mut rooms, |v| {
                    calls += 1;
                    pcm[((v.seed + v.source_frame) & 1023) as usize]
                })
                .unwrap();
            for c in 0..4 {
                field[c][i] = direct[c];
                for room in 0..2 {
                    room_fields[room][c][i] = rooms[room][c];
                }
            }
        }
        for (room, signals) in [&mut room_a, &mut room_b].into_iter().zip(&room_fields) {
            let mut wet = [[0.; BLOCK]; 4];
            room.process_planar(
                signals.each_ref().map(|x| x.as_slice()),
                wet.each_mut().map(|x| x.as_mut_slice()),
            );
            for (bus, reverb) in field.iter_mut().zip(wet) {
                for (x, y) in bus.iter_mut().zip(reverb) {
                    *x += y;
                }
            }
        }
        let mut output = [[0.; BLOCK]; 2];
        decoder.process_planar(
            field.each_ref().map(|x| x.as_slice()),
            output.each_mut().map(|x| x.as_mut_slice()),
            None,
            None,
        );
        let elapsed = black_box(start.elapsed());
        for &x in black_box(&output).as_flattened() {
            sum += f64::from(x).powi(2);
        }
        if tick >= WARMUP {
            scene_times.push(scene_time);
            audio_times.push(elapsed);
        }
    }
    assert!(sum.is_finite() && sum > 0.);
    assert!(calls <= VOICES * (RUNS + WARMUP) * BLOCK);
    println!(
        "emitters {population} moving {moving} slots {VOICES} promotions {promotions} calls {calls} checksum {sum:.5}"
    );
    report("scene", &mut scene_times);
    report("audio", &mut audio_times);
}
fn main() {
    println!(
        "{RUNS} measured blocks after {WARMUP} warmups, {BLOCK} frames at {RATE} Hz, two room fields + stereo decode."
    );
    run(64, false);
    run(10000, false);
    run(10000, true);
}
