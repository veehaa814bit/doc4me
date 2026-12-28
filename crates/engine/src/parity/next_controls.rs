//! Tests that came with WordCraft 9c2d5b45, from `crates/engine/src/cmd/controls.rs`.
#[allow(unused_imports)] // PRE
use super::*;
#[allow(unused_imports)]
use crate::{CmdError, Selection};
#[allow(unused_imports)]
use doc4me_doc::para::InlineObject;
#[allow(unused_imports)]
use doc4me_doc::props::Align;
#[allow(unused_imports)]
use doc4me_doc::{Block, CharProps, Document, Paragraph, Path, para_block};
#[test]
fn toggling_a_check_box_drops_tracked_revisions_from_the_old_mark() {
    use doc4me_doc::props::{CharProps, PropChange};
    use doc4me_doc::{Revision, RevisionKind};
    for track_changes in [false, true] {
        let mut s = Session::new(doc4me_doc::Document::new());
        run(&mut s, "developer.checkBox", json!({"tag": "ok"}));
        let del_id = s.doc.revisions.len() as u32;
        s.doc.revisions.push(Revision::new(RevisionKind::Delete, "Ada", "2026-12-01T00:00:00Z"));
        let ins_id = s.doc.revisions.len() as u32;
        s.doc.revisions.push(Revision::new(RevisionKind::Insert, "Ada", "2026-12-01T00:00:00Z"));
        let fmt_id = s.doc.revisions.len() as u32;
        s.doc.revisions.push(Revision::new(RevisionKind::Format, "Ada", "2026-12-01T00:00:00Z"));
        let r = s.doc.control_ranges(StoryRef::Body)[0].clone();
        // Old mark carries a tracked deletion and format change, followed by a tracked insertion.
        s.doc
            .format_range(&r.content_start(), &r.end, &|c| {
                c.del = Some(del_id);
                c.fmt_change = PropChange::boxed(fmt_id, CharProps::default());
            })
            .unwrap();
        let ins_props = CharProps { ins: Some(ins_id), ..Default::default() };
        s.doc.insert_text(&r.end, "\u{2612}", &ins_props).unwrap();
        s.doc.settings.track_changes = track_changes;
        run(&mut s, "developer.toggleCheckBox", json!({"control": "ok"}));
        let r = s.doc.control_ranges(StoryRef::Body)[0].clone();
        let props = s.doc.para_at(&r.content_start()).unwrap().props_of_char(r.content_start().off).clone();
        assert_eq!(props.del, None, "track_changes={track_changes}: new mark must not inherit del");
        assert_eq!(props.ins, None, "track_changes={track_changes}: new mark must not inherit ins");
        assert_eq!(props.fmt_change, None, "track_changes={track_changes}: new mark must not inherit fmt_change");
        run(&mut s, "review.acceptAll", json!({}));
        assert_eq!(s.doc.control_ranges(StoryRef::Body).len(), 1, "track_changes={track_changes}: control stays");
        assert_eq!(text(&s), "\u{2612}", "track_changes={track_changes}: new mark survives Accept All");
    }
}

