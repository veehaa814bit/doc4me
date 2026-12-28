//! Tests that came with WordCraft 9c2d5b45, from `crates/engine/src/cmd/tools/tests.rs`.
#[allow(unused_imports)] // PRE
use super::*;
#[allow(unused_imports)]
use crate::{CmdError, Selection};
#[allow(unused_imports)]
use doc4me_doc::RevisionKind;
#[allow(unused_imports)]
use doc4me_doc::para::InlineObject;
#[allow(unused_imports)]
use doc4me_doc::props::Align;
#[allow(unused_imports)]
use doc4me_doc::{Block, CharProps, Document, Paragraph, Path, para_block};
/// Inspect Document's Remove All is one undo step: one Undo brings back the comments, tracked
/// changes, header and footer it removed, and one Redo removes them all again.
#[test]
fn inspect_remove_all_is_one_undo_step() {
    let mut s = Session::new(Document::from_text("Body text"));
    s.run("insert.header", &json!({"text": "Head"})).unwrap();
    s.run("insert.footer", &json!({"text": "Foot"})).unwrap();
    s.run("insert.closeHeader", &json!({})).unwrap();
    s.run("select.text", &json!({"text": "Body"})).unwrap();
    s.run("review.newComment", &json!({"text": "Check"})).unwrap();
    s.run("review.trackChanges", &json!({"value": true})).unwrap();
    s.run("caret.docEnd", &json!({})).unwrap();
    s.run("text.insert", &json!({"text": " added"})).unwrap();
    s.run("review.trackChanges", &json!({"value": false})).unwrap();
    let before = s.doc.clone();
    let has_revision = |d: &Document| {
        d.para_paths(StoryRef::Body).iter().any(|p| d.para(StoryRef::Body, p).is_some_and(|x| x.runs.iter().any(|r| r.props.ins.is_some())))
    };
    let has_hf = |d: &Document| d.last_section.headers.default.is_some() || d.last_section.footers.default.is_some();
    assert!(!before.comments.is_empty() && has_revision(&before) && has_hf(&before));
    let steps = s.undo_labels().len();

    s.run("file.inspect", &json!({"remove": ["comments", "revisions", "headers"]})).unwrap();
    let after = s.doc.clone();
    assert!(after.comments.is_empty() && !has_revision(&after) && !has_hf(&after), "Remove All left content behind");
    assert_eq!(s.undo_labels().len(), steps + 1, "undo steps added by Remove All: {:?}", s.undo_labels());

    s.run("edit.undo", &json!({})).unwrap();
    assert!(s.doc == before, "one Undo restores everything removed");
    s.run("edit.redo", &json!({})).unwrap();
    assert!(s.doc == after, "one Redo removes it all again");
}

/// Remove All for headers and footers takes every slot of every section, wherever the caret is: it
/// is no first-page-only removal when the caret sits in a first-page header or footer. The parts go
/// too, so a second inspection finds none.
#[test]
fn inspect_remove_headers_ignores_the_caret_and_drops_the_parts() {
    for caret_in_header in [true, false] {
        let mut s = Session::new(Document::from_text("Body text"));
        s.run("insert.header", &json!({"text": "Head"})).unwrap();
        s.run("insert.footer", &json!({"text": "Foot"})).unwrap();
        s.run("insert.closeHeader", &json!({})).unwrap();
        s.run("layout.differentFirstPage", &json!({"value": true})).unwrap();
        // The first-page ones, last the one the caret ends in.
        let order = if caret_in_header { [false, true] } else { [true, false] };
        for header in order {
            s.sel = Selection::caret(s.doc.start_of(StoryRef::Body));
            s.run(if header { "insert.header" } else { "insert.footer" }, &json!({"text": "First"})).unwrap();
            if header != caret_in_header {
                s.run("insert.closeHeader", &json!({})).unwrap();
            }
        }
        let sec = &s.doc.last_section;
        assert!(sec.headers.first.is_some() && sec.headers.default.is_some() && sec.footers.first.is_some() && sec.footers.default.is_some());
        assert!(matches!(s.sel.focus.story, StoryRef::Part(_)), "the caret is in a first-page header or footer");

        let found = s.run("file.inspect", &json!({})).unwrap();
        assert_eq!(found["found"]["headers"], 4);
        let steps = s.undo_labels().len();
        let before = s.doc.clone();
        let out = s.run("file.inspect", &json!({"remove": ["headers"]})).unwrap();
        assert_eq!(out["removed"], json!(["headers"]));
        let sec = &s.doc.last_section;
        for set in [&sec.headers, &sec.footers] {
            assert_eq!((set.default, set.first, set.even), (None, None, None), "caret in header: {caret_in_header}");
        }
        assert!(s.doc.parts.values().all(|p| !matches!(p.kind, doc4me_doc::PartKind::Header | doc4me_doc::PartKind::Footer)));
        assert_eq!(s.sel.focus.story, StoryRef::Body, "the caret leaves the removed part");
        assert_eq!(s.run("file.inspect", &json!({})).unwrap()["found"]["headers"], 0);
        assert_eq!(s.undo_labels().len(), steps + 1);
        s.run("edit.undo", &json!({})).unwrap();
        assert!(s.doc == before, "one Undo brings the headers and footers back");
    }
}

