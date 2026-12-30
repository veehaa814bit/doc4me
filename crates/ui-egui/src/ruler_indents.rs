//! The indent markers on the horizontal ruler, dragged as in Word: First Line Indent (the
//! triangle at the top), Hanging Indent (the triangle below it: the first line stays where it is),
//! Left Indent (the box under that: the first line moves with it) and Right Indent. A drag runs
//! `para.indents` on every step, all one undo step; Escape takes it back. Also the rules every
//! drag on a ruler follows ([`LiveDrag`], [`snap`]).
use doc4me_doc::Pos;
use doc4me_doc::resolve::ResolvedPara;
use egui::{Painter, Pos2, Rect, Response, Sense, Shape, Stroke, Ui, pos2};
use serde_json::{Map, Value, json};

use crate::WordApp;
use crate::ruler_tabs::Ruler;
use crate::theme::Tokens;

/// The narrowest text column an indent drag leaves, points.
const MIN_ROOM: f32 = 18.0;

/// A drag on a ruler that runs a command on every step.
#[derive(Clone, Debug)]
pub(crate) struct LiveDrag {
    id: egui::Id,
    /// The caret's paragraph when it began: a drag whose paragraph the caret has left is
    /// abandoned, never applied to the new one.
    at: Pos,
    /// A step has changed the document: later ones join its undo step.
    applied: bool,
    /// Abandoned: nothing more happens until the button is released.
    over: bool,
}

/// Where the pointer has dragged `r`, when this frame's step of the drag is to run.
pub(crate) fn live_drag(app: &mut WordApp, ui: &Ui, r: &Response) -> Option<Pos2> {
    if r.drag_started_by(egui::PointerButton::Primary) {
        app.canvas.live_drag = Some(LiveDrag { id: r.id, at: app.session.sel.focus.clone(), applied: false, over: false });
    }
    let mut d = app.canvas.live_drag.clone().filter(|d| d.id == r.id)?;
    let focus = &app.session.sel.focus;
    let left = d.at.story != focus.story || d.at.path != focus.path;
    // egui ends a drag at Escape itself, so this comes before asking whether it still goes on.
    if !left && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        app.canvas.live_drag = None;
        if d.applied {
            app.session.undo();
        }
        return None;
    }
    if !r.dragged() {
        app.canvas.live_drag = None;
        return None;
    }
    if left && !d.over {
        d.over = true;
        app.canvas.live_drag = Some(d);
        return None;
    }
    if d.over { None } else { r.interact_pointer_pos() }
}

/// Runs a step of the drag [`live_drag`] let go on.
pub(crate) fn live_run(app: &mut WordApp, command: &str, params: Value) {
    let applied = app.canvas.live_drag.as_ref().is_some_and(|d| d.applied);
    if applied {
        app.session.join_next_undo();
    }
    if app.run(command, params).is_ok()
        && let Some(d) = &mut app.canvas.live_drag
    {
        d.applied = true;
    }
}

/// `v` on the ruler's grid of `step` points (0: anywhere).
pub(crate) fn snap(v: f32, step: f32) -> f32 {
    if step > 0.0 && step.is_finite() { (v / step).round() * step } else { v }
}

/// The step a drag on the rulers snaps to, points: a sixteenth of an inch or an eighth of a
/// centimetre, by the measurement unit; none with Alt held.
pub(crate) fn drag_step(ui: &Ui, unit: f32, div: i32) -> f32 {
    if ui.input(|i| i.modifiers.alt) || div <= 0 { 0.0 } else { unit / div as f32 / 2.0 }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Marker {
    FirstLine,
    Hanging,
    Left,
    Right,
}

impl Marker {
    fn label(self) -> &'static str {
        match self {
            Marker::FirstLine => "First Line Indent",
            Marker::Hanging => "Hanging Indent",
            Marker::Left => "Left Indent",
            Marker::Right => "Right Indent",
        }
    }
}

/// The caret paragraph's indents as its lines show them, points from the edges of its column.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Indents {
    left: f32,
    /// The first line's, from the left indent.
    first: f32,
    right: f32,
    /// What the shown (start, end) indents hold besides the indent: an ODF paragraph's padding.
    padding: (f32, f32),
    /// Mirrored on this page: the paragraph's right indent is at its left.
    swapped: bool,
}

