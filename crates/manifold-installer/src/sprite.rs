//! Fixed `198x244` RGBA8 protagonist sprite canvas with aspect-cover PNG
//! decoding, procedural geometric emblem fallback, scanline overlay, and
//! snare-reactive horizontal slice glitching directly in the pixel buffer.

use std::io::Cursor;

use manifold_installer_core::SkinSpec;

pub const ART_WIDTH: usize = 228;
pub const ART_HEIGHT: usize = 324;
pub const THUMB_WIDTH: usize = 290;
pub const THUMB_HEIGHT: usize = 136;

/// Decoded base RGBA8 sprite sized to exact `198x244` pixels.
#[derive(Clone)]
pub struct DecodedSprite {
    pixels: Vec<[u8; 4]>,
}

impl DecodedSprite {
    /// Decode PNG bytes and aspect-cover crop into `198x244` matching the pixel
    /// spec (`scale = max(198/w, 244/h)`, horizontally centered, `dy = min(0, (244-dh)*0.12)`).
    pub fn from_png_bytes(bytes: &[u8]) -> Option<Self> {
        let mut decoder = png::Decoder::new(Cursor::new(bytes));
        decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
        let mut reader = decoder.read_info().ok()?;
        let mut raw = vec![0u8; reader.output_buffer_size()?];
        let info = reader.next_frame(&mut raw).ok()?;
        let src_w = info.width as usize;
        let src_h = info.height as usize;
        if src_w == 0 || src_h == 0 {
            return None;
        }

        let mut src_rgba = vec![[0u8; 4]; src_w * src_h];
        match info.color_type {
            png::ColorType::Rgba => {
                for (i, chunk) in raw[..src_w * src_h * 4]
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .enumerate()
                {
                    src_rgba[i] = *chunk;
                }
            }
            png::ColorType::Rgb => {
                for (i, chunk) in raw[..src_w * src_h * 3]
                    .as_chunks::<3>()
                    .0
                    .iter()
                    .enumerate()
                {
                    src_rgba[i] = [chunk[0], chunk[1], chunk[2], 255];
                }
            }
            png::ColorType::GrayscaleAlpha => {
                for (i, chunk) in raw[..src_w * src_h * 2]
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .enumerate()
                {
                    src_rgba[i] = [chunk[0], chunk[0], chunk[0], chunk[1]];
                }
            }
            png::ColorType::Grayscale => {
                for (i, &g) in raw[..src_w * src_h].iter().enumerate() {
                    src_rgba[i] = [g, g, g, 255];
                }
            }
            _ => return None,
        }

        let scale = (ART_WIDTH as f32 / src_w as f32).max(ART_HEIGHT as f32 / src_h as f32);
        let dw = src_w as f32 * scale;
        let dh = src_h as f32 * scale;
        let dx = (ART_WIDTH as f32 - dw) * 0.5;
        let dy = ((ART_HEIGHT as f32 - dh) * 0.12).min(0.0);

        let pixels = resample_cover(
            &src_rgba, src_w, src_h, ART_WIDTH, ART_HEIGHT, scale, dx, dy,
        );
        Some(Self { pixels })
    }

