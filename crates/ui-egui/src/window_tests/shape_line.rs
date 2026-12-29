//! The Line section of the Shape pane, and the dashes of Shape Outline.

use doc4me_doc::connector::{LineCap, LineDash};
use egui::accesskit::Role;
use egui_kittest::kittest::Queryable as _;
use serde_json::json;

use super::*;
use crate::window_app::{app, harness};
use crate::window_rig::{Window, frames};

fn shapes(h: &Window) -> Vec<(bool, f32, LineDash, LineCap)> {
    let para = h.state().session.doc.body.first().and_then(|b| b.as_para()).unwrap();
    let read = |off: usize| match para.object_at(off) {
        Some(InlineObject::Shape { stroke, stroke_width, extra, .. }) => Some((stroke.is_some(), *stroke_width, extra.dash.clone(), extra.cap)),
        _ => None,
    };
    para.object_offsets().into_iter().filter_map(read).collect()
}

fn choose(h: &mut Window, label: &str) {
    h.get_by_label(label).click();
    frames(h, 3);
}

/// The window with the Shape pane's Line section open.
fn line_section(mut a: crate::WordApp) -> Window {
    a.run("view.formatShapePane", json!({"value": true})).unwrap();
    let mut h = harness(a);
    frames(&mut h, 4);
    let section = h.query_all_by_label("Line").last().expect("the pane has a Line section");
    section.click();
    frames(&mut h, 20);
    h
}

/// Two shapes: the first dashed with no outline, the second a text box; both selected.
fn two() -> crate::WordApp {
    let mut a = app();
    a.run("insert.shape", json!({"kind": "rectangle"})).unwrap();
    a.run("shape.outline", json!({"color": null, "dash": "lgDash"})).unwrap();
    let end = a.session.doc.end_of(doc4me_doc::StoryRef::Body);
    a.run("caret.set", json!({"pos": end})).unwrap();
    a.run("insert.textBox", json!({"text": "Mixed"})).unwrap();
    a.run("select.objects", json!({"index": 0})).unwrap();
    a.run("select.addObject", json!({"index": 1})).unwrap();
    a
}

/// No line and Solid line of the pane go to every selected shape, and shapes that differ show
/// neither.
#[test]
fn no_line_and_solid_line_go_to_every_selected_shape() {
    let a = two();
    let line = current(&a).unwrap();
    assert_eq!((line.on, line.dash.clone(), line.cap), (None, None, Some(LineCap::Flat)), "{line:?}");
    let mut h = line_section(a);
    choose(&mut h, "No line");
    assert_eq!(shapes(&h).iter().map(|s| s.0).collect::<Vec<_>>(), [false, false]);
    assert!(h.query_by_label("Dash type").is_none(), "nothing to set without a line");
    choose(&mut h, "Solid line");
    assert_eq!(shapes(&h).iter().map(|s| s.0).collect::<Vec<_>>(), [true, true]);
}

/// The boxes of the section show the shape's own line, a dash of any kind among them, and showing
/// them changes nothing.
#[test]
fn the_pane_shows_and_sets_width_dashes_and_ends() {
    let mut a = app();
    a.run("insert.shape", json!({"kind": "rectangle"})).unwrap();
    a.run("shape.outline", json!({"color": "1F4E79", "width": 90.5, "dash": "sysDashDotDot", "cap": "rnd"})).unwrap();
    let (doc, undo) = (a.session.doc.clone(), a.session.undo_depth());
    let mut h = line_section(a);
    assert!(h.state().session.doc == doc, "showing the pane changes nothing");
    assert_eq!(h.state().session.undo_depth(), undo);

    h.get_by_role_and_label(Role::ComboBox, "Dash type").click();
    frames(&mut h, 3);
    choose(&mut h, "Long Dash Dot Dot");
    h.get_by_role_and_label(Role::ComboBox, "Cap type").click();
    frames(&mut h, 3);
    choose(&mut h, "Square");
    assert_eq!(shapes(&h), [(true, 72.0, LineDash::LongDashDotDot, LineCap::Square)]);

    h.get_by_role_and_label(Role::SpinButton, "Line width").click();
    frames(&mut h, 3);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.event(egui::Event::Text("3.25".into()));
    frames(&mut h, 2);
    h.key_press(egui::Key::Enter);
    frames(&mut h, 3);
    assert_eq!(shapes(&h).first().map(|s| s.1), Some(3.25));
    assert_eq!(h.state().session.undo_depth(), undo + 3, "one step each");
}

/// Dashes of the file's own stay until another kind is picked.
#[test]
fn dashes_of_the_files_own_are_no_kind_in_the_list() {
    let mut a = app();
    a.run("insert.shape", json!({"kind": "rectangle"})).unwrap();
    for name in DASHES.map(|d| d.1) {
        a.run("shape.outline", json!({"dash": name})).unwrap();
        assert_eq!(current(&a).unwrap().dash.as_ref().and_then(dash_name), Some(name));
    }
    let custom = LineDash::Custom(vec![(100_000, 100_000)]);
    assert_eq!(dash_name(&custom), None);
}

/// A drawing canvas has a border to set, with no dashes or ends, and can be fitted to its drawing.
#[test]
fn a_drawing_canvas_has_its_own_pane() {
    let mut a = app();
    a.run("insert.canvas", json!({"width": 300, "height": 200})).unwrap();
    let mut h = line_section(a);
    choose(&mut h, "Solid line");
    let line = current(h.state()).unwrap();
    assert_eq!((line.on, line.shapes), (Some(true), false));
    assert!(h.query_by_role_and_label(Role::SpinButton, "Line width").is_some());
    assert!(h.query_by_label("Dash type").is_none());
}
