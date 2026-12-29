//! Several open documents in one window, which shows the session's active document. What the
//! window keeps about a document (its scroll position, its other windows and split, AutoSave's
//! and the cloud's file) follows the active one; the window's own state about the page that was
//! shown (dialogs, drags, menus…) starts afresh when the document changes
//! ([`WordApp::sync_document`]). View › Window › Switch Windows lists the open documents, File ›
//! Close closes the one shown, and quitting asks about each document with unsaved changes, one
//! after another.

use doc4me_engine::DocInfo;
use serde_json::json;

use crate::{WordApp, dialogs, keeps_everything};

/// What the window keeps for an open document while another one is shown.
#[derive(Default)]
pub(crate) struct Parked {
    scroll: egui::Vec2,
    read_first_visible: Option<doc4me_engine::doc::Pos>,
    windows: crate::windows::Windows,
    autosave_file: AutoSaveFile,
    cloud_target: Option<crate::cloud_drive::CloudFile>,
}

/// What AutoSave knows about a document's file.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct AutoSaveFile {
    /// The file AutoSave may write: the one the user last saved the document to in this session,
    /// or the one it was read from once the switch was turned on for it. A file that was merely
    /// opened isn't rewritten behind the user's back: saving drops whatever Doc4Me can't represent.
    pub allowed: Option<std::path::PathBuf>,
    /// The file on disk the document was read from or saved to here. A document made from bytes
    /// that only name a file has none: the file of that name may hold something else.
    pub known: Option<std::path::PathBuf>,
    /// `allowed` came from the switch, not from a save: turning the switch off takes it back.
    pub by_switch: bool,
    /// The switch was turned off for this document: turning AutoSave on for another one doesn't
    /// start it here again.
    pub off: bool,
}

impl AutoSaveFile {
    /// AutoSave may write to `path`, where the document is now.
    pub fn allow(&mut self, path: Option<&std::path::PathBuf>) {
        (self.allowed, self.known, self.by_switch) = (path.cloned(), path.cloned(), false);
    }
}

impl WordApp {
    /// Replace the document the window opened with before anything else happens (the first blank
    /// document, made again on the region File › Options chose), so the first frame doesn't take
    /// it for a switch to another document.
    pub fn replace_startup_document(&mut self, doc: doc4me_doc::Document) {
        self.session.set_document(doc);
        self.sync_document();
    }

    /// Follow the session's active document. When it isn't the one the window last showed, the
    /// shown document's own state is put aside (or dropped, if it was closed or replaced), the
    /// new one's comes back, and the window's state about the page that was shown starts afresh.
    /// Runs after every command and every frame.
    pub(crate) fn sync_document(&mut self) {
        let id = self.session.document_id();
        if id == self.shown_document || self.session.stand_in {
            return;
        }
        if self.follow_to_window(id) {
            return;
        }
        self.carry_document_state(self.shown_document, id);
        crate::table_pen::stop(self);
        // Speech goes into the document it was started in, never the next one.
        crate::dictate::stop(self);
        self.dictation = None;
        self.dialog = None;
        self.change_picture_target = None;
        self.recipient_list_pending = false;
        self.style_scratch = None;
        self.smart_art_item = None;
        self.smart_art_typing = None;
        self.read_aloud_at = None;
        self.info_editing = None;
    }

