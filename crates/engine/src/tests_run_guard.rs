//! What a failed command puts back when the failure comes after the command did its work: in the
//! work that follows it, in the check of a protected document or in the write of the Normal
//! template. The panics are injected.

use std::sync::Arc;

use doc4me_doc::{Document, Pos, StoryRef};
use serde_json::{Value, json};

use crate::normal_template::{MemoryStore, NormalStore};
use crate::session::PANIC_AFTER_COMMAND;
use crate::{CmdResult, CommandSpec, Registry, Selection, Session};

fn run(s: &mut Session, id: &str, v: Value) -> Value {
    s.run(id, &v).unwrap_or_else(|e| panic!("{id}: {e}"))
}

/// Runs a command whose after-work panics: the message of the error.
fn refused(s: &mut Session, id: &str, v: Value) -> String {
    PANIC_AFTER_COMMAND.with(|f| f.set(true));
    let e = s.run(id, &v).map(|r| panic!("{id}: {r}")).unwrap_err().to_string();
    PANIC_AFTER_COMMAND.with(|f| f.set(false));
    e
}

fn add(s: &mut Session, spec: CommandSpec) {
    let mut specs = s.registry.all().to_vec();
    specs.push(spec);
    s.registry = Arc::new(Registry::new(specs));
}

fn body(s: &Session) -> String {
    s.doc.plain_text(StoryRef::Body).trim_end_matches('\n').to_string()
}

/// The document, the caret, the undo and redo steps, the unsaved flag, Repeat and Go Back.
fn state(s: &Session) -> (Document, Selection, Vec<String>, Option<String>, bool, Option<(String, Value)>) {
    (
        s.doc.clone(),
        s.sel.clone(),
        s.undo_history().into_iter().map(String::from).collect(),
        s.redo_label().map(String::from),
        s.dirty,
        s.last_command.clone(),
    )
}

#[test]
fn a_panic_after_an_edit_takes_the_edit_back() {
    let mut s = Session::new(Document::from_text("หนึ่ง\nสอง"));
    run(&mut s, "caret.docEnd", json!({}));
    run(&mut s, "text.insert", json!({"text": "สาม"}));
    run(&mut s, "format.bold", json!({"value": true}));
    run(&mut s, "text.insert", json!({"text": "สี่"}));
    run(&mut s, "edit.undo", json!({}));
    s.dirty = false;
    let before = state(&s);
    let rev = s.rev();
    for (id, params) in [
        ("text.insert", json!({"text": "ห้า"})),
        ("text.newParagraph", json!({})),
        ("document.setText", json!({"text": "x"})),
        ("insert.table", json!({"rows": 2, "cols": 2})),
        ("insert.equation", json!({"linear": "x+y"})),
    ] {
        let e = refused(&mut s, id, params);
        assert!(e.contains("injected panic") && e.contains(id), "{id}: {e}");
        assert_eq!(s.status, e, "{id}");
        assert_eq!(state(&s), before, "{id}");
        assert!(s.math.is_none(), "{id}: no equation that isn't there is being edited");
        assert_ne!(s.rev(), rev, "{id}: a layout made on the way isn't used again");
    }
    // The session goes on: typing, Undo and Redo as if nothing had been tried.
    run(&mut s, "edit.redo", json!({}));
    assert_eq!(body(&s), "หนึ่ง\nสองสามสี่");
    run(&mut s, "text.insert", json!({"text": "."}));
    assert_eq!(body(&s), "หนึ่ง\nสองสามสี่.");
}

