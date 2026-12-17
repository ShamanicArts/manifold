//! Rich House UI widgets for `manifold-ui` (`adsr`, `scope`, `spectrum`,
//! `loudness`, `chord-pads`, and scale-aware music theory helpers), matching
//! `@shamanicarts/manifold-ui-web` 1:1 across browser and native plug-ins.

use crate::theme::{PalettePair, Theme};
use crate::widgets::{brighten, parse_hex, resolve_palette};
use crate::{Component, Parameter, ViewAnalysis};
use egui::{Align2, Color32, FontId, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Vec2};

pub const NOTE_NAMES: [&str; 12] = [
    "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
];

pub const SCALE_IDS: [(&str, &str); 6] = [
    ("natural-minor", "Natural Minor"),
    ("dorian", "Dorian"),
    ("phrygian", "Phrygian"),
    ("harmonic-minor", "Harmonic Minor"),
    ("major", "Major"),
    ("minor-pentatonic", "Minor Pentatonic"),
];

pub const CHORD_SET_IDS: [(&str, &str); 4] = [
    ("dub-9ths", "Dub 9ths"),
    ("classic-7ths", "Classic 7ths"),
    ("extended-11ths", "Extended 11ths"),
    ("triads", "Triads"),
];

pub fn parse_root_pc(root: &str) -> u8 {
    match root.trim().to_ascii_uppercase().as_str() {
        "C" => 0,
        "C#" | "DB" => 1,
        "D" => 2,
        "D#" | "EB" => 3,
        "E" => 4,
        "F" => 5,
        "F#" | "GB" => 6,
        "G" => 7,
        "G#" | "AB" => 8,
        "A" => 9,
        "A#" | "BB" => 10,
        "B" => 11,
        _ => 0,
    }
}

pub fn scale_intervals(scale: &str) -> &'static [u8] {
    match scale.trim().to_ascii_lowercase().as_str() {
        "major" | "ionian" => &[0, 2, 4, 5, 7, 9, 11],
        "dorian" => &[0, 2, 3, 5, 7, 9, 10],
        "phrygian" => &[0, 1, 3, 5, 7, 8, 10],
        "lydian" => &[0, 2, 4, 6, 7, 9, 11],
        "mixolydian" => &[0, 2, 4, 5, 7, 9, 10],
        "harmonic-minor" => &[0, 2, 3, 5, 7, 8, 11],
        "minor-pentatonic" | "pentatonic" => &[0, 3, 5, 7, 10],
        "major-pentatonic" => &[0, 2, 4, 7, 9],
        "chromatic" => &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11],
        _ => &[0, 2, 3, 5, 7, 8, 10], // natural-minor
    }
}

pub fn note_in_scale(midi: u8, root_pc: u8, scale: &str) -> bool {
    let rel = (midi + 12 - (root_pc % 12)) % 12;
    scale_intervals(scale).contains(&rel)
}

#[derive(Clone, Debug)]
pub struct ChordPadSpec {
    pub degree: String,
    pub symbol: String,
    pub note_names: String,
    pub notes: Vec<u8>,
}

