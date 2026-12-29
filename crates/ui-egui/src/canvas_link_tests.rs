//! Cross-references as links: hovering and Ctrl/⌘+click.

use super::*;

/// A cross-reference (`REF … \h`) leads to its target: Ctrl+click on it goes there, as in Word.
#[test]
fn ctrl_click_on_a_cross_reference_goes_to_its_target() {
    use egui_kittest::kittest::Queryable;
    let mut a = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::from_text("Rock\nSee ")), Default::default());
    a.run("select.text", json!({"text": "Rock"})).unwrap();
    a.run("references.caption", json!({"label": "Figure", "text": "A rock"})).unwrap();
    a.run("caret.docEnd", json!({})).unwrap();
    a.run("insert.crossReference", json!({"to": "figure", "target": "Figure 1", "show": "number"})).unwrap();
    let caption = a.session.doc.body.iter().position(|b| b.as_para().is_some_and(|p| p.props.style.as_deref() == Some("Caption"))).unwrap();
    let last = a.session.doc.body.len() - 1;
    assert_ne!(caption, last);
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
    // The field sits after "See ": point between its two edges.
    let pos = |off| Pos { story: StoryRef::Body, path: doc4me_doc::Path::top(last), off };
    let layout = h.state_mut().session.layout();
    let (before, after) = (layout.caret(&pos(4)).unwrap(), layout.caret(&pos(4 + doc4me_doc::para::OBJ.len_utf8())).unwrap());
    let (x, y) = ((before.x + after.x) / 2.0, before.top + before.height / 2.0);
    let at = page_to_screen(h.state_mut(), before.page, x, y).expect("on screen");
    h.event(egui::Event::PointerMoved(at));
    for _ in 0..3 {
        h.step();
    }
    // Its bookmark has a name the program made up, which the tip doesn't show.
    assert!(h.query_by_label_contains("This document").is_some(), "the tip says where the link goes");
    h.event_modifiers(egui::Event::ModifiersChanged(egui::Modifiers::COMMAND), egui::Modifiers::COMMAND);
    for pressed in [true, false] {
        let press = egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::COMMAND };
        h.event_modifiers(press, egui::Modifiers::COMMAND);
        h.step();
    }
    let s = &h.state().session;
    assert_eq!(s.sel.focus.path.last(), caption, "the caret went to the caption: {:?}", s.sel);
}

/// Without the hyperlink switch the reference is plain text, and one in a link keeps that link.
#[test]
fn only_a_reference_with_the_hyperlink_switch_is_a_link() {
    let field = |instr: &str| doc4me_doc::InlineObject::Field {
        instr: instr.into(),
        result: "Figure 1".into(),
        locked: false,
        dirty: false,
        code: false,
        form: None,
    };
    for (instr, outer, expected) in [
        (r"REF Spot \h", None, Some("#Spot")),
        (r"PAGEREF Spot \h", None, Some("#Spot")),
        (r"REF Spot \h", Some("https://example.com/"), Some("https://example.com/")),
        (r"REF Spot", None, None),
        (r"SEQ Figure \h", None, None),
    ] {
        let mut d = doc4me_doc::Document::from_text("");
        let props = doc4me_doc::CharProps { link: outer.map(str::to_owned), ..Default::default() };
        d.para_mut(StoryRef::Body, &doc4me_doc::Path::top(0)).unwrap().insert_object(0, field(instr), &props).unwrap();
        let mut app = WordApp::new(doc4me_engine::Session::new(d), Default::default());
        let layout = app.session.layout();
        let (a, b) = (layout.caret(&Pos::body(0, 0)).unwrap(), layout.caret(&Pos::body(0, doc4me_doc::para::OBJ.len_utf8())).unwrap());
        let found = link_under(&app, &layout, a.page, (a.x + b.x) / 2.0, a.top + a.height / 2.0, &Pos::body(0, 0));
        assert_eq!(found.map(|(link, _)| link).as_deref(), expected, "{instr} in {outer:?}");
    }
}
