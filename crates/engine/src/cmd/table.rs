//! Table Design and Table Layout tabs.

use doc4me_doc::props::{Align, Border, BorderStyle, Borders, HeightRule, Rgb, TextDirection, VAlign};
use doc4me_doc::{Block, Paragraph, Path, Pos, RevisionKind, StoryRef, Table, para_block};
use serde_json::{Value, json};

use super::sel_result;
use crate::{CmdError, CmdResult, CommandSpec, Selection, Session, p};

fn in_table(s: &Session) -> Option<&'static str> {
    if cell(s).is_ok() { None } else { Some("the cursor isn't in a table") }
}

pub fn specs() -> Vec<CommandSpec> {
    let t = |c: CommandSpec| c.when(in_table);
    vec![
        t(CommandSpec::new("table.insertRowAbove", "Insert Above", "Table Layout › Rows & Columns", |s, _| row(s, false))),
        t(CommandSpec::new("table.insertRowBelow", "Insert Below", "Table Layout › Rows & Columns", |s, _| row(s, true))),
        t(CommandSpec::new("table.insertColumnLeft", "Insert Left", "Table Layout › Rows & Columns", |s, _| col(s, false))),
        // Word's Insert Rows and Insert Cells dialogs.
        t(CommandSpec::new("table.insertRows", "Insert Rows", "Table Layout › Rows & Columns", insert_rows)
            .params(r#"{"count"?: 1-100 (default 1), "below"?: bool (default above)}"#)),
        t(CommandSpec::new("table.insertCells", "Insert Cells", "Table Layout › Rows & Columns", insert_cells)
            .params(r#"{"shift": "down" (the column's cells move down a row from here; the table gains a row) | "row" (a whole row above) | "column" (a whole column left)}"#)),
        t(CommandSpec::new("table.insertColumnRight", "Insert Right", "Table Layout › Rows & Columns", |s, _| col(s, true))),
        t(CommandSpec::new("table.deleteRow", "Delete Rows", "Table Layout › Rows & Columns › Delete", del_row)),
        t(CommandSpec::new("table.deleteColumn", "Delete Columns", "Table Layout › Rows & Columns › Delete", del_col)),
        t(CommandSpec::new("table.deleteTable", "Delete Table", "Table Layout › Rows & Columns › Delete", del_table)),
        t(CommandSpec::new("table.deleteCells", "Delete Cells", "Table Layout › Rows & Columns › Delete", delete_cells)),
        t(CommandSpec::new("table.merge", "Merge Cells", "Table Layout › Merge", merge)),
        t(CommandSpec::new("table.split", "Split Cells", "Table Layout › Merge", split_cells)
        .params(r#"{"columns"?: n (default 2), "rows"?: n (default 1), "mergeFirst"?: bool (default true)}"#)),
        t(CommandSpec::new("table.splitTable", "Split Table", "Table Layout › Merge", split_table)),
        t(CommandSpec::new("table.style", "Table Styles", "Table Design › Table Styles", |s, v| {
            let st = p::req_str(v, "style")?;
            let id = super::table_style::table_style_id(s, st).ok_or_else(|| CmdError::Params(format!("no table style `{st}`")))?;
            with_table(s, |t| t.props.style = Some(id.clone()))
        })
        .params(r#"{"style": string}"#)),
        t(CommandSpec::new("table.look", "Table Style Options", "Table Design › Table Style Options", |s, v| {
            let set = |k: &str, cur: bool| p::bool(v, k).unwrap_or(cur);
            with_table(s, |t| {
                let l = &mut t.props.look;
                l.header_row = set("headerRow", l.header_row);
                l.total_row = set("totalRow", l.total_row);
                l.banded_rows = set("bandedRows", l.banded_rows);
                l.first_column = set("firstColumn", l.first_column);
                l.last_column = set("lastColumn", l.last_column);
                l.banded_columns = set("bandedColumns", l.banded_columns);
            })
        })
        .params(
            r#"{"headerRow"?: bool, "totalRow"?: bool, "bandedRows"?: bool, "firstColumn"?: bool, "lastColumn"?: bool, "bandedColumns"?: bool}"#,
        )),
        t(CommandSpec::new("table.shading", "Shading", "Table Design › Table Styles", |s, v| {
            let c = p::str(v, "color").and_then(Rgb::parse);
            with_cells(s, |cl| cl.props.shading = c)
        })
        .params(r#"{"color": "RRGGBB" | null}"#)),
        t(CommandSpec::new("table.borders", "Borders", "Table Design › Borders", borders)
            .params(r#"{"kind": "all|outside|inside|insideHorizontal|insideVertical|none|top|bottom|left|right|diagDown|diagUp" (the last two: a line across each selected cell, off again when all have it), "style"?: "single|double|dotted|dashed|thick|triple|dotDash|wave|none", "width"?: pt, "color"?: "RRGGBB", "scope"?: "selection|table"} (an explicit cell selection is respected; without one the legacy default is the whole table)"#)),
        t(CommandSpec::new("table.cellAlign", "Alignment", "Table Layout › Alignment", |s, v| {
            let (h, va) = match p::str(v, "value").unwrap_or("topLeft") {
                "topLeft" => (Align::Left, VAlign::Top),
                "topCenter" => (Align::Center, VAlign::Top),
                "topRight" => (Align::Right, VAlign::Top),
                "centerLeft" => (Align::Left, VAlign::Center),
                "center" => (Align::Center, VAlign::Center),
                "centerRight" => (Align::Right, VAlign::Center),
                "bottomLeft" => (Align::Left, VAlign::Bottom),
                "bottomCenter" => (Align::Center, VAlign::Bottom),
                "bottomRight" => (Align::Right, VAlign::Bottom),
                x => return Err(CmdError::Params(format!("unknown alignment `{x}`"))),
            };
            with_cells(s, |cl| {
                cl.props.valign = Some(va);
                for b in &mut cl.blocks {
                    if let Block::Para(p) = std::sync::Arc::make_mut(b) {
                        p.props.align = Some(h);
                        p.touch();
                    }
                }
            })
        })
        .params(r#"{"value": "topLeft|topCenter|…|bottomRight"}"#)),
        t(CommandSpec::new("table.textDirection", "Text Direction", "Table Layout › Alignment", text_direction)
            .params(r#"{"value"?: "horizontal|down|up"} (default: the next direction after the caret cell's, like Word's button)"#)),
        t(CommandSpec::new("table.autofit", "AutoFit", "Table Layout › Cell Size", autofit).params(r#"{"mode": "contents|window|fixed"}"#)),
        t(CommandSpec::new("table.distributeColumns", "Distribute Columns", "Table Layout › Cell Size", distribute_columns)),
        t(CommandSpec::new("table.distributeRows", "Distribute Rows", "Table Layout › Cell Size", distribute_rows)),
        t(CommandSpec::new("table.columnWidth", "Table Column Width", "Table Layout › Cell Size", |s, v| {
            let w = p::req_f32(v, "width")?.clamp(6.0, 1584.0);
            let cells = selected_cells(s);
            with_table(s, |t| set_column_widths(t, &cells, w))
        })
        .params(
            r#"{"width": pt} (every column the selection covers, the caret cell's without one; the table's preferred width is cleared so the columns get exactly this)"#,
        )),
        t(CommandSpec::new("table.rowHeight", "Table Row Height", "Table Layout › Cell Size", |s, v| {
            let h = p::req_f32(v, "height")?.clamp(1.0, 1584.0);
            let rule = match p::str(v, "rule") {
                None | Some("atLeast") => HeightRule::AtLeast,
                Some("exact") => HeightRule::Exact,
                Some(x) => return Err(CmdError::Params(format!("unknown height rule `{x}`"))),
            };
            let mut rows: Vec<usize> = selected_cells(s).into_iter().map(|(r, _)| r).collect();
            rows.dedup();
            with_table(s, |t| {
                for r in &rows {
                    if let Some(row) = t.rows.get_mut(*r) {
                        row.props.height = Some(h);
                        row.props.height_rule = rule;
                    }
                }
            })
        })
        .params(r#"{"height": pt, "rule"?: "atLeast|exact"} (every row the selection covers, the caret's without one)"#)),
        t(CommandSpec::new("table.repeatHeader", "Repeat Header Rows", "Table Layout › Data", repeat_header)
            .params(r#"{"value"?: bool} (selected rows; repeated headers must form a prefix at the table's start)"#)),
        CommandSpec::new("table.continuedCaption", "Repeat Caption on Next Page", "Table Layout › Data", continued_caption)
            .params(r#"{"value"?: bool (default: the other way), "suffix"?: string (after the label and number; default "(ต่อ)" for a Thai caption, "(continued)" for others)} (the table at the caret, in the body text)"#)
            .when(in_body_table),
        // Table Properties › Alt Text: the title (`w:tblCaption`) and description (`w:tblDescription`).
        t(CommandSpec::new("table.altText", "Alt Text", "Table Layout › Table › Properties", |s, v| {
            let (title, text) = (p::str(v, "title"), p::str(v, "text"));
            if title.is_none() && text.is_none() {
                return Err(CmdError::Params("`text` or `title` (string) is required".into()));
            }
            let set = |x: Option<&str>, cur: &Option<String>| match x {
                Some(x) if x.trim().is_empty() => None,
                Some(x) => Some(doc4me_doc::para::cap_alt(&p::line_feeds(x))),
                None => cur.clone(),
            };
            with_table(s, |t| {
                t.props.caption = set(title, &t.props.caption);
                t.props.description = set(text, &t.props.description);
            })
        })
        .params(r#"{"text"?: string, "title"?: string} (empty clears)"#)),
        t(CommandSpec::new("table.sort", "Sort", "Table Layout › Data", sort_table)
            .params(r#"{"column"?: n, "descending"?: bool, "header"?: bool}"#)),
        t(CommandSpec::new("table.toText", "Convert to Text", "Table Layout › Data", to_text).params(r#"{"separator"?: "tab|comma|paragraph|other", "char"?: string (one character for other)}"#)),
        t(CommandSpec::new("table.formula", "Formula", "Table Layout › Data", formula).params(r#"{"formula"?: "=SUM(ABOVE)"}"#)),
        t(CommandSpec::new("table.selectTable", "Select Table", "Table Layout › Table › Select", |s, _| {
            let (tp, _, _) = cell(s)?;
            select_cells(s, &tp, None)
        })
        .pure()),
        t(CommandSpec::new("table.selectRow", "Select Row", "Table Layout › Table › Select", |s, _| {
            let (tp, r, _) = cell(s)?;
            select_cells(s, &tp, Some((r, None)))
        })
        .pure()),
        t(CommandSpec::new("table.selectColumn", "Column", "Table Layout › Table › Select", select_column).pure()),
        t(CommandSpec::new("table.selectCell", "Select Cell", "Table Layout › Table › Select", |s, _| {
            let (tp, r, c) = cell(s)?;
            select_cells(s, &tp, Some((r, Some(c))))
        })
        .pure()),
        t(CommandSpec::new("table.rtl", "Right-to-Left Table", "Table Layout › Table", |s, v| {
            let (tp, _, _) = cell(s)?;
            let on = match p::bool(v, "value") {
                Some(b) => b,
                None => !s.doc.table(s.sel.focus.story, &tp).is_some_and(|t| t.props.bidi_visual),
            };
            with_table(s, |t| t.props.bidi_visual = on)
        })
        .params(r#"{"value"?: bool} (true: the first column stands at the right; without a value it toggles)"#)),
        t(CommandSpec::new("table.properties", "Properties", "Table Layout › Table", properties).params(
            r#"{"align"?: "left|center|right", "rtl"?: bool, "width"?: pt|null, "widthPct"?: percent, "indent"?: pt, "rowHeight"?: pt|null, "rowHeightRule"?: "atLeast|exact", "allowBreak"?: bool, "headerRow"?: bool, "columnWidth"?: pt, "columnWidths"?: [pt | null] (every grid column, in order; null shares what the others leave of the table's width), "cellWidth"?: pt|null, "valign"?: "top|center|bottom" | null (the table style's), "wrapping"?: "none|around" (or "wrap"), "keepWithNext"?: bool (every paragraph in the table keeps with the next one), "cellMargins"?: {"top"|"left"|"bottom"|"right"?: pt} (the table's default), "background"?: {"table"|"row"|"cell"?: "RRGGBB" | null}} (row, column and cell settings apply to the selected rows, columns and cells, or the caret's; without settings it returns the caret's current ones)"#,
        )),
        // Word's Cell Options (Table Properties › Cell › Options…) and Table Positioning (Table ›
        // Text wrapping › Positioning…) dialogs.
        t(CommandSpec::new("table.cellOptions", "Cell Options", "Table Layout › Table › Properties", cell_options).params(
            r#"{"sameAsTable"?: bool (the table's cell margins), "top"?, "bottom"?, "left"?, "right"? (pt), "wrap"?: bool} (for the selected cells; without settings it returns the caret cell's)"#,
        )),
        t(CommandSpec::new("table.positioning", "Table Positioning", "Table Layout › Table › Properties", positioning).params(
            r#"{"around"?: bool (false puts the table back in the text), "horizontal"?: "left|center|right|inside|outside"|pt, "horizontalFrom"?: "column|margin|page", "vertical"?: "top|center|bottom|inside|outside"|pt, "verticalFrom"?: "paragraph|margin|page", "top"?, "bottom"?, "left"?, "right"? (pt from the text around it), "overlap"?: bool} (without settings it returns the current ones)"#,
        )),
        CommandSpec::new("table.fromText", "Convert Text to Table", "Insert › Tables", from_text).params(
            r#"{"separator"?: "tab|comma|paragraph|other", "char"?: string, "columns"?: 1-63, "autofit"?: "initial|fixed|contents|window", "width"?: pt}"#,
        ),
        CommandSpec::new("table.quick", "Quick Tables", "Insert › Tables", quick_table).params(r#"{"kind"?: "calendar|tabular|matrix"}"#),
    ]
}

/// Table Layout › AutoFit: Contents sizes the columns to their text, Window spreads them across
/// the text column, Fixed keeps the widths as they are.
fn autofit(s: &mut Session, v: &Value) -> CmdResult {
    let mode = p::str(v, "mode").unwrap_or("window");
    let (tp, _, _) = cell(s)?;
    let story = s.sel.focus.story;
    let tw = super::page::sect(s).text_width();
    match mode {
        "fixed" => with_table(s, |t| t.props.fixed = true),
        "contents" => {
            let t = s.doc.table(story, &tp).ok_or_else(|| CmdError::Disabled("the cursor isn't in a table".into()))?;
            let avail = (tw - s.doc.table_indent(t).max(0.0)).max(72.0);
            let widths = doc4me_layout::autofit_widths(&doc4me_layout::measure_table_columns(&s.doc, t), avail);
            with_table(s, |t| {
                t.props.fixed = false;
                t.props.width = None;
                t.props.width_pct = None;
                t.grid = widths.iter().map(|w| w.max(6.0)).collect();
                sync_cell_widths(t);
            })
        }
        "window" => with_table(s, |t| {
            t.props.fixed = false;
            t.props.width_pct = Some(100.0);
            let n = t.grid.len().max(1) as f32;
            t.grid.iter_mut().for_each(|g| *g = tw / n);
            sync_cell_widths(t);
        }),
        x => Err(CmdError::Params(format!("unknown AutoFit mode `{x}`"))),
    }
}

/// Give every cell the width of the grid columns it spans, so the cells' preferred widths
/// (saved to .docx) agree with the grid.
pub(crate) fn sync_cell_widths(t: &mut Table) {
    let grid = t.grid.clone();
    for row in &mut t.rows {
        let mut g = row.props.grid_before.min(doc4me_doc::table::MAX_COLS as u32) as usize;
        for c in &mut row.cells {
            let span = c.span();
            let w: f32 = grid.get(g..g.saturating_add(span).min(grid.len())).unwrap_or(&[]).iter().sum();
            if w > 0.0 {
                c.props.width = Some(w);
            }
            g += span;
        }
    }
}

/// Set the width of the grid column cell `c` of row `r` starts in. The table's preferred width
/// goes, so the layout doesn't scale the column back.
/// Give every grid column the `cells` (row, cell) pairs touch the width `w`.
fn set_column_widths(t: &mut Table, cells: &[(usize, usize)], w: f32) {
    let cols = grid_columns(t, cells);
    let mut any = false;
    for g in cols {
        if let Some(x) = t.grid.get_mut(g) {
            *x = w;
            any = true;
        }
    }
    if any {
        t.props.width = None;
        t.props.width_pct = None;
        sync_cell_widths(t);
    }
}

fn grid_columns(t: &Table, cells: &[(usize, usize)]) -> std::collections::BTreeSet<usize> {
    cells
        .iter()
        .flat_map(|&(r, c)| {
            let g = t.grid_col(r, c);
            let span = t.rows.get(r).and_then(|r| r.cells.get(c)).map_or(0, doc4me_doc::Cell::span);
            g..g.saturating_add(span).min(t.grid.len())
        })
        .collect()
}

fn distribute_columns(s: &mut Session, _: &Value) -> CmdResult {
    let (tp, _, _) = cell(s)?;
    let t = s.doc.table(s.sel.focus.story, &tp).ok_or_else(|| CmdError::Disabled("no table".into()))?;
    let cols =
        if s.selected_table_cells().is_some() || !s.sel.is_collapsed() { grid_columns(t, &selected_cells(s)) } else { (0..t.grid.len()).collect() };
    with_table(s, |t| {
        let total: f32 = cols.iter().filter_map(|c| t.grid.get(*c)).sum();
        let width = total / cols.len().max(1) as f32;
        for c in cols {
            if let Some(w) = t.grid.get_mut(c) {
                *w = width;
            }
        }
        sync_cell_widths(t);
    })
}

fn distribute_rows(s: &mut Session, _: &Value) -> CmdResult {
    let (tp, _, _) = cell(s)?;
    let story = s.sel.focus.story;
    let t = s.doc.table(story, &tp).ok_or_else(|| CmdError::Disabled("no table".into()))?;
    let rows: std::collections::BTreeSet<_> = if s.selected_table_cells().is_some() || !s.sel.is_collapsed() {
        selected_cells(s).into_iter().map(|(r, _)| r).collect()
    } else {
        (0..t.rows.len()).collect()
    };
    let headers: std::collections::BTreeSet<_> = t.rows.iter().enumerate().take_while(|(_, r)| r.props.header).map(|(r, _)| r).collect();
    let mut heights = std::collections::BTreeMap::<usize, f32>::new();
    for page in &s.layout().pages {
        let mut local = std::collections::BTreeMap::<usize, f32>::new();
        for it in page.items.iter().chain(&page.header).chain(&page.footer) {
            if let doc4me_layout::Placed::Cell { rect, table, story: st, row, .. } = it
                && *st == story
                && *table == tp
                && rows.contains(row)
            {
                local.entry(*row).and_modify(|h| *h = h.min(rect.h)).or_insert(rect.h);
            }
        }
        for (r, h) in local {
            let height = heights.entry(r).or_default();
            if headers.contains(&r) {
                *height = height.max(h);
            } else {
                *height += h;
            }
        }
    }
    let h = heights.values().copied().fold(18.0f32, f32::max).clamp(1.0, 1584.0);
    with_table(s, |t| {
        for r in rows {
            if let Some(row) = t.rows.get_mut(r) {
                row.props.height = Some(h);
                row.props.height_rule = HeightRule::AtLeast;
            }
        }
    })
}

/// Horizontal float alignment corresponding to table alignment and direction.
fn float_align_for_table(align: Option<Align>, bidi: bool) -> Option<doc4me_doc::para::FloatAlign> {
    match (align, bidi) {
        (Some(Align::Center), _) => Some(doc4me_doc::para::FloatAlign::Center),
        (Some(Align::Right), false) => Some(doc4me_doc::para::FloatAlign::End),
        (Some(Align::Right), true) => None,
        (_, true) => Some(doc4me_doc::para::FloatAlign::End),
        (_, false) => None,
    }
}

/// Table Properties: table, row, column and cell settings in one undoable step. Row, column and
/// cell settings apply to the selected rows, columns and cells, or the caret's when nothing is
/// selected. Without any setting it returns the caret's current values.
fn properties(s: &mut Session, v: &Value) -> CmdResult {
    let (tp, r, c) = cell(s)?;
    let keys = [
        "align",
        "rtl",
        "wrapping",
        "wrap",
        "width",
        "widthPct",
        "indent",
        "rowHeight",
        "rowHeightRule",
        "allowBreak",
        "headerRow",
        "columnWidth",
        "columnWidths",
        "cellWidth",
        "valign",
        "keepWithNext",
        "cellMargins",
        "background",
    ];
    if !keys.iter().any(|k| v.get(*k).is_some()) {
        let t = s.doc.table(s.sel.focus.story, &tp).cloned().unwrap_or_default();
        let mut out = serde_json::to_value(&t.props).unwrap_or(Value::Null);
        let row = t.rows.get(r);
        let cl = row.and_then(|x| x.cells.get(c));
        if let Some(o) = out.as_object_mut() {
            o.insert("wrapping".into(), json!(if t.props.float.is_some() { "around" } else { "none" }));
            o.insert("columnWidths".into(), json!(t.grid));
            o.insert("keepWithNext".into(), json!(keeps_with_next(&t)));
            o.insert("row".into(), row.map(|x| serde_json::to_value(&x.props).unwrap_or(Value::Null)).unwrap_or(Value::Null));
            o.insert("columnWidth".into(), t.grid.get(t.grid_col(r, c)).map_or(Value::Null, |w| json!(w)));
            o.insert("cell".into(), cl.map(|x| serde_json::to_value(&x.props).unwrap_or(Value::Null)).unwrap_or(Value::Null));
        }
        return Ok(out);
    }
    let align = match p::str(v, "align") {
        None => None,
        Some("left") => Some(Align::Left),
        Some("center") => Some(Align::Center),
        Some("right") => Some(Align::Right),
        Some(x) => return Err(CmdError::Params(format!("unknown table alignment `{x}`"))),
    };
    let rule = match p::str(v, "rowHeightRule") {
        None => None,
        Some("atLeast") => Some(HeightRule::AtLeast),
        Some("exact") => Some(HeightRule::Exact),
        Some(x) => return Err(CmdError::Params(format!("unknown height rule `{x}`"))),
    };
    // `null` gives the vertical alignment back to the table style.
    let valign = match p::str(v, "valign") {
        None if v.get("valign").is_some_and(Value::is_null) => Some(None),
        None => None,
        Some("top") => Some(Some(VAlign::Top)),
        Some("center") => Some(Some(VAlign::Center)),
        Some("bottom") => Some(Some(VAlign::Bottom)),
        Some(x) => return Err(CmdError::Params(format!("unknown vertical alignment `{x}`"))),
    };
    // `null` clears a preferred size (automatic); a number sets it.
    let size = |k: &str, lo: f32, hi: f32| -> Option<Option<f32>> {
        match v.get(k)? {
            Value::Null => Some(None),
            x => x.as_f64().map(|f| f as f32).filter(|f| f.is_finite()).map(|f| Some(f.clamp(lo, hi))),
        }
    };
    let width = size("width", 6.0, 1584.0);
    let width_pct = p::f32(v, "widthPct").map(|x| x.clamp(1.0, 100.0));
    let indent = p::f32(v, "indent").map(|x| x.clamp(-1584.0, 1584.0));
    let row_height = size("rowHeight", 1.0, 1584.0);
    let allow_break = p::bool(v, "allowBreak");
    let header = p::bool(v, "headerRow");
    let column_width = p::f32(v, "columnWidth").map(|x| x.clamp(6.0, 1584.0));
    let cell_width = size("cellWidth", 6.0, 1584.0);
    let keep_with_next = p::bool(v, "keepWithNext");
    let column_widths = column_widths(v.get("columnWidths"), s.doc.table(s.sel.focus.story, &tp).map_or(0, |t| t.grid.len()))?;
    let whole = s.doc.table(s.sel.focus.story, &tp).map_or([0.0, 5.4, 0.0, 5.4], |t| table_margins(s, t));
    // The table's default cell margins; a side left out keeps what it is.
    let margins = match v.get("cellMargins") {
        None => None,
        Some(m) if m.is_object() => {
            let mut all = whole;
            for (x, side) in all.iter_mut().zip(["top", "left", "bottom", "right"]) {
                *x = p::f32(m, side).filter(|f| f.is_finite()).map_or(*x, |f| f.clamp(0.0, 144.0));
            }
            Some(all)
        }
        Some(_) => return Err(CmdError::Params("`cellMargins` must be an object".into())),
    };
    let background = |part: &str| background(v, part);
    let (table_fill, row_fill, cell_fill) = (background("table")?, background("row")?, background("cell")?);
    let rtl = p::bool(v, "rtl");
    let wrap = |k: &str| match v.get(k) {
        None => Ok(None),
        Some(Value::Null) => Ok(Some(false)),
        Some(w) => match w.as_str() {
            Some("none") => Ok(Some(false)),
            Some("around") => Ok(Some(true)),
            _ => Err(CmdError::Params("table text wrapping is `none` or `around`".into())),
        },
    };
    let wrapping = match (wrap("wrapping")?, wrap("wrap")?) {
        (Some(a), Some(b)) if a != b => return Err(CmdError::Params("`wrapping` and `wrap` differ".into())),
        (a, b) => a.or(b),
    };
    if wrapping == Some(true) && !(s.sel.focus.story == doc4me_doc::StoryRef::Body && tp.0.len() == 1) {
        return Err(CmdError::Disabled("only top-level tables in the body text can wrap text".into()));
    }
    // The selected cells (a whole table, rows, a column…), else the caret's.
    let cells = Some(selected_cells(s)).filter(|c| !c.is_empty()).unwrap_or_else(|| vec![(r, c)]);
    let rows: std::collections::BTreeSet<usize> = cells.iter().map(|&(r, _)| r).collect();
    // What the table's own indent counts from when it sets none: its style's.
    let style_indent = s.doc.table(s.sel.focus.story, &tp).map_or(0.0, |t| s.doc.table_indent(t));
    with_table(s, |t| {
        if let Some(a) = align {
            t.props.align = Some(a);
        }
        if let Some(on) = rtl {
            t.props.bidi_visual = on;
        }
        if let Some(i) = indent {
            t.props.indent = Some(i);
        }
        if let Some(w) = wrapping {
            if !w {
                t.props.float = None;
            } else if t.props.float.is_none() {
                // Reuse existing float settings when present; only initialize a default when float is None.
                let h_align = float_align_for_table(t.props.align, t.props.bidi_visual);
                t.props.float = Some(doc4me_doc::props::TableFloat {
                    h_rel: doc4me_doc::para::Anchor::Column,
                    v_rel: doc4me_doc::para::Anchor::Paragraph,
                    h_align,
                    x: if h_align.is_none() { t.props.indent.unwrap_or(style_indent) } else { 0.0 },
                    dist: [9.0, 0.0, 9.0, 0.0],
                    overlap: true,
                    ..Default::default()
                });
            }
        }
        if (align.is_some() || rtl.is_some())
            && let Some(f) = &mut t.props.float
        {
            f.h_align = float_align_for_table(t.props.align, t.props.bidi_visual);
            if f.h_align.is_none() {
                f.x = t.props.indent.unwrap_or(style_indent);
            }
        } else if let Some(i) = indent
            && let Some(f) = &mut t.props.float
            && f.h_align.is_none()
        {
            f.x = i;
        }
        if let Some(cw) = column_width {
            set_column_widths(t, &cells, cw);
        }
        if let Some(widths) = &column_widths {
            set_every_column(t, widths);
        }
        if let Some(on) = keep_with_next {
            set_keep_with_next(t, on);
        }
        if let Some(m) = margins {
            t.props.cell_margins = Some(m);
        }
        if let Some(fill) = table_fill {
            t.props.shading = fill;
        }
        if let Some(w) = width {
            t.props.width = w;
            t.props.width_pct = None;
        }
        if let Some(pct) = width_pct {
            t.props.width_pct = Some(pct);
        }
        for r in &rows {
            let Some(row) = t.rows.get_mut(*r) else { continue };
            if let Some(h) = row_height {
                row.props.height = h;
                row.props.height_rule = if h.is_some() { rule.unwrap_or(HeightRule::AtLeast) } else { HeightRule::Auto };
            } else if let Some(rule) = rule
                && row.props.height.is_some()
            {
                row.props.height_rule = rule;
            }
            if let Some(b) = allow_break {
                row.props.cant_split = !b;
            }
            if let Some(h) = header {
                row.props.header = h;
            }
            if let Some(fill) = row_fill {
                row.cells.iter_mut().for_each(|c| c.props.shading = fill);
            }
        }
        for &(r, c) in &cells {
            let Some(cl) = t.rows.get_mut(r).and_then(|row| row.cells.get_mut(c)) else { continue };
            if let Some(w) = cell_width {
                cl.props.width = w;
            }
            if let Some(va) = valign {
                cl.props.valign = va;
            }
            if let Some(fill) = cell_fill {
                cl.props.shading = fill;
            }
        }
    })
}

/// A `background` colour of `table.properties`: left out, `null` (none) or a colour.
fn background(v: &Value, part: &str) -> Result<Option<Option<Rgb>>, CmdError> {
    let Some(b) = v.get("background") else { return Ok(None) };
    let Some(b) = b.as_object() else { return Err(CmdError::Params("`background` must be an object".into())) };
    match b.get(part) {
        None => Ok(None),
        Some(Value::Null) => Ok(Some(None)),
        Some(c) => {
            c.as_str().and_then(Rgb::parse).map(|c| Some(Some(c))).ok_or_else(|| CmdError::Params(format!("`background.{part}` isn't a colour")))
        }
    }
}

/// `columnWidths` of `table.properties`: a width, or `null`, for each of the table's `n` columns.
fn column_widths(v: Option<&Value>, n: usize) -> Result<Option<Vec<Option<f32>>>, CmdError> {
    let Some(v) = v else { return Ok(None) };
    let list = v.as_array().filter(|a| a.len() == n).ok_or_else(|| CmdError::Params(format!("`columnWidths` must be {n} widths, one per column")))?;
    let width = |x: &Value| match x {
        Value::Null => Some(None),
        x => x.as_f64().map(|f| f as f32).filter(|f| f.is_finite()).map(|f| Some(f.clamp(6.0, 1584.0))),
    };
    let widths: Option<Vec<_>> = list.iter().map(width).collect();
    widths.map(Some).ok_or_else(|| CmdError::Params("`columnWidths` must be numbers or null".into()))
}

/// Set every grid column. The columns without a width share what the others leave of the table's
/// width, as they shared it before, so the table stays as wide as it was where that fits.
/// (Behaviour from KhianKrub.)
fn set_every_column(t: &mut Table, widths: &[Option<f32>]) {
    let total: f32 = t.grid.iter().sum();
    let fixed: f32 = widths.iter().flatten().sum();
    let free: f32 = t.grid.iter().zip(widths).filter(|(_, w)| w.is_none()).map(|(x, _)| *x).sum();
    let rest = total - fixed;
    for (x, w) in t.grid.iter_mut().zip(widths) {
        *x = match w {
            Some(w) => *w,
            None if free > 0.0 => (*x * rest / free).clamp(6.0, 1584.0),
            None => 6.0,
        };
    }
    if (t.grid.iter().sum::<f32>() - total).abs() > 0.01 {
        t.props.width = None;
        t.props.width_pct = None;
    }
    sync_cell_widths(t);
}

/// Whether every paragraph in the table's cells keeps with the next one: the table then moves to
/// the next page with what follows it.
pub fn keeps_with_next(t: &Table) -> bool {
    let mut paras = t.rows.iter().flat_map(|r| &r.cells).flat_map(|c| &c.blocks).filter_map(|b| b.as_para()).peekable();
    paras.peek().is_some() && paras.all(|p| p.props.keep_next == Some(true))
}

fn set_keep_with_next(t: &mut Table, on: bool) {
    for block in t.rows.iter_mut().flat_map(|r| &mut r.cells).flat_map(|c| &mut c.blocks) {
        if let doc4me_doc::Block::Para(p) = std::sync::Arc::make_mut(block) {
            p.props.keep_next = on.then_some(true);
            p.touch();
        }
    }
}

/// The table's default cell margins (top, left, bottom, right): its own, else its style's, else
/// Word's.
pub(crate) fn table_margins(s: &Session, t: &Table) -> [f32; 4] {
    t.props
        .cell_margins
        .or_else(|| t.props.style.as_deref().and_then(|id| s.doc.styles.table_style(id)).and_then(|st| st.parts.cell_margins))
        .unwrap_or([0.0, 5.4, 0.0, 5.4])
}

/// `table.cellOptions`: the selected cells' margins, or the table's ("Same as the whole table"),
/// and Wrap text.
fn cell_options(s: &mut Session, v: &Value) -> CmdResult {
    let (tp, r, c) = cell(s)?;
    let t = s.doc.table(s.sel.focus.story, &tp).ok_or_else(|| CmdError::Disabled("the cursor isn't in a table".into()))?;
    let whole = table_margins(s, t);
    if !["sameAsTable", "top", "bottom", "left", "right", "wrap"].iter().any(|k| v.get(*k).is_some()) {
        let cp = t.rows.get(r).and_then(|x| x.cells.get(c)).map(|x| x.props.clone()).unwrap_or_default();
        let m = cp.resolved_margins(whole);
        s.only_read();
        return Ok(json!({"sameAsTable": cp.table_margins(), "top": m[0], "left": m[1], "bottom": m[2], "right": m[3], "wrap": !cp.no_wrap}));
    }
    let same = p::bool(v, "sameAsTable");
    let sides = ["top", "left", "bottom", "right"].map(|k| p::f32(v, k).map(|x| x.clamp(0.0, 144.0)));
    let wrap = p::bool(v, "wrap");
    with_cells(s, |cl| {
        if same == Some(true) {
            (cl.props.margins, cl.props.partial_margins) = (None, None);
        } else if same == Some(false) || sides.iter().any(Option::is_some) {
            let mut m = cl.props.resolved_margins(whole);
            for (x, side) in m.iter_mut().zip(sides) {
                if let Some(side) = side {
                    *x = side;
                }
            }
            (cl.props.margins, cl.props.partial_margins) = (Some(m), None);
        }
        if let Some(w) = wrap {
            cl.props.no_wrap = !w;
        }
    })
}

/// `table.positioning`: Text wrapping Around places the table (`w:tblpPr`) and the text after it
/// wraps around it; None puts it back in the text.
fn positioning(s: &mut Session, v: &Value) -> CmdResult {
    use doc4me_doc::para::{Anchor, FloatAlign};
    use doc4me_doc::props::TableFloat;
    let (tp, _, _) = cell(s)?;
    let story = s.sel.focus.story;
    let current = s.doc.table(story, &tp).and_then(|t| t.props.float);
    let keys = ["around", "horizontal", "horizontalFrom", "vertical", "verticalFrom", "top", "bottom", "left", "right", "overlap"];
    // Word's defaults for a table wrapped from Table Properties: at the left of the column, where
    // its paragraph is, 0.13" from the text at its sides, free to overlap.
    let wrapped = TableFloat { h_rel: Anchor::Column, v_rel: Anchor::Paragraph, dist: [9.0, 0.0, 9.0, 0.0], overlap: true, ..Default::default() };
    if !keys.iter().any(|k| v.get(*k).is_some()) {
        let f = current.unwrap_or(wrapped);
        let from = |a: Anchor, horizontal: bool| match a {
            Anchor::Margin => "margin",
            Anchor::Page => "page",
            _ if horizontal => "column",
            _ => "paragraph",
        };
        let at = |al: Option<FloatAlign>, off: f32, horizontal: bool| al.map_or(json!(off), |a| json!(a.ooxml(horizontal)));
        let d = f.dist_from_text();
        s.only_read();
        return Ok(json!({
            "around": current.is_some(),
            "horizontal": at(f.h_align, f.x, true), "horizontalFrom": from(f.h_rel, true),
            "vertical": at(f.v_align, f.y, false), "verticalFrom": from(f.v_rel, false),
            "left": d[0], "top": d[1], "right": d[2], "bottom": d[3], "overlap": f.overlap,
        }));
    }
    if p::bool(v, "around") == Some(false) {
        return with_table(s, |t| t.props.float = None);
    }
    let mut f = current.unwrap_or(wrapped);
    // A position is an alignment or an offset (points).
    let place = |k: &str, horizontal: bool| -> Result<Option<(Option<FloatAlign>, f32)>, CmdError> {
        match v.get(k) {
            None => Ok(None),
            Some(Value::String(a)) => {
                // `top` isn't a horizontal position, nor `left` a vertical one.
                let al = FloatAlign::from_ooxml(a).filter(|al| al.ooxml(horizontal) == a);
                al.map(|al| Some((Some(al), 0.0)))
                    .ok_or_else(|| CmdError::Params(format!("unknown {} position `{a}`", if horizontal { "horizontal" } else { "vertical" })))
            }
            Some(x) => x
                .as_f64()
                .map(|n| n as f32)
                .filter(|n| n.is_finite())
                .map(|n| Some((None, n.clamp(-1584.0, 1584.0))))
                .ok_or_else(|| CmdError::Params(format!("`{k}` is an alignment or a number of points"))),
        }
    };
    let from = |k: &str, choices: &[(&str, Anchor)]| -> Result<Option<Anchor>, CmdError> {
        match p::str(v, k) {
            None => Ok(None),
            Some(x) => choices.iter().find(|(n, _)| *n == x).map(|(_, a)| Some(*a)).ok_or_else(|| CmdError::Params(format!("unknown `{k}` `{x}`"))),
        }
    };
    if let Some((al, x)) = place("horizontal", true)? {
        (f.h_align, f.x) = (al, x);
    }
    if let Some((al, y)) = place("vertical", false)? {
        (f.v_align, f.y) = (al, y);
    }
    if let Some(a) = from("horizontalFrom", &[("column", Anchor::Column), ("margin", Anchor::Margin), ("page", Anchor::Page)])? {
        f.h_rel = a;
    }
    if let Some(a) = from("verticalFrom", &[("paragraph", Anchor::Paragraph), ("margin", Anchor::Margin), ("page", Anchor::Page)])? {
        f.v_rel = a;
    }
    for (i, k) in ["left", "top", "right", "bottom"].into_iter().enumerate() {
        if let Some(d) = p::f32(v, k) {
            f.dist[i] = d.clamp(0.0, 1584.0);
        }
    }
    if let Some(o) = p::bool(v, "overlap") {
        f.overlap = o;
    }
    with_table(s, move |t| t.props.float = Some(f))
}

fn cell(s: &Session) -> Result<(Path, usize, usize), CmdError> {
    let at = s
        .sel
        .focus
        .path
        .cell()
        .filter(|(tp, r, c)| s.doc.table(s.sel.focus.story, tp).and_then(|t| t.rows.get(*r)).and_then(|r| r.cells.get(*c)).is_some());
    at.ok_or_else(|| CmdError::Disabled("the cursor isn't in a table".into()))
}

fn with_table(s: &mut Session, f: impl FnOnce(&mut Table)) -> CmdResult {
    let (tp, _, _) = cell(s)?;
    let t = s.doc.table_mut(s.sel.focus.story, &tp)?;
    f(t);
    touch_cells(s, &tp)?;
    sel_result(s)
}

/// Selected cells: (row, cell) pairs covered by the selection (at least the caret's cell).
pub fn selected_cells(s: &Session) -> Vec<(usize, usize)> {
    if let Some(sel) = s.selected_table_cells() {
        return sel.cells.iter().copied().collect();
    }
    let (a, b) = s.sel.ordered();
    let (Some((ta, ra, ca)), Some((tb, rb, cb))) = (a.path.cell(), b.path.cell()) else { return Vec::new() };
    if a.story != b.story || ta != tb {
        return vec![(rb, cb)];
    }
    let Some(t) = s.doc.table(b.story, &tb) else { return Vec::new() };
    let (r0, r1) = (ra.min(rb), ra.max(rb));
    let (c0, c1) = (ca.min(cb), ca.max(cb));
    let mut v = Vec::new();
    for (r, row) in t.rows.iter().enumerate().take(r1.saturating_add(1)).skip(r0) {
        for c in c0..row.cells.len().min(c1.saturating_add(1)) {
            v.push((r, c));
        }
    }
    v
}

/// The shading of the selected cells (the caret's), `None` for none and for mixed ones.
pub fn current_shading(s: &Session) -> Option<Rgb> {
    let (path, _, _) = s.sel.focus.path.cell()?;
    let table = s.doc.table(s.sel.focus.story, &path)?;
    let mut all: Vec<Option<Rgb>> = selected_cells(s).into_iter().filter_map(|(r, c)| Some(table.rows.get(r)?.cells.get(c)?.props.shading)).collect();
    all.dedup();
    if let [one] = all.as_slice() { *one } else { None }
}

/// Keyboard row/column selection retains its direction, while formatting uses cell geometry.
pub(crate) fn capture_cell_selection(s: &mut Session) {
    s.table_selection = None;
    let (a, b) = s.sel.ordered();
    let (Some((ta, ra, ca)), Some((tb, rb, cb))) = (a.path.cell(), b.path.cell()) else { return };
    if a.story != b.story || ta != tb {
        return;
    }
    let Some(t) = s.doc.table(a.story, &ta) else { return };
    let ga = t.grid_col(ra, ca);
    let gb = t.grid_col(rb, cb);
    let end_a = ga.saturating_add(t.rows.get(ra).and_then(|r| r.cells.get(ca)).map_or(0, doc4me_doc::Cell::span));
    let end_b = gb.saturating_add(t.rows.get(rb).and_then(|r| r.cells.get(cb)).map_or(0, doc4me_doc::Cell::span));
    let (left, right) = (ga.min(gb), end_a.max(end_b));
    let mut cells = std::collections::BTreeSet::new();
    for (r, row) in t.rows.iter().enumerate().take(rb.saturating_add(1)).skip(ra) {
        for (c, cell) in row.cells.iter().enumerate() {
            let g = t.grid_col(r, c);
            if g < right && g.saturating_add(cell.span()) > left {
                cells.insert((r, c));
            }
        }
    }
    s.table_selection = Some(std::sync::Arc::new(crate::TableSelection { sel: s.sel.clone(), story: a.story, table: ta, cells, whole_table: false }));
}

fn with_cells(s: &mut Session, f: impl Fn(&mut doc4me_doc::Cell)) -> CmdResult {
    let (tp, _, _) = cell(s)?;
    let cells = selected_cells(s);
    let t = s.doc.table_mut(s.sel.focus.story, &tp)?;
    for (r, c) in cells {
        if let Some(cl) = t.rows.get_mut(r).and_then(|row| row.cells.get_mut(c)) {
            f(cl);
        }
    }
    touch_cells(s, &tp)?;
    sel_result(s)
}

/// Table Layout › Text Direction: turn the selected cells' text. Without a value it cycles the
/// caret cell's direction (horizontal → down → up) and gives every selected cell the result.
pub(crate) fn text_direction(s: &mut Session, v: &Value) -> CmdResult {
    let (tp, r, c) = cell(s)?;
    let dir = match p::str(v, "value") {
        Some("horizontal" | "lrTb") => TextDirection::Horizontal,
        Some("down" | "tbRl") => TextDirection::Down,
        Some("up" | "btLr") => TextDirection::Up,
        Some(x) => return Err(CmdError::Params(format!("unknown text direction `{x}`"))),
        None => {
            let t = s.doc.table(s.sel.focus.story, &tp).ok_or_else(|| CmdError::Disabled("the cursor isn't in a table".into()))?;
            t.rows.get(r).and_then(|row| row.cells.get(c)).map(|cl| cl.props.text_direction).unwrap_or_default().next()
        }
    };
    with_cells(s, |cl| cl.props.text_direction = dir)
}

/// Bump the revision of every paragraph in a table (table style changes alter their layout).
pub(crate) fn touch_cells(s: &mut Session, tp: &Path) -> Result<(), CmdError> {
    let story = s.sel.focus.story;
    let paths: Vec<Path> = s.doc.para_paths(story).into_iter().filter(|p| p.0.len() > tp.0.len() && p.0.starts_with(&tp.0)).collect();
    for p in paths {
        s.doc.para_mut(story, &p)?.touch();
    }
    Ok(())
}

fn fix_caret(s: &mut Session, tp: &Path, r: usize, c: usize) -> CmdResult {
    s.table_selection = None;
    let story = s.sel.focus.story;
    let Some(t) = s.doc.table(story, tp) else {
        s.sel = Selection::caret(s.doc.clamp(&Pos { story, path: tp.clone(), off: 0 }));
        return sel_result(s);
    };
    let r = r.min(t.rows.len().saturating_sub(1));
    let c = c.min(t.rows.get(r).map(|x| x.cells.len().saturating_sub(1)).unwrap_or(0));
    let mut path = tp.0.clone();
    path.extend([r as u32, c as u32, 0]);
    s.sel = Selection::caret(Pos { story, path: Path(path), off: 0 });
    sel_result(s)
}

pub(super) fn row(s: &mut Session, below: bool) -> CmdResult {
    let (tp, r, c) = cell(s)?;
    let cells = selected_cells(s);
    let rows: std::collections::BTreeSet<_> = cells.iter().map(|x| x.0).collect();
    let n = rows.len().max(1);
    let at = if below { rows.last().copied().unwrap_or(r).saturating_add(1) } else { rows.first().copied().unwrap_or(r) };
    let t = s.doc.table_mut(s.sel.focus.story, &tp)?;
    if n > doc4me_doc::table::MAX_ROWS.saturating_sub(t.rows.len()) {
        return Err(CmdError::Params("too many table rows".into()));
    }
    for _ in 0..n {
        t.insert_row(at, r);
    }
    track_inserted_rows(s, &tp, at, n)?;
    fix_caret(s, &tp, at, c)
}

/// With Track Changes on, mark the `n` rows from `at` as inserted.
pub(super) fn track_inserted_rows(s: &mut Session, tp: &Path, at: usize, n: usize) -> Result<(), CmdError> {
    if !s.doc.settings.track_changes {
        return Ok(());
    }
    let rid = super::new_revision(s, RevisionKind::Insert);
    let t = s.doc.table_mut(s.sel.focus.story, tp)?;
    for row in t.rows.iter_mut().skip(at).take(n) {
        row.props.ins = Some(rid);
    }
    Ok(())
}

/// The cells lying wholly in grid columns `from..to`.
fn cells_within(t: &Table, from: usize, to: usize) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    for (ri, row) in t.rows.iter().enumerate() {
        let mut g = row.first_grid();
        for (ci, x) in row.cells.iter().enumerate() {
            let end = g.saturating_add(x.span());
            if g >= from && end <= to {
                out.push((ri, ci));
            }
            g = end;
        }
    }
    out
}

/// With Track Changes on, mark `cells` as inserted.
fn track_inserted_cells(s: &mut Session, tp: &Path, cells: &[(usize, usize)]) -> Result<(), CmdError> {
    if !s.doc.settings.track_changes || cells.is_empty() {
        return Ok(());
    }
    let rid = super::new_revision(s, RevisionKind::Insert);
    let t = s.doc.table_mut(s.sel.focus.story, tp)?;
    for &(r, c) in cells {
        if let Some(cell) = t.rows.get_mut(r).and_then(|x| x.cells.get_mut(c)) {
            cell.props.ins = Some(rid);
        }
    }
    Ok(())
}

/// Mark `cells`, whose text a tracked deletion just marked, as deleted too. Returns `false`,
/// marking nothing, when this author inserted every one: those go at once.
fn track_deleted_cells(s: &mut Session, tp: &Path, cells: &[(usize, usize)]) -> Result<bool, CmdError> {
    let story = s.sel.focus.story;
    let own = cells.iter().all(|&(r, c)| {
        let ins = s.doc.table(story, tp).and_then(|t| t.rows.get(r)?.cells.get(c)).and_then(|x| x.props.ins);
        ins.and_then(|i| s.doc.revisions.get(i as usize)).is_some_and(|rv| rv.author == s.author)
    });
    if own {
        return Ok(false);
    }
    let rid = super::new_revision(s, RevisionKind::Delete);
    let t = s.doc.table_mut(story, tp)?;
    for &(r, c) in cells {
        if let Some(cell) = t.rows.get_mut(r).and_then(|x| x.cells.get_mut(c)) {
            cell.props.del = cell.props.del.or(Some(rid));
        }
    }
    Ok(true)
}

/// Mark `rows`, whose text a tracked deletion just marked, as deleted too, so accepting it takes
/// them out. A row this author inserted never existed for the reader: it goes at once.
fn track_deleted_rows(s: &mut Session, tp: &Path, rows: &std::collections::BTreeSet<usize>) -> CmdResult {
    let story = s.sel.focus.story;
    let own = |s: &Session, r: usize| {
        let ins = s.doc.table(story, tp).and_then(|t| t.rows.get(r)).and_then(|x| x.props.ins);
        ins.and_then(|i| s.doc.revisions.get(i as usize)).is_some_and(|rv| rv.author == s.author)
    };
    let rid = super::new_revision(s, RevisionKind::Delete);
    let mut gone = false;
    for &r in rows.iter().rev() {
        let own = own(s, r);
        let t = s.doc.table_mut(story, tp)?;
        if own {
            t.delete_row(r);
            gone = true;
        } else if let Some(row) = t.rows.get_mut(r) {
            row.props.del = row.props.del.or(Some(rid));
        }
    }
    if s.doc.table(story, tp).is_some_and(|t| t.rows.is_empty()) {
        return remove_table(s, tp);
    }
    if gone {
        return fix_caret(s, tp, rows.first().copied().unwrap_or(0), 0);
    }
    sel_result(s)
}

/// `table.insertRows`: `count` rows above (or below) the cursor's row, like it.
fn insert_rows(s: &mut Session, v: &Value) -> CmdResult {
    let n = match v.get("count") {
        None | Some(Value::Null) => 1,
        Some(c) => c.as_u64().filter(|n| (1..=100).contains(n)).ok_or_else(|| CmdError::Params("`count` is 1 to 100".into()))?,
    };
    let below = p::bool(v, "below").unwrap_or(false);
    let (tp, r, c) = cell(s)?;
    let rows: std::collections::BTreeSet<_> = selected_cells(s).into_iter().map(|x| x.0).collect();
    let at = if below { rows.last().copied().unwrap_or(r).saturating_add(1) } else { rows.first().copied().unwrap_or(r) };
    let t = s.doc.table_mut(s.sel.focus.story, &tp)?;
    if n as usize > doc4me_doc::table::MAX_ROWS.saturating_sub(t.rows.len()) {
        return Err(CmdError::Params("too many table rows".into()));
    }
    for _ in 0..n {
        t.insert_row(at, r);
    }
    track_inserted_rows(s, &tp, at, n as usize)?;
    fix_caret(s, &tp, at, c)
}

/// `table.insertCells`. Shift cells down: as in Word, the cells of the cursor's column from its
/// row down move one row down into a new last row, leaving the cursor's cell empty.
fn insert_cells(s: &mut Session, v: &Value) -> CmdResult {
    match p::req_str(v, "shift")? {
        "row" => row(s, false),
        "column" => col(s, false),
        "down" => {
            let (tp, r, c) = cell(s)?;
            let story = s.sel.focus.story;
            let t = s.doc.table_mut(story, &tp)?;
            if t.rows.len() >= doc4me_doc::table::MAX_ROWS {
                return Err(CmdError::Params("too many table rows".into()));
            }
            let last = t.rows.len().saturating_sub(1);
            t.insert_row(last + 1, last);
            for i in (r + 1..t.rows.len()).rev() {
                let above = t.rows.get(i - 1).and_then(|x| x.cells.get(c)).map(|x| x.blocks.clone());
                if let (Some(blocks), Some(cell)) = (above, t.rows.get_mut(i).and_then(|x| x.cells.get_mut(c))) {
                    cell.blocks = blocks;
                }
            }
            if let Some(cell) = t.rows.get_mut(r).and_then(|x| x.cells.get_mut(c)) {
                cell.blocks = doc4me_doc::Cell::empty().blocks;
            }
            touch_cells(s, &tp)?;
            fix_caret(s, &tp, r, c)
        }
        other => Err(CmdError::Params(format!("`shift` is down, row or column, not `{other}`"))),
    }
}

pub(super) fn col(s: &mut Session, right: bool) -> CmdResult {
    let (tp, r, c) = cell(s)?;
    let cells = selected_cells(s);
    let explicit = s.selected_table_cells().is_some() || !s.sel.is_collapsed();
    let t = s.doc.table_mut(s.sel.focus.story, &tp)?;
    let cols = grid_columns(t, &cells);
    let g = cols.first().copied().unwrap_or_else(|| t.grid_col(r, c));
    let at = if right { cols.last().copied().unwrap_or(g).saturating_add(1) } else { g };
    let n = if explicit { cols.len().max(1) } else { 1 };
    if n > doc4me_doc::table::MAX_COLS.saturating_sub(t.cols()) {
        return Err(CmdError::Params("too many table columns".into()));
    }
    // The insertion may also supply missing widths before the caret's column.
    let before = t.total_width();
    for _ in 0..n {
        t.insert_col(at);
    }
    let made = cells_within(t, at, at.saturating_add(n));
    track_inserted_cells(s, &tp, &made)?;
    let t = s.doc.table_mut(s.sel.focus.story, &tp)?;
    // Keep the table within its width: shrink all columns proportionally.
    let total = t.total_width();
    if before > 0.0 && total > 0.0 {
        let k = before / total;
        t.grid.iter_mut().for_each(|w| *w *= k);
        // Skipped columns have preferred widths too, but no cell for `sync_cell_widths` to visit.
        for row in &mut t.rows {
            for w in row.props.w_before.iter_mut().chain(&mut row.props.w_after) {
                *w *= k;
            }
        }
    }
    sync_cell_widths(t);
    let caret = t.cell_at_grid(r, at).unwrap_or(c);
    fix_caret(s, &tp, r, caret)
}

/// The path prefix of cell (`r`, `c`) of the table at `tp`.
fn cell_prefix(tp: &Path, r: usize, c: usize) -> Vec<u32> {
    tp.0.iter().copied().chain([r as u32, c as u32]).collect()
}

/// The text under each path prefix (a cell, a row or a whole table): from its first paragraph's
/// start to its last paragraph's end. Prefixes without paragraphs are left out.
fn text_spans(s: &Session, story: StoryRef, prefixes: &[Vec<u32>]) -> Vec<(Pos, Pos)> {
    let paths = s.doc.para_paths(story);
    prefixes
        .iter()
        .filter_map(|pre| {
            let mut inside = paths.iter().filter(|p| p.0.starts_with(pre));
            let first = inside.next()?.clone();
            let last = inside.next_back().cloned().unwrap_or_else(|| first.clone());
            let end = s.doc.para(story, &last).map_or(0, Paragraph::len);
            Some((Pos { story, path: first, off: 0 }, Pos { story, path: last, off: end }))
        })
        .collect()
}

/// Before a table deletion removes the text `spans`: refuse when that deletes a content control
/// locked against deletion or edits content locked against editing (#1329). With Track Changes
/// on, text not yet deleted is marked deleted instead and the structure stays (like Word deleting
/// a table with tracking on; the caller marks the rows or cells deleted with it), returning the
/// result. With no text at all (an empty table, or one whose deletion was accepted) there is
/// nothing for Reject All to restore and the structure goes as without tracking; with only text
/// already marked deleted, nothing changes (removing it would lose what Reject All restores).
fn guard_delete(s: &mut Session, spans: &[(Pos, Pos)]) -> Result<Option<Value>, CmdError> {
    for (a, b) in spans {
        super::controls::check_delete(s, a, b)?;
    }
    if !s.doc.settings.track_changes {
        return Ok(None);
    }
    if !spans.iter().any(|(a, b)| has_text(s, a, b, true)) {
        if spans.iter().any(|(a, b)| has_text(s, a, b, false)) {
            let msg = "The table's text is already marked deleted; accept or reject the change first.";
            s.status = msg.to_string();
            return Err(CmdError::Failed(msg.to_string()));
        }
        return Ok(None);
    }
    let rid = super::new_revision(s, RevisionKind::Delete);
    for (a, b) in spans.iter().rev() {
        super::track_delete_as(s, a, b, rid)?;
    }
    if let Some((a, _)) = spans.first() {
        s.sel = Selection::caret(s.doc.clamp(a));
    }
    sel_result(s).map(Some)
}

/// Whether `a..b` holds text: any text, or (`live`) text that isn't a tracked deletion.
fn has_text(s: &Session, a: &Pos, b: &Pos, live: bool) -> bool {
    s.doc.paths_between(a, b).iter().any(|path| {
        let Some(p) = s.doc.para(a.story, path) else { return false };
        let from = if *path == a.path { a.off } else { 0 };
        let to = if *path == b.path { b.off } else { p.len() };
        p.run_ranges().any(|(r, c)| (!live || c.del.is_none()) && r.end > from && r.start < to && !r.is_empty())
    })
}

fn delete_cells(s: &mut Session, _: &Value) -> CmdResult {
    let (tp, r, c) = cell(s)?;
    let cells = selected_cells(s);
    let prefixes: Vec<Vec<u32>> = cells.iter().map(|&(r, c)| cell_prefix(&tp, r, c)).collect();
    let spans = text_spans(s, s.sel.focus.story, &prefixes);
    if let Some(done) = guard_delete(s, &spans)?
        && track_deleted_cells(s, &tp, &cells)?
    {
        return Ok(done);
    }
    let t = s.doc.table_mut(s.sel.focus.story, &tp)?;
    for (rr, cc) in cells.into_iter().rev() {
        if let Some(row) = t.rows.get_mut(rr)
            && cc < row.cells.len()
        {
            let span = row.cells.remove(cc).span();
            row.props.grid_after = row.props.grid_after.saturating_add(span as u32).min(doc4me_doc::table::MAX_COLS as u32);
        }
    }
    t.rows.retain(|r| !r.cells.is_empty());
    if t.rows.is_empty() {
        return remove_table(s, &tp);
    }
    sync_cell_widths(t);
    fix_caret(s, &tp, r, c)
}

fn del_row(s: &mut Session, _: &Value) -> CmdResult {
    let (tp, r, _) = cell(s)?;
    let rows: std::collections::BTreeSet<usize> = selected_cells(s).into_iter().map(|x| x.0).collect();
    let story = s.sel.focus.story;
    let Some(t) = s.doc.table(story, &tp) else { return Err(CmdError::Failed("no table".into())) };
    if rows.len() >= t.rows.len() {
        return del_table(s, &Value::Null);
    }
    let prefixes: Vec<Vec<u32>> = rows.iter().map(|&r| tp.0.iter().copied().chain([r as u32]).collect()).collect();
    let spans = text_spans(s, story, &prefixes);
    if guard_delete(s, &spans)?.is_some() {
        return track_deleted_rows(s, &tp, &rows);
    }
    let t = s.doc.table_mut(story, &tp)?;
    for rr in rows.iter().rev() {
        t.delete_row(*rr);
    }
    fix_caret(s, &tp, r, 0)
}

fn del_col(s: &mut Session, _: &Value) -> CmdResult {
    let (tp, r, c) = cell(s)?;
    let cells = selected_cells(s);
    let story = s.sel.focus.story;
    let Some(t) = s.doc.table(story, &tp) else { return Err(CmdError::Failed("no table".into())) };
    let ncols = t.cols();
    if ncols <= 1 {
        return del_table(s, &Value::Null);
    }
    // A short row can end before the selection does, and a merged cell can reach past it.
    // Delete only the columns both occupied by selected cells and in the selected range.
    let mut cols = std::collections::BTreeSet::new();
    for &(rr, cc) in &cells {
        let g = t.grid_col(rr, cc);
        let span = t.rows.get(rr).and_then(|x| x.cells.get(cc)).map_or(1, doc4me_doc::Cell::span);
        cols.extend(g..g.saturating_add(span).min(ncols));
    }
    // A merged cell reaches past the selected columns: a column in which a row with selected
    // cells has another, unselected cell stays.
    let selected_rows: std::collections::BTreeSet<usize> = cells.iter().map(|x| x.0).collect();
    cols.retain(|g| {
        selected_rows.iter().all(|&rr| {
            t.rows.get(rr).is_none_or(|row| {
                (0..row.cells.len()).all(|cc| {
                    let from = t.grid_col(rr, cc);
                    let to = from.saturating_add(row.cells.get(cc).map_or(1, doc4me_doc::Cell::span));
                    !(from..to).contains(g) || cells.contains(&(rr, cc))
                })
            })
        })
    });
    if cols.is_empty() {
        cols.insert(t.grid_col(r, c));
    }
    if cols.len() >= ncols {
        return del_table(s, &Value::Null);
    }
    // The cells that go with those columns: a merged cell that also spans a kept column just
    // narrows, keeping its text.
    let mut prefixes = Vec::new();
    let mut whole = Vec::new();
    for (rr, row) in t.rows.iter().enumerate() {
        for (cc, x) in row.cells.iter().enumerate() {
            let g = t.grid_col(rr, cc);
            let mut covered = g..g.saturating_add(x.span()).min(ncols);
            if !covered.is_empty() && covered.all(|k| cols.contains(&k)) {
                prefixes.push(cell_prefix(&tp, rr, cc));
                whole.push((rr, cc));
            }
        }
    }
    let spans = text_spans(s, story, &prefixes);
    if let Some(done) = guard_delete(s, &spans)?
        && track_deleted_cells(s, &tp, &whole)?
    {
        return Ok(done);
    }
    let t = s.doc.table_mut(story, &tp)?;
    for g in cols.iter().rev() {
        t.delete_col(*g);
    }
    // Rows left without cells are dropped; if that was every row, no table is left.
    if t.rows.is_empty() {
        return remove_table(s, &tp);
    }
    fix_caret(s, &tp, r, c.saturating_sub(1))
}

fn del_table(s: &mut Session, _: &Value) -> CmdResult {
    let (tp, _, _) = cell(s)?;
    let spans = text_spans(s, s.sel.focus.story, std::slice::from_ref(&tp.0));
    if guard_delete(s, &spans)?.is_some() {
        let n = s.doc.table(s.sel.focus.story, &tp).map_or(0, |t| t.rows.len());
        return track_deleted_rows(s, &tp, &(0..n).collect());
    }
    remove_table(s, &tp)
}

fn remove_table(s: &mut Session, tp: &Path) -> CmdResult {
    let story = s.sel.focus.story;
    s.doc.remove_block(story, tp)?;
    s.table_selection = None;
    s.sel = Selection::caret(s.doc.clamp(&Pos { story, path: tp.clone(), off: 0 }));
    sel_result(s)
}

fn merge(s: &mut Session, _: &Value) -> CmdResult {
    let (tp, _, _) = cell(s)?;
    let cells = selected_cells(s);
    if cells.len() < 2 {
        return Err(CmdError::Failed("select two or more cells to merge".into()));
    }
    let story = s.sel.focus.story;
    let (r0, r1) = (cells.iter().map(|x| x.0).min().unwrap_or(0), cells.iter().map(|x| x.0).max().unwrap_or(0));
    let t = s.doc.table_mut(story, &tp)?;
    let cols = grid_columns(t, &cells);
    let g0 = cols.first().copied().unwrap_or(0);
    let g1 = cols.last().copied().unwrap_or(g0);
    for r in r0..=r1 {
        for g in g0..=g1 {
            if let Some(c) = t.cell_at_grid(r, g)
                && !cells.contains(&(r, c))
            {
                return Err(CmdError::Params("select a rectangle of complete cells to merge".into()));
            }
        }
    }
    let c0 = t.cell_at_grid(r0, g0).unwrap_or(0);
    t.merge(r0, r1, g0, g1);
    fix_caret(s, &tp, r0, c0)
}

/// The selected cells as Split Cells sees them: one (top row, grid column) per cell, a vertically
/// merged cell once.
fn split_targets(t: &Table, cells: &[(usize, usize)]) -> Vec<(usize, usize)> {
    let mut v: Vec<_> = cells
        .iter()
        .filter(|&&(r, c)| t.rows.get(r).is_some_and(|row| c < row.cells.len()))
        .map(|&(r, c)| (super::table_draw::vgroup(t, r, c).0, t.grid_col(r, c)))
        .collect();
    v.sort_unstable();
    v.dedup();
    v
}

/// What the Split Cells dialog starts from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SplitInfo {
    /// The selected cells, a vertically merged cell counted once.
    pub cells: usize,
    /// The selected rows.
    pub rows: usize,
    /// The most cells selected in one row.
    pub per_row: usize,
    /// The rows a single selected cell covers (more than 1 when it is merged down).
    pub height: usize,
    /// The grid columns a single selected cell covers.
    pub span: usize,
}

/// The selection as Split Cells sees it; none outside a table.
pub fn split_info(s: &Session) -> Option<SplitInfo> {
    let (tp, _, _) = cell(s).ok()?;
    let t = s.doc.table(s.sel.focus.story, &tp)?;
    let selected = selected_cells(s);
    let targets = split_targets(t, &selected);
    let mut per_row = std::collections::BTreeMap::<usize, usize>::new();
    for (r, _) in &selected {
        *per_row.entry(*r).or_default() += 1;
    }
    let (height, span) = match targets.as_slice() {
        [(top, grid)] => t
            .cell_at_grid(*top, *grid)
            .map(|c| {
                let (a, b) = super::table_draw::vgroup(t, *top, c);
                (b.saturating_sub(a) + 1, t.rows.get(*top).and_then(|row| row.cells.get(c)).map_or(1, |c| c.span()))
            })
            .unwrap_or((1, 1)),
        _ => (1, 1),
    };
    Some(SplitInfo { cells: targets.len().max(1), rows: per_row.len().max(1), per_row: per_row.values().copied().max().unwrap_or(1), height, span })
}

fn split_cells(s: &mut Session, v: &Value) -> CmdResult {
    let cols = p::u64(v, "columns").unwrap_or(2).clamp(1, doc4me_doc::table::MAX_COLS as u64) as usize;
    let rows = p::u64(v, "rows").unwrap_or(1).clamp(1, 63) as usize;
    let mut cells = selected_cells(s);
    // One merged cell is one cell, wherever in it the selection is: there is nothing to merge.
    let several = split_info(s).is_some_and(|i| i.cells > 1);
    if several && p::bool(v, "mergeFirst").unwrap_or(true) {
        let row_count = cells.iter().map(|(r, _)| *r).collect::<std::collections::BTreeSet<_>>().len();
        if rows > row_count {
            return Err(CmdError::Params(format!("The number must be between 1 and {row_count}.")));
        }
        merge(s, &json!({}))?;
        cells.clear();
    }
    let (tp, r, c) = cell(s)?;
    let t = s.doc.table_mut(s.sel.focus.story, &tp)?;
    if cells.is_empty() {
        cells.push((r, c));
    }
    let mut targets: Vec<_> = split_targets(t, &cells).into_iter().map(|(top, grid)| (grid, top)).collect();
    targets.sort_unstable();
    if targets.len() > 1 && rows > 1 {
        return Err(CmdError::Params("choose Merge before splitting to split several cells into rows".into()));
    }
    let (first_grid, first_row) = targets.first().copied().unwrap_or((t.grid_col(r, c), r));
    // Work from right to left so refining the grid never shifts a later target.
    for (grid, top) in targets.into_iter().rev() {
        split_cell_parts(t, top, grid, cols, rows)?;
    }
    sync_cell_widths(t);
    let caret = t.cell_at_grid(first_row, first_grid).unwrap_or(c);
    fix_caret(s, &tp, first_row, caret)
}

fn split_cell_parts(t: &mut Table, top: usize, grid: usize, cols: usize, rows: usize) -> Result<(), CmdError> {
    use doc4me_doc::props::VMerge;
    let c = t.cell_at_grid(top, grid).ok_or_else(|| CmdError::Failed("the cell has no grid column".into()))?;
    let (_, mut bottom) = super::table_draw::vgroup(t, top, c);
    let span = t.rows[top].cells[c].span();
    let merged = t.rows[top].cells[c].props.vmerge != VMerge::None;
    if merged {
        for r in top..=bottom {
            let cell = t.cell_at_grid(r, grid).and_then(|i| t.rows[r].cells.get(i));
            if cell.is_none_or(|cell| cell.span() != span || (r == top && cell.props.vmerge != VMerge::Restart)) {
                return Err(CmdError::Disabled("repair the inconsistent vertical merge before splitting it".into()));
            }
        }
    }
    if rows > 1 && bottom == top && !merged {
        if t.rows.len() + rows - 1 > doc4me_doc::table::MAX_ROWS {
            return Err(CmdError::Params("too many table rows".into()));
        }
        if !t.rows[top].controls.open.is_empty() || t.rows[top].controls.close != 0 {
            return Err(CmdError::Disabled("move the enclosing row control before splitting into rows".into()));
        }
        for r in top + 1..top + rows {
            t.insert_row(r, top);
            for (i, cell) in t.rows[r].cells.iter_mut().enumerate() {
                cell.props.vmerge = if i == c { VMerge::None } else { VMerge::Continue };
            }
        }
        for (i, cell) in t.rows[top].cells.iter_mut().enumerate() {
            if i != c && cell.props.vmerge == VMerge::None {
                cell.props.vmerge = VMerge::Restart;
            }
        }
        bottom = top + rows - 1;
    }
    let height = bottom - top + 1;
    if rows > height {
        return Err(CmdError::Params(format!("The number must be between 1 and {height}.")));
    }
    if !height.is_multiple_of(rows) {
        return Err(CmdError::Params(format!("The number must be a divisor of {height}.")));
    }
    // One cell stays as it is, merged rows included.
    if cols == 1 && rows == 1 {
        return Ok(());
    }
    let group_height = height / rows;
    for r in top..=bottom {
        let ci = t.cell_at_grid(r, grid).ok_or_else(|| CmdError::Failed("the merged cell has no grid column".into()))?;
        let count = t.rows[r].cells.len();
        t.split_cell(r, ci, cols);
        if t.rows[r].cells.len() != count + cols - 1 {
            return Err(CmdError::Params("too many table grid columns for an equal split".into()));
        }
        let merge = if group_height == 1 {
            VMerge::None
        } else if (r - top).is_multiple_of(group_height) {
            VMerge::Restart
        } else {
            VMerge::Continue
        };
        for cell in t.rows[r].cells.iter_mut().skip(ci).take(cols) {
            cell.props.vmerge = merge;
        }
    }
    Ok(())
}

fn split_table(s: &mut Session, _: &Value) -> CmdResult {
    let (tp, r, _) = cell(s)?;
    if r == 0 {
        return Err(CmdError::Failed("can't split at the first row".into()));
    }
    let story = s.sel.focus.story;
    let t = s.doc.table_mut(story, &tp)?;
    // A vertical merge or row control across the cut ends above it and starts again below.
    let tail = t.split_off(r);
    let after = tp.with_last(tp.last() + 1);
    s.doc.insert_block(story, &after, Block::Para(Paragraph::new()))?;
    s.doc.insert_block(story, &after.with_last(after.last() + 1), Block::Table(tail))?;
    s.sel = Selection::caret(Pos { story, path: after, off: 0 });
    sel_result(s)
}

fn in_body_table(s: &Session) -> Option<&'static str> {
    let top = s.sel.focus.story == doc4me_doc::StoryRef::Body && cell(s).is_ok_and(|(tp, _, _)| tp.0.len() == 1);
    if top { None } else { Some("the cursor isn't in a table") }
}

/// The caption above the table said again over each further page of it, or not any more.
fn continued_caption(s: &mut Session, v: &Value) -> CmdResult {
    let (tp, _, _) = cell(s)?;
    let now = s.doc.table(s.sel.focus.story, &tp).and_then(|t| t.props.continued_caption.clone());
    let suffix = match v.get("suffix") {
        None | Some(Value::Null) => None,
        Some(Value::String(w)) => Some(w.chars().filter(|c| !c.is_control()).take(200).collect::<String>().trim().to_string()),
        Some(_) => return Err(CmdError::Params("`suffix` must be text".into())),
    };
    let on = p::bool(v, "value").unwrap_or(suffix.is_some() || now.is_none());
    let set = on.then(|| suffix.or(now).unwrap_or_default());
    with_table(s, |t| t.props.continued_caption = set.clone())?;
    Ok(json!({"on": set.is_some(), "suffix": set}))
}

fn repeat_header(s: &mut Session, v: &Value) -> CmdResult {
    let (tp, _, _) = cell(s)?;
    let rows: std::collections::BTreeSet<_> = selected_cells(s).into_iter().map(|(r, _)| r).collect();
    let t = s.doc.table(s.sel.focus.story, &tp).ok_or_else(|| CmdError::Disabled("no table".into()))?;
    let first = rows.first().copied().ok_or_else(|| CmdError::Disabled("no rows selected".into()))?;
    let on = p::bool(v, "value").unwrap_or(!rows.iter().all(|r| t.rows.get(*r).is_some_and(|r| r.props.header)));
    if on && t.rows.iter().take(first).any(|r| !r.props.header) {
        return Err(CmdError::Disabled("repeat the first row and consecutive rows beneath it".into()));
    }
    with_table(s, |t| {
        for (r, row) in t.rows.iter_mut().enumerate() {
            if rows.contains(&r) || (!on && r >= first) {
                row.props.header = on;
            }
        }
    })
}

pub(crate) fn paint_border(s: &mut Session, v: &Value) -> CmdResult {
    if !["page", "x0", "y0", "x1", "y1"].iter().any(|k| v.get(k).is_some()) {
        return borders(s, v);
    }
    let page = p::u64(v, "page").and_then(|n| usize::try_from(n).ok()).ok_or_else(|| CmdError::Params("`page` is required".into()))?;
    let (x0, y0, x1, y1) = (p::req_f32(v, "x0")?, p::req_f32(v, "y0")?, p::req_f32(v, "x1")?, p::req_f32(v, "y1")?);
    let (dx, dy) = ((x1 - x0).abs(), (y1 - y0).abs());
    let click = dx < 3.0 && dy < 3.0;
    let horizontal = dx >= dy;
    if !click && dx.min(dy) > 3.0 {
        return Err(CmdError::Params("paint a horizontal or vertical border".into()));
    }
    let layout = s.layout();
    let pg = layout.pages.get(page).ok_or_else(|| CmdError::Params(format!("no page {page}")))?;
    let mut hits = Vec::new();
    for it in pg.items.iter().chain(&pg.header).chain(&pg.footer) {
        let doc4me_layout::Placed::Cell { rect, table, story, row, cell, covered: false, .. } = it else { continue };
        for (side, at, a, b) in [
            (0, rect.y, rect.x, rect.right()),
            (1, rect.right(), rect.y, rect.bottom()),
            (2, rect.bottom(), rect.x, rect.right()),
            (3, rect.x, rect.y, rect.bottom()),
        ] {
            let h = side % 2 == 0;
            let (line, lo, hi) = if h { ((y0 + y1) / 2.0, x0.min(x1), x0.max(x1)) } else { ((x0 + x1) / 2.0, y0.min(y1), y0.max(y1)) };
            let distance = (at - line).abs();
            let overlaps = if click { lo >= a - 3.0 && hi <= b + 3.0 } else { hi.min(b) - lo.max(a) > 0.5 };
            if (click || h == horizontal) && distance <= 3.0 && overlaps {
                hits.push((distance, table.clone(), *story, *row, *cell, side));
                if hits.len() > 4096 {
                    return Err(CmdError::Params("paint a shorter border stroke".into()));
                }
            }
        }
    }
    hits.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| b.1.0.len().cmp(&a.1.0.len())));
    let (_, table, story, _, _, _) = hits.first().cloned().ok_or_else(|| CmdError::Failed("no table border within 3 pt of the stroke".into()))?;
    if click {
        hits.truncate(1);
    }
    let saved = (s.sel.clone(), s.table_selection.clone());
    let mut count = 0;
    for (_, tp, st, row, cell, side) in hits {
        if tp != table || st != story {
            continue;
        }
        s.sel.focus.story = story;
        set_cell_selection(s, &tp, std::collections::BTreeSet::from([(row, cell)]), false)?;
        let mut params = v.clone();
        params["kind"] = json!(["top", "right", "bottom", "left"].get(side).copied().unwrap_or("top"));
        params["scope"] = json!("selection");
        borders(s, &params)?;
        count += 1;
    }
    (s.sel, s.table_selection) = saved;
    Ok(json!({"paintedEdges":count}))
}

/// Whether the selection is inside one table: both its ends in cells of the same table, or whole cells of the
/// caret's table (a selected cell that starts with a nested table has one end in that table).
pub(crate) fn in_one_table(s: &Session) -> bool {
    if s.selected_table_cells().is_some() {
        return true;
    }
    matches!((s.sel.anchor.path.cell(), s.sel.focus.path.cell()), (Some((a, ..)), Some((b, ..))) if a == b) && s.sel.anchor.story == s.sel.focus.story
}

/// Shade the selected cells (`para.shading` with cells selected).
pub(crate) fn shade_cells(s: &mut Session, color: Option<Rgb>) -> CmdResult {
    with_cells(s, |cl| cl.props.shading = color)
}

pub(crate) fn borders(s: &mut Session, v: &Value) -> CmdResult {
    let kind = p::str(v, "kind").unwrap_or("all");
    if !["all", "outside", "inside", "insideHorizontal", "insideVertical", "none", "top", "bottom", "left", "right", "diagDown", "diagUp"]
        .contains(&kind)
    {
        return Err(CmdError::Params(format!("unknown border kind `{kind}`")));
    }
    let style = p::str(v, "style").unwrap_or("single");
    if !["single", "double", "dotted", "dashed", "thick", "triple", "dotDash", "wave", "none", "nil"].contains(&style) {
        return Err(CmdError::Params(format!("unknown border style `{style}`")));
    }
    let scope = p::str(v, "scope");
    if scope.is_some_and(|v| !["selection", "table"].contains(&v)) {
        return Err(CmdError::Params("border scope must be selection or table".into()));
    }
    let none = Border { style: BorderStyle::None, width: 0.0, color: None, space: 0.0 };
    let style = BorderStyle::from_ooxml(style);
    let b = if style == BorderStyle::None {
        none
    } else {
        Border { style, width: p::f32(v, "width").unwrap_or(0.5).clamp(0.25, 6.0), color: p::str(v, "color").and_then(Rgb::parse), space: 0.0 }
    };
    // The diagonals belong to the cells themselves, and go when every one of them has it.
    if let Some(down) = matches!(kind, "diagDown" | "diagUp").then_some(kind == "diagDown") {
        let (tp, _, _) = cell(s)?;
        let t = s.doc.table(s.sel.focus.story, &tp).ok_or_else(|| CmdError::Disabled("the cursor isn't in a table".into()))?;
        let cells = if scope == Some("table") {
            t.rows.iter().enumerate().flat_map(|(r, row)| (0..row.cells.len()).map(move |c| (r, c))).collect()
        } else {
            selected_cells(s)
        };
        let has = |c: &doc4me_doc::Cell| if down { c.props.diag_down } else { c.props.diag_up }.is_some_and(|b| b.is_visible());
        let all = cells.iter().filter_map(|(r, c)| t.rows.get(*r)?.cells.get(*c)).all(has);
        let line = (!all && style != BorderStyle::None).then_some(b);
        return with_table(s, |t| {
            for (r, c) in cells {
                if let Some(c) = t.rows.get_mut(r).and_then(|r| r.cells.get_mut(c)) {
                    *(if down { &mut c.props.diag_down } else { &mut c.props.diag_up }) = line;
                }
            }
        });
    }
    // `selection` names the cells, even when they are all of the table: lines on their inside and
    // outside are then set apart, and a line already there stays.
    let whole = scope == Some("table") || (scope.is_none() && s.selected_table_cells().map_or(s.sel.is_collapsed(), |t| t.whole_table));
    let cells: std::collections::BTreeSet<(usize, usize)> = selected_cells(s).into_iter().collect();
    with_table(s, |t| {
        // DOCX left/right are logical start/end in a mirrored table. Commands and pointer
        // coordinates name the visible edge on the page.
        let kind = match (kind, t.props.bidi_visual) {
            ("left", true) => "right",
            ("right", true) => "left",
            _ => kind,
        };
        if kind == "none" {
            for (r, c) in &cells {
                if let Some(c) = t.rows.get_mut(*r).and_then(|row| row.cells.get_mut(*c)) {
                    (c.props.diag_down, c.props.diag_up) = (None, None);
                }
            }
        }
        if !whole {
            selection_borders(t, &cells, kind, b, none);
            return;
        }
        let mut cur = t.props.borders.unwrap_or_default();
        match kind {
            "all" => cur = Borders::all(b),
            "none" => cur = Borders::all(none),
            "outside" => {
                cur.top = Some(b);
                cur.bottom = Some(b);
                cur.left = Some(b);
                cur.right = Some(b);
                cur.between = Some(none);
                cur.inside_v = Some(none);
            }
            "inside" => {
                cur.between = Some(b);
                cur.inside_v = Some(b);
                cur.top = Some(none);
                cur.bottom = Some(none);
                cur.left = Some(none);
                cur.right = Some(none);
            }
            "insideHorizontal" => cur.between = Some(b),
            "insideVertical" => cur.inside_v = Some(b),
            "top" => cur.top = Some(b),
            "bottom" => cur.bottom = Some(b),
            "left" => cur.left = Some(b),
            "right" => cur.right = Some(b),
            _ => {}
        }
        t.props.borders = Some(cur);
        if ["all", "none", "outside", "inside"].contains(&kind) {
            for r in &mut t.rows {
                // A row's own borders (`w:tblPrEx`) go with its cells', or they would stay.
                if let Some(x) = &mut r.props.exceptions {
                    x.borders = None;
                }
                for c in &mut r.cells {
                    c.props.borders = None;
                    if kind == "none" {
                        (c.props.diag_down, c.props.diag_up) = (None, None);
                    }
                }
            }
        } else {
            let all = t.rows.iter().enumerate().flat_map(|(r, row)| (0..row.cells.len()).map(move |c| (r, c))).collect();
            selection_borders(t, &all, kind, b, none);
        }
    })
}

fn set_border_edge(borders: &mut Borders, side: usize, border: Border) {
    match side {
        0 => borders.top = Some(border),
        1 => borders.right = Some(border),
        2 => borders.bottom = Some(border),
        3 => borders.left = Some(border),
        _ => {}
    }
}

/// Update selected edges and the other side of each shared edge. Other cell edges retain their
/// direct formatting, and an explicit nil on both sides prevents style borders reappearing.
fn selection_borders(t: &mut Table, cells: &std::collections::BTreeSet<(usize, usize)>, kind: &str, b: Border, none: Border) {
    let (Some(&(r0, _)), Some(&(r1, _))) = (cells.first(), cells.last()) else { return };
    let mut g0 = t.grid.len();
    let mut g1 = 0;
    for &(r, c) in cells {
        let start = t.grid_col(r, c);
        g0 = g0.min(start);
        g1 = g1.max(start.saturating_add(t.rows.get(r).and_then(|r| r.cells.get(c)).map_or(1, doc4me_doc::Cell::span)));
    }
    for &(r, c) in cells {
        let Some(cell) = t.rows.get(r).and_then(|r| r.cells.get(c)) else { continue };
        let left = t.grid_col(r, c);
        let right = left.saturating_add(cell.span());
        // Above and below, a row that skips the selected grid columns leaves a gap in the block; a
        // row's first and last cells are on its edge too when the row itself skips columns.
        let beyond =
            |rr: Option<usize>| !rr.is_some_and(|rr| (left..right).any(|g| t.cell_at_grid(rr, g).is_some_and(|cc| cells.contains(&(rr, cc)))));
        let last = t.rows.get(r).map_or(0, |row| row.cells.len().saturating_sub(1));
        let outer = [r == r0 || beyond(r.checked_sub(1)), right == g1 || c >= last, r == r1 || beyond(r.checked_add(1)), left == g0 || c == 0];
        for (side, outside) in outer.into_iter().enumerate() {
            let edge = match kind {
                "all" => Some(b),
                "none" => Some(none),
                "outside" => Some(if outside { b } else { none }),
                "inside" => Some(if outside { none } else { b }),
                "insideHorizontal" if side.is_multiple_of(2) && !outside => Some(b),
                "insideVertical" if !side.is_multiple_of(2) && !outside => Some(b),
                "top" if side == 0 && outside => Some(b),
                "right" if side == 1 && outside => Some(b),
                "bottom" if side == 2 && outside => Some(b),
                "left" if side == 3 && outside => Some(b),
                _ => None,
            };
            let Some(edge) = edge else { continue };
            let mut neighbours = Vec::new();
            if side == 1 || side == 3 {
                let g = if side == 1 { Some(right) } else { left.checked_sub(1) };
                if let Some(cc) = g.and_then(|g| t.cell_at_grid(r, g)) {
                    neighbours.push((r, cc));
                }
            } else {
                let rr = if side == 0 { r.checked_sub(1) } else { r.checked_add(1) };
                if let Some(rr) = rr {
                    for g in left..right.min(t.grid.len()) {
                        if let Some(cc) = t.cell_at_grid(rr, g)
                            && neighbours.last() != Some(&(rr, cc))
                        {
                            neighbours.push((rr, cc));
                        }
                    }
                }
            }
            if let Some(cell) = t.rows.get_mut(r).and_then(|r| r.cells.get_mut(c)) {
                set_border_edge(cell.props.borders.get_or_insert_with(Borders::default), side, edge);
            }
            for (rr, cc) in neighbours {
                if !cells.contains(&(rr, cc))
                    && let Some(cell) = t.rows.get_mut(rr).and_then(|r| r.cells.get_mut(cc))
                {
                    set_border_edge(cell.props.borders.get_or_insert_with(Borders::default), (side + 2) % 4, edge);
                }
            }
        }
    }
}

pub(super) fn cell_text(c: &doc4me_doc::Cell) -> String {
    c.blocks.iter().filter_map(|b| b.as_para().map(|p| p.plain_text())).collect::<Vec<_>>().join("\n")
}

/// The language of the first non-empty paragraph in a cell, including its run and style.
fn cell_lang(doc: &doc4me_doc::Document, cell: &doc4me_doc::Cell) -> Option<String> {
    cell.blocks
        .iter()
        .filter_map(|block| block.as_para())
        .find(|para| !para.plain_text().trim().is_empty())
        .and_then(|para| super::para_lang(doc, para))
}

fn sort_table(s: &mut Session, v: &Value) -> CmdResult {
    let col = match v.get("column") {
        None => 0,
        Some(c) => c.as_u64().ok_or_else(|| CmdError::Params("`column` is a whole number from 0".into()))?,
    };
    let col = usize::try_from(col).map_err(|_| CmdError::Params("column is outside the table".into()))?;
    let desc = p::bool(v, "descending").unwrap_or(false);
    let header = p::bool(v, "header");
    let (tp, _, _) = cell(s)?;
    let t = s.doc.table(s.sel.focus.story, &tp).ok_or_else(|| CmdError::Disabled("no table".into()))?;
    if col >= t.cols() {
        return Err(CmdError::Params("column is outside the table".into()));
    }
    let selected: std::collections::BTreeSet<_> = selected_cells(s).into_iter().map(|(r, _)| r).collect();
    let range = if s.selected_table_cells().is_some() || !s.sel.is_collapsed() {
        (selected.first().copied().unwrap_or(0), selected.last().copied().unwrap_or(0).saturating_add(1))
    } else {
        (0, t.rows.len())
    };
    let default_lang = super::default_lang(s);
    let mut row_keys = Vec::with_capacity(t.rows.len());
    for row in &t.rows {
        let mut grid_col = row.props.grid_before as usize;
        let mut key = (String::new(), default_lang.clone());
        for cell in &row.cells {
            if col >= grid_col && col < grid_col.saturating_add(cell.span()) {
                key = (cell_text(cell), cell_lang(&s.doc, cell).or_else(|| default_lang.clone()));
                break;
            }
            grid_col = grid_col.saturating_add(cell.span());
        }
        row_keys.push(key);
    }
    let sort_lang = row_keys.iter().find(|(text, _)| !text.trim().is_empty()).and_then(|(_, lang)| lang.clone()).or(default_lang);
    if t.rows.iter().take(range.1).skip(range.0).flat_map(|r| &r.cells).any(|c| c.props.vmerge != doc4me_doc::props::VMerge::None) {
        return Err(CmdError::Disabled("split vertically merged cells before sorting their rows".into()));
    }
    with_table(s, move |t| {
        let prefix = t.rows.iter().take_while(|r| r.props.header).count();
        let skip = match header {
            Some(false) => 0,
            Some(true) => prefix.max(1),
            None => prefix,
        };
        let start = range.0.max(skip).min(range.1);
        let Some(body) = t.rows.get_mut(start..range.1) else { return };
        let header_flags: Vec<_> = body.iter().map(|r| r.props.header).collect();
        let mut keyed: Vec<_> =
            body.iter().cloned().enumerate().map(|(offset, row)| (row_keys.get(start + offset).cloned().unwrap_or_default(), row)).collect();
        keyed.sort_by(|((ka, lang_a), _), ((kb, lang_b), _)| {
            let a = super::table_formula::parse_number(ka, lang_a.as_deref());
            let b = super::table_formula::parse_number(kb, lang_b.as_deref());
            let order = match (a, b) {
                (Some(a), Some(b)) => a.total_cmp(&b),
                (Some(_), None) => std::cmp::Ordering::Less,
                (None, Some(_)) => std::cmp::Ordering::Greater,
                (None, None) => doc4me_doc::collate::collate(ka.trim(), kb.trim(), sort_lang.as_deref()),
            };
            if desc { order.reverse() } else { order }
        });
        for (slot, (_, row)) in body.iter_mut().zip(keyed) {
            *slot = row;
        }
        for (row, header) in body.iter_mut().zip(header_flags) {
            row.props.header = header;
        }
    })
}

/// Table Layout › Data › Convert to Text: the selected rows, or the whole table with the caret
/// in one cell, become paragraphs. Each row is one paragraph with its cells set apart by the
/// separator (a tab, a comma or another character); with `paragraph` each cell paragraph
/// stays a separate paragraph. The text keeps its formatting and objects, a table nested in a cell stays
/// a table, and rows above and below the selected ones stay a table each.
fn to_text(s: &mut Session, v: &Value) -> CmdResult {
    let (tp, _, _) = cell(s)?;
    let sep = text_separator(v)?;
    let story = s.sel.focus.story;
    let mut t = s.doc.table(story, &tp).cloned().ok_or_else(|| CmdError::Failed("no table".into()))?;
    // Several cells selected: their rows. A caret (or a selection inside one cell): every row.
    let cells = selected_cells(s);
    let (r0, r1) = match (cells.iter().map(|x| x.0).min(), cells.iter().map(|x| x.0).max()) {
        (Some(a), Some(b)) if cells.len() > 1 || s.selected_table_cells().is_some() => (a, b.min(t.rows.len().saturating_sub(1))),
        _ => (0, t.rows.len().saturating_sub(1)),
    };
    // `split_off` ends the vertical merges and row content controls that a cut crosses, and opens
    // them again (without their ids) below it.
    let mut tail = t.split_off(r1 + 1);
    let rows = t.split_off(r0).rows;
    t.controls.close = std::mem::take(&mut tail.controls.close);
    let mut blocks = Vec::new();
    if !t.rows.is_empty() {
        let mut head = Table { props: t.props.clone(), grid: t.grid.clone(), rows: std::mem::take(&mut t.rows), controls: Default::default() };
        head.controls.open = std::mem::take(&mut t.controls.open);
        blocks.push(Block::Table(head));
    }
    let text_from = blocks.len();
    for row in rows {
        row_to_text(row, sep, &mut blocks);
    }
    // Rows without cells (only from a damaged file) still leave a paragraph in their place.
    if blocks.len() == text_from {
        blocks.push(Block::Para(Paragraph::new()));
    }
    // The caret goes to the first converted paragraph (into a nested table when there is none).
    let caret = match blocks.iter().enumerate().skip(text_from).find(|(_, b)| matches!(b, Block::Para(_))) {
        Some((k, _)) => tp.with_last(tp.last() + k),
        None => Path(tp.with_last(tp.last() + text_from).0.into_iter().chain([0, 0, 0]).collect()),
    };
    if !tail.rows.is_empty() {
        tail.controls.close = std::mem::take(&mut t.controls.close);
        // A floating table keeps its position in the part above; the part below goes in the text
        // flow.
        if text_from > 0 {
            tail.props.float = None;
        }
        blocks.push(Block::Table(tail));
    }
    // A content control around the table keeps both ends: on the text where no table part is
    // left to carry them.
    let (open, close) = (std::mem::take(&mut t.controls.open), std::mem::take(&mut t.controls.close));
    match blocks.get_mut(text_from) {
        Some(Block::Para(p)) => {
            for (k, mut control) in open.into_iter().enumerate() {
                control.block = true;
                let start = doc4me_doc::InlineObject::ControlStart { control: Box::new(control) };
                p.insert_object(k * doc4me_doc::para::OBJ.len_utf8(), start, &Default::default())?;
            }
        }
        Some(Block::Table(x)) => {
            let inner = std::mem::replace(&mut x.controls.open, open);
            x.controls.open.extend(inner);
        }
        None => {}
    }
    match blocks.last_mut() {
        Some(Block::Para(p)) => {
            // The count is read from the file; at most 1,024 ends go onto the text.
            for _ in 0..close.min(1024) {
                let end = p.len();
                p.insert_object(end, doc4me_doc::InlineObject::ControlEnd, &Default::default())?;
            }
        }
        Some(Block::Table(x)) => x.controls.close = x.controls.close.saturating_add(close),
        None => {}
    }
    s.doc.remove_block(story, &tp)?;
    for (k, b) in blocks.into_iter().enumerate() {
        s.doc.insert_block(story, &tp.with_last(tp.last() + k), b)?;
    }
    s.sel = Selection::caret(s.doc.clamp(&Pos { story, path: caret, off: 0 }));
    s.table_selection = None;
    sel_result(s)
}

/// One row of Convert to Text as blocks: a paragraph per row (and per further paragraph in a
/// cell) with the cells set apart by `sep`, or each cell's blocks as they are without one.
fn row_to_text(row: doc4me_doc::Row, sep: Option<char>, out: &mut Vec<Block>) {
    let Some(sep) = sep else {
        for b in row.cells.into_iter().flat_map(|c| c.blocks) {
            out.push(match std::sync::Arc::unwrap_or_clone(b) {
                Block::Para(mut para) => {
                    para.section = None;
                    para.touch();
                    Block::Para(para)
                }
                other => other,
            });
        }
        return;
    };
    let mut line: Option<Paragraph> = None;
    for (ci, cell) in row.cells.into_iter().enumerate() {
        if ci > 0 {
            // The separator takes no formatting from the text before it.
            line.get_or_insert_with(Paragraph::new).append(Paragraph::with_text(sep.encode_utf8(&mut [0; 4]), Default::default()));
        }
        let mut first = true;
        for b in cell.blocks {
            match std::sync::Arc::unwrap_or_clone(b) {
                Block::Para(mut para) => {
                    para.section = None;
                    match line.as_mut() {
                        Some(p) if first => p.append(para),
                        _ => {
                            if let Some(done) = line.take() {
                                out.push(Block::Para(done));
                            }
                            para.touch();
                            line = Some(para);
                        }
                    }
                }
                other => {
                    // A nested table stays a table between the row's paragraphs.
                    if let Some(done) = line.take() {
                        out.push(Block::Para(done));
                    }
                    out.push(other);
                }
            }
            first = false;
        }
    }
    if let Some(done) = line {
        out.push(Block::Para(done));
    }
}

/// Table Layout › Data › Formula: inserts a formula field at the caret, evaluated now and again
/// by Update Field. What a formula can use is described in [`super::table_formula`]. A formula
/// that doesn't evaluate (an unknown function, a syntax error) is an error and inserts nothing.
fn formula(s: &mut Session, v: &Value) -> CmdResult {
    let (tp, r, c) = cell(s)?;
    let raw = p::str(v, "formula").unwrap_or("=SUM(ABOVE)");
    let t = s.doc.table(s.sel.focus.story, &tp).ok_or_else(|| CmdError::Failed("no table".into()))?;
    let default_lang = super::default_lang(s);
    let instr = auto_formula_instr(t, r, c, raw, default_lang.as_deref());
    let text = super::table_formula::evaluate_field_with(t, Some(&s.doc), default_lang.as_deref(), r, c, &instr)?;
    let props = s.typing_props();
    let at = s.sel.focus.clone();
    let end = s.doc.insert_object(
        &at,
        doc4me_doc::InlineObject::Field { instr: instr.clone(), result: text.clone(), locked: false, dirty: false, code: false, form: None },
        &props,
    )?;
    s.sel = Selection::caret(end);
    Ok(json!({"result": text, "formula": instr}))
}

/// A formula as a field stores it: upper case, with one leading `=`. The `\#` numeric picture and
/// the `\*` switches are kept as typed.
pub(crate) fn formula_instr(raw: &str) -> String {
    let body = raw.trim();
    let body = body.strip_prefix('=').unwrap_or(body);
    match super::table_formula::split_switch(body) {
        (formula, Some(switch)) => format!("={} {switch}", formula.trim().to_ascii_uppercase()),
        (formula, None) => format!("={}", formula.trim().to_ascii_uppercase()),
    }
}

/// A bare function name (`=SUM`, no parentheses) takes its direction from the cell: ABOVE when a
/// cell above holds a number, else LEFT.
fn auto_formula_instr(t: &Table, r: usize, c: usize, raw: &str, lang: Option<&str>) -> String {
    let instr = formula_instr(raw);
    let body = instr.strip_prefix('=').unwrap_or(&instr);
    if !body.contains('(') && matches!(body, "SUM" | "AVERAGE" | "COUNT" | "MAX" | "MIN" | "PRODUCT") {
        let g = t.grid_col(r, c);
        let has_above = (0..r).rev().any(|row| {
            t.cell_at_grid(row, g)
                .and_then(|ci| t.rows.get(row)?.cells.get(ci))
                .and_then(|cl| super::table_formula::cell_number_in(cl, lang))
                .is_some()
        });
        let dir = if has_above { "ABOVE" } else { "LEFT" };
        format!("={body}({dir})")
    } else {
        instr
    }
}

fn select_cells(s: &mut Session, tp: &Path, which: Option<(usize, Option<usize>)>) -> CmdResult {
    let story = s.sel.focus.story;
    let Some(t) = s.doc.table(story, tp) else { return sel_result(s) };
    let cells = t
        .rows
        .iter()
        .enumerate()
        .flat_map(|(r, row)| {
            row.cells
                .iter()
                .enumerate()
                .filter_map(move |(c, _)| which.is_none_or(|(rr, cc)| r == rr && cc.is_none_or(|cc| c == cc)).then_some((r, c)))
        })
        .collect();
    set_cell_selection(s, tp, cells, which.is_none())
}

/// Select All growing step by step inside a table: the caret's cell, its row, the table, then the
/// cell around a nested table. `None` outside a table (the whole story is next).
pub(crate) fn grow_select_all(s: &mut Session) -> Option<CmdResult> {
    let picked = s.selected_table_cells().map(|sel| (sel.story, sel.table.clone(), sel.cells.clone()));
    if let Some((story, tp, cells)) = picked.filter(|(story, ..)| *story == s.sel.focus.story) {
        let t = s.doc.table(story, &tp)?;
        let total: usize = t.rows.iter().map(|r| r.cells.len()).sum();
        if cells.len() >= total {
            // The whole table: the outer cell, or the story.
            let (outer, r, c) = tp.cell()?;
            return Some(select_cells(s, &outer, Some((r, Some(c)))));
        }
        let &(row, _) = cells.first()?;
        if cells.len() == 1 && t.rows.get(row).is_some_and(|r| r.cells.len() > 1) {
            return Some(select_cells(s, &tp, Some((row, None))));
        }
        return Some(select_cells(s, &tp, None));
    }
    let (a, b) = s.sel.ordered();
    let (tp, r, c) = a.path.cell()?;
    if b.path.cell() != Some((tp.clone(), r, c)) {
        return None;
    }
    Some(select_cells(s, &tp, Some((r, Some(c)))))
}

fn select_column(s: &mut Session, _: &Value) -> CmdResult {
    let (tp, r, c) = cell(s)?;
    let t = s.doc.table(s.sel.focus.story, &tp).ok_or_else(|| CmdError::Disabled("no table".into()))?;
    let start = t.grid_col(r, c);
    let stop = start.saturating_add(t.rows.get(r).and_then(|r| r.cells.get(c)).map_or(1, doc4me_doc::Cell::span));
    let mut cells = std::collections::BTreeSet::new();
    for (r, row) in t.rows.iter().enumerate() {
        for (c, cl) in row.cells.iter().enumerate() {
            let left = t.grid_col(r, c);
            if left < stop && left.saturating_add(cl.span()) > start {
                cells.insert((r, c));
            }
        }
    }
    set_cell_selection(s, &tp, cells, false)
}

/// The cell of the table at index `i` of paragraph path `p`, if the paragraph is in one there:
/// (the table's path, row, cell).
fn cell_in_path(p: &[u32], i: usize) -> Option<(Path, usize, usize)> {
    match (p.get(..=i), p.get(i + 1), p.get(i + 2)) {
        (Some(t), Some(r), Some(c)) if p.len() > i + 3 => Some((Path(t.to_vec()), *r as usize, *c as usize)),
        _ => None,
    }
}

/// Where row `r` of table `tp` starts and ends: its first cell's start and its last cell's end.
pub(super) fn row_ends(doc: &doc4me_doc::Document, story: StoryRef, tp: &Path, r: usize) -> Option<(Pos, Pos)> {
    let mut row = tp.0.clone();
    row.push(u32::try_from(r).ok()?);
    let mut paths = doc.para_paths(story).into_iter().filter(|q| q.0.starts_with(&row));
    let first = paths.next()?;
    let last = paths.next_back().unwrap_or_else(|| first.clone());
    let len = doc.para(story, &last).map_or(0, Paragraph::len);
    Some((Pos { story, path: first, off: 0 }, Pos { story, path: last, off: len }))
}

/// Select the cells of table `tp` in rows `rows` that reach into grid columns `left..right`.
fn select_block(s: &mut Session, tp: &Path, rows: (usize, usize), (left, right): (usize, usize)) -> CmdResult {
    let t = s.doc.table(s.sel.focus.story, tp).ok_or_else(|| CmdError::Failed("there's no table there".into()))?;
    let mut cells = std::collections::BTreeSet::new();
    for (r, row) in t.rows.iter().enumerate().take(rows.0.max(rows.1).saturating_add(1)).skip(rows.0.min(rows.1)) {
        for (c, cell) in row.cells.iter().enumerate() {
            let g = t.grid_col(r, c);
            if g < right && g.saturating_add(cell.span().max(1)) > left {
                cells.insert((r, c));
            }
        }
    }
    let whole = cells.len() == t.rows.iter().map(|r| r.cells.len()).sum::<usize>();
    set_cell_selection(s, tp, cells, whole)
}

/// The grid columns cell `c` of row `r` covers (start, end).
fn grid_span(t: &Table, r: usize, c: usize) -> (usize, usize) {
    let g = t.grid_col(r, c);
    (g, g.saturating_add(t.rows.get(r).and_then(|row| row.cells.get(c)).map_or(1, doc4me_doc::Cell::span).max(1)))
}

/// Extend the selection from its anchor to `to` the way Word does around tables: from one cell
/// into another of the same table it takes whole cells, the rectangle between them; between a
/// table's cell and text outside the table, whole rows, from the cell's row out to the table's
/// edge facing the other end. Where the selection really runs is kept ([`Session::sel_ends`]), so
/// extending it again goes on from there.
pub(crate) fn extend_selection(s: &mut Session, to: Pos) {
    let ends = Selection { anchor: s.sel.anchor.clone(), focus: to };
    s.sel = ends.clone();
    s.column = None;
    s.table_selection = None;
    widen(s, &ends);
    s.widened = (s.sel != ends || s.table_selection.is_some()).then(|| crate::session::Widened { sel: s.sel.clone(), ends });
}

/// Shift+Right (Shift+Left in right-to-left text) out of the cell the selection is in takes that
/// cell whole first, as Word does (its end-of-cell mark); the next press goes on into the next
/// cell. `ends` is where the selection ran before the step, `to` where the step went, `cells` the
/// whole cells selected before it. Whether it took the cell.
pub(crate) fn select_cell_first(s: &mut Session, ends: &Selection, to: &Pos, cells: Option<&crate::TableSelection>) -> bool {
    let (a, f) = (&ends.anchor, &ends.focus);
    if a.story != f.story || to.story != f.story || to <= f {
        return false;
    }
    // The innermost cell both ends are in.
    let mut cell = None;
    let mut i = 0;
    while let (Some(x), Some(y)) = (cell_in_path(&a.path.0, i), cell_in_path(&f.path.0, i)) {
        if x != y {
            break;
        }
        cell = Some(x);
        i += 3;
    }
    let Some((tp, r, c)) = cell else { return false };
    // Still in the cell, or that cell alone is already selected: nothing to take first.
    if f.path.0.get(..tp.0.len() + 2).is_some_and(|prefix| to.path.0.starts_with(prefix)) {
        return false;
    }
    let only = std::collections::BTreeSet::from([(r, c)]);
    if cells.is_some_and(|sel| sel.story == f.story && sel.table == tp && sel.cells == only) {
        return false;
    }
    if set_cell_selection(s, &tp, only, false).is_err() {
        return false;
    }
    s.widened = Some(crate::session::Widened { sel: s.sel.clone(), ends: s.sel.clone() });
    true
}

/// Widen the selection between `ends` (already `s.sel`) by Word's table rule (see
/// [`extend_selection`]).
fn widen(s: &mut Session, ends: &Selection) {
    let (a, f) = (&ends.anchor, &ends.focus);
    if a.story != f.story {
        return;
    }
    // Down through the tables both ends are in, one nesting level (three indexes) at a time.
    let mut i = 0;
    while let (Some(ab), Some(fb)) = (a.path.0.get(i), f.path.0.get(i)) {
        match (cell_in_path(&a.path.0, i), cell_in_path(&f.path.0, i)) {
            // The same cell: look inside it.
            (Some(x), Some(y)) if ab == fb && x == y => i += 3,
            // Two cells of one table: the rectangle between them.
            (Some((tp, ra, ca)), Some((_, rf, cf))) if ab == fb => {
                let cols = s.doc.table(a.story, &tp).map(|t| {
                    let ((g0, g1), (h0, h1)) = (grid_span(t, ra, ca), grid_span(t, rf, cf));
                    (g0.min(h0), g1.max(h1))
                });
                if let Some(cols) = cols {
                    // A table without paragraphs keeps the plain selection.
                    let _ = select_block(s, &tp, (ra, rf), cols);
                }
                return;
            }
            // Different blocks: an end in a table takes its whole row, out to the table's edge
            // facing the other end.
            (x, y) if ab != fb => {
                let forward = ab < fb;
                if let Some((tp, r, _)) = x
                    && let Some((start, end)) = row_ends(&s.doc, a.story, &tp, r)
                {
                    s.sel.anchor = if forward { start } else { end };
                }
                if let Some((tp, r, _)) = y
                    && let Some((start, end)) = row_ends(&s.doc, f.story, &tp, r)
                {
                    s.sel.focus = if forward { end } else { start };
                }
                return;
            }
            // One paragraph.
            _ => return,
        }
    }
}

pub(crate) fn set_cell_selection(s: &mut Session, tp: &Path, cells: std::collections::BTreeSet<(usize, usize)>, whole: bool) -> CmdResult {
    let story = s.sel.focus.story;
    let (Some(&(r0, c0)), Some(&(r1, c1))) = (cells.first(), cells.last()) else {
        return Err(CmdError::Disabled("the table has no cells".into()));
    };
    let mut first = tp.0.clone();
    first.extend([r0 as u32, c0 as u32]);
    let mut last = tp.0.clone();
    last.extend([r1 as u32, c1 as u32]);
    let paths = s.doc.para_paths(story);
    let a = paths.iter().find(|p| p.0.starts_with(&first)).cloned().ok_or_else(|| CmdError::Failed("the first cell has no paragraph".into()))?;
    let b = paths.iter().rfind(|p| p.0.starts_with(&last)).cloned().ok_or_else(|| CmdError::Failed("the last cell has no paragraph".into()))?;
    let off = s.doc.para(story, &b).map_or(0, Paragraph::len);
    s.sel = Selection { anchor: Pos { story, path: a, off: 0 }, focus: Pos { story, path: b, off } };
    s.column = None;
    s.table_selection = Some(std::sync::Arc::new(crate::TableSelection { sel: s.sel.clone(), story, table: tp.clone(), cells, whole_table: whole }));
    sel_result(s)
}

/// Copy the selected cells as a table, rather than flattening their paragraphs into text.
pub(crate) fn copy_selection(s: &Session) -> Result<Option<doc4me_doc::edit::Fragment>, CmdError> {
    let Some(sel) = s.selected_table_cells() else { return Ok(None) };
    let source = s.doc.table(sel.story, &sel.table).ok_or_else(|| CmdError::Disabled("no table selected".into()))?;
    let mut copied = source.clone();
    if !sel.whole_table {
        let mut start = source.grid.len();
        let mut stop = 0;
        for &(r, c) in &sel.cells {
            if let Some(cell) = source.rows.get(r).and_then(|r| r.cells.get(c)) {
                let g = source.grid_col(r, c);
                start = start.min(g);
                stop = stop.max(g.saturating_add(cell.span()).min(source.grid.len()));
            }
        }
        let grid =
            source.grid.get(start..stop).filter(|g| !g.is_empty()).ok_or_else(|| CmdError::Failed("the selection has no grid columns".into()))?;
        copied.grid = grid.to_vec();
        copied.rows.clear();
        for (r, row) in source.rows.iter().enumerate() {
            let mut out = row.clone();
            out.cells = row
                .cells
                .iter()
                .enumerate()
                .filter(|(c, _)| sel.cells.contains(&(r, *c)))
                .map(|(c, cell)| {
                    let mut copied = cell.clone();
                    let g = source.grid_col(r, c);
                    let previous_selected =
                        r.checked_sub(1).and_then(|rr| source.cell_at_grid(rr, g).map(|cc| sel.cells.contains(&(rr, cc)))).unwrap_or(false);
                    if cell.props.vmerge == doc4me_doc::props::VMerge::Continue && !previous_selected {
                        for rr in (0..r).rev() {
                            let origin = source.cell_at_grid(rr, g).and_then(|cc| source.rows.get(rr).and_then(|r| r.cells.get(cc)));
                            let Some(origin) = origin else { break };
                            if origin.props.vmerge == doc4me_doc::props::VMerge::Restart {
                                copied.blocks = origin.blocks.clone();
                                break;
                            }
                            if origin.props.vmerge != doc4me_doc::props::VMerge::Continue {
                                break;
                            }
                        }
                        copied.props.vmerge = doc4me_doc::props::VMerge::Restart;
                    }
                    copied
                })
                .collect();
            let Some((first, _)) = row.cells.iter().enumerate().find(|(c, _)| sel.cells.contains(&(r, *c))) else { continue };
            let last = row.cells.iter().enumerate().rfind(|(c, _)| sel.cells.contains(&(r, *c))).map_or(first, |(c, _)| c);
            out.props.grid_before = source.grid_col(r, first).saturating_sub(start) as u32;
            let end = source.grid_col(r, last).saturating_add(row.cells.get(last).map_or(1, doc4me_doc::Cell::span));
            out.props.grid_after = stop.saturating_sub(end) as u32;
            copied.rows.push(out);
        }
        copied.props.width_pct = None;
        copied.props.width = Some(copied.grid.iter().sum());
    }
    Ok(Some(s.doc.blocks_fragment(vec![Block::Table(copied)])))
}

/// Backspace with whole cells selected, as in Word: whole rows go like Delete Rows (every row: the
/// table), whole columns like Delete Columns. `None` for any other block of cells, and for a
/// single cell of a table with more (Backspace then clears them, as Delete does).
pub(crate) fn backspace_cells(s: &mut Session) -> Option<CmdResult> {
    let sel = s.selected_table_cells()?.clone();
    let t = s.doc.table(sel.story, &sel.table)?;
    let count: usize = t.rows.iter().map(|row| row.cells.len()).sum();
    if count > 1 && sel.cells.len() <= 1 {
        return None;
    }
    if sel.whole_table || sel.cells.len() >= count {
        return Some(remove_selected_table(s).and_then(|_| sel_result(s)));
    }
    let rows: std::collections::BTreeSet<usize> = sel.cells.iter().map(|(r, _)| *r).collect();
    let whole_rows = rows.iter().all(|r| t.rows.get(*r).is_some_and(|row| (0..row.cells.len()).all(|c| sel.cells.contains(&(*r, c)))));
    if whole_rows {
        return Some(del_row(s, &Value::Null));
    }
    (rows.len() == t.rows.len()).then(|| del_col(s, &Value::Null))
}

/// Marks the rows of the tables among `blocks` inserted under Track Changes, as Word does, so rejecting takes the
/// tables away and not only what is in them. `rev` is the revision of the text they come with, if it has one; the two
/// ends of a move are for text alone.
pub(crate) fn mark_rows_inserted(s: &mut Session, blocks: &mut [Block], rev: Option<u32>) {
    if !blocks.iter().any(|b| matches!(b, Block::Table(_))) {
        return;
    }
    let plain = rev.filter(|r| s.doc.revisions.get(*r as usize).is_some_and(|v| v.move_name.is_none()));
    let rid = plain.unwrap_or_else(|| super::new_revision(s, RevisionKind::Insert));
    for b in blocks {
        if let Block::Table(t) = b {
            t.rows.iter_mut().for_each(|row| row.props.ins = Some(rid));
        }
    }
}

/// The text of each explicitly selected cell, from the start of its first paragraph to the end of its last, in the
/// order of the document. The cells of a column aren't one run of the text: what is beside them lies between.
pub(crate) fn selected_cell_texts(s: &Session) -> Option<Vec<(Pos, Pos)>> {
    let sel = s.selected_table_cells()?;
    let prefix = sel.table.0.len();
    let mut texts: std::collections::BTreeMap<(u32, u32), (Pos, Pos)> = std::collections::BTreeMap::new();
    for (a, b) in s.table_text_ranges()? {
        let Some(cell) = a.path.0.get(prefix).copied().zip(a.path.0.get(prefix + 1).copied()) else { continue };
        texts.entry(cell).and_modify(|text| text.1 = b.clone()).or_insert((a, b));
    }
    Some(texts.into_values().collect())
}

/// Delete cell contents without joining adjacent cells or flattening the table.
pub(crate) fn clear_selection(s: &mut Session) -> Result<Option<Pos>, CmdError> {
    if s.selected_table_cells().is_none() {
        return Ok(None);
    }
    let Some(sel) = s.table_selection.clone() else { return Ok(None) };
    let prefix = sel.table.0.len();
    let mut ranges = std::collections::BTreeMap::new();
    let mut paragraphs = Vec::new();
    for path in s.doc.para_paths(sel.story) {
        if !path.0.starts_with(&sel.table.0) {
            continue;
        }
        let pair = path.0.get(prefix).zip(path.0.get(prefix + 1)).map(|(&r, &c)| (r as usize, c as usize));
        if let Some(pair) = pair.filter(|p| sel.cells.contains(p)) {
            let a = Pos { story: sel.story, path: path.clone(), off: 0 };
            let b = Pos { off: s.doc.para(sel.story, &path).map_or(0, Paragraph::len), ..a.clone() };
            ranges.entry(pair).and_modify(|r: &mut (Pos, Pos)| r.1 = b.clone()).or_insert((a.clone(), b.clone()));
            paragraphs.push((a, b));
        }
    }
    for (a, b) in ranges.values() {
        super::controls::check_delete(s, a, b)?;
    }
    if s.doc.settings.track_changes {
        for (a, b) in paragraphs.iter().rev() {
            super::track_delete(s, a, b)?;
        }
    } else {
        let t = s.doc.table_mut(sel.story, &sel.table)?;
        for &(r, c) in &sel.cells {
            if let Some(cell) = t.rows.get_mut(r).and_then(|r| r.cells.get_mut(c)) {
                let mut empty = Paragraph::new();
                if let Some(p) = cell.blocks.iter().rev().find_map(|b| b.as_para()) {
                    empty.props = p.props.clone();
                    empty.mark = p.mark.clone();
                }
                cell.blocks = vec![para_block(empty)];
            }
        }
    }
    let mut path = sel.table.0.clone();
    let (r, c) = sel.cells.first().copied().ok_or_else(|| CmdError::Disabled("no cells selected".into()))?;
    path.extend([r as u32, c as u32, 0]);
    let at = s.doc.clamp(&Pos { story: sel.story, path: Path(path), off: 0 });
    s.sel = Selection::caret(at.clone());
    s.table_selection = None;
    Ok(Some(at))
}

pub(crate) fn remove_selected_table(s: &mut Session) -> Result<Option<Pos>, CmdError> {
    let Some(sel) = s.selected_table_cells().filter(|t| t.whole_table).cloned() else { return Ok(None) };
    super::controls::check_delete(s, &sel.sel.anchor, &sel.sel.focus)?;
    take_table(s, sel.story, &sel.table).map(Some)
}

/// Take the table at `tp` out, as Cut does. With Track Changes on its text and its rows are marked
/// deleted instead, so accepting takes the table and rejecting leaves it as it was.
pub(crate) fn take_table(s: &mut Session, story: StoryRef, tp: &Path) -> Result<Pos, CmdError> {
    s.table_selection = None;
    s.sel = Selection::caret(s.doc.clamp(&Pos { story, path: tp.clone(), off: 0 }));
    let spans = text_spans(s, story, std::slice::from_ref(&tp.0));
    if guard_delete(s, &spans)?.is_some() {
        let n = s.doc.table(story, tp).map_or(0, |t| t.rows.len());
        track_deleted_rows(s, tp, &(0..n).collect())?;
    } else {
        remove_table(s, tp)?;
    }
    Ok(s.sel.focus.clone())
}

pub(crate) fn prepare_replacement(s: &mut Session) -> Result<(), CmdError> {
    let Some(sel) = s.selected_table_cells().filter(|t| t.whole_table).cloned() else { return Ok(()) };
    super::controls::check_delete(s, &sel.sel.anchor, &sel.sel.focus)?;
    let blocks = s.doc.container_mut(sel.story, &sel.table)?;
    let block = blocks.get_mut(sel.table.last()).ok_or_else(|| CmdError::Disabled("the selected table is gone".into()))?;
    *block = para_block(Paragraph::new());
    s.sel = Selection::caret(Pos { story: sel.story, path: sel.table, off: 0 });
    s.table_selection = None;
    Ok(())
}

fn text_separator(v: &Value) -> Result<Option<char>, CmdError> {
    match p::str(v, "separator").unwrap_or("tab") {
        "tab" => Ok(Some('\t')),
        "comma" => Ok(Some(',')),
        "paragraph" => Ok(None),
        "other" => {
            match p::str(v, "char").and_then(|c| c.chars().next()) {
                // U+FFFC marks an object in the text, so it can't set the cells apart.
                Some(ch) if !matches!(ch, '\n' | '\r' | '\0') && ch != doc4me_doc::para::OBJ => Ok(Some(ch)),
                _ => Err(CmdError::Params(
                    "`char` with `other` must start with a character other than CR, LF or U+FFFC (the object marker); only the first character is used"
                        .into(),
                )),
            }
        }
        x => Err(CmdError::Params(format!("unknown separator `{x}`"))),
    }
}

/// The table `table.fromText` would make of the selected paragraphs, for the dialog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextTableShape {
    pub rows: usize,
    pub columns: usize,
    /// The selection has tabs, so they are where Word offers to separate it.
    pub tabs: bool,
}

/// The rows and columns the selected paragraphs give, separated at `sep` (`None`: only at
/// paragraph ends), in `columns` columns or as many as the text needs. `None` when the selection
/// can't be converted.
pub fn text_table_shape(s: &Session, sep: Option<char>, columns: Option<usize>) -> Option<TextTableShape> {
    let (a, b) = s.sel.ordered();
    if a.path.parent() != b.path.parent() || a.story != b.story {
        return None;
    }
    let (first, last) = (a.path.last(), b.path.last());
    if last.saturating_sub(first) >= doc4me_doc::table::MAX_ROWS {
        return None;
    }
    let mut pieces = Vec::new();
    let mut tabs = false;
    for i in first..=last {
        let p = s.doc.para(a.story, &a.path.with_last(i))?;
        tabs |= p.text.contains('\t');
        pieces.push(sep.map_or(1, |sep| p.text.matches(sep).count() + 1));
    }
    let columns = columns.unwrap_or_else(|| pieces.iter().copied().max().unwrap_or(1)).clamp(1, doc4me_doc::table::MAX_COLS);
    let rows = match sep {
        Some(_) => pieces.iter().map(|n| n.div_ceil(columns)).fold(0usize, usize::saturating_add),
        None => pieces.len().div_ceil(columns),
    };
    Some(TextTableShape { rows, columns, tabs })
}

fn from_text(s: &mut Session, v: &Value) -> CmdResult {
    let sep = text_separator(v)?;
    let (a, b) = s.sel.ordered();
    if a.path.parent() != b.path.parent() || a.story != b.story {
        return Err(CmdError::Failed("select paragraphs to convert".into()));
    }
    let count = b.path.last().saturating_sub(a.path.last()).saturating_add(1);
    if count > doc4me_doc::table::MAX_ROWS {
        return Err(CmdError::Failed("too many rows to convert to a table".into()));
    }
    let mut paragraphs = Vec::new();
    for i in a.path.last()..=b.path.last() {
        let p = s.doc.para(a.story, &a.path.with_last(i)).ok_or_else(|| CmdError::Failed("select only paragraphs to convert".into()))?;
        if p.section.is_some() {
            return Err(CmdError::Disabled("convert paragraphs within a single section".into()));
        }
        paragraphs.push(p.clone());
    }
    let max_cols = doc4me_doc::table::MAX_COLS;
    let cols = if let Some(value) = v.get("columns") {
        value.as_u64().filter(|n| *n > 0).map(|n| n.min(max_cols as u64)).ok_or_else(|| CmdError::Params("columns must be 1–63".into()))? as usize
    } else {
        sep.map_or(1, |sep| paragraphs.iter().map(|p| p.text.matches(sep).count() + 1).max().unwrap_or(1))
    };
    if cols > max_cols {
        return Err(CmdError::Failed("a table can have at most 63 columns".into()));
    }
    let fit = match p::str(v, "autofit").unwrap_or("initial") {
        "initial" => None,
        mode @ ("fixed" | "contents" | "window") => Some(mode),
        mode => return Err(CmdError::Params(format!("unknown AutoFit behavior `{mode}`"))),
    };
    let column_width = match v.get("width") {
        Some(value) if !value.is_null() && !matches!(fit, Some("contents" | "window")) => {
            value.as_f64().filter(|w| (0.0..=1584.0).contains(w)).ok_or_else(|| CmdError::Params("width must be 0–1584 pt".into()))? as f32
        }
        _ => 0.0,
    };
    let mut rows = Vec::new();
    let mut row = Vec::new();
    for mut para in paragraphs {
        while let Some((at, sep)) = sep.and_then(|ch| para.text.find(ch).map(|at| (at, ch))) {
            let mut tail = para.split_off(at)?;
            tail.delete(0, sep.len_utf8())?;
            row.push(para);
            para = tail;
            if row.len() == cols {
                rows.push(std::mem::take(&mut row));
            }
            if rows.len() >= doc4me_doc::table::MAX_ROWS {
                return Err(CmdError::Failed("too many rows to convert to a table".into()));
            }
        }
        row.push(para);
        if sep.is_some() || row.len() == cols {
            rows.push(std::mem::take(&mut row));
        }
    }
    if !row.is_empty() {
        rows.push(row);
    }
    if rows.len() > doc4me_doc::table::MAX_ROWS {
        return Err(CmdError::Failed("too many rows to convert to a table".into()));
    }
    let width = super::page::sect(s).text_width();
    let mut t = Table::new(rows.len().max(1), cols, width);
    if column_width > 0.0 {
        t.grid.fill(column_width);
        sync_cell_widths(&mut t);
    }
    for (row, paras) in t.rows.iter_mut().zip(rows) {
        for (cell, para) in row.cells.iter_mut().zip(paras) {
            cell.blocks = vec![para_block(para)];
        }
    }
    let blocks = s.doc.container_mut(a.story, &a.path)?;
    let end = b
        .path
        .last()
        .checked_add(1)
        .filter(|end| *end <= blocks.len())
        .ok_or_else(|| CmdError::Failed("selection is outside the document".into()))?;
    blocks.splice(a.path.last()..end, [std::sync::Arc::new(Block::Table(t))]);
    let mut first = a.path.0.clone();
    first.extend([0, 0, 0]);
    s.sel = Selection::caret(Pos { story: a.story, path: Path(first), off: 0 });
    s.table_selection = None;
    if let Some(mode) = fit { autofit(s, &json!({"mode": mode})) } else { sel_result(s) }
}

fn quick_table(s: &mut Session, v: &Value) -> CmdResult {
    let kind = p::str(v, "kind").unwrap_or("tabular");
    let data: Vec<Vec<&str>> = match kind {
        "calendar" => {
            let mut rows = vec![vec!["M", "T", "W", "T", "F", "S", "S"]];
            let days = [
                "", "", "1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12", "13", "14", "15", "16", "17", "18", "19", "20", "21", "22",
                "23", "24", "25", "26", "27", "28", "29", "30", "31", "", "", "",
            ];
            for ch in days.chunks(7) {
                rows.push(ch.to_vec());
            }
            rows
        }
        "matrix" => vec![
            vec!["", "Column A", "Column B", "Column C"],
            vec!["Row 1", "1", "2", "3"],
            vec!["Row 2", "4", "5", "6"],
            vec!["Row 3", "7", "8", "9"],
        ],
        _ => vec![
            vec!["Item", "Needed"],
            vec!["Books", "1"],
            vec!["Magazines", "3"],
            vec!["Notebooks", "1"],
            vec!["Paper pads", "1"],
            vec!["Pens", "3"],
            vec!["Pencils", "2"],
        ],
    };
    let cols = data.iter().map(Vec::len).max().unwrap_or(1);
    let width = super::page::sect(s).text_width();
    let mut t = Table::new(data.len(), cols, width);
    t.props.style = Some(if kind == "calendar" { "GridTable1Light" } else { "GridTable4AccentBlue" }.into());
    for (r, row) in data.iter().enumerate() {
        for (c, txt) in row.iter().enumerate() {
            if let Some(cl) = t.rows.get_mut(r).and_then(|x| x.cells.get_mut(c)) {
                cl.blocks = vec![para_block(Paragraph::with_text(txt, Default::default()))];
            }
        }
    }
    if let Some(r) = t.rows.first_mut() {
        r.props.header = true;
    }
    let story = s.sel.focus.story;
    let at = super::delete_selection(s)?;
    let new = s.doc.split_paragraph(&at)?;
    s.doc.insert_block(story, &new.path, Block::Table(t))?;
    let mut first = new.path.0.clone();
    first.extend([0, 0, 0]);
    s.sel = Selection::caret(Pos { story, path: Path(first), off: 0 });
    let _ = StoryRef::Body;
    sel_result(s)
}
