use super::*;
use crate::Services;
use crate::WordApp;
use crate::window_rig::BuildApp as _;
use doc4me_engine::Session;
use serde_json::Value;
use serde_json::json;

/// Every source of the title (path, file name, document title) drops NUL.
#[test]
fn title_stem_omits_nul_from_each_title_source() {
    let mut app = app();
    let fallback = app.title_stem();
    for title in ["Résumé\u{0} notes", "\u{0}"] {
        let expected = if title == "\u{0}" { fallback.as_str() } else { "Résumé notes" };
        app.session.doc.core.title = title.into();
        assert_eq!(app.title_stem(), expected);
        app.session.file_name = Some(title.into());
        assert_eq!(app.title_stem(), expected);
        app.session.path = Some(std::path::PathBuf::from(format!("{title}.docx")));
        assert_eq!(app.title_stem(), expected);
        app.session.path = None;
        app.session.file_name = None;
    }
}

/// The CJK UI font a Japanese file name asks for is loaded and draws the name, also in a build
/// without embedded CJK faces: the caption's glyphs exist two frames after the name is set.
#[test]
fn a_japanese_file_name_is_drawn_in_the_caption() {
    let mut a = app();
    a.session.path = Some("日本語.docx".into());
    let mut h = harness(a);
    h.run_steps(2);
    let drawn = h.ctx.fonts_mut(|f| f.has_glyphs(&egui::FontId::proportional(13.0), "日本語"));
    // macOS and Windows always have a CJK font and CI runs these tests on both, so there a missing
    // font fails instead of hiding a regression.
    assert!(drawn || cfg!(not(any(target_os = "macos", windows))), "the caption draws the name");
}

/// The app opens its window and shows it for a few frames at the size of a laptop screen: the whole
/// root (shell, slots, body, dialog host) runs in a debug build, where a debug assertion on the
/// first frame fires that release builds and the components' own trials never reach.
#[test]
fn the_app_window_shows_for_a_few_frames() {
    let mut h = crate::window_rig::builder().with_size(egui::vec2(1440.0, 900.0)).build_app(app());
    h.run_steps(3);
    assert!(!h.state().canvas.page_rects.is_empty(), "the window opened on a document");
    assert!(!h.state().quit_requested);
}

pub(crate) fn app() -> WordApp {
    WordApp::new(Session::new(doc4me_doc::Document::new()), Services::default())
}

pub(crate) fn status_text(a: &WordApp) -> Option<&str> {
    a.status_msg.as_ref().map(|s| s.0.as_str())
}

pub(crate) fn harness(a: WordApp) -> egui_kittest::Harness<'static, WordApp> {
    crate::window_rig::builder().with_size(egui::vec2(1440.0, 900.0)).build_app(a)
}

/// A harness on a document with text whose page has the keyboard.
pub(crate) fn canvas_harness() -> egui_kittest::Harness<'static, WordApp> {
    let mut a = app();
    a.run("text.insert", json!({"text": "Hello"})).unwrap();
    let mut h = harness(a);
    h.run_steps(4);
    h.state_mut().canvas.want_focus = true;
    h.run_steps(3);
    assert!(h.state().canvas.focused, "the page has the keyboard");
    h
}

/// Pages per row, read off the rectangles: those level with the first page.
pub(crate) fn columns(rects: &[egui::Rect]) -> usize {
    rects.first().map_or(0, |first| rects.iter().filter(|r| (r.top() - first.top()).abs() < 1.0).count())
}

/// An explicit Vertical choice keeps pages stacked as the zoom changes.
#[test]
fn vertical_page_movement_keeps_zoomed_out_pages_in_one_column() {
    let mut a = app();
    a.run("insert.pageBreak", json!({})).unwrap();
    a.run("view.zoom", json!({"value": 40})).unwrap();
    let mut h = crate::window_rig::builder().with_size(egui::vec2(1280.0, 800.0)).build_app(a);
    h.run_steps(3);
    assert_eq!(columns(&h.state().canvas.page_rects), 2);

    h.state_mut().run("view.vertical", json!({})).unwrap();
    for percent in [40, 30] {
        if percent == 30 {
            h.state_mut().run("view.zoom", json!({"value": percent})).unwrap();
        }
        h.run_steps(3);
        let rects = &h.state().canvas.page_rects;
        assert_eq!(rects.len(), 2);
        assert!(rects[1].top() > rects[0].bottom(), "Vertical at {percent}%: {rects:?}");
    }

    h.state_mut().run("view.sideToSide", json!({})).unwrap();
    h.run_steps(3);
    assert_eq!(columns(&h.state().canvas.page_rects), 2);
}

