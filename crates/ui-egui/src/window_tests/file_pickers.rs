//! What the app asks the system's file dialogs for, and what it does with the answer when it comes.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::mpsc::{Sender, channel};

use doc4me_doc::{Document, InlineObject, Pos, StoryRef};
use doc4me_engine::file_access::{AutomationRoots, confine};
use doc4me_engine::{Selection, Session};
use serde_json::{Value, json};

use crate::dialogs::Dialog;
use crate::file_dialogs::{AfterPick, AfterSave, FileDialogAnswer, FileDialogRequest, MAX_FONTS_PER_PICK};
use crate::print_page::EXPORT_WORD_2003;
use crate::window_app::{body_text, status_text};
use crate::{Services, WordApp};

const UNSAVED: &str = "My unsaved novel chapter";

/// The dialogs the host was asked for: every request so far, and the channel of the open one.
#[derive(Clone, Default)]
struct Host {
    asked: Rc<RefCell<Vec<FileDialogRequest>>>,
    open: Rc<RefCell<Option<Sender<FileDialogAnswer>>>>,
}

impl Host {
    fn answer(&self, paths: &[&Path]) {
        let tx = self.open.borrow_mut().take().expect("a dialog is open");
        tx.send(Ok(paths.iter().map(|p| p.to_string_lossy().into_owned()).collect())).unwrap();
    }

    fn last(&self) -> FileDialogRequest {
        self.asked.borrow().last().expect("a dialog was asked for").clone()
    }

    /// The name and folder the last dialog, a Save, starts with.
    fn saving(&self) -> (String, Option<PathBuf>) {
        let FileDialogRequest::Save { name, dir, .. } = self.last() else { panic!("{:?} isn't a Save", self.last()) };
        (name, dir.map(PathBuf::from))
    }

    fn count(&self) -> usize {
        self.asked.borrow().len()
    }
}

fn app_over(doc: Document) -> (WordApp, Host) {
    let host = Host::default();
    let log = host.clone();
    let services = Services {
        file_dialog: Some(Box::new(move |req| {
            let (tx, rx) = channel();
            log.asked.borrow_mut().push(req);
            *log.open.borrow_mut() = Some(tx);
            rx
        })),
        ..Default::default()
    };
    (WordApp::new(Session::new(doc), services), host)
}

fn app() -> (WordApp, Host) {
    app_over(Document::new())
}

fn typed(a: &mut WordApp) {
    a.run("text.insert", json!({"text": UNSAVED})).unwrap();
}

fn settled(a: &mut WordApp) -> Result<Value, String> {
    a.poll_file_dialog().expect("the answer arrived")
}

