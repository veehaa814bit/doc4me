//! Title bar (Quick Access Toolbar, title, search, account) and status bar.

use crate::widgets::SteadyPick as _;
use doc4me_doc::StoryRef;
use egui::{Align2, Rect, Sense, Stroke, Ui, pos2, vec2};
use serde_json::json;

use crate::theme::{Tokens, TypeRung, paint_text, regular, semibold, text_width};
use crate::{WordApp, icons};

/// Missing fonts and the warning text used by font controls.
pub type MissingFontsCache = (std::sync::Arc<Vec<doc4me_engine::cmd::font::MissingFont>>, std::sync::Arc<std::collections::HashMap<String, String>>);
pub type MissingFontsMemo = (std::sync::Weak<doc4me_layout::DocLayout>, MissingFontsCache);

fn qat_button(ui: &mut Ui, app: &mut WordApp, icon: &str, tip: &str, id: &str, enabled: bool) -> egui::Response {
    let t = Tokens::get(ui.ctx());
    let (r, resp) = ui.allocate_exact_size(vec2(26.0, 24.0), Sense::click());
    if resp.hovered() && enabled {
        ui.painter().rect_filled(r, 4.0, t.hover);
    }
    let c = if enabled { t.icon } else { t.text_disabled };
    icons::paint(ui.painter(), Rect::from_center_size(r.center(), vec2(16.0, 16.0)), icon, c, if enabled { t.accent } else { c });
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, tip));
    let sc = crate::widgets::shortcut_text(app, id);
    let resp = resp.on_hover_text(if sc.is_empty() { tip.to_string() } else { format!("{tip} ({sc})") });
    if resp.clicked() && enabled {
        let _ = app.run(id, json!({}));
    }
    resp
}

/// Commands the Quick Access Toolbar's menu offers to show or hide with one click (#376).
const QAT_MENU: [&str; 10] =
    ["file.new", "file.open", "file.save", "file.print", "edit.undo", "edit.redo", "edit.repeat", "review.spelling", "view.readMode", "insert.table"];

/// Match the toolbar's enabled state for keyboard activation too.
pub(crate) fn qat_enabled(app: &WordApp, id: &str) -> bool {
    match id {
        // In the Markdown Source pane the field undoes its own typing (Ctrl+Z).
        "edit.undo" | "edit.redo" if app.session.md_source.is_some() => false,
        "edit.undo" => app.session.can_undo(),
        "edit.redo" => app.session.can_redo(),
        "file.save" => true,
        _ => crate::widgets::enabled(app, id),
    }
}

/// The Quick Access Toolbar (#379): the user's commands (Save, Undo, Redo until customized), each
/// with a right-click menu, then the menu button that customizes it (#376).
fn quick_access(ui: &mut Ui, app: &mut WordApp) {
    let ids: Vec<String> = app.session.ribbon.qat().into_iter().map(str::to_string).collect();
    for (index, id) in ids.iter().enumerate() {
        let id = id.as_str();
        let tip = match id {
            "edit.undo" => crate::i18n::prefixed("Undo", app.session.undo_label().unwrap_or("")),
            "edit.redo" => tl!("Redo").to_string(),
            "file.save" => tl!("Save").to_string(),
            _ => app.session.registry.get(id).map(|s| tl!(s.label).to_string()).unwrap_or_default(),
        };
        let enabled = qat_enabled(app, id);
        let resp = qat_button(ui, app, crate::widgets::command_icon(id), &tip, id, enabled);
        if app.ui.keytips == crate::keytips::Phase::Tabs && ui.is_rect_visible(resp.rect) {
            let label = crate::keytips::qat_label(index, ids.len());
            if label.starts_with(&app.ui.keytip_prefix) {
                app.keytip_rects.push((resp.rect, label));
            }
        }
        crate::widgets::command_menu(&resp, app, id);
        if id == "edit.undo" {
            // The arrow belongs to Undo, not to the button after it.
            ui.add_space(-ui.spacing().item_spacing.x);
            undo_list_button(ui, app, enabled);
        }
    }
    let t = Tokens::get(ui.ctx());
    let (r, _) = ui.allocate_exact_size(vec2(26.0, 24.0), Sense::hover());
    let resp = ui.interact(r, qat_menu_button_id(), Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(r, 4.0, t.hover);
    }
    icons::paint(ui.painter(), Rect::from_center_size(r.center(), vec2(16.0, 16.0)), "more", t.icon, t.accent);
    crate::widgets::name_button(&resp, tl!("Customize Quick Access Toolbar"));
    let resp = resp.on_hover_text(tl!("Customize Quick Access Toolbar"));
    egui::Popup::menu(&resp).show(crate::rtl::inside(|ui| {
        ui.set_min_width(220.0);
        qat_menu(ui, app);
    }));
}

/// Row `i` in the Undo list (zero is the newest action).
fn undo_list_row_id(i: usize) -> egui::Id {
    undo_list_button_id().with(("row", i))
}

fn undo_list_button_id() -> egui::Id {
    egui::Id::unique("qat_undo_list")
}

fn undo_list_rows(app: &WordApp) -> Vec<String> {
    app.session.undo_history().into_iter().map(|label| tl!(label).to_string()).collect()
}

fn undo_list_footer(count: usize) -> String {
    match count {
        0 => tl!("Cancel").to_string(),
        1 => tl!("Undo 1 Action").to_string(),
        n => crate::i18n::fmt(tl!("Undo {n} Actions"), &[("n", &n.to_string())]),
    }
}

