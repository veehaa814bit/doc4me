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