/// A slot whose part is already gone is cleared and counts as a change; nothing to clear is none.
#[test]
fn removing_all_headers_counts_a_dangling_slot() {
    let mut doc = Document::from_text("Body");
    assert!(!crate::cmd::insert::remove_all_headers_footers(&mut doc));
    doc.last_section.footers.first = Some(9999);
    assert!(crate::cmd::insert::remove_all_headers_footers(&mut doc));
    assert_eq!(doc.last_section.footers.first, None);
    assert!(!crate::cmd::insert::remove_all_headers_footers(&mut doc));
}

/// A section slot that names a note clears, but the note stays: only headers and footers go.
#[test]
fn removing_all_headers_keeps_a_note_a_slot_names() {
    let mut doc = Document::from_text("Body");
    let note = doc.add_part(doc4me_doc::PartKind::Footnote, vec![std::sync::Arc::new(Block::Para(Paragraph::with_text("Note", Default::default())))]);
    doc.last_section.headers.first = Some(note);
    assert!(crate::cmd::insert::remove_all_headers_footers(&mut doc));
    assert_eq!(doc.last_section.headers.first, None);
    assert!(doc.parts.get(&note).is_some_and(|p| p.kind == doc4me_doc::PartKind::Footnote), "the note is still there");
}

#[test]
fn compare_counts_new_formatting_but_keeps_identical_pending_changes() {
    use doc4me_doc::props::PropChange;
    use doc4me_doc::{Path, Revision};

    let text = "Run\nMark\nParagraph";
    let mut doc = Document::from_text(text);
    doc.revisions.push(Revision::new(RevisionKind::Format, "First", "2026-01-02T03:04:05Z"));
    let p = doc.para_mut(StoryRef::Body, &Path::top(0)).unwrap();
    p.format(0, p.len(), &|c| {
        c.fmt_change = PropChange::boxed(0, c.formatting());
        c.bold = Some(true);
    })
    .unwrap();
    let mark = &mut doc.para_mut(StoryRef::Body, &Path::top(1)).unwrap().mark;
    mark.fmt_change = PropChange::boxed(0, mark.formatting());
    mark.italic = Some(true);
    let props = &mut doc.para_mut(StoryRef::Body, &Path::top(2)).unwrap().props;
    props.fmt_change = PropChange::boxed(0, props.formatting());
    props.keep_next = Some(true);

    let path = std::env::temp_dir().join(format!("wc-compare-pending-{}.docx", std::process::id()));
    crate::io::save_path(&path, &doc).unwrap();
    let mut identical = Session::new(crate::io::open_path(&path).unwrap());
    let mut plain = Session::new(Document::from_text(text));
    let params = json!({"path": path.to_string_lossy(), "author": "Reviewer"});
    let same = identical.run("review.compare", &params).unwrap();
    let changed = plain.run("review.compare", &params).unwrap();
    let _ = std::fs::remove_file(path);

    assert_eq!(same["changes"], 0, "restoring the original's revisions is not a difference");
    assert_eq!(changed["changes"], 3, "three different paragraphs can share one comparison revision");
    for (s, author) in [(&mut identical, "First"), (&mut plain, "Reviewer")] {
        let run = s.doc.body[0].as_para().unwrap().props_of_char(0);
        let mark = &s.doc.body[1].as_para().unwrap().mark;
        let props = &s.doc.body[2].as_para().unwrap().props;
        for id in [run.fmt_change.as_ref().unwrap().rev, mark.fmt_change.as_ref().unwrap().rev, props.fmt_change.as_ref().unwrap().rev] {
            assert_eq!(s.doc.revisions[id as usize].author, author);
        }
        s.run("review.rejectAll", &json!({})).unwrap();
        assert_ne!(s.doc.body[0].as_para().unwrap().props_of_char(0).bold, Some(true));
        assert_ne!(s.doc.body[1].as_para().unwrap().mark.italic, Some(true));
        assert_ne!(s.doc.body[2].as_para().unwrap().props.keep_next, Some(true));
    }
}

