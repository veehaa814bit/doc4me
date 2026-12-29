//! The rest of Word's table mouse (resizing is `table_resize`): selection areas just above a
//! column, left of a row and along a cell's left edge inside it select the column, row or cell,
//! and a drag from one selects every one up to the pointer; insert buttons left of a row border
//! and above a column border add a row or column there; the move handle just past the table's
//! top-left corner selects the table or, dragged, moves it (the table then floats where it's
//! dropped, the text wrapping around it, as in Word); a double-click on a column border fits the
//! column left of it to its contents. The app sends each click or finished drag here in page
//! points, so each is one command (one undo step when it changes the document).

use doc4me_doc::para::Anchor;
use doc4me_doc::props::TableFloat;
use doc4me_doc::{Document, Path, Pos, StoryRef, Table};
use doc4me_geom::{Point, Rect};
use doc4me_layout::{DocLayout, Placed};
use serde_json::Value;

use super::table_resize::{self, CellBox, Edge, REACH, ResizeTarget, clean_reach, span};
use super::{sel_result, table};
use crate::{CmdError, CmdResult, CommandSpec, Selection, Session, p};

/// The column selection area: from this far above a table's top border (points) to this far
/// below it.
const COLUMN_ABOVE: f32 = 6.0;
const COLUMN_BELOW: f32 = 1.5;
/// How far left of a table (points) the row selection area and the row insert buttons reach.
const ROW_LEFT: f32 = 24.0;
/// The cell selection area's width inside a cell's left edge (points), at the least; it starts
/// past the column border's resize reach.
const CELL_EDGE: f32 = 5.5;
/// The insert buttons answer this near a border (points), and above the table this far out.
pub(crate) const INSERT_REACH: f32 = 3.5;
const INSERT_OUT: f32 = 14.0;
/// An insert button's centre sits this far out from the table's edge (points).
const BUTTON_OUT: f32 = 8.0;
/// The move handle's side and its gap from the table's top-left corner (points).
const HANDLE: f32 = 8.0;
const HANDLE_GAP: f32 = 2.0;
/// The farthest a drag moves a table (points; Word's 22 inches).
const MAX_MOVE: f32 = 1584.0;

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("table.selectAt", "Select Table Cells by Clicking", "Table Layout › Table › Select", select_at)
            .params(
                r#"{"page": n, "x": pt, "y": pt, "toX"?: pt, "toY"?: pt, "add"?: bool, "reach"?: pt, "extend"?: bool, "anchorRow"?: n} (a click in page points, 0-based page, on a selection area of a table in the caret's story: just above a column selects the column, left of a row the row, along a cell's left edge inside it the cell, the move handle past the top-left corner (top-right in a right-to-left table) the table; the page margin beside a table (its leading side) is a row area too, and `extend` (Shift+click) on one takes the rows from the selected ones' anchor, or from row `anchorRow` (0-based) when given; with toX/toY (a drag) every column, row or cell from there to that point; with `add` (Cmd/Ctrl) a column joins the columns already selected, side by side or not, or leaves them if it was one. `reach` (default 3) is the column borders' resize reach, which the cell areas keep clear of.)"#,
            )
            .pure(),
        CommandSpec::new("table.insertAt", "Insert Row or Column by Clicking", "Table Layout › Rows & Columns", insert_at).params(
            r#"{"page": n, "x": pt, "y": pt, "reach"?: pt} (a click on a table's insert button: left of a row border adds a row there, above a column border a column; the new row or column is selected, as in Word)"#,
        ),
        CommandSpec::new("table.moveDrag", "Move Table by Dragging", "Table Layout › Table", move_drag).params(
            r#"{"page": n, "x": pt, "y": pt, "toX": pt, "toY": pt, "reach"?: pt} (a drag from the move handle past a table's top-left corner (top-right in a right-to-left table): the table floats where it's dropped, the text wrapping around it; tables in the main text only)"#,
        ),
        CommandSpec::new("table.fitColumn", "AutoFit Column by Double-Clicking", "Table Layout › Cell Size", fit_column).params(
            r#"{"page": n, "x": pt, "y": pt, "reach"?: pt} (a double-click on a column border: the column left of it fits its contents and the columns right of it keep their widths, moving with the border, so the table narrows or widens (up to the right margin), as in Word)"#,
        ),
    ]
}

/// What the pointer is over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spot {
    /// The move handle.
    Handle,
    /// The insert button of horizontal border `n` (0 = the table's top, `n` = the bottom of row
    /// `n - 1`).
    InsertRow(usize),
    /// The insert button of grid line `n` (0 = the table's left edge).
    InsertColumn(usize),
    /// The selection area above grid column `n`.
    Column(usize),
    /// The selection area left of row `n`.
    Row(usize),
    /// The selection area along cell (`row`, `cell`)'s left edge.
    Cell(usize, usize),
}

