//! #1329: table deletion, Change Case and field unlink respect locked content controls and
//! Track Changes (Reject All restores what they changed).

use doc4me_doc::para::{InlineObject, OBJ};
use doc4me_doc::{Pos, StoryRef, Table};
use serde_json::{Value, json};

use crate::{Selection, Session};

fn run(s: &mut Session, id: &str, v: Value) -> Value {
    s.run(id, &v).unwrap_or_else(|e| panic!("{id}: {e}"))
}

/// The first paragraph's text without its tracked deletions.
fn visible(s: &Session) -> String {
    let Some(p) = s.doc.para_at(&Pos::body(0, 0)) else { return String::new() };
    p.run_ranges().filter(|(_, c)| c.del.is_none()).filter_map(|(r, _)| p.text.get(r)).collect::<String>().replace(OBJ, "")
}

fn table(s: &Session) -> Option<&Table> {
    s.doc.body.iter().find_map(|b| b.as_table())
}

/// Every cell's text, row by row (deleted text included).
fn cells(s: &Session) -> Vec<Vec<String>> {
    table(s)
        .map(|t| {
            t.rows
                .iter()
                .map(|r| r.cells.iter().map(|c| c.blocks.iter().filter_map(|b| b.as_para()).map(|p| p.plain_text()).collect()).collect())
                .collect()
        })
        .unwrap_or_default()
}

/// Whether every character of every cell in `which` is a tracked deletion.
fn cells_deleted(s: &Session, which: &[(usize, usize)]) -> bool {
    let Some(t) = table(s) else { return false };
    which.iter().all(|(r, c)| {
        let cell = &t.rows[*r].cells[*c];
        cell.blocks.iter().filter_map(|b| b.as_para()).all(|p| p.run_ranges().all(|(_, props)| props.del.is_some()))
    })
}

/// A 2×2 table holding A1 B1 / A2 B2, the caret in A1 (at its start).
fn table_session() -> Session {
    let mut s = Session::new(doc4me_doc::Document::new());
    run(&mut s, "insert.table", json!({"rows": 2, "cols": 2}));
    for (i, t) in ["A1", "B1", "A2", "B2"].iter().enumerate() {
        if i > 0 {
            run(&mut s, "text.tab", json!({}));
        }
        run(&mut s, "text.insert", json!({"text": t}));
    }
    caret_in(&mut s, 0, 0, 0);
    s
}

fn caret_in(s: &mut Session, r: u32, c: u32, off: usize) {
    s.sel = Selection::caret(Pos { story: StoryRef::Body, path: doc4me_doc::Path(vec![0, r, c, 0]), off });
}

/// [`table_session`] with "A1" in a content control tagged `ctl`, locked with `lock`.
fn locked_table(lock: &str) -> Session {
    let mut s = table_session();
    let at = |off| Pos { story: StoryRef::Body, path: doc4me_doc::Path(vec![0, 0, 0, 0]), off };
    // A partial selection inside the paragraph (not the whole paragraph) wraps inline.
    s.sel = Selection { anchor: at(0), focus: at(1) };
    run(&mut s, "developer.richText", json!({"tag": "ctl"}));
    run(&mut s, "developer.properties", json!({"control": "ctl", lock: true}));
    caret_in(&mut s, 0, 0, 0);
    s
}

#[test]
fn table_deletes_refuse_a_control_locked_against_deletion() {
    for id in ["table.deleteTable", "table.deleteRow", "table.deleteColumn", "table.deleteCells"] {
        let mut s = locked_table("lockDelete");
        let before = s.doc.clone();
        assert!(s.run(id, &json!({})).is_err(), "{id} deleted a locked control");
        assert_eq!(s.doc, before, "{id} changed the document");
        assert!(s.status.contains("can't be deleted"), "{id}: {}", s.status);
    }
}

