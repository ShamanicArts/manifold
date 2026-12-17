//! Presentation-only egui client of the public live-project model. The Studio
//! workspace that edits projects lives in the Studio application crate.
//! Input snapshots and output commands never access or own a DSP kernel.
pub use egui;
use egui::{Color32, Pos2, Sense, Stroke, Vec2};
use serde::Deserialize;
pub mod gesture;
pub mod theme;
pub mod widgets;
pub mod widgets_rich;

#[derive(Clone, Default, Deserialize)]
pub struct Component {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub base: String,
    #[serde(default)]
    pub choices: Vec<String>,
    #[serde(default, rename = "choiceValues")]
    pub choice_values: Vec<f64>,
    #[serde(default, rename = "disabledChoices")]
    pub disabled_choices: Vec<usize>,
    #[serde(default, rename = "inlineChoices")]
    pub inline_choices: bool,
    #[serde(default)]
    pub group: String,
    #[serde(default, rename = "firstNote")]
    pub first_note: Option<u8>,
    #[serde(default, rename = "noteCount")]
    pub note_count: Option<u8>,
    #[serde(default, rename = "activeNotes")]
    pub active_notes: Vec<u8>,
    #[serde(default)]
    pub points: Vec<[f32; 2]>,
    #[serde(default)]
    pub color: String,
    #[serde(default)]
    pub palette: String,
    #[serde(default)]
    pub style: ComponentStyle,
    #[serde(default)]
    pub height: Option<f32>,
    #[serde(default, rename = "fontSize")]
    pub font_size: Option<f32>,
    #[serde(default)]
    pub widget: String,
    #[serde(default)]
    pub unit: String,
    #[serde(default, rename = "xPath")]
    pub x_path: String,
    #[serde(default, rename = "yPath")]
    pub y_path: String,
    #[serde(default, rename = "xLabel")]
    pub x_label: String,
    #[serde(default, rename = "yLabel")]
    pub y_label: String,
    #[serde(default, rename = "attackPath")]
    pub attack_path: String,
    #[serde(default, rename = "decayPath")]
    pub decay_path: String,
    #[serde(default, rename = "sustainPath")]
    pub sustain_path: String,
    #[serde(default, rename = "releasePath")]
    pub release_path: String,
    #[serde(default)]
    pub root: String,
    #[serde(default)]
    pub scale: String,
    #[serde(default, rename = "scaleMode")]
    pub scale_mode: String,
    #[serde(default, rename = "chordSet")]
    pub chord_set: String,
    #[serde(default)]
    pub octave: Option<u8>,
    #[serde(default, rename = "targetLufs")]
    pub target_lufs: Option<f64>,
    #[serde(default)]
    pub orientation: String,
    #[serde(default)]
    pub value: Option<f64>,
}

/// Portable presentation colors. These are consumed only on the UI thread.
#[derive(Clone, Default, Deserialize)]
pub struct ComponentStyle {
    #[serde(default)]
    pub accent: String,
    #[serde(default)]
    pub background: String,
    #[serde(default)]
    pub text: String,
}
fn color(value: &str, fallback: Color32) -> Color32 {
    if value.len() != 7 || !value.starts_with('#') {
        return fallback;
    }
    u32::from_str_radix(&value[1..], 16)
        .map(|rgb| Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8))
        .unwrap_or(fallback)
}
fn heading_color(
    components: &[Component],
    group: &str,
    theme: &theme::Theme,
    fallback: Color32,
) -> Color32 {
    components
        .iter()
        .find(|c| c.group == group && (!c.style.accent.is_empty() || !c.palette.is_empty()))
        .map(|c| {
            if !c.style.accent.is_empty() {
                color(&c.style.accent, fallback)
            } else {
                theme
                    .palette_pair(&c.palette)
                    .map(|p| p.colour)
                    .unwrap_or(fallback)
            }
        })
        .unwrap_or(fallback)
}

#[derive(Clone, Default, Deserialize)]
pub struct ViewAnalysis {
    #[serde(default)]
    pub waveform: Vec<f32>,
    #[serde(default)]
    pub bands: Vec<f32>,
    #[serde(default)]
    pub rms: f32,
    #[serde(default)]
    pub peak: f32,
    #[serde(default, rename = "peakHz")]
    pub peak_hz: f32,
    #[serde(default, rename = "sampleRate")]
    pub sample_rate: f32,
    #[serde(default, rename = "lufsM")]
    pub lufs_m: Option<f32>,
    #[serde(default, rename = "lufsS")]
    pub lufs_s: Option<f32>,
    #[serde(default, rename = "lufsI")]
    pub lufs_i: Option<f32>,
    #[serde(default, rename = "truePeak")]
    pub true_peak: Option<f32>,
}

#[derive(Clone, Default, Deserialize, serde::Serialize)]
pub struct Parameter {
    pub path: String,
    pub min: f64,
    pub max: f64,
    pub value: f64,
    #[serde(default)]
    pub default: f64,
    #[serde(default)]
    pub discrete: bool,
    #[serde(default)]
    pub operation: String,
}

#[derive(Default, Deserialize)]
pub struct ViewSnapshot {
    #[serde(default)]
    pub revision: u64,
    #[serde(default)]
    pub components: Vec<Component>,
    #[serde(default)]
    pub parameters: Vec<Parameter>,
    #[serde(default)]
    pub analysis: ViewAnalysis,
}

#[derive(Default)]
pub struct ProjectView {
    pub state: ViewSnapshot,
    pub commands: Vec<serde_json::Value>,
    repaint: Option<egui::Context>,
    pub control_geometry: Vec<serde_json::Value>,
    keyboard_held: std::collections::BTreeMap<(String, u8), ()>,
    chord_pad_states: std::collections::BTreeMap<String, widgets_rich::ChordPadState>,
    /// Active group palette name (`cyan`, `amber`, `violet`, ...) propagated to
    /// children that do not specify an explicit `palette` or `style.accent`.
    current_group_palette_name: Option<&'static str>,
    /// The computer keyboard plays on-screen keyboards unless the user turns it off.
    pub computer_keys_off: bool,
    /// Controls moved by the gesture in progress, with the value each had when
    /// it began. Releasing the pointer turns them into one deliberate edit.
    gesture_from: std::collections::BTreeMap<String, (f64, f64)>,
    /// Active Manifold theme tokens (shared across web and native egui faces).
    pub theme: theme::Theme,
}

