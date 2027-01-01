//! A window of its own for each document, where the host can open more than one (View › Window ›
//! Arrange All, or New Window on another document). Each is a whole window: title bar, ribbon,
//! panes, page, status bar and dialogs.
//!
//! One window is the active one: its state is what [`WordApp`] holds and its document is the
//! session's, so commands, shortcuts and scripts act there. The others keep theirs in a
//! [`WindowState`]. Drawing one of those trades it with the active window's for the time that
//! takes ([`WordApp::enter`]); a click, a key or the system's focus in it makes it the active one
//! for good. A document shows in at most one of these windows.

use egui::{ViewportCommand, ViewportId};

use crate::WordApp;

macro_rules! window_state {
    ($($(#[$cfg:meta])* $field:ident : $ty:ty),* $(,)?) => {
        /// What a window that isn't the active one keeps of its own.
        #[derive(Default)]
        pub(crate) struct WindowState {
            $($(#[$cfg])* $field: $ty,)*
            tab: String,
            backstage: bool,
            backstage_page: String,
        }

        impl WindowState {
            fn trade(&mut self, other: &mut WindowState) {
                std::mem::swap(self, other);
                self.swap_shared(other);
            }

            /// Trade this state with the active window's.
            fn exchange(&mut self, app: &mut WordApp) {
                $($(#[$cfg])* std::mem::swap(&mut self.$field, &mut app.$field);)*
                std::mem::swap(&mut self.tab, &mut app.ui.tab);
                std::mem::swap(&mut self.backstage, &mut app.ui.backstage);
                std::mem::swap(&mut self.backstage_page, &mut app.ui.backstage_page);
            }
        }
    };
}

/// What a window shares with the other windows on the same document, as fields of `$a` and `$b`.
macro_rules! swap_shared {
    ($a:expr, $b:expr) => {
        std::mem::swap(&mut $a.shown_document, &mut $b.shown_document);
        std::mem::swap(&mut $a.windows, &mut $b.windows);
        std::mem::swap(&mut $a.last_autosave, &mut $b.last_autosave);
        std::mem::swap(&mut $a.dirty_since, &mut $b.dirty_since);
        std::mem::swap(&mut $a.autosave_file, &mut $b.autosave_file);
        std::mem::swap(&mut $a.cloud_target, &mut $b.cloud_target);
        // Answers that arrive between frames come to the document's first window.
        std::mem::swap(&mut $a.awaiting_save, &mut $b.awaiting_save);
        std::mem::swap(&mut $a.change_picture_target, &mut $b.change_picture_target);
        std::mem::swap(&mut $a.recipient_list_pending, &mut $b.recipient_list_pending);
    };
}

impl WindowState {
    /// The state of a new window on the document shown.
    pub(crate) fn for_new_view() -> WindowState {
        WindowState { tab: "Home".into(), ..Default::default() }
    }

    fn swap_shared(&mut self, other: &mut WindowState) {
        swap_shared!(self, other);
    }

    /// Trade this state with the one shown, for another window on the same document: all but what
    /// belongs to the document.
    pub(crate) fn exchange_view(&mut self, app: &mut WordApp) {
        self.exchange(app);
        swap_shared!(self, app);
    }
}

window_state! {
    shown_document: u64,
    canvas: crate::canvas::CanvasState,
    windows: crate::windows::Windows,
    beside: Option<crate::compare::Beside>,
    controls: crate::content_controls::ControlUi,
    forms: crate::form_fields::FormUi,
    dialog: Option<crate::dialogs::Dialog>,
    colors: Option<crate::colors::ColorsDialog>,
    restrict: crate::dialogs_review::RestrictPane,
    lists_pane: crate::lists_pane::ListsPane,
    selection_pane: bool,
    status_msg: Option<(String, f64)>,
    export_error: String,
    page_error: String,
    change_picture_target: Option<String>,
    style_scratch: Option<crate::style_format::StyleScratch>,
    recipient_list_pending: bool,
    header_source: Option<String>,
    dialog_pick: Option<String>,
    nav_search: crate::panes::NavSearch,
    nav_tree: crate::nav_tree::NavTree,
    keytip_rects: Vec<(egui::Rect, String)>,
    keytip_menu_at: Option<egui::Pos2>,
    font_notice: Option<String>,
    sent_title: String,
    sent_full_screen: bool,
    seen_full_screen: Option<bool>,
    word_count: (u64, usize),
    char_count: (Option<(u64, bool, crate::ui_commands::StatusCount)>, usize),
    ribbon_dropped: bool,
    missing_fonts: crate::chrome::MissingFontsMemo,
    last_autosave: f64,
    dirty_since: Option<f64>,
    equation_prev_tab: Option<String>,
    outline_prev_tab: Option<String>,
    smart_art_item: Option<usize>,
    smart_art_typing: Option<usize>,
    autosave_file: crate::documents::AutoSaveFile,
    cloud_target: Option<crate::cloud_drive::CloudFile>,
    awaiting_save: Option<crate::AwaitingSave>,
    info_editing: Option<(&'static str, u64)>,
}

struct Window {
    /// 0 is the app's first window, which can't be closed on its own.
    id: u64,
    /// The system said it had the keyboard, last frame.
    focused: bool,
    state: WindowState,
}

/// The windows besides the active one.
#[derive(Default)]
pub(crate) struct DocWindows {
    /// The active window's id.
    active: u64,
    active_focused: bool,
    others: Vec<Window>,
    opened: u64,
    /// By window id: the window it was opened from, and where it opened, once it was drawn.
    places: Vec<(u64, u64, Option<crate::windows::Placement>)>,
    /// Bring this window to the front once the windows are drawn.
    focus: Option<u64>,
    /// Arrange All waits for the windows it opened to be drawn.
    arrange: bool,
    /// A window that isn't the active one is being drawn.
    pub(crate) visiting: bool,
}

fn viewport(id: u64) -> ViewportId {
    if id == 0 { ViewportId::ROOT } else { ViewportId::from_hash_of(("doc4me-document-window", id)) }
}

impl DocWindows {
    /// Whether documents have windows of their own.
    pub(crate) fn any(&self) -> bool {
        !self.others.is_empty() || self.active != 0
    }

    /// The viewport of the window being drawn, or of the active one between frames.
    pub(crate) fn viewport(&self) -> ViewportId {
        viewport(self.active)
    }

    fn showing(&self, doc: u64) -> Option<u64> {
        self.others.iter().find(|w| w.state.shown_document == doc).map(|w| w.id)
    }

    /// Each window's id and document, the first window first.
    fn list(&self, active_document: u64) -> Vec<(u64, u64)> {
        let mut all: Vec<(u64, u64)> = self.others.iter().map(|w| (w.id, w.state.shown_document)).collect();
        all.push((self.active, active_document));
        all.sort_unstable();
        all
    }
}

/// Whether the host opens real windows. Inside a page or another window the panes of
/// [`crate::compare`] show two documents instead.
pub(crate) fn supported(app: &WordApp) -> bool {
    app.services.download.is_none() && app.ctx.as_ref().is_some_and(|c| !c.embed_viewports())
}

impl WordApp {
    /// The active document window's id.
    pub(crate) fn active_window(&self) -> u64 {
        self.doc_windows.active
    }

    /// The viewport of document window `id`, when there is one.
    pub(crate) fn window_viewport(&self, id: u64) -> Option<ViewportId> {
        self.doc_windows.list(self.shown_document).iter().any(|(w, _)| *w == id).then(|| viewport(id))
    }

    /// Window `id` was left for another while one of its document's other windows was being
    /// drawn: give it back its first window's state.
    pub(crate) fn restore_left_window(&mut self, id: u64, state: &mut WindowState) {
        if let Some(w) = self.doc_windows.others.iter_mut().find(|w| w.id == id) {
            state.trade(&mut w.state);
        }
    }

    /// The windows on document `doc`, wherever they are kept while another is shown.
    pub(crate) fn windows_on(&mut self, doc: u64) -> Option<&mut crate::windows::Windows> {
        if self.shown_document == doc {
            return Some(&mut self.windows);
        }
        if let Some(at) = self.doc_windows.others.iter().position(|w| w.state.shown_document == doc) {
            return self.doc_windows.others.get_mut(at).map(|w| &mut w.state.windows);
        }
        self.parked_windows(doc)
    }

    /// The document windows for `ui.windows`: `{"document", "active"}` each, the first one first.
    pub(crate) fn document_windows(&self) -> Vec<serde_json::Value> {
        let active = self.doc_windows.active;
        self.doc_windows
            .list(self.shown_document)
            .into_iter()
            .map(|(id, doc)| serde_json::json!({"window": id, "document": doc, "active": id == active}))
            .collect()
    }

    /// Give open document `doc` a window of its own and make it the active one. False when the
    /// host can't open one.
    pub(crate) fn open_document_window(&mut self, doc: u64) -> bool {
        if !supported(self) || !self.session.is_open(doc) {
            return false;
        }
        if doc == self.shown_document || self.doc_windows.showing(doc).is_some() {
            self.show_document_window(doc);
            return true;
        }
        if self.beside.as_ref().is_some_and(|b| b.doc == doc) {
            crate::compare::stop(self);
        }
        let mut state = WindowState { shown_document: doc, tab: "home".into(), ..Default::default() };
        state.canvas.scale = self.canvas.scale;
        self.unpark(doc, &mut state.canvas, &mut state.windows, &mut state.autosave_file, &mut state.cloud_target);
        self.doc_windows.opened = self.doc_windows.opened.saturating_add(1);
        let id = self.doc_windows.opened;
        self.doc_windows.places.push((id, self.doc_windows.active, None));
        self.doc_windows.others.push(Window { id, focused: false, state });
        self.activate_window(id);
        self.doc_windows.focus = Some(id);
        true
    }

    /// If `doc` shows in another window, make that window the active one and bring it to the front.
    pub(crate) fn show_document_window(&mut self, doc: u64) -> bool {
        let Some(id) = self.doc_windows.showing(doc) else { return false };
        self.activate_window(id);
        self.doc_windows.focus = Some(id);
        true
    }

    /// Give up `doc`'s own window, keeping the document open: it shows in the active one next.
    pub(crate) fn retire_window_of(&mut self, doc: u64) {
        let Some(at) = self.doc_windows.others.iter().position(|w| w.state.shown_document == doc) else { return };
        let gone = self.doc_windows.others.swap_remove(at);
        let s = gone.state;
        if self.session.is_open(doc) {
            self.park(doc, &s.canvas, s.windows, s.autosave_file, s.cloud_target);
        }
        self.take_over(gone.id);
    }

    /// Window `gone` shows nothing any more. The first window can't go: the active one moves there.
    fn take_over(&mut self, gone: u64) {
        if gone == 0 {
            self.doc_windows.active = 0;
            self.sent_title.clear();
            self.canvas.want_focus = true;
            self.doc_windows.focus = Some(0);
        }
    }

    /// Trade the active window for window `id`, no more: for the time it takes to draw it.
    fn enter(&mut self, id: u64) -> bool {
        let Some(at) = self.doc_windows.others.iter().position(|w| w.id == id) else { return false };
        let mut w = self.doc_windows.others.swap_remove(at);
        if self.session.visit_document(w.state.shown_document).is_err() {
            self.take_over(w.id);
            return false;
        }
        w.state.exchange(self);
        std::mem::swap(&mut w.id, &mut self.doc_windows.active);
        std::mem::swap(&mut w.focused, &mut self.doc_windows.active_focused);
        self.doc_windows.others.push(w);
        true
    }

    /// Make window `id` the active one.
    fn activate_window(&mut self, id: u64) {
        if id == self.doc_windows.active {
            return;
        }
        self.save_before_leaving(self.shown_document);
        // Speech goes into the document it was started in.
        crate::dictate::stop(self);
        self.dictation = None;
        self.read_aloud_at = None;
        self.canvas.focused = false;
        if self.enter(id) {
            // A switch by command gave the document the view of the window it came from.
            let v = &mut self.session.view;
            v.full_screen = self.sent_full_screen && !(v.focus_mode || v.full_screen_view);
            self.canvas.want_focus = true;
            self.canvas.scroll_to_caret = false;
        }
    }

    /// The session switched from the document shown to `to`. When that one has a window, it
    /// becomes the active one; the window left closes if its document did. While documents have
    /// windows of their own, one that has none gets one.
    pub(crate) fn follow_to_window(&mut self, to: u64) -> bool {
        let from = self.shown_document;
        let paired = self.beside.as_ref().is_some_and(|b| b.doc == to);
        let new = self.doc_windows.any() && !paired && self.session.is_open(from) && !self.has_window(to);
        if !(if new { self.open_document_window(to) } else { self.show_document_window(to) }) {
            return false;
        }
        if !self.session.is_open(from) {
            self.retire_window_of(from);
        }
        true
    }

    /// Do `f` in the window showing `doc`, going back unless `f` left a question there.
    pub(crate) fn in_window_of(&mut self, doc: u64, f: impl FnOnce(&mut WordApp)) {
        let home = self.doc_windows.active;
        if let Some(id) = self.doc_windows.showing(doc).filter(|id| self.enter(*id)) {
            f(self);
            if self.dialog.is_some() {
                self.doc_windows.focus = Some(id);
            } else if self.doc_windows.active == id {
                self.enter(home);
            }
        }
    }

    /// Do `f` in the window showing `doc`, if there is one, and go back: what it opens waits there.
    pub(crate) fn beside_in_window_of(&mut self, doc: u64, f: impl FnOnce(&mut WordApp)) {
        let home = self.doc_windows.active;
        if let Some(id) = self.doc_windows.showing(doc).filter(|id| self.enter(*id)) {
            f(self);
            if self.doc_windows.active == id {
                self.enter(home);
            }
        }
    }

    pub(crate) fn has_window(&self, doc: u64) -> bool {
        self.doc_windows.showing(doc).is_some()
    }

    /// View › Window › Arrange All with several documents: a window for each, side by side on the
    /// screen. False when it is about the windows on one document.
    pub(crate) fn arrange_documents(&mut self) -> bool {
        let docs: Vec<u64> = self.session.documents().iter().map(|d| d.id).collect();
        if docs.len() < 2 || !supported(self) {
            return false;
        }
        crate::compare::stop(self);
        let shown = self.shown_document;
        for doc in docs {
            if doc != shown {
                self.open_document_window(doc);
            }
        }
        self.show_document_window(shown);
        self.doc_windows.arrange = true;
        true
    }

    /// Switch to the document window after (or before) the active one.
    pub(crate) fn cycle_document_window(&mut self, back: bool) -> bool {
        let all = self.doc_windows.list(self.shown_document);
        let Some(at) = all.iter().position(|(id, _)| *id == self.doc_windows.active).filter(|_| all.len() > 1) else { return false };
        let to = if back { at.checked_sub(1).unwrap_or(all.len().saturating_sub(1)) } else { (at + 1) % all.len() };
        all.get(to).is_some_and(|(_, doc)| self.show_document_window(*doc))
    }

    /// The first window's close button with other windows open: its document closes (asking about
    /// changes), or stays in its other windows, and another window moves there. True when that is
    /// under way.
    pub(crate) fn close_first_window(&mut self) -> bool {
        if self.quit_requested || (self.doc_windows.others.is_empty() && !crate::windows::others_show_it(self)) {
            return false;
        }
        self.activate_window(0);
        self.close_active_window();
        true
    }

    fn close_active_window(&mut self) {
        if self.dialog.is_none()
            && let Err(e) = self.run("file.close", serde_json::json!({}))
        {
            self.status(e);
        }
    }

    /// Draw every window: the first in `ui`, the others each in a viewport.
    pub(crate) fn draw_windows(&mut self, ui: &mut egui::Ui) {
        self.close_empty_windows();
        if !self.doc_windows.any() {
            self.doc_windows.focus = None;
            self.doc_windows.arrange = false;
            return self.draw(ui);
        }
        let ctx = ui.ctx().clone();
        self.draw_window(0, ui);
        for (id, _) in self.doc_windows.list(self.shown_document) {
            // One drawn before may have closed or moved this one.
            if id == 0 || !self.doc_windows.list(self.shown_document).iter().any(|(w, _)| *w == id) {
                continue;
            }
            let place = self.window_place(&ctx, id);
            let builder = place.builder().with_min_inner_size([480.0, 320.0]);
            ctx.show_viewport_immediate(viewport(id), builder, |ui, _| self.draw_window(id, ui));
        }
        self.close_empty_windows();
        if std::mem::take(&mut self.doc_windows.arrange) {
            let windows = self.doc_windows.list(self.shown_document).into_iter().map(|(id, _)| viewport(id)).collect();
            crate::windows::tile(&ctx, windows);
        }
        if let Some(id) = self.doc_windows.focus.take() {
            ctx.send_viewport_cmd_to(viewport(id), ViewportCommand::Focus);
            ctx.request_repaint();
        }
    }

    /// Where window `id` opens: beside the one it was opened from.
    fn window_place(&mut self, ctx: &egui::Context, id: u64) -> crate::windows::Placement {
        let places = &self.doc_windows.places;
        if let Some(place) = places.iter().find(|p| p.0 == id).and_then(|p| p.2) {
            return place;
        }
        let first = places.iter().find(|p| p.0 == id).map(|p| p.1);
        let before = places.iter().rev().map(|p| p.0).filter(|n| *n < id).chain([0]);
        let from: Vec<_> = first.into_iter().chain(before).map(|n| (viewport(n), places.iter().find(|p| p.0 == n).and_then(|p| p.2))).collect();
        let place = crate::windows::Placement::beside(ctx, &from, egui::vec2(1200.0, 800.0));
        if let Some(p) = self.doc_windows.places.iter_mut().find(|p| p.0 == id) {
            p.2 = Some(place);
        }
        place
    }

    /// Documents can close without their window's help (a script, a macro).
    fn close_empty_windows(&mut self) {
        while let Some(doc) = self.doc_windows.others.iter().map(|w| w.state.shown_document).find(|d| !self.session.is_open(*d)) {
            self.retire_window_of(doc);
        }
        let open = self.doc_windows.list(self.shown_document);
        self.doc_windows.places.retain(|p| open.iter().any(|(id, _)| *id == p.0));
    }

    fn draw_window(&mut self, id: u64, ui: &mut egui::Ui) {
        let (focused, input, closing) = ui.ctx().input(|i| {
            let input = i.events.iter().any(|e| {
                matches!(e, egui::Event::PointerButton { pressed: true, .. } | egui::Event::Key { pressed: true, .. } | egui::Event::Text(_))
            });
            (i.viewport().focused == Some(true), input, i.viewport().close_requested())
        });
        if id == self.doc_windows.active {
            self.doc_windows.active_focused = focused;
        } else {
            let Some(w) = self.doc_windows.others.iter_mut().find(|w| w.id == id) else { return };
            // Focus counts when it arrives: a window switched to by command is active before the
            // system has moved the keyboard there.
            let arrived = focused && !std::mem::replace(&mut w.focused, focused);
            if arrived || input || closing {
                self.activate_window(id);
            }
        }
        if id == self.doc_windows.active {
            if closing && id != 0 {
                self.close_active_window();
            }
            // Closing moved the first window's place here.
            if id == self.doc_windows.active {
                self.draw(ui);
            }
            return;
        }
        let home = self.doc_windows.active;
        if !self.enter(id) {
            return;
        }
        self.canvas.want_focus = false;
        self.doc_windows.visiting = true;
        self.draw(ui);
        self.doc_windows.visiting = false;
        if self.doc_windows.active == id {
            self.enter(home);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Services, dialogs::Dialog};
    use doc4me_doc::StoryRef;
    use serde_json::json;
    use std::cell::RefCell;
    use std::collections::HashMap;

    thread_local! {
        /// What each viewport besides the first gets next, and those drawn this frame.
        static INPUT: RefCell<HashMap<ViewportId, (Vec<egui::Event>, egui::ViewportInfo)>> = RefCell::default();
        static DRAWN: RefCell<Vec<ViewportId>> = RefCell::default();
    }

    /// A desktop with real windows: each viewport is laid out with input of its own.
    struct Desktop {
        ctx: egui::Context,
        app: WordApp,
        time: f64,
    }

    impl Desktop {
        fn new(app: WordApp) -> Desktop {
            let ctx = egui::Context::default();
            ctx.set_embed_viewports(false);
            egui::Context::set_immediate_viewport_renderer(|ctx, mut v| {
                let id = v.ids.this;
                DRAWN.with(|d| d.borrow_mut().push(id));
                let (events, info) = INPUT.with(|i| i.borrow_mut().remove(&id)).unwrap_or_default();
                let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200.0, 800.0));
                let mut raw = egui::RawInput { viewport_id: id, screen_rect: Some(screen), events, focused: true, ..Default::default() };
                raw.viewports.insert(ViewportId::ROOT, Default::default());
                raw.viewports.insert(id, info);
                ctx.run_ui(raw, |ui| (v.viewport_ui_cb)(ui)).textures_delta.clear();
            });
            let mut d = Desktop { ctx, app, time: 0.0 };
            d.frames(4);
            d
        }

        fn frame(&mut self, events: Vec<egui::Event>) {
            DRAWN.with(|d| d.borrow_mut().clear());
            self.time += 0.1;
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200.0, 800.0));
            let mut raw = egui::RawInput { screen_rect: Some(screen), time: Some(self.time), events, ..Default::default() };
            let app = &mut self.app;
            app.raw_input_hook(&mut raw);
            let mut out = self.ctx.clone().run_ui(raw, |ui| {
                let ctx = ui.ctx().clone();
                app.logic(&ctx);
                app.ui(ui);
            });
            out.textures_delta.clear();
        }

        fn frames(&mut self, n: usize) {
            for _ in 0..n {
                self.frame(Vec::new());
            }
        }

        fn send(&mut self, id: u64, events: Vec<egui::Event>, close: bool) {
            let mut info = egui::ViewportInfo::default();
            if close {
                info.events.push(egui::ViewportEvent::Close);
            }
            INPUT.with(|i| i.borrow_mut().insert(viewport(id), (events, info)));
            self.frames(1);
        }

        fn drawn(&self) -> usize {
            DRAWN.with(|d| d.borrow().len())
        }

        fn windows(&self) -> Vec<(u64, u64)> {
            self.app.doc_windows.list(self.app.shown_document)
        }
    }

    fn click(at: egui::Pos2) -> Vec<egui::Event> {
        let button = |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
        vec![egui::Event::PointerMoved(at), button(true), button(false)]
    }

    /// A new window opens a little below and beside the one it was opened from, as large as that
    /// one, back at the screen's edge where it would leave it, and maximized if that one is. It
    /// keeps the place it got: another one would move the window under the user's hands.
    #[test]
    fn a_new_window_opens_beside_the_one_before() {
        use crate::windows::Placement;
        let rect = |x, y, w, h| Some(egui::Rect::from_min_size(egui::pos2(x, y), egui::vec2(w, h)));
        let info = |outer, inner| egui::ViewportInfo {
            outer_rect: outer,
            inner_rect: inner,
            monitor_size: Some(egui::vec2(1600.0, 1000.0)),
            maximized: Some(false),
            ..Default::default()
        };
        let ctx = egui::Context::default();
        let root = ViewportId::ROOT;
        let default = egui::vec2(1200.0, 800.0);
        let place = |i: egui::ViewportInfo, given: Option<Placement>| {
            let mut raw = egui::RawInput::default();
            raw.viewports.insert(root, i);
            let mut p = None;
            ctx.run_ui(raw, |_| p = Some(Placement::beside(&ctx, &[(viewport(7), None), (root, given)], default))).textures_delta.clear();
            p.unwrap()
        };
        let at = |p: Placement| (p.builder().position, p.builder().inner_size.unwrap(), p.builder().maximized);
        let plain = place(info(rect(100.0, 50.0, 916.0, 638.0), rect(108.0, 80.0, 900.0, 600.0)), None);
        assert_eq!(at(plain), (Some(egui::pos2(126.0, 76.0)), egui::vec2(900.0, 600.0), None));
        let low = place(info(rect(100.0, 350.0, 916.0, 638.0), rect(108.0, 380.0, 900.0, 600.0)), None);
        assert_eq!(at(low).0, Some(egui::pos2(126.0, 0.0)), "only the axis that would leave the screen starts over");
        let right = place(info(rect(680.0, 50.0, 916.0, 638.0), rect(688.0, 80.0, 900.0, 600.0)), None);
        assert_eq!(at(right).0, Some(egui::pos2(0.0, 76.0)));
        let second = place(info(rect(1700.0, 50.0, 916.0, 638.0), rect(1708.0, 80.0, 900.0, 600.0)), None);
        assert_eq!(at(second).0, Some(egui::pos2(1726.0, 76.0)), "it stays on another screen");
        let mut large = info(rect(0.0, 0.0, 1600.0, 1000.0), rect(0.0, 30.0, 1600.0, 970.0));
        large.maximized = Some(true);
        assert_eq!(at(place(large, None)), (Some(egui::pos2(26.0, 26.0)), default, Some(true)));
        // Wayland says nothing about places, but knows a maximized window.
        let unknown = egui::ViewportInfo { maximized: Some(true), ..Default::default() };
        assert_eq!(at(place(unknown, None)), (None, default, Some(true)));
        for (outer, inner) in [
            (rect(50.0, 70.0, 0.0, 0.0), rect(50.0, 70.0, 800.0, 600.0)),
            (rect(50.0, 70.0, 800.0, 600.0), rect(50.0, 70.0, f32::INFINITY, 600.0)),
            (rect(f32::NAN, 70.0, 800.0, 600.0), rect(50.0, 70.0, 800.0, 600.0)),
        ] {
            assert_eq!(at(place(info(outer, inner), None)), (None, default, None));
        }
        // One opened in the same frame hasn't been shown yet: the place it was given counts.
        assert_eq!(at(place(Default::default(), Some(plain))).0, Some(egui::pos2(152.0, 102.0)));

        let (mut d, ids) = three();
        let places = d.app.doc_windows.places.clone();
        assert_eq!(places.len(), 2);
        assert!(places.iter().all(|p| p.2.is_some()), "{places:?}");
        d.frames(3);
        assert_eq!(d.app.doc_windows.places, places);
        d.app.run("file.closeDocument", json!({"id": ids[2], "force": true})).unwrap();
        d.frames(2);
        assert_eq!(d.windows().len(), 2);
        assert_eq!(d.app.doc_windows.places.len(), 1);
    }

    /// Documents "One", "Two" and "Three", the last one active, each in its window.
    fn three() -> (Desktop, [u64; 3]) {
        let mut a = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::from_text("One")), Services::default());
        a.autosave = false;
        let mut ids = [a.session.document_id(), 0, 0];
        for (i, name) in [(1, "Two"), (2, "Three")] {
            a.run("file.new", json!({})).unwrap();
            a.run("text.insert", json!({"text": name})).unwrap();
            ids[i] = a.session.document_id();
        }
        let mut d = Desktop::new(a);
        d.app.run("view.arrangeAll", json!({})).unwrap();
        d.frames(3);
        (d, ids)
    }

    fn text(a: &WordApp) -> String {
        a.session.doc.plain_text(StoryRef::Body).trim().to_string()
    }

    /// Arrange All gives each document a window, each with an interface and a page of its own.
    #[test]
    fn arrange_all_opens_a_window_for_each_document() {
        let (d, [one, two, three]) = three();
        let mut docs: Vec<u64> = d.windows().iter().map(|(_, doc)| *doc).collect();
        docs.sort_unstable();
        assert_eq!(docs, [one, two, three]);
        assert_eq!(d.drawn(), 2, "besides the first window");
        assert_eq!(d.app.session.document_id(), three, "the active document is the one it was");
        assert!(!d.app.canvas.page_rects.is_empty());
        assert!(d.app.doc_windows.others.iter().all(|w| !w.state.canvas.page_rects.is_empty()), "every window drew its page");
    }

    /// A click in a window makes it the active one, and what is typed goes into its document.
    #[test]
    fn a_click_makes_a_window_active() {
        let (mut d, [one, ..]) = three();
        let id = d.windows().iter().find(|(_, doc)| *doc == one).map(|(id, _)| *id).unwrap();
        assert_ne!(id, 0, "the first window kept the document it showed");
        let page = d.app.doc_windows.others.iter().find(|w| w.id == id).and_then(|w| w.state.canvas.page_rects.first().copied()).unwrap();
        d.send(id, click(page.min + egui::vec2(200.0, 110.0)), false);
        assert_eq!(d.app.session.document_id(), one);
        assert_eq!(d.app.doc_windows.active, id);
        d.send(id, vec![egui::Event::Text("!".into())], false);
        d.frames(2);
        assert!(text(&d.app).contains('!'), "{:?}", text(&d.app));
        // The ribbon tab of one window isn't the other's.
        d.app.ui.tab = "View".into();
        d.app.run("view.nextWindow", json!({})).unwrap();
        d.frames(2);
        assert_ne!(d.app.session.document_id(), one, "Ctrl+F6 goes to the next window");
        assert_ne!(d.app.ui.tab, "View");
    }

    /// The control channel's input and controls are the active window's, whichever it is.
    #[test]
    fn control_input_goes_to_the_active_window() {
        let (mut d, [_, two, _]) = three();
        let (tx, rx) = std::sync::mpsc::channel();
        d.app.control_rx = Some(rx);
        d.app.run("view.switchWindows", json!({"id": two})).unwrap();
        d.frames(3);
        assert_ne!(d.app.doc_windows.active, 0);
        let ask = |d: &mut Desktop, method: &str, params: serde_json::Value| {
            let (req, reply) = crate::ControlRequest::new(method, params);
            tx.send(req).unwrap();
            for _ in 0..80 {
                d.frames(1);
                if let Ok(v) = reply.try_recv() {
                    return v;
                }
            }
            panic!("no reply to {method}");
        };
        let r = ask(&mut d, "ui.click", json!({"label": "Italic"}));
        assert_eq!(r["ok"], true, "{r}");
        assert_eq!(d.app.session.document_id(), two);
        assert_eq!(d.app.session.run("format.state", &json!({})).unwrap()["italic"], true, "in the second window's ribbon");
        d.app.canvas.want_focus = true;
        d.frames(2);
        let r = ask(&mut d, "ui.type", json!({"text": " typed"}));
        assert_eq!(r["ok"], true, "{r}");
        assert_eq!(text(&d.app), "Two typed");
        let r = ask(&mut d, "ui.screenshot", json!({}));
        assert!(r["error"].as_str().is_some_and(|e| e.contains("first document window")), "{r}");
        let r = ask(&mut d, "ui.closeWindow", json!({"window": 0}));
        assert_eq!(r["result"]["requested"], true, "{r}");
    }

    /// The close button of a window closes its document, asking about changes; the first window's
    /// does the same and another document moves there.
    #[test]
    fn closing_a_window_closes_its_document() {
        let (mut d, [one, two, three]) = three();
        let id = d.windows().iter().find(|(_, doc)| *doc == two).map(|(id, _)| *id).unwrap();
        d.send(id, Vec::new(), true);
        assert!(matches!(d.app.dialog, Some(Dialog::SaveChanges { document, .. }) if document == two), "it has text: asked in its window");
        assert_eq!(d.app.doc_windows.active, id);
        d.app.dialog = None;
        d.app.session.dirty = false;
        d.send(id, Vec::new(), true);
        d.frames(2);
        assert!(!d.app.session.is_open(two));
        assert_eq!(d.windows().len(), 2);
        // The first window.
        d.app.session.run("view.switchWindows", &json!({"id": three})).unwrap();
        d.app.session.dirty = false;
        d.frames(1);
        assert!(!d.app.close_requested(), "the app stays: another window is open");
        d.frames(2);
        assert!(!d.app.session.is_open(three));
        assert_eq!(d.windows(), [(0, one)], "the last document is in the first window");
        assert_eq!(d.drawn(), 0);
        assert!(d.app.close_requested(), "with one window left, closing it quits");
    }

    /// Switch Windows goes to the document's own window; a document opened while they are in use
    /// gets one, and one that closes takes its window with it.
    #[test]
    fn windows_follow_the_documents() {
        let (mut d, [one, two, _]) = three();
        d.app.run("view.switchWindows", json!({"id": one})).unwrap();
        d.frames(2);
        assert_eq!((d.app.session.document_id(), d.windows().len()), (one, 3));
        d.app.run("file.new", json!({})).unwrap();
        d.frames(2);
        assert_eq!(d.windows().len(), 4);
        assert_eq!(d.drawn(), 3);
        d.app.session.close_document(two).unwrap();
        d.frames(2);
        assert_eq!(d.windows().len(), 3);
        // View Side by Side brings one into this window; its own goes.
        d.app.run("view.sideBySide", json!({"document": one})).unwrap();
        d.frames(2);
        assert_eq!(d.app.beside.as_ref().map(|b| b.doc), Some(one));
        assert_eq!(d.windows().len(), 2);
        d.app.run("view.sideBySide", json!({})).unwrap();
        d.app.run("view.newWindow", json!({"document": one})).unwrap();
        d.frames(2);
        assert_eq!((d.windows().len(), d.app.session.document_id()), (3, one));
    }

    fn view_id(d: &Desktop, n: u32) -> ViewportId {
        ViewportId::from_hash_of(("doc4me-window", d.app.shown_document, n))
    }

    fn send_view(d: &mut Desktop, n: u32, events: Vec<egui::Event>, close: bool) {
        let mut info = egui::ViewportInfo::default();
        if close {
            info.events.push(egui::ViewportEvent::Close);
        }
        let id = view_id(d, n);
        INPUT.with(|i| i.borrow_mut().insert(id, (events, info)));
        d.frames(1);
    }

    fn body(d: &Desktop) -> String {
        d.app.session.doc.plain_text(StoryRef::Body)
    }

    fn ctrl(key: egui::Key) -> Vec<egui::Event> {
        let modifiers = egui::Modifiers { ctrl: true, command: true, ..Default::default() };
        vec![egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers }]
    }

    /// New Window opens a whole window with its own caret, zoom and dialogs on the same document;
    /// typing and Undo reach the document from either.
    #[test]
    fn a_new_window_has_a_view_of_its_own() {
        let mut d = Desktop::new(WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::from_text("One")), Services::default()));
        d.app.run("caret.docEnd", json!({})).unwrap();
        d.app.run("view.newWindow", json!({})).unwrap();
        d.frames(3);
        assert!(d.app.sent_title.starts_with(&format!("{}:1", d.app.title_stem())), "{}", d.app.sent_title);
        d.app.run("caret.docStart", json!({})).unwrap();
        d.app.run("view.zoom", json!({"value": 150})).unwrap();
        d.frames(1);
        // The caret of window 2 stayed at the end.
        send_view(&mut d, 2, vec![egui::Event::Text("!".into())], false);
        assert_eq!(body(&d), "One!");
        assert_eq!(d.app.session.sel.focus.off, 0, "this window's caret stays");
        assert_eq!(d.app.view_window, None);
        d.app.run("text.insert", json!({"text": "Big "})).unwrap();
        d.frames(1);
        assert_eq!(body(&d), "Big One!");
        send_view(&mut d, 2, ctrl(egui::Key::Z), false);
        assert_eq!(body(&d), "One!", "Undo is the document's");
        // A command's dialog opens in the window it was given in.
        send_view(&mut d, 2, ctrl(egui::Key::H), false);
        assert!(d.app.dialog.is_none(), "not in the first window");
        assert!((d.app.session.view.zoom - 1.5).abs() < 0.01 || (d.app.session.view.zoom - 150.0).abs() < 0.01, "{}", d.app.session.view.zoom);
        // Closing it leaves the document open.
        send_view(&mut d, 2, Vec::new(), true);
        d.frames(1);
        assert!(d.app.windows.others.is_empty());
        assert_eq!((body(&d).as_str(), d.app.dialog.is_none()), ("One!", true));
    }

    /// Close in a second window closes just that; another document opened from it leaves both
    /// documents whole.
    #[test]
    fn commands_in_a_second_window_keep_the_first_ones_state() {
        let mut d = Desktop::new(WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::from_text("One")), Services::default()));
        let one = d.app.session.document_id();
        d.app.ui.tab = "View".into();
        d.app.run("view.newWindow", json!({})).unwrap();
        d.app.run("view.newWindow", json!({})).unwrap();
        d.frames(3);
        send_view(&mut d, 3, ctrl(egui::Key::W), false);
        d.frames(1);
        assert_eq!(d.app.windows.numbers(), [1, 2]);
        assert_eq!(d.app.session.documents().len(), 1);
        send_view(&mut d, 2, ctrl(egui::Key::N), false);
        d.frames(2);
        assert_eq!(d.app.session.documents().len(), 2);
        assert_ne!(d.app.session.document_id(), one);
        assert_eq!(d.app.ui.tab, "View");
        assert!(d.app.windows.others.is_empty(), "the new document has no second window");
        d.app.run("view.switchWindows", json!({"id": one})).unwrap();
        d.frames(2);
        assert_eq!((d.app.session.document_id(), d.app.windows.numbers()), (one, vec![1, 2]));
        assert_eq!(body(&d), "One");
        // With documents in windows of their own, too.
        d.app.run("view.arrangeAll", json!({})).unwrap();
        d.frames(3);
        assert_eq!(d.windows().len(), 2);
        d.app.run("view.switchWindows", json!({"id": one})).unwrap();
        d.frames(2);
        d.app.ui.tab = "Layout".into();
        send_view(&mut d, 2, ctrl(egui::Key::N), false);
        d.frames(2);
        assert_eq!((d.windows().len(), d.app.session.documents().len()), (3, 3));
        d.app.run("view.switchWindows", json!({"id": one})).unwrap();
        d.frames(2);
        assert_eq!((d.app.ui.tab.as_str(), d.app.windows.numbers()), ("Layout", vec![1, 2]));
    }

    /// AutoSave's file and the caret stay each document's own.
    #[test]
    fn each_window_keeps_its_documents_state() {
        let (mut d, [one, _, three]) = three();
        d.app.autosave_file.allow(Some(&"three.docx".into()));
        d.app.run("caret.docEnd", json!({})).unwrap();
        d.app.run("view.switchWindows", json!({"id": one})).unwrap();
        d.frames(2);
        assert_eq!(d.app.autosave_file.allowed, None);
        d.app.run("view.switchWindows", json!({"id": three})).unwrap();
        d.frames(2);
        assert_eq!(d.app.autosave_file.allowed.as_deref(), Some(std::path::Path::new("three.docx")));
        assert_eq!(d.app.session.sel.focus.off, "Three".len());
    }

    /// Closing the first of two windows on a document closes that window alone, without asking: the
    /// other one, with its caret, zoom and ribbon tab, takes its place. The last window asks.
    #[test]
    fn closing_the_first_window_on_a_document_keeps_the_other_one() {
        let app = || WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::from_text("Kept")), Services::default());
        for how in ["the close button", "Close"] {
            let mut d = Desktop::new(app());
            let doc = d.app.session.document_id();
            d.app.run("caret.docEnd", json!({})).unwrap();
            d.app.run("text.insert", json!({"text": "!"})).unwrap();
            d.app.run("view.newWindow", json!({})).unwrap();
            d.frames(3);
            d.app.run("caret.docStart", json!({})).unwrap();
            d.app.run("view.zoom", json!({"value": 150})).unwrap();
            d.app.ui.tab = "Layout".into();
            d.frames(1);
            if how == "Close" {
                d.app.run("file.close", json!({})).unwrap();
            } else {
                assert!(!d.app.close_requested(), "the app stays: another window is open");
            }
            d.frames(2);
            assert!(d.app.dialog.is_none(), "{how}: nothing is lost, so nothing is asked");
            assert_eq!((body(&d).as_str(), d.app.session.dirty, d.app.session.document_id()), ("Kept!", true, doc), "{how}");
            assert_eq!((d.app.windows.numbers(), d.drawn()), (vec![1], 0), "{how}: one window is left");
            assert_eq!((d.app.session.sel.focus.off, d.app.ui.tab.as_str()), (5, "Home"), "{how}: the second window's view");
            assert!(d.app.session.view.zoom < 1.4, "{how}: {}", d.app.session.view.zoom);
            assert!(!d.app.sent_title.contains(":1"), "{how}: the plain name again: {}", d.app.sent_title);
            d.app.run("file.close", json!({})).unwrap();
            assert!(matches!(d.app.dialog, Some(Dialog::SaveChanges { .. })), "{how}: the last window asks");
        }
    }

    /// An agent's Close of a document in two windows closes the window alone, needs no `force`, and
    /// with `save` writes the document first.
    #[test]
    fn an_agents_close_of_one_of_two_windows_keeps_the_document() {
        let dir = std::env::temp_dir().join(format!("doc4me-close-view-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("shared.docx");
        let mut d = Desktop::new(WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::from_text("One")), Services::default()));
        d.app.autosave = false;
        d.app.run("file.save", json!({"path": path.to_string_lossy()})).unwrap();
        let written = std::fs::read(&path).unwrap();
        let close = |d: &mut Desktop, params: serde_json::Value| {
            d.app.run("view.newWindow", json!({})).unwrap();
            d.frames(3);
            assert_eq!(d.app.windows.numbers(), [1, 2]);
            let (req, _reply) = crate::ControlRequest::new("engine.execute", json!({"command": "file.close", "params": params}));
            let ctx = d.ctx.clone();
            let crate::control::Outcome::Done(r) = crate::control::handle(&mut d.app, &ctx, &req) else { panic!("no reply") };
            assert_eq!(r["ok"], true, "{r}");
            d.frames(2);
            assert_eq!((d.app.windows.numbers(), d.app.session.documents().len()), (vec![1], 1));
        };
        d.app.run("text.insert", json!({"text": "more "})).unwrap();
        close(&mut d, json!({}));
        assert_eq!((body(&d).as_str(), d.app.session.dirty), ("more One", true));
        close(&mut d, json!({"force": true}));
        assert_eq!((body(&d).as_str(), d.app.session.dirty), ("more One", true), "forced: still only the window");
        close(&mut d, json!({"save": true}));
        assert_eq!((body(&d).as_str(), d.app.session.dirty), ("more One", false));
        assert_ne!(std::fs::read(&path).unwrap(), written, "written first");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// What an agent's command asks of the window (File › Print) for the document of another window
    /// opens there; the active window and its document stay as they are.
    #[test]
    fn a_request_for_another_windows_document_is_answered_there() {
        let (mut d, [one, _, three]) = three();
        assert_eq!(d.app.session.document_id(), three);
        let run = |d: &mut Desktop, command: &str| {
            let (req, _reply) = crate::ControlRequest::new("engine.execute", json!({"command": command, "doc": one}));
            let ctx = d.ctx.clone();
            let crate::control::Outcome::Done(r) = crate::control::handle(&mut d.app, &ctx, &req) else { panic!("no reply") };
            assert_eq!(r["ok"], true, "{r}");
        };
        run(&mut d, "file.print");
        d.frames(2);
        assert_eq!((d.app.session.document_id(), d.app.ui.backstage), (three, false), "the active window stays");
        d.app.run("view.switchWindows", json!({"id": one})).unwrap();
        d.frames(1);
        assert_eq!((d.app.ui.backstage, d.app.ui.backstage_page.as_str()), (true, "print"), "its Print page is open");
    }
}