/// The drop-down arrow beside Undo opens the recent undo steps.
fn undo_list_button(ui: &mut Ui, app: &mut WordApp, enabled: bool) {
    let t = Tokens::get(ui.ctx());
    let (r, resp) = ui.allocate_exact_size(vec2(12.0, 24.0), Sense::click());
    if resp.hovered() && enabled {
        ui.painter().rect_filled(r, 3.0, t.hover);
    }
    let color = if enabled { t.icon } else { t.text_disabled };
    let c = r.center();
    let a = pos2(c.x - 2.5, c.y - 1.0);
    let b = pos2(c.x, c.y + 1.5);
    let d = pos2(c.x + 2.5, c.y - 1.0);
    ui.painter().line_segment([a, b], Stroke::new(1.2, color));
    ui.painter().line_segment([b, d], Stroke::new(1.2, color));
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, tl!("Undo History")));
    let resp = resp.on_hover_text(tl!("Undo History"));
    egui::Popup::menu(&resp).show(crate::rtl::inside(|ui| undo_list(ui, app)));
}

/// Hover highlights the chosen action and every newer one; clicking undoes them together.
fn undo_list(ui: &mut Ui, app: &mut WordApp) {
    const WIDTH: f32 = 210.0;
    const ROW: f32 = 20.0;
    let t = Tokens::get(ui.ctx());
    let rows = undo_list_rows(app);
    ui.set_width(WIDTH);
    let (mut hovered, mut clicked) = (None, None);
    egui::ScrollArea::vertical().max_height(ROW * 18.0).auto_shrink([false, true]).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        let rects: Vec<Rect> = (0..rows.len())
            .map(|i| {
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
                let resp = ui.interact(r, undo_list_row_id(i), Sense::click());
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, rows.get(i).map_or("", String::as_str)));
                ui.ctx().accesskit_node_builder(resp.id, |node| node.set_role(egui::accesskit::Role::ListBoxOption));
                if resp.hovered() {
                    hovered = Some(i);
                }
                if resp.clicked() {
                    clicked = Some(i);
                }
                r
            })
            .collect();
        for (i, (r, label)) in rects.iter().zip(&rows).enumerate() {
            if hovered.is_some_and(|h| i <= h) {
                ui.painter().rect_filled(*r, 0.0, t.selection);
            }
            ui.painter_at(r.shrink2(vec2(6.0, 0.0))).text(
                crate::rtl::flip_pos(*r, pos2(r.min.x + 6.0, r.center().y)),
                crate::rtl::anchor(egui::Align2::LEFT_CENTER),
                label,
                regular(12.0),
                t.text,
            );
        }
    });
    ui.separator();
    ui.vertical_centered(|ui| {
        // With nothing pointed at it says Cancel, and does it.
        let footer = egui::RichText::new(undo_list_footer(hovered.map_or(0, |i| i + 1))).font(regular(12.0)).color(t.text);
        if ui.add(egui::Button::new(footer).frame(false).min_size(vec2(WIDTH, 0.0))).clicked() {
            ui.close();
        }
    });
    if let Some(i) = clicked {
        let _ = app.run("edit.undoTo", json!({"count": i + 1}));
        ui.close();
    }
}

/// The Quick Access Toolbar's menu button (…), which opens [`qat_menu`].
pub(crate) fn qat_menu_button_id() -> egui::Id {
    egui::Id::unique("qat_menu_button")
}

/// The Quick Access Toolbar's menu: common commands to show or hide, and More Commands…
pub(crate) fn qat_menu(ui: &mut Ui, app: &mut WordApp) {
    ui.label(egui::RichText::new(tl!("Customize Quick Access Toolbar")).font(semibold(12.0)));
    ui.separator();
    for id in QAT_MENU {
        let Some(label) = app.session.registry.get(id).map(|s| tl!(s.label).to_string()) else { continue };
        let on = app.session.ribbon.qat().contains(&id);
        let mark = egui::RichText::new("✓");
        let mark = if on { mark } else { mark.color(egui::Color32::TRANSPARENT) };
        let row = ui.add(egui::Button::new((mark, label.as_str())).selected(on));
        crate::widgets::say_menu_item(&row, &label, Some(on));
        if row.clicked() {
            let key = if on { "qatRemove" } else { "qatAdd" };
            let _ = app.run("tools.customizeRibbon", json!({ key: id }));
        }
    }
    ui.separator();
    if crate::widgets::menu_choice(ui, tl!("More Commands…")).clicked() {
        crate::dialogs_ribbon::open(app, crate::dialogs_ribbon::Page::QuickAccess);
        ui.close();
    }
}

/// Height of the macOS integrated title bar (#225). AppKit draws the traffic lights itself, centred
/// in the standard 28 pt title-bar band at the top of the window; moving them would take AppKit
/// calls (`unsafe`, which the workspace forbids). So the title bar is that band: the lights sit
/// vertically centred in it, with the controls beside them.
pub const MAC_TITLE_BAR: f32 = 28.0;
/// The traffic lights as AppKit lays them out: button diameter, centre-to-centre pitch and the
/// first button's left edge (8–10 pt depending on the macOS version; the larger value keeps the
/// gap after them from shrinking).
const MAC_LIGHT: f32 = 12.0;
const MAC_LIGHT_PITCH: f32 = 20.0;
const MAC_LIGHTS_LEFT: f32 = 10.0;
/// Where title-bar content starts to the right of the traffic lights (the title bar here, the
/// Backstage back button, #222): the end of the three lights plus the same gap the lights keep
/// from the top of the window.
pub const MAC_CONTENT_LEFT: f32 = MAC_LIGHTS_LEFT + 2.0 * MAC_LIGHT_PITCH + MAC_LIGHT + (MAC_TITLE_BAR - MAC_LIGHT) / 2.0;

/// The AutoSave switch pressed (a click, or Alt, Z, A): on or off, or Save As first where AutoSave
/// needs a file the user saved (#196).
pub(crate) fn press_autosave(app: &mut WordApp) {
    match app.autosave_switch_block() {
        None => {
            let _ = app.run("file.autosave", json!({}));
        }
        // AutoSave comes on once Save As has saved (maybe on a later frame, #94).
        Some(b) if b.save_as_helps() => {
            let _ = app.save_as(crate::file_dialogs::AfterSave::AutoSave);
        }
        Some(b) => app.status(b.reason()),
    }
}

