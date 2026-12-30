//! Enter, Escape and the first focus of a dialog, the same in every one.
//!
//! A dialog reads Enter as its OK and Escape as its Cancel wherever the keyboard is. That is right
//! for a field, but a focused button, an open list and a box of several lines have a use of their
//! own for these keys, which is settled here before the dialog is drawn.

use std::collections::HashSet;

use crate::widgets::SteadyPick as _;
use egui::output::OutputEvent;
use egui::text::{CCursor, CCursorRange};
use egui::text_edit::TextEditState;
use egui::{Context, Event, Id, Key, LayerId, Modifiers, Popup, Response, Ui, WidgetInfo, WidgetType};

/// What Enter means to a control.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    /// Its click, and nothing else.
    Button,
    /// The dialog's OK; the space bar turns it on and off.
    Toggle,
    Field,
}

impl Kind {
    fn of(info: &WidgetInfo) -> Self {
        match info.typ {
            WidgetType::Checkbox | WidgetType::RadioButton => Kind::Toggle,
            // A row or tile that can be chosen: Enter chooses it for the OK it also is.
            WidgetType::Button if info.selected.is_some() => Kind::Field,
            WidgetType::Button | WidgetType::Link | WidgetType::ColorButton | WidgetType::CollapsingHeader => Kind::Button,
            _ => Kind::Field,
        }
    }
}

/// Escape closes a window that stays open beside the document (Online Pictures, Translator, Add-ins)
/// while the keyboard is in it. Call it each frame, after the window is drawn; an open list of the
/// window takes the key first.
pub(crate) fn escape_leaves(ctx: &Context, layer: LayerId) -> bool {
    // egui takes the focus away with the Escape itself, so what counts is where it was before.
    let key = Id::new("doc4me.keyboardInWindow").with(layer);
    let was_inside = ctx.data(|d| d.get_temp::<bool>(key)).unwrap_or(false);
    let leaves = was_inside && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
    let focus = ctx.memory(|m| m.focused()).and_then(|id| ctx.read_response(id));
    let inside = !leaves && focus.is_some_and(|r| r.layer_id == layer) && !Popup::is_any_open(ctx);
    ctx.data_mut(|d| d.insert_temp(key, inside));
    leaves
}

fn held_key() -> Id {
    Id::new("doc4me.dialogHeld")
}

fn lines_key() -> Id {
    Id::new("doc4me.dialogLines")
}

/// `field` has several lines: Enter starts a new one.
pub(crate) fn takes_enter(field: &Response) {
    field.ctx.data_mut(|d| d.get_temp_mut_or_default::<HashSet<Id>>(lines_key()).insert(field.id));
}

fn has_lines(ctx: &Context, id: Id) -> bool {
    ctx.data(|d| d.get_temp::<HashSet<Id>>(lines_key())).is_some_and(|ids| ids.contains(&id))
}

/// Whether the dialog's own button `ok` answers it: by a click, or by Enter.
pub(crate) fn answered(ok: &Response) -> bool {
    ok.clicked() || (ok.enabled() && ok.ctx.input(|i| i.key_pressed(Key::Enter)))
}

/// Enter in `field` is for the button beside it, such as Add, and not for the dialog.
pub(crate) fn enter_in(field: &Response) -> bool {
    field.lost_focus() && field.ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter))
}

/// The Close button of a dialog with nothing to confirm; Escape is the same.
pub(crate) fn close_button(ui: &mut Ui) -> bool {
    ui.button(tl!("Close")).clicked() || ui.input(|i| i.key_pressed(Key::Escape))
}

/// A dialog's tabs, by their English names: a click shows another, as do Ctrl+Tab and Ctrl+Page
/// Down (backwards with Shift, and Ctrl+Page Up), and the arrow keys while a tab has the keyboard.
pub(crate) fn tabs<T: Copy + TryFrom<usize> + TryInto<usize>>(ui: &mut Ui, shown: &mut T, names: &[&str]) {
    // The keys are not for this dialog while Colors is over it, nor for one beside the page that
    // has the keyboard.
    let ctx = ui.ctx();
    let here = !crate::colors::is_open(ctx) && ctx.memory(|m| m.focused()).is_none_or(|id| is_in(ctx, id, ui.layer_id()));
    let Ok(now) = (*shown).try_into() else { return };
    let mut chosen = now;
    if here {
        tab_row(ui, &mut chosen, names)
    } else {
        tab_labels(ui, &mut chosen, names)
    }
    if let Some(chosen) = T::try_from(chosen).ok().filter(|_| chosen != now) {
        *shown = chosen;
    }
}

/// [`tabs`] of the dialog that has the keyboard.
pub(crate) fn tab_row(ui: &mut Ui, shown: &mut usize, names: &[&str]) {
    let (back, on) = ui.input_mut(|i| {
        let mut pressed = |modifiers, key| i.consume_key(modifiers, key);
        let back = pressed(Modifiers::CTRL | Modifiers::SHIFT, Key::Tab) | pressed(Modifiers::CTRL, Key::PageUp);
        (back, pressed(Modifiers::CTRL, Key::Tab) | pressed(Modifiers::CTRL, Key::PageDown))
    });
    let count = names.len().max(1);
    match (back, on) {
        (true, false) => *shown = (*shown + count - 1) % count,
        (false, true) => *shown = (*shown + 1) % count,
        _ => {}
    }
    tab_labels(ui, shown, names);
}

fn tab_labels(ui: &mut Ui, shown: &mut usize, names: &[&str]) {
    let arrows = ui.input(|i| i.key_pressed(Key::ArrowLeft) || i.key_pressed(Key::ArrowRight));
    let now = *shown;
    for (i, name) in names.iter().enumerate() {
        let tab = ui.pick_label(i == now, tl!(name));
        ui.ctx().accesskit_node_builder(tab.id, |node| {
            node.set_role(egui::accesskit::Role::Tab);
            node.set_selected(i == now);
        });
        if tab.clicked() || (arrows && tab.gained_focus()) {
            *shown = i;
        }
    }
}

