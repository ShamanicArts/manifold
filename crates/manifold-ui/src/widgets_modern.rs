//! Modern native `egui` widgets catching up with Manifold UI `v0.2.55..v0.2.62`:
//! `value-cell`, `step-selector`, `readout-field`, `quality-badge`, `network-status`,
//! interactive `curve`, and bounded `web-slot` leaf.

use egui::{Align2, FontId, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Vec2};

use crate::theme::{PalettePair, SurfaceContext, Theme, with_alpha};
use crate::widgets::{
    apply_monitor_accessibility, apply_slider_accessibility, brighten, draw_focus_ring,
    format_value, norm_to_value, parse_hex, resolve_palette, value_to_norm,
};
use crate::{Component, Parameter, ViewNetworkState, ViewQualityState};

const QUALITY_CYCLE: [&str; 4] = ["auto", "studio", "live", "eco"];

fn handle_numeric_text_entry(
    ui: &egui::Ui,
    response: &egui::Response,
    parameter: &Parameter,
    value: &mut f64,
    salt: &str,
) -> Option<String> {
    let buf_id = response.id.with(salt);
    let mut edit_buf: Option<String> = ui.data(|d| d.get_temp(buf_id));
    if response.has_focus() {
        let mut typed = String::new();
        ui.input(|i| {
            for ev in &i.events {
                if let egui::Event::Text(t) = ev {
                    for ch in t.chars() {
                        if ch.is_ascii_digit() || ch == '.' || ch == '-' {
                            typed.push(ch);
                        }
                    }
                }
            }
        });
        if !typed.is_empty() {
            let buf = edit_buf.get_or_insert_with(String::new);
            buf.push_str(&typed);
        }
        if let Some(buf) = edit_buf.as_mut() {
            if ui.input(|i| i.key_pressed(egui::Key::Backspace)) {
                buf.pop();
                if buf.is_empty() {
                    edit_buf = None;
                }
            } else if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                if let Ok(parsed) = buf.trim().parse::<f64>() {
                    *value = parsed.clamp(parameter.min, parameter.max);
                    if parameter.discrete {
                        *value = value.round();
                    }
                }
                edit_buf = None;
            } else if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                edit_buf = None;
            }
        }
    } else if let Some(buf) = edit_buf.take()
        && let Ok(parsed) = buf.trim().parse::<f64>()
    {
        *value = parsed.clamp(parameter.min, parameter.max);
        if parameter.discrete {
            *value = value.round();
        }
    }
    if let Some(ref buf) = edit_buf {
        ui.data_mut(|d| d.insert_temp(buf_id, buf.clone()));
    } else {
        ui.data_mut(|d| d.remove::<String>(buf_id));
    }
    edit_buf
}

