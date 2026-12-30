//! The keyboard comes back to the text after the ribbon, the panes and the menus, and the ribbon's
//! boxes step with the arrow keys and the wheel.

use doc4me_doc::{Document, Pos, StoryRef};
use doc4me_engine::{Selection, Session};
use egui::accesskit::Role;
use egui::{Event, Key, Modifiers, PointerButton, Pos2, pos2, vec2};
use egui_kittest::kittest::{By, Queryable as _};
use serde_json::{Value, json};

use crate::WordApp;
use crate::canvas::page_to_screen;
use crate::ribbon::window_ribbon::tab_harness;
use crate::window_app::{body_text, harness};
use crate::window_rig::{Window, frames};

fn app(text: &str) -> WordApp {
    WordApp::new(Session::new(Document::from_text(text)), crate::Services::default())
}

fn button(pos: Pos2, button: PointerButton, pressed: bool) -> Event {
    Event::PointerButton { pos, button, pressed, modifiers: Modifiers::NONE }
}

fn click(h: &mut Window, at: Pos2, with: PointerButton) {
    h.event(Event::PointerMoved(at));
    h.step();
    for pressed in [true, false] {
        h.event(button(at, with, pressed));
        h.step();
    }
    frames(h, 3);
}

fn state(h: &Window, key: &str) -> Value {
    doc4me_engine::cmd::format::state(&h.state().session)[key].clone()
}

/// The box named `label` on the ribbon (the mini toolbar has the same ones).
fn ribbon_box<'a>(h: &'a Window, label: &'a str) -> egui_kittest::Node<'a> {
    h.query_all(By::new().role(Role::EditableComboBox).label(label)).min_by(|a, b| a.rect().min.y.total_cmp(&b.rect().min.y)).unwrap()
}

fn wheel(delta: f32) -> Event {
    Event::MouseWheel {
        source: egui::MouseWheelSource::Unknown,
        unit: egui::MouseWheelUnit::Line,
        delta: vec2(0.0, delta),
        modifiers: Modifiers::NONE,
        phase: egui::TouchPhase::Move,
    }
}

/// Tabs, a check box, the ribbon's empty space and the status bar take a click, not the typing.
#[test]
fn typing_goes_on_after_a_click_around_the_page() {
    let mut h = harness(app("typed"));
    frames(&mut h, 5);
    let typed = |h: &mut Window, text: &str| {
        frames(h, 3);
        h.event(Event::Text(text.into()));
        frames(h, 2);
        assert!(body_text(h.state()).contains(text), "{text}: {:?}", body_text(h.state()));
    };
    for tab in ["View", "Home", "Insert", "View"] {
        let at = h.get_all_by_label(tab).next().unwrap().rect().center();
        click(&mut h, at, PointerButton::Primary);
        assert_eq!(h.state().ui.tab, tab);
        typed(&mut h, &format!(" {tab}."));
    }
    h.get_by_role_and_label(Role::CheckBox, "Ruler").click();
    typed(&mut h, " ruler");
    let tab = h.get_all_by_label("View").next().unwrap().rect();
    click(&mut h, pos2(1425.0, tab.max.y + 25.0), PointerButton::Primary);
    typed(&mut h, " ribbon");
    click(&mut h, pos2(700.0, 890.0), PointerButton::Primary);
    typed(&mut h, " status");
}

/// A size typed in the box is set by Enter, whatever the list below it holds, and typing goes on
/// in the text.
#[test]
fn a_size_typed_in_the_box_is_the_size() {
    let mut a = app("Sample\n\nafter");
    a.run("select.all", json!({})).unwrap();
    let mut h = tab_harness(a, "Home");
    for size in ["15", "4", "4", "1", "2", "7", "16.5"] {
        ribbon_box(&h, "Font Size").focus();
        frames(&mut h, 2);
        h.key_press_modifiers(Modifiers::COMMAND, Key::A);
        frames(&mut h, 2);
        h.event(Event::Text(size.into()));
        frames(&mut h, 2);
        if size == "15" {
            // The pointer isn't on the box: the wheel is not for it.
            h.event(wheel(1.0));
        }
        h.key_press(Key::Enter);
        frames(&mut h, 3);
        assert_eq!(state(&h, "size").as_f64(), size.parse().ok(), "{size}");
        assert!(h.state().canvas.focused, "{size}");
    }
}

