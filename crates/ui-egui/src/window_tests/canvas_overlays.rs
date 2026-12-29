use super::*;
use crate::WordApp;
use crate::table_border_tests::H;
use crate::table_border_tests::steps;
use crate::window_rig::BuildApp as _;
use crate::window_rig::Shown as _;
use doc4me_doc::Pos;
use egui::vec2;
use serde_json::json;

/// Ctrl+drag on a shape leaves it and drops a copy; a plain drag moves it.
#[test]
fn ctrl_drag_copies_an_object() {
    use egui::{Event, Modifiers, PointerButton};
    let mut a = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::new()), Default::default());
    a.run("text.insert", json!({"text": "Some text"})).unwrap();
    a.run("view.commentsPane", json!({"value": false})).unwrap();
    a.run("insert.shape", json!({"kind": "rectangle"})).unwrap();
    a.run("arrange.bounds", json!({"width": 100, "height": 60, "page": 0, "x": 200, "y": 300})).unwrap();
    let mut h = crate::window_rig::builder().with_size(egui::vec2(1440.0, 900.0)).with_step_dt(1.0 / 60.0).build_app(a);
    for _ in 0..6 {
        h.step();
    }
    let objects = |h: &mut H| {
        let doc = &h.state().session.doc;
        doc.para(doc4me_doc::StoryRef::Body, &doc4me_doc::Path::top(0)).map_or(0, |p| p.objects.len())
    };
    let xs = |h: &mut H| {
        let mut v: Vec<i32> = Vec::new();
        for x in (0..600).step_by(50) {
            if h.state_mut().session.layout().find_object(0, |o| (o.rect.x - x as f32).abs() < 0.5).is_some() {
                v.push(x);
            }
        }
        v
    };
    let drag = |h: &mut H, mods: Modifiers| {
        let from = page_to_screen(h.state_mut(), 0, 250.0, 330.0).expect("on screen");
        let to = page_to_screen(h.state_mut(), 0, 400.0, 330.0).expect("on screen");
        h.event(Event::ModifiersChanged(mods));
        h.event(Event::PointerMoved(from));
        h.event(Event::PointerButton { pos: from, button: PointerButton::Primary, pressed: true, modifiers: mods });
        h.step();
        for k in 1..=4 {
            h.event(Event::PointerMoved(from + (to - from) * (k as f32 / 4.0)));
            h.step();
        }
        h.event(Event::PointerButton { pos: to, button: PointerButton::Primary, pressed: false, modifiers: mods });
        for _ in 0..3 {
            h.step();
        }
        h.event(Event::ModifiersChanged(Modifiers::NONE));
        h.step();
    };
    assert_eq!((objects(&mut h), xs(&mut h)), (1, vec![200]));
    drag(&mut h, Modifiers::COMMAND);
    assert_eq!((objects(&mut h), xs(&mut h)), (2, vec![200, 350]), "the original stays, a copy lands 150pt right");
    // Without Ctrl the object under the pointer (the original) is moved, not copied again:
    // it lands on the copy.
    drag(&mut h, Modifiers::NONE);
    assert_eq!((objects(&mut h), xs(&mut h)), (2, vec![350]));
}

#[test]
fn floating_header_picture_can_be_dragged_in_front_of_or_behind_text() {
    for wrap in ["inFrontOfText", "behindText"] {
        drag_floating_picture(wrap, true, true);
    }
}

