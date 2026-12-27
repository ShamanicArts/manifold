//! Zero-dependency RIFF/WAVE reader and writer for PCM16, PCM24, and IEEE float32.
//!
//! Supports 1..=16 channels, standard PCM/float format tags and
//! `WAVE_FORMAT_EXTENSIBLE`, arbitrary chunk skipping with RIFF even-byte padding,
//! sample-accurate random reads, and explicit 32-bit RIFF size overflow checks.

use std::fs::File;
use std::io::{self, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::Path;

use crate::backend::{StreamError, StreamFormat, StreamReadBackend, StreamWriteBackend};

const WAV_HEADER_BYTES: usize = 44;
const HEADER_PATCH_INTERVAL_BYTES: u64 = 65_536;

fn riff_size_for_data(data_bytes: u64) -> Option<u32> {
    let padded_data = data_bytes.checked_add(data_bytes & 1)?;
    let riff_size = padded_data.checked_add(36)?;
    u32::try_from(riff_size).ok()
}

/// On-disk sample encoding of a WAV stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WavSampleFormat {
    Pcm16,
    Pcm24,
    Float32,
}

impl WavSampleFormat {
    pub fn bits_per_sample(self) -> u16 {
        match self {
            Self::Pcm16 => 16,
            Self::Pcm24 => 24,
            Self::Float32 => 32,
        }
    }

    pub fn bytes_per_sample(self) -> u16 {
        self.bits_per_sample() / 8
    }

    fn format_tag(self) -> u16 {
        match self {
            Self::Pcm16 | Self::Pcm24 => 1,
            Self::Float32 => 3,
        }
    }
}

struct ParsedFmt {
    sample_format: WavSampleFormat,
    channels: u16,
    sample_rate: u32,
    bits_per_sample: u16,
    block_align: u16,
}

fn read_wav_bytes<R: Read>(
    reader: &mut R,
    buf: &mut [u8],
    context: &str,
) -> Result<(), StreamError> {
    match reader.read_exact(buf) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == io::ErrorKind::UnexpectedEof => {
            Err(StreamError::InvalidFormat(format!("truncated {context}")))
        }
        Err(err) => Err(StreamError::Io(err)),
    }
}

fn parse_fmt_chunk(buf: &[u8]) -> Result<ParsedFmt, StreamError> {
    if buf.len() < 16 {
        return Err(StreamError::InvalidFormat(
            "fmt chunk is shorter than 16 bytes".to_string(),
        ));
    }
    let format_tag = u16::from_le_bytes([buf[0], buf[1]]);
    let channels = u16::from_le_bytes([buf[2], buf[3]]);
    let sample_rate = u32::from_le_bytes([buf[4], buf[5], buf[6], buf[7]]);
    let block_align = u16::from_le_bytes([buf[12], buf[13]]);
    let bits_per_sample = u16::from_le_bytes([buf[14], buf[15]]);

    if channels == 0 || channels > 16 {
        return Err(StreamError::InvalidFormat(format!(
            "channel count {channels} is outside the supported 1..=16 range"
        )));
    }
    if sample_rate == 0 {
        return Err(StreamError::InvalidFormat(
            "sample rate must be greater than zero".to_string(),
        ));
    }

    let effective_tag = match format_tag {
        1 | 3 => format_tag,
        0xFFFE => {
            if buf.len() < 40 {
                return Err(StreamError::InvalidFormat(
                    "WAVE_FORMAT_EXTENSIBLE fmt chunk is shorter than 40 bytes".to_string(),
                ));
            }
            let cb_size = u16::from_le_bytes([buf[16], buf[17]]);
            if cb_size < 22 {
                return Err(StreamError::InvalidFormat(
                    "WAVE_FORMAT_EXTENSIBLE cbSize must be at least 22".to_string(),
                ));
            }
            let sub_tag = u32::from_le_bytes([buf[24], buf[25], buf[26], buf[27]]);
            let expected_suffix: [u8; 12] = [
                0x00, 0x00, 0x10, 0x00, 0x80, 0x00, 0x00, 0xAA, 0x00, 0x38, 0x9B, 0x71,
            ];
            if buf[28..40] != expected_suffix {
                return Err(StreamError::UnsupportedFormat(
                    "unknown WAVE_FORMAT_EXTENSIBLE subformat GUID".to_string(),
                ));
            }
            match sub_tag {
                1 => 1,
                3 => 3,
                other => {
                    return Err(StreamError::UnsupportedFormat(format!(
                        "unsupported WAVE_FORMAT_EXTENSIBLE subformat tag {other}"
                    )));
                }
            }
        }
        other => {
            return Err(StreamError::UnsupportedFormat(format!(
                "unsupported WAV format tag {other}"
            )));
        }
    };

    let sample_format = match (effective_tag, bits_per_sample) {
        (1, 16) => WavSampleFormat::Pcm16,
        (1, 24) => WavSampleFormat::Pcm24,
        (3, 32) => WavSampleFormat::Float32,
        (1, bits) => {
            return Err(StreamError::UnsupportedFormat(format!(
                "unsupported PCM bit depth {bits}"
            )));
        }
        (3, bits) => {
            return Err(StreamError::UnsupportedFormat(format!(
                "unsupported IEEE float bit depth {bits}"
            )));
        }
        _ => unreachable!("effective tag was validated as PCM or IEEE float"),
    };

    let expected_block_align = channels
        .checked_mul(sample_format.bytes_per_sample())
        .ok_or_else(|| StreamError::InvalidFormat("block alignment overflow".to_string()))?;
    if block_align != expected_block_align {
        return Err(StreamError::InvalidFormat(format!(
            "block alignment {block_align} does not match {channels} channels of {} bytes per sample",
            sample_format.bytes_per_sample()
        )));
    }

    Ok(ParsedFmt {
        sample_format,
        channels,
        sample_rate,
        bits_per_sample,
        block_align,
    })
}

