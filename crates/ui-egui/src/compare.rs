//! View › Window › View Side by Side with another open document: the window's document area holds
//! two panes, each showing its own document with its own scroll position, zoom and selection. The
//! document last clicked is the active one: the ribbon, the keyboard and the status bar act on
//! it, and its pane's title is marked. Synchronous Scrolling moves both panes by the same amount.
//!
//! The active document's view is the window's own ([`WordApp::canvas`]); this keeps the other
//! one's. Drawing the other pane makes its document the session's for that moment
//! ([`doc4me_engine::Session::visit_document`]), so the canvas code draws whichever it is given.

use egui::{Rect, Sense, Ui, UiBuilder, pos2, vec2};
use serde_json::Value;

use crate::canvas::CanvasState;
use crate::documents::display_title;
use crate::{WordApp, canvas};

const BAR: f32 = 6.0;
const HEADER: f32 = 26.0;

/// The document beside the active one, and its view while that one is worked on.
pub(crate) struct Beside {
    pub(crate) doc: u64,
    canvas: CanvasState,
    pub(crate) controls: crate::content_controls::ControlUi,
    pub(crate) forms: crate::form_fields::FormUi,
    /// The active document is in the right-hand pane.
    active_right: bool,
    /// The left pane's share of the width.
    ratio: f32,
    /// Synchronous Scrolling.
    pub(crate) sync: bool,
    /// Each document's scroll offset last frame, and the one just moved along with the other.
    last: Vec<(u64, egui::Vec2)>,
    following: Option<u64>,
}

/// The documents View Side by Side can put beside the active one, in the order they were opened.
pub(crate) fn candidates(app: &WordApp) -> Vec<doc4me_engine::DocInfo> {
    app.session.documents().into_iter().filter(|d| !d.active).collect()
}

/// The document View Side by Side takes when none is named: the one opened before the active one,
/// else the one after.
fn neighbour(app: &WordApp) -> Option<u64> {
    let docs = app.session.documents();
    let at = docs.iter().position(|d| d.active)?;
    at.checked_sub(1).and_then(|i| docs.get(i)).or_else(|| docs.get(at.saturating_add(1))).map(|d| d.id)
}

/// Show open document `doc` beside the active one.
fn start(app: &mut WordApp, doc: u64) {
    if doc == app.session.document_id() || !app.session.is_open(doc) {
        return;
    }
    // A document shows in one place: the pane takes over from a window of its own.
    app.retire_window_of(doc);
    let mut view = CanvasState::default();
    view.want_focus = false;
    view.scroll_to_caret = false;
    view.request_scroll(app.parked_scroll(doc));
    let offset = app.canvas.scroll_offset;
    app.canvas.request_scroll(offset);
    app.canvas.want_focus = true;
    app.beside = Some(Beside {
        doc,
        canvas: view,
        controls: Default::default(),
        forms: Default::default(),
        active_right: false,
        ratio: 0.5,
        sync: true,
        last: Vec::new(),
        following: None,
    });
}

/// Back to one document in the window, the active one.
pub(crate) fn stop(app: &mut WordApp) {
    if let Some(b) = app.beside.take() {
        app.park_scroll(b.doc, b.canvas.scroll_offset);
        let offset = app.canvas.scroll_offset;
        app.canvas.request_scroll(offset);
        app.canvas.want_focus = true;
    }
}

/// View Side by Side or Synchronous Scrolling asked for (see [`crate::windows::request`]): true
/// when it was about two documents, false when it is about the windows on one.
pub(crate) fn request(app: &mut WordApp, req: &Value) -> bool {
    let value = req.get("value").and_then(Value::as_bool);
    match req.get("window").and_then(Value::as_str) {
        Some("sideBySide") => {
            let named = req.get("beside").and_then(Value::as_u64);
            if app.beside.is_some() && named.is_none() {
                if !value.unwrap_or(false) {
                    stop(app);
                }
                return true;
            }
            // Turning it off, or a window on this document was named or is already open.
            if value == Some(false) || req.get("with").is_some_and(|w| !w.is_null()) {
                return false;
            }
            if named.is_none() && (app.windows.side_by_side || !app.windows.others.is_empty()) {
                return false;
            }
            let Some(doc) = named.or_else(|| neighbour(app)) else { return false };
            stop(app);
            start(app, doc);
            true
        }
        Some("syncScroll") => match app.beside.as_mut() {
            Some(b) => {
                b.sync = value.unwrap_or(!b.sync);
                true
            }
            None => false,
        },
        _ => false,
    }
}

