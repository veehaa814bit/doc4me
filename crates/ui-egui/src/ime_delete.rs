//! An input method's request to delete text around the caret.
//!
//! On-screen keyboards in the browser send Backspace this way, and corrections too: "teh" becomes
//! "the" as "delete three characters", then "the". Without it Backspace does nothing on Android
//! and a corrected word is typed twice.

use doc4me_doc::Pos;
use doc4me_doc::para::OBJ;
use doc4me_engine::Selection;
use serde_json::json;

use crate::WordApp;

/// What the last request erased, for the text that replaces it.
#[derive(Clone, Debug)]
pub(crate) struct Erased {
    /// Where the caret was left: text typed anywhere else is ordinary typing.
    at: Selection,
    props: doc4me_doc::props::CharProps,
}

/// `n` visible characters (tracked deletions are not) of the paragraph before and after `caret`,
/// as byte offsets; an object or a mark ends the count.
fn around(app: &WordApp, caret: &Pos, before: usize, after: usize) -> Option<(usize, usize)> {
    let p = app.session.doc.para_at(caret)?;
    let shown = |off: usize| p.props_of_char(off).del.is_none();
    let (mut start, mut end) = (caret.off, caret.off);
    let mut left = before;
    for (off, c) in p.text.get(..caret.off)?.char_indices().rev() {
        if left == 0 || c == OBJ {
            break;
        }
        start = off;
        left -= usize::from(shown(off));
    }
    let mut left = after;
    for (off, c) in p.text.get(caret.off..)?.char_indices() {
        if left == 0 || c == OBJ {
            break;
        }
        end = caret.off + off + c.len_utf8();
        left -= usize::from(shown(caret.off + off));
    }
    Some((start, end))
}

/// Delete `before` characters before the caret and `after` after it, inside its paragraph.
pub(crate) fn delete(app: &mut WordApp, before: usize, after: usize) {
    app.canvas.ime_erased = None;
    if before == 0 && after == 0 {
        return;
    }
    if app.session.math.is_some() {
        let _ = app.run("equation.deleteSurrounding", json!({"before": before, "after": after}));
        return;
    }
    crate::objects::enter_text_box(app);
    let caret = app.session.sel.focus.clone();
    let typing = app.session.typing_open();
    // One character back, or a selection: Backspace, with all it does (lists, AutoCorrect…).
    let plain = !app.session.sel.is_collapsed() || app.session.selected_table_cells().is_some() || (before == 1 && after == 0);
    // The caret of a check box stands behind its start: what an input method means is the text in
    // front of the box, where typing goes too.
    let caret = match app.session.doc.control_at(&caret) {
        Some(r) if !plain && matches!(r.control.kind, doc4me_doc::ControlKind::CheckBox { .. }) => r.start,
        _ => caret,
    };
    let Some((start, end)) = around(app, &caret, before, after) else { return };
    if plain || start == end {
        if before > 0 {
            if typing {
                app.session.join_next_undo();
            }
            let props = app.session.doc.para_at(&caret).map(|p| p.props_of_char(start).clone()).filter(|_| start < caret.off);
            if app.run("text.backspace", json!({})).is_ok()
                && let Some(props) = props
            {
                remember(app, props);
            }
        }
        return;
    }
    let props = app.session.doc.para_at(&caret).map(|p| p.props_of_char(start).clone()).unwrap_or_default();
    let mut joined = typing;
    // After the caret first: that leaves the offsets before it as they are.
    for (a, b) in [(caret.off, end), (start, caret.off)] {
        if a >= b {
            continue;
        }
        app.session.sel = Selection { anchor: Pos { off: a, ..caret.clone() }, focus: Pos { off: b, ..caret.clone() } };
        if joined {
            app.session.join_next_undo();
        }
        if app.run("text.backspace", json!({})).is_err() {
            app.session.sel = Selection::caret(caret);
            return;
        }
        joined = true;
    }
    remember(app, props);
}

fn remember(app: &mut WordApp, props: doc4me_doc::props::CharProps) {
    let mut props = props.unlinked();
    (props.ins, props.del, props.fmt_change) = (None, None, None);
    app.canvas.ime_erased = Some(Erased { at: app.session.sel.clone(), props });
}

/// Type `text`. Right after a deletion it is the replacement: one undo step with it, in the
/// erased text's formatting, and never over what follows (overtype).
pub(crate) fn insert(app: &mut WordApp, text: &str) {
    let erased = app.canvas.ime_erased.take().filter(|e| e.at == app.session.sel);
    let Some(erased) = erased else {
        let _ = app.run("text.insert", json!({"text": text}));
        return;
    };
    let waiting = app.session.pending.replace(erased.props);
    let overtype = std::mem::replace(&mut app.session.prefs.overtype, false);
    app.session.join_next_undo();
    if app.run("text.insert", json!({"text": text})).is_ok() {
        app.session.continue_typing();
    } else {
        app.session.pending = waiting;
    }
    app.session.prefs.overtype = overtype;
}

