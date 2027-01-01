//! Several open documents in one session. The active document lives in the session's own fields,
//! where every command works on it; the others wait as [`DocState`] values and are swapped in,
//! field by field, when they become active. Swapping moves the fields: nothing is cloned, laid
//! out again or thrown away, so a host may switch documents as often as it likes.

use std::path::{Path as FsPath, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use doc4me_doc::props::CharProps;
use doc4me_doc::{Document, Pos, StoryRef};
use doc4me_layout::LayoutCache;
use serde_json::{Value, json};

use super::{ColumnBlock, FindState, LaidOut, MathEdit, Selection, Session, TableSelection, TypedWord, Undo, ViewState, Widened, doc_bib_style};
use crate::CmdError;

/// Most documents a session keeps open at once.
pub const MAX_DOCUMENTS: usize = 256;

/// Document ids are unique in the process, so an id an agent or a window holds never names
/// another document, even across sessions.
static NEXT_DOCUMENT_ID: AtomicU64 = AtomicU64::new(1);

pub(super) fn next_document_id() -> u64 {
    NEXT_DOCUMENT_ID.fetch_add(1, Ordering::Relaxed)
}

/// The id the next document will get: every document made after this call has an id at least
/// this big.
pub(super) fn document_id_mark() -> u64 {
    NEXT_DOCUMENT_ID.load(Ordering::Relaxed)
}

/// Where a document's revisions start: each document has a range of its own, so whatever is kept
/// by revision alone (counts, previews, highlights) never answers for another document.
pub(super) fn first_revision(document: u64) -> u64 {
    document.wrapping_shl(28).wrapping_add(1)
}

/// An open document that isn't the active one: every per-document field of [`Session`], waiting
/// to be swapped back in. The session's app-wide state (clipboard, preferences, macros, Quick
/// Parts, Read Aloud…) is not here.
pub struct DocState {
    doc: Document,
    sel: Selection,
    view: ViewState,
    view_only: bool,
    pending: Option<CharProps>,
    pending_at: Option<Pos>,
    path: Option<PathBuf>,
    disk_stamp: Option<crate::io::FileStamp>,
    file_name: Option<String>,
    dirty: bool,
    autoformat_review: Option<crate::cmd::autoformat::AutoFormatReview>,
    pending_move: Option<crate::cmd::moves::PendingMove>,
    move_text: Option<crate::cmd::edit::MoveText>,
    shape_nav: bool,
    find: FindState,
    goal_x: Option<f32>,
    page_hint: usize,
    new_header_parts: Vec<u32>,
    hf_return: Option<Selection>,
    md_source: Option<crate::cmd::md_source::MdSource>,
    md_file: crate::cmd::md_source::FileText,
    history: Vec<Arc<Undo>>,
    undo_evicted: u64,
    autocap: Option<crate::cmd::tools::AutoCap>,
    redo: Vec<Arc<Undo>>,
    typing_open: bool,
    typing: Option<TypedWord>,
    joinable: bool,
    join_next: bool,
    member: Option<crate::cmd::canvas::CanvasMember>,
    rev: u64,
    document_id: u64,
    untitled: u32,
    made_rev: u64,
    cache: LayoutCache,
    layout: LaidOut,
    originals: std::collections::HashMap<String, String>,
    picture_looks: std::collections::HashMap<String, crate::cmd::objects::PictureLook>,
    versions: Vec<(String, String, Document)>,
    bib_style: String,
    merge: crate::cmd::mailings::MergeState,
    math: Option<MathEdit>,
    password: Option<crate::io::Password>,
    #[cfg(not(target_arch = "wasm32"))]
    recovery_slot: crate::recovery::Slot,
    also_selected: Vec<Pos>,
    column: Option<ColumnBlock>,
    table_selection: Option<Arc<TableSelection>>,
    widened: Option<Widened>,
    column_mode: bool,
    extend_mode: bool,
    link_back: Vec<Pos>,
    link_forward: Vec<Pos>,
    edit_marks: Vec<Pos>,
    go_back_step: usize,
}

impl DocState {
    /// A fresh document state: caret at the start, no history, not dirty, a new id.
    fn new(doc: Document, untitled: u32, view: ViewState) -> Self {
        let start = doc.start_of(StoryRef::Body);
        let bib_style = doc_bib_style(&doc);
        let document_id = next_document_id();
        let rev = first_revision(document_id);
        DocState {
            doc,
            sel: Selection::caret(start),
            view,
            view_only: false,
            pending: None,
            pending_at: None,
            path: None,
            disk_stamp: None,
            file_name: None,
            dirty: false,
            autoformat_review: None,
            pending_move: None,
            move_text: None,
            shape_nav: false,
            find: FindState::default(),
            goal_x: None,
            page_hint: 0,
            new_header_parts: Vec::new(),
            hf_return: None,
            md_source: None,
            md_file: Default::default(),
            history: Vec::new(),
            undo_evicted: 0,
            autocap: None,
            redo: Vec::new(),
            typing_open: false,
            typing: None,
            joinable: false,
            join_next: false,
            member: None,
            rev,
            document_id,
            untitled,
            made_rev: rev,
            cache: LayoutCache::new(),
            layout: None,
            originals: Default::default(),
            picture_looks: Default::default(),
            versions: Vec::new(),
            bib_style,
            merge: Default::default(),
            math: None,
            password: None,
            #[cfg(not(target_arch = "wasm32"))]
            recovery_slot: Default::default(),
            also_selected: Vec::new(),
            column: None,
            table_selection: None,
            widened: None,
            column_mode: false,
            extend_mode: false,
            link_back: Vec::new(),
            link_forward: Vec::new(),
            edit_marks: Vec::new(),
            go_back_step: 0,
        }
    }

    /// The document's id ([`Session::document_id`] while it is active).
    pub fn id(&self) -> u64 {
        self.document_id
    }

    fn info(&self) -> DocInfo {
        DocInfo {
            id: self.document_id,
            title: title(self.path.as_deref(), self.file_name.as_deref(), &self.doc, self.untitled),
            untitled: untitled_number(self.path.as_deref(), self.file_name.as_deref(), &self.doc, self.untitled),
            path: self.path.clone(),
            dirty: self.dirty,
            active: false,
        }
    }
}

/// One open document, as [`Session::documents`] lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocInfo {
    /// The document's id: unique in the process, kept while the document is open.
    pub id: u64,
    /// The name the title bar shows: the file's name without its extension, else the name given
    /// with Rename, else the document's Title property, else `Document1`, `Document2`… (English;
    /// a front end names untitled documents in its own language).
    pub title: String,
    /// The number of a document whose title is `Document…`, for a front end to name it by.
    pub untitled: Option<u32>,
    pub path: Option<PathBuf>,
    /// Changed since it was opened or last saved.
    pub dirty: bool,
    /// The active document, the one commands work on.
    pub active: bool,
}

