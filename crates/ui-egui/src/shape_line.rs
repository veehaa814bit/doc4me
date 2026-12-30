//! The outline of the selected shapes, text box or drawing canvas: the dashes and line ends of the
//! Shape Outline menus, and the Line section of the Shape pane. The choices show the line they
//! make, and what every selected shape has is marked.

use doc4me_doc::connector::{LineCap, LineDash};
use doc4me_doc::para::InlineObject;
use egui::Ui;
use serde_json::{Value, json};

use crate::WordApp;
use crate::line_looks::{Item, Look};
use crate::widgets::SteadyPick as _;

/// Every dash: its name, its command name and its look.
const DASHES: [(&str, &str, Look); 11] = [
    ("Solid", "solid", Look::Solid),
    ("Dot", "wideDot", Look::WideDot),
    ("Square Dot", "dot", Look::SquareDot),
    ("Dash", "mediumDash", Look::Dashed),
    ("Dash Dot", "dashDot", Look::DashDot),
    ("Long Dash", "longDash", Look::LongDash),
    ("Long Dash Dot", "longDashDot", Look::LongDashDot),
    ("Long Dash Dot Dot", "longDashDotDot", Look::LongDashDotDot),
    ("System Dash", "dash", Look::ShortDash),
    ("System Dash Dot", "systemDashDot", Look::ShortDashDot),
    ("System Dash Dot Dot", "systemDashDotDot", Look::ShortDashDotDot),
];

const CAPS: [(&str, &str); 3] = [("Flat", "flat"), ("Round", "rnd"), ("Square", "sq")];

/// What the selected shapes' outlines have in common.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Line {
    /// Whether they have an outline (`None`: some do).
    pub on: Option<bool>,
    /// Of the first one with an outline.
    pub width: f32,
    /// None when they differ, or there is only a drawing canvas, whose border is always solid.
    pub dash: Option<LineDash>,
    pub cap: Option<LineCap>,
    pub transparency: Option<f32>,
    /// Whether a shape is among them, and not drawing canvases alone.
    pub shapes: bool,
}

/// `Some` of what every item is, when they are all the same.
fn same<T: PartialEq>(mut items: impl Iterator<Item = T>) -> Option<T> {
    let first = items.next()?;
    items.all(|i| i == first).then_some(first)
}

/// The outline of the shapes Shape Outline changes; `None` with none selected.
pub(crate) fn current(app: &WordApp) -> Option<Line> {
    let objects = doc4me_engine::cmd::objects::styled_shapes(&app.session);
    let outline = |o: &InlineObject| match o {
        InlineObject::Shape { stroke, stroke_width, .. } => (stroke.is_some(), *stroke_width),
        o => o.canvas_style().map_or((false, 0.0), |c| (c.stroke.is_some(), c.stroke_width)),
    };
    let first = outline(objects.first()?);
    let extras = || objects.iter().filter_map(|o| if let InlineObject::Shape { extra, .. } = o { Some(extra) } else { None });
    Some(Line {
        on: same(objects.iter().map(|o| outline(o).0)),
        width: objects.iter().map(outline).find(|(on, _)| *on).unwrap_or(first).1,
        dash: same(extras().map(|e| e.dash.clone())),
        cap: same(extras().map(|e| e.cap)),
        transparency: same(extras().map(|e| e.line_transparency)),
        shapes: extras().next().is_some(),
    })
}

fn dash_name(dash: &LineDash) -> Option<&'static str> {
    DASHES.iter().map(|d| d.1).find(|name| LineDash::from_name(name).as_ref() == Some(dash))
}

fn outline(app: &mut WordApp, change: Value) {
    if let Err(error) = app.run("shape.outline", change) {
        app.status(error);
    }
}

/// The dashes as menu rows, each with the line it makes and the shape's own ticked.
pub(crate) fn dash_menu(ui: &mut Ui, app: &mut WordApp) {
    let now = current(app).and_then(|l| l.dash);
    let now = now.as_ref().and_then(dash_name);
    for (label, dash, look) in DASHES {
        let tick = if now == Some(dash) { " ✓" } else { "" };
        crate::ribbon::mi_line(ui, app, &format!("{}{tick}", tl!(label)), look, "shape.outline", json!({"dash": dash}));
    }
}

