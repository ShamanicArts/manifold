//! Rich House UI widgets for `manifold-ui` (`adsr`, `scope`, `spectrum`,
//! `loudness`, `chord-pads`, and scale-aware music theory helpers), matching
//! `@shamanicarts/manifold-ui-web` 1:1 across browser and native plug-ins.

use crate::theme::{PalettePair, Theme};
use crate::widgets::{
    apply_monitor_accessibility, brighten, draw_focus_ring, parse_hex, resolve_palette,
};
use crate::{Component, Parameter, ViewAnalysis};
use egui::{Align2, Color32, FontId, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Vec2};

pub const NOTE_NAMES: [&str; 12] = [
    "C", "C#", "D", "Eb", "E", "F", "F#", "G", "Ab", "A", "Bb", "B",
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

fn classify_chord(root_pc: u8, notes: &[u8], chord_set: &str) -> (&'static str, bool, bool) {
    let mut pcs = [false; 12];
    for &n in notes {
        pcs[((n + 12 - (root_pc % 12)) % 12) as usize] = true;
    }
    let has_min3 = pcs[3];
    let has_maj3 = pcs[4];
    let has_dim5 = pcs[6] && !pcs[7];
    let has_aug5 = pcs[8] && !pcs[7];
    let has_min7 = pcs[10];
    let has_maj7 = pcs[11];
    let has_9 = pcs[2];
    let has_flat9 = pcs[1];
    let has_11 = pcs[5];

    if chord_set == "sus" && !has_min3 && !has_maj3 {
        let q = if has_11 {
            if has_min7 { "7sus4" } else { "sus4" }
        } else if has_9 {
            "sus2"
        } else {
            "sus"
        };
        return (q, false, false);
    }
    if has_min3 && has_dim5 {
        let q = if has_min7 { "m7b5" } else { "dim" };
        return (q, true, true);
    }
    if has_min3 {
        let q = if has_11 && has_min7 {
            "m11"
        } else if has_9 && has_min7 {
            "m9"
        } else if has_flat9 && has_min7 {
            "m7b9"
        } else if has_maj7 {
            "mMaj7"
        } else if has_min7 {
            "m7"
        } else {
            "m"
        };
        return (q, true, false);
    }
    if has_maj3 {
        let q = if has_aug5 {
            if has_maj7 { "maj7#5" } else { "aug" }
        } else if has_11 && has_maj7 {
            "maj11"
        } else if has_9 && has_maj7 {
            "maj9"
        } else if has_9 && has_min7 {
            "9"
        } else if has_flat9 && has_min7 {
            "7b9"
        } else if has_maj7 {
            "maj7"
        } else if has_min7 {
            "7"
        } else {
            ""
        };
        return (q, false, false);
    }
    let q = if has_11 {
        "sus4"
    } else if has_9 {
        "sus2"
    } else {
        "5"
    };
    (q, false, false)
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
        "classic-7ths" | "sevenths" => &[0, 2, 4, 6],
        "extended-11ths" | "elevenths" => &[0, 2, 6, 8, 10],
        _ => &[0, 2, 6, 8], // dub-9ths (matches chord-pads.js 1:1)
    };

    let mut pads = Vec::with_capacity(n);
    for deg in 0..n {
        let mut raw_notes = Vec::with_capacity(degree_steps.len());
        for &step in degree_steps {
            let idx = deg + step;
            let oct_shift = (idx / n) as i32 * 12;
            let semi = intervals[idx % n] as i32 + oct_shift;
            let midi = (base_midi + semi).clamp(24, 108) as u8;
            if !raw_notes.contains(&midi) {
                raw_notes.push(midi);
            }
        }
        let first = raw_notes.first().copied().unwrap_or(60);
        let mut notes: Vec<u8> = raw_notes
            .into_iter()
            .enumerate()
            .map(|(i, m)| if i > 0 && m > first + 19 { m - 12 } else { m })
            .collect();
        notes.sort_unstable();
        notes.dedup();

        let chord_root_pc = notes.first().copied().unwrap_or(60) % 12;
        let (quality, is_minor, is_dim) = classify_chord(chord_root_pc, &notes, chord_set);
        let roman_base = if is_minor {
            romans_lower[deg % 7]
        } else {
            romans_upper[deg % 7]
        };
        let roman = if is_dim {
            format!("{roman_base}°")
        } else {
            roman_base.to_owned()
        };
        let root_name = NOTE_NAMES[chord_root_pc as usize];
        let note_names = notes
            .iter()
            .map(|&m| NOTE_NAMES[(m % 12) as usize])
            .collect::<Vec<_>>()
            .join(" ");
        pads.push(ChordPadSpec {
            degree: roman,
            symbol: format!("{root_name}{quality}"),
            note_names,
            notes,
        });
    }
    pads
}