impl DocInfo {
    /// What `view.switchWindows` and `file.closeDocument` report. A path that isn't Unicode is
    /// shown with its unreadable characters replaced.
    pub fn json(&self) -> Value {
        json!({"id": self.id, "title": self.title, "path": self.path.as_ref().map(|p| p.to_string_lossy()), "dirty": self.dirty, "active": self.active})
    }
}

/// The number of an untitled document: one with no file, name or Title property.
fn untitled_number(path: Option<&FsPath>, file_name: Option<&str>, doc: &Document, untitled: u32) -> Option<u32> {
    (path.is_none() && file_name.is_none() && doc.core.title.is_empty()).then_some(untitled.max(1))
}

fn title(path: Option<&FsPath>, file_name: Option<&str>, doc: &Document, untitled: u32) -> String {
    if let Some(n) = untitled_number(path, file_name, doc, untitled) {
        return format!("Document{n}");
    }
    match (path, file_name) {
        (Some(p), _) => p.file_stem().unwrap_or(p.as_os_str()).to_string_lossy().into_owned(),
        (None, Some(name)) => name.to_string(),
        (None, None) => doc.core.title.clone(),
    }
}

impl ViewState {
    /// Take from `shown` what belongs to the window or the app rather than to a document: the
    /// window's size and full screen, and the display settings kept between runs.
    fn stay_in_window(&mut self, shown: &ViewState) {
        self.follow_app(shown);
        self.full_screen = shown.full_screen;
        self.full_screen_view = shown.full_screen_view;
        self.web_width = shown.web_width;
        self.read_width = shown.read_width;
        self.read_height = shown.read_height;
        self.styles_pane_dock.clone_from(&shown.styles_pane_dock);
    }

