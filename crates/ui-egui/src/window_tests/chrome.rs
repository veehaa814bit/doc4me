use super::*;
use crate::WordApp;
use egui_kittest::kittest::NodeT as _;
use egui_kittest::kittest::Queryable;
use serde_json::json;

/// The whole app in the shared harness, past the frames the fonts need.
pub(crate) fn harness(a: WordApp) -> egui_kittest::Harness<'static, WordApp> {
    let mut h = crate::window_rig::builder().with_size(egui::vec2(1440.0, 900.0)).build_ui_state(app_frame, a);
    crate::window_rig::frames(&mut h, 6);
    h
}

pub(crate) fn app_frame(ui: &mut egui::Ui, app: &mut WordApp) {
    let ctx = ui.ctx().clone();
    app.logic(&ctx);
    app.ui(ui);
}

/// Presses and releases `button` over `at` the way a person does: the pointer arrives and rests a frame before the
/// press, and the release is a frame of its own. The framework opens a menu from its opener on that sequence;
/// kittest's `click` sends the move, press and release in one frame.
pub(crate) fn click_at(h: &mut egui_kittest::Harness<'static, WordApp>, at: egui::Pos2, button: egui::PointerButton) {
    h.event(egui::Event::PointerMoved(at));
    crate::window_rig::frames(h, 2);
    h.event(egui::Event::PointerButton { pos: at, button, pressed: true, modifiers: egui::Modifiers::NONE });
    crate::window_rig::frames(h, 1);
    h.event(egui::Event::PointerButton { pos: at, button, pressed: false, modifiers: egui::Modifiers::NONE });
    // The menu opens in the pass after the release and settles over the passes after that.
    crate::window_rig::frames(h, 6);
}

pub(crate) fn new_app() -> WordApp {
    WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::new()), crate::Services::default())
}

/// The arrow beside Undo lists the session's undo steps, newest first; clicking the third
/// row undoes three steps at once.
#[test]
fn undo_list_matches_the_session_and_undoes_up_to_the_clicked_row() {
    use egui::accesskit::Role;
    let mut a = new_app();
    a.run("text.insert", json!({"text": "Hello"})).unwrap();
    a.run("select.all", json!({})).unwrap();
    a.run("format.bold", json!({})).unwrap();
    a.run("format.italic", json!({})).unwrap();
    a.run("caret.docEnd", json!({})).unwrap();
    a.run("text.insert", json!({"text": " world"})).unwrap();
    let session: Vec<String> = a.session.undo_history().into_iter().map(str::to_string).collect();
    assert_eq!(session, ["Typing", "Italic", "Bold", "Typing"]);
    assert_eq!(undo_list_rows(&a), session);

    let mut h = harness(a);
    h.get_by_label("Undo History").click();
    crate::window_rig::frames(&mut h, 3);
    assert_eq!(h.query_all_by_role(Role::ListBoxOption).count(), 4, "one row per step");
    h.get_by_role_and_label(Role::ListBoxOption, "Bold").click();
    crate::window_rig::frames(&mut h, 3);
    assert_eq!(h.state().session.undo_history(), ["Typing"], "three steps undone in one go");
    assert_eq!(h.state().session.doc.plain_text(doc4me_doc::StoryRef::Body), "Hello");
    assert_eq!(h.query_all_by_role(Role::ListBoxOption).count(), 0, "the list closes");
}

