use doc4me_doc::para::{InlineObject, ShapeKind};
use serde_json::json;

use crate::Session;

fn session() -> Session {
    let mut s = Session::new(doc4me_doc::Document::new());
    s.run("document.setText", &json!({"text": "First paragraph of text.\nSecond paragraph of text."})).unwrap();
    s
}

fn ink(s: &Session) -> Vec<InlineObject> {
    s.doc.body.iter().filter_map(|b| b.as_para()).flat_map(|p| p.objects.iter()).filter(|o| o.ink().is_some()).cloned().collect()
}

/// A closed rectangle drawn as page points, `per` points to a side.
fn rect_stroke(x: f32, y: f32, w: f32, h: f32) -> Vec<[f32; 2]> {
    let c = [[x, y], [x + w, y], [x + w, y + h], [x, y + h]];
    let mut pts = Vec::new();
    for i in 0..4 {
        let (a, b) = (c[i], c[(i + 1) % 4]);
        for k in 0..10 {
            let t = k as f32 / 10.0;
            pts.push([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]);
        }
    }
    pts.push([x, y]);
    pts
}

#[test]
fn the_lasso_selects_the_ink_inside_and_moves_recolours_and_deletes_it() {
    let mut s = session();
    s.run("draw.stroke", &json!({"page": 0, "points": [[100, 100], [140, 110]]})).unwrap();
    s.run("draw.stroke", &json!({"page": 0, "points": [[300, 300], [340, 310]]})).unwrap();
    // Without points it picks up the lasso; a loop around the first stroke selects only it.
    s.run("draw.lasso", &json!({})).unwrap();
    assert_eq!(s.view.draw.mode, super::DrawMode::Lasso);
    let r = s.run("draw.lasso", &json!({"page": 0, "points": [[80, 80], [200, 80], [200, 150], [80, 150]]})).unwrap();
    assert_eq!(r["count"], 1);
    let before = s.layout().object(&super::lasso_selection(&s).unwrap().items[0], 0).unwrap().rect;
    // Moved, recoloured: each one undo step, and the selection stays.
    let steps = s.undo_depth();
    s.run("draw.lassoMove", &json!({"dx": 20, "dy": -10})).unwrap();
    s.run("draw.lassoColor", &json!({"color": "0070C0"})).unwrap();
    assert_eq!(s.undo_depth(), steps + 2);
    let sel = super::lasso_selection(&s).unwrap().items[0].clone();
    let after = s.layout().object(&sel, 0).unwrap().rect;
    assert!((after.x - before.x - 20.0).abs() < 0.01 && (after.y - before.y + 10.0).abs() < 0.01, "{before:?} -> {after:?}");
    let objs = ink(&s);
    let blue = objs.iter().filter(|o| matches!(o, InlineObject::Shape { stroke: Some(c), .. } if c.hex() == "0070C0")).count();
    assert_eq!(blue, 1);
    // Recolouring to the colour it has changes nothing, and the selection stays; an edit
    // elsewhere ends it.
    s.run("draw.lassoColor", &json!({"color": "0070C0"})).unwrap();
    assert_eq!(s.undo_depth(), steps + 2);
    assert_eq!(super::lasso_selection(&s).map(|l| l.items.clone()), Some(vec![sel.clone()]));
    s.run("text.insert", &json!({"text": "x"})).unwrap();
    assert!(super::lasso_selection(&s).is_none());
    let r = s.run("draw.lasso", &json!({"page": 0, "points": [[80, 80], [260, 80], [260, 180], [80, 180]]})).unwrap();
    assert_eq!(r["count"], 1);
    // Deleted: only the selected stroke goes, and the selection with it.
    s.run("draw.lassoDelete", &json!({})).unwrap();
    assert_eq!(ink(&s).len(), 1);
    assert!(super::lasso_selection(&s).is_none());
    assert!(s.run("draw.lassoMove", &json!({"dx": 1, "dy": 1})).is_err(), "nothing selected");
    // Hostile loops are refused or select nothing; they never panic.
    assert!(s.run("draw.lasso", &json!({"page": 0, "points": [[1, 1], [2, 2]]})).is_err());
    let huge: Vec<[f64; 2]> = (0..20_000).map(|i| [(i % 600) as f64, (i / 40) as f64]).collect();
    let _ = s.run("draw.lasso", &json!({"page": 0, "points": huge}));
}