/// The AutoFormat switch pressed (a click, or Alt, Z, F): typed Arabic digits become Thai digits
/// while it is on, and turning it on converts the document's digits once (`file.autoFormat`).
pub(crate) fn press_autoformat(app: &mut WordApp) {
    if let Err(e) = app.run("file.autoFormat", json!({})) {
        app.status(e.to_string());
    }
}

/// A title-bar switch: a 30 × 16 pill with its knob right when on, dimmed when `blocked`.
fn title_switch(ui: &mut Ui, t: &Tokens, on: bool, blocked: bool) -> (Rect, egui::Response) {
    let (r, resp) = ui.allocate_exact_size(vec2(30.0, 16.0), Sense::click());
    let (fill, stroke, knob_fill) = match (blocked, on) {
        (true, _) => (t.input.gamma_multiply(0.5), t.border.gamma_multiply(0.7), t.text_dim.gamma_multiply(0.45)),
        (false, true) => (t.accent, t.accent, t.on_accent),
        (false, false) => (t.input, t.border_strong, t.text_dim),
    };
    ui.painter().rect(r, 8.0, fill, Stroke::new(1.0, stroke), egui::StrokeKind::Inside);
    let knob = if on != crate::rtl::on() { r.max.x - 8.0 } else { r.min.x + 8.0 };
    ui.painter().circle_filled(pos2(knob, r.center().y), 5.0, knob_fill);
    (r, resp)
}

