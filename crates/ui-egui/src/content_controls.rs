//! Content controls on the page: the frame and title tab of the control the caret is in (every
//! control in Design Mode), check boxes that tick on click, and the list or calendar of a
//! drop-down, combo box or date picker. Everything ends in a `developer.*` command.

use crate::widgets::SteadyPick as _;
use doc4me_doc::Pos;
use doc4me_doc::control::{ControlKind, ControlRange};
use doc4me_layout::DocLayout;
use egui::{Align2, Rect, Stroke, Ui, pos2, vec2};
use serde_json::json;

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
        // The list/calendar button at the right of the current one.
        if is_current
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

/// After the canvas handled the pointer: a click ticks a check box or opens a list/calendar.
pub fn clicks(app: &mut WordApp, resp: &egui::Response) {
    if let Some(at) = access(&app.controls.checks, resp) {
        toggle(app, &at);
        return;
    }
    if !resp.clicked() {
        return;
    }
    let Some(p) = resp.interact_pointer_pos() else { return };
    if let Some((b, at)) = app.controls.button.clone()
        && b.contains(p)
    {
        let today = today();
        let month = date_of(app, &at).map(|(y, m, _)| (y, m)).unwrap_or((today.0, today.1));
        app.controls.popup = if app.controls.popup.is_some() { None } else { Some(Popup { at, anchor: b, month }) };
        return;
    }
    if let Some(at) = app.controls.checks.iter().find(|c| c.rect.contains(p)).map(|c| c.at.clone()) {
        toggle(app, &at);
    }
}

fn toggle(app: &mut WordApp, at: &Pos) {
    let at = serde_json::to_value(at).unwrap_or_default();
    let _ = app.run("developer.toggleCheckBox", json!({"at": at}));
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

/// The open list or calendar (outside the canvas viewport, above everything).
pub fn popup(app: &mut WordApp, ctx: &egui::Context) {
    let Some(pop) = app.controls.popup.as_ref() else { return };
    let (at, anchor) = (pop.at.clone(), pop.anchor);
    let Some(r) = app.session.doc.control_at(&at) else {
        app.controls.popup = None;
        return;
    };
    let t = Tokens::get(ctx);
    let at_json = serde_json::to_value(&at).unwrap_or_default();
    let mut close = false;
    let area = egui::Area::new(egui::Id::new("content_control_popup"))
        .order(egui::Order::Foreground)
        .fixed_pos(pos2(anchor.max.x - 180.0, anchor.max.y + 2.0));
    let shown = area.show(ctx, |ui| {
        egui::Frame::popup(ui.style()).fill(t.menu).show(ui, |ui| {
            ui.set_min_width(180.0);
            match &r.control.kind {
                ControlKind::ComboBox { items, .. } | ControlKind::DropDown { items, .. } => {
                    egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                        for (i, item) in items.iter().enumerate() {
                            if ui.pick_label(false, &item.display).clicked() {
                                let _ = app.run("developer.chooseItem", json!({"at": at_json, "index": i}));
                                close = true;
                            }
                        }
                    });
                }
                ControlKind::Date { .. } => {
                    if let Some(pop) = app.controls.popup.as_mut()
                        && let Some(day) = calendar(ui, &t, &mut pop.month)
                    {
                        let (y, m) = pop.month;
                        let _ = app.run("developer.setDate", json!({"at": at_json, "date": format!("{y:04}-{m:02}-{day:02}")}));
                        close = true;
                    }
                    if ui.button(tl!("Today")).clicked() {
                        let (y, m, d) = today();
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
    if close || outside || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        app.controls.popup = None;
    }
}

/// A month grid (Monday first); returns the day clicked.
fn calendar(ui: &mut Ui, t: &Tokens, month: &mut (i64, u32)) -> Option<u32> {
    let (y, m) = *month;
    let mut picked = None;
    ui.horizontal(|ui| {
        if ui.small_button("‹").clicked() {
            *month = if m == 1 { (y - 1, 12) } else { (y, m - 1) };
        }
        ui.label(egui::RichText::new(format!("{y:04}-{m:02}")).strong());
        if ui.small_button("›").clicked() {
            *month = if m == 12 { (y + 1, 1) } else { (y, m + 1) };
        }
    });
    let (y, m) = (y.clamp(1, 9999), m.clamp(1, 12));
    let first = doc4me_engine::cmd::controls::days_from_civil(y, m, 1);
    // 1970-01-01 was a Thursday: Monday-first column of the 1st.
    let lead = (first + 3).rem_euclid(7) as u32;
    let days = doc4me_engine::cmd::controls::days_in_month(y, m);
    egui::Grid::new("cc_calendar").spacing(vec2(2.0, 2.0)).show(ui, |ui| {
        for cell in 0..(lead + days) {
            if cell < lead {
                ui.label("");
            } else {
                let d = cell - lead + 1;
                let b = egui::Button::new(egui::RichText::new(d.to_string()).color(t.text)).min_size(vec2(22.0, 18.0));
                if ui.add(b).clicked() {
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
        assert_eq!(h.state().session.undo_depth(), depth + 1);
        h.state_mut().run("edit.undo", json!({})).unwrap();
        h.run_steps(3);
        check(&h, "South");
        h.get_by_role_and_label(Role::RadioButton, "North").click_accesskit();
        h.run_steps(3);
        check(&h, "North");
        assert_eq!(h.state().session.undo_depth(), depth + 1);
    }
}