#[test]
fn inserting_a_block_control_drops_tracked_revisions_from_end_markers() {
    use doc4me_doc::props::{CharProps, PropChange};
    use doc4me_doc::{Revision, RevisionKind};

    // Block rich text control over a tracked insertion: Reject All keeps both markers balanced.
    let mut s = Session::new(doc4me_doc::Document::from_text("hello"));
    let ins_id = s.doc.revisions.len() as u32;
    s.doc.revisions.push(Revision::new(RevisionKind::Insert, "Ada", "2026-12-01T00:00:00Z"));
    let fmt_id = s.doc.revisions.len() as u32;
    s.doc.revisions.push(Revision::new(RevisionKind::Format, "Ada", "2026-12-01T00:00:00Z"));
    let p = s.doc.para_mut(StoryRef::Body, &doc4me_doc::Path::top(0)).unwrap();
    let len = p.len();
    p.format(0, len, &|c| {
        c.ins = Some(ins_id);
        c.fmt_change = PropChange::boxed(fmt_id, CharProps::default());
    })
    .unwrap();
    s.sel = crate::Selection { anchor: doc4me_doc::Pos::body(0, 0), focus: doc4me_doc::Pos::body(0, len) };
    run(&mut s, "developer.richText", json!({"tag": "block"}));
    let r = s.doc.control_ranges(StoryRef::Body)[0].clone();
    let end_props = s.doc.para_at(&r.end).unwrap().props_of_char(r.end.off).clone();
    assert_eq!((end_props.ins, end_props.del, end_props.fmt_change), (None, None, None));
    run(&mut s, "review.rejectAll", json!({}));
    assert_eq!(s.doc.control_ranges(StoryRef::Body).len(), 1);
    assert!(!s.doc.has_unbalanced_controls());

    // Repeating section over a tracked deletion: Accept All keeps both control pairs balanced.
    let mut s = Session::new(doc4me_doc::Document::from_text("item"));
    let del_id = s.doc.revisions.len() as u32;
    s.doc.revisions.push(Revision::new(RevisionKind::Delete, "Ada", "2026-12-01T00:00:00Z"));
    let p = s.doc.para_mut(StoryRef::Body, &doc4me_doc::Path::top(0)).unwrap();
    let len = p.len();
    p.format(0, len, &|c| c.del = Some(del_id)).unwrap();
    s.sel = crate::Selection { anchor: doc4me_doc::Pos::body(0, 0), focus: doc4me_doc::Pos::body(0, len) };
    run(&mut s, "developer.repeatingSection", json!({"tag": "rep"}));
    let ranges = s.doc.control_ranges(StoryRef::Body);
    assert_eq!(ranges.len(), 2);
    for r in &ranges {
        let end_props = s.doc.para_at(&r.end).unwrap().props_of_char(r.end.off).clone();
        assert_eq!((end_props.ins, end_props.del, end_props.fmt_change), (None, None, None));
    }
    run(&mut s, "review.acceptAll", json!({}));
    assert_eq!(s.doc.control_ranges(StoryRef::Body).len(), 2);
    assert!(!s.doc.has_unbalanced_controls());
}

const CLICK: &str = "Click the check box";

/// `Agree `, a ticked check box, `now`: the control starts at 6, its mark at 9, its end is at
/// 12 and the text behind it at 15.
fn agree() -> Session {
    let mut s = Session::new(doc4me_doc::Document::from_text("Agree now"));
    run(&mut s, "caret.set", json!({"pos": Pos::body(0, 6)}));
    run(&mut s, "developer.checkBox", json!({"tag": "ok", "checked": true}));
    s
}

fn select(s: &mut Session, a: usize, b: usize) {
    run(s, "select.range", json!({"anchor": Pos::body(0, a), "focus": Pos::body(0, b)}));
}

fn boxes(s: &Session) -> usize {
    s.doc.control_ranges(StoryRef::Body).len()
}

/// The command is refused, the status bar says `why`, and there is nothing new to undo.
fn refused(s: &mut Session, id: &str, v: serde_json::Value, why: &str) {
    let (before, depth) = (s.doc.clone(), s.undo_depth());
    assert!(s.run(id, &v).is_err(), "{id} is refused");
    assert!(s.status.contains(why), "{id} says: {}", s.status);
    assert_eq!(s.doc, before, "{id}");
    assert_eq!(s.undo_depth(), depth, "{id}");
}

/// Without its mark a check box is an empty control that nobody sees (#11897).
#[test]
fn delete_and_backspace_leave_a_check_box_its_mark() {
    let settings = [
        ("review.trackChanges", json!({"value": false})),
        ("review.trackChanges", json!({"value": true})),
        ("review.restrict", json!({"mode": "forms"})),
    ];
    for (setting, value) in settings {
        for checked in [false, true] {
            for (id, caret) in [("text.delete", 9), ("text.backspace", 12)] {
                let mut s = agree();
                run(&mut s, "developer.toggleCheckBox", json!({"control": "ok", "value": checked}));
                run(&mut s, setting, value.clone());
                select(&mut s, caret, caret);
                refused(&mut s, id, json!({}), CLICK);
            }
        }
    }
}

