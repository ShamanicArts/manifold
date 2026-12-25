//! Leaf `egui` projections for advanced Manifold DSP, mixing, spatial,
//! metering, sequencer, and MIDI-pad primitives — matching `@shamanicarts/manifold-ui-web`
//! 1:1 using generated tokens from `spec_generated.rs`.

use std::f32::consts::{FRAC_1_SQRT_2, PI};

use egui::{Color32, FontId, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Vec2};

use crate::spec_generated::metrics;
use crate::theme::{PalettePair, Theme};
use crate::widgets::{
    apply_monitor_accessibility, apply_slider_accessibility, draw_focus_ring, format_value,
    norm_to_value, resolve_palette, value_to_norm,
};
use crate::{Component, EqBandSpec, Parameter, ViewAnalysis};

fn with_alpha(c: Color32, alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), alpha)
}

fn parse_hex(s: &str, fallback: Color32) -> Color32 {
    crate::theme::parse_hex_color(s).unwrap_or(fallback)
}

/// Vertical channel fader (`widget: "fader"`) with dB track, scale ticks, cap,
/// optional live meter strip, and double-click default reset.
pub fn draw_fader_themed(
    ui: &mut egui::Ui,
    component: &Component,
    parameter: &Parameter,
    value: &mut f64,
    rms: f32,
    theme: &Theme,
    group_pair: Option<PalettePair>,
) -> Rect {
    let height = component
        .height
        .or(component.style.height)
        .unwrap_or(metrics::FADER_HEIGHT)
        .clamp(56.0, 260.0);
    let width = component
        .style
        .width
        .unwrap_or(metrics::FADER_WIDTH)
        .clamp(44.0, 84.0);
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(width, height), Sense::click_and_drag());
    let pair = resolve_palette(component, theme, group_pair);

    let track_top = rect.top() + 18.0;
    let track_bot = rect.bottom() - 22.0;
    let track_h = (track_bot - track_top).max(16.0);

    if (response.dragged() || response.clicked())
        && let Some(pos) = response.interact_pointer_pos()
    {
        response.request_focus();
        let norm = (1.0 - ((pos.y - track_top) / track_h)).clamp(0.0, 1.0) as f64;
        let next = norm_to_value(norm, parameter.min, parameter.max, &component.scale);
        *value = if parameter.discrete {
            next.round()
        } else {
            next
        }
        .clamp(parameter.min, parameter.max);
    }
    if response.double_clicked() {
        *value = parameter.default.clamp(parameter.min, parameter.max);
    }
    apply_slider_accessibility(
        ui,
        &response,
        component,
        parameter,
        value,
        egui::accesskit::Orientation::Vertical,
    );

    let painter = ui.painter_at(rect);
    let bg = parse_hex(&component.style.background, theme.well);
    let r = component.style.radius.unwrap_or(theme.well_radius);
    painter.rect_filled(rect, r, bg);
    painter.rect_stroke(
        rect,
        r,
        Stroke::new(
            1.0,
            if response.hovered() || response.dragged() {
                theme.border_strong
            } else {
                parse_hex(&component.style.border, theme.border)
            },
        ),
        StrokeKind::Inside,
    );

    // Top value readout (well-aware contrast on light themes with dark wells like mpc-cream)
    let formatted = format_value(*value, parameter, &component.unit);
    let top_ink = parse_hex(&component.style.text, theme.well_text);
    painter.text(
        Pos2::new(rect.center().x, rect.top() + 9.0),
        egui::Align2::CENTER_CENTER,
        formatted,
        FontId::monospace(9.5),
        top_ink,
    );

    // Track groove + ticks + optional meter bar
    let show_meter = component.show_meter.unwrap_or(true);
    let groove_x = if show_meter {
        rect.center().x - 5.0
    } else {
        rect.center().x
    };
    let groove = Rect::from_min_max(
        Pos2::new(groove_x - 2.0, track_top),
        Pos2::new(groove_x + 2.0, track_bot),
    );
    painter.rect_filled(groove, 1.5, theme.canvas);

    for i in 0..=4 {
        let ty = track_top + track_h * (i as f32 / 4.0);
        painter.line_segment(
            [Pos2::new(groove_x - 8.0, ty), Pos2::new(groove_x - 4.0, ty)],
            Stroke::new(1.0, theme.border_strong),
        );
    }

    let norm = value_to_norm(*value, parameter.min, parameter.max, &component.scale) as f32;
    let fill_y = track_bot - norm * track_h;
    painter.rect_filled(
        Rect::from_min_max(
            Pos2::new(groove_x - 2.0, fill_y),
            Pos2::new(groove_x + 2.0, track_bot),
        ),
        1.5,
        pair.colour,
    );

    if show_meter {
        let mx = rect.right() - 11.0;
        let m_rect = Rect::from_min_max(Pos2::new(mx, track_top), Pos2::new(mx + 5.0, track_bot));
        painter.rect_filled(m_rect, 1.0, theme.canvas);
        let lvl = rms.clamp(0.0, 1.0);
        if lvl > 0.002 {
            let ly = track_bot - lvl * track_h;
            let col = if lvl > 0.9 {
                theme.err
            } else if lvl > 0.72 {
                theme.warn
            } else {
                theme.live
            };
            painter.rect_filled(
                Rect::from_min_max(Pos2::new(mx, ly), Pos2::new(mx + 5.0, track_bot)),
                1.0,
                col,
            );
        }
    }

    // Fader cap
    let cap = Rect::from_center_size(Pos2::new(groove_x, fill_y), Vec2::new(20.0, 11.0));
    painter.rect_filled(
        cap,
        2.0,
        if response.dragged() {
            theme.control_active
        } else {
            theme.control_hover
        },
    );
    painter.rect_stroke(cap, 2.0, Stroke::new(1.0, pair.colour), StrokeKind::Inside);
    painter.line_segment(
        [
            Pos2::new(cap.left() + 3.0, cap.center().y),
            Pos2::new(cap.right() - 3.0, cap.center().y),
        ],
        Stroke::new(1.5, pair.colour),
    );

    // Bottom label (well-aware contrast)
    painter.text(
        Pos2::new(rect.center().x, rect.bottom() - 10.0),
        egui::Align2::CENTER_CENTER,
        &component.label,
        FontId::proportional(9.5),
        theme.well_text_muted,
    );
    if response.has_focus() {
        draw_focus_ring(ui.painter(), rect, r, theme);
    }

    rect
}

