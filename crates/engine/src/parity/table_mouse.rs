use super::*;
use serde_json::json;

fn table_session(rows: usize, cols: usize) -> Session {
    let mut s = Session::new(Document::new());
    s.run("insert.table", &json!({"rows": rows, "cols": cols})).unwrap();
    s
}

fn table_path(s: &Session) -> Path {
    Path(vec![s.doc.body.iter().position(|b| b.as_table().is_some()).unwrap() as u32])
}

fn first_table(s: &Session) -> Table {
    s.doc.body.iter().find_map(|b| b.as_table()).cloned().unwrap()
}

fn cell_pos(s: &Session, r: usize, c: usize) -> Pos {
    let mut path = table_path(s).0;
    path.extend([r as u32, c as u32, 0]);
    Pos { story: StoryRef::Body, path: Path(path), off: 0 }
}

/// Type "r{row}c{cell}" into every cell.
fn fill(s: &mut Session) {
    let t = first_table(s);
    for (r, row) in t.rows.iter().enumerate() {
        for c in 0..row.cells.len() {
            s.sel = Selection::caret(cell_pos(s, r, c));
            s.run("text.insert", &json!({"text": format!("r{r}c{c}")})).unwrap();
        }
    }
}

fn para(s: &Session, r: usize, c: usize) -> doc4me_doc::Paragraph {
    s.doc.para(StoryRef::Body, &cell_pos(s, r, c).path).cloned().unwrap()
}

fn bold(s: &Session, r: usize, c: usize) -> bool {
    let p = para(s, r, c);
    if p.is_empty() { p.mark.bold == Some(true) } else { p.run_ranges().all(|(_, ch)| ch.bold == Some(true)) }
}

fn cell_rect(s: &mut Session, row: usize, cell: usize) -> Rect {
    s.layout().pages[0]
        .items
        .iter()
        .find_map(|it| match it {
            Placed::Cell { rect, row: r, cell: c, .. } if *r == row && *c == cell => Some(*rect),
            _ => None,
        })
        .unwrap()
}

fn spot_at(s: &mut Session, x: f32, y: f32) -> Option<Spot> {
    let l = s.layout();
    target_at(&l, &s.doc, StoryRef::Body, 0, x, y, REACH).map(|t| t.spot)
}

fn mid_y(r: Rect) -> f32 {
    r.y + r.h / 2.0
}

/// The areas around and in a table: column, row and cell selection areas, the insert buttons
/// and the move handle; borders stay the resize module's, the text the caret's.
#[test]
fn the_areas_of_a_table_are_found() {
    let mut s = table_session(3, 3);
    let (a, b) = (cell_rect(&mut s, 0, 0), cell_rect(&mut s, 0, 1));
    let (left, top) = (a.x, a.y);
    assert_eq!(spot_at(&mut s, b.x + b.w / 2.0, top - 3.0), Some(Spot::Column(1)));
    assert_eq!(spot_at(&mut s, b.x + b.w / 2.0, top + 1.0), Some(Spot::Column(1)));
    let r1 = cell_rect(&mut s, 1, 0);
    assert_eq!(spot_at(&mut s, left - 10.0, mid_y(r1)), Some(Spot::Row(1)));
    let c = cell_rect(&mut s, 1, 2);
    assert_eq!(spot_at(&mut s, c.x + 4.5, mid_y(c)), Some(Spot::Cell(1, 2)));
    assert_eq!(spot_at(&mut s, r1.x + 2.0, mid_y(r1)), Some(Spot::Cell(1, 0)), "the first column's edge has no resize border");
    assert_eq!(spot_at(&mut s, c.x + 20.0, mid_y(c)), None, "the text is the caret's");
    assert_eq!(spot_at(&mut s, b.x, mid_y(a)), None, "a column border resizes");
    assert_eq!(spot_at(&mut s, b.x, top - 8.0), Some(Spot::InsertColumn(1)));
    assert_eq!(spot_at(&mut s, left - 10.0, a.bottom()), Some(Spot::InsertRow(1)));
    assert_eq!(spot_at(&mut s, left - 10.0, top), Some(Spot::InsertRow(0)));
    let h = handle(&table_resize::tables_on(&s.layout(), &s.doc, 0)[0]);
    assert_eq!(spot_at(&mut s, h.x + h.w / 2.0, h.y + h.h / 2.0), Some(Spot::Handle));
    // Another story's tables aren't in reach.
    let l = s.layout();
    assert!(target_at(&l, &s.doc, StoryRef::Part(7), 0, b.x + b.w / 2.0, top - 3.0, REACH).is_none());
}

