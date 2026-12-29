//! `layout.pageSetup` with `change`: what the Page Setup dialog sends.

use serde_json::{Value, json};

use crate::{CmdError, Selection, Session, cmd::page::sect};
use doc4me_doc::{Document, Pos, StoryRef, section::SectionStart};

fn session(text: &str) -> Session {
    Session::new(Document::from_text(text))
}

fn change(s: &mut Session, c: Value, apply: &str) -> Result<Value, CmdError> {
    s.run("layout.pageSetup", &json!({"change": c, "apply": apply}))
}

/// Paper, margins, orientation and the rest go together: one Undo takes them all back.
#[test]
fn page_setup_changes_everything_in_one_step() {
    let mut s = session("One\nTwo");
    let (before, undo) = (s.doc.clone(), s.undo_depth());
    let all = json!({
        "width": 419.53, "height": 595.28, "orientation": "landscape", "top": 30.0, "bottom": 31.0, "left": 32.0, "right": 33.0, "gutter": 9.0,
        "mirror": true, "header": 20.0, "footer": 21.0, "start": "oddPage", "verticalAlign": "center", "differentFirstPage": true,
        "differentOddEven": true, "rtl": true, "grid": {"type": "lines", "linesPerPage": 20}
    });
    change(&mut s, all, "section").unwrap();
    let x = sect(&s);
    assert_eq!((x.page_w, x.page_h, x.landscape), (595.28, 419.53, true));
    assert_eq!((x.margin_top, x.margin_bottom, x.margin_left, x.margin_right, x.gutter), (30.0, 31.0, 32.0, 33.0, 9.0));
    assert_eq!((x.header, x.footer, x.start, x.valign), (20.0, 21.0, SectionStart::OddPage, doc4me_doc::props::VAlign::Center));
    assert!(x.title_page && x.rtl && s.doc.settings.mirror_margins && s.doc.settings.even_odd_headers);
    assert_eq!(x.grid_lines_per_page(), 20);
    assert_eq!(s.undo_depth(), undo + 1);
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(s.doc, before);
}

/// Margins that leave no room, and values that mean nothing, change nothing at all.
#[test]
fn page_setup_refuses_as_a_whole() {
    let mut s = session("One\nTwo");
    let (before, undo, sel) = (s.doc.clone(), s.undo_depth(), s.sel.clone());
    for (c, apply) in [
        (json!({"width": 150.0, "height": 200.0}), "section"),
        (json!({"width": 150.0, "height": 200.0, "verticalAlign": "center"}), "forward"),
        (json!({"differentFirstPage": true, "left": 5000.0}), "document"),
        (json!({"width": -4.0}), "section"),
        (json!({"top": "wide"}), "section"),
        (json!({"rtl": 3}), "section"),
        (json!({"orientation": "sideways"}), "section"),
        (json!({"start": "someday"}), "section"),
        (json!({"verticalAlign": "tilted"}), "section"),
        (json!({"grid": {"type": "dots"}}), "section"),
        (json!({"colour": "red"}), "section"),
        (json!({"rtl": true}), "everywhere"),
        (json!({"rtl": true}), "selection"),
        (json!("rtl"), "section"),
    ] {
        assert!(change(&mut s, c.clone(), apply).is_err(), "{c} {apply}");
        assert_eq!((&s.doc, s.undo_depth(), &s.sel), (&before, undo, &sel), "{c} {apply}");
    }
}

/// Smaller paper with margins that fit it, in whichever order they would have been refused alone.
#[test]
fn page_setup_checks_what_it_ends_with() {
    let mut s = session("One");
    change(&mut s, json!({"left": 250.0, "right": 250.0}), "section").unwrap();
    change(&mut s, json!({"width": 200.0, "height": 300.0, "left": 10.0, "right": 10.0}), "section").unwrap();
    assert_eq!((sect(&s).page_w, sect(&s).margin_left), (200.0, 10.0));
    change(&mut s, json!({"width": 612.0, "height": 792.0, "left": 250.0, "right": 250.0}), "section").unwrap();
    assert_eq!((sect(&s).page_w, sect(&s).margin_left), (612.0, 250.0));
}