#[test]
fn repeat_and_macro_keep_only_successful_commands() {
    let mut s = Session::new(Document::new());
    s.run("tools.recordMacro", &json!({"name":"greeting"})).unwrap();
    s.run("text.insert", &json!({"text":"Hi "})).unwrap();
    assert!(matches!(s.run("insert.field", &json!({"instr":""})), Err(crate::CmdError::Params(_))));
    assert!(matches!(s.run("select.text", &json!({"text":"Missing"})), Err(crate::CmdError::Failed(_))));
    let recorded = s.run("tools.recordMacro", &json!({})).unwrap();
    assert_eq!(recorded["steps"], 1);
    s.run("edit.repeat", &json!({})).unwrap();
    s.run("tools.macros", &json!({"run":"greeting"})).unwrap();
    assert_eq!(s.doc.plain_text(StoryRef::Body), "Hi Hi Hi ");
}

#[test]
fn macro_failure_reports_completed_commands_and_stops() {
    let mut s = Session::new(Document::new());
    let steps = json!([
        {"command": "text.insert", "params": {"text": "first"}},
        {"command": "tools.macros", "params": {"run": "m"}},
        {"command": "text.insert", "params": {"text": " second"}},
        {"command": "missing.command"},
        {"command": "text.insert", "params": {"text": " third"}}
    ]);
    s.run("tools.macros", &json!({"define": {"name": "m", "steps": steps}})).unwrap();
    let error = s.run("tools.macros", &json!({"run": "m"})).unwrap_err().to_string();
    assert!(error.contains("2 completed") && error.contains("step 4") && error.contains("missing.command"), "{error}");
    assert_eq!(s.doc.plain_text(StoryRef::Body), "first second");
}

#[test]
fn macro_failure_says_documents_it_opened_are_closed() {
    let mut s = Session::new(Document::new());
    let home = s.documents()[0].id;
    let steps = json!([
        {"command": "text.insert", "params": {"text": "kept"}},
        {"command": "file.new"},
        {"command": "text.insert", "params": {"text": "lost"}},
        {"command": "missing.command"}
    ]);
    s.run("tools.macros", &json!({"define": {"name": "m", "steps": steps}})).unwrap();
    let error = s.run("tools.macros", &json!({"run": "m"})).unwrap_err().to_string();
    assert!(error.contains("3 completed") && error.contains("documents the completed steps opened are closed again"), "{error}");
    assert_eq!(s.documents().iter().map(|d| d.id).collect::<Vec<_>>(), [home]);
    assert_eq!(s.doc.plain_text(StoryRef::Body), "kept");
}

#[test]
fn macro_failure_does_not_claim_closure_when_the_starting_document_is_gone() {
    let mut s = Session::new(Document::new());
    let home = s.documents()[0].id;
    let steps = json!([
        {"command": "file.closeDocument", "params": {"id": home, "force": true}},
        {"command": "text.insert", "params": {"text": "stays"}},
        {"command": "missing.command"}
    ]);
    s.run("tools.macros", &json!({"define": {"name": "m", "steps": steps}})).unwrap();
    let error = s.run("tools.macros", &json!({"run": "m"})).unwrap_err().to_string();
    assert!(error.contains("2 completed") && !error.contains("closed again"), "{error}");
    assert!(!s.is_open(home));
    assert_eq!(s.doc.plain_text(StoryRef::Body), "stays", "the document the macro left open keeps its edit");
}

