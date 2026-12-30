//! What Enter and Escape do in a dialog, whichever of its controls has the keyboard.

use egui::accesskit::Role;
use egui::{Key, Modifiers};
use egui_kittest::kittest::{By, NodeT as _, Queryable as _};
use serde_json::json;

use crate::window_app::{app, harness};
use crate::window_rig::{Window, frames};

fn open(name: &str) -> Option<Window> {
    let mut a = app();
    a.autosave = false;
    a.run("text.insert", json!({"text": "Lanterns"})).unwrap();
    a.run("insert.table", json!({"rows": 2, "cols": 2})).unwrap();
    a.run("table.setCell", json!({"row": 0, "col": 0, "text": "Oil"})).ok();
    if a.run("ui.dialog", json!({"name": name})).is_err() || a.dialog.is_none() {
        return None;
    }
    let mut h = harness(a);
    frames(&mut h, 4);
    Some(h)
}

fn press(h: &mut Window, key: Key) {
    h.key_press(key);
    frames(h, 4);
}

/// Enter on Cancel cancels: the dialog closes and the document is as it was.
#[test]
fn enter_on_cancel_cancels() {
    let mut wrong = Vec::new();
    let mut tried = 0;
    for name in crate::window_fields::dialog_names() {
        let Some(mut h) = open(&name) else { continue };
        let cancel = By::new().predicate(|n| n.role() == Role::Button && n.label().as_deref() == Some("Cancel"));
        let Some(button) = h.query_all(cancel).last() else { continue };
        button.focus();
        frames(&mut h, 2);
        let (rev, undo, title) = (h.state().session.rev(), h.state().session.undo_depth(), h.state().dialog.as_ref().map(|d| d.name()));
        press(&mut h, Key::Enter);
        tried += 1;
        let a = h.state();
        if a.session.rev() != rev || a.session.undo_depth() != undo {
            wrong.push(format!("{name}: changed the document"));
        } else if a.dialog.as_ref().map(|d| d.name()) == title {
            wrong.push(format!("{name}: stays open"));
        }
    }
    assert!(tried > 60, "{tried}");
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// Enter on a check box is the dialog's OK, not a click on the box.
#[test]
fn enter_on_a_check_box_leaves_it() {
    let mut h = open("wordCount").unwrap();
    let before = h.state().session.prefs.clone();
    h.query_all(By::new().role(Role::CheckBox)).next().unwrap().focus();
    frames(&mut h, 2);
    press(&mut h, Key::Enter);
    assert!(h.state().session.prefs == before);

    let mut h = open("columns").unwrap();
    h.get_by_role_and_label(Role::CheckBox, "Line between").focus();
    frames(&mut h, 2);
    press(&mut h, Key::Enter);
    assert!(h.state().dialog.is_none(), "OK");
    assert!(!h.state().session.doc.sections().iter().any(|(_, s)| s.columns.separator), "the box was not ticked");
}

/// Escape closes an open list and leaves the dialog; the next one closes that.
#[test]
fn escape_closes_a_list_before_the_dialog() {
    for name in ["pageSetup", "borders", "columns", "font"] {
        let mut h = open(name).unwrap();
        h.query_all(By::new().role(Role::ComboBox)).next().unwrap().click();
        frames(&mut h, 3);
        assert!(egui::Popup::is_any_open(&h.ctx), "{name}: the list is open");
        press(&mut h, Key::Escape);
        assert!(!egui::Popup::is_any_open(&h.ctx), "{name}: the list is closed");
        assert!(h.state().dialog.is_some(), "{name}: the dialog stays");
        press(&mut h, Key::Escape);
        assert!(h.state().dialog.is_none(), "{name}");
    }
}

/// Enter in a box of several lines starts a line in it.
#[test]
fn enter_starts_a_line_in_a_box_of_several() {
    let mut tried = Vec::new();
    for name in crate::window_fields::dialog_names() {
        let Some(mut h) = open(&name) else { continue };
        let lines = || By::new().predicate(|n| n.role() == Role::MultilineTextInput && !n.is_disabled());
        let Some(field) = h.query_all(lines()).next() else { continue };
        field.focus();
        frames(&mut h, 2);
        h.key_press_modifiers(egui::Modifiers::COMMAND, Key::A);
        frames(&mut h, 2);
        h.event(egui::Event::Text("One".into()));
        frames(&mut h, 2);
        press(&mut h, Key::Enter);
        assert!(h.state().dialog.is_some(), "{name} stays open");
        h.event(egui::Event::Text("Two".into()));
        frames(&mut h, 2);
        assert_eq!(h.query_all(lines()).next().unwrap().value().as_deref(), Some("One\nTwo"), "{name}");
        tried.push(name);
    }
    assert!(tried.iter().any(|n| n == "envelopes"), "{tried:?}");
}

/// A dialog opens with its first box ready to be typed over, and Enter there is its OK.
#[test]
fn a_dialog_opens_in_its_first_box() {
    let mut h = open("bookmark").unwrap();
    h.event(egui::Event::Text("Wick".into()));
    frames(&mut h, 2);
    assert_eq!(h.get_by_role_and_label(Role::TextInput, "Bookmark name:").value().as_deref(), Some("Wick"));
    let mut h = open("goto").unwrap();
    let rev = h.state().session.rev();
    h.event(egui::Event::Text("1".into()));
    frames(&mut h, 2);
    assert_eq!(h.state().session.rev(), rev, "the page beside it keeps its text");
}

/// While the page has the keyboard, Enter and Escape are the page's, not those of a dialog beside it.
#[test]
fn a_dialog_beside_the_page_leaves_it_its_keys() {
    let mut h = open("find").unwrap();
    h.event(egui::Event::Text("Lanterns".into()));
    frames(&mut h, 2);
    h.state_mut().run("caret.docEnd", json!({})).unwrap();
    h.state_mut().canvas.want_focus = true;
    frames(&mut h, 3);
    let paragraphs = h.state().session.doc.body.len();
    press(&mut h, Key::Enter);
    assert_eq!(h.state().session.doc.body.len(), paragraphs + 1, "a paragraph");
    assert!(h.state().session.sel.is_collapsed(), "nothing was searched for");
    press(&mut h, Key::Escape);
    assert!(h.state().dialog.is_some());
}

/// Tab reaches every control: no box takes the keyboard back.
#[test]
fn no_dialog_holds_the_keyboard_in_one_box() {
    let mut stuck = Vec::new();
    for name in crate::window_fields::dialog_names() {
        // Its box takes the keys themselves; Search Commands runs its rows from the box; and a
        // notice leaves the keyboard in the document.
        if matches!(name.as_str(), "customizeKeyboard" | "commands" | "fontDownload") {
            continue;
        }
        let Some(mut h) = open(&name) else { continue };
        let mut seen = std::collections::HashSet::new();
        for _ in 0..4 {
            press(&mut h, Key::Tab);
            seen.insert(h.ctx.memory(|m| m.focused()));
        }
        if seen.len() < 2 && h.state().dialog.is_some() {
            stuck.push(name);
        }
    }
    assert!(stuck.is_empty(), "{stuck:?}");
}

/// Escape closes every dialog, and Enter is the OK of each that has one.
#[test]
fn escape_and_enter_answer_every_dialog() {
    let mut deaf = Vec::new();
    for name in crate::window_fields::dialog_names() {
        let Some(mut h) = open(&name) else { continue };
        let was = h.state().dialog.as_ref().map(|d| d.name());
        press(&mut h, Key::Escape);
        // The notice is not the keyboard's: Escape stays with the document.
        if name != "fontDownload" && h.state().dialog.as_ref().map(|d| d.name()) == was {
            deaf.push(format!("{name}: Escape"));
        }
        let Some(mut h) = open(&name) else { continue };
        let ok = || By::new().predicate(|n| n.role() == Role::Button && n.label().as_deref() == Some("OK") && !n.is_disabled());
        if h.query_all(ok()).next().is_none() {
            continue;
        }
        press(&mut h, Key::Enter);
        let entered = h.state().dialog.as_ref().map(|d| format!("{d:?}"));
        let Some(mut h) = open(&name) else { continue };
        h.query_all(ok()).last().unwrap().click();
        frames(&mut h, 4);
        if entered != h.state().dialog.as_ref().map(|d| format!("{d:?}")) {
            deaf.push(format!("{name}: Enter"));
        }
    }
    assert!(deaf.is_empty(), "{deaf:#?}");
}

/// In AutoCorrect, Enter after a new entry adds it and goes back for the next; then it is OK.
#[test]
fn enter_adds_an_autocorrect_entry() {
    let mut h = open("autoCorrect").unwrap();
    let boxes = |h: &Window| h.query_all(By::new().role(Role::TextInput)).filter(|n| n.value().is_some_and(|v| v.is_empty())).count();
    let empty = boxes(&h);
    h.query_all(By::new().role(Role::TextInput)).next().unwrap().focus();
    frames(&mut h, 2);
    h.event(egui::Event::Text("lntrn".into()));
    frames(&mut h, 2);
    press(&mut h, Key::Tab);
    h.event(egui::Event::Text("lantern".into()));
    frames(&mut h, 2);
    press(&mut h, Key::Enter);
    assert!(h.state().dialog.is_some(), "it stays open");
    assert_eq!(boxes(&h), empty, "both boxes are empty again");
    press(&mut h, Key::Enter);
    assert!(h.state().dialog.is_none());
    assert_eq!(h.state().session.prefs.autocorrect.replacement("lntrn").as_deref(), Some("lantern"));
}

/// The tabs of a dialog are tabs to a screen reader; Ctrl+Tab and Ctrl+Page Up turn them.
#[test]
fn a_dialogs_tabs_say_what_they_are() {
    let tab = |h: &Window, name: &str| {
        let node = h.query(By::new().role(Role::Tab).label(name)).unwrap_or_else(|| panic!("{name} is a tab"));
        node.accesskit_node().is_selected() == Some(true)
    };
    let mut h = open("paragraph").unwrap();
    assert!(tab(&h, "Indents and Spacing") && !tab(&h, "Line and Page Breaks"));
    h.key_press_modifiers(Modifiers::CTRL, Key::Tab);
    frames(&mut h, 3);
    assert!(tab(&h, "Line and Page Breaks") && !tab(&h, "Indents and Spacing"));
    h.key_press_modifiers(Modifiers::CTRL | Modifiers::SHIFT, Key::Tab);
    h.key_press_modifiers(Modifiers::CTRL, Key::PageUp);
    frames(&mut h, 3);
    assert!(tab(&h, "Asian Typography"), "round to the last one");
    h.get(By::new().role(Role::Tab).label("Indents and Spacing")).click();
    frames(&mut h, 3);
    assert!(tab(&h, "Indents and Spacing"));
    for (dialog, name) in
        [("font", "Advanced"), ("pageSetup", "Paper"), ("borders", "Shading"), ("autoCorrect", "Math AutoCorrect"), ("symbol", "Special Characters")]
    {
        let h = open(dialog).unwrap();
        assert!(!tab(&h, name), "{dialog}");
    }
}

/// A colour's drop-down says which colour it sets and what it is now.
#[test]
fn a_colour_field_says_its_name_and_colour() {
    let said = |h: &Window, label: &str| h.query_all(By::new().role(Role::Button).label(label)).next().is_some();
    let mut h = open("font").unwrap();
    assert!(said(&h, "Font color: Automatic"));
    h.get(By::new().role(Role::Button).label("Font color: Automatic")).click();
    frames(&mut h, 3);
    let swatch =
        h.query_all(By::new().predicate(|n| n.label().is_some_and(|l| l.contains("#C00000")))).next().expect("the swatches say their colour");
    swatch.click();
    frames(&mut h, 3);
    assert!(said(&h, "Font color: C00000") || said(&h, "Font color: #C00000"));
    let h = open("newTableStyle").unwrap();
    assert!(said(&h, "Font color: No Color") && said(&h, "Fill color: No Color"));
}

/// Escape closes Online Pictures and the Translator from their own fields; while the page has the
/// keyboard it is the page's.
#[test]
fn escape_closes_a_window_beside_the_page_only_from_inside_it() {
    type Is = fn(&crate::WordApp) -> bool;
    let windows: [(&str, Role, Option<&str>, Is); 2] = [
        ("insert.onlinePicture", Role::TextInput, None, |a| a.online_pictures.is_some()),
        ("review.translate", Role::Button, Some("Translator"), |a| a.translator.is_some()),
    ];
    for (name, role, within, shown) in windows {
        let mut a = app();
        a.autosave = false;
        a.run("text.insert", json!({"text": "Lanterns"})).unwrap();
        a.run(name, json!({})).unwrap();
        let mut h = harness(a);
        frames(&mut h, 4);
        assert!(shown(h.state()), "{name} opens");

        h.state_mut().canvas.want_focus = true;
        frames(&mut h, 3);
        if h.state().canvas.focused {
            press(&mut h, Key::Escape);
            assert!(shown(h.state()), "{name}: the page had the keyboard");
        }

        let window = within.map(|title| h.get(By::new().role(Role::Window).label(title)).rect());
        let field = h
            .query_all(By::new().role(role))
            .find(|n| window.is_none_or(|w| w.contains(n.rect().center())))
            .unwrap_or_else(|| panic!("{name} has a field"));
        field.focus();
        frames(&mut h, 3);
        press(&mut h, Key::Escape);
        assert!(!shown(h.state()), "{name}: Escape closes it");
        assert_eq!(h.state().session.doc.body[0].as_para().map(|p| p.text.as_str()), Some("Lanterns"));
    }
}