pub fn title_bar(app: &mut WordApp, ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
    // macOS: shorter, so the system's traffic lights are centred in it; the tallest controls
    // shrink to keep a margin above and below them.
    let mac = app.integrated_titlebar;
    let left = if mac { MAC_CONTENT_LEFT as i8 } else { 8 };
    let control_h = if mac { 22.0 } else { 26.0 };
    egui::Panel::top("title_bar")
        .exact_size(if mac { MAC_TITLE_BAR } else { 38.0 })
        .frame(egui::Frame::NONE.fill(t.title_bar).inner_margin(egui::Margin { left, right: 10, top: 0, bottom: 0 }))
        .show(
            ui,
            crate::rtl::inside(|ui| {
                crate::band_motifs::paint(ui.painter(), ui.clip_rect(), app.ui.band_motif, t.dark);
                let full = ui.max_rect();
                // Drag the window by the title bar (integrated title bar on macOS).
                let drag = ui.interact(full, ui.scope_id().with("title_drag"), Sense::click_and_drag());
                crate::widgets::name_field(&drag, tl!("Title Bar"));
                if drag.drag_started() {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
                }
                if drag.double_clicked() {
                    let max = ui.ctx().input(|i| i.viewport().maximized.unwrap_or(false));
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Maximized(!max));
                }
                let mut qat_end = full.min.x;
                let mut right_start = full.max.x;
                ui.horizontal_centered(|ui| {
                    ui.spacing_mut().item_spacing = vec2(2.0, 0.0);
                    // AutoSave switch: greyed out, with the reason as its tooltip, when AutoSave can't
                    // cover the document (#196, #176); clicking it then offers Save As where that helps.
                    let block = app.autosave_switch_block();
                    let on = app.autosaves();
                    let label = if block.is_some() { t.text_dim.gamma_multiply(0.6) } else { t.text_dim };
                    // The word beside the switch is part of it, as is AutoFormat's.
                    let words =
                        |text: &str, color| egui::Label::new(egui::RichText::new(text).font(regular(11.5)).color(color)).sense(Sense::click());
                    let said = ui.add(words(tl!("AutoSave"), label));
                    let (r, resp) = title_switch(ui, &t, on, block.is_some());
                    let tip = block
                        .as_ref()
                        .map_or_else(|| tl!("AutoSave saves every change to the file (needs a saved document)").to_string(), |b| b.reason());
                    // Alt, Z, A: the switch's keytip.
                    if app.ui.keytips == crate::keytips::Phase::Tabs && "ZA".starts_with(app.ui.keytip_prefix.as_str()) {
                        app.keytip_rects.push((r, "ZA".into()));
                    }
                    let on = app.autosaves();
                    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, on, tl!("AutoSave")));
                    if said.on_hover_text(&tip).clicked() | resp.on_hover_text(tip).clicked() {
                        press_autosave(app);
                    }
                    // AutoFormat switch, beside AutoSave: typed Arabic digits become Thai digits.
                    ui.add_space(8.0);
                    let said = ui.add(words(crate::i18n::tc("titlebar", "AutoFormat"), t.text_dim));
                    let (r, resp) = title_switch(ui, &t, app.session.prefs.auto_thai_digits, false);
                    // Alt, Z, F: the switch's keytip.
                    if app.ui.keytips == crate::keytips::Phase::Tabs && "ZF".starts_with(app.ui.keytip_prefix.as_str()) {
                        app.keytip_rects.push((r, "ZF".into()));
                    }
                    // Its tooltip names what it does in every interface language.
                    let tip = tl!("Convert to Thai Digits");
                    let on = app.session.prefs.auto_thai_digits;
                    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, on, tip));
                    if said.on_hover_text(tip).clicked() | resp.on_hover_text(tip).clicked() {
                        press_autoformat(app);
                    }
                    ui.add_space(8.0);
                    if app.ui.quick_access_toolbar {
                        quick_access(ui, app);
                    }
                    qat_end = if crate::rtl::on() { full.min.x + full.max.x - ui.min_rect().min.x } else { ui.min_rect().max.x };
                    ui.with_layout(crate::rtl::far_side(ui, egui::Align::Center), |ui| {
                        // Account / community.
                        let (r, resp) = ui.allocate_exact_size(vec2(control_h, control_h), Sense::click());
                        ui.painter().circle_filled(r.center(), control_h / 2.0 - 1.0, t.accent);
                        let initials: String = app.session.user_initials().chars().take(2).collect();
                        ui.painter().text(r.center(), Align2::CENTER_CENTER, initials, semibold(10.5), t.on_accent);
                        crate::widgets::name_button(&resp, tl!("Account"));
                        let resp =
                            resp.on_hover_text(crate::i18n::fmt(tl!("{name}: set your name in File › Options"), &[("name", &app.session.author)]));
                        egui::Popup::menu(&resp).show(crate::rtl::inside(|ui| {
                            ui.label(tl!("Editing"));
                            ui.separator();
                            let view_only = app.session.view_only;
                            let track = app.session.doc.settings.track_changes;
                            if ui.pick_label(!view_only && !track, tl!("Editing — edit the document directly")).clicked() {
                                let _ = app.run("review.viewOnly", json!({"value": false}));
                                let _ = app.run("review.trackChanges", json!({"value": false}));
                                ui.close();
                            }
                            if ui.pick_label(!view_only && track, tl!("Reviewing — edits become suggestions")).clicked() {
                                let _ = app.run("review.viewOnly", json!({"value": false}));
                                let _ = app.run("review.trackChanges", json!({"value": true}));
                                ui.close();
                            }
                            if ui.pick_label(view_only, tl!("View only — no changes or suggestions")).clicked() {
                                let _ = app.run("review.viewOnly", json!({"value": true}));
                                ui.close();
                            }
                        }));
                        ui.add_space(8.0);
                        // Search ("Tell me"): narrower where the window is, down to its icon alone.
                        let room = ui.available_width() - 8.0;
                        let search_w = if room < 90.0 { control_h } else { room.min(260.0) };
                        let (r, resp) = ui.allocate_exact_size(vec2(search_w, control_h), Sense::click());
                        ui.painter().rect(
                            r,
                            6.0,
                            if resp.hovered() { t.input } else { t.ribbon },
                            Stroke::new(1.0, t.border),
                            egui::StrokeKind::Inside,
                        );
                        icons::paint(
                            ui.painter(),
                            crate::rtl::flip(r, Rect::from_center_size(pos2(r.min.x + (search_w / 2.0).min(16.0), r.center().y), vec2(16.0, 16.0))),
                            "search",
                            t.text_dim,
                            t.accent,
                        );
                        let ph = tl!("Search commands and help");
                        crate::widgets::name_button(&resp, ph);
                        let pfont = TypeRung::Control.regular();
                        let ptrack = TypeRung::Control.tracking();
                        paint_text(
                            &ui.painter_at(r.shrink2(vec2(4.0, 0.0))),
                            crate::rtl::flip_pos(r, pos2(r.min.x + 30.0, r.center().y - TypeRung::Control.line_height() / 2.0)),
                            crate::rtl::anchor(Align2::LEFT_TOP),
                            ph,
                            &pfont,
                            ptrack,
                            t.text_dim,
                        );
                        if resp.clicked() {
                            let _ = app.run("ui.dialog", json!({"name": "commands"}));
                        }
                        right_start = if crate::rtl::on() { full.min.x + full.max.x - ui.min_rect().max.x } else { ui.min_rect().min.x };
                    });
                });
                // Centred title.
                let title = format!(
                    "{} — {}",
                    app.title_stem(),
                    if app.session.dirty {
                        tl!("Edited")
                    } else if app.session.path.is_some() {
                        tl!("Saved")
                    } else {
                        tl!("Not saved")
                    }
                );
                let font = TypeRung::Chrome.semibold();
                let track = TypeRung::Chrome.tracking();
                let w = text_width(ui.painter(), &title, &font, track, t.text);
                let cx = full.center().x;
                // Alt, B: save the document under another name or in another place.
                if app.ui.keytips == crate::keytips::Phase::Tabs && app.ui.keytip_prefix.is_empty() {
                    let at = if cx - w / 2.0 > qat_end + 10.0 { cx - w / 2.0 - 20.0 } else { qat_end + 6.0 };
                    app.keytip_rects
                        .push((crate::rtl::flip(full, Rect::from_min_size(pos2(at, full.center().y - 8.0), vec2(16.0, 16.0))), "B".into()));
                }
                if cx - w / 2.0 > qat_end + 10.0 && cx + w / 2.0 < right_start - 10.0 {
                    // A click on the name renames the document; a drag still moves the window.
                    let place = Rect::from_center_size(pos2(cx, full.center().y), vec2(w + 12.0, TypeRung::Chrome.line_height() + 6.0));
                    let resp = ui.interact(place, ui.scope_id().with("title_name"), Sense::click_and_drag());
                    crate::widgets::name_button(&resp, &title);
                    if resp.hovered() || resp.has_focus() {
                        ui.painter().rect_filled(place, 4.0, t.hover);
                    }
                    if resp.drag_started() {
                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
                    }
                    if resp.on_hover_text(tl!("Rename Document")).clicked() {
                        let _ = app.run("file.rename", json!({}));
                    }
                    paint_text(
                        ui.painter(),
                        pos2(cx - w / 2.0, full.center().y - TypeRung::Chrome.line_height() / 2.0),
                        Align2::LEFT_TOP,
                        &title,
                        &font,
                        track,
                        t.text,
                    );
                }
            }),
        );
}

