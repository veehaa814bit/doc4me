use doc4me_doc::Document;
use doc4me_layout::display::{DisplayOptions, Draw, page_display};
use serde_json::json;

use crate::Session;

/// What the first page draws with the session's Track Changes Options.
fn draws(s: &mut Session) -> (Vec<Draw>, f32) {
    let l = s.layout();
    let page = &l.pages[0];
    let opts = DisplayOptions { revisions: s.prefs.markup.clone(), ..Default::default() };
    (page_display(&s.doc, page, &opts), page.body.x)
}

/// Three paragraphs; with Track Changes on, the second cut and pasted before the first, then
/// the Track Changes Options `opts` applied.
fn moved_with(opts: serde_json::Value) -> Session {
    let mut s = Session::new(Document::new());
    s.view.proofing = false;
    s.run("document.setText", &json!({"text": "First one.\nSecond one.\nThird one."})).unwrap();
    s.run("review.trackChanges", &json!({"value": true})).unwrap();
    s.run("select.range", &json!({"anchor": {"block": 1, "off": 0}, "focus": {"block": 2, "off": 0}})).unwrap();
    s.run("edit.cut", &json!({})).unwrap();
    s.run("caret.set", &json!({"pos": {"block": 0, "off": 0}})).unwrap();
    s.run("edit.paste", &json!({})).unwrap();
    s.run("review.trackingOptions", &opts).unwrap();
    s
}

/// The caret at body paragraph `block`, offset `off`: (x, top).
fn caret_at(s: &mut Session, block: usize, off: usize) -> (f32, f32) {
    let c = s.layout().caret(&doc4me_doc::Pos::body(block, off)).unwrap();
    (c.x, c.top)
}

/// Review of gap #5: Moved from = Hidden takes the moved-away paragraph out of the layout,
/// as Hidden does for deletions: the text below closes up as if the move were accepted, the
/// caret can't land inside it, and nothing of it is drawn, not even its ¶.
#[test]
fn hidden_moved_from_text_takes_no_room() {
    let mut accepted = moved_with(json!({}));
    accepted.run("review.acceptAll", &json!({})).unwrap();
    let third_accepted = caret_at(&mut accepted, 2, 0).1;

    let mut s = moved_with(json!({"moveFromMark": "hidden"}));
    assert_eq!(s.doc.body.len(), 4, "the moved-away paragraph is still in the document");
    assert!((caret_at(&mut s, 3, 0).1 - third_accepted).abs() < 0.01, "no blank line where it was");
    // Inside it is the same place as its start and as the paragraph after it.
    assert_eq!(caret_at(&mut s, 2, 5), caret_at(&mut s, 2, 0));
    assert_eq!(caret_at(&mut s, 2, 0), caret_at(&mut s, 3, 0));
    let (d, _) = draws(&mut s);
    assert_eq!(glyph_text(&d).matches("Second").count(), 1, "{:?}", glyph_text(&d));
    // Formatting marks shown: one ¶ per visible paragraph.
    let l = s.layout();
    let opts = DisplayOptions { marks: true, revisions: s.prefs.markup.clone(), ..Default::default() };
    let d = page_display(&s.doc, &l.pages[0], &opts);
    assert_eq!(d.iter().filter(|x| matches!(x, Draw::Mark { ch: '¶', .. })).count(), 3);
}

fn glyph_text(d: &[Draw]) -> String {
    d.iter().filter_map(|x| if let Draw::Glyphs { text, .. } = x { Some(text.as_str()) } else { None }).collect()
}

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

fn body_para(s: &Session) -> &doc4me_doc::Paragraph {
    s.doc.para(doc4me_doc::StoryRef::Body, &doc4me_doc::Path::top(0)).unwrap()
}

/// "one two three" with "new " typed at the start, "two " deleted and " end" typed at the end,
/// under Track Changes: three changes.
fn three_changes() -> Session {
    let mut s = Session::new(Document::new());
    s.view.proofing = false;
    s.author = "Ana".into();
    s.run("document.setText", &json!({"text": "one two three"})).unwrap();
    s.run("review.trackChanges", &json!({"value": true})).unwrap();
    s.run("caret.docStart", &json!({})).unwrap();
    s.run("text.insert", &json!({"text": "new "})).unwrap();
    s.run("select.range", &json!({"anchor": {"block": 0, "off": 8}, "focus": {"block": 0, "off": 12}})).unwrap();
    s.run("text.delete", &json!({})).unwrap();
    s.run("caret.docEnd", &json!({})).unwrap();
    s.run("text.insert", &json!({"text": " end"})).unwrap();
    s
}

