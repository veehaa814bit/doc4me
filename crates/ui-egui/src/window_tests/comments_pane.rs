//! Comments: what is typed goes into the comment that was made or picked, and never over the text.

use crate::WordApp;
use crate::canvas::window_canvas_markup::{click_at, comment_harness_in, comment_text, window_dt};
use crate::window_rig::{Shown as _, Window, frames};
use doc4me_doc::{Document, StoryRef};
use doc4me_engine::Session;
use egui::{Event, Key, Modifiers};
use egui_kittest::kittest::Queryable as _;
use serde_json::json;

const BODY: &str = "Alpha paragraph.\n\nBeta paragraph.";

fn app(pane: bool) -> WordApp {
    let mut a = WordApp::new(Session::new(Document::from_text(BODY)), Default::default());
    a.run("view.commentsPane", json!({"value": pane})).unwrap();
    a.run("select.text", json!({"text": "Beta"})).unwrap();
    a
}

/// A window over one comment on each word of `texts`, the Comments pane open.
fn pane(texts: &[&str]) -> (Window, Vec<u32>) {
    let mut a = app(true);
    let mut ids = Vec::new();
    for (word, text) in ["Alpha", "Beta"].iter().zip(texts) {
        a.run("select.text", json!({"text": word})).unwrap();
        ids.push(a.run("review.newComment", json!({"text": text})).unwrap()["id"].as_u64().unwrap() as u32);
    }
    (window_dt(a, Some(0.08)), ids)
}

fn typed(h: &mut Window, text: &str) {
    h.event(Event::Text(text.into()));
    frames(h, 3);
}

fn press(h: &mut Window, key: Key, modifiers: Modifiers) {
    h.key_press_modifiers(modifiers, key);
    frames(h, 3);
}

/// Clicks the field that shows `text`.
fn into_field(h: &mut Window, text: &str) {
    let at = h
        .get_all_by_role(egui::accesskit::Role::MultilineTextInput)
        .find(|n| n.value().as_deref() == Some(text))
        .unwrap_or_else(|| panic!("no field holds {text:?}"))
        .rect()
        .center();
    click_at(h, at);
    frames(h, 2);
    press(h, Key::End, Modifiers::COMMAND);
}

fn click_page(h: &mut Window) {
    let at = h.state().canvas.shown_pages().first().map(|(_, r)| r.center()).expect("a page is shown");
    click_at(h, at);
    frames(h, 3);
}

fn body(h: &Window) -> String {
    h.state().session.doc.plain_text(StoryRef::Body)
}

fn replies(h: &Window) -> Vec<String> {
    let doc = &h.state().session.doc;
    doc.comments.values().filter(|c| c.parent.is_some()).map(|c| doc.plain_text(StoryRef::Part(c.part))).collect()
}

/// A new comment has the keyboard, in its balloon or in the pane: what is typed next is the comment, and the text it
/// is on stays.
#[test]
fn typing_after_new_comment_writes_the_comment() {
    for in_pane in [false, true] {
        let mut h = window_dt(app(in_pane), Some(0.08));
        h.state_mut().canvas.want_focus = true;
        frames(&mut h, 2);
        let new = h.state_mut().run("review.newComment", json!({})).unwrap()["id"].as_u64().unwrap() as u32;
        frames(&mut h, 4);
        typed(&mut h, "A note");
        assert_eq!(body(&h), BODY, "pane {in_pane}: the text stays");
        press(&mut h, Key::Enter, Modifiers::COMMAND);
        assert_eq!(comment_text(h.state(), new), "A note", "pane {in_pane}");
        assert_eq!(body(&h), BODY, "pane {in_pane}: no page break");
        frames(&mut h, 3);
        assert!(h.state().canvas.focused, "pane {in_pane}: the text has the keyboard again");
    }
}

