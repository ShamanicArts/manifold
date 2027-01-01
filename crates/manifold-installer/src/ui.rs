//! Fixed `680x420` data-driven `egui 0.36` Studio Sync installer UI (`schemaVersion: 2`)
//! rendered straight into a CPU framebuffer (`manifold_native_gui::raster::Raster`).
//!
//! Zero WebKitGTK, zero WebView2, zero GTK, zero GPU driver required.
//!
//! Implements the exact locked `680x420` bone contract:
//! - Top bar (`680x28`): brand title, live skin toggle (`METAL`/`PC-98`/`MANGA`), `SFX`, `DIAG`.
//! - Left col (`196x338`): `182x244` RGBA sprite canvas (scanlines + snare glitch) + `182x74`
//!   operator/path box + `168x28` live SPSC oscilloscope.
//! - Right col (`484x338`):
//!   - `identifierStrip` (`274x32`): clean operator/node/rev strip + `SYNC` button (NO license key box).
//!   - `notificationArea` (`184x32`): clickable `● N DEV PINGS` badge jumping to `.NFO/LOG`.
//!   - `tabRail` (`464x22`): `[1] PAYLOADS`, `[2] PREFLIGHT`, `[3] .NFO/LOG`, `[4] DIP-SW`.
//!   - `viewport` (`464x258`):
//!     - `[1] PAYLOADS`: 2-column expandable collapsible group tree (`214x258`) + live Plugin
//!       Inspector (`250x258` with `236x102` thumbnail, tagline, scrollable `DEV NOTES`).
//!     - **Installing Takeover Mode** (same `464x258` viewport, ZERO resize): top `464x138`
//!       block-shaded monospace Unicode ASCII frames + bottom `464x120` live CLI payload stream.
//! - Footer (`680x54`): terminal ticker + 20-segment chunky progress bar + `INSCRIBE (N)` button.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::io::BufWriter;
use std::path::Path;
use std::sync::{Arc, mpsc};
use std::thread;

use manifold_installer_core::{
    AsciiPortalBuffer, AudioDeckPort, AudioDeckSnapshot, BoneRect, BrandAdapter,
    DEFAULT_PORTAL_COLS, DEFAULT_PORTAL_ROWS, DiagSwitchStatus, InscribeProgress, InscribeReport,
    InscribeRequest, InstallerManifest, InstallerPort, InstallerThemeSpec, ManifestPlugin,
    PluginFormat, PortalDeck, PortalKind, PortalOverlayStatus, PreflightReport, PreflightStatus,
    SkinSpec, TargetOs, tone_rgba,
};
use manifold_native_gui::egui::{
    self, Align2, Color32, ColorImage, Context, CornerRadius, Event, FontFamily, FontId, Key, Pos2,
    RawInput, Rect, ScrollArea, Sense, Stroke, StrokeKind, TextureHandle, TextureOptions, Ui,
    UiBuilder, Vec2,
};
use manifold_native_gui::raster::Raster;

use crate::sprite::{
    ART_HEIGHT, ART_WIDTH, DecodedSprite, THUMB_HEIGHT, THUMB_WIDTH, procedural_inspector_thumb,
};

pub const WINDOW_WIDTH: u32 = 820;
pub const WINDOW_HEIGHT: u32 = 520;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActiveTab {
    Payloads,
    Preflight,
    Terminal,
    Dip,
}

impl ActiveTab {
    pub fn from_id(id: &str) -> Self {
        match id {
            "preflight" => Self::Preflight,
            "terminal" => Self::Terminal,
            "dip" => Self::Dip,
            _ => Self::Payloads,
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::Payloads => "payloads",
            Self::Preflight => "preflight",
            Self::Terminal => "terminal",
            Self::Dip => "dip",
        }
    }
}

enum WorkerEvent {
    ManifestLoaded(Box<Result<(InstallerManifest, Option<InstallerThemeSpec>), String>>),
    InscribeProgress(InscribeProgress),
    InscribeFinished(Result<InscribeReport, String>),
}

/// Complete state & renderer for the zero-WebView fixed `680x420` installer UI.
pub struct InstallerApp {
    pub ctx: Context,
    pub raster: Raster,
    port: Arc<dyn InstallerPort>,
    brand: Arc<dyn BrandAdapter>,
    audio: Box<dyn AudioDeckPort>,
    theme: InstallerThemeSpec,
    active_skin: String,
    active_tab: ActiveTab,

    hub_origin: String,
    bearer_token: String,
    manifest: Option<InstallerManifest>,
    preflight: PreflightReport,
    diag_status: DiagSwitchStatus,

    selected_slugs: BTreeSet<String>,
    focused_slug: Option<String>,
    collapsed_groups: BTreeSet<String>,
    install_vst3: bool,
    install_clap: bool,

    install_mode: bool,
    install_cli_lines: Vec<String>,
    portal_deck: PortalDeck,
    portal_kind: PortalKind,
    portal_buf: AsciiPortalBuffer,
    pieces_done: usize,
    pieces_total: usize,

    status_line: String,
    progress_ratio: f32,
    busy: bool,
    terminal_log: Vec<String>,

    worker_rx: mpsc::Receiver<WorkerEvent>,
    worker_tx: mpsc::Sender<WorkerEvent>,

    sprite_cache: BTreeMap<String, DecodedSprite>,
    sprite_rgba: Vec<[u8; 4]>,
    sprite_texture: Option<TextureHandle>,
    thumb_texture: Option<(String, String, TextureHandle)>,
    phase: f32,
    last_audio: AudioDeckSnapshot,
}

impl InstallerApp {
    pub fn new(
        port: Arc<dyn InstallerPort>,
        brand: Arc<dyn BrandAdapter>,
        audio: Box<dyn AudioDeckPort>,
        initial_hub_origin: Option<String>,
        initial_token: Option<String>,
    ) -> Self {
        let mut theme = brand.theme_spec();
        theme.enforce_fixed_window();
        let active_skin = theme.default_skin.clone();
        let preflight = port.preflight_scan();
        let diag_status = port.diag_kill_switch_status();
        let (worker_tx, worker_rx) = mpsc::channel();
        let mut portal_deck = PortalDeck::from_entropy();
        let initial_portal = portal_deck.next_portal();

        let hub_origin = initial_hub_origin
            .filter(|s| !s.trim().is_empty())
            .or_else(|| brand.default_hub_origin().map(str::to_owned))
            .unwrap_or_default();

        let mut terminal_log = vec![
            format!(
                "{} ready (zero-WebView native framebuffer 680x420)",
                brand.product_line()
            ),
            format!(
                "Host: {} | {} | display={} | glibc={}",
                preflight.os,
                preflight.distro,
                preflight.display_server,
                preflight.glibc_version.as_deref().unwrap_or("n/a")
            ),
            format!(
                "Targets: VST3={} | CLAP={}",
                port.install_paths().vst3_dir.display(),
                port.install_paths().clap_dir.display()
            ),
        ];
        if !preflight.stale_shells.is_empty() {
            terminal_log.push(format!(
                "WARN: {} stale shell(s) found — inspect [2] PREFLIGHT",
                preflight.stale_shells.len()
            ));
        }

        let ctx = Context::default();
        let raster = Raster::new(WINDOW_WIDTH as usize, WINDOW_HEIGHT as usize);

        Self {
            ctx,
            raster,
            port,
            brand,
            audio,
            theme,
            active_skin,
            active_tab: ActiveTab::Payloads,
            hub_origin,
            bearer_token: initial_token.unwrap_or_default(),
            manifest: None,
            preflight,
            diag_status,
            selected_slugs: BTreeSet::new(),
            focused_slug: None,
            collapsed_groups: BTreeSet::new(),
            install_vst3: true,
            install_clap: true,
            install_mode: false,
            install_cli_lines: Vec::new(),
            portal_deck,
            portal_kind: initial_portal,
            portal_buf: AsciiPortalBuffer::new(DEFAULT_PORTAL_COLS, DEFAULT_PORTAL_ROWS),
            pieces_done: 0,
            pieces_total: 0,
            status_line: "READY — PRESS SYNC TO FETCH MANIFEST OR INSPECT [2] PREFLIGHT".to_owned(),
            progress_ratio: 0.0,
            busy: false,
            terminal_log,
            worker_rx,
            worker_tx,
            sprite_cache: BTreeMap::new(),
            sprite_rgba: vec![[0, 0, 0, 255]; ART_WIDTH * ART_HEIGHT],
            sprite_texture: None,
            thumb_texture: None,
            phase: 0.0,
            last_audio: AudioDeckSnapshot::default(),
        }
    }

    pub fn window_title(&self) -> &str {
        &self.theme.window.title
    }