/// Recessed numeric value cell with vertical drag, double-click reset, keyboard entry,
/// surface-aware ink (panel vs dark well), and disabled styling.
pub fn draw_value_cell_themed(
    ui: &mut egui::Ui,
    component: &Component,
    parameter: &Parameter,
    value: &mut f64,
    theme: &Theme,
    group_pair: Option<PalettePair>,
    surface: SurfaceContext,
) -> Rect {
    let disabled = component.disabled;
    let has_label = !component.label.is_empty();
    let default_h = if has_label { 34.0 } else { 24.0 };
    let height = component
        .height
        .or(component.style.height)
        .unwrap_or(default_h)
        .clamp(20.0, 64.0);
    let width = component
        .style
        .width
        .unwrap_or_else(|| ui.available_width())
        .max(48.0);
    let sense = if disabled {
        Sense::hover()
    } else {
        Sense::click_and_drag()
    };
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, height), sense);

    let edit_buf = if !disabled {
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
            let dy = -response.drag_delta().y as f64 * fine;
            let cur_t = value_to_norm(*value, parameter.min, parameter.max, &component.scale);
            let next_t = (cur_t + dy / 140.0).clamp(0.0, 1.0);
            *value = norm_to_value(next_t, parameter.min, parameter.max, &component.scale);
            if parameter.discrete {
                *value = value.round();
            }
        }
        if response.double_clicked() {
            *value = parameter.default.clamp(parameter.min, parameter.max);
        }
        let buf = handle_numeric_text_entry(ui, &response, parameter, value, "value_cell_buf");
        apply_slider_accessibility(
            ui,
            &response,
            component,
            parameter,
            value,
            egui::accesskit::Orientation::Vertical,
        );
        buf
    } else {
        let label = if component.label.is_empty() {
            component.path.trim_start_matches('/')
        } else {
            component.label.as_str()
        };
        let formatted = format_value(*value, parameter, &component.unit);
        ui.ctx().accesskit_node_builder(response.id, |b| {
            b.set_role(egui::accesskit::Role::Slider);
            b.set_label(label.to_owned());
            b.set_value(formatted);
            b.set_disabled();
        });
        None
    };

    let surf = surface.resolve(theme);
    let pair = resolve_palette(component, theme, group_pair);
    let accent = pair.colour;
    let r = component.style.radius.unwrap_or(theme.control_radius);
    let painter = ui.painter();

    let bg = if disabled {
        if surface == SurfaceContext::Well {
            theme.well
        } else {
            theme.surface_disabled()
        }
    } else {
        let default_bg = if surface == SurfaceContext::Well {
            surf.control
        } else {
            theme.well
        };
        let base = parse_hex(&component.style.background, default_bg);
        if response.hovered() || response.dragged() {
            if surface == SurfaceContext::Well {
                surf.control_hover
            } else {
                brighten(base, if theme.light { -6 } else { 8 })
            }
        } else {
            base
        }
    };
    let border = if disabled {
        surf.border
    } else if response.dragged() || response.has_focus() {
        accent
    } else if response.hovered() {
        theme.border_strong
    } else {
        surf.border
    };

    painter.rect_filled(rect, r, bg);
    // Subtle top accent lip when active/hovered
    if !disabled && (response.dragged() || response.has_focus()) {
        let lip = Rect::from_min_size(rect.min, Vec2::new(rect.width(), 2.0));
        painter.rect_filled(lip, r.min(2.0), accent);
    }

    let text_ink = if disabled {
        surf.disabled
    } else {
        parse_hex(&component.style.text, theme.contrast_ink(bg))
    };
    let label_ink = if disabled {
        surf.disabled
    } else if surface == SurfaceContext::Well {
        surf.muted
    } else {
        theme.well_text_muted
    };

    if has_label {
        painter.text(
            Pos2::new(rect.left() + 6.0, rect.top() + 7.5),
            Align2::LEFT_CENTER,
            component.label.to_ascii_uppercase(),
            FontId::proportional(8.5),
            label_ink,
        );
    }
    let val_text = if let Some(ref buf) = edit_buf {
        format!("{buf}_")
    } else {
        format_value(*value, parameter, &component.unit)
    };
    let val_y = if has_label {
        rect.top() + rect.height() * 0.68
    } else {
        rect.center().y
    };
    painter.text(
        Pos2::new(rect.center().x, val_y),
        Align2::CENTER_CENTER,
        val_text,
        FontId::monospace(11.5),
        if !disabled && response.dragged() {
            theme.palette_text(accent, SurfaceContext::Well)
        } else {
            text_ink
        },
    );
    painter.rect_stroke(rect, r, Stroke::new(1.0, border), StrokeKind::Inside);
    if !disabled && response.has_focus() {
        draw_focus_ring(painter, rect, r, theme);
    }
    rect
}

