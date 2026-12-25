//! Highlighter mode and the Format Painter with the pointer, through the real window.
use super::*;
use doc4me_doc::Pos;

/// in highlighter mode, clicking the header band leaves an earlier body selection plain,
/// while dragging across that same selection highlights it.
#[test]
fn highlighter_highlights_same_range_drag_and_ignores_header_band_click() {
    use doc4me_doc::props::Highlight;
    use egui::{Event, PointerButton};
    let mut a = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::new()), Default::default());
    let text = "Alpha Beta";
    a.run("text.insert", json!({"text": text})).unwrap();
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
    h.state_mut().run("select.text", json!({"text": "Beta"})).unwrap();
    h.state_mut().run("ui.highlighter", json!({"value": true})).unwrap();
    h.step();

    let hl = |h: &egui_kittest::Harness<'_, WordApp>, off: usize| {
        h.state().session.doc.para_at(&Pos::body(0, 0)).expect("paragraph").props_of_char(off).highlight
    };
    assert!(!h.state().session.sel.is_collapsed());
    assert_eq!(hl(&h, "Alpha ".len()), None);

    // Single-clicking the header band keeps the body selection intact and does not highlight it.
    let page = h.state_mut().session.layout().pages[0].clone();
    let (x, top) = (page.body.x + 20.0, page.body.y / 2.0);
    assert!(h.state_mut().session.layout().header_footer_zone(0, x, top).is_some());
    let header = page_to_screen(h.state_mut(), 0, x, top).expect("header band on screen");
    assert!(h.state().canvas.viewport.expect("canvas view").contains(header));
    h.event(Event::PointerMoved(header));
    h.step();
    h.event(Event::PointerButton { pos: header, button: PointerButton::Primary, pressed: true, modifiers: Default::default() });
    h.step();
    h.event(Event::PointerButton { pos: header, button: PointerButton::Primary, pressed: false, modifiers: Default::default() });
    for _ in 0..3 {
        h.step();
    }
    assert!(!h.state().session.sel.is_collapsed(), "header-band click leaves body selection intact");
    assert_eq!(hl(&h, "Alpha ".len()), None, "header-band click does not highlight body selection");

    // Dragging across the exact range that was already selected highlights it.
    let at = |h: &mut egui_kittest::Harness<'_, WordApp>, off: usize| {
        let c = h.state_mut().session.layout().caret(&Pos::body(0, off)).expect("caret");
        page_to_screen(h.state_mut(), c.page, c.x, c.top + c.height / 2.0).expect("on screen")
    };
    let (from, to) = (at(&mut h, "Alpha ".len()), at(&mut h, text.len()));
    h.event(Event::PointerMoved(from));
    h.step();
    h.event(Event::PointerButton { pos: from, button: PointerButton::Primary, pressed: true, modifiers: Default::default() });
    h.step();
    for i in 1..=4 {
        h.event(Event::PointerMoved(from + (to - from) * (i as f32 / 4.0)));
        h.step();
    }
    h.event(Event::PointerButton { pos: to, button: PointerButton::Primary, pressed: false, modifiers: Default::default() });
    for _ in 0..3 {
        h.step();
    }
    assert_eq!((hl(&h, "Alpha ".len()), hl(&h, text.len() - 1)), (Some(Highlight::Yellow), Some(Highlight::Yellow)));
    assert_eq!(hl(&h, 0), None);
    assert_eq!(h.state().canvas.highlighter.as_deref(), Some("yellow"));
}

