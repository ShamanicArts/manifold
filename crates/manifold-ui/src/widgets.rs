//! Native egui ports of Manifold's original widget primitives
//! (`my-plugin-experiment/manifold/ui/widgets/*.lua`), matching
//! `@shamanicarts/manifold-ui-web/widgets.js` 1:1.

use crate::theme::{PalettePair, Theme, ToggleStyle};
use crate::{Component, Parameter};
use egui::{Align2, Color32, FontId, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Vec2};

/// Apply keyboard navigation, AccessKit action handling (`Increment`, `Decrement`, `SetValue`),
/// and semantic screen-reader metadata (`Role::Slider`, label, formatted value, numeric bounds)
/// to any custom Manifold numeric parameter widget (`knob`, `slider`, `numberbox`).
pub fn apply_slider_accessibility(
    ui: &egui::Ui,
    response: &egui::Response,
    component: &Component,
    parameter: &Parameter,
    value: &mut f64,
) {
    let step = if parameter.discrete {
        1.0
    } else {
        ((parameter.max - parameter.min).abs() / 50.0).max(1e-4)
    };
    if response.has_focus() {
        let shift = ui.input(|i| i.modifiers.shift);
        let fine = if shift && !parameter.discrete {
            0.2
        } else {
            1.0
        };
        let delta = ui.input(|i| {
            f64::from(
                (i.key_pressed(egui::Key::ArrowRight) || i.key_pressed(egui::Key::ArrowUp)) as u8,
            ) - f64::from(
                (i.key_pressed(egui::Key::ArrowLeft) || i.key_pressed(egui::Key::ArrowDown)) as u8,
            )
        });
        if delta != 0.0 {
            if component.scale.eq_ignore_ascii_case("log") && !parameter.discrete {
                let t = value_to_norm(*value, parameter.min, parameter.max, &component.scale);
                *value = norm_to_value(
                    t + delta * 0.02 * fine,
                    parameter.min,
                    parameter.max,
                    &component.scale,
                );
            } else {
                *value += delta * step * fine;
            }
        }
        if ui.input(|i| i.key_pressed(egui::Key::PageUp)) {
            let t = value_to_norm(*value, parameter.min, parameter.max, &component.scale);
            *value = norm_to_value(t + 0.1, parameter.min, parameter.max, &component.scale);
        }
        if ui.input(|i| i.key_pressed(egui::Key::PageDown)) {
            let t = value_to_norm(*value, parameter.min, parameter.max, &component.scale);
            *value = norm_to_value(t - 0.1, parameter.min, parameter.max, &component.scale);
        }
        if ui.input(|i| i.key_pressed(egui::Key::Home)) {
            *value = parameter.min;
        }
        if ui.input(|i| i.key_pressed(egui::Key::End)) {
            *value = parameter.max;
        }
        if ui.input(|i| i.key_pressed(egui::Key::Backspace) || i.key_pressed(egui::Key::Delete)) {
            *value = parameter.default;
        }
    }

    let ak_id = response.id.accesskit_id();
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
            egui::accesskit::Action::Increment => {
                if component.scale.eq_ignore_ascii_case("log") && !parameter.discrete {
                    let t = value_to_norm(*value, parameter.min, parameter.max, &component.scale);
                    *value =
                        norm_to_value(t + 0.02, parameter.min, parameter.max, &component.scale);
                } else {
                    *value += step;
                }
            }
            egui::accesskit::Action::Decrement => {
                if component.scale.eq_ignore_ascii_case("log") && !parameter.discrete {
                    let t = value_to_norm(*value, parameter.min, parameter.max, &component.scale);
                    *value =
                        norm_to_value(t - 0.02, parameter.min, parameter.max, &component.scale);
                } else {
                    *value -= step;
                }
            }
            egui::accesskit::Action::SetValue => {
                if let Some(egui::accesskit::ActionData::NumericValue(v)) = req.data {
                    *value = v;
                } else if let Some(egui::accesskit::ActionData::Value(s)) = req.data
                    && let Ok(v) = s.trim().parse::<f64>()
                {
                    *value = v;
                }
            }
            _ => {}
        }
    }

    *value = value.clamp(parameter.min, parameter.max);
    if parameter.discrete {
        *value = value.round().clamp(parameter.min, parameter.max);
    }

    let formatted = format_value(*value, parameter, &component.unit);
    let label = if component.label.is_empty() {
        component.path.trim_start_matches('/')
    } else {
        component.label.as_str()
    };
    response
        .widget_info(|| egui::WidgetInfo::slider(true, *value, format!("{label}: {formatted}")));
    ui.ctx().accesskit_node_builder(response.id, |builder| {
        builder.set_role(egui::accesskit::Role::Slider);
        builder.set_label(label.to_owned());
        builder.set_value(formatted);
        builder.set_min_numeric_value(parameter.min);
        builder.set_max_numeric_value(parameter.max);
        builder.set_numeric_value(*value);
        builder.set_numeric_value_step(step);
        builder.add_action(egui::accesskit::Action::Increment);
        builder.add_action(egui::accesskit::Action::Decrement);
        builder.add_action(egui::accesskit::Action::SetValue);
    });
}