impl ProjectView {
    pub fn set_theme(&mut self, theme: theme::Theme) {
        self.theme = theme;
        if let Some(ctx) = &self.repaint {
            ctx.request_repaint();
        }
    }
    pub fn receive(&mut self, json: &str) -> Result<(), serde_json::Error> {
        let next: ViewSnapshot = serde_json::from_str(json)?;
        let removed: Vec<_> =
            self.keyboard_held
                .keys()
                .filter(|(owner, _)| {
                    !next.components.iter().any(|c| {
                        c.kind == "keyboard" && owner.starts_with(&format!("egui:{}:", c.id))
                    })
                })
                .cloned()
                .collect();
        for (owner, note) in removed {
            self.note(&owner, note, false);
        }
        self.state = next;
        if let Some(ctx) = &self.repaint {
            ctx.request_repaint();
        }
        Ok(())
    }
    fn parameter(&self, path: &str) -> Option<Parameter> {
        self.state
            .parameters
            .iter()
            .find(|p| p.path == path)
            .cloned()
    }
    fn change(&mut self, path: &str, value: f64) {
        let current = self.parameter(path);
        let operation = current
            .as_ref()
            .filter(|p| !p.operation.is_empty())
            .map(|p| p.operation.clone())
            .unwrap_or_else(|| "parameter.set".into());
        if operation == "parameter.set"
            && let Some(current) = current
        {
            self.gesture_from
                .entry(path.to_owned())
                .or_insert((current.value, value))
                .1 = value;
        }
        self.commands
            .push(serde_json::json!({"operation":operation, "path":path,
            "value":value, "origin":"egui"}));
        if let Some(p) = self.state.parameters.iter_mut().find(|p| p.path == path) {
            p.value = value;
        }
    }
    fn response(&mut self, ui: &mut egui::Ui, base: &str) {
        let cutoff_path = format!("{base}/cutoff");
        let resonance_path = format!("{base}/resonance");
        let Some(cutoff) = self.parameter(&cutoff_path) else {
            return;
        };
        let Some(resonance) = self.parameter(&resonance_path) else {
            return;
        };
        let mode = self
            .parameter(&format!("{base}/type"))
            .map_or(0, |p| p.value as u32);
        let (rect, response) = ui.allocate_exact_size(
            Vec2::new(ui.available_width(), 190.0),
            Sense::click_and_drag(),
        );
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 4.0, Color32::from_rgb(13, 20, 32));
        let x_of = |hz: f64| {
            rect.left()
                + ((hz.ln() - 80_f64.ln()) / (16000_f64.ln() - 80_f64.ln())) as f32 * rect.width()
        };
        for hz in [100.0, 500.0, 1000.0, 5000.0, 10000.0] {
            painter.line_segment(
                [
                    Pos2::new(x_of(hz), rect.top()),
                    Pos2::new(x_of(hz), rect.bottom()),
                ],
                Stroke::new(1.0, Color32::from_rgb(26, 26, 58)),
            );
        }
        let colour = [
            Color32::from_rgb(167, 139, 250),
            Color32::from_rgb(56, 189, 248),
            Color32::from_rgb(251, 113, 133),
            Color32::from_rgb(74, 222, 128),
        ][mode.min(3) as usize];
        let y_of = |m: f64| {
            rect.center().y
                - (20.0 * (m + 1e-10).log10()).clamp(-14.0, 14.0) as f32 / 14.0
                    * rect.height()
                    * 0.45
        };
        for db in [-24., -12., 0., 12., 24.] {
            let y = rect.center().y - db / 14. * rect.height() * 0.45;
            if y >= rect.top() && y <= rect.bottom() {
                painter.line_segment(
                    [Pos2::new(rect.left(), y), Pos2::new(rect.right(), y)],
                    Stroke::new(1., Color32::from_rgb(26, 26, 58)),
                );
            }
        }
        let points: Vec<Pos2> = (0..=200)
            .map(|i| {
                let hz = (80_f64.ln() + i as f64 / 200.0 * (16000_f64.ln() - 80_f64.ln()))
                    .exp()
                    .clamp(cutoff.value * 0.25, cutoff.value * 4.0);
                let r = hz / cutoff.value;
                let q = (resonance.value * 2.0).max(0.5);
                let d = ((1.0 - r * r).powi(2) + (r / q).powi(2)).max(1e-10).sqrt();
                let magnitude = match mode {
                    0 => 1.0 / d,
                    1 => r / q / d,
                    2 => r * r / d,
                    _ => (1.0 - r * r).abs() / d,
                };
                Pos2::new(
                    rect.left() + i as f32 / 200.0 * rect.width(),
                    y_of(magnitude),
                )
            })
            .collect();
        let fill = Color32::from_rgba_unmultiplied(colour.r(), colour.g(), colour.b(), 51);
        for point in &points {
            painter.line_segment(
                [*point, Pos2::new(point.x, rect.center().y)],
                Stroke::new(1., fill),
            );
        }
        painter.add(egui::Shape::line(points, Stroke::new(2.0, colour)));
        painter.line_segment(
            [
                Pos2::new(x_of(cutoff.value), rect.top()),
                Pos2::new(x_of(cutoff.value), rect.bottom()),
            ],
            Stroke::new(
                1.0,
                Color32::from_rgba_unmultiplied(colour.r(), colour.g(), colour.b(), 102),
            ),
        );
        let q = (resonance.value * 2.).max(0.5);
        let peak = match mode {
            0 | 2 => q,
            1 => 1.,
            _ => 0.,
        };
        painter.circle_filled(
            Pos2::new(x_of(cutoff.value), y_of(peak)),
            5.,
            Color32::WHITE,
        );
        painter.text(
            rect.left_top() + Vec2::new(4., 4.),
            egui::Align2::LEFT_TOP,
            "FILTER",
            egui::FontId::proportional(11.),
            colour,
        );
        if (response.dragged() || response.drag_stopped() || response.clicked())
            && let Some(pos) = response.interact_pointer_pos()
        {
            let x = ((pos.x - rect.left()) / rect.width()).clamp(0.0, 1.0) as f64;
            let y = ((pos.y - rect.top()) / rect.height()).clamp(0.0, 1.0) as f64;
            self.change(
                &cutoff_path,
                (80_f64.ln() + x * (16000_f64.ln() - 80_f64.ln()))
                    .exp()
                    .round(),
            );
            self.change(
                &resonance_path,
                ((0.1 + (1.0 - y) * 1.9) * 100.0).round() / 100.0,
            );
        }
    }
    /// Moving a control sends values as they change; those are not history.
    /// When the pointer is released, each moved control is committed once as
    /// an undoable edit from where the gesture began.
    fn settle(&mut self, ui: &egui::Ui) {
        if self.gesture_from.is_empty() || ui.input(|input| input.pointer.any_down()) {
            return;
        }
        for (path, (from, value)) in std::mem::take(&mut self.gesture_from) {
            if value != from {
                self.commands
                    .push(serde_json::json!({"operation":"parameter.set","path":path,
                    "value":value,"from":from,"undoable":true,"origin":"egui"}));
            }
        }
    }
    fn draw_group_items(&mut self, ui: &mut egui::Ui, items: &[&Component]) {
        let mut idx = 0;
        while idx < items.len() {
            if items[idx].kind == "parameter" && items[idx].widget == "knob" {
                let start = idx;
                while idx < items.len()
                    && items[idx].kind == "parameter"
                    && items[idx].widget == "knob"
                {
                    idx += 1;
                }
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                    for c in &items[start..idx] {
                        self.draw_component(ui, c);
                    }
                });
            } else {
                self.draw_component(ui, items[idx]);
                idx += 1;
            }
        }
    }

    pub fn draw(&mut self, ui: &mut egui::Ui) {
        const GROUP_PALETTES: [&str; 7] =
            ["cyan", "amber", "violet", "green", "pink", "blue", "red"];
        let is_monitor = |kind: &str| matches!(kind, "curve" | "scope" | "spectrum" | "loudness");
        let is_deck = |kind: &str| matches!(kind, "keyboard" | "chord-pads");

        self.settle(ui);
        let components = self.state.components.clone();
        ui.spacing_mut().item_spacing = Vec2::new(self.theme.gutter, self.theme.gutter);

        if components
            .iter()
            .any(|component| component.kind == "filter-response")
        {
            egui::Frame::new()
                .fill(self.theme.panel)
                .stroke(Stroke::new(1., self.theme.border))
                .corner_radius(self.theme.card_radius)
                .inner_margin(10.)
                .show(ui, |ui| {
                    ui.columns(2, |columns| {
                        for component in &components {
                            let index = usize::from(component.kind != "filter-response");
                            self.draw_component(&mut columns[index], component);
                        }
                    });
                });
            return;
        }

        let has_groups = components.iter().any(|c| !c.group.is_empty());
        let has_monitors = components.iter().any(|c| is_monitor(&c.kind));
        let has_deck = components.iter().any(|c| is_deck(&c.kind));

        if !has_groups && !has_monitors && !has_deck {
            egui::Frame::new()
                .fill(self.theme.panel)
                .stroke(Stroke::new(1., self.theme.border))
                .corner_radius(self.theme.card_radius)
                .inner_margin(10.)
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(self.theme.gutter, self.theme.gutter);
                    let refs: Vec<&Component> = components.iter().collect();
                    self.draw_group_items(ui, &refs);
                });
            return;
        }

        egui::Frame::new()
            .fill(Color32::TRANSPARENT)
            .inner_margin(8.0)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing = Vec2::new(self.theme.gutter, self.theme.gutter);

                // 1. Top visual monitor row (scope, spectrum, loudness, curve)
                let monitors: Vec<&Component> =
                    components.iter().filter(|c| is_monitor(&c.kind)).collect();
                if !monitors.is_empty() {
                    if monitors.len() == 1 {
                        self.current_group_palette_name = Some("cyan");
                        self.draw_component(ui, monitors[0]);
                    } else {
                        for row in monitors.chunks(2) {
                            ui.columns(row.len(), |columns| {
                                for (i, mon) in row.iter().enumerate() {
                                    self.current_group_palette_name =
                                        Some(GROUP_PALETTES[i % GROUP_PALETTES.len()]);
                                    self.draw_component(&mut columns[i], mon);
                                }
                            });
                        }
                    }
                    self.current_group_palette_name = None;
                }

                // 2. Regular control groups in crisp 2-column House cards
                let mut groups = Vec::<String>::new();
                for c in &components {
                    if !is_monitor(&c.kind) && !is_deck(&c.kind) && !groups.contains(&c.group) {
                        groups.push(c.group.clone());
                    }
                }
                for (row_idx, row) in groups.chunks(2).enumerate() {
                    if row.len() == 1 && groups.len() == 1 {
                        let group = &row[0];
                        let g_idx = row_idx * 2;
                        let pal_name = GROUP_PALETTES[g_idx % GROUP_PALETTES.len()];
                        let fallback = self.theme.group_palette(g_idx).colour;
                        let items: Vec<&Component> = components
                            .iter()
                            .filter(|c| {
                                &c.group == group && !is_monitor(&c.kind) && !is_deck(&c.kind)
                            })
                            .collect();
                        egui::Frame::new()
                            .fill(self.theme.panel)
                            .stroke(Stroke::new(1.0, self.theme.border))
                            .corner_radius(self.theme.card_radius)
                            .inner_margin(8.0)
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing = Vec2::new(6.0, 5.0);
                                if !group.is_empty() {
                                    ui.label(
                                        egui::RichText::new(group.to_ascii_uppercase())
                                            .size(10.5)
                                            .strong()
                                            .color(heading_color(
                                                &components,
                                                group,
                                                &self.theme,
                                                fallback,
                                            )),
                                    );
                                }
                                self.current_group_palette_name = Some(pal_name);
                                self.draw_group_items(ui, &items);
                                self.current_group_palette_name = None;
                            });
                    } else {
                        ui.columns(2, |columns| {
                            for (col_idx, group) in row.iter().enumerate() {
                                let g_idx = row_idx * 2 + col_idx;
                                let pal_name = GROUP_PALETTES[g_idx % GROUP_PALETTES.len()];
                                let fallback = self.theme.group_palette(g_idx).colour;
                                let items: Vec<&Component> = components
                                    .iter()
                                    .filter(|c| {
                                        &c.group == group
                                            && !is_monitor(&c.kind)
                                            && !is_deck(&c.kind)
                                    })
                                    .collect();
                                egui::Frame::new()
                                    .fill(self.theme.panel)
                                    .stroke(Stroke::new(1.0, self.theme.border))
                                    .corner_radius(self.theme.card_radius)
                                    .inner_margin(8.0)
                                    .show(&mut columns[col_idx], |ui| {
                                        ui.spacing_mut().item_spacing = Vec2::new(6.0, 5.0);
                                        if !group.is_empty() {
                                            ui.label(
                                                egui::RichText::new(group.to_ascii_uppercase())
                                                    .size(10.5)
                                                    .strong()
                                                    .color(heading_color(
                                                        &components,
                                                        group,
                                                        &self.theme,
                                                        fallback,
                                                    )),
                                            );
                                        }
                                        self.current_group_palette_name = Some(pal_name);
                                        self.draw_group_items(ui, &items);
                                        self.current_group_palette_name = None;
                                    });
                            }
                        });
                    }
                }

                // 3. Bottom full-width performance deck (chord-pads, keyboard)
                for c in components.iter().filter(|c| is_deck(&c.kind)) {
                    egui::Frame::new()
                        .fill(self.theme.panel)
                        .stroke(Stroke::new(1.0, self.theme.border))
                        .corner_radius(self.theme.card_radius)
                        .inner_margin(8.0)
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing = Vec2::new(6.0, 5.0);
                            if !c.group.is_empty() && c.kind == "keyboard" {
                                ui.label(
                                    egui::RichText::new(c.group.to_ascii_uppercase())
                                        .size(10.5)
                                        .strong()
                                        .color(heading_color(
                                            &components,
                                            &c.group,
                                            &self.theme,
                                            self.theme.accent,
                                        )),
                                );
                            }
                            self.draw_component(ui, c);
                        });
                }
            });
    }

    fn note(&mut self, owner: &str, note: u8, on: bool) {
        let key = (owner.to_owned(), note);
        if on {
            if self.keyboard_held.insert(key, ()).is_some() {
                return;
            }
        } else if self.keyboard_held.remove(&key).is_none() {
            return;
        }
        self.commands.push(serde_json::json!({"operation":"event.send","origin":"egui",
            "event":{"type":if on {"note-on"}else{"note-off"},"note":note,"velocity":100,"owner":owner}}));
    }
    fn keyboard(&mut self, ui: &mut egui::Ui, component: &Component) {
        const KEYS: [(egui::Key, &str); 17] = [
            (egui::Key::A, "A"),
            (egui::Key::W, "W"),
            (egui::Key::S, "S"),
            (egui::Key::E, "E"),
            (egui::Key::D, "D"),
            (egui::Key::F, "F"),
            (egui::Key::T, "T"),
            (egui::Key::G, "G"),
            (egui::Key::Y, "Y"),
            (egui::Key::H, "H"),
            (egui::Key::U, "U"),
            (egui::Key::J, "J"),
            (egui::Key::K, "K"),
            (egui::Key::O, "O"),
            (egui::Key::L, "L"),
            (egui::Key::P, "P"),
            (egui::Key::Semicolon, ";"),
        ];
        let first = component.first_note.unwrap_or(48);
        let count = component.note_count.unwrap_or(25).min(49);
        let release = ui.horizontal(|ui| {
            let mut keys = !self.computer_keys_off;
            if ui.checkbox(&mut keys, "Computer keys")
                .on_hover_text("Play the focused keyboard with A W S E D F T G Y H U J; turn off to keep those keys for other uses")
                .changed() { self.computer_keys_off = !keys; }
            ui.button("Release all notes").clicked()
        }).inner;
        let (rect, response) = ui.allocate_exact_size(
            Vec2::new(ui.available_width(), 110.),
            Sense::click_and_drag(),
        );
        let response = if response.has_focus() {
            response
        } else {
            response.on_hover_text("Click the keyboard, then play with A W S E D F T G Y H U J")
        };
        // A component can be drawn more than once (presenter and inspector).
        // Each drawing owns its own notes, so one copy never releases another's.
        let owner = format!("egui:{}:{:x}", component.id, response.id.value());
        let pointer_owner = format!("{owner}:pointer");
        let keys_owner = format!("{owner}:keys");
        if release {
            self.keyboard_held.clear();
            self.commands.push(serde_json::json!({"operation":"event.send","origin":"egui","event":{"type":"panic"}}));
        }
        let sharp = |note: u8| matches!(note % 12, 1 | 3 | 6 | 8 | 10);
        let notes: Vec<u8> = (0..count)
            .map(|index| first.saturating_add(index))
            .collect();
        let whites = notes.iter().filter(|note| !sharp(**note)).count().max(1) as f32;
        let white_width = rect.width() / whites;
        let mut keys = Vec::with_capacity(notes.len());
        let mut white_index = 0.;
        for &note in &notes {
            if sharp(note) {
                let center = rect.left() + white_width * white_index;
                keys.push((
                    note,
                    egui::Rect::from_min_size(
                        Pos2::new(center - white_width * 0.3, rect.top()),
                        Vec2::new(white_width * 0.6, rect.height() * 0.62),
                    ),
                ));
            } else {
                keys.push((
                    note,
                    egui::Rect::from_min_size(
                        Pos2::new(rect.left() + white_width * white_index, rect.top()),
                        Vec2::new(white_width - 1., rect.height()),
                    ),
                ));
                white_index += 1.;
            }
        }
        let note_at = |position: Pos2| {
            keys.iter()
                .filter(|(note, _)| sharp(*note))
                .chain(keys.iter().filter(|(note, _)| !sharp(*note)))
                .find(|(_, key)| key.contains(position))
                .map(|(note, _)| *note)
        };
        let primary_down = ui.input(|i| i.pointer.primary_down());
        if response.clicked() {
            response.request_focus();
            // A press and release inside one frame never reaches the held branch below.
            if !primary_down && let Some(note) = response.interact_pointer_pos().and_then(note_at) {
                self.note(&pointer_owner, note, true);
                self.note(&pointer_owner, note, false);
            }
        }
        if primary_down
            && (response.is_pointer_button_down_on() || response.dragged())
            && let Some(position) = response.interact_pointer_pos()
        {
            response.request_focus();
            if let Some(note) = note_at(position) {
                let released: Vec<_> = self
                    .keyboard_held
                    .keys()
                    .filter(|(o, n)| o == &pointer_owner && *n != note)
                    .cloned()
                    .collect();
                for (o, n) in released {
                    self.note(&o, n, false);
                }
                self.note(&pointer_owner, note, true);
            }
        }
        if !primary_down {
            let released: Vec<_> = self
                .keyboard_held
                .keys()
                .filter(|(o, _)| o == &pointer_owner)
                .cloned()
                .collect();
            for (o, n) in released {
                self.note(&o, n, false);
            }
        }
        let focused = response.has_focus() && !self.computer_keys_off;
        for (index, (key, _)) in KEYS.into_iter().enumerate().take(count as usize) {
            let note = first.saturating_add(index as u8);
            if focused
                && ui.input(|i| i.key_pressed(key) && !i.modifiers.command && !i.modifiers.alt)
            {
                self.note(&keys_owner, note, true);
            }
            if ui.input(|i| i.key_released(key)) || !focused {
                self.note(&keys_owner, note, false);
            }
        }
        if !ui.input(|i| i.focused) {
            let released: Vec<_> = self
                .keyboard_held
                .keys()
                .filter(|(o, _)| o.starts_with(&owner))
                .cloned()
                .collect();
            for (o, n) in released {
                self.note(&o, n, false);
            }
        }
        // Every drawing of this keyboard shows notes held in any of them.
        let shared = format!("egui:{}:", component.id);
        let held = |note: u8| {
            component.active_notes.contains(&note)
                || self
                    .keyboard_held
                    .keys()
                    .any(|(o, n)| *n == note && o.starts_with(&shared))
        };
        let painter = ui.painter_at(rect.expand(2.));
        let active = self.theme.accent;
        let has_scale = !component.scale.is_empty() && component.scale != "chromatic";
        let root_pc = widgets_rich::parse_root_pc(&component.root);
        let in_scale =
            |note: u8| !has_scale || widgets_rich::note_in_scale(note, root_pc, &component.scale);
        let label = |index: usize| (focused && index < KEYS.len()).then(|| KEYS[index].1);
        for (index, (note, key)) in keys
            .iter()
            .enumerate()
            .filter(|(_, (note, _))| !sharp(*note))
        {
            let fill = if held(*note) {
                active
            } else if has_scale && !in_scale(*note) {
                Color32::from_rgb(164, 170, 182)
            } else {
                Color32::from_rgb(226, 231, 240)
            };
            painter.rect_filled(*key, 2., fill);
            if has_scale && (*note % 12) == root_pc && !held(*note) {
                painter.circle_filled(Pos2::new(key.center().x, key.bottom() - 15.0), 2.6, active);
            }
            if let Some(letter) = label(index) {
                painter.text(
                    key.center_bottom() - Vec2::new(0., 22.),
                    egui::Align2::CENTER_BOTTOM,
                    letter,
                    egui::FontId::proportional(10.),
                    Color32::from_rgb(110, 118, 135),
                );
            }
            if note % 12 == 0 {
                painter.text(
                    key.center_bottom() - Vec2::new(0., 6.),
                    egui::Align2::CENTER_BOTTOM,
                    format!("C{}", i16::from(*note) / 12 - 1),
                    egui::FontId::proportional(9.),
                    Color32::from_rgb(23, 32, 52),
                );
            }
        }
        for (index, (note, key)) in keys
            .iter()
            .enumerate()
            .filter(|(_, (note, _))| sharp(*note))
        {
            let fill = if held(*note) {
                active
            } else if has_scale && !in_scale(*note) {
                Color32::from_rgb(36, 40, 48)
            } else {
                Color32::from_rgb(18, 20, 26)
            };
            painter.rect_filled(*key, 2., fill);
            painter.rect_stroke(
                *key,
                2.,
                Stroke::new(
                    1.,
                    if has_scale && in_scale(*note) {
                        Color32::from_rgba_unmultiplied(active.r(), active.g(), active.b(), 140)
                    } else {
                        Color32::from_rgb(70, 76, 90)
                    },
                ),
                egui::StrokeKind::Inside,
            );
            if has_scale && (*note % 12) == root_pc && !held(*note) {
                painter.circle_filled(Pos2::new(key.center().x, key.bottom() - 12.0), 2.3, active);
            }
            if let Some(letter) = label(index) {
                painter.text(
                    key.center_bottom() - Vec2::new(0., 6.),
                    egui::Align2::CENTER_BOTTOM,
                    letter,
                    egui::FontId::proportional(10.),
                    Color32::from_rgb(190, 196, 210),
                );
            }
        }
        if focused {
            painter.rect_stroke(
                rect.expand(1.),
                3.,
                Stroke::new(1.5, active),
                egui::StrokeKind::Outside,
            );
        }
    }
    /// Draw one presentation component. Hosts that compose their own layout
    /// around the shared controls, such as Studio, call this per component.
    pub fn draw_component(&mut self, ui: &mut egui::Ui, component: &Component) {
        self.settle(ui);
        let group_pair = self
            .current_group_palette_name
            .and_then(|name| self.theme.palette_pair(name));
        let owned_effective: Option<Component> =
            if component.palette.is_empty() && component.style.accent.is_empty() {
                self.current_group_palette_name.map(|name| {
                    let mut c = component.clone();
                    c.palette = name.to_owned();
                    c
                })
            } else {
                None
            };
        let component = owned_effective.as_ref().unwrap_or(component);
        ui.push_id(&component.id, |ui| ui.scope(|ui| match component.kind.as_str() {
            "curve" => {
                let (rect,_)=ui.allocate_exact_size(Vec2::new(ui.available_width(),component.height.unwrap_or(112.).clamp(64.,320.)),Sense::hover());
                let painter=ui.painter_at(rect);painter.rect_filled(rect,self.theme.control_radius,color(&component.style.background, self.theme.well));
                for i in 1..4{let y=rect.top()+rect.height()*i as f32/4.;painter.line_segment([Pos2::new(rect.left(),y),Pos2::new(rect.right(),y)],Stroke::new(1.,self.theme.grid));}
                let pair = widgets::resolve_palette(component, &self.theme, group_pair);
                let accent=color(&component.color, pair.colour);
                let points=component.points.iter().take(1024).map(|p|Pos2::new(rect.left()+p[0]*rect.width(),rect.top()+p[1]*rect.height())).collect();
                painter.add(egui::Shape::line(points,Stroke::new(1.5,accent)));
                painter.text(rect.left_top()+Vec2::new(6.,4.),egui::Align2::LEFT_TOP,&component.label,egui::FontId::proportional(10.5),color(&component.style.text, accent));
                painter.rect_stroke(rect, self.theme.control_radius, Stroke::new(1.0, self.theme.border), egui::StrokeKind::Inside);
            }
            "scope" => {
                let rect = widgets_rich::draw_scope_themed(ui, component, &self.state.analysis, &self.theme, group_pair);
                self.control_geometry.push(serde_json::json!({
                    "kind": "scope",
                    "id": component.id,
                    "rect": [rect.min.x, rect.min.y, rect.width(), rect.height()]
                }));
            }
            "spectrum" => {
                let rect = widgets_rich::draw_spectrum_themed(ui, component, &self.state.analysis, &self.theme, group_pair);
                self.control_geometry.push(serde_json::json!({
                    "kind": "spectrum",
                    "id": component.id,
                    "rect": [rect.min.x, rect.min.y, rect.width(), rect.height()]
                }));
            }
            "loudness" => {
                let rect = widgets_rich::draw_loudness_themed(ui, component, &self.state.analysis, &self.theme, group_pair);
                self.control_geometry.push(serde_json::json!({
                    "kind": "loudness",
                    "id": component.id,
                    "rect": [rect.min.x, rect.min.y, rect.width(), rect.height()]
                }));
            }
            "adsr" => {
                let a_p = self.parameter(&component.attack_path);
                let d_p = self.parameter(&component.decay_path);
                let s_p = self.parameter(&component.sustain_path);
                let r_p = self.parameter(&component.release_path);
                let mut a = a_p.as_ref().map(|p| (p, p.value));
                let mut d = d_p.as_ref().map(|p| (p, p.value));
                let mut s = s_p.as_ref().map(|p| (p, p.value));
                let mut r = r_p.as_ref().map(|p| (p, p.value));
                let (rect, changed) = widgets_rich::draw_adsr_themed(
                    ui,
                    component,
                    &mut a,
                    &mut d,
                    &mut s,
                    &mut r,
                    &self.theme,
                    group_pair,
                );
                if changed {
                    if let Some((p, v)) = a && v != p.value {
                        self.change(&component.attack_path, v);
                    }
                    if let Some((p, v)) = d && v != p.value {
                        self.change(&component.decay_path, v);
                    }
                    if let Some((p, v)) = s && v != p.value {
                        self.change(&component.sustain_path, v);
                    }
                    if let Some((p, v)) = r && v != p.value {
                        self.change(&component.release_path, v);
                    }
                }
                self.control_geometry.push(serde_json::json!({
                    "kind": "adsr",
                    "id": component.id,
                    "rect": [rect.min.x, rect.min.y, rect.width(), rect.height()]
                }));
            }
            "chord-pads" => {
                let mut state = self
                    .chord_pad_states
                    .remove(&component.id)
                    .unwrap_or_else(|| widgets_rich::ChordPadState::from_component(component));
                let (rect, note_events) =
                    widgets_rich::draw_chord_pads_themed(ui, component, &mut state, &self.theme);
                self.chord_pad_states.insert(component.id.clone(), state);
                let owner = format!("egui:pads:{}", component.id);
                for (note, on) in note_events {
                    self.note(&owner, note, on);
                }
                self.control_geometry.push(serde_json::json!({
                    "kind": "chord-pads",
                    "id": component.id,
                    "rect": [rect.min.x, rect.min.y, rect.width(), rect.height()]
                }));
            }
            "label" => {
                egui::Frame::new().fill(color(&component.style.background, Color32::TRANSPARENT)).show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| ui.label(egui::RichText::new(&component.label)
                        .color(color(&component.style.text, color(&component.style.accent, ui.visuals().text_color())))
                        .size(component.font_size.unwrap_or(14.).clamp(10.,32.))));
                });
            }
            "filter-response" => self.response(ui, &component.base),
            "keyboard" => self.keyboard(ui, component),
            "xypad" => {
                let x_param = self.parameter(&component.x_path);
                let y_param = self.parameter(&component.y_path);
                let mut x_norm = x_param
                    .as_ref()
                    .map(|p| ((p.value - p.min) / (p.max - p.min).max(1e-6)).clamp(0.0, 1.0))
                    .unwrap_or(0.5);
                let mut y_norm = y_param
                    .as_ref()
                    .map(|p| ((p.value - p.min) / (p.max - p.min).max(1e-6)).clamp(0.0, 1.0))
                    .unwrap_or(0.5);
                let (rect, changed) =
                    widgets::draw_xypad_themed(ui, component, &mut x_norm, &mut y_norm, &self.theme);
                if changed {
                    if let Some(xp) = x_param {
                        self.change(&component.x_path, xp.min + x_norm * (xp.max - xp.min));
                    }
                    if let Some(yp) = y_param {
                        self.change(&component.y_path, yp.min + y_norm * (yp.max - yp.min));
                    }
                }
                self.control_geometry.push(serde_json::json!({
                    "kind": "xypad",
                    "rect": [rect.min.x, rect.min.y, rect.width(), rect.height()],
                    "x": x_norm,
                    "y": y_norm
                }));
            }
            "meter" => {
                let level = if !component.path.is_empty() {
                    self.parameter(&component.path).map(|p| p.value).unwrap_or(0.0)
                } else {
                    component.value.unwrap_or(0.0)
                };
                widgets::draw_meter_themed(ui, component, level, &self.theme);
            }
            "button" => {
                let (rect, clicked) = widgets::draw_button_themed(ui, component, &self.theme);
                if clicked && !component.path.is_empty() {
                    self.change(&component.path, component.value.unwrap_or(1.0));
                }
                self.control_geometry.push(serde_json::json!({
                    "kind": "button",
                    "path": component.path,
                    "rect": [rect.min.x, rect.min.y, rect.width(), rect.height()]
                }));
            }
            "parameter" | "control" => {
                let Some(parameter) = self.parameter(&component.path) else {
                    return;
                };
                let mut value = parameter.value;
                if component.widget == "toggle"
                    || (component.widget.is_empty()
                        && component.choices.is_empty()
                        && parameter.discrete
                        && parameter.min == 0.0
                        && parameter.max == 1.0)
                {
                    let rect = widgets::draw_toggle_themed(ui, component, &mut value, &self.theme);
                    self.control_geometry.push(serde_json::json!({
                        "path": component.path,
                        "kind": "toggle",
                        "rect": [rect.min.x, rect.min.y, rect.width(), rect.height()],
                        "value": value
                    }));
                } else if !component.choices.is_empty() && component.widget == "segmented" {
                    let rect = widgets::draw_segmented_themed(ui, component, &mut value, &self.theme);
                    self.control_geometry.push(serde_json::json!({
                        "path": component.path,
                        "kind": "segmented",
                        "rect": [rect.min.x, rect.min.y, rect.width(), rect.height()],
                        "value": value
                    }));
                } else if !component.choices.is_empty() {
                    let visuals = ui.visuals_mut();
                    let pair = widgets::resolve_palette(component, &self.theme, group_pair);
                    visuals.override_text_color = Some(color(&component.style.text, self.theme.text));
                    visuals.widgets.inactive.bg_fill = color(&component.style.background, self.theme.control);
                    visuals.widgets.inactive.weak_bg_fill = color(&component.style.background, self.theme.control);
                    visuals.widgets.inactive.bg_stroke.color = pair.colour;
                    visuals.selection.bg_fill = pair.colour;
                    let choice_value = |index: usize| component.choice_values.get(index).copied().unwrap_or(index as f64);
                    let choices = |ui: &mut egui::Ui, value: &mut f64| {
                            for (index, choice) in component.choices.iter().enumerate() {
                                if ui
                                    .add_enabled(
                                        !component.disabled_choices.contains(&index),
                                        egui::Button::selectable(*value == choice_value(index), choice),
                                    )
                                    .clicked()
                                {
                                    *value = choice_value(index);
                                }
                            }
                    };
                    // A choice names its control, like a slider: two "Off"
                    // menus must not be indistinguishable.
                    let muted = color(&component.style.text, self.theme.text_muted);
                    if component.inline_choices {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 2.;
                            if !component.label.is_empty() { ui.label(egui::RichText::new(&component.label).color(muted)); ui.add_space(6.); }
                            choices(ui, &mut value);
                        });
                    } else {
                        let chosen = component
                            .choices
                            .get((0..component.choices.len()).find(|&index| choice_value(index) == value).unwrap_or(usize::MAX))
                            .cloned()
                            .unwrap_or_default();
                        let mut selected = egui::text::LayoutJob::default();
                        let font = egui::TextStyle::Button.resolve(ui.style());
                        if !component.label.is_empty() {
                            selected.append(&component.label, 0., egui::TextFormat::simple(font.clone(), muted));
                        }
                        selected.append(&chosen, if component.label.is_empty() { 0. } else { 12. },
                            egui::TextFormat::simple(font, ui.visuals().text_color()));
                        let combo = egui::ComboBox::from_id_salt(&component.id)
                            .width(ui.available_width())
                            .selected_text(selected)
                            .show_ui(ui, |ui| choices(ui, &mut value));
                        let rect = combo.response.rect;
                        self.control_geometry.push(serde_json::json!({"path":component.path,
                            "kind":"choice","rect":[rect.min.x,rect.min.y,rect.width(),rect.height()],
                            "value":value,"choices":component.choices,"choiceValues":component.choice_values}));
                    }
                } else if component.widget == "numberbox" {
                    let rect = widgets::draw_numberbox_themed(
                        ui,
                        component,
                        &parameter,
                        &mut value,
                        &self.theme,
                    );
                    self.control_geometry.push(serde_json::json!({
                        "path": component.path,
                        "kind": "numberbox",
                        "rect": [rect.min.x, rect.min.y, rect.width(), rect.height()],
                        "value": value
                    }));
                } else if component.widget == "knob" {
                    let rect = widgets::draw_knob_themed(
                        ui,
                        component,
                        &parameter,
                        &mut value,
                        &self.theme,
                    );
                    self.control_geometry.push(serde_json::json!({
                        "path": component.path,
                        "kind": "knob",
                        "rect": [rect.min.x, rect.min.y, rect.width(), rect.height()],
                        "value": value
                    }));
                } else {
                    // Port of the kit's compact slider: linear horizontal
                    // mapping, theme-reactive fill/groove, and separate label/value.
                    let (rect, response) = ui.allocate_exact_size(
                        Vec2::new(ui.available_width(), self.theme.control_height),
                        Sense::click_and_drag(),
                    );
                    if (response.is_pointer_button_down_on() || response.dragged() || response.drag_stopped() || response.clicked())
                        && let Some(pos) = response.interact_pointer_pos()
                    {
                        response.request_focus();
                        let t = ((pos.x - rect.left()) / rect.width()).clamp(0.0, 1.0) as f64;
                        value = parameter.min + t * (parameter.max - parameter.min);
                        if parameter.discrete { value = value.round(); }
                    }
                    if response.double_clicked() {
                        value = parameter.default;
                    }
                    if response.has_focus() {
                        let delta = ui.input(|i| {
                            f64::from(
                                (i.key_pressed(egui::Key::ArrowRight)
                                    || i.key_pressed(egui::Key::ArrowUp))
                                    as u8,
                            ) - f64::from(
                                (i.key_pressed(egui::Key::ArrowLeft)
                                    || i.key_pressed(egui::Key::ArrowDown))
                                    as u8,
                            )
                        });
                        value += delta * if parameter.discrete || parameter.max > 100.0 { 1.0 } else { 0.01 };
                        if ui.input(|i| i.key_pressed(egui::Key::Home)) {
                            value = parameter.min;
                        }
                        if ui.input(|i| i.key_pressed(egui::Key::End)) {
                            value = parameter.max;
                        }
                    }
                    value = value.clamp(parameter.min, parameter.max);
                    let painter = ui.painter();
                    let r = self.theme.control_radius;
                    let pair = widgets::resolve_palette(component, &self.theme, group_pair);
                    let default_track = if self.theme.track_style == theme::TrackStyle::Tinted {
                        pair.bg
                    } else {
                        self.theme.well
                    };
                    let track_bg = color(&component.style.background, default_track);
                    let fill_col = pair.colour;
                    let text_color = color(&component.style.text, self.theme.text);
                    painter.rect_filled(rect, r, track_bg);
                    let t =
                        ((value - parameter.min) / (parameter.max - parameter.min)).clamp(0.0, 1.0);
                    if self.theme.track_style == theme::TrackStyle::Grooved {
                        // Eurorack recessed bottom groove + illuminated LED strip + metallic cap
                        let groove_y = rect.bottom() - 6.0;
                        let track_w = (rect.width() - 12.0).max(1.0);
                        painter.rect_filled(
                            egui::Rect::from_min_size(
                                Pos2::new(rect.left() + 6.0, groove_y),
                                Vec2::new(track_w, 3.0),
                            ),
                            1.0,
                            self.theme.canvas,
                        );
                        painter.rect_filled(
                            egui::Rect::from_min_size(
                                Pos2::new(rect.left() + 6.0, groove_y),
                                Vec2::new(track_w * t as f32, 3.0),
                            ),
                            1.0,
                            fill_col,
                        );
                        let cap_w = 10.0;
                        let cap_x = rect.left() + 6.0 + ((track_w - cap_w).max(0.0) * t as f32);
                        let cap_rect = egui::Rect::from_min_size(
                            Pos2::new(cap_x, groove_y - 2.0),
                            Vec2::new(cap_w, 7.0),
                        );
                        painter.rect_filled(cap_rect, 1.5, Color32::from_rgb(138, 147, 160));
                        painter.rect_filled(
                            egui::Rect::from_min_size(
                                Pos2::new(cap_rect.center().x - 0.75, cap_rect.top() + 1.0),
                                Vec2::new(1.5, cap_rect.height() - 2.0),
                            ),
                            0.0,
                            fill_col,
                        );
                    } else {
                        let fill = egui::Rect::from_min_size(
                            rect.min,
                            Vec2::new(rect.width() * t as f32, rect.height()),
                        );
                        painter.rect_filled(fill, r, fill_col);
                    }
                    painter.rect_stroke(
                        rect,
                        r,
                        Stroke::new(
                            1.0,
                            if response.hovered() || response.dragged() {
                                self.theme.border_strong
                            } else {
                                self.theme.border
                            },
                        ),
                        egui::StrokeKind::Inside,
                    );
                    let formatted = if parameter.max > 100.0 {
                        format!("{value:.0}")
                    } else {
                        format!("{value:.2}")
                    };
                    let font = egui::FontId::proportional(11.5);
                    let value_width = painter.layout_no_wrap(formatted.clone(), font.clone(), text_color).size().x;
                    let mut label = egui::text::LayoutJob::simple_singleline(component.label.clone(), font.clone(), text_color);
                    label.wrap.max_width = (rect.width() - value_width - 20.).max(0.);
                    label.wrap.max_rows = 1;
                    label.wrap.break_anywhere = true;
                    let label = painter.layout_job(label);
                    let text_y = if self.theme.track_style == theme::TrackStyle::Grooved {
                        rect.top() + (rect.height() - 7.0) * 0.5
                    } else {
                        rect.center().y
                    };
                    painter.galley(Pos2::new(rect.left() + 6., text_y - label.size().y / 2.), label, text_color);
                    painter.text(
                        Pos2::new(rect.right() - 6.0, text_y),
                        egui::Align2::RIGHT_CENTER,
                        formatted,
                        font,
                        text_color,
                    );
                    self.control_geometry.push(serde_json::json!({"path":component.path,
                        "rect":[rect.min.x,rect.min.y,rect.width(),rect.height()],"value":value}));
                }
                if value != parameter.value {
                    self.change(&component.path, value);
                }
            }
            _ => {}
        }));
    }
}