#[cfg(test)]
mod tests {
    use doc4me_doc::{Document, StoryRef};
    use doc4me_engine::Session;
    use egui::{Event, ImeEvent};

    use super::*;

    struct H(WordApp, egui::Context);

    impl H {
        fn new(text: &str) -> H {
            H(WordApp::new(Session::new(Document::from_text(text)), crate::Services::default()), egui::Context::default())
        }
        /// One frame with all of `events`.
        fn frame(&mut self, events: Vec<Event>) {
            let app = &mut self.0;
            self.1
                .run_ui(egui::RawInput { events, ..Default::default() }, |ui| crate::keys::canvas_events(app, ui.ctx()))
                .drop_without_applying_deltas();
        }
        fn run(&mut self, id: &str, params: serde_json::Value) {
            self.0.run(id, params).unwrap();
        }
        fn body(&self) -> String {
            self.0.session.doc.plain_text(StoryRef::Body).trim_end_matches('\n').to_string()
        }
    }

    fn del(before_chars: usize, after_chars: usize) -> Event {
        Event::Ime(ImeEvent::DeleteSurrounding { before_chars, after_chars })
    }

    fn text(s: &str) -> Event {
        Event::Text(s.into())
    }

    #[test]
    fn an_android_correction_replaces_the_word_and_backspace_deletes() {
        let mut h = H::new("");
        h.frame(vec![text("teh")]);
        h.frame(vec![del(3, 0), text("the")]);
        assert_eq!(h.body(), "the");
        h.frame(vec![text(" more")]);
        h.frame(vec![del(4, 0), text("mores")]);
        h.frame(vec![text("t")]);
        assert_eq!(h.body(), "the morest");
        h.run("edit.undo", json!({}));
        assert_eq!(h.body(), "", "the typing and its corrections are one step");

        // Backspace: no text follows, or an empty one. A Thai vowel mark goes on its own.
        let mut h = H::new("");
        h.frame(vec![text("ที่")]);
        h.frame(vec![del(1, 0), text("")]);
        assert_eq!(h.body(), "ที");
        h.frame(vec![del(2, 0)]);
        assert_eq!(h.body(), "");
    }

    #[test]
    fn deletion_reaches_both_sides_but_not_other_paragraphs() {
        let mut h = H::new("one\nмир дом\nthree");
        h.run("caret.set", json!({"pos": Pos::body(1, "мир ".len())}));
        h.frame(vec![del(2, 1)]);
        h.frame(vec![text("X")]);
        assert_eq!(h.body(), "one\nмиXом\nthree");
        h.frame(vec![del(usize::MAX, usize::MAX)]);
        assert_eq!(h.body(), "one\n\nthree");
        // Backspace at a paragraph's start joins it, as the key does.
        h.frame(vec![del(1, 0)]);
        assert_eq!(h.body(), "one\nthree");
    }

    #[test]
    fn the_replacement_keeps_formatting_and_never_overtypes() {
        let mut h = H::new("");
        h.run("text.insert", json!({"text": "plain "}));
        h.run("format.bold", json!({}));
        h.frame(vec![text("helo")]);
        h.frame(vec![del(4, 0), text("hello")]);
        let caret = h.0.session.sel.focus.clone();
        let p = h.0.session.doc.para_at(&caret).unwrap();
        let bold: Vec<bool> = p.text.char_indices().map(|(i, _)| p.props_of_char(i).bold == Some(true)).collect();
        assert_eq!(bold, [false, false, false, false, false, false, true, true, true, true, true]);

        let mut h = H::new("cat dog");
        h.run("caret.set", json!({"pos": Pos::body(0, 3)}));
        h.0.session.prefs.overtype = true;
        h.frame(vec![del(3, 0), text("bird")]);
        assert_eq!(h.body(), "bird dog");
        assert!(h.0.session.prefs.overtype);
    }

    #[test]
    fn a_selection_is_deleted_and_moved_typing_is_its_own_step() {
        let mut h = H::new("one Two");
        h.run("select.range", json!({"anchor": Pos::body(0, 0), "focus": Pos::body(0, 4)}));
        h.frame(vec![del(1, 0)]);
        assert_eq!(h.body(), "Two");
        h.run("caret.set", json!({"pos": Pos::body(0, 3)}));
        h.frame(vec![text("!")]);
        h.run("edit.undo", json!({}));
        assert_eq!(h.body(), "Two", "only the typing is undone");
    }
}
