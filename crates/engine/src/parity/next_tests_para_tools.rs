//! Tests that came with WordCraft 9c2d5b45, from `crates/engine/src/tests/para_tools.rs`.
#[allow(unused_imports)] // PRE
use super::*;
#[allow(unused_imports)]
use crate::{CmdError, Selection};
#[allow(unused_imports)]
use doc4me_doc::para::InlineObject;
#[allow(unused_imports)]
use doc4me_doc::props::Align;
#[allow(unused_imports)]
use doc4me_doc::{Block, CharProps, Document, Paragraph, Path, para_block};

/// Whether each body paragraph shows a list marker, its style's included.
fn listed(s: &Session) -> Vec<bool> {
    let numbered =
        |p: &Path| s.doc.para(StoryRef::Body, p).is_some_and(|x| s.doc.styles.resolve_para(&x.props).numbering.is_some_and(|n| n.num != 0));
    s.doc.para_paths(StoryRef::Body).iter().map(numbered).collect()
}

/// The list each body paragraph is in by its own numbering.
fn list_ids(s: &Session) -> Vec<Option<u32>> {
    let own = |p: &Path| s.doc.para(StoryRef::Body, p).and_then(|x| x.props.numbering).map(|n| n.num).filter(|n| *n != 0);
    s.doc.para_paths(StoryRef::Body).iter().map(own).collect()
}

#[test]
fn a_list_skips_the_blank_paragraphs_among_the_selected_text() {
    let mut s = Session::new(doc4me_doc::Document::from_text("one\n\ntwo"));
    select_all(&mut s);
    run(&mut s, "para.numbering", json!({}));
    assert_eq!(listed(&s), [true, false, true]);
    let ids = list_ids(&s);
    assert_eq!(ids[0], ids[2], "the numbers go on across the blank");
    // The unnumbered blank does not stop the button from switching the list off.
    run(&mut s, "para.numbering", json!({}));
    assert_eq!(listed(&s), [false; 3]);

    run(&mut s, "file.options", json!({"skipBlankListParagraphs": false}));
    run(&mut s, "para.bullets", json!({}));
    assert_eq!(listed(&s), [true; 3], "with the option off, blanks are listed too");
    // Changing the kind of list leaves no old bullet on the blank, nor the list's indent.
    run(&mut s, "file.options", json!({"skipBlankListParagraphs": true}));
    run(&mut s, "para.numbering", json!({}));
    assert_eq!(listed(&s), [true, false, true]);
    assert_eq!(s.doc.para_at(&Pos::body(1, 0)).and_then(|p| p.props.style.clone()), None);
}

#[test]
fn a_selection_of_only_blank_paragraphs_is_numbered() {
    let mut s = Session::new(doc4me_doc::Document::from_text("\n\nend"));
    run(&mut s, "select.range", json!({"anchor": Pos::body(0, 0), "focus": Pos::body(2, 0)}));
    run(&mut s, "para.numbering", json!({}));
    assert_eq!(listed(&s), [true, true, false], "the selection stops before the last paragraph");

    // An empty table cell selected as a cell, which looks like a caret.
    let mut s = self::s();
    run(&mut s, "insert.table", json!({"rows": 2, "cols": 2}));
    run(&mut s, "table.selectCell", json!({}));
    assert!(s.selected_table_cells().is_some());
    run(&mut s, "para.numbering", json!({}));
    assert_eq!(listed(&s).iter().filter(|on| **on).count(), 1);
}

#[test]
fn numbering_below_a_numbered_heading_starts_its_own_list() {
    let mut s = Session::new(doc4me_doc::Document::from_text("Heading\nitem"));
    run(&mut s, "list.multilevelPreset", json!({"preset": "headings"}));
    let heading = s.doc.para_at(&Pos::body(0, 0)).and_then(|p| s.doc.styles.resolve_para(&p.props).numbering).map(|n| n.num);
    assert!(heading.is_some(), "the heading is numbered by its style");
    run(&mut s, "caret.set", json!({"pos": Pos::body(1, 0)}));
    run(&mut s, "para.numbering", json!({}));
    let item = list_ids(&s)[1];
    assert!(item.is_some());
    assert_ne!(item, heading, "the item does not take the next heading number");
}

#[test]
fn defining_a_list_linked_to_a_style_leaves_blank_paragraphs_of_that_style_numbered_by_it() {
    let mut s = Session::new(doc4me_doc::Document::from_text("one\n\ntwo"));
    for path in s.doc.para_paths(StoryRef::Body) {
        s.doc.para_mut(StoryRef::Body, &path).unwrap().props.style = Some("Heading1".into());
    }
    select_all(&mut s);
    run(&mut s, "list.define", json!({"levels": [{"format": "decimal", "text": "%1.", "style": "Heading1"}]}));
    assert_eq!(listed(&s), [true; 3], "the style numbers every paragraph in it");
    let blank = s.doc.para_at(&Pos::body(1, 0)).unwrap();
    assert_eq!(blank.props.numbering, None, "the blank paragraph gets no direct numbering that would override the style");
}

