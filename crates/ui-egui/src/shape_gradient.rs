//! Shape Fill › Gradient: a menu of light, dark and preset gradients, and the gradient editor in
//! the Format Shape pane (type, direction, angle, colour stops). Every change runs `shape.fill`
//! with a whole `gradient`, so scripts and agents get the same result.

use doc4me_doc::Rgb;
use doc4me_doc::fill::{Gradient, GradientFlip, GradientKind, PathShape};
use doc4me_doc::para::InlineObject;
use doc4me_doc::wordart::{GradStop, MAX_STOPS};
use egui::{Rect, Sense, Stroke, Ui, pos2, vec2};
use serde_json::{Value, json};

use crate::WordApp;
use crate::colors::{Target, from_hsl, to_hsl};
use crate::numfield::NumField;
use crate::theme::{Tokens, c32};
use crate::widgets::SteadyPick as _;

/// The directions a linear gradient is offered in: degrees (0 = left to right) and names.
const LINEAR: [(f32, &str); 8] = [
    (45.0, "To Bottom Right"),
    (90.0, "Down"),
    (135.0, "To Bottom Left"),
    (0.0, "To the Right"),
    (180.0, "To the Left"),
    (315.0, "To Top Right"),
    (270.0, "Up"),
    (225.0, "To Top Left"),
];

/// Where a radial or rectangular gradient may start: percent insets (left, top, right, bottom).
const PATHS: [([f32; 4], &str); 5] = [
    ([50.0; 4], "From Center"),
    ([0.0, 0.0, 100.0, 100.0], "From Top Left Corner"),
    ([100.0, 0.0, 0.0, 100.0], "From Top Right Corner"),
    ([0.0, 100.0, 100.0, 0.0], "From Bottom Left Corner"),
    ([100.0, 100.0, 0.0, 0.0], "From Bottom Right Corner"),
];

/// The preset gradients: per theme accent, one of each of these.
const PRESETS: [&str; 5] = ["Soft", "Lit from Top", "Deep", "Lit from Bottom", "Center Glow"];

/// `shape.fill` params for `g`.
fn params(g: &Gradient) -> Value {
    let stops: Vec<Value> = g.stops.iter().map(|s| json!({"pos": s.pos, "color": s.color.hex(), "transparency": s.transparency})).collect();
    let mut out = json!({"stops": stops, "rotateWithShape": g.rot_with_shape});
    if let Some(map) = out.as_object_mut() {
        if let Some(tile) = g.tile {
            map.insert("tile".into(), json!(tile));
        }
        match g.kind {
            GradientKind::Linear { angle, scaled } => {
                map.insert("type".into(), json!("linear"));
                map.insert("angle".into(), json!(angle));
                map.insert("scaled".into(), json!(scaled));
            }
            GradientKind::Path { shape, focus } => {
                let name = match shape {
                    PathShape::Circle => "radial",
                    PathShape::Rect => "rectangular",
                    PathShape::Shape => "path",
                };
                map.insert("type".into(), json!(name));
                map.insert("focus".into(), json!(focus));
            }
        }
    }
    json!({"gradient": out})
}

fn apply(app: &mut WordApp, g: &Gradient) {
    if let Err(e) = app.run("shape.fill", params(g)) {
        app.status(e);
    }
}

/// `c` mixed towards `to` (0 or 255); `keep` of `c` is left.
fn mix(c: Rgb, to: f32, keep: f32) -> Rgb {
    let m = |x: u8| (f32::from(x) * keep + to * (1.0 - keep)).round().clamp(0.0, 255.0) as u8;
    Rgb(m(c.0), m(c.1), m(c.2))
}

/// `c` with its saturation multiplied by `by`.
fn vivid(c: Rgb, by: f32) -> Rgb {
    let (h, s, l) = to_hsl(c);
    from_hsl(h, (s * by).clamp(0.0, 1.0), l)
}

fn evenly(colors: &[Rgb], kind: GradientKind) -> Gradient {
    let last = colors.len().saturating_sub(1).max(1) as f32;
    let stops = colors.iter().enumerate().map(|(i, &color)| GradStop { pos: i as f32 * 100.0 / last, color, transparency: 0.0 }).collect();
    Gradient { stops, kind, tile: None, rot_with_shape: true, flip: GradientFlip::None }
}

