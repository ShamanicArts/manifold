//! RIFF 24-bit WAV encoder/decoder with embedded `DFRM` recipe chunk and pre-tag SHA-256.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;

use sha2::{Digest, Sha256};

use crate::port::{GeneratedAudio, detect_onset_frame};

/// Canonical RIFF FourCC chunk tag for Drumform / neural recipe JSON metadata.
pub const DFRM_FOURCC: [u8; 4] = *b"DFRM";

/// Maximum accepted WAV file size on decode (32 MiB).
pub const MAX_WAV_BYTES: usize = 32 * 1024 * 1024;

/// Maximum RIFF chunks walked before rejecting a malformed/adversarial file.
pub const MAX_RIFF_CHUNKS: usize = 256;

/// Maximum UTF-8 JSON recipe payload size in bytes (64 KiB).
pub const MAX_RECIPE_BYTES: usize = 65_536;

/// Maximum signed 24-bit positive integer (`2^23 - 1`), matching Drumform's PCM scaling.
const PCM24_SCALE: f64 = 8_388_607.0;

/// Standard `WAVE_FORMAT_EXTENSIBLE` PCM SubFormat GUID.
const SUBFORMAT_PCM: [u8; 16] = [
    0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x10, 0x00, 0x80, 0x00, 0x00, 0xaa, 0x00, 0x38, 0x9b, 0x71,
];

/// Standard `WAVE_FORMAT_EXTENSIBLE` IEEE float SubFormat GUID.
const SUBFORMAT_IEEE_FLOAT: [u8; 16] = [
    0x03, 0x00, 0x00, 0x00, 0x00, 0x00, 0x10, 0x00, 0x80, 0x00, 0x00, 0xaa, 0x00, 0x38, 0x9b, 0x71,
];

/// Errors returned by WAV/recipe encoding and decoding.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WavError {
    InvalidAudio(String),
    RecipeTooLarge { len: usize, max: usize },
    InvalidRecipeJson(String),
    FileTooLarge { len: usize, max: usize },
    TooManyChunks { limit: usize },
    MalformedRiff(String),
    UnsupportedFormat(String),
    InvalidRecipeUtf8,
}

impl fmt::Display for WavError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidAudio(msg) => write!(f, "invalid audio buffer: {msg}"),
            Self::RecipeTooLarge { len, max } => {
                write!(f, "recipe chunk size {len} exceeds maximum {max} bytes")
            }
            Self::InvalidRecipeJson(msg) => write!(f, "invalid recipe JSON: {msg}"),
            Self::FileTooLarge { len, max } => {
                write!(f, "WAV size {len} exceeds maximum {max} bytes")
            }
            Self::TooManyChunks { limit } => {
                write!(f, "RIFF chunk count exceeds safety limit of {limit}")
            }
            Self::MalformedRiff(msg) => write!(f, "malformed RIFF/WAVE data: {msg}"),
            Self::UnsupportedFormat(msg) => write!(f, "unsupported WAV format: {msg}"),
            Self::InvalidRecipeUtf8 => f.write_str("recipe chunk is not valid UTF-8"),
        }
    }
}

impl std::error::Error for WavError {}

/// Quantize a normalized `f32` sample into signed 24-bit integer space `[-8388607, 8388607]`.
#[inline]
pub fn quantize_pcm24(sample: f32) -> i32 {
    let clamped = if sample.is_finite() {
        sample.clamp(-1.0, 1.0)
    } else {
        0.0
    };
    (f64::from(clamped) * PCM24_SCALE).round() as i32
}

/// Round-trip a sample through 24-bit signed PCM quantization and back to `f32`.
#[inline]
pub fn quantize_sample_24bit(sample: f32) -> f32 {
    (f64::from(quantize_pcm24(sample)) / PCM24_SCALE) as f32
}

