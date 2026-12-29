//! Windows on one document (`Session::copy_view`, `Session::swap_view`), the table grid's live
//! preview, and cells' background pictures through ODT, copying and Compare.

use doc4me_doc::props::{CellPicture, PictureRepeat};
use doc4me_doc::{Block, Document, StoryRef, Table};
use serde_json::json;

use crate::{Selection, Session};

fn off(s: &Session) -> usize {
    s.sel.focus.off
}

#[test]
fn each_view_keeps_its_caret_and_shares_the_document() {
    let mut s = Session::new(Document::from_text("Hello world"));
    s.run("caret.docEnd", &json!({})).unwrap();
    let mut other = s.copy_view();
    s.run("caret.docStart", &json!({})).unwrap();
    s.run("view.marks", &json!({"value": true})).unwrap();
    s.swap_view(&mut other);
    assert_eq!((off(&s), s.view.marks), (11, false));
    s.run("text.insert", &json!({"text": "!"})).unwrap();
    s.swap_view(&mut other);
    assert_eq!((off(&s), s.view.marks), (0, true));
    assert_eq!(s.doc.plain_text(StoryRef::Body), "Hello world!");
    // Undo from here takes the other window's typing back.
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(s.doc.plain_text(StoryRef::Body), "Hello world");
}

#[test]
fn a_view_of_text_since_deleted_is_clamped() {
    let mut s = Session::new(Document::from_text("Hello world\nMore text here"));
    s.run("caret.docEnd", &json!({})).unwrap();
    s.run("text.insert", &json!({"text": "x"})).unwrap();
    let mut other = s.copy_view();
    s.run("select.all", &json!({})).unwrap();
    s.run("text.delete", &json!({})).unwrap();
    s.swap_view(&mut other);
    assert!(s.doc.para_at(&s.sel.focus).is_some_and(|p| s.sel.focus.off <= p.len()), "{:?}", s.sel);
    s.run("text.insert", &json!({"text": "Ok"})).unwrap();
    assert_eq!(s.doc.plain_text(StoryRef::Body), "Ok");
    // A view of another document, too.
    let mut third = Session::new(Document::from_text("A\nB\nC\nDDDD"));
    third.run("caret.docEnd", &json!({})).unwrap();
    let mut view = third.copy_view();
    s.swap_view(&mut view);
    s.run("text.insert", &json!({"text": "!"})).unwrap();
    assert_eq!(s.doc.plain_text(StoryRef::Body), "Ok!");
}

#[test]
fn a_window_in_a_header_another_window_removed_goes_back_to_the_body() {
    let mut s = Session::new(Document::from_text("Body text"));
    s.run("caret.docEnd", &json!({})).unwrap();
    s.run("insert.editHeader", &json!({})).unwrap();
    assert!(s.in_header_footer());
    let mut other = s.copy_view();
    let part = s.sel.focus.story;
    s.run("layout.closeHeaderFooter", &json!({})).ok();
    s.sel = Selection::caret(s.doc.start_of(StoryRef::Body));
    if let StoryRef::Part(id) = part {
        s.doc.parts.remove(&id);
    }
    s.run("text.insert", &json!({"text": "x"})).unwrap();
    s.swap_view(&mut other);
    assert_eq!(s.sel.focus.story, StoryRef::Body);
    assert!(s.doc.para_at(&s.sel.focus).is_some());
}

#[test]
fn a_preview_changes_nothing() {
    let mut s = Session::new(Document::from_text("Text"));
    let (rev, sel, last) = (s.rev(), s.sel.clone(), s.last_command.clone());
    let p = s.preview_layout("insert.table", &json!({"rows": 2, "cols": 3})).unwrap();
    assert!(p.doc.body.iter().any(|b| matches!(&**b, Block::Table(t) if t.rows.len() == 2)));
    assert!(p.sel.focus.path.cell().is_some(), "its caret is in the table");
    assert_eq!((s.rev(), &s.sel, &s.last_command, s.can_undo(), s.dirty), (rev, &sel, &last, false, false));
    assert!(s.preview_layout("insert.table", &json!({"rows": 0})).is_none() || s.rev() == rev);
    assert!(s.preview_layout("no.such", &json!({})).is_none());
}

const PNG: &[u8] = include_bytes!("../../../../assets/app-icon/hicolor/32x32/apps/ai.storyteller.wordcraft.png");

fn with_picture(repeat: PictureRepeat) -> Document {
    let mut d = Document::from_text("After");
    let media = d.add_media(PNG.to_vec(), "png");
    let mut t = Table::new(1, 2, 200.0);
    t.rows[0].cells[0].props.picture = Some(Box::new(CellPicture { media, size: [40.0, 40.0], repeat, align: [0.5, 1.0] }));
    d.body.insert(0, std::sync::Arc::new(Block::Table(t)));
    d
}

