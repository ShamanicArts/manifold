//! A complete plug-in editor without a window: the shared editor protocol in,
//! egui frames and protocol lines out. Platform presenters (X11 today) only
//! feed it input events and blit its pixels; tests drive it directly.

use std::time::Duration;

use egui::{Event, Pos2, RawInput, Rect, Vec2};
use manifold_ui::ProjectView;
use manifold_ui::theme::{Theme, ThemeId};
use serde_json::{Value, json};

use crate::face::PluginFace;
use crate::raster::Raster;

/// What an inbound protocol line asked of the presenter.
#[derive(Debug, PartialEq)]
pub enum Inbound {
    Redraw,
    Show,
    Hide,
    Resize { width: usize, height: usize },
    Scale(f32),
    Quit,
    Ignored,
}

/// Result of one frame.
pub struct Frame {
    /// Pixels changed and should be presented.
    pub painted: bool,
    /// When egui wants to run again without new input (`None`: only on input).
    pub repaint_after: Option<Duration>,
    /// Semantic AccessKit tree update produced by egui for native screen readers
    /// (VoiceOver on macOS, NVDA/JAWS/Narrator on Windows, Orca/AT-SPI on Linux).
    pub accesskit_update: Option<egui::accesskit::TreeUpdate>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct DiagnosticBannerState {
    title: String,
    summary: String,
    remediation: String,
    details: String,
    reported: bool,
    collapsed: bool,
    show_details: bool,
}

pub struct PluginView {
    context: egui::Context,
    view: ProjectView,
    face: Option<PluginFace>,
    diagnostic_banner: Option<DiagnosticBannerState>,
    raster: Raster,
    events: Vec<Event>,
    outbound: Vec<String>,
    dirty: bool,
    focused: bool,
    accesskit_enabled: bool,
    pixels_per_point: f32,
}

impl PluginView {
    /// A view of `width` x `height` physical pixels. Its first outbound line
    /// is `editor-ready`, exactly like the WebView editor's.
    pub fn new(width: usize, height: usize) -> Self {
        let context = egui::Context::default();
        context.set_theme(egui::Theme::Dark);
        context.enable_accesskit();
        Self {
            context,
            view: ProjectView::default(),
            face: None,
            diagnostic_banner: None,
            raster: Raster::new(width, height),
            events: Vec::new(),
            outbound: vec![json!({"version": 1, "kind": "editor-ready"}).to_string()],
            dirty: true,
            focused: true,
            accesskit_enabled: true,
            pixels_per_point: 1.0,
        }
    }

    pub fn enable_accesskit(&mut self) {
        self.accesskit_enabled = true;
        self.context.enable_accesskit();
        self.dirty = true;
    }

    pub fn disable_accesskit(&mut self) {
        self.accesskit_enabled = false;
        self.context.disable_accesskit();
    }

    pub fn is_accesskit_enabled(&self) -> bool {
        self.accesskit_enabled
    }

    pub fn set_focused(&mut self, focused: bool) {
        if self.focused != focused {
            self.focused = focused;
            self.events.push(Event::WindowFocused(focused));
            self.dirty = true;
        }
    }

    pub fn is_focused(&self) -> bool {
        self.focused
    }

    pub fn wants_keyboard_input(&self) -> bool {
        self.context.egui_wants_keyboard_input() || self.context.memory(|m| m.focused().is_some())
    }

    pub fn mark_dirty(&mut self) {
        self.dirty = true;
    }