fn validate_audio_params(
    sample_rate: u32,
    channels: u16,
    sample_count: usize,
) -> Result<u32, WavError> {
    if sample_rate == 0 {
        return Err(WavError::InvalidAudio("sample_rate must be > 0".into()));
    }
    if channels != 1 && channels != 2 {
        return Err(WavError::InvalidAudio(format!(
            "channels must be 1 or 2, got {channels}"
        )));
    }
    if !sample_count.is_multiple_of(usize::from(channels)) {
        return Err(WavError::InvalidAudio(
            "sample count is not a multiple of channel count".into(),
        ));
    }
    let data_bytes = sample_count
        .checked_mul(3)
        .ok_or_else(|| WavError::InvalidAudio("PCM byte length overflow".into()))?;
    let total_pre_tag = 44usize
        .checked_add(data_bytes)
        .ok_or_else(|| WavError::InvalidAudio("WAV size overflow".into()))?;
    if total_pre_tag > MAX_WAV_BYTES {
        return Err(WavError::FileTooLarge {
            len: total_pre_tag,
            max: MAX_WAV_BYTES,
        });
    }
    u32::try_from(data_bytes).map_err(|_| WavError::InvalidAudio("WAV data exceeds u32".into()))
}

fn write_wav_header(buf: &mut [u8; 44], sample_rate: u32, channels: u16, data_bytes: u32) {
    let block_align = channels * 3;
    let byte_rate = sample_rate.saturating_mul(u32::from(block_align));
    let riff_size = 36u32.saturating_add(data_bytes);

    buf[0..4].copy_from_slice(b"RIFF");
    buf[4..8].copy_from_slice(&riff_size.to_le_bytes());
    buf[8..12].copy_from_slice(b"WAVE");
    buf[12..16].copy_from_slice(b"fmt ");
    buf[16..20].copy_from_slice(&16u32.to_le_bytes());
    buf[20..22].copy_from_slice(&1u16.to_le_bytes()); // PCM
    buf[22..24].copy_from_slice(&channels.to_le_bytes());
    buf[24..28].copy_from_slice(&sample_rate.to_le_bytes());
    buf[28..32].copy_from_slice(&byte_rate.to_le_bytes());
    buf[32..34].copy_from_slice(&block_align.to_le_bytes());
    buf[34..36].copy_from_slice(&24u16.to_le_bytes());
    buf[36..40].copy_from_slice(b"data");
    buf[40..44].copy_from_slice(&data_bytes.to_le_bytes());
}

