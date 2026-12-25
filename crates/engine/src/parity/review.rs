use doc4me_doc::Document;
use serde_json::json;

use crate::Session;

fn assert_revision_arrow_stops(s: &mut Session, story: doc4me_doc::StoryRef, from: [usize; 2], to: [usize; 2]) {
    use doc4me_doc::{Path, Pos};

    let pos = |off| Pos::new(story, Path::top(0), off);
    for (key, start, end) in [("Right", from[0], to[0]), ("Left", from[1], to[1])] {
        let cmd = s.registry.by_shortcut(key).unwrap().id;
        for extend in [false, true] {
            s.run("caret.set", &json!({"pos": pos(start)})).unwrap();
            s.run(cmd, &json!({"extend": extend})).unwrap();
            assert_eq!(s.sel.focus, pos(end), "{key}, Shift {extend}, from {start}");
            assert_eq!(s.sel.anchor, pos(if extend { start } else { end }));
        }
    }
}

#[test]
fn horizontal_arrows_follow_revision_balloon_visibility_by_story() {
    use doc4me_doc::{Path, Pos, StoryRef};

    let mut s = Session::new(Document::from_text("AQRSZ"));
    let id = s.run("insert.header", &json!({"text": "ABCDZ"})).unwrap()["story"].as_u64().unwrap() as u32;
    let header = StoryRef::Part(id);
    s.run("insert.closeHeader", &json!({})).unwrap();
    s.run("review.trackChanges", &json!({"value": true})).unwrap();
    for story in [StoryRef::Body, header] {
        let at = |off| Pos::new(story, Path::top(0), off);
        s.run("select.range", &json!({"anchor": at(1), "focus": at(4)})).unwrap();
        s.run("text.delete", &json!({})).unwrap();
        assert!(s.doc.para_at(&at(1)).unwrap().props_of_char(1).del.is_some());
    }

    s.run("review.trackingOptions", &json!({"balloons": "revisions"})).unwrap();
    assert!(s.revisions_in_balloons());
    assert_revision_arrow_stops(&mut s, StoryRef::Body, [1, 4], [5, 0]);
    assert_revision_arrow_stops(&mut s, header, [1, 4], [2, 3]);

    s.run("view.commentsPane", &json!({"value": true})).unwrap();
    assert!(!s.revisions_in_balloons());
    assert_revision_arrow_stops(&mut s, StoryRef::Body, [1, 4], [2, 3]);

    s.run("review.trackingOptions", &json!({"balloons": "inline"})).unwrap();
    s.run("view.commentsPane", &json!({"value": false})).unwrap();
    assert_revision_arrow_stops(&mut s, StoryRef::Body, [1, 4], [2, 3]);

    s.run("review.markup", &json!({"value": "noMarkup"})).unwrap();
    for story in [StoryRef::Body, header] {
        assert_revision_arrow_stops(&mut s, story, [1, 4], [5, 0]);
    }
}

#[test]
fn horizontal_arrows_distinguish_hidden_deletions_from_hidden_move_sources() {
    use doc4me_doc::{Pos, Revision, RevisionKind, StoryRef};

    let mut doc = Document::from_text("AxyuvZuv");
    let deletion = Revision::new(RevisionKind::Delete, "Author", "");
    let source = Revision { move_name: Some("Move1".into()), ..deletion.clone() };
    let destination = Revision { kind: RevisionKind::Insert, ..source.clone() };
    doc.revisions.extend([deletion, source, destination]);
    doc.format_range(&Pos::body(0, 1), &Pos::body(0, 3), &|c| c.del = Some(0)).unwrap();
    doc.format_range(&Pos::body(0, 3), &Pos::body(0, 5), &|c| c.del = Some(1)).unwrap();
    doc.format_range(&Pos::body(0, 6), &Pos::body(0, 8), &|c| c.ins = Some(2)).unwrap();
    let mut s = Session::new(doc);

    for (delete_mark, move_from_mark, expected) in [
        ("strikethrough", "strikethrough", [2, 4]),
        ("hidden", "strikethrough", [4, 4]),
        ("strikethrough", "hidden", [2, 2]),
        ("hidden", "hidden", [6, 0]),
    ] {
        s.run("review.trackingOptions", &json!({"balloons": "inline", "deleteMark": delete_mark, "moveFromMark": move_from_mark})).unwrap();
        assert_revision_arrow_stops(&mut s, StoryRef::Body, [1, 5], expected);
    }
}