    /// Take from `shown` the display settings every document is shown with.
    fn follow_app(&mut self, shown: &ViewState) {
        self.follow_options(shown);
        self.draw = shown.draw.clone();
    }

    /// Take from `shown` what File › Options and the View tab set for every window alike.
    pub(super) fn follow_options(&mut self, shown: &ViewState) {
        self.proofing = shown.proofing;
        self.dark_mode = shown.dark_mode;
        self.text_boundaries = shown.text_boundaries;
        self.numeral = shown.numeral;
        self.form_shading = shown.form_shading;
        self.read_page_color = shown.read_page_color;
    }
}

impl Session {
    /// Swap the active document's state with `d`'s: `d` then holds the document that was active.
    /// Its typing and joined steps end there, as the user went elsewhere.
    fn swap_doc(&mut self, d: &mut DocState) {
        crate::cmd::md_source::apply(self);
        d.view.stay_in_window(&self.view);
        self.typing_open = false;
        self.join_next = false;
        self.exchange(d);
        self.join_next = false;
    }

    /// Swap every per-document field with `d`'s and change nothing else.
    fn exchange(&mut self, d: &mut DocState) {
        // Every field is listed, so a new one doesn't build until someone decides whether each
        // open document has its own (then it goes in `DocState` and is swapped) or the session
        // shares it.
        macro_rules! swap_fields {
            (own: $($own:ident),*; shared: $($shared:ident),* $(,)?) => {{
                let Session {
                    $($own: _,)*
                    $($shared: _,)*
                    #[cfg(not(target_arch = "wasm32"))]
                    recovery_slot: _,
                    #[cfg(not(target_arch = "wasm32"))]
                    recovery: _,
                } = &*self;
                let DocState {
                    $($own,)*
                    #[cfg(not(target_arch = "wasm32"))]
                    recovery_slot,
                } = d;
                $(std::mem::swap(&mut self.$own, $own);)*
                #[cfg(not(target_arch = "wasm32"))]
                std::mem::swap(&mut self.recovery_slot, recovery_slot);
            }};
        }
        swap_fields! {
            own: doc, sel, view, view_only, pending, pending_at, path, disk_stamp, file_name, dirty,
                autoformat_review, pending_move, move_text, shape_nav, find, goal_x, page_hint,
                new_header_parts, hf_return, md_source, md_file, history, undo_evicted, autocap, redo,
                typing_open, typing, joinable, join_next, member, rev, document_id, untitled, made_rev, cache, layout,
                originals, picture_looks, versions, bib_style, merge, math, password, also_selected, column,
                table_selection, widened, column_mode, extend_mode, link_back, link_forward, edit_marks,
                go_back_step;
            // `review_target` and `clipboard_doc` name the document they belong to.
            shared: last_highlight, clipboard, clipboard_doc, clipboard_text, clipboard_token, clip_history,
                review_target, registry, author, initials, painter, copied_format, status, math_left, in_step,
                only_read, protect_exceptions, last_command, recording, macros, building_blocks, autosave, ui_requests, has_windows,
                read_aloud, prefs, normal_store, template_read, pending_template, run_depth, system_region, keymap, ribbon, editing_lang, math_latex, math_normal_text,
                others, order, untitled_count, stand_in,
        }
    }

    /// Make document `id` active without anything else a switch by the user does.
    fn switch_to(&mut self, id: u64) -> Result<(), CmdError> {
        if id == self.document_id {
            return Ok(());
        }
        let at = self.others.iter().position(|d| d.document_id == id).ok_or_else(|| unknown(id))?;
        let mut d = self.others.swap_remove(at);
        self.swap_doc(&mut d);
        self.others.push(d);
        Ok(())
    }

