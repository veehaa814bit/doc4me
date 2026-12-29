//! Several windows on one document (View › New Window). The document, its undo history, dirty flag
//! and path are shared; each window has a [`WindowView`] of its own: where its caret is and how it
//! shows the document. The session holds the view of the window being drawn; a front end keeps the
//! others and trades them with [`Session::swap_view`].

use std::mem::{replace, swap, take};
use std::sync::Arc;

use doc4me_doc::props::CharProps;
use doc4me_doc::{Pos, StoryRef};
use doc4me_layout::DocLayout;

use super::follow::Seen;
use super::{ColumnBlock, LaidOut, MathEdit, Selection, Session, TableSelection, TypedWord, ViewState, Widened};
use crate::cmd::canvas::CanvasMember;

/// One window's view of a document: its selection and caret state, and how it shows the page
/// (zoom, view mode, panes, ruler…). Its positions can be stale after edits made through another
/// window; [`Session::swap_view`] moves them with the text.
pub struct WindowView {
    sel: Selection,
    view: ViewState,
    pending: Option<CharProps>,
    pending_at: Option<Pos>,
    goal_x: Option<f32>,
    page_hint: usize,
    hf_return: Option<Selection>,
    in_header_footer: bool,
    typing_open: bool,
    join_next: bool,
    typing: Option<TypedWord>,
    math: Option<MathEdit>,
    member: Option<CanvasMember>,
    also_selected: Vec<Pos>,
    column: Option<ColumnBlock>,
    column_mode: bool,
    extend_mode: bool,
    table_selection: Option<Arc<TableSelection>>,
    widened: Option<Widened>,
    /// The window's own layout, so two windows in different views don't lay out in turns.
    layout: LaidOut,
    /// The document and its revision when the view was taken out.
    document_id: u64,
    rev: u64,
    /// The text its positions are in, as it was then.
    seen: Seen,
}

impl WindowView {
    /// The document this view is of.
    pub fn document_id(&self) -> u64 {
        self.document_id
    }

    pub fn selection(&self) -> &Selection {
        &self.sel
    }

    /// How the view shows the document.
    pub fn view(&self) -> &ViewState {
        &self.view
    }
}

impl Session {
    /// A copy of the active document's view, for a new window on it. The new window hasn't typed:
    /// its first key starts an undo step of its own.
    pub fn copy_view(&self) -> WindowView {
        WindowView {
            sel: self.sel.clone(),
            view: self.view.clone(),
            pending: self.pending.clone(),
            pending_at: self.pending_at.clone(),
            goal_x: self.goal_x,
            page_hint: self.page_hint,
            hf_return: self.hf_return.clone(),
            in_header_footer: self.in_header_footer(),
            typing_open: false,
            join_next: false,
            typing: None,
            math: self.math.clone(),
            member: self.member.clone(),
            also_selected: self.also_selected.clone(),
            column: self.column.clone(),
            column_mode: self.column_mode,
            extend_mode: self.extend_mode,
            table_selection: self.table_selection.clone(),
            widened: self.widened.clone(),
            layout: self.layout.clone(),
            document_id: self.document_id,
            rev: self.rev,
            seen: self.seen_now(Seen::default()),
        }
    }

    /// The stories this view's positions are in, for a view taken out now.
    fn seen_now(&self, last: Seen) -> Seen {
        let stories = std::iter::once(self.sel.focus.story).chain(self.hf_return.as_ref().map(|s| s.focus.story));
        Seen::of(self, stories, last)
    }