    /// Generate a crisp brand-neutral procedural geometric rack/waveform emblem
    /// themed to the active [`SkinSpec`] when no custom PNG sprite is provided.
    pub fn procedural_emblem(skin: &SkinSpec) -> Self {
        let mut pixels = vec![skin.colors.bg_panel; ART_WIDTH * ART_HEIGHT];
        let accent = skin.colors.accent;
        let accent_hi = skin.colors.accent_hi;
        let border = skin.colors.border_outer;
        let dim = skin.colors.border_inner;
        let text = skin.colors.text;

        let cx = ART_WIDTH as f32 * 0.5;
        let cy = ART_HEIGHT as f32 * 0.44;

        for y in 0..ART_HEIGHT {
            for x in 0..ART_WIDTH {
                let mut col = skin.colors.bg_panel;
                // Subtle diagonal blueprint grid
                if (x % 18 == 0) || (y % 18 == 0) {
                    col = blend(col, dim, 0.25);
                }

                // Concentric resonator rings
                let dx = x as f32 - cx;
                let dy = y as f32 - cy;
                let r = (dx * dx + dy * dy).sqrt();
                let angle = dy.atan2(dx);

                if (r - 82.0).abs() < 1.8 {
                    col = blend(col, border, 0.85);
                } else if (r - 64.0).abs() < 2.2 {
                    let dash = ((angle * 12.0).sin() > -0.15) as u8;
                    if dash == 1 {
                        col = accent;
                    }
                } else if (r - 42.0).abs() < 1.6 {
                    col = accent_hi;
                } else if r < 82.0 {
                    let radial = ((82.0 - r) / 82.0).powf(1.8);
                    col = blend(col, accent, radial * 0.16);
                }

                // Inner isometric diamond / prism silhouette
                let manhattan = dx.abs() * 0.92 + dy.abs() * 0.65;
                if (manhattan - 32.0).abs() < 2.0 {
                    col = text;
                } else if manhattan < 30.0 && (dx.abs() < 2.0 || dy.abs() < 2.0) {
                    col = blend(col, accent_hi, 0.7);
                }

                // Lower technical horizon bars
                if (256..304).contains(&y) && (18..ART_WIDTH - 18).contains(&x) {
                    let bar_idx = (x - 18) / 12;
                    let bar_local = (x - 18) % 12;
                    if bar_local < 7 {
                        let bar_h = 10 + ((bar_idx * 17 + 7) % 34);
                        if y >= 304 - bar_h {
                            col = if bar_idx % 3 == 0 { accent_hi } else { border };
                        }
                    }
                }

                pixels[y * ART_WIDTH + x] = col;
            }
        }
        Self { pixels }
    }

    /// Composite scanlines + snare-reactive horizontal slice glitch directly into
    /// an `egui::ColorImage` RGBA buffer.
    pub fn render_frame(
        &self,
        skin: &SkinSpec,
        phase: f32,
        snare_energy: f32,
        out_rgba: &mut Vec<[u8; 4]>,
    ) {
        out_rgba.resize(ART_WIDTH * ART_HEIGHT, [0, 0, 0, 255]);
        out_rgba.copy_from_slice(&self.pixels);

        // Snare-reactive horizontal slice glitch (exact parity with verified spec:
        // 3 slices shifted by sin(phase*17 + s) * energy * 16 when energy > 0.25).
        let energy = snare_energy.clamp(0.0, 1.0);
        if energy > 0.25 {
            for s in 0..3usize {
                let sy = ((phase * 53.0 + (s as f32) * 71.0) as usize) % (ART_HEIGHT - 24);
                let sh = 6 + ((s * 7) % 14);
                let shift = ((phase * 17.0 + s as f32).sin() * (energy * 16.0)).round() as isize;
                if shift == 0 {
                    continue;
                }
                for row in sy..(sy + sh).min(ART_HEIGHT) {
                    let row_start = row * ART_WIDTH;
                    for x in 0..ART_WIDTH {
                        let src_x =
                            (x as isize - shift).clamp(0, (ART_WIDTH - 1) as isize) as usize;
                        let mut px = self.pixels[row_start + src_x];
                        // Subtle chromatic edge accent on glitch slices
                        if s == 0 {
                            px[0] = px[0].saturating_add((energy * 36.0) as u8);
                        } else if s == 2 {
                            px[2] = px[2].saturating_add((energy * 28.0) as u8);
                        }
                        out_rgba[row_start + x] = px;
                    }
                }
            }
        }

        // Scanline overlay matching skin.scanline_alpha
        let alpha = skin.scanline_alpha.clamp(0.0, 0.85);
        if alpha > 0.005 {
            let keep = 1.0 - alpha;
            for y in (0..ART_HEIGHT).step_by(2) {
                let row = y * ART_WIDTH;
                for px in &mut out_rgba[row..row + ART_WIDTH] {
                    px[0] = (px[0] as f32 * keep) as u8;
                    px[1] = (px[1] as f32 * keep) as u8;
                    px[2] = (px[2] as f32 * keep) as u8;
                }
            }
        }
    }
}