pub(crate) const UNSAVED: &str = "My unsaved novel chapter";

pub(crate) fn typed() -> WordApp {
    let mut a = app();
    a.run("text.insert", json!({"text": UNSAVED})).unwrap();
    a
}

pub(crate) fn body_text(a: &WordApp) -> String {
    a.session.doc.plain_text(doc4me_doc::StoryRef::Body)
}

pub(crate) fn prompt(a: &WordApp) -> Option<&'static str> {
    a.dialog.as_ref().map(|d| d.name())
}

/// Cut and Copy reach the system clipboard however they are run — the ribbon, a context menu,
/// the native menu or Cmd+C/X — not only the key event, which used to be the sole writer.
#[test]
fn cut_and_copy_reach_the_system_clipboard() {
    let copied = |ctx: &egui::Context| -> Vec<String> {
        ctx.output(|o| {
            o.commands
                .iter()
                .filter_map(|c| match c {
                    egui::OutputCommand::CopyText(t) => Some(t.clone()),
                    _ => None,
                })
                .collect()
        })
    };
    let ctx = egui::Context::default();
    let mut a = typed();
    a.ctx = Some(ctx.clone());
    a.run("select.all", json!({})).unwrap();
    let text = a.session.selected_text();
    assert!(!text.is_empty());
    a.run("edit.cut", json!({})).unwrap();
    assert!(body_text(&a).is_empty(), "cut deleted the selection");
    assert!(copied(&ctx).contains(&text), "cut put {text:?} on the clipboard: {:?}", copied(&ctx));

    a.run("edit.undo", json!({})).unwrap();
    a.run("select.all", json!({})).unwrap();
    a.run("edit.copy", json!({})).unwrap();
    assert_eq!(body_text(&a), text, "copy kept the text");
    assert!(copied(&ctx).contains(&text), "copy put {text:?} on the clipboard: {:?}", copied(&ctx));
}