fn change_spans(s: &mut Session) -> Vec<(String, u64, u64)> {
    let list = s.run("review.changes", &json!({})).unwrap();
    list.as_array()
        .unwrap()
        .iter()
        .map(|c| (c["kind"].as_str().unwrap().to_string(), c["start"]["off"].as_u64().unwrap(), c["end"]["off"].as_u64().unwrap()))
        .collect()
}

fn selected(s: &Session) -> (usize, usize) {
    let (a, b) = s.sel.ordered();
    (a.off, b.off)
}

/// #10076: the Reviewing Pane calls text and paragraph marks carrying both indices insertions.
#[test]
fn accepting_a_listed_insertion_keeps_doubly_marked_text_and_mark() {
    use doc4me_doc::{Path, Revision, RevisionKind, StoryRef};

    let mut doc = Document::from_text("North\nInserted then deleted\nSouth");
    doc.revisions = vec![Revision::new(RevisionKind::Insert, "Ada", ""), Revision::new(RevisionKind::Delete, "Bea", "")];
    let para = doc.para_mut(StoryRef::Body, &Path::top(1)).unwrap();
    let len = para.len();
    let mark_both = |props: &mut doc4me_doc::CharProps| {
        props.ins = Some(0);
        props.del = Some(1);
    };
    para.format(0, len, &mark_both).unwrap();
    mark_both(&mut para.mark);

    let mut s = Session::new(doc.clone());
    for remaining in [1, 0] {
        let changes = s.run("review.changes", &json!({})).unwrap();
        assert_eq!(changes[0]["kind"], "insert");
        s.run("review.nextChange", &json!({})).unwrap();
        s.run("review.accept", &json!({})).unwrap();
        assert_eq!(s.doc.plain_text(StoryRef::Body), "North\nInserted then deleted\nSouth");
        assert_eq!(s.run("review.changes", &json!({})).unwrap().as_array().unwrap().len(), remaining);
    }

    for command in ["review.acceptAll", "review.rejectAll"] {
        let mut s = Session::new(doc.clone());
        s.run(command, &json!({})).unwrap();
        assert_eq!(s.doc.plain_text(StoryRef::Body), "North\nSouth", "{command}");
    }
}

/// With the caret on no change, Accept and Move to Next selects the next change without
/// resolving it, as Accept and Next Change do.
#[test]
fn accept_and_move_to_next_off_a_change_selects_it_unresolved() {
    let mut s = three_changes();
    s.run("select.range", &json!({"anchor": {"block": 0, "off": 5}, "focus": {"block": 0, "off": 5}})).unwrap();
    s.run("review.accept", &json!({"next": true})).unwrap();
    let after = change_spans(&mut s);
    assert_eq!(after.len(), 3, "nothing is resolved");
    assert_eq!(selected(&s), (after[1].1 as usize, after[1].2 as usize), "the deletion after the caret is selected");
}

/// Reject and Move to Next on the only text of a centered paragraph: the paragraph's formatting
/// change, now empty at the caret, is selected next, not the insertion after it.
#[test]
fn move_to_next_selects_a_change_left_at_the_caret() {
    let mut s = Session::new(Document::new());
    s.view.proofing = false;
    s.author = "Ana".into();
    s.run("document.setText", &json!({"text": "one\n\nthree"})).unwrap();
    s.run("review.trackChanges", &json!({"value": true})).unwrap();
    s.run("select.range", &json!({"anchor": {"block": 1, "off": 0}, "focus": {"block": 1, "off": 0}})).unwrap();
    s.run("para.align", &json!({"value": "center"})).unwrap();
    s.run("text.insert", &json!({"text": "x"})).unwrap();
    s.run("caret.docEnd", &json!({})).unwrap();
    s.run("text.insert", &json!({"text": "!"})).unwrap();
    let before = change_spans(&mut s);
    assert_eq!(before.iter().map(|c| c.0.as_str()).collect::<Vec<_>>(), ["format", "insert", "insert"], "{before:?}");
    s.run("select.range", &json!({"anchor": {"block": 1, "off": 1}, "focus": {"block": 1, "off": 1}})).unwrap();
    s.run("review.reject", &json!({"next": true})).unwrap();
    let after = change_spans(&mut s);
    assert_eq!(after.iter().map(|c| c.0.as_str()).collect::<Vec<_>>(), ["format", "insert"], "{after:?}");
    let (a, b) = s.sel.ordered();
    let at = (doc4me_doc::Path::top(1), 0);
    assert_eq!(((a.path.clone(), a.off), (b.path.clone(), b.off)), (at.clone(), at), "the centering is selected");
}

