//! Ribbon widgets: large and small buttons, split buttons, groups, combo fields, colour grids.

use egui::{Align2, Color32, CornerRadius, Rect, Response, Sense, Stroke, Ui, pos2, vec2};
use serde_json::Value;

use crate::theme::{Tokens, regular};
use crate::{WordApp, icons};

/// How much taller than a line of text a text box's first row is: Sarabun raises a Thai tone mark
/// over an upper vowel (ที่, น้ำ, สิทธิ์) about a fifth of the font size above the line.
const TEXT_BOX_ROOM: f32 = 1.45;

/// A single-line text box with room for Thai marks above its text ([`roomy_layout`]).
pub fn text_line(text: &mut dyn egui::TextBuffer) -> egui::TextEdit<'_> {
    // A function item has no size, so leaking its box allocates nothing.
    egui::TextEdit::singleline(text).layouter(Box::leak(Box::new(roomy_line)))
}

/// A multi-line text box with room for Thai marks above its first line ([`roomy_layout`]).
pub fn text_box(text: &mut dyn egui::TextBuffer) -> egui::TextEdit<'_> {
    egui::TextEdit::multiline(text).layouter(Box::leak(Box::new(roomy_box)))
}

fn roomy_line(ui: &Ui, text: &dyn egui::TextBuffer, wrap_width: f32) -> std::sync::Arc<egui::Galley> {
    roomy_layout(ui, text, wrap_width, false)
}

fn roomy_box(ui: &Ui, text: &dyn egui::TextBuffer, wrap_width: f32) -> std::sync::Arc<egui::Galley> {
    roomy_layout(ui, text, wrap_width, true)
}

/// Lays a text box's text out as egui does, with the first row taller and the text centred in it.
/// egui clips a text box at the rows of its text, which would cut off marks drawn above the
/// line, such as a Thai tone mark over an upper vowel.
fn roomy_layout(ui: &Ui, text: &dyn egui::TextBuffer, wrap_width: f32, multiline: bool) -> std::sync::Arc<egui::Galley> {
    let font_id = egui::FontSelection::Default.resolve(ui.style());
    let visuals = ui.visuals();
    let color = visuals.override_text_color.unwrap_or_else(|| visuals.widgets.inactive.text_color());
    let line_height = ui.fonts_mut(|f| f.row_height(&font_id)) + ui.spacing().extra_text_line_spacing;
    let text = text.as_str().to_owned();
    let mut job = if multiline {
        egui::text::LayoutJob::simple(text, font_id, color, wrap_width)
    } else {
        egui::text::LayoutJob::simple_singleline(text, font_id, color)
    };
    job.keep_trailing_whitespace = true;
    for section in &mut job.sections {
        section.format.line_height = Some(line_height);
        section.format.valign = egui::Align::Center;
    }
    job.first_row_min_height = (line_height * TEXT_BOX_ROOM).round();
    ui.fonts_mut(|f| f.layout_job(job))
}

/// Height of the ribbon content area (without group labels).
pub const CONTENT_H: f32 = 66.0;
/// Height of the group title row under the content.
pub const LABEL_H: f32 = 18.0;
/// Large buttons: centre of the 32 px icon, top of the first label line, and the pitch and
/// height of a label line (`regular(11.5)`; a test checks the font's real line height: Sarabun's
/// leaves room for Thai marks above the line).
pub const BIG_ICON_Y: f32 = 18.0;
pub const BIG_LABEL_Y: f32 = 36.0;
pub const LABEL_PITCH: f32 = 13.0;
pub const LABEL_LINE_H: f32 = 15.0;
// #653: a two-line label ends inside the content, above the group title row.
const _: () = assert!(BIG_LABEL_Y + LABEL_PITCH + LABEL_LINE_H <= CONTENT_H);
const _: () = assert!(BIG_ICON_Y + 16.0 <= BIG_LABEL_Y);

/// A menu row: its text and the keys of its command, if it has any. (A place left empty for them
/// would end the row's name in a space.)
pub(crate) fn menu_row<'a>(text: impl egui::IntoAtoms<'a>, keys: String) -> egui::Button<'a> {
    let row = egui::Button::new(text);
    match keys.is_empty() {
        true => row,
        false if crate::rtl::on() => row.left_text(egui::RichText::new(keys).weak()),
        false => row.shortcut_text(keys),
    }
}

/// Shortcut text for a command (`⌘B` on macOS, `Ctrl+B` elsewhere): its first key in effect,
/// custom keys included (Customize Keyboard).
pub fn shortcut_text(app: &WordApp, id: &str) -> String {
    let keys = app.session.keymap.keys_for(&app.session.registry, id);
    keys.first().map(|k| key_text(k)).unwrap_or_default()
}

/// A key as the platform writes it (`⌘⇧K` on macOS, `Ctrl+Shift+K` elsewhere).
pub fn key_text(sc: &str) -> String {
    if sc.is_empty() {
        return String::new();
    }
    if cfg!(target_os = "macos") {
        sc.replace("Mod+", "⌘").replace("Shift+", "⇧").replace("Alt+", "⌥").replace("Ctrl+", "⌃")
    } else {
        sc.replace("Mod+", "Ctrl+")
    }
}

/// `label` is already in the interface language.
fn tooltip(app: &WordApp, resp: Response, label: &str, id: &str) -> Response {
    let sc = shortcut_text(app, id);
    let desc = app.session.registry.get(id).map(|s| crate::i18n::location(s.location)).unwrap_or_default();
    let enabled = app.session.why_disabled(id).is_none();
    let show = |ui: &mut Ui| {
        ui.set_max_width(260.0);
        if sc.is_empty() {
            ui.label(egui::RichText::new(label).font(crate::theme::semibold(12.0)));
        } else {
            ui.label(egui::RichText::new(format!("{label} ({sc})")).font(crate::theme::semibold(12.0)));
        }
        if !desc.is_empty() {
            ui.label(egui::RichText::new(desc).small().weak());
        }
        if !enabled {
            ui.label(egui::RichText::new(tl!("Not available right now")).small().weak());
        }
    };
    // Ctrl+Shift+F10 shows it for the command the keyboard focus is on.
    if crate::ribbon_keys::tip_shown(&resp.ctx, resp.id) {
        crate::ribbon_keys::show_tip(&resp, show);
        resp
    } else {
        resp.on_hover_ui(show)
    }
}

/// Record a keytip badge over a control's rect when keytips are showing commands. `ui` reaches
/// the phase and badge list through egui memory, so widgets without `&mut WordApp` can record too.
/// `name` is the control's English name.
pub(crate) fn keytip_badge(ui: &Ui, rect: Rect, id: &str, name: &str) {
    if ui.data(|d| d.get_temp::<crate::keytips::Phase>(crate::keytips::phase_id())) != Some(crate::keytips::Phase::Commands) {
        return;
    }
    let tab = ui.data(|d| d.get_temp::<String>(crate::keytips::tab_id())).unwrap_or_default();
    #[cfg(test)]
    ui.data_mut(|d| d.get_temp_mut_or_default::<Vec<(String, String)>>(egui::Id::unique("keytip_controls")).push((id.to_string(), name.to_string())));
    let Some(i) = crate::keytips::control_at(&tab, id, name) else { return };
    let letter = ui.data(|d| d.get_temp::<Vec<String>>(crate::keytips::letters_id().with(&tab))).and_then(|l| l.get(i).cloned());
    if let Some(l) = letter {
        ui.data_mut(|d| {
            let mut v: Vec<(Rect, String)> = d.get_temp::<Vec<(Rect, String)>>(crate::keytips::rects_id()).unwrap_or_default();
            v.push((rect, l));
            d.insert_temp(crate::keytips::rects_id(), v);
        });
    }
}

/// Whether a command exists and is enabled.
pub fn enabled(app: &WordApp, id: &str) -> bool {
    match app.session.registry.get(id) {
        Some(_) => app.session.why_disabled(id).is_none(),
        // Zotero: one command at a time, and only in the desktop app.
        None if id.starts_with("ui.zotero.") => app.zotero.busy.is_none() && !cfg!(target_arch = "wasm32"),
        None if id == "ui.linkTextBox" => enabled(app, "shape.link"),
        None if id == "ui.crop" => crate::crop::can_toggle(app),
        // While the mode is on the button stays live, so it can always turn the mode off.
        None if id == "ui.highlighter" => app.canvas.highlighter.is_some() || app.session.accepts("format.highlight"),
        None => id.starts_with("ui."),
    }
}

pub(crate) fn bg(ui: &Ui, r: Rect, resp: &Response, checked: bool, t: &Tokens) {
    let fill = if resp.is_pointer_button_down_on() {
        t.pressed
    } else if checked {
        t.checked
    } else if resp.hovered() {
        t.hover
    } else {
        return;
    };
    ui.painter().rect_filled(r, CornerRadius::same(4), fill);
    if checked {
        ui.painter().rect_stroke(r, CornerRadius::same(4), Stroke::new(1.0, t.accent.linear_multiply(0.5)), egui::StrokeKind::Inside);
    }
}

/// Runs a ribbon button's command, then hands keyboard focus back to the document so typing
/// continues without another click, as in Word (#686). Interface commands (`ui.*`) open dialogs,
/// panes and tabs that take focus themselves, so they keep it.
pub(crate) fn run_from_ribbon(app: &mut WordApp, id: &str, params: Value) {
    // Typing in a comment or a pane's box: Paste is for that.
    if crate::field_clipboard::route(app, id) {
        return;
    }
    let _ = app.run(id, params);
    if !id.starts_with("ui.") {
        app.canvas.want_focus = true;
    }
}

/// A large ribbon button: 32 px icon over a (possibly two-line) label.
pub fn big(ui: &mut Ui, app: &mut WordApp, icon: &str, label: &str, id: &str, params: Value, menu: bool) -> Response {
    big_button(ui, app, icon, label, id, params, menu, false)
}

/// A large ribbon button for a mode that stays on (`checked` draws it pressed), run without params.
pub fn big_toggle(ui: &mut Ui, app: &mut WordApp, icon: &str, label: &str, id: &str, checked: bool) -> Response {
    big_button(ui, app, icon, label, id, Value::Object(Default::default()), false, checked)
}

/// Size of the drop-down marker drawn after a label or beside a split button (#659: one marker,
/// the `dropdown` icon, everywhere; no text glyph).
pub const DROPDOWN: f32 = 10.0;

/// One centred label line (top at `y`); `marker` draws the drop-down icon after the text, in the
/// text's colour, and the pair is centred together.
pub fn label_line(ui: &Ui, cx: f32, y: f32, text: &str, font: egui::FontId, color: Color32, marker: bool) {
    let galley = ui.painter().layout_no_wrap(text.to_string(), font, color);
    let extra = if marker { DROPDOWN + 3.0 } else { 0.0 };
    let size = galley.size();
    let x = cx - (size.x + extra) / 2.0;
    // The text and the marker change places in a mirrored window.
    let whole = Rect::from_min_size(pos2(x, y), vec2(size.x + extra, size.y));
    ui.painter().galley(crate::rtl::flip(whole, Rect::from_min_size(whole.min, size)).min, galley, color);
    if marker {
        let c = crate::rtl::flip_pos(whole, pos2(x + size.x + 3.0 + DROPDOWN / 2.0, y + size.y / 2.0));
        icons::paint(ui.painter(), Rect::from_center_size(c, vec2(DROPDOWN, DROPDOWN)), "dropdown", color, color);
    }
}