    /// The window shows document `to` and no longer `from`: `from`'s own state is put aside (or
    /// dropped, if it was closed or replaced) and `to`'s comes back. Makes `to` the session's
    /// active document.
    pub(crate) fn carry_document_state(&mut self, from: u64, to: u64) {
        self.save_before_leaving(from);
        if let Err(e) = self.session.switch_document(to) {
            log::error!("couldn't show document {to}: {e}");
            return;
        }
        self.shown_document = to;
        let canvas = self.canvas.for_another_document();
        let mut left = std::mem::replace(&mut self.canvas, canvas);
        let (windows, file, cloud) = (std::mem::take(&mut self.windows), std::mem::take(&mut self.autosave_file), self.cloud_target.take());
        if self.session.is_open(from) {
            self.park(from, &left, windows, file, cloud);
        }
        // The document that was beside it in the window: the two panes trade roles.
        let traded = self.beside.as_ref().is_some_and(|b| b.doc == to);
        self.dirty_since = None;
        // A document seen for the first time starts at its top; the scroll area remembers the last.
        self.canvas.request_scroll(egui::Vec2::ZERO);
        let (mut canvas, mut windows) = (std::mem::take(&mut self.canvas), Default::default());
        let (mut file, mut cloud) = (AutoSaveFile::default(), None);
        self.unpark(to, &mut canvas, &mut windows, &mut file, &mut cloud);
        (self.canvas, self.windows, self.autosave_file, self.cloud_target) = (canvas, windows, file, cloud);
        if traded && let Some(mut b) = self.beside.take() {
            std::mem::swap(&mut self.canvas, &mut left);
            b.trade(from, &mut self.canvas);
            self.canvas.take_tools(&mut left);
            std::mem::swap(&mut self.controls, &mut b.controls);
            std::mem::swap(&mut self.forms, &mut b.forms);
            if self.session.is_open(from) {
                self.beside = Some(b);
            } else {
                let offset = self.canvas.scroll_offset;
                self.canvas.request_scroll(offset);
            }
        }
        let session = &self.session;
        self.parked.retain(|d, _| session.is_open(*d));
    }

    /// Keep what a window had for document `doc` until one shows it again.
    pub(crate) fn park(
        &mut self,
        doc: u64,
        canvas: &crate::canvas::CanvasState,
        windows: crate::windows::Windows,
        autosave_file: AutoSaveFile,
        cloud_target: Option<crate::cloud_drive::CloudFile>,
    ) {
        let (scroll, read_first_visible) = (canvas.scroll_offset, canvas.read_first_visible.clone());
        self.parked.insert(doc, Parked { scroll, read_first_visible, windows, autosave_file, cloud_target });
    }

    /// The windows on document `doc`, kept while it isn't shown.
    pub(crate) fn parked_windows(&mut self, doc: u64) -> Option<&mut crate::windows::Windows> {
        self.parked.get_mut(&doc).map(|p| &mut p.windows)
    }

    /// Give a window what was kept for document `doc`, if anything was.
    pub(crate) fn unpark(
        &mut self,
        doc: u64,
        canvas: &mut crate::canvas::CanvasState,
        windows: &mut crate::windows::Windows,
        autosave_file: &mut AutoSaveFile,
        cloud_target: &mut Option<crate::cloud_drive::CloudFile>,
    ) {
        let Some(back) = self.parked.remove(&doc) else { return };
        canvas.request_scroll(back.scroll);
        canvas.scroll_to_caret = false;
        canvas.read_first_visible = back.read_first_visible;
        *windows = back.windows;
        *autosave_file = back.autosave_file;
        *cloud_target = back.cloud_target;
    }

    /// Where document `id` was scrolled to when the window last showed it.
    pub(crate) fn parked_scroll(&self, id: u64) -> egui::Vec2 {
        self.parked.get(&id).map(|p| p.scroll).unwrap_or_default()
    }

    /// Document `id` was scrolled to `scroll` when the window stopped showing it.
    pub(crate) fn park_scroll(&mut self, id: u64, scroll: egui::Vec2) {
        if self.session.is_open(id) && id != self.shown_document {
            self.parked.entry(id).or_default().scroll = scroll;
        }
    }

