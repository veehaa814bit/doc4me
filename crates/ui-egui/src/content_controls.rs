//! Content controls on the page: the frame and title tab of the control the caret is in (every
//! control in Design Mode), check boxes that tick on a click or Space, and the list or calendar of a
//! drop-down, combo box or date picker. Everything ends in a `developer.*` command.

use crate::widgets::SteadyPick as _;
use doc4me_doc::Pos;
use doc4me_doc::control::{ControlKind, ControlRange};
use doc4me_layout::DocLayout;
use egui::{Align2, Rect, Stroke, Ui, pos2, vec2};
use serde_json::{Value, json};

use crate::WordApp;
use crate::theme::{Tokens, regular};

/// Most controls framed at once (Design Mode in a long form).
const MAX_FRAMED: usize = 400;

/// What the canvas remembers between frames.
#[derive(Default)]
pub struct ControlUi {
    /// Clickable check boxes shown this frame: (screen rect, where the content starts).
    checks: Vec<Check>,
    /// The list/calendar button of the control the caret is in.
    button: Option<(Rect, Pos)>,
    /// The open list or calendar.
    popup: Option<Popup>,
}

impl ControlUi {
    /// Is the list or calendar of the control at the caret open?
    pub(crate) fn open(&self) -> bool {
        self.popup.is_some()
    }
}

/// A check box or radio choice shown this frame.
#[derive(Clone)]
struct Check {
    rect: Rect,
    /// Where its content starts.
    at: Pos,
    /// Its name for assistive technology.
    label: String,
    radio: bool,
    checked: bool,
    locked: bool,
}

struct Popup {
    /// Just opened: the current item or day is to take the keyboard.
    opened: bool,
    /// Content start of the control it belongs to.
    at: Pos,
    /// Where it hangs from (screen).
    anchor: Rect,
    /// Calendar month shown (year, month).
    month: (i64, u32),
}

fn screen(pr: Rect, scale: f32, r: doc4me_geom::Rect) -> Rect {
    Rect::from_min_size(pos2(pr.min.x + r.x * scale, pr.min.y + r.y * scale), vec2(r.w * scale, r.h * scale))
}

/// The control's content on screen, one rect per page it is on.
fn frames(app: &WordApp, layout: &DocLayout, rects: &[Rect], scale: f32, r: &ControlRange) -> Vec<Rect> {
    let a = r.content_start();
    let mut out: Vec<(usize, Rect)> = Vec::new();
    for (pi, sr) in layout.selection_rects(&app.session.doc, &a, &r.end, app.session.page_hint) {
        let Some(pr) = rects.get(pi) else { continue };
        let s = screen(*pr, scale, sr);
        match out.iter_mut().find(|(p, _)| *p == pi) {
            Some((_, u)) => *u = u.union(s),
            None => out.push((pi, s)),
        }
    }
    if out.is_empty()
        && let Some(c) = layout.caret_on(&a, app.session.page_hint)
        && let Some(pr) = rects.get(c.page)
    {
        out.push((c.page, Rect::from_min_size(pos2(pr.min.x + c.x * scale, pr.min.y + c.top * scale), vec2(4.0, c.height * scale))));
    }
    out.into_iter().map(|(_, r)| r.expand2(vec2(2.0, 1.0))).collect()
}