impl Indents {
    /// The indents of a paragraph laid out as `rp` on page `number`; `odf`: the document was
    /// opened from ODF, whose padding is counted into them.
    pub(crate) fn of(rp: &ResolvedPara, number: u32, odf: bool) -> Indents {
        let [_, l, _, r] = if odf { rp.padding } else { [0.0; 4] };
        let padding = if rp.bidi { (r, l) } else { (l, r) };
        if rp.mirror_indents && number.is_multiple_of(2) {
            return Indents { left: rp.indent_right, first: rp.indent_first, right: rp.indent_left, padding: (padding.1, padding.0), swapped: true };
        }
        Indents { left: rp.indent_left, first: rp.indent_first, right: rp.indent_right, padding, swapped: false }
    }

    /// `para.indents` params after dragging `m` to `at` points from the column's start edge, the
    /// column being `width` wide with `before` and `after` points of page on its two sides. The
    /// text keeps some room, and the indents stay on the page. `None` when nothing changes.
    fn dragged(&self, m: Marker, at: f32, width: f32, (before, after): (f32, f32), step: f32) -> Option<Value> {
        if !at.is_finite() || !width.is_finite() {
            return None;
        }
        let (start, end) = if self.swapped { ("right", "left") } else { ("left", "right") };
        let (low, room) = (-before.max(0.0), width - MIN_ROOM);
        let mut p = Map::new();
        let mut set = |key: &str, was: f32, now: f32, padding: f32| {
            if (was - now).abs() > 1e-3 {
                p.insert(key.into(), json!(now - padding));
            }
        };
        match m {
            Marker::Left | Marker::Hanging => {
                let left = snap(at, step).min(room - self.right.max(0.0)).max(low);
                set(start, self.left, left, self.padding.0);
                if m == Marker::Hanging {
                    // The first line stays where it is.
                    set("firstLine", self.first, self.left + self.first - left, 0.0);
                }
            }
            Marker::FirstLine => {
                let first = snap(at, step).min(room - self.right.max(0.0)).max(low);
                set("firstLine", self.first, first - self.left, 0.0);
            }
            Marker::Right => {
                let right = snap(width - at, step).min(room - self.left.max(self.left + self.first).max(0.0)).max(-after.max(0.0));
                set(end, self.right, right, self.padding.1);
            }
        }
        (!p.is_empty()).then_some(Value::Object(p))
    }

    /// Where `m` stands, points from the column's start edge.
    fn place(&self, m: Marker, width: f32) -> f32 {
        match m {
            Marker::FirstLine => self.left + self.first,
            Marker::Hanging | Marker::Left => self.left,
            Marker::Right => width - self.right,
        }
    }

    /// The indent `m` sets, without the padding.
    fn value(&self, m: Marker) -> f32 {
        match m {
            Marker::FirstLine => self.first,
            Marker::Hanging | Marker::Left => self.left - self.padding.0,
            Marker::Right => self.right - self.padding.1,
        }
    }
}