/// in highlighter mode, Shift+clicking text over an unselected Behind Text image extends
/// the selection and highlights it rather than selecting the image.
#[test]
fn highlighter_highlights_shift_click_over_behind_text_image() {
    use doc4me_doc::props::Highlight;
    use egui::{Event, Modifiers, PointerButton};
    let mut a = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::new()), Default::default());
    let text = "Alpha Beta";
    a.run("text.insert", json!({"text": text})).unwrap();
    a.run("view.commentsPane", json!({"value": false})).unwrap();
    let img = image::RgbaImage::from_pixel(40, 20, image::Rgba([200, 30, 30, 255]));
    let mut png = Vec::new();
    img.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
    a.run("insert.picture", json!({"data": doc4me_engine::cmd::insert::base64_encode(&png), "width": 160})).unwrap();
    let pic_pos = doc4me_engine::cmd::objects::selected(&a.session).expect("inserted picture selected").0;
    let body = a.session.layout().pages[0].body;
    a.run("arrange.bounds", json!({"x": body.x, "y": body.y})).unwrap();
    a.run("arrange.wrap", json!({"wrap": "behindText"})).unwrap();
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
    h.state_mut().run("caret.set", json!({"pos": Pos::body(0, "Alpha ".len())})).unwrap();
    assert!(doc4me_engine::cmd::objects::object_selection(&h.state().session).is_none(), "Behind Text image starts unselected");
    h.state_mut().run("ui.highlighter", json!({"value": true})).unwrap();
    h.step();

    let c = h.state_mut().session.layout().caret(&Pos::body(0, text.len())).expect("end of Beta caret");
    let pic_rect = h.state_mut().session.layout().object(&pic_pos, 0).expect("Behind Text image on page 0").rect;
    assert!(pic_rect.contains(doc4me_geom::Point::new(c.x, c.top + c.height / 2.0)), "target text sits over the Behind Text image: {pic_rect:?}");
    let to = page_to_screen(h.state_mut(), c.page, c.x, c.top + c.height / 2.0).expect("target on screen");

    h.event(Event::PointerMoved(to));
    h.step();
    h.event(Event::ModifiersChanged(Modifiers::SHIFT));
    h.event(Event::PointerButton { pos: to, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::SHIFT });
    h.step();
    assert!(h.state().canvas.dragging, "press on text starts text selection");

    h.event(Event::PointerButton { pos: to, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::SHIFT });
    h.event(Event::ModifiersChanged(Modifiers::NONE));
    for _ in 0..3 {
        h.step();
    }

    let hl = |h: &egui_kittest::Harness<'_, WordApp>, off: usize| {
        h.state().session.doc.para_at(&Pos::body(0, 0)).expect("paragraph").props_of_char(off).highlight
    };
    assert_eq!((hl(&h, "Alpha ".len()), hl(&h, text.len() - 1)), (Some(Highlight::Yellow), Some(Highlight::Yellow)));
    assert_eq!(hl(&h, 0), None);
    assert!(doc4me_engine::cmd::objects::object_selection(&h.state().session).is_none());
    assert_eq!(h.state().canvas.highlighter.as_deref(), Some("yellow"));
}

/// in highlighter mode a Shift+double-click highlights the word it selects, a drag
/// held off the page keeps the pen (not the I-beam), and an armed Format Painter takes the
/// release alone.
#[test]
fn highlighter_mode_covers_shift_double_click_off_page_drags_and_the_painter() {
    use doc4me_doc::props::Highlight;
    use egui::{Event, Modifiers, PointerButton};
    let mut a = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::new()), Default::default());
    let text = "Alpha Beta Gamma";
    a.run("text.insert", json!({"text": text})).unwrap();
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
    let at = |h: &mut egui_kittest::Harness<'_, WordApp>, off: usize| {
        let c = h.state_mut().session.layout().caret(&Pos::body(0, off)).expect("caret");
        page_to_screen(h.state_mut(), c.page, c.x, c.top + c.height / 2.0).expect("on screen")
    };
    let hl = |h: &egui_kittest::Harness<'_, WordApp>, off: usize| {
        h.state().session.doc.para_at(&Pos::body(0, 0)).expect("paragraph").props_of_char(off).highlight
    };
    let press = |h: &mut egui_kittest::Harness<'_, WordApp>, pos: egui::Pos2, pressed: bool, modifiers: Modifiers| {
        h.event(Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers });
        h.step();
    };
    h.state_mut().run("caret.set", json!({"pos": Pos::body(0, "Alpha B".len())})).unwrap();
    h.state_mut().run("ui.highlighter", json!({"value": true})).unwrap();
    h.step();

    // Shift+double-click on Beta: the word it selects is highlighted, to its last letter.
    let beta = at(&mut h, "Alpha Be".len());
    h.event(Event::PointerMoved(beta));
    h.event(Event::ModifiersChanged(Modifiers::SHIFT));
    h.step();
    for pressed in [true, false, true, false] {
        press(&mut h, beta, pressed, Modifiers::SHIFT);
    }
    h.event(Event::ModifiersChanged(Modifiers::NONE));
    for _ in 0..3 {
        h.step();
    }
    assert_eq!(hl(&h, "Alpha Beta".len() - 1), Some(Highlight::Yellow), "Shift+double-click highlights the word");
    assert_eq!(hl(&h, 0), None);

    // With the Format Painter armed, a drag across Gamma pastes the format and highlights nothing.
    h.state_mut().run("caret.set", json!({"pos": Pos::body(0, 1)})).unwrap();
    h.state_mut().run("edit.formatPainter", json!({})).unwrap();
    let (from, to) = (at(&mut h, "Alpha Beta ".len()), at(&mut h, text.len()));
    h.event(Event::PointerMoved(from));
    h.step();
    press(&mut h, from, true, Modifiers::NONE);
    for i in 1..=4 {
        h.event(Event::PointerMoved(from + (to - from) * (i as f32 / 4.0)));
        h.step();
    }
    press(&mut h, to, false, Modifiers::NONE);
    for _ in 0..3 {
        h.step();
    }
    assert_eq!(hl(&h, text.len() - 1), None, "the painter, not the highlighter, took the release");
    assert!(h.state().canvas.highlighter.is_some(), "the mode is still on");

    // A drag held off the page keeps the drawn pen.
    let from = at(&mut h, "Alpha Beta ".len());
    h.event(Event::PointerMoved(from));
    h.step();
    press(&mut h, from, true, Modifiers::NONE);
    let page = h.state_mut().session.layout().pages[0].clone();
    let page_left = page_to_screen(h.state_mut(), 0, 0.0, page.body.y).expect("page edge on screen");
    let off = egui::pos2(page_left.x - 20.0, from.y);
    assert!(h.state().canvas.viewport.expect("canvas view").contains(off), "off the page, inside the canvas");
    h.event(Event::PointerMoved(off));
    h.step();
    assert_ne!(h.output().platform_output.cursor_icon, egui::CursorIcon::Text, "the pen, not the I-beam");
    press(&mut h, off, false, Modifiers::NONE);
}