/// #12100: a matched word can carry a different separator on the revised
/// side. Resolving a nearby word edit must still recover both documents.
#[test]
fn compare_ignored_separator_change_survives_accept_and_reject() {
    let tmp = TempTestDir::new("wc-compare-separators");
    let path = tmp.path("revised.docx");
    for (before, after, case_changes) in [
        ("start old \t same", "start new  same", true),
        ("start old same end", "start new same\t end", true),
        ("start old same\t end", "start new same end", true),
        ("start old same\tend", "start new same\t end", true),
        ("start old same\t end", "start new same\tend", true),
        ("start old same\u{a0} end", "start new same\t end", true),
        ("start old same\tend", "start new same\t\tend", true),
        ("start old same\t\tend", "start new same\tend", true),
        ("start old same\u{a0}end", "start new same\tend", true),
        ("start old \tsame end", "start new \t\tsame end", true),
        ("start old same\tend", "start new \tsame\u{a0}end", true),
        ("start old \tsame\tx\u{a0}end\t ", "start new same\t\tx\tend ", true),
        ("start old \u{212a}same\tend", "start new ksame\u{a0}end", false),
        // Case is ignored too, so the word is the revised one on both resolutions.
        ("start old Same end", "start new same\t end", false),
        ("start old Same\t end", "start new same end", false),
        // The Kelvin sign folds to a one-byte letter, so the two words differ in byte length.
        ("start old \u{212a}same end", "start new ksame\t end", false),
    ] {
        // Without case changes the word's case is the revised one even after Reject All.
        let before_rejected = if case_changes { before.to_string() } else { before.to_lowercase() };
        let mut original = Document::from_text(before);
        let Block::Para(para) = Arc::make_mut(&mut original.body[0]) else { panic!("expected a paragraph") };
        para.format(0, para.len(), &|c| c.bold = Some(true)).unwrap();
        let mut revised = Document::from_text(after);
        let Block::Para(para) = Arc::make_mut(&mut revised.body[0]) else { panic!("expected a paragraph") };
        let at = after.find("same").unwrap();
        para.format(at, at + "same".len(), &|c| c.italic = Some(true)).unwrap();
        crate::io::save_path(&path, &revised).unwrap();
        for (command, expected, bold) in [("review.rejectAll", before_rejected.as_str(), true), ("review.acceptAll", after, false)] {
            let mut s = Session::new(original.clone());
            s.run(
                "review.compare",
                &json!({"path": path.to_string_lossy(), "level": "word", "whiteSpace": false, "caseChanges": case_changes, "formatting": true}),
            )
            .unwrap();
            // Without the space after a tab, the word tokenizer keeps "same\tend"
            // together. Only check the matched word when both sides split here.
            if before.ends_with(" end") == after.ends_with(" end") {
                let p = s.doc.body[0].as_para().unwrap();
                let word = p.run_ranges().find(|(range, _)| p.text[range.clone()].contains("same")).unwrap().1;
                assert!(word.ins.is_none() && word.del.is_none(), "{before:?} → {after:?}");
            }
            s.run(command, &json!({})).unwrap();
            let p = s.doc.body[0].as_para().unwrap();
            assert_eq!(p.plain_text(), expected, "{command}: {before:?} → {after:?}");
            assert!(p.run_ranges().all(|(_, props)| props.bold.unwrap_or(false) == bold), "{command}: {before:?} → {after:?}");
            assert_eq!(p.run_ranges().find(|(range, _)| p.text[range.clone()].contains("same")).unwrap().1.italic.unwrap_or(false), !bold);
        }
    }
}

/// #12189: A tab and a space match as individual characters when whitespace
/// is ignored, including when Compare selects character level for CJK text.
#[test]
fn compare_ignored_separator_at_character_level() {
    for (before, after, mut options) in
        [("start old same\tend", "start new same end", json!({"level": "character"})), ("会议改到周三\t下午。", "会议改到周四 下午。", json!({}))]
    {
        options["text"] = json!(after);
        options["whiteSpace"] = json!(false);
        for (command, expected) in [("review.rejectAll", before), ("review.acceptAll", after)] {
            let mut s = Session::new(Document::from_text(before));
            s.run("review.compare", &options).unwrap();
            s.run(command, &json!({})).unwrap();
            assert_eq!(s.doc.plain_text(StoryRef::Body), expected, "{command}: {before:?} → {after:?}");
        }
    }
}

#[test]
fn compare_plain_text_separator_change_keeps_original_formatting() {
    let mut original = Document::from_text("start old same end");
    let Block::Para(para) = Arc::make_mut(&mut original.body[0]) else { panic!("expected a paragraph") };
    para.format(0, para.len(), &|c| c.bold = Some(true)).unwrap();
    for (command, expected) in [("review.rejectAll", "start old same end"), ("review.acceptAll", "start new same\t end")] {
        let mut s = Session::new(original.clone());
        s.run("review.compare", &json!({"text": "start new same\t end", "level": "word", "whiteSpace": false})).unwrap();
        s.run(command, &json!({})).unwrap();
        let p = s.doc.body[0].as_para().unwrap();
        assert_eq!(p.plain_text(), expected, "{command}");
        // The word edit itself follows the plain text's formatting; the matched word and the
        // separator keep the original bold.
        let pieces: &[&str] = if command == "review.acceptAll" { &["same", "\t"] } else { &["same"] };
        for piece in pieces {
            let (_, props) = p.run_ranges().find(|(range, _)| p.text[range.clone()].contains(piece)).unwrap();
            assert!(props.bold.unwrap_or(false), "{command}: {piece:?} keeps the original bold");
        }
    }
}

