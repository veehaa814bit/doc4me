//! File dialogs (Open, Save As, Export, Insert/Change Picture) that don't freeze the window (#94).
//!
//! A host with [`Services::file_dialog`](crate::Services::file_dialog) shows the native dialog
//! without blocking the UI thread and sends the answer back later; [`WordApp::logic`] picks it up
//! on a later frame and finishes what the dialog was for (open the file, save and carry on with a
//! pending New/Open/Close, export, insert the picture). A host with only the blocking
//! `pick_open` / `pick_save` gets the same follow-up straight away. One dialog at a time: asking
//! for another while one is open does nothing.
//!
//! When the host can't show a system dialog at all (a Linux desktop with neither a file chooser
//! portal nor zenity, #576) it answers with an error, and the app finishes the job in its own
//! [`file_browser`](crate::file_browser) instead.

use std::sync::mpsc::{Receiver, TryRecvError};

use serde_json::{Value, json};

use crate::WordApp;

/// A file dialog the app asks the host to show ([`Services::file_dialog`](crate::Services::file_dialog)).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileDialogRequest {
    /// Pick a file to open; `purpose` says what for (`document`, `picture`, `recipients`, `font`), as for
    /// `pick_open`.
    /// `dir` is the folder the dialog starts in (`None`: the system's choice).
    Open { purpose: String, dir: Option<String> },
    /// Pick one file or several (Add Font): the answer has every path.
    OpenMany { purpose: String, dir: Option<String> },
    /// Pick a path to save to, given a suggested file name and the file types there are to choose from
    /// ([`save_filters`]).
    Save { name: String, dir: Option<String>, types: SaveTypes },
}

/// The file types a Save dialog offers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveTypes {
    /// Every format a document is saved or exported in.
    Documents,
    /// The document templates.
    Templates,
    /// Only what the suggested name is: a picture, an attached file or a PDF keeps its own type.
    Own,
}

/// A name for each format a document is saved in, and its endings.
const SAVE_NAMES: [(&str, &[&str]); 17] = [
    ("Word document (*.docx)", &["docx"]),
    ("Word Macro-Enabled Document (*.docm)", &["docm"]),
    ("Word Template (*.dotx)", &["dotx"]),
    ("Word Macro-Enabled Template (*.dotm)", &["dotm"]),
    ("PDF document (*.pdf)", &["pdf"]),
    ("Plain text (*.txt)", &["txt"]),
    ("Markdown (*.md)", &["md"]),
    ("Web page (*.html)", &["html"]),
    ("Rich Text Format (*.rtf)", &["rtf"]),
    ("OpenDocument Text (*.odt)", &["odt"]),
    ("OpenDocument Text Template (*.ott)", &["ott"]),
    ("Flat OpenDocument Text (*.fodt)", &["fodt"]),
    ("LaTeX (*.tex)", &["tex"]),
    ("Page image (*.png)", &["png"]),
    ("Page image (*.jpg, *.jpeg)", &["jpg", "jpeg"]),
    ("JSON (*.json)", &["json"]),
    ("Word XML Document (*.xml)", &["xml"]),
];

/// The "Save as type" list for the suggested `name`: one named type each, the name's own first, as a system dialog
/// gives a name typed without an ending the first one's. Empty: the name has no type to offer.
pub fn save_filters(name: &str, types: SaveTypes) -> Vec<(String, Vec<String>)> {
    let ending = std::path::Path::new(name).extension().and_then(|e| e.to_str()).unwrap_or_default().to_ascii_lowercase();
    let named = |(label, endings): &(&str, &[&str])| (tl!(label).to_string(), endings.iter().map(|e| (*e).to_string()).collect::<Vec<_>>());
    if types == SaveTypes::Own {
        if ending.is_empty() {
            return Vec::new();
        }
        let own = SAVE_NAMES.iter().find(|(_, e)| e.contains(&ending.as_str())).map_or_else(|| (format!("*.{ending}"), vec![ending.clone()]), named);
        return vec![own, (tl!("All files").to_string(), vec!["*".into()])];
    }
    let offered = |e: &[&str]| types == SaveTypes::Documents || e.iter().any(|e| ["dotx", "dotm", "ott"].contains(e));
    let mut list: Vec<_> = SAVE_NAMES.iter().filter(|(_, e)| offered(e)).map(named).collect();
    let first = list.iter().position(|(_, e)| e.contains(&ending)).unwrap_or_default();
    if let Some(suggested) = list.get_mut(..=first) {
        suggested.rotate_right(1);
    }
    list
}

/// The host's answer to a [`FileDialogRequest`]: the picked paths (one, but for `OpenMany`), none
/// when the user cancelled, or an error when no system dialog could be shown (the app then shows
/// its own).
pub type FileDialogAnswer = Result<Vec<String>, String>;

/// Most fonts added in one go; the rest of a larger choice is left out, and the status bar says so.
pub(crate) const MAX_FONTS_PER_PICK: usize = 2000;

use crate::paste_picture::IMAGE_EXTS as PICTURES;
const DOCUMENTS: &[&str] =
    &["docx", "docm", "dotx", "dotm", "doc", "dot", "odt", "ott", "fodt", "rtf", "txt", "md", "html", "htm", "mht", "mhtml", "tex", "json", "xml"];

/// The file types Open offers, as (label, extensions; `*` is any file): pictures for Insert/Change
/// Picture, recipient lists for Select Recipients › Use an Existing List…, documents otherwise.
/// The host's system dialog and the built-in browser offer the same.
pub fn open_filters(purpose: &str) -> &'static [(&'static str, &'static [&'static str])] {
    match purpose {
        "picture" => &[("Pictures", PICTURES)],
        "model3d" => &[("3D Models", doc4me_engine::model3d::EXTENSIONS)],
        "stamps" => &[("Stamps", &[doc4me_engine::cmd::stamps::FILE_EXT])],
        "font" => &[("Fonts", doc4me_fonts::FONT_FILE_EXTS)],
        "sources" => &[("Bibliography sources", &["xml"]), ("All files", &["*"])],
        "recipients" => &[("Recipient lists", &["csv", "tsv", "txt", "xlsx", "xlsm", "xls", "ods"]), ("All files", &["*"])],
        _ => &[("Documents", DOCUMENTS), ("Word document", &["docx"]), ("All files", &["*"])],
    }
}

/// What to do with the path picked in a dialog.
pub(crate) enum AfterPick {
    /// Open the picked document.
    OpenDocument,
    /// Insert the picked picture, or replace the pending Change Picture target.
    Picture,
    /// Insert the picked 3D model (Insert › 3D Models).
    Model3d,
    /// Insert the contents of the picked document at the caret (Insert › Text from File).
    TextFromFile,
    /// Save the document there, then carry on.
    SaveAs(AfterSave),
    /// Save a copy there in this format (`pdf`, `docx`, `png`, `jpg`…).
    Export { ext: String },
    /// Fill the page behind the text with the picked picture (Design › Page Color › Picture).
    PagePicture,
    /// Save the selected picture there in its original image format.
    SavePicture,
    /// Write these bytes there (a QR code saved as a file).
    SaveBytes { bytes: Vec<u8> },
    /// Save this embedded object's file there, whatever is selected by then.
    SaveEmbedded { file: doc4me_engine::cmd::objects::EmbeddedFile },
    /// Add the sources of the picked Word bibliography file (Manage Sources › Import).
    Sources,
    /// Write the person's own stamps there (Insert › Stamp › Export My Stamps).
    ExportStamps,
    /// Add the stamps in the picked file to the person's own (Insert › Stamp › Import Stamps).
    ImportStamps,
    /// Save the document there as a template (`.dotx` unless the name says otherwise).
    SaveTemplate,
    /// Write the PDF of these print settings there (File › Print › Save these pages as PDF).
    PrintPdf { document: u64, settings: Value },
    /// Load the picked CSV/TSV/text file or spreadsheet as the mail-merge recipients (#240, #334).
    Recipients,
    /// Add the picked font file (#582).
    Font,
    /// Hand the picked path to the open dialog (`WordApp::dialog_pick`): Templates and Add-ins,
    /// Organizer (#377).
    ForDialog,
    /// Put the picked document into the Compare dialog (original or revised, #412).
    ComparePath { revised: bool },
}