impl ProjectView {
    /// One whole frame of the standard Manifold face: theme, background and
    /// scrolling body. Every host (eframe window, Wasm canvas, native plug-in
    /// view) calls this, so they all look the same.
    pub fn frame(&mut self, ui: &mut egui::Ui) {
        self.control_geometry.clear();
        self.repaint = Some(ui.ctx().clone());
        ui.ctx().set_theme(if self.theme.light {
            egui::Theme::Light
        } else {
            egui::Theme::Dark
        });
        self.theme.apply_visuals(ui.ctx());
        ui.painter()
            .rect_filled(ui.max_rect(), 0.0, self.theme.canvas);
        egui::ScrollArea::vertical().show(ui, |ui| self.draw(ui));
    }
}

#[cfg(feature = "app")]
impl eframe::App for ProjectView {
    #[cfg(target_arch = "wasm32")]
    fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.frame(ui);
    }
}

#[cfg(all(target_arch = "wasm32", feature = "app"))]
mod web {
    use super::*;
    use wasm_bindgen::prelude::*;
    #[wasm_bindgen]
    pub struct ManifoldView {
        runner: eframe::WebRunner,
    }
    #[wasm_bindgen]
    impl ManifoldView {
        #[wasm_bindgen(constructor)]
        pub fn new() -> Self {
            Self {
                runner: eframe::WebRunner::new(),
            }
        }
        pub async fn start(&self, canvas: web_sys::HtmlCanvasElement) -> Result<(), JsValue> {
            self.runner
                .start(
                    canvas,
                    eframe::WebOptions::default(),
                    Box::new(|cc| {
                        cc.egui_ctx.set_theme(egui::Theme::Dark);
                        Ok(Box::<ProjectView>::default())
                    }),
                )
                .await
        }
        pub fn receive(&self, json: &str) -> Result<(), JsValue> {
            if let Some(mut app) = self.runner.app_mut::<ProjectView>() {
                app.receive(json)
                    .map_err(|e| JsValue::from_str(&e.to_string()))?;
            }
            Ok(())
        }
        pub fn drain(&self) -> String {
            self.runner
                .app_mut::<ProjectView>()
                .map(|mut app| {
                    let commands = std::mem::take(&mut app.commands);
                    serde_json::to_string(&commands).unwrap()
                })
                .unwrap_or_else(|| "[]".into())
        }
        pub fn destroy(&self) {
            self.runner.destroy();
        }
        pub fn panic_message(&self) -> String {
            self.runner
                .panic_summary()
                .map(|p| p.message())
                .unwrap_or_default()
        }
    }
}

