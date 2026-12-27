//! Home › Borders on whole selected table cells: the block's edges, its inside lines, and one side
//! that a second press takes off again, also when the line comes from the table's style.
//!
//! Ported from WordCraft, `crates/engine/src/cmd/table/layout.rs` (MIT OR Apache-2.0).

use super::{CmdError, CmdResult, sel_result};
use crate::Session;
use doc4me_doc::Table;
use doc4me_doc::props::{Border, BorderStyle, Borders};

/// The sides of a cell, in the order the functions here number them.
const SIDES: [&str; 4] = ["top", "left", "bottom", "right"];

/// The first and last grid column of a cell.
fn grid_cols(t: &Table, r: usize, c: usize) -> (usize, usize) {
    let g = t.grid_col(r, c);
    let span = t.rows.get(r).and_then(|row| row.cells.get(c)).map_or(1, doc4me_doc::Cell::span);
    (g, g.saturating_add(span).saturating_sub(1))
}

/// Home › Paragraph › Borders with whole cells selected (the table, rows, columns or a block of
/// cells): the border goes on the cells as one block, as in Word, not on the paragraphs in them.
/// `all` borders every cell, `outside` the block's edges, `inside` the lines between its
/// cells, `none` clears every side, and one side toggles along that edge of the block. Other kinds
/// change nothing.
pub(crate) fn cell_block_borders(s: &mut Session, kind: &str, b: Border) -> CmdResult {
    let nil = Border { style: BorderStyle::None, width: 0.0, color: None, space: 0.0 };
    let b = Border { space: 0.0, ..b };
    if !SIDES.contains(&kind) && !matches!(kind, "all" | "none" | "outside" | "inside") {
        return sel_result(s);
    }
    let Some((story, path, selected)) = s.selected_table_cells().map(|c| (c.story, c.table.clone(), c.cells.iter().copied().collect::<Vec<_>>()))
    else {
        return Err(CmdError::Disabled("no table cells are selected".into()));
    };
    let t = s.doc.table(story, &path).ok_or_else(|| CmdError::Disabled("the selection isn't in a table".into()))?;
    // Left and right name the visible edge on the page; the model keeps a mirrored table's
    // logical start and end.
    let kind = match (kind, t.props.bidi_visual) {
        ("left", true) => "right",
        ("right", true) => "left",
        _ => kind,
    };
    let one_side = SIDES.iter().position(|k| *k == kind);
    let picked = with_merge_runs(t, selected);
    let g0 = picked.iter().map(|&(r, c)| grid_cols(t, r, c).0).min().unwrap_or(0);
    let g1 = picked.iter().map(|&(r, c)| grid_cols(t, r, c).1).max().unwrap_or(0);
    // The selected cells' grid columns, row by row from the block's first row.
    let r0 = picked.iter().map(|&(r, _)| r).min().unwrap_or(0);
    let mut spans: Vec<Vec<(usize, usize)>> = Vec::new();
    for &(r, c) in &picked {
        let i = r.saturating_sub(r0);
        if spans.len() <= i {
            spans.resize_with(i + 1, Vec::new);
        }
        if let Some(row) = spans.get_mut(i) {
            row.push(grid_cols(t, r, c));
        }
    }
    // Whether a selected cell in row `r` covers any of grid columns `a..=z`.
    let picked_in = |r: Option<usize>, (a, z): (usize, usize)| {
        r.and_then(|r| r.checked_sub(r0)).and_then(|i| spans.get(i)).is_some_and(|row| row.iter().any(|&(sa, sz)| sa <= z && sz >= a))
    };
    // Each selected cell, and which of its sides (top, left, bottom, right) are on the block's edge:
    // above and below, where no selected cell lies across that side (a row that skips the selected
    // grid columns with `w:gridBefore` leaves a gap in the block). A row's first and last cells are
    // on it too when the row skips grid columns (`w:gridBefore`, `w:gridAfter`): the layout draws
    // those as the table's outer edge.
    let cells: Vec<(usize, usize, [bool; 4])> = picked
        .iter()
        .map(|&(r, c)| {
            let (a, z) = grid_cols(t, r, c);
            let last = t.rows.get(r).map_or(0, |row| row.cells.len().saturating_sub(1));
            (r, c, [!picked_in(r.checked_sub(1), (a, z)), a <= g0 || c == 0, !picked_in(Some(r + 1), (a, z)), z >= g1 || c >= last])
        })
        .collect();
    // Whether cell (`r`, `c`) draws a line on side `i`, its own or one the table or its style gives it.
    let resolved = doc4me_layout::CellBorders::new(&s.doc, t);
    let draws = |r: usize, c: usize, i: usize| side(&resolved.of(r, c), i).is_some_and(|x| x.is_visible());
    // One side is taken off when a line already shows all along that edge, drawn by the cells
    // there or by cells beyond them that span the whole side, as the button toggles.
    let shown = one_side.is_some_and(|i| {
        cells.iter().filter(|(_, _, edge)| edge.get(i).copied().unwrap_or(false)).all(|&(r, c, _)| {
            if draws(r, c, i) {
                return true;
            }
            let across = beside(t, r, c, i, (g0, g1));
            if matches!(i, 1 | 3) {
                // The cell beside it in the row has the same height.
                return !across.is_empty() && across.into_iter().all(|(nr, nc)| draws(nr, nc, (i + 2) % 4));
            }
            // Above or below: the cells drawing the facing line must cover the side's grid
            // columns within the block, so a row that skips columns there leaves it uncovered.
            let (a, z) = grid_cols(t, r, c);
            let drawing = across.into_iter().filter(|&(nr, nc)| draws(nr, nc, (i + 2) % 4)).map(|(nr, nc)| grid_cols(t, nr, nc));
            covers(drawing.collect(), (a.max(g0), z.min(g1)))
        })
    });
    // The sides to set: (row, cell, side, border).
    let mut writes: Vec<(usize, usize, usize, Border)> = Vec::new();
    for (r, c, edge) in cells {
        for (i, on_edge) in edge.into_iter().enumerate() {
            let new = match kind {
                "all" => Some(b),
                "none" => Some(nil),
                "outside" if on_edge => Some(b),
                "inside" if !on_edge => Some(b),
                _ if one_side == Some(i) && on_edge => Some(if shown { nil } else { b }),
                _ => None,
            };
            let Some(new) = new else { continue };
            writes.push((r, c, i, new));
            // Each cell draws its own sides, so a line on the block's edge is also the facing
            // side of the cell beyond it: that gets the same border, or No Border would leave
            // the neighbour's line showing.
            if on_edge {
                writes.extend(beside(t, r, c, i, (g0, g1)).into_iter().map(|(nr, nc)| (nr, nc, (i + 2) % 4, new)));
            }
        }
    }
    let t = s.doc.table_mut(story, &path)?;
    for (r, c, i, new) in writes {
        let Some(cl) = t.rows.get_mut(r).and_then(|row| row.cells.get_mut(c)) else { continue };
        let mut cur = cl.props.borders.unwrap_or_default();
        *side_mut(&mut cur, i) = Some(new);
        cl.props.borders = Some(cur);
    }
    sel_result(s)
}