/// What to do once Save As has written the document.
pub(crate) enum AfterSave {
    Nothing,
    /// The AutoSave switch asked for the save: turn AutoSave on.
    AutoSave,
    /// "Save changes?" answered Save: run the command it held back (New, Open, Close…), as long as
    /// the document is safely written and is still the one the prompt asked about.
    Continue {
        then: String,
        params: Value,
        document: u64,
    },
}

/// A dialog the host is showing; the answer arrives on `rx` (`None`: cancelled).
pub(crate) struct PendingDialog {
    rx: Receiver<FileDialogAnswer>,
    req: FileDialogRequest,
    after: AfterPick,
    /// The folders of the agent whose input asked for the file: its answer comes on a later frame.
    roots: Option<std::sync::Arc<doc4me_engine::file_access::AutomationRoots>>,
}

/// How asking for a file went.
pub(crate) enum Asked {
    /// Another file dialog is still open; nothing happened.
    Busy,
    /// The host shows the dialog; the answer is handled on a later frame.
    Pending,
    /// The host answered straight away and the follow-up ran.
    Done(Result<Value, String>),
}

impl WordApp {
    /// Whether a file dialog is open (its answer hasn't arrived yet), the host's or the built-in one.
    pub fn file_dialog_open(&self) -> bool {
        self.file_dialog.is_some() || self.file_browser_open()
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn file_browser_open(&self) -> bool {
        self.file_browser.open.is_some()
    }

    #[cfg(target_arch = "wasm32")]
    pub(crate) fn file_browser_open(&self) -> bool {
        false
    }

    /// The folder the document's file is in; for one opened by a bare name, the working folder.
    pub(crate) fn document_dir(&self) -> Option<String> {
        let path = std::path::absolute(self.session.path.as_ref()?).ok()?;
        path.parent().filter(|dir| dir.is_dir()).map(|dir| dir.to_string_lossy().into_owned())
    }

    /// The folder of the person's own templates: the one in File Locations while it can be used,
    /// else the app's own, which is made when a template is first saved.
    pub fn user_templates_dir(&self) -> Option<String> {
        let saved = self.session.prefs.user_templates_folder.as_deref().map(str::trim);
        saved
            .filter(|f| doc4me_engine::cmd::user_templates::check_dir(f).is_ok() && std::path::Path::new(f).is_dir())
            .map(str::to_string)
            .or_else(|| self.services.templates_dir.as_ref().map(|d| d.to_string_lossy().into_owned()))
    }

    /// The request with the folder it starts in: a save beside the document's own file, else the
    /// folders of File › Options › Advanced › File Locations: Documents for documents, templates
    /// and recipient lists, Pictures for pictures. A folder already given, or none set, is left as
    /// it is.
    pub(crate) fn with_start_dir(&self, req: FileDialogRequest) -> FileDialogRequest {
        let prefs = &self.session.prefs;
        let usable = |d: &Option<String>| d.clone().filter(|d| std::path::Path::new(d).is_dir());
        match req {
            FileDialogRequest::Open { purpose, dir: None } => {
                let dir = match purpose.as_str() {
                    "picture" | "model3d" => usable(&prefs.pictures_dir),
                    "document" | "template" | "recipients" => usable(&prefs.documents_dir),
                    _ => None,
                };
                FileDialogRequest::Open { purpose, dir }
            }
            FileDialogRequest::Save { name, dir: None, types } => {
                FileDialogRequest::Save { name, dir: self.document_dir().or_else(|| usable(&prefs.documents_dir)), types }
            }
            req => req,
        }
    }

    /// Ask the host for a file and do `after` with the answer: now for a blocking dialog, on a
    /// later frame for an asynchronous one. Ignored while another dialog is open.
    pub(crate) fn ask_file(&mut self, req: FileDialogRequest, after: AfterPick) -> Asked {
        let req = self.with_start_dir(req);
        if self.file_dialog_open() {
            log::debug!("file dialog already open; ignoring {req:?}");
            self.status(tl!("A file dialog is already open."));
            return Asked::Busy;
        }
        self.pick_document = Some(self.session.document_id());
        if let Some(show) = &self.services.file_dialog {
            let rx = show(req.clone());
            self.file_dialog = Some(PendingDialog { rx, req, after, roots: doc4me_engine::file_access::current() });
            // A host that answered at once (or failed to show anything) is handled right away.
            return self.poll_file_dialog().map_or(Asked::Pending, Asked::Done);
        }
        let picked = match &req {
            FileDialogRequest::Open { purpose, .. } | FileDialogRequest::OpenMany { purpose, .. } => {
                self.services.pick_open.as_ref().and_then(|f| f(purpose))
            }
            FileDialogRequest::Save { name, .. } => self.services.pick_save.as_ref().and_then(|f| f(name)),
        };
        Asked::Done(self.finish_pick(after, picked))
    }

    /// Pick up the answer of an open file dialog, if it has arrived (every frame, from `logic`),
    /// and finish what it was for. `None` while there is nothing to finish.
    pub(crate) fn poll_file_dialog(&mut self) -> Option<Result<Value, String>> {
        let answer = match self.file_dialog.as_ref().map(|d| d.rx.try_recv()) {
            None | Some(Err(TryRecvError::Empty)) => return None,
            Some(Ok(answer)) => answer,
            // The host dropped the dialog without an answer: as good as cancelled.
            Some(Err(TryRecvError::Disconnected)) => Ok(Vec::new()),
        };
        let d = self.file_dialog.take()?;
        let roots = d.roots.clone();
        doc4me_engine::file_access::confine(roots.as_ref(), || match answer {
            Ok(picked) => Some(self.finish_picks(d.after, picked)),
            Err(reason) => {
                log::warn!("no system file dialog ({reason}); showing the built-in file browser");
                self.dialog_unavailable(d.req, d.after)
            }
        })
    }

    /// Treat the system dialog the host is showing as cancelled, e.g. one that never showed up.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn give_up_file_dialog(&mut self) {
        if let Some(d) = self.file_dialog.take() {
            let _ = self.finish_pick(d.after, None);
        }
    }

    /// Whether Insert › Object or Text from File waits for the system dialog to answer.
    #[cfg(all(unix, not(target_os = "macos"), not(target_arch = "wasm32")))]
    pub(crate) fn object_pick_pending(&self) -> bool {
        self.file_dialog.as_ref().is_some_and(|d| matches!(d.after, AfterPick::TextFromFile))
    }