/// A spot and the table's drawn geometry on the page (`geom.edge` means nothing here).
#[derive(Clone, Debug, PartialEq)]
pub struct Target {
    pub spot: Spot,
    pub geom: ResizeTarget,
}

/// An insert button: its centre and the border it inserts at, end to end (page points).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InsertMark {
    pub center: (f32, f32),
    pub from: (f32, f32),
    pub to: (f32, f32),
}

/// The move handle's square (page points), just past the table's top-left corner.
/// (Its top-right corner when the table runs right to left.)
pub fn handle(geom: &ResizeTarget) -> Rect {
    let x = if geom.rtl { geom.right() + HANDLE_GAP } else { geom.left() - HANDLE_GAP - HANDLE };
    Rect::new(x, geom.top() - HANDLE_GAP - HANDLE, HANDLE, HANDLE)
}

/// Whether the table's first row is on this page (its move handle is there).
fn starts_here(geom: &ResizeTarget) -> bool {
    geom.rows.first().is_some_and(|r| r.row == 0)
}

/// The grid column at page x `x` (the first or the last beyond the table); a right-to-left
/// table's count from the right.
fn column_at(geom: &ResizeTarget, x: f32) -> usize {
    let n = geom.cols.len().saturating_sub(1);
    let drawn = geom.cols.iter().skip(1).take_while(|cx| **cx <= x).count().min(n.saturating_sub(1));
    if geom.rtl { n.saturating_sub(1).saturating_sub(drawn) } else { drawn }
}

/// The drawn row at page y `y` (the first or the last beyond the table).
fn row_at(geom: &ResizeTarget, y: f32) -> usize {
    geom.rows.iter().find(|r| y < r.bottom).or(geom.rows.last()).map_or(0, |r| r.row)
}

/// The areas of one table, in the order they win where they overlap: the handle, the insert buttons and column
/// areas above the table, the insert buttons and row areas left of it, the selection bar beside it, then the cells'
/// left edges. `cells` are its cell boxes on the page. Areas keep clear of the row and column borders only as far
/// as `reach` asks; a border wins over any of them (`target_at`).
fn table_spots(l: &DocLayout, doc: &Document, page: usize, geom: &ResizeTarget, cells: &[&CellBox], reach: f32) -> Vec<(Rect, Spot)> {
    let mut out = Vec::new();
    let (left, top) = (geom.left(), geom.top());
    if starts_here(geom) {
        let h = handle(geom);
        out.push((span(h.x - reach / 2.0, h.y - reach / 2.0, h.right() + reach / 2.0, h.bottom() + reach / 2.0), Spot::Handle));
    }
    // Above the table: the insert buttons over its column borders, and the column areas.
    for (i, cx) in geom.cols.iter().copied().enumerate() {
        if geom.rows.iter().any(|r| r.edges.contains(&i)) {
            out.push((span(cx - INSERT_REACH, top - INSERT_OUT, cx + INSERT_REACH, top), Spot::InsertColumn(geom.grid_line(i))));
        }
    }
    let n = geom.cols.len().saturating_sub(1);
    for d in 0..n {
        let (Some(x0), Some(x1)) = (geom.cols.get(d), geom.cols.get(d + 1)) else { continue };
        let g = if geom.rtl { n.saturating_sub(1).saturating_sub(d) } else { d };
        out.push((span(*x0, top - COLUMN_ABOVE, *x1, top + COLUMN_BELOW), Spot::Column(g)));
    }
    // Left of the table: the insert buttons beside its row borders, and the row areas.
    let beside = left - 0.01;
    let mut seen: Vec<usize> = Vec::new();
    for (line, y) in geom.rows.iter().flat_map(|r| [(r.row, r.top), (r.row.saturating_add(1), r.bottom)]) {
        if !seen.contains(&line) {
            seen.push(line);
            out.push((span(left - ROW_LEFT, y - INSERT_REACH, beside, y + INSERT_REACH), Spot::InsertRow(line)));
        }
    }
    for r in &geom.rows {
        out.push((span(left - ROW_LEFT, r.top, beside, r.bottom), Spot::Row(r.row)));
    }
    // The page margin beside the table is the selection bar: a row's area too.
    for r in &geom.rows {
        if let Some((x0, x1)) = row_bar(l, doc, page, geom, r) {
            out.push((span(x0, r.top, x1, r.bottom), Spot::Row(r.row)));
        }
    }
    // Inside a cell, along its left edge.
    let edge = CELL_EDGE.max(reach + 2.5);
    for b in cells {
        out.push((span(b.rect.x, b.rect.y, b.rect.x + edge, b.rect.bottom()), Spot::Cell(b.row, b.cell)));
    }
    out
}