/// The pane's own button does the same, also with other comments there.
#[test]
fn the_panes_new_comment_button_gives_the_new_one_the_keyboard() {
    let (mut h, ids) = pane(&["First comment."]);
    h.state_mut().run("select.text", json!({"text": "Beta"})).unwrap();
    frames(&mut h, 2);
    let at = h.get_all_by_label("New Comment").map(|n| n.rect().center()).max_by(|a, b| a.x.total_cmp(&b.x)).unwrap();
    click_at(&mut h, at);
    frames(&mut h, 4);
    typed(&mut h, "Second");
    click_page(&mut h);
    let new = *h.state().session.doc.comments.keys().find(|id| !ids.contains(id)).expect("a comment was made");
    assert_eq!(comment_text(h.state(), new), "Second");
    assert_eq!(comment_text(h.state(), ids[0]), "First comment.");
    assert_eq!(body(&h), BODY);
}

/// A comment a script makes, or one with its text given, leaves the keyboard where it is.
#[test]
fn a_comment_with_text_leaves_the_keyboard_in_the_document() {
    let mut h = window_dt(app(false), Some(0.08));
    h.state_mut().canvas.want_focus = true;
    frames(&mut h, 2);
    h.state_mut().run("review.newComment", json!({"text": "Given"})).unwrap();
    frames(&mut h, 3);
    assert!(h.state().canvas.focused);
    h.state_mut().execute("review.newComment", json!({})).unwrap();
    frames(&mut h, 3);
    assert!(h.state().canvas.focused, "a script's comment doesn't take the keyboard");
}

/// Enter starts a line; leaving the field writes the edit, once.
#[test]
fn a_comment_edit_is_one_undo_step() {
    let (mut h, ids) = pane(&["Parent comment."]);
    let depth = h.state().session.undo_depth();
    into_field(&mut h, "Parent comment.");
    typed(&mut h, " Edited.");
    press(&mut h, Key::Enter, Modifiers::NONE);
    typed(&mut h, "Second line.");
    assert_eq!(h.state().session.undo_depth(), depth, "nothing is written while typing");
    click_page(&mut h);
    assert_eq!(comment_text(h.state(), ids[0]), "Parent comment. Edited.\nSecond line.");
    assert_eq!(h.state().session.undo_depth(), depth + 1);
}

/// Resolving writes what is still being typed in that thread, an edit or a reply, whoever resolves it; other
/// threads' drafts and a refused Resolve leave everything alone.
#[test]
fn resolving_writes_that_threads_drafts_only() {
    let (mut h, ids) = pane(&["First comment.", "Second comment."]);
    into_field(&mut h, "First comment.");
    typed(&mut h, " Typed.");
    let depth = h.state().session.undo_depth();
    for bad in [json!({"id": "bad"}), json!({"id": 999_999})] {
        assert!(h.state_mut().execute("review.resolveComment", bad).is_err());
    }
    assert_eq!(h.state().session.undo_depth(), depth, "a refused one writes nothing");
    h.state_mut().execute("review.resolveComment", json!({"id": ids[1]})).unwrap();
    assert_eq!(comment_text(h.state(), ids[0]), "First comment.", "another thread's draft stays a draft");
    h.state_mut().execute("review.resolveComment", json!({"id": ids[0]})).unwrap();
    assert!(h.state().session.doc.comments[&ids[0]].resolved);
    assert_eq!(comment_text(h.state(), ids[0]), "First comment. Typed.");
    frames(&mut h, 3);
    click_page(&mut h);
    assert_eq!(comment_text(h.state(), ids[0]), "First comment. Typed.");
}

#[test]
fn resolving_posts_the_reply_being_typed() {
    let (mut h, ids) = pane(&["First comment."]);
    let reply = h.get_by_label("Reply").rect().center();
    click_at(&mut h, reply);
    frames(&mut h, 3);
    typed(&mut h, "Half a reply");
    assert!(replies(&h).is_empty());
    h.state_mut().run("review.resolveComment", json!({"id": ids[0]})).unwrap();
    assert_eq!(replies(&h), ["Half a reply"]);
    frames(&mut h, 3);
    click_page(&mut h);
    assert_eq!(replies(&h), ["Half a reply"], "posted once");
}

