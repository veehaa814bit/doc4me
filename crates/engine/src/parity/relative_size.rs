//! Drawings sized as a share of the page or a margin (`wp14:sizeRelH`, `wp14:sizeRelV`).

use super::*;
use doc4me_doc::para::{Anchor, Float, InlineObject, OBJ, RelSize, ShapeKind, SizeFrom, Wrap};

fn shape(w: f32, h: f32, float: Float) -> InlineObject {
    InlineObject::Shape {
        kind: ShapeKind::Rectangle,
        w,
        h,
        fill: None,
        stroke: None,
        stroke_width: 1.0,
        float,
        story: None,
        freeform: None,
        effects: Default::default(),
        extra: Default::default(),
    }
}

/// A selected rectangle as tall as the page and 60 pt wide, and a small one after it.
fn tall(rel_w: Option<RelSize>) -> Session {
    let mut doc = doc4me_doc::Document::from_text("Text beside a sidebar.");
    let on_page = Float { wrap: Wrap::InFrontOfText, h_rel: Anchor::Page, v_rel: Anchor::Page, ..Default::default() };
    let share = Float { rel_w, rel_h: Some(RelSize { from: SizeFrom::Page, pct: 100_000 }), ..on_page.clone() };
    doc.insert_object(&Pos::body(0, 0), shape(60.0, 40.0, share), &Default::default()).unwrap();
    doc.insert_object(&Pos::body(0, OBJ.len_utf8()), shape(30.0, 30.0, on_page), &Default::default()).unwrap();
    let mut s = Session::new(doc);
    run(&mut s, "select.objects", json!({"index": 0}));
    s
}

fn state(s: &mut Session) -> ((f32, f32), Float) {
    let shown = crate::cmd::objects::selected_size(s).unwrap();
    (shown, crate::cmd::objects::selected(s).unwrap().1.frame().unwrap().2.clone())
}

#[test]
fn resizing_one_side_keeps_the_other_sides_share() {
    let mut s = tall(None);
    let page_h = s.doc.last_section.page_h;
    let ((w, h), _) = state(&mut s);
    assert!((w - 60.0).abs() < 0.01 && (h - page_h).abs() < 0.01, "shown {w} x {h}");
    assert_eq!(run(&mut s, "shape.format", json!({}))["height"], json!(h), "the pane shows the drawn height");
    run(&mut s, "picture.size", json!({"width": 90, "lockAspect": false}));
    let ((w, h), f) = state(&mut s);
    assert!((w - 90.0).abs() < 0.01 && (h - page_h).abs() < 0.01 && f.rel_h.is_some(), "width alone: {w} x {h}");
    run(&mut s, "arrange.layout", json!({"width": 80, "height": h}));
    let ((w, _), f) = state(&mut s);
    assert!((w - 80.0).abs() < 0.01 && f.rel_h.is_some(), "the dialog's unchanged height keeps the share");
    run(&mut s, "picture.size", json!({"height": 100, "lockAspect": false}));
    let ((_, h), f) = state(&mut s);
    assert!((h - 100.0).abs() < 0.01 && f.rel_h.is_none(), "a height set replaces the share: {h}");
}

#[test]
fn scaling_counts_from_the_drawn_size() {
    let mut s = tall(Some(RelSize { from: SizeFrom::Page, pct: 50_000 }));
    let ((w, h), _) = state(&mut s);
    run(&mut s, "picture.size", json!({"scale": 50}));
    let ((w2, h2), f) = state(&mut s);
    assert!((w2 - w / 2.0).abs() < 0.01 && (h2 - h / 2.0).abs() < 0.01, "{w2} x {h2}, from {w} x {h}");
    assert_eq!((f.rel_w, f.rel_h), (None, None));
}

#[test]
fn a_grouped_drawing_keeps_the_size_it_showed() {
    let mut s = tall(None);
    let page_h = s.doc.last_section.page_h;
    run(&mut s, "select.addObject", json!({"index": 1}));
    run(&mut s, "arrange.group", json!({}));
    let ((_, h), f) = state(&mut s);
    assert!((h - page_h).abs() < 0.5 && f.rel_h.is_none(), "the group: {h}");
    // A group sized as a share itself shares out the size it shows.
    let at = crate::cmd::objects::selected(&s).unwrap().0;
    let half = RelSize { from: SizeFrom::Page, pct: 50_000 };
    s.doc.para_mut(at.story, &at.path).unwrap().object_at_mut(at.off).unwrap().float_mut().unwrap().rel_h = Some(half);
    let mut s = Session::new(s.doc.clone());
    run(&mut s, "select.objects", json!({"index": 0}));
    run(&mut s, "arrange.ungroup", json!({}));
    let ((_, h), f) = state(&mut s);
    assert!((h - page_h / 2.0).abs() < 0.5 && f.rel_h.is_none(), "ungrouped: {h}");
}
