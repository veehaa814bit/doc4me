//! Crop on the page: the arithmetic of its handles, and the mode with real mouse and key events.

use doc4me_doc::Document;
use doc4me_doc::para::{Float, OBJ};
use serde_json::json;

use super::*;
use crate::table_border_tests::{H, button, screen, steps};

fn handle(x: i8, y: i8) -> Handle {
    Handle { x, y }
}

fn close(a: Cropped, crop: [f32; 4], w: f32, h: f32, dx: f32, dy: f32) {
    let near = |x: f32, y: f32| (x - y).abs() < 1e-3;
    let same = a.crop.iter().zip(crop).all(|(x, y)| near(*x, y)) && near(a.w, w) && near(a.h, h) && near(a.dx, dx) && near(a.dy, dy);
    assert!(same, "{a:?}, not {crop:?} {w}×{h} moved {dx}, {dy}");
}

#[test]
fn each_handle_trims_its_own_sides_and_keeps_the_scale() {
    let none = [0.0; 4];
    close(cropped(200.0, 100.0, none, handle(-1, 0), 50.0, 9.0), [0.25, 0.0, 0.0, 0.0], 150.0, 100.0, 50.0, 0.0);
    close(cropped(200.0, 100.0, none, handle(1, 0), -40.0, 9.0), [0.0, 0.0, 0.2, 0.0], 160.0, 100.0, 0.0, 0.0);
    close(cropped(200.0, 100.0, none, handle(0, 1), 9.0, -10.0), [0.0, 0.0, 0.0, 0.1], 200.0, 90.0, 0.0, 0.0);
    close(cropped(200.0, 100.0, none, handle(-1, -1), 20.0, 10.0), [0.1, 0.1, 0.0, 0.0], 180.0, 90.0, 20.0, 10.0);
    // Already cropped on that side: the next trim adds to it.
    close(cropped(160.0, 100.0, [0.2, 0.0, 0.0, 0.0], handle(-1, 0), 20.0, 0.0), [0.3, 0.0, 0.0, 0.0], 140.0, 100.0, 20.0, 0.0);
}

#[test]
fn a_crop_stops_at_the_sources_edges_and_leaves_a_twentieth() {
    let r = cropped(200.0, 100.0, [0.0; 4], handle(-1, 0), 500.0, 0.0);
    assert!((r.crop[0] - 0.95).abs() < 1e-4 && (r.w - 10.0).abs() < 1e-2, "{r:?}");
    // The other side already takes 0.6 (as a document from Word can): it stays, and this one stops
    // where a twentieth is left.
    let r = cropped(80.0, 100.0, [0.0, 0.0, 0.6, 0.0], handle(-1, 0), 500.0, 0.0);
    assert!((r.crop[0] - 0.35).abs() < 1e-4 && r.crop[2] == 0.6 && (r.w - 10.0).abs() < 1e-2, "{r:?}");
    let crop = [0.1, 0.0, 0.6, 0.0];
    assert_eq!([0, 1, 2, 3].map(|side| most_percent(&crop, side).round()), [35.0, 95.0, 85.0, 95.0]);
    // Out past the source's edge: back to uncropped, no further.
    close(cropped(160.0, 100.0, [0.0, 0.0, 0.2, 0.0], handle(1, 0), 500.0, 0.0), [0.0; 4], 200.0, 100.0, 0.0, 0.0);
}

/// Flipped, the side of the picture under the handle is the other side of its source.
#[test]
fn a_flipped_picture_is_trimmed_at_the_side_under_the_handle() {
    let on = |fh, fv, h, dx, dy| cropped_on_screen(200.0, 100.0, [0.0; 4], fh, fv, h, dx, dy);
    close(on(true, false, handle(-1, 0), 50.0, 0.0), [0.0, 0.0, 0.25, 0.0], 150.0, 100.0, 50.0, 0.0);
    close(on(true, false, handle(1, 0), -40.0, 0.0), [0.2, 0.0, 0.0, 0.0], 160.0, 100.0, 0.0, 0.0);
    close(on(false, true, handle(0, -1), 0.0, 10.0), [0.0, 0.0, 0.0, 0.1], 200.0, 90.0, 0.0, 10.0);
}

#[test]
fn hostile_numbers_leave_the_picture_as_it_was() {
    let crop = [0.1, 0.0, 0.2, 0.0];
    for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        close(cropped(140.0, 100.0, crop, handle(1, 1), bad, bad), crop, 140.0, 100.0, 0.0, 0.0);
    }
    for (w, h) in [(0.0, 100.0), (f32::NAN, 100.0), (-5.0, 100.0)] {
        assert_eq!(cropped(w, h, [0.0; 4], handle(-1, 0), 10.0, 10.0).crop, [0.0; 4]);
    }
    let r = cropped(f32::MAX, f32::MAX, [0.45; 4], handle(-1, -1), 1.0e30, 1.0e30);
    assert!([r.w, r.h, r.dx, r.dy].iter().chain(&r.crop).all(|x| x.is_finite()), "{r:?}");
}