/// Streaming WAV reader implementing [`StreamReadBackend`].
pub struct WavReader {
    file: File,
    format: StreamFormat,
    sample_format: WavSampleFormat,
    data_offset: u64,
    block_align: usize,
    channels: usize,
    cursor_frame: u64,
    scratch: Vec<u8>,
}

impl WavReader {
    /// Opens and validates a WAV file, skipping unknown metadata chunks.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, StreamError> {
        let mut file = File::open(path)?;
        let file_len = file.metadata()?.len();

        let mut riff = [0u8; 12];
        read_wav_bytes(&mut file, &mut riff, "RIFF header")?;
        if &riff[0..4] != b"RIFF" {
            return Err(StreamError::InvalidFormat(
                "missing RIFF signature".to_string(),
            ));
        }
        if &riff[8..12] != b"WAVE" {
            return Err(StreamError::InvalidFormat(
                "missing WAVE format signature".to_string(),
            ));
        }
        let riff_size = u32::from_le_bytes([riff[4], riff[5], riff[6], riff[7]]) as u64;
        if riff_size != 0 && riff_size < 4 {
            return Err(StreamError::InvalidFormat(
                "RIFF chunk size is too small".to_string(),
            ));
        }
        let declared_riff_end = riff_size.saturating_add(8);
        let riff_unfinalized = riff_size == 0 || declared_riff_end > file_len;
        let riff_end = if !riff_unfinalized {
            declared_riff_end
        } else {
            // Crash placeholder (`riff_size == 0`) or a truncated/overlong RIFF
            // declaration: recover against the physical file length instead.
            file_len
        };

        let mut fmt: Option<ParsedFmt> = None;
        let mut data: Option<(u64, u64)> = None;
        let mut pos: u64 = 12;