#[cfg(test)]
mod interaction_tests {
    use super::*;

    fn keyboard_frame(
        context: &egui::Context,
        view: &mut ProjectView,
        component: &Component,
        events: Vec<egui::Event>,
    ) {
        let mut output = context.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, Vec2::new(700., 200.))),
                focused: true,
                events,
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| view.draw_component(ui, component));
            },
        );
        output.textures_delta.clear();
    }
    fn key(key: egui::Key, pressed: bool) -> egui::Event {
        egui::Event::Key {
            key,
            physical_key: Some(key),
            pressed,
            repeat: false,
            modifiers: Default::default(),
        }
    }
    fn notes(view: &mut ProjectView) -> Vec<(String, u64)> {
        std::mem::take(&mut view.commands)
            .into_iter()
            .map(|c| {
                (
                    c["event"]["type"].as_str().unwrap_or("").to_owned(),
                    c["event"]["note"].as_u64().unwrap_or(0),
                )
            })
            .collect()
    }

    fn two_copies_frame(
        context: &egui::Context,
        view: &mut ProjectView,
        component: &Component,
        events: Vec<egui::Event>,
    ) {
        let mut output = context.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, Vec2::new(700., 400.))),
                focused: true,
                events,
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    ui.push_id("presenter", |ui| view.draw_component(ui, component));
                    ui.push_id("inspector", |ui| view.draw_component(ui, component));
                });
            },
        );
        output.textures_delta.clear();
    }
    fn press(at: Pos2, pressed: bool) -> Vec<egui::Event> {
        vec![
            egui::Event::PointerMoved(at),
            egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            },
        ]
    }

    #[test]
    fn a_second_drawing_of_the_keyboard_does_not_release_keys_held_in_the_first() {
        let context = egui::Context::default();
        let mut view = ProjectView::default();
        let component = Component {
            id: "keys".into(),
            kind: "keyboard".into(),
            first_note: Some(48),
            note_count: Some(25),
            ..Default::default()
        };
        two_copies_frame(&context, &mut view, &component, vec![]);
        let at = Pos2::new(20., 100.);
        two_copies_frame(&context, &mut view, &component, press(at, true));
        two_copies_frame(&context, &mut view, &component, press(at, false));
        assert_eq!(
            notes(&mut view),
            vec![("note-on".to_owned(), 48), ("note-off".to_owned(), 48)],
            "one click plays one note"
        );
        two_copies_frame(
            &context,
            &mut view,
            &component,
            vec![key(egui::Key::A, true)],
        );
        for _ in 0..3 {
            two_copies_frame(&context, &mut view, &component, vec![]);
        }
        assert_eq!(
            notes(&mut view),
            vec![("note-on".to_owned(), 48)],
            "the unfocused copy leaves A held"
        );
        two_copies_frame(
            &context,
            &mut view,
            &component,
            vec![key(egui::Key::A, false)],
        );
        assert_eq!(notes(&mut view), vec![("note-off".to_owned(), 48)]);
    }

    #[test]
    fn black_keys_sit_between_white_keys_and_take_the_click() {
        let context = egui::Context::default();
        let mut view = ProjectView::default();
        let component = Component {
            id: "keys".into(),
            kind: "keyboard".into(),
            first_note: Some(48),
            note_count: Some(25),
            ..Default::default()
        };
        keyboard_frame(&context, &mut view, &component, vec![]);
        // 15 white keys over the panel width; C#3 straddles the C3/D3 boundary near the top.
        let white = (700. - 16.) / 15.;
        let boundary = 8. + white;
        for (at, expected) in [
            (Pos2::new(boundary, 50.), 49),
            (Pos2::new(boundary, 135.), 50),
            (Pos2::new(8. + white * 0.3, 135.), 48),
        ] {
            keyboard_frame(&context, &mut view, &component, press(at, true));
            keyboard_frame(&context, &mut view, &component, press(at, false));
            assert_eq!(
                notes(&mut view).first(),
                Some(&("note-on".to_owned(), expected)),
                "pointer at {at:?}"
            );
        }
    }

    #[test]
    fn computer_keys_play_the_keyboard_after_it_is_clicked() {
        let context = egui::Context::default();
        let mut view = ProjectView::default();
        let component = Component {
            id: "keys".into(),
            kind: "keyboard".into(),
            first_note: Some(48),
            note_count: Some(25),
            ..Default::default()
        };
        keyboard_frame(&context, &mut view, &component, vec![]);
        let at = Pos2::new(690., 100.);
        keyboard_frame(
            &context,
            &mut view,
            &component,
            vec![
                egui::Event::PointerMoved(at),
                egui::Event::PointerButton {
                    pos: at,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: Default::default(),
                },
            ],
        );
        keyboard_frame(
            &context,
            &mut view,
            &component,
            vec![egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: Default::default(),
            }],
        );
        notes(&mut view);
        keyboard_frame(
            &context,
            &mut view,
            &component,
            vec![key(egui::Key::A, true)],
        );
        keyboard_frame(&context, &mut view, &component, vec![]);
        assert_eq!(
            notes(&mut view),
            vec![("note-on".to_owned(), 48)],
            "A holds C3"
        );
        keyboard_frame(
            &context,
            &mut view,
            &component,
            vec![key(egui::Key::A, false)],
        );
        assert_eq!(
            notes(&mut view),
            vec![("note-off".to_owned(), 48)],
            "releasing A releases C3"
        );
    }

    #[test]
    fn continuous_control_paints_current_pointer_without_rounding_or_waiting() {
        let context = egui::Context::default();
        let mut view = ProjectView::default();
        let component = Component {
            id: "gain".into(),
            kind: "parameter".into(),
            path: "/gain".into(),
            ..Default::default()
        };
        view.state.parameters.push(Parameter {
            path: "/gain".into(),
            max: 1.,
            ..Default::default()
        });
        let mut frame = |events| {
            view.control_geometry.clear();
            let mut output = context.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, Vec2::new(400., 100.))),
                    events,
                    ..Default::default()
                },
                |ui| {
                    egui::CentralPanel::default()
                        .show(ui, |ui| view.draw_component(ui, &component));
                },
            );
            output.textures_delta.clear();
            view.control_geometry.last().unwrap().clone()
        };
        let initial = frame(vec![]);
        let rect = &initial["rect"];
        let x = rect[0].as_f64().unwrap() as f32;
        let y = rect[1].as_f64().unwrap() as f32 + 12.;
        let width = rect[2].as_f64().unwrap() as f32;
        let start = Pos2::new(x + width * 0.2, y);
        let pressed = frame(vec![
            egui::Event::PointerMoved(start),
            egui::Event::PointerButton {
                pos: start,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: Default::default(),
            },
        ]);
        assert!(
            (pressed["value"].as_f64().unwrap() - 0.2).abs() < 0.00001,
            "pointer-down paints immediately"
        );
        for fraction in [0.3154, 0.4963, 0.7048] {
            let current = frame(vec![egui::Event::PointerMoved(Pos2::new(
                x + width * fraction,
                y,
            ))]);
            assert!(
                (current["value"].as_f64().unwrap() - fraction as f64).abs() < 0.00001,
                "the fill and number must paint this pointer position in the same frame"
            );
        }
    }

    #[test]
    fn a_drag_is_one_undoable_commit_from_where_it_began() {
        let context = egui::Context::default();
        let mut view = ProjectView::default();
        let component = Component {
            id: "gain".into(),
            kind: "parameter".into(),
            path: "/gain".into(),
            ..Default::default()
        };
        view.state.parameters.push(Parameter {
            path: "/gain".into(),
            max: 1.,
            value: 0.5,
            ..Default::default()
        });
        let frame = |view: &mut ProjectView, events| {
            view.control_geometry.clear();
            let mut output = context.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, Vec2::new(400., 100.))),
                    events,
                    ..Default::default()
                },
                |ui| {
                    egui::CentralPanel::default()
                        .show(ui, |ui| view.draw_component(ui, &component));
                },
            );
            output.textures_delta.clear();
            view.control_geometry.last().unwrap()["rect"].clone()
        };
        let rect = frame(&mut view, vec![]);
        let (x, y, width) = (
            rect[0].as_f64().unwrap() as f32,
            rect[1].as_f64().unwrap() as f32 + 12.,
            rect[2].as_f64().unwrap() as f32,
        );
        let at = |fraction: f32| Pos2::new(x + width * fraction, y);
        frame(
            &mut view,
            vec![
                egui::Event::PointerMoved(at(0.2)),
                egui::Event::PointerButton {
                    pos: at(0.2),
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: Default::default(),
                },
            ],
        );
        for fraction in [0.4, 0.7] {
            frame(&mut view, vec![egui::Event::PointerMoved(at(fraction))]);
        }
        assert!(
            view.commands.iter().all(|c| c["undoable"].is_null()),
            "values moving during the drag are not history"
        );
        frame(
            &mut view,
            vec![egui::Event::PointerButton {
                pos: at(0.7),
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: Default::default(),
            }],
        );
        frame(&mut view, vec![]);
        let commits: Vec<_> = view
            .commands
            .iter()
            .filter(|c| c["undoable"] == true)
            .collect();
        assert_eq!(commits.len(), 1, "one entry per gesture");
        assert_eq!(commits[0]["from"], 0.5);
        assert!((commits[0]["value"].as_f64().unwrap() - 0.7).abs() < 0.00001);
    }
}