/// Whether the grid column spans `parts` (first, last) cover every column of `a..=z`.
fn covers(mut parts: Vec<(usize, usize)>, (a, z): (usize, usize)) -> bool {
    parts.sort_unstable();
    let mut next = a;
    for (pa, pz) in parts {
        if pa > next {
            break;
        }
        next = next.max(pz + 1);
    }
    next > z
}

/// `cells` with the rest of each vertically merged cell's run: the merged cell is one cell over
/// its rows, though selecting it from its first row takes in only that row.
fn with_merge_runs(t: &Table, mut cells: Vec<(usize, usize)>) -> Vec<(usize, usize)> {
    // The cell starting at grid column `g` of row `r`, when there is one.
    let at = |r: usize, g: usize| t.cell_at_grid(r, g).filter(|&c| t.grid_col(r, c) == g);
    let continues =
        |r: usize, c: usize| t.rows.get(r).and_then(|row| row.cells.get(c)).is_some_and(|x| x.props.vmerge == doc4me_doc::props::VMerge::Continue);
    let mut seen: std::collections::HashSet<(usize, usize)> = cells.iter().copied().collect();
    let mut i = 0;
    while let Some(&(r, c)) = cells.get(i) {
        i += 1;
        let g = t.grid_col(r, c);
        let below = at(r + 1, g).filter(|&nc| continues(r + 1, nc)).map(|nc| (r + 1, nc));
        let above = r.checked_sub(1).filter(|_| continues(r, c)).and_then(|pr| at(pr, g).map(|pc| (pr, pc)));
        for next in [below, above].into_iter().flatten() {
            if seen.insert(next) {
                cells.push(next);
            }
        }
    }
    cells
}

/// The cells across side `i` (top, left, bottom, right) of cell (`r`, `c`) whose facing edge lies
/// wholly on that line. Above and below, only cells within grid columns `cols` (the selected
/// block's), so a wider cell's edge beyond the block keeps its line.
fn beside(t: &Table, r: usize, c: usize, i: usize, (g0, g1): (usize, usize)) -> Vec<(usize, usize)> {
    let Some(row) = t.rows.get(r) else { return Vec::new() };
    match i {
        1 => c.checked_sub(1).map(|p| vec![(r, p)]).unwrap_or_default(),
        3 => {
            if c + 1 < row.cells.len() {
                vec![(r, c + 1)]
            } else {
                Vec::new()
            }
        }
        _ => {
            let nr = if i == 0 { r.checked_sub(1) } else { Some(r + 1) };
            let Some((nr, next)) = nr.and_then(|nr| t.rows.get(nr).map(|x| (nr, x))) else { return Vec::new() };
            let (a, z) = grid_cols(t, r, c);
            (0..next.cells.len())
                .filter(|&nc| {
                    let (na, nz) = grid_cols(t, nr, nc);
                    na <= z && nz >= a && na >= g0 && nz <= g1
                })
                .map(|nc| (nr, nc))
                .collect()
        }
    }
}

/// Side `i` of `b`: top, left, bottom, right.
fn side(b: &Borders, i: usize) -> Option<Border> {
    match i {
        0 => b.top,
        1 => b.left,
        2 => b.bottom,
        _ => b.right,
    }
}

/// Side `i` of `b` to set: top, left, bottom, right.
fn side_mut(b: &mut Borders, i: usize) -> &mut Option<Border> {
    match i {
        0 => &mut b.top,
        1 => &mut b.left,
        2 => &mut b.bottom,
        _ => &mut b.right,
    }
}