pub fn brighten(c: Color32, delta: i16) -> Color32 {
    let shift = |v: u8| (i16::from(v) + delta).clamp(0, 255) as u8;
    Color32::from_rgba_unmultiplied(shift(c.r()), shift(c.g()), shift(c.b()), c.a())
}

pub fn parse_hex(value: &str, fallback: Color32) -> Color32 {
    if value.len() != 7 || !value.starts_with('#') {
        return fallback;
    }
    u32::from_str_radix(&value[1..], 16)
        .map(|rgb| Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8))
        .unwrap_or(fallback)
}

/// Map physical parameter value to normalized `0..=1`, honoring `scale == "log"`.
pub fn value_to_norm(value: f64, min: f64, max: f64, scale: &str) -> f64 {
    if scale.eq_ignore_ascii_case("log") && min > 0.0 && max > min {
        let clamped = value.clamp(min, max);
        ((clamped / min).ln() / (max / min).ln()).clamp(0.0, 1.0)
    } else if max > min {
        ((value - min) / (max - min)).clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// Map normalized `0..=1` back to physical value, honoring `scale == "log"`.
pub fn norm_to_value(t: f64, min: f64, max: f64, scale: &str) -> f64 {
    let k = t.clamp(0.0, 1.0);
    if scale.eq_ignore_ascii_case("log") && min > 0.0 && max > min {
        (min * (max / min).powf(k)).clamp(min, max)
    } else {
        (min + k * (max - min)).clamp(min, max)
    }
}

/// Shared unit-aware value formatter mirrored 1:1 in JS `widgets.js::formatControlValue`.
pub fn format_value(value: f64, parameter: &Parameter, unit: &str) -> String {
    if !value.is_finite() {
        return "—".to_owned();
    }
    let u = unit.trim();
    if u == "Hz" {
        if value.abs() >= 1000.0 {
            return format!("{:.2} kHz", value / 1000.0);
        }
        if value.abs() >= 100.0 {
            return format!("{:.0} Hz", value);
        }
        return format!("{:.1} Hz", value);
    }
    if u == "s" {
        if value.abs() < 1.0 {
            let ms = value * 1000.0;
            return if ms >= 10.0 {
                format!("{:.0} ms", ms)
            } else {
                format!("{:.1} ms", ms)
            };
        }
        return format!("{:.2} s", value);
    }
    if u == "BPM" {
        return if (value - value.round()).abs() < 0.05 {
            format!("{:.0} BPM", value)
        } else {
            format!("{:.1} BPM", value)
        };
    }
    if u == "ct" {
        return if (value - value.round()).abs() < 0.05 {
            format!("{:.0} ct", value)
        } else {
            format!("{:.1} ct", value)
        };
    }
    if u == "%" || u == "dB" {
        let num = if parameter.discrete {
            format!("{:.0}", value)
        } else {
            format!("{:.1}", value)
        };
        return if u == "%" {
            format!("{num}%")
        } else {
            format!("{num} dB")
        };
    }
    let span = (parameter.max - parameter.min).abs();
    let num = if parameter.discrete || span >= 100.0 || value.abs() >= 100.0 {
        format!("{:.0}", value)
    } else if value.abs() > 0.0 && value.abs() < 0.1 {
        format!("{:.3}", value)
    } else {
        format!("{:.2}", value)
    };
    if u.is_empty() {
        num
    } else {
        format!("{num} {u}")
    }
}

/// Resolve a component's effective `(accent, tinted_track_bg)` pair:
/// `component.style.accent` > `component.palette` > group palette > `theme.accent`.
pub fn resolve_palette(
    component: &Component,
    theme: &Theme,
    group_pair: Option<PalettePair>,
) -> PalettePair {
    if !component.style.accent.is_empty() {
        let colour = parse_hex(&component.style.accent, theme.accent);
        let bg = if !component.style.background.is_empty() {
            parse_hex(&component.style.background, theme.well)
        } else {
            theme.well
        };
        return PalettePair { colour, bg };
    }
    if let Some(pair) = theme.palette_pair(&component.palette) {
        return pair;
    }
    if let Some(pair) = group_pair {
        return pair;
    }
    PalettePair {
        colour: theme.accent,
        bg: theme.well,
    }
}

/// Port of `toggle.lua` with clear LED / switch / fill visual semantics
/// distinct from momentary action buttons.
pub fn draw_toggle(ui: &mut egui::Ui, component: &Component, value: &mut f64) -> Rect {
    draw_toggle_themed(ui, component, value, &Theme::default())
}

pub fn draw_toggle_themed(
    ui: &mut egui::Ui,
    component: &Component,
    value: &mut f64,
    theme: &Theme,
) -> Rect {
    let (rect, response) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), theme.control_height),
        Sense::click(),
    );
    if response.clicked() {
        *value = if *value >= 0.5 { 0.0 } else { 1.0 };
    }
    let on = *value >= 0.5;
    let a11y_label = if component.label.is_empty() {
        component.path.trim_start_matches('/')
    } else {
        component.label.as_str()
    };
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Checkbox, true, on, a11y_label)
    });
    ui.ctx().accesskit_node_builder(response.id, |builder| {
        builder.set_role(egui::accesskit::Role::CheckBox);
        builder.set_label(a11y_label.to_owned());
        builder.set_toggled(if on {
            egui::accesskit::Toggled::True
        } else {
            egui::accesskit::Toggled::False
        });
    });
    let accent = resolve_palette(component, theme, None).colour;
    let r = theme.control_radius;
    let painter = ui.painter();
    let label = if component.label.is_empty() {
        if on { "ON" } else { "OFF" }
    } else {
        &component.label
    };
    let font = FontId::proportional(11.0);

    if theme.toggle_style == ToggleStyle::Fill {
        let bg = if on {
            accent
        } else if response.hovered() {
            theme.control_hover
        } else {
            parse_hex(&component.style.background, theme.control)
        };
        painter.rect_filled(rect, r, bg);
        painter.rect_stroke(rect, r, Stroke::new(1.0, theme.border), StrokeKind::Inside);
        let fg = if on {
            theme.accent_ink
        } else {
            parse_hex(&component.style.text, theme.text)
        };
        painter.text(rect.center(), Align2::CENTER_CENTER, label, font, fg);
        return rect;
    }

    let bg = if response.hovered() {
        theme.control_hover
    } else if on {
        theme.control
    } else {
        parse_hex(&component.style.background, theme.well)
    };
    let border = if on {
        accent
    } else if response.hovered() {
        theme.border_strong
    } else {
        theme.border
    };
    painter.rect_filled(rect, r, bg);
    painter.rect_stroke(rect, r, Stroke::new(1.0, border), StrokeKind::Inside);

    if theme.toggle_style == ToggleStyle::Switch {
        let sw_rect = Rect::from_min_size(
            Pos2::new(rect.left() + 7.0, rect.center().y - 6.0),
            Vec2::new(24.0, 12.0),
        );
        painter.rect_filled(sw_rect, 6.0, if on { accent } else { theme.border_strong });
        let kx = if on {
            sw_rect.right() - 6.0
        } else {
            sw_rect.left() + 6.0
        };
        painter.circle_filled(
            Pos2::new(kx, sw_rect.center().y),
            4.0,
            if on { theme.accent_ink } else { theme.panel },
        );
        painter.text(
            Pos2::new(sw_rect.right() + 7.0, rect.center().y),
            Align2::LEFT_CENTER,
            label,
            font,
            if on || response.hovered() {
                theme.text
            } else {
                theme.well_text_muted
            },
        );
    } else {
        let led = Pos2::new(rect.left() + 11.0, rect.center().y);
        if on {
            painter.circle_filled(
                led,
                5.5,
                Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 72),
            );
        }
        painter.circle_filled(led, 3.2, if on { accent } else { theme.border_strong });
        painter.text(
            Pos2::new(rect.left() + 21.0, rect.center().y),
            Align2::LEFT_CENTER,
            label,
            font,
            if on || response.hovered() {
                theme.text
            } else {
                theme.well_text_muted
            },
        );
    }
    rect
}