/// Clicking a row in the Undo History popover undoes the step and returns keyboard focus
/// to the document so typing continues immediately.
#[test]
fn undo_list_row_returns_focus_to_the_document() {
    use egui::accesskit::Role;
    let mut a = new_app();
    a.run("text.insert", json!({"text": "Hello"})).unwrap();
    assert_eq!(a.session.undo_history().len(), 1);

    let mut h = harness(a);
    assert!(h.state().canvas.focused, "canvas starts focused");

    let arrow = h.get_by_label("Undo History").rect().center();
    click_at(&mut h, arrow, egui::PointerButton::Primary);
    assert_eq!(h.query_all_by_role(Role::ListBoxOption).count(), 1, "the arrow opens the Undo list");
    assert!(!h.state().canvas.focused, "the open Undo list holds the keyboard");

    let row = h.get_by_role_and_label(Role::ListBoxOption, "Typing").rect().center();
    click_at(&mut h, row, egui::PointerButton::Primary);
    assert_eq!(h.query_all_by_role(Role::ListBoxOption).count(), 0, "picking a row closes the Undo list");
    assert!(h.state().session.undo_history().is_empty(), "the step was undone");
    assert_eq!(h.state().session.doc.plain_text(doc4me_doc::StoryRef::Body), "", "the undone text is gone");
    assert!(h.state().canvas.focused, "the row click returns focus to the document");

    h.event(egui::Event::Text("!".into()));
    crate::window_rig::frames(&mut h, 2);
    assert_eq!(
        h.state().session.doc.plain_text(doc4me_doc::StoryRef::Body),
        "!",
        "typing reaches the document immediately after picking an Undo list row"
    );
}

/// Cancel closes the undo list popover without undoing any steps.
#[test]
fn undo_list_cancel_closes_without_undoing() {
    use egui::accesskit::Role;
    let mut a = new_app();
    a.run("text.insert", json!({"text": "Hello"})).unwrap();
    let before: Vec<String> = a.session.undo_history().into_iter().map(str::to_string).collect();
    assert!(!before.is_empty());
    let text_before = a.session.doc.plain_text(doc4me_doc::StoryRef::Body).to_string();

    let mut h = harness(a);
    h.get_by_label("Undo History").click();
    crate::window_rig::frames(&mut h, 3);
    assert_eq!(h.query_all_by_role(Role::ListBoxOption).count(), 1, "one row for typing");

    let cancel = h.get_by_role_and_label(Role::Button, "Cancel");
    cancel.click();
    crate::window_rig::frames(&mut h, 3);

    let after: Vec<String> = h.state().session.undo_history().into_iter().map(str::to_string).collect();
    assert_eq!(after, before, "nothing undone");
    assert_eq!(h.state().session.doc.plain_text(doc4me_doc::StoryRef::Body), text_before, "document text unchanged");
    assert_eq!(h.query_all_by_role(Role::ListBoxOption).count(), 0, "Cancel closes the list");
}

/// The zoom percentage gains and loses digits (9% → 100% → 500%); the controls to its
/// left must not shift with it.
#[test]
fn status_bar_controls_hold_still_across_zoom_levels() {
    let mut h = harness(new_app());
    let names = ["Focus", "Print Layout", "Web Layout"];
    let mut seen: Vec<(f64, Vec<f32>)> = Vec::new();
    // 9% is under the engine's floor (10%) and the canvas clamps to it, so the digits go 2, 3, 3.
    for zoom in [10.0_f64, 25.0, 100.0, 500.0] {
        h.state_mut().run("view.zoom", json!({"value": zoom})).unwrap();
        crate::window_rig::frames(&mut h, 3);
        let xs = names.iter().map(|name| h.get_by_label(name).rect().min.x).collect();
        seen.push((zoom, xs));
    }
    let first = seen[0].1.clone();
    for (zoom, xs) in &seen {
        assert_eq!(xs, &first, "status bar controls moved at {zoom}% zoom");
    }
}

