//! Right-to-left editing commands: paragraph direction, alignment as seen on the page, font
//! commands on Persian text, arrow keys in bidirectional text, DOCX save and open.

use doc4me_doc::props::Align;
use doc4me_doc::{Pos, StoryRef};
use serde_json::json;

use crate::Session;

fn run(s: &mut Session, id: &str, v: serde_json::Value) -> serde_json::Value {
    s.run(id, &v).unwrap_or_else(|e| panic!("{id}: {e}"))
}

/// A session with `text` (paragraphs split on `\n`), every paragraph right to left when `rtl`.
fn session(text: &str, rtl: bool) -> Session {
    let mut s = Session::new(doc4me_doc::Document::new());
    run(&mut s, "document.setText", json!({"text": text}));
    if rtl {
        run(&mut s, "select.all", json!({}));
        run(&mut s, "para.rtl", json!({}));
        run(&mut s, "caret.docStart", json!({}));
    }
    s
}

fn props(s: &Session, i: usize) -> doc4me_doc::props::ParaProps {
    s.doc.para(StoryRef::Body, &doc4me_doc::Path::top(i)).unwrap().props.clone()
}

fn caret_x(s: &mut Session) -> f32 {
    let l = s.layout();
    l.caret(&s.sel.focus).unwrap().x
}

#[test]
fn right_arrow_moves_right_across_cells_with_rtl_text_without_bouncing() {
    let mut s = session("", false);
    run(&mut s, "insert.table", json!({"rows": 4, "cols": 4}));
    run(&mut s, "text.tab", json!({}));
    run(&mut s, "text.insert", json!({"text": "אבג"}));
    let mut x = caret_x(&mut s);
    let mut cols = Vec::new();
    for step in 0..4 {
        run(&mut s, "caret.right", json!({}));
        let next = caret_x(&mut s);
        assert!(next >= x - 0.01, "Right moved left at step {step}: {x:.1} -> {next:.1}, at {:?}", s.sel.focus);
        x = next;
        cols.push(s.sel.focus.path.cell().map(|(_, _, c)| c));
    }
    assert_eq!(cols, [Some(1), Some(1), Some(1), Some(2)], "Right crosses into the cell to the right");
}

fn cell_col(s: &Session) -> Option<usize> {
    s.sel.focus.path.cell().map(|(_, _, c)| c)
}

#[test]
fn left_arrow_moves_left_across_cells_with_rtl_text_without_bouncing() {
    let mut s = session("", false);
    run(&mut s, "insert.table", json!({"rows": 4, "cols": 4}));
    run(&mut s, "text.tab", json!({}));
    run(&mut s, "text.tab", json!({}));
    run(&mut s, "text.insert", json!({"text": "אבג"}));
    let mut x = caret_x(&mut s);
    for step in 0..2 {
        run(&mut s, "caret.left", json!({}));
        let next = caret_x(&mut s);
        assert!(next <= x + 0.01, "Left moved right at step {step}: {x:.1} -> {next:.1}, at {:?}", s.sel.focus);
        x = next;
        let expected = 1 - step;
        assert_eq!(cell_col(&s), Some(expected), "Left crosses into the cell to the left");
    }
}

#[test]
fn shift_right_extends_across_the_visual_cell_edge() {
    let mut s = session("", false);
    run(&mut s, "insert.table", json!({"rows": 4, "cols": 4}));
    run(&mut s, "text.tab", json!({}));
    run(&mut s, "text.insert", json!({"text": "אבג"}));
    for _ in 0..3 {
        run(&mut s, "caret.right", json!({}));
    }
    assert_eq!(s.sel.focus.off, 0, "at the start edge");
    let anchor = s.sel.focus.clone();
    run(&mut s, "caret.right", json!({"extend": true}));
    assert_eq!(s.sel.anchor, anchor, "Shift keeps the anchor in the cell");
    assert!(s.sel.focus.off > 0, "Shift+Right takes the cell through its end mark, at {:?}", s.sel.focus);
    assert_eq!(cell_col(&s), Some(1), "still the cell it started in, at {:?}", s.sel.focus);
}

#[test]
fn arrows_follow_visual_order_in_a_right_to_left_table() {
    let mut s = session("مرحبا", true);
    run(&mut s, "caret.docStart", json!({}));
    run(&mut s, "insert.table", json!({"rows": 1, "cols": 4}));
    let rtl = s.doc.body.iter().find_map(|b| b.as_table()).is_some_and(|t| t.props.bidi_visual);
    assert!(rtl, "a table inserted in right-to-left text is right to left");
    run(&mut s, "text.tab", json!({}));
    assert_eq!(cell_col(&s), Some(1));
    run(&mut s, "caret.left", json!({}));
    assert_eq!(cell_col(&s), Some(2), "Left moves to the cell visually on the left");
    run(&mut s, "caret.right", json!({}));
    assert_eq!(cell_col(&s), Some(1), "Right returns to the middle cell");
    run(&mut s, "caret.right", json!({}));
    assert_eq!(cell_col(&s), Some(0), "Right moves to the cell visually on the right");
    run(&mut s, "caret.right", json!({}));
    assert_eq!(cell_col(&s), Some(0), "no cell lies right of the first visual cell");
}

