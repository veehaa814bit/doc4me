//! The view follows the caret when something moves it, and stays where the user is reading when
//! nothing does: saving, exporting, drawing, switching tabs, selecting everything.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use crate::WordApp;
use serde_json::{Value, json};

fn typed() -> WordApp {
    let mut a = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::new()), crate::Services::default());
    a.run("text.insert", json!({"text": "Unsaved work"})).unwrap();
    a
}

fn body_text(a: &WordApp) -> String {
    a.session.doc.plain_text(doc4me_doc::StoryRef::Body)
}

/// Undo for one ink stroke keeps the drawing in view, even when its
/// anchor and the text caret live on different pages.
#[test]
fn undoing_a_pen_stroke_keeps_the_view_but_undoing_text_reveals_the_caret() {
    let mut a = typed();
    a.run("text.newParagraph", json!({})).unwrap();
    a.run("insert.pageBreak", json!({})).unwrap();
    a.run("text.insert", json!({"text": "Drawing page"})).unwrap();
    a.run("caret.set", json!({"pos": {"story": "body", "path": [0], "off": 1}})).unwrap();
    let caret = a.session.sel.clone();
    for y in [300, 400] {
        a.run("draw.stroke", json!({"page": 1, "points": [[100, y], [200, y + 20]], "tool": "pen"})).unwrap();
    }
    let objects = |a: &WordApp| a.session.doc.body.iter().filter_map(|b| b.as_para()).map(|p| p.objects.len()).sum::<usize>();
    assert_eq!(objects(&a), 2);
    a.canvas.scroll_to_caret = false;
    a.run("edit.undo", json!({})).unwrap();
    assert_eq!(objects(&a), 1, "one Undo removes exactly one stroke");
    assert_eq!(a.session.sel, caret);
    assert!(!a.canvas.scroll_to_caret, "stroke Undo must not reveal the off-page text caret");

    let before = body_text(&a);
    a.run("text.insert", json!({"text": "x"})).unwrap();
    assert_ne!(body_text(&a), before);
    a.canvas.scroll_to_caret = false;
    a.run("edit.undo", json!({})).unwrap();
    assert_eq!(body_text(&a), before);
    assert_eq!(objects(&a), 1);
    assert!(a.canvas.scroll_to_caret, "ordinary text Undo still requests caret reveal");

    a.canvas.scroll_to_caret = false;
    a.run("edit.redo", json!({})).unwrap();
    assert_ne!(body_text(&a), before);
    assert_eq!(objects(&a), 1);
    assert!(a.canvas.scroll_to_caret, "ordinary text Redo still requests caret reveal");
    a.run("edit.undo", json!({})).unwrap();

    // The first stroke is still the newest edit. Clicking into page two moves the
    // selection without adding a history step, so Undo restores the page-one caret.
    let depth = a.session.undo_depth();
    a.run("caret.set", json!({"page": 1, "x": 95, "y": 83})).unwrap();
    let page = a.session.layout().caret_on(&a.session.sel.focus, a.session.page_hint).unwrap().page;
    assert_eq!(page, 1);
    assert_ne!(a.session.sel, caret);
    assert_eq!(a.session.undo_depth(), depth);
    a.canvas.scroll_to_caret = false;
    a.run("edit.undo", json!({})).unwrap();
    assert_eq!(objects(&a), 0, "Undo removes the remaining stroke");
    assert_eq!(a.session.sel, caret);
    let page = a.session.layout().caret_on(&a.session.sel.focus, a.session.page_hint).unwrap().page;
    assert_eq!(page, 0);
    assert!(a.canvas.scroll_to_caret, "stroke Undo must reveal a restored caret that moved");

    let before = body_text(&a);
    a.run("text.insert", json!({"text": "x"})).unwrap();
    a.run("draw.stroke", json!({"page": 1, "points": [[100, 300], [200, 320]], "tool": "pen"})).unwrap();
    assert_eq!(objects(&a), 1);
    a.canvas.scroll_to_caret = false;
    let result = a.run("edit.undoTo", json!({"count": 2})).unwrap();
    assert_eq!(result["undone"], 2);
    assert_eq!(objects(&a), 0);
    assert_eq!(body_text(&a), before);
    assert_eq!(a.session.sel, caret);
    assert!(a.canvas.scroll_to_caret, "a mixed Undo-list action still requests caret reveal");
}