pub fn status_bar(app: &mut WordApp, ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
    egui::Panel::bottom("status")
        .exact_size(26.0)
        .frame(
            egui::Frame::NONE
                .fill(t.status_bar)
                .inner_margin(egui::Margin { left: 12, right: 12, top: 0, bottom: 0 })
                .stroke(Stroke::new(1.0, t.border)),
        )
        .show(
            ui,
            crate::rtl::inside(|ui| {
                crate::ribbon_keys::stop(ui, crate::ribbon_keys::Region::Status, ui.max_rect());
                let controls_key = ui.scope_id().with("status_controls_width");
                ui.horizontal_centered(|ui| {
                    ui.spacing_mut().item_spacing = vec2(14.0, 0.0);
                    // The texts stop before the controls on the right, whose width is the last frame's.
                    let controls_w = ui.data(|d| d.get_temp::<f32>(controls_key)).unwrap_or(0.0);
                    let limit = ui.max_rect().width() - controls_w - 14.0;
                    let message =
                        app.status_msg.as_ref().filter(|(_, at)| crate::now_ms() - at < 6000.0).map(|(m, _)| crate::i18n::refusal(m).into_owned());
                    let message_w = message.as_deref().map_or(0.0, |m| {
                        text_width(ui.painter(), m, &TypeRung::Caption.regular(), TypeRung::Caption.tracking(), t.accent_text) + 1.0
                    });
                    // In a narrow window a text that doesn't fit is left out; a message goes before all of
                    // them but the page number.
                    let texts_end = limit - if message_w > 0.0 { message_w.min(220.0) + 14.0 } else { 0.0 };
                    // How far into the bar the next text goes.
                    let used =
                        |ui: &Ui| if crate::rtl::on() { ui.max_rect().max.x - ui.cursor().max.x } else { ui.cursor().min.x - ui.max_rect().min.x };
                    let room = |ui: &Ui, w: f32, end: f32| used(ui) + w <= end;
                    let l = app.session.layout();
                    // The page in view, as in Word: the caret's while it is on screen.
                    let page = match app.canvas.viewed_page {
                        Some(p) => p.min(l.pages.len().saturating_sub(1)) + 1,
                        None => l.caret_on(&app.session.sel.focus, app.session.page_hint).map(|c| c.page + 1).unwrap_or(1),
                    };
                    // Go To with the platform's shortcut (Ctrl+Alt+G; ⌘⌥G on macOS).
                    let go_to = format!("{} ({})", tl!("Go To"), crate::widgets::shortcut_text(app, "edit.goto"));
                    let st = |ui: &mut Ui, s: &str| {
                        let font = TypeRung::Caption.regular();
                        let track = TypeRung::Caption.tracking();
                        let w = text_width(ui.painter(), s, &font, track, t.text_dim);
                        let (r, resp) = ui.allocate_exact_size(vec2(w + 1.0, TypeRung::Caption.line_height()), Sense::click());
                        paint_text(ui.painter(), pos2(r.min.x, r.min.y), Align2::LEFT_TOP, s, &font, track, t.text_dim);
                        crate::widgets::name_button(&resp, s);
                        resp
                    };
                    // The texts after the page number: only where there is room.
                    let fits = |ui: &Ui, s: &str, end: f32| {
                        room(ui, text_width(ui.painter(), s, &TypeRung::Caption.regular(), TypeRung::Caption.tracking(), t.text_dim) + 1.0, end)
                    };
                    if st(ui, &crate::i18n::fmt(tl!("Page {page} of {pages}"), &[("page", &page.to_string()), ("pages", &l.pages.len().to_string())]))
                        .on_hover_text(go_to)
                        .clicked()
                    {
                        let _ = app.run("ui.dialog", json!({"name": "goto"}));
                    }
                    let words = app.cached_status_count();
                    let kind = app.ui.status_count;
                    // A selected picture/shape/text box isn't a text selection: show the total.
                    let wtxt = if app.session.sel.is_collapsed() || crate::objects::selected(app).is_some() {
                        crate::i18n::fmt(tl!(kind.total()), &[("words", &words.to_string())])
                    } else {
                        let sw = kind.count(&app.session.selected_text());
                        crate::i18n::fmt(tl!(kind.selected()), &[("selected", &sw.to_string()), ("words", &words.to_string())])
                    };
                    if fits(ui, &wtxt, texts_end) {
                        let resp = st(ui, &wtxt);
                        // What is counted, as in File › Options › Advanced.
                        resp.context_menu(crate::rtl::inside(|ui| {
                            for unit in crate::ui_commands::StatusCount::ALL {
                                if ui.selectable_label(unit == kind, tl!(unit.label())).clicked() {
                                    let _ = app.run("ui.statusCount", json!({"value": unit.code()}));
                                    ui.close();
                                }
                            }
                        }));
                        if resp.clicked() {
                            let _ = app.run("ui.dialog", json!({"name": "wordCount"}));
                        }
                    }
                    if app.session.sel.focus.story != StoryRef::Body && !crate::canvas::in_text_box(app) {
                        use doc4me_doc::PartKind;
                        let kind = match app.session.sel.focus.story {
                            StoryRef::Part(id) => app.session.doc.parts.get(&id).map(|p| p.kind),
                            _ => None,
                        };
                        let said = match kind {
                            Some(PartKind::Footnote) => tl!("Editing footnote"),
                            Some(PartKind::Endnote) => tl!("Editing endnote"),
                            _ => tl!("Editing header/footer"),
                        };
                        if fits(ui, said, texts_end) {
                            st(ui, said);
                        }
                    }
                    // The language at the caret; a click sets the proofing language (Review › Language).
                    let (lang, missing) = crate::ribbon::caret_language_status(app);
                    let tip =
                        if missing { "Spelling isn't checked: add a dictionary for this language in Options › Proofing." } else { "Language" };
                    if fits(ui, &lang, texts_end) {
                        let resp = st(ui, &lang).on_hover_text(tl!(tip));
                        egui::Popup::menu(&resp).show(crate::rtl::inside(|ui| {
                            ui.set_min_width(200.0);
                            crate::ribbon::language_menu(ui, app);
                        }));
                    }
                    let tracking = tl!("Track Changes: On");
                    if app.session.doc.settings.track_changes && fits(ui, tracking, texts_end) {
                        st(ui, tracking);
                    }
                    let missing = app.cached_missing_fonts(&l).0;
                    let count = missing.iter().filter(|f| !f.metric_compatible).count();
                    let label = if count == 1 {
                        tl!("1 font not installed").to_string()
                    } else {
                        crate::i18n::fmt(tl!("{n} fonts not installed"), &[("n", &count.to_string())])
                    };
                    let label_w = 17.0 + text_width(ui.painter(), &label, &TypeRung::Caption.regular(), TypeRung::Caption.tracking(), t.text_dim);
                    if count > 0 && room(ui, label_w, texts_end) {
                        let (r, resp) = ui.allocate_exact_size(vec2(label_w, TypeRung::Caption.line_height()), Sense::click());
                        crate::widgets::paint_font_warning(
                            ui.painter(),
                            crate::rtl::flip(r, Rect::from_min_size(pos2(r.min.x, r.center().y - 6.5), vec2(13.0, 13.0))),
                        );
                        paint_text(
                            ui.painter(),
                            crate::rtl::flip_pos(r, pos2(r.min.x + 17.0, r.min.y)),
                            crate::rtl::anchor(Align2::LEFT_TOP),
                            &label,
                            &TypeRung::Caption.regular(),
                            TypeRung::Caption.tracking(),
                            t.text_dim,
                        );
                        crate::widgets::name_button(&resp, &label);
                        let resp = resp.on_hover_text(tl!("Shown in substitute fonts. Click for details."));
                        egui::Popup::menu(&resp).show(crate::rtl::inside(|ui| {
                            ui.set_min_width(260.0);
                            ui.label(egui::RichText::new(tl!("Not installed — shown as")).strong());
                            const SHOWN: usize = 20;
                            for f in missing.iter().filter(|f| !f.metric_compatible).take(SHOWN) {
                                ui.label(format!("{} → {}", f.font, f.shown_as.join(", ")));
                            }
                            if count > SHOWN {
                                ui.label(crate::i18n::fmt(tl!("…and {n} more"), &[("n", &(count - SHOWN).to_string())]));
                            }
                            ui.separator();
                            if missing.iter().any(|f| f.download.is_some()) && ui.button(tl!("Get the Missing Fonts…")).clicked() {
                                let _ = app.run("ui.dialog", json!({"name": "fontDownload"}));
                                ui.close();
                            }
                            if ui.button(tl!("Add Font…")).clicked() {
                                let _ = app.run("font.add", json!({}));
                                ui.close();
                            }
                        }));
                    }
                    if app.session.prefs.overtype
                        && fits(ui, tl!("Overtype"), texts_end)
                        && st(ui, tl!("Overtype")).on_hover_text(tl!("Click to switch back to inserting")).clicked()
                    {
                        let _ = app.run("text.overtype", json!({"value": false}));
                    }
                    // F8: Word's Selection Mode indicator.
                    if app.session.extend_mode && fits(ui, tl!("Extend Selection"), texts_end) {
                        st(ui, tl!("Extend Selection"));
                    }
                    // F2 / Shift+F2 wait for Enter, as Word asks.
                    if let Some(m) = &app.session.move_text {
                        let asked = tl!(if m.copy { "Copy to where?" } else { "Move to where?" });
                        if fits(ui, asked, texts_end) {
                            st(ui, asked);
                        }
                    }
                    // A protected form's selected field: its status bar text.
                    if let Some(s) = crate::form_fields::status_text(app)
                        && fits(ui, &s, texts_end)
                    {
                        st(ui, &s);
                    }
                    if let Some(msg) = &message {
                        // Cut short where the controls begin; pointing at it shows the whole message.
                        let w = message_w.min((limit - used(ui)).max(0.0));
                        let (r, resp) = ui.allocate_exact_size(vec2(w, TypeRung::Caption.line_height()), Sense::hover());
                        let format = egui::TextFormat {
                            font_id: TypeRung::Caption.regular(),
                            extra_letter_spacing: TypeRung::Caption.tracking(),
                            color: t.accent_text,
                            ..Default::default()
                        };
                        let mut job = egui::text::LayoutJob::single_section(msg.clone(), format);
                        job.wrap = egui::text::TextWrapping::truncate_at_width(w);
                        let galley = ui.painter().layout_job(job);
                        // Said by a screen reader as it comes up.
                        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, msg));
                        ui.ctx().accesskit_node_builder(resp.id, |node| node.set_live(egui::accesskit::Live::Polite));
                        if galley.elided {
                            resp.on_hover_text(msg);
                        }
                        ui.painter().galley(r.min, galley, t.accent_text);
                    }
                    let mut controls_width = 0.0;
                    ui.with_layout(crate::rtl::far_side(ui, egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing = vec2(4.0, 0.0);
                        let reading = app.session.view.read_mode;
                        let z = (if reading { app.session.view.read_zoom } else { app.canvas.scale / crate::canvas::PX_PER_PT } * 100.0).round();
                        let ztxt = format!("{z}%");
                        let zfont = TypeRung::Caption.regular();
                        let ztrack = TypeRung::Caption.tracking();
                        // As wide as the widest there is, so the buttons beside it stay where they are.
                        let zw = text_width(ui.painter(), &ztxt, &zfont, ztrack, t.text_dim);
                        let most = text_width(ui.painter(), "500%", &zfont, ztrack, t.text_dim).max(zw);
                        let (zr, zresp) = ui.allocate_exact_size(vec2(most + 1.0, TypeRung::Caption.line_height()), Sense::click());
                        paint_text(ui.painter(), pos2(zr.max.x - 1.0 - zw, zr.min.y), Align2::LEFT_TOP, &ztxt, &zfont, ztrack, t.text_dim);
                        crate::widgets::name_button(&zresp, &format!("{} {ztxt}", tl!("Zoom")));
                        if zresp.clicked() && !reading {
                            let _ = app.run("ui.dialog", json!({ "name": "zoom" }));
                        }
                        if small_icon(ui, "plus", tl!("Zoom In")) {
                            if reading {
                                let _ = app.run("view.readTextSize", json!({"value": (z + 10.0).min(150.0)}));
                            } else {
                                let _ = app.run("view.zoomIn", json!({}));
                            }
                        }
                        // Reading zoom changes only reading presentation, never the normal view zoom.
                        let mut v = if reading { app.session.view.read_zoom } else { app.canvas.scale / crate::canvas::PX_PER_PT };
                        let slider = egui::Slider::new(&mut v, if reading { 0.75..=1.5 } else { 0.1..=5.0 }).logarithmic(!reading).show_value(false);
                        ui.spacing_mut().slider_width = 110.0;
                        // egui paints the rail in the input fill, which is the status bar's own colour
                        // in the dark theme; the input border shows in both. The knob takes that fill
                        // too, so a thin rail (as Word draws it) keeps the knob standing out.
                        let changed = ui
                            .scope(|ui| {
                                ui.visuals_mut().widgets.inactive.bg_fill = t.input_border;
                                ui.spacing_mut().slider_rail_height = 3.0;
                                let resp = ui.add(slider);
                                crate::widgets::name_field(&resp, tl!("Zoom"));
                                resp.changed()
                            })
                            .inner;
                        if changed {
                            let command = if reading { "view.readTextSize" } else { "view.zoom" };
                            let _ = app.run(command, json!({"value": (v * 100.0).round()}));
                        }
                        if small_icon(ui, "minus", tl!("Zoom Out")) {
                            if reading {
                                let _ = app.run("view.readTextSize", json!({"value": (z - 10.0).max(75.0)}));
                            } else {
                                let _ = app.run("view.zoomOut", json!({}));
                            }
                        }
                        ui.add_space(10.0);
                        let mode = app.session.view.mode;
                        let read = app.session.view.read_mode;
                        for (icon, id, tip, on) in [
                            ("webLayout", "view.webLayout", tl!("Web Layout"), mode == doc4me_layout::ViewMode::Web),
                            ("printLayout", "view.printLayout", tl!("Print Layout"), mode == doc4me_layout::ViewMode::Print && !read),
                            ("readMode", "view.readMode", tl!("Read Mode"), read),
                        ] {
                            let (r, resp) = ui.allocate_exact_size(vec2(22.0, 20.0), Sense::click());
                            if on {
                                ui.painter().rect_filled(r, 3.0, t.checked);
                            } else if resp.hovered() {
                                ui.painter().rect_filled(r, 3.0, t.hover);
                            }
                            icons::paint(ui.painter(), r.shrink(3.0), icon, t.icon, t.accent);
                            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, tip));
                            if resp.on_hover_text(tip).clicked() {
                                let _ = app.run(id, json!({}));
                            }
                        }
                        ui.add_space(8.0);
                        let focus = tl!("Focus");
                        let focus_w = ui.ctx().fonts_mut(|f| f.layout_no_wrap(focus.to_string(), regular(11.5), t.text_dim).size().x);
                        let (r, resp) = ui.allocate_exact_size(vec2((focus_w + 26.0).max(56.0), 20.0), Sense::click());
                        if resp.hovered() {
                            ui.painter().rect_filled(r, 3.0, t.hover);
                        }
                        icons::paint(
                            ui.painter(),
                            crate::rtl::flip(r, Rect::from_min_size(r.min + vec2(2.0, 2.0), vec2(16.0, 16.0))),
                            "focus",
                            t.icon,
                            t.accent,
                        );
                        let ffont = TypeRung::Caption.regular();
                        let ftrack = TypeRung::Caption.tracking();
                        paint_text(
                            ui.painter(),
                            crate::rtl::flip_pos(r, pos2(r.min.x + 22.0, r.center().y - TypeRung::Caption.line_height() / 2.0)),
                            crate::rtl::anchor(Align2::LEFT_TOP),
                            focus,
                            &ffont,
                            ftrack,
                            t.text_dim,
                        );
                        crate::widgets::name_button(&resp, focus);
                        controls_width = if crate::rtl::on() { r.max.x - ui.max_rect().min.x } else { ui.max_rect().max.x - r.min.x };
                        if resp.clicked() {
                            let _ = app.run("view.focus", json!({}));
                        }
                    });
                    let width: f32 = controls_width;
                    if (width - controls_w).abs() > 0.5 {
                        ui.data_mut(|d| d.insert_temp(controls_key, width));
                        ui.ctx().request_repaint();
                    }
                });
            }),
        );
}

