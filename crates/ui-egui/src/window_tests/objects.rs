use super::*;
use crate::WordApp;
use crate::window_rig::BuildApp as _;
use doc4me_doc::Document;
use doc4me_doc::Pos;
use egui::Pos2;
use serde_json::json;

/// Ctrl+Shift drags the selected object into an aligned copy, without changing
/// the original or clipboard, and the whole drop is one undo step.
#[test]
fn ctrl_shift_drag_copies_along_the_dominant_axis() {
    use egui::{Event, Modifiers, PointerButton};
    for (dx, dy, want_x, want_y) in [(150.0, 35.0, 350.0, 300.0), (25.0, 120.0, 200.0, 420.0)] {
        let mut app = WordApp::new(doc4me_engine::Session::new(Document::new()), crate::Services::default());
        app.run("view.commentsPane", json!({"value": false})).unwrap();
        app.run("insert.shape", json!({"kind": "rectangle", "width": 100, "height": 60})).unwrap();
        app.run("arrange.bounds", json!({"page": 0, "x": 200, "y": 300})).unwrap();
        app.session.clipboard_text = "untouched clipboard".into();
        let before = app.session.doc.clone();
        let mut h = crate::window_rig::builder().with_size(egui::vec2(1440.0, 1100.0)).build_app(app);
        h.run_steps(6);
        let from = crate::canvas::page_to_screen(h.state_mut(), 0, 250.0, 330.0).unwrap();
        let to = crate::canvas::page_to_screen(h.state_mut(), 0, 250.0 + dx, 330.0 + dy).unwrap();
        let mods = Modifiers { shift: true, ..Modifiers::COMMAND };
        h.event(Event::ModifiersChanged(mods));
        h.event(Event::PointerMoved(from));
        h.event(Event::PointerButton { pos: from, button: PointerButton::Primary, pressed: true, modifiers: mods });
        h.run_steps(1);
        for k in 1..=4 {
            h.event(Event::PointerMoved(from + (to - from) * (k as f32 / 4.0)));
            h.run_steps(1);
        }
        assert!(h.state().canvas.obj_drag.is_some(), "Ctrl+Shift starts a copy drag");
        h.event(Event::PointerButton { pos: to, button: PointerButton::Primary, pressed: false, modifiers: mods });
        h.run_steps(3);
        h.event(Event::ModifiersChanged(Modifiers::NONE));
        h.run_steps(1);
        assert!(h.state().canvas.obj_drag.is_none());
        assert_eq!(h.state().session.clipboard_text, "untouched clipboard");
        let (pos, _) = selected(h.state()).expect("the duplicate is selected");
        let layout = h.state_mut().session.layout();
        let copy = layout.object(&pos, 0).unwrap();
        assert!((copy.rect.x - want_x).abs() < 0.01 && (copy.rect.y - want_y).abs() < 0.01, "aligned drop: {:?}", copy.rect);
        assert!(layout.find_object(0, |o| (o.rect.x - 200.0).abs() < 0.01 && (o.rect.y - 300.0).abs() < 0.01).is_some());
        let after = h.state().session.doc.clone();
        assert_ne!(after, before);
        h.state_mut().run("edit.undo", json!({})).unwrap();
        assert_eq!(h.state().session.doc, before);
        h.state_mut().run("edit.redo", json!({})).unwrap();
        assert_eq!(h.state().session.doc, after);
    }
}

