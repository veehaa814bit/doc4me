//! The rest of Word's table mouse (resizing is `table_resize`): over a selection area — just
//! above a column, left of a row, along a cell's left edge — the pointer becomes a selection
//! arrow and a click selects the column, row or cell (a drag goes on selecting); left of a row
//! border or above a column border a "+" button shows, and a click adds a row or column there;
//! over a table, and while the caret is in one, a move handle shows past its top-left corner: a click selects the table, a drag
//! moves it, with a dashed outline of where it goes. What each spot is and does is the engine's
//! (`cmd::table_mouse`); this sends the presses as its commands, in page points.

use doc4me_engine::cmd::table_mouse::{self, Spot, Target};
use doc4me_layout::DocLayout;
use egui::{Color32, Pos2, Rect, Shape, Stroke, Ui, vec2};
use serde_json::json;

use crate::WordApp;
use crate::table_resize::{REACH_PX, page_scale, to_screen};
use crate::theme::Tokens;

/// A press on a table's selection area or move handle, while the button is down.
#[derive(Clone, Debug)]
pub(crate) struct TableDrag {
    page: usize,
    from: (f32, f32),
    to: (f32, f32),
    /// Where the selection was last made to (a drag from a selection area selects as it goes).
    sent: (f32, f32),
    /// The resize reach at the press (page points).
    reach: f32,
    target: Target,
    /// The press said it all, and moving the pointer changes nothing: Cmd/Ctrl added a column to
    /// the selected ones (or took it out), or the whole document is selected.
    done: bool,
    /// The row a Shift+click extends from, read at the press.
    anchor_row: Option<usize>,
}

/// Whether the table mouse is in reach: when resizing is, and not while a border is dragged.
fn available(app: &WordApp) -> bool {
    crate::table_resize::available(app) && app.canvas.table_resize.is_none()
}

/// Counts a press at `at` with those just before it: 1, 2 or 3 clicks in a row.
fn press(app: &mut WordApp, ui: &Ui, at: Pos2) -> u8 {
    let now = ui.input(|i| i.time);
    let (delay, dist) = ui.ctx().options(|o| (o.input_options.max_double_click_delay, o.input_options.max_click_dist));
    let clicks = crate::canvas::press_count(app.canvas.last_press, now, at, delay, dist);
    app.canvas.last_press = Some((now, at, clicks));
    clicks
}

/// Whether the selection starts in the table of `geom`.
fn anchored_in(app: &WordApp, geom: &doc4me_engine::cmd::table_resize::ResizeTarget) -> bool {
    let cells = app.session.selected_table_cells().is_some_and(|c| c.story == geom.story && c.table == geom.table);
    let anchor = &app.session.sel.anchor;
    cells || (anchor.story == geom.story && anchor.path.cell().is_some_and(|(t, ..)| t == geom.table))
}

/// Shift+click beside row `row` with the selection started outside the table: the ordinary
/// Shift+click into a table, which takes the rows up to that one.
fn extend_into(app: &mut WordApp, geom: &doc4me_engine::cmd::table_resize::ResizeTarget, row: usize) {
    let cells = app.session.doc.table(geom.story, &geom.table).and_then(|t| t.rows.get(row)).map_or(0, |r| r.cells.len());
    let (Ok(row), Some(Ok(last))) = (u32::try_from(row), cells.checked_sub(1).map(u32::try_from)) else { return };
    let mut path = geom.table.0.clone();
    path.extend([row, last, 0]);
    let pos = doc4me_doc::Pos { story: geom.story, path: doc4me_doc::Path(path), off: 0 };
    if let Err(e) = app.run_keep_view("caret.set", json!({"pos": pos, "extend": true})) {
        app.status(e);
    }
}

/// The spot under screen point `p`: page, page point, resize reach and the spot.
fn target_at(app: &WordApp, layout: &DocLayout, rects: &[Rect], scale: f32, p: Pos2) -> Option<(usize, f32, f32, f32, Target)> {
    let (page, x, y) = crate::canvas::page_at(rects, layout, scale, p)?;
    let reach = REACH_PX / page_scale(rects, layout, scale, page)?;
    let t = table_mouse::target_at(layout, &app.session.doc, app.session.sel.focus.story, page, x, y, reach)?;
    Some((page, x, y, reach, t))
}

