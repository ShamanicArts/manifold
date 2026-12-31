//! Native egui ports of Manifold's original widget primitives
//! (`my-plugin-experiment/manifold/ui/widgets/*.lua`), matching
//! `@shamanicarts/manifold-ui-web/widgets.js` 1:1.

use crate::theme::{PalettePair, Theme, ToggleStyle};
use crate::{Component, Parameter};
use egui::{Align2, Color32, FontId, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Vec2};

fn focus_modality_id() -> egui::Id {
    egui::Id::new("manifold_ui_keyboard_focus_visible")
}

/// Update whether focus rings should be visible for this `egui::Context`.
///
/// Focus rings are strictly keyboard/screen-reader-only — never shown on mouse
/// clicks, mouse drags, or touch input.
pub fn update_focus_modality(ctx: &egui::Context) {
    let (saw_pointer, saw_keyboard) = ctx.input(|input| {
        let mut pointer = false;
        let mut keyboard = false;
        for event in &input.events {
            match event {
                egui::Event::PointerButton { pressed: true, .. } | egui::Event::Touch { .. } => {
                    pointer = true;
                }
                egui::Event::Key {
                    pressed: true,
                    key,
                    modifiers,
                    ..
                } if !modifiers.ctrl && !modifiers.command && !modifiers.alt => {
                    if matches!(
                        key,
                        egui::Key::Tab
                            | egui::Key::ArrowUp
                            | egui::Key::ArrowDown
                            | egui::Key::ArrowLeft
                            | egui::Key::ArrowRight
                            | egui::Key::Home
                            | egui::Key::End
                            | egui::Key::PageUp
                            | egui::Key::PageDown
                            | egui::Key::Enter
                            | egui::Key::Space
                            | egui::Key::Escape
                    ) {
                        keyboard = true;
                    }
                }
                egui::Event::AccessKitActionRequest(req)
                    if req.action == egui::accesskit::Action::Focus =>
                {
                    keyboard = true;
                }
                _ => {}
            }
        }
        (pointer, keyboard)
    });
    if saw_pointer {
        ctx.data_mut(|d| d.insert_temp(focus_modality_id(), false));
    } else if saw_keyboard {
        ctx.data_mut(|d| d.insert_temp(focus_modality_id(), true));
    }
}

/// Returns `true` only when the most recent navigation modality was keyboard / AccessKit.
pub fn is_keyboard_focus_visible(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<bool>(focus_modality_id()).unwrap_or(false))
}

/// Draw a crisp keyboard focus ring around any focused custom Manifold widget.
/// No-op when the user is interacting via mouse or touch.
pub fn draw_focus_ring(painter: &egui::Painter, rect: Rect, radius: f32, theme: &Theme) {
    if !is_keyboard_focus_visible(painter.ctx()) {
        return;
    }
    painter.rect_stroke(
        rect.expand(1.5),
        (radius + 1.5).max(2.0),
        Stroke::new(2.0, theme.accent),
        StrokeKind::Outside,
    );
}

/// Upgrade the current scoped `Ui`'s AccessKit container node (`ui.unique_id()`)
/// into a semantic landmark (`Role::Group`, `Role::TabList`, `Role::RadioGroup`,
/// `Role::Toolbar`) so every widget drawn inside `ui` becomes a real child of
/// that container in AT-SPI2 / NSAccessibility / Windows UIA.
pub fn begin_container_accessibility(
    ui: &egui::Ui,
    role: egui::accesskit::Role,
    label: &str,
) -> egui::Id {
    let id = ui.unique_id();
    ui.ctx().accesskit_node_builder(id, |builder| {
        builder.set_role(role);
        if !label.is_empty() {
            builder.set_label(label.to_owned());
        }
    });
    id
}

/// Update a previously registered AccessKit container node's bounds once its
/// children have been laid out.
pub fn finish_container_accessibility(ui: &egui::Ui, id: egui::Id, rect: Rect) {
    ui.ctx().accesskit_node_builder(id, |builder| {
        builder.set_bounds(egui::accesskit::Rect {
            x0: f64::from(rect.min.x),
            y0: f64::from(rect.min.y),
            x1: f64::from(rect.max.x),
            y1: f64::from(rect.max.y),
        });
    });
}

