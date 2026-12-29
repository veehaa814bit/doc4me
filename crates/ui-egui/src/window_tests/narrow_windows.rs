//! Narrow windows and panes: what doesn't fit goes away or gets shorter, and nothing lies over
//! another control or outside.

use doc4me_doc::Document;
use doc4me_engine::Session;
use egui::accesskit::Role;
use egui::containers::panel::PanelState;
use egui::{Event, Modifiers, PointerButton, Rect, pos2, vec2};
use egui_kittest::kittest::{By, NodeT as _, Queryable as _};
use serde_json::json;

use crate::WordApp;
use crate::window_app::harness;
use crate::window_rig::{BuildApp as _, Window, builder, frames};

fn app(text: &str) -> WordApp {
    WordApp::new(Session::new(Document::from_text(text)), crate::Services::default())
}

/// The controls drawn in the part of the window that `inside` says, with their names.
fn controls(h: &Window, inside: impl Fn(Rect) -> bool) -> Vec<(String, Rect)> {
    let control = |r: Role| {
        matches!(
            r,
            Role::Button
                | Role::CheckBox
                | Role::Switch
                | Role::TextInput
                | Role::MultilineTextInput
                | Role::ComboBox
                | Role::RadioButton
                | Role::Label
        )
    };
    h.query_all(By::new())
        .filter(|n| control(n.accesskit_node().role()) && n.accesskit_node().raw_bounds().is_some())
        .map(|n| (n.accesskit_node().label().unwrap_or_default(), n.rect()))
        .filter(|(_, r)| inside(*r))
        .collect()
}

/// None of the controls lies outside `width`, or over another.
fn apart(what: &str, controls: &[(String, Rect)], width: f32) {
    assert!(controls.len() > 4, "{what}: {controls:?}");
    for (i, (name, r)) in controls.iter().enumerate() {
        assert!(r.min.x >= -0.5 && r.max.x <= width + 0.5, "{what}: {name} outside, {r:?}");
        for (other, q) in &controls[i + 1..] {
            let both = r.intersect(*q);
            assert!(both.width() <= 2.0 || both.height() <= 2.0, "{what}: {name} {r:?} over {other} {q:?}");
        }
    }
}

#[test]
fn the_title_bar_fits_a_narrow_window() {
    for width in [600.0, 720.0, 960.0] {
        let mut a = app("Hello");
        a.session.file_name = Some("A rather long name for a document that is open here.docx".into());
        let mut h = builder().with_size(vec2(width, 700.0)).build_app(a);
        frames(&mut h, 6);
        let bar: Vec<_> = controls(&h, |r| r.max.y < 40.0).into_iter().filter(|(name, _)| !name.contains("rather long")).collect();
        apart(&format!("title bar at {width}"), &bar, width);
    }
}

/// A message, long or not, has room of its own among the status bar's items.
#[test]
fn the_status_bar_fits_a_narrow_window() {
    let message =
        "Couldn't open /home/somebody/Documents/A folder with a long name/Another folder/quarterly report final.docx: No such file or directory";
    for width in [480.0, 600.0, 683.0, 760.0, 1440.0] {
        for (language, said) in [("en", false), ("en", true), ("th", true), ("de", true), ("ru", false)] {
            let mut a = app("Hello there");
            a.run("ui.language", json!({"value": language})).unwrap();
            a.run("review.trackChanges", json!({"value": true})).unwrap();
            a.run("text.overtype", json!({"value": true})).unwrap();
            if said {
                a.status(message);
            }
            let mut h = builder().with_size(vec2(width, 700.0)).build_app(a);
            frames(&mut h, 6);
            let bar: Vec<_> = controls(&h, |r| r.min.y > 667.0).into_iter().filter(|(_, r)| r.width() > 0.0).collect();
            apart(&format!("status bar at {width} in {language}"), &bar, width);
        }
    }
}

/// A pane dragged as narrow as it goes still shows all of its controls inside itself.
#[test]
fn a_narrow_pane_keeps_its_controls_inside() {
    for (command, key, left) in [
        ("view.navigationPane", "navigation", true),
        ("edit.clipboardPane", "clipboard", true),
        ("view.stylesPane", "styles", false),
        ("view.commentsPane", "comments", false),
        ("view.formatPane", "formatting", false),
        ("view.accessibilityPane", "accessibility", false),
    ] {
        let mut a = app("Hello");
        a.run("select.all", json!({})).unwrap();
        a.run("edit.copy", json!({})).unwrap();
        a.run(command, json!({"value": true})).unwrap();
        let mut h = harness(a);
        frames(&mut h, 4);
        let id = egui::Id::new((key, left));
        let pane = |h: &Window| PanelState::load(&h.ctx, id).unwrap().outer_rect;
        let r = pane(&h);
        let from = pos2(if left { r.right() - 1.0 } else { r.left() + 1.0 }, r.center().y);
        let to = from + vec2(if left { -400.0 } else { 400.0 }, 0.0);
        h.event(Event::PointerMoved(from));
        h.step();
        h.event(Event::PointerButton { pos: from, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
        h.step();
        for _ in 0..3 {
            h.event(Event::PointerMoved(to));
            h.step();
        }
        h.event(Event::PointerButton { pos: to, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
        frames(&mut h, 4);
        let now = pane(&h);
        assert!(now.width() <= r.width() && now.width() > 90.0, "{key}: {now:?}");
        // What begins inside the pane ends there too (the page's own parts begin beside it).
        let out: Vec<_> =
            controls(&h, |q| now.y_range().contains(q.center().y) && now.x_range().contains(q.min.x + 0.5) && q.max.x > now.max.x + 1.0)
                .into_iter()
                .filter(|(_, q)| !left || q.min.x < now.max.x - 2.0)
                .collect();
        assert!(out.is_empty(), "{key} {now:?}: {out:?}");
    }
}
