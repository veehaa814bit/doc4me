//! View › Markdown Source: the text pane that takes the page's place. The text itself and what it
//! means for the document are the engine's (`doc4me_engine::cmd::md_source`).

use egui::text::{CCursor, CCursorRange};
use egui::{Id, Ui};

use crate::WordApp;

/// How often a text with edits reaches the document while it is being typed, in milliseconds, so
/// crash recovery has them.
const APPLY_EVERY_MS: f64 = 5000.0;

/// The text field: a new one each visit, so its typing history starts afresh.
pub(crate) fn field_id(app: &WordApp) -> Id {
    Id::new(("md-source", app.md_source_visit))
}

/// The byte offset of character `index` of `text`.
fn byte_of_char(text: &str, index: usize) -> usize {
    text.char_indices().nth(index).map_or(text.len(), |(i, _)| i)
}

/// Draw the pane in the place of the page.
pub fn show(app: &mut WordApp, ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    let now = crate::now_ms();
    if app.session.md_source.as_ref().is_some_and(|src| src.is_pending() && now - src.applied_at_ms > APPLY_EVERY_MS) {
        doc4me_engine::cmd::md_source::apply(&mut app.session);
        if let Some(src) = app.session.md_source.as_mut() {
            src.applied_at_ms = now;
        }
    }
    // The page isn't there to type into.
    app.canvas.focused = false;
    if app.session.md_source.as_mut().is_some_and(|src| std::mem::take(&mut src.reset_undo)) {
        app.md_source_visit = app.md_source_visit.wrapping_add(1);
    }
    let id = field_id(app);
    let max = doc4me_engine::cmd::md_source::MAX_SOURCE_BYTES;
    let tokens = crate::theme::Tokens::get(&ctx);
    let (mut changed, mut refused) = (false, false);
    {
        let Some(src) = app.session.md_source.as_mut() else { return };
        if src.loses_content {
            egui::Frame::NONE.fill(tokens.panel).inner_margin(egui::Margin::symmetric(12, 6)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(tl!(
                    "This document has content Markdown can't hold. Changing the text here removes it; one Undo afterwards brings it back."
                ));
            });
        }
        // Undo keeps the typing here, so a paste too long goes back to exactly this text.
        let before = (src.text.len() > max / 2 || paste_len(&ctx) > max / 2).then(|| src.text.clone());
        let place = std::mem::take(&mut src.place_caret);
        if place {
            let at = CCursor::new(src.text.get(..src.caret).map_or(0, |t| t.chars().count()));
            let mut state = egui::TextEdit::load_state(&ctx, id).unwrap_or_default();
            state.cursor.set_char_range(Some(CCursorRange::one(at)));
            state.store(&ctx, id);
            ctx.memory_mut(|m| m.request_focus(id));
        }
        let out = egui::ScrollArea::vertical()
            .id_salt(("md-source-scroll", id))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                egui::TextEdit::multiline(&mut src.text)
                    .id(id)
                    .font(egui::TextStyle::Monospace)
                    // Tab types a tab, which Markdown code blocks use.
                    .lock_focus(true)
                    .hint_text(tl!("Markdown Source"))
                    .margin(egui::Margin::same(12))
                    .desired_width(f32::INFINITY)
                    .min_size(ui.available_size())
                    .show(ui)
            })
            .inner;
        out.response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::TextEdit, true, tl!("Markdown Source")));
        if place && let Some(range) = out.cursor_range {
            let caret = out.galley.pos_from_cursor(range.primary).translate(out.galley_pos.to_vec2());
            ui.scroll_to_rect(caret, Some(egui::Align::Center));
        }
        if src.text.len() > max {
            // The field limits by characters and the engine by bytes, so the refusal is ours.
            match before {
                Some(before) => src.text = before,
                None => src.text.truncate(src.text.floor_char_boundary(max)),
            }
            src.caret = src.text.floor_char_boundary(src.caret.min(src.text.len()));
            src.place_caret = true;
            refused = true;
        } else {
            changed = out.response.changed();
            if let Some(range) = out.cursor_range {
                src.caret = byte_of_char(&src.text, range.primary.index.0);
            }
        }
    }
    if refused {
        app.status(tl!("Markdown Source takes up to 2 MB of text"));
        ctx.request_repaint();
    }
    if changed {
        app.session.dirty = true;
        ctx.request_repaint_after(std::time::Duration::from_millis(APPLY_EVERY_MS as u64));
    }
}

