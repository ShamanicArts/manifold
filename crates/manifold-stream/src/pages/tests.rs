use super::*;

// The test owns both endpoints, so an I/O stall is reproducible without
// sleeping the audio thread or racing a timer.
struct Probe {
    sample_rate: u32,
    frames: u64,
    max_read: usize,
    sample: fn(u64) -> f32,
}

impl StreamReadBackend for Probe {
    fn format(&self) -> StreamFormat {
        StreamFormat {
            sample_rate: self.sample_rate,
            channels: 2,
            total_frames: self.frames,
            bits_per_sample: 32,
        }
    }

    fn read_interleaved(&mut self, start: u64, out: &mut [f32]) -> Result<usize, StreamError> {
        let count = self
            .max_read
            .min(out.len() / 2)
            .min((self.frames - start) as usize);
        for (i, pair) in out
            .as_chunks_mut::<2>()
            .0
            .iter_mut()
            .take(count)
            .enumerate()
        {
            let value = (self.sample)(start + i as u64);
            pair.copy_from_slice(&[value, -value]);
        }
        Ok(count)
    }
}

fn source(frames: u64) -> Probe {
    Probe {
        sample_rate: 48000,
        frames,
        max_read: usize::MAX,
        sample: |frame| (frame + 1) as f32,
    }
}

fn prepare(
    probe: Probe,
    frames: usize,
    pages: usize,
    pinned_attack_frames: u64,
) -> (PageJob, PagedPlayback) {
    let format = probe.format();
    let config = PageConfig {
        pages,
        pinned_attack_frames,
    };
    let bytes = PageJob::bytes(format, config, frames).unwrap();
    PageJob::prepare(Box::new(probe), format, config, frames, bytes)
}

fn fill(job: &mut PageJob) -> usize {
    let mut count = 0;
    while job.service() {
        count += 1;
    }
    count
}

fn render(
    player: &mut PagedPlayback,
    voice: &mut PageCursor,
    frames: usize,
) -> (Vec<f32>, PageRead) {
    let mut left = vec![f32::NAN; frames];
    let mut right = left.clone();
    let report = player
        .read_planar(voice, &mut [&mut left, &mut right], frames)
        .unwrap();
    assert_eq!(report.rendered + report.ended + report.starved, frames);
    for (&l, &r) in left.iter().zip(&right) {
        assert_eq!(l, -r);
    }
    (left, report)
}

#[test]
fn fractional_reverse_wraps_both_taps_with_short_reads_and_partial_final_page() {
    let (mut job, mut player) = prepare(
        Probe {
            max_read: 1,
            ..source(7)
        },
        4,
        2,
        0,
    );
    let mut voice = PageCursor::new(2..6, 2., -0.5, true).unwrap();
    assert!(!player.prefetch(&[voice], 9));
    assert_eq!(fill(&mut job), 2);
    assert!(player.prefetch(&[voice], 9));
    let (pcm, report) = render(&mut player, &mut voice, 9);
    assert_eq!(report.rendered, 9);
    assert_eq!(pcm, [3., 4.5, 6., 5.5, 5., 4.5, 4., 3.5, 3.]);
    assert_eq!(voice.position(), 5.5);
    let mut tail = PageCursor::new(0..7, 6.75, 0.5, false).unwrap();
    let (pcm, report) = render(&mut player, &mut tail, 4);
    assert_eq!(pcm, [7., 0., 0., 0.]);
    assert_eq!(report.ended, 3);
    assert_eq!(render(&mut player, &mut tail, 4).1.ended, 4);
    assert!(tail.seek(2.));
    assert!(tail.set_rate(-2.));
    assert_eq!(render(&mut player, &mut tail, 4).0, [3., 1., 0., 0.]);
}

#[test]
fn seek_during_stall_never_consumes_the_old_page_and_attack_survives_eviction() {
    let (mut job, mut player) = prepare(source(64), 4, 3, 3);
    assert!(!player.attack_ready());
    assert!(job.service());
    assert!(player.attack_ready());
    let mut voice = PageCursor::new(0..64, 4., 1., false).unwrap();
    assert!(!player.prefetch(&[voice], 8)); // saturate both dynamic slots
    assert!(voice.seek(42.));
    let (pcm, report) = render(&mut player, &mut voice, 2);
    assert_eq!(pcm, [0.; 2]);
    assert_eq!(report.starved, 2);
    assert_eq!(voice.position(), 44.);
    assert_eq!(fill(&mut job), 2);
    assert!(!player.prefetch(&[voice], 4));
    assert_eq!(fill(&mut job), 1);
    assert_eq!(render(&mut player, &mut voice, 4).0, [45., 46., 47., 48.]);
    assert!(voice.seek(0.));
    assert_eq!(render(&mut player, &mut voice, 4).0, [1., 2., 3., 4.]);
}