#[test]
fn tracked_table_delete_marks_the_text_deleted_and_reject_all_restores_it() {
    let mut s = table_session();
    run(&mut s, "review.trackChanges", json!({"value": true}));
    run(&mut s, "table.deleteTable", json!({}));
    // Like Word: the structure stays, its text is marked deleted.
    assert!(table(&s).is_some(), "the table was removed under Track Changes");
    assert_eq!(cells(&s), [["A1", "B1"], ["A2", "B2"]]);
    assert!(cells_deleted(&s, &[(0, 0), (0, 1), (1, 0), (1, 1)]));
    run(&mut s, "review.rejectAll", json!({}));
    assert_eq!(cells(&s), [["A1", "B1"], ["A2", "B2"]]);
    assert!(!cells_deleted(&s, &[(0, 0)]) && s.doc.revisions.is_empty());
}

#[test]
fn tracked_row_column_and_cell_deletes_mark_their_text_deleted() {
    for (id, gone, kept) in [
        ("table.deleteRow", vec![(0, 0), (0, 1)], vec![(1, 0), (1, 1)]),
        ("table.deleteColumn", vec![(0, 0), (1, 0)], vec![(0, 1), (1, 1)]),
        ("table.deleteCells", vec![(0, 0)], vec![(0, 1), (1, 0), (1, 1)]),
    ] {
        let mut s = table_session();
        run(&mut s, "review.trackChanges", json!({"value": true}));
        run(&mut s, id, json!({}));
        assert_eq!(cells(&s), [["A1", "B1"], ["A2", "B2"]], "{id} changed the structure");
        assert!(cells_deleted(&s, &gone), "{id}: text not marked deleted");
        for k in &kept {
            assert!(!cells_deleted(&s, &[*k]), "{id}: {k:?} marked deleted");
        }
        run(&mut s, "review.rejectAll", json!({}));
        assert_eq!(cells(&s), [["A1", "B1"], ["A2", "B2"]]);
        assert!(s.doc.revisions.is_empty(), "{id}");
    }
}

#[test]
fn accepting_a_tracked_row_or_table_deletion_takes_the_rows_out() {
    let mut s = table_session();
    run(&mut s, "review.trackChanges", json!({"value": true}));
    run(&mut s, "table.deleteRow", json!({}));
    let list = run(&mut s, "review.changes", json!({}));
    assert!(list.to_string().contains("Deleted row"), "{list}");
    let mut one = Session::new(s.doc.clone());
    run(&mut s, "review.acceptAll", json!({}));
    assert_eq!(cells(&s), [["A2", "B2"]]);
    assert!(s.doc.revisions.is_empty());
    // The same for the changes in a selection.
    run(&mut one, "select.all", json!({}));
    run(&mut one, "review.accept", json!({}));
    assert_eq!(cells(&one), [["A2", "B2"]]);
    // The whole table.
    let mut s = table_session();
    run(&mut s, "review.trackChanges", json!({"value": true}));
    run(&mut s, "table.deleteTable", json!({}));
    run(&mut s, "review.acceptAll", json!({}));
    assert!(table(&s).is_none());
    assert!(s.doc.body.last().is_some_and(|b| b.as_para().is_some()));
}

#[test]
fn tracked_row_insertions_are_marked_and_reject_away() {
    for id in ["table.insertRowAbove", "table.insertRows"] {
        for all in [true, false] {
            let mut s = table_session();
            run(&mut s, "review.trackChanges", json!({"value": true}));
            run(&mut s, id, json!({}));
            assert_eq!(cells(&s).len(), 3, "{id}");
            let marked = table(&s).unwrap().rows.iter().filter(|r| r.props.ins.is_some()).count();
            assert_eq!(marked, 1, "{id}");
            if all {
                run(&mut s, "review.rejectAll", json!({}));
            } else {
                run(&mut s, "select.all", json!({}));
                run(&mut s, "review.reject", json!({}));
            }
            assert_eq!(cells(&s), [["A1", "B1"], ["A2", "B2"]], "{id} {all}");
        }
    }
    // Deleting a row this author inserted takes it out at once.
    let mut s = table_session();
    run(&mut s, "review.trackChanges", json!({"value": true}));
    run(&mut s, "table.insertRows", json!({}));
    run(&mut s, "text.insert", json!({"text": "new"}));
    run(&mut s, "table.deleteRow", json!({}));
    assert_eq!(cells(&s), [["A1", "B1"], ["A2", "B2"]]);
    // Without Track Changes nothing is marked.
    let mut s = table_session();
    run(&mut s, "table.insertRows", json!({}));
    assert!(table(&s).unwrap().rows.iter().all(|r| r.props.ins.is_none()));
}