fn said(a: &WordApp) -> &str {
    status_text(a).unwrap_or_default()
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("doc4me-ui-pickers-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn saved_text(path: &Path) -> String {
    doc4me_engine::io::open_path(path).unwrap().plain_text(StoryRef::Body)
}

/// A document of the old binary kind: what matters here is its name, which nothing writes back.
const OLD_WORD: &[u8] = b"{\\rtf1 Legacy contract}";

/// Save on a document of a format that is only read asks for a .docx beside it; the file it came
/// from is never touched, and a later Save goes to the new file without asking.
#[test]
fn saving_an_old_word_file_asks_for_a_docx_and_leaves_the_original() {
    for ext in ["doc", "DOT", "Doc", "dot"] {
        let dir = scratch(&format!("old-{ext}"));
        let original = dir.join(format!("contract.{ext}"));
        std::fs::write(&original, OLD_WORD).unwrap();
        let (mut a, host) = app();
        a.run("file.open", json!({"path": original})).unwrap();
        a.run("text.insert", json!({"text": "Revised "})).unwrap();
        assert_eq!(a.run("file.save", json!({})).unwrap()["pending"], "saveAs");
        assert_eq!(host.saving(), ("contract.docx".to_string(), Some(dir.clone())));
        host.answer(&[]);
        assert_eq!(settled(&mut a).unwrap()["saved"], false);
        assert!(a.session.dirty && body_text(&a).contains("Revised"), "Cancel keeps the draft");
        assert_eq!(a.session.path.as_deref(), Some(original.as_path()));

        a.run("file.save", json!({})).unwrap();
        let saved = dir.join("revised.docx");
        host.answer(&[&saved]);
        assert_eq!(settled(&mut a).unwrap()["saved"], true);
        assert!(!a.session.dirty);
        assert!(saved_text(&saved).contains("Revised Legacy contract"));
        let asked = host.count();
        a.run("text.insert", json!({"text": "again "})).unwrap();
        assert_eq!(a.run("file.save", json!({})).unwrap()["saved"], true);
        assert_eq!(host.count(), asked, "the new file is saved without asking");
        assert_eq!(std::fs::read(&original).unwrap(), OLD_WORD);
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// Save in the Save Changes question does the same: a save that fails brings the question back with
/// the reason, a cancelled one ends the Close, and the document closes once it is saved.
#[test]
fn closing_an_old_word_file_waits_for_its_save_as() {
    let dir = scratch("old-close");
    let original = dir.join("contract.doc");
    std::fs::write(&original, OLD_WORD).unwrap();
    let (mut a, host) = app();
    a.run("file.open", json!({"path": original})).unwrap();
    a.run("text.insert", json!({"text": "Revised "})).unwrap();
    a.run("file.close", json!({})).unwrap();
    assert_eq!(a.run("ui.saveChanges", json!({"answer": "save"})).unwrap()["pending"], "saveAs");
    host.answer(&[&dir.join("missing").join("contract.docx")]);
    let error = settled(&mut a).unwrap_err();
    assert!(error.contains("still open"), "{error}");
    let Some(Dialog::SaveChanges { message, .. }) = &a.dialog else { panic!("the question comes back") };
    assert!(message.contains("still open"), "{message}");
    assert!(a.session.dirty && !a.quit_requested);

    a.run("ui.saveChanges", json!({"answer": "save"})).unwrap();
    host.answer(&[]);
    assert_eq!(settled(&mut a).unwrap()["done"], false);
    assert!(a.dialog.is_none() && a.session.dirty && !a.quit_requested, "a cancelled Save As ends the Close");

    a.run("file.close", json!({})).unwrap();
    a.run("ui.saveChanges", json!({"answer": "save"})).unwrap();
    let saved = dir.join("contract.docx");
    host.answer(&[&saved]);
    assert_eq!(settled(&mut a).unwrap()["done"], true);
    assert!(a.quit_requested, "closed once saved");
    assert!(saved_text(&saved).contains("Revised Legacy contract"));
    assert_eq!(std::fs::read(&original).unwrap(), OLD_WORD);
    let _ = std::fs::remove_dir_all(dir);
}

/// A program that saves, or names the old file itself, gets the refusal: no dialog opens for it.
#[test]
fn a_programs_save_of_an_old_word_file_never_opens_a_dialog() {
    let dir = scratch("old-program");
    let original = dir.join("contract.doc");
    std::fs::write(&original, OLD_WORD).unwrap();
    let (mut a, host) = app();
    a.run("file.open", json!({"path": original})).unwrap();
    a.run("text.insert", json!({"text": "Revised "})).unwrap();
    for refused in [a.execute("file.save", json!({})), a.run("file.save", json!({"path": original}))] {
        let error = refused.unwrap_err();
        assert!(error.contains("can't save as `.doc`"), "{error}");
    }
    assert_eq!(host.count(), 0);
    assert!(a.session.dirty);
    assert_eq!(std::fs::read(&original).unwrap(), OLD_WORD);
    let _ = std::fs::remove_dir_all(dir);
}

/// Cancelling the Save As of a quit cancels the quit: Don't Save given for another document is asked
/// again at the next one.
#[test]
fn a_cancelled_save_as_cancels_the_quit() {
    let (mut a, host) = app();
    typed(&mut a);
    a.execute("file.new", json!({})).unwrap();
    typed(&mut a);
    a.execute("file.exit", json!({})).ok();
    a.run("file.exit", json!({})).ok();
    if a.dialog.is_none() {
        a.ask_before_quit();
    }
    a.run("ui.saveChanges", json!({"answer": "dontSave"})).unwrap();
    assert!(matches!(a.dialog, Some(Dialog::SaveChanges { .. })), "the other document is asked about");
    a.run("ui.saveChanges", json!({"answer": "save"})).unwrap();
    host.answer(&[]);
    assert_eq!(settled(&mut a).unwrap()["done"], false);
    assert!(a.dialog.is_none() && !a.quit_requested);
    a.ask_before_quit();
    a.run("ui.saveChanges", json!({"answer": "dontSave"})).unwrap();
    assert!(matches!(a.dialog, Some(Dialog::SaveChanges { .. })), "both documents are asked about again");
}

/// Another file dialog is in the way of the Save As the question needs: the status bar says so.
#[test]
fn save_changes_while_a_file_dialog_is_open_says_so() {
    let (mut a, host) = app();
    typed(&mut a);
    a.open_dialog();
    a.run("file.close", json!({})).unwrap();
    assert_eq!(a.run("ui.saveChanges", json!({"answer": "save"})).unwrap()["done"], false);
    assert!(!a.quit_requested && a.session.dirty);
    assert_eq!(host.count(), 1, "nothing more was asked");
    assert!(said(&a).contains("file dialog is already open"), "{}", said(&a));
}

/// A folder that can't be written to: the reason is shown and the document stays as it was. The
/// AutoSave switch that asked stays off.
#[test]
fn a_failed_save_as_says_so_and_keeps_the_document() {
    let dir = scratch("fails");
    let bogus = dir.join("does-not-exist").join("out.docx");
    for after in [AfterSave::Nothing, AfterSave::AutoSave] {
        let (mut a, host) = app();
        typed(&mut a);
        a.run("ui.backstage", json!({"value": true, "page": "saveAs"})).unwrap();
        a.save_as(after);
        host.answer(&[&bogus]);
        assert_eq!(settled(&mut a).unwrap()["saved"], false);
        assert!(a.ui.backstage && a.session.dirty && a.session.path.is_none());
        assert!(body_text(&a).contains(UNSAVED));
        assert!(!said(&a).is_empty(), "the reason is shown");
        assert!(!a.autosaves(), "AutoSave has no file to write");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// Save As, Export and Print to PDF start in the open document's folder: also for one opened by a
/// bare name, which is in the working folder. A document that was never saved names none.
#[test]
fn saves_start_beside_the_open_document() {
    let dir = scratch("beside");
    let opened = dir.join("one.docx");
    Session::new(Document::from_text("original")).run("file.save", &json!({"path": opened})).unwrap();
    let (mut a, host) = app();
    a.run("file.open", json!({"path": opened})).unwrap();
    for (ask, name) in [
        (WordApp::save_as_dialog as fn(&mut WordApp), "one.docx"),
        (|a| a.export_dialog("pdf"), "one.pdf"),
        (|a| a.export_dialog(EXPORT_WORD_2003), "one.xml"),
    ] {
        ask(&mut a);
        assert_eq!(host.saving(), (name.to_string(), Some(dir.clone())));
        host.answer(&[]);
        let _ = settled(&mut a);
    }
    a.session.path = Some("one.docx".into());
    a.save_as_dialog();
    assert_eq!(host.saving().1, Some(std::env::current_dir().unwrap()));

    let (mut fresh, host) = app();
    typed(&mut fresh);
    fresh.save_as_dialog();
    assert_eq!(host.saving(), (format!("{UNSAVED}.docx"), None));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Save as Word Template starts in the app's own templates folder, made on first use, and what is
/// saved there is on File › New. A folder of File › Options is used instead while it is there.
#[test]
fn templates_are_kept_in_the_apps_own_folder() {
    let dir = scratch("templates");
    let own = dir.join("Templates");
    let (mut a, host) = app();
    a.services.templates_dir = Some(own.clone());
    typed(&mut a);
    a.run("ui.saveAsTemplate", json!({})).unwrap();
    assert!(own.is_dir(), "made on first use");
    let (name, start) = host.saving();
    assert!(name.ends_with(".dotx"), "{name}");
    assert_eq!(start, Some(own.clone()));
    let path = own.join("Memo.dotx");
    host.answer(&[&path]);
    settled(&mut a).unwrap();
    assert!(saved_text(&path).contains(UNSAVED));

    let chosen = dir.join("Chosen");
    std::fs::create_dir_all(&chosen).unwrap();
    a.run("file.options", json!({"userTemplatesFolder": chosen})).unwrap();
    assert_eq!(a.user_templates_dir().map(PathBuf::from), Some(chosen));
    for gone in [r"\\host\share".to_string(), "//host/share".into(), own.join("gone").to_string_lossy().into_owned(), "relative".into()] {
        a.session.prefs.user_templates_folder = Some(gone.clone());
        assert_eq!(a.user_templates_dir().map(PathBuf::from), Some(own.clone()), "{gone}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// File › New lists the app's own templates folder, and a template saved while it is open.
#[test]
fn new_shows_the_templates_that_were_saved() {
    use crate::window_app::harness;
    use crate::window_rig::frames;
    use egui_kittest::kittest::Queryable as _;
    let dir = scratch("new-page");
    let (mut a, host) = app();
    a.services.templates_dir = Some(dir.clone());
    let mut h = harness(a);
    h.state_mut().run("ui.backstage", json!({"value": true, "page": "new"})).unwrap();
    frames(&mut h, 3);
    let card = |h: &egui_kittest::Harness<'_, WordApp>| h.query_by_role_and_label(egui::accesskit::Role::Button, "Team memo").is_some();
    assert!(!card(&h));
    h.state_mut().run("ui.saveAsTemplate", json!({})).unwrap();
    host.answer(&[&dir.join("Team memo.dotx")]);
    frames(&mut h, 3);
    h.state_mut().run("ui.backstage", json!({"value": true, "page": "new"})).unwrap();
    frames(&mut h, 3);
    assert!(card(&h), "listed without Refresh");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Two export types write .xml: the one chosen is what is written, over a file of the other kind
/// too; a name without the ending gets it, and one that is then taken is refused.
#[test]
fn both_xml_exports_write_their_own_kind() {
    let dir = scratch("xml");
    let (mut a, _) = app();
    typed(&mut a);
    let export = |a: &mut WordApp, ext: &str, name: &str| {
        a.finish_pick(AfterPick::Export { ext: ext.into() }, Some(dir.join(name).to_string_lossy().into_owned()))
    };
    let text = |name: &str| std::fs::read_to_string(dir.join(name)).unwrap();
    export(&mut a, EXPORT_WORD_2003, "letter.xml").unwrap();
    assert!(text("letter.xml").contains("w:wordDocument"));
    export(&mut a, "xml", "letter.xml").unwrap();
    assert!(text("letter.xml").contains("pkg:package") && !text("letter.xml").contains("w:wordDocument"));

    export(&mut a, "xml", "bare").unwrap();
    assert!(text("bare.xml").contains("pkg:package"));
    assert!(export(&mut a, "xml", "bare").is_err(), "nobody was asked about replacing bare.xml");
    export(&mut a, "xml", "notes.docx").unwrap();
    assert!(dir.join("notes.xml").is_file() && !dir.join("notes.docx").exists());
    export(&mut a, "xml", "notes.v2").unwrap();
    assert!(dir.join("notes.v2.xml").is_file());
    for (ext, marker) in [("xml", "pkg:package"), (EXPORT_WORD_2003, "w:wordDocument")] {
        export(&mut a, ext, ".docx").unwrap();
        assert!(text(".docx.xml").contains(marker), "{ext}");
        std::fs::remove_file(dir.join(".docx.xml")).unwrap();
    }
    assert!(a.session.dirty && a.session.path.is_none(), "copies: the document has no file still");
    let _ = std::fs::remove_dir_all(&dir);
}

/// An export is a copy in any type: the document keeps its file and its unsaved changes, and Save
/// still writes the original.
#[test]
fn an_export_keeps_the_documents_own_file() {
    let dir = scratch("copy");
    for ext in ["docx", "odt", "rtf"] {
        let original = dir.join(format!("a-{ext}.docx"));
        let (mut a, _) = app();
        a.run("text.insert", json!({"text": "first"})).unwrap();
        a.run("file.save", json!({"path": original})).unwrap();
        a.run("text.insert", json!({"text": " edited"})).unwrap();
        let copy = dir.join(format!("copy.{ext}"));
        a.finish_pick(AfterPick::Export { ext: ext.into() }, Some(copy.to_string_lossy().into_owned())).unwrap();
        assert_eq!(saved_text(&copy), "first edited", "{ext}");
        assert_eq!(a.session.path.as_deref(), Some(original.as_path()), "{ext}");
        assert!(a.session.dirty, "{ext}");
        a.run("file.save", json!({})).unwrap();
        assert_eq!(saved_text(&original), "first edited", "{ext}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// The built-in browser takes over the dialog that never showed up, and does what it was for: an
/// export keeps its type, and an answer for another document's question isn't given to this one.
#[test]
fn the_built_in_browser_goes_on_with_the_dialog_that_was_asked_for() {
    let dir = scratch("take-over");
    let (mut a, _) = app();
    typed(&mut a);
    a.export_dialog(EXPORT_WORD_2003);
    a.file_browser.last_dir = Some(dir.clone());
    a.run("ui.fileBrowser", json!({"purpose": "export"})).unwrap();
    let b = a.file_browser.open.as_mut().expect("the browser is open");
    b.name = "letter".into();
    let crate::file_browser::Step::Pick(path) = b.accept() else { panic!("a pick") };
    assert_eq!(path, dir.join("letter.xml"));
    a.close_file_browser(vec![path.clone()]);
    assert!(std::fs::read_to_string(&path).unwrap().contains("w:wordDocument"), "the type asked for");
    let _ = std::fs::remove_dir_all(&dir);
}

/// File › Open › Browse in Doc4Me… opens the file, even while Insert › Object waits for its own;
/// Continue Insert Object… goes on with that one.
#[test]
fn browse_opens_a_file_while_insert_object_waits_for_one() {
    let dir = scratch("browse-object");
    let path = dir.join("other.docx");
    std::fs::write(&path, doc4me_engine::io::save_bytes("other.docx", &Document::from_text("Another file")).unwrap()).unwrap();
    for object in [false, true] {
        let (mut a, _) = app();
        typed(&mut a);
        let first = a.session.document_id();
        a.run("insert.object", json!({})).unwrap();
        assert!(a.object_pick_pending());
        a.run("ui.fileBrowser", if object { json!({"purpose": "object"}) } else { json!({}) }).unwrap();
        assert!(a.file_browser.open.is_some() && !a.object_pick_pending());
        a.close_file_browser(vec![path.clone()]);
        assert_eq!(a.session.document_id() == first, object, "object: {object}");
        assert!(body_text(&a).contains("Another file"));
        assert_eq!(body_text(&a).contains(UNSAVED), object, "object: {object}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// Manage Sources › Import adds the sources of a Word bibliography file and says how many; the same
/// file again adds none.
#[test]
fn an_imported_sources_file_adds_its_sources() {
    let dir = scratch("sources");
    let xml = dir.join("Sources.xml");
    let one = |tag: &str| format!("<b:Source><b:Tag>{tag}</b:Tag><b:SourceType>Book</b:SourceType><b:Title>{tag} title</b:Title></b:Source>");
    let write = |tags: &[&str]| {
        let body: String = tags.iter().map(|t| one(t)).collect();
        let ns = "http://schemas.openxmlformats.org/officeDocument/2006/bibliography";
        std::fs::write(&xml, format!("<b:Sources xmlns:b=\"{ns}\">{body}</b:Sources>")).unwrap();
    };
    let (mut a, host) = app();
    let import = |a: &mut WordApp| {
        a.pick_sources();
        assert_eq!(host.last(), FileDialogRequest::Open { purpose: "sources".into(), dir: None });
        host.answer(&[&xml]);
        settled(a).unwrap();
        said(a).to_string()
    };
    write(&["Riv21"]);
    assert_eq!(import(&mut a), "Imported 1 source");
    assert_eq!(import(&mut a), "No new sources in that file");
    write(&["Riv21", "Oak19", "Elm03"]);
    assert_eq!(import(&mut a), "Imported 2 sources");
    assert_eq!(a.session.doc.sources.len(), 3);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The bundled face `file` of family `original` under another name of the same length, so it is a
/// font the database doesn't have.
fn renamed_font(family: &str) -> Vec<u8> {
    const ORIGINAL: &str = "JetBrains Mono";
    assert_eq!(family.len(), ORIGINAL.len());
    let mut data = std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/fonts/JetBrainsMono-Regular.ttf")).unwrap();
    let utf16 = |s: &str| s.encode_utf16().flat_map(u16::to_be_bytes).collect::<Vec<u8>>();
    for (from, to) in [(utf16(ORIGINAL), utf16(family)), (ORIGINAL.as_bytes().to_vec(), family.as_bytes().to_vec())] {
        let mut i = 0;
        while let Some(at) = data.get(i..).and_then(|d| d.windows(from.len()).position(|w| w == from)) {
            data[i + at..i + at + to.len()].copy_from_slice(&to);
            i += at + to.len();
        }
    }
    data
}

/// Add Font takes several files at once: every font that can be read goes in, and one message says
/// how many did and which didn't.
#[test]
fn add_font_takes_every_file_picked() {
    const NAMES: [&str; 2] = ["Dmpick Alpha 1", "Dmpick Bravo 2"];
    let dir = scratch("fonts");
    let (alpha, junk, bravo) = (dir.join("Alpha.ttf"), dir.join("Junk.ttf"), dir.join("Bravo.ttf"));
    std::fs::write(&alpha, renamed_font(NAMES[0])).unwrap();
    std::fs::write(&bravo, renamed_font(NAMES[1])).unwrap();
    std::fs::write(&junk, b"this is not a font").unwrap();
    let (mut a, host) = app();
    a.pick_font();
    assert_eq!(host.last(), FileDialogRequest::OpenMany { purpose: "font".into(), dir: None });
    host.answer(&[&alpha, &junk, &bravo]);
    let r = settled(&mut a).unwrap();
    assert_eq!((&r["added"], &r["failed"]), (&json!(2), &json!(["Junk.ttf"])));
    assert_eq!(said(&a), "Added 2 fonts; 1 couldn't be read: Junk.ttf");
    let list = a.run("font.list", json!({"all": true})).unwrap()["families"].clone();
    for family in NAMES {
        assert!(list.as_array().unwrap().iter().any(|f| f == family), "{family} was added");
        a.run("font.remove", json!({"family": family})).unwrap();
    }
    // One that can't be read says why, and a cancelled dialog adds nothing.
    a.pick_font();
    host.answer(&[&junk]);
    assert!(settled(&mut a).is_err());
    a.pick_font();
    host.answer(&[]);
    assert_eq!(settled(&mut a).unwrap(), json!({"cancelled": true}));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A huge choice is cut off, and the message counts what it doesn't name.
#[test]
fn a_huge_choice_of_fonts_is_cut_off() {
    let (mut a, _) = app();
    let fonts = |n: usize| (0..n).map(|i| format!("/nonexistent/f{i}.ttf")).map(|p| (p.clone(), json!({"path": p}))).collect();
    a.add_fonts(fonts(5)).unwrap();
    assert_eq!(said(&a), "Added 0 fonts; 5 couldn't be read: f0.ttf, f1.ttf, f2.ttf and 2 more");
    let r = a.add_fonts(fonts(MAX_FONTS_PER_PICK + 50)).unwrap();
    assert_eq!(r["failed"].as_array().map(Vec::len), Some(MAX_FONTS_PER_PICK));
    assert_eq!(r["skipped"], 50);
    assert_eq!(said(&a), "Added 0 fonts; 2000 couldn't be read: f0.ttf, f1.ttf, f2.ttf and 1997 more; 50 skipped (limit 2000)");
}

/// A file dialog opened inside an agent's folders keeps to them when its answer comes, which is
/// frames later: outside them nothing is written.
#[test]
fn a_dialog_an_agent_opened_keeps_to_its_folders() {
    let dir = scratch("agent");
    let inside = dir.join("agents");
    std::fs::create_dir_all(&inside).unwrap();
    let roots = AutomationRoots::new(Some(&inside), Some(&inside)).unwrap();
    let (mut a, host) = app();
    typed(&mut a);
    let outside = dir.join("outside.docx");
    confine(roots.as_ref(), || a.save_as_dialog());
    host.answer(&[&outside]);
    assert_eq!(settled(&mut a).unwrap()["saved"], false);
    assert!(!outside.exists(), "refused outside the agent's folder");
    let kept = inside.join("kept.docx");
    confine(roots.as_ref(), || a.save_as_dialog());
    host.answer(&[&kept]);
    assert_eq!(settled(&mut a).unwrap()["saved"], true);
    assert!(kept.is_file());
    let _ = std::fs::remove_dir_all(&dir);
}

/// A document whose first paragraph holds an embedded file for each `(part, bytes)`.
fn with_embedded(files: &[(&str, &[u8])]) -> Document {
    use doc4me_doc::graphic::{Embedded, EmbeddedRef};
    let mut d = Document::new();
    for (i, (part, bytes)) in files.iter().enumerate() {
        d.passthrough.insert((*part).into(), Arc::new(bytes.to_vec()));
        let refs = vec![EmbeddedRef { id: "rId2".into(), kind: "http://x/relationships/package".into(), target: (*part).into(), external: false }];
        let object = InlineObject::Image {
            media: String::new(),
            w: 72.0,
            h: 36.0,
            alt: String::new(),
            float: Default::default(),
            crop: [0.0; 4],
            ole: Some(Arc::new(Embedded { refs, ..Default::default() })),
            video: None,
        };
        d.insert_object(&Pos::body(0, i * OBJ), object, &Default::default()).unwrap();
    }
    d
}

const OBJ: usize = doc4me_doc::para::OBJ.len_utf8();

fn select_object(a: &mut WordApp, n: usize) {
    a.session.set_selection(Selection { anchor: Pos::body(0, n * OBJ), focus: Pos::body(0, (n + 1) * OBJ) });
}

const SHEETS: [(&str, &[u8]); 2] = [("word/embeddings/first.xlsx", b"first workbook"), ("word/embeddings/second.xlsx", b"second workbook")];

/// Save Embedded File As writes the file it was asked about, although another object is selected
/// by the time the folder is chosen; from the command, and from the question a double-click asks.
#[test]
fn the_embedded_file_saved_is_the_one_asked_about() {
    let dir = scratch("embedded");
    let (mut a, host) = app_over(with_embedded(&SHEETS));
    let path = dir.join("saved.xlsx");
    select_object(&mut a, 0);
    a.run("object.saveEmbedded", json!({})).unwrap();
    assert_eq!(host.saving().0, "first.xlsx");
    select_object(&mut a, 1);
    host.answer(&[&path]);
    assert_eq!(settled(&mut a).unwrap()["saved"], true);
    assert_eq!(std::fs::read(&path).unwrap(), b"first workbook");

    select_object(&mut a, 0);
    assert_eq!(a.run("ui.embeddedFile", json!({})).unwrap()["name"], "first.xlsx");
    select_object(&mut a, 1);
    a.run("ui.embeddedFile", json!({"answer": "saveAs"})).unwrap();
    assert_eq!(host.saving().0, "first.xlsx");
    let path = dir.join("asked.xlsx");
    host.answer(&[&path]);
    settled(&mut a).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), b"first workbook");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The embedded file is never written over the document it is in, however its path is spelled.
#[test]
fn an_embedded_file_never_replaces_the_open_document() {
    let dir = scratch("embedded-over");
    let document = dir.join("Report.docx");
    std::fs::write(&document, b"the document").unwrap();
    std::fs::create_dir(dir.join("sub")).unwrap();
    let (mut a, host) = app_over(with_embedded(&SHEETS));
    a.session.path = Some(document.clone());
    select_object(&mut a, 0);
    a.run("object.saveEmbedded", json!({})).unwrap();
    host.answer(&[&dir.join("sub").join("..").join("Report.docx")]);
    assert!(settled(&mut a).is_err());
    assert!(said(&a).contains("can't replace the open document"), "{}", said(&a));
    assert_eq!(std::fs::read(&document).unwrap(), b"the document");
    let _ = std::fs::remove_dir_all(&dir);
}

type Downloads = Rc<RefCell<Vec<(String, Vec<u8>)>>>;

/// An app in a browser: what it saves is downloaded.
fn web_app(doc: Document) -> (WordApp, Downloads) {
    let sent = Downloads::default();
    let log = sent.clone();
    let mut a = WordApp::new(Session::new(doc), Services::default());
    a.services.download = Some(Box::new(move |name, bytes| {
        log.borrow_mut().push((name.to_string(), bytes.to_vec()));
        Ok(())
    }));
    (a, sent)
}

/// In the browser an embedded file named like the document goes out under another name: a page
/// around the app takes that name for the document's own save.
#[test]
fn in_the_browser_an_embedded_file_has_a_name_of_its_own() {
    let (mut a, sent) = web_app(with_embedded(&[("word/embeddings/Report.docx", b"inner")]));
    a.session.path = Some("report.DOCX".into());
    let dirty = a.session.dirty;
    select_object(&mut a, 0);
    a.run("ui.embeddedFile", json!({})).unwrap();
    a.run("ui.embeddedFile", json!({"answer": "saveAs"})).unwrap();
    assert_eq!(*sent.borrow(), [("embedded-Report.docx".to_string(), b"inner".to_vec())]);
    assert_eq!(a.session.dirty, dirty);
}

/// The browser: a PDF's ending is kept in any case, a format that can't keep the password gets
/// nothing, and a save that fails leaves no trace in the document's properties.
#[test]
fn browser_downloads_keep_their_promises() {
    let (mut a, sent) = web_app(Document::from_text(UNSAVED));
    for (name, expected) in [
        ("Report.PDF", "Report.PDF"),
        ("Résumé.PdF", "Résumé.PdF"),
        ("é", "é.pdf"),
        ("Report.pdf.exe", "Report.pdf.exe.pdf"),
        ("Report.ＰＤＦ", "Report.ＰＤＦ.pdf"),
        ("Report", "Report.pdf"),
    ] {
        assert_eq!(a.execute("file.exportPdf", json!({"path": name})).unwrap()["downloaded"], expected);
    }
    sent.borrow_mut().clear();
    a.session.run("file.encrypt", &json!({"password": "fixture-memo"})).unwrap();
    for id in ["file.save", "file.saveAs"] {
        for name in ["memo.rtf", "memo.txt"] {
            assert!(a.run(id, json!({"path": name})).is_err_and(|e| e.contains("password")), "{id}: {name}");
        }
    }
    assert!(sent.borrow().is_empty(), "nothing went out in the clear");

    let (mut a, _) = web_app(Document::from_text(UNSAVED));
    a.services.download = Some(Box::new(|_, _| Err("host refused".into())));
    a.session.doc.core.revision = 7;
    a.session.doc.core.modified = "2020-01-02T03:04:05Z".into();
    let before = a.session.doc.core.clone();
    for name in ["draft.unsupported", "draft.docx", "draft.pdf"] {
        assert!(a.run("file.save", json!({"path": name})).is_err(), "{name}");
        assert_eq!(a.session.doc.core, before, "{name}");
    }
}

/// Save As and Export have the built-in browser one click away too, for a system dialog that never shows up.
#[cfg(all(unix, not(target_os = "macos")))]
#[test]
fn save_as_and_export_offer_the_built_in_browser() {
    use egui_kittest::kittest::Queryable as _;
    for (page, browse) in [("saveAs", "Browse…"), ("export", "PDF document (*.pdf)")] {
        let (mut a, host) = app();
        typed(&mut a);
        a.run("ui.backstage", json!({"value": true, "page": page})).unwrap();
        let mut h = crate::window_app::harness(a);
        crate::window_rig::frames(&mut h, 4);
        h.get_by_label(browse).click();
        crate::window_rig::frames(&mut h, 4);
        assert!(host.open.borrow().is_some() && h.state().file_browser.open.is_none(), "{page}: the system's dialog was asked for");
        h.get_by_label("Browse in Doc4Me…").click();
        crate::window_rig::frames(&mut h, 4);
        assert!(h.state().file_browser.open.is_some(), "{page}: the built-in browser takes over");
        assert!(h.state().file_dialog.is_none(), "{page}: nothing waits for the system's");
    }
}