/// Guides can snap an aligned copy along its free axis, and live Shift changes or Escape
/// do not leave a stale constraint or commit a cancelled copy.
#[test]
fn ctrl_shift_drag_keeps_its_axis_with_guides_and_live_modifiers() {
    use egui::{Event, Modifiers, PointerButton};
    let mut app = WordApp::new(doc4me_engine::Session::new(Document::new()), Default::default());
    app.run("view.commentsPane", json!({"value": false})).unwrap();
    app.run("insert.shape", json!({"kind": "rectangle", "width": 100, "height": 60})).unwrap();
    app.run("arrange.bounds", json!({"page": 0, "x": 100, "y": 250})).unwrap();
    app.run("caret.docEnd", json!({})).unwrap();
    app.run("insert.shape", json!({"kind": "rectangle", "width": 60, "height": 60})).unwrap();
    app.run("arrange.bounds", json!({"page": 0, "x": 450, "y": 252})).unwrap();
    app.run("select.range", json!({"anchor": Pos::body(0, 0), "focus": Pos::body(0, 3)})).unwrap();
    let before = app.session.doc.clone();
    let depth = app.session.undo_depth();
    let mut h = rotation_window(app);
    let centre = h.state_mut().session.layout().pages[0].w / 2.0;
    let from = crate::canvas::page_to_screen(h.state_mut(), 0, 150.0, 280.0).unwrap();
    let to = crate::canvas::page_to_screen(h.state_mut(), 0, centre + 1.5, 315.0).unwrap();
    let mods = Modifiers { shift: true, ..Modifiers::COMMAND };
    // One drag of the first object, released with `release` held, or cancelled with Escape first.
    // The lines the gesture shows are the framework's (snapping and its axis lock are asserted
    // on where the copy lands).
    let drag = |h: &mut crate::table_border_tests::H, release: Modifiers, cancel: bool, flicker: bool| {
        h.state_mut().run("select.range", json!({"anchor": Pos::body(0, 0), "focus": Pos::body(0, 3)})).unwrap();
        h.event(Event::ModifiersChanged(mods));
        h.event(Event::PointerMoved(from));
        h.event(Event::PointerButton { pos: from, button: PointerButton::Primary, pressed: true, modifiers: mods });
        h.run_steps(1);
        for k in 1..=4 {
            h.event(Event::PointerMoved(from + (to - from) * (k as f32 / 4.0)));
            h.run_steps(1);
        }
        assert!(h.state().canvas.obj_drag.is_some(), "Ctrl+Shift starts a copy drag");
        if flicker {
            // Shift up and down again before the release.
            h.event(Event::ModifiersChanged(Modifiers::COMMAND));
            h.run_steps(1);
            h.event(Event::ModifiersChanged(mods));
            h.run_steps(1);
        }
        if cancel {
            // The framework reads Escape with Ctrl/Cmd held as a chord, not as Escape: the modifiers go up first
            // (the pointer stays down), as a person lets go of them to reach for the key.
            h.event(Event::ModifiersChanged(Modifiers::NONE));
            h.event(Event::Key { key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE });
            h.run_steps(1);
            assert!(h.state().canvas.obj_drag.is_none(), "Escape ends the drag");
        }
        h.event(Event::ModifiersChanged(release));
        h.run_steps(1);
        h.event(Event::PointerButton { pos: to, button: PointerButton::Primary, pressed: false, modifiers: release });
        h.run_steps(3);
        h.event(Event::ModifiersChanged(Modifiers::NONE));
        h.run_steps(1);
    };
    let copy_rect = |h: &mut crate::table_border_tests::H| {
        let (pos, _) = selected(h.state()).expect("the copy is selected");
        h.state_mut().session.layout().object(&pos, 0).unwrap().rect
    };
    drag(&mut h, mods, false, false);
    let r = copy_rect(&mut h);
    assert!((r.x + 50.0 - centre).abs() < 0.01, "the free axis still snaps: {r:?}");
    assert!((r.y - 250.0).abs() < 0.01, "the nearby object's y guide must not move the copy: {r:?}");
    h.state_mut().run("edit.undo", json!({})).unwrap();
    assert_eq!(h.state().session.doc, before);
    // Shift up before the release frees the axis.
    drag(&mut h, Modifiers::COMMAND, false, false);
    let r = copy_rect(&mut h);
    assert!((r.y - 250.0).abs() > 10.0, "Shift up releases the axis: {r:?}");
    h.state_mut().run("edit.undo", json!({})).unwrap();
    assert_eq!(h.state().session.doc, before);
    // Shift up and down again restores the axis lock.
    drag(&mut h, mods, false, true);
    let r = copy_rect(&mut h);
    assert!((r.y - 250.0).abs() < 0.01, "Shift down restores the axis: {r:?}");
    h.state_mut().run("edit.undo", json!({})).unwrap();
    assert_eq!(h.state().session.doc, before);
    // Escape commits nothing.
    drag(&mut h, mods, true, false);
    assert_eq!(h.state().session.doc, before);
    assert_eq!(h.state().session.undo_depth(), depth);
}