#[test]
fn word_moves_follow_layout_visibility_for_balloons_and_hidden_marks() {
    use doc4me_doc::{Path, Pos, Revision, RevisionKind, StoryRef};

    let mut s = Session::new(Document::from_text("one del two"));
    let id = s.run("insert.header", &json!({"text": "one del two"})).unwrap()["story"].as_u64().unwrap() as u32;
    let header = StoryRef::Part(id);
    s.run("insert.closeHeader", &json!({})).unwrap();
    s.run("review.trackChanges", &json!({"value": true})).unwrap();
    let del_start = "one ".len();
    let two_start = "one del ".len();
    for story in [StoryRef::Body, header] {
        s.run("select.range", &json!({"anchor": Pos::new(story, Path::top(0), del_start), "focus": Pos::new(story, Path::top(0), two_start)}))
            .unwrap();
        s.run("text.delete", &json!({})).unwrap();
    }

    s.run("review.trackingOptions", &json!({"balloons": "revisions"})).unwrap();
    assert!(s.revisions_in_balloons());
    s.run("caret.set", &json!({"pos": Pos::body(0, 0)})).unwrap();
    s.run("caret.wordRight", &json!({})).unwrap();
    assert_eq!(s.sel.focus, Pos::body(0, two_start), "Body in balloons skips deleted word on Ctrl+Right");
    s.run("caret.wordLeft", &json!({})).unwrap();
    assert_eq!(s.sel.focus, Pos::body(0, 0), "Body in balloons skips deleted word on Ctrl+Left");

    s.run("caret.set", &json!({"pos": Pos::new(header, Path::top(0), 0)})).unwrap();
    s.run("caret.wordRight", &json!({})).unwrap();
    assert_eq!(s.sel.focus, Pos::new(header, Path::top(0), del_start), "Header inline keeps deleted word stop on Ctrl+Right");

    s.run("view.commentsPane", &json!({"value": true})).unwrap();
    assert!(!s.revisions_in_balloons());
    s.run("caret.set", &json!({"pos": Pos::body(0, 0)})).unwrap();
    s.run("caret.wordRight", &json!({})).unwrap();
    assert_eq!(s.sel.focus, Pos::body(0, del_start), "Body stops at deleted word once revisions move inline");

    let mut doc = Document::from_text("one del mov two");
    let deletion = Revision::new(RevisionKind::Delete, "Author", "");
    let source = Revision { move_name: Some("Move1".into()), ..deletion.clone() };
    let destination = Revision { kind: RevisionKind::Insert, ..source.clone() };
    doc.revisions.extend([deletion, source, destination]);
    let mov_start = "one del ".len();
    let end_two_start = "one del mov ".len();
    doc.format_range(&Pos::body(0, del_start), &Pos::body(0, mov_start), &|c| c.del = Some(0)).unwrap();
    doc.format_range(&Pos::body(0, mov_start), &Pos::body(0, end_two_start), &|c| c.del = Some(1)).unwrap();
    doc.format_range(&Pos::body(0, end_two_start), &Pos::body(0, "one del mov two".len()), &|c| c.ins = Some(2)).unwrap();
    let mut s = Session::new(doc);

    for (delete_mark, move_from_mark, right_from, right_to, left_to) in [
        ("strikethrough", "strikethrough", del_start, mov_start, mov_start),
        ("hidden", "strikethrough", 0, mov_start, mov_start),
        ("strikethrough", "hidden", del_start, end_two_start, del_start),
        ("hidden", "hidden", 0, end_two_start, 0),
    ] {
        s.run("review.trackingOptions", &json!({"balloons": "inline", "deleteMark": delete_mark, "moveFromMark": move_from_mark})).unwrap();
        s.run("caret.set", &json!({"pos": Pos::body(0, right_from)})).unwrap();
        s.run("caret.wordRight", &json!({})).unwrap();
        assert_eq!(s.sel.focus, Pos::body(0, right_to), "Ctrl+Right ({delete_mark}, {move_from_mark})");
        s.run("caret.set", &json!({"pos": Pos::body(0, end_two_start)})).unwrap();
        s.run("caret.wordLeft", &json!({})).unwrap();
        assert_eq!(s.sel.focus, Pos::body(0, left_to), "Ctrl+Left ({delete_mark}, {move_from_mark})");
    }
    s.run("review.trackingOptions", &json!({"balloons": "inline", "deleteMark": "hidden", "moveFromMark": "strikethrough"})).unwrap();
    s.run("caret.set", &json!({"pos": Pos::body(0, mov_start)})).unwrap();
    s.run("caret.wordLeft", &json!({})).unwrap();
    assert_eq!(s.sel.focus, Pos::body(0, 0), "Ctrl+Left from mov skips hidden del");
}