#[allow(clippy::too_many_arguments)]
fn big_button(ui: &mut Ui, app: &mut WordApp, icon: &str, label: &str, id: &str, params: Value, menu: bool, checked: bool) -> Response {
    let (english, label) = (label.replace('\n', " "), tl!(label));
    let t = Tokens::get(ui.ctx());
    let galley_w =
        label.split('\n').map(|l| ui.ctx().fonts_mut(|f| f.layout_no_wrap(l.to_string(), regular(11.5), t.text).size().x)).fold(0.0, f32::max);
    let w = (galley_w + 12.0).max(44.0);
    let (r, resp) = ui.allocate_exact_size(vec2(w, CONTENT_H), Sense::click());
    keytip_badge(ui, r, id, &english);
    let on = enabled(app, id);
    let chosen = on && crate::keytips::pressed(ui.ctx(), id, &english).is_some();
    bg(ui, r, &resp, checked, &t);
    let ic = Rect::from_center_size(pos2(r.center().x, r.min.y + BIG_ICON_Y), vec2(32.0, 32.0));
    let (c, a) = if on { (t.icon, t.accent) } else { (t.text_disabled, t.text_disabled) };
    icons::paint(ui.painter(), ic, icon, c, a);
    let mut y = r.min.y + BIG_LABEL_Y;
    let lines: Vec<&str> = label.split('\n').collect();
    for (i, l) in lines.iter().enumerate() {
        label_line(ui, r.center().x, y, l, regular(11.5), if on { t.text } else { t.text_disabled }, menu && i + 1 == lines.len());
        y += LABEL_PITCH;
    }
    let resp = tooltip(app, resp, &label.replace('\n', " "), id);
    command_menu(&resp, app, id);
    crate::ribbon_keys::control(ui, &resp, menu.then_some(&resp), !menu);
    if chosen && menu {
        crate::ribbon_keys::open_list(ui.ctx(), &resp);
    }
    if (resp.clicked() || chosen) && on && !menu {
        run_from_ribbon(app, id, params);
    }
    let state = pressed_state(app, id, checked);
    resp.widget_info(|| command_info(on, state, &label.replace('\n', " ")));
    resp
}

/// What a command's button says of its state: on, off for a command that switches something on
/// and off, and nothing for one that just does something.
fn pressed_state(app: &WordApp, id: &str, checked: bool) -> Option<bool> {
    let switches = || app.session.registry.get(id).is_some_and(|spec| spec.params.contains("\"value\"?: bool"));
    (checked || switches()).then_some(checked)
}

/// A command button for screen readers and UI automation: its name, and whether it is pressed.
fn command_info(enabled: bool, state: Option<bool>, name: &str) -> egui::WidgetInfo {
    match state {
        Some(on) => egui::WidgetInfo::selected(egui::Role::Button, enabled, on, name),
        None => egui::WidgetInfo::labeled(egui::Role::Button, enabled, name),
    }
}

/// A small button: 16 px icon with an optional label; `checked` draws the toggled state.
pub fn small(ui: &mut Ui, app: &mut WordApp, icon: &str, label: Option<&str>, tip: &str, id: &str, params: Value, checked: bool) -> Response {
    // `context|English` words a label for that context (the same English needs another Thai here).
    let label = label.map(|l| match l.split_once('|') {
        Some((context, english)) => crate::i18n::tc(context, english),
        None => tl!(l),
    });
    let (english, tip) = (tip, tl!(tip));
    let t = Tokens::get(ui.ctx());
    let text_w = label.map(|l| ui.ctx().fonts_mut(|f| f.layout_no_wrap(l.to_string(), regular(11.5), t.text).size().x) + 6.0).unwrap_or(0.0);
    let (r, resp) = ui.allocate_exact_size(vec2(24.0 + text_w, 22.0), Sense::click());
    keytip_badge(ui, r, id, english);
    let on = enabled(app, id);
    let chosen = on && crate::keytips::pressed(ui.ctx(), id, english).is_some();
    bg(ui, r, &resp, checked, &t);
    let ic = crate::rtl::flip(r, Rect::from_center_size(pos2(r.min.x + 12.0, r.center().y), vec2(17.0, 17.0)));
    let (c, a) = if on { (t.icon, t.accent) } else { (t.text_disabled, t.text_disabled) };
    icons::paint(ui.painter(), ic, icon, c, a);
    if let Some(l) = label {
        ui.painter().text(
            crate::rtl::flip_pos(r, pos2(r.min.x + 24.0, r.center().y)),
            crate::rtl::anchor(egui::Align2::LEFT_CENTER),
            l,
            regular(11.5),
            if on { t.text } else { t.text_disabled },
        );
    }
    let resp = tooltip(app, resp, tip, id);
    command_menu(&resp, app, id);
    crate::ribbon_keys::control(ui, &resp, None, true);
    if (resp.clicked() || chosen) && on {
        run_from_ribbon(app, id, params);
    }
    let state = pressed_state(app, id, checked);
    resp.widget_info(|| command_info(on, state, tip));
    resp
}

fn hover_id() -> egui::Id {
    egui::Id::unique("doc4me.optionHover")
}

/// Notes that the pointer is on `resp`, the choice `value` of a list, colour grid or button, for
/// [`take_hover`].
pub(crate) fn note_hover(ui: &Ui, resp: &Response, value: &str) {
    if resp.hovered() {
        ui.data_mut(|d| d.insert_temp(hover_id(), value.to_string()));
    }
}

/// The choice last noted as pointed at, once: taken before and after drawing a control, it is that
/// control's (the floating toolbar previews it).
pub(crate) fn take_hover(ctx: &egui::Context) -> Option<String> {
    ctx.data_mut(|d| {
        let v = d.get_temp::<String>(hover_id());
        d.remove::<String>(hover_id());
        v
    })
}

/// A split button: the left part runs `id`, the arrow opens a menu filled by `menu`. Returns the
/// left part.
pub fn split(
    ui: &mut Ui,
    app: &mut WordApp,
    icon: &str,
    tip: &str,
    id: &str,
    params: Value,
    checked: bool,
    swatch: Option<Color32>,
    menu: impl FnOnce(&mut Ui, &mut WordApp),
) -> Response {
    let (english, tip) = (tip, tl!(tip));
    let t = Tokens::get(ui.ctx());
    let (r, resp) = ui.allocate_exact_size(vec2(24.0, 22.0), Sense::click());
    keytip_badge(ui, r, id, english);
    let chosen = crate::keytips::pressed(ui.ctx(), id, english);
    let (ar, aresp) = ui.allocate_exact_size(vec2(11.0, 22.0), Sense::click());
    let state = pressed_state(app, id, checked);
    resp.widget_info(|| command_info(resp.enabled(), state, tip));
    name_button(&aresp, &crate::i18n::fmt(tl!("{name} options"), &[("name", tip)]));
    bg(ui, r, &resp, checked, &t);
    bg(ui, ar, &aresp, false, &t);
    let ic = Rect::from_center_size(r.center(), vec2(17.0, 17.0));
    icons::paint(ui.painter(), ic, icon, t.icon, t.accent);
    if let Some(sw) = swatch {
        ui.painter().rect_filled(Rect::from_min_max(pos2(r.min.x + 4.0, r.max.y - 5.0), pos2(r.max.x - 4.0, r.max.y - 2.0)), 0.0, sw);
    }
    icons::paint(ui.painter(), Rect::from_center_size(ar.center(), vec2(DROPDOWN, DROPDOWN)), "dropdown", t.icon, t.accent);
    let resp = tooltip(app, resp, tip, id);
    command_menu(&resp, app, id);
    crate::ribbon_keys::control(ui, &resp, Some(&aresp), true);
    crate::ribbon_keys::control(ui, &aresp, Some(&aresp), false);
    if resp.clicked() || chosen == Some(false) {
        run_from_ribbon(app, id, params);
    }
    if chosen == Some(true) {
        crate::ribbon_keys::open_list(ui.ctx(), &aresp);
    }
    if aresp.clicked() && !aresp.clicked_by(egui::PointerButton::Primary) {
        crate::ribbon_keys::opened_from_keys(ui.ctx(), egui::Popup::default_response_id(&aresp));
    }
    egui::Popup::menu(&aresp).show(crate::rtl::inside(|ui| {
        ui.set_min_width(180.0);
        crate::ribbon_keys::focus_first(ui);
        menu(ui, app);
    }));
    resp
}

/// A large split button, as Word's Paste: the icon runs `id`, and the label with the drop-down
/// marker below it opens a menu filled by `menu`. Both grey out while `id` is disabled.
pub fn big_split(ui: &mut Ui, app: &mut WordApp, icon: &str, label: &str, id: &str, params: Value, menu: impl FnOnce(&mut Ui, &mut WordApp)) {
    let name = tl!(label);
    let t = Tokens::get(ui.ctx());
    let text_w = ui.ctx().fonts_mut(|f| f.layout_no_wrap(name.to_string(), regular(11.5), t.text).size().x);
    let (r, _) = ui.allocate_exact_size(vec2((text_w + 22.0).max(44.0), CONTENT_H), Sense::hover());
    let split_y = r.min.y + BIG_LABEL_Y - 1.0;
    let (face, foot) = (Rect::from_min_max(r.min, pos2(r.max.x, split_y)), Rect::from_min_max(pos2(r.min.x, split_y), r.max));
    let resp = ui.interact(face, ui.scope_id().with(("split", id)), Sense::click());
    let aresp = ui.interact(foot, ui.scope_id().with(("splitMenu", id)), Sense::click());
    keytip_badge(ui, face, id, label);
    let on = enabled(app, id);
    let chosen = if on { crate::keytips::pressed(ui.ctx(), id, label) } else { None };
    let options = crate::i18n::fmt(tl!("{name} options"), &[("name", name)]);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, on, name));
    aresp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, on, &options));
    bg(ui, face, &resp, false, &t);
    bg(ui, foot, &aresp, false, &t);
    let (c, a, text) = if on { (t.icon, t.accent, t.text) } else { (t.text_disabled, t.text_disabled, t.text_disabled) };
    icons::paint(ui.painter(), Rect::from_center_size(pos2(r.center().x, r.min.y + BIG_ICON_Y), vec2(32.0, 32.0)), icon, c, a);
    label_line(ui, r.center().x, r.min.y + BIG_LABEL_Y, name, regular(11.5), text, true);
    let resp = tooltip(app, resp, name, id);
    command_menu(&resp, app, id);
    if !on {
        return;
    }
    crate::ribbon_keys::control(ui, &resp, Some(&aresp), true);
    crate::ribbon_keys::control(ui, &aresp, Some(&aresp), false);
    if resp.clicked() || chosen == Some(false) {
        run_from_ribbon(app, id, params);
    }
    if chosen == Some(true) {
        crate::ribbon_keys::open_list(ui.ctx(), &aresp);
    }
    if aresp.clicked() && !aresp.clicked_by(egui::PointerButton::Primary) {
        crate::ribbon_keys::opened_from_keys(ui.ctx(), egui::Popup::default_response_id(&aresp));
    }
    egui::Popup::menu(&aresp).show(crate::rtl::inside(|ui| {
        ui.set_min_width(200.0);
        crate::ribbon_keys::focus_first(ui);
        menu(ui, app);
    }));
}

