use crate::WordApp;
use crate::window_rig::BuildApp as _;
use egui_kittest::kittest::Queryable;
use serde_json::json;

/// Builds a test harness for Markdown Source UI integration tests.
///
/// Frames are stepped with the input the app hands the runtime (`window_rig::frames`), as eframe does, so the
/// field's Undo state and the command catalog reach the board. The frame the builder runs has no such input, so a
/// pane already open is entered again afterwards: its focus request lands on a frame that has it.
pub(crate) fn harness(a: WordApp) -> egui_kittest::Harness<'static, WordApp> {
    let mut h = crate::window_rig::builder().with_size(egui::vec2(1440.0, 900.0)).build_app(a);
    if let Some(src) = h.state_mut().session.md_source.as_mut() {
        src.place_caret = true;
    }
    crate::window_rig::frames(&mut h, 2);
    h
}

/// A saved Markdown file, with its folder for the test to remove.
pub(crate) fn opened(name: &str) -> (WordApp, std::path::PathBuf) {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let id = COUNTER.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "doc4me-ui-md-source-{name}-{}-{}-{}",
        std::process::id(),
        id,
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("note.md");
    std::fs::write(&path, "# Heading\n\nSome text.\n").unwrap();
    let mut a = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::new()), crate::Services::default());
    a.run("file.open", json!({"path": path.to_string_lossy()})).unwrap();
    (a, dir)
}

/// Verifies Markdown Source pane displays text and captures keyboard focus.
#[test]
fn the_pane_shows_the_text_and_takes_the_keyboard() {
    let (mut a, dir) = opened("keys");
    a.run("view.markdownSource", json!({})).unwrap();
    let mut h = harness(a);
    crate::window_rig::frames(&mut h, 1);
    crate::window_rig::frames(&mut h, 1);
    let field = h.get_by_label("Markdown Source");
    assert!(field.value().is_some_and(|v| v.contains("# Heading\n\nSome text.")), "the Markdown is shown");
    assert!(field.is_focused(), "the field has the keyboard");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Verifies typing in source view marks document dirty and Ctrl+S saves it.
#[test]
fn typing_is_an_unsaved_change_and_ctrl_s_saves_it() {
    let (mut a, dir) = opened("save");
    a.run("view.markdownSource", json!({})).unwrap();
    let mut h = harness(a);
    crate::window_rig::frames(&mut h, 1);
    crate::window_rig::frames(&mut h, 1);
    h.event(egui::Event::Text("Typed. ".into()));
    crate::window_rig::frames(&mut h, 2);
    assert!(h.state().session.dirty, "typing is an unsaved change");
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::S);
    // The key's command reaches the app in the next frame's input hook (`frame_input`), so it takes a second frame.
    crate::window_rig::frames(&mut h, 2);
    let saved = std::fs::read_to_string(dir.join("note.md")).unwrap();
    assert!(saved.contains("Typed."), "{saved}");
    assert!(!h.state().session.dirty);
    assert!(h.state().session.md_source.is_some(), "saving keeps the pane");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Verifies formatting ribbon controls are greyed out while Markdown Source pane is active.
#[test]
fn the_ribbon_greys_out_edits_while_the_pane_is_open() {
    let (mut a, dir) = opened("grey");
    assert_eq!(a.session.why_disabled("format.bold"), None);
    a.run("view.markdownSource", json!({})).unwrap();
    assert_eq!(a.session.why_disabled("format.bold"), Some("leave Markdown Source first"));
    assert_eq!(a.session.why_disabled("view.markdownSource"), None);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Verifies that pointer movement alone does not take a snapshot or alter Markdown Source state.
#[test]
fn pointer_movement_does_not_mutate_or_affect_markdown_source() {
    let (mut a, dir) = opened("pointer");
    a.run("view.markdownSource", json!({})).unwrap();
    let mut h = harness(a);
    crate::window_rig::frames(&mut h, 1);
    let before_text = h.state().session.md_source.as_ref().unwrap().text.clone();
    h.event(egui::Event::PointerMoved(egui::pos2(100.0, 200.0)));
    crate::window_rig::frames(&mut h, 1);
    assert_eq!(h.state().session.md_source.as_ref().unwrap().text, before_text);
    assert!(!h.state().session.dirty);
    std::fs::remove_dir_all(&dir).unwrap();
}