/// The light (or dark) variations of `c`: one gradient in every direction, with its name.
fn variations(c: Rgb, dark: bool) -> Vec<(Gradient, &'static str)> {
    let colors = if dark {
        [mix(c, 0.0, 0.35), mix(c, 0.0, 0.7), c].map(|c| vivid(c, 1.1))
    } else {
        [mix(c, 255.0, 0.65), mix(c, 255.0, 0.45), mix(c, 255.0, 0.2)].map(|c| vivid(c, 1.4))
    };
    let linear = LINEAR.iter().map(|&(angle, name)| (GradientKind::Linear { angle, scaled: true }, name));
    let radial = PATHS.iter().map(|&(focus, name)| (GradientKind::Path { shape: PathShape::Circle, focus }, name));
    linear.chain(radial).map(|(kind, name)| (evenly(&colors, kind), name)).collect()
}

/// The preset gradients of one accent colour, in [`PRESETS`]'s order.
fn presets(c: Rgb) -> [Gradient; 5] {
    let down = GradientKind::Linear { angle: 90.0, scaled: false };
    let centre = GradientKind::Path { shape: PathShape::Circle, focus: [50.0; 4] };
    let (pale, light, deep, dark) = (mix(c, 255.0, 0.2), mix(c, 255.0, 0.5), mix(c, 0.0, 0.75), mix(c, 0.0, 0.5));
    [
        evenly(&[pale, light], down),
        evenly(&[light, c, deep], down),
        evenly(&[c, dark], down),
        evenly(&[deep, c, light], down),
        evenly(&[light, deep], centre),
    ]
}

/// The gradient's colour and transparency at `pos` percent.
fn sample(stops: &[GradStop], pos: f32) -> (Rgb, f32) {
    let plain = |s: Option<&GradStop>| s.map_or((Rgb::BLACK, 0.0), |s| (s.color, s.transparency));
    let Some(after) = stops.iter().position(|s| s.pos >= pos) else { return plain(stops.last()) };
    let Some((a, b)) = after.checked_sub(1).and_then(|before| stops.get(before)).zip(stops.get(after)) else { return plain(stops.first()) };
    let t = if b.pos > a.pos { ((pos - a.pos) / (b.pos - a.pos)).clamp(0.0, 1.0) } else { 0.0 };
    let m = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round().clamp(0.0, 255.0) as u8;
    (Rgb(m(a.color.0, b.color.0), m(a.color.1, b.color.1), m(a.color.2, b.color.2)), a.transparency + (b.transparency - a.transparency) * t)
}

/// How far along the gradient (percent) the point `u`, `v` (0..1 across and down the shape) is.
fn along(kind: &GradientKind, u: f32, v: f32) -> f32 {
    match kind {
        GradientKind::Linear { angle, .. } => {
            let (sin, cos) = angle.to_radians().sin_cos();
            let span = (sin.abs() + cos.abs()).max(0.001);
            (((u - 0.5) * cos + (v - 0.5) * sin) / span + 0.5) * 100.0
        }
        GradientKind::Path { shape, focus } => {
            let (x, y) = ((focus[0] + 100.0 - focus[2]) / 200.0, (focus[1] + 100.0 - focus[3]) / 200.0);
            let (dx, dy) = ((u - x).abs() / x.max(1.0 - x).max(0.001), (v - y).abs() / y.max(1.0 - y).max(0.001));
            let far = if *shape == PathShape::Circle { ((dx * dx + dy * dy) / 2.0).sqrt() } else { dx.max(dy) };
            far * 100.0
        }
    }
}

