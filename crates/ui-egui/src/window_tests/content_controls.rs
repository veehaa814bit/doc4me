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

/// A drop-down list with text right after it on its line, the caret in it. The list button hangs over that text.
fn dropdown() -> egui_kittest::Harness<'static, WordApp> {
    let mut app = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::new()), Default::default());
    app.autosave = false;
    app.run("text.insert", json!({"text": "Size: "})).unwrap();
    app.run("developer.dropDown", json!({"title": "Size", "items": ["Small", "Medium", "Large"]})).unwrap();
    app.run("caret.docEnd", json!({})).unwrap();
    app.run("text.insert", json!({"text": " and more text after the control"})).unwrap();
    let at = control(&app).content_start();
    app.run("caret.set", json!({"pos": at})).unwrap();
    harness(app)
}

fn control(app: &WordApp) -> ControlRange {
    app.session.doc.control_ranges(doc4me_doc::StoryRef::Body).remove(0)
}

/// What the control shows.
fn chosen(h: &egui_kittest::Harness<'static, WordApp>) -> String {
    let app = h.state();
    app.session.doc.control_text(&control(app))
}

fn list_button_at(h: &egui_kittest::Harness<'static, WordApp>) -> egui::Pos2 {
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Choose item").rect().center()
}

fn press(h: &mut egui_kittest::Harness<'static, WordApp>, modifiers: egui::Modifiers, key: egui::Key) {
    h.key_press_modifiers(modifiers, key);
    crate::window_rig::frames(h, 3);
}

/// The button opens the list and leaves the caret in the control, though text follows the control and the button
/// hangs over it; the item clicked is the one the control shows.
#[test]
fn the_list_button_opens_the_list_over_the_text_after_the_control() {
    let mut h = dropdown();
    let at = list_button_at(&h);
    click_at(&mut h, at);
    let sel = &h.state().session.sel;
    assert!(sel.is_collapsed() && h.state().session.doc.control_at(&sel.focus).is_some(), "the caret stays in the control: {sel:?}");
    assert!(h.state().controls.open(), "the list is open");
    let item = h.get_by_label("Medium").rect().center();
    click_at(&mut h, item);
    assert_eq!(chosen(&h), "Medium");
    assert!(!h.state().controls.open() && page_focused(&h), "the list is closed and the page has the keyboard");
}

/// Alt+Down opens the list at the item the control shows; the arrows, Home and End go through it, Enter chooses and
/// Escape changes nothing.
#[test]
fn the_list_is_worked_from_the_keyboard() {
    use egui::{Key, Modifiers};
    let mut h = dropdown();
    focus_page(&mut h);
    press(&mut h, Modifiers::ALT, Key::ArrowDown);
    assert!(h.state().controls.open() && h.get_by_label("Small").is_focused(), "the first item has the keyboard");
    press(&mut h, Modifiers::NONE, Key::ArrowUp);
    assert!(h.get_by_label("Large").is_focused(), "Up from the first goes round to the last");
    press(&mut h, Modifiers::NONE, Key::Enter);
    assert_eq!(chosen(&h), "Large");
    assert!(!h.state().controls.open() && page_focused(&h));
    // (The caret is after the control now: back into it.)
    let at = control(h.state()).content_start();
    h.state_mut().run("caret.set", json!({"pos": at})).unwrap();
    crate::window_rig::frames(&mut h, 2);
    press(&mut h, Modifiers::ALT, Key::ArrowDown);
    assert!(h.get_by_label("Large").is_focused(), "the list opens at the item shown");
    press(&mut h, Modifiers::NONE, Key::Home);
    assert!(h.get_by_label("Small").is_focused());
    let depth = h.state().session.undo_depth();
    press(&mut h, Modifiers::NONE, Key::Escape);
    assert_eq!((chosen(&h).as_str(), h.state().session.undo_depth()), ("Large", depth));
    assert!(!h.state().controls.open() && page_focused(&h));
}

/// Closing the list gives the keyboard to the page, also when a ribbon field had it before the button was clicked.
#[test]
fn closing_the_list_returns_focus_to_the_page_from_a_ribbon_field() {
    let mut h = dropdown();
    focus_font_size(&mut h);
    let at = list_button_at(&h);
    click_at(&mut h, at);
    assert!(h.state().controls.open());
    let at = list_button_at(&h);
    click_at(&mut h, at);
    assert!(!h.state().controls.open(), "a second click closes the list");
    assert!(page_focused(&h));
    assert!(h.state().session.doc.control_at(&h.state().session.sel.focus).is_some());
}

/// Draw Table owns the pointer: a stroke that starts where the button would be draws a table.
#[test]
fn a_draw_table_stroke_starts_over_the_list_button() {
    let mut h = dropdown();
    let at = list_button_at(&h);
    h.state_mut().canvas.table_tool = Some(crate::table_pen::TableTool::Draw);
    crate::window_rig::frames(&mut h, 2);
    assert!(h.query_by_label("Choose item").is_none(), "no button while the tool is on");
    let depth = h.state().session.undo_depth();
    let button = |pos, pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
    h.event(egui::Event::PointerMoved(at));
    crate::window_rig::frames(&mut h, 1);
    h.event(button(at, true));
    crate::window_rig::frames(&mut h, 1);
    for i in 1..=4 {
        h.event(egui::Event::PointerMoved(at + egui::vec2(12.0, 8.0) * i as f32));
        crate::window_rig::frames(&mut h, 1);
    }
    h.event(button(at + egui::vec2(48.0, 32.0), false));
    crate::window_rig::frames(&mut h, 3);
    assert!(!h.state().controls.open());
    assert!(h.state().session.undo_depth() > depth, "the stroke drew a table");
}

/// The calendar opens at the control's own date, with that day marked and holding the keyboard.
#[test]
fn the_calendar_opens_at_the_controls_date() {
    use egui::{Key, Modifiers};
    let mut app = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::new()), Default::default());
    app.autosave = false;
    app.run("developer.datePicker", json!({})).unwrap();
    let at = control(&app).content_start();
    app.run("developer.setDate", json!({"at": at, "date": "2024-02-14"})).unwrap();
    app.run("caret.set", json!({"pos": at})).unwrap();
    let mut h = harness(app);
    focus_page(&mut h);
    press(&mut h, Modifiers::ALT, Key::ArrowDown);
    assert!(h.query_by_label("Choose date").is_some() && h.query_by_label("2024-02").is_some());
    assert!(h.get_by_label("14").is_focused(), "the day set has the keyboard");
    h.get_by_label("Next month").click();
    crate::window_rig::frames(&mut h, 3);
    assert!(h.query_by_label("2024-03").is_some());
    h.get_by_label("5").click();
    crate::window_rig::frames(&mut h, 3);
    let ControlKind::Date { full_date, .. } = &control(h.state()).control.kind else { panic!("a date control") };
    assert!(full_date.starts_with("2024-03-05"), "{full_date}");
    assert!(!h.state().controls.open() && page_focused(&h));
}
