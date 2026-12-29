//! Pointing at the page: the pointer's shape over it, links, pictures, text boxes, headers and footers.

use doc4me_doc::{Document, Path, Pos, StoryRef};
use doc4me_engine::{Selection, Session};
use egui::{CursorIcon, Event, Modifiers, PointerButton, Pos2, pos2, vec2};
use egui_kittest::kittest::Queryable as _;
use serde_json::json;

use crate::WordApp;
use crate::canvas::page_to_screen;
use crate::window_app::harness;
use crate::window_rig::{BuildApp as _, Window, builder, frames};

fn app(text: &str) -> WordApp {
    WordApp::new(Session::new(Document::from_text(text)), crate::Services::default())
}

fn button(pos: Pos2, button: PointerButton, pressed: bool) -> Event {
    Event::PointerButton { pos, button, pressed, modifiers: Modifiers::NONE }
}

fn click(h: &mut Window, at: Pos2) {
    h.event(Event::PointerMoved(at));
    h.step();
    for pressed in [true, false] {
        h.event(button(at, PointerButton::Primary, pressed));
        h.step();
    }
    frames(h, 3);
}

/// Where a place in the text is on the screen; `x` in place of its own, in page points.
fn on_screen(h: &mut Window, at: &Pos, x: Option<f32>) -> Pos2 {
    let c = h.state_mut().session.layout().caret(at).unwrap();
    page_to_screen(h.state_mut(), c.page, x.unwrap_or(c.x), c.top + c.height / 2.0).unwrap()
}

fn point(h: &mut Window, at: Pos2) -> CursorIcon {
    h.event(Event::PointerMoved(at));
    h.step();
    h.output().platform_output.cursor_icon
}

/// Scroll so that a place on a page is at the middle of the window; where it is then.
fn centred(h: &mut Window, page: usize, x: f32, y: f32) -> Pos2 {
    let view = h.state().canvas.canvas_rect.unwrap();
    let p = page_to_screen(h.state_mut(), page, x, y).unwrap();
    let offset = h.state().canvas.scroll_offset;
    h.state_mut().canvas.scroll_request = Some(offset + vec2(0.0, p.y - view.center().y));
    frames(h, 6);
    let p = page_to_screen(h.state_mut(), page, x, y).unwrap();
    assert!(view.contains(p), "{p:?} {view:?}");
    p
}

/// Format Painter shows its pointer over the text, also while a drag goes off it, and not on the
/// selection bar, nor while lines are dragged over there.
#[test]
fn the_painter_pointer_is_for_text() {
    let mut h = harness(app("Paint this formatting"));
    frames(&mut h, 5);
    let here = Pos::body(0, 6);
    let (over, bar, beside) = (on_screen(&mut h, &here, None), on_screen(&mut h, &here, Some(30.0)), on_screen(&mut h, &here, Some(-40.0)));
    assert_eq!(point(&mut h, over), CursorIcon::Text);
    h.state_mut().run("edit.formatPainter", json!({})).unwrap();
    assert_eq!(point(&mut h, over), CursorIcon::Copy);
    assert_eq!(point(&mut h, bar), CursorIcon::Default);
    point(&mut h, over);
    h.event(button(over, PointerButton::Primary, true));
    h.step();
    assert_eq!(point(&mut h, beside), CursorIcon::Copy);
    h.event(button(beside, PointerButton::Primary, false));
    h.step();
    point(&mut h, bar);
    h.event(button(bar, PointerButton::Primary, true));
    h.step();
    assert_eq!(point(&mut h, beside), CursorIcon::Default);
}