    /// Apply one host-to-editor protocol line (`state`, `show`, `hide`,
    /// `quit`; status and creator messages have no native surface).
    pub fn receive_line(&mut self, line: &str) -> Inbound {
        let Ok(message) = serde_json::from_str::<Value>(line) else {
            return Inbound::Ignored;
        };
        match message["kind"].as_str() {
            Some("state") => {
                let document = &message["document"];
                if self.face.is_none() {
                    let theme_val = &document["device"]["presentation"]["theme"];
                    if !theme_val.is_null() {
                        self.view.set_theme(Theme::from_json(theme_val));
                    }
                    match PluginFace::from_device(&document["device"])
                        .ok()
                        .or_else(|| PluginFace::from_document_controls(document))
                    {
                        Some(face) => self.face = Some(face),
                        None => return Inbound::Ignored,
                    }
                }
                let Some(face) = self.face.as_mut() else {
                    return Inbound::Ignored;
                };
                let snapshot = face.snapshot(document);
                if self.view.receive(&snapshot).is_err() {
                    return Inbound::Ignored;
                }
                self.dirty = true;
                Inbound::Redraw
            }
            Some("diagnostic-banner") => {
                let title = message["title"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .unwrap_or("WebView UI unavailable — running in fallback mode")
                    .to_owned();
                let summary = message["summary"].as_str().unwrap_or_default().to_owned();
                let remediation = message["remediation"]
                    .as_str()
                    .unwrap_or_default()
                    .to_owned();
                let details = message["details"].as_str().unwrap_or_default().to_owned();
                let reported = message["reported"].as_bool().unwrap_or(false);
                self.diagnostic_banner = Some(DiagnosticBannerState {
                    title,
                    summary,
                    remediation,
                    details,
                    reported,
                    collapsed: false,
                    show_details: false,
                });
                self.dirty = true;
                Inbound::Redraw
            }
            Some("show") => {
                self.dirty = true;
                Inbound::Show
            }
            Some("hide") => Inbound::Hide,
            Some("resize") => {
                let width = message["width"]
                    .as_u64()
                    .map(|v| (v as usize).clamp(320, 4096));
                let height = message["height"]
                    .as_u64()
                    .map(|v| (v as usize).clamp(160, 2560));
                if let (Some(width), Some(height)) = (width, height) {
                    self.resize(width, height);
                    Inbound::Resize { width, height }
                } else {
                    Inbound::Ignored
                }
            }
            Some("scale") => {
                if let Some(scale) = message["pixelsPerPoint"]
                    .as_f64()
                    .filter(|v| v.is_finite() && *v > 0.0)
                {
                    let clamped = (scale as f32).clamp(0.5, 4.0);
                    self.set_scale(clamped);
                    Inbound::Scale(clamped)
                } else {
                    Inbound::Ignored
                }
            }
            Some("theme") => {
                if !message["theme"].is_null() {
                    self.set_theme(Theme::from_json(&message["theme"]));
                    Inbound::Redraw
                } else {
                    Inbound::Ignored
                }
            }
            Some("quality-status") => {
                if !message["quality"].is_null() {
                    if let Ok(q) = serde_json::from_value::<manifold_ui::ViewQualityState>(
                        message["quality"].clone(),
                    ) {
                        self.view.state.quality = q;
                    }
                    if let Some(face) = self.face.as_mut() {
                        face.update_quality(message["quality"].clone());
                    }
                    self.dirty = true;
                    Inbound::Redraw
                } else {
                    Inbound::Ignored
                }
            }
            Some("parameters-delta") => {
                let Some(face) = self.face.as_mut() else {
                    return Inbound::Ignored;
                };
                let updates = face.apply_parameter_deltas(&message["changes"]);
                if updates.is_empty() {
                    return Inbound::Ignored;
                }
                for (path, physical) in updates {
                    if let Some(param) = self
                        .view
                        .state
                        .parameters
                        .iter_mut()
                        .find(|p| p.path == path)
                    {
                        param.value = physical;
                    }
                }
                self.view.state.revision = face.revision();
                self.dirty = true;
                Inbound::Redraw
            }
            Some("network-status") => {
                if !message["network"].is_null() {
                    if let Ok(n) = serde_json::from_value::<manifold_ui::ViewNetworkState>(
                        message["network"].clone(),
                    ) {
                        self.view.state.network = n;
                    }
                    if let Some(face) = self.face.as_mut() {
                        face.update_network(message["network"].clone());
                    }
                    self.dirty = true;
                    Inbound::Redraw
                } else {
                    Inbound::Ignored
                }
            }
            Some("quit") => Inbound::Quit,
            _ => Inbound::Ignored,
        }
    }

    /// Queue one input event (in points, top-left origin) for the next frame.
    pub fn push_event(&mut self, event: Event) {
        self.events.push(event);
        self.dirty = true;
    }

    /// Forward an OS screen-reader AccessKit action (`Focus`, `Click`, `Increment`,
    /// `Decrement`, `SetValue`) into `egui` for the next frame.
    pub fn handle_accesskit_action(&mut self, request: egui::accesskit::ActionRequest) {
        self.events.push(Event::AccessKitActionRequest(request));
        self.dirty = true;
    }

    pub fn needs_frame(&self) -> bool {
        self.dirty
    }

    pub fn name(&self) -> Option<&str> {
        self.face.as_ref().map(PluginFace::name)
    }

    pub fn scale(&self) -> f32 {
        self.pixels_per_point
    }

    pub fn set_theme(&mut self, theme: Theme) {
        self.view.set_theme(theme);
        self.dirty = true;
    }

    pub fn theme(&self) -> &Theme {
        &self.view.theme
    }

    pub fn set_scale(&mut self, pixels_per_point: f32) {
        let clamped = pixels_per_point.clamp(0.5, 4.0);
        if (self.pixels_per_point - clamped).abs() > 1e-4 {
            self.pixels_per_point = clamped;
            self.context.set_pixels_per_point(clamped);
            self.dirty = true;
        }
    }

    pub fn resize(&mut self, width: usize, height: usize) {
        let width = width.clamp(320, 4096);
        let height = height.clamp(160, 2560);
        if self.raster.size() != (width, height) {
            self.raster.resize(width, height);
            self.dirty = true;
        }
    }

    /// Suggested logical `(width, height)` fitted to the device's authored face.
    pub fn preferred_size(&self) -> Option<(u32, u32)> {
        self.face.as_ref().map(PluginFace::preferred_size)
    }

    /// Run egui once at `time` seconds, paint, and turn its commands into
    /// outbound protocol lines.
    pub fn frame(&mut self, time: f64) -> Frame {
        self.dirty = false;
        let (width, height) = self.raster.size();
        self.context.set_pixels_per_point(self.pixels_per_point);
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(
                Pos2::ZERO,
                Vec2::new(width as f32, height as f32) / self.pixels_per_point,
            )),
            time: Some(time),
            focused: self.focused,
            events: std::mem::take(&mut self.events),
            ..Default::default()
        };
        let view = &mut self.view;
        let face = &mut self.face;
        let diagnostic_banner = &mut self.diagnostic_banner;
        let mut chosen_preset: Option<usize> = None;
        let mut chosen_theme: Option<ThemeId> = None;
        let mut chosen_ab: Option<bool> = None;
        let mut copy_ab = false;
        let mut output = self.context.run_ui(input, |ui| {
            let root_name = face
                .as_ref()
                .map(PluginFace::name)
                .filter(|n| !n.is_empty())
                .unwrap_or("Manifold Plug-in");
            ui.ctx()
                .accesskit_node_builder(egui::accesskit_root_id(), |builder| {
                    builder.set_label(root_name.to_owned());
                });
            ui.ctx().set_theme(if view.theme.light {
                egui::Theme::Light
            } else {
                egui::Theme::Dark
            });
            view.theme.apply_visuals(ui.ctx());
            if let Some(banner) = diagnostic_banner.as_mut() {
                let bg = if view.theme.light {
                    egui::Color32::from_rgb(255, 241, 224)
                } else {
                    egui::Color32::from_rgb(64, 34, 14)
                };
                let border = egui::Color32::from_rgb(235, 146, 36);
                let title_color = if view.theme.light {
                    egui::Color32::from_rgb(138, 52, 0)
                } else {
                    egui::Color32::from_rgb(255, 206, 118)
                };
                let body_color = if view.theme.light {
                    egui::Color32::from_rgb(48, 28, 12)
                } else {
                    egui::Color32::from_rgb(245, 232, 214)
                };
                let badge_color = if view.theme.light {
                    egui::Color32::from_rgb(18, 116, 62)
                } else {
                    egui::Color32::from_rgb(122, 230, 166)
                };
                let banner_frame = egui::Frame::new()
                    .fill(bg)
                    .inner_margin(egui::Margin::symmetric(12, 8))
                    .stroke(egui::Stroke::new(1.5, border));
                egui::Panel::top("manifold_diagnostic_banner")
                    .frame(banner_frame)
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new(format!("⚠ {}", banner.title))
                                    .strong()
                                    .color(title_color),
                            );
                            if banner.reported {
                                ui.separator();
                                ui.label(
                                    egui::RichText::new("Crash report automatically sent")
                                        .small()
                                        .strong()
                                        .color(badge_color),
                                );
                            }
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    let toggle_label = if banner.collapsed {
                                        "Show warning"
                                    } else {
                                        "Hide details"
                                    };
                                    if ui.small_button(toggle_label).clicked() {
                                        banner.collapsed = !banner.collapsed;
                                    }
                                },
                            );
                        });
                        if !banner.collapsed {
                            if !banner.summary.is_empty() {
                                ui.add_space(4.0);
                                ui.label(
                                    egui::RichText::new(&banner.summary)
                                        .strong()
                                        .color(body_color),
                                );
                            }
                            if !banner.remediation.is_empty() {
                                ui.add_space(4.0);
                                egui::Frame::new()
                                    .fill(if view.theme.light {
                                        egui::Color32::from_rgb(248, 232, 210)
                                    } else {
                                        egui::Color32::from_rgb(36, 20, 10)
                                    })
                                    .inner_margin(egui::Margin::symmetric(8, 6))
                                    .corner_radius(4.0)
                                    .show(ui, |ui| {
                                        ui.label(
                                            egui::RichText::new(&banner.remediation)
                                                .monospace()
                                                .small()
                                                .color(body_color),
                                        );
                                    });
                            }
                            if !banner.details.is_empty() {
                                ui.add_space(4.0);
                                let details_label = if banner.show_details {
                                    "Hide technical log"
                                } else {
                                    "Show technical log"
                                };
                                if ui.small_button(details_label).clicked() {
                                    banner.show_details = !banner.show_details;
                                }
                                if banner.show_details {
                                    egui::ScrollArea::vertical()
                                        .max_height(96.0)
                                        .show(ui, |ui| {
                                            ui.label(
                                                egui::RichText::new(&banner.details)
                                                    .monospace()
                                                    .small()
                                                    .color(body_color),
                                            );
                                        });
                                }
                            }
                        }
                    });
            }
            if let Some(face) = face.as_ref() {
                let bar_frame = egui::Frame::new()
                    .fill(view.theme.panel)
                    .inner_margin(egui::Margin::symmetric(10, 6))
                    .stroke(egui::Stroke::new(1.0, view.theme.border));
                egui::Panel::top("manifold_preset_bar")
                    .frame(bar_frame)
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let bar_group = manifold_ui::widgets::begin_container_accessibility(
                                ui,
                                egui::accesskit::Role::Toolbar,
                                "Plug-in Toolbar",
                            );
                            ui.strong(face.name());
                            if !face.presets().is_empty() {
                                ui.separator();
                                let current = face
                                    .selected_preset()
                                    .and_then(|idx| face.presets().get(idx))
                                    .map(|p| p.name.as_str())
                                    .unwrap_or("Presets");
                                let preset_cb =
                                    egui::ComboBox::from_id_salt("manifold_factory_presets")
                                        .selected_text(current)
                                        .show_ui(ui, |ui| {
                                            for (idx, preset) in face.presets().iter().enumerate() {
                                                let selected = face.selected_preset() == Some(idx);
                                                if ui
                                                    .selectable_label(selected, &preset.name)
                                                    .clicked()
                                                {
                                                    chosen_preset = Some(idx);
                                                }
                                            }
                                        });
                                ui.ctx().accesskit_node_builder(preset_cb.response.id, |b| {
                                    b.set_role(egui::accesskit::Role::ComboBox);
                                    b.set_label("Factory Preset".to_owned());
                                    b.set_value(current.to_owned());
                                });
                                if preset_cb.response.has_focus() {
                                    manifold_ui::widgets::draw_focus_ring(
                                        ui.painter(),
                                        preset_cb.response.rect,
                                        view.theme.control_radius,
                                        &view.theme,
                                    );
                                }
                            }
                            ui.separator();
                            let is_b = face.is_slot_b();
                            let btn_a = ui.selectable_label(!is_b, "A");
                            if btn_a.clicked() {
                                chosen_ab = Some(false);
                            }
                            ui.ctx().accesskit_node_builder(btn_a.id, |b| {
                                b.set_role(egui::accesskit::Role::RadioButton);
                                b.set_label("Compare Slot A".to_owned());
                                b.set_toggled(if !is_b {
                                    egui::accesskit::Toggled::True
                                } else {
                                    egui::accesskit::Toggled::False
                                });
                            });
                            if btn_a.has_focus() {
                                manifold_ui::widgets::draw_focus_ring(
                                    ui.painter(),
                                    btn_a.rect,
                                    view.theme.control_radius,
                                    &view.theme,
                                );
                            }
                            let btn_b = ui.selectable_label(is_b, "B");
                            if btn_b.clicked() {
                                chosen_ab = Some(true);
                            }
                            ui.ctx().accesskit_node_builder(btn_b.id, |b| {
                                b.set_role(egui::accesskit::Role::RadioButton);
                                b.set_label("Compare Slot B".to_owned());
                                b.set_toggled(if is_b {
                                    egui::accesskit::Toggled::True
                                } else {
                                    egui::accesskit::Toggled::False
                                });
                            });
                            if btn_b.has_focus() {
                                manifold_ui::widgets::draw_focus_ring(
                                    ui.painter(),
                                    btn_b.rect,
                                    view.theme.control_radius,
                                    &view.theme,
                                );
                            }
                            let copy_btn = ui
                                .small_button(if is_b { "B>A" } else { "A>B" })
                                .on_hover_text(
                                    "Copy active parameter state to the other compare slot",
                                );
                            if copy_btn.clicked() {
                                copy_ab = true;
                            }
                            ui.ctx().accesskit_node_builder(copy_btn.id, |b| {
                                b.set_role(egui::accesskit::Role::Button);
                                b.set_label(if is_b {
                                    "Copy B to A".to_owned()
                                } else {
                                    "Copy A to B".to_owned()
                                });
                            });
                            if copy_btn.has_focus() {
                                manifold_ui::widgets::draw_focus_ring(
                                    ui.painter(),
                                    copy_btn.rect,
                                    view.theme.control_radius,
                                    &view.theme,
                                );
                            }
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    let theme_cb =
                                        egui::ComboBox::from_id_salt("manifold_theme_picker")
                                            .selected_text(view.theme.id.label())
                                            .width(126.0)
                                            .show_ui(ui, |ui| {
                                                for id in ThemeId::ALL {
                                                    let selected = view.theme.id == id;
                                                    if ui
                                                        .selectable_label(selected, id.label())
                                                        .clicked()
                                                    {
                                                        chosen_theme = Some(id);
                                                    }
                                                }
                                            });
                                    ui.ctx().accesskit_node_builder(theme_cb.response.id, |b| {
                                        b.set_role(egui::accesskit::Role::ComboBox);
                                        b.set_label("Theme".to_owned());
                                        b.set_value(view.theme.id.label().to_owned());
                                    });
                                    if theme_cb.response.has_focus() {
                                        manifold_ui::widgets::draw_focus_ring(
                                            ui.painter(),
                                            theme_cb.response.rect,
                                            view.theme.control_radius,
                                            &view.theme,
                                        );
                                    }
                                },
                            );
                            manifold_ui::widgets::finish_container_accessibility(
                                ui,
                                bar_group,
                                ui.min_rect(),
                            );
                        });
                    });
                egui::CentralPanel::default()
                    .frame(egui::Frame::new().fill(view.theme.canvas))
                    .show(ui, |ui| view.frame(ui));
            } else {
                view.frame(ui);
            }
        });
        if let Some(theme_id) = chosen_theme {
            self.view.set_theme(Theme::preset(theme_id));
            self.dirty = true;
        }
        if let Some(to_b) = chosen_ab
            && let Some(face) = self.face.as_mut()
        {
            let gestures = face.select_ab(to_b);
            self.outbound.extend(gestures.iter().map(|g| g.line()));
            self.dirty = true;
        }
        if copy_ab && let Some(face) = self.face.as_mut() {
            face.copy_ab();
        }
        if let Some(index) = chosen_preset
            && let Some(face) = self.face.as_mut()
        {
            let gestures = face.apply_preset(index);
            self.outbound.extend(gestures.iter().map(|g| g.line()));
        }
        let pointer_down = self.context.input(|input| input.pointer.any_down());
        self.raster.update_textures(&output.textures_delta);
        output.textures_delta.clear();
        let primitives = self
            .context
            .tessellate(output.shapes, output.pixels_per_point);
        self.raster
            .paint(&primitives, output.pixels_per_point, self.view.theme.canvas);
        self.pixels_per_point = output.pixels_per_point;
        self.drain(pointer_down);
        let repaint_after = output
            .viewport_output
            .values()
            .map(|viewport| viewport.repaint_delay)
            .min()
            .filter(|delay| *delay < Duration::from_secs(3600));
        let accesskit_update = output.platform_output.accesskit_update.take();
        Frame {
            painted: true,
            repaint_after,
            accesskit_update,
        }
    }

    fn drain(&mut self, pointer_down: bool) {
        let Some(face) = self.face.as_mut() else {
            self.view.commands.clear();
            return;
        };
        for command in std::mem::take(&mut self.view.commands) {
            match face.translate(&command) {
                Ok(gestures) => self.outbound.extend(gestures.iter().map(|g| g.line())),
                // Refusals are reported the way the WebView editor's console
                // would; nothing reaches the host.
                Err(reason) => eprintln!("Manifold native editor: {reason}"),
            }
        }
        if !pointer_down {
            let (gestures, reconciled) = face.release_and_reconcile();
            self.outbound
                .extend(gestures.iter().map(|gesture| gesture.line()));
            if !reconciled.is_empty() {
                for (path, physical) in reconciled {
                    if let Some(param) = self
                        .view
                        .state
                        .parameters
                        .iter_mut()
                        .find(|p| p.path == path)
                    {
                        param.value = physical;
                    }
                }
                self.view.state.revision = face.revision();
                self.dirty = true;
            }
        }
    }

    /// Editor-to-host protocol lines produced since the last call.
    pub fn take_outbound(&mut self) -> Vec<String> {
        std::mem::take(&mut self.outbound)
    }

    pub fn size(&self) -> (usize, usize) {
        self.raster.size()
    }

    /// The last painted frame as 8-bit premultiplied RGBA, row-major.
    pub fn rgba(&self) -> impl Iterator<Item = [u8; 4]> + '_ {
        self.raster.rgba()
    }

    /// Screen rectangles of the parameter controls drawn last frame, keyed by
    /// path, as `ProjectView` records them for hit-testing and agents.
    pub fn control_geometry(&self) -> &[Value] {
        &self.view.control_geometry
    }

    /// Bounded sub-rects of `{ type: "web-slot" }` leaves drawn last frame, so
    /// native GUI hosts can position optional OS child WebViews cleanly.
    pub fn web_slots(&self) -> &[manifold_ui::WebSlotRect] {
        self.view.web_slots()
    }
}