    pub fn set_skin(&mut self, skin_id: &str) {
        if self.theme.skins.contains_key(skin_id) {
            self.active_skin = skin_id.to_owned();
        }
    }

    pub fn set_tab(&mut self, tab: ActiveTab) {
        self.install_mode = false;
        self.active_tab = tab;
    }

    pub fn set_manifest_for_preview(&mut self, manifest: InstallerManifest) {
        self.selected_slugs = manifest.plugins.iter().map(|p| p.slug.clone()).collect();
        self.focused_slug = manifest.plugins.first().map(|p| p.slug.clone());
        self.status_line = format!(
            "SYNCED {} ({} PAYLOADS | {} DEV PINGS)",
            manifest.release_id,
            manifest.plugins.len(),
            manifest.inbox_fixes.len()
        );
        self.progress_ratio = 0.65;
        self.manifest = Some(manifest);
    }

    pub fn set_portal_kind(&mut self, kind: PortalKind) {
        self.portal_kind = kind;
    }

    pub fn cycle_portal(&mut self) {
        self.portal_kind = self.portal_kind.next();
    }

    pub fn set_install_takeover_preview(&mut self, active: bool) {
        self.install_mode = active;
        if active {
            self.progress_ratio = 0.72;
            self.pieces_done = 46;
            self.pieces_total = 64;
            self.status_line = "INSCRIBING CHIMERA (VST3) — SHA-256 VERIFIED".to_owned();
            self.install_cli_lines = vec![
                "[OK] chimera.vst3      12.1 MiB  sha256:7d82b63b..  21.4 MB/s".to_owned(),
                "[SWAP] atomic -> ~/.vst3/Chimera.vst3 (user presets preserved)".to_owned(),
                "[OK] xwayland dmabuf auto-guard verified".to_owned(),
            ];
        }
    }

    pub fn set_theme_spec(&mut self, mut spec: InstallerThemeSpec) {
        spec.enforce_fixed_window();
        if !spec.skins.contains_key(&self.active_skin) {
            self.active_skin = spec.default_skin.clone();
        }
        self.theme = spec;
        self.sprite_cache.clear();
        self.thumb_texture = None;
    }

    pub fn push_log(&mut self, line: impl Into<String>) {
        self.terminal_log.push(line.into());
        if self.terminal_log.len() > 200 {
            self.terminal_log.drain(..self.terminal_log.len() - 200);
        }
    }

    fn push_cli_line(&mut self, line: impl Into<String>) {
        let s = line.into();
        self.install_cli_lines.push(s.clone());
        if self.install_cli_lines.len() > 80 {
            self.install_cli_lines
                .drain(..self.install_cli_lines.len() - 80);
        }
        self.push_log(s);
    }