/// Whether a menu button whose menu is about command `id` is on ("" = always).
pub fn menu_enabled(app: &WordApp, id: &str) -> bool {
    id.is_empty() || enabled(app, id)
}

/// A button that only opens a menu (icon + label + drop-down marker).
pub fn menu_button(
    ui: &mut Ui,
    app: &mut WordApp,
    icon: &str,
    label: Option<&str>,
    tip: &str,
    big_btn: bool,
    id: &str,
    menu: impl FnOnce(&mut Ui, &mut WordApp),
) {
    let (label, english, tip) = (label.map(|l| tl!(l)), tip, tl!(tip));
    let t = Tokens::get(ui.ctx());
    // `id` names the command the menu is about (Header for the Header menu…); while it is
    // disabled the button greys out and doesn't open, like the other ribbon buttons. "" = always on.
    let on = menu_enabled(app, id);
    let (c, a, text) = if on { (t.icon, t.accent, t.text) } else { (t.text_disabled, t.text_disabled, t.text_disabled) };
    let resp = if big_btn {
        let galley_w = label
            .unwrap_or("")
            .split('\n')
            .map(|l| ui.ctx().fonts_mut(|f| f.layout_no_wrap(l.to_string(), regular(11.5), t.text).size().x))
            .fold(0.0, f32::max);
        let w = (galley_w + 22.0).max(44.0);
        let (r, resp) = ui.allocate_exact_size(vec2(w, CONTENT_H), Sense::click());
        keytip_badge(ui, r, id, english);
        bg(ui, r, &resp, false, &t);
        icons::paint(ui.painter(), Rect::from_center_size(pos2(r.center().x, r.min.y + BIG_ICON_Y), vec2(32.0, 32.0)), icon, c, a);
        let lines: Vec<&str> = label.unwrap_or("").split('\n').collect();
        let mut y = r.min.y + BIG_LABEL_Y;
        for (i, l) in lines.iter().enumerate() {
            label_line(ui, r.center().x, y, l, regular(11.5), text, i + 1 == lines.len());
            y += LABEL_PITCH;
        }
        resp
    } else {
        let text_w = label.map(|l| ui.ctx().fonts_mut(|f| f.layout_no_wrap(l.to_string(), regular(11.5), t.text).size().x) + 6.0).unwrap_or(0.0);
        let (r, resp) = ui.allocate_exact_size(vec2(24.0 + text_w + 10.0, 22.0), Sense::click());
        keytip_badge(ui, r, id, english);
        bg(ui, r, &resp, false, &t);
        icons::paint(ui.painter(), crate::rtl::flip(r, Rect::from_center_size(pos2(r.min.x + 12.0, r.center().y), vec2(17.0, 17.0))), icon, c, a);
        if let Some(l) = label {
            ui.painter().text(
                crate::rtl::flip_pos(r, pos2(r.min.x + 24.0, r.center().y)),
                crate::rtl::anchor(egui::Align2::LEFT_CENTER),
                l,
                regular(11.5),
                text,
            );
        }
        icons::paint(
            ui.painter(),
            crate::rtl::flip(r, Rect::from_center_size(pos2(r.max.x - 6.0, r.center().y), vec2(DROPDOWN, DROPDOWN))),
            "dropdown",
            c,
            c,
        );
        resp
    };
    let resp = if crate::ribbon_keys::tip_shown(ui.ctx(), resp.id) {
        crate::ribbon_keys::show_tip(&resp, |ui| {
            ui.label(tip);
        });
        resp
    } else {
        resp.on_hover_text(tip)
    };
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, on, tip));
    if on {
        ribbon_menu(ui, &resp, (id, english), 200.0, |ui| menu(ui, app));
    }
}

/// The menu of the ribbon button `resp`, at least `width` wide. The button is the command `id` called `english`: its
/// keytip opens the menu, and so do Enter, Space and Down, which put the focus on the first item.
pub(crate) fn ribbon_menu(ui: &Ui, resp: &Response, (id, english): (&str, &str), width: f32, menu: impl FnOnce(&mut Ui)) {
    crate::ribbon_keys::control(ui, resp, Some(resp), false);
    if crate::keytips::pressed(ui.ctx(), id, english).is_some() {
        crate::ribbon_keys::open_list(ui.ctx(), resp);
    }
    // Enter or Space opened it: its first item takes the focus.
    if resp.clicked() && !resp.clicked_by(egui::PointerButton::Primary) {
        crate::ribbon_keys::opened_from_keys(ui.ctx(), egui::Popup::default_response_id(resp));
    }
    egui::Popup::menu(resp).show(crate::rtl::inside(|ui| {
        ui.set_min_width(width);
        crate::ribbon_keys::focus_first(ui);
        menu(ui);
    }));
}

/// A ribbon group: content, a centred label below and a divider on the right.
pub fn group(ui: &mut Ui, title: &str, launcher: Option<&str>, app: &mut WordApp, add: impl FnOnce(&mut Ui, &mut WordApp)) {
    // The English title keys the launcher's id; the drawn title is translated.
    group_titled(ui, title, tl!(title), launcher, app, add);
}

/// A ribbon group whose title is shown as is (a custom group's name, Customize Ribbon).
pub fn group_titled(ui: &mut Ui, id_title: &str, title: &str, launcher: Option<&str>, app: &mut WordApp, add: impl FnOnce(&mut Ui, &mut WordApp)) {
    let t = Tokens::get(ui.ctx());
    let labels_visible = crate::ribbon::group_labels_visible(ui.ctx());
    let label_height = if labels_visible { LABEL_H } else { 0.0 };
    let group_height = CONTENT_H + label_height;
    crate::ribbon_keys::group(ui.ctx());
    let label_w =
        if labels_visible { ui.ctx().fonts_mut(|f| f.layout_no_wrap(title.to_string(), regular(11.0), t.group_label).size().x) } else { 0.0 };
    let start = ui.cursor().min;
    let inner = crate::rtl::vertical(ui, |ui| {
        ui.set_min_width(label_w + if launcher.is_some() { 22.0 } else { 10.0 });
        ui.allocate_ui_with_layout(vec2(ui.available_width(), CONTENT_H), crate::rtl::along(ui, egui::Align::Min), |ui| {
            ui.spacing_mut().item_spacing = vec2(1.0, 1.0);
            add(ui, app);
        });
    });
    let r = inner.response.rect;
    let start = if crate::rtl::on() { pos2(r.min.x, start.y) } else { start };
    let r = Rect::from_min_max(start, pos2(r.max.x, start.y + group_height));
    let title_y = r.max.y - label_height / 2.0;
    if labels_visible {
        ui.painter().text(pos2(r.center().x, title_y), Align2::CENTER_CENTER, title, regular(11.0), t.group_label);
    }
    if labels_visible && let Some(cmd) = launcher {
        let lr = crate::rtl::flip(r, Rect::from_center_size(pos2(r.max.x - 6.0, title_y), vec2(11.0, 11.0)));
        let resp = ui.interact(lr, ui.scope_id().with(("launch", id_title)), Sense::click());
        // Matched by command, never by the group's name.
        keytip_badge(ui, lr, cmd, "");
        if resp.hovered() {
            ui.painter().rect_filled(lr.expand(2.0), 2.0, t.hover);
        }
        icons::paint(ui.painter(), lr, "launcher", t.text_dim, t.accent);
        let hint = crate::i18n::fmt(tl!("{group} settings"), &[("group", title)]);
        name_button(&resp, &hint);
        if resp.on_hover_text(hint).clicked() || crate::keytips::pressed(ui.ctx(), cmd, "").is_some() {
            let _ = app.run(cmd, serde_json::json!({}));
        }
    }
    ui.add_space(5.0);
    let x = if crate::rtl::on() { ui.cursor().max.x } else { ui.cursor().min.x };
    ui.painter().line_segment([pos2(x, start.y + 4.0), pos2(x, start.y + group_height - 4.0)], Stroke::new(1.0, t.border));
    ui.add_space(6.0);
}

/// The icon a command's button shows outside its own ribbon group (custom groups, the Quick
/// Access Toolbar): the one its ribbon button uses, which is usually named after the id's last
/// part. Names the icon set doesn't have draw a lettered tile ([`icons::paint`]).
pub fn command_icon(id: &str) -> &str {
    const ICONS: &[(&str, &str)] = &[
        ("arrange.wrap", "wrapText"),
        ("draw.highlighter", "highlight"),
        ("format.border", "charborder"),
        ("format.color", "fontcolor"),
        ("format.growFont", "grow"),
        ("format.shrinkFont", "shrink"),
        ("format.strikethrough", "strike"),
        ("format.highlight", "highlight"),
        ("ui.highlighter", "highlight"),
        ("insert.signatureLine", "signature"),
        ("mailings.envelopes", "envelope"),
        ("mailings.insertField", "mergeField"),
        ("para.ltr", "textLtr"),
        ("para.rtl", "textRtl"),
        ("para.bullets", "bullets"),
        ("para.numbering", "numbering"),
        ("table.insertRowAbove", "insertAbove"),
        ("view.commentsPane", "showComments"),
        ("view.marks", "pilcrow"),
        ("edit.repeat", "redo"),
        ("file.new", "blankPage"),
        ("tools.customizeRibbon", "more"),
    ];
    ICONS.iter().find(|(c, _)| *c == id).map_or_else(|| id.rsplit('.').next().unwrap_or(id), |(_, icon)| *icon)
}

/// Right-click on a command's button: put it on (or take it off) the Quick Access Toolbar, or
/// open Customize Ribbon (#379).
pub fn command_menu(resp: &Response, app: &mut WordApp, id: &str) {
    let mut popup = egui::Popup::context_menu(resp);
    // Shift+F10 opened it from the keyboard: under the command, not at the pointer.
    if let Some(at) = crate::ribbon_keys::shortcut_menu_at(&resp.ctx, resp) {
        popup = popup.anchor(egui::PopupAnchor::Position(at));
    }
    popup.show(crate::rtl::inside(|ui| {
        crate::ribbon_keys::focus_first(ui);
        let known = app.session.registry.get(id).is_some();
        let on_qat = app.session.ribbon.qat().contains(&id);
        if known && !on_qat && ui.button(tl!("Add to Quick Access Toolbar")).clicked() {
            let _ = app.run("tools.customizeRibbon", serde_json::json!({"qatAdd": id}));
            ui.close();
        }
        if on_qat && ui.button(tl!("Remove from Quick Access Toolbar")).clicked() {
            let _ = app.run("tools.customizeRibbon", serde_json::json!({"qatRemove": id}));
            ui.close();
        }
        if known {
            ui.separator();
        }
        customize_menu_items(ui, app);
    }));
}

/// "Customize the Ribbon…" and "Customize Quick Access Toolbar…" (context menus).
pub fn customize_menu_items(ui: &mut Ui, app: &mut WordApp) {
    if ui.button(tl!("Customize the Ribbon…")).clicked() {
        crate::dialogs_ribbon::open(app, crate::dialogs_ribbon::Page::Ribbon);
        ui.close();
    }
    if ui.button(tl!("Customize Quick Access Toolbar…")).clicked() {
        crate::dialogs_ribbon::open(app, crate::dialogs_ribbon::Page::QuickAccess);
        ui.close();
    }
}