        while pos.saturating_add(8) <= riff_end {
            file.seek(SeekFrom::Start(pos))?;
            let mut chunk_header = [0u8; 8];
            read_wav_bytes(&mut file, &mut chunk_header, "chunk header")?;
            let id = &chunk_header[0..4];
            let size = u32::from_le_bytes([
                chunk_header[4],
                chunk_header[5],
                chunk_header[6],
                chunk_header[7],
            ]) as u64;
            let payload_start = pos
                .checked_add(8)
                .ok_or_else(|| StreamError::InvalidFormat("chunk offset overflow".to_string()))?;
            let payload_end = payload_start
                .checked_add(size)
                .ok_or_else(|| StreamError::InvalidFormat("chunk size overflow".to_string()))?;
            let is_data_chunk = id == b"data" && data.is_none();
            if !is_data_chunk && payload_end > riff_end {
                return Err(StreamError::InvalidFormat(format!(
                    "chunk {:?} declares {size} bytes past the end of the RIFF payload",
                    String::from_utf8_lossy(id)
                )));
            }

            if id == b"fmt " {
                if fmt.is_none() {
                    if size < 16 {
                        return Err(StreamError::InvalidFormat(
                            "fmt chunk is shorter than 16 bytes".to_string(),
                        ));
                    }
                    let take = size.min(40) as usize;
                    let mut fmt_buf = [0u8; 40];
                    read_wav_bytes(&mut file, &mut fmt_buf[..take], "fmt chunk")?;
                    fmt = Some(parse_fmt_chunk(&fmt_buf[..take])?);
                }
            } else if is_data_chunk {
                data = Some((payload_start, size));
            }

            if fmt.is_some() && data.is_some() {
                break;
            }

            let padded_end = payload_end.saturating_add(size & 1).min(riff_end);
            if padded_end <= pos {
                return Err(StreamError::InvalidFormat(
                    "chunk scan did not advance".to_string(),
                ));
            }
            pos = padded_end;
        }

        let parsed =
            fmt.ok_or_else(|| StreamError::InvalidFormat("missing fmt chunk".to_string()))?;
        let (data_offset, declared_data_size) =
            data.ok_or_else(|| StreamError::InvalidFormat("missing data chunk".to_string()))?;
        let block_align = parsed.block_align as u64;
        let max_data_bytes = file_len.saturating_sub(data_offset);
        let data_size = if (riff_unfinalized && declared_data_size == 0)
            || data_offset.saturating_add(declared_data_size) > file_len
        {
            // Un-finalized crash placeholder (`encode_wav_header(0, 0, ...)`) or
            // truncated data chunk: recover every complete block_align-aligned
            // sample frame present in the file. Valid 0-byte data chunks in
            // finalized RIFF files stay 0 frames so trailing metadata chunks are
            // never misread as PCM audio.
            max_data_bytes - (max_data_bytes % block_align)
        } else {
            declared_data_size
        };
        let total_frames = data_size / block_align;

        file.seek(SeekFrom::Start(data_offset))?;

        let format = StreamFormat {
            sample_rate: parsed.sample_rate,
            channels: parsed.channels,
            total_frames,
            bits_per_sample: parsed.bits_per_sample,
        };
        Ok(Self {
            file,
            format,
            sample_format: parsed.sample_format,
            data_offset,
            block_align: parsed.block_align as usize,
            channels: parsed.channels as usize,
            cursor_frame: 0,
            scratch: Vec::new(),
        })
    }

    pub fn sample_format(&self) -> WavSampleFormat {
        self.sample_format
    }
}

impl StreamReadBackend for WavReader {
    fn format(&self) -> StreamFormat {
        self.format
    }

