//! Drawings under the mouse: lines by their ends, guides, dropping on another page, text boxes in
//! groups and the shapes of a drawing canvas, with real mouse events and the whole window drawn.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use crate::WordApp;
use crate::objects::*;
use crate::table_border_tests::{H, button, screen, steps};
use doc4me_doc::para::{InlineObject, OBJ, ShapeKind, Wrap};
use doc4me_doc::{Document, PartKind, Pos, StoryRef};
use doc4me_layout::hit::ObjectHit;
use egui::Pos2;
use serde_json::json;

fn window(app: WordApp) -> H {
    window_stepping(app, 0.25)
}

/// The same, each step `dt` seconds apart (short enough for a double-click: 1/60).
fn window_stepping(app: WordApp, dt: f32) -> H {
    let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(1440.0, 900.0)).with_step_dt(dt).build_ui_state(
        |ui, app: &mut WordApp| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        app,
    );
    steps(&mut h, 6);
    h
}

/// A selected level line, pressed in its middle and dragged, moves and stays level: its
/// middle is its body, not a resize handle (a level line's top and bottom edge handles sit on
/// it there, and grabbing one gave it a height, so it came out slanted).
#[test]
fn a_level_line_dragged_by_its_middle_moves_and_stays_level() {
    for flip_v in [false, true] {
        let (mut app, hit) = app_with(floating_line(300.0, 0.0, flip_v));
        app.run("view.commentsPane", json!({"value": false})).unwrap();
        app.run("select.range", json!({"anchor": hit.pos(), "focus": Pos { off: hit.off + OBJ.len_utf8(), ..hit.pos() }})).unwrap();
        let mut h: H = window(app);
        let r = h.state_mut().session.layout().object(&Pos::body(0, 0), 0).unwrap().rect;
        let at = |h: &mut H, x: f32, y: f32| crate::canvas::page_to_screen(h.state_mut(), 0, x, y).unwrap();
        let start = at(&mut h, r.x + r.w / 2.0, r.y);
        // Along the page and a little down, as a hand drags.
        let end = start + egui::vec2(60.0, 3.0);
        h.event(egui::Event::PointerMoved(start));
        button(&h, start, true);
        h.step();
        for k in 1..=4 {
            h.event(egui::Event::PointerMoved(start + (end - start) * (k as f32 / 4.0)));
            h.step();
        }
        assert!(h.state().canvas.obj_drag.as_ref().is_some(), "flip_v {flip_v}: the middle moves it");
        button(&h, end, false);
        steps(&mut h, 3);
        let n = h.state_mut().session.layout().object(&Pos::body(0, 0), 0).unwrap().rect;
        assert!(n.h.abs() < 0.01 && (n.w - r.w).abs() < 0.01, "flip_v {flip_v}: still a level line as long: {r:?} -> {n:?}");
        assert!(n.x > r.x + 10.0, "flip_v {flip_v}: moved along: {r:?} -> {n:?}");
        // Its end is a handle: dragged down, that end goes there and the other stays.
        let right = at(&mut h, n.right(), n.y);
        let down = right + egui::vec2(0.0, 40.0);
        h.event(egui::Event::PointerMoved(right));
        button(&h, right, true);
        h.step();
        for k in 1..=4 {
            h.event(egui::Event::PointerMoved(right + (down - right) * (k as f32 / 4.0)));
            h.step();
        }
        button(&h, down, false);
        steps(&mut h, 3);
        let e = h.state_mut().session.layout().object(&Pos::body(0, 0), 0).unwrap().rect;
        // Screen points per page point.
        let scale = (at(&mut h, n.x + 100.0, n.y).x - at(&mut h, n.x, n.y).x) / 100.0;
        assert!((e.x - n.x).abs() < 0.5 && (e.y - n.y).abs() < 0.5, "flip_v {flip_v}: the left end stays: {n:?} -> {e:?}");
        assert!(
            (e.right() - n.right()).abs() < 0.5 && (e.bottom() - (n.y + 40.0 / scale)).abs() < 0.5,
            "flip_v {flip_v}: the right end follows: {e:?}"
        );
    }
}