    fn poll_worker(&mut self) {
        while let Ok(evt) = self.worker_rx.try_recv() {
            match evt {
                WorkerEvent::ManifestLoaded(boxed) => match *boxed {
                    Ok((manifest, maybe_theme)) => {
                        self.busy = false;
                        if let Some(theme) = maybe_theme {
                            self.set_theme_spec(theme);
                        }
                        self.selected_slugs =
                            manifest.plugins.iter().map(|p| p.slug.clone()).collect();
                        if self.focused_slug.is_none() {
                            self.focused_slug = manifest.plugins.first().map(|p| p.slug.clone());
                        }
                        self.status_line = format!(
                            "SYNCED {} ({} PLUG-INS | {} DEV PINGS)",
                            manifest.release_id,
                            manifest.plugins.len(),
                            manifest.inbox_fixes.len()
                        );
                        self.push_log(format!(
                            "OK: manifest {} loaded ({} plug-ins, {} dev pings)",
                            manifest.release_id,
                            manifest.plugins.len(),
                            manifest.inbox_fixes.len()
                        ));
                        self.manifest = Some(manifest);
                    }
                    Err(err) => {
                        self.busy = false;
                        self.status_line = format!("SYNC ERROR: {err}");
                        self.push_log(format!("ERR: sync failed: {err}"));
                    }
                },
                WorkerEvent::InscribeProgress(p) => {
                    self.pieces_done = p.completed;
                    self.pieces_total = p.total;
                    self.progress_ratio = if p.total > 0 {
                        (p.completed as f32 / p.total as f32).clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    self.status_line = p.stage.clone();
                    self.push_cli_line(format!(
                        "$ [{}/{}] {} ({}) :: {}",
                        p.completed,
                        p.total,
                        p.slug,
                        p.format.upper(),
                        p.stage
                    ));
                }
                WorkerEvent::InscribeFinished(Ok(report)) => {
                    self.busy = false;
                    self.progress_ratio = 1.0;
                    self.pieces_done = self.pieces_total.max(report.items.len());
                    self.status_line = format!(
                        "INSCRIBED {} ARTIFACT(S) — USER PRESETS UNTOUCHED · RE-SCAN DAW",
                        report.items.len()
                    );
                    for item in &report.items {
                        self.push_cli_line(format!(
                            "  [OK] {} ({}) sha256={}.. grant={} -> {} path(s)",
                            item.slug,
                            item.format.upper(),
                            &item.sha256[..item.sha256.len().min(12)],
                            item.grant_id.as_deref().unwrap_or("none"),
                            item.installed_paths.len()
                        ));
                    }
                    self.preflight = self.port.preflight_scan();
                    self.diag_status = self.port.diag_kill_switch_status();
                }
                WorkerEvent::InscribeFinished(Err(err)) => {
                    self.busy = false;
                    self.status_line = format!("INSCRIBE FAILED: {err}");
                    self.push_cli_line(format!("  [ERR] inscribe failed: {err}"));
                }
            }
        }
    }

    fn trigger_sync(&mut self) {
        if self.busy {
            return;
        }
        if self.hub_origin.trim().is_empty() {
            self.status_line = "SET --hub <origin> BEFORE SYNC".to_owned();
            return;
        }
        self.busy = true;
        self.progress_ratio = 0.0;
        self.status_line = format!("CONNECTING TO {} ...", self.hub_origin);
        self.push_log(format!("Syncing manifest from {} ...", self.hub_origin));

        let port = Arc::clone(&self.port);
        let origin = self.hub_origin.clone();
        let token = self.bearer_token.clone();
        let tx = self.worker_tx.clone();
        thread::spawn(move || {
            let res = port
                .fetch_manifest(&origin, &token, TargetOs::current())
                .map(|manifest| {
                    let theme = if !manifest.egui_theme_spec_url.is_empty() {
                        port.fetch_theme(&manifest.egui_theme_spec_url, &token).ok()
                    } else {
                        None
                    };
                    (manifest, theme)
                })
                .map_err(|e| e.to_string());
            let _ = tx.send(WorkerEvent::ManifestLoaded(Box::new(res)));
        });
    }

    fn trigger_inscribe(&mut self) {
        if self.busy {
            return;
        }
        let Some(manifest) = self.manifest.clone() else {
            self.status_line = "SYNC MANIFEST FIRST BEFORE INSCRIBING".to_owned();
            return;
        };
        let slugs: Vec<String> = self.selected_slugs.iter().cloned().collect();
        let mut formats = Vec::new();
        if self.install_vst3 {
            formats.push(PluginFormat::Vst3);
        }
        if self.install_clap {
            formats.push(PluginFormat::Clap);
        }
        if slugs.is_empty() || formats.is_empty() {
            self.status_line = "SELECT AT LEAST ONE PLUG-IN AND FORMAT".to_owned();
            return;
        }

        self.busy = true;
        self.install_mode = true;
        let next_portal = self.portal_deck.next_portal();
        self.portal_kind = if next_portal == self.portal_kind {
            self.portal_deck.next_portal()
        } else {
            next_portal
        };
        self.pieces_done = 0;
        self.pieces_total = slugs.len() * formats.len();
        self.install_cli_lines.clear();
        self.push_cli_line(format!(
            "$ manifold-sync inscribe --release {} --count {}",
            manifest.release_id,
            slugs.len()
        ));
        self.progress_ratio = 0.05;
        self.status_line = format!("INSCRIBING {} PLUG-IN(S)...", slugs.len());

        let req = InscribeRequest {
            manifest,
            bearer_token: self.bearer_token.clone(),
            os: TargetOs::current(),
            slugs,
            formats,
        };
        let port = Arc::clone(&self.port);
        let tx = self.worker_tx.clone();
        thread::spawn(move || {
            let tx_prog = tx.clone();
            let res = port
                .inscribe_payloads(&req, &mut |progress| {
                    let _ = tx_prog.send(WorkerEvent::InscribeProgress(progress));
                })
                .map_err(|e| e.to_string());
            let _ = tx.send(WorkerEvent::InscribeFinished(res));
        });
    }

    fn trigger_purge_stale(&mut self) {
        let paths: Vec<_> = self
            .preflight
            .stale_shells
            .iter()
            .map(|s| s.path.clone())
            .collect();
        if paths.is_empty() {
            return;
        }
        match self.port.purge_stale(&paths) {
            Ok(report) => {
                self.status_line = format!("PURGED {} STALE SHELL(S)", report.purged.len());
                self.push_log(format!("OK: purged {} stale shell(s)", report.purged.len()));
                self.preflight = self.port.preflight_scan();
            }
            Err(err) => {
                self.status_line = format!("PURGE FAILED: {err}");
                self.push_log(format!("ERR: purge failed: {err}"));
            }
        }
    }

    fn toggle_diag(&mut self) {
        let next = !self.diag_status.enabled;
        match self.port.set_diag_kill_switch(next) {
            Ok(status) => {
                self.status_line = if status.enabled {
                    format!(
                        "DIAGNOSTICS ON ({} CONFIG(S) UPDATED)",
                        status.updated_configs.len()
                    )
                } else {
                    format!(
                        "DIAGNOSTICS KILL-SWITCH ENGAGED ({} CONFIG(S) UPDATED)",
                        status.updated_configs.len()
                    )
                };
                self.push_log(self.status_line.clone());
                self.diag_status = status;
            }
            Err(err) => {
                self.status_line = format!("DIAG TOGGLE ERROR: {err}");
                self.push_log(format!("ERR: diag toggle failed: {err}"));
            }
        }
    }

    fn update_sprite_texture(&mut self, skin_id: &str, skin: &SkinSpec) {
        if !self.sprite_cache.contains_key(skin_id) {
            let decoded = self
                .brand
                .skin_art_png(skin_id)
                .and_then(DecodedSprite::from_png_bytes)
                .unwrap_or_else(|| DecodedSprite::procedural_emblem(skin));
            self.sprite_cache.insert(skin_id.to_owned(), decoded);
        }
        let base = &self.sprite_cache[skin_id];
        base.render_frame(
            skin,
            self.phase,
            self.last_audio.snare_energy,
            &mut self.sprite_rgba,
        );
        let flat: Vec<u8> = self
            .sprite_rgba
            .iter()
            .flat_map(|px| px.iter().copied())
            .collect();
        let img = ColorImage::from_rgba_unmultiplied([ART_WIDTH, ART_HEIGHT], &flat);
        match &mut self.sprite_texture {
            Some(tex) => tex.set(img, TextureOptions::NEAREST),
            None => {
                self.sprite_texture = Some(self.ctx.load_texture(
                    "installer-art",
                    img,
                    TextureOptions::NEAREST,
                ));
            }
        }
    }

    fn ensure_thumb_texture(
        &mut self,
        slug: &str,
        skin_id: &str,
        skin: &SkinSpec,
    ) -> TextureHandle {
        if let Some((cached_slug, cached_skin, tex)) = &self.thumb_texture
            && cached_slug == slug
            && cached_skin == skin_id
        {
            return tex.clone();
        }
        let flat = procedural_inspector_thumb(slug, skin);
        let img = ColorImage::from_rgba_unmultiplied([THUMB_WIDTH, THUMB_HEIGHT], &flat);
        let tex = self.ctx.load_texture(
            format!("thumb-{slug}-{skin_id}"),
            img,
            TextureOptions::LINEAR,
        );
        self.thumb_texture = Some((slug.to_owned(), skin_id.to_owned(), tex.clone()));
        tex
    }

    /// Step one frame of `egui` and rasterize into `self.raster` (`680x420` RGBA).
    pub fn step_frame(&mut self, events: Vec<Event>, time_secs: f64) {
        self.poll_worker();
        self.phase += 0.08;
        self.last_audio = self.audio.snapshot();

        let (skin_id, skin_clone) = {
            let (id, spec) = self.theme.skin_or_default(&self.active_skin);
            (id.to_owned(), spec.clone())
        };
        let bones = self.theme.bones.clone();
        let tabs = self.theme.tabs.clone();
        let title = self.theme.window.title.clone();
        let skin_keys: Vec<(String, String)> = self
            .theme
            .skins
            .iter()
            .map(|(k, v)| (k.clone(), v.label.clone()))
            .collect();

        if !self.ctx.egui_wants_keyboard_input() {
            for ev in &events {
                if let Event::Key {
                    key, pressed: true, ..
                } = ev
                {
                    match key {
                        Key::Num1 => self.set_tab(ActiveTab::Payloads),
                        Key::Num2 => self.set_tab(ActiveTab::Preflight),
                        Key::Num3 => self.set_tab(ActiveTab::Terminal),
                        Key::Num4 => self.set_tab(ActiveTab::Dip),
                        Key::P => {
                            self.cycle_portal();
                            if self.install_mode {
                                self.status_line = format!("PORTAL: {}", self.portal_kind.label());
                            }
                        }
                        _ => {}
                    }
                }
            }
        }

        self.update_sprite_texture(&skin_id, &skin_clone);
        let focused_plugin = self.resolve_focused_plugin();
        let thumb_tex = focused_plugin
            .as_ref()
            .map(|p| self.ensure_thumb_texture(&p.slug, &skin_id, &skin_clone));

        let raw_input = RawInput {
            screen_rect: Some(Rect::from_min_size(
                Pos2::ZERO,
                Vec2::new(WINDOW_WIDTH as f32, WINDOW_HEIGHT as f32),
            )),
            time: Some(time_secs),
            events,
            ..RawInput::default()
        };

        let mut want_sync = false;
        let mut want_inscribe = false;
        let mut want_purge = false;
        let mut want_rescan = false;
        let mut want_toggle_diag = false;
        let mut want_toggle_audio = false;
        let mut next_skin: Option<String> = None;

        let ctx = self.ctx.clone();
        let mut output = ctx.run_ui(raw_input, |ui| {
            let c = &skin_clone.colors;
            apply_skin_visuals(ui.ctx(), &skin_clone);

            let root_rect = Rect::from_min_size(
                Pos2::ZERO,
                Vec2::new(WINDOW_WIDTH as f32, WINDOW_HEIGHT as f32),
            );
            ui.painter()
                .rect_filled(root_rect, CornerRadius::ZERO, rgba(c.bg));
            ui.painter().rect_stroke(
                root_rect.shrink(0.5),
                CornerRadius::ZERO,
                Stroke::new(1.0, rgba(c.border_outer)),
                StrokeKind::Inside,
            );

            // 1. TOP BAR (680x28)
            let top_rect = bone_rect(bones.top_bar);
            ui.painter()
                .rect_filled(top_rect, CornerRadius::ZERO, rgba(c.bg_bar_top));
            ui.painter().rect_filled(
                Rect::from_min_max(Pos2::new(top_rect.min.x, top_rect.center().y), top_rect.max),
                CornerRadius::ZERO,
                rgba(c.bg_bar_bot),
            );
            ui.painter().line_segment(
                [
                    Pos2::new(top_rect.min.x, top_rect.max.y),
                    Pos2::new(top_rect.max.x, top_rect.max.y),
                ],
                Stroke::new(1.0, rgba(c.border_strong)),
            );

            ui.scope_builder(
                UiBuilder::new().max_rect(top_rect.shrink2(Vec2::new(8.0, 3.0))),
                |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 5.0;
                        let bar_fg = Color32::from_rgb(235, 238, 244);
                        ui.label(
                            egui::RichText::new(&title)
                                .font(FontId::new(11.0, FontFamily::Monospace))
                                .strong()
                                .color(bar_fg),
                        );

                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            let diag_label = if self.diag_status.enabled {
                                "DIAG:ON"
                            } else {
                                "DIAG:OFF"
                            };
                            let diag_col = if self.diag_status.enabled {
                                rgba(c.ok)
                            } else {
                                rgba(c.warn)
                            };
                            if top_chip(
                                ui,
                                diag_label,
                                false,
                                diag_col,
                                rgba(c.bg_bar_bot),
                                rgba(c.border_outer),
                            ) {
                                want_toggle_diag = true;
                            }

                            let sfx_label = if self.audio.is_playing() {
                                "SFX:ON"
                            } else {
                                "SFX:OFF"
                            };
                            let sfx_col = if self.audio.is_playing() {
                                rgba(c.accent_hi)
                            } else {
                                rgba(c.text_dim)
                            };
                            if top_chip(
                                ui,
                                sfx_label,
                                self.audio.is_playing(),
                                sfx_col,
                                rgba(c.bg_bar_bot),
                                rgba(c.border_outer),
                            ) {
                                want_toggle_audio = true;
                            }

                            for (k, lbl) in skin_keys.iter().rev() {
                                let active = *k == skin_id;
                                let fg = if active { rgba(c.accent_fg) } else { bar_fg };
                                let bg = if active {
                                    rgba(c.accent)
                                } else {
                                    rgba(c.bg_bar_bot)
                                };
                                if top_chip(ui, lbl, active, fg, bg, rgba(c.border_outer)) {
                                    next_skin = Some(k.clone());
                                }
                            }
                        });
                    });
                },
            );

            // 2. LEFT COLUMN (196x338)
            let left_rect = bone_rect(bones.left_col);
            ui.painter().line_segment(
                [
                    Pos2::new(left_rect.max.x, left_rect.min.y),
                    Pos2::new(left_rect.max.x, left_rect.max.y),
                ],
                Stroke::new(1.0, rgba(c.border_inner)),
            );

            // Art Frame (182x244)
            let art_rect = bone_rect(bones.art_frame);
            draw_panel_chrome(ui.painter(), art_rect, &skin_clone);
            if let Some(tex) = &self.sprite_texture {
                ui.painter().image(
                    tex.id(),
                    art_rect.shrink(1.0),
                    Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                    Color32::WHITE,
                );
            }

            // Operator Box (182x74) + Live Oscilloscope (168x28)
            let op_rect = bone_rect(bones.operator_box);
            draw_panel_chrome(ui.painter(), op_rect, &skin_clone);
            let op_label = self
                .manifest
                .as_ref()
                .map(|m| {
                    let h = if m.account.handle.is_empty() {
                        "LOCAL"
                    } else {
                        &m.account.handle
                    };
                    format!("OP: {}", h.to_ascii_uppercase())
                })
                .unwrap_or_else(|| format!("OP: {}", self.preflight.os.as_str().to_uppercase()));
            ui.painter().text(
                Pos2::new(op_rect.min.x + 6.0, op_rect.min.y + 5.0),
                Align2::LEFT_TOP,
                &op_label,
                FontId::new(10.0, FontFamily::Monospace),
                rgba(c.text),
            );
            let target_str = format!("VST3: {}", self.port.install_paths().vst3_dir.display());
            ui.painter().text(
                Pos2::new(op_rect.min.x + 6.0, op_rect.min.y + 18.0),
                Align2::LEFT_TOP,
                truncate_left(&target_str, 24),
                FontId::new(8.5, FontFamily::Monospace),
                rgba(c.text_dim),
            );

            let scope_rect = bone_rect(bones.scope_rect);
            ui.painter()
                .rect_filled(scope_rect, CornerRadius::ZERO, rgba(c.bg_panel));
            ui.painter().rect_stroke(
                scope_rect,
                CornerRadius::ZERO,
                Stroke::new(1.0, rgba(c.border_inner)),
                StrokeKind::Inside,
            );
            let mid_y = scope_rect.center().y;
            ui.painter().line_segment(
                [
                    Pos2::new(scope_rect.min.x + 1.0, mid_y),
                    Pos2::new(scope_rect.max.x - 1.0, mid_y),
                ],
                Stroke::new(0.75, rgba(c.border_inner)),
            );
            let wf = &self.last_audio.waveform;
            let amp = (scope_rect.height() * 0.42).max(2.0);
            let mut pts = Vec::with_capacity(wf.len());
            for (i, &sample) in wf.iter().enumerate() {
                let x = scope_rect.min.x
                    + 2.0
                    + (i as f32 / (wf.len().saturating_sub(1).max(1)) as f32)
                        * (scope_rect.width() - 4.0);
                let y = (mid_y - sample.clamp(-1.0, 1.0) * amp)
                    .clamp(scope_rect.min.y + 1.5, scope_rect.max.y - 1.5);
                pts.push(Pos2::new(x, y));
            }
            if pts.len() >= 2 {
                ui.painter()
                    .add(egui::Shape::line(pts, Stroke::new(1.4, rgba(c.wave))));
            }

            // 3. RIGHT TOP STRIP: identifierStrip (274x32) + notificationArea (184x32)
            let id_rect = bone_rect(bones.identifier_strip);
            draw_panel_chrome(ui.painter(), id_rect, &skin_clone);
            let ident_text = match &self.manifest {
                Some(m) => {
                    let who = if !m.account.handle.is_empty() {
                        m.account.handle.to_ascii_uppercase()
                    } else {
                        "LOCAL".to_owned()
                    };
                    let rev = m
                        .plugins
                        .first()
                        .map(|p| p.rev.as_str())
                        .filter(|r| !r.is_empty())
                        .unwrap_or(&m.release_id);
                    format!(
                        "{who} · {} · rev {}",
                        m.os.to_ascii_uppercase(),
                        truncate_right(rev, 8)
                    )
                }
                None => format!(
                    "LOCAL · {}-X64 · OFFLINE",
                    self.preflight.os.as_str().to_ascii_uppercase()
                ),
            };
            ui.scope_builder(
                UiBuilder::new().max_rect(id_rect.shrink2(Vec2::new(7.0, 5.0))),
                |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new(truncate_right(&ident_text, 28))
                                .font(FontId::new(10.0, FontFamily::Monospace))
                                .strong()
                                .color(rgba(c.text)),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if action_button(
                                ui,
                                if self.busy { "..." } else { "SYNC" },
                                rgba(c.accent),
                                rgba(c.accent_fg),
                                42.0,
                                20.0,
                            ) {
                                want_sync = true;
                            }
                        });
                    });
                },
            );

            let notif_rect = bone_rect(bones.notification_area);
            draw_panel_chrome(ui.painter(), notif_rect, &skin_clone);
            let fixes = self.port.read_inbox_fixes();
            let ping_text = if let Some(first) = fixes.first() {
                format!("● {} DEV PINGS · {}", fixes.len(), first.code)
            } else if let Some(m) = &self.manifest
                && let Some(first) = m.inbox_fixes.first()
            {
                format!("● {} DEV PINGS · {}", m.inbox_fixes.len(), first.code)
            } else {
                "● 0 DEV PINGS · CLEAN".to_owned()
            };
            let has_pings = !fixes.is_empty()
                || self
                    .manifest
                    .as_ref()
                    .is_some_and(|m| !m.inbox_fixes.is_empty());
            ui.scope_builder(UiBuilder::new().max_rect(notif_rect), |ui| {
                let resp = ui.allocate_rect(notif_rect, Sense::click());
                let fg = if has_pings {
                    rgba(c.ok)
                } else {
                    rgba(c.text_dim)
                };
                ui.painter().text(
                    notif_rect.center(),
                    Align2::CENTER_CENTER,
                    truncate_right(&ping_text, 24),
                    FontId::new(9.5, FontFamily::Monospace),
                    fg,
                );
                if resp.clicked() {
                    self.set_tab(ActiveTab::Terminal);
                }
            });

            // 4. TAB RAIL (464x22)
            let tab_rect = bone_rect(bones.tab_rail);
            ui.scope_builder(UiBuilder::new().max_rect(tab_rect), |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    let count = tabs.len().max(1) as f32;
                    let tab_w = ((tab_rect.width() - (count - 1.0) * 4.0) / count).floor();
                    for t in &tabs {
                        let tab_enum = ActiveTab::from_id(&t.id);
                        let active = !self.install_mode && self.active_tab == tab_enum;
                        let bg = if active {
                            rgba(c.accent)
                        } else {
                            rgba(c.bg_row)
                        };
                        let fg = if active {
                            rgba(c.accent_fg)
                        } else {
                            rgba(c.text)
                        };
                        if action_button(ui, &t.label, bg, fg, tab_w, tab_rect.height()) {
                            self.set_tab(tab_enum);
                        }
                    }
                });
            });

            // 5. LOCKED VIEWPORT (464x258) — Installing Takeover OR Active Tab
            let vp_rect = bone_rect(bones.viewport);
            if self.install_mode {
                self.draw_install_takeover(ui, &skin_clone, &bones);
            } else {
                match self.active_tab {
                    ActiveTab::Payloads => {
                        self.draw_payloads_v2(
                            ui,
                            &skin_clone,
                            &bones,
                            focused_plugin.as_ref(),
                            thumb_tex.as_ref(),
                        );
                    }
                    ActiveTab::Preflight => {
                        draw_panel_chrome(ui.painter(), vp_rect, &skin_clone);
                        ui.scope_builder(UiBuilder::new().max_rect(vp_rect.shrink(6.0)), |ui| {
                            let (rescan, purge) = self.draw_preflight_tab(ui, &skin_clone);
                            want_rescan |= rescan;
                            want_purge |= purge;
                        });
                    }
                    ActiveTab::Terminal => {
                        draw_panel_chrome(ui.painter(), vp_rect, &skin_clone);
                        ui.scope_builder(UiBuilder::new().max_rect(vp_rect.shrink(6.0)), |ui| {
                            self.draw_terminal_tab(ui, &skin_clone);
                        });
                    }
                    ActiveTab::Dip => {
                        draw_panel_chrome(ui.painter(), vp_rect, &skin_clone);
                        ui.scope_builder(UiBuilder::new().max_rect(vp_rect.shrink(6.0)), |ui| {
                            let (d_tog, a_tog, sk) =
                                self.draw_dip_tab(ui, &skin_clone, &skin_keys, &skin_id);
                            want_toggle_diag |= d_tog;
                            want_toggle_audio |= a_tog;
                            if sk.is_some() {
                                next_skin = sk;
                            }
                        });
                    }
                }
            }

            // 6. FOOTER ACTION DECK (680x54)
            let footer_rect = bone_rect(bones.footer);
            ui.painter()
                .rect_filled(footer_rect, CornerRadius::ZERO, rgba(c.bg_panel));
            ui.painter().line_segment(
                [
                    Pos2::new(footer_rect.min.x, footer_rect.min.y),
                    Pos2::new(footer_rect.max.x, footer_rect.min.y),
                ],
                Stroke::new(1.0, rgba(c.border_strong)),
            );

            ui.painter().text(
                Pos2::new(12.0, footer_rect.min.y + 10.0),
                Align2::LEFT_TOP,
                format!("> {}", truncate_right(&self.status_line, 66)),
                FontId::new(10.0, FontFamily::Monospace),
                rgba(c.text_term),
            );

            let prog = bones.progress_blocks;
            let segments = prog.segments.max(1) as usize;
            let gap = 3.0f32;
            let seg_w =
                ((prog.w as f32 - gap * (segments as f32 - 1.0)) / segments as f32).max(2.0);
            let filled = (self.progress_ratio.clamp(0.0, 1.0) * segments as f32).round() as usize;
            let is_complete = !self.busy && self.progress_ratio >= 0.999;
            for i in 0..segments {
                let x = prog.x as f32 + i as f32 * (seg_w + gap);
                let r = Rect::from_min_size(
                    Pos2::new(x, prog.y as f32),
                    Vec2::new(seg_w, prog.h as f32),
                );
                let fill = if i < filled {
                    if is_complete {
                        rgba(c.ok)
                    } else {
                        rgba(c.accent_hi)
                    }
                } else {
                    rgba(c.bg_row)
                };
                ui.painter().rect_filled(r, CornerRadius::ZERO, fill);
                ui.painter().rect_stroke(
                    r,
                    CornerRadius::ZERO,
                    Stroke::new(1.0, rgba(c.border_inner)),
                    StrokeKind::Inside,
                );
            }

            let cta_rect = bone_rect(bones.cta_button);
            let sel_cnt = self.selected_slugs.len();
            let cta_label = if self.busy {
                "INSCRIBING...".to_owned()
            } else {
                format!("INSCRIBE ({sel_cnt})")
            };
            ui.scope_builder(UiBuilder::new().max_rect(cta_rect), |ui| {
                let resp = ui.allocate_rect(cta_rect, Sense::click());
                let bg = if resp.hovered() {
                    rgba(c.accent_hi)
                } else {
                    rgba(c.cta_bg)
                };
                ui.painter().rect_filled(cta_rect, CornerRadius::ZERO, bg);
                ui.painter().rect_stroke(
                    cta_rect,
                    CornerRadius::ZERO,
                    Stroke::new(1.5, rgba(c.cta_border)),
                    StrokeKind::Inside,
                );
                ui.painter().text(
                    cta_rect.center(),
                    Align2::CENTER_CENTER,
                    cta_label,
                    FontId::new(11.0, FontFamily::Monospace),
                    rgba(c.cta_fg),
                );
                if resp.clicked() {
                    want_inscribe = true;
                }
            });
        });

        if let Some(sk) = next_skin {
            self.set_skin(&sk);
        }
        if want_toggle_audio {
            self.audio.toggle();
        }
        if want_toggle_diag {
            self.toggle_diag();
        }
        if want_rescan {
            self.preflight = self.port.preflight_scan();
            self.status_line = "PREFLIGHT RESCAN COMPLETE".to_owned();
        }
        if want_purge {
            self.trigger_purge_stale();
        }
        if want_sync {
            self.trigger_sync();
        }
        if want_inscribe {
            self.trigger_inscribe();
        }

        let primitives = self.ctx.tessellate(output.shapes, output.pixels_per_point);
        self.raster.update_textures(&output.textures_delta);
        output.textures_delta.clear();
        self.raster
            .paint(&primitives, 1.0, rgba(skin_clone.colors.bg));
    }

    fn resolve_focused_plugin(&self) -> Option<ManifestPlugin> {
        let m = self.manifest.as_ref()?;
        if let Some(slug) = &self.focused_slug
            && let Some(found) = m.plugins.iter().find(|p| p.slug == *slug)
        {
            return Some(found.clone());
        }
        m.plugins.first().cloned()
    }

    /// `schemaVersion: 2` 2-column `[1] PAYLOADS` view:
    /// Left `payloadTree` (`214x258`) + Right `pluginInspector` (`250x258`).
    fn draw_payloads_v2(
        &mut self,
        ui: &mut Ui,
        skin: &SkinSpec,
        bones: &manifold_installer_core::BoneLayout,
        focused: Option<&ManifestPlugin>,
        thumb: Option<&TextureHandle>,
    ) {
        let c = &skin.colors;
        let tree_rect = bone_rect(bones.payload_tree);
        let insp_rect = bone_rect(bones.plugin_inspector);
        draw_panel_chrome(ui.painter(), tree_rect, skin);
        draw_panel_chrome(ui.painter(), insp_rect, skin);

        // LEFT: Collapsible Drop-Box Package Tree (214x258)
        ui.scope_builder(UiBuilder::new().max_rect(tree_rect.shrink(5.0)), |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                ui.checkbox(
                    &mut self.install_vst3,
                    egui::RichText::new("VST3")
                        .font(FontId::new(9.0, FontFamily::Monospace))
                        .color(rgba(c.text)),
                );
                ui.checkbox(
                    &mut self.install_clap,
                    egui::RichText::new("CLAP")
                        .font(FontId::new(9.0, FontFamily::Monospace))
                        .color(rgba(c.text)),
                );
                if let Some(m) = &self.manifest {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if top_chip(
                            ui,
                            "0",
                            false,
                            rgba(c.text_dim),
                            rgba(c.bg_row),
                            rgba(c.border_inner),
                        ) {
                            self.selected_slugs.clear();
                        }
                        if top_chip(
                            ui,
                            "ALL",
                            false,
                            rgba(c.text),
                            rgba(c.bg_row),
                            rgba(c.border_inner),
                        ) {
                            self.selected_slugs =
                                m.plugins.iter().map(|p| p.slug.clone()).collect();
                        }
                    });
                }
            });
            ui.add_space(3.0);

            let Some(manifest) = self.manifest.clone() else {
                ui.add_space(28.0);
                ui.label(
                    egui::RichText::new(
                        "NO MANIFEST LOADED\nClick SYNC or inspect\n[2] PREFLIGHT.",
                    )
                    .font(FontId::new(9.5, FontFamily::Monospace))
                    .color(rgba(c.text_dim)),
                );
                return;
            };

            // Group plugins preserving insertion order
            let mut groups: Vec<(String, Vec<ManifestPlugin>)> = Vec::new();
            for plugin in &manifest.plugins {
                let gname = if plugin.group.trim().is_empty() {
                    "Plug-Ins".to_owned()
                } else {
                    plugin.group.clone()
                };
                if let Some((_, list)) = groups.iter_mut().find(|(n, _)| *n == gname) {
                    list.push(plugin.clone());
                } else {
                    groups.push((gname, vec![plugin.clone()]));
                }
            }

            ScrollArea::vertical()
                .id_salt("payload-tree-scroll")
                .max_height(302.0)
                .show(ui, |ui| {
                    let row_w = ui.available_width();
                    for (group_name, items) in groups {
                        let collapsed = self.collapsed_groups.contains(&group_name);
                        let sel_in_group = items
                            .iter()
                            .filter(|p| self.selected_slugs.contains(&p.slug))
                            .count();
                        let all_selected = sel_in_group == items.len() && !items.is_empty();

                        // Group header row
                        let (hdr_rect, hdr_resp) =
                            ui.allocate_exact_size(Vec2::new(row_w, 20.0), Sense::click());
                        ui.painter()
                            .rect_filled(hdr_rect, CornerRadius::ZERO, rgba(c.bg_row));
                        ui.painter().rect_stroke(
                            hdr_rect,
                            CornerRadius::ZERO,
                            Stroke::new(1.0, rgba(c.border_inner)),
                            StrokeKind::Inside,
                        );
                        let arrow = if collapsed { "▸" } else { "▾" };
                        let chk_r = Rect::from_min_size(
                            Pos2::new(hdr_rect.min.x + 16.0, hdr_rect.center().y - 4.5),
                            Vec2::splat(9.0),
                        );
                        ui.painter().text(
                            Pos2::new(hdr_rect.min.x + 5.0, hdr_rect.center().y),
                            Align2::LEFT_CENTER,
                            arrow,
                            FontId::new(9.5, FontFamily::Monospace),
                            rgba(c.text_dim),
                        );
                        ui.painter().rect_filled(
                            chk_r,
                            CornerRadius::ZERO,
                            if all_selected {
                                rgba(c.accent)
                            } else if sel_in_group > 0 {
                                rgba(c.warn)
                            } else {
                                rgba(c.bg_panel)
                            },
                        );
                        ui.painter().rect_stroke(
                            chk_r,
                            CornerRadius::ZERO,
                            Stroke::new(1.0, rgba(c.border_outer)),
                            StrokeKind::Inside,
                        );
                        ui.painter().text(
                            Pos2::new(hdr_rect.min.x + 29.0, hdr_rect.center().y),
                            Align2::LEFT_CENTER,
                            truncate_right(&group_name, 19),
                            FontId::new(9.0, FontFamily::Monospace),
                            rgba(c.text),
                        );
                        ui.painter().text(
                            Pos2::new(hdr_rect.max.x - 4.0, hdr_rect.center().y),
                            Align2::RIGHT_CENTER,
                            format!("{sel_in_group}/{}", items.len()),
                            FontId::new(8.5, FontFamily::Monospace),
                            rgba(c.text_dim),
                        );

                        if hdr_resp.clicked() {
                            if let Some(pos) = hdr_resp.interact_pointer_pos()
                                && chk_r.expand(4.0).contains(pos)
                            {
                                if all_selected {
                                    for p in &items {
                                        self.selected_slugs.remove(&p.slug);
                                    }
                                } else {
                                    for p in &items {
                                        self.selected_slugs.insert(p.slug.clone());
                                    }
                                }
                            } else if collapsed {
                                self.collapsed_groups.remove(&group_name);
                            } else {
                                self.collapsed_groups.insert(group_name.clone());
                            }
                        }

                        if !collapsed {
                            for plugin in &items {
                                let checked = self.selected_slugs.contains(&plugin.slug);
                                let is_focused =
                                    self.focused_slug.as_deref() == Some(plugin.slug.as_str());
                                let (rect, resp) =
                                    ui.allocate_exact_size(Vec2::new(row_w, 20.0), Sense::click());
                                let bg = if is_focused || resp.hovered() {
                                    rgba(c.bg_row_hover)
                                } else {
                                    rgba(c.bg_panel)
                                };
                                ui.painter().rect_filled(rect, CornerRadius::ZERO, bg);
                                if is_focused {
                                    ui.painter().rect_stroke(
                                        rect,
                                        CornerRadius::ZERO,
                                        Stroke::new(1.0, rgba(c.accent)),
                                        StrokeKind::Inside,
                                    );
                                }
                                let box_r = Rect::from_min_size(
                                    Pos2::new(rect.min.x + 12.0, rect.center().y - 4.5),
                                    Vec2::splat(9.0),
                                );
                                ui.painter().rect_filled(
                                    box_r,
                                    CornerRadius::ZERO,
                                    if checked {
                                        rgba(c.accent)
                                    } else {
                                        rgba(c.bg_row)
                                    },
                                );
                                ui.painter().rect_stroke(
                                    box_r,
                                    CornerRadius::ZERO,
                                    Stroke::new(1.0, rgba(c.border_outer)),
                                    StrokeKind::Inside,
                                );
                                ui.painter().text(
                                    Pos2::new(rect.min.x + 26.0, rect.center().y),
                                    Align2::LEFT_CENTER,
                                    truncate_right(&plugin.name, 14),
                                    FontId::new(9.5, FontFamily::Monospace),
                                    rgba(c.text),
                                );
                                let badge_txt = if plugin.badge.is_empty() {
                                    format!("v{}", plugin.plugin_version)
                                } else {
                                    plugin.badge.clone()
                                };
                                let badge_col = if badge_txt.starts_with("FIX") {
                                    rgba(c.ok)
                                } else {
                                    rgba(c.upd)
                                };
                                ui.painter().text(
                                    Pos2::new(rect.max.x - 4.0, rect.center().y),
                                    Align2::RIGHT_CENTER,
                                    truncate_right(&badge_txt, 9),
                                    FontId::new(8.0, FontFamily::Monospace),
                                    badge_col,
                                );
                                if resp.clicked() {
                                    self.focused_slug = Some(plugin.slug.clone());
                                    if let Some(pos) = resp.interact_pointer_pos()
                                        && box_r.expand(4.0).contains(pos)
                                    {
                                        if checked {
                                            self.selected_slugs.remove(&plugin.slug);
                                        } else {
                                            self.selected_slugs.insert(plugin.slug.clone());
                                        }
                                    }
                                }
                            }
                        }
                        ui.add_space(3.0);
                    }
                });
        });

        // RIGHT: Live Plugin Inspector (250x258)
        let thumb_rect = bone_rect(bones.inspector_thumb);
        ui.painter()
            .rect_filled(thumb_rect, CornerRadius::ZERO, rgba(c.bg_panel));
        ui.painter().rect_stroke(
            thumb_rect,
            CornerRadius::ZERO,
            Stroke::new(1.0, rgba(c.border_inner)),
            StrokeKind::Inside,
        );
        if let Some(tex) = thumb {
            ui.painter().image(
                tex.id(),
                thumb_rect.shrink(1.0),
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                Color32::WHITE,
            );
        }

        let Some(plugin) = focused else {
            ui.painter().text(
                insp_rect.center(),
                Align2::CENTER_CENTER,
                "SELECT A PAYLOAD TO INSPECT",
                FontId::new(9.5, FontFamily::Monospace),
                rgba(c.text_dim),
            );
            return;
        };

        // Title + Category + Tagline between thumb (y=209) and devNotes (y=256)
        let meta_y = thumb_rect.max.y + 5.0;
        ui.painter().text(
            Pos2::new(thumb_rect.min.x, meta_y),
            Align2::LEFT_TOP,
            truncate_right(&plugin.name, 20),
            FontId::new(11.0, FontFamily::Monospace),
            rgba(c.text),
        );
        let cat_ver = format!(
            "{} v{}",
            if plugin.category.is_empty() {
                "DSP"
            } else {
                &plugin.category
            },
            plugin.plugin_version
        );
        ui.painter().text(
            Pos2::new(thumb_rect.max.x, meta_y + 1.0),
            Align2::RIGHT_TOP,
            truncate_right(&cat_ver, 14),
            FontId::new(8.5, FontFamily::Monospace),
            rgba(c.upd),
        );
        let tagline = if plugin.tagline.is_empty() {
            "Native VST3 / CLAP Manifold audio module."
        } else {
            &plugin.tagline
        };
        ui.painter().text(
            Pos2::new(thumb_rect.min.x, meta_y + 15.0),
            Align2::LEFT_TOP,
            truncate_right(tagline, 36),
            FontId::new(8.5, FontFamily::Monospace),
            rgba(c.text_dim),
        );

        // Scrollable DEV NOTES box (inspectorDevNotes: 236x97)
        let notes_rect = bone_rect(bones.inspector_dev_notes);
        ui.painter()
            .rect_filled(notes_rect, CornerRadius::ZERO, rgba(c.bg_row));
        ui.painter().rect_stroke(
            notes_rect,
            CornerRadius::ZERO,
            Stroke::new(1.0, rgba(c.border_inner)),
            StrokeKind::Inside,
        );
        ui.scope_builder(UiBuilder::new().max_rect(notes_rect.shrink(5.0)), |ui| {
            ui.label(
                egui::RichText::new("DEV NOTES")
                    .font(FontId::new(8.0, FontFamily::Monospace))
                    .strong()
                    .color(rgba(c.text_term)),
            );
            ScrollArea::vertical()
                .id_salt("inspector-dev-notes")
                .max_height((notes_rect.height() - 24.0).max(40.0))
                .show(ui, |ui| {
                    let notes = if plugin.dev_notes.is_empty() {
                        "Atomic binary install — preserves user presets and DAW projects."
                    } else {
                        &plugin.dev_notes
                    };
                    ui.label(
                        egui::RichText::new(notes)
                            .font(FontId::new(9.0, FontFamily::Monospace))
                            .color(rgba(c.text)),
                    );
                });
        });
    }

    /// Installing Takeover Mode inside the exact same `464x258` locked viewport:
    /// renders the unified `AsciiPortalBuffer` (`66x21` character cells) with the
    /// live torrent/CLI ANSI status box carved directly into the cell grid.
    fn draw_install_takeover(
        &mut self,
        ui: &mut Ui,
        skin: &SkinSpec,
        bones: &manifold_installer_core::BoneLayout,
    ) {
        let c = &skin.colors;
        let vp_rect = bone_rect(bones.viewport);

        ui.painter()
            .rect_filled(vp_rect, CornerRadius::ZERO, rgba(c.ascii_bg));
        ui.painter().rect_stroke(
            vp_rect,
            CornerRadius::ZERO,
            Stroke::new(1.0, rgba(c.border_outer)),
            StrokeKind::Inside,
        );

        let header = match &self.manifest {
            Some(m) => format!(
                "SYNC // {} ({}) · {}",
                m.release_id,
                m.os.to_ascii_uppercase(),
                self.brand.product_line()
            ),
            None => format!(
                "ATOMIC SYNC // {} ({})",
                self.brand.product_line(),
                self.preflight.os.as_str().to_uppercase()
            ),
        };
        let overlay = PortalOverlayStatus {
            header,
            progress: self.progress_ratio,
            pieces_done: self.pieces_done,
            pieces_total: self.pieces_total,
            lines: self.install_cli_lines.clone(),
        };
        let grid = bones.install_ansi_grid;
        let g_cols = (grid.cols as usize).max(40);
        let g_rows = (grid.rows as usize).max(16);
        if self.portal_buf.cols() != g_cols || self.portal_buf.rows() != g_rows {
            self.portal_buf = AsciiPortalBuffer::new(g_cols, g_rows);
        }
        self.portal_buf
            .render(self.portal_kind, self.phase * 0.75, Some(&overlay));

        // Paint every (col, row) cell directly from AsciiPortalBuffer using the
        // font's exact monospace glyph advance so box-drawing corners snap pixel-perfectly.
        let cols = self.portal_buf.cols();
        let rows = self.portal_buf.rows();
        let inner = vp_rect.shrink2(Vec2::new(4.0, 5.0));
        let font_size = if cols >= 80 { 9.5 } else { 10.0 };
        let font = FontId::new(font_size, FontFamily::Monospace);
        let cell_w = ui.fonts_mut(|f| f.glyph_width(&font, 'M')).max(5.0);
        let grid_w = cell_w * cols as f32;
        let origin_x = inner.min.x + ((inner.width() - grid_w) * 0.5).max(0.0);
        let cell_h = inner.height() / rows as f32;

        for row in 0..rows {
            let y = inner.min.y + row as f32 * cell_h;
            let mut col = 0usize;
            while col < cols {
                let cell = self.portal_buf.get(col, row);
                if cell.ch == ' ' {
                    col += 1;
                    continue;
                }
                let start_col = col;
                let tone = cell.tone;
                let mut run = String::new();
                while col < cols {
                    let cur = self.portal_buf.get(col, row);
                    if cur.tone != tone || cur.ch == ' ' {
                        break;
                    }
                    run.push(cur.ch);
                    col += 1;
                }
                let x = origin_x + start_col as f32 * cell_w;
                ui.painter().text(
                    Pos2::new(x, y),
                    Align2::LEFT_TOP,
                    run,
                    font.clone(),
                    rgba(tone_rgba(tone, skin)),
                );
            }
        }

        // Clicking anywhere on the portal canvas cycles through all 6 portals (`[P]`)
        let resp = ui.allocate_rect(vp_rect, Sense::click());
        if resp.clicked() {
            self.cycle_portal();
            self.status_line = format!("PORTAL: {}", self.portal_kind.label());
        }
    }

    fn draw_preflight_tab(&self, ui: &mut Ui, skin: &SkinSpec) -> (bool, bool) {
        let c = &skin.colors;
        let mut rescan = false;
        let mut purge = false;

        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new(format!(
                    "PREFLIGHT // {} ({})",
                    self.preflight.distro, self.preflight.display_server
                ))
                .font(FontId::new(10.0, FontFamily::Monospace))
                .strong()
                .color(rgba(c.text_dim)),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if top_chip(
                    ui,
                    "RESCAN",
                    false,
                    rgba(c.text),
                    rgba(c.bg_row),
                    rgba(c.border_outer),
                ) {
                    rescan = true;
                }
                if !self.preflight.stale_shells.is_empty()
                    && top_chip(
                        ui,
                        &format!("PURGE STALE ({})", self.preflight.stale_shells.len()),
                        true,
                        rgba(c.accent_fg),
                        rgba(c.accent),
                        rgba(c.accent_hi),
                    )
                {
                    purge = true;
                }
            });
        });
        ui.add_space(4.0);

        ScrollArea::vertical()
            .id_salt("preflight-scroll")
            .max_height(300.0)
            .show(ui, |ui| {
                for check in &self.preflight.checks {
                    let badge_col = match check.status {
                        PreflightStatus::Ok => rgba(c.ok),
                        PreflightStatus::Warn => rgba(c.warn),
                        PreflightStatus::Fail => rgba(c.accent_hi),
                    };
                    egui::Frame::NONE
                        .fill(rgba(c.bg_row))
                        .stroke(Stroke::new(1.0, rgba(c.border_inner)))
                        .inner_margin(egui::Margin::symmetric(6, 4))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                ui.label(
                                    egui::RichText::new(&check.label)
                                        .font(FontId::new(10.0, FontFamily::Monospace))
                                        .strong()
                                        .color(rgba(c.text)),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        ui.label(
                                            egui::RichText::new(&check.badge)
                                                .font(FontId::new(9.0, FontFamily::Monospace))
                                                .strong()
                                                .color(badge_col),
                                        );
                                    },
                                );
                            });
                            ui.label(
                                egui::RichText::new(&check.description)
                                    .font(FontId::new(9.0, FontFamily::Monospace))
                                    .color(rgba(c.text_dim)),
                            );
                            if let Some(hint) = &check.remediation {
                                ui.label(
                                    egui::RichText::new(format!("FIX: {hint}"))
                                        .font(FontId::new(8.5, FontFamily::Monospace))
                                        .color(rgba(c.warn)),
                                );
                            }
                        });
                    ui.add_space(4.0);
                }
            });

        (rescan, purge)
    }

    fn draw_terminal_tab(&self, ui: &mut Ui, skin: &SkinSpec) {
        let c = &skin.colors;
        ScrollArea::vertical()
            .id_salt("terminal-scroll")
            .max_height(324.0)
            .stick_to_bottom(true)
            .show(ui, |ui| {
                let fixes = self.port.read_inbox_fixes();
                let manifest_fixes = self
                    .manifest
                    .as_ref()
                    .map(|m| m.inbox_fixes.as_slice())
                    .unwrap_or(&[]);
                let display_fixes = if !fixes.is_empty() {
                    fixes.as_slice()
                } else {
                    manifest_fixes
                };
                if !display_fixes.is_empty() {
                    ui.label(
                        egui::RichText::new(format!(
                            "=== DEV PINGS / INBOX FIXES ({}) ===",
                            display_fixes.len()
                        ))
                        .font(FontId::new(10.0, FontFamily::Monospace))
                        .strong()
                        .color(rgba(c.ok)),
                    );
                    for fx in display_fixes {
                        ui.label(
                            egui::RichText::new(format!(
                                "[{}] {} ({}) — {}",
                                fx.code, fx.plugin_name, fx.fixed_in_release, fx.summary
                            ))
                            .font(FontId::new(9.0, FontFamily::Monospace))
                            .color(rgba(c.text)),
                        );
                    }
                    ui.add_space(6.0);
                }

                ui.label(
                    egui::RichText::new("=== .NFO / SESSION LOG ===")
                        .font(FontId::new(10.0, FontFamily::Monospace))
                        .strong()
                        .color(rgba(c.text_dim)),
                );
                for line in &self.terminal_log {
                    ui.label(
                        egui::RichText::new(line)
                            .font(FontId::new(9.0, FontFamily::Monospace))
                            .color(rgba(c.text_term)),
                    );
                }
            });
    }

    fn draw_dip_tab(
        &mut self,
        ui: &mut Ui,
        skin: &SkinSpec,
        skin_keys: &[(String, String)],
        active_skin: &str,
    ) -> (bool, bool, Option<String>) {
        let c = &skin.colors;
        let mut toggle_diag = false;
        let mut toggle_audio = false;
        let mut next_skin = None;

        ui.label(
            egui::RichText::new("HARDWARE DIP-SWITCH BANK")
                .font(FontId::new(10.0, FontFamily::Monospace))
                .strong()
                .color(rgba(c.text_dim)),
        );
        ui.add_space(6.0);

        if dip_row(
            ui,
            skin,
            "SW1 // DIAGNOSTICS TELEMETRY",
            "Toggles assets/manifold-diagnostics.json + MANIFOLD_DIAGNOSTICS=0",
            self.diag_status.enabled,
            if self.diag_status.enabled {
                "ENABLED"
            } else {
                "KILLED"
            },
        ) {
            toggle_diag = true;
        }
        ui.add_space(5.0);

        if dip_row(
            ui,
            skin,
            "SW2 // AUDIO DECK & SCOPE",
            "Lock-free SPSC PCM oscilloscope & snare-reactive glitch trigger",
            self.audio.is_playing(),
            if self.audio.is_playing() {
                "PLAYING"
            } else {
                "MUTED"
            },
        ) {
            toggle_audio = true;
        }
        ui.add_space(5.0);

        if dip_row(
            ui,
            skin,
            "SW3 // VST3 FORMAT TARGET",
            &format!("{}", self.port.install_paths().vst3_dir.display()),
            self.install_vst3,
            if self.install_vst3 { "ON" } else { "OFF" },
        ) {
            self.install_vst3 = !self.install_vst3;
        }
        ui.add_space(5.0);

        if dip_row(
            ui,
            skin,
            "SW4 // CLAP FORMAT TARGET",
            &format!("{}", self.port.install_paths().clap_dir.display()),
            self.install_clap,
            if self.install_clap { "ON" } else { "OFF" },
        ) {
            self.install_clap = !self.install_clap;
        }
        ui.add_space(8.0);

        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new("SKIN:")
                    .font(FontId::new(10.0, FontFamily::Monospace))
                    .color(rgba(c.text_dim)),
            );
            for (k, lbl) in skin_keys {
                let active = k == active_skin;
                let fg = if active {
                    rgba(c.accent_fg)
                } else {
                    rgba(c.text)
                };
                let bg = if active {
                    rgba(c.accent)
                } else {
                    rgba(c.bg_row)
                };
                if top_chip(ui, lbl, active, fg, bg, rgba(c.border_outer)) {
                    next_skin = Some(k.clone());
                }
            }
        });

        (toggle_diag, toggle_audio, next_skin)
    }

    /// Render the current fixed `680x420` frame offscreen to a PNG file (zero X11/GPU required).
    pub fn save_preview_png(&mut self, skin_id: &str, out_path: &Path) -> Result<(), String> {
        self.set_skin(skin_id);
        self.step_frame(Vec::new(), 0.1);
        self.step_frame(Vec::new(), 0.25);

        if let Some(parent) = out_path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let file = File::create(out_path).map_err(|e| e.to_string())?;
        let writer = BufWriter::new(file);
        let mut encoder = png::Encoder::new(writer, WINDOW_WIDTH, WINDOW_HEIGHT);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut png_writer = encoder.write_header().map_err(|e| e.to_string())?;
        let rgba_bytes: Vec<u8> = self.raster.rgba().flat_map(|px| px.into_iter()).collect();
        png_writer
            .write_image_data(&rgba_bytes)
            .map_err(|e| e.to_string())?;
        Ok(())
    }
}