fn small_icon(ui: &mut Ui, icon: &str, tip: &str) -> bool {
    let t = Tokens::get(ui.ctx());
    let (r, resp) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(r, 3.0, t.hover);
    }
    icons::paint(ui.painter(), r.shrink(3.0), icon, t.icon, t.accent);
    crate::widgets::name_button(&resp, tip);
    resp.on_hover_text(tip).clicked()
}

impl WordApp {
    /// Missing fonts for a layout, recomputed only when the layout changes.
    pub fn cached_missing_fonts(&mut self, layout: &std::sync::Arc<doc4me_layout::DocLayout>) -> MissingFontsCache {
        if !self.missing_fonts.0.upgrade().is_some_and(|seen| std::sync::Arc::ptr_eq(&seen, layout)) {
            let found = doc4me_engine::cmd::font::missing_fonts(layout);
            let warnings =
                found.iter().filter(|f| !f.metric_compatible).map(|f| (doc4me_engine::cmd::font::font_key(&f.font), f.shown_as.join(", "))).collect();
            self.missing_fonts = (std::sync::Arc::downgrade(layout), (std::sync::Arc::new(found), std::sync::Arc::new(warnings)));
        }
        self.missing_fonts.1.clone()
    }

    pub fn font_box_warning(&mut self, font: &str) -> Option<String> {
        let ahead = self.session.sel.is_collapsed();
        self.font_box_warning_or(font, ahead)
    }