#[test]
fn a_selection_that_starts_at_a_check_box_mark_is_refused_as_for_typing() {
    for b in [12, 15, 18] {
        for (id, v) in [("text.insert", json!({"text": "x"})), ("text.delete", json!({})), ("edit.cut", json!({}))] {
            let mut s = agree();
            select(&mut s, 9, b);
            refused(&mut s, id, v, CLICK);
        }
    }
    // A guide over the mark would put an object in its place.
    let mut s = agree();
    select(&mut s, 9, 12);
    refused(&mut s, "format.phonetic", json!({"ruby": "x"}), CLICK);
    // Under Track Changes a sentence is cut in a way of its own, so that it can be moved.
    let mut s = Session::new(doc4me_doc::Document::from_text("Yes to all of this."));
    run(&mut s, "caret.set", json!({"pos": Pos::body(0, 0)}));
    run(&mut s, "developer.checkBox", json!({}));
    run(&mut s, "review.trackChanges", json!({"value": true}));
    let end = s.doc.end_of(StoryRef::Body).off;
    select(&mut s, 3, end);
    refused(&mut s, "edit.cut", json!({}), CLICK);
}

/// Up to behind the mark looks like the whole box, whose end is one more step.
#[test]
fn a_check_box_selected_from_in_front_goes_whole_in_one_undo_step() {
    for (a, left) in [(0, "now"), (6, "Agree now")] {
        for (id, v, typed) in [("text.delete", json!({}), ""), ("edit.cut", json!({}), ""), ("text.insert", json!({"text": "x"}), "x")] {
            let mut s = agree();
            select(&mut s, a, 12);
            let before = s.doc.clone();
            run(&mut s, id, v);
            assert_eq!(text(&s), left.replace("now", &format!("{typed}now")), "{id}");
            assert_eq!(boxes(&s), 0, "{id} leaves no empty control");
            run(&mut s, "edit.undo", json!({}));
            assert_eq!(s.doc, before, "{id}");
        }
    }
}

/// A protected form keeps its fields: a selection that takes the box whole, or up to behind
/// its mark, is refused there, and ticking the box still works.
#[test]
fn a_form_keeps_its_check_boxes_when_a_selection_takes_them() {
    // The text beside the box is no help to the check of the form: with the box last in its
    // line, nothing but the box itself goes.
    for (a, b) in [(6, 12), (6, 15), (9, 12)] {
        for id in ["text.delete", "edit.cut"] {
            let mut s = Session::new(doc4me_doc::Document::from_text("Agree "));
            run(&mut s, "caret.set", json!({"pos": Pos::body(0, 6)}));
            run(&mut s, "developer.checkBox", json!({"tag": "ok", "checked": true}));
            run(&mut s, "review.restrict", json!({"mode": "forms"}));
            select(&mut s, a, b);
            let (before, depth) = (s.doc.clone(), s.undo_depth());
            assert!(s.run(id, &json!({})).is_err(), "{id} {a}..{b}");
            assert_eq!(s.doc, before, "{id} {a}..{b}");
            assert_eq!(s.undo_depth(), depth, "{id} {a}..{b}");
        }
    }
    let mut s = agree();
    run(&mut s, "review.restrict", json!({"mode": "forms"}));
    run(&mut s, "developer.toggleCheckBox", json!({"control": "ok", "value": false}));
    assert_eq!(boxes(&s), 1);
}

