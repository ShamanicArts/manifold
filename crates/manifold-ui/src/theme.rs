//! Unified Manifold ThemeTokens for native `egui` plug-in faces.
//! Preset tokens, palette pairs, aliases, and layout metrics are generated from
//! `packages/manifold/ui-spec.json` (`spec_generated.rs`) so Web and Native stay 1:1.

use egui::Color32;

pub use crate::spec_generated::ThemeId;
use crate::spec_generated::{canonical_palette_name, theme_preset};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToggleStyle {
    Led,
    Switch,
    Fill,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrackStyle {
    Tinted,
    Recessed,
    Grooved,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PalettePair {
    pub colour: Color32,
    pub bg: Color32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Palette {
    pub blue: PalettePair,
    pub cyan: PalettePair,
    pub violet: PalettePair,
    pub pink: PalettePair,
    pub amber: PalettePair,
    pub green: PalettePair,
    pub red: PalettePair,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Theme {
    pub id: ThemeId,
    pub light: bool,
    pub canvas: Color32,
    pub panel: Color32,
    pub panel_alt: Color32,
    pub elevated: Color32,
    pub well: Color32,
    pub control: Color32,
    pub control_hover: Color32,
    pub control_active: Color32,
    pub border: Color32,
    pub border_subtle: Color32,
    pub border_strong: Color32,
    pub grid: Color32,
    pub text: Color32,
    pub text_muted: Color32,
    pub text_dim: Color32,
    pub well_text: Color32,
    pub well_text_muted: Color32,
    pub ink_inverse: Color32,
    pub accent: Color32,
    pub accent_alt: Color32,
    pub accent_ink: Color32,
    pub accent_text: Color32,
    pub well_accent: Color32,
    pub live: Color32,
    pub warn: Color32,
    pub err: Color32,
    pub glow: f32,
    pub meter_low: Color32,
    pub meter_mid: Color32,
    pub meter_hot: Color32,
    pub band_low: Color32,
    pub band_mid: Color32,
    pub band_high: Color32,
    pub card_radius: f32,
    pub control_radius: f32,
    pub well_radius: f32,
    pub card_pad: f32,
    pub control_gap: f32,
    pub control_height: f32,
    pub gutter: f32,
    pub track_style: TrackStyle,
    pub toggle_style: ToggleStyle,
    pub palette: Palette,
}

pub fn relative_luminance(c: Color32) -> f32 {
    let lin = |ch: u8| {
        let s = f32::from(ch) / 255.0;
        if s <= 0.03928 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(c.r()) + 0.7152 * lin(c.g()) + 0.0722 * lin(c.b())
}

pub fn is_light_color(c: Color32) -> bool {
    relative_luminance(c) > 0.32
}

impl Default for Theme {
    fn default() -> Self {
        Self::preset(ThemeId::ManifoldSlate)
    }
}

pub fn parse_hex_color(value: &str) -> Option<Color32> {
    let s = value.trim().strip_prefix('#')?;
    if s.len() == 3 {
        let r = u8::from_str_radix(&s[0..1], 16).ok()? * 17;
        let g = u8::from_str_radix(&s[1..2], 16).ok()? * 17;
        let b = u8::from_str_radix(&s[2..3], 16).ok()? * 17;
        return Some(Color32::from_rgb(r, g, b));
    }
    if s.len() == 6 {
        let rgb = u32::from_str_radix(s, 16).ok()?;
        return Some(Color32::from_rgb(
            ((rgb >> 16) & 0xff) as u8,
            ((rgb >> 8) & 0xff) as u8,
            (rgb & 0xff) as u8,
        ));
    }
    None
}

impl Theme {
    pub fn preset(id: ThemeId) -> Self {
        theme_preset(id)
    }

    pub fn palette_pair(&self, key: &str) -> Option<PalettePair> {
        let k = key.trim().to_ascii_lowercase();
        if k.is_empty() {
            return None;
        }
        match canonical_palette_name(&k) {
            "blue" => Some(self.palette.blue),
            "cyan" => Some(self.palette.cyan),
            "violet" => Some(self.palette.violet),
            "pink" => Some(self.palette.pink),
            "amber" => Some(self.palette.amber),
            "green" => Some(self.palette.green),
            "red" => Some(self.palette.red),
            _ => parse_hex_color(&k).map(|colour| PalettePair {
                colour,
                bg: self.well,
            }),
        }
    }

    pub fn group_palette(&self, index: usize) -> PalettePair {
        match index % 7 {
            0 => self.palette.cyan,
            1 => self.palette.amber,
            2 => self.palette.violet,
            3 => self.palette.green,
            4 => self.palette.pink,
            5 => self.palette.blue,
            _ => self.palette.red,
        }
    }

    pub fn contrast_ink(&self, bg: Color32) -> Color32 {
        if is_light_color(bg) {
            if is_light_color(self.text) {
                Color32::from_rgb(20, 23, 28)
            } else {
                self.text
            }
        } else if is_light_color(self.well_text) {
            self.well_text
        } else {
            Color32::from_rgb(242, 245, 250)
        }
    }

    pub fn from_name(name: &str) -> Self {
        Self::preset(ThemeId::from_name(name))
    }

    /// Resolve a theme from either a preset string (`"daylight-lab"`) or a
    /// custom token override object (`{ base, canvas, panel, accent, radii, palette, ... }`),
    /// matching `createTheme()` in `@shamanicarts/manifold-ui-web/theme.js` 1:1.
    pub fn from_json(value: &serde_json::Value) -> Self {
        if let Some(name) = value.as_str() {
            return Self::from_name(name);
        }
        let Some(obj) = value.as_object() else {
            return Self::default();
        };
        let base_name = obj
            .get("base")
            .or_else(|| obj.get("id"))
            .and_then(|v| v.as_str())
            .unwrap_or("manifold-slate");
        let mut t = Self::from_name(base_name);

        if let Some(mode) = obj.get("mode").and_then(|v| v.as_str()) {
            t.light = mode.eq_ignore_ascii_case("light");
        } else if let Some(light) = obj.get("light").and_then(|v| v.as_bool()) {
            t.light = light;
        }

        let pick_color = |root: &serde_json::Map<String, serde_json::Value>,
                          nested: Option<&str>,
                          key: &str|
         -> Option<Color32> {
            let nested_val = nested
                .and_then(|n| root.get(n))
                .and_then(|v| v.as_object())
                .and_then(|m| m.get(key))
                .and_then(|v| v.as_str())
                .and_then(parse_hex_color);
            nested_val.or_else(|| {
                root.get(key)
                    .and_then(|v| v.as_str())
                    .and_then(parse_hex_color)
            })
        };

        if let Some(c) = pick_color(obj, Some("surfaces"), "canvas") {
            t.canvas = c;
        }
        if let Some(c) = pick_color(obj, Some("surfaces"), "panel") {
            t.panel = c;
        }
        if let Some(c) = pick_color(obj, Some("surfaces"), "panelAlt") {
            t.panel_alt = c;
        }
        if let Some(c) = pick_color(obj, Some("surfaces"), "elevated") {
            t.elevated = c;
        }
        let mut well_overridden = false;
        if let Some(c) = pick_color(obj, Some("surfaces"), "well") {
            t.well = c;
            well_overridden = true;
        }
        if let Some(c) = pick_color(obj, Some("surfaces"), "control") {
            t.control = c;
        }
        if let Some(c) = pick_color(obj, Some("surfaces"), "controlHover") {
            t.control_hover = c;
        }
        if let Some(c) = pick_color(obj, Some("surfaces"), "controlActive") {
            t.control_active = c;
        }
        if let Some(c) = pick_color(obj, Some("surfaces"), "border") {
            t.border = c;
        }
        if let Some(c) = pick_color(obj, Some("surfaces"), "borderSubtle") {
            t.border_subtle = c;
        }
        if let Some(c) = pick_color(obj, Some("surfaces"), "borderStrong") {
            t.border_strong = c;
        }
        if let Some(c) = pick_color(obj, Some("surfaces"), "grid") {
            t.grid = c;
        }
        if let Some(c) = pick_color(obj, Some("ink"), "text") {
            t.text = c;
        }
        if let Some(c) =
            pick_color(obj, Some("ink"), "muted").or_else(|| pick_color(obj, None, "textMuted"))
        {
            t.text_muted = c;
        }
        if let Some(c) =
            pick_color(obj, Some("ink"), "dim").or_else(|| pick_color(obj, None, "textDim"))
        {
            t.text_dim = c;
        }
        if let Some(c) = pick_color(obj, Some("ink"), "wellText") {
            t.well_text = c;
        } else if well_overridden {
            let well_light = is_light_color(t.well);
            let panel_light = is_light_color(t.panel);
            t.well_text = if well_light == panel_light {
                t.text
            } else if well_light {
                Color32::from_rgb(20, 23, 28)
            } else {
                Color32::from_rgb(238, 243, 248)
            };
        }
        if let Some(c) = pick_color(obj, Some("ink"), "wellMuted") {
            t.well_text_muted = c;
        } else if well_overridden {
            let well_light = is_light_color(t.well);
            let panel_light = is_light_color(t.panel);
            t.well_text_muted = if well_light == panel_light {
                t.text_muted
            } else if well_light {
                Color32::from_rgb(74, 80, 92)
            } else {
                Color32::from_rgb(164, 181, 196)
            };
        }
        if let Some(c) =
            pick_color(obj, Some("ink"), "inverse").or_else(|| pick_color(obj, None, "inkInverse"))
        {
            t.ink_inverse = c;
        }
        if let Some(c) = pick_color(obj, Some("ink"), "accentInk") {
            t.accent_ink = c;
        }
        if let Some(c) = pick_color(obj, Some("ink"), "accentText") {
            t.accent_text = c;
        }
        if let Some(c) = pick_color(obj, Some("ink"), "wellAccent") {
            t.well_accent = c;
        }
        if let Some(c) = pick_color(obj, None, "accent") {
            t.accent = c;
        }
        if let Some(c) = pick_color(obj, None, "accentAlt") {
            t.accent_alt = c;
        }
        if let Some(c) = pick_color(obj, Some("status"), "live") {
            t.live = c;
        }
        if let Some(c) = pick_color(obj, Some("status"), "warn") {
            t.warn = c;
        }
        if let Some(c) = pick_color(obj, Some("status"), "err") {
            t.err = c;
        }
        if let Some(g) = obj.get("glow").and_then(|v| v.as_f64()) {
            t.glow = g.clamp(0.0, 1.0) as f32;
        }
        if let Some(c) = pick_color(obj, Some("meter"), "low") {
            t.meter_low = c;
        }
        if let Some(c) = pick_color(obj, Some("meter"), "mid") {
            t.meter_mid = c;
        }
        if let Some(c) = pick_color(obj, Some("meter"), "hot") {
            t.meter_hot = c;
        }
        if let Some(c) = pick_color(obj, Some("bands"), "low") {
            t.band_low = c;
        }
        if let Some(c) = pick_color(obj, Some("bands"), "mid") {
            t.band_mid = c;
        }
        if let Some(c) = pick_color(obj, Some("bands"), "high") {
            t.band_high = c;
        }

        if let Some(r) = obj.get("radius").and_then(|v| v.as_f64()) {
            let r = r.clamp(0.0, 24.0) as f32;
            t.card_radius = r;
            t.control_radius = (r - 1.0).max(0.0);
            t.well_radius = (r - 1.0).max(0.0);
        }
        let pick_num = |nested: Option<&str>, key: &str, flat_key: &str| -> Option<f32> {
            nested
                .and_then(|n| obj.get(n))
                .and_then(|v| v.as_object())
                .and_then(|m| m.get(key))
                .and_then(|v| v.as_f64())
                .or_else(|| obj.get(flat_key).and_then(|v| v.as_f64()))
                .map(|v| v as f32)
        };
        if let Some(v) = pick_num(Some("radii"), "card", "cardRadius") {
            t.card_radius = v.clamp(0.0, 24.0);
        }
        if let Some(v) = pick_num(Some("radii"), "control", "controlRadius") {
            t.control_radius = v.clamp(0.0, 24.0);
        }
        if let Some(v) = pick_num(Some("radii"), "well", "wellRadius") {
            t.well_radius = v.clamp(0.0, 24.0);
        }
        if let Some(v) = pick_num(Some("spacing"), "gutter", "gutter") {
            t.gutter = v.clamp(0.0, 32.0);
        }
        if let Some(v) = pick_num(Some("spacing"), "cardPad", "cardPad") {
            t.card_pad = v.clamp(0.0, 32.0);
        }
        if let Some(v) = pick_num(Some("spacing"), "controlGap", "controlGap") {
            t.control_gap = v.clamp(0.0, 24.0);
        }
        if let Some(v) = pick_num(Some("spacing"), "controlHeight", "controlHeight") {
            t.control_height = v.clamp(16.0, 48.0);
        }
        if let Some(ts) = obj.get("trackStyle").and_then(|v| v.as_str()) {
            t.track_style = match ts {
                "recessed" => TrackStyle::Recessed,
                "grooved" => TrackStyle::Grooved,
                _ => TrackStyle::Tinted,
            };
        }
        if let Some(ts) = obj.get("toggleStyle").and_then(|v| v.as_str()) {
            t.toggle_style = match ts {
                "switch" => ToggleStyle::Switch,
                "fill" => ToggleStyle::Fill,
                _ => ToggleStyle::Led,
            };
        }
        if let Some(pal) = obj.get("palette").and_then(|v| v.as_object()) {
            let apply_pair = |dst: &mut PalettePair, key: &str, well: Color32| {
                if let Some(entry) = pal.get(key) {
                    if let Some(hex) = entry.as_str().and_then(parse_hex_color) {
                        dst.colour = hex;
                        dst.bg = well;
                    } else if let Some(m) = entry.as_object() {
                        if let Some(hex) = m
                            .get("colour")
                            .or_else(|| m.get("color"))
                            .and_then(|v| v.as_str())
                            .and_then(parse_hex_color)
                        {
                            dst.colour = hex;
                        }
                        if let Some(bg) = m
                            .get("bg")
                            .and_then(|v| v.as_str())
                            .and_then(parse_hex_color)
                        {
                            dst.bg = bg;
                        }
                    }
                }
            };
            let well = t.well;
            apply_pair(&mut t.palette.blue, "blue", well);
            apply_pair(&mut t.palette.cyan, "cyan", well);
            apply_pair(&mut t.palette.violet, "violet", well);
            apply_pair(&mut t.palette.pink, "pink", well);
            apply_pair(&mut t.palette.amber, "amber", well);
            apply_pair(&mut t.palette.green, "green", well);
            apply_pair(&mut t.palette.red, "red", well);
        }
        t
    }

    pub fn apply_visuals(&self, ctx: &egui::Context) {
        let mut visuals = if self.light {
            egui::Visuals::light()
        } else {
            egui::Visuals::dark()
        };
        visuals.panel_fill = self.canvas;
        visuals.window_fill = self.panel;
        visuals.extreme_bg_color = self.well;
        visuals.override_text_color = Some(self.text);
        visuals.widgets.noninteractive.bg_fill = self.panel;
        visuals.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0, self.border);
        visuals.widgets.inactive.bg_fill = self.control;
        visuals.widgets.inactive.weak_bg_fill = self.control;
        visuals.widgets.inactive.bg_stroke = egui::Stroke::new(1.0, self.border);
        visuals.widgets.hovered.bg_fill = self.control_hover;
        visuals.widgets.hovered.bg_stroke = egui::Stroke::new(1.0, self.border_strong);
        visuals.widgets.active.bg_fill = self.control_active;
        visuals.widgets.active.bg_stroke = egui::Stroke::new(1.0, self.accent);
        visuals.selection.bg_fill = self.accent;
        visuals.selection.stroke = egui::Stroke::new(1.0, self.accent_ink);
        ctx.set_visuals(visuals);
    }
}
