//! What the reader is looking at stays in view: zooming, resizing the window, and clicking into
//! headers and footers further down. And the status bar says what the user chose.

use doc4me_doc::{Document, StoryRef};
use doc4me_engine::Session;
use egui::{Event, Modifiers, PointerButton, Pos2, Vec2, vec2};
use serde_json::json;

use crate::WordApp;
use crate::canvas::page_to_screen;
use crate::window_rig::{BuildApp as _, Window, builder, frames};

fn app(text: &str) -> WordApp {
    WordApp::new(Session::new(Document::from_text(text)), crate::Services::default())
}

fn click(h: &mut Window, at: Pos2, times: usize) {
    h.event(Event::PointerMoved(at));
    h.step();
    for _ in 0..times {
        for pressed in [true, false] {
            h.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
            h.step();
        }
    }
    frames(h, 20);
}

fn wheel(h: &mut Window, y: f32, modifiers: Modifiers) {
    h.event(Event::MouseWheel { unit: egui::MouseWheelUnit::Line, delta: vec2(0.0, y), phase: egui::TouchPhase::Move, modifiers });
}

fn centred(h: &mut Window, page: usize, x: f32, y: f32) -> Pos2 {
    let view = h.state().canvas.canvas_rect.unwrap();
    let p = page_to_screen(h.state_mut(), page, x, y).unwrap();
    let offset = h.state().canvas.scroll_offset;
    h.state_mut().canvas.scroll_request = Some(offset + vec2(0.0, p.y - view.center().y));
    frames(h, 20);
    page_to_screen(h.state_mut(), page, x, y).unwrap()
}

#[test]
fn a_click_in_the_footer_while_editing_the_header_moves_there() {
    let mut a = app("");
    a.run("insert.header", json!({"text": "Head"})).unwrap();
    a.run("insert.footer", json!({"text": "Foot"})).unwrap();
    a.run("insert.closeHeader", json!({})).unwrap();
    a.run("text.insert", json!({"text": "lorem ipsum dolor sit amet consectetur ".repeat(1200)})).unwrap();
    a.run("caret.docStart", json!({})).unwrap();
    let mut h = builder().with_size(vec2(1280.0, 720.0)).with_step_dt(1.0 / 60.0).build_app(a);
    frames(&mut h, 30);
    h.state_mut().run("insert.editHeader", json!({"page": 0})).unwrap();
    frames(&mut h, 30);
    let page = h.state_mut().session.layout().pages[0].clone();
    let (header, footer) = (page.header_story.unwrap(), page.footer_story.unwrap());
    let (x, foot_y) = (page.body.x + 20.0, (page.body.bottom() + page.h) / 2.0);
    let at = centred(&mut h, 0, x, foot_y);
    let before = h.state().canvas.scroll_offset;
    assert_eq!(h.state().session.sel.focus.story, StoryRef::Part(header));
    click(&mut h, at, 1);
    assert_eq!(h.state().session.sel.focus.story, StoryRef::Part(footer), "editing the footer");
    assert_eq!(h.state().session.page_hint, 0);
    assert!((h.state().canvas.scroll_offset.y - before.y).abs() < 1.0, "{before:?} {:?}", h.state().canvas.scroll_offset);
    let next = h.state_mut().session.layout().pages[1].clone();
    let at = page_to_screen(h.state_mut(), 1, x, next.body.y / 2.0).unwrap();
    assert!(h.state().canvas.canvas_rect.unwrap().contains(at));
    click(&mut h, at, 1);
    assert_eq!(h.state().session.sel.focus.story, StoryRef::Part(header), "the header again");
    assert_eq!(h.state().session.page_hint, 1);
    assert!((h.state().canvas.scroll_offset.y - before.y).abs() < 1.0, "{before:?} {:?}", h.state().canvas.scroll_offset);
}

#[test]
fn double_clicking_a_later_footer_keeps_the_view() {
    let mut a = app("");
    a.run("insert.header", json!({"text": "Head"})).unwrap();
    a.run("insert.closeHeader", json!({})).unwrap();
    a.run("insert.pageNumber", json!({"position": "bottom"})).unwrap();
    for _ in 0..4 {
        a.run("text.insert", json!({"text": "Some body text on this page."})).unwrap();
        a.run("insert.pageBreak", json!({})).unwrap();
    }
    a.run("text.insert", json!({"text": "The last page."})).unwrap();
    a.run("caret.docStart", json!({})).unwrap();
    let mut h = builder().with_size(vec2(1280.0, 800.0)).with_step_dt(1.0 / 60.0).build_app(a);
    frames(&mut h, 30);
    let last = h.state_mut().session.layout().pages.len() - 1;
    assert!(last >= 3);
    let page = h.state_mut().session.layout().pages[last].clone();
    let at = centred(&mut h, last, page.body.x + page.body.w / 2.0, (page.body.bottom() + page.h) / 2.0);
    let before = h.state().canvas.scroll_offset;
    assert!(before.y > 1000.0);
    let caret = h.state().session.sel.clone();
    click(&mut h, at, 1);
    assert_eq!(h.state().session.sel, caret, "a single click leaves the caret");
    assert!((h.state().canvas.scroll_offset.y - before.y).abs() < 1.0);
    frames(&mut h, 40);
    click(&mut h, at, 2);
    let footer = page.footer_story.unwrap();
    assert_eq!(h.state().session.sel.focus.story, StoryRef::Part(footer));
    assert_eq!(h.state().session.page_hint, last);
    assert!((h.state().canvas.scroll_offset.y - before.y).abs() < 1.0, "{before:?} {:?}", h.state().canvas.scroll_offset);
}