/// A field of a form stays the field that it is: another one can't be pasted over it, also when it looks the same.
#[test]
fn a_form_refuses_another_field_in_place_of_a_check_box() {
    for other in ["a date", "another box without a name", "a choice of another group"] {
        // `Agree `, a box, `now`, the other field: only its number or its group tells the last two from the box.
        let mut s = Session::new(doc4me_doc::Document::from_text("Agree now"));
        select(&mut s, 6, 6);
        run(&mut s, "developer.checkBox", json!({}));
        run(&mut s, "caret.docEnd", json!({}));
        let command = if other == "a date" { "developer.datePicker" } else { "developer.checkBox" };
        run(&mut s, command, json!({}));
        if other == "a choice of another group" {
            let line = s.doc.para_mut(StoryRef::Body, &doc4me_doc::Path::top(0)).unwrap();
            let controls = line.objects.iter_mut().filter_map(|object| match object {
                doc4me_doc::InlineObject::ControlStart { control } => Some(control),
                _ => None,
            });
            for (control, group) in controls.zip(["yes", "no"]) {
                control.id = None;
                control.radio = Some(doc4me_doc::control::RadioState { group: group.into(), ..Default::default() });
            }
        }
        let ranges = s.doc.control_ranges(StoryRef::Body);
        assert_eq!(ranges.len(), 2, "{other}");
        select(&mut s, ranges[1].start.off, ranges[1].end.off + 3);
        run(&mut s, "edit.copy", json!({}));
        run(&mut s, "review.restrict", json!({"mode": "forms"}));
        select(&mut s, 6, 15);
        let before = s.doc.clone();
        assert!(s.run("edit.paste", &json!({})).is_err(), "{other} in place of the box");
        assert_eq!(s.doc, before, "{other}");
    }
}

/// Filling in a form changes what its fields hold and not which fields they are.
#[test]
fn a_form_takes_what_is_filled_in() {
    let mut s = agree();
    run(&mut s, "caret.docEnd", json!({}));
    run(&mut s, "developer.dropDown", json!({"tag": "size", "items": ["Small", "Large"]}));
    run(&mut s, "caret.docEnd", json!({}));
    run(&mut s, "developer.datePicker", json!({"tag": "when", "format": "yyyy-MM-dd"}));
    run(&mut s, "caret.docEnd", json!({}));
    run(&mut s, "developer.plainText", json!({"tag": "name"}));
    run(&mut s, "review.restrict", json!({"mode": "forms"}));
    run(&mut s, "developer.toggleCheckBox", json!({"control": "ok", "value": false}));
    run(&mut s, "developer.chooseItem", json!({"control": "size", "value": "Large"}));
    run(&mut s, "developer.setDate", json!({"control": "when", "date": "2026-10-12"}));
    let name = s.doc.control_ranges(StoryRef::Body).into_iter().find(|r| r.control.tag == "name").unwrap();
    s.sel = crate::Selection::caret(Pos { off: name.start.off + 3, ..name.start });
    run(&mut s, "text.insert", json!({"text": "Ada"}));
    assert_eq!(text(&s), "Agree \u{2610}nowLarge2026-10-12Ada");
    for _ in 0..3 {
        run(&mut s, "text.backspace", json!({}));
    }
    let name = s.doc.control_ranges(StoryRef::Body).into_iter().find(|r| r.control.tag == "name").unwrap();
    assert!(name.control.showing_placeholder, "the emptied field shows its placeholder again");
}

#[test]
fn a_check_box_cut_from_in_front_comes_back_as_a_check_box() {
    for (cut, back) in [("edit.cut", "edit.paste"), ("edit.spike", "edit.insertSpike")] {
        let mut s = agree();
        select(&mut s, 0, 12);
        run(&mut s, cut, json!({}));
        run(&mut s, back, json!({}));
        run(&mut s, "developer.toggleCheckBox", json!({"control": "ok"}));
        // The Spike gives back what it collected as paragraphs.
        assert_eq!(text(&s).replace('\n', ""), "Agree \u{2610}now", "{cut}");
    }
    // A box that was put in right behind the mark of another one ends together with it.
    let mut s = agree();
    select(&mut s, 12, 12);
    run(&mut s, "developer.checkBox", json!({}));
    select(&mut s, 0, 18);
    run(&mut s, "edit.cut", json!({}));
    assert_eq!((text(&s).as_str(), boxes(&s)), ("now", 0));
    run(&mut s, "edit.paste", json!({}));
    assert_eq!((text(&s).as_str(), boxes(&s)), ("Agree \u{2612}\u{2610}now", 2));
    // The rows of a block selection.
    let (mut s, marks) = two_rows();
    run(&mut s, "select.column", marks);
    run(&mut s, "edit.cut", json!({}));
    run(&mut s, "edit.paste", json!({}));
    for tag in ["first", "second"] {
        run(&mut s, "developer.toggleCheckBox", json!({"control": tag}));
    }
    assert_eq!(text(&s), "Agree \u{2612}\n\u{2612}now\nAgree now");
}

