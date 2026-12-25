//! Objects set above a paragraph whose first line another object pushes down.
use super::*;

#[test]
fn dragging_above_a_pushed_first_line_keeps_the_drop_position() {
    use doc4me_doc::para::{Anchor, Float, InlineObject, OBJ, ShapeKind, Wrap};
    let shape = |w, h, float| InlineObject::Shape {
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
    };
    for frame_wrap in [Wrap::TopAndBottom, Wrap::BehindText] {
        // Original synthetic version of a first-line push. Only the frame wraps text.
        let mut doc = doc4me_doc::Document::from_text("A line under a frame.");
        let old_top = doc.last_section.margin_top;
        let (x, y) = (120.0, old_top - 22.0);
        let object = Float { wrap: Wrap::InFrontOfText, h_rel: Anchor::Page, v_rel: Anchor::Page, x, y: old_top + 12.0, ..Default::default() };
        let frame = Float { wrap: frame_wrap, v_rel: Anchor::Paragraph, y: -20.0, ..Default::default() };
        let at = Pos::body(0, 0);
        let end = Pos::body(0, OBJ.len_utf8());
        doc.insert_object(&at, shape(40.0, 18.0, object), &Default::default()).unwrap();
        doc.insert_object(&end, shape(300.0, 250.0, frame), &Default::default()).unwrap();
        let mut s = Session::new(doc);
        run(&mut s, "select.range", json!({"anchor": at, "focus": end}));
        run(&mut s, "arrange.bounds", json!({"page": 0, "x": x, "y": y}));
        let hit = s.layout().object(&at, 0).unwrap();
        assert!((hit.rect.y - y).abs() < 0.01 && (hit.rect.x - x).abs() < 0.01, "{frame_wrap:?}: {hit:?}");
        assert_eq!(hit.origin.y > old_top + 1.0, frame_wrap == Wrap::TopAndBottom);

        for (with_text, anchor) in [(false, Anchor::Page), (true, Anchor::Paragraph)] {
            run(&mut s, "arrange.moveWithText", json!({"value": with_text}));
            let hit = s.layout().object(&at, 0).unwrap();
            let (_, _, float) = s.doc.para_at(&at).unwrap().object_at(at.off).unwrap().frame().unwrap();
            assert_eq!(float.v_rel, anchor);
            assert!((hit.rect.y - y).abs() < 0.01, "{frame_wrap:?}, {anchor:?}: {hit:?}");
            let origin = if with_text { hit.origin.y } else { 0.0 };
            assert!((hit.rect.y - origin - float.y).abs() < 0.01, "{frame_wrap:?}, {anchor:?}: {hit:?}");
        }

        run(&mut s, "draw.stroke", json!({"page": 0, "points": [[x, y], [x + 10.0, y]], "width": 2.0}));
        let ink = s.layout().object(&at, 0).unwrap();
        assert!((ink.rect.y - (y - 1.0)).abs() < 0.01, "{frame_wrap:?}: {ink:?}");
    }
}