/// The first and last paragraphs have no logical neighbour in one direction. That
/// doesn't mean there is no cell on the side the arrow points to, also around a table
/// that is alone in its cell.
#[test]
fn arrows_can_leave_the_first_and_last_rtl_paragraphs_of_a_story() {
    use doc4me_doc::{Block, CharProps, Document, Paragraph, Table};

    for nested in [false, true] {
        let mut t = Table::new(1, 3, 420.0);
        for (col, cell) in t.rows[0].cells.iter_mut().enumerate() {
            let mut p = Paragraph::with_text("אבג", CharProps::default());
            p.props.bidi = Some(true);
            cell.blocks = vec![std::sync::Arc::new(Block::Para(p))];
            if nested && col != 1 {
                let mut inner = Table::new(1, 1, 120.0);
                inner.rows[0].cells[0].blocks = std::mem::take(&mut cell.blocks);
                cell.blocks = vec![std::sync::Arc::new(Block::Table(inner))];
            }
        }
        let mut d = Document::new();
        d.body = vec![std::sync::Arc::new(Block::Table(t))];
        let mut s = Session::new(d);
        let end = "אבג".len();
        for (col, off, key, to) in [(0, 0, "caret.right", end), (2, end, "caret.left", 0)] {
            let path = if nested { vec![0, 0, col, 0, 0, 0, 0] } else { vec![0, 0, col, 0] };
            run(&mut s, "caret.set", json!({"pos": {"story": "body", "path": path, "off": off}}));
            assert_eq!(s.sel.focus.path.0, path);
            run(&mut s, key, json!({}));
            assert_eq!((cell_col(&s), s.sel.focus.off), (Some(1), to), "{key} enters the facing edge of the middle cell, nested: {nested}");
        }
    }
}

#[test]
fn ordinary_cell_steps_do_not_skip_paragraphs_in_the_next_cell() {
    let mut s = session("", false);
    run(&mut s, "insert.table", json!({"rows": 1, "cols": 2}));
    for i in 0..2 {
        if i > 0 {
            run(&mut s, "text.tab", json!({}));
        }
        run(&mut s, "text.insert", json!({"text":"first"}));
        run(&mut s, "text.newParagraph", json!({}));
        run(&mut s, "text.insert", json!({"text":"last"}));
    }
    run(&mut s, "caret.set", json!({"pos": {"story":"body", "path":[0,0,0,1], "off":4}}));
    let before = s.sel.focus.clone();
    run(&mut s, "caret.right", json!({}));
    assert_eq!(s.sel.focus.path.0, [0, 0, 1, 0]);
    assert_eq!(s.sel.focus.off, 0);
    run(&mut s, "caret.left", json!({}));
    assert_eq!(s.sel.focus, before);
}

#[test]
fn right_arrow_steps_between_paragraphs_inside_one_cell() {
    let mut s = session("", false);
    run(&mut s, "insert.table", json!({"rows": 1, "cols": 3}));
    run(&mut s, "text.tab", json!({}));
    run(&mut s, "text.insert", json!({"text": "אבג"}));
    run(&mut s, "text.newParagraph", json!({}));
    run(&mut s, "text.insert", json!({"text": "דהו"}));
    let cell = s.sel.focus.path.cell();
    for _ in 0..3 {
        run(&mut s, "caret.right", json!({}));
    }
    assert_eq!(s.sel.focus.path.0, [0, 0, 1, 1], "at the second paragraph's start edge");
    run(&mut s, "caret.right", json!({}));
    assert_eq!(s.sel.focus.path.cell(), cell, "Right stays in the cell");
    assert_eq!(s.sel.focus.path.0, [0, 0, 1, 0], "and moves to the paragraph before it");
}

#[test]
fn right_arrow_crosses_wrapped_lines_before_leaving_a_cell() {
    let text = "אבגדהוזחטיכלמנסעפצקרשת אבגדהוזחטיכלמנסעפצקרשת";
    let mut s = session("", false);
    run(&mut s, "insert.table", json!({"rows": 1, "cols": 3}));
    run(&mut s, "text.tab", json!({}));
    run(&mut s, "text.insert", json!({"text": text}));
    run(&mut s, "table.columnWidth", json!({"width": 40.0}));
    let cell = s.sel.focus.path.cell();
    for _ in 0..200 {
        if s.sel.focus.off == 0 {
            break;
        }
        run(&mut s, "caret.right", json!({}));
        assert_eq!(s.sel.focus.path.cell(), cell, "wrapped lines keep the caret in its cell");
    }
    assert_eq!(s.sel.focus.off, 0, "Right traversed the wrapped paragraph to its start");
    run(&mut s, "caret.right", json!({}));
    assert_eq!(cell_col(&s), Some(2), "past the paragraph start edge Right enters the cell on the right");
}