    /// Take parked document `id` out of the session; false when it isn't parked here.
    fn remove_parked(&mut self, id: u64) -> bool {
        let Some(at) = self.others.iter().position(|d| d.document_id == id) else { return false };
        let d = self.others.swap_remove(at);
        self.order.retain(|d| *d != id);
        // A closed document's recovery copy goes with it, as its unsaved changes do.
        #[cfg(not(target_arch = "wasm32"))]
        if let (Some(r), Some(copy)) = (&mut self.recovery, d.recovery_slot.id) {
            r.close(copy);
        }
        #[cfg(target_arch = "wasm32")]
        drop(d);
        true
    }

    /// Whether document `id` is open in this session (active or not).
    pub fn is_open(&self, id: u64) -> bool {
        id == self.document_id || self.others.iter().any(|d| d.document_id == id)
    }

    /// Whether the open document `id` has changes that aren't written to a file yet.
    pub fn document_dirty(&self, id: u64) -> bool {
        if id == self.document_id { self.dirty } else { self.others.iter().any(|d| d.document_id == id && d.dirty) }
    }

    /// The open document `id`, the active one or another; `None` once it is closed.
    pub fn open_doc(&self, id: u64) -> Option<&Document> {
        if id == self.document_id { Some(&self.doc) } else { self.others.iter().find(|d| d.document_id == id).map(|d| &d.doc) }
    }

    /// The active document, as [`Session::documents`] lists it.
    pub fn document_info(&self) -> DocInfo {
        let (path, name) = (self.path.as_deref(), self.file_name.as_deref());
        DocInfo {
            id: self.document_id,
            title: title(path, name, &self.doc, self.untitled),
            untitled: untitled_number(path, name, &self.doc, self.untitled),
            path: self.path.clone(),
            dirty: self.dirty,
            active: true,
        }
    }

    /// Every open document in the order they were opened, the active one included.
    pub fn documents(&self) -> Vec<DocInfo> {
        self.order
            .iter()
            .filter_map(|&id| {
                if id == self.document_id { Some(self.document_info()) } else { self.others.iter().find(|d| d.document_id == id).map(DocState::info) }
            })
            .collect()
    }

    /// Make document `id` the active one, the one commands work on (nothing happens when it
    /// already is). A Read Aloud reading of another document stops. An id that isn't open is an
    /// error.
    pub fn activate(&mut self, id: u64) -> Result<(), CmdError> {
        self.switch_to(id)?;
        self.stop_reading_elsewhere();
        Ok(())
    }

    /// [`Session::activate`], but a Read Aloud reading of another document carries on: for a host
    /// that needs a document for a moment and then goes back.
    pub fn switch_document(&mut self, id: u64) -> Result<(), CmdError> {
        self.switch_to(id)
    }

    /// Make document `id` active for the moment it takes to draw it, for a host that shows
    /// several documents at once and draws each in turn. Unlike a switch, both documents go on as
    /// they were: typing still joins its undo step, a picked canvas member stays picked, and each
    /// keeps the size of the window it is shown in.
    pub fn visit_document(&mut self, id: u64) -> Result<(), CmdError> {
        if id == self.document_id {
            return Ok(());
        }
        let at = self.others.iter().position(|d| d.document_id == id).ok_or_else(|| unknown(id))?;
        let mut d = self.others.swap_remove(at);
        d.view.follow_app(&self.view);
        self.exchange(&mut d);
        self.others.push(d);
        Ok(())
    }

    /// Open `doc` as another document and make it active; the one that was active stays open.
    /// The new document starts as a replaced one does ([`Session::set_document`]): caret at the
    /// start, no undo history, not dirty, no path, an untitled name (`Document2`), and the view
    /// the active document had. Returns its id; an error when [`MAX_DOCUMENTS`] are open.
    pub fn add_document(&mut self, doc: Document) -> Result<u64, CmdError> {
        self.room_for_another()?;
        self.untitled_count = self.untitled_count.saturating_add(1);
        Ok(self.add(doc, self.untitled_count))
    }

    /// [`Session::add_document`] for a document opened from a file: it doesn't use up an
    /// untitled name, and it takes the place of a blank document nobody has used.
    pub(crate) fn add_opened_document(&mut self, doc: Document) -> Result<u64, CmdError> {
        if self.is_untouched_blank() {
            self.set_document(doc);
            return Ok(self.document_id);
        }
        self.room_for_another()?;
        Ok(self.add(doc, 0))
    }