/// Alignment guides: dragging a floating shape to within a few points of the page's centre
/// snaps its centre exactly onto it and shows the guide while dragging; the drop lands there,
/// and the guides go. Holding Alt drags freely.
#[test]
fn dragging_a_shape_snaps_to_the_page_centre_unless_alt() {
    use egui::{Event, Modifiers, PointerButton};
    let mut a = WordApp::new(doc4me_engine::Session::new(Document::new()), crate::Services::default());
    a.run("view.commentsPane", json!({"value": false})).unwrap();
    a.run("insert.shape", json!({"kind": "rectangle", "width": 100, "height": 50})).unwrap();
    a.run("arrange.bounds", json!({"page": 0, "x": 100, "y": 250})).unwrap();
    let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(1440.0, 900.0)).with_step_dt(1.0 / 60.0).build_ui_state(
        |ui, app: &mut WordApp| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        a,
    );
    for _ in 0..6 {
        h.step();
    }
    let page = h.state_mut().session.layout().pages.first().map(|p| p.w - p.markup).unwrap();
    let centre = page / 2.0;
    let shape = |h: &mut egui_kittest::Harness<'_, WordApp>| h.state_mut().session.layout().object(&Pos::body(0, 0), 0).unwrap().rect;
    let button = |at: Pos2, pressed: bool| Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Default::default() };
    // Press on the shape's centre and drag it so its centre ends 1.5 pt right of the page's.
    let drag = |h: &mut egui_kittest::Harness<'_, WordApp>, alt: bool| {
        let r = shape(h);
        let (cx, cy) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
        let from = crate::canvas::page_to_screen(h.state_mut(), 0, cx, cy).unwrap();
        let to = crate::canvas::page_to_screen(h.state_mut(), 0, centre + 1.5, cy).unwrap();
        h.event(Event::ModifiersChanged(if alt { Modifiers::ALT } else { Modifiers::default() }));
        h.event(Event::PointerMoved(from));
        h.event(button(from, true));
        h.step();
        // Out past the drag threshold, then to the target.
        for at in [from + egui::vec2(0.0, 40.0), to + egui::vec2(0.0, 40.0), to] {
            h.event(Event::PointerMoved(at));
            h.step();
        }
        assert!(h.state().canvas.obj_drag.as_ref().is_some(), "dragging");
        h.event(button(to, false));
        for _ in 0..3 {
            h.step();
        }
        h.event(Event::ModifiersChanged(Modifiers::default()));
        h.step();
    };
    // The lines shown are the framework's (`SnapSuspend::Alt` and the smart-guide painting); the
    // app's part is where the drop lands.
    drag(&mut h, false);
    assert!(h.state().canvas.obj_drag.as_ref().is_none(), "dropped");
    let r = shape(&mut h);
    assert!((r.x + r.w / 2.0 - centre).abs() < 0.01, "snapped onto the page's centre: {r:?}");
    // Alt: no snapping; it lands where the pointer put it.
    drag(&mut h, true);
    let r = shape(&mut h);
    assert!((r.x + r.w / 2.0 - centre - 1.5).abs() < 0.01, "free with Alt: {r:?}");
}
/// A floating shape dragged from page 1 onto page 2 leaves the view where it is, even
/// though the command that drops it (`arrange.bounds`) is not a view command.
#[test]
fn dropping_a_shape_on_another_page_keeps_the_view_where_it_is() {
    use egui::{Event, PointerButton};
    let mut a = WordApp::new(doc4me_engine::Session::new(Document::new()), crate::Services::default());
    a.run("view.commentsPane", json!({"value": false})).unwrap();
    a.run("insert.shape", json!({"kind": "rectangle", "width": 100, "height": 50})).unwrap();
    a.run("arrange.bounds", json!({"page": 0, "x": 100, "y": 250})).unwrap();
    let end = Pos::body(0, doc4me_doc::para::OBJ.len_utf8());
    a.run("caret.set", json!({"pos": end})).unwrap();
    a.run("text.insert", json!({"text": "one"})).unwrap();
    a.run("text.newParagraph", json!({})).unwrap();
    a.run("para.pageBreakBefore", json!({})).unwrap();
    a.run("text.insert", json!({"text": "two"})).unwrap();
    a.run("view.zoom", json!({"value": 30})).unwrap();
    a.run("select.range", json!({"anchor": Pos::body(0, 0), "focus": end})).unwrap();
    let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(1440.0, 900.0)).with_step_dt(1.0 / 60.0).build_ui_state(
        |ui, app: &mut WordApp| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        a,
    );
    for _ in 0..6 {
        h.step();
    }
    let r = h.state_mut().session.layout().object(&Pos::body(0, 0), 0).unwrap().rect;
    let from = crate::canvas::page_to_screen(h.state_mut(), 0, r.x + r.w / 2.0, r.y + r.h / 2.0).unwrap();
    let to = crate::canvas::page_to_screen(h.state_mut(), 1, 200.0, 300.0).unwrap();
    let button = |at: Pos2, pressed: bool| Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Default::default() };
    h.event(Event::PointerMoved(from));
    h.event(button(from, true));
    h.step();
    for k in 1..=4 {
        h.event(Event::PointerMoved(from + (to - from) * (k as f32 / 4.0)));
        h.step();
    }
    h.state_mut().canvas.scroll_to_caret = false;
    h.event(button(to, false));
    h.step();
    h.step();
    let landed = h.state_mut().session.layout().object_at(1, 200.0, 300.0, 0.0).is_some();
    assert!(landed, "the shape landed on page 2");
    assert!(!h.state().canvas.scroll_to_caret, "the drop scrolled to the caret");
}