/// Draws the markers of the caret's paragraph and handles their drags. `page` is the page left
/// before and after the column. Register after the tab stops, so a marker keeps the pointer where
/// it overlaps one.
pub(crate) fn markers(app: &mut WordApp, ui: &Ui, hp: &Painter, g: &Ruler<'_>, v: &Indents, page: (f32, f32), step: f32) {
    let t = Tokens::get(ui.ctx());
    let line = Stroke::new(1.0, t.text_dim);
    let (top, base) = (g.bar.min.y, g.bar.max.y);
    let up = |x: f32, foot: f32| Shape::convex_polygon(vec![pos2(x - 4.5, foot), pos2(x + 4.5, foot), pos2(x, foot - 5.0)], t.ruler, line);
    let units = app.session.units();
    for m in [Marker::Left, Marker::Hanging, Marker::FirstLine, Marker::Right] {
        let x = (g.x_of)(v.place(m, g.width));
        if !x.is_finite() {
            continue;
        }
        let zone = match m {
            Marker::FirstLine => {
                hp.add(Shape::convex_polygon(vec![pos2(x - 4.5, top), pos2(x + 4.5, top), pos2(x, top + 5.0)], t.ruler, line));
                Rect::from_min_max(pos2(x - 6.0, top - 2.0), pos2(x + 6.0, top + 6.5))
            }
            Marker::Hanging => {
                hp.add(up(x, base - 3.0));
                Rect::from_min_max(pos2(x - 6.0, base - 7.5), pos2(x + 6.0, base - 3.0))
            }
            Marker::Left => {
                let r = Rect::from_min_max(pos2(x - 4.5, base - 3.0), pos2(x + 4.5, base + 1.0));
                hp.rect(r, 0.0, t.ruler, line, egui::StrokeKind::Inside);
                Rect::from_min_max(pos2(x - 6.0, base - 3.0), pos2(x + 6.0, base + 3.0))
            }
            Marker::Right => {
                hp.add(up(x, base - 1.0));
                Rect::from_min_max(pos2(x - 6.0, base - 7.0), pos2(x + 6.0, base + 3.0))
            }
        };
        let r = ui.interact(zone, ui.scope_id().with(("ruler_indent", m)), Sense::click_and_drag());
        crate::widgets::name_button(&r, tl!(m.label()));
        if r.double_clicked() {
            let _ = app.run("para.dialog", json!({}));
        }
        if let Some(pp) = live_drag(app, ui, &r) {
            if let Some(params) = v.dragged(m, (g.dist_at)(pp.x), g.width, page, step) {
                live_run(app, "para.indents", params);
            }
            // A guide down the page shows where the text will line up.
            if let Some(area) = app.canvas.canvas_rect {
                let guide = ui
                    .ctx()
                    .layer_painter(egui::LayerId::new(egui::Order::Foreground, ui.scope_id().with("ruler_indent_guide")))
                    .with_clip_rect(area);
                guide.extend(Shape::dashed_line(&[pos2(x, area.min.y), pos2(x, area.max.y)], Stroke::new(1.0, t.text_dim), 3.0, 3.0));
            }
            let label = format!("{} {}", tl!(m.label()), crate::options::length_in(units, v.value(m)));
            egui::Tooltip::always_open(ui.ctx().clone(), ui.layer_id(), ui.scope_id().with("ruler_indent_tip"), egui::PopupAnchor::Pointer).show(
                |ui| {
                    ui.label(label);
                },
            );
        } else if !r.dragged() {
            r.on_hover_text(tl!(m.label()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use doc4me_doc::props::{Border, BorderStyle, Borders};
    use doc4me_doc::{Document, OdfLayout, Path, StoryRef};
    use egui::vec2;
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable;

    type H = Harness<'static, WordApp>;

    fn harness(d: Document) -> H {
        let mut a = WordApp::new(doc4me_engine::Session::new(d), crate::Services::default());
        a.run("view.ruler", json!({"value": true})).unwrap();
        a.run("file.options", json!({"units": "inches"})).unwrap();
        let mut h = Harness::builder().with_size(vec2(1440.0, 900.0)).build_ui_state(
            |ui, app: &mut WordApp| {
                let ctx = ui.ctx().clone();
                app.logic(&ctx);
                app.ui(ui);
            },
            a,
        );
        h.run_steps(4);
        h
    }

    fn marker(h: &H, label: &str) -> Pos2 {
        h.get_by_label(label).rect().center()
    }

    /// Screen points for `pt` page points on the first page.
    fn wide(h: &mut H, pt: f32) -> f32 {
        let x = |h: &mut H, x| crate::canvas::page_to_screen(h.state_mut(), 0, x, 0.0).unwrap().x;
        x(h, pt) - x(h, 0.0)
    }

    fn button(pos: Pos2, pressed: bool) -> egui::Event {
        egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() }
    }

    fn press_and_move(h: &mut H, from: Pos2, to: Pos2) {
        h.event(egui::Event::PointerMoved(from));
        h.run_steps(1);
        h.event(button(from, true));
        h.run_steps(1);
        for k in 1..=4_u8 {
            h.event(egui::Event::PointerMoved(from + (to - from) * (f32::from(k) / 4.0)));
            h.run_steps(1);
        }
    }

    /// Drags `label` by `pt` page points.
    fn drag(h: &mut H, label: &str, pt: f32) -> Pos2 {
        let from = marker(h, label);
        let to = from + vec2(wide(h, pt), 0.0);
        press_and_move(h, from, to);
        h.event(button(to, false));
        // Off the ruler, so no tip repeats the marker's name.
        h.event(egui::Event::PointerMoved(to + vec2(0.0, 300.0)));
        h.run_steps(3);
        to
    }

    /// The first paragraph's own (left, first line, right) indents.
    fn own(h: &H) -> (Option<f32>, Option<f32>, Option<f32>) {
        let p = &h.state().session.doc.para(StoryRef::Body, &Path::top(0)).unwrap().props;
        (p.indent_left, p.indent_first, p.indent_right)
    }

    #[test]
    fn each_marker_drags_its_own_indent_as_one_undo_step() {
        let mut h = harness(Document::from_text("Sample text"));
        let depth = h.state().session.undo_depth();
        drag(&mut h, "Hanging Indent", 36.0);
        assert_eq!(own(&h), (Some(36.0), Some(-36.0), None), "the first line stays at the margin");
        assert_eq!(h.state().session.undo_depth(), depth + 1);
        drag(&mut h, "Left Indent", 18.0);
        assert_eq!(own(&h), (Some(54.0), Some(-36.0), None), "the first line moves along");
        drag(&mut h, "First Line Indent", 54.0);
        assert_eq!(own(&h), (Some(54.0), Some(18.0), None));
        drag(&mut h, "Right Indent", -72.0);
        assert_eq!(own(&h), (Some(54.0), Some(18.0), Some(72.0)));
        assert_eq!(h.state().session.undo_depth(), depth + 4, "a step for each drag");
        for _ in 0..4 {
            h.state_mut().run("edit.undo", json!({})).unwrap();
        }
        assert_eq!(own(&h), (None, None, None));
    }

    #[test]
    fn escape_takes_a_drag_back() {
        let mut h = harness(Document::from_text("Sample text"));
        let depth = h.state().session.undo_depth();
        let from = marker(&h, "Left Indent");
        let to = from + vec2(wide(&mut h, 36.0), 0.0);
        press_and_move(&mut h, from, to);
        assert_eq!(own(&h).0, Some(36.0));
        h.event(egui::Event::Key { key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() });
        h.run_steps(1);
        assert_eq!(own(&h), (None, None, None));
        // The rest of the drag does nothing.
        h.event(egui::Event::PointerMoved(to + vec2(40.0, 0.0)));
        h.run_steps(1);
        h.event(button(to + vec2(40.0, 0.0), false));
        h.run_steps(2);
        assert_eq!((own(&h), h.state().session.undo_depth()), ((None, None, None), depth));
        // A margin's drag as well.
        let left = |h: &H| h.state().session.doc.last_section.margin_left;
        // Its end past the indent markers, which stand on the margin.
        let (was, from) = (left(&h), h.get_by_label("Left Margin").rect().left_center() + vec2(1.0, 0.0));
        let to = from - vec2(wide(&mut h, 36.0), 0.0);
        press_and_move(&mut h, from, to);
        assert!(left(&h) < was - 20.0, "{}", left(&h));
        h.event(egui::Event::Key { key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() });
        h.run_steps(1);
        h.event(button(to, false));
        h.run_steps(2);
        assert_eq!(left(&h), was);
    }

    /// A list's indents come from its level, not from the paragraph or its style: the markers stand
    /// where the page draws the bullet and the text, not at the margin.
    #[test]
    fn the_markers_stand_at_a_list_paragraphs_bullet_and_text() {
        let mut h = harness(Document::from_text("Bread"));
        h.state_mut().run("para.bullets", json!({})).unwrap();
        h.state_mut().run("caret.home", json!({})).unwrap();
        h.run_steps(3);
        let (first, hanging) = (marker(&h, "First Line Indent").x, marker(&h, "Hanging Indent").x);
        let body_x = h.state_mut().session.layout().pages[0].body.x;
        let margin = crate::canvas::page_to_screen(h.state_mut(), 0, body_x, 0.0).unwrap().x;
        let text = crate::canvas::caret_screen(h.state_mut()).unwrap().0.x;
        assert!(margin < first && first < hanging, "the bullet is indented and the text hangs past it: {margin} {first} {hanging}");
        assert!((hanging - text).abs() < 1.5, "the hanging marker is over the start of the text: {hanging} vs {text}");
    }

    /// In a text box and in the second column the markers stand over that text.
    #[test]
    fn the_markers_are_over_the_carets_own_column() {
        let mut d = Document::from_text(&"Text of the columns\n".repeat(90));
        d.last_section.columns.count = 2;
        d.last_section.columns.space = 36.0;
        let mut h = harness(d);
        let laid = h.state_mut().session.layout();
        let second = laid.pages[0].body.x + 252.0;
        let row = (0..90)
            .find(|i| laid.para_column_at(&Pos::body(*i, 0), 0).is_some_and(|(x, w)| (x - second).abs() < 0.5 && (w - 216.0).abs() < 0.5))
            .expect("a paragraph in the second column");
        h.state_mut().session.sel = doc4me_engine::Selection::caret(Pos::body(row, 0));
        h.run_steps(3);
        let x = crate::canvas::page_to_screen(h.state_mut(), 0, second, 0.0).unwrap().x;
        assert!((marker(&h, "Left Indent").x - x).abs() < 1.0, "{} {x}", marker(&h, "Left Indent").x);
        let end = crate::canvas::page_to_screen(h.state_mut(), 0, second + 216.0, 0.0).unwrap().x;
        assert!((marker(&h, "Right Indent").x - end).abs() < 1.0);
    }

    /// In an ODF document the padding is in the indents shown; an indent set by a drag is without it.
    #[test]
    fn a_right_to_left_odf_paragraphs_padding_stays_out_of_the_indents() {
        let mut d = Document::from_text("Sample");
        d.settings.odf = Some(OdfLayout::default());
        let side = |space: f32| Some(Border { style: BorderStyle::None, width: 0.0, color: None, space });
        let p = d.para_mut(StoryRef::Body, &Path::top(0)).unwrap();
        (p.props.bidi, p.props.indent_left, p.props.indent_right) = (Some(true), Some(36.0), Some(45.0));
        p.props.borders = Some(Borders { left: side(9.0), right: side(27.0), ..Default::default() });
        let mut h = harness(d);
        for (label, pt, start, end) in [("Left Indent", -36.0, 72.0, 45.0), ("Right Indent", 36.0, 72.0, 81.0)] {
            let to = drag(&mut h, label, pt);
            assert_eq!(own(&h), (Some(start), None, Some(end)), "{label}");
            assert!((marker(&h, label).x - to.x).abs() < 2.0, "{label} jumps after release");
        }
    }

    #[test]
    fn a_drag_keeps_the_indents_on_the_page_and_leaves_room_for_text() {
        let v = Indents { left: 36.0, first: -18.0, right: 0.0, ..Default::default() };
        let side = (72.0, 72.0);
        let get = |v: Option<Value>, k: &str| v.and_then(|v| v[k].as_f64()).map(|x| x as f32);
        assert_eq!(get(v.dragged(Marker::Left, -500.0, 468.0, side, 4.5), "left"), Some(-72.0));
        assert_eq!(get(v.dragged(Marker::Left, 5000.0, 468.0, side, 4.5), "left"), Some(450.0));
        assert_eq!(get(v.dragged(Marker::Right, -500.0, 468.0, side, 4.5), "right"), Some(414.0));
        assert_eq!(get(v.dragged(Marker::Right, 5000.0, 468.0, side, 4.5), "right"), Some(-72.0));
        assert_eq!(get(v.dragged(Marker::FirstLine, 60.0, 468.0, side, 0.0), "firstLine"), Some(24.0), "Alt: off the grid");
        assert_eq!(v.dragged(Marker::Left, 36.4, 468.0, side, 4.5), None, "nothing changes");
        // A column narrower than the room asked for, and junk.
        assert_eq!(get(v.dragged(Marker::Left, 5.0, 10.0, side, 4.5), "left"), Some(-8.0));
        for at in [f32::NAN, f32::INFINITY] {
            assert_eq!(v.dragged(Marker::Left, at, 468.0, side, 4.5), None);
            assert_eq!(v.dragged(Marker::Left, 5.0, at, side, 4.5), None);
        }
        // Mirrored indents on an even page: the marker at the left is the right (outside) indent.
        let mut rp = Document::new().styles.resolve_para(&Default::default());
        (rp.mirror_indents, rp.indent_left, rp.indent_right) = (true, 36.0, 9.0);
        let even = Indents::of(&rp, 2, false);
        assert_eq!((even.left, even.right), (9.0, 36.0));
        assert_eq!(get(even.dragged(Marker::Left, 27.0, 468.0, side, 4.5), "right"), Some(27.0));
        assert_eq!(Indents::of(&rp, 1, false).left, 36.0);
    }

    /// Scrolled away from the caret's page, the rulers show the page on the screen, without the
    /// caret paragraph's markers.
    #[test]
    fn the_rulers_follow_the_page_on_the_screen() {
        let mut d = Document::from_text("One\nTwo\nThree");
        for i in [1, 2] {
            d.para_mut(StoryRef::Body, &Path::top(i)).unwrap().props.page_break_before = Some(true);
        }
        let mut h = harness(d);
        assert!(h.query_by_label("Left Margin").is_some() && h.query_by_label("Left Indent").is_some());
        let page_h = h.state().canvas.page_rects[0].height();
        let at = h.state().canvas.scroll_offset + vec2(0.0, page_h * 1.5);
        h.state_mut().canvas.request_scroll(at);
        h.run_steps(6);
        let view = h.state().canvas.canvas_rect.unwrap();
        assert!(!h.state().canvas.page_rects[0].intersects(view), "the first page is out of view");
        assert_eq!(h.state().session.page_hint, 0, "the caret stays on it");
        let shown = h.state().canvas.page_rects.iter().find(|r| r.intersects(view)).copied().unwrap();
        let (left, right) = (marker(&h, "Left Margin").x, marker(&h, "Right Margin").x);
        assert!(shown.min.x <= left && left < right && right <= shown.max.x);
        assert!(h.query_by_label("Top Margin").is_some());
        assert!(h.query_by_label("Left Indent").is_none(), "the caret's paragraph isn't there");
    }
}
