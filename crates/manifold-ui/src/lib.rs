//! Presentation-only egui client of the public live-project model. The Studio
//! workspace that edits projects lives in the Studio application crate.
//! Input snapshots and output commands never access or own a DSP kernel.
pub use egui;
use egui::{Color32, Pos2, Sense, Stroke, Vec2};
use serde::Deserialize;
pub mod canvas;
pub mod gesture;
pub mod spec_generated;
pub mod theme;
pub mod widgets;
pub mod widgets_extended;
pub mod widgets_looper;
pub mod widgets_modern;
pub mod widgets_pro;
pub mod widgets_rich;

#[derive(Clone, Default, Deserialize)]
pub struct TimelineTrackSpec {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub palette: String,
    #[serde(default, rename = "mutePath")]
    pub mute_path: String,
    #[serde(default, rename = "armPath")]
    pub arm_path: String,
}

#[derive(Clone, Default, Deserialize)]
pub struct TabItem {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub children: Vec<Component>,
}

#[derive(Clone, Default, Deserialize)]
pub struct EqBandSpec {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub label: String,
    #[serde(default, rename = "bandType")]
    pub band_type: String,
    #[serde(default)]
    pub palette: String,
    #[serde(default, rename = "freqPath")]
    pub freq_path: String,
    #[serde(default, rename = "gainPath")]
    pub gain_path: String,
    #[serde(default, rename = "qPath")]
    pub q_path: String,
    #[serde(default, rename = "enabledPath")]
    pub enabled_path: String,
    #[serde(default)]
    pub freq: Option<f64>,
    #[serde(default)]
    pub gain: Option<f64>,
    #[serde(default)]
    pub q: Option<f64>,
}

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
    pub sublabel: String,
    #[serde(default)]
    pub badge: String,
    #[serde(default)]
    pub hint: String,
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
    pub notes: Vec<u8>,
    #[serde(default)]
    pub velocity: Option<u8>,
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
    #[serde(default)]
    pub width: Option<f32>,
    #[serde(default, rename = "maxHeight")]
    pub max_height: Option<f32>,
    #[serde(default)]
    pub axis: String,
    #[serde(default)]
    pub surface: String,
    #[serde(default)]
    pub disabled: bool,
    #[serde(default)]
    pub mode: String,
    #[serde(default)]
    pub wrap: Option<bool>,
    #[serde(default)]
    pub detents: Option<usize>,
    #[serde(default)]
    pub turns: Option<f32>,
    #[serde(default)]
    pub commands: Vec<serde_json::Value>,
    #[serde(default)]
    pub url: String,
    #[serde(default, rename = "fallbackLabel")]
    pub fallback_label: String,
    #[serde(default, rename = "drivePath")]
    pub drive_path: String,
    #[serde(default, rename = "symmetryPath")]
    pub symmetry_path: String,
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
    #[serde(default)]
    pub children: Vec<Component>,
    #[serde(default)]
    pub tabs: Vec<TabItem>,
    #[serde(default, rename = "defaultTab")]
    pub default_tab: String,
    #[serde(default)]
    pub span: serde_json::Value,
    #[serde(default)]
    pub columns: Option<usize>,
    #[serde(default)]
    pub gap: Option<f32>,
    #[serde(default)]
    pub align: String,
    #[serde(default)]
    pub weights: Vec<f32>,
    #[serde(default)]
    pub bands: Vec<EqBandSpec>,
    #[serde(default, rename = "azimuthPath")]
    pub azimuth_path: String,
    #[serde(default, rename = "elevationPath")]
    pub elevation_path: String,
    #[serde(default, rename = "distancePath")]
    pub distance_path: String,
    #[serde(default, rename = "spreadPath")]
    pub spread_path: String,
    #[serde(default)]
    pub steps: Option<usize>,
    #[serde(default)]
    pub rows: Vec<String>,
    #[serde(default)]
    pub pattern: Vec<Vec<bool>>,
    #[serde(default, rename = "stepPaths")]
    pub step_paths: Vec<String>,
    #[serde(default, rename = "showMeter")]
    pub show_meter: Option<bool>,
    #[serde(default, rename = "morphPath")]
    pub morph_path: String,
    #[serde(default, rename = "tablePath")]
    pub table_path: String,
    #[serde(default, rename = "warpPath")]
    pub warp_path: String,
    #[serde(default, rename = "seekPath")]
    pub seek_path: String,
    #[serde(default, rename = "stepsPath")]
    pub steps_path: String,
    #[serde(default, rename = "pulsesPath")]
    pub pulses_path: String,
    #[serde(default, rename = "rotationPath")]
    pub rotation_path: String,
    #[serde(default, rename = "positionPath")]
    pub position_path: String,
    #[serde(default, rename = "sprayPath")]
    pub spray_path: String,
    #[serde(default, rename = "sizePath")]
    pub size_path: String,
    #[serde(default, rename = "regionStartPath")]
    pub region_start_path: String,
    #[serde(default, rename = "regionEndPath")]
    pub region_end_path: String,
    #[serde(default, rename = "thresholdPath")]
    pub threshold_path: String,
    #[serde(default, rename = "ratioPath")]
    pub ratio_path: String,
    #[serde(default)]
    pub pulses: Option<usize>,
    #[serde(default)]
    pub rotation: Option<usize>,
    #[serde(default)]
    pub tracks: Vec<TimelineTrackSpec>,
    #[serde(default, rename = "totalBeats")]
    pub total_beats: Option<f32>,
    #[serde(default, rename = "beatsPerBar")]
    pub beats_per_bar: Option<f32>,
    #[serde(default, rename = "loopStart")]
    pub loop_start: Option<f32>,
    #[serde(default, rename = "loopEnd")]
    pub loop_end: Option<f32>,
}

/// Portable presentation styles consumed identically by Web and Native `egui`.
#[derive(Clone, Default, Deserialize)]
pub struct ComponentStyle {
    #[serde(default)]
    pub accent: String,
    #[serde(default)]
    pub background: String,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub border: String,
    #[serde(default)]
    pub radius: Option<f32>,
    #[serde(default)]
    pub padding: Option<f32>,
    #[serde(default)]
    pub gap: Option<f32>,
    #[serde(default)]
    pub height: Option<f32>,
    #[serde(default, rename = "minHeight")]
    pub min_height: Option<f32>,
    #[serde(default)]
    pub width: Option<f32>,
    #[serde(default, rename = "fontSize")]
    pub font_size: Option<f32>,
    #[serde(default, rename = "fontWeight")]
    pub font_weight: String,
    #[serde(default)]
    pub align: String,
    #[serde(default)]
    pub opacity: Option<f32>,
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
    #[serde(default, rename = "waveformR")]
    pub waveform_r: Vec<f32>,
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

#[derive(Clone, Debug, Default, Deserialize, serde::Serialize, PartialEq, Eq)]
pub struct ViewQualityState {
    #[serde(default)]
    pub mode: String,
    #[serde(default, rename = "effectiveTier")]
    pub effective_tier: String,
    #[serde(default)]
    pub offline: bool,
}

#[derive(Clone, Debug, Default, Deserialize, serde::Serialize, PartialEq)]
pub struct ViewNetworkState {
    #[serde(default)]
    pub active: bool,
    #[serde(default, rename = "oscPort")]
    pub osc_port: u16,
    #[serde(default, rename = "oscQueryUrl")]
    pub osc_query_url: Option<String>,
    #[serde(default, rename = "linkPeers")]
    pub link_peers: usize,
    #[serde(default, rename = "linkTempo")]
    pub link_tempo: Option<f64>,
    #[serde(default, rename = "paramCount")]
    pub param_count: usize,
    #[serde(default)]
    pub error: Option<String>,
}

/// Exact bounded screen rectangle recorded for an optional `{ type: "web-slot" }` leaf
/// so native GUI hosts (`manifold-native-gui`) can position an OS child WebView over it.
#[derive(Clone, Debug, PartialEq)]
pub struct WebSlotRect {
    pub id: String,
    pub url: String,
    pub rect: [f32; 4],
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
    #[serde(default)]
    pub quality: ViewQualityState,
    #[serde(default)]
    pub network: ViewNetworkState,
}

#[derive(Default)]
pub struct ProjectView {
    pub state: ViewSnapshot,
    pub commands: Vec<serde_json::Value>,
    repaint: Option<egui::Context>,
    pub control_geometry: Vec<serde_json::Value>,
    web_slots: Vec<WebSlotRect>,
    keyboard_held: std::collections::BTreeMap<(String, u8), ()>,
    chord_pad_states: std::collections::BTreeMap<String, widgets_rich::ChordPadState>,
    active_tabs: std::collections::BTreeMap<String, String>,
    step_grid_states: std::collections::BTreeMap<String, Vec<Vec<bool>>>,
    midi_pad_held: std::collections::BTreeMap<String, bool>,
    /// Active group palette name (`cyan`, `amber`, `violet`, ...) propagated to
    /// children that do not specify an explicit `palette` or `style.accent`.
    current_group_palette_name: Option<String>,
    /// Active surface context (`Panel`, `Well`, `Raised`, `Inset`, `Floating`)
    /// inherited by child widgets unless overridden on a component.
    current_surface: theme::SurfaceContext,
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