/// Pressing Alt in the middle of a drag stops the snapping, and letting it go again doesn't
/// turn keytips on (the Alt was part of the drag, not a tap).
#[test]
fn alt_pressed_during_a_drag_unsnaps_and_keeps_keytips_off() {
    use egui::{Event, Modifiers, PointerButton};
    let mut a = WordApp::new(doc4me_engine::Session::new(Document::new()), crate::Services::default());
    a.run("view.commentsPane", json!({"value": false})).unwrap();
    a.run("insert.shape", json!({"kind": "rectangle", "width": 100, "height": 50})).unwrap();
    a.run("arrange.bounds", json!({"page": 0, "x": 100, "y": 250})).unwrap();
    let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(1440.0, 900.0)).with_step_dt(1.0 / 60.0).build_ui_state(
        |ui, app: &mut WordApp| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        a,
    );
    for _ in 0..6 {
        h.step();
    }
    let centre = h.state_mut().session.layout().pages.first().map(|p| (p.w - p.markup) / 2.0).unwrap();
    let r = h.state_mut().session.layout().object(&Pos::body(0, 0), 0).unwrap().rect;
    let cy = r.y + r.h / 2.0;
    let from = crate::canvas::page_to_screen(h.state_mut(), 0, r.x + r.w / 2.0, cy).unwrap();
    let to = crate::canvas::page_to_screen(h.state_mut(), 0, centre + 1.5, cy).unwrap();
    let button = |at: Pos2, pressed: bool| Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Default::default() };
    h.event(Event::PointerMoved(from));
    h.event(button(from, true));
    h.step();
    for at in [from + egui::vec2(0.0, 40.0), to] {
        h.event(Event::PointerMoved(at));
        h.step();
    }
    assert!(h.state().canvas.obj_drag.as_ref().is_some(), "dragging");
    // Alt down mid-drag, as a key and a modifier change (backends send both).
    let alt_key = |pressed: bool, modifiers: Modifiers| Event::Key { key: egui::Key::AltLeft, physical_key: None, pressed, repeat: false, modifiers };
    h.event(alt_key(true, Modifiers::ALT));
    h.event(Event::ModifiersChanged(Modifiers::ALT));
    h.event(Event::PointerMoved(to + egui::vec2(0.0, 1.0)));
    h.step();
    assert!(h.state().canvas.obj_drag.as_ref().is_some(), "still dragging");
    // Alt up, then the release.
    h.event(alt_key(false, Modifiers::default()));
    h.event(Event::ModifiersChanged(Modifiers::default()));
    h.event(button(to, false));
    for _ in 0..3 {
        h.step();
    }
    assert!(h.state().canvas.obj_drag.as_ref().is_none());
    let landed = h.state_mut().session.layout().object(&Pos::body(0, 0), 0).unwrap().rect;
    assert!((landed.x + landed.w / 2.0 - centre - 1.5).abs() < 0.01, "free with Alt: {landed:?}");
    assert!(!(h.state().ui.keytips != crate::keytips::Phase::Off), "Alt during a drag isn't a keytip tap");
}