/// Register a read-only meter or status monitor (`meter`, `scope`, `spectrum`,
/// `loudness`, `vectorscope`) in AccessKit so screen readers can inspect live
/// readouts.
pub fn apply_monitor_accessibility(
    ui: &egui::Ui,
    response: &egui::Response,
    role: egui::accesskit::Role,
    label: &str,
    value_text: String,
    numeric: Option<(f64, f64, f64)>,
) {
    ui.ctx().accesskit_node_builder(response.id, |builder| {
        builder.set_role(role);
        builder.set_label(label.to_owned());
        builder.set_value(value_text);
        builder.set_bounds(egui::accesskit::Rect {
            x0: f64::from(response.rect.min.x),
            y0: f64::from(response.rect.min.y),
            x1: f64::from(response.rect.max.x),
            y1: f64::from(response.rect.max.y),
        });
        if let Some((val, min, max)) = numeric {
            builder.set_numeric_value(val);
            builder.set_min_numeric_value(min);
            builder.set_max_numeric_value(max);
        }
    });
}

/// Quantize a slider's AccessKit numeric value to match its displayed
/// precision so DAW host `f32` quantization round-trips (e.g. `7.48` vs
/// `7.480000019073486`) do not trigger phantom screen-reader change events.
pub fn quantize_a11y_value(value: f64, parameter: &Parameter) -> f64 {
    if !value.is_finite() {
        return value;
    }
    if parameter.discrete {
        return value.round();
    }
    let span = (parameter.max - parameter.min).abs();
    let scale = if span < 1.0 {
        10_000.0
    } else if span < 20.0 {
        1_000.0
    } else {
        100.0
    };
    (value * scale).round() / scale
}

