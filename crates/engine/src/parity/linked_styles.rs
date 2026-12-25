use super::run;
use doc4me_doc::styles::{Style, StyleKind};
use doc4me_doc::{Document, Pos};
use serde_json::json;
use std::sync::Arc;

use crate::Session;

const PARAGRAPH: &str = "SampleLinked";
const CHARACTER: &str = "SampleLinkedChar";

fn sample() -> Session {
    let mut doc = Document::from_text("left sample right\nsecond paragraph");
    let styles = Arc::make_mut(&mut doc.styles);
    styles.upsert(Style {
        id: PARAGRAPH.into(),
        name: "Sample Linked".into(),
        kind: StyleKind::Paragraph,
        linked: Some(CHARACTER.into()),
        ..Default::default()
    });
    styles.upsert(Style {
        id: CHARACTER.into(),
        name: "Sample Linked Char".into(),
        kind: StyleKind::Character,
        linked: Some(PARAGRAPH.into()),
        ..Default::default()
    });
    let mut s = Session::new(doc);
    run(&mut s, "para.style", json!({"style": "Quote"}));
    s
}

fn select(s: &mut Session, anchor: Pos, focus: Pos) {
    run(s, "select.range", json!({"anchor": anchor, "focus": focus}));
}

#[test]
fn linked_style_on_partial_text_styles_only_the_selection() {
    let mut s = sample();
    select(&mut s, Pos::body(0, 0), Pos::body(0, "left sample right".len()));
    run(&mut s, "format.color", json!({"color": "1B1611"}));
    let para_at = Pos::body(0, 0);
    let direct_color = s.doc.para_at(&para_at).unwrap().props_of_char(5).color;
    assert!(direct_color.is_some());
    select(&mut s, Pos::body(0, 11), Pos::body(0, 5));
    let before = s.doc.clone();
    let selection = s.sel.clone();
    run(&mut s, "para.style", json!({"style": "Sample Linked"}));
    assert_eq!(s.sel, selection);

    let bytes = crate::io::save_bytes("linked.docx", &s.doc).unwrap();
    let reopened = crate::io::open_bytes("linked.docx", &bytes).unwrap();
    for doc in [&s.doc, &reopened] {
        let para = doc.para_at(&para_at).unwrap();
        assert_eq!(para.props.style.as_deref(), Some("Quote"));
        assert_eq!(para.text.as_str(), "left sample right");
        for offset in 0..para.len() {
            let props = para.props_of_char(offset);
            let style = (5..11).contains(&offset).then_some(CHARACTER);
            assert_eq!(props.style.as_deref(), style, "offset {offset}");
            assert_eq!(props.color, direct_color, "offset {offset}");
        }
    }

    run(&mut s, "edit.undo", json!({}));
    assert_eq!(s.doc, before);
    assert_eq!(s.sel, selection);
}

#[test]
fn partial_selection_cannot_apply_a_locked_linked_character_style() {
    let mut s = sample();
    run(&mut s, "review.restrict", json!({"mode": "none", "formatting": true, "lockedStyles": [CHARACTER]}));
    select(&mut s, Pos::body(0, 5), Pos::body(0, 11));
    let before = s.doc.clone();
    assert!(s.run("para.style", &json!({"style": PARAGRAPH})).unwrap_err().to_string().contains("is locked"));
    assert_eq!(s.doc, before);
}
