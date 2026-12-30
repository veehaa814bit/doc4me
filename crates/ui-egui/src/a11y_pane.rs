//! The Accessibility pane (the checker's findings, grouped, each a jump and maybe a fix) and the
//! Alt Text pane (the selected object's or table's alternative text).

use doc4me_doc::Pos;
use egui::Ui;
use serde_json::{Value, json};

use crate::WordApp;
use crate::theme::{regular, semibold};

/// Review › Check Accessibility: the findings for the document as it is now.
pub fn accessibility(app: &mut WordApp, ui: &mut Ui) {
    if crate::panes::header(ui, "Accessibility") {
        let _ = app.run("view.accessibilityPane", json!({"value": false}));
        return;
    }
    let issues = issues(app, ui);
    if issues.is_empty() {
        ui.label(egui::RichText::new(tl!("No accessibility issues found.")).weak());
        return;
    }
    let mut picked: Option<(Value, Option<Value>)> = None;
    egui::ScrollArea::vertical().show(ui, |ui| {
        for (kind, title) in [("error", "Errors ({n})"), ("warning", "Warnings ({n})"), ("tip", "Tips ({n})")] {
            let group: Vec<&Value> = issues.iter().filter(|i| i["kind"] == kind).collect();
            if group.is_empty() {
                continue;
            }
            let heading = crate::i18n::fmt(tl!(title), &[("n", &group.len().to_string())]);
            egui::CollapsingHeader::new(egui::RichText::new(heading).font(semibold(13.0))).id_salt(("a11y", kind)).default_open(true).show(
                ui,
                |ui| {
                    for (k, i) in group.into_iter().enumerate() {
                        ui.push_id(k, |ui| {
                            let text = crate::i18n::accessibility_issue(i["rule"].as_str().unwrap_or(""), i["issue"].as_str().unwrap_or(""));
                            let r = ui.add(egui::Button::new(egui::RichText::new(text).font(regular(12.5))).frame(false).wrap());
                            if let Some(fix) = i["fix"].as_str() {
                                ui.label(egui::RichText::new(tl!(fix)).small().weak());
                            }
                            if r.clicked() {
                                picked = Some((i.clone(), None));
                            }
                            if let Some(a) = i.get("action").filter(|a| a.is_object())
                                && let Some(label) = a["label"].as_str()
                                && ui.small_button(tl!(label)).clicked()
                            {
                                picked = Some((i.clone(), Some(a.clone())));
                            }
                            ui.add_space(4.0);
                        });
                    }
                },
            );
        }
    });
    if let Some((issue, action)) = picked {
        go_to(app, &issue);
        if let Some(a) = action
            && let Some(cmd) = a["command"].as_str()
        {
            let _ = app.run(cmd, a.get("params").cloned().unwrap_or_else(|| json!({})));
        }
    }
}

/// The checker's findings, kept until the document changes.
fn issues(app: &mut WordApp, ui: &Ui) -> Vec<Value> {
    let key = egui::Id::unique("a11y_issues");
    let stamp = (app.session.document_id(), app.session.rev());
    if let Some((s, v)) = ui.data(|d| d.get_temp::<((u64, u64), Vec<Value>)>(key))
        && s == stamp
    {
        return v;
    }
    let v = doc4me_engine::cmd::accessibility::check(&app.session.doc);
    ui.data_mut(|d| d.insert_temp(key, (stamp, v.clone())));
    v
}

/// Select the object an issue is about, or put the caret where it is.
fn go_to(app: &mut WordApp, issue: &Value) {
    if let Some(sel) = issue.get("select").filter(|s| s.is_object()) {
        // Also when the text is selected already: the same issue picked again.
        if app.run("select.range", sel.clone()).is_ok() {
            crate::mini_toolbar::put_away(app);
        }
    } else if let Some(pos) = issue.get("pos").filter(|p| p.is_object()) {
        let _ = app.run("caret.set", json!({"pos": pos}));
    }
    app.canvas.want_focus = true;
}