#[test]
fn a_panic_after_an_edit_leaves_no_macro_step_and_no_step_to_join() {
    let mut s = Session::new(Document::new());
    run(&mut s, "tools.recordMacro", json!({"name": "m"}));
    run(&mut s, "text.insert", json!({"text": "a"}));
    refused(&mut s, "text.newParagraph", json!({}));
    refused(&mut s, "caret.docStart", json!({}));
    assert_eq!(s.recording.as_ref().unwrap().1.len(), 1);
    assert_eq!(s.sel, Selection::caret(Pos::body(0, 1)), "a caret command that failed didn't move");
    // Later frames of a drag that failed at its start make a step of their own.
    run(&mut s, "text.newParagraph", json!({}));
    let steps = s.undo_depth();
    refused(&mut s, "para.align", json!({"value": "center"}));
    s.join_next_undo();
    run(&mut s, "para.align", json!({"value": "right"}));
    assert_eq!(s.undo_depth(), steps + 1);
}

/// What the front end was asked for by a command that failed doesn't happen; what waited stays.
#[test]
fn a_panic_after_close_asks_for_no_close() {
    let mut s = Session::new(Document::from_text("Text"));
    s.push_ui_request(json!({"open": "font"}));
    run(&mut s, "file.close", json!({}));
    assert!(s.ui_requests.len() == 2 && s.ui_requests[0] == json!({"open": "font"}), "{:?}", s.ui_requests);
    s.ui_requests.truncate(1);
    add(&mut s, CommandSpec::new("test.closeStep", "Close", "Test", |s, _| s.run("file.close", &json!({}))));
    for id in ["file.close", "test.closeStep"] {
        refused(&mut s, id, json!({}));
        assert_eq!(s.ui_requests, [json!({"open": "font"})], "{id}");
    }
    for i in 0..crate::session::MAX_UI_REQUESTS {
        s.push_ui_request(json!({"request": i}));
    }
    let full = s.ui_requests.clone();
    refused(&mut s, "file.close", json!({}));
    assert_eq!(s.ui_requests, full, "a full queue keeps its oldest request");
}

/// A Paste Special request holds the clipboard: a newer one takes its place, one that failed doesn't.
#[test]
fn only_the_newest_paste_special_waits() {
    let mut s = Session::new(Document::from_text("Text"));
    run(&mut s, "edit.pasteSpecial", json!({"text": "first"}));
    let waiting = s.ui_requests.clone();
    assert_eq!(waiting.len(), 1);
    refused(&mut s, "edit.pasteSpecial", json!({"text": "second"}));
    assert_eq!(s.ui_requests, waiting);
    run(&mut s, "edit.pasteSpecial", json!({"text": "third"}));
    assert_eq!(s.ui_requests.len(), 1);
    assert_eq!(s.ui_requests[0]["text"], "third");
}

/// The template is a file nothing takes back: it is written last, and what a failed command wanted
/// in it isn't left for the next one.
#[test]
fn a_panic_after_set_as_default_never_writes_the_template() {
    let store = MemoryStore::new();
    let mut s = Session::new(Document::from_text("Some text"));
    s.normal_store = Some(store.clone());
    let styles = s.doc.styles.clone();
    for (id, params) in
        [("format.setDefault", json!({"props": {"font": "Georgia"}})), ("layout.setDefault", json!({})), ("design.setDefault", json!({}))]
    {
        refused(&mut s, id, params);
        assert!(NormalStore::load(&*store).unwrap().is_none(), "{id}");
        assert!(s.pending_template.is_empty(), "{id}");
        run(&mut s, "text.insert", json!({"text": "x"}));
        assert!(NormalStore::load(&*store).unwrap().is_none(), "{id}: the next command writes no template");
    }
    assert_eq!(s.doc.styles, styles);
    run(&mut s, "format.setDefault", json!({"props": {"font": "Georgia"}}));
    assert!(NormalStore::load(&*store).unwrap().is_some());
}

/// A template that can't be written.
struct ReadOnly;

impl NormalStore for ReadOnly {
    fn load(&self) -> Result<Option<Vec<u8>>, String> {
        Ok(None)
    }
    fn save(&self, _: &[u8]) -> Result<(), String> {
        Err("read-only".into())
    }
    fn reset(&self) -> Result<(), String> {
        Err("read-only".into())
    }
}