/// Ctrl+Shift on another object still adds it to the selection, as do Shift and Ctrl.
#[test]
fn copy_axis_modifiers_keep_additive_object_clicks() {
    use egui::{Event, Modifiers, PointerButton};
    for mods in [Modifiers::SHIFT, Modifiers::COMMAND, Modifiers { shift: true, ..Modifiers::COMMAND }] {
        let mut app = WordApp::new(doc4me_engine::Session::new(Document::new()), Default::default());
        app.run("view.commentsPane", json!({"value": false})).unwrap();
        for x in [100, 350] {
            app.run("caret.docEnd", json!({})).unwrap();
            app.run("insert.shape", json!({"kind": "rectangle", "width": 100, "height": 60})).unwrap();
            app.run("arrange.bounds", json!({"page": 0, "x": x, "y": 250})).unwrap();
        }
        app.run("select.range", json!({"anchor": Pos::body(0, 0), "focus": Pos::body(0, 3)})).unwrap();
        let before = app.session.doc.clone();
        let depth = app.session.undo_depth();
        let mut h = rotation_window(app);
        let at = crate::canvas::page_to_screen(h.state_mut(), 0, 400.0, 280.0).unwrap();
        h.event(Event::ModifiersChanged(mods));
        h.event(Event::PointerMoved(at));
        h.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: true, modifiers: mods });
        h.run_steps(1);
        h.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: false, modifiers: mods });
        h.run_steps(2);
        assert!(h.state().canvas.obj_drag.is_none());
        assert_eq!(doc4me_engine::cmd::objects::picked_objects(&h.state().session), vec![Pos::body(0, 0), Pos::body(0, 3)]);
        assert_eq!(h.state().session.doc, before);
        assert_eq!(h.state().session.undo_depth(), depth);
        if mods.command && mods.shift {
            h.run_steps(4);
            h.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: true, modifiers: mods });
            h.run_steps(1);
            h.event(Event::PointerMoved(at + egui::vec2(100.0, 20.0)));
            h.run_steps(1);
            assert!(h.state().canvas.obj_drag.is_some(), "a secondary selected object starts an aligned copy");
            h.event(Event::PointerButton { pos: at + egui::vec2(100.0, 20.0), button: PointerButton::Primary, pressed: false, modifiers: mods });
            h.run_steps(2);
            assert_eq!(h.state().session.doc.para_at(&Pos::body(0, 0)).unwrap().objects.len(), 3);
            h.state_mut().run("edit.undo", json!({})).unwrap();
            assert_eq!(h.state().session.doc, before);
        }
    }
}