/// Every drawing in the body, in document order.
fn drawings(s: &Session) -> Vec<InlineObject> {
    s.doc
        .body
        .iter()
        .filter_map(|b| b.as_para())
        .flat_map(|p| p.objects.iter())
        .filter(|o| matches!(o, InlineObject::Shape { .. }))
        .cloned()
        .collect()
}

/// A straight stroke from (100, 300) to (300, 300).
fn shaft_stroke() -> Vec<[f32; 2]> {
    (0..=40).map(|i| [100.0 + i as f32 * 5.0, 300.0]).collect()
}

#[test]
fn ink_to_shape_turns_a_line_and_a_head_drawn_after_it_into_one_arrow_in_one_undo_step() {
    let mut s = session();
    s.run("draw.inkToShape", &json!({"value": true})).unwrap();
    let r = s.run("draw.stroke", &json!({"page": 0, "points": shaft_stroke(), "color": "C00000", "width": 2})).unwrap();
    assert_eq!(r["shape"], "line");
    let steps = s.undo_depth();
    // An open V at the right-hand end, drawn as a second stroke.
    let head = [[274.0, 285.0], [287.0, 292.5], [300.0, 300.0], [287.0, 307.5], [274.0, 315.0]];
    let r = s.run("draw.stroke", &json!({"page": 0, "points": head})).unwrap();
    assert_eq!(r["shape"], "arrow");
    assert_eq!(s.undo_depth(), steps + 1, "paired in one undo step");
    assert!(ink(&s).is_empty(), "the head stroke is gone");
    let all = drawings(&s);
    let [InlineObject::Shape { kind, w, stroke, stroke_width, extra, float, .. }] = all.as_slice() else { panic!("one arrow: {all:?}") };
    assert_eq!((*kind, *stroke, *stroke_width), (ShapeKind::StraightConnector, Some(doc4me_doc::Rgb(0xC0, 0, 0)), 2.0));
    assert!(extra.arrow_end && !extra.arrow_start && !float.flip_h && !float.flip_v, "{extra:?} {float:?}");
    assert!((w - 200.0).abs() < 1.0, "{w}");
    let at: doc4me_doc::Pos = serde_json::from_value(r["pos"].clone()).unwrap();
    assert!(matches!(s.doc.para_at(&at).and_then(|p| p.object_at(at.off)), Some(InlineObject::Shape { kind: ShapeKind::StraightConnector, .. })));
    let rect = s.layout().object(&at, 0).unwrap().rect;
    assert!((rect.x - 100.0).abs() < 1.0 && (rect.y - 300.0).abs() < 1.0, "where the line was: {rect:?}");
    let got: Vec<f32> = r["rect"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap() as f32).collect();
    assert!(
        got.len() == 4 && [rect.x, rect.y, rect.w, rect.h].iter().zip(&got).all(|(a, b)| (a - b).abs() < 0.5),
        "the arrow's rect, not the deleted head's: {got:?} vs {rect:?}"
    );
    // It survives a DOCX save and open.
    let back = doc4me_docx::read(&doc4me_docx::write(&s.doc).unwrap()).unwrap();
    let again: Vec<_> = back.body.iter().filter_map(|b| b.as_para()).flat_map(|p| p.objects.iter()).collect();
    assert!(
        again
            .iter()
            .any(|o| matches!(o, InlineObject::Shape { kind: ShapeKind::StraightConnector, extra, .. } if extra.arrow_end && !extra.arrow_start)),
        "{again:?}"
    );
    // Undo brings back the line, without the head.
    s.run("edit.undo", &json!({})).unwrap();
    let all = drawings(&s);
    let [InlineObject::Shape { kind: ShapeKind::Freeform, extra, .. }] = all.as_slice() else { panic!("the line: {all:?}") };
    assert!(!extra.arrow_end);
    assert!(ink(&s).is_empty());
}