/// #11097: editing the paragraph that ends a section keeps its break, header and page setup.
#[test]
fn compare_keeps_the_section_break_of_an_edited_paragraph() {
    use doc4me_doc::{Path, props::PropChange, section::SectionProps};
    let tmp = TempTestDir::new("wc-compare-edited-section");
    let mut parts = Document::from_text("");
    let sects = [(40.0, "H1"), (50.0, "H2"), (60.0, "H3")].map(|(margin_left, header)| {
        let mut x = SectionProps { margin_left, ..Default::default() };
        x.headers.default = Some(parts.add_part(doc4me_doc::PartKind::Header, Document::from_text(header).body));
        x
    });
    let build = |text: &str, [first, middle, last]: [SectionProps; 3]| {
        let mut doc = Document::from_text(text);
        doc.parts = parts.parts.clone();
        doc.para_mut(StoryRef::Body, &Path::top(0)).unwrap().section = Some(Box::new(first));
        doc.para_mut(StoryRef::Body, &Path::top(1)).unwrap().section = Some(Box::new(middle));
        doc.last_section = last;
        doc
    };
    // Command, formatting, plain revised text, margin before an already pending change, and the
    // middle section's margin after Accept All and after Reject All.
    for (command, formatting, plain, pending, accepted, rejected) in [
        ("review.compare", true, false, None, 90.0, 50.0),
        ("review.compare", false, false, None, 50.0, 50.0),
        ("review.combine", true, false, Some(30.0), 50.0, 30.0),
        ("review.compare", true, true, None, 50.0, 50.0),
    ] {
        for (then, margin) in [("review.acceptAll", accepted), ("review.rejectAll", rejected)] {
            let mut original = build("First\nSecond old\nThird", sects.clone());
            let mut revised = sects.clone();
            if let Some(margin_left) = pending {
                original.revisions.push(doc4me_doc::Revision {
                    kind: doc4me_doc::RevisionKind::Format,
                    author: "Ann".into(),
                    date: String::new(),
                    date_utc: String::new(),
                    move_name: None,
                });
                let old = SectionProps { margin_left, ..sects[1].clone() };
                original.para_mut(StoryRef::Body, &Path::top(1)).unwrap().section.as_mut().unwrap().fmt_change = PropChange::boxed(0, old);
            } else {
                revised[1].margin_left = 90.0;
            }
            revised[1].headers = sects[0].headers;
            let path = tmp.path("revised.docx");
            crate::io::save_path(&path, &build("First\nSecond new\nThird", revised)).unwrap();
            let mut args = json!({"path": path.to_string_lossy(), "formatting": formatting});
            if plain {
                // Both broken paragraphs are edited: plain text carries no breaks of its own.
                args = json!({"text": "First new\nSecond new\nThird"});
            }
            let mut s = Session::new(original);
            s.run(command, &args).unwrap();
            if pending.is_none() && formatting && !plain {
                let out = tmp.path("result.docx");
                s.run("file.saveAs", &json!({"path": out.to_string_lossy()})).unwrap();
                s = Session::new(crate::io::open_path(&out).unwrap());
            }
            s.run(then, &json!({})).unwrap();
            let got: Vec<(f32, String)> = (s.doc.sections().iter())
                .map(|(_, x)| (x.margin_left, x.headers.default.map(|id| s.doc.plain_text(StoryRef::Part(id))).unwrap_or_default()))
                .collect();
            let want = [(40.0, "H1".to_string()), (margin, "H2".to_string()), (60.0, "H3".to_string())];
            assert_eq!(got, want, "{command} formatting={formatting} plain={plain} {then}");
        }
    }
}

struct TempTestDir(std::path::PathBuf);

impl TempTestDir {
    fn new(prefix: &str) -> Self {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let id = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("{prefix}-{}-{id}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn path(&self, name: &str) -> std::path::PathBuf {
        self.0.join(name)
    }
}

impl Drop for TempTestDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