#[test]
fn a_tracked_column_deletion_is_accepted_and_rejected_as_one() {
    for how in ["all", "selection", "one"] {
        for accept in [true, false] {
            let mut s = table_session();
            run(&mut s, "review.trackChanges", json!({"value": true}));
            run(&mut s, "table.deleteColumn", json!({}));
            assert_eq!(cells(&s), [["A1", "B1"], ["A2", "B2"]]);
            assert!(run(&mut s, "review.changes", json!({})).to_string().contains("Deleted cell"));
            let verb = if accept { "accept" } else { "reject" };
            match how {
                "all" => run(&mut s, &format!("review.{verb}All"), json!({})),
                "selection" => {
                    run(&mut s, "select.all", json!({}));
                    run(&mut s, &format!("review.{verb}"), json!({}))
                }
                _ => {
                    // The tracked text at the caret, then the column.
                    caret_in(&mut s, 1, 0, 0);
                    run(&mut s, &format!("review.{verb}"), json!({}));
                    caret_in(&mut s, 1, 0, 0);
                    run(&mut s, &format!("review.{verb}"), json!({}))
                }
            };
            let t = table(&s).unwrap();
            assert!(t.rows.iter().flat_map(|r| &r.cells).all(|c| c.props.del.is_none()), "{how} {verb}");
            if accept {
                assert_eq!(cells(&s), [["B1"], ["B2"]], "{how}");
                assert_eq!((t.cols(), t.rows[0].props.grid_after), (1, 0), "{how}");
            } else {
                assert_eq!(cells(&s), [["A1", "B1"], ["A2", "B2"]], "{how}");
            }
        }
    }
}

#[test]
fn a_tracked_column_insertion_rejects_back_to_the_columns_it_was() {
    let mut s = table_session();
    let before = table(&s).unwrap().grid.clone();
    run(&mut s, "review.trackChanges", json!({"value": true}));
    run(&mut s, "table.insertColumnLeft", json!({}));
    assert_eq!(table(&s).unwrap().rows.iter().flat_map(|r| &r.cells).filter(|c| c.props.ins.is_some()).count(), 2);
    let mut kept = Session::new(s.doc.clone());
    run(&mut s, "review.rejectAll", json!({}));
    assert_eq!(cells(&s), [["A1", "B1"], ["A2", "B2"]]);
    let after = &table(&s).unwrap().grid;
    assert!(after.len() == before.len() && after.iter().zip(&before).all(|(a, b)| (a - b).abs() < 0.1), "{after:?} vs {before:?}");
    run(&mut kept, "review.acceptAll", json!({}));
    assert_eq!(table(&kept).unwrap().cols(), 3);
    assert!(table(&kept).unwrap().rows.iter().flat_map(|r| &r.cells).all(|c| c.props.ins.is_none()));
}

#[test]
fn a_tracked_cell_deletion_resolves_with_its_cell() {
    for accept in [true, false] {
        let mut s = table_session();
        let r = crate::cmd::new_revision(&mut s, doc4me_doc::RevisionKind::Delete);
        let tp = doc4me_doc::Path(vec![s.doc.body.iter().position(|b| b.as_table().is_some()).unwrap() as u32]);
        s.doc.table_mut(StoryRef::Body, &tp).unwrap().rows[0].cells[0].props.del = Some(r);
        caret_in(&mut s, 0, 0, 0);
        run(&mut s, if accept { "review.accept" } else { "review.reject" }, json!({}));
        let t = table(&s).unwrap();
        assert_eq!((t.rows[0].cells.len(), t.rows[0].props.grid_after), if accept { (1, 1) } else { (2, 0) });
        assert!(t.rows.iter().flat_map(|r| &r.cells).all(|c| c.props.del.is_none()));
    }
}