/// Macro ring / donut dial (`widget: "donut"`).
pub fn draw_donut_themed(
    ui: &mut egui::Ui,
    component: &Component,
    parameter: &Parameter,
    value: &mut f64,
    theme: &Theme,
    group_pair: Option<PalettePair>,
) -> Rect {
    let size = metrics::DONUT_SIZE;
    let total_h = size + 20.0;
    let avail_w = ui.available_width().clamp(size + 8.0, 110.0);
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(avail_w, total_h), Sense::click_and_drag());
    let pair = resolve_palette(component, theme, group_pair);

    if response.clicked() {
        response.request_focus();
    }
    if response.dragged() {
        response.request_focus();
        let fine = if ui.input(|i| i.modifiers.shift) {
            0.2
        } else {
            1.0
        };
        let delta_norm = (-response.drag_delta().y / 120.0) * fine;
        let cur_norm = value_to_norm(*value, parameter.min, parameter.max, &component.scale);
        let next_norm = (cur_norm + f64::from(delta_norm)).clamp(0.0, 1.0);
        let next = norm_to_value(next_norm, parameter.min, parameter.max, &component.scale);
        *value = if parameter.discrete {
            next.round()
        } else {
            next
        }
        .clamp(parameter.min, parameter.max);
    }
    if response.double_clicked() {
        *value = parameter.default.clamp(parameter.min, parameter.max);
    }
    apply_slider_accessibility(
        ui,
        &response,
        component,
        parameter,
        value,
        egui::accesskit::Orientation::Horizontal,
    );

    let painter = ui.painter_at(rect);
    let cx = rect.center().x;
    let cy = rect.top() + size * 0.5 + 2.0;
    let r = size * 0.41;
    let norm = value_to_norm(*value, parameter.min, parameter.max, &component.scale) as f32;

    let start = -PI * 0.5;
    let segments = 40usize;
    let bg_pts: Vec<Pos2> = (0..=segments)
        .map(|i| {
            let a = start + (i as f32 / segments as f32) * PI * 2.0;
            Pos2::new(cx + a.cos() * r, cy + a.sin() * r)
        })
        .collect();
    painter.add(Shape::line(bg_pts, Stroke::new(5.5, theme.control)));

    let active_segs = ((norm * segments as f32).round() as usize).max(1);
    if norm > 0.005 {
        let fg_pts: Vec<Pos2> = (0..=active_segs)
            .map(|i| {
                let a = start + (i as f32 / segments as f32) * PI * 2.0;
                Pos2::new(cx + a.cos() * r, cy + a.sin() * r)
            })
            .collect();
        painter.add(Shape::line(fg_pts, Stroke::new(5.5, pair.colour)));
    }

    let formatted = format_value(*value, parameter, &component.unit);
    painter.text(
        Pos2::new(cx, cy),
        egui::Align2::CENTER_CENTER,
        formatted,
        FontId::monospace(9.5),
        parse_hex(&component.style.text, theme.text),
    );
    painter.text(
        Pos2::new(cx, rect.bottom() - 8.0),
        egui::Align2::CENTER_CENTER,
        &component.label,
        FontId::proportional(9.5),
        theme.text_muted,
    );
    if response.has_focus() {
        draw_focus_ring(ui.painter(), rect, theme.control_radius, theme);
    }
    rect
}