impl Beside {
    /// The active document was `from` and is now this pane's: the panes stay where they are and
    /// trade roles. `shown` is the window's canvas, which held `from`'s view.
    pub(crate) fn trade(&mut self, from: u64, shown: &mut CanvasState) {
        std::mem::swap(shown, &mut self.canvas);
        shown.want_focus = true;
        shown.scroll_to_caret = false;
        self.canvas.focused = false;
        self.canvas.want_focus = false;
        self.doc = from;
        self.active_right = !self.active_right;
    }
}

/// Draw the two panes; false when only one document shows (the caller draws it).
pub(crate) fn show(app: &mut WordApp, ui: &mut Ui) -> bool {
    if app.beside.as_ref().is_some_and(|b| !app.session.is_open(b.doc) || b.doc == app.session.document_id()) {
        stop(app);
    }
    let Some((ratio, right)) = app.beside.as_ref().map(|b| (b.ratio.clamp(0.2, 0.8), b.active_right)) else { return false };
    let full = ui.available_rect_before_wrap();
    let left_w = ((full.width() - BAR) * ratio).max(0.0);
    let left = Rect::from_min_size(full.min, vec2(left_w, full.height()));
    let bar = Rect::from_min_size(pos2(left.max.x, full.min.y), vec2(BAR, full.height()));
    let other_side = Rect::from_min_max(pos2(bar.max.x, full.min.y), full.max);
    let page = |r: Rect| Rect::from_min_max(pos2(r.min.x, (r.min.y + HEADER).min(r.max.y)), r.max);

    // A press in the other document's pane makes it the active one before anything is drawn, so
    // the same press already acts there. Not through a dialog or menu lying over it.
    let resting = if right { left } else { other_side };
    let pressed = ui.input(|i| {
        i.events.iter().rev().find_map(|e| match e {
            egui::Event::PointerButton { pos, pressed: true, .. } => Some(*pos),
            _ => None,
        })
    });
    if pressed.is_some_and(|p| page(resting).contains(p) && ui.ctx().layer_id_at(p).is_none_or(|l| l == ui.layer_id()))
        && let Some(doc) = app.beside.as_ref().map(|b| b.doc)
        && let Err(e) = app.show_document(doc)
    {
        app.status(e);
    }
    let Some((other, right)) = app.beside.as_ref().map(|b| (b.doc, b.active_right)) else { return false };
    let active = app.session.document_id();
    let (first, second) = if right { (other, active) } else { (active, other) };

    let mut choose = None;
    let mut dismiss = None;
    // A canvas is called by its side, which stays when the two trade roles in the middle of a press.
    for (doc, rect, name) in [(first, left, canvas::MAIN), (second, other_side, "right_document_canvas")] {
        let head = Rect::from_min_max(rect.min, pos2(rect.max.x, page(rect).min.y));
        match header(app, ui, head, doc, doc == active) {
            Some(Head::Choose) => choose = Some(doc),
            Some(Head::Close) => dismiss = Some(doc),
            None => {}
        }
        let builder = UiBuilder::new().max_rect(page(rect)).id_salt(name);
        if doc == active {
            ui.scope_builder(builder, |ui| crate::windows::active_document(app, ui, name));
        } else {
            draw_other(app, ui, builder, name);
        }
    }

    let resp = ui.interact(bar, ui.id().with("documents_bar"), Sense::click_and_drag()).on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
    let t = crate::theme::Tokens::get(ui.ctx());
    ui.painter().rect_filled(bar, 0.0, if resp.hovered() || resp.dragged() { t.accent } else { t.border });
    if let Some(b) = app.beside.as_mut() {
        if resp.double_clicked() {
            b.ratio = 0.5;
        } else if resp.dragged()
            && let Some(p) = resp.interact_pointer_pos()
            && full.width() > 0.0
        {
            b.ratio = ((p.x - full.min.x) / full.width()).clamp(0.2, 0.8);
        }
    }
    sync(app);
    ui.advance_cursor_after_rect(full);

    if let Some(doc) = dismiss {
        // Closing the active pane leaves the other document in the window. Both stay open.
        if doc == app.session.document_id()
            && let Some(rest) = app.beside.as_ref().map(|b| b.doc)
        {
            choose = Some(rest);
        }
        if let Some(doc) = choose {
            let _ = app.show_document(doc);
        }
        stop(app);
        ui.ctx().request_repaint();
    } else if let Some(doc) = choose {
        let _ = app.show_document(doc);
        ui.ctx().request_repaint();
    }
    true
}