pub(crate) fn drag_floating_picture(wrap: &str, header: bool, preselect: bool) {
    use egui::{Event, PointerButton};
    let mut a = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::new()), Default::default());
    if header {
        a.run("insert.editHeader", json!({})).unwrap();
    }
    a.run("text.insert", json!({"text": "The picture overlaps this line of text."})).unwrap();
    let img = image::RgbaImage::from_pixel(40, 20, image::Rgba([200, 30, 30, 255]));
    let png = crate::window_rig::encode_format(&image::DynamicImage::ImageRgba8(img).clone(), image::ImageFormat::Png).unwrap();
    a.run("insert.picture", json!({"data": doc4me_engine::cmd::insert::base64_encode(&png), "width": 160})).unwrap();
    let pos = doc4me_engine::cmd::objects::selected(&a.session).unwrap().0;
    a.run("arrange.bounds", json!({"x": 120, "y": 80})).unwrap();
    a.run("arrange.wrap", json!({"wrap": wrap})).unwrap();
    let before = a.session.layout().object(&pos, 0).unwrap().rect;
    let mut h = crate::window_rig::builder().with_size(egui::vec2(1440.0, 900.0)).with_step_dt(1.0 / 60.0).build_app(a);
    for _ in 0..6 {
        h.step();
    }
    // The top edge crosses the document's first text line, so Behind Text must still be
    // draggable where its pixels overlap body text. Stay away from resize handles.
    let from = page_to_screen(h.state_mut(), 0, before.x + before.w * 0.25, before.y + 5.0).expect("the page is on screen");
    let to = from + vec2(50.0, 40.0);
    let button = |at, pressed| Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Default::default() };
    if wrap == "behindText" {
        // A click without drag threshold still reaches the text above the picture.
        h.event(Event::PointerMoved(from));
        h.event(button(from, true));
        h.step();
        h.event(button(from, false));
        for _ in 0..3 {
            h.step();
        }
        // In the header the picture lies over the body area, clear of the header's own text, so a
        // click on it selects it (Word); in the body a click still reaches the text behind it.
        let picked = doc4me_engine::cmd::objects::object_selection(&h.state().session).is_some();
        assert_eq!(picked, header, "a click selects the header's picture, but only edits the body's text");
        if preselect {
            let end = Pos { off: pos.off + doc4me_doc::para::OBJ.len_utf8(), ..pos.clone() };
            h.state_mut().run("select.range", json!({"anchor": pos, "focus": end})).unwrap();
        }
        for _ in 0..40 {
            h.step();
        }
    }
    h.event(Event::PointerMoved(from));
    h.event(button(from, true));
    h.step();
    assert!(h.state().canvas.obj_drag.is_some(), "{wrap}: pressing the image starts a frame drag");
    for k in 1..=4 {
        h.event(Event::PointerMoved(from + (to - from) * (k as f32 / 4.0)));
        h.step();
    }
    h.event(button(to, false));
    for _ in 0..3 {
        h.step();
    }
    let picked = doc4me_engine::cmd::objects::object_selection(&h.state().session).map(|(p, _)| p);
    let moved = picked.and_then(|p| h.state_mut().session.layout().object(&p, 0)).map(|o| o.rect);
    assert!(moved.is_some_and(|after| (after.x - before.x).abs() > 1.0 || (after.y - before.y).abs() > 1.0), "{wrap}: {before:?} -> {moved:?}");
}