/// A selection area, insert button or move handle and the page rectangle it answers in.
#[derive(Clone, Debug, PartialEq)]
pub struct SpotArea {
    /// Where the spot answers (page points).
    pub area: Rect,
    /// The spot and its table's drawn geometry.
    pub target: Target,
}

impl SpotArea {
    /// Whether page point (`x`, `y`) is in the area.
    pub fn holds(&self, x: f32, y: f32) -> bool {
        x >= self.area.x && x <= self.area.right() && y >= self.area.y && y <= self.area.bottom()
    }
}

/// Every spot of the tables of `story` on `page`, nested tables included, each table's in the order they win.
/// `reach` is the column borders' resize reach. The one rule [`target_at`] answers from, so the app can declare a
/// part per area.
pub fn spots(l: &DocLayout, doc: &Document, story: StoryRef, page: usize, reach: f32) -> Vec<SpotArea> {
    let reach = clean_reach(reach);
    let boxes = table_resize::cell_boxes(l, page);
    let mut out = Vec::new();
    for geom in table_resize::tables_on(l, doc, page).into_iter().filter(|g| g.story == story) {
        let cells: Vec<&CellBox> = boxes.iter().filter(|b| b.story == geom.story && b.table == geom.table).collect();
        for (area, spot) in table_spots(l, doc, page, &geom, &cells, reach) {
            out.push(SpotArea { area, target: Target { spot, geom: geom.clone() } });
        }
    }
    out
}

/// The x range of the selection bar beside table row `row`: the page margin
/// on the table's leading side (left, or right for a right-to-left table). Only a non-floating
/// table of the main text has one, and only where it is what stands beside that margin: no line
/// of the text (another column, text wrapped round the table) lies between the two at that
/// height. A nested table's rows are the outermost table's.
fn row_bar(l: &DocLayout, doc: &Document, page: usize, geom: &ResizeTarget, row: &table_resize::DrawnRow) -> Option<(f32, f32)> {
    let p = l.pages.get(page)?;
    if geom.story != StoryRef::Body || geom.table.0.len() != 1 {
        return None;
    }
    let t = doc.table(geom.story, &geom.table)?;
    if t.props.float.is_some() {
        return None;
    }
    let rtl = t.props.bidi_visual;
    let blocked = doc4me_layout::hit::page_lines(p, StoryRef::Body).iter().any(|ln| {
        ln.path.0.len() <= 1
            && ln.top < row.bottom - 0.5
            && ln.bottom > row.top + 0.5
            && if rtl { ln.right > geom.right() } else { ln.left < geom.left() }
    });
    if blocked {
        return None;
    }
    Some(if rtl { (geom.right().max(p.body.right()), p.w) } else { (0.0, geom.left().min(p.body.x)) })
}

/// The spot under page point (`x`, `y`) of a table in `story`, of nested tables the innermost's.
/// None on a column or row border or the resize handle: those resize (`table_resize`). `reach`
/// is their resize reach (points).
pub fn target_at(l: &DocLayout, doc: &Document, story: StoryRef, page: usize, x: f32, y: f32, reach: f32) -> Option<Target> {
    if !x.is_finite() || !y.is_finite() {
        return None;
    }
    let reach = clean_reach(reach);
    if table_resize::resize_target(l, doc, page, x, y, reach).is_some() {
        return None;
    }
    // Within a table the first area holding the point wins; of nested tables the innermost.
    let mut best: Option<SpotArea> = None;
    for s in spots(l, doc, story, page, reach) {
        if s.holds(x, y) && best.as_ref().is_none_or(|b| s.target.geom.table.0.len() > b.target.geom.table.0.len()) {
            best = Some(s);
        }
    }
    best.map(|s| s.target)
}

/// The table whose move handle shows with the pointer at (`x`, `y`): the innermost table of
/// `story` starting on this page that the pointer is over, or on its way to the handle.
pub fn handle_table(l: &DocLayout, doc: &Document, story: StoryRef, page: usize, x: f32, y: f32, reach: f32) -> Option<ResizeTarget> {
    if !x.is_finite() || !y.is_finite() {
        return None;
    }
    let pad = clean_reach(reach) / 2.0;
    table_resize::tables_on(l, doc, page)
        .into_iter()
        .filter(|g| {
            let h = handle(g);
            let (x0, x1) = if g.rtl { (g.left(), h.right() + pad) } else { (h.x - pad, g.right()) };
            g.story == story && starts_here(g) && x >= x0 && x <= x1 && y >= h.y - pad && y <= g.bottom()
        })
        .max_by_key(|g| g.table.0.len())
}

