//! Insert › Shapes: the shapes and connectors as tiles showing what each one draws, and the
//! drawing canvas.

use craft_drawingml::preset::{CATALOG, Category};
use doc4me_doc::para::ShapeKind;
use doc4me_doc::preset::PresetId;
use egui::{Rect, Sense, Ui, vec2};
use serde_json::{Value, json};

use crate::WordApp;
use crate::theme::Tokens;

/// Tiles in a row.
const PER_ROW: usize = 6;
const TILE: egui::Vec2 = vec2(34.0, 30.0);

/// One shape the menu offers.
struct Item {
    /// In the interface's language.
    name: String,
    /// The icon that draws it, without `shape.`.
    icon: &'static str,
    params: Value,
}

/// The shapes a click draws, by their English names and kinds.
const SHAPES: [(&str, &str); 10] = [
    ("Rectangle", "rectangle"),
    ("Rounded Rectangle", "roundedRectangle"),
    ("Oval", "ellipse"),
    ("Triangle", "triangle"),
    ("Diamond", "diamond"),
    ("Line", "line"),
    ("Arrow", "arrow"),
    ("Star", "star"),
    ("Heart", "heart"),
    ("Frame", "frame"),
];

/// Connectors glue their ends to shapes when these are dragged there (`shape.connect`): name, kind,
/// arrow, icon.
const CONNECTORS: [(&str, &str, &str, &str); 6] = [
    ("Straight Connector", "straightConnector", "none", "straightConnector"),
    ("Straight Arrow Connector", "straightConnector", "end", "straightArrowConnector"),
    ("Elbow Connector", "elbowConnector", "none", "elbowConnector"),
    ("Elbow Arrow Connector", "elbowConnector", "end", "elbowArrowConnector"),
    ("Curved Connector", "curvedConnector", "none", "curvedConnector"),
    ("Curved Arrow Connector", "curvedConnector", "end", "curvedArrowConnector"),
];

fn shapes() -> Vec<Item> {
    let named = SHAPES.iter().map(|(name, kind)| (tl!(name).to_string(), *kind));
    let all = named.chain(crate::ribbon::more_shapes());
    all.map(|(name, kind)| Item { name, icon: kind, params: json!({"kind": kind}) }).collect()
}

fn connectors() -> Vec<Item> {
    let item = |&(name, kind, arrow, icon): &(&str, &str, &str, &'static str)| Item {
        name: tl!(name).to_string(),
        icon,
        params: json!({"kind": kind, "arrow": arrow}),
    };
    CONNECTORS.iter().map(item).collect()
}

/// The menu's contents. A click inserts the shape and closes the menu.
pub(crate) fn show(ui: &mut Ui, app: &mut WordApp) {
    grid(ui, app, &shapes());
    ui.separator();
    grid(ui, app, &connectors());
    ui.separator();
    for (title, category) in standard_groups() {
        crate::ribbon_keys::sub_menu(ui, format!("{title}…"), |ui| standard_grid(ui, app, category));
    }
    ui.separator();
    crate::ribbon::mi_icon(ui, app, "canvas", "New Drawing Canvas", "insert.canvas", json!({}));
}

/// The standard shapes the tiles above don't offer, by group: each group's name and its place in
/// the shared catalogue.
fn standard_groups() -> [(&'static str, Category); 7] {
    [
        (tl!("Rectangle"), Category::Rectangles),
        (tl!("Basic"), Category::BasicShapes),
        (tl!("Arrows"), Category::BlockArrows),
        (tl!("Equation"), Category::EquationShapes),
        (tl!("Flowchart"), Category::Flowchart),
        (tl!("Star"), Category::StarsAndBanners),
        (tl!("Balloons"), Category::Callouts),
    ]
}

/// The shapes of a group that have no tile of their own in the menu.
fn standard_shapes(category: Category) -> impl Iterator<Item = PresetId> {
    CATALOG.iter().filter(move |i| i.category == category).filter_map(|i| match ShapeKind::from_preset(i.name) {
        Some(ShapeKind::Preset(id)) => Some(id),
        _ => None,
    })
}

/// A standard shape's name: in the interface's language where it has one, else in English.
fn standard_name(id: PresetId) -> &'static str {
    crate::i18n::partial(id.label()).unwrap_or(id.label())
}

