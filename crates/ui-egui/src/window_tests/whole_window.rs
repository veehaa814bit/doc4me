//! Keys and settings of the whole window: what closes it, and what it keeps for the next start.

use crate::WordApp;
use crate::window_app::{app, harness};
use egui::{Event, Key, Modifiers, ViewportCommand};
use serde_json::json;

type Window = egui_kittest::Harness<'static, WordApp>;

fn closes(h: &Window) -> bool {
    h.output().viewport_output.values().flat_map(|v| v.commands.iter()).any(|c| matches!(c, ViewportCommand::Close))
}

/// Ctrl+Q is Reset Paragraph Formatting on Windows and Linux; it also closed the window there.
#[test]
fn ctrl_q_resets_the_paragraph_without_closing_the_window() {
    let mut h = harness(app());
    h.run_steps(6);
    let key = |key, modifiers| Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers };
    let align = |h: &Window| h.state().session.doc.para_at(&doc4me_doc::Pos::body(0, 0)).and_then(|p| p.props.align);
    h.event(Event::Text("Kilns".into()));
    h.step();
    h.state_mut().run("para.alignCenter", json!({})).unwrap();
    h.step();
    assert!(align(&h).is_some());
    if !cfg!(target_os = "macos") {
        h.event(key(Key::Q, Modifiers::CTRL | Modifiers::COMMAND));
        h.step();
        assert_eq!(align(&h), None, "Ctrl+Q resets the paragraph formatting");
        assert!(!closes(&h), "and leaves the window open");
    }
    h.event(key(Key::Q, Modifiers::MAC_CMD | Modifiers::COMMAND));
    h.step();
    assert!(closes(&h), "⌘Q still quits on the Mac");
}

/// Check spelling as you type stays off after a restart, and settings from before it was kept
/// check spelling.
#[test]
fn check_spelling_survives_a_restart() {
    let restart = |from: &WordApp| {
        let saved = serde_json::to_vec(&from.prefs()).unwrap();
        let mut next = app();
        next.apply_prefs(crate::UiState::from_json(&saved).unwrap());
        next
    };
    let mut first = app();
    assert!(first.session.view.proofing, "on by default");
    first.run("file.options", json!({"checkSpelling": false})).unwrap();
    let mut second = restart(&first);
    assert!(!second.session.view.proofing);
    second.run("review.proofing", json!({"value": true})).unwrap();
    assert!(restart(&second).session.view.proofing);
    let mut old = app();
    old.apply_prefs(crate::UiState::from_json(b"{}").unwrap());
    assert!(old.session.view.proofing);
}
