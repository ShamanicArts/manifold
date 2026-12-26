// S11. Render Dovetail's original mono strikes, isolated onsets, chirped
// sustained beds, and linked stereo signals through Manifold's own stream worker.
use manifold_node::TempoMap;
use manifold_stream::{
    PageConfig, PagedWarp, StreamIoConfig, StreamIoWorker, StreamWriteBackend, WarpMap, WarpMarker,
    WarpMode, WarpRead, WavReader, WavSampleFormat, WavWriter,
};
use std::f64::consts::TAU;
use std::time::{Duration, Instant};

const RATE: u32 = 24000;
const OUTPUT: usize = 24000;
struct Body {
    name: &'static str,
    pitch: f64,
    tone: &'static [(f64, f64, f64)],
    bend: f64,
    noise: f64,
    marks: &'static [(u64, u64, f64)],
    seed: u32,
}

fn original(body: &Body) -> Vec<f32> {
    let len = body.marks.last().unwrap().0 as usize;
    let mut pcm = vec![0f32; len];
    let mut rng = body.seed;
    for &(source, _, velocity) in &body.marks[..body.marks.len() - 1] {
        let mut last = 0.;
        for (i, x) in pcm[source as usize..].iter_mut().enumerate() {
            let t = i as f64 / f64::from(RATE);
            let phase = TAU * body.pitch * (t + body.bend * (1. - (-100. * t).exp()));
            let ring: f64 = body
                .tone
                .iter()
                .map(|&(ratio, level, decay)| level * (phase * ratio).sin() * (-t * decay).exp())
                .sum();
            rng = rng.wrapping_mul(1664525).wrapping_add(1013904223);
            let random = f64::from(rng) / 2147483648. - 1.;
            let attack = body.noise * (random - 0.72 * last) * (-t * 490.).exp();
            last = random;
            *x += ((ring + attack) * velocity * (i as f64 / 8.).min(1.)) as f32;
        }
    }
    pcm
}

// Compare the original Dovetail renders with an intentionally short guard
// and a full mapped-rate control. All paths consume the same source files.
const MODES: [&str; 4] = ["stretch", "locked", "narrow", "mapped"];
fn wav(name: &str, channels: &[Vec<f32>], scale: f32) {
    let mut out =
        WavWriter::create(name, RATE, channels.len() as u16, WavSampleFormat::Float32).unwrap();
    let mut samples = Vec::new();
    for frame in 0..channels[0].len() {
        for ch in channels {
            assert!(ch[frame].is_finite());
            samples.push(ch[frame] * scale);
        }
    }
    out.write_interleaved(&samples).unwrap();
    out.finalize().unwrap();
}

