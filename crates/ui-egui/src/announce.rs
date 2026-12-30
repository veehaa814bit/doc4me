//! Screen readers: what a formatting shortcut did, said as Word says it ("Bold On", "Center Off",
//! "Font 14 pt"), and which text a chosen comment is on. The words go through a polite live
//! region, which a screen reader reads when it appears. (Behaviour from WordCraft.)

use doc4me_doc::Align;
use egui::accesskit::{Live, Role};
use serde_json::Value;

use crate::WordApp;

/// How long an announcement stays in the tree: a screen reader reads it after the live-region
/// event, so it must still be there then.
const SHOWN_MS: f64 = 3000.0;
/// Most characters of a document's text said at once.
const MAX_CHARS: usize = 500;

/// An announcement. Each has its own node, numbered: a live region is read when it appears or its
/// text changes, so the same words twice need a new node.
#[derive(Clone, Debug)]
pub(crate) struct Announcement {
    text: String,
    serial: u64,
    /// When it was first in the tree.
    since: Option<f64>,
}

/// Says `text` from the next frame drawn, instead of what was being said.
pub(crate) fn say(app: &mut WordApp, text: &str) {
    let serial = app.canvas.announcement.as_ref().map_or(0, |a| a.serial.wrapping_add(1));
    app.canvas.announcement = Some(Announcement { text: text.chars().take(MAX_CHARS).collect(), serial, since: None });
}

/// What is being said, for tests.
#[cfg(test)]
pub(crate) fn current(app: &WordApp) -> Option<&str> {
    app.canvas.announcement.as_ref().map(|a| a.text.as_str())
}

/// Says what the shortcut for command `id` did, once it has run; nothing for a command Word
/// doesn't announce.
pub(crate) fn after_shortcut(app: &mut WordApp, id: &str) {
    if let Some(text) = describe(app, id) {
        say(app, &text);
    }
}

/// The words for what command `id` did: its name and whether that formatting is now on, or the
/// font size the selection now has.
fn describe(app: &WordApp, id: &str) -> Option<String> {
    let on_off = |name: &str, on: bool| format!("{name} {}", if on { tl!("On") } else { tl!("Off") });
    let state = || doc4me_engine::cmd::format::state(&app.session);
    let character = match id {
        "format.bold" => Some(("bold", tl!("Bold"))),
        "format.italic" => Some(("italic", tl!("Italic"))),
        "format.underline" => Some(("underline", tl!("Underline"))),
        "format.subscript" => Some(("subscript", tl!("Subscript"))),
        "format.superscript" => Some(("superscript", tl!("Superscript"))),
        _ => None,
    };
    if let Some((key, name)) = character {
        return Some(on_off(name, state().get(key).and_then(Value::as_bool).unwrap_or(false)));
    }
    let alignment = match id {
        "para.alignLeft" => Some((Align::Left, tl!("Align Left"))),
        "para.alignCenter" => Some((Align::Center, tl!("Center"))),
        "para.alignRight" => Some((Align::Right, tl!("Align Right"))),
        "para.justify" => Some((Align::Justify, tl!("Justify"))),
        _ => None,
    };
    if let Some((want, name)) = alignment {
        // As the ribbon's buttons show it: Center twice centres, then goes back to the left. Read
        // in a paragraph the command formatted: a selection ending at the next paragraph's start
        // leaves that one out.
        let s = &app.session;
        let formatted = s.selected_paragraph_paths();
        let path = if formatted.contains(&s.sel.focus.path) { Some(&s.sel.focus.path) } else { formatted.last() };
        let props = path.and_then(|path| s.doc.para(s.sel.focus.story, path)).map(|p| s.doc.styles.resolve_para(&p.props));
        return Some(on_off(name, props.is_some_and(|r| r.align.visual(r.bidi) == want)));
    }
    if matches!(id, "format.growFont" | "format.shrinkFont" | "format.growFont1" | "format.shrinkFont1") {
        // A selection of mixed sizes has no one size to say.
        let size = state().get("size").and_then(Value::as_f64)?;
        let number = ((size * 100.0).round() / 100.0).to_string().replace('.', &app.session.region().decimal().to_string());
        return Some(format!("{} {number} {}", tl!("Font"), tl!("pt")));
    }
    None
}

/// Puts the latest announcement in the tree, as a polite live region, while it is fresh.
pub(crate) fn expose(app: &mut WordApp, ctx: &egui::Context) {
    let Some(a) = &mut app.canvas.announcement else { return };
    let now = ctx.input(|i| i.time) * 1000.0;
    let age = now - *a.since.get_or_insert(now);
    if !(0.0..SHOWN_MS).contains(&age) {
        return;
    }
    let shown = ctx.accesskit_node_builder(egui::Id::unique(("announcement", a.serial)), |node| {
        // A label's text is its value: that is the name screen readers read.
        node.set_role(Role::Label);
        node.set_live(Live::Polite);
        node.set_value(a.text.clone());
    });
    if shown.is_some() {
        // A frame when it is due to go, so that it leaves the tree even while nothing else happens.
        ctx.request_repaint_after(std::time::Duration::from_secs_f64((SHOWN_MS - age) / 1000.0));
    }
}

#[cfg(test)]
mod tests {
    use egui::accesskit::{Live, Role};
    use egui::{Key, Modifiers};
    use egui_kittest::Harness;
    use egui_kittest::kittest::{NodeT, Queryable};
    use serde_json::json;

