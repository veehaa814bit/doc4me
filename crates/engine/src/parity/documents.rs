//! Several open documents in one session: File › New and Open open beside the others, each
//! document keeps its own text, selection, undo and find state, and work addressed to a document
//! by id lands in that document whichever one is active.

use doc4me_doc::{Document, StoryRef};
use serde_json::{Value, json};

use crate::Session;

fn s() -> Session {
    Session::new(doc4me_doc::Document::new())
}

fn run(s: &mut Session, id: &str, v: Value) -> Value {
    s.run(id, &v).unwrap_or_else(|e| panic!("{id}: {e}"))
}

fn text(s: &Session) -> String {
    s.doc.plain_text(StoryRef::Body)
}

fn ids(s: &Session) -> Vec<u64> {
    s.documents().iter().map(|d| d.id).collect()
}

fn temp_dir(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("doc4me-engine-docs-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn new_opens_another_document_and_each_keeps_its_own_text_and_undo() {
    let mut s = s();
    let a = s.document_id();
    run(&mut s, "text.insert", json!({"text": "Alpha"}));
    run(&mut s, "file.new", json!({}));
    let b = s.document_id();
    assert_ne!(a, b);
    assert_eq!(ids(&s), vec![a, b], "opening order");
    let docs = s.documents();
    assert_eq!(docs.iter().map(|d| (d.title.as_str(), d.active)).collect::<Vec<_>>(), vec![("Document1", false), ("Document2", true)]);
    assert!(docs[0].dirty && !docs[1].dirty);
    assert_eq!(text(&s), "", "the new document is active");
    run(&mut s, "text.insert", json!({"text": "Beta"}));

    s.activate(a).unwrap();
    assert_eq!(text(&s), "Alpha");
    assert_eq!(s.document_id(), a, "ids stay with their documents");
    s.activate(a).unwrap();
    s.activate(b).unwrap();
    assert_eq!(text(&s), "Beta");
    run(&mut s, "file.new", json!({}));
    assert_eq!(s.documents()[2].title, "Document3");
}

/// Undo goes with its document: edit A, edit B, back to A, Undo takes A's edit back and leaves
/// B alone; Redo puts it back. Find state stays with its document too.
#[test]
fn undo_and_find_stay_with_their_document_across_switches() {
    let mut s = s();
    let a = s.document_id();
    run(&mut s, "text.insert", json!({"text": "Alpha"}));
    s.find.query = "Alpha".into();
    let b = s.add_document(doc4me_doc::Document::new()).unwrap();
    assert_eq!(s.find.query, "", "a new document has its own find state");
    run(&mut s, "text.insert", json!({"text": "Beta"}));
    s.find.query = "Beta".into();

    s.activate(a).unwrap();
    assert_eq!(s.find.query, "Alpha");
    run(&mut s, "edit.undo", json!({}));
    assert_eq!(text(&s), "");
    assert_eq!(s.with_document(b, |s| (text(s), s.undo_depth(), s.find.query.clone())).unwrap(), ("Beta".to_string(), 1, "Beta".to_string()));
    run(&mut s, "edit.redo", json!({}));
    assert_eq!(text(&s), "Alpha");
    s.activate(b).unwrap();
    run(&mut s, "edit.undo", json!({}));
    assert_eq!(text(&s), "");
    assert_eq!(s.with_document(a, |s| text(s)).unwrap(), "Alpha");
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn open_replaces_an_untouched_blank_document_and_otherwise_opens_beside() {
    let dir = temp_dir("open");
    let one = dir.join("one.txt");
    let two = dir.join("two.txt");
    std::fs::write(&one, "One").unwrap();
    std::fs::write(&two, "Two").unwrap();

    let mut s = s();
    assert!(s.is_untouched_blank());
    let r = run(&mut s, "file.open", json!({"path": one.to_string_lossy()}));
    assert_eq!(r["alreadyOpen"], false);
    assert_eq!(s.documents().len(), 1, "the untouched blank document was replaced");
    let first = s.document_id();
    assert_eq!(s.documents()[0].title, "one");

    run(&mut s, "file.open", json!({"path": two.to_string_lossy()}));
    assert_eq!(s.documents().len(), 2, "a document with a file stays open");
    let second = s.document_id();
    assert_eq!(text(&s), "Two");

    // The same file again, by another spelling: it becomes the active document.
    let again = dir.join(".").join("one.txt");
    let r = run(&mut s, "file.open", json!({"path": again.to_string_lossy()}));
    assert_eq!((r["alreadyOpen"].as_bool(), r["id"].as_u64()), (Some(true), Some(first)));
    assert_eq!((s.document_id(), s.documents().len()), (first, 2));
    assert_eq!(s.find_open(&two), Some(second));

    // A failed open changes nothing.
    assert!(s.run("file.open", &json!({"path": dir.join("missing.docx").to_string_lossy()})).is_err());
    assert_eq!((ids(&s), s.document_id()), (vec![first, second], first));

    // An edited blank document isn't replaced.
    let mut s = self::s();
    run(&mut s, "text.insert", json!({"text": "x"}));
    run(&mut s, "text.backspace", json!({}));
    assert!(!s.is_untouched_blank());
    run(&mut s, "file.open", json!({"path": one.to_string_lossy()}));
    assert_eq!(s.documents().len(), 2);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn close_activates_the_previous_document_and_the_last_leaves_a_blank_one() {
    let mut s = s();
    let a = s.document_id();
    let b = s.add_document(doc4me_doc::Document::from_text("B")).unwrap();
    let c = s.add_document(doc4me_doc::Document::from_text("C")).unwrap();
    s.activate(b).unwrap();
    s.close_document(b).unwrap();
    assert_eq!((ids(&s), s.document_id()), (vec![a, c], a), "the one opened before it");
    s.close_document(c).unwrap();
    s.close_document(a).unwrap();
    assert_eq!(s.documents().len(), 1);
    assert!(![a, b, c].contains(&s.document_id()));
    assert!(s.is_untouched_blank());
    assert!(s.close_document(a).is_err(), "closed documents are gone");

    // Closing the first makes the next one active.
    let d = s.document_id();
    let e = s.add_document(doc4me_doc::Document::new()).unwrap();
    s.activate(d).unwrap();
    s.close_document(d).unwrap();
    assert_eq!(s.document_id(), e);
}

#[test]
fn close_document_refuses_unsaved_changes_unless_forced() {
    let mut s = s();
    let a = s.document_id();
    run(&mut s, "text.insert", json!({"text": "Draft"}));
    let b = s.add_document(doc4me_doc::Document::new()).unwrap();
    assert!(s.run("file.closeDocument", &json!({"id": a})).is_err());
    assert_eq!(ids(&s), vec![a, b], "still open");
    let r = run(&mut s, "file.closeDocument", json!({}));
    assert_eq!((r["closed"].as_u64(), r["active"].as_u64()), (Some(b), Some(a)));
    let r = run(&mut s, "file.closeDocument", json!({"id": a, "force": true}));
    assert_eq!(r["documents"].as_array().map(Vec::len), Some(1));
    assert!(s.is_untouched_blank());
    for bad in [json!({"id": -1}), json!({"id": "x"}), json!({"id": u64::MAX}), json!({"id": 1.5}), json!({"id": []})] {
        assert!(s.run("file.closeDocument", &bad).is_err(), "{bad}");
    }
    assert_eq!(s.documents().len(), 1);
}

/// Work addressed to a document by id lands in it, whichever document is active, and the active
/// one is left as it was.
#[test]
fn with_document_works_on_the_given_document_and_keeps_the_active_one() {
    let mut s = s();
    let a = s.document_id();
    run(&mut s, "text.insert", json!({"text": "Alpha"}));
    let b = s.add_document(doc4me_doc::Document::new()).unwrap();
    run(&mut s, "text.insert", json!({"text": "Beta"}));
    let (b_rev, b_undo) = (s.rev(), s.undo_depth());

    let r = s.with_document(a, |s| {
        s.run("text.insert", &json!({"text": " more"})).unwrap();
        s.run("edit.advancedFind", &json!({})).ok();
        s.document_id()
    });
    assert_eq!(r.unwrap(), a);
    assert_eq!(s.document_id(), b);
    assert_eq!((text(&s), s.rev(), s.undo_depth()), ("Beta".to_string(), b_rev, b_undo), "B untouched");
    assert_eq!(s.with_document(a, |s| text(s)).unwrap(), "Alpha more");
    assert!(s.ui_requests.iter().all(|q| q.get("open").is_none() || q["document"] == a), "requests name their document: {:?}", s.ui_requests);
    assert!(s.with_document(u64::MAX, |_| ()).is_err());

    // Closing the active document inside leaves the one it ran on active.
    s.with_document(a, |s| s.close_document(b)).unwrap().unwrap();
    assert_eq!(ids(&s), vec![a]);
    assert_eq!(s.document_id(), a);
}

/// Insert a drawing canvas with two shapes in it; the canvas is selected.
fn insert_canvas(s: &mut Session) {
    run(s, "insert.canvas", json!({}));
    for kind in ["rectangle", "ellipse"] {
        run(s, "insert.shape", json!({"kind": kind}));
    }
}

/// The index of the shape picked in the selected drawing canvas.
fn picked(s: &Session) -> Option<usize> {
    crate::cmd::canvas::selected_member(s).map(|(_, i, _)| i)
}

/// A shape picked in a drawing canvas belongs to its document, as the rest of the selection does
/// (#11742): it is still picked after another document was shown, which doesn't get the pick
/// though its own canvas is selected at the same place.
#[test]
fn a_shape_picked_in_a_canvas_stays_with_its_document() {
    let mut s = s();
    let a = s.document_id();
    insert_canvas(&mut s);
    run(&mut s, "select.member", json!({"index": 1}));
    run(&mut s, "file.new", json!({}));
    insert_canvas(&mut s);
    assert_eq!(picked(&s), None, "nothing is picked in the other document");
    s.activate(a).unwrap();
    assert_eq!(picked(&s), Some(1));
}

/// A Read Aloud reading names its document: switching documents stops it, and turning citation
/// skipping on in another document doesn't restart it at the first document's positions there.
#[test]
fn read_aloud_belongs_to_its_document() {
    let mut s = s();
    let a = s.document_id();
    run(&mut s, "text.insert", json!({"text": "One sentence. Another one."}));
    run(&mut s, "caret.docStart", json!({}));
    run(&mut s, "review.readAloud", json!({}));
    assert_eq!(s.read_aloud.document, Some(a));
    let b = s.add_document(doc4me_doc::Document::from_text("Other text.")).unwrap();
    assert_eq!(s.read_aloud.state(), crate::speech::State::Stopped, "the reading of A stopped");
    run(&mut s, "readAloud.skipCitations", json!({"value": false}));
    assert_eq!(s.read_aloud.document, Some(a), "nothing restarted in B");
    run(&mut s, "review.readAloud", json!({}));
    assert_eq!(s.read_aloud.document, Some(b));
}

/// Tests that `view.switchWindows` lists open documents, activates by document ID, and requests switching by window ID.
#[test]
fn switch_windows_lists_and_activates() {
    let mut s = s();
    let a = s.document_id();
    let b = s.add_document(doc4me_doc::Document::new()).unwrap();
    let r = run(&mut s, "view.switchWindows", json!({}));
    let list = r["documents"].as_array().unwrap();
    assert_eq!(
        list.iter().map(|d| (d["id"].as_u64(), d["title"].as_str(), d["active"].as_bool())).collect::<Vec<_>>(),
        vec![(Some(a), Some("Document1"), Some(false)), (Some(b), Some("Document2"), Some(true))]
    );
    assert!(list[0].get("path").is_some() && list[0].get("dirty").is_some());
    run(&mut s, "view.switchWindows", json!({"id": a}));
    assert_eq!(s.document_id(), a);
    s.ui_requests.clear();
    run(&mut s, "view.switchWindows", json!({"window": 1}));
    assert_eq!(s.ui_requests, vec![json!({"window": "switch", "to": 1})]);
    for bad in [json!({"id": 0}), json!({"id": u64::MAX}), json!({"id": -5}), json!({"id": "1"}), json!({"id": 1e300}), json!({"id": {}})] {
        assert!(s.run("view.switchWindows", &bad).is_err(), "{bad}");
        assert_eq!(s.document_id(), a);
    }
    for bad in [json!({"window": "1"}), json!({"window": -1}), json!({"window": {}})] {
        assert!(s.run("view.switchWindows", &bad).is_err(), "{bad}");
    }
    let junk = [json!(null), json!([]), json!({"id": null}), json!({"text": 5})];
    for id in ["view.switchWindows", "file.closeDocument", "file.new"] {
        for j in &junk {
            let _ = s.run(id, j);
            s.clamp_selection();
            let _ = s.layout();
        }
    }
    assert!(!s.documents().is_empty());
}

#[test]
fn document_ids_are_unique_across_sessions_and_replacements() {
    let mut one = s();
    let two = s();
    assert_ne!(one.document_id(), two.document_id());
    let before = one.document_id();
    one.set_document(doc4me_doc::Document::new());
    assert_ne!(one.document_id(), before);
    assert_eq!(ids(&one), vec![one.document_id()], "the replacement takes its place in the list");
}

/// Check spelling as you type is one setting for the app, not one per open document:
/// turned off (File › Options › Proofing) with one document active, it is off
/// in the others too, and switching to another document doesn't turn it back on, so what is saved
/// for the next run is what was chosen, whichever document is active then.
#[test]
fn check_spelling_is_one_setting_for_every_open_document() {
    let mut s = s();
    let a = s.document_id();
    run(&mut s, "file.new", json!({}));
    let b = s.document_id();
    run(&mut s, "file.new", json!({}));
    let c = s.document_id();
    assert!(s.view.proofing);
    s.activate(a).unwrap();
    run(&mut s, "file.options", json!({"checkSpelling": false}));
    for id in [b, c, a] {
        s.activate(id).unwrap();
        assert!(!s.view.proofing, "off in document {id}");
    }
    run(&mut s, "review.proofing", json!({"value": true}));
    for id in [b, c] {
        s.activate(id).unwrap();
        assert!(s.view.proofing, "back on in document {id}");
    }
    // A document opened now starts with the setting as it is.
    run(&mut s, "review.proofing", json!({"value": false}));
    run(&mut s, "file.new", json!({}));
    assert!(!s.view.proofing);
}

#[test]
fn recipient_label_sheets_keep_the_source_and_selected_order() {
    let mut s = Session::new(Document::from_text("Original letter"));
    s.run("text.insert", &json!({"text": "Draft "})).unwrap();
    let original = s.doc.clone();
    let id = s.document_id();
    let rows: Vec<Value> = (0..65).map(|i| json!({"FirstName": format!("Recipient{i:03}")})).collect();
    s.run("mailings.recipients", &json!({"rows": rows})).unwrap();
    s.run(
        "mailings.filterRecipients",
        &json!({"rules": [{"field": "FirstName", "op": "notEqual", "value": "Recipient003"}],
        "sort": [{"field": "FirstName", "descending": true}]}),
    )
    .unwrap();
    let selected = s.run("mailings.editRecipients", &json!({})).unwrap();
    let r = s.run("mailings.labels", &json!({"fromRecipients": true})).unwrap();
    assert_eq!(r["filled"], 64);
    assert_eq!(r["labels"], 90);
    assert_eq!(s.undo_depth(), 0, "labels are a new document");
    let text = s.doc.plain_text(StoryRef::Body);
    let names: Vec<_> = text.split_whitespace().filter(|l| l.starts_with("Recipient")).collect();
    assert_eq!(names, (0..65).rev().filter(|i| *i != 3).map(|i| format!("Recipient{i:03}")).collect::<Vec<_>>());
    s.run("view.switchWindows", &json!({"id": id})).unwrap();
    assert_eq!(s.doc, original, "the original letter stays open and unchanged");
    assert_eq!(s.run("mailings.editRecipients", &json!({})).unwrap(), selected);
    assert_eq!(s.undo_depth(), 1, "the source keeps its edit history");
}

/// Made from a blank document nobody has used, a template may take its place; an edited one, and
/// one with a recipient list, stays open.
#[test]
fn replace_blank_takes_the_place_of_an_unused_document_only() {
    let mut s = s();
    run(&mut s, "file.new", json!({"template": "letter", "replaceBlank": true}));
    assert_eq!(s.documents().len(), 1);
    run(&mut s, "text.insert", json!({"text": "x"}));
    run(&mut s, "file.new", json!({"replaceBlank": true}));
    assert_eq!(s.documents().len(), 2);
    run(&mut s, "mailings.recipients", json!({"csv": "Name\nAda"}));
    run(&mut s, "file.new", json!({"replaceBlank": true}));
    assert_eq!(s.documents().len(), 3, "its recipients are work too");
}

/// Opening documents has a limit, and reaching it changes nothing.
#[test]
fn a_session_keeps_a_limited_number_of_documents() {
    let mut s = s();
    while s.documents().len() < crate::MAX_DOCUMENTS {
        s.add_document(Document::new()).unwrap();
    }
    let active = s.document_id();
    for (id, v) in [("file.new", json!({})), ("mailings.labels", json!({"text": "Ada"}))] {
        assert!(s.run(id, &v).is_err(), "{id}");
        assert_eq!((s.documents().len(), s.document_id()), (crate::MAX_DOCUMENTS, active));
    }
    run(&mut s, "file.closeDocument", json!({}));
    run(&mut s, "file.new", json!({}));
}

/// A document is never saved over the file of another one that is open: the other's next save
/// would undo it. A copy isn't written there either.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn saving_over_another_open_documents_file_is_refused() {
    let dir = temp_dir("save-over");
    let path = dir.join("one.docx");
    let mut s = s();
    run(&mut s, "text.insert", json!({"text": "One"}));
    run(&mut s, "file.save", json!({"path": path.to_string_lossy()}));
    let bytes = std::fs::read(&path).unwrap();
    let one = s.document_id();
    run(&mut s, "file.new", json!({}));
    run(&mut s, "text.insert", json!({"text": "Two"}));
    for v in [json!({"path": dir.join(".").join("one.docx").to_string_lossy()}), json!({"path": path.to_string_lossy(), "copy": true})] {
        assert!(s.run("file.saveAs", &v).unwrap_err().to_string().contains("is open"), "{v}");
    }
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
    assert!(s.dirty && s.path.is_none());
    s.close_document(one).unwrap();
    run(&mut s, "file.saveAs", json!({"path": path.to_string_lossy()}));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A command that ends in another document leaves no undo step in the one it started in, and
/// the state of the first (marks waiting for typing, selection) comes back with it.
#[test]
fn opening_a_document_is_no_edit_of_the_first() {
    let mut s = s();
    run(&mut s, "text.insert", json!({"text": "Alpha"}));
    run(&mut s, "select.all", json!({}));
    let (a, sel, rev, undo) = (s.document_id(), s.sel.clone(), s.rev(), s.undo_depth());
    for (id, v) in [
        ("mailings.envelopes", json!({"delivery": "Ada"})),
        ("mailings.labels", json!({"text": "Ada"})),
        ("review.translateDocument", json!({"paragraphs": [{"path": [0], "text": "Alfa"}]})),
        ("tools.listCommands", json!({})),
        ("tools.autoSummarize", json!({"type": "newDocument"})),
    ] {
        run(&mut s, id, v);
        assert_ne!(s.document_id(), a, "{id}");
        assert!(s.dirty, "{id}: the result is unsaved");
        s.activate(a).unwrap();
        assert_eq!((s.sel.clone(), s.undo_depth(), text(&s)), (sel.clone(), undo, "Alpha".to_string()), "{id}");
        assert_eq!(s.rev(), rev, "{id}: nothing changed");
    }
}

/// What is kept by revision alone never answers for another document: no two documents share one.
#[test]
fn revisions_are_never_shared_between_documents() {
    let mut s = s();
    let mut seen = std::collections::HashSet::new();
    for _ in 0..3 {
        for _ in 0..4 {
            assert!(seen.insert(s.rev()));
            run(&mut s, "text.insert", json!({"text": "a"}));
        }
        run(&mut s, "file.new", json!({}));
    }
}

/// Text typed in Markdown Source reaches its document when another one is shown.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn markdown_source_text_is_applied_before_a_switch() {
    let dir = temp_dir("markdown");
    let path = dir.join("notes.md");
    std::fs::write(&path, "Alpha\n").unwrap();
    let mut s = s();
    run(&mut s, "file.open", json!({"path": path.to_string_lossy()}));
    let a = s.document_id();
    let b = s.add_document(Document::new()).unwrap();
    s.activate(a).unwrap();
    run(&mut s, "view.markdownSource", json!({"value": true}));
    run(&mut s, "view.markdownSourceText", json!({"text": "Typed"}));
    s.activate(b).unwrap();
    assert!(s.md_source.is_none());
    assert!(s.with_document(a, |s| text(s)).unwrap().contains("Typed"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A .docx that holds content in another format (`w:altChunk`, as report generators write) opens
/// with that content in place, as in Word: a web page, RTF and plain text, each where it stands.
#[test]
fn alternative_format_chunks_open_in_place() {
    use std::io::Write;
    let ns = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships""#;
    let rt = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    let p = |t: &str| format!("<w:p><w:r><w:t>{t}</w:t></w:r></w:p>");
    let body = format!(
        r#"{}<w:altChunk r:id="a"/>{}<w:altChunk r:id="b"/><w:altChunk r:id="c"/><w:altChunk r:id="gone"/>{}"#,
        p("Start"),
        p("Middle"),
        p("End")
    );
    let rel = |id: &str, part: &str| format!(r#"<Relationship Id="{id}" Type="{rt}/aFChunk" Target="{part}"/>"#);
    let rels =
        |inner: String| format!(r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{inner}</Relationships>"#);
    let parts = [
        ("[Content_Types].xml", r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="html" ContentType="text/html"/><Default Extension="rtf" ContentType="application/rtf"/><Default Extension="txt" ContentType="text/plain"/></Types>"#.to_string()),
        ("_rels/.rels", rels(format!(r#"<Relationship Id="d" Type="{rt}/officeDocument" Target="word/document.xml"/>"#))),
        ("word/document.xml", format!("<w:document {ns}><w:body>{body}</w:body></w:document>")),
        ("word/_rels/document.xml.rels", rels(rel("a", "a.html") + &rel("b", "b.rtf") + &rel("c", "c.txt") + &rel("gone", "gone.html"))),
        ("word/a.html", "<html><body><p>From the <b>web</b> ภาษาไทย</p><img src='file:///etc/passwd'></body></html>".to_string()),
        ("word/b.rtf", r"{\rtf1\ansi {\i Rich} text\par}".to_string()),
        ("word/c.txt", "Plain text".to_string()),
    ];
    let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, text) in &parts {
        z.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(text.as_bytes()).unwrap();
    }
    let bytes = z.finish().unwrap().into_inner();
    let doc = crate::io::open_bytes("report.docx", &bytes).unwrap();
    let texts: Vec<String> = doc
        .body
        .iter()
        .filter_map(|b| b.as_para())
        .map(|p| p.text.replace(doc4me_doc::para::OBJ, "").trim().to_string())
        .filter(|t| !t.is_empty())
        .collect();
    assert_eq!(texts, ["Start", "From the web ภาษาไทย", "Middle", "Rich text", "Plain text", "End"]);
    let web = doc.body.iter().filter_map(|b| b.as_para()).find(|p| p.text.contains("web")).unwrap();
    assert_eq!(web.props_of_char(web.text.find("web").unwrap()).bold, Some(true));
    // Saved, it is ordinary text: no chunk is left.
    let again = crate::io::open_bytes("again.docx", &doc4me_docx::write(&doc).unwrap()).unwrap();
    assert!(again.body.iter().filter_map(|b| b.as_para()).any(|p| p.text.contains("Rich text")));
}
