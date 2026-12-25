//! WordArt and connectors through the commands.

use doc4me_doc::connector::{ConnEnd, ShapeExtra, ends};
use doc4me_doc::para::{Anchor, Float, InlineObject, ShapeKind, Wrap};
use doc4me_doc::props::CharProps;
use doc4me_doc::{Document, Paragraph, Pos, para_block};
use serde_json::json;

use crate::Session;

fn run(s: &mut Session, id: &str, v: serde_json::Value) -> serde_json::Value {
    s.run(id, &v).unwrap_or_else(|e| panic!("{id}: {e}"))
}

/// A page-placed rectangle (id 1) at x 100 and ellipse (id 2) at x 300, 72 × 36 at y 200, and an
/// elbow connector from the rectangle's right side to the ellipse's left side, all in body
/// paragraph 0 after "Body " (objects at 5, 8, 11).
fn joined() -> Session {
    let float = |x: f32| Float { wrap: Wrap::InFrontOfText, h_rel: Anchor::Page, v_rel: Anchor::Page, x, y: 200.0, ..Default::default() };
    let shape = |kind, x, extra| InlineObject::Shape {
        kind,
        w: 72.0,
        h: 36.0,
        fill: None,
        stroke: None,
        stroke_width: 1.0,
        float: float(x),
        story: None,
        freeform: None,
        effects: Default::default(),
        extra,
    };
    let link = ShapeExtra { start: Some(ConnEnd { id: 1, site: 3 }), end: Some(ConnEnd { id: 2, site: 2 }), ..Default::default() };
    let mut p = Paragraph::with_text("Body ", CharProps::default());
    for o in [
        shape(ShapeKind::Rectangle, 100.0, ShapeExtra { id: 1, ..Default::default() }),
        shape(ShapeKind::Ellipse, 300.0, ShapeExtra { id: 2, ..Default::default() }),
        shape(ShapeKind::ElbowConnector, 0.0, link),
    ] {
        let end = p.len();
        p.insert_object(end, o, &CharProps::default()).unwrap();
    }
    let mut d = Document::new();
    d.body = vec![para_block(p)];
    Session::new(d)
}

fn select(s: &mut Session, off: usize) {
    run(s, "select.range", json!({"anchor": Pos::body(0, off), "focus": Pos::body(0, off + 3)}));
}

/// The connector's start and end on the page.
fn connector_ends(s: &mut Session) -> ((f32, f32), (f32, f32)) {
    let pos = Pos::body(0, 11);
    let hit = s.layout().object(&pos, 0).unwrap();
    let Some(InlineObject::Shape { float, .. }) = s.doc.para_at(&pos).and_then(|p| p.object_at(pos.off)) else { panic!() };
    let r = hit.rect;
    let (a, b) = ends(r.x, r.y, r.w, r.h, float.flip_h, float.flip_v);
    let round = |p: (f32, f32)| ((p.0 * 100.0).round() / 100.0, (p.1 * 100.0).round() / 100.0);
    (round(a), round(b))
}

#[test]
fn a_rerouted_connector_is_still_undoable() {
    let mut s = joined();
    select(&mut s, 5);
    let before = connector_ends(&mut s);
    // A nudge by nothing moves nothing, but the connector is stale and gets rerouted.
    run(&mut s, "arrange.nudge", json!({"dx": 0, "dy": 0}));
    assert_ne!(connector_ends(&mut s), before, "the connector was rerouted");
    assert_eq!(s.undo_depth(), 1, "the reroute is an undo step of its own");
    // One undo takes the reroute back.
    run(&mut s, "edit.undo", json!({}));
    assert_eq!(connector_ends(&mut s), before, "one undo takes the reroute back");
}
