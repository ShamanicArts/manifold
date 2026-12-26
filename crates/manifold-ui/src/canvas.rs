//! Portable imperative 2D draw-command renderer (`manifold-canvas-v1`) lowering
//! JSON-serializable draw lists directly onto `egui::Painter` with zero WebView
//! overhead, sharing exact semantics and theme tokens with
//! `packages/manifold/ui/manifold-canvas.js`.

use egui::{Align2, Color32, FontId, Mesh, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Vec2};
use serde::{Deserialize, Serialize};

use crate::Component;
use crate::theme::{PalettePair, SurfaceContext, Theme, with_alpha};
use crate::widgets::{apply_monitor_accessibility, resolve_palette};

/// One segment inside a `{ op: "path", cmds: [...] }` draw command.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(tag = "t")]
pub enum PathCmd {
    #[serde(rename = "M")]
    MoveTo { x: f32, y: f32 },
    #[serde(rename = "L")]
    LineTo { x: f32, y: f32 },
    #[serde(rename = "Q")]
    QuadTo {
        #[serde(alias = "cx")]
        cpx: f32,
        #[serde(alias = "cy")]
        cpy: f32,
        x: f32,
        y: f32,
    },
    #[serde(rename = "C")]
    CubicTo {
        #[serde(alias = "x1")]
        cp1x: f32,
        #[serde(alias = "y1")]
        cp1y: f32,
        #[serde(alias = "x2")]
        cp2x: f32,
        #[serde(alias = "y2")]
        cp2y: f32,
        x: f32,
        y: f32,
    },
    #[serde(rename = "Z")]
    Close,
}

/// Typed `manifold-canvas-v1` 2D draw command IR shared 1:1 between Rust `egui`
/// and browser HTML5 Canvas2D.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(tag = "op", rename_all = "camelCase")]
pub enum CanvasCommand {
    Clear {
        #[serde(default)]
        color: Option<String>,
    },
    Rect {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        #[serde(default)]
        fill: Option<String>,
        #[serde(default)]
        stroke: Option<String>,
        #[serde(default, rename = "strokeWidth")]
        stroke_width: Option<f32>,
        #[serde(default)]
        radius: Option<f32>,
    },
    Circle {
        cx: f32,
        cy: f32,
        r: f32,
        #[serde(default)]
        fill: Option<String>,
        #[serde(default)]
        stroke: Option<String>,
        #[serde(default, rename = "strokeWidth")]
        stroke_width: Option<f32>,
    },
    Line {
        x1: f32,
        y1: f32,
        x2: f32,
        y2: f32,
        stroke: String,
        #[serde(default, rename = "strokeWidth")]
        stroke_width: Option<f32>,
    },
    Polyline {
        points: Vec<[f32; 2]>,
        #[serde(default)]
        stroke: Option<String>,
        #[serde(default, rename = "strokeWidth")]
        stroke_width: Option<f32>,
        #[serde(default)]
        fill: Option<String>,
        #[serde(default)]
        closed: Option<bool>,
    },
    Path {
        cmds: Vec<PathCmd>,
        #[serde(default)]
        fill: Option<String>,
        #[serde(default)]
        stroke: Option<String>,
        #[serde(default, rename = "strokeWidth")]
        stroke_width: Option<f32>,
    },
    Grid {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        cols: usize,
        rows: usize,
        #[serde(default)]
        stroke: Option<String>,
        #[serde(default, rename = "strokeWidth")]
        stroke_width: Option<f32>,
    },
    Text {
        x: f32,
        y: f32,
        text: String,
        #[serde(default)]
        color: Option<String>,
        #[serde(default)]
        size: Option<f32>,
        #[serde(default)]
        align: Option<String>,
        #[serde(default)]
        baseline: Option<String>,
        #[serde(default)]
        mono: Option<bool>,
    },
    Tag {
        x: f32,
        y: f32,
        text: String,
        #[serde(default)]
        bg: Option<String>,
        #[serde(default)]
        color: Option<String>,
        #[serde(default)]
        border: Option<String>,
        #[serde(default)]
        align: Option<String>,
    },
    Clip {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
    },
    Unclip,
}