fn hex_lower(digest: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(digest.len() * 2);
    for &byte in digest {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}

/// Compute the canonical lowercase 64-hex SHA-256 of the pre-tag 24-bit WAV
/// (44-byte RIFF/WAVE header + 24-bit signed LE `data` payload, before any metadata chunks).
pub fn compute_pre_tag_wav_sha256(
    sample_rate: u32,
    channels: u16,
    samples: &[f32],
) -> Result<String, WavError> {
    let data_bytes = validate_audio_params(sample_rate, channels, samples.len())?;
    let mut header = [0u8; 44];
    write_wav_header(&mut header, sample_rate, channels, data_bytes);

    let mut hasher = Sha256::new();
    hasher.update(header);
    let mut chunk = [0u8; 3 * 256];
    for group in samples.chunks(256) {
        let mut idx = 0usize;
        for &sample in group {
            let v = quantize_pcm24(sample);
            chunk[idx] = v as u8;
            chunk[idx + 1] = (v >> 8) as u8;
            chunk[idx + 2] = (v >> 16) as u8;
            idx += 3;
        }
        hasher.update(&chunk[..idx]);
    }
    Ok(hex_lower(&hasher.finalize()))
}

fn prepare_compact_recipe(recipe_json: &str) -> Result<String, WavError> {
    let parsed: serde_json::Value = serde_json::from_str(recipe_json)
        .map_err(|err| WavError::InvalidRecipeJson(err.to_string()))?;
    let compact = if recipe_json.contains('\n') || recipe_json.contains('\r') {
        serde_json::to_string(&parsed)
            .map_err(|err| WavError::InvalidRecipeJson(err.to_string()))?
    } else {
        recipe_json.to_owned()
    };
    if compact.len() > MAX_RECIPE_BYTES {
        return Err(WavError::RecipeTooLarge {
            len: compact.len(),
            max: MAX_RECIPE_BYTES,
        });
    }
    Ok(compact)
}

/// Encode `audio` as a 24-bit signed LE RIFF WAV, optionally appending a recipe chunk
/// (`chunk_fourcc`, typically `Some(DFRM_FOURCC)`), and return `(wav_bytes, pre_tag_sha256)`.
pub fn encode_wav_24bit_with_digest(
    audio: &GeneratedAudio,
    chunk_fourcc: Option<[u8; 4]>,
) -> Result<(Vec<u8>, String), WavError> {
    let data_bytes = validate_audio_params(audio.sample_rate, audio.channels, audio.samples.len())?;
    let data_len = data_bytes as usize;

    let recipe = match chunk_fourcc {
        Some(fourcc) if !audio.recipe_json.is_empty() => {
            Some((fourcc, prepare_compact_recipe(&audio.recipe_json)?))
        }
        _ => None,
    };

    let extra_cap = recipe.as_ref().map_or(0, |(_, text)| {
        (data_len & 1) + 8 + text.len() + (text.len() & 1)
    });
    let total_cap = 44usize
        .checked_add(data_len)
        .and_then(|n| n.checked_add(extra_cap))
        .ok_or_else(|| WavError::InvalidAudio("WAV byte size overflow".into()))?;
    if total_cap > MAX_WAV_BYTES {
        return Err(WavError::FileTooLarge {
            len: total_cap,
            max: MAX_WAV_BYTES,
        });
    }

    let mut out = Vec::with_capacity(total_cap);
    let mut header = [0u8; 44];
    write_wav_header(&mut header, audio.sample_rate, audio.channels, data_bytes);
    out.extend_from_slice(&header);

    for &sample in audio.samples.iter() {
        let v = quantize_pcm24(sample);
        out.push(v as u8);
        out.push((v >> 8) as u8);
        out.push((v >> 16) as u8);
    }

    // Compute canonical SHA-256 over the pre-tag 44-byte header + `data` chunk BEFORE tagging.
    let wave_digest = hex_lower(&Sha256::digest(&out));

    if let Some((fourcc, compact_recipe)) = recipe {
        if (data_len & 1) == 1 {
            out.push(0x00);
        }
        let recipe_bytes = compact_recipe.as_bytes();
        let recipe_len =
            u32::try_from(recipe_bytes.len()).map_err(|_| WavError::RecipeTooLarge {
                len: recipe_bytes.len(),
                max: MAX_RECIPE_BYTES,
            })?;
        out.extend_from_slice(&fourcc);
        out.extend_from_slice(&recipe_len.to_le_bytes());
        out.extend_from_slice(recipe_bytes);
        if (recipe_bytes.len() & 1) == 1 {
            out.push(0x00);
        }
        let total_riff_size = u32::try_from(out.len() - 8)
            .map_err(|_| WavError::InvalidAudio("RIFF chunk exceeds u32".into()))?;
        out[4..8].copy_from_slice(&total_riff_size.to_le_bytes());
    }

    Ok((out, wave_digest))
}

/// Encode `audio` as a 24-bit signed LE RIFF WAV with optional metadata chunk (e.g. `Some(*b"DFRM")`).
pub fn encode_wav_24bit(
    audio: &GeneratedAudio,
    chunk_fourcc: Option<[u8; 4]>,
) -> Result<Vec<u8>, WavError> {
    encode_wav_24bit_with_digest(audio, chunk_fourcc).map(|(bytes, _)| bytes)
}

#[derive(Clone, Copy)]
enum SampleFormat {
    Pcm16,
    Pcm24,
    Float32,
}

#[derive(Clone, Copy)]
struct WavFmt {
    channels: u16,
    sample_rate: u32,
    format: SampleFormat,
}

fn parse_fmt_chunk(chunk: &[u8]) -> Result<WavFmt, WavError> {
    if chunk.len() < 16 {
        return Err(WavError::MalformedRiff(
            "fmt chunk shorter than 16 bytes".into(),
        ));
    }
    let raw_tag = u16::from_le_bytes([chunk[0], chunk[1]]);
    let channels = u16::from_le_bytes([chunk[2], chunk[3]]);
    let sample_rate = u32::from_le_bytes([chunk[4], chunk[5], chunk[6], chunk[7]]);
    let bits_per_sample = u16::from_le_bytes([chunk[14], chunk[15]]);

    if channels != 1 && channels != 2 {
        return Err(WavError::UnsupportedFormat(format!(
            "unsupported channel count {channels}"
        )));
    }
    if sample_rate == 0 {
        return Err(WavError::MalformedRiff("sample_rate is zero".into()));
    }

    let format_tag = if raw_tag == 0xFFFE {
        if chunk.len() < 40 {
            return Err(WavError::MalformedRiff(
                "WAVE_FORMAT_EXTENSIBLE fmt chunk shorter than 40 bytes".into(),
            ));
        }
        let subformat = &chunk[24..40];
        if subformat == SUBFORMAT_PCM {
            1u16
        } else if subformat == SUBFORMAT_IEEE_FLOAT {
            3u16
        } else {
            return Err(WavError::UnsupportedFormat(
                "unsupported WAVE_FORMAT_EXTENSIBLE SubFormat".into(),
            ));
        }
    } else {
        raw_tag
    };

    let format = match (format_tag, bits_per_sample) {
        (1, 16) => SampleFormat::Pcm16,
        (1, 24) => SampleFormat::Pcm24,
        (3, 32) => SampleFormat::Float32,
        _ => {
            return Err(WavError::UnsupportedFormat(format!(
                "unsupported WAV format tag {format_tag} with {bits_per_sample}-bit samples"
            )));
        }
    };

    Ok(WavFmt {
        channels,
        sample_rate,
        format,
    })
}

fn extract_controls_from_recipe(recipe: Option<&str>) -> BTreeMap<String, f32> {
    let mut controls = BTreeMap::new();
    let Some(text) = recipe else {
        return controls;
    };
    let Ok(val) = serde_json::from_str::<serde_json::Value>(text) else {
        return controls;
    };
    if let Some(obj) = val.get("controls").and_then(serde_json::Value::as_object) {
        for (k, v) in obj {
            if let Some(n) = v.as_f64()
                && n.is_finite()
            {
                controls.insert(k.clone(), n as f32);
            }
        }
    }
    controls
}

/// Decode a RIFF/WAVE buffer (16-bit PCM, 24-bit PCM, or 32-bit IEEE float, mono or stereo)
/// along with an optional recipe chunk matching `chunk_fourcc` (e.g. `*b"DFRM"`).
///
/// Enforces maximum file size (32 MiB), maximum 256 RIFF chunks, and maximum 64 KiB recipe chunk.
/// Computes the canonical pre-tag 24-bit WAV `audio_sha256` and `onset_frame`.
pub fn decode_wav_with_recipe(
    bytes: &[u8],
    chunk_fourcc: [u8; 4],
) -> Result<(GeneratedAudio, Option<String>), WavError> {
    if bytes.len() > MAX_WAV_BYTES {
        return Err(WavError::FileTooLarge {
            len: bytes.len(),
            max: MAX_WAV_BYTES,
        });
    }
    if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err(WavError::MalformedRiff("missing RIFF/WAVE header".into()));
    }

    let riff_size = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]) as usize;
    if riff_size < 4 {
        return Err(WavError::MalformedRiff(
            "RIFF size smaller than WAVE tag".into(),
        ));
    }
    let riff_end = 8usize
        .checked_add(riff_size)
        .ok_or_else(|| WavError::MalformedRiff("RIFF size overflow".into()))?;
    if riff_end > bytes.len() {
        return Err(WavError::MalformedRiff(
            "RIFF size extends past end of buffer".into(),
        ));
    }

    let mut fmt_info: Option<WavFmt> = None;
    let mut data_slice: Option<&[u8]> = None;
    let mut recipe: Option<String> = None;

    let mut offset = 12usize;
    let mut chunks_seen = 0usize;
    while offset < riff_end {
        if chunks_seen >= MAX_RIFF_CHUNKS {
            return Err(WavError::TooManyChunks {
                limit: MAX_RIFF_CHUNKS,
            });
        }
        chunks_seen += 1;

        if offset + 8 > riff_end {
            return Err(WavError::MalformedRiff(
                "truncated RIFF chunk header".into(),
            ));
        }
        let id: [u8; 4] = bytes[offset..offset + 4].try_into().unwrap();
        let chunk_len = u32::from_le_bytes([
            bytes[offset + 4],
            bytes[offset + 5],
            bytes[offset + 6],
            bytes[offset + 7],
        ]) as usize;
        let payload_start = offset + 8;
        let payload_end = payload_start
            .checked_add(chunk_len)
            .ok_or_else(|| WavError::MalformedRiff("RIFF chunk length overflow".into()))?;
        if payload_end > riff_end {
            return Err(WavError::MalformedRiff(
                "RIFF chunk payload extends past RIFF boundary".into(),
            ));
        }

        let payload = &bytes[payload_start..payload_end];
        if &id == b"fmt " {
            fmt_info = Some(parse_fmt_chunk(payload)?);
        } else if &id == b"data" {
            data_slice = Some(payload);
        } else if id == chunk_fourcc {
            if chunk_len > MAX_RECIPE_BYTES {
                return Err(WavError::RecipeTooLarge {
                    len: chunk_len,
                    max: MAX_RECIPE_BYTES,
                });
            }
            let text = std::str::from_utf8(payload).map_err(|_| WavError::InvalidRecipeUtf8)?;
            recipe = Some(text.to_owned());
        }

        let padded_end = payload_end.saturating_add(chunk_len & 1);
        offset = padded_end.min(riff_end);
    }

    let fmt_info = fmt_info.ok_or_else(|| WavError::MalformedRiff("missing fmt chunk".into()))?;
    let data = data_slice.ok_or_else(|| WavError::MalformedRiff("missing data chunk".into()))?;

    let bytes_per_sample = match fmt_info.format {
        SampleFormat::Pcm16 => 2usize,
        SampleFormat::Pcm24 => 3usize,
        SampleFormat::Float32 => 4usize,
    };
    let frame_bytes = bytes_per_sample * usize::from(fmt_info.channels);
    if !data.len().is_multiple_of(frame_bytes) {
        return Err(WavError::MalformedRiff(
            "data chunk length is not aligned to sample frame size".into(),
        ));
    }

    let sample_count = data.len() / bytes_per_sample;
    let mut samples = Vec::with_capacity(sample_count);
    match fmt_info.format {
        SampleFormat::Pcm16 => {
            for &frame in data.as_chunks::<2>().0 {
                let raw = i16::from_le_bytes(frame);
                samples.push((f64::from(raw) / 32768.0) as f32);
            }
        }
        SampleFormat::Pcm24 => {
            for &frame in data.as_chunks::<3>().0 {
                let raw = i32::from(frame[0])
                    | (i32::from(frame[1]) << 8)
                    | (i32::from(frame[2] as i8) << 16);
                let normalized = (f64::from(raw) / PCM24_SCALE).clamp(-1.0, 1.0) as f32;
                samples.push(normalized);
            }
        }
        SampleFormat::Float32 => {
            for &frame in data.as_chunks::<4>().0 {
                let raw = f32::from_le_bytes(frame);
                samples.push(if raw.is_finite() { raw } else { 0.0 });
            }
        }
    }

    let audio_sha256 =
        compute_pre_tag_wav_sha256(fmt_info.sample_rate, fmt_info.channels, &samples)?;
    let onset_frame = detect_onset_frame(&samples, fmt_info.channels);
    let controls = extract_controls_from_recipe(recipe.as_deref());
    let recipe_json = recipe.clone().unwrap_or_default();

    let audio = GeneratedAudio {
        sample_rate: fmt_info.sample_rate,
        channels: fmt_info.channels,
        samples: Arc::from(samples),
        onset_frame,
        recipe_json,
        audio_sha256,
        controls,
    };
    Ok((audio, recipe))
}