    fn read_interleaved(
        &mut self,
        start_frame: u64,
        out: &mut [f32],
    ) -> Result<usize, StreamError> {
        let channels = self.channels;
        if out.len() < channels {
            return Ok(0);
        }
        let max_frames = out.len() / channels;
        if max_frames == 0 || start_frame >= self.format.total_frames {
            return Ok(0);
        }
        let remaining = self.format.total_frames - start_frame;
        let frames_u64 = remaining.min(max_frames as u64);
        let frames = frames_u64 as usize;
        if frames == 0 {
            return Ok(0);
        }

        let byte_offset = self
            .data_offset
            .checked_add(
                start_frame
                    .checked_mul(self.block_align as u64)
                    .ok_or_else(|| {
                        StreamError::InvalidFormat("frame offset overflow".to_string())
                    })?,
            )
            .ok_or_else(|| StreamError::InvalidFormat("byte offset overflow".to_string()))?;

        if self.cursor_frame != start_frame {
            self.file.seek(SeekFrom::Start(byte_offset))?;
        }
        // Invalidate the cached cursor until the read completes so an I/O error
        // forces an explicit seek the next time.
        self.cursor_frame = u64::MAX;

        let bytes_needed = frames
            .checked_mul(self.block_align)
            .ok_or_else(|| StreamError::InvalidFormat("read byte count overflow".to_string()))?;
        if self.scratch.len() < bytes_needed {
            self.scratch.resize(bytes_needed, 0);
        }
        let buf = &mut self.scratch[..bytes_needed];
        self.file.read_exact(buf)?;

        let sample_count = frames * channels;
        let out_samples = &mut out[..sample_count];
        match self.sample_format {
            WavSampleFormat::Pcm16 => {
                let (chunks, _) = buf.as_chunks::<2>();
                for (slot, bytes) in out_samples.iter_mut().zip(chunks) {
                    let value = i16::from_le_bytes(*bytes);
                    *slot = f32::from(value) / 32_768.0;
                }
            }
            WavSampleFormat::Pcm24 => {
                let (chunks, _) = buf.as_chunks::<3>();
                for (slot, bytes) in out_samples.iter_mut().zip(chunks) {
                    let raw = i32::from(bytes[0])
                        | (i32::from(bytes[1]) << 8)
                        | (i32::from(bytes[2]) << 16);
                    let signed = if raw & 0x0080_0000 != 0 {
                        raw | !0x00FF_FFFF
                    } else {
                        raw
                    };
                    *slot = signed as f32 / 8_388_608.0;
                }
            }
            WavSampleFormat::Float32 => {
                let (chunks, _) = buf.as_chunks::<4>();
                for (slot, bytes) in out_samples.iter_mut().zip(chunks) {
                    *slot = f32::from_le_bytes(*bytes);
                }
            }
        }

        self.cursor_frame = start_frame + frames as u64;
        Ok(frames)
    }
}

fn encode_wav_header(
    riff_size: u32,
    data_size: u32,
    sample_rate: u32,
    channels: u16,
    sample_format: WavSampleFormat,
) -> [u8; WAV_HEADER_BYTES] {
    let bits = sample_format.bits_per_sample();
    let block_align = channels * sample_format.bytes_per_sample();
    let byte_rate = sample_rate * u32::from(block_align);
    let tag = sample_format.format_tag();
    let mut header = [0u8; WAV_HEADER_BYTES];
    header[0..4].copy_from_slice(b"RIFF");
    header[4..8].copy_from_slice(&riff_size.to_le_bytes());
    header[8..12].copy_from_slice(b"WAVE");
    header[12..16].copy_from_slice(b"fmt ");
    header[16..20].copy_from_slice(&16u32.to_le_bytes());
    header[20..22].copy_from_slice(&tag.to_le_bytes());
    header[22..24].copy_from_slice(&channels.to_le_bytes());
    header[24..28].copy_from_slice(&sample_rate.to_le_bytes());
    header[28..32].copy_from_slice(&byte_rate.to_le_bytes());
    header[32..34].copy_from_slice(&block_align.to_le_bytes());
    header[34..36].copy_from_slice(&bits.to_le_bytes());
    header[36..40].copy_from_slice(b"data");
    header[40..44].copy_from_slice(&data_size.to_le_bytes());
    header
}

fn sample_to_i16(sample: f32) -> i16 {
    let clamped = if sample.is_nan() {
        0.0
    } else {
        sample.clamp(-1.0, 1.0)
    };
    let scaled = (clamped * 32_768.0).round();
    scaled.clamp(-32_768.0, 32_767.0) as i16
}

fn sample_to_i24(sample: f32) -> i32 {
    let clamped = if sample.is_nan() {
        0.0
    } else {
        sample.clamp(-1.0, 1.0)
    };
    let scaled = (clamped * 8_388_608.0).round();
    scaled.clamp(-8_388_608.0, 8_388_607.0) as i32
}

/// Streaming WAV writer implementing [`StreamWriteBackend`].
pub struct WavWriter {
    file: BufWriter<File>,
    format: StreamFormat,
    sample_format: WavSampleFormat,
    channels: usize,
    block_align: usize,
    data_bytes: u64,
    frames_written: u64,
    last_header_patch_bytes: u64,
    scratch: Vec<u8>,
    finalized: bool,
}