/// Composed MIDI Pad (`type: "button"` with `notes: [u8]`) — used by `ui.chordPads` and `ui.drumPads`.
/// Returns `(rect, Vec<(note, on)>)` on press/release transitions.
pub fn draw_midi_pad_themed(
    ui: &mut egui::Ui,
    component: &Component,
    was_held: &mut bool,
    theme: &Theme,
    group_pair: Option<PalettePair>,
) -> (Rect, Vec<(u8, bool)>) {
    let h = component.height.unwrap_or(56.0).clamp(32.0, 140.0);
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), h), Sense::click_and_drag());
    let pair = resolve_palette(component, theme, group_pair);

    // Optional single-character QWERTY shortcut matching component.badge (Q..U)
    let key_down = component
        .badge
        .trim()
        .chars()
        .next()
        .filter(|_| component.badge.trim().len() == 1)
        .and_then(|ch| match ch.to_ascii_uppercase() {
            'Q' => Some(egui::Key::Q),
            'W' => Some(egui::Key::W),
            'E' => Some(egui::Key::E),
            'R' => Some(egui::Key::R),
            'T' => Some(egui::Key::T),
            'Y' => Some(egui::Key::Y),
            'U' => Some(egui::Key::U),
            _ => None,
        })
        .is_some_and(|k| {
            ui.input(|i| {
                i.key_down(k) && !i.modifiers.command && !i.modifiers.alt && !i.modifiers.ctrl
            })
        });

    if response.clicked() {
        response.request_focus();
    }
    let focus_trigger = response.has_focus()
        && ui.input(|i| i.key_down(egui::Key::Space) || i.key_down(egui::Key::Enter));
    let ak_id = response.id.accesskit_id();
    let mut ak_click = false;
    let ak_actions: Vec<egui::accesskit::ActionRequest> = ui.input(|i| {
        i.events
            .iter()
            .filter_map(|ev| match ev {
                egui::Event::AccessKitActionRequest(req) if req.target_node == ak_id => {
                    Some(req.clone())
                }
                _ => None,
            })
            .collect()
    });
    for req in ak_actions {
        match req.action {
            egui::accesskit::Action::Focus => response.request_focus(),
            egui::accesskit::Action::Click => ak_click = true,
            _ => {}
        }
    }
    let now_held = response.is_pointer_button_down_on() || key_down || focus_trigger;
    let mut events = Vec::new();
    if ak_click && !now_held {
        for &n in &component.notes {
            events.push((n.min(127), true));
            events.push((n.min(127), false));
        }
    }
    if now_held != *was_held {
        *was_held = now_held;
        for &n in &component.notes {
            events.push((n.min(127), now_held));
        }
    }
    let pad_label = if component.label.is_empty() {
        "MIDI Pad"
    } else {
        component.label.as_str()
    };
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, pad_label));
    ui.ctx().accesskit_node_builder(response.id, |builder| {
        builder.set_role(egui::accesskit::Role::Button);
        builder.set_label(pad_label.to_owned());
        if !component.hint.is_empty() {
            builder.set_description(component.hint.clone());
        } else if !component.sublabel.is_empty() {
            builder.set_description(component.sublabel.clone());
        }
        builder.add_action(egui::accesskit::Action::Focus);
        builder.add_action(egui::accesskit::Action::Click);
    });

    let painter = ui.painter_at(rect);
    let r = component.style.radius.unwrap_or(theme.control_radius);
    let accent = parse_hex(&component.style.accent, pair.colour);
    let base_bg = parse_hex(&component.style.background, pair.bg);
    let fill = if now_held {
        accent
    } else if response.hovered() {
        with_alpha(accent, if theme.light { 68 } else { 58 })
    } else {
        base_bg
    };
    let fg = if now_held {
        theme.accent_ink
    } else {
        parse_hex(&component.style.text, theme.text)
    };
    let sub_col = if now_held { theme.accent_ink } else { accent };
    let dim_col = if now_held {
        theme.accent_ink
    } else {
        theme.text_muted
    };

    painter.rect_filled(rect, r, fill);
    painter.rect_stroke(
        rect,
        r,
        Stroke::new(
            1.0,
            if now_held || response.hovered() {
                accent
            } else {
                with_alpha(accent, 170)
            },
        ),
        StrokeKind::Inside,
    );

    if !component.sublabel.is_empty() {
        painter.text(
            Pos2::new(rect.left() + 7.0, rect.top() + 6.0),
            egui::Align2::LEFT_TOP,
            &component.sublabel,
            FontId::monospace(10.0),
            sub_col,
        );
    }
    if !component.badge.is_empty() {
        let badge_rect = Rect::from_min_size(
            Pos2::new(rect.right() - 20.0, rect.top() + 5.0),
            Vec2::new(15.0, 14.0),
        );
        painter.rect_filled(
            badge_rect,
            2.0,
            if now_held {
                with_alpha(theme.accent_ink, 45)
            } else {
                with_alpha(theme.text, 22)
            },
        );
        painter.text(
            badge_rect.center(),
            egui::Align2::CENTER_CENTER,
            &component.badge,
            FontId::monospace(9.0),
            dim_col,
        );
    }

    painter.text(
        Pos2::new(rect.left() + 7.0, rect.center().y + 2.0),
        egui::Align2::LEFT_CENTER,
        &component.label,
        FontId::proportional(13.0),
        fg,
    );

    if !component.hint.is_empty() && rect.height() >= 48.0 {
        painter.text(
            Pos2::new(rect.left() + 7.0, rect.bottom() - 5.0),
            egui::Align2::LEFT_BOTTOM,
            &component.hint,
            FontId::monospace(9.0),
            dim_col,
        );
    }
    if response.has_focus() {
        draw_focus_ring(ui.painter(), rect, r, theme);
    }

    (rect, events)
}