/// Interactive draggable ADSR envelope curve bound to 4 parameter values.
#[allow(clippy::too_many_arguments)]
pub fn draw_adsr_themed<'a>(
    ui: &mut egui::Ui,
    component: &Component,
    a: &mut Option<(&'a Parameter, f64)>,
    d: &mut Option<(&'a Parameter, f64)>,
    s: &mut Option<(&'a Parameter, f64)>,
    r: &mut Option<(&'a Parameter, f64)>,
    theme: &Theme,
    group_pair: Option<PalettePair>,
) -> (Rect, bool) {
    let height = component.height.unwrap_or(114.0).clamp(84.0, 240.0);
    let (rect, response) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), height),
        Sense::click_and_drag(),
    );

    let mut a_sec = a.map(|(_, v)| v as f32).unwrap_or(0.02).clamp(0.001, 5.0);
    let mut d_sec = d.map(|(_, v)| v as f32).unwrap_or(0.22).clamp(0.001, 5.0);
    let mut s_val = s
        .map(|(p, v)| ((v - p.min) / (p.max - p.min).max(1e-6)).clamp(0.0, 1.0) as f32)
        .unwrap_or(0.65);
    let mut r_sec = r.map(|(_, v)| v as f32).unwrap_or(0.45).clamp(0.001, 10.0);

    let pad_l = 8.0;
    let pad_r = 8.0;
    let pad_t = 20.0;
    let pad_b = 10.0;
    let inner = Rect::from_min_max(
        Pos2::new(rect.left() + pad_l, rect.top() + pad_t),
        Pos2::new(rect.right() - pad_r, rect.bottom() - pad_b),
    );
    let w = inner.width().max(20.0);
    let h = inner.height().max(1.0);
    let hold_sec = 0.45_f32;
    let compute_xs = |a_s: f32, d_s: f32, r_s: f32| -> (f32, f32, f32, f32) {
        let total = (a_s + d_s + hold_sec + r_s).max(0.1);
        let ax = inner.left() + (a_s / total) * w;
        let dx = ax + (d_s / total) * w;
        let sx = dx + (hold_sec / total) * w;
        (ax, dx, sx, total)
    };
    let (ax, dx, sustain_end_x, total_sec) = compute_xs(a_sec, d_sec, r_sec);
    let ay = inner.top();
    let sy = inner.bottom() - s_val * h;

    let mut changed = false;
    let drag_id = ui.id().with("adsr_drag_node");
    let mut active_node: Option<u8> = ui.data(|data| data.get_temp(drag_id));
    if (response.drag_started() || response.clicked())
        && let Some(pos) = response.interact_pointer_pos()
    {
        response.request_focus();
        let p_a = Pos2::new(ax, ay);
        let p_d = Pos2::new(dx, sy);
        let p_s = Pos2::new(sustain_end_x, sy);
        let da = pos.distance(p_a);
        let dd = pos.distance(p_d);
        let ds = pos.distance(p_s);
        let chosen = if da <= dd && da <= ds {
            0
        } else if dd <= ds {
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
                let frac = ((pos.x - inner.left()) / w).clamp(0.002, 0.5);
                a_sec = (frac * total_sec).clamp(0.001, 5.0);
                if let Some((p, v)) = a.as_mut() {
                    *v = f64::from(a_sec).clamp(p.min, p.max);
                    changed = true;
                }
            }
            1 => {
                let frac = ((pos.x - ax) / w).clamp(0.002, 0.6);
                d_sec = (frac * total_sec).clamp(0.001, 5.0);
                s_val = ((inner.bottom() - pos.y) / h).clamp(0.0, 1.0);
                if let Some((p, v)) = d.as_mut() {
                    *v = f64::from(d_sec).clamp(p.min, p.max);
                    changed = true;
                }
                if let Some((p, v)) = s.as_mut() {
                    *v = p.min + f64::from(s_val) * (p.max - p.min);
                    changed = true;
                }
            }
            _ => {
                let frac = ((inner.right() - pos.x) / w).clamp(0.005, 0.8);
                r_sec = (frac * total_sec).clamp(0.001, 10.0);
                if let Some((p, v)) = r.as_mut() {
                    *v = f64::from(r_sec).clamp(p.min, p.max);
                    changed = true;
                }
            }
        }
    }

    let kb_stage_id = ui.id().with("adsr_kb_stage");
    let mut kb_stage: u8 = ui.data(|d| d.get_temp(kb_stage_id)).unwrap_or(0).min(3);
    if response.has_focus() {
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(
                response.id,
                egui::EventFilter {
                    horizontal_arrows: true,
                    vertical_arrows: true,
                    ..Default::default()
                },
            );
        });
        if ui.input(|i| i.key_pressed(egui::Key::ArrowRight)) {
            kb_stage = (kb_stage + 1) % 4;
        }
        if ui.input(|i| i.key_pressed(egui::Key::ArrowLeft)) {
            kb_stage = (kb_stage + 3) % 4;
        }
        if ui.input(|i| i.key_pressed(egui::Key::Num1) || i.key_pressed(egui::Key::A)) {
            kb_stage = 0;
        } else if ui.input(|i| i.key_pressed(egui::Key::Num2) || i.key_pressed(egui::Key::D)) {
            kb_stage = 1;
        } else if ui.input(|i| i.key_pressed(egui::Key::Num3) || i.key_pressed(egui::Key::S)) {
            kb_stage = 2;
        } else if ui.input(|i| i.key_pressed(egui::Key::Num4) || i.key_pressed(egui::Key::R)) {
            kb_stage = 3;
        }
        let step_dir = ui.input(|i| {
            f64::from(i.key_pressed(egui::Key::ArrowUp) as u8)
                - f64::from(i.key_pressed(egui::Key::ArrowDown) as u8)
        });
        let page_dir = ui.input(|i| {
            f64::from(i.key_pressed(egui::Key::PageUp) as u8)
                - f64::from(i.key_pressed(egui::Key::PageDown) as u8)
        });
        let reset =
            ui.input(|i| i.key_pressed(egui::Key::Backspace) || i.key_pressed(egui::Key::Delete));
        let fine = if ui.input(|i| i.modifiers.shift) {
            0.008
        } else {
            0.04
        };
        let delta_norm = step_dir * fine + page_dir * 0.12;
        if delta_norm != 0.0 || reset {
            let slot: &mut Option<(&Parameter, f64)> = match kb_stage {
                0 => a,
                1 => d,
                2 => s,
                _ => r,
            };
            if let Some((p, v)) = slot.as_mut() {
                if reset {
                    *v = p.default.clamp(p.min, p.max);
                } else {
                    *v = (*v + delta_norm * (p.max - p.min)).clamp(p.min, p.max);
                }
                changed = true;
            }
            a_sec = a.map(|(_, v)| v as f32).unwrap_or(a_sec).clamp(0.001, 5.0);
            d_sec = d.map(|(_, v)| v as f32).unwrap_or(d_sec).clamp(0.001, 5.0);
            s_val = s
                .map(|(p, v)| ((v - p.min) / (p.max - p.min).max(1e-6)).clamp(0.0, 1.0) as f32)
                .unwrap_or(s_val);
            r_sec = r.map(|(_, v)| v as f32).unwrap_or(r_sec).clamp(0.001, 10.0);
        }
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            ui.memory_mut(|m| m.surrender_focus(response.id));
        }
        ui.data_mut(|d| d.insert_temp(kb_stage_id, kb_stage));
    }

    let (ax, dx, sustain_end_x, _) = compute_xs(a_sec, d_sec, r_sec);
    let sy = inner.bottom() - s_val * h;
    let rx = inner.right();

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
        Pos2::new(sustain_end_x, sy),
    ]
    .into_iter()
    .enumerate()
    {
        let kb_hit = response.has_focus()
            && match idx {
                0 => kb_stage == 0,
                1 => kb_stage == 1 || kb_stage == 2,
                _ => kb_stage == 3,
            };
        let active = active_node == Some(idx as u8) || kb_hit;
        painter.circle_filled(
            center,
            if active { 5.5 } else { 4.0 },
            if active { accent } else { bg },
        );
        painter.circle_stroke(
            center,
            if active { 5.5 } else { 4.2 },
            Stroke::new(1.8, accent),
        );
    }

    let label = if component.label.is_empty() {
        "ENVELOPE"
    } else {
        &component.label
    };
    let fmt_time = |slot: &Option<(&Parameter, f64)>| -> String {
        match slot {
            Some((_, v)) if *v >= 1.0 => format!("{v:.2}s"),
            Some((_, v)) => format!("{:.0}ms", v * 1000.0),
            None => "—".into(),
        }
    };
    let s_pct = s.map(|(p, v)| ((v - p.min) / (p.max - p.min).max(1e-6) * 100.0).round() as i32);
    let summary_full = format!(
        "A {} · D {} · S {}% · R {}",
        fmt_time(a),
        fmt_time(d),
        s_pct.unwrap_or(65),
        fmt_time(r),
    );
    let summary_compact = format!(
        "A{} D{} S{}% R{}",
        fmt_time(a),
        fmt_time(d),
        s_pct.unwrap_or(65),
        fmt_time(r),
    );
    let title_font = FontId::proportional(10.0);
    let summary_font = FontId::monospace(9.5);
    let inner_header_w = (rect.width() - 16.0).max(20.0);
    let min_gap = 8.0_f32;
    let title_upper = label.to_ascii_uppercase();
    let title_galley_full = painter.layout_no_wrap(title_upper.clone(), title_font.clone(), accent);
    let summary_full_w = painter
        .layout_no_wrap(
            summary_full.clone(),
            summary_font.clone(),
            theme.well_text_muted,
        )
        .size()
        .x;
    let summary_shown = if title_galley_full.size().x + min_gap + summary_full_w <= inner_header_w {
        summary_full.clone()
    } else {
        summary_compact
    };
    let summary_w = painter
        .layout_no_wrap(
            summary_shown.clone(),
            summary_font.clone(),
            theme.well_text_muted,
        )
        .size()
        .x;
    let avail_title_w = inner_header_w - summary_w - min_gap;
    if avail_title_w >= 28.0 {
        let shown_title = if title_galley_full.size().x <= avail_title_w {
            title_upper
        } else {
            let mut acc = String::new();
            for ch in title_upper.chars() {
                let mut cand = acc.clone();
                cand.push(ch);
                cand.push('…');
                let w = painter
                    .layout_no_wrap(cand, title_font.clone(), accent)
                    .size()
                    .x;
                if w > avail_title_w {
                    break;
                }
                acc.push(ch);
            }
            if acc.is_empty() {
                String::new()
            } else {
                acc.push('…');
                acc
            }
        };
        if !shown_title.is_empty() {
            painter.text(
                Pos2::new(rect.left() + 8.0, rect.top() + 5.0),
                Align2::LEFT_TOP,
                shown_title,
                title_font,
                accent,
            );
        }
    }
    painter.text(
        Pos2::new(rect.right() - 8.0, rect.top() + 5.0),
        Align2::RIGHT_TOP,
        &summary_shown,
        summary_font,
        theme.well_text_muted,
    );
    let summary = summary_full;
    let stage_names = ["Attack", "Decay", "Sustain", "Release"];
    let stage_text = if response.has_focus() {
        format!("Selected {}: {summary}", stage_names[kb_stage as usize])
    } else {
        summary
    };
    ui.ctx().accesskit_node_builder(response.id, |builder| {
        builder.set_role(egui::accesskit::Role::Group);
        builder.set_label(label.to_owned());
        builder.set_value(stage_text);
        builder.set_description(
            "Left/Right or 1-4 selects Attack/Decay/Sustain/Release, Up/Down adjusts, Shift fine, Delete resets"
                .to_owned(),
        );
        builder.add_action(egui::accesskit::Action::Focus);
    });
    painter.rect_stroke(rect, cr, Stroke::new(1.0, theme.border), StrokeKind::Inside);
    if response.has_focus() {
        draw_focus_ring(ui.painter(), rect, cr, theme);
    }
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
    let height = component.height.unwrap_or(108.0).clamp(72.0, 220.0);
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::hover());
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
        &readout,
        FontId::monospace(9.5),
        theme.text_muted,
    );
    apply_monitor_accessibility(
        ui,
        &response,
        egui::accesskit::Role::Status,
        label,
        readout,
        Some((f64::from(peak), 0.0, 1.0)),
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
    let height = component.height.unwrap_or(108.0).clamp(72.0, 220.0);
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::hover());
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
        &readout,
        FontId::monospace(9.5),
        theme.text_muted,
    );
    apply_monitor_accessibility(
        ui,
        &response,
        egui::accesskit::Role::Status,
        label,
        readout,
        None,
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
    let height = component.height.unwrap_or(108.0).clamp(72.0, 220.0);
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::hover());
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
    apply_monitor_accessibility(
        ui,
        &response,
        egui::accesskit::Role::Meter,
        label,
        format!("Momentary {m_db:.1} LUFS, Integrated {i_db:.1} LUFS, True Peak {tp_db:.1} dBTP"),
        Some((f64::from(i_db), -60.0, 0.0)),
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
        let root_cb = egui::ComboBox::from_id_salt((&component.id, "root"))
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
        ui.ctx().accesskit_node_builder(root_cb.response.id, |b| {
            b.set_role(egui::accesskit::Role::ComboBox);
            b.set_label("Chord Pads Root".to_owned());
            b.set_value(NOTE_NAMES[(state.root_pc % 12) as usize].to_owned());
        });
        let scale_label = SCALE_IDS
            .iter()
            .find(|(id, _)| *id == state.scale)
            .map(|(_, l)| *l)
            .unwrap_or("Natural Minor");
        let scale_cb = egui::ComboBox::from_id_salt((&component.id, "scale"))
            .width(108.0)
            .selected_text(scale_label)
            .show_ui(ui, |ui| {
                for (id, name) in SCALE_IDS {
                    if ui.selectable_label(state.scale == id, name).clicked() {
                        state.scale = id.to_owned();
                    }
                }
            });
        ui.ctx().accesskit_node_builder(scale_cb.response.id, |b| {
            b.set_role(egui::accesskit::Role::ComboBox);
            b.set_label("Chord Pads Scale".to_owned());
            b.set_value(scale_label.to_owned());
        });
        let set_label = CHORD_SET_IDS
            .iter()
            .find(|(id, _)| *id == state.chord_set)
            .map(|(_, l)| *l)
            .unwrap_or("Dub 9ths");
        let voicing_cb = egui::ComboBox::from_id_salt((&component.id, "voicing"))
            .width(96.0)
            .selected_text(set_label)
            .show_ui(ui, |ui| {
                for (id, name) in CHORD_SET_IDS {
                    if ui.selectable_label(state.chord_set == id, name).clicked() {
                        state.chord_set = id.to_owned();
                    }
                }
            });
        ui.ctx()
            .accesskit_node_builder(voicing_cb.response.id, |b| {
                b.set_role(egui::accesskit::Role::ComboBox);
                b.set_label("Chord Pads Voicing".to_owned());
                b.set_value(set_label.to_owned());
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

    let cursor_id = ui.id().with("chord_pad_cursor");
    let mut kb_cursor: usize = ui
        .data(|d| d.get_temp::<usize>(cursor_id))
        .unwrap_or(0)
        .min(n.saturating_sub(1));
    let mut kb_held_pad: Option<usize> = None;
    if response.has_focus() && n > 0 {
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(
                response.id,
                egui::EventFilter {
                    horizontal_arrows: true,
                    ..Default::default()
                },
            );
        });
        if ui.input(|i| i.key_pressed(egui::Key::ArrowRight)) {
            kb_cursor = (kb_cursor + 1) % n;
        }
        if ui.input(|i| i.key_pressed(egui::Key::ArrowLeft)) {
            kb_cursor = (kb_cursor + n - 1) % n;
        }
        let digit_keys = [
            egui::Key::Num1,
            egui::Key::Num2,
            egui::Key::Num3,
            egui::Key::Num4,
            egui::Key::Num5,
            egui::Key::Num6,
            egui::Key::Num7,
        ];
        for (di, dk) in digit_keys.into_iter().enumerate().take(n) {
            if ui.input(|i| i.key_down(dk) && !i.modifiers.command && !i.modifiers.alt) {
                kb_cursor = di;
                kb_held_pad = Some(di);
            }
        }
        if ui.input(|i| i.key_down(egui::Key::Space) || i.key_down(egui::Key::Enter)) {
            kb_held_pad = Some(kb_cursor);
        }
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            ui.memory_mut(|m| m.surrender_focus(response.id));
        }
        ui.data_mut(|d| d.insert_temp(cursor_id, kb_cursor));
    }

    let primary_down = ui.input(|i| i.pointer.primary_down());
    let desired_pad =
        if primary_down && (response.is_pointer_button_down_on() || response.dragged()) {
            response.interact_pointer_pos().and_then(pad_at)
        } else {
            kb_held_pad
        };

    if response.clicked()
        && !primary_down
        && let Some(idx) = response.interact_pointer_pos().and_then(pad_at)
    {
        response.request_focus();
        kb_cursor = idx;
        ui.data_mut(|d| d.insert_temp(cursor_id, kb_cursor));
        for &note in &pads[idx].notes {
            events.push((note, true));
            events.push((note, false));
        }
    }
    let chord_val = if response.has_focus() && kb_cursor < pads.len() {
        let p = &pads[kb_cursor];
        format!(
            "Pad {} of {}: {} {} ({})",
            kb_cursor + 1,
            pads.len(),
            p.degree,
            p.symbol,
            p.note_names
        )
    } else {
        pads.iter()
            .map(|p| p.symbol.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    };
    ui.ctx().accesskit_node_builder(response.id, |b| {
        b.set_role(egui::accesskit::Role::Group);
        b.set_label(if component.label.is_empty() {
            "Chord Pads".to_owned()
        } else {
            component.label.clone()
        });
        b.set_value(chord_val);
        b.set_description(
            "Left/Right selects chord pad, Space or Enter plays, 1-7 triggers pads".to_owned(),
        );
        b.add_action(egui::accesskit::Action::Focus);
    });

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
        } else if response.has_focus() && kb_cursor == idx {
            theme.accent
        } else if hovered {
            pair.colour
        } else {
            Color32::from_rgba_unmultiplied(pair.colour.r(), pair.colour.g(), pair.colour.b(), 140)
        };
        let stroke_w = if response.has_focus() && kb_cursor == idx {
            2.0
        } else {
            1.0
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
        painter.rect_stroke(cell, cr, Stroke::new(stroke_w, border), StrokeKind::Inside);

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