/// Toggling a format on a selected table column follows the first character in document order.
#[test]
fn toggle_on_a_selected_table_column_follows_first_character() {
    let toggled = |bold_row: usize| -> Vec<bool> {
        let mut s = table_session(3, 3);
        fill(&mut s);
        let p = cell_pos(&s, bold_row, 1);
        s.sel = Selection { anchor: p.clone(), focus: Pos { off: 4, ..p } };
        s.run("format.bold", &json!({"value": true})).unwrap();
        // Start from the bottom row so the caret is not on row 0.
        s.sel = Selection::caret(cell_pos(&s, 2, 1));
        s.run("table.selectColumn", &json!({})).unwrap();
        s.run("format.bold", &json!({})).unwrap();
        for r in 0..3 {
            assert!(!bold(&s, r, 0) && !bold(&s, r, 2), "row {r}'s other cells stay plain");
        }
        (0..3).map(|r| bold(&s, r, 1)).collect()
    };
    // First row bold, later rows plain: Bold turns off across the column.
    assert_eq!(toggled(0), vec![false, false, false]);
    // First row plain, middle row bold: Bold turns on across the column.
    assert_eq!(toggled(1), vec![true, true, true]);
}

fn rtl_table_session(rows: usize, cols: usize) -> Session {
    let mut s = table_session(rows, cols);
    s.run("table.rtl", &json!({"value": true})).unwrap();
    s
}

/// A right-to-left table's resize handle sits past its bottom-left corner, by the insert button
/// below its last row: the button keeps its height there, and the handle the rest of its square.
#[test]
fn a_right_to_left_tables_handle_leaves_the_last_rows_insert_button() {
    let mut s = rtl_table_session(2, 3);
    let g = table_resize::tables_on(&s.layout(), &s.doc, 0)[0].clone();
    let (x, y) = (g.left() - BUTTON_OUT, g.bottom());
    assert_eq!(spot_at(&mut s, x, y), Some(Spot::InsertRow(2)));
    s.run("table.insertAt", &json!({"page": 0, "x": x, "y": y})).unwrap();
    assert_eq!(first_table(&s).rows.len(), 3, "a row is added");
    let g = table_resize::tables_on(&s.layout(), &s.doc, 0)[0].clone();
    let h = g.handle();
    let hit = table_resize::resize_target(&s.layout(), &s.doc, 0, h.x + h.w / 2.0, h.bottom() - 1.0, REACH);
    assert_eq!(hit.map(|t| t.edge), Some(Edge::Corner), "the handle still resizes");
}

/// #2038: a table dragged to the right floats and the empty paragraph after it moves up beside
/// it. As in Word, a click anywhere below the table then goes to that paragraph, not to a cell of the last row; a click in a cell still lands there.
#[test]
fn a_click_below_a_floating_table_goes_to_the_text_not_its_cells() {
    let mut s = table_session(3, 3);
    let h = handle(&table_resize::tables_on(&s.layout(), &s.doc, 0)[0]);
    let (hx, hy) = (h.x + h.w / 2.0, h.y + h.h / 2.0);
    s.run("table.moveDrag", &json!({"page": 0, "x": hx, "y": hy, "toX": hx + 60.0, "toY": hy + 10.0})).unwrap();
    assert!(first_table(&s).props.float.is_some());
    let after = Path(vec![table_path(&s).0[0] + 1]);
    assert!(s.doc.block(StoryRef::Body, &after).is_some_and(|b| b.as_table().is_none()), "a paragraph follows the table");
    let (first, last) = (cell_rect(&mut s, 0, 0), cell_rect(&mut s, 2, 2));
    let (mid, bottom, margin) = ((first.x + last.right()) / 2.0, last.bottom(), s.layout().pages[0].body.x + 5.0);
    let at = |s: &mut Session, x: f32, y: f32| {
        s.run("caret.set", &json!({"page": 0, "x": x, "y": y})).unwrap();
        s.sel.focus.path.clone()
    };
    for (name, x, y) in [
        ("just below the middle", mid, bottom + 12.0),
        ("far below the middle", mid, bottom + 200.0),
        ("below, at the margin", margin, bottom + 12.0),
    ] {
        assert_eq!(at(&mut s, x, y), after, "a click {name}");
    }
    let b2 = cell_rect(&mut s, 1, 1);
    assert_eq!(at(&mut s, b2.x + b2.w / 2.0, mid_y(b2)), cell_pos(&s, 1, 1).path, "in B2");
    assert_eq!(at(&mut s, last.x + last.w / 2.0, last.bottom() - 1.0), cell_pos(&s, 2, 2).path, "low in C3");
    s.run("caret.docEnd", &json!({})).unwrap();
    assert_eq!(s.sel.focus.path, after, "Ctrl+End");
}