/// Interactive Parametric EQ canvas (`type: "eq"`), bound to per-band `freqPath` & `gainPath`.
/// Returns `(rect, Vec<(path, new_value)>)`.
pub fn draw_eq_themed(
    ui: &mut egui::Ui,
    component: &Component,
    bands_live: &[(EqBandSpec, f64, f64, f64, bool)],
    theme: &Theme,
) -> (Rect, Vec<(String, f64)>) {
    let h = component
        .height
        .unwrap_or(metrics::EQ_HEIGHT)
        .clamp(96.0, 320.0);
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), h), Sense::click_and_drag());
    let painter = ui.painter_at(rect);
    let r = component.style.radius.unwrap_or(theme.well_radius);
    painter.rect_filled(rect, r, parse_hex(&component.style.background, theme.well));

    let pad_l = 28.0;
    let pad_r = 10.0;
    let pad_t = 20.0;
    let pad_b = 18.0;
    let gw = (rect.width() - pad_l - pad_r).max(40.0);
    let gh = (rect.height() - pad_t - pad_b).max(36.0);
    let x0 = rect.left() + pad_l;
    let y0 = rect.top() + pad_t;

    let freq_to_x = |hz: f64| -> f32 {
        let t = ((hz.clamp(20.0, 20000.0) / 20.0).ln() / 1000.0_f64.ln()).clamp(0.0, 1.0);
        x0 + t as f32 * gw
    };
    let x_to_freq = |x: f32| -> f64 {
        let t = ((x - x0) / gw).clamp(0.0, 1.0) as f64;
        20.0 * 1000.0_f64.powf(t)
    };
    let db_to_y = |db: f64| -> f32 {
        let t = (1.0 - (db.clamp(-18.0, 18.0) + 18.0) / 36.0) as f32;
        y0 + t * gh
    };
    let y_to_db = |y: f32| -> f64 {
        let t = ((y - y0) / gh).clamp(0.0, 1.0) as f64;
        (1.0 - t) * 36.0 - 18.0
    };

    // Gridlines: dB horizontal + log frequency vertical
    for db in [-12.0, -6.0, 0.0, 6.0, 12.0] {
        let y = db_to_y(db);
        painter.line_segment(
            [Pos2::new(x0, y), Pos2::new(x0 + gw, y)],
            Stroke::new(
                if db == 0.0 { 1.2 } else { 0.8 },
                if db == 0.0 {
                    theme.border_strong
                } else {
                    theme.grid
                },
            ),
        );
        if db == 12.0 || db == 0.0 || db == -12.0 {
            painter.text(
                Pos2::new(x0 - 4.0, y),
                egui::Align2::RIGHT_CENTER,
                format!("{:+.0}", db),
                FontId::monospace(8.5),
                theme.text_dim,
            );
        }
    }
    for (hz, lbl) in [
        (50.0, "50"),
        (200.0, "200"),
        (1000.0, "1k"),
        (5000.0, "5k"),
        (16000.0, "16k"),
    ] {
        let x = freq_to_x(hz);
        painter.line_segment(
            [Pos2::new(x, y0), Pos2::new(x, y0 + gh)],
            Stroke::new(0.8, theme.grid),
        );
        painter.text(
            Pos2::new(x, y0 + gh + 9.0),
            egui::Align2::CENTER_CENTER,
            lbl,
            FontId::monospace(8.5),
            theme.text_dim,
        );
    }

    // Interaction: drag nearest band node + keyboard band selection/editing
    let mut edits = Vec::new();
    let sel_id = ui.id().with("eq_selected_band");
    let mut sel_band: usize = ui
        .data(|d| d.get_temp::<usize>(sel_id))
        .unwrap_or(0)
        .min(bands_live.len().saturating_sub(1));
    if (response.dragged() || response.clicked())
        && !bands_live.is_empty()
        && let Some(pos) = response.interact_pointer_pos()
    {
        response.request_focus();
        let mut best = 0usize;
        let mut best_d = f32::INFINITY;
        for (i, (_, f, g, _, _)) in bands_live.iter().enumerate() {
            let bx = freq_to_x(*f);
            let by = db_to_y(*g);
            let d = pos.distance(Pos2::new(bx, by));
            if d < best_d {
                best_d = d;
                best = i;
            }
        }
        sel_band = best;
        ui.data_mut(|d| d.insert_temp(sel_id, sel_band));
        let (spec, _, _, _, _) = &bands_live[best];
        if !spec.freq_path.is_empty() {
            edits.push((spec.freq_path.clone(), x_to_freq(pos.x)));
        }
        if !spec.gain_path.is_empty() {
            edits.push((spec.gain_path.clone(), y_to_db(pos.y)));
        }
    }
    if response.has_focus() && !bands_live.is_empty() {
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
        let nb = bands_live.len();
        if ui.input(|i| i.key_pressed(egui::Key::PageUp)) {
            sel_band = (sel_band + 1) % nb;
        }
        if ui.input(|i| i.key_pressed(egui::Key::PageDown)) {
            sel_band = (sel_band + nb - 1) % nb;
        }
        let digit_keys = [
            egui::Key::Num1,
            egui::Key::Num2,
            egui::Key::Num3,
            egui::Key::Num4,
            egui::Key::Num5,
            egui::Key::Num6,
            egui::Key::Num7,
            egui::Key::Num8,
        ];
        for (idx, dk) in digit_keys.into_iter().enumerate().take(nb) {
            if ui.input(|i| i.key_pressed(dk) && !i.modifiers.command && !i.modifiers.alt) {
                sel_band = idx;
            }
        }
        let fine = ui.input(|i| i.modifiers.shift);
        let df = ui.input(|i| {
            f64::from(i.key_pressed(egui::Key::ArrowRight) as u8)
                - f64::from(i.key_pressed(egui::Key::ArrowLeft) as u8)
        });
        let dg = ui.input(|i| {
            f64::from(i.key_pressed(egui::Key::ArrowUp) as u8)
                - f64::from(i.key_pressed(egui::Key::ArrowDown) as u8)
        });
        let reset =
            ui.input(|i| i.key_pressed(egui::Key::Backspace) || i.key_pressed(egui::Key::Delete));
        let (spec, bf, bg, _, _) = &bands_live[sel_band];
        if df != 0.0 && !spec.freq_path.is_empty() {
            let ratio = if fine { 1.02_f64 } else { 1.12_f64 };
            let next_f = (*bf * ratio.powf(df)).clamp(20.0, 20000.0);
            edits.push((spec.freq_path.clone(), next_f));
        }
        if dg != 0.0 && !spec.gain_path.is_empty() {
            let step_db = if fine { 0.1 } else { 0.5 };
            let next_g = (*bg + dg * step_db).clamp(-18.0, 18.0);
            edits.push((spec.gain_path.clone(), next_g));
        }
        if reset && !spec.gain_path.is_empty() {
            edits.push((spec.gain_path.clone(), 0.0));
        }
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            ui.memory_mut(|m| m.surrender_focus(response.id));
        }
        ui.data_mut(|d| d.insert_temp(sel_id, sel_band));
    }

    // Combined bell/shelf response curve
    let samples = 96usize;
    let mut curve_pts = Vec::with_capacity(samples + 1);
    let mut fill_pts = Vec::with_capacity(samples + 3);
    let zero_y = db_to_y(0.0);
    fill_pts.push(Pos2::new(x0, zero_y));
    for s in 0..=samples {
        let x = x0 + (s as f32 / samples as f32) * gw;
        let f = x_to_freq(x);
        let mut total_db = 0.0_f64;
        for (spec, bf, bg, bq, enabled) in bands_live {
            if !enabled {
                continue;
            }
            let oct = (f / bf.max(20.0)).log2();
            let q = bq.max(0.25);
            let contrib = match spec.band_type.as_str() {
                "lowshelf" | "low-shelf" => *bg / (1.0 + (oct * 2.2).exp()),
                "highshelf" | "high-shelf" => *bg / (1.0 + (-oct * 2.2).exp()),
                _ => *bg * (-0.5 * (oct * q * 2.0).powi(2)).exp(),
            };
            total_db += contrib;
        }
        let p = Pos2::new(x, db_to_y(total_db));
        curve_pts.push(p);
        fill_pts.push(p);
    }
    fill_pts.push(Pos2::new(x0 + gw, zero_y));
    painter.add(Shape::convex_polygon(
        fill_pts,
        with_alpha(theme.accent, 28),
        Stroke::NONE,
    ));
    painter.add(Shape::line(curve_pts, Stroke::new(2.0, theme.accent)));

    // Band handle nodes
    for (i, (spec, bf, bg, _, enabled)) in bands_live.iter().enumerate() {
        let col = theme
            .palette_pair(&spec.palette)
            .map(|p| p.colour)
            .unwrap_or_else(|| theme.group_palette(i).colour);
        let center = Pos2::new(freq_to_x(*bf), db_to_y(*bg));
        let selected = response.has_focus() && sel_band == i;
        painter.circle_filled(
            center,
            if selected { 7.5 } else { 6.5 },
            if *enabled { col } else { theme.control },
        );
        painter.circle_stroke(
            center,
            if selected { 8.5 } else { 6.5 },
            Stroke::new(
                if selected { 2.0 } else { 1.2 },
                if selected { theme.text } else { theme.canvas },
            ),
        );
        painter.text(
            center,
            egui::Align2::CENTER_CENTER,
            &spec.label,
            FontId::monospace(8.5),
            theme.accent_ink,
        );
    }

    // Header
    painter.text(
        Pos2::new(rect.left() + 8.0, rect.top() + 10.0),
        egui::Align2::LEFT_CENTER,
        if component.label.is_empty() {
            "PARAMETRIC EQ"
        } else {
            &component.label
        },
        FontId::monospace(9.5),
        theme.accent,
    );
    let eq_label = if component.label.is_empty() {
        "Parametric EQ"
    } else {
        component.label.as_str()
    };
    let eq_summary = bands_live
        .iter()
        .map(|(s, bf, bg, _, en)| {
            if *en {
                format!("{} {:.0} Hz {:+.1} dB", s.label, bf, bg)
            } else {
                format!("{} bypassed", s.label)
            }
        })
        .collect::<Vec<_>>()
        .join(", ");
    let eq_value = if response.has_focus() && sel_band < bands_live.len() {
        let (s, bf, bg, _, en) = &bands_live[sel_band];
        if *en {
            format!(
                "Selected {} {:.0} Hz {:+.1} dB ({eq_summary})",
                s.label, bf, bg
            )
        } else {
            format!("Selected {} bypassed ({eq_summary})", s.label)
        }
    } else {
        eq_summary
    };
    ui.ctx().accesskit_node_builder(response.id, |builder| {
        builder.set_role(egui::accesskit::Role::Group);
        builder.set_label(eq_label.to_owned());
        builder.set_value(eq_value);
        builder.set_description(
            "1-8 or PageUp/PageDown selects band, Left/Right adjusts frequency, Up/Down adjusts gain, Delete flattens"
                .to_owned(),
        );
        builder.add_action(egui::accesskit::Action::Focus);
    });
    painter.rect_stroke(rect, r, Stroke::new(1.0, theme.border), StrokeKind::Inside);
    if response.has_focus() {
        draw_focus_ring(ui.painter(), rect, r, theme);
    }
    (rect, edits)
}