pub fn build_scale_chords(
    root_pc: u8,
    scale: &str,
    chord_set: &str,
    octave: u8,
) -> Vec<ChordPadSpec> {
    let intervals = scale_intervals(scale);
    let n = intervals.len();
    let base_midi = ((octave.clamp(1, 6) + 1) * 12 + (root_pc % 12)) as i32;
    let romans_upper = ["I", "II", "III", "IV", "V", "VI", "VII"];
    let romans_lower = ["i", "ii", "iii", "iv", "v", "vi", "vii"];
    let degree_steps: &[usize] = match chord_set {
        "triads" => &[0, 2, 4],
        "classic-7ths" => &[0, 2, 4, 6],
        "extended-11ths" => &[0, 2, 4, 6, 8, 10],
        _ => &[0, 2, 4, 6, 8], // dub-9ths
    };

    let mut pads = Vec::with_capacity(n);
    for deg in 0..n {
        let mut notes = Vec::with_capacity(degree_steps.len());
        let deg_semi = intervals[deg] as i32;
        for &step in degree_steps {
            let idx = deg + step;
            let oct_shift = (idx / n) as i32 * 12;
            let semi = intervals[idx % n] as i32 + oct_shift;
            let mut midi = base_midi + semi;
            // Keep upper extensions tightly voiced within two octaves for lush dub/jazz voicings.
            while midi > base_midi + deg_semi + 19 {
                midi -= 12;
            }
            let clamped = midi.clamp(24, 108) as u8;
            if !notes.contains(&clamped) {
                notes.push(clamped);
            }
        }
        notes.sort_unstable();
        let root_note = (base_midi + deg_semi) as u8;
        let third_semi = ((intervals[(deg + 2) % n] as i32 + if deg + 2 >= n { 12 } else { 0 })
            - deg_semi)
            .rem_euclid(12);
        let fifth_semi = ((intervals[(deg + 4) % n] as i32 + if deg + 4 >= n { 12 } else { 0 })
            - deg_semi)
            .rem_euclid(12);
        let is_minor = third_semi == 3;
        let is_dim = is_minor && fifth_semi == 6;
        let roman = if is_dim {
            format!("{}°", romans_lower[deg % 7])
        } else if is_minor {
            romans_lower[deg % 7].to_owned()
        } else {
            romans_upper[deg % 7].to_owned()
        };
        let suffix = match (chord_set, is_minor, is_dim) {
            ("triads", _, true) => "dim",
            ("triads", true, false) => "m",
            ("triads", false, _) => "",
            ("classic-7ths", _, true) => "m7b5",
            ("classic-7ths", true, false) => "m7",
            ("classic-7ths", false, _) => "maj7",
            ("extended-11ths", _, true) => "m11b5",
            ("extended-11ths", true, false) => "m11",
            ("extended-11ths", false, _) => "maj11",
            (_, _, true) => "m9b5",
            (_, true, false) => "m9",
            (_, false, _) => "maj9",
        };
        let root_name = NOTE_NAMES[(root_note % 12) as usize];
        let note_names = notes
            .iter()
            .map(|&m| NOTE_NAMES[(m % 12) as usize])
            .collect::<Vec<_>>()
            .join(" ");
        pads.push(ChordPadSpec {
            degree: roman,
            symbol: format!("{root_name}{suffix}"),
            note_names,
            notes,
        });
    }
    pads
}