/// Resolving from the root, the caret or a nested reply changes the whole discussion in one
/// undo step. Reopening is also thread-wide, and unrelated discussions stay untouched.
#[test]
fn resolving_a_comment_changes_its_whole_thread() {
    let mut s = Session::new(Document::from_text("first second"));
    s.run("select.text", &json!({"text": "first"})).unwrap();
    let root = s.run("review.newComment", &json!({"text": "root"})).unwrap()["id"].as_u64().unwrap();
    let reply = s.run("review.reply", &json!({"id": root, "text": "reply"})).unwrap()["id"].as_u64().unwrap();
    let nested = s.run("review.reply", &json!({"id": reply, "text": "nested"})).unwrap()["id"].as_u64().unwrap();
    s.run("review.reply", &json!({"id": root, "text": "sibling"})).unwrap();
    s.run("select.text", &json!({"text": "second"})).unwrap();
    let other = s.run("review.newComment", &json!({"text": "other"})).unwrap()["id"].as_u64().unwrap() as u32;
    s.run("select.text", &json!({"text": "first"})).unwrap();
    let before = s.doc.comments.clone();
    let body = s.doc.body.clone();
    let parts = s.doc.parts.clone();
    let depth = s.undo_depth();
    let mut resolved = before.clone();
    for (id, c) in &mut resolved {
        c.resolved = *id != other;
    }

    for params in [json!({"id": root, "value": true}), json!({}), json!({"id": nested})] {
        s.run("review.resolveComment", &params).unwrap();
        assert_eq!(s.doc.comments, resolved, "{params}: all replies resolve, not the other discussion");
        assert_eq!(s.undo_depth(), depth + 1, "one undo step for the whole thread");
        s.run("review.resolveComment", &json!({"id": reply, "value": true})).unwrap();
        assert_eq!(s.undo_depth(), depth + 1, "resolving an already resolved thread adds no step");
        s.run("edit.undo", &json!({})).unwrap();
        assert_eq!(s.doc.comments, before, "one undo restores every comment");
        s.run("edit.redo", &json!({})).unwrap();
        assert_eq!(s.doc.comments, resolved);
        s.run("review.resolveComment", &json!({"id": nested})).unwrap();
        assert_eq!(s.doc.comments, before, "toggling a reply reopens the whole thread");
        s.run("edit.undo", &json!({})).unwrap();
        assert_eq!(s.doc.comments, resolved);
        s.run("edit.undo", &json!({})).unwrap();
        assert_eq!(s.doc.comments, before);
    }
    assert_eq!(s.doc.body, body, "resolution leaves the body and anchors alone");
    assert_eq!(s.doc.parts, parts, "resolution leaves the comments' text alone");
}

#[cfg(test)]
mod spelling_navigation_tests {}