/// A fresh scratch folder for one test.
pub(crate) fn scratch(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("doc4me-ui-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A .docx on disk that the app didn't write.
pub(crate) fn docx_on_disk(dir: &std::path::Path, text: &str) -> std::path::PathBuf {
    let path = dir.join("contract.docx");
    let mut s = Session::new(doc4me_doc::Document::from_text(text));
    s.run("file.save", &json!({"path": path.to_string_lossy()})).unwrap();
    path
}

/// Mod+N (and the File › New tiles) open a new document beside unsaved work, asking nothing:
/// nothing is replaced.
#[test]
fn new_opens_beside_unsaved_work() {
    let mut a = typed();
    let first = a.session.document_id();
    a.run("file.new", json!({"template": "letter"})).unwrap();
    assert_eq!(prompt(&a), None);
    assert!(!body_text(&a).contains(UNSAVED));
    assert!(!a.session.dirty);
    assert!(!body_text(&a).trim().is_empty(), "the template the user picked was used");
    a.run("view.switchWindows", json!({"id": first})).unwrap();
    assert!(body_text(&a).contains(UNSAVED) && a.session.dirty, "the unsaved document is still open");
}

#[test]
fn a_clean_document_is_replaced_without_asking() {
    let mut a = app();
    a.run("file.new", json!({"template": "letter"})).unwrap();
    assert_eq!(prompt(&a), None);
    assert!(!body_text(&a).trim().is_empty());
}

/// Open (after the file is picked), recent files and dropped files all go through `file.open`:
/// the file opens beside unsaved work, asking nothing, and opening it again shows it.
#[test]
fn open_opens_beside_unsaved_work() {
    let dir = scratch("open");
    let path = docx_on_disk(&dir, "Signed contract");
    let mut a = typed();
    let first = a.session.document_id();
    a.run("file.open", json!({"path": path.to_string_lossy()})).unwrap();
    assert_eq!(prompt(&a), None);
    assert!(body_text(&a).contains("Signed contract"));
    assert_eq!(a.session.path.as_deref(), Some(path.as_path()));
    let opened = a.session.document_id();
    a.run("view.switchWindows", json!({"id": first})).unwrap();
    assert!(body_text(&a).contains(UNSAVED) && a.session.dirty);
    a.run("file.open", json!({"path": path.to_string_lossy()})).unwrap();
    assert_eq!(a.session.document_id(), opened, "an open file is shown, not opened twice");
    assert_eq!(a.session.documents().len(), 2);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The window's X on an edited document with a file → Save writes the file and lets
/// the window close.
#[test]
fn window_close_save_writes_the_file_and_quits() {
    let dir = scratch("close-save");
    let path = docx_on_disk(&dir, "Draft");
    let mut a = app();
    a.run("file.open", json!({"path": path.to_string_lossy()})).unwrap();
    a.run("text.insert", json!({"text": "Revised "})).unwrap();
    assert!(!a.close_requested());
    assert_eq!(prompt(&a), Some("saveChanges"));
    a.run("ui.saveChanges", json!({"answer": "save"})).unwrap();
    let on_disk = doc4me_engine::io::open_path(&path).unwrap().plain_text(doc4me_doc::StoryRef::Body);
    assert!(on_disk.contains("Revised Draft"), "the edit is on disk: {on_disk:?}");
    assert!(a.quit_requested, "the app may close");
    assert!(a.close_requested(), "the close that follows goes ahead");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Save in the close prompt that can't write the file: nothing closes, the document is as it was,
/// and the prompt is back with the reason.
#[test]
fn window_close_save_that_fails_says_why_and_keeps_the_document() {
    let dir = scratch("close-save-fails");
    let folder = dir.join("folder");
    std::fs::create_dir_all(&folder).unwrap();
    let path = docx_on_disk(&folder, "Draft");
    let mut a = app();
    a.run("file.open", json!({"path": path.to_string_lossy()})).unwrap();
    a.run("text.insert", json!({"text": "Revised "})).unwrap();
    std::fs::remove_dir_all(&folder).unwrap();
    std::fs::write(&folder, b"not a folder").unwrap();
    assert!(!a.close_requested());
    a.status_msg = None;
    for _ in 0..2 {
        let error = a.run("ui.saveChanges", json!({"answer": "save"})).unwrap_err();
        assert!(status_text(&a).is_some_and(|s| !s.is_empty()), "{error}");
        assert!(!a.quit_requested && a.session.dirty && body_text(&a).contains("Revised Draft"));
        assert_eq!(a.session.path.as_deref(), Some(path.as_path()));
        assert_eq!(prompt(&a), Some("saveChanges"));
    }
    a.run("ui.saveChanges", json!({"answer": "cancel"})).unwrap();
    assert_eq!(prompt(&a), None);
    assert!(!a.close_requested());
    a.run("ui.saveChanges", json!({"answer": "dontSave"})).unwrap();
    assert!(a.quit_requested);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The copies of an earlier run are found a little after the start. The File page opens on them over
/// the blank document the window started with, not over one made, opened or typed in by then.
#[test]
fn recovery_does_not_cover_a_document_made_meanwhile() {
    let id = "0123456789abcdef0123456789abcdef";
    for (way, covered) in [("nothing", true), ("new", false), ("template", false), ("typed", false)] {
        let root = scratch(&format!("recovery-{way}"));
        let dir = root.join(id);
        std::fs::create_dir_all(&dir).unwrap();
        let copy = json!({
            "version": 1, "generation": 1, "info": {"id": id, "name": "Synthetic draft", "savedAt": "2026-10-11T10:42:00Z"},
            "document": doc4me_doc::Document::from_text("Recovered synthetic work")
        });
        std::fs::write(dir.join("snapshot-00000000000000000001.json"), serde_json::to_vec(&copy).unwrap()).unwrap();
        let mut h = harness(app());
        crate::window_rig::frames(&mut h, 3);
        let a = h.state_mut();
        a.ui.backstage = false;
        a.session.enable_recovery(root.clone(), std::sync::Arc::new(|| {})).unwrap();
        match way {
            "new" => drop(a.run("file.new", json!({"replaceBlank": true})).unwrap()),
            "template" => drop(a.run("file.new", json!({"template": "report"})).unwrap()),
            "typed" => drop(a.run("text.insert", json!({"text": "Lanterns"})).unwrap()),
            _ => {}
        }
        a.status_msg = None;
        let text = body_text(a);
        let end = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while !h.state().session.recovery_ready() && std::time::Instant::now() < end {
            h.step();
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        h.step();
        let a = h.state();
        assert_eq!(a.session.recovery_documents().len(), 1, "{way}");
        assert_eq!(a.ui.backstage, covered, "{way}");
        assert_eq!(body_text(a), text, "{way}");
        assert_eq!(status_text(a).is_some_and(|s| s.contains("File › Recover")), !covered, "{way}: {:?}", status_text(a));
        drop(h);
        let _ = std::fs::remove_dir_all(&root);
    }
}

/// Ctrl+X takes a picture away and Ctrl+V puts the same file where the caret is by then.
#[test]
fn a_cut_picture_is_pasted_where_the_caret_is() {
    let doc = doc4me_doc::Document::from_text("First\nSecond");
    let mut h = harness(WordApp::new(doc4me_engine::Session::new(doc), Default::default()));
    crate::window_rig::frames(&mut h, 4);
    h.state_mut().run("caret.set", json!({"pos": doc4me_doc::Pos::body(0, 5)})).unwrap();
    let png = png_bytes([200, 30, 30, 255]);
    h.state_mut().run("insert.picture", json!({"data": doc4me_engine::cmd::insert::base64_encode(&png)})).unwrap();
    h.step();
    h.event(egui::Event::Cut);
    crate::window_rig::frames(&mut h, 2);
    assert_eq!(object_count(h.state_mut()), 0);
    h.state_mut().run("caret.docEnd", json!({})).unwrap();
    h.step();
    h.event(egui::Event::Paste(String::new()));
    crate::window_rig::frames(&mut h, 2);
    assert_eq!(object_count(h.state_mut()), 1);
    let doc = &h.state().session.doc;
    let para = doc.body[1].as_para().unwrap();
    let Some(doc4me_doc::InlineObject::Image { media, .. }) = para.objects.first() else { panic!("{:?}", para.objects) };
    assert_eq!(doc.media.get(media).map(|m| m.as_slice()), Some(png.as_slice()));
}

/// The arrow keys in the ribbon's Font Size step on and on; Enter goes back to the page.
#[test]
fn stepping_the_ribbon_size_keeps_the_keyboard_in_the_box() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::{By, Queryable as _};
    let mut h = harness(typed());
    crate::window_rig::frames(&mut h, 4);
    let size =
        |h: &mut egui_kittest::Harness<'static, WordApp>| h.state_mut().session.run("format.state", &json!({})).unwrap()["size"].as_f64().unwrap();
    let first = size(&mut h);
    let page = h.state().canvas.id;
    h.query_all(By::new().role(Role::EditableComboBox).label("Font Size")).next().expect("the size box").focus();
    crate::window_rig::frames(&mut h, 2);
    let mut last = first;
    for _ in 0..3 {
        h.key_press(egui::Key::ArrowDown);
        crate::window_rig::frames(&mut h, 3);
        let now = size(&mut h);
        assert_ne!(now, last);
        assert_ne!(h.ctx.memory(|m| m.focused()), page, "still in the box");
        last = now;
    }
    h.key_press(egui::Key::Enter);
    crate::window_rig::frames(&mut h, 3);
    assert_eq!(size(&mut h), last);
    assert_eq!(h.ctx.memory(|m| m.focused()), page);
}

/// Save As suggests a Markdown file's own format, as it does a Word file's; anything else is .docx.
#[test]
fn save_as_suggests_a_markdown_files_own_format() {
    let dir = scratch("save-name");
    for (name, suggested) in [("notes.md", "notes.md"), ("notes.markdown", "notes.markdown"), ("notes.MD", "notes.MD"), ("notes.txt", "notes.docx")] {
        let path = dir.join(name);
        std::fs::write(&path, b"Hello\n").unwrap();
        let mut a = app();
        a.run("file.open", json!({"path": path.to_string_lossy()})).unwrap();
        assert_eq!(a.default_save_name(), suggested, "{name}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// The ribbon's combo boxes name themselves: a screen reader reads their label (Font,
/// Font Size), and the drop-down arrows say what they drop down.
#[test]
fn the_ribbon_boxes_name_themselves_for_a_screen_reader() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::Queryable;
    let mut a = app();
    a.run("file.new", json!({"template": "sample"})).unwrap();
    let mut h = harness(a);
    h.run_steps(6);
    for (role, name) in [(Role::EditableComboBox, "Font"), (Role::EditableComboBox, "Font Size"), (Role::Button, "Font Color")] {
        assert!(h.query_by_role_and_label(role, name).is_some(), "nothing on the ribbon is called {name:?} with {role:?}");
    }
}

/// The Paste button is named "Paste": its tooltip adds the key as the platform writes it,
/// so its name no longer carries macOS's "⌘V", which screen readers read on Windows as "Paste (⌘V)".
#[test]
fn the_paste_button_is_named_without_a_mac_key() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::Queryable;
    let mut a = app();
    a.run("file.new", json!({"template": "sample"})).unwrap();
    let mut h = harness(a);
    h.run_steps(6);
    assert!(h.query_by_role_and_label(Role::Button, "Paste").is_some(), "the Paste button is called \"Paste\"");
    assert!(h.query_by_role_and_label(Role::Button, "Paste (⌘V)").is_none(), "no Mac key in its name");
}

/// Inserting WordArt leaves its text selected, so Delete erased only the text and the
/// empty box stayed. Escape now selects the box itself, Delete removes it, and a second Escape
/// is back to a caret in the body.
#[test]
fn escape_selects_a_wordart_box_and_delete_removes_it() {
    let mut a = app();
    let id = a.run("insert.wordArt", json!({})).unwrap()["story"].as_u64().unwrap() as u32;
    assert!(canvas::in_text_box(&a), "the WordArt's text is selected after inserting it");
    let mut h = harness(a);
    h.run_steps(4);
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    assert!(doc4me_engine::cmd::objects::object_selection(&h.state().session).is_some(), "Escape selects the box");
    h.key_press(egui::Key::Delete);
    h.run_steps(2);
    assert_eq!(h.state().session.doc.text_box_anchor(id), None, "Delete removed the WordArt");
    assert!(h.state_mut().session.undo(), "one undo brings it back");
    assert!(h.state().session.doc.text_box_anchor(id).is_some());
    h.run_steps(2);
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    let s = &h.state().session;
    assert!(s.sel.is_collapsed() && s.sel.focus.story == doc4me_doc::StoryRef::Body, "a second Escape leaves a caret in the body");
}

#[test]
fn renaming_a_saved_file_keeps_autosave_and_replaces_its_recent_entry() {
    let dir = scratch("rename-autosave");
    let path = dir.join("notes.docx");
    let renamed = dir.join("Notes v2.docx");
    let mut a = typed();
    a.run("file.save", json!({"path": path.to_string_lossy()})).unwrap();
    assert!(a.autosaves());
    a.run("file.rename", json!({"name": "Notes v2"})).unwrap();
    assert_eq!(a.session.path.as_deref(), Some(renamed.as_path()));
    assert!(a.autosaves(), "AutoSave still covers the renamed file");
    assert_eq!(a.ui.recent.first(), Some(&renamed.to_string_lossy().to_string()));
    assert!(!a.ui.recent.contains(&path.to_string_lossy().to_string()), "{:?}", a.ui.recent);
    a.run("text.insert", json!({"text": "More "})).unwrap();
    a.autosave_tick(crate::now_ms() + 10_000.0);
    assert!(!a.session.dirty, "AutoSave wrote the renamed file");
    let saved = doc4me_engine::io::open_path(&renamed).unwrap();
    assert!(saved.plain_text(doc4me_doc::StoryRef::Body).contains("More "));
    assert!(!path.exists());

    // A file opened but not saved in this session doesn't gain AutoSave by being renamed.
    let mut b = app();
    b.run("file.open", json!({"path": renamed.to_string_lossy()})).unwrap();
    assert!(!b.saved_here());
    b.run("file.rename", json!({"name": "Notes v3"})).unwrap();
    assert!(!b.saved_here() && !b.autosaves());
    let _ = std::fs::remove_dir_all(&dir);
}

pub(crate) const MAILINGS: [&str; 4] = ["mailings.envelopes", "mailings.labels", "mailings.finish", "mailings.printDocuments"];

/// What the user gave: Envelopes and Labels without anything open their dialogs.
pub(crate) fn mailing(id: &str) -> Value {
    match id {
        "mailings.envelopes" => json!({"delivery": "Ada"}),
        "mailings.labels" => json!({"text": "Ada"}),
        _ => json!({"records": "all"}),
    }
}

/// Envelopes, Labels and Finish & Merge open their result as a new document beside the
/// unsaved one, like New, asking nothing.
#[test]
fn mailings_open_beside_unsaved_work() {
    for id in MAILINGS {
        let mut a = typed();
        a.run("mailings.recipients", json!({"csv": "Name\nAda"})).unwrap();
        let document = a.session.document_id();
        a.run(id, mailing(id)).unwrap();
        assert_eq!(prompt(&a), None, "{id}");
        assert_ne!(a.session.document_id(), document, "{id}: the result is a new document");
        assert_eq!(a.session.path, None);
        a.run("view.switchWindows", json!({"id": document})).unwrap();
        assert!(body_text(&a).contains(UNSAVED) && a.session.dirty, "{id}: the unsaved document is still open");
    }
    // A `path` that isn't text merges into a new document beside this one, like no path at all.
    let mut a = typed();
    a.run("mailings.recipients", json!({"csv": "Name\nAda"})).unwrap();
    let document = a.session.document_id();
    a.run("mailings.finish", json!({"path": null, "records": "all"})).unwrap();
    assert_eq!(prompt(&a), None);
    assert_ne!(a.session.document_id(), document);
}

/// The Navigation pane stays as the person left it at the next launch, and a
/// `ui.json` from before the setting leaves it closed.
#[test]
fn navigation_pane_visibility_survives_restart() {
    let mut first = app();
    assert!(!first.session.view.nav_pane);
    first.session.view.nav_pane = true;
    let saved = serde_json::to_vec(&first.prefs()).unwrap();

    let mut second = app();
    second.apply_prefs(serde_json::from_slice(&saved).unwrap());
    assert!(second.session.view.nav_pane, "the pane is open again");

    let mut closed = app();
    closed.session.view.nav_pane = true;
    closed.session.view.nav_pane = false;
    let saved = serde_json::to_vec(&closed.prefs()).unwrap();
    let mut third = app();
    third.apply_prefs(serde_json::from_slice(&saved).unwrap());
    assert!(!third.session.view.nav_pane, "a closed pane stays closed");

    let mut old = app();
    old.apply_prefs(serde_json::from_str(r#"{"navTab": "headings"}"#).unwrap());
    assert!(!old.session.view.nav_pane, "no saved value: closed");
}

/// Focus and Full Screen View put the window in full screen, asked of the system once
/// per change (switching between the two keeps it), and the usual window comes back after.
#[test]
fn focus_and_full_screen_view_ask_for_full_screen_once_per_change() {
    use egui::ViewportCommand::Fullscreen;
    let mut h = crate::window_rig::builder().with_size(egui::vec2(1440.0, 900.0)).build_app(app());
    for _ in 0..6 {
        h.step();
    }
    let sent = |h: &mut egui_kittest::Harness<WordApp>| {
        let mut out = Vec::new();
        for _ in 0..2 {
            h.step();
            out.extend(h.output().viewport_output.values().flat_map(|v| v.commands.iter()).filter(|c| matches!(c, Fullscreen(_))).cloned());
        }
        out
    };
    assert_eq!(sent(&mut h), vec![], "a normal window to start with");
    h.state_mut().run("view.focus", json!({})).unwrap();
    assert_eq!(sent(&mut h), vec![Fullscreen(true)]);
    assert_eq!(sent(&mut h), vec![]);
    h.state_mut().run("view.fullScreenView", json!({})).unwrap();
    assert_eq!(sent(&mut h), vec![], "Focus to Full Screen View stays full screen");
    h.state_mut().run("view.fullScreenView", json!({})).unwrap();
    assert_eq!(sent(&mut h), vec![Fullscreen(false)]);
}

pub(crate) fn png_bytes(c: [u8; 4]) -> Vec<u8> {
    let img = image::RgbaImage::from_fn(20, 10, |_, _| image::Rgba(c));
    let mut b = Vec::new();
    image::DynamicImage::ImageRgba8(img).write_to(&mut std::io::Cursor::new(&mut b), image::ImageFormat::Png).unwrap();
    b
}

pub(crate) fn object_count(a: &mut WordApp) -> usize {
    a.session.run("arrange.selectionPane", &json!({})).unwrap().as_array().map(|x| x.len()).unwrap_or(0)
}

/// A picture or icon the person inserts is selected, with handles, as in Word; one a
/// script inserts (control channel, MCP bridge) leaves the caret after it, and typing keeps it.
#[test]
fn inserted_picture_is_selected_for_the_user_not_for_scripts() {
    let data = doc4me_engine::cmd::insert::base64_encode(&png_bytes([200, 30, 30, 255]));
    for (id, params) in [("insert.picture", json!({"data": data})), ("insert.icon", json!({"id": "sun"}))] {
        let mut a = app();
        a.run(id, params.clone()).unwrap();
        assert!(crate::objects::selected(&a).is_some(), "{id}: the person's picture is selected");
        let mut a = app();
        a.execute(id, params).unwrap();
        assert!(a.session.sel.is_collapsed() && crate::objects::selected(&a).is_none(), "{id}: a script gets the caret after it");
        a.execute("text.newParagraph", json!({})).unwrap();
        a.execute("text.insert", json!({"text": "cap"})).unwrap();
        assert_eq!(object_count(&mut a), 1, "{id}");
    }
}

/// Shift+F10 opens the page's context menu below the caret, like right-clicking there
/// (Word's keyboard way to it; the Menu key isn't passed on by the windowing layer); Escape
/// closes it and typing goes on.
#[test]
fn shift_f10_opens_the_context_menu_at_the_caret() {
    use egui_kittest::kittest::Queryable;
    let mut h = crate::window_rig::builder().with_size(egui::vec2(1440.0, 900.0)).build_app(app());
    for _ in 0..6 {
        h.step();
    }
    let key = |key, modifiers| egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers };
    h.event(egui::Event::Text("Kilns fire".into()));
    h.step();
    let pastes = |h: &egui_kittest::Harness<WordApp>| h.query_all_by_label_contains("Paste").count();
    let before = pastes(&h);
    h.event(key(egui::Key::F10, egui::Modifiers::SHIFT));
    h.step();
    h.step();
    assert!(h.state().canvas.context_menu_open, "Shift+F10 opened the menu");
    assert!(pastes(&h) > before, "the page's context menu, with Paste");
    let caret = canvas::caret_screen(h.state_mut()).unwrap();
    // The menu's own item stands below the caret, with its left edge at the caret's x plus the menu's padding.
    let item = h
        .query_all_by_label_contains("Paste")
        .map(|node| node.rect())
        .filter(|rect| rect.top() > caret.0.y)
        .min_by(|p, q| p.top().total_cmp(&q.top()))
        .expect("a menu item below the caret");
    assert!(item.left() >= caret.0.x - 1.0 && item.left() < caret.0.x + 40.0, "at the caret's x: {item:?} vs {caret:?}");
    assert!(!crate::window_rig::keytips_on(h.state()), "Shift+F10 doesn't show keytips");
    h.event(key(egui::Key::Escape, egui::Modifiers::NONE));
    h.step();
    h.step();
    assert!(!h.state().canvas.context_menu_open, "Escape closes it");
    // Scripts and agents open it too.
    h.state_mut().run("ui.contextMenu", json!({})).unwrap();
    h.step();
    h.step();
    assert!(h.state().canvas.context_menu_open);
    assert_eq!(h.state().session.doc.plain_text(doc4me_doc::StoryRef::Body), "Kilns fire");
}

#[test]
fn format_painter_single_click_formats_the_target_word_and_finishes() {
    let mut a = app();
    let text = "ORIGEM formatada e DESTINO comum";
    a.run("text.insert", json!({"text": text})).unwrap();
    let mut start = a.session.sel.focus.clone();
    start.off = 0;
    let mut end = start.clone();
    end.off = "ORIGEM".len();
    a.run("caret.set", json!({"pos": start})).unwrap();
    a.run("caret.set", json!({"pos": end, "extend": true})).unwrap();
    for id in ["format.bold", "format.italic", "format.underline"] {
        a.run(id, json!({})).unwrap();
    }
    let source = a.session.doc.para_at(&start).unwrap().props_of_char(0).clone();
    a.run("edit.formatPainter", json!({})).unwrap();
    let mut target = start.clone();
    target.off = text.find("DESTINO").unwrap() + 2;
    let mut h = harness(a);
    h.run_steps(6);
    let caret = h.state_mut().session.layout().caret_on(&target, 0).unwrap();
    let p = canvas::page_to_screen(h.state_mut(), caret.page, caret.x, caret.top + caret.height * 0.5).unwrap();
    h.event(egui::Event::PointerMoved(p));
    h.run_steps(1);
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE });
        h.run_steps(1);
    }
    assert!(h.state().session.painter.is_none(), "one click consumes the non-sticky painter");
    let para = h.state().session.doc.para_at(&target).unwrap();
    let got = para.props_of_char(target.off);
    assert_eq!((&got.bold, &got.italic, &got.underline), (&source.bold, &source.italic, &source.underline));
    assert_eq!(h.state().session.doc.plain_text(doc4me_doc::StoryRef::Body), text);
    assert_ne!(para.props_of_char(text.find("DESTINO").unwrap() + "DESTINO".len()).bold, source.bold, "trailing space stays plain");
    assert_ne!(para.props_of_char(text.len() - 2).bold, source.bold, "surrounding text stays plain");
}

#[test]
fn format_painter_double_click_drag_and_copy_paste_preserve_target_scope() {
    for gesture in ["double", "drag", "commands"] {
        let mut a = app();
        let text = "ORIGEM formatada e DESTINO comum";
        a.run("text.insert", json!({"text": text})).unwrap();
        let mut source_start = a.session.sel.focus.clone();
        source_start.off = 0;
        let mut source_end = source_start.clone();
        source_end.off = "ORIGEM".len();
        a.run("caret.set", json!({"pos": source_start})).unwrap();
        a.run("caret.set", json!({"pos": source_end, "extend": true})).unwrap();
        for id in ["format.bold", "format.italic", "format.underline"] {
            a.run(id, json!({})).unwrap();
        }
        let source = a.session.doc.para_at(&source_start).unwrap().props_of_char(0).clone();
        let mut target_start = source_start.clone();
        target_start.off = text.find("DESTINO").unwrap();
        let mut target_end = target_start.clone();
        target_end.off += "DESTINO".len();
        a.run(if gesture == "commands" { "edit.copyFormat" } else { "edit.formatPainter" }, json!({})).unwrap();
        let mut h = harness(a);
        h.run_steps(6);
        if gesture == "commands" {
            h.state_mut().run("caret.set", json!({"pos": target_start})).unwrap();
            h.state_mut().run("caret.set", json!({"pos": target_end, "extend": true})).unwrap();
            h.state_mut().run("edit.pasteFormat", json!({})).unwrap();
        } else {
            let mut press = target_start.clone();
            if gesture == "double" {
                press.off += 2;
            }
            let caret = h.state_mut().session.layout().caret_on(&press, 0).unwrap();
            let start = canvas::page_to_screen(h.state_mut(), caret.page, caret.x, caret.top + caret.height * 0.5).unwrap();
            let caret = h.state_mut().session.layout().caret_on(&target_end, 0).unwrap();
            let end = canvas::page_to_screen(h.state_mut(), caret.page, caret.x, caret.top + caret.height * 0.5).unwrap();
            h.event(egui::Event::PointerMoved(start));
            h.run_steps(1);
            let clicks = if gesture == "double" { 2 } else { 1 };
            for _ in 0..clicks {
                h.event(egui::Event::PointerButton {
                    pos: start,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                });
                h.run_steps(1);
                let release = if gesture == "drag" {
                    h.event(egui::Event::PointerMoved(end));
                    h.run_steps(2);
                    end
                } else {
                    start
                };
                h.event(egui::Event::PointerButton {
                    pos: release,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                });
                h.run_steps(1);
            }
        }
        assert!(h.state().session.painter.is_none(), "{gesture}: one-use painter must disarm");
        let para = h.state().session.doc.para_at(&target_start).unwrap();
        for off in target_start.off..target_end.off {
            let got = para.props_of_char(off);
            assert_eq!((&got.bold, &got.italic, &got.underline), (&source.bold, &source.italic, &source.underline), "{gesture}: target offset {off}");
        }
        assert_ne!(para.props_of_char(target_end.off).bold, source.bold, "{gesture}: trailing space stays plain");
        assert_ne!(para.props_of_char(text.len() - 2).bold, source.bold, "{gesture}: surrounding text stays plain");
        assert_eq!(h.state().session.doc.plain_text(doc4me_doc::StoryRef::Body), text);
    }
}

/// AutoSave doesn't write over a file another program changed after it was saved here: it
/// says so in the status bar and stops until the user saves.
#[test]
fn autosave_leaves_a_file_another_program_changed() {
    let dir = scratch("autosave-theirs");
    let path = dir.join("shared.docx");
    let mut a = typed();
    a.run("file.save", json!({"path": path.to_string_lossy()})).unwrap();
    assert!(a.autosaves());
    let theirs = doc4me_engine::io::save_bytes("shared.docx", &doc4me_doc::Document::from_text("Theirs")).unwrap();
    std::fs::write(&path, &theirs).unwrap();
    let later = std::time::SystemTime::now() + std::time::Duration::from_secs(10);
    std::fs::File::options().write(true).open(&path).unwrap().set_modified(later).unwrap();
    a.run("text.insert", json!({"text": "More "})).unwrap();
    a.status_msg = None;
    a.autosave_tick(crate::now_ms() + 10_000.0);
    assert_eq!(std::fs::read(&path).unwrap(), theirs, "their changes stay");
    let msg = status_text(&a).unwrap_or_default().to_string();
    assert!(msg.contains("AutoSave") && msg.contains("shared.docx"), "{msg:?}");
    assert!(!a.autosaves(), "AutoSave stops for the file");
    assert!(a.session.dirty);
    let _ = std::fs::remove_dir_all(&dir);
}

/// On the web a followed link's page gets no way back to Doc4Me's tab, and no referrer.
#[test]
fn a_followed_link_opens_without_an_opener() {
    let features: Vec<&str> = crate::NEW_TAB_FEATURES.split(',').collect();
    assert!(features.contains(&"noopener") && features.contains(&"noreferrer"), "{features:?}");
}
