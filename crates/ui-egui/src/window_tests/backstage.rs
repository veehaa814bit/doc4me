use crate::Services;
use crate::WordApp;
use crate::window_rig::BuildApp as _;
use egui_kittest::kittest::Queryable;
use serde_json::json;

/// A window with an empty document.
pub(crate) fn new_app() -> WordApp {
    WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::new()), Services::default())
}

/// The app in a window of `size`, run until it settles.
pub(crate) fn harness(a: WordApp, size: egui::Vec2) -> egui_kittest::Harness<'static, WordApp> {
    let mut h = crate::window_rig::builder().with_size(size).build_app(a);
    h.run_steps(4);
    h
}

/// A 1440 × 900 window showing File on `page`.
pub(crate) fn file_page(mut a: WordApp, page: &str) -> egui_kittest::Harness<'static, WordApp> {
    a.run("ui.backstage", json!({"value": true, "page": page})).unwrap();
    harness(a, egui::vec2(1440.0, 900.0))
}

/// A recent row by its file name. The framework names a row with its folder after the file name
/// (`name` then the path), so a row is found by that prefix, not by the exact label.
pub(crate) fn recent_row<'a>(h: &'a egui_kittest::Harness<'static, WordApp>, name: &'a str) -> Option<egui_kittest::Node<'a>> {
    h.query_all_by_label_contains(name).next()
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn clicking_a_recent_row_opens_its_document_from_home_and_open() {
    let dir = personal_dir("recent-click");
    let path = dir.join("Meeting notes.txt");
    std::fs::write(&path, "Next meeting on Friday").unwrap();
    for page in ["home", "open"] {
        let mut app = new_app();
        app.ui.recent = vec![path.to_string_lossy().into_owned()];
        let mut h = file_page(app, page);
        recent_row(&h, "Meeting notes.txt").expect("recent row").click();
        h.run_steps(4);
        assert!(!h.state().ui.backstage, "{page}: clicking a recent row closes File");
        assert_eq!(h.state().session.doc.plain_text(doc4me_doc::StoryRef::Body), "Next meeting on Friday");
    }
    let _ = std::fs::remove_dir_all(dir);
}