/// About forty pages, seen from some way down, with the caret on the first page.
fn long(size: Vec2) -> Window {
    let mut a = app("");
    a.run("text.insert", json!({"text": "lorem ipsum dolor sit amet consectetur ".repeat(4000)})).unwrap();
    for _ in 0..10 {
        a.run("insert.pageBreak", json!({})).unwrap();
        a.run("text.insert", json!({"text": "A page of its own."})).unwrap();
    }
    a.run("caret.docStart", json!({})).unwrap();
    let mut h = builder().with_size(size).with_step_dt(1.0 / 60.0).build_app(a);
    frames(&mut h, 5);
    // The seventh page, a third of the way down.
    let (r, view) = (h.state().canvas.page_rects[6], view(&h));
    h.state_mut().canvas.scroll_request = Some(vec2(0.0, r.min.y + r.height() / 3.0 - view.min.y));
    frames(&mut h, 5);
    h
}

fn view(h: &Window) -> egui::Rect {
    h.state().canvas.viewport.unwrap()
}

/// How far down the page (a share of its height) the window's point `at` is, for page `page`.
fn down(h: &Window, page: usize, at: Pos2) -> f32 {
    let r = h.state().canvas.page_rects[page];
    (at.y - r.min.y) / r.height()
}

/// The page at the height of `at`, however far beside it.
fn page_at(h: &Window, at: Pos2) -> usize {
    h.state().canvas.page_rects.iter().position(|r| r.y_range().contains(at.y)).unwrap()
}

/// Ctrl + wheel zooms about the pointer: in, and out until the pages sit side by side.
#[test]
fn ctrl_wheel_zoom_keeps_the_place_under_the_pointer() {
    let mut h = long(vec2(1280.0, 800.0));
    let pointer = view(&h).center() + vec2(90.0, 60.0);
    h.event(Event::PointerMoved(pointer));
    h.step();
    let page = page_at(&h, pointer);
    let place = |h: &Window| (pointer - h.state().canvas.page_rects[page].min) / h.state().canvas.page_rects[page].size();
    let at = place(&h);
    let ctrl = Modifiers { ctrl: true, command: true, ..Default::default() };
    h.event(Event::ModifiersChanged(ctrl));
    for notch in [1.0, 1.0, 1.0, 1.0, -1.0, -1.0, -1.0, -1.0] {
        wheel(&mut h, notch, ctrl);
        for _ in 0..12 {
            h.step();
            let c = &h.state().canvas;
            let off = (place(&h) - at) * c.page_rects[page].size();
            assert!(off.y.abs() < 2.0, "{off:?} pixels off at {}", h.state().session.view.zoom);
            // A page narrower than the view stands in its middle: across there is nothing to scroll.
            let free = c.scroll_offset.x > 0.5 && c.scroll_offset.x < c.scroll_max.x - 0.5;
            assert!(!free || off.x.abs() < 2.0, "{off:?} pixels off at {}", h.state().session.view.zoom);
        }
    }
    assert!((h.state().session.view.zoom - 1.0).abs() < 0.05);
    for _ in 0..5 {
        wheel(&mut h, -1.0, ctrl);
        frames(&mut h, 12);
    }
    assert!(h.state().canvas.cols > 1, "side by side at {}", h.state().session.view.zoom);
    let off = (down(&h, page, pointer) - at.y) * h.state().canvas.page_rects[page].height();
    assert!(off.abs() < 2.0, "still at the pointer's height, {off} pixels off");
    // The caret, on the first page, doesn't pull the view back.
    h.event(Event::ModifiersChanged(Modifiers::NONE));
    frames(&mut h, 60);
    assert!(((down(&h, page, pointer) - at.y) * h.state().canvas.page_rects[page].height()).abs() < 2.0);
}

/// The zoom slider and the Zoom dialog hold the middle of the view, also through a reflow into
/// other rows and back.
#[test]
fn a_zoom_from_anywhere_else_keeps_the_middle() {
    let mut h = long(vec2(1280.0, 800.0));
    let middle = view(&h).center();
    let page = page_at(&h, middle);
    let at = down(&h, page, middle);
    for zoom in [150, 60, 30, 45, 200, 100] {
        h.state_mut().run("view.zoom", json!({"value": zoom})).unwrap();
        frames(&mut h, 3);
        let middle = view(&h).center();
        let off = (down(&h, page, middle) - at) * h.state().canvas.page_rects[page].height();
        assert!(off.abs() < 2.0, "{zoom}%: {off} pixels off");
    }
}