/// Inline discrete `‹ Choice ›` stepper with wrap-around and disabled styling.
pub fn draw_step_selector_themed(
    ui: &mut egui::Ui,
    component: &Component,
    value: &mut f64,
    theme: &Theme,
    group_pair: Option<PalettePair>,
    surface: SurfaceContext,
) -> Rect {
    let disabled = component.disabled;
    let count = component.choices.len();
    let choice_value = |index: usize| {
        component
            .choice_values
            .get(index)
            .copied()
            .unwrap_or(index as f64)
    };
    let cur_index = (0..count)
        .find(|&idx| (*value - choice_value(idx)).abs() < 1e-6)
        .unwrap_or(0);
    let wrap = component.wrap.unwrap_or(true);

    let step_choice = |from: usize, dir: i32| -> Option<usize> {
        if count == 0 {
            return None;
        }
        let mut cursor = from as i32;
        for _ in 0..count {
            cursor += dir;
            if wrap {
                cursor = cursor.rem_euclid(count as i32);
            } else if cursor < 0 || cursor >= count as i32 {
                return None;
            }
            let idx = cursor as usize;
            if !component.disabled_choices.contains(&idx) {
                return Some(idx);
            }
        }
        None
    };

    let height = component
        .height
        .or(component.style.height)
        .unwrap_or(theme.control_height.max(24.0))
        .clamp(20.0, 48.0);
    let width = component
        .style
        .width
        .unwrap_or_else(|| ui.available_width())
        .max(72.0);
    let sense = if disabled {
        Sense::hover()
    } else {
        Sense::click()
    };
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, height), sense);
    let arrow_w = (rect.width() * 0.2).clamp(18.0, 26.0);

    let mut step_dir = 0_i32;
    if !disabled {
        if response.hovered() {
            // Wheel down (-detent) advances to next choice (+1); wheel up (+detent) selects previous (-1).
            let detent = crate::widgets::read_wheel_discrete_detent(ui, response.id);
            if detent != 0 {
                step_dir -= detent.signum();
            }
        }
        if response.clicked()
            && let Some(pos) = response.interact_pointer_pos()
        {
            response.request_focus();
            if pos.x < rect.left() + arrow_w {
                step_dir = -1;
            } else {
                step_dir = 1;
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
            step_dir += ui.input(|i| {
                i32::from(
                    i.key_pressed(egui::Key::ArrowRight)
                        || i.key_pressed(egui::Key::ArrowUp)
                        || i.key_pressed(egui::Key::Space)
                        || i.key_pressed(egui::Key::Enter),
                ) - i32::from(
                    i.key_pressed(egui::Key::ArrowLeft) || i.key_pressed(egui::Key::ArrowDown),
                )
            });
            if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                ui.memory_mut(|m| m.surrender_focus(response.id));
            }
        }
        let ak_id = response.id.accesskit_id();
        for req in ui.input(|i| {
            i.events
                .iter()
                .filter_map(|ev| match ev {
                    egui::Event::AccessKitActionRequest(r) if r.target_node == ak_id => {
                        Some(r.clone())
                    }
                    _ => None,
                })
                .collect::<Vec<_>>()
        }) {
            match req.action {
                egui::accesskit::Action::Focus => response.request_focus(),
                egui::accesskit::Action::Click | egui::accesskit::Action::Increment => step_dir = 1,
                egui::accesskit::Action::Decrement => step_dir = -1,
                _ => {}
            }
        }
        if step_dir != 0
            && let Some(next_idx) = step_choice(cur_index, step_dir.signum())
        {
            *value = choice_value(next_idx);
        }
    }

    let final_index = (0..count)
        .find(|&idx| (*value - choice_value(idx)).abs() < 1e-6)
        .unwrap_or(cur_index);
    let chosen_text = component
        .choices
        .get(final_index)
        .map(String::as_str)
        .unwrap_or("—");

    let label = if component.label.is_empty() {
        component.path.trim_start_matches('/')
    } else {
        component.label.as_str()
    };
    ui.ctx().accesskit_node_builder(response.id, |b| {
        b.set_role(egui::accesskit::Role::ComboBox);
        b.set_label(label.to_owned());
        b.set_value(chosen_text.to_owned());
        if disabled {
            b.set_disabled();
        } else {
            b.add_action(egui::accesskit::Action::Focus);
            b.add_action(egui::accesskit::Action::Click);
            b.add_action(egui::accesskit::Action::Increment);
            b.add_action(egui::accesskit::Action::Decrement);
        }
    });

    let surf = surface.resolve(theme);
    let accent = resolve_palette(component, theme, group_pair).colour;
    let r = component.style.radius.unwrap_or(theme.control_radius);
    let painter = ui.painter();

    let bg = if disabled {
        if surface == SurfaceContext::Well {
            theme.well
        } else {
            theme.surface_disabled()
        }
    } else if response.hovered() {
        surf.control_hover
    } else {
        parse_hex(&component.style.background, surf.control)
    };
    let border = if disabled {
        surf.border
    } else if response.has_focus() {
        accent
    } else if response.hovered() {
        theme.border_strong
    } else {
        surf.border
    };
    painter.rect_filled(rect, r, bg);

    // Flanking dividers
    let div_col = with_alpha(surf.border, 0.75);
    painter.line_segment(
        [
            Pos2::new(rect.left() + arrow_w, rect.top() + 3.0),
            Pos2::new(rect.left() + arrow_w, rect.bottom() - 3.0),
        ],
        Stroke::new(1.0, div_col),
    );
    painter.line_segment(
        [
            Pos2::new(rect.right() - arrow_w, rect.top() + 3.0),
            Pos2::new(rect.right() - arrow_w, rect.bottom() - 3.0),
        ],
        Stroke::new(1.0, div_col),
    );

    let can_prev = !disabled && step_choice(final_index, -1).is_some();
    let can_next = !disabled && step_choice(final_index, 1).is_some();
    painter.text(
        Pos2::new(rect.left() + arrow_w * 0.5, rect.center().y),
        Align2::CENTER_CENTER,
        "‹",
        FontId::proportional(14.0),
        if can_prev { surf.muted } else { surf.disabled },
    );
    painter.text(
        Pos2::new(rect.right() - arrow_w * 0.5, rect.center().y),
        Align2::CENTER_CENTER,
        "›",
        FontId::proportional(14.0),
        if can_next { surf.muted } else { surf.disabled },
    );

    let text_col = if disabled {
        surf.disabled
    } else {
        parse_hex(&component.style.text, surf.text)
    };
    let center_text = if component.label.is_empty() || rect.width() < 150.0 {
        chosen_text.to_owned()
    } else {
        format!("{}: {chosen_text}", component.label)
    };
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        center_text,
        FontId::proportional(11.0),
        text_col,
    );
    painter.rect_stroke(rect, r, Stroke::new(1.0, border), StrokeKind::Inside);
    if !disabled && response.has_focus() {
        draw_focus_ring(painter, rect, r, theme);
    }
    rect
}