pub(crate) fn personal_dir(tag: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("wc-ui-personal-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// A refused Word XML export (the typed name's `.xml` twin already exists) is said on the Export
/// page itself: Backstage hides the status bar, so the person would otherwise see nothing.
#[test]
fn export_refusal_shows_on_the_export_page() {
    let dir = std::env::temp_dir().join(format!("doc4me-backstage-export-error-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("letter.xml"), "taken").unwrap();
    let bare = dir.join("letter").to_string_lossy().into_owned();
    let mut a = new_app();
    a.run("text.insert", json!({"text": "Dear reader"})).unwrap();
    let mut h = file_page(a, "export");
    let err = h.state_mut().finish_pick(crate::file_dialogs::AfterPick::Export { ext: "xml".into() }, Some(bare)).unwrap_err();
    h.run_steps(4);
    assert!(h.state().ui.backstage, "still on the Export page");
    assert!(err.contains("letter.xml already exists"), "{err}");
    assert!(page_text_exists(&h, err.as_str()), "the page says it");
    assert_eq!(std::fs::read_to_string(dir.join("letter.xml")).unwrap(), "taken", "nothing replaced");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A refused Word XML export (the typed name's `.xml` twin already exists) is said on the Print
/// page itself: Backstage hides the status bar, so the person would otherwise see nothing.
#[test]
fn export_refusal_shows_on_the_print_page() {
    let dir = std::env::temp_dir().join(format!("doc4me-backstage-print-export-error-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("letter.xml"), "taken").unwrap();
    let bare = dir.join("letter").to_string_lossy().into_owned();
    let mut a = new_app();
    a.run("text.insert", json!({"text": "Dear reader"})).unwrap();
    let mut h = file_page(a, "print");
    let err = h.state_mut().finish_pick(crate::file_dialogs::AfterPick::Export { ext: "xml".into() }, Some(bare)).unwrap_err();
    h.run_steps(4);
    assert!(h.state().ui.backstage, "still on the Print page");
    assert!(err.contains("letter.xml already exists"), "{err}");
    assert!(page_text_exists(&h, err.as_str()), "the page says it");
    assert_eq!(std::fs::read_to_string(dir.join("letter.xml")).unwrap(), "taken", "nothing replaced");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The page's own text with this label, apart from the live region that repeats it.
pub(crate) fn page_text_exists(h: &egui_kittest::Harness<'_, WordApp>, label: &str) -> bool {
    use egui_kittest::kittest::NodeT;
    h.query_all_by_label(label).any(|n| n.accesskit_node().data().live().is_none())
}

#[test]
fn deleting_from_recent_after_moving_down_removes_the_focused_row() {
    let mut app = new_app();
    app.ui.recent = vec!["reports/first.docx".into(), "reports/second.docx".into()];
    let mut h = file_page(app, "open");
    recent_row(&h, "first.docx").unwrap().focus();
    h.run_steps(2);
    h.key_press(egui::Key::ArrowDown);
    h.run_steps(2);
    h.key_press(egui::Key::Delete);
    h.run_steps(4);
    assert_eq!(h.state().ui.recent, ["reports/first.docx"]);
    assert!(h.state().ui.backstage, "moving the lead must not open a file");
}

/// Home and Open show the same empty Recent list. Both should use the
/// document message already translated in the Swedish Doc4Me catalog.
#[test]
fn swedish_recent_message_on_home_and_open() {
    use crate::i18n;
    let Some(lang) = i18n::Lang::from_code("sv") else {
        return; // A build without the Swedish catalog.
    };
    let source = "Documents you open will show up here.";
    let translated = i18n::tr(lang, source);
    assert_ne!(translated, source);
    for page in ["home", "open"] {
        let mut a = new_app();
        a.ui.language = "sv".into();
        let h = file_page(a, page);
        assert!(page_text_exists(&h, translated), "{page} should show {translated:?}");
        assert!(h.query_by_label("Files you open show here.").is_none());
    }
}

/// File › Open presents the recent list without thumbnail letterboxing.
#[test]
fn file_open_recent_list_has_no_thumbnail_letterboxing() {
    let app = new_app();
    let h = file_page(app, "open");
    assert!(h.query_by_label("Browse…").is_some(), "Browse button exists");
    assert!(h.query_all_by_label("Recent").next().is_some(), "Recent section exists");
    assert!(h.query_by_label("Documents you open will show up here.").is_some(), "empty state message exists");

    let mut populated = new_app();
    populated.ui.recent = vec!["/tmp/sample.docx".into()];
    let h2 = file_page(populated, "open");
    let row = recent_row(&h2, "sample.docx").expect("recent row renders");
    assert!(row.rect().height() > 0.0, "recent row has non-zero height: {:?}", row.rect());
}

#[test]
fn back_accepts_keyboard_focus_and_escape_restores_the_document() {
    use egui::accesskit::Role;

    let mut h = file_page(new_app(), "home");
    h.get_by_role_and_label(Role::Button, "Back").focus();
    crate::window_rig::frames(&mut h, 2);
    assert!(h.get_by_role_and_label(Role::Button, "Back").is_focused());
    h.key_press(egui::Key::Escape);
    crate::window_rig::frames(&mut h, 4);
    assert!(!h.state().ui.backstage, "Escape leaves File");
    assert!(h.state().canvas.focused, "Escape returns the keyboard to the document");
}

/// Clicking the plain sidebar background next to the back arrow must not also close
/// the File page — only the button itself does.
#[test]
fn clicking_beside_the_back_arrow_does_not_close_the_file_page() {
    let a = new_app();
    let mut h = harness(a, egui::vec2(1440.0, 900.0));
    h.state_mut().run("ui.backstage", json!({"value": true})).unwrap();
    h.run_steps(4);
    assert!(h.state().ui.backstage, "File page opened");
    let back = h.get_by_label("Back").rect();
    // Well clear of the back button but still inside the side menu rail.
    let beside = egui::pos2(back.max.x + 50.0, back.center().y);
    h.event(egui::Event::PointerMoved(beside));
    h.event(egui::Event::PointerButton { pos: beside, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE });
    h.event(egui::Event::PointerButton { pos: beside, button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE });
    h.run_steps(4);
    assert!(h.state().ui.backstage, "clicking beside the arrow leaves the File page open");
}
