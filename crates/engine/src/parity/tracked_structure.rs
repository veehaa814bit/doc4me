//! Tracked cell merges and splits (`w:cellMerge`), tracked changes of style definitions
//! (`w:pPrChange` / `w:rPrChange` in a style), and who made a change in text copied between documents.

use doc4me_doc::{Document, StoryRef};
use serde_json::{Value, json};

use crate::Session;

fn s() -> Session {
    Session::new(Document::new())
}

fn run(s: &mut Session, id: &str, v: Value) -> Value {
    s.run(id, &v).unwrap_or_else(|e| panic!("{id}: {e:?}"))
}

fn document_xml(bytes: &[u8]) -> String {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut xml = String::new();
    std::io::Read::read_to_string(&mut zip.by_name("word/document.xml").unwrap(), &mut xml).unwrap();
    xml
}

fn text(s: &Session) -> String {
    s.doc.plain_text(StoryRef::Body)
}

/// a tracked merge or split of a cell (`w:cellMerge`) is listed as Word for Windows
/// lists it, keeps naming its revision when other changes are resolved, and accepting or rejecting
/// it drops only the record: the cells stay as they are.
#[test]
fn a_tracked_cell_merge_is_listed_and_resolved_as_word_does() {
    use doc4me_doc::props::{CellMergeChange, MergeMark, VMerge};
    use doc4me_doc::table::Table;
    use doc4me_doc::{Block, Path, Pos, Revision, RevisionKind, StoryRef};
    use std::sync::Arc;
    let merges = |s: &Session| -> Vec<Option<CellMergeChange>> {
        let t = s.doc.body.iter().find_map(|b| b.as_table()).expect("table");
        t.rows.iter().flat_map(|r| r.cells.iter().map(|c| c.props.merge_change)).collect()
    };
    for (accept, one, all) in [(true, "review.accept", "review.acceptAll"), (false, "review.reject", "review.rejectAll")] {
        let mut d = Document::from_text("Intro\nafter");
        d.revisions.push(Revision::new(RevisionKind::Insert, "Ada", ""));
        d.revisions.push(Revision::new(RevisionKind::Format, "Reviewer", "2020-03-01T12:00:00Z"));
        d.format_range(&Pos::body(0, 0), &Pos::body(0, 5), &|c| c.ins = Some(0)).unwrap();
        let mut t = Table::new(2, 2, 288.0);
        // The right column merged down: resolving the records leaves it so.
        t.rows[0].cells[1].props.vmerge = VMerge::Restart;
        t.rows[1].cells[1].props.vmerge = VMerge::Continue;
        t.rows[1].cells[0].props.merge_change =
            Some(CellMergeChange { rev: 1, v_merge: Some(MergeMark::Continue), v_merge_orig: Some(MergeMark::Restart) });
        t.rows[1].cells[1].props.merge_change = Some(CellMergeChange { rev: 1, v_merge: None, v_merge_orig: Some(MergeMark::Continue) });
        d.body.insert(1, Arc::new(Block::Table(t)));
        let mut s = Session::new(d);

        let list = s.run("review.changes", &json!({})).unwrap();
        let cells: Vec<(String, String, String)> = list
            .as_array()
            .unwrap()
            .iter()
            .filter(|c| c["kind"].as_str().is_some_and(|k| k.starts_with("cell")))
            .map(|c| (c["kind"].as_str().unwrap().into(), c["description"].as_str().unwrap_or("").into(), c["author"].as_str().unwrap_or("").into()))
            .collect();
        let want = |k: &str, d: &str| (k.to_string(), d.to_string(), "Reviewer".to_string());
        assert_eq!(cells, [want("cellMerge", "Merged cells"), want("cellSplit", "Split cells")]);

        // The insertion alone: the records still name the reviewer's revision.
        s.sel = crate::Selection { anchor: Pos::body(0, 0), focus: Pos::body(0, 5) };
        s.run(one, &json!({})).unwrap();
        let named: Vec<Option<&str>> =
            merges(&s).into_iter().flatten().map(|m| s.doc.revisions.get(m.rev as usize).map(|r| r.author.as_str())).collect();
        assert_eq!(named, [Some("Reviewer"), Some("Reviewer")], "accept {accept}");

        // The caret in the split cell: its record alone goes; the cells keep their merges.
        let table = s.doc.body.iter().position(|b| b.as_table().is_some()).unwrap();
        s.sel = crate::Selection::caret(Pos { story: StoryRef::Body, path: Path(vec![table as u32, 1, 1, 0]), off: 0 });
        s.run(one, &json!({})).unwrap();
        assert_eq!(merges(&s).iter().map(Option::is_some).collect::<Vec<_>>(), [false, false, true, false], "accept {accept}");
        s.run(all, &json!({})).unwrap();
        assert!(merges(&s).iter().all(Option::is_none));
        let t = s.doc.body.iter().find_map(|b| b.as_table()).unwrap();
        let vmerges: Vec<VMerge> = t.rows.iter().flat_map(|r| &r.cells).map(|c| c.props.vmerge).collect();
        assert_eq!(vmerges, [VMerge::None, VMerge::Restart, VMerge::None, VMerge::Continue], "the cells stay as they are");
        assert!(s.run("review.changes", &json!({})).unwrap().as_array().unwrap().is_empty());
        assert!(s.doc.revisions.is_empty(), "{:?}", s.doc.revisions);
    }
}