/// Selectable labels that keep their size. egui's own draws a frame only while hovered or selected,
/// and takes that frame's line out of the padding also when there is none, so every item grew by a
/// pixel under the pointer and moved its neighbours. Without the line the size is always the same;
/// the fill shows the state.
pub(crate) trait SteadyPick {
    fn pick_label<'a>(&mut self, selected: bool, text: impl egui::IntoAtoms<'a>) -> Response;
    fn pick_value<'a, V: PartialEq>(&mut self, current: &mut V, value: V, text: impl egui::IntoAtoms<'a>) -> Response;
}

impl SteadyPick for Ui {
    fn pick_label<'a>(&mut self, selected: bool, text: impl egui::IntoAtoms<'a>) -> Response {
        self.add(egui::Button::selectable(selected, text).stroke(Stroke::NONE))
    }

    fn pick_value<'a, V: PartialEq>(&mut self, current: &mut V, value: V, text: impl egui::IntoAtoms<'a>) -> Response {
        let mut response = self.pick_label(*current == value, text);
        if response.clicked() && *current != value {
            *current = value;
            response.mark_changed();
        }
        response
    }
}

/// A row of small buttons (used inside a vertical stack).
pub fn row(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing = vec2(1.0, 0.0);
        add(ui);
    });
}

/// Word's standard colour grid (theme colours + tints, standard colours). Returns a picked hex.
pub fn color_grid(ui: &mut Ui, theme: &[doc4me_doc::Rgb]) -> Option<String> {
    let mut picked = None;
    ui.label(egui::RichText::new(tl!("Theme Colors")).small().weak());
    let base: Vec<doc4me_doc::Rgb> = theme.iter().take(10).copied().collect();
    let tint = |c: doc4me_doc::Rgb, k: f32| {
        let f = |v: u8| if k >= 0.0 { (v as f32 + (255.0 - v as f32) * k) as u8 } else { (v as f32 * (1.0 + k)) as u8 };
        doc4me_doc::Rgb(f(c.0), f(c.1), f(c.2))
    };
    let order = [1usize, 0, 3, 2, 4, 5, 6, 7, 8, 9];
    for k in [0.0f32, 0.8, 0.6, 0.4, -0.25, -0.5] {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing = vec2(3.0, if k == 0.0 { 6.0 } else { 0.0 });
            for i in order {
                let Some(c) = base.get(i).copied() else { continue };
                let c = tint(c, k);
                if swatch(ui, c) {
                    picked = Some(c.hex());
                }
            }
        });
    }
    ui.add_space(4.0);
    ui.label(egui::RichText::new(tl!("Standard Colors")).small().weak());
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing = vec2(3.0, 0.0);
        for hex in ["C00000", "FF0000", "FFC000", "FFFF00", "92D050", "00B050", "00B0F0", "0070C0", "002060", "7030A0"] {
            if let Some(c) = doc4me_doc::Rgb::parse(hex)
                && swatch(ui, c)
            {
                picked = Some(hex.to_string());
            }
        }
    });
    picked
}

pub(crate) fn swatch(ui: &mut Ui, c: doc4me_doc::Rgb) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(15.0, 15.0), Sense::click());
    ui.painter().rect_filled(r, 0.0, Color32::from_rgb(c.0, c.1, c.2));
    name_button(&resp, &format!("#{}", c.hex()));
    note_hover(ui, &resp, &c.hex());
    let t = Tokens::get(ui.ctx());
    ui.painter().rect_stroke(
        r,
        0.0,
        Stroke::new(if resp.hovered() { 1.5 } else { 0.5 }, if resp.hovered() { t.accent } else { t.border_strong }),
        egui::StrokeKind::Inside,
    );
    resp.on_hover_text(format!("#{}", c.hex())).clicked()
}

/// A ribbon-style text field with a dropdown list. Returns a chosen/typed value; Enter commits
/// the typed text as is (the font size box relies on that: "1" must not become "10").
pub fn combo(
    ui: &mut Ui,
    id: &str,
    width: f32,
    current: &str,
    items: &[String],
    preview: Option<&dyn Fn(&mut Ui, &str) -> Response>,
) -> Option<String> {
    combo_impl(ui, id, width, current, items, preview, false, None)
}

/// What [`font_combo`] returns when its list's last entry, Add Font…, is chosen (#582): the
/// caller runs `font.add`, which shows a file picker. Not a family name anyone can type.
pub const ADD_FONT: &str = "\u{1}font.add";

/// What [`font_combo`] returns when its browser-only system-font permission action is chosen.
pub const LOAD_SYSTEM_FONTS: &str = "\u{1}font.loadSystem";

/// The font box: a [`combo`] where typing lists the matching families under the field (#359).
/// Its list ends with Add Font… ([`ADD_FONT`]).
/// Up/Down move the highlight, Enter or a click applies the highlighted family ("arial" applies
/// "Arial"), Escape restores the current font. Text matching no family is applied as typed, as
/// Word allows fonts that are not installed.
pub fn font_combo(
    ui: &mut Ui,
    id: &str,
    width: f32,
    current: &str,
    items: &[String],
    preview: Option<&dyn Fn(&mut Ui, &str) -> Response>,
) -> Option<String> {
    font_combo_warned(ui, id, width, current, items, preview, None)
}

/// A font combo with a warning mark when the requested family is being substituted.
pub fn font_combo_warned(
    ui: &mut Ui,
    id: &str,
    width: f32,
    current: &str,
    items: &[String],
    preview: Option<&dyn Fn(&mut Ui, &str) -> Response>,
    shown_as: Option<&str>,
) -> Option<String> {
    combo_impl(ui, id, width, current, items, preview, true, shown_as)
}

pub fn missing_font_tip(font: &str, shown_as: &str) -> String {
    crate::i18n::fmt(
        tl!(
            "{font} isn't installed on this computer, so its text is shown in {shown}. Line breaks and page count can differ from where the document was made. If you have the font file, add it with Add Font… at the end of this list."
        ),
        &[("font", font), ("shown", shown_as)],
    )
}

pub fn paint_font_warning(p: &egui::Painter, r: Rect) {
    let s = r.width().min(r.height()) / 20.0;
    let at = |x: f32, y: f32| pos2(r.center().x + (x - 10.0) * s, r.center().y + (y - 10.0) * s);
    p.add(egui::Shape::convex_polygon(vec![at(10.0, 2.5), at(18.5, 17.5), at(1.5, 17.5)], Color32::from_rgb(0xE0, 0x7B, 0x1F), Stroke::NONE));
    p.line_segment([at(10.0, 7.5), at(10.0, 12.5)], Stroke::new((1.6 * s).max(1.0), Color32::WHITE));
    p.circle_filled(at(10.0, 15.0), (1.0 * s).max(0.8), Color32::WHITE);
}

/// Fonts kept under Recently Used Fonts.
pub const MAX_RECENT_FONTS: usize = 10;
/// Longest font name kept there, bytes.
const MAX_FONT_NAME: usize = 128;
/// Starts a combo row that is a heading, not a choice.
const HEADING: char = '\u{2}';

/// Put `name` first in the recently used fonts (once, ignoring case), keeping
/// [`MAX_RECENT_FONTS`]. A blank or overlong name is not added.
pub fn push_recent_font(list: &mut Vec<String>, name: &str) {
    let name = name.trim();
    if name.is_empty() || name.len() > MAX_FONT_NAME || name.starts_with(HEADING) {
        return;
    }
    let key = name.to_lowercase();
    list.retain(|f| f.to_lowercase() != key);
    list.insert(0, name.to_string());
    list.truncate(MAX_RECENT_FONTS);
}

/// The saved recent fonts: junk entries are dropped, not the whole settings file.
pub(crate) fn lenient_recent_fonts<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<String>, D::Error> {
    let v = <Value as serde::Deserialize>::deserialize(d)?;
    let mut out = Vec::new();
    for name in v.as_array().into_iter().flatten().filter_map(Value::as_str).take(4 * MAX_RECENT_FONTS).collect::<Vec<_>>().into_iter().rev() {
        push_recent_font(&mut out, name);
    }
    Ok(out)
}

/// The family a command applies: `format.font {"name"}` (font boxes) or `format.set
/// {"props": {"font"}}` (the Font dialog).
pub(crate) fn applied_font(id: &str, params: &Value) -> Option<String> {
    let name = match id {
        "format.font" => params.get("name"),
        "format.set" => params.get("props").and_then(|p| p.get("font")),
        _ => None,
    }?;
    name.as_str().map(str::to_string)
}

fn recent_fonts_id() -> egui::Id {
    egui::Id::unique("doc4me.recentFonts")
}

/// Hand the recently used fonts to the font boxes drawn from the next frame on.
pub(crate) fn remember_recent_fonts(ctx: &egui::Context, list: &[String]) {
    let now: std::sync::Arc<Vec<String>> = std::sync::Arc::new(list.to_vec());
    ctx.data_mut(|d| d.insert_temp(recent_fonts_id(), now));
}

fn recent_fonts(ctx: &egui::Context) -> std::sync::Arc<Vec<String>> {
    ctx.data(|d| d.get_temp(recent_fonts_id())).unwrap_or_default()
}

/// A font box's drop-down: the pinned fonts, then the recently used ones, above all of them, each
/// under its heading. None without either: the plain list needs no headings.
fn font_rows(pinned: &[String], recent: &[String], items: &[String]) -> Option<Vec<String>> {
    if pinned.is_empty() && recent.is_empty() {
        return None;
    }
    let heading = |s: &str| format!("{HEADING}{s}");
    let mut rows = Vec::with_capacity(pinned.len() + recent.len() + items.len() + 3);
    for (title, fonts) in [(tl!("Pinned Fonts"), pinned), (tl!("Recently Used Fonts"), recent)] {
        if !fonts.is_empty() {
            rows.push(heading(title));
            rows.extend(fonts.iter().cloned());
        }
    }
    rows.push(heading(tl!("All Fonts")));
    rows.extend(items.iter().cloned());
    Some(rows)
}

/// Indices of the `items` matching `query`, ignoring case: exact matches, then the names starting
/// with it, then those containing it, each group in list order. A blank query matches everything.
pub fn font_matches(query: &str, items: &[String]) -> Vec<usize> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return (0..items.len()).collect();
    }
    let (mut exact, mut prefix, mut inner) = (Vec::new(), Vec::new(), Vec::new());
    for (i, it) in items.iter().enumerate() {
        let name = it.to_lowercase();
        if name == q {
            exact.push(i);
        } else if name.starts_with(&q) {
            prefix.push(i);
        } else if name.contains(&q) {
            inner.push(i);
        }
    }
    exact.extend(prefix);
    exact.extend(inner);
    exact
}

/// Width of a combo arrow's border, the field's own (the theme's input border is 1 pt).
const ARROW_BORDER: f32 = 1.0;

/// A searching combo's state between frames.
#[derive(Clone, Default)]
struct ComboSearch {
    /// The match list is showing (the user typed since focusing the field).
    open: bool,
    /// The query `matches` were computed for, and the list length then.
    query: String,
    items_len: usize,
    matches: std::sync::Arc<Vec<usize>>,
    /// Index into `matches`.
    highlight: usize,
    /// Where the list was drawn last frame, its scroll offset and visible height.
    popup: Option<Rect>,
    offset: f32,
    view_h: f32,
}

/// How long the wheel rests over a box before what it turned to is applied, in seconds.
const WHEEL_REST: f64 = 0.2;
/// Points of a touchpad's scroll that count as one notch of a wheel.
const WHEEL_NOTCH: f32 = 40.0;

