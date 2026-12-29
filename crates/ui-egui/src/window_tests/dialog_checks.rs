//! Dialogs that say what is wrong rather than change what was typed, and that keep what they don't
//! show.

use doc4me_engine::Session;
use egui::accesskit::{Role, Toggled};
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use serde_json::{Value, json};

use crate::dialogs::Dialog;
use crate::dialogs_data::DataDialog;
use crate::window_app::{body_text, harness};
use crate::window_rig::{Window, frames};

fn app(text: &str) -> crate::WordApp {
    crate::WordApp::new(Session::new(doc4me_doc::Document::from_text(text)), crate::Services::default())
}

fn open(h: &mut Window, params: Value) {
    h.state_mut().run("ui.dialog", params.clone()).unwrap();
    frames(h, 3);
    assert!(h.state().dialog.is_some(), "{params}");
}

fn modify(h: &mut Window, style: &str) {
    let app = h.state_mut();
    let id = app.session.doc.styles.find(style).unwrap().id.clone();
    app.dialog = Dialog::modify_style(app, &id);
    frames(h, 3);
}

fn press(h: &mut Window, label: &str) {
    h.get_by_role_and_label(Role::Button, label).click();
    frames(h, 4);
}

fn put(h: &mut Window, role: Role, label: &str, text: &str) {
    h.get_by_role_and_label(role, label).click();
    frames(h, 3);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.event(egui::Event::Text(text.into()));
    frames(h, 2);
    h.key_press(egui::Key::Tab);
    frames(h, 3);
}

/// From 3 to 2 used to become 3 to 3 without a word, and 1.9 record 2.
#[test]
fn a_merge_range_without_records_is_refused() {
    let mut a = app("Dear ");
    a.run("mailings.recipients", json!({"csv": "Name\nAda\nAlan\nGrace"})).unwrap();
    a.run("mailings.insertField", json!({"field": "Name"})).unwrap();
    let mut h = harness(a);
    frames(&mut h, 3);
    open(&mut h, json!({"name": "mergeToNew"}));
    let source = h.state().session.document_id();
    put(&mut h, Role::SpinButton, "From:", "3");
    assert!(
        matches!(&h.state().dialog, Some(Dialog::Data(d)) if matches!(**d, DataDialog::Merge { records: 2, from: 3, .. })),
        "{:?}",
        h.state().dialog
    );
    put(&mut h, Role::SpinButton, "To:", "2");
    press(&mut h, "Merge");
    h.get_by_label("There are no records from 3 to 2.");
    assert_eq!(h.state().session.document_id(), source);
    put(&mut h, Role::SpinButton, "From:", "1.9");
    assert!(matches!(&h.state().dialog, Some(Dialog::Data(d)) if matches!(**d, DataDialog::Merge { from: 3, to: 2, .. })), "not rounded");
    put(&mut h, Role::SpinButton, "From:", "2");
    press(&mut h, "Merge");
    assert!(h.state().dialog.is_none());
    assert!(body_text(h.state()).contains("Alan") && !body_text(h.state()).contains("Ada"), "{}", body_text(h.state()));
}

/// OK with nothing changed changes nothing of the style, and what the dialog doesn't show (spacing in
/// lines, indents in characters) outlives a change of something else.
#[test]
fn modify_style_keeps_what_was_left_alone() {
    let mut a = app("One");
    a.run("styles.create", json!({"name": "Lines", "basedOn": "Normal"})).unwrap();
    let para = json!({"spaceBeforeLines": 0.33, "spaceAfterLines": 0.5, "indentLeftChars": 2.0, "indentFirstChars": 1.0, "bidi": true, "align": "distribute"});
    a.run("styles.modify", json!({"style": "Lines", "para": para, "chr": {"spacing": 200.0, "underlineColor": [255, 0, 0]}})).unwrap();
    a.run("styles.create", json!({"name": "Derived", "basedOn": "Lines"})).unwrap();
    let mut h = harness(a);
    frames(&mut h, 3);
    let style = |h: &Window, name: &str| h.state().session.doc.styles.find(name).unwrap().clone();
    for name in ["Lines", "Derived"] {
        let was = style(&h, name);
        modify(&mut h, name);
        for page in ["font", "effects", "position", "indents", "alignment", "flow", "tabs", "borders", "numbering", "general"] {
            if let Some(Dialog::ModifyStyle { form, .. }) = &mut h.state_mut().dialog {
                form.page = page.into();
            }
            frames(&mut h, 2);
        }
        press(&mut h, "OK");
        assert_eq!(style(&h, name), was, "{name}");
        modify(&mut h, name);
        if let Some(Dialog::ModifyStyle { form, .. }) = &mut h.state_mut().dialog {
            form.italic = name == "Lines";
        }
        press(&mut h, "OK");
        assert!(h.state().dialog.is_none(), "{name}");
        let now = style(&h, name);
        assert_eq!((now.chr.italic, &now.para), (Some(name == "Lines"), &was.para), "{name}");
    }
}