/// pasted content keeps its tracked cell merges naming the revisions it brings.
#[test]
fn an_adopted_tracked_cell_merge_names_its_revision() {
    use doc4me_doc::props::{CellMergeChange, MergeMark};
    use doc4me_doc::table::Table;
    use doc4me_doc::{Block, Path, Revision, RevisionKind, StoryRef};
    let mut ours = Document::from_text("ours");
    ours.revisions.push(Revision::new(RevisionKind::Insert, "Ada", ""));
    let mut theirs = Document::from_text("theirs");
    theirs.revisions.push(Revision::new(RevisionKind::Format, "Reviewer", ""));
    let mut t = Table::new(2, 1, 144.0);
    t.rows[1].cells[0].props.merge_change = Some(CellMergeChange { rev: 0, v_merge: None, v_merge_orig: Some(MergeMark::Continue) });
    // One naming a revision theirs doesn't have is dropped.
    t.rows[0].cells[0].props.merge_change = Some(CellMergeChange { rev: 7, ..CellMergeChange::default() });
    theirs.insert_block(StoryRef::Body, &Path::top(0), Block::Table(t)).unwrap();
    let mut body = theirs.body.clone();
    ours.adopt_block_revisions(&mut body, &theirs.revisions);
    let t = body.iter().find_map(|b| b.as_table()).unwrap();
    assert_eq!(t.rows[0].cells[0].props.merge_change, None);
    let m = t.rows[1].cells[0].props.merge_change.expect("kept");
    assert_eq!(m.v_merge_orig, Some(MergeMark::Continue));
    assert_eq!(ours.revisions.get(m.rev as usize).map(|r| r.author.as_str()), Some("Reviewer"));
}