/// Save (Ctrl+S, the Save button) jumped the view back to the caret, pages away from
/// where the user was reading. Saving, exporting, printing and the document's properties move
/// neither the caret nor the text, so the view stays, as in Word; opening another document
/// still shows its caret.
#[test]
fn saving_and_exporting_keep_the_view_where_it_is() {
    let dir = std::env::temp_dir().join(format!("doc4me-save-keeps-view-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = |name: &str| dir.join(name).to_string_lossy().to_string();
    let mut a = typed();
    let keeps_view = |a: &mut WordApp, id: &str, params: Value| {
        a.canvas.scroll_to_caret = false;
        let r = a.run(id, params);
        assert!(r.is_ok(), "{id}: {r:?}");
        assert!(!a.canvas.scroll_to_caret, "{id} scrolled to the caret");
    };
    keeps_view(&mut a, "file.saveAs", json!({"path": path("report.docx")}));
    a.run("text.insert", json!({"text": "x"})).unwrap();
    keeps_view(&mut a, "file.save", json!({}));
    keeps_view(&mut a, "file.encrypt", json!({"password": "hunter2"}));
    keeps_view(&mut a, "file.exportPdf", json!({"path": path("report.pdf")}));
    keeps_view(&mut a, "file.exportPng", json!({"path": path("report.png")}));
    keeps_view(&mut a, "file.printPdf", json!({"path": path("printed.pdf")}));
    keeps_view(&mut a, "file.saveTemplate", json!({"path": path("report.dotx")}));
    keeps_view(&mut a, "file.print", json!({}));
    keeps_view(&mut a, "file.printMarkup", json!({"value": true}));
    keeps_view(&mut a, "file.properties", json!({"title": "Quarterly report"}));
    keeps_view(&mut a, "file.info", json!({}));
    keeps_view(&mut a, "file.rename", json!({"name": "renamed"}));
    keeps_view(&mut a, "file.privacyOptions", json!({"removeDateTime": true}));
    keeps_view(&mut a, "file.privacy", json!({}));
    keeps_view(&mut a, "file.setAuthor", json!({"name": "Ada"}));
    keeps_view(&mut a, "file.compatibility", json!({}));
    keeps_view(&mut a, "file.share", json!({}));
    keeps_view(&mut a, "file.options", json!({"checkSpelling": false}));
    keeps_view(&mut a, "table.viewGridlines", json!({}));
    keeps_view(&mut a, "table.viewGridlines", json!({}));
    a.canvas.scroll_to_caret = false;
    a.execute("file.new", json!({})).unwrap();
    assert!(a.canvas.scroll_to_caret, "a new document still shows its caret");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Go to Footer into a footer just made — empty, so the caret at its start also "selects the
/// whole story" — brings the footer into view (it stayed at the header).
#[test]
fn go_to_footer_into_an_empty_footer_scrolls_to_it() {
    let mut a = typed();
    a.run("insert.editHeader", json!({})).unwrap();
    a.run("text.insert", json!({"text": "Umowa nr 7/2026"})).unwrap();
    a.canvas.scroll_to_caret = false;
    a.run("insert.editFooter", json!({})).unwrap();
    assert!(a.session.sel.is_collapsed() && a.session.selects_whole_story(), "the footer is empty");
    assert!(a.canvas.scroll_to_caret, "the view follows the caret into the footer");
}

#[test]
fn select_all_does_not_scroll_to_the_end() {
    let mut a = typed();
    a.canvas.scroll_to_caret = true;
    a.run("select.all", json!({})).unwrap();
    assert!(!a.canvas.scroll_to_caret);
    a.run("format.bold", json!({})).unwrap();
    assert!(!a.canvas.scroll_to_caret);
    a.run("edit.copy", json!({})).unwrap();
    assert!(!a.canvas.scroll_to_caret);
    a.run("text.insert", json!({"text": "x"})).unwrap();
    assert!(a.canvas.scroll_to_caret, "typing still brings the caret into view");
}

/// Clicking a ribbon tab while a footer is being edited scrolled the page a little.
#[test]
fn ribbon_tab_click_does_not_follow_the_caret() {
    let mut a = typed();
    a.canvas.scroll_to_caret = false;
    a.run("ui.tab", json!({"tab": "Design"})).unwrap();
    assert!(!a.canvas.scroll_to_caret, "switching tabs left the view alone");
    a.run("text.insert", json!({"text": "x"})).unwrap();
    assert!(a.canvas.scroll_to_caret, "typing still brings the caret into view");
}