#[test]
fn a_locked_check_box_selected_from_in_front_stays() {
    for (lock, why) in [("lockEdit", "can't be edited"), ("lockDelete", "can't be deleted")] {
        let mut s = agree();
        run(&mut s, "developer.properties", json!({"control": "ok", lock: true}));
        select(&mut s, 0, 12);
        refused(&mut s, "text.delete", json!({}), why);
    }
}

#[test]
fn replace_all_leaves_check_boxes_their_marks() {
    for track_changes in [false, true] {
        let mut s = agree();
        s.doc.settings.track_changes = track_changes;
        refused(&mut s, "edit.replaceAll", json!({"text": "\u{2612}", "with": "x"}), CLICK);
    }
}

/// Two lines of `Agree `, a check box and `now`, and the params of a block selection of the
/// two marks.
fn two_rows() -> (Session, serde_json::Value) {
    let mut s = Session::new(doc4me_doc::Document::from_text("Agree now\nAgree now"));
    for (row, tag) in [(0, "first"), (1, "second")] {
        run(&mut s, "caret.set", json!({"pos": Pos::body(row, 6)}));
        run(&mut s, "developer.checkBox", json!({"tag": tag}));
    }
    (s, json!({"anchor": Pos::body(0, 9), "focus": Pos::body(1, 12)}))
}

/// A block selection is deleted row by row, the last one first, and each row asks as any
/// selection does. With the lock in the first row the other box is gone when the refusal
/// comes, and has to be back.
#[test]
fn a_block_selection_takes_check_boxes_whole_and_heeds_their_locks() {
    let (mut s, marks) = two_rows();
    for locked in ["second", "first"] {
        run(&mut s, "developer.properties", json!({"control": locked, "lockEdit": true}));
        run(&mut s, "select.column", marks.clone());
        refused(&mut s, "text.delete", json!({}), "can't be edited");
        run(&mut s, "developer.properties", json!({"control": locked, "lockEdit": false}));
    }
    run(&mut s, "select.column", marks);
    run(&mut s, "text.delete", json!({}));
    assert_eq!(text(&s), "Agree now\nAgree now");
    assert_eq!(boxes(&s), 0);
}

/// The keyboard's block selection is still on after a refusal: the arrow keys go on moving its corner.
#[test]
fn a_refused_deletion_leaves_the_column_mode_on() {
    let (mut s, _) = two_rows();
    run(&mut s, "developer.properties", json!({"control": "first", "lockDelete": true}));
    run(&mut s, "caret.set", json!({"pos": Pos::body(0, 0)}));
    run(&mut s, "select.column", json!({"on": true}));
    run(&mut s, "caret.end", json!({}));
    for (key, rows) in [("caret.down", 2), ("caret.up", 1)] {
        let block = run(&mut s, key, json!({}));
        assert_eq!((block["columnMode"].as_bool(), block["rows"].as_array().map(Vec::len)), (Some(true), Some(rows)), "{key}: {block}");
        refused(&mut s, "text.delete", json!({}), "can't be deleted");
    }
}