/// The move and resize handles of `table` on `page`, as they show while the caret is in it,
/// wherever the pointer is: the move handle where the table starts, the resize handle where it
/// ends.
pub fn caret_handles(l: &DocLayout, doc: &Document, story: StoryRef, table: &Path, page: usize) -> (Option<Rect>, Option<Rect>) {
    let Some(last_row) = doc.table(story, table).and_then(|t| t.rows.len().checked_sub(1)) else { return (None, None) };
    let shows = |page: usize, row: usize| {
        l.pages.get(page).is_some_and(|p| {
            p.items.iter().any(|it| matches!(it, Placed::Cell { table: t, story: st, row: r, .. } if *st == story && t == table && *r == row))
        })
    };
    // A repeated header row and a row that runs on are drawn on several pages in a row: the
    // table starts on the first of them and ends on the last.
    let starts = shows(page, 0) && !page.checked_sub(1).is_some_and(|before| shows(before, 0));
    let ends = shows(page, last_row) && !shows(page.saturating_add(1), last_row);
    if !starts && !ends {
        return (None, None);
    }
    let Some(g) = table_resize::tables_on(l, doc, page).into_iter().find(|g| g.story == story && g.table == *table) else { return (None, None) };
    (starts.then(|| handle(&g)), ends.then(|| g.handle()))
}

/// The insert button a target is, if it's one.
pub fn insert_mark(t: &Target) -> Option<InsertMark> {
    let g = &t.geom;
    match t.spot {
        Spot::InsertRow(line) => {
            // The bottom of the row above the border, or the top of the first row.
            let y = g.rows.iter().find(|r| r.row + 1 == line).map(|r| r.bottom).or_else(|| g.rows.iter().find(|r| r.row == line).map(|r| r.top))?;
            Some(InsertMark { center: (g.left() - BUTTON_OUT, y), from: (g.left(), y), to: (g.right(), y) })
        }
        Spot::InsertColumn(line) => {
            let x = g.cols.get(g.grid_line(line)).copied()?;
            Some(InsertMark { center: (x, g.top() - BUTTON_OUT), from: (x, g.top()), to: (x, g.bottom()) })
        }
        _ => None,
    }
}

/// Whether dragging the move handle moves the table: tables in the main text, not nested ones.
pub fn movable(geom: &ResizeTarget) -> bool {
    geom.story == StoryRef::Body && geom.table.0.len() == 1
}

/// Where a move-handle drag by (`dx`, `dy`) puts the table's top-left corner on `page`: on the
/// page, its part there above the bottom margin.
pub fn moved_to(l: &DocLayout, page: usize, geom: &ResizeTarget, dx: f32, dy: f32) -> (f32, f32) {
    let clean = |d: f32| if d.is_finite() { d.clamp(-MAX_MOVE, MAX_MOVE) } else { 0.0 };
    let (w, h) = (geom.right() - geom.left(), geom.bottom() - geom.top());
    let (page_w, body_bottom) = l.pages.get(page).map_or((0.0, 0.0), |pg| (pg.w, pg.body.bottom()));
    let x = (geom.left() + clean(dx)).clamp(0.0, (page_w - w).max(0.0));
    let y = (geom.top() + clean(dy)).clamp(0.0, (body_bottom - h).max(0.0));
    (x, y)
}

/// Cells whose drawn grid span intersects a row/column rectangle (inclusive grid indices).
fn cells_in(t: &Table, rows: (usize, usize), cols: (usize, usize)) -> std::collections::BTreeSet<(usize, usize)> {
    let (r0, r1) = (rows.0.min(rows.1).min(t.rows.len().saturating_sub(1)), rows.0.max(rows.1).min(t.rows.len().saturating_sub(1)));
    let (c0, c1) = (cols.0.min(cols.1).min(t.cols().saturating_sub(1)), cols.0.max(cols.1).min(t.cols().saturating_sub(1)));
    t.rows
        .iter()
        .enumerate()
        .take(r1.saturating_add(1))
        .skip(r0)
        .flat_map(|(r, row)| {
            row.cells.iter().enumerate().filter_map(move |(c, cell)| {
                let left = t.grid_col(r, c);
                let right = left.saturating_add(cell.span());
                (left <= c1 && right > c0).then_some((r, c))
            })
        })
        .collect()
}

