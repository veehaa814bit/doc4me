//! An input method's request to delete text around the caret.
//!
//! On-screen keyboards in the browser send Backspace this way, and corrections too: "teh" becomes
//! "the" as "delete three characters", then "the". Without it Backspace does nothing on Android
//! and a corrected word is typed twice.
//!
//! An input method on the desktop asks for the text around the caret first ([`report`]) and counts
//! what it deletes in bytes of that text ([`delete_bytes`]).

use doc4me_doc::Pos;
use doc4me_doc::para::OBJ;
use doc4me_engine::Selection;
use egui::output::{IMEOutput, IMESurroundingText, ImeChangeCause};
use serde_json::json;

use crate::WordApp;

/// What the last request erased, for the text that replaces it.
#[derive(Clone, Debug)]
pub(crate) struct Erased {
    /// Where the caret was left: text typed anywhere else is ordinary typing.
    at: Selection,
    props: doc4me_doc::props::CharProps,
    /// The undo depth and the revision it left: another command in between keeps its own step.
    step: (usize, u64),
}

/// The byte ranges of `before` visible characters in front of `caret` and `after` behind it, in its
/// paragraph (tracked deletions are not counted); an object ends the count. The marks around a
/// control, a bookmark or a comment are no characters: a range neither counts them nor starts or
/// ends on one.
fn around(app: &WordApp, caret: &Pos, before: usize, after: usize) -> Option<((usize, usize), (usize, usize))> {
    let p = app.session.doc.para_at(caret)?;
    let shown = |off: usize| p.props_of_char(off).del.is_none();
    let marker = |off: usize| p.object_at(off).is_some_and(|o| o.is_marker());
    let mut back = (caret.off, caret.off);
    let mut left = before;
    for (off, c) in p.text.get(..caret.off)?.char_indices().rev() {
        if left == 0 || (c == OBJ && !marker(off)) {
            break;
        }
        if c == OBJ {
            continue;
        }
        if back.0 == back.1 {
            back.1 = off + c.len_utf8();
        }
        back.0 = off;
        left -= usize::from(shown(off));
    }
    let mut ahead = (caret.off, caret.off);
    let mut left = after;
    for (off, c) in p.text.get(caret.off..)?.char_indices() {
        let off = caret.off + off;
        if left == 0 || (c == OBJ && !marker(off)) {
            break;
        }
        if c == OBJ {
            continue;
        }
        if ahead.0 == ahead.1 {
            ahead.0 = off;
        }
        ahead.1 = off + c.len_utf8();
        left -= usize::from(shown(off));
    }
    Some((back, ahead))
}

/// The text an input method may see on each side of the caret, in bytes.
const SEEN: usize = 1000;

/// What the input method is writing into: another document, an equation or the page getting the
/// keyboard anew is another context.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Context {
    document: u64,
    equation: bool,
    generation: u64,
}

/// Where an input method counts from. The caret of a check box stands behind its start: what an
/// input method means is the text in front of the box, where typing goes too.
fn counted_from(app: &WordApp, caret: &Pos) -> Pos {
    match app.session.doc.control_at(caret) {
        Some(r) if matches!(r.control.kind, doc4me_doc::ControlKind::CheckBox { .. }) => r.start,
        _ => caret.clone(),
    }
}