/// Resolve a `ManifoldCanvas` color string (semantic theme token or hex `#rgb`/`#rrggbb`/`#rrggbbaa`)
/// against the active `Theme` and optional scoped palette pair.
pub fn resolve_canvas_color(
    token: Option<&str>,
    theme: &Theme,
    group_pair: Option<PalettePair>,
) -> Option<Color32> {
    let raw = token?.trim();
    if raw.is_empty() {
        return None;
    }
    if raw.eq_ignore_ascii_case("scope") || raw.eq_ignore_ascii_case("palette") {
        return Some(group_pair.map(|p| p.colour).unwrap_or(theme.accent));
    }
    if raw.eq_ignore_ascii_case("scopeText") || raw.eq_ignore_ascii_case("scope-text") {
        let base = group_pair.map(|p| p.colour).unwrap_or(theme.accent);
        return Some(theme.palette_text(base, SurfaceContext::Well));
    }
    theme.resolve_semantic_color(raw)
}

fn resolve_align2(align: Option<&str>, baseline: Option<&str>) -> Align2 {
    let h = match align.unwrap_or("left").trim().to_ascii_lowercase().as_str() {
        "center" | "middle" => egui::Align::Center,
        "right" | "end" => egui::Align::RIGHT,
        _ => egui::Align::LEFT,
    };
    let v = match baseline
        .unwrap_or("top")
        .trim()
        .to_ascii_lowercase()
        .as_str()
    {
        "middle" | "center" => egui::Align::Center,
        "bottom" | "alphabetic" => egui::Align::BOTTOM,
        _ => egui::Align::TOP,
    };
    Align2([h, v])
}

