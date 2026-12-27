mod common;

use common::TestDir;
use manifold_stream::{
    StreamError, StreamReadBackend, StreamWriteBackend, WavReader, WavSampleFormat, WavWriter,
};
use std::fs;

fn make_signal(frames: usize, channels: usize) -> Vec<f32> {
    let mut samples = Vec::with_capacity(frames * channels);
    for frame in 0..frames {
        for channel in 0..channels {
            let t = frame as f32;
            let value = match channel % 4 {
                0 => (t * 0.013).sin() * 0.8,
                1 => (t * 0.021 + 0.7).cos() * 0.6,
                2 => ((frame % 97) as f32 / 97.0 - 0.5) * 1.2,
                _ => {
                    if frame % 7 == 0 {
                        -0.99
                    } else {
                        0.33
                    }
                }
            };
            samples.push(value.clamp(-1.0, 1.0));
        }
    }
    samples
}

fn roundtrip(format: WavSampleFormat, channels: u16, frames: usize) {
    let dir = TestDir::new("wav-roundtrip");
    let path = dir.path("roundtrip.wav");
    let samples = make_signal(frames, usize::from(channels));

    let mut writer = WavWriter::create(&path, 48_000, channels, format).unwrap();
    let written = writer.write_interleaved(&samples).unwrap();
    assert_eq!(written, frames);
    writer.flush().unwrap();
    writer.finalize().unwrap();
    assert_eq!(writer.frames_written(), frames as u64);
    drop(writer);

    let mut reader = WavReader::open(&path).unwrap();
    let stream_format = reader.format();
    assert_eq!(stream_format.sample_rate, 48_000);
    assert_eq!(stream_format.channels, channels);
    assert_eq!(stream_format.total_frames, frames as u64);
    assert_eq!(stream_format.bits_per_sample, format.bits_per_sample());
    assert_eq!(reader.sample_format(), format);

    let channel_count = usize::from(channels);
    let mut out = vec![0.0f32; samples.len()];
    let mut offset = 0usize;
    while offset < frames {
        let block = (frames - offset).min(257);
        let got = reader
            .read_interleaved(
                offset as u64,
                &mut out[offset * channel_count..(offset + block) * channel_count],
            )
            .unwrap();
        assert_eq!(got, block);
        offset += got;
    }

    if format == WavSampleFormat::Float32 {
        for (expected, actual) in samples.iter().zip(out.iter()) {
            assert_eq!(expected.to_bits(), actual.to_bits());
        }
    } else {
        let tolerance = 1.0 / (1u32 << (format.bits_per_sample() - 1)) as f32;
        for (expected, actual) in samples.iter().zip(out.iter()) {
            assert!(
                (expected - actual).abs() <= tolerance,
                "expected {expected}, got {actual} (tolerance {tolerance})"
            );
        }
    }

    let mut eof_probe = vec![0.0f32; channel_count];
    assert_eq!(
        reader
            .read_interleaved(frames as u64, &mut eof_probe)
            .unwrap(),
        0
    );
}

#[test]
fn wav_roundtrip_matrix_mono_stereo_and_foa() {
    for format in [
        WavSampleFormat::Pcm16,
        WavSampleFormat::Pcm24,
        WavSampleFormat::Float32,
    ] {
        for channels in [1u16, 2, 4] {
            roundtrip(format, channels, 6_000);
        }
    }
}