#[test]
fn ink_to_shape_pairs_a_closed_triangle_head_at_the_start_and_a_head_drawn_first() {
    let mut s = session();
    s.run("draw.inkToShape", &json!({"value": true})).unwrap();
    s.run("draw.stroke", &json!({"page": 0, "points": shaft_stroke()})).unwrap();
    // A closed triangle at the left end, where the line began: the arrow points left.
    let tri = [[100.0, 300.0], [113.0, 292.5], [126.0, 285.0], [126.0, 300.0], [126.0, 315.0], [113.0, 307.5], [100.0, 300.0]];
    let r = s.run("draw.stroke", &json!({"page": 0, "points": tri})).unwrap();
    assert_eq!(r["shape"], "arrow");
    let all = drawings(&s);
    let [InlineObject::Shape { kind: ShapeKind::StraightConnector, extra, float, .. }] = all.as_slice() else { panic!("one arrow: {all:?}") };
    assert!(extra.arrow_end && float.flip_h && !float.flip_v, "tip at the left: {extra:?} {float:?}");
    // Head first (it stays ink on its own), then the shaft that ends at its apex.
    let mut s = session();
    s.run("draw.inkToShape", &json!({"value": true})).unwrap();
    let r = s.run("draw.stroke", &json!({"page": 0, "points": [[274.0, 285.0], [300.0, 300.0], [274.0, 315.0]]})).unwrap();
    assert!(r["shape"].is_null());
    let r = s.run("draw.stroke", &json!({"page": 0, "points": shaft_stroke()})).unwrap();
    assert_eq!(r["shape"], "arrow");
    assert!(ink(&s).is_empty());
    let all = drawings(&s);
    let [InlineObject::Shape { kind: ShapeKind::StraightConnector, extra, float, .. }] = all.as_slice() else { panic!("one arrow: {all:?}") };
    assert!(extra.arrow_end && !float.flip_h, "{extra:?} {float:?}");
    // A V far from the line's ends stays ink, and the line stays a line.
    let mut s = session();
    s.run("draw.inkToShape", &json!({"value": true})).unwrap();
    s.run("draw.stroke", &json!({"page": 0, "points": shaft_stroke()})).unwrap();
    let r = s.run("draw.stroke", &json!({"page": 0, "points": [[174.0, 385.0], [200.0, 400.0], [174.0, 415.0]]})).unwrap();
    assert!(r["shape"].is_null());
    assert_eq!(ink(&s).len(), 1);
    assert!(drawings(&s).iter().all(|o| !matches!(o, InlineObject::Shape { kind: ShapeKind::StraightConnector, .. })));
}

#[test]
fn converting_a_lasso_selection_pairs_a_line_and_a_head_stroke_into_an_arrow() {
    let mut s = session();
    s.run("draw.stroke", &json!({"page": 0, "points": shaft_stroke(), "color": "0070C0"})).unwrap();
    s.run("draw.stroke", &json!({"page": 0, "points": [[274.0, 285.0], [300.0, 300.0], [274.0, 315.0]]})).unwrap();
    s.run("draw.stroke", &json!({"page": 0, "points": rect_stroke(100.0, 400.0, 120.0, 60.0)})).unwrap();
    assert_eq!(ink(&s).len(), 3);
    let steps = s.undo_depth();
    s.run("draw.lasso", &json!({"page": 0, "points": [[80, 260], [340, 260], [340, 480], [80, 480]]})).unwrap();
    let r = s.run("draw.inkToShape", &json!({})).unwrap();
    let names: Vec<&str> = r["converted"].as_array().unwrap().iter().filter_map(|c| c["shape"].as_str()).collect();
    assert!(names.contains(&"arrow") && names.contains(&"rectangle"), "{names:?}");
    assert!(ink(&s).is_empty(), "the head stroke went into the arrow");
    let all = drawings(&s);
    assert_eq!(all.len(), 2, "{all:?}");
    let arrow = all.iter().find(|o| matches!(o, InlineObject::Shape { kind: ShapeKind::StraightConnector, .. }));
    let Some(InlineObject::Shape { extra, stroke, .. }) = arrow else { panic!("{all:?}") };
    assert!(extra.arrow_end && *stroke == Some(doc4me_doc::Rgb(0, 0x70, 0xC0)));
    // The selection still holds what's left: deleting it removes both shapes.
    s.run("draw.lassoDelete", &json!({})).unwrap();
    assert!(drawings(&s).is_empty());
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(drawings(&s).len(), 2);
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(ink(&s).len(), 3, "one undo step brings all three strokes back");
    assert_eq!(s.undo_depth(), steps);
}