/// Apply keyboard navigation, AccessKit action handling (`Focus`, `Increment`, `Decrement`,
/// `SetValue`), and semantic screen-reader metadata (`Role::Slider`, label, formatted value,
/// description, numeric bounds) to any custom Manifold numeric parameter widget
/// (`knob`, `slider`, `numberbox`, `fader`).
pub fn apply_slider_accessibility(
    ui: &egui::Ui,
    response: &egui::Response,
    component: &Component,
    parameter: &Parameter,
    value: &mut f64,
    orientation: egui::accesskit::Orientation,
) {
    let is_log =
        component.scale.eq_ignore_ascii_case("log") && !parameter.discrete && parameter.min > 0.0;
    let linear_step = if parameter.discrete {
        1.0
    } else {
        ((parameter.max - parameter.min).abs() / 50.0).max(1e-4)
    };
    let advertised_step = if is_log {
        let cur_t = value_to_norm(*value, parameter.min, parameter.max, &component.scale);
        let next_t = (cur_t + 0.02).min(1.0);
        let prev_t = (cur_t - 0.02).max(0.0);
        let next_v = norm_to_value(next_t, parameter.min, parameter.max, &component.scale);
        let prev_v = norm_to_value(prev_t, parameter.min, parameter.max, &component.scale);
        (next_v - *value)
            .abs()
            .max((*value - prev_v).abs())
            .max(1e-4)
    } else {
        linear_step
    };
    if response.hovered() {
        if parameter.discrete {
            let steps = read_wheel_discrete_detent(ui, response.id);
            if steps != 0 {
                *value = (*value + f64::from(steps))
                    .round()
                    .clamp(parameter.min, parameter.max);
            }
        } else {
            let (raw_px, precision) = read_raw_wheel(ui);
            if raw_px.abs() > 0.01 {
                let ticks = (f64::from(raw_px) / 40.0).clamp(-2.0, 2.0);
                if is_log {
                    let t = value_to_norm(*value, parameter.min, parameter.max, &component.scale);
                    *value = norm_to_value(
                        t + ticks * 0.01 * precision,
                        parameter.min,
                        parameter.max,
                        &component.scale,
                    );
                } else {
                    *value += ticks * linear_step * precision;
                }
                *value = value.clamp(parameter.min, parameter.max);
            }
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
            if is_log {
                let t = value_to_norm(*value, parameter.min, parameter.max, &component.scale);
                *value = norm_to_value(
                    t + delta * 0.02 * fine,
                    parameter.min,
                    parameter.max,
                    &component.scale,
                );
            } else {
                *value += delta * linear_step * fine;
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
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            ui.memory_mut(|m| m.surrender_focus(response.id));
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
            egui::accesskit::Action::Focus => {
                response.request_focus();
            }
            egui::accesskit::Action::Increment => {
                if is_log {
                    let t = value_to_norm(*value, parameter.min, parameter.max, &component.scale);
                    *value =
                        norm_to_value(t + 0.02, parameter.min, parameter.max, &component.scale);
                } else {
                    *value += linear_step;
                }
            }
            egui::accesskit::Action::Decrement => {
                if is_log {
                    let t = value_to_norm(*value, parameter.min, parameter.max, &component.scale);
                    *value =
                        norm_to_value(t - 0.02, parameter.min, parameter.max, &component.scale);
                } else {
                    *value -= linear_step;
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

    let ak_numeric = quantize_a11y_value(*value, parameter);
    let formatted = format_value(ak_numeric, parameter, &component.unit);
    let label = if component.label.is_empty() {
        component.path.trim_start_matches('/')
    } else {
        component.label.as_str()
    };
    let description = if !component.hint.is_empty() {
        component.hint.clone()
    } else {
        format!(
            "Range {} to {}, default {}",
            format_value(parameter.min, parameter, &component.unit),
            format_value(parameter.max, parameter, &component.unit),
            format_value(parameter.default, parameter, &component.unit),
        )
    };
    response.widget_info(|| {
        egui::WidgetInfo::slider(true, ak_numeric, format!("{label}: {formatted}"))
    });
    ui.ctx().accesskit_node_builder(response.id, |builder| {
        builder.set_role(egui::accesskit::Role::Slider);
        builder.set_orientation(orientation);
        builder.set_label(label.to_owned());
        // Always expose formatted display text (`4.58`, `1.20 kHz`, `-6.0 dB`)
        // alongside quantized `numeric_value` so VoiceOver, Orca, NVDA, and
        // Narrator announce real physical units instead of generic `%` ratios.
        builder.set_value(formatted);
        builder.set_description(description);
        builder.set_min_numeric_value(quantize_a11y_value(parameter.min, parameter));
        builder.set_max_numeric_value(quantize_a11y_value(parameter.max, parameter));
        builder.set_numeric_value(ak_numeric);
        builder.set_numeric_value_step(quantize_a11y_value(advertised_step, parameter));
        builder.add_action(egui::accesskit::Action::Focus);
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

/// Choose logarithmic scaling for wide positive ranges (`min > 0` and `max / min >= 25`)
/// unless an explicit scale string overrides it.
pub fn effective_scale(min: f64, max: f64, explicit_scale: &str) -> &str {
    if !explicit_scale.is_empty() {
        explicit_scale
    } else if min > 0.0 && max / min >= 25.0 {
        "log"
    } else {
        "linear"
    }
}

/// Extract raw vertical wheel delta (in logical pixels, positive = wheel up)
/// and precision multiplier directly from `Event::MouseWheel` so Ctrl/Cmd+wheel
/// is never lost to egui's zoom handling and discrete steps never multiply per repaint.
pub(crate) fn read_raw_wheel(ui: &egui::Ui) -> (f32, f64) {
    ui.input(|i| {
        let mut raw_px = 0.0_f32;
        let mut mods = i.modifiers;
        for ev in &i.events {
            if let egui::Event::MouseWheel {
                unit,
                delta,
                modifiers,
                ..
            } = ev
            {
                let px = match unit {
                    egui::MouseWheelUnit::Point => delta.y,
                    egui::MouseWheelUnit::Line => delta.y * 40.0,
                    egui::MouseWheelUnit::Page => delta.y * 120.0,
                };
                raw_px += px;
                mods = *modifiers;
            }
        }
        let precision = if mods.alt {
            0.02
        } else if mods.ctrl || mods.command || mods.shift {
            0.1
        } else {
            1.0
        };
        (raw_px, precision)
    })
}

/// Accumulate raw wheel pixels per control ID and emit whole detent steps
/// (+1 for wheel up, -1 for wheel down), immune to repaint-rate multiplication.
pub(crate) fn read_wheel_discrete_detent(ui: &egui::Ui, id: egui::Id) -> i32 {
    let (raw_px, _) = read_raw_wheel(ui);
    if raw_px.abs() < 1e-4 {
        return 0;
    }
    const DETENT_PX: f32 = 40.0;
    let key = id.with("mf_wheel_accum");
    let mut acc = ui.data(|d| d.get_temp::<f32>(key).unwrap_or(0.0));
    if acc != 0.0 && acc.signum() != raw_px.signum() {
        acc = 0.0;
    }
    acc += raw_px;
    let mut steps = 0_i32;
    while acc >= DETENT_PX {
        acc -= DETENT_PX;
        steps += 1;
    }
    while acc <= -DETENT_PX {
        acc += DETENT_PX;
        steps -= 1;
    }
    ui.data_mut(|d| d.insert_temp(key, acc));
    steps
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
    if u == "m" {
        return if value.abs() >= 100.0 {
            format!("{:.0} m", value)
        } else {
            format!("{:.1} m", value)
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
    let mut toggled_now = response.clicked();
    if response.clicked() {
        response.request_focus();
    }
    if response.has_focus()
        && ui.input(|i| i.key_pressed(egui::Key::Space) || i.key_pressed(egui::Key::Enter))
    {
        toggled_now = true;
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
            egui::accesskit::Action::Focus => response.request_focus(),
            egui::accesskit::Action::Click => toggled_now = true,
            _ => {}
        }
    }
    if toggled_now {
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
        if !component.hint.is_empty() {
            builder.set_description(component.hint.clone());
        }
        builder.set_toggled(if on {
            egui::accesskit::Toggled::True
        } else {
            egui::accesskit::Toggled::False
        });
        builder.add_action(egui::accesskit::Action::Focus);
        builder.add_action(egui::accesskit::Action::Click);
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
        if response.has_focus() {
            draw_focus_ring(painter, rect, r, theme);
        }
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
    if response.has_focus() {
        draw_focus_ring(painter, rect, r, theme);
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
    let choice_value = |index: usize| {
        component
            .choice_values
            .get(index)
            .copied()
            .unwrap_or(index as f64)
    };
    let group_label = if component.label.is_empty() {
        component.path.trim_start_matches('/')
    } else {
        component.label.as_str()
    };
    let bg = parse_hex(&component.style.background, theme.well);
    let selected_bg = resolve_palette(component, theme, None).colour;
    let text_col = parse_hex(&component.style.text, theme.well_text_muted);
    let r = theme.control_radius;

    let total_w = ui.available_width();
    let h = theme.control_height;
    let cell_w = total_w / count as f32;

    let scope = ui.scope(|ui| {
        let group_id =
            begin_container_accessibility(ui, egui::accesskit::Role::RadioGroup, group_label);
        let (rect, _) = ui.allocate_exact_size(Vec2::new(total_w, h), Sense::hover());
        ui.painter().rect_filled(rect, r, bg);

        let mut focused_index: Option<usize> = None;
        for (index, label) in component.choices.iter().enumerate() {
            let cell = Rect::from_min_size(
                Pos2::new(rect.left() + cell_w * index as f32, rect.top()),
                Vec2::new(cell_w, rect.height()),
            );
            let disabled = component.disabled_choices.contains(&index);
            let cell_id = ui.id().with(("seg", index));
            let cell_resp = ui.interact(
                cell,
                cell_id,
                if disabled {
                    Sense::hover()
                } else {
                    Sense::click()
                },
            );
            let mut activate = !disabled && cell_resp.clicked();
            if activate {
                cell_resp.request_focus();
            }
            if !disabled
                && cell_resp.has_focus()
                && ui.input(|i| i.key_pressed(egui::Key::Space) || i.key_pressed(egui::Key::Enter))
            {
                activate = true;
            }
            let ak_id = cell_resp.id.accesskit_id();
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
                    egui::accesskit::Action::Focus if !disabled => cell_resp.request_focus(),
                    egui::accesskit::Action::Click if !disabled => activate = true,
                    _ => {}
                }
            }
            if activate {
                *value = choice_value(index);
            }
            if cell_resp.has_focus() {
                focused_index = Some(index);
            }
            let active = (*value - choice_value(index)).abs() < 1e-6;
            cell_resp.widget_info(|| {
                egui::WidgetInfo::selected(egui::WidgetType::RadioButton, !disabled, active, label)
            });
            ui.ctx().accesskit_node_builder(cell_resp.id, |builder| {
                builder.set_role(egui::accesskit::Role::RadioButton);
                builder.set_label(if group_label.is_empty() {
                    label.clone()
                } else {
                    format!("{group_label}: {label}")
                });
                builder.set_toggled(if active {
                    egui::accesskit::Toggled::True
                } else {
                    egui::accesskit::Toggled::False
                });
                if disabled {
                    builder.set_disabled();
                } else {
                    builder.add_action(egui::accesskit::Action::Focus);
                    builder.add_action(egui::accesskit::Action::Click);
                }
            });

            let painter = ui.painter();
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
            if cell_resp.has_focus() {
                draw_focus_ring(painter, cell.shrink(1.0), (r - 0.5).max(0.0), theme);
            }
        }

        if let Some(cur_idx) = focused_index {
            ui.memory_mut(|m| {
                m.set_focus_lock_filter(
                    ui.id().with(("seg", cur_idx)),
                    egui::EventFilter {
                        horizontal_arrows: true,
                        vertical_arrows: true,
                        ..Default::default()
                    },
                );
            });
            let dir = ui.input(|i| {
                i32::from(
                    i.key_pressed(egui::Key::ArrowRight) || i.key_pressed(egui::Key::ArrowDown),
                ) - i32::from(
                    i.key_pressed(egui::Key::ArrowLeft) || i.key_pressed(egui::Key::ArrowUp),
                )
            });
            if dir != 0 && count > 1 {
                let mut next = cur_idx as i32;
                for _ in 0..count {
                    next = (next + dir).rem_euclid(count as i32);
                    if !component.disabled_choices.contains(&(next as usize)) {
                        let next_u = next as usize;
                        *value = choice_value(next_u);
                        ui.memory_mut(|m| m.request_focus(ui.id().with(("seg", next_u))));
                        break;
                    }
                }
            }
        }

        ui.painter()
            .rect_stroke(rect, r, Stroke::new(1.0, theme.border), StrokeKind::Inside);
        finish_container_accessibility(ui, group_id, rect);
        rect
    });
    scope.inner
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
        response.request_focus();
        if pos.x < rect.left() + btn_w {
            *value = (*value - step).clamp(parameter.min, parameter.max);
        } else if pos.x > rect.right() - btn_w {
            *value = (*value + step).clamp(parameter.min, parameter.max);
        }
    }
    if response.dragged() {
        response.request_focus();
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
    // Support direct keyboard numeric entry when focused (`0-9`, `.`, `-`, Enter commits, Escape cancels).
    let buf_id = response.id.with("numberbox_edit_buf");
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
    apply_slider_accessibility(
        ui,
        &response,
        component,
        parameter,
        value,
        egui::accesskit::Orientation::Horizontal,
    );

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
    let text = if let Some(ref buf) = edit_buf {
        format!("{buf}_")
    } else {
        format_value(*value, parameter, &component.unit)
    };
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
    if response.has_focus() {
        draw_focus_ring(painter, rect, r, theme);
    }
    rect
}

/// Port of `knob.lua`: `-135°..+135°` rotary pot OR 360° continuous rotary encoder
/// (`component.mode == "encoder"` or `component.widget == "encoder"`), with detent ticks,
/// cap dimple, surface-aware ink, vertical drag & dblclick reset.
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
    let is_encoder = component.mode.eq_ignore_ascii_case("encoder")
        || component.widget.eq_ignore_ascii_case("encoder");
    let wrap = is_encoder && component.wrap.unwrap_or(false);
    let turns = component.turns.unwrap_or(1.0).max(0.25);
    let disabled = component.disabled;
    let sense = if disabled {
        Sense::hover()
    } else {
        Sense::click_and_drag()
    };
    let (rect, response) = ui.allocate_exact_size(Vec2::new(68.0, 76.0), sense);
    let mut edit_buf: Option<String> = None;

    if !disabled {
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
            let sens = if is_encoder {
                140.0 * f64::from(turns.max(1.0))
            } else {
                150.0
            };
            let raw_t = cur_t + dy / sens;
            let next_t = if wrap {
                raw_t.rem_euclid(1.0)
            } else {
                raw_t.clamp(0.0, 1.0)
            };
            *value = norm_to_value(next_t, parameter.min, parameter.max, &component.scale);
            if parameter.discrete {
                *value = value.round();
            }
        }
        if response.double_clicked() {
            *value = parameter.default.clamp(parameter.min, parameter.max);
        }
        // Support direct keyboard numeric entry when focused (`0-9`, `.`, `-`, Enter commits, Escape cancels).
        let buf_id = response.id.with("numberbox_edit_buf");
        edit_buf = ui.data(|d| d.get_temp(buf_id));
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
        apply_slider_accessibility(
            ui,
            &response,
            component,
            parameter,
            value,
            egui::accesskit::Orientation::Horizontal,
        );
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
    }

    let surface = crate::theme::SurfaceContext::from_name(&component.surface);
    let surf = surface.resolve(theme);
    let bg = parse_hex(&component.style.background, surf.control);
    let raw_accent = resolve_palette(component, theme, None).colour;
    let accent = if disabled { surf.disabled } else { raw_accent };
    let cx = rect.center().x;
    let cy = rect.top() + rect.height() * 0.4;
    let r = (rect.width().min(rect.height()) * 0.30).max(10.0);
    let t = value_to_norm(*value, parameter.min, parameter.max, &component.scale) as f32;

    let painter = ui.painter();
    let arc_points = |from: f32, to: f32, steps: usize| -> Vec<Pos2> {
        (0..=steps)
            .map(|i| {
                let a = from + (i as f32 / steps as f32) * (to - from);
                Pos2::new(cx + a.cos() * r, cy + a.sin() * r)
            })
            .collect()
    };

    if is_encoder {
        // 360° continuous rotary encoder: top start (-90°), full circle collar, outer detent ticks, cap dimple
        let start_rad = -std::f32::consts::FRAC_PI_2;
        let sweep_rad = std::f32::consts::TAU;
        let pointer_angle = start_rad + t * turns * sweep_rad;

        // Outer detent ticks matching JS drawEncoderDetents
        let detent_count = component.detents.unwrap_or(12).clamp(6, 48);
        let tick_inner = r + 2.6;
        let major_step = (detent_count / 4).max(1);
        for i in 0..detent_count {
            let a = start_rad + (i as f32 / detent_count as f32) * sweep_rad;
            let is_top = i == 0;
            let is_major = i % major_step == 0;
            let tick_len = if is_top {
                4.0
            } else if is_major {
                2.8
            } else {
                1.9
            };
            let tick_col = if is_top && !disabled {
                accent
            } else if is_major {
                surf.muted
            } else {
                surf.border
            };
            let tick_w = if is_top {
                1.5
            } else if is_major {
                1.1
            } else {
                0.85
            };
            painter.line_segment(
                [
                    Pos2::new(cx + a.cos() * tick_inner, cy + a.sin() * tick_inner),
                    Pos2::new(
                        cx + a.cos() * (tick_inner + tick_len),
                        cy + a.sin() * (tick_inner + tick_len),
                    ),
                ],
                Stroke::new(tick_w, tick_col),
            );
        }

        // Full 360° background collar
        painter.add(Shape::line(
            arc_points(start_rad, start_rad + sweep_rad, 48),
            Stroke::new(3.0, surf.track),
        ));

        // Active sweep ring (or rotating comet arc when wrap=true)
        let active_col = if !disabled && response.dragged() {
            brighten(accent, 18)
        } else {
            accent
        };
        if wrap {
            painter.add(Shape::line(
                arc_points(pointer_angle - 0.30, pointer_angle + 0.30, 16),
                Stroke::new(3.0, active_col),
            ));
        } else if t > 0.002 {
            painter.add(Shape::line(
                arc_points(start_rad, start_rad + t * sweep_rad, 48),
                Stroke::new(3.0, active_col),
            ));
        }

        // Center machined cap
        let cap_r = (r - 3.2).max(5.0);
        painter.circle_filled(
            Pos2::new(cx, cy),
            cap_r,
            if disabled {
                theme.surface_disabled()
            } else if response.hovered() {
                surf.control_hover
            } else {
                bg
            },
        );
        painter.circle_stroke(
            Pos2::new(cx, cy),
            cap_r,
            Stroke::new(
                1.0,
                if !disabled && response.dragged() {
                    accent
                } else {
                    surf.border
                },
            ),
        );

        // Cap dimple indicator matching JS drawEncoderCapDimple
        let dot_r = (cap_r * 0.17).clamp(1.8, 3.2);
        let dist = (cap_r - dot_r - 2.2).max(2.0);
        let dimple = Pos2::new(
            cx + pointer_angle.cos() * dist,
            cy + pointer_angle.sin() * dist,
        );
        painter.circle_filled(dimple, dot_r, if disabled { surf.dim } else { active_col });
        painter.circle_stroke(
            dimple,
            dot_r,
            Stroke::new(0.7, crate::theme::with_alpha(surf.text, 0.4)),
        );
    } else {
        // Standard 270° rotary potentiometer
        let start_rad = (-135.0_f32 - 90.0).to_radians();
        let end_rad = (135.0_f32 - 90.0).to_radians();
        let angle = start_rad + t * (end_rad - start_rad);

        painter.circle_filled(
            Pos2::new(cx, cy),
            r - 3.0,
            if disabled {
                theme.surface_disabled()
            } else if response.hovered() {
                surf.control_hover
            } else {
                bg
            },
        );
        painter.circle_stroke(
            Pos2::new(cx, cy),
            r - 3.0,
            Stroke::new(1.0, theme.border_strong),
        );
        painter.add(Shape::line(
            arc_points(start_rad, end_rad, 36),
            Stroke::new(3.0, surf.border),
        ));
        if t > 0.002 {
            painter.add(Shape::line(
                arc_points(start_rad, angle, 36),
                Stroke::new(
                    3.0,
                    if !disabled && response.dragged() {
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
            Stroke::new(2.0, if disabled { surf.disabled } else { surf.text }),
        );
    }

    let formatted = if let Some(ref buf) = edit_buf {
        format!("{buf}_")
    } else {
        format_value(*value, parameter, &component.unit)
    };
    painter.text(
        Pos2::new(cx, rect.top() + rect.height() * 0.74),
        Align2::CENTER_CENTER,
        formatted,
        FontId::proportional(10.5),
        if disabled { surf.disabled } else { surf.text },
    );
    if !component.label.is_empty() {
        painter.text(
            Pos2::new(cx, rect.top() + rect.height() * 0.91),
            Align2::CENTER_CENTER,
            &component.label,
            FontId::proportional(9.5),
            if disabled { surf.disabled } else { surf.muted },
        );
    }
    if !disabled && response.has_focus() {
        draw_focus_ring(painter, rect, theme.control_radius, theme);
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
        response.request_focus();
        *x_norm = ((pos.x - rect.left()) / rect.width().max(1.0)).clamp(0.0, 1.0) as f64;
        *y_norm = (1.0 - (pos.y - rect.top()) / rect.height().max(1.0)).clamp(0.0, 1.0) as f64;
        changed = true;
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
        let step = if ui.input(|i| i.modifiers.shift) {
            0.01
        } else {
            0.05
        };
        let dx = ui.input(|i| {
            f64::from(i.key_pressed(egui::Key::ArrowRight) as u8)
                - f64::from(i.key_pressed(egui::Key::ArrowLeft) as u8)
        });
        let dy = ui.input(|i| {
            f64::from(i.key_pressed(egui::Key::ArrowUp) as u8)
                - f64::from(i.key_pressed(egui::Key::ArrowDown) as u8)
        });
        if dx != 0.0 || dy != 0.0 {
            *x_norm = (*x_norm + dx * step).clamp(0.0, 1.0);
            *y_norm = (*y_norm + dy * step).clamp(0.0, 1.0);
            changed = true;
        }
        if ui.input(|i| i.key_pressed(egui::Key::Backspace) || i.key_pressed(egui::Key::Delete)) {
            *x_norm = 0.5;
            *y_norm = 0.5;
            changed = true;
        }
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            ui.memory_mut(|m| m.surrender_focus(response.id));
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
            egui::accesskit::Action::Focus => response.request_focus(),
            egui::accesskit::Action::Increment => {
                *x_norm = (*x_norm + 0.05).clamp(0.0, 1.0);
                changed = true;
            }
            egui::accesskit::Action::Decrement => {
                *x_norm = (*x_norm - 0.05).clamp(0.0, 1.0);
                changed = true;
            }
            _ => {}
        }
    }
    let xy_label = if component.label.is_empty() {
        "XY Pad"
    } else {
        component.label.as_str()
    };
    let xy_val = format!(
        "{} {:.0}%, {} {:.0}%",
        if component.x_label.is_empty() {
            "X"
        } else {
            component.x_label.as_str()
        },
        *x_norm * 100.0,
        if component.y_label.is_empty() {
            "Y"
        } else {
            component.y_label.as_str()
        },
        *y_norm * 100.0,
    );
    response.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::WidgetType::Other,
            true,
            format!("{xy_label}: {xy_val}"),
        )
    });
    ui.ctx().accesskit_node_builder(response.id, |builder| {
        builder.set_role(egui::accesskit::Role::Slider);
        builder.set_orientation(egui::accesskit::Orientation::Horizontal);
        builder.set_label(xy_label.to_owned());
        builder.set_value(xy_val);
        builder.set_description(
            "Arrow keys adjust X and Y, Shift for fine control, Delete to center, Escape to exit"
                .to_owned(),
        );
        #[cfg(not(target_os = "windows"))]
        {
            builder.set_min_numeric_value(0.0);
            builder.set_max_numeric_value(100.0);
            builder.set_numeric_value((*x_norm * 100.0).round());
        }
        builder.add_action(egui::accesskit::Action::Focus);
        builder.add_action(egui::accesskit::Action::Increment);
        builder.add_action(egui::accesskit::Action::Decrement);
    });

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
    if response.has_focus() {
        draw_focus_ring(ui.painter(), rect, r, theme);
    }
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
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    let meter_label = if component.label.is_empty() {
        if component.path.is_empty() {
            "Level Meter"
        } else {
            component.path.trim_start_matches('/')
        }
    } else {
        component.label.as_str()
    };
    apply_monitor_accessibility(
        ui,
        &response,
        egui::accesskit::Role::Meter,
        meter_label,
        format!("{:.0}%", level.clamp(0.0, 1.0) * 100.0),
        Some((level.clamp(0.0, 1.0), 0.0, 1.0)),
    );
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
    let mut activated = response.clicked();
    if response.clicked() {
        response.request_focus();
    }
    if response.has_focus()
        && ui.input(|i| i.key_pressed(egui::Key::Space) || i.key_pressed(egui::Key::Enter))
    {
        activated = true;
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
            egui::accesskit::Action::Focus => response.request_focus(),
            egui::accesskit::Action::Click => activated = true,
            _ => {}
        }
    }
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
    ui.ctx().accesskit_node_builder(response.id, |builder| {
        builder.set_role(egui::accesskit::Role::Button);
        builder.set_label(label.to_owned());
        if !component.hint.is_empty() {
            builder.set_description(component.hint.clone());
        }
        builder.add_action(egui::accesskit::Action::Focus);
        builder.add_action(egui::accesskit::Action::Click);
    });
    let font = FontId::proportional(11.5);
    let fg = parse_hex(&component.style.text, theme.text);
    painter.text(rect.center(), Align2::CENTER_CENTER, label, font, fg);
    if response.has_focus() {
        draw_focus_ring(painter, rect, r, theme);
    }
    (rect, activated)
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