/// The ends of the line and of its dashes as menu rows, the shape's own ticked.
pub(crate) fn cap_menu(ui: &mut Ui, app: &mut WordApp) {
    let now = current(app).and_then(|l| l.cap);
    for (label, cap) in CAPS {
        let tick = if now == Some(LineCap::from_ooxml(cap)) { " ✓" } else { "" };
        crate::ribbon::mi_text(ui, app, &format!("{}{tick}", tl!(label)), "shape.outline", json!({"cap": cap}));
    }
}

/// A named number box in a grid row; what it was set to once that is settled.
fn number(app: &mut WordApp, ui: &mut Ui, label: &str, value: f32, range: std::ops::RangeInclusive<f32>, suffix: &str) -> Option<f32> {
    let name = ui.label(tl!(label));
    let mut new = value;
    let field = ui
        .add(
            egui::DragValue::new(&mut new)
                .range(range)
                .speed(0.25)
                .clamp_existing_to_range(false)
                .update_while_editing(false)
                .max_decimals(2)
                .suffix(suffix),
        )
        .labelled_by(name.id);
    crate::widgets::name_field(&field, tl!(label));
    ui.end_row();
    crate::widgets::scrubbed(app, &field, (new - value).abs() > 1e-4).then_some(new)
}

/// The Line section of the Shape pane: whether there is an outline, and its width, transparency,
/// dashes and ends while there is.
pub(crate) fn section(app: &mut WordApp, ui: &mut Ui) {
    let Some(line) = current(app) else { return };
    ui.horizontal_wrapped(|ui| {
        for (label, on) in [("No line", false), ("Solid line", true)] {
            if ui.radio(line.on == Some(on), tl!(label)).clicked() && line.on != Some(on) {
                let change = if on {
                    // Black unless the document has its theme's first accent.
                    let color = app.session.doc.settings.theme_colors.get(4).copied().unwrap_or(doc4me_doc::Rgb::BLACK);
                    json!({"color": color.hex(), "width": if line.width > 0.0 { line.width } else { 0.75 }})
                } else {
                    json!({"color": null})
                };
                outline(app, change);
            }
        }
    });
    if line.on == Some(false) {
        return;
    }
    crate::rtl::Grid::new("shape_line").num_columns(2).show(ui, |ui| {
        let points = crate::options::suffix(doc4me_geom::Unit::Points);
        if let Some(width) = number(app, ui, "Line width", line.width, 0.25..=72.0, &points) {
            outline(app, json!({"width": width}));
        }
        if !line.shapes {
            return;
        }
        if let Some(percent) = number(app, ui, "Transparency", line.transparency.unwrap_or(0.0), 0.0..=100.0, "%") {
            outline(app, json!({"transparency": percent}));
        }
        let name = ui.label(tl!("Dash type"));
        let items: Vec<Item<&str>> = DASHES.iter().map(|(label, dash, look)| Item::new(*dash, Some(*look), tl!(*label))).collect();
        let (field, picked) =
            crate::line_looks::combo(ui, egui::Id::unique("shape_line_dash"), 150.0, line.dash.as_ref().and_then(dash_name), &items);
        crate::widgets::name_field(&field.labelled_by(name.id), tl!("Dash type"));
        ui.end_row();
        if let Some(dash) = picked {
            outline(app, json!({"dash": dash}));
        }
        let name = ui.label(tl!("Cap type"));
        let now = CAPS.iter().find(|c| line.cap == Some(LineCap::from_ooxml(c.1)));
        let field = egui::ComboBox::from_id_salt("shape_line_cap").width(150.0).selected_text(now.map_or("", |c| tl!(c.0))).show_ui(
            ui,
            crate::rtl::inside(|ui| {
                for (label, cap) in CAPS {
                    if ui.pick_label(now.is_some_and(|c| c.1 == cap), tl!(label)).clicked() {
                        outline(app, json!({"cap": cap}));
                    }
                }
            }),
        );
        crate::widgets::name_field(&field.response.labelled_by(name.id), tl!("Cap type"));
        ui.end_row();
    });
}

#[cfg(test)]
#[path = "window_tests/shape_line.rs"]
mod window_shape_line;