#[test]
fn wav_writer_pads_odd_data_chunk_and_keeps_exact_data_size() {
    let dir = TestDir::new("wav-odd-pad");
    let path = dir.path("odd-pcm24.wav");
    let frames = 3usize;
    let samples = [0.25f32, -0.5, 0.125];

    let mut writer = WavWriter::create(&path, 48_000, 1, WavSampleFormat::Pcm24).unwrap();
    assert_eq!(writer.write_interleaved(&samples).unwrap(), frames);
    writer.finalize().unwrap();
    drop(writer);

    let bytes = fs::read(&path).unwrap();
    let expected_data_bytes = frames * 3;
    assert_eq!(bytes.len(), 44 + expected_data_bytes + 1);
    let riff_size = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]) as usize;
    let data_size = u32::from_le_bytes([bytes[40], bytes[41], bytes[42], bytes[43]]) as usize;
    assert_eq!(data_size, expected_data_bytes);
    assert_eq!(riff_size, bytes.len() - 8);
    assert_eq!(*bytes.last().unwrap(), 0);

    let mut reader = WavReader::open(&path).unwrap();
    assert_eq!(reader.format().total_frames, frames as u64);
    let mut out = [0.0f32; 3];
    assert_eq!(reader.read_interleaved(0, &mut out).unwrap(), 3);
    let tolerance = 1.0 / 8_388_608.0;
    for (expected, actual) in samples.iter().zip(out.iter()) {
        assert!((expected - actual).abs() <= tolerance);
    }
}

fn push_chunk(buf: &mut Vec<u8>, id: &[u8; 4], payload: &[u8]) {
    buf.extend_from_slice(id);
    buf.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    buf.extend_from_slice(payload);
    if payload.len() % 2 == 1 {
        buf.push(0);
    }
}

fn build_riff(chunks: &[(&[u8; 4], Vec<u8>)]) -> Vec<u8> {
    let mut body = Vec::new();
    for (id, payload) in chunks {
        push_chunk(&mut body, id, payload);
    }
    let mut out = Vec::new();
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&((4 + body.len()) as u32).to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(&body);
    out
}

fn fmt_chunk(tag: u16, channels: u16, rate: u32, block_align: u16, bits: u16) -> Vec<u8> {
    let byte_rate = rate * u32::from(block_align);
    let mut out = Vec::with_capacity(16);
    out.extend_from_slice(&tag.to_le_bytes());
    out.extend_from_slice(&channels.to_le_bytes());
    out.extend_from_slice(&rate.to_le_bytes());
    out.extend_from_slice(&byte_rate.to_le_bytes());
    out.extend_from_slice(&block_align.to_le_bytes());
    out.extend_from_slice(&bits.to_le_bytes());
    out
}

fn extensible_fmt_chunk(
    sub_tag: u16,
    channels: u16,
    rate: u32,
    block_align: u16,
    bits: u16,
) -> Vec<u8> {
    let mut out = fmt_chunk(0xFFFE, channels, rate, block_align, bits);
    out.extend_from_slice(&22u16.to_le_bytes());
    out.extend_from_slice(&bits.to_le_bytes());
    out.extend_from_slice(&0x33u32.to_le_bytes());
    out.extend_from_slice(&u32::from(sub_tag).to_le_bytes());
    out.extend_from_slice(&[
        0x00, 0x00, 0x10, 0x00, 0x80, 0x00, 0x00, 0xAA, 0x00, 0x38, 0x9B, 0x71,
    ]);
    out
}

#[test]
fn wav_skips_junk_list_bext_and_fact_chunks_with_odd_padding() {
    let dir = TestDir::new("wav-chunks");
    let path = dir.path("chunks.wav");
    let samples = make_signal(512, 2);

    let mut data = Vec::new();
    for &sample in &samples {
        data.extend_from_slice(&sample.to_le_bytes());
    }

    let bytes = build_riff(&[
        (b"JUNK", b"odd-junk!".to_vec()),
        (b"fmt ", fmt_chunk(3, 2, 48_000, 8, 32)),
        (b"LIST", b"INFOmetadata".to_vec()),
        (b"bext", b"bex".to_vec()),
        (b"fact", 512u32.to_le_bytes().to_vec()),
        (b"data", data),
    ]);
    fs::write(&path, &bytes).unwrap();

    let mut reader = WavReader::open(&path).unwrap();
    let format = reader.format();
    assert_eq!(format.total_frames, 512);
    assert_eq!(format.channels, 2);
    assert_eq!(format.sample_rate, 48_000);
    assert_eq!(reader.sample_format(), WavSampleFormat::Float32);

    let mut out = vec![0.0f32; samples.len()];
    let got = reader.read_interleaved(0, &mut out).unwrap();
    assert_eq!(got, 512);
    for (expected, actual) in samples.iter().zip(out.iter()) {
        assert_eq!(expected.to_bits(), actual.to_bits());
    }
}