    /// AutoSave writes the document shown, so one it covers is written as it is left.
    pub(crate) fn save_before_leaving(&mut self, from: u64) {
        let target = &self.autosave_file;
        if !self.autosave || target.off || self.services.download.is_some() || target.allowed.is_none() || !self.session.document_dirty(from) {
            return;
        }
        let file = target.allowed.clone();
        let saved = self.session.with_document(from, |s| {
            let covered = s.path == file && s.path.as_ref().is_some_and(|p| keeps_everything(&p.to_string_lossy()));
            if covered { s.run("file.save", &json!({"ifUnchanged": true})).map(|_| ()) } else { Ok(()) }
        });
        if let Ok(Err(e)) | Err(e) = saved {
            // Tried again, and reported, when the document is shown.
            log::warn!("AutoSave of a document being left failed: {e}");
        }
    }

    /// Show open document `id` in the window.
    pub(crate) fn show_document(&mut self, id: u64) -> Result<(), String> {
        self.session.activate(id).map_err(|e| e.to_string())?;
        self.sync_document();
        Ok(())
    }

    /// Whether the open document `id` has changes that aren't written to a file yet, a comment's
    /// text that isn't in it, or a save the browser hasn't confirmed.
    pub(crate) fn document_unsaved(&self, id: u64) -> bool {
        self.session.document_dirty(id)
            || crate::panes::has_drafts(self, id)
            || self.saves_in_flight.iter().any(|s| s.marked_saved && s.document == id)
    }

    /// Whether an open document has work that quitting would lose.
    pub(crate) fn has_unsaved_documents(&self) -> bool {
        self.session.documents().iter().any(|d| self.document_unsaved(d.id))
    }

    /// Quitting: ask Save / Don't Save / Cancel about each document with unsaved changes, showing
    /// it: the one shown first, then the others in the order they were opened. With none left to
    /// ask about, the app quits. An answer other than Cancel comes back here.
    pub(crate) fn ask_before_quit(&mut self) {
        let shown = self.session.document_id();
        let mut unsaved: Vec<u64> = self.session.documents().iter().map(|d| d.id).filter(|d| self.document_unsaved(*d)).collect();
        unsaved.sort_by_key(|d| *d != shown);
        for id in unsaved {
            let now = self.session.with_document(id, |s| (id, s.rev())).ok();
            if now.is_some_and(|now| self.quit_unsaved.contains(&now)) {
                continue;
            }
            if self.show_document(id).is_err() {
                continue;
            }
            let name = self.prompt_name();
            self.dialog =
                Some(dialogs::Dialog::SaveChanges { name, then: "file.exit".into(), params: json!({}), document: id, message: String::new() });
            return;
        }
        self.quit_unsaved.clear();
        self.quit_requested = true;
    }

    /// File › Close, once its changes are dealt with: the document shown closes and the one opened
    /// before it shows; with no other document the app closes.
    pub(crate) fn close_shown_document(&mut self) {
        if self.session.documents().len() <= 1 {
            self.quit_requested = true;
            return;
        }
        if let Err(e) = self.session.close_document(self.session.document_id()) {
            self.status(e.to_string());
        }
        self.sync_document();
    }
}

/// The name an open document goes by in the window: the engine's title, with an untitled
/// document's `Document2` in the interface language.
pub(crate) fn display_title(d: &DocInfo) -> String {
    // X11 turns window titles into C strings, which cannot hold NUL: a title from a file's
    // properties with one crashed the app on Linux (WordCraft #3634).
    let title: String = d.title.chars().filter(|&c| c != '\0').collect();
    let one = tl!("Document1");
    match (d.untitled, one.strip_suffix('1')) {
        (Some(n), Some(stem)) if n > 1 => format!("{stem}{n}"),
        (Some(n), None) if n > 1 => format!("{one} ({n})"),
        (Some(_), _) => one.to_string(),
        (None, _) if title.is_empty() => one.to_string(),
        (None, _) => title,
    }
}

/// The most characters a file name taken from the text keeps ([`suggested_stem`]).
const SUGGESTED_MAX: usize = 50;