    pub fn font_dialog_warning(&mut self, font: &str) -> Option<String> {
        self.font_box_warning_or(font, true)
    }

    pub fn east_asian_font_box_warning(&mut self, font_ea: &str, font: &str) -> Option<String> {
        if font_ea.trim().is_empty() || font_ea.eq_ignore_ascii_case(font) {
            return None;
        }
        let shown = doc4me_layout::east_asian_drawn_family(&self.session.doc, font_ea, font)?;
        doc4me_engine::cmd::font::warns(font_ea, &shown).then_some(shown)
    }

    fn font_box_warning_or(&mut self, font: &str, ahead: bool) -> Option<String> {
        let layout = self.session.layout();
        let key = doc4me_engine::cmd::font::font_key(font);
        if let Some(shown) = self.cached_missing_fonts(&layout).1.get(&key) {
            return Some(shown.clone());
        }
        let shown = ahead.then(|| doc4me_engine::cmd::font::shown_as_in(&self.session.doc, font)).flatten()?;
        doc4me_engine::cmd::font::warns(font, &shown).then_some(shown)
    }

    /// The status bar's count (words or characters), recomputed only when the document changes.
    pub fn cached_status_count(&mut self) -> usize {
        if self.ui.status_count == crate::ui_commands::StatusCount::Words {
            return self.cached_word_count();
        }
        let key = (self.session.rev(), self.session.prefs.count_notes, self.ui.status_count);
        if self.char_count.0 != Some(key) {
            let with_spaces = self.ui.status_count == crate::ui_commands::StatusCount::Characters;
            let stats = self.session.run("review.wordCount", &json!({})).unwrap_or_default();
            let n = stats.get(if with_spaces { "charactersWithSpaces" } else { "characters" }).and_then(serde_json::Value::as_u64).unwrap_or(0);
            self.char_count = (Some(key), usize::try_from(n).unwrap_or(usize::MAX));
        }
        self.char_count.1
    }