#[test]
fn wav_reads_wave_format_extensible_pcm_and_float() {
    let dir = TestDir::new("wav-extensible");

    // WAVE_FORMAT_EXTENSIBLE with PCM24 stereo.
    let pcm_path = dir.path("extensible-pcm.wav");
    let pcm_samples = make_signal(128, 2);
    let mut pcm_data = Vec::new();
    for &sample in &pcm_samples {
        let scaled = (sample.clamp(-1.0, 1.0) * 8_388_608.0)
            .round()
            .clamp(-8_388_608.0, 8_388_607.0) as i32;
        let bytes = scaled.to_le_bytes();
        pcm_data.extend_from_slice(&bytes[..3]);
    }
    let pcm_bytes = build_riff(&[
        (b"fmt ", extensible_fmt_chunk(1, 2, 44_100, 6, 24)),
        (b"data", pcm_data),
    ]);
    fs::write(&pcm_path, pcm_bytes).unwrap();
    let mut pcm_reader = WavReader::open(&pcm_path).unwrap();
    assert_eq!(pcm_reader.sample_format(), WavSampleFormat::Pcm24);
    assert_eq!(pcm_reader.format().total_frames, 128);
    let mut pcm_out = vec![0.0f32; pcm_samples.len()];
    assert_eq!(pcm_reader.read_interleaved(0, &mut pcm_out).unwrap(), 128);
    let tolerance = 1.0 / 8_388_608.0;
    for (expected, actual) in pcm_samples.iter().zip(pcm_out.iter()) {
        assert!((expected - actual).abs() <= tolerance);
    }

    // WAVE_FORMAT_EXTENSIBLE with IEEE float32 4-channel.
    let float_path = dir.path("extensible-float.wav");
    let float_samples = make_signal(128, 4);
    let mut float_data = Vec::new();
    for &sample in &float_samples {
        float_data.extend_from_slice(&sample.to_le_bytes());
    }
    let float_bytes = build_riff(&[
        (b"fmt ", extensible_fmt_chunk(3, 4, 48_000, 16, 32)),
        (b"data", float_data),
    ]);
    fs::write(&float_path, float_bytes).unwrap();
    let mut float_reader = WavReader::open(&float_path).unwrap();
    assert_eq!(float_reader.sample_format(), WavSampleFormat::Float32);
    assert_eq!(float_reader.format().channels, 4);
    let mut float_out = vec![0.0f32; float_samples.len()];
    assert_eq!(
        float_reader.read_interleaved(0, &mut float_out).unwrap(),
        128
    );
    for (expected, actual) in float_samples.iter().zip(float_out.iter()) {
        assert_eq!(expected.to_bits(), actual.to_bits());
    }
}

#[test]
fn wav_random_mid_file_seek_is_sample_accurate() {
    let dir = TestDir::new("wav-seek");
    let path = dir.path("seek.wav");
    let frames = 10_000usize;
    let channels = 2usize;
    let samples = make_signal(frames, channels);

    let mut writer =
        WavWriter::create(&path, 48_000, channels as u16, WavSampleFormat::Float32).unwrap();
    assert_eq!(writer.write_interleaved(&samples).unwrap(), frames);
    writer.finalize().unwrap();
    drop(writer);

    let mut reader = WavReader::open(&path).unwrap();
    let starts = [0usize, 1, 9_999, 4_096, 5_000, 123, 9_998, 42];
    for &start in &starts {
        let want = (frames - start).min(64);
        let mut out = vec![0.0f32; want * channels];
        let got = reader.read_interleaved(start as u64, &mut out).unwrap();
        assert_eq!(got, want, "seek to frame {start}");
        for index in 0..want * channels {
            assert_eq!(
                out[index].to_bits(),
                samples[start * channels + index].to_bits(),
                "sample mismatch after seek to frame {start}"
            );
        }
    }

    // Sequential follow-up reads hit the cached cursor path without a seek.
    let mut out_a = vec![0.0f32; 16 * channels];
    let mut out_b = vec![0.0f32; 16 * channels];
    assert_eq!(reader.read_interleaved(100, &mut out_a).unwrap(), 16);
    assert_eq!(reader.read_interleaved(116, &mut out_b).unwrap(), 16);
    for index in 0..16 * channels {
        assert_eq!(
            out_a[index].to_bits(),
            samples[100 * channels + index].to_bits()
        );
        assert_eq!(
            out_b[index].to_bits(),
            samples[116 * channels + index].to_bits()
        );
    }
}