/// Draw the frames (inside the canvas viewport, after the selection).
pub fn paint(app: &mut WordApp, painter: &egui::Painter, t: &Tokens, layout: &DocLayout, rects: &[Rect], scale: f32) {
    app.controls.checks.clear();
    app.controls.button = None;
    let story = app.session.sel.focus.story;
    let current = app.session.doc.control_at(&app.session.sel.focus);
    let mut shown: Vec<ControlRange> = if app.session.view.design_mode {
        app.session.doc.control_ranges(story).into_iter().take(MAX_FRAMED).collect()
    } else {
        current.clone().into_iter().collect()
    };
    // Check boxes are clickable wherever they are, framed or not.
    let all = if app.session.view.design_mode { shown.clone() } else { app.session.doc.control_ranges(story) };
    let mut found = 0;
    for r in &all {
        let ControlKind::CheckBox { checked, .. } = r.control.kind else { continue };
        found += 1;
        if found > MAX_FRAMED {
            break;
        }
        if let Some(rect) = frames(app, layout, rects, scale, r).first().copied() {
            let label = if r.control.title.is_empty() { tl!("Check box").to_string() } else { r.control.title.clone() };
            let radio = r.control.radio_state().is_some();
            app.controls.checks.push(Check { rect, at: r.content_start(), label, radio, checked, locked: !r.control.lock.can_edit() });
        }
    }
    shown.sort_by_key(|r| r.depth);
    for r in &shown {
        let is_current = current.as_ref().is_some_and(|c| c.start == r.start);
        let fr = frames(app, layout, rects, scale, r);
        let stroke = Stroke::new(1.0, if is_current { t.accent } else { t.accent.gamma_multiply(0.55) });
        for f in &fr {
            painter.rect_stroke(*f, 1.0, stroke, egui::StrokeKind::Outside);
        }
        // The title tab above the first line (its tag in Design Mode when it has no title).
        let title = if r.control.title.is_empty() && app.session.view.design_mode { r.control.tag.as_str() } else { r.control.title.as_str() };
        if let Some(first) = fr.first()
            && !title.is_empty()
        {
            let font = regular(9.5);
            let w = painter.layout_no_wrap(title.to_string(), font.clone(), t.accent_text).size().x + 10.0;
            let tab = Rect::from_min_size(pos2(first.min.x, first.min.y - 14.0), vec2(w.min(320.0), 14.0));
            painter.rect_filled(tab, egui::CornerRadius { nw: 3, ne: 3, sw: 0, se: 0 }, if is_current { t.accent } else { t.checked });
            let ink = if is_current { t.on_accent } else { t.accent_text };
            painter.with_clip_rect(tab).text(pos2(tab.min.x + 5.0, tab.center().y), Align2::LEFT_CENTER, title, font, ink);
        }
        // The list/calendar button at the right of the current one. A table tool that is on has the
        // pointer, so there is no button to take the press from it.
        if is_current
            && app.canvas.table_tool.is_none()
            && matches!(r.control.kind, ControlKind::ComboBox { .. } | ControlKind::DropDown { .. } | ControlKind::Date { .. })
            && let Some(last) = fr.last()
        {
            let b = Rect::from_min_size(pos2(last.max.x + 1.0, last.min.y), vec2(14.0, last.height().max(12.0)));
            painter.rect_filled(b, 1.0, t.checked);
            painter.rect_stroke(b, 1.0, Stroke::new(1.0, t.accent), egui::StrokeKind::Inside);
            let c = b.center();
            painter.add(egui::Shape::convex_polygon(
                vec![pos2(c.x - 3.5, c.y - 1.5), pos2(c.x + 3.5, c.y - 1.5), pos2(c.x, c.y + 2.5)],
                t.text,
                Stroke::NONE,
            ));
            app.controls.button = Some((b, r.content_start()));
        }
    }
    if app.controls.popup.as_ref().is_some_and(|p| current.as_ref().is_none_or(|c| c.content_start() != p.at)) {
        app.controls.popup = None;
    }
}

/// The list or calendar button painted this frame, as a button over the page: a press on it neither
/// moves the caret nor starts a selection, though text may stand under it.
pub fn list_button(app: &mut WordApp, ui: &Ui) {
    let Some((rect, at)) = app.controls.button.clone() else { return };
    let button =
        ui.interact(rect, ui.scope_id().with("content_control_list"), egui::Sense::click_and_drag()).on_hover_cursor(egui::CursorIcon::Default);
    let dates = app.session.doc.control_at(&at).is_some_and(|r| matches!(r.control.kind, ControlKind::Date { .. }));
    let name = if dates { tl!("Choose date") } else { tl!("Choose item") };
    button.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
    let open = app.controls.open();
    ui.ctx().accesskit_node_builder(button.id, |n| n.set_expanded(open));
    if button.clicked() {
        if open {
            app.controls.popup = None;
            app.canvas.want_focus = true;
        } else {
            open_list(app);
        }
    }
}

/// Opens the list or calendar of the control the caret is in, the keyboard in it; `false` when it
/// has none.
pub(crate) fn open_list(app: &mut WordApp) -> bool {
    let Some((anchor, at)) = app.controls.button.clone() else { return false };
    let today = today();
    let month = date_of(app, &at).map(|(y, m, _)| (y, m)).unwrap_or((today.0, today.1));
    app.controls.popup = Some(Popup { opened: true, at, anchor, month });
    true
}

/// After the canvas handled the pointer: a click ticks a check box.
pub fn clicks(app: &mut WordApp, resp: &egui::Response) {
    if let Some(at) = access(&app.controls.checks, resp) {
        click_toggle(app, &at);
        return;
    }
    if !resp.clicked() {
        return;
    }
    let Some(p) = resp.interact_pointer_pos() else { return };
    if let Some(at) = app.controls.checks.iter().find(|c| c.rect.contains(p)).map(|c| c.at.clone()) {
        click_toggle(app, &at);
    }
}

/// A click puts the caret at the box, as it does in a text or list control, so the next keys are for that box. The
/// toggle names the box too: a click never ticks another one, wherever the caret is.
fn click_toggle(app: &mut WordApp, at: &Pos) {
    let _ = app.run("caret.set", json!({"pos": at}));
    let _ = toggle(app, at);
    app.canvas.want_focus = true;
}

