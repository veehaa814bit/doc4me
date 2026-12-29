//! Styles in the pane and in Modify Style, and the ribbon's work on shapes.

use doc4me_doc::Document;
use doc4me_engine::Session;
use doc4me_engine::normal_template::MemoryStore;
use egui::accesskit::Role;
use egui::{Event, Key, Modifiers, PointerButton, Pos2, vec2};
use egui_kittest::kittest::{By, NodeT as _, Queryable as _};
use serde_json::json;

use crate::WordApp;
use crate::dialogs::Dialog;
use crate::ribbon::window_ribbon::{checked, click_button, click_row, tab_harness};
use crate::window_app::harness;
use crate::window_rig::{BuildApp as _, Window, builder, frames};

fn app(text: &str) -> WordApp {
    WordApp::new(Session::new(Document::from_text(text)), crate::Services::default())
}

fn click(h: &mut Window, at: Pos2, button: PointerButton) {
    h.event(Event::PointerMoved(at));
    h.step();
    for pressed in [true, false] {
        h.event(Event::PointerButton { pos: at, button, pressed, modifiers: Modifiers::NONE });
        h.step();
    }
    frames(h, 3);
}

/// The style's row in the pane, which is below the gallery's thumbnail of the same name.
fn row(h: &Window, style: &str) -> Pos2 {
    h.query_all_by_label(style).map(|n| n.rect()).max_by(|a, b| a.min.y.total_cmp(&b.min.y)).unwrap().center()
}

/// Delete is there for one's own styles; a built-in one can't go.
#[test]
fn a_built_in_style_cannot_be_deleted() {
    for (style, built_in) in [("Normal", true), ("Callout", false)] {
        let mut a = app("Hello");
        a.run("styles.create", json!({"name": "Callout"})).unwrap();
        a.run("view.stylesPane", json!({"value": true})).unwrap();
        let mut h = builder().with_size(vec2(1440.0, 1600.0)).build_app(a);
        frames(&mut h, 5);
        let at = row(&h, style);
        click(&mut h, at, PointerButton::Secondary);
        assert_eq!(h.get_by_label("Delete").accesskit_node().is_disabled(), built_in, "{style}");
    }
}

/// Only the main button applies a style.
#[test]
fn the_other_buttons_apply_no_style() {
    let mut a = app("Hello");
    a.run("view.stylesPane", json!({"value": true})).unwrap();
    let mut h = builder().with_size(vec2(1440.0, 1600.0)).build_app(a);
    frames(&mut h, 5);
    let at = row(&h, "Heading 1");
    for (button, style) in [(PointerButton::Middle, "Normal"), (PointerButton::Secondary, "Normal"), (PointerButton::Primary, "Heading1")] {
        click(&mut h, at, button);
        assert_eq!(doc4me_engine::cmd::format::state(&h.state().session)["style"], style, "{button:?}");
        h.key_press(Key::Escape);
        frames(&mut h, 3);
    }
}

/// Modify Style, "New documents based on this template": the next blank document has the change.
#[test]
fn a_style_can_be_changed_for_new_documents() {
    let store = MemoryStore::new();
    let mut a = app("Hello");
    a.session.normal_store = Some(store.clone());
    a.dialog = Dialog::modify_style(&a, "Normal");
    let mut h = harness(a);
    frames(&mut h, 4);
    if let Some(Dialog::ModifyStyle { form, .. }) = &mut h.state_mut().dialog {
        form.italic = true;
    }
    h.get_by_label("New documents based on this template").click();
    frames(&mut h, 3);
    h.get_by_label("OK").click();
    frames(&mut h, 3);
    assert!(h.state().dialog.is_none());
    let mut fresh = Session::new(Document::new());
    fresh.normal_store = Some(store);
    assert_eq!(fresh.normal_document().styles.get("Normal").and_then(|s| s.chr.italic), Some(true));
}

/// Where the template can't be written the box stays, with the reason, and the style as it was.
#[test]
fn a_template_that_cannot_be_written_keeps_modify_style_open() {
    struct ReadOnly;
    impl doc4me_engine::normal_template::NormalStore for ReadOnly {
        fn load(&self) -> Result<Option<Vec<u8>>, String> {
            Ok(None)
        }
        fn save(&self, _: &[u8]) -> Result<(), String> {
            Err("the folder is read-only".into())
        }
        fn reset(&self) -> Result<(), String> {
            Ok(())
        }
    }
    let mut a = app("Hello");
    a.session.normal_store = Some(std::sync::Arc::new(ReadOnly));
    a.dialog = Dialog::modify_style(&a, "Normal");
    let mut h = harness(a);
    frames(&mut h, 4);
    if let Some(Dialog::ModifyStyle { form, .. }) = &mut h.state_mut().dialog {
        form.italic = true;
    }
    h.get_by_label("New documents based on this template").click();
    frames(&mut h, 3);
    h.get_by_label("OK").click();
    frames(&mut h, 3);
    assert_eq!(h.state().dialog.as_ref().map(|d| d.name()), Some("modifyStyle"));
    assert!(h.query_all_by_label_contains("the folder is read-only").count() > 0);
    assert_ne!(h.state().session.doc.styles.get("Normal").and_then(|s| s.chr.italic), Some(true));
}

/// Group works on the ribbon with two objects selected.
#[test]
fn the_group_button_groups_the_selected_objects() {
    let mut a = app("one\ntwo\nthree");
    for _ in 0..2 {
        a.run("insert.shape", json!({"kind": "rectangle"})).unwrap();
        a.run("arrange.wrap", json!({"wrap": "square"})).unwrap();
        a.run("select.collapse", json!({"end": true})).unwrap();
    }
    a.run("select.addObject", json!({"index": 1})).unwrap();
    let off = |h: &Window| {
        let mut buttons = h.query_all(By::new().role(Role::Button).label("Group"));
        buttons.next().unwrap().accesskit_node().is_disabled()
    };
    let mut h = tab_harness(a, "Layout");
    assert!(off(&h), "one object");
    h.state_mut().run("select.addObject", json!({"index": 0})).unwrap();
    frames(&mut h, 3);
    assert!(!off(&h));
    click_button(&mut h, "Group");
    // (The button has the same name; menu rows end theirs with the shortcut's place.)
    let row =
        h.query_all_by_label_contains("Group").find(|n| n.rect().min.y > 125.0 && !n.accesskit_node().label().is_some_and(|l| l.contains("Ungroup")));
    row.unwrap().click();
    frames(&mut h, 3);
    assert!(matches!(doc4me_engine::cmd::objects::selected(&h.state().session), Some((_, doc4me_doc::para::InlineObject::Group { .. }))));
}

/// Shape Outline › Weight ticks a drawing canvas's own weight too, and a new one keeps its colour.
#[test]
fn a_canvas_outline_keeps_its_colour_with_a_new_weight() {
    let mut a = app("");
    a.run("insert.canvas", json!({})).unwrap();
    a.run("shape.outline", json!({"color": "1F4E79", "width": 1.5})).unwrap();
    let mut h = tab_harness(a, "Shape Format");
    click_button(&mut h, "Shape Outline");
    click_row(&mut h, "Weight");
    assert!(checked(&h).iter().any(|row| row == "1.5 pt"), "its weight is ticked: {:?}", checked(&h));
    click_row(&mut h, "3 pt");
    let blue = doc4me_doc::Rgb::parse("1F4E79").unwrap();
    assert_eq!(crate::ribbon::selected_outline(&h.state().session), Some((blue, 3.0)));
}