impl WavWriter {
    /// Creates a new WAV file and writes its placeholder 44-byte RIFF/WAVE header.
    pub fn create(
        path: impl AsRef<Path>,
        sample_rate: u32,
        channels: u16,
        sample_format: WavSampleFormat,
    ) -> Result<Self, StreamError> {
        if channels == 0 || channels > 16 {
            return Err(StreamError::InvalidFormat(format!(
                "channel count {channels} is outside the supported 1..=16 range"
            )));
        }
        if sample_rate == 0 {
            return Err(StreamError::InvalidFormat(
                "sample rate must be greater than zero".to_string(),
            ));
        }
        let block_align = channels
            .checked_mul(sample_format.bytes_per_sample())
            .ok_or_else(|| StreamError::InvalidFormat("block alignment overflow".to_string()))?;
        sample_rate
            .checked_mul(u32::from(block_align))
            .ok_or_else(|| StreamError::InvalidFormat("byte rate overflow".to_string()))?;

        let file = File::create(path)?;
        let mut writer = BufWriter::new(file);
        let header = encode_wav_header(0, 0, sample_rate, channels, sample_format);
        writer.write_all(&header)?;
        writer.flush()?;

        let format = StreamFormat {
            sample_rate,
            channels,
            total_frames: 0,
            bits_per_sample: sample_format.bits_per_sample(),
        };
        Ok(Self {
            file: writer,
            format,
            sample_format,
            channels: usize::from(channels),
            block_align: usize::from(block_align),
            data_bytes: 0,
            frames_written: 0,
            last_header_patch_bytes: 0,
            scratch: Vec::new(),
            finalized: false,
        })
    }

    pub fn sample_format(&self) -> WavSampleFormat {
        self.sample_format
    }

    pub fn frames_written(&self) -> u64 {
        self.frames_written
    }

    /// Patch the RIFF and data chunk sizes at their final header offsets,
    /// returning to EOF afterwards. Used both periodically during recording for
    /// crash durability and once in [`StreamWriteBackend::finalize`].
    fn write_header_sizes(&mut self) -> Result<(), StreamError> {
        let data_size = u32::try_from(self.data_bytes).map_err(|_| StreamError::BudgetExceeded)?;
        let riff_size = riff_size_for_data(self.data_bytes).ok_or(StreamError::BudgetExceeded)?;
        self.file.flush()?;
        let end = self.file.seek(SeekFrom::End(0))?;
        self.file.seek(SeekFrom::Start(4))?;
        self.file.write_all(&riff_size.to_le_bytes())?;
        self.file.seek(SeekFrom::Start(40))?;
        self.file.write_all(&data_size.to_le_bytes())?;
        self.file.seek(SeekFrom::Start(end))?;
        self.file.flush()?;
        Ok(())
    }
}

impl StreamWriteBackend for WavWriter {
    fn format(&self) -> StreamFormat {
        StreamFormat {
            total_frames: self.frames_written,
            ..self.format
        }
    }

    fn write_interleaved(&mut self, interleaved: &[f32]) -> Result<usize, StreamError> {
        if self.finalized {
            return Err(StreamError::Closed);
        }
        let frames = interleaved.len() / self.channels;
        if frames == 0 {
            return Ok(0);
        }
        let new_bytes = (frames as u64)
            .checked_mul(self.block_align as u64)
            .ok_or(StreamError::BudgetExceeded)?;
        let total_bytes = self
            .data_bytes
            .checked_add(new_bytes)
            .ok_or(StreamError::BudgetExceeded)?;
        if riff_size_for_data(total_bytes).is_none() {
            return Err(StreamError::BudgetExceeded);
        }

        let byte_len = frames * self.block_align;
        self.scratch.clear();
        self.scratch.reserve(byte_len);
        match self.sample_format {
            WavSampleFormat::Pcm16 => {
                for &sample in &interleaved[..frames * self.channels] {
                    self.scratch
                        .extend_from_slice(&sample_to_i16(sample).to_le_bytes());
                }
            }
            WavSampleFormat::Pcm24 => {
                for &sample in &interleaved[..frames * self.channels] {
                    let bytes = sample_to_i24(sample).to_le_bytes();
                    self.scratch.extend_from_slice(&bytes[..3]);
                }
            }
            WavSampleFormat::Float32 => {
                for &sample in &interleaved[..frames * self.channels] {
                    self.scratch.extend_from_slice(&sample.to_le_bytes());
                }
            }
        }
        self.file.write_all(&self.scratch)?;

        self.data_bytes = total_bytes;
        self.frames_written += frames as u64;
        if self.data_bytes.saturating_sub(self.last_header_patch_bytes)
            >= HEADER_PATCH_INTERVAL_BYTES
        {
            self.write_header_sizes()?;
            self.last_header_patch_bytes = self.data_bytes;
        }
        Ok(frames)
    }