/// Port of `segmented.lua`: multi-segment selector bar using active Manifold `Theme`.
pub fn draw_segmented(ui: &mut egui::Ui, component: &Component, value: &mut f64) -> Rect {
    draw_segmented_themed(ui, component, value, &Theme::default())
}

pub fn draw_segmented_themed(
    ui: &mut egui::Ui,
    component: &Component,
    value: &mut f64,
    theme: &Theme,
) -> Rect {
    let count = component.choices.len().max(1);
    let (rect, response) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), theme.control_height),
        Sense::click(),
    );
    let choice_value = |index: usize| {
        component
            .choice_values
            .get(index)
            .copied()
            .unwrap_or(index as f64)
    };
    if response.clicked()
        && let Some(pos) = response.interact_pointer_pos()
    {
        let idx = (((pos.x - rect.left()) / rect.width().max(1.0)) * count as f32)
            .floor()
            .clamp(0.0, (count - 1) as f32) as usize;
        if !component.disabled_choices.contains(&idx) {
            *value = choice_value(idx);
        }
    }
    let bg = parse_hex(&component.style.background, theme.well);
    let selected_bg = resolve_palette(component, theme, None).colour;
    let text_col = parse_hex(&component.style.text, theme.well_text_muted);
    let r = theme.control_radius;
    let painter = ui.painter();
    painter.rect_filled(rect, r, bg);

    let cell_w = rect.width() / count as f32;
    for (index, label) in component.choices.iter().enumerate() {
        let cell = Rect::from_min_size(
            Pos2::new(rect.left() + cell_w * index as f32, rect.top()),
            Vec2::new(cell_w, rect.height()),
        );
        let active = (*value - choice_value(index)).abs() < 1e-6;
        let disabled = component.disabled_choices.contains(&index);
        if active {
            painter.rect_filled(cell.shrink(1.0), (r - 0.5).max(0.0), selected_bg);
        }
        if index > 0 {
            painter.line_segment(
                [
                    Pos2::new(cell.left(), rect.top() + 2.0),
                    Pos2::new(cell.left(), rect.bottom() - 2.0),
                ],
                Stroke::new(1.0, theme.border),
            );
        }
        let fg = if disabled {
            theme.text_dim
        } else if active {
            theme.accent_ink
        } else {
            text_col
        };
        painter.text(
            cell.center(),
            Align2::CENTER_CENTER,
            label,
            FontId::proportional(11.0),
            fg,
        );
    }
    painter.rect_stroke(rect, r, Stroke::new(1.0, theme.border), StrokeKind::Inside);
    rect
}