fn select_grid(s: &mut Session, story: StoryRef, tp: &Path, rows: (usize, usize), cols: (usize, usize), whole: bool) -> CmdResult {
    let t = s.doc.table(story, tp).ok_or_else(|| CmdError::Failed("there's no table there".into()))?;
    let cells = cells_in(t, rows, cols);
    table::set_cell_selection(s, tp, cells, whole)
}

/// Cmd/Ctrl on a column area toggles that whole grid-column span in the selected columns.
fn add_columns(s: &mut Session, story: StoryRef, tp: &Path, span: (usize, usize), last_row: usize) -> CmdResult {
    let t = s.doc.table(story, tp).cloned().ok_or_else(|| CmdError::Failed("there's no table there".into()))?;
    let current = s.selected_table_cells().filter(|sel| sel.story == story && sel.table == *tp).map(|sel| sel.cells.clone());
    let mut picked = std::collections::BTreeSet::new();
    if let Some(current) = current {
        for g in 0..t.cols() {
            let every_row = (0..=last_row).all(|r| {
                t.rows.get(r).is_some_and(|row| {
                    row.cells
                        .iter()
                        .enumerate()
                        .any(|(c, cell)| current.contains(&(r, c)) && t.grid_col(r, c) <= g && t.grid_col(r, c).saturating_add(cell.span()) > g)
                })
            });
            if every_row {
                picked.insert(g);
            }
        }
    }
    let span_cols: Vec<usize> = (span.0..=span.1).collect();
    if !picked.is_empty() && span_cols.iter().all(|g| picked.contains(g)) {
        for g in &span_cols {
            picked.remove(g);
        }
        if picked.is_empty() {
            picked.extend(span_cols);
        }
    } else {
        picked.extend(span_cols);
    }
    if picked.is_empty() {
        return Err(CmdError::Failed("there are no columns to select".into()));
    }
    let mut cells = std::collections::BTreeSet::new();
    for (r, row) in t.rows.iter().enumerate() {
        for (c, cell) in row.cells.iter().enumerate() {
            let left = t.grid_col(r, c);
            let right = left.saturating_add(cell.span());
            if picked.iter().any(|g| left <= *g && right > *g) {
                cells.insert((r, c));
            }
        }
    }
    table::set_cell_selection(s, tp, cells, false)
}

/// What a selection from `a` to `b` shades, as in Word: its text, but every cell of a table row
/// that it takes from start to end, an empty cell too, on every page the row is on. In a table that
/// both ends are in it is the text (whole cells there are [`Session::selected_table_cells`]).
pub fn selection_rects(l: &DocLayout, doc: &Document, a: &Pos, b: &Pos, page_hint: usize) -> Vec<(usize, Rect)> {
    let text = l.selection_rects(doc, a, b, page_hint);
    let (a, b) = if a <= b { (a, b) } else { (b, a) };
    if a.story != b.story {
        return text;
    }
    // A selection confined to paragraphs in one block list cannot take a whole row.
    // This includes text inside a cell, but a nested table between the ends still
    // needs the cell pass. Avoid walking every page for a local selection.
    if a.path.parent() == b.path.parent()
        && let Some(blocks) = doc.container(a.story, &a.path)
        && let Some(span) = blocks.get(a.path.last()..=b.path.last())
        && span.iter().all(|block| block.as_para().is_some())
    {
        return text;
    }
    let mut seen = std::collections::BTreeMap::new();
    let mut cells = Vec::new();
    for (pi, pg) in l.pages.iter().enumerate() {
        for it in &pg.items {
            // A vertically merged cell's box spans its rows as in `cell_rects`.
            if let Placed::Cell { rect, table, row, story, covered: false, .. } = it
                && *story == a.story
                && row_taken(doc, a, b, table, *row, &mut seen)
                && !outer_row_taken(doc, a, b, table, &mut seen)
            {
                cells.push((pi, *rect));
            }
        }
    }
    if cells.is_empty() {
        return text;
    }
    let mut out: Vec<(usize, Rect)> = text
        .into_iter()
        .filter(|(pi, r)| {
            let mid = Point::new(r.x + r.w / 2.0, r.y + r.h / 2.0);
            !cells.iter().any(|(cp, c)| cp == pi && c.contains(mid))
        })
        .collect();
    out.extend(cells);
    out
}