#[test]
fn arrows_skip_hidden_deletions_when_crossing_a_cell_edge() {
    let mut s = session("", false);
    run(&mut s, "insert.table", json!({"rows": 1, "cols": 3}));
    run(&mut s, "text.tab", json!({}));
    run(&mut s, "text.insert", json!({"text": "אבגד"}));
    run(&mut s, "review.trackChanges", json!({"value": true}));
    run(&mut s, "select.text", json!({"text": "בג"}));
    run(&mut s, "text.delete", json!({}));
    run(&mut s, "review.markup", json!({"value": "noMarkup"}));
    let cell0 = json!({"story": "body", "path": [0, 0, 0, 0], "off": 0});
    run(&mut s, "caret.set", json!({"pos": cell0}));
    let mut reached = false;
    for _ in 0..12 {
        run(&mut s, "caret.right", json!({}));
        let off = s.sel.focus.off;
        // The hidden deletion ("בג") is bytes 2..6 of the paragraph.
        assert!(off <= 2 || off >= 6, "caret stopped inside the hidden deletion at {off}");
        if cell_col(&s) == Some(2) {
            reached = true;
            break;
        }
    }
    assert!(reached, "Right crosses the cell holding the hidden deletion: {:?}", s.sel.focus);
}

#[test]
fn arrows_cross_a_row_boundary_past_a_hidden_vertical_merge() {
    use doc4me_doc::{Block, Document, Paragraph, Table, para_block};

    for (rtl, text, next, back) in [(false, "end", "caret.right", "caret.left"), (true, "סוף", "caret.left", "caret.right")] {
        let mut table = Table::new(3, 2, 360.0);
        table.props.bidi_visual = rtl;
        table.merge(0, 1, 1, 1);
        let paragraph = |text, bidi| {
            let mut p = Paragraph::with_text(text, Default::default());
            p.props.bidi = Some(bidi);
            para_block(p)
        };
        table.rows[1].cells[0].blocks = vec![paragraph(text, rtl)];
        table.rows[1].cells[1].blocks = vec![paragraph("", true)];
        table.rows[2].cells[0].blocks = vec![paragraph(text, rtl)];
        let mut doc = Document::new();
        doc.body = vec![std::sync::Arc::new(Block::Table(table))];
        let mut s = Session::new(doc);
        run(&mut s, "caret.set", json!({"pos": {"story":"body", "path":[0,1,0,0], "off":text.len()}}));
        let before = s.sel.focus.clone();
        run(&mut s, next, json!({}));
        assert_eq!(s.sel.focus.path.0, [0, 2, 0, 0], "{next} must reach the next visible row");
        assert_eq!(s.sel.focus.off, 0);
        run(&mut s, back, json!({}));
        assert_eq!(s.sel.focus, before, "{back} must return to the last visible text");
    }
}

#[test]
fn arrows_cross_visual_neighbours_of_a_merged_cell() {
    let cell = |r: u32, c: u32| json!({"story": "body", "path": [0, r, c, 0], "off": 0});
    let mut s = session("", false);
    run(&mut s, "insert.table", json!({"rows": 1, "cols": 4}));
    run(&mut s, "select.range", json!({"anchor": cell(0, 1), "focus": cell(0, 2)}));
    run(&mut s, "table.merge", json!({}));
    run(&mut s, "caret.set", json!({"pos": cell(0, 1)}));
    run(&mut s, "text.insert", json!({"text": "אבג"}));
    for _ in 0..3 {
        run(&mut s, "caret.right", json!({}));
    }
    run(&mut s, "caret.right", json!({}));
    assert_eq!(cell_col(&s), Some(2), "Right leaves the merged cell for the cell to its right");
    run(&mut s, "caret.set", json!({"pos": json!({"story": "body", "path": [0, 0, 1, 0], "off": 6})}));
    run(&mut s, "caret.left", json!({}));
    assert_eq!(cell_col(&s), Some(0), "Left leaves the merged cell for the cell to its left");
}

#[test]
fn arrow_keys_cross_into_a_rotated_cell() {
    let mut s = session("", false);
    run(&mut s, "insert.table", json!({"rows": 1, "cols": 3}));
    run(&mut s, "text.tab", json!({}));
    run(&mut s, "text.insert", json!({"text": "אבג"}));
    run(&mut s, "text.tab", json!({}));
    run(&mut s, "table.textDirection", json!({"value": "down"}));
    run(&mut s, "text.insert", json!({"text": "xy"}));
    run(&mut s, "caret.set", json!({"pos": json!({"story": "body", "path": [0, 0, 1, 0], "off": 0})}));
    run(&mut s, "caret.right", json!({}));
    assert_eq!(cell_col(&s), Some(2), "Right enters the rotated cell: {:?}", s.sel.focus);
}

/// A table of one row and three columns, right to left: the first column is at the right.
fn rtl_row() -> (Session, u32) {
    let mut s = session("مرحبا", true);
    run(&mut s, "caret.docStart", json!({}));
    run(&mut s, "insert.table", json!({"rows": 1, "cols": 3}));
    let table = s.sel.focus.path.0[0];
    (s, table)
}