#[test]
fn a_failed_template_write_takes_back_what_followed_the_command_too() {
    let mut s = Session::new(Document::from_text("One\nTwo"));
    s.normal_store = Some(Arc::new(ReadOnly));
    run(&mut s, "text.insert", json!({"text": "x"}));
    run(&mut s, "caret.docEnd", json!({}));
    let before = state(&s);
    let e = s.run("format.setDefault", &json!({"props": {"font": "Georgia"}})).unwrap_err().to_string();
    assert!(e.contains("read-only"), "{e}");
    assert_eq!(state(&s), before);
    run(&mut s, "caret.docStart", json!({}));
    assert_eq!(s.go_back(), Some(Pos::body(0, 1)), "Go Back still names the edit before the failed command");
}

/// Undo, Redo and a restored version have no document to go back to: what they did stays, with the
/// caret at a place that is there.
#[test]
fn a_panic_after_undo_redo_or_a_restored_version_leaves_a_valid_caret() {
    let (short, long) = (json!({"text": "ab"}), json!({"text": "One\nTwo\nThree"}));
    for (id, params) in
        [("edit.undo", json!({})), ("edit.undoTo", json!({"count": 1})), ("edit.redo", json!({})), ("file.versions", json!({"restore": 0}))]
    {
        let mut s = Session::new(Document::new());
        if id == "edit.redo" {
            run(&mut s, "document.setText", long.clone());
            run(&mut s, "document.setText", short.clone());
            run(&mut s, "edit.undo", json!({}));
        } else {
            run(&mut s, "document.setText", short.clone());
            run(&mut s, "file.versions", json!({"save": "short"}));
            run(&mut s, "document.setText", long.clone());
        }
        run(&mut s, "caret.docEnd", json!({}));
        refused(&mut s, id, params);
        assert!(s.doc.para_at(&s.sel.focus).is_some() && s.doc.para_at(&s.sel.anchor).is_some(), "{id}: {:?}", s.sel);
        run(&mut s, "caret.docEnd", json!({}));
        let was = body(&s);
        run(&mut s, "text.insert", json!({"text": "c"}));
        assert_eq!(body(&s), format!("{was}c"), "{id}");
    }
}

/// A command that opened a document and failed later closes it again, unless its text is nowhere
/// else; the document it started in is as it was.
#[test]
fn a_panic_after_opening_a_document_goes_back() {
    let mut s = Session::new(Document::from_text("First"));
    run(&mut s, "text.insert", json!({"text": "The "}));
    let home = s.document_id();
    let before = state(&s);
    refused(&mut s, "file.new", json!({}));
    assert_eq!((s.document_id(), s.documents().len()), (home, 1));
    assert_eq!(state(&s), before);
    add(
        &mut s,
        CommandSpec::new("test.newAndType", "New", "Test", |s, _| {
            s.run("file.new", &json!({}))?;
            s.run("text.insert", &json!({"text": "Typed"}))?;
            // Not for the steps above, which are commands of their own.
            PANIC_AFTER_COMMAND.with(|f| f.set(true));
            Ok(json!({}))
        }),
    );
    assert!(s.run("test.newAndType", &json!({})).is_err());
    assert_eq!((s.document_id(), s.documents().len()), (home, 2), "what was typed is in no file");
    assert_eq!(state(&s).0, before.0);
    let other = s.documents().iter().map(|d| d.id).find(|id| *id != home).unwrap();
    s.activate(other).unwrap();
    assert_eq!(body(&s), "Typed");
}

