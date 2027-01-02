//! Generic zero-WebView `egui 0.36` CPU-framebuffer host contract.
//!
//! Any downstream studio implements [`NativeInstallerApp`] and hands it to
//! [`crate::run_native_app`] (or drives [`NativeHostRunner`] directly in tests
//! or custom presenters) without writing any X11, Win32, or Cocoa boilerplate.

use std::sync::Arc;

use manifold_installer_core::InstallerPort;
use manifold_native_gui::egui::{
    Color32, Context, Event, Pos2, RawInput, Rect, TexturesDelta, Ui, Vec2, ViewportId,
    ViewportInfo,
};
use manifold_native_gui::raster::Raster;

/// Top-level window geometry and styling chosen by the consumer application.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeWindowConfig {
    pub title: String,
    pub width: u32,
    pub height: u32,
    pub resizable: bool,
    pub clear_color: [u8; 4],
}

impl NativeWindowConfig {
    pub fn new(title: impl Into<String>, width: u32, height: u32, resizable: bool) -> Self {
        Self {
            title: title.into(),
            width: width.max(160),
            height: height.max(120),
            resizable,
            clear_color: [24, 26, 30, 255],
        }
    }
}

/// Pluggable application trait hosted inside the zero-WebView CPU framebuffer.
pub trait NativeInstallerApp {
    /// Initial window title, dimensions, resizability, and clear color.
    fn window_config(&self) -> NativeWindowConfig;

    /// Render one `egui` frame and react to user input.
    fn update(&mut self, ui: &mut Ui, engine: &Arc<dyn InstallerPort>);

    /// Optional hook called once before the native window exits.
    fn on_close(&mut self) {}
}

/// Reusable `egui` + CPU `Raster` driver backing all three OS presenters and
/// offscreen verification tests.
pub struct NativeHostRunner<A: NativeInstallerApp> {
    ctx: Context,
    raster: Raster,
    app: A,
    engine: Arc<dyn InstallerPort>,
    config: NativeWindowConfig,
    pixels_per_point: f32,
}

impl<A: NativeInstallerApp> NativeHostRunner<A> {
    pub fn new(app: A, engine: Arc<dyn InstallerPort>) -> Self {
        let config = app.window_config();
        let raster = Raster::new(config.width as usize, config.height as usize);
        Self {
            ctx: Context::default(),
            raster,
            app,
            engine,
            config,
            pixels_per_point: 1.0,
        }
    }

    pub fn window_config(&self) -> &NativeWindowConfig {
        &self.config
    }

    /// Physical raster width in pixels.
    pub fn width(&self) -> u32 {
        self.raster.size().0 as u32
    }

    /// Physical raster height in pixels.
    pub fn height(&self) -> u32 {
        self.raster.size().1 as u32
    }

    /// Current display scale factor (`pixels_per_point`).
    pub fn pixels_per_point(&self) -> f32 {
        self.pixels_per_point
    }

    pub fn app(&self) -> &A {
        &self.app
    }

    pub fn app_mut(&mut self) -> &mut A {
        &mut self.app
    }

    /// Resize logical window size (ignored when `!config.resizable`).
    pub fn resize(&mut self, width: u32, height: u32) {
        if !self.config.resizable {
            return;
        }
        let w = width.max(160);
        let h = height.max(120);
        self.config.width = w;
        self.config.height = h;
        let phys_w = ((w as f32) * self.pixels_per_point).round().max(160.0) as usize;
        let phys_h = ((h as f32) * self.pixels_per_point).round().max(120.0) as usize;
        self.raster.resize(phys_w, phys_h);
    }

    /// Update backing scale factor (e.g. Cocoa Retina 2×) and optional logical
    /// size; scale changes always resize the physical raster even for fixed-size
    /// windows so logical point dimensions stay intact.
    pub fn set_scale_and_logical_size(&mut self, logical_w: u32, logical_h: u32, scale: f32) {
        let clamped_scale = if scale.is_finite() {
            scale.clamp(1.0, 4.0)
        } else {
            1.0
        };
        if self.config.resizable {
            self.config.width = logical_w.max(160);
            self.config.height = logical_h.max(120);
        }
        self.pixels_per_point = clamped_scale;
        let phys_w = ((self.config.width as f32) * clamped_scale)
            .round()
            .max(160.0) as usize;
        let phys_h = ((self.config.height as f32) * clamped_scale)
            .round()
            .max(120.0) as usize;
        self.raster.resize(phys_w, phys_h);
    }

    /// Run one `egui` frame and rasterize tessellated triangles into `self.raster`.
    pub fn step_frame(&mut self, events: Vec<Event>, time_secs: f64) {
        let logical_w = self.config.width as f32;
        let logical_h = self.config.height as f32;
        let mut raw_input = RawInput {
            screen_rect: Some(Rect::from_min_size(
                Pos2::ZERO,
                Vec2::new(logical_w, logical_h),
            )),
            time: Some(time_secs),
            events,
            ..RawInput::default()
        };
        raw_input.viewports.insert(
            ViewportId::ROOT,
            ViewportInfo {
                native_pixels_per_point: Some(self.pixels_per_point),
                ..ViewportInfo::default()
            },
        );

        let ctx = self.ctx.clone();
        let engine = Arc::clone(&self.engine);
        let mut output = ctx.run_ui(raw_input, |ui| {
            self.app.update(ui, &engine);
        });

        let ppp = output.pixels_per_point;
        let primitives = self.ctx.tessellate(output.shapes, ppp);

        // Apply texture uploads BEFORE painting, and defer texture frees until
        // AFTER painting so textures dropped on their final draw frame still render.
        let deferred_frees = std::mem::take(&mut output.textures_delta.free);
        self.raster.update_textures(&output.textures_delta);
        output.textures_delta.clear();

        let cc = self.config.clear_color;
        self.raster.paint(
            &primitives,
            ppp,
            Color32::from_rgba_unmultiplied(cc[0], cc[1], cc[2], cc[3]),
        );

        if !deferred_frees.is_empty() {
            let mut free_delta = TexturesDelta::default();
            free_delta.free = deferred_frees;
            self.raster.update_textures(&free_delta);
            free_delta.clear();
        }
    }

    /// Access the rasterized 8-bit RGBA framebuffer pixels.
    pub fn rgba(&self) -> impl Iterator<Item = [u8; 4]> + '_ {
        self.raster.rgba()
    }

    pub fn on_close(&mut self) {
        self.app.on_close();
    }
}