/// The status bar's view buttons are icons, as the old app's (Read Mode, Print Layout, Web Layout in that order),
/// each named by its view and the current view pressed.
#[test]
fn status_bar_view_buttons_are_icons_with_the_view_pressed() {
    use egui::accesskit::{Role, Toggled};
    let h = harness(new_app());
    let names = ["Read Mode", "Print Layout", "Web Layout"];
    let rects: Vec<egui::Rect> = names.iter().map(|name| h.get_by_role_and_label(Role::Button, name).rect()).collect();
    for (name, r) in names.iter().zip(&rects) {
        assert!(r.width() <= r.height() + 4.0, "{name} shows its icon only: {r:?}");
    }
    assert!(rects.windows(2).all(|w| w[0].min.x < w[1].min.x), "Read Mode, Print Layout, Web Layout from the start: {rects:?}");
    let pressed: Vec<bool> =
        names.iter().map(|name| h.get_by_role_and_label(Role::Button, name).accesskit_node().toggled() == Some(Toggled::True)).collect();
    assert_eq!(pressed, [false, true, false], "Print Layout, the view, alone is pressed");
}

/// The status bar's "editing a non-body story" line named every one of them "Editing
/// header/footer", footnotes and endnotes included — it only ever checked "not the body,
/// not a text box", with no regard for which kind of part it actually was.
#[test]
fn status_bar_names_the_actual_part_being_edited() {
    let mut a = new_app();
    a.run("text.insert", json!({"text": "Body text"})).unwrap();
    a.run("references.footnote", json!({})).unwrap();
    let mut h = harness(a);
    assert!(h.query_by_label("Editing footnote").is_some());
    h.state_mut().run("caret.docEnd", json!({})).unwrap();
    h.state_mut().run("references.endnote", json!({})).unwrap();
    crate::window_rig::frames(&mut h, 3);
    assert!(h.query_by_label("Editing endnote").is_some());
    h.state_mut().run("insert.createHeader", json!({})).unwrap();
    crate::window_rig::frames(&mut h, 3);
    assert!(h.query_by_label("Editing header/footer").is_some());
}

#[test]
fn the_font_box_warns_where_the_status_bar_does_and_before_typing() {
    let mut a = new_app();
    let missing = "Doc4Me Nowhere Face";
    // An empty paragraph in a missing font: no letters show it yet, still worth a warning.
    a.session.run("select.all", &json!({})).unwrap();
    a.session.run("format.font", &json!({"name": missing})).unwrap();
    assert!(a.font_box_warning(missing).is_some(), "an empty paragraph warns");
    // Text in it: the status bar's list decides.
    a.session.run("text.insert", &json!({"text": "Hello"})).unwrap();
    let l = a.session.layout();
    let (list, _) = a.cached_missing_fonts(&l);
    assert!(list.iter().any(|f| f.font == missing), "{list:?}");
    assert!(a.font_box_warning(missing).is_some());
    // A missing font just picked at the end of text in an installed one: the next letter will be
    // drawn in a substitute, so the box warns before it is typed.
    a.session.run("select.all", &json!({})).unwrap();
    a.session.run("format.font", &json!({"name": "JetBrains Mono"})).unwrap();
    a.session.run("caret.docEnd", &json!({})).unwrap();
    a.session.run("format.font", &json!({"name": "Doc4Me Just Picked"})).unwrap();
    assert!(a.font_box_warning("Doc4Me Just Picked").is_some(), "picked at the caret");
    // Over a selection the box shows the selected text's font, which the list decides.
    a.session.run("select.all", &json!({})).unwrap();
    assert!(a.font_box_warning("Doc4Me Half Typed").is_none());
}

#[test]
fn the_font_dialog_warns_for_a_missing_font_over_a_selection() {
    // Selected Latin text: no East Asian text shows the Asian font, and none shows a font just
    // typed into the dialog, so the list has neither; OK would apply them all the same.
    let mut a = new_app();
    a.session.run("text.insert", &json!({"text": "Hello"})).unwrap();
    a.session.run("select.all", &json!({})).unwrap();
    a.session.run("format.font", &json!({"name": "JetBrains Mono"})).unwrap();
    assert!(a.east_asian_font_box_warning("Doc4Me Mincho Gone", "JetBrains Mono").is_some(), "the Asian box");
    assert!(a.font_dialog_warning("Doc4Me Dialog Gone").is_some(), "the Latin box");
    assert!(a.font_dialog_warning("JetBrains Mono").is_none(), "an installed font");
    // The ribbon's box over the selection shows the selected text's font: the list decides.
    assert!(a.font_box_warning("Doc4Me Dialog Gone").is_none());
}

