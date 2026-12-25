use super::*;
use serde_json::json;

fn first_table(s: &Session) -> Table {
    s.doc.body.iter().find_map(|b| b.as_table()).cloned().unwrap()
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

fn table_session(rows: usize, cols: usize) -> Session {
    let mut s = Session::new(doc4me_doc::Document::new());
    s.run("insert.table", &json!({"rows": rows, "cols": cols})).unwrap();
    s
}

/// An exact row stays exact when its border is dragged: the stored height leaves out the
/// 4pt bottom margin the layout adds below it, and the drawn row is what was dragged.
#[test]
fn an_exact_row_border_drag_leaves_out_the_bottom_margin() {
    let mut s = table_session(2, 2);
    let t = s.doc.body.iter_mut().find_map(|b| match std::sync::Arc::make_mut(b) {
        doc4me_doc::Block::Table(t) => Some(t),
        _ => None,
    });
    let t = t.unwrap();
    t.props.cell_margins = Some([0.0, 5.4, 4.0, 5.4]);
    t.rows[0].props.height = Some(30.0);
    t.rows[0].props.height_rule = HeightRule::Exact;
    s.touch();
    let a = cell_rect(&mut s, 0, 0);
    assert!((a.h - 34.0).abs() < 0.1, "{a:?}");
    let x = a.x + a.w / 2.0;
    s.run("table.resizeDrag", &json!({"page": 0, "x": x, "y": a.bottom(), "toX": x, "toY": a.bottom() + 20.0})).unwrap();
    let t = first_table(&s);
    assert_eq!(t.rows[0].props.height_rule, HeightRule::Exact);
    let stored = t.rows[0].props.height.unwrap();
    assert!((stored - 50.0).abs() < 0.1, "stored {stored}");
    let h = cell_rect(&mut s, 0, 0).h;
    assert!((h - 54.0).abs() < 0.1, "drawn {h}");
}

/// Columns a file gives narrower than the minimum (3 pt and 4 pt) aren't forced to it by a drag
/// between them: that took the right one to 1 pt, which the next import read as no width.
#[test]
fn a_drag_between_narrow_columns_leaves_them_as_they_are() {
    for share in [Share::Neighbour, Share::Proportional, Share::LeftOnly] {
        for dx in [0.0, -2.0, 2.0] {
            let mut w = [3.0, 4.0, 100.0];
            share_out(&mut w, 0, dx, share);
            assert!(w.iter().all(|x| *x > 1.0), "{share:?} by {dx}: {w:?}");
            if share == Share::Neighbour {
                assert_eq!(w, [3.0, 4.0, 100.0], "by {dx}: no room on either side");
            }
        }
    }
    // A narrow column still widens when its neighbour has room.
    let mut w = [3.0, 100.0];
    assert_eq!(share_out(&mut w, 0, 10.0, Share::Neighbour), Some(10.0));
    assert_eq!(w, [13.0, 90.0]);
    // Nothing moves for no drag.
    let mut w = [3.0, 100.0];
    assert_eq!(share_out(&mut w, 0, 0.0, Share::Neighbour), Some(0.0));
}

/// The table's left edge, grabbed from just outside it, moves the table in or out: its
/// indent changes and the first column makes up the difference, so the other borders stay.
/// A centred or right-aligned table keeps its alignment, as in Word: only the first column
/// changes, and the table stays centred or on its right edge.
#[test]
fn the_left_edge_moves_the_indent_and_the_first_column() {
    let mut s = table_session(2, 3);
    let start = first_table(&s);
    let (a, b) = (cell_rect(&mut s, 0, 0), cell_rect(&mut s, 0, 1));
    let y = a.y + a.h / 2.0;
    let l = s.layout();
    assert_eq!(resize_target(&l, &s.doc, 0, a.x - 2.0, y, REACH).map(|t| t.edge), Some(Edge::Column(0)));
    assert!(resize_target(&l, &s.doc, 0, a.x + 2.5, y, REACH).is_none(), "inside the first cell");
    s.run("table.resizeDrag", &json!({"page": 0, "x": a.x - 1.0, "y": y, "toX": a.x + 35.0, "toY": y})).unwrap();
    let (a1, b1) = (cell_rect(&mut s, 0, 0), cell_rect(&mut s, 0, 1));
    assert!((a1.x - (a.x + 36.0)).abs() < 0.5 && (a1.right() - a.right()).abs() < 0.5, "{a:?} → {a1:?}");
    assert!((b1.x - b.x).abs() < 0.5 && (b1.w - b.w).abs() < 0.5, "the other columns stay: {b:?} → {b1:?}");
    assert!((cell_rect(&mut s, 1, 0).x - a1.x).abs() < 0.01, "the whole table moved in");
    assert!((first_table(&s).props.indent.unwrap() - 36.0).abs() < 0.5, "{:?}", first_table(&s).props.indent);
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(first_table(&s), start, "one undo step");
    s.run("table.properties", &json!({"align": "center", "width": 300})).unwrap();
    let (c, e) = (cell_rect(&mut s, 0, 0), cell_rect(&mut s, 0, 2));
    let y = c.y + c.h / 2.0;
    s.run("table.resizeDrag", &json!({"page": 0, "x": c.x, "y": y, "toX": c.x - 20.0, "toY": y})).unwrap();
    let (c1, e1) = (cell_rect(&mut s, 0, 0), cell_rect(&mut s, 0, 2));
    assert!((c1.w - (c.w + 20.0)).abs() < 0.5, "the first column takes the drag: {c:?} → {c1:?}");
    assert!((e1.w - e.w).abs() < 0.5, "the other columns keep their widths");
    assert!(((c1.x + e1.right()) - (c.x + e.right())).abs() < 1.0, "the table stays centred: {c:?} {e:?} → {c1:?} {e1:?}");
    assert_eq!(first_table(&s).props.align, Some(Align::Center));
    s.run("edit.undo", &json!({})).unwrap();
    s.run("table.properties", &json!({"align": "right"})).unwrap();
    let (c, e) = (cell_rect(&mut s, 0, 0), cell_rect(&mut s, 0, 2));
    s.run("table.resizeDrag", &json!({"page": 0, "x": c.x, "y": y, "toX": c.x - 20.0, "toY": y})).unwrap();
    let (c1, e1) = (cell_rect(&mut s, 0, 0), cell_rect(&mut s, 0, 2));
    assert!((c1.x - (c.x - 20.0)).abs() < 0.5 && (e1.right() - e.right()).abs() < 0.5, "only the left edge moves: {c:?} → {c1:?}");
    assert_eq!(first_table(&s).props.align, Some(Align::Right));
}

/// Selects the cell at (row, cell) one of the ways Word does: Select Cell, the left-edge
/// arrow, or a triple-click on its text.
fn select_one_cell(s: &mut Session, how: &str, r: usize, c: usize) {
    let b = cell_rect(s, r, c);
    let y = b.y + b.h / 2.0;
    match how {
        "arrow" => {
            s.run("table.selectAt", &json!({"page": 0, "x": b.x + 4.5, "y": y})).unwrap();
        }
        "triple" => {
            s.run("caret.set", &json!({"page": 0, "x": b.x + b.w / 2.0, "y": y})).unwrap();
            s.run("select.paragraph", &json!({"cell": true})).unwrap();
        }
        _ => {
            s.run("caret.set", &json!({"page": 0, "x": b.x + b.w / 2.0, "y": y})).unwrap();
            s.run("table.selectCell", &json!({})).unwrap();
        }
    }
}

/// Each way of selecting one cell makes its right and its left border move in its row
/// only; the neighbour on that side gives up or gains the room and the row keeps its width.
#[test]
fn a_single_selected_cells_borders_move_only_in_its_row() {
    for how in ["cell", "arrow", "triple"] {
        for left in [false, true] {
            let mut s = table_session(3, 3);
            let (a, b, c) = (cell_rect(&mut s, 1, 0), cell_rect(&mut s, 1, 1), cell_rect(&mut s, 1, 2));
            let y = b.y + b.h / 2.0;
            select_one_cell(&mut s, how, 1, 1);
            let start = first_table(&s);
            let x = if left { b.x } else { b.right() };
            s.run("table.resizeDrag", &json!({"page": 0, "x": x, "y": y, "toX": x + 30.0, "toY": y})).unwrap();
            let (a1, b1, c1) = (cell_rect(&mut s, 1, 0), cell_rect(&mut s, 1, 1), cell_rect(&mut s, 1, 2));
            if left {
                assert!((b1.w - (b.w - 30.0)).abs() < 1.0 && (a1.w - (a.w + 30.0)).abs() < 1.0, "{how} left: {a1:?} {b1:?}");
                assert!((c1.w - c.w).abs() < 0.5, "{how} left");
            } else {
                assert!((b1.w - (b.w + 30.0)).abs() < 1.0 && (c1.w - (c.w - 30.0)).abs() < 1.0, "{how} right: {b1:?} {c1:?}");
                assert!((a1.w - a.w).abs() < 0.5, "{how} right");
            }
            assert!((c1.right() - c.right()).abs() < 0.5, "{how}: the row keeps its width");
            for r in [0, 2] {
                assert!(
                    (cell_rect(&mut s, r, 1).x - b.x).abs() < 0.5 && (cell_rect(&mut s, r, 1).right() - b.right()).abs() < 0.5,
                    "{how}: row {r} unchanged"
                );
            }
            s.run("edit.undo", &json!({})).unwrap();
            assert_eq!(first_table(&s), start, "{how}: one undo step");
        }
    }
}