fn rgba(c: [u8; 4]) -> Color32 {
    Color32::from_rgba_unmultiplied(c[0], c[1], c[2], c[3])
}

fn bone_rect(b: BoneRect) -> Rect {
    Rect::from_min_size(
        Pos2::new(b.x as f32, b.y as f32),
        Vec2::new(b.w as f32, b.h as f32),
    )
}

fn apply_skin_visuals(ctx: &Context, skin: &SkinSpec) {
    let c = &skin.colors;
    let mut visuals = egui::Visuals::dark();
    visuals.override_text_color = Some(rgba(c.text));
    visuals.panel_fill = rgba(c.bg);
    visuals.extreme_bg_color = rgba(c.bg_panel);
    visuals.widgets.noninteractive.bg_fill = rgba(c.bg_row);
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, rgba(c.border_inner));
    visuals.widgets.inactive.bg_fill = rgba(c.bg_row);
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, rgba(c.border_outer));
    visuals.widgets.hovered.bg_fill = rgba(c.bg_row_hover);
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, rgba(c.accent));
    visuals.widgets.active.bg_fill = rgba(c.accent);
    visuals.selection.bg_fill = rgba(c.accent);
    ctx.set_visuals(visuals);
}

fn draw_panel_chrome(painter: &egui::Painter, rect: Rect, skin: &SkinSpec) {
    let c = &skin.colors;
    if skin.hard_drop_shadow {
        let shadow = rect.translate(Vec2::new(3.0, 3.0));
        painter.rect_filled(shadow, CornerRadius::ZERO, rgba(c.border_strong));
    }
    painter.rect_filled(rect, CornerRadius::ZERO, rgba(c.bg_panel));
    painter.rect_stroke(
        rect,
        CornerRadius::ZERO,
        Stroke::new(1.0, rgba(c.border_outer)),
        StrokeKind::Inside,
    );
    if skin.double_border {
        painter.rect_stroke(
            rect.shrink(2.0),
            CornerRadius::ZERO,
            Stroke::new(1.0, rgba(c.border_inner)),
            StrokeKind::Inside,
        );
    }
    if skin.rivets {
        let rivet_col = rgba(c.border_strong);
        for pt in [
            Pos2::new(rect.min.x + 3.0, rect.min.y + 3.0),
            Pos2::new(rect.max.x - 3.0, rect.min.y + 3.0),
            Pos2::new(rect.min.x + 3.0, rect.max.y - 3.0),
            Pos2::new(rect.max.x - 3.0, rect.max.y - 3.0),
        ] {
            painter.circle_filled(pt, 1.3, rivet_col);
        }
    }
}

