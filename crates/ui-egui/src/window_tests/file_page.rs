//! The File pages say why nothing was opened or saved, and files the system hands over.

use doc4me_doc::Document;
use doc4me_engine::Session;
use egui_kittest::kittest::Queryable as _;
use serde_json::json;

use crate::WordApp;
use crate::window_app::{body_text, harness};
use crate::window_rig::frames;

fn app(text: &str) -> WordApp {
    WordApp::new(Session::new(Document::from_text(text)), crate::Services::default())
}

/// A folder of the test's own, taken away at the end.
struct Folder(std::path::PathBuf);

impl Folder {
    fn new(name: &str) -> Folder {
        let dir = std::env::temp_dir().join(format!("doc4me-file-page-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        Folder(dir)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The page covers the status bar: a recent document that is gone or broken, and a save that fails,
/// leave File open with the reason on it.
#[test]
fn a_file_page_says_what_went_wrong() {
    let dir = Folder::new("errors");
    let broken = dir.0.join("partial.docx");
    std::fs::write(&broken, b"PK not a zip").unwrap();
    let mut a = app("Hello");
    a.ui.recent = vec![dir.0.join("gone.docx").to_string_lossy().into_owned(), broken.to_string_lossy().into_owned()];
    a.run("ui.backstage", json!({"value": true, "page": "open"})).unwrap();
    let mut h = harness(a);
    frames(&mut h, 4);
    for (row, file) in [("gone.docx, File not found", "gone.docx"), ("partial.docx, Modified ", "partial.docx")] {
        // Whether the file is there is looked up in the background.
        for _ in 0..500 {
            if h.query_by_label_contains(row).is_some() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
            h.step();
        }
        h.get_by_label_contains(row).click();
        frames(&mut h, 4);
        assert!(h.state().ui.backstage, "{row}");
        let said = h.state().page_error.clone();
        assert!(said.contains(file), "{said}");
        h.get_by_label(&said);
        assert_eq!(body_text(h.state()), "Hello");
    }
    h.get_by_label("New").click();
    frames(&mut h, 4);
    assert!(h.state().page_error.is_empty(), "another page starts without it");
    h.state_mut().run("ui.backstage", json!({"value": true, "page": "saveAs"})).unwrap();
    let nowhere = dir.0.join("no").join("such.docx");
    assert!(h.state_mut().run("file.save", json!({"path": nowhere.to_string_lossy()})).is_err());
    frames(&mut h, 3);
    let said = h.state().page_error.clone();
    assert!(said.contains("such.docx"), "{said}");
    h.get_by_label(&said);
}

/// A template double-clicked in the file manager starts a new document; File › Open opens the
/// template itself.
#[test]
fn a_template_from_the_system_starts_a_document() {
    let dir = Folder::new("template");
    let path = dir.0.join("Letterhead.dotx").to_string_lossy().into_owned();
    app("Letterhead text").run("file.saveTemplate", json!({"path": path})).unwrap();
    let mut a = app("");
    a.open_from_platform(&path, None).unwrap();
    assert_eq!(body_text(&a), "Letterhead text");
    assert!(a.session.path.is_none(), "Save asks for a name and leaves the template alone");
    let mut a = app("");
    a.run("file.open", json!({"path": path})).unwrap();
    assert_eq!(a.session.path.as_deref(), Some(std::path::Path::new(&path)));
}
