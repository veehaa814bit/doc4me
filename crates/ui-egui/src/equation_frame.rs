//! The frame around the equation being edited: its outline, a grip at its top left, the shading of
//! the argument the caret is in, and the options button at its right edge, which opens the
//! equation menu a right-click opens. (Behaviour from WordCraft; drawn here.)

use egui::{Painter, Rect, Sense, Shape, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};

use crate::WordApp;
use crate::theme::Tokens;

/// Screen sizes, the same at every zoom: how far the outline stands off the equation, the options
/// button's width, and the grip.
const PAD: f32 = 2.0;
const BUTTON: f32 = 14.0;
const GRIP: Vec2 = vec2(8.0, 16.0);

/// The frame's parts on screen.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Frame {
    outline: Rect,
    grip: Rect,
    button: Rect,
}

/// Lays the frame out around the equation at `eq`.
fn frame(eq: Rect) -> Frame {
    let r = eq.expand(PAD);
    let outline = Rect::from_min_max(r.min, pos2(r.max.x + BUTTON, r.max.y));
    Frame { outline, grip: Rect::from_center_size(outline.left_top(), GRIP), button: Rect::from_min_max(pos2(r.max.x, r.min.y), outline.max) }
}

/// Draws the frame around the equation at `eq`, with the caret's `argument` shaded.
pub(crate) fn show(app: &mut WordApp, ui: &Ui, painter: &Painter, eq: Rect, argument: Option<Rect>) {
    let t = Tokens::get(ui.ctx());
    let Frame { outline, grip, button } = frame(eq);
    if !outline.is_finite() || !outline.expand2(GRIP).intersects(painter.clip_rect()) {
        return;
    }
    app.canvas.equation_parts = Some([grip, button]);
    // A press on the grip stays in the equation.
    let held = ui.interact(grip, ui.scope_id().with("equation_grip"), Sense::click()).on_hover_cursor(egui::CursorIcon::Default);
    crate::widgets::name_button(&held, tl!("Equation"));
    let label = tl!("Equation Options");
    let r = ui
        .interact(button, ui.scope_id().with("equation_options"), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(label);
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    if r.clicked() || r.secondary_clicked() {
        app.canvas.equation_menu = Some((button.left_bottom(), false));
        app.canvas.want_focus = true;
    }
    // Over the equation, so translucent.
    if let Some(a) = argument {
        painter.rect_filled(a, 0.0, t.accent.gamma_multiply(0.18));
    }
    // The page is light paper in every theme.
    let line = Stroke::new(1.0, t.accent);
    painter.rect_filled(button, 0.0, t.accent.gamma_multiply(if r.hovered() { 0.35 } else { 0.18 }));
    let c = button.center();
    painter.add(Shape::convex_polygon(vec![pos2(c.x - 3.5, c.y - 2.0), pos2(c.x + 3.5, c.y - 2.0), pos2(c.x, c.y + 2.5)], t.accent, Stroke::NONE));
    painter.rect_stroke(outline, 1.0, line, StrokeKind::Middle);
    painter.rect(grip, 1.0, egui::Color32::WHITE, line, StrokeKind::Middle);
    for k in 1..=3_u8 {
        painter.circle_filled(pos2(grip.center().x, grip.min.y + grip.height() * f32::from(k) / 4.0), 1.0, t.accent);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable;
    use serde_json::json;

    #[test]
    fn the_button_is_beside_the_equation_not_over_it() {
        let eq = Rect::from_min_size(pos2(100.0, 50.0), vec2(60.0, 20.0));
        let f = frame(eq);
        assert!(f.outline.contains_rect(eq) && f.outline.contains_rect(f.button));
        assert!(f.button.min.x >= eq.max.x);
        assert_eq!(f.grip.center(), f.outline.left_top());
    }

    /// Editing an equation shows its options button; a click opens the equation menu and stays in
    /// the equation. Leaving the equation takes the frame away.
    #[test]
    fn the_options_button_opens_the_equation_menu() {
        let mut a = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::new()), crate::Services::default());
        a.canvas.want_focus = true;
        a.run("insert.equation", json!({"text": "x/2"})).unwrap();
        let at = a.session.doc.start_of(doc4me_doc::StoryRef::Body);
        a.session.sel = doc4me_engine::Selection::caret(at);
        a.run("equation.edit", json!({})).unwrap();
        let mut h = Harness::builder().with_size(egui::vec2(1440.0, 900.0)).build_ui_state(
            |ui, app: &mut WordApp| {
                let ctx = ui.ctx().clone();
                app.logic(&ctx);
                app.ui(ui);
            },
            a,
        );
        h.run_steps(5);
        assert!(h.state().session.math.is_some(), "editing the equation");
        let menu = |h: &Harness<'_, WordApp>| h.query_by_label("Change to Inline").or_else(|| h.query_by_label("Change to Display")).is_some();
        assert!(!menu(&h));
        h.get_by_label("Equation Options").click();
        h.run_steps(5);
        assert!(h.state().session.math.is_some(), "still in the equation");
        assert!(menu(&h), "the equation menu is open");
        // A press on the grip closes the menu and stays in the equation too.
        let grip = h.state().canvas.equation_parts.expect("the frame is drawn")[0].center();
        for pressed in [true, false] {
            h.event(egui::Event::PointerMoved(grip));
            h.event(egui::Event::PointerButton { pos: grip, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() });
            h.run_steps(2);
        }
        assert!(h.state().session.math.is_some() && !menu(&h));
        h.state_mut().run("equation.exit", json!({})).unwrap();
        h.run_steps(3);
        assert!(h.query_by_label("Equation Options").is_none());
    }
}