/// A click, or a double-click, in the text of a text box inside a group puts the caret
/// there, and typing edits that text; the group stays. Before, the click selected the whole
/// group and typing replaced it.
#[test]
fn typing_after_a_click_in_a_grouped_text_box_edits_its_text() {
    use egui::{Event, PointerButton};
    for clicks in [1, 2] {
        let mut d = Document::new();
        let id =
            d.add_part(doc4me_doc::PartKind::TextBox, vec![doc4me_doc::para_block(doc4me_doc::Paragraph::with_text("Card", Default::default()))]);
        let shape = |kind, h, story| InlineObject::Shape {
            kind,
            w: 200.0,
            h,
            fill: None,
            stroke: None,
            stroke_width: 1.0,
            float: Default::default(),
            story,
            freeform: None,
            effects: Default::default(),
            extra: Default::default(),
        };
        let float = doc4me_doc::para::Float {
            wrap: doc4me_doc::para::Wrap::InFrontOfText,
            h_rel: doc4me_doc::para::Anchor::Page,
            v_rel: doc4me_doc::para::Anchor::Page,
            x: 150.0,
            y: 200.0,
            ..Default::default()
        };
        let group = InlineObject::Group {
            w: 200.0,
            h: 100.0,
            float,
            ch_w: 200.0,
            ch_h: 100.0,
            children: vec![
                doc4me_doc::para::GroupChild { x: 0.0, y: 0.0, obj: shape(ShapeKind::Rectangle, 30.0, None) },
                doc4me_doc::para::GroupChild { x: 0.0, y: 40.0, obj: shape(ShapeKind::TextBox, 60.0, Some(id)) },
            ],
            canvas: None,
        };
        d.insert_object(&Pos::body(0, 0), group, &Default::default()).unwrap();
        let mut a = WordApp::new(doc4me_engine::Session::new(d), crate::Services::default());
        a.run("view.commentsPane", json!({"value": false})).unwrap();
        let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(1440.0, 900.0)).with_step_dt(1.0 / 60.0).build_ui_state(
            |ui, app: &mut WordApp| {
                let ctx = ui.ctx().clone();
                app.logic(&ctx);
                app.ui(ui);
            },
            a,
        );
        for _ in 0..6 {
            h.step();
        }
        // In the box's text, right of "Card" (the box starts 40 pt into the group).
        let at = crate::canvas::page_to_screen(h.state_mut(), 0, 150.0 + 120.0, 200.0 + 52.0).unwrap();
        h.event(Event::PointerMoved(at));
        h.step();
        println!("BEFORE mem {:?} at {at:?}", h.ctx.memory(|m| m.focused()));
        for _ in 0..clicks {
            h.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: true, modifiers: Default::default() });
            h.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: false, modifiers: Default::default() });
        }
        for _ in 0..3 {
            h.step();
        }
        h.event(Event::Text("!".into()));
        for _ in 0..3 {
            h.step();
        }
        let doc = &h.state().session.doc;
        let text: String = doc.parts.get(&id).unwrap().blocks.iter().filter_map(|b| b.as_para()).map(|p| p.text.clone()).collect();
        assert!(text.contains('!'), "{clicks} click(s): typed into the box: {text:?}");
        assert!(
            matches!(doc.body.first().and_then(|b| b.as_para()).and_then(|p| p.objects.first()), Some(InlineObject::Group { .. })),
            "{clicks} click(s): the group is still there"
        );
    }
}