/// Mouse input: a press on a selection area selects (and a drag goes on selecting), on an insert
/// button inserts, on the move handle starts a move (released without moving, it selects the
/// table). `false` (nothing done) when the pointer isn't on any of them, so the caret logic runs.
pub fn pointer(app: &mut WordApp, ui: &Ui, resp: &egui::Response, rects: &[Rect], layout: &DocLayout, scale: f32) -> bool {
    let latest = ui.input(|i| i.pointer.latest_pos());
    if let Some(mut d) = app.canvas.table_drag.take() {
        if let Some(p) = latest
            && let Some(r) = rects.get(d.page)
            && let Some(sc) = page_scale(rects, layout, scale, d.page)
        {
            d.to = ((p.x - r.min.x) / sc, (p.y - r.min.y) / sc);
        }
        let down = ui.input(|i| i.pointer.primary_down());
        let mut at = json!({"page": d.page, "x": d.from.0, "y": d.from.1, "reach": d.reach, "toX": d.to.0, "toY": d.to.1});
        if let Some(row) = d.anchor_row {
            (at["extend"], at["anchorRow"]) = (json!(true), json!(row));
        }
        if d.target.spot == Spot::Handle {
            if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                return true;
            }
            if down {
                app.canvas.table_drag = Some(d);
                return true;
            }
            // Released: a drag moves the table (one undo step), a click selects it.
            let moved = (d.to.0 - d.from.0).abs() >= 0.5 || (d.to.1 - d.from.1).abs() >= 0.5;
            let id = if moved && table_mouse::movable(&d.target.geom) { "table.moveDrag" } else { "table.selectAt" };
            if let Err(e) = app.run_keep_view(id, at) {
                app.status(e);
            }
            return true;
        }
        // A selection area: the selection follows the pointer until the button goes up. A
        // double-click along a cell's left edge selects its row, as in Word.
        if down {
            if d.to != d.sent && !d.done {
                d.sent = d.to;
                let _ = app.run_keep_view("table.selectAt", at);
            }
            app.canvas.table_drag = Some(d);
        } else if matches!(d.target.spot, Spot::Cell(..))
            && resp.double_clicked()
            && let Err(e) = app.run_keep_view("table.selectRow", json!({}))
        {
            app.status(e);
        } else {
            // With the Format Painter armed, the cells taken paint as a drag across text does.
            crate::canvas::apply_format_painter(app);
        }
        return true;
    }
    if !(available(app) && ui.input(|i| i.pointer.primary_pressed()) && resp.contains_pointer()) {
        return false;
    }
    let Some(p) = latest else { return false };
    let Some((page, x, y, reach, target)) = target_at(app, layout, rects, scale, p) else { return false };
    let mods = ui.input(|i| i.modifiers);
    let clicks = press(app, ui, p);
    if let Spot::Row(row) = target.spot {
        if mods.shift && !anchored_in(app, &target.geom) {
            extend_into(app, &target.geom, row);
            return true;
        }
        // A triple-click or Ctrl/Cmd+click beside a row selects the whole document, as beside a line.
        if !mods.shift && (clicks >= 3 || mods.command) {
            if let Err(e) = app.run_keep_view("select.all", json!({"whole": true})) {
                app.status(e);
            }
            app.canvas.table_drag = Some(TableDrag { page, from: (x, y), to: (x, y), sent: (x, y), reach, target, done: true, anchor_row: None });
            return true;
        }
    }
    // Cmd (macOS) / Ctrl on a column's area adds it to the columns already selected.
    let add = ui.input(|i| i.modifiers.command) && matches!(target.spot, Spot::Column(_));
    // Shift on a row's area takes the rows from the selected ones' anchor, kept while dragging.
    let anchor_row = match target.spot {
        Spot::Row(r) if ui.input(|i| i.modifiers.shift) => Some(table_mouse::anchor_row(&app.session, &target.geom.table, r)),
        _ => None,
    };
    let mut at = json!({"page": page, "x": x, "y": y, "reach": reach, "add": add});
    if let Some(row) = anchor_row {
        (at["extend"], at["anchorRow"]) = (json!(true), json!(row));
    }
    match target.spot {
        Spot::InsertRow(_) | Spot::InsertColumn(_) => {
            if let Err(e) = app.run_keep_view("table.insertAt", at) {
                app.status(e);
            }
        }
        spot => {
            // A selection area selects at once; the move handle waits for the release.
            if spot != Spot::Handle
                && let Err(e) = app.run_keep_view("table.selectAt", at)
            {
                app.status(e);
            }
            app.canvas.table_drag = Some(TableDrag { page, from: (x, y), to: (x, y), sent: (x, y), reach, target, done: add, anchor_row });
        }
    }
    true
}