#[test]
fn redefining_a_style_linked_list_in_place_leaves_blank_paragraphs_of_the_style_numbered_by_it() {
    let mut s = Session::new(doc4me_doc::Document::from_text("one\n\ntwo"));
    for path in s.doc.para_paths(StoryRef::Body) {
        s.doc.para_mut(StoryRef::Body, &path).unwrap().props.style = Some("Heading1".into());
    }
    run(&mut s, "list.multilevelPreset", json!({"preset": "headings"}));
    let blank = s.doc.para_at(&Pos::body(1, 0)).unwrap();
    let num = s.doc.styles.resolve_para(&blank.props).numbering.map(|n| n.num).unwrap();
    assert_ne!(num, 0, "Heading 1 is linked to the list");
    select_all(&mut s);
    run(&mut s, "list.define", json!({"num": num, "levels": [{"format": "upperRoman", "text": "%1."}]}));
    assert_eq!(listed(&s), [true; 3]);
    let blank = s.doc.para_at(&Pos::body(1, 0)).unwrap();
    assert_eq!(blank.props.numbering, None, "the blank paragraph keeps following its style");
}

#[test]
fn defining_a_list_skips_blank_paragraphs_when_enabled() {
    // Define New Bullet
    let mut s = Session::new(doc4me_doc::Document::from_text("one\n\ntwo"));
    select_all(&mut s);
    run(&mut s, "para.defineBullet", json!({"char": "★"}));
    assert_eq!(listed(&s), [true, false, true]);
    let ids = list_ids(&s);
    assert_eq!(ids[0], ids[2], "the new bullet list covers both text lines");
    run(&mut s, "file.options", json!({"skipBlankListParagraphs": false}));
    run(&mut s, "para.defineBullet", json!({"char": "◆"}));
    assert_eq!(listed(&s), [true; 3]);
    run(&mut s, "file.options", json!({"skipBlankListParagraphs": true}));
    run(&mut s, "para.defineBullet", json!({"char": "★"}));
    assert_eq!(listed(&s), [true, false, true]);
    assert_eq!(s.doc.para_at(&Pos::body(1, 0)).and_then(|p| p.props.style.clone()), None);

    // Define New Bullet collects used levels from listed paragraphs only (blank level 0 excluded).
    let mut s = Session::new(doc4me_doc::Document::from_text("one\n\ntwo"));
    run(&mut s, "para.numbering", json!({}));
    run(&mut s, "caret.set", json!({"pos": Pos::body(2, 0)}));
    run(&mut s, "para.numbering", json!({}));
    let num = list_ids(&s)[0].unwrap();
    s.doc.para_mut(StoryRef::Body, &Path::top(0)).unwrap().props.numbering = Some(doc4me_doc::props::NumRef { num, level: 1 });
    s.doc.para_mut(StoryRef::Body, &Path::top(2)).unwrap().props.numbering = Some(doc4me_doc::props::NumRef { num, level: 1 });
    select_all(&mut s);
    run(&mut s, "para.defineBullet", json!({"char": "★", "bold": true}));
    let new_num = list_ids(&s)[0].unwrap();
    assert_eq!(s.doc.numbering.level(new_num, 0).and_then(|l| l.chr.bold), None);
    assert_eq!(s.doc.numbering.level(new_num, 1).and_then(|l| l.chr.bold), Some(true));

    // Define New Multilevel List (list.define)
    let mut s = Session::new(doc4me_doc::Document::from_text("one\n\ntwo"));
    select_all(&mut s);
    run(&mut s, "list.define", json!({"levels": [{"format": "decimal", "text": "%1."}]}));
    assert_eq!(listed(&s), [true, false, true]);
    let ids = list_ids(&s);
    assert_eq!(ids[0], ids[2]);
    run(&mut s, "file.options", json!({"skipBlankListParagraphs": false}));
    run(&mut s, "list.define", json!({"levels": [{"format": "upperRoman", "text": "%1."}]}));
    assert_eq!(listed(&s), [true; 3]);
    run(&mut s, "file.options", json!({"skipBlankListParagraphs": true}));
    run(&mut s, "list.define", json!({"levels": [{"format": "decimal", "text": "%1."}]}));
    assert_eq!(listed(&s), [true, false, true]);
    assert_eq!(s.doc.para_at(&Pos::body(1, 0)).and_then(|p| p.props.style.clone()), None);

    // Define New Number Format (para.defineNumber)
    let mut s = Session::new(doc4me_doc::Document::from_text("one\n\ntwo"));
    select_all(&mut s);
    run(&mut s, "para.defineNumber", json!({"format": "lowerLetter", "text": "%1)"}));
    assert_eq!(listed(&s), [true, false, true]);
    let ids = list_ids(&s);
    assert_eq!(ids[0], ids[2]);
    run(&mut s, "file.options", json!({"skipBlankListParagraphs": false}));
    run(&mut s, "para.defineNumber", json!({"format": "decimal", "text": "%1."}));
    assert_eq!(listed(&s), [true; 3]);
    run(&mut s, "file.options", json!({"skipBlankListParagraphs": true}));
    run(&mut s, "para.defineNumber", json!({"format": "lowerLetter", "text": "%1)"}));
    assert_eq!(listed(&s), [true, false, true]);
    assert_eq!(s.doc.para_at(&Pos::body(1, 0)).and_then(|p| p.props.style.clone()), None);
}

/// Select the whole document (Mod+A's command).
fn select_all(s: &mut Session) {
    run(s, "select.all", json!({}));
}
