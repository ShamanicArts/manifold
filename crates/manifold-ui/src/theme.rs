//! Unified Manifold ThemeTokens for native `egui` plug-in faces, matching
//! `@shamanicarts/manifold-ui-web/theme.js` and `manifold/ui/imgui/Theme.h`.

use egui::Color32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemeId {
    ManifoldSlate,
    StudioCharcoal,
    Eurorack,
    DaylightLab,
    Phosphor,
}

impl ThemeId {
    pub const ALL: [ThemeId; 5] = [
        ThemeId::ManifoldSlate,
        ThemeId::StudioCharcoal,
        ThemeId::Eurorack,
        ThemeId::DaylightLab,
        ThemeId::Phosphor,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            ThemeId::ManifoldSlate => "Manifold Slate",
            ThemeId::StudioCharcoal => "Studio Charcoal",
            ThemeId::Eurorack => "Eurorack",
            ThemeId::DaylightLab => "Daylight Lab",
            ThemeId::Phosphor => "Phosphor",
        }
    }
}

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

#[derive(Clone, Debug, PartialEq)]
pub struct Theme {
    pub id: ThemeId,
    pub light: bool,
    pub canvas: Color32,
    pub panel: Color32,
    pub well: Color32,
    pub control: Color32,
    pub control_hover: Color32,
    pub control_active: Color32,
    pub border: Color32,
    pub border_strong: Color32,
    pub grid: Color32,
    pub text: Color32,
    pub text_muted: Color32,
    pub text_dim: Color32,
    pub accent: Color32,
    pub accent_alt: Color32,
    pub accent_ink: Color32,
    pub live: Color32,
    pub warn: Color32,
    pub err: Color32,
    pub card_radius: f32,
    pub control_radius: f32,
    pub control_height: f32,
    pub gutter: f32,
    pub track_style: TrackStyle,
    pub toggle_style: ToggleStyle,
}

impl Default for Theme {
    fn default() -> Self {
        Self::preset(ThemeId::ManifoldSlate)
    }
}

