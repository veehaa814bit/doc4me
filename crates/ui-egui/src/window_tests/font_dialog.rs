//! The Font dialog in the window, over text that differs: what differs shows as neither on nor off,
//! stays each part's own, and goes one way for all the text with a click.

use doc4me_doc::props::{CharProps, Underline, VertAlign};
use doc4me_doc::{Document, Pos};
use doc4me_engine::Session;
use egui::accesskit::{Role, Toggled};
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use serde_json::{Value, json};

use crate::window_app::harness;
use crate::window_rig::{Window, frames};

/// "One Two", all selected, `One` formatted as told and `Two` not, with the dialog open.
fn over(one: Value) -> Window {
    let mut a = crate::WordApp::new(Session::new(Document::from_text("One Two")), crate::Services::default());
    a.run("select.text", json!({"text": "One"})).unwrap();
    a.run("format.set", json!({"props": one})).unwrap();
    a.run("select.all", json!({})).unwrap();
    a.run("ui.dialog", json!({"name": "font"})).unwrap();
    let mut h = harness(a);
    frames(&mut h, 5);
    h
}

fn both(h: &Window) -> [CharProps; 2] {
    [0, 4].map(|off| h.state().session.doc.para_at(&Pos::body(0, 0)).unwrap().props_of_char(off).clone())
}

fn click(h: &mut Window, role: Role, label: &str) {
    h.get_by_role_and_label(role, label).click();
    frames(h, 4);
}

fn check(h: &Window, label: &str) -> Option<Toggled> {
    h.get_by_role_and_label(Role::CheckBox, label).accesskit_node().toggled()
}

/// The page tab, not the button of the same name in the ribbon behind.
fn page(h: &mut Window, n: u8) {
    if let Some(crate::dialogs::Dialog::Font { tab, .. }) = &mut h.state_mut().dialog {
        *tab = n;
    }
    frames(h, 4);
}

#[test]
fn ok_keeps_each_parts_own_formatting() {
    let one = json!({"bold": true, "italic": true, "underline": "double", "strike": true, "vertAlign": "superscript", "smallCaps": true,
        "hidden": true, "outline": true, "position": 3, "scale": 150, "spacing": 2, "kern": 14, "ligatures": "all", "size": 20,
        "underlineColor": [255, 0, 0], "shading": [0, 255, 0], "border": {"style": "single", "width": 1.0, "color": null, "space": 0.0}});
    let mut h = over(one);
    let (was, undo) = (both(&h), h.state().session.undo_depth());
    assert_ne!(was[0], was[1]);
    for label in ["Underline", "Strikethrough", "Superscript", "Subscript", "Small caps", "Hidden"] {
        assert_eq!(check(&h, label), Some(Toggled::Mixed), "{label}");
    }
    assert_eq!(check(&h, "All caps"), Some(Toggled::False));
    for n in 0..6 {
        page(&mut h, n);
    }
    click(&mut h, Role::Button, "OK");
    assert_eq!((both(&h), h.state().session.undo_depth()), (was, undo));
}

/// Showing any page changes nothing: the Position page's boxes held 25 pt spacing to 20.
#[test]
fn looking_through_the_pages_changes_nothing() {
    let mut a = crate::WordApp::new(Session::new(Document::from_text("One")), crate::Services::default());
    a.run("select.all", json!({})).unwrap();
    a.run("format.set", json!({"props": {"spacing": 25, "underline": "longDash", "position": 12.25, "kern": 0.25, "sizeCs": 9}})).unwrap();
    a.run("ui.dialog", json!({"name": "font"})).unwrap();
    let (doc, undo) = (a.session.doc.clone(), a.session.undo_depth());
    let mut h = harness(a);
    for n in 0..6 {
        page(&mut h, n);
        h.key_press(egui::Key::Tab);
        frames(&mut h, 2);
    }
    click(&mut h, Role::Button, "OK");
    assert_eq!((&h.state().session.doc, h.state().session.undo_depth()), (&doc, undo));
}

/// A click on a half-filled box turns the setting on for all, a second one off: the box used to be
/// empty, so what some of the text had couldn't be taken from it.
#[test]
fn a_half_filled_box_goes_on_then_off() {
    let mut h = over(json!({"smallCaps": true, "strike": true, "vertAlign": "subscript", "hidden": true}));
    click(&mut h, Role::CheckBox, "Small caps");
    assert_eq!(check(&h, "Small caps"), Some(Toggled::True));
    click(&mut h, Role::CheckBox, "Hidden");
    click(&mut h, Role::CheckBox, "Hidden");
    assert_eq!(check(&h, "Hidden"), Some(Toggled::False));
    click(&mut h, Role::CheckBox, "Superscript");
    assert_eq!((check(&h, "Superscript"), check(&h, "Subscript")), (Some(Toggled::True), Some(Toggled::False)), "one or the other");
    click(&mut h, Role::Button, "OK");
    for c in both(&h) {
        assert_eq!((c.small_caps, c.hidden, c.vert_align), (Some(true), Some(false), Some(VertAlign::Superscript)));
    }
    assert_eq!(both(&h).map(|c| c.strike.unwrap_or(false)), [true, false], "left alone");
}

/// Values that differ show blank; no underline, no border and no shading can be picked for all.
#[test]
fn values_that_differ_are_blank_until_set() {
    let mut h = over(json!({"spacing": 2, "kern": 14, "underline": "wave", "shading": [0, 255, 0],
        "border": {"style": "single", "width": 1.0, "color": null, "space": 0.0}}));
    page(&mut h, 1);
    let by = h.get_all_by_role(Role::TextInput).find(|n| n.accesskit_node().label().as_deref() == Some("By:")).unwrap().accesskit_node().value();
    assert_eq!(by.as_deref(), Some(""));
    page(&mut h, 5);
    click(&mut h, Role::Button, "None");
    page(&mut h, 4);
    click(&mut h, Role::Button, "None");
    page(&mut h, 0);
    click(&mut h, Role::CheckBox, "Underline");
    click(&mut h, Role::CheckBox, "Underline");
    click(&mut h, Role::Button, "OK");
    let [one, two] = both(&h);
    assert_eq!((one.spacing, one.kern, two.spacing, two.kern), (Some(2.0), Some(14.0), None, None));
    for c in [one, two] {
        assert_eq!((c.border, c.shading, c.underline), (None, None, Some(Underline::None)), "{c:?}");
    }
}

/// Reset goes back to the formatting the text had, half-filled boxes and all.
#[test]
fn reset_brings_back_what_differed() {
    let mut h = over(json!({"smallCaps": true, "spacing": 2}));
    let was = both(&h);
    for _ in 0..2 {
        click(&mut h, Role::CheckBox, "Small caps");
        click(&mut h, Role::CheckBox, "Hidden");
        click(&mut h, Role::Button, "Reset");
        assert_eq!((check(&h, "Small caps"), check(&h, "Hidden")), (Some(Toggled::Mixed), Some(Toggled::False)));
    }
    click(&mut h, Role::Button, "OK");
    assert_eq!(both(&h), was);
}