/// Next Change on a cell's tracked split, where tracked text starts the
/// cell too, then Reject resolves the split, not the text. A cell that starts with a nested table
/// lists its tracked merge at its own first paragraph, which resolves it.
#[test]
fn a_navigated_cell_merge_is_the_one_resolved() {
    use doc4me_doc::props::{CellMergeChange, MergeMark};
    use doc4me_doc::table::Table;
    use doc4me_doc::{Block, CharProps, Paragraph, Path, Pos, Revision, RevisionKind, StoryRef};
    use std::sync::Arc;
    let mut d = Document::from_text("before\nafter");
    d.revisions.push(Revision::new(RevisionKind::Insert, "Ada", ""));
    d.revisions.push(Revision::new(RevisionKind::Format, "Reviewer", ""));
    let mut t = Table::new(1, 2, 288.0);
    t.rows[0].cells[0].props.merge_change = Some(CellMergeChange { rev: 1, v_merge: None, v_merge_orig: Some(MergeMark::Continue) });
    t.rows[0].cells[0].blocks = vec![Arc::new(Block::Para(Paragraph::with_text("new", CharProps { ins: Some(0), ..Default::default() })))];
    t.rows[0].cells[1].props.merge_change = Some(CellMergeChange { rev: 1, v_merge: Some(MergeMark::Continue), v_merge_orig: None });
    t.rows[0].cells[1].blocks = vec![Arc::new(Block::Table(Table::new(1, 1, 100.0))), Arc::new(Block::Para(Paragraph::new()))];
    d.body.insert(1, Arc::new(Block::Table(t)));
    let mut s = Session::new(d);
    let kinds = |s: &mut Session| -> Vec<String> {
        let list = s.run("review.changes", &json!({})).unwrap();
        list.as_array().unwrap().iter().map(|c| c["kind"].as_str().unwrap_or("").to_string()).collect()
    };
    // The inserted text and its paragraph mark are two insertions.
    assert_eq!(kinds(&mut s), ["cellSplit", "insert", "insert", "cellMerge"]);

    s.sel = crate::Selection::caret(Pos::body(0, 0));
    s.run("review.nextChange", &json!({})).unwrap();
    s.run("review.reject", &json!({})).unwrap();
    assert_eq!(kinds(&mut s), ["insert", "insert", "cellMerge"], "the split's record went, the inserted text stays");
    let t = s.doc.body.iter().find_map(|b| b.as_table()).unwrap();
    assert_eq!(t.rows[0].cells[0].blocks[0].as_para().map(|p| p.plain_text()), Some("new".to_string()));

    s.sel = crate::Selection::caret(Pos { story: StoryRef::Body, path: Path(vec![1, 0, 1, 1]), off: 0 });
    s.run("review.accept", &json!({})).unwrap();
    assert_eq!(kinds(&mut s), ["insert", "insert"]);
}

/// Modify Style while Track Changes is on records the style definition as it was
/// (`w:pPrChange` / `w:rPrChange` in the style); a later change by the same author keeps the first one's start, and
/// accepting keeps the current definition, rejecting restores the old one.
#[test]
fn tracked_style_definition_changes_are_recorded_and_resolved() {
    use doc4me_doc::props::Align;
    let mut s = s();
    run(&mut s, "text.insert", json!({"text": "Heading text"}));
    run(&mut s, "review.trackChanges", json!({"value": true}));
    run(&mut s, "styles.modify", json!({"style": "Heading1", "chr": {"bold": true}}));
    run(&mut s, "styles.modify", json!({"style": "Heading1", "para": {"align": "center"}}));

    let st = s.doc.styles.get("Heading1").unwrap();
    let chr = st.chr_change.as_ref().expect("the run change is recorded");
    let para = st.para_change.as_ref().expect("the paragraph change is recorded");
    assert_eq!((chr.old.bold, st.chr.bold), (None, Some(true)), "the record keeps the style as it was");
    assert_eq!((para.old.align, st.para.align), (None, Some(Align::Center)), "a second change by the same author keeps the first one's start");
    assert_eq!(para.rev, chr.rev, "one author's edits to one style remain one review change");

    let ch = run(&mut s, "review.changes", json!({}));
    assert_eq!(ch.as_array().unwrap().len(), 1, "{ch}");
    assert_eq!(ch[0]["kind"], "format", "{ch}");
    // A style change describes the style's run and paragraph properties, in one list.
    let d = ch[0]["description"].as_str().unwrap_or_default();
    assert!(d.contains("Bold") && d.contains("Align: center"), "{d}");
    assert_eq!(ch[0]["start"]["path"], json!([0]), "the change sits at the start of the document");

    // Go to the change (at the start of the document, where Word shows it) and reject it: the old
    // definition comes back and the change is gone.
    run(&mut s, "review.nextChange", json!({}));
    run(&mut s, "review.reject", json!({}));
    let st = s.doc.styles.get("Heading1").unwrap();
    assert_eq!((st.chr.bold, st.para.align), (None, None), "rejecting restores the style as it was");
    assert!(st.para_change.is_none() && st.chr_change.is_none());
    assert_eq!(run(&mut s, "review.changes", json!({})), json!([]), "nothing left to review");

    run(&mut s, "styles.modify", json!({"style": "Heading1", "chr": {"bold": true}}));
    run(&mut s, "review.acceptAll", json!({}));
    assert_eq!(s.doc.styles.get("Heading1").unwrap().chr.bold, Some(true), "accepting keeps the change");
    assert!(s.doc.revisions.is_empty());

    for (command, italic) in [("review.rejectAndNext", None), ("review.acceptAndNext", Some(true))] {
        run(&mut s, "styles.modify", json!({"style": "Heading1", "chr": {"italic": true}}));
        run(&mut s, "review.nextChange", json!({}));
        run(&mut s, command, json!({}));
        assert_eq!(s.doc.styles.get("Heading1").unwrap().chr.italic, italic, "{command} resolves the navigated style definition");
        assert_eq!(run(&mut s, "review.changes", json!({})), json!([]), "{command} leaves no style change behind");
    }
}

