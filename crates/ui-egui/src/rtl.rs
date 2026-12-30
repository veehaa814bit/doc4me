//! The window laid out from the right for a right-to-left interface language.
//!
//! `ui.horizontal` runs right to left wherever the enclosing layout prefers it, so direction is
//! inherited from a root: the body of each panel, window and menu goes through [`inside`]. Columns
//! are opened with [`vertical`] (egui's own starts at the left again), the far end of a row with
//! [`far_side`], forms with [`Grid`], and what a widget paints itself is placed with [`flip`]. egui
//! mirrors its own widgets by `Style::right_to_left`, which [`sync`] keeps to the language.
//!
//! The document is never mirrored: its direction is its own.

use std::ops::{Deref, DerefMut};

use egui::{Align, Align2, Id, InnerResponse, Layout, Pos2, Rect, Ui, UiBuilder, Vec2, pos2};

/// Is the interface language written from right to left?
pub fn on() -> bool {
    crate::i18n::current().right_to_left()
}

/// Keep egui's own widgets to the interface language's direction.
pub fn sync(ctx: &egui::Context) {
    let want = on();
    if ctx.global_style().right_to_left != want {
        ctx.all_styles_mut(|style| style.right_to_left = want);
        ctx.request_repaint();
    }
}

/// Do rows opened in `ui` run from right to left, in an interface that does?
fn flows(ui: &Ui) -> bool {
    on() && ui.layout().prefer_right_to_left()
}

/// The layout of a menu or window body that starts at the side reading starts from.
pub fn column() -> Layout {
    Layout::top_down(if on() { Align::Max } else { Align::Min })
}

/// The body of a panel, window, menu or tooltip, laid out in the interface's direction.
pub fn inside<R>(add: impl FnOnce(&mut Ui) -> R) -> impl FnOnce(&mut Ui) -> R {
    move |ui| {
        if !on() || flows(ui) {
            return add(ui);
        }
        let layout = column().with_cross_justify(ui.layout().horizontal_justify());
        ui.scope_builder(UiBuilder::new().layout(layout), add).inner
    }
}

/// `ui.vertical`, keeping to the side the rows around it start from.
pub fn vertical<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R> {
    if flows(ui) { ui.scope_builder(UiBuilder::new().layout(Layout::top_down(Align::Max)), add) } else { ui.vertical(add) }
}

/// `ui.horizontal_top`, with its first item at the side reading starts from.
pub fn horizontal_top<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R> {
    if flows(ui) { ui.scope_builder(UiBuilder::new().layout(Layout::right_to_left(Align::Min)), add) } else { ui.horizontal_top(add) }
}

/// The layout of what belongs at a row's far end, filled from that end inwards.
pub fn far_side(ui: &Ui, align: Align) -> Layout {
    if flows(ui) { Layout::left_to_right(align) } else { Layout::right_to_left(align) }
}

/// The layout of a row in `ui`'s direction.
pub fn along(ui: &Ui, align: Align) -> Layout {
    if flows(ui) { Layout::right_to_left(align) } else { Layout::left_to_right(align) }
}

/// Run `add` from left to right whatever the interface does: a strip that scrolls sideways has no
/// right edge to start from.
pub fn left_to_right<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    if flows(ui) { ui.scope_builder(UiBuilder::new().layout(Layout::top_down(Align::Min)), add).inner } else { add(ui) }
}

/// [`left_to_right`] inside a row, which gives it `size`: what fills a row from the right can't tell
/// how wide it will be.
pub fn boxed<R>(ui: &mut Ui, size: Vec2, add: impl FnOnce(&mut Ui) -> R) -> R {
    if !flows(ui) {
        return add(ui);
    }
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    ui.scope_builder(UiBuilder::new().max_rect(rect).layout(Layout::top_down(Align::Min)), add).inner
}