/// Whether the selection `a`..`b` (in order, one story) takes row `r` of table `tp` whole: it
/// runs from the row's start (or before it) to its end (or past it) and doesn't both start and
/// end in the table. Remembered in `seen`.
fn row_taken(doc: &Document, a: &Pos, b: &Pos, tp: &Path, r: usize, seen: &mut std::collections::BTreeMap<(Path, usize), bool>) -> bool {
    if let Some(&taken) = seen.get(&(tp.clone(), r)) {
        return taken;
    }
    let inside = |p: &Pos| p.path.0.len() > tp.0.len() && p.path.0.starts_with(&tp.0);
    let taken = if inside(a) && inside(b) {
        false
    } else {
        let mut row = tp.0.clone();
        row.push(u32::try_from(r).unwrap_or(u32::MAX));
        let (a_in, b_in) = (a.path.0.starts_with(&row), b.path.0.starts_with(&row));
        // Where the row starts and ends matters only for an end in it.
        let ends = if a_in || b_in { table::row_ends(doc, a.story, tp, r) } else { None };
        let from = if a_in { ends.as_ref().is_some_and(|(start, _)| start == a) } else { a.path.0 < row };
        let to = if b_in { ends.as_ref().is_some_and(|(_, end)| end == b) } else { b.path.0 > row };
        from && to
    };
    seen.insert((tp.clone(), r), taken);
    taken
}

/// Whether a row of a table that table `tp` is nested in is taken whole (it shades instead).
fn outer_row_taken(doc: &Document, a: &Pos, b: &Pos, tp: &Path, seen: &mut std::collections::BTreeMap<(Path, usize), bool>) -> bool {
    let mut p = tp.clone();
    while let Some((outer, r, _)) = p.cell() {
        if row_taken(doc, a, b, &outer, r, seen) {
            return true;
        }
        p = outer;
    }
    false
}

/// The click: `page`, `x`, `y` and the resize reach.
fn point(v: &Value) -> Result<(usize, f32, f32, f32), CmdError> {
    let page =
        p::u64(v, "page").map(|n| usize::try_from(n).unwrap_or(usize::MAX)).ok_or_else(|| CmdError::Params("`page` (number) is required".into()))?;
    Ok((page, p::req_f32(v, "x")?, p::req_f32(v, "y")?, p::f32(v, "reach").unwrap_or(REACH)))
}

fn target(s: &mut Session, page: usize, x: f32, y: f32, reach: f32) -> Result<Target, CmdError> {
    let l = s.layout();
    if l.pages.get(page).is_none() {
        return Err(CmdError::Params(format!("no page {page}")));
    }
    target_at(&l, &s.doc, s.sel.focus.story, page, x, y, reach)
        .ok_or_else(|| CmdError::Failed("there's no table selection area or button there".into()))
}

fn select_at(s: &mut Session, v: &Value) -> CmdResult {
    let (page, x, y, reach) = point(v)?;
    let Target { spot, geom } = target(s, page, x, y, reach)?;
    let to = p::f32(v, "toX").zip(p::f32(v, "toY"));
    let story = geom.story;
    let t = s.doc.table(story, &geom.table).ok_or_else(|| CmdError::Failed("there's no table there".into()))?;
    let (last_row, last_col) = (t.rows.len().saturating_sub(1), t.cols().saturating_sub(1));
    if let (Spot::Column(g), true) = (spot, p::bool(v, "add").unwrap_or(false)) {
        let g1 = to.map_or(g, |(tx, _)| column_at(&geom, tx));
        return add_columns(s, story, &geom.table, (g.min(g1), g.max(g1)), last_row);
    }
    let (rows, cols, whole) = match spot {
        Spot::Column(g) => ((0, last_row), (g, to.map_or(g, |(tx, _)| column_at(&geom, tx))), false),
        Spot::Row(r) => {
            let r2 = to.map_or(r, |(_, ty)| row_at(&geom, ty));
            let anchor = match p::u64(v, "anchorRow") {
                Some(a) if p::bool(v, "extend") == Some(true) => usize::try_from(a).unwrap_or(usize::MAX).min(last_row),
                None if p::bool(v, "extend") == Some(true) => anchor_row(s, &geom.table, r),
                _ => r,
            };
            ((anchor, r2), (0, last_col), false)
        }
        Spot::Cell(r, c) => {
            let g0 = t.grid_col(r, c);
            let g1 = g0.saturating_add(t.rows.get(r).and_then(|row| row.cells.get(c)).map_or(1, doc4me_doc::Cell::span)).saturating_sub(1);
            match to {
                Some((tx, ty)) => {
                    let g = column_at(&geom, tx);
                    ((r, row_at(&geom, ty)), (g0.min(g), g1.max(g)), false)
                }
                None => ((r, r), (g0, g1), false),
            }
        }
        Spot::Handle => ((0, last_row), (0, last_col), true),
        Spot::InsertRow(_) | Spot::InsertColumn(_) => return Err(CmdError::Failed("there's an insert button there, not a selection area".into())),
    };
    select_grid(s, story, &geom.table, rows, cols, whole)
}