    fn room_for_another(&self) -> Result<(), CmdError> {
        if self.others.len().saturating_add(1) >= MAX_DOCUMENTS {
            return Err(CmdError::Failed(format!("{MAX_DOCUMENTS} documents are open: close one first")));
        }
        Ok(())
    }

    /// Adds `doc` to the session and makes it active, parking the document that was.
    fn add(&mut self, mut doc: Document, untitled: u32) -> u64 {
        doc.ensure_nonempty();
        let mut view = self.view.clone();
        view.outline.collapsed.clear();
        let mut d = DocState::new(doc, untitled, view);
        let id = d.document_id;
        self.order.push(id);
        self.swap_doc(&mut d);
        self.others.push(d);
        self.stop_reading_elsewhere();
        if self.prefs.default_zoom.is_some() {
            self.apply_document_zoom();
        }
        id
    }

    /// The active document is replaced: its successor keeps a recovery copy of its own. Its copy
    /// goes with it, unless it held unsaved work: that one stays, to be offered at the next start.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn forget_recovery_copy(&mut self) {
        let slot = std::mem::take(&mut self.recovery_slot);
        if self.dirty {
            return;
        }
        if let (Some(r), Some(id)) = (&mut self.recovery, slot.id) {
            r.close(id);
        }
    }

    /// What recovery reads from every open document, the active one first, with each
    /// document's slot to update. Nothing is cloned or laid out.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn recovery_docs(&mut self) -> impl Iterator<Item = crate::recovery::DocRecovery<'_>> {
        let active = crate::recovery::DocRecovery {
            id: self.document_id,
            wants_copy: self.dirty && self.password.is_none(),
            rev: self.rev,
            doc: &self.doc,
            path: self.path.as_deref(),
            slot: &mut self.recovery_slot,
        };
        std::iter::once(active).chain(self.others.iter_mut().map(|d| crate::recovery::DocRecovery {
            id: d.document_id,
            wants_copy: d.dirty && d.password.is_none(),
            rev: d.rev,
            doc: &d.doc,
            path: d.path.as_deref(),
            slot: &mut d.recovery_slot,
        }))
    }

    /// Every open document's recovery slot, with whether it should have a current copy and
    /// its revision.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn recovery_slots(&self) -> impl Iterator<Item = (bool, u64, &crate::recovery::Slot)> {
        std::iter::once((self.dirty && self.password.is_none(), self.rev, &self.recovery_slot))
            .chain(self.others.iter().map(|d| (d.dirty && d.password.is_none(), d.rev, &d.recovery_slot)))
    }

    /// Close document `id` without asking: its unsaved changes are lost (callers ask first),
    /// and so is its recovery copy. Closing the active document makes the one opened before it
    /// active (else the one after). Closing the last open document leaves a new blank one, so a
    /// session always has an active document; what a window does then is the front end's choice.
    /// An id that isn't open is an error.
    pub fn close_document(&mut self, id: u64) -> Result<(), CmdError> {
        if id != self.document_id {
            return if self.remove_parked(id) { Ok(()) } else { Err(unknown(id)) };
        }
        let at = self.order.iter().position(|d| *d == id);
        let next = at.and_then(|i| i.checked_sub(1).and_then(|p| self.order.get(p)).or_else(|| self.order.get(i.saturating_add(1)))).copied();
        if let Some(n) = next {
            self.switch_to(n)?;
        } else {
            let doc = crate::cmd::file::new_blank(self);
            self.untitled_count = self.untitled_count.saturating_add(1);
            self.add(doc, self.untitled_count);
        }
        self.remove_parked(id);
        self.stop_reading_elsewhere();
        Ok(())
    }

    /// Whether the active document is a blank one nobody has used: no file and no name, never
    /// changed, nothing to undo or redo and no text. Opening a file replaces such a document
    /// rather than opening beside it.
    pub fn is_untouched_blank(&self) -> bool {
        self.path.is_none()
            && self.file_name.is_none()
            && !self.dirty
            && self.password.is_none()
            && self.history.is_empty()
            && self.redo.is_empty()
            && self.rev == self.made_rev
            && self.md_source.is_none()
            && self.merge.rows.is_empty()
            && self.doc.paragraph_count() <= 1
            && self.doc.plain_text(StoryRef::Body).trim().is_empty()
    }

    /// Run `f` with document `id` active, then make the document that was active before active
    /// again (unless `f` closed it). For work addressed to a document other than the one a
    /// window shows: an agent's command, a result that arrives later. Read Aloud carries on.
    /// UI requests `f` makes (`ui_requests`) carry `"document": id` when that isn't the
    /// document that was active. An id that isn't open is an error and `f` doesn't run.
    pub fn with_document<R>(&mut self, id: u64, f: impl FnOnce(&mut Session) -> R) -> Result<R, CmdError> {
        let home = self.document_id;
        self.switch_to(id)?;
        // The queue drops its oldest entries when full, so `f`'s requests are told apart by
        // collecting them on their own rather than by position.
        let earlier = std::mem::take(&mut self.ui_requests);
        let r = f(self);
        let made = std::mem::replace(&mut self.ui_requests, earlier);
        for mut q in made {
            if id != home
                && let Some(o) = q.as_object_mut()
            {
                o.entry("document").or_insert(json!(id));
            }
            self.push_ui_request(q);
        }
        if self.document_id != home && self.is_open(home) {
            self.switch_to(home)?;
        }
        Ok(r)
    }

    /// The files of the open documents that have one.
    pub fn document_paths(&self) -> impl Iterator<Item = &FsPath> {
        self.path.as_deref().into_iter().chain(self.others.iter().filter_map(|d| d.path.as_deref()))
    }

    /// The open document saved at `path`, if any: the same file reached by another spelling
    /// (`./a.docx`, a symbolic link) counts on desktop.
    pub fn find_open(&self, path: &FsPath) -> Option<u64> {
        let wanted = canonical(path);
        let same = |p: &FsPath| p == path || wanted.is_some() && canonical(p) == wanted;
        self.order.iter().copied().find(|&id| {
            if id == self.document_id {
                self.path.as_deref().is_some_and(same)
            } else {
                self.others.iter().find(|d| d.document_id == id).and_then(|d| d.path.as_deref()).is_some_and(same)
            }
        })
    }

    /// Stop a Read Aloud reading of a document that isn't the active one (it highlights its
    /// sentences in the document shown).
    pub(super) fn stop_reading_elsewhere(&mut self) {
        if self.read_aloud.document.is_some_and(|d| d != self.document_id) && self.read_aloud.state() != crate::speech::State::Stopped {
            self.read_aloud.stop();
        }
    }

    /// Take the undo step `run` made for a command back out of the document it started in, when
    /// the command ended up in another document and left the first document's text as it was:
    /// opening a document is no edit to undo there.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn put_back_parked(
        &mut self,
        id: u64,
        doc: Document,
        sel: Selection,
        history: Vec<Arc<Undo>>,
        redo: Vec<Arc<Undo>>,
        typing_open: bool,
        evicted: u64,
    ) {
        if let Some(d) = self.others.iter_mut().find(|d| d.document_id == id)
            && d.doc == doc
        {
            (d.doc, d.sel, d.history, d.redo, d.typing_open, d.undo_evicted) = (doc, sel, history, redo, typing_open, evicted);
        }
    }

    /// A command that failed after opening documents (ids from `mark` on): they close again and
    /// `home`, where it started, is active. `keep_unsaved`: the command did its work and failed
    /// later, so a document with text that is in no file stays open.
    pub(super) fn return_to(&mut self, home: u64, mark: u64, keep_unsaved: bool) {
        let _ = self.switch_to(home);
        let opened: Vec<u64> =
            self.order.iter().copied().filter(|d| *d >= mark && *d != home && !(keep_unsaved && self.document_dirty(*d))).collect();
        for d in opened {
            self.remove_parked(d);
        }
    }
}

/// `path` with links and `.` resolved, where there is a file system.
fn canonical(path: &FsPath) -> Option<PathBuf> {
    #[cfg(not(target_arch = "wasm32"))]
    return path.canonicalize().ok();
    #[cfg(target_arch = "wasm32")]
    {
        let _ = path;
        None
    }
}

fn unknown(id: u64) -> CmdError {
    CmdError::Params(format!("no open document has id {id}"))
}