fn standard_grid(ui: &mut Ui, app: &mut WordApp, category: Category) {
    let enabled = crate::widgets::enabled(app, "insert.shape");
    let shapes: Vec<PresetId> = standard_shapes(category).collect();
    for row in shapes.chunks(PER_ROW) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            for id in row {
                let draw = |p: &egui::Painter, at: Rect, line: egui::Color32| paint_standard(p, at, *id, line);
                if ui.add_enabled_ui(enabled, |ui| tile_with(ui, standard_name(*id), draw)).inner.clicked() {
                    crate::widgets::run_from_ribbon(app, "insert.shape", json!({"kind": id.name()}));
                    ui.close();
                }
            }
        });
    }
}

/// Draws the outline of a standard shape in `at`.
fn paint_standard(p: &egui::Painter, at: Rect, id: PresetId, line: egui::Color32) {
    // Drawn larger and shrunk, so callouts and braces keep their proportions.
    let (size, mut lines) = (72.0, Vec::<Vec<egui::Pos2>>::new());
    for face in id.faces(size, size, &[]).iter().filter(|f| f.stroke || f.fill) {
        kurbo::flatten(face.path.iter(), 0.5, |el| match el {
            kurbo::PathEl::MoveTo(q) => lines.push(vec![egui::pos2(q.x as f32, q.y as f32)]),
            kurbo::PathEl::LineTo(q) => {
                if let Some(l) = lines.last_mut() {
                    l.push(egui::pos2(q.x as f32, q.y as f32));
                }
            }
            kurbo::PathEl::ClosePath => {
                if let Some(l) = lines.last_mut()
                    && let Some(first) = l.first().copied()
                {
                    l.push(first);
                }
            }
            _ => {}
        });
    }
    // All of it fits, whatever reaches outside the shape's box.
    let bounds = Rect::from_points(&lines.concat());
    let scale = (at.width() / bounds.width().max(1.0)).min(at.height() / bounds.height().max(1.0));
    for l in lines {
        let pts = l.into_iter().map(|q| at.center() + (q - bounds.center()) * scale).collect();
        p.add(egui::Shape::line(pts, egui::Stroke::new(1.2, line)));
    }
}

fn grid(ui: &mut Ui, app: &mut WordApp, items: &[Item]) {
    let enabled = crate::widgets::enabled(app, "insert.shape");
    for row in items.chunks(PER_ROW) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            for item in row {
                if ui.add_enabled_ui(enabled, |ui| tile(ui, item)).inner.clicked() {
                    crate::widgets::run_from_ribbon(app, "insert.shape", item.params.clone());
                    ui.close();
                }
            }
        });
    }
}

fn tile(ui: &mut Ui, item: &Item) -> egui::Response {
    let accent = if ui.is_enabled() { Tokens::get(ui.ctx()).accent } else { Tokens::get(ui.ctx()).text_disabled };
    tile_with(ui, &item.name, |p, at, line| crate::icons::paint(p, at, &format!("shape.{}", item.icon), line, accent))
}