/// Update Style to Match Selection also rewrites the selected paragraph. Its body
/// revision must not make a later property of the same style look like a second author change.
#[test]
fn update_to_match_keeps_one_style_revision_per_author() {
    let mut s = s();
    run(&mut s, "document.setText", json!({"text": "Heading"}));
    run(&mut s, "styles.apply", json!({"style": "Heading1"}));
    run(&mut s, "review.trackChanges", json!({"value": true}));
    run(&mut s, "styles.modify", json!({"style": "Heading1", "chr": {"bold": true}}));
    run(&mut s, "select.range", json!({"anchor": {"block": 0, "off": 0}, "focus": {"block": 0, "off": 7}}));
    run(&mut s, "para.alignCenter", json!({}));
    run(&mut s, "styles.updateToMatch", json!({"style": "Heading1"}));

    let st = s.doc.styles.get("Heading1").unwrap();
    let para = st.para_change.as_ref().expect("Update to Match records paragraph properties");
    let chr = st.chr_change.as_ref().expect("the earlier run-property change remains");
    assert_eq!(para.rev, chr.rev, "one author has one review change for the style");
}

/// accepting or rejecting a text change whose range begins at the document start
/// must not also resolve unrelated style-definition changes anchored there.
#[test]
fn a_first_word_range_does_not_resolve_style_changes() {
    for command in ["review.accept", "review.reject"] {
        let mut s = s();
        run(&mut s, "document.setText", json!({"text": "first word stays"}));
        run(&mut s, "review.trackChanges", json!({"value": true}));
        run(&mut s, "select.range", json!({"anchor": {"block": 0, "off": 0}, "focus": {"block": 0, "off": 5}}));
        run(&mut s, "format.bold", json!({}));

        s.author = "Ana".into();
        run(&mut s, "styles.modify", json!({"style": "Heading1", "chr": {"italic": true}}));
        s.author = "Bo".into();
        run(&mut s, "styles.modify", json!({"style": "Heading2", "para": {"align": "center"}}));
        assert!(s.doc.styles.get("Heading1").unwrap().chr_change.is_some());
        assert!(s.doc.styles.get("Heading2").unwrap().para_change.is_some());

        run(&mut s, "select.range", json!({"anchor": {"block": 0, "off": 0}, "focus": {"block": 0, "off": 5}}));
        run(&mut s, command, json!({}));
        assert!(s.doc.styles.get("Heading1").unwrap().chr_change.is_some(), "{command} resolved Ana's unrelated style change");
        assert!(s.doc.styles.get("Heading2").unwrap().para_change.is_some(), "{command} resolved Bo's unrelated style change");
    }
}

/// remember that a selection covered the whole body before accepting its text
/// revisions changes the body's end position.
#[test]
fn a_whole_body_selection_resolves_style_changes_after_text_shrinks() {
    let mut s = s();
    run(&mut s, "document.setText", json!({"text": "remove keep"}));
    run(&mut s, "review.trackChanges", json!({"value": true}));
    run(&mut s, "select.range", json!({"anchor": {"block": 0, "off": 0}, "focus": {"block": 0, "off": 7}}));
    run(&mut s, "text.delete", json!({}));
    run(&mut s, "styles.modify", json!({"style": "Heading1", "chr": {"bold": true}}));
    let (start, end) = (s.doc.start_of(StoryRef::Body), s.doc.end_of(StoryRef::Body));
    s.sel = crate::Selection { anchor: start, focus: end };

    run(&mut s, "review.accept", json!({}));
    assert_eq!(text(&s), "keep", "accepting the deletion shrinks the selected body");
    assert!(s.doc.styles.get("Heading1").unwrap().chr_change.is_none(), "the pre-mutation whole-body selection also resolves style changes");
}