/// Interactive draggable ADSR envelope curve bound to 4 parameter values.
#[allow(clippy::too_many_arguments)]
pub fn draw_adsr_themed(
    ui: &mut egui::Ui,
    component: &Component,
    a: &mut Option<(&Parameter, f64)>,
    d: &mut Option<(&Parameter, f64)>,
    s: &mut Option<(&Parameter, f64)>,
    r: &mut Option<(&Parameter, f64)>,
    theme: &Theme,
    group_pair: Option<PalettePair>,
) -> (Rect, bool) {
    let height = component.height.unwrap_or(114.0).clamp(84.0, 240.0);
    let (rect, response) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), height),
        Sense::click_and_drag(),
    );

    let norm = |slot: &Option<(&Parameter, f64)>, fallback: f32| -> f32 {
        slot.map(|(p, v)| ((v - p.min) / (p.max - p.min).max(1e-6)).clamp(0.0, 1.0) as f32)
            .unwrap_or(fallback)
    };
    let mut a_t = norm(a, 0.12);
    let mut d_t = norm(d, 0.28);
    let mut s_t = norm(s, 0.65);
    let mut r_t = norm(r, 0.35);

    let pad_l = 10.0;
    let pad_r = 10.0;
    let pad_t = 22.0;
    let pad_b = 10.0;
    let inner = Rect::from_min_max(
        Pos2::new(rect.left() + pad_l, rect.top() + pad_t),
        Pos2::new(rect.right() - pad_r, rect.bottom() - pad_b),
    );
    let w = inner.width().max(1.0);
    let h = inner.height().max(1.0);

    let ax = inner.left() + (0.04 + a_t * 0.24) * w;
    let ay = inner.top();
    let dx = ax + (0.05 + d_t * 0.28) * w;
    let sy = inner.bottom() - s_t * h;
    let sustain_end_x = (dx + w * 0.16).min(inner.right() - w * 0.12);
    let rx = (sustain_end_x + (0.05 + r_t * 0.30) * w).min(inner.right());

    let mut changed = false;
    let drag_id = ui.id().with("adsr_drag_node");
    let mut active_node: Option<u8> = ui.data(|data| data.get_temp(drag_id));
    if (response.drag_started() || response.clicked())
        && let Some(pos) = response.interact_pointer_pos()
    {
        let p_a = Pos2::new(ax, ay);
        let p_d = Pos2::new(dx, sy);
        let p_r = Pos2::new(rx, inner.bottom());
        let da = pos.distance(p_a);
        let dd = pos.distance(p_d);
        let dr = pos.distance(p_r);
        let chosen = if da <= dd && da <= dr {
            0
        } else if dd <= dr {
            1
        } else {
            2
        };
        active_node = Some(chosen);
        ui.data_mut(|data| data.insert_temp(drag_id, chosen));
    }
    if response.drag_stopped() {
        ui.data_mut(|data| data.remove::<u8>(drag_id));
        active_node = None;
    }
    if response.dragged()
        && let (Some(node), Some(pos)) = (active_node, response.interact_pointer_pos())
    {
        match node {
            0 => {
                a_t = (((pos.x - inner.left()) / w - 0.04) / 0.24).clamp(0.0, 1.0);
                if let Some((p, v)) = a.as_mut() {
                    *v = p.min + f64::from(a_t) * (p.max - p.min);
                    changed = true;
                }
            }
            1 => {
                d_t = (((pos.x - ax) / w - 0.05) / 0.28).clamp(0.0, 1.0);
                s_t = ((inner.bottom() - pos.y) / h).clamp(0.0, 1.0);
                if let Some((p, v)) = d.as_mut() {
                    *v = p.min + f64::from(d_t) * (p.max - p.min);
                    changed = true;
                }
                if let Some((p, v)) = s.as_mut() {
                    *v = p.min + f64::from(s_t) * (p.max - p.min);
                    changed = true;
                }
            }
            _ => {
                r_t = (((pos.x - sustain_end_x) / w - 0.05) / 0.30).clamp(0.0, 1.0);
                if let Some((p, v)) = r.as_mut() {
                    *v = p.min + f64::from(r_t) * (p.max - p.min);
                    changed = true;
                }
            }
        }
    }

    let ax = inner.left() + (0.04 + a_t * 0.24) * w;
    let dx = ax + (0.05 + d_t * 0.28) * w;
    let sy = inner.bottom() - s_t * h;
    let sustain_end_x = (dx + w * 0.16).min(inner.right() - w * 0.12);
    let rx = (sustain_end_x + (0.05 + r_t * 0.30) * w).min(inner.right());

    let pair = resolve_palette(component, theme, group_pair);
    let accent = pair.colour;
    let bg = parse_hex(&component.style.background, theme.well);
    let painter = ui.painter_at(rect);
    let cr = theme.control_radius;
    painter.rect_filled(rect, cr, bg);

    for i in 1..4 {
        let gx = inner.left() + w * i as f32 / 4.0;
        painter.line_segment(
            [Pos2::new(gx, inner.top()), Pos2::new(gx, inner.bottom())],
            Stroke::new(1.0, theme.grid),
        );
    }
    for i in 1..3 {
        let gy = inner.top() + h * i as f32 / 3.0;
        painter.line_segment(
            [Pos2::new(inner.left(), gy), Pos2::new(inner.right(), gy)],
            Stroke::new(1.0, theme.grid),
        );
    }

    let pts = vec![
        Pos2::new(inner.left(), inner.bottom()),
        Pos2::new(ax, ay),
        Pos2::new(dx, sy),
        Pos2::new(sustain_end_x, sy),
        Pos2::new(rx, inner.bottom()),
    ];
    let fill = Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 38);
    let mut poly = pts.clone();
    poly.push(Pos2::new(inner.left(), inner.bottom()));
    painter.add(Shape::convex_polygon(
        vec![
            Pos2::new(inner.left(), inner.bottom()),
            Pos2::new(ax, ay),
            Pos2::new(ax, inner.bottom()),
        ],
        fill,
        Stroke::NONE,
    ));
    painter.add(Shape::convex_polygon(
        vec![
            Pos2::new(ax, inner.bottom()),
            Pos2::new(ax, ay),
            Pos2::new(dx, sy),
            Pos2::new(dx, inner.bottom()),
        ],
        fill,
        Stroke::NONE,
    ));
    painter.add(Shape::convex_polygon(
        vec![
            Pos2::new(dx, inner.bottom()),
            Pos2::new(dx, sy),
            Pos2::new(sustain_end_x, sy),
            Pos2::new(sustain_end_x, inner.bottom()),
        ],
        fill,
        Stroke::NONE,
    ));
    painter.add(Shape::convex_polygon(
        vec![
            Pos2::new(sustain_end_x, inner.bottom()),
            Pos2::new(sustain_end_x, sy),
            Pos2::new(rx, inner.bottom()),
        ],
        fill,
        Stroke::NONE,
    ));

    painter.add(Shape::line(pts, Stroke::new(2.0, accent)));

    for (idx, center) in [
        Pos2::new(ax, ay),
        Pos2::new(dx, sy),
        Pos2::new(rx, inner.bottom()),
    ]
    .into_iter()
    .enumerate()
    {
        let active = active_node == Some(idx as u8);
        painter.circle_filled(
            center,
            if active { 5.5 } else { 4.2 },
            if active {
                brighten(accent, 28)
            } else {
                theme.text
            },
        );
        painter.circle_stroke(center, 4.5, Stroke::new(1.5, accent));
    }

    let label = if component.label.is_empty() {
        "ENVELOPE"
    } else {
        &component.label
    };
    painter.text(
        Pos2::new(rect.left() + 8.0, rect.top() + 5.0),
        Align2::LEFT_TOP,
        label.to_ascii_uppercase(),
        FontId::proportional(10.0),
        accent,
    );
    let fmt_time = |slot: &Option<(&Parameter, f64)>| -> String {
        match slot {
            Some((_, v)) if *v >= 1.0 => format!("{v:.2}s"),
            Some((_, v)) => format!("{:.0}ms", v * 1000.0),
            None => "—".into(),
        }
    };
    let s_pct = s.map(|(p, v)| ((v - p.min) / (p.max - p.min).max(1e-6) * 100.0).round() as i32);
    let summary = format!(
        "A {} · D {} · S {}% · R {}",
        fmt_time(a),
        fmt_time(d),
        s_pct.unwrap_or(65),
        fmt_time(r),
    );
    painter.text(
        Pos2::new(rect.right() - 8.0, rect.top() + 5.0),
        Align2::RIGHT_TOP,
        summary,
        FontId::monospace(9.5),
        theme.text_muted,
    );
    painter.rect_stroke(rect, cr, Stroke::new(1.0, theme.border), StrokeKind::Inside);
    (rect, changed)
}