/// The Font dialog names the face text will be drawn in: a missing font the file calls roman is
/// drawn in Cambria's stand-in, but Chinese, Japanese and Korean text never is.
#[test]
fn the_font_dialog_names_the_faces_its_text_is_drawn_in() {
    let gone = "Doc4Me Mincho Gone";
    let mut a = new_app();
    a.session.doc.settings.roman_fonts = vec![gone.into()];
    let latin = a.font_dialog_warning(gone).expect("it isn't installed");
    assert_eq!(Some(&latin), doc4me_engine::cmd::font::shown_as_in(&a.session.doc, gone).as_ref());
    let asian = a.east_asian_font_box_warning(gone, "JetBrains Mono").expect("nor for Asian text");
    assert_ne!(asian, latin, "Cambria's stand-in has no ideographs");
    let face = doc4me_fonts::word::resolve(&asian, false, false).face;
    assert!(face.covers('\u{65E5}'), "{asian}");
}

/// The name in the title bar is a button that renames the document; the box opens with the name
/// selected, Escape leaves it as it was.
#[test]
fn a_click_on_the_title_renames_the_document() {
    use crate::window_rig::{Window, frames};
    use doc4me_doc::Document;
    use doc4me_engine::Session;
    use egui::accesskit::Role;
    let mut h = harness(WordApp::new(Session::new(Document::from_text("Some text")), Default::default()));
    frames(&mut h, 3);
    let title = |h: &Window| format!("{} — Not saved", h.state().title_stem());
    let click = |h: &mut Window| {
        h.get_by_role_and_label(Role::Button, &title(h)).click();
        frames(h, 3);
    };
    let open = |h: &Window| matches!(h.state().dialog, Some(crate::dialogs::Dialog::RenameDocument { .. }));
    click(&mut h);
    assert!(open(&h));
    h.event(egui::Event::Text("Project notes".into()));
    frames(&mut h, 2);
    h.get_by_role_and_label(Role::Button, "Rename").click();
    frames(&mut h, 3);
    assert!(!open(&h));
    assert_eq!(h.state().title_stem(), "Project notes");
    assert!(!h.state().session.dirty && h.state().session.path.is_none());
    click(&mut h);
    assert!(open(&h));
    h.key_press(egui::Key::Escape);
    frames(&mut h, 3);
    assert!(!open(&h));
    assert_eq!(h.state().title_stem(), "Project notes");
}

/// The word beside the AutoSave switch is part of it. A file opened from disk is turned on by it.
#[test]
fn clicking_the_autosave_label_turns_the_switch() {
    use crate::window_rig::frames;
    use doc4me_doc::Document;
    use doc4me_engine::Session;
    use egui::accesskit::Role;
    let dir = std::env::temp_dir().join(format!("doc4me-autosave-label-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("report.docx");
    let mut made = Session::new(Document::from_text("Saved"));
    made.run("file.saveAs", &json!({"path": path.to_string_lossy()})).unwrap();
    let mut h = harness(WordApp::new(Session::new(Document::new()), Default::default()));
    h.state_mut().run("file.open", json!({"path": path.to_string_lossy()})).unwrap();
    frames(&mut h, 3);
    assert!(!h.state().autosaves());
    let at = h.get_by_role_and_label(Role::Label, "AutoSave").rect().center();
    click_at(&mut h, at, egui::PointerButton::Primary);
    frames(&mut h, 2);
    assert!(h.state().autosaves(), "on, without Save As");
    click_at(&mut h, at, egui::PointerButton::Primary);
    frames(&mut h, 2);
    assert!(!h.state().autosaves());
    let _ = std::fs::remove_dir_all(&dir);
}