/// Up and Down in turned text go along it, so at the end of a cell they go on in document order.
#[test]
fn up_and_down_in_turned_text_leave_a_cell_of_a_right_to_left_table() {
    let (mut s, table) = rtl_row();
    let at = |col: u32, off: usize| json!({"pos": {"story": "body", "path": [table, 0, col, 0], "off": off}});
    for col in 0..3 {
        run(&mut s, "caret.set", at(col, 0));
        run(&mut s, "para.ltr", json!({}));
        run(&mut s, "table.textDirection", json!({"value": "down"}));
        run(&mut s, "text.insert", json!({"text": "xy"}));
    }
    for (key, col, off) in [("caret.up", 2, 0), ("caret.down", 0, 2)] {
        run(&mut s, "caret.set", at(col, off));
        run(&mut s, key, json!({}));
        assert_eq!(cell_col(&s), Some(1), "{key}: {:?}", s.sel.focus);
    }
}

/// The text of a table in a cell is in that cell too.
#[test]
fn arrows_go_by_the_cell_that_holds_a_table() {
    let (mut s, table) = rtl_row();
    let at = |col: u32, off: usize| json!({"pos": {"story": "body", "path": [table, 0, col, 0], "off": off}});
    for (col, text) in [(0, "one"), (1, ""), (2, "two")] {
        run(&mut s, "caret.set", at(col, 0));
        run(&mut s, "para.ltr", json!({}));
        if !text.is_empty() {
            run(&mut s, "text.insert", json!({"text": text}));
        }
        if col > 0 {
            run(&mut s, "insert.table", json!({"rows": 1, "cols": 2}));
        }
    }
    let press = |s: &mut Session, col: u32, off: usize, key: &str| {
        run(s, "caret.set", at(col, off));
        run(s, key, json!({}));
        s.sel.focus.path.0.clone()
    };
    assert_eq!(press(&mut s, 0, 3, "caret.right"), [table, 0, 0, 0], "no cell is to the right, though the next one in the document holds a table");
    assert_eq!(press(&mut s, 0, 0, "caret.left"), [table, 0, 1, 0, 0, 1, 0], "Left goes to the right column of the table in the cell on the left");
    assert_eq!(press(&mut s, 2, 3, "caret.right"), [table, 0, 2, 1, 0, 0, 0], "Right goes from the text to the table below it in the same cell");
    // The first cell of the table in the middle: the step leaves that table and the cell that holds it.
    run(&mut s, "caret.set", json!({"pos": {"story": "body", "path": [table, 0, 1, 0, 0, 0, 0], "off": 0}}));
    run(&mut s, "caret.left", json!({}));
    assert_eq!((s.sel.focus.path.0.as_slice(), s.sel.focus.off), (&[table, 0, 2, 0][..], 3), "Left goes out to the text of the cell on the left");
    // A file can have a cell that ends with a table.
    s.doc.table_mut(StoryRef::Body, &doc4me_doc::Path(vec![table])).unwrap().rows[0].cells[1].blocks.pop();
    run(&mut s, "caret.set", json!({"pos": {"story": "body", "path": [table, 0, 1, 0, 0, 1, 0], "off": 0}}));
    run(&mut s, "caret.right", json!({}));
    assert_eq!(s.sel.focus.path.0, [table, 0, 0, 0], "Right goes out to the cell on the right");
}

/// The columns of a table in the next cell lie side by side. The caret enters the one that faces the old cell, also where its text ends a
/// line higher than the text of the other one.
#[test]
fn an_arrow_enters_the_facing_column_of_a_table_in_the_next_cell() {
    // The second line of the columns is beside the caret in the large text.
    for (lines, size) in [((1, 1), 11), ((1, 2), 36), ((2, 1), 36)] {
        let (mut s, table) = rtl_row();
        let at = |path: &[u32], off: usize| Pos { story: StoryRef::Body, path: doc4me_doc::Path([&[table, 0], path].concat()), off };
        for outer in [2, 0] {
            run(&mut s, "caret.set", json!({"pos": at(&[outer, 0], 0)}));
            run(&mut s, "para.ltr", json!({}));
            run(&mut s, "insert.table", json!({"rows": 1, "cols": 2}));
            for (inner, text, count) in [(0, "aa", lines.0), (1, "bb", lines.1)] {
                run(&mut s, "caret.set", json!({"pos": at(&[outer, 0, 0, inner, 0], 0)}));
                run(&mut s, "text.insert", json!({"text": text}));
                for _ in 1..count {
                    run(&mut s, "text.newParagraph", json!({}));
                    run(&mut s, "text.insert", json!({"text": text}));
                }
            }
        }
        run(&mut s, "caret.set", json!({"pos": at(&[1, 0], 0)}));
        run(&mut s, "para.ltr", json!({}));
        run(&mut s, "format.size", json!({"size": size}));
        run(&mut s, "text.insert", json!({"text": "x"}));
        let line = |count: u32| if size > 11 { count - 1 } else { 0 };
        for (key, off, to) in [("caret.left", 0, at(&[2, 0, 0, 1, line(lines.1)], 2)), ("caret.right", 1, at(&[0, 0, 0, 0, line(lines.0)], 0))] {
            run(&mut s, "caret.set", json!({"pos": at(&[1, 0], off)}));
            run(&mut s, key, json!({}));
            assert_eq!(s.sel.focus, to, "{key}, with {lines:?} lines in the columns");
        }
    }
}

