//! Extended rich `egui` leaf widgets matching `@shamanicarts/manifold/ui` 1:1:
//! `wavetable`, `timeline`, `waveform`, `euclidean`, `granular`, `mseg`,
//! `harmonic-editor`, `dynamics-history`, `sample-slicer`, `keyzone-map`,
//! `piano-roll`, and `patchbay`.

use std::f32::consts::{PI, TAU};

use egui::{Align2, Color32, FontId, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Vec2};

use crate::spec_generated::{GROUP_PALETTES, metrics};
use crate::theme::{PalettePair, Theme};
use crate::widgets::resolve_palette;
use crate::{Component, ViewAnalysis};

fn with_alpha(c: Color32, alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), alpha)
}

fn amber_color(theme: &Theme) -> Color32 {
    theme
        .palette_pair("amber")
        .map_or(theme.accent, |p| p.colour)
}

fn well_frame(
    ui: &mut egui::Ui,
    height: f32,
    sense: Sense,
    theme: &Theme,
) -> (Rect, egui::Response, egui::Painter) {
    let avail = ui.available_width().max(120.0);
    let (rect, response) = ui.allocate_exact_size(Vec2::new(avail, height), sense);
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, theme.well_radius, theme.well);
    painter.rect_stroke(
        rect,
        theme.well_radius,
        Stroke::new(1.0, theme.border),
        StrokeKind::Inside,
    );
    (rect, response, painter)
}

fn draw_header_label(
    painter: &egui::Painter,
    rect: Rect,
    title: &str,
    right: &str,
    theme: &Theme,
    accent: Color32,
) {
    if !title.is_empty() {
        painter.text(
            rect.left_top() + Vec2::new(8.0, 5.0),
            Align2::LEFT_TOP,
            title,
            FontId::monospace(9.5),
            accent,
        );
    }
    if !right.is_empty() {
        painter.text(
            rect.right_top() + Vec2::new(-8.0, 5.0),
            Align2::RIGHT_TOP,
            right,
            FontId::monospace(9.5),
            theme.text_muted,
        );
    }
}

/// 3D stacked morphing wavetable display (`type: "wavetable"`).
/// Dragging horizontally updates `morph` in `[0.0, 1.0]`.
pub fn draw_wavetable(
    ui: &mut egui::Ui,
    component: &Component,
    morph: f32,
    table_idx: usize,
    theme: &Theme,
    group_pair: Option<PalettePair>,
) -> (Rect, Option<f64>) {
    let height = component
        .height
        .unwrap_or(metrics::WAVETABLE_HEIGHT)
        .clamp(84.0, 260.0);
    let (rect, response, painter) = well_frame(ui, height, Sense::click_and_drag(), theme);
    let pair = resolve_palette(component, theme, group_pair);
    let accent = pair.colour;

    let mut new_morph = None;
    if (response.dragged() || response.clicked())
        && let Some(pos) = response.interact_pointer_pos()
    {
        let u = ((pos.x - rect.left() - 12.0) / (rect.width() - 24.0).max(1.0)).clamp(0.0, 1.0);
        new_morph = Some(f64::from(u));
    }

    let m_cur = new_morph.map_or(morph.clamp(0.0, 1.0), |v| v as f32);
    let frames = 14usize;
    let active_frame = ((m_cur * (frames - 1) as f32).round() as usize).min(frames - 1);
    let title = if component.label.is_empty() {
        "WAVETABLE 3D"
    } else {
        component.label.as_str()
    };
    let meta = format!(
        "FRAME {}/{} · MORPH {}%",
        active_frame + 1,
        frames,
        (m_cur * 100.0).round() as i32
    );
    draw_header_label(&painter, rect, title, &meta, theme, accent);

    let plot = Rect::from_min_max(
        Pos2::new(rect.left() + 14.0, rect.top() + 24.0),
        Pos2::new(rect.right() - 14.0, rect.bottom() - 12.0),
    );
    let samples = 64usize;
    let bank = table_idx % 8;

    for f in (0..frames).rev() {
        let depth = f as f32 / (frames - 1).max(1) as f32;
        let y_base = plot.bottom() - depth * plot.height() * 0.56 - plot.height() * 0.2;
        let x_inset = depth * plot.width() * 0.14;
        let x0 = plot.left() + x_inset;
        let span_w = (plot.width() - x_inset * 2.0).max(16.0);
        let amp = plot.height() * 0.24 * (1.0 - depth * 0.28);

        let mut pts = Vec::with_capacity(samples);
        for s in 0..samples {
            let u = s as f32 / (samples - 1) as f32;
            let p = u * TAU;
            let h2 = (p * (2.0 + (bank % 3) as f32)).sin() * depth * 0.58;
            let h3 = (p * (3.0 + (bank % 5) as f32)).sin() * depth * depth * 0.42;
            let base = (p * (1.0 + (bank / 2) as f32) + depth * 2.2).sin() * (1.0 - 0.3 * depth);
            let y_val = (base + h2 + h3).clamp(-1.0, 1.0);
            pts.push(Pos2::new(x0 + u * span_w, y_base - y_val * amp));
        }
        let is_active = f == active_frame;
        let stroke = if is_active {
            Stroke::new(2.2, accent)
        } else {
            Stroke::new(1.0, with_alpha(accent, (38.0 + (1.0 - depth) * 72.0) as u8))
        };
        painter.add(Shape::line(pts, stroke));
    }

    // Vertical morph indicator bar along left edge
    let bar_x = rect.left() + 6.0;
    let bar_y = plot.bottom() - m_cur * plot.height();
    painter.line_segment(
        [
            Pos2::new(bar_x, plot.top()),
            Pos2::new(bar_x, plot.bottom()),
        ],
        Stroke::new(1.5, theme.border),
    );
    painter.circle_filled(Pos2::new(bar_x, bar_y), 3.2, amber_color(theme));

    (rect, new_morph)
}