/// Alt Text: the selected picture's, shape's, chart's or group's description and decorative mark,
/// or the title and description of the table the caret is in.
pub fn alt_text(app: &mut WordApp, ui: &mut Ui) {
    if crate::panes::header(ui, "Alt Text") {
        let _ = app.run("view.altTextPane", json!({"value": false}));
        return;
    }
    let document = app.session.document_id();
    if let Some((pos, obj)) = doc4me_engine::cmd::objects::selected(&app.session) {
        let decorative = obj.is_decorative();
        ui.label(egui::RichText::new(tl!("Describe what this object shows, for people who can't see it.")).weak());
        ui.add_space(4.0);
        match draft_box(ui, tl!("Description:"), ("alt_obj", &pos), obj.alt_text(), !decorative, true) {
            Draft::Done(text) if still_selected(app, &pos) => {
                let _ = app.run("object.altText", json!({"text": text}));
            }
            Draft::Typing(text) => note_draft(app, "object.altText", json!({"text": text})),
            _ => {}
        }
        ui.add_space(6.0);
        let mut d = decorative;
        if ui.checkbox(&mut d, tl!("Mark as decorative")).changed() {
            let _ = app.run("object.altText", json!({"decorative": d}));
        }
        ui.label(egui::RichText::new(tl!("Decorative objects only add visual interest: screen readers skip them.")).small().weak());
        return;
    }
    let focus = app.session.sel.focus.clone();
    let table = focus
        .path
        .cell()
        .and_then(|(tp, _, _)| app.session.doc.table(focus.story, &tp).map(|t| (tp, t.props.caption.clone(), t.props.description.clone())));
    if let Some((tp, caption, description)) = table {
        ui.label(egui::RichText::new(tl!("Describe what this table shows, for people who can't see it.")).weak());
        ui.add_space(4.0);
        ui.label(tl!("Title:"));
        match draft_box(ui, tl!("Title:"), ("alt_table_title", document, &tp), caption.as_deref().unwrap_or(""), true, false) {
            Draft::Done(t) => {
                let _ = app.run("table.altText", json!({"title": t}));
            }
            Draft::Typing(t) => note_draft(app, "table.altText", json!({"title": t})),
            Draft::None => {}
        }
        ui.add_space(4.0);
        ui.label(tl!("Description:"));
        match draft_box(ui, tl!("Description:"), ("alt_table_text", document, &tp), description.as_deref().unwrap_or(""), true, true) {
            Draft::Done(t) => {
                let _ = app.run("table.altText", json!({"text": t}));
            }
            Draft::Typing(t) => note_draft(app, "table.altText", json!({"text": t})),
            Draft::None => {}
        }
        return;
    }
    ui.label(egui::RichText::new(tl!("Select a picture, shape, chart or table to describe it.")).weak());
}

fn still_selected(app: &WordApp, pos: &Pos) -> bool {
    doc4me_engine::cmd::objects::selected(&app.session).is_some_and(|(p, _)| &p == pos)
}

/// A text box editing `current`; the draft lives in egui memory while it has focus (frame-local
/// buffers lose keystrokes). Returns the new text when editing ends with a change, and what is
/// typed so far until then. `name` is what a screen reader calls it.
fn draft_box(ui: &mut Ui, name: &str, key: impl std::hash::Hash + std::fmt::Debug, current: &str, enabled: bool, multiline: bool) -> Draft {
    let key = egui::Id::unique(key);
    let mut text = ui.data(|d| d.get_temp::<String>(key)).unwrap_or_else(|| current.to_string());
    let edit = if multiline { crate::widgets::text_box(&mut text).desired_rows(5) } else { crate::widgets::text_line(&mut text) };
    let r = ui.add_enabled(enabled, edit.desired_width(f32::INFINITY));
    crate::widgets::name_field(&r, name);
    if r.changed() {
        ui.data_mut(|d| d.insert_temp(key, text.clone()));
    }
    if r.lost_focus() {
        ui.data_mut(|d| d.remove::<String>(key));
        return if text != current { Draft::Done(text) } else { Draft::None };
    }
    if !r.has_focus() {
        ui.data_mut(|d| d.remove::<String>(key));
        return Draft::None;
    }
    if text != current { Draft::Typing(text) } else { Draft::None }
}

/// A text box's edit.
enum Draft {
    None,
    /// Not finished: the box still has the keyboard.
    Typing(String),
    Done(String),
}

/// Alternative text still being typed: what writes it, and what it describes.
pub(crate) struct AltDraft {
    document: u64,
    sel: doc4me_engine::Selection,
    /// The pass its box was drawn in: a box that has gone since holds no draft.
    pass: u64,
    command: &'static str,
    params: serde_json::Value,
}

/// The box being typed into, each time it is drawn, says what it would write.
pub(crate) fn note_draft(app: &mut WordApp, command: &'static str, params: serde_json::Value) {
    let Some(pass) = app.ctx.as_ref().map(egui::Context::cumulative_pass_nr) else { return };
    app.alt_draft = Some(AltDraft { document: app.session.document_id(), sel: app.session.sel.clone(), pass, command, params });
}

/// Write the description still being typed, as a save is about to: only while what it describes is
/// still selected.
pub(crate) fn flush_draft(app: &mut WordApp) {
    let (Some(draft), Some(pass)) = (app.alt_draft.take(), app.ctx.as_ref().map(egui::Context::cumulative_pass_nr)) else { return };
    if draft.pass.saturating_add(1) >= pass && app.session.document_id() == draft.document && app.session.sel == draft.sel {
        let _ = app.session.run(draft.command, &draft.params);
    }
}

#[cfg(test)]
#[path = "window_tests/a11y_pane.rs"]
mod window_a11y_pane;
