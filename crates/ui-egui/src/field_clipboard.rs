//! Cut, Copy and Paste from the ribbon while a text field beside the page is being typed in (a
//! comment, a pane's search box): they are for that field, as Ctrl+X, Ctrl+C and Ctrl+V are, and
//! not for the document. The click itself takes the keyboard from the field, so the field that had
//! it last is remembered until the page or another field gets it.

use egui::{Context, Event, Id};

use crate::WordApp;

#[derive(Default)]
pub(crate) struct FieldClipboard {
    /// The field that was typed in last, when nothing else has had the keyboard since.
    field: Option<Id>,
    /// What the field gets as soon as it has the keyboard again (`None`: what the window reads from the
    /// clipboard), and how many frames that may take.
    pending: Option<(Option<Event>, u8)>,
}

/// At the start of every frame.
pub(crate) fn track(app: &mut WordApp, ctx: &Context) {
    if app.canvas.focused {
        // The page gets the keyboard as soon as a click takes it from the field: the click may be on
        // the ribbon, or in a menu it opened, and still be for the field.
        let page = app.canvas.viewport;
        let clicking = ctx.input(|i| {
            (i.pointer.any_down() || i.pointer.any_released()) && i.pointer.latest_pos().is_some_and(|p| !page.is_some_and(|r| r.contains(p)))
        });
        if !clicking && !egui::Popup::is_any_open(ctx) && app.field_clipboard.pending.is_none() {
            app.field_clipboard = FieldClipboard::default();
            return;
        }
    }
    if ctx.text_edit_focused()
        && let Some(id) = ctx.memory(|m| m.focused())
    {
        // Not the ribbon's own boxes (Font, Font Size): after those the page gets the keyboard.
        let top = app.canvas.viewport.map_or(0.0, |v| v.min.y);
        let beside = crate::widgets::place(ctx, id).is_some_and(|r| r.max.y > top);
        app.field_clipboard.field = beside.then_some(id);
    }
    let Some((event, frames)) = app.field_clipboard.pending.take() else { return };
    let Some(id) = app.field_clipboard.field else { return };
    if ctx.memory(|m| m.has_focus(id)) {
        match event {
            Some(event) => ctx.input_mut(|i| i.events.push(event)),
            None => ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaste),
        }
    } else if frames > 0 {
        // In the frame of the click the field gives the keyboard up again, as the click was elsewhere.
        ctx.memory_mut(|m| m.request_focus(id));
        app.field_clipboard.pending = Some((event, frames - 1));
        ctx.request_repaint();
    }
}

/// Runs `id` on the field that was typed in; `false` when there is none, or the command isn't one
/// that a field knows.
pub(crate) fn route(app: &mut WordApp, id: &str) -> bool {
    let (Some(field), Some(ctx)) = (app.field_clipboard.field, app.ctx.clone()) else { return false };
    if !matches!(id, "edit.cut" | "edit.copy" | "edit.paste" | "edit.pasteText" | "edit.pasteMerge") || crate::widgets::place(&ctx, field).is_none() {
        return false;
    }
    let event = match id {
        "edit.cut" => Some(Event::Cut),
        "edit.copy" => Some(Event::Copy),
        _ => app.services.clipboard_text.as_ref().and_then(|read| read()).filter(|t| !t.is_empty()).map(Event::Paste),
    };
    app.field_clipboard.pending = Some((event, 3));
    ctx.request_repaint();
    true
}