    /// Exact bounded sub-rects emitted by `{ type: "web-slot" }` leaves during the most
    /// recent frame, for optional OS child WebView placement by native GUI hosts.
    pub fn web_slots(&self) -> &[WebSlotRect] {
        &self.web_slots
    }
    fn tree_has_keyboard_owner(components: &[Component], owner: &str) -> bool {
        for c in components {
            if c.kind == "keyboard" && owner.starts_with(&format!("egui:{}:", c.id)) {
                return true;
            }
            if c.kind == "button" && !c.notes.is_empty() && owner == format!("egui:pad:{}", c.id) {
                return true;
            }
            if Self::tree_has_keyboard_owner(&c.children, owner) {
                return true;
            }
            for t in &c.tabs {
                if Self::tree_has_keyboard_owner(&t.children, owner) {
                    return true;
                }
            }
        }
        false
    }
    pub fn receive(&mut self, json: &str) -> Result<(), serde_json::Error> {
        let next: ViewSnapshot = serde_json::from_str(json)?;
        let removed: Vec<_> = self
            .keyboard_held
            .keys()
            .filter(|(owner, _)| !Self::tree_has_keyboard_owner(&next.components, owner))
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
            response.request_focus();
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
        ui.ctx().accesskit_node_builder(response.id, |b| {
            b.set_role(egui::accesskit::Role::Slider);
            b.set_orientation(egui::accesskit::Orientation::Horizontal);
            b.set_label("Filter Response".to_owned());
            b.set_value(format!(
                "Cutoff {:.0} Hz, Resonance {:.2}",
                cutoff.value, resonance.value
            ));
            b.add_action(egui::accesskit::Action::Focus);
        });
        if response.has_focus() {
            widgets::draw_focus_ring(ui.painter(), rect, 4.0, &self.theme);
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
        let is_rotary = |c: &Component| {
            c.kind == "parameter" && matches!(c.widget.as_str(), "knob" | "encoder")
        };
        while idx < items.len() {
            if is_rotary(items[idx]) {
                let start = idx;
                while idx < items.len() && is_rotary(items[idx]) {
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
        let is_monitor = |kind: &str| {
            matches!(
                kind,
                "curve" | "scope" | "spectrum" | "vectorscope" | "loudness" | "canvas"
            )
        };
        let is_deck = |kind: &str| matches!(kind, "keyboard" | "chord-pads");
        let is_container = |kind: &str| {
            matches!(
                kind,
                "group" | "row" | "column" | "grid" | "tabs" | "scroll-region"
            )
        };
        let is_full_span = |c: &Component| {
            c.span.as_str() == Some("full")
                || c.span.as_u64() == Some(2)
                || matches!(
                    c.kind.as_str(),
                    "row"
                        | "column"
                        | "grid"
                        | "tabs"
                        | "scroll-region"
                        | "keyboard"
                        | "chord-pads"
                        | "canvas"
                        | "web-slot"
                )
        };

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
                .inner_margin(self.theme.card_pad)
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

        // Compositional tree mode: whenever any top-level container (`group`, `row`,
        // `column`, `grid`, `tabs`) is authored, walk top-level components in exact
        // declaration order, pairing consecutive non-full `group` cards into 2-column
        // rows matching `.manifold-controls.has-groups` in `project-view.css` 1:1.
        if components.iter().any(|c| is_container(&c.kind)) {
            egui::Frame::new()
                .fill(Color32::TRANSPARENT)
                .inner_margin(self.theme.card_pad.min(8.0))
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(self.theme.gutter, self.theme.gutter);
                    let mut idx = 0usize;
                    let mut g_idx = 0usize;
                    while idx < components.len() {
                        let cur = &components[idx];
                        if cur.kind == "group" && !is_full_span(cur) {
                            let mut pair_end = idx + 1;
                            if pair_end < components.len()
                                && components[pair_end].kind == "group"
                                && !is_full_span(&components[pair_end])
                            {
                                pair_end += 1;
                            }
                            let count = pair_end - idx;
                            if count == 2
                                && ui.available_width()
                                    >= spec_generated::metrics::TWO_COLUMN_BREAKPOINT
                            {
                                ui.columns(2, |cols| {
                                    for c_i in 0..2 {
                                        let pal_name = spec_generated::GROUP_PALETTES
                                            [g_idx % spec_generated::GROUP_PALETTES.len()];
                                        g_idx += 1;
                                        self.current_group_palette_name = Some(pal_name.to_owned());
                                        self.draw_component(&mut cols[c_i], &components[idx + c_i]);
                                    }
                                });
                            } else {
                                for c_i in 0..count {
                                    let pal_name = spec_generated::GROUP_PALETTES
                                        [g_idx % spec_generated::GROUP_PALETTES.len()];
                                    g_idx += 1;
                                    self.current_group_palette_name = Some(pal_name.to_owned());
                                    self.draw_component(ui, &components[idx + c_i]);
                                }
                            }
                            self.current_group_palette_name = None;
                            idx = pair_end;
                        } else {
                            if cur.kind == "group" {
                                let pal_name = spec_generated::GROUP_PALETTES
                                    [g_idx % spec_generated::GROUP_PALETTES.len()];
                                g_idx += 1;
                                self.current_group_palette_name = Some(pal_name.to_owned());
                            }
                            self.draw_component(ui, cur);
                            self.current_group_palette_name = None;
                            idx += 1;
                        }
                    }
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
                .inner_margin(self.theme.card_pad)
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
                        self.current_group_palette_name = Some("cyan".to_owned());
                        self.draw_component(ui, monitors[0]);
                    } else {
                        for row in monitors.chunks(2) {
                            ui.columns(row.len(), |columns| {
                                for (i, mon) in row.iter().enumerate() {
                                    self.current_group_palette_name = Some(
                                        spec_generated::GROUP_PALETTES
                                            [i % spec_generated::GROUP_PALETTES.len()]
                                        .to_owned(),
                                    );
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
                        let pal_name = spec_generated::GROUP_PALETTES
                            [g_idx % spec_generated::GROUP_PALETTES.len()];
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
                            .inner_margin(self.theme.card_pad)
                            .show(ui, |ui| {
                                let group_ak = (!group.is_empty()).then(|| {
                                    widgets::begin_container_accessibility(
                                        ui,
                                        egui::accesskit::Role::Group,
                                        group,
                                    )
                                });
                                ui.spacing_mut().item_spacing =
                                    Vec2::new(6.0, self.theme.control_gap);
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
                                self.current_group_palette_name = Some(pal_name.to_owned());
                                self.draw_group_items(ui, &items);
                                self.current_group_palette_name = None;
                                if let Some(gid) = group_ak {
                                    widgets::finish_container_accessibility(ui, gid, ui.min_rect());
                                }
                            });
                    } else {
                        ui.columns(2, |columns| {
                            for (col_idx, group) in row.iter().enumerate() {
                                let g_idx = row_idx * 2 + col_idx;
                                let pal_name = spec_generated::GROUP_PALETTES
                                    [g_idx % spec_generated::GROUP_PALETTES.len()];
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
                                    .inner_margin(self.theme.card_pad)
                                    .show(&mut columns[col_idx], |ui| {
                                        let group_ak = (!group.is_empty()).then(|| {
                                            widgets::begin_container_accessibility(
                                                ui,
                                                egui::accesskit::Role::Group,
                                                group,
                                            )
                                        });
                                        ui.spacing_mut().item_spacing =
                                            Vec2::new(6.0, self.theme.control_gap);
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
                                        self.current_group_palette_name = Some(pal_name.to_owned());
                                        self.draw_group_items(ui, &items);
                                        self.current_group_palette_name = None;
                                        if let Some(gid) = group_ak {
                                            widgets::finish_container_accessibility(
                                                ui,
                                                gid,
                                                ui.min_rect(),
                                            );
                                        }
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
        let toolbar = ui.horizontal(|ui| {
            let mut keys = !self.computer_keys_off;
            if ui.checkbox(&mut keys, "Computer keys")
                .on_hover_text("Play the focused keyboard with A W S E D F T G Y H U J; turn off to keep those keys for other uses")
                .changed() { self.computer_keys_off = !keys; }
            ui.button("Release all notes").clicked()
        });
        let release = toolbar.inner;
        let toolbar_h = toolbar.response.rect.height() + ui.spacing().item_spacing.y;
        let keybed_h = component
            .height
            .or(component.style.height)
            .map(|h| (h - toolbar_h).clamp(44.0, 240.0))
            .unwrap_or(110.0);
        let (rect, response) = ui.allocate_exact_size(
            Vec2::new(ui.available_width(), keybed_h),
            Sense::click_and_drag(),
        );
        let total_rect = toolbar.response.rect.union(rect);
        self.control_geometry.push(serde_json::json!({
            "kind": "keyboard",
            "id": component.id,
            "rect": [total_rect.min.x, total_rect.min.y, total_rect.width(), total_rect.height()]
        }));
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
                painter.circle_filled(Pos2::new(key.center().x, key.bottom() - 22.0), 2.6, active);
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
        if focused && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            ui.memory_mut(|m| m.surrender_focus(response.id));
        }
        let held_names: Vec<String> = notes
            .iter()
            .copied()
            .filter(|n| held(*n))
            .map(|n| {
                format!(
                    "{}{}",
                    widgets_rich::NOTE_NAMES[(n % 12) as usize],
                    i16::from(n) / 12 - 1
                )
            })
            .collect();
        ui.ctx().accesskit_node_builder(response.id, |b| {
            b.set_role(egui::accesskit::Role::Group);
            b.set_label(if component.label.is_empty() {
                "Piano Keyboard".to_owned()
            } else {
                component.label.clone()
            });
            if !held_names.is_empty() {
                b.set_value(format!("Playing {}", held_names.join(", ")));
            }
            b.set_description(
                "Focus and play notes with computer keys A through L, Escape to exit".to_owned(),
            );
            b.add_action(egui::accesskit::Action::Focus);
        });
    }
    /// Draw one presentation component. Hosts that compose their own layout
    /// around the shared controls, such as Studio, call this per component.
    pub fn draw_component(&mut self, ui: &mut egui::Ui, component: &Component) {
        self.settle(ui);
        let group_pair = self
            .current_group_palette_name
            .as_deref()
            .and_then(|name| self.theme.palette_pair(name));
        let owned_effective: Option<Component> =
            if component.palette.is_empty() && component.style.accent.is_empty() {
                self.current_group_palette_name.as_deref().map(|name| {
                    let mut c = component.clone();
                    c.palette = name.to_owned();
                    c
                })
            } else {
                None
            };
        let component = owned_effective.as_ref().unwrap_or(component);
        let prev_surface = self.current_surface;
        if !component.surface.is_empty() {
            self.current_surface = theme::SurfaceContext::from_name(&component.surface);
        }
        let active_surface = self.current_surface;
        ui.push_id(&component.id, |ui| ui.scope(|ui| match component.kind.as_str() {
            "group" => {
                let prev_pal = self.current_group_palette_name.clone();
                if !component.palette.is_empty() {
                    self.current_group_palette_name = Some(component.palette.clone());
                }
                let pair = widgets::resolve_palette(component, &self.theme, group_pair);
                let fill = color(&component.style.background, self.theme.panel);
                let border = color(&component.style.border, self.theme.border);
                let radius = component.style.radius.unwrap_or(self.theme.card_radius);
                let pad = component.style.padding.unwrap_or(self.theme.card_pad);
                let gap = component.gap.or(component.style.gap).unwrap_or(self.theme.control_gap);
                egui::Frame::new()
                    .fill(fill)
                    .stroke(Stroke::new(1.0, border))
                    .corner_radius(radius)
                    .inner_margin(pad)
                    .show(ui, |ui| {
                        let group_ak = widgets::begin_container_accessibility(
                            ui,
                            egui::accesskit::Role::Group,
                            if component.label.is_empty() {
                                component.id.as_str()
                            } else {
                                component.label.as_str()
                            },
                        );
                        ui.spacing_mut().item_spacing = Vec2::new(gap, gap);
                        if !component.label.is_empty() {
                            let head_col = color(&component.style.accent, pair.colour);
                            ui.label(
                                egui::RichText::new(component.label.to_ascii_uppercase())
                                    .size(10.5)
                                    .strong()
                                    .color(head_col),
                            );
                        }
                        if let Some(cols) = component.columns && cols > 1 && !component.children.is_empty() {
                            for chunk in component.children.chunks(cols) {
                                ui.columns(cols, |columns| {
                                    for (i, child) in chunk.iter().enumerate() {
                                        self.draw_component(&mut columns[i], child);
                                    }
                                });
                            }
                        } else {
                            let refs: Vec<&Component> = component.children.iter().collect();
                            self.draw_group_items(ui, &refs);
                        }
                        widgets::finish_container_accessibility(ui, group_ak, ui.min_rect());
                    });
                self.current_group_palette_name = prev_pal;
            }
            "row" => {
                let gap = component.gap.or(component.style.gap).unwrap_or(self.theme.control_gap);
                let bg = color(&component.style.background, Color32::TRANSPARENT);
                let pad = component.style.padding.unwrap_or(0.0);
                egui::Frame::new()
                    .fill(bg)
                    .corner_radius(component.style.radius.unwrap_or(0.0))
                    .inner_margin(pad)
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(gap, gap);
                        let count = component.children.len();
                        if count == 0 {
                            return;
                        }
                        if !component.weights.is_empty() && component.weights.len() == count {
                            let total_w: f32 = component.weights.iter().map(|w| w.max(0.05)).sum();
                            let avail = (ui.available_width() - gap * (count as f32 - 1.0)).max(20.0);
                            ui.with_layout(egui::Layout::left_to_right(egui::Align::Min), |ui| {
                                for (child, w) in component.children.iter().zip(component.weights.iter()) {
                                    let col_w = avail * (w.max(0.05) / total_w);
                                    ui.allocate_ui_with_layout(
                                        Vec2::new(col_w, 0.0),
                                        egui::Layout::top_down(egui::Align::Min),
                                        |ui| {
                                            ui.set_width(col_w);
                                            self.draw_component(ui, child);
                                        },
                                    );
                                }
                            });
                        } else if component.children.iter().all(|c| {
                            matches!(c.widget.as_str(), "fader" | "knob" | "encoder")
                                || (c.kind == "meter" && c.orientation == "vertical")
                        }) {
                            ui.horizontal(|ui| {
                                for child in &component.children {
                                    self.draw_component(ui, child);
                                }
                            });
                        } else {
                            ui.columns(count, |columns| {
                                for (i, child) in component.children.iter().enumerate() {
                                    self.draw_component(&mut columns[i], child);
                                }
                            });
                        }
                    });
            }
            "column" => {
                let gap = component.gap.or(component.style.gap).unwrap_or(self.theme.control_gap);
                let bg = color(&component.style.background, Color32::TRANSPARENT);
                let pad = component.style.padding.unwrap_or(0.0);
                egui::Frame::new()
                    .fill(bg)
                    .corner_radius(component.style.radius.unwrap_or(0.0))
                    .inner_margin(pad)
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(gap, gap);
                        let refs: Vec<&Component> = component.children.iter().collect();
                        self.draw_group_items(ui, &refs);
                    });
            }
            "grid" => {
                let cols = component.columns.unwrap_or(2).max(1);
                let gap = component.gap.or(component.style.gap).unwrap_or(self.theme.control_gap);
                let bg = color(&component.style.background, Color32::TRANSPARENT);
                let pad = component.style.padding.unwrap_or(0.0);
                egui::Frame::new()
                    .fill(bg)
                    .corner_radius(component.style.radius.unwrap_or(0.0))
                    .inner_margin(pad)
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(gap, gap);
                        for chunk in component.children.chunks(cols) {
                            ui.columns(cols, |columns| {
                                for (i, child) in chunk.iter().enumerate() {
                                    self.draw_component(&mut columns[i], child);
                                }
                            });
                        }
                    });
            }
            "tabs" => {
                if component.tabs.is_empty() {
                    return;
                }
                let default_id = if !component.default_tab.is_empty()
                    && component.tabs.iter().any(|t| t.id == component.default_tab)
                {
                    component.default_tab.clone()
                } else {
                    component.tabs[0].id.clone()
                };
                let active_id = self
                    .active_tabs
                    .entry(component.id.clone())
                    .or_insert(default_id)
                    .clone();
                let mut next_active = active_id.clone();
                let pair = widgets::resolve_palette(component, &self.theme, group_pair);
                let accent = color(&component.style.accent, pair.colour);
                ui.horizontal(|ui| {
                    let tablist_id = widgets::begin_container_accessibility(
                        ui,
                        egui::accesskit::Role::TabList,
                        if component.label.is_empty() {
                            "Tabs"
                        } else {
                            component.label.as_str()
                        },
                    );
                    ui.spacing_mut().item_spacing.x = 4.0;
                    let mut tab_ids: Vec<egui::Id> = Vec::with_capacity(component.tabs.len());
                    let mut focused_tab: Option<usize> = None;
                    for (t_idx, tab) in component.tabs.iter().enumerate() {
                        let selected = tab.id == active_id;
                        let btn = egui::Button::new(
                            egui::RichText::new(&tab.label).size(11.0).strong().color(
                                if selected {
                                    self.theme.accent_ink
                                } else {
                                    self.theme.text_muted
                                },
                            ),
                        )
                        .fill(if selected { accent } else { self.theme.control })
                        .stroke(Stroke::new(
                            1.0,
                            if selected { accent } else { self.theme.border },
                        ))
                        .corner_radius(self.theme.control_radius);
                        let resp = ui.add_sized(Vec2::new(0.0, 24.0), btn);
                        tab_ids.push(resp.id);
                        let mut activate = resp.clicked();
                        if resp.clicked() {
                            resp.request_focus();
                        }
                        if resp.has_focus() {
                            focused_tab = Some(t_idx);
                            if ui.input(|i| {
                                i.key_pressed(egui::Key::Space) || i.key_pressed(egui::Key::Enter)
                            }) {
                                activate = true;
                            }
                        }
                        let ak_id = resp.id.accesskit_id();
                        let ak_actions: Vec<egui::accesskit::ActionRequest> = ui.input(|i| {
                            i.events
                                .iter()
                                .filter_map(|ev| match ev {
                                    egui::Event::AccessKitActionRequest(req)
                                        if req.target_node == ak_id =>
                                    {
                                        Some(req.clone())
                                    }
                                    _ => None,
                                })
                                .collect()
                        });
                        for req in ak_actions {
                            match req.action {
                                egui::accesskit::Action::Focus => resp.request_focus(),
                                egui::accesskit::Action::Click => activate = true,
                                _ => {}
                            }
                        }
                        if activate {
                            next_active = tab.id.clone();
                        }
                        let is_selected_now = tab.id == next_active;
                        ui.ctx().accesskit_node_builder(resp.id, |b| {
                            b.set_role(egui::accesskit::Role::Tab);
                            b.set_label(tab.label.clone());
                            b.set_selected(is_selected_now);
                            b.add_action(egui::accesskit::Action::Focus);
                            b.add_action(egui::accesskit::Action::Click);
                        });
                        if resp.has_focus() {
                            widgets::draw_focus_ring(
                                ui.painter(),
                                resp.rect,
                                self.theme.control_radius,
                                &self.theme,
                            );
                        }
                    }
                    if let Some(cur) = focused_tab {
                        ui.memory_mut(|m| {
                            m.set_focus_lock_filter(
                                tab_ids[cur],
                                egui::EventFilter {
                                    horizontal_arrows: true,
                                    ..Default::default()
                                },
                            );
                        });
                        let dir = ui.input(|i| {
                            i32::from(i.key_pressed(egui::Key::ArrowRight))
                                - i32::from(i.key_pressed(egui::Key::ArrowLeft))
                        });
                        if dir != 0 && !component.tabs.is_empty() {
                            let next_i = (cur as i32 + dir)
                                .rem_euclid(component.tabs.len() as i32) as usize;
                            next_active = component.tabs[next_i].id.clone();
                            ui.memory_mut(|m| m.request_focus(tab_ids[next_i]));
                        }
                    }
                    widgets::finish_container_accessibility(ui, tablist_id, ui.min_rect());
                });
                if next_active != active_id {
                    self.active_tabs.insert(component.id.clone(), next_active.clone());
                    ui.ctx().request_repaint();
                }
                ui.separator();
                if let Some(tab) = component
                    .tabs
                    .iter()
                    .find(|t| t.id == next_active)
                    .or_else(|| component.tabs.first())
                {
                    for child in &tab.children {
                        self.draw_component(ui, child);
                    }
                }
                let tab_rect = ui.min_rect();
                self.control_geometry.push(serde_json::json!({
                    "kind": "tabs",
                    "id": component.id,
                    "activeTab": next_active,
                    "rect": [tab_rect.min.x, tab_rect.min.y, tab_rect.width(), tab_rect.height()]
                }));
            }
            "scroll-region" => {
                let axis = component.axis.trim().to_ascii_lowercase();
                let mut scroll = match axis.as_str() {
                    "x" | "horizontal" => egui::ScrollArea::horizontal(),
                    "both" => egui::ScrollArea::both(),
                    _ => egui::ScrollArea::vertical(),
                };
                if let Some(h) = component.max_height.or(component.height).or(component.style.height) {
                    scroll = scroll.max_height(h.clamp(40.0, 2000.0));
                }
                let bg = color(&component.style.background, Color32::TRANSPARENT);
                let pad = component.style.padding.unwrap_or(0.0);
                let gap = component.gap.or(component.style.gap).unwrap_or(self.theme.control_gap);
                let frame_resp = egui::Frame::new()
                    .fill(bg)
                    .corner_radius(component.style.radius.unwrap_or(0.0))
                    .inner_margin(pad)
                    .show(ui, |ui| {
                        scroll
                            .id_salt(&component.id)
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing = Vec2::new(gap, gap);
                                for child in &component.children {
                                    self.draw_component(ui, child);
                                }
                            });
                    });
                let rect = frame_resp.response.rect;
                self.control_geometry.push(serde_json::json!({
                    "kind": "scroll-region",
                    "id": component.id,
                    "rect": [rect.min.x, rect.min.y, rect.width(), rect.height()]
                }));
            }
            "canvas" => {
                let rect = canvas::draw_manifold_canvas(ui, component, &self.theme, group_pair);
                self.control_geometry.push(serde_json::json!({
                    "kind": "canvas",
                    "id": component.id,
                    "rect": [rect.min.x, rect.min.y, rect.width(), rect.height()]
                }));
            }
            "web-slot" => {
                let rect = widgets_modern::draw_web_slot_themed(
                    ui,
                    component,
                    &self.theme,
                    active_surface,
                );
                let rect_arr = [rect.min.x, rect.min.y, rect.width(), rect.height()];
                self.web_slots.push(WebSlotRect {
                    id: component.id.clone(),
                    url: component.url.clone(),
                    rect: rect_arr,
                });
                self.control_geometry.push(serde_json::json!({
                    "kind": "web-slot",
                    "id": component.id,
                    "url": component.url,
                    "rect": rect_arr
                }));
            }
            "quality-badge" => {
                let quality = self.state.quality.clone();
                let (rect, next_mode) = widgets_modern::draw_quality_badge_themed(
                    ui,
                    component,
                    &quality,
                    &self.theme,
                    active_surface,
                );
                if let Some(mode) = next_mode {
                    self.state.quality.mode = mode.clone();
                    self.commands.push(serde_json::json!({
                        "operation": "quality.setMode",
                        "mode": mode,
                        "origin": "egui"
                    }));
                }
                self.control_geometry.push(serde_json::json!({
                    "kind": "quality-badge",
                    "id": component.id,
                    "mode": self.state.quality.mode,
                    "rect": [rect.min.x, rect.min.y, rect.width(), rect.height()]
                }));
            }
            "network-status" => {
                let network = self.state.network.clone();
                let rect = widgets_modern::draw_network_status_themed(
                    ui,
                    component,
                    &network,
                    &self.theme,
                    active_surface,
                );
                self.control_geometry.push(serde_json::json!({
                    "kind": "network-status",
                    "id": component.id,
                    "active": network.active,
                    "rect": [rect.min.x, rect.min.y, rect.width(), rect.height()]
                }));
            }
            "curve" => {
                let drive_path = if !component.drive_path.is_empty() {
                    component.drive_path.as_str()
                } else {
                    component.path.as_str()
                };
                let sym_path = component.symmetry_path.as_str();
                let drive_param = (!drive_path.is_empty()).then(|| self.parameter(drive_path)).flatten();
                let sym_param = (!sym_path.is_empty()).then(|| self.parameter(sym_path)).flatten();
                let drive_norm = drive_param
                    .as_ref()
                    .map(|p| widgets::value_to_norm(p.value, p.min, p.max, &component.scale))
                    .unwrap_or_else(|| component.value.unwrap_or(0.45));
                let sym_norm = sym_param
                    .as_ref()
                    .map(|p| widgets::value_to_norm(p.value, p.min, p.max, ""))
                    .unwrap_or(0.5);
                let interactive = drive_param.is_some() || sym_param.is_some();
                let (rect, edited) = widgets_modern::draw_curve_themed(
                    ui,
                    component,
                    drive_norm,
                    sym_norm,
                    interactive,
                    &self.theme,
                    group_pair,
                );
                if let Some((next_drive, next_sym)) = edited {
                    if let Some(dp) = drive_param {
                        self.change(
                            drive_path,
                            widgets::norm_to_value(next_drive, dp.min, dp.max, &component.scale),
                        );
                    }
                    if let Some(sp) = sym_param {
                        self.change(
                            sym_path,
                            widgets::norm_to_value(next_sym, sp.min, sp.max, ""),
                        );
                    }
                }
                self.control_geometry.push(serde_json::json!({
                    "kind": "curve",
                    "id": component.id,
                    "rect": [rect.min.x, rect.min.y, rect.width(), rect.height()]
                }));
            }
            "vectorscope" => {
                let rect = widgets_pro::draw_vectorscope_themed(ui, component, &self.state.analysis, &self.theme, group_pair);
                self.control_geometry.push(serde_json::json!({
                    "kind": "vectorscope",
                    "id": component.id,
                    "rect": [rect.min.x, rect.min.y, rect.width(), rect.height()]
                }));
            }
            "eq" => {
                let bands_live: Vec<(EqBandSpec, f64, f64, f64, bool)> = component
                    .bands
                    .iter()
                    .map(|b| {
                        let f = if !b.freq_path.is_empty() {
                            self.parameter(&b.freq_path).map(|p| p.value).unwrap_or(b.freq.unwrap_or(1000.0))
                        } else {
                            b.freq.unwrap_or(1000.0)
                        };
                        let g = if !b.gain_path.is_empty() {
                            self.parameter(&b.gain_path).map(|p| p.value).unwrap_or(b.gain.unwrap_or(0.0))
                        } else {
                            b.gain.unwrap_or(0.0)
                        };
                        let q = if !b.q_path.is_empty() {
                            self.parameter(&b.q_path).map(|p| p.value).unwrap_or(b.q.unwrap_or(1.0))
                        } else {
                            b.q.unwrap_or(1.0)
                        };
                        let en = if !b.enabled_path.is_empty() {
                            self.parameter(&b.enabled_path).map(|p| p.value >= 0.5).unwrap_or(true)
                        } else {
                            true
                        };
                        (b.clone(), f, g, q, en)
                    })
                    .collect();
                let (rect, edits) = widgets_pro::draw_eq_themed(ui, component, &bands_live, &self.theme);
                for (path, val) in edits {
                    if let Some(p) = self.parameter(&path) {
                        self.change(&path, val.clamp(p.min, p.max));
                    }
                }
                self.control_geometry.push(serde_json::json!({
                    "kind": "eq",
                    "id": component.id,
                    "rect": [rect.min.x, rect.min.y, rect.width(), rect.height()]
                }));
            }
            "spatial-panner" => {
                let az = self.parameter(&component.azimuth_path).map(|p| p.value).unwrap_or(0.0);
                let dist_p = self.parameter(&component.distance_path);
                let dist = dist_p.as_ref().map(|p| p.value).unwrap_or(2.5);
                let dist_range = dist_p.as_ref().map(|p| (p.min, p.max)).unwrap_or((0.5, 10.0));
                let spread = self.parameter(&component.spread_path).map(|p| p.value).unwrap_or(15.0);
                let (rect, edits) = widgets_pro::draw_spatial_panner_themed(
                    ui,
                    component,
                    az,
                    dist,
                    dist_range,
                    spread,
                    &self.theme,
                    group_pair,
                );
                for (path, val) in edits {
                    if let Some(p) = self.parameter(&path) {
                        self.change(&path, val.clamp(p.min, p.max));
                    }
                }
                self.control_geometry.push(serde_json::json!({
                    "kind": "spatial-panner",
                    "id": component.id,
                    "rect": [rect.min.x, rect.min.y, rect.width(), rect.height()]
                }));
            }
            "step-grid" => {
                let mut grid = self
                    .step_grid_states
                    .remove(&component.id)
                    .unwrap_or_default();
                let (rect, edits) = widgets_pro::draw_step_grid_themed(ui, component, &mut grid, &self.theme);
                self.step_grid_states.insert(component.id.clone(), grid);
                for (path, val) in edits {
                    self.change(&path, val);
                }
                self.control_geometry.push(serde_json::json!({
                    "kind": "step-grid",
                    "id": component.id,
                    "rect": [rect.min.x, rect.min.y, rect.width(), rect.height()]
                }));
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
            "wavetable" => {
                let m_path = if component.morph_path.is_empty() {
                    component.path.as_str()
                } else {
                    component.morph_path.as_str()
                };
                let morph = if !m_path.is_empty() {
                    self.parameter(m_path)
                        .map(|p| p.value as f32)
                        .unwrap_or(component.value.unwrap_or(0.35) as f32)
                } else {
                    component.value.unwrap_or(0.35) as f32
                };
                let table_idx = if !component.table_path.is_empty() {
                    self.parameter(&component.table_path)
                        .map(|p| p.value.round().max(0.0) as usize)
                        .unwrap_or(0)
                } else {
                    0
                };
                let (rect, updated) = widgets_extended::draw_wavetable(
                    ui,
                    component,
                    morph,
                    table_idx,
                    &self.theme,
                    group_pair,
                );
                if let Some(v) = updated
                    && !m_path.is_empty()
                {
                    self.change(m_path, v);
                }
                self.control_geometry.push(serde_json::json!({
                    "kind": "wavetable",
                    "id": component.id,
                    "rect": [rect.min.x, rect.min.y, rect.width(), rect.height()]
                }));
            }
            "timeline" => {
                let ph = if !component.seek_path.is_empty() {
                    self.parameter(&component.seek_path)
                        .map(|p| p.value as f32)
                        .unwrap_or(0.0)
                } else {
                    0.0
                };
                let track_states: Vec<(bool, bool)> = component
                    .tracks
                    .iter()
                    .map(|tr| {
                        let muted = !tr.mute_path.is_empty()
                            && self
                                .parameter(&tr.mute_path)
                                .map(|p| p.value >= 0.5)
                                .unwrap_or(false);
                        let armed = !tr.arm_path.is_empty()
                            && self
                                .parameter(&tr.arm_path)
                                .map(|p| p.value >= 0.5)
                                .unwrap_or(false);
                        (muted, armed)
                    })
                    .collect();
                let (rect, updated, track_edits) = widgets_extended::draw_timeline(
                    ui,
                    component,
                    ph,
                    &track_states,
                    &self.theme,
                    group_pair,
                );
                if let Some(v) = updated
                    && !component.seek_path.is_empty()
                {
                    self.change(&component.seek_path, v);
                }
                for (path, val) in track_edits {
                    self.change(&path, val);
                }
                self.control_geometry.push(serde_json::json!({
                    "kind": "timeline",
                    "id": component.id,
                    "rect": [rect.min.x, rect.min.y, rect.width(), rect.height()]
                }));
            }
            "waveform" => {
                let ph = if !component.seek_path.is_empty() {
                    self.parameter(&component.seek_path)
                        .map(|p| p.value as f32)
                        .unwrap_or(0.0)
                } else {
                    0.0
                };
                let (rect, updated) = widgets_looper::draw_waveform(
                    ui,
                    component,
                    ph,
                    &self.state.analysis,
                    &self.theme,
                    group_pair,
                );
                if let Some(v) = updated
                    && !component.seek_path.is_empty()
                {
                    self.change(&component.seek_path, v);
                }
                self.control_geometry.push(serde_json::json!({
                    "kind": "waveform",
                    "id": component.id,
                    "rect": [rect.min.x, rect.min.y, rect.width(), rect.height()]
                }));
            }
            "euclidean" => {
                let steps = if !component.steps_path.is_empty() {
                    self.parameter(&component.steps_path)
                        .map(|p| p.value.round().max(2.0) as usize)
                        .unwrap_or(component.steps.unwrap_or(16))
                } else {
                    component.steps.unwrap_or(16)
                };
                let pulses = if !component.pulses_path.is_empty() {
                    self.parameter(&component.pulses_path)
                        .map(|p| p.value.round().max(1.0) as usize)
                        .unwrap_or(component.pulses.unwrap_or(5))
                } else {
                    component.pulses.unwrap_or(5)
                };
                let rotation = if !component.rotation_path.is_empty() {
                    self.parameter(&component.rotation_path)
                        .map(|p| p.value.round().max(0.0) as usize)
                        .unwrap_or(component.rotation.unwrap_or(0))
                } else {
                    component.rotation.unwrap_or(0)
                };
                let (rect, edits) = widgets_extended::draw_euclidean(
                    ui,
                    component,
                    steps,
                    pulses,
                    rotation,
                    &self.theme,
                    group_pair,
                );
                for (path, val) in edits {
                    self.change(&path, val);
                }
                self.control_geometry.push(serde_json::json!({
                    "kind": "euclidean",
                    "id": component.id,
                    "rect": [rect.min.x, rect.min.y, rect.width(), rect.height()]
                }));
            }
            "granular" => {
                let read_norm = |path: &str, fallback: f32| -> (f32, (f64, f64)) {
                    if path.is_empty() {
                        return (fallback, (0.0, 1.0));
                    }
                    if let Some(p) = self.parameter(path) {
                        let span = (p.max - p.min).max(1e-6);
                        let norm = ((p.value - p.min) / span).clamp(0.0, 1.0) as f32;
                        (norm, (p.min, p.max))
                    } else {
                        (fallback, (0.0, 1.0))
                    }
                };
                let (pos, pos_range) = read_norm(&component.position_path, 0.5);
                let (spray, spray_range) = read_norm(&component.spray_path, 0.25);
                let (size_norm, _) = read_norm(&component.size_path, 0.3);
                let (reg_start, start_range) = read_norm(&component.region_start_path, 0.1);
                let (reg_end, end_range) = read_norm(&component.region_end_path, 0.9);
                let (rect, edits) = widgets_extended::draw_granular(
                    ui,
                    component,
                    widgets_extended::GranularLive {
                        position: pos,
                        spray,
                        size_norm,
                        region_start: reg_start,
                        region_end: reg_end.max((reg_start + 0.05).min(1.0)),
                        pos_range,
                        spray_range,
                        start_range,
                        end_range,
                    },
                    &self.state.analysis,
                    &self.theme,
                    group_pair,
                );
                for (path, val) in edits {
                    self.change(&path, val);
                }
                self.control_geometry.push(serde_json::json!({
                    "kind": "granular",
                    "id": component.id,
                    "rect": [rect.min.x, rect.min.y, rect.width(), rect.height()]
                }));
            }
            "dynamics-history" => {
                let threshold_db = if !component.threshold_path.is_empty() {
                    self.parameter(&component.threshold_path)
                        .map(|p| p.value as f32)
                        .unwrap_or(-12.0)
                } else {
                    -12.0
                };
                let ratio = if !component.ratio_path.is_empty() {
                    self.parameter(&component.ratio_path)
                        .map(|p| (p.value as f32).max(1.0))
                        .unwrap_or(10.0)
                } else {
                    10.0
                };
                let rect = widgets_extended::draw_dynamics_history(
                    ui,
                    component,
                    threshold_db,
                    ratio,
                    &self.state.analysis,
                    &self.theme,
                    group_pair,
                );
                self.control_geometry.push(serde_json::json!({
                    "kind": "dynamics-history",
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
                    .map(|p| {
                        let scale = widgets::effective_scale(p.min, p.max, "");
                        widgets::value_to_norm(p.value, p.min, p.max, scale)
                    })
                    .unwrap_or(0.5);
                let mut y_norm = y_param
                    .as_ref()
                    .map(|p| {
                        let scale = widgets::effective_scale(p.min, p.max, "");
                        widgets::value_to_norm(p.value, p.min, p.max, scale)
                    })
                    .unwrap_or(0.5);
                let (rect, changed) =
                    widgets::draw_xypad_themed(ui, component, &mut x_norm, &mut y_norm, &self.theme);
                if changed {
                    if let Some(xp) = x_param {
                        let scale = widgets::effective_scale(xp.min, xp.max, "");
                        self.change(
                            &component.x_path,
                            widgets::norm_to_value(x_norm, xp.min, xp.max, scale),
                        );
                    }
                    if let Some(yp) = y_param {
                        let scale = widgets::effective_scale(yp.min, yp.max, "");
                        self.change(
                            &component.y_path,
                            widgets::norm_to_value(y_norm, yp.min, yp.max, scale),
                        );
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
                if !component.notes.is_empty() {
                    let mut held = self
                        .midi_pad_held
                        .get(&component.id)
                        .copied()
                        .unwrap_or(false);
                    let (rect, note_events) = widgets_pro::draw_midi_pad_themed(
                        ui,
                        component,
                        &mut held,
                        &self.theme,
                        group_pair,
                    );
                    self.midi_pad_held.insert(component.id.clone(), held);
                    let owner = format!("egui:pad:{}", component.id);
                    for (note, on) in note_events {
                        self.note(&owner, note, on);
                    }
                    self.control_geometry.push(serde_json::json!({
                        "kind": "button",
                        "id": component.id,
                        "notes": component.notes,
                        "rect": [rect.min.x, rect.min.y, rect.width(), rect.height()]
                    }));
                } else {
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
            }
            "value-cell" | "step-selector" | "readout-field" | "parameter" | "control" => {
                let Some(parameter) = self.parameter(&component.path) else {
                    return;
                };
                let effective_widget = if component.widget.is_empty()
                    && matches!(
                        component.kind.as_str(),
                        "value-cell" | "step-selector" | "readout-field"
                    ) {
                    component.kind.as_str()
                } else {
                    component.widget.as_str()
                };
                let mut value = parameter.value;
                if effective_widget == "toggle"
                    || (effective_widget.is_empty()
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
                } else if !component.choices.is_empty() && effective_widget == "step-selector" {
                    let rect = widgets_modern::draw_step_selector_themed(
                        ui,
                        component,
                        &mut value,
                        &self.theme,
                        group_pair,
                        active_surface,
                    );
                    self.control_geometry.push(serde_json::json!({
                        "path": component.path,
                        "kind": "step-selector",
                        "rect": [rect.min.x, rect.min.y, rect.width(), rect.height()],
                        "value": value
                    }));
                } else if !component.choices.is_empty() && effective_widget == "segmented" {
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
                        let group_label = if component.label.is_empty() {
                            component.path.trim_start_matches('/')
                        } else {
                            component.label.as_str()
                        };
                        ui.horizontal(|ui| {
                            let rg_id = widgets::begin_container_accessibility(
                                ui,
                                egui::accesskit::Role::RadioGroup,
                                group_label,
                            );
                            ui.spacing_mut().item_spacing.x = 2.;
                            if !component.label.is_empty() {
                                ui.label(egui::RichText::new(&component.label).color(muted));
                                ui.add_space(6.);
                            }
                            for (index, choice) in component.choices.iter().enumerate() {
                                let disabled = component.disabled_choices.contains(&index);
                                let selected = value == choice_value(index);
                                let resp = ui.add_enabled(
                                    !disabled,
                                    egui::Button::selectable(selected, choice),
                                );
                                let mut act = !disabled && resp.clicked();
                                if act {
                                    resp.request_focus();
                                }
                                let ak_id = resp.id.accesskit_id();
                                for req in ui.input(|i| {
                                    i.events
                                        .iter()
                                        .filter_map(|ev| match ev {
                                            egui::Event::AccessKitActionRequest(r)
                                                if r.target_node == ak_id =>
                                            {
                                                Some(r.clone())
                                            }
                                            _ => None,
                                        })
                                        .collect::<Vec<_>>()
                                }) {
                                    match req.action {
                                        egui::accesskit::Action::Focus if !disabled => {
                                            resp.request_focus()
                                        }
                                        egui::accesskit::Action::Click if !disabled => act = true,
                                        _ => {}
                                    }
                                }
                                if act {
                                    value = choice_value(index);
                                    ui.ctx().request_repaint();
                                }
                                let is_selected_now = value == choice_value(index);
                                ui.ctx().accesskit_node_builder(resp.id, |b| {
                                    b.set_role(egui::accesskit::Role::RadioButton);
                                    b.set_label(if group_label.is_empty() {
                                        choice.clone()
                                    } else {
                                        format!("{group_label}: {choice}")
                                    });
                                    b.set_toggled(if is_selected_now {
                                        egui::accesskit::Toggled::True
                                    } else {
                                        egui::accesskit::Toggled::False
                                    });
                                    if !disabled {
                                        b.add_action(egui::accesskit::Action::Focus);
                                        b.add_action(egui::accesskit::Action::Click);
                                    }
                                });
                                if resp.has_focus() {
                                    widgets::draw_focus_ring(
                                        ui.painter(),
                                        resp.rect,
                                        self.theme.control_radius,
                                        &self.theme,
                                    );
                                }
                            }
                            widgets::finish_container_accessibility(ui, rg_id, ui.min_rect());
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
                        if combo.inner.is_none()
                            && combo.response.hovered()
                            && !component.choices.is_empty()
                        {
                            let scroll_y = ui.input(|i| i.smooth_scroll_delta.y);
                            let delta = if scroll_y < -0.5 {
                                1_isize
                            } else if scroll_y > 0.5 {
                                -1_isize
                            } else {
                                0_isize
                            };
                            if delta != 0 {
                                let cur = (0..component.choices.len())
                                    .find(|&idx| (choice_value(idx) - value).abs() < 1e-6)
                                    .unwrap_or(0);
                                let mut next = cur as isize + delta;
                                while next >= 0 && (next as usize) < component.choices.len() {
                                    let idx = next as usize;
                                    if !component.disabled_choices.contains(&idx) {
                                        value = choice_value(idx);
                                        break;
                                    }
                                    next += delta;
                                }
                            }
                        }
                        let combo_label = if component.label.is_empty() {
                            component.path.trim_start_matches('/')
                        } else {
                            component.label.as_str()
                        };
                        ui.ctx().accesskit_node_builder(combo.response.id, |b| {
                            b.set_role(egui::accesskit::Role::ComboBox);
                            b.set_label(combo_label.to_owned());
                            b.set_value(chosen.clone());
                            if !component.hint.is_empty() {
                                b.set_description(component.hint.clone());
                            }
                            b.add_action(egui::accesskit::Action::Focus);
                            b.add_action(egui::accesskit::Action::Click);
                        });
                        if combo.response.has_focus() {
                            widgets::draw_focus_ring(
                                ui.painter(),
                                combo.response.rect,
                                self.theme.control_radius,
                                &self.theme,
                            );
                        }
                        let rect = combo.response.rect;
                        self.control_geometry.push(serde_json::json!({"path":component.path,
                            "kind":"choice","rect":[rect.min.x,rect.min.y,rect.width(),rect.height()],
                            "value":value,"choices":component.choices,"choiceValues":component.choice_values}));
                    }
                } else if effective_widget == "value-cell" {
                    let rect = widgets_modern::draw_value_cell_themed(
                        ui,
                        component,
                        &parameter,
                        &mut value,
                        &self.theme,
                        group_pair,
                        active_surface,
                    );
                    self.control_geometry.push(serde_json::json!({
                        "path": component.path,
                        "kind": "value-cell",
                        "rect": [rect.min.x, rect.min.y, rect.width(), rect.height()],
                        "value": value
                    }));
                } else if effective_widget == "readout-field" {
                    let rect = widgets_modern::draw_readout_field_themed(
                        ui,
                        component,
                        &parameter,
                        &mut value,
                        &self.theme,
                        group_pair,
                        active_surface,
                    );
                    self.control_geometry.push(serde_json::json!({
                        "path": component.path,
                        "kind": "readout-field",
                        "rect": [rect.min.x, rect.min.y, rect.width(), rect.height()],
                        "value": value
                    }));
                } else if effective_widget == "numberbox" {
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
                } else if effective_widget == "fader" {
                    let rect = widgets_pro::draw_fader_themed(
                        ui,
                        component,
                        &parameter,
                        &mut value,
                        self.state.analysis.rms,
                        &self.theme,
                        group_pair,
                    );
                    self.control_geometry.push(serde_json::json!({
                        "path": component.path,
                        "kind": "fader",
                        "rect": [rect.min.x, rect.min.y, rect.width(), rect.height()],
                        "value": value
                    }));
                } else if effective_widget == "knob" || effective_widget == "encoder" {
                    let is_encoder = effective_widget == "encoder"
                        || component.mode.eq_ignore_ascii_case("encoder");
                    let rect = widgets::draw_knob_themed(
                        ui,
                        component,
                        &parameter,
                        &mut value,
                        &self.theme,
                    );
                    self.control_geometry.push(serde_json::json!({
                        "path": component.path,
                        "kind": if is_encoder { "encoder" } else { "knob" },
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
                        value = widgets::norm_to_value(t, parameter.min, parameter.max, &component.scale);
                        if parameter.discrete { value = value.round(); }
                    }
                    if response.double_clicked() {
                        value = parameter.default;
                    }
                    widgets::apply_slider_accessibility(
                        ui,
                        &response,
                        component,
                        &parameter,
                        &mut value,
                        egui::accesskit::Orientation::Horizontal,
                    );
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
                    let text_color =
                        color(&component.style.text, self.theme.contrast_ink(track_bg));
                    painter.rect_filled(rect, r, track_bg);
                    let t = widgets::value_to_norm(value, parameter.min, parameter.max, &component.scale);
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
                    let formatted = widgets::format_value(value, &parameter, &component.unit);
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
                    if response.has_focus() {
                        widgets::draw_focus_ring(painter, rect, r, &self.theme);
                    }
                    self.control_geometry.push(serde_json::json!({"path":component.path,
                        "rect":[rect.min.x,rect.min.y,rect.width(),rect.height()],"value":value}));
                }
                if value != parameter.value {
                    self.change(&component.path, value);
                }
            }
            _ => {}
        }));
        self.current_surface = prev_surface;
    }
}

impl ProjectView {
    /// One whole frame of the standard Manifold face: theme, background and
    /// scrolling body. Every host (eframe window, Wasm canvas, native plug-in
    /// view) calls this, so they all look the same.
    pub fn frame(&mut self, ui: &mut egui::Ui) {
        self.control_geometry.clear();
        self.web_slots.clear();
        self.repaint = Some(ui.ctx().clone());
        widgets::update_focus_modality(ui.ctx());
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

    #[test]
    fn compositional_tree_and_custom_theme_override_render_and_fire_midi_pads() {
        let theme = theme::Theme::from_json(&serde_json::json!({
            "base": "daylight-lab",
            "accent": "#ff5500",
            "cardRadius": 8.0,
            "palette": { "cyan": "#0099aa" }
        }));
        assert!(theme.light);
        assert_eq!(theme.accent, Color32::from_rgb(0xff, 0x55, 0x00));
        assert_eq!(theme.card_radius, 8.0);
        assert_eq!(
            theme.palette_pair("cyan").unwrap().colour,
            Color32::from_rgb(0x00, 0x99, 0xaa)
        );

        let context = egui::Context::default();
        let mut view = ProjectView::default();
        view.set_theme(theme);
        let snap = serde_json::json!({
            "revision": 1,
            "parameters": [
                { "path": "/gain", "min": -48.0, "max": 6.0, "value": -6.0, "default": -6.0 },
                { "path": "/az", "min": -180.0, "max": 180.0, "value": 25.0, "default": 0.0 },
                { "path": "/dist", "min": 0.5, "max": 10.0, "value": 2.5, "default": 2.5 }
            ],
            "components": [
                {
                    "id": "g1",
                    "type": "group",
                    "label": "Console",
                    "span": "full",
                    "style": { "border": "#334455", "radius": 6.0 },
                    "children": [
                        {
                            "id": "r1",
                            "type": "row",
                            "children": [
                                { "id": "f1", "type": "parameter", "path": "/gain", "widget": "fader", "label": "OUT" },
                                { "id": "e1", "type": "parameter", "path": "/gain", "widget": "knob", "mode": "encoder", "label": "ROTARY" },
                                { "id": "sp1", "type": "spatial-panner", "label": "FOA", "azimuthPath": "/az", "distancePath": "/dist" },
                                { "id": "vs1", "type": "vectorscope", "label": "STEREO" }
                            ]
                        },
                        {
                            "id": "t1",
                            "type": "tabs",
                            "defaultTab": "chords",
                            "tabs": [
                                {
                                    "id": "chords",
                                    "label": "Chord Pads",
                                    "children": [
                                        {
                                            "id": "pad0",
                                            "type": "button",
                                            "label": "Cm9",
                                            "sublabel": "i",
                                            "badge": "Q",
                                            "palette": "cyan",
                                            "notes": [48, 51, 55, 58, 62],
                                            "height": 56
                                        }
                                    ]
                                }
                            ]
                        }
                    ]
                }
            ]
        });
        view.receive(&snap.to_string()).unwrap();
        let mut output = context.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, Vec2::new(820., 640.))),
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| view.frame(ui));
            },
        );
        output.textures_delta.clear();
        assert!(view.control_geometry.iter().any(|g| g["kind"] == "fader"));
        assert!(view.control_geometry.iter().any(|g| g["kind"] == "encoder"));
        assert!(
            view.control_geometry
                .iter()
                .any(|g| g["kind"] == "spatial-panner")
        );
        assert!(
            view.control_geometry
                .iter()
                .any(|g| g["kind"] == "vectorscope")
        );
        assert!(
            view.control_geometry
                .iter()
                .any(|g| g["kind"] == "button" && g["id"] == "pad0")
        );
    }

    #[test]
    fn slider_arrow_keys_keep_focus_and_expose_orientation() {
        let context = egui::Context::default();
        context.enable_accesskit();
        let mut view = ProjectView::default();
        let snap = serde_json::json!({
            "revision": 1,
            "parameters": [
                { "path": "/drive", "min": 1.0, "max": 30.0, "value": 4.0, "default": 4.0 },
                { "path": "/out", "min": -48.0, "max": 6.0, "value": -6.0, "default": -6.0 }
            ],
            "components": [
                {
                    "id": "grp",
                    "type": "group",
                    "label": "Tone Controls",
                    "children": [
                        { "id": "drive", "type": "parameter", "path": "/drive", "label": "Drive" },
                        { "id": "out", "type": "parameter", "path": "/out", "widget": "fader", "label": "Output" }
                    ]
                }
            ]
        });
        view.receive(&snap.to_string()).unwrap();

        let run_frame = |events: Vec<egui::Event>, view: &mut ProjectView| {
            let mut out = context.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, Vec2::new(640., 400.))),
                    focused: true,
                    events,
                    ..Default::default()
                },
                |ui| {
                    egui::CentralPanel::default().show(ui, |ui| view.frame(ui));
                },
            );
            out.textures_delta.clear();
            out
        };

        // Frame 1: discover Drive & Output AccessKit nodes and verify explicit orientation.
        let out1 = run_frame(vec![], &mut view);
        let update1 = out1
            .platform_output
            .accesskit_update
            .expect("accesskit update");
        let drive_node = update1
            .nodes
            .iter()
            .find(|(_, n)| n.label() == Some("Drive") && n.role() == egui::accesskit::Role::Slider)
            .expect("Drive slider node");
        assert_eq!(
            drive_node.1.orientation(),
            Some(egui::accesskit::Orientation::Horizontal)
        );
        let fader_node = update1
            .nodes
            .iter()
            .find(|(_, n)| n.label() == Some("Output") && n.role() == egui::accesskit::Role::Slider)
            .expect("Output fader node");
        assert_eq!(
            fader_node.1.orientation(),
            Some(egui::accesskit::Orientation::Vertical)
        );

        let drive_ak_id = drive_node.0;

        // Frame 2: focus Drive via AccessKit Focus action so focus_lock_filter registers.
        let _ = run_frame(
            vec![egui::Event::AccessKitActionRequest(
                egui::accesskit::ActionRequest {
                    action: egui::accesskit::Action::Focus,
                    target_tree: egui::accesskit::TreeId::ROOT,
                    target_node: drive_ak_id,
                    data: None,
                },
            )],
            &mut view,
        );
        // Frame 3: let focused widget register its focus lock filter before ArrowUp.
        let out3 = run_frame(vec![], &mut view);
        assert_eq!(
            out3.platform_output
                .accesskit_update
                .as_ref()
                .map(|u| u.focus),
            Some(drive_ak_id)
        );

        // Frame 4: press ArrowUp — Drive must increment AND retain keyboard focus (never jump to toolbar above).
        let out4 = run_frame(
            vec![egui::Event::Key {
                key: egui::Key::ArrowUp,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            &mut view,
        );
        let update4 = out4
            .platform_output
            .accesskit_update
            .expect("update after ArrowUp");
        assert_eq!(
            update4.focus, drive_ak_id,
            "ArrowUp must not steal focus from slider"
        );
        let drive_after = update4
            .nodes
            .iter()
            .find(|(id, _)| *id == drive_ak_id)
            .expect("Drive node after ArrowUp")
            .1
            .numeric_value()
            .unwrap();
        assert!(
            drive_after > 4.0,
            "Drive should increment on ArrowUp, got {drive_after}"
        );

        // Frame 5: a second ArrowUp must keep incrementing Drive while keeping focus.
        let out5 = run_frame(
            vec![egui::Event::Key {
                key: egui::Key::ArrowUp,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            &mut view,
        );
        let update5 = out5
            .platform_output
            .accesskit_update
            .expect("update after 2nd ArrowUp");
        assert_eq!(update5.focus, drive_ak_id);
        let drive_after_2 = update5
            .nodes
            .iter()
            .find(|(id, _)| *id == drive_ak_id)
            .unwrap()
            .1
            .numeric_value()
            .unwrap();
        assert!(
            drive_after_2 > drive_after,
            "2nd ArrowUp should keep incrementing Drive"
        );
    }

    #[test]
    fn rich_widgets_keyboard_navigation_and_accesskit_metadata() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut view = ProjectView::default();
        let snapshot = serde_json::json!({
            "revision": 1,
            "parameters": [
                { "path": "/a", "min": 0.001, "max": 2.0, "value": 0.02, "default": 0.02 },
                { "path": "/d", "min": 0.001, "max": 2.0, "value": 0.25, "default": 0.25 },
                { "path": "/s", "min": 0.0, "max": 1.0, "value": 0.65, "default": 0.65 },
                { "path": "/r", "min": 0.005, "max": 4.0, "value": 0.6, "default": 0.6 },
                { "path": "/eq1_f", "min": 20.0, "max": 20000.0, "value": 200.0, "default": 200.0 },
                { "path": "/eq1_g", "min": -18.0, "max": 18.0, "value": 0.0, "default": 0.0 },
                { "path": "/st0", "min": 0.0, "max": 1.0, "value": 0.0, "default": 0.0, "discrete": true },
                { "path": "/st1", "min": 0.0, "max": 1.0, "value": 0.0, "default": 0.0, "discrete": true },
                { "path": "/bpm", "min": 40.0, "max": 240.0, "value": 120.0, "default": 120.0, "discrete": true }
            ],
            "components": [
                { "id": "bpm", "type": "parameter", "path": "/bpm", "label": "Tempo", "widget": "numberbox", "unit": "BPM" },
                { "id": "env", "type": "adsr", "label": "Amp Env", "attackPath": "/a", "decayPath": "/d", "sustainPath": "/s", "releasePath": "/r" },
                {
                    "id": "eq",
                    "type": "eq",
                    "label": "Master EQ",
                    "bands": [
                        { "label": "1", "freqPath": "/eq1_f", "gainPath": "/eq1_g", "type": "bell" }
                    ]
                },
                {
                    "id": "seq",
                    "type": "step-grid",
                    "label": "Drum Seq",
                    "steps": 4,
                    "rows": ["KD"],
                    "stepPaths": ["/st0", "/st1"]
                },
                {
                    "id": "chords",
                    "type": "chord-pads",
                    "label": "Chords",
                    "root": "C",
                    "scale": "natural-minor",
                    "chordSet": "dub-9ths",
                    "octave": 3
                }
            ]
        });
        view.receive(&snapshot.to_string()).unwrap();

        let run_frame = |events: Vec<egui::Event>, view: &mut ProjectView| {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        Pos2::ZERO,
                        Vec2::new(760.0, 900.0),
                    )),
                    focused: true,
                    events,
                    ..Default::default()
                },
                |ui| {
                    egui::CentralPanel::default().show(ui, |ui| view.frame(ui));
                },
            );
            out.textures_delta.clear();
            out
        };
        let key_press = |key: egui::Key| egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        let focus_ak = |id: egui::accesskit::NodeId| {
            egui::Event::AccessKitActionRequest(egui::accesskit::ActionRequest {
                action: egui::accesskit::Action::Focus,
                target_tree: egui::accesskit::TreeId::ROOT,
                target_node: id,
                data: None,
            })
        };

        let out1 = run_frame(vec![], &mut view);
        let up1 = out1.platform_output.accesskit_update.expect("tree 1");
        let find_id = |name: &str| {
            up1.nodes
                .iter()
                .find(|(_, n)| n.label() == Some(name))
                .unwrap_or_else(|| panic!("missing AccessKit node {name}"))
                .0
        };

        // 1. NumberBox direct keyboard entry: focus Tempo -> type "145" -> Enter
        let bpm_id = find_id("Tempo");
        let _ = run_frame(vec![focus_ak(bpm_id)], &mut view);
        let _ = run_frame(vec![egui::Event::Text("145".into())], &mut view);
        let _ = run_frame(vec![key_press(egui::Key::Enter)], &mut view);
        assert!(
            view.commands
                .iter()
                .any(|c| c["path"] == "/bpm" && c["value"] == 145.0),
            "NumberBox typing + Enter should set /bpm = 145, got {:?}",
            view.commands
        );
        view.commands.clear();

        // 2. ADSR keyboard edit: focus Amp Env -> ArrowUp increments Attack
        let env_id = find_id("Amp Env");
        let _ = run_frame(vec![focus_ak(env_id)], &mut view);
        let _ = run_frame(vec![], &mut view);
        let _ = run_frame(vec![key_press(egui::Key::ArrowUp)], &mut view);
        assert!(
            view.commands
                .iter()
                .any(|c| c["path"] == "/a" && c["value"].as_f64().unwrap_or(0.0) > 0.02),
            "ADSR ArrowUp should increment Attack /a, got {:?}",
            view.commands
        );
        view.commands.clear();

        // 3. EQ keyboard edit: focus Master EQ -> ArrowUp boosts band 1 gain
        let eq_id = find_id("Master EQ");
        let _ = run_frame(vec![focus_ak(eq_id)], &mut view);
        let _ = run_frame(vec![], &mut view);
        let _ = run_frame(vec![key_press(egui::Key::ArrowUp)], &mut view);
        assert!(
            view.commands
                .iter()
                .any(|c| c["path"] == "/eq1_g" && c["value"].as_f64().unwrap_or(0.0) > 0.0),
            "EQ ArrowUp should boost band 1 gain, got {:?}",
            view.commands
        );
        view.commands.clear();

        // 4. Step Grid keyboard toggle: focus Drum Seq -> ArrowRight -> Space toggles step 2 (/st1)
        let seq_id = find_id("Drum Seq");
        let _ = run_frame(vec![focus_ak(seq_id)], &mut view);
        let _ = run_frame(vec![], &mut view);
        let _ = run_frame(vec![key_press(egui::Key::ArrowRight)], &mut view);
        let _ = run_frame(vec![key_press(egui::Key::Space)], &mut view);
        assert!(
            view.commands
                .iter()
                .any(|c| c["path"] == "/st1" && c["value"] == 1.0),
            "Step Grid ArrowRight + Space should toggle /st1 = 1.0, got {:?}",
            view.commands
        );
        view.commands.clear();

        // 5. Chord Pads keyboard trigger: focus Chords -> Space plays pad 1 notes
        let chords_id = find_id("Chords");
        let _ = run_frame(vec![focus_ak(chords_id)], &mut view);
        let _ = run_frame(vec![], &mut view);
        let _ = run_frame(vec![key_press(egui::Key::Space)], &mut view);
        assert!(
            view.commands
                .iter()
                .any(|c| c["operation"] == "event.send" && c["event"]["type"] == "note-on"),
            "Chord Pads Space should emit note-on events, got {:?}",
            view.commands
        );

        // 6. Slider quantization suppresses DAW f32 round-trip dust
        let drive_param = Parameter {
            path: "/drive".into(),
            min: 1.0,
            max: 30.0,
            value: 7.48,
            default: 4.0,
            discrete: false,
            ..Default::default()
        };
        assert_eq!(
            widgets::quantize_a11y_value(7.48, &drive_param),
            widgets::quantize_a11y_value(7.480000019073486, &drive_param)
        );
    }

    #[test]
    fn spatial_panner_centroid_and_extended_live_widgets_emit_real_edits() {
        let ctx = egui::Context::default();
        let mut view = ProjectView::default();
        let snapshot = serde_json::json!({
            "revision": 1,
            "parameters": [
                { "path": "/az", "min": -180.0, "max": 180.0, "value": 45.0, "default": 0.0 },
                { "path": "/dist", "min": 0.25, "max": 50.0, "value": 12.0, "default": 1.0 },
                { "path": "/morph", "min": 0.0, "max": 1.0, "value": 0.25, "default": 0.25 },
                { "path": "/mute1", "min": 0.0, "max": 1.0, "value": 0.0, "default": 0.0, "discrete": true },
                { "path": "/arm1", "min": 0.0, "max": 1.0, "value": 0.0, "default": 0.0, "discrete": true },
                { "path": "/seek", "min": 0.0, "max": 1.0, "value": 0.0, "default": 0.0 },
                { "path": "/steps", "min": 2.0, "max": 32.0, "value": 16.0, "default": 16.0, "discrete": true },
                { "path": "/pulses", "min": 1.0, "max": 32.0, "value": 5.0, "default": 5.0, "discrete": true },
                { "path": "/rot", "min": 0.0, "max": 31.0, "value": 0.0, "default": 0.0, "discrete": true },
                { "path": "/gpos", "min": 0.0, "max": 1.0, "value": 0.3, "default": 0.3 },
                { "path": "/gspray", "min": 0.0, "max": 1.0, "value": 0.2, "default": 0.2 },
                { "path": "/gsize", "min": 1.0, "max": 500.0, "value": 120.0, "default": 120.0 },
                { "path": "/thr", "min": -48.0, "max": 0.0, "value": -12.0, "default": -12.0 },
                { "path": "/ratio", "min": 1.0, "max": 20.0, "value": 4.0, "default": 4.0 }
            ],
            "analysis": {
                "waveform": [0.0, 0.5, -0.5, 0.8, -0.8, 0.4, -0.4, 0.0]
            },
            "components": [
                { "id": "pan", "type": "spatial-panner", "azimuthPath": "/az", "distancePath": "/dist", "height": 160 },
                { "id": "wt", "type": "wavetable", "morphPath": "/morph", "height": 110 },
                {
                    "id": "tl",
                    "type": "timeline",
                    "seekPath": "/seek",
                    "height": 110,
                    "tracks": [
                        { "id": "t1", "name": "Layer 1", "mutePath": "/mute1", "armPath": "/arm1" }
                    ]
                },
                { "id": "wf", "type": "waveform", "seekPath": "/seek", "height": 72 },
                { "id": "euc", "type": "euclidean", "stepsPath": "/steps", "pulsesPath": "/pulses", "rotationPath": "/rot", "height": 120 },
                { "id": "gran", "type": "granular", "positionPath": "/gpos", "sprayPath": "/gspray", "sizePath": "/gsize", "height": 100 },
                { "id": "dyn", "type": "dynamics-history", "thresholdPath": "/thr", "ratioPath": "/ratio", "height": 90 }
            ]
        });
        view.receive(&snapshot.to_string()).unwrap();

        let run_frame = |events: Vec<egui::Event>, view: &mut ProjectView| {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        Pos2::ZERO,
                        Vec2::new(640.0, 1200.0),
                    )),
                    focused: true,
                    events,
                    ..Default::default()
                },
                |ui| {
                    egui::CentralPanel::default().show(ui, |ui| view.frame(ui));
                },
            );
            out.textures_delta.clear();
        };

        // Initial layout pass to capture exact widget geometry
        run_frame(vec![], &mut view);
        let geom_rect = |view: &ProjectView, id: &str| -> egui::Rect {
            let g = view
                .control_geometry
                .iter()
                .find(|g| g["id"] == id)
                .unwrap_or_else(|| panic!("missing geometry for {id}"));
            let r = g["rect"].as_array().unwrap();
            egui::Rect::from_min_size(
                Pos2::new(r[0].as_f64().unwrap() as f32, r[1].as_f64().unwrap() as f32),
                Vec2::new(r[2].as_f64().unwrap() as f32, r[3].as_f64().unwrap() as f32),
            )
        };
        let click_at = |pt: Pos2, view: &mut ProjectView| {
            view.commands.clear();
            run_frame(
                vec![
                    egui::Event::PointerMoved(pt),
                    egui::Event::PointerButton {
                        pos: pt,
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                view,
            );
            run_frame(
                vec![egui::Event::PointerButton {
                    pos: pt,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                }],
                view,
            );
        };

        // 1. Clicking exact centroid of FOA spatial-panner must reach distance.min (0.25) and azimuth 0.0
        let pan_r = geom_rect(&view, "pan");
        let pan_center = Pos2::new(
            pan_r.center().x,
            pan_r.top() + 20.0 + (pan_r.height() - 28.0) * 0.5,
        );
        click_at(pan_center, &mut view);
        let dist_cmd = view
            .commands
            .iter()
            .find(|c| c["path"] == "/dist")
            .expect("clicking spatial-panner center should emit /dist edit");
        assert!(
            (dist_cmd["value"].as_f64().unwrap() - 0.25).abs() < 1e-4,
            "spatial-panner centroid must reach dist.min=0.25, got {:?}",
            dist_cmd
        );
        let az_cmd = view
            .commands
            .iter()
            .find(|c| c["path"] == "/az")
            .expect("clicking spatial-panner center should emit /az edit");
        assert!(
            az_cmd["value"].as_f64().unwrap().abs() < 1e-4,
            "spatial-panner centroid must set azimuth=0, got {:?}",
            az_cmd
        );

        // 2. Clicking timeline Track 1 R (arm) button emits /arm1 = 1.0
        let tl_r = geom_rect(&view, "tl");
        let header_w = (tl_r.width() * 0.24).clamp(84.0, 132.0);
        let hdr_right = tl_r.left() + header_w;
        let arm_pt = Pos2::new(hdr_right - 13.0, tl_r.bottom() - 10.0);
        click_at(arm_pt, &mut view);
        assert!(
            view.commands
                .iter()
                .any(|c| c["path"] == "/arm1" && c["value"] == 1.0),
            "clicking timeline R button should toggle /arm1=1.0, got {:?}",
            view.commands
        );

        // 3. Clicking granular cloud updates /gpos
        let gran_r = geom_rect(&view, "gran");
        click_at(
            Pos2::new(gran_r.left() + gran_r.width() * 0.75, gran_r.center().y),
            &mut view,
        );
        assert!(
            view.commands
                .iter()
                .any(|c| c["path"] == "/gpos" && c["value"].as_f64().unwrap() > 0.65),
            "clicking granular view should emit /gpos edit, got {:?}",
            view.commands
        );

        // 4. Clicking wavetable updates /morph
        let wt_r = geom_rect(&view, "wt");
        click_at(
            Pos2::new(wt_r.left() + wt_r.width() * 0.8, wt_r.center().y),
            &mut view,
        );
        assert!(
            view.commands
                .iter()
                .any(|c| c["path"] == "/morph" && c["value"].as_f64().unwrap() > 0.7),
            "clicking wavetable view should emit /morph edit, got {:?}",
            view.commands
        );

        // 5. Clicking euclidean ring step updates /rot
        let euc_r = geom_rect(&view, "euc");
        let euc_right = Pos2::new(euc_r.center().x + 28.0, euc_r.center().y + 6.0);
        click_at(euc_right, &mut view);
        assert!(
            view.commands
                .iter()
                .any(|c| c["path"] == "/rot" && c["value"].as_f64().unwrap() >= 3.0),
            "clicking euclidean ring should emit /rot edit, got {:?}",
            view.commands
        );

        // 6. Dynamics history rendered cleanly with real geometry (no fake placeholder crash)
        let dyn_r = geom_rect(&view, "dyn");
        assert!(dyn_r.width() > 100.0 && dyn_r.height() >= 76.0);
    }

    #[test]
    fn pc066_theme_surface_tokens_and_modern_widgets_render_with_geometry() {
        // 1. Verify v0.2.55..v0.2.62 surface/well/disabled/palette_text contrast tokens
        // across dark and light-panel/dark-well themes (mpc-cream, arrakis-sand).
        for id in [
            theme::ThemeId::ManifoldSlate,
            theme::ThemeId::MpcCream,
            theme::ThemeId::ArrakisSand,
            theme::ThemeId::DaylightLab,
        ] {
            let t = theme::Theme::preset(id);
            let panel_cr = theme::contrast_ratio(t.ink_disabled(), t.panel);
            assert!(
                panel_cr >= 3.1,
                "{:?} ink_disabled contrast on panel should be >= 3.1, got {panel_cr}",
                id
            );
            let well_cr = theme::contrast_ratio(t.well_ink_disabled(), t.well);
            assert!(
                well_cr >= 3.1,
                "{:?} well_ink_disabled contrast on well should be >= 3.1, got {well_cr}",
                id
            );
            let cyan_panel = t.palette_text(t.palette.cyan.colour, theme::SurfaceContext::Panel);
            assert!(
                theme::contrast_ratio(cyan_panel, t.panel) >= 4.5,
                "{:?} palette_text(cyan, Panel) must be >= 4.5:1",
                id
            );
            let cyan_well = t.palette_text(t.palette.cyan.colour, theme::SurfaceContext::Well);
            assert!(
                theme::contrast_ratio(cyan_well, t.well) >= 4.5,
                "{:?} palette_text(cyan, Well) must be >= 4.5:1",
                id
            );
        }
        let mpc = theme::Theme::preset(theme::ThemeId::MpcCream);
        assert!(theme::is_light_color(mpc.panel));
        assert!(!theme::is_light_color(mpc.well));
        let well_ctx = theme::SurfaceContext::Well.resolve(&mpc);
        assert!(theme::is_light_color(well_ctx.text));
        assert!(!theme::is_light_color(well_ctx.control));

        // 2. Render all PC-066 widgets: value-cell, step-selector, readout-field,
        // scroll-region, tabs, quality-badge, network-status, curve, and 360° encoder.
        let ctx = egui::Context::default();
        let mut view = ProjectView::default();
        view.set_theme(mpc);
        let snap = serde_json::json!({
            "revision": 1,
            "quality": { "mode": "auto", "effectiveTier": "studio", "offline": false },
            "network": { "active": true, "oscPort": 9000, "oscQueryUrl": "http://127.0.0.1:9001", "linkPeers": 2 },
            "parameters": [
                { "path": "/freq", "min": 20.0, "max": 20000.0, "value": 1200.0, "default": 1200.0 },
                { "path": "/mode", "min": 0.0, "max": 2.0, "value": 0.0, "default": 0.0, "discrete": true },
                { "path": "/gain", "min": -48.0, "max": 6.0, "value": -6.0, "default": 0.0 },
                { "path": "/drive", "min": 0.0, "max": 1.0, "value": 0.5, "default": 0.45 },
                { "path": "/sym", "min": 0.0, "max": 1.0, "value": 0.5, "default": 0.5 },
                { "path": "/phase", "min": 0.0, "max": 360.0, "value": 90.0, "default": 0.0 }
            ],
            "components": [
                {
                    "id": "hdr",
                    "type": "row",
                    "children": [
                        { "id": "qbadge", "type": "quality-badge", "label": "DSP" },
                        { "id": "netstat", "type": "network-status", "label": "NET" }
                    ]
                },
                {
                    "id": "tabs1",
                    "type": "tabs",
                    "defaultTab": "main",
                    "tabs": [
                        {
                            "id": "main",
                            "label": "Main",
                            "children": [
                                {
                                    "id": "scroll1",
                                    "type": "scroll-region",
                                    "maxHeight": 320.0,
                                    "children": [
                                        { "id": "vc", "type": "parameter", "path": "/freq", "widget": "value-cell", "label": "Freq", "unit": "Hz", "surface": "well" },
                                        { "id": "ss", "type": "parameter", "path": "/mode", "widget": "step-selector", "label": "Mode", "choices": ["LP", "BP", "HP"], "wrap": true },
                                        { "id": "rf", "type": "parameter", "path": "/gain", "widget": "readout-field", "label": "Gain", "unit": "dB" },
                                        { "id": "enc", "type": "parameter", "path": "/phase", "widget": "knob", "mode": "encoder", "wrap": true, "detents": 16, "label": "Phase", "unit": "deg" },
                                        { "id": "crv", "type": "curve", "label": "SHAPER", "drivePath": "/drive", "symmetryPath": "/sym", "height": 96.0 }
                                    ]
                                }
                            ]
                        },
                        {
                            "id": "alt",
                            "label": "Alt",
                            "children": [
                                { "id": "alt_lbl", "type": "label", "label": "Secondary Pane" }
                            ]
                        }
                    ]
                }
            ]
        });
        view.receive(&snap.to_string()).unwrap();

        let run_frame = |events: Vec<egui::Event>, view: &mut ProjectView| {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        Pos2::ZERO,
                        Vec2::new(760.0, 720.0),
                    )),
                    focused: true,
                    events,
                    ..Default::default()
                },
                |ui| {
                    egui::CentralPanel::default().show(ui, |ui| view.frame(ui));
                },
            );
            out.textures_delta.clear();
        };

        run_frame(vec![], &mut view);

        for kind in [
            "quality-badge",
            "network-status",
            "tabs",
            "scroll-region",
            "value-cell",
            "step-selector",
            "readout-field",
            "encoder",
            "curve",
        ] {
            let entry = view
                .control_geometry
                .iter()
                .find(|g| g["kind"] == kind)
                .unwrap_or_else(|| panic!("missing control_geometry for kind={kind}"));
            let r = &entry["rect"];
            assert!(
                r[2].as_f64().unwrap() > 10.0 && r[3].as_f64().unwrap() > 10.0,
                "zero-size rect for kind={kind}: {r}"
            );
        }

        // Clicking quality-badge emits `quality.setMode` cycling auto -> studio
        let q_rect = view
            .control_geometry
            .iter()
            .find(|g| g["kind"] == "quality-badge")
            .unwrap()["rect"]
            .clone();
        let q_center = Pos2::new(
            q_rect[0].as_f64().unwrap() as f32 + q_rect[2].as_f64().unwrap() as f32 * 0.5,
            q_rect[1].as_f64().unwrap() as f32 + q_rect[3].as_f64().unwrap() as f32 * 0.5,
        );
        run_frame(press(q_center, true), &mut view);
        run_frame(press(q_center, false), &mut view);
        assert!(
            view.commands
                .iter()
                .any(|c| c["operation"] == "quality.setMode" && c["mode"] == "studio"),
            "clicking quality-badge should emit quality.setMode=studio, got {:?}",
            view.commands
        );

        // Clicking right arrow on step-selector steps choice 0 -> 1
        let ss_rect = view
            .control_geometry
            .iter()
            .find(|g| g["kind"] == "step-selector")
            .unwrap()["rect"]
            .clone();
        let ss_right = Pos2::new(
            ss_rect[0].as_f64().unwrap() as f32 + ss_rect[2].as_f64().unwrap() as f32 - 8.0,
            ss_rect[1].as_f64().unwrap() as f32 + ss_rect[3].as_f64().unwrap() as f32 * 0.5,
        );
        run_frame(press(ss_right, true), &mut view);
        run_frame(press(ss_right, false), &mut view);
        assert!(
            view.commands
                .iter()
                .any(|c| c["path"] == "/mode" && c["value"] == 1.0),
            "clicking step-selector next should set /mode=1.0, got {:?}",
            view.commands
        );
    }