/// "plain words here" with "words" made bold, then 14 pt, and the paragraph centred, under
/// Track Changes by Ana.
fn formatted_while_tracking() -> Session {
    let mut s = Session::new(Document::new());
    s.view.proofing = false;
    s.author = "Ana".into();
    s.run("document.setText", &json!({"text": "plain words here"})).unwrap();
    // Untracked formatting is no revision.
    s.run("select.range", &json!({"anchor": {"block": 0, "off": 12}, "focus": {"block": 0, "off": 16}})).unwrap();
    s.run("format.italic", &json!({})).unwrap();
    assert!(body_para(&s).runs.iter().all(|r| r.props.fmt_change.is_none()));
    s.run("review.trackChanges", &json!({"value": true})).unwrap();
    s.run("select.range", &json!({"anchor": {"block": 0, "off": 6}, "focus": {"block": 0, "off": 11}})).unwrap();
    s.run("format.bold", &json!({})).unwrap();
    s.run("format.size", &json!({"size": 14})).unwrap();
    s.run("para.alignCenter", &json!({})).unwrap();
    s
}

/// Clearing formatting in the Style Inspector keeps pending formatting revisions.
#[test]
fn inspector_clear_keeps_formatting_changes() {
    let mut s = formatted_while_tracking();
    s.run("review.trackChanges", &json!({"value": false})).unwrap();
    s.run("styles.inspectorClear", &json!({"level": "paragraphFormatting"})).unwrap();
    assert!(body_para(&s).props.fmt_change.is_some(), "paragraph formatting change survives");

    let mut s = formatted_while_tracking();
    s.run("review.trackChanges", &json!({"value": false})).unwrap();
    s.run("select.range", &json!({"anchor": {"block": 0, "off": 6}, "focus": {"block": 0, "off": 11}})).unwrap();
    s.run("styles.inspectorClear", &json!({"level": "characterFormatting"})).unwrap();
    assert!(body_para(&s).props_of_char(6).fmt_change.is_some(), "character formatting change survives");
}

/// Comment anchors left in any story (the body, headers, footers, notes and text boxes), with
/// the story each sits in.
fn anchors(s: &Session) -> Vec<(doc4me_doc::StoryRef, u32)> {
    use doc4me_doc::StoryRef;
    use doc4me_doc::para::InlineObject;
    let stories = std::iter::once(StoryRef::Body).chain(s.doc.parts.keys().map(|k| StoryRef::Part(*k)));
    let mut ids = Vec::new();
    for story in stories {
        for path in s.doc.para_paths(story) {
            let p = s.doc.para(story, &path).unwrap();
            for o in p.object_offsets() {
                if let Some(InlineObject::CommentStart { id } | InlineObject::CommentEnd { id }) = p.object_at(o) {
                    ids.push((story, *id));
                }
            }
        }
    }
    ids
}

#[test]
fn overlong_comment_edits_preserve_the_original() {
    let mut s = Session::new(Document::from_text("Review"));
    let id = s.run("review.newComment", &json!({"text": "Original"})).unwrap()["id"].as_u64().unwrap() as u32;
    let story = doc4me_doc::StoryRef::Part(s.doc.comments[&id].part);
    let too_long = "line\n".repeat(10_000);
    assert!(matches!(s.run("review.editComment", &json!({"id": id, "text": too_long})), Err(crate::CmdError::Params(_))));
    assert_eq!(s.doc.plain_text(story), "Original");
    s.run("review.editComment", &json!({"id": id, "text": "First\r\nSecond"})).unwrap();
    assert_eq!(s.doc.plain_text(story), "First\nSecond");
}