#[test]
fn priority_follows_output_time_and_cursors_share_one_copy() {
    let (mut job, mut player) = prepare(source(1024), 16, 5, 0);
    let mut slow = PageCursor::new(0..1024, 0., 0.5, false).unwrap();
    let mut fast = PageCursor::new(0..1024, 511., -4., false).unwrap();
    let mut voices = [slow; 128];
    voices[127] = fast;
    assert!(!player.prefetch(&voices, 16)); // 1 slow + 4 reverse pages
    assert!(job.service());
    assert!(job.service());
    assert_eq!(render(&mut player, &mut slow, 2).0, [1., 1.5]);
    assert_eq!(
        render(&mut player, &mut fast, 4).0,
        [512., 508., 504., 500.]
    );
    assert_eq!(fill(&mut job), 3);
    assert!(player.prefetch(&voices, 16));
    assert_eq!(render(&mut player, &mut fast, 12).0[11], 452.);
    assert_eq!(fast.position(), 447.);
}

#[test]
fn premature_eof_never_publishes_old_samples_or_spins() {
    let (mut job, mut player) = prepare(
        Probe {
            max_read: 0,
            ..source(16)
        },
        4,
        2,
        0,
    );
    let mut voice = PageCursor::new(0..16, 0., 1., false).unwrap();
    assert!(!player.prefetch(&[voice], 4));
    assert!(job.service());
    assert!(!job.service());
    assert_eq!(player.read_errors(), 1);
    assert_eq!(render(&mut player, &mut voice, 4).1.starved, 4);
    job.backend = Box::new(source(16));
    assert!(voice.seek(0.));
    assert_eq!(fill(&mut job), 1);
    assert_eq!(render(&mut player, &mut voice, 4).0, [1., 2., 3., 4.]);
}

#[test]
fn invalid_requests_leave_buffers_and_cursor_untouched() {
    let format = source(16).format();
    for (pages, pinned_attack_frames) in [(0, 0), (2, 1), (5, 17), (usize::MAX, 0)] {
        assert!(
            PageJob::bytes(
                format,
                PageConfig {
                    pages,
                    pinned_attack_frames
                },
                4
            )
            .is_err()
        );
    }
    assert!(PageCursor::new(0..16, 16., 1., false).is_none());
    assert!(PageCursor::new(0..16, 0., f64::NAN, false).is_none());
    let (_, mut player) = prepare(source(16), 4, 2, 0);
    let mut voice = PageCursor::new(0..16, 3., 1., false).unwrap();
    assert!(!voice.seek(-1.));
    assert!(!voice.set_rate(f64::INFINITY));
    let mut mono = [17.; 3];
    assert!(
        player
            .read_planar(&mut voice, &mut [&mut mono], 3)
            .is_none()
    );
    assert_eq!(mono, [17.; 3]);
    assert_eq!(voice.position(), 3.);
}

#[test]
fn pluck_reversal_matches_resident_reference_before_and_after_loop_seam() {
    let pluck = |frame: u64| {
        let t = (frame % 12000) as f64 / 48000.;
        ((std::f64::consts::TAU * 220. * t).sin() * (-12. * t).exp()) as f32
    };
    let (mut job, mut player) = prepare(
        Probe {
            sample: pluck,
            ..source(24000)
        },
        257,
        6,
        1,
    );
    let mut voice = PageCursor::new(0..24000, 0., 1., true).unwrap();
    let mut pcm = Vec::new();
    let mut calls = 0;
    for (rate, count) in [(1., 24000), (-0.5, 48000)] {
        assert!(voice.set_rate(rate));
        let mut remaining = count;
        while remaining > 0 {
            let n = remaining.min([1, 17, 32, 63, 128, 511][calls % 6]);
            player.prefetch(&[voice], n);
            fill(&mut job);
            let (samples, report) = render(&mut player, &mut voice, n);
            assert_eq!(report.rendered, n);
            pcm.extend(samples);
            remaining -= n;
            calls += 1;
        }
    }
    for (i, actual) in pcm.into_iter().enumerate() {
        // Reference computed independently in half-frame integers.
        let phase = if i < 24000 {
            2 * i
        } else {
            (72000 - i) % 48000
        };
        let a = pluck((phase / 2) as u64);
        let b = pluck(((phase / 2 + 1) % 24000) as u64);
        let expected = if phase % 2 == 0 { a } else { (a + b) * 0.5 };
        assert!(
            (actual - expected).abs() <= f32::EPSILON,
            "frame {i}: {actual} vs {expected}"
        );
    }
}

mod warp;