/// A file name from a paragraph's text, as Word suggests one for a document never saved: up to its
/// first sentence or clause end (`.`, `!`, `?`, `;`, `:` and their full-width forms) or line break,
/// without the characters a file name can't hold, white space collapsed, at most [`SUGGESTED_MAX`]
/// characters cut at a word's end (a dictionary word in Thai, which has no spaces), and no dot or
/// space at either end. `None` when nothing is left.
pub(crate) fn suggested_stem(text: &str) -> Option<String> {
    let end = |c: char| {
        matches!(
            c,
            '.' | '!'
                | '?'
                | ';'
                | ':'
                | '\n'
                | '\r'
                | '\u{0B}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{3002}'
                | '\u{FF01}'
                | '\u{FF1F}'
                | '\u{FF1B}'
                | '\u{FF1A}'
        )
    };
    let clean = |c: char| if c.is_control() || matches!(c, '\\' | '/' | '*' | '"' | '<' | '>' | '|' | doc4me_doc::para::OBJ) { ' ' } else { c };
    let kept: String = text.trim_start().split(end).next().unwrap_or("").chars().take(SUGGESTED_MAX * 40).map(clean).collect();
    let mut words = String::new();
    for w in kept.split_whitespace() {
        let room = SUGGESTED_MAX.saturating_sub(words.chars().count() + usize::from(!words.is_empty()));
        let fits = if w.chars().count() <= room { w } else { head_of_word(w, room, words.is_empty()) };
        if !fits.is_empty() {
            if !words.is_empty() {
                words.push(' ');
            }
            words.push_str(fits);
        }
        if fits.len() < w.len() {
            break;
        }
    }
    let words = words.trim_matches(|c: char| c == '.' || c.is_whitespace()).to_string();
    (!words.is_empty()).then_some(words)
}

/// The part of `w` (text without spaces) that fits in `room` characters: whole dictionary words,
/// or with `must` whole letters when it has none.
fn head_of_word(w: &str, room: usize, must: bool) -> &str {
    let limit = w.char_indices().nth(room).map_or(w.len(), |(i, _)| i);
    let cut = doc4me_doc::cluster::dictionary_breaks(w).into_iter().take_while(|&b| b <= limit).last();
    let cut = cut.or_else(|| {
        must.then(|| if doc4me_doc::cluster::is_cluster_boundary(w, limit) { limit } else { doc4me_doc::cluster::prev_cluster(w, limit) })
    });
    cut.and_then(|c| w.get(..c)).unwrap_or("")
}