/// Port of `numberbox.lua`: box with flanking `−`/`+` buttons,
/// vertical divider lines, top 9.5px label + 12.5px colored value, vertical drag & dblclick reset.
pub fn draw_numberbox(
    ui: &mut egui::Ui,
    component: &Component,
    parameter: &Parameter,
    value: &mut f64,
) -> Rect {
    draw_numberbox_themed(ui, component, parameter, value, &Theme::default())
}

pub fn draw_numberbox_themed(
    ui: &mut egui::Ui,
    component: &Component,
    parameter: &Parameter,
    value: &mut f64,
    theme: &Theme,
) -> Rect {
    let (rect, response) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), 34.0),
        Sense::click_and_drag(),
    );
    let btn_w = (rect.width() * 0.2).clamp(18.0, 24.0);
    let step = if parameter.discrete {
        1.0
    } else {
        ((parameter.max - parameter.min) / 100.0).max(0.01)
    };
    if response.clicked()
        && let Some(pos) = response.interact_pointer_pos()
    {
        if pos.x < rect.left() + btn_w {
            *value = (*value - step).clamp(parameter.min, parameter.max);
        } else if pos.x > rect.right() - btn_w {
            *value = (*value + step).clamp(parameter.min, parameter.max);
        }
    }
    if response.dragged() {
        let dy = -response.drag_delta().y as f64;
        let range = (parameter.max - parameter.min).max(1e-6);
        *value = (*value + (dy / 140.0) * range).clamp(parameter.min, parameter.max);
        if parameter.discrete {
            *value = value.round();
        }
    }
    if response.double_clicked() {
        *value = parameter.default.clamp(parameter.min, parameter.max);
    }
    apply_slider_accessibility(ui, &response, component, parameter, value);

    let bg = parse_hex(&component.style.background, theme.well);
    let accent = resolve_palette(component, theme, None).colour;
    let r = theme.control_radius;
    let painter = ui.painter();
    painter.rect_filled(rect, r, bg);
    painter.line_segment(
        [
            Pos2::new(rect.left() + btn_w, rect.top() + 3.0),
            Pos2::new(rect.left() + btn_w, rect.bottom() - 3.0),
        ],
        Stroke::new(1.0, theme.border),
    );
    painter.line_segment(
        [
            Pos2::new(rect.right() - btn_w, rect.top() + 3.0),
            Pos2::new(rect.right() - btn_w, rect.bottom() - 3.0),
        ],
        Stroke::new(1.0, theme.border),
    );
    let muted = theme.text_muted;
    painter.text(
        Pos2::new(rect.left() + btn_w * 0.5, rect.center().y),
        Align2::CENTER_CENTER,
        "−",
        FontId::proportional(14.0),
        muted,
    );
    painter.text(
        Pos2::new(rect.right() - btn_w * 0.5, rect.center().y),
        Align2::CENTER_CENTER,
        "+",
        FontId::proportional(14.0),
        muted,
    );
    if !component.label.is_empty() {
        painter.text(
            Pos2::new(rect.center().x, rect.top() + 8.0),
            Align2::CENTER_CENTER,
            &component.label,
            FontId::proportional(9.5),
            muted,
        );
    }
    let text = format_value(*value, parameter, &component.unit);
    let val_y = if component.label.is_empty() {
        rect.center().y
    } else {
        rect.top() + rect.height() * 0.68
    };
    painter.text(
        Pos2::new(rect.center().x, val_y),
        Align2::CENTER_CENTER,
        text,
        FontId::proportional(12.5),
        if response.dragged() {
            brighten(accent, 22)
        } else {
            accent
        },
    );
    painter.rect_stroke(
        rect,
        r,
        Stroke::new(
            1.0,
            if response.dragged() {
                accent
            } else {
                theme.border
            },
        ),
        StrokeKind::Inside,
    );
    rect
}