/// Large tabular numeric readout field with vertical drag, unit badge, and surface-aware ink.
pub fn draw_readout_field_themed(
    ui: &mut egui::Ui,
    component: &Component,
    parameter: &Parameter,
    value: &mut f64,
    theme: &Theme,
    group_pair: Option<PalettePair>,
    surface: SurfaceContext,
) -> Rect {
    let disabled = component.disabled;
    let height = component
        .height
        .or(component.style.height)
        .unwrap_or(46.0)
        .clamp(32.0, 88.0);
    let width = component
        .style
        .width
        .unwrap_or_else(|| ui.available_width())
        .max(80.0);
    let sense = if disabled {
        Sense::hover()
    } else {
        Sense::click_and_drag()
    };
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, height), sense);

    let edit_buf = if !disabled {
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
            let dy = -response.drag_delta().y as f64 * fine;
            let cur_t = value_to_norm(*value, parameter.min, parameter.max, &component.scale);
            let next_t = (cur_t + dy / 160.0).clamp(0.0, 1.0);
            *value = norm_to_value(next_t, parameter.min, parameter.max, &component.scale);
            if parameter.discrete {
                *value = value.round();
            }
        }
        if response.double_clicked() {
            *value = parameter.default.clamp(parameter.min, parameter.max);
        }
        let buf = handle_numeric_text_entry(ui, &response, parameter, value, "readout_field_buf");
        apply_slider_accessibility(
            ui,
            &response,
            component,
            parameter,
            value,
            egui::accesskit::Orientation::Vertical,
        );
        buf
    } else {
        let label = if component.label.is_empty() {
            component.path.trim_start_matches('/')
        } else {
            component.label.as_str()
        };
        let formatted = format_value(*value, parameter, &component.unit);
        ui.ctx().accesskit_node_builder(response.id, |b| {
            b.set_role(egui::accesskit::Role::Slider);
            b.set_label(label.to_owned());
            b.set_value(formatted);
            b.set_disabled();
        });
        None
    };

    let surf = surface.resolve(theme);
    let pair = resolve_palette(component, theme, group_pair);
    let accent = pair.colour;
    let r = component.style.radius.unwrap_or(theme.well_radius);
    let painter = ui.painter();

    let bg = if disabled {
        if surface == SurfaceContext::Well {
            theme.well
        } else {
            theme.surface_disabled()
        }
    } else {
        parse_hex(&component.style.background, theme.well)
    };
    let border = if disabled {
        surf.border
    } else if response.dragged() || response.has_focus() {
        accent
    } else if response.hovered() {
        theme.border_strong
    } else {
        theme.well_border()
    };

    painter.rect_filled(rect, r, bg);

    // Bottom progress hairline
    let norm = value_to_norm(*value, parameter.min, parameter.max, &component.scale) as f32;
    let bar_h = 2.5;
    let bar_y = rect.bottom() - bar_h - 1.0;
    painter.rect_filled(
        Rect::from_min_size(
            Pos2::new(rect.left() + 2.0, bar_y),
            Vec2::new((rect.width() - 4.0).max(0.0), bar_h),
        ),
        1.0,
        theme.well_border(),
    );
    if norm > 0.002 {
        painter.rect_filled(
            Rect::from_min_size(
                Pos2::new(rect.left() + 2.0, bar_y),
                Vec2::new((rect.width() - 4.0).max(0.0) * norm, bar_h),
            ),
            1.0,
            if disabled { surf.disabled } else { accent },
        );
    }

    if !component.label.is_empty() {
        painter.text(
            Pos2::new(rect.left() + 8.0, rect.top() + 9.0),
            Align2::LEFT_CENTER,
            component.label.to_ascii_uppercase(),
            FontId::proportional(9.0),
            if disabled {
                surf.disabled
            } else {
                theme.well_text_muted
            },
        );
    }
    if !component.unit.is_empty() {
        painter.text(
            Pos2::new(rect.right() - 8.0, rect.top() + 9.0),
            Align2::RIGHT_CENTER,
            &component.unit,
            FontId::monospace(9.0),
            if disabled {
                surf.disabled
            } else {
                theme.well_dim()
            },
        );
    }

    let readout_text = if let Some(ref buf) = edit_buf {
        format!("{buf}_")
    } else {
        format_value(*value, parameter, &component.unit)
    };
    let val_col = if disabled {
        surf.disabled
    } else if response.dragged() {
        brighten(theme.palette_text(accent, SurfaceContext::Well), 16)
    } else {
        parse_hex(&component.style.text, theme.well_text)
    };
    let val_y = if component.label.is_empty() {
        rect.center().y - 1.0
    } else {
        rect.top() + rect.height() * 0.62
    };
    painter.text(
        Pos2::new(rect.left() + 8.0, val_y),
        Align2::LEFT_CENTER,
        readout_text,
        FontId::monospace(component.font_size.unwrap_or(16.5).clamp(12.0, 26.0)),
        val_col,
    );
    painter.rect_stroke(rect, r, Stroke::new(1.0, border), StrokeKind::Inside);
    if !disabled && response.has_focus() {
        draw_focus_ring(painter, rect, r, theme);
    }
    rect
}