fn picture(d: &Document) -> Option<&CellPicture> {
    d.body.iter().find_map(|b| if let Block::Table(t) = &**b { t.rows[0].cells[0].props.picture.as_deref() } else { None })
}

#[test]
fn a_cells_background_picture_survives_odt() {
    for repeat in [PictureRepeat::None, PictureRepeat::Tile, PictureRepeat::Stretch] {
        let d = with_picture(repeat);
        let bytes = crate::io::save_bytes("x.odt", &d).unwrap();
        let back = crate::io::open_bytes("x.odt", &bytes).unwrap();
        let p = picture(&back).expect("the picture is kept");
        assert_eq!(p.repeat, repeat);
        assert_eq!(back.media.get(&p.media).map(|m| m.as_slice()), Some(PNG));
        if repeat == PictureRepeat::None {
            assert_eq!(p.align, [0.5, 1.0]);
        }
    }
}

#[test]
fn a_copied_table_brings_its_cells_pictures() {
    let mut s = Session::new(with_picture(PictureRepeat::Tile));
    s.run("select.all", &json!({})).unwrap();
    s.run("edit.copy", &json!({})).unwrap();
    let mut to = Document::from_text("Host");
    // The key is taken by another picture there.
    to.media.insert(picture(&s.doc).unwrap().media.clone(), std::sync::Arc::new(vec![1, 2, 3]));
    let mut t = Session::new(to);
    t.clipboard = s.clipboard.clone();
    t.run("edit.paste", &json!({})).unwrap();
    let p = picture(&t.doc).expect("pasted with its picture");
    assert_eq!(t.doc.media.get(&p.media).map(|m| m.as_slice()), Some(PNG));
}

/// The caret of a second window as it is after `edit` in the first, in the document `s`.
fn after(s: &mut Session, there: &str, extend: usize, edit: impl FnOnce(&mut Session)) -> (Vec<u32>, usize, String) {
    let text = |s: &Session| {
        let (a, b) = s.sel.ordered();
        s.doc.para(b.story, &b.path).map(|p| p.text.get(a.off.min(b.off)..).unwrap_or("").chars().take(6).collect::<String>()).unwrap_or_default()
    };
    s.run("select.text", &json!({"text": there})).unwrap();
    if extend == 0 {
        s.sel = Selection::caret(s.sel.ordered().0);
    }
    let mut other = s.copy_view();
    edit(s);
    s.swap_view(&mut other);
    let at = s.sel.focus.clone();
    assert!(s.doc.para_at(&at).is_some_and(|p| at.off <= p.len() && p.text.is_char_boundary(at.off)));
    (at.path.0, at.off, text(s))
}

fn at(s: &mut Session, path: &[u32], off: usize) {
    s.sel = Selection::caret(doc4me_doc::Pos { story: StoryRef::Body, path: doc4me_doc::Path(path.to_vec()), off });
}

#[test]
fn a_windows_caret_follows_edits_made_in_another() {
    let doc = || Session::new(Document::from_text("First line\nภาษาไทย second\nThird word here"));
    let put = |s: &mut Session, text: &str| drop(s.run("text.insert", &json!({"text": text})).unwrap());
    // Typing before it, in its paragraph and above; Enter above it.
    let mut s = doc();
    let got = after(&mut s, "word", 0, |s| {
        at(s, &[2], 0);
        put(s, "ก ");
        at(s, &[0], 5);
        s.run("text.newParagraph", &json!({})).unwrap();
        put(s, "x\ny");
    });
    assert_eq!(got.2, "word h");
    assert!(got.0[0] > 2, "{got:?}");
    // Its own paragraph split before it, and joined with the one above.
    let mut s = doc();
    let got = after(&mut s, "word", 0, |s| {
        at(s, &[2], 5);
        s.run("text.newParagraph", &json!({})).unwrap();
    });
    assert_eq!((got.0, got.1), (vec![3], 1));
    let mut s = doc();
    let got = after(&mut s, "word", 0, |s| {
        at(s, &[2], 0);
        s.run("text.backspace", &json!({})).unwrap();
    });
    assert_eq!((got.0, got.2.as_str()), (vec![1], "word h"));
    // Text typed after it or right at it leaves it where it is.
    let mut s = doc();
    let got = after(&mut s, "word", 0, |s| {
        at(s, &[2], 6);
        put(s, "new ");
    });
    assert_eq!((got.0, got.1), (vec![2], 6));
    // The text it was in goes: where that was.
    let mut s = doc();
    let got = after(&mut s, "word", 0, |s| {
        s.run("select.text", &json!({"text": "Third word here"})).unwrap();
        s.run("text.delete", &json!({})).unwrap();
    });
    assert_eq!((got.0, got.1), (vec![2], 0));
    // A selection keeps its text.
    let mut s = doc();
    let got = after(&mut s, "word", 1, |s| {
        at(s, &[2], 6);
        put(s, "word ");
    });
    assert_eq!((got.1, s.sel.ordered().0.off), (15, 11));
    // Undo in the other window.
    let mut s = doc();
    at(&mut s, &[0], 0);
    put(&mut s, "Added");
    s.run("text.newParagraph", &json!({})).unwrap();
    let got = after(&mut s, "word", 0, |s| drop(s.run("edit.undo", &json!({})).unwrap()));
    assert_eq!((got.0.len(), got.1), (1, 6));
    assert_eq!(got.2, "word h");
}