/// Inside a Drawing Canvas the mouse works on the members, as in Word. A click on a
/// shape picks that shape (the canvas stays the selection in the text) and shows its frame;
/// dragging it moves it inside the canvas; a click in a text box member's text puts the
/// caret there. Before, the canvas took every click, as one static object.
#[test]
fn clicking_and_dragging_inside_a_canvas_works_on_its_members() {
    use doc4me_engine::cmd::canvas::selected_member;
    use egui::{Event, PointerButton};
    let mut a = WordApp::new(doc4me_engine::Session::new(Document::new()), crate::Services::default());
    a.run("view.commentsPane", json!({"value": false})).unwrap();
    a.run("insert.canvas", json!({"width": 400, "height": 300})).unwrap();
    a.run("insert.shape", json!({"kind": "rectangle", "width": 100, "height": 40})).unwrap();
    a.run("canvas.member", json!({"index": 0, "x": 40, "y": 30})).unwrap();
    a.run("insert.textBox", json!({"text": "Label"})).unwrap();
    a.run("select.objects", json!({"index": 0})).unwrap();
    a.run("canvas.member", json!({"index": 1, "x": 200, "y": 100, "width": 150, "height": 80})).unwrap();
    let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(1440.0, 900.0)).with_step_dt(1.0 / 60.0).build_ui_state(
        |ui, app: &mut WordApp| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        a,
    );
    for _ in 0..6 {
        h.step();
    }
    let frame = h.state_mut().session.layout().object(&Pos::body(0, 0), 0).expect("the canvas is laid out").rect;
    let at = |h: &mut egui_kittest::Harness<'_, WordApp>, x: f32, y: f32| {
        crate::canvas::page_to_screen(h.state_mut(), 0, frame.x + x, frame.y + y).unwrap()
    };
    let button = |at: Pos2, pressed: bool| Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Default::default() };
    let members =
        |h: &egui_kittest::Harness<'_, WordApp>| match h.state().session.doc.body.first().and_then(|b| b.as_para()).and_then(|p| p.objects.first()) {
            Some(InlineObject::Group { children, .. }) => children.iter().map(|c| (c.x, c.y)).collect::<Vec<_>>(),
            o => panic!("{o:?}"),
        };

    // A click on the rectangle picks it.
    let on_rect = at(&mut h, 90.0, 50.0);
    h.event(Event::PointerMoved(on_rect));
    h.event(button(on_rect, true));
    h.step();
    h.event(button(on_rect, false));
    for _ in 0..3 {
        h.step();
    }
    assert_eq!(selected_member(&h.state().session).map(|(_, i, _)| i), Some(0), "the rectangle is picked, not the whole canvas");
    let shown = {
        let app = h.state_mut();
        let layout = app.session.layout();
        active(app, &layout).map(|(o, _)| (o.member, o.rect))
    };
    assert_eq!(shown, Some((Some(0), doc4me_geom::Rect::new(frame.x + 40.0, frame.y + 30.0, 100.0, 40.0))), "its frame is the one shown");

    // Dragged 50 pt right and 20 pt down, it moves inside the canvas; the canvas stays put.
    let to = at(&mut h, 140.0, 70.0);
    h.event(Event::PointerMoved(on_rect));
    h.event(button(on_rect, true));
    h.step();
    for p in [on_rect + egui::vec2(0.0, 30.0), to + egui::vec2(0.0, 30.0), to] {
        h.event(Event::PointerMoved(p));
        h.step();
    }
    h.event(button(to, false));
    for _ in 0..3 {
        h.step();
    }
    let moved = members(&h);
    let near = |(x, y): (f32, f32), (ex, ey): (f32, f32)| (x - ex).abs() < 0.01 && (y - ey).abs() < 0.01;
    assert!(near(moved[0], (90.0, 50.0)) && near(moved[1], (200.0, 100.0)), "{moved:?}");
    assert_eq!(h.state_mut().session.layout().object(&Pos::body(0, 0), 0).map(|o| o.rect), Some(frame));

    // A click in the text box's text puts the caret in it.
    let in_box = at(&mut h, 275.0, 140.0);
    h.event(Event::PointerMoved(in_box));
    h.event(button(in_box, true));
    h.step();
    h.event(button(in_box, false));
    for _ in 0..3 {
        h.step();
    }
    let story = h.state().session.sel.focus.story;
    let is_box = matches!(story, StoryRef::Part(id) if h.state().session.doc.parts.get(&id).is_some_and(|p| p.kind == PartKind::TextBox));
    assert!(is_box, "the caret is in the text box's text: {story:?}");
}

#[test]
fn charts_get_no_handles_or_drag_but_shapes_do() {
    let chart =
        InlineObject::Graphic { w: 200.0, h: 100.0, alt: String::new(), float: Default::default(), graphic: std::sync::Arc::new(Default::default()) };
    let (app, hit) = app_with(chart);
    assert!(fixed(&app, &hit));
    let shape = InlineObject::Shape {
        kind: ShapeKind::Rectangle,
        w: 50.0,
        h: 50.0,
        fill: None,
        stroke: None,
        stroke_width: 1.0,
        float: Default::default(),
        story: None,
        freeform: None,
        effects: Default::default(),
        extra: Default::default(),
    };
    let (app, hit) = app_with(shape);
    assert!(!fixed(&app, &hit));
}