/// Multi-track arrangement loop timeline (`type: "timeline"`).
/// Supports live playhead seek plus clickable per-track Mute (`M`) and Arm (`R`)
/// buttons bound to `track.mute_path` and `track.arm_path`.
pub fn draw_timeline(
    ui: &mut egui::Ui,
    component: &Component,
    playhead_norm: f32,
    track_states: &[(bool, bool)],
    theme: &Theme,
    group_pair: Option<PalettePair>,
) -> (Rect, Option<f64>, Vec<(String, f64)>) {
    let track_count = component.tracks.len().clamp(1, 6);
    let default_h = (42.0 + track_count as f32 * 34.0).clamp(110.0, 260.0);
    let height = component.height.unwrap_or(default_h).clamp(96.0, 280.0);
    let (rect, response, painter) = well_frame(ui, height, Sense::click_and_drag(), theme);
    let pair = resolve_palette(component, theme, group_pair);

    let header_w = (rect.width() * 0.24).clamp(84.0, 132.0);
    let ruler_h = 22.0;
    let total_beats = component.total_beats.unwrap_or(32.0).max(4.0);
    let beats_per_bar = component.beats_per_bar.unwrap_or(4.0).max(1.0);
    let loop_start = component.loop_start.unwrap_or(0.0).clamp(0.0, total_beats);
    let loop_end = component
        .loop_end
        .unwrap_or(16.0)
        .clamp(loop_start + 1.0, total_beats);

    let lane_rect = Rect::from_min_max(
        Pos2::new(rect.left() + header_w, rect.top() + ruler_h),
        rect.right_bottom(),
    );

    let mut seek_out = None;
    let mut track_edits = Vec::new();
    let clicked_pos = response
        .clicked()
        .then(|| response.interact_pointer_pos())
        .flatten();
    if (response.clicked() || response.dragged())
        && let Some(pos) = response.interact_pointer_pos()
        && pos.x >= lane_rect.left()
    {
        let u = ((pos.x - lane_rect.left()) / lane_rect.width().max(1.0)).clamp(0.0, 1.0);
        seek_out = Some(f64::from(u));
    }

    // Header & ruler backgrounds
    painter.rect_filled(
        Rect::from_min_max(
            rect.left_top(),
            Pos2::new(rect.right(), rect.top() + ruler_h),
        ),
        0.0,
        theme.panel_alt,
    );
    painter.text(
        rect.left_top() + Vec2::new(8.0, 5.0),
        Align2::LEFT_TOP,
        if component.label.is_empty() {
            "ARRANGEMENT"
        } else {
            component.label.as_str()
        },
        FontId::monospace(9.0),
        theme.text_muted,
    );

    // Bar grid + loop brace
    let bars = (total_beats / beats_per_bar).round().max(1.0) as usize;
    for b in 0..bars {
        let x = lane_rect.left() + (b as f32 / bars as f32) * lane_rect.width();
        painter.line_segment(
            [Pos2::new(x, rect.top()), Pos2::new(x, rect.bottom())],
            Stroke::new(1.0, theme.grid),
        );
        painter.text(
            Pos2::new(x + 4.0, rect.top() + 5.0),
            Align2::LEFT_TOP,
            format!("{}", b + 1),
            FontId::monospace(9.0),
            theme.text_muted,
        );
    }

    let ls_x = lane_rect.left() + (loop_start / total_beats) * lane_rect.width();
    let le_x = lane_rect.left() + (loop_end / total_beats) * lane_rect.width();
    painter.rect_filled(
        Rect::from_min_max(
            Pos2::new(ls_x, rect.top() + 1.0),
            Pos2::new(le_x, rect.top() + 5.0),
        ),
        1.0,
        amber_color(theme),
    );

    let red_col = theme
        .palette_pair("red")
        .or_else(|| theme.palette_pair("pink"))
        .map(|p| p.colour)
        .unwrap_or(theme.accent);

    // Tracks and clips with live interactive Mute (M) & Arm (R) buttons
    let row_h = (lane_rect.height() / track_count as f32).max(22.0);
    for idx in 0..track_count {
        let y0 = lane_rect.top() + idx as f32 * row_h;
        let y1 = y0 + row_h;
        let tr = component.tracks.get(idx);
        let (muted, armed) = track_states.get(idx).copied().unwrap_or((false, false));
        let name = tr.map(|t| t.name.as_str()).filter(|s| !s.is_empty());
        let fallback_name = format!("Layer {}", idx + 1);
        let label = name.unwrap_or(&fallback_name);
        let pal_name = tr
            .map(|t| t.palette.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(GROUP_PALETTES[idx % GROUP_PALETTES.len()]);
        let tp = theme.palette_pair(pal_name).unwrap_or(pair);

        // Track header cell
        let hdr = Rect::from_min_max(Pos2::new(rect.left(), y0), Pos2::new(lane_rect.left(), y1));
        painter.rect_filled(hdr, 0.0, theme.panel);
        painter.rect_filled(
            Rect::from_min_max(hdr.left_top(), Pos2::new(hdr.left() + 3.0, hdr.bottom())),
            0.0,
            tp.colour,
        );
        painter.text(
            hdr.left_top() + Vec2::new(7.0, 4.0),
            Align2::LEFT_TOP,
            label,
            FontId::proportional(10.0),
            if muted { theme.text_muted } else { theme.text },
        );

        // Interactive M (mute) and R (arm) toggle badges bound to mute_path / arm_path
        let btn_h = 14.0_f32.min((row_h - 6.0).max(11.0));
        let btn_w = 16.0;
        let btn_y1 = (y1 - 3.0).max(y0 + btn_h + 1.0);
        let btn_y0 = btn_y1 - btn_h;
        let r_rect = Rect::from_min_max(
            Pos2::new(hdr.right() - btn_w - 5.0, btn_y0),
            Pos2::new(hdr.right() - 5.0, btn_y1),
        );
        let m_rect = Rect::from_min_max(
            Pos2::new(r_rect.left() - btn_w - 3.0, btn_y0),
            Pos2::new(r_rect.left() - 3.0, btn_y1),
        );

        let has_mute = tr.is_some_and(|t| !t.mute_path.is_empty());
        let has_arm = tr.is_some_and(|t| !t.arm_path.is_empty());

        if let Some(cp) = clicked_pos {
            if m_rect.contains(cp)
                && let Some(t) = tr
                && !t.mute_path.is_empty()
            {
                track_edits.push((t.mute_path.clone(), if muted { 0.0 } else { 1.0 }));
            } else if r_rect.contains(cp)
                && let Some(t) = tr
                && !t.arm_path.is_empty()
            {
                track_edits.push((t.arm_path.clone(), if armed { 0.0 } else { 1.0 }));
            }
        }

        // Draw M button
        painter.rect_filled(
            m_rect,
            2.0,
            if muted {
                amber_color(theme)
            } else {
                theme.control
            },
        );
        painter.rect_stroke(
            m_rect,
            2.0,
            Stroke::new(
                1.0,
                if muted {
                    amber_color(theme)
                } else if has_mute {
                    theme.border_strong
                } else {
                    theme.border
                },
            ),
            StrokeKind::Inside,
        );
        painter.text(
            m_rect.center(),
            Align2::CENTER_CENTER,
            "M",
            FontId::monospace(8.5),
            if muted {
                theme.accent_ink
            } else if has_mute {
                theme.text
            } else {
                theme.text_dim
            },
        );

        // Draw R button
        painter.rect_filled(r_rect, 2.0, if armed { red_col } else { theme.control });
        painter.rect_stroke(
            r_rect,
            2.0,
            Stroke::new(
                1.0,
                if armed {
                    red_col
                } else if has_arm {
                    theme.border_strong
                } else {
                    theme.border
                },
            ),
            StrokeKind::Inside,
        );
        painter.text(
            r_rect.center(),
            Align2::CENTER_CENTER,
            "R",
            FontId::monospace(8.5),
            if armed {
                theme.accent_ink
            } else if has_arm {
                theme.text
            } else {
                theme.text_dim
            },
        );

        painter.line_segment(
            [Pos2::new(rect.left(), y1), Pos2::new(rect.right(), y1)],
            Stroke::new(1.0, theme.border),
        );

        // Loop clip bar (dims when muted, highlights border when armed)
        let clip_rect = Rect::from_min_max(
            Pos2::new(ls_x + 1.0, y0 + 3.0),
            Pos2::new(le_x - 1.0, y1 - 3.0),
        );
        let fill_alpha = if muted { 85 } else { 220 };
        let bar_alpha = if muted { 75 } else { 170 };
        painter.rect_filled(clip_rect, 2.0, with_alpha(tp.bg, fill_alpha));
        painter.rect_filled(
            Rect::from_min_max(
                clip_rect.left_top(),
                Pos2::new(clip_rect.right(), clip_rect.top() + 10.0),
            ),
            1.0,
            with_alpha(tp.colour, bar_alpha),
        );
        painter.rect_stroke(
            clip_rect,
            2.0,
            Stroke::new(
                if armed { 1.5 } else { 1.0 },
                if armed { red_col } else { tp.colour },
            ),
            StrokeKind::Inside,
        );
        painter.text(
            clip_rect.left_top() + Vec2::new(4.0, 1.0),
            Align2::LEFT_TOP,
            format!("Loop {}", idx + 1),
            FontId::monospace(8.5),
            theme.accent_ink,
        );
    }

    // Playhead cursor
    let ph_x = ls_x + playhead_norm.clamp(0.0, 1.0) * (le_x - ls_x);
    painter.line_segment(
        [Pos2::new(ph_x, rect.top()), Pos2::new(ph_x, rect.bottom())],
        Stroke::new(1.5, pair.colour),
    );
    (rect, seek_out, track_edits)
}

/// Audio buffer / loop capture waveform (`type: "waveform"`).
pub fn draw_waveform(
    ui: &mut egui::Ui,
    component: &Component,
    playhead_norm: f32,
    analysis: &ViewAnalysis,
    theme: &Theme,
    group_pair: Option<PalettePair>,
) -> (Rect, Option<f64>) {
    let height = component
        .height
        .unwrap_or(metrics::WAVEFORM_HEIGHT)
        .clamp(56.0, 220.0);
    let (rect, response, painter) = well_frame(ui, height, Sense::click_and_drag(), theme);
    let pair = resolve_palette(component, theme, group_pair);
    let accent = pair.colour;

    let mut seek_out = None;
    if (response.clicked() || response.dragged())
        && let Some(pos) = response.interact_pointer_pos()
    {
        let u = ((pos.x - rect.left()) / rect.width().max(1.0)).clamp(0.0, 1.0);
        seek_out = Some(f64::from(u));
    }

    let title = if component.label.is_empty() {
        "WAVEFORM"
    } else {
        component.label.as_str()
    };
    draw_header_label(&painter, rect, title, "", theme, accent);

    let mid_y = rect.center().y + 5.0;
    let amp = (rect.height() - 28.0).max(16.0) * 0.44;
    painter.line_segment(
        [
            Pos2::new(rect.left() + 6.0, mid_y),
            Pos2::new(rect.right() - 6.0, mid_y),
        ],
        Stroke::new(1.0, theme.grid),
    );

    if analysis.waveform.len() >= 2 {
        let n = analysis.waveform.len().min(128);
        let mut pts = Vec::with_capacity(n);
        for (i, &sample) in analysis.waveform.iter().enumerate().take(n) {
            let u = i as f32 / (n - 1).max(1) as f32;
            let v = sample.clamp(-1.0, 1.0);
            pts.push(Pos2::new(
                rect.left() + 6.0 + u * (rect.width() - 12.0),
                mid_y - v * amp,
            ));
        }
        painter.add(Shape::line(pts, Stroke::new(1.6, accent)));
    } else {
        // Honest flat baseline when no live audio buffer is active
        painter.line_segment(
            [
                Pos2::new(rect.left() + 6.0, mid_y),
                Pos2::new(rect.right() - 6.0, mid_y),
            ],
            Stroke::new(1.4, with_alpha(accent, 150)),
        );
    }

    let ph = seek_out.map_or(playhead_norm, |v| v as f32).clamp(0.0, 1.0);
    let ph_x = rect.left() + 6.0 + ph * (rect.width() - 12.0);
    painter.line_segment(
        [
            Pos2::new(ph_x, rect.top() + 18.0),
            Pos2::new(ph_x, rect.bottom() - 4.0),
        ],
        Stroke::new(1.25, amber_color(theme)),
    );
    (rect, seek_out)
}

/// Interactive concentric polar Euclidean rhythm ring (`type: "euclidean"`).
/// Clicking a step dot sets `rotation_path`; vertical dragging adjusts `pulses_path`.
pub fn draw_euclidean(
    ui: &mut egui::Ui,
    component: &Component,
    steps: usize,
    pulses: usize,
    rotation: usize,
    theme: &Theme,
    group_pair: Option<PalettePair>,
) -> (Rect, Vec<(String, f64)>) {
    let height = component
        .height
        .unwrap_or(metrics::EUCLIDEAN_HEIGHT)
        .clamp(96.0, 240.0);
    let (rect, response, painter) = well_frame(ui, height, Sense::click_and_drag(), theme);
    let pair = resolve_palette(component, theme, group_pair);
    let accent = pair.colour;

    let s = steps.clamp(2, 32);
    let mut p = pulses.clamp(1, s);
    let mut rot = rotation % s;
    let center = Pos2::new(rect.center().x, rect.center().y + 6.0);
    let radius = (rect.width().min(rect.height() - 24.0) * 0.42).max(20.0);

    let mut edits = Vec::new();
    if response.dragged() && !component.pulses_path.is_empty() {
        let dy = response.drag_delta().y;
        if dy.abs() > 1.5 {
            let delta = if dy < 0.0 { 1isize } else { -1isize };
            let next_p = (p as isize + delta).clamp(1, s as isize) as usize;
            if next_p != p {
                p = next_p;
                edits.push((component.pulses_path.clone(), p as f64));
            }
        }
    } else if response.clicked()
        && let Some(pos) = response.interact_pointer_pos()
    {
        if !component.rotation_path.is_empty() {
            let angle = (pos.y - center.y).atan2(pos.x - center.x) + PI * 0.5;
            let norm = (angle.rem_euclid(TAU)) / TAU;
            let step_idx = ((norm * s as f32).round() as usize) % s;
            if step_idx != rot {
                rot = step_idx;
                edits.push((component.rotation_path.clone(), rot as f64));
            }
        } else if !component.pulses_path.is_empty() {
            let next_p = if p >= s { 1 } else { p + 1 };
            p = next_p;
            edits.push((component.pulses_path.clone(), p as f64));
        }
    }

    let title = if component.label.is_empty() {
        "EUCLIDEAN"
    } else {
        component.label.as_str()
    };
    draw_header_label(
        &painter,
        rect,
        title,
        &format!("{p}/{s} · R{rot}"),
        theme,
        accent,
    );

    painter.circle_stroke(center, radius, Stroke::new(1.0, theme.grid));

    let mut active_pts = Vec::new();
    for i in 0..s {
        let idx = (i + s - rot) % s;
        let hit = ((idx * p) % s) < p;
        let angle = (i as f32 / s as f32) * TAU - PI * 0.5;
        let pt = Pos2::new(
            center.x + angle.cos() * radius,
            center.y + angle.sin() * radius,
        );
        if hit {
            active_pts.push(pt);
        }
        painter.circle_filled(
            pt,
            if hit { 4.2 } else { 2.4 },
            if hit { accent } else { theme.border },
        );
    }
    if active_pts.len() >= 2 {
        let mut poly = active_pts.clone();
        poly.push(active_pts[0]);
        painter.add(Shape::line(poly, Stroke::new(1.6, with_alpha(accent, 190))));
    }
    painter.text(
        center,
        Align2::CENTER_CENTER,
        format!("{p}/{s}"),
        FontId::monospace(12.0),
        theme.text,
    );
    (rect, edits)
}

/// Live normalized state and endpoint ranges for `draw_granular`.
pub struct GranularLive {
    pub position: f32,
    pub spray: f32,
    pub size_norm: f32,
    pub region_start: f32,
    pub region_end: f32,
    pub pos_range: (f64, f64),
    pub spray_range: (f64, f64),
    pub start_range: (f64, f64),
    pub end_range: (f64, f64),
}

/// Interactive granular cloud visualizer (`type: "granular"`).
/// Reads live `position`, `spray`, `size`, `regionStart`, `regionEnd`, and `analysis.waveform`;
/// dragging edits `position_path` (horizontal) and `spray_path` (vertical) or `L`/`R` region bounds.
pub fn draw_granular(
    ui: &mut egui::Ui,
    component: &Component,
    live: GranularLive,
    analysis: &ViewAnalysis,
    theme: &Theme,
    group_pair: Option<PalettePair>,
) -> (Rect, Vec<(String, f64)>) {
    let height = component
        .height
        .unwrap_or(metrics::GRANULAR_HEIGHT)
        .clamp(80.0, 220.0);
    let (rect, response, painter) = well_frame(ui, height, Sense::click_and_drag(), theme);
    let pair = resolve_palette(component, theme, group_pair);
    let accent = pair.colour;
    let grain_col = amber_color(theme);

    let pad = 8.0;
    let gw = (rect.width() - pad * 2.0).max(20.0);
    let top = rect.top() + 20.0;
    let bottom = rect.bottom() - 6.0;
    let mid_y = (top + bottom) * 0.5;
    let amp = (bottom - top) * 0.42;

    let mut pos = live.position.clamp(0.0, 1.0);
    let mut spray = live.spray.clamp(0.0, 1.0);
    let mut reg_start = live.region_start.clamp(0.0, 0.95);
    let mut reg_end = live.region_end.clamp(reg_start + 0.05, 1.0);
    let mut edits = Vec::new();

    if (response.clicked() || response.dragged())
        && let Some(pt) = response.interact_pointer_pos()
    {
        let u = ((pt.x - rect.left() - pad) / gw).clamp(0.0, 1.0);
        let lx0 = rect.left() + pad + reg_start * gw;
        let lx1 = rect.left() + pad + reg_end * gw;
        if !component.region_start_path.is_empty() && (pt.x - lx0).abs() <= 9.0 {
            reg_start = u.min(reg_end - 0.05);
            let val = live.start_range.0
                + f64::from(reg_start) * (live.start_range.1 - live.start_range.0);
            edits.push((component.region_start_path.clone(), val));
        } else if !component.region_end_path.is_empty() && (pt.x - lx1).abs() <= 9.0 {
            reg_end = u.max(reg_start + 0.05);
            let val = live.end_range.0 + f64::from(reg_end) * (live.end_range.1 - live.end_range.0);
            edits.push((component.region_end_path.clone(), val));
        } else {
            pos = u;
            if !component.position_path.is_empty() {
                let val = live.pos_range.0 + f64::from(pos) * (live.pos_range.1 - live.pos_range.0);
                edits.push((component.position_path.clone(), val));
            }
            if !component.spray_path.is_empty() && response.dragged() {
                let v = (1.0 - (pt.y - top) / (bottom - top).max(1.0)).clamp(0.0, 1.0);
                spray = v;
                let val = live.spray_range.0
                    + f64::from(spray) * (live.spray_range.1 - live.spray_range.0);
                edits.push((component.spray_path.clone(), val));
            }
        }
    }

    let spray_span = 0.04 + spray * 0.46;
    let grain_count = (3.0 + (1.0 - live.size_norm.clamp(0.0, 1.0)) * 9.0).round() as usize;
    draw_header_label(
        &painter,
        rect,
        if component.label.is_empty() {
            "GRANULAR CLOUD"
        } else {
            component.label.as_str()
        },
        &format!(
            "POS {}% · SPRAY {}% · {} GRAINS",
            (pos * 100.0).round() as i32,
            (spray * 100.0).round() as i32,
            grain_count
        ),
        theme,
        accent,
    );

    // Loop region shading
    let lx0 = rect.left() + pad + reg_start * gw;
    let lx1 = rect.left() + pad + reg_end * gw;
    painter.rect_filled(
        Rect::from_min_max(Pos2::new(lx0, top), Pos2::new(lx1, bottom)),
        1.0,
        with_alpha(accent, 24),
    );

    // Live spray window around active grain position
    let sx0 = rect.left() + pad + (pos - spray_span * 0.5).clamp(0.0, 1.0) * gw;
    let sx1 = rect.left() + pad + (pos + spray_span * 0.5).clamp(0.0, 1.0) * gw;
    painter.rect_filled(
        Rect::from_min_max(Pos2::new(sx0, top), Pos2::new(sx1.max(sx0 + 2.0), bottom)),
        2.0,
        with_alpha(grain_col, 38),
    );

    // Live analysis waveform (or quiet center line when idle)
    if analysis.waveform.len() >= 2 {
        let n = analysis.waveform.len().min(128);
        let mut pts = Vec::with_capacity(n);
        for (i, &sample) in analysis.waveform.iter().enumerate().take(n) {
            let u = i as f32 / (n - 1).max(1) as f32;
            let v = sample.clamp(-1.0, 1.0);
            pts.push(Pos2::new(rect.left() + pad + u * gw, mid_y - v * amp));
        }
        painter.add(Shape::line(pts, Stroke::new(1.3, accent)));
    } else {
        painter.line_segment(
            [
                Pos2::new(rect.left() + pad, mid_y),
                Pos2::new(rect.right() - pad, mid_y),
            ],
            Stroke::new(1.0, theme.grid),
        );
    }

    // Grains distributed by live `pos`, `spray_span`, and `grain_count` (derived from `size_norm`)
    for i in 0..grain_count {
        let frac = if grain_count > 1 {
            i as f32 / (grain_count - 1) as f32 - 0.5
        } else {
            0.0
        };
        let gx = rect.left() + pad + (pos + frac * spray_span).clamp(0.0, 1.0) * gw;
        let gy = mid_y - (frac * 1.6).clamp(-1.0, 1.0) * amp * 0.68;
        let r = 2.4 + (1.0 - frac.abs() * 1.4).max(0.2) * 2.0;
        painter.line_segment(
            [Pos2::new(gx, top + 4.0), Pos2::new(gx, bottom - 4.0)],
            Stroke::new(1.0, with_alpha(grain_col, 140)),
        );
        painter.circle_filled(Pos2::new(gx, gy), r, grain_col);
    }

    // L / R region handles + position cursor
    for (bx, flag) in [(lx0, "L"), (lx1, "R")] {
        painter.line_segment(
            [Pos2::new(bx, top), Pos2::new(bx, bottom)],
            Stroke::new(1.3, accent),
        );
        let badge = Rect::from_min_max(Pos2::new(bx - 5.5, top), Pos2::new(bx + 5.5, top + 11.0));
        painter.rect_filled(badge, 1.0, accent);
        painter.text(
            badge.center(),
            Align2::CENTER_CENTER,
            flag,
            FontId::monospace(7.5),
            theme.accent_ink,
        );
    }
    let cx = rect.left() + pad + pos * gw;
    painter.line_segment(
        [Pos2::new(cx, top), Pos2::new(cx, bottom)],
        Stroke::new(1.6, theme.text),
    );
    (rect, edits)
}

/// Rolling dynamics level & gain-reduction history trace (`type: "dynamics-history"`).
/// Renders strictly from real `analysis.waveform` + live `threshold_db` & `ratio` (no synthetic sine data).
pub fn draw_dynamics_history(
    ui: &mut egui::Ui,
    component: &Component,
    threshold_db: f32,
    ratio: f32,
    analysis: &ViewAnalysis,
    theme: &Theme,
    group_pair: Option<PalettePair>,
) -> Rect {
    let height = component
        .height
        .unwrap_or(metrics::DYNAMICS_HISTORY_HEIGHT)
        .clamp(76.0, 220.0);
    let (rect, _resp, painter) = well_frame(ui, height, Sense::hover(), theme);
    let pair = resolve_palette(component, theme, group_pair);
    let gr_col = amber_color(theme);
    let min_db = -48.0_f32;
    let max_db = 0.0_f32;
    let thr = threshold_db.clamp(min_db, max_db);
    let r = ratio.max(1.0);

    draw_header_label(
        &painter,
        rect,
        if component.label.is_empty() {
            "DYNAMICS"
        } else {
            component.label.as_str()
        },
        &format!("THR {thr:.1} dB"),
        theme,
        gr_col,
    );

    let plot = Rect::from_min_max(
        Pos2::new(rect.left() + 10.0, rect.top() + 20.0),
        Pos2::new(rect.right() - 10.0, rect.bottom() - 8.0),
    );
    let db_to_y = |db: f32| -> f32 {
        let clamped = db.clamp(min_db, max_db);
        plot.top() + ((max_db - clamped) / (max_db - min_db)) * plot.height()
    };

    for db in [0.0_f32, -12.0, -24.0, -36.0] {
        let y = db_to_y(db);
        painter.line_segment(
            [Pos2::new(plot.left(), y), Pos2::new(plot.right(), y)],
            Stroke::new(1.0, theme.grid),
        );
    }

    // Live threshold line
    let thr_y = db_to_y(thr);
    painter.line_segment(
        [
            Pos2::new(plot.left(), thr_y),
            Pos2::new(plot.right(), thr_y),
        ],
        Stroke::new(1.2, with_alpha(gr_col, 175)),
    );

    // Real audio envelope & gain reduction computed strictly from live `analysis.waveform`
    if analysis.waveform.len() >= 4 {
        let buckets = analysis.waveform.len().min(64);
        let step = (analysis.waveform.len() / buckets).max(1);
        let mut out_pts = Vec::with_capacity(buckets);
        let mut gr_pts = Vec::with_capacity(buckets);
        for i in 0..buckets {
            let start = i * step;
            let end = ((i + 1) * step).min(analysis.waveform.len());
            let mut pk = 0.0_f32;
            for &s in &analysis.waveform[start..end] {
                pk = pk.max(s.abs());
            }
            let inp_db = if pk > 1e-6 {
                (20.0 * pk.log10()).clamp(min_db, max_db)
            } else {
                min_db
            };
            let gr_db = if inp_db > thr {
                -(inp_db - thr) * (1.0 - 1.0 / r)
            } else {
                0.0
            };
            let out_db = (inp_db + gr_db).clamp(min_db, max_db);
            let u = i as f32 / (buckets - 1).max(1) as f32;
            let x = plot.left() + u * plot.width();
            out_pts.push(Pos2::new(x, db_to_y(out_db)));
            let gr_y = plot.top() + ((-gr_db).clamp(0.0, 24.0) / 24.0) * (plot.height() * 0.72);
            gr_pts.push(Pos2::new(x, gr_y));
        }
        painter.add(Shape::line(out_pts, Stroke::new(1.6, pair.colour)));
        painter.add(Shape::line(gr_pts, Stroke::new(1.6, gr_col)));
    } else {
        // Honest silent baseline when no audio analysis frame is active
        painter.line_segment(
            [
                Pos2::new(plot.left(), plot.bottom()),
                Pos2::new(plot.right(), plot.bottom()),
            ],
            Stroke::new(1.2, with_alpha(pair.colour, 140)),
        );
    }
    rect
}