/// Paint `g` over `r`, transparent parts over white.
fn paint(painter: &egui::Painter, r: Rect, g: &Gradient) {
    const N: u32 = 12;
    let mut mesh = egui::Mesh::default();
    for row in 0..=N {
        for col in 0..=N {
            let (u, v) = (col as f32 / N as f32, row as f32 / N as f32);
            let (c, transparency) = sample(&g.stops, along(&g.kind, u, v).clamp(0.0, 100.0));
            let shown = mix(c, 255.0, 1.0 - (transparency / 100.0).clamp(0.0, 1.0));
            mesh.colored_vertex(pos2(r.min.x + u * r.width(), r.min.y + v * r.height()), c32(shown));
            if row < N && col < N {
                let i = row * (N + 1) + col;
                mesh.add_triangle(i, i + 1, i + N + 1);
                mesh.add_triangle(i + 1, i + N + 1, i + N + 2);
            }
        }
    }
    painter.add(mesh);
}

/// A square of the gradient to pick, named for its tooltip and the screen reader.
fn swatch(ui: &mut Ui, g: &Gradient, name: &str) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::click());
    paint(ui.painter(), r.shrink(1.0), g);
    let t = Tokens::get(ui.ctx());
    let on = resp.hovered() || resp.has_focus();
    ui.painter().rect_stroke(
        r.shrink(1.0),
        1.0,
        Stroke::new(if on { 2.0 } else { 0.5 }, if on { t.accent } else { t.border_strong }),
        egui::StrokeKind::Inside,
    );
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
    resp.on_hover_text(name).clicked()
}

/// Shape Fill › Gradient's contents. `pane`: offer the Format Shape pane for the rest.
pub fn menu(ui: &mut Ui, app: &mut WordApp, pane: bool) {
    let theme = app.session.doc.settings.theme_colors.clone();
    let accent = |i: usize| theme.get(4 + i).copied().unwrap_or(Rgb(68, 114, 196));
    // The gradient last picked here from the shape's own colour, and that colour: picking one after
    // another, or No Gradient, starts from it and not from a colour of the gradient.
    let from = egui::Id::unique("shape_gradient_from");
    let main = match doc4me_engine::cmd::objects::selected_or_text_box(&app.session) {
        Some((_, InlineObject::Shape { fill: Some(c), extra, .. })) => {
            let made: Option<(Gradient, Rgb)> = ui.data(|d| d.get_temp(from));
            made.filter(|(g, _)| extra.gradient.as_deref() == Some(g)).map_or(c, |(_, own)| own)
        }
        _ => accent(0),
    };
    crate::ribbon::mi(ui, app, "No Gradient", "shape.fill", json!({"color": main.hex()}));
    ui.separator();
    let mut picked = None;
    ui.spacing_mut().item_spacing = vec2(3.0, 3.0);
    for (title, dark) in [("Light Variations", false), ("Dark Variations", true)] {
        ui.label(egui::RichText::new(tl!(title)).small().weak());
        let all = variations(main, dark);
        for line in all.chunks(7) {
            ui.horizontal(|ui| {
                for (g, name) in line {
                    if swatch(ui, g, &format!("{}: {}", tl!(title), tl!(name))) {
                        ui.data_mut(|d| d.insert_temp(from, (g.clone(), main)));
                        picked = Some(g.clone());
                    }
                }
            });
        }
    }
    ui.label(egui::RichText::new(tl!("Theme Gradients")).small().weak());
    let columns: Vec<[Gradient; 5]> = (0..6).map(|i| presets(accent(i))).collect();
    for (row, name) in PRESETS.iter().enumerate() {
        ui.horizontal(|ui| {
            for (at, column) in columns.iter().enumerate() {
                if let Some(g) = column.get(row)
                    && swatch(ui, g, &format!("{} {}", tl!(name), at + 1))
                {
                    picked = Some(g.clone());
                }
            }
        });
    }
    if let Some(g) = picked {
        apply(app, &g);
        ui.close();
    }
    if pane {
        ui.separator();
        crate::ribbon::mi(ui, app, "More Gradients…", "view.objectPane", json!({"value": true}));
    }
}

/// Moves stop `at` to `pos`, keeping the stops in order; its new place.
fn move_stop(stops: &mut Vec<GradStop>, at: usize, pos: f32) -> usize {
    if at >= stops.len() || !pos.is_finite() {
        return at;
    }
    let mut stop = stops.remove(at);
    stop.pos = pos.clamp(0.0, 100.0);
    let to = stops.iter().position(|s| s.pos > stop.pos).unwrap_or(stops.len());
    stops.insert(to, stop);
    to
}