#[test]
fn tracked_table_delete_over_tracked_insertions_rejects_back_to_the_original() {
    let mut s = table_session();
    run(&mut s, "review.trackChanges", json!({"value": true}));
    // One insertion by this author, one by another.
    caret_in(&mut s, 0, 0, 2);
    run(&mut s, "text.insert", json!({"text": "x"}));
    let me = s.author.clone();
    s.author = "Other".into();
    caret_in(&mut s, 1, 1, 2);
    run(&mut s, "text.insert", json!({"text": "y"}));
    s.author = me;
    caret_in(&mut s, 0, 0, 0);
    run(&mut s, "table.deleteTable", json!({}));
    assert!(table(&s).is_some());
    run(&mut s, "review.rejectAll", json!({}));
    assert_eq!(cells(&s), [["A1", "B1"], ["A2", "B2"]]);
    assert!(s.doc.revisions.is_empty());
}

/// "hello world" with "hello" in a rich text control tagged `ctl`.
fn hello_in_control(lock: Option<&str>) -> Session {
    let mut s = Session::new(doc4me_doc::Document::new());
    run(&mut s, "text.insert", json!({"text": "hello world"}));
    s.sel = Selection { anchor: Pos::body(0, 0), focus: Pos::body(0, 5) };
    run(&mut s, "developer.richText", json!({"tag": "ctl"}));
    if let Some(l) = lock {
        run(&mut s, "developer.properties", json!({"control": "ctl", l: true}));
    }
    s
}

#[test]
fn change_case_refuses_content_locked_against_editing() {
    let mut s = hello_in_control(Some("lockEdit"));
    let w = OBJ.len_utf8();
    // Just the control's content, and the whole paragraph.
    for (a, b) in [(w, w + 5), (0, 11 + 2 * w)] {
        s.sel = Selection { anchor: Pos::body(0, a), focus: Pos::body(0, b) };
        let before = s.doc.clone();
        assert!(s.run("format.changeCase", &json!({"mode": "upper"})).is_err(), "{a}..{b}");
        assert_eq!(s.doc, before);
    }
    // Locked against deletion only: the content may change.
    let mut s = hello_in_control(Some("lockDelete"));
    s.sel = Selection { anchor: Pos::body(0, 0), focus: Pos::body(0, 11 + 2 * w) };
    run(&mut s, "format.changeCase", json!({"mode": "upper"}));
    assert_eq!(s.doc.plain_text(StoryRef::Body), "HELLO WORLD");
}

#[test]
fn tracked_change_case_rejects_back_to_the_original_case() {
    let mut s = Session::new(doc4me_doc::Document::new());
    run(&mut s, "text.insert", json!({"text": "hello World"}));
    run(&mut s, "review.trackChanges", json!({"value": true}));
    run(&mut s, "select.all", json!({}));
    run(&mut s, "format.changeCase", json!({"mode": "upper"}));
    assert_eq!(visible(&s), "HELLO WORLD");
    // The selection still covers the converted text.
    let (a, b) = s.sel.ordered();
    assert_eq!((a.off, b.off), (0, s.doc.para_at(&a).map(|p| p.len()).unwrap_or(0)));
    run(&mut s, "review.rejectAll", json!({}));
    assert_eq!(s.doc.plain_text(StoryRef::Body), "hello World");
    assert!(s.doc.revisions.is_empty());
    // Accept All keeps the new case.
    run(&mut s, "select.all", json!({}));
    run(&mut s, "format.changeCase", json!({"mode": "upper"}));
    run(&mut s, "review.acceptAll", json!({}));
    assert_eq!(s.doc.plain_text(StoryRef::Body), "HELLO WORLD");
}

#[test]
fn tracked_change_case_of_own_insertion_stays_an_insertion() {
    let mut s = Session::new(doc4me_doc::Document::new());
    run(&mut s, "text.insert", json!({"text": "keep "}));
    run(&mut s, "review.trackChanges", json!({"value": true}));
    run(&mut s, "text.insert", json!({"text": "new"}));
    s.sel = Selection { anchor: Pos::body(0, 5), focus: Pos::body(0, 8) };
    run(&mut s, "format.changeCase", json!({"mode": "upper"}));
    assert_eq!(s.doc.plain_text(StoryRef::Body), "keep NEW", "no deleted copy of text that never existed");
    run(&mut s, "review.rejectAll", json!({}));
    assert_eq!(s.doc.plain_text(StoryRef::Body), "keep ");
}