#[cfg(test)]
mod diagnostic_fallback_tests {
    use super::*;

    #[test]
    fn diagnostic_banner_and_controls_fallback_render_for_webview_only_plugin() {
        let mut view = PluginView::new(720, 480);
        let banner_line = json!({
            "version": 1,
            "kind": "diagnostic-banner",
            "title": "WebView UI unavailable — running in fallback mode",
            "summary": "WebView UI failed to launch: missing libwebkit2gtk-4.1.so.0",
            "remediation": "programs.nix-ld.libraries = with pkgs; [ webkitgtk_4_1 gtk3 libsoup_3 glib ];",
            "details": "exitCode=127",
            "reported": true
        })
        .to_string();
        assert_eq!(view.receive_line(&banner_line), Inbound::Redraw);

        // WebView-only or Studio Graph state with no declarative device.endpoints:
        let state_line = json!({
            "kind": "state",
            "document": {
                "title": "Chimera",
                "device": {},
                "controls": [
                    {
                        "id": 1,
                        "nodeId": 10,
                        "parameterId": 0,
                        "name": "Cutoff",
                        "min": 20.0,
                        "max": 20000.0,
                        "normalized": 0.5,
                        "unit": "Hz",
                        "discrete": false
                    },
                    {
                        "id": 2,
                        "nodeId": 10,
                        "parameterId": 1,
                        "name": "Mix",
                        "min": 0.0,
                        "max": 1.0,
                        "normalized": 0.75,
                        "unit": "",
                        "discrete": false
                    }
                ]
            }
        })
        .to_string();
        assert_eq!(view.receive_line(&state_line), Inbound::Redraw);
        assert_eq!(view.name(), Some("Chimera"));
        let frame = view.frame(0.0);
        assert!(frame.painted);
        assert!(view.rgba().any(|px| px[3] > 0));
    }
}