/// the Format Painter and highlighter mode can both be on; one Escape turns off both,
/// rather than leaving highlighter mode on for a second press.
#[test]
fn one_escape_turns_off_the_format_painter_and_highlighter() {
    use egui::{Event, Key, PointerButton};
    let mut a = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::new()), Default::default());
    a.run("text.insert", json!({"text": "Mark these words"})).unwrap();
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
    // A click on the page gives the canvas the keyboard.
    let c = h.state_mut().session.layout().caret(&Pos::body(0, 2)).expect("caret");
    let at = page_to_screen(h.state_mut(), c.page, c.x, c.top + c.height / 2.0).expect("on screen");
    h.event(Event::PointerMoved(at));
    h.step();
    for pressed in [true, false] {
        h.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Default::default() });
        h.step();
    }
    h.state_mut().run("ui.highlighter", json!({"value": true})).unwrap();
    h.state_mut().run("edit.formatPainter", json!({})).unwrap();
    assert!(h.state().canvas.highlighter.is_some() && h.state().session.painter.is_some(), "both modes are on");
    h.key_press(Key::Escape);
    h.step();
    assert!(h.state().session.painter.is_none(), "the painter is off");
    assert_eq!(h.state().canvas.highlighter, None, "one Escape turns highlighter mode off too");
}

/// with text selected the button highlights it and stays out of highlighter mode;
/// `value` sets the mode; an unknown colour is refused and changes nothing.
#[test]
fn the_highlighter_command_highlights_a_selection_and_refuses_junk() {
    use doc4me_doc::props::Highlight;
    let mut a = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::new()), Default::default());
    a.run("text.insert", json!({"text": "Alpha Beta"})).unwrap();
    a.run("select.text", json!({"text": "Beta"})).unwrap();
    assert_eq!(a.run("ui.highlighter", json!({"color": "green"})).unwrap()["active"], json!(false), "the same result shape");
    assert_eq!(a.canvas.highlighter, None);
    assert_eq!(a.session.doc.para_at(&Pos::body(0, 0)).unwrap().props_of_char("Alpha ".len()).highlight, Some(Highlight::BrightGreen));
    assert_eq!(a.run("ui.highlighter", json!({"value": true})).unwrap()["active"], json!(true));
    assert_eq!(a.canvas.highlighter.as_deref(), Some("yellow"), "the remembered colour");
    assert!(a.run("ui.highlighter", json!({"color": "plaid"})).is_err());
    assert!(a.run("ui.highlighter", json!({"color": 7})).is_err(), "a non-string colour is refused");
    assert!(a.run("ui.highlighter", json!({"value": "true"})).is_err(), "a non-boolean value is refused");
    assert!(a.canvas.highlighter.is_some(), "a refused value leaves the mode as it was");
    assert_eq!(a.run("ui.highlighter", json!({"color": "plaid", "value": false})).unwrap()["active"], json!(false), "off needs no colour");
    assert_eq!(a.canvas.highlighter, None);
    // The names format.highlight takes: display names and variants as well as OOXML.
    for name in ["Turquoise", "brightGreen", "gray25"] {
        a.run("ui.highlighter", json!({"color": name, "value": true})).unwrap();
        assert_ne!(a.canvas.highlighter.as_deref(), Some("yellow"), "{name} is a colour of its own");
        a.run("ui.highlighter", json!({"value": false})).unwrap();
    }
    a.run("ui.highlighter", json!({"value": true})).unwrap();
}