/// End handles go only to the lines and connectors `shape.connect` moves: floating ones in the
/// body text. One In Line with Text keeps its frame's handles, so it can still be resized on the
/// page.
#[test]
fn only_floating_lines_and_connectors_take_end_handles() {
    for kind in [ShapeKind::Line, ShapeKind::StraightConnector] {
        for (wrap, ends) in [(Wrap::InFrontOfText, true), (Wrap::Inline, false)] {
            let mut obj = floating_line(200.0, 40.0, false);
            if let InlineObject::Shape { kind: k, float, .. } = &mut obj {
                (*k, float.wrap) = (kind, wrap);
            }
            let (mut app, hit) = app_with(obj);
            app.run("select.range", json!({"anchor": hit.pos(), "focus": Pos { off: hit.off + OBJ.len_utf8(), ..hit.pos() }})).unwrap();
            let layout = app.session.layout();
            assert_eq!(connector_ends(&app, &layout).is_some(), ends, "{kind:?} {wrap:?}");
        }
    }
}

/// A floating line `w` wide and `h` tall (0: level, as Word files often store a rule).
fn floating_line(w: f32, h: f32, flip_v: bool) -> InlineObject {
    InlineObject::Shape {
        kind: ShapeKind::Line,
        w,
        h,
        fill: None,
        stroke: Some(doc4me_doc::Rgb(0, 0, 0)),
        stroke_width: 0.75,
        float: doc4me_doc::para::Float { wrap: Wrap::InFrontOfText, x: 60.0, y: 120.0, flip_v, ..Default::default() },
        story: None,
        freeform: None,
        effects: Default::default(),
        extra: Default::default(),
    }
}

/// An app whose first paragraph holds `obj`, and where it's laid out.
fn app_with(obj: InlineObject) -> (WordApp, ObjectHit) {
    let mut app = WordApp::new(doc4me_engine::Session::new(Document::new()), crate::Services::default());
    app.session.doc.insert_object(&Pos::body(0, 0), obj, &Default::default()).unwrap();
    let hit = app.session.layout().object(&Pos::body(0, 0), 0).expect("laid out");
    (app, hit)
}

fn blank() -> WordApp {
    let mut a = WordApp::new(doc4me_engine::Session::new(Document::new()), crate::Services::default());
    a.run("view.commentsPane", json!({"value": false})).unwrap();
    a
}

/// Where the text box laid out on the first page is.
fn box_on_page(h: &mut H) -> doc4me_geom::Rect {
    let layout = h.state_mut().session.layout();
    let boxed = |it: &doc4me_layout::Placed| match it {
        doc4me_layout::Placed::Object { text_box: Some(_), rect, .. } => Some(*rect),
        _ => None,
    };
    layout.pages[0].items.iter().find_map(boxed).unwrap()
}

/// The first click in a text box opens the pane with its formatting. The page moves over for it, so
/// that waits until a double-click can't still be going on, and the page keeps the keyboard.
#[test]
fn a_click_in_a_text_box_keeps_the_keyboard_on_the_page_while_its_pane_opens() {
    let mut a = blank();
    a.run("text.insert", json!({"text": "Body"})).unwrap();
    a.run("insert.textBox", json!({"text": "Card"})).unwrap();
    a.run("caret.set", json!({"pos": Pos::body(0, 0)})).unwrap();
    let mut h = window_stepping(a, 1.0 / 60.0);
    steps(&mut h, 40);
    let r = box_on_page(&mut h);
    let at = screen(&mut h, r.x + r.w / 2.0, r.y + r.h / 2.0);
    h.event(egui::Event::PointerMoved(at));
    h.step();
    button(&h, at, true);
    h.step();
    button(&h, at, false);
    h.step();
    assert!(matches!(h.state().session.sel.focus.story, StoryRef::Part(_)), "the caret is in the box");
    assert_eq!(screen(&mut h, r.x + r.w / 2.0, r.y + r.h / 2.0), at, "nothing moved under the pointer yet");
    steps(&mut h, 60);
    assert_ne!(screen(&mut h, r.x + r.w / 2.0, r.y + r.h / 2.0), at, "the pane opened beside the page");
    assert!(!h.state().canvas.drag_selecting());
    h.event(egui::Event::Text("!".into()));
    steps(&mut h, 2);
    let doc = &h.state().session.doc;
    let text: String = doc.parts.values().flat_map(|p| p.blocks.iter().filter_map(|b| b.as_para())).map(|p| p.text.clone()).collect();
    assert_eq!(text, "Card!");
}