/// Tells assistive technology about the check boxes and radio choices on the page; returns the
/// one it asked to press.
fn access(checks: &[Check], resp: &egui::Response) -> Option<Pos> {
    use egui::accesskit::{Action, Rect as Bounds, Role, Toggled};
    let mut pressed = None;
    for (i, c) in checks.iter().enumerate() {
        let id = resp.id.with(("content_check", i));
        let node = resp.ctx.accesskit_node_builder(id, |n| {
            n.set_role(if c.radio { Role::RadioButton } else { Role::CheckBox });
            n.set_label(c.label.as_str());
            n.set_toggled(if c.checked { Toggled::True } else { Toggled::False });
            let r = c.rect;
            n.set_bounds(Bounds { x0: r.min.x.into(), y0: r.min.y.into(), x1: r.max.x.into(), y1: r.max.y.into() });
            if c.locked {
                n.set_disabled();
            } else {
                n.add_action(Action::Click);
            }
        });
        // Without a listener there is nothing to tell.
        node?;
        if !c.locked && resp.ctx.input(|input| input.has_accesskit_action_request(id, Action::Click)) {
            pressed = Some(c.at.clone());
        }
    }
    pressed
}

/// Ticks or clears the check box whose content starts at `at`, and leaves the caret in front of its mark. Choosing a radio
/// choice clears the one that was on. That can move the chosen one, if both stand in one paragraph and the two symbols
/// differ in length: it is the one of its group that is on now.
fn toggle(app: &mut WordApp, at: &Pos) -> Result<Value, String> {
    let controls = |app: &WordApp| app.session.doc.control_ranges(at.story).into_iter();
    let radio = controls(app).find(|r| r.content_start() == *at).and_then(|r| r.control.radio);
    let answer = app.run("developer.toggleCheckBox", json!({"at": at}))?;
    if let Some(radio) = radio {
        let chosen = |r: &ControlRange| {
            matches!(r.control.kind, ControlKind::CheckBox { checked: true, .. })
                && r.control.radio_state().is_some_and(|state| state.form == radio.form && state.group == radio.group)
        };
        if let Some(now) = controls(app).find(chosen).map(|r| r.content_start()).filter(|now| now != at) {
            let _ = app.run("caret.set", json!({"pos": now}));
        }
    }
    Ok(answer)
}

/// Space with the caret in front of a check box's mark, where a click on the box puts it: ticks or clears the box and
/// says so. `false` when the caret is elsewhere, and Space is typed; also behind the mark, where a click beside the box
/// puts it. A box that refuses takes the key as well, so that nothing is typed beside it.
pub(crate) fn space(app: &mut WordApp) -> bool {
    let sel = &app.session.sel;
    let at_box = |r: &ControlRange| matches!(r.control.kind, ControlKind::CheckBox { .. }) && sel.is_collapsed() && sel.focus == r.content_start();
    let Some(r) = app.session.doc.control_at(&sel.focus).filter(at_box) else { return false };
    let answer = toggle(app, &r.content_start());
    if let Some(on) = answer.ok().and_then(|state| state["checked"].as_bool()) {
        // The page has the keyboard, so a screen reader hears nothing from the box itself.
        let name = if r.control.title.is_empty() { tl!("Check box") } else { r.control.title.as_str() };
        crate::announce::say(app, &format!("{name} {}", if on { tl!("On") } else { tl!("Off") }));
    }
    true
}

fn date_of(app: &WordApp, at: &Pos) -> Option<(i64, u32, u32)> {
    let r = app.session.doc.control_at(at)?;
    match &r.control.kind {
        ControlKind::Date { full_date, .. } => doc4me_engine::cmd::controls::parse_date(full_date),
        _ => None,
    }
}

fn today() -> (i64, u32, u32) {
    // The computer's local date, not UTC's.
    let (y, m, d) = doc4me_engine::cmd::civil_from_days((doc4me_engine::cmd::now_local() / 86_400) as i64);
    (y, m, d)
}