/// With a Behind Text picture selected, a shape in front of the text over it is drawn on top, so
/// a click on the shape selects the shape, not the selected picture under it.
#[test]
fn a_click_on_a_shape_over_a_selected_behind_picture_selects_the_shape() {
    let mut a = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::new()), Default::default());
    a.run("view.commentsPane", json!({"value": false})).unwrap();
    a.run("text.insert", json!({"text": "The picture sits behind these lines of text. ".repeat(10)})).unwrap();
    let img = image::RgbaImage::from_pixel(40, 20, image::Rgba([200, 30, 30, 255]));
    let png = crate::window_rig::encode_format(&image::DynamicImage::ImageRgba8(img).clone(), image::ImageFormat::Png).unwrap();
    a.run("insert.picture", json!({"data": doc4me_engine::cmd::insert::base64_encode(&png), "width": 160})).unwrap();
    a.run("arrange.wrap", json!({"wrap": "behindText"})).unwrap();
    a.run("arrange.bounds", json!({"page": 0, "x": 120, "y": 100})).unwrap();
    let picture = doc4me_engine::cmd::objects::selected(&a.session).unwrap().0;
    // The shape anchored after the picture, leaving its place.
    let end = Pos { off: picture.off + doc4me_doc::para::OBJ.len_utf8(), ..picture.clone() };
    a.run("select.range", json!({"anchor": end, "focus": end})).unwrap();
    a.run("insert.shape", json!({"kind": "rectangle"})).unwrap();
    a.run("arrange.wrap", json!({"wrap": "inFrontOfText"})).unwrap();
    a.run("arrange.bounds", json!({"width": 60, "height": 40, "page": 0, "x": 160, "y": 120})).unwrap();
    let shape = doc4me_engine::cmd::objects::selected(&a.session).unwrap().0;
    a.run("select.range", json!({"anchor": picture, "focus": end})).unwrap();
    let rect = |a: &mut WordApp, pos: &Pos| a.session.layout().object(pos, 0).unwrap().rect;
    let (p, s) = (rect(&mut a, &picture), rect(&mut a, &shape));
    let (x, y) = (s.x + s.w / 2.0, s.y + s.h / 2.0);
    assert!(p.contains(doc4me_geom::Point::new(x, y)), "the shape lies over the picture: {p:?} {s:?}");
    let mut h = crate::window_rig::builder().with_size(egui::vec2(1440.0, 900.0)).with_step_dt(1.0 / 60.0).build_app(a);
    steps(&mut h, 6);
    let picked = |h: &H| doc4me_engine::cmd::objects::object_selection(&h.state().session).map(|(p, _)| p);
    assert_eq!(picked(&h), Some(picture), "the picture is selected first");
    let at = page_to_screen(h.state_mut(), 0, x, y).expect("the page is on screen");
    press(&mut h, at, egui::PointerButton::Primary);
    assert_eq!(picked(&h), Some(shape), "a click on the shape drawn over the selected picture selects the shape");
}

/// Dragging a header picture that no header text covers moves it, rather than starting the
/// deferred drag-over-text path.
#[test]
fn dragging_a_header_picture_clear_of_header_text_moves_it() {
    let (mut h, pos, rect) = header_picture_app(false, 200.0, 400.0, 1);
    edit_story(&mut h, false, 0);
    let at = picture_point(&mut h, 0, rect);
    h.event(egui::Event::PointerMoved(at));
    h.event(pointer_button(at, egui::PointerButton::Primary, true));
    h.step();
    let to = at + egui::vec2(60.0, 30.0);
    for p in [at + egui::vec2(20.0, 10.0), to] {
        h.event(egui::Event::PointerMoved(p));
        h.step();
    }
    h.event(pointer_button(to, egui::PointerButton::Primary, false));
    steps(&mut h, 3);
    let moved = h.state_mut().session.layout().object(&pos, 0).unwrap().rect;
    assert!(moved.x > rect.x + 10.0 && moved.y > rect.y + 5.0, "the picture moved with the drag: {rect:?} -> {moved:?}");
    assert_eq!(doc4me_engine::cmd::objects::object_selection(&h.state().session).map(|(p, _)| p), Some(pos), "and stays selected");
}

/// The same for a left-click: it selects the page-2 copy and moves the frame there, not the copy
/// on page 1 that was being edited.
#[test]
fn left_clicking_a_repeated_header_picture_selects_it_on_its_own_page() {
    let (mut h, pos, _) = header_picture_app(false, 200.0, 400.0, 2);
    edit_story(&mut h, false, 0);
    assert_eq!(h.state().session.page_hint, 0, "editing the header on page 1");
    let rect = h.state_mut().session.layout().object(&pos, 1).unwrap().rect;
    assert_eq!(h.state_mut().session.layout().object(&pos, 1).unwrap().page, 1, "the picture is repeated on page 2");
    let at = picture_point(&mut h, 1, rect);
    press(&mut h, at, egui::PointerButton::Primary);
    assert_eq!(doc4me_engine::cmd::objects::object_selection(&h.state().session).map(|(p, _)| p), Some(pos), "the left-click selected it");
    assert_eq!(h.state().session.page_hint, 1, "its frame is drawn on the page clicked");
}