/// #1345: deleting a comment anchored in a header removes its anchors there, not just in the
/// body; Undo brings the comment and its anchors back.
#[test]
fn deleting_a_header_comment_removes_its_anchors() {
    let mut s = Session::new(Document::new());
    s.view.proofing = false;
    s.run("document.setText", &json!({"text": "Body text"})).unwrap();
    let hdr = s.run("insert.header", &json!({"text": "Header text"})).unwrap()["story"].as_u64().unwrap() as u32;
    s.run("select.all", &json!({})).unwrap();
    let id = s.run("review.newComment", &json!({"text": "in the header"})).unwrap()["id"].as_u64().unwrap() as u32;
    let in_header = vec![(doc4me_doc::StoryRef::Part(hdr), id); 2];
    assert_eq!(anchors(&s), in_header, "both anchors sit in the header");
    s.run("review.deleteComment", &json!({"id": id})).unwrap();
    assert!(anchors(&s).is_empty(), "no anchor points at the deleted comment");
    assert!(s.doc.comments.is_empty());
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(anchors(&s), in_header);
    assert!(s.doc.comments.contains_key(&id));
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

/// Imported comments can have mixed resolved flags, missing parents or a parent cycle. A
/// thread operation reconciles the connected comments without following a missing parent.
#[test]
fn resolving_a_comment_handles_mixed_state_and_broken_parent_links() {
    use doc4me_doc::Comment;
    for parent in [None, Some(99), Some(2)] {
        let mut doc = Document::new();
        doc.comments.insert(0, Comment { resolved: true, parent, ..Default::default() });
        doc.comments.insert(1, Comment { parent: Some(0), ..Default::default() });
        doc.comments.insert(2, Comment { parent: Some(1), ..Default::default() });
        doc.comments.insert(3, Comment { parent: Some(99), ..Default::default() });
        let mut s = Session::new(doc);
        s.run("review.resolveComment", &json!({"id": 2})).unwrap();
        assert!(
            s.doc.comments.iter().all(|(id, c)| c.resolved == (*id != 3)),
            "a reply's Resolve action must not reopen its resolved parent: {parent:?}"
        );
        s.run("review.resolveComment", &json!({"id": 1, "value": false})).unwrap();
        assert!(s.doc.comments.values().all(|c| !c.resolved), "{parent:?}");
    }
}

/// A comment on the whole of the story the caret is in; its id and that story.
fn comment_here(s: &mut Session, text: &str) -> (u64, doc4me_doc::StoryRef) {
    let story = s.sel.focus.story;
    s.run("select.all", &json!({})).unwrap();
    (s.run("review.newComment", &json!({"text": text})).unwrap()["id"].as_u64().unwrap(), story)
}

/// Comments in a header, a footer, a text box and a footnote, made in that order, then one
/// on a word of the body. Returns each comment's id and story in reading order, which isn't
/// the order they were made: the body, the text box and footnote it shows, then the header
/// and the footer.
fn comments_in_every_story(s: &mut Session) -> Vec<(u64, doc4me_doc::StoryRef)> {
    s.view.proofing = false;
    s.run("document.setText", &json!({"text": "Body text with a comment on it."})).unwrap();
    s.run("insert.header", &json!({"text": "header"})).unwrap();
    let header = comment_here(s, "header");
    s.run("insert.closeHeader", &json!({})).unwrap();
    s.run("insert.footer", &json!({"text": "footer"})).unwrap();
    let footer = comment_here(s, "footer");
    s.run("insert.closeHeader", &json!({})).unwrap();
    s.run("caret.docEnd", &json!({})).unwrap();
    s.run("insert.textBox", &json!({"text": "boxed"})).unwrap();
    let text_box = comment_here(s, "text box");
    s.run("insert.closeHeader", &json!({})).unwrap();
    s.run("caret.docEnd", &json!({})).unwrap();
    s.run("references.footnote", &json!({"text": "noted"})).unwrap();
    let note = comment_here(s, "footnote");
    s.run("insert.closeHeader", &json!({})).unwrap();
    s.run("select.text", &json!({"text": "comment"})).unwrap();
    let body = (s.run("review.newComment", &json!({"text": "body"})).unwrap()["id"].as_u64().unwrap(), doc4me_doc::StoryRef::Body);
    s.run("caret.docStart", &json!({})).unwrap();
    vec![body, text_box, note, header, footer]
}

/// `review.comments` as (id, the anchor's story).
fn listed(s: &mut Session) -> Vec<(u64, Option<doc4me_doc::StoryRef>)> {
    let list = s.run("review.comments", &json!({})).unwrap();
    list.as_array().unwrap().iter().map(|c| (c["id"].as_u64().unwrap(), serde_json::from_value(c["anchor"]["story"].clone()).ok())).collect()
}

/// The stories Next Comment visits, `n` presses from the caret.
fn next_stories(s: &mut Session, n: usize) -> Vec<doc4me_doc::StoryRef> {
    (0..n)
        .map(|_| {
            s.run("review.nextComment", &json!({})).unwrap();
            s.sel.focus.story
        })
        .collect()
}

/// #2289: comments in headers, footers, text boxes and footnotes are listed with their
/// anchors, in reading order rather than the order their stories were made.
#[test]
fn comments_outside_the_body_are_listed_with_their_anchors() {
    let mut s = Session::new(Document::new());
    let want: Vec<_> = comments_in_every_story(&mut s).into_iter().map(|(id, st)| (id, Some(st))).collect();
    assert_eq!(listed(&mut s), want);
}

/// #2289: Next and Previous Comment go through every story's comments in reading order and
/// wrap around.
#[test]
fn next_and_previous_comment_reach_comments_outside_the_body() {
    let mut s = Session::new(Document::new());
    let want: Vec<_> = comments_in_every_story(&mut s).into_iter().map(|(_, st)| st).collect();
    let mut wrapped = want.clone();
    wrapped.push(want[0]);
    assert_eq!(next_stories(&mut s, want.len() + 1), wrapped, "Next visits each comment, then wraps to the first");
    let back: Vec<_> = (0..want.len())
        .map(|_| {
            s.run("review.previousComment", &json!({})).unwrap();
            s.sel.focus.story
        })
        .collect();
    let mut rev = want.clone();
    rev.reverse();
    assert_eq!(back, rev, "Previous from the first comment wraps to the last");
}

/// #2289: a header comes before the footer whichever was made first.
#[test]
fn next_comment_reaches_the_header_before_the_footer() {
    let mut s = Session::new(Document::new());
    s.view.proofing = false;
    s.run("document.setText", &json!({"text": "Body"})).unwrap();
    s.run("insert.footer", &json!({"text": "footer"})).unwrap();
    let footer = comment_here(&mut s, "footer").1;
    s.run("insert.closeHeader", &json!({})).unwrap();
    s.run("insert.header", &json!({"text": "header"})).unwrap();
    let header = comment_here(&mut s, "header").1;
    s.run("insert.closeHeader", &json!({})).unwrap();
    assert_eq!(next_stories(&mut s, 2), vec![header, footer]);
}

/// A body comment, then, with `option` on, a comment in the header of page `page`; `option`
/// is turned off again. Returns the header comment's id and story.
fn comment_in_header_version(s: &mut Session, option: &str, page: usize) -> (u64, doc4me_doc::StoryRef) {
    s.view.proofing = false;
    s.run("document.setText", &json!({"text": "Body text with a comment on it."})).unwrap();
    s.run("select.text", &json!({"text": "comment"})).unwrap();
    s.run("review.newComment", &json!({"text": "body"})).unwrap();
    s.run("caret.docEnd", &json!({})).unwrap();
    s.run("insert.pageBreak", &json!({})).unwrap();
    s.run(option, &json!({"value": true})).unwrap();
    s.run("insert.editHeader", &json!({"page": page})).unwrap();
    s.run("text.insert", &json!({"text": "header"})).unwrap();
    let header = comment_here(s, "header");
    s.run("insert.closeHeader", &json!({})).unwrap();
    s.run(option, &json!({"value": false})).unwrap();
    s.run("caret.docStart", &json!({})).unwrap();
    header
}

/// A first-page or even-page header is hidden while its option is off: its comments have no
/// anchor and Next skips them.
#[test]
fn comments_in_header_versions_whose_option_is_off_are_not_navigated_to() {
    for (option, page, slot) in [("layout.differentFirstPage", 0, "first"), ("layout.differentOddEven", 1, "even")] {
        let mut s = Session::new(Document::new());
        let (id, story) = comment_in_header_version(&mut s, option, page);
        let headers = s.doc.sections().first().map(|(_, sec)| sec.headers).unwrap();
        let want = if slot == "first" { headers.first } else { headers.even };
        assert_eq!(want.map(doc4me_doc::StoryRef::Part), Some(story), "{option}: the comment is in the {slot} header");
        assert!(listed(&mut s).contains(&(id, None)), "{option} off: no anchor");
        for st in next_stories(&mut s, 3) {
            assert_eq!(st, doc4me_doc::StoryRef::Body, "{option} off: Next went to the hidden {slot} header");
        }
        s.run(option, &json!({"value": true})).unwrap();
        assert!(listed(&mut s).contains(&(id, Some(story))), "{option} on: anchored again");
    }
}

/// With Different First Page on, the first page's header comes before the later pages'
/// header, in the list and for Next.
#[test]
fn first_page_header_comes_before_the_default_header() {
    let mut s = Session::new(Document::new());
    s.view.proofing = false;
    s.run("document.setText", &json!({"text": "Page one"})).unwrap();
    s.run("caret.docEnd", &json!({})).unwrap();
    s.run("insert.pageBreak", &json!({})).unwrap();
    s.run("layout.differentFirstPage", &json!({"value": true})).unwrap();
    let mut header = |page: usize| {
        s.run("insert.editHeader", &json!({"page": page})).unwrap();
        s.run("text.insert", &json!({"text": "header"})).unwrap();
        let c = comment_here(&mut s, "header");
        s.run("insert.closeHeader", &json!({})).unwrap();
        c
    };
    let (first, default) = (header(0), header(1));
    assert_ne!(first.1, default.1);
    s.run("caret.docStart", &json!({})).unwrap();
    assert_eq!(listed(&mut s), vec![(first.0, Some(first.1)), (default.0, Some(default.1))]);
    assert_eq!(next_stories(&mut s, 2), vec![first.1, default.1]);
}

/// A linked text box shows the first box's text: comments in its own text have no anchor and
/// Next skips them.
#[test]
fn comments_in_a_linked_text_box_own_text_are_not_navigated_to() {
    let mut s = Session::new(Document::new());
    s.view.proofing = false;
    s.run("document.setText", &json!({"text": "Body text with a comment on it."})).unwrap();
    s.run("select.text", &json!({"text": "comment"})).unwrap();
    s.run("review.newComment", &json!({"text": "body"})).unwrap();
    s.run("caret.docEnd", &json!({})).unwrap();
    s.run("insert.textBox", &json!({"text": "first box"})).unwrap();
    let first = s.sel.focus.story;
    s.run("insert.closeHeader", &json!({})).unwrap();
    s.run("caret.docEnd", &json!({})).unwrap();
    // Only a blank box can be linked to.
    s.run("insert.textBox", &json!({"text": " "})).unwrap();
    let (id, follower) = comment_here(&mut s, "follower");
    s.run("insert.closeHeader", &json!({})).unwrap();
    s.run("caret.set", &json!({"pos": {"story": first, "path": [0], "off": 0}})).unwrap();
    s.run("shape.link", &json!({"target": 1})).unwrap();
    assert_eq!(s.doc.text_box_chains().first().and_then(|c| c.get(1)).copied().map(doc4me_doc::StoryRef::Part), Some(follower));
    s.run("caret.docStart", &json!({})).unwrap();
    assert!(listed(&mut s).contains(&(id, None)), "linked: no anchor");
    for st in next_stories(&mut s, 3) {
        assert_ne!(st, follower, "Next went into the linked box's own text");
    }
    s.run("caret.set", &json!({"pos": {"story": first, "path": [0], "off": 0}})).unwrap();
    s.run("shape.breakLink", &json!({})).unwrap();
    assert!(listed(&mut s).contains(&(id, Some(follower))), "unlinked: anchored again");
}

#[cfg(test)]
mod spelling_navigation_tests {
    use super::*;
    use doc4me_doc::{Document, Pos, StoryRef};

    use crate::Selection;

    #[test]
    fn spelling_review_dialog_navigation_resolves_selected_spelling_before_overlapping_grammar() {
        for reverse in [false, true] {
            let mut s = Session::new(Document::from_text("A sentense sentense."));
            s.sel = Selection::caret(Pos::body(0, 11));
            let selected = s.run("review.spelling", &json!({"wrap": false})).unwrap();
            assert_eq!(selected["kind"], "spelling");
            assert_eq!(selected["start"]["off"], 11);
            assert_eq!(selected["text"], "sentense");
            let issues = s.run("review.issues", &json!({})).unwrap();
            assert!(issues.as_array().unwrap().iter().any(|i| i["kind"] == "grammar" && i["text"] == "sentense sentense"));
            if reverse {
                std::mem::swap(&mut s.sel.anchor, &mut s.sel.focus);
            }
            assert_eq!(s.run("review.suggestions", &json!({})).unwrap(), selected);
            let before_lookup = s.sel.clone();
            let focus = s.sel.focus.off;
            let explicit = s.run("review.suggestions", &json!({"pos": {"block": 0, "off": focus}})).unwrap();
            assert_eq!(explicit["kind"], "grammar", "an explicit focus is a point lookup in either selection direction");
            assert_eq!(explicit["text"], "sentense sentense");
            assert_eq!(explicit["start"]["off"], 2);
            assert_eq!(explicit["end"]["off"], 19);
            assert_eq!(s.sel, before_lookup, "suggestion lookups do not move the selection");
            for pos in [serde_json::Value::Null, json!({"off": "invalid"})] {
                assert_eq!(
                    s.run("review.suggestions", &json!({"pos": pos})).unwrap(),
                    selected,
                    "unparseable positions preserve implicit selection lookup"
                );
            }
            assert_eq!(s.run("review.suggestions", &json!({})).unwrap(), selected);
            let elsewhere = s.run("review.suggestions", &json!({"pos": {"block": 0, "off": 5}})).unwrap();
            assert_eq!(elsewhere["kind"], "spelling");
            assert_eq!(elsewhere["start"]["off"], 2, "an explicit other position keeps point lookup");
            s.run("review.applySuggestion", &json!({"text": "sentence"})).unwrap();
            assert_eq!(s.doc.plain_text(StoryRef::Body), "A sentense sentence.");
            s.run("edit.undo", &json!({})).unwrap();
            assert_eq!(s.doc.plain_text(StoryRef::Body), "A sentense sentense.");
        }
    }
}

/// #9768 review: a cell's formatting change and its first run's, from one revision setting the
/// same property, stay two changes: the run's is not folded into the cell's.
#[test]
fn a_cells_and_its_first_runs_formatting_changes_stay_apart() {
    use doc4me_doc::props::{CellProps, PropChange};
    use doc4me_doc::table::Table;
    use doc4me_doc::{Block, CharProps, Paragraph, Revision, RevisionKind, Rgb};
    use std::sync::Arc;
    let mut d = Document::from_text("before\nafter");
    d.revisions.push(Revision::new(RevisionKind::Format, "Reviewer", ""));
    let shade = Some(Rgb(0xFF, 0xC0, 0));
    let mut t = Table::new(1, 1, 144.0);
    let cell = &mut t.rows[0].cells[0];
    // The cell as it was differs only in its shading, as the run does.
    let old = CellProps { ..cell.props.clone() };
    cell.props.shading = shade;
    cell.props.fmt_change = PropChange::boxed(0, old);
    let run = CharProps { shading: shade, fmt_change: PropChange::boxed(0, CharProps::default()), ..Default::default() };
    let mut p = Paragraph::with_text("Shaded", run);
    p.mark = CharProps::default();
    cell.blocks = vec![Arc::new(Block::Para(p))];
    d.body.insert(1, Arc::new(Block::Table(t)));
    let mut s = Session::new(d);
    let list = s.run("review.changes", &json!({})).unwrap();
    let formats = list.as_array().unwrap().iter().filter(|c| c["kind"] == "format").count();
    assert_eq!(formats, 2, "{list}");
}

/// #10027: adding a comment keeps the Comments pane closed when balloons are shown, and opens it
/// only as a fallback when balloons cannot display the new comment.
#[test]
fn new_comment_keeps_comments_pane_closed_when_balloons_show() {
    let mut s = Session::new(Document::from_text("First word and target word."));
    s.run("select.text", &json!({"text": "target"})).unwrap();
    s.run("review.newComment", &json!({})).unwrap();
    assert!(!s.view.comments_pane, "Print Layout shows balloons instead of opening the full Comments pane");

    // When balloons cannot be shown (e.g. Inline revisions/comments), fall back to opening the pane.
    let mut inline = Session::new(Document::from_text("First word and target word."));
    inline.run("review.trackingOptions", &json!({"balloons": "inline"})).unwrap();
    inline.run("select.text", &json!({"text": "target"})).unwrap();
    inline.run("review.newComment", &json!({})).unwrap();
    assert!(inline.view.comments_pane, "Inline mode opens the Comments pane so the comment has a box");
}

/// #11724: new, replied and edited comments take the comment text style, adding it once if the
/// document has none, and reusing the document's own whatever its id.
#[test]
fn comment_paragraphs_take_the_comment_text_style() {
    use doc4me_doc::{StoryRef, Style, StyleKind};
    fn styles_of(s: &Session, id: u64) -> Vec<Option<String>> {
        let story = StoryRef::Part(s.doc.comments[&(id as u32)].part);
        s.doc.para_paths(story).iter().filter_map(|path| s.doc.para(story, path)).map(|p| p.props.style.clone()).collect()
    }
    let named = |s: &Session| s.doc.styles.styles.iter().filter(|st| st.name == "annotation text").count();

    let mut s = Session::new(Document::from_text("target"));
    let id = s.run("review.newComment", &json!({"text": "note"})).unwrap()["id"].as_u64().unwrap();
    let reply = s.run("review.reply", &json!({"id": id, "text": "answer"})).unwrap()["id"].as_u64().unwrap();
    s.run("review.editComment", &json!({"id": id, "text": "one\ntwo"})).unwrap();
    let style = Some("CommentText".to_string());
    assert_eq!(styles_of(&s, id), vec![style.clone(), style.clone()]);
    assert_eq!(styles_of(&s, reply), vec![style]);
    assert_eq!(named(&s), 1);

    let mut d = Document::from_text("target");
    std::sync::Arc::make_mut(&mut d.styles).upsert(Style { id: "a7".into(), name: "annotation text".into(), ..Default::default() });
    let mut s = Session::new(d);
    let id = s.run("review.newComment", &json!({"text": "note"})).unwrap()["id"].as_u64().unwrap();
    assert_eq!(styles_of(&s, id), vec![Some("a7".to_string())]);
    assert_eq!(named(&s), 1);

    // Adding the style neither replaces one that has the id nor defines one the text names.
    let mut d = Document::from_text("target");
    std::sync::Arc::make_mut(&mut d.styles).upsert(Style { id: "CommentText".into(), kind: StyleKind::Character, ..Default::default() });
    let body = StoryRef::Body;
    let path = d.para_paths(body)[0].clone();
    d.para_mut(body, &path).unwrap().props.style = Some("CommentText1".into());
    let mut s = Session::new(d);
    s.run("review.restrict", &json!({"mode": "comments"})).unwrap();
    let id = s.run("review.newComment", &json!({"text": "note"})).unwrap()["id"].as_u64().unwrap();
    let added = styles_of(&s, id)[0].clone().unwrap();
    assert!(added != "CommentText" && added != "CommentText1", "{added}");
    assert_eq!(s.doc.styles.get("CommentText").unwrap().kind, StyleKind::Character);
    assert!(s.doc.styles.get("CommentText1").is_none());

    // Formatting limited to the document's styles: a locked comment style isn't applied.
    let mut s = Session::new(Document::from_text("target"));
    let id = s.run("review.newComment", &json!({"text": "note"})).unwrap()["id"].as_u64().unwrap();
    s.run("review.restrict", &json!({"formatting": true, "lockedStyles": ["CommentText"]})).unwrap();
    let reply = s.run("review.reply", &json!({"id": id, "text": "answer"})).unwrap()["id"].as_u64().unwrap();
    let second = s.run("review.newComment", &json!({"text": "more"})).unwrap()["id"].as_u64().unwrap();
    s.run("review.editComment", &json!({"id": id, "text": "edited"})).unwrap();
    for id in [id, reply, second] {
        assert_eq!(styles_of(&s, id), vec![None]);
    }
}

/// #5837: rejecting a section's format change keeps what `Reject All` restores `title_page` from.
#[test]
fn rejecting_a_section_format_change_keeps_the_compare_title_page() {
    let change = doc4me_doc::props::PropChange { rev: 0, old: Default::default() };
    let mut s = doc4me_doc::SectionProps { fmt_change: Some(Box::new(change)), ..Default::default() };
    s.compare_title_page.0 = Some(true);
    crate::cmd::fmt_revisions::resolve_section(&mut s, false);
    assert_eq!(s.compare_title_page.0, Some(true));
}
