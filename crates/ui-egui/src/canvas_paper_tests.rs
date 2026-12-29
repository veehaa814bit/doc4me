//! The paper a page is drawn on, and a caret that shows against whatever is behind it.

use super::*;
use doc4me_doc::Rgb;
use serde_json::json;

fn app(text: &str) -> WordApp {
    WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::from_text(text)), Default::default())
}

fn caret(a: &mut WordApp, off: usize) -> Color32 {
    let layout = a.session.layout();
    let c = layout.caret_on(&Pos::body(0, off), 0).unwrap();
    caret_color_at(a, &layout, c.page, c.x, c.top + c.height / 2.0, false)
}

fn sig(a: &mut WordApp) -> u64 {
    let layout = a.session.layout();
    let content = a.canvas.page_keys.get(&layout, 0, &layout.pages[0]);
    page_sig(a, content, 1.0, false).key()
}

#[test]
fn caret_contrasts_with_what_lies_under_it() {
    for (bg, want) in [
        (Rgb::WHITE, Color32::BLACK),
        (Rgb::BLACK, Color32::WHITE),
        (Rgb(0xFF, 0xFF, 0x00), Color32::BLACK),
        (Rgb(0x00, 0x00, 0x80), Color32::WHITE),
        (Rgb(0x33, 0x33, 0x33), Color32::WHITE),
        (Rgb(0xC0, 0xC0, 0xC0), Color32::BLACK),
    ] {
        assert_eq!(caret_contrast(bg), want, "{bg:?}");
    }
    let mut a = app("Hello Doc4Me");
    assert_eq!(caret(&mut a, 2), Color32::BLACK, "white paper");
    a.run("design.pageColor", json!({"color": "#102040"})).unwrap();
    assert_eq!(caret(&mut a, 2), Color32::WHITE, "dark page colour");
    a.run("design.pageColor", json!({})).unwrap();
    assert_eq!(caret(&mut a, 2), Color32::BLACK, "page colour removed");
    a.session.view.dark_mode = true;
    assert_eq!(caret(&mut a, 2), Color32::WHITE, "dark page");
    a.session.view.dark_mode = false;
    a.run("select.text", json!({"text": "Hello"})).unwrap();
    a.run("format.highlight", json!({"color": "black"})).unwrap();
    assert_eq!(caret(&mut a, 2), Color32::WHITE, "inside a black highlight");
    assert_eq!(caret(&mut a, 9), Color32::BLACK, "past it");
    assert_eq!(caret(&mut a, 2), Color32::WHITE, "again, from the cache");
}

/// Read Mode › View › Page Color: the pages are drawn on white, sepia or dark paper in place of the
/// document's page colour, and each choice draws them anew.
#[test]
fn read_mode_page_color_sets_the_reading_paper() {
    let mut a = app("Hello Doc4Me");
    a.run("design.pageColor", json!({"color": "#102040"})).unwrap();
    let paper = |a: &WordApp| page_render_options(a, false).paper_of(&a.session.doc);
    let grey = Rgb(doc4me_render::DARK_PAPER, doc4me_render::DARK_PAPER, doc4me_render::DARK_PAPER);
    assert_eq!(paper(&a), Rgb(0x10, 0x20, 0x40), "Print Layout shows the page colour");
    let mut sigs = vec![sig(&mut a)];
    a.run("view.readMode", json!({})).unwrap();
    assert_eq!(paper(&a), Rgb::WHITE, "No Color: white, the page colour left out");
    sigs.push(sig(&mut a));
    a.run("view.readPageColor", json!({"value": "sepia"})).unwrap();
    assert_eq!(paper(&a), doc4me_render::SEPIA_PAPER);
    assert!(!page_render_options(&a, false).dark, "Sepia keeps the text's colours");
    sigs.push(sig(&mut a));
    a.run("view.readPageColor", json!({"value": "inverse"})).unwrap();
    assert_eq!((paper(&a), dark_page(&a)), (grey, true));
    sigs.push(sig(&mut a));
    for (i, k) in sigs.iter().enumerate() {
        assert!(!sigs[..i].contains(k), "each paper draws the page anew");
    }
    // With Switch Modes on, Read Mode's paper still follows its own Page Color.
    a.session.view.dark_mode = true;
    a.run("view.readPageColor", json!({"value": "none"})).unwrap();
    assert_eq!((paper(&a), dark_page(&a)), (Rgb::WHITE, false));
    a.run("view.printLayout", json!({})).unwrap();
    assert!(dark_page(&a), "Print Layout keeps Switch Modes");
}
