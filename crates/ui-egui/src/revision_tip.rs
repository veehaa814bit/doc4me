//! The hover tip on a tracked change: what kind of change it is, who made it and when.
//! (Behaviour from WordCraft.)

use doc4me_doc::Pos;
use doc4me_doc::props::CharProps;
use doc4me_layout::DocLayout;
use doc4me_layout::display::MarkupOptions;

use crate::WordApp;

/// Most characters of an author's name shown: names come from files.
const MAX_AUTHOR: usize = 200;

/// The tip for the tracked change under the pointer at (x, y) on `page`, where `pos` is the caret
/// position the point hits: its kind, its author and its time, a line each. Only changes the page
/// marks count: none with markup hidden, and each kind only while Show Markup shows it. As with a
/// link, the point must be on a character: on the changed one itself, or anywhere in the text of a
/// paragraph whose own formatting changed when the character has no change of its own.
pub(crate) fn under(app: &WordApp, layout: &DocLayout, page: usize, x: f32, y: f32, pos: &Pos) -> Option<String> {
    let session = &app.session;
    if !session.view.show_markup || session.doc.revisions.is_empty() {
        return None;
    }
    let markup = &session.prefs.markup;
    let doc = &session.doc;
    let para = doc.para_at(pos)?;
    let para_change = para.props.fmt_change.as_ref().filter(|_| markup.formatting).map(|c| (c.rev, tl!("Formatted")));
    let at = doc4me_geom::Point::new(x, y);
    // The caret falls between characters: the one under the point is on either side of it.
    [(pos.off, para.next_boundary(pos.off)), (para.prev_boundary(pos.off), pos.off)].into_iter().filter(|(a, b)| a < b).find_map(|(a, b)| {
        let (rev, kind) = change_of(para.props_of_char(a), markup, |i| doc.move_name(Some(i)).is_some()).or(para_change)?;
        let rev = doc.revisions.get(usize::try_from(rev).ok()?)?;
        let (from, to) = (Pos { off: a, ..pos.clone() }, Pos { off: b, ..pos.clone() });
        let hit = layout.selection_rects(doc, &from, &to, page).into_iter().any(|(pi, r)| pi == page && r.contains(at));
        hit.then(|| tip(kind, &rev.author, &doc4me_engine::cmd::revision_local_date(rev)))
    })
}

/// The revision a character's marks point to and what to call it, when the markup shown marks it.
/// Text inserted, then deleted by someone else: the deletion is the change the page shows.
fn change_of(props: &CharProps, markup: &MarkupOptions, is_move: impl Fn(u32) -> bool) -> Option<(u32, &'static str)> {
    if markup.insertions_deletions {
        if let Some(i) = props.del {
            return Some((i, if is_move(i) { tl!("Moved from") } else { tl!("Deleted") }));
        }
        if let Some(i) = props.ins {
            return Some((i, if is_move(i) { tl!("Moved to") } else { tl!("Inserted") }));
        }
    }
    props.fmt_change.as_ref().filter(|_| markup.formatting).map(|c| (c.rev, tl!("Formatted")))
}

/// The tip's lines: the change's kind, its author (or "Author" when the file names none, as the
/// balloons do) and its time, left out when the file gives none.
fn tip(kind: &str, author: &str, when: &str) -> String {
    let author = if author.trim().is_empty() { tl!("Author").to_string() } else { author.chars().take(MAX_AUTHOR).collect() };
    let when = if when.is_empty() { String::new() } else { format!("\n{when}") };
    format!("{kind}\n{author}{when}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use doc4me_doc::props::PropChange;
    use serde_json::json;

    #[test]
    fn the_shown_markup_picks_the_change() {
        let all = MarkupOptions { insertions_deletions: true, formatting: true, ..Default::default() };
        let no_move = |_| false;
        let both = CharProps { ins: Some(0), del: Some(1), ..Default::default() };
        assert_eq!(change_of(&both, &all, no_move), Some((1, "Deleted")));
        assert_eq!(change_of(&both, &all, |i| i == 1), Some((1, "Moved from")));
        let inserted = CharProps { ins: Some(2), ..Default::default() };
        assert_eq!(change_of(&inserted, &all, no_move), Some((2, "Inserted")));
        assert_eq!(change_of(&inserted, &all, |_| true), Some((2, "Moved to")));
        assert_eq!(change_of(&inserted, &MarkupOptions { insertions_deletions: false, ..all.clone() }, no_move), None);
        let formatted = CharProps { fmt_change: PropChange::boxed(3, CharProps::default()), ..Default::default() };
        assert_eq!(change_of(&formatted, &all, no_move), Some((3, "Formatted")));
        assert_eq!(change_of(&formatted, &MarkupOptions { formatting: false, ..all }, no_move), None);
    }

    #[test]
    fn the_tip_names_kind_author_and_time() {
        assert_eq!(tip("Inserted", "Ada", "2026-11-20 14:05"), "Inserted\nAda\n2026-11-20 14:05");
        assert_eq!(tip("Deleted", " ", ""), "Deleted\nAuthor");
    }

    /// On the inserted word itself, not beside it, above it or on untouched text; and not while
    /// markup is hidden.
    #[test]
    fn the_tip_is_on_the_changed_text_only() {
        let mut app = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::from_text("old ")), crate::Services::default());
        app.session.author = "สมชาย".into();
        app.run("caret.docEnd", json!({})).unwrap();
        app.run("review.trackChanges", json!({"value": true})).unwrap();
        app.run("text.insert", json!({"text": "ใหม่"})).unwrap();
        let layout = app.session.layout();
        let (from, to) = (Pos::body(0, 4), Pos::body(0, 4 + "ใหม่".len()));
        let (page, r) = layout.selection_rects(&app.session.doc, &from, &to, 0)[0];
        let at = |app: &WordApp, x: f32, y: f32| {
            let pos = layout.hit_drawn(page, x, y, doc4me_doc::StoryRef::Body)?;
            under(app, &layout, page, x, y, &pos)
        };
        let (x, y) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
        let said = at(&app, x, y).expect("a tip on the inserted word");
        assert!(said.starts_with("Inserted\nสมชาย\n20"), "{said}");
        assert_eq!(at(&app, r.x - 6.0, y), None, "the word before it");
        assert_eq!(at(&app, r.right() + 30.0, y), None, "beside the line");
        assert_eq!(at(&app, x, r.bottom() + 40.0), None, "below it");
        app.session.view.show_markup = false;
        assert_eq!(at(&app, x, y), None);
    }
}