/// The open list or calendar (outside the canvas viewport, above everything). The arrow keys go
/// through it, Enter or Space chooses and Escape closes it; the page has the keyboard again after.
pub fn popup(app: &mut WordApp, ctx: &egui::Context) {
    let Some(pop) = app.controls.popup.as_mut() else { return };
    let opened = std::mem::take(&mut pop.opened);
    let (at, anchor) = (pop.at.clone(), pop.anchor);
    let Some(r) = app.session.doc.control_at(&at) else {
        app.controls.popup = None;
        return;
    };
    let t = Tokens::get(ctx);
    let at_json = serde_json::to_value(&at).unwrap_or_default();
    let mut close = false;
    let area = egui::Area::new(egui::Id::unique("content_control_popup"))
        .order(egui::Order::Foreground)
        .fixed_pos(pos2(anchor.max.x - 180.0, anchor.max.y + 2.0));
    let shown = area.show(ctx, |ui| {
        egui::Frame::popup(ui.style()).fill(t.menu).show(ui, |ui| {
            ui.set_min_width(180.0);
            match &r.control.kind {
                ControlKind::ComboBox { items, .. } | ControlKind::DropDown { items, .. } => {
                    let text = app.session.doc.control_text(&r);
                    let current = items.iter().position(|item| item.display == text);
                    egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                        let rows: Vec<egui::Response> =
                            items.iter().enumerate().map(|(i, item)| ui.pick_label(current == Some(i), &item.display)).collect();
                        if let Some(index) = rows.iter().position(egui::Response::clicked) {
                            let _ = app.run("developer.chooseItem", json!({"at": at_json, "index": index}));
                            close = true;
                        }
                        // (The Down of the Alt+Down that opened it is not a step in it.)
                        if !opened {
                            step_rows(ui, &rows);
                        } else if let Some(row) = rows.get(current.unwrap_or(0)) {
                            row.request_focus();
                            row.scroll_to_me(None);
                        }
                    });
                }
                ControlKind::Date { .. } => {
                    let (now, set) = (today(), date_of(app, &at));
                    let Some(pop) = app.controls.popup.as_mut() else { return };
                    if let Some(day) = calendar(ui, &t, &mut pop.month, set, opened.then_some(set.unwrap_or(now).2)) {
                        let (y, m) = pop.month;
                        let _ = app.run("developer.setDate", json!({"at": at_json, "date": format!("{y:04}-{m:02}-{day:02}")}));
                        close = true;
                    }
                    if ui.button(tl!("Today")).clicked() {
                        let (y, m, d) = now;
                        let _ = app.run("developer.setDate", json!({"at": at_json, "date": format!("{y:04}-{m:02}-{d:02}")}));
                        close = true;
                    }
                }
                _ => close = true,
            }
        });
    });
    let outside = ctx.input(|i| i.pointer.any_pressed())
        && ctx.input(|i| i.pointer.interact_pos()).is_some_and(|p| !shown.response.rect.contains(p) && !anchor.contains(p));
    close |= ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
    if close || outside {
        app.controls.popup = None;
    }
    // A press elsewhere says itself where the keyboard goes.
    if close {
        app.canvas.want_focus = true;
    }
}

/// Moves the keyboard through `rows`, a list from top to bottom: Up and Down go round, Home and End
/// to its ends.
fn step_rows(ui: &Ui, rows: &[egui::Response]) {
    use egui::{EventFilter, Key, Modifiers};
    let Some(at) = rows.iter().position(egui::Response::has_focus) else { return };
    let keys = EventFilter { vertical_arrows: true, ..Default::default() };
    ui.memory_mut(|m| rows.iter().for_each(|row| m.set_focus_lock_filter(row.id, keys)));
    let last = rows.len().saturating_sub(1);
    let next = ui.input_mut(|i| {
        if i.consume_key(Modifiers::NONE, Key::ArrowDown) {
            Some(if at >= last { 0 } else { at + 1 })
        } else if i.consume_key(Modifiers::NONE, Key::ArrowUp) {
            Some(at.checked_sub(1).unwrap_or(last))
        } else if i.consume_key(Modifiers::NONE, Key::Home) {
            Some(0)
        } else if i.consume_key(Modifiers::NONE, Key::End) {
            Some(last)
        } else {
            None
        }
    });
    if let Some(row) = next.and_then(|i| rows.get(i)) {
        row.request_focus();
        row.scroll_to_me(None);
    }
}