    /// Word count, recomputed only when the document changes.
    pub fn cached_word_count(&mut self) -> usize {
        // The count option changes the count without a document change.
        let key = self.session.rev().wrapping_mul(2) | u64::from(self.session.prefs.count_notes);
        if self.word_count.0 != key {
            self.word_count = (key, self.session.word_count());
        }
        self.word_count.1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mac_title_bar_centres_and_clears_the_traffic_lights() {
        // The lights are centred in the bar, and content keeps the same gap after them.
        let margin = (MAC_TITLE_BAR - MAC_LIGHT) / 2.0;
        let lights_end = MAC_LIGHTS_LEFT + 2.0 * MAC_LIGHT_PITCH + MAC_LIGHT;
        assert_eq!(MAC_CONTENT_LEFT - lights_end, margin);
        // `egui::Margin` is in `i8`.
        assert!(MAC_CONTENT_LEFT <= f32::from(i8::MAX));
    }

    /// The status bar shows the zoom the Zoom dialog or a View command set, without another event.
    #[test]
    fn the_status_bar_follows_a_zoom_command() {
        let app = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::from_text("Text")), crate::Services::default());
        let mut h = egui_kittest::Harness::builder().with_size(vec2(1440.0, 900.0)).build_ui_state(
            |ui, app: &mut WordApp| {
                let ctx = ui.ctx().clone();
                app.logic(&ctx);
                app.ui(ui);
            },
            app,
        );
        h.run_steps(4);
        for (value, shown) in [(150.0, "150%"), (70.0, "70%")] {
            h.state_mut().run("view.zoom", json!({"value": value})).unwrap();
            // The page asks for the frame in which the bar catches up.
            h.step();
            let delay = h.output().viewport_output.get(&egui::ViewportId::ROOT).map(|v| v.repaint_delay);
            assert_eq!(delay, Some(std::time::Duration::ZERO));
            h.step();
            let z = h.state().canvas.scale / crate::canvas::PX_PER_PT * 100.0;
            assert_eq!(format!("{}%", z.round()), shown);
            assert!(painted_text(&h).iter().any(|t| t == shown), "{shown}: {:?}", painted_text(&h));
        }
    }

    fn painted_text(h: &egui_kittest::Harness<'_, WordApp>) -> Vec<String> {
        fn walk(shape: &egui::Shape, out: &mut Vec<String>) {
            match shape {
                egui::Shape::Text(t) => out.push(t.galley.text().to_string()),
                egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
                _ => {}
            }
        }
        let mut out = Vec::new();
        h.output().shapes.iter().for_each(|s| walk(&s.shape, &mut out));
        out
    }

    /// The zoom slider's rail took the input fill, the status bar's own colour in the dark
    /// theme, so only its knob showed.
    #[test]
    fn zoom_slider_rail_shows_in_the_dark_theme() {
        fn rails(shape: &egui::Shape, fill: egui::Color32, out: &mut Vec<egui::Rect>) {
            match shape {
                egui::Shape::Rect(r) if r.fill == fill => out.push(r.rect),
                egui::Shape::Vec(v) => v.iter().for_each(|s| rails(s, fill, out)),
                _ => {}
            }
        }
        let t = Tokens::dark();
        assert_ne!(t.input, t.input_border);
        let mut app = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::new()), crate::Services::default());
        let ctx = egui::Context::default();
        crate::theme::apply(&ctx, crate::theme::Appearance::Dark);
        let mut found = Vec::new();
        for _ in 0..2 {
            let out = ctx.run_ui(Default::default(), |ui| status_bar(&mut app, ui));
            found.clear();
            out.shapes.iter().for_each(|s| rails(&s.shape, t.input_border, &mut found));
            out.drop_without_applying_deltas();
        }
        assert!(found.iter().any(|r| (r.width() - 110.0).abs() < 12.0 && r.height() <= 4.0), "no thin visible zoom rail: {found:?}");
    }
}

#[cfg(test)]
#[path = "window_tests/chrome.rs"]
mod window_chrome;