/// A floating shape dragged onto the next page lands there — the page the preview shows —
/// even dropped at the very top of it, where the anchor is the page's first paragraph. The
/// shape's wrap holds that paragraph on the old page, so once the shape moves the paragraph
/// can slide back and take the shape with it; the drop must re-anchor until it stays.
#[test]
fn a_shape_dragged_onto_the_next_page_is_dropped_there() {
    use egui::{Event, PointerButton};
    let mut a = WordApp::new(doc4me_engine::Session::new(Document::new()), crate::Services::default());
    a.run("view.commentsPane", json!({"value": false})).unwrap();
    for i in 0..40 {
        if i > 0 {
            a.run("text.newParagraph", json!({})).unwrap();
        }
        a.run("text.insert", json!({"text": format!("Paragraph {i} has words enough to run over two or three lines of the page.")})).unwrap();
    }
    a.run("caret.docStart", json!({})).unwrap();
    a.run("insert.shape", json!({"kind": "rectangle"})).unwrap();
    a.run("arrange.bounds", json!({"page": 0, "x": 100, "y": 250, "width": 100, "height": 50})).unwrap();
    assert!(a.session.layout().pages.len() > 1, "a second page to drag onto");
    let mut h = crate::window_rig::builder().with_size(egui::vec2(1440.0, 1800.0)).with_step_dt(1.0 / 60.0).build_app(a);
    for _ in 0..6 {
        h.step();
    }
    let shape =
        |h: &mut egui_kittest::Harness<'_, WordApp>| h.state_mut().session.layout().find_object(0, |o| o.text_box.is_none()).expect("a shape");
    let r = shape(&mut h).rect;
    let from = crate::canvas::page_to_screen(h.state_mut(), 0, r.x + r.w / 2.0, r.y + r.h / 2.0).expect("the shape's page is on screen");
    let to = crate::canvas::page_to_screen(h.state_mut(), 1, 150.0, 120.0).expect("the next page is on screen");
    let button = |at: Pos2, pressed: bool| Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Default::default() };
    h.event(Event::PointerMoved(from));
    h.event(button(from, true));
    h.step();
    for at in [from + egui::vec2(0.0, 40.0), to] {
        h.event(Event::PointerMoved(at));
        h.step();
    }
    assert!(h.state().canvas.obj_drag.is_some(), "dragging");

    h.event(button(to, false));
    for _ in 0..3 {
        h.step();
    }
    let o = shape(&mut h);
    assert_eq!(o.page, 1, "dropped on the page under the pointer, not thrown back");
    assert!((o.rect.x - 100.0).abs() < 0.5, "kept its place across: {:?}", o.rect);
}

pub(crate) fn rotation_window(app: WordApp) -> crate::table_border_tests::H {
    let mut h = crate::window_rig::builder().with_size(egui::vec2(1440.0, 900.0)).with_step_dt(0.25).build_app(app);
    for _ in 0..7 {
        h.step();
    }
    h
}

/// Each arrow key that moves the selected object shows its distances from the paper's edges, as a
/// drag does, and they go a moment later.
#[test]
fn an_arrow_key_nudge_shows_the_distances_for_a_moment() {
    fn texts(shape: &egui::Shape, out: &mut String) {
        match shape {
            egui::Shape::Text(t) => out.push_str(t.galley.text()),
            egui::Shape::Vec(v) => v.iter().for_each(|s| texts(s, out)),
            _ => {}
        }
    }
    let mut app = WordApp::new(doc4me_engine::Session::new(Document::new()), crate::Services::default());
    app.run("file.options", json!({"units": "points"})).unwrap();
    app.run("insert.shape", json!({"kind": "rectangle", "width": 100, "height": 60})).unwrap();
    app.run("arrange.bounds", json!({"page": 0, "x": 200, "y": 300})).unwrap();
    app.ui.backstage = false;
    let mut h = crate::window_rig::builder().with_size(egui::vec2(1440.0, 1100.0)).with_step_dt(0.1).build_app(app);
    h.run_steps(6);
    let shown = |h: &egui_kittest::Harness<'_, WordApp>| {
        let mut out = String::new();
        h.output().shapes.iter().for_each(|s| texts(&s.shape, &mut out));
        out.contains("Left: ") && out.contains("Top: 300 pt")
    };
    assert!(!shown(&h));
    h.key_press(egui::Key::ArrowRight);
    h.run_steps(2);
    assert!(shown(&h), "the distances show");
    h.run_steps(20);
    assert!(!shown(&h), "and go");
}