/// A section whose margins never fitted keeps them when something else changes, and only what is
/// given changes: an exact top margin stays exact.
#[test]
fn page_setup_leaves_the_rest_alone() {
    let mut s = session("One");
    {
        let x = s.doc.section_mut(0);
        (x.margin_top, x.margin_left) = (-50.0, 900.0);
    }
    change(&mut s, json!({"verticalAlign": "bottom"}), "section").unwrap();
    assert_eq!((sect(&s).margin_top, sect(&s).margin_left), (-50.0, 900.0));
    change(&mut s, json!({"left": 40.0}), "section").unwrap();
    assert_eq!((sect(&s).margin_top, sect(&s).margin_left), (-50.0, 40.0));
    change(&mut s, json!({"top": -30.0}), "section").unwrap();
    assert_eq!(sect(&s).margin_top, -30.0);
}

/// Apply to: this section, the whole document, from the caret on, or the selected text.
#[test]
fn page_setup_applies_where_it_is_told() {
    let valigns = |s: &Session| s.doc.sections().iter().map(|(_, x)| x.valign == doc4me_doc::props::VAlign::Center).collect::<Vec<_>>();
    let center = json!({"verticalAlign": "center"});
    let mut s = session("One\nTwo\nThree\nFour");
    s.sel = Selection::caret(Pos::body(1, 0));
    change(&mut s, center.clone(), "forward").unwrap();
    assert_eq!(valigns(&s), [false, true]);
    assert_eq!(s.doc.sections()[1].1.start, SectionStart::NextPage);
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(valigns(&s), [false], "one step, with its section break");

    // At the start of the text or of a section no break is needed.
    s.sel = Selection::caret(Pos::body(0, 0));
    change(&mut s, center.clone(), "forward").unwrap();
    assert_eq!(valigns(&s), [true]);
    s.run("edit.undo", &json!({})).unwrap();

    s.sel = Selection { anchor: Pos::body(1, 0), focus: Pos::body(2, 5) };
    change(&mut s, center.clone(), "selection").unwrap();
    assert_eq!(valigns(&s), [false, true, false]);
    assert!(s.doc.sections().iter().skip(1).all(|(_, x)| x.start == SectionStart::NextPage));
    assert_eq!(s.selected_text().replace('\r', "\n").trim(), "Two\nThree");

    change(&mut s, center.clone(), "document").unwrap();
    assert_eq!(valigns(&s), [true, true, true]);
    s.sel = Selection::caret(s.doc.end_of(StoryRef::Body));
    change(&mut s, json!({"verticalAlign": "top"}), "section").unwrap();
    assert_eq!(valigns(&s), [true, true, false]);
}

/// A booklet's paper is the sheet: its pages are half of it, and whole again after it.
#[test]
fn page_setup_sizes_a_booklets_sheets() {
    let mut s = session("One");
    change(&mut s, json!({"width": 612.0, "height": 792.0, "left": 40.0, "right": 40.0, "bookFold": true, "sheets": 2}), "section").unwrap();
    assert_eq!((sect(&s).page_w, sect(&s).page_h, s.doc.settings.book_fold_sheets), (396.0, 612.0, 2));
    change(&mut s, json!({"width": 595.28, "height": 841.89}), "section").unwrap();
    assert!((sect(&s).page_w - 420.945).abs() < 0.01 && sect(&s).page_h == 595.28);
    let before = s.doc.clone();
    assert!(change(&mut s, json!({"width": 100.0, "height": 120.0}), "section").is_err());
    assert_eq!(s.doc, before);
    change(&mut s, json!({"bookFold": false}), "section").unwrap();
    assert!((sect(&s).page_h - 841.89).abs() < 0.01 && sect(&s).page_w == 595.28);
}