/// Triggered live waveform oscilloscope fed by `ViewAnalysis.waveform`.
pub fn draw_scope_themed(
    ui: &mut egui::Ui,
    component: &Component,
    analysis: &ViewAnalysis,
    theme: &Theme,
    group_pair: Option<PalettePair>,
) -> Rect {
    let height = component.height.unwrap_or(106.0).clamp(72.0, 220.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::hover());
    let pair = resolve_palette(component, theme, group_pair);
    let accent = pair.colour;
    let bg = parse_hex(&component.style.background, theme.well);
    let painter = ui.painter_at(rect);
    let cr = theme.control_radius;
    painter.rect_filled(rect, cr, bg);

    let plot = Rect::from_min_max(
        Pos2::new(rect.left() + 6.0, rect.top() + 20.0),
        Pos2::new(rect.right() - 6.0, rect.bottom() - 6.0),
    );
    let mid_y = plot.center().y;
    for frac in [0.25, 0.5, 0.75] {
        let y = plot.top() + plot.height() * frac;
        let col = if (frac - 0.5).abs() < 0.01 {
            theme.border
        } else {
            theme.grid
        };
        painter.line_segment(
            [Pos2::new(plot.left(), y), Pos2::new(plot.right(), y)],
            Stroke::new(1.0, col),
        );
    }
    for i in 1..4 {
        let x = plot.left() + plot.width() * i as f32 / 4.0;
        painter.line_segment(
            [Pos2::new(x, plot.top()), Pos2::new(x, plot.bottom())],
            Stroke::new(1.0, theme.grid),
        );
    }

    let samples = &analysis.waveform;
    let peak = samples
        .iter()
        .fold(0.0f32, |acc, &s| acc.max(s.abs()))
        .max(analysis.peak);
    if samples.len() >= 4 && peak > 1e-4 {
        let trig = samples
            .windows(2)
            .take(samples.len() / 2)
            .position(|w| w[0] <= 0.0 && w[1] > 0.0)
            .unwrap_or(0);
        let view_len = (samples.len() - trig).max(2);
        let scale = (plot.height() * 0.44) / peak.max(0.25);
        let pts: Vec<Pos2> = (0..view_len)
            .map(|i| {
                let x = plot.left() + (i as f32 / (view_len - 1) as f32) * plot.width();
                let y = (mid_y - samples[trig + i] * scale).clamp(plot.top(), plot.bottom());
                Pos2::new(x, y)
            })
            .collect();
        let glow = Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 44);
        painter.add(Shape::line(pts.clone(), Stroke::new(4.0, glow)));
        painter.add(Shape::line(pts, Stroke::new(1.75, accent)));
    } else {
        painter.line_segment(
            [
                Pos2::new(plot.left(), mid_y),
                Pos2::new(plot.right(), mid_y),
            ],
            Stroke::new(
                1.5,
                Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 150),
            ),
        );
    }

    let label = if component.label.is_empty() {
        "OSCILLOSCOPE"
    } else {
        &component.label
    };
    painter.text(
        Pos2::new(rect.left() + 8.0, rect.top() + 5.0),
        Align2::LEFT_TOP,
        label.to_ascii_uppercase(),
        FontId::proportional(10.0),
        accent,
    );
    let readout = if peak > 1e-4 {
        format!("PK {:.2}", peak.min(9.99))
    } else {
        "IDLE".to_owned()
    };
    painter.text(
        Pos2::new(rect.right() - 8.0, rect.top() + 5.0),
        Align2::RIGHT_TOP,
        readout,
        FontId::monospace(9.5),
        theme.text_muted,
    );
    painter.rect_stroke(rect, cr, Stroke::new(1.0, theme.border), StrokeKind::Inside);
    rect
}