/// A line can be lower than a point, and the caret still enters that line and not the one above it.
#[test]
fn an_arrow_enters_a_line_of_less_than_a_point() {
    let (mut s, table) = rtl_row();
    let at = |col: u32, para: u32, off: usize| Pos { story: StoryRef::Body, path: doc4me_doc::Path(vec![table, 0, col, para]), off };
    run(&mut s, "caret.set", json!({"pos": at(0, 0, 0)}));
    run(&mut s, "para.ltr", json!({}));
    run(&mut s, "text.insert", json!({"text": "one"}));
    run(&mut s, "text.newParagraph", json!({}));
    run(&mut s, "text.insert", json!({"text": "two"}));
    run(&mut s, "para.lineSpacing", json!({"exactly": 0.7}));
    // The middle of the large text is below both lines, so the last one is the nearest.
    run(&mut s, "caret.set", json!({"pos": at(1, 0, 0)}));
    run(&mut s, "para.ltr", json!({}));
    run(&mut s, "format.size", json!({"size": 48}));
    run(&mut s, "text.insert", json!({"text": "x"}));
    run(&mut s, "caret.right", json!({}));
    assert_eq!(s.sel.focus, at(0, 1, 0));
}

/// Turned text in a table of the next cell is beside the caret too, also with upright text elsewhere in that cell.
#[test]
fn an_arrow_enters_turned_text_beside_the_caret_in_a_table_of_the_next_cell() {
    let (mut s, table) = rtl_row();
    let at = |path: &[u32], off: usize| Pos { story: StoryRef::Body, path: doc4me_doc::Path([&[table, 0], path].concat()), off };
    for (outer, facing) in [(2, 1), (0, 0)] {
        run(&mut s, "caret.set", json!({"pos": at(&[outer, 0], 0)}));
        run(&mut s, "para.ltr", json!({}));
        run(&mut s, "insert.table", json!({"rows": 1, "cols": 2}));
        for inner in 0..2 {
            run(&mut s, "caret.set", json!({"pos": at(&[outer, 0, 0, inner, 0], 0)}));
            if inner == facing {
                run(&mut s, "table.textDirection", json!({"value": "down"}));
            }
            run(&mut s, "text.insert", json!({"text": "ab"}));
        }
    }
    run(&mut s, "caret.set", json!({"pos": at(&[1, 0], 0)}));
    run(&mut s, "para.ltr", json!({}));
    run(&mut s, "text.insert", json!({"text": "x"}));
    let mut went = Vec::new();
    for (key, off) in [("caret.left", 0), ("caret.right", 1)] {
        run(&mut s, "caret.set", json!({"pos": at(&[1, 0], off)}));
        run(&mut s, key, json!({}));
        went.push((s.sel.focus.path.0.clone(), s.sel.focus.off));
    }
    assert_eq!((went[0].0.as_slice(), went[1].0.as_slice()), (&at(&[2, 0, 0, 1, 0], 0).path.0[..], &at(&[0, 0, 0, 0, 0], 0).path.0[..]), "{went:?}");
}

/// A row can go on over pages, and the cell beside the caret may have no text on the caret's page. The caret enters that cell's
/// nearest line at the edge that faces the old cell.
#[test]
fn an_arrow_enters_a_cell_with_text_on_another_page_only() {
    let (mut s, table) = rtl_row();
    let at = |col: u32, para: u32, off: usize| json!({"pos": {"story": "body", "path": [table, 0, col, para], "off": off}});
    for (col, lines) in [(0, 2), (1, 30), (2, 2)] {
        run(&mut s, "caret.set", at(col, 0, 0));
        run(&mut s, "para.ltr", json!({}));
        for line in 0..lines {
            if line > 0 {
                run(&mut s, "text.newParagraph", json!({}));
            }
            run(&mut s, "text.insert", json!({"text": "text"}));
        }
    }
    let page = |s: &mut Session| s.layout().caret_on(&s.sel.focus, s.page_hint).map(|c| c.page);
    run(&mut s, "caret.set", at(1, 29, 4));
    assert_eq!(page(&mut s), Some(1), "the row is on two pages");
    run(&mut s, "caret.right", json!({}));
    assert_eq!((s.sel.focus.path.0.as_slice(), s.sel.focus.off), (&[table, 0, 0, 1][..], 0), "the left end of the last line on the right");
    // The left end of a right-to-left paragraph is its last position.
    run(&mut s, "caret.set", at(1, 29, 4));
    run(&mut s, "text.newParagraph", json!({}));
    run(&mut s, "para.rtl", json!({}));
    run(&mut s, "text.insert", json!({"text": "אבג"}));
    assert_eq!(page(&mut s), Some(1));
    run(&mut s, "caret.left", json!({}));
    assert_eq!((s.sel.focus.path.0.as_slice(), s.sel.focus.off), (&[table, 0, 2, 1][..], 4), "the right end of the last line on the left");
}

