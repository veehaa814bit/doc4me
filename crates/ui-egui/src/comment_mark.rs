//! The outline around the text of the chosen comment: its balloon's, or its card's in the
//! Comments pane. (Behaviour from WordCraft.)

use doc4me_doc::para::{InlineObject, OBJ};
use doc4me_doc::{Pos, StoryRef};
use doc4me_engine::Session;
use egui::{Rect, Stroke};

use crate::WordApp;

/// Most paragraphs looked through for a comment's end.
const MAX_PARAS: usize = 2000;

/// The chosen comment: the selected balloon's, or the one picked in the Comments pane while the
/// pane is open. None while comments aren't shown.
fn chosen(app: &WordApp) -> Option<u32> {
    let s = &app.session;
    if !s.view.show_markup || !s.prefs.markup.comments {
        return None;
    }
    app.canvas.balloon.or_else(|| app.canvas.pane_comment.filter(|(doc, _)| s.view.comments_pane && *doc == s.document_id()).map(|(_, id)| id))
}

/// The text comment `id` is on, from its start marker to its end marker: its own, or for a reply
/// without markers the nearest comment up its thread that has them. The walk takes at most a step
/// per comment, so a loop of parents in a file ends.
fn span(s: &Session, id: u32) -> Option<(Pos, Pos)> {
    let list = doc4me_engine::cmd::review::comment_list(s);
    let mut comment = id;
    for _ in 0..=s.doc.comments.len() {
        if let Some(start) = list.iter().find(|(c, _)| *c == comment).and_then(|(_, pos)| pos.clone()) {
            let is_start = |o: &InlineObject| matches!(o, InlineObject::CommentStart { id } if *id == comment);
            // A comment with an end marker only is on no text.
            s.doc.para_at(&start)?.object_at(start.off).filter(|o| is_start(o))?;
            return end_of(s, comment, &start).map(|end| (start, end));
        }
        comment = s.doc.comments.get(&comment)?.parent?;
    }
    None
}

fn end_of(s: &Session, id: u32, start: &Pos) -> Option<Pos> {
    let paths = s.doc.para_paths(start.story);
    paths.into_iter().skip_while(|p| *p != start.path).take(MAX_PARAS).find_map(|path| {
        let p = s.doc.para(start.story, &path)?;
        let off = p.object_offsets().into_iter().find(|o| matches!(p.object_at(*o), Some(InlineObject::CommentEnd { id: x }) if *x == id))?;
        Some(Pos { story: start.story, path, off })
    })
}

/// Outlines the chosen comment's text on the pages at `rects`.
pub(crate) fn show(app: &WordApp, painter: &egui::Painter, rects: &[Rect], layout: &doc4me_layout::DocLayout, scale: f32, color: egui::Color32) {
    let Some((a, b)) = chosen(app).and_then(|id| span(&app.session, id)) else { return };
    for (pi, r) in layout.selection_rects(&app.session.doc, &a, &b, app.session.page_hint) {
        let Some(pr) = rects.get(pi) else { continue };
        let scale = layout.pages.get(pi).map_or(scale, |page| crate::canvas::page_screen_scale(*pr, page, scale));
        let at = Rect::from_min_size(egui::pos2(pr.min.x + r.x * scale, pr.min.y + r.y * scale), egui::vec2(r.w * scale, r.h * scale));
        if at.is_positive() && at.intersects(painter.clip_rect()) {
            painter.rect_stroke(at, 0.0, Stroke::new(1.5, color), egui::StrokeKind::Outside);
        }
    }
}

/// Says which text the chosen comment is on: its outline is away from the focus, so a screen
/// reader would not hear of it otherwise.
pub(crate) fn announce(app: &mut WordApp) {
    let Some((a, b)) = chosen(app).and_then(|id| span(&app.session, id)) else { return };
    let text: String = app.session.doc.copy_range(&a, &b).plain_text().chars().filter(|c| *c != OBJ).collect();
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if !text.is_empty() {
        crate::announce::say(app, &format!("{}: {text}", tl!("Comment")));
    }
}

/// Chooses comment `id` from its card in the Comments pane: its text is outlined on the page, as a
/// selected balloon's is.
pub(crate) fn choose_in_pane(app: &mut WordApp, id: u32) {
    let chosen = Some((app.session.document_id(), id));
    if app.canvas.pane_comment != chosen {
        app.canvas.pane_comment = chosen;
        announce(app);
    }
}

/// Where Go to on comment `id`'s card goes: its text's start, or for a reply without markers that
/// of the comment its thread is on.
pub(crate) fn go_to(s: &Session, id: u32) -> Option<Pos> {
    span(s, id).map(|(a, _)| a).filter(|p| p.story == StoryRef::Body || s.doc.para_at(p).is_some())
}

#[cfg(test)]
mod tests {
    use super::*;
    use doc4me_doc::Document;
    use serde_json::json;

    fn text_of(s: &Session, id: u32) -> Option<String> {
        let (a, b) = span(s, id)?;
        Some(s.doc.copy_range(&a, &b).plain_text().replace(OBJ, ""))
    }

    /// The outline covers the commented words, over several paragraphs too, and a reply to a reply
    /// is on its thread's text. A loop of parents ends with nothing.
    #[test]
    fn a_comment_and_its_replies_are_on_the_same_text() {
        let mut s = Session::new(Document::from_text("ก่อน Amber\nand more, after"));
        s.run("select.range", &json!({"anchor": {"block": 0, "off": 13}, "focus": {"block": 1, "off": 8}})).unwrap();
        let id = |s: &mut Session, cmd: &str, v| s.run(cmd, &v).unwrap()["id"].as_u64().unwrap() as u32;
        let root = id(&mut s, "review.newComment", json!({"text": "one"}));
        let reply = id(&mut s, "review.reply", json!({"id": root, "text": "two"}));
        let nested = id(&mut s, "review.reply", json!({"id": reply, "text": "three"}));
        for c in [root, reply, nested] {
            assert_eq!(text_of(&s, c).as_deref(), Some("Amber\nand more"), "{c}");
            assert!(go_to(&s, c).is_some());
        }
        let next = s.doc.comments.keys().max().copied().unwrap_or(0) + 1;
        let lone = s.doc.comments[&root].clone();
        for (c, parent) in [(next, next + 1), (next + 1, next)] {
            s.doc.comments.insert(c, doc4me_doc::Comment { parent: Some(parent), ..lone.clone() });
        }
        assert_eq!(text_of(&s, next), None);
        assert_eq!(text_of(&s, u32::MAX), None);
    }

    /// A comment picked in the pane is outlined while the pane and comments show, and only in the
    /// document it is in.
    #[test]
    fn the_panes_comment_is_chosen_while_it_shows() {
        let mut app = WordApp::new(Session::new(Document::from_text("Amber glow")), crate::Services::default());
        app.run("select.text", json!({"text": "Amber"})).unwrap();
        let id = app.run("review.newComment", json!({"text": "x"})).unwrap()["id"].as_u64().unwrap() as u32;
        app.canvas.balloon = None;
        app.run("view.commentsPane", json!({"value": true})).unwrap();
        choose_in_pane(&mut app, id);
        assert_eq!(chosen(&app), Some(id));
        app.session.prefs.markup.comments = false;
        assert_eq!(chosen(&app), None);
        app.session.prefs.markup.comments = true;
        app.run("view.commentsPane", json!({"value": false})).unwrap();
        assert_eq!(chosen(&app), None);
        app.run("view.commentsPane", json!({"value": true})).unwrap();
        app.run("file.new", json!({})).unwrap();
        assert_eq!(chosen(&app), None);
    }
}
