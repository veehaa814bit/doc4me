//! Which paste a V was pressed for when only its release is seen.
//!
//! With Ctrl or ⌘ held the shell keeps the press of V to itself: it sends the clipboard's text as a
//! paste, and nothing at all where the clipboard holds no text (a picture, or formatted text
//! alone). The release of V always comes, but the other keys may have been let go before it. So the
//! keys are followed: a V let go that was never seen going down was pressed for a paste, and a
//! Shift or Alt let go just before it, that no other key was pressed with, was part of the shortcut.

use egui::{Event, Key};

/// Shift or Alt let go this long before V (in seconds) still belongs to its shortcut, whatever else
/// it was held for: nobody lets go of one shortcut and types the next so fast.
const TOGETHER: f64 = 0.12;

/// Shift or Alt, as far as a paste is concerned.
#[derive(Clone, Copy, Debug, Default)]
struct Held {
    /// It went down and no other key was pressed since, as far as the window was told.
    alone: bool,
    /// When it was let go, and whether it was `alone` then.
    let_go: Option<(f64, bool)>,
}

impl Held {
    fn key(&mut self, pressed: bool, now: f64) {
        *self = if pressed { Held { alone: true, let_go: None } } else { Held { alone: false, let_go: Some((now, self.alone)) } };
    }

    fn in_shortcut(self, held_now: bool, now: f64) -> bool {
        held_now || self.let_go.is_some_and(|(at, alone)| alone || (0.0..=TOGETHER).contains(&(now - at)))
    }
}

/// Follows the keys of the window, frame by frame.
#[derive(Debug, Default)]
pub(crate) struct PasteKeys {
    v_down: bool,
    /// The shell sent a paste since V was last let go.
    pasted: bool,
    /// Ctrl or ⌘ was let go, and nothing else was pressed since.
    command_let_go: bool,
    shift: Held,
    alt: Held,
    /// A paste shortcut the shell sent nothing for, with whether Alt and Shift are part of it.
    silent: Option<(bool, bool)>,
}

impl PasteKeys {
    /// At the start of every frame, wherever the keyboard is.
    pub fn follow(&mut self, ctx: &egui::Context) {
        self.silent = None;
        ctx.input(|i| i.events.iter().for_each(|e| self.event(e, i.time)));
    }

    fn event(&mut self, event: &Event, now: f64) {
        match event {
            Event::Paste(_) => self.pasted = true,
            Event::Key { key: Key::V | Key::Paste, pressed: true, .. } => self.v_down = true,
            Event::Key { key: key @ (Key::V | Key::Paste), pressed: false, modifiers, .. } => {
                let seen = std::mem::take(&mut self.v_down) | std::mem::take(&mut self.pasted);
                // (A V that went down in another window was for that one.)
                let command = std::mem::take(&mut self.command_let_go) || modifiers.command || *key == Key::Paste;
                if !seen && command {
                    let with = |held: Held, now_held| *key == Key::V && held.in_shortcut(now_held, now);
                    self.silent = Some((with(self.alt, modifiers.alt), with(self.shift, modifiers.shift)));
                }
                (self.shift.let_go, self.alt.let_go) = (None, None);
            }
            Event::Key { key: Key::ShiftLeft | Key::ShiftRight, pressed, .. } => self.shift.key(*pressed, now),
            Event::Key { key: Key::AltLeft | Key::AltRight, pressed, .. } => self.alt.key(*pressed, now),
            Event::Key { key: Key::ControlLeft | Key::ControlRight | Key::SuperLeft | Key::SuperRight, pressed, .. } => {
                self.command_let_go = !*pressed;
                if *pressed {
                    // The next shortcut begins.
                    (self.shift.let_go, self.alt.let_go) = (None, None);
                }
            }
            Event::Key { pressed: true, .. } | Event::Text(_) | Event::Copy | Event::Cut | Event::Ime(_) => {
                (self.shift, self.alt, self.command_let_go) = (Held::default(), Held::default(), false);
            }
            _ => {}
        }
    }

    /// The paste shortcut let go in this frame that no paste came for: whether Alt and Shift are in it.
    pub fn silent(&mut self) -> Option<(bool, bool)> {
        self.silent.take()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::Modifiers;

    /// What the release of V at the end of `events` (each `at` its own time) was for.
    fn after(events: &[(f64, Event)]) -> Option<(bool, bool)> {
        let mut keys = PasteKeys::default();
        for (at, e) in events {
            keys.event(e, *at);
        }
        keys.silent()
    }

    fn key(key: Key, pressed: bool, modifiers: Modifiers) -> Event {
        Event::Key { key, physical_key: None, pressed, repeat: false, modifiers }
    }

    #[test]
    fn a_v_let_go_tells_what_it_was_pressed_for() {
        let (none, ctrl) = (Modifiers::NONE, Modifiers { ctrl: true, command: true, ..Modifiers::NONE });
        let ctrl_shift = Modifiers { shift: true, ..ctrl };
        let ctrl_down = (0.0, key(Key::ControlLeft, true, ctrl));
        let shift = |at, down| (at, key(Key::ShiftLeft, down, if down { ctrl_shift } else { ctrl }));
        let v_up = |at, m| (at, key(Key::V, false, m));
        // Ctrl+V, V let go first or last.
        assert_eq!(after(&[ctrl_down.clone(), v_up(0.2, ctrl)]), Some((false, false)));
        assert_eq!(after(&[ctrl_down.clone(), (0.2, key(Key::ControlLeft, false, none)), v_up(0.3, none)]), Some((false, false)));
        // Ctrl+Shift+V, whichever goes first.
        assert_eq!(after(&[ctrl_down.clone(), shift(0.1, true), v_up(0.3, ctrl_shift)]), Some((false, true)));
        assert_eq!(after(&[ctrl_down.clone(), shift(0.1, true), shift(0.3, false), v_up(0.9, ctrl)]), Some((false, true)));
        // Ctrl+Shift+C, Shift let go, then Ctrl+V.
        let copied = [ctrl_down.clone(), shift(0.1, true), (0.2, Event::Copy), shift(0.3, false), v_up(0.6, ctrl)];
        assert_eq!(after(&copied), Some((false, false)), "that Shift was for the copy");
        // Shift tapped on its own before Ctrl+V.
        let tapped = [shift(0.0, true), shift(0.1, false), (0.5, key(Key::ControlLeft, true, ctrl)), v_up(0.6, ctrl)];
        assert_eq!(after(&tapped), Some((false, false)));
        // Ctrl+Alt+V.
        let alt = Modifiers { alt: true, ..ctrl };
        assert_eq!(after(&[ctrl_down.clone(), (0.1, key(Key::AltLeft, true, alt)), v_up(0.2, alt)]), Some((true, false)));
        // A paste that came, and a typed v, are nothing silent.
        assert_eq!(after(&[ctrl_down, (0.1, Event::Paste("text".into())), v_up(0.2, ctrl)]), None);
        assert_eq!(after(&[(0.0, key(Key::V, true, none)), (0.0, Event::Text("v".into())), v_up(0.1, none)]), None);
        assert_eq!(after(&[v_up(0.1, none)]), None, "pressed in another window");
        assert_eq!(after(&[(0.0, key(Key::Paste, false, none))]), Some((false, false)), "the Paste key");
    }
}