    /// Make `v` the active document's view and leave the one it had in `v`. When the document
    /// changed since `v` was taken out (another window edited it, or `v` is of another document),
    /// its caret and selection follow the text they were in, clamped into the document, and what only made sense for the text it was
    /// taken from (a column block, selected cells, the word being typed) is dropped.
    pub fn swap_view(&mut self, v: &mut WindowView) {
        let current = v.document_id == self.document_id && v.rev == self.rev;
        let same_document = v.document_id == self.document_id;
        let in_header_footer = replace(&mut v.in_header_footer, self.in_header_footer());
        (v.document_id, v.rev) = (self.document_id, self.rev);
        let seen = take(&mut v.seen);
        v.seen = self.seen_now(if current { seen.clone() } else { Seen::default() });
        swap(&mut self.sel, &mut v.sel);
        swap(&mut self.view, &mut v.view);
        // The saved pen gallery belongs to the session: it stays in the active slot, so showing a
        // window again cannot undo a change to it. The picked tool travels with the view.
        swap(&mut self.view.draw.pens, &mut v.view.draw.pens);
        // So do Check spelling as you type and the other settings for every window: one turned off
        // in this window is off in the next one too.
        self.view.follow_options(&v.view);
        swap(&mut self.pending, &mut v.pending);
        swap(&mut self.pending_at, &mut v.pending_at);
        swap(&mut self.goal_x, &mut v.goal_x);
        swap(&mut self.page_hint, &mut v.page_hint);
        swap(&mut self.hf_return, &mut v.hf_return);
        swap(&mut self.typing_open, &mut v.typing_open);
        swap(&mut self.join_next, &mut v.join_next);
        swap(&mut self.typing, &mut v.typing);
        swap(&mut self.math, &mut v.math);
        swap(&mut self.member, &mut v.member);
        swap(&mut self.also_selected, &mut v.also_selected);
        swap(&mut self.column, &mut v.column);
        swap(&mut self.column_mode, &mut v.column_mode);
        swap(&mut self.extend_mode, &mut v.extend_mode);
        swap(&mut self.table_selection, &mut v.table_selection);
        swap(&mut self.widened, &mut v.widened);
        if current {
            // (`layout()` checks what a layout was made from before it uses it.)
            swap(&mut self.layout, &mut v.layout);
            return;
        }
        // The window left (`v` now) is where the text was edited.
        self.sel = seen.follow(self, &self.sel, &v.sel.focus);
        self.hf_return = self.hf_return.take().map(|s| seen.follow(self, &s, &v.sel.focus));
        // The window left has the newer layout: this one starts from it.
        v.layout = self.layout.clone();
        self.hf_return = self.hf_return.take().map(|s| Selection { anchor: self.doc.clamp(&s.anchor), focus: self.doc.clamp(&s.focus) });
        // Another window closed or undid the header this one was in: back to where it came from.
        if same_document
            && in_header_footer
            && self.doc.story(self.sel.focus.story).is_none()
            && let Some(back) = self.hf_return.take()
        {
            self.sel = back;
        }
        self.typing_open = false;
        self.join_next = false;
        self.typing = None;
        // Formatting Backspace carried over was for the text it was deleted from.
        if self.pending_at.take().is_some() {
            self.pending = None;
        }
        self.member = None;
        self.also_selected = Vec::new();
        self.column = None;
        self.table_selection = None;
        self.widened = None;
        self.goal_x = None;
        self.clamp_selection();
    }

    /// The page as command `id` would leave it, for a live preview (Insert › Table's grid): the
    /// command runs on a copy of the document, with this caret and view, and the copy is laid
    /// out. The layout is drawn from the copy that comes back with it, and the copy's selection is
    /// where the caret would be. The document, the selection, the undo history and Repeat are
    /// untouched. `None` when the command fails or isn't allowed here.
    pub fn preview_layout(&mut self, id: &str, params: &serde_json::Value) -> Option<Preview> {
        let mut copy = Session::new(self.doc.clone());
        copy.registry = self.registry.clone();
        copy.sel = self.sel.clone();
        copy.column = self.column.clone();
        copy.widened = self.widened.clone();
        copy.table_selection = self.table_selection.clone();
        copy.view = self.view.clone();
        copy.view_only = self.view_only;
        copy.page_hint = self.page_hint;
        copy.prefs = self.prefs.clone();
        copy.system_region = self.system_region.clone();
        copy.editing_lang = self.editing_lang.clone();
        copy.author = self.author.clone();
        copy.path = self.path.clone();
        copy.file_name = self.file_name.clone();
        copy.last_highlight = self.last_highlight;
        // The copy shares the paragraph layouts, so only what the command changed is laid out.
        swap(&mut copy.cache, &mut self.cache);
        let layout = copy.run(id, params).is_ok().then(|| copy.layout());
        swap(&mut copy.cache, &mut self.cache);
        layout.map(|layout| Preview {
            doc: take(&mut copy.doc),
            sel: replace(&mut copy.sel, Selection::caret(self.doc.start_of(StoryRef::Body))),
            layout,
        })
    }
}

/// What [`Session::preview_layout`] shows.
pub struct Preview {
    pub doc: doc4me_doc::Document,
    pub sel: Selection,
    pub layout: Arc<DocLayout>,
}