    fn flush(&mut self) -> Result<(), StreamError> {
        self.file.flush()?;
        Ok(())
    }

    fn finalize(&mut self) -> Result<(), StreamError> {
        if self.finalized {
            return Ok(());
        }
        if self.data_bytes & 1 == 1 {
            self.file.flush()?;
            self.file.seek(SeekFrom::End(0))?;
            self.file.write_all(&[0u8])?;
        }
        self.write_header_sizes()?;
        self.file.get_ref().sync_all()?;
        self.finalized = true;
        Ok(())
    }
}

impl Drop for WavWriter {
    fn drop(&mut self) {
        if !self.finalized {
            let _ = self.finalize();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_wav_path(label: &str) -> std::path::PathBuf {
        static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let seq = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        std::env::temp_dir().join(format!(
            "manifold-wav-unit-{label}-{}-{seq}.wav",
            std::process::id()
        ))
    }

    fn signal(frames: usize, channels: usize) -> Vec<f32> {
        let mut samples = Vec::with_capacity(frames * channels);
        for frame in 0..frames {
            for channel in 0..channels {
                let phase = frame as f32 * 0.031 + channel as f32 * 0.4;
                samples.push(phase.sin() * 0.8);
            }
        }
        samples
    }

    fn read_all_frames(reader: &mut WavReader) -> Vec<f32> {
        let format = reader.format();
        let mut out = vec![0.0f32; format.total_frames as usize * format.channels as usize];
        if !out.is_empty() {
            let frames = reader.read_interleaved(0, &mut out).unwrap();
            assert_eq!(frames as u64, format.total_frames);
        }
        out
    }

    #[test]
    fn drop_without_finalize_recovers_all_samples() {
        let path = temp_wav_path("drop");
        let frames = 20_000usize;
        let samples = signal(frames, 2);
        {
            let mut writer = WavWriter::create(&path, 48_000, 2, WavSampleFormat::Float32).unwrap();
            assert_eq!(writer.write_interleaved(&samples).unwrap(), frames);
            // Intentionally drop without calling `finalize()`.
        }
        let mut reader = WavReader::open(&path).unwrap();
        assert_eq!(reader.format().total_frames, frames as u64);
        let decoded = read_all_frames(&mut reader);
        assert_eq!(decoded.len(), samples.len());
        for (expected, actual) in samples.iter().zip(decoded.iter()) {
            assert_eq!(expected.to_bits(), actual.to_bits());
        }
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn unfinalized_zero_size_header_and_periodic_patch_recover_frames() {
        // Below the periodic patch interval the header stays at the crash
        // placeholder (0/0), yet flushing samples must still be readable.
        let path = temp_wav_path("zero-header");
        let frames = 128usize;
        let samples = signal(frames, 2);
        let mut writer = WavWriter::create(&path, 48_000, 2, WavSampleFormat::Float32).unwrap();
        assert_eq!(writer.write_interleaved(&samples).unwrap(), frames);
        writer.flush().unwrap();
        std::mem::forget(writer); // simulate a crash before Drop/finalize

        let raw = std::fs::read(&path).unwrap();
        assert_eq!(&raw[4..8], &[0, 0, 0, 0]);
        assert_eq!(&raw[40..44], &[0, 0, 0, 0]);
        let mut reader = WavReader::open(&path).unwrap();
        assert_eq!(reader.format().total_frames, frames as u64);
        let decoded = read_all_frames(&mut reader);
        for (expected, actual) in samples.iter().zip(decoded.iter()) {
            assert_eq!(expected.to_bits(), actual.to_bits());
        }
        let _ = std::fs::remove_file(&path);

        // Crossing the periodic patch interval updates the header even without
        // finalize()/Drop running.
        let path = temp_wav_path("periodic-patch");
        let frames = 9_000usize; // 9_000 * 2ch * 4 bytes = 72_000 > 65_536
        let samples = signal(frames, 2);
        let mut writer = WavWriter::create(&path, 48_000, 2, WavSampleFormat::Float32).unwrap();
        assert_eq!(writer.write_interleaved(&samples).unwrap(), frames);
        writer.flush().unwrap();
        std::mem::forget(writer);

        let raw = std::fs::read(&path).unwrap();
        let riff_size = u32::from_le_bytes([raw[4], raw[5], raw[6], raw[7]]) as u64;
        let data_size = u32::from_le_bytes([raw[40], raw[41], raw[42], raw[43]]) as u64;
        assert_eq!(data_size, (frames * 2 * 4) as u64);
        assert_eq!(riff_size, data_size + 36);
        let mut reader = WavReader::open(&path).unwrap();
        assert_eq!(reader.format().total_frames, frames as u64);
        let decoded = read_all_frames(&mut reader);
        assert_eq!(decoded.len(), samples.len());
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn reader_recovers_placeholder_overlong_and_truncated_riff_sizes() {
        let frames = 97usize;
        let channels = 2usize;
        let samples = signal(frames, channels);
        let mut pcm = Vec::with_capacity(samples.len() * 2);
        for &sample in &samples {
            pcm.extend_from_slice(&sample_to_i16(sample).to_le_bytes());
        }
        let data_bytes = pcm.len();
        let header = encode_wav_header(
            (data_bytes + 36) as u32,
            data_bytes as u32,
            48_000,
            channels as u16,
            WavSampleFormat::Pcm16,
        );
        let mut valid = Vec::with_capacity(header.len() + pcm.len());
        valid.extend_from_slice(&header);
        valid.extend_from_slice(&pcm);

        let cases: [(&str, [u8; 4], [u8; 4], usize); 4] = [
            ("zero-zero", [0, 0, 0, 0], [0, 0, 0, 0], frames),
            (
                "overlong-riff",
                [0x00, 0x00, 0xFF, 0xFF],
                [0, 0, 0, 0],
                frames,
            ),
            (
                "overlong-data",
                [0, 0, 0, 0],
                [0xFF, 0xFF, 0xFF, 0x7F],
                frames,
            ),
            (
                "truncated-file",
                [0xFF, 0xFF, 0xFF, 0x7F],
                [0xFF, 0xFF, 0xFF, 0x7F],
                // Drop the final 3 bytes: only 96 complete 4-byte frames remain.
                frames - 1,
            ),
        ];

        for (label, riff_bytes, data_bytes_field, expected_frames) in cases {
            let path = temp_wav_path(label);
            let mut bytes = valid.clone();
            bytes[4..8].copy_from_slice(&riff_bytes);
            bytes[40..44].copy_from_slice(&data_bytes_field);
            if label == "truncated-file" {
                let new_len = bytes.len() - 3;
                bytes.truncate(new_len);
            }
            std::fs::write(&path, &bytes).unwrap();
            let mut reader = WavReader::open(&path).unwrap_or_else(|err| {
                panic!("{label} should recover, got {err}");
            });
            assert_eq!(
                reader.format().total_frames,
                expected_frames as u64,
                "{label}"
            );
            let decoded = read_all_frames(&mut reader);
            let expected_samples = &samples[..expected_frames * channels];
            let tolerance = 1.0 / 32_768.0;
            for (expected, actual) in expected_samples.iter().zip(decoded.iter()) {
                assert!(
                    (expected - actual).abs() <= tolerance,
                    "{label}: expected {expected}, got {actual}"
                );
            }
            let _ = std::fs::remove_file(&path);
        }
    }
}