/// where highlighting is refused, the mode doesn't turn on; and if it is on when
/// highlighting becomes refused, a stroke turns it off rather than silently highlighting nothing,
/// and the button stays live so it can turn the mode off.
#[test]
fn highlighter_mode_never_draws_a_pen_that_cannot_highlight() {
    let mut a = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::new()), Default::default());
    a.run("text.insert", json!({"text": "Alpha Beta"})).unwrap();
    a.run("ui.highlighter", json!({"value": true})).unwrap();
    a.run("review.restrict", json!({"mode": "readOnly"})).unwrap();
    assert!(!a.session.accepts("format.highlight"), "read only refuses highlighting");
    assert!(crate::widgets::enabled(&a, "ui.highlighter"), "the button can still turn the mode off");
    a.run("select.text", json!({"text": "Beta"})).unwrap();
    apply_highlighter(&mut a);
    assert_eq!(a.canvas.highlighter, None, "a refused stroke turns the mode off");
    assert!(a.run("ui.highlighter", json!({"value": true})).is_err(), "the mode won't turn on where it can't highlight");
    assert_eq!(a.canvas.highlighter, None);
}

/// a multi-click with no matching unit drag (Shift+double-click, Shift+triple-click: the
/// press with Shift starts none) completes in `handle_completed_click`'s `select.word` /
/// `select.paragraph` fallbacks, which paint with the armed Format Painter and use it up too.
#[test]
fn shift_multi_click_with_the_format_painter_paints_the_word_or_paragraph() {
    use egui::{Event, Modifiers, PointerButton};
    for (clicks, whole_paragraph) in [(2, false), (3, true)] {
        let text = "Bold source then target words";
        let mut a = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::new()), Default::default());
        a.run("text.insert", json!({"text": text})).unwrap();
        a.run("view.commentsPane", json!({"value": false})).unwrap();
        a.run("select.text", json!({"text": "Bold"})).unwrap();
        a.run("format.bold", json!({})).unwrap();
        a.run("edit.formatPainter", json!({})).unwrap();
        let brush = a.session.painter.clone();
        // The caret is where the Shift clicks land, so they extend nothing.
        a.session.sel = doc4me_engine::Selection::caret(Pos::body(0, "Bold source then ".len() + 2));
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
        let word_off = "Bold source then ".len() + 2;
        let c = h.state_mut().session.layout().caret(&Pos::body(0, word_off)).expect("caret");
        let at = page_to_screen(h.state_mut(), c.page, c.x, c.top + c.height / 2.0).expect("on screen");
        let shift = Modifiers::SHIFT;
        h.event(Event::PointerMoved(at));
        h.event(Event::ModifiersChanged(shift));
        h.step();
        for click in 1..=clicks {
            if click == clicks {
                // The earlier clicks paint (and spend) the one-use brush; arm it again so only the
                // click that completes the multi-click is under test.
                h.state_mut().session.painter = brush.clone();
                assert!(h.state().session.painter.is_some());
            }
            h.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: true, modifiers: shift });
            h.step();
            assert!(h.state().canvas.unit_drag.is_none(), "Shift starts no unit drag, click {click}");
            h.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: false, modifiers: shift });
            h.step();
        }
        h.event(Event::ModifiersChanged(Modifiers::NONE));
        for _ in 0..3 {
            h.step();
        }
        let s = &h.state().session;
        let para = s.doc.para_at(&Pos::body(0, 0)).expect("paragraph");
        let bold = |off: usize| para.props_of_char(off).bold == Some(true);
        assert!(bold("Bold source then t".len()), "{clicks} clicks: the clicked word is painted");
        assert_eq!(bold("Bold source ".len()), whole_paragraph, "{clicks} clicks: other words are painted only with the paragraph");
        assert!(s.painter.is_none(), "{clicks} clicks: the painter is used up");
    }
}
