//! CPU rasterizer for egui's tessellated output.
//!
//! A plug-in view must not depend on the host's GL/Metal/D3D state, on a
//! driver being present, or on owning an event loop. egui already
//! tessellates everything (including anti-aliasing feathering) into coloured,
//! textured triangles, so drawing them into a plain RGBA buffer is all a
//! backend has to do. The same buffer is presented to an X11 window by the
//! Linux backend and inspected directly by tests.

use std::collections::HashMap;

use egui::epaint::{ClippedPrimitive, Primitive, TextureId, Vertex};
use egui::{Color32, TexturesDelta};

struct Texture {
    width: usize,
    height: usize,
    pixels: Vec<Color32>,
}

impl Texture {
    /// Bilinear sample of premultiplied texels at normalized `uv`.
    fn sample(&self, u: f32, v: f32) -> [f32; 4] {
        let x = (u * self.width as f32 - 0.5).clamp(0.0, (self.width - 1) as f32);
        let y = (v * self.height as f32 - 0.5).clamp(0.0, (self.height - 1) as f32);
        let (x0, y0) = (x.floor() as usize, y.floor() as usize);
        let (x1, y1) = ((x0 + 1).min(self.width - 1), (y0 + 1).min(self.height - 1));
        let (fx, fy) = (x - x0 as f32, y - y0 as f32);
        let at = |px: usize, py: usize| self.pixels[py * self.width + px].to_array();
        let (a, b, c, d) = (at(x0, y0), at(x1, y0), at(x0, y1), at(x1, y1));
        let mut out = [0.0; 4];
        for channel in 0..4 {
            let top = a[channel] as f32 * (1.0 - fx) + b[channel] as f32 * fx;
            let bottom = c[channel] as f32 * (1.0 - fx) + d[channel] as f32 * fx;
            out[channel] = (top * (1.0 - fy) + bottom * fy) / 255.0;
        }
        out
    }
}

/// An RGBA framebuffer (premultiplied, gamma space, as egui paints) plus the
/// textures egui has uploaded.
pub struct Raster {
    width: usize,
    height: usize,
    pixels: Vec<[f32; 4]>,
    textures: HashMap<TextureId, Texture>,
}

impl Raster {
    pub fn new(width: usize, height: usize) -> Self {
        Self {
            width,
            height,
            pixels: vec![[0.0; 4]; width * height],
            textures: HashMap::new(),
        }
    }

    pub fn size(&self) -> (usize, usize) {
        (self.width, self.height)
    }

    pub fn resize(&mut self, width: usize, height: usize) {
        let width = width.max(1);
        let height = height.max(1);
        if self.width == width && self.height == height {
            return;
        }
        self.width = width;
        self.height = height;
        self.pixels.resize(width * height, [0.0; 4]);
    }

    /// The frame as 8-bit RGBA.
    pub fn rgba(&self) -> impl Iterator<Item = [u8; 4]> + '_ {
        self.pixels
            .iter()
            .map(|pixel| pixel.map(|c| (c.clamp(0.0, 1.0) * 255.0 + 0.5) as u8))
    }

    pub fn update_textures(&mut self, delta: &TexturesDelta) {
        for (id, change) in delta
            .set
            .iter()
            .flat_map(|(id, changes)| changes.iter().map(move |c| (id, c)))
        {
            let egui::ImageData::Color(image) = &change.image;
            let [width, height] = image.size;
            match change.pos {
                None => {
                    self.textures.insert(
                        *id,
                        Texture {
                            width,
                            height,
                            pixels: image.pixels.clone(),
                        },
                    );
                }
                Some([left, top]) => {
                    let Some(texture) = self.textures.get_mut(id) else {
                        continue;
                    };
                    for row in 0..height {
                        let y = top + row;
                        if y >= texture.height {
                            break;
                        }
                        for column in 0..width {
                            let x = left + column;
                            if x < texture.width {
                                texture.pixels[y * texture.width + x] =
                                    image.pixels[row * width + column];
                            }
                        }
                    }
                }
            }
        }
        for id in &delta.free {
            self.textures.remove(id);
        }
    }

    /// Clear to `background` and draw one frame of tessellated primitives.
    pub fn paint(
        &mut self,
        primitives: &[ClippedPrimitive],
        pixels_per_point: f32,
        background: Color32,
    ) {
        let clear = background.to_array().map(|c| c as f32 / 255.0);
        self.pixels.fill(clear);
        for primitive in primitives {
            let Primitive::Mesh(mesh) = &primitive.primitive else {
                continue;
            };
            let clip = primitive.clip_rect;
            let clip = [
                (clip.min.x * pixels_per_point).round().max(0.0) as usize,
                (clip.min.y * pixels_per_point).round().max(0.0) as usize,
                ((clip.max.x * pixels_per_point).round().max(0.0) as usize).min(self.width),
                ((clip.max.y * pixels_per_point).round().max(0.0) as usize).min(self.height),
            ];
            if clip[0] >= clip[2] || clip[1] >= clip[3] {
                continue;
            }
            let texture = self.textures.get(&mesh.texture_id);

            for corners in mesh.indices.as_chunks::<3>().0 {
                let vertex = |i: u32| mesh.vertices.get(i as usize).copied();
                let (Some(a), Some(b), Some(c)) =
                    (vertex(corners[0]), vertex(corners[1]), vertex(corners[2]))
                else {
                    continue;
                };
                triangle(
                    &mut self.pixels,
                    self.width,
                    [a, b, c],
                    pixels_per_point,
                    clip,
                    texture,
                );
            }
        }
    }
}

