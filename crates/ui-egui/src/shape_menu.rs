//! Insert › Shapes: the shapes and connectors as tiles showing what each one draws, and the
//! drawing canvas.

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
    crate::ribbon::mi_icon(ui, app, "canvas", "New Drawing Canvas", "insert.canvas", json!({}));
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
    let t = Tokens::get(ui.ctx());
    let (rect, resp) = ui.allocate_exact_size(TILE, Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), &item.name));
    if resp.hovered() || resp.has_focus() {
        ui.painter().rect_filled(rect, 3.0, t.hover);
    }
    if resp.has_focus() {
        ui.painter().rect_stroke(rect, 3.0, egui::Stroke::new(1.0, t.accent), egui::StrokeKind::Inside);
    }
    let (line, accent) = if ui.is_enabled() { (t.icon, t.accent) } else { (t.text_disabled, t.text_disabled) };
    let at = Rect::from_center_size(rect.center(), vec2(20.0, 20.0));
    crate::icons::paint(ui.painter(), at, &format!("shape.{}", item.icon), line, accent);
    resp.on_hover_text(&item.name)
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

    /// No two tiles share a name or a picture.
    #[test]
    fn every_tile_is_its_own() {
        let items: Vec<Item> = shapes().into_iter().chain(connectors()).collect();
        for (i, item) in items.iter().enumerate() {
            assert!(!items.iter().skip(i + 1).any(|other| other.icon == item.icon || other.name == item.name), "{}", item.name);
        }
    }
}
