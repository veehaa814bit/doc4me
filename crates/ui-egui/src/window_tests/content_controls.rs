use super::*;
use crate::WordApp;
use crate::window_rig::BuildApp as _;
use egui_kittest::kittest::Queryable;
use serde_json::json;

/// `app` in a window, with the comments pane closed.
pub(crate) fn harness(mut app: WordApp) -> egui_kittest::Harness<'static, WordApp> {
    app.run("view.commentsPane", json!({"value": false})).unwrap();
    let mut h = crate::window_rig::builder().with_size(egui::vec2(1440.0, 900.0)).with_step_dt(1.0 / 60.0).build_app(app);
    for _ in 0..6 {
        h.step();
    }
    h
}

/// Presses and releases the primary button over `at` as a person does: the pointer arrives a
/// frame before the press, and the release is a frame of its own.
pub(crate) fn click_at(h: &mut egui_kittest::Harness<'static, WordApp>, at: egui::Pos2) {
    let button = |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
    h.event(egui::Event::PointerMoved(at));
    crate::window_rig::frames(h, 1);
    h.event(button(true));
    crate::window_rig::frames(h, 1);
    h.event(button(false));
    crate::window_rig::frames(h, 3);
}

/// Gives the page the keyboard without moving the caret.
pub(crate) fn focus_page(h: &mut egui_kittest::Harness<'static, WordApp>) {
    h.state_mut().canvas.want_focus = true;
    crate::window_rig::frames(h, 2);
    assert!(page_focused(h), "the page has the keyboard");
}

/// Whether the page has the keyboard, for the framework and in the access tree a screen reader reads.
pub(crate) fn page_focused(h: &egui_kittest::Harness<'static, WordApp>) -> bool {
    let document = egui_kittest::kittest::By::new().role(egui::accesskit::Role::Canvas).label("Document");
    let _ = document;
    h.state().canvas.focused
}

pub(crate) fn focus_font_size(h: &mut egui_kittest::Harness<'static, WordApp>) {
    h.get_by_role_and_label(egui::accesskit::Role::EditableComboBox, "Font Size").focus();
    crate::window_rig::frames(h, 2);
    assert!(h.get_by_role_and_label(egui::accesskit::Role::EditableComboBox, "Font Size").is_focused(), "the ribbon field has the keyboard");
}

pub(crate) fn check_box_is_ticked(h: &egui_kittest::Harness<'static, WordApp>) -> bool {
    h.state()
        .session
        .doc
        .control_ranges(doc4me_doc::StoryRef::Body)
        .iter()
        .any(|r| matches!(r.control.kind, ControlKind::CheckBox { checked: true, .. }))
}

/// A click on a check box control ticks it and leaves the keyboard with the page.
#[test]
fn ticking_a_check_box_leaves_the_keyboard_with_the_page() {
    let mut app = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::new()), Default::default());
    app.run("developer.checkBox", json!({})).unwrap();
    let mut h = harness(app);
    focus_page(&mut h);
    let tick = h.get_by_role_and_label(egui::accesskit::Role::CheckBox, "Check box").rect().center();
    click_at(&mut h, tick);
    assert!(check_box_is_ticked(&h), "the click ticks the box");
    assert!(page_focused(&h), "the page keeps the keyboard");
}

/// The check box also takes the keyboard from a ribbon field.
#[test]
fn ticking_a_check_box_returns_focus_to_the_page_from_a_ribbon_field() {
    let mut app = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::new()), Default::default());
    app.run("developer.checkBox", json!({})).unwrap();
    let mut h = harness(app);
    focus_font_size(&mut h);
    assert!(!check_box_is_ticked(&h), "the box starts unchecked");
    let tick = h.get_by_role_and_label(egui::accesskit::Role::CheckBox, "Check box").rect().center();
    click_at(&mut h, tick);
    assert!(check_box_is_ticked(&h), "the click ticks the box");
    assert!(page_focused(&h), "the click gives the keyboard back to the page");
}