/// Down in the Font and Font Size boxes takes the next value and stays there for another.
#[test]
fn the_arrow_keys_step_the_ribbons_boxes() {
    for (label, key) in [("Font Size", "size"), ("Font", "font")] {
        let mut a = app("Sample\n\nafter");
        a.run("select.all", json!({})).unwrap();
        a.run("format.size", json!({"size": 12.0})).unwrap();
        let mut h = tab_harness(a, "Home");
        ribbon_box(&h, label).focus();
        frames(&mut h, 2);
        let mut seen = vec![state(&h, key)];
        for _ in 0..2 {
            h.key_press(Key::ArrowDown);
            frames(&mut h, 3);
            seen.push(state(&h, key));
        }
        assert!(seen[0] != seen[1] && seen[1] != seen[2] && seen[0] != seen[2], "{seen:?}");
        assert!(!h.state().canvas.focused);
    }
}

/// So does the wheel over the box that has the keyboard.
#[test]
fn the_wheel_steps_the_box_with_the_keyboard() {
    let mut a = app("Sample\n\nafter");
    a.run("select.all", json!({})).unwrap();
    a.run("format.size", json!({"size": 12.0})).unwrap();
    let mut h = tab_harness(a, "Home");
    let at = ribbon_box(&h, "Font Size").rect().center();
    let turn = |h: &mut Window| {
        h.event(Event::PointerMoved(at));
        h.event(wheel(-1.0));
        frames(h, 30);
        state(h, "size").as_f64()
    };
    assert_eq!(turn(&mut h), Some(12.0), "only pointed at");
    ribbon_box(&h, "Font Size").focus();
    frames(&mut h, 2);
    let (one, two) = (turn(&mut h), turn(&mut h));
    assert!(one > Some(12.0) && two > one, "{one:?} {two:?}");
}

/// A spelling suggestion chosen while a ribbon box had the keyboard gives it to the text.
#[test]
fn a_suggestion_gives_the_text_the_keyboard() {
    let mut a = app("teh");
    a.session.sel = Selection::caret(Pos::body(0, 1));
    let mut h = harness(a);
    frames(&mut h, 6);
    let size = ribbon_box(&h, "Font Size").rect().center();
    click(&mut h, size, PointerButton::Primary);
    assert!(!h.state().canvas.focused);
    let c = h.state_mut().session.layout().caret(&Pos::body(0, 1)).unwrap();
    let at = page_to_screen(h.state_mut(), c.page, c.x, c.top + c.height / 2.0).unwrap();
    click(&mut h, at, PointerButton::Secondary);
    assert!(h.state().canvas.context_menu_open);
    let suggestion = h.get_by_label("Teh").rect().center();
    click(&mut h, suggestion, PointerButton::Primary);
    h.event(Event::Text("x".into()));
    frames(&mut h, 2);
    assert_eq!(h.state().session.doc.plain_text(StoryRef::Body).trim(), "Tehx");
}

/// Shortcuts and typing work on after a pane is made wider.
#[test]
fn a_pane_made_wider_leaves_the_keyboard_to_the_text() {
    let mut a = app("Hello");
    a.run("view.stylesPane", json!({"value": true})).unwrap();
    let mut h = harness(a);
    frames(&mut h, 5);
    let width = |h: &Window| h.ctx.data(|d| d.get_temp::<egui::Rect>(crate::panes::shown_at("styles"))).unwrap();
    let before = width(&h);
    let from = pos2(before.left() + 1.0, before.center().y);
    let to = from - vec2(40.0, 0.0);
    h.event(Event::PointerMoved(from));
    h.step();
    h.event(button(from, PointerButton::Primary, true));
    h.step();
    h.event(Event::PointerMoved(to));
    h.step();
    h.event(button(to, PointerButton::Primary, false));
    frames(&mut h, 3);
    assert!(width(&h).width() > before.width() + 30.0);
    h.event(Event::Text("Well, ".into()));
    frames(&mut h, 2);
    assert!(body_text(h.state()).contains("Well, "));
    h.key_press_modifiers(Modifiers::COMMAND, Key::H);
    frames(&mut h, 2);
    assert_eq!(h.state().dialog.as_ref().map(|d| d.name()), Some("replace"));
}

/// In a window behind another the caret doesn't blink: nothing is drawn again for it.
#[test]
fn a_window_in_the_background_draws_nothing_for_the_caret() {
    let mut a = app("Some text");
    a.ui.animations = crate::theme::Animations::Off;
    a.canvas.want_focus = true;
    let mut h = harness(a);
    frames(&mut h, 6);
    let blink = std::time::Duration::from_millis(530);
    let next = |h: &Window| h.output().viewport_output.get(&egui::ViewportId::ROOT).map_or(std::time::Duration::MAX, |v| v.repaint_delay);
    assert!(next(&h) <= blink);
    h.input_mut().focused = false;
    h.event(Event::WindowFocused(false));
    frames(&mut h, 4);
    assert!(next(&h) > blink);
}