/// change navigation selects the collapsed style-change anchor, where an
/// individual Reject resolves it.
#[test]
fn a_navigated_target_change_can_be_resolved_at_its_anchor() {
    let mut s = s();
    run(&mut s, "document.setText", json!({"text": "body"}));
    run(&mut s, "review.trackChanges", json!({"value": true}));
    run(&mut s, "styles.modify", json!({"style": "Heading1", "chr": {"bold": true}}));
    s.sel = crate::Selection::caret(s.doc.end_of(StoryRef::Body));

    run(&mut s, "review.nextChange", json!({}));
    let start = s.doc.start_of(StoryRef::Body);
    assert_eq!(s.sel.ordered(), (start.clone(), start), "navigation selects the style anchor");
    run(&mut s, "review.reject", json!({}));
    let st = s.doc.styles.get("Heading1").unwrap();
    assert_eq!(st.chr.bold, None);
    assert!(st.para_change.is_none() && st.chr_change.is_none());
}

/// every style change sits at the same collapsed anchor, so Accept or Reject of
/// the navigated one must resolve that revision only, not another author's style change. A caret
/// put at the document start by other means resolves none of them; Accept/Reject All still
/// resolve them all.
#[test]
fn a_navigated_target_change_is_resolved_alone() {
    for (command, accept) in [("review.accept", true), ("review.reject", false)] {
        let mut s = s();
        run(&mut s, "document.setText", json!({"text": "body"}));
        run(&mut s, "review.trackChanges", json!({"value": true}));
        s.author = "Ana".into();
        run(&mut s, "styles.modify", json!({"style": "Heading1", "chr": {"bold": true}}));
        s.author = "Bo".into();
        run(&mut s, "styles.modify", json!({"style": "Heading2", "chr": {"italic": true}}));
        let changed = |s: &Session, id: &str| s.doc.styles.get(id).unwrap().chr_change.is_some();
        let authors =
            |v: &serde_json::Value| v.as_array().unwrap().iter().map(|c| c["author"].as_str().unwrap_or_default().to_string()).collect::<Vec<_>>();
        let start = s.doc.start_of(StoryRef::Body);

        // An ordinary caret at the document start is not a navigated style change, even right
        // after navigating to one and moving away.
        s.sel = crate::Selection::caret(s.doc.end_of(StoryRef::Body));
        run(&mut s, "review.nextChange", json!({}));
        assert_eq!(s.sel.ordered(), (start.clone(), start.clone()));
        run(&mut s, "caret.set", json!({"pos": {"block": 0, "off": 2}}));
        run(&mut s, "select.range", json!({"anchor": {"block": 0, "off": 0}, "focus": {"block": 0, "off": 0}}));
        run(&mut s, command, json!({}));
        assert!(changed(&s, "Heading1") && changed(&s, "Heading2"), "{command} at a plain caret resolved a style change");

        // Next Change reaches each style change in turn, though both share the anchor.
        s.sel = crate::Selection::caret(s.doc.end_of(StoryRef::Body));
        run(&mut s, "review.nextChange", json!({}));
        assert_eq!(s.sel.ordered(), (start.clone(), start.clone()));
        run(&mut s, "review.nextChange", json!({}));
        assert_eq!(s.sel.ordered(), (start.clone(), start.clone()));
        run(&mut s, command, json!({}));
        assert!(changed(&s, "Heading1"), "{command} on Bo's style change resolved Ana's too");
        assert!(!changed(&s, "Heading2"), "{command} left the navigated change");
        assert_eq!(s.doc.styles.get("Heading2").unwrap().chr.italic, accept.then_some(true));
        assert_eq!(authors(&run(&mut s, "review.changes", json!({}))), ["Ana"]);

        // Previous Change from the end reaches the one left, and resolves it.
        s.sel = crate::Selection::caret(s.doc.end_of(StoryRef::Body));
        run(&mut s, "review.previousChange", json!({}));
        run(&mut s, command, json!({}));
        assert!(!changed(&s, "Heading1"), "{command} left the navigated change");
        assert_eq!(s.doc.styles.get("Heading1").unwrap().chr.bold, accept.then_some(true));

        // Accept/Reject All still resolve every style change.
        s.author = "Ana".into();
        run(&mut s, "styles.modify", json!({"style": "Heading1", "chr": {"italic": true}}));
        s.author = "Bo".into();
        run(&mut s, "styles.modify", json!({"style": "Heading2", "chr": {"bold": true}}));
        assert_eq!(authors(&run(&mut s, "review.changes", json!({}))), ["Ana", "Bo"]);
        run(&mut s, if accept { "review.acceptAll" } else { "review.rejectAll" }, json!({}));
        assert!(!changed(&s, "Heading1") && !changed(&s, "Heading2"));
        assert_eq!(run(&mut s, "review.changes", json!({})), json!([]));
    }
}