impl Theme {
    pub fn preset(id: ThemeId) -> Self {
        match id {
            ThemeId::ManifoldSlate => Self {
                id,
                light: false,
                canvas: Color32::from_rgb(13, 18, 28),
                panel: Color32::from_rgb(20, 27, 40),
                well: Color32::from_rgb(10, 15, 24),
                control: Color32::from_rgb(28, 37, 54),
                control_hover: Color32::from_rgb(36, 48, 71),
                control_active: Color32::from_rgb(44, 59, 86),
                border: Color32::from_rgb(37, 50, 71),
                border_strong: Color32::from_rgb(54, 72, 102),
                grid: Color32::from_rgb(28, 38, 56),
                text: Color32::from_rgb(230, 237, 246),
                text_muted: Color32::from_rgb(142, 160, 184),
                text_dim: Color32::from_rgb(94, 112, 137),
                accent: Color32::from_rgb(56, 189, 248),
                accent_alt: Color32::from_rgb(167, 139, 250),
                accent_ink: Color32::from_rgb(9, 17, 26),
                live: Color32::from_rgb(74, 222, 128),
                warn: Color32::from_rgb(251, 191, 36),
                err: Color32::from_rgb(248, 113, 113),
                card_radius: 3.0,
                control_radius: 2.0,
                control_height: 24.0,
                gutter: 8.0,
                track_style: TrackStyle::Tinted,
                toggle_style: ToggleStyle::Led,
            },
            ThemeId::StudioCharcoal => Self {
                id,
                light: false,
                canvas: Color32::from_rgb(25, 25, 27),
                panel: Color32::from_rgb(35, 35, 38),
                well: Color32::from_rgb(18, 18, 20),
                control: Color32::from_rgb(46, 46, 51),
                control_hover: Color32::from_rgb(56, 56, 63),
                control_active: Color32::from_rgb(66, 66, 74),
                border: Color32::from_rgb(52, 52, 58),
                border_strong: Color32::from_rgb(74, 74, 82),
                grid: Color32::from_rgb(40, 40, 45),
                text: Color32::from_rgb(240, 240, 243),
                text_muted: Color32::from_rgb(155, 155, 164),
                text_dim: Color32::from_rgb(108, 108, 117),
                accent: Color32::from_rgb(245, 158, 11),
                accent_alt: Color32::from_rgb(91, 142, 201),
                accent_ink: Color32::from_rgb(18, 18, 20),
                live: Color32::from_rgb(82, 166, 102),
                warn: Color32::from_rgb(245, 158, 11),
                err: Color32::from_rgb(217, 87, 87),
                card_radius: 3.0,
                control_radius: 2.0,
                control_height: 24.0,
                gutter: 6.0,
                track_style: TrackStyle::Recessed,
                toggle_style: ToggleStyle::Led,
            },
            ThemeId::Eurorack => Self {
                id,
                light: false,
                canvas: Color32::from_rgb(26, 28, 32),
                panel: Color32::from_rgb(40, 44, 51),
                well: Color32::from_rgb(18, 20, 24),
                control: Color32::from_rgb(54, 59, 69),
                control_hover: Color32::from_rgb(67, 73, 86),
                control_active: Color32::from_rgb(42, 46, 54),
                border: Color32::from_rgb(73, 80, 94),
                border_strong: Color32::from_rgb(100, 109, 126),
                grid: Color32::from_rgb(33, 37, 43),
                text: Color32::from_rgb(238, 241, 246),
                text_muted: Color32::from_rgb(164, 173, 185),
                text_dim: Color32::from_rgb(115, 124, 137),
                accent: Color32::from_rgb(255, 138, 42),
                accent_alt: Color32::from_rgb(62, 199, 184),
                accent_ink: Color32::from_rgb(18, 20, 23),
                live: Color32::from_rgb(76, 217, 100),
                warn: Color32::from_rgb(255, 174, 42),
                err: Color32::from_rgb(255, 77, 79),
                card_radius: 2.0,
                control_radius: 2.0,
                control_height: 26.0,
                gutter: 6.0,
                track_style: TrackStyle::Grooved,
                toggle_style: ToggleStyle::Led,
            },
            ThemeId::DaylightLab => Self {
                id,
                light: true,
                canvas: Color32::from_rgb(227, 223, 214),
                panel: Color32::from_rgb(244, 241, 234),
                well: Color32::from_rgb(219, 214, 202),
                control: Color32::from_rgb(230, 226, 216),
                control_hover: Color32::from_rgb(220, 215, 203),
                control_active: Color32::from_rgb(207, 201, 188),
                border: Color32::from_rgb(196, 190, 176),
                border_strong: Color32::from_rgb(159, 152, 137),
                grid: Color32::from_rgb(211, 206, 194),
                text: Color32::from_rgb(26, 28, 32),
                text_muted: Color32::from_rgb(87, 91, 99),
                text_dim: Color32::from_rgb(127, 131, 139),
                accent: Color32::from_rgb(217, 72, 38),
                accent_alt: Color32::from_rgb(36, 99, 166),
                accent_ink: Color32::WHITE,
                live: Color32::from_rgb(38, 122, 72),
                warn: Color32::from_rgb(192, 122, 16),
                err: Color32::from_rgb(198, 54, 44),
                card_radius: 3.0,
                control_radius: 2.0,
                control_height: 24.0,
                gutter: 7.0,
                track_style: TrackStyle::Tinted,
                toggle_style: ToggleStyle::Switch,
            },
            ThemeId::Phosphor => Self {
                id,
                light: false,
                canvas: Color32::from_rgb(8, 9, 10),
                panel: Color32::from_rgb(14, 16, 18),
                well: Color32::from_rgb(4, 5, 6),
                control: Color32::from_rgb(21, 25, 29),
                control_hover: Color32::from_rgb(29, 35, 41),
                control_active: Color32::from_rgb(38, 46, 54),
                border: Color32::from_rgb(36, 44, 48),
                border_strong: Color32::from_rgb(60, 74, 82),
                grid: Color32::from_rgb(23, 29, 32),
                text: Color32::from_rgb(232, 240, 236),
                text_muted: Color32::from_rgb(127, 147, 144),
                text_dim: Color32::from_rgb(77, 93, 91),
                accent: Color32::from_rgb(255, 176, 0),
                accent_alt: Color32::from_rgb(30, 230, 194),
                accent_ink: Color32::from_rgb(6, 8, 8),
                live: Color32::from_rgb(46, 230, 122),
                warn: Color32::from_rgb(255, 176, 0),
                err: Color32::from_rgb(255, 73, 92),
                card_radius: 0.0,
                control_radius: 0.0,
                control_height: 23.0,
                gutter: 5.0,
                track_style: TrackStyle::Recessed,
                toggle_style: ToggleStyle::Led,
            },
        }
    }

    pub fn from_name(name: &str) -> Self {
        match name.trim().to_ascii_lowercase().as_str() {
            "studio-charcoal" | "charcoal" => Self::preset(ThemeId::StudioCharcoal),
            "eurorack" | "hardware" => Self::preset(ThemeId::Eurorack),
            "daylight-lab" | "daylight" | "light" => Self::preset(ThemeId::DaylightLab),
            "phosphor" | "terminal" => Self::preset(ThemeId::Phosphor),
            _ => Self::preset(ThemeId::ManifoldSlate),
        }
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