/// One Page, Page Width and Multiple Pages show the page being read, from its top edge.
#[test]
fn one_page_shows_the_page_being_read() {
    for command in ["view.onePage", "view.pageWidth", "view.multiplePages"] {
        let mut h = long(vec2(1280.0, 800.0));
        let page = page_at(&h, view(&h).center());
        h.state_mut().run(command, json!({})).unwrap();
        frames(&mut h, 3);
        let (r, v) = (h.state().canvas.page_rects[page], view(&h));
        assert!(r.top() >= v.top() && r.top() < v.top() + 30.0, "{command}: {r:?} in {v:?}");
    }
}

/// A resized window keeps the line at its top, where a wider one puts pages side by side too.
#[test]
fn resizing_the_window_keeps_the_top_line() {
    let mut h = long(vec2(1280.0, 800.0));
    h.state_mut().run("view.zoom", json!({"value": 70})).unwrap();
    frames(&mut h, 3);
    let cols = h.state().canvas.cols;
    let top = view(&h).min;
    let page = page_at(&h, top);
    let at = down(&h, page, top);
    for (w, height) in [(700.0, 800.0), (1500.0, 600.0), (1900.0, 900.0), (1280.0, 800.0)] {
        h.set_size(vec2(w, height));
        frames(&mut h, 4);
        let top = view(&h).min;
        let off = (down(&h, page, top) - at) * h.state().canvas.page_rects[page].height();
        assert!(off.abs() < 2.0, "{w} wide, {} to a row: {off} pixels off", h.state().canvas.cols);
    }
    assert_eq!(h.state().canvas.cols, cols);
}

/// Two fingers zoom about the point between them, and bring the page along when they move.
#[test]
fn a_pinch_keeps_the_place_between_the_fingers() {
    let mut h = long(vec2(1280.0, 800.0));
    let touch = |h: &mut Window, id: u64, phase, pos| {
        h.event(Event::Touch { device_id: egui::TouchDeviceId(1), id: egui::TouchId(id), phase, pos, force: None });
    };
    let middle = view(&h).center() + vec2(-60.0, 40.0);
    let page = page_at(&h, middle);
    let at = down(&h, page, middle);
    let fingers = |t: f32| {
        let (m, d) = (middle + vec2(0.0, 6.0 * t), vec2(40.0 + 4.0 * t, 0.0));
        (m, m - d, m + d)
    };
    let (_, a, b) = fingers(0.0);
    touch(&mut h, 1, egui::TouchPhase::Start, a);
    touch(&mut h, 2, egui::TouchPhase::Start, b);
    h.step();
    let zoom = h.state().session.view.zoom;
    for t in 1..=10 {
        let (m, a, b) = fingers(t as f32);
        touch(&mut h, 1, egui::TouchPhase::Move, a);
        touch(&mut h, 2, egui::TouchPhase::Move, b);
        h.step();
        let off = (down(&h, page, m) - at) * h.state().canvas.page_rects[page].height();
        assert!(off.abs() < 2.0, "step {t}: {off} pixels off");
    }
    assert!(h.state().session.view.zoom > zoom * 1.7, "{}", h.state().session.view.zoom);
    let (_, a, b) = fingers(10.0);
    touch(&mut h, 1, egui::TouchPhase::End, a);
    touch(&mut h, 2, egui::TouchPhase::End, b);
    frames(&mut h, 3);
}

/// A right-click on the count in the status bar offers what it counts, which is kept for the next
/// run; Overtype beside it goes back to inserting.
#[test]
fn the_status_bar_offers_what_it_counts() {
    use egui_kittest::kittest::Queryable as _;
    let mut a = app("");
    a.run("text.insert", json!({"text": "Hello world.\nSecond line"})).unwrap();
    a.session.prefs.overtype = true;
    let mut h = crate::window_app::harness(a);
    frames(&mut h, 3);
    let at = h.get_by_label("4 words").rect().center();
    h.event(Event::PointerMoved(at));
    for pressed in [true, false] {
        h.event(Event::PointerButton { pos: at, button: PointerButton::Secondary, pressed, modifiers: Modifiers::NONE });
        h.step();
    }
    frames(&mut h, 3);
    assert!(h.state().dialog.is_none(), "Word Count is the plain click's");
    h.get_by_label("Characters (with spaces)").click();
    frames(&mut h, 3);
    h.get_by_label("23 characters");
    h.get_by_label("Overtype").click();
    frames(&mut h, 3);
    assert!(!h.state().session.prefs.overtype);
    let saved = serde_json::to_vec(&h.state().prefs()).unwrap();
    let mut b = app("");
    b.apply_prefs(serde_json::from_slice(&saved).unwrap());
    assert_eq!(b.ui.status_count, crate::ui_commands::StatusCount::Characters);
}