fn expect_invalid(path: &std::path::Path) {
    match WavReader::open(path) {
        Err(StreamError::InvalidFormat(_)) => {}
        Err(other) => panic!("expected InvalidFormat, got {other}"),
        Ok(_) => panic!("expected InvalidFormat, but open succeeded"),
    }
}

fn expect_unsupported(path: &std::path::Path) {
    match WavReader::open(path) {
        Err(StreamError::UnsupportedFormat(_)) => {}
        Err(other) => panic!("expected UnsupportedFormat, got {other}"),
        Ok(_) => panic!("expected UnsupportedFormat, but open succeeded"),
    }
}

fn write_case(dir: &TestDir, name: &str, bytes: &[u8]) -> std::path::PathBuf {
    let path = dir.path(name);
    fs::write(&path, bytes).unwrap();
    path
}

#[test]
fn wav_rejects_truncated_corrupt_and_unsupported_headers() {
    let dir = TestDir::new("wav-reject");

    expect_invalid(&write_case(&dir, "empty.wav", b""));
    expect_invalid(&write_case(
        &dir,
        "short-header.wav",
        b"RIFF\x04\x00\x00\x00",
    ));
    expect_invalid(&write_case(
        &dir,
        "bad-magic.wav",
        b"RIFX\x24\x00\x00\x00WAVEfmt ",
    ));
    expect_invalid(&write_case(
        &dir,
        "bad-wave.wav",
        b"RIFF\x24\x00\x00\x00AVI ",
    ));

    let valid_fmt = fmt_chunk(1, 2, 48_000, 4, 16);
    let valid = build_riff(&[(b"fmt ", valid_fmt.clone()), (b"data", vec![0u8; 16])]);
    // A truncated data chunk recovers every complete block_align-aligned frame
    // still present in the file (12 bytes / 4-byte stereo PCM16 frames == 3).
    let truncated = write_case(&dir, "truncated-data.wav", &valid[..valid.len() - 4]);
    assert_eq!(WavReader::open(truncated).unwrap().format().total_frames, 3);
    expect_invalid(&write_case(&dir, "truncated-header.wav", &valid[..9]));

    // RIFF size claims more bytes than the file contains: clamp to file length.
    let mut overlong_riff = valid.clone();
    overlong_riff[4..8].copy_from_slice(&10_000u32.to_le_bytes());
    let overlong = write_case(&dir, "overlong-riff.wav", &overlong_riff);
    assert_eq!(WavReader::open(overlong).unwrap().format().total_frames, 4);

    // Missing fmt chunk.
    expect_invalid(&write_case(
        &dir,
        "missing-fmt.wav",
        &build_riff(&[(b"data", vec![0u8; 16])]),
    ));

    // Missing data chunk.
    expect_invalid(&write_case(
        &dir,
        "missing-data.wav",
        &build_riff(&[(b"fmt ", valid_fmt.clone())]),
    ));

    // Truncated fmt payload (declares 16 bytes, only 10 available inside chunks).
    let mut chunks_body = Vec::new();
    chunks_body.extend_from_slice(b"fmt ");
    chunks_body.extend_from_slice(&16u32.to_le_bytes());
    chunks_body.extend_from_slice(&valid_fmt[..10]);
    let mut truncated_fmt = Vec::new();
    truncated_fmt.extend_from_slice(b"RIFF");
    truncated_fmt.extend_from_slice(&((4 + chunks_body.len()) as u32).to_le_bytes());
    truncated_fmt.extend_from_slice(b"WAVE");
    truncated_fmt.extend_from_slice(&chunks_body);
    expect_invalid(&write_case(&dir, "truncated-fmt.wav", &truncated_fmt));

    // Channel count zero / seventeen.
    expect_invalid(&write_case(
        &dir,
        "zero-channels.wav",
        &build_riff(&[
            (b"fmt ", fmt_chunk(1, 0, 48_000, 0, 16)),
            (b"data", vec![0u8; 8]),
        ]),
    ));
    expect_invalid(&write_case(
        &dir,
        "too-many-channels.wav",
        &build_riff(&[
            (b"fmt ", fmt_chunk(1, 17, 48_000, 34, 16)),
            (b"data", vec![0u8; 8]),
        ]),
    ));

    // Zero sample rate.
    expect_invalid(&write_case(
        &dir,
        "zero-rate.wav",
        &build_riff(&[
            (b"fmt ", fmt_chunk(1, 2, 0, 4, 16)),
            (b"data", vec![0u8; 8]),
        ]),
    ));

    // Bad block alignment.
    expect_invalid(&write_case(
        &dir,
        "bad-block-align.wav",
        &build_riff(&[
            (b"fmt ", fmt_chunk(1, 2, 48_000, 6, 16)),
            (b"data", vec![0u8; 8]),
        ]),
    ));

    // Unsupported format tags / bit depths.
    expect_unsupported(&write_case(
        &dir,
        "adpcm.wav",
        &build_riff(&[
            (b"fmt ", fmt_chunk(2, 2, 48_000, 4, 4)),
            (b"data", vec![0u8; 8]),
        ]),
    ));
    expect_unsupported(&write_case(
        &dir,
        "pcm8.wav",
        &build_riff(&[
            (b"fmt ", fmt_chunk(1, 1, 48_000, 1, 8)),
            (b"data", vec![0u8; 8]),
        ]),
    ));
    expect_unsupported(&write_case(
        &dir,
        "float64.wav",
        &build_riff(&[
            (b"fmt ", fmt_chunk(3, 1, 48_000, 8, 64)),
            (b"data", vec![0u8; 16]),
        ]),
    ));

    // Extensible chunk with a corrupted subformat GUID.
    let mut bad_guid = extensible_fmt_chunk(1, 2, 48_000, 4, 16);
    let last = bad_guid.len() - 1;
    bad_guid[last] ^= 0xFF;
    expect_unsupported(&write_case(
        &dir,
        "bad-extensible-guid.wav",
        &build_riff(&[(b"fmt ", bad_guid), (b"data", vec![0u8; 8])]),
    ));

    // Extensible chunk with unsupported subformat tag.
    expect_unsupported(&write_case(
        &dir,
        "unsupported-extensible-tag.wav",
        &build_riff(&[
            (b"fmt ", extensible_fmt_chunk(2, 2, 48_000, 4, 16)),
            (b"data", vec![0u8; 8]),
        ]),
    ));
}

#[test]
fn wav_valid_empty_data_chunk_with_trailing_metadata_reports_zero_frames() {
    let dir = TestDir::new("wav-empty-trailing-meta");
    let path = dir.path("empty-with-list.wav");
    let bytes = build_riff(&[
        (b"fmt ", fmt_chunk(3, 2, 48_000, 8, 32)),
        (b"data", Vec::new()),
        (b"LIST", b"INFOICMTtrailing metadata bytes".to_vec()),
    ]);
    fs::write(&path, &bytes).unwrap();

    let reader = WavReader::open(&path).unwrap();
    assert_eq!(reader.format().total_frames, 0);
}