#[test]
fn the_keys_step_over_a_check_box_that_is_marked_as_deleted() {
    let mut s = agree();
    run(&mut s, "review.trackChanges", json!({"value": true}));
    select(&mut s, 6, 15);
    run(&mut s, "text.delete", json!({}));
    for (id, from, to) in [("text.delete", 6, 15), ("text.backspace", 15, 6)] {
        select(&mut s, from, from);
        for _ in 0..3 {
            run(&mut s, id, json!({}));
        }
        assert_eq!(s.sel, crate::Selection::caret(Pos::body(0, to)), "{id}");
    }
    // With Track Changes off they would take the mark for good.
    run(&mut s, "review.trackChanges", json!({"value": false}));
    select(&mut s, 9, 9);
    refused(&mut s, "text.delete", json!({}), CLICK);
}

/// The box's own symbol is its mark, also when it is marked as deleted and other text beside it is not.
#[test]
fn text_beside_a_check_box_mark_that_is_marked_as_deleted_can_be_deleted() {
    let mut s = agree();
    run(&mut s, "review.trackChanges", json!({"value": true}));
    select(&mut s, 6, 15);
    run(&mut s, "text.delete", json!({}));
    run(&mut s, "review.trackChanges", json!({"value": false}));
    let line = s.doc.para_mut(StoryRef::Body, &doc4me_doc::Path::top(0)).unwrap();
    line.insert_text(12, "Yes", &doc4me_doc::CharProps::default()).unwrap();
    select(&mut s, 9, 12);
    refused(&mut s, "text.delete", json!({}), CLICK);
    select(&mut s, 12, 15);
    run(&mut s, "text.delete", json!({}));
    assert_eq!(text(&s), "Agree \u{2612}now");
}

/// Text can stand in the control in front of the mark: a link that is put in right after
/// Developer › Check Box, what a control left there when it was removed, or, from another
/// program, the old mark, marked as deleted. None of it is the mark.
#[test]
fn the_text_in_front_of_a_check_box_mark_can_be_deleted_and_the_mark_stays() {
    fn link(s: &mut Session) {
        run(s, "insert.link", json!({"url": "https://example.com", "text": "terms"}));
    }
    let in_front: [fn(&mut Session); 4] = [
        link,
        |s| {
            run(s, "developer.plainText", json!({"tag": "name"}));
            run(s, "text.insert", json!({"text": "Ada"}));
            run(s, "developer.removeControl", json!({"control": "name"}));
        },
        |s| {
            s.doc.revisions.push(doc4me_doc::Revision {
                kind: doc4me_doc::RevisionKind::Delete,
                author: "Ada".into(),
                date: String::new(),
                date_utc: String::new(),
                move_name: None,
            });
            let deleted = doc4me_doc::props::CharProps { del: Some(0), ..Default::default() };
            s.doc.insert_text(&Pos::body(0, 9), "\u{2612}", &deleted).unwrap();
        },
        // The mark in a symbol font, which the control names by the font's code (00FE) and the
        // text holds as F0FE, as `w:sym` writes it.
        |s| {
            run(s, "developer.properties", json!({"control": "ok", "checkedSymbol": "\u{FE}"}));
            s.doc.delete_range(&Pos::body(0, 9), &Pos::body(0, 11)).unwrap();
            s.doc.insert_text(&Pos::body(0, 9), "\u{F0FE}", &Default::default()).unwrap();
            select(s, 9, 9);
            link(s);
        },
    ];
    for track_changes in [false, true] {
        for put_in in in_front {
            let mut s = agree();
            put_in(&mut s);
            s.doc.settings.track_changes = track_changes;
            let content = |s: &Session| {
                let r = &s.doc.control_ranges(StoryRef::Body)[0];
                (r.content_start().off, r.end.off)
            };
            let (start, end) = content(&s);
            for (id, caret) in [("text.delete", end - 3), ("text.backspace", end)] {
                select(&mut s, caret, caret);
                refused(&mut s, id, json!({}), CLICK);
            }
            select(&mut s, start, end - 3);
            run(&mut s, "text.delete", json!({}));
            run(&mut s, "review.acceptAll", json!({}));
            assert_eq!(content(&s), (start, start + 3), "only the mark is left");
        }
    }
    // A file can show a symbol that its control doesn't name.
    let mut s = agree();
    s.doc.delete_range(&Pos::body(0, 9), &Pos::body(0, 12)).unwrap();
    s.doc.insert_text(&Pos::body(0, 9), "\u{2713}", &Default::default()).unwrap();
    select(&mut s, 9, 9);
    refused(&mut s, "text.delete", json!({}), CLICK);
}