/// Interactive 360° FOA Soundfield Radar (`type: "spatial-panner"`), bound to
/// `azimuthPath` & `distancePath`. Returns `(rect, Vec<(path, value)>)`.
#[allow(clippy::too_many_arguments)] // DSP radar widget takes spatial polar coords + range + theme.
pub fn draw_spatial_panner_themed(
    ui: &mut egui::Ui,
    component: &Component,
    az_deg: f64,
    dist: f64,
    dist_range: (f64, f64),
    spread_deg: f64,
    theme: &Theme,
    group_pair: Option<PalettePair>,
) -> (Rect, Vec<(String, f64)>) {
    let h = component
        .height
        .unwrap_or(metrics::SPATIAL_PANNER_HEIGHT)
        .clamp(120.0, 320.0);
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), h), Sense::click_and_drag());
    let painter = ui.painter_at(rect);
    let pair = resolve_palette(component, theme, group_pair);
    let r = component.style.radius.unwrap_or(theme.well_radius);
    painter.rect_filled(rect, r, parse_hex(&component.style.background, theme.well));

    let cx = rect.center().x;
    let cy = rect.top() + 20.0 + (rect.height() - 28.0) * 0.5;
    let rad = ((rect.width() * 0.42).min((rect.height() - 34.0) * 0.46)).max(24.0);

    // Concentric range rings + crosshairs
    for frac in [0.33, 0.66, 1.0] {
        painter.circle_stroke(Pos2::new(cx, cy), rad * frac, Stroke::new(1.0, theme.grid));
    }
    painter.line_segment(
        [Pos2::new(cx - rad, cy), Pos2::new(cx + rad, cy)],
        Stroke::new(0.8, theme.grid),
    );
    painter.line_segment(
        [Pos2::new(cx, cy - rad), Pos2::new(cx, cy + rad)],
        Stroke::new(0.8, theme.grid),
    );

    // Cardinal labels
    painter.text(
        Pos2::new(cx, cy - rad - 7.0),
        egui::Align2::CENTER_CENTER,
        "FRONT 0°",
        FontId::monospace(8.5),
        theme.text_dim,
    );
    painter.text(
        Pos2::new(cx, cy + rad + 7.0),
        egui::Align2::CENTER_CENTER,
        "REAR 180°",
        FontId::monospace(8.5),
        theme.text_dim,
    );
    painter.text(
        Pos2::new(cx - rad - 6.0, cy),
        egui::Align2::RIGHT_CENTER,
        "L +90°",
        FontId::monospace(8.5),
        theme.text_dim,
    );
    painter.text(
        Pos2::new(cx + rad + 6.0, cy),
        egui::Align2::LEFT_CENTER,
        "R -90°",
        FontId::monospace(8.5),
        theme.text_dim,
    );

    // Interaction
    let dist_scale = super::widgets::effective_scale(dist_range.0, dist_range.1, "");
    let mut edits = Vec::new();
    if (response.dragged() || response.clicked())
        && let Some(pos) = response.interact_pointer_pos()
    {
        response.request_focus();
        let nx = ((pos.x - cx) / rad).clamp(-1.0, 1.0) as f64;
        let ny = ((cy - pos.y) / rad).clamp(-1.0, 1.0) as f64;
        let raw_r = nx.hypot(ny);
        let norm_r = if raw_r < 0.025 {
            0.0
        } else {
            raw_r.clamp(0.0, 1.0)
        };
        let new_az = if norm_r == 0.0 {
            0.0
        } else {
            (-nx.atan2(ny)).to_degrees()
        };
        let new_dist =
            super::widgets::norm_to_value(norm_r, dist_range.0, dist_range.1, dist_scale);
        if !component.azimuth_path.is_empty() {
            edits.push((component.azimuth_path.clone(), new_az));
        }
        if !component.distance_path.is_empty() {
            edits.push((component.distance_path.clone(), new_dist));
        }
    }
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
        let step_az = if ui.input(|i| i.modifiers.shift) {
            2.0
        } else {
            10.0
        };
        let step_norm_d = if ui.input(|i| i.modifiers.shift) {
            0.02
        } else {
            0.08
        };
        let daz = ui.input(|i| {
            f64::from(i.key_pressed(egui::Key::ArrowLeft) as u8)
                - f64::from(i.key_pressed(egui::Key::ArrowRight) as u8)
        });
        let dd = ui.input(|i| {
            f64::from(i.key_pressed(egui::Key::ArrowUp) as u8)
                - f64::from(i.key_pressed(egui::Key::ArrowDown) as u8)
        });
        if daz != 0.0 && !component.azimuth_path.is_empty() {
            let mut next_az = az_deg + daz * step_az;
            if next_az > 180.0 {
                next_az -= 360.0;
            } else if next_az < -180.0 {
                next_az += 360.0;
            }
            edits.push((component.azimuth_path.clone(), next_az));
        }
        if dd != 0.0 && !component.distance_path.is_empty() {
            let cur_norm =
                super::widgets::value_to_norm(dist, dist_range.0, dist_range.1, dist_scale);
            let next_norm = (cur_norm + dd * step_norm_d).clamp(0.0, 1.0);
            edits.push((
                component.distance_path.clone(),
                super::widgets::norm_to_value(next_norm, dist_range.0, dist_range.1, dist_scale),
            ));
        }
        if ui.input(|i| i.key_pressed(egui::Key::Backspace) || i.key_pressed(egui::Key::Delete)) {
            if !component.azimuth_path.is_empty() {
                edits.push((component.azimuth_path.clone(), 0.0));
            }
            if !component.distance_path.is_empty() {
                let mid =
                    super::widgets::norm_to_value(0.25, dist_range.0, dist_range.1, dist_scale);
                edits.push((component.distance_path.clone(), mid));
            }
        }
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            ui.memory_mut(|m| m.surrender_focus(response.id));
        }
    }
    let sp_label = if component.label.is_empty() {
        "360 Soundfield Panner"
    } else {
        component.label.as_str()
    };
    ui.ctx().accesskit_node_builder(response.id, |builder| {
        builder.set_role(egui::accesskit::Role::Slider);
        builder.set_orientation(egui::accesskit::Orientation::Horizontal);
        builder.set_label(sp_label.to_owned());
        builder.set_value(format!("Azimuth {az_deg:+.0} deg, Distance {dist:.1} m"));
        builder.set_description(
            "Left/Right adjusts azimuth, Up/Down adjusts distance, Shift fine, Delete resets front"
                .to_owned(),
        );
        #[cfg(not(target_os = "windows"))]
        {
            builder.set_min_numeric_value(-180.0);
            builder.set_max_numeric_value(180.0);
            builder.set_numeric_value(az_deg.round());
        }
        builder.add_action(egui::accesskit::Action::Focus);
    });

    // Listener dot
    painter.circle_filled(Pos2::new(cx, cy), 4.0, theme.text_muted);

    // Source puck (allows sitting cleanly at exact centroid norm_r = 0.0)
    let norm_r = super::widgets::value_to_norm(dist, dist_range.0, dist_range.1, dist_scale) as f32;
    let az_rad = (az_deg as f32).to_radians();
    let sx = cx - az_rad.sin() * norm_r * rad;
    let sy = cy - az_rad.cos() * norm_r * rad;
    let puck = Pos2::new(sx, sy);

    let spread_r = (8.0 + (spread_deg as f32 / 180.0).clamp(0.0, 1.0) * 18.0).min(rad * 0.4);
    painter.circle_filled(puck, spread_r, with_alpha(pair.colour, 42));
    if norm_r > 0.01 {
        painter.line_segment(
            [Pos2::new(cx, cy), puck],
            Stroke::new(1.5, with_alpha(pair.colour, 170)),
        );
    }
    painter.circle_filled(puck, 6.5, pair.colour);
    painter.circle_stroke(puck, 6.5, Stroke::new(1.5, theme.text));

    // Header + live readout
    painter.text(
        Pos2::new(rect.left() + 8.0, rect.top() + 10.0),
        egui::Align2::LEFT_CENTER,
        if component.label.is_empty() {
            "360° SOUNDFIELD"
        } else {
            &component.label
        },
        FontId::monospace(9.5),
        pair.colour,
    );
    let dist_text = if dist.abs() >= 100.0 {
        format!("{:.0} m", dist)
    } else {
        format!("{:.1} m", dist)
    };
    painter.text(
        Pos2::new(rect.right() - 8.0, rect.top() + 10.0),
        egui::Align2::RIGHT_CENTER,
        format!("AZ {:+.0}° · {}", az_deg, dist_text),
        FontId::monospace(9.0),
        theme.text_muted,
    );
    painter.rect_stroke(rect, r, Stroke::new(1.0, theme.border), StrokeKind::Inside);
    if response.has_focus() {
        draw_focus_ring(ui.painter(), rect, r, theme);
    }
    (rect, edits)
}