/// A month grid (Monday first); returns the day clicked. `set`: the control's own date, marked.
/// `focus`: the day to give the keyboard.
fn calendar(ui: &mut Ui, t: &Tokens, month: &mut (i64, u32), set: Option<(i64, u32, u32)>, focus: Option<u32>) -> Option<u32> {
    let (y, m) = *month;
    let mut picked = None;
    ui.horizontal(|ui| {
        let back = ui.small_button("‹");
        crate::widgets::name_button(&back, tl!("Previous month"));
        if back.clicked() {
            *month = if m == 1 { (y - 1, 12) } else { (y, m - 1) };
        }
        ui.label(egui::RichText::new(format!("{y:04}-{m:02}")).strong());
        let on = ui.small_button("›");
        crate::widgets::name_button(&on, tl!("Next month"));
        if on.clicked() {
            *month = if m == 12 { (y + 1, 1) } else { (y, m + 1) };
        }
    });
    let (y, m) = (y.clamp(1, 9999), m.clamp(1, 12));
    let first = doc4me_engine::cmd::controls::days_from_civil(y, m, 1);
    // 1970-01-01 was a Thursday: Monday-first column of the 1st.
    let lead = (first + 3).rem_euclid(7) as u32;
    let days = doc4me_engine::cmd::controls::days_in_month(y, m);
    crate::rtl::Grid::new("cc_calendar").spacing(vec2(2.0, 2.0)).show(ui, |ui| {
        for cell in 0..(lead + days) {
            if cell < lead {
                ui.label("");
            } else {
                let d = cell - lead + 1;
                let b =
                    egui::Button::new(egui::RichText::new(d.to_string()).color(t.text)).min_size(vec2(22.0, 18.0)).selected(set == Some((y, m, d)));
                let day = ui.add(b);
                if focus == Some(d) {
                    day.request_focus();
                }
                if day.clicked() {
                    picked = Some(d);
                }
            }
            if (cell + 1) % 7 == 0 {
                ui.end_row();
            }
        }
    });
    picked
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::accesskit::{Role, Toggled};
    use egui_kittest::kittest::{NodeT, Queryable};

    /// A click, from the pointer or a screen reader, selects a radio choice of an imported form
    /// in one undo step; its label shows beside it.
    #[test]
    fn pointer_and_screen_reader_clicks_select_a_radio_choice() {
        let input = br#"<office:document xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0"
            xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" xmlns:form="urn:oasis:names:tc:opendocument:xmlns:form:1.0"
            xmlns:draw="urn:oasis:names:tc:opendocument:xmlns:drawing:1.0"
            office:mimetype="application/vnd.oasis.opendocument.text" office:version="1.3">
            <office:body><office:text><office:forms><form:form form:name="Form">
                <form:radio form:id="north" form:name="Direction" form:label="North" form:selected="true" form:current-selected="false"/>
                <form:radio form:id="south" form:name="Direction" form:label="South" form:selected="false" form:current-selected="true"/>
            </form:form></office:forms><text:p><draw:control text:anchor-type="as-char" draw:control="north"/></text:p>
            <text:p><draw:control text:anchor-type="as-char" draw:control="south"/></text:p></office:text></office:body></office:document>"#;
        let document = doc4me_engine::io::open_bytes("choices.fodt", input).unwrap();
        let app = WordApp::new(doc4me_engine::Session::new(document), Default::default());
        let mut h = egui_kittest::Harness::builder().with_size(vec2(1440.0, 900.0)).build_ui_state(
            |ui, app: &mut WordApp| {
                let ctx = ui.ctx().clone();
                app.logic(&ctx);
                app.ui(ui);
            },
            app,
        );
        h.run_steps(6);
        let check = |h: &egui_kittest::Harness<'_, WordApp>, selected: &str| {
            let node = h.get_by_role_and_label(Role::RadioButton, selected);
            assert_eq!(node.accesskit_node().toggled(), Some(Toggled::True));
            let other = h.get_by_role_and_label(egui::accesskit::Role::RadioButton, if selected == "North" { "South" } else { "North" });
            assert_eq!(other.accesskit_node().toggled(), Some(egui::accesskit::Toggled::False));
            let ranges = h.state().session.doc.control_ranges(doc4me_doc::StoryRef::Body);
            let on: Vec<_> = ranges.iter().filter(|r| matches!(r.control.kind, ControlKind::CheckBox { checked: true, .. })).collect();
            assert_eq!(on.iter().map(|r| r.control.title.as_str()).collect::<Vec<_>>(), [selected]);
        };
        check(&h, "South");
        let depth = h.state().session.undo_depth();
        let north = h.get_by_role_and_label(Role::RadioButton, "North").rect().center();
        h.event(egui::Event::PointerMoved(north));
        h.step();
        for pressed in [true, false] {
            h.event(egui::Event::PointerButton { pos: north, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() });
            h.step();
        }
        h.run_steps(3);
        check(&h, "North");
        // Space at a choice that is on changes nothing, and is not typed.
        press_space(&mut h);
        check(&h, "North");
        assert_eq!(said(&h), "North On");
        assert_eq!(h.state().session.undo_depth(), depth + 1);
        h.state_mut().run("edit.undo", json!({})).unwrap();
        h.run_steps(3);
        check(&h, "South");
        h.get_by_role_and_label(Role::RadioButton, "North").click_accesskit();
        h.run_steps(3);
        check(&h, "North");
        assert_eq!(h.state().session.undo_depth(), depth + 1);
    }

    fn press_space(h: &mut egui_kittest::Harness<'_, WordApp>) {
        let key = |pressed| egui::Event::Key { key: egui::Key::Space, physical_key: None, pressed, repeat: false, modifiers: Default::default() };
        for event in [key(true), egui::Event::Text(" ".into()), key(false)] {
            h.event(event);
        }
        h.run_steps(2);
    }

    /// The announcement for screen readers.
    fn said(h: &egui_kittest::Harness<'_, WordApp>) -> String {
        crate::announce::current(h.state()).unwrap_or_default().to_string()
    }

    /// The text, with each check box as [ ] or [x].
    fn body(h: &egui_kittest::Harness<'_, WordApp>) -> String {
        let text = h.state().session.doc.plain_text(doc4me_doc::StoryRef::Body);
        text.replace('\u{2610}', "[ ]").replace('\u{2612}', "[x]")
    }

    /// A window on `app` whose page has the keyboard.
    fn page_harness(app: WordApp) -> egui_kittest::Harness<'static, WordApp> {
        let mut h = egui_kittest::Harness::builder().with_size(vec2(1440.0, 900.0)).build_ui_state(
            |ui, app: &mut WordApp| {
                let ctx = ui.ctx().clone();
                app.logic(&ctx);
                app.ui(ui);
            },
            app,
        );
        h.state_mut().canvas.want_focus = true;
        h.run_steps(6);
        h
    }

    /// `text` with a check box at the end of each of `paragraphs`.
    fn check_box_harness(text: &str, paragraphs: &[usize]) -> egui_kittest::Harness<'static, WordApp> {
        let mut app = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::from_text(text)), Default::default());
        for &i in paragraphs {
            app.run("caret.set", json!({"pos": Pos::body(i, 0)})).unwrap();
            app.run("caret.end", json!({})).unwrap();
            app.run("developer.checkBox", json!({})).unwrap();
        }
        page_harness(app)
    }

    fn click_at(h: &mut egui_kittest::Harness<'_, WordApp>, at: egui::Pos2) {
        h.event(egui::Event::PointerMoved(at));
        h.step();
        for pressed in [true, false] {
            h.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() });
            h.step();
        }
        h.run_steps(3);
    }

    fn click_check_box(h: &mut egui_kittest::Harness<'_, WordApp>, nth: usize) {
        let at = h.get_all_by_role_and_label(Role::CheckBox, "Check box").nth(nth).unwrap().rect().center();
        click_at(h, at);
    }

    fn check_box_is_ticked(h: &egui_kittest::Harness<'_, WordApp>) -> bool {
        let ranges = h.state().session.doc.control_ranges(doc4me_doc::StoryRef::Body);
        ranges.iter().any(|r| matches!(r.control.kind, ControlKind::CheckBox { checked: true, .. }))
    }

    #[test]
    fn space_after_a_click_on_a_check_box_ticks_that_box_and_leaves_the_text() {
        let mut h = check_box_harness("Keep this\nOne\nTwo", &[1, 2]);
        h.state_mut().run("select.range", json!({"anchor": Pos::body(0, 0), "focus": Pos::body(0, 4)})).unwrap();
        click_check_box(&mut h, 1);
        assert_eq!(body(&h), "Keep this\nOne[ ]\nTwo[x]", "the click ticks the box");
        press_space(&mut h);
        assert_eq!(body(&h), "Keep this\nOne[ ]\nTwo[ ]", "Space clears the box that was clicked");
        assert_eq!(said(&h), "Check box Off");
        h.state_mut().run("edit.undo", json!({})).unwrap();
        assert_eq!(body(&h), "Keep this\nOne[ ]\nTwo[x]", "Undo takes back the Space alone");
        h.state_mut().run("edit.redo", json!({})).unwrap();
        press_space(&mut h);
        assert_eq!(body(&h), "Keep this\nOne[ ]\nTwo[x]", "after Undo and Redo, the caret is still at the box");
        assert_eq!(said(&h), "Check box On");
    }

    /// Nothing refuses `caret.set` at a box that is on the page, so the test makes the command unavailable.
    #[test]
    fn a_click_ticks_the_check_box_it_is_on_even_when_the_caret_stays_at_another() {
        let mut h = check_box_harness("One\nTwo", &[0, 1]);
        let mut specs = h.state().session.registry.all().to_vec();
        specs.iter_mut().find(|spec| spec.id == "caret.set").unwrap().enabled = |_| Some("refused by the test");
        h.state_mut().session.registry = std::sync::Arc::new(doc4me_engine::Registry::new(specs));
        let caret = h.state().session.sel.clone();
        click_check_box(&mut h, 0);
        assert_eq!(h.state().session.sel, caret, "the caret is still at the second box");
        assert_eq!(body(&h), "One[x]\nTwo[ ]");
    }

    #[test]
    fn the_arrow_keys_reach_a_check_box_and_space_ticks_it() {
        let mut h = check_box_harness("One", &[0]);
        h.state_mut().run("caret.set", json!({"pos": Pos::body(0, 3)})).unwrap();
        press_space(&mut h);
        assert_eq!(body(&h), "One [ ]", "the caret is in front of the control, not in it");
        h.key_press(egui::Key::ArrowRight);
        h.run_steps(2);
        press_space(&mut h);
        assert_eq!(body(&h), "One [x]");
    }

    /// The choice that is cleared stands in front of the other one in the same line, and its two symbols differ in length.
    #[test]
    fn the_caret_stays_at_a_radio_choice_that_moves_when_the_other_is_cleared() {
        for click in [true, false] {
            let mut app = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::from_text("a b")), Default::default());
            for (at, title, on) in [(3, "South", false), (1, "North", true)] {
                app.run("caret.set", json!({"pos": Pos::body(0, at)})).unwrap();
                app.run("developer.checkBox", json!({"title": title, "checked": on})).unwrap();
                app.run("developer.properties", json!({"checkedSymbol": "x"})).unwrap();
                let start = app.session.doc.control_at(&app.session.sel.focus).unwrap().start;
                app.session.doc.control_mut(&start).unwrap().radio = Some(Default::default());
            }
            let south = app.session.doc.control_ranges(doc4me_doc::StoryRef::Body)[1].content_start();
            let mut h = page_harness(app);
            assert_eq!(body(&h), "ax b[ ]");
            if click {
                let at = h.get_by_role_and_label(egui::accesskit::Role::RadioButton, "South").rect().center();
                click_at(&mut h, at);
            } else {
                h.state_mut().run("caret.set", json!({"pos": south})).unwrap();
                press_space(&mut h);
            }
            assert_eq!(body(&h), "a[ ] bx");
            press_space(&mut h);
            assert_eq!(body(&h), "a[ ] bx", "Space at the choice that is on is not typed; chosen with a click: {click}");
            assert_eq!(said(&h), "South On");
        }
    }

    #[test]
    fn space_is_typed_when_the_caret_is_not_at_a_check_box() {
        let mut h = check_box_harness("Keep this\nOne\n", &[1]);
        h.state_mut().run("caret.set", json!({"pos": Pos::body(0, 4)})).unwrap();
        let (top, height) = crate::canvas::caret_screen(h.state_mut()).unwrap();
        let text = top + vec2(0.0, height / 2.0);
        click_check_box(&mut h, 0);
        h.key_press(egui::Key::ArrowRight);
        h.run_steps(2);
        press_space(&mut h);
        assert_eq!(body(&h), "Keep this\nOne[x] \n", "an arrow key took the caret past the mark");
        click_check_box(&mut h, 0);
        click_at(&mut h, text);
        press_space(&mut h);
        assert_eq!(body(&h), "Keep  this\nOne[ ] \n", "a click took it to other text");
        click_check_box(&mut h, 0);
        for pressed in [true, false] {
            h.event(egui::Event::PointerButton { pos: text, button: egui::PointerButton::Secondary, pressed, modifiers: Default::default() });
            h.run_steps(2);
        }
        h.key_press(egui::Key::Escape);
        h.run_steps(2);
        press_space(&mut h);
        assert_eq!(body(&h), "Keep   this\nOne[x] \n", "so did a right click, whose menu was closed again");
        click_check_box(&mut h, 0);
        for at in [Pos::body(1, 0), Pos::body(0, 4)] {
            h.state_mut().execute("caret.set", json!({"pos": at})).unwrap();
        }
        press_space(&mut h);
        assert_eq!(body(&h), "Keep    this\nOne[ ] \n", "so did an agent, to where it was before the click");
        let at = h.state().session.doc.control_ranges(doc4me_doc::StoryRef::Body)[0].content_start();
        h.state_mut().run("select.range", json!({"anchor": Pos::body(1, 0), "focus": at})).unwrap();
        press_space(&mut h);
        assert_eq!(body(&h), "Keep    this\n [ ] \n", "text selected up to the box is replaced");
        h.state_mut().run("caret.docEnd", json!({})).unwrap();
        h.state_mut().run("developer.plainText", json!({})).unwrap();
        press_space(&mut h);
        assert_eq!(body(&h), "Keep    this\n [ ] \n ", "the caret is in a text control");
    }

    #[test]
    fn text_other_than_the_space_key_is_typed_in_front_of_the_check_box() {
        let mut h = check_box_harness("One", &[0]);
        let commit = egui::Event::Ime(egui::ImeEvent::Commit(" ".into()));
        let replace =
            |before_chars| vec![egui::Event::Ime(egui::ImeEvent::DeleteSurrounding { before_chars, after_chars: 0 }), egui::Event::Text(" ".into())];
        let steps = [
            (vec![egui::Event::Text("x".into())], "Onex[x]", "a letter"),
            (vec![commit], "Onex [ ]", "an input method's space"),
            (replace(2), "One [x]", "a space in place of what an input method erased"),
        ];
        for (events, text, what) in steps {
            click_check_box(&mut h, 0);
            for e in events {
                h.event(e);
            }
            h.run_steps(2);
            assert_eq!(body(&h), text, "{what}");
        }
        // The text in front of the box is locked now, so the deletion is refused.
        h.state_mut().run("select.range", json!({"anchor": Pos::body(0, 0), "focus": Pos::body(0, 4)})).unwrap();
        h.state_mut().run("developer.plainText", json!({})).unwrap();
        h.state_mut().run("developer.properties", json!({"lockEdit": true})).unwrap();
        let at = h.state().session.doc.control_ranges(doc4me_doc::StoryRef::Body)[1].content_start();
        h.state_mut().run("caret.set", json!({"pos": at})).unwrap();
        for e in replace(1) {
            h.event(e);
        }
        h.run_steps(2);
        assert_eq!(body(&h), "One  [x]", "a space for text that an input method could not erase");
    }

    #[test]
    fn space_after_a_click_on_a_check_box_is_not_typed_into_an_open_equation() {
        let mut h = check_box_harness("\nOne", &[1]);
        h.state_mut().run("caret.docStart", json!({})).unwrap();
        h.state_mut().run("insert.equation", json!({"linear": "x"})).unwrap();
        h.run_steps(2);
        click_check_box(&mut h, 0);
        assert!(h.state().session.math.is_none(), "the caret has left the equation");
        press_space(&mut h);
        assert_eq!(body(&h), "x\nOne[ ]", "ticked and cleared");
    }

    #[test]
    fn space_after_a_click_on_a_locked_check_box_types_nothing() {
        let mut h = check_box_harness("Keep this\nOne", &[1]);
        h.state_mut().run("developer.properties", json!({"lockEdit": true})).unwrap();
        h.state_mut().run("select.range", json!({"anchor": Pos::body(0, 0), "focus": Pos::body(0, 4)})).unwrap();
        click_check_box(&mut h, 0);
        press_space(&mut h);
        assert_eq!(body(&h), "Keep this\nOne[ ]");
    }

    #[test]
    fn a_check_box_ticked_far_from_the_caret_stays_in_view() {
        let mut h = check_box_harness(&"Line\n".repeat(160), &[120]);
        h.state_mut().session.sel = doc4me_engine::Selection::caret(Pos::body(0, 0));
        let shown = h.state().canvas.scroll_offset;
        click_check_box(&mut h, 0);
        assert!(check_box_is_ticked(&h));
        assert_eq!(h.state().canvas.scroll_offset, shown, "the click leaves the view, with the caret pages away");
        h.state_mut().canvas.scroll_offset = Default::default();
        h.run_steps(2);
        press_space(&mut h);
        h.run_steps(4);
        assert!(!check_box_is_ticked(&h));
        let shown = h.query_by_role_and_label(egui::accesskit::Role::CheckBox, "Check box").is_some();
        assert!(shown, "Space brings the view back to the box it clears");
    }

    /// #11882: a screen reader learns from a check box's node whether the box is ticked.
    #[test]
    fn a_check_box_reports_in_the_access_tree_whether_it_is_ticked() {
        type Window = egui_kittest::Harness<'static, WordApp>;
        let mut app = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::from_text("One\nTwo")), Default::default());
        for (i, tag) in ["one", "two"].into_iter().enumerate() {
            app.run("caret.set", json!({"pos": Pos::body(i, 0)})).unwrap();
            app.run("developer.checkBox", json!({"tag": tag, "checked": tag == "one"})).unwrap();
        }
        let mut h = page_harness(app);
        let click = |h: &mut Window, i: usize| {
            let at = h.get_all_by_role_and_label(Role::CheckBox, "Check box").nth(i).unwrap().rect().center();
            click_at(h, at);
        };
        let reported = |h: &Window| -> Vec<Option<Toggled>> {
            h.get_all_by_role_and_label(Role::CheckBox, "Check box").map(|n| n.accesskit_node().toggled()).collect()
        };
        let (on, off) = (Some(Toggled::True), Some(Toggled::False));
        assert_eq!(reported(&h), [on, off], "as the document has them");
        click(&mut h, 1);
        assert_eq!(reported(&h), [on, on], "after a click on the second");
        h.state_mut().run("edit.undo", json!({})).unwrap();
        h.run_steps(2);
        assert_eq!(reported(&h), [on, off], "after Undo");

        // A box that refuses the click stays as it is, and says so.
        h.state_mut().run("developer.properties", json!({"control": "one", "lockEdit": true})).unwrap();
        click(&mut h, 0);
        assert_eq!(reported(&h), [on, off], "the first is locked");
        h.state_mut().run("review.restrict", json!({"mode": "readOnly"})).unwrap();
        h.run_steps(2);
        click(&mut h, 1);
        assert_eq!(reported(&h), [on, off], "the document is protected");
    }
}

#[cfg(test)]
#[path = "window_tests/content_controls.rs"]
mod window_content_controls;