/// The pointer: the move arrows on the handle, the plain arrow on an insert button; over a
/// selection area the system pointer hides and `paint` draws the selection arrow.
pub fn cursor(app: &WordApp, ui: &Ui, resp: &egui::Response, layout: &DocLayout, rects: &[Rect], scale: f32) {
    let spot = match &app.canvas.table_drag {
        Some(d) => Some(d.target.spot),
        None if resp.hovered() && available(app) => {
            ui.input(|i| i.pointer.latest_pos()).and_then(|p| target_at(app, layout, rects, scale, p)).map(|(.., t)| t.spot)
        }
        None => None,
    };
    let icon = match spot {
        Some(Spot::Handle) => egui::CursorIcon::Move,
        Some(Spot::InsertRow(_) | Spot::InsertColumn(_)) => egui::CursorIcon::Default,
        Some(Spot::Column(_) | Spot::Row(_) | Spot::Cell(..)) => egui::CursorIcon::None,
        None => return,
    };
    ui.ctx().set_cursor_icon(icon);
}

/// The move handle of the caret's table and of the table under the pointer; an insert button under the pointer with the
/// border it inserts at; the selection arrow over a selection area; and while the handle is
/// dragged, a dashed outline of where the table goes.
pub fn paint(app: &WordApp, painter: &egui::Painter, t: &Tokens, layout: &DocLayout, rects: &[Rect], scale: f32) {
    let hover = painter.ctx().input(|i| i.pointer.hover_pos());
    let dark = crate::canvas::dark_page(app);
    if let Some(d) = &app.canvas.table_drag {
        match d.target.spot {
            Spot::Handle => {
                let g = &d.target.geom;
                let (x, y) = table_mouse::moved_to(layout, d.page, g, d.to.0 - d.from.0, d.to.1 - d.from.1);
                let (w, h) = (g.right() - g.left(), g.bottom() - g.top());
                if let (Some(a), Some(b)) = (to_screen(rects, layout, scale, d.page, x, y), to_screen(rects, layout, scale, d.page, x + w, y + h)) {
                    let r = Rect::from_two_pos(a, b);
                    let pts = [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()];
                    painter.extend(Shape::dashed_line(&pts, Stroke::new(1.0, t.text), 3.0, 3.0));
                }
            }
            spot => {
                if let Some(p) = hover {
                    arrow(painter, p, spot, dark);
                }
            }
        }
        return;
    }
    if !available(app) {
        return;
    }
    let grip = |page: usize, h: doc4me_geom::Rect| {
        if let (Some(a), Some(b)) = (to_screen(rects, layout, scale, page, h.x, h.y), to_screen(rects, layout, scale, page, h.right(), h.bottom())) {
            move_handle(painter, Rect::from_two_pos(a, b), t);
        }
    };
    // The caret's table shows its move handle wherever the pointer is, as in Word.
    let own: Vec<_> =
        crate::table_resize::caret_handles(app, painter.clip_rect(), layout, rects).into_iter().filter_map(|(page, h, _)| Some((page, h?))).collect();
    for (page, h) in &own {
        grip(*page, *h);
    }
    let Some(p) = hover else { return };
    let Some((page, x, y)) = crate::canvas::page_at(rects, layout, scale, p) else { return };
    let Some(sc) = page_scale(rects, layout, scale, page) else { return };
    let (doc, story, reach) = (&app.session.doc, app.session.sel.focus.story, REACH_PX / sc);
    let s = |x: f32, y: f32| to_screen(rects, layout, scale, page, x, y);
    if let Some(g) = table_mouse::handle_table(layout, doc, story, page, x, y, reach) {
        let h = table_mouse::handle(&g);
        if !own.contains(&(page, h)) {
            grip(page, h);
        }
    }
    let Some(target) = table_mouse::target_at(layout, doc, story, page, x, y, reach) else { return };
    match table_mouse::insert_mark(&target) {
        Some(m) => {
            if let (Some(c), Some(a), Some(b)) = (s(m.center.0, m.center.1), s(m.from.0, m.from.1), s(m.to.0, m.to.1)) {
                insert_button(painter, c, a, b, sc, t);
            }
        }
        None if target.spot != Spot::Handle => arrow(painter, p, target.spot, dark),
        None => {}
    }
}