/// Adds a stop at `pos` in the colour the gradient has there; its place, or `None` when full.
fn add_stop(stops: &mut Vec<GradStop>, pos: f32) -> Option<usize> {
    if stops.len() >= MAX_STOPS {
        return None;
    }
    let (color, transparency) = sample(stops, pos);
    stops.push(GradStop { pos, color, transparency });
    let last = stops.len() - 1;
    Some(move_stop(stops, last, pos))
}

/// The widest gap's middle, where Add puts a stop.
fn widest_gap(stops: &[GradStop]) -> f32 {
    let mut best = (0.0, 50.0);
    for (a, b) in stops.iter().zip(stops.iter().skip(1)) {
        if b.pos - a.pos > best.0 {
            best = (b.pos - a.pos, f32::midpoint(a.pos, b.pos));
        }
    }
    best.1
}

/// What the editor keeps between frames: the stop being edited, and the gradient as dragged so
/// far with the one it started from, written as one step when the button is let go.
#[derive(Clone, Default)]
struct Editing {
    stop: usize,
    drag: Option<(Gradient, Gradient)>,
}

/// The gradient editor in the Format Shape pane.
pub fn editor(app: &mut WordApp, ui: &mut Ui, saved: &Gradient) {
    let id = ui.scope_id().with("shape_gradient");
    let mut e: Editing = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    // Another shape was selected, or the fill changed, during the drag.
    if e.drag.as_ref().is_some_and(|(from, _)| from != saved) {
        e.drag = None;
    }
    let mut g = e.drag.as_ref().map_or_else(|| saved.clone(), |(_, now)| now.clone());
    let mut changed = false;
    e.stop = e.stop.min(g.stops.len().saturating_sub(1));

    ui.horizontal(|ui| {
        let label = ui.label(tl!("Gradient type:"));
        let at = match g.kind {
            GradientKind::Linear { .. } => 0,
            GradientKind::Path { shape: PathShape::Circle, .. } => 1,
            GradientKind::Path { shape: PathShape::Rect, .. } => 2,
            GradientKind::Path { shape: PathShape::Shape, .. } => 3,
        };
        let names = ["Straight", "Radial", "Rectangular", "Follows shape"];
        let mut pick = at;
        egui::ComboBox::from_id_salt("gradient_type")
            .selected_text(tl!(names.get(at).copied().unwrap_or_default()))
            .show_ui(
                ui,
                crate::rtl::inside(|ui| {
                    for (i, name) in names.iter().enumerate() {
                        ui.pick_value(&mut pick, i, tl!(name));
                    }
                }),
            )
            .response
            .labelled_by(label.id);
        if pick != at {
            let focus = match g.kind {
                GradientKind::Path { focus, .. } => focus,
                GradientKind::Linear { .. } => [50.0; 4],
            };
            g.kind = match pick {
                1 => GradientKind::Path { shape: PathShape::Circle, focus },
                2 => GradientKind::Path { shape: PathShape::Rect, focus },
                3 => GradientKind::Path { shape: PathShape::Shape, focus: [50.0; 4] },
                _ => GradientKind::Linear { angle: 90.0, scaled: true },
            };
            g.tile = None;
            changed = true;
        }
    });

    let choices: Vec<(GradientKind, &str)> = match g.kind {
        GradientKind::Linear { scaled, .. } => LINEAR.iter().map(|&(angle, name)| (GradientKind::Linear { angle, scaled }, name)).collect(),
        GradientKind::Path { shape: PathShape::Shape, .. } => Vec::new(),
        GradientKind::Path { shape, .. } => PATHS.iter().map(|&(focus, name)| (GradientKind::Path { shape, focus }, name)).collect(),
    };
    if !choices.is_empty() {
        ui.horizontal(|ui| {
            let label = ui.label(tl!("Direction:"));
            let now = choices.iter().find(|(k, _)| *k == g.kind).map_or("Custom", |(_, name)| *name);
            egui::ComboBox::from_id_salt("gradient_direction")
                .selected_text(tl!(now))
                .show_ui(
                    ui,
                    crate::rtl::inside(|ui| {
                        for (kind, name) in &choices {
                            if ui.pick_label(*kind == g.kind, tl!(name)).clicked() {
                                g.kind = *kind;
                                g.tile = None;
                                changed = true;
                            }
                        }
                    }),
                )
                .response
                .labelled_by(label.id);
        });
    }
    if let GradientKind::Linear { angle, .. } = &mut g.kind {
        ui.horizontal(|ui| {
            let label = ui.label(tl!("Angle:"));
            changed |= ui.add(NumField::new(angle).range(0.0..=359.9).suffix("°").max_decimals(1)).labelled_by(label.id).changed();
        });
    }

    changed |= stops_bar(ui, id, saved, &mut g, &mut e);

    ui.horizontal(|ui| {
        if ui.add_enabled(g.stops.len() < MAX_STOPS, egui::Button::new(tl!("Add Stop"))).clicked() {
            let pos = widest_gap(&g.stops);
            if let Some(at) = add_stop(&mut g.stops, pos) {
                e.stop = at;
                changed = true;
            }
        }
        if ui.add_enabled(g.stops.len() > 2, egui::Button::new(tl!("Remove Stop"))).clicked() && e.stop < g.stops.len() {
            g.stops.remove(e.stop);
            e.stop = e.stop.saturating_sub(1);
            changed = true;
        }
        let at = e.stop;
        let target = Target::at("shape.fill", params(&g), &format!("/gradient/stops/{at}/color"));
        let theme = app.session.doc.settings.theme_colors.clone();
        ui.menu_button(tl!("Color"), crate::rtl::inside(|ui| crate::colors::menu(ui, app, &theme, target)));
    });
    if let Some(stop) = g.stops.get(e.stop) {
        let (mut pos, mut transparency) = (stop.pos, stop.transparency);
        ui.horizontal(|ui| {
            let label = ui.label(tl!("Position:"));
            if ui.add(NumField::new(&mut pos).range(0.0..=100.0).suffix("%").max_decimals(0)).labelled_by(label.id).changed() {
                e.stop = move_stop(&mut g.stops, e.stop, pos);
                changed = true;
            }
        });
        ui.horizontal(|ui| {
            let label = ui.label(tl!("Transparency:"));
            if ui.add(NumField::new(&mut transparency).range(0.0..=100.0).suffix("%").max_decimals(0)).labelled_by(label.id).changed()
                && let Some(stop) = g.stops.get_mut(e.stop)
            {
                stop.transparency = transparency;
                changed = true;
            }
        });
    }
    changed |= ui.checkbox(&mut g.rot_with_shape, tl!("Rotate with shape")).changed();

    ui.data_mut(|d| d.insert_temp(id, e));
    if changed && g != *saved {
        apply(app, &g);
    }
}

