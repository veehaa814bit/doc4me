use super::*;
use crate::WordApp;
use doc4me_doc::Pos;
use egui::accesskit::Role;
use egui_kittest::kittest::Queryable;
use serde_json::json;

pub(crate) fn frame(ui: &mut Ui, app: &mut WordApp) {
    let ctx = ui.ctx().clone();
    app.logic(&ctx);
    app.ui(ui);
}

pub(crate) fn harness(mut app: WordApp) -> egui_kittest::Harness<'static, WordApp> {
    app.session.view.alt_text_pane = true;
    let mut h = crate::window_rig::builder().with_size(egui::vec2(1440.0, 900.0)).build_ui_state(frame, app);
    h.run_steps(6);
    h
}

#[test]
fn table_title_and_description_are_named_and_commit_independently() {
    let mut app = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::new()), crate::Services::default());
    app.run("insert.table", json!({"rows": 1, "cols": 1})).unwrap();
    let mut h = harness(app);
    h.get_by_role_and_label(Role::TextInput, "Title:").click();
    h.run_steps(2);
    h.get_by_role_and_label(Role::TextInput, "Title:").type_text("Prices");
    h.run_steps(2);
    h.get_by_role_and_label(Role::MultilineTextInput, "Description:").click();
    h.run_steps(2);
    h.get_by_role_and_label(Role::MultilineTextInput, "Description:").type_text("Prices by year");
    h.run_steps(2);
    h.get_by_role_and_label(Role::TextInput, "Title:").click();
    h.run_steps(2);
    let app = h.state();
    let focus = &app.session.sel.focus;
    let (path, _, _) = focus.path.cell().unwrap();
    let table = app.session.doc.table(focus.story, &path).unwrap();
    assert_eq!(table.props.caption.as_deref(), Some("Prices"));
    assert_eq!(table.props.description.as_deref(), Some("Prices by year"));
}

#[test]
fn checker_action_selects_and_marks_a_header_object() {
    use doc4me_doc::{Document, PartKind, StoryRef};

    let mut doc = Document::from_text("Body");
    doc.core.title = "T".into();
    let header = doc.add_part(PartKind::Header, vec![]);
    doc.last_section.headers.default = Some(header);
    let mut app = WordApp::new(doc4me_engine::Session::new(doc), crate::Services::default());
    app.run("insert.shape", json!({"kind": "ellipse"})).unwrap();
    app.run("object.altText", json!({"text": "Described body shape"})).unwrap();
    app.run("caret.set", json!({"pos": app.session.doc.start_of(StoryRef::Part(header))})).unwrap();
    app.run("insert.shape", json!({"kind": "ellipse"})).unwrap();
    app.run("caret.set", json!({"pos": Pos::body(0, 0)})).unwrap();
    app.run("file.accessibility", json!({})).unwrap();

    let mut h = crate::window_rig::builder().with_size(egui::vec2(1440.0, 900.0)).build_ui_state(frame, app);
    h.run_steps(6);
    h.get_by_role_and_label(Role::Button, "Mark as decorative").click();
    h.run_steps(2);
    let session = &h.state().session;
    let (pos, object) = doc4me_engine::cmd::objects::selected(session).unwrap();
    assert_eq!(pos.story, StoryRef::Part(header));
    assert!(object.is_decorative());
    assert!(!session.doc.body[0].as_para().unwrap().objects[0].is_decorative());
}

#[test]
fn object_description_commits_only_while_the_object_is_selected() {
    let mut app = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::new()), crate::Services::default());
    app.run("insert.shape", json!({"kind": "ellipse"})).unwrap();
    let (pos, _) = doc4me_engine::cmd::objects::selected(&app.session).unwrap();
    assert!(still_selected(&app, &pos));
    let mut h = harness(app);
    h.get_by_role_and_label(Role::MultilineTextInput, "Description:").click();
    h.run_steps(2);
    h.get_by_role_and_label(Role::MultilineTextInput, "Description:").type_text("A green circle");
    h.run_steps(2);
    h.get_by_role_and_label(Role::CheckBox, "Mark as decorative").click();
    h.run_steps(2);
    let (_, object) = doc4me_engine::cmd::objects::selected(&h.state().session).unwrap();
    assert_eq!(object.alt_text(), "A green circle");
    assert!(object.is_decorative(), "the decorative mark commits with the object selected");
}

#[test]
fn object_description_is_dropped_when_the_selection_moved_before_it_landed() {
    let mut app = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::new()), crate::Services::default());
    // Text before the shape: a caret at the start of an empty paragraph sits on the shape, which
    // the engine counts as selecting it, so the move off it needs somewhere else to go.
    app.run("text.insert", json!({"text": "Before the shape "})).unwrap();
    app.run("insert.shape", json!({"kind": "ellipse"})).unwrap();
    let (pos, _) = doc4me_engine::cmd::objects::selected(&app.session).unwrap();
    let mut h = harness(app);
    h.get_by_role_and_label(Role::MultilineTextInput, "Description:").click();
    h.run_steps(2);
    let depth = h.state().session.undo_depth();
    h.get_by_role_and_label(Role::MultilineTextInput, "Description:").type_text("Stale");
    h.state_mut().run("caret.set", json!({"pos": doc4me_doc::Pos::body(0, 0)})).unwrap();
    assert!(!still_selected(h.state(), &pos), "the caret moved off the object");
    h.run_steps(3);
    assert_eq!(h.state().session.undo_depth(), depth, "an edit that lands after the selection moved writes nothing");
}