/// identity, relationships, table formatting and gallery metadata do not have a
/// tracked-change carrier in OOXML's CT_Style, so changing only those fields creates no false
/// paragraph/run formatting revision.
#[test]
fn non_property_style_changes_are_not_recorded_as_formatting() {
    use doc4me_doc::styles::TableStyleParts;
    let mut s = s();
    run(&mut s, "review.trackChanges", json!({"value": true}));
    let before = s.doc.clone();
    let st = std::sync::Arc::make_mut(&mut s.doc.styles).get_mut("Heading1").unwrap();
    st.based_on = Some("Title".into());
    st.next = Some("Heading2".into());
    st.linked = Some("Emphasis".into());
    st.name = "Renamed heading".into();
    st.quick = !st.quick;
    st.table = Some(TableStyleParts::default());
    crate::cmd::fmt_revisions::record(&mut s, "styles.modify", &before);
    let st = s.doc.styles.get("Heading1").unwrap();
    assert!(st.para_change.is_none() && st.chr_change.is_none());
}

/// saving a tracked style change to .docx and reopening keeps the change, the old
/// paragraph/run properties and the revision author.
#[test]
fn tracked_style_change_round_trips_through_docx() {
    use doc4me_doc::RevisionKind;
    let mut s = s();
    run(&mut s, "text.insert", json!({"text": "Heading text"}));
    run(&mut s, "review.trackChanges", json!({"value": true}));
    run(&mut s, "styles.modify", json!({"style": "Heading1", "chr": {"bold": true}}));

    let bytes = crate::io::save_bytes("x.docx", &s.doc).unwrap();
    let d = crate::io::open_bytes("x.docx", &bytes).unwrap();
    let st = d.styles.get("Heading1").unwrap();
    assert_eq!(st.chr.bold, Some(true), "the new definition is saved");
    let ch = st.chr_change.as_ref().expect("the change survives the round trip");
    assert_eq!(ch.old.bold, None, "the change keeps Heading 1 as it was");
    let rev = d.revisions.get(ch.rev as usize).expect("the revision is read back");
    assert_eq!((rev.kind, rev.author.as_str()), (RevisionKind::Format, "Doc4Me User"));

    // And the change is resolved on the reopened document.
    let mut r = Session::new(d);
    run(&mut r, "review.rejectAll", json!({}));
    assert_eq!(r.doc.styles.get("Heading1").unwrap().chr.bold, None);
}

/// rejecting a style change in a reopened .docx restores the run and paragraph
/// properties only; the style keeps its id and metadata (builtin, quick, priority) and a table
/// style keeps its unrelated table formatting.
#[test]
fn rejecting_a_reopened_style_change_keeps_style_metadata() {
    use doc4me_doc::styles::{Style, StyleKind, TableStyleParts};
    let mut s = s();
    std::sync::Arc::make_mut(&mut s.doc.styles).upsert(Style {
        id: "GridX".into(),
        name: "Grid X".into(),
        kind: StyleKind::Table,
        builtin: true,
        quick: true,
        priority: Some(7),
        table: Some(TableStyleParts { header_chr: doc4me_doc::props::CharProps { bold: Some(true), ..Default::default() }, ..Default::default() }),
        ..Default::default()
    });
    run(&mut s, "text.insert", json!({"text": "Heading text"}));
    run(&mut s, "review.trackChanges", json!({"value": true}));
    run(&mut s, "styles.modify", json!({"style": "Heading1", "chr": {"bold": true}}));
    run(&mut s, "styles.modify", json!({"style": "GridX", "chr": {"italic": true}}));

    let bytes = crate::io::save_bytes("x.docx", &s.doc).unwrap();
    let d = crate::io::open_bytes("x.docx", &bytes).unwrap();
    let before: Vec<_> = ["Heading1", "GridX"].iter().map(|i| d.styles.get(i).unwrap().clone()).collect();
    assert!(before.iter().all(|st| st.chr_change.is_some()), "both changes survive the round trip");
    assert!(before[1].table.is_some(), "the table formatting is read back");

    let mut r = Session::new(d);
    run(&mut r, "review.rejectAll", json!({}));
    let h = r.doc.styles.get("Heading1").unwrap();
    assert_eq!(h.chr.bold, None, "the bold is cleared");
    let g = r.doc.styles.get("GridX").unwrap();
    assert_eq!(g.chr.italic, None, "the italic is cleared");
    for (st, was) in [h, g].into_iter().zip(&before) {
        assert!(st.para_change.is_none() && st.chr_change.is_none());
        assert_eq!((&st.id, &st.name, st.builtin, st.quick, st.priority), (&was.id, &was.name, was.builtin, was.quick, was.priority));
        assert_eq!(st.table, was.table, "{}", st.id);
    }
}