/// Live 32-band log-frequency FFT spectrum plot fed by `ViewAnalysis.bands`.
pub fn draw_spectrum_themed(
    ui: &mut egui::Ui,
    component: &Component,
    analysis: &ViewAnalysis,
    theme: &Theme,
    group_pair: Option<PalettePair>,
) -> Rect {
    let height = component.height.unwrap_or(106.0).clamp(72.0, 220.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::hover());
    let pair = resolve_palette(component, theme, group_pair);
    let accent = pair.colour;
    let bg = parse_hex(&component.style.background, theme.well);
    let painter = ui.painter_at(rect);
    let cr = theme.control_radius;
    painter.rect_filled(rect, cr, bg);

    let plot = Rect::from_min_max(
        Pos2::new(rect.left() + 6.0, rect.top() + 20.0),
        Pos2::new(rect.right() - 6.0, rect.bottom() - 14.0),
    );
    for i in 1..3 {
        let y = plot.top() + plot.height() * i as f32 / 3.0;
        painter.line_segment(
            [Pos2::new(plot.left(), y), Pos2::new(plot.right(), y)],
            Stroke::new(1.0, theme.grid),
        );
    }
    let log_span = (20_000.0_f32 / 20.0).ln();
    for (hz, lbl) in [(100.0_f32, "100"), (1000.0, "1k"), (10_000.0, "10k")] {
        let x = plot.left() + ((hz / 20.0).ln() / log_span) * plot.width();
        painter.line_segment(
            [Pos2::new(x, plot.top()), Pos2::new(x, plot.bottom())],
            Stroke::new(1.0, theme.grid),
        );
        painter.text(
            Pos2::new(x, rect.bottom() - 2.0),
            Align2::CENTER_BOTTOM,
            lbl,
            FontId::monospace(8.5),
            theme.text_dim,
        );
    }

    let bands = &analysis.bands;
    let fill = Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 56);
    if bands.len() >= 2 {
        let n = bands.len();
        let bar_w = (plot.width() / n as f32 - 1.5).max(1.0);
        let mut pts = Vec::with_capacity(n);
        for (i, &lvl) in bands.iter().enumerate() {
            let v = lvl.clamp(0.0, 1.0);
            let x = plot.left() + (i as f32 + 0.5) / n as f32 * plot.width();
            let y = plot.bottom() - v * plot.height();
            if v > 0.01 {
                painter.rect_filled(
                    Rect::from_min_max(
                        Pos2::new(x - bar_w * 0.5, y),
                        Pos2::new(x + bar_w * 0.5, plot.bottom()),
                    ),
                    1.0,
                    fill,
                );
            }
            pts.push(Pos2::new(x, y));
        }
        painter.add(Shape::line(pts, Stroke::new(1.75, accent)));
    } else {
        painter.line_segment(
            [
                Pos2::new(plot.left(), plot.bottom()),
                Pos2::new(plot.right(), plot.bottom()),
            ],
            Stroke::new(
                1.5,
                Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 140),
            ),
        );
    }

    let label = if component.label.is_empty() {
        "SPECTRUM"
    } else {
        &component.label
    };
    painter.text(
        Pos2::new(rect.left() + 8.0, rect.top() + 5.0),
        Align2::LEFT_TOP,
        label.to_ascii_uppercase(),
        FontId::proportional(10.0),
        accent,
    );
    let readout = if analysis.peak_hz >= 20.0 {
        if analysis.peak_hz >= 1000.0 {
            format!("{:.2} kHz", analysis.peak_hz / 1000.0)
        } else {
            format!("{:.0} Hz", analysis.peak_hz)
        }
    } else {
        "FFT 32B".to_owned()
    };
    painter.text(
        Pos2::new(rect.right() - 8.0, rect.top() + 5.0),
        Align2::RIGHT_TOP,
        readout,
        FontId::monospace(9.5),
        theme.text_muted,
    );
    painter.rect_stroke(rect, cr, Stroke::new(1.0, theme.border), StrokeKind::Inside);
    rect
}

