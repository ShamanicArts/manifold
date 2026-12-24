use manifold_stream::{PEAK_LOD_LEVELS, StreamingPeakCache};

#[test]
fn streaming_peak_cache_interleaved_planar_parity_and_query() {
    let frames = 4_000usize;
    let channels = 2usize;
    let mut interleaved = Vec::with_capacity(frames * channels);
    for frame in 0..frames {
        let left = (frame as f32 * 0.03).sin() * 0.75;
        let right = (frame as f32 * 0.017).cos() * 0.5;
        interleaved.push(left);
        interleaved.push(right);
    }
    let mut left = Vec::with_capacity(frames);
    let mut right = Vec::with_capacity(frames);
    for frame in 0..frames {
        left.push(interleaved[frame * channels]);
        right.push(interleaved[frame * channels + 1]);
    }

    let mut from_interleaved = StreamingPeakCache::new(channels, 256).unwrap();
    let mut from_planar = StreamingPeakCache::new(channels, 256).unwrap();
    // Feed in irregular chunks to prove bin accumulation is chunk-independent.
    let mut offset = 0usize;
    while offset < frames {
        let take = (frames - offset).min(37);
        from_interleaved
            .push_interleaved(&interleaved[offset * channels..(offset + take) * channels]);
        from_planar.push_planar(
            &[&left[offset..offset + take], &right[offset..offset + take]],
            take,
        );
        offset += take;
    }

    assert_eq!(from_interleaved.total_frames(), frames as u64);
    assert_eq!(from_planar.total_frames(), frames as u64);
    assert_eq!(from_interleaved.lod_count(), PEAK_LOD_LEVELS);
    for level in 0..PEAK_LOD_LEVELS {
        assert_eq!(
            from_interleaved.frames_per_bin(level),
            from_planar.frames_per_bin(level)
        );
        let a = from_interleaved.lod_bins(level).unwrap();
        let b = from_planar.lod_bins(level).unwrap();
        assert_eq!(a.len(), b.len());
        for (left_bin, right_bin) in a.iter().zip(b.iter()) {
            assert_eq!(left_bin.count, right_bin.count);
            assert_eq!(left_bin.min, right_bin.min);
            assert_eq!(left_bin.max, right_bin.max);
            assert_eq!(left_bin.rms(), right_bin.rms());
        }
    }

    let mut summaries = Vec::new();
    from_interleaved.query_range(0, frames as u64, 16, &mut summaries);
    assert!(!summaries.is_empty());
    for summary in &summaries {
        assert!(summary.min <= summary.max);
        assert!(summary.rms >= 0.0);
        assert!(summary.peak() <= 0.75 + 1e-4);
        assert!(summary.start_frame < summary.end_frame);
    }
    let first = summaries.first().unwrap();
    assert_eq!(first.start_frame, 0);
    let last = summaries.last().unwrap();
    assert_eq!(last.end_frame, frames as u64);
}

#[test]
fn streaming_peak_cache_sanitizes_non_finite_samples() {
    let mut cache = StreamingPeakCache::new(1, 64).unwrap();
    cache.push_interleaved(&[0.5, f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -0.25]);
    let bins = cache.lod_bins(0).unwrap();
    assert_eq!(bins.len(), 1);
    let bin = &bins[0];
    assert!(bin.min.is_finite());
    assert!(bin.max.is_finite());
    assert!(bin.rms().is_finite());
    assert_eq!(bin.min, -0.25);
    assert_eq!(bin.max, 0.5);
    assert_eq!(bin.count, 5);
}