/// The row inside a strip that scrolls sideways, drawn from its right end in a mirrored interface.
/// `ui` is the strip's own, opened in [`left_to_right`]; `room` is the width in view.
pub fn strip<R>(ui: &mut Ui, room: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    if !on() {
        return ui.horizontal_top(add).inner;
    }
    // The row starts where its last frame's width ends.
    let key = ui.scope_id().with("rtl_strip");
    let known = ui.data(|d| d.get_temp::<f32>(key)).unwrap_or(0.0);
    let start = ui.cursor().min;
    let height = ui.available_height().min(10_000.0);
    let width = known.max(room);
    let builder = UiBuilder::new().max_rect(Rect::from_min_size(start, Vec2::new(width, height))).layout(Layout::right_to_left(Align::Min));
    let shown = ui.scope_builder(builder, add);
    let now = shown.response.rect.width();
    if now.is_finite() && (now - known).abs() > 0.5 {
        ui.data_mut(|d| d.insert_temp(key, now));
        ui.ctx().request_repaint();
    }
    shown.inner
}

/// `rect` inside `whole` as a mirrored interface has it: as far from the right as it was from the left.
pub fn flip(whole: Rect, rect: Rect) -> Rect {
    if !on() {
        return rect;
    }
    Rect::from_min_max(pos2(whole.min.x + whole.max.x - rect.max.x, rect.min.y), pos2(whole.min.x + whole.max.x - rect.min.x, rect.max.y))
}

/// [`flip`] for a point.
pub fn flip_pos(whole: Rect, at: Pos2) -> Pos2 {
    if on() { pos2(whole.min.x + whole.max.x - at.x, at.y) } else { at }
}

/// The anchor of text that starts, or ends, at a point placed with [`flip_pos`].
pub fn anchor(align: Align2) -> Align2 {
    if !on() {
        return align;
    }
    let x = match align.x() {
        Align::Min => Align::Max,
        Align::Center => Align::Center,
        Align::Max => Align::Min,
    };
    Align2([x, align.y()])
}

/// A side panel at the side reading starts from.
pub fn start_panel(id: &'static str) -> egui::Panel {
    if on() { egui::Panel::right(id) } else { egui::Panel::left(id) }
}

/// The words of a button with an arrow, pointing the way things move. (`>>` turns by itself, being a
/// character with a mirror image.)
pub fn arrows(text: &str) -> String {
    let turned = |c| match c {
        '→' => '←',
        '←' => '→',
        c => c,
    };
    if on() { text.chars().map(turned).collect() } else { text.to_string() }
}

/// `ui.columns`, the first at the side reading starts from.
pub fn columns<R>(ui: &mut Ui, count: usize, add: impl FnOnce(&mut [Ui]) -> R) -> R {
    if !flows(ui) {
        return ui.columns(count, add);
    }
    ui.columns(count, |cols| {
        let mut own: Vec<Ui> = cols.iter_mut().rev().map(|c| c.new_child(UiBuilder::new().layout(Layout::top_down(Align::Max)))).collect();
        let out = add(&mut own);
        for (col, filled) in cols.iter_mut().rev().zip(&own) {
            col.advance_cursor_after_rect(filled.min_rect());
        }
        out
    })
}

/// `egui::Grid`, which can only run from the left, with its first column at the right in a
/// mirrored interface. Elsewhere it is egui's own.
pub struct Grid {
    grid: egui::Grid,
    id: Id,
    spacing: Option<Vec2>,
    striped: bool,
    min_row_height: Option<f32>,
}

impl Grid {
    pub fn new(id_salt: impl egui::AsIdSalt + Clone) -> Self {
        let id = Id::unique(("rtl_grid", id_salt.clone()));
        Self { grid: egui::Grid::new(id_salt), id, spacing: None, striped: false, min_row_height: None }
    }

    pub fn num_columns(mut self, columns: usize) -> Self {
        self.grid = self.grid.num_columns(columns);
        self
    }

    pub fn spacing(mut self, spacing: impl Into<Vec2>) -> Self {
        let spacing = spacing.into();
        self.grid = self.grid.spacing(spacing);
        self.spacing = Some(spacing);
        self
    }

    pub fn striped(mut self, striped: bool) -> Self {
        self.grid = self.grid.striped(striped);
        self.striped = striped;
        self
    }

