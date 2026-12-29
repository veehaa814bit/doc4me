//! What the Font, Paragraph and Modify Style dialogs read and set.

use doc4me_doc::props::{Align, ParaProps};
use doc4me_doc::{Document, Pos, Rgb};
use serde_json::{Value, json};

use crate::{Selection, Session};

fn session(text: &str) -> Session {
    Session::new(Document::from_text(text))
}

fn run(s: &mut Session, id: &str, v: Value) -> Value {
    s.run(id, &v).unwrap_or_else(|e| panic!("{id} {v}: {e}"))
}

fn para(s: &Session, i: usize) -> ParaProps {
    s.doc.para_at(&Pos::body(i, 0)).unwrap().props.clone()
}

/// `mixed` names what only part of the selection has: `false` for it alone read as none of it.
#[test]
fn the_state_tells_what_differs_from_what_is_off() {
    let mut s = session("One Two");
    run(&mut s, "select.all", json!({}));
    assert_eq!(run(&mut s, "format.state", json!({}))["mixed"], json!([]));
    run(&mut s, "select.text", json!({"text": "One"}));
    let one = json!({"bold": true, "vertAlign": "subscript", "underline": "wave", "hidden": true, "shading": [0, 255, 0]});
    run(&mut s, "format.set", json!({"props": one}));
    assert_eq!(run(&mut s, "format.state", json!({}))["mixed"], json!([]), "all of One has it");
    run(&mut s, "select.all", json!({}));
    let state = run(&mut s, "format.state", json!({}));
    let mixed: Vec<&str> = state["mixed"].as_array().unwrap().iter().filter_map(Value::as_str).collect();
    for name in ["bold", "vertAlign", "underline", "hidden", "shading"] {
        assert!(mixed.contains(&name), "{name}: {mixed:?}");
    }
    for name in ["italic", "caps", "border", "outline"] {
        assert!(!mixed.contains(&name), "{name}: {mixed:?}");
    }
    s.sel = Selection::caret(Pos::body(0, 1));
    assert_eq!(run(&mut s, "format.state", json!({}))["mixed"], json!([]), "a caret has one format");
}

/// Space given in points replaces automatic spacing, which went on hiding it; only on that side.
#[test]
fn space_in_points_ends_automatic_spacing() {
    let mut s = session("One\nTwo");
    run(&mut s, "select.all", json!({}));
    run(&mut s, "para.set", json!({"props": {"spaceBeforeAuto": true, "spaceAfterAuto": true}}));
    run(&mut s, "para.set", json!({"props": {"spaceBefore": 6.0}}));
    let p = para(&s, 1);
    assert_eq!((p.space_before, p.space_before_auto, p.space_after_auto), (Some(6.0), Some(false), Some(true)));
    // Both named: as told.
    run(&mut s, "para.set", json!({"props": {"spaceBefore": 8.0, "spaceBeforeAuto": true}}));
    assert_eq!(para(&s, 1).space_before_auto, Some(true));

    run(&mut s, "styles.create", json!({"name": "Web", "basedOn": "Normal"}));
    run(&mut s, "styles.modify", json!({"style": "Web", "para": {"spaceBeforeAuto": true, "spaceAfterAuto": true}}));
    run(&mut s, "styles.create", json!({"name": "Child", "basedOn": "Web", "fromSelection": false}));
    run(&mut s, "styles.modify", json!({"style": "Child", "para": {"spaceAfter": 9.0}}));
    let own = s.doc.styles.find("Child").unwrap().para.clone();
    assert_eq!((own.space_after, own.space_after_auto, own.space_before_auto), (Some(9.0), Some(false), None));
    run(&mut s, "styles.modify", json!({"style": "Normal", "para": {"spaceAfter": 9.0}}));
    assert_eq!(s.doc.styles.find("Normal").unwrap().para.space_after_auto, None, "nothing to end");
}

#[test]
fn thai_distribution_is_an_alignment_on_the_page_too() {
    let mut s = session("หนึ่ง");
    run(&mut s, "para.set", json!({"props": {}, "onPage": {"align": "thaiDistribute"}}));
    assert_eq!(para(&s, 0).align, Some(Align::ThaiDistribute));
}

#[test]
fn a_style_can_give_up_its_underline_colour() {
    let mut s = session("One");
    run(&mut s, "styles.create", json!({"name": "Mine", "basedOn": "Normal"}));
    run(&mut s, "styles.modify", json!({"style": "Mine", "chr": {"underlineColor": [255, 0, 0], "underline": "single"}}));
    assert_eq!(s.doc.styles.find("Mine").unwrap().chr.underline_color, Some(Rgb(255, 0, 0)));
    run(&mut s, "styles.modify", json!({"style": "Mine", "clear": ["underlineColor"]}));
    let chr = &s.doc.styles.find("Mine").unwrap().chr;
    assert!(chr.underline_color.is_none() && chr.underline.is_some());
}