/// Quality mode/tier status pill. Clicking cycles `auto -> studio -> live -> eco`
/// and returns `Some(next_mode)` for emitting `quality.setMode`.
pub fn draw_quality_badge_themed(
    ui: &mut egui::Ui,
    component: &Component,
    quality: &ViewQualityState,
    theme: &Theme,
    surface: SurfaceContext,
) -> (Rect, Option<String>) {
    let disabled = component.disabled;
    let mode = if quality.mode.is_empty() {
        "auto"
    } else {
        quality.mode.as_str()
    };
    let tier = if quality.effective_tier.is_empty() {
        "studio"
    } else {
        quality.effective_tier.as_str()
    };
    let pill_text = if quality.offline {
        format!("OFFLINE · {}", tier.to_ascii_uppercase())
    } else if mode.eq_ignore_ascii_case("auto") {
        format!("AUTO · {}", tier.to_ascii_uppercase())
    } else {
        mode.to_ascii_uppercase()
    };
    let prefix = if component.label.is_empty() {
        String::new()
    } else {
        format!("{} ", component.label)
    };
    let display = format!("{prefix}{pill_text}");

    let height = component
        .height
        .or(component.style.height)
        .unwrap_or(24.0)
        .clamp(20.0, 36.0);
    let font = FontId::monospace(10.5);
    let text_w = ui
        .painter()
        .layout_no_wrap(display.clone(), font.clone(), theme.text)
        .size()
        .x;
    let width = component
        .style
        .width
        .unwrap_or_else(|| (text_w + 28.0).min(ui.available_width().max(84.0)))
        .max(76.0);
    let sense = if disabled {
        Sense::hover()
    } else {
        Sense::click()
    };
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, height), sense);

    let mut activate = !disabled && response.clicked();
    if activate {
        response.request_focus();
    }
    if !disabled
        && response.has_focus()
        && ui.input(|i| i.key_pressed(egui::Key::Space) || i.key_pressed(egui::Key::Enter))
    {
        activate = true;
    }
    let ak_id = response.id.accesskit_id();
    for req in ui.input(|i| {
        i.events
            .iter()
            .filter_map(|ev| match ev {
                egui::Event::AccessKitActionRequest(r) if r.target_node == ak_id => Some(r.clone()),
                _ => None,
            })
            .collect::<Vec<_>>()
    }) {
        match req.action {
            egui::accesskit::Action::Focus if !disabled => response.request_focus(),
            egui::accesskit::Action::Click if !disabled => activate = true,
            _ => {}
        }
    }

    let next_mode = if activate {
        let cur_idx = QUALITY_CYCLE
            .iter()
            .position(|m| m.eq_ignore_ascii_case(mode))
            .unwrap_or(0);
        Some(QUALITY_CYCLE[(cur_idx + 1) % QUALITY_CYCLE.len()].to_owned())
    } else {
        None
    };

    ui.ctx().accesskit_node_builder(response.id, |b| {
        b.set_role(egui::accesskit::Role::Button);
        b.set_label(if component.label.is_empty() {
            "Audio Quality Mode".to_owned()
        } else {
            component.label.clone()
        });
        b.set_value(pill_text.clone());
        if disabled {
            b.set_disabled();
        } else {
            b.add_action(egui::accesskit::Action::Focus);
            b.add_action(egui::accesskit::Action::Click);
        }
    });

    let surf = surface.resolve(theme);
    let dot_col = if disabled {
        surf.disabled
    } else if quality.offline || tier.eq_ignore_ascii_case("studio") {
        theme.live
    } else if tier.eq_ignore_ascii_case("live") {
        theme.warn
    } else {
        theme.accent
    };
    let r = component
        .style
        .radius
        .unwrap_or((height * 0.5).min(theme.control_radius + 8.0));
    let painter = ui.painter();
    let bg = if disabled {
        theme.surface_disabled()
    } else if response.hovered() {
        surf.control_hover
    } else {
        parse_hex(&component.style.background, surf.control)
    };
    let border = if response.hovered() || response.has_focus() {
        dot_col
    } else {
        surf.border
    };
    painter.rect_filled(rect, r, bg);
    painter.rect_stroke(rect, r, Stroke::new(1.0, border), StrokeKind::Inside);
    let dot_pos = Pos2::new(rect.left() + 10.0, rect.center().y);
    painter.circle_filled(dot_pos, 3.2, dot_col);
    painter.text(
        Pos2::new(rect.left() + 19.0, rect.center().y),
        Align2::LEFT_CENTER,
        display,
        font,
        if disabled { surf.disabled } else { surf.text },
    );
    if !disabled && response.has_focus() {
        draw_focus_ring(painter, rect, r, theme);
    }
    (rect, next_mode)
}