/// Port of `knob.lua`: `-135°..+135°` rotary arc dial with pointer line, vertical drag & dblclick reset.
pub fn draw_knob(
    ui: &mut egui::Ui,
    component: &Component,
    parameter: &Parameter,
    value: &mut f64,
) -> Rect {
    draw_knob_themed(ui, component, parameter, value, &Theme::default())
}

pub fn draw_knob_themed(
    ui: &mut egui::Ui,
    component: &Component,
    parameter: &Parameter,
    value: &mut f64,
    theme: &Theme,
) -> Rect {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(68.0, 76.0), Sense::click_and_drag());
    if response.dragged() {
        let dy = -response.drag_delta().y as f64;
        let cur_t = value_to_norm(*value, parameter.min, parameter.max, &component.scale);
        let next_t = (cur_t + dy / 150.0).clamp(0.0, 1.0);
        *value = norm_to_value(next_t, parameter.min, parameter.max, &component.scale);
        if parameter.discrete {
            *value = value.round();
        }
    }
    if response.double_clicked() {
        *value = parameter.default.clamp(parameter.min, parameter.max);
    }
    apply_slider_accessibility(ui, &response, component, parameter, value);

    let bg = parse_hex(&component.style.background, theme.control);
    let accent = resolve_palette(component, theme, None).colour;
    let cx = rect.center().x;
    let cy = rect.top() + rect.height() * 0.4;
    let r = (rect.width().min(rect.height()) * 0.32).max(10.0);
    let t = value_to_norm(*value, parameter.min, parameter.max, &component.scale) as f32;

    let start_rad = (-135.0_f32 - 90.0).to_radians();
    let end_rad = (135.0_f32 - 90.0).to_radians();
    let angle = start_rad + t * (end_rad - start_rad);

    let painter = ui.painter();
    painter.circle_filled(
        Pos2::new(cx, cy),
        r - 3.0,
        if response.hovered() {
            theme.control_hover
        } else {
            bg
        },
    );
    painter.circle_stroke(
        Pos2::new(cx, cy),
        r - 3.0,
        Stroke::new(1.0, theme.border_strong),
    );

    let arc_points = |from: f32, to: f32, steps: usize| -> Vec<Pos2> {
        (0..=steps)
            .map(|i| {
                let a = from + (i as f32 / steps as f32) * (to - from);
                Pos2::new(cx + a.cos() * r, cy + a.sin() * r)
            })
            .collect()
    };
    painter.add(Shape::line(
        arc_points(start_rad, end_rad, 36),
        Stroke::new(3.0, theme.border),
    ));
    if t > 0.002 {
        painter.add(Shape::line(
            arc_points(start_rad, angle, 36),
            Stroke::new(
                3.0,
                if response.dragged() {
                    brighten(accent, 18)
                } else {
                    accent
                },
            ),
        ));
    }
    painter.line_segment(
        [
            Pos2::new(cx + angle.cos() * (r * 0.25), cy + angle.sin() * (r * 0.25)),
            Pos2::new(cx + angle.cos() * (r * 0.78), cy + angle.sin() * (r * 0.78)),
        ],
        Stroke::new(2.0, theme.text),
    );
    let formatted = format_value(*value, parameter, &component.unit);
    painter.text(
        Pos2::new(cx, rect.top() + rect.height() * 0.72),
        Align2::CENTER_CENTER,
        formatted,
        FontId::proportional(10.5),
        theme.text,
    );
    if !component.label.is_empty() {
        painter.text(
            Pos2::new(cx, rect.top() + rect.height() * 0.9),
            Align2::CENTER_CENTER,
            &component.label,
            FontId::proportional(9.5),
            theme.text_muted,
        );
    }
    rect
}

