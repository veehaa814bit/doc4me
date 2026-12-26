//! Commands that change every selected object, the text box the caret is in, lines and pictures'
//! looks, as WordCraft and Word have them.

use crate::Session;
use doc4me_doc::para::InlineObject;
use doc4me_doc::{Document, Pos, StoryRef};
use serde_json::{Value, json};

fn frames(s: &Session) -> Vec<(f32, f32, f32)> {
    crate::cmd::objects::all_objects(s).into_iter().filter_map(|(_, o)| o.frame().map(|(w, h, f)| (w, h, f.spin().deg))).collect()
}

fn shapes(kinds: &[&str]) -> Session {
    let mut s = Session::new(Document::new());
    for k in kinds {
        s.run("insert.shape", &json!({"kind": k})).unwrap();
    }
    s
}

#[test]
fn shapes_inserted_in_a_row_stay_and_commands_change_every_selected_one() {
    let mut s = shapes(&["rectangle", "ellipse", "star"]);
    assert_eq!(frames(&s).len(), 3, "a new shape doesn't replace the one just inserted");
    s.run("select.objects", &json!({"index": 0})).unwrap();
    s.run("select.addObject", &json!({"index": 2})).unwrap();
    let before = frames(&s);
    s.run("picture.size", &json!({"width": 50, "height": 40, "lockAspect": false})).unwrap();
    s.run("arrange.rotation", &json!({"degrees": 30})).unwrap();
    let f = frames(&s);
    assert_eq!((f[0], f[2]), ((50.0, 40.0, 30.0), (50.0, 40.0, 30.0)));
    assert_eq!(f[1].2, 0.0);
    // One undo step each, whatever the number of objects.
    s.run("edit.undo", &json!({})).unwrap();
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(frames(&s), before);
    s.run("edit.redo", &json!({})).unwrap();
    s.run("edit.redo", &json!({})).unwrap();
    // A locked one among them refuses the lot, and nothing changes.
    s.run("select.objects", &json!({"index": 1})).unwrap();
    s.run("shape.lock", &json!({"locked": true})).unwrap();
    s.run("select.objects", &json!({"index": 0})).unwrap();
    s.run("select.addObject", &json!({"index": 1})).unwrap();
    assert!(s.run("arrange.rotation", &json!({"degrees": 90})).is_err());
    assert_eq!(frames(&s), f);
}

#[test]
fn a_chart_selected_first_does_not_stop_the_shape_beside_it() {
    let mut s = Session::new(Document::new());
    s.run("insert.chart", &json!({"type": "column"})).unwrap();
    s.run("caret.docEnd", &json!({})).unwrap();
    s.run("insert.shape", &json!({"kind": "rectangle"})).unwrap();
    s.run("select.objects", &json!({"index": 0})).unwrap();
    assert!(s.why_disabled("arrange.rotation").is_some(), "a chart alone doesn't turn");
    s.run("select.addObject", &json!({"index": 1})).unwrap();
    s.run("arrange.rotation", &json!({"degrees": 45})).unwrap();
    assert_eq!(frames(&s).iter().map(|f| f.2).collect::<Vec<_>>(), [0.0, 45.0]);
}

#[test]
fn the_text_box_the_caret_is_in_takes_object_commands() {
    let mut s = Session::new(Document::new());
    s.run("insert.textBox", &json!({"text": "Boxed"})).unwrap();
    assert!(matches!(s.sel.focus.story, StoryRef::Part(_)));
    let caret = s.sel.clone();
    s.run("picture.size", &json!({"width": 250, "height": 140, "lockAspect": false})).unwrap();
    s.run("arrange.rotation", &json!({"degrees": 90})).unwrap();
    assert_eq!(frames(&s), [(250.0, 140.0, 90.0)]);
    assert_eq!(s.sel, caret, "the caret stays in the box");
}