    /// The system dialog the host is showing, if it asks for the same as `purpose` of
    /// `ui.fileBrowser`: the built-in browser then takes over what it was for.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn take_over_file_dialog(&mut self, purpose: &str) -> Option<(FileDialogRequest, AfterPick)> {
        let d = self.file_dialog.as_ref()?;
        let same = match (&d.req, &d.after) {
            (_, AfterPick::Export { .. }) => purpose == "export",
            (_, AfterPick::SaveAs(_)) => purpose == "save",
            // Opening a document doesn't take over inserting one.
            (_, AfterPick::TextFromFile) => purpose == "object",
            (FileDialogRequest::Open { purpose: asked, .. } | FileDialogRequest::OpenMany { purpose: asked, .. }, _) => asked == purpose,
            (FileDialogRequest::Save { .. }, _) => false,
        };
        self.file_dialog.take_if(|_| same).map(|d| (d.req, d.after))
    }

    /// The host couldn't show a system dialog (#576): ask in the built-in browser instead, which
    /// finishes the job later. `None` while it is open.
    #[cfg(not(target_arch = "wasm32"))]
    fn dialog_unavailable(&mut self, req: FileDialogRequest, after: AfterPick) -> Option<Result<Value, String>> {
        self.show_file_browser(req, after, true);
        None
    }

    /// The browser has no built-in file browser (it can't list the user's folders): cancelled.
    #[cfg(target_arch = "wasm32")]
    fn dialog_unavailable(&mut self, _req: FileDialogRequest, after: AfterPick) -> Option<Result<Value, String>> {
        Some(self.finish_pick(after, None))
    }

    /// [`WordApp::finish_pick`] with every path picked: only Add Font takes more than one.
    pub(crate) fn finish_picks(&mut self, after: AfterPick, mut picked: Vec<String>) -> Result<Value, String> {
        if matches!(after, AfterPick::Font) && picked.len() > 1 {
            self.pick_document = None;
            return self.add_fonts(picked.into_iter().map(|path| (path.clone(), json!({"path": path}))).collect());
        }
        let first = (!picked.is_empty()).then(|| picked.swap_remove(0));
        self.finish_pick(after, first)
    }

    /// Add font files, each as (its name or path, `font.add`'s parameters). Several at once end
    /// with one message on the status bar: how many went in, and which couldn't be read.
    pub(crate) fn add_fonts(&mut self, mut fonts: Vec<(String, Value)>) -> Result<Value, String> {
        if fonts.len() <= 1 {
            return fonts.pop().map_or_else(|| Ok(json!({"cancelled": true})), |(_, params)| self.run("font.add", params));
        }
        let skipped = fonts.len().saturating_sub(MAX_FONTS_PER_PICK);
        fonts.truncate(MAX_FONTS_PER_PICK);
        let (mut added, mut failed) = (0usize, Vec::new());
        for (path, params) in fonts {
            match self.run("font.add", params) {
                Ok(_) => added += 1,
                Err(e) => {
                    log::warn!("couldn't add font {path}: {e}");
                    failed.push(std::path::Path::new(&path).file_name().map_or(path.clone(), |n| n.to_string_lossy().into_owned()));
                }
            }
        }
        use crate::i18n::fmt;
        let mut said = if added == 1 { tl!("Added 1 font").to_string() } else { fmt(tl!("Added {n} fonts"), &[("n", &added.to_string())]) };
        if !failed.is_empty() {
            let mut names = failed.iter().take(3).cloned().collect::<Vec<_>>().join(", ");
            if failed.len() > 3 {
                names = fmt(tl!("{names} and {n} more"), &[("names", &names), ("n", &(failed.len() - 3).to_string())]);
            }
            said =
                fmt(tl!("{added}; {count} couldn't be read: {names}"), &[("added", &said), ("count", &failed.len().to_string()), ("names", &names)]);
        }
        if skipped > 0 {
            let (n, max) = (skipped.to_string(), MAX_FONTS_PER_PICK.to_string());
            said = fmt(tl!("{added}; {n} skipped (limit {max})"), &[("added", &said), ("n", &n), ("max", &max)]);
        }
        self.status(said);
        Ok(json!({"added": added, "failed": failed, "skipped": skipped}))
    }

    /// Do what the dialog was for with the picked path (`None`: the user cancelled).
    pub(crate) fn finish_pick(&mut self, after: AfterPick, picked: Option<String>) -> Result<Value, String> {
        // The answer is for the document it was asked from, though another is shown by now.
        if let Some(document) = self.pick_document.take()
            && document != self.session.document_id()
            && !matches!(after, AfterPick::OpenDocument | AfterPick::Font | AfterPick::ForDialog | AfterPick::ImportStamps | AfterPick::ExportStamps)
            && (picked.is_none() || self.show_document(document).is_err())
        {
            return Ok(json!({"cancelled": true}));
        }
        match after {
            AfterPick::OpenDocument => {
                let Some(path) = picked else { return Ok(json!({"cancelled": true})) };
                let r = self.run("file.open", json!({"path": path}));
                // A file that wouldn't open leaves File › Open there, with the reason on it.
                if r.is_ok() {
                    self.ui.backstage = false;
                }
                r
            }
            AfterPick::Picture => {
                let Some(path) = picked else {
                    self.change_picture_target = None;
                    return Ok(json!({"cancelled": true}));
                };
                self.insert_or_change_picture(json!({"path": path}))
            }
            AfterPick::PagePicture => {
                let Some(path) = picked else { return Ok(json!({"cancelled": true})) };
                self.run("design.pagePicture", json!({"path": path}))
            }
            AfterPick::SavePicture => {
                let Some(path) = picked else { return Ok(json!({"cancelled": true})) };
                self.run("picture.save", json!({"path": path}))
            }
            AfterPick::SaveBytes { bytes } => {
                let Some(path) = picked else { return Ok(json!({"cancelled": true})) };
                if let Err(e) = doc4me_engine::io::write_file(&path, &bytes) {
                    self.status(e.clone());
                    return Err(e);
                }
                self.status(crate::i18n::fmt(tl!("Saved {path}"), &[("path", &path)]));
                Ok(json!({"saved": true, "path": path, "bytes": bytes.len()}))
            }
            AfterPick::SaveEmbedded { file } => {
                let Some(path) = picked else { return Ok(json!({"cancelled": true})) };
                match doc4me_engine::cmd::objects::write_embedded(&self.session, &file, &path) {
                    Ok(()) => {
                        self.status(crate::i18n::fmt(tl!("Saved {path}"), &[("path", &path)]));
                        Ok(json!({"saved": true, "path": path, "name": file.name, "bytes": file.bytes.len()}))
                    }
                    Err(e) => {
                        let e = e.to_string();
                        self.status(e.clone());
                        Err(e)
                    }
                }
            }
            AfterPick::Sources => {
                let Some(path) = picked else { return Ok(json!({"cancelled": true})) };
                let before = self.session.doc.sources.len();
                let r = self.run("references.sources", json!({"import": path}));
                if r.is_ok() {
                    let said = match self.session.doc.sources.len().saturating_sub(before) {
                        0 => tl!("No new sources in that file").to_string(),
                        1 => tl!("Imported 1 source").to_string(),
                        n => crate::i18n::fmt(tl!("Imported {n} sources"), &[("n", &n.to_string())]),
                    };
                    self.status(said);
                }
                r
            }
            AfterPick::ExportStamps => {
                let Some(path) = picked else { return Ok(json!({"cancelled": true})) };
                let r = self.run("stamp.export", json!({"path": path}));
                if r.is_ok() {
                    self.status(crate::i18n::fmt(tl!("Exported {path}"), &[("path", &path)]));
                }
                r
            }
            AfterPick::ImportStamps => {
                let Some(path) = picked else { return Ok(json!({"cancelled": true})) };
                self.run("stamp.import", json!({"path": path}))
            }
            AfterPick::SaveTemplate => {
                let Some(mut path) = picked else { return Ok(json!({"cancelled": true})) };
                let template =
                    std::path::Path::new(&path).extension().is_some_and(|e| ["dotx", "dotm", "ott"].iter().any(|t| e.eq_ignore_ascii_case(t)));
                if !template {
                    path.push_str(".dotx");
                }
                // File › New reads the folder again.
                if let Some(ctx) = &self.ctx {
                    crate::backstage::forget_personal_templates(ctx);
                }
                self.run("file.saveAs", json!({"path": path}))
            }
            AfterPick::Model3d => {
                let Some(path) = picked else { return Ok(json!({"cancelled": true})) };
                self.run("insert.model3d", json!({"path": path}))
            }
            AfterPick::TextFromFile => {
                let Some(path) = picked else { return Ok(json!({"cancelled": true})) };
                self.run("insert.textFromFile", json!({"path": path}))
            }
            AfterPick::Font => {
                let Some(path) = picked else { return Ok(json!({"cancelled": true})) };
                self.run("font.add", json!({"path": path}))
            }
            AfterPick::ForDialog => {
                let picked = picked.filter(|p| !p.is_empty());
                let r = json!({"picked": picked});
                self.dialog_pick = picked;
                Ok(r)
            }
            AfterPick::Recipients => {
                let Some(path) = picked else { return Ok(json!({"cancelled": true})) };
                self.load_recipients(json!({"path": path}))
            }
            AfterPick::ComparePath { revised } => {
                let Some(path) = picked else { return Ok(json!({"cancelled": true})) };
                crate::dialogs_review::set_compare_path(self, revised, path);
                Ok(json!({"picked": true}))
            }
            AfterPick::Export { ext } => {
                self.export_error.clear();
                let Some(path) = picked else { return Ok(json!({"cancelled": true})) };
                // Two export types write .xml: which one is said, whatever the name or the file there.
                let xml = match ext.as_str() {
                    "xml" => Some(doc4me_engine::cmd::file::FORMAT_FLAT_OPC),
                    crate::print_page::EXPORT_WORD_2003 => Some(doc4me_engine::cmd::file::FORMAT_WORD_2003),
                    _ => None,
                };
                let named = if xml.is_some() { self.xml_name(path) } else { self.typed_name(path, &ext) };
                let path = match named {
                    Ok(path) => path,
                    Err(e) => {
                        self.export_error.clone_from(&e);
                        return Err(e);
                    }
                };
                if let Some(asked) = self.ask_radio_export(&path) {
                    return Ok(asked);
                }
                // A type chosen in the file browser goes before the one the export was asked with.
                let chosen = std::path::Path::new(&path).extension().and_then(|e| e.to_str()).map_or(ext, str::to_ascii_lowercase);
                let r = match chosen.as_str() {
                    "png" => self.run("file.exportPng", json!({"path": path})),
                    "jpg" | "jpeg" => self.run("file.exportJpeg", json!({"path": path})),
                    // A copy: the document keeps its own file and its unsaved changes.
                    "xml" if xml.is_some() => self.run("file.saveAs", json!({"path": path, "copy": true, "format": xml})),
                    _ => self.run("file.saveAs", json!({"path": path, "copy": true})),
                };
                match &r {
                    Ok(_) => self.status(crate::i18n::fmt(tl!("Exported {path}"), &[("path", &path)])),
                    Err(e) => self.export_error.clone_from(e),
                }
                r
            }
            AfterPick::PrintPdf { document, settings } => {
                self.export_error.clear();
                let Some(mut path) = picked else { return Ok(json!({"cancelled": true})) };
                if document != self.session.document_id() {
                    let error = tl!("The document changed while the file dialog was open.").to_string();
                    self.status(error.clone());
                    return Err(error);
                }
                // It is a PDF whatever ending was typed.
                let pdf = std::path::Path::new(&path).extension().is_some_and(|e| e.eq_ignore_ascii_case("pdf"));
                if !pdf && !path.is_empty() {
                    path = self.with_ending(path, "pdf").inspect_err(|e| self.export_error.clone_from(e))?;
                }
                let mut params = settings;
                params["path"] = json!(path);
                let r = self.run("file.printPdf", params);
                match &r {
                    Ok(_) => self.status(crate::i18n::fmt(tl!("Exported {path}"), &[("path", &path)])),
                    Err(e) => self.export_error.clone_from(e),
                }
                r
            }
            AfterPick::SaveAs(after) => {
                let own = self.session.path.as_ref().and_then(|p| p.extension()).and_then(|e| e.to_str()).map(str::to_ascii_lowercase);
                let own = own.filter(|e| doc4me_engine::io::SAVE_EXTS.contains(&e.as_str())).unwrap_or_else(|| "docx".into());
                // A name that can't be used is on the status bar already; it is as if the dialog
                // had been left without one.
                let picked = picked.and_then(|path| self.typed_name(path, &own).ok());
                if matches!(after, AfterSave::Nothing)
                    && let Some(asked) = picked.as_deref().and_then(|path| self.ask_radio_export(path))
                {
                    return Ok(asked);
                }
                let cancelled = picked.is_none();
                let result = picked.map(|path| self.run("file.save", json!({"path": path})));
                let saved = matches!(&result, Some(Ok(v)) if v.get("saved").and_then(Value::as_bool) == Some(true) || v.get("downloaded").is_some());
                if saved {
                    self.ui.backstage = false;
                    self.canvas.want_focus = true;
                }
                match after {
                    AfterSave::Nothing => Ok(json!({"saved": saved})),
                    AfterSave::AutoSave => {
                        if saved {
                            self.autosave = true;
                            self.session.autosave = true;
                            self.autosave_file.off = false;
                        }
                        Ok(json!({"saved": saved}))
                    }
                    AfterSave::Continue { then, params, document } => {
                        // The question comes back with the reason, so nothing is lost by a full disk.
                        if let Some(Err(e)) = &result {
                            return Err(self.save_failed(e, then, params, document));
                        }
                        // No name given: the document stays, and so does the app.
                        if cancelled {
                            self.quit_unsaved.clear();
                        }
                        if !self.safely_saved(saved) || document != self.session.document_id() {
                            return Ok(json!({"done": false}));
                        }
                        self.execute_user(&then, params).map(|r| json!({"done": true, "result": r}))
                    }
                }
            }
        }
    }

    /// Ask where to save, then save there (File › Save As).
    pub fn save_as_dialog(&mut self) {
        let _ = self.save_as(AfterSave::Nothing);
    }

    /// Ask where to save, save there, then do `after`.
    pub(crate) fn save_as(&mut self, after: AfterSave) -> Asked {
        let name = self.default_save_name();
        self.ask_file(FileDialogRequest::Save { name, dir: None, types: SaveTypes::Documents }, AfterPick::SaveAs(after))
    }

    /// File › Save As › Word Template: ask where, starting in the personal templates folder.
    pub(crate) fn save_as_template_dialog(&mut self) -> Result<Value, String> {
        let name = format!("{}.dotx", self.title_stem());
        let dir = self.user_templates_dir();
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(d) = &dir
            && !std::path::Path::new(d).is_dir()
            && let Err(e) = doc4me_engine::file_access::check_write(d).and_then(|()| std::fs::create_dir_all(d).map_err(|e| e.to_string()))
        {
            log::warn!("templates folder {d}: {e}");
        }
        let dir = dir.filter(|d| std::path::Path::new(d).is_dir());
        match self.ask_file(FileDialogRequest::Save { name, dir: dir.clone(), types: SaveTypes::Templates }, AfterPick::SaveTemplate) {
            Asked::Done(r) => r,
            Asked::Pending => Ok(json!({"pending": "saveAsTemplate", "dir": dir})),
            Asked::Busy => Ok(json!({"done": false})),
        }
    }

    /// Save this embedded file: ask where. The answer is for it, whatever is selected by then.
    pub(crate) fn save_embedded_file(&mut self, mut file: doc4me_engine::cmd::objects::EmbeddedFile) -> Result<Value, String> {
        if let Some(download) = &self.services.download {
            // A page around the app takes a file of the document's own name for the document.
            if self.session.path.as_ref().and_then(|p| p.file_name()).is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(&file.name)) {
                file.name = format!("embedded-{}", file.name);
            }
            return download(&file.name, &file.bytes).map(|()| json!({"downloaded": file.name, "bytes": file.bytes.len()}));
        }
        match self.ask_file(FileDialogRequest::Save { name: file.name.clone(), dir: None, types: SaveTypes::Own }, AfterPick::SaveEmbedded { file }) {
            Asked::Done(r) => r,
            Asked::Pending => Ok(json!({"pending": "saveEmbedded"})),
            Asked::Busy => Ok(json!({"done": false})),
        }
    }

    /// Insert › Stamp › Export My Stamps: ask where to write them (the web app downloads the file).
    pub(crate) fn export_stamps(&mut self) {
        let name = format!("stamps.{}", doc4me_engine::cmd::stamps::FILE_EXT);
        if self.services.download.is_some() {
            let Ok(r) = self.run("stamp.export", json!({})) else { return };
            let text = r.get("file").and_then(Value::as_str).unwrap_or_default();
            if let Some(Err(e)) = self.services.download.as_ref().map(|d| d(&name, text.as_bytes())) {
                self.status(e);
            }
            return;
        }
        let _ = self.ask_file(FileDialogRequest::Save { name, dir: None, types: SaveTypes::Own }, AfterPick::ExportStamps);
    }

    /// Insert › Stamp › Import Stamps: ask for a stamps file and add its stamps.
    pub(crate) fn import_stamps(&mut self) {
        let _ = self.ask_file(FileDialogRequest::Open { purpose: "stamps".into(), dir: None }, AfterPick::ImportStamps);
    }

    /// A Word file chosen for a document with radio groups: ask before writing a copy without them.
    fn ask_radio_export(&mut self, path: &str) -> Option<Value> {
        let copy = json!({"copy": true, "flattenRadioControls": true});
        if !matches!(doc4me_engine::cmd::file::radio_export_warning(&self.session.doc, path, &copy), Ok(Some(_))) {
            return None;
        }
        let (document, revision) = (self.session.document_id(), self.session.rev());
        self.ui.backstage = false;
        self.dialog = Some(crate::dialogs::Dialog::ExportRadioChoices { path: path.to_string(), document, revision });
        Some(json!({"pending": "exportRadioChoices"}))
    }

    /// The name a system file dialog gave, with `ext` when a bare name was typed (not every dialog
    /// adds one). The dialog asked about replacing the bare name only, so the name with its ending is
    /// refused when a file has it.
    fn typed_name(&mut self, path: String, ext: &str) -> Result<String, String> {
        let known = |e: &str| doc4me_engine::io::SAVE_EXTS.iter().any(|x| e.eq_ignore_ascii_case(x));
        let named = std::path::Path::new(&path).extension().and_then(|e| e.to_str());
        if path.is_empty() || named.is_some_and(known) {
            return Ok(path);
        }
        self.with_ending(path, ext)
    }

    /// The name an XML export is written under: `notes.docx` becomes `notes.xml`, and `notes.v2`
    /// (no document's ending) `notes.v2.xml`.
    fn xml_name(&mut self, path: String) -> Result<String, String> {
        let named = std::path::Path::new(&path).extension().and_then(|e| e.to_str()).unwrap_or_default();
        if path.is_empty() || named.eq_ignore_ascii_case("xml") {
            return Ok(path);
        }
        let known = ["doc", "htm"].iter().chain(doc4me_engine::io::SAVE_EXTS).any(|x| named.eq_ignore_ascii_case(x));
        let stem = if known { path.get(..path.len().saturating_sub(named.len() + 1)).unwrap_or(&path).to_string() } else { path };
        self.with_ending(stem, "xml")
    }

    /// The path with `ext` added: refused when a file of that name is there, as the file dialog asked
    /// about the name without it.
    fn with_ending(&mut self, path: String, ext: &str) -> Result<String, String> {
        let full = format!("{path}.{ext}");
        if self.services.download.is_none() && std::path::Path::new(&full).exists() {
            let error = crate::i18n::fmt(tl!("{path} already exists; choose another name"), &[("path", &full)]);
            self.status(error.clone());
            self.page_error.clone_from(&error);
            return Err(error);
        }
        Ok(full)
    }

    /// Write the Word copy, only of the document and revision the question was about.
    pub(crate) fn finish_radio_export(&mut self, document: u64, revision: u64, path: &str) {
        if (self.session.document_id(), self.session.rev()) != (document, revision) {
            self.status(tl!("The document changed. Choose Export again to confirm the current document."));
            return;
        }
        // A refusal is on the status bar already.
        if let Ok(result) = self.run("file.saveAs", json!({"path": path, "copy": true, "flattenRadioControls": true})) {
            let done = crate::i18n::fmt(tl!("Exported {path}"), &[("path", path)]);
            let warning = result
                .get("warning")
                .and_then(Value::as_str)
                .unwrap_or("Radio choices in the Word copy are locked labels. Save as ODT to keep editable groups.");
            self.status(format!("{done}. {}", tl!(warning)));
        }
    }

    /// File › Export: ask where to save a copy in this format, then write it.
    pub(crate) fn export_dialog(&mut self, ext: &str) {
        let name = format!("{}.{}", self.title_stem(), crate::print_page::export_file_ext(ext));
        let _ = self.ask_file(FileDialogRequest::Save { name, dir: None, types: SaveTypes::Documents }, AfterPick::Export { ext: ext.to_string() });
    }

    /// File › Print › Save these pages as PDF: ask where, then write the pages the print
    /// settings choose.
    pub(crate) fn print_pdf_dialog(&mut self) {
        let _ = self.pick_print_pdf();
    }

    pub(crate) fn pick_print_pdf(&mut self) -> Result<Value, String> {
        let name = format!("{}.pdf", self.title_stem());
        // The Print Markup choice of now, not of when the answer comes.
        let mut settings = self.ui.print.params();
        settings["markup"] = json!(self.session.prefs.print_markup);
        let document = self.session.document_id();
        match self.ask_file(FileDialogRequest::Save { name, dir: None, types: SaveTypes::Own }, AfterPick::PrintPdf { document, settings }) {
            Asked::Pending => Ok(json!({"pending": "printPdf"})),
            Asked::Done(result) => result,
            Asked::Busy => Err(tl!("A file dialog is already open.").to_string()),
        }
    }

    pub(crate) fn open_dialog(&mut self) {
        if let Some(f) = &self.services.open_async {
            f("document");
            return;
        }
        let _ = self.ask_file(FileDialogRequest::Open { purpose: "document".into(), dir: None }, AfterPick::OpenDocument);
    }

    /// Pick the picture behind every page (Design › Page Color › Picture).
    pub(crate) fn pick_page_picture(&mut self) {
        if let Some(f) = &self.services.open_async {
            f("pagePicture");
            return;
        }
        let _ = self.ask_file(FileDialogRequest::Open { purpose: "picture".into(), dir: None }, AfterPick::PagePicture);
    }

    /// Pick a picture for the open dialog (a QR code's logo, a watermark): it comes back through
    /// [`WordApp::dialog_pick`], or through the inbox on the web.
    pub(crate) fn pick_dialog_picture(&mut self) {
        if let Some(f) = &self.services.open_async {
            f("dialogPicture");
            return;
        }
        let _ = self.ask_file(FileDialogRequest::Open { purpose: "picture".into(), dir: None }, AfterPick::ForDialog);
    }

    /// A picture picked for a dialog came through the inbox: it goes to that dialog, and nowhere
    /// when it has been closed since.
    pub(crate) fn take_dialog_picture(&mut self, name: &str, bytes: &[u8]) {
        match &mut self.dialog {
            Some(crate::dialogs::Dialog::Watermark { form }) => form.set_picture(bytes, name),
            Some(crate::dialogs::Dialog::Insert(d)) => {
                if let crate::dialogs_insert::InsertDialog::QrCode(f) = &mut **d {
                    f.set_logo(bytes, name);
                }
            }
            _ => {}
        }
    }

    pub(crate) fn pick_picture(&mut self) {
        if let Some(f) = &self.services.open_async {
            f("picture");
            return;
        }
        let _ = self.ask_file(FileDialogRequest::Open { purpose: "picture".into(), dir: None }, AfterPick::Picture);
    }

    /// Pick a 3D model to insert (Insert › 3D Models; web: it arrives through the inbox).
    pub(crate) fn pick_model3d(&mut self) {
        if let Some(f) = &self.services.open_async {
            f("model3d");
            return;
        }
        let _ = self.ask_file(FileDialogRequest::Open { purpose: "model3d".into(), dir: None }, AfterPick::Model3d);
    }

    /// Load System Installed Fonts in the browser: those the document asks for and doesn't have first.
    pub(crate) fn load_system_fonts(&mut self) {
        let Some(load) = &self.services.load_system_fonts else {
            self.status(tl!("All system fonts are already available."));
            return;
        };
        use doc4me_engine::cmd::font::{font_key, missing_fonts};
        load(missing_fonts(&self.session.layout()).into_iter().map(|missing| font_key(&missing.font)).collect());
    }

    /// Pick a font file to add (Add Font…; web: it arrives through the inbox).
    pub(crate) fn pick_font(&mut self) {
        if let Some(f) = &self.services.open_async {
            f("font");
            return;
        }
        let _ = self.ask_file(FileDialogRequest::OpenMany { purpose: "font".into(), dir: None }, AfterPick::Font);
    }

    /// Pick a Word bibliography file whose sources to add (Manage Sources › Import).
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn pick_sources(&mut self) {
        let _ = self.ask_file(FileDialogRequest::Open { purpose: "sources".into(), dir: None }, AfterPick::Sources);
    }

    /// Pick a document to insert at the caret (Insert › Text from File).
    pub(crate) fn pick_text_from_file(&mut self) {
        let _ = self.ask_file(FileDialogRequest::Open { purpose: "document".into(), dir: None }, AfterPick::TextFromFile);
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;
    use std::sync::mpsc::{Sender, channel};

    use super::*;
    use crate::Services;
    use doc4me_engine::Session;

    const UNSAVED: &str = "My unsaved novel chapter";

    /// Dialogs the fake host was asked to show, each with the channel its answer goes through.
    type Shown = Rc<RefCell<Vec<(FileDialogRequest, Sender<FileDialogAnswer>)>>>;

    /// An app whose host shows dialogs asynchronously: nothing is answered until the test does.
    fn async_app() -> (WordApp, Shown) {
        let shown: Shown = Rc::default();
        let log = shown.clone();
        let services = Services {
            file_dialog: Some(Box::new(move |req| {
                let (tx, rx) = channel();
                log.borrow_mut().push((req, tx));
                rx
            })),
            ..Default::default()
        };
        (WordApp::new(Session::new(doc4me_doc::Document::new()), services), shown)
    }

    /// Answer the dialog the host is showing (the last one asked for).
    fn answer(shown: &Shown, picked: Option<&str>) {
        let (_, tx) = shown.borrow_mut().pop().unwrap();
        tx.send(Ok(picked.map(str::to_string).into_iter().collect())).unwrap();
    }

    fn typed(a: &mut WordApp) {
        a.run("text.insert", json!({"text": UNSAVED})).unwrap();
        assert!(a.session.dirty);
    }

    fn body_text(a: &WordApp) -> String {
        a.session.doc.plain_text(doc4me_doc::StoryRef::Body)
    }

    fn scratch(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("doc4me-ui-dialogs-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn saved_text(path: &std::path::Path) -> String {
        doc4me_engine::io::open_path(path).unwrap().plain_text(doc4me_doc::StoryRef::Body)
    }

    /// The type list has each format once under a name of its own, the suggested name's first, so a name typed without
    /// an ending gets the document's format.
    #[test]
    fn a_save_dialog_names_each_format_once() {
        let own = |name: &str, types: SaveTypes| save_filters(name, types).into_iter().map(|(_, e)| e.join(" ")).collect::<Vec<_>>();
        for (name, first) in [
            ("novel.docx", "docx"),
            ("report.odt", "odt"),
            ("annual report.PDF", "pdf"),
            ("page.jpeg", "jpg jpeg"),
            ("no ending", "docx"),
            ("a.rtf2", "docx"),
        ] {
            let list = save_filters(name, SaveTypes::Documents);
            assert_eq!(own(name, SaveTypes::Documents)[0], first);
            let mut endings: Vec<&str> = list.iter().flat_map(|(_, e)| e.iter().map(String::as_str)).collect();
            let mut all = doc4me_engine::io::SAVE_EXTS.to_vec();
            endings.sort_unstable();
            all.sort_unstable();
            assert_eq!(endings, all, "{name}");
            let mut names: Vec<&String> = list.iter().map(|(label, _)| label).collect();
            names.sort_unstable();
            names.dedup();
            assert_eq!(names.len(), list.len());
            // The rest stay in their usual order.
            assert!(
                own(name, SaveTypes::Documents)
                    .iter()
                    .filter(|e| *e != first)
                    .is_sorted_by_key(|e| { SAVE_NAMES.iter().position(|(_, n)| n.join(" ") == **e) })
            );
        }
        assert_eq!(own("Letter.ott", SaveTypes::Templates), ["ott", "dotx", "dotm"]);
        // A picture or an attached file keeps its type: Windows gives a bare name the first type's ending.
        assert_eq!(own("Budget.XLSX", SaveTypes::Own), ["xlsx", "*"]);
        assert_eq!(own("Picture.png", SaveTypes::Own), ["png", "*"]);
        assert!(own("README", SaveTypes::Own).is_empty());
    }

    /// The save picker chooses where; a separate answer agrees to losing the radio groups, and
    /// only for the document as it was when asked.
    #[test]
    fn a_word_copy_of_radio_choices_is_confirmed_first() {
        use crate::dialogs::Dialog;
        use doc4me_doc::StoryRef;
        use doc4me_doc::control::RadioState;
        let dir = std::env::temp_dir().join(format!("doc4me-radio-export-dialog-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let output = dir.join("copy.docx");
        let mut a = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::new()), crate::Services::default());
        a.run("developer.checkBox", json!({"title": "Direction"})).unwrap();
        let start = a.session.doc.control_ranges(StoryRef::Body)[0].start.clone();
        a.session.doc.control_mut(&start).unwrap().radio = Some(RadioState { form: 1, group: "Direction".into(), default_selected: false });
        let ask = |a: &mut WordApp, after: AfterPick| {
            let r = a.finish_pick(after, Some(output.to_string_lossy().into_owned())).unwrap();
            assert_eq!(r["pending"], "exportRadioChoices");
            assert!(!output.exists());
            let Some(Dialog::ExportRadioChoices { path, document, revision }) = a.dialog.take() else { panic!("no question") };
            (document, revision, path)
        };
        let (document, revision, path) = ask(&mut a, AfterPick::Export { ext: "docx".into() });
        a.run("text.insert", json!({"text": "Changed after the question"})).unwrap();
        a.finish_radio_export(document, revision, &path);
        assert!(!output.exists(), "an answer about an earlier revision writes nothing");
        let (document, revision, path) = ask(&mut a, AfterPick::SaveAs(AfterSave::Nothing));
        a.finish_radio_export(document, revision, &path);
        assert!(output.is_file());
        assert!(a.session.path.is_none(), "the copy is not the document's file");
        assert!(a.session.doc.has_radio_controls());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn text_from_file_asks_for_a_document_and_inserts_its_contents() {
        let dir = scratch("insert-text");
        let path = dir.join("section.txt");
        std::fs::write(&path, "Imported section").unwrap();
        let (mut a, shown) = async_app();
        assert_eq!(a.run("insert.textFromFile", json!({})).unwrap(), json!({"pending": "insertTextFromFile"}));
        assert_eq!(shown.borrow()[0].0, FileDialogRequest::Open { purpose: "document".into(), dir: None });
        answer(&shown, Some(&path.to_string_lossy()));
        a.logic(&egui::Context::default());
        assert_eq!(body_text(&a), "Imported section");
        assert!(!a.file_dialog_open());
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Insert › Object asks for the file whose contents go in; Cancel puts nothing there.
    #[test]
    fn insert_object_asks_for_a_file_and_inserts_its_contents() {
        let dir = scratch("insert-object");
        let path = dir.join("quote.txt");
        std::fs::write(&path, "Imported quotation").unwrap();
        let (mut a, shown) = async_app();
        for picked in [None, Some(path.to_string_lossy().into_owned())] {
            assert_eq!(a.run("insert.object", json!({})).unwrap(), json!({"pending": "insertObject"}));
            answer(&shown, picked.as_deref());
            a.poll_file_dialog().unwrap().unwrap();
            assert_eq!(a.session.dirty, picked.is_some());
        }
        assert_eq!(body_text(&a), "Imported quotation");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Save As returns at once (the UI keeps running); the frame loop saves once the answer arrives.
    #[test]
    fn save_as_answer_arriving_later_is_saved() {
        let dir = scratch("later");
        let path = dir.join("novel.docx");
        let (mut a, shown) = async_app();
        typed(&mut a);
        a.save_as_dialog();
        assert!(a.file_dialog_open());
        assert_eq!(
            shown.borrow()[0].0,
            FileDialogRequest::Save { name: "My unsaved novel chapter.docx".into(), dir: None, types: SaveTypes::Documents }
        );
        let ctx = egui::Context::default();
        let frame = |a: &mut WordApp| ctx.run_ui(egui::RawInput::default(), |ui| a.logic(ui.ctx())).drop_without_applying_deltas();
        frame(&mut a);
        assert!(a.session.dirty, "nothing saved before the user answers");
        answer(&shown, Some(&path.to_string_lossy()));
        frame(&mut a);
        assert!(!a.file_dialog_open());
        assert!(!a.session.dirty);
        assert!(saved_text(&path).contains(UNSAVED));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// #689: Save As honours the filename typed in the dialog, not just the folder: a document
    /// opened as `a/one.docx` and saved as `b/two.docx` is written there and takes that path.
    #[test]
    fn save_as_with_a_new_filename_saves_under_it() {
        let dir = scratch("rename");
        let opened = dir.join("one.docx");
        let picked = dir.join("sub").join("two.docx");
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        doc4me_engine::Session::new(doc4me_doc::Document::from_text("original"))
            .run("file.save", &json!({"path": opened.to_string_lossy()}))
            .unwrap();
        let (mut a, shown) = async_app();
        a.run("file.open", json!({"path": opened.to_string_lossy()})).unwrap();
        assert_eq!(a.session.path.as_deref(), Some(opened.as_path()));
        a.save_as_dialog();
        answer(&shown, Some(&picked.to_string_lossy()));
        let r = a.poll_file_dialog().unwrap().unwrap();
        assert_eq!(r, json!({"saved": true}), "the save-as succeeded");
        assert_eq!(a.session.path.as_deref(), Some(picked.as_path()), "the picked filename is the document's path");
        assert!(picked.is_file(), "the file is written under the picked name");
        assert!(saved_text(&picked).contains("original"));
        // F12 (file.saveAs without a path) lands in the same dialog, suggesting the new name.
        let r = a.run("file.saveAs", json!({})).unwrap();
        assert_eq!(r, json!({"saved": false}));
        assert!(a.file_dialog_open(), "F12's saveAs request opens the dialog");
        assert_eq!(
            shown.borrow()[0].0,
            FileDialogRequest::Save {
                name: "two.docx".into(),
                dir: Some(dir.join("sub").to_string_lossy().into_owned()),
                types: SaveTypes::Documents
            }
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// File › Export › Page image (*.jpg, *.jpeg): suggests a .jpg name and writes page 1 as JPEG
    /// beside the document, which keeps its own path.
    #[test]
    fn export_writes_a_jpeg_page_image() {
        let dir = scratch("export-jpeg");
        let (mut a, shown) = async_app();
        typed(&mut a);
        a.export_dialog("jpg");
        assert!(matches!(&shown.borrow()[0].0, FileDialogRequest::Save { name, .. } if name.ends_with(".jpg")));
        let picked = dir.join("page.jpg");
        answer(&shown, Some(&picked.to_string_lossy()));
        let r = a.poll_file_dialog().unwrap().unwrap();
        assert!(r["width"].as_u64().is_some_and(|w| w > 0), "{r}");
        assert!(std::fs::read(&picked).unwrap().starts_with(&[0xFF, 0xD8, 0xFF]), "a JPEG file");
        assert_eq!(a.session.path, None, "an export is a copy");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The AutoSave switch's own Save As (clicked while blocked on `Unsaved`, chrome.rs) goes
    /// through the same `AfterPick::SaveAs` arm as Backstage's, under `AfterSave::AutoSave`
    /// instead of `AfterSave::Nothing`: a write failure there must reach the status bar too
    /// (visible here, since the switch only shows while Backstage is closed), and AutoSave must
    /// stay off rather than claim coverage it doesn't have (the raw `autosave` flag defaults to
    /// `true`; what actually governs coverage is `autosaves()`, the flag plus the block).
    #[test]
    fn a_failed_autosave_switch_save_as_says_so_and_leaves_autosave_off() {
        let dir = scratch("autosave-switch-write-fails");
        let bogus = dir.join("does-not-exist").join("out.docx");
        let (mut a, shown) = async_app();
        typed(&mut a);
        assert!(matches!(a.autosave_block(), Some(crate::AutoSaveBlock::Unsaved)), "a new document blocks AutoSave until saved");
        assert!(!a.autosaves(), "blocked: AutoSave isn't covering the document yet");
        a.save_as(AfterSave::AutoSave);
        answer(&shown, Some(&bogus.to_string_lossy()));
        let r = a.poll_file_dialog().unwrap().unwrap();
        assert_eq!(r["saved"], false, "the write failed");
        assert!(!a.autosaves(), "still blocked: the save that would have lifted it never happened");
        assert!(a.session.path.is_none(), "unsaved: the write never actually landed");
        assert!(body_text(&a).contains(UNSAVED), "the document and its text are kept");
        let msg = a.status_msg.as_ref().map(|(m, _)| m.clone()).unwrap_or_default();
        assert!(!msg.is_empty(), "the failure is no longer silent");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// While a dialog is open, more Save As / Open / Export / Picture clicks don't open a second one.
    #[test]
    fn a_second_dialog_while_one_is_open_is_ignored() {
        let (mut a, shown) = async_app();
        a.save_as_dialog();
        a.save_as_dialog();
        a.open_dialog();
        a.export_dialog("pdf");
        a.pick_picture();
        assert_eq!(shown.borrow().len(), 1, "only the first dialog was shown");
        answer(&shown, None);
        a.poll_file_dialog();
        assert!(!a.file_dialog_open());
        a.open_dialog();
        assert_eq!(shown.borrow().len(), 1, "a new dialog once the first was answered");
        assert_eq!(shown.borrow()[0].0, FileDialogRequest::Open { purpose: "document".into(), dir: None });
    }

    /// "Save changes?" → Save on a new document: the held-back Close runs only once the later
    /// Save As has actually saved; a cancelled Save As cancels it.
    #[test]
    fn save_changes_waits_for_the_save_as_answer() {
        let dir = scratch("prompt");
        let path = dir.join("novel.docx");
        let (mut a, shown) = async_app();
        typed(&mut a);
        a.run("file.close", json!({})).unwrap();
        a.run("ui.saveChanges", json!({"answer": "save"})).unwrap();
        answer(&shown, None);
        a.poll_file_dialog();
        assert!(!a.quit_requested);
        assert!(body_text(&a).contains(UNSAVED), "cancelled Save As keeps the document");
        assert!(a.session.dirty);

        a.run("file.close", json!({})).unwrap();
        let r = a.run("ui.saveChanges", json!({"answer": "save"})).unwrap();
        assert_eq!(r["pending"], "saveAs");
        a.poll_file_dialog();
        assert!(!a.quit_requested, "nothing closes before the save");
        answer(&shown, Some(&path.to_string_lossy()));
        a.poll_file_dialog();
        assert!(a.quit_requested, "closed once saved");
        assert!(saved_text(&path).contains(UNSAVED));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Another document may be shown by the time the answer comes: Save As writes the document it
    /// was asked for, and an answer for one closed meanwhile does nothing.
    #[test]
    fn a_late_answer_goes_to_the_document_it_was_asked_from() {
        let dir = scratch("late-answer");
        let (mut a, shown) = async_app();
        typed(&mut a);
        let first = a.session.document_id();
        a.save_as_dialog();
        a.execute("file.new", json!({})).unwrap();
        let path = dir.join("first.docx");
        answer(&shown, Some(&path.to_string_lossy()));
        a.poll_file_dialog().unwrap().unwrap();
        assert_eq!(a.session.document_id(), first);
        assert!(saved_text(&path).contains(UNSAVED));

        a.save_as_dialog();
        a.execute("file.new", json!({})).unwrap();
        a.execute("file.closeDocument", json!({"id": first, "force": true})).unwrap();
        let gone = dir.join("gone.docx");
        answer(&shown, Some(&gone.to_string_lossy()));
        let _ = a.poll_file_dialog();
        assert!(!gone.exists(), "never the wrong document");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Desktop (#240 on #94): Use an Existing List… asks the host's file dialog for a recipient
    /// list and, once the answer arrives, loads it as the mail-merge recipients, not as a document.
    #[test]
    fn a_recipient_list_picked_later_loads_recipients() {
        let dir = scratch("recipients");
        let csv = dir.join("people.csv");
        std::fs::write(&csv, "First Name,City\nAda,London\nAlan,Wilmslow\n").unwrap();
        let (mut a, shown) = async_app();
        typed(&mut a);
        a.run("ui.openRecipientList", json!({})).unwrap();
        assert_eq!(shown.borrow()[0].0, FileDialogRequest::Open { purpose: "recipients".into(), dir: None });
        assert!(a.file_dialog_open());
        answer(&shown, Some(&csv.to_string_lossy()));
        a.poll_file_dialog().unwrap().unwrap();
        assert_eq!(a.session.merge.headers, vec!["First Name", "City"]);
        assert_eq!(a.session.merge.rows.len(), 2);
        assert!(body_text(&a).contains(UNSAVED), "the document stays open");
        // Cancelling loads nothing.
        a.run("ui.openRecipientList", json!({})).unwrap();
        answer(&shown, None);
        assert_eq!(a.poll_file_dialog().unwrap().unwrap(), json!({"cancelled": true}));
        assert_eq!(a.session.merge.rows.len(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A workbook with several sheets (#334) shows Select Table; its answer loads that sheet.
    #[test]
    fn a_workbook_with_several_sheets_asks_which_one() {
        use std::io::Write;
        let dir = scratch("workbook");
        let book = dir.join("people.ods");
        let table = |name: &str, cells: &[&str]| {
            let cells: String = cells
                .iter()
                .map(|c| {
                    format!(
                        r#"<table:table-row><table:table-cell office:value-type="string"><text:p>{c}</text:p></table:table-cell></table:table-row>"#
                    )
                })
                .collect();
            format!(r#"<table:table table:name="{name}">{cells}</table:table>"#)
        };
        let content = format!(
            r#"<office:document-content xmlns:office="o" xmlns:table="t" xmlns:text="x"><office:body><office:spreadsheet>{}{}</office:spreadsheet></office:body></office:document-content>"#,
            table("Notes", &["n"]),
            table("Guests", &["Name", "Ada", "Alan"])
        );
        let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for (name, body) in [("mimetype", "application/vnd.oasis.opendocument.spreadsheet"), ("content.xml", content.as_str())] {
            z.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(body.as_bytes()).unwrap();
        }
        std::fs::write(&book, z.finish().unwrap().into_inner()).unwrap();
        let (mut a, shown) = async_app();
        a.run("ui.openRecipientList", json!({})).unwrap();
        answer(&shown, Some(&book.to_string_lossy()));
        a.poll_file_dialog().unwrap().unwrap();
        let Some(crate::dialogs::Dialog::SelectTable { sheets, params, headers: true, .. }) = &a.dialog else { panic!("Select Table expected") };
        assert_eq!(sheets, &["Notes", "Guests"]);
        assert!(a.session.merge.headers.is_empty(), "nothing loads before a sheet is chosen");
        let mut p = params.clone();
        p["sheet"] = json!(2);
        a.load_recipients(p).unwrap();
        assert_eq!(a.session.merge.headers, vec!["Name"]);
        assert_eq!(a.session.merge.rows.len(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// #6121: a toolbar command has no path. Only the interactive request should ask for one.
    #[test]
    fn print_to_pdf_asks_for_a_path_and_keeps_the_print_settings() {
        let (mut a, files) = async_app();
        typed(&mut a);
        assert!(a.execute("file.printPdf", json!({})).is_err());
        assert!(files.borrow().is_empty());

        a.run("file.printPdf", json!({})).unwrap();
        assert_eq!(files.borrow().len(), 1);
        answer(&files, None);
        assert_eq!(a.poll_file_dialog().unwrap().unwrap()["cancelled"], true);

        let dir = scratch("toolbar-print-pdf");
        let path = dir.join("sheets.pdf");
        a.ui.print.copies = 2;
        a.run("file.printPdf", json!({})).unwrap();
        a.ui.print.copies = 1;
        answer(&files, Some(path.to_str().unwrap()));
        let result = a.poll_file_dialog().unwrap().unwrap();
        assert_eq!(result["copies"], 2);
        assert!(std::fs::read(&path).unwrap().starts_with(b"%PDF-"));
        assert!(a.session.dirty && a.session.path.is_none());
        let _ = std::fs::remove_dir_all(dir);
    }

    /// The Print Markup choice at the time the dialog opened is the one the PDF is written with.
    #[test]
    fn print_to_pdf_keeps_the_print_markup_choice_it_asked_with() {
        let (mut a, files) = async_app();
        a.session.doc.core.created = "2026-01-01T00:00:00Z".into();
        a.run("review.trackChanges", json!({"value": true})).unwrap();
        typed(&mut a);
        let settings = a.ui.print.params();
        let printed = |a: &WordApp, markup: bool| {
            let mut with = settings.clone();
            with["markup"] = json!(markup);
            a.session.print_pdf(&with).unwrap().0
        };
        let (clean, marked) = (printed(&a, false), printed(&a, true));
        assert!(drawn(&clean) != drawn(&marked), "the tracked change shows only with Print Markup");

        let dir = scratch("toolbar-print-markup");
        for (before, after, expected) in [(false, true, &clean), (true, false, &marked)] {
            let path = dir.join(format!("markup-{before}.pdf"));
            a.run("file.printMarkup", json!({"value": before})).unwrap();
            a.run("file.printPdf", json!({})).unwrap();
            a.run("file.printMarkup", json!({"value": after})).unwrap();
            answer(&files, Some(path.to_str().unwrap()));
            a.poll_file_dialog().unwrap().unwrap();
            assert!(drawn(&std::fs::read(&path).unwrap()) == drawn(expected), "Print Markup {before} when asked, {after} when answered");
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A PDF up to its dates: two made in different seconds differ from there on.
    fn drawn(pdf: &[u8]) -> &[u8] {
        let dates = pdf.windows(9).position(|w| w == b"/ModDate(").expect("the PDF has its dates");
        &pdf[..dates]
    }

    /// The answer prints the document it was asked for, though another one is shown by then.
    #[test]
    fn print_to_pdf_prints_the_document_it_was_asked_for_after_a_switch() {
        let (mut a, files) = async_app();
        typed(&mut a);
        let asked = a.session.document_id();
        a.run("file.printPdf", json!({})).unwrap();
        a.session.add_document(doc4me_doc::Document::from_text("Other document")).unwrap();
        let dir = scratch("toolbar-print-switched");
        let path = dir.join("asked.pdf");
        answer(&files, Some(path.to_str().unwrap()));
        a.poll_file_dialog().unwrap().unwrap();
        assert_eq!(a.session.document_id(), asked);
        let mut with = a.ui.print.params();
        with["markup"] = json!(false);
        assert!(drawn(&std::fs::read(&path).unwrap()) == drawn(&a.session.print_pdf(&with).unwrap().0));
        let _ = std::fs::remove_dir_all(dir);
    }
}