    use crate::WordApp;

    const CTRL: Modifiers = Modifiers { alt: false, ctrl: true, shift: false, mac_cmd: false, command: true };
    const CTRL_SHIFT: Modifiers = Modifiers { shift: true, ..CTRL };

    fn harness(text: &str) -> Harness<'static, WordApp> {
        let mut a = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::from_text(text)), crate::Services::default());
        a.canvas.want_focus = true;
        let mut h = Harness::builder().with_size(egui::vec2(1440.0, 900.0)).build_ui_state(
            |ui, app: &mut WordApp| {
                let ctx = ui.ctx().clone();
                app.logic(&ctx);
                app.ui(ui);
            },
            a,
        );
        h.run_steps(4);
        assert!(h.state().canvas.focused, "the page has the keyboard");
        h.state_mut().run("select.range", json!({"anchor": {"block": 0, "off": 0}, "focus": {"block": 0, "off": 8}})).unwrap();
        h.step();
        h
    }

    /// The live region's text and node, if one is in the tree.
    fn heard(h: &Harness<'_, WordApp>) -> Option<(String, String)> {
        let live: Vec<_> = h.query_all_by(|n| n.role() == Role::Label && n.data().live() == Some(Live::Polite)).collect();
        assert!(live.len() <= 1, "one live region at a time");
        live.first().map(|n| (n.accesskit_node().value().unwrap_or_default(), format!("{:?}", n.accesskit_node().id())))
    }

    fn press(h: &mut Harness<'_, WordApp>, modifiers: Modifiers, key: Key) -> Option<(String, String)> {
        for pressed in [true, false] {
            h.input_mut().events.push(egui::Event::Key { key, physical_key: None, pressed, repeat: false, modifiers });
            h.step();
        }
        heard(h)
    }

    /// The formatting shortcuts say what they did, each time in a new live region, so the same
    /// words twice are heard twice.
    #[test]
    fn formatting_shortcuts_say_what_they_did() {
        let mut h = harness("Lanterns glow");
        h.state_mut().run("format.size", json!({"size": 12})).unwrap();
        h.step();
        assert_eq!(heard(&h), None, "a command run another way isn't announced");
        let mut last = String::new();
        for (m, key, said) in [
            (CTRL, Key::B, "Bold On"),
            (CTRL, Key::B, "Bold Off"),
            (CTRL, Key::I, "Italic On"),
            (CTRL, Key::U, "Underline On"),
            (CTRL_SHIFT, Key::Equals, "Superscript On"),
            (CTRL_SHIFT, Key::Equals, "Superscript Off"),
            (CTRL, Key::E, "Center On"),
            (CTRL, Key::E, "Center Off"),
            (CTRL, Key::R, "Align Right On"),
            (CTRL, Key::J, "Justify On"),
            (CTRL, Key::L, "Align Left On"),
            (CTRL, Key::L, "Align Left On"),
            (CTRL, Key::CloseBracket, "Font 13 pt"),
            (CTRL, Key::OpenBracket, "Font 12 pt"),
        ] {
            let (text, node) = press(&mut h, m, key).unwrap_or_else(|| panic!("{key:?} is announced"));
            assert_eq!(text, said, "{key:?}");
            assert_ne!(node, last, "{key:?}: a new live region");
            last = node;
        }
    }

    /// Undo says nothing, a selection of mixed sizes has no size to say, and an announcement
    /// leaves the tree after a while.
    #[test]
    fn an_announcement_is_short_lived_and_only_for_formatting() {
        let mut h = harness("Lanterns glow");
        assert!(press(&mut h, CTRL, Key::B).is_some());
        h.state_mut().canvas.announcement = None;
        assert_eq!(press(&mut h, CTRL, Key::Z), None);
        h.state_mut().run("format.size", json!({"size": 20})).unwrap();
        h.state_mut().run("select.all", json!({})).unwrap();
        assert_eq!(press(&mut h, CTRL, Key::CloseBracket), None, "mixed sizes");
        assert!(press(&mut h, CTRL, Key::I).is_some());
        if let Some(since) = h.state_mut().canvas.announcement.as_mut().and_then(|a| a.since.as_mut()) {
            *since -= super::SHOWN_MS;
        }
        h.step();
        assert_eq!(heard(&h), None);
    }

    /// A selection ending at the next paragraph's start formats only the paragraph it covers.
    #[test]
    fn alignment_is_said_for_the_paragraph_it_changed() {
        let mut h = harness("Lanterns glow\nRivers run");
        h.state_mut().run("select.range", json!({"anchor": {"block": 0, "off": 0}, "focus": {"block": 1, "off": 0}})).unwrap();
        h.step();
        assert_eq!(press(&mut h, CTRL, Key::E).map(|(t, _)| t).as_deref(), Some("Center On"));
    }

    /// Choosing a comment's balloon says the text it is on.
    #[test]
    fn a_chosen_comment_says_its_text() {
        let mut h = harness("Lanterns glow");
        let id = h.state_mut().run("review.newComment", json!({"text": "Why?"})).unwrap()["id"].as_u64().unwrap() as u32;
        h.step();
        let ctx = h.ctx.clone();
        crate::canvas::select_balloon(h.state_mut(), &ctx, id);
        h.step();
        assert_eq!(heard(&h).map(|(t, _)| t).as_deref(), Some("Comment: Lanterns"));
    }
}

#[cfg(test)]
#[path = "window_tests/announce.rs"]
mod window_announce;
