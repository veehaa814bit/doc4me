use super::{run, text};
use crate::{Selection, Session};
use doc4me_doc::{Document, Pos, StoryRef};
use serde_json::json;

fn fixture() -> Session {
    let mut s = Session::new(Document::from_text("alpha beta gamma delta"));
    for (start, end) in [(6, 10), (17, 22)] {
        run(&mut s, "select.range", json!({"anchor": Pos::body(0, start), "focus": Pos::body(0, end)}));
        run(&mut s, "format.bold", json!({"value": true}));
    }
    run(&mut s, "caret.set", json!({"pos": Pos::body(0, 7)}));
    s
}

#[test]
fn select_similar_copy_and_delete_leave_nonmatching_text() {
    let mut s = fixture();
    run(&mut s, "select.similar", json!({}));
    assert_eq!(run(&mut s, "edit.copy", json!({}))["text"], "beta");
    run(&mut s, "text.delete", json!({}));
    assert_eq!(text(&s), "alpha  gamma delta");
    run(&mut s, "edit.undo", json!({}));
    assert_eq!(text(&s), "alpha beta gamma delta");
}

#[test]
fn select_similar_ranges_keep_unicode_bytes_paragraph_order_and_story() {
    let mut s = Session::new(Document::from_text("αβ gap\nγδ gap"));
    for path in [0, 1] {
        run(&mut s, "select.range", json!({"anchor": Pos::body(path, 0), "focus": Pos::body(path, 4)}));
        run(&mut s, "format.bold", json!({"value": true}));
    }
    // A reversed, mixed selection samples its ordered start, as before.
    run(&mut s, "select.range", json!({"anchor": Pos::body(1, 7), "focus": Pos::body(0, 2)}));
    let r = run(&mut s, "select.similar", json!({}));
    assert_eq!(r["runs"], 2);
    assert_eq!(
        r["ranges"],
        json!([
            {"anchor": Pos::body(0, 0), "focus": Pos::body(0, 4)},
            {"anchor": Pos::body(1, 0), "focus": Pos::body(1, 4)}
        ])
    );
    assert_eq!(s.sel, Selection { anchor: Pos::body(0, 0), focus: Pos::body(0, 4) });
    let header = s.doc.add_part(doc4me_doc::PartKind::Header, Document::from_text("Header only").body);
    run(&mut s, "caret.set", json!({"pos": Pos { story: StoryRef::Part(header), path: doc4me_doc::Path::top(0), off: 0 }}));
    let r = run(&mut s, "select.similar", json!({}));
    assert_eq!(r["runs"], 1);
    assert_eq!(r["ranges"][0]["anchor"]["story"], serde_json::to_value(StoryRef::Part(header)).unwrap());
    assert_eq!(s.sel.focus.story, StoryRef::Part(header));
}

#[test]
fn select_similar_replaces_column_state_even_when_the_first_range_has_the_same_corners() {
    let mut s = fixture();
    s.sel = Selection { anchor: Pos::body(0, 6), focus: Pos::body(0, 10) };
    run(&mut s, "select.column", json!({"anchor": Pos::body(0, 6), "focus": Pos::body(0, 10)}));
    s.column.as_mut().unwrap().segments = vec![(Pos::body(0, 6), Pos::body(0, 10)), (Pos::body(0, 17), Pos::body(0, 22))];
    s.column_mode = true;
    s.pending = Some(doc4me_doc::props::CharProps { italic: Some(true), ..Default::default() });
    run(&mut s, "select.similar", json!({}));
    assert!(s.column.is_none());
    assert!(!s.column_mode);
    assert!(s.pending.is_none());
    run(&mut s, "format.italic", json!({"value": true}));
    assert_ne!(s.doc.para_at(&Pos::body(0, 0)).unwrap().props_of_char(17).italic, Some(true));
}

#[test]
fn select_similar_returns_body_and_table_matches_in_story_order() {
    let mut doc = Document::from_text("body");
    let mut table = doc4me_doc::Table::new(1, 1, 200.0);
    table.rows[0].cells[0] = doc4me_doc::Cell::with_text("cell");
    doc.body.push(std::sync::Arc::new(doc4me_doc::Block::Table(table)));
    let cell = Pos { story: StoryRef::Body, path: doc4me_doc::Path(vec![1, 0, 0, 0]), off: 1 };
    let mut s = Session::new(doc);
    s.sel = Selection::caret(cell.clone());
    let r = run(&mut s, "select.similar", json!({}));
    assert_eq!(r["runs"], 2);
    assert_eq!(r["ranges"][0], json!({"anchor": Pos::body(0, 0), "focus": Pos::body(0, 4)}));
    assert_eq!(r["ranges"][1], json!({"anchor": Pos { off: 0, ..cell.clone() }, "focus": Pos { off: 4, ..cell }}));
    assert_eq!(s.sel, Selection { anchor: Pos::body(0, 0), focus: Pos::body(0, 4) });
}