enum Head {
    Choose,
    Close,
}

/// A pane's title: the document's name (clicking it makes the document active) and a button that
/// takes the pane away.
fn header(app: &WordApp, ui: &mut Ui, rect: Rect, doc: u64, active: bool) -> Option<Head> {
    let d = app.session.documents().into_iter().find(|d| d.id == doc)?;
    let name = format!("{}{}", display_title(&d), if d.dirty { " •" } else { "" });
    let t = crate::theme::Tokens::get(ui.ctx());
    ui.painter().rect_filled(rect, 0.0, t.panel);
    if active {
        ui.painter().rect_filled(Rect::from_min_max(pos2(rect.min.x, rect.max.y - 2.0), rect.max), 0.0, t.accent);
    }
    let mut out = None;
    ui.scope_builder(UiBuilder::new().max_rect(rect.shrink2(vec2(6.0, 2.0))).id_salt(("document_title", doc)), |ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let close = ui.add(egui::Button::new("×").frame(false).small());
            close.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, tl!("Close")));
            if close.on_hover_text(tl!("Close")).clicked() {
                out = Some(Head::Close);
            }
            let rest = ui.available_size();
            ui.allocate_ui_with_layout(rest, egui::Layout::left_to_right(egui::Align::Center), |ui| {
                let text = egui::RichText::new(&name);
                let text = if active { text.strong() } else { text };
                if ui.add(egui::Label::new(text).truncate().selectable(false).sense(Sense::click())).clicked() && !active {
                    out = Some(Head::Choose);
                }
            });
        });
    });
    out
}

/// Draw the document that isn't active, with the session on it for as long as that takes.
fn draw_other(app: &mut WordApp, ui: &mut Ui, builder: UiBuilder, name: &str) {
    let Some(mut b) = app.beside.take() else { return };
    let home = app.session.document_id();
    if app.session.visit_document(b.doc).is_err() {
        return;
    }
    let swap = |app: &mut WordApp, b: &mut Beside| {
        std::mem::swap(&mut app.canvas, &mut b.canvas);
        std::mem::swap(&mut app.controls, &mut b.controls);
        std::mem::swap(&mut app.forms, &mut b.forms);
    };
    swap(app, &mut b);
    let shown = std::mem::replace(&mut app.shown_document, b.doc);
    ui.scope_builder(builder, |ui| {
        if app.session.md_source.is_some() {
            crate::md_source::show(app, ui);
        } else {
            canvas::show_as(app, ui, name);
        }
    });
    app.shown_document = shown;
    swap(app, &mut b);
    if let Some(url) = b.canvas.open_url.take() {
        app.canvas.open_url = Some(url);
    }
    // Nothing the pane did closes a document; if it ever does, one document shows.
    if app.session.visit_document(home).is_ok() {
        app.beside = Some(b);
    }
}