/// The wheel turning through a combo's list: the value it is at, applied once it rests.
#[derive(Clone, Default)]
struct ComboWheel {
    value: Option<String>,
    since: f64,
    /// What is left of a touchpad's scroll below a whole notch.
    rest: f32,
}

/// The item `by` places from `current` in a combo's list, where `current` need not be in it: the
/// next one down is then the first after it, by number or by name. None past either end.
fn stepped<'a>(items: &'a [String], current: &str, by: i32) -> Option<&'a String> {
    let current = current.trim();
    let place = items.iter().position(|i| i.eq_ignore_ascii_case(current) || i.to_lowercase() == current.to_lowercase());
    let to = match place {
        Some(at) => i64::try_from(at).ok()?.checked_add(i64::from(by))?,
        None => {
            let number = |s: &str| crate::numfield::parse_plain(s);
            let after = |i: &String| match (number(i), number(current)) {
                (Some(a), Some(b)) => a > b,
                _ => i.to_lowercase() > current.to_lowercase(),
            };
            let next = i64::try_from(items.iter().position(after).unwrap_or(items.len())).ok()?;
            if by > 0 { next.checked_add(i64::from(by) - 1)? } else { next.checked_add(i64::from(by))? }
        }
    };
    let last = i64::try_from(items.len()).ok()?.checked_sub(1)?;
    items.get(usize::try_from(to.clamp(0, last.max(0))).ok()?).filter(|i| i.as_str() != current)
}

/// What the ribbon's and mini toolbar's boxes are for, which no text beside them says.
fn combo_name(id: &str) -> Option<&'static str> {
    Some(match id {
        "font" | "mini_font" | "pane_font" => tl!("Font"),
        "size" | "mini_size" | "pane_size" => tl!("Font Size"),
        "outlineLevel" => tl!("Outline Level"),
        "outlineShowLevel" => tl!("Show Level"),
        "pane_line_spacing" => tl!("Line Spacing"),
        _ => return None,
    })
}

fn combo_impl(
    ui: &mut Ui,
    id: &str,
    width: f32,
    current: &str,
    items: &[String],
    preview: Option<&dyn Fn(&mut Ui, &str) -> Response>,
    search: bool,
    shown_as: Option<&str>,
) -> Option<String> {
    let mut out = None;
    let edit_id = ui.scope_id().with(("combo_text", id));
    let te_id = ui.scope_id().with(("combo_edit", id));
    let search_id = ui.scope_id().with(("combo_search", id));
    let mut text = ui.data_mut(|d| d.get_temp::<String>(edit_id)).unwrap_or_else(|| current.to_string());
    let mut s: ComboSearch = if search { ui.data_mut(|d| d.get_temp(search_id)).unwrap_or_default() } else { ComboSearch::default() };
    let wheel_id = ui.scope_id().with(("combo_wheel", id));
    let mut wheel: ComboWheel = ui.data_mut(|d| d.get_temp(wheel_id)).unwrap_or_default();
    let mut focused = false;
    let t = Tokens::get(ui.ctx());
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        // The field and its arrow share one outline: rounded on the outside, square where they
        // meet. The field's frame takes the widget visuals' radius in every state.
        let r = ui.visuals().widgets.inactive.corner_radius;
        let w = &mut ui.visuals_mut().widgets;
        for v in [&mut w.noninteractive, &mut w.inactive, &mut w.hovered, &mut w.active, &mut w.open] {
            v.corner_radius.ne = 0;
            v.corner_radius.se = 0;
        }
        // Up/Down move the list's highlight, or step through the items when none is showing: take
        // them before the text field moves its cursor.
        let mut step = 0i32;
        if ui.memory(|m| m.has_focus(te_id)) {
            ui.input_mut(|i| {
                if i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown) {
                    step += 1;
                }
                if i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp) {
                    step -= 1;
                }
            });
        }
        let left_margin = if shown_as.is_some() { 19.0 } else { 4.0 };
        if let Some(value) = &wheel.value {
            text.clone_from(value);
        }
        let te = egui::TextEdit::singleline(&mut text).id(te_id).desired_width(width - 16.0).font(regular(12.0)).margin(vec2(left_margin, 3.0));
        // The arrow's box is painted here, under the field, once its size is known.
        let arrow_bg = ui.painter().add(egui::Shape::Noop);
        let resp = ui.add(te);
        let name = combo_name(id);
        if let Some(name) = name {
            name_field(&resp, name);
        }
        ui.ctx().accesskit_node_builder(resp.id, |node| node.set_role(egui::accesskit::Role::EditableComboBox));
        #[cfg(test)]
        ui.data_mut(|d| d.insert_temp(egui::Id::unique(("combo_rect", id)), resp.rect));
        if let Some(shown) = shown_as {
            paint_font_warning(ui.painter(), Rect::from_min_size(pos2(resp.rect.min.x + 2.0, resp.rect.center().y - 6.5), vec2(13.0, 13.0)));
            resp.clone().on_hover_text(missing_font_tip(current, shown));
        }
        // The boxes' keytips put the keyboard in them.
        let command = match id {
            "font" => "format.font",
            "size" => "format.size",
            "outlineLevel" => "outline.level",
            "outlineShowLevel" => "outline.showLevel",
            _ => "",
        };
        if !command.is_empty() {
            keytip_badge(ui, resp.rect, command, "");
        }
        if !command.is_empty() && crate::keytips::pressed(ui.ctx(), command, "").is_some() {
            crate::dialogs::select_field(ui, &resp, &text);
            resp.scroll_to_me(None);
        }
        focused = resp.has_focus();
        let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if !s.open {
            if step != 0 {
                out = stepped(items, wheel.value.as_deref().unwrap_or(&text), step).cloned();
                wheel = ComboWheel::default();
            }
            turn_wheel(ui, &resp, &mut wheel, items, &text, focused);
            if let Some(value) = wheel.value.clone() {
                let now = ui.input(|i| i.time);
                if enter {
                    text = value;
                    wheel = ComboWheel::default();
                } else if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    wheel = ComboWheel::default();
                } else if !focused || now - wheel.since >= WHEEL_REST {
                    out = Some(value);
                    wheel = ComboWheel::default();
                } else {
                    ui.ctx().request_repaint_after(std::time::Duration::from_millis(50));
                }
            }
        }
        let mut reveal = step != 0;
        if search && resp.changed() {
            s.open = true;
            s.highlight = 0;
            reveal = true;
        }
        let mut regain_focus = false;
        if s.open {
            if s.query != text || s.items_len != items.len() {
                s.matches = std::sync::Arc::new(font_matches(&text, items));
                s.query = text.clone();
                s.items_len = items.len();
            }
            let last = s.matches.len().saturating_sub(1);
            s.highlight = match step {
                1.. => s.highlight.saturating_add(1),
                0 => s.highlight,
                _ => s.highlight.saturating_sub(1),
            }
            .min(last);
            if enter {
                let picked = s.matches.get(s.highlight).and_then(|&i| items.get(i));
                out = Some(match picked {
                    Some(name) if !text.trim().is_empty() => name.clone(),
                    _ => text.clone(),
                });
                s.open = false;
            } else if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) || ui.input(|i| i.key_pressed(egui::Key::Tab)) {
                // Escape closed the list: the dialog around it stays open.
                s.open = false;
            } else if !focused {
                // A click in the list takes focus from the field: keep the list, give focus back.
                let over = ui.input(|i| i.pointer.latest_pos()).is_some_and(|p| s.popup.is_some_and(|r| r.contains(p)));
                if over {
                    regain_focus = true;
                } else {
                    s.open = false;
                }
            }
        } else if enter {
            out = Some(text.clone());
        }
        let (ar, aresp) = ui.allocate_exact_size(vec2(16.0, resp.rect.height()), Sense::click());
        name_button(&aresp, &name.map_or_else(|| tl!("Open list").to_string(), |name| crate::i18n::fmt(tl!("{name} options"), &[("name", name)])));
        // It reaches one border width under the field, so the field's right border is the only line
        // between them: two borders side by side read as a double-width divider.
        let ar_radius = CornerRadius { nw: 0, sw: 0, ne: r.ne, se: r.se };
        let under = Rect::from_min_max(pos2(ar.min.x - ARROW_BORDER, ar.min.y), ar.max);
        let fill = if aresp.hovered() { t.hover } else { t.input };
        let arrow_box = egui::epaint::RectShape::new(under, ar_radius, fill, Stroke::new(ARROW_BORDER, t.input_border), egui::StrokeKind::Inside);
        ui.painter().set(arrow_bg, arrow_box);
        icons::paint(ui.painter(), Rect::from_center_size(ar.center(), vec2(DROPDOWN, DROPDOWN)), "dropdown", t.icon, t.accent);
        // The list drops from the box's left edge, as in Word, not from the arrow (#535).
        let mut list = egui::Popup::menu(&aresp).anchor(resp.rect.union(ar));
        if search {
            // Pinning and filtering leave the list open; a font picked closes it (below).
            list = list.close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
        }
        list.show(crate::rtl::inside(|ui| {
            let picked = if search {
                let source = crate::font_pins::filter(ui, items);
                let rows = if source == crate::font_pins::Source::All {
                    font_rows(&crate::font_pins::pinned(ui.ctx()), &recent_fonts(ui.ctx()), items)
                } else {
                    Some(items.iter().filter(|f| crate::font_pins::Source::of(f) == source).cloned().collect())
                };
                let rows = rows.as_deref().unwrap_or(items);
                list_rows(ui, width, current, rows.len(), &|k| rows.get(k), None, None, preview, true).0
            } else {
                combo_list(ui, width, current, items, preview)
            };
            if let Some(v) = picked {
                out = Some(v);
                ui.close();
            }
            if search {
                ui.separator();
                if ui.button(tl!("Add Font…")).clicked() {
                    out = Some(ADD_FONT.to_string());
                    ui.close();
                }
                #[cfg(target_arch = "wasm32")]
                if ui.button(tl!("Load System Installed Fonts…")).clicked() {
                    out = Some(LOAD_SYSTEM_FONTS.to_string());
                    ui.close();
                }
            }
        }));
        if s.open && !s.matches.is_empty() {
            let matches = s.matches.clone();
            let scroll = reveal.then_some((s.offset, s.view_h));
            let shown = egui::Area::new(search_id.with("list")).order(egui::Order::Tooltip).fixed_pos(resp.rect.left_bottom()).show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style())
                    .show(ui, |ui| {
                        let item = |k: usize| matches.get(k).and_then(|&i| items.get(i));
                        list_rows(ui, width, current, matches.len(), &item, Some(s.highlight), scroll, preview, false)
                    })
                    .inner
            });
            s.popup = Some(shown.response.rect);
            let (picked, offset, view_h) = shown.inner;
            (s.offset, s.view_h) = (offset, view_h);
            if let Some(v) = picked {
                out = Some(v);
                s.open = false;
                regain_focus = false;
                ui.memory_mut(|m| m.surrender_focus(te_id));
            }
        } else {
            s.popup = None;
        }
        if regain_focus && s.open {
            ui.memory_mut(|m| m.request_focus(te_id));
        }
    });
    let keep = (focused || s.open) && out.is_none();
    ui.data_mut(|d| {
        if keep {
            d.insert_temp(edit_id, text);
        } else {
            d.remove::<String>(edit_id);
        }
        if search {
            d.insert_temp(search_id, s);
        }
        d.insert_temp(wheel_id, wheel);
    });
    out
}