/// "Made by {AUTHOR} on " with "by {AUTHOR} on" in a rich text control tagged `ctl`.
fn field_in_control(lock: &str) -> (Session, Pos) {
    let mut s = Session::new(doc4me_doc::Document::new());
    s.doc.core.creator = "Ada".into();
    run(&mut s, "text.insert", json!({"text": "Made by "}));
    run(&mut s, "insert.field", json!({"instr": "AUTHOR", "result": "Ada"}));
    run(&mut s, "text.insert", json!({"text": " on "}));
    let w = OBJ.len_utf8();
    s.sel = Selection { anchor: Pos::body(0, 5), focus: Pos::body(0, 8 + w + 3) };
    run(&mut s, "developer.richText", json!({"tag": "ctl"}));
    run(&mut s, "developer.properties", json!({"control": "ctl", lock: true}));
    let p = s.doc.para_at(&Pos::body(0, 0)).unwrap();
    let off = p.object_offsets().into_iter().find(|o| matches!(p.object_at(*o), Some(InlineObject::Field { .. }))).unwrap();
    (s, Pos::body(0, off))
}

#[test]
fn unlink_refuses_a_field_in_content_locked_against_editing() {
    let (mut s, at) = field_in_control("lockEdit");
    s.sel = Selection::caret(at);
    let before = s.doc.clone();
    assert!(s.run("fields.unlink", &json!({})).is_err());
    assert_eq!(s.doc, before);
    // Locked against deletion only: unlinking is an edit of the content, allowed.
    let (mut s, at) = field_in_control("lockDelete");
    s.sel = Selection::caret(at);
    run(&mut s, "fields.unlink", json!({}));
    assert!(s.doc.plain_text(StoryRef::Body).contains("by Ada on"));
}

#[test]
fn tracked_unlink_keeps_the_result_as_plain_text() {
    let mut s = Session::new(doc4me_doc::Document::new());
    s.doc.core.creator = "Ada".into();
    run(&mut s, "text.insert", json!({"text": "Made by "}));
    run(&mut s, "insert.field", json!({"instr": "AUTHOR", "result": "Ada"}));
    run(&mut s, "review.trackChanges", json!({"value": true}));
    s.sel = Selection::caret(Pos::body(0, 8));
    run(&mut s, "fields.unlink", json!({}));
    // Like Word, not tracked: the result is ordinary text, shown and kept by Reject All.
    assert_eq!(visible(&s), "Made by Ada");
    assert!(s.doc.para_at(&Pos::body(0, 0)).unwrap().objects.is_empty());
    run(&mut s, "review.rejectAll", json!({}));
    assert_eq!(s.doc.plain_text(StoryRef::Body), "Made by Ada");
}

#[test]
fn tracked_delete_table_removes_a_table_with_no_live_text() {
    // Its text deleted and accepted leaves an empty grid; deleting that takes the table out.
    let mut s = table_session();
    run(&mut s, "review.trackChanges", json!({"value": true}));
    for (r, c) in [(0, 0), (0, 1), (1, 0), (1, 1)] {
        let at = |off| Pos { story: StoryRef::Body, path: doc4me_doc::Path(vec![0, r, c, 0]), off };
        s.sel = Selection { anchor: at(0), focus: at(2) };
        run(&mut s, "text.delete", json!({}));
    }
    run(&mut s, "review.acceptAll", json!({}));
    assert!(table(&s).is_some());
    caret_in(&mut s, 0, 0, 0);
    run(&mut s, "table.deleteTable", json!({}));
    assert!(table(&s).is_none(), "an empty table can't be deleted under Track Changes");
    assert!(s.doc.revisions.is_empty(), "no unused revision");
    // A fresh empty table too.
    let mut s = Session::new(doc4me_doc::Document::new());
    run(&mut s, "review.trackChanges", json!({"value": true}));
    run(&mut s, "insert.table", json!({"rows": 2, "cols": 2}));
    let revs = s.doc.revisions.len();
    run(&mut s, "table.deleteTable", json!({}));
    assert!(table(&s).is_none());
    assert_eq!(s.doc.revisions.len(), revs);
}