/// The move handle: a small square with arrows in four directions.
fn move_handle(painter: &egui::Painter, r: Rect, t: &Tokens) {
    painter.rect_filled(r, 1.0, Color32::WHITE);
    painter.rect_stroke(r, 1.0, Stroke::new(1.0, t.text_dim), egui::StrokeKind::Inside);
    let (c, k) = (r.center(), r.width() * 0.34);
    let stroke = Stroke::new(1.0, t.text);
    painter.line_segment([c - vec2(k, 0.0), c + vec2(k, 0.0)], stroke);
    painter.line_segment([c - vec2(0.0, k), c + vec2(0.0, k)], stroke);
    let head = k * 0.5;
    for d in [vec2(1.0, 0.0), vec2(-1.0, 0.0), vec2(0.0, 1.0), vec2(0.0, -1.0)] {
        let (tip, side) = (c + d * k, vec2(-d.y, d.x) * head);
        painter.add(Shape::convex_polygon(vec![tip, tip - d * head + side, tip - d * head - side], t.text, Stroke::NONE));
    }
}

/// An insert button: a circled "+" out from the table, joined to the border it inserts at,
/// which is marked from end to end.
fn insert_button(painter: &egui::Painter, c: Pos2, from: Pos2, to: Pos2, sc: f32, t: &Tokens) {
    painter.line_segment([c, from], Stroke::new(1.0, t.accent));
    painter.line_segment([from, to], Stroke::new(2.0, t.accent));
    let r = (4.5 * sc).clamp(4.0, 12.0);
    painter.circle_filled(c, r, Color32::WHITE);
    painter.circle_stroke(c, r, Stroke::new(1.0, t.accent));
    let (k, plus) = (r * 0.55, Stroke::new(1.5, t.accent));
    painter.line_segment([c - vec2(k, 0.0), c + vec2(k, 0.0)], plus);
    painter.line_segment([c - vec2(0.0, k), c + vec2(0.0, k)], plus);
}

/// The selection arrow at the pointer, its tip on it (the system pointer is hidden there): down
/// over a column; up and right, filled, in a cell; up and right, hollow, beside a row.
fn arrow(painter: &egui::Painter, tip: Pos2, spot: Spot, dark: bool) {
    use std::f32::consts::{FRAC_PI_4, PI};
    let turn = if matches!(spot, Spot::Column(_)) { PI } else { FRAC_PI_4 };
    let (fill, edge) = arrow_colors(spot, dark);
    // An arrow pointing up from its tip at (0, 0), turned clockwise by `turn` (screen points).
    let (sin, cos) = turn.sin_cos();
    let at = |(x, y): (f32, f32)| tip + vec2(x * cos - y * sin, x * sin + y * cos);
    let head = [(0.0, 0.0), (5.5, 6.5), (-5.5, 6.5)].map(at);
    let shaft = [(2.0, 6.5), (2.0, 13.0), (-2.0, 13.0), (-2.0, 6.5)].map(at);
    let outline = [(0.0, 0.0), (5.5, 6.5), (2.0, 6.5), (2.0, 13.0), (-2.0, 13.0), (-2.0, 6.5), (-5.5, 6.5)].map(at);
    painter.add(Shape::convex_polygon(head.to_vec(), fill, Stroke::NONE));
    painter.add(Shape::convex_polygon(shaft.to_vec(), fill, Stroke::NONE));
    painter.add(Shape::closed_line(outline.to_vec(), Stroke::new(1.0, edge)));
}

/// The arrow's fill and edge: black on white over a column or cell (white on the dark paper's
/// grey in dark mode, where black would vanish), white on black beside a row.
fn arrow_colors(spot: Spot, dark: bool) -> (Color32, Color32) {
    match spot {
        Spot::Column(_) | Spot::Cell(..) if dark => (Color32::WHITE, Color32::from_gray(doc4me_render::DARK_PAPER)),
        Spot::Column(_) | Spot::Cell(..) => (Color32::BLACK, Color32::WHITE),
        _ => (Color32::WHITE, Color32::BLACK),
    }
}