/// Port of `xypad.lua`: theme-reactive pad with 4×4 grid, translucent quadrant fill,
/// crosshair, and drag handle.
pub fn draw_xypad(
    ui: &mut egui::Ui,
    component: &Component,
    x_norm: &mut f64,
    y_norm: &mut f64,
) -> (Rect, bool) {
    draw_xypad_themed(ui, component, x_norm, y_norm, &Theme::default())
}

pub fn draw_xypad_themed(
    ui: &mut egui::Ui,
    component: &Component,
    x_norm: &mut f64,
    y_norm: &mut f64,
    theme: &Theme,
) -> (Rect, bool) {
    let height = component.height.unwrap_or(188.0).clamp(96.0, 320.0);
    let (rect, response) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), height),
        Sense::click_and_drag(),
    );
    let mut changed = false;
    if (response.dragged() || response.clicked())
        && let Some(pos) = response.interact_pointer_pos()
    {
        *x_norm = ((pos.x - rect.left()) / rect.width().max(1.0)).clamp(0.0, 1.0) as f64;
        *y_norm = (1.0 - (pos.y - rect.top()) / rect.height().max(1.0)).clamp(0.0, 1.0) as f64;
        changed = true;
    }

    let bg = parse_hex(&component.style.background, theme.well);
    let accent = resolve_palette(component, theme, None).colour;
    let r = theme.control_radius;
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, r, bg);

    for i in 1..4 {
        let gx = rect.left() + rect.width() * i as f32 / 4.0;
        let gy = rect.top() + rect.height() * i as f32 / 4.0;
        painter.line_segment(
            [Pos2::new(gx, rect.top()), Pos2::new(gx, rect.bottom())],
            Stroke::new(1.0, theme.grid),
        );
        painter.line_segment(
            [Pos2::new(rect.left(), gy), Pos2::new(rect.right(), gy)],
            Stroke::new(1.0, theme.grid),
        );
    }

    let px = rect.left() + (*x_norm as f32) * rect.width();
    let py = rect.top() + (1.0 - *y_norm as f32) * rect.height();
    let quad = Rect::from_min_max(Pos2::new(rect.left(), py), Pos2::new(px, rect.bottom()));
    painter.rect_filled(
        quad,
        0.0,
        Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 34),
    );
    let cross = Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 136);
    painter.line_segment(
        [Pos2::new(px, rect.top()), Pos2::new(px, rect.bottom())],
        Stroke::new(1.0, cross),
    );
    painter.line_segment(
        [Pos2::new(rect.left(), py), Pos2::new(rect.right(), py)],
        Stroke::new(1.0, cross),
    );
    if !component.label.is_empty() {
        painter.text(
            rect.left_top() + Vec2::new(6.0, 4.0),
            Align2::LEFT_TOP,
            &component.label,
            FontId::proportional(11.0),
            accent,
        );
    }
    let handle_col = if response.dragged() {
        accent
    } else {
        theme.text
    };
    painter.circle_filled(
        Pos2::new(px, py),
        if response.dragged() { 7.0 } else { 5.5 },
        handle_col,
    );
    painter.rect_stroke(rect, r, Stroke::new(1.0, theme.border), StrokeKind::Inside);
    (rect, changed)
}

