//! What a document keeps for the next time it is opened, and places whose text is hidden.

use doc4me_doc::{Document, Pos, StoryRef, Zoom, ZoomFit};
use serde_json::{Value, json};

use crate::Session;

fn run(s: &mut Session, id: &str, v: Value) -> Value {
    s.run(id, &v).unwrap_or_else(|e| panic!("{id}: {e}"))
}

/// The document written as `.docx` and opened again in a new session, as `file.open` does.
fn reopened(s: &mut Session) -> Session {
    s.stamp_save();
    let bytes = crate::io::save_bytes("ซูม.docx", &s.doc).unwrap();
    let mut next = Session::new(Document::new());
    run(&mut next, "file.open", json!({"path": "ซูม.docx", "data": crate::cmd::insert::base64_encode(&bytes)}));
    next
}

#[test]
fn a_word_file_keeps_the_zoom_it_was_saved_at() {
    let mut s = Session::new(Document::from_text("ภาษาไทย"));
    run(&mut s, "view.zoom", json!({"value": 150}));
    let next = reopened(&mut s);
    assert_eq!(next.doc.settings.zoom, Some(Zoom { percent: 150, fit: None }));
    assert!((next.view.zoom - 1.5).abs() < 1e-6);

    for (mode, fit) in [("pageWidth", ZoomFit::PageWidth), ("onePage", ZoomFit::OnePage), ("textWidth", ZoomFit::TextWidth)] {
        run(&mut s, "view.zoom", json!({"value": mode}));
        let next = reopened(&mut s);
        assert_eq!(next.doc.settings.zoom.and_then(|z| z.fit), Some(fit));
        assert_eq!(next.view.fit, mode);
    }

    // 100% is what a file says when it was never zoomed.
    run(&mut s, "view.zoom", json!({"value": 100}));
    assert_eq!(reopened(&mut s).doc.settings.zoom, None);
}

#[test]
fn a_file_without_a_zoom_keeps_a_fit_mode_that_is_on() {
    let plain = json!({"path": "note.txt", "data": "aGk="});
    let mut s = Session::new(Document::new());
    run(&mut s, "view.zoom", json!({"value": 250}));
    run(&mut s, "file.open", plain.clone());
    assert!((s.view.zoom - 1.0).abs() < 1e-6);
    run(&mut s, "view.zoom", json!({"value": "pageWidth"}));
    run(&mut s, "file.open", plain);
    assert_eq!(s.view.fit, "pageWidth");
}

#[test]
fn the_caret_shows_where_a_hidden_deletion_closed_up() {
    let mut s = Session::new(Document::from_text("หนึ่ง\nสอง\nสาม\nสี่"));
    run(&mut s, "review.trackChanges", json!({"value": true}));
    // The two middle paragraphs, marks and all.
    s.sel = crate::Selection { anchor: Pos::body(1, 0), focus: Pos::body(3, 0) };
    run(&mut s, "text.delete", json!({}));
    run(&mut s, "review.markup", json!({"value": "noMarkup"}));
    let l = s.layout();
    let after = l.caret(&Pos::body(3, 0)).unwrap();
    for at in [Pos::body(1, 0), Pos::body(1, 3), Pos::body(2, 0)] {
        let c = l.caret(&at).unwrap_or_else(|| panic!("no caret at {at:?}"));
        assert_eq!((c.page, c.x, c.top), (after.page, after.x, after.top), "{at:?}");
    }
    // Shown again, each has its own line.
    run(&mut s, "review.markup", json!({"value": "allMarkup"}));
    let l = s.layout();
    assert!(l.caret(&Pos::body(1, 0)).unwrap().top < l.caret(&Pos::body(2, 0)).unwrap().top);
}

#[test]
fn a_thai_table_header_is_bold_in_the_saved_file_too() {
    let mut s = Session::new(Document::new());
    run(&mut s, "insert.table", json!({"rows": 2, "cols": 2, "style": "Grid Table 4 – Blue"}));
    run(&mut s, "text.insert", json!({"text": "หัวตาราง"}));
    let bytes = crate::io::save_bytes("x.docx", &s.doc).unwrap();
    let back = crate::io::open_bytes("x.docx", &bytes).unwrap();
    let style = back.styles.table_style("GridTable4AccentBlue").unwrap();
    assert_eq!((style.parts.header_chr.bold, style.parts.header_chr.bold_cs), (Some(true), Some(true)));
}

#[test]
fn hostile_zoom_values_are_clamped_or_ignored() {
    let mut s = Session::new(Document::from_text("x"));
    s.doc.settings.zoom = Some(Zoom { percent: u32::MAX, fit: None });
    let bytes = crate::io::save_bytes("x.docx", &s.doc).unwrap();
    let back = crate::io::open_bytes("x.docx", &bytes).unwrap();
    assert_eq!(back.settings.zoom, Some(Zoom { percent: 500, fit: None }));
    s.view.zoom = f32::NAN;
    s.stamp_save();
    assert_eq!(s.doc.settings.zoom, None);
    assert_eq!(s.doc.plain_text(StoryRef::Body), "x");
}