fn top_chip(
    ui: &mut Ui,
    label: &str,
    active: bool,
    fg: Color32,
    bg: Color32,
    border: Color32,
) -> bool {
    let btn = egui::Button::new(
        egui::RichText::new(label)
            .font(FontId::new(9.5, FontFamily::Monospace))
            .strong()
            .color(fg),
    )
    .fill(bg)
    .stroke(Stroke::new(if active { 1.2 } else { 1.0 }, border))
    .corner_radius(CornerRadius::ZERO)
    .min_size(Vec2::new(0.0, 19.0));
    ui.add(btn).clicked()
}

fn action_button(ui: &mut Ui, label: &str, bg: Color32, fg: Color32, w: f32, h: f32) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, h), Sense::click());
    ui.painter().rect_filled(rect, CornerRadius::ZERO, bg);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::ZERO,
        Stroke::new(1.0, fg.gamma_multiply(0.35)),
        StrokeKind::Inside,
    );
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::new(9.5, FontFamily::Monospace),
        fg,
    );
    resp.clicked()
}

fn dip_row(
    ui: &mut Ui,
    skin: &SkinSpec,
    title: &str,
    subtitle: &str,
    on: bool,
    state_label: &str,
) -> bool {
    let c = &skin.colors;
    let mut clicked = false;
    egui::Frame::NONE
        .fill(rgba(c.bg_row))
        .stroke(Stroke::new(1.0, rgba(c.border_inner)))
        .inner_margin(egui::Margin::symmetric(8, 5))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(
                        egui::RichText::new(title)
                            .font(FontId::new(10.0, FontFamily::Monospace))
                            .strong()
                            .color(rgba(c.text)),
                    );
                    ui.label(
                        egui::RichText::new(truncate_right(subtitle, 50))
                            .font(FontId::new(8.5, FontFamily::Monospace))
                            .color(rgba(c.text_dim)),
                    );
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let bg = if on { rgba(c.ok) } else { rgba(c.warn) };
                    if action_button(ui, state_label, bg, rgba(c.accent_fg), 70.0, 22.0) {
                        clicked = true;
                    }
                });
            });
        });
    clicked
}

fn truncate_right(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        s.to_owned()
    } else {
        let head: String = s.chars().take(max_chars.saturating_sub(1)).collect();
        format!("{head}…")
    }
}

fn truncate_left(s: &str, max_chars: usize) -> String {
    let total = s.chars().count();
    if total <= max_chars {
        s.to_owned()
    } else {
        let skip = total - max_chars.saturating_sub(1);
        let tail: String = s.chars().skip(skip).collect();
        format!("…{tail}")
    }
}