/// Selected from a paragraph before a nested table to one after it, in the same cell: the nested
/// table is shaded whole, its empty cell too, and the cell around them is not.
#[test]
fn a_selection_between_paragraphs_in_a_cell_shades_the_nested_table() {
    use doc4me_doc::{Block, Paragraph, para_block};
    use doc4me_layout::Placed;
    let mut s = table_session(1, 1);
    let start = cell_pos(&s, 0, 0);
    let mut nested = Table::new(1, 2, 200.0);
    let para = |text: &str| para_block(Paragraph::with_text(text, Default::default()));
    nested.rows[0].cells[0].blocks = vec![para("inside")];
    let table = table_path(&s);
    s.doc.table_mut(StoryRef::Body, &table).unwrap().rows[0].cells[0].blocks =
        vec![para("before"), std::sync::Arc::new(Block::Table(nested)), para("after")];
    let mut path = start.path.0.clone();
    *path.last_mut().unwrap() = 2;
    let end = Pos { path: Path(path.clone()), off: 3, ..start.clone() };
    *path.last_mut().unwrap() = 1;
    let layout = s.layout();
    let shaded = selection_rects(&layout, &s.doc, &start, &end, 0);
    let cells = |at: &Path| {
        let rects = layout.pages[0].items.iter().filter_map(|item| match item {
            Placed::Cell { table, rect, .. } if table == at => Some(*rect),
            _ => None,
        });
        rects.collect::<Vec<_>>()
    };
    let (inside, outside) = (cells(&Path(path)), cells(&table));
    assert_eq!((inside.len(), outside.len()), (2, 1));
    assert!(inside.iter().all(|rect| shaded.contains(&(0, *rect))), "both inner cells, including the empty one");
    assert!(!shaded.contains(&(0, outside[0])), "the outer cell is only partly selected");
    // Text inside one cell stays text.
    let local = Pos { off: 4, ..start.clone() };
    assert_eq!(selection_rects(&layout, &s.doc, &start, &local, 0), layout.selection_rects(&s.doc, &start, &local, 0));
}

/// A drag from the text before a table into it takes whole rows, and they shade every cell
/// of them (an empty one too), not just their letters; the rows it doesn't take and a table
/// both ends are in shade their text.
#[test]
fn a_selection_into_a_table_shades_its_rows_whole_cells() {
    let mut s = Session::new(Document::new());
    s.run("text.insert", &json!({"text": "Intro"})).unwrap();
    s.run("text.newParagraph", &json!({})).unwrap();
    s.run("insert.table", &json!({"rows": 3, "cols": 2})).unwrap();
    fill(&mut s);
    let emptied = cell_pos(&s, 0, 1);
    s.sel = Selection { anchor: emptied.clone(), focus: Pos { off: 4, ..emptied } };
    s.run("text.delete", &json!({})).unwrap();
    assert!(para(&s, 0, 1).is_empty());
    s.sel = Selection::caret(Pos::body(0, 2));
    let into = cell_pos(&s, 1, 0);
    crate::cmd::table::extend_selection(&mut s, into);
    let (a, b) = s.sel.ordered();
    let l = s.layout();
    let shaded = selection_rects(&l, &s.doc, &a, &b, 0);
    for r in 0..3 {
        for c in 0..2 {
            let cell = cell_rect(&mut s, r, c);
            assert_eq!(shaded.iter().filter(|(_, x)| *x == cell).count(), usize::from(r < 2), "cell {r},{c}");
        }
    }
    let first = cell_rect(&mut s, 0, 0);
    let on = |x: &Rect| first.contains(Point::new(x.x + x.w / 2.0, x.y + x.h / 2.0));
    assert_eq!(shaded.iter().filter(|(_, x)| on(x)).count(), 1, "the cell, its letters not again");
    assert!(shaded.iter().any(|(_, x)| x.bottom() <= first.y), "and the text before the table");
    // Both ends in the table (here a whole row of it): its text.
    let (start, end) = crate::cmd::table::row_ends(&s.doc, StoryRef::Body, &table_path(&s), 2).unwrap();
    assert_eq!(selection_rects(&l, &s.doc, &start, &end, 0), l.selection_rects(&s.doc, &start, &end, 0));
}