/// Synchronous Scrolling: the pane the user scrolls takes the other along by the same amount.
fn sync(app: &mut WordApp) {
    let active = app.session.document_id();
    let main = app.canvas.scroll_offset;
    let Some(b) = app.beside.as_mut() else { return };
    let now = vec![(active, main), (b.doc, b.canvas.scroll_offset)];
    let last = std::mem::replace(&mut b.last, now.clone());
    let following = b.following.take();
    if !b.sync {
        return;
    }
    let moved = now.iter().find_map(|(doc, at)| {
        let was = last.iter().find(|(d, _)| d == doc).map(|(_, o)| *o)?;
        (following != Some(*doc) && (*at - was).length() > 0.5).then_some((*doc, *at - was))
    });
    let Some((source, delta)) = moved else { return };
    if source == active {
        let (to, max) = (b.canvas.scroll_offset + delta, b.canvas.scroll_max);
        b.canvas.request_scroll(to.clamp(egui::Vec2::ZERO, max.max(egui::Vec2::ZERO)));
        b.following = Some(b.doc);
    } else {
        b.following = Some(active);
        let max = app.canvas.scroll_max.max(egui::Vec2::ZERO);
        app.canvas.request_scroll((main + delta).clamp(egui::Vec2::ZERO, max));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Services;
    use doc4me_doc::StoryRef;
    use egui_kittest::kittest::Queryable;
    use serde_json::json;

    fn harness(a: WordApp) -> egui_kittest::Harness<'static, WordApp> {
        egui_kittest::Harness::builder().with_size(vec2(1600.0, 900.0)).build_ui_state(
            |ui, app: &mut WordApp| {
                let ctx = ui.ctx().clone();
                app.logic(&ctx);
                app.ui(ui);
            },
            a,
        )
    }

    /// Two long documents side by side: `(app, first, second)`, the second active.
    fn two() -> (egui_kittest::Harness<'static, WordApp>, u64, u64) {
        let mut a = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::from_text(&"Old line\n".repeat(200))), Services::default());
        let first = a.session.document_id();
        a.run("file.new", json!({})).unwrap();
        a.run("text.insert", json!({"text": "New line\n".repeat(200)})).unwrap();
        a.run("caret.docStart", json!({})).unwrap();
        let second = a.session.document_id();
        a.run("view.sideBySide", json!({})).unwrap();
        let mut h = harness(a);
        h.run_steps(8);
        (h, first, second)
    }

    fn text(a: &WordApp) -> String {
        a.session.doc.plain_text(StoryRef::Body)
    }

    fn with_text(h: &mut egui_kittest::Harness<'static, WordApp>, doc: u64) -> String {
        h.state_mut().session.with_document(doc, |s| s.doc.plain_text(StoryRef::Body)).unwrap()
    }

    fn other_page(h: &egui_kittest::Harness<'static, WordApp>) -> egui::Pos2 {
        h.state().beside.as_ref().and_then(|b| b.canvas.page_rects.first()).unwrap().min + vec2(150.0, 130.0)
    }

    fn click(h: &mut egui_kittest::Harness<'static, WordApp>, p: egui::Pos2) {
        h.event(egui::Event::PointerMoved(p));
        h.run_steps(1);
        for pressed in [true, false] {
            h.event(egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() });
            h.run_steps(1);
        }
        h.run_steps(3);
    }

    /// Both documents are drawn, each in its half; a click in the other one makes it active and
    /// typing goes there, with the undo history of each its own.
    #[test]
    fn two_documents_show_and_the_one_clicked_is_worked_on() {
        let (mut h, first, second) = two();
        assert_eq!(h.state().session.document_id(), second);
        let b = h.state().beside.as_ref().expect("the first document beside it");
        assert_eq!(b.doc, first);
        let (l, r) = (h.state().canvas.canvas_rect.unwrap(), b.canvas.canvas_rect.unwrap());
        assert!(l.max.x <= r.min.x && !b.canvas.page_rects.is_empty() && !h.state().canvas.page_rects.is_empty());

        let p = other_page(&h);
        click(&mut h, p);
        assert_eq!(h.state().session.document_id(), first, "the clicked document is active");
        assert_eq!(h.state().beside.as_ref().map(|b| b.doc), Some(second), "the other stays beside it");
        assert_eq!(h.state().canvas.canvas_rect.unwrap().min.x, r.min.x, "each stays in its half");
        for c in ["a", "b", "c"] {
            h.event(egui::Event::Text(c.into()));
            h.run_steps(2);
        }
        assert!(text(h.state()).contains("abc"), "typing goes into it");
        assert!(!with_text(&mut h, second).contains("abc"));
        h.state_mut().run("edit.undo", json!({})).unwrap();
        assert!(!text(h.state()).contains('a'), "typed letters are one undo step while both are drawn");
        assert!(h.state().session.document_dirty(second), "the other document is as it was");
    }

    /// Scrolling one takes the other along, until Synchronous Scrolling is off.
    #[test]
    fn panes_scroll_together() {
        let (mut h, _, _) = two();
        let offsets = |h: &egui_kittest::Harness<'static, WordApp>| {
            (h.state().canvas.scroll_offset.y, h.state().beside.as_ref().unwrap().canvas.scroll_offset.y)
        };
        let (a, b) = offsets(&h);
        h.state_mut().canvas.request_scroll(vec2(0.0, a + 300.0));
        h.run_steps(4);
        let (a2, b2) = offsets(&h);
        assert!((a2 - a - 300.0).abs() < 2.0 && (b2 - b - 300.0).abs() < 2.0, "{a} {b} → {a2} {b2}");
        h.run_steps(4);
        assert_eq!(offsets(&h), (a2, b2), "they come to rest");
        h.state_mut().run("view.syncScroll", json!({})).unwrap();
        h.state_mut().canvas.request_scroll(vec2(0.0, a2 + 200.0));
        h.run_steps(4);
        assert_eq!(offsets(&h).1, b2);
    }

    /// The command again, a pane's close button, or closing a document leaves one document in the
    /// window; the first two close no document.
    #[test]
    fn one_document_shows_again() {
        let (mut h, first, second) = two();
        h.state_mut().run("view.sideBySide", json!({})).unwrap();
        h.run_steps(3);
        assert!(h.state().beside.is_none());
        assert_eq!((h.state().session.document_id(), h.state().session.documents().len()), (second, 2));

        h.state_mut().run("view.sideBySide", json!({"document": first})).unwrap();
        h.run_steps(3);
        h.query_all_by_label("Close").next().expect("a pane's close button").click();
        h.run_steps(3);
        assert!(h.state().beside.is_none());
        assert_eq!(h.state().session.documents().len(), 2);

        h.state_mut().run("view.sideBySide", json!({"value": true})).unwrap();
        h.run_steps(3);
        let active = h.state().session.document_id();
        h.state_mut().session.close_document(active).unwrap();
        h.run_steps(4);
        assert!(h.state().beside.is_none());
        assert_eq!(h.state().session.documents().len(), 1);
        assert!(!h.state().canvas.page_rects.is_empty());
        assert!(h.state_mut().run("view.sideBySide", json!({"document": 9_999_999})).is_err());
    }

    /// A third document shown with Switch Windows takes the active pane; the other pane stays.
    #[test]
    fn switching_documents_changes_the_active_pane() {
        let (mut h, first, _) = two();
        h.state_mut().run("file.new", json!({})).unwrap();
        h.run_steps(4);
        assert_eq!(h.state().beside.as_ref().map(|b| b.doc), Some(first));
        assert_eq!(text(h.state()).trim(), "");
        // Showing the document that is beside it trades the panes instead of drawing it twice.
        h.state_mut().run("view.switchWindows", json!({"id": first})).unwrap();
        h.run_steps(4);
        assert_eq!(h.state().session.document_id(), first);
        assert!(h.state().beside.as_ref().is_some_and(|b| b.doc != first));
    }
}