/// A 2×2 table whose first row is one cell "Title" across both columns; A | B below; caret in A.
fn merged_title_table(lock: Option<&str>) -> Session {
    let mut s = Session::new(doc4me_doc::Document::new());
    run(&mut s, "insert.table", json!({"rows": 2, "cols": 2}));
    let at = |r, c| Pos { story: StoryRef::Body, path: doc4me_doc::Path(vec![0, r, c, 0]), off: 0 };
    s.sel = Selection { anchor: at(0, 0), focus: at(0, 1) };
    run(&mut s, "table.merge", json!({}));
    assert_eq!(table(&s).unwrap().rows[0].cells.len(), 1);
    caret_in(&mut s, 0, 0, 0);
    run(&mut s, "text.insert", json!({"text": "Title"}));
    caret_in(&mut s, 1, 0, 0);
    run(&mut s, "text.insert", json!({"text": "A"}));
    caret_in(&mut s, 1, 1, 0);
    run(&mut s, "text.insert", json!({"text": "B"}));
    if let Some(l) = lock {
        let p = |off| Pos { story: StoryRef::Body, path: doc4me_doc::Path(vec![0, 0, 0, 0]), off };
        s.sel = Selection { anchor: p(0), focus: p(2) };
        run(&mut s, "developer.richText", json!({"tag": "ctl"}));
        run(&mut s, "developer.properties", json!({"control": "ctl", l: true}));
    }
    caret_in(&mut s, 1, 0, 0);
    s
}

#[test]
fn delete_columns_leaves_a_merged_cell_that_keeps_a_column_alone() {
    // With the caret in A, and with A's column selected, which has the title in it.
    for (selected, command) in [(false, "table.deleteColumn"), (true, "table.deleteColumn"), (true, "text.backspace")] {
        let delete = |s: &mut Session| {
            if selected {
                run(s, "table.selectColumn", json!({}));
            }
            run(s, command, json!({}));
        };
        // Tracked: only A is marked deleted, not the merged title.
        let mut s = merged_title_table(None);
        run(&mut s, "review.trackChanges", json!({"value": true}));
        delete(&mut s);
        assert!(cells_deleted(&s, &[(1, 0)]));
        assert!(!cells_deleted(&s, &[(0, 0)]), "the merged title was struck");
        assert!(!cells_deleted(&s, &[(1, 1)]));
        // Untracked: a lockDelete control in the title doesn't stop the column going.
        let mut s = merged_title_table(Some("lockDelete"));
        delete(&mut s);
        assert_eq!(table(&s).map(|t| t.grid.len()), Some(1));
        assert_eq!(s.doc.control_ranges(StoryRef::Body).len(), 1);
    }
}

#[test]
fn tracked_row_and_column_deletes_over_tracked_changes_reject_back_to_the_original() {
    for id in ["table.deleteRow", "table.deleteColumn"] {
        let mut s = table_session();
        run(&mut s, "review.trackChanges", json!({"value": true}));
        caret_in(&mut s, 0, 0, 2);
        run(&mut s, "text.insert", json!({"text": "x"}));
        let me = s.author.clone();
        s.author = "Other".into();
        caret_in(&mut s, 0, 1, 2);
        run(&mut s, "text.insert", json!({"text": "y"}));
        caret_in(&mut s, 1, 0, 2);
        run(&mut s, "text.insert", json!({"text": "z"}));
        // And a deletion already there.
        s.sel = Selection {
            anchor: Pos { story: StoryRef::Body, path: doc4me_doc::Path(vec![0, 0, 0, 0]), off: 0 },
            focus: Pos { story: StoryRef::Body, path: doc4me_doc::Path(vec![0, 0, 0, 0]), off: 1 },
        };
        run(&mut s, "text.delete", json!({}));
        s.author = me;
        caret_in(&mut s, 0, 0, 0);
        run(&mut s, id, json!({}));
        run(&mut s, "review.rejectAll", json!({}));
        assert_eq!(cells(&s), [["A1", "B1"], ["A2", "B2"]], "{id}");
        assert!(s.doc.revisions.is_empty(), "{id}");
    }
}