/// Live Stereo Vectorscope & Phase Correlation meter (`type: "vectorscope"`).
pub fn draw_vectorscope_themed(
    ui: &mut egui::Ui,
    component: &Component,
    analysis: &ViewAnalysis,
    theme: &Theme,
    group_pair: Option<PalettePair>,
) -> Rect {
    let h = component
        .height
        .unwrap_or(metrics::VECTORSCOPE_HEIGHT)
        .clamp(96.0, 260.0);
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), h), Sense::hover());
    let painter = ui.painter_at(rect);
    let pair = resolve_palette(component, theme, group_pair);
    let r = component.style.radius.unwrap_or(theme.well_radius);
    painter.rect_filled(rect, r, parse_hex(&component.style.background, theme.well));

    let corr_h = 22.0;
    let scope_top = rect.top() + 18.0;
    let scope_h = (rect.height() - 18.0 - corr_h - 6.0).max(32.0);
    let cx = rect.center().x;
    let cy = scope_top + scope_h * 0.5;
    let rad = (rect.width() * 0.38).min(scope_h * 0.44).max(16.0);

    // Graticule rings + 45° axes
    painter.circle_stroke(Pos2::new(cx, cy), rad * 0.5, Stroke::new(0.8, theme.grid));
    painter.circle_stroke(Pos2::new(cx, cy), rad, Stroke::new(1.0, theme.grid));
    let d = rad * FRAC_1_SQRT_2;
    painter.line_segment(
        [Pos2::new(cx - d, cy - d), Pos2::new(cx + d, cy + d)],
        Stroke::new(0.8, theme.grid),
    );
    painter.line_segment(
        [Pos2::new(cx - d, cy + d), Pos2::new(cx + d, cy - d)],
        Stroke::new(0.8, theme.grid),
    );
    painter.text(
        Pos2::new(cx - d - 4.0, cy - d),
        egui::Align2::RIGHT_CENTER,
        "L",
        FontId::monospace(8.5),
        theme.text_dim,
    );
    painter.text(
        Pos2::new(cx + d + 4.0, cy - d),
        egui::Align2::LEFT_CENTER,
        "R",
        FontId::monospace(8.5),
        theme.text_dim,
    );

    let wf_l = &analysis.waveform;
    let wf_r = if analysis.waveform_r.len() == wf_l.len() && !analysis.waveform_r.is_empty() {
        &analysis.waveform_r
    } else {
        wf_l
    };

    let mut peak = 0.0_f32;
    let mut sum_lr = 0.0_f64;
    let mut sum_l2 = 0.0_f64;
    let mut sum_r2 = 0.0_f64;
    for (&l, &rv) in wf_l.iter().zip(wf_r.iter()) {
        peak = peak.max(l.abs()).max(rv.abs());
        sum_lr += f64::from(l) * f64::from(rv);
        sum_l2 += f64::from(l) * f64::from(l);
        sum_r2 += f64::from(rv) * f64::from(rv);
    }

    let corr = if peak > 1e-4 && sum_l2 > 1e-12 && sum_r2 > 1e-12 {
        (sum_lr / (sum_l2 * sum_r2).sqrt()).clamp(-1.0, 1.0) as f32
    } else {
        0.0
    };

    if peak > 1e-4 && wf_l.len() >= 4 {
        let pts: Vec<Pos2> = wf_l
            .iter()
            .zip(wf_r.iter())
            .map(|(&l, &rv)| {
                let side = (rv - l) * FRAC_1_SQRT_2;
                let mid = (l + rv) * FRAC_1_SQRT_2;
                Pos2::new(
                    cx + side.clamp(-1.0, 1.0) * rad,
                    cy - mid.clamp(-1.0, 1.0) * rad,
                )
            })
            .collect();
        painter.add(Shape::line(pts, Stroke::new(1.5, pair.colour)));
    } else {
        painter.circle_filled(Pos2::new(cx, cy), 2.5, with_alpha(pair.colour, 140));
    }

    // Correlation bar along bottom
    let bar_rect = Rect::from_min_max(
        Pos2::new(rect.left() + 18.0, rect.bottom() - 12.0),
        Pos2::new(rect.right() - 18.0, rect.bottom() - 6.0),
    );
    painter.rect_filled(bar_rect, 2.0, theme.canvas);
    let mid_x = bar_rect.center().x;
    if peak > 1e-4 {
        let end_x = mid_x + corr * (bar_rect.width() * 0.5);
        let col = if corr < 0.0 { theme.err } else { pair.colour };
        painter.rect_filled(
            Rect::from_min_max(
                Pos2::new(mid_x.min(end_x), bar_rect.top()),
                Pos2::new(mid_x.max(end_x), bar_rect.bottom()),
            ),
            1.5,
            col,
        );
    }
    painter.text(
        Pos2::new(rect.left() + 8.0, rect.top() + 10.0),
        egui::Align2::LEFT_CENTER,
        if component.label.is_empty() {
            "VECTORSCOPE"
        } else {
            &component.label
        },
        FontId::monospace(9.5),
        pair.colour,
    );
    painter.text(
        Pos2::new(rect.right() - 8.0, rect.top() + 10.0),
        egui::Align2::RIGHT_CENTER,
        if peak > 1e-4 {
            format!("Φ {:+.2}", corr)
        } else {
            "IDLE".to_owned()
        },
        FontId::monospace(9.0),
        theme.text_muted,
    );
    apply_monitor_accessibility(
        ui,
        &response,
        egui::accesskit::Role::Meter,
        if component.label.is_empty() {
            "Vectorscope"
        } else {
            &component.label
        },
        if peak > 1e-4 {
            format!("Phase correlation {corr:+.2}")
        } else {
            "Idle".to_owned()
        },
        Some((f64::from(corr), -1.0, 1.0)),
    );
    painter.rect_stroke(rect, r, Stroke::new(1.0, theme.border), StrokeKind::Inside);
    rect
}

