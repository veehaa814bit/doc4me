//! The document's selection as the X11 and Wayland *primary selection*: what a middle click in
//! another program pastes, and what dictionary and lookup tools read, without a Copy.
//!
//! The host gives [`crate::Services::set_primary_text`] on systems that have one. Every window
//! remembers what it offered, so drawing it again, or an edit made in another window, never takes
//! the primary selection back from a program that has put something there since.

use std::time::Duration;

use doc4me_doc::Pos;
use doc4me_engine::cmd::paste::MAX_PASTE_BYTES;

use crate::WordApp;

/// How long a selection rests before it is offered: Shift with an arrow key held down reads the
/// text once, when it stops.
const SETTLE_MS: f64 = 120.0;
/// How long after a failed write the same selection is tried again; each failure doubles it.
const RETRY_MS: f64 = 500.0;
/// The longest such wait.
const RETRY_MAX_MS: f64 = 30_000.0;

/// Which selection, in which state of its document.
#[derive(Clone, Debug, PartialEq)]
struct Chosen {
    document: u64,
    rev: u64,
    ends: (Pos, Pos),
    /// A block selection has other text than a plain one with the same ends.
    column: Option<Vec<(Pos, Pos)>>,
}

/// What a window last offered.
#[derive(Clone, Debug)]
pub(crate) struct Offer {
    chosen: Chosen,
    /// When to write it; `None` once that is done, or there is nothing to write.
    due: Option<f64>,
    failures: i32,
    /// [`WordApp::primary_offers`] at the last failed write: another window's selection since then
    /// is the newer one.
    offers: u64,
    /// The text written last. The same text made bold is not offered again.
    text: Option<String>,
}

/// Offers the selection of the window with the keyboard once the pointer is up and it has settled.
pub(crate) fn share(app: &mut WordApp, ctx: &egui::Context) {
    if app.services.set_primary_text.is_none() {
        return;
    }
    // Forgotten at the press that clears it: the same words selected again are a new selection.
    if app.session.sel.is_collapsed() {
        app.canvas.primary = None;
        return;
    }
    let (now, down, focused) = ctx.input(|i| (i.time * 1000.0, i.pointer.any_down(), i.focused));
    if down {
        return;
    }
    let chosen = Chosen {
        document: app.session.document_id(),
        rev: app.session.rev(),
        ends: app.session.sel.ordered(),
        column: app.session.column_segments().map(<[_]>::to_vec),
    };
    if !focused {
        // An edit in another window can move this selection; it isn't one the user made here.
        if let Some(last) = app.canvas.primary.as_mut() {
            last.chosen = chosen;
        }
        return;
    }
    let mut offer = match app.canvas.primary.take() {
        Some(last) if last.chosen == chosen => last,
        last => Offer { chosen, due: Some(now + SETTLE_MS), failures: 0, offers: app.primary_offers, text: last.and_then(|l| l.text) },
    };
    if let Some(due) = offer.due {
        if offer.failures > 0 && offer.offers != app.primary_offers {
            offer.due = None;
        } else if now < due {
            ctx.request_repaint_after(Duration::from_secs_f64((due - now) / 1000.0));
        } else {
            write(app, ctx, &mut offer, now);
        }
    }
    app.canvas.primary = Some(offer);
}

