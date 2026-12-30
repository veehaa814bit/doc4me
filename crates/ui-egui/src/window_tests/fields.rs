//! Boxes outside the page: what is typed in them is applied, kept or dropped as Word does, and
//! shortcuts go on working while one has the keyboard.

use egui::accesskit::Role;
use egui_kittest::kittest::Queryable as _;
use serde_json::json;

use crate::window_app::{app, harness};
use crate::window_rig::{Window, frames};

fn click(h: &mut Window, role: Role, label: &str) {
    h.get_by_role_and_label(role, label).click();
    frames(h, 3);
}

fn retype(h: &mut Window, text: &str) {
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    frames(h, 2);
    h.event(egui::Event::Text(text.into()));
    frames(h, 2);
}

fn on_tab(mut a: crate::WordApp, tab: &str) -> Window {
    a.run("ui.tab", json!({"tab": tab})).unwrap();
    let mut h = harness(a);
    frames(&mut h, 5);
    h
}

fn grid(h: &Window) -> Vec<f32> {
    h.state().session.doc.body.iter().find_map(|b| b.as_table()).unwrap().grid.clone()
}

fn first_alt(a: &crate::WordApp) -> Option<String> {
    a.session.doc.body.iter().filter_map(|b| b.as_para()).flat_map(|p| p.objects.iter()).map(|o| o.alt_text().to_string()).next()
}

/// A cell across several columns shows and changes the same width; tabbing through changes nothing.
#[test]
fn a_merged_cells_width_box_shows_what_it_sets() {
    let mut a = app();
    a.run("file.options", json!({"units": "points"})).unwrap();
    a.run("insert.table", json!({"rows": 2, "cols": 3})).unwrap();
    a.run("table.columnWidth", json!({"width": 70.123})).unwrap();
    let (path, _, _) = a.session.sel.focus.path.cell().unwrap();
    a.session.doc.table_mut(doc4me_doc::StoryRef::Body, &path).unwrap().merge(0, 0, 0, 1);
    let mut h = on_tab(a, "Table Layout");
    let (before, undo) = (grid(&h), h.state().session.undo_depth());
    click(&mut h, Role::SpinButton, "Width:");
    h.key_press(egui::Key::Tab);
    frames(&mut h, 3);
    assert_eq!((grid(&h), h.state().session.undo_depth()), (before, undo), "leaving the box as it was changes nothing");
    let value = h.get_by_role_and_label(Role::SpinButton, "Width:").value().unwrap_or_default();
    assert!(value.starts_with("70.12"), "the first column's width: {value}");
}

/// Escape drops what was typed in a size box.
#[test]
fn escape_leaves_a_size_box_without_applying_it() {
    let mut a = app();
    a.run("insert.shape", json!({"kind": "rectangle", "width": 100.0, "height": 50.0})).unwrap();
    let mut h = on_tab(a, "Shape Format");
    let undo = h.state().session.undo_depth();
    let before = doc4me_engine::cmd::objects::selected_size(&mut h.state_mut().session);
    assert!(before.is_some());
    click(&mut h, Role::SpinButton, "Width:");
    retype(&mut h, "3");
    h.key_press(egui::Key::Escape);
    frames(&mut h, 4);
    assert_eq!(doc4me_engine::cmd::objects::selected_size(&mut h.state_mut().session), before);
    assert_eq!(h.state().session.undo_depth(), undo);
}

/// The glow's size in the Shape pane: Enter applies what was typed, Escape drops it.
#[test]
fn an_effect_box_takes_enter_and_drops_escape() {
    let mut a = app();
    a.run("insert.shape", json!({"kind": "rectangle", "width": 100.0, "height": 50.0})).unwrap();
    a.run("shape.effects", json!({"glow": 8.0})).unwrap();
    a.run("view.objectPane", json!({"value": true})).unwrap();
    let mut h = on_tab(a, "Home");
    let glow = |h: &Window| match doc4me_engine::cmd::objects::selected(&h.state().session) {
        Some((_, doc4me_doc::para::InlineObject::Shape { effects, .. })) => effects.glow.map(|g| g.size),
        _ => None,
    };
    h.get_by_label("Shape Styles").click();
    frames(&mut h, 20);
    for (typed, key, want) in [("20", egui::Key::Escape, 8.0), ("20", egui::Key::Enter, 20.0)] {
        click(&mut h, Role::SpinButton, "Glow size");
        retype(&mut h, typed);
        h.key_press(key);
        frames(&mut h, 4);
        assert_eq!(glow(&h), Some(want), "{key:?}");
    }
}

