//! Tests that came with WordCraft 9c2d5b45, from `crates/engine/src/cmd/references/tests.rs`.
#[allow(unused_imports)] // PRE
use super::*;
#[allow(unused_imports)]
use crate::cmd::references::output_fields;
#[allow(unused_imports)]
use crate::{CmdError, Selection};
#[allow(unused_imports)]
use doc4me_doc::PartKind;
#[allow(unused_imports)]
use doc4me_doc::para::InlineObject;
#[allow(unused_imports)]
use doc4me_doc::para::OBJ;
#[allow(unused_imports)]
use doc4me_doc::props::Align;
#[allow(unused_imports)]
use doc4me_doc::{Block, CharProps, Document, Paragraph, Path, para_block};
#[test]
fn tracking_refuses_unrecorded_caption_and_contents_insertions() {
    for protected in [false, true] {
        let mut doc = doc4me_doc::Document::from_text("before middle after");
        if protected {
            // Imported protection can require tracking independently of the flag.
            doc.settings.protection = Some("trackedChanges".into());
        } else {
            doc.settings.track_changes = true;
        }
        let mut s = Session::new(doc);
        s.run("select.text", &json!({"text":"middle"})).unwrap();
        let before = serde_json::to_value(&s.doc).unwrap();
        let selection = s.sel.clone();
        let depth = s.undo_depth();
        for (command, args) in
            [("references.caption", json!({"text":"New caption"})), ("references.toc", json!({})), ("references.toc", json!({"levels":2}))]
        {
            let error = s.run(command, &args).unwrap_err();
            assert!(matches!(error, CmdError::Disabled(_)) && error.to_string().contains("Track Changes"), "{command}: {error}");
            assert_eq!(serde_json::to_value(&s.doc).unwrap(), before);
            assert_eq!(s.sel, selection);
            assert_eq!(s.undo_depth(), depth);
            assert!(!s.dirty);
        }
    }
}

#[test]
fn tracking_allows_refresh_but_refuses_replacing_a_table_of_contents() {
    let mut s = Session::new(doc4me_doc::Document::from_text("Heading\nTail"));
    s.run("styles.apply", &json!({"style":"Heading 1"})).unwrap();
    s.run("caret.docEnd", &json!({})).unwrap();
    s.run("references.toc", &json!({})).unwrap();
    s.run("review.restrict", &json!({"mode":"trackedChanges"})).unwrap();
    s.run("select.text", &json!({"text":"Heading"})).unwrap();
    s.run("text.insert", &json!({"text":"Revised"})).unwrap();
    let before = serde_json::to_value(&s.doc).unwrap();
    assert!(matches!(s.run("references.toc", &json!({"title":"Other"})), Err(CmdError::Disabled(_))));
    assert_eq!(serde_json::to_value(&s.doc).unwrap(), before);
    s.run("references.toc", &json!({})).unwrap();
    assert!(toc1(&s).iter().any(|entry| entry.starts_with("Revised")));
}