fn write(app: &mut WordApp, ctx: &egui::Context, offer: &mut Offer, now: f64) {
    let text = app.session.selected_clipboard_text();
    offer.due = None;
    if text.is_empty() || text.len() > MAX_PASTE_BYTES || offer.text.as_deref() == Some(text.as_str()) {
        return;
    }
    if app.services.set_primary_text.as_ref().is_some_and(|set| set(&text)) {
        app.primary_offers += 1;
        offer.failures = 0;
        offer.text = Some(text);
        return;
    }
    let wait = (RETRY_MS * 2f64.powi(offer.failures.min(10))).min(RETRY_MAX_MS);
    offer.failures = offer.failures.saturating_add(1);
    offer.offers = app.primary_offers;
    offer.due = Some(now + wait);
    ctx.request_repaint_after(Duration::from_secs_f64(wait / 1000.0));
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;

    use doc4me_engine::Session;
    use serde_json::json;

    use super::*;

    /// A selection reaches the primary selection once it rests, and once: not again for the same
    /// text made bold, nor when another program has the primary selection since. A write that fails
    /// is tried again later, unless another window's selection came after it.
    #[test]
    fn a_settled_selection_is_offered_once() {
        let taken: Rc<RefCell<Vec<String>>> = Rc::default();
        let works = Rc::new(Cell::new(true));
        let (put, ok) = (taken.clone(), works.clone());
        let services = crate::Services {
            set_primary_text: Some(Box::new(move |text| {
                put.borrow_mut().push(text.to_string());
                ok.get()
            })),
            ..Default::default()
        };
        let mut app = WordApp::new(Session::new(doc4me_doc::Document::from_text("Rivers shape stone")), services);
        let ctx = egui::Context::default();
        let time = Cell::new(0.0);
        let frame = |app: &mut WordApp, seconds: f64, focused: bool, down: bool| {
            time.set(time.get() + seconds);
            let mut input = egui::RawInput { time: Some(time.get()), focused, ..Default::default() };
            let button = |pressed| egui::Event::PointerButton {
                pos: egui::pos2(5.0, 5.0),
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            if down != ctx.input(|i| i.pointer.any_down()) {
                input.events.push(button(down));
            }
            ctx.run_ui(input, |ui| share(app, ui.ctx())).drop_without_applying_deltas();
            taken.borrow().len()
        };
        let select = |app: &mut WordApp, text: &str| drop(app.session.run("select.text", &json!({"text": text})).unwrap());
        assert_eq!(frame(&mut app, 1.0, true, false), 0, "nothing is selected");
        select(&mut app, "Rivers");
        assert_eq!(frame(&mut app, 1.0, true, true), 0, "still dragging");
        assert_eq!(frame(&mut app, 1.0, true, false), 0, "just let go");
        assert_eq!(frame(&mut app, 0.2, true, false), 1);
        assert_eq!(frame(&mut app, 5.0, true, false), 1);
        app.session.run("format.bold", &json!({})).unwrap();
        frame(&mut app, 1.0, true, false);
        assert_eq!(frame(&mut app, 1.0, true, false), 1, "the same words, bold");
        // Behind another window an edit moves it; it is not a new selection there or afterwards.
        app.session.touch();
        frame(&mut app, 1.0, false, false);
        frame(&mut app, 1.0, true, false);
        assert_eq!(frame(&mut app, 1.0, true, false), 1);
        // Selected afresh, the same words are offered again.
        app.session.run("caret.docStart", &json!({})).unwrap();
        frame(&mut app, 1.0, true, false);
        select(&mut app, "Rivers");
        frame(&mut app, 1.0, true, false);
        assert_eq!(frame(&mut app, 1.0, true, false), 2);
        // Failing: tried again after a growing wait.
        works.set(false);
        select(&mut app, "stone");
        frame(&mut app, 1.0, true, false);
        assert_eq!(frame(&mut app, 0.2, true, false), 3);
        assert_eq!(frame(&mut app, 0.2, true, false), 3);
        assert_eq!(frame(&mut app, 0.5, true, false), 4);
        assert_eq!(frame(&mut app, 0.5, true, false), 4);
        works.set(true);
        assert_eq!(frame(&mut app, 0.6, true, false), 5);
        assert_eq!(frame(&mut app, 60.0, true, false), 5);
        works.set(false);
        select(&mut app, "shape");
        frame(&mut app, 1.0, true, false);
        assert_eq!(frame(&mut app, 0.2, true, false), 6);
        app.primary_offers += 1;
        assert_eq!(frame(&mut app, 60.0, true, false), 6, "another window's selection is newer");
        assert_eq!(taken.borrow().as_slice(), ["Rivers", "Rivers", "stone", "stone", "stone", "shape"]);
    }
}