/// An indented line begins at some distance from the edge where the caret comes in, and a line above or below it can be nearer.
#[test]
fn an_arrow_enters_a_cell_at_the_line_beside_the_caret() {
    let (mut s, table) = rtl_row();
    let at = |col: u32, para: u32, off: usize| Pos { story: StoryRef::Body, path: doc4me_doc::Path(vec![table, 0, col, para]), off };
    let plain = json!({"left": 0, "right": 0});
    for (col, first, second) in [(0, plain.clone(), json!({"left": 36})), (1, plain.clone(), plain.clone()), (2, json!({"right": 36}), plain)] {
        run(&mut s, "caret.set", json!({"pos": at(col, 0, 0)}));
        run(&mut s, "para.ltr", json!({}));
        run(&mut s, "text.insert", json!({"text": "one"}));
        run(&mut s, "text.newParagraph", json!({}));
        run(&mut s, "text.insert", json!({"text": "two"}));
        run(&mut s, "para.indents", second);
        run(&mut s, "caret.set", json!({"pos": at(col, 0, 0)}));
        run(&mut s, "para.indents", first);
    }
    for (key, start, to) in [("caret.right", at(1, 1, 3), at(0, 1, 0)), ("caret.left", at(1, 0, 0), at(2, 0, 3))] {
        run(&mut s, "caret.set", json!({"pos": start}));
        run(&mut s, key, json!({}));
        assert_eq!(s.sel.focus, to, "{key}");
    }
}

/// A row that goes on in the next column of text has two parts on one page.
#[test]
fn an_arrow_stays_in_the_part_of_the_row_that_holds_the_caret() {
    let (mut s, table) = rtl_row();
    run(&mut s, "layout.columns", json!({"count": 2}));
    let at = |col: u32, off: usize| Pos { story: StoryRef::Body, path: doc4me_doc::Path(vec![table, 0, col, 0]), off };
    let lines = ["ab"; 40].join("\n");
    for col in 0..3 {
        run(&mut s, "caret.set", json!({"pos": at(col, 0)}));
        run(&mut s, "para.ltr", json!({}));
        run(&mut s, "text.insert", json!({"text": lines}));
    }
    let place = |s: &mut Session, off: usize| s.layout().caret(&at(1, off)).map(|c| (c.page, c.top)).unwrap();
    let (start, end) = (place(&mut s, 15 * 3), place(&mut s, 39 * 3));
    assert!(start.0 == end.0 && end.1 < start.1, "the row goes on in the next column of the page: {start:?} {end:?}");
    run(&mut s, "caret.set", json!({"pos": at(1, lines.len())}));
    run(&mut s, "caret.right", json!({}));
    assert_eq!(s.sel.focus, at(0, 39 * 3), "the last line of the cell on the right");
}

/// The end of a line on the screen can be in the middle of its text. Where the arrow has nowhere to go, the caret stays there.
#[test]
fn an_arrow_with_nowhere_to_go_leaves_the_caret_in_mixed_text() {
    // In the last cell of a row, whose text before it is on the other side.
    for (rtl_table, dir, text, key, off) in [(false, "para.rtl", "abc אבג", "caret.right", 3), (true, "para.ltr", "אבג abc", "caret.left", 6)] {
        let mut s = session(if rtl_table { "مرحبا" } else { "text" }, rtl_table);
        run(&mut s, "caret.docStart", json!({}));
        run(&mut s, "insert.table", json!({"rows": 1, "cols": 3}));
        let table = s.sel.focus.path.0[0];
        let at = |off: usize| Pos { story: StoryRef::Body, path: doc4me_doc::Path(vec![table, 0, 2, 0]), off };
        run(&mut s, "caret.set", json!({"pos": at(0)}));
        run(&mut s, dir, json!({}));
        run(&mut s, "text.insert", json!({"text": text}));
        run(&mut s, "caret.set", json!({"pos": at(off)}));
        run(&mut s, key, json!({}));
        assert_eq!(s.sel.focus, at(off), "{key} in a table, right to left: {rtl_table}");
    }
    // At the start of the document.
    let mut s = session("abc אבג", true);
    run(&mut s, "caret.set", json!({"pos": Pos::body(0, 3)}));
    run(&mut s, "caret.right", json!({}));
    assert_eq!(s.sel.focus, Pos::body(0, 3));
}

#[test]
fn direction_commands_change_only_the_reading_order() {
    let mut s = session("سلام دنیا\nHello", false);
    run(&mut s, "para.alignCenter", json!({}));
    run(&mut s, "para.rtl", json!({}));
    assert_eq!(props(&s, 0).bidi, Some(true));
    assert_eq!(props(&s, 0).align, Some(Align::Center), "direction doesn't touch alignment");
    // Left-to-right again, and `value: false` means the other direction.
    run(&mut s, "para.ltr", json!({}));
    assert_eq!(props(&s, 0).bidi, Some(false));
    run(&mut s, "para.ltr", json!({"value": false}));
    assert_eq!(props(&s, 0).bidi, Some(true));
    // A new right-to-left paragraph starts at the right margin (start-aligned).
    let mut s = session("متن", true);
    assert!((caret_x(&mut s) - 540.0).abs() < 0.5, "caret at {}", caret_x(&mut s));
}