/// The gradient with a handle under each stop: click one to edit it, drag it to move it, click the
/// bar to add one, Delete to remove the focused one. True when `g` is to be written now.
fn stops_bar(ui: &mut Ui, id: egui::Id, saved: &Gradient, g: &mut Gradient, e: &mut Editing) -> bool {
    let t = Tokens::get(ui.ctx());
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width().clamp(80.0, 260.0), 36.0), Sense::hover());
    let bar = Rect::from_min_max(pos2(r.min.x + 7.0, r.min.y), pos2(r.max.x - 7.0, r.min.y + 18.0));
    let across = Gradient { kind: GradientKind::Linear { angle: 0.0, scaled: false }, ..g.clone() };
    // Between two stops the colour runs straight, so each piece is painted on its own.
    let mut edges = vec![0.0];
    edges.extend(across.stops.iter().map(|s| s.pos.clamp(0.0, 100.0)));
    edges.push(100.0);
    for (a, b) in edges.iter().zip(edges.iter().skip(1)).filter(|(a, b)| b > a) {
        let x = |pos: f32| bar.min.x + bar.width() * pos / 100.0;
        let ends = [sample(&across.stops, a + 0.01), sample(&across.stops, b - 0.01)];
        let stops = ends.iter().zip([0.0, 100.0]).map(|(&(color, transparency), pos)| GradStop { pos, color, transparency }).collect();
        paint(ui.painter(), Rect::from_min_max(pos2(x(*a), bar.min.y), pos2(x(*b), bar.max.y)), &Gradient { stops, ..across.clone() });
    }
    ui.painter().rect_stroke(bar, 1.0, Stroke::new(1.0, t.border_strong), egui::StrokeKind::Outside);
    let pos_of = |x: f32| ((x - bar.min.x) / bar.width().max(1.0) * 100.0).clamp(0.0, 100.0);

    let mut write = false;
    let click = ui.interact(bar, id.with("bar"), Sense::click());
    click.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tl!("Add Stop")));
    if click.clicked()
        && let Some(p) = click.interact_pointer_pos()
        && let Some(at) = add_stop(&mut g.stops, pos_of(p.x))
    {
        e.stop = at;
        write = true;
    }

    let mut dragged = None;
    let mut remove = None;
    for (i, stop) in g.stops.iter().enumerate() {
        let x = bar.min.x + bar.width() * stop.pos.clamp(0.0, 100.0) / 100.0;
        let handle = Rect::from_min_size(pos2(x - 6.0, bar.max.y + 3.0), vec2(12.0, 14.0));
        let resp = ui.interact(handle, id.with(("stop", i)), Sense::click_and_drag());
        let name = format!("{} {}", tl!("Gradient stop"), i + 1);
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, i == e.stop, &name));
        if resp.clicked() || resp.drag_started() {
            e.stop = i;
            resp.request_focus();
        }
        // The dragged stop is the one being edited, whichever handle it has passed on the way.
        if (resp.dragged() || resp.drag_stopped())
            && let Some(p) = resp.interact_pointer_pos()
        {
            dragged = Some((pos_of(p.x), resp.drag_stopped()));
        }
        if resp.has_focus() && ui.input(|k| k.key_pressed(egui::Key::Delete)) {
            remove = Some(i);
        }
        let on = i == e.stop;
        ui.painter().rect_filled(handle.shrink(1.5), 2.0, c32(stop.color));
        ui.painter().rect_stroke(
            handle.shrink(1.0),
            2.0,
            Stroke::new(if on { 2.0 } else { 1.0 }, if on { t.accent } else { t.border_strong }),
            egui::StrokeKind::Outside,
        );
    }
    if let Some((pos, stopped)) = dragged {
        e.stop = move_stop(&mut g.stops, e.stop, pos);
        e.drag = (!stopped).then(|| (saved.clone(), g.clone()));
        write |= stopped;
    } else if e.drag.is_some() && !ui.input(|i| i.pointer.any_down()) {
        // The drag ended out of sight, such as when the window lost the pointer.
        e.drag = None;
        write = true;
    } else if let Some(i) = remove.filter(|_| g.stops.len() > 2) {
        g.stops.remove(i);
        e.stop = i.saturating_sub(1);
        write = true;
    }
    write
}