/// A command keeps its own change to the template when one it ran fails after its work.
#[test]
fn a_nested_failure_leaves_the_outer_command_as_it_was() {
    fn outer(s: &mut Session, _: &Value) -> CmdResult {
        s.run("para.setDefault", &json!({"props": {"spaceAfter": 30.0}}))?;
        s.push_ui_request(json!({"open": "font"}));
        PANIC_AFTER_COMMAND.with(|f| f.set(true));
        assert!(s.run("format.setDefault", &json!({"props": {"font": "Georgia"}})).is_err());
        assert_eq!(s.pending_template.len(), 1);
        Ok(json!({}))
    }
    let store = MemoryStore::new();
    let mut s = Session::new(Document::from_text("Text"));
    s.normal_store = Some(store.clone());
    add(&mut s, CommandSpec::new("test.outer", "Outer", "Test", outer));
    run(&mut s, "test.outer", json!({}));
    let saved = crate::normal_template::parse(&NormalStore::load(&*store).unwrap().unwrap()).unwrap();
    assert_eq!(saved.styles.default_para.space_after, Some(30.0));
    assert_ne!(saved.styles.default_chr.font.as_deref(), Some("Georgia"));
    assert_eq!(s.ui_requests, [json!({"open": "font"})]);
}

/// A panic in what says whether a command can run is an error too, and nothing counts as running
/// afterwards: a later Set As Default is written.
#[test]
fn a_panic_before_a_command_is_an_error() {
    let store = MemoryStore::new();
    let mut s = Session::new(Document::from_text("Text"));
    s.normal_store = Some(store.clone());
    add(&mut s, CommandSpec::new("test.panics", "Panics", "Test", |_, _| panic!("in the command")));
    add(&mut s, CommandSpec::new("test.checkPanics", "Check", "Test", |_, _| Ok(json!({}))).when(|_| panic!("in the check")));
    let before = state(&s);
    for (id, what) in [("test.checkPanics", "in the check"), ("test.panics", "in the command")] {
        let e = s.run(id, &json!({})).unwrap_err().to_string();
        assert!(e.contains(what) && e.contains(id), "{e}");
        assert_eq!(state(&s), before, "{id}");
    }
    run(&mut s, "format.setDefault", json!({"props": {"font": "Georgia"}}));
    assert!(NormalStore::load(&*store).unwrap().is_some());
}

/// A search limited to a selection follows an edit; one that is taken back leaves its matches.
#[test]
fn a_panic_after_an_edit_keeps_the_find_results_in_a_selection() {
    let mut s = Session::new(Document::from_text("cat cat"));
    run(&mut s, "select.range", json!({"anchor": Pos::body(0, 4), "focus": Pos::body(0, 7)}));
    run(&mut s, "edit.advancedFind", json!({"text": "cat", "in": "selection"}));
    run(&mut s, "caret.docStart", json!({}));
    let found = s.find_results().to_vec();
    assert_eq!(found, [(Pos::body(0, 4), Pos::body(0, 7))]);
    for (id, params) in [("text.insert", json!({"text": "a "})), ("document.setText", json!({"text": "gone"}))] {
        refused(&mut s, id, params);
        assert_eq!(s.find_results(), found, "{id}");
    }
    run(&mut s, "text.insert", json!({"text": "a "}));
    assert_eq!(s.find_results(), [(Pos::body(0, 6), Pos::body(0, 9))]);
}

/// Restrict Editing to tracked changes turns tracking on for an edit; a failed one leaves it off.
#[test]
fn a_panic_after_an_edit_turns_forced_tracking_off_again() {
    let mut s = Session::new(Document::from_text("Some text"));
    s.doc.settings.protection = Some("trackedChanges".into());
    let before = s.doc.clone();
    assert!(!before.settings.track_changes);
    refused(&mut s, "text.insert", json!({"text": "lost"}));
    assert_eq!(s.doc, before);
    run(&mut s, "text.insert", json!({"text": "kept"}));
    assert!(s.doc.settings.track_changes);
}

/// Bold with nothing selected in an equation waits at its caret; a failed one doesn't.
#[test]
fn a_panic_after_bold_in_an_equation_leaves_no_bold_waiting() {
    let mut s = Session::new(Document::new());
    run(&mut s, "insert.equation", json!({"linear": "x+y"}));
    let before = s.math.clone();
    assert!(before.is_some());
    refused(&mut s, "format.bold", json!({}));
    assert_eq!(s.math, before);
    run(&mut s, "format.bold", json!({}));
    assert_ne!(s.math, before, "without the panic Bold waits");
}