fn tracked_hello() -> Session {
    let mut s = Session::new(doc4me_doc::Document::new());
    run(&mut s, "text.insert", json!({"text": "hello world"}));
    run(&mut s, "review.trackChanges", json!({"value": true}));
    run(&mut s, "select.all", json!({}));
    run(&mut s, "format.changeCase", json!({"mode": "upper"}));
    assert_eq!(visible(&s), "HELLO WORLD");
    s
}

#[test]
fn tracked_change_case_twice_reads_only_the_live_text() {
    let mut s = tracked_hello();
    run(&mut s, "format.changeCase", json!({"mode": "title"}));
    assert_eq!(visible(&s), "Hello World");
    // Shift+F3 goes on from UPPERCASE as it does untracked.
    let mut plain = Session::new(doc4me_doc::Document::new());
    run(&mut plain, "text.insert", json!({"text": "HELLO WORLD"}));
    run(&mut plain, "select.all", json!({}));
    run(&mut plain, "format.changeCase", json!({}));
    let mut s = tracked_hello();
    run(&mut s, "format.changeCase", json!({}));
    assert_eq!(visible(&s), plain.doc.plain_text(StoryRef::Body));
    run(&mut s, "review.rejectAll", json!({}));
    assert_eq!(s.doc.plain_text(StoryRef::Body), "hello world");
}

#[test]
fn tracked_change_case_handles_sharp_s_and_mixed_formatting() {
    let mut s = Session::new(doc4me_doc::Document::new());
    run(&mut s, "text.insert", json!({"text": "straße ab"}));
    s.sel = Selection { anchor: Pos::body(0, 0), focus: Pos::body(0, 3) };
    run(&mut s, "format.bold", json!({}));
    run(&mut s, "review.trackChanges", json!({"value": true}));
    run(&mut s, "select.all", json!({}));
    run(&mut s, "format.changeCase", json!({"mode": "upper"}));
    assert_eq!(visible(&s), "STRASSE AB");
    // Each inserted stretch keeps its run's formatting.
    let p = s.doc.para_at(&Pos::body(0, 0)).unwrap();
    let live: Vec<(String, bool)> =
        p.run_ranges().filter(|(_, c)| c.del.is_none()).map(|(r, c)| (p.text[r].to_string(), c.bold == Some(true))).collect();
    let bold: String = live.iter().filter(|x| x.1).map(|x| x.0.as_str()).collect();
    assert_eq!(bold, "STR");
    run(&mut s, "review.rejectAll", json!({}));
    assert_eq!(s.doc.plain_text(StoryRef::Body), "straße ab");
}

#[test]
fn tracked_delete_of_struck_table_text_keeps_it_for_reject_all() {
    for id in ["table.deleteTable", "table.deleteRow", "table.deleteColumn", "table.deleteCells"] {
        let mut s = table_session();
        run(&mut s, "review.trackChanges", json!({"value": true}));
        run(&mut s, id, json!({}));
        caret_in(&mut s, 0, 0, 0);
        // Pressed again: the text is already struck, so nothing is removed outright.
        let before = s.doc.clone();
        assert!(s.run(id, &json!({})).is_err(), "{id}");
        assert_eq!(s.doc, before, "{id}");
        assert!(s.status.contains("already marked deleted"), "{id}: {}", s.status);
        run(&mut s, "review.rejectAll", json!({}));
        assert_eq!(cells(&s), [["A1", "B1"], ["A2", "B2"]], "{id}");
    }
}