/// Opt-in OSC / OSCQuery / Ableton Link network status pill (off by default).
pub fn draw_network_status_themed(
    ui: &mut egui::Ui,
    component: &Component,
    network: &ViewNetworkState,
    theme: &Theme,
    surface: SurfaceContext,
) -> Rect {
    let has_err = network
        .error
        .as_deref()
        .is_some_and(|e| !e.trim().is_empty());
    let summary = if has_err {
        "NET ERR".to_owned()
    } else if !network.active {
        "NET OFF".to_owned()
    } else {
        let mut parts = Vec::<String>::new();
        if network.osc_port > 0 {
            parts.push(format!("OSC :{}", network.osc_port));
        }
        if network
            .osc_query_url
            .as_deref()
            .is_some_and(|u| !u.is_empty())
        {
            parts.push("OSCQ".to_owned());
        }
        if network.link_peers > 0 || network.link_tempo.is_some() {
            parts.push(format!("LINK {}", network.link_peers));
        }
        if parts.is_empty() {
            "NET ACTIVE".to_owned()
        } else {
            parts.join(" · ")
        }
    };
    let display = if component.label.is_empty() {
        summary.clone()
    } else {
        format!("{} {summary}", component.label)
    };

    let height = component
        .height
        .or(component.style.height)
        .unwrap_or(24.0)
        .clamp(20.0, 36.0);
    let font = FontId::monospace(10.5);
    let text_w = ui
        .painter()
        .layout_no_wrap(display.clone(), font.clone(), theme.text)
        .size()
        .x;
    let width = component
        .style
        .width
        .unwrap_or_else(|| (text_w + 28.0).min(ui.available_width().max(84.0)))
        .max(76.0);
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());

    if let Some(err) = network.error.as_deref().filter(|e| !e.trim().is_empty()) {
        response.clone().on_hover_text(err);
    }
    apply_monitor_accessibility(
        ui,
        &response,
        egui::accesskit::Role::Status,
        if component.label.is_empty() {
            "Network Bridge Status"
        } else {
            component.label.as_str()
        },
        summary,
        None,
    );

    let surf = surface.resolve(theme);
    let dot_col = if has_err {
        theme.err
    } else if network.active {
        theme.live
    } else {
        surf.dim
    };
    let r = component
        .style
        .radius
        .unwrap_or((height * 0.5).min(theme.control_radius + 8.0));
    let painter = ui.painter();
    let bg = parse_hex(&component.style.background, surf.control);
    let border = if has_err {
        theme.err
    } else if network.active {
        with_alpha(theme.live, 0.65)
    } else {
        surf.border
    };
    painter.rect_filled(rect, r, bg);
    painter.rect_stroke(rect, r, Stroke::new(1.0, border), StrokeKind::Inside);
    painter.circle_filled(Pos2::new(rect.left() + 10.0, rect.center().y), 3.2, dot_col);
    painter.text(
        Pos2::new(rect.left() + 19.0, rect.center().y),
        Align2::LEFT_CENTER,
        display,
        font,
        if network.active || has_err {
            surf.text
        } else {
            surf.muted
        },
    );
    rect
}