/// The row a Shift+click on row `clicked` of table `tp` extends from: the end of the selected
/// rows farther from it, or the caret's row; the clicked row itself when nothing of the table is
/// selected. The app reads it at the press and sends it as `anchorRow` while the button is held.
pub fn anchor_row(s: &Session, tp: &Path, clicked: usize) -> usize {
    if let Some(sel) = s.selected_table_cells().filter(|sel| &sel.table == tp) {
        let first = sel.cells.iter().map(|(r, _)| *r).min().unwrap_or(clicked);
        let last = sel.cells.iter().map(|(r, _)| *r).max().unwrap_or(clicked);
        return if clicked >= first { first } else { last };
    }
    match s.sel.anchor.path.cell() {
        Some((t, row, _)) if &t == tp => row,
        _ => clicked,
    }
}

fn beside_line(t: &Table, line: usize) -> Option<(usize, usize, bool)> {
    t.rows.iter().enumerate().find_map(|(r, row)| {
        let mut g = 0usize;
        for (c, cell) in row.cells.iter().enumerate() {
            if g == line {
                return Some((r, c, false));
            }
            g = g.saturating_add(cell.span());
            if g == line && c + 1 == row.cells.len() {
                return Some((r, c, true));
            }
        }
        None
    })
}

fn insert_at(s: &mut Session, v: &Value) -> CmdResult {
    let (page, x, y, reach) = point(v)?;
    let Target { spot, geom } = target(s, page, x, y, reach)?;
    let story = geom.story;
    let (r, c, after, rows, line) = match spot {
        Spot::InsertRow(line) => match line.checked_sub(1) {
            Some(above) => (above, 0, true, true, line),
            None => (0, 0, false, true, line),
        },
        Spot::InsertColumn(line) => {
            let t = s.doc.table(story, &geom.table).ok_or_else(|| CmdError::Failed("there's no table there".into()))?;
            let (r, c, after) = beside_line(t, line).ok_or_else(|| CmdError::Failed("there's no column border there".into()))?;
            (r, c, after, false, line)
        }
        _ => return Err(CmdError::Failed("there's a selection area there, not an insert button".into())),
    };
    let size = |s: &Session| s.doc.table(story, &geom.table).map(|t| (t.rows.len(), t.cols()));
    let before = size(s);
    let mut path = geom.table.0.clone();
    path.extend([r as u32, c as u32, 0]);
    s.column = None;
    s.table_selection = None;
    s.sel = Selection::caret(Pos { story, path: Path(path), off: 0 });
    if rows {
        table::row(s, after)?;
    } else {
        table::col(s, after)?;
    }
    if size(s) == before {
        return Err(CmdError::Failed("the table can't take another row or column".into()));
    }
    let (sel_rows, sel_cols) = if rows { ((line, line), (0, usize::MAX)) } else { ((0, usize::MAX), (line, line)) };
    select_grid(s, story, &geom.table, sel_rows, sel_cols, false)
}

pub(crate) fn corner(l: &DocLayout, story: StoryRef, table: &Path) -> Option<(usize, f32, f32)> {
    l.pages.iter().enumerate().find_map(|(pi, pg)| {
        let cells = pg.items.iter().filter_map(|it| match it {
            Placed::Cell { rect, table: t, story: st, .. } if *st == story && t == table => Some(*rect),
            _ => None,
        });
        cells.fold(None, |acc: Option<(f32, f32)>, r| Some(acc.map_or((r.x, r.y), |(x, y)| (x.min(r.x), y.min(r.y))))).map(|(x, y)| (pi, x, y))
    })
}