#[cfg(test)]
mod tests {
    use egui_kittest::kittest::Queryable;

    use super::*;
    use crate::Services;

    type H = egui_kittest::Harness<'static, WordApp>;

    fn harness(a: WordApp) -> H {
        let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(1440.0, 900.0)).build_ui_state(
            |ui, app: &mut WordApp| {
                let ctx = ui.ctx().clone();
                app.logic(&ctx);
                app.ui(ui);
            },
            a,
        );
        h.run_steps(4);
        h
    }

    fn gradient(app: &WordApp) -> Option<Gradient> {
        match doc4me_engine::cmd::objects::selected(&app.session) {
            Some((_, InlineObject::Shape { extra, .. })) => extra.gradient.as_deref().cloned(),
            o => panic!("{o:?}"),
        }
    }

    fn with_shape() -> WordApp {
        let mut a = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::new()), Services::default());
        a.run("insert.shape", json!({"kind": "rectangle"})).unwrap();
        a.run("shape.fill", json!({"color": "156082"})).unwrap();
        a
    }

    #[test]
    fn every_offered_gradient_is_written_as_it_looks() {
        let mut a = with_shape();
        let c = Rgb(21, 96, 130);
        let all = variations(c, false).into_iter().chain(variations(c, true)).map(|(g, _)| g).chain(presets(c));
        for g in all {
            apply(&mut a, &g);
            assert_eq!(gradient(&a), Some(g));
        }
        assert_eq!(variations(c, false).len(), 13);
    }

    /// One variation after another is made from the shape's own colour, not from the gradient before
    /// it, and No Gradient gives that colour back.
    #[test]
    fn variations_do_not_drift_and_no_gradient_restores_the_colour() {
        let own = Rgb(21, 96, 130);
        let mut h = egui_kittest::Harness::new_ui_state(|ui, a: &mut WordApp| menu(ui, a, false), with_shape());
        for dark in [false, true, false] {
            let title = if dark { "Dark Variations" } else { "Light Variations" };
            h.get_by_label(&format!("{title}: Down")).click();
            h.run_steps(3);
            assert_eq!(gradient(h.state()), variations(own, dark).into_iter().find(|(_, name)| *name == "Down").map(|(g, _)| g), "{title}");
        }
        h.get_by_label("No Gradient").click();
        h.run_steps(3);
        let fill = match doc4me_engine::cmd::objects::selected(&h.state().session) {
            Some((_, InlineObject::Shape { fill, .. })) => fill,
            o => panic!("{o:?}"),
        };
        assert_eq!((fill, gradient(h.state())), (Some(own), None));
    }

    #[test]
    fn stops_stay_in_order_and_between_two_and_the_limit() {
        let mut stops = evenly(&[Rgb::BLACK, Rgb::WHITE], GradientKind::Linear { angle: 0.0, scaled: false }).stops;
        assert_eq!(add_stop(&mut stops, 50.0), Some(1));
        assert_eq!(stops[1].color, Rgb(128, 128, 128), "the colour that was there");
        assert_eq!(move_stop(&mut stops, 0, 80.0), 1, "past the middle one");
        assert_eq!(move_stop(&mut stops, 9, 80.0), 9);
        assert_eq!(move_stop(&mut stops, 0, f32::NAN), 0);
        while add_stop(&mut stops, 10.0).is_some() {}
        assert_eq!(stops.len(), MAX_STOPS);
        assert!(stops.windows(2).all(|w| w[0].pos <= w[1].pos));
        assert_eq!(sample(&[], 5.0), (Rgb::BLACK, 0.0));
    }

    #[test]
    fn the_pane_edits_type_stops_and_a_drag_is_one_step() {
        let mut a = with_shape();
        apply(&mut a, &evenly(&[Rgb::BLACK, Rgb::WHITE], GradientKind::Linear { angle: 0.0, scaled: false }));
        a.run("view.objectPane", json!({"value": true})).unwrap();
        let mut h = harness(a);
        h.get_by_role_and_label(egui::accesskit::Role::DisclosureTriangle, "Shape Styles").click();
        h.run_steps(30);
        h.get_by_label("Remove Stop");
        h.get_all_by_label("Add Stop").last().unwrap().click();
        h.run_steps(4);
        assert_eq!(gradient(h.state()).unwrap().stops.len(), 3);
        // Drag the middle stop a fifth of the bar to the right.
        let from = h.get_by_label("Gradient stop 2").rect().center();
        let step = (h.get_by_label("Gradient stop 3").rect().center().x - h.get_by_label("Gradient stop 1").rect().center().x) / 5.0;
        let undo = |h: &H| h.state().session.undo_depth();
        let before = undo(&h);
        h.drag_at(from);
        h.run_steps(2);
        for i in 1..=5 {
            h.hover_at(from + vec2(step * i as f32 / 5.0, 0.0));
            h.run_steps(1);
        }
        assert_eq!(undo(&h), before, "nothing is written during the drag");
        h.drop_at(from + vec2(step, 0.0));
        h.run_steps(4);
        let pos = gradient(h.state()).unwrap().stops[1].pos;
        assert!((pos - 70.0).abs() < 2.0, "{pos}");
        assert_eq!(undo(&h), before + 1);
        h.get_by_label("Remove Stop").click();
        h.run_steps(4);
        assert_eq!(gradient(h.state()).unwrap().stops.len(), 2);
    }
}