/// Compact EBU R128 loudness meter (`M`, `S`, `I`, `TP` + target line).
pub fn draw_loudness_themed(
    ui: &mut egui::Ui,
    component: &Component,
    analysis: &ViewAnalysis,
    theme: &Theme,
    group_pair: Option<PalettePair>,
) -> Rect {
    let height = component.height.unwrap_or(106.0).clamp(72.0, 220.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::hover());
    let pair = resolve_palette(component, theme, group_pair);
    let accent = pair.colour;
    let bg = parse_hex(&component.style.background, theme.well);
    let painter = ui.painter_at(rect);
    let cr = theme.control_radius;
    painter.rect_filled(rect, cr, bg);

    let target = component.target_lufs.unwrap_or(-14.0) as f32;
    let rms_db = if analysis.rms > 1e-6 {
        (20.0 * analysis.rms.log10()).clamp(-60.0, 0.0)
    } else {
        -60.0
    };
    let peak_db = if analysis.peak > 1e-6 {
        (20.0 * analysis.peak.log10()).clamp(-60.0, 0.0)
    } else {
        rms_db
    };
    let m_db = analysis.lufs_m.unwrap_or(rms_db);
    let s_db = analysis.lufs_s.unwrap_or(rms_db);
    let i_db = analysis.lufs_i.unwrap_or(rms_db);
    let tp_db = analysis.true_peak.unwrap_or(peak_db);

    let label = if component.label.is_empty() {
        "LOUDNESS R128"
    } else {
        &component.label
    };
    painter.text(
        Pos2::new(rect.left() + 8.0, rect.top() + 5.0),
        Align2::LEFT_TOP,
        label.to_ascii_uppercase(),
        FontId::proportional(10.0),
        accent,
    );
    painter.text(
        Pos2::new(rect.right() - 8.0, rect.top() + 5.0),
        Align2::RIGHT_TOP,
        format!("TGT {target:.0} LUFS"),
        FontId::monospace(9.5),
        theme.text_muted,
    );

    let plot = Rect::from_min_max(
        Pos2::new(rect.left() + 8.0, rect.top() + 22.0),
        Pos2::new(rect.right() - 8.0, rect.bottom() - 16.0),
    );
    let bars = [
        ("M", m_db, accent),
        ("S", s_db, theme.palette.cyan.colour),
        ("I", i_db, theme.live),
        (
            "TP",
            tp_db,
            if tp_db > -1.0 { theme.err } else { theme.warn },
        ),
    ];
    let col_w = plot.width() / 4.0;
    let db_norm = |db: f32| ((db + 60.0) / 60.0).clamp(0.0, 1.0);
    for (i, (tag, db, col)) in bars.iter().enumerate() {
        let bx = plot.left() + i as f32 * col_w + 4.0;
        let bw = (col_w - 8.0).max(8.0);
        let track = Rect::from_min_size(Pos2::new(bx, plot.top()), Vec2::new(bw, plot.height()));
        painter.rect_filled(track, 1.5, theme.panel);
        let fill_h = plot.height() * db_norm(*db);
        if fill_h > 1.0 {
            painter.rect_filled(
                Rect::from_min_size(Pos2::new(bx, plot.bottom() - fill_h), Vec2::new(bw, fill_h)),
                1.5,
                *col,
            );
        }
        painter.text(
            Pos2::new(track.center().x, rect.bottom() - 3.0),
            Align2::CENTER_BOTTOM,
            format!("{tag} {:.0}", db.max(-60.0)),
            FontId::monospace(8.5),
            theme.text_muted,
        );
    }
    let ty = plot.bottom() - db_norm(target) * plot.height();
    painter.line_segment(
        [Pos2::new(plot.left(), ty), Pos2::new(plot.right(), ty)],
        Stroke::new(1.0, theme.warn),
    );
    painter.rect_stroke(rect, cr, Stroke::new(1.0, theme.border), StrokeKind::Inside);
    rect
}

#[derive(Clone, Debug)]
pub struct ChordPadState {
    pub root_pc: u8,
    pub scale: String,
    pub chord_set: String,
    pub octave: u8,
    pub active_pad: Option<usize>,
    pub held_notes: Vec<u8>,
}

impl ChordPadState {
    pub fn from_component(c: &Component) -> Self {
        Self {
            root_pc: parse_root_pc(if c.root.is_empty() { "C" } else { &c.root }),
            scale: if c.scale.is_empty() {
                "natural-minor".into()
            } else {
                c.scale.clone()
            },
            chord_set: if c.chord_set.is_empty() {
                "dub-9ths".into()
            } else {
                c.chord_set.clone()
            },
            octave: c.octave.unwrap_or(3).clamp(1, 6),
            active_pad: None,
            held_notes: Vec::new(),
        }
    }
}