#[inline]
fn blend(base: [u8; 4], over: [u8; 4], alpha: f32) -> [u8; 4] {
    let inv = 1.0 - alpha;
    [
        (base[0] as f32 * inv + over[0] as f32 * alpha) as u8,
        (base[1] as f32 * inv + over[1] as f32 * alpha) as u8,
        (base[2] as f32 * inv + over[2] as f32 * alpha) as u8,
        255,
    ]
}

#[allow(clippy::too_many_arguments)]
fn resample_cover(
    src_rgba: &[[u8; 4]],
    src_w: usize,
    src_h: usize,
    dst_w: usize,
    dst_h: usize,
    scale: f32,
    dx: f32,
    dy: f32,
) -> Vec<[u8; 4]> {
    let mut pixels = vec![[0u8; 4]; dst_w * dst_h];
    for y in 0..dst_h {
        let sy = ((y as f32 - dy) / scale).clamp(0.0, (src_h - 1) as f32);
        let y0 = sy.floor() as usize;
        let y1 = (y0 + 1).min(src_h - 1);
        let fy = sy - y0 as f32;
        for x in 0..dst_w {
            let sx = ((x as f32 - dx) / scale).clamp(0.0, (src_w - 1) as f32);
            let x0 = sx.floor() as usize;
            let x1 = (x0 + 1).min(src_w - 1);
            let fx = sx - x0 as f32;

            let a = src_rgba[y0 * src_w + x0];
            let b = src_rgba[y0 * src_w + x1];
            let c = src_rgba[y1 * src_w + x0];
            let d = src_rgba[y1 * src_w + x1];

            let mut out = [0u8; 4];
            for ch in 0..4 {
                let top = a[ch] as f32 * (1.0 - fx) + b[ch] as f32 * fx;
                let bot = c[ch] as f32 * (1.0 - fx) + d[ch] as f32 * fx;
                out[ch] = (top * (1.0 - fy) + bot * fy).round().clamp(0.0, 255.0) as u8;
            }
            pixels[y * dst_w + x] = out;
        }
    }
    pixels
}

/// Generate a crisp procedural `236x102` plugin inspector thumbnail when a
/// remote `previewUrl` PNG hasn't loaded (or in offline mode).
pub fn procedural_inspector_thumb(slug: &str, skin: &SkinSpec) -> Vec<u8> {
    let seed: u32 = slug.bytes().fold(0x811c_9dc5u32, |acc, b| {
        acc.wrapping_mul(16_777_619) ^ b as u32
    });
    let freq = 0.032 + ((seed & 0x3f) as f32) * 0.0012;
    let phase_off = ((seed >> 8) & 0xff) as f32 * 0.04;
    let harmonics = 2 + ((seed >> 6) % 4) as usize;
    let mut flat = Vec::with_capacity(THUMB_WIDTH * THUMB_HEIGHT * 4);

    for y in 0..THUMB_HEIGHT {
        let ny = (y as f32 / THUMB_HEIGHT as f32) * 2.0 - 1.0;
        for x in 0..THUMB_WIDTH {
            let mut col = skin.colors.bg_panel;
            if x % 24 == 0 || y % 20 == 0 {
                col = blend(col, skin.colors.border_inner, 0.45);
            }
            let mut wave = 0.0f32;
            for h in 1..=harmonics {
                let hf = h as f32;
                wave += ((x as f32 * freq * hf) + (phase_off * hf)).sin() / hf;
            }
            wave *= 0.48;
            let dist = (ny - wave).abs();
            if dist < 0.045 {
                col = skin.colors.accent_hi;
            } else if dist < 0.12 {
                col = blend(col, skin.colors.accent, (0.12 - dist) / 0.12 * 0.65);
            } else if ny > wave && ny < 0.92 {
                col = blend(col, skin.colors.accent, 0.10);
            }
            flat.extend_from_slice(&col);
        }
    }
    flat
}