/// The hand is for following a link, so the painter's pointer wins over it; a link's tip goes when
/// a menu opens over it.
#[test]
fn a_links_tip_and_hand_stand_down() {
    let mut a = app("See here");
    a.run("select.text", json!({"text": "here"})).unwrap();
    a.run("insert.link", json!({"url": "https://example.com/very/long"})).unwrap();
    let mut h = harness(a);
    frames(&mut h, 5);
    let p = on_screen(&mut h, &Pos::body(0, 5), None);
    point(&mut h, p);
    frames(&mut h, 40);
    let tips = |h: &Window| h.query_all_by_label_contains("Click to follow link").count();
    assert!(tips(&h) > 0);
    h.event(Event::ModifiersChanged(Modifiers::COMMAND));
    frames(&mut h, 2);
    assert_eq!(h.output().platform_output.cursor_icon, CursorIcon::PointingHand);
    h.state_mut().run("edit.formatPainter", json!({})).unwrap();
    frames(&mut h, 2);
    assert_eq!(h.output().platform_output.cursor_icon, CursorIcon::Copy);
    h.state_mut().run("edit.formatPainter", json!({})).unwrap();
    h.event(Event::ModifiersChanged(Modifiers::NONE));
    frames(&mut h, 2);
    for pressed in [true, false] {
        h.event(button(p, PointerButton::Secondary, pressed));
        h.step();
    }
    frames(&mut h, 2);
    assert_eq!(tips(&h), 0);
}

/// A click on a picture that is partly out of view chooses it and leaves the view where it is.
#[test]
fn a_click_on_a_picture_does_not_scroll() {
    let picture = image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(40, 20, image::Rgba([200, 30, 30, 255])));
    let data = doc4me_engine::cmd::insert::base64_encode(&crate::window_rig::encode_format(&picture, image::ImageFormat::Png).unwrap());
    for width in [160, 700] {
        let mut a = app(&"A line of the body text\n".repeat(70));
        a.run("caret.docStart", json!({})).unwrap();
        a.run("insert.picture", json!({"data": data, "width": width})).unwrap();
        let pos = doc4me_engine::cmd::objects::selected(&a.session).unwrap().0;
        a.session.sel = Selection::caret(Pos::body(3, 0));
        let mut h = builder().with_size(vec2(900.0, 420.0)).build_app(a);
        frames(&mut h, 6);
        let rect = h.state_mut().session.layout().object(&pos, 0).unwrap().rect;
        let view = h.state().canvas.canvas_rect.unwrap();
        let top = page_to_screen(h.state_mut(), 0, rect.x, rect.y).unwrap().y;
        let offset = h.state().canvas.scroll_offset;
        h.state_mut().canvas.scroll_request = Some(offset + vec2(0.0, top - view.top() + 40.0));
        frames(&mut h, 6);
        let min = page_to_screen(h.state_mut(), 0, rect.x, rect.y).unwrap();
        let max = page_to_screen(h.state_mut(), 0, rect.x + rect.w, rect.y + rect.h).unwrap();
        let shown = egui::Rect::from_min_max(min, max);
        assert!(shown.top() < view.top(), "{width}: {shown:?} {view:?}");
        let p = pos2(shown.center().x, shown.center().y.clamp(view.top() + 10.0, view.bottom() - 10.0));
        assert!(shown.contains(p), "{width}: {shown:?}");
        let before = h.state().canvas.scroll_offset;
        click(&mut h, p);
        frames(&mut h, 20);
        assert_eq!(doc4me_engine::cmd::objects::selected(&h.state().session).map(|o| o.0), Some(pos), "{width}");
        assert_eq!(h.state().canvas.scroll_offset, before, "{width}");
    }
}