/// The text around the selection as [`around`] counts it, and where the selection starts and ends
/// in it: `None` when it isn't inside one paragraph's text.
fn surroundings(app: &WordApp) -> Option<(String, usize, usize)> {
    let sel = &app.session.sel;
    if app.session.math.is_some() || app.session.selected_table_cells().is_some() {
        return None;
    }
    let (start, end) = if sel.is_collapsed() {
        let at = counted_from(app, &sel.focus);
        (at.clone(), at)
    } else if (Pos { off: 0, ..sel.anchor.clone() }) != (Pos { off: 0, ..sel.focus.clone() }) {
        return None;
    } else if sel.anchor.off <= sel.focus.off {
        (sel.anchor.clone(), sel.focus.clone())
    } else {
        (sel.focus.clone(), sel.anchor.clone())
    };
    let p = app.session.doc.para_at(&start)?;
    let shown = |off: usize| p.props_of_char(off).del.is_none();
    let marker = |off: usize| p.object_at(off).is_some_and(|o| o.is_marker());
    let mut back = Vec::new();
    let mut room = SEEN;
    for (off, c) in p.text.get(..start.off)?.char_indices().rev() {
        if c.len_utf8() > room || (c == OBJ && !marker(off)) {
            break;
        }
        if c != OBJ && shown(off) {
            back.push(c);
            room -= c.len_utf8();
        }
    }
    let mut text: String = back.into_iter().rev().collect();
    let from = text.len();
    for (i, c) in p.text.get(start.off..end.off)?.char_indices() {
        let off = start.off + i;
        if text.len() - from > SEEN || (c == OBJ && !marker(off)) {
            return None;
        }
        if c != OBJ && shown(off) {
            text.push(c);
        }
    }
    let to = text.len();
    for (i, c) in p.text.get(end.off..)?.char_indices() {
        let off = end.off + i;
        if text.len() - to + c.len_utf8() > SEEN || (c == OBJ && !marker(off)) {
            break;
        }
        if c != OBJ && shown(off) {
            text.push(c);
        }
    }
    Some((text, from, to))
}

/// Tell the input method where the caret is and what is written around it.
pub(crate) fn report(app: &mut WordApp, ctx: &egui::Context, owner: egui::Id, caret: egui::Rect) {
    let (document, equation) = (app.session.document_id(), app.session.math.is_some());
    let context = match app.canvas.ime_context {
        Some(c) if c.document == document && c.equation == equation => c,
        _ => Context { document, equation, generation: ctx.cumulative_frame_nr().saturating_add(1) },
    };
    app.canvas.ime_context = Some(context);
    let mut ime = IMEOutput::new(owner, context.generation, Default::default(), caret, caret);
    if let Some((text, from, to)) = surroundings(app) {
        let reversed = app.session.sel.anchor.off > app.session.sel.focus.off;
        let (cursor, anchor) = if reversed { (from, to) } else { (to, from) };
        ime.surrounding_text = IMESurroundingText::from_text(&text, cursor, anchor, None);
    }
    if app.canvas.ime_written.as_ref().is_some_and(|(sel, rev)| *sel == app.session.sel && *rev == app.session.rev()) {
        ime.change_cause = ImeChangeCause::InputMethod;
    }
    ctx.output_mut(|o| o.ime = Some(ime));
}

/// An input method's `text` was typed: the change is its own, unless AutoCorrect or anything else
/// made it into something different.
pub(crate) fn written(app: &mut WordApp, text: &str) {
    app.canvas.ime_written = surroundings(app)
        .filter(|(seen, from, to)| from == to && seen.get(..*from).is_some_and(|before| before.ends_with(text)))
        .map(|_| (app.session.sel.clone(), app.session.rev()));
}

/// Delete `before` bytes of the text in front of the selection and `after` behind it, as
/// [`report`] showed it. A count that ends inside a character leaves the character.
pub(crate) fn delete_bytes(app: &mut WordApp, before: usize, after: usize) {
    app.canvas.ime_erased = None;
    let was = app.session.sel.clone();
    crate::objects::enter_text_box(app);
    if app.session.sel != was {
        // The counts were for the text around the box, not for the text in it.
        return;
    }
    let Some((text, from, to)) = surroundings(app) else { return };
    let whole = |chars: &mut dyn Iterator<Item = char>, bytes: usize| {
        let mut left = bytes;
        chars.take_while(|c| left.checked_sub(c.len_utf8()).map(|rest| left = rest).is_some()).count()
    };
    let before = whole(&mut text.get(..from).unwrap_or_default().chars().rev(), before);
    let after = whole(&mut text.get(to..).unwrap_or_default().chars(), after);
    if was.is_collapsed() {
        delete(app, before, after);
        return;
    }
    if before == 0 && after == 0 {
        return;
    }
    // The selection stays: the text that follows replaces it.
    let (start, end) = if was.anchor.off <= was.focus.off { (&was.anchor, &was.focus) } else { (&was.focus, &was.anchor) };
    let (Some((back, _)), Some((_, ahead))) = (around(app, start, before, 0), around(app, end, 0, after)) else { return };
    let typing = app.session.typing_open();
    let length = |app: &WordApp| app.session.doc.para_at(start).map_or(0, |p| p.text.len());
    if !erase(app, start, [ahead, (0, 0)], typing, &was) {
        return;
    }
    let long = length(app);
    if !erase(app, start, [back, (0, 0)], typing || ahead.0 < ahead.1, &was) {
        return;
    }
    let gone = long.saturating_sub(length(app));
    let moved = |p: &Pos| Pos { off: p.off.saturating_sub(gone), ..p.clone() };
    app.session.sel = Selection { anchor: moved(&was.anchor), focus: moved(&was.focus) };
}