#[test]
fn a_windows_caret_follows_its_table_cell() {
    let mut s = Session::new(Document::from_text("Above"));
    s.run("caret.docEnd", &json!({})).unwrap();
    s.run("insert.table", &json!({"rows": 3, "cols": 2})).unwrap();
    s.run("text.insert", &json!({"text": "one"})).unwrap();
    for t in ["two", "three", "cell four"] {
        s.run("text.tab", &json!({})).unwrap();
        s.run("text.insert", &json!({"text": t})).unwrap();
    }
    // Each edit is followed as it is made, as the windows are drawn one after the other.
    s.run("select.text", &json!({"text": "four"})).unwrap();
    let mut other = s.copy_view();
    for (find, command, params) in [
        ("one", "table.insertRowAbove", json!({})),
        ("one", "table.insertColumnLeft", json!({})),
        ("cell", "text.insert", json!({"text": "The"})),
        ("Above", "text.insert", json!({"text": "New\nabove"})),
        ("one", "table.deleteRow", json!({})),
    ] {
        s.run("select.text", &json!({"text": find})).unwrap();
        s.run(command, &params).unwrap();
        s.swap_view(&mut other);
        assert_eq!(s.run("edit.copy", &json!({})).unwrap()["text"], "four", "{command}");
        s.swap_view(&mut other);
    }
}

#[test]
fn text_pasted_in_a_face_named_as_a_font_can_be_made_regular() {
    let look = |s: &Session| {
        let p = s.doc.body[0].as_para().unwrap();
        let c = s.doc.styles.resolve_char(p.props.style.as_deref(), p.props_of_char(0));
        let r = doc4me_fonts::word::resolve(&c.font, c.bold, c.italic);
        (r.synth_bold || r.face.weight >= 600.0, r.synth_italic || r.face.italic)
    };
    for (family, italic) in [
        ("Inter-Bold", false),
        ("Inter Bold", false),
        ("SourceSans3-Bold", false),
        ("Carlito-BoldItalic", true),
        ("Arial-BoldMT", false),
        ("TimesNewRomanPS-BoldItalicMT", true),
    ] {
        let html = format!("<span style=\"font-family:'{family}'\">Bold words</span>");
        let rtf = format!("{{\\rtf1\\ansi{{\\fonttbl{{\\f0 {family};}}}}\\f0 Bold words\\par}}");
        for v in [json!({"html": html}), json!({"rtf": rtf})] {
            let mut s = Session::new(Document::new());
            s.run("edit.paste", &v).unwrap();
            assert_eq!(look(&s), (true, italic), "{family}");
            s.sel.anchor = s.doc.start_of(StoryRef::Body);
            s.run("format.bold", &json!({})).unwrap();
            assert_eq!(look(&s), (false, italic), "{family}: the Bold button");
        }
    }
}

/// Check spelling as you type, the dark page and the like are settings of the app: changed in one
/// window on a document, they are changed in its other windows. Zoom and view stay each window's own.
#[test]
fn settings_for_every_window_reach_the_other_windows() {
    let mut s = Session::new(doc4me_doc::Document::from_text("One"));
    let mut other = s.copy_view();
    s.run("view.zoom", &json!({"value": 150})).unwrap();
    s.run("file.options", &json!({"checkSpelling": false})).unwrap();
    s.run("view.darkMode", &json!({"value": true})).unwrap();
    s.swap_view(&mut other);
    assert!(!s.view.proofing && s.view.dark_mode, "the other window follows");
    assert!((s.view.zoom - 1.5).abs() > 0.01, "with its own zoom");
    s.run("file.options", &json!({"checkSpelling": true})).unwrap();
    s.swap_view(&mut other);
    assert!(s.view.proofing && s.view.dark_mode && (s.view.zoom - 1.5).abs() < 0.01, "and back");
}