    pub fn min_col_width(mut self, width: f32) -> Self {
        self.grid = self.grid.min_col_width(width);
        self
    }

    pub fn min_row_height(mut self, height: f32) -> Self {
        self.grid = self.grid.min_row_height(height);
        self.min_row_height = Some(height);
        self
    }

    pub fn show<R>(self, ui: &mut Ui, add: impl FnOnce(&mut Cells) -> R) -> InnerResponse<R> {
        if !flows(ui) {
            return self.grid.show(ui, |ui| add(&mut Cells::Grid(ui)));
        }
        let key = ui.scope_id().with(self.id);
        let last = ui.data(|d| d.get_temp::<Sizes>(key)).unwrap_or_default();
        let spacing = self.spacing.unwrap_or(ui.spacing().item_spacing);
        let min_row = self.min_row_height.unwrap_or(ui.spacing().interact_size.y);
        let striped = self.striped;
        ui.scope_builder(UiBuilder::new().layout(Layout::top_down(Align::Max)), |ui| {
            ui.spacing_mut().item_spacing = spacing;
            let row = open_row(ui, last.rows.first().copied().unwrap_or(0.0).max(min_row));
            let start = row.cursor().max.x;
            let mut cells =
                Cells::Mirrored(Box::new(Mirrored { outer: ui, row, last, now: Sizes::default(), col: 0, start, gap: spacing.x, min_row, striped }));
            let out = add(&mut cells);
            if let Cells::Mirrored(mut m) = cells {
                if m.col > 0 || m.touched() {
                    m.end_row();
                }
                if m.now != m.last {
                    let now = std::mem::take(&mut m.now);
                    m.outer.data_mut(|d| d.insert_temp(key, now));
                    m.outer.ctx().request_repaint();
                }
            }
            out
        })
    }
}

/// The widths of the columns and the heights of the rows, as the last frame had them.
#[derive(Clone, Debug, Default, PartialEq)]
struct Sizes {
    columns: Vec<f32>,
    rows: Vec<f32>,
}

fn open_row(outer: &mut Ui, height: f32) -> Ui {
    let room = outer.available_rect_before_wrap();
    let rect = Rect::from_min_max(room.min, pos2(room.max.x, room.min.y + height));
    outer.new_child(UiBuilder::new().max_rect(rect).layout(Layout::right_to_left(Align::Center)))
}

/// What a [`Grid`]'s cells are added to: used as a `Ui`, each widget taking the next cell.
pub enum Cells<'a> {
    Grid(&'a mut Ui),
    Mirrored(Box<Mirrored<'a>>),
}

pub struct Mirrored<'a> {
    outer: &'a mut Ui,
    row: Ui,
    last: Sizes,
    now: Sizes,
    col: usize,
    /// The right edge of the cell being filled.
    start: f32,
    gap: f32,
    min_row: f32,
    striped: bool,
}

impl Mirrored<'_> {
    fn touched(&self) -> bool {
        self.row.cursor().max.x < self.start - 0.01
    }

    /// Once a widget has filled the cell, the next one goes to the next column.
    fn next_cell(&mut self) {
        if !self.touched() {
            return;
        }
        let at = self.row.cursor().max.x;
        let width = (self.start - at - self.gap).max(0.0);
        if self.now.columns.len() <= self.col {
            self.now.columns.resize(self.col + 1, 0.0);
        }
        if let Some(w) = self.now.columns.get_mut(self.col) {
            *w = w.max(width.ceil());
        }
        let column = self.last.columns.get(self.col).copied().unwrap_or(0.0);
        if column > width {
            self.row.add_space(column - width);
        }
        self.col += 1;
        self.start = self.row.cursor().max.x;
    }

    fn end_row(&mut self) {
        self.next_cell();
        let rect = self.row.min_rect();
        let index = self.now.rows.len();
        self.now.rows.push(rect.height().ceil());
        self.outer.advance_cursor_after_rect(rect);
        if self.striped && index % 2 == 1 {
            // Under what this row drew is where the next row's shapes begin, so shade ahead.
            let color = self.outer.visuals().faint_bg_color;
            let room = self.outer.max_rect();
            let height = self.last.rows.get(index + 1).copied().unwrap_or(0.0);
            let top = self.outer.cursor().min.y;
            if height > 0.0 {
                let width = self.last.columns.iter().sum::<f32>() + self.gap * self.last.columns.len().saturating_sub(1) as f32;
                let band = Rect::from_min_max(pos2(room.max.x - width, top), pos2(room.max.x, top + height));
                self.outer.painter().rect_filled(band.expand(2.0), 2.0, color);
            }
        }
        let height = self.last.rows.get(index + 1).copied().unwrap_or(0.0).max(self.min_row);
        self.row = open_row(self.outer, height);
        self.col = 0;
        self.start = self.row.cursor().max.x;
    }
}