/// Erase the byte `ranges` of the caret's paragraph, the later one first, as one undo step (with
/// the one before when `joined`). Nothing changes when a part is refused (locked content).
fn erase(app: &mut WordApp, caret: &Pos, ranges: [(usize, usize); 2], mut joined: bool, was: &Selection) -> bool {
    let whole = app.session.edit_snapshot();
    for (a, b) in ranges {
        if a >= b {
            continue;
        }
        app.session.sel = Selection { anchor: Pos { off: a, ..caret.clone() }, focus: Pos { off: b, ..caret.clone() } };
        if joined {
            app.session.join_next_undo();
        }
        if app.run("text.backspace", json!({})).is_err() {
            app.session.restore(whole);
            app.session.sel = was.clone();
            return false;
        }
        joined = true;
    }
    true
}

/// Delete `before` characters before the caret and `after` after it, inside its paragraph.
pub(crate) fn delete(app: &mut WordApp, before: usize, after: usize) {
    app.canvas.ime_erased = None;
    if before == 0 && after == 0 {
        return;
    }
    if app.session.math.is_some() {
        // What replaces it is one undo step with it.
        let erased = app.run("equation.deleteSurrounding", json!({"before": before, "after": after})).is_ok();
        app.canvas.ime_math_erased = erased.then(|| app.session.undo_depth());
        return;
    }
    crate::objects::enter_text_box(app);
    let was = app.session.sel.clone();
    let caret = was.focus.clone();
    let typing = app.session.typing_open();
    // One character back, or a selection: Backspace, with all it does (lists, AutoCorrect…).
    let plain = !app.session.sel.is_collapsed() || app.session.selected_table_cells().is_some() || (before == 1 && after == 0);
    let caret = if plain { caret } else { counted_from(app, &caret) };
    let Some((back, ahead)) = around(app, &caret, before, after) else { return };
    let start = if back.0 < back.1 { back.0 } else { ahead.0 };
    if plain || (back.0 == back.1 && ahead.0 == ahead.1) {
        // Counts that find nothing stop at the paragraph's ends; only Backspace itself goes on.
        if plain && before > 0 {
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
    // After the caret first: that leaves the offsets before it as they are.
    if !erase(app, &caret, [ahead, back], typing, &was) {
        return;
    }
    remember(app, props);
}

fn remember(app: &mut WordApp, props: doc4me_doc::props::CharProps) {
    let mut props = props.unlinked();
    (props.ins, props.del, props.fmt_change) = (None, None, None);
    app.canvas.ime_erased = Some(Erased { at: app.session.sel.clone(), props, step: (app.session.undo_depth(), app.session.rev()) });
}

/// Type `text`. Right after a deletion it is the replacement: one undo step with it, in the
/// erased text's formatting, and never over what follows (overtype).
pub(crate) fn insert(app: &mut WordApp, text: &str) {
    let erased = app.canvas.ime_erased.take().filter(|e| e.at == app.session.sel && e.step == (app.session.undo_depth(), app.session.rev()));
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

    fn bytes(before_bytes: usize, after_bytes: usize) -> Event {
        Event::Ime(ImeEvent::DeleteSurroundingBytes { before_bytes, after_bytes })
    }

    fn commit(s: &str) -> Event {
        Event::Ime(ImeEvent::Commit(s.into()))
    }

    /// Desktop input methods count in bytes of the text they were shown.
    #[test]
    fn a_deletion_counted_in_bytes_keeps_whole_characters() {
        let mut h = H::new("กขค ab");
        h.run("caret.set", json!({"pos": Pos::body(0, "กขค".len())}));
        h.frame(vec![bytes(6, 0), commit("น")]);
        assert_eq!(h.body(), "กน ab");
        // A count that ends inside a character leaves the character.
        h.frame(vec![bytes(5, 2), commit("")]);
        assert_eq!(h.body(), "กb");
        h.frame(vec![bytes(2, 0), commit("")]);
        assert_eq!(h.body(), "กb");
        h.frame(vec![bytes(usize::MAX, usize::MAX), commit("x")]);
        assert_eq!(h.body(), "x");
        // At a paragraph's start there is nothing to take.
        let mut h = H::new("one\ntwo");
        h.run("caret.set", json!({"pos": Pos::body(1, 0)}));
        h.frame(vec![bytes(4, 0), commit("")]);
        assert_eq!(h.body(), "one\ntwo");
    }

    #[test]
    fn a_byte_deletion_goes_round_the_selection() {
        for (anchor, focus) in [(4, 7), (7, 4)] {
            let mut h = H::new("one two three");
            h.run("select.range", json!({"anchor": Pos::body(0, anchor), "focus": Pos::body(0, focus)}));
            h.frame(vec![bytes(2, 3)]);
            assert_eq!(h.body(), "ontworee");
            assert_eq!((h.0.session.sel.anchor.off, h.0.session.sel.focus.off), (anchor - 2, focus - 2));
            h.frame(vec![commit("X")]);
            assert_eq!(h.body(), "onXree");
        }
    }

    /// What the input method is shown: the paragraph around the caret, never a composition, an
    /// object, deleted text or another paragraph.
    #[test]
    fn the_input_method_sees_the_text_around_the_caret() {
        fn shown(h: &mut H) -> (IMESurroundingText, u64, ImeChangeCause) {
            let ctx = h.1.clone();
            let app = &mut h.0;
            let mut out = None;
            let full = ctx.run_ui(egui::RawInput::default(), |ui| {
                report(app, ui.ctx(), egui::Id::unique("page"), egui::Rect::ZERO);
                out = ui.ctx().output(|o| o.ime.clone());
            });
            full.drop_without_applying_deltas();
            let ime = out.unwrap();
            (ime.surrounding_text, ime.context_generation, ime.change_cause)
        }
        let text = |t: &IMESurroundingText| t.available().map(|p| (p.text.clone(), p.cursor, p.anchor));
        let mut h = H::new("one\nสวัสดี ab\nthree");
        h.run("caret.set", json!({"pos": Pos::body(1, "สวัสดี".len())}));
        let (seen, first, cause) = shown(&mut h);
        assert_eq!(text(&seen), Some(("สวัสดี ab".into(), 18, 18)));
        assert_eq!(cause, ImeChangeCause::Other);
        h.frame(vec![commit("ค่ะ")]);
        let (seen, second, cause) = shown(&mut h);
        assert_eq!(text(&seen), Some(("สวัสดีค่ะ ab".into(), 27, 27)));
        assert_eq!((first, cause), (second, ImeChangeCause::InputMethod), "the same place, changed by the input method");
        h.run("select.range", json!({"anchor": Pos::body(1, 28), "focus": Pos::body(1, 27)}));
        let (seen, _, cause) = shown(&mut h);
        assert_eq!(text(&seen), Some(("สวัสดีค่ะ ab".into(), 27, 28)));
        assert_eq!(cause, ImeChangeCause::Other);
        h.run("select.all", json!({}));
        assert_eq!(text(&shown(&mut h).0), None, "a selection over paragraphs");
        h.run("caret.set", json!({"pos": Pos::body(1, 27)}));
        h.run("insert.equation", json!({"latex": "x"}));
        if h.0.session.math.is_some() {
            let (seen, equation, _) = shown(&mut h);
            assert_eq!(text(&seen), None);
            assert_ne!(equation, second, "an equation is another place");
        }
        // Long paragraphs are shown in part.
        let mut h = H::new(&"ก".repeat(5000));
        h.run("caret.set", json!({"pos": Pos::body(0, 3 * 2500)}));
        let (seen, ..) = shown(&mut h);
        let (t, at, _) = text(&seen).unwrap();
        assert!(t.len() <= 2 * SEEN && at <= SEEN && t.chars().all(|c| c == 'ก'), "{} {at}", t.len());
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