/// The wheel over a combo that has the keyboard turns through its list, and scrolls nothing else.
fn turn_wheel(ui: &Ui, resp: &Response, wheel: &mut ComboWheel, items: &[String], text: &str, focused: bool) {
    if !focused || !resp.hovered() {
        wheel.rest = 0.0;
        return;
    }
    let turned = wheel_notches(ui);
    if turned == 0.0 {
        return;
    }
    wheel.rest = (wheel.rest + turned).clamp(-100.0, 100.0);
    let whole = wheel.rest.trunc();
    wheel.rest -= whole;
    if whole != 0.0
        && let Some(value) = stepped(items, wheel.value.as_deref().unwrap_or(text), whole as i32)
    {
        wheel.value = Some(value.clone());
    }
    wheel.since = ui.input(|i| i.time);
}

/// Height of a row drawn by a combo's preview closure (`Previews::font_preview_fn`'s entries).
pub const COMBO_PREVIEW_ROW_H: f32 = 24.0;

/// A combo's scrolling list. Only the rows in view are built: the font menu lists every installed
/// family and each preview loads that font, so building all rows loaded every font on the system
/// (gigabytes on large font collections) and froze the app (#121).
pub fn combo_list(ui: &mut Ui, width: f32, current: &str, items: &[String], preview: Option<&dyn Fn(&mut Ui, &str) -> Response>) -> Option<String> {
    list_rows(ui, width, current, items.len(), &|k| items.get(k), None, None, preview, false).0
}

/// The rows of [`combo_list`], virtualised, for `n` items fetched by index. With a `highlight`
/// that row is marked instead of `current`; `scroll` (last frame's offset and visible height)
/// scrolls the highlight into view; `pins` gives each row a pin ([`crate::font_pins`]). Returns
/// the clicked item, the scroll offset and the height.
#[allow(clippy::too_many_arguments)]
fn list_rows<'a>(
    ui: &mut Ui,
    width: f32,
    current: &str,
    n: usize,
    item: &dyn Fn(usize) -> Option<&'a String>,
    highlight: Option<usize>,
    scroll: Option<(f32, f32)>,
    preview: Option<&dyn Fn(&mut Ui, &str) -> Response>,
    pins: bool,
) -> (Option<String>, f32, f32) {
    let mut out = None;
    let row_h = if preview.is_some() { COMBO_PREVIEW_ROW_H } else { ui.spacing().interact_size.y };
    let desired_h = (n as f32 * (row_h + ui.spacing().item_spacing.y)).min(420.0);
    ui.set_min_height(desired_h);
    let mut area = egui::ScrollArea::vertical().max_height(desired_h);
    if let (Some(h), Some((offset, view_h))) = (highlight, scroll) {
        let top = h as f32 * (row_h + ui.spacing().item_spacing.y);
        let bottom = top + row_h;
        let offset = if top < offset || view_h <= 0.0 {
            top
        } else if bottom > offset + view_h {
            bottom - view_h
        } else {
            offset
        };
        area = area.vertical_scroll_offset(offset.max(0.0));
    }
    let fill = Tokens::get(ui.ctx()).checked;
    let shown = area.show_rows(ui, row_h, n, |ui, range| {
        ui.set_min_width(width + 60.0 + if pins { crate::font_pins::ROOM } else { 0.0 });
        for k in range {
            let Some(it) = item(k) else { continue };
            if let Some(title) = it.strip_prefix(HEADING) {
                ui.allocate_ui_with_layout(vec2(ui.available_width(), row_h), crate::rtl::along(ui, egui::Align::Center), |ui| {
                    ui.set_min_height(row_h);
                    ui.label(egui::RichText::new(title).small().strong());
                });
                continue;
            }
            let lit = highlight == Some(k);
            let resp = match preview {
                Some(p) => {
                    if lit {
                        let r = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), row_h));
                        ui.painter().rect_filled(r, 3.0, fill);
                    }
                    p(ui, it)
                }
                None => ui.pick_label(if highlight.is_some() { lit } else { it == current }, it.as_str()),
            };
            note_hover(ui, &resp, it);
            let pin = pins && {
                // Past the name, at the end of the list's width.
                let wide = Rect::from_x_y_ranges(ui.max_rect().x_range(), resp.rect.y_range());
                let bar = ui.spacing().scroll.bar_width;
                let row = if crate::rtl::on() { wide.with_min_x(wide.left() + bar) } else { wide.with_max_x(wide.right() - bar) };
                crate::font_pins::pin_button(ui, row, it, ui.scope_id().with(("font pin", k)))
            };
            if resp.clicked() && !pin {
                out = Some(it.clone());
            }
        }
    });
    (out, shown.state.clamped_offset().y, shown.inner_rect.height())
}

/// How a drawn button looks this frame. Hover fades in over egui's animation time and the
/// pressed state blends in while the pointer is down, as on egui's own buttons. Framed buttons
/// take egui's widget visuals (fill, stroke, text colour, expansion) so they match `ui.button`;
/// frameless ones take the ribbon's hover/pressed tokens, like [`small`] and [`big`]. With
/// animation effects off (egui's animation time is zero) both states show at once.
pub struct DrawnState {
    pub fill: Color32,
    pub stroke: Stroke,
    pub text: Color32,
    pub expansion: f32,
}

pub fn drawn_state(ui: &Ui, resp: &Response, framed: bool) -> DrawnState {
    let pressed = resp.is_pointer_button_down_on();
    let h = ui.ctx().animate_bool_responsive(resp.id.with("hover"), resp.hovered() || pressed);
    let p = ui.ctx().animate_bool_with_time(resp.id.with("press"), pressed, ui.style().animation_time.min(0.06));
    if framed {
        let w = &ui.visuals().widgets;
        let mix = |a: Color32, b: Color32, c: Color32| a.lerp_to_gamma(b, h).lerp_to_gamma(c, p);
        let num = |a: f32, b: f32, c: f32| egui::lerp(egui::lerp(a..=b, h)..=c, p);
        DrawnState {
            fill: mix(w.inactive.weak_bg_fill, w.hovered.weak_bg_fill, w.active.weak_bg_fill),
            stroke: Stroke::new(
                num(w.inactive.bg_stroke.width, w.hovered.bg_stroke.width, w.active.bg_stroke.width),
                mix(w.inactive.bg_stroke.color, w.hovered.bg_stroke.color, w.active.bg_stroke.color),
            ),
            text: mix(w.inactive.fg_stroke.color, w.hovered.fg_stroke.color, w.active.fg_stroke.color),
            expansion: num(w.inactive.expansion, w.hovered.expansion, w.active.expansion),
        }
    } else {
        let t = Tokens::get(ui.ctx());
        DrawnState {
            fill: Color32::TRANSPARENT.lerp_to_gamma(t.hover, h).lerp_to_gamma(t.pressed, p),
            stroke: Stroke::NONE,
            text: t.text,
            expansion: 0.0,
        }
    }
}

/// A dialog's primary button (OK, Save, Close): the accent fill with `on_accent` text, per theme.
pub fn primary_button(ui: &Ui, text: impl Into<String>) -> egui::Button<'static> {
    let t = Tokens::get(ui.ctx());
    egui::Button::new(egui::RichText::new(text.into()).color(t.on_accent)).fill(t.accent)
}

/// Name a painted button for screen readers and UI automation.
pub fn name_button(resp: &Response, name: &str) {
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, resp.enabled(), name));
}

/// Room for a painted tile of a gallery. It has `name` for screen readers, and comes into view when the keyboard
/// reaches it.
pub(crate) fn tile(ui: &mut Ui, size: egui::Vec2, name: &str) -> (Rect, Response) {
    let (r, resp) = ui.allocate_exact_size(size, Sense::click());
    name_button(&resp, name);
    if resp.gained_focus() {
        resp.scroll_to_me(None);
    }
    (r, resp)
}

/// Whether a number field that shows a value of the document gives another one, `moved`: a key in
/// it also counts as a change of its text. While it is dragged the changes are one Undo step.
pub(crate) fn scrubbed(app: &mut WordApp, field: &Response, moved: bool) -> bool {
    // egui applies what was typed in the frame after the Escape that left the field.
    let changed = moved && field.changed() && (field.dragged() || field.has_focus() || !escaped(&field.ctx));
    if changed && field.dragged() && !field.drag_started() {
        app.session.join_next_undo();
    }
    changed
}

/// The wheel over a number field that has the keyboard steps its value to the next multiple of
/// `step`, once a notch; true when it moved. The notches of one turn are one Undo step. The page
/// under the field doesn't scroll.
pub(crate) fn wheeled<N: egui::emath::Numeric>(
    app: &mut WordApp,
    ui: &Ui,
    field: &Response,
    value: &mut N,
    step: f64,
    range: std::ops::RangeInclusive<f64>,
) -> bool {
    /// What is left below a whole notch, and when the wheel last turned.
    #[derive(Clone, Copy, Default)]
    struct Turn {
        rest: f32,
        at: Option<f64>,
    }
    let id = field.id.with("wheel");
    if !field.has_focus() || !field.contains_pointer() {
        ui.data_mut(|d| d.remove::<Turn>(id));
        return false;
    }
    let turned = wheel_notches(ui);
    if turned == 0.0 {
        return false;
    }
    let mut turn: Turn = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    turn.rest = (turn.rest - turned).clamp(-100.0, 100.0);
    let whole = f64::from(turn.rest.trunc());
    turn.rest = turn.rest.fract();
    let now = ui.input(|i| i.time);
    let old = value.to_f64();
    let new = if whole > 0.0 { ((old / step + 1e-3).floor() + whole) * step } else { ((old / step - 1e-3).ceil() + whole) * step };
    // A value outside the range is left there until it is turned back to it.
    let new = new.clamp(range.start().min(old), range.end().max(old));
    let moved = whole != 0.0 && new.is_finite() && new != old;
    if moved {
        *value = N::from_f64(new);
        // The field shows the new number, not what was being typed in it.
        ui.data_mut(|d| d.remove_temp::<String>(field.id));
        if turn.at.is_some_and(|at| now - at < 0.6) {
            app.session.join_next_undo();
        }
        turn.at = Some(now);
    }
    ui.data_mut(|d| d.insert_temp(id, turn));
    moved
}

/// How many notches the wheel turned in this frame (down is positive), which then scrolls nothing.
fn wheel_notches(ui: &Ui) -> f32 {
    ui.input_mut(|i| {
        let mut notches = 0.0f32;
        for e in &i.events {
            if let egui::Event::MouseWheel { unit, delta, modifiers, .. } = e
                && !modifiers.any()
                && delta.y.is_finite()
            {
                notches -= if *unit == egui::MouseWheelUnit::Point { delta.y / WHEEL_NOTCH } else { delta.y };
            }
        }
        i.smooth_scroll_delta = egui::Vec2::ZERO;
        notches
    })
}

/// Where the widget `id` is, if it was drawn in this frame or the last one. Unlike
/// [`egui::Context::read_response`] this leaves the focus alone: that takes it from a box that got
/// it in the frame of a click somewhere else, such as the reply box a comment's Reply opens.
pub(crate) fn place(ctx: &egui::Context, id: egui::Id) -> Option<egui::Rect> {
    ctx.viewport(|v| v.this_pass.widgets.get(id).or_else(|| v.prev_pass.widgets.get(id)).map(|w| w.rect))
}