/// Port of `meter.lua`: horizontal or vertical theme-reactive meter bar.
pub fn draw_meter(ui: &mut egui::Ui, component: &Component, level: f64) -> Rect {
    draw_meter_themed(ui, component, level, &Theme::default())
}

pub fn draw_meter_themed(
    ui: &mut egui::Ui,
    component: &Component,
    level: f64,
    theme: &Theme,
) -> Rect {
    let vertical = component.orientation == "vertical";
    let size = if vertical {
        Vec2::new(14.0, component.height.unwrap_or(120.0))
    } else {
        Vec2::new(ui.available_width(), component.height.unwrap_or(12.0))
    };
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let bg = parse_hex(&component.style.background, theme.well);
    let fg = if component.style.accent.is_empty() && component.palette.is_empty() {
        theme.live
    } else {
        resolve_palette(component, theme, None).colour
    };
    let t = level.clamp(0.0, 1.0) as f32;
    let r = theme.control_radius;
    let painter = ui.painter();
    painter.rect_filled(rect, r, bg);
    if vertical {
        let fill_h = rect.height() * t;
        if fill_h > 0.5 {
            painter.rect_filled(
                Rect::from_min_size(
                    Pos2::new(rect.left(), rect.bottom() - fill_h),
                    Vec2::new(rect.width(), fill_h),
                ),
                r,
                fg,
            );
        }
    } else {
        let fill_w = rect.width() * t;
        if fill_w > 0.5 {
            painter.rect_filled(
                Rect::from_min_size(rect.min, Vec2::new(fill_w, rect.height())),
                r,
                fg,
            );
        }
    }
    painter.rect_stroke(rect, r, Stroke::new(1.0, theme.border), StrokeKind::Inside);
    rect
}

/// Port of `button.lua`: theme-reactive studio action button.
pub fn draw_button(ui: &mut egui::Ui, component: &Component) -> (Rect, bool) {
    draw_button_themed(ui, component, &Theme::default())
}