/// A tracked merge and split are written to the file (`w:cellMerge`) and read back with their
/// author, in the place the schema gives them.
#[test]
fn a_tracked_cell_merge_round_trips_through_docx() {
    use doc4me_doc::props::{CellMergeChange, CellProps, MergeMark, PropChange, VMerge};
    use doc4me_doc::table::Table;
    use doc4me_doc::{Block, Revision, RevisionKind};
    let mut d = Document::from_text("Intro\nafter");
    d.revisions.push(Revision::new(RevisionKind::Format, "Reviewer", "2020-03-01T12:00:00Z"));
    let mut t = Table::new(2, 2, 288.0);
    t.rows[0].cells[0].props.vmerge = VMerge::Restart;
    t.rows[1].cells[0].props.vmerge = VMerge::Continue;
    let merged = CellMergeChange { rev: 0, v_merge: Some(MergeMark::Continue), v_merge_orig: Some(MergeMark::Restart) };
    let split = CellMergeChange { rev: 0, v_merge: None, v_merge_orig: Some(MergeMark::Continue) };
    t.rows[1].cells[0].props.merge_change = Some(merged);
    t.rows[1].cells[0].props.fmt_change = PropChange::boxed(0, CellProps { no_wrap: true, ..Default::default() });
    t.rows[1].cells[1].props.merge_change = Some(split);
    d.body.insert(1, std::sync::Arc::new(Block::Table(t)));

    let bytes = crate::io::save_bytes("x.docx", &d).unwrap();
    let xml = document_xml(&bytes);
    let (merge, change) = (xml.find("<w:cellMerge ").expect("written"), xml.find("<w:tcPrChange ").expect("written"));
    assert!(merge < change, "cellMerge comes before tcPrChange");
    assert!(xml.contains(r#"w:vMerge="cont" w:vMergeOrig="rest""#), "{}", &xml[merge..change]);

    let d = crate::io::open_bytes("x.docx", &bytes).unwrap();
    let t = d.body.iter().find_map(|b| b.as_table()).unwrap();
    let read: Vec<_> = t.rows.iter().flat_map(|r| &r.cells).map(|c| c.props.merge_change.map(|m| (m.v_merge, m.v_merge_orig))).collect();
    assert_eq!(read, [None, None, Some((merged.v_merge, merged.v_merge_orig)), Some((split.v_merge, split.v_merge_orig))]);
    let rev = t.rows[1].cells[1].props.merge_change.unwrap().rev;
    assert_eq!(d.revisions.get(rev as usize).map(|r| r.author.as_str()), Some("Reviewer"));
}

/// Accept, Reject and Go To take the change's place in the list, which is what the Reviewing Pane
/// shows: changes that share a position are told apart. A place not in the list is an error.
#[test]
fn a_change_is_resolved_by_its_place_in_the_list() {
    let mut s = s();
    run(&mut s, "document.setText", json!({"text": "body"}));
    run(&mut s, "review.trackChanges", json!({"value": true}));
    s.author = "Ana".into();
    run(&mut s, "styles.modify", json!({"style": "Heading1", "chr": {"bold": true}}));
    s.author = "Bo".into();
    run(&mut s, "styles.modify", json!({"style": "Heading2", "chr": {"bold": true}}));
    let list = run(&mut s, "review.changes", json!({}));
    assert_eq!((list[0]["style"].as_str(), list[1]["style"].as_str()), (Some("Heading1"), Some("Heading2")), "{list}");
    let balloons = crate::cmd::review::format_changes(&s);
    assert_eq!(balloons[1].2[0], json!({"prop": "style", "value": "Heading 2"}), "a balloon names the style");
    run(&mut s, "review.reject", json!({"change": 1}));
    assert_eq!(s.doc.styles.get("Heading2").unwrap().chr.bold, None);
    assert_eq!(s.doc.styles.get("Heading1").unwrap().chr.bold, Some(true));
    run(&mut s, "review.nextChange", json!({"change": 0}));
    run(&mut s, "review.accept", json!({}));
    assert!(!s.doc.styles.has_changes());
    for bad in [json!(0), json!(-1), json!("x"), json!(1e300)] {
        assert!(s.run("review.accept", &json!({"change": bad})).is_err(), "{bad}");
    }
}

/// Text with tracked changes copied from one open document and pasted into another keeps who made
/// them: revision numbers belong to a document.
#[test]
fn text_copied_between_documents_keeps_who_changed_it() {
    let who = |s: &mut Session| -> Vec<String> {
        let list = run(s, "review.changes", json!({}));
        list.as_array().unwrap().iter().map(|c| format!("{} {}", c["author"].as_str().unwrap_or("?"), c["text"].as_str().unwrap_or("?"))).collect()
    };
    let mut s = s();
    s.author = "Bea".into();
    run(&mut s, "document.setText", json!({"text": "kept"}));
    run(&mut s, "review.trackChanges", json!({"value": true}));
    s.sel = crate::Selection::caret(s.doc.end_of(StoryRef::Body));
    run(&mut s, "text.insert", json!({"text": " new"}));
    run(&mut s, "select.all", json!({}));
    run(&mut s, "edit.copy", json!({}));

    run(&mut s, "file.new", json!({}));
    s.author = "Ada".into();
    run(&mut s, "review.trackChanges", json!({"value": true}));
    run(&mut s, "text.insert", json!({"text": "mine "}));
    run(&mut s, "review.trackChanges", json!({"value": false}));
    run(&mut s, "edit.paste", json!({}));
    assert_eq!(text(&s), "mine kept new");
    assert_eq!(who(&mut s), ["Ada mine ", "Bea  new"]);
    // Pasting it once more adds no second copy of the revision.
    let n = s.doc.revisions.len();
    run(&mut s, "edit.paste", json!({}));
    assert_eq!(s.doc.revisions.len(), n);
}

/// A style with a tracked change goes to another document, or to the defaults for new ones, as it
/// is now; copying text in the same document doesn't make a second copy of the style.
#[test]
fn a_tracked_style_leaves_its_change_behind() {
    let mut s = s();
    run(&mut s, "document.setText", json!({"text": "Title"}));
    run(&mut s, "styles.apply", json!({"style": "Heading1"}));
    run(&mut s, "review.trackChanges", json!({"value": true}));
    run(&mut s, "styles.modify", json!({"style": "Heading1", "chr": {"italic": true}}));
    run(&mut s, "review.trackChanges", json!({"value": false}));
    let styles = s.doc.styles.styles.len();
    run(&mut s, "select.all", json!({}));
    run(&mut s, "edit.copy", json!({}));
    s.sel = crate::Selection::caret(s.doc.end_of(StoryRef::Body));
    run(&mut s, "edit.paste", json!({}));
    assert_eq!(s.doc.styles.styles.len(), styles, "the same style isn't imported again");
    assert!(s.doc.styles.has_changes());

    let mut other = Document::new();
    crate::cmd::templates::copy_styles(&mut other, &s.doc, &["Heading1".to_string()]);
    assert_eq!(other.styles.get("Heading1").unwrap().chr.italic, Some(true));
    assert!(!other.styles.has_changes());

    // Undo takes the record away with the change.
    let mut s = Session::new(Document::new());
    run(&mut s, "review.trackChanges", json!({"value": true}));
    run(&mut s, "styles.modify", json!({"style": "Heading1", "chr": {"italic": true}}));
    run(&mut s, "edit.undo", json!({}));
    assert!(!s.doc.styles.has_changes());
}