/// The second column of a table under a merged title: Copy and Cut take the title's cell and the
/// column's, and Cut leaves the grid and the control around the table.
#[test]
fn cutting_a_column_under_a_merged_title_keeps_the_grid() {
    use doc4me_doc::{Block, ContentControl, ControlWrap, Path};

    for (id, track) in [("edit.copy", false), ("edit.cut", false), ("edit.cut", true)] {
        let mut s = merged_title_table(None);
        s.doc.table_mut(StoryRef::Body, &Path(vec![0])).unwrap().controls =
            ControlWrap { open: vec![ContentControl { tag: "wrapped".into(), ..Default::default() }], close: 1 };
        s.doc.settings.track_changes = track;
        caret_in(&mut s, 1, 1, 0);
        run(&mut s, "table.selectColumn", json!({}));
        let before = s.doc.clone();
        run(&mut s, id, json!({}));
        let clip = s.clipboard.as_ref().unwrap().blocks.clone();
        let [Block::Table(copied)] = clip.as_slice() else { panic!("{id}: one table") };
        assert_eq!(copied.rows.iter().map(|r| r.cells.len()).collect::<Vec<_>>(), [1, 1], "{id}: the title and the column");
        if id == "edit.cut" {
            let left = table(&s).unwrap();
            assert_eq!((left.rows[0].cells[0].span(), left.controls.open.len()), (2, 1));
            if track {
                assert_eq!(cells(&s), [vec!["Title"], vec!["A", "B"]]);
                assert!(cells_deleted(&s, &[(0, 0), (1, 1)]) && !cells_deleted(&s, &[(1, 0)]));
            } else {
                assert_eq!(cells(&s), [vec![""], vec!["A", ""]]);
            }
            run(&mut s, "edit.undo", json!({}));
        }
        assert_eq!(s.doc, before, "{id}, tracking {track}");
    }
}

/// A column through the merged title takes the title along. A tracked Paste should link
/// to this Cut, even if an earlier Cut put exactly the same text on the clipboard.
#[test]
fn pasting_a_cut_column_links_the_table_text_not_an_earlier_cut() {
    for (earlier, moves) in [(true, true), (false, true), (true, false)] {
        let mut s = merged_title_table(None);
        run(&mut s, "caret.docEnd", json!({}));
        run(&mut s, "text.insert", json!({"text": "Title\rB\r", "raw": true}));
        s.doc.settings.track_changes = true;
        if earlier {
            s.sel = Selection { anchor: Pos::body(1, 0), focus: Pos::body(2, 1) };
            run(&mut s, "edit.cut", json!({}));
        }
        if !moves {
            run(&mut s, "review.trackingOptions", json!({"trackMoves": false}));
        }
        caret_in(&mut s, 1, 1, 0);
        run(&mut s, "table.selectColumn", json!({}));
        let pending = s.pending_move.as_ref().map(|_| s.clipboard_text.clone());
        let before = s.doc.clone();
        run(&mut s, "edit.cut", json!({}));
        if earlier {
            assert_eq!(pending.as_ref(), Some(&s.clipboard_text));
        }
        let cut = s.doc.clone();
        run(&mut s, "caret.docEnd", json!({}));
        assert!(s.sel.focus.path.cell().is_none());
        run(&mut s, "edit.paste", json!({}));
        let changes = run(&mut s, "review.changes", json!({}));
        let changes = changes.as_array().unwrap();
        if earlier {
            let old = changes.iter().find(|c| c["start"]["path"] == json!([1])).unwrap();
            assert_eq!(old["kind"], "delete", "the earlier cut is not the move source");
        }
        // The two tables, not the surrounding paragraph marks.
        // The rows of the pasted table are insertions of their own.
        let rows = |c: &Value| c["kind"] == "rowInsert";
        assert_eq!(changes.iter().filter(|c| rows(c)).count(), 2);
        let mut cells = changes.iter().filter(|c| c["start"]["path"].as_array().unwrap().len() > 1 && !rows(c));
        let name = changes.iter().find(|c| !rows(c)).unwrap()["move"].as_str();
        assert_eq!(name.is_some(), moves);
        let kinds = if moves { ["moveFrom", "moveTo"] } else { ["delete", "insert"] };
        for kind in kinds {
            for text in ["Title", "B"] {
                let change = cells.next().unwrap();
                assert_eq!(change["kind"], kind);
                assert_eq!(change["text"], text);
                assert_eq!(change["move"].as_str(), name);
            }
        }
        run(&mut s, "edit.undo", json!({}));
        assert_eq!(s.doc, cut);
        run(&mut s, "edit.undo", json!({}));
        assert_eq!(s.doc, before);
    }
}