pub fn draw_button_themed(ui: &mut egui::Ui, component: &Component, theme: &Theme) -> (Rect, bool) {
    let (rect, response) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), theme.control_height),
        Sense::click(),
    );
    let base = parse_hex(&component.style.background, theme.control);
    let bg = if response.is_pointer_button_down_on() {
        theme.control_active
    } else if response.hovered() {
        theme.control_hover
    } else {
        base
    };
    let r = theme.control_radius;
    let painter = ui.painter();
    painter.rect_filled(rect, r, bg);
    painter.rect_stroke(
        rect,
        r,
        Stroke::new(
            1.0,
            if response.hovered() {
                theme.border_strong
            } else {
                theme.border
            },
        ),
        StrokeKind::Inside,
    );
    let label = if component.label.is_empty() {
        "Action"
    } else {
        &component.label
    };
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
    let font = FontId::proportional(11.5);
    let fg = parse_hex(&component.style.text, theme.text);
    painter.text(rect.center(), Align2::CENTER_CENTER, label, font, fg);
    (rect, response.clicked())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ProjectView;

    fn run_frame(ctx: &egui::Context, view: &mut ProjectView, events: Vec<egui::Event>) {
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(640.0, 480.0))),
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
    fn draws_and_interacts_with_ported_primitives() {
        let ctx = egui::Context::default();
        let mut view = ProjectView::default();
        let snapshot = serde_json::json!({
            "revision": 1,
            "parameters": [
                { "path": "/hold", "min": 0.0, "max": 1.0, "value": 0.0, "default": 0.0, "discrete": true },
                { "path": "/sync", "min": 0.0, "max": 2.0, "value": 0.0, "default": 0.0, "discrete": true },
                { "path": "/bpm", "min": 40.0, "max": 240.0, "value": 120.0, "default": 120.0, "discrete": true },
                { "path": "/drive", "min": 0.0, "max": 1.0, "value": 0.5, "default": 0.5 },
                { "path": "/x", "min": 0.0, "max": 1.0, "value": 0.25, "default": 0.5 },
                { "path": "/y", "min": 0.0, "max": 1.0, "value": 0.75, "default": 0.5 }
            ],
            "components": [
                { "id": "hold", "type": "parameter", "path": "/hold", "label": "Hold", "widget": "toggle" },
                { "id": "sync", "type": "parameter", "path": "/sync", "label": "Sync", "widget": "segmented", "choices": ["Int", "MIDI", "Link"] },
                { "id": "bpm", "type": "parameter", "path": "/bpm", "label": "Tempo", "widget": "numberbox", "unit": "BPM" },
                { "id": "drive", "type": "parameter", "path": "/drive", "label": "Drive", "widget": "knob" },
                { "id": "xy", "type": "xypad", "xPath": "/x", "yPath": "/y", "label": "Morph" },
                { "id": "lvl", "type": "meter", "value": 0.6 },
                { "id": "act", "type": "button", "path": "/hold", "label": "Reset", "value": 0.0 }
            ]
        });
        view.receive(&snapshot.to_string()).unwrap();
        run_frame(&ctx, &mut view, vec![]);

        let kinds: Vec<&str> = view
            .control_geometry
            .iter()
            .filter_map(|entry| entry.get("kind").and_then(|v| v.as_str()))
            .collect();
        assert!(kinds.contains(&"toggle"));
        assert!(kinds.contains(&"segmented"));
        assert!(kinds.contains(&"numberbox"));
        assert!(kinds.contains(&"knob"));
        assert!(kinds.contains(&"xypad"));
        assert!(kinds.contains(&"button"));

        // Click the toggle center and verify it flips /hold to 1.0
        let toggle_rect = view
            .control_geometry
            .iter()
            .find(|e| e.get("kind").and_then(|v| v.as_str()) == Some("toggle"))
            .unwrap()["rect"]
            .as_array()
            .unwrap();
        let center = Pos2::new(
            toggle_rect[0].as_f64().unwrap() as f32 + toggle_rect[2].as_f64().unwrap() as f32 * 0.5,
            toggle_rect[1].as_f64().unwrap() as f32 + toggle_rect[3].as_f64().unwrap() as f32 * 0.5,
        );
        run_frame(
            &ctx,
            &mut view,
            vec![
                egui::Event::PointerMoved(center),
                egui::Event::PointerButton {
                    pos: center,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
        run_frame(
            &ctx,
            &mut view,
            vec![egui::Event::PointerButton {
                pos: center,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        assert!(
            view.commands
                .iter()
                .any(|c| c["path"] == "/hold" && c["value"] == 1.0),
            "expected toggle click to emit /hold = 1.0, got {:?}",
            view.commands
        );
    }
}