/// Ear-clipping triangulation for arbitrary simple (including concave) 2D polygons
/// so filled `polyline` and `path` commands rasterize accurately on `egui::Painter`.
fn fill_polygon_mesh(painter: &egui::Painter, points: &[Pos2], fill: Color32) {
    if points.len() < 3 || fill == Color32::TRANSPARENT {
        return;
    }
    let mut ring: Vec<Pos2> = Vec::with_capacity(points.len());
    for &p in points {
        if ring
            .last()
            .is_none_or(|prev| (prev.x - p.x).abs() > 1e-3 || (prev.y - p.y).abs() > 1e-3)
        {
            ring.push(p);
        }
    }
    if ring.len() >= 2
        && let (Some(first), Some(last)) = (ring.first(), ring.last())
        && (first.x - last.x).abs() <= 1e-3
        && (first.y - last.y).abs() <= 1e-3
    {
        ring.pop();
    }
    if ring.len() < 3 {
        return;
    }

    // Signed area (positive = CW in screen Y-down coordinates)
    let mut area2 = 0.0_f32;
    for i in 0..ring.len() {
        let a = ring[i];
        let b = ring[(i + 1) % ring.len()];
        area2 += a.x * b.y - b.x * a.y;
    }
    if area2.abs() < 1e-4 {
        return;
    }
    if area2 < 0.0 {
        ring.reverse();
    }

    let mut mesh = Mesh::default();
    for &p in &ring {
        mesh.colored_vertex(p, fill);
    }
    let mut indices: Vec<u32> = (0..ring.len() as u32).collect();

    let cross = |a: Pos2, b: Pos2, c: Pos2| (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
    let point_in_tri = |p: Pos2, a: Pos2, b: Pos2, c: Pos2| {
        let c1 = cross(a, b, p);
        let c2 = cross(b, c, p);
        let c3 = cross(c, a, p);
        c1 >= -1e-4 && c2 >= -1e-4 && c3 >= -1e-4
    };

    let mut guard = indices.len() * indices.len();
    while indices.len() > 3 && guard > 0 {
        guard -= 1;
        let n = indices.len();
        let mut clipped = false;
        for i in 0..n {
            let prev = indices[(i + n - 1) % n];
            let curr = indices[i];
            let next = indices[(i + 1) % n];
            let a = ring[prev as usize];
            let b = ring[curr as usize];
            let c = ring[next as usize];
            if cross(a, b, c) <= 1e-5 {
                continue;
            }
            let mut has_inside = false;
            for (j, &other) in indices.iter().enumerate() {
                if j == i || j == (i + n - 1) % n || j == (i + 1) % n {
                    continue;
                }
                if point_in_tri(ring[other as usize], a, b, c) {
                    has_inside = true;
                    break;
                }
            }
            if !has_inside {
                mesh.add_triangle(prev, curr, next);
                indices.remove(i);
                clipped = true;
                break;
            }
        }
        if !clipped {
            break;
        }
    }
    if indices.len() == 3 {
        mesh.add_triangle(indices[0], indices[1], indices[2]);
    }
    if !mesh.indices.is_empty() {
        painter.add(Shape::mesh(mesh));
    }
}

/// Flatten a list of `PathCmd` instructions into subpaths of screen-space `Pos2` points
/// (flattening quadratic and cubic Bézier curves into smooth polyline segments).
pub fn flatten_path_cmds(cmds: &[PathCmd], origin: Pos2) -> Vec<(Vec<Pos2>, bool)> {
    let mut subpaths: Vec<(Vec<Pos2>, bool)> = Vec::new();
    let mut current: Vec<Pos2> = Vec::new();
    let mut pen = origin;
    let mut start = origin;

    let to_pos = |x: f32, y: f32| Pos2::new(origin.x + x, origin.y + y);

    for cmd in cmds {
        match *cmd {
            PathCmd::MoveTo { x, y } => {
                if !current.is_empty() {
                    subpaths.push((std::mem::take(&mut current), false));
                }
                let p = to_pos(x, y);
                pen = p;
                start = p;
                current.push(p);
            }
            PathCmd::LineTo { x, y } => {
                let p = to_pos(x, y);
                if current.is_empty() {
                    start = pen;
                    current.push(pen);
                }
                pen = p;
                current.push(p);
            }
            PathCmd::QuadTo { cpx, cpy, x, y } => {
                let p0 = pen;
                let p1 = to_pos(cpx, cpy);
                let p2 = to_pos(x, y);
                if current.is_empty() {
                    start = p0;
                    current.push(p0);
                }
                const STEPS: usize = 16;
                for i in 1..=STEPS {
                    let t = i as f32 / STEPS as f32;
                    let mt = 1.0 - t;
                    let px = mt * mt * p0.x + 2.0 * mt * t * p1.x + t * t * p2.x;
                    let py = mt * mt * p0.y + 2.0 * mt * t * p1.y + t * t * p2.y;
                    current.push(Pos2::new(px, py));
                }
                pen = p2;
            }
            PathCmd::CubicTo {
                cp1x,
                cp1y,
                cp2x,
                cp2y,
                x,
                y,
            } => {
                let p0 = pen;
                let p1 = to_pos(cp1x, cp1y);
                let p2 = to_pos(cp2x, cp2y);
                let p3 = to_pos(x, y);
                if current.is_empty() {
                    start = p0;
                    current.push(p0);
                }
                const STEPS: usize = 24;
                for i in 1..=STEPS {
                    let t = i as f32 / STEPS as f32;
                    let mt = 1.0 - t;
                    let mt2 = mt * mt;
                    let t2 = t * t;
                    let px = mt2 * mt * p0.x
                        + 3.0 * mt2 * t * p1.x
                        + 3.0 * mt * t2 * p2.x
                        + t2 * t * p3.x;
                    let py = mt2 * mt * p0.y
                        + 3.0 * mt2 * t * p1.y
                        + 3.0 * mt * t2 * p2.y
                        + t2 * t * p3.y;
                    current.push(Pos2::new(px, py));
                }
                pen = p3;
            }
            PathCmd::Close => {
                if !current.is_empty() {
                    subpaths.push((std::mem::take(&mut current), true));
                }
                pen = start;
            }
        }
    }
    if !current.is_empty() {
        subpaths.push((current, false));
    }
    subpaths
}

/// Execute a slice of `CanvasCommand` values onto `base_painter` within `rect`.
pub fn render_canvas_commands(
    base_painter: &egui::Painter,
    rect: Rect,
    commands: &[CanvasCommand],
    theme: &Theme,
    group_pair: Option<PalettePair>,
) {
    let origin = rect.min;
    let mut clip_stack: Vec<Rect> = vec![rect];

    let active_painter = |stack: &[Rect]| {
        let clip = stack.last().copied().unwrap_or(rect);
        base_painter.with_clip_rect(clip)
    };

    for cmd in commands {
        match cmd {
            CanvasCommand::Clear { color } => {
                let fill =
                    resolve_canvas_color(color.as_deref(), theme, group_pair).unwrap_or(theme.well);
                let p = active_painter(&clip_stack);
                p.rect_filled(rect, 0.0, fill);
            }
            CanvasCommand::Rect {
                x,
                y,
                w,
                h,
                fill,
                stroke,
                stroke_width,
                radius,
            } => {
                let r = Rect::from_min_size(
                    Pos2::new(origin.x + *x, origin.y + *y),
                    Vec2::new(w.max(0.0), h.max(0.0)),
                );
                let rad = radius.unwrap_or(0.0).max(0.0);
                let p = active_painter(&clip_stack);
                if let Some(fill_col) = resolve_canvas_color(fill.as_deref(), theme, group_pair) {
                    p.rect_filled(r, rad, fill_col);
                }
                if let Some(stroke_col) = resolve_canvas_color(stroke.as_deref(), theme, group_pair)
                {
                    let sw = stroke_width.unwrap_or(1.0).max(0.1);
                    p.rect_stroke(r, rad, Stroke::new(sw, stroke_col), StrokeKind::Middle);
                }
            }
            CanvasCommand::Circle {
                cx,
                cy,
                r,
                fill,
                stroke,
                stroke_width,
            } => {
                let center = Pos2::new(origin.x + *cx, origin.y + *cy);
                let rad = r.max(0.0);
                let p = active_painter(&clip_stack);
                if let Some(fill_col) = resolve_canvas_color(fill.as_deref(), theme, group_pair) {
                    p.circle_filled(center, rad, fill_col);
                }
                if let Some(stroke_col) = resolve_canvas_color(stroke.as_deref(), theme, group_pair)
                {
                    let sw = stroke_width.unwrap_or(1.0).max(0.1);
                    p.circle_stroke(center, rad, Stroke::new(sw, stroke_col));
                }
            }
            CanvasCommand::Line {
                x1,
                y1,
                x2,
                y2,
                stroke,
                stroke_width,
            } => {
                if let Some(stroke_col) =
                    resolve_canvas_color(Some(stroke.as_str()), theme, group_pair)
                {
                    let sw = stroke_width.unwrap_or(1.0).max(0.1);
                    let p = active_painter(&clip_stack);
                    p.line_segment(
                        [
                            Pos2::new(origin.x + *x1, origin.y + *y1),
                            Pos2::new(origin.x + *x2, origin.y + *y2),
                        ],
                        Stroke::new(sw, stroke_col),
                    );
                }
            }
            CanvasCommand::Polyline {
                points,
                stroke,
                stroke_width,
                fill,
                closed,
            } => {
                if points.is_empty() {
                    continue;
                }
                let pts: Vec<Pos2> = points
                    .iter()
                    .map(|pt| Pos2::new(origin.x + pt[0], origin.y + pt[1]))
                    .collect();
                let is_closed = closed.unwrap_or(false);
                let p = active_painter(&clip_stack);
                if let Some(fill_col) = resolve_canvas_color(fill.as_deref(), theme, group_pair) {
                    fill_polygon_mesh(&p, &pts, fill_col);
                }
                if let Some(stroke_col) = resolve_canvas_color(stroke.as_deref(), theme, group_pair)
                {
                    let sw = stroke_width.unwrap_or(1.5).max(0.1);
                    if is_closed && pts.len() >= 2 {
                        p.add(Shape::closed_line(pts, Stroke::new(sw, stroke_col)));
                    } else if pts.len() >= 2 {
                        p.add(Shape::line(pts, Stroke::new(sw, stroke_col)));
                    }
                }
            }
            CanvasCommand::Path {
                cmds,
                fill,
                stroke,
                stroke_width,
            } => {
                let subpaths = flatten_path_cmds(cmds, origin);
                let fill_col = resolve_canvas_color(fill.as_deref(), theme, group_pair);
                let stroke_col = resolve_canvas_color(stroke.as_deref(), theme, group_pair);
                let sw = stroke_width.unwrap_or(1.5).max(0.1);
                let p = active_painter(&clip_stack);
                for (pts, is_closed) in subpaths {
                    if let Some(fc) = fill_col {
                        fill_polygon_mesh(&p, &pts, fc);
                    }
                    if let Some(sc) = stroke_col {
                        if is_closed && pts.len() >= 2 {
                            p.add(Shape::closed_line(pts, Stroke::new(sw, sc)));
                        } else if pts.len() >= 2 {
                            p.add(Shape::line(pts, Stroke::new(sw, sc)));
                        }
                    }
                }
            }
            CanvasCommand::Grid {
                x,
                y,
                w,
                h,
                cols,
                rows,
                stroke,
                stroke_width,
            } => {
                let stroke_col = resolve_canvas_color(stroke.as_deref(), theme, group_pair)
                    .unwrap_or(theme.grid);
                let sw = stroke_width.unwrap_or(1.0).max(0.1);
                let p = active_painter(&clip_stack);
                let gx0 = origin.x + *x;
                let gy0 = origin.y + *y;
                let gw = w.max(0.0);
                let gh = h.max(0.0);
                if *cols > 1 {
                    for c in 1..*cols {
                        let lx = gx0 + gw * (c as f32 / *cols as f32);
                        p.line_segment(
                            [Pos2::new(lx, gy0), Pos2::new(lx, gy0 + gh)],
                            Stroke::new(sw, stroke_col),
                        );
                    }
                }
                if *rows > 1 {
                    for r_idx in 1..*rows {
                        let ly = gy0 + gh * (r_idx as f32 / *rows as f32);
                        p.line_segment(
                            [Pos2::new(gx0, ly), Pos2::new(gx0 + gw, ly)],
                            Stroke::new(sw, stroke_col),
                        );
                    }
                }
            }
            CanvasCommand::Text {
                x,
                y,
                text,
                color,
                size,
                align,
                baseline,
                mono,
            } => {
                let col = resolve_canvas_color(color.as_deref(), theme, group_pair)
                    .unwrap_or(theme.well_text);
                let px = size.unwrap_or(10.5).clamp(7.0, 64.0);
                let font = if mono.unwrap_or(false) {
                    FontId::monospace(px)
                } else {
                    FontId::proportional(px)
                };
                let align2 = resolve_align2(align.as_deref(), baseline.as_deref());
                let p = active_painter(&clip_stack);
                p.text(
                    Pos2::new(origin.x + *x, origin.y + *y),
                    align2,
                    text,
                    font,
                    col,
                );
            }
            CanvasCommand::Tag {
                x,
                y,
                text,
                bg,
                color,
                border,
                align,
            } => {
                if text.is_empty() {
                    continue;
                }
                let p = active_painter(&clip_stack);
                let bg_col = resolve_canvas_color(bg.as_deref(), theme, group_pair)
                    .unwrap_or_else(|| with_alpha(theme.well, 0.92));
                let fg_col = resolve_canvas_color(color.as_deref(), theme, group_pair)
                    .unwrap_or(theme.well_text);
                let border_col = resolve_canvas_color(border.as_deref(), theme, group_pair)
                    .unwrap_or_else(|| theme.well_border());
                let font = FontId::monospace(10.0);
                let galley = p.layout_no_wrap(text.clone(), font.clone(), fg_col);
                let pad_x = 5.0;
                let pad_y = 2.0;
                let pill_w = galley.size().x + pad_x * 2.0;
                let pill_h = galley.size().y + pad_y * 2.0;
                let raw_x = origin.x + *x;
                let rx = match align
                    .as_deref()
                    .unwrap_or("left")
                    .to_ascii_lowercase()
                    .as_str()
                {
                    "right" | "end" => raw_x - pill_w,
                    "center" | "middle" => raw_x - pill_w * 0.5,
                    _ => raw_x,
                };
                let ry = origin.y + *y;
                let pill = Rect::from_min_size(Pos2::new(rx, ry), Vec2::new(pill_w, pill_h));
                p.rect_filled(pill, 3.0, bg_col);
                if border_col != Color32::TRANSPARENT {
                    p.rect_stroke(pill, 3.0, Stroke::new(1.0, border_col), StrokeKind::Inside);
                }
                p.text(pill.center(), Align2::CENTER_CENTER, text, font, fg_col);
            }
            CanvasCommand::Clip { x, y, w, h } => {
                let parent = clip_stack.last().copied().unwrap_or(rect);
                let child = Rect::from_min_size(
                    Pos2::new(origin.x + *x, origin.y + *y),
                    Vec2::new(w.max(0.0), h.max(0.0)),
                );
                clip_stack.push(parent.intersect(child));
            }
            CanvasCommand::Unclip => {
                if clip_stack.len() > 1 {
                    clip_stack.pop();
                }
            }
        }
    }
}

/// Draw a declarative `{ type: "canvas", commands: [...], height, width? }` component
/// directly onto `egui::Painter`.
pub fn draw_manifold_canvas(
    ui: &mut egui::Ui,
    component: &Component,
    theme: &Theme,
    group_pair: Option<PalettePair>,
) -> Rect {
    let height = component
        .height
        .or(component.style.height)
        .unwrap_or(140.0)
        .clamp(24.0, 1200.0);
    let width = component
        .width
        .or(component.style.width)
        .unwrap_or_else(|| ui.available_width())
        .max(32.0);
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());

    apply_monitor_accessibility(
        ui,
        &response,
        egui::accesskit::Role::Image,
        if component.label.is_empty() {
            "Canvas"
        } else {
            component.label.as_str()
        },
        format!("{} draw commands", component.commands.len()),
        None,
    );

    let effective_pair = Some(resolve_palette(component, theme, group_pair));
    let radius = component.style.radius.unwrap_or(theme.well_radius);
    let painter = ui.painter_at(rect);

    // Default themed well backdrop before commands execute
    let bg = resolve_canvas_color(
        (!component.style.background.is_empty()).then_some(component.style.background.as_str()),
        theme,
        effective_pair,
    )
    .unwrap_or(theme.well);
    painter.rect_filled(rect, radius, bg);

    let parsed: Vec<CanvasCommand> = component
        .commands
        .iter()
        .filter_map(|v| serde_json::from_value::<CanvasCommand>(v.clone()).ok())
        .collect();
    render_canvas_commands(&painter, rect, &parsed, theme, effective_pair);

    let border = resolve_canvas_color(
        (!component.style.border.is_empty()).then_some(component.style.border.as_str()),
        theme,
        effective_pair,
    )
    .unwrap_or_else(|| theme.well_border());
    painter.rect_stroke(rect, radius, Stroke::new(1.0, border), StrokeKind::Inside);
    rect
}