/// Whether Escape was pressed in this frame or the one before: a field that says it lost the focus
/// says so in both, and Escape drops what was typed in it.
pub(crate) fn escaped(ctx: &egui::Context) -> bool {
    let pressed = ctx.data(|d| d.get_temp::<u64>(egui::Id::unique("wc_escape_pass")));
    pressed.is_some_and(|p| ctx.cumulative_pass_nr().saturating_sub(p) <= 1)
}

/// At the start of a frame, for [`escaped`].
pub(crate) fn note_escape(ctx: &egui::Context) {
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        let pass = ctx.cumulative_pass_nr();
        ctx.data_mut(|d| d.insert_temp(egui::Id::unique("wc_escape_pass"), pass));
    }
}

/// Name a text box or number box for screen readers, keeping what it says of its value.
pub fn name_field(resp: &Response, name: &str) {
    resp.ctx.accesskit_node_builder(resp.id, |node| node.set_label(name));
}

/// Tell a screen reader that a row just shown is an item of a menu, not a button. `ticked` is for a
/// row with a tick mark: whether it has it. A tick at the end of `label` is read as one too.
pub(crate) fn say_menu_item(row: &Response, label: &str, ticked: Option<bool>) {
    use egui::accesskit::{Role, Toggled};
    let (name, ticked) = label.strip_suffix(" ✓").map_or((label, ticked), |name| (name, Some(true)));
    row.ctx.accesskit_node_builder(row.id, |node| {
        node.set_label(name);
        node.set_role(if ticked.is_some() { Role::MenuItemCheckBox } else { Role::MenuItem });
        if let Some(on) = ticked {
            node.set_toggled(if on { Toggled::True } else { Toggled::False });
        }
    });
}

/// A row of a menu that runs no command of its own: a suggestion, a synonym, a link's row.
pub(crate) fn menu_choice(ui: &mut Ui, text: impl Into<egui::RichText>) -> Response {
    let text = text.into();
    let name = text.text().to_string();
    let row = ui.button(text);
    say_menu_item(&row, &name, None);
    row
}

/// Tell a screen reader that a link just shown is one: egui's selectable text says it is a label.
pub fn say_link(link: Response) -> Response {
    link.ctx.accesskit_node_builder(link.id, |node| node.set_role(egui::accesskit::Role::Link));
    link
}

/// A frameless 22 px icon button (pane close buttons): ribbon-style hover and press feedback.
pub fn icon_button(ui: &mut Ui, icon: &str, tip: &str) -> Response {
    let t = Tokens::get(ui.ctx());
    let (r, resp) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::click());
    let st = drawn_state(ui, &resp, false);
    ui.painter().rect_filled(r, CornerRadius::same(4), st.fill);
    icons::paint(ui.painter(), Rect::from_center_size(r.center(), vec2(14.0, 14.0)), icon, t.icon, t.accent);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tip));
    resp.on_hover_text(tip)
}

/// A text button with a drawn icon in front. Symbols such as ✎ or 💬 aren't in the interface
/// fonts and would draw as empty boxes, so icons are painted (`icons.rs`) rather than typed.
/// It looks and reacts like `ui.button` (see [`drawn_state`]).
pub fn icon_text_button(ui: &mut Ui, icon: &str, text: &str, font: egui::FontId) -> Response {
    icon_text_button_with(ui, icon, text, font, false)
}

/// [`icon_text_button`] that opens a menu: the drop-down marker follows the text.
pub fn icon_text_menu_button(ui: &mut Ui, icon: &str, text: &str, font: egui::FontId) -> Response {
    icon_text_button_with(ui, icon, text, font, true)
}

fn icon_text_button_with(ui: &mut Ui, icon: &str, text: &str, font: egui::FontId, marker: bool) -> Response {
    let t = Tokens::get(ui.ctx());
    let galley = ui.painter().layout_no_wrap(text.to_string(), font, Color32::PLACEHOLDER);
    let pad = ui.spacing().button_padding;
    let icon_w = 16.0;
    let marker_w = if marker { DROPDOWN + 4.0 } else { 0.0 };
    let size = vec2(pad.x + icon_w + 4.0 + galley.size().x + marker_w + pad.x, galley.size().y.max(icon_w) + 2.0 * pad.y);
    let (r, resp) = ui.allocate_exact_size(size, Sense::click());
    let st = drawn_state(ui, &resp, true);
    let r = r.expand(st.expansion);
    ui.painter().rect(r, ui.visuals().widgets.inactive.corner_radius, st.fill, st.stroke, egui::StrokeKind::Inside);
    icons::paint(
        ui.painter(),
        crate::rtl::flip(r, Rect::from_center_size(pos2(r.min.x + pad.x + icon_w / 2.0, r.center().y), vec2(icon_w, icon_w))),
        icon,
        t.icon,
        t.accent,
    );
    let text_x = r.min.x + pad.x + icon_w + 4.0;
    let text_w = galley.size().x;
    let at = Rect::from_min_size(pos2(text_x, r.center().y - galley.size().y / 2.0), galley.size());
    ui.painter().galley(crate::rtl::flip(r, at).min, galley, st.text);
    name_button(&resp, text);
    if marker {
        let c = crate::rtl::flip_pos(r, pos2(text_x + text_w + 4.0 + DROPDOWN / 2.0, r.center().y));
        icons::paint(ui.painter(), Rect::from_center_size(c, vec2(DROPDOWN, DROPDOWN)), "dropdown", st.text, st.text);
    }
    resp
}