/// A comment made after one was deleted has a clean field, though it has the deleted one's number.
#[test]
fn a_new_comment_never_starts_with_a_deleted_ones_draft() {
    let (mut h, ids) = pane(&["First comment."]);
    into_field(&mut h, "First comment.");
    typed(&mut h, " Typed.");
    h.state_mut().execute("review.deleteComment", json!({"id": ids[0]})).unwrap();
    frames(&mut h, 3);
    let new = h.state_mut().run("review.newComment", json!({})).unwrap()["id"].as_u64().unwrap() as u32;
    frames(&mut h, 3);
    click_page(&mut h);
    assert_eq!(comment_text(h.state(), new), "");
}

/// A resolved comment's text can be selected and copied, and not changed until it is reopened.
#[test]
fn a_resolved_comments_text_is_copied_and_not_changed() {
    let (mut h, ids) = pane(&["Keep this note."]);
    h.state_mut().run("review.resolveComment", json!({"id": ids[0]})).unwrap();
    frames(&mut h, 3);
    into_field(&mut h, "Keep this note.");
    for _ in 0..5 {
        h.key_press_modifiers(Modifiers::SHIFT, Key::ArrowLeft);
        h.step();
    }
    h.event(Event::Copy);
    h.step();
    let copied = h.output().platform_output.commands.iter().find_map(|c| match c {
        egui::OutputCommand::CopyText(t) => Some(t.clone()),
        _ => None,
    });
    assert_eq!(copied.as_deref(), Some("note."));
    press(&mut h, Key::End, Modifiers::NONE);
    typed(&mut h, " Edited.");
    press(&mut h, Key::Enter, Modifiers::COMMAND);
    click_page(&mut h);
    assert_eq!(comment_text(h.state(), ids[0]), "Keep this note.");
    assert_eq!(body(&h), BODY, "Ctrl+Enter put no page break in the text");
    h.state_mut().run("review.resolveComment", json!({"id": ids[0]})).unwrap();
    frames(&mut h, 3);
    into_field(&mut h, "Keep this note.");
    typed(&mut h, " Edited.");
    click_page(&mut h);
    assert_eq!(comment_text(h.state(), ids[0]), "Keep this note. Edited.");
}

/// Escape drops a reply; a click on the page posts one, once, to the thread's first comment.
#[test]
fn a_reply_is_dropped_by_escape_and_posted_by_leaving() {
    let (mut h, ids) = pane(&["Parent comment."]);
    let open = |h: &mut Window| {
        let at = h.get_all_by_label("Reply").map(|n| n.rect().center()).max_by(|a, b| a.y.total_cmp(&b.y)).unwrap();
        click_at(h, at);
        frames(h, 3);
    };
    open(&mut h);
    typed(&mut h, "Dropped");
    press(&mut h, Key::Escape, Modifiers::NONE);
    click_page(&mut h);
    assert!(replies(&h).is_empty());
    let before = body(&h);
    open(&mut h);
    typed(&mut h, "Posted");
    click_page(&mut h);
    assert_eq!(replies(&h), ["Posted"]);
    open(&mut h);
    typed(&mut h, "To the reply");
    press(&mut h, Key::Enter, Modifiers::COMMAND);
    assert_eq!(replies(&h), ["Posted", "To the reply"]);
    assert!(h.state().session.doc.comments.values().filter(|c| c.parent.is_some()).all(|c| c.parent == Some(ids[0])));
    assert_eq!(body(&h), before);
}

/// The balloon of the comment just made is on screen in a small window too.
#[test]
fn a_new_comments_balloon_is_shown_beside_a_narrow_page() {
    let (mut h, _) = comment_harness_in(egui::vec2(900.0, 640.0), 4);
    h.state_mut().run("select.text", json!({"text": "Some"})).unwrap();
    let new = h.state_mut().run("review.newComment", json!({})).unwrap()["id"].as_u64().unwrap() as u32;
    frames(&mut h, 6);
    typed(&mut h, "Seen");
    click_page(&mut h);
    assert_eq!(comment_text(h.state(), new), "Seen");
}