/// A tile called `name`; `draw` draws its picture in a box, in a line colour.
fn tile_with(ui: &mut Ui, name: &str, draw: impl Fn(&egui::Painter, Rect, egui::Color32)) -> egui::Response {
    let t = Tokens::get(ui.ctx());
    let (rect, resp) = ui.allocate_exact_size(TILE, Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), name));
    if resp.hovered() || resp.has_focus() {
        ui.painter().rect_filled(rect, 3.0, t.hover);
    }
    if resp.has_focus() {
        ui.painter().rect_stroke(rect, 3.0, egui::Stroke::new(1.0, t.accent), egui::StrokeKind::Inside);
    }
    let line = if ui.is_enabled() { t.icon } else { t.text_disabled };
    let at = Rect::from_center_size(rect.center(), vec2(20.0, 20.0));
    draw(ui.painter(), at, line);
    resp.on_hover_text(name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::kittest::Queryable as _;

    /// The shapes are tiles side by side, and each inserts its own kind as one undoable step.
    #[test]
    fn every_tile_inserts_its_own_shape() {
        for item in shapes().into_iter().chain(connectors()) {
            let session = doc4me_engine::Session::new(doc4me_doc::Document::from_text("Lanterns"));
            let app = WordApp::new(session, crate::Services::default());
            let mut h = egui_kittest::Harness::builder().with_size(vec2(400.0, 300.0)).build_ui_state(|ui, app: &mut WordApp| show(ui, app), app);
            h.step();
            let before = (serde_json::to_string(&h.state().session.doc).unwrap(), h.state().session.undo_depth());
            let rect = |h: &egui_kittest::Harness<'_, WordApp>, name: &str| h.get_by_label(name).rect();
            let (first, second) = (rect(&h, "Rectangle"), rect(&h, "Rounded Rectangle"));
            assert!(first.top() == second.top() && first.right() <= second.left() && first.width() >= 24.0 && first.height() >= 24.0);
            h.get_by_label(&item.name).click();
            h.step();
            h.step();
            assert_eq!(h.state().session.undo_depth(), before.1 + 1, "{}", item.name);
            let doc = serde_json::to_string(&h.state().session.doc).unwrap();
            let kind = item.params["kind"].as_str().unwrap();
            assert!(doc.contains(&format!("\"{kind}\"")), "{} inserts {kind}", item.name);
            h.state_mut().run("edit.undo", json!({})).unwrap();
            assert_eq!(serde_json::to_string(&h.state().session.doc).unwrap(), before.0, "{}", item.name);
        }
    }

    /// Every other standard shape is in a group of its own kind, once, and goes in as itself.
    #[test]
    fn the_groups_offer_every_other_standard_shape() {
        let all: Vec<PresetId> = standard_groups().into_iter().flat_map(|(_, c)| standard_shapes(c)).collect();
        assert!(all.len() > 140, "{}", all.len());
        let mut s = doc4me_engine::Session::new(doc4me_doc::Document::new());
        for id in &all {
            assert_eq!(all.iter().filter(|x| *x == id).count(), 1, "{}", id.name());
            s.run("insert.shape", &json!({"kind": id.name()})).unwrap();
            assert!(serde_json::to_string(&s.doc).unwrap().contains(&format!("\"preset\":\"{}\"", id.name())), "{}", id.name());
            s.run("edit.undo", &json!({})).unwrap();
        }
        let session = doc4me_engine::Session::new(doc4me_doc::Document::from_text("Lanterns"));
        let app = WordApp::new(session, crate::Services::default());
        let mut h = egui_kittest::Harness::builder()
            .with_size(vec2(400.0, 400.0))
            .build_ui_state(|ui, app: &mut WordApp| standard_grid(ui, app, Category::Flowchart), app);
        h.step();
        h.get_by_label("Flowchart: Decision").click();
        h.step();
        h.step();
        assert!(serde_json::to_string(&h.state().session.doc).unwrap().contains("flowChartDecision"));
    }

    /// No two tiles share a name or a picture.
    #[test]
    fn every_tile_is_its_own() {
        let items: Vec<Item> = shapes().into_iter().chain(connectors()).collect();
        for (i, item) in items.iter().enumerate() {
            assert!(!items.iter().skip(i + 1).any(|other| other.icon == item.icon || other.name == item.name), "{}", item.name);
        }
    }
}