fn move_drag(s: &mut Session, v: &Value) -> CmdResult {
    let (page, x, y, reach) = point(v)?;
    let (to_x, to_y) = (p::req_f32(v, "toX")?, p::req_f32(v, "toY")?);
    let Target { spot, geom } = target(s, page, x, y, reach)?;
    if spot != Spot::Handle {
        return Err(CmdError::Failed("there's no table move handle there".into()));
    }
    if !movable(&geom) {
        return Err(CmdError::Failed("only a table in the main text can be moved".into()));
    }
    let (gx, gy) = moved_to(&s.layout(), page, &geom, to_x - x, to_y - y);
    if (gx - geom.left()).abs() < 0.01 && (gy - geom.top()).abs() < 0.01 {
        return sel_result(s);
    }
    let t = s.doc.table_mut(geom.story, &geom.table)?;
    let mut f = t.props.float.unwrap_or(TableFloat {
        h_rel: Anchor::Column,
        v_rel: Anchor::Paragraph,
        dist: [9.0, 0.0, 9.0, 0.0],
        overlap: true,
        ..Default::default()
    });
    f.h_align = None;
    f.v_align = None;
    t.props.float = Some(f);
    table_resize::touch(s, &geom)?;
    if let Some((p0, x0, y0)) = corner(&s.layout(), geom.story, &geom.table)
        && p0 == page
    {
        let fix = |v: f32| if v.is_finite() { v.clamp(-MAX_MOVE, MAX_MOVE) } else { 0.0 };
        let t = s.doc.table_mut(geom.story, &geom.table)?;
        if let Some(f) = t.props.float.as_mut() {
            f.x = fix(f.x + gx - x0);
            f.y = fix(f.y + gy - y0);
        }
        table_resize::touch(s, &geom)?;
    }
    sel_result(s)
}

fn fit_column(s: &mut Session, v: &Value) -> CmdResult {
    let (page, x, y, reach) = point(v)?;
    let l = s.layout();
    let Some((target, line)) = table_resize::resize_target(&l, &s.doc, page, x, y, reach).and_then(|t| match t.edge {
        Edge::Column(line) => Some((t, line)),
        _ => None,
    }) else {
        return Err(CmdError::Failed("there's no column border there".into()));
    };
    let t = s.doc.table(target.story, &target.table).ok_or_else(|| CmdError::Failed("there's no table there".into()))?;
    // The column before the border, from the table's start (a right-to-left table's right).
    let g = target.grid_line(line).checked_sub(1).ok_or_else(|| CmdError::Failed("there's no column before that border".into()))?;
    let (narrowest, widest) =
        doc4me_layout::measure_table_columns(&s.doc, t).get(g).copied().ok_or_else(|| CmdError::Failed("there's no such column".into()))?;
    let drawn = target.widths();
    let current = drawn.get(if target.rtl { drawn.len().saturating_sub(1).saturating_sub(g) } else { g }).copied().unwrap_or(0.0);
    // As in Word, the columns after it keep their widths and move with the border, so the table
    // narrows or widens: up to the end margin (a nested table's cell's), never below the
    // column's narrowest content.
    let room = current + room_after(&l, &s.doc, page, &target).max(0.0);
    let want = widest.min(room.max(narrowest));
    let dx = if target.rtl { current - want } else { want - current };
    if let Some(w) = target.plan(dx, 0.0, true).widths {
        let t = s.doc.table_mut(target.story, &target.table)?;
        // A table placed at an offset keeps its start edge, as with a border drag.
        let keep_start = table_resize::placed_at_offset(t);
        table_resize::set_widths(t, w);
        table_resize::touch(s, &target)?;
        if keep_start {
            table_resize::keep_start_edge(s, page, &target)?;
        }
    }
    sel_result(s)
}

/// How much room (points) there is past the end of table `target` on page `page`: up to the
/// right margin, or a right-to-left table's left one, or for a table nested in a cell that
/// cell's text.
fn room_after(l: &DocLayout, doc: &Document, page: usize, target: &ResizeTarget) -> f32 {
    let room = |margin: f32| if target.rtl { target.left() - margin } else { margin - target.right() };
    let Some(pg) = l.pages.get(page) else { return 0.0 };
    let margin = if target.rtl { pg.body.x } else { pg.body.right() };
    let Some((outer, row, cell)) = target.table.cell() else { return room(margin) };
    let Some(t) = doc.table(target.story, &outer) else { return room(margin) };
    let boxes = table_resize::cell_boxes(l, page);
    let Some(b) = boxes.iter().find(|b| b.story == target.story && b.table == outer && b.row == row && b.cell == cell) else {
        return room(margin);
    };
    let style = t.props.style.as_deref().and_then(|id| doc.styles.table_style(id));
    let whole = t.props.cell_margins.or(style.and_then(|props| props.parts.cell_margins)).unwrap_or([0.0, 5.4, 0.0, 5.4]);
    let margins = t.rows.get(row).and_then(|r| r.cells.get(cell)).map_or(whole, |c| c.props.resolved_margins(whole));
    // A cell's margins are on the sides they name in a right-to-left table too.
    let (left, right) = (margins[1], margins[3]);
    room(if target.rtl { (b.rect.x + left).max(margin) } else { (b.rect.right() - right).min(margin) })
}

#[cfg(test)]
#[path = "../parity/table_mouse.rs"]
mod parity;