#[test]
fn alignment_buttons_mean_what_they_show_in_rtl_paragraphs() {
    let mut s = session("متن فارسی", true);
    // Align Left in a right-to-left paragraph moves text to the left: its end edge.
    run(&mut s, "para.alignLeft", json!({}));
    assert_eq!(props(&s, 0).align, Some(Align::Right));
    let x_end = s.layout().caret(&Pos::body(0, "متن فارسی".len())).unwrap().x;
    assert!((x_end - 72.0).abs() < 0.5, "text ends at the left margin: {x_end}");
    // Align Right is the start edge; pressing it again keeps it there.
    run(&mut s, "para.alignRight", json!({}));
    assert_eq!(props(&s, 0).align, Some(Align::Left));
    run(&mut s, "para.alignRight", json!({}));
    assert_eq!(props(&s, 0).align, Some(Align::Left));
    // Logical values for scripts.
    run(&mut s, "para.align", json!({"value": "end"}));
    assert_eq!(props(&s, 0).align, Some(Align::Right));
    run(&mut s, "para.align", json!({"value": "right"}));
    assert_eq!(props(&s, 0).align, Some(Align::Left));
}

#[test]
fn font_commands_reach_persian_text() {
    let mut s = session("کتاب خوب", true);
    run(&mut s, "select.all", json!({}));
    run(&mut s, "format.bold", json!({}));
    run(&mut s, "format.size", json!({"size": 18}));
    run(&mut s, "format.font", json!({"name": "Vazirmatn"}));
    let p = s.doc.para(StoryRef::Body, &doc4me_doc::Path::top(0)).unwrap();
    let c = p.props_of_char(0).clone();
    let rc = s.doc.styles.resolve_char(None, &c).complex();
    assert_eq!((rc.font.as_str(), rc.size, rc.bold), ("Vazirmatn", 18.0, true), "the complex-script formatting follows");
    // Saved and reopened, Word sees bold and size for the Persian text too.
    let bytes = crate::io::save_bytes("x.docx", &s.doc).unwrap();
    let d = crate::io::open_bytes("x.docx", &bytes).unwrap();
    let c = d.para(StoryRef::Body, &doc4me_doc::Path::top(0)).unwrap().props_of_char(0).clone();
    let rc = d.styles.resolve_char(None, &c).complex();
    assert_eq!((rc.font.as_str(), rc.size, rc.bold), ("Vazirmatn", 18.0, true));
    assert_eq!(d.para(StoryRef::Body, &doc4me_doc::Path::top(0)).unwrap().props.bidi, Some(true));
}

#[test]
fn font_commands_override_inherited_complex_script_properties_explicitly() {
    use doc4me_doc::props::CharProps;

    let mut s = session("שלום ABC", true);
    std::sync::Arc::make_mut(&mut s.doc.styles).default_chr.size_cs = Some(30.0);
    std::sync::Arc::make_mut(&mut s.doc.styles).default_chr.bold_cs = Some(true);
    std::sync::Arc::make_mut(&mut s.doc.styles).default_chr.italic_cs = Some(true);
    run(&mut s, "select.all", json!({}));
    run(&mut s, "format.bold", json!({"value": false}));
    run(&mut s, "format.italic", json!({"value": false}));
    run(&mut s, "format.size", json!({"size": 18}));
    for (command, expected_size) in [
        (None, 18.0),
        (Some("format.growFont"), 20.0),
        (Some("format.shrinkFont"), 18.0),
        (Some("format.growFont1"), 19.0),
        (Some("format.shrinkFont1"), 18.0),
    ] {
        if let Some(command) = command {
            run(&mut s, command, json!({}));
        }
        let p = s.doc.para(StoryRef::Body, &doc4me_doc::Path::top(0)).unwrap();
        let c = p.props_of_char(0);
        assert_eq!((c.size_cs, c.bold_cs, c.italic_cs), (Some(expected_size), Some(false), Some(false)));
        let d = crate::io::open_bytes("x.docx", &crate::io::save_bytes("x.docx", &s.doc).unwrap()).unwrap();
        let c = d.para(StoryRef::Body, &doc4me_doc::Path::top(0)).unwrap().props_of_char(0);
        let cs = d.styles.resolve_char(None, c).complex();
        assert_eq!((cs.size, cs.bold, cs.italic), (expected_size, false, false));
    }
    // The font dialog's command keeps formatting both scripts when given one value.
    run(&mut s, "format.set", json!({"props": {"size": 10, "bold": true, "italic": true}}));
    let p = s.doc.para(StoryRef::Body, &doc4me_doc::Path::top(0)).unwrap();
    let c: &CharProps = p.props_of_char(0);
    assert_eq!((c.size_cs, c.bold_cs, c.italic_cs), (Some(10.0), Some(true), Some(true)));
    // Callers can still supply distinct values explicitly, including false.
    run(&mut s, "format.set", json!({"props": {"size": 12, "sizeCs": 18, "bold": true, "boldCs": false, "italic": true, "italicCs": false}}));
    let p = s.doc.para(StoryRef::Body, &doc4me_doc::Path::top(0)).unwrap();
    let c = p.props_of_char(0);
    assert_eq!((c.size, c.size_cs, c.bold_cs, c.italic_cs), (Some(12.0), Some(18.0), Some(false), Some(false)));
}