pub(crate) fn pointer_button(pos: egui::Pos2, button: egui::PointerButton, pressed: bool) -> egui::Event {
    egui::Event::PointerButton { pos, button, pressed, modifiers: Default::default() }
}

/// Moves to `at`, presses and releases `button` there and lets the frames settle.
pub(crate) fn press(h: &mut H, at: egui::Pos2, button: egui::PointerButton) {
    h.event(egui::Event::PointerMoved(at));
    h.event(pointer_button(at, button, true));
    h.step();
    h.event(pointer_button(at, button, false));
    steps(h, 3);
}

/// Near the top-left corner of the picture's `rect` on `page`: on the header text line when the
/// picture is placed over it.
pub(crate) fn picture_point(h: &mut H, page: usize, rect: doc4me_geom::Rect) -> egui::Pos2 {
    page_to_screen(h.state_mut(), page, rect.x + 10.0, rect.y + 6.0).expect("the page is on screen")
}

/// Starts editing the header (or footer) of `page` and lets the frames settle.
pub(crate) fn edit_story(h: &mut H, footer: bool, page: usize) {
    let command = if footer { "insert.editFooter" } else { "insert.editHeader" };
    h.state_mut().run(command, json!({"page": page})).unwrap();
    // Entering the footer scrolls the page to it: wait until the page stops moving.
    let first = |h: &H| h.state().canvas.shown_pages().into_iter().next();
    let (mut last, mut still) = (first(h), 0);
    for _ in 0..600 {
        h.step();
        let now = first(h);
        still = if now == last { still + 1 } else { 0 };
        last = now;
        if still >= 10 {
            break;
        }
    }
}

/// A body-mode window on a document of `pages` pages whose header (or footer) holds text and a
/// 160pt Behind Text picture at (`x`, `y`) on the page. Returns it, the picture's position and
/// its first-page rectangle.
pub(crate) fn header_picture_app(footer: bool, x: f32, y: f32, pages: usize) -> (H, Pos, doc4me_geom::Rect) {
    let mut a = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::new()), Default::default());
    for _ in 1..pages {
        a.run("insert.pageBreak", json!({})).unwrap();
    }
    a.run(if footer { "insert.editFooter" } else { "insert.editHeader" }, json!({})).unwrap();
    a.run("text.insert", json!({"text": if footer { "Footer" } else { "Header" }})).unwrap();
    let mut png = Vec::new();
    let img = image::RgbaImage::from_pixel(40, 20, image::Rgba([200, 30, 30, 255]));
    image::DynamicImage::ImageRgba8(img).write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
    a.run("insert.picture", json!({"data": doc4me_engine::cmd::insert::base64_encode(&png), "width": 160})).unwrap();
    let pos = doc4me_engine::cmd::objects::selected(&a.session).unwrap().0;
    a.run("arrange.bounds", json!({"x": x, "y": y})).unwrap();
    a.run("arrange.wrap", json!({"wrap": "behindText"})).unwrap();
    let rect = a.session.layout().object(&pos, 0).unwrap().rect;
    a.run("insert.closeHeader", json!({})).unwrap();
    let mut h = crate::window_rig::builder().with_size(egui::vec2(1440.0, 900.0)).with_step_dt(1.0 / 60.0).build_app(a);
    // Zoomed out so the whole page is on screen and entering the footer scrolls nothing.
    h.state_mut().run("view.zoom", json!({"value": 40})).unwrap();
    steps(&mut h, 20);
    (h, pos, rect)
}