/// Interactive color-coded scale-aware Chord Pads deck matching
/// `@shamanicarts/manifold-ui-web/chord-pads.js`. Returns `(rect, note_events)`
/// where each event is `(note, on)`.
pub fn draw_chord_pads_themed(
    ui: &mut egui::Ui,
    component: &Component,
    state: &mut ChordPadState,
    theme: &Theme,
) -> (Rect, Vec<(u8, bool)>) {
    let mut events = Vec::new();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let lbl = if component.label.is_empty() {
            "CHORD PADS"
        } else {
            &component.label
        };
        ui.label(
            egui::RichText::new(lbl.to_ascii_uppercase())
                .size(10.5)
                .strong()
                .color(theme.accent),
        );
        egui::ComboBox::from_id_salt((&component.id, "root"))
            .width(44.0)
            .selected_text(NOTE_NAMES[(state.root_pc % 12) as usize])
            .show_ui(ui, |ui| {
                for (pc, name) in NOTE_NAMES.iter().enumerate() {
                    if ui
                        .selectable_label(state.root_pc == pc as u8, *name)
                        .clicked()
                    {
                        state.root_pc = pc as u8;
                    }
                }
            });
        let scale_label = SCALE_IDS
            .iter()
            .find(|(id, _)| *id == state.scale)
            .map(|(_, l)| *l)
            .unwrap_or("Natural Minor");
        egui::ComboBox::from_id_salt((&component.id, "scale"))
            .width(108.0)
            .selected_text(scale_label)
            .show_ui(ui, |ui| {
                for (id, name) in SCALE_IDS {
                    if ui.selectable_label(state.scale == id, name).clicked() {
                        state.scale = id.to_owned();
                    }
                }
            });
        let set_label = CHORD_SET_IDS
            .iter()
            .find(|(id, _)| *id == state.chord_set)
            .map(|(_, l)| *l)
            .unwrap_or("Dub 9ths");
        egui::ComboBox::from_id_salt((&component.id, "voicing"))
            .width(96.0)
            .selected_text(set_label)
            .show_ui(ui, |ui| {
                for (id, name) in CHORD_SET_IDS {
                    if ui.selectable_label(state.chord_set == id, name).clicked() {
                        state.chord_set = id.to_owned();
                    }
                }
            });
    });

    let pads = build_scale_chords(state.root_pc, &state.scale, &state.chord_set, state.octave);
    let height = component.height.unwrap_or(68.0).clamp(52.0, 120.0);
    let (rect, response) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), height),
        Sense::click_and_drag(),
    );
    let n = pads.len().max(1);
    let gap = 5.0;
    let pad_w = ((rect.width() - gap * (n.saturating_sub(1) as f32)) / n as f32).max(20.0);

    let pad_at = |pos: Pos2| -> Option<usize> {
        if !rect.contains(pos) {
            return None;
        }
        let idx = ((pos.x - rect.left()) / (pad_w + gap)).floor() as isize;
        if idx >= 0 && (idx as usize) < n {
            Some(idx as usize)
        } else {
            None
        }
    };

    let primary_down = ui.input(|i| i.pointer.primary_down());
    let desired_pad =
        if primary_down && (response.is_pointer_button_down_on() || response.dragged()) {
            response.interact_pointer_pos().and_then(pad_at)
        } else {
            None
        };

    if response.clicked()
        && !primary_down
        && let Some(idx) = response.interact_pointer_pos().and_then(pad_at)
    {
        for &note in &pads[idx].notes {
            events.push((note, true));
            events.push((note, false));
        }
    }

    if desired_pad != state.active_pad {
        let next_notes: Vec<u8> = desired_pad
            .map(|idx| pads[idx].notes.clone())
            .unwrap_or_default();
        for &old in &state.held_notes {
            if !next_notes.contains(&old) {
                events.push((old, false));
            }
        }
        for &new_n in &next_notes {
            if !state.held_notes.contains(&new_n) {
                events.push((new_n, true));
            }
        }
        state.active_pad = desired_pad;
        state.held_notes = next_notes;
    }

    let painter = ui.painter_at(rect.expand(1.0));
    let cr = theme.control_radius;
    for (idx, pad) in pads.iter().enumerate() {
        let x = rect.left() + idx as f32 * (pad_w + gap);
        let cell = Rect::from_min_size(Pos2::new(x, rect.top()), Vec2::new(pad_w, rect.height()));
        let pair = theme.group_palette(idx);
        let active = state.active_pad == Some(idx);
        let hovered = response.hover_pos().is_some_and(|p| cell.contains(p));
        let fill = if active {
            pair.colour
        } else if hovered {
            brighten(pair.bg, 14)
        } else {
            pair.bg
        };
        let border = if active {
            brighten(pair.colour, 30)
        } else if hovered {
            pair.colour
        } else {
            Color32::from_rgba_unmultiplied(pair.colour.r(), pair.colour.g(), pair.colour.b(), 140)
        };
        painter.rect_filled(cell, cr, fill);
        // Top accent rail for crisp studio pad silhouette
        if !active {
            painter.rect_filled(
                Rect::from_min_size(cell.min, Vec2::new(cell.width(), 3.0)),
                0.0,
                pair.colour,
            );
        }
        painter.rect_stroke(cell, cr, Stroke::new(1.0, border), StrokeKind::Inside);

        let fg_main = if active { theme.accent_ink } else { theme.text };
        let fg_sub = if active {
            theme.accent_ink
        } else {
            theme.text_muted
        };
        painter.text(
            Pos2::new(cell.left() + 6.0, cell.top() + 7.0),
            Align2::LEFT_TOP,
            &pad.degree,
            FontId::monospace(9.5),
            if active {
                theme.accent_ink
            } else {
                pair.colour
            },
        );
        painter.text(
            Pos2::new(cell.center().x, cell.center().y + 1.0),
            Align2::CENTER_CENTER,
            &pad.symbol,
            FontId::proportional(13.0),
            fg_main,
        );
        if cell.width() >= 68.0 {
            painter.text(
                Pos2::new(cell.center().x, cell.bottom() - 5.0),
                Align2::CENTER_BOTTOM,
                &pad.note_names,
                FontId::monospace(8.5),
                fg_sub,
            );
        }
    }

    (rect, events)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ProjectView;

    fn run_frame(ctx: &egui::Context, view: &mut ProjectView, events: Vec<egui::Event>) {
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(780.0, 620.0))),
                focused: true,
                events,
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| view.frame(ui));
            },
        );
        output.textures_delta.clear();
    }

    #[test]
    fn renders_monitors_adsr_and_emits_chord_pad_notes() {
        let ctx = egui::Context::default();
        let mut view = ProjectView::default();
        let snapshot = serde_json::json!({
            "revision": 1,
            "parameters": [
                { "path": "/a", "min": 0.001, "max": 2.0, "value": 0.02, "default": 0.02 },
                { "path": "/d", "min": 0.001, "max": 2.0, "value": 0.25, "default": 0.25 },
                { "path": "/s", "min": 0.0, "max": 1.0, "value": 0.65, "default": 0.65 },
                { "path": "/r", "min": 0.005, "max": 4.0, "value": 0.6, "default": 0.6 }
            ],
            "analysis": {
                "rms": 0.18,
                "peak": 0.42,
                "peakHz": 261.6,
                "waveform": [0.0, 0.2, 0.4, 0.2, 0.0, -0.2, -0.4, -0.2],
                "bands": [0.2, 0.5, 0.8, 0.6, 0.3, 0.1, 0.05, 0.02]
            },
            "components": [
                { "id": "sc", "type": "scope", "label": "Output Scope", "palette": "cyan" },
                { "id": "sp", "type": "spectrum", "label": "FFT", "palette": "violet" },
                { "id": "ld", "type": "loudness", "label": "R128", "targetLufs": -14 },
                {
                    "id": "env",
                    "type": "adsr",
                    "group": "Envelope",
                    "label": "Amp Env",
                    "attackPath": "/a",
                    "decayPath": "/d",
                    "sustainPath": "/s",
                    "releasePath": "/r"
                },
                {
                    "id": "pads",
                    "type": "chord-pads",
                    "group": "Performance",
                    "label": "Dub Chords",
                    "root": "C",
                    "scale": "natural-minor",
                    "chordSet": "dub-9ths",
                    "octave": 3
                }
            ]
        });
        view.receive(&snapshot.to_string()).unwrap();
        run_frame(&ctx, &mut view, vec![]);

        let kinds: Vec<&str> = view
            .control_geometry
            .iter()
            .filter_map(|entry| entry.get("kind").and_then(|v| v.as_str()))
            .collect();
        assert!(kinds.contains(&"scope"));
        assert!(kinds.contains(&"spectrum"));
        assert!(kinds.contains(&"loudness"));
        assert!(kinds.contains(&"adsr"));
        assert!(kinds.contains(&"chord-pads"));

        // Press first chord pad (Cm9) and verify multi-note note-on commands emit.
        let pad_rect = view
            .control_geometry
            .iter()
            .find(|e| e.get("kind").and_then(|v| v.as_str()) == Some("chord-pads"))
            .unwrap()["rect"]
            .as_array()
            .unwrap();
        let hit = Pos2::new(
            pad_rect[0].as_f64().unwrap() as f32 + 24.0,
            pad_rect[1].as_f64().unwrap() as f32 + pad_rect[3].as_f64().unwrap() as f32 * 0.5,
        );
        run_frame(
            &ctx,
            &mut view,
            vec![
                egui::Event::PointerMoved(hit),
                egui::Event::PointerButton {
                    pos: hit,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
        let note_ons: Vec<u64> = view
            .commands
            .iter()
            .filter(|c| c["operation"] == "event.send" && c["event"]["type"] == "note-on")
            .filter_map(|c| c["event"]["note"].as_u64())
            .collect();
        assert!(
            note_ons.len() >= 4,
            "expected Cm9 chord pad to emit >=4 note-on events, got {note_ons:?}"
        );
    }
}