/// While headers are edited a click goes to the header or footer under it, on its own page, and
/// the view stays.
#[test]
fn a_click_moves_between_header_and_footer() {
    let mut a = app(&"lorem ipsum dolor sit amet consectetur ".repeat(1200));
    a.run("insert.header", json!({"text": "Head"})).unwrap();
    a.run("insert.footer", json!({"text": "Foot"})).unwrap();
    a.run("insert.closeHeader", json!({})).unwrap();
    let mut h = builder().with_size(vec2(1280.0, 720.0)).build_app(a);
    frames(&mut h, 10);
    h.state_mut().run("insert.editHeader", json!({"page": 0})).unwrap();
    frames(&mut h, 10);
    let page = h.state_mut().session.layout().pages[0].clone();
    let (header, footer) = (page.header_story.unwrap(), page.footer_story.unwrap());
    assert_eq!(h.state().session.sel.focus.story, StoryRef::Part(header));
    let x = page.body.x + 20.0;
    let p = centred(&mut h, 0, x, (page.body.bottom() + page.h) / 2.0);
    let before = h.state().canvas.scroll_offset;
    let next = h.state_mut().session.layout().pages[1].clone();
    for (story, page) in [(footer, 0), (header, 1)] {
        let at = if page == 0 { p } else { page_to_screen(h.state_mut(), 1, x, next.body.y / 2.0).unwrap() };
        click(&mut h, at);
        frames(&mut h, 30);
        assert_eq!((h.state().session.sel.focus.story, h.state().session.page_hint), (StoryRef::Part(story), page));
        assert!((h.state().canvas.scroll_offset.y - before.y).abs() < 1.0);
    }
}

/// From the text, one click on a footer does nothing; a double-click goes in, where it stands.
#[test]
fn a_double_click_opens_the_footer_it_is_on() {
    let mut a = app("");
    a.run("insert.pageNumber", json!({"position": "bottom"})).unwrap();
    for _ in 0..4 {
        a.run("text.insert", json!({"text": "Some body text on this page."})).unwrap();
        a.run("insert.pageBreak", json!({})).unwrap();
    }
    let mut h = builder().with_step_dt(1.0 / 60.0).with_size(vec2(1280.0, 800.0)).build_app(a);
    frames(&mut h, 20);
    let pages = h.state_mut().session.layout().pages.clone();
    let last = pages.len() - 1;
    let page = &pages[last];
    let p = centred(&mut h, last, page.body.x + page.body.w / 2.0, (page.body.bottom() + page.h) / 2.0);
    let (before, caret) = (h.state().canvas.scroll_offset, h.state().session.sel.clone());
    click(&mut h, p);
    frames(&mut h, 60);
    assert_eq!(h.state().session.sel, caret);
    for pressed in [true, false, true, false] {
        h.event(button(p, PointerButton::Primary, pressed));
        h.step();
    }
    frames(&mut h, 30);
    assert_eq!(h.state().session.sel.focus.story, StoryRef::Part(page.footer_story.unwrap()));
    assert_eq!(h.state().session.page_hint, last);
    assert!((h.state().canvas.scroll_offset.y - before.y).abs() < 1.0);
}

/// Going into a text box shows Shape Format, once: the tab chosen after that stays.
#[test]
fn a_text_box_shows_shape_format() {
    let mut a = app("Ordinary body text");
    a.run("caret.docEnd", json!({})).unwrap();
    let story = a.run("insert.textBox", json!({"text": "Inside the box", "width": 170, "height": 75})).unwrap()["story"].as_u64().unwrap() as u32;
    let story = StoryRef::Part(story);
    a.session.set_selection(Selection::caret(Pos::body(0, 2)));
    let mut h = harness(a);
    frames(&mut h, 5);
    let inside = on_screen(&mut h, &Pos::new(story, Path::top(0), 3), None);
    let body = on_screen(&mut h, &Pos::body(0, 3), None);
    assert_eq!(h.state().ui.tab, "Home");
    click(&mut h, inside);
    assert_eq!((h.state().ui.tab.as_str(), h.state().session.sel.focus.story), ("Shape Format", story));
    h.event(Event::Text("Z".into()));
    frames(&mut h, 2);
    assert!(h.state().session.doc.plain_text(story).contains('Z'));
    h.state_mut().run("ui.tab", json!({"tab": "Review"})).unwrap();
    frames(&mut h, 2);
    for at in [inside, body] {
        click(&mut h, at);
        assert_eq!(h.state().ui.tab, "Review");
    }
}