#[test]
fn arrow_keys_move_visually_in_rtl_text() {
    let fa = "سلام دنیا";
    let mut s = session(fa, true);
    // From the start (the right edge), Left moves forward through the text.
    let x0 = caret_x(&mut s);
    run(&mut s, "caret.left", json!({}));
    assert!(s.sel.focus.off > 0, "Left moves to the next character in right-to-left text");
    assert!(caret_x(&mut s) < x0, "and the caret moves left on the screen");
    run(&mut s, "caret.right", json!({}));
    assert_eq!(s.sel.focus.off, 0);
    // Right at the start edge goes nowhere in the first paragraph (no previous one).
    run(&mut s, "caret.right", json!({}));
    assert_eq!(s.sel.focus.off, 0);
    // Left all the way reaches the end, then the next paragraph.
    let mut s = session(&format!("{fa}\nبعدی"), true);
    // (Stepping until the paragraph changes: the لا ligature is one caret position for two letters.)
    let mut steps = 0;
    while s.sel.focus.path.last() == 0 && steps < 40 {
        run(&mut s, "caret.left", json!({}));
        steps += 1;
    }
    assert!(steps <= fa.chars().count() + 1, "{steps} steps");
    assert_eq!(s.sel.focus.path.last(), 1, "past the left end of the line: the next paragraph");
    assert_eq!(s.sel.focus.off, 0, "at its start (right edge)");
    // Shift+Left selects forward in logical order.
    run(&mut s, "caret.docStart", json!({}));
    run(&mut s, "caret.left", json!({"extend": true}));
    let (a, b) = s.sel.ordered();
    assert_eq!((a.off, b.off > 0), (0, true));
    // Left with a selection collapses to its left edge: the logical end.
    run(&mut s, "caret.left", json!({}));
    assert_eq!(s.sel.focus.off, b.off);
}

#[test]
fn arrow_keys_in_mixed_text_visit_each_position() {
    // A left-to-right paragraph with a Persian word: Right walks across the screen.
    let t = "ab سلام cd";
    let mut s = session(t, false);
    let mut xs = vec![caret_x(&mut s)];
    for _ in 0..30 {
        let before = s.sel.focus.clone();
        run(&mut s, "caret.right", json!({}));
        if s.sel.focus == before {
            break;
        }
        xs.push(caret_x(&mut s));
    }
    assert!(xs.windows(2).all(|w| w[1] > w[0]), "each Right moves right: {xs:?}");
    assert_eq!(s.sel.focus.off, t.len(), "ends at the end of the paragraph");
}

#[test]
fn word_moves_follow_reading_order() {
    let mut s = session("یک دو سه", true);
    run(&mut s, "caret.wordLeft", json!({}));
    assert!(s.sel.focus.off > 0, "Ctrl+Left goes to the next word in right-to-left text");
    run(&mut s, "caret.wordRight", json!({}));
    assert_eq!(s.sel.focus.off, 0);
}

#[test]
fn typing_persian_keeps_logical_order() {
    let mut s = session("", true);
    for w in ["سلام", " ", "Doc4Me", " ", "۱۴۰۳"] {
        run(&mut s, "text.insert", json!({"text": w}));
    }
    assert_eq!(s.doc.plain_text(StoryRef::Body), "سلام Doc4Me ۱۴۰۳");
    // The caret after typing a number at the end sits right after it on the screen.
    let l = s.layout();
    let c = l.caret(&s.sel.focus).unwrap();
    assert!(c.x < 540.0 && c.x > 72.0);
    // select.text finds Persian text.
    run(&mut s, "select.text", json!({"text": "سلام"}));
    assert_eq!(s.selected_text(), "سلام");
}

#[test]
fn explicit_alignment_sets_without_toggling() {
    for rtl in [false, true] {
        let mut s = session("متن", rtl);
        for v in ["center", "center", "right", "right", "left", "left"] {
            run(&mut s, "para.align", json!({"value": v}));
            let shown = props(&s, 0).align.unwrap_or_default().visual(rtl);
            let want = match v {
                "center" => Align::Center,
                "right" => Align::Right,
                _ => Align::Left,
            };
            assert_eq!(shown, want, "{v} twice stays {v} (rtl={rtl})");
        }
    }
}

#[test]
fn typing_kurdish_in_new_document_advances_caret_smoothly() {
    let mut s = Session::new(doc4me_doc::Document::new());
    let mut first_x = None;
    let mut last_x = 0.0;
    for ch in ["م", "ن", " ", "ن", "ا", "و", "م", " ", "ه", "ێ", "ڤ", "ا", "ر", "ه"] {
        run(&mut s, "text.insert", json!({"text": ch}));
        let l = s.layout();
        let c = l.caret(&s.sel.focus).unwrap();
        if first_x.is_none() {
            first_x = Some(c.x);
        }
        last_x = c.x;
        // The caret must not jump back to the left margin (72.0), but stay near the right margin (540.0).
        assert!(c.x > 400.0, "caret should not be at left margin: {}", c.x);
    }
    assert!(last_x < first_x.unwrap(), "caret should advance leftwards overall");
    assert_eq!(props(&s, 0).bidi, Some(true), "paragraph auto-detected as right-to-left");
}