fn bake(
    source: &str,
    channels: usize,
    map: &WarpMap,
    attacks: &[u64],
    setting: &str,
) -> Vec<Vec<f32>> {
    let tempo = TempoMap::constant(180., 4, 4).unwrap();
    let worker = StreamIoWorker::new(StreamIoConfig {
        chunk_frames: 509,
        poll_interval_ms: 1,
        ..StreamIoConfig::default()
    })
    .unwrap();
    let mut pages = worker
        .register_paged(
            WavReader::open(source).unwrap(),
            PageConfig {
                pages: 9,
                pinned_attack_frames: 64,
            },
        )
        .unwrap();
    let mut warp = PagedWarp::new(channels, f64::from(RATE), 511).unwrap();
    let mode = match setting {
        "stretch" => WarpMode::Wsola,
        "mapped" => WarpMode::Varispeed,
        "narrow" | "locked" => {
            let (radius, fade) = if setting == "locked" {
                (896, 312)
            } else {
                (96, 64)
            };
            warp = warp
                .with_transients(attacks.to_vec(), radius, fade)
                .unwrap();
            WarpMode::Wsola
        }
        _ => unreachable!(),
    };
    let mut output = vec![vec![0.; OUTPUT]; channels];
    let mut first = 0;
    let mut processing = Duration::ZERO;
    for frames in [1usize, 17, 32, 63, 128, 511].into_iter().cycle() {
        if first == OUTPUT {
            break;
        }
        let frames = frames.min(OUTPUT - first);
        let span = tempo.span_for_block(first as u64, frames, f64::from(RATE), None);
        let deadline = Instant::now() + Duration::from_secs(8);
        while !warp.prefetch(&mut pages, frames, &span, map, mode).unwrap() {
            assert!(
                Instant::now() < deadline,
                "timeout reading {source} at {first}"
            );
            std::thread::sleep(Duration::from_millis(1));
        }
        let mut slices: Vec<_> = output.iter_mut().map(|x| &mut x[first..]).collect();
        let start = Instant::now();
        let report = warp
            .process_block(&mut pages, &mut slices, frames, &span, map, mode)
            .unwrap();
        processing += start.elapsed();
        assert_eq!(report, WarpRead::default());
        first += frames;
    }
    assert_eq!(pages.read_errors(), 0);
    eprintln!(
        "{source} {setting}: {} microseconds in process_block",
        processing.as_micros()
    );
    output
}
fn render(label: &str, channels: Vec<Vec<f32>>, marks: &[(u64, u64, f64)], is_body: bool) {
    let path = format!("{label}.wav");
    let total = marks.last().unwrap().0;
    let map = WarpMap::new(
        marks
            .iter()
            .map(|&(source, output, _)| WarpMarker {
                beat: output as f64 / 8000.,
                source_frame: source as f64,
            })
            .collect(),
        total,
    )
    .unwrap();
    let attacks: Vec<_> = marks
        .iter()
        .take(marks.len() - 1)
        .filter(|m| m.2 > 0.)
        .map(|m| m.0)
        .collect();
    wav(&path, &channels, 1.);
    let mut versions = MODES.map(|setting| bake(&path, channels.len(), &map, &attacks, setting));
    let mut scale = 1.;
    if is_body {
        for sample in &mut versions {
            for (i, x) in sample[0].iter_mut().rev().take(640).enumerate() {
                *x *= i as f32 / 640.;
            }
        }
        let peak = versions[..2]
            .iter()
            .flatten()
            .flatten()
            .map(|x| x.abs())
            .fold(0f32, f32::max);
        scale = 0.76 / peak;
    }
    for (samples, setting) in versions.iter().zip(MODES) {
        wav(&format!("{label}-{setting}.wav"), samples, scale);
    }
    print!("{label} {total} {scale}");
    for &(a, b, level) in marks {
        if level > 0. {
            print!(" {a},{b}");
        }
    }
    println!();
}
fn synthetic(speed: u64, shift: u64) {
    let length = (OUTPUT as u64 * speed / 100) as usize;
    let mut marks: Vec<_> = [3300, 7700, 12600, 16900, 20800]
        .map(|target| {
            let t = target + shift;
            (t * speed / 100, t, 1.)
        })
        .to_vec();
    let mut hit = vec![0f32; length];
    let mut mix = vec![0f32; length];
    let mut rng = 67u32;
    for &(source, _, _) in &marks {
        for (i, x) in mix[source as usize..].iter_mut().enumerate() {
            let t = i as f64 / f64::from(RATE);
            // A single positive impulse followed by a very short broadband burst.
            rng = rng.wrapping_mul(1664525).wrapping_add(1013904223);
            let noise = (f64::from(rng) / 2147483648. - 1.) * (-1200. * t).exp();
            let attack = if i == 0 { 0.60 } else { 0.27 * noise };
            hit[source as usize + i] += attack as f32;
            let ring = (TAU * 154. * t).sin() * (-19. * t).exp();
            *x += (attack * 0.74 + ring * 0.22) as f32;
        }
    }
    for (i, x) in mix.iter_mut().enumerate() {
        let t = i as f64 / f64::from(RATE);
        *x += (0.13 * (TAU * (239. * t + 430. * t * t)).sin()) as f32;
    }
    marks.insert(0, (0, 0, 0.));
    marks.push((length as u64, OUTPUT as u64, 0.));
    let bed: Vec<f32> = mix
        .iter()
        .zip(&hit)
        .map(|(total, a)| total - 0.74 * a)
        .collect();
    render(&format!("bed-{speed}-{shift}"), vec![bed], &marks, false);
    render(&format!("hit-{speed}-{shift}"), vec![hit], &marks, false);
    render(&format!("mix-{speed}-{shift}"), vec![mix], &marks, false);
    if shift == 0 {
        let tone = |level: f64, phase: f64| {
            (0..length)
                .map(|i| {
                    let angle = TAU * 829. * i as f64 / f64::from(RATE);
                    (level * (angle + phase).sin()) as f32
                })
                .collect::<Vec<_>>()
        };
        let left = tone(0.48, 0.);
        let right = tone(0.30, 0.73);
        let inverted = left.iter().map(|x| -x).collect();
        render(
            &format!("pilot-{speed}"),
            vec![left.clone(), right],
            &marks,
            false,
        );
        render(
            &format!("null-{speed}"),
            vec![left, inverted],
            &marks,
            false,
        );
    }
}

fn main() {
    let bodies = [
        Body {
            name: "shell",
            pitch: 130.8128,
            tone: &[
                (1., 0.48, 12.),
                (1.62, 0.24, 18.),
                (2.87, 0.12, 52.),
                (5.04, 0.11, 74.),
            ],
            bend: 0.009,
            noise: 0.32,
            seed: 7,
            marks: &[
                (0, 0, 1.),
                (4500, 6000, 0.43),
                (13500, 12000, 0.80),
                (18750, 18000, 0.38),
                (24750, 24000, 0.),
            ],
        },
        Body {
            name: "maple",
            pitch: 329.63,
            tone: &[
                (1., 0.37, 16.),
                (2.92, 0.28, 28.),
                (5.39, 0.13, 50.),
                (7.16, 0.08, 73.),
            ],
            bend: 0.00041,
            noise: 0.23,
            seed: 149,
            marks: &[
                (0, 0, 0.87),
                (4800, 4000, 0.56),
                (9300, 10000, 1.),
                (18300, 16000, 0.69),
                (24700, 24000, 0.),
            ],
        },
        Body {
            name: "bell",
            pitch: 783.9909,
            tone: &[
                (1., 0.22, 8.),
                (1.481, 0.17, 10.),
                (2.43, 0.13, 16.),
                (4.176, 0.10, 23.),
                (6.52, 0.065, 38.),
            ],
            bend: 0.00007,
            noise: 0.19,
            seed: 211,
            marks: &[
                (0, 0, 0.54),
                (4500, 3000, 0.78),
                (9000, 9000, 0.50),
                (16600, 15000, 1.),
                (21100, 21000, 0.44),
                (24100, 24000, 0.),
            ],
        },
    ];
    for body in bodies {
        render(body.name, vec![original(&body)], body.marks, true);
    }
    // The identity map also tests startup and terminal grain behavior.
    let mut rng = 73u32;
    let edge: Vec<f32> = (0..OUTPUT)
        .map(|_| {
            rng = rng.wrapping_mul(1664525).wrapping_add(1013904223);
            (0.34 * (f64::from(rng) / 2147483648. - 1.)) as f32
        })
        .collect();
    render(
        "edge",
        vec![edge],
        &[(0, 0, 1.), (23999, 23999, 1.), (24000, 24000, 0.)],
        false,
    );
    for ratio in [67, 90, 100, 110, 150] {
        for shift in [0, 200, 400] {
            synthetic(ratio, shift);
        }
    }
}