/// How much text this frame's paste brings.
fn paste_len(ctx: &egui::Context) -> usize {
    ctx.input(|i| i.events.iter().map(|e| if let egui::Event::Paste(t) | egui::Event::Text(t) = e { t.len() } else { 0 }).sum())
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::kittest::Queryable;
    use serde_json::json;

    fn harness(a: WordApp) -> egui_kittest::Harness<'static, WordApp> {
        let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(1440.0, 900.0)).build_ui_state(
            |ui, app: &mut WordApp| {
                let ctx = ui.ctx().clone();
                app.logic(&ctx);
                app.ui(ui);
            },
            a,
        );
        h.run_steps(3);
        h
    }

    /// A saved Markdown file, with its folder for the test to remove.
    fn opened(name: &str) -> (WordApp, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("doc4me-ui-md-source-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("note.md");
        std::fs::write(&path, "# Heading\n\nSome text.\n").unwrap();
        let mut a = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::new()), crate::Services::default());
        a.run("file.open", json!({"path": path.to_string_lossy()})).unwrap();
        (a, dir)
    }

    fn source(h: &egui_kittest::Harness<'static, WordApp>) -> String {
        h.state().session.md_source.as_ref().unwrap().text.clone()
    }

    #[test]
    fn the_pane_takes_the_keyboard_and_ctrl_s_saves_what_is_typed() {
        let (mut a, dir) = opened("save");
        a.run("view.markdownSource", json!({})).unwrap();
        let mut h = harness(a);
        let field = h.get_by_label("Markdown Source");
        assert!(field.value().is_some_and(|v| v.contains("# Heading\n\nSome text.")), "the Markdown is shown");
        assert!(field.is_focused(), "the field has the keyboard");
        h.event(egui::Event::Text("พิมพ์ ".into()));
        h.run_steps(2);
        assert!(h.state().session.dirty, "typing is an unsaved change");
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::S);
        h.run_steps(2);
        assert_eq!(std::fs::read_to_string(dir.join("note.md")).unwrap(), "พิมพ์ # Heading\n\nSome text.\n");
        assert!(!h.state().session.dirty);
        assert!(h.state().session.md_source.is_some(), "saving keeps the pane");
        // The caret is after the typed text, in bytes.
        assert_eq!(h.state().session.md_source.as_ref().unwrap().caret, "พิมพ์ ".len());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn ctrl_z_undoes_typing_in_this_visit_only() {
        let (mut a, dir) = opened("undo");
        a.run("view.markdownSource", json!({})).unwrap();
        let mut h = harness(a);
        h.event(egui::Event::Text("Typed. ".into()));
        h.run_steps(2);
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
        h.run_steps(2);
        assert_eq!(source(&h), "# Heading\n\nSome text.\n");
        h.event(egui::Event::Text("Kept. ".into()));
        h.run_steps(2);
        for _ in 0..2 {
            h.state_mut().run("view.markdownSource", json!({})).unwrap();
            h.run_steps(3);
        }
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
        h.run_steps(2);
        assert_eq!(source(&h), "Kept. # Heading\n\nSome text.\n", "an earlier visit's typing isn't undone");
        assert!(h.state_mut().run("edit.undo", json!({})).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn edits_are_greyed_out_and_a_formatted_edit_warns_on_save() {
        let (mut a, dir) = opened("grey");
        a.run("view.markdownSource", json!({})).unwrap();
        assert!(!crate::widgets::enabled(&a, "format.bold"));
        assert!(crate::widgets::enabled(&a, "view.markdownSource"));
        assert!(!crate::chrome::qat_enabled(&a, "edit.undo"));
        a.run("view.markdownSource", json!({})).unwrap();
        a.run("text.insert", json!({"text": "Formatted edit. "})).unwrap();
        a.run("file.save", json!({})).unwrap();
        assert!(a.status_msg.as_ref().is_some_and(|(m, _)| m.contains("writing the Markdown out again")));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_text_over_the_limit_is_refused() {
        let (mut a, dir) = opened("long");
        a.run("view.markdownSource", json!({})).unwrap();
        let mut h = harness(a);
        h.event(egui::Event::Paste("é".repeat(doc4me_engine::cmd::md_source::MAX_SOURCE_BYTES / 2)));
        h.run_steps(2);
        assert_eq!(source(&h), "# Heading\n\nSome text.\n");
        assert!(h.state().status_msg.as_ref().is_some_and(|(m, _)| m.contains("2 MB")));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

#[cfg(test)]
#[path = "window_tests/md_source.rs"]
mod window_md_source;
