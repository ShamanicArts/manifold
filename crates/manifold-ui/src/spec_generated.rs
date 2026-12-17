// GENERATED FILE — DO NOT EDIT DIRECTLY.
// Source: packages/manifold/ui-spec.json
// Regenerate: node scripts/generate-ui-spec.mjs

use egui::Color32;

use crate::theme::{Palette, PalettePair, Theme, ThemeId, ToggleStyle, TrackStyle};

pub const GROUP_PALETTES: [&str; 7] = ["cyan", "amber", "violet", "green", "pink", "blue", "red"];

pub mod metrics {
    pub const TWO_COLUMN_BREAKPOINT: f32 = 560.0;
    pub const KNOB_SIZE: f32 = 52.0;
    pub const KNOB_CELL_WIDTH: f32 = 72.0;
    pub const FADER_WIDTH: f32 = 54.0;
    pub const FADER_HEIGHT: f32 = 148.0;
    pub const DONUT_SIZE: f32 = 56.0;
    pub const SCOPE_HEIGHT: f32 = 124.0;
    pub const SPECTRUM_HEIGHT: f32 = 124.0;
    pub const VECTORSCOPE_HEIGHT: f32 = 136.0;
    pub const LOUDNESS_HEIGHT: f32 = 124.0;
    pub const ADSR_HEIGHT: f32 = 132.0;
    pub const EQ_HEIGHT: f32 = 168.0;
    pub const SPATIAL_PANNER_HEIGHT: f32 = 176.0;
    pub const STEP_GRID_HEIGHT: f32 = 144.0;
    pub const KEYBOARD_HEIGHT: f32 = 86.0;
    pub const XYPAD_HEIGHT: f32 = 132.0;
    pub const BUTTON_HEIGHT: f32 = 26.0;
    pub const TAB_HEIGHT: f32 = 26.0;
}

pub fn canonical_palette_name(name: &str) -> &str {
    match name {
        "emerald" => "green",
        "mint" => "green",
        "lime" => "green",
        "teal" => "cyan",
        "aqua" => "cyan",
        "sky" => "blue",
        "indigo" => "blue",
        "purple" => "violet",
        "lavender" => "violet",
        "magenta" => "pink",
        "rose" => "pink",
        "fuchsia" => "pink",
        "orange" => "amber",
        "gold" => "amber",
        "yellow" => "amber",
        "crimson" => "red",
        "coral" => "red",
        other => other,
    }
}