/// File › Options › Display: where the balloons don't fit beside the page each comment is a marker
/// at its edge, and the one clicked opens as a card in sight. Off until chosen; with room for them
/// the balloons stay.
#[test]
fn a_narrow_window_shows_comment_markers_that_open_their_card() {
    for (width, on, narrow) in [(1000.0, false, true), (1000.0, true, true), (1900.0, true, false)] {
        let mut a = WordApp::new(Session::new(Document::from_text("one two three. Four five.\n\nLast line.")), Default::default());
        let mut ids = Vec::new();
        for (word, text) in [("two", "First"), ("five", "Second")] {
            a.run("select.text", json!({"text": word})).unwrap();
            ids.push(a.run("review.newComment", json!({"text": text})).unwrap()["id"].as_u64().unwrap() as u32);
        }
        a.run("view.commentsPane", json!({"value": false})).unwrap();
        assert_eq!(a.run("ui.commentMarkers", json!({})).unwrap(), json!({"commentMarkers": false}), "off by default");
        assert!(a.run("ui.commentMarkers", json!({"value": "yes"})).is_err());
        a.run("ui.commentMarkers", json!({"value": on})).unwrap();
        a.run("caret.docEnd", json!({})).unwrap();
        a.canvas.balloon = None;
        let mut h = crate::canvas::window_canvas_markup::sized_window(a, egui::vec2(width, 800.0), Some(0.08), 8);
        let marks = h.state().canvas.comment_markers.clone();
        if !on || !narrow {
            assert!(marks.is_empty(), "width {width}, on {on}");
            assert!(crate::canvas::markup_width(h.state()) > 0.0, "width {width}, on {on}: the balloons' place");
            continue;
        }
        assert_eq!(crate::canvas::markup_width(h.state()), 0.0, "no markup area");
        assert_eq!(marks.iter().map(|m| m.0).collect::<Vec<_>>(), ids, "a marker for each comment");
        assert!(!marks[0].1.intersects(marks[1].1), "side by side on one line: {marks:?}");
        assert!(h.state().canvas.balloon_rects.is_empty(), "no card until one is picked");
        let view = h.state().canvas.canvas_rect.unwrap();
        assert!(marks.iter().all(|m| view.contains_rect(m.1)), "{marks:?} in {view:?}");
        for (id, mark) in marks {
            click_at(&mut h, mark.center());
            frames(&mut h, 4);
            assert_eq!(h.state().canvas.balloon, Some(id), "the click opens that comment");
            let cards = h.state().canvas.balloon_rects.clone();
            assert_eq!(cards.iter().map(|c| c.0).collect::<Vec<_>>(), [id], "as one card");
            assert!(cards[0].1.min.x >= view.min.x && cards[0].1.max.x <= view.max.x, "in sight: {:?} in {view:?}", cards[0].1);
        }
        // The document's text is as it was, and turning it off brings the balloons back.
        assert!(body(&h).starts_with("one two three."));
        h.state_mut().run("ui.commentMarkers", json!({"value": false})).unwrap();
        frames(&mut h, 3);
        assert!(h.state().canvas.comment_markers.is_empty());
        assert!(crate::canvas::markup_width(h.state()) > 0.0);
    }
}

