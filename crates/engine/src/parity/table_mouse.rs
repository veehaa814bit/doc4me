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
