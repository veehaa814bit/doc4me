//! Layout, Picture Format and Shape Format › Position: where on the page the selected object stands,
//! with the text around it.

use egui::{Rect, Sense, Stroke, Ui, pos2, vec2};
use serde_json::json;

use crate::WordApp;
use crate::theme::Tokens;

/// The places offered, as they lie on the page: name, `arrange.position` preset, and how much of the
/// free width and height goes before the object.
const PLACES: [[(&str, &str, f32, f32); 3]; 3] = [
    [("Top Left", "topLeft", 0.0, 0.0), ("Top Center", "topCenter", 0.5, 0.0), ("Top Right", "topRight", 1.0, 0.0)],
    [("Middle Left", "middleLeft", 0.0, 0.5), ("Middle Center", "middleCenter", 0.5, 0.5), ("Middle Right", "middleRight", 1.0, 0.5)],
    [("Bottom Left", "bottomLeft", 0.0, 1.0), ("Bottom Center", "bottomCenter", 0.5, 1.0), ("Bottom Right", "bottomRight", 1.0, 1.0)],
];

/// The ribbon's Position button.
pub(crate) fn button(ui: &mut Ui, app: &mut WordApp) {
    crate::widgets::menu_button(ui, app, "position", Some("Position"), "Position", true, "arrange.position", menu);
}

fn menu(ui: &mut Ui, app: &mut WordApp) {
    let inline = doc4me_engine::cmd::objects::selected_or_text_box(&app.session)
        .is_some_and(|(_, o)| o.frame().is_some_and(|(_, _, f)| f.wrap == doc4me_doc::para::Wrap::Inline));
    crate::ribbon::mi_check(ui, app, "In Line with Text", inline, "arrange.wrap", json!({"wrap": "inline"}));
    ui.separator();
    ui.label(egui::RichText::new(tl!("With Text Wrapping")).small().weak());
    for row in PLACES {
        ui.horizontal(|ui| {
            for (name, preset, across, down) in row {
                if tile(ui, name, across, down) {
                    crate::widgets::run_from_ribbon(app, "arrange.position", json!({"preset": preset}));
                    ui.close();
                }
            }
        });
    }
    ui.separator();
    crate::ribbon::mi(ui, app, "More Layout Options…", "ui.dialog", json!({"name": "objectLayout"}));
}

/// A page with lines of text around the object's place. True when it was picked.
fn tile(ui: &mut Ui, name: &str, across: f32, down: f32) -> bool {
    let t = Tokens::get(ui.ctx());
    let (r, resp) = ui.allocate_exact_size(vec2(56.0, 64.0), Sense::click());
    crate::widgets::name_button(&resp, tl!(name));
    if resp.hovered() || resp.has_focus() {
        ui.painter().rect_filled(r, 3.0, t.hover);
    }
    let page = Rect::from_center_size(r.center(), vec2(40.0, 52.0));
    ui.painter().rect(page, 0.0, egui::Color32::WHITE, Stroke::new(1.0, t.border_strong), egui::StrokeKind::Inside);
    let text = page.shrink(5.0);
    let object = Rect::from_min_size(text.min + (text.size() - vec2(12.0, 12.0)) * vec2(across, down), vec2(12.0, 12.0));
    let line = Stroke::new(1.0, egui::Color32::from_gray(170));
    let mut y = text.min.y + 1.0;
    while y < text.max.y {
        if y > object.min.y - 1.5 && y < object.max.y + 1.5 {
            // The text goes past the object on both sides.
            for (from, to) in [(text.min.x, object.min.x - 2.0), (object.max.x + 2.0, text.max.x)] {
                if to - from > 1.0 {
                    ui.painter().line_segment([pos2(from, y), pos2(to, y)], line);
                }
            }
        } else {
            ui.painter().line_segment([pos2(text.min.x, y), pos2(text.max.x, y)], line);
        }
        y += 4.0;
    }
    ui.painter().rect_filled(object, 0.0, t.accent);
    resp.on_hover_text(tl!(name)).clicked()
}