    #[test]
    fn pc066_manifold_canvas_executes_all_ops_and_web_slot_emits_bounded_rect() {
        let ctx = egui::Context::default();
        let mut view = ProjectView::default();
        view.set_theme(theme::Theme::preset(theme::ThemeId::ArrakisSand));

        let snap = serde_json::json!({
            "revision": 1,
            "parameters": [],
            "components": [
                {
                    "id": "plot",
                    "type": "canvas",
                    "label": "Transfer Plot",
                    "height": 150.0,
                    "palette": "cyan",
                    "commands": [
                        { "op": "clear", "color": "well" },
                        { "op": "grid", "x": 8, "y": 8, "w": 300, "h": 134, "cols": 4, "rows": 4, "stroke": "grid" },
                        { "op": "rect", "x": 12, "y": 12, "w": 64, "h": 32, "fill": "wellControl", "stroke": "wellBorder", "radius": 4, "strokeWidth": 1.2 },
                        { "op": "circle", "cx": 140, "cy": 75, "r": 18, "fill": "palette:amber", "stroke": "#ffffff80", "strokeWidth": 1.5 },
                        { "op": "line", "x1": 10, "y1": 120, "x2": 300, "y2": 120, "stroke": "accent", "strokeWidth": 2.0 },
                        { "op": "polyline", "points": [[16, 110], [90, 50], [180, 95], [280, 32]], "stroke": "palette:cyan", "fill": "#22d3ee33", "closed": true, "strokeWidth": 1.8 },
                        {
                            "op": "path",
                            "cmds": [
                                { "t": "M", "x": 20, "y": 115 },
                                { "t": "L", "x": 60, "y": 90 },
                                { "t": "Q", "cpx": 130, "cpy": 20, "x": 200, "y": 80 },
                                { "t": "C", "cp1x": 220, "cp1y": 100, "cp2x": 250, "cp2y": 30, "x": 290, "y": 60 },
                                { "t": "Z" }
                            ],
                            "fill": "#fbbf2428",
                            "stroke": "wellAccent",
                            "strokeWidth": 1.5
                        },
                        { "op": "clip", "x": 10, "y": 10, "w": 280, "h": 120 },
                        { "op": "text", "x": 18, "y": 18, "text": "ARRAKIS", "color": "wellText", "size": 11, "mono": true },
                        { "op": "tag", "x": 280, "y": 16, "text": "-3.2 dB", "bg": "well", "color": "palette:cyan", "border": "wellBorder", "align": "right" },
                        { "op": "unclip" }
                    ]
                },
                {
                    "id": "viz-slot",
                    "type": "web-slot",
                    "url": "https://manifold.local/visualizer",
                    "height": 180.0,
                    "fallbackLabel": "WebGL Visualizer"
                }
            ]
        });
        view.receive(&snap.to_string()).unwrap();

        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    Pos2::ZERO,
                    Vec2::new(680.0, 520.0),
                )),
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| view.frame(ui));
            },
        );
        out.textures_delta.clear();
        assert!(
            !out.shapes.is_empty(),
            "ManifoldCanvas should emit egui shapes"
        );

        let canvas_geom = view
            .control_geometry
            .iter()
            .find(|g| g["kind"] == "canvas" && g["id"] == "plot")
            .expect("canvas control_geometry");
        assert!((canvas_geom["rect"][3].as_f64().unwrap() - 150.0).abs() < 1.0);

        let slot_geom = view
            .control_geometry
            .iter()
            .find(|g| g["kind"] == "web-slot" && g["id"] == "viz-slot")
            .expect("web-slot control_geometry");
        assert_eq!(slot_geom["url"], "https://manifold.local/visualizer");
        assert!((slot_geom["rect"][3].as_f64().unwrap() - 180.0).abs() < 1.0);

        assert_eq!(view.web_slots().len(), 1);
        assert_eq!(view.web_slots()[0].id, "viz-slot");
        assert_eq!(view.web_slots()[0].url, "https://manifold.local/visualizer");
        assert!((view.web_slots()[0].rect[3] - 180.0).abs() < 1.0);
    }

    #[test]
    fn looper_widgets_donut_renders_and_scrubs_playhead() {
        let context = egui::Context::default();
        let theme = theme::Theme::from_name("manifold-slate");
        let peaks = [0.2, 0.7, 0.5, 0.9, 0.4, 0.8, 0.3, 0.6];
        let mut drawn_rect = egui::Rect::NOTHING;
        let mut output = context.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    Pos2::ZERO,
                    Vec2::new(200.0, 200.0),
                )),
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    let spec = widgets_looper::LoopDonutSpec {
                        label: "LOOP 1",
                        playhead: 0.25,
                        peaks: &peaks,
                        state: widgets_looper::LoopDonutState::Recording,
                        size: 88.0,
                        accent: None,
                    };
                    let (rect, seek) = widgets_looper::draw_loop_donut(ui, &spec, &theme);
                    drawn_rect = rect;
                    assert!(seek.is_none());
                });
            },
        );
        output.textures_delta.clear();
        assert!((drawn_rect.width() - 88.0).abs() < 1.0);
        assert!((drawn_rect.height() - 88.0).abs() < 1.0);

        // Click at 3 o'clock on the ring (east of center) -> playhead ~ 0.25
        let east_pt = Pos2::new(drawn_rect.center().x + 30.0, drawn_rect.center().y);
        let mut scrubbed = None;
        let mut output2 = context.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    Pos2::ZERO,
                    Vec2::new(200.0, 200.0),
                )),
                events: vec![
                    egui::Event::PointerMoved(east_pt),
                    egui::Event::PointerButton {
                        pos: east_pt,
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: egui::Modifiers::NONE,
                    },
                    egui::Event::PointerButton {
                        pos: east_pt,
                        button: egui::PointerButton::Primary,
                        pressed: false,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    let spec = widgets_looper::LoopDonutSpec {
                        label: "LOOP 1",
                        playhead: 0.0,
                        peaks: &peaks,
                        state: widgets_looper::LoopDonutState::Playing,
                        size: 88.0,
                        accent: None,
                    };
                    let (_rect, seek) = widgets_looper::draw_loop_donut(ui, &spec, &theme);
                    scrubbed = seek;
                });
            },
        );
        output2.textures_delta.clear();
        let ph = scrubbed.expect("clicking loop donut ring should emit scrubbed playhead");
        assert!(
            (ph - 0.25).abs() < 0.05,
            "expected ~0.25 at 3 o'clock, got {ph}"
        );
    }

    #[test]
    fn focus_ring_modality_is_keyboard_only_never_mouse_or_touch() {
        let context = egui::Context::default();
        assert!(
            !widgets::is_keyboard_focus_visible(&context),
            "focus rings must default OFF before keyboard navigation"
        );

        let mut out = context.run_ui(
            egui::RawInput {
                events: vec![egui::Event::Key {
                    key: egui::Key::Tab,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }],
                ..Default::default()
            },
            |ui| widgets::update_focus_modality(ui.ctx()),
        );
        out.textures_delta.clear();
        assert!(widgets::is_keyboard_focus_visible(&context));

        let mut out = context.run_ui(
            egui::RawInput {
                events: vec![egui::Event::PointerButton {
                    pos: Pos2::new(20.0, 20.0),
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                }],
                ..Default::default()
            },
            |ui| widgets::update_focus_modality(ui.ctx()),
        );
        out.textures_delta.clear();
        assert!(!widgets::is_keyboard_focus_visible(&context));

        let mut out = context.run_ui(
            egui::RawInput {
                events: vec![egui::Event::Key {
                    key: egui::Key::ArrowRight,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }],
                ..Default::default()
            },
            |ui| widgets::update_focus_modality(ui.ctx()),
        );
        out.textures_delta.clear();
        assert!(widgets::is_keyboard_focus_visible(&context));

        let mut out = context.run_ui(
            egui::RawInput {
                events: vec![egui::Event::Touch {
                    device_id: egui::TouchDeviceId(1),
                    id: egui::TouchId(1),
                    phase: egui::TouchPhase::Start,
                    pos: Pos2::new(30.0, 30.0),
                    force: None,
                }],
                ..Default::default()
            },
            |ui| widgets::update_focus_modality(ui.ctx()),
        );
        out.textures_delta.clear();
        assert!(!widgets::is_keyboard_focus_visible(&context));
    }
}