pub fn theme_preset(id: ThemeId) -> Theme {
    match id {
        ThemeId::ManifoldSlate => Theme {
            id,
            light: false,
            canvas: Color32::from_rgb(13, 18, 28),
            panel: Color32::from_rgb(20, 27, 40),
            panel_alt: Color32::from_rgb(16, 22, 34),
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
            well_radius: 2.0,
            card_pad: 10.0,
            control_gap: 6.0,
            control_height: 24.0,
            gutter: 8.0,
            track_style: TrackStyle::Tinted,
            toggle_style: ToggleStyle::Led,
            palette: Palette {
                blue: PalettePair {
                    colour: Color32::from_rgb(56, 189, 248),
                    bg: Color32::from_rgb(23, 48, 71),
                },
                cyan: PalettePair {
                    colour: Color32::from_rgb(34, 211, 238),
                    bg: Color32::from_rgb(16, 49, 59),
                },
                violet: PalettePair {
                    colour: Color32::from_rgb(167, 139, 250),
                    bg: Color32::from_rgb(38, 30, 64),
                },
                pink: PalettePair {
                    colour: Color32::from_rgb(244, 114, 182),
                    bg: Color32::from_rgb(56, 25, 44),
                },
                amber: PalettePair {
                    colour: Color32::from_rgb(251, 191, 36),
                    bg: Color32::from_rgb(54, 39, 14),
                },
                green: PalettePair {
                    colour: Color32::from_rgb(74, 222, 128),
                    bg: Color32::from_rgb(20, 51, 34),
                },
                red: PalettePair {
                    colour: Color32::from_rgb(248, 113, 113),
                    bg: Color32::from_rgb(56, 24, 27),
                },
            },
        },
        ThemeId::StudioCharcoal => Theme {
            id,
            light: false,
            canvas: Color32::from_rgb(25, 25, 27),
            panel: Color32::from_rgb(35, 35, 38),
            panel_alt: Color32::from_rgb(30, 30, 33),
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
            well_radius: 2.0,
            card_pad: 9.0,
            control_gap: 5.0,
            control_height: 24.0,
            gutter: 6.0,
            track_style: TrackStyle::Recessed,
            toggle_style: ToggleStyle::Led,
            palette: Palette {
                blue: PalettePair {
                    colour: Color32::from_rgb(91, 142, 201),
                    bg: Color32::from_rgb(18, 18, 20),
                },
                cyan: PalettePair {
                    colour: Color32::from_rgb(71, 163, 163),
                    bg: Color32::from_rgb(18, 18, 20),
                },
                violet: PalettePair {
                    colour: Color32::from_rgb(143, 108, 224),
                    bg: Color32::from_rgb(18, 18, 20),
                },
                pink: PalettePair {
                    colour: Color32::from_rgb(191, 94, 126),
                    bg: Color32::from_rgb(18, 18, 20),
                },
                amber: PalettePair {
                    colour: Color32::from_rgb(217, 154, 50),
                    bg: Color32::from_rgb(18, 18, 20),
                },
                green: PalettePair {
                    colour: Color32::from_rgb(90, 166, 91),
                    bg: Color32::from_rgb(18, 18, 20),
                },
                red: PalettePair {
                    colour: Color32::from_rgb(217, 87, 87),
                    bg: Color32::from_rgb(18, 18, 20),
                },
            },
        },
        ThemeId::Eurorack => Theme {
            id,
            light: false,
            canvas: Color32::from_rgb(26, 28, 32),
            panel: Color32::from_rgb(40, 44, 51),
            panel_alt: Color32::from_rgb(34, 37, 43),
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
            well_radius: 2.0,
            card_pad: 10.0,
            control_gap: 6.0,
            control_height: 26.0,
            gutter: 6.0,
            track_style: TrackStyle::Grooved,
            toggle_style: ToggleStyle::Led,
            palette: Palette {
                blue: PalettePair {
                    colour: Color32::from_rgb(91, 142, 201),
                    bg: Color32::from_rgb(25, 42, 61),
                },
                cyan: PalettePair {
                    colour: Color32::from_rgb(63, 167, 184),
                    bg: Color32::from_rgb(18, 44, 51),
                },
                violet: PalettePair {
                    colour: Color32::from_rgb(143, 108, 224),
                    bg: Color32::from_rgb(35, 27, 56),
                },
                pink: PalettePair {
                    colour: Color32::from_rgb(201, 92, 130),
                    bg: Color32::from_rgb(51, 25, 38),
                },
                amber: PalettePair {
                    colour: Color32::from_rgb(217, 154, 50),
                    bg: Color32::from_rgb(48, 35, 16),
                },
                green: PalettePair {
                    colour: Color32::from_rgb(82, 166, 102),
                    bg: Color32::from_rgb(21, 46, 29),
                },
                red: PalettePair {
                    colour: Color32::from_rgb(217, 87, 87),
                    bg: Color32::from_rgb(51, 22, 24),
                },
            },
        },
        ThemeId::DaylightLab => Theme {
            id,
            light: true,
            canvas: Color32::from_rgb(227, 223, 214),
            panel: Color32::from_rgb(244, 241, 234),
            panel_alt: Color32::from_rgb(236, 232, 223),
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
            accent_ink: Color32::from_rgb(255, 255, 255),
            live: Color32::from_rgb(38, 122, 72),
            warn: Color32::from_rgb(192, 122, 16),
            err: Color32::from_rgb(198, 54, 44),
            card_radius: 3.0,
            control_radius: 2.0,
            well_radius: 2.0,
            card_pad: 10.0,
            control_gap: 6.0,
            control_height: 24.0,
            gutter: 7.0,
            track_style: TrackStyle::Tinted,
            toggle_style: ToggleStyle::Switch,
            palette: Palette {
                blue: PalettePair {
                    colour: Color32::from_rgb(102, 156, 212),
                    bg: Color32::from_rgb(214, 225, 236),
                },
                cyan: PalettePair {
                    colour: Color32::from_rgb(79, 168, 165),
                    bg: Color32::from_rgb(211, 229, 228),
                },
                violet: PalettePair {
                    colour: Color32::from_rgb(153, 119, 199),
                    bg: Color32::from_rgb(225, 218, 235),
                },
                pink: PalettePair {
                    colour: Color32::from_rgb(212, 108, 142),
                    bg: Color32::from_rgb(236, 216, 223),
                },
                amber: PalettePair {
                    colour: Color32::from_rgb(223, 162, 56),
                    bg: Color32::from_rgb(238, 227, 205),
                },
                green: PalettePair {
                    colour: Color32::from_rgb(85, 171, 118),
                    bg: Color32::from_rgb(212, 230, 219),
                },
                red: PalettePair {
                    colour: Color32::from_rgb(219, 101, 88),
                    bg: Color32::from_rgb(238, 216, 213),
                },
            },
        },
        ThemeId::Phosphor => Theme {
            id,
            light: false,
            canvas: Color32::from_rgb(8, 9, 10),
            panel: Color32::from_rgb(14, 16, 18),
            panel_alt: Color32::from_rgb(10, 12, 14),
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
            well_radius: 0.0,
            card_pad: 8.0,
            control_gap: 5.0,
            control_height: 23.0,
            gutter: 5.0,
            track_style: TrackStyle::Recessed,
            toggle_style: ToggleStyle::Led,
            palette: Palette {
                blue: PalettePair {
                    colour: Color32::from_rgb(38, 198, 255),
                    bg: Color32::from_rgb(5, 6, 7),
                },
                cyan: PalettePair {
                    colour: Color32::from_rgb(30, 230, 194),
                    bg: Color32::from_rgb(5, 6, 7),
                },
                violet: PalettePair {
                    colour: Color32::from_rgb(180, 124, 255),
                    bg: Color32::from_rgb(5, 6, 7),
                },
                pink: PalettePair {
                    colour: Color32::from_rgb(255, 82, 148),
                    bg: Color32::from_rgb(5, 6, 7),
                },
                amber: PalettePair {
                    colour: Color32::from_rgb(255, 176, 0),
                    bg: Color32::from_rgb(5, 6, 7),
                },
                green: PalettePair {
                    colour: Color32::from_rgb(46, 230, 122),
                    bg: Color32::from_rgb(5, 6, 7),
                },
                red: PalettePair {
                    colour: Color32::from_rgb(255, 73, 92),
                    bg: Color32::from_rgb(5, 6, 7),
                },
            },
        },
    }
}
