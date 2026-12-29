//! File › Info › Advanced Properties in the window.

use doc4me_engine::Session;
use egui::accesskit::Role;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use serde_json::{Value, json};

use crate::window_app::harness;
use crate::window_rig::{Window, frames};

fn opened(custom: Value, linked: &[(&str, &str)]) -> Window {
    let mut a = crate::WordApp::new(Session::new(doc4me_doc::Document::from_text("Report")), crate::Services::default());
    a.run("file.properties", json!({"custom": custom})).unwrap();
    for (name, bookmark) in linked {
        let p = a.session.doc.custom_props.iter_mut().find(|p| p.name == *name).unwrap();
        p.link_target = Some(bookmark.to_string());
    }
    a.run("ui.backstage", json!({"value": true, "page": "info"})).unwrap();
    let mut h = harness(a);
    frames(&mut h, 4);
    press(&mut h, "Advanced Properties…");
    assert!(h.state().dialog.is_some());
    h
}

fn press(h: &mut Window, label: &str) {
    h.get_by_role_and_label(Role::Button, label).click();
    frames(h, 4);
}

fn put(h: &mut Window, label: &str, text: &str) {
    h.get_by_role_and_label(Role::TextInput, label).focus();
    frames(h, 2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get_by_role_and_label(Role::TextInput, label).type_text(text);
    frames(h, 3);
}

fn props(h: &Window) -> Vec<(String, String)> {
    h.state().session.doc.custom_props.iter().map(|p| (p.name.clone(), p.value.clone())).collect()
}

#[test]
fn properties_are_added_changed_and_deleted_as_one_step() {
    let mut h = opened(json!({"Owner": "Mira", "Status": "draft"}), &[]);
    let (was, undo) = (props(&h), h.state().session.undo_depth());
    put(&mut h, "Name:", "Reviewer");
    put(&mut h, "Value:", "สมชาย");
    press(&mut h, "Add");
    // A name in use, in any case, changes that one.
    put(&mut h, "Name:", "status");
    put(&mut h, "Value:", "final");
    press(&mut h, "Add");
    press(&mut h, "Reviewer = สมชาย");
    put(&mut h, "Value:", "Ada");
    press(&mut h, "Modify");
    press(&mut h, "Owner = Mira");
    press(&mut h, "Delete");
    assert_eq!(props(&h), was, "nothing yet");
    press(&mut h, "OK");
    assert!(h.state().dialog.is_none());
    assert_eq!(props(&h), [("Status".into(), "final".into()), ("Reviewer".into(), "Ada".into())]);
    assert_eq!(h.state().session.undo_depth(), undo + 1);
    assert!(h.state().session.dirty);
    h.state_mut().run("edit.undo", json!({})).unwrap();
    assert_eq!(props(&h), was);
}

/// Refusals are shown and leave the list alone; Cancel drops the edits, and OK without any isn't a step.
#[test]
fn a_nameless_property_is_refused_and_cancel_keeps_the_document() {
    let mut h = opened(json!({"Status": "draft"}), &[]);
    let undo = h.state().session.undo_depth();
    put(&mut h, "Name:", "  ");
    press(&mut h, "Add");
    let said = h.get_by_label_contains("Property names are");
    assert_eq!(said.accesskit_node().live(), egui::accesskit::Live::Assertive);
    put(&mut h, "Name:", &"x".repeat(300));
    assert_eq!(h.get_by_role_and_label(Role::TextInput, "Name:").value().unwrap().len(), 255);
    press(&mut h, "Status = draft");
    press(&mut h, "Delete");
    h.get_by_label("This document has no custom properties.");
    for label in ["Modify", "Delete"] {
        assert!(h.get_by_role_and_label(Role::Button, label).accesskit_node().is_disabled());
    }
    press(&mut h, "Cancel");
    assert!(h.state().dialog.is_none());
    press(&mut h, "Advanced Properties…");
    press(&mut h, "OK");
    assert_eq!((props(&h), h.state().session.undo_depth()), (vec![("Status".into(), "draft".into())], undo));
}

/// A new name keeps the bookmark the property is linked to, in the saved file too.
#[test]
fn a_renamed_property_keeps_its_link() {
    for name in ["Renamed", "status", "Taken"] {
        let mut h = opened(json!({"Status": "draft", "Taken": "x"}), &[("Status", "Here"), ("Taken", "There")]);
        press(&mut h, "Status = draft");
        put(&mut h, "Name:", name);
        press(&mut h, "Modify");
        press(&mut h, "OK");
        let doc = &h.state().session.doc;
        let p = doc.custom_props.iter().find(|p| p.name == name).unwrap();
        assert_eq!((p.value.as_str(), p.link_target.as_deref()), ("draft", Some("Here")));
        assert_eq!(doc.custom_props.len(), if name == "Taken" { 1 } else { 2 });
        let bytes = doc4me_engine::io::save_bytes("a.docx", doc).unwrap();
        assert_eq!(doc4me_engine::io::open_bytes("a.docx", &bytes).unwrap().custom_props, doc.custom_props);
    }
}