/// Interactive transfer/shaper curve display (`curve`).
/// Renders either explicit `component.points` or a live tanh transfer shaper curve driven
/// by `(drive, symmetry)` with pointer drag when bound to parameter paths.
pub fn draw_curve_themed(
    ui: &mut egui::Ui,
    component: &Component,
    drive: f64,
    symmetry: f64,
    interactive: bool,
    theme: &Theme,
    group_pair: Option<PalettePair>,
) -> (Rect, Option<(f64, f64)>) {
    let height = component
        .height
        .or(component.style.height)
        .unwrap_or(108.0)
        .clamp(48.0, 320.0);
    let sense = if interactive && !component.disabled {
        Sense::click_and_drag()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(Vec2::new(ui.available_width(), height), sense);

    let mut cur_drive = drive.clamp(0.0, 1.0);
    let mut cur_sym = symmetry.clamp(0.0, 1.0);
    let mut edited = None;

    if interactive && !component.disabled {
        if (response.dragged() || response.clicked())
            && let Some(pos) = response.interact_pointer_pos()
        {
            response.request_focus();
            cur_sym = ((pos.x - rect.left()) / rect.width().max(1.0)).clamp(0.0, 1.0) as f64;
            cur_drive =
                (1.0 - (pos.y - rect.top()) / rect.height().max(1.0)).clamp(0.0, 1.0) as f64;
            edited = Some((cur_drive, cur_sym));
        }
        if response.double_clicked() {
            cur_drive = 0.45;
            cur_sym = 0.5;
            edited = Some((cur_drive, cur_sym));
        }
    }

    let label = if component.label.is_empty() {
        "CURVE"
    } else {
        component.label.as_str()
    };
    apply_monitor_accessibility(
        ui,
        &response,
        if interactive {
            egui::accesskit::Role::Slider
        } else {
            egui::accesskit::Role::Image
        },
        label,
        format!("Drive {:.0}%", cur_drive * 100.0),
        interactive.then_some((cur_drive, 0.0, 1.0)),
    );

    let r = component.style.radius.unwrap_or(theme.well_radius);
    let painter = ui.painter_at(rect);
    let bg = parse_hex(&component.style.background, theme.well);
    painter.rect_filled(rect, r, bg);

    // Gridlines
    for i in 1..4 {
        let y = rect.top() + rect.height() * i as f32 / 4.0;
        painter.line_segment(
            [Pos2::new(rect.left(), y), Pos2::new(rect.right(), y)],
            Stroke::new(1.0, theme.grid),
        );
    }
    let cx = rect.center().x;
    painter.line_segment(
        [Pos2::new(cx, rect.top()), Pos2::new(cx, rect.bottom())],
        Stroke::new(1.0, theme.grid),
    );

    let pair = resolve_palette(component, theme, group_pair);
    let accent = parse_hex(&component.color, pair.colour);

    if !component.points.is_empty() {
        let points: Vec<Pos2> = component
            .points
            .iter()
            .take(1024)
            .map(|p| {
                Pos2::new(
                    rect.left() + p[0].clamp(0.0, 1.0) * rect.width(),
                    rect.top() + (1.0 - p[1].clamp(0.0, 1.0)) * rect.height(),
                )
            })
            .collect();
        if points.len() >= 2 {
            painter.add(Shape::line(points, Stroke::new(1.85, accent)));
        }
    } else {
        let pad = 8.0;
        let gw = (rect.width() - pad * 2.0).max(10.0);
        let gh = (rect.height() - 24.0).max(10.0);
        let top = rect.top() + 16.0;
        // Linear reference diagonal
        painter.line_segment(
            [
                Pos2::new(rect.left() + pad, top + gh),
                Pos2::new(rect.left() + pad + gw, top),
            ],
            Stroke::new(1.0, with_alpha(theme.well_border(), 0.7)),
        );
        // Transfer shaper curve (matching dsp-widgets.js::mountCurve)
        let gain = 1.0 + cur_drive * 6.0;
        let norm_denom = gain.tanh().max(1e-6);
        let bias = (cur_sym - 0.5) * 0.6;
        let pts: Vec<Pos2> = (0..=64)
            .map(|i| {
                let u = i as f64 / 64.0;
                let x_in = u * 2.0 - 1.0;
                let y_out = (((x_in + bias) * gain).tanh() / norm_denom).clamp(-1.0, 1.0);
                Pos2::new(
                    rect.left() + pad + u as f32 * gw,
                    top + ((1.0 - y_out) * 0.5) as f32 * gh,
                )
            })
            .collect();
        painter.add(Shape::line(pts, Stroke::new(2.0, accent)));
    }

    if !component.label.is_empty() {
        painter.text(
            rect.left_top() + Vec2::new(6.0, 4.0),
            Align2::LEFT_TOP,
            &component.label,
            FontId::monospace(10.0),
            parse_hex(
                &component.style.text,
                theme.palette_text(accent, SurfaceContext::Well),
            ),
        );
    }
    if interactive || component.points.is_empty() {
        painter.text(
            rect.right_top() + Vec2::new(-6.0, 4.0),
            Align2::RIGHT_TOP,
            format!("{:.0}%", cur_drive * 100.0),
            FontId::monospace(9.5),
            theme.well_text_muted,
        );
    }
    let border_col = if response.dragged() {
        accent
    } else {
        parse_hex(&component.style.border, theme.well_border())
    };
    painter.rect_stroke(rect, r, Stroke::new(1.0, border_col), StrokeKind::Inside);
    if response.has_focus() {
        draw_focus_ring(ui.painter(), rect, r, theme);
    }
    (rect, edited)
}

/// Optional bounded `web-slot` leaf reserving an exact sub-rect for an optional OS
/// child WebView host, painting a themed inset fallback frame when unmounted.
pub fn draw_web_slot_themed(
    ui: &mut egui::Ui,
    component: &Component,
    theme: &Theme,
    surface: SurfaceContext,
) -> Rect {
    let height = component
        .height
        .or(component.style.height)
        .unwrap_or(180.0)
        .clamp(48.0, 1200.0);
    let width = component
        .style
        .width
        .unwrap_or_else(|| ui.available_width())
        .max(64.0);
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());

    let fallback_text = if !component.fallback_label.is_empty() {
        component.fallback_label.as_str()
    } else if !component.label.is_empty() {
        component.label.as_str()
    } else if !component.url.is_empty() {
        component.url.as_str()
    } else {
        "Embedded WebView Slot"
    };
    apply_monitor_accessibility(
        ui,
        &response,
        egui::accesskit::Role::Region,
        if component.label.is_empty() {
            "WebView Slot"
        } else {
            component.label.as_str()
        },
        fallback_text.to_owned(),
        None,
    );

    let surf = surface.resolve(theme);
    let r = component.style.radius.unwrap_or(theme.well_radius);
    let painter = ui.painter_at(rect);
    let bg = parse_hex(&component.style.background, theme.well);
    let border = parse_hex(&component.style.border, theme.well_border());
    painter.rect_filled(rect, r, bg);
    painter.rect_stroke(rect, r, Stroke::new(1.0, border), StrokeKind::Inside);

    // Subtle corner brackets marking the bounded child WebView viewport
    let tick = 8.0_f32.min(rect.width() * 0.2).min(rect.height() * 0.2);
    let bracket_stroke = Stroke::new(1.2, with_alpha(theme.well_accent, 0.55));
    let corners = [
        (rect.left_top() + Vec2::new(6.0, 6.0), 1.0_f32, 1.0_f32),
        (rect.right_top() + Vec2::new(-6.0, 6.0), -1.0, 1.0),
        (rect.left_bottom() + Vec2::new(6.0, -6.0), 1.0, -1.0),
        (rect.right_bottom() + Vec2::new(-6.0, -6.0), -1.0, -1.0),
    ];
    for (pt, dx, dy) in corners {
        painter.line_segment([pt, pt + Vec2::new(dx * tick, 0.0)], bracket_stroke);
        painter.line_segment([pt, pt + Vec2::new(0.0, dy * tick)], bracket_stroke);
    }

    painter.text(
        rect.center() - Vec2::new(0.0, if component.url.is_empty() { 0.0 } else { 7.0 }),
        Align2::CENTER_CENTER,
        fallback_text,
        FontId::proportional(11.5),
        if surface == SurfaceContext::Well {
            surf.muted
        } else {
            theme.well_text_muted
        },
    );
    if !component.url.is_empty() && fallback_text != component.url {
        painter.text(
            rect.center() + Vec2::new(0.0, 9.0),
            Align2::CENTER_CENTER,
            &component.url,
            FontId::monospace(9.5),
            theme.well_dim(),
        );
    }
    rect
}
