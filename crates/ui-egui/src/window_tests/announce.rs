use crate::WordApp;
use crate::window_rig::BuildApp as _;
use egui::Key;
use egui::Modifiers;
use egui::accesskit::Live;
use egui::accesskit::Role;
use egui_kittest::kittest::NodeT;
use egui_kittest::kittest::Queryable;

pub(crate) fn harness(text: &str) -> egui_kittest::Harness<'static, WordApp> {
    let app = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::from_text(text)), crate::Services::default());
    let mut h = crate::window_rig::builder().with_size(egui::vec2(1440.0, 900.0)).build_app(app);
    h.state_mut().canvas.want_focus = true;
    crate::window_rig::frames(&mut h, 6);
    assert!(h.state().canvas.focused, "the page has the keyboard");
    h.state_mut().session.sel = doc4me_engine::Selection { anchor: doc4me_doc::Pos::body(0, 0), focus: doc4me_doc::Pos::body(0, 8) };
    crate::window_rig::frames(&mut h, 2);
    h
}

/// The live region's text and node (its id, written out), if one is in the tree. The text is
/// the label's value, which is its name to screen readers.
pub(crate) fn heard(h: &egui_kittest::Harness<'_, WordApp>) -> Option<(String, String)> {
    let node = h.query_by(|n| n.role() == Role::Label && n.data().live() == Some(Live::Polite))?;
    let n = node.accesskit_node();
    assert!(n.label_comes_from_value(), "a label, named by its value");
    Some((n.value().unwrap_or_default(), format!("{:?}", n.id())))
}

pub(crate) fn press(h: &mut egui_kittest::Harness<'_, WordApp>, m: Modifiers, key: Key) -> Option<(String, String)> {
    h.key_press_modifiers(m, key);
    crate::window_rig::frames(h, 2);
    heard(h)
}

/// A selection ending at the next paragraph's start (Shift+Down from a paragraph's start)
/// formats only the paragraph it covers, as in Word: that is the one the announcement says.
#[test]
fn alignment_is_said_for_the_paragraph_the_shortcut_formatted() {
    let mut h = harness("Lanterns glow\nRivers run");
    h.state_mut().session.sel = doc4me_engine::Selection { anchor: doc4me_doc::Pos::body(0, 0), focus: doc4me_doc::Pos::body(1, 0) };
    crate::window_rig::frames(&mut h, 2);
    assert_eq!(press(&mut h, Modifiers::COMMAND, Key::E).map(|(t, _)| t).as_deref(), Some("Center On"));
    let align = |h: &egui_kittest::Harness<'_, WordApp>, i| h.state().session.doc.para_at(&doc4me_doc::Pos::body(i, 0)).and_then(|p| p.props.align);
    assert_eq!((align(&h, 0), align(&h, 1)), (Some(doc4me_doc::Align::Center), None), "only the first paragraph is centred");
    assert_eq!(press(&mut h, Modifiers::COMMAND, Key::E).map(|(t, _)| t).as_deref(), Some("Center Off"));
}

/// Ten presses in a burst, one per frame or all in one frame (a held key, or keys typed
/// faster than frames), leave one announcement at a time, the latest, in one live region:
/// each replaces the last (`WordApp::announcement` holds one), so nothing queues up.
#[test]
fn a_burst_of_ten_presses_leaves_one_announcement_the_latest() {
    let live = |h: &egui_kittest::Harness<'_, WordApp>| h.query_all_by(|n| n.role() == Role::Label && n.data().live() == Some(Live::Polite)).count();
    let mut h = harness("Lanterns glow");
    let mut nodes = std::collections::HashSet::new();
    for i in 0..10 {
        let (text, node) = press(&mut h, Modifiers::COMMAND, Key::B).expect("each press is announced");
        assert_eq!(text, if i % 2 == 0 { "Bold On" } else { "Bold Off" }, "press {i}");
        assert_eq!(live(&h), 1, "press {i}: one live region in the tree");
        nodes.insert(node);
    }
    assert_eq!(nodes.len(), 10, "each press a new node, so each is heard");

    let mut h = harness("Lanterns glow");
    let key = |pressed| egui::Event::Key { key: Key::B, physical_key: None, pressed, repeat: false, modifiers: Modifiers::COMMAND };
    for _ in 0..10 {
        h.input_mut().events.extend([key(true), key(false)]);
    }
    crate::window_rig::frames(&mut h, 2);
    let bold = doc4me_engine::cmd::format::state(&h.state().session).get("bold").and_then(serde_json::Value::as_bool);
    assert_eq!(bold, Some(false), "ten Ctrl+B in one frame: bold on and off five times");
    assert_eq!(live(&h), 1, "one live region in the tree");
    assert_eq!(heard(&h).map(|(t, _)| t).as_deref(), Some("Bold Off"), "the latest is said");
}