/// A drop-down menu item with `icon` before `text`, at least `min_w` wide.
pub fn icon_menu_item(ui: &mut Ui, icon: &str, text: &str, shortcut: &str, min_w: f32) -> Response {
    let t = Tokens::get(ui.ctx());
    let font = egui::TextStyle::Button.resolve(ui.style());
    let galley = ui.painter().layout_no_wrap(text.to_string(), font.clone(), Color32::PLACEHOLDER);
    let sc = (!shortcut.is_empty()).then(|| ui.painter().layout_no_wrap(shortcut.to_string(), font, Color32::PLACEHOLDER));
    let pad = ui.spacing().button_padding;
    let icon_w = 16.0;
    let sc_w = sc.as_ref().map_or(0.0, |g| g.size().x + 3.0 * pad.x);
    let w = (pad.x + icon_w + 6.0 + galley.size().x + sc_w + pad.x).max(min_w).max(ui.available_width());
    let (r, resp) = ui.allocate_exact_size(vec2(w, galley.size().y.max(icon_w) + 2.0 * pad.y), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), text));
    let st = drawn_state(ui, &resp, false);
    ui.painter().rect_filled(r, ui.visuals().widgets.inactive.corner_radius, st.fill);
    let (line, accent) = if ui.is_enabled() { (t.icon, t.accent) } else { (t.text_disabled, t.text_disabled) };
    let text_c = if ui.is_enabled() { st.text } else { t.text_disabled };
    icons::paint(
        ui.painter(),
        crate::rtl::flip(r, Rect::from_center_size(pos2(r.min.x + pad.x + icon_w / 2.0, r.center().y), vec2(icon_w, icon_w))),
        icon,
        line,
        accent,
    );
    let at = Rect::from_min_size(pos2(r.min.x + pad.x + icon_w + 6.0, r.center().y - galley.size().y / 2.0), galley.size());
    ui.painter().galley(crate::rtl::flip(r, at).min, galley, text_c);
    if let Some(g) = sc {
        let at = Rect::from_min_size(pos2(r.max.x - pad.x - g.size().x, r.center().y - g.size().y / 2.0), g.size());
        ui.painter().galley(crate::rtl::flip(r, at).min, g, t.text_disabled);
    }
    resp
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A text box clips at its text's rows: its first row leaves room above the text for a Thai
    /// tone mark raised over an upper vowel, and keeps the text centred.
    #[test]
    fn text_boxes_leave_room_for_thai_marks() {
        let ctx = egui::Context::default();
        ctx.set_fonts(crate::theme::font_definitions(false, false));
        ctx.run_ui(egui::RawInput::default(), |_| {}).drop_without_applying_deltas();
        let mut out = None;
        ctx.run_ui(egui::RawInput::default(), |ui| {
            let plain = egui::FontSelection::Default.resolve(ui.style());
            let simple = ui.fonts_mut(|f| f.layout_job(egui::text::LayoutJob::simple_singleline("ที่น้ำ".into(), plain, Color32::WHITE)));
            let roomy = roomy_layout(ui, &"ที่น้ำ", f32::INFINITY, false);
            out = Some((simple, roomy));
        })
        .drop_without_applying_deltas();
        let (simple, roomy) = out.unwrap();
        let top = |g: &egui::Galley| g.rows[0].glyphs.iter().map(|x| x.pos.y).fold(f32::MAX, f32::min);
        assert!(roomy.size().y > simple.size().y);
        assert!(top(&roomy) > top(&simple) + 1.0, "the text moves down into the room above it");
    }

    /// #653: a large button's label line is no taller than `LABEL_LINE_H` in the interface font, so
    /// two lines (checked at compile time) end above the group title row.
    #[test]
    fn big_button_label_lines_fit_their_slot() {
        let ctx = egui::Context::default();
        ctx.set_fonts(crate::theme::font_definitions(false, false));
        ctx.run_ui(egui::RawInput::default(), |_| {}).drop_without_applying_deltas();
        let h = ctx.fonts_mut(|f| f.layout_no_wrap("Page Number Mail Merge gjpqy".into(), crate::theme::regular(11.5), Color32::WHITE).size().y);
        assert!(h <= LABEL_LINE_H, "label line is {h} px tall");
    }

    #[test]
    fn drawn_buttons_fade_in_on_hover_and_darken_while_pressed() {
        // #305's drawn replacements for ✕, 💬, ✎ and ➕ must react like egui's buttons.
        let ctx = egui::Context::default();
        crate::theme::apply(&ctx, crate::theme::Appearance::Light);
        let clock = std::cell::Cell::new(0u32);
        let seen = std::cell::Cell::new((Rect::NOTHING, Rect::NOTHING, Color32::PLACEHOLDER, Color32::PLACEHOLDER));
        // One 60 fps frame; returns both buttons' rects and fills (framed, frameless).
        let frame = |events: Vec<egui::Event>| {
            clock.set(clock.get() + 1);
            let input = egui::RawInput { time: Some(f64::from(clock.get()) / 60.0), predicted_dt: 1.0 / 60.0, events, ..Default::default() };
            ctx.run_ui(input, |ui| {
                let framed = icon_text_button(ui, "comment", "Comments", regular(12.0));
                let frameless = icon_button(ui, "close", "Close");
                let (a, b) = (drawn_state(ui, &framed, true).fill, drawn_state(ui, &frameless, false).fill);
                seen.set((framed.rect, frameless.rect, a, b));
            })
            .drop_without_applying_deltas();
            seen.get()
        };
        // Half a second of frames, so animations finish; returns the last one.
        let settle = || {
            for _ in 0..29 {
                frame(vec![]);
            }
            frame(vec![])
        };
        let press = |pos, pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
        let w = ctx.global_style().visuals.widgets.clone();
        let t = Tokens::light();

        let (framed, frameless, idle, idle_bare) = settle();
        assert_eq!(idle, w.inactive.weak_bg_fill);
        assert_eq!(idle_bare, Color32::TRANSPARENT);

        // Hover fades in over a few frames rather than jumping, then settles on egui's hovered fill.
        let first = frame(vec![egui::Event::PointerMoved(framed.center())]).2;
        let between = |c: Color32, a: Color32, b: Color32| a.r().min(b.r()) < c.r() && c.r() < a.r().max(b.r());
        assert!(between(first, idle, w.hovered.weak_bg_fill), "hover should animate: {idle:?} → {first:?} → {:?}", w.hovered.weak_bg_fill);
        assert_eq!(settle().2, w.hovered.weak_bg_fill);
        // Held down: blends to the pressed (active) fill.
        frame(vec![press(framed.center(), true)]);
        assert_eq!(settle().2, w.active.weak_bg_fill);
        frame(vec![press(framed.center(), false)]);

        // The frameless close button uses the ribbon's hover and pressed tokens; the other fades out.
        frame(vec![egui::Event::PointerMoved(frameless.center())]);
        let after = settle();
        assert_eq!(after.3, t.hover);
        assert_eq!(after.2, w.inactive.weak_bg_fill);
        frame(vec![press(frameless.center(), true)]);
        assert_eq!(settle().3, t.pressed);
    }

    #[test]
    fn font_matches_puts_exact_and_prefix_before_substring() {
        let items: Vec<String> = ["Arial Black", "Arial", "Courier New", "Times New Roman", "Roman Serif"].map(String::from).to_vec();
        // Case-insensitive; the exact name first, then prefixes, then other substrings.
        assert_eq!(font_matches("ARIAL", &items), vec![1, 0]);
        assert_eq!(font_matches("roman", &items), vec![4, 3]);
        assert_eq!(font_matches(" new ", &items), vec![2, 3]);
        assert!(font_matches("zapfino", &items).is_empty());
        assert_eq!(font_matches("", &items), vec![0, 1, 2, 3, 4]);
    }

    /// Focuses a fresh combo, types `typed`, presses `keys` (one per frame) and returns its value.
    fn type_into_combo(search: bool, items: &[String], typed: &str, keys: &[egui::Key]) -> Option<String> {
        let ctx = egui::Context::default();
        let key = |k| egui::Event::Key { key: k, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE };
        let mut frames = vec![vec![], vec![egui::Event::Text(typed.into())]];
        frames.extend(keys.iter().map(|&k| vec![key(k)]));
        let mut out = None;
        for (n, events) in frames.into_iter().enumerate() {
            ctx.run_ui(egui::RawInput { events, ..Default::default() }, |ui| {
                if n == 0 {
                    ui.memory_mut(|m| m.request_focus(ui.scope_id().with(("combo_edit", "f"))));
                }
                let v = if search { font_combo(ui, "f", 150.0, "", items, None) } else { combo(ui, "f", 150.0, "", items, None) };
                out = out.take().or(v);
            })
            .drop_without_applying_deltas();
        }
        out
    }

    #[test]
    fn recent_fonts_lead_the_font_list() {
        let mut list = Vec::new();
        for n in 0..12 {
            push_recent_font(&mut list, &format!("Font {n}"));
        }
        push_recent_font(&mut list, "font 5");
        push_recent_font(&mut list, "  ");
        push_recent_font(&mut list, &"x".repeat(200));
        assert_eq!(list.len(), MAX_RECENT_FONTS);
        assert_eq!(list.first().map(String::as_str), Some("font 5"));
        assert!(!list.iter().any(|f| f == "Font 5"));
        let rows = font_rows(&[], &list[..2], &["Arial".to_string()]).unwrap();
        assert_eq!(rows.len(), 5);
        assert!(rows[0].starts_with(HEADING) && rows[3].starts_with(HEADING));
        assert_eq!((rows[1].as_str(), rows[4].as_str()), ("font 5", "Arial"));
        assert_eq!(font_rows(&[], &[], &["Arial".to_string()]), None);
        let saved: crate::UiState = serde_json::from_value(serde_json::json!({"recentFonts": ["A", 7, "a", "B"]})).unwrap();
        assert_eq!(saved.recent_fonts, ["A", "B"], "junk and repeats are dropped, the order kept");
        let mut app = crate::WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::new()), crate::Services::default());
        app.run("format.font", serde_json::json!({"name": "Arial"})).unwrap();
        assert_eq!(app.ui.recent_fonts, ["Arial"]);
        app.execute("format.font", serde_json::json!({"name": "Georgia"})).unwrap();
        assert_eq!(app.ui.recent_fonts, ["Arial"], "a script's fonts are not the user's");
    }

    #[test]
    fn typing_in_the_font_box_finds_the_family() {
        // #359: typing "arial" or "roman" picks the installed family; the size box stays literal.
        use egui::Key::{ArrowDown, Enter, Escape};
        let fonts: Vec<String> = ["Arial", "Arial Black", "Courier New", "Times New Roman"].map(String::from).to_vec();
        assert_eq!(type_into_combo(true, &fonts, "arial", &[Enter]).as_deref(), Some("Arial"));
        assert_eq!(type_into_combo(true, &fonts, "roman", &[Enter]).as_deref(), Some("Times New Roman"));
        assert_eq!(type_into_combo(true, &fonts, "arial", &[ArrowDown, Enter]).as_deref(), Some("Arial Black"));
        // Not installed: applied as typed, as Word allows.
        assert_eq!(type_into_combo(true, &fonts, "Zapfino", &[Enter]).as_deref(), Some("Zapfino"));
        assert_eq!(type_into_combo(true, &fonts, "arial", &[Escape]), None);
        let sizes: Vec<String> = ["10", "11", "12"].map(String::from).to_vec();
        assert_eq!(type_into_combo(false, &sizes, "1", &[Enter]).as_deref(), Some("1"));
    }

    /// The field was rounded on all four corners and the arrow on none, so the two looked apart,
    /// and their borders stood side by side as a double-width divider. The field is rounded only
    /// on the left, the arrow only on the right, and the arrow's box lies under the field by one
    /// border width, so a single line divides them; focused or not.
    #[test]
    fn combo_field_and_arrow_share_one_outline() {
        let sizes: Vec<String> = ["10", "11", "12"].map(String::from).to_vec();
        let ctx = egui::Context::default();
        let cases = [crate::theme::Appearance::Light, crate::theme::Appearance::Dark].into_iter().flat_map(|a| [(a, false), (a, true)]);
        for (appearance, focused) in cases {
            crate::theme::apply(&ctx, appearance);
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                if focused {
                    ui.memory_mut(|m| m.request_focus(ui.scope_id().with(("combo_edit", "f"))));
                }
                combo(ui, "f", 150.0, "12", &sizes, None);
            });
            // Painted boxes in paint order: (order, rect, corners, border width).
            let boxes: Vec<(usize, Rect, CornerRadius, f32)> = std::mem::take(&mut out.shapes)
                .into_iter()
                .filter_map(|c| match c.shape {
                    egui::Shape::Rect(r) => Some((r.rect, r.corner_radius, r.stroke.width)),
                    _ => None,
                })
                .enumerate()
                .map(|(i, (rect, c, w))| (i, rect, c, w))
                .collect();
            out.drop_without_applying_deltas();
            let corners: Vec<CornerRadius> = boxes.iter().map(|b| b.2).collect();
            let field = boxes.iter().find(|b| b.2.nw > 0 && b.2.sw == b.2.nw && b.2.ne == 0 && b.2.se == 0);
            let field = field.unwrap_or_else(|| panic!("focused {focused}: no field rounded on the left only in {corners:?}"));
            let arrow_corners = CornerRadius { nw: 0, sw: 0, ne: field.2.nw, se: field.2.sw };
            let arrow = boxes.iter().find(|b| b.2 == arrow_corners);
            let arrow = arrow.unwrap_or_else(|| panic!("focused {focused}: no arrow rounded on the right only in {corners:?}"));
            assert!(!corners.iter().any(|c| c.nw > 0 && c.ne > 0), "focused {focused}: a part is still rounded all round: {corners:?}");
            // One divider as wide as the other borders: the arrow's left border lies exactly under
            // the field's right border, and the field is painted over it.
            assert!(field.3 > 0.0 && arrow.3 == field.3, "focused {focused}: borders {} and {} differ", field.3, arrow.3);
            assert!(
                (arrow.1.min.x - (field.1.max.x - field.3)).abs() < 0.01,
                "focused {focused}: arrow {:?} and field {:?} borders stand apart",
                arrow.1,
                field.1
            );
            assert!(arrow.0 < field.0, "focused {focused}: the arrow's box must be painted under the field");
            assert!(
                (arrow.1.min.y - field.1.min.y).abs() < 0.01 && (arrow.1.max.y - field.1.max.y).abs() < 0.01,
                "focused {focused}: the outlines' tops and bottoms differ"
            );
        }
    }

    #[test]
    fn a_long_combo_list_builds_only_the_rows_in_view() {
        // #121: the font menu built (and so loaded the font of) every installed family.
        let items: Vec<String> = (0..5000).map(|i| format!("Family {i}")).collect();
        let ctx = egui::Context::default();
        let built = std::cell::RefCell::new(Vec::new());
        let row = |ui: &mut Ui, name: &str| {
            built.borrow_mut().push(name.to_string());
            ui.allocate_exact_size(vec2(260.0, COMBO_PREVIEW_ROW_H), Sense::click()).1
        };
        for _ in 0..3 {
            built.borrow_mut().clear();
            ctx.run_ui(egui::RawInput::default(), |ui| {
                assert_eq!(combo_list(ui, 150.0, "", &items, Some(&row)), None);
            })
            .drop_without_applying_deltas();
            let b = built.borrow();
            assert!(!b.is_empty() && b.len() <= 420 / COMBO_PREVIEW_ROW_H as usize + 2, "built {} rows", b.len());
            assert_eq!(b[0], "Family 0");
        }
        // Without previews too.
        ctx.run_ui(egui::RawInput::default(), |ui| {
            assert_eq!(combo_list(ui, 52.0, "8", &items, None), None);
        })
        .drop_without_applying_deltas();
    }

    /// Every number field with a range leaves a value outside it alone until the user edits it:
    /// egui clamps it on every frame and reports that as a change otherwise, so only drawing the
    /// field would rewrite the document (a picture wider than the ribbon's 2000 pt, say).
    #[test]
    fn ranged_number_fields_keep_existing_values() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/src");
        let mut bad = Vec::new();
        let mut stack = vec![std::path::PathBuf::from(dir)];
        while let Some(p) = stack.pop() {
            if p.is_dir() {
                stack.extend(std::fs::read_dir(&p).unwrap().map(|e| e.unwrap().path()));
                continue;
            }
            if p.extension().is_none_or(|e| e != "rs") {
                continue;
            }
            let src = std::fs::read_to_string(&p).unwrap();
            for (i, chunk) in src.split("DragValue::new(").enumerate().skip(1) {
                // The builder chain ends with the call or statement holding it.
                let chain = chunk.split(';').next().and_then(|c| c.split("{\n").next()).unwrap_or(chunk);
                if chain.contains(".range(") && !chain.contains(".clamp_existing_to_range(false)") {
                    bad.push(format!("{} #{i}", p.display()));
                }
            }
        }
        assert!(bad.is_empty(), "ranged DragValue clamps existing values: {bad:?}");
    }
}