/// Shape Format shows for a shape, a group and a drawing canvas, and while the caret is in a text
/// box, one inside a canvas too; its commands then format that box.
#[test]
fn shape_format_shows_while_a_text_boxs_text_is_edited() {
    use crate::ribbon::contextual_tabs;
    let shown = |a: &WordApp| contextual_tabs(&a.session).contains(&"Shape Format");
    let mut a = blank();
    a.run("text.insert", json!({"text": "Body"})).unwrap();
    assert!(!shown(&a));
    a.run("insert.textBox", json!({"text": "Card"})).unwrap();
    let id = a.session.doc.parts.iter().find(|(_, p)| p.kind == PartKind::TextBox).map(|(id, _)| *id).unwrap();
    a.run("caret.set", json!({"pos": {"story": {"part": id}, "path": [0], "off": 1}})).unwrap();
    assert!(shown(&a), "with the caret in the box");
    a.run("shape.fill", json!({"color": "#00FF00"})).unwrap();
    let fill = |a: &WordApp| match doc4me_engine::cmd::objects::selected_or_text_box(&a.session) {
        Some((_, InlineObject::Shape { fill, .. })) => fill,
        _ => None,
    };
    assert_eq!(fill(&a), Some(doc4me_doc::props::Rgb(0, 255, 0)));
    a.run("caret.set", json!({"pos": Pos::body(0, 0)})).unwrap();
    assert!(!shown(&a), "back in the text");

    let mut a = blank();
    a.run("insert.canvas", json!({"width": 400, "height": 300})).unwrap();
    assert!(shown(&a), "a drawing canvas");
    a.run("insert.textBox", json!({"text": "Label"})).unwrap();
    assert!(a.session.sel.is_collapsed() && shown(&a), "the caret in a canvas's text box");
}

/// Crop on a picture inside a drawing canvas: its handles are at the picture, not the canvas, and a
/// drag of one crops the picture.
#[test]
fn a_canvas_picture_is_cropped_by_its_own_handles() {
    let mut a = blank();
    a.run("insert.canvas", json!({"width": 400, "height": 300})).unwrap();
    let img = image::RgbaImage::from_pixel(80, 60, image::Rgba([200, 30, 30, 255]));
    let mut png = Vec::new();
    image::DynamicImage::ImageRgba8(img).write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
    a.run("insert.picture", json!({"data": doc4me_engine::cmd::insert::base64_encode(&png)})).unwrap();
    a.run("canvas.member", json!({"index": 0, "x": 100, "y": 80, "width": 160, "height": 120})).unwrap();
    a.run("select.member", json!({"index": 0})).unwrap();
    a.run("ui.crop", json!({})).unwrap();
    let mut h = window(a);
    let layout = h.state_mut().session.layout();
    let hit = active(h.state(), &layout).unwrap().0;
    assert_eq!(hit.member, Some(0));
    let start = screen(&mut h, hit.rect.x, hit.rect.y + hit.rect.h / 2.0);
    let end = screen(&mut h, hit.rect.x + 40.0, hit.rect.y + hit.rect.h / 2.0);
    let depth = h.state().session.undo_depth();
    h.event(egui::Event::PointerMoved(start));
    h.step();
    button(&h, start, true);
    h.step();
    h.event(egui::Event::PointerMoved(end));
    steps(&mut h, 2);
    button(&h, end, false);
    steps(&mut h, 2);
    let (_, index, picture) = doc4me_engine::cmd::canvas::selected_member(&h.state().session).unwrap();
    let InlineObject::Image { crop, w, .. } = picture else { panic!("{picture:?}") };
    assert_eq!(index, 0);
    assert!((crop[0] - 0.25).abs() < 0.02 && crop[1..] == [0.0; 3], "a quarter off its left: {crop:?}");
    assert!((w - 120.0).abs() < 2.0, "{w}");
    assert_eq!(h.state().session.undo_depth(), depth + 1);
}