fn triangle(
    pixels: &mut [[f32; 4]],
    width: usize,
    v: [Vertex; 3],
    scale: f32,
    clip: [usize; 4],
    texture: Option<&Texture>,
) {
    let p = v.map(|vertex| (vertex.pos.x * scale, vertex.pos.y * scale));
    let area = (p[1].0 - p[0].0) * (p[2].1 - p[0].1) - (p[1].1 - p[0].1) * (p[2].0 - p[0].0);
    if area.abs() < f32::EPSILON {
        return;
    }
    let min_x = p
        .iter()
        .map(|q| q.0)
        .fold(f32::MAX, f32::min)
        .floor()
        .max(clip[0] as f32);
    let min_y = p
        .iter()
        .map(|q| q.1)
        .fold(f32::MAX, f32::min)
        .floor()
        .max(clip[1] as f32);
    let max_x = p
        .iter()
        .map(|q| q.0)
        .fold(f32::MIN, f32::max)
        .ceil()
        .min(clip[2] as f32);
    let max_y = p
        .iter()
        .map(|q| q.1)
        .fold(f32::MIN, f32::max)
        .ceil()
        .min(clip[3] as f32);
    if min_x >= max_x || min_y >= max_y {
        return;
    }
    let colours = v.map(|vertex| vertex.color.to_array().map(|c| c as f32 / 255.0));
    // Solid fills all point at the white texel; skip sampling for them.
    let uniform_uv = v[0].uv == v[1].uv && v[1].uv == v[2].uv;
    let flat_texel = texture
        .filter(|_| uniform_uv)
        .map(|t| t.sample(v[0].uv.x, v[0].uv.y));
    let edge = |a: (f32, f32), b: (f32, f32), x: f32, y: f32| {
        (b.0 - a.0) * (y - a.1) - (b.1 - a.1) * (x - a.0)
    };
    for y in min_y as usize..max_y as usize {
        let py = y as f32 + 0.5;
        for x in min_x as usize..max_x as usize {
            let px = x as f32 + 0.5;
            let w0 = edge(p[1], p[2], px, py) / area;
            let w1 = edge(p[2], p[0], px, py) / area;
            let w2 = edge(p[0], p[1], px, py) / area;
            if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 {
                continue;
            }
            let mut source = [0.0; 4];
            for (channel, value) in source.iter_mut().enumerate() {
                *value =
                    colours[0][channel] * w0 + colours[1][channel] * w1 + colours[2][channel] * w2;
            }
            let texel = match (flat_texel, texture) {
                (Some(texel), _) => Some(texel),
                (None, Some(texture)) => Some(texture.sample(
                    v[0].uv.x * w0 + v[1].uv.x * w1 + v[2].uv.x * w2,
                    v[0].uv.y * w0 + v[1].uv.y * w1 + v[2].uv.y * w2,
                )),
                (None, None) => None,
            };
            if let Some(texel) = texel {
                for channel in 0..4 {
                    source[channel] *= texel[channel];
                }
            }
            let destination = &mut pixels[y * width + x];
            let keep = 1.0 - source[3];
            for channel in 0..4 {
                destination[channel] = source[channel] + destination[channel] * keep;
            }
        }
    }
}
