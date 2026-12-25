//! Relative font sizes keep each selected run's size.

use doc4me_doc::{Document, Pos};
use serde_json::json;

use crate::Session;

#[test]
fn paragraph_break_selection_reports_its_own_mark_size() {
    let mut s = Session::new(Document::from_text("Before\nMiddle\nAfter"));
    for (block, end, size) in [(0, 6, 12.0), (1, 6, 20.0), (2, 5, 10.0)] {
        s.run("select.range", &json!({"anchor": Pos::body(block, 0), "focus": Pos::body(block, end)})).unwrap();
        s.run("format.size", &json!({"size": size})).unwrap();
        assert_eq!(s.doc.para_at(&Pos::body(block, 0)).unwrap().mark.size, Some(size));
    }
    for (block, size) in [(0, 12.0), (1, 20.0)] {
        let a = Pos::body(block, 6);
        let b = Pos::body(block + 1, 0);
        for (anchor, focus) in [(&a, &b), (&b, &a)] {
            s.run("select.range", &json!({"anchor": anchor, "focus": focus})).unwrap();
            assert_eq!(s.run("format.state", &json!({})).unwrap()["size"], json!(size));
        }
    }
}

#[test]
fn several_selected_paragraph_breaks_report_mixed_mark_sizes() {
    let mut s = Session::new(Document::from_text("Before\n\nAfter"));
    for (block, end, size) in [(0, 6, 12.0), (1, 0, 20.0), (2, 5, 10.0)] {
        s.run("select.range", &json!({"anchor": Pos::body(block, 0), "focus": Pos::body(block, end)})).unwrap();
        s.run("format.size", &json!({"size": size})).unwrap();
    }
    s.run("select.range", &json!({"anchor": Pos::body(0, 6), "focus": Pos::body(2, 0)})).unwrap();
    assert!(s.run("format.state", &json!({})).unwrap()["size"].is_null());
}