/// A document that has come to be protected refuses what is typed in a comment: the text stays,
/// and the document doesn't close without asking about it.
#[test]
fn a_draft_the_document_refuses_is_kept_and_asked_about() {
    let (mut h, id) = comment_harness_in(egui::vec2(1440.0, 900.0), 4);
    h.state_mut().run("view.commentsPane", json!({"value": true})).unwrap();
    let path = std::env::temp_dir().join(format!("doc4me-draft-{}.docx", std::process::id()));
    h.state_mut().run("file.save", json!({"path": path.to_string_lossy()})).unwrap();
    frames(&mut h, 3);
    into_field(&mut h, "Original");
    typed(&mut h, " and more");
    let document = h.state().session.document_id();
    assert!(crate::panes::has_drafts(h.state(), document));
    h.state_mut().session.doc.settings.protection = Some("readOnly".into());
    frames(&mut h, 3);
    assert!(!h.state().session.dirty);
    assert!(!h.state_mut().close_requested(), "the text typed counts as unsaved");
    assert_eq!(comment_text(h.state(), id), "Original");
    let answer = h.state_mut().run("ui.saveChanges", json!({"answer": "save"}));
    assert!(answer.is_err_and(|e| e.contains("comment")), "Save doesn't drop it");
    assert!(matches!(h.state().dialog, Some(crate::dialogs::Dialog::SaveChanges { .. })), "the question is back");
    h.state_mut().run("ui.saveChanges", json!({"answer": "cancel"})).unwrap();

    h.state_mut().session.doc.settings.protection = None;
    h.state_mut().run("file.save", json!({})).unwrap();
    let _ = std::fs::remove_file(&path);
    assert!(comment_text(h.state(), id).contains("and more"), "without protection the comment takes the text");
    assert!(!crate::panes::has_drafts(h.state(), document));
    assert!(h.state_mut().close_requested(), "nothing is unsaved");
}

/// In a document protected against changes a comment's text can be copied, not typed over.
#[test]
fn comments_cant_be_typed_in_where_they_cant_change() {
    let (mut h, id) = comment_harness_in(egui::vec2(1440.0, 900.0), 4);
    h.state_mut().run("view.commentsPane", json!({"value": true})).unwrap();
    h.state_mut().run("review.restrict", json!({"mode": "readOnly"})).unwrap();
    frames(&mut h, 3);
    into_field(&mut h, "Original");
    typed(&mut h, "Typed ");
    assert!(!crate::panes::has_drafts(h.state(), h.state().session.document_id()));
    assert_eq!(comment_text(h.state(), id), "Original");
}

/// An agent can't close the document while a comment's text is still being typed unless it passes
/// `force`, as with unsaved changes.
#[test]
fn an_agent_cant_close_over_a_comment_being_typed() {
    use crate::control::{ControlRequest, Outcome, handle};
    let (mut h, _) = comment_harness_in(egui::vec2(1440.0, 900.0), 4);
    h.state_mut().run("view.commentsPane", json!({"value": true})).unwrap();
    frames(&mut h, 3);
    into_field(&mut h, "Original");
    typed(&mut h, " and more");
    h.state_mut().session.dirty = false;
    let ctx = h.ctx.clone();
    let mut ask = |params: serde_json::Value| {
        let (req, _reply) = ControlRequest::new("engine.execute", params);
        match handle(h.state_mut(), &ctx, &req) {
            Outcome::Done(v) => v,
            _ => panic!("engine.execute replies at once"),
        }
    };
    for id in ["file.close", "file.exit"] {
        let v = ask(json!({"command": id}));
        assert_eq!(v["ok"], false, "{id}: {v}");
        assert!(v["error"].as_str().is_some_and(|e| e.contains("unsaved")), "{id}: {v}");
    }
}

/// A reply typed but not posted is posted, not lost, when a new comment is started.
#[test]
fn a_new_comment_posts_the_reply_being_typed() {
    let (mut h, _) = pane(&["Parent comment."]);
    let at = h.get_all_by_label("Reply").map(|n| n.rect().center()).max_by(|a, b| a.y.total_cmp(&b.y)).unwrap();
    click_at(&mut h, at);
    frames(&mut h, 3);
    typed(&mut h, "Pending reply");
    h.state_mut().run("select.text", json!({"text": "Beta"})).unwrap();
    h.state_mut().run("review.newComment", json!({})).unwrap();
    frames(&mut h, 3);
    assert_eq!(replies(&h), ["Pending reply"]);
    assert_eq!(h.state().session.doc.comments.len(), 3);
}