/// View › Window › Switch Windows: the open documents in the order they were opened, the one shown
/// marked, those with unsaved changes with a dot. Choosing one shows it.
pub(crate) fn switch_menu(ui: &mut egui::Ui, app: &mut WordApp) {
    for d in app.session.documents() {
        let name = format!("{}{}", display_title(&d), if d.dirty { " •" } else { "" });
        if ui.add(egui::Button::selectable(d.active, name)).clicked() {
            let _ = app.run("view.switchWindows", json!({"id": d.id}));
            ui.close();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Services, dialogs::Dialog};
    use doc4me_doc::StoryRef;
    use doc4me_engine::Session;

    fn app() -> WordApp {
        WordApp::new(Session::new(doc4me_doc::Document::new()), Services::default())
    }

    fn harness(a: WordApp) -> egui_kittest::Harness<'static, WordApp> {
        egui_kittest::Harness::builder().with_size(egui::vec2(2600.0, 900.0)).build_ui_state(
            |ui, app: &mut WordApp| {
                let ctx = ui.ctx().clone();
                app.logic(&ctx);
                app.ui(ui);
            },
            a,
        )
    }

    fn text(a: &WordApp) -> String {
        a.session.doc.plain_text(StoryRef::Body).trim().to_string()
    }

    fn asks(a: &WordApp) -> bool {
        matches!(a.dialog, Some(Dialog::SaveChanges { .. }))
    }

    /// Mod+N with text typed opens a second document beside the first; Switch Windows lists both
    /// and brings the first back with its text, scrolled where it was.
    #[test]
    fn new_keeps_the_typed_document_and_switch_windows_brings_it_back() {
        use egui_kittest::kittest::Queryable;
        let mut a = app();
        a.run("text.insert", json!({"text": "First draft\n".repeat(200)})).unwrap();
        let first = a.session.document_id();
        let mut h = harness(a);
        h.run_steps(6);
        let scrolled = h.state().canvas.scroll_offset;
        assert!(scrolled.y > 100.0, "the caret at the end is in view: {scrolled:?}");
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::N);
        h.run_steps(4);
        assert_ne!(h.state().session.document_id(), first, "Mod+N shows a new document");
        assert_eq!(text(h.state()), "");
        assert!(h.state().canvas.scroll_offset.y < 1.0);
        assert!(h.state().title_stem().starts_with("Document2"), "{}", h.state().title_stem());
        h.event(egui::Event::Text("Second".into()));
        h.run_steps(2);
        assert_eq!(text(h.state()), "Second", "typing goes on in the new document");

        h.state_mut().run("ui.tab", json!({"tab": "View"})).unwrap();
        h.run_steps(4);
        let menu = h.query_all(egui_kittest::kittest::by().predicate(|n| n.label().is_some_and(|l| l.replace('\n', " ") == "Switch Windows"))).next();
        menu.expect("the Switch Windows button").click();
        h.run_steps(4);
        assert!(h.query_by_label("Document2 •").is_some(), "the new one is listed, unsaved");
        h.get_by_label("Document1 •").click();
        h.run_steps(4);
        let a = h.state();
        assert_eq!(a.session.document_id(), first);
        assert!(text(a).starts_with("First draft"));
        assert_eq!(a.session.documents().len(), 2);
        assert!((a.canvas.scroll_offset.y - scrolled.y).abs() < 1.0, "{:?} {scrolled:?}", a.canvas.scroll_offset);
        assert!(a.title_stem().starts_with("Document1"), "{}", a.title_stem());
    }

    /// A document comes back scrolled to where it was read, not to its caret.
    #[test]
    fn a_document_comes_back_at_the_place_it_was_read() {
        let mut a = app();
        a.run("text.insert", json!({"text": "First draft\n".repeat(200)})).unwrap();
        a.run("caret.docStart", json!({})).unwrap();
        let first = a.session.document_id();
        let mut h = harness(a);
        h.run_steps(6);
        for zoom in [100.0, 60.0] {
            h.state_mut().run("view.zoom", json!({"value": zoom})).unwrap();
            h.run_steps(3);
            h.state_mut().canvas.request_scroll(egui::vec2(0.0, 700.0));
            h.run_steps(3);
            let scrolled = h.state().canvas.scroll_offset;
            assert!(scrolled.y > 300.0, "{scrolled:?}");
            h.state_mut().run("file.new", json!({})).unwrap();
            h.run_steps(4);
            assert_ne!(h.state().session.document_id(), first);
            h.state_mut().show_document(first).unwrap();
            h.run_steps(4);
            assert_eq!(h.state().session.document_id(), first);
            let back = h.state().canvas.scroll_offset;
            assert!((back - scrolled).length() < 1.0, "{zoom}%: {back:?} {scrolled:?}");
        }
    }

    /// Close with two documents open asks about the shown one's changes; after Don't Save the
    /// other one shows.
    #[test]
    fn close_asks_then_shows_the_other_document() {
        let mut a = app();
        a.run("text.insert", json!({"text": "Kept"})).unwrap();
        let kept = a.session.document_id();
        a.run("file.new", json!({})).unwrap();
        a.run("text.insert", json!({"text": "Dropped"})).unwrap();
        a.run("file.close", json!({})).unwrap();
        assert!(asks(&a));
        a.run("ui.saveChanges", json!({"answer": "dontSave"})).unwrap();
        let ctx = egui::Context::default();
        a.logic(&ctx);
        assert_eq!(a.session.document_id(), kept);
        assert_eq!(text(&a), "Kept");
        assert_eq!(a.session.documents().len(), 1);
        assert!(!a.quit_requested);
    }

    /// Closing the window with unsaved changes behind the shown document asks about each one,
    /// showing it; Cancel keeps the app open and forgets the answers so far.
    #[test]
    fn quitting_asks_about_every_unsaved_document() {
        let mut a = app();
        a.run("text.insert", json!({"text": "Behind"})).unwrap();
        let behind = a.session.document_id();
        a.run("file.new", json!({})).unwrap();
        a.run("text.insert", json!({"text": "Shown"})).unwrap();
        let shown = a.session.document_id();
        a.run("file.new", json!({})).unwrap();
        a.show_document(shown).unwrap();
        let ctx = egui::Context::default();
        let answer = |a: &mut WordApp, answer: &str| {
            a.run("ui.saveChanges", json!({"answer": answer})).unwrap();
            a.logic(&ctx);
        };

        assert!(!a.close_requested());
        assert_eq!((asks(&a), a.session.document_id()), (true, shown), "the one shown first");
        answer(&mut a, "dontSave");
        assert_eq!((asks(&a), a.session.document_id()), (true, behind), "then the one behind");
        answer(&mut a, "cancel");
        assert!(!a.quit_requested);
        assert_eq!(a.session.documents().len(), 3, "nothing closed");

        assert!(!a.close_requested());
        assert_eq!(a.session.document_id(), behind);
        answer(&mut a, "dontSave");
        assert_eq!((asks(&a), a.session.document_id()), (true, shown), "Cancel forgot the first answer");
        answer(&mut a, "dontSave");
        assert!(a.quit_requested && a.close_requested());
    }

    /// A request made for a document that isn't shown never acts on the one that is.
    #[test]
    fn requests_for_a_document_not_shown_leave_the_window_alone() {
        let mut a = app();
        let first = a.session.document_id();
        a.run("text.insert", json!({"text": "x"})).unwrap();
        a.run("file.new", json!({})).unwrap();
        a.session.with_document(first, |s| s.run("file.print", &json!({}))).unwrap().unwrap();
        let ctx = egui::Context::default();
        a.logic(&ctx);
        assert!(!a.ui.backstage, "Print for the other document left the window alone");
    }

    /// Everything the window keeps about a document follows it: AutoSave's file, extra windows.
    #[test]
    fn the_windows_state_of_a_document_follows_it() {
        let dir = std::env::temp_dir().join(format!("doc4me-documents-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("one.docx");
        let mut a = app();
        a.run("text.insert", json!({"text": "One "})).unwrap();
        a.run("file.save", json!({"path": path.to_string_lossy()})).unwrap();
        a.run("view.newWindow", json!({})).unwrap();
        let ctx = egui::Context::default();
        a.logic(&ctx);
        let first = a.session.document_id();
        let windows = a.windows.others.len();
        assert!(a.autosaves() && windows > 0);
        a.run("text.insert", json!({"text": "Two "})).unwrap();
        a.run("file.new", json!({})).unwrap();
        assert!(!a.autosaves() && a.windows.others.is_empty(), "the new document has neither");
        assert!(!a.session.document_dirty(first), "AutoSave wrote the document as it was left");
        a.show_document(first).unwrap();
        assert!(a.autosaves());
        assert_eq!(a.windows.others.len(), windows);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn untitled_names_count_up() {
        let mut a = app();
        a.run("file.new", json!({"replaceBlank": true})).unwrap();
        a.run("file.new", json!({})).unwrap();
        let titles: Vec<_> = a.session.documents().iter().map(display_title).collect();
        assert_eq!(titles, ["Document1", "Document2"]);
        assert_eq!(a.title_stem(), "Document2");
    }
}