fn line(w: f32, h: f32, flip_v: bool) -> Session {
    use doc4me_doc::para::{Anchor, Float, ShapeKind, Wrap};
    let float = Float { wrap: Wrap::InFrontOfText, h_rel: Anchor::Page, v_rel: Anchor::Page, x: 300.0, y: 600.0, flip_v, ..Default::default() };
    let shape = InlineObject::Shape {
        kind: ShapeKind::Line,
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
    let mut s = Session::new(Document::new());
    s.doc.insert_object(&Pos::body(0, 0), shape, &Default::default()).unwrap();
    s.run("select.objects", &json!({"index": 0})).unwrap();
    s
}

#[test]
fn a_level_line_stays_level_and_a_line_s_end_moves_alone() {
    let mut s = line(200.0, 0.0, false);
    s.run("arrange.bounds", &json!({"page": 0, "x": 150, "y": 300})).unwrap();
    let r = s.layout().object(&Pos::body(0, 0), 0).unwrap().rect;
    assert_eq!((r.x, r.y, r.w, r.h), (150.0, 300.0, 200.0, 0.0));
    // Flipped, the line runs from (300, 700) to (400, 600): the start stays put.
    let mut s = line(100.0, 100.0, true);
    s.run("shape.connect", &json!({"end": {"x": 450.0, "y": 650.0}})).unwrap();
    let r = s.layout().object(&Pos::body(0, 0), 0).unwrap().rect;
    assert_eq!((r.x, r.y, r.w, r.h), (300.0, 650.0, 150.0, 50.0));
    assert!(s.run("shape.connect", &json!({"end": {"path": [0], "off": 0}})).is_err(), "lines don't glue");
}

/// The selected picture's pixels.
fn pixels(s: &Session) -> image::RgbaImage {
    let Some((_, InlineObject::Image { media, .. })) = crate::cmd::objects::selected(s) else { panic!("a picture") };
    image::load_from_memory(s.doc.media.get(&media).unwrap()).unwrap().to_rgba8()
}

#[test]
fn a_picture_s_style_border_and_effect_replace_each_other() {
    let cutout = image::RgbaImage::from_fn(20, 10, |x, y| {
        if (8..12).contains(&x) && (3..7).contains(&y) { image::Rgba([200, 30, 30, 255]) } else { image::Rgba([0, 0, 0, 0]) }
    });
    let mut data = Vec::new();
    image::DynamicImage::ImageRgba8(cutout).write_to(&mut std::io::Cursor::new(&mut data), image::ImageFormat::Png).unwrap();
    let mut s = Session::new(Document::new());
    s.run("insert.picture", &json!({"data": crate::cmd::insert::base64_encode(&data)})).unwrap();
    let go = |s: &mut Session, id: &str, v: Value| {
        s.run(id, &v).unwrap();
        pixels(s)
    };
    let one = go(&mut s, "picture.border", json!({"width": 4}));
    assert_eq!(one.dimensions(), (28, 18));
    assert_eq!((one.get_pixel(0, 0).0[3], one.get_pixel(4, 4).0[3]), (255, 0), "the picture's clear background stays clear");
    assert_eq!(go(&mut s, "picture.border", json!({"width": 2})).dimensions(), (24, 14), "a second border replaces the first");
    let framed = go(&mut s, "picture.style", json!({"style": "simpleFrame"}));
    assert_eq!(go(&mut s, "picture.style", json!({"style": "simpleFrame"})), framed, "the same style twice is the style once");
    let inverted = go(&mut s, "picture.effects", json!({"effect": "invert"}));
    assert_ne!(inverted, framed);
    assert_eq!(go(&mut s, "picture.effects", json!({"effect": "none"})), framed, "the effect comes off, the frame stays");
}

#[test]
fn a_failed_paste_leaves_the_equation_open() {
    let mut s = Session::new(Document::new());
    s.run("insert.equation", &json!({"linear": "x"})).unwrap();
    let (math, sel) = (s.math.clone(), s.sel.clone());
    assert!(math.is_some());
    assert!(s.run("edit.paste", &json!({})).is_err());
    assert_eq!((s.math.clone(), s.sel.clone()), (math, sel));
    s.run("edit.pasteText", &json!({"text": "y"})).unwrap();
    assert!(s.math.is_none());
}

#[test]
fn a_protected_document_greys_out_what_it_refuses() {
    let mut s = Session::new(Document::from_text("Locked"));
    s.run("review.restrict", &json!({"mode": "readOnly"})).unwrap();
    assert_eq!(s.why_disabled("format.bold"), Some("the document is protected (read only)"));
    assert_eq!(s.why_disabled("caret.right"), None);
    s.run("review.restrict", &json!({"stop": true})).unwrap();
    s.run("review.restrict", &json!({"mode": "comments"})).unwrap();
    assert_eq!(s.why_disabled("review.newComment"), None);
    assert!(s.why_disabled("text.insert").is_some());
}

/// A list of tables beside a table of contents keeps its captions' pages when everything updates.
#[test]
fn updating_everything_keeps_a_list_of_tables_pages() {
    let mut s = Session::new(Document::from_text("Front page"));
    for page in 2..=4 {
        s.run("caret.docEnd", &json!({})).unwrap();
        s.run("text.pageBreak", &json!({})).unwrap();
        s.run("text.newParagraph", &json!({})).unwrap();
        s.run("references.caption", &json!({"label": "Table", "text": format!("On page {page}")})).unwrap();
        s.run("caret.docEnd", &json!({})).unwrap();
        s.run("text.newParagraph", &json!({})).unwrap();
    }
    s.run("caret.docStart", &json!({})).unwrap();
    s.run("references.toc", &json!({})).unwrap();
    s.run("references.tableOfFigures", &json!({"label": "Table"})).unwrap();
    let pages = |s: &Session| -> Vec<String> {
        s.doc
            .plain_text(StoryRef::Body)
            .lines()
            .filter(|l| l.starts_with("Table ") && l.contains('\t'))
            .filter_map(|l| Some(l.rsplit_once('\t')?.1.to_string()))
            .collect()
    };
    assert_eq!(pages(&s), ["2", "3", "4"]);
    s.run("references.updateFields", &json!({"all": true})).unwrap();
    assert_eq!(pages(&s), ["2", "3", "4"]);
}