/// A name in use closed the dialog with the edits; the underline colour couldn't go back to automatic,
/// nor the character spacing over 100 pt.
#[test]
fn modify_style_says_why_it_refuses() {
    let mut a = app("One");
    a.run("styles.create", json!({"name": "Mine", "basedOn": "Normal"})).unwrap();
    a.run("styles.modify", json!({"style": "Mine", "chr": {"underlineColor": [255, 0, 0]}})).unwrap();
    let mut h = harness(a);
    frames(&mut h, 3);
    modify(&mut h, "Mine");
    let edit = |h: &mut Window, name: &str| {
        if let Some(Dialog::ModifyStyle { form, .. }) = &mut h.state_mut().dialog {
            form.name = name.into();
            form.spacing = 500.0;
            form.underline_color = "auto".into();
        }
        press(h, "OK");
    };
    edit(&mut h, "Normal");
    assert!(h.state().dialog.is_some());
    assert_eq!(h.query_all_by_label_contains("already exists").count(), 2, "in the dialog and on the status bar");
    edit(&mut h, "Ours");
    assert!(h.state().dialog.is_none());
    let style = h.state().session.doc.styles.find("Ours").unwrap();
    assert_eq!((style.chr.spacing, style.chr.underline_color), (Some(500.0), None));
}

#[test]
fn word_count_keeps_its_text_box_setting() {
    let mut a = app("one two three ");
    a.run("insert.textBox", json!({"text": "four five six seven"})).unwrap();
    let mut h = harness(a);
    frames(&mut h, 3);
    const LABEL: &str = "Count words in text boxes and notes";
    let words = |h: &Window, n: &str| {
        let at = h.get_by_label("Words").rect().center().y;
        h.query_all_by_label(n).any(|x| (x.rect().center().y - at).abs() < 2.0)
    };
    open(&mut h, json!({"name": "wordCount"}));
    assert!(words(&h, "7"));
    h.get_by_role_and_label(Role::CheckBox, LABEL).click();
    frames(&mut h, 3);
    assert!(words(&h, "3"));
    h.key_press(egui::Key::Escape);
    frames(&mut h, 3);
    open(&mut h, json!({"name": "wordCount"}));
    assert_eq!(h.get_by_role_and_label(Role::CheckBox, LABEL).accesskit_node().toggled(), Some(Toggled::False));
    // Changed from outside while it is open.
    h.state_mut().run("review.wordCount", json!({"includeTextBoxes": true})).unwrap();
    frames(&mut h, 3);
    assert!(words(&h, "7"));
    assert_eq!(h.get_by_role_and_label(Role::CheckBox, LABEL).accesskit_node().toggled(), Some(Toggled::True));
}

/// The Language dialog opens at the text's language, however it is written, and a letter goes to
/// the next language that starts with it.
#[test]
fn the_language_list_shows_the_texts_language() {
    let mut a = crate::WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::from_text("Text")), crate::Services::default());
    a.run("select.all", serde_json::json!({})).unwrap();
    a.run("review.language", serde_json::json!({"lang": "vi"})).unwrap();
    a.run("ui.dialog", serde_json::json!({"name": "language"})).unwrap();
    let mut h = crate::window_app::harness(a);
    crate::window_rig::frames(&mut h, 4);
    let row = |h: &crate::window_rig::Window, name: &str| h.get_by_label(name).rect();
    let list = h.get_by_label("Mark selected text as:").rect().bottom()..=h.get_by_label("Whole document").rect().top();
    assert!(list.contains(&row(&h, "Vietnamese").center().y), "{:?} in {list:?}", row(&h, "Vietnamese"));
    for name in ["Tamil", "Thai", "Turkish", "Tamil", "Thai"] {
        h.event(egui::Event::Text("t".into()));
        crate::window_rig::frames(&mut h, 4);
        assert!(list.contains(&row(&h, name).center().y), "{name}");
    }
    h.get_by_label("OK").click();
    crate::window_rig::frames(&mut h, 3);
    let state = h.state_mut().run("format.state", serde_json::json!({})).unwrap();
    assert_eq!(state["lang"], "th-TH");
}