/// After Developer › Check Box the caret is still in the control, so what is put in next
/// stands beside the mark.
#[test]
fn what_stands_beside_a_check_box_mark_can_be_deleted_and_the_mark_stays() {
    let picture = json!({"data": crate::cmd::insert::base64_encode(&crate::tests::tiny_png()), "width": 20});
    for (id, v) in [("insert.picture", picture.clone()), ("developer.plainText", json!({})), ("insert.table", json!({"rows": 1, "cols": 1}))] {
        let mut s = agree();
        select(&mut s, 9, 9);
        run(&mut s, id, v);
        let find = |s: &Session| {
            let mut paths = s.doc.para_paths(StoryRef::Body).into_iter();
            paths.find_map(|path| {
                let off = s.doc.para(StoryRef::Body, &path)?.text.find('\u{2612}')?;
                Some(Pos { story: StoryRef::Body, path, off })
            })
        };
        s.sel = crate::Selection::caret(find(&s).unwrap());
        refused(&mut s, "text.delete", json!({}), CLICK);
    }
    // The picture goes again.
    let mut s = agree();
    select(&mut s, 9, 9);
    run(&mut s, "insert.picture", picture);
    select(&mut s, 9, 12);
    run(&mut s, "text.delete", json!({}));
    let line = |s: &Session| s.doc.para(StoryRef::Body, &doc4me_doc::Path::top(0)).map(|p| p.text.clone());
    assert_eq!(line(&s), line(&agree()));
    // The text in the other control can be typed and corrected.
    select(&mut s, 9, 9);
    run(&mut s, "developer.plainText", json!({}));
    run(&mut s, "text.insert", json!({"text": "Ada"}));
    run(&mut s, "text.backspace", json!({}));
    assert_eq!(text(&s), "Agree Ad\u{2612}now");
}

#[test]
fn what_does_not_take_a_check_box_mark_is_deleted_as_before() {
    // The text in front, up to the mark: the box stays.
    let mut s = agree();
    select(&mut s, 0, 9);
    run(&mut s, "text.delete", json!({}));
    assert_eq!((text(&s).as_str(), boxes(&s)), ("\u{2612}now", 1));
    // The text of another control, from in front of it: that control stays.
    let mut s = replacement_control();
    select(&mut s, 0, 6);
    run(&mut s, "text.delete", json!({}));
    assert_eq!((text(&s).as_str(), boxes(&s)), (" cat", 1));
    // A box that an earlier version left empty: Delete in front of it doesn't take it away.
    let mut s = agree();
    s.doc.delete_range(&Pos::body(0, 9), &Pos::body(0, 12)).unwrap();
    select(&mut s, 6, 6);
    run(&mut s, "text.delete", json!({}));
    assert_eq!((text(&s).as_str(), boxes(&s)), ("Agree now", 1));
    // Only a caret behind the mark: what is put in there marks nothing of the box as deleted.
    let mut s = agree();
    run(&mut s, "review.trackChanges", json!({"value": true}));
    select(&mut s, 12, 12);
    run(&mut s, "insert.table", json!({"rows": 1, "cols": 1}));
    run(&mut s, "review.acceptAll", json!({}));
    assert_eq!(boxes(&s), 1);
}

fn replacement_control() -> Session {
    let mut s = Session::new(doc4me_doc::Document::from_text("cat cat"));
    run(&mut s, "edit.find", json!({"text": "cat"}));
    run(&mut s, "developer.richText", json!({"tag": "protected"}));
    assert_eq!(text(&s), "cat cat");
    s
}