/// Shortcuts pressed while a ribbon box has the keyboard run and give the keyboard back to the page.
#[test]
fn a_shortcut_in_a_ribbon_box_runs_and_returns_to_the_page() {
    let mut a = app();
    a.run("text.insert", json!({"text": "One two"})).unwrap();
    a.run("select.all", json!({})).unwrap();
    let mut h = on_tab(a, "Layout");
    let label = "Before:";
    let bold = |h: &Window| h.state().session.doc.body[0].as_para().unwrap().runs[0].props.bold;
    h.get_by_role_and_label(Role::SpinButton, label).click();
    frames(&mut h, 3);
    assert!(!h.state().canvas.focused, "the box has the keyboard");
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::B);
    frames(&mut h, 4);
    assert_eq!(bold(&h), Some(true));
    assert!(h.state().canvas.focused, "the page has the keyboard again");
}

/// In a pane's box Save works, with what is being typed there; the keys that edit the box or the text don't touch the document.
#[test]
fn a_pane_box_keeps_editing_keys_and_passes_save_on() {
    let dir = std::env::temp_dir().join(format!("doc4me-pane-box-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("Kept.docx");
    let mut a = app();
    a.run("text.insert", json!({"text": "One two"})).unwrap();
    a.run("file.save", json!({"path": path.to_string_lossy()})).unwrap();
    a.run("text.insert", json!({"text": " three"})).unwrap();
    a.run("insert.shape", json!({"kind": "ellipse"})).unwrap();
    a.session.view.alt_text_pane = true;
    let mut h = harness(a);
    frames(&mut h, 5);
    click(&mut h, Role::MultilineTextInput, "Description:");
    h.event(egui::Event::Text("Round".into()));
    frames(&mut h, 2);
    assert!(!h.state().canvas.focused, "the pane's box has the keyboard");
    let bold = |h: &Window| h.state().session.doc.body[0].as_para().unwrap().runs[0].props.bold;
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::B);
    frames(&mut h, 3);
    assert_ne!(bold(&h), Some(true), "Bold is not for the box");
    assert!(h.state().session.dirty);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::S);
    frames(&mut h, 5);
    assert!(!h.state().session.dirty, "Ctrl+S saved the document");
    let mut back = app();
    back.run("file.open", json!({"path": path.to_string_lossy()})).unwrap();
    assert_eq!(first_alt(&back).as_deref(), Some("Round"));
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Alt text still being typed is in the file Save writes.
#[test]
fn saving_keeps_alt_text_still_being_typed() {
    let mut a = app();
    a.run("insert.shape", json!({"kind": "ellipse"})).unwrap();
    a.session.view.alt_text_pane = true;
    let mut h = harness(a);
    frames(&mut h, 4);
    click(&mut h, Role::MultilineTextInput, "Description:");
    h.event(egui::Event::Text("A round shape".into()));
    frames(&mut h, 2);
    let dir = std::env::temp_dir().join(format!("doc4me-alt-draft-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("Alt.docx");
    h.state_mut().run("file.save", json!({"path": path.to_string_lossy()})).unwrap();
    let mut back = app();
    back.run("file.open", json!({"path": path.to_string_lossy()})).unwrap();
    assert_eq!(first_alt(&back).as_deref(), Some("A round shape"));
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Quitting asks about alt text still being typed, by the window's close button and by Quit.
#[test]
fn quitting_asks_about_alt_text_still_being_typed() {
    for by_command in [false, true] {
        let mut a = app();
        a.run("insert.shape", json!({"kind": "ellipse"})).unwrap();
        a.session.dirty = false;
        a.session.view.alt_text_pane = true;
        let mut h = harness(a);
        frames(&mut h, 4);
        click(&mut h, Role::MultilineTextInput, "Description:");
        h.event(egui::Event::Text("A round shape".into()));
        frames(&mut h, 2);
        assert!(!h.state().session.dirty, "still being typed");
        if by_command {
            let _ = h.state_mut().run("file.exit", json!({}));
        } else {
            assert!(!h.state_mut().close_requested());
        }
        frames(&mut h, 2);
        assert!(!h.state().quit_requested, "asks first");
        assert_eq!(first_alt(h.state()).as_deref(), Some("A round shape"));
        assert_eq!(h.state().dialog.as_ref().map(|d| d.name()), Some("saveChanges"), "{by_command}");
    }
}

/// Tabbing through a dialog's number boxes keeps values finer than the boxes show.
#[test]
fn tabbing_through_a_dialog_keeps_finer_values() {
    let mut a = app();
    a.run("text.insert", json!({"text": "One"})).unwrap();
    a.run("para.spacing", json!({"before": 7.123, "after": 3.456})).unwrap();
    a.run("ui.dialog", json!({"name": "paragraph"})).unwrap();
    let mut h = harness(a);
    frames(&mut h, 4);
    let read = |h: &Window| {
        let p = &h.state().session.doc.body[0].as_para().unwrap().props;
        (p.space_before, p.space_after)
    };
    let before = read(&h);
    for _ in 0..14 {
        h.key_press(egui::Key::Tab);
        frames(&mut h, 2);
    }
    h.get_by_role_and_label(Role::Button, "OK").click();
    frames(&mut h, 4);
    assert!(h.state().dialog.is_none(), "the dialog closed");
    assert_eq!(read(&h), before);
}

/// The boxes in the window that a screen reader would read without a name.
fn nameless(h: &Window) -> Vec<String> {
    use egui_kittest::kittest::{By, NodeT as _};
    let boxed =
        |role| matches!(role, Role::TextInput | Role::MultilineTextInput | Role::SpinButton | Role::EditableComboBox | Role::ComboBox | Role::Slider);
    h.query_all(By::new().predicate(move |n| boxed(n.role())))
        .filter(|n| n.accesskit_node().label().is_none_or(|l| l.trim().is_empty()))
        .map(|n| format!("{:?} {:?} at {:?}", n.accesskit_node().role(), n.value(), n.rect()))
        .collect()
}

/// Every box of the Options pages, the ribbon tabs and the common dialogs says what it is for.
#[test]
fn every_box_has_a_name() {
    let mut missing = Vec::new();
    for pane in doc4me_engine::cmd::options::PANES {
        let mut a = app();
        a.run("file.options", json!({"pane": pane})).unwrap();
        let mut h = harness(a);
        frames(&mut h, 3);
        missing.extend(nameless(&h).into_iter().map(|n| format!("Options {pane}: {n}")));
    }
    for (object, tabs) in [
        (None, &["Home", "Insert", "Draw", "Design", "Layout", "References", "Mailings", "Review", "View", "Developer"][..]),
        (Some(("insert.table", json!({"rows": 2, "cols": 2}))), &["Table Design", "Table Layout"][..]),
        (Some(("insert.shape", json!({"kind": "rectangle"}))), &["Shape Format"][..]),
        (Some(("insert.chart", json!({}))), &["Chart Design", "Chart Format"][..]),
    ] {
        for tab in tabs {
            let mut a = app();
            if let Some((id, params)) = &object {
                a.run(id, params.clone()).unwrap();
            }
            let h = on_tab(a, tab);
            missing.extend(nameless(&h).into_iter().map(|n| format!("{tab}: {n}")));
        }
    }
    for name in
        ["font", "paragraph", "pageSetup", "find", "replace", "tableProperties", "insertTable", "tabs", "columns", "borders", "link", "symbol"]
    {
        let mut a = app();
        a.run("insert.table", json!({"rows": 2, "cols": 2})).unwrap();
        a.run("ui.dialog", json!({"name": name})).unwrap();
        let mut h = harness(a);
        frames(&mut h, 3);
        assert!(h.state().dialog.is_some(), "{name}");
        missing.extend(nameless(&h).into_iter().map(|n| format!("{name}: {n}")));
    }
    assert!(missing.is_empty(), "{}", missing.join("\n"));
}

/// Every word the sources match a dialog's name with.
pub(crate) fn dialog_names() -> std::collections::BTreeSet<String> {
    let mut names = std::collections::BTreeSet::new();
    for file in std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/src")).unwrap().flatten() {
        let path = file.path();
        if !path.file_name().is_some_and(|n| n.to_string_lossy().starts_with("dialogs")) {
            continue;
        }
        let Ok(source) = std::fs::read_to_string(&path) else { continue };
        for line in source.lines().filter(|l| l.contains("=>") || l.contains("name ==") || l.trim_start().starts_with(['|', '"'])) {
            let words = line.split('"').skip(1).step_by(2);
            names.extend(words.filter(|w| !w.is_empty() && w.bytes().all(|b| b.is_ascii_alphanumeric())).map(str::to_string));
        }
    }
    names
}

/// So do the boxes of every other dialog, with something it can open for.
#[test]
fn every_box_of_every_dialog_has_a_name() {
    let mut missing = std::collections::BTreeSet::new();
    let mut seen = std::collections::BTreeSet::new();
    let objects = [
        ("insert.table", json!({"rows": 2, "cols": 2})),
        ("insert.shape", json!({"kind": "rectangle"})),
        ("insert.chart", json!({})),
        ("insert.smartArt", json!({})),
        ("text.insert", json!({"text": "Lanterns"})),
    ];
    for name in dialog_names() {
        for (id, params) in &objects {
            let mut a = app();
            a.run(id, params.clone()).unwrap();
            if a.run("ui.dialog", json!({"name": name})).is_err() || a.dialog.is_none() {
                continue;
            }
            let mut h = harness(a);
            frames(&mut h, 3);
            missing.extend(nameless(&h).into_iter().map(|n| format!("{name}: {n}")));
            seen.insert(name.clone());
            break;
        }
    }
    assert!(seen.len() > 60, "{seen:?}");
    assert!(missing.is_empty(), "{missing:#?}");
}

/// What is drawn off the window's sides, or without a place, when it is laid out from the right.
fn astray(h: &Window) -> Vec<String> {
    use egui_kittest::kittest::{By, NodeT as _};
    let screen = h.ctx.content_rect();
    let shown = |role| matches!(role, Role::Button | Role::CheckBox | Role::RadioButton | Role::ComboBox | Role::TextInput | Role::Tab);
    h.query_all(By::new().predicate(move |n| shown(n.role())))
        .filter(|n| {
            let r = n.rect();
            // The ribbon's row scrolls sideways.
            let ribbon = !h.state().ui.backstage && r.is_finite() && r.max.y < 170.0;
            (ribbon && r.min.x < -1500.0) || !ribbon && (!r.is_finite() || r.min.x < screen.min.x - 1.0 || r.max.x > screen.max.x + 1.0)
        })
        .map(|n| format!("{:?} {:?} at {:?}", n.accesskit_node().role(), n.accesskit_node().label(), n.rect()))
        .collect()
}

/// Laid out from the right, every dialog and page of Options stays in the window, and its boxes
/// keep their names.
#[test]
fn a_mirrored_window_keeps_everything_in_view_and_named() {
    let arabic = || {
        let mut a = app();
        a.run("ui.language", json!({"value": "ar"})).unwrap();
        a.run("insert.table", json!({"rows": 2, "cols": 2})).unwrap();
        a
    };
    let mut wrong = std::collections::BTreeSet::new();
    let mut look = |name: &str, a: crate::WordApp| {
        let mut h = harness(a);
        frames(&mut h, 5);
        assert!(h.ctx.global_style().right_to_left, "{name}");
        wrong.extend(nameless(&h).into_iter().chain(astray(&h)).map(|n| format!("{name}: {n}")));
    };
    for name in dialog_names() {
        let mut a = arabic();
        if a.run("ui.dialog", json!({"name": name})).is_ok() && a.dialog.is_some() {
            look(&name, a);
        }
    }
    for pane in doc4me_engine::cmd::options::PANES {
        let mut a = arabic();
        a.run("file.options", json!({"pane": pane})).unwrap();
        look(pane, a);
    }
    for tab in ["Insert", "Design", "Layout", "References", "Review", "View", "Table Design", "Table Layout"] {
        let mut a = arabic();
        a.run("ui.tab", json!({"tab": tab})).unwrap();
        look(tab, a);
    }
    for page in ["home", "new", "open", "saveAs", "info", "print", "export"] {
        let mut a = arabic();
        a.run("ui.backstage", json!({"value": true, "page": page})).unwrap();
        look(page, a);
    }
    crate::i18n::set_current(crate::i18n::Lang::EN);
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// Boxes that share a dialog's row take their own column's heading.
#[test]
fn boxes_take_the_name_beside_or_over_them() {
    let mut a = app();
    a.run("ui.dialog", json!({"name": "borders"})).unwrap();
    let mut h = harness(a);
    frames(&mut h, 3);
    assert_eq!(h.get_by_role_and_label(Role::ComboBox, "Style:").value().as_deref(), Some("Single"));
    let mut a = app();
    a.run("ui.dialog", json!({"name": "pageSetup"})).unwrap();
    let mut h = harness(a);
    frames(&mut h, 3);
    for (side, value) in [("Top:", "1.00\""), ("Left:", "1.00\""), ("Gutter:", "0.00\"")] {
        assert_eq!(h.get_by_role_and_label(Role::TextInput, side).value().as_deref(), Some(value), "{side}");
    }
}

/// Closing the window or quitting asks about alt text still being typed, and keeps it.
#[test]
fn closing_asks_about_text_still_being_typed_in_a_pane() {
    for quit in [false, true] {
        let mut a = app();
        a.run("insert.shape", json!({"kind": "ellipse"})).unwrap();
        a.session.view.alt_text_pane = true;
        let mut h = harness(a);
        frames(&mut h, 4);
        h.state_mut().session.dirty = false;
        click(&mut h, Role::MultilineTextInput, "Description:");
        h.event(egui::Event::Text("A round shape".into()));
        frames(&mut h, 2);
        if quit {
            // A script is told; it may force the quit.
            assert!(h.state_mut().run("ui.quit", json!({})).is_err_and(|e| e.contains("unsaved")));
        } else {
            assert!(!h.state_mut().close_requested(), "the window stays");
        }
        frames(&mut h, 3);
        let a = h.state();
        assert_eq!(a.dialog.as_ref().map(|d| d.name()), (!quit).then_some("saveChanges"), "quit: {quit}");
        assert!(!a.quit_requested, "quit: {quit}");
        assert_eq!(first_alt(a).as_deref(), Some("A round shape"), "quit: {quit}");
    }
}