impl Cells<'_> {
    /// Go to the next row.
    pub fn end_row(&mut self) {
        match self {
            Cells::Grid(ui) => ui.end_row(),
            Cells::Mirrored(m) => m.end_row(),
        }
    }
}

impl Deref for Cells<'_> {
    type Target = Ui;

    fn deref(&self) -> &Ui {
        match self {
            Cells::Grid(ui) => ui,
            Cells::Mirrored(m) => &m.row,
        }
    }
}

impl DerefMut for Cells<'_> {
    fn deref_mut(&mut self) -> &mut Ui {
        match self {
            Cells::Grid(ui) => ui,
            Cells::Mirrored(m) => {
                m.next_cell();
                &mut m.row
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::{Lang, lang_from_tag, set_current};

    /// Three frames of a two-column form, run in `lang`; the last frame's rectangles.
    fn form(lang: Lang) -> Vec<(Rect, Rect)> {
        set_current(lang);
        let ctx = egui::Context::default();
        let mut cells = Vec::new();
        for _ in 0..3 {
            cells.clear();
            sync(&ctx);
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                inside(|ui: &mut Ui| {
                    Grid::new("form").num_columns(2).show(ui, |ui| {
                        for label in ["A", "A longer label"] {
                            let l = ui.label(label);
                            let f = ui.button("Field");
                            ui.end_row();
                            cells.push((l.rect, f.rect));
                        }
                    });
                })(ui);
            });
            out.textures_delta.clear();
        }
        set_current(Lang::EN);
        cells
    }

    /// A form reads from the side reading starts from: the label, then its field, in columns.
    #[test]
    fn a_form_starts_at_the_right_in_a_mirrored_interface() {
        let ltr = form(Lang::EN);
        assert!(ltr.iter().all(|(l, f)| l.max.x < f.min.x), "{ltr:?}");
        let rtl = form(lang_from_tag("ar").unwrap());
        assert!(rtl.iter().all(|(l, f)| l.min.x > f.max.x), "{rtl:?}");
        assert!((rtl[0].0.max.x - rtl[1].0.max.x).abs() < 1.0, "labels share the right edge: {rtl:?}");
        assert!((rtl[0].1.max.x - rtl[1].1.max.x).abs() < 1.0, "fields share theirs: {rtl:?}");
        assert!(rtl[0].0.max.y <= rtl[1].0.min.y + 1.0, "one row under the other: {rtl:?}");
    }

    #[test]
    fn painted_parts_change_sides() {
        set_current(lang_from_tag("he").unwrap());
        let whole = Rect::from_min_max(pos2(10.0, 0.0), pos2(110.0, 20.0));
        let icon = Rect::from_min_max(pos2(12.0, 2.0), pos2(28.0, 18.0));
        assert_eq!(flip(whole, icon), Rect::from_min_max(pos2(92.0, 2.0), pos2(108.0, 18.0)));
        assert_eq!(flip_pos(whole, pos2(30.0, 5.0)), pos2(90.0, 5.0));
        assert_eq!(anchor(Align2::LEFT_CENTER), Align2::RIGHT_CENTER);
        assert_eq!(arrows("Find →"), "Find ←");
        set_current(Lang::EN);
        assert_eq!(flip(whole, icon), icon);
        assert_eq!(arrows("Find →"), "Find →");
    }
}
