//! Dedicated Looper UI pack `egui` widgets (`manifold_ui::widgets_looper`).
//!
//! Circular looper playhead donuts (`draw_loop_donut`) and audio buffer / loop
//! capture waveforms (`draw_waveform`) live here — strictly separated from core
//! parameter controls (`widgets.rs`, `widgets_pro.rs`).

use std::f32::consts::{FRAC_PI_2, TAU};

use egui::{Align2, Color32, FontId, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Vec2};

use crate::spec_generated::metrics;
use crate::theme::{PalettePair, Theme};
use crate::widgets::{draw_focus_ring, resolve_palette};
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
    painter.text(
        Pos2::new(rect.left() + 8.0, rect.top() + 5.0),
        Align2::LEFT_TOP,
        title,
        FontId::monospace(9.5),
        accent,
    );
    if !right.is_empty() {
        painter.text(
            Pos2::new(rect.right() - 8.0, rect.top() + 5.0),
            Align2::RIGHT_TOP,
            right,
            FontId::monospace(9.0),
            theme.well_text_muted,
        );
    }
}

/// Transport/capture state for a circular looper ring (`draw_loop_donut`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LoopDonutState {
    #[default]
    Idle,
    Armed,
    Recording,
    Overdubbing,
    Playing,
}

/// Spec for a circular looper waveform & scrub playhead ring (`draw_loop_donut`).
#[derive(Clone, Copy, Debug)]
pub struct LoopDonutSpec<'a> {
    pub label: &'a str,
    pub playhead: f32,
    pub peaks: &'a [f32],
    pub state: LoopDonutState,
    pub size: f32,
    pub accent: Option<Color32>,
}

/// Circular looper waveform & scrub playhead ring (looper-only — never a core parameter knob).
///
/// Renders radial peak bars inside an annular well, a circular playhead needle,
/// state-coded border/ring tint (`Recording` = `theme.err`, `Overdubbing`/`Armed` = `theme.warn`),
/// and returns `(rect, Some(new_playhead_0_to_1))` whenever the user scrubs the ring.
pub fn draw_loop_donut(
    ui: &mut egui::Ui,
    spec: &LoopDonutSpec<'_>,
    theme: &Theme,
) -> (Rect, Option<f64>) {
    let label = spec.label;
    let playhead_norm = spec.playhead;
    let peaks = spec.peaks;
    let state = spec.state;
    let diameter = spec.size.clamp(56.0, 240.0);
    let accent_override = spec.accent;
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(diameter), Sense::click_and_drag());
    let painter = ui.painter_at(rect);

    let center = rect.center();
    let outer_r = diameter * 0.44;
    let inner_r = outer_r * 0.56;
    let mid_r = (outer_r + inner_r) * 0.5;

    let mut seek_out = None;
    if (response.clicked() || response.dragged())
        && let Some(pos) = response.interact_pointer_pos()
    {
        response.request_focus();
        let dx = pos.x - center.x;
        let dy = pos.y - center.y;
        let mut ang = dy.atan2(dx) + FRAC_PI_2;
        if ang < 0.0 {
            ang += TAU;
        }
        seek_out = Some(f64::from((ang / TAU).clamp(0.0, 1.0)));
    }

    let ph = seek_out.map_or(playhead_norm, |v| v as f32).clamp(0.0, 1.0);
    let base_colour = accent_override.unwrap_or(theme.accent);
    let ring_colour = match state {
        LoopDonutState::Recording => theme.err,
        LoopDonutState::Overdubbing | LoopDonutState::Armed => theme.warn,
        LoopDonutState::Playing | LoopDonutState::Idle => base_colour,
    };
    let border_colour = match state {
        LoopDonutState::Recording => with_alpha(theme.err, 220),
        LoopDonutState::Overdubbing | LoopDonutState::Armed => with_alpha(theme.warn, 220),
        LoopDonutState::Playing | LoopDonutState::Idle => theme.border,
    };
    let border_width = match state {
        LoopDonutState::Recording | LoopDonutState::Overdubbing => 1.5,
        _ => 1.0,
    };

    // Annular well cavity
    painter.circle_filled(center, outer_r, theme.well);
    painter.circle_stroke(center, outer_r, Stroke::new(border_width, border_colour));

    // Radial waveform peak bars
    let bar_count = if peaks.is_empty() { 64 } else { peaks.len() };
    let bar_width = ((TAU * mid_r) / (bar_count as f32 * 1.7)).max(1.2);
    for i in 0..bar_count {
        let t = i as f32 / bar_count as f32;
        let angle = t * TAU - FRAC_PI_2;
        let peak = if peaks.is_empty() {
            0.12
        } else {
            peaks[i].abs().clamp(0.05, 1.0)
        };
        let amp = peak * (outer_r - inner_r) * 0.46;
        let r0 = mid_r - amp;
        let r1 = mid_r + amp;
        let bar_colour = if t <= ph {
            ring_colour
        } else {
            with_alpha(ring_colour, 90)
        };
        painter.line_segment(
            [
                Pos2::new(center.x + angle.cos() * r0, center.y + angle.sin() * r0),
                Pos2::new(center.x + angle.cos() * r1, center.y + angle.sin() * r1),
            ],
            Stroke::new(bar_width, bar_colour),
        );
    }

    // Center cutout
    painter.circle_filled(center, (inner_r - 1.0).max(2.0), theme.panel);
    painter.circle_stroke(
        center,
        (inner_r - 1.0).max(2.0),
        Stroke::new(1.0, theme.border),
    );

    // Playhead needle across the annulus
    let needle_angle = ph * TAU - FRAC_PI_2;
    painter.line_segment(
        [
            Pos2::new(
                center.x + needle_angle.cos() * inner_r,
                center.y + needle_angle.sin() * inner_r,
            ),
            Pos2::new(
                center.x + needle_angle.cos() * outer_r,
                center.y + needle_angle.sin() * outer_r,
            ),
        ],
        Stroke::new(1.8, theme.well_text),
    );

    let title = if label.is_empty() { "LOOP" } else { label };
    painter.text(
        Pos2::new(center.x, center.y - 4.5),
        Align2::CENTER_CENTER,
        title,
        FontId::monospace(9.0),
        theme.text,
    );
    painter.text(
        Pos2::new(center.x, center.y + 6.5),
        Align2::CENTER_CENTER,
        format!("{}%", (ph * 100.0).round() as i32),
        FontId::monospace(8.5),
        theme.text_muted,
    );

    if response.has_focus() {
        draw_focus_ring(ui.painter(), rect, theme.control_radius, theme);
    }
    (rect, seek_out)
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
