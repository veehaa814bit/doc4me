//! What a dialog leaves of the window behind it: nothing, as in Word, apart from Find and the few
//! that work beside the document.

use doc4me_engine::Session;
use egui::accesskit::Role;
use egui::{Event, Key, Modifiers, PointerButton, Pos2, pos2, vec2};
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use serde_json::json;

use crate::window_app::{body_text, harness};
use crate::window_rig::{Window, frames};

fn window(text: &str) -> Window {
    let mut a = crate::WordApp::new(Session::new(doc4me_doc::Document::from_text(text)), crate::Services::default());
    a.canvas.want_focus = true;
    let mut h = harness(a);
    frames(&mut h, 6);
    h
}

fn open(h: &mut Window, name: &str) {
    h.state_mut().run("ui.dialog", json!({"name": name})).unwrap();
    frames(h, 4);
    assert!(h.state().dialog.is_some(), "{name}");
}

fn button(h: &mut Window, at: Pos2, pressed: bool) {
    h.event(Event::PointerMoved(at));
    h.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
    frames(h, 2);
}

fn click(h: &mut Window, at: Pos2) {
    button(h, at, true);
    button(h, at, false);
}

fn dialog(h: &Window) -> egui::Rect {
    let layer = h.ctx.memory(|m| m.top_modal_layer()).unwrap();
    h.ctx.memory(|m| m.area_rect(layer.id)).unwrap()
}

/// Typing, Tab, shortcuts, the ribbon, the page, its wheel and dropped files reached the document
/// behind an open dialog, whose OK then went to another selection.
#[test]
fn nothing_behind_a_dialog_works() {
    let mut h = window("One two");
    h.state_mut().run("select.text", json!({"text": "One"})).unwrap();
    frames(&mut h, 3);
    let viewport = h.state().canvas.viewport.unwrap();
    open(&mut h, "font");
    assert!(h.get_by_role(Role::Dialog).accesskit_node().data().is_modal());
    let (doc, sel, undo) = (h.state().session.doc.clone(), h.state().session.sel.clone(), h.state().session.undo_depth());
    let scrolled = h.state().canvas.scroll_offset;
    h.event(Event::Text("x".into()));
    for (key, m) in [
        (Key::Tab, Modifiers::NONE),
        (Key::Delete, Modifiers::NONE),
        (Key::B, Modifiers::COMMAND),
        (Key::N, Modifiers::COMMAND),
        (Key::F6, Modifiers::ALT),
    ] {
        h.key_press_modifiers(m, key);
        frames(&mut h, 2);
    }
    let beside = pos2(viewport.min.x + 40.0, viewport.max.y - 60.0);
    click(&mut h, beside);
    h.event(Event::MouseWheel {
        source: egui::MouseWheelSource::Unknown,
        unit: egui::MouseWheelUnit::Point,
        delta: vec2(0.0, -400.0),
        phase: egui::TouchPhase::Move,
        modifiers: Modifiers::NONE,
    });
    frames(&mut h, 3);
    let file = h.get_by_label("File").rect().center();
    click(&mut h, file);
    let state = h.state();
    assert_eq!((state.dialog.is_some(), state.ui.backstage, state.canvas.focused), (true, false, false));
    assert_eq!((&state.session.doc, &state.session.sel, state.session.undo_depth(), state.canvas.scroll_offset), (&doc, &sel, undo, scrolled));
    // Closed, the page has the keyboard back.
    h.get_by_role_and_label(Role::Button, "Cancel").click();
    frames(&mut h, 4);
    assert!(h.state().dialog.is_none());
    h.event(Event::Text("x".into()));
    frames(&mut h, 2);
    assert!(body_text(h.state()).starts_with("x two"));
}

#[test]
fn find_and_those_that_insert_time_after_time_leave_the_document_working() {
    let mut h = window("One two");
    for (name, beside) in [
        ("find", true),
        ("replace", true),
        ("goto", true),
        ("symbol", true),
        ("crossReference", true),
        ("markEntry", true),
        ("insertMergeField", true),
        ("font", false),
        ("paragraph", false),
        ("pageSetup", false),
        ("wordCount", false),
        ("bookmark", false),
        ("insertTable", false),
        ("customProperties", false),
    ] {
        open(&mut h, name);
        assert_eq!(h.state().modal_open(), !beside, "{name}");
        h.state_mut().dialog = None;
        frames(&mut h, 2);
    }
    let at = h.state().canvas.viewport.unwrap();
    open(&mut h, "find");
    click(&mut h, pos2(at.min.x + 30.0, at.max.y - 40.0));
    assert!(h.state().canvas.focused);
    h.event(Event::Text("!".into()));
    frames(&mut h, 2);
    assert!(body_text(h.state()).contains('!'));
    assert!(h.state().dialog.is_some());
}

/// The page's shortcut menu stays under Find but not under a dialog to be answered.
#[test]
fn a_dialog_closes_the_shortcut_menu() {
    let mut h = window("One");
    h.state_mut().run("ui.contextMenu", json!({})).unwrap();
    frames(&mut h, 4);
    assert!(egui::Popup::is_any_open(&h.ctx));
    open(&mut h, "paragraph");
    assert!(!egui::Popup::is_any_open(&h.ctx));
}

/// Escape on the File page closed the page along with the dialog over it.
#[test]
fn escape_closes_only_the_dialog_over_the_file_page() {
    let mut h = window("One");
    h.state_mut().run("ui.backstage", json!({"value": true, "page": "info"})).unwrap();
    frames(&mut h, 3);
    open(&mut h, "customProperties");
    h.key_press(Key::Escape);
    frames(&mut h, 3);
    assert!(h.state().dialog.is_none() && h.state().ui.backstage);
    h.key_press(Key::Escape);
    frames(&mut h, 3);
    assert!(!h.state().ui.backstage);
}

/// A press beside a dialog shakes it (its edge flashes with animation effects off); one in a list
/// that hangs out of it doesn't.
#[test]
fn a_press_beside_a_dialog_draws_the_eye_to_it() {
    for animations in ["on", "off"] {
        let mut h = window("One");
        h.state_mut().run("ui.animations", json!({"value": animations})).unwrap();
        open(&mut h, "paragraph");
        let shaking = |h: &Window| {
            let layer = h.ctx.memory(|m| m.top_modal_layer()).unwrap();
            h.ctx.data(|d| d.get_temp::<f64>(layer.id.with("shake"))).is_some()
        };
        let rect = dialog(&h);
        click(&mut h, rect.center_top());
        assert!(!shaking(&h));
        let drawn = |h: &Window| h.output().shapes.len();
        let rest = drawn(&h);
        button(&mut h, pos2(rect.min.x - 60.0, rect.max.y), true);
        assert!(shaking(&h), "{animations}");
        assert_eq!(drawn(&h) > rest, animations == "off");
        button(&mut h, pos2(rect.min.x - 60.0, rect.max.y), false);
        for _ in 0..60 {
            frames(&mut h, 1);
        }
        assert!(!shaking(&h) && h.state().dialog.is_some());
    }
}