/// Interactive Step Sequencer Grid (`type: "step-grid"`).
/// Returns `(rect, Vec<(path, value)>)`.
pub fn draw_step_grid_themed(
    ui: &mut egui::Ui,
    component: &Component,
    grid_state: &mut Vec<Vec<bool>>,
    theme: &Theme,
) -> (Rect, Vec<(String, f64)>) {
    let steps = component.steps.unwrap_or(16).clamp(4, 32);
    let default_rows = ["HI", "SN", "OH", "KD"];
    let row_count = if component.rows.is_empty() {
        default_rows.len()
    } else {
        component.rows.len()
    };
    if grid_state.len() != row_count || grid_state.first().map_or(0, Vec::len) != steps {
        *grid_state = (0..row_count)
            .map(|r| {
                (0..steps)
                    .map(|c| {
                        component
                            .pattern
                            .get(r)
                            .and_then(|row| row.get(c))
                            .copied()
                            .unwrap_or(false)
                    })
                    .collect()
            })
            .collect();
    }

    let h = component
        .height
        .unwrap_or(metrics::STEP_GRID_HEIGHT)
        .clamp(84.0, 280.0);
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), h), Sense::click());
    let painter = ui.painter_at(rect);
    let r = component.style.radius.unwrap_or(theme.well_radius);
    painter.rect_filled(rect, r, parse_hex(&component.style.background, theme.well));

    let lbl_w = 34.0;
    let pad = 6.0;
    let top_y = rect.top() + 18.0;
    let cell_w = ((rect.width() - lbl_w - pad * 2.0) / steps as f32).max(6.0);
    let cell_h = ((rect.bottom() - top_y - pad) / row_count as f32).max(10.0);

    let mut edits = Vec::new();
    let cur_id = ui.id().with("step_grid_cursor");
    let (mut cur_r, mut cur_c): (usize, usize) = ui.data(|d| d.get_temp(cur_id)).unwrap_or((0, 0));
    cur_r = cur_r.min(row_count.saturating_sub(1));
    cur_c = cur_c.min(steps.saturating_sub(1));
    if response.clicked()
        && let Some(pos) = response.interact_pointer_pos()
    {
        response.request_focus();
        let col = ((pos.x - (rect.left() + lbl_w)) / cell_w).floor() as isize;
        let row = ((pos.y - top_y) / cell_h).floor() as isize;
        if row >= 0 && (row as usize) < row_count && col >= 0 && (col as usize) < steps {
            let rr = row as usize;
            let cc = col as usize;
            cur_r = rr;
            cur_c = cc;
            ui.data_mut(|d| d.insert_temp(cur_id, (cur_r, cur_c)));
            grid_state[rr][cc] = !grid_state[rr][cc];
            let flat = rr * steps + cc;
            if let Some(path) = component.step_paths.get(flat)
                && !path.is_empty()
            {
                edits.push((path.clone(), if grid_state[rr][cc] { 1.0 } else { 0.0 }));
            }
        }
    }
    if response.has_focus() && row_count > 0 && steps > 0 {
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
            cur_c = (cur_c + 1) % steps;
        }
        if ui.input(|i| i.key_pressed(egui::Key::ArrowLeft)) {
            cur_c = (cur_c + steps - 1) % steps;
        }
        if ui.input(|i| i.key_pressed(egui::Key::ArrowDown)) {
            cur_r = (cur_r + 1) % row_count;
        }
        if ui.input(|i| i.key_pressed(egui::Key::ArrowUp)) {
            cur_r = (cur_r + row_count - 1) % row_count;
        }
        if ui.input(|i| i.key_pressed(egui::Key::Home)) {
            cur_c = 0;
        }
        if ui.input(|i| i.key_pressed(egui::Key::End)) {
            cur_c = steps - 1;
        }
        if ui.input(|i| i.key_pressed(egui::Key::Space) || i.key_pressed(egui::Key::Enter)) {
            grid_state[cur_r][cur_c] = !grid_state[cur_r][cur_c];
            let flat = cur_r * steps + cur_c;
            if let Some(path) = component.step_paths.get(flat)
                && !path.is_empty()
            {
                edits.push((
                    path.clone(),
                    if grid_state[cur_r][cur_c] { 1.0 } else { 0.0 },
                ));
            }
        }
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            ui.memory_mut(|m| m.surrender_focus(response.id));
        }
        ui.data_mut(|d| d.insert_temp(cur_id, (cur_r, cur_c)));
    }

    painter.text(
        Pos2::new(rect.left() + 8.0, rect.top() + 9.0),
        egui::Align2::LEFT_CENTER,
        if component.label.is_empty() {
            "STEP SEQUENCER"
        } else {
            &component.label
        },
        FontId::monospace(9.5),
        theme.accent,
    );

    for rr in 0..row_count {
        let lbl = component
            .rows
            .get(rr)
            .map(String::as_str)
            .unwrap_or_else(|| default_rows[rr % default_rows.len()]);
        let col = theme.group_palette(rr).colour;
        let ry = top_y + rr as f32 * cell_h;
        painter.text(
            Pos2::new(rect.left() + 6.0, ry + cell_h * 0.5),
            egui::Align2::LEFT_CENTER,
            lbl,
            FontId::monospace(9.0),
            theme.text_muted,
        );
        for (cc, &active) in grid_state[rr].iter().enumerate().take(steps) {
            let cx = rect.left() + lbl_w + cc as f32 * cell_w;
            let cell = Rect::from_min_size(
                Pos2::new(cx + 1.5, ry + 1.5),
                Vec2::new((cell_w - 3.0).max(2.0), (cell_h - 3.0).max(2.0)),
            );
            let beat_alt = (cc / 4) % 2 == 1;
            let fill = if active {
                col
            } else if beat_alt {
                theme.control
            } else {
                theme.panel
            };
            painter.rect_filled(cell, 2.0, fill);
            if response.has_focus() && rr == cur_r && cc == cur_c {
                painter.rect_stroke(cell, 2.0, Stroke::new(1.8, theme.text), StrokeKind::Inside);
            }
        }
    }

    let active_steps: usize = grid_state
        .iter()
        .map(|row| row.iter().filter(|&&b| b).count())
        .sum();
    let cur_row_lbl = component
        .rows
        .get(cur_r)
        .map(String::as_str)
        .unwrap_or_else(|| default_rows[cur_r % default_rows.len()]);
    let cur_on = grid_state
        .get(cur_r)
        .and_then(|r| r.get(cur_c))
        .copied()
        .unwrap_or(false);
    let grid_val = if response.has_focus() {
        format!(
            "Row {cur_row_lbl} Step {} of {} {} ({active_steps} active)",
            cur_c + 1,
            steps,
            if cur_on { "On" } else { "Off" },
        )
    } else {
        format!("{active_steps} active steps across {row_count} rows")
    };
    ui.ctx().accesskit_node_builder(response.id, |builder| {
        builder.set_role(egui::accesskit::Role::Grid);
        builder.set_label(if component.label.is_empty() {
            "Step Sequencer".to_owned()
        } else {
            component.label.clone()
        });
        builder.set_value(grid_val);
        builder.set_description(
            "Arrow keys move step cursor, Space or Enter toggles step, Home/End jump, Escape exits"
                .to_owned(),
        );
        builder.add_action(egui::accesskit::Action::Focus);
    });
    painter.rect_stroke(rect, r, Stroke::new(1.0, theme.border), StrokeKind::Inside);
    if response.has_focus() {
        draw_focus_ring(ui.painter(), rect, r, theme);
    }
    (rect, edits)
}