/// The whole window with `n` pictures of 200×100 points in the first paragraph, the first one
/// selected.
fn window(n: usize, rot: f32) -> H {
    let mut a = WordApp::new(doc4me_engine::Session::new(Document::new()), crate::Services::default());
    let png = crate::paste_picture::png_from_rgba(40, 20, [200, 30, 30, 255].repeat(800)).unwrap();
    a.session.doc.media.insert("m".into(), std::sync::Arc::new(png));
    for _ in 0..n {
        let float = Float { rot, ..Default::default() };
        let picture =
            InlineObject::Image { media: "m".into(), w: 200.0, h: 100.0, alt: String::new(), float, crop: [0.0; 4], ole: None, video: None };
        a.session.doc.insert_object(&Pos::body(0, 0), picture, &Default::default()).unwrap();
    }
    a.run("select.range", json!({"anchor": Pos::body(0, 0), "focus": Pos::body(0, OBJ.len_utf8())})).unwrap();
    let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(1440.0, 900.0)).with_step_dt(0.25).build_ui_state(
        |ui, app: &mut WordApp| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        a,
    );
    steps(&mut h, 6);
    h
}

fn cropping(n: usize) -> H {
    let mut h = window(n, 0.0);
    h.state_mut().run("ui.crop", json!({})).unwrap();
    steps(&mut h, 2);
    h
}

fn picture_at(h: &H, n: usize) -> (f32, f32, [f32; 4]) {
    let off = n * OBJ.len_utf8();
    match h.state().session.doc.para_at(&Pos::body(0, off)).and_then(|p| p.object_at(off)) {
        Some(InlineObject::Image { w, h, crop, .. }) => (*w, *h, *crop),
        other => panic!("no picture but {other:?}"),
    }
}

/// Take the first picture's bottom right corner 40 by 20 points in, still holding the button.
fn drag_the_corner(h: &mut H) -> Pos2 {
    let r = h.state_mut().session.layout().object(&Pos::body(0, 0), 0).expect("laid out").rect;
    let from = screen(h, r.right(), r.bottom());
    let to = screen(h, r.right() - 40.0, r.bottom() - 20.0);
    h.event(egui::Event::PointerMoved(from));
    h.step();
    button(h, from, true);
    h.step();
    for i in 1..=4 {
        h.event(egui::Event::PointerMoved(from + (to - from) * (i as f32 / 4.0)));
        h.step();
    }
    to
}

#[test]
fn a_corner_dragged_with_the_mouse_is_one_undo_step() {
    let mut h = cropping(1);
    let depth = h.state().session.undo_depth();
    let to = drag_the_corner(&mut h);
    assert_eq!(picture_at(&h, 0), (200.0, 100.0, [0.0; 4]), "nothing changes while dragging");
    button(&h, to, false);
    steps(&mut h, 3);
    let (w, height, crop) = picture_at(&h, 0);
    assert!((crop[2] - 0.2).abs() < 0.02 && (crop[3] - 0.2).abs() < 0.02 && crop[..2] == [0.0; 2], "{crop:?}");
    assert!((w / (1.0 - crop[2]) - 200.0).abs() < 0.5 && (height / (1.0 - crop[3]) - 100.0).abs() < 0.5, "the scale is kept: {w}×{height}");
    assert_eq!(h.state().session.undo_depth(), depth + 1);
    assert!(active(h.state()).is_some(), "still cropping");
    h.state_mut().run("edit.undo", json!({})).unwrap();
    assert_eq!(picture_at(&h, 0), (200.0, 100.0, [0.0; 4]));
}

/// Another picture selected during a drag (an agent, Undo): the release changes neither.
#[test]
fn a_crop_drag_never_lands_on_another_picture() {
    let mut h = cropping(2);
    let to = drag_the_corner(&mut h);
    let one = OBJ.len_utf8();
    h.state_mut().run("select.range", json!({"anchor": Pos::body(0, one), "focus": Pos::body(0, 2 * one)})).unwrap();
    let depth = h.state().session.undo_depth();
    button(&h, to, false);
    steps(&mut h, 3);
    assert_eq!([picture_at(&h, 0), picture_at(&h, 1)], [(200.0, 100.0, [0.0; 4]); 2]);
    assert_eq!(h.state().session.undo_depth(), depth);
}

/// Escape, Enter, a click elsewhere and Crop itself end the mode and keep the crop.
#[test]
fn leaving_crop_mode_keeps_the_crop() {
    for how in ["Escape", "Enter", "a click beside it", "Crop"] {
        let mut h = cropping(1);
        h.state_mut().run("picture.crop", json!({"left": 0.1, "width": 180.0, "height": 100.0})).unwrap();
        steps(&mut h, 2);
        assert!(active(h.state()).is_some());
        match how {
            "Escape" => h.key_press(egui::Key::Escape),
            "Enter" => h.key_press(egui::Key::Enter),
            "Crop" => drop(h.state_mut().run("ui.crop", json!({})).unwrap()),
            _ => {
                let r = h.state_mut().session.layout().object(&Pos::body(0, 0), 0).unwrap().rect;
                let out = screen(&mut h, r.right() + 150.0, r.bottom() + 150.0);
                h.event(egui::Event::PointerMoved(out));
                h.step();
                button(&h, out, true);
                h.step();
                button(&h, out, false);
            }
        }
        steps(&mut h, 3);
        assert!(active(h.state()).is_none(), "{how}");
        assert_eq!(picture_at(&h, 0).2, [0.1, 0.0, 0.0, 0.0], "{how}");
        assert_eq!(h.state().session.doc.body.len(), 1, "{how} types nothing");
    }
}

#[test]
fn only_an_unturned_selected_picture_is_cropped_on_the_page() {
    let mut turned = window(1, 30.0);
    assert!(turned.state_mut().run("ui.crop", json!({})).is_err());
    let mut h = cropping(1);
    h.state_mut().run("caret.set", json!({"pos": Pos::body(0, 0)})).unwrap();
    assert!(active(h.state()).is_none(), "the selection went elsewhere");
    assert!(h.state_mut().run("ui.crop", json!({})).is_err(), "no picture is selected");
}