/// Whether the control `id` is drawn in `layer`.
fn is_in(ctx: &Context, id: Id, layer: LayerId) -> bool {
    ctx.read_response(id).is_some_and(|r| r.layer_id == layer)
}

fn is_press(event: &Event, of: &[Key]) -> bool {
    matches!(event, Event::Key { key, pressed: true, .. } if of.contains(key))
}

/// What [`before`] changed, for [`after`] to put back.
#[derive(Default)]
#[must_use]
pub(crate) struct Keys {
    /// Presses that aren't the dialog's.
    hidden: Vec<Event>,
    /// The control Enter was pressed on, which has the keyboard again should the dialog stay open.
    again: Option<Id>,
}

/// Makes this frame's Enter and Escape mean what they should to the dialog drawn next in `layer`.
pub(crate) fn before(ctx: &Context, layer: LayerId, modal: bool) -> Keys {
    let mut keys = Keys::default();
    let pressed = |key| ctx.input(|i| i.key_pressed(key));
    let (enter, escape) = (pressed(Key::Enter), pressed(Key::Escape));
    if !enter && !escape {
        return keys;
    }
    let focused = ctx.memory(|m| m.focused());
    let popup = Popup::is_any_open(ctx);
    // The Colors dialog is over this one, or the keyboard is in the page beside it.
    let elsewhere = !modal && !popup && focused.is_some_and(|id| !is_in(ctx, id, layer));
    if crate::colors::is_open(ctx) || elsewhere {
        keys.hidden = ctx.input_mut(|i| i.events.extract_if(.., |e| is_press(e, &[Key::Enter, Key::Escape])).collect());
        return keys;
    }
    if popup && escape {
        Popup::close_all(ctx);
        ctx.input_mut(|i| i.events.retain(|e| !is_press(e, &[Key::Escape])));
    }
    let Some(id) = focused.filter(|_| enter) else { return keys };
    let kind = ctx.data(|d| d.get_temp::<(Id, Kind)>(held_key())).filter(|(held, _)| *held == id).map(|(_, kind)| kind);
    let text = TextEditState::load(ctx, id).is_some();
    if text && has_lines(ctx, id) {
        ctx.input_mut(|i| {
            for event in i.events.iter_mut().filter(|e| is_press(e, &[Key::Enter])) {
                *event = Event::Paste("\n".into());
            }
        });
    } else if !text && (popup || kind == Some(Kind::Button)) {
        // The space bar clicks too, and only clicks.
        ctx.input_mut(|i| {
            for event in &mut i.events {
                if let Event::Key { key: key @ Key::Enter, pressed: true, .. } = event {
                    *key = Key::Space;
                }
            }
        });
    } else if text || kind == Some(Kind::Toggle) {
        if !text {
            ctx.memory_mut(|m| m.surrender_focus(id));
        }
        keys.again = Some(id);
    }
    keys
}

/// After the dialog is drawn: gives back what it was kept from, and remembers which control has the
/// keyboard now.
pub(crate) fn after(ctx: &Context, keys: Keys) {
    let Keys { mut hidden, again } = keys;
    if !hidden.is_empty() {
        ctx.input_mut(|i| i.events.append(&mut hidden));
    }
    let focused = ctx.memory(|m| m.focused());
    if let Some(id) = again.filter(|_| focused.is_none()) {
        // It stays open, with a value to correct.
        ctx.memory_mut(|m| m.request_focus(id));
        return;
    }
    let Some(id) = focused else { return };
    let gained = ctx.output(|o| {
        o.events.iter().rev().find_map(|e| match e {
            OutputEvent::FocusGained(info) => Some(Kind::of(info)),
            _ => None,
        })
    });
    if let Some(kind) = gained {
        ctx.data_mut(|d| d.insert_temp(held_key(), (id, kind)));
        if kind == Kind::Field && ctx.input(|i| i.key_pressed(Key::Tab)) {
            select_all(ctx, id);
        }
    }
}

/// Selects the text of the one-line box `id`, so that typing replaces it.
fn select_all(ctx: &Context, id: Id) {
    if has_lines(ctx, id) {
        return;
    }
    if let Some(mut state) = TextEditState::load(ctx, id) {
        // The box cuts the selection to its text.
        state.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(0), CCursor::new(u32::MAX as usize))));
        state.store(ctx, id);
    }
}

/// A dialog that has just opened in `layer` has the keyboard in its first text box, unless it chose
/// a control itself. One without a box takes the first Tab; beside the page, where the keyboard
/// would stay in the document, its first control has it.
pub(crate) fn focus_first(ctx: &Context, layer: LayerId, modal: bool) {
    if ctx.memory(|m| m.focused()).is_some_and(|id| is_in(ctx, id, layer)) {
        return;
    }
    let controls: Vec<Id> = ctx.viewport(|v| {
        let drawn = v.this_pass.widgets.get_layer(layer);
        drawn.filter(|w| w.enabled && w.sense.is_focusable() && w.sense.senses_click()).map(|w| w.id).collect()
    });
    let field = controls.iter().find(|id| TextEditState::load(ctx, **id).is_some());
    let Some(id) = field.or_else(|| controls.first().filter(|_| !modal)).copied() else { return };
    ctx.memory_mut(|m| m.request_focus(id));
    if field.is_some() {
        ctx.data_mut(|d| d.insert_temp(held_key(), (id, Kind::Field)));
        select_all(ctx, id);
    }
}