#[test]
fn tracking_refreshes_an_imported_range_toc_but_refuses_replacing_it() {
    use doc4me_doc::props::CharProps;
    let mut d = doc4me_doc::Document::from_text("Before.\nOld entry\t9\nAlpha\nBeta");
    {
        let p = d.para_mut(StoryRef::Body, &Path::top(1)).unwrap();
        let n = p.len();
        p.insert_object(n, InlineObject::FieldEnd, &CharProps::default()).unwrap();
        p.insert_object(0, InlineObject::FieldStart { instr: r#"TOC \o "1-2" \h"#.into(), locked: false, dirty: false }, &CharProps::default())
            .unwrap();
    }
    d.settings.track_changes = true;
    let mut s = Session::new(d);
    s.run("select.text", &json!({"text": "Alpha"})).unwrap();
    s.run("styles.apply", &json!({"style": "Heading 1"})).unwrap();
    assert_eq!(s.doc.field_ranges(StoryRef::Body).len(), 1, "an imported range field");
    let before = serde_json::to_value(&s.doc).unwrap();
    // Replacing is refused before the range is converted, so nothing changes.
    let error = s.run("references.toc", &json!({"title": "Other"})).unwrap_err();
    assert!(matches!(error, CmdError::Disabled(_)), "{error}");
    assert_eq!(serde_json::to_value(&s.doc).unwrap(), before);
    assert_eq!(s.doc.field_ranges(StoryRef::Body).len(), 1, "the range is not converted");
    // A refresh converts the range and rebuilds the entries as the one table of contents.
    s.run("references.toc", &json!({})).unwrap();
    assert!(s.doc.field_ranges(StoryRef::Body).is_empty(), "now the engine's TOC");
    assert_eq!(toc1(&s).iter().filter(|entry| entry.starts_with("Alpha")).count(), 1);
    assert!(!s.doc.body.iter().filter_map(|b| b.as_para()).any(|p| p.plain_text().contains("Old entry")));
    let refreshed = serde_json::to_value(&s.doc).unwrap();
    s.run("references.toc", &json!({})).unwrap();
    assert_eq!(serde_json::to_value(&s.doc).unwrap(), refreshed, "a second refresh finds the same table");
    assert!(matches!(s.run("references.toc", &json!({"title": "Other"})), Err(CmdError::Disabled(_))));
}

/// The text of each TOC1 entry.
fn toc1(s: &Session) -> Vec<String> {
    s.doc.body.iter().filter_map(|b| b.as_para()).filter(|p| p.props.style.as_deref() == Some("TOC1")).map(|p| p.plain_text()).collect()
}

/// Applies Heading 1 to the paragraphs with these texts and numbers every Heading 1 in a new list.
fn numbered_headings(s: &mut Session, texts: &[&str]) -> u32 {
    for t in texts {
        s.run("select.text", &json!({"text": t})).unwrap();
        s.run("styles.apply", &json!({"style": "Heading 1"})).unwrap();
    }
    let num = std::sync::Arc::make_mut(&mut s.doc.numbering).add_list(doc4me_doc::ListKind::Numbered);
    for b in s.doc.body.iter_mut() {
        if let doc4me_doc::Block::Para(p) = std::sync::Arc::make_mut(b)
            && p.props.style.as_deref() == Some("Heading1")
        {
            p.props.numbering = Some(doc4me_doc::props::NumRef { num, level: 0 });
        }
    }
    num
}

/// The text of each paragraph in list `num`.
fn numbered(s: &Session, num: u32) -> Vec<String> {
    s.doc.body.iter().filter_map(|b| b.as_para()).filter(|p| p.props.numbering.is_some_and(|n| n.num == num)).map(|p| p.plain_text()).collect()
}

/// #4535: a heading edited under Track Changes gets the entry it reads with the change accepted,
/// not its deleted text as well ("Defined terms and interpretationDefined terms").
#[test]
fn toc_entries_leave_out_tracked_deletions() {
    let mut s = Session::new(doc4me_doc::Document::from_text("Intro\nDefined terms\nBody"));
    s.run("select.text", &json!({"text": "Defined terms"})).unwrap();
    s.run("styles.apply", &json!({"style": "Heading 1"})).unwrap();
    s.run("caret.docEnd", &json!({})).unwrap();
    s.run("references.toc", &json!({})).unwrap();
    s.run("review.trackChanges", &json!({"value": true})).unwrap();
    // The heading comes before the TOC, so it is the first match.
    s.run("select.text", &json!({"text": "Defined terms"})).unwrap();
    s.run("text.insert", &json!({"text": "Defined terms and interpretation"})).unwrap();
    s.run("references.updateToc", &json!({})).unwrap();
    let entries = toc1(&s);
    assert_eq!(entries.len(), 1, "{entries:?}");
    assert!(entries[0].starts_with("Defined terms and interpretation\t") && !entries[0].contains("interpretationDefined"), "{entries:?}");
}

/// #4535: a numbered heading deleted as a whole (text and paragraph mark) under Track Changes gets
/// no entry and takes no number, so the next heading's entry is numbered as it is once accepted.
/// That holds too when the deletion starts after the bookmark the TOC put at the heading's start.
#[test]
fn toc_skips_a_heading_deleted_as_a_whole() {
    for start in [0, doc4me_doc::para::OBJ.len_utf8()] {
        let mut s = Session::new(doc4me_doc::Document::from_text("Intro\nGone\nNext\nBody"));
        let num = numbered_headings(&mut s, &["Gone", "Next"]);
        s.run("caret.docEnd", &json!({})).unwrap();
        s.run("references.toc", &json!({})).unwrap();
        assert!(matches!(s.doc.body[1].as_para().unwrap().object_at(0), Some(InlineObject::BookmarkStart { .. })), "the TOC bookmarked the heading");
        s.run("review.trackChanges", &json!({"value": true})).unwrap();
        s.run("select.range", &json!({"anchor": {"block": 1, "off": start}, "focus": {"block": 2, "off": 0}})).unwrap();
        s.run("text.delete", &json!({})).unwrap();
        let gone = s.doc.body[1].as_para().unwrap();
        assert!(gone.mark.del.is_some() && gone.final_text().is_empty(), "the heading is tracked-deleted as a whole");
        s.run("references.updateToc", &json!({})).unwrap();
        let entries = toc1(&s);
        assert_eq!(entries.len(), 1, "start {start}: {entries:?}");
        assert!(entries[0].starts_with("1.\tNext\t"), "start {start}: {entries:?}");
        // Accepted, one numbered heading is left, and it reads "Next".
        s.run("review.acceptAll", &json!({})).unwrap();
        assert_eq!(numbered(&s, num), ["Next"], "start {start}");
    }
}

/// #4535: a numbered heading whose text and paragraph mark are deleted but whose picture, or only
/// the TOC's bookmark, is left takes the next paragraph in, as Accept All joins it into what is
/// left: that one gets the heading's number and entry, and the next heading is second.
#[test]
fn a_deleted_heading_with_something_left_takes_the_next_paragraph_in() {
    let obj = doc4me_doc::para::OBJ.len_utf8();
    for picture in [false, true] {
        let mut s = Session::new(doc4me_doc::Document::from_text("Intro\nGone\nBody\nLast\nEnd"));
        let num = numbered_headings(&mut s, &["Gone", "Last"]);
        if picture {
            s.sel = Selection::caret(Pos::body(1, 0));
            s.run("insert.picture", &json!({"data": caption_test_picture()})).unwrap();
        }
        s.run("caret.docEnd", &json!({})).unwrap();
        s.run("references.toc", &json!({})).unwrap();
        s.run("review.trackChanges", &json!({"value": true})).unwrap();
        // From after the TOC's bookmark (and the picture) to the start of "Body".
        let start = if picture { 2 * obj } else { obj };
        s.run("select.range", &json!({"anchor": {"block": 1, "off": start}, "focus": {"block": 2, "off": 0}})).unwrap();
        s.run("text.delete", &json!({})).unwrap();
        let gone = s.doc.body[1].as_para().unwrap();
        assert!(gone.mark.del.is_some() && gone.final_text().is_empty(), "text and mark are tracked-deleted");
        assert_eq!(gone.objects.iter().any(|o| matches!(o, InlineObject::Image { .. })), picture);
        s.run("references.updateToc", &json!({})).unwrap();
        let entries = toc1(&s);
        assert_eq!(entries.len(), 2, "picture {picture}: {entries:?}");
        assert!(entries[0].starts_with("1.\tBody\t") && entries[1].starts_with("2.\tLast\t"), "picture {picture}: {entries:?}");
        // Accepted, "Body" joins what is left and takes its number, and "Last" is second.
        s.run("review.acceptAll", &json!({})).unwrap();
        assert_eq!(numbered(&s, num), ["Body", "Last"], "picture {picture}");
    }
}

/// #4535: the TOC's own paragraph takes nothing in when its mark is tracked-deleted: the update
/// replaces its entries, so the first heading after it keeps its entry and number.
#[test]
fn a_deleted_mark_on_the_tocs_own_paragraph_takes_no_heading_in() {
    let mut s = Session::new(doc4me_doc::Document::from_text("One\nTwo\nEnd"));
    numbered_headings(&mut s, &["One", "Two"]);
    s.sel = Selection::caret(Pos::body(0, 0));
    s.run("references.toc", &json!({})).unwrap();
    let (start, _) = crate::cmd::references::toc_range(&s).unwrap();
    let len = s.doc.body[start].as_para().unwrap().len();
    s.run("review.trackChanges", &json!({"value": true})).unwrap();
    s.run("select.range", &json!({"anchor": {"block": start, "off": len}, "focus": {"block": start + 1, "off": 0}})).unwrap();
    s.run("text.delete", &json!({})).unwrap();
    assert!(s.doc.body[start].as_para().unwrap().mark.del.is_some(), "the TOC paragraph's mark is tracked-deleted");
    s.run("references.updateToc", &json!({})).unwrap();
    let entries = toc1(&s);
    assert_eq!(entries.len(), 2, "{entries:?}");
    assert!(entries[0].starts_with("1.\tOne\t") && entries[1].starts_with("2.\tTwo\t"), "{entries:?}");
}

/// #4535: a heading deleted as a whole that ends a section takes its section break with it once
/// accepted, so a list that starts over after section breaks doesn't start over there.
#[test]
fn toc_numbers_past_a_deleted_heading_that_ends_a_section() {
    let mut s = Session::new(doc4me_doc::Document::from_text("One\nGone\nNext\nBody"));
    numbered_headings(&mut s, &["One", "Gone", "Next"]);
    for a in &mut std::sync::Arc::make_mut(&mut s.doc.numbering).abstracts {
        a.restart_after_section_break = true;
    }
    if let Some(doc4me_doc::Block::Para(p)) = s.doc.body.get_mut(1).map(std::sync::Arc::make_mut) {
        p.section = Some(Box::default());
    }
    s.run("caret.docEnd", &json!({})).unwrap();
    s.run("references.toc", &json!({})).unwrap();
    s.run("review.trackChanges", &json!({"value": true})).unwrap();
    s.run("select.range", &json!({"anchor": {"block": 1, "off": 0}, "focus": {"block": 2, "off": 0}})).unwrap();
    s.run("text.delete", &json!({})).unwrap();
    let gone = s.doc.body[1].as_para().unwrap();
    assert!(gone.mark.del.is_some() && gone.section.is_some(), "the heading ending the section is tracked-deleted");
    s.run("references.updateToc", &json!({})).unwrap();
    let entries = toc1(&s);
    assert_eq!(entries.len(), 2, "{entries:?}");
    assert!(entries[1].starts_with("2.\tNext\t"), "{entries:?}");
}

/// #4535: a numbered heading deleted as a whole that is the last paragraph of a table cell holding
/// another paragraph is removed by Accept All, so it takes no number: the next heading's entry
/// carries the number it has once accepted. Alone in its cell it stays (emptied), and counts.
#[test]
fn toc_numbers_past_a_deleted_heading_at_the_end_of_a_cell() {
    for others in [1, 0] {
        let mut s = Session::new(doc4me_doc::Document::from_text("One\nNext\nEnd"));
        let num = numbered_headings(&mut s, &["One", "Next"]);
        let mut gone = doc4me_doc::Paragraph::with_text("Gone", doc4me_doc::CharProps { del: Some(0), ..Default::default() });
        gone.mark.del = Some(0);
        gone.props.style = Some("Heading1".into());
        gone.props.numbering = Some(doc4me_doc::props::NumRef { num, level: 0 });
        let mut cell = doc4me_doc::table::Cell::empty();
        let mut blocks: Vec<doc4me_doc::Block> = (0..others).map(|_| doc4me_doc::Block::Para(doc4me_doc::Paragraph::new())).collect();
        blocks.push(doc4me_doc::Block::Para(gone));
        cell.blocks = blocks.into_iter().map(std::sync::Arc::new).collect();
        let table = doc4me_doc::table::Table {
            grid: vec![200.0],
            rows: vec![doc4me_doc::table::Row { cells: vec![cell], ..Default::default() }],
            ..Default::default()
        };
        s.doc.body.insert(1, std::sync::Arc::new(doc4me_doc::Block::Table(table)));
        s.run("caret.docEnd", &json!({})).unwrap();
        s.run("references.toc", &json!({})).unwrap();
        s.run("references.updateToc", &json!({})).unwrap();
        let entries = toc1(&s);
        let want = if others == 1 { "2.\tNext\t" } else { "3.\tNext\t" };
        assert_eq!(entries.len(), 2, "others {others}: {entries:?}");
        assert!(entries.last().is_some_and(|e| e.starts_with(want)), "others {others}: {entries:?}");
    }
}

/// #4535: in a cell where every paragraph is a numbered heading deleted as a whole, Accept All
/// removes them from the end but keeps the first, emptied, so it keeps its number and the next
/// heading's entry counts it. With a paragraph that is not deleted in front, none is left.
#[test]
fn toc_counts_the_one_heading_left_in_a_cell_of_deleted_headings() {
    for front in [false, true] {
        let mut s = Session::new(doc4me_doc::Document::from_text("One\nNext\nEnd"));
        let num = numbered_headings(&mut s, &["One", "Next"]);
        let gone = || {
            let mut p = doc4me_doc::Paragraph::with_text("Gone", doc4me_doc::CharProps { del: Some(0), ..Default::default() });
            p.mark.del = Some(0);
            p.props.style = Some("Heading1".into());
            p.props.numbering = Some(doc4me_doc::props::NumRef { num, level: 0 });
            doc4me_doc::Block::Para(p)
        };
        let mut blocks = Vec::new();
        if front {
            blocks.push(doc4me_doc::Block::Para(doc4me_doc::Paragraph::new()));
        }
        blocks.push(gone());
        blocks.push(gone());
        let mut cell = doc4me_doc::table::Cell::empty();
        cell.blocks = blocks.into_iter().map(std::sync::Arc::new).collect();
        let table = doc4me_doc::table::Table {
            grid: vec![200.0],
            rows: vec![doc4me_doc::table::Row { cells: vec![cell], ..Default::default() }],
            ..Default::default()
        };
        s.doc.body.insert(1, std::sync::Arc::new(doc4me_doc::Block::Table(table)));
        s.run("caret.docEnd", &json!({})).unwrap();
        s.run("references.toc", &json!({})).unwrap();
        s.run("references.updateToc", &json!({})).unwrap();
        let entries = toc1(&s);
        let want = if front { "2.\tNext\t" } else { "3.\tNext\t" };
        assert_eq!(entries.len(), 2, "front {front}: {entries:?}");
        assert!(entries.last().is_some_and(|e| e.starts_with(want)), "front {front}: {entries:?}");
    }
}

/// #4535: a TC field in tracked-deleted text adds no entry (`\f`), whether its heading is deleted
/// as a whole or only the field's run is.
#[test]
fn toc_skips_tc_fields_in_tracked_deletions() {
    let mut s = Session::new(doc4me_doc::Document::from_text("Intro\nGone\nKept\nLive words\nBody"));
    s.run("select.text", &json!({"text": "Gone"})).unwrap();
    s.run("styles.apply", &json!({"style": "Heading 1"})).unwrap();
    for (t, entry) in [("Gone", "Alpha mark"), ("Kept", "Beta mark"), ("Live words", "Gamma mark")] {
        s.run("select.text", &json!({"text": t})).unwrap();
        s.run("caret.end", &json!({})).unwrap();
        s.run("insert.field", &json!({"instr": format!("TC \"{entry}\" \\l 1")})).unwrap();
    }
    s.run("caret.docEnd", &json!({})).unwrap();
    s.run("references.toc", &json!({"tcFields": true})).unwrap();
    let before = toc1(&s);
    assert!(before.iter().any(|e| e.contains("Alpha mark")) && before.iter().any(|e| e.contains("Beta mark")), "{before:?}");
    s.run("review.trackChanges", &json!({"value": true})).unwrap();
    // The heading with its TC field and paragraph mark, then only the field in "Kept".
    s.run("select.range", &json!({"anchor": {"block": 1, "off": 0}, "focus": {"block": 2, "off": 0}})).unwrap();
    s.run("text.delete", &json!({})).unwrap();
    // The TOC bookmarked the paragraph, so the TC field is not its first object.
    let field = s.doc.body[2].as_para().unwrap().objects_with_offsets().find(|(_, o)| matches!(o, InlineObject::Field { .. })).unwrap().0;
    let end = field + doc4me_doc::para::OBJ.len_utf8();
    s.run("select.range", &json!({"anchor": {"block": 2, "off": field}, "focus": {"block": 2, "off": end}})).unwrap();
    s.run("text.delete", &json!({})).unwrap();
    assert!(s.doc.body[2].as_para().unwrap().deleted_ranges().iter().any(|r| r.contains(&field)), "the field's run is tracked-deleted");
    // A word beside a TC field: the field stays live and keeps its entry.
    s.run("select.text", &json!({"text": "words"})).unwrap();
    s.run("text.delete", &json!({})).unwrap();
    assert!(!s.doc.body[3].as_para().unwrap().deleted_ranges().is_empty(), "the word is tracked-deleted");
    s.run("references.updateToc", &json!({})).unwrap();
    let after = toc1(&s);
    assert!(!after.iter().any(|e| e.contains("Alpha mark") || e.contains("Beta mark")), "{after:?}");
    assert!(after.iter().any(|e| e.contains("Gamma mark")), "{after:?}");
}

/// A REF to a bookmark around a numbered equation keeps its stored result, in output and after F9:
/// the equation's text is its linear source, which the field would show as raw code. A REF to a
/// bookmark beside the equation still shows that bookmark's new text.
#[test]
fn a_reference_to_a_bookmark_holding_an_equation_keeps_its_result() {
    let mut s = Session::new(doc4me_doc::Document::from_text("Sum  (1) end\nRefs "));
    let at = |off: usize| doc4me_doc::Pos { story: StoryRef::Body, path: doc4me_doc::Path::top(0), off };
    let eq = InlineObject::Equation { linear: "a/b".into(), display: false, math: Default::default() };
    s.doc.insert_object(&at(4), eq, &Default::default()).unwrap();
    let len = s.doc.para(StoryRef::Body, &doc4me_doc::Path::top(0)).unwrap().len();
    s.sel = crate::Selection { anchor: at(0), focus: at(len - 4) };
    s.run("insert.bookmark", &json!({"name": "Whole"})).unwrap();
    s.run("select.text", &json!({"text": "end"})).unwrap();
    s.run("insert.bookmark", &json!({"name": "Beside"})).unwrap();
    s.run("caret.docEnd", &json!({})).unwrap();
    for instr in ["REF Whole \\h", "REF Beside \\h"] {
        s.run("insert.field", &json!({"instr": instr, "result": "x"})).unwrap();
        s.run("text.insert", &json!({"text": " "})).unwrap();
    }
    let last = stale_last_paragraph(&mut s, "Eq. 1");
    let out = output_fields(&s.doc).expect("the REF beside the equation changes");
    assert_eq!(results_in(&out, &last), ["Eq. 1", "end"]);
    s.run("references.updateFields", &json!({})).unwrap();
    assert_eq!(results_in(&s.doc, &last), ["Eq. 1", "end"]);
}

#[test]
fn one_update_gives_a_list_below_a_growing_contents_table_its_final_pages() {
    let text = (1..=40).map(|i| format!("Part {i}")).collect::<Vec<_>>().join("\n");
    let mut s = Session::new(doc4me_doc::Document::from_text(&format!("{text}\nKiln")));
    s.run("select.text", &json!({"text": "Kiln"})).unwrap();
    s.run("references.caption", &json!({"label": "Figure", "text": "Kiln"})).unwrap();
    s.run("caret.docEnd", &json!({})).unwrap();
    s.run("text.newParagraph", &json!({})).unwrap();
    s.run("references.tableOfFigures", &json!({})).unwrap();
    s.run("caret.docStart", &json!({})).unwrap();
    s.run("references.toc", &json!({})).unwrap();
    // New headings: the next update makes the contents table much longer.
    for path in s.doc.para_paths(StoryRef::Body) {
        if s.doc.para(StoryRef::Body, &path).is_some_and(|p| p.plain_text().starts_with("Part ")) {
            s.doc.para_mut(StoryRef::Body, &path).unwrap().props.style = Some("Heading1".into());
        }
    }
    s.touch();
    s.run("references.updateFields", &json!({})).unwrap();

    let paths = s.doc.para_paths(StoryRef::Body);
    let text = |s: &Session, path: &Path| s.doc.para(StoryRef::Body, path).unwrap().plain_text();
    let caption = paths.iter().find(|p| text(&s, p) == "Figure 1: Kiln").unwrap().clone();
    let entry = paths.iter().map(|p| text(&s, p)).find(|t| t.starts_with("Figure 1: Kiln\t")).unwrap();
    let page = page_label(&mut s, &Pos { story: StoryRef::Body, path: caption, off: 0 });
    assert_eq!(entry, format!("Figure 1: Kiln\t{page}"));
}

#[test]
fn rejecting_a_new_note_leaves_its_story_and_restores_the_body() {
    for command in ["references.footnote", "references.endnote"] {
        let mut s = Session::new(doc4me_doc::Document::from_text("before after"));
        let at = Pos::body(0, "before".len());
        s.sel = Selection::caret(at.clone());
        s.run("review.trackChanges", &json!({"value":true})).unwrap();
        s.run(command, &json!({"text":"new note"})).unwrap();
        let note = s.sel.focus.story;
        assert_ne!(note, StoryRef::Body);
        let changes = s.run("review.changes", &json!({})).unwrap();
        assert!(
            changes
                .as_array()
                .unwrap()
                .iter()
                .any(|change| { change["kind"] == "insert" && change["start"]["off"] == at.off && change["end"]["off"] == at.off + OBJ.len_utf8() }),
            "{command}: {changes}"
        );
        s.run("review.rejectAll", &json!({})).unwrap();
        assert_eq!(s.sel.focus, at);
        assert_eq!(s.doc.plain_text(StoryRef::Body), "before after");
        assert!(!s.doc.shown_stories().contains(&note));
        let saved = doc4me_docx::read(&doc4me_docx::write(&s.doc).unwrap()).unwrap();
        assert!(!saved.parts.values().any(|p| matches!(p.kind, PartKind::Footnote | PartKind::Endnote)));
    }
}

#[test]
fn a_protected_note_replacing_text_can_be_reviewed_after_reopening() {
    for command in ["references.footnote", "references.endnote"] {
        let mut s = Session::new(doc4me_doc::Document::from_text("before word after"));
        s.run("review.restrict", &json!({"mode":"trackedChanges"})).unwrap();
        s.run("select.text", &json!({"text":"word"})).unwrap();
        s.run(command, &json!({"text":"new note", "mark":"*"})).unwrap();
        let bytes = doc4me_docx::write(&s.doc).unwrap();
        for accept in [false, true] {
            let mut reopened = Session::new(doc4me_docx::read(&bytes).unwrap());
            reopened.run("review.restrict", &json!({"stop":true})).unwrap();
            reopened.run(if accept { "review.acceptAll" } else { "review.rejectAll" }, &json!({})).unwrap();
            let para = reopened.doc.para_at(&Pos::body(0, 0)).unwrap();
            if accept {
                let [InlineObject::NoteRef { id, .. }] = para.objects.as_slice() else { panic!("missing {command}") };
                assert!(reopened.doc.plain_text(StoryRef::Part(*id)).contains("new note"));
                assert!(!para.text.contains("word"));
            } else {
                assert!(para.objects.is_empty(), "{command}");
                assert_eq!(reopened.doc.plain_text(StoryRef::Body), "before word after");
            }
        }
    }
}

#[test]
fn rejecting_a_note_inserted_inside_a_new_note_returns_the_caret_to_the_body() {
    let mut s = Session::new(doc4me_doc::Document::from_text("before after"));
    let at = Pos::body(0, "before".len());
    s.sel = Selection::caret(at.clone());
    s.run("review.trackChanges", &json!({"value":true})).unwrap();
    s.run("references.footnote", &json!({"text":"outer"})).unwrap();
    s.run("references.footnote", &json!({"text":"inner"})).unwrap();
    s.run("review.rejectAll", &json!({})).unwrap();
    assert_eq!(s.sel.focus, at);
    assert!(s.doc.shown_stories().contains(&s.sel.focus.story));
    s.run("review.trackChanges", &json!({"value":false})).unwrap();
    s.run("text.insert", &json!({"text":"X"})).unwrap();
    assert_eq!(s.doc.plain_text(StoryRef::Body), "beforeX after");
}

#[test]
fn rejecting_one_reference_keeps_the_caret_in_a_still_referenced_note() {
    let mut s = Session::new(doc4me_doc::Document::from_text("before after"));
    s.run("review.trackChanges", &json!({"value":true})).unwrap();
    s.run("references.footnote", &json!({"text":"shared note"})).unwrap();
    let caret = s.sel.focus.clone();
    // Model a second reference from the same paragraph that predates tracking.
    let reference = s.doc.para_at(&Pos::body(0, 0)).unwrap().objects[0].clone();
    s.doc.insert_object(&s.doc.end_of(StoryRef::Body), reference, &CharProps::default()).unwrap();
    s.run("review.rejectAll", &json!({})).unwrap();
    assert!(s.doc.shown_stories().contains(&caret.story));
    assert_eq!(s.sel.focus, caret);
}

fn caption_test_picture() -> String {
    crate::cmd::insert::base64_encode(&crate::tests::tiny_png())
}

/// The results of the fields in the paragraph at `path` of `d`.
fn results_in(d: &doc4me_doc::Document, path: &doc4me_doc::Path) -> Vec<String> {
    d.para(StoryRef::Body, path)
        .unwrap()
        .objects
        .iter()
        .filter_map(|o| match o {
            InlineObject::Field { result, .. } => Some(result.clone()),
            _ => None,
        })
        .collect()
}

/// Set every field result in the last body paragraph of `s` to `stale`; that paragraph's path.
fn stale_last_paragraph(s: &mut Session, stale: &str) -> doc4me_doc::Path {
    let last = s.doc.para_paths(StoryRef::Body).pop().unwrap();
    let para = s.doc.para_mut(StoryRef::Body, &last).unwrap();
    for o in &mut para.objects {
        if let InlineObject::Field { result, .. } = o {
            *result = stale.into();
        }
    }
    para.touch();
    last
}

/// The page number of the page holding `pos`, as the lists write it.
fn page_label(s: &mut Session, pos: &Pos) -> String {
    let formats = crate::cmd::references::page_formats(s);
    let layout = s.page_layout();
    crate::cmd::references::page_label_or_first(&layout, &formats, pos).1
}
